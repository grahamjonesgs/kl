//! Unit tests of milestone LT-S (plan §38.5.11): the audit list's
//! predicates (LD60), each on the shapes it names (`[dyn]S`, `[2]S`, `box
//! S`, `[dyn]*[dyn]i64`, `[dyn][dyn]S`, `Option<S>` and `(S, i64)` of an
//! owning `S`, and main's static storage `[dyn]str`, `[2]str`, `box dyn
//! Tr`), and rule 3c's stores and swaps (`pr1`, `lw1`, each swap form,
//! `w4`, a swap through a view of an owner).

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};
use crate::types::{self, Type};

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

/// The errors' messages.
fn errors(text: &str) -> Vec<String> {
    compile(text).diags.list.iter().filter(|d| !d.warning).map(|d| d.msg.clone()).collect()
}

/// The parameters' types of function `n`, by name.
fn params(p: &crate::hir::Program, n: &str) -> Vec<(String, Type)> {
    let f = p.funcs.iter().find(|f| f.name == n).unwrap_or_else(|| panic!("no function {n}"));
    f.params.iter().map(|&k| (f.locals[k].name.clone(), f.locals[k].ty.clone())).collect()
}

const SHAPES: &str = "struct S<'a> { f: str, n: i64 }
struct O<'a> { f: str, b: String }
trait Tr { fn n(self) -> i64; }
fn shapes(dyn_s: [dyn]S, arr_s: [2]S, box_s: box S, dyn_ptr: [dyn]*[dyn]i64, dyn_dyn: [dyn][dyn]S, opt_o: Option<O>, tup_o: (O, i64), dyn_str: [dyn]str, arr_str: [2]str, box_dyn: box dyn Tr, dyn_obj: [dyn]*const dyn Tr, dyn_tup: [dyn](str, i64), p_dyn: *[dyn]S, sl: []const S, s: S, o: O) {}
fn main() {}
";

#[test]
fn audit_list() {
    let p = ok(SHAPES);
    let d = p.defs();
    let ps = params(&p, "shapes");
    let t = |n: &str| ps.iter().find(|(k, _)| k == n).unwrap_or_else(|| panic!("no parameter {n}")).1.clone();
    let owners = ["dyn_s", "arr_s", "box_s", "dyn_ptr", "dyn_dyn", "dyn_obj", "dyn_tup"];
    let statics = ["dyn_str", "arr_str", "box_dyn"];
    // `view_targets`, so `view_like`: an owner's elements' (rule 1); a bare
    // `str` element and a `box dyn` stay main's static storage.
    for n in owners {
        assert!(types::view_like(&t(n), &d), "{n} is view-like");
        assert!(types::lts_owner(&t(n), &d), "{n} is a rule 1 owner");
        assert!(!types::view_targets(&t(n), &d).is_empty(), "{n} views");
    }
    for n in statics {
        assert!(!types::view_like(&t(n), &d), "{n} isn't view-like");
        assert!(!types::lts_owner(&t(n), &d), "{n} isn't a rule 1 owner");
    }
    // `holds_held` (LD65, LD74): rule 1's owners, and aggregates holding
    // one or a view struct; never `[dyn]str`, `[2]str`, `box dyn Tr`.
    for n in owners.into_iter().chain(["opt_o", "tup_o", "s"]) {
        assert!(types::holds_held(&t(n), &d), "holds_held({n})");
    }
    for n in statics {
        assert!(!types::holds_held(&t(n), &d), "!holds_held({n})");
    }
    // `holds_view_struct` keeps V-b1's meaning: false for owners.
    assert!(!types::holds_view_struct(&t("dyn_s"), &d));
    assert!(!types::holds_view_struct(&t("dyn_ptr"), &d));
    // `viewed_struct`, borrow.rs `vs` (rule 4's targets): `*[dyn]S` and a
    // slice of view structs; never a view of main's static storage.
    assert!(types::viewed_struct(&t("p_dyn"), &d).is_some());
    assert!(types::viewed_struct(&t("sl"), &d).is_some());
    assert!(types::viewed_struct(&Type::Ptr(Box::new(t("dyn_str")), types::View::Const), &d).is_none());
    // `holds_writable` and `view_writes` through owners (`u1`); `box dyn`
    // stays false.
    assert!(types::holds_writable(&t("dyn_ptr"), &d));
    assert!(types::view_writes(&t("dyn_ptr"), &d));
    assert!(!types::holds_writable(&t("dyn_s"), &d));
    assert!(!types::view_writes(&t("dyn_s"), &d));
    assert!(!types::holds_writable(&t("box_dyn"), &d));
    // `closure_held`'s `plain`: an owner of plain views is plain (so U
    // refuses it, not V-a's call-only tier).
    for n in owners {
        assert!(!types::closure_held(&t(n), &d), "!closure_held({n})");
    }
    // `owner_value` (rule 6): the owners and the aggregates holding an
    // owning view value move and drop as owners.
    for n in ["dyn_s", "box_s", "dyn_ptr", "dyn_dyn", "dyn_obj", "dyn_tup", "opt_o", "tup_o", "o"] {
        assert!(types::owner_value(&t(n), &d), "owner_value({n})");
    }
    // (A fixed array of non-owning view structs owns nothing: a view.)
    assert!(!types::owner_value(&t("arr_s"), &d));
    assert!(!types::owner_value(&t("s"), &d));
    // `holds_view_instance`, `held_closures`: unchanged (LD62).
    for n in owners {
        assert!(!types::holds_view_instance(&t(n), &d), "{n}");
        let mut cs = Vec::new();
        types::held_closures(&t(n), &d, &mut cs);
        assert!(cs.is_empty(), "{n}");
    }
    // `tuple_like`: an owner is one leaf.
    assert!(!types::tuple_like(&t("dyn_s"), &d));
    assert!(types::tuple_like(&t("s"), &d));
}

