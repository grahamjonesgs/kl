//! Unit tests of LT-S's follow-ups (plan §38.31): a `for` loop's own view
//! made through the sequence's place loans (LD300), with writes through an
//! element's held views accepted and every use after free through them
//! refused; VB30's walk counting those writes; the Kl-only copy (LD301);
//! a `match` on a read-only place copying into read-only bindings (LD302);
//! the texts (LD303).

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false)
}

/// The errors' texts (head, notes and helps), one string per error.
fn errors(text: &str) -> Vec<String> {
    compile(text)
        .diags
        .list
        .iter()
        .filter(|d| !d.warning)
        .map(|d| {
            let mut s = d.msg.clone();
            for n in &d.notes {
                s.push_str(" | ");
                s.push_str(&n.1);
            }
            for h in &d.helps {
                s.push_str(" | ");
                s.push_str(h);
            }
            s
        })
        .collect()
}

fn accepted(name: &str, text: &str) {
    let e = errors(text);
    assert!(e.is_empty(), "{name}: {e:?}");
}

fn refused(name: &str, text: &str, what: &str) {
    let e = errors(text);
    assert!(e.iter().any(|m| m.contains(what)), "{name}: wanted `{what}` in {e:?}");
}

const W: &str = "struct W<'a> { w: *[dyn]i64, o: Option<*[dyn]i64> }\nimpl W { fn add(var self, k: i64) { self.w.push(k); } }\nfn f(a: *[dyn]i64) { a.push(4); }\n";

/// One `main` with `v` and `ws: [dyn]W` (`ws[0].w` views `v`), `pre`
/// before a loop `for x in &ws { body }`, and `post` after it.
fn looped(pre: &str, body: &str, post: &str) -> String {
    format!("{W}fn main() {{\n    var v: [dyn]i64 = []; v.push(7);\n    var ws: [dyn]W = []; ws.push(W {{ w: &v, o: None }});\n    {pre}\n    for x in &ws {{ {body} }}\n    {post}\n}}\n")
}

const WRITES: [&str; 12] = [
    "x.w.push(1);",
    "x.w[0] = 5;",
    "x.w[0] += 1;",
    "x.w.clear();",
    "x.w.truncate(0);",
    "x.add(5);",
    "f(x.w);",
    "let y = x.w; y.push(1);",
    "let y = x; y.w.push(1);",
    "match x.o { Some(y) => y.push(1), None => {} }",
    "var c = || x.w.push(9); c();",
    "let s = x.w[..]; s[0] = 1;",
];

/// LD300: every write through an element's held view is accepted in a
/// `for` loop over a view of the owner (verify2's MAJOR 1).
#[test]
fn held_writes_in_a_loop() {
    for b in WRITES {
        accepted(b, &looped("", b, "print(ws.len, \"\\n\");"));
    }
}

/// VB30's walk counts each of those writes (§38.31.1, point 5): the
/// loop's lend is writable, so a read-only view of `ws` can't live
/// across it.
#[test]
fn held_writes_make_the_lend_writable() {
    for b in WRITES {
        refused(b, &looped("let q: *const [dyn]W = &ws;", b, "print(q.len, \"\\n\");"), "cannot take a writable view of `ws` while a read-only view of `ws` is in use");
    }
    // A loop that only reads keeps a read-only lend.
    accepted("read", &looped("let q: *const [dyn]W = &ws;", "print(x.w.len, \"\\n\");", "print(q.len, \"\\n\");"));
}

