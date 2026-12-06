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
    assert!(!forgotten("main").is_empty() && forgotten("main").iter().all(|g| g.contains("t")), "{:?}", forgotten("main"));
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
    assert!(x.iter().any(|(k, s)| k == "xpart" && s.iter().any(|n| n.ends_with("touch")) && s.iter().any(|n| n.ends_with("m2"))), "m2 is xpart: {x:?}");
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
    assert!(!forgotten("O::m").is_empty(), "a merge in `O::m`: {:?}", crate::loans::MERGE_TRACE.with(|t| t.borrow().clone()));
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
    // (Unseeded, the call is no merge: accepted.)
    seed(&[]);
    accepted(&body("print(t.0.touch(), \"\\n\");"));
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
    // (Mono's recheck, debug builds only: it inherits the program's xpart
    // set, its instance of `gen` is xpart as the template is, and `main`,
    // calling it, merges again: LD163.)
    if cfg!(debug_assertions) {
        let xs: Vec<&BTreeSet<String>> = x.iter().filter(|(k, _)| k == "xpart").map(|x| &x.1).collect();
        assert_eq!(xs.len(), 2, "the check and mono's recheck: {x:?}");
        assert!(xs[1].contains("main") && xs[1].contains("gen"), "mono's recheck inherits: {x:?}");
        assert!(x.iter().filter(|(k, s)| k == "pass 2" && s.contains("main")).count() >= 2, "main merges in the check and in mono's recheck: {x:?}");
    }
}

/// R3: an xpart function's value, and its call in a closure's body, an
/// `impl`'s method, a `Drop`, a trait's provided body (reached by `dyn`,
/// s20) or an `export fn`, are refused.
#[test]
fn gates() {
    let head = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }
impl S { fn perm2(var self) { self.r1 = self.r2; } }
";
    let main_s = "    var v1: [dyn]i64 = []; v1.push(1);\n    var s = S { r1: &v1, r2: &v1 };\n";
    seed(&["perm2"]);
    // A plain caller: fine.
    accepted(&format!("{head}fn g(s: *S) {{ s.perm2(); }}\nfn main() {{\n{main_s}    g(&s);\n}}\n"));
    // A function value.
    let e = refused(&format!("{head}fn g(s: *S) {{ s.perm2(); }}\nfn main() {{\n{main_s}    let h: fn(*S) = g;\n    h(&s);\n}}\n"));
    assert!(e.iter().any(|m| m.contains("`g` can't be a function value: it calls `S.perm2`, which stores into one of its parameter's parts from another, which a function type can't say")), "{e:?}");
    // A global's value and a constant's (the fix round's B1).
    let e = refused(&format!("{head}fn g(s: *S) {{ s.perm2(); }}\nvar G: fn(*S) = g;\nfn main() {{\n{main_s}    G(&s);\n}}\n"));
    assert!(e.iter().any(|m| m.contains("`g` can't be a global's or a constant's value: it calls `S.perm2`")), "{e:?}");
    let e = refused(&format!("{head}trait HasF {{ let F: fn(*S); }}\nstruct K {{ n: i64 }}\nimpl HasF for K {{ let F: fn(*S) = S.perm2; }}\nfn main() {{\n{main_s}    let h = K.F;\n    h(&s);\n}}\n"));
    assert!(e.iter().any(|m| m.contains("can't be a global's or a constant's value: it stores into one of its parameter's parts")), "{e:?}");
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
    let e = refused(&format!("{head}export fn ex() -> i64 {{\n{main_s}    s.perm2();\n    s.r1[0]\n}}\nfn main() {{ print(ex(), \"\\n\"); }}\n"));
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
        // (A set of functions nothing calls, `main`, against the empty set:
        // a merge is emitted only at a call of a member. That the graph
        // under the empty set is LT1's is cmp.py's to show, X6.)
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

// ---- LT1x-b: R1, the cross-part store --------------------------------------

const LEXER: &str = "struct Lexer<'a> { src: str, pos: i64, peeked: Option<str> }
impl Lexer {
    fn next_word(var self) -> Option<str> {
        if self.pos >= self.src.len { return None; }
        let s = self.pos;
        self.pos += 1;
        Some(self.src[s..s + 1])
    }
}
";

