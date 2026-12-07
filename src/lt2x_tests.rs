//! Unit tests of milestone LT2x (plan §38.36): type-invisible holders.
//! X1/X3's positions in `FnRegions`, X2's coercion by position, own.rs's
//! judgement of str holders (X4, LD586, LD587), the active set (X5: none
//! in a program main compiles), X7's allow-list and its confinement, X8,
//! and the audit of klc's two library bodies the place rule lets through
//! (LD585).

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

fn refused(text: &str, part: &str) {
    let e = errors(text);
    assert!(e.iter().any(|m| m.contains(part)), "expected an error with {part:?}, got {e:?}\n{text}");
}

fn func(p: &Program, name: &str) -> usize {
    p.funcs.iter().position(|f| f.name == name).unwrap_or_else(|| panic!("no function {name}"))
}

const REST: &str = "struct Rest<'a> { s: str, n: i64 }
trait Show { fn show(self) -> i64; }
impl Show for Rest { fn show(self) -> i64 { self.s.len + self.n } }
struct P { n: i64 }
impl Show for P { fn show(self) -> i64 { self.n } }
var G: [dyn]box dyn Show = [];
";

fn with_rest(body: &str) -> String {
    format!("{REST}{body}")
}

/// X1, X3 (LD560, LD580, LD554): a top-level `+ 'a` is a position of `'a`
/// in a function or inherent method that isn't generic; `'_` and
/// `'static` add none (main's meaning).
#[test]
fn positions() {
    let p = ok(&with_rest("fn shower<'a>(r: Rest<'a>) -> box dyn Show + 'a { box r }
fn run<'a>(b: box dyn Show + 'a) -> i64 { b.show() }
fn keep(b: box dyn Show + '_) { G.push(b); }
fn keep2(b: box dyn Show + 'static) { G.push(b); }
fn main() { print(run(shower(Rest { s: \"x\", n: 1 })), \"\\n\"); }
"));
    let r = |n: &str| p.funcs[func(&p, n)].regions.clone();
    let sh = r("shower").expect("regions");
    assert!(sh.obj_ret.is_some() && sh.any_obj());
    assert!(matches!(sh.ret, crate::names::regions::Ret::Labels(ref l) if l.len() == 1));
    assert!(r("run").is_some_and(|x| x.obj[0].is_some()));
    assert!(!r("keep").is_some_and(|x| x.any_obj()));
    assert!(!r("keep2").is_some_and(|x| x.any_obj()));
    refused(&with_rest("fn run<'a, T: Show>(x: T, b: box dyn Show + 'a) -> i64 { b.show() }\nfn main() {}\n"), "as a trait object's bound");
    refused(&with_rest("fn maybe<'a>(r: Rest<'a>) -> Option<box dyn Show + 'a> { None }\nfn main() {}\n"), "as a trait object's bound");
}

/// X2 (LD555, LD577, LD579, LD595): the coercion of a view struct into a
/// `box dyn` is accepted at a body's local, a cast, a branch of one, a
/// result or parameter written `+ 'a`; YD30 stays at every `'static`
/// position: a signature's default, a global, a captured local.
#[test]
fn coercion_positions() {
    ok(&with_rest("fn main() { let t = format(\"ab\"); let b: box dyn Show = box Rest { s: t[..], n: 1 }; print(b.show(), \"\\n\"); }\n"));
    ok(&with_rest("fn main() { let t = format(\"ab\"); let r = Rest { s: t[..], n: 1 }; let b = box r as box dyn Show; print(b.show(), \"\\n\"); }\n"));
    ok(&with_rest("fn pick<'a>(x: Rest<'a>, y: Rest<'a>, c: bool) -> box dyn Show + 'a { if c { box x } else { box y } }\nfn main() { print(pick(Rest { s: \"a\", n: 1 }, Rest { s: \"b\", n: 2 }, true).show(), \"\\n\"); }\n"));
    let yd30 = "can't hold a `Rest`";
    refused(&with_rest("fn mk(r: Rest) -> box dyn Show { box r }\nfn main() {}\n"), yd30);
    // (A body's written `+ 'static` is main's own refusal, LD595.)
    refused(&with_rest("fn main() { let t = format(\"ab\"); let b: box dyn Show + 'static = box Rest { s: t[..], n: 1 }; print(b.show()); }\n"), "lifetimes are inferred in a body");
    refused(&with_rest("fn main() { let t = format(\"ab\"); var b: box dyn Show = box P { n: 1 }; var f = || { b = box Rest { s: t[..], n: 1 }; }; f(); print(b.show()); }\n"), yd30);
    refused(&with_rest("fn main() { let t = format(\"ab\"); G.push(box Rest { s: t[..], n: 1 }); }\n"), yd30);
}

/// X4 (LD558, LD586, LD587): own.rs's dynamic str holders: a local given
/// a non-static str by `push`, `insert` (`vec$`), an element assignment or
/// a literal; a store through another view keeps main's error; raw-made
/// text never enters a holder or a view struct in an active function.
#[test]
fn own_holders() {
    let p = ok("fn main() {
    let t = format(\"abc\");
    var ws: [dyn]str = [];
    ws.push(t[0..1]);
    ws.insert(0, t[1..2]);
    ws[0] = t[2..3];
    let a: [2]str = [t[0..1], \"x\"];
    var st: [dyn]str = [];
    st.push(\"lit\");
    print(ws[0], a[0], st[0], \"\\n\");
}
");
    let m = func(&p, "main");
    let f = &p.funcs[m];
    let info = crate::own::holder_info(&p, f, &|| m, false);
    let names: Vec<&str> = info.dynamic.iter().map(|&i| f.locals[i].name.as_str()).collect();
    assert!(names.contains(&"ws") && names.contains(&"a") && !names.contains(&"st"), "{names:?}");
    refused("fn main() { let t = format(\"ab\"); var ws: [dyn]str = []; let p = &ws; p.push(t[..]); print(ws.len); }\n", "can't store this str in a [dyn]str array");
    refused("fn main() { let t = format(\"abc\"); unsafe { let r = t[..] as []raw u8; let s = r[0..3] as str; var ws: [dyn]str = []; ws.push(s); print(ws.len); } }\n", "memory through a raw pointer");
    refused(&with_rest("fn main() { let t = format(\"abc\"); unsafe { let r = t[..] as []raw u8; let s = r[0..3] as str; let b: box dyn Show = box Rest { s: s, n: 0 }; print(b.show()); } }\n"), "memory through a raw pointer");
}

/// X5 (LD552): no function of a program main compiles is active (the
/// governing probes g01–g08's shapes); the new forms make one.
#[test]
fn active_set() {
    for text in [
        with_rest("fn keep(b: box dyn Show + '_) { G.push(b); }\nfn main() { keep(box P { n: 3 }); let b: box dyn Show = box P { n: 1 }; G.push(b); }\n"),
        "var G: [dyn]str = [];\nfn main() { var v: [dyn]str = []; v.push(\"a\"); var ws: [dyn]str = []; ws.push(v[0]); G.push(ws[0]); let a: [2]str = [\"x\", \"y\"]; print(a[0], G.len); }\n".to_string(),
        "var G: [dyn]box dyn Fn() -> i64 = [];\nfn main() { let n = 3; G.push(box move || n); }\n".to_string(),
    ] {
        let p = ok(&text);
        for i in 0..p.funcs.len() {
            assert!(!crate::borrow::active_of(&p, i), "{} is active in\n{text}", p.funcs[i].name);
        }
    }
    let p = ok(&with_rest("fn shower<'a>(r: Rest<'a>) -> box dyn Show + 'a { box r }\nfn main() { let t = format(\"ab\"); print(shower(Rest { s: t[..], n: 1 }).show(), \"\\n\"); }\n"));
    assert!(crate::borrow::active_of(&p, func(&p, "shower")));
    assert!(crate::borrow::active_of(&p, func(&p, "main")));
    let p = ok("fn main() { let t = format(\"ab\"); var ws: [dyn]str = []; ws.push(t[..]); print(ws[0]); }\n");
    assert!(crate::borrow::active_of(&p, func(&p, "main")));
}

/// X7 (LD551, LD559, LD576, LD584): the allow-list's forms are accepted;
/// every other use of a holder holding a loan is refused, a view into one
/// (`&ws[0]`, a temporary's too) included.
#[test]
fn confinement() {
    ok(&with_rest("fn see(s: *const dyn Show) -> i64 { s.show() }
fn run<'a>(b: box dyn Show + 'a) -> i64 { b.show() }
fn main() {
    let t = format(\"abc\");
    var b: box dyn Show = box Rest { s: t[..], n: 1 };
    let c = b;
    print(see(c), c.show(), \"\\n\");
    b = box Rest { s: t[..], n: 2 };
    print(run(b), \"\\n\");
    var ws: [dyn]str = [];
    ws.push(t[0..1]);
    ws.truncate(1);
    for w in ws { print(w); }
    print(ws.len, ws[0], \"\\n\");
}
"));
    let held = "may hold views";
    refused(&with_rest("fn main() { let t = format(\"ab\"); let b: box dyn Show = box Rest { s: t[..], n: 1 }; G.push(b); }\n"), held);
    refused(&with_rest("fn keep(b: box dyn Show) { G.push(b); }\nfn main() { let t = format(\"ab\"); let b: box dyn Show = box Rest { s: t[..], n: 1 }; keep(b); }\n"), held);
    refused(&with_rest("fn id<T>(x: T) -> T { x }\nfn main() { let t = format(\"ab\"); let b: box dyn Show = box Rest { s: t[..], n: 1 }; print(id(b).show()); }\n"), held);
    refused(&with_rest("fn main() { let t = format(\"ab\"); let b: box dyn Show = box Rest { s: t[..], n: 1 }; let p = &b; print(p.show()); }\n"), held);
    refused("var G: [dyn]str = [];\nfn keep(p: *const str) { G.push(*p); }\nfn main() { let t = format(\"ab\"); var ws: [dyn]str = []; ws.push(t[..]); keep(&ws[0]); }\n", held);
    refused("fn main() { let t = format(\"ab\"); var ws: [dyn]str = []; ws.push(t[..]); for w in &ws { print(*w); } }\n", held);
    refused("fn main() { let t = format(\"ab\"); var ws: [dyn]str = []; ws.push(t[..]); ws.sort(); }\n", held);
    refused("var G: [dyn]str = [];\nfn main() { let t = format(\"ab\"); var ws: [dyn]str = []; ws.push(t[..]); G = ws; }\n", held);
    // (A value with no loan is plain data: LD49's value test.)
    ok(&with_rest("fn mk<'a>(r: Rest<'a>) -> box dyn Show + 'a { box r }\nfn keep(b: box dyn Show) { G.push(b); }\nfn main() { keep(mk(Rest { s: \"lit\", n: 1 })); }\n"));
}

/// X6, X8 (LD563, LD564): what a holder holds is used where its content
/// is: a write of the text while the box (or a str read out of a holder)
/// lives, and a `Drop` box outliving its text, are refused.
#[test]
fn uses() {
    let write = "cannot assign to `t`";
    refused(&with_rest("fn main() { var t = format(\"ab\"); let b: box dyn Show = box Rest { s: t[..], n: 1 }; t = format(\"x\"); print(b.show()); }\n"), write);
    refused("fn main() { var t = format(\"ab\"); var ws: [dyn]str = []; ws.push(t[0..1]); t = format(\"x\"); print(ws[0]); }\n", write);
    refused("fn main() { var t = format(\"ab\"); let a: [2]str = [t[0..1], t[1..2]]; let c = a; t = format(\"x\"); print(c[0]); }\n", write);
    refused("struct G2<'a> { s: str }
impl Drop for G2 { fn drop(var self) { print(self.s); } }
trait Tag { fn tag(self) -> i64; }
impl Tag for G2 { fn tag(self) -> i64 { 1 } }
fn main() { var a = format(\"one\"); let g: box dyn Tag = box G2 { s: a[..] }; a = format(\"two\"); print(\"end\"); }
", "cannot assign to `a`");
}

/// LD585: the place rule lets W4/W5 hand a holder's view to klc's
/// `truncate` and `rotate_in` only; their bodies return nothing and only
/// move or drop elements within the `[dyn]` they are given.
#[test]
fn moves_only_bodies() {
    let p = ok("fn main() { var ws: [dyn]str = []; ws.push(\"a\"); ws.insert(0, \"b\"); ws.truncate(1); ws.clear(); print(ws.len); }\n");
    for name in ["$slice.truncate", "$slice.rotate_in"] {
        let f = &p.funcs[func(&p, name)];
        assert_eq!(f.ret, Type::Unit, "{name}");
        let mut bad = Vec::new();
        crate::own::walk_block(&f.body, &mut |e| match &e.kind {
            H::Global(_) | H::Append(..) | H::BoxNew(_) | H::Unsize(_) | H::Swap(..) | H::Return(Some(_), _) => bad.push(format!("{:?}", std::mem::discriminant(&e.kind))),
            H::Call(g, ..) if !["$slice.set_len", "$slice.swap_at"].contains(&p.funcs[*g].name.as_str()) => bad.push(p.funcs[*g].name.clone()),
            _ => {}
        }, &mut |_| {});
        assert!(bad.is_empty(), "{name}: {bad:?}");
    }
}
