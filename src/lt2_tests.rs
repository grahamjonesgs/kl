//! Unit tests of milestone LT2 (plan §38.29.12–§38.29.14): the audited
//! set's table against klc's library as loaded (each identity names a
//! function, each admitting parameter is one of its parameters), the
//! audit's facts read from the bodies (no sink, calls only within the set),
//! the predicates R1 (`pva_writable`), R3′ (`hidden_owner`) and R6
//! (`drop_code`) on their shapes, and the call ids.

use crate::check::plainargs as pa;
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

/// A program that loads every region of klc's library (J's and E's: its
/// text names `map` and `collect`).
const ALL: &str = "fn main() {
    let v: [dyn]i64 = (0..3).map(|x| x).collect();
    let n = v.len;
    print(n, \"\\n\");
}
";

/// The functions of `p` whose identity is in the set (templates only).
fn set_funcs(p: &Program) -> Vec<(usize, String)> {
    let d = p.defs();
    (0..p.funcs.len())
        .filter(|&i| p.funcs[i].inst.is_none())
        .filter_map(|i| pa::identity(&p.funcs[i].name, &d).filter(|id| pa::admits(id).is_some()).map(|id| (i, id)))
        .collect()
}

/// The set's identities that LT2c's views region adds (absent before it).
fn views_region(id: &str) -> bool {
    ["$iter.Iter", "$iter.Bytes", "$iter.Copied", "$iter.Cloned", "$iter.iter_of", "$iter.bytes_of", "$iter.sum_ref_of", "$iter.product_ref_of"].iter().any(|k| id.contains(k))
}

/// Each identity in the set names a function of klc's library, once, and
/// each parameter it admits is one of that function's.
#[test]
fn set_table() {
    let p = ok(ALL);
    let found = set_funcs(&p);
    let views = found.iter().any(|(_, id)| views_region(id));
    for (k, ps) in pa::SET {
        if views_region(k) && !views {
            continue;
        }
        // (A closure's body shares its function's identity: not counted.)
        let fs: Vec<usize> = found.iter().filter(|(i, id)| id == k && !p.funcs[*i].name.contains("{closure#")).map(|(i, _)| *i).collect();
        assert_eq!(fs.len(), 1, "{k}: {} functions", fs.len());
        let names: Vec<&str> = p.funcs[fs[0]].tparams.iter().map(|q| p.params[*q].name.as_str()).collect();
        for q in *ps {
            assert!(names.contains(q), "{k} has no parameter {q} (it has {names:?})");
        }
    }
}

/// The audit's facts (plan §38.29.12.1, §38.29.13.2): no set function's
/// body (its closures' included) has a `box`, a `box dyn`, an `alloc`, a
/// `free`, a raw cast or raw type, a global, a register, a function value
/// or an indirect call; and every call it makes is of a set function, a
/// closure (an `Fn` trait's call, or a closure's body), a non-generic
/// function, or a function whose type arguments mention no admitting
/// parameter (`S.add` of `sum_of`'s number type).
#[test]
fn audit() {
    let p = ok(ALL);
    let d = p.defs();
    let raw = |t: &Type| format!("{t:?}").contains("Raw");
    for (i, id) in set_funcs(&p) {
        let f = &p.funcs[i];
        // Its admitting parameters, and their projections (`Self.Item`).
        let adm: Vec<crate::types::ParamId> = f.tparams.iter().copied().filter(|q| pa::admits(&id).unwrap().contains(&p.params[*q].name.as_str())).collect();
        let admitting = |q: crate::types::ParamId| {
            let mut q = q;
            for _ in 0..16 {
                if adm.contains(&q) {
                    return true;
                }
                match p.params[q].of {
                    crate::types::ParamOf::Projection(r) => q = r,
                    _ => return false,
                }
            }
            true
        };
        let mentions = |ts: &[Type]| {
            let mut qs = Vec::new();
            ts.iter().for_each(|t| crate::types::params_in(t, &d, &mut qs));
            qs.into_iter().any(admitting)
        };
        for l in &f.locals {
            assert!(!raw(&l.ty), "{id}: a raw local `{}`", l.name);
        }
        crate::own::walk_block(&f.body, &mut |e| {
            let bad = match &e.kind {
                H::Global(_) => Some("a global"),
                H::Alloc(_) | H::Free(_) => Some("alloc/free"),
                H::BoxNew(_) => Some("a box"),
                H::Unsize(_) => Some("a coercion to a trait object"),
                H::Cast(_) => Some("a cast"),
                H::RegRead(_) | H::RegWrite(..) | H::RegCompound(..) | H::RegWait(_) => Some("a register"),
                H::FuncRef(..) => Some("a function value"),
                H::CallIndirect(..) => Some("an indirect call"),
                H::Call(g, ts, _, _) if !ts.is_empty() => {
                    let gid = pa::identity(&p.funcs[*g].name, &d);
                    // (A closure's call reaches concrete code, or a
                    // closure of the set's own templates: LD228.)
                    let fn_call = ["$prelude.Fn::call", "$prelude.FnMut::call_mut", "$prelude.FnOnce::call_once"].contains(&p.funcs[*g].name.as_str());
                    (gid.as_deref().and_then(pa::admits).is_none() && !fn_call && !p.funcs[*g].name.contains("{closure#") && mentions(ts)).then_some("a call outside the set given an admitting parameter")
                }
                _ => None,
            };
            if raw(&e.ty) {
                panic!("{id}: an expression of a raw type");
            }
            if let Some(b) = bad {
                let callee = match &e.kind {
                    H::Call(g, ..) => p.funcs[*g].name.clone(),
                    _ => String::new(),
                };
                panic!("{id}: {b} {callee}");
            }
        }, &mut |_| {});
    }
}

