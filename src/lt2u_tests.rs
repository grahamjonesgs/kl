//! Unit tests of milestone LT2u (plan §38.37): G1's `Own` records, G3's
//! instance regions (classes, labels, `T: 'a`), G2's checks of the
//! instances given a plain view, and the governing gates (no record, no
//! instance check in a program main compiles).

use crate::driver::{front_end, Front};
use crate::hir::{ExprKind as H, Program};
use crate::modules::Files;
use crate::target::{Mmio, Target};
use crate::types::Type;

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false)
}

fn ok(text: &str) -> Program {
    let f = compile(text);
    match f.prog {
        Some(p) => p,
        None => panic!("{}", f.diags.render_all(&f.src)),
    }
}

/// The errors' messages.
fn errors(text: &str) -> Vec<String> {
    compile(text).diags.list.iter().filter(|d| !d.warning).map(|d| d.msg.clone()).collect()
}

fn func(p: &Program, name: &str) -> usize {
    p.funcs.iter().position(|f| f.name == name && f.inst.is_none()).unwrap_or_else(|| panic!("no `{name}`"))
}

/// The instances of template `name`.
fn insts(p: &Program, name: &str) -> Vec<usize> {
    let g = func(p, name);
    (0..p.funcs.len()).filter(|&i| p.funcs[i].inst.as_ref().is_some_and(|(t, _)| *t == g)).collect()
}

const ID: &str = "fn id<T>(x: T) -> T { x }\n";

/// G1: a call of a program's template given a plain view is an `Own`
/// record, its instance checked (G2) and given its regions (G3); a
/// program main compiles has none of the three.
#[test]
fn own_record_and_instance() {
    let p = ok(&format!("{ID}fn main() {{ let s = format(\"hello\"); let t = id(s[0..2]); print(t, \"\\n\"); }}"));
    assert_eq!(p.admitted.own.len(), 1);
    let is = insts(&p, "id");
    assert_eq!(is.len(), 1);
    assert!(p.own_instances.contains(&is[0]));
    let r = p.regions_of(&p.funcs[is[0]]).expect("the instance's regions");
    assert!(r.by_regions);
    assert_eq!(r.sources(), vec![0]);
    // (Governing: the same template given an `i64`.)
    let q = ok(&format!("{ID}fn main() {{ print(id(5), \"\\n\"); }}"));
    assert!(q.admitted.own.is_empty() && q.own_instances.is_empty() && q.inst_regions.is_empty());
}

/// G3: two type parameters are two classes (`first`'s result routes from
/// `a` only); linked by a bound, one class.
#[test]
fn classes_and_routes() {
    let p = ok("fn first<A, B>(a: A, b: B) -> A { a }\nfn main() { let s = format(\"ab\"); let t = format(\"cd\"); let r = first(s[..], t[..]); drop(t); print(r, \"\\n\"); }");
    let is = insts(&p, "first");
    let r = p.regions_of(&p.funcs[is[0]]).unwrap();
    assert_eq!(r.sources(), vec![0]);
    let src = "trait Mk<A> { fn mk(a: A) -> Self; }\nfn build<A, B: Mk<A>>(a: A) -> B { B.mk(a) }\nfn main() {}";
    let p = ok(src);
    let g = func(&p, "build");
    let c = crate::lt2u::classes(&p, g);
    assert_eq!(c[0], c[1], "A and B share a class through `B: Mk<A>`");
}

/// G3, E3′: a bare `str` at the whole target of a slice is `'static`, so
/// `largest`'s result routes from nothing (w10).
#[test]
fn e3_static_position() {
    let p = ok("fn largest<T: PartialOrd + Copy>(xs: []const T) -> T { var m = xs[0]; for x in xs { if x > m { m = x; } } m }\nfn main() { var ws: [dyn]str = []; ws.push(\"a\"); print(largest(ws[..]), \"\\n\"); }");
    let is = insts(&p, "largest");
    let r = p.regions_of(&p.funcs[is[0]]).unwrap();
    assert!(r.sources().is_empty());
}

