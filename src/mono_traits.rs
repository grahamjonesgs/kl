//! Trait calls in monomorphization (milestone W, plan §25.11): each call
//! of a trait's method on a concrete `Self` resolves to one function (the
//! `impl`'s method, the provided body's instance) or to the built-in
//! operation; the functions the lowering's helpers call for the program's
//! implementations (equality, ordering, printing, clone, drop) are made
//! and recorded (`Program::impl_fns`).

use super::*;
use crate::types::{TraitId, Type};

/// What a call of a trait's method on a concrete `Self` is.
pub enum Resolved {
    /// A function, with its type arguments (the `impl`'s, from `Self`'s
    /// head, then the method's own), or the trait's own declaration (a
    /// provided body) with the call's.
    Func(FuncId, Vec<Type>),
    /// klc's operation (the prelude's built-in implementation).
    Builtin,
}

/// The method `mi` of trait `t` for `Self` = `targs[0]` (the one function
/// the checker and mono.rs share, plan §25.11 `resolve_method`).
pub fn resolve_method(prog: &Program, t: TraitId, mi: usize, targs: &[Type]) -> Resolved {
    let d = prog.defs();
    let st = &targs[0];
    let decl = prog.traits.defs[t.0].methods[mi].func;
    // A generic trait (milestone I, plan §28.8): the `impl` whose trait
    // arguments are the call's, or klc's built-in implementation.
    let np = prog.traits.defs[t.0].params.len();
    if np > 0 || prog.traits.lang.is_lang(t) {
        let inst = crate::types::TraitInst { trait_: t, args: targs[1..1 + np].to_vec(), bindings: Vec::new() };
        let own = &targs[1 + np..];
        if let Some((i, _)) = crate::gtraits::impl_for_inst(st, &inst, &d) {
            let im = &prog.traits.impls[i];
            if let Some(f) = im.methods.get(mi).copied().flatten() {
                let mut args = crate::names::head_args(st, &d);
                args.truncate(im.params.len());
                args.extend(own.iter().cloned());
                return Resolved::Func(f, args);
            }
            return Resolved::Func(decl, targs.to_vec());
        }
        if prog.traits.defs[t.0].methods[mi].provided {
            // A range's `nth` is klc's, O(1) as Rust's (`skip` calls it:
            // the core review's NIT 4).
            if prog.traits.lang.iterator == Some(t) && prog.traits.defs[t.0].methods[mi].name == "nth" && crate::types::range_of(st, &d).is_some() {
                return Resolved::Builtin;
            }
            return Resolved::Func(decl, targs.to_vec());
        }
        return Resolved::Builtin;
    }
    let own = &targs[1..];
    // `Clone.clone` of a `Copy` instance is a copy, never the `impl`, as
    // `clone(x)` is (plan §25.19's m11; milestone W's review, core m-3):
    // `x.clone()` and `Clone.clone(&x)` agree with it.
    if t == TraitId::Clone && !crate::types::has_param(st, &d) && !crate::types::owns(st, &d) {
        return Resolved::Builtin;
    }
    if let Some(h) = crate::types::head_of(st, &d)
        && let Some(&i) = prog.traits.table.get(&(t, h))
    {
        let im = &prog.traits.impls[i];
        if let Some(f) = im.methods.get(mi).copied().flatten() {
            let mut args = crate::names::head_args(st, &d);
            args.truncate(im.params.len());
            args.extend(own.iter().cloned());
            return Resolved::Func(f, args);
        }
        // A derived order's `partial_cmp`/`cmp`: klc's comparison.
        if im.derived && !prog.traits.defs[t.0].methods[mi].provided {
            return Resolved::Builtin;
        }
        return Resolved::Func(decl, targs.to_vec());
    }
    let m = &prog.traits.defs[t.0].methods[mi];
    // The prelude's built-in implementations: the operations; `max`,
    // `min` and `clamp` their provided bodies.
    if t.prelude() && (!m.provided || matches!(m.name.as_str(), "ne" | "lt" | "le" | "gt" | "ge")) {
        return Resolved::Builtin;
    }
    Resolved::Func(decl, targs.to_vec())
}

/// The built-in operation a call of the prelude's method `name` of trait
/// `t` on `Self` = `st` is, with the call's arguments (the receiver, a
/// `*const Self`, first): `*a == *b`, `*a < *b`, the comparison, `clone`,
/// printing to the formatter.
pub fn builtin_op(prog: &Program, t: TraitId, name: &str, st: &Type, mut args: Vec<Expr>, ty: Type, span: Span) -> Expr {
    use crate::ast::BinOp;
    let ex = |kind, ty| Expr { kind, ty, span };
    let deref = |x: Expr| Expr { kind: H::Deref(Box::new(x)), ty: st.clone(), span };
    let d = prog.defs();
    let scalar = st.is_int() || matches!(st, Type::Bool | Type::Ptr(..) | Type::Fn(..) | Type::F64) || (matches!(st, Type::Enum(_)) && crate::types::user_impl_of(st, TraitId::PartialEq, &d).is_none());
    let ordered_scalar = st.is_int() || matches!(st, Type::Bool | Type::F64) || (matches!(st, Type::Enum(_)) && crate::types::user_impl_of(st, TraitId::PartialOrd, &d).is_some_and(|i| prog.traits.impls[i].derived));
    match (t, name) {
        (TraitId::PartialEq, "eq" | "ne") => {
            let b = deref(args.pop().unwrap());
            let a = deref(args.pop().unwrap());
            let ne = name == "ne";
            if scalar {
                ex(H::Binary(if ne { BinOp::Ne } else { BinOp::Eq }, Box::new(a), Box::new(b)), Type::Bool)
            } else {
                ex(H::Equal(ne, Box::new(a), Box::new(b)), Type::Bool)
            }
        }
        (_, "lt" | "le" | "gt" | "ge") => {
            let op = match name {
                "lt" => BinOp::Lt,
                "le" => BinOp::Le,
                "gt" => BinOp::Gt,
                _ => BinOp::Ge,
            };
            let b = deref(args.pop().unwrap());
            let a = deref(args.pop().unwrap());
            if ordered_scalar { ex(H::Binary(op, Box::new(a), Box::new(b)), Type::Bool) } else { ex(H::Order(op, Box::new(a), Box::new(b)), Type::Bool) }
        }
        (_, "partial_cmp" | "cmp") => {
            let b = deref(args.pop().unwrap());
            let a = deref(args.pop().unwrap());
            ex(H::Cmp(name == "cmp", Box::new(a), Box::new(b)), ty)
        }
        (TraitId::Clone, "clone") => {
            let a = deref(args.pop().unwrap());
            ex(H::Clone(Box::new(a)), st.clone())
        }
        (TraitId::Debug | TraitId::Display, "fmt") => {
            let f = args.pop().unwrap();
            let a = deref(args.pop().unwrap());
            ex(H::Print(vec![f, a], crate::hir::PrintTo::Formatter(t == TraitId::Debug)), Type::Unit)
        }
        _ => unreachable!("no built-in `{name}` of trait {t:?}"),
    }
}

