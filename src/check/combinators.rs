//! `Option`'s and `Result`'s combinators (milestone J-b, plan §30.6.3):
//! built-in methods that take a function, desugared into main's nodes as
//! `for` over an iterator is (§28.7.2). The receiver, then each argument,
//! goes into a hidden local, then a `match` calls the function on the arm
//! that needs it:
//!
//! ```text
//! opt.map(f)            =>  { let o$ = opt; let f$ = f; match o$ { Some(x) => Some(f$(x)), None => None } }
//! res.unwrap_or_else(f) =>  { let r$ = res; let f$ = f; match r$ { Ok(v) => v, Err(e) => f$(e) } }
//! ```
//!
//! So the function runs only where Rust's does (lazily), a closure that
//! holds views is just a local (no call-only question), `T` may be a view,
//! and A drops the function and an unused default where Rust does. Each
//! takes its receiver by value (`self`), as Rust's. They are found after
//! every trait's method of their name (§30.6.1): check.rs tries the traits
//! first.

use super::*;
use crate::types::{Builtin, EnumId, FnKind, TraitId};

/// `Option`'s combinators (and `ok_or`, `ok_or_else`'s pair).
pub(crate) const OPTION_J: [&str; 11] = ["map", "map_or", "map_or_else", "and_then", "or_else", "unwrap_or_else", "ok_or", "ok_or_else", "filter", "is_some_and", "is_none_or"];

/// `Result`'s combinators (and `ok`, `err`).
pub(crate) const RESULT_J: [&str; 11] = ["map", "map_err", "map_or", "map_or_else", "and_then", "or_else", "unwrap_or_else", "is_ok_and", "is_err_and", "ok", "err"];

/// Their names in klc doc's built-ins table (doc_builtins.rs), in
/// `OPTION_J`'s and `RESULT_J`'s order.
pub(crate) const OPTION_J_DOC: [&str; 11] = [
    "Option.map", "Option.map_or", "Option.map_or_else", "Option.and_then", "Option.or_else", "Option.unwrap_or_else", "Option.ok_or", "Option.ok_or_else", "Option.filter", "Option.is_some_and", "Option.is_none_or",
];
pub(crate) const RESULT_J_DOC: [&str; 11] = [
    "Result.map", "Result.map_err", "Result.map_or", "Result.map_or_else", "Result.and_then", "Result.or_else", "Result.unwrap_or_else", "Result.is_ok_and", "Result.is_err_and", "Result.ok", "Result.err",
];

/// Is `m` one of `b`'s combinators?
pub(crate) fn is_combinator(b: Builtin, m: &str) -> bool {
    match b {
        Builtin::Option => OPTION_J.contains(&m),
        Builtin::Result => RESULT_J.contains(&m),
    }
}

/// The type a combinator's receiver takes from the type the call is
/// expected to have, where the method's result gives it (plan §30.6.3, the
/// review's MINOR 4c): `filter` and `or_else` give back the receiver's
/// type, `unwrap_or_else` its value's, `ok_or` and `ok_or_else` its value
/// in their `Result`. (`Result`'s receivers, `Ok(x)` or `Err(e)`, need the
/// other side's type too, which these results don't give: JD59.)
pub(crate) fn receiver_from_expected(m: &str, expected: &Type, enums: &crate::types::Enums) -> Option<(Builtin, Vec<Type>)> {
    let parts = |t: &Type| match t {
        Type::Tagged(id) => enums[*id].generic.clone(),
        _ => None,
    };
    match m {
        "filter" | "or_else" => match parts(expected)? {
            (Builtin::Option, a) => Some((Builtin::Option, a)),
            _ => None,
        },
        "unwrap_or_else" if !expected.is_flexible() && !expected.contains_error() && *expected != Type::Unit => Some((Builtin::Option, vec![expected.clone()])),
        "ok_or" | "ok_or_else" => match parts(expected)? {
            (Builtin::Result, a) => Some((Builtin::Option, vec![a[0].clone()])),
            _ => None,
        },
        _ => None,
    }
}

/// What a combinator takes: a value (checked with the type expected of
/// it, if known), or a function given these parameter types.
enum Arg {
    Value(Option<Type>),
    Func(Vec<Type>, Option<Type>),
}

