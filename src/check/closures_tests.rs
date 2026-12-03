//! Unit tests of closures (milestone J, plan §30.11): the capture table
//! (each row, the 16-byte rule), a closure's type parameters (exactly
//! those its captures and signature mention, JD38), the `Fn` traits'
//! rules for closures, function types and views of them (§30.4.3), and
//! the call-only and result-only fixpoints (§30.5.5, §30.5.9), cycles
//! included.

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};
use crate::types::{CaptureMode, FnKind, Type, View as V};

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

/// The captures (name, mode) and kind of the program's closures, in the
/// order they were made.
fn closures(p: &crate::hir::Program) -> Vec<(Vec<(String, CaptureMode)>, FnKind, usize)> {
    p.structs.iter().filter_map(|s| s.closure.as_ref().map(|c| (c.captures.iter().map(|x| (x.name.clone(), x.mode)).collect(), c.kind, s.params.len()))).collect()
}

#[test]
fn capture_table() {
    let p = ok("fn main() {\n    let a = 1;\n    let big: [3]i64 = [1, 2, 3];\n    let pair: (i64, i64) = (1, 2);\n    let odd: (i64, i64, u8) = (1, 2, 3);\n    var v = 2;\n    var w = 3;\n    let s = format(\"x\");\n    let t = format(\"y\");\n    let lit = \"z\";\n    let f = || a + big[0] + pair.0 + odd.0 + v + s.len + lit.len;\n    let g = || { w += 1; w };\n    let h = || { let u = t; u.len };\n    print(f(), g(), h(), \"\\n\");\n}\n");
    let cs = closures(&p);
    use CaptureMode::*;
    assert_eq!(cs[0].0, vec![("a".into(), Copy), ("big".into(), View(V::Const)), ("pair".into(), Copy), ("odd".into(), View(V::Const)), ("v".into(), View(V::Const)), ("s".into(), View(V::Const)), ("lit".into(), StaticStr)]);
    assert_eq!(cs[0].1, FnKind::Fn);
    assert_eq!(cs[1].0, vec![("w".into(), View(V::Mut))]);
    assert_eq!(cs[1].1, FnKind::Mut);
    assert_eq!(cs[2].0, vec![("t".into(), Move)]);
    assert_eq!(cs[2].1, FnKind::Once);
}

#[test]
fn move_captures() {
    let p = ok("fn main() {\n    let big: [3]i64 = [1, 2, 3];\n    var n = 0;\n    let s = format(\"x\");\n    var f = move || { n += big[0]; s.len + n };\n    print(f(), \"\\n\");\n}\n");
    let cs = closures(&p);
    use CaptureMode::*;
    assert_eq!(cs[0].0, vec![("n".into(), Copy), ("big".into(), Copy), ("s".into(), Move)]);
    assert_eq!(cs[0].1, FnKind::Mut);
}

/// A closure's type parameters are those its captures and signature
/// mention (JD38): `pos` none, `better` one.
#[test]
fn closure_type_parameters() {
    let p = ok("fn largest<T: Ord + Copy, U>(xs: []const T, u: U) -> T {\n    let better = |a: T, b: T| -> T { if a > b { a } else { b } };\n    let pos = |i: i64| i >= 0;\n    let holds = move |k: i64| { let x = u; k };\n    var m = xs[0];\n    for i in 1..xs.len {\n        if pos(i) { m = better(m, xs[i]); }\n    }\n    m\n}\nfn main() { print(largest([1, 2][..], 3), \"\\n\"); }\n");
    let cs = closures(&p);
    assert_eq!(cs.iter().map(|c| c.2).collect::<Vec<_>>(), vec![1, 0, 1]);
}

