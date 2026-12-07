//! Unit tests of milestone LT1+ (plan §38.35): the flows. LT1p-a's are F1
//! (the flow case of `held_write`), F2 (`Ev::Flow`'s write closure and
//! link), F3 (the passes), F4 (routing by the signature), F5 (parameter
//! roots) and F6 (function values after the fixpoint).

use std::collections::BTreeSet;

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    crate::borrow::FLOWING_TRACE.with(|t| t.borrow_mut().clear());
    crate::loans::FLOW_TRACE.with(|t| t.borrow_mut().clear());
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

#[track_caller]
fn refused_with(text: &str, what: &str) {
    let e = errors(text);
    assert!(e.iter().any(|m| m.contains(what)), "expected an error with {what:?}, got {e:#?}");
}

/// The last `check_with`'s flowing set (F3).
fn flowing() -> BTreeSet<String> {
    crate::borrow::FLOWING_TRACE.with(|t| t.borrow().iter().rev().find(|(k, _)| k == "flowing").map(|(_, s)| s.clone()).unwrap_or_default())
}

/// The functions flow passes rechecked, in order.
fn flow_passes() -> Vec<String> {
    crate::borrow::FLOWING_TRACE.with(|t| t.borrow().iter().filter(|(k, _)| k == "flow pass").flat_map(|(_, s)| s.iter().cloned()).collect())
}

/// Each applied flow of function `f`: the locals marked and the
/// parameter roots.
fn flows_in(f: &str) -> Vec<(BTreeSet<String>, BTreeSet<String>)> {
    crate::loans::FLOW_TRACE.with(|t| t.borrow().iter().filter(|(n, _, _)| n == f).map(|(_, m, p)| (m.clone(), p.clone())).collect())
}