impl FnChecker<'_> {
    /// `recv.m(args)`, `m` one of `b`'s combinators (`is_combinator`), on
    /// the `Option` or `Result` `recv` (its value; `rspan` where it is
    /// written; `lit`: written as `Some(..)`, `Ok(..)` or `Err(..)`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn combinator(&mut self, b: Builtin, eid: EnumId, recv: hir::Expr, lit: bool, name: &ast::Ident, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        let m = name.name.as_str();
        let doc: &'static str = match b {
            Builtin::Option => OPTION_J_DOC[OPTION_J.iter().position(|x| *x == m).unwrap()],
            Builtin::Result => RESULT_J_DOC[RESULT_J.iter().position(|x| *x == m).unwrap()],
        };
        crate::ide::use_(name.span, crate::ide::Def::Builtin(doc));
        let tname = self.show(&Type::Tagged(eid)).to_string();
        let vt = |c: &Self, vi: usize| c.g.enums[eid].variants[vi].fields[0].clone();
        // Option: `None` 0, `Some(T)` 1; Result: `Ok(T)` 0, `Err(E)` 1.
        let (t, e) = match b {
            Builtin::Option => (vt(self, 1), None),
            Builtin::Result => (vt(self, 0), Some(vt(self, 1))),
        };
        let exp = expected.filter(|x| !x.is_flexible() && !x.contains_error()).cloned();
        let exp_parts = exp.as_ref().and_then(|x| self.builtin_of(x)).map(|(xb, id)| (xb, self.g.enums[id].generic.clone().map(|(_, a)| a).unwrap_or_default()));
        use Arg::{Func, Value};
        let specs: Vec<Arg> = match (b, m) {
            (_, "map" | "and_then") => vec![Func(vec![t.clone()], None)],
            (_, "map_or") => vec![Value(exp.clone()), Func(vec![t.clone()], None)],
            (Builtin::Option, "map_or_else") => vec![Func(Vec::new(), None), Func(vec![t.clone()], None)],
            (Builtin::Result, "map_or_else") => vec![Func(vec![e.clone().unwrap()], None), Func(vec![t.clone()], None)],
            (Builtin::Option, "or_else") => vec![Func(Vec::new(), Some(Type::Tagged(eid)))],
            (Builtin::Option, "unwrap_or_else") => vec![Func(Vec::new(), Some(t.clone()))],
            (Builtin::Option, "ok_or" | "ok_or_else") => {
                let err = match &exp_parts {
                    Some((Builtin::Result, a)) => Some(a[1].clone()),
                    _ => None,
                };
                if m == "ok_or" { vec![Value(err)] } else { vec![Func(Vec::new(), err)] }
            }
            // (On an `Option<()>`, no view: a function of nothing.)
            (Builtin::Option, "filter") if t == Type::Unit => vec![Func(vec![Type::Unit], Some(Type::Bool))],
            (Builtin::Option, "filter") => vec![Func(vec![Type::Ptr(Box::new(t.clone()), View::Const)], Some(Type::Bool))],
            (Builtin::Option, "is_some_and" | "is_none_or") | (Builtin::Result, "is_ok_and") => vec![Func(vec![t.clone()], Some(Type::Bool))],
            (Builtin::Result, "is_err_and") => vec![Func(vec![e.clone().unwrap()], Some(Type::Bool))],
            (Builtin::Result, "map_err" | "or_else") => vec![Func(vec![e.clone().unwrap()], None)],
            (Builtin::Result, "unwrap_or_else") => vec![Func(vec![e.clone().unwrap()], Some(t.clone()))],
            (Builtin::Result, "ok" | "err") => Vec::new(),
            _ => unreachable!("not a combinator: {m}"),
        };
        let check_all = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
            err_expr(span)
        };
        if args.len() != specs.len() {
            let what = match (m, specs.len()) {
                (_, 0) => "no arguments".to_string(),
                ("map_or", _) => "two arguments, the default value and a function".to_string(),
                ("map_or_else", _) => "two arguments, the function for the default and a function".to_string(),
                ("ok_or", _) => "one argument, the error value".to_string(),
                _ => "one argument, a function".to_string(),
            };
            self.diags.push(Diag::error(span, format!("`{m}` takes {what}, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" })));
            return check_all(self);
        }
        let ex = |kind, ty| hir::Expr { kind, ty, span };
        // The receiver, then each argument, into hidden locals.
        let rty = recv.ty.clone();
        let o = self.declare_hidden("self$", rty.clone(), false, span);
        let mut stmts = vec![hir::Stmt::Let(o, recv)];
        let mut vals: Vec<(LocalId, Type, Span)> = Vec::new();
        // The result type a default gave (`map_or`, `map_or_else`): the
        // function's after it.
        let mut u: Option<Type> = None;
        // `map_or`'s default that takes its type from its context (a
        // literal, `None`, ...) with no type expected of the call: the
        // function first, and the default of its result type, as Rust
        // infers it (`o.map_or(0, |x| x)` on an `Option<u8>`, the J-b
        // review's core MINOR 3). Still evaluated in the written order.
        let fn_first = m == "map_or" && exp.is_none() && self.needs_context_generic(&args[0]);
        let order: Vec<usize> = if fn_first { vec![1, 0] } else { (0..args.len()).collect() };
        let mut specs: Vec<Option<Arg>> = specs.into_iter().map(Some).collect();
        let mut checked: Vec<Option<hir::Expr>> = (0..args.len()).map(|_| None).collect();
        for k in order {
            let (a, spec) = (&args[k], specs[k].take().unwrap());
            let spec = match spec {
                Value(_) if fn_first => Value(u.clone()),
                s => s,
            };
            let x = match spec {
                Value(want) => self.expr(a, want.as_ref()),
                Func(ps, ret) => {
                    // A `()` value is given to no parameter (Kl's functions
                    // have none of type `()`): `step(1).and_then(||
                    // step(2))` on a `Result<(), E>`, and Rust's `|_|` or
                    // `|()|` there too (the J-b review's core MINOR 2).
                    let full = ps.len();
                    let ps: Vec<Type> = ps.into_iter().filter(|p| *p != Type::Unit).collect();
                    let unit_params;
                    let a = match &a.kind {
                        A::Closure(c) if c.params.len() == full && ps.len() < full && c.params.iter().all(|(p, te)| te.is_none() && matches!(&p.kind, ast::PatKind::Wild) || matches!(&p.kind, ast::PatKind::Unit)) => {
                            let mut c = c.clone();
                            c.params.clear();
                            unit_params = ast::Expr { kind: A::Closure(c), span: a.span };
                            &unit_params
                        }
                        _ => a,
                    };
                    if let A::Closure(_) = &a.kind {
                        let who = format!("`{tname}.{m}`");
                        self.closure_hint = Some(super::closures::ClosureHint { params: ps.clone(), ret: ret.or_else(|| u.clone()), who });
                    }
                    let x = self.expr(a, None);
                    self.closure_hint = None;
                    if x.ty.contains_error() {
                        return check_all_rest(self, args, a, span);
                    }
                    let Some(have) = self.fn_params_of(&x.ty) else {
                        let d = Diag::error(a.span, format!("`{m}` takes a function here, and this is {}", crate::names::a_code(&self.show(&x.ty).to_string())))
                            .help(format!("give a closure: `{}`", closure_shape(&ps)));
                        self.diags.push(d);
                        return check_all_rest(self, args, a, span);
                    };
                    if have != ps {
                        let shown: Vec<String> = ps.iter().map(|p| self.show(p).to_string()).collect();
                        let got: Vec<String> = have.iter().map(|p| self.show(p).to_string()).collect();
                        self.diags.push(Diag::error(a.span, format!("`{tname}.{m}` calls its function with ({}), and this one takes ({})", shown.join(", "), got.join(", "))));
                        return check_all_rest(self, args, a, span);
                    }
                    x
                }
            };
            if x.ty.contains_error() {
                return check_all_rest(self, args, a, span);
            }
            if m == "map_or" && u.is_none() {
                // (The default's type, or the function's result checked
                // first.)
                u = if fn_first { self.fn_result_of(&x.ty) } else { Some(x.ty.clone()) };
            }
            // (`map_or_else`'s default function's result, for the other's.)
            if m == "map_or_else" && u.is_none() {
                u = self.fn_result_of(&x.ty);
            }
            checked[k] = Some(x);
        }
        for (k, x) in checked.into_iter().enumerate() {
            let x = x.unwrap();
            let ty = x.ty.clone();
            let id = self.declare_hidden(&format!("{m}${k}"), ty.clone(), true, args[k].span);
            stmts.push(hir::Stmt::Let(id, x));
            vals.push((id, ty, args[k].span));
        }
        let local = |id: LocalId, ty: &Type, at: Span| hir::Expr { kind: H::Local(id), ty: ty.clone(), span: at };
        let recv_local = local(o, &rty, span);
        // A call of argument `k` with `xs`.
        let call = |c: &mut Self, k: usize, xs: Vec<hir::Expr>| -> hir::Expr {
            let (id, ty, at) = vals[k].clone();
            // (`()` values aren't passed: the function has no parameter for
            // them, `unit_params`.)
            let xs = xs.into_iter().filter(|x| x.ty != Type::Unit).collect();
            c.call_fn_hir(local(id, &ty, at), at, xs, span)
        };
        let bind = |c: &mut Self, ty: &Type, n: &str| c.declare_hidden(n, ty.clone(), false, span);
        let pat = |vi: usize, id: Option<LocalId>| hir::Pat::Variant(vi, vec![id.map_or(hir::Pat::Wild, |id| hir::Pat::Bind(id, hir::BindMode::Value))]);
        let arm = |p: hir::Pat, body: hir::Expr| hir::Arm { pats: vec![p], guard: None, body, drops: Vec::new(), rest: hir::Plan::None };
        let none_pat = hir::Pat::Variant(0, Vec::new());
        let variant = |c: &mut Self, bb: Builtin, args: Vec<Type>, vi: usize, fields: Vec<hir::Expr>| -> hir::Expr {
            let ty = c.g.generic(bb, args, span, c.diags);
            match ty {
                Type::Tagged(id) => ex(H::Variant(id, vi, fields), ty),
                _ => err_expr(span),
            }
        };
        // (Option: `Some` 1; Result: `Ok` 0. The other: Option's `None` 0,
        // Result's `Err` 1.)
        let (good, bad) = if b == Builtin::Option { (1, 0) } else { (0, 1) };
        // (A `()` payload isn't bound: it is the empty block where used,
        // the J-b review's core MINOR 2.)
        let unit_x = || ex(H::Block(hir::Block::new(Vec::new(), None, Type::Unit)), Type::Unit);
        let x = bind(self, &t, "value$");
        let xid = (t != Type::Unit).then_some(x);
        let xv = if t == Type::Unit { unit_x() } else { local(x, &t, span) };
        let err_local = e.as_ref().map(|et| ((*et != Type::Unit).then(|| bind(self, et, "error$")), et.clone()));
        let bad_pat = |el: &Option<(Option<LocalId>, Type)>| match el {
            Some((id, _)) => pat(bad, *id),
            None => none_pat.clone(),
        };
        let ev = || {
            err_local.as_ref().map(|(id, et)| match id {
                Some(id) => local(*id, et, span),
                None => unit_x(),
            })
        };
        let (arms, ty): (Vec<hir::Arm>, Type) = match (b, m) {
            (_, "map") => {
                let r = call(self, 0, vec![xv]);
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                // (Reported once, the J-b core review's NIT 5.)
                if r.ty == Type::Never {
                    self.diags.push(Diag::error(args[0].span, format!("`map`'s function never returns, and `{}` can't hold `!`", b.name())).help("call it directly: its value never comes"));
                    return err_expr(span);
                }
                let uty = r.ty.clone();
                let args_t = match &e {
                    None => vec![uty.clone()],
                    Some(et) => vec![uty.clone(), et.clone()],
                };
                let some = variant(self, b, args_t.clone(), good, vec![r]);
                let none = variant(self, b, args_t, bad, ev().into_iter().collect());
                let ty = some.ty.clone();
                (vec![arm(pat(good, xid), some), arm(bad_pat(&err_local), none)], ty)
            }
            (_, "and_then") => {
                let r = call(self, 0, vec![xv]);
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                let ok = match (self.builtin_of(&r.ty), &e) {
                    (Some((Builtin::Option, rid)), None) => Some(rid),
                    (Some((rb, rid)), Some(et)) if rb == Builtin::Result && self.g.enums[rid].variants[1].fields[0] == *et => Some(rid),
                    _ => None,
                };
                let Some(rid) = ok else {
                    let want = match &e {
                        None => "an `Option`".to_string(),
                        Some(et) => format!("a `Result` whose error is {}", self.show(et)),
                    };
                    let mut d = Diag::error(args[0].span, format!("`{tname}.and_then`'s function must return {want}, and this one returns {}", self.show(&r.ty)));
                    // (A closure that only panics: its result is `()`
                    // unless written, the J-b core review's NIT 5.)
                    d = if r.ty == Type::Unit && matches!(&args[0].kind, A::Closure(c) if c.ret.is_none()) {
                        d.help(format!("if it never returns (`panic(...)`), write its result type: `|x| -> {} {{ ... }}`", exp.as_ref().map_or_else(|| if e.is_none() { "Option<...>".to_string() } else { "Result<...>".to_string() }, |x| self.show(x).to_string())))
                    } else {
                        d.help("`map` takes a function that returns the new value itself")
                    };
                    self.diags.push(d);
                    return err_expr(span);
                };
                let rty = Type::Tagged(rid);
                let other = ex(H::Variant(rid, bad, ev().into_iter().collect()), rty.clone());
                (vec![arm(pat(good, xid), r), arm(bad_pat(&err_local), other)], rty)
            }
            (_, "map_or") => {
                let r = call(self, 1, vec![xv]);
                let uty = vals[0].1.clone();
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                if r.ty != uty && r.ty != Type::Never {
                    self.mismatch(args[1].span, &uty, &r.ty);
                    return err_expr(span);
                }
                let dflt = local(vals[0].0, &uty, span);
                (vec![arm(pat(good, xid), r), arm(bad_pat(&err_local), dflt)], uty)
            }
            (_, "map_or_else") => {
                let r = call(self, 1, vec![xv]);
                let dcall = call(self, 0, ev().into_iter().collect());
                if r.ty.contains_error() || dcall.ty.contains_error() {
                    return err_expr(span);
                }
                let uty = if dcall.ty == Type::Never { r.ty.clone() } else { dcall.ty.clone() };
                if r.ty != uty && r.ty != Type::Never {
                    self.mismatch(args[1].span, &uty, &r.ty);
                    return err_expr(span);
                }
                (vec![arm(pat(good, xid), r), arm(bad_pat(&err_local), dcall)], uty)
            }
            (Builtin::Option, "or_else") => {
                let r = call(self, 0, Vec::new());
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                if r.ty != rty && r.ty != Type::Never {
                    self.mismatch(args[0].span, &rty, &r.ty);
                    return err_expr(span);
                }
                let same = ex(H::Variant(eid, 1, vec![xv]), rty.clone());
                (vec![arm(pat(1, xid), same), arm(none_pat.clone(), r)], rty.clone())
            }
            (Builtin::Result, "or_else") => {
                let r = call(self, 0, ev().into_iter().collect());
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                let ok = match self.builtin_of(&r.ty) {
                    Some((Builtin::Result, rid)) if self.g.enums[rid].variants[0].fields[0] == t => Some(rid),
                    _ => None,
                };
                let Some(rid) = ok else {
                    self.diags.push(Diag::error(args[0].span, format!("`{tname}.or_else`'s function must return a `Result` whose value is {}, and this one returns {}", self.show(&t), self.show(&r.ty))));
                    return err_expr(span);
                };
                let nty = Type::Tagged(rid);
                let same = ex(H::Variant(rid, 0, vec![xv]), nty.clone());
                (vec![arm(pat(0, xid), same), arm(bad_pat(&err_local), r)], nty)
            }
            (_, "unwrap_or_else") => {
                let r = call(self, 0, ev().into_iter().collect());
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                if r.ty != t && r.ty != Type::Never {
                    self.mismatch(args[0].span, &t, &r.ty);
                    return err_expr(span);
                }
                (vec![arm(pat(good, xid), xv), arm(bad_pat(&err_local), r)], t.clone())
            }
            (Builtin::Option, "ok_or" | "ok_or_else") => {
                let ev2 = if m == "ok_or" { local(vals[0].0, &vals[0].1, span) } else { call(self, 0, Vec::new()) };
                if ev2.ty.contains_error() {
                    return err_expr(span);
                }
                if ev2.ty == Type::Never {
                    self.diags.push(Diag::error(args[0].span, format!("`{m}`'s error never comes: a `Result` can't hold `!`")).help("`unwrap_or_else` gives the value or runs the function"));
                    return err_expr(span);
                }
                let targs = vec![t.clone(), ev2.ty.clone()];
                let okv = variant(self, Builtin::Result, targs.clone(), 0, vec![xv]);
                let errv = variant(self, Builtin::Result, targs, 1, vec![ev2]);
                let ty = okv.ty.clone();
                (vec![arm(pat(1, xid), okv), arm(none_pat.clone(), errv)], ty)
            }
            (Builtin::Option, "filter") => {
                let view = if t == Type::Unit { unit_x() } else { ex(H::AddrOf(Box::new(xv.clone())), Type::Ptr(Box::new(t.clone()), View::Const)) };
                let test = call(self, 0, vec![view]);
                if test.ty.contains_error() {
                    return err_expr(span);
                }
                let some = ex(H::Variant(eid, 1, vec![xv]), rty.clone());
                let none = ex(H::Variant(eid, 0, Vec::new()), rty.clone());
                let blk = |e: hir::Expr| hir::Block::new(Vec::new(), Some(Box::new(e)), rty.clone());
                let pick = ex(H::If(Box::new(test), blk(some), Some(Box::new(ex(H::Block(blk(none)), rty.clone())))), rty.clone());
                (vec![arm(pat(1, xid), pick), arm(none_pat.clone(), ex(H::Variant(eid, 0, Vec::new()), rty.clone()))], rty.clone())
            }
            (Builtin::Option, "is_some_and" | "is_none_or") | (Builtin::Result, "is_ok_and") => {
                let r = call(self, 0, vec![xv]);
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                let other = ex(H::Bool(m == "is_none_or"), Type::Bool);
                (vec![arm(pat(good, xid), r), arm(bad_pat(&err_local), other)], Type::Bool)
            }
            (Builtin::Result, "is_err_and") => {
                let r = call(self, 0, ev().into_iter().collect());
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                (vec![arm(pat(0, xid), ex(H::Bool(false), Type::Bool)), arm(bad_pat(&err_local), r)], Type::Bool)
            }
            (Builtin::Result, "map_err") => {
                let r = call(self, 0, ev().into_iter().collect());
                if r.ty.contains_error() {
                    return err_expr(span);
                }
                if r.ty == Type::Never {
                    self.diags.push(Diag::error(args[0].span, "`map_err`'s function never returns: a `Result` can't hold `!`"));
                    return err_expr(span);
                }
                let targs = vec![t.clone(), r.ty.clone()];
                let okv = variant(self, Builtin::Result, targs.clone(), 0, vec![xv]);
                let errv = variant(self, Builtin::Result, targs, 1, vec![r]);
                let ty = okv.ty.clone();
                (vec![arm(pat(0, xid), okv), arm(bad_pat(&err_local), errv)], ty)
            }
            (Builtin::Result, "ok" | "err") => {
                let (keep, kt) = if m == "ok" { (0, t.clone()) } else { (1, e.clone().unwrap()) };
                let kept = if m == "ok" { xv } else { ev().unwrap() };
                let some = variant(self, Builtin::Option, vec![kt.clone()], 1, vec![kept]);
                let none = variant(self, Builtin::Option, vec![kt], 0, Vec::new());
                let ty = some.ty.clone();
                // (The other side bound, so that A drops it.)
                let (p_keep, p_other) = if keep == 0 { (pat(0, xid), bad_pat(&err_local)) } else { (bad_pat(&err_local), pat(0, xid)) };
                (vec![arm(p_keep, some), arm(p_other, none)], ty)
            }
            _ => unreachable!("not a combinator: {m}"),
        };
        if ty.contains_error() {
            return err_expr(span);
        }
        // `let v: Option<u8> = Some(1).map(|x| x + 1);`: the receiver was
        // checked first, an `Option<i64>` (W's rule for a receiver literal);
        // Rust infers it through an integer variable Kl doesn't have.
        if let Some(want) = &exp
            && lit
            && *want != ty
            && self.builtin_of(want).map(|(wb, _)| wb) == self.builtin_of(&ty).map(|(tb, _)| tb)
            && self.builtin_of(want).is_some()
            && let Some((_, wid)) = self.builtin_of(want)
            && let Some(wt) = self.g.enums[wid].generic.clone().map(|(_, a)| a[0].clone())
            && t.is_int()
            && wt.is_int()
            && t != wt
        {
            let shown_recv = self.show(&Type::Tagged(eid)).to_string().replace(&self.show(&t).to_string(), &self.show(&wt).to_string());
            self.diags.push(
                Diag::error(span, format!("mismatched types: expected {}, found {}", self.show(want), self.show(&ty)))
                    .note(None, format!("the receiver is checked first, and its literal is {}; the function's result follows it", crate::names::a_code(&self.show(&t).to_string())))
                    .help(format!("give the receiver its type first: `let o: {shown_recv} = ...;`, then `o.{m}(...)`")),
            );
            return err_expr(span);
        }
        let m_expr = ex(H::Match(Box::new(recv_local), arms), ty.clone());
        let mut out = ex(H::Block(hir::Block::new(stmts, Some(Box::new(m_expr)), ty.clone())), ty);
        if operands_diverge(&out) {
            out.ty = Type::Never;
        }
        out
    }

    /// The type expected of the receiver `base` of `.name(..)` (plan
    /// §30.6.3's expected type into the receiver): only `Some(..)` and
    /// `None` written there, a combinator's name whose result gives the
    /// receiver's type (`receiver_from_expected`), and no trait of the
    /// program but the prelude's `Iterator` with a method of that name,
    /// which would be found first (§30.6.1): so no call a program on main
    /// makes is checked differently.
    pub(super) fn combinator_receiver_hint(&mut self, base: &ast::Expr, name: &ast::Ident, expected: Option<&Type>) -> Option<Type> {
        let expected = expected?;
        let m = name.name.as_str();
        if !matches!(m, "filter" | "or_else" | "unwrap_or_else" | "ok_or" | "ok_or_else") {
            return None;
        }
        let variant = |n: &str| self.lookup(n).is_none() && !self.g.global_ids.contains_key(n);
        let lit = match &base.kind {
            A::Call(c, a) => a.len() == 1 && matches!(&c.kind, A::Name(n) if n == "Some" && variant(n)),
            A::Name(n) => n == "None" && variant(n),
            _ => false,
        };
        if !lit {
            return None;
        }
        let it = self.g.traits.lang.iterator;
        if (0..self.g.traits.defs.len()).any(|i| Some(TraitId(i)) != it && self.g.traits.defs[i].methods.iter().any(|x| x.name == m)) {
            return None;
        }
        let (b, args) = receiver_from_expected(m, expected, &self.g.enums)?;
        let defs = self.g.defs();
        if args.iter().any(|a| a.is_flexible() || a.contains_error() || *a == Type::Unit) || args.iter().any(|a| crate::types::owns(a, &defs)) && args.iter().any(|a| crate::types::view_like(a, &defs)) {
            return None;
        }
        Some(Type::Tagged(self.g.enums.intern(b, args, &self.g.structs, &self.g.params)))
    }

    /// The parameter types of a value of type `t` that can be called: a
    /// closure, a function value, an `Fn`-bounded type parameter, or a
    /// view of a closure or of such a parameter.
    pub(super) fn fn_params_of(&self, t: &Type) -> Option<Vec<Type>> {
        let d = self.g.defs();
        if let Some((_, ps, _)) = crate::types::closure_sig(t, &d) {
            return Some(ps);
        }
        match t {
            Type::Fn(ps, _) => Some(ps.clone()),
            Type::Param(p) => crate::types::fn_args(&self.param_fn(*p)?.1, &d),
            Type::Ptr(g, View::Mut | View::Const) if self.callable(t) => self.fn_params_of(g),
            _ => None,
        }
    }

    /// The result type of a value of type `t` that can be called with no
    /// arguments, if known before the call (a closure or function value).
    fn fn_result_of(&self, t: &Type) -> Option<Type> {
        let d = self.g.defs();
        if let Some((_, _, r)) = crate::types::closure_sig(t, &d) {
            return Some(r);
        }
        match t {
            Type::Fn(_, r) => Some((**r).clone()),
            _ => None,
        }
    }

    /// The call `f(xs)` of a value `f` (a hidden local) that can be called,
    /// with `xs` of its parameter types (`fn_params_of`).
    pub(super) fn call_fn_hir(&mut self, f: hir::Expr, fspan: Span, xs: Vec<hir::Expr>, span: Span) -> hir::Expr {
        if let Type::Fn(_, r) = &f.ty {
            let ty = (**r).clone();
            return hir::Expr { kind: H::CallIndirect(Box::new(f), xs), ty, span };
        }
        self.call_callable_with(f, fspan, None, super::closures::CallArgs::Hir(xs), span)
    }
}

