//! Unit tests of milestone LT1x (plan §38.28): cross-part stores and the
//! merge. LT1x-a's (the summary, the merge, the gates) seed the xpart
//! functions by name (`borrow::TEST_XPART`, the seeding hook §38.28.7
//! asks for), so they hold with no R1; LT1x-b's are R1's verdicts.

use std::collections::BTreeSet;

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false)
}

/// The errors' messages (each with its notes).
fn errors(text: &str) -> Vec<String> {
    compile(text).diags.list.iter().filter(|d| !d.warning).map(|d| std::iter::once(d.msg.clone()).chain(d.notes.iter().map(|n| n.1.clone())).collect::<Vec<_>>().join(" | ")).collect()
}

fn accepted(text: &str) {
    let f = compile(text);
    assert!(f.prog.is_some(), "refused:\n{}", f.diags.render_all(&f.src));
}

fn refused(text: &str) -> Vec<String> {
    let e = errors(text);
    assert!(!e.is_empty(), "accepted");
    e
}

/// Seed these functions as xpart (LT1x-a's hook).
fn seed(names: &[&str]) {
    crate::borrow::TEST_XPART.with(|t| *t.borrow_mut() = names.iter().map(|s| s.to_string()).collect());
    crate::borrow::XPART_TRACE.with(|t| t.borrow_mut().clear());
    crate::loans::MERGE_TRACE.with(|t| t.borrow_mut().clear());
}

/// Each `check_with`'s xpart set and pass 2's rechecks, in order.
fn xtrace() -> Vec<(String, BTreeSet<String>)> {
    crate::borrow::XPART_TRACE.with(|t| t.borrow().clone())
}

/// The locals forgotten at the merges of function `f` (each merge the
/// check steps over, in its last pass).
fn forgotten(f: &str) -> Vec<BTreeSet<String>> {
    crate::loans::MERGE_TRACE.with(|t| t.borrow().iter().filter(|(n, _)| n == f).map(|(_, g)| g.clone()).collect())
}

const S_TOUCH: &str = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }
impl S { fn touch(var self) -> i64 { self.r1[0] } }
fn f(t: (*[dyn]i64, *const i64)) -> i64 {
    t.0.push(5); t.0.push(6); t.0.push(7); t.0.push(8); t.0.push(9);
    *t.1
}
";

