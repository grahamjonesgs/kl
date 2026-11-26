//! Unit tests of automatic drop (milestone A, plan §27.12): the plans of
//! small programs, for each row of §27.4's table, joins, loops, the
//! refinements, write-backs, temporaries and the dominance assertion.

use crate::driver::front_end;
use crate::modules::Files;
use crate::target::{Mmio, Target};

/// The drops `KLC_DUMP_DROPS` would list for function `func` of `text`
/// (`NAME:LINE: what`, LINE counted from the program's first line).
fn drops(text: &str, func: &str) -> Vec<String> {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    let f = front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false);
    let prog = f.prog.as_ref().unwrap_or_else(|| panic!("{}", f.diags.render_all(&f.src)));
    let id = prog.funcs.iter().position(|g| g.name == func).unwrap_or_else(|| panic!("no {func}"));
    super::describe(prog, id)
}

fn has(got: &[String], want: &[&str]) {
    for w in want {
        assert!(got.iter().any(|g| g.contains(w)), "no `{w}` in {got:#?}");
    }
}

fn none_of(got: &[String], bad: &[&str]) {
    for b in bad {
        assert!(!got.iter().any(|g| g.contains(b)), "`{b}` in {got:#?}");
    }
}

/// Held and never moved: whole; moved on every path: nothing, at no cost.
#[test]
fn whole_or_nothing() {
    let d = drops("fn f() {\n    let s = format(\"a\");\n    let t = format(\"b\");\n    free(t);\n}\nfn main() { f(); }\n", "f");
    has(&d, &["f:2: local `s` end whole"]);
    none_of(&d, &["`t`", "write-back"]);
}

/// Moved on some paths: whole, dynamic, the move written back.
#[test]
fn dynamic_with_write_back() {
    let d = drops("fn f(c: bool) {\n    let s = format(\"a\");\n    if c {\n        free(s);\n    }\n}\nfn main() { f(true); }\n", "f");
    has(&d, &["f:2: local `s` end whole", "f:4: write-back"]);
}

/// Elaboration per exit (AD2): freed on one path, returned on another,
/// dropped only at the other exit, with no write-back.
#[test]
fn per_exit() {
    let d = drops("fn f(s: String, c: bool) {\n    if c {\n        free(s);\n        return;\n    }\n    print(s, \"\\n\");\n}\nfn main() { f(format(\"a\"), true); }\n", "f");
    has(&d, &["param `s` end whole"]);
    none_of(&d, &["write-back", "exit"]);
}

/// A partial move out of a struct drops the rest, part by part; out of a
/// box, the target's rest and then the box.
#[test]
fn partial_moves() {
    let d = drops("struct P { a: String, b: String }\nfn f() {\n    let p = P { a: format(\"a\"), b: format(\"b\") };\n    let a = p.a;\n    print(a, \"\\n\");\n}\nfn main() { f(); }\n", "f");
    has(&d, &["local `p` end parts(1:whole)", "local `a` end whole"]);
    let d = drops("struct N { s: String, t: String }\nfn f(b: box N) {\n    let s = b.s;\n    print(s, \"\\n\");\n}\nfn main() { f(alloc(N)); }\n", "f");
    has(&d, &["param `b` end box(parts(1:whole))"]);
}

/// A part moved on some paths inside a whole held: that part dynamic.
#[test]
fn part_dynamic() {
    let d = drops("struct P { a: String, b: String }\nfn f(c: bool) {\n    let p = P { a: format(\"a\"), b: format(\"b\") };\n    if c {\n        let a = p.a;\n        free(a);\n    }\n}\nfn main() { f(true); }\n", "f");
    has(&d, &["local `p` end parts(0:whole,1:whole)", "write-back"]);
}

/// A `match` on a local: the variants an arm rules out hold nothing
/// (AD29), so giving up an Option's owner drops nothing more.
#[test]
fn match_refines() {
    let d = drops("fn f(o: Option<String>) {\n    match o {\n        Some(s) => free(s),\n        None => {}\n    }\n}\nfn main() { f(None); }\n", "f");
    assert!(d.is_empty(), "{d:#?}");
}

/// Known-empty places: `alloc`'s zeroed target, `[]`, a place `take`
/// emptied; a null test.
#[test]
fn known_empty() {
    let d = drops("struct Node { v: i64, next: box Node }\nfn f(head: box Node) -> box Node {\n    var n = alloc(Node);\n    n.next = head;\n    n\n}\nfn main() { free(f(alloc(Node))); }\n", "f");
    assert!(d.is_empty(), "{d:#?}");
    let d = drops("fn f() -> String {\n    var s = format(\"a\");\n    let old = take(&s);\n    s = old;\n    s\n}\nfn main() { free(f()); }\n", "f");
    assert!(d.is_empty(), "{d:#?}");
    let d = drops("fn f() {\n    let xs: [dyn]String = [];\n    print(xs.len, \"\\n\");\n}\nfn main() { f(); }\n", "f");
    assert!(d.is_empty(), "{d:#?}");
    let d = drops("struct Node { v: i64, next: box Node }\nfn f(l: box Node) {\n    var p = l;\n    while p != null {\n        let next = take(&p.next);\n        free(p);\n        p = next;\n    }\n}\nfn main() { f(alloc(Node)); }\n", "f");
    none_of(&d, &["`p`", "assign"]);
}