impl Mono {
    /// A call (or function value) of a trait's method in a body being
    /// made concrete: the function its `Self` resolves to (with its type
    /// arguments, made an instance by the caller), or the built-in
    /// operation in its place (plan §25.11). No `Self` holds a parameter
    /// here: templates are never walked, only their instances.
    pub(super) fn resolve_trait_call(&mut self, prog: &mut Program, e: &mut Expr, at: By, diags: &mut Diags) {
        let (g, targs) = match &e.kind {
            H::Call(g, targs, _, _) | H::FuncRef(g, targs) if !targs.is_empty() => (*g, targs.clone()),
            _ => return,
        };
        let Some((t, mi)) = crate::types::trait_method_of(g, &prog.defs()) else { return };
        if crate::types::has_param(&targs[0], &prog.defs()) {
            return;
        }
        // A call of an `Fn` trait (milestone J, plan §30.4.4, §30.7): the
        // closure's body, a function value's indirect call, or through a
        // view; the arguments spread.
        if let Some(k) = prog.traits.lang.fn_kind(t) {
            let (ty, span) = (e.ty.clone(), e.span);
            if let H::Call(_, _, args, _) = &mut e.kind {
                let mut args = std::mem::take(args);
                let tuple = args.pop().unwrap();
                let recv = args.pop().unwrap();
                let spread = match tuple.kind {
                    H::StructLit(fs) => fs.into_iter().map(|(_, x)| x).collect(),
                    _ => Vec::new(),
                };
                *e = self.fn_call(prog, k, &targs[0], recv, spread, ty, span, at, diags);
            }
            return;
        }
        // A method with a slot, called on a trait object (milestone Y,
        // plan §36.8.4: a `box dyn Iterator`'s `next`, and its provided
        // methods' calls of it): through the vtable.
        if let Type::DynPtr(dt, _) = &targs[0]
            && let Some(x) = self.dyn_forward(prog, e, dt, t, mi, &targs, at, diags)
        {
            *e = x;
            return;
        }
        // The rules (milestone I, plan §28.4): `x.into()` is `T.from(x)`,
        // `x.try_into()` is `T.try_from(x)`; resolved as those.
        let l = prog.traits.lang.clone();
        if (l.into == Some(t) || l.try_into == Some(t)) && targs.len() >= 2 {
            let target = if l.into == Some(t) { l.from } else { l.try_from };
            if let Some(tf) = target {
                let f = prog.traits.defs[tf.0].methods[0].func;
                if let H::Call(g2, ts, _, _) | H::FuncRef(g2, ts) = &mut e.kind {
                    *g2 = f;
                    *ts = vec![targs[1].clone(), targs[0].clone()];
                }
                return self.resolve_trait_call(prog, e, at, diags);
            }
        }
        // Never an instance of an `impl` whose bounds `Self`'s arguments
        // don't meet (the review's B-1): the checker refused the call.
        {
            let d = prog.defs();
            if let Some(h) = crate::types::head_of(&targs[0], &d)
                && let Some(&i) = prog.traits.table.get(&(t, h))
                && !prog.traits.impls[i].derived
                && crate::check::ops::impl_holds(i, &targs[0], &d, prog.os).is_err()
            {
                let shown = crate::types::type_name(&targs[0], d, Form::Shown);
                let m = &prog.traits.defs[t.0].methods[mi].name;
                diags.push(Diag::error(e.span, format!("klc bug: `{}.{m}` would run on {}, whose type arguments don't meet its `impl`'s bounds", prog.traits.name(t), crate::names::a_code(&shown))));
                if let H::Call(_, ts, _, _) | H::FuncRef(_, ts) = &mut e.kind {
                    ts.clear();
                }
                return;
            }
        }
        match resolve_method(prog, t, mi, &targs) {
            Resolved::Func(f, args) => match &mut e.kind {
                H::Call(g, ts, _, _) | H::FuncRef(g, ts) => {
                    *g = f;
                    *ts = args;
                }
                _ => unreachable!(),
            },
            Resolved::Builtin => {
                let name = prog.traits.defs[t.0].methods[mi].name.clone();
                match std::mem::replace(&mut e.kind, H::Bool(false)) {
                    // One of I's traits (milestone I): klc's operation.
                    H::Call(_, _, args, _) if prog.traits.lang.is_lang(t) => {
                        // Milestone E's rules (the built review's MAJOR 1):
                        // every instance of `collect_option`/
                        // `collect_result` gives its `V`'s `from_iter` a view
                        // instance, so a `from_iter` that keeps its
                        // iterator is refused here, whatever route the
                        // checker took.
                        if prog.traits.lang.from_iterator == Some(t)
                            && let Some((v, a)) = crate::gtraits::from_iter_rule(&targs[0], targs.get(1), &prog.defs())
                            && let Some(why) = crate::check::rule_instance_why(prog, &v, &a)
                        {
                            let shown = crate::types::type_name(&targs[0], prog.defs(), Form::Shown);
                            let how = if shown.starts_with("Option") { "an `Option`" } else { "a `Result`" };
                            let d = self.chain_from(prog, at, Diag::error(e.span, format!("`{shown}` can't be collected here: a `from_iter` it uses keeps its iterator, and collecting into {how} gives it an adapter holding a view")).note(None, why));
                            diags.push(at_program_call(prog, d));
                        }
                        let locals = match at {
                            By::Func(f) => Some(f),
                            By::Global(_) => None,
                        };
                        *e = lang_op(prog, t, &targs, args, e.ty.clone(), e.span, locals);
                    }
                    H::Call(_, _, args, _) => *e = builtin_op(prog, t, &name, &targs[0], args, e.ty.clone(), e.span),
                    H::FuncRef(..) => {
                        let f = self.builtin_fn(prog, g, t, &name, targs.clone());
                        e.kind = H::FuncRef(f, Vec::new());
                    }
                    _ => unreachable!(),
                }
            }
        }
    }

    /// The call of `Self` = `st`'s `Fn` trait of kind `k` (its method's
    /// receiver `recv`: `*const Self`, `*Self` or `Self`) with the
    /// arguments `args` (milestone J): a closure's body with the receiver
    /// its body takes (a view closure's copied, an `FnOnce` call of a
    /// closure that takes a view of itself lent from a local and dropped
    /// after), a function value's indirect call, or through a view `*G`
    /// the view itself as `G`'s receiver (JD39).
    #[allow(clippy::too_many_arguments)]
    fn fn_call(&mut self, prog: &mut Program, k: crate::types::FnKind, st: &Type, recv: Expr, args: Vec<Expr>, ty: Type, span: Span, at: By, diags: &mut Diags) -> Expr {
        use crate::types::{FnKind, View};
        let ex = |kind, ty| Expr { kind, ty, span };
        // The receiver's value (`Self`) from a `*Self` one.
        let value_of = |r: Expr| -> Expr {
            match r.kind {
                H::AddrOf(x) => *x,
                _ => {
                    let t = match &r.ty {
                        Type::Ptr(t, _) => (**t).clone(),
                        t => t.clone(),
                    };
                    Expr { kind: H::Deref(Box::new(r)), ty: t, span }
                }
            }
        };
        let d = prog.defs();
        if let Some((kind, _, _)) = crate::types::closure_sig(st, &d) {
            let Type::Struct(sid) = st else { unreachable!() };
            let (c, cargs) = crate::types::closure_of(*sid, &d).unwrap();
            let (body, captures) = (c.body, !c.captures.is_empty());
            // The receiver the body takes, fixed when the closure was made
            // (fix CC, plan §33): a view of it (`*const Self`, `*Self`) or
            // `Self`. Never the instance's view-ness: a closure made where
            // it holds no view (its template) and holding a view closure
            // at this instance still takes a view of itself, and is called
            // so, never on a copy, which would lose its own state.
            let takes = prog.funcs[body].params.first().map(|&p| match &prog.funcs[body].locals[p].ty {
                Type::Ptr(_, v) => Some(*v),
                _ => None,
            });
            let Some(inst) = (if cargs.is_empty() { Some(body) } else { self.instance(prog, body, cargs, at, span, diags) }) else { return ex(H::Bool(false), ty) };
            if !captures {
                // No receiver: a place needn't be evaluated; anything else
                // runs first.
                let call = ex(H::Call(inst, Vec::new(), args, crate::hir::CallId::NONE), ty.clone());
                let pure = |x: &Expr| matches!(x.kind, H::Local(_) | H::Global(_)) || matches!(&x.kind, H::AddrOf(p) if matches!(p.kind, H::Local(_) | H::Global(_) | H::Field(..)));
                if pure(&recv) {
                    return call;
                }
                return ex(H::Block(Block::new(vec![crate::hir::Stmt::Expr(recv)], Some(Box::new(call)), ty.clone())), ty);
            }
            let want = takes.flatten();
            debug_assert!(want.is_none() || want == Some(if kind == FnKind::Fn { View::Const } else { View::Mut }), "a closure body's receiver against its kind");
            let r = match (want, k) {
                // A body taking `Self` (a view closure where made, or an
                // `FnOnce` closure): the value, moved in for `FnOnce`, else
                // copied from the view of it.
                (None, FnKind::Once) => recv,
                (None, _) => value_of(recv),
                (Some(v), FnKind::Fn | FnKind::Mut) => Expr { ty: Type::Ptr(Box::new(st.clone()), v), ..recv },
                // `call_once` of a closure whose body takes a view of it:
                // `{ let c = recv; let r = body(&c, args); drop(c); r }`.
                (Some(v), FnKind::Once) => {
                    let By::Func(f) = at else { unreachable!("an `Fn` call in a constant") };
                    let local = |name: &str, t: Type, prog: &mut Program| {
                        let id = prog.funcs[f].locals.len();
                        prog.funcs[f].locals.push(crate::hir::Local { name: name.into(), ty: t, span, param: false });
                        id
                    };
                    let cl = local("call.closure", st.clone(), prog);
                    let res = local("call.result", ty.clone(), prog);
                    let addr = ex(H::AddrOf(Box::new(ex(H::Local(cl), st.clone()))), Type::Ptr(Box::new(st.clone()), v));
                    let mut all = vec![addr];
                    all.extend(args);
                    let call = ex(H::Call(inst, Vec::new(), all, crate::hir::CallId::NONE), ty.clone());
                    let owns = crate::types::owns(st, &prog.defs());
                    let mut stmts = vec![crate::hir::Stmt::Let(cl, recv), crate::hir::Stmt::Let(res, call)];
                    if owns {
                        stmts.push(crate::hir::Stmt::Expr(ex(H::Drop(Box::new(ex(H::Local(cl), st.clone()))), Type::Unit)));
                        // The `drop`s it runs, recorded (fix CC): the walk
                        // that records a `drop(x)`'s doesn't see this one,
                        // made after its node was visited.
                        self.drop_impls(prog, st, span, at, diags);
                    }
                    return ex(H::Block(Block::new(stmts, Some(Box::new(ex(H::Local(res), ty.clone()))), ty.clone())), ty);
                }
            };
            let mut all = vec![r];
            all.extend(args);
            return ex(H::Call(inst, Vec::new(), all, crate::hir::CallId::NONE), ty);
        }
        match st {
            Type::Fn(..) => {
                let f = if k == FnKind::Once { recv } else { value_of(recv) };
                ex(H::CallIndirect(Box::new(f), args), ty)
            }
            // A trait object (milestone Y, plan §36.8.3): through its vtable,
            // the arguments spread.
            Type::DynPtr(dt, v) => {
                let d = prog.defs();
                let l = prog.traits.lang.clone();
                // A `box dyn` called by value: `call_once`, the box moved in;
                // else the view's slot: `call` through a read-only one,
                // `call_mut` through a writable one or a box.
                let (name, obj) = match (v, k) {
                    (View::Own, FnKind::Once) => ("call_once", recv),
                    (View::Own, FnKind::Fn) => ("call", Expr { kind: H::Retype(Box::new(value_of(recv))), ty: Type::DynPtr(dt.clone(), View::Const), span }),
                    (View::Own, FnKind::Mut) => ("call_mut", Expr { kind: H::Retype(Box::new(value_of(recv))), ty: Type::DynPtr(dt.clone(), View::Mut), span }),
                    (View::Const, _) => ("call", if k == FnKind::Once { recv } else { value_of(recv) }),
                    (_, _) => ("call_mut", if k == FnKind::Once { recv } else { value_of(recv) }),
                };
                let slots = crate::dynobj::slots(dt, &d);
                let Some(slot) = slots.iter().position(|x| l.fn_kind(x.inst.trait_).is_some() && prog.traits.defs[x.inst.trait_.0].methods[x.mi].name == name) else {
                    diags.push(Diag::error(span, format!("klc bug: no `{name}` slot in `{}`", crate::types::type_name(st, d, Form::Shown))));
                    return ex(H::Bool(false), ty);
                };
                let decl = slots[slot].decl;
                let mut all = vec![obj];
                all.extend(args);
                let call = ex(H::DynCall(decl, slot, all, crate::hir::CallId::NONE), ty);
                self.dyn_nodes(prog, &call, at, diags);
                call
            }
            // Through a view: the view is `G`'s receiver.
            Type::Ptr(g, v) => {
                let view = if k == FnKind::Once { recv } else { value_of(recv) };
                let gk = if *v == View::Const { FnKind::Fn } else { FnKind::Mut };
                let view = Expr { ty: Type::Ptr(g.clone(), if gk == FnKind::Fn { View::Const } else { View::Mut }), ..view };
                let g = (**g).clone();
                self.fn_call(prog, gk, &g, view, args, ty, span, at, diags)
            }
            _ => {
                diags.push(Diag::error(span, format!("klc bug: a call of `{}` as a closure", crate::types::type_name(st, d, Form::Shown))));
                ex(H::Bool(false), ty)
            }
        }
    }

