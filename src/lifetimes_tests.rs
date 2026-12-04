//! Unit tests of named lifetimes (milestone LT1, plan §38.25): the parse
//! (lists of their own, LD115; a cast's `str`, LD109), `Regions` and
//! elision (E1′, E2, E3′, E4, E5, E6′-pending, the outlives closure), and
//! the checker's routing (`sources_of`, `held_only`, `lives_for_ret`).

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::names::regions::{FnRegions, Ret, STATIC};
use crate::target::{Mmio, Target};

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false)
}

fn ok(text: &str) -> crate::hir::Program {
    let f = compile(text);
    match f.prog {
        Some(p) => p,
        None => panic!("{}", f.diags.render_all(&f.src)),
    }
}

fn errors(text: &str) -> Vec<String> {
    compile(text).diags.list.iter().filter(|d| !d.warning).map(|d| d.msg.clone()).collect()
}

fn regions<'p>(p: &'p crate::hir::Program, name: &str) -> &'p FnRegions {
    let f = p.funcs.iter().find(|f| f.name == name || f.name.ends_with(&format!("::{name}"))).unwrap_or_else(|| panic!("no {name}"));
    f.regions.as_deref().unwrap_or_else(|| panic!("{name} has no regions"))
}

#[test]
fn elision_of_unwritten_signatures() {
    let p = ok("struct L<'a> { s: str }
fn len(s: str) -> i64 { s.len }
fn first(s: str, at: *i64) -> str { s }
fn pick(t: (str, str)) -> str { t.0 }
fn src_of(p: *const L) -> str { p.s }
fn keep(q: *str) -> i64 { 0 }
fn lit() -> str { \"x\" }
fn main() {}
");
    // E1′: one own lifetime per parameter; not routed by regions.
    let r = regions(&p, "len");
    assert!(!r.by_regions);
    assert_eq!(r.own[0].len(), 1);
    assert_eq!(r.ret, Ret::NotView);
    // E2 by reach: `s` only.
    assert_eq!(regions(&p, "first").sources(), vec![0]);
    // K1: a by-value tuple is one loan set, one lifetime.
    let r = regions(&p, "pick");
    assert_eq!(r.own[0].len(), 1);
    assert_eq!(r.sources(), vec![0]);
    // E6′-pending: a view of a view struct, own and held lifetimes.
    let r = regions(&p, "src_of");
    assert_eq!((r.own[0].len(), r.held[0].len()), (1, 1));
    assert_eq!(r.ret, Ret::E6Pending(0));
    // E3′: `*str`'s `str` is static storage, in neither set.
    assert_eq!(regions(&p, "keep").own[0].len(), 1);
    // E4: no candidate, `'static`.
    assert_eq!(regions(&p, "lit").ret, Ret::Labels(vec![STATIC]));
}

#[test]
fn written_lifetimes_route_by_the_outlives_closure() {
    let p = ok("struct L<'a> { s: str }
fn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a> { x }
fn first<'a>(x: str<'a>, y: str) -> str<'a> { x }
fn bound<'a, 'b: 'a>(x: str<'a>, y: str<'b>) -> str<'a> { y }
fn held<'a>(p: *const L<'a>) -> str<'a> { p.s }
fn implied<'p, 'a>(p: *'p const L<'a>) -> str<'p> { p.s }
fn keep(x: str<'static>) -> str<'static> { x }
fn main() {}
");
    assert_eq!(regions(&p, "longest").sources(), vec![0, 1]);
    assert_eq!(regions(&p, "first").sources(), vec![0]);
    let r = regions(&p, "bound");
    assert!(r.by_regions);
    assert_eq!(r.sources(), vec![0, 1]);
    assert!(r.lives_for_ret(1, false), "'b: 'a is declared");
    let r = regions(&p, "held");
    assert!(r.held_only(0));
    assert!(r.lives_for_ret(0, true));
    assert!(!r.lives_for_ret(0, false), "the place's lifetime isn't known to outlive 'a");
    // `*'p L<'a>` implies `'a: 'p`: both of `p`'s sets live for `'p`.
    let r = regions(&p, "implied");
    assert!(r.lives_for_ret(0, true) && r.lives_for_ret(0, false));
    // A `'static` result routes nothing.
    let r = regions(&p, "keep");
    assert!(r.static_own(0));
    assert!(r.sources().is_empty());
    assert!(r.lives_for_ret(0, false));
}

#[test]
fn e5_takes_the_receiver() {
    let p = ok("struct L<'a> { s: str }
impl L { fn label(self, s: str) -> str { self.s } }
fn main() {}
");
    let r = regions(&p, "label");
    assert!(r.by_regions);
    assert_eq!(r.ret, Ret::E6Pending(0));
    assert_eq!(r.sources(), vec![0]);
}

#[test]
fn the_names_level_errors() {
    let e = errors("fn f(x: str<'b>) -> i64 { x.len }\nfn main() {}\n");
    assert_eq!(e[0], "`'b` isn't declared: add it to the function's generics, `fn f<'b>`");
    let e = errors("struct L<'a> { s: str }\nimpl L { fn f<'a>(self) {} }\nfn main() {}\n");
    assert_eq!(e[0], "`'a` is already the `impl`'s lifetime here: name it differently");
    let e = errors("fn f<'a, 'a>(x: str<'a>) {}\nfn main() {}\n");
    assert_eq!(e[0], "`'a` is declared twice");
    let e = errors("fn f<T, 'a>(x: str<'a>, t: T) {}\nfn main() {}\n");
    assert_eq!(e[0], "lifetimes come before type parameters: move `'a` first");
    let e = errors("fn main() { let x: str<'a> = \"x\"; }\n");
    assert_eq!(e[0], "lifetimes are inferred in a body: delete `'a`");
    let e = errors("fn f<'a, 'b>(x: str<'a>, y: str<'b>) -> str { x }\nfn main() {}\n");
    assert!(e[0].starts_with("`f` returns a view, but its parameters have several lifetimes it could view"), "{e:?}");
    let e = errors("trait T { fn f(self) -> i64; }\nstruct R<'a> { s: str }\nimpl T for R<'static> { fn f(self) -> i64 { 0 } }\nfn main() {}\n");
    assert!(e[0].starts_with("a trait `impl` is for every `R`"), "{e:?}");
    // `'_` in a body means nothing; `T: 'a` is ignored.
    assert!(errors("fn f<'a, T: 'a>(x: str<'a>, t: T) -> str<'a> { let y: str<'_> = x; y }\nfn main() {}\n").is_empty());
}

#[test]
fn a_cast_keeps_the_comparison() {
    // LD109 (x1): `as str <` compares; a label is a labelled block.
    let p = ok("fn main() { let s = \"ab\"; let b = s.len as i64 < 'x: { break 'x 5; }; print(b, \"\\n\"); }\n");
    assert!(!p.funcs.is_empty());
}

#[test]
fn lifetimes_stay_out_of_types() {
    // LD115: two uses with different lifetimes are one instance.
    let p = ok("struct L<'a> { s: str }
fn get<'a, T>(l: *const L<'a>, t: T) -> str<'a> { l.s }
fn main() { let l = L { s: \"x\" }; print(get(&l, 1), get(&l, 2), \"\\n\"); }
");
    assert_eq!(p.funcs.iter().filter(|f| f.inst.as_ref().is_some_and(|(g, _)| p.funcs[*g].name == "get")).count(), 1);
}