/// A `let` in a loop is dropped each pass; an assignment drops the old
/// value; a temporary at its statement's end.
#[test]
fn loops_assignments_temporaries() {
    let d = drops("fn f() {\n    for i in 0..3 {\n        let t = format(i);\n        print(t, \"\\n\");\n    }\n    var s = format(\"x\");\n    s = format(\"y\");\n    print(format(\"z\"), \"\\n\");\n    free(s);\n}\nfn main() { f(); }\n", "f");
    has(&d, &["f:3: local `t` end whole", "f:7: assign old value whole", "f:8: temporary end whole"]);
}

/// Owners in flight (the review's m2): dropped at an exit before they are
/// consumed.
#[test]
fn in_flight() {
    let d = drops("fn two(a: String, b: String) {}\nfn g() -> Option<String> { None }\nfn f() -> Option<i64> {\n    two(format(\"a\"), g()?);\n    Some(1)\n}\nfn main() { f(); }\n", "f");
    has(&d, &["f:4: temporary exit"]);
    none_of(&d, &["temporary end"]);
}

/// A guard is a temporary scope (the review's B2): its temporary is made
/// on some passes only, and the plans don't assert.
#[test]
fn guard_scope() {
    let d = drops("fn f() {\n    for n in 0..4 {\n        match n {\n            0 => print(\"zero\\n\"),\n            k if format(k, \"!\") == \"2!\" => print(\"two\\n\"),\n            _ => print(\"other\\n\"),\n        }\n    }\n}\nfn main() { f(); }\n", "f");
    has(&d, &["f:5: temporary end whole"]);
}

/// A matched temporary: each arm drops what its pattern leaves.
#[test]
fn matched_temporary() {
    let d = drops("fn mk() -> (String, String) { (format(\"a\"), format(\"b\")) }\nfn f() {\n    match mk() {\n        (a, _) => print(a, \"\\n\"),\n    }\n    if let Some(s) = Some(format(\"x\")) {\n        print(s, \"\\n\");\n    }\n}\nfn main() { f(); }\n", "f");
    has(&d, &["arm rest parts(1:whole)", "binding `a` end whole", "binding `s` end whole"]);
    none_of(&d, &["arm rest variants"]);
}

/// A method's temporary receiver is a temporary of its statement; a view
/// `let` of a temporary keeps it in a hidden local (AD6).
#[test]
fn receivers_and_extension() {
    let d = drops("struct R { s: String }\nimpl R {\n    fn n(self) -> i64 { self.s.len }\n}\nfn mk() -> R { R { s: format(\"a\") } }\nfn f() {\n    print(mk().n(), \"\\n\");\n    let w: str = format(\"b\");\n    print(w, \"\\n\");\n}\nfn main() { f(); }\n", "f");
    has(&d, &["receiver `self$", "local `let$tmp` end whole"]);
}

/// Generic code: the template's plans (an instance at `i64` emits nothing
/// for them, which lowering decides).
#[test]
fn generic_template() {
    let d = drops("fn pick<T>(a: T, b: T, first: bool) -> T {\n    if first { a } else { b }\n}\nfn main() { print(pick(1, 2, true)); }\n", "pick");
    has(&d, &["param `a` end whole", "param `b` end whole", "write-back"]);
}

/// The diagnostics of `text`, rendered.
fn diags(text: &str) -> String {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    let f = front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false);
    f.diags.render_all(&f.src)
}

/// The escape warning (AD10): a raw pointer made from a local, directly
/// or through a function returning one made from its view parameter
/// (`raw_sources_of`, AD36); none once the local has a new value.
#[test]
fn escapes() {
    let d = diags("fn p(b: []const u8) -> *raw u8 { &b[0] as *raw u8 }\nfn main() {\n    let s = format(\"a\");\n    let r = p(s);\n    var t = format(\"b\");\n    let q = t[..] as []raw u8;\n    t = format(\"c\");\n}\n");
    assert!(d.contains("t.kl:8:1: warning: `s` is dropped here, freeing the memory a raw pointer was made from"), "{d}");
    assert!(d.contains("t.kl:7:5: warning: `t` is dropped here"), "{d}");
    assert!(!d.contains("t.kl:8:1: warning: `t`"), "{d}");
}

/// The all-zero warning's test (AD30): a field that may be zero warns; a
/// non-zero constant, `alloc`, a type never zero while live, or the
/// attribute keeps it quiet.
#[test]
fn all_zero() {
    let base = "struct T { n: i64 }\nimpl Drop for T { fn drop(var self) {} }\n#[allow(all_zero_drop)]\nstruct A { n: i64 }\nimpl Drop for A { fn drop(var self) {} }\nenum E { Off, On }\nstruct H { e: E, p: box i64 }\nimpl Drop for H { fn drop(var self) {} }\nenum L { Held, Free(i64) }\nimpl Drop for L { fn drop(var self) {} }\n";
    let d = diags(&format!("{base}fn main() {{\n    let n = 0;\n    let a = T {{ n: n }};\n    let b = T {{ n: 1 }};\n    let c = A {{ n: n }};\n    let h = H {{ e: E.On, p: alloc(i64) }};\n    let l = L.Held;\n    let m = L.Free(n);\n}}\n"));
    assert!(d.contains("t.kl:13:13: warning: this `T` can be all zero"), "{d}");
    assert!(d.contains("t.kl:17:13: warning: this `L` can be all zero"), "{d}");
    for quiet in ["t.kl:14:", "t.kl:15:", "t.kl:16:", "t.kl:18:"] {
        assert!(!d.contains(quiet), "{quiet} in {d}");
    }
}
