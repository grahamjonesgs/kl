//! Unit tests of milestone LT1b-2 (plan §38.30): two lifetimes per
//! declaration. LT1b-2a's names (the leaves, D1's refusals, `impl`
//! headers, split positions, elision with two) and LT1b-2b's checker
//! (per-lifetime placeholders, narrowing, call-result records, `Ev::Ret`
//! per lifetime).

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::names::regions::{DeclKey, FnRegions, Ret, STATIC};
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
    let f = p.funcs.iter().find(|f| f.name == name || f.name.ends_with(&format!("::{name}")) || f.name.ends_with(&format!(".{name}"))).unwrap_or_else(|| panic!("no {name}"));
    f.regions.as_deref().unwrap_or_else(|| panic!("{name} has no regions"))
}

fn leaves(p: &crate::hir::Program, name: &str) -> Vec<(Vec<u32>, u8)> {
    let k = match p.structs.iter().position(|s| s.name == name && s.inst.is_none()) {
        Some(id) => DeclKey::Struct(id),
        None => DeclKey::Enum(p.enums.iter().position(|e| e.name == name && e.inst.is_none()).unwrap_or_else(|| panic!("no {name}"))),
    };
    let mut v = p.lt_leaves.get(&k).cloned().unwrap_or_else(|| panic!("{name} has no leaves"));
    v.sort();
    v
}

const V: u32 = crate::borrow::VARIANT;

#[test]
fn leaves_of_two_lifetime_declarations() {
    let p = ok("struct In<'a> { s: str }
struct Two<'a, 'b> { x: str<'a>, y: str<'b>, n: i64 }
struct Out<'a, 'b> { i: In<'a>, p: (str<'a>, str<'b>), t: Two<'b, 'a> }
enum Tok<'a, 'b> { A(str<'a>), B(i64, str<'b>), C }
struct W<'a, 'b, T> { f: T, x: *'a const i64, y: []'b i64 }
struct Same<'a, 'b> { t: Two<'a, 'a>, z: str<'b> }
fn main() {}
");
    assert_eq!(leaves(&p, "Two"), vec![(vec![0], 0), (vec![1], 1)]);
    // Nested by value: a one-lifetime struct is a leaf, a tuple and a
    // two-lifetime struct are split (`Two<'b, 'a>`'s lifetimes mapped).
    assert_eq!(leaves(&p, "Out"), vec![(vec![0], 0), (vec![1, 0], 0), (vec![1, 1], 1), (vec![2, 0], 1), (vec![2, 1], 0)]);
    // A variant's values, by TH's paths.
    assert_eq!(leaves(&p, "Tok"), vec![(vec![V, 0], 0), (vec![V | 1, 1], 1)]);
    // A `T` field holds no view (in an instance whose arguments hold none).
    assert_eq!(leaves(&p, "W"), vec![(vec![1], 0), (vec![2], 1)]);
    // `Two<'a, 'a>` is one leaf.
    assert_eq!(leaves(&p, "Same"), vec![(vec![0], 0), (vec![1], 1)]);
    // No one-lifetime declaration has leaves.
    assert!(p.lt_leaves.len() == 5);
}

#[test]
fn declaration_refusals() {
    // x01: a third lifetime.
    let e = errors("struct T3<'a, 'b, 'c> { x: str<'a>, y: str<'b>, z: str<'c> }\nfn main() {}\n");
    assert!(e.iter().any(|m| m == "`'c` is a third lifetime: a struct or enum with more than two lifetimes isn't in Kl yet"), "{e:?}");
    // x02: a bound.
    let e = errors("struct Two<'a, 'b: 'a> { x: str<'a>, y: str<'b> }\nfn main() {}\n");
    assert!(e.iter().any(|m| m.starts_with("`'a` as a declaration's bound")), "{e:?}");
    // x03: two lifetimes in one place.
    let e = errors("struct Lexer<'a> { src: str, pos: i64 }\nstruct Parser<'p, 'a> { lx: *'p Lexer<'a>, n: i64 }\nfn main() {}\n");
    assert_eq!(e, vec!["`lx` holds views of two lifetimes in one place (`*'p Lexer<'a>`): Kl doesn't take that yet"]);
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nstruct O<'a, 'b> { o: Option<Two<'a, 'b>> }\nfn main() {}\n");
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].starts_with("`o` holds views of two lifetimes in one place"), "{e:?}");
    // e08: an elided field.
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str }\nfn main() {}\n");
    assert_eq!(e, vec!["`Two` has two lifetimes: say which `y` lives for"]);
    let d = &compile("struct Two<'a, 'b> { x: str<'a>, y: str }\nfn main() {}\n").diags.list[0];
    assert_eq!(d.fixes.len(), 2);
    // A nested two-lifetime declaration takes both.
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nstruct O<'a, 'b> { t: Two<'a>, z: str<'b> }\nfn main() {}\n");
    assert_eq!(e, vec!["`Two` takes 2 lifetimes (`'a`, `'b`): write both"]);
    // An unused one (rustc's E0392, LD281).
    let e = errors("struct P<'a, 'b> { x: str<'a> }\nfn main() {}\n");
    assert_eq!(e, vec!["`P` doesn't use `'b`: write it on a view a field holds, or remove it"]);
    // An undeclared one, and `'static`.
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'c> }\nfn main() {}\n");
    assert_eq!(e, vec!["`'c` isn't declared: this declaration's lifetimes are `'a` and `'b`"]);
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'static> }\nfn main() {}\n");
    assert!(e.iter().all(|m| m.contains("Kl doesn't take a lifetime there yet")) && e.len() == 1, "{e:?}");
}