    /// The call `e` of method `mi` of trait `t` on the trait object type
    /// `targs[0]` (dyn type `dt`), when the method has a slot: a `DynCall`,
    /// the receiver (`*const Self`, `*Self`: a view of the trait object
    /// read from it; `Self`: the box) made the trait object itself.
    #[allow(clippy::too_many_arguments)]
    fn dyn_forward(&mut self, prog: &mut Program, e: &mut Expr, dt: &crate::types::DynTrait, t: TraitId, mi: usize, targs: &[Type], at: By, diags: &mut Diags) -> Option<Expr> {
        use crate::types::{Dispatch, View};
        let d = prog.defs();
        let np = prog.traits.defs[t.0].params.len();
        let inst = crate::types::TraitInst { trait_: t, args: targs.get(1..1 + np)?.to_vec(), bindings: Vec::new() };
        let slots = crate::dynobj::slots(dt, &d);
        let slot = slots.iter().position(|s| s.inst.same_trait(&inst) && s.mi == mi)?;
        let H::Call(_, _, args, _) = &mut e.kind else { return None };
        let mut args = std::mem::take(args);
        let (span, ty) = (e.span, e.ty.clone());
        let recv = args.remove(0);
        let obj = match (slots[slot].kind, &targs[0]) {
            (Dispatch::Value, _) => recv,
            (k, Type::DynPtr(_, v)) => {
                let want = if k == Dispatch::Mut { View::Mut } else { View::Const };
                let val = match recv.kind {
                    H::AddrOf(x) => *x,
                    _ => Expr { kind: H::Deref(Box::new(recv)), ty: targs[0].clone(), span },
                };
                if *v == View::Own { Expr { kind: H::Retype(Box::new(val)), ty: Type::DynPtr(Box::new(dt.clone()), want), span } } else { Expr { ty: Type::DynPtr(Box::new(dt.clone()), want), ..val } }
            }
            _ => return None,
        };
        let mut all = vec![obj];
        all.extend(args);
        let call = Expr { kind: H::DynCall(slots[slot].decl, slot, all, crate::hir::CallId::NONE), ty, span };
        self.dyn_nodes(prog, &call, at, diags);
        Some(call)
    }

    /// A function for a built-in implementation's method used as a value
    /// (`PartialEq.eq` at `i64`), made once (plan §25.11).
    pub(super) fn builtin_fn(&mut self, prog: &mut Program, decl: FuncId, t: TraitId, name: &str, targs: Vec<Type>) -> FuncId {
        if let Some(&f) = self.builtins.get(&(decl, targs.clone())) {
            return f;
        }
        let lang = prog.traits.lang.is_lang(t);
        let d = prog.defs();
        let tmpl = &prog.funcs[decl];
        let map: Vec<(crate::types::ParamId, Type)> = tmpl.tparams.iter().copied().zip(targs.iter().cloned()).collect();
        let locals: Vec<crate::hir::Local> = tmpl.params.iter().map(|&p| crate::hir::Local { ty: crate::types::subst(&tmpl.locals[p].ty, &map, d), ..tmpl.locals[p].clone() }).collect();
        let ret = crate::types::subst(&tmpl.ret, &map, d);
        let span = tmpl.span;
        let args: Vec<Expr> = locals.iter().enumerate().map(|(i, l)| Expr { kind: H::Local(i), ty: l.ty.clone(), span }).collect();
        // One of I's traits (milestone I-b, the core review's MAJOR 3: a
        // range's `next`, `ops.Add.add`, a conversion as a value): the body
        // is `lang_op` on the parameters, made once the function exists
        // (it may add locals), and walked for its calls (`sum` calls an
        // instance of lib/iter.kl's loop).
        let body = if lang { Expr { kind: H::Bool(false), ty: Type::Bool, span } } else { builtin_op(prog, t, name, &targs[0], args.clone(), ret.clone(), span) };
        let sym = trait_fn_names(prog, decl, &targs);
        let f = crate::hir::Func {
            name: tmpl.name.clone(),
            params: (0..locals.len()).collect(),
            ret: ret.clone(),
            locals,
            body: Block::new(Vec::new(), Some(Box::new(body)), ret.clone()),
            span,
            end: tmpl.end,
            abi: crate::ast::FnAbi::Kl,
            variadic: false,
            tparams: Vec::new(),
            impl_tparams: 0,
            inst: Some((decl, targs.clone())),
            sym,
            trait_decl: None,
            param_drops: Vec::new(), regions: None,
        };
        let id = prog.funcs.len();
        prog.funcs.push(f);
        if lang {
            let body = lang_op(prog, t, &targs, args, ret.clone(), span, Some(id));
            prog.funcs[id].body = Block::new(Vec::new(), Some(Box::new(body)), ret);
        }
        // Walked like any instance (the built review's core MAJOR 1): a
        // printing body's trait objects need their `Display`/`Debug` slots
        // and its generic instances their `impl`s.
        self.todo.push_back(id);
        self.builtins.insert((decl, targs), id);
        id
    }
}

