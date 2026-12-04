//! Unit tests of view structs (milestone V-b1, plan §37.17): the mark's
//! parsing and refusals (with their fixes), the predicates of types.rs
//! (`view_struct`, `drop_runs_code`, `holds_writable`), the held results'
//! classes and their fixpoint (mutual recursion, a class lowered by a
//! callee, a part shortened), and the fail-closed refusal of a view of a
//! view struct whose held loans borrow.rs can't find.

use crate::borrow::HeldClass;
use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};
use crate::types::Type;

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

/// The errors' messages and their fixes' edits (as text replacing spans).
fn errors(text: &str) -> Vec<(String, Vec<String>)> {
    let f = compile(text);
    f.diags.list.iter().filter(|d| !d.warning).map(|d| (d.msg.clone(), d.fixes.iter().map(|x| apply(text, &x.edits)).collect())).collect()
}

/// `text` with the edits made.
fn apply(text: &str, edits: &[(crate::diag::Span, String)]) -> String {
    let mut out = text.to_string();
    let mut es = edits.to_vec();
    es.sort_by_key(|e| std::cmp::Reverse(e.0.lo));
    for (s, t) in es {
        out.replace_range(s.lo as usize..s.hi as usize, &t);
    }
    out
}

fn struct_named<'p>(p: &'p crate::hir::Program, n: &str) -> usize {
    (0..p.structs.len()).find(|&i| p.structs[i].name == n).unwrap_or_else(|| panic!("no struct {n}"))
}

fn func_named(p: &crate::hir::Program, n: &str) -> usize {
    (0..p.funcs.len()).find(|&i| p.funcs[i].name == n || p.funcs[i].name.ends_with(&format!("::{n}"))).unwrap_or_else(|| panic!("no function {n}"))
}

#[test]
fn the_mark() {
    let p = ok("struct Lexer<'a> { src: str, pos: i64 }\nstruct Window<'a, T> { data: []const T, at: i64 }\nenum Tok<'a> { Word(str), Num(i64) }\nstruct Person { name: str }\nfn main() {\n    let w = Window { data: [1, 2][..], at: 0 };\n    print(w.at, \"\\n\");\n}\n");
    let d = p.defs();
    assert!(p.structs[struct_named(&p, "Lexer")].views);
    assert!(p.structs[struct_named(&p, "Window")].views);
    assert!(!p.structs[struct_named(&p, "Person")].views);
    assert!(crate::types::view_struct(&Type::Struct(struct_named(&p, "Lexer")), &d));
    assert!(!crate::types::view_struct(&Type::Struct(struct_named(&p, "Person")), &d));
    // An instance of a marked generic struct is a view struct too.
    let inst = (0..p.structs.len()).find(|&i| p.structs[i].inst.as_ref().is_some_and(|(t, _)| *t == struct_named(&p, "Window"))).expect("an instance of Window");
    assert!(crate::types::view_struct(&Type::Struct(inst), &d));
    let tok = (0..p.enums.len()).find(|&i| p.enums[i].name == "Tok").unwrap();
    assert!(p.enums[tok].views);
    assert!(crate::types::view_like(&Type::Tagged(tok), &d));
}

#[test]
fn the_marks_refusals() {
    let e = errors("struct S<'a> { n: i64 }\nfn main() {}\n");
    assert_eq!(e[0].0, "`S` is marked `<'a>` but holds no view: remove `'a`");
    assert_eq!(e[0].1, vec!["struct S { n: i64 }\nfn main() {}\n".to_string()]);
    let e = errors("struct S<'a, 'b> { s: str }\nfn main() {}\n");
    assert_eq!(e[0].0, "one `'a` marks a struct that holds views; Kl doesn't tell them apart");
    assert_eq!(e[0].1, vec!["struct S<'a> { s: str }\nfn main() {}\n".to_string()]);
    let e = errors("struct S<'static> { s: str }\nfn main() {}\n");
    assert!(e[0].0.starts_with("`'static` doesn't mark a struct"));
    let e = errors("struct S<T, 'a> { t: T, s: str }\nfn main() {}\n");
    assert_eq!(e[0].0, "the mark `'a` comes first, before the type parameters");
    assert_eq!(e[0].1, vec!["struct S<'a, T> { t: T, s: str }\nfn main() {}\n".to_string()]);
    let e = errors("struct L<'a> { s: str }\nfn f(l: *const L<'a>) -> str { l.s }\nfn main() {}\n");
    assert_eq!(e[0].0, "`'a` only marks the declaration: Kl checks views without lifetimes; write `L`");
    assert_eq!(e[0].1, vec!["struct L<'a> { s: str }\nfn f(l: *const L) -> str { l.s }\nfn main() {}\n".to_string()]);
    let e = errors("struct L<'a> { s: str }\nimpl<'a> L<'a> { fn get(self) -> str { self.s } }\nfn main() {}\n");
    assert_eq!(e.len(), 2, "{e:?}");
    assert_eq!(e[0].1, vec!["struct L<'a> { s: str }\nimpl L<'a> { fn get(self) -> str { self.s } }\nfn main() {}\n".to_string()]);
    assert_eq!(e[1].1, vec!["struct L<'a> { s: str }\nimpl<'a> L { fn get(self) -> str { self.s } }\nfn main() {}\n".to_string()]);
    // An unmarked struct's refusal of a view field: main's, with the help
    // and the fix that marks it.
    let e = errors("struct Window { data: []const i64 }\nfn main() {}\n");
    assert_eq!(e[0].0, "the field `Window.data` can't be a view ([]const i64)");
    assert_eq!(e[0].1, vec!["struct Window<'a> { data: []const i64 }\nfn main() {}\n".to_string()]);
    let e = errors("struct Pair<T> { a: T, data: []const i64 }\nfn main() {}\n");
    assert_eq!(e[0].1, vec!["struct Pair<'a, T> { a: T, data: []const i64 }\nfn main() {}\n".to_string()]);
}