/// The sequences LD300 reaches: a parameter, a fixed array, a box, a
/// marked struct's field, nested owners, a view enum; with `break` and
/// `continue`.
#[test]
fn held_writes_every_sequence() {
    accepted("param", "struct W<'a> { w: *[dyn]i64 }\nfn g(a: *[dyn]W) { for x in a { x.w.push(3); } }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var ws: [dyn]W = []; ws.push(W { w: &v });\n    g(&ws);\n    print(v.len, \"\\n\");\n}\n");
    accepted("array", "struct W<'a> { w: *[dyn]i64 }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var u: [dyn]i64 = []; u.push(8);\n    var ws: [2]W = [W { w: &v }, W { w: &u }];\n    for x in &ws { x.w.push(1); }\n    print(v.len, u.len, \"\\n\");\n}\n");
    accepted("box", "struct W<'a> { w: *[dyn]i64 }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var b: box [dyn]W = box [];\n    b.push(W { w: &v });\n    for x in &*b { x.w.push(1); }\n    print(v.len, \"\\n\");\n}\n");
    accepted("field", "struct W<'a> { w: *[dyn]i64 }\nstruct H<'a> { ws: [dyn]W, n: i64 }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var h = H { ws: [], n: 0 };\n    h.ws.push(W { w: &v });\n    for x in &h.ws { x.w.push(1); }\n    h.n = 1;\n    print(v.len, h.n, \"\\n\");\n}\n");
    accepted("nested", "struct W<'a> { w: *[dyn]i64 }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var a: [dyn]W = []; a.push(W { w: &v });\n    var wss: [dyn][dyn]W = []; wss.push(a);\n    for x in &wss { for y in x { y.w.push(1); } }\n    print(v.len, \"\\n\");\n}\n");
    accepted("enum", "enum E<'a> { A(*[dyn]i64), B(i64) }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var es: [dyn]E = []; es.push(E.A(&v)); es.push(E.B(2));\n    for x in &es { match *x { E.A(w) => w.push(1), E.B(_) => {} } }\n    print(v.len, \"\\n\");\n}\n");
    accepted("break", &looped("var k = 0;", "x.add(5); k += 1; if k > 3 { break; } else { continue; }", "print(ws.len, \"\\n\");"));
}

/// The use-after-free attempts through the new freedom (§38.31.1's
/// argument, points 1–4, 6, 8, 9): each refused.
#[test]
fn held_writes_attacks() {
    // 1: the sequence grows: directly, by a swap, through a copy of a
    // parameter, through a view of it another holder keeps.
    refused("grow", &looped("", "ws.push(W { w: x.w, o: None });", ""), "cannot append to `ws` while a view of `ws` is in use");
    refused("swap", &looped("var other: [dyn]W = [];", "x.w.push(1); swap(&ws, &other); print(x.w.len, \"\\n\");", ""), "cannot change `ws` while a view of `ws` is in use");
    refused("param copy", "struct W<'a> { w: *[dyn]i64 }\nfn g(a: *[dyn]W) { let b = a; for x in a { x.w.push(1); b.push(W { w: x.w }); } }\nfn main() {}\n", "cannot append to `*a` while a view of `*a` is in use");
    refused("holder", "struct W<'a> { w: *[dyn]i64 }\nstruct H<'a> { all: *[dyn]W }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var ws: [dyn]W = []; ws.push(W { w: &v });\n    var h = H { all: &ws };\n    for x in &ws { h.all.push(W { w: x.w }); x.w.push(1); }\n    print(ws.len, \"\\n\");\n}\n", "while a view of `ws` is in use");
    // 3: a child of the held loan, live across the write: in the pass,
    // across passes, past `break`, past `continue`, in a nested loop, a
    // closure, a view enum's binding, through another copy.
    refused("child", &looped("", "let e = &x.w[0]; x.w.push(1); print(*e, \"\\n\");", ""), "cannot append to `v` while a view of `v[..]` is in use");
    let kept = "var z: [dyn]i64 = []; z.push(0);\n    var e: *const i64 = &z[0];";
    refused("passes", &looped(kept, "print(*e, \"\\n\"); e = &x.w[0]; x.w.push(1);", ""), "cannot append to `v` while a read-only view of `v[..]` is in use");
    refused("break", &looped(kept, "e = &x.w[0]; x.w.push(1); break;", "print(*e, \"\\n\");"), "cannot append to `v` while a read-only view of `v[..]` is in use");
    refused("continue", &looped(&format!("{kept}\n    var k = 0;"), "if k == 0 { e = &x.w[0]; k = 1; continue; } x.w.push(1); print(*e, \"\\n\");", ""), "cannot append to `v` while a read-only view of `v[..]` is in use");
    refused("nested", &looped("", "let e = &x.w[0]; for y in &ws { y.w.push(1); } print(*e, \"\\n\");", ""), "cannot take a writable view of `ws` while a view of `ws` is in use");
    refused("closure", &looped("", "let e = &x.w[0]; var c = || x.w.push(1); c(); print(*e, \"\\n\");", ""), "while a view of `v[..]` is in use");
    refused("enum", "enum E<'a> { A(*[dyn]i64), B(i64) }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var es: [dyn]E = []; es.push(E.A(&v));\n    for x in &es { match *x { E.A(w) => { let e = &w[0]; w.push(1); print(*e, \"\\n\"); }, E.B(_) => {} } }\n}\n", "cannot append to `v` while a view of `v[..]` is in use");
    refused("copy", &looped("let w2 = ws[0].w;", "let e = &x.w[0]; w2.push(1); print(*e, \"\\n\");", ""), "cannot append to `v` while a view of `v[..]` is in use");
    refused("swap held", &looped("var t: [dyn]i64 = []; t.push(1);", "let e = &x.w[0]; swap(x.w, &t); print(*e, \"\\n\");", ""), "cannot change `v` while a view of `v[..]` is in use");
    // 3: the held loans stay live through the loop: a direct write to `v`.
    refused("direct", &looped("", "x.w.push(1); let e = &x.w[0]; v.clear(); print(*e, \"\\n\");", ""), "while a view of `v` is in use");
    // 6: through a read-only owner the held view is read-only (LD92).
    refused("ro", "struct W<'a> { w: *[dyn]i64 }\nfn g(a: *const [dyn]W) { for x in a { x.w.push(1); } }\nfn main() {}\n", "`push` changes the `[dyn]`, and `x.w` is read-only");
    // 8: a store of a child of the held view into the element (LD78;
    // milestone LT1+: a flow into the local `ps`, refused at the push).
    refused("store", "struct P<'a> { w: *[dyn]i64, r: *const i64 }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var z: [dyn]i64 = []; z.push(0);\n    var ps: [dyn]P = []; ps.push(P { w: &v, r: &z[0] });\n    for x in &ps { x.r = &x.w[0]; x.w.push(1); print(*x.r, \"\\n\"); }\n}\n", "cannot append to `v` while a read-only view of `v[..]` is in use");
    // 9: a callee given the owner and a view of what it holds.
    refused("args", "struct W<'a> { w: *[dyn]i64 }\nfn g(a: *[dyn]W, v: *[dyn]i64) { for x in a { let e = &x.w[0]; v.push(1); print(*e, \"\\n\"); } }\nfn main() {\n    var v: [dyn]i64 = []; v.push(7);\n    var ws: [dyn]W = []; ws.push(W { w: &v });\n    g(&ws, &v);\n}\n", "this call gets two views of `v`");
}