/// §30.4.3's table: closures by their kind and signature, function types
/// all three (not with a view or `!` result), views by their target.
#[test]
fn fn_traits_table() {
    let p = ok("fn main() {\n    var n = 0;\n    let a = |x: i64| x;\n    var b = move |x: i64| { n += x; n };\n    let s = format(\"x\");\n    let c = move |x: i64| { let t = s; x + t.len };\n    print(a(1), b(1), c(1), \"\\n\");\n}\n");
    let d = p.defs();
    let l = &p.traits.lang;
    let args = crate::types::fn_args_type(&[Type::Int(crate::types::IntTy::I64)], &d);
    let holds = |t: &Type, k: FnKind| crate::gtraits::fn_holds(t, k, Some(&args), &d);
    let ids: Vec<Type> = p.structs.iter().enumerate().filter(|(_, s)| s.closure.is_some()).map(|(i, _)| Type::Struct(i)).collect();
    for (t, k) in ids.iter().zip([FnKind::Fn, FnKind::Mut, FnKind::Once]) {
        for want in [FnKind::Once, FnKind::Mut, FnKind::Fn] {
            assert_eq!(holds(t, want), want <= k, "{k:?} closure for {want:?}");
        }
    }
    let i64t = Type::Int(crate::types::IntTy::I64);
    let fnt = Type::Fn(vec![i64t.clone()], Box::new(i64t.clone()));
    assert!(holds(&fnt, FnKind::Fn));
    assert!(!holds(&Type::Fn(vec![i64t.clone()], Box::new(Type::Never)), FnKind::Once));
    assert!(!holds(&Type::Fn(vec![i64t.clone()], Box::new(Type::Str)), FnKind::Once));
    assert!(!holds(&Type::Fn(vec![Type::Int(crate::types::IntTy::I32)], Box::new(i64t.clone())), FnKind::Once));
    // `*G` has `FnMut` where `G: FnMut`; `*const G` everything where `G: Fn`.
    let mutc = Type::Ptr(Box::new(ids[1].clone()), V::Mut);
    assert!(holds(&mutc, FnKind::Mut) && !holds(&mutc, FnKind::Fn));
    assert!(!holds(&Type::Ptr(Box::new(ids[1].clone()), V::Const), FnKind::Once));
    assert!(holds(&Type::Ptr(Box::new(ids[0].clone()), V::Const), FnKind::Fn));
    let _ = l;
}

/// The call-only fixpoint (plan §30.5.5): forwarding by value, by view and
/// by capture keeps it, through mutual recursion; a function that keeps
/// its closure, or forwards it to one that does, isn't.
#[test]
fn call_only_fixpoint() {
    let p = ok("struct H<F> { f: F }\nfn keep<F: Fn()>(f: F) -> H<F> { H { f: f } }\nfn calls<F: Fn()>(f: F) { f(); }\nfn fwd<F: Fn()>(f: F) { calls(f); }\nfn bad<F: Fn()>(f: F) { let h = keep(f); }\nfn ping<F: Fn()>(n: i64, f: *const F) { if n > 0 { pong(n - 1, f); } }\nfn pong<F: Fn()>(n: i64, f: *const F) { f(); if n > 0 { ping(n - 1, f); } }\nfn cap<F: Fn()>(f: F) { calls(|| f()); }\nfn main() { calls(|| {}); fwd(|| {}); bad(|| {}); let c = || {}; ping(2, &c); cap(|| {}); }\n");
    let name = |s: &str| (0..p.funcs.len()).find(|&i| p.funcs[i].name == s).unwrap();
    let only = |f: &str| {
        let id = name(f);
        p.verdicts.call_only.iter().filter(|((g, _), _)| *g == id).all(|(_, v)| v.is_none())
    };
    for f in ["calls", "fwd", "ping", "pong", "cap"] {
        assert!(only(f), "{f} should be call-only: {:?}", p.verdicts.call_only);
    }
    assert!(!only("keep") && !only("bad"));
}

/// The result-only fixpoint (plan §30.5.9).
#[test]
fn result_only_fixpoint() {
    let p = ok("fn with<R, F: FnOnce() -> R>(f: F) -> R { let r = f(); r }\nfn twice<R, F: FnOnce() -> R>(f: F) -> R { with(f) }\nfn opt<R, F: FnMut() -> Option<R>>(f: F) -> Option<R> { var f = f; if let Some(r) = f() { return Some(r); } None }\nfn store<R, F: FnOnce() -> R>(f: F) -> [dyn]R { var v: [dyn]R = []; append(&v, f()); v }\nfn main() { with(|| {}); twice(|| {}); opt(|| Some(())); let v = store(|| 1); }\n");
    let name = |s: &str| (0..p.funcs.len()).find(|&i| p.funcs[i].name == s).unwrap();
    let r = |f: &str| {
        let id = name(f);
        p.verdicts.result_only.iter().filter(|((g, q), _)| *g == id && p.params[*q].name == "R").all(|(_, v)| v.is_none())
    };
    assert!(r("with") && r("twice") && r("opt"));
    assert!(!r("store"));
}