const S: &str = "struct S<'a> { f: str, n: i64 }
impl S { fn set(var self, t: str<'a>) { self.f = t; } }
";

// ---- F1: the flow case of `held_write`

#[test]
fn f1_setter_accepted() {
    accepted(&format!("{S}fn main() {{ let a = format(\"one\"); let b = format(\"two\"); var s = S {{ f: a[..], n: 0 }}; s.set(b[..]); print(s.f, \"\\n\"); }}"));
    assert!(flowing().iter().any(|n| n.ends_with("set")), "{:?}", flowing());
}

#[test]
fn f1b_elided_param_refused() {
    refused_with("struct S<'a> { f: str, n: i64 }\nimpl S { fn set(var self, t: str) { self.f = t; } }\nfn main() {}", "may only take views of what it holds");
}

#[test]
fn f1b_local_into_param_refused() {
    refused_with("struct S<'a> { f: str, n: i64 }\nfn put<'a>(p: *S<'a>) { let buf = format(\"t\"); p.f = buf[..]; }\nfn main() {}", "may only take views of what it holds");
}

#[test]
fn f1b_unrelated_lifetime_refused() {
    refused_with("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nfn f<'a, 'b>(p: *Two<'a, 'b>) { p.x = p.y; }\nfn main() {}", "may only take views of what it holds");
}

#[test]
fn f1b_bound_lifetime_accepted() {
    accepted("struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nfn f<'a, 'b: 'a>(p: *Two<'a, 'b>) { p.x = p.y; }\nfn main() { let s1 = format(\"x\"); let s2 = format(\"y\"); var t = Two { x: s1[..], y: s2[..] }; f(&t); print(t.x, \"\\n\"); }");
}

#[test]
fn f1c_writable_twice_refused() {
    refused_with("struct W<'a> { a: *[dyn]i64, b: *[dyn]i64 }\nimpl W { fn dup(var self, t: *'a [dyn]i64) { self.a = t; self.b = t; } }\nfn main() {}", "may only take views of what it holds");
}

#[test]
fn f1c_writable_from_another_param_accepted() {
    accepted("struct W<'a> { out: *[dyn]i64, n: i64 }\nimpl W { fn set(var self, t: *'a [dyn]i64) { self.out = t; } }\nfn main() { var a: [dyn]i64 = []; var b: [dyn]i64 = []; var w = W { out: &a, n: 0 }; w.set(&b); w.out.push(3); print(b[0], \"\\n\"); }");
}

#[test]
fn f1d_self_flow_with_writable_refused() {
    refused_with("struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64, w: *[dyn]i64 }\nstruct O<'a> { sv: *const S, x: *const [dyn]i64, w: *[dyn]i64 }\nimpl O { fn m(var self) { self.x = self.sv.r1; } }\nfn main() {}", "may only take views of what it holds");
}

#[test]
fn f1d_self_flow_read_only_accepted() {
    accepted("struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }\nstruct O<'a> { sv: *const S, x: *const [dyn]i64 }\nimpl O { fn m(var self) { self.x = self.sv.r1; } }\nfn main() { var v1: [dyn]i64 = []; v1.push(1); var v2: [dyn]i64 = []; v2.push(2); let s = S { r1: &v1, r2: &v2 }; var o = O { sv: &s, x: &v2 }; o.m(); print(o.x[0], \"\\n\"); }");
}

#[test]
fn f1e_trait_method_refused() {
    refused_with("struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }\nstruct O<'a> { sv: *const S, x: *const [dyn]i64 }\ntrait M { fn m(var self); }\nimpl M for O { fn m(var self) { self.x = self.sv.r1; } }\nfn main() {}", "may only take views of what it holds");
}

#[test]
fn f1_local_view_store_accepted_and_followed() {
    accepted("struct L<'a> { src: str, peeked: Option<str> }\nfn main() { let t = format(\"ab\"); var lx = L { src: t[..], peeked: None }; let q = &lx; q.peeked = Some(q.src[0..1]); print(lx.peeked.unwrap(), \"\\n\"); }");
    let fl = flows_in("main");
    assert!(fl.iter().any(|(m, p)| m.contains("lx") && p.is_empty()), "{fl:?}");
}

#[test]
fn f1_local_view_store_then_free_refused() {
    refused_with("struct L<'a> { src: str, peeked: Option<str> }\nfn main() { let t = format(\"ab\"); var lx = L { src: t[..], peeked: None }; { let u = format(\"u\"); let q = &lx; q.peeked = Some(u[..]); } print(lx.peeked.unwrap(), \"\\n\"); }", "while a view of it is in use");
}

// ---- F2: the write closure and the link

#[test]
fn f2_union_keeps_old_loans() {
    refused_with(&format!("{S}fn main() {{ let a = format(\"one\"); let b = format(\"two\"); var s = S {{ f: a[..], n: 0 }}; s.set(b[..]); drop(a); print(s.f, \"\\n\"); }}"), "cannot move `a`");
}

#[test]
fn f2_new_loans_joined() {
    refused_with(&format!("{S}fn main() {{ let a = format(\"one\"); var s = S {{ f: a[..], n: 0 }}; {{ let b = format(\"two\"); s.set(b[..]); }} print(s.f, \"\\n\"); }}"), "while a view of it is in use");
}

#[test]
fn f2_link_copy_of_writing_view() {
    refused_with(&format!("{S}fn main() {{ let a = format(\"one\"); var s = S {{ f: a[..], n: 0 }}; let q = &s; let q2 = q; {{ let b = format(\"two\"); q.set(b[..]); }} print(q2.f, \"\\n\"); }}"), "while a view of it is in use");
}

#[test]
fn f2_link_closure() {
    refused_with(&format!("{S}fn main() {{ let a = format(\"one\"); var s = S {{ f: a[..], n: 0 }}; let q = &s; let c = || q.f.len; {{ let b = format(\"two\"); q.set(b[..]); }} print(c(), \"\\n\"); }}"), "while a view of it is in use");
}

#[test]
fn f2_marks_the_holder() {
    accepted(&format!("{S}fn main() {{ let a = format(\"one\"); let b = format(\"two\"); var s = S {{ f: a[..], n: 0 }}; s.set(b[..]); print(s.f, \"\\n\"); }}"));
    let fl = flows_in("main");
    assert!(fl.iter().any(|(m, p)| m.contains("s") && p.is_empty()), "{fl:?}");
}

#[test]
fn f2_two_roots() {
    refused_with(&format!("{S}fn main() {{ let a = format(\"one\"); var s1 = S {{ f: a[..], n: 0 }}; var s2 = S {{ f: a[..], n: 0 }}; {{ let b = format(\"two\"); let q = if a.len > 2 {{ &s1 }} else {{ &s2 }}; q.set(b[..]); }} print(s1.f, \"\\n\"); }}"), "while a view of it is in use");
}

// ---- F3: the passes

#[test]
fn f3_chain_two_passes() {
    accepted(&format!("{S}fn relay<'a>(p: *S<'a>, t: str<'a>) {{ p.set(t); }}\nfn main() {{ let a = format(\"one\"); let b = format(\"two\"); var s = S {{ f: a[..], n: 0 }}; relay(&s, b[..]); print(s.f, \"\\n\"); }}"));
    let f = flowing();
    assert!(f.iter().any(|n| n.ends_with("set")) && f.contains("relay") && !f.contains("main"), "{f:?}");
    let p = flow_passes();
    assert!(p.iter().filter(|n| *n == "relay").count() == 1 && p.iter().filter(|n| *n == "main").count() == 1, "relay in pass 2, main in pass 3: {p:?}");
}

#[test]
fn f3_chain_dangles() {
    refused_with(&format!("{S}fn relay<'a>(p: *S<'a>, t: str<'a>) {{ p.set(t); }}\nfn main() {{ let a = format(\"one\"); var s = S {{ f: a[..], n: 0 }}; {{ let b = format(\"two\"); relay(&s, b[..]); }} print(s.f, \"\\n\"); }}"), "while a view of it is in use");
}

#[test]
fn f3_no_flow_no_pass() {
    accepted("struct S<'a> { f: str, n: i64 }\nimpl S { fn same(var self, t: str<'a>) -> bool { self.n += 1; self.f.len == t.len } }\nfn main() { let a = format(\"one\"); var s = S { f: a[..], n: 0 }; { let b = format(\"two\"); s.same(b[..]); } print(s.n, \"\\n\"); }");
    assert!(flowing().is_empty());
    assert!(flow_passes().is_empty());
}

#[test]
fn f3_recursive() {
    accepted(&format!("{S}fn down<'a>(p: *S<'a>, t: str<'a>, k: i64) {{ if k == 0 {{ p.set(t); }} else {{ down(p, t, k - 1); }} }}\nfn main() {{ let a = format(\"a\"); let b = format(\"b\"); var s = S {{ f: a[..], n: 0 }}; down(&s, b[..], 3); print(s.f, \"\\n\"); }}"));
    assert!(flowing().contains("down"));
}

// ---- F4: routing by the signature

#[test]
fn f4_unstored_param_routed() {
    refused_with("struct S<'a> { f: str, n: i64 }\nimpl S { fn set2(var self, t: str<'a>, u: str<'a>) { self.f = t; } }\nfn main() { let a = format(\"one\"); let b = format(\"two\"); var s = S { f: a[..], n: 0 }; { let c = format(\"three\"); s.set2(b[..], c[..]); } print(s.f, \"\\n\"); }", "while a view of it is in use");
}

#[test]
fn f4_fresh_lifetime_not_routed() {
    accepted("struct S<'a> { f: str, n: i64 }\nimpl S { fn set2(var self, t: str<'a>, u: str) -> i64 { self.f = t; u.len } }\nfn main() { let a = format(\"one\"); let b = format(\"two\"); var s = S { f: a[..], n: 0 }; { let c = format(\"three\"); s.set2(b[..], c[..]); } print(s.f, \"\\n\"); }");
}

// ---- F5: parameter roots

#[test]
fn f5_local_into_callers_param_refused() {
    refused_with(&format!("{S}fn g<'a>(p: *S<'a>) {{ let buf = format(\"t\"); p.set(buf[..]); }}\nfn main() {{}}"), "a local of this function");
}

#[test]
fn f5_unrelated_lifetime_refused() {
    refused_with(&format!("{S}fn relay<'a, 'b>(p: *S<'a>, u: str<'b>) {{ p.set(u); }}\nfn main() {{}}"), "aren't known to outlive");
}

#[test]
fn f5_closure_capture_refused() {
    refused_with(&format!("{S}fn main() {{ let a = format(\"one\"); let b = format(\"two\"); var s = S {{ f: a[..], n: 0 }}; let q = &s; let c = || q.set(b[..]); c(); print(s.f, \"\\n\"); }}"), "which its callers can't see");
}

// ---- F6: function values after the fixpoint

#[test]
fn f6_function_value_refused() {
    refused_with("struct S<'a> { f: str, n: i64 }\nfn put<'a>(p: *S<'a>, t: str<'a>) { p.f = t; }\nfn main() { let g: fn(*S, str) = put; }", "can't be a function value");
}

#[test]
fn f6_after_the_fixpoint() {
    refused_with(&format!("{S}fn relay<'a>(p: *S<'a>, t: str<'a>) {{ p.set(t); }}\nimpl S {{ fn same(var self, t: str<'a>) {{ let k = relay; k(self, t); }} }}\nfn main() {{}}"), "`relay` can't be a function value");
}

// ---- the governing gates

#[test]
fn gate_storeback_no_flow() {
    accepted("struct L<'a> { src: str, pos: i64 }\nimpl L { fn adv(var self) { self.src = self.src[1..]; } }\nfn main() { let t = format(\"abc\"); var lx = L { src: t[..], pos: 0 }; lx.adv(); print(lx.src, \"\\n\"); }");
    assert!(flowing().is_empty());
    assert!(flows_in("main").is_empty() && flows_in("L.adv").is_empty());
}

#[test]
fn gate_peek_merges_no_flow() {
    accepted("struct L<'a> { src: str, pos: i64, peeked: Option<str> }\nimpl L {\n fn word(var self) -> Option<str> { if self.pos >= self.src.len { return None; } let s = self.pos; self.pos += 1; Some(self.src[s..s + 1]) }\n fn peek(var self) -> Option<str> { if self.peeked.is_none() { self.peeked = self.word(); } self.peeked }\n}\nfn main() { let t = format(\"ab\"); var lx = L { src: t[..], pos: 0, peeked: None }; print(lx.peek().unwrap(), \"\\n\"); }");
    assert!(flowing().is_empty());
}

// ---- LT1p-c: F8 (`&` of view-holding places), F9, LD532, LD542–LD545

fn f8_of(text: &str) -> bool {
    compile(text).prog.as_ref().is_some_and(|p| p.f8)
}

#[test]
fn f8_gate_off_for_main_programs() {
    // (`&ws[1]` of a static `[dyn]str`, VB50's `take(&self.peeked)`: main's.)
    assert!(!f8_of("var G: [dyn]str = [];\nfn keep(q: *str) { G.push(*q); }\nfn main() { var ws: [dyn]str = []; ws.push(\"a\"); keep(&ws[0]); }"));
    assert!(!f8_of("struct L<'a> { src: str, peeked: Option<str> }\nimpl L { fn next(var self) -> Option<str> { take(&self.peeked) } }\nfn main() {}"));
}

#[test]
fn f8_forms_accepted() {
    assert!(f8_of("fn main() { var s: str = \"lit\"; let t = format(\"x\"); let q = &s; *q = t[..]; print(s, \"\\n\"); }"));
    accepted("fn main() { let s = format(\"ab\"); var t = (s[0..1], 1); let q = &t.0; *q = s[1..2]; print(t.0, \"\\n\"); }");
    accepted("fn main() { let t = format(\"ab\"); var o: Option<str> = None; let q = &o; *q = Some(t[1..2]); print(o.unwrap(), \"\\n\"); }");
    accepted("struct L<'a> { src: str, pos: i64 }\nfn bump<'a>(p: *str<'a>) { *p = (*p)[1..]; }\nfn main() { let t = format(\"abc\"); var lx = L { src: t[..], pos: 0 }; bump(&lx.src); print(lx.src, \"\\n\"); }");
}

#[test]
fn f8_flows_followed() {
    refused_with("fn main() { var s: str = \"lit\"; { let t = format(\"x\"); let q = &s; *q = t[..]; } print(s, \"\\n\"); }", "while a view of it is in use");
    refused_with("fn put<'a>(p: *str<'a>, t: str<'a>) { *p = t; }\nfn main() { var x: str = \"a\"; { let u = format(\"u\"); put(&x, u[..]); } print(x, \"\\n\"); }", "while a view of it is in use");
}

#[test]
fn f9_static_reads() {
    refused_with("var G: str = \"\";\nfn main() { let t = format(\"x\"); var x: str = t[..]; let q = &x; G = *q; }", "can't store this str");
    refused_with("var G: str = \"\";\nfn keepf<'a>(p: *str<'a>) { G = *p; }\nfn main() {}", "can't store this str");
    refused_with("var G: str = \"\";\nfn main() { var x: str = \"lit\"; let t = format(\"x\"); let q = &x; *q = t[..]; G = x; }", "can't store this str");
}

#[test]
fn ld532_escapes_refused() {
    let what = "can go only to a function that names its lifetime";
    refused_with("fn main() { let t = format(\"x\"); var x: str = t[..]; let q = &x; let c = || (*q).len; print(c(), \"\\n\"); }", what);
    refused_with("fn keep(p: (*const str, i64)) {}\nfn main() { var x: str = \"a\"; keep((&x, 1)); }", what);
    refused_with("fn keep(p: *str) {}\nfn main() { var x: str = \"a\"; let k = keep; k(&x); }", what);
    refused_with("fn keep(p: *str) {}\nfn main() { var x: str = \"a\"; keep(&x); }", what);
}

#[test]
fn ld542_ld544_storage_refused() {
    let what = "this view is of static storage";
    refused_with("fn put<'a>(a: *str<'a>, b: *str<'a>) { *a = *b; }\nfn main() { var ws: [dyn]str = []; ws.push(\"a\"); var x: str = \"b\"; put(&ws[0], &x); }", what);
    refused_with("fn main() { var ws: [dyn]str = []; ws.push(\"a\"); var y: str = \"b\"; var r = &y; r = &ws[0]; }", what);
    refused_with("fn main() { var ws: [dyn]str = []; ws.push(\"a\"); var x: str = \"b\"; swap(&ws[0], &x); }", what);
    // (A read-only F8 parameter takes static storage.)
    accepted("fn len<'a>(p: *const str<'a>) -> i64 { (*p).len }\nfn main() { var ws: [dyn]str = []; ws.push(\"ab\"); print(len(&ws[0]), \"\\n\"); }");
}

#[test]
fn ld545_nested_refused() {
    refused_with("fn put2<'a>(t: (*str<'a>, i64), q: *const str<'a>) { *t.0 = *q; }\nfn main() {}", "kept in storage");
}

// ---- F7 (the built review's MINOR 4): owners, swaps, `take`

#[test]
fn f7_push_through_view() {
    accepted("struct L<'a> { s: str }\nfn add<'a>(all: *[dyn]L<'a>, l: L<'a>) { all.push(l); }\nfn main() { let t = format(\"ab\"); var all: [dyn]L = []; add(&all, L { s: t[0..1] }); print(all.len, \"\\n\"); }");
    refused_with("struct L<'a> { s: str }\nfn add<'a>(all: *[dyn]L<'a>, l: L<'a>) { all.push(l); }\nfn main() { var all: [dyn]L = []; { let t = format(\"ab\"); add(&all, L { s: t[..] }); } print(all[0].s, \"\\n\"); }", "while a view of it is in use");
}

#[test]
fn f7_swap_through_views() {
    accepted("struct R<'a> { s: str }\nfn ex<'a>(p: *R<'a>, q: *R<'a>) { swap(p, q); }\nfn main() { let a = format(\"a\"); let b = format(\"b\"); var x = R { s: a[..] }; var y = R { s: b[..] }; ex(&x, &y); print(x.s, y.s, \"\\n\"); }");
    refused_with("struct R<'a> { s: str }\nfn ex<'a>(p: *R<'a>, q: *R<'a>) { swap(p, q); }\nfn main() { let a = format(\"a\"); var x = R { s: a[..] }; { let b = format(\"b\"); var y = R { s: b[..] }; ex(&x, &y); } print(x.s, \"\\n\"); }", "while a view of it is in use");
}

#[test]
fn f7_take_of_local() {
    accepted("struct S<'a> { f: str }\nfn main() { let t = format(\"x\"); var all: [dyn]S = []; all.push(S { f: t[..] }); let x = take(&all); print(x[0].f, \"\\n\"); }");
    refused_with("struct S<'a> { f: str }\nfn main() { let t = format(\"x\"); var all: [dyn]S = []; all.push(S { f: t[..] }); let x = take(&all); drop(t); print(x[0].f, \"\\n\"); }", "cannot move `t`");
    // (MAJOR 2: a `[N]` array of view structs keeps LD59's refusal.)
    refused_with("struct R<'a> { r: *const [dyn]i64, n: i64 }\nfn main() { var v: [dyn]i64 = []; v.push(4); var arr = [R { r: &v, n: 1 }]; let old = take(&arr); }", "where klc can't follow them");
}

#[test]
fn f1b_subview_path() {
    // (BLOCKER 1: a store through a view of a part of a split target reads
    // the part's own lifetime.)
    refused_with("struct In<'a> { s: str }\nstruct Two<'a, 'b> { x: In<'a>, y: In<'b> }\nfn put<'a, 'b>(p: *Two<'a, 'b>, t: str<'a>) { let q = &p.y; q.s = t; }\nfn main() {}", "may only take views of what it holds");
    refused_with("struct S<'a> { f: str }\nstruct O<'a, 'b> { x: str<'a>, sv: *'b S<'b> }\nfn put<'a, 'b>(p: *O<'a, 'b>, t: str<'a>) { p.sv.f = t; }\nfn main() {}", "may only take views of what it holds");
}

#[test]
fn f4_writable_slice_param() {
    accepted("struct S<'a> { f: str, n: i64 }\nfn put<'a>(ps: []S<'a>, t: str<'a>) { ps[0].f = t; }\nfn main() { let a = format(\"one\"); let b = format(\"two\"); var arr = [S { f: a[..], n: 0 }]; put(arr[..], b[..]); print(arr[0].f, \"\\n\"); }");
}
