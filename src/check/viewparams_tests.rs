//! Unit tests of V-a's verdicts (milestone V-a, plan §32.4, §32.16): the
//! library's (§32.4.2), the walk's forms (rule 2' (a)–(h) accepted, each
//! listed refusal refused), rule 1', the fixpoint (mutual recursion, a
//! parameter given to a non-admitting one), structs and their `impl`s,
//! traits' `Self`, and `closure_held`/`view_targets` on instances.

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};
use crate::types::ParamOf;

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    super::viewparams::FORCE.with(|f| f.set(true));
    let out = front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false);
    super::viewparams::FORCE.with(|f| f.set(false));
    out
}

fn ok(text: &str) -> crate::hir::Program {
    let f = compile(text);
    match f.prog {
        Some(p) => p,
        None => panic!("{}", f.diags.render_all(&f.src)),
    }
}

/// The verdict of the parameter named `pname` of the item whose name (a
/// function's key, a struct's, a trait's) is `item`: Some(true) when it
/// admits views.
fn verdict(p: &crate::hir::Program, item: &str, pname: &str) -> Option<bool> {
    let v = p.view_verdicts.as_ref().expect("verdicts worked out");
    for (q, r) in &v.admits {
        let pd = &p.params[*q];
        if pd.name != pname {
            continue;
        }
        let owner = match pd.of {
            ParamOf::Func(f) => p.funcs[f].name.clone(),
            ParamOf::Struct(s) => p.structs[s].name.clone(),
            ParamOf::Enum(e) => p.enums[e].name.clone(),
            ParamOf::Trait(t) | ParamOf::TraitParam(t) => p.traits.defs[t.0].name.clone(),
            ParamOf::TraitImpl(i) => format!("impl {}", crate::types::TypeDisplay { ty: &p.traits.impls[i].ty, defs: p.defs() }),
            _ => continue,
        };
        if owner == item || owner.ends_with(&format!(".{item}")) {
            return Some(r.is_none());
        }
    }
    None
}

fn admits(p: &crate::hir::Program, item: &str, pname: &str) -> bool {
    match verdict(p, item, pname) {
        Some(v) => v,
        None => {
            let v = p.view_verdicts.as_ref().unwrap();
            let names: Vec<String> = v.admits.keys().filter_map(|q| match p.params[*q].of { ParamOf::Trait(t) => Some(p.traits.defs[t.0].name.clone()), _ => None }).collect();
            panic!("no verdict for `{pname}` of `{item}`; traits' {names:?}")
        }
    }
}

fn reason(p: &crate::hir::Program, item: &str, pname: &str) -> String {
    let v = p.view_verdicts.as_ref().unwrap();
    for (q, r) in &v.admits {
        let pd = &p.params[*q];
        if pd.name == pname && matches!(pd.of, ParamOf::Func(f) if p.funcs[f].name == item) {
            return r.as_ref().map(|x| x.1.clone()).unwrap_or_default();
        }
    }
    String::new()
}

#[test]
fn library_verdicts() {
    let p = ok("fn main() { let a: i64 = (0..3).map(|x| x).sum(); print(a, \"\\n\"); }\n");
    library(&p);
}