/// LD301: a write through another copy of an element's held view while
/// the loop reads (c2), the index form's judgement (c1).
#[test]
fn kl_only_copy() {
    accepted("c1", &looped("let w2 = ws[0].w;", "", "for i in 0..ws.len { w2.push(1); print(ws[i].w.len, \"\\n\"); }"));
    accepted("c2", &looped("let w2 = ws[0].w;", "w2.push(1); print(x.w.len, \"\\n\");", ""));
}

const OW: &str = "struct W<'a> { w: *[dyn]i64 }\n";

fn ro_owner(body: &str) -> String {
    format!("{OW}fn g(b: *const [dyn]Option<W>) -> i64 {{ {body} }}\nfn main() {{\n    var v: [dyn]i64 = []; v.push(7);\n    var os: [dyn]Option<W> = []; os.push(Some(W {{ w: &v }}));\n    print(g(&os), \"\\n\");\n}}\n")
}

/// LD302: a `match` (and `if let`, `while let`, `is_some`) on a place
/// reached through a read-only view, every binding read-only by type.
#[test]
fn ro_match_accepted() {
    accepted("is_some", &ro_owner("if b[0].is_some() { 1 } else { 0 }"));
    accepted("match", &ro_owner("match b[0] { Some(W { w }) => w[0], None => 0 }"));
    accepted("if let", &ro_owner("if let Some(W { w }) = b[0] { w[0] } else { 0 }"));
    accepted("while let", &ro_owner("var n = 0; while let Some(W { w }) = b[0] { n = w[0]; break; } n"));
    accepted("tuple", &format!("{OW}fn g(b: *const [dyn](W, i64)) -> i64 {{ match b[0] {{ (W {{ w }}, n) => w[0] + n }} }}\nfn main() {{}}\n"));
    accepted("field", &format!("{OW}struct H<'a> {{ o: Option<W> }}\nfn g(b: *const [dyn]H) -> i64 {{ match b[0].o {{ Some(W {{ w }}) => w[0], None => 0 }} }}\nfn main() {{}}\n"));
    // V-b1's own forms.
    accepted("vb1 field", &format!("{OW}struct H<'a> {{ o: Option<W> }}\nfn g(b: *const H) -> bool {{ b.o.is_some() }}\nfn main() {{}}\n"));
    accepted("vb1 deref", &format!("{OW}fn g(p: *const W) -> i64 {{ match *p {{ W {{ w }} => w[0] }} }}\nfn main() {{}}\n"));
}