/// The names of a trait `impl`'s method (`g` its template) or of a provided
/// body's instance (`g` the trait's declaration) for `targs` (milestone W,
/// plan §25.11, WD17): its symbol, `"kl::Shape<Square>.area"` (the trait's
/// module in front: one implementation per (trait, type) makes it
/// unique), and its debug name, `Shape<Square>.area`.
pub fn trait_fn_names(prog: &Program, g: FuncId, targs: &[Type]) -> Option<(String, String)> {
    trait_fn_names_in(prog, g, targs, Form::Symbol)
}

/// `trait_fn_names` with the types written in `form`: in `Form::Linkage`
/// the symbol keeps klc's internal modules (`"kl.$prelude::Iterator<..>"`,
/// `$iter.Take<..>`), for one that would collide (mono.rs
/// `unique_symbols`).
pub fn trait_fn_names_in(prog: &Program, g: FuncId, targs: &[Type], form: Form) -> Option<(String, String)> {
    let d = prog.defs();
    let f = &prog.funcs[g];
    let (t, mi, st, own, targs_of_trait) = match f.trait_decl {
        Some(decl) => {
            let (t, mi) = crate::types::trait_method_of(decl, &d)?;
            let im = prog.traits.impls.iter().find(|im| im.methods.get(mi).copied().flatten() == Some(g))?;
            let map: Vec<(crate::types::ParamId, Type)> = im.params.iter().copied().zip(targs.iter().cloned()).collect();
            let st = crate::types::subst(&im.ty, &map, d);
            let ta: Vec<Type> = im.trait_args.iter().map(|a| crate::types::subst(a, &map, d)).collect();
            (t, mi, st, targs.get(im.params.len()..).unwrap_or(&[]).to_vec(), ta)
        }
        None => {
            let (t, mi) = crate::types::trait_method_of(g, &d)?;
            let np = prog.traits.defs[t.0].params.len();
            (t, mi, targs.first()?.clone(), targs.get(1 + np..).unwrap_or(&[]).to_vec(), targs.get(1..1 + np).unwrap_or(&[]).to_vec())
        }
    };
    let key = &prog.traits.defs[t.0].name;
    let (module, local) = match key.split_once('.') {
        Some((m, n)) if !crate::modules::internal(m) || form == Form::Linkage => (Some(m), n),
        Some((_, n)) => (None, n),
        None => (None, key.as_str()),
    };
    let m = &prog.traits.defs[t.0].methods[mi].name;
    // A generic trait's (milestone I, ID25): `Self` then its arguments,
    // `From<fixed.Fixed,i16>.from`.
    let mut ty = crate::types::type_name(&st, d, form);
    for a in &targs_of_trait {
        ty.push(',');
        ty.push_str(&crate::types::type_name(a, d, form));
    }
    let own = if own.is_empty() { String::new() } else { format!("<{}>", own.iter().map(|x| crate::types::type_name(x, d, form)).collect::<Vec<_>>().join(",")) };
    let shown = format!("{}<{ty}>.{m}{own}", crate::modules::shown_key(key));
    let sym = match module {
        Some(md) => format!("\"kl.{md}::{local}<{ty}>.{m}{own}\""),
        None => format!("\"kl::{local}<{ty}>.{m}{own}\""),
    };
    Some((sym, shown))
}

impl Mono {
    /// The program's implementations a node's lowering helper calls
    /// (milestone W, plan §25.11): for each part of the operand's type it
    /// visits that has one, the function (made, if an instance), recorded
    /// in `Program::impl_fns` for lower.rs.
    pub(super) fn helper_impls(&mut self, prog: &mut Program, e: &Expr, at: By, diags: &mut Diags) {
        if prog.traits.impls.is_empty() {
            return;
        }
        let (t, methods, ty): (TraitId, &[&str], Type) = match &e.kind {
            H::Equal(_, a, _) => (TraitId::PartialEq, &["eq", "ne"], a.ty.clone()),
            H::Order(_, a, _) | H::Cmp(false, a, _) => (TraitId::PartialOrd, &["partial_cmp", "lt", "le", "gt", "ge"], a.ty.clone()),
            // A total comparison: the parts' `cmp`s (milestone W's review,
            // core M-3).
            H::Cmp(true, a, _) => (TraitId::Ord, &["cmp"], a.ty.clone()),
            H::Clone(x) => (TraitId::Clone, &["clone"], x.ty.clone()),
            H::Drop(x) => (TraitId::Drop, &["drop"], x.ty.clone()),
            H::Print(xs, to) => {
                let skip = usize::from(matches!(to, crate::hir::PrintTo::Formatter(_)));
                for x in &xs[skip..] {
                    self.need(prog, TraitId::Debug, &["fmt"], &x.ty, e.span, at, diags);
                    self.need(prog, TraitId::Display, &["fmt"], &x.ty, e.span, at, diags);
                }
                return;
            }
            H::Append(p, xs) if matches!(&p.ty, Type::Ptr(t, _) if **t == Type::String) => {
                for x in xs {
                    self.need(prog, TraitId::Debug, &["fmt"], &x.ty, e.span, at, diags);
                    self.need(prog, TraitId::Display, &["fmt"], &x.ty, e.span, at, diags);
                }
                return;
            }
            _ => return,
        };
        self.need(prog, t, methods, &ty, e.span, at, diags);
    }

    /// The `drop`s an automatic drop of a `ty` runs (milestone A, plan §27.8,
    /// the review's m1), made and recorded as for `drop(x)`.
    pub(super) fn drop_impls(&mut self, prog: &mut Program, ty: &Type, span: Span, at: By, diags: &mut Diags) {
        if prog.traits.impls.is_empty() {
            return;
        }
        self.need(prog, TraitId::Drop, &["drop"], ty, span, at, diags);
    }

    /// The functions of trait `t`'s `methods` for each part of `ty` with
    /// the program's implementation of `t` (a derive: its fields'), made
    /// and recorded.
    #[allow(clippy::too_many_arguments)]
    fn need(&mut self, prog: &mut Program, t: TraitId, methods: &[&str], ty: &Type, span: Span, at: By, diags: &mut Diags) {
        let mut todo = vec![ty.clone()];
        let mut seen: Vec<Type> = Vec::new();
        while let Some(x) = todo.pop() {
            if seen.contains(&x) {
                continue;
            }
            seen.push(x.clone());
            let d = prog.defs();
            let user = crate::types::user_impl_of(&x, t, &d);
            match &x {
                Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if user.is_some_and(|i| !prog.traits.impls[i].derived) => {
                    // Never an instance of an `impl` whose bounds `x`'s
                    // arguments don't meet (the review's B-1): the checker
                    // refuses such an operation, or such an `impl`.
                    let i = user.unwrap();
                    if let Err(w) = crate::check::ops::impl_holds(i, &x, &d, prog.os) {
                        let shown = crate::types::type_name(&x, d, Form::Shown);
                        let im = &prog.traits.impls[i];
                        let what = match w {
                            crate::check::ops::Why::ImplBound(_, q, b) => format!(": `{}` isn't `{}`", prog.params[q].name, prog.traits.name(b)),
                            _ => String::new(),
                        };
                        diags.push(self.chain_from(prog, at, Diag::error(span, format!("klc bug: the operation would run `impl {} for {}` on {}, whose type arguments don't meet the `impl`'s bounds{what}", prog.traits.name(im.trait_), crate::types::type_name(&im.ty, d, Form::Shown), crate::names::a_code(&shown)))));
                        continue;
                    }
                    for m in methods {
                        let Some(mi) = prog.traits.defs[t.0].methods.iter().position(|y| y.name == *m) else { continue };
                        if prog.impl_fns.contains_key(&(t, mi, x.clone())) {
                            continue;
                        }
                        let f = match resolve_method(prog, t, mi, std::slice::from_ref(&x)) {
                            Resolved::Func(f, args) if args.is_empty() => Some(f),
                            Resolved::Func(f, args) => self.instance(prog, f, args, at, span, diags),
                            Resolved::Builtin => None,
                        };
                        if let Some(f) = f {
                            prog.impl_fns.insert((t, mi, x.clone()), f);
                        }
                    }
                    // A `Clone` of a `Copy` instance is a copy: nothing more.
                    // The program's code does the parts of `==`, `<`, `clone`
                    // and printing; but the drop helper drops each part
                    // after the `impl`'s `drop` (the review's M-2): their
                    // `Drop`s are needed too.
                    if t == TraitId::Drop {
                        let d = prog.defs();
                        match &x {
                            Type::Struct(id) => todo.extend(d.structs[*id].fields.iter().map(|(_, f)| f.clone())),
                            Type::Tagged(id) => todo.extend(d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().cloned())),
                            _ => {}
                        }
                    }
                }
                Type::Struct(id) => todo.extend(d.structs[*id].fields.iter().map(|(_, f)| f.clone())),
                Type::Tagged(id) => todo.extend(d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().cloned())),
                Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, _) | Type::Ptr(e, _) => todo.push((**e).clone()),
                // A trait object printed (milestone Y, plan §36.6.3): its
                // `Display` or `Debug` slot, when its trait has them.
                Type::DynPtr(dt, _) if matches!(t, TraitId::Display | TraitId::Debug) => {
                    let slots = crate::dynobj::slots(dt, &d);
                    if let Some(k) = slots.iter().position(|s| s.inst.trait_ == t) {
                        let dt = (**dt).clone();
                        self.call_slot(prog, &dt, k, at, span, diags);
                    }
                }
                _ => {}
            }
        }
    }
}