/// Rule 1's exceptions: a view closure or a V-a instance in an owner stays
/// refused (LD62), as does a `[dyn]` of views in a global or an unmarked
/// struct's field (rule 2), and `alloc` of a view (LD61).
#[test]
fn rule_1_and_2() {
    let e = errors("struct S<'a> { f: str }\nlet G: [dyn]S = [];\nfn main() {}\n");
    assert!(e.iter().any(|m| m.contains("the top-level variable `G` can't be a `[dyn]S`")), "{e:?}");
    let e = errors("struct S<'a> { f: str }\nstruct H { v: [dyn]S }\nfn main() {}\n");
    assert!(e.iter().any(|m| m.contains("the field `H.v` can't be a `[dyn]S`")), "{e:?}");
    let e = errors("struct S<'a> { f: str }\nfn main() {\n    let b = alloc(S);\n    print(b.f, \"\\n\");\n}\n");
    assert!(e.iter().any(|m| m.contains("a view has no zero value")), "{e:?}");
    let e = errors("struct S<'a> { f: str }\nfn main() {\n    let r: *raw [dyn]S = null;\n}\n");
    assert!(!e.is_empty(), "a raw pointer to a rule 1 owner (LD71)");
    let e = errors("fn main() {\n    var x = 1;\n    let c = || x + 1;\n    var cs: [dyn]i64 = [];\n    let v = [c, c];\n    print(v.len, \"\\n\");\n}\n");
    assert!(!e.is_empty(), "an array of view closures (LD62): {e:?}");
}