#[test]
fn predicates() {
    let p = ok("struct G { n: i64 }\nimpl Drop for G { fn drop(var self) { print(self.n, \"\\n\"); } }\nstruct Outer<'a> { g: G, s: str }\nstruct Plain<'a> { s: str, buf: String }\nstruct Ro<'a> { s: str, w: *const i64, v: []const i64 }\nstruct Wr<'a> { w: *[dyn]i64 }\nstruct Nest<'a> { r: Ro, o: Option<*i64> }\nstruct PtrRo<'a> { lx: *Ro }\nfn main() {}\n");
    let d = p.defs();
    let t = |n: &str| Type::Struct(struct_named(&p, n));
    assert!(crate::types::drop_runs_code(&t("Outer"), &d));
    assert!(!crate::types::drop_runs_code(&t("Plain"), &d));
    assert!(crate::types::drop_runs_code(&Type::Dyn(Box::new(t("G"))), &d));
    assert!(!crate::types::holds_writable(&t("Ro"), &d));
    assert!(crate::types::holds_writable(&t("Wr"), &d));
    assert!(crate::types::holds_writable(&t("Nest"), &d));
    // VB59: a `*S` of a view struct of read-only views still writes `S`.
    assert!(crate::types::holds_writable(&t("PtrRo"), &d));
    assert!(crate::types::owner_value(&t("Plain"), &d));
    assert!(crate::types::tuple_like(&t("Ro"), &d));
}

/// The held results' classes (plan §37.4.3): copy, child, place, and parts.
#[test]
fn held_classes() {
    let p = ok("struct C<'a> { v: []const i64, at: i64, w: []const i64 }\nimpl C {\n    fn rest(self) -> []const i64 { self.v[self.at..] }\n    fn cur(self) -> *const i64 { &self.v[self.at] }\n    fn at_ref(self) -> *const i64 { &self.at }\n    fn either(self, b: bool) -> []const i64 { if b { self.v[..] } else { self.w[..] } }\n    fn via(self) -> *const i64 { self.cur() }\n    fn never(self) -> []const i64 { panic(\"no\") }\n}\nfn main() {}\n");
    let c = crate::borrow::held_classes(&p);
    let get = |n: &str| c.get(&func_named(&p, n)).cloned().unwrap_or_else(|| panic!("{n} isn't a candidate"));
    assert_eq!(get("rest"), (HeldClass::Copy, Some((vec![0], true))));
    assert_eq!(get("cur").0, HeldClass::Child);
    assert_eq!(get("at_ref").0, HeldClass::Place);
    // Two parts: their common start, the whole.
    assert_eq!(get("either"), (HeldClass::Copy, Some((vec![], false))));
    // A class lowered by a callee: a child through `cur`.
    assert_eq!(get("via").0, HeldClass::Child);
    // ⊤: it never returns.
    assert_eq!(get("never"), (HeldClass::Copy, None));
}

/// Mutual recursion (VB48, q71): the part shortens to where both helpers'
/// returns lie, and a pair returning one field's reslices keeps it.
#[test]
fn held_fixpoint() {
    let p = ok("struct S<'a> { x: str, y: str }\nimpl S {\n    fn a(self, n: i64) -> str { if n > 0 { return self.b(n - 1); } self.x[..] }\n    fn b(self, n: i64) -> str { if n > 0 { return self.a(n - 1); } self.y[..] }\n    fn c(self, n: i64) -> str { if n > 0 { return self.d(n - 1); } self.x[1..] }\n    fn d(self, n: i64) -> str { if n > 0 { return self.c(n - 1); } self.x[..] }\n}\nfn main() {}\n");
    let cl = crate::borrow::held_classes(&p);
    let get = |n: &str| cl.get(&func_named(&p, n)).cloned().unwrap();
    assert_eq!(get("a"), (HeldClass::Copy, Some((vec![], false))));
    assert_eq!(get("b"), (HeldClass::Copy, Some((vec![], false))));
    assert_eq!(get("c"), (HeldClass::Copy, Some((vec![0], true))));
    assert_eq!(get("d"), (HeldClass::Copy, Some((vec![0], true))));
}

/// Fail closed (VB39): a view of a view struct whose held loans borrow.rs
/// can't find (a call's result whose source is a by-value struct, used
/// directly: §37.20's cost) is refused,
/// never read as static; in a debug build the message says it is a klc
/// bug.
#[test]
fn fail_closed() {
    let e = errors("struct L<'a> { s: str }\nstruct P<'a> { lx: *const L }\nfn lx_of(p: P) -> *const L { p.lx }\nfn main() {\n    let t = format(\"x\");\n    let l = L { s: t[..] };\n    let pr = P { lx: &l };\n    let s = lx_of(pr).s;\n    print(s, \"\\n\");\n}\n");
    assert!(e.iter().any(|(m, _)| m == "klc can't tell what this `L` holds here: copy the struct into a local first"), "{e:?}");
}