/// The debug build's check of the drop helpers' functions (the review's
/// M-2): each type with a `Drop` that a `drop` reaches (its parts, as the
/// helper drops them) has its `drop` recorded in `Program::impl_fns`, or
/// the helper would skip it. A missing one is a klc bug.
pub(super) fn recheck_drops(prog: &Program, diags: &mut Diags) {
    let d = prog.defs();
    let Some(mi) = prog.traits.defs.get(TraitId::Drop.0).and_then(|td| td.methods.iter().position(|m| m.name == "drop")) else { return };
    for f in prog.funcs.iter().filter(|f| f.tparams.is_empty()) {
        // (Milestone A: and the types its automatic drops drop.)
        let mut roots: Vec<(Type, Span)> = crate::drops::dropped_types(f);
        crate::own::walk_block(&f.body, &mut |e| {
            if let H::Drop(x) = &e.kind {
                roots.push((x.ty.clone(), e.span));
            }
        }, &mut |_| {});
        for (ty, span) in roots {
            if crate::types::has_param(&ty, &d) {
                continue;
            }
            let mut todo = vec![ty.clone()];
            let mut seen: Vec<Type> = Vec::new();
            while let Some(t) = todo.pop() {
                if seen.contains(&t) {
                    continue;
                }
                seen.push(t.clone());
                if crate::types::has_drop(&t, &d) && !prog.impl_fns.contains_key(&(TraitId::Drop, mi, t.clone())) {
                    let shown = crate::types::type_name(&t, d, Form::Shown);
                    diags.push(Diag::error(span, format!("klc bug: this `drop` reaches {}, whose `Drop`'s `drop` isn't recorded", crate::names::a_code(&shown))));
                }
                match &t {
                    Type::Struct(id) => todo.extend(d.structs[*id].fields.iter().map(|(_, f)| f.clone())),
                    Type::Tagged(id) => todo.extend(d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().cloned())),
                    Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, crate::types::View::Own) | Type::Ptr(e, crate::types::View::Own) => todo.push((**e).clone()),
                    _ => {}
                }
            }
        }
    }
}

/// An associated constant in a body being made concrete (milestone I,
/// plan §28.8): the value its `impl` gives (or its trait's default), its
/// types substituted, the constants it names worked out the same way, at
/// most `gtraits::MAX_DEPTH` deep (a constant defined through itself).
pub(super) fn resolve_assoc_const(prog: &Program, e: &mut Expr, diags: &mut Diags) {
    let H::AssocConst(t, targs, k) = &e.kind else { return };
    if targs.iter().any(|x| crate::types::has_param(x, &prog.defs())) {
        return;
    }
    let (t, targs, k) = (*t, targs.clone(), *k);
    let mut chain = Vec::new();
    match assoc_value(prog, t, &targs, k, e.span, 0, &mut chain) {
        Ok(v) => *e = v,
        Err(d) => {
            diags.push(d);
            e.kind = H::Int(0);
        }
    }
}

fn assoc_value(prog: &Program, t: TraitId, targs: &[Type], k: usize, span: Span, depth: usize, chain: &mut Vec<String>) -> Result<Expr, Diag> {
    let d = prog.defs();
    let td = &prog.traits.defs[t.0];
    let st = &targs[0];
    let inst = crate::types::TraitInst { trait_: t, args: targs[1..].to_vec(), bindings: Vec::new() };
    let cname = td.consts[k].name.clone();
    chain.push(format!("`{}.{cname}`", crate::types::type_name(st, d, Form::Shown)));
    if depth > crate::gtraits::MAX_DEPTH {
        // The chain up to its first repeat (the core review's NIT 3).
        let first_repeat = (1..chain.len()).find(|&i| chain[..i].contains(&chain[i])).map_or(chain.len(), |i| i + 1);
        if first_repeat == 2 {
            // Its own value names it (the verifications' NIT 1 and NIT 2):
            // "`P.A + 1` uses `P.A`".
            let found = crate::gtraits::impl_for_inst(st, &inst, &d).and_then(|(i, _)| prog.traits.impls[i].consts.get(k).copied().flatten()).or(td.consts[k].default);
            let text = found.and_then(|vi| prog.assoc_values.get(vi).cloned().flatten()).and_then(|v| text_of(prog, v.span));
            let d = Diag::error(span, format!("the constant {} is defined through itself", chain[0]));
            return Err(match text {
                Some(t) => d.note(None, format!("`{t}` uses {}", chain[0])),
                None => d,
            });
        }
        return Err(Diag::error(span, format!("the constant {} is defined through itself", chain[0])).note(None, format!("worked out through {}", chain[..first_repeat].join(", "))));
    }
    let found = crate::gtraits::impl_for_inst(st, &inst, &d).and_then(|(i, map)| prog.traits.impls[i].consts.get(k).copied().flatten().map(|v| (v, map)));
    let (vi, map) = match found {
        Some(x) => x,
        None => match td.consts[k].default {
            Some(v) => (v, crate::gtraits::trait_map(&inst, st, &d)),
            None => return Err(Diag::error(span, format!("klc bug: no value for the constant `{}.{cname}`", crate::types::type_name(st, d, Form::Shown)))),
        },
    };
    let Some(Some(v)) = prog.assoc_values.get(vi) else {
        return Err(Diag::error(span, format!("the constant `{cname}` has no value (an error above)")));
    };
    let mut v = v.clone();
    let mut errors = Vec::new();
    super::walk_expr_mut(&mut v, &mut |x| super::subst_expr(x, &map, &d, &mut errors));
    if let Some(e) = errors.into_iter().next() {
        return Err(e);
    }
    // The constants it names, in turn; and (for the messages) each
    // where it is named, with its name.
    let mut err = None;
    let mut named: Vec<(Span, String, Expr)> = Vec::new();
    super::walk_expr_mut(&mut v, &mut |x| {
        if err.is_some() {
            return;
        }
        if let H::AssocConst(t2, ts2, k2) = &x.kind {
            let (t2, ts2, k2) = (*t2, ts2.clone(), *k2);
            let name = format!("`{}.{}`", crate::types::type_name(&ts2[0], d, Form::Shown), prog.traits.defs[t2.0].consts[k2].name);
            match assoc_value(prog, t2, &ts2, k2, span, depth + 1, chain) {
                Ok(y) => {
                    named.push((x.span, name, y.clone()));
                    *x = y;
                }
                Err(dg) => err = Some(dg),
            }
        }
    });
    if let Some(dg) = err {
        return Err(dg);
    }
    // Worked out for this type (the core review's MINOR 4): one that would
    // panic is refused, as at its declaration (check.rs). The value with
    // the constants it names in their places, for the message.
    if crate::check::const_panic(&v, prog).is_some() {
        let mut shown = prog.assoc_values[vi].clone().unwrap_or_else(|| v.clone());
        let mut errs = Vec::new();
        super::walk_expr_mut(&mut shown, &mut |x| super::subst_expr(x, &map, &d, &mut errs));
        super::walk_expr_mut(&mut shown, &mut |x| {
            if let H::AssocConst(..) = x.kind
                && let Some((_, _, y)) = named.iter().find(|(sp, _, _)| *sp == x.span)
            {
                let at = x.span;
                *x = Expr { span: at, ..y.clone() };
            }
        });
        let (at, why, divisor) = crate::check::const_panic(&shown, prog).unwrap_or((span, String::new(), None));
        let ty = crate::types::type_name(st, d, Form::Shown);
        let what = why.trim().trim_start_matches('(').trim_end_matches(')').trim_start_matches("it ").to_string();
        let mut dg = Diag::error(span, format!("the constant {} {what}", chain[0]));
        dg = match divisor.and_then(|sp| named.iter().find(|(s, _, _)| *s == sp).map(|(s, n, _)| (*s, n.clone()))) {
            Some((sp, n)) => dg.note(Some(sp), format!("for `{ty}`, this is {n}, which is 0")),
            None => dg.note(Some(at), format!("its value for `{ty}`")),
        };
        if chain.len() > 1 {
            dg = dg.note(None, format!("worked out through {}", chain.join(", ")));
        }
        return Err(dg);
    }
    // (The chain is the path to an error: this one is done.)
    chain.pop();
    v.span = span;
    Ok(v)
}