/// Rule 3c's leaf stores (LD68, LD69, LD73): a store inside a leaf unions
/// the leaf's record, and is checked against everything the leaf held.
#[test]
fn leaf_stores() {
    // pr1: two pushes, then a sibling store of a child of the first push's
    // loan: the leaf's record is a union, so the store is refused.
    let e = errors("struct H<'a> { v: [dyn]*[dyn]i64, r: *const i64 }\nfn main() {\n    var a: [dyn]i64 = []; a.push(1);\n    var b: [dyn]i64 = []; b.push(2);\n    let z: [dyn]i64 = [9];\n    let p = &a;\n    let r: *const i64 = &p[0];\n    var h = H { v: [], r: &z[0] };\n    h.v.push(p);\n    h.v.push(&b);\n    h.r = r;\n    print(*h.r, \"\\n\");\n}\n");
    assert!(!e.is_empty(), "pr1");
    // lw1: a read-only value stored inside a leaf, checked against the leaf
    // (unconditionally, LD73).
    let e = errors("struct S2<'a> { p: *[dyn]i64, r: *const i64 }\nstruct H<'a> { v: [dyn]S2, n: i64 }\nfn main() {\n    var a: [dyn]i64 = []; a.push(1);\n    var z: [dyn]i64 = []; z.push(9);\n    var h = H { v: [], n: 0 };\n    h.v.push(S2 { p: &a, r: &z[0] });\n    h.v[0].r = &h.v[0].p[0];\n    print(h.n, \"\\n\");\n}\n");
    assert!(!e.is_empty(), "lw1");
    // Two writable views of one place in a `[dyn]` (s17).
    let e = errors("fn main() {\n    var x = 1;\n    var ps: [dyn]*i64 = [];\n    ps.push(&x);\n    ps.push(&x);\n    *ps[0] = 2;\n}\n");
    assert!(!e.is_empty(), "s17");
    // Read-only views of one place may be stored twice.
    let e = errors("fn main() {\n    let x = 1;\n    var ps: [dyn]*const i64 = [];\n    ps.push(&x);\n    ps.push(&x);\n    print(*ps[0] + *ps[1], \"\\n\");\n}\n");
    assert!(e.is_empty(), "{e:?}");
    // A store into an element's field joins the value's loans to the local
    // (as1): the free is then refused.
    let e = errors("struct S<'a> { f: str }\nfn main() {\n    let src = format(\"x\");\n    var all: [dyn]S = [];\n    all.push(S { f: \"a\" });\n    all[0].f = src[..];\n    drop(src);\n    print(all[0].f, \"\\n\");\n}\n");
    assert!(e.iter().any(|m| m.contains("`src`")), "{e:?}");
    // Through a view, a static value only (no flow in LT-S, LD46).
    let e = errors("struct S<'a> { f: str }\nfn put(v: *[dyn]S, s: S) { v.push(s); }\nfn main() {\n    let t = format(\"x\");\n    var all: [dyn]S = [];\n    put(&all, S { f: t[..] });\n}\n");
    assert!(e.iter().any(|m| m.contains("may only take static values")), "{e:?}");
    let e = errors("struct S<'a> { f: str }\nfn put(v: *[dyn]S) { v.push(S { f: \"lit\" }); }\nfn main() {\n    var all: [dyn]S = [];\n    put(&all);\n    print(all.len, \"\\n\");\n}\n");
    assert!(e.is_empty(), "{e:?}");
}

/// Rule 3b and 3c's swaps (LD59, LD75): V-b1's code keyed on `holds_held`;
/// through a view with an owner below it, refused; row (iv) (`w4`) kept.
#[test]
fn swaps() {
    // Two whole locals exchange both sets (q1).
    let e = errors("struct S<'a> { f: str }\nfn main() {\n    let src = format(\"x\");\n    var a: [dyn]S = [];\n    a.push(S { f: src[..] });\n    var b: [dyn]S = [];\n    swap(&a, &b);\n    drop(src);\n    print(b[0].f, \"\\n\");\n}\n");
    assert!(e.iter().any(|m| m.contains("`src`")), "{e:?}");
    // Owners of plain views are swapped too (q6, `holds_held`).
    let e = errors("fn main() {\n    var x: [dyn]i64 = [];\n    x.push(1);\n    var a: [dyn]*[dyn]i64 = [];\n    a.push(&x);\n    var b: [dyn]*[dyn]i64 = [];\n    swap(&a, &b);\n    drop(x);\n    print(b.len, \"\\n\");\n}\n");
    assert!(!e.is_empty(), "q6");
    // Through a view of a rule 1 owner (`w.all[0]`): refused.
    let e = errors("struct S<'a> { f: str }\nstruct W<'a> { all: *[dyn]S }\nfn f(w: *W, x: *S) { swap(&w.all[0], x); }\nfn main() {}\n");
    assert!(e.iter().any(|m| m.contains("would move its views between holders")), "{e:?}");
    // w4: row (iv), V-b1's held write, accepted.
    let e = errors("struct S<'a> { p: *[dyn]i64 }\nstruct W<'a> { s: S, t: S }\nfn g(pw: *W) {\n    var x = pw.s;\n    swap(&pw.s, &x);\n    print(x.p[0], \"\\n\");\n}\nfn main() {\n    var a: [dyn]i64 = []; a.push(1);\n    var b: [dyn]i64 = []; b.push(2);\n    var w = W { s: S { p: &a }, t: S { p: &b } };\n    g(&w);\n}\n");
    assert!(e.is_empty(), "{e:?}");
}