/// Milestone E (plan §35.7.1, invariant 6, the verification's m1'): with
/// E's library loaded and a program's `from_iter` that keeps its iterator,
/// every verdict of V-a's library is as before, and E's new ones are as
/// designed: `collect`'s body and the rules' functions out of the
/// fixpoint.
#[test]
fn library_verdicts_e() {
    let p = ok("\
struct Keep<I> { it: I, live: bool }
impl<I> Drop for Keep<I> { fn drop(var self) {} }
struct Bag { n: i64 }
impl FromIterator<i64> for Bag {
    fn from_iter<I: Iterator<Item = i64>>(it: I) -> Bag { let k = Keep { it: it, live: true }; Bag { n: 1 } }
}
fn main() { let v: [dyn]i64 = (0..3).rev().collect(); let b: Bag = (0..2).collect(); print(v, b.n, \"\\n\"); }
");
    library(&p);
    assert!(admits(&p, "Iterator", "Self"), "Iterator's Self, `collect`'s body left out");
    assert!(admits(&p, "DoubleEndedIterator", "Self"), "DoubleEndedIterator's Self");
    assert_eq!(verdict(&p, "$iter.Rev", "I").or_else(|| verdict(&p, "Rev", "I")), Some(true), "Rev's I");
    assert_eq!(verdict(&p, "FromIterator", "A"), Some(false), "FromIterator's A (a bound's binding)");
    for f in ["$iter.collect_option", "$iter.collect_result"] {
        assert_eq!(verdict(&p, f, "I"), Some(true), "{f}'s I, by fiat");
        assert_eq!(verdict(&p, f, "A"), Some(false), "{f}'s A");
        assert_eq!(verdict(&p, f, "V"), Some(false), "{f}'s V");
    }
    assert_eq!(verdict(&p, "$iter.collect_result", "E"), Some(false));
    // The program's keeping `from_iter`'s `I`: it doesn't admit.
    let v = p.view_verdicts.as_ref().unwrap();
    // The three `impl`s' `from_iter`: klc's `[dyn]T` and `String` ones
    // admit, the program's `Bag` one doesn't.
    let mut impls: Vec<bool> = v.admits.iter().filter(|(q, _)| p.params[**q].name == "I" && matches!(p.params[**q].of, ParamOf::Func(f) if p.funcs[f].name.starts_with("impl#") && p.funcs[f].name.ends_with("::from_iter"))).map(|(_, r)| r.is_none()).collect();
    impls.sort();
    assert_eq!(impls, vec![false, true, true], "the `from_iter`s' `I`");
}

fn library(p: &crate::hir::Program) {
    // `Iterator`'s `Self`, in every method.
    assert!(admits(p, "Iterator", "Self"), "Iterator's Self");
    // The adapters' closure parameters and `I`.
    for (s, ps) in [
        ("Map", &["I", "F"][..]),
        ("Filter", &["I", "P"]),
        ("FilterMap", &["I", "F"]),
        ("TakeWhile", &["I", "P"]),
        ("SkipWhile", &["I", "P"]),
        ("MapWhile", &["I", "F"]),
        ("Inspect", &["I", "F"]),
        ("FlatMap", &["I", "F"]),
        ("Scan", &["I", "F"]),
        ("Enumerate", &["I"]),
        ("Zip", &["A", "B"]),
        ("Chain", &["A", "B"]),
        ("Take", &["I"]),
        ("Skip", &["I"]),
        ("StepBy", &["I"]),
        ("Peekable", &["I"]),
    ] {
        for q in ps {
            let name = format!("$iter.{s}");
            let v = verdict(p, &name, q).or_else(|| verdict(p, s, q));
            assert_eq!(v, Some(true), "{s}'s {q}");
        }
    }
    // Not admitting, by design: the items.
    for (s, q) in [("Map", "B"), ("FilterMap", "B"), ("MapWhile", "B"), ("Scan", "B"), ("Peekable", "T"), ("FlatMap", "U"), ("Scan", "St"), ("IntoIter", "T"), ("BoxIter", "T")] {
        let name = format!("$iter.{s}");
        let v = verdict(p, &name, q).or_else(|| verdict(p, s, q));
        assert_eq!(v, Some(false), "{s}'s {q} shouldn't admit views");
    }
    // The provided methods' closure parameters.
    for m in ["map", "filter", "filter_map", "take_while", "skip_while", "map_while", "inspect", "flat_map", "scan"] {
        let item = format!("Iterator::{m}");
        let f = verdict(p, &item, "F").or_else(|| verdict(p, &item, "P"));
        assert_eq!(f, Some(true), "{m}'s closure parameter");
    }

}

#[test]
fn walk_forms() {
    let src = "\
struct Button<F> { on_press: F, n: i64 }
struct Bad<T> { v: [dyn]T }
fn bind<T>(x: T) -> T { let y = x; var z = y; z }
fn pass<T>(x: T) -> T { bind(x) }
fn lit<T>(x: T) -> Button<T> { Button { on_press: x, n: 1 } }
fn opt<T>(x: T) -> Option<T> { Some(x) }
fn view<T>(x: T) -> i64 { let p = &x; 0 }
fn sw<T>(a: *T, b: *T) { swap(a, b); }
fn set<T>(a: *Button<T>, f: T) { a.on_press = f; }
fn dropped<T>(x: T) { drop(x); }
fn calls<F: Fn() -> i64>(f: F) -> i64 { f() }
fn cap<F: Fn() -> i64>(f: F) -> i64 { let g = move || f() + 1; g() }
fn boxed<T>(x: T) -> box T { var b = alloc(T); *b = x; b }
fn arr<T>(x: T) -> [dyn]T { var v: [dyn]T = []; append(&v, x); v }
fn sized<T>(x: T) -> i64 { size_of(T) }
fn taken<T>(x: *T) -> T { take(x) }
fn bad_field<T>(x: T) -> i64 { let e: [dyn]T = []; let b = Bad { v: e }; 0 }
fn keepit<T>(x: T) { var v: [dyn]T = []; append(&v, x); }
fn gives<T>(x: T) { keepit(x); }
fn ping<T>(n: i64, x: T) -> T { if n > 0 { pong(n - 1, x) } else { x } }
fn pong<T>(n: i64, x: T) -> T { if n > 0 { ping(n - 1, x) } else { x } }
fn bound<T: From<T>>(x: T) -> T { x }
fn dup<F: Fn() -> i64>(f: F) -> i64 { let mk = move || move || f() + 1; mk()() }
fn main() {
    print(bind(1), pass(2), lit(3).n, opt(4).unwrap(), view(5), calls(|| 6), cap(|| 7), *boxed(8), arr(9)[0], sized(10), ping(2, 12), \"\\n\");
    var a = 1; var b = 2; sw(&a, &b); var bt = Button { on_press: 1, n: 0 }; set(&bt, 3); dropped(4); var t = 5; let u = taken(&t); let z = bad_field(1); let y = bound(1); let w = dup(|| 1); gives(1);
}
";
    let p = ok(src);
    for f in ["bind", "pass", "lit", "opt", "view", "sw", "set", "dropped", "ping", "pong"] {
        assert!(admits(&p, f, "T"), "{f}'s T should admit: {}", reason(&p, f, "T"));
    }
    for f in ["calls", "cap"] {
        assert!(admits(&p, f, "F"), "{f}'s F should admit: {}", reason(&p, f, "F"));
    }
    for f in ["boxed", "arr", "sized", "taken", "gives", "bound"] {
        assert!(!admits(&p, f, "T"), "{f}'s T shouldn't admit");
    }
    assert!(!admits(&p, "dup", "F"), "dup's F: a closure returning a closure that holds it (VA23)");
    assert!(admits(&p, "Button", "F"));
    assert!(!admits(&p, "Bad", "T"));
    assert!(reason(&p, "gives", "T").contains("keepit"), "{}", reason(&p, "gives", "T"));
}

#[test]
fn structs_and_impls() {
    let src = "\
struct Button<F> { on_press: F, presses: i64 }
impl<F: FnMut(i64)> Button<F> {
    fn press(var self, by: i64) { self.presses += 1; self.on_press(by); }
}
struct Keeper<F> { f: F }
impl<F: Fn()> Keeper<F> {
    fn stash(self: Self) -> [dyn]F { var v: [dyn]F = []; append(&v, self.f); v }
}
struct One<T> { x: Option<T> }
impl<T: Copy> Iterator for One<T> {
    type Item = T;
    fn next(var self) -> Option<T> { let x = self.x; self.x = None; x }
}
struct Guard<F> { f: F }
impl<F> Drop for Guard<F> { fn drop(var self) {} }
fn main() {
    var n = 0;
    var b = Button { on_press: move |x: i64| n += x, presses: 0 };
    b.press(1);
    let k = Keeper { f: || {} };
    let o = One { x: Some(1) };
    let g = Guard { f: 1 };
}
";
    let p = ok(src);
    assert!(admits(&p, "Button", "F"));
    assert!(!admits(&p, "Keeper", "F"), "Keeper keeps its F in an `impl`");
    assert!(!admits(&p, "One", "T"), "One's T is its Item (VA7)");
    assert!(!admits(&p, "Guard", "F"), "Guard has a Drop (VA8)");
}

#[test]
fn closure_held_types() {
    let p = ok("struct W<F> { f: F, n: i64 }\nfn main() {\n    var n = 1;\n    let s = \"x\";\n    let c = || n + 1;\n    let w = W { f: 1, n: 2 };\n    print(c(), w.n, s, \"\\n\");\n}\n");
    let d = p.defs();
    let mut saw = false;
    for (id, s) in p.structs.iter().enumerate() {
        if s.closure.is_some() {
            let t = crate::types::Type::Struct(id);
            if crate::types::view_like(&t, &d) {
                assert!(crate::types::closure_held(&t, &d));
                saw = true;
            }
        }
    }
    assert!(saw, "a view closure");
    assert!(!crate::types::closure_held(&crate::types::Type::Str, &d));
}