#[test]
fn impl_headers_with_two() {
    // e10: bound by position.
    let p = ok("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }
impl<'p, 'q> Two<'q, 'p> { fn gy(self) -> str<'p> { self.y } }
impl Two { fn gx(self) -> str<'a> { self.x } }
fn main() {}
");
    let r = regions(&p, "gy");
    let s = r.split[0].as_ref().unwrap();
    assert!(s.held);
    assert_eq!(r.show(s.lts[1]), "'p");
    assert_eq!(r.show(s.lts[0]), "'q");
    let r = regions(&p, "gx");
    let s = r.split[0].as_ref().unwrap();
    assert_eq!((r.show(s.lts[0]), r.show(s.lts[1])), ("'a".to_string(), "'b".to_string()));
    // x04: a repeated lifetime.
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nimpl<'a> Two<'a, 'a> { fn both(self) -> str<'a> { self.y } }\nfn main() {}\n");
    assert!(e.iter().any(|m| m == "`'a` twice in an `impl`'s type: Kl doesn't take a lifetime there yet"), "{e:?}");
    // One of two.
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nimpl<'a> Two<'a> { fn f(self) -> i64 { 0 } }\nfn main() {}\n");
    assert!(e.iter().any(|m| m == "`Two` takes 2 lifetimes (`'a`, `'b`): write both, or none to elide them"), "{e:?}");
    // e09: a trait `impl`.
    ok("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }
trait Size { fn size(self) -> i64; }
impl Size for Two { fn size(self) -> i64 { self.x.len + self.y.len } }
fn main() {}
");
    // x05: an associated type's lifetime.
    let e = errors("struct W<'a, 'b> { src: str<'a>, sep: str<'b> }
impl<'a, 'b> Iterator for W<'a, 'b> { type Item = i64; fn next(var self) -> Option<i64> { None } }
struct V<'a, 'b> { src: str<'a>, sep: str<'b> }
impl<'a, 'b> Iterator for V<'a, 'b> { type Item = str<'a>; fn next(var self) -> Option<str> { None } }
fn main() {}
");
    assert!(e.iter().any(|m| m == "`'a` in an associated type of a type with two lifetimes: Kl doesn't take a lifetime there yet"), "{e:?}");
}

#[test]
fn split_positions() {
    let p = ok("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }
fn v<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a> { t.x }
fn w<'a, 'b>(t: *Two<'a, 'b>) -> str<'a> { t.x }
fn b<'a, 'b>(t: Two<'a, 'b>) -> str<'b> { t.y }
fn tup<'a, 'b>(t: (Two<'a, 'b>, i64)) -> i64 { t.1 }
fn mk<'a, 'b>(x: str<'a>, y: str<'b>) -> Two<'a, 'b> { Two { x: x, y: y } }
fn sw<'a, 'b>(t: Two<'a, 'b>) -> Two<'b, 'a> { Two { x: t.y, y: t.x } }
impl<'a, 'b> Two<'a, 'b> { fn gx(self) -> str<'a> { self.x } fn me(self: Self) -> str<'b> { self.y } }
fn main() {}
");
    let r = regions(&p, "v");
    let s = r.split[0].as_ref().unwrap();
    assert!(s.held);
    assert_eq!((r.show(s.lts[0]), r.show(s.lts[1])), ("'a".to_string(), "'b".to_string()));
    assert_eq!(r.held[0].len(), 2);
    assert!(regions(&p, "w").split[0].as_ref().unwrap().held);
    let r = regions(&p, "b");
    assert!(!r.split[0].as_ref().unwrap().held);
    assert_eq!(r.own[0].len(), 2);
    // A tuple holding one isn't split (LT1's whole set, LD258).
    assert!(regions(&p, "tup").split[0].is_none());
    let r = regions(&p, "mk");
    assert!(r.split.iter().all(|s| s.is_none()));
    let (_, ls) = r.ret_split.unwrap();
    assert_eq!((r.show(ls[0]), r.show(ls[1])), ("'a".to_string(), "'b".to_string()));
    let r = regions(&p, "sw");
    let (_, ls) = r.ret_split.unwrap();
    assert_eq!((r.show(ls[0]), r.show(ls[1])), ("'b".to_string(), "'a".to_string()));
    // The receiver, by view and by value.
    assert!(regions(&p, "gx").split[0].as_ref().is_some_and(|s| s.held));
    assert!(regions(&p, "me").split[0].as_ref().is_some_and(|s| !s.held));
}

#[test]
fn elision_with_two() {
    // E1′: `*const Two` is `*'1 const Two<'2, '3>`.
    let p = ok("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }
fn n(t: *const Two) -> i64 { 0 }
fn mk(x: str) -> Two { Two { x: x, y: \"lit\" } }
impl Two { fn first(self) -> str { self.x } }
fn main() {}
");
    let r = regions(&p, "n");
    assert_eq!(r.own[0].len(), 1);
    assert_eq!(r.held[0].len(), 2);
    assert!(r.held[0].iter().all(|l| !r.own[0].contains(l)) && r.held[0][0] != r.held[0][1]);
    // e05: one candidate gives both of the result's elided lifetimes.
    let r = regions(&p, "mk");
    let (_, ls) = r.ret_split.unwrap();
    assert_eq!(ls[0], ls[1]);
    assert_eq!(ls[0], r.own[0][0]);
    // e02: E5, the receiver's own lifetime.
    let r = regions(&p, "first");
    assert!(r.by_regions);
    assert_eq!(r.ret, Ret::Labels(vec![r.own[0][0]]));
    // e01: a split candidate's several lifetimes are named.
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nfn x_of(t: *const Two) -> str { t.x }\nfn main() {}\n");
    assert_eq!(e, vec!["`x_of` returns a view, but its parameters have several lifetimes it could view: name the lifetime the result lives for"]);
    // e04: two candidates, main's error.
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nfn mk(x: str, y: str) -> Two { Two { x: x, y: y } }\nfn main() {}\n");
    assert_eq!(e.len(), 1);
    assert!(e[0].starts_with("`mk` returns a view (Two), but has 2 view parameters it could view (`x`, `y`)"), "{e:?}");
    // e06: `-> Self` with the `impl`'s two lifetimes named in the help.
    let f = compile("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nimpl<'a, 'b> Two<'a, 'b> { fn new(x: str<'a>, y: str<'b>) -> Self { Two { x: x, y: y } } }\nfn main() {}\n");
    let d = f.diags.list.iter().find(|d| !d.warning).unwrap();
    assert!(d.msg.starts_with("`Two.new` returns a view, but its parameters have several lifetimes"), "{}", d.msg);
    assert!(d.helps.iter().any(|h| h.contains("the `impl`'s lifetimes are `'a` and `'b`: write them on the result, `-> Two<'a, 'b>`")), "{:?}", d.helps);
    // e07: one of two written in a signature.
    let e = errors("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nfn gx<'a>(t: *const Two<'a>) -> str<'a> { t.x }\nfn main() {}\n");
    assert!(e.iter().any(|m| m == "`Two` takes 2 lifetimes (`'a`, `'b`): write both, or none to elide them"), "{e:?}");
}

#[test]
fn nothing_split_without_two_lifetimes() {
    // LT1's samples (lifetimes_tests.rs): no split, no split result, no
    // leaves.
    let p = ok("struct L<'a> { s: str }
fn len(s: str) -> i64 { s.len }
fn first(s: str, at: *i64) -> str { s }
fn pick(t: (str, str)) -> str { t.0 }
fn src_of(p: *const L) -> str { p.s }
fn keep(q: *str) -> i64 { 0 }
fn lit() -> str { \"x\" }
fn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a> { x }
fn bound<'a, 'b: 'a>(x: str<'a>, y: str<'b>) -> str<'a> { y }
fn held<'a>(p: *const L<'a>) -> str<'a> { p.s }
fn mk<'a>(s: str<'a>) -> L<'a> { L { s: s } }
impl<'a> L<'a> { fn get(self) -> str<'a> { self.s } }
fn main() {}
");
    assert!(p.lt_leaves.is_empty());
    for f in &p.funcs {
        if let Some(r) = f.regions.as_deref() {
            assert!(r.split.iter().all(|s| s.is_none()) && r.ret_split.is_none(), "{}", f.name);
        }
    }
    assert_eq!(regions(&p, "lit").ret, Ret::Labels(vec![STATIC]));
}

// ---- LT1b-2b: the checker ---------------------------------------------------

fn accepted(text: &str) {
    let e = errors(text);
    assert!(e.is_empty(), "{e:?}");
}

/// Refused, with an error starting with `msg` among the errors.
fn refused(text: &str, msg: &str) -> Vec<String> {
    let e = errors(text);
    assert!(e.iter().any(|m| m.starts_with(msg)), "no `{msg}` in {e:?}");
    e
}

/// The events of function `name`'s graph, as text.
fn events(p: &crate::hir::Program, name: &str) -> Vec<String> {
    let i = p.funcs.iter().position(|f| f.name == name || f.name.ends_with(&format!(".{name}"))).unwrap_or_else(|| panic!("no {name}"));
    crate::borrow::cfg_events(p, i, &std::collections::BTreeSet::new())
}

const TWO: &str = "struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\n";

#[test]
fn narrowing_reads_one_lifetimes_records() {
    // w05: a local's `'a` part outlives the `'b` text (an intersection with
    // the literal's records).
    accepted(&format!("{TWO}fn main() {{
    let s1 = format(\"x\");
    var r = \"\";
    {{ let s2 = format(\"y\"); let t = Two {{ x: s1[..], y: s2[..] }}; r = t.x; }}
    print(r, \"\\n\");
}}
"));
    // The `'b` part read keeps `s2` (refused).
    refused(&format!("{TWO}fn main() {{
    let s1 = format(\"x\");
    var r = \"\";
    {{ let s2 = format(\"y\"); let t = Two {{ x: s1[..], y: s2[..] }}; r = t.y; }}
    print(r, \"\\n\");
}}
"), "`s2` is dropped here");
    // The narrowing is the defining `Part`'s own field.
    let p = ok(&format!("{TWO}fn f(t: Two) -> i64 {{ let r = t.x; r.len }}\nfn main() {{ print(f(Two {{ x: \"a\", y: \"b\" }}), \"\\n\"); }}\n"));
    let ev = events(&p, "f");
    assert!(ev.iter().any(|e| e.starts_with("Part") && e.contains("narrow: Some([[0]])")), "{ev:?}");
    // A part read through a tuple parameter holding a `Two` is narrowed
    // too (`narrow_of` walks through the tuple to the split `Two`); the
    // tuple has no records of its own, so the narrowing finds the whole
    // set (LT1's: the tuple parameter isn't split, LD258).
    let p = ok(&format!("{TWO}fn f(t: (Two, i64)) -> i64 {{ let r = t.0.x; r.len }}\nfn main() {{ print(f((Two {{ x: \"a\", y: \"b\" }}, 1)), \"\\n\"); }}\n"));
    assert!(events(&p, "f").iter().any(|e| e.contains("narrow: Some([[0, 0]])")));
}

#[test]
fn split_parameters_placeholders_and_records() {
    // w10 (q95): the `'a` tokens' placeholder is read-only, `'o`'s writable;
    // the call passes `Ev::Args`.
    accepted("struct Token<'a> { text: str, at: i64 }
struct Lexer<'a> { src: str, pos: i64 }
impl Lexer {
    fn next(var self) -> Token {
        let start = self.pos;
        self.pos = self.src.len;
        Token { text: self.src[start..self.pos], at: start }
    }
}
struct Parser<'a, 'o> { lx: Lexer<'a>, out: *'o [dyn]i64 }
impl<'a, 'o> Parser<'a, 'o> {
    fn add(var self, k: Token<'a>, v: Token<'a>) { self.out.push(k.at); self.out.push(v.text.len); }
    fn run(var self) { let k = self.lx.next(); let v = self.lx.next(); self.add(k, v); }
}
fn main() {
    let text = format(\"key value\");
    var out: [dyn]i64 = [];
    var p = Parser { lx: Lexer { src: text[..], pos: 0 }, out: &out };
    p.run();
    print(out[0], \"\\n\");
}
");
    // A split view parameter's `ParamHeld` and a by-value one's `Param`:
    // two placeholders, `Held(t, 0)` and `Held(t, 1)`, each writable as its
    // lifetime's leaves are, and the records seeded (a complete family).
    let p = ok("struct Tok<'a> { s: str }
struct P<'a, 'o> { lx: Tok<'a>, out: *'o [dyn]i64, w: (str<'a>, []'o i64), n: i64 }
fn v<'a, 'o>(t: *P<'a, 'o>) -> str<'a> { t.lx.s }
fn r<'a, 'o>(t: *const P<'a, 'o>) -> str<'a> { t.lx.s }
fn b<'a, 'o>(t: P<'a, 'o>) -> str<'a> { t.lx.s }
fn main() {}
");
    let fid = |n: &str| p.funcs.iter().position(|f| f.name == n).unwrap();
    let (loans, recs) = crate::borrow::split_seed(&p, fid("v"), "t").unwrap();
    assert_eq!(loans, vec![(0, false), (1, true)]);
    assert_eq!(recs, vec![(vec![], vec![0, 1]), (vec![0], vec![0]), (vec![1], vec![1]), (vec![2], vec![0, 1]), (vec![2, 0], vec![0]), (vec![2, 1], vec![1])]);
    // Through a read-only view, neither writes.
    assert_eq!(crate::borrow::split_seed(&p, fid("r"), "t").unwrap().0, vec![(0, false), (1, false)]);
    // By value: the same two, in place of its own loan.
    let (loans, recs) = crate::borrow::split_seed(&p, fid("b"), "t").unwrap();
    assert_eq!(loans, vec![(0, false), (1, true)]);
    assert_eq!(recs.len(), 6);
}

#[test]
fn returned_per_lifetime() {
    // u05 accepted, u04 refused, by the part's lifetime.
    ok(&format!("{TWO}fn gx<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a> {{ t.x }}\nfn main() {{}}\n"));
    let e = refused(&format!("{TWO}fn gx<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a> {{ t.y }}\nfn main() {{}}\n"), "`gx`");
    assert_eq!(e, vec!["`gx` returns a view of `t.y`, which lives for `'b`, but its result lives for `'a`"]);
    // `'b: 'a`: the `'b` part at `'a`.
    ok(&format!("{TWO}fn gy<'a, 'b: 'a>(t: *const Two<'a, 'b>) -> str<'a> {{ t.y }}\nfn main() {{}}\n"));
    // s08: a constructor crossing lifetimes, per the result's lifetime.
    let e = refused(&format!("{TWO}fn mk<'a, 'b>(x: str<'a>, y: str<'b>) -> Two<'a, 'b> {{ Two {{ x: y, y: x }} }}\nfn main() {{}}\n"), "`mk`");
    assert!(e[0].starts_with("`mk` returns a view of what `y` views, which lives for `'b`, but its result lives for `'a`"), "{e:?}");
    // s10: a body swapping the parts.
    refused(&format!("{TWO}fn sw<'a, 'b>(t: Two<'a, 'b>) -> Two<'a, 'b> {{ Two {{ x: t.y, y: t.x }} }}\nfn main() {{}}\n"), "`sw` returns a view of `t.y`, which lives for `'b`, but its result lives for `'a`");
    // w14: swapped lifetimes, swapped parts.
    ok(&format!("{TWO}fn sw<'a, 'b>(t: Two<'a, 'b>) -> Two<'b, 'a> {{ Two {{ x: t.y, y: t.x }} }}\nfn main() {{}}\n"));
}

#[test]
fn call_results_records() {
    // w07: a constructor's result's parts carry their own lifetimes.
    let src = format!("{TWO}fn mk<'a, 'b>(x: str<'a>, y: str<'b>) -> Two<'a, 'b> {{ Two {{ x: x, y: y }} }}
fn main() {{
    let s1 = format(\"x\");
    var r = \"\";
    {{ let s2 = format(\"y\"); let t = mk(s1[..], s2[..]); r = t.x; print(t.y, \" \"); }}
    print(r, \"\\n\");
}}
");
    accepted(&src);
    let p = ok(&src);
    assert!(events(&p, "main").iter().any(|e| e.starts_with("Records")));
    // s09: the result's `'b` part read past its text.
    refused(&src.replace("r = t.x;", "r = t.y;"), "`s2` is dropped here");
}

#[test]
fn join_keeps_a_union() {
    // s20: a part assigned on one path of a loop; the join's records are
    // the union.
    refused(&format!("{TWO}fn main() {{
    let s1 = format(\"x\");
    var r = \"\";
    {{
        let s2 = format(\"y\");
        var t = Two {{ x: s1[..], y: s2[..] }};
        var i = 0;
        while i < 2 {{ r = t.x; if i == 0 {{ t.x = s2[..]; }} i += 1; }}
    }}
    print(r, \"\\n\");
}}
"), "`s2` is dropped here");
}

#[test]
fn static_per_lifetime() {
    // w12 accepted, s13 refused: LD31 reads the `'static` lifetime's set.
    let f = |a: &str| format!("{TWO}fn keep<'b>(t: *const Two<'static, 'b>) -> str<'static> {{ t.x }}
fn main() {{
    let s1 = format(\"x\");
    var r = \"\";
    {{ let s2 = format(\"y\"); let t = Two {{ x: {a}, y: s2[..] }}; r = keep(&t); }}
    print(r, \"\\n\");
}}
");
    accepted(&f("\"lit\""));
    let e = refused(&f("s1[..]"), "what `keep`");
    assert!(e[0].starts_with("what `keep`'s parameter `t` holds in `t.x` is `'static`"), "{e:?}");
}

#[test]
fn cross_part_stores_per_lifetime() {
    // w15 (LT1x's c07): a store within `'a` (c′).
    accepted("struct P<'a, 'b> { a: []'a const i64, b: []'a const i64, c: []'b const i64 }
impl<'a, 'b> P<'a, 'b> { fn same(var self) { self.a = self.b; } }
fn main() { let x = [1]; let y = [2]; let z = [3]; var p = P { a: x[..], b: y[..], c: z[..] }; p.same(); print(p.a[0], \"\\n\"); }
");
    // s05: across lifetimes, refused.
    let e = errors("struct P<'a, 'b> { a: []'a const i64, b: []'a const i64, c: []'b const i64 }
impl<'a, 'b> P<'a, 'b> { fn cross(var self) { self.a = self.c; } }
fn main() {}
");
    assert_eq!(e, vec!["can't store `self.c` in `self.a`: through `self`, a `P` may only take views of what it holds"]);
    let d = compile("struct P<'a, 'b> { a: []'a const i64, b: []'a const i64, c: []'b const i64 }
impl<'a, 'b> P<'a, 'b> { fn cross(var self) { self.a = self.c; } }
fn main() {}
");
    assert!(d.diags.list[0].notes.iter().any(|n| n.1.contains("may hold views of the other of `P`'s lifetimes than `self.a`'s")));
    // s26: a destination spanning both lifetimes, refused "not yet".
    let f = compile("struct P<'a, 'b> { p: (str<'a>, str<'b>), q: (str<'a>, str<'b>) }
fn f<'a, 'b>(x: *P<'a, 'b>) { x.p = x.q; }
fn main() {}
");
    let d = f.diags.list.iter().find(|d| !d.warning).unwrap();
    assert!(d.notes.iter().any(|n| n.1.contains("holds views of both of `P`'s lifetimes")), "{:?}", d.notes);
}

#[test]
fn no_lt1b2_events_without_two_lifetimes() {
    // §38.30.7 (3), B6: over LT1's, LT1x's and V-b1's run tests, no split
    // placeholder's narrowing and no records.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run");
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "kl")).collect();
    names.sort();
    let mut n = 0;
    for p in names.iter().filter(|p| {
        let s = p.file_name().unwrap().to_string_lossy();
        (s.starts_with("viewstructs") || s.starts_with("lifetimes") || s.starts_with("lts")) && !s.starts_with("lifetimes_two")
    }) {
        let text = std::fs::read_to_string(p).unwrap();
        if text.contains("// c:") || text.contains("import ") {
            continue;
        }
        let f = compile(&text);
        let Some(prog) = f.prog else { continue };
        assert!(prog.lt_leaves.is_empty());
        for i in 0..prog.funcs.len() {
            if prog.funcs[i].bodiless() {
                continue;
            }
            for e in crate::borrow::cfg_events(&prog, i, &std::collections::BTreeSet::new()) {
                assert!(!e.contains("narrow: Some") && !e.starts_with("Records"), "{}: {}: {e}", p.display(), prog.funcs[i].name);
            }
        }
        n += 1;
    }
    assert!(n > 40, "sampled {n}");
}

#[test]
fn split_result_from_one_view_argument() {
    // Review MINOR 1 (LD282): a split result of a method on a view of the
    // declaration is made per lifetime, also where the held class would
    // copy (`dup`), or permute (`flip`), what the receiver holds.
    let src = |read: &str| format!("{TWO}impl<'a, 'b> Two<'a, 'b> {{
    fn flip(self) -> Two<'b, 'a> {{ Two {{ x: self.y, y: self.x }} }}
    fn dup(self) -> Two<'a, 'b> {{ *self }}
}}
fn main() {{
    let s1 = format(\"x\");
    var r = \"\";
    {{ let s2 = format(\"y\"); let t = Two {{ x: s1[..], y: s2[..] }}; {read} }}
    print(r, \"\\n\");
}}
");
    accepted(&src("let f = t.dup(); r = f.x;"));
    accepted(&src("let f = t.flip(); r = f.y;"));
    refused(&src("let f = t.flip(); r = f.x;"), "`s2` is dropped here");
    refused(&src("let f = t.dup(); r = f.y;"), "`s2` is dropped here");
}

#[test]
fn trait_methods_route_whole() {
    // Review MINOR 2 (LD283): a trait method's result views all the
    // receiver holds (LT1's whole set), no "name it" error.
    let src = |part: &str| format!("trait Get {{ fn get(self) -> str; }}
{TWO}impl Get for Two {{ fn get(self) -> str {{ self.{part} }} }}
fn main() {{
    let s1 = format(\"x\");
    var r = \"\";
    {{ let s2 = format(\"y\"); let t = Two {{ x: s1[..], y: s2[..] }}; r = t.get(); }}
    print(r, \"\\n\");
}}
");
    refused(&src("x"), "`s2` is dropped here");
    let p = ok(&format!("trait Get {{ fn get(self) -> str; }}\n{TWO}impl Get for Two {{ fn get(self) -> str {{ self.x }} }}\nfn main() {{ let t = Two {{ x: \"x\", y: \"y\" }}; print(t.get(), \"\\n\"); }}\n"));
    assert!(p.funcs.iter().any(|f| f.name.ends_with("get")));
}

#[test]
fn counts_and_storage_lifetimes_told_once() {
    // Review MINOR 5: one count error, no elision error after it.
    let e = errors(&format!("{TWO}impl<'a> Two<'a> {{ fn f(self) -> i64 {{ 0 }} }}\nfn main() {{}}\n"));
    assert_eq!(e, vec!["`Two` takes 2 lifetimes (`'a`, `'b`): write both, or none to elide them"]);
    let e = errors(&format!("{TWO}fn mk<'a, 'b>(x: str<'a>, y: str<'b>) -> Two<'a> {{ Two {{ x: x, y: y }} }}\nfn main() {{}}\n"));
    assert_eq!(e, vec!["`Two` takes 2 lifetimes (`'a`, `'b`): write both, or none to elide them"]);
    // Core NIT 1: a lifetime on E3′'s static `str` or in a function type.
    let e = errors("struct P<'a, 'b> { s: []'a const str<'b> }\nfn main() {}\n");
    assert_eq!(e, vec!["`'b` on a `str` kept in storage: Kl doesn't take a lifetime there yet"]);
    let e = errors("struct P<'a, 'b> { x: str<'a>, f: fn(str<'b>) -> i64 }\nfn main() {}\n");
    assert_eq!(e, vec!["`'b` in a function type: Kl doesn't take a lifetime there yet"]);
    // Two lifetimes and no view: both go.
    let e = errors("struct P<'a, 'b> { n: i64 }\nfn main() {}\n");
    assert_eq!(e, vec!["`P` declares `<'a, 'b>` but holds no view: remove both"]);
}

#[test]
fn verify1_items() {
    // MINOR 1 (LD289): a split result from a non-split view struct
    // argument goes to V-b1's held class first, as before LD282.
    accepted("struct Q<'a> { w: *[dyn]i64, r: []const i64 }
struct P<'a, 'b> { w: *'a [dyn]i64, r: []'b const i64 }
fn repack<'a>(q: *Q<'a>) -> P<'a, 'a> { P { w: q.w, r: q.r } }
fn use_it<'a, 'b>(p: *P<'a, 'b>) -> i64 { p.w.push(3); p.r[0] }
fn main() {
    var v1: [dyn]i64 = [];
    var v2: [dyn]i64 = [];
    v2.push(7);
    var q = Q { w: &v1, r: v2[..] };
    var p = repack(&q);
    print(use_it(&p), \" \", v1.len, \"\\n\");
}
");
    // NIT 1 (LD290): a declared `'_`.
    let e = errors("struct P<'_, 'b> { x: str<'b> }\nfn main() {}\n");
    assert_eq!(e, vec!["`'_` can't be declared: name `P`'s lifetime (`'a`, `'b`)"]);
    // NIT 3 (LD291): two candidates, one error.
    let e = errors(&format!("{TWO}impl<'a, 'b> Two<'a, 'b> {{ fn g(o: *const Two, p: *const Two) -> Two {{ *o }} }}\nfn main() {{}}\n"));
    assert_eq!(e.len(), 1, "{e:?}");
}