/// R1, R3′ and R6's predicates on their shapes.
#[test]
fn predicates() {
    let p = ok("struct Rest<'a> { s: str }
struct W<'a> { p: *i64 }
struct D<'a> { s: str }
impl Drop for D { fn drop(var self) {} }
fn shapes(a: str, b: *const i64, c: *i64, e: []const i64, f: []i64, g: Rest, h: W, i: [dyn]*const i64, j: [dyn]*i64, k: (str, *const i64), l: Option<*i64>, m: [dyn]str, n: Option<[dyn]str>, o: Option<[dyn]*const i64>, q: D, r: Option<D>, s: (i64, [dyn]str), t: [dyn]Rest) {}
fn main() {}
");
    let d = p.defs();
    let f = p.funcs.iter().find(|f| f.name == "shapes").unwrap();
    let t = |n: &str| f.params.iter().map(|&k| &f.locals[k]).find(|l| l.name == n).unwrap().ty.clone();
    // Plain view arguments: the views and what holds them, not `[dyn]str`
    // (static storage) or `i64`.
    for n in ["a", "b", "c", "e", "f", "g", "h", "i", "j", "k", "l", "o", "t"] {
        assert!(pa::is_pva(&t(n), &d), "{n} is a plain view argument");
    }
    assert!(!pa::is_pva(&t("m"), &d) && !pa::is_pva(&Type::Int(crate::types::IntTy::I64), &d));
    // R1: a writable view at any depth.
    for n in ["c", "f", "h", "j", "l"] {
        assert!(pa::pva_writable(&t(n), &d), "{n} is writable");
    }
    for n in ["a", "b", "e", "g", "i", "k", "o", "t"] {
        assert!(!pa::pva_writable(&t(n), &d), "{n} is read-only");
    }
    // R3′: an owner whose elements hold a view that isn't LT-S's rule 1
    // element, through `Option`s and tuples.
    for n in ["m", "n", "s"] {
        assert!(pa::hidden_owner(&t(n), &d).is_some(), "{n} hides views");
    }
    for n in ["a", "i", "o", "t", "k"] {
        assert!(pa::hidden_owner(&t(n), &d).is_none(), "{n} hides none");
    }
    // R6: drop code, a type parameter counting as none (LD247).
    assert!(pa::drop_code(&t("q"), &d) && pa::drop_code(&t("r"), &d));
    assert!(!pa::drop_code(&t("g"), &d) && !pa::drop_code(&t("i"), &d));
    assert!(!pa::drop_code(&Type::Param(0), &d));
}

/// Every call the checker makes has its own id (LD249), and mono's clones
/// keep it: an instance's calls have their template's ids.
#[test]
fn call_ids() {
    let p = ok("fn id<T>(x: T) -> T { twice(x) }
fn twice<T>(x: T) -> T { x }
fn main() {
    let a = id(1);
    let b = id(true);
    let n = (0..3).count();
    print(a, b, n, \"\\n\");
}
");
    let mut seen: std::collections::HashMap<crate::hir::CallId, Vec<usize>> = std::collections::HashMap::new();
    for (i, f) in p.funcs.iter().enumerate() {
        crate::own::walk_block(&f.body, &mut |e| {
            if let H::Call(_, _, _, c) | H::DynCall(_, _, _, c) = &e.kind
                && c.is_some()
            {
                seen.entry(*c).or_default().push(i);
            }
        }, &mut |_| {});
    }
    let main = p.funcs.iter().position(|f| f.name == "main").unwrap();
    let mut main_calls = 0;
    for (c, fs) in &seen {
        // (One function's call, or a template's and its instances'.)
        let tmpl = |i: usize| p.funcs[i].inst.as_ref().map_or(i, |(t, _)| *t);
        let t0 = tmpl(fs[0]);
        assert!(fs.iter().all(|&i| tmpl(i) == t0), "{c:?} in two functions");
        if fs.contains(&main) {
            main_calls += 1;
        }
    }
    assert_eq!(main_calls, 3, "main's three calls, each its own id");
    // `twice`'s call in `id`: kept by `id<i64>` and `id<bool>`.
    let id_inst: Vec<usize> = (0..p.funcs.len()).filter(|&i| p.funcs[i].inst.as_ref().is_some_and(|(t, _)| p.funcs[*t].name == "id")).collect();
    assert_eq!(id_inst.len(), 2);
}

/// Admissions off (LT2a, LD217): every plain view type argument is still
/// U's refusal, the set's calls included.
#[test]
fn admissions_off() {
    if pa::ENABLED {
        return;
    }
    let e = errors("struct Words<'a> { src: str, pos: i64 }
impl Iterator for Words {
    type Item = str;
    fn next(var self) -> Option<str> { None }
}
fn main() {
    let t = format(\"a b\");
    let n = Words { src: t[..], pos: 0 }.count();
    print(n, \"\\n\");
}
");
    assert!(e.iter().any(|m| m.contains("holds a view, and a type parameter stands for a type that can be stored")), "{e:?}");
}