/// klc's operation for a call of one of I's traits on klc's types
/// (milestone I, plan §28.5.2, §28.6): the operator itself (`H::Binary`,
/// `H::Unary`, a compound assignment), a conversion's cast, a checked
/// conversion's range test; lowered as the same code written for the
/// type would be (invariant 7). `func`: the function whose body holds the
/// call (for hidden locals).
pub fn lang_op(prog: &mut Program, t: TraitId, targs: &[Type], mut args: Vec<Expr>, ty: Type, span: Span, func: Option<FuncId>) -> Expr {
    use crate::ast::{BinOp, UnOp};
    const OPS: [BinOp; 10] = [BinOp::Add, BinOp::Sub, BinOp::Mul, BinOp::Div, BinOp::Rem, BinOp::And, BinOp::Or, BinOp::Xor, BinOp::Shl, BinOp::Shr];
    let l = prog.traits.lang.clone();
    let ex = |kind, ty| Expr { kind, ty, span };
    let st = targs[0].clone();
    if let Some(k) = l.binary.iter().position(|x| *x == Some(t)) {
        let b = args.pop().unwrap();
        let a = args.pop().unwrap();
        return ex(H::Binary(OPS[k], Box::new(a), Box::new(b)), st);
    }
    if let Some(k) = l.assign.iter().position(|x| *x == Some(t)) {
        // `{ let a$ = &p; let v$ = v; *a$ op= v$; }`: the place's address
        // first, then the value (the template's order, plan §28.5.2).
        let v = args.pop().unwrap();
        let recv = args.pop().unwrap();
        let simple = |x: &Expr| matches!(&x.kind, H::Local(_) | H::Int(_) | H::Float(_) | H::Bool(_)) || matches!(&x.kind, H::AddrOf(p) if matches!(&p.kind, H::Local(_)));
        if simple(&recv) && simple(&v) || func.is_none() {
            let place = ex(H::Deref(Box::new(recv)), st.clone());
            let stmt = crate::hir::Stmt::CompoundAssign(OPS[k], place, v);
            return ex(H::Block(Block::new(vec![stmt], None, Type::Unit)), Type::Unit);
        }
        let f = func.unwrap();
        let local = |name: &str, ty: Type, prog: &mut Program| {
            let id = prog.funcs[f].locals.len();
            prog.funcs[f].locals.push(crate::hir::Local { name: name.into(), ty, span, param: false });
            id
        };
        let a = local("op.place", recv.ty.clone(), prog);
        let b = local("op.value", v.ty.clone(), prog);
        let (rt, vt) = (recv.ty.clone(), v.ty.clone());
        let place = ex(H::Deref(Box::new(ex(H::Local(a), rt))), st.clone());
        let stmts = vec![crate::hir::Stmt::Let(a, recv), crate::hir::Stmt::Let(b, v), crate::hir::Stmt::CompoundAssign(OPS[k], place, ex(H::Local(b), vt))];
        return ex(H::Block(Block::new(stmts, None, Type::Unit)), Type::Unit);
    }
    if l.neg == Some(t) || l.not == Some(t) {
        let a = args.pop().unwrap();
        return ex(H::Unary(if l.neg == Some(t) { UnOp::Neg } else { UnOp::Not }, Box::new(a)), st);
    }
    if l.from == Some(t) {
        // `T.from(x)`: `x` itself for the same type, else `x as T`.
        let x = args.pop().unwrap();
        if x.ty == st {
            return x;
        }
        // (`bool` to `f64` through `u8`: `as` takes no `bool` to `f64`.)
        if x.ty == Type::Bool && st == Type::F64 {
            let b = ex(H::Cast(Box::new(x)), Type::Int(crate::types::IntTy::U8));
            return ex(H::Cast(Box::new(b)), st);
        }
        return ex(H::Cast(Box::new(x)), st);
    }
    if l.try_from == Some(t) {
        let x = args.pop().unwrap();
        return try_from_int(prog, x, &st, ty, span, func);
    }
    // Milestone I-b (plan §28.7): a range's `next`; a number type's `sum`
    // and `product`, lib/iter.kl's loop from 0 or 1 (`targs`: `Self`, the
    // items' type, the iterator's).
    if l.iterator == Some(t) {
        if args.len() == 2 {
            let n = args.pop().unwrap();
            let r = args.pop().unwrap();
            return range_nth(prog, r, n, &st, ty, span, func);
        }
        let r = args.pop().unwrap();
        return range_next(prog, r, &st, ty, span, func);
    }
    // Milestone E (plan §35.3.4): `Option<V>.from_iter(it)` and
    // `Result<V, E>.from_iter(it)` by rule, lib/iter.kl's `collect_option`
    // and `collect_result` (`targs`: `Self`, the items' type, the
    // iterator's).
    if l.from_iterator == Some(t) {
        let it = args.pop().unwrap();
        let d = prog.defs();
        let (v, a) = crate::gtraits::from_iter_rule(&st, targs.get(1), &d).expect("a `FromIterator` rule's types");
        let Type::Tagged(id) = &st else { unreachable!() };
        let (b, sargs) = d.enums[*id].generic.clone().expect("an `Option` or a `Result`");
        let (f, ts) = match b {
            crate::types::Builtin::Option => (l.collect_option, vec![a, v, targs[2].clone()]),
            crate::types::Builtin::Result => (l.collect_result, vec![a, sargs[1].clone(), v, targs[2].clone()]),
        };
        return ex(H::Call(f.expect("lib/iter.kl's collectors"), ts, vec![it], crate::hir::CallId::NONE), st);
    }
    // Milestone E (plan §35.5.3): a range's `next_back`.
    if l.double_ended == Some(t) {
        let r = args.pop().unwrap();
        return range_next_back(prog, r, &st, ty, span, func);
    }
    if l.sum == Some(t) || l.product == Some(t) {
        let it = args.pop().unwrap();
        // (Over views of the numbers: the `_ref_of` loops, milestone LT2.)
        let by_ref = matches!(targs.get(1), Some(Type::Ptr(..)));
        let f = match (l.sum == Some(t), by_ref) {
            (true, false) => l.sum_of,
            (false, false) => l.product_of,
            (true, true) => l.sum_ref_of,
            (false, true) => l.product_ref_of,
        }
        .expect("lib/iter.kl's loops");
        let unit = u64::from(l.product == Some(t));
        // (An f64 sum starts from -0.0, as Rust's: the sum of nothing, or
        // of -0.0s, is -0.0.)
        let start = if st == Type::F64 { ex(H::Float(if unit == 1 { 1f64.to_bits() } else { (-0f64).to_bits() }), st.clone()) } else { ex(H::Int(unit), st.clone()) };
        return ex(H::Call(f, vec![st.clone(), targs[2].clone()], vec![it, start], crate::hir::CallId::NONE), st);
    }
    unreachable!("no built-in implementation of {t:?} for {targs:?}")
}