const S2: &str = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }\n";

/// The message and notes of the one error, which must be the held write's.
fn held_refusal(text: &str) -> String {
    let e = refused(text);
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].contains("may only take views of what it holds"), "{e:?}");
    e[0].clone()
}

/// R1 accepts the peek (w01) and q12b (w02), and their functions are xpart.
#[test]
fn r1_accepts() {
    seed(&[]);
    accepted(&format!("{LEXER}impl Lexer {{ fn peek(var self) -> Option<str> {{ if self.peeked.is_none() {{ self.peeked = self.next_word(); }} self.peeked }} }}
fn main() {{ let t = format(\"ab\"); var lx = Lexer {{ src: t, pos: 0, peeked: None }}; print(lx.peek().unwrap(), lx.peek().unwrap(), \"\\n\"); }}
"));
    let x = xtrace();
    let first = &x.iter().find(|(k, _)| k == "xpart").expect("an xpart set").1;
    assert!(first.iter().any(|n| n.ends_with("peek")) && first.contains("main"), "{x:?}");
    assert!(!first.iter().any(|n| n.ends_with("next_word")), "{x:?}");
    seed(&[]);
    accepted("struct Two<'a> { a: []const i64, b: []const i64 }
impl Two { fn same(var self) { self.a = self.b; } }
fn main() { let x = [1, 2]; let y = [3, 4]; var t = Two { a: x[..], b: y[..] }; t.same(); print(t.a[0], \" \", t.b[0], \"\\n\"); }
");
}

/// R1 (a): a copy of the parameter view is the same held value (w15).
#[test]
fn r1_param_copy() {
    seed(&[]);
    for body in ["let q = lx; q.peeked = q.next_word();", "let q = &*lx; q.peeked = q.next_word();"] {
        accepted(&format!("{LEXER}fn prime(lx: *Lexer) {{ {body} }}
fn main() {{ let t = format(\"ab\"); var lx = Lexer {{ src: t, pos: 0, peeked: None }}; prime(&lx); print(lx.peeked.unwrap(), \"\\n\"); }}
"));
    }
}

/// Each of R1's conditions false: refused, with its note (R6).
#[test]
fn r1_refusals() {
    seed(&[]);
    // (a) a local view (c01).
    let e = held_refusal(&format!("{LEXER}fn main() {{ let t = format(\"ab\"); var lx = Lexer {{ src: t, pos: 0, peeked: None }}; let q = &lx; q.peeked = Some(q.src[0..1]); print(lx.peeked.unwrap(), \"\\n\"); }}\n"));
    assert!(e.contains("through a local view (`q`), a part takes only its own views"), "{e}");
    // (a) a view read from a held position (c10).
    let e = held_refusal(&format!("{S2}struct O2<'a> {{ sv: *S, n: i64 }}
impl O2 {{ fn m2(var self) {{ self.sv.r1 = self.sv.r2; }} }}
fn main() {{ var v1: [dyn]i64 = []; v1.push(1); var v2: [dyn]i64 = []; v2.push(2); var s = S {{ r1: &v1, r2: &v2 }}; {{ var o = O2 {{ sv: &s, n: 0 }}; o.m2(); }} print(s.r1[0], \"\\n\"); }}
"));
    assert!(e.contains("`self.sv` is a view `self` holds: store through `sv`'s own parameter"), "{e}");
    // (b) a value read through a view the target holds (c11, LD162, LD164).
    let e = held_refusal(&format!("{S2}struct O<'a> {{ sv: *const S, x: *const [dyn]i64 }}
impl O {{ fn m(var self) {{ self.x = self.sv.r1; }} }}
fn main() {{ var v1: [dyn]i64 = []; v1.push(1); var v2: [dyn]i64 = []; v2.push(2); let s = S {{ r1: &v1, r2: &v2 }}; var o = O {{ sv: &s, x: &v2 }}; o.m(); print(o.x[0], \"\\n\"); }}
"));
    assert!(e.contains("`self.sv.r1` is read through a view `self` holds, not from `self`'s own parts"), "{e}");
    // (c) a child stored across parts (c08): LT1's notes.
    let e = held_refusal("struct S<'a> { p: *const i64, r2: *const [dyn]i64 }
impl S { fn point(var self) { self.p = &self.r2[0]; } }
fn main() { var v1: [dyn]i64 = []; v1.push(1); var v2: [dyn]i64 = []; v2.push(2); var s = S { p: &v1[0], r2: &v2 }; s.point(); print(*s.p, \"\\n\"); }
");
    assert!(!e.contains("part takes only") && !e.contains("isn't in Kl yet"), "LT1's notes only: {e}");
    // (d) a target holding a writable view (c02).
    let e = held_refusal("struct WLexer<'a> { src: str, pos: i64, peeked: Option<str>, out: *[dyn]i64 }
impl WLexer {
    fn next_word(var self) -> Option<str> { if self.pos >= self.src.len { return None; } let s = self.pos; self.pos += 1; self.out.push(s); Some(self.src[s..s + 1]) }
    fn peek(var self) -> Option<str> { if self.peeked.is_none() { self.peeked = self.next_word(); } self.peeked }
}
fn main() { let t = format(\"ab\"); var v: [dyn]i64 = []; var lx = WLexer { src: t, pos: 0, peeked: None, out: &v }; print(lx.peek().unwrap(), \"\\n\"); }
");
    assert!(e.contains("`self.peeked` may take another part's view only while the `WLexer` holds no writable view, and `out` is one"), "{e}");
    // (d) a type parameter (c12, LD161).
    let e = held_refusal("struct Lexer<'a, T> { src: str, pos: i64, peeked: Option<str>, tag: T }
impl<T> Lexer<T> {
    fn next_word(var self) -> Option<str> { if self.pos >= self.src.len { return None; } let s = self.pos; self.pos += 1; Some(self.src[s..s + 1]) }
    fn peek(var self) -> Option<str> { if self.peeked.is_none() { self.peeked = self.next_word(); } self.peeked }
}
fn main() { let t = format(\"ab\"); var lx = Lexer { src: t, pos: 0, peeked: None, tag: 7 }; print(lx.peek().unwrap(), \"\\n\"); }
");
    assert!(e.contains("`Lexer<T>`'s `T` may hold a writable view, as far as this generic `impl` knows"), "{e}");
    // (e) an `impl`'s method (s08), a provided body (s21), a closure.
    let e = held_refusal(&format!("{S2}trait Perm {{ fn perm(var self); }}
impl Perm for S {{ fn perm(var self) {{ self.r1 = self.r2; }} }}
fn main() {{ var v1: [dyn]i64 = []; v1.push(1); var s = S {{ r1: &v1, r2: &v1 }}; {{ let d: *dyn Perm = &s; d.perm(); }} }}
"));
    assert!(e.contains("isn't in Kl yet in a trait's method: its callers can't see it"), "{e}");
    let e = held_refusal(&format!("{S2}trait Stepper {{ fn step(self, s: *S) {{ s.r1 = s.r2; }} }}
struct U {{ n: i64 }}
impl Stepper for U {{}}
fn main() {{ var v1: [dyn]i64 = []; v1.push(1); var s = S {{ r1: &v1, r2: &v1 }}; let u = U {{ n: 0 }}; {{ let d: *const dyn Stepper = &u; d.step(&s); }} }}
"));
    assert!(e.contains("isn't in Kl yet in a trait's provided method"), "{e}");
    let e = refused(&format!("{S2}fn main() {{ var v1: [dyn]i64 = []; v1.push(1); var s = S {{ r1: &v1, r2: &v1 }}; var c = |p: *S| {{ p.r1 = p.r2; }}; c(&s); }}\n"));
    assert!(e.iter().any(|m| m.contains("a store from one of a `S`'s parts into another isn't in Kl yet in a closure: its callers can't see it")), "{e:?}");
    // (f) an owner target (c13), and a whole store through a view of a view
    // struct (c14).
    let e = held_refusal("struct Lexer<'a> { src: str, pos: i64 }
fn rev(a: *const [dyn]Lexer) -> [dyn]Lexer { var out: [dyn]Lexer = []; var i = a.len; while i > 0 { i -= 1; out.push(a[i]); } out }
fn flip(all: *[dyn]Lexer) { *all = rev(all); }
fn main() { let t = format(\"ab\"); var all: [dyn]Lexer = []; all.push(Lexer { src: t[0..1], pos: 0 }); flip(&all); print(all[0].src, \"\\n\"); }
");
    assert!(e.contains("through a view of a `[dyn]Lexer`, only its elements' own views may be stored back"), "{e}");
    let e = held_refusal(&format!("{S2}fn flip(s: *const S) -> S {{ S {{ r1: s.r2, r2: s.r1 }} }}
impl S {{ fn rot(var self) {{ *self = flip(self); }} }}
fn main() {{ var v1: [dyn]i64 = []; v1.push(1); var v2: [dyn]i64 = []; v2.push(2); var s = S {{ r1: &v1, r2: &v2 }}; s.rot(); print(s.r1[0], \"\\n\"); }}
"));
    assert!(e.contains("a whole store of a non-literal value through `self` isn't in Kl yet: assign its fields"), "{e}");
    // (No xpart function in any of these.)
    assert!(xtrace().iter().all(|(k, x)| k == "xpart" && x.is_empty()), "{:?}", xtrace());
}

/// Vbf-23's verdicts are unchanged: its store-back attacks in tests/fail
/// stay refused, and g06's store-backs are accepted with no xpart function.
#[test]
fn vbf23_unchanged() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fail");
    let mut n = 0;
    for name in ["viewstructs_fix_inexact_permute", "viewstructs_fix_inexact_permute_callee", "viewstructs_fix_inexact_permute_tuple", "viewstructs_fix_inexact_one_view_moved", "viewstructs_fix_inexact_whole_write", "viewstructs_fix_inexact_method", "viewstructs_fix_inexact_view_local", "viewstructs_fix_inexact_some_match", "lts_storeback_owner"] {
        let text = std::fs::read_to_string(dir.join(format!("{name}.kl"))).unwrap();
        seed(&[]);
        let e = refused(&text);
        assert!(e.iter().any(|m| m.contains("may only take views of what it holds") || m.contains("may only take static values")), "{name}: Vbf-23's refusal: {e:?}");
        n += 1;
    }
    assert_eq!(n, 9);
    seed(&[]);
    accepted("struct Lexer<'a> { src: str, pos: i64 }
impl Lexer {
    fn rest(self) -> str { self.src[self.pos..] }
    fn skip(var self) { self.src = self.src[1..]; }
    fn keep(var self) { self.src = self.rest(); }
}
fn main() { let t = format(\"abc\"); var lx = Lexer { src: t, pos: 0 }; lx.skip(); lx.keep(); print(lx.src, \"\\n\"); }
");
    assert!(xtrace().iter().all(|(k, x)| k == "xpart" && x.is_empty()), "{:?}", xtrace());
}

/// The merge keeps TH's taint (§38.28.3 item 3): an element assignment
/// that leaves a tuple holding two views of one place, one writable, is an
/// error where the tuple is used, also across a merge that forgets the
/// tuple's records.
#[test]
fn merge_keeps_taint() {
    let prog = format!(
        "{S_TOUCH}
fn g(t: (S, *[dyn]i64, *[dyn]i64)) -> i64 {{ t.1.push(1); t.2[0] }}
fn main() {{
    var v1: [dyn]i64 = []; v1.push(1);
    var v2: [dyn]i64 = []; v2.push(2);
    var v3: [dyn]i64 = []; v3.push(3);
    var t = (S {{ r1: &v1, r2: &v1 }}, &v2, &v3);
    t.1 = t.2;
    print(t.0.touch(), \"\\n\");
    print(g(t), \"\\n\");
}}
"
    );
    for s in [&[][..], &["touch"][..]] {
        seed(s);
        let e = refused(&prog);
        assert!(e.iter().any(|m| m.contains("and the tuple is used here, while it may hold both")), "{s:?}: the taint's error: {e:?}");
    }
    assert!(!forgotten("main").is_empty() && forgotten("main").iter().all(|g| g.contains("t")), "the merge forgot `t`'s records: {:?}", forgotten("main"));
}