/// c06's control (g09): TH's records keep `t.0.r1` apart from `t.1`
/// across `touch`; with `touch` xpart, the merge forgets them (c06).
#[test]
fn merge_forgets_lent_tuple() {
    let prog = format!(
        "{S_TOUCH}
fn main() {{
    var v1: [dyn]i64 = []; v1.push(1);
    var v2: [dyn]i64 = []; v2.push(2);
    var v3: [dyn]i64 = []; v3.push(3);
    var t = (S {{ r1: &v1, r2: &v2 }}, &v3);
    print(t.0.touch(), \"\\n\");
    let r: *const i64 = &t.0.r1[0];
    print(f((t.1, r)), \"\\n\");
}}
"
    );
    seed(&[]);
    accepted(&prog);
    assert!(xtrace().iter().all(|(k, x)| k == "xpart" && x.is_empty()), "no xpart function, no pass 2: {:?}", xtrace());
    seed(&["touch"]);
    refused(&prog);
    let tr = xtrace();
    assert!(tr.iter().any(|(k, x)| k == "pass 2" && x.contains("main")), "{tr:?}");
    assert!(forgotten("main").iter().all(|g| g.contains("t")), "{:?}", forgotten("main"));
}

/// m2 (s03's shape): `s` is lent only through `o`'s held view; the lent
/// closure reaches it through `o`'s set `{&s}`.
#[test]
fn merge_closure_reaches_held_chain() {
    let prog = format!(
        "{S_TOUCH}
struct O2<'a> {{ sv: *S, n: i64 }}
impl O2 {{ fn m2(var self) -> i64 {{ self.sv.touch() }} }}
fn main() {{
    var v1: [dyn]i64 = []; v1.push(1);
    var v2: [dyn]i64 = []; v2.push(2);
    var v3: [dyn]i64 = []; v3.push(3);
    var s = S {{ r1: &v1, r2: &v2 }};
    var o = O2 {{ sv: &s, n: 0 }};
    print(o.m2(), \"\\n\");
    var t = (s, &v3);
    let r: *const i64 = &t.0.r1[0];
    print(f((t.1, r)), \"\\n\");
}}
"
    );
    seed(&[]);
    accepted(&prog);
    seed(&["touch"]);
    let _ = errors(&prog);
    let x = xtrace();
    assert!(x.iter().any(|(k, s)| k == "xpart" && s.contains("touch") && s.iter().any(|n| n.ends_with("m2"))), "m2 is xpart: {x:?}");
    let g = forgotten("main");
    assert!(!g.is_empty() && g.iter().all(|g| g.contains("o") && g.contains("s")), "{g:?}");
}

/// w14: a tuple sharing no loan with what `lx.touch()` lends keeps its
/// records (the precise merge, LD150 as revised).
#[test]
fn merge_keeps_unrelated_tuple() {
    let prog = format!(
        "{S_TOUCH}
fn main() {{
    var v1: [dyn]i64 = []; v1.push(1);
    var v2: [dyn]i64 = []; v2.push(2);
    var v3: [dyn]i64 = []; v3.push(3);
    var v4: [dyn]i64 = []; v4.push(4);
    let c: *const [dyn]i64 = &v1;
    var t = (c, &v3);
    var s = S {{ r1: &v2, r2: &v4 }};
    print(s.touch(), \"\\n\");
    let r: *const i64 = &t.0[0];
    print(f((t.1, r)), \"\\n\");
}}
"
    );
    seed(&["touch"]);
    accepted(&prog);
    let g = forgotten("main");
    assert!(!g.is_empty(), "a merge in main");
    assert!(g.iter().all(|g| g.contains("s") && !g.contains("t")), "{g:?}");
}

/// The merge keeps origins and values: a Vbf-23 store-back after an xpart
/// call (w11's shape) is still accepted; and it keeps loan sets: a push
/// while the tuple holds a view of the vector is still refused.
#[test]
fn merge_keeps_origins_and_sets() {
    let prog = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }
impl S { fn touch(var self) -> i64 { self.r1[0] } }
struct O<'a> { s: S, w: *[dyn]i64 }
impl O { fn m(var self) { let x = self.s.r2; print(self.s.touch(), \"\\n\"); self.s.r2 = x; self.w.push(7); } }
fn main() {
    var v1: [dyn]i64 = []; v1.push(1);
    var v2: [dyn]i64 = []; v2.push(2);
    var v3: [dyn]i64 = []; v3.push(3);
    var o = O { s: S { r1: &v1, r2: &v2 }, w: &v3 };
    o.m();
    print(o.s.r1[0], \" \", o.s.r2[0], \"\\n\");
}
";
    seed(&["touch"]);
    accepted(prog);
    assert!(!forgotten("m").is_empty() || forgotten("O::m").len() + forgotten("impl#0::m").len() > 0 || crate::loans::MERGE_TRACE.with(|t| t.borrow().iter().any(|(n, _)| n.ends_with("m"))), "a merge in `m`");
    let sets = format!(
        "{S_TOUCH}
fn main() {{
    var v1: [dyn]i64 = []; v1.push(1);
    var v2: [dyn]i64 = []; v2.push(2);
    var t = (S {{ r1: &v1, r2: &v2 }}, 0);
    print(t.0.touch(), \"\\n\");
    v2.push(3);
    print(t.0.r2[0], \"\\n\");
}}
"
    );
    seed(&[]);
    refused(&sets);
    seed(&["touch"]);
    refused(&sets);
}

/// A join of a merged and an unmerged path keeps no forgotten record (s06's
/// shape, a branch).
#[test]
fn merge_survives_join() {
    let body = |call: &str| {
        format!(
            "{S_TOUCH}
fn main() {{
    var v1: [dyn]i64 = []; v1.push(1);
    var v2: [dyn]i64 = []; v2.push(2);
    var v3: [dyn]i64 = []; v3.push(3);
    var t = (S {{ r1: &v1, r2: &v2 }}, &v3);
    var i = 0;
    while i < 2 {{ if i == 1 {{ {call} }} i += 1; }}
    let r: *const i64 = &t.0.r1[0];
    print(f((t.1, r)), \"\\n\");
}}
"
        )
    };
    seed(&["touch"]);
    accepted(&body("i += 0;"));
    refused(&body("print(t.0.touch(), \"\\n\");"));
}

/// The summary: through a chain, a cycle (recursion), a template, and
/// `vs_impl_fn` (a trait method called with a view struct as `Self`).
#[test]
fn summary_closure() {
    let prog = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }
trait Tr { fn mstep(var self); }
impl Tr for S { fn mstep(var self) { } }
fn bottom(s: *S) { }
fn rec(s: *S, n: i64) { if n > 0 { rec(s, n - 1); } else { bottom(s); } }
fn mid(s: *S) { rec(s, 2); }
fn top(s: *S) { mid(s); }
fn gen<T>(s: *S, x: T) { bottom(s); }
fn viaimpl(s: *S) { s.mstep(); }
fn other(s: *S) { }
fn main() {
    var v1: [dyn]i64 = []; v1.push(1);
    var s = S { r1: &v1, r2: &v1 };
    top(&s);
    gen(&s, 1);
    viaimpl(&s);
    other(&s);
}
";
    seed(&["bottom", "mstep"]);
    accepted(prog);
    let x = xtrace();
    let first = &x.iter().find(|(k, _)| k == "xpart").expect("an xpart set").1;
    for n in ["bottom", "rec", "mid", "top", "gen", "viaimpl", "main"] {
        assert!(first.contains(n), "{n} is xpart: {first:?}");
    }
    assert!(!first.contains("other"), "{first:?}");
    // (Mono's recheck: the instance of `gen` is xpart as its template is,
    // and `main`, calling it, merges again: LD163.)
    let mono = x.iter().filter(|(k, _)| k == "xpart").nth(1).map(|x| x.1.clone()).unwrap_or_default();
    assert!(mono.iter().any(|n| n.starts_with("gen") && n != "gen") || mono.contains("main"), "mono's recheck inherits: {x:?}");
    assert!(x.iter().filter(|(k, s)| k == "pass 2" && s.contains("main")).count() >= 2, "main merges in the check and in mono's recheck: {x:?}");
}

/// R3: an xpart function's value, and its call in a closure's body, an
/// `impl`'s method, a `Drop`, a trait's provided body (reached by `dyn`,
/// s20) or an `export fn`, are refused.
#[test]
fn gates() {
    let head = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }
impl S { fn perm2(var self) { } }
";
    let main_s = "    var v1: [dyn]i64 = []; v1.push(1);\n    var s = S { r1: &v1, r2: &v1 };\n";
    seed(&["perm2"]);
    // A plain caller: fine.
    accepted(&format!("{head}fn g(s: *S) {{ s.perm2(); }}\nfn main() {{\n{main_s}    g(&s);\n}}\n"));
    // A function value.
    let e = refused(&format!("{head}fn g(s: *S) {{ s.perm2(); }}\nfn main() {{\n{main_s}    let h: fn(*S) = g;\n    h(&s);\n}}\n"));
    assert!(e.iter().any(|m| m.contains("`g` stores into one of its parameter's parts from another, which a function type can't say")), "{e:?}");
    // A closure's body.
    let e = refused(&format!("{head}fn main() {{\n{main_s}    var c = || s.perm2();\n    c();\n}}\n"));
    assert!(e.iter().any(|m| m.contains("a closure can't call `S.perm2`") || m.contains("a closure can't call")), "{e:?}");
    // An `impl`'s method.
    let e = refused(&format!("{head}trait Tr {{ fn go(self, s: *S); }}\nstruct U {{ n: i64 }}\nimpl Tr for U {{ fn go(self, s: *S) {{ s.perm2(); }} }}\nfn main() {{\n{main_s}    let u = U {{ n: 0 }};\n    u.go(&s);\n}}\n"));
    assert!(e.iter().any(|m| m.contains("is a `Tr` method: it can't call")), "{e:?}");
    // A `Drop`.
    let e = refused(&format!("{head}struct O2<'a> {{ sv: *S, n: i64 }}\nimpl Drop for O2 {{ fn drop(var self) {{ self.sv.perm2(); }} }}\nfn main() {{\n{main_s}    {{ var o = O2 {{ sv: &s, n: 7 }}; o.n = 1; }}\n}}\n"));
    assert!(e.iter().any(|m| m.contains("is a `Drop` method: it can't call")), "{e:?}");
    // A trait's provided body, reached by `dyn` (s20).
    let e = refused(&format!("{head}trait Stepper {{ fn step(self, s: *S) {{ s.perm2(); }} }}\nstruct U {{ n: i64 }}\nimpl Stepper for U {{}}\nfn main() {{\n{main_s}    let u = U {{ n: 0 }};\n    {{ let d: *const dyn Stepper = &u; d.step(&s); }}\n}}\n"));
    assert!(e.iter().any(|m| m.contains("is `Stepper`'s provided method: it can't call")), "{e:?}");
    // An `export fn`.
    let e = refused(&format!("{head}export fn ex(s: *S) {{ s.perm2(); }}\nfn main() {{\n{main_s}    ex(&s);\n}}\n"));
    assert!(e.iter().any(|m| m.contains("is an exported function: it can't call")), "{e:?}");
}

/// `is_trait_method` sees an instance of a trait's provided body, whose
/// `trait_decl` is None (the review's MAJOR 1).
#[test]
fn provided_body_instance_is_trait_method() {
    let f = compile(
        "trait Stepper { fn step(self) -> i64 { 1 } }
struct U { n: i64 }
impl Stepper for U {}
fn plain(n: i64) -> i64 { n }
fn main() { let u = U { n: 0 }; print(u.step() + plain(1), \"\\n\"); }
",
    );
    let p = f.prog.expect("accepted");
    let d = p.defs();
    let provided: Vec<usize> = (0..p.funcs.len()).filter(|&i| crate::types::trait_method_of(i, &d).is_some() && p.funcs[i].name.ends_with("step")).collect();
    assert!(!provided.is_empty());
    let insts: Vec<usize> = (0..p.funcs.len()).filter(|&i| p.funcs[i].inst.as_ref().is_some_and(|(b, _)| provided.contains(b))).collect();
    assert!(!insts.is_empty(), "an instance of the provided body");
    for i in insts {
        assert!(p.funcs[i].trait_decl.is_none(), "its trait_decl is None");
        assert!(p.is_trait_method(i), "but it is a trait's method");
    }
    let plain = (0..p.funcs.len()).find(|&i| p.funcs[i].name == "plain").unwrap();
    assert!(!p.is_trait_method(plain));
}

/// X6: with no xpart function called, a graph is the same, event for
/// event, as with none at all (over a sample of tests/run).
#[test]
fn empty_xpart_same_graph() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run");
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "kl")).collect();
    names.sort();
    let mut n = 0;
    for p in names.iter().filter(|p| {
        let s = p.file_name().unwrap().to_string_lossy();
        s.starts_with("viewstructs") || s.starts_with("lifetimes") || s.starts_with("tuple")
    }) {
        let text = std::fs::read_to_string(p).unwrap();
        if text.contains("// c:") || text.contains("import ") {
            continue;
        }
        seed(&[]);
        let f = compile(&text);
        let Some(prog) = f.prog else { continue };
        // (A set of functions nothing calls: `main`.)
        let never: BTreeSet<usize> = [prog.main].into_iter().collect();
        for i in 0..prog.funcs.len() {
            if prog.funcs[i].bodiless() {
                continue;
            }
            assert_eq!(crate::borrow::cfg_events(&prog, i, &BTreeSet::new()), crate::borrow::cfg_events(&prog, i, &never), "{}: {}", p.display(), prog.funcs[i].name);
        }
        n += 1;
    }
    assert!(n > 20, "sampled {n}");
}