/// A range's `next` (plan §28.7.4), `r` the `*Range<T>` receiver:
/// `if r.start < r.end { let v = r.start; r.start = v + 1; Some(v) } else
/// { None }`; a `RangeInclusive` (`<=`) left as `1..=0` after its end, as
/// its two fields hold no "done".
fn range_next(prog: &mut Program, r: Expr, st: &Type, ty: Type, span: Span, func: Option<FuncId>) -> Expr {
    use crate::ast::BinOp;
    use crate::hir::Stmt;
    let ex = |kind, ty| Expr { kind, ty, span };
    let (k, it) = crate::types::range_of(st, &prog.defs()).expect("a range");
    let t = Type::Int(it);
    let Type::Tagged(rid) = ty else { unreachable!("a range's next gives {ty:?}") };
    let vi = |n: &str| prog.enums[rid].variants.iter().position(|v| v.name == n).unwrap_or(0);
    let (some_i, none_i) = (vi("Some"), vi("None"));
    let mut stmts = Vec::new();
    let local = |name: &str, lt: Type, prog: &mut Program| {
        let f = func.expect("a function");
        let id = prog.funcs[f].locals.len();
        prog.funcs[f].locals.push(crate::hir::Local { name: name.into(), ty: lt, span, param: false });
        id
    };
    // The receiver once, in a local unless it is one (or `&` of one).
    let simple = matches!(&r.kind, H::Local(_)) || matches!(&r.kind, H::AddrOf(p) if matches!(&p.kind, H::Local(_)));
    let r = if simple || func.is_none() {
        r
    } else {
        let rt = r.ty.clone();
        let id = local("range.next", rt.clone(), prog);
        stmts.push(Stmt::Let(id, r));
        ex(H::Local(id), rt)
    };
    let field = |i: usize| ex(H::Field(Box::new(ex(H::Deref(Box::new(r.clone())), st.clone())), i), t.clone());
    let int = |v: u64| ex(H::Int(v), t.clone());
    let bin = |op, a: Expr, b: Expr, ty: Type| ex(H::Binary(op, Box::new(a), Box::new(b)), ty);
    let block = |stmts: Vec<Stmt>, tail: Option<Expr>, ty: Type| ex(H::Block(Block::new(stmts, tail.map(Box::new), ty.clone())), ty);
    let v = if func.is_some() { Some(local("range.value", t.clone(), prog)) } else { None };
    let value = |v: Option<usize>| match v {
        Some(id) => ex(H::Local(id), t.clone()),
        None => field(0),
    };
    let mut then = Vec::new();
    if let Some(id) = v {
        then.push(Stmt::Let(id, field(0)));
    }
    let step = Stmt::Assign(field(0), bin(BinOp::Add, value(v), int(1), t.clone()), crate::hir::Plan::None);
    if k.inclusive() {
        let last = bin(BinOp::Eq, value(v), field(1), Type::Bool);
        let done = vec![Stmt::Assign(field(0), int(1), crate::hir::Plan::None), Stmt::Assign(field(1), int(0), crate::hir::Plan::None)];
        let done = Block::new(done, None, Type::Unit);
        let more = block(vec![step], None, Type::Unit);
        then.push(Stmt::Expr(ex(H::If(Box::new(last), done, Some(Box::new(more))), Type::Unit)));
    } else {
        then.push(step);
    }
    let some = ex(H::Variant(rid, some_i, vec![value(v)]), ty.clone());
    let then = Block::new(then, Some(Box::new(some)), ty.clone());
    let none = block(Vec::new(), Some(ex(H::Variant(rid, none_i, Vec::new()), ty.clone())), ty.clone());
    let cond = bin(if k.inclusive() { BinOp::Le } else { BinOp::Lt }, field(0), field(1), Type::Bool);
    let iff = ex(H::If(Box::new(cond), then, Some(Box::new(none))), ty.clone());
    if stmts.is_empty() { iff } else { block(stmts, Some(iff), ty) }
}

/// A range's `next_back` (milestone E, plan §35.5.3), `r` the `*Range<T>`
/// receiver: `if r.start < r.end { r.end -= 1; Some(r.end) } else { None
/// }`; a `RangeInclusive`: `if r.start <= r.end { let v = r.end; if
/// r.start == v { r = 1..=0 } else { r.end = v - 1 }; Some(v) } else { None
/// }` (IB24's `1..=0` for "done", from either end).
fn range_next_back(prog: &mut Program, r: Expr, st: &Type, ty: Type, span: Span, func: Option<FuncId>) -> Expr {
    use crate::ast::BinOp;
    use crate::hir::{Plan, Stmt};
    let ex = |kind, ty| Expr { kind, ty, span };
    let (k, it) = crate::types::range_of(st, &prog.defs()).expect("a range");
    let t = Type::Int(it);
    let Type::Tagged(rid) = ty else { unreachable!("a range's next_back gives {ty:?}") };
    let vi = |n: &str| prog.enums[rid].variants.iter().position(|v| v.name == n).unwrap_or(0);
    let (some_i, none_i) = (vi("Some"), vi("None"));
    let Some(f) = func else { unreachable!("a range's next_back outside a function") };
    let mut local = |name: &str, lt: Type| {
        let id = prog.funcs[f].locals.len();
        prog.funcs[f].locals.push(crate::hir::Local { name: name.into(), ty: lt, span, param: false });
        id
    };
    let simple = matches!(&r.kind, H::Local(_)) || matches!(&r.kind, H::AddrOf(p) if matches!(&p.kind, H::Local(_)));
    let mut stmts = Vec::new();
    let r = if simple {
        r
    } else {
        let rt = r.ty.clone();
        let id = local("range.next_back", rt.clone());
        stmts.push(Stmt::Let(id, r));
        ex(H::Local(id), rt)
    };
    let vl = local("range.value", t.clone());
    let field = |i: usize| ex(H::Field(Box::new(ex(H::Deref(Box::new(r.clone())), st.clone())), i), t.clone());
    let int = |v: u64| ex(H::Int(v), t.clone());
    let bin = |op, a: Expr, b: Expr, ty: Type| ex(H::Binary(op, Box::new(a), Box::new(b)), ty);
    let v = || ex(H::Local(vl), t.clone());
    let mut then = Vec::new();
    if k.inclusive() {
        then.push(Stmt::Let(vl, field(1)));
        let last = bin(BinOp::Eq, field(0), v(), Type::Bool);
        let done = Block::new(vec![Stmt::Assign(field(0), int(1), Plan::None), Stmt::Assign(field(1), int(0), Plan::None)], None, Type::Unit);
        let more = ex(H::Block(Block::new(vec![Stmt::Assign(field(1), bin(BinOp::Sub, v(), int(1), t.clone()), Plan::None)], None, Type::Unit)), Type::Unit);
        then.push(Stmt::Expr(ex(H::If(Box::new(last), done, Some(Box::new(more))), Type::Unit)));
    } else {
        then.push(Stmt::Let(vl, bin(BinOp::Sub, field(1), int(1), t.clone())));
        then.push(Stmt::Assign(field(1), v(), Plan::None));
    }
    let some = ex(H::Variant(rid, some_i, vec![v()]), ty.clone());
    let then = Block::new(then, Some(Box::new(some)), ty.clone());
    let none = ex(H::Block(Block::new(Vec::new(), Some(Box::new(ex(H::Variant(rid, none_i, Vec::new()), ty.clone()))), ty.clone())), ty.clone());
    let cond = bin(if k.inclusive() { BinOp::Le } else { BinOp::Lt }, field(0), field(1), Type::Bool);
    let iff = ex(H::If(Box::new(cond), then, Some(Box::new(none))), ty.clone());
    if stmts.is_empty() { iff } else { ex(H::Block(Block::new(stmts, Some(Box::new(iff)), ty.clone())), ty) }
}