/// LD302's refusals: a binding that keeps a writable view (the copy, with
/// the pattern's help), and a write through a read-only binding (by type,
/// q69 among them); a binding's loans are followed.
#[test]
fn ro_match_refused() {
    let copy = "can't copy `*b[..]` out of a read-only view: it holds a writable view";
    refused("whole", &ro_owner("match b[0] { Some(x) => x.w[0], None => 0 }"), "bind the parts you read with patterns of their own (`W { w }` in place of a name)");
    refused("at", &ro_owner("match b[0] { o @ Some(_) => 1, None => 0 }"), copy);
    refused("tuple whole", &format!("{OW}fn g(b: *const [dyn](W, i64)) -> i64 {{ match b[0] {{ (x, n) => x.w[0] + n }} }}\nfn main() {{}}\n"), copy);
    refused("nested whole", &format!("{OW}struct O<'a> {{ i: W, n: i64 }}\nfn g(b: *const [dyn]Option<O>) -> i64 {{ match b[0] {{ Some(O {{ i, n }}) => i.w[0] + n, None => 0 }} }}\nfn main() {{}}\n"), copy);
    let ro = "`push` changes the `[dyn]`, and `w` is read-only";
    refused("match write", &ro_owner("match b[0] { Some(W { w }) => { w.push(1); 1 }, None => 0 }"), ro);
    refused("if let write", &ro_owner("if let Some(W { w }) = b[0] { w.push(1); 1 } else { 0 }"), ro);
    refused("while let write", &ro_owner("while let Some(W { w }) = b[0] { w.push(1); } 0"), ro);
    refused("let write", &format!("{OW}fn g(b: *const [dyn](W, i64)) {{ let (W {{ w }}, n) = b[0]; w.push(n); }}\nfn main() {{}}\n"), ro);
    refused("q69", "enum E<'a> { A(*[dyn]i64), B(i64) }\nfn g(p: *const E) { match *p { E.A(w) => w.push(9), E.B(_) => {} } }\nfn main() {}\n", ro);
    // The binding keeps the held loan: a returned binding, then a write.
    refused("returned", &format!("{OW}fn g(b: *const [dyn]Option<W>) -> *const [dyn]i64 {{ match b[0] {{ Some(W {{ w }}) => w, None => panic(\"none\") }} }}\nfn main() {{\n    var os: [dyn]Option<W> = [];\n    var v: [dyn]i64 = []; v.push(7); os.push(Some(W {{ w: &v }}));\n    let r = g(&os);\n    v.clear();\n    print(r.len, \"\\n\");\n}}\n"), "while a view of `v` is in use");
}

/// LD303: code in messages is valid code.
#[test]
fn texts() {
    use crate::names::postfix_operand as op;
    assert_eq!(op("ws"), "ws");
    assert_eq!(op("h.v"), "h.v");
    assert_eq!(op("a[0].v"), "a[0].v");
    assert_eq!(op("f(x, y).v"), "f(x, y).v");
    assert_eq!(op("*b"), "(*b)");
    assert_eq!(op("*h.b"), "(*h.b)");
    assert_eq!(op("a + b"), "(a + b)");
    assert_eq!(op("(*b)"), "(*b)");
    assert_eq!(op("(*b).v"), "(*b).v");
    assert_eq!(op("-x"), "(-x)");
    // LD88's error and help.
    let e = errors("fn main() {\n    let src = format(\"abc\");\n    var b: box [2](str, i64) = box [(src[..], 1), (src[1..], 2)];\n    for x in &*b { print(x.1); }\n}\n");
    assert!(e.iter().any(|m| m.contains("`for x in &*b` would give a view of each element") && m.contains("`for i in 0..(*b).len { let x = (*b)[i]; .. }`")), "{e:?}");
    let e = errors("fn g(p: *[dyn](str, i64)) { for y in p { print(y.1); } }\nfn main() {}\n");
    assert!(e.iter().any(|m| m.contains("`for y in p` would give a view of each element") && m.contains("`for i in 0..p.len { let y = p[i]; .. }`")), "{e:?}");
    // Main's loop note.
    let e = errors("fn h(p: *[dyn]i64) { for y in p { p.push(1); } }\nfn main() {}\n");
    assert!(e.iter().any(|m| m.contains("`for i in 0..(*p).len`")), "{e:?}");
}