/// The rest of the arguments after `a` checked (an error at `a`): the
/// call's error expression.
fn check_all_rest(c: &mut FnChecker<'_>, args: &[ast::Expr], a: &ast::Expr, span: Span) -> hir::Expr {
    let mut after = false;
    for x in args {
        if after {
            c.expr(x, None);
        }
        if std::ptr::eq(x, a) {
            after = true;
        }
    }
    err_expr(span)
}

/// `|x| ...` with as many parameters as `ps`.
fn closure_shape(ps: &[Type]) -> String {
    let names: Vec<&str> = ["x", "y", "z"].iter().take(ps.len()).copied().collect();
    format!("|{}| ...", names.join(", "))
}

impl FnChecker<'_> {
    /// `x.fetch_update(f)` on an atomic integer or bool (milestone J-b,
    /// plan §30.6.4): Rust's, with Kl's atomics' one ordering (SeqCst).
    /// It reads, calls `f`, and `compare_exchange`s until it writes
    /// (`Ok(old)`) or `f` gives `None` (`Err(current)`); desugared to that
    /// loop with H's operations, so it works in handlers as they do:
    ///
    /// ```text
    /// { let f$ = f; var cur$ = load(&x);
    ///   loop { match f$(cur$) {
    ///       Some(new$) => match compare_exchange(&x, cur$, new$) { Ok(old$) => break Ok(old$), Err(now$) => cur$ = now$ },
    ///       None => break Err(cur$),
    ///   } } }
    /// ```
    ///
    /// Found after every trait's method; `b` back if it isn't one.
    pub(super) fn fetch_update(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> Result<hir::Expr, hir::Expr> {
        let atomic_like = |t: &Type| t.is_int() || *t == Type::Bool;
        if name.name != "fetch_update" || !(atomic_like(&b.ty) || matches!(&b.ty, Type::Ptr(t, _) if atomic_like(t))) {
            return Err(b);
        }
        crate::ide::use_(name.span, crate::ide::Def::Builtin("fetch_update"));
        let fail = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
            Ok(err_expr(span))
        };
        let ex = |kind, ty| hir::Expr { kind, ty, span };
        let mut stmts = Vec::new();
        // Where the value is: the `shared` place itself (read again each
        // time, so only a place that reads the same each time), or the
        // pointer, in a hidden local.
        let (at, t): (Box<dyn Fn() -> hir::Expr>, Type) = match &b.ty {
            Type::Ptr(t, view) => {
                let t = (**t).clone();
                match view {
                    View::Raw if !self.raw_needs_unsafe(bspan, "call the atomic `fetch_update` through a raw pointer") => return fail(self),
                    View::Const => {
                        self.diags.push(Diag::error(bspan, format!("`fetch_update` writes, and this is a read-only pointer ({})", self.show(&b.ty))).note(None, "only `load` reads through a `*const T`"));
                        return fail(self);
                    }
                    View::Own => {
                        self.diags.push(Diag::error(bspan, format!("an atomic operation takes a pointer, not a box ({})", self.show(&b.ty))).help("call it on a `shared` variable, or through a raw pointer to the memory (`b as *raw T`, in `unsafe`)"));
                        return fail(self);
                    }
                    _ => {}
                }
                let pty = b.ty.clone();
                let p = self.declare_hidden("ptr$", pty.clone(), false, bspan);
                stmts.push(hir::Stmt::Let(p, b));
                (Box::new(move || hir::Expr { kind: H::Local(p), ty: pty.clone(), span: bspan }), t)
            }
            _ => {
                if self.shared_root(&b).is_none() {
                    let what = match &b.kind {
                        H::Local(id) => format!("`{}` is a local variable", self.locals[*id].name),
                        H::Global(id) => format!("`{}` isn't `shared`", self.g.globals[*id].name),
                        _ => "this isn't a `shared` variable".into(),
                    };
                    self.diags.push(
                        Diag::error(bspan, format!("`fetch_update` is an atomic operation: it works on a `shared` variable, or through a pointer, and {what}"))
                            .note(None, "atomic operations are for memory that interrupt handlers (or C, or a device) use too: `shared var` variables, and memory a pointer points to")
                            .help("declare it `shared var`, or use plain operations on a variable only this code uses"),
                    );
                    return fail(self);
                }
                if self.bitfield_no_view(&b, bspan, "work atomically on") {
                    return fail(self);
                }
                if !super::option::pure_place(&b) {
                    self.diags.push(Diag::error(bspan, "`fetch_update` reads and writes its place several times, and this one is computed each time it is named").help("put the index in a `let` first: `let i = ...; X[i].fetch_update(f)`"));
                    return fail(self);
                }
                let t = b.ty.clone();
                let pty = Type::Ptr(Box::new(t.clone()), View::Mut);
                (Box::new(move || hir::Expr { kind: H::AddrOf(Box::new(b.clone())), ty: pty.clone(), span: bspan }), t)
            }
        };
        if args.len() != 1 {
            self.diags.push(Diag::error(span, format!("`fetch_update` takes one argument, a function, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" })));
            return fail(self);
        }
        let opt = self.g.generic(crate::types::Builtin::Option, vec![t.clone()], span, self.diags);
        let res = self.g.generic(crate::types::Builtin::Result, vec![t.clone(), t.clone()], span, self.diags);
        let (Type::Tagged(_), Type::Tagged(rid)) = (&opt, &res) else { return fail(self) };
        let rid = *rid;
        let a = &args[0];
        if let A::Closure(_) = &a.kind {
            self.closure_hint = Some(super::closures::ClosureHint { params: vec![t.clone()], ret: Some(opt.clone()), who: "`fetch_update`".into() });
        }
        let fx = self.expr(a, None);
        self.closure_hint = None;
        if fx.ty.contains_error() {
            return Ok(err_expr(span));
        }
        if self.fn_params_of(&fx.ty).as_deref() != Some(std::slice::from_ref(&t)) {
            self.diags.push(Diag::error(a.span, format!("`fetch_update` takes a function of the value ({}) that gives an `Option` of the new one, and this is {}", self.show(&t), crate::names::a_code(&self.show(&fx.ty).to_string()))).help("give a closure: `|x| if x < 10 { Some(x + 1) } else { None }`"));
            return Ok(err_expr(span));
        }
        // It may call its function more than once: an `FnOnce` one is
        // refused in the method's words (the J-b core review's NIT 4).
        let d = self.g.defs();
        let kind = crate::types::closure_sig(&fx.ty, &d).map(|(k, _, _)| k).or_else(|| match &fx.ty {
            Type::Param(p) => self.param_fn(*p).map(|(k, _)| k),
            _ => None,
        });
        if kind == Some(FnKind::Once) {
            self.diags.push(
                Diag::error(a.span, "`fetch_update` may call its function more than once (again after a handler changed the value), and this one is `FnOnce`: it gives away what it captures")
                    .help("give the function only copies or views of what it uses (clone inside it what it gives away)"),
            );
            return Ok(err_expr(span));
        }
        let fty = fx.ty.clone();
        let f = self.declare_hidden("f$", fty.clone(), true, a.span);
        stmts.push(hir::Stmt::Let(f, fx));
        let cur = self.declare_hidden("cur$", t.clone(), true, span);
        let local = |id: LocalId, ty: &Type| hir::Expr { kind: H::Local(id), ty: ty.clone(), span };
        stmts.push(hir::Stmt::Let(cur, ex(H::Atomic(hir::AtomicOp::Load, Box::new(at()), Vec::new(), hir::SEQ_CST), t.clone())));
        let call = self.call_fn_hir(local(f, &fty), a.span, vec![local(cur, &t)], span);
        if call.ty.contains_error() {
            return Ok(err_expr(span));
        }
        if call.ty != opt && call.ty != Type::Never {
            self.mismatch(a.span, &opt, &call.ty);
            return Ok(err_expr(span));
        }
        let new = self.declare_hidden("new$", t.clone(), false, span);
        let old = self.declare_hidden("old$", t.clone(), false, span);
        let now = self.declare_hidden("now$", t.clone(), false, span);
        let bind = |id: LocalId| hir::Pat::Bind(id, hir::BindMode::Value);
        let arm = |p: hir::Pat, body: hir::Expr| hir::Arm { pats: vec![p], guard: None, body, drops: Vec::new(), rest: hir::Plan::None };
        let brk = |v: hir::Expr| ex(H::Break(0, Some(Box::new(v)), 0), Type::Never);
        let cas = ex(H::Atomic(hir::AtomicOp::CompareExchange, Box::new(at()), vec![local(cur, &t), local(new, &t)], hir::SEQ_CST), res.clone());
        let again = hir::Block::new(vec![hir::Stmt::Assign(local(cur, &t), local(now, &t), hir::Plan::None)], None, Type::Unit);
        let inner = ex(
            H::Match(
                Box::new(cas),
                vec![arm(hir::Pat::Variant(0, vec![bind(old)]), brk(ex(H::Variant(rid, 0, vec![local(old, &t)]), res.clone()))), arm(hir::Pat::Variant(1, vec![bind(now)]), ex(H::Block(again), Type::Unit))],
            ),
            Type::Unit,
        );
        let outer = ex(H::Match(Box::new(call), vec![arm(hir::Pat::Variant(1, vec![bind(new)]), inner), arm(hir::Pat::Variant(0, Vec::new()), brk(ex(H::Variant(rid, 1, vec![local(cur, &t)]), res.clone())))]), Type::Unit);
        let lp = ex(H::Loop(hir::Block::new(Vec::new(), Some(Box::new(outer)), Type::Unit)), res.clone());
        Ok(ex(H::Block(hir::Block::new(stmts, Some(Box::new(lp)), res.clone())), res))
    }
}