/// A range's `nth(n)` (the core review's NIT 4: O(1), as Rust's), `r`
/// the `*Range<T>` receiver: `None` if `n < 0`; else, with `w` the width
/// `end - start` in u64 (two's complement), value `start + n` if `n < w`
/// (`<=` for `..=`), the range then starting after it (`1..=0` after an
/// inclusive range's end), else `None` and the range left empty (`start =
/// end`, or `1..=0`).
#[allow(clippy::too_many_arguments)]
fn range_nth(prog: &mut Program, r: Expr, n: Expr, st: &Type, ty: Type, span: Span, func: Option<FuncId>) -> Expr {
    use crate::ast::BinOp;
    use crate::hir::{Plan, Stmt};
    const U64: Type = Type::Int(crate::types::IntTy::U64);
    let ex = |kind, ty| Expr { kind, ty, span };
    let (k, it) = crate::types::range_of(st, &prog.defs()).expect("a range");
    let t = Type::Int(it);
    let Type::Tagged(rid) = ty else { unreachable!("a range's nth gives {ty:?}") };
    let vi = |name: &str| prog.enums[rid].variants.iter().position(|v| v.name == name).unwrap_or(0);
    let (some_i, none_i) = (vi("Some"), vi("None"));
    let Some(f) = func else { unreachable!("a range's nth outside a function") };
    let mut local = |name: &str, lt: Type| {
        let id = prog.funcs[f].locals.len();
        prog.funcs[f].locals.push(crate::hir::Local { name: name.into(), ty: lt, span, param: false });
        id
    };
    let nt = n.ty.clone();
    let (rl, nl, wl, vl) = (local("range.nth", r.ty.clone()), local("range.n", nt.clone()), local("range.width", U64), local("range.value", t.clone()));
    let rt = r.ty.clone();
    let stmts = vec![Stmt::Let(rl, r), Stmt::Let(nl, n)];
    let rv = || ex(H::Local(rl), rt.clone());
    let field = |i: usize| ex(H::Field(Box::new(ex(H::Deref(Box::new(rv())), st.clone())), i), t.clone());
    let bin = |op, a: Expr, b: Expr, ty: Type| ex(H::Binary(op, Box::new(a), Box::new(b)), ty);
    let cast = |x: Expr, to: &Type| ex(H::Cast(Box::new(x)), to.clone());
    let assign = |p: Expr, v: Expr| Stmt::Assign(p, v, Plan::None);
    let int = |v: u64, t: &Type| ex(H::Int(v), t.clone());
    let blk = |stmts: Vec<Stmt>, tail: Option<Expr>, ty: &Type| Block::new(stmts, tail.map(Box::new), ty.clone());
    let none = || ex(H::Variant(rid, none_i, Vec::new()), ty.clone());
    let n = || ex(H::Local(nl), nt.clone());
    // Left empty: `start = end`, or `1..=0`.
    let emptied = |inclusive: bool| if inclusive { vec![assign(field(0), int(1, &t)), assign(field(1), int(0, &t))] } else { vec![assign(field(0), field(1))] };
    let inclusive = k.inclusive();
    // The value, and the range after it.
    let v = || ex(H::Local(vl), t.clone());
    let mut hit = vec![Stmt::Let(vl, cast(bin(BinOp::Add, cast(field(0), &U64), cast(n(), &U64), U64), &t))];
    let step = assign(field(0), bin(BinOp::Add, v(), int(1, &t), t.clone()));
    if inclusive {
        let last = bin(BinOp::Eq, v(), field(1), Type::Bool);
        let done = blk(emptied(true), None, &Type::Unit);
        let more = ex(H::Block(blk(vec![step], None, &Type::Unit)), Type::Unit);
        hit.push(Stmt::Expr(ex(H::If(Box::new(last), done, Some(Box::new(more))), Type::Unit)));
    } else {
        hit.push(step);
    }
    let some = ex(H::Variant(rid, some_i, vec![v()]), ty.clone());
    let within = bin(if inclusive { BinOp::Le } else { BinOp::Lt }, cast(n(), &U64), ex(H::Local(wl), U64), Type::Bool);
    let miss = ex(H::Block(blk(emptied(inclusive), Some(none()), &ty)), ty.clone());
    let pick = ex(H::If(Box::new(within), blk(hit, Some(some), &ty), Some(Box::new(miss))), ty.clone());
    let width = bin(BinOp::Sub, cast(field(1), &U64), cast(field(0), &U64), U64);
    let nonempty = bin(if inclusive { BinOp::Le } else { BinOp::Lt }, field(0), field(1), Type::Bool);
    // (An empty `Range` is left as `end..end`, as Rust's `nth` leaves it;
    // an empty `RangeInclusive` as it is, as `next` does.)
    let empty = if inclusive { Vec::new() } else { emptied(false) };
    let inner = ex(H::If(Box::new(nonempty), blk(vec![Stmt::Let(wl, width)], Some(pick), &ty), Some(Box::new(ex(H::Block(blk(empty, Some(none()), &ty)), ty.clone())))), ty.clone());
    let negative = bin(BinOp::Lt, n(), int(0, &nt), Type::Bool);
    let all = ex(H::If(Box::new(negative), blk(Vec::new(), Some(none()), &ty), Some(Box::new(inner))), ty.clone());
    ex(H::Block(blk(stmts, Some(all), &ty)), ty)
}

/// `T.try_from(x)` between integer types (plan §28.6): `Ok(x as T)` when
/// `x` is in `T`'s range, else `Err(num.TryFromIntError {})`; always `Ok`
/// where every value fits.
fn try_from_int(prog: &mut Program, x: Expr, target: &Type, ty: Type, span: Span, func: Option<FuncId>) -> Expr {
    use crate::ast::BinOp;
    let ex = |kind, ty| Expr { kind, ty, span };
    let (Some(s), Some(tt)) = (x.ty.int(), target.int()) else { unreachable!("try_from of {:?}", x.ty) };
    let Type::Tagged(rid) = ty else { unreachable!("try_from's result: {ty:?}") };
    let vi = |n: &str| prog.enums[rid].variants.iter().position(|v| v.name == n).unwrap_or(0);
    let (ok_i, err_i) = (vi("Ok"), vi("Err"));
    let err_ty = prog.enums[rid].variants[err_i].fields[0].clone();
    let (slo, shi) = s.range();
    let (tlo, thi) = tt.range();
    let cast = |v: Expr| if s == tt { v } else { Expr { kind: H::Cast(Box::new(v)), ty: target.clone(), span } };
    let ok = |v: Expr| ex(H::Variant(rid, ok_i, vec![cast(v)]), ty.clone());
    if tlo <= slo && shi <= thi {
        return ok(x);
    }
    // The value once, in a local unless it is one.
    let (stmts, v) = match (&x.kind, func) {
        (H::Local(_), _) | (_, None) => (Vec::new(), x),
        (_, Some(f)) => {
            let id = prog.funcs[f].locals.len();
            prog.funcs[f].locals.push(crate::hir::Local { name: "try_from.value".into(), ty: x.ty.clone(), span, param: false });
            let xt = x.ty.clone();
            (vec![crate::hir::Stmt::Let(id, x)], Expr { kind: H::Local(id), ty: xt, span })
        }
    };
    // (An integer's pattern is canonical for its type: a signed one
    // sign-extended to 64 bits.)
    let konst = |n: i128| Expr { kind: H::Int(if s.signed() { n as i64 as u64 } else { n as u64 }), ty: Type::Int(s), span };
    let mut conds: Vec<Expr> = Vec::new();
    if tlo > slo {
        conds.push(ex(H::Binary(BinOp::Ge, Box::new(v.clone()), Box::new(konst(tlo))), Type::Bool));
    }
    if thi < shi {
        conds.push(ex(H::Binary(BinOp::Le, Box::new(v.clone()), Box::new(konst(thi))), Type::Bool));
    }
    let cond = conds.into_iter().reduce(|a, b| ex(H::Binary(BinOp::LogAnd, Box::new(a), Box::new(b)), Type::Bool)).unwrap();
    let err = ex(H::Variant(rid, err_i, vec![ex(H::StructLit(Vec::new()), err_ty)]), ty.clone());
    let then = Block::new(Vec::new(), Some(Box::new(ok(v))), ty.clone());
    let els = ex(H::Block(Block::new(Vec::new(), Some(Box::new(err)), ty.clone())), ty.clone());
    let iff = ex(H::If(Box::new(cond), then, Some(Box::new(els))), ty.clone());
    if stmts.is_empty() {
        iff
    } else {
        ex(H::Block(Block::new(stmts, Some(Box::new(iff)), ty.clone())), ty)
    }
}

/// The source text of `span` (for messages), if klc has it.
fn text_of(prog: &Program, span: Span) -> Option<String> {
    let (lo, hi) = (span.lo as usize, span.hi as usize);
    let (base, text) = prog.texts.iter().rev().find(|(b, _)| *b <= lo)?;
    text.get(lo - base..hi.checked_sub(*base)?).map(str::to_string)
}

/// Is `span` in one of klc's library files (by its text)?
fn in_library(prog: &Program, span: Span) -> bool {
    let lo = span.lo as usize;
    let Some((_, text)) = prog.texts.iter().rev().find(|(b, _)| *b <= lo) else { return false };
    use crate::driver::{CMP_KL, ITER_KL, NUM_KL, OPS_KL, PRELUDE_KL, SLICE_KL};
    [PRELUDE_KL, ITER_KL, SLICE_KL, CMP_KL, OPS_KL, NUM_KL].contains(&text.as_str()) || crate::driver::LIBRARY_NAMES.iter().any(|n| crate::driver::library(n).is_some_and(|t| t == *text))
}

/// A monomorphization error whose primary span is in klc's library, put at
/// the first call of the program's that leads there (the chain's notes),
/// the library's line kept as a note (the E verification's NIT 1).
fn at_program_call(prog: &Program, mut d: Diag) -> Diag {
    if !in_library(prog, d.span) {
        return d;
    }
    let Some(k) = d.notes.iter().position(|(sp, _)| sp.is_some_and(|s| !in_library(prog, s))) else { return d };
    let lib = d.span;
    d.span = d.notes[k].0.unwrap();
    d.notes.insert(0, (Some(lib), "it is here, in klc's library".to_string()));
    d
}