/// LD304 (LTSfu5, the built review's MAJOR 1, a hole in main 128c315): an
/// owner of writable views bound through a read-only place is a `[]const`
/// slice whose elements are read-only; `view_writes` keeps main's verdict on
/// it (LTSfu7: counting it made a reading closure write, q01).
#[test]
fn ro_slice_binding() {
    let ws = "struct W<'a> { vs: [dyn]*[dyn]i64, k: i64 }\n";
    let ro = "is read-only ([dyn]i64)";
    refused("deref", &format!("{ws}fn h(b: *const W) {{ match *b {{ W {{ vs, k }} => vs[0].clear() }} }}\nfn main() {{}}\n"), ro);
    refused("elem", &format!("{ws}fn h(b: *const [dyn]Option<W>) {{ match b[0] {{ Some(W {{ vs, k }}) => vs[0].push(k), None => {{}} }} }}\nfn main() {{}}\n"), ro);
    refused("let-else", &format!("{ws}fn h(b: *const [dyn]Option<W>) {{ let Some(W {{ vs, k }}) = b[0] else {{ return; }}; vs[0].clear(); }}\nfn main() {{}}\n"), ro);
    refused("copy out", &format!("{ws}fn h(b: *const [dyn]Option<W>) -> *[dyn]i64 {{ match b[0] {{ Some(W {{ vs, k }}) => vs[0], None => panic(\"x\") }} }}\nfn main() {{}}\n"), "returns a writable pointer");
    accepted("read", &format!("{ws}fn h(b: *const W) -> i64 {{ match *b {{ W {{ vs, k }} => vs[0].len + vs[0][0] + k }} }}\nfn main() {{}}\n"));
    // Through a writable view the binding stays writable.
    accepted("writable", &format!("{ws}fn h(b: *W) {{ match *b {{ W {{ vs, k }} => vs[0].push(k) }} }}\nfn main() {{}}\n"));
    let p = compile(&format!("{ws}fn main() {{}}\n")).prog.expect("compiles");
    let d = p.defs();
    let plain = crate::types::Type::Ptr(Box::new(crate::types::Type::Dyn(Box::new(crate::types::Type::Int(crate::types::IntTy::I64)))), crate::types::View::Mut);
    assert!(!crate::types::view_writes(&crate::types::Type::Slice(Box::new(plain.clone()), crate::types::View::Const), &d));
    // q01: a closure copying the binding and only reading, beside a
    // read-only view of the same place (main accepts it).
    accepted("q01", &format!("{ws}fn h(b: *const W) -> i64 {{ match *b {{ W {{ vs, k }} => {{ let c = || {{ let s = vs; s[0].len }}; let r = &b.vs[0][0]; c() + *r + k }} }} }}\nfn main() {{}}\n"));
    assert!(!crate::types::view_writes(&crate::types::Type::Slice(Box::new(crate::types::Type::Int(crate::types::IntTy::I64)), crate::types::View::Const), &d));
}

/// LD304 for `[N]` and `box` (LTSfu7, the verification's MAJOR 1): a fixed
/// array or a box of writable views read through a read-only view has the
/// read-only type, by a binding, a copy, `*b` or a box's deref.
#[test]
fn ro_array_and_box() {
    let ro = "is read-only ([dyn]i64)";
    refused("array part", "struct W<'a> { vs: [2]*[dyn]i64, k: [dyn]i64 }\nfn h(b: *const W) { match *b { W { vs, k } => vs[1].push(1) } }\nfn main() {}\n", ro);
    refused("array copy", "struct W<'a> { vs: [2]*[dyn]i64 }\nfn h(b: *const W) { let a = b.vs; a[1].clear(); }\nfn main() {}\n", ro);
    refused("array deref", "fn h(b: *const [2]*[dyn]i64) { let a = *b; a[1].clear(); }\nfn main() {}\n", ro);
    refused("box field", "struct V<'a> { bx: box *[dyn]i64 }\nfn g(b: *const V) { (*b.bx).clear(); }\nfn main() {}\n", ro);
    refused("box elem", "fn g(b: *const [dyn]box *[dyn]i64) { (*b[0]).clear(); }\nfn main() {}\n", ro);
    accepted("array read", "fn h(b: *const [2]*[dyn]i64) -> i64 { let a = *b; a[1].len + (*b)[0][0] }\nfn main() {}\n");
    accepted("box read", "struct V<'a> { bx: box *[dyn]i64 }\nfn g(b: *const V) -> i64 { (*b.bx).len }\nfn main() {}\n");
    accepted("writable", "struct V<'a> { bx: box *[dyn]i64 }\nfn g(b: *V) { (*b.bx).clear(); }\nfn main() {}\n");
}

