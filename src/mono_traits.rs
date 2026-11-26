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
    pub(super) fn resolve_trait_call(&mut self, prog: &mut Program, e: &mut Expr, diags: &mut Diags) {
        let (g, targs) = match &e.kind {
            H::Call(g, targs, _) | H::FuncRef(g, targs) if !targs.is_empty() => (*g, targs.clone()),
            _ => return,
        };
        let Some((t, mi)) = crate::types::trait_method_of(g, &prog.defs()) else { return };
        if crate::types::has_param(&targs[0], &prog.defs()) {
            return;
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
                if let H::Call(_, ts, _) | H::FuncRef(_, ts) = &mut e.kind {
                    ts.clear();
                }
                return;
            }
        }
        match resolve_method(prog, t, mi, &targs) {
            Resolved::Func(f, args) => match &mut e.kind {
                H::Call(g, ts, _) | H::FuncRef(g, ts) => {
                    *g = f;
                    *ts = args;
                }
                _ => unreachable!(),
            },
            Resolved::Builtin => {
                let name = prog.traits.defs[t.0].methods[mi].name.clone();
                match std::mem::replace(&mut e.kind, H::Bool(false)) {
                    H::Call(_, _, args) => *e = builtin_op(prog, t, &name, &targs[0], args, e.ty.clone(), e.span),
                    H::FuncRef(..) => {
                        let f = self.builtin_fn(prog, g, t, &name, targs.clone());
                        e.kind = H::FuncRef(f, Vec::new());
                    }
                    _ => unreachable!(),
                }
            }
        }
    }

    /// A function for a built-in implementation's method used as a value
    /// (`PartialEq.eq` at `i64`), made once (plan §25.11).
    fn builtin_fn(&mut self, prog: &mut Program, decl: FuncId, t: TraitId, name: &str, targs: Vec<Type>) -> FuncId {
        if let Some(&f) = self.builtins.get(&(decl, targs.clone())) {
            return f;
        }
        let d = prog.defs();
        let tmpl = &prog.funcs[decl];
        let map: Vec<(crate::types::ParamId, Type)> = tmpl.tparams.iter().copied().zip(targs.iter().cloned()).collect();
        let locals: Vec<crate::hir::Local> = tmpl.params.iter().map(|&p| crate::hir::Local { ty: crate::types::subst(&tmpl.locals[p].ty, &map, d), ..tmpl.locals[p].clone() }).collect();
        let ret = crate::types::subst(&tmpl.ret, &map, d);
        let span = tmpl.span;
        let args: Vec<Expr> = locals.iter().enumerate().map(|(i, l)| Expr { kind: H::Local(i), ty: l.ty.clone(), span }).collect();
        let body = builtin_op(prog, t, name, &targs[0], args, ret.clone(), span);
        let sym = trait_fn_names(prog, decl, &targs);
        let f = crate::hir::Func {
            name: tmpl.name.clone(),
            params: (0..locals.len()).collect(),
            ret: ret.clone(),
            locals,
            body: Block::new(Vec::new(), Some(Box::new(body)), ret),
            span,
            end: tmpl.end,
            abi: crate::ast::FnAbi::Kl,
            variadic: false,
            tparams: Vec::new(),
            impl_tparams: 0,
            inst: Some((decl, targs.clone())),
            sym,
            trait_decl: None,
            param_drops: Vec::new(),
        };
        let id = prog.funcs.len();
        prog.funcs.push(f);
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
    let d = prog.defs();
    let f = &prog.funcs[g];
    let (t, mi, st, own) = match f.trait_decl {
        Some(decl) => {
            let (t, mi) = crate::types::trait_method_of(decl, &d)?;
            let im = prog.traits.impls.iter().find(|im| im.methods.get(mi).copied().flatten() == Some(g))?;
            let map: Vec<(crate::types::ParamId, Type)> = im.params.iter().copied().zip(targs.iter().cloned()).collect();
            let st = crate::types::subst(&im.ty, &map, d);
            (t, mi, st, targs.get(im.params.len()..).unwrap_or(&[]).to_vec())
        }
        None => {
            let (t, mi) = crate::types::trait_method_of(g, &d)?;
            (t, mi, targs.first()?.clone(), targs[1..].to_vec())
        }
    };
    let key = &prog.traits.defs[t.0].name;
    let (module, local) = match key.split_once('.') {
        Some((m, n)) if !crate::modules::internal(m) => (Some(m), n),
        Some((_, n)) => (None, n),
        None => (None, key.as_str()),
    };
    let m = &prog.traits.defs[t.0].methods[mi].name;
    let ty = crate::types::type_name(&st, d, Form::Symbol);
    let own = if own.is_empty() { String::new() } else { format!("<{}>", own.iter().map(|x| crate::types::type_name(x, d, Form::Symbol)).collect::<Vec<_>>().join(",")) };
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