/// LD604: `T: 'static` is read for a plain view: a non-static `str` is
/// refused (s24), a literal accepted (c07); with an `i64`, as main.
#[test]
fn t_static() {
    let k = "fn keep<T: 'static + Copy>(x: T) -> T { x }\n";
    assert!(!errors(&format!("{k}fn main() {{ let s = format(\"hi\"); let t = keep(s[..]); print(t, \"\\n\"); }}")).is_empty());
    ok(&format!("{k}fn main() {{ print(keep(\"lit\"), \"\\n\"); }}"));
    let p = ok(&format!("{k}fn main() {{ print(keep(5), \"\\n\"); }}"));
    assert!(p.admitted.own.is_empty());
}

/// G2c and G2d: the instance is checked as concrete code: own.rs refuses a
/// parameter's `str` into a `[dyn]str` (s21's `one<str>`); borrow.rs the
/// caller's free (s02).
#[test]
fn instance_checked() {
    let e = errors("fn one<T>(x: T) -> [dyn]T { var v: [dyn]T = []; v.push(x); v }\nfn main() { let s = format(\"hello\"); let v = one(s[0..2]); print(v[0], \"\\n\"); }");
    // (Since LT2x: `v` is a holder, confined to the instance, X7.)
    assert!(e.iter().any(|m| m.contains("can't store this str") || m.contains("`v` may hold views, and it is returned")), "{e:?}");
    let e = errors(&format!("{ID}fn main() {{ let s = format(\"hello\"); let t = id(s[0..2]); drop(s); print(t, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
}

/// G2e (D1): a binding by view, chosen with `T` opaque, of a part holding a
/// plain view is refused (v06's shape).
#[test]
fn bind_by_view_refused() {
    let e = errors("struct P<T> { peeked: Option<T> }\nfn peek<T>(p: *P<T>) -> Option<*const T> { match p.peeked { Some(v) => Some(v), None => None } }\nfn main() { }");
    assert!(e.is_empty(), "{e:?}");
    let src = "fn pick<T>(o: Option<T>) -> i64 { let q = &o; match *q { Some(v) => 1, None => 0 } }\nfn main() { let s = format(\"ab\"); print(pick(Some(s[..])), \"\\n\"); }";
    let e = errors(src);
    assert!(!e.is_empty(), "a view of an `Option<str>` local");
}

/// G8's arm 2: a call into LT2's set inside an instance is recorded (a
/// fresh call id in `Program::admitted`), so R5 and R7 act on it (a01).
#[test]
fn set_call_recorded() {
    let words = "struct Words<'a> { src: str, pos: i64 }\nimpl Iterator for Words {\n    type Item = str;\n    fn next(var self) -> Option<str> { if self.pos >= self.src.len { None } else { let p = self.pos; self.pos += 1; Some(self.src[p..p + 1]) } }\n}\n";
    let p = ok(&format!("{words}fn count_all<I: Iterator>(it: I) -> i64 {{ it.count() }}\nfn main() {{ let t = format(\"ab\"); print(count_all(Words {{ src: t[..], pos: 0 }}), \"\\n\"); }}"));
    let is = insts(&p, "count_all");
    let mut seen = false;
    crate::own::walk_block(&p.funcs[is[0]].body, &mut |e| {
        if let H::Call(.., c) = &e.kind {
            seen |= p.admitted.call(*c);
        }
    }, &mut |_| {});
    assert!(seen, "the instance's `next` call is recorded");
}

/// G5 (LT2u-c, LD613): a call of a template given a plain view flows by
/// its signature into every writable destination (R4's `put<T>`: w08); a
/// source that dies first is refused (s04), even when the body stores
/// nothing (s05, Rust's invariance).
#[test]
fn flows_by_signature() {
    let l = "struct L<'a> { s: str }\n";
    ok(&format!("{l}fn put<T>(v: *[dyn]T, x: T) {{ v.push(x); }}\nfn main() {{ let s = format(\"ab\"); var all: [dyn]L = []; put(&all, L {{ s: s[..] }}); print(all[0].s, \"\\n\"); }}"));
    let e = errors(&format!("{l}fn put<T>(v: *[dyn]T, x: T) {{ v.push(x); }}\nfn main() {{ var all: [dyn]L = []; {{ let s = format(\"ab\"); put(&all, L {{ s: s[..] }}); }} print(all[0].s, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m.contains("dropped here")), "{e:?}");
    let e = errors(&format!("{l}fn noput<T>(v: *[dyn]T, x: T) -> i64 {{ v.len }}\nfn main() {{ var all: [dyn]L = []; all.push(L {{ s: \"st\" }}); {{ let s = format(\"ab\"); print(noput(&all, L {{ s: s[..] }}), \"\\n\"); }} print(all[0].s, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m.contains("dropped here")), "{e:?}");
}

/// G6 (LT2u-c): a function value of a template given a plain view routes
/// by LD36 (w10, s06); one with a writable destination is refused (u_c08).
#[test]
fn function_values() {
    ok(&format!("{ID}fn main() {{ let f = id.<str>; let s = format(\"hello\"); print(f(s[0..2]), \"\\n\"); }}"));
    let e = errors(&format!("{ID}fn main() {{ let f = id.<str>; let s = format(\"hello\"); let t = f(s[0..2]); drop(s); print(t, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
    let e = errors("struct L<'a> { s: str }\nfn put<T>(v: *[dyn]T, x: T) { v.push(x); }\nfn main() { let f = put.<L>; var a: [dyn]L = []; f(&a, L { s: \"a\" }); }");
    assert!(e.iter().any(|m| m.contains("can't be a function value")), "{e:?}");
    let _ = Type::Str;
}

/// G4 (LT2u-b): a program's generic struct or enum instance given a plain
/// view at an admission is a view struct (enum); with an `i64`, it isn't.
#[test]
fn marked_instances() {
    let p = ok("struct Pair<T> { a: T, b: T }\nenum Opt<T> { No, Yes(T) }\nfn main() { let s = format(\"ab\"); let p: Pair<str> = Pair { a: s[..], b: s[..] }; let o = Opt.Yes(s[..]); match o { Opt.Yes(x) => print(x, p.a, \"\\n\"), Opt.No => {} } let q = Pair { a: 1, b: 2 }; print(q.a, \"\\n\"); }");
    let d = p.defs();
    let marked: Vec<String> = (0..p.structs.len()).filter(|&i| p.structs.is_views(i) && p.structs[i].inst.is_some()).map(|i| p.structs[i].name.clone()).collect();
    assert_eq!(marked, vec!["Pair<str>".to_string()]);
    assert!((0..p.enums.len()).any(|i| p.enums.is_views(i) && p.enums[i].inst.is_some()));
    let _ = d;
}

/// G4: a marked instance as a plain struct's field is refused (V-b1's
/// rule); as a view struct's, accepted; a free after it is refused.
#[test]
fn marked_instance_fields() {
    let e = errors("struct Pair<T> { a: T, b: T }\nstruct Foo { p: Pair<str> }\nfn main() { }");
    assert!(e.iter().any(|m| m.contains("can't be a view (Pair<str>)")), "{e:?}");
    let e = errors("struct Pair<T> { a: T, b: T }\nstruct Foo<'a> { p: Pair<str> }\nfn main() { let s = format(\"ab\"); let f = Foo { p: Pair { a: s[..], b: s[..] } }; drop(s); print(f.p.a, \"\\n\"); }");
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
}

/// G4 + VB33: drop glue of a marked instance holding a `Drop` view struct
/// is a use (core.md B6, b07).
#[test]
fn marked_drop_is_use() {
    let e = errors("struct D<'a> { s: str }\nimpl Drop for D { fn drop(var self) { print(self.s, \"\\n\"); } }\nstruct Wrap<T> { v: T }\nfn wrap<T>(x: T) -> Wrap<T> { Wrap { v: x } }\nfn main() { let s = format(\"hello\"); let w = wrap(D { s: s[0..2] }); drop(s); }");
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
}

/// B1 of the built review: an instance of a program's template given a
/// plain view is G2-checked however mono reaches it: drop glue, the
/// lowering's `==`, `print` and `format` (v2o, v2g, v2h, v2q); with an
/// `i64`, nothing is.
#[test]
fn every_route_checked() {
    let w = "struct Wrap<T> { v: T }\n";
    let bodies = [
        "impl<T> Drop for Wrap<T> { fn drop(var self) { let r: *const T = &self.v; } }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; print(w.v, \"\\n\"); }",
        "impl<T> PartialEq for Wrap<T> { fn eq(self, o: *const Wrap<T>) -> bool { let r: *const T = &self.v; true } }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; print(w == w, \"\\n\"); }",
        "impl<T> Display for Wrap<T> { fn fmt(self, f: *Formatter) { let r: *const T = &self.v; } }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; print(w, \"\\n\"); }",
        "impl<T> Display for Wrap<T> { fn fmt(self, f: *Formatter) { let r: *const T = &self.v; } }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; let t = format(w); print(t, \"\\n\"); }",
    ];
    for b in bodies {
        let e = errors(&format!("{w}{b}"));
        assert!(e.iter().any(|m| m.contains("G2e")), "{b}: {e:?}");
        // (Governing: the same at `i64`, no instance checked.)
        let p = ok(&format!("{w}{}", b.replace("let s = format(\"hello\"); ", "").replace("s[0..2]", "5")));
        assert!(p.own_instances.is_empty(), "{b}");
    }
}

/// B1: a program's template a main-shaped program reaches with an owning
/// iterator of `str`s (r_g05: `mk<I: Iterator>` at `I = IntoIter<str>`)
/// isn't LT2u's: no instance checked, nothing refused by the default.
#[test]
fn main_routes_kept() {
    let p = ok("struct Mine<I, T> { it: I, last: T }\nfn mk<I: Iterator>(it: I) -> Mine<I, I.Item> { var it = it; let x = it.next().unwrap(); Mine { it: it, last: x } }\nvar keep: [dyn]str = [];\nfn main() { var v: [dyn]str = []; v.push(\"a\"); let m = mk(v.into_iter()); keep.push(m.last); print(keep[0], \"\\n\"); }");
    assert!(p.own_instances.is_empty() && p.admitted.own.is_empty());
}

/// MAJOR 1: G1's type site covers the literal's own type arguments only: a
/// `dyn` coercion in a field keeps LD415's refusal (k02); a nested literal
/// is accepted, both instances marked (w07).
#[test]
fn literal_site_scope() {
    let e = errors("struct Wrap<T> { v: T }\ntrait Show { fn show(self) -> i64; }\nimpl<T: Display> Show for Wrap<T> { fn show(self) -> i64 { 1 } }\nstruct H<X> { d: X }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; let h = H { d: (&w as *const dyn Show).show() }; print(h.d, \"\\n\"); }");
    assert!(e.iter().any(|m| m.contains("`str` is a view")), "{e:?}");
    let p = ok("struct Wrap<T> { v: T }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: Wrap { v: s[0..2] } }; print(w.v.v, \"\\n\"); }");
    let marked: Vec<String> = (0..p.structs.len()).filter(|&i| p.structs.lt2u_marked(i)).map(|i| p.structs[i].name.clone()).collect();
    assert_eq!(marked.len(), 2, "{marked:?}");
}

/// B2: marking an instance marks the instances its fields and payloads
/// hold (`Outer<D>`'s `Wrap<D>`), so one taken out of it is a view struct
/// whose drop is a use (m01, m04).
#[test]
fn field_instances_marked() {
    let pre = "#[allow(all_zero_drop)]\nstruct D<'a> { s: str }\nimpl Drop for D { fn drop(var self) { print(self.s, \"\\n\"); } }\nstruct Wrap<T> { v: T }\n";
    let e = errors(&format!("{pre}struct Outer<T> {{ w: Wrap<T> }}\nfn mk<T>(x: T) -> Outer<T> {{ let w = Wrap {{ v: x }}; Outer {{ w: w }} }}\nfn main() {{ let s = format(\"hello\"); let o = mk(D {{ s: s[0..2] }}); let w = o.w; drop(s); }}"));
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
    let e = errors(&format!("{pre}enum E<T> {{ No, Yes(Wrap<T>) }}\nfn mk<T>(x: T) -> E<T> {{ E.Yes(Wrap {{ v: x }}) }}\nfn main() {{ let s = format(\"hello\"); let o = mk(D {{ s: s[0..2] }}); match o {{ E.Yes(w) => {{ drop(s); }} E.No => {{}} }} }}"));
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
    let p = ok(&format!("{pre}struct Outer<T> {{ w: Wrap<T> }}\nfn mk<T>(x: T) -> Outer<T> {{ Outer {{ w: Wrap {{ v: x }} }} }}\nfn main() {{ let s = format(\"hello\"); let o = mk(D {{ s: s[0..2] }}); print(o.w.v.s, \"\\n\"); }}"));
    let marked: Vec<String> = (0..p.structs.len()).filter(|&i| p.structs.lt2u_marked(i)).map(|i| p.structs[i].name.clone()).collect();
    assert!(marked.iter().any(|n| n.starts_with("Wrap<")) && marked.iter().any(|n| n.starts_with("Outer<")), "{marked:?}");
}