/// LD305 (LTSfu9, the re-verification's MAJOR 1): `&` of a `[N]` or box
/// place reached through a read-only view is a `*const` of its declared
/// type (main's), and reading through it stays read-only.
#[test]
fn ro_addr_declared_type() {
    accepted("arr", "struct W<'a> { vs: [2]*[dyn]i64 }\nfn tot(a: *const [2]*[dyn]i64) -> i64 { a[0].len + a[1].len }\nfn h(b: *const W) -> i64 { tot(&b.vs) }\nfn main() {}\n");
    accepted("deref", "fn tot(a: *const [2]*[dyn]i64) -> i64 { a[0].len }\nfn h(b: *const [2]*[dyn]i64) -> i64 { tot(&*b) }\nfn main() {}\n");
    accepted("box", "struct V<'a> { bx: box *[dyn]i64 }\nfn n(p: *const box *[dyn]i64) -> i64 { (**p).len }\nfn g(b: *const V) -> i64 { n(&b.bx) }\nfn main() {}\n");
    accepted("box arr", "struct W<'a> { bx: box [2]*[dyn]i64 }\nfn tot(a: *const [2]*[dyn]i64) -> i64 { a[0].len }\nfn h(b: *const W) -> i64 { tot(&*b.bx) }\nfn main() {}\n");
    let ro = "is read-only ([dyn]i64)";
    refused("through the pointer", "struct W<'a> { vs: [2]*[dyn]i64 }\nfn h(b: *const W) { let p = &b.vs; let a = *p; a[0].push(1); }\nfn main() {}\n", ro);
    refused("box through the pointer", "struct V<'a> { bx: box *[dyn]i64 }\nfn g(b: *const V) { let p = &b.bx; (**p).push(1); }\nfn main() {}\n", ro);
}

/// LD306, LD307 (LTSfu9, the re-verification's MAJOR 2): a fixed array of
/// view structs or enums holding writable views isn't copied out of a
/// read-only view, and an owning scrutinee matched in place there doesn't
/// bind such a value whole.
#[test]
fn ro_view_struct_arrays_and_owning_parts() {
    let ins = "struct In<'a> { w: *[dyn]i64 }\n";
    let copy = "out of a read-only view: it holds a writable view";
    refused("arr copy", &format!("{ins}struct W<'a> {{ arr: [2]In }}\nfn h(b: *const W) {{ let a = b.arr; a[0].w.push(1); }}\nfn main() {{}}\n"), copy);
    refused("arr deref", &format!("{ins}fn h(b: *const [2]In) {{ let a = *b; a[0].w.push(1); }}\nfn main() {{}}\n"), copy);
    refused("owning part", &format!("{ins}struct W<'a> {{ i: In, k: [dyn]i64 }}\nfn h(b: *const W) {{ match *b {{ W {{ i, k }} => i.w.push(1) }} }}\nfn main() {{}}\n"), "bind the parts you read with patterns of their own (`In { w }` in place of a name)");
    refused("owning arr part", &format!("{ins}struct W<'a> {{ arr: [2]In, k: [dyn]i64 }}\nfn h(b: *const W) {{ match *b {{ W {{ arr, k }} => arr[0].w.push(1) }} }}\nfn main() {{}}\n"), "it binds a `[2]In` whole");
    // Reads and field patterns stay accepted; so does a writable view.
    accepted("read", &format!("{ins}struct W<'a> {{ arr: [2]In, i: In, k: [dyn]i64 }}\nfn h(b: *const W) -> i64 {{ let n = b.arr[0].w.len; match *b {{ W {{ arr: _, i: In {{ w }}, k }} => n + w.len + k.len }} }}\nfn main() {{}}\n"));
    accepted("writable", &format!("{ins}struct W<'a> {{ i: In, k: [dyn]i64 }}\nfn h(b: *W) {{ match *b {{ W {{ i, k }} => i.w.push(1) }} }}\nfn main() {{}}\n"));
}