/// Plan §30.6.2, §30.6.4: the closure parameter of every consumer of
/// `Iterator` is call-only (so view closures may be given), and every
/// adapter's isn't (it keeps it): an edit of the library that breaks
/// either fails here.
#[test]
fn library_closure_parameters() {
    let p = ok("fn main() { let a: i64 = (0..3).map(|x| x).sum(); var v = [2, 1]; v.sort(); print(a, v, \"\\n\"); }\n");
    let only = |m: &str| -> bool {
        let ids: Vec<usize> = (0..p.funcs.len()).filter(|&i| p.funcs[i].name.ends_with(&format!("Iterator::{m}"))).collect();
        let vs: Vec<_> = p.verdicts.call_only.iter().filter(|((g, _), _)| ids.contains(g)).collect();
        assert!(!vs.is_empty(), "`Iterator.{m}` has a closure parameter");
        vs.iter().all(|(_, v)| v.is_none())
    };
    for m in crate::jlib::ITER_METHODS {
        let adapter = crate::jlib::ADAPTERS.iter().any(|(a, _)| *a == m);
        assert_eq!(only(m), !adapter, "`Iterator.{m}`'s closure parameter is {}call-only", if adapter { "" } else { "not " });
    }
    // lib/slice.kl: every function's `Fn`-bounded parameter (§30.6.4).
    let slice: Vec<usize> = (0..p.funcs.len()).filter(|&i| p.funcs[i].name.starts_with("$slice.")).collect();
    let with_f: Vec<&str> = slice.iter().filter(|&&i| p.verdicts.call_only.keys().any(|(g, _)| *g == i)).map(|&i| p.funcs[i].name.as_str()).collect();
    for f in ["$slice.sort_by", "$slice.sort_by_key", "$slice.retain", "$slice.stable", "$slice.insertion", "$slice.sym_merge", "$slice.less"] {
        assert!(with_f.contains(&f), "{f} has a closure parameter: {with_f:?}");
    }
    for &i in &slice {
        for ((g, q), v) in &p.verdicts.call_only {
            assert!(*g != i || v.is_none(), "`{}`'s `{}` isn't call-only: {v:?}", p.funcs[i].name, q);
        }
    }
}

/// JD36: lib/slice.kl's functions take `T = str` (check/sorts.rs), sound
/// because each uses `T` only as its sequence's element type and behind
/// `*const T` (and raw views of the sequence), and moves elements only by
/// `swap` and `retain`'s `take` of a removed one. This walks the file's
/// tokens: every `T` is in one of those forms, and nothing else names a
/// value of type `T` (no `let x: T`, no `-> T`, no `Option<T>`, no
/// assignment of an element).
#[test]
fn slice_str_walk() {
    // (Milestone E's helpers that give or take elements by value, `pop` to
    // `extend_from_slice`, are never given a `str`: check/dyn_methods.rs.
    // `truncate` and `rotate_in` are walked.)
    let whole = crate::driver::SLICE_KL;
    let (lo, hi) = (whole.find("/// `v.pop()`").expect("E's `pop`"), whole.rfind("//# end").expect("E's region's end"));
    let text = &format!("{}{}", &whole[..lo], &whole[hi..]);
    assert!(text.contains("fn truncate<T>") && text.contains("fn rotate_in<T>"));
    let mut d = crate::diag::Diags::default();
    let toks: Vec<String> = crate::lexer::lex(text, 0, &mut d).into_iter().map(|t| format!("{:?}", t.tok)).collect();
    let is = |i: usize, s: &str| toks.get(i).is_some_and(|t| t.contains(&format!("\"{s}\"")) || t == s);
    let mut n = 0;
    for i in 0..toks.len() {
        if !is(i, "T") {
            continue;
        }
        n += 1;
        let before: Vec<&str> = (i.saturating_sub(3)..i).map(|j| toks[j].as_str()).collect();
        let ctx = format!("{} T {}", before.join(" "), toks.get(i + 1).map_or("", String::as_str));
        // `<T`, `, T` among a parameter list or `T:` a bound; `[]T`,
        // `[dyn]T`, `*const T`, `[]raw T`; `<T>` of a call's or a type's
        // arguments.
        let ok = (is(i + 1, "Colon") || is(i + 1, "Comma") || is(i + 1, "Gt") || is(i + 1, "RParen") || is(i + 1, "LBrace") || is(i + 1, "Semi") || is(i + 1, "Eq") || is(i + 1, "Pipe") || is(i + 1, "As"))
            && (is(i - 1, "Lt") || is(i - 1, "Comma") || is(i - 1, "RBracket") || is(i - 1, "Const") || is(i - 1, "raw"));
        assert!(ok, "lib/slice.kl names `T` outside the forms JD36 allows: {ctx}");
        // Not a value's type: `x: T`, `-> T`.
        assert!(!(is(i - 1, "Colon") || is(i - 1, "Arrow")), "lib/slice.kl gives a value the type `T`: {ctx}");
    }
    assert!(n > 20, "the walk saw {n} `T`s");
    for bad in ["Option<T>", ": T ", ": T,", ": T)", "-> T", "= xs[", "= v["] {
        assert!(!text.contains(bad), "lib/slice.kl has `{bad}`");
    }
}
