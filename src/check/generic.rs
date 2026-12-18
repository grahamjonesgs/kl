//! Generic code in the checker (milestone U, plan §23.2–§23.8): calls of
//! generic functions, methods and associated functions, generic structs'
//! literals and enums' variants, their type arguments (explicit or
//! inferred, `infer`), the storable rule and the bounds the arguments must
//! have (`check_bounds`, through check/ops.rs's predicates), and the
//! missing-bound errors with their quick fixes (`require`).

use super::*;
use crate::check::ops::{self, Why};
use crate::types::{Bound, ParamId, ParamOf};

/// Type arguments being found: one per parameter of the callee.
pub(super) type TArgs = Vec<Option<Type>>;

/// What a call of a generic trait's function knows of the trait's
/// arguments before its own arguments are checked (milestone I, plan
/// §28.3.4): the `impl`s (or bounds) `Self` has, by their arguments, so
/// that an integer literal takes Rust's choice among their types, and the
/// one candidate fitting what is known fills the rest.
#[derive(Clone)]
pub(super) struct TraitHint {
    /// The trait's parameters (in the callee's generics).
    pub params: Vec<ParamId>,
    /// Each candidate's arguments, for those parameters.
    pub cands: Vec<Vec<Type>>,
    /// "`impl From<_> for Fixed`", for the error when they can't be told
    /// apart.
    pub what: String,
    /// `Self`, as shown.
    pub self_shown: String,
}

/// A trait hint to be made once `Self` (the callee's first parameter) is
/// known from the expected type (`let c: Fx = Conv.conv(5)`): the trait.
pub(super) type LazyHint = crate::types::TraitId;

impl FnChecker<'_> {
    /// `t` with the parameters of `gens` whose type is known substituted.
    pub(super) fn subst_known(&self, t: &Type, gens: &[ParamId], map: &TArgs) -> Type {
        let pairs: Vec<(ParamId, Type)> = gens.iter().zip(map).filter_map(|(p, a)| a.clone().map(|a| (*p, a))).collect();
        crate::types::subst(t, &pairs, self.g.defs())
    }

    /// `t` with every parameter of `gens` substituted.
    pub(super) fn subst_all(&self, t: &Type, gens: &[ParamId], targs: &[Type]) -> Type {
        let pairs: Vec<(ParamId, Type)> = gens.iter().copied().zip(targs.iter().cloned()).collect();
        crate::types::subst(t, &pairs, self.g.defs())
    }

    /// Does `t` hold a parameter of `gens` whose type isn't known yet?
    fn unknown_in(&self, t: &Type, gens: &[ParamId], map: &TArgs) -> bool {
        let mut ps = Vec::new();
        params_of(t, &self.g.defs(), &mut ps);
        ps.iter().any(|p| gens.iter().position(|g| g == p).is_some_and(|i| map[i].is_none()))
    }

    /// Learn the types of `gens`' parameters from a value of type `actual`
    /// where one of type `pattern` is wanted (plan §23.2): the conversions
    /// an argument gets (a `[dyn]X`, `box []X` or `[]X` for a `[]T`; a
    /// String for a `[]const T` or a str; a `box X` or `*X` for a `*T`),
    /// else the same shape. `!` and errors give nothing.
    pub(super) fn unify(&self, pattern: &Type, actual: &Type, gens: &[ParamId], map: &mut TArgs) {
        if actual.is_flexible() || actual.contains_error() {
            return;
        }
        let d = self.g.defs();
        match (pattern, actual) {
            (Type::Param(p), a) => {
                if let Some(i) = gens.iter().position(|g| g == p)
                    && map[i].is_none()
                {
                    map[i] = Some(a.clone());
                }
            }
            (Type::Slice(e, View::Mut | View::Const), Type::Dyn(x) | Type::Slice(x, _)) => self.unify(e, x, gens, map),
            (Type::Slice(e, View::Const), Type::String | Type::Str) => self.unify(e, &Type::Int(IntTy::U8), gens, map),
            (Type::Ptr(e, View::Mut | View::Const), Type::Ptr(x, _)) => self.unify(e, x, gens, map),
            (Type::Array(e, _), Type::Array(x, _)) | (Type::Dyn(e), Type::Dyn(x)) => self.unify(e, x, gens, map),
            (Type::Slice(e, v), Type::Slice(x, w)) if v == w => self.unify(e, x, gens, map),
            (Type::Ptr(e, v), Type::Ptr(x, w)) if v == w => self.unify(e, x, gens, map),
            // Two dyn types of one trait (milestone Y, plan §36.12):
            // through their arguments and bindings (`feed(d, 5)` with `d:
            // *dyn Sink<i16>` gives `T = i16`).
            (Type::DynPtr(a, v), Type::DynPtr(b, w)) if (v == w || (*v == View::Const && *w != View::Own) || (*w == View::Own && *v != View::Own)) && a.inst.trait_ == b.inst.trait_ => {
                let (xs, ys): (Vec<Type>, Vec<Type>) = (a.types().cloned().collect(), b.types().cloned().collect());
                if xs.len() == ys.len() {
                    for (x, y) in xs.iter().zip(&ys) {
                        self.unify(x, y, gens, map);
                    }
                }
            }
            (Type::Fn(ps, r), Type::Fn(qs, s)) if ps.len() == qs.len() => {
                for (p, q) in ps.iter().zip(qs) {
                    self.unify(p, q, gens, map);
                }
                self.unify(r, s, gens, map);
            }
            (Type::Struct(a), Type::Struct(b)) if d.structs[*a].tuple && d.structs[*b].tuple && d.structs[*a].fields.len() == d.structs[*b].fields.len() => {
                let pairs: Vec<(Type, Type)> = d.structs[*a].fields.iter().zip(&d.structs[*b].fields).map(|((_, x), (_, y))| (x.clone(), y.clone())).collect();
                for (x, y) in pairs {
                    self.unify(&x, &y, gens, map);
                }
            }
            (Type::Struct(a), Type::Struct(b)) if d.structs[*a].generic.is_some() && d.structs[*a].generic.as_ref().map(|g| g.0) == d.structs[*b].generic.as_ref().map(|g| g.0) => {
                let (x, y) = (d.structs[*a].generic.clone().unwrap().1, d.structs[*b].generic.clone().unwrap().1);
                self.unify(&x, &y, gens, map);
            }
            (Type::Tagged(a), Type::Tagged(b)) if d.enums[*a].generic.is_some() && d.enums[*a].generic.as_ref().map(|g| g.0) == d.enums[*b].generic.as_ref().map(|g| g.0) => {
                let (xs, ys) = (d.enums[*a].generic.clone().unwrap().1, d.enums[*b].generic.clone().unwrap().1);
                for (x, y) in xs.iter().zip(&ys) {
                    self.unify(x, y, gens, map);
                }
            }
            _ => {
                if let (Some((ea, ta, xs)), Some((eb, tb, ys))) = (crate::types::generic_parts(pattern, &d), crate::types::generic_parts(actual, &d))
                    && ea == eb
                    && ta == tb
                {
                    for (x, y) in xs.iter().zip(&ys) {
                        self.unify(x, y, gens, map);
                    }
                }
            }
        }
    }

    /// Does `e` need the type its context gives before a generic call can
    /// learn from it (plan §23.2's rank): a literal, `None`, `[]`, or a
    /// generic item whose type its own arguments don't settle (`Stack.new()`,
    /// `Tree.Leaf`, a bare generic function, a generic call of such
    /// arguments only)?
    pub(super) fn needs_context_generic(&self, e: &ast::Expr) -> bool {
        if context_rank(e) > 0 {
            return true;
        }
        match &e.kind {
            A::Name(n) if self.lookup(n).is_none() => self.generic_fn(n, e.span).is_some(),
            A::Field(base, v) if self.lookup_type_name(base).is_some() => {
                let Some((true, eid)) = self.lookup_type_name(base) else { return false };
                let def = &self.g.enums[eid];
                !def.params.is_empty() && def.variants.iter().any(|x| x.name == v.name)
            }
            A::Call(callee, args) => {
                let all_need = args.iter().all(|a| self.needs_context_generic(a));
                let fid = match &callee.kind {
                    A::Name(n) if self.lookup(n).is_none() => self.generic_fn(n, callee.span),
                    A::Field(base, f) => match self.lookup_type_name(base) {
                        Some((is_enum, id)) => {
                            let o = if is_enum { Owner::Enum(id) } else { Owner::Struct(id) };
                            match self.g.methods.get(&(o, f.name.clone())) {
                                Some(&fid) if !self.g.funcs[fid].generics.is_empty() => Some(fid),
                                // A generic enum's variant with values.
                                None if is_enum && !self.g.enums[id].params.is_empty() => {
                                    let def = &self.g.enums[id];
                                    let Some(v) = def.variants.iter().find(|x| x.name == f.name) else { return false };
                                    let d = self.g.defs();
                                    let mut ps = Vec::new();
                                    v.fields.iter().for_each(|t| params_of(t, &d, &mut ps));
                                    return all_need || def.params.iter().any(|p| !ps.contains(p));
                                }
                                _ => None,
                            }
                        }
                        None => None,
                    },
                    _ => None,
                };
                let Some(fid) = fid else { return false };
                let sig = &self.g.funcs[fid];
                let d = self.g.defs();
                let mut ps = Vec::new();
                sig.params.iter().for_each(|t| params_of(t, &d, &mut ps));
                let mut rs = Vec::new();
                params_of(&sig.ret, &d, &mut rs);
                all_need || rs.iter().any(|p| sig.generics.contains(p) && !ps.contains(p))
            }
            A::StructLit { name, fields } => {
                let key = self.g.key(&name.name, name.span);
                let tmpl = if name.name == "Self" {
                    self.self_ty.as_ref().and_then(|t| crate::types::generic_parts(t, &self.g.defs())).filter(|g| !g.0).map(|g| g.1)
                } else {
                    self.g.struct_ids.get(key.as_ref()).copied()
                };
                tmpl.is_some_and(|s| !self.g.structs[s].params.is_empty()) && fields.iter().all(|(_, x)| self.needs_context_generic(x))
            }
            _ => false,
        }
    }

    /// The generic function named `n` (not a local), if it is one.
    fn generic_fn(&self, n: &str, span: Span) -> Option<usize> {
        let key = self.g.key(n, span);
        self.g.func_ids.get(key.as_ref()).copied().filter(|&f| !self.g.funcs[f].generics.is_empty())
    }

    /// A struct or enum named by `e` (its name, `Self`, or either with
    /// type arguments `Name.<A>`), not a local: (is an enum, its id).
    pub(super) fn lookup_type_name(&self, e: &ast::Expr) -> Option<(bool, usize)> {
        match &e.kind {
            A::TypeArgs(inner, _) => self.lookup_type_name(inner),
            // A generic `impl`'s `Self`: its template.
            A::Name(n) if n == "Self" && self.lookup(n).is_none() && self.self_ty.is_some() => {
                let (is_enum, tm, _) = crate::types::generic_parts(self.self_ty.as_ref()?, &self.g.defs())?;
                Some((is_enum, tm))
            }
            A::Name(n) if self.lookup(n).is_none() => {
                let key = self.g.key(n, e.span);
                if let Some(&s) = self.g.struct_ids.get(key.as_ref()) {
                    return Some((false, s));
                }
                self.g.enum_ids.get(key.as_ref()).map(|&id| (true, id))
            }
            _ => None,
        }
    }

    /// The type arguments written on a type's name (`Stack.<i64>`), for the
    /// template with parameters `params`, or those `Self` gives; None when
    /// there are none. Reported if they don't fit.
    pub(super) fn written_type_args(&mut self, e: &ast::Expr, params: &[ParamId], what: &str) -> Option<Option<Vec<Type>>> {
        match &e.kind {
            A::TypeArgs(_, tys) => {
                let ts = self.type_args(tys, params, what, e.span)?;
                Some(Some(ts))
            }
            A::Name(n) if n == "Self" && self.self_ty.is_some() && !params.is_empty() => {
                Some(crate::types::generic_parts(self.self_ty.as_ref().unwrap(), &self.g.defs()).map(|(_, _, args)| args))
            }
            _ => Some(None),
        }
    }

    /// Explicit type arguments `.<A, B>` for parameters `params` of `what`:
    /// resolved, as many as the parameters, each storable. None after an
    /// error (reported).
    pub(super) fn type_args(&mut self, tys: &[ast::TypeExpr], params: &[ParamId], what: &str, span: Span) -> Option<Vec<Type>> {
        let ts: Vec<Type> = tys.iter().map(|t| self.resolve_type(t)).collect();
        if params.is_empty() {
            self.diags.push(Diag::error(span, format!("{what} isn't generic, so it takes no type arguments")).help("leave out the `.<...>`"));
            return None;
        }
        if ts.len() != params.len() {
            let names: Vec<&str> = params.iter().map(|&p| self.g.params[p].name.as_str()).collect();
            self.diags.push(
                Diag::error(span, format!("{what} takes {} type argument{} (`{}`), but {} {} given", params.len(), if params.len() == 1 { "" } else { "s" }, names.join(", "), ts.len(), if ts.len() == 1 { "was" } else { "were" }))
                    .note(None, "all of them are given, or none (then they are inferred)"),
            );
            return None;
        }
        let mut ok = true;
        for (t, te) in ts.iter().zip(tys) {
            // (A read-only plain view is judged where the type arguments
            // are settled, `targs_ok`, which may admit it: milestone LT2u,
            // G1's explicit type arguments.)
            let d = self.g.defs();
            if super::plainargs::is_pva(t, &d) && !super::plainargs::pva_writable(t, &d) && !crate::types::closure_held(t, &d) {
                continue;
            }
            ok &= self.g.type_arg_ok(t, te.span, self.diags);
        }
        if !ok || ts.iter().any(Type::contains_error) {
            return None;
        }
        Some(ts)
    }

    /// The arguments of a call of function `fid` whose parameter types are
    /// `params` (all of them, or those after the receiver) and result type
    /// `ret`, written `args`, and its type arguments (plan §23.2): those
    /// known (`known`: written, or an `impl`'s from the receiver) and the
    /// rest inferred (`infer`). Each argument is fitted to its parameter's
    /// type, and the type arguments' bounds are checked. None after an
    /// error (reported).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn generic_args(&mut self, fid: usize, params: &[Type], ret: &Type, args: &[ast::Expr], known: TArgs, expected: Option<&Type>, what: &str, func: Option<(&str, &[String])>, span: Span) -> Option<(Vec<Type>, Vec<hir::Expr>)> {
        let sig = &self.g.funcs[fid];
        let gens = sig.generics.clone();
        let (decl, own) = (sig.span, self.method_own.take()); // (`own`: KF10, as `admit_next`)
        if args.len() != params.len() {
            self.args(params, args, what, Some(decl), span, func, None);
            return None;
        }
        // (Its id, given now: a plain view argument admitted at this call
        // is recorded by it, milestone LT2.)
        let cid = self.g.call_id();
        (self.admit_next, self.method_own) = (Some((fid, cid)), own);
        let r = self.infer(&gens, params, ret, args, known, expected, what, span);
        self.admit_next = None;
        self.last_call = cid;
        let (targs, xs) = r?;
        // R3′ (milestone LT2, LD240): an admitted call's whole result.
        if self.g.admitted.borrow().call(cid) {
            let rt = self.subst_all(ret, &gens, &targs);
            if !self.admitted_result_ok(cid, &rt, &crate::jlib::shown_j(what), span) {
                return None;
            }
        }
        if !self.check_bounds(fid, &targs, span) {
            return None;
        }
        let mut out = Vec::new();
        for (i, x) in xs.into_iter().enumerate() {
            let want = self.subst_all(&params[i], &gens, &targs);
            let dest = Dest::Arg { func: func.map(|(f, _)| f.to_string()), param: func.and_then(|(_, ns)| ns.get(i).cloned()), callee: None };
            out.push(self.fit(x, &want, args[i].span, &dest));
        }
        // R9 (milestone LT2, LD239): the closures an admitted call hands a
        // view of a plain view.
        if self.g.admitted.borrow().call(cid) && !self.r9_args(fid, params, &gens, &targs, args, &out) {
            return None;
        }
        Some((targs, out))
    }

    /// The type arguments of the parameters `gens` (plan §23.2, D8), from
    /// the values `args` given for values of types `params` (as many) and
    /// the type `expected` of the result, of type `ret`: those `known`, then
    /// from the arguments that don't need their context (each checked
    /// with its parameter's type when that is known), then from `expected`,
    /// then from those that do, each with its parameter's type as known so
    /// far. The arguments checked, not yet fitted. None after an error.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn infer(&mut self, gens: &[ParamId], params: &[Type], ret: &Type, args: &[ast::Expr], known: TArgs, expected: Option<&Type>, what: &str, span: Span) -> Option<(Vec<Type>, Vec<hir::Expr>)> {
        // (This call's admission context and trait method's own parameters: no call nested in its
        // arguments sees them; `settle` does, milestone LT2 and KF10.)
        let (admit, own) = (self.admit_next.take(), self.method_own.take());
        let mut map = known;
        // A generic trait's candidates (milestone I): this call's only.
        let mut hint = self.trait_hint.take();
        let lazy = self.lazy_hint.take();
        let mut lit_ambiguous: Option<Span> = None;
        // Each argument's rank (plan §23.2): 0, it has a type of its own;
        // 1, a literal's, unless its context says otherwise; 2, none
        // (`None`, `Stack.new()`, a bare generic function). The arguments
        // that need their context go after the expected type, by rank, so
        // `apply(max, 4, 5)` learns `T` from the literals first.
        // Closures come last (milestone J, plan §30.4.5): rank 3, typed
        // from their parameter's `Fn` bound once its `Args` are known.
        let rank: Vec<u8> = args
            .iter()
            .map(|a| match (self.needs_context_generic(a), context_rank(a)) {
                _ if matches!(a.kind, A::Closure(_)) => 3,
                // `box |x| ..` (milestone Y, YD32): with the closures.
                _ if matches!(&a.kind, A::BoxNew(x) if matches!(x.kind, A::Closure(_))) => 3,
                (false, _) => 0,
                (true, 0) => 2,
                (true, r) => r,
            })
            .collect();
        let mut xs: Vec<Option<hir::Expr>> = (0..args.len()).map(|_| None).collect();
        for pass in 0..3u8 {
            if pass == 1
                && let Some(e) = expected
                && map.iter().any(Option::is_none)
            {
                self.unify(ret, e, gens, &mut map);
            }
            // `Self` known from the expected type: the trait's candidates.
            if pass == 1
                && hint.is_none()
                && let (Some(t), Some(Some(st))) = (lazy, map.first())
            {
                hint = self.trait_hint_for(t, st);
            }
            // (Within pass 1, `box e` before the literals: milestone Y, YD40.)
            let mut order: Vec<usize> = (0..args.len()).filter(|i| rank[*i] == pass).collect();
            if pass == 1 {
                order.sort_by_key(|&i| !matches!(args[i].kind, A::BoxNew(_)));
            }
            for (i, a) in order.into_iter().map(|i| (i, &args[i])) {
                // An integer literal for a trait's parameter still open
                // (plan §28.3.4, the review's m2): the one integer type
                // among the candidates', else `i32` if one is, as Rust.
                if let (Some(h), Type::Param(p)) = (&hint, &params[i])
                    && let Some(j) = h.params.iter().position(|q| q == p)
                    && let Some(gi) = gens.iter().position(|g| g == p)
                    && map[gi].is_none()
                    && literal_value(a).is_some()
                {
                    let mut ints: Vec<Type> = Vec::new();
                    for c in &h.cands {
                        if let Some(t) = c.get(j).filter(|t| t.is_int())
                            && !ints.contains(t)
                        {
                            ints.push(t.clone());
                        }
                    }
                    let pick = match ints.len() {
                        1 => Some(ints[0].clone()),
                        _ if ints.contains(&Type::Int(IntTy::I32)) => Some(Type::Int(IntTy::I32)),
                        _ => None,
                    };
                    match pick {
                        Some(t) => map[gi] = Some(t),
                        // Several integer candidates, none `i32` (rule 3).
                        None if ints.len() > 1 => lit_ambiguous = Some(a.span),
                        None => {}
                    }
                }
                let x = if self.unknown_in(&params[i], gens, &map) {
                    self.expr(a, None)
                } else {
                    let want = self.subst_known(&params[i], gens, &map);
                    self.expr(a, Some(&want))
                };
                self.unify(&params[i], &x.ty, gens, &mut map);
                xs[i] = Some(x);
            }
        }
        // The closures (milestone J, plan §30.4.5): each pass types every
        // closure whose parameter types are all known by then, and learns
        // what its type and result tell, until a pass types none.
        // A closure nothing types that way is typed as any argument (its
        // parameters' types written), the first such one when a pass types
        // none, and what it tells may type the others.
        let has_closures = rank.contains(&3);
        loop {
            let mut typed = 0;
            for (i, a) in args.iter().enumerate() {
                if rank[i] != 3 || xs[i].is_some() {
                    continue;
                }
                let Some(hint) = self.closure_hint_for(&params[i], gens, &map, what) else { continue };
                self.closure_hint = Some(hint);
                let want = (!self.unknown_in(&params[i], gens, &map)).then(|| self.subst_known(&params[i], gens, &map));
                let x = self.expr(a, want.as_ref());
                self.closure_hint = None;
                self.unify(&params[i], &x.ty, gens, &mut map);
                self.learn_fn_bound(&params[i], &x.ty, gens, &mut map);
                xs[i] = Some(x);
                typed += 1;
            }
            if typed == 0 {
                let Some(i) = (0..args.len()).find(|&i| rank[i] == 3 && xs[i].is_none()) else { break };
                let want = (!self.unknown_in(&params[i], gens, &map)).then(|| self.subst_known(&params[i], gens, &map));
                let x = self.expr(&args[i], want.as_ref());
                self.unify(&params[i], &x.ty, gens, &mut map);
                self.learn_fn_bound(&params[i], &x.ty, gens, &mut map);
                xs[i] = Some(x);
            }
        }
        // A function value (or a closure's value) given for an
        // `Fn`-bounded parameter tells the bound's arguments and result
        // (milestone J): `compose(double, inc)`.
        if has_closures || gens.iter().any(|&p| self.param_fn(p).is_some()) {
            for i in 0..args.len() {
                if let Some(x) = &xs[i] {
                    let t = x.ty.clone();
                    self.learn_fn_bound(&params[i], &t, gens, &mut map);
                }
            }
        }
        // The bindings of the callee's bounds whose owner is known give
        // their parameters (milestone I, plan §28.3.4, the review's m9):
        // `I: It<Item = T>` with `I = Count` gives `T = Count.Item`.
        let mut changed = true;
        let mut rounds = 0;
        while changed && rounds < 8 && map.iter().any(Option::is_none) {
            changed = false;
            rounds += 1;
            for (gi, &p) in gens.iter().enumerate() {
                let Some(owner) = map[gi].clone() else { continue };
                for inst in self.g.params[p].insts.clone() {
                    if inst.bindings.is_empty() {
                        continue;
                    }
                    let known: Vec<(ParamId, Type)> = gens.iter().zip(&map).filter_map(|(q, a)| a.clone().map(|a| (*q, a))).collect();
                    let bare = crate::types::TraitInst { bindings: Vec::new(), ..inst.subst(&known, self.g.defs()) };
                    if bare.args.iter().any(|a| self.unknown_in(a, gens, &map)) {
                        continue;
                    }
                    for (a, pat) in &inst.bindings {
                        if !self.unknown_in(pat, gens, &map) {
                            continue;
                        }
                        if let Some(got) = crate::gtraits::project(&owner, &bare, *a, self.g.defs())
                            && !got.contains_error()
                        {
                            let before = map.iter().filter(|x| x.is_some()).count();
                            self.unify(pat, &got, gens, &mut map);
                            changed |= map.iter().filter(|x| x.is_some()).count() > before;
                        }
                    }
                }
            }
        }
        // An argument already reported (its type holds an error): the
        // parameters it would have given aren't reported again (the
        // review's n1 and N2).
        if map.iter().any(Option::is_none) && xs.iter().flatten().any(|x| x.ty.contains_error()) {
            return None;
        }
        // An argument of another generic type than its parameter's
        // (`RangeInclusive<u8>` for a `Range<T>`) is a mismatch, not a
        // parameter nothing says (the review's n1).
        if map.iter().any(Option::is_none) {
            for (i, x) in xs.iter().enumerate() {
                let Some(x) = x else { continue };
                if let (Some(want), Some(got)) = (self.generic_head(&params[i]), self.generic_head(&x.ty))
                    && want != got
                {
                    let msg = format!("mismatched types: expected {}, found {}", self.show(&params[i]), self.show(&x.ty));
                    self.diags.push(Diag::error(args[i].span, msg));
                    return None;
                }
            }
        }
        // The trait's arguments still open (plan §28.3.4 rule 2): the one
        // candidate that fits what is known fills them; several, or none,
        // can't be told apart (rule 3).
        if let (Some(h), Some(at)) = (&hint, lit_ambiguous) {
            // Only the candidates a literal could be (a number type: not
            // the identity `From<Fx> for Fx`, the tools review's T17).
            // (By the literal's kind: an integer literal is never an `f64`,
            // the verification's NIT 12.)
            let float_lit = self.g.text_of(at).is_some_and(|t| !t.starts_with("0x") && t.contains(['.', 'e', 'E']));
            let numeric = |c: &&Vec<Type>| c.iter().all(|t| if float_lit { *t == Type::F64 } else { t.is_int() });
            let mut cands: Vec<&Vec<Type>> = h.cands.iter().filter(numeric).collect();
            if cands.len() < 2 {
                cands = h.cands.iter().collect();
            }
            let list: Vec<String> = cands.iter().map(|c| format!("`{}`", c.iter().map(|t| self.show(t).to_string()).collect::<Vec<_>>().join(", "))).collect();
            let lit = self.g.text_of(at).unwrap_or_default();
            let which = if list.len() == 2 { "either" } else { "any of them" };
            self.diags.push(
                Diag::error(span, format!("can't tell which {} this is: `{}` has it for {}, and the literal `{lit}` could be {which}", h.what, h.self_shown, list.join(" and ")))
                    .help("give the value a type (`let x: i16 = ...;`), or write the trait's arguments: `Trait.<A>.f(x)`"),
            );
            return None;
        }
        if let Some(h) = &hint {
            let open: Vec<usize> = h.params.iter().filter_map(|p| gens.iter().position(|g| g == p)).filter(|&gi| map[gi].is_none()).collect();
            if !open.is_empty() {
                let fits: Vec<&Vec<Type>> = h
                    .cands
                    .iter()
                    .filter(|c| h.params.iter().enumerate().all(|(j, p)| gens.iter().position(|g| g == p).is_none_or(|gi| map[gi].as_ref().is_none_or(|k| c.get(j) == Some(k)))))
                    .collect();
                if fits.len() == 1 {
                    let c = fits[0].clone();
                    for (j, p) in h.params.iter().enumerate() {
                        if let Some(gi) = gens.iter().position(|g| g == p)
                            && map[gi].is_none()
                        {
                            map[gi] = c.get(j).cloned();
                        }
                    }
                } else if fits.len() > 1 {
                    let list: Vec<String> = fits.iter().map(|c| format!("`{}`", c.iter().map(|t| self.show(t).to_string()).collect::<Vec<_>>().join(", "))).collect();
                    let open_args: Vec<String> = args.iter().filter(|a| context_rank(a) == 0).filter_map(|a| self.g.text_of(a.span)).map(|t| format!("`{t}`")).collect();
                    let doesnt = if open_args.is_empty() { "nothing here decides".to_string() } else { format!("{}'s type doesn't decide", open_args.join(" and ")) };
                    self.diags.push(
                        Diag::error(span, format!("can't tell which {} this is: `{}` has it for {}, and {doesnt}", h.what, h.self_shown, list.join(" and ")))
                            .help("give the argument a type, or write the trait's arguments: `Trait.<A>.f(x)`"),
                    );
                    return None;
                }
            }
        }
        (self.admit_live, self.method_own) = (admit.map(|(f, c)| (f, c, None)), own);
        let targs = self.settle(gens, map, what, span);
        (self.admit_live, self.method_own) = (None, None);
        let targs = targs?;
        Some((targs, xs.into_iter().map(Option::unwrap).collect()))
    }

    /// What a closure given for a value of type `param` is told (plan
    /// §30.4.5): for a type parameter of `gens` with an `Fn`-family bound
    /// whose `Args` are known (with `map`'s types), its parameter types and
    /// its result if known; for a function type with nothing unknown, its
    /// own. None while the `Args` hold an unknown parameter.
    fn closure_hint_for(&self, param: &Type, gens: &[ParamId], map: &TArgs, what: &str) -> Option<super::closures::ClosureHint> {
        let d = self.g.defs();
        match param {
            Type::Param(p) if gens.contains(p) => {
                let (_, a) = self.param_fn(*p)?;
                if self.unknown_in(&a, gens, map) {
                    return None;
                }
                let a = self.subst_known(&a, gens, map);
                let ps = crate::types::fn_args(&a, &d)?;
                let ret = self.fn_output_pattern(*p).filter(|r| !self.unknown_in(r, gens, map)).map(|r| self.subst_known(&r, gens, map));
                // (A projection the bound doesn't bind: unknown.)
                let ret = ret.filter(|r| !matches!(r, Type::Param(q) if self.g.params[*q].proj.is_some()));
                Some(super::closures::ClosureHint { params: ps, ret, who: what.to_string() })
            }
            Type::Fn(..) if !self.unknown_in(param, gens, map) => None,
            _ if self.unknown_in(param, gens, map) => None,
            _ => None,
        }
    }

    /// What a value of type `t` given for a parameter of type `param` (a
    /// type parameter with an `Fn`-family bound) tells of the bound's
    /// arguments and result (milestone J): its parameter types are the
    /// `Args`, its result the `Output`.
    fn learn_fn_bound(&self, param: &Type, t: &Type, gens: &[ParamId], map: &mut TArgs) {
        let Type::Param(p) = param else { return };
        let Some((_, a)) = self.param_fn(*p) else { return };
        let d = self.g.defs();
        let (ps, r) = match t {
            t if crate::types::is_closure(t, &d) => {
                let (_, ps, r) = crate::types::closure_sig(t, &d).unwrap();
                (ps, r)
            }
            Type::Fn(ps, r) => (ps.clone(), (**r).clone()),
            _ => return,
        };
        if let Some(want) = crate::types::fn_args(&a, &d)
            && want.len() == ps.len()
        {
            for (w, x) in want.iter().zip(&ps) {
                self.unify(w, x, gens, map);
            }
        }
        if let Some(out) = self.fn_output_pattern(*p) {
            self.unify(&out, &r, gens, map);
        }
    }

    /// The `Output` binding of type parameter `p`'s `Fn`-family bound, as
    /// written (a type of the callee's parameters), or its projection.
    pub(super) fn fn_output_pattern(&self, p: ParamId) -> Option<Type> {
        let l = &self.g.traits.lang;
        let once = l.fn_once?;
        let pd = self.g.params.get(p)?;
        let (_, a) = self.param_fn(p)?;
        let inst = crate::types::TraitInst { trait_: once, args: vec![a], bindings: Vec::new() };
        pd.insts.iter().find(|i| i.same_trait(&inst)).and_then(|i| crate::gtraits::binding(i, 0).cloned()).or_else(|| crate::gtraits::project(&Type::Param(p), &inst, 0, self.g.defs()))
    }

    /// The type arguments found, each known and storable; or the error
    /// "can't infer" (plan §23.2 step 4).
    /// The generic type `t` is an instance of (a built-in's or the
    /// program's), if it is one: which template, to tell two apart.
    fn generic_head(&self, t: &Type) -> Option<(u8, usize)> {
        let d = self.g.defs();
        match t {
            Type::Struct(id) => {
                let s = &d.structs[*id];
                match (&s.generic, &s.inst) {
                    (Some((b, _)), _) => Some((0, *b as usize)),
                    (_, Some((tm, _))) => Some((1, *tm)),
                    _ if !s.params.is_empty() => Some((1, *id)),
                    _ => None,
                }
            }
            Type::Tagged(id) | Type::Enum(id) => {
                let e = &d.enums[*id];
                match (&e.generic, &e.inst) {
                    (Some((b, _)), _) => Some((2, *b as usize)),
                    (_, Some((tm, _))) => Some((3, *tm)),
                    _ if !e.params.is_empty() => Some((3, *id)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(super) fn settle(&mut self, gens: &[ParamId], map: TArgs, what: &str, span: Span) -> Option<Vec<Type>> {
        // (J's library's names as written, the J-b core review's NIT 1.)
        let what = &crate::jlib::shown_j(what);
        let missing: Vec<&str> = gens.iter().zip(&map).filter(|(_, a)| a.is_none()).map(|(p, _)| self.g.params[*p].name.as_str()).collect();
        if !missing.is_empty() {
            // (A trait method's own parameters only: its receiver gives the
            // others, milestone I-b.)
            let own = self.method_own.unwrap_or(0).min(gens.len());
            let all: Vec<&str> = gens[own..].iter().map(|p| self.g.params[*p].name.as_str()).collect();
            let ts = vec!["TYPE"; all.len()].join(", ");
            let list = missing.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
            let help = if self.trait_fn_as_value {
                "give the value a function type that says them (`let f: fn(...) -> ... = ...`); if it can't, as for a type only a bound's binding names, call the method in a function of your own and take that function as the value".to_string()
            } else {
                format!("give them: `.<{ts}>` after the name ({what} takes `<{}>`), or give the result a type (`let x: ... = ...`)", all.join(", "))
            };
            self.diags.push(
                Diag::error(span, format!("can't infer {list} for {what}: nothing here says which type {} for", if missing.len() == 1 { "it stands" } else { "they stand" }))
                    .note(None, "type arguments are inferred from the arguments, then from the type the context expects")
                    .help(help),
            );
            return None;
        }
        let targs: Vec<Type> = map.into_iter().map(Option::unwrap).collect();
        if !self.targs_ok(gens, &targs, span) || targs.iter().any(Type::contains_error) {
            return None;
        }
        Some(targs)
    }

    /// May the type arguments `targs` of the parameters `gens` be given at
    /// a call at `span` (U's rule, J's pending obligations)? Reported if
    /// not. Every call's type arguments are checked here: those written or
    /// inferred (`settle`), and an implicit trait call's (an operator,
    /// `[]`, `?`'s `From`: fix OP, plan §34, `implicit_call_ok`).
    pub(super) fn targs_ok(&mut self, gens: &[ParamId], targs: &[Type], span: Span) -> bool {
        let mut ok = true;
        // The call these type arguments are given at, if it may admit a
        // plain view (milestone LT2, check/plainargs.rs): only at the final
        // fallthrough, where U would refuse it (LD238).
        let live = self.admit_live.take();
        // (Klc's own generic code, LT3b: LT2u's help, collect only.)
        self.g.lib_callee.set(live.as_ref().is_some_and(|(f, ..)| {
            let at = self.g.funcs[*f].span.lo;
            self.g.mods.list.get(self.g.mods.at(at)).is_some_and(|m| m.builtin)
        }));
        let at = live.and_then(|(f, c, all)| self.admit_ctx_for(f, c, all.as_deref().unwrap_or(targs)));
        let exempt = |c: &Self, t: &Type| {
            if cfg!(debug_assertions)
                && let Some(at) = &at
                && super::plainargs::is_pva(t, &c.g.defs())
            {
                c.g.admitted.borrow_mut().exempt.insert(at.call);
            }
        };
        for (p, t) in gens.iter().zip(targs) {
            // (Milestone V-b: a view struct's own `impl`'s method, VB15.)
            if self.vs_self == Some(*p) && crate::types::view_struct(t, &self.g.defs()) {
                // `Self` only: the `impl`'s own parameters, as `Self`'s type
                // binds them, are judged as any call's (LD225, LD413): a
                // plain view among them is admitted into a library `impl` of
                // the set, and meets U's refusal anywhere else (a program's
                // `impl<T> Tr for iter.Iter<T>`). Main's view structs have
                // storable arguments: nothing here for them.
                let pvas: Vec<Type> = crate::types::generic_parts(t, &self.g.defs()).map(|(_, _, a)| a).unwrap_or_default().into_iter().filter(|a| super::plainargs::is_pva(a, &self.g.defs())).collect();
                if !pvas.is_empty() {
                    match &at {
                        Some(at) if !at.impl_args.is_empty() => ok &= self.admit_impl_args(at, span),
                        _ => {
                            for a in &pvas {
                                ok &= self.g.type_arg_ok(a, span, self.diags);
                            }
                        }
                    }
                }
                exempt(self, t);
                continue;
            }
            // (Milestone E's rules' functions: plan §35.3.4, ED25.)
            if self.rule_template && crate::check::ops::storable_arg(t, &self.g.defs()).is_err() && crate::types::closure_held(t, &self.g.defs()) {
                continue;
            }
            // A view closure for an `Fn`-bounded parameter, `()` for a
            // result: accepted if the parameter turns out call-only or
            // result-only (milestone J, check/callonly.rs).
            if crate::check::ops::storable_arg(t, &self.g.defs()).is_err() && self.pending_arg(*p, t, span) {
                // (Also V-a's, should the parameter not be call-only: plan
                // §32.4, VA1.)
                self.view_pending_j(*p, t, gens, targs, span);
                exempt(self, t);
                continue;
            }
            // A closure-held view (milestone V-a, plan §32.4.2): accepted if
            // the parameter turns out to admit views (check/viewparams.rs).
            if crate::check::ops::storable_arg(t, &self.g.defs()).is_err() && self.view_pending(*p, t, gens, targs, span) {
                continue;
            }
            // `str` elements sorted (milestone J-b, JD36: lib/slice.kl's
            // functions only, check/sorts.rs).
            // (And view-holding elements, milestone LT-S, rule 8, LD66:
            // `truncate`, `clear` and `insert` on a rule 1 `[dyn]`.)
            if (*t == Type::Str || crate::types::lts_elem(t, &self.g.defs())) && self.slice_str == Some(*p) {
                exempt(self, t);
                continue;
            }
            // A plain view admitted into klc's audited set (milestone LT2).
            if let Some(at) = &at
                && let Some(r) = self.admit_param(at, *p, t, span)
            {
                ok &= r;
                continue;
            }
            // Into a program's template (milestone LT2u, G1).
            if let Some(at) = &at
                && let Some(r) = self.admit_own(at, t, gens, targs, span)
            {
                ok &= r;
                continue;
            }
            // A function value of a program's template (milestone LT2u, G6):
            // its instance is checked (G2), its calls routed by LD36.
            if at.is_none()
                && let Some(fid) = self.fn_value_of
                && let Some(r) = self.admit_value(fid, t, gens, targs, span)
            {
                ok &= r;
                continue;
            }
            // A program's generic struct literal or enum variant (milestone
            // LT2u, G1's type sites; its instance is marked, G4).
            if at.is_none() && self.form_live.as_deref() == Some(gens) && crate::lt2u::ro_pva(t, &self.g.defs()) {
                continue;
            }
            ok &= self.g.type_arg_ok(t, span, self.diags);
        }
        self.g.lib_callee.set(false);
        ok
    }

    /// `targs_ok` for a call of `fid` the caller builds next (its
    /// `H::Call` takes the id: `take_call`), milestone LT2: an exemption
    /// that takes a plain view is recorded by it (the debug assertion).
    pub(super) fn targs_ok_at(&mut self, fid: usize, gens: &[ParamId], targs: &[Type], span: Span) -> bool {
        let cid = self.g.call_id();
        self.admit_live = Some((fid, cid, None));
        let ok = self.targs_ok(gens, targs, span);
        self.admit_live = None;
        self.last_call = cid;
        ok
    }

    /// The admission context of the call of `fid` with id `cid` and type
    /// arguments `all` (milestone LT2): a trait method's `Self` is
    /// `all[0]`, and the function its `impl` gives is resolved from it.
    fn admit_ctx_for(&self, fid: usize, cid: hir::CallId, all: &[Type]) -> Option<super::plainargs::AdmitAt> {
        let d = self.g.defs();
        let (st, resolved) = match crate::types::trait_method_of(fid, &d) {
            Some((t, mi)) => match all.first() {
                Some(st) if !crate::types::has_param(st, &d) && !st.contains_error() => (Some(st), Some(self.resolved_fn(t, mi, st))),
                st => (st, None),
            },
            None => (None, None),
        };
        let mut at = self.admit_ctx(fid, st, resolved);
        at.call = cid;
        Some(at)
    }

    /// The id for the `H::Call` of the call `generic_args` checked last
    /// (milestone LT2), or a new one.
    pub(super) fn take_call(&mut self) -> hir::CallId {
        let c = std::mem::take(&mut self.last_call);
        if c.is_some() { c } else { self.g.call_id() }
    }

    /// Do the type arguments `targs` of function `fid` have the bounds its
    /// parameters (its `impl`'s too) declare? Reported at `span` if not.
    pub(super) fn check_bounds(&mut self, fid: usize, targs: &[Type], span: Span) -> bool {
        let gens = self.g.funcs[fid].generics.clone();
        let name = crate::names::shown_msg(&self.g.funcs[fid].key);
        let mut ok = true;
        // (Bounds with arguments may name the other parameters: milestone I.)
        let map: Vec<(ParamId, Type)> = gens.iter().copied().zip(targs.iter().cloned()).collect();
        for (p, t) in gens.iter().zip(targs) {
            ok &= self.arg_bounds_in(*p, t, &name, &map, span);
        }
        // Its projection parameters' bounds (milestone I: `where I.Item:
        // Ord`), on what they are at this call.
        if ok {
            let os = self.g.os_module().is_some();
            let qs: Vec<ParamId> = {
                let mut ix = self.g.proj_roots.borrow_mut();
                for q in ix.0..self.g.params.len() {
                    // (Not a method's own copies: they are its body's
                    // alone, the third verification's MAJOR 1.)
                    if let ParamOf::Projection(root) = self.g.params[q].of
                        && self.g.params[q].copy_of.is_none()
                    {
                        ix.1.entry(root).or_default().push(q);
                    }
                }
                ix.0 = self.g.params.len();
                gens.iter().flat_map(|r| ix.1.get(r).cloned().unwrap_or_default()).collect::<std::collections::BTreeSet<_>>().into_iter().collect()
            };
            for q in qs {
                let pd = &self.g.params[q];
                if pd.written_insts.is_empty() {
                    continue;
                }
                let qt = crate::types::subst(&Type::Param(q), &map, self.g.defs());
                if qt == Type::Param(q) || qt.contains_error() {
                    continue;
                }
                for inst in pd.written_insts.clone() {
                    let inst = inst.subst(&map, self.g.defs());
                    let (r, hits) = crate::gtraits::listen_rules(|| crate::gtraits::satisfies_inst(&qt, &inst, &self.g.defs(), os));
                    if r.is_ok() {
                        hits.iter().for_each(|h| self.rule_obligation(h, span));
                    }
                    if let Err(w) = r {
                        let shown = self.show(&qt).to_string();
                        let it = self.g.inst_text(&inst, &qt);
                        let qn = self.g.params[q].name.clone();
                        let mut d = Diag::error(span, format!("`{qn}` is `{shown}` here, which isn't `{it}`, which `{name}` needs (its `where`)"));
                        if let Type::Param(qq) = qt
                            && let Some(note) = self.own_where_note(qq)
                        {
                            d = d.note(None, note);
                        }
                        let text = self.why_inst_text(&w, &qt, &inst);
                        if !text.is_empty() {
                            d = d.note(None, text);
                        }
                        self.diags.push(d);
                        return false;
                    }
                }
            }
        }
        // Its `where` assumptions on other types (milestone I, plan §28.2).
        if ok {
            let os = self.g.os_module().is_some();
            for (ty, inst) in self.g.funcs[fid].wheres.clone() {
                let ty = crate::types::subst(&ty, &map, self.g.defs());
                let inst = inst.subst(&map, self.g.defs());
                let (r, hits) = crate::gtraits::listen_rules(|| crate::gtraits::satisfies_inst(&ty, &inst, &self.g.defs(), os));
                if r.is_ok() {
                    hits.iter().for_each(|h| self.rule_obligation(h, span));
                }
                if let Err(w) = r {
                    let shown = self.show(&ty).to_string();
                    let it = self.g.inst_text(&inst, &ty);
                    let mut d = Diag::error(span, format!("`{shown}` isn't `{it}`, which `{name}` needs (its `where`)"));
                    if let Type::Param(qq) = ty
                        && let Some(note) = self.own_where_note(qq)
                    {
                        d = d.note(None, note);
                    }
                    let text = self.why_inst_text(&w, &ty, &inst);
                    if !text.is_empty() {
                        d = d.note(None, text);
                    }
                    self.diags.push(d);
                    return false;
                }
            }
        }
        ok
    }

    /// `arg_bounds` with the call's substitution `map` for the bounds'
    /// arguments (milestone I).
    pub(super) fn arg_bounds_in(&mut self, p: ParamId, t: &Type, who: &str, map: &[(ParamId, Type)], span: Span) -> bool {
        let insts = self.g.params[p].written_insts.clone();
        if insts.iter().all(|i| i.args.is_empty() && i.bindings.is_empty() && !self.g.traits.defs.get(i.trait_.0).is_some_and(|td| td.generic())) {
            // (A rule of milestone E met inside an `impl`'s bounds records
            // nothing here: a bound that never collects mustn't refuse, the
            // E verification's NIT 2; monomorphization checks every rule's
            // instance, Ef-1.)
            return self.arg_bounds(p, t, who, span);
        }
        let os = self.g.os_module().is_some();
        let pn = self.g.params[p].name.clone();
        for i in insts {
            let inst = i.subst(map, self.g.defs());
            // (A use of milestone E's `FromIterator` rules records V-a's
            // obligation here, plan §35.3.4.)
            let (r, hits) = crate::gtraits::listen_rules(|| crate::gtraits::satisfies_inst(t, &inst, &self.g.defs(), os));
            for h in &hits {
                if r.is_ok() {
                    self.rule_obligation(h, span);
                }
            }
            let Err(w) = r else { continue };
            let shown = self.show(t).to_string();
            // (An `Fn` bound with the result the parameter's bound gives.)
            let once = self.g.traits.lang.fn_once;
            let it = match self.g.params[p].insts.iter().find(|j| self.g.traits.lang.fn_kind(i.trait_).is_some() && Some(j.trait_) == once && j.args == i.args) {
                Some(j) => self.g.inst_text(&crate::types::TraitInst { bindings: j.bindings.clone(), ..i.clone() }.subst(map, self.g.defs()), t),
                None => self.g.inst_text(&inst, t),
            };
            // A closure of a weaker kind than the bound's (milestone J,
            // plan §30.4.3): what makes it so.
            if let Some(need) = self.g.traits.lang.fn_kind(inst.trait_)
                && let Some((kind, ps, _)) = crate::types::closure_sig(t, &self.g.defs())
                && kind < need
                && inst.args.first().and_then(|a| crate::types::fn_args(a, &self.g.defs())) == Some(ps)
                && let Type::Struct(sid) = t
                && let Some((c, _)) = crate::types::closure_of(*sid, &self.g.defs())
            {
                let mut d = Diag::error(span, format!("`{shown}` is `{}`, but `{who}` needs `{it}` of `{pn}`", kind.name()));
                let why = if kind == crate::types::FnKind::Once { c.captures.iter().find(|x| x.moves) } else { c.captures.iter().find(|x| x.writes) };
                if let Some(x) = why {
                    let text = match (kind, c.move_) {
                        (crate::types::FnKind::Once, _) => format!("it is `FnOnce` because it gives away `{}` here: it can be called only once", x.name),
                        (_, true) => format!("it is `FnMut` because it changes its own copy of `{}` here", x.name),
                        _ => format!("it is `FnMut` because it changes `{}` here", x.name),
                    };
                    d = d.note(Some(if kind == crate::types::FnKind::Once { x.move_at } else { x.write_at }.unwrap_or(x.used)), text);
                }
                self.diags.push(d.note(Some(self.bound_at(p, i.trait_)), "the bound is here"));
                return false;
            }
            let mut d = match &w {
                // A projection parameter isn't known to be the type (plan
                // §28.3.5): the bound passed on needs the binding.
                Why::Binding(n, Type::Param(q), want) if self.g.params[*q].proj.is_some() => {
                    let qn = self.g.params[*q].name.clone();
                    let mut d = Diag::error(span, format!("`{qn}` isn't known to be `{}`, which `{who}` needs (`{n} = {}`)", self.show(want), self.show(want)));
                    if let Type::Param(owner) = t
                        && !matches!(self.g.params[*owner].of, ParamOf::Projection(_))
                    {
                        let bi = crate::types::TraitInst { bindings: vec![], ..inst.clone() };
                        let mut with = bi.clone();
                        with.bindings = inst.bindings.clone();
                        let text = self.g.inst_text(&with, t);
                        let on = self.g.params[*owner].name.clone();
                        let (help, fix) = self.bound_fix_inst(*owner, &with);
                        let _ = bi;
                        d = d.help(format!("add `{text}` to `{on}`'s bound")).fix(help, fix);
                    }
                    self.diags.push(d.note(Some(self.bound_at(p, i.trait_)), "the bound is here"));
                    return false;
                }
                // Qualified, as a type may have several `Output`s (the
                // core review's NIT 3).
                Why::Binding(n, got, want) => {
                    let bare = self.g.inst_text(&crate::types::TraitInst { bindings: Vec::new(), ..inst.clone() }, t);
                    Diag::error(span, format!("`<{shown} as {bare}>.{n}` is `{}`, but `{who}` needs `{n} = {}`", self.show(got), self.show(want)))
                }
                _ => Diag::error(span, format!("`{shown}` isn't `{it}`, which `{who}` needs of `{pn}`")),
            };
            // `x.into()` to a type that doesn't convert from `x`'s (plan
            // §28.3.4): said as the conversion.
            let l = &self.g.traits.lang;
            if (l.into == Some(inst.trait_) || l.try_into == Some(inst.trait_))
                && let Some(target) = inst.args.first()
            {
                let tt = self.show(target).to_string();
                let (m, f) = if l.into == Some(inst.trait_) { ("into", "from") } else { ("try_into", "try_from") };
                let mut d = Diag::error(span, format!("`{tt}` doesn't convert from {}: `{m}()` is `{tt}.{f}(x)`", crate::names::a_code(&shown)));
                if super::literal_value_span(self, span) {
                    d = d.help(format!("an integer literal before `.{m}()` is an `i64`: write `{tt}.{f}(...)`, where the literal takes the type `{tt}` converts from"));
                } else {
                    d = d.help(format!("implement `From<{shown}> for {tt}`, or convert to a type `{tt}` converts from first"));
                }
                self.diags.push(d);
                return false;
            }
            // A generic trait the type has for other arguments: which.
            if let Why::NoImpl = &w
                && self.g.traits.defs[inst.trait_.0].generic()
            {
                let has: Vec<String> = self.trait_hint_for(inst.trait_, t).map(|h| h.cands.iter().map(|c| format!("`{}<{}>`", self.g.trait_name(inst.trait_), c.iter().map(|x| self.show(x).to_string()).collect::<Vec<_>>().join(", "))).collect()).unwrap_or_default();
                if !has.is_empty() {
                    self.diags.push(d.note(Some(self.bound_at(p, i.trait_)), "the bound is here").note(None, format!("`{shown}` has {}", has.join(" and "))));
                    return false;
                }
            }
            d = d.note(Some(self.bound_at(p, i.trait_)), "the bound is here");
            // (Where the prelude's `Iterator` is hidden, milestone I-b.)
            if let Some(n) = self.hidden_prelude_note(inst.trait_, span) {
                d = d.note(None, n);
            }
            if let Some(n) = self.own_where_note_ty(t) {
                d = d.note(None, n);
            }
            d = match &w {
                Why::Bound(q, qb) => {
                    let (help, fix) = self.bound_fix(*q, *qb);
                    d.help(help.clone()).fix(help, fix)
                }
                Why::BoundInst(q, bi) => {
                    let (help, fix) = self.bound_fix_inst(*q, bi);
                    d.help(help.clone()).fix(help, fix)
                }
                Why::Binding(..) => d,
                w => {
                    let text = self.why_inst_text(w, t, &inst);
                    if text.is_empty() { d } else { d.note(None, text) }
                }
            };
            self.diags.push(d);
            return false;
        }
        true
    }

    /// Where parameter `p`'s written bound on trait `t` is (KF1): in its
    /// `<...>` or a `where`, else (a bound it was given otherwise, or a
    /// method's copy of the parameter) its declaration.
    fn bound_at(&self, p: ParamId, t: crate::types::TraitId) -> Span {
        let q = self.g.params[p].copy_of.unwrap_or(p);
        self.g.bound_spans.get(&(p, t)).or_else(|| self.g.bound_spans.get(&(q, t))).copied().unwrap_or(self.g.params[p].decl)
    }

    /// The quick fix adding the bound instance `bi` to parameter `p`
    /// (milestone I): where it is declared, or a `where` predicate for a
    /// projection parameter.
    pub(super) fn bound_fix_inst(&self, p: ParamId, bi: &crate::types::TraitInst) -> (String, Vec<(Span, String)>) {
        let pd = &self.g.params[p];
        let text = self.g.inst_text(bi, &Type::Param(p));
        if matches!(pd.of, ParamOf::Projection(_)) {
            return (format!("add `where {}: {text}`", pd.name), self.bound_edits(p, &text));
        }
        (format!("add the bound: `{}: {text}`", pd.name), self.bound_edits(p, &text))
    }

    /// The edit adding the bound `text` to parameter `p` (KF16):
    /// `ParamDef::bound_edit`'s, or for a projection's a `where` on the
    /// function being checked, after its predicate on the projection or its
    /// last (none in a trait's `impl`, whose methods may not ask more than
    /// the trait's).
    pub(super) fn bound_edits(&self, p: ParamId, text: &str) -> Vec<(Span, String)> {
        let pd = &self.g.params[p];
        if !matches!(pd.of, ParamOf::Projection(_)) {
            return vec![pd.bound_edit(&self.g.traits, self.g.text_after(pd.decl.hi), text)];
        }
        let Some((body, wheres)) = &self.own_where else { return Vec::new() };
        if let Some((_, pred)) = wheres.iter().find(|(ty, _)| self.g.text_of(*ty).is_some_and(|t| t == pd.name)) {
            return vec![(Span { lo: pred.hi, hi: pred.hi }, format!(" + {text}"))];
        }
        match wheres.last() {
            Some((_, pred)) => vec![(Span { lo: pred.hi, hi: pred.hi }, format!(", {}: {text}", pd.name))],
            None => vec![(Span { lo: *body, hi: *body }, format!("where {}: {text} ", pd.name))],
        }
    }

    /// Does the type argument `t` of parameter `p` have `p`'s bounds (`who`
    /// needs them)? Reported at `span`.
    pub(super) fn arg_bounds(&mut self, p: ParamId, t: &Type, who: &str, span: Span) -> bool {
        let written = self.g.params[p].written.clone();
        let pn = self.g.params[p].name.clone();
        let os = self.g.os_module().is_some();
        for b in written {
            let Err(w) = ops::satisfies(t, b, &self.g.defs(), os) else { continue };
            let shown = self.show(t);
            let mut d = match (&w, t) {
                (Why::Bound(q, _), Type::Param(_)) => {
                    let qd = &self.g.params[*q];
                    let has = if qd.written.is_empty() { "no bounds".to_string() } else { format!("the bounds `{}`", qd.written.iter().map(|b| self.g.trait_name(*b)).collect::<Vec<_>>().join(" + ")) };
                    Diag::error(span, format!("`{shown}` isn't `{}`, which `{who}` needs: `{shown}` has {has}", self.g.trait_name(b)))
                }
                _ => Diag::error(span, format!("`{shown}` isn't `{}`, which `{who}` needs of `{pn}`", self.g.trait_name(b))),
            };
            d = d.note(Some(self.bound_at(p, b)), "the bound is here");
            if let Some(n) = self.hidden_prelude_note(b, span) {
                d = d.note(None, n);
            }
            if let Some(n) = self.own_where_note_ty(t) {
                d = d.note(None, n);
            }
            d = match &w {
                Why::Bound(q, qb) => {
                    let (help, fix) = self.bound_fix(*q, *qb);
                    let qn = &self.g.params[*q].name;
                    let d = if matches!(t, Type::Param(_)) { d } else { d.note(None, format!("`{qn}` isn't `{}`", self.g.trait_name(*qb))) };
                    d.help(help.clone()).fix(help, fix)
                }
                w => d.note(None, self.why_text(w, t, b)),
            };
            self.diags.push(d);
            return false;
        }
        true
    }

    /// `why_text` for a trait instance: a generic trait's (or one of I's)
    /// missing `impl` named with its arguments ("an `i32` has no
    /// `ops.Mul<W>`": it may have others, the core review's NIT 3).
    pub(super) fn why_inst_text(&self, w: &Why, t: &Type, inst: &crate::types::TraitInst) -> String {
        if matches!(w, Why::NoImpl) && (self.g.traits.defs[inst.trait_.0].generic() || self.g.traits.lang.is_lang(inst.trait_)) {
            return format!("{} has no `{}`", crate::names::a_code(&self.show(t).to_string()), self.g.inst_text(inst, t));
        }
        self.why_text(w, t, inst.trait_)
    }

    /// Why type `t` lacks bound `b`, in words (plan §23.8).
    pub(super) fn why_text(&self, w: &Why, t: &Type, b: Bound) -> String {
        let shown = self.show(t);
        match w {
            Why::Owns => match crate::types::moves_for_drop(t, &self.g.defs()) {
                // (Milestone W: a type that moves only for a `Drop`.)
                Some(w) => format!("{} {w}, so it moves", crate::names::a_type(&shown)),
                None => format!("{} owns memory, so it moves", crate::names::a_type(&shown)),
            },
            Why::File => "a copy would have the same file descriptor, closed twice".into(),
            Why::Drop(p) if p == t => format!("{} has a `Drop`, so it is `Clone` only by an `impl Clone` of its own: a copy of its bytes would run its `drop` twice", crate::names::a_code(&shown)),
            Why::Drop(p) => format!("it holds {}, which has a `Drop` and no `impl Clone`: a copy of its bytes would run its `drop` twice", crate::names::a_code(&self.show(p).to_string())),
            Why::View => format!("{} is a view, which `clone` doesn't copy", crate::names::a_type(&shown)),
            Why::RawSlice => "comparing it reads through a raw slice, which needs `unsafe`".into(),
            Why::Union(u) => format!("it holds the union `{u}`, which has no `==`"),
            // A closure (milestone J, plan §30.4.1).
            Why::Closure(c) if c == t => format!("{} is a closure's, which can't be compared or printed", crate::names::a_code(&shown)),
            Why::Closure(c) => format!("it holds a closure ({}), which can't be compared or printed", self.show(c)),
            Why::NotOrdered if crate::types::has_f64(t, &self.g.defs()) || crate::types::compares_f64(t, &self.g.defs()) => match b {
                Bound::Ord => "an f64 may be NaN, which isn't ordered against anything: f64 is `PartialOrd` only".into(),
                _ => "an f64 may be NaN, which isn't equal to itself: f64 is `PartialEq` only".into(),
            },
            // Its own `PartialOrd` without an `impl Ord` (milestone W's
            // review, core NIT 3).
            Why::NotOrdered if b == Bound::Ord && crate::types::user_impl_of(t, crate::types::TraitId::PartialOrd, &self.g.defs()).is_some_and(|i| !self.g.traits.impls[i].derived) => {
                format!("{} has its own `PartialOrd`, and no `impl Ord`", crate::names::a_code(&shown))
            }
            Why::NotOrdered => "`<` orders integers, f64, and strings, arrays and slices of integers".into(),
            Why::Valueless => "it holds nothing".into(),
            Why::Bound(..) => String::new(),
            Why::NoImpl => format!("{} has no `impl {}`", crate::names::a_code(&shown), self.g.trait_name(b)),
            Why::UserEq => format!("{shown} has its own `PartialEq`, so it is `Eq` only by `impl Eq for {shown} {{}}`, the program's promise"),
            Why::ImplBound(i, q, qb) => self.impl_bound_text(*i, *q, *qb, t),
            // Milestone I.
            Why::Binding(n, got, want) => format!("its `{n}` is `{}`, not `{}`", self.show(got), self.show(want)),
            Why::BoundInst(..) => String::new(),
        }
    }

    /// Parameter `q`'s written bounds as written, a generic trait's with
    /// its arguments (milestone I: `From<T>`, the core review's MINOR 3).
    pub(super) fn written_text(&self, q: ParamId) -> Vec<String> {
        let pd = &self.g.params[q];
        pd.written
            .iter()
            .enumerate()
            .map(|(k, b)| match pd.written_insts.get(k) {
                Some(i) if i.trait_ == *b && (!i.args.is_empty() || !i.bindings.is_empty()) => self.g.inst_text(i, &Type::Param(q)),
                _ => self.g.trait_name(*b),
            })
            .collect()
    }

    /// The quick fix adding bound `b` to parameter `p` where it is declared
    /// (plan §23.8): its help ("add the bound: `fn find<T: PartialEq>`")
    /// and edit.
    pub(super) fn bound_fix(&self, p: ParamId, b: Bound) -> (String, Vec<(Span, String)>) {
        let pd = &self.g.params[p];
        let bn = self.g.trait_name(b);
        // The list the parameter is in, with the bound.
        let list: Vec<String> = self
            .g
            .params
            .iter()
            .enumerate()
            .filter(|(_, q)| q.of == pd.of)
            .map(|(i, q)| {
                let mut bs: Vec<String> = self.written_text(i);
                if i == p {
                    bs.push(bn.clone());
                }
                if bs.is_empty() { q.name.clone() } else { format!("{}: {}", q.name, bs.join(" + ")) }
            })
            .collect();
        let head = match pd.of {
            ParamOf::Func(f) => format!("fn {}<{}>", crate::names::shown_msg(&self.g.funcs[f].key).rsplit('.').next().unwrap_or(""), list.join(", ")),
            ParamOf::Impl(sp) => {
                let ty = self.g.text_of(sp).unwrap_or_default();
                let names: Vec<&str> = self.g.params.iter().filter(|q| q.of == pd.of).map(|q| q.name.as_str()).collect();
                format!("impl<{}> {ty}<{}>", list.join(", "), names.join(", "))
            }
            ParamOf::Struct(_) | ParamOf::Enum(_) => format!("<{}>", list.join(", ")),
            // Milestone W.
            ParamOf::Trait(t) => format!("trait {}", self.g.trait_name(t)),
            ParamOf::TraitImpl(i) => {
                let im = &self.g.traits.impls[i];
                let names: Vec<&str> = im.params.iter().map(|&q| self.g.params[q].name.as_str()).collect();
                let _ = names;
                format!("impl<{}> {} for {}", list.join(", "), self.g.trait_name(im.trait_), self.show(&im.ty))
            }
            // Milestone I: a trait's parameter takes no bound; a projection's
            // is a `where` predicate (`where_fix`).
            ParamOf::TraitParam(t) => format!("trait {}", self.g.trait_name(t)),
            ParamOf::Projection(_) => format!("where {}: {bn}", pd.name),
        };
        (format!("add the bound: `{head}`"), self.bound_edits(p, &bn))
    }

    /// An operation on a value of a type holding a type parameter, which
    /// needs a bound the parameter lacks (plan §23.8): reported at `span`
    /// with the quick fix that adds it. `what` says the operation: "`==` on
    /// two values of type `T`".
    pub(super) fn require(&mut self, w: &Why, what: &str, span: Span) {
        let (p, needed, (help, fix)) = match w {
            // A generic trait, its arguments unknown: shown as `_`, without
            // an edit (milestone I).
            Why::Bound(p, b) if self.g.traits.defs[b.0].generic() => {
                let blanks = vec!["_"; self.g.traits.defs[b.0].params.len()].join(", ");
                let needed = format!("{}<{blanks}>", self.g.trait_name(*b));
                let help = format!("add the bound `{}: {needed}`, with its arguments", self.g.params[*p].name);
                (*p, needed, (help, Vec::new()))
            }
            Why::Bound(p, b) => (*p, self.g.trait_name(*b), self.bound_fix(*p, *b)),
            // A generic trait's bound, its arguments known (milestone I).
            Why::BoundInst(p, i) => (*p, self.g.inst_text(i, &Type::Param(*p)), self.bound_fix_inst(*p, i)),
            // A closure (milestone J, plan §30.4.1): never compared or
            // printed.
            Why::Closure(c) => {
                let verb = if what.starts_with("`==`") || what.starts_with("`!=`") || what.starts_with("`assert") { "compared" } else { "printed" };
                let c = self.show(c).to_string();
                let d = Diag::error(span, format!("{what}: a closure can't be {verb}"));
                let d = if what.contains(&c) { d } else { d.note(None, format!("it holds the closure `{c}`")) };
                self.diags.push(d);
                return;
            }
            _ => return,
        };
        let pd = &self.g.params[p];
        let n = pd.name.clone();
        let has = if pd.written.is_empty() { "with no bounds".to_string() } else { format!("with the bounds `{}`", self.written_text(p).join(" + ")) };
        let mut d = Diag::error(span, format!("{what} needs `{n}: {needed}`"))
            .note(Some(pd.span), format!("`{n}` is declared here, {has}"))
            .note(None, format!("a generic function may do with {} only what its bounds allow, so that every type its callers give works", crate::names::a_code(&n)));
        if let Some(note) = self.own_where_note(p) {
            d = d.note(None, note);
        }
        self.diags.push(d.help(help.clone()).fix(help, fix));
    }
}

impl FnChecker<'_> {
    /// A call of the generic function `id` (written `name_span`), its type
    /// arguments `explicit` or inferred (`expected`: the type the context
    /// wants of the result).
    pub(super) fn generic_fn_call(&mut self, id: usize, explicit: Option<Vec<Type>>, args: &[ast::Expr], expected: Option<&Type>, name_span: Span, span: Span) -> hir::Expr {
        let sig = &self.g.funcs[id];
        let (params, ret, names, n, decl, unsafe_) = (sig.params.clone(), sig.ret.clone(), sig.param_names.clone(), sig.generics.len(), sig.span, sig.unsafe_);
        let shown = crate::names::shown_msg(&sig.key);
        if unsafe_ {
            self.extern_needs_unsafe(&shown, name_span, decl, false, span);
        }
        let known: TArgs = explicit.map_or_else(|| vec![None; n], |ts| ts.into_iter().map(Some).collect());
        let Some((targs, vals)) = self.generic_args(id, &params, &ret, args, known, expected, &format!("`{shown}`"), Some((&shown, &names)), span) else {
            return err_expr(span);
        };
        if self.opts.linux_mmio {
            self.g.linux_calls.borrow_mut().push((self.func_id, id, name_span));
        }
        self.call_edges(id, &targs, span);
        let ty = self.subst_all(&ret, &self.g.funcs[id].generics.clone(), &targs);
        crate::ide::inst(name_span, &self.g.funcs[id].generics, &targs);
        hir::Expr { kind: H::Call(id, targs, vals, self.take_call()), ty, span }
    }

    /// The generic function `id` as a value (`max`, `max.<i64>`): its type
    /// arguments `explicit`, or inferred from the function type expected.
    pub(super) fn generic_fn_value(&mut self, id: usize, explicit: Option<Vec<Type>>, expected: Option<&Type>, span: Span) -> hir::Expr {
        let sig = &self.g.funcs[id];
        let gens = sig.generics.clone();
        let fty = Type::Fn(sig.params.clone(), Box::new(sig.ret.clone()));
        let what = format!("`{}`", crate::names::shown_msg(&sig.key));
        let mut map: TArgs = explicit.map_or_else(|| vec![None; gens.len()], |ts| ts.into_iter().map(Some).collect());
        if let Some(e) = expected {
            self.unify(&fty, e, &gens, &mut map);
        }
        // (No closure-held view for a function value: milestone V-a.)
        self.fn_value_targs = true;
        self.fn_value_of = Some(id);
        let targs = self.settle(&gens, map, &what, span);
        self.fn_value_targs = false;
        self.fn_value_of = None;
        let Some(targs) = targs else { return err_expr(span) };
        if !self.check_bounds(id, &targs, span) {
            return err_expr(span);
        }
        self.call_edges(id, &targs, span);
        crate::ide::inst(span, &gens, &targs);
        let ty = self.subst_all(&fty, &gens, &targs);
        hir::Expr { kind: H::FuncRef(id, targs), ty, span }
    }

    /// Record, for the expansive-cycle test (D11), that a call at `span`
    /// gives the parameters of function `id` the types `targs`.
    pub(super) fn call_edges(&mut self, id: usize, targs: &[Type], span: Span) {
        // `x.into()` is `U.from(x)` by rule (milestone I, plan §28.4):
        // the edges of that call too (the verification's MINOR 3).
        let l = &self.g.traits.lang;
        for (into, from) in [(l.into, l.from), (l.try_into, l.try_from)] {
            let (Some(into), Some(from)) = (into, from) else { continue };
            if self.g.traits.defs[into.0].methods.first().map(|m| m.func) == Some(id)
                && let (Some(st), Some(target)) = (targs.first(), targs.get(1))
            {
                let ffid = self.g.traits.defs[from.0].methods[0].func;
                let (st, target) = (st.clone(), target.clone());
                self.call_edges(ffid, &[target.clone(), st], span);
                self.trait_edges(from, Some(0), &target, span);
            }
        }
        let gens = self.g.funcs[id].generics.clone();
        let what = crate::names::shown_msg(&self.g.funcs[id].key);
        let d = self.g.defs();
        for (q, a) in gens.iter().zip(targs) {
            let mut ps = Vec::new();
            params_of(a, &d, &mut ps);
            for p in ps {
                self.g.expansion_edges.borrow_mut().push(crate::names::Edge { from: p, to: *q, growing: *a != Type::Param(p), span, what: what.clone(), arg: a.clone(), undecided: false, auto: false });
            }
        }
    }
}

impl FnChecker<'_> {
    /// The type arguments known for function `fid` of a generic type from
    /// the type named before it (`base`: `Stack.<i64>`, or `Self`): its
    /// `impl`'s parameters; the function's own are unknown. None after an
    /// error (reported).
    pub(super) fn impl_args_written(&mut self, fid: usize, base: &ast::Expr) -> Option<TArgs> {
        let sig = &self.g.funcs[fid];
        let (n, k) = (sig.generics.len(), sig.impl_generics);
        let impl_ps = sig.generics[..k].to_vec();
        let what = match &sig.method {
            Some(m) => format!("`{}`", self.g.owner_name(m.owner)),
            None => String::new(),
        };
        let mut known: TArgs = vec![None; n];
        if let Some(ts) = self.written_type_args(base, &impl_ps, &what)? {
            for (i, t) in ts.into_iter().enumerate().take(k) {
                known[i] = Some(t);
            }
        }
        Some(known)
    }

    /// A function as a value with some type arguments `known`, the rest
    /// inferred from the function type expected.
    pub(super) fn generic_fn_value_known(&mut self, id: usize, known: TArgs, expected: Option<&Type>, span: Span) -> hir::Expr {
        let sig = &self.g.funcs[id];
        let gens = sig.generics.clone();
        let fty = Type::Fn(sig.params.clone(), Box::new(sig.ret.clone()));
        let what = format!("`{}`", crate::names::shown_msg(&sig.key));
        let mut map = known;
        if let Some(e) = expected {
            self.unify(&fty, e, &gens, &mut map);
        }
        // (No closure-held view for a function value: milestone V-a.)
        self.fn_value_targs = true;
        self.fn_value_of = Some(id);
        let targs = self.settle(&gens, map, &what, span);
        self.fn_value_targs = false;
        self.fn_value_of = None;
        let Some(targs) = targs else { return err_expr(span) };
        if !self.check_bounds(id, &targs, span) {
            return err_expr(span);
        }
        self.call_edges(id, &targs, span);
        crate::ide::inst(span, &gens, &targs);
        let ty = self.subst_all(&fty, &gens, &targs);
        hir::Expr { kind: H::FuncRef(id, targs), ty, span }
    }

    /// `f.<A>(...)` or `x.m.<A>(...)`: a call with explicit type
    /// arguments (`inner` the callee without them, `tys` them).
    pub(super) fn call_with_type_args(&mut self, inner: &ast::Expr, tys: &[ast::TypeExpr], cspan: Span, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        let check_rest = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
            err_expr(span)
        };
        match &inner.kind {
            A::Name(n) if self.lookup(n).is_none() => {
                let key = self.g.key(n, inner.span);
                let Some(&id) = self.g.func_ids.get(key.as_ref()) else {
                    self.diags.push(Diag::error(inner.span, format!("`{n}` isn't a function, so it takes no type arguments here")).help("type arguments follow a generic function, `f.<i64>(...)`, or a generic type, `Stack.<i64>.new()`"));
                    return check_rest(self);
                };
                crate::ide::use_(inner.span, crate::ide::Def::Func(id));
                let gens = self.g.funcs[id].generics.clone();
                let what = format!("`{}`", crate::names::shown_msg(&self.g.funcs[id].key));
                let Some(ts) = self.type_args(tys, &gens, &what, cspan) else { return check_rest(self) };
                self.generic_fn_call(id, Some(ts), args, expected, inner.span, span)
            }
            // `x.m.<A>(...)`: a method's own type arguments.
            A::Field(base, name) if self.lookup_type_name(base).is_none() => {
                let b = self.expr(base, None);
                if let Some(o) = self.g.template_of(&b.ty)
                    && let Some(&fid) = self.g.methods.get(&(o, name.name.clone()))
                {
                    let sig = &self.g.funcs[fid];
                    let own = sig.generics[sig.impl_generics..].to_vec();
                    let what = format!("`{}`", crate::names::shown_msg(&sig.key));
                    let Some(ts) = self.type_args(tys, &own, &what, cspan) else { return check_rest(self) };
                    return self.method_call(b, base.span, fid, name, args, Some(ts), expected, span);
                }
                // A trait's method with parameters of its own (`it.sum.<u64>()`,
                // milestone I-b).
                let ts: Vec<Type> = tys.iter().map(|x| self.resolve_type(x)).collect();
                if ts.iter().any(Type::contains_error) {
                    return check_rest(self);
                }
                let b = match self.trait_method_call(b, base.span, name, args, Some(ts), expected, span) {
                    Ok(x) => return x,
                    Err(b) => b,
                };
                self.diags.push(Diag::error(cspan, format!("`{}` isn't a method of {}, so it takes no type arguments", name.name, self.show(&b.ty))));
                check_rest(self)
            }
            _ => {
                self.diags.push(Diag::error(cspan, "type arguments `.<...>` follow a generic function, `f.<i64>(...)`, a generic type, `Stack.<i64>.new()`, or a method, `x.m.<i64>(...)`"));
                check_rest(self)
            }
        }
    }

    /// `e.<A>` as a value: a generic function given its type arguments
    /// (`max.<i64>`).
    pub(super) fn type_args_value(&mut self, inner: &ast::Expr, tys: &[ast::TypeExpr], expected: Option<&Type>, span: Span) -> hir::Expr {
        if let A::Name(n) = &inner.kind
            && self.lookup(n).is_none()
            && let Some(&id) = self.g.func_ids.get(self.g.key(n, inner.span).as_ref())
            && !self.g.funcs[id].test
        {
            crate::ide::use_(inner.span, crate::ide::Def::Func(id));
            let gens = self.g.funcs[id].generics.clone();
            let what = format!("`{}`", crate::names::shown_msg(&self.g.funcs[id].key));
            let Some(ts) = self.type_args(tys, &gens, &what, span) else { return err_expr(span) };
            if self.g.funcs[id].is_extern() || self.g.funcs[id].unsafe_ {
                // As a non-generic one: called, not a value (KF3: this was
                // "reported there", but nothing reported it, and the
                // function ended with klc's catch-all "can't work out a
                // type here").
                if let Some(d) = super::only_called(&self.g.funcs[id], n, span) {
                    self.diags.push(d);
                }
                return err_expr(span);
            }
            crate::ide::inst(inner.span, &gens, &ts);
            return self.generic_fn_value_known(id, ts.into_iter().map(Some).collect(), expected, span);
        }
        if self.lookup_type_name(inner).is_some() {
            self.diags.push(Diag::error(span, "this is a type with its type arguments, not a value").help("name one of its functions or variants: `Stack.<i64>.new()`, `Tree.<i64>.Leaf`"));
        } else {
            // (A trait's method as a value takes none: its type arguments
            // come from the function type expected, the verification's NIT
            // 1.)
            let trait_method = matches!(&inner.kind, A::Field(b, _) if self.trait_name_expr(b).is_some());
            let mut d = Diag::error(span, "type arguments `.<...>` follow a generic function, a generic type or a method");
            if trait_method {
                d = d.note(None, "a trait's method taken as a value takes none: they come from the function type it is given (`let f: fn(Range<i64>) -> i64 = ...`)");
                self.diags.push(d);
                return err_expr(span);
            }
            self.diags.push(d);
            self.expr(inner, None);
        }
        err_expr(span)
    }
}

impl FnChecker<'_> {
    /// The id of `t` when it is an instance of (or is) the generic struct
    /// or enum `tmpl` (`is_enum`): a pattern naming the template matches
    /// it (milestone U).
    pub(super) fn instance_of(&self, t: &Type, is_enum: bool, tmpl: usize) -> Option<usize> {
        let (e, tm, _) = crate::types::generic_parts(t, &self.g.defs())?;
        if e != is_enum || tm != tmpl {
            return None;
        }
        match t {
            Type::Struct(id) | Type::Enum(id) | Type::Tagged(id) => Some(*id),
            _ => None,
        }
    }
}

/// The type parameters occurring in `t` (at any depth).
pub(super) fn params_of(t: &Type, d: &crate::types::Defs, out: &mut Vec<ParamId>) {
    match t {
        Type::Param(p) => {
            if !out.contains(p) {
                out.push(*p);
            }
        }
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => params_of(e, d, out),
        Type::Fn(ps, r) => {
            ps.iter().for_each(|x| params_of(x, d, out));
            params_of(r, d, out);
        }
        Type::Struct(id) if d.structs[*id].tuple || d.structs[*id].generic.is_some() => d.structs[*id].fields.iter().for_each(|(_, f)| params_of(f, d, out)),
        Type::Tagged(id) if d.enums[*id].generic.is_some() => d.enums[*id].generic.as_ref().unwrap().1.iter().for_each(|a| params_of(a, d, out)),
        _ => {
            if let Some((_, _, args)) = crate::types::generic_parts(t, d) {
                args.iter().for_each(|a| params_of(a, d, out));
            }
        }
    }
}

/// The expansive-cycle test (milestone U, D11; ECMA-335's finite
/// instantiation closure) over the type arguments generic code gives:
/// a cycle of the graph of type parameters with a growing edge (an
/// argument bigger than the parameter in it, `[1]T` for `T`) would need
/// ever bigger instances. Reported at the growing edge's place.
///
/// Milestone I (plan §28.3.8, §28.19, the second verification's ruling):
/// main's algorithm over the *decided* edges only. The undecided ones
/// (from a method call on a bare parameter to every `impl`'s parameters)
/// are left out: they over-approximate (the design review's p6b.kl, every
/// adapter over a composition of adapters), and growth through them, as
/// through associated types, is caught at monomorphization by the
/// recursion budget (mono.rs). The edge set is a subset of main's, so a
/// program main accepts is accepted.
///
/// Gives, per parameter, the cycle of the graph of *all* edges (and an
/// edge from a projection's owner to the projection parameter) it is in,
/// if that cycle holds a growing or a projection edge (its strongly
/// connected component's number): the recursion that may grow, whose
/// instances mono.rs's budget counts. (Before the automatic drops' edges
/// are added, `expansion_auto`, no program main accepts has one: its
/// edges are a subset of main's, which has no projections, and main's test
/// accepted them.)
pub(super) fn expansion(g: &Globals, diags: &mut Diags) -> Vec<Option<usize>> {
    use std::collections::HashMap;
    let edges = g.expansion_edges.borrow();
    let d = g.defs();
    let mut from: HashMap<ParamId, Vec<usize>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        if !e.undecided {
            from.entry(e.from).or_default().push(i);
        }
    }
    let reaches = |a: ParamId, b: ParamId| {
        let mut stack = vec![a];
        let mut seen = std::collections::HashSet::from([a]);
        while let Some(x) = stack.pop() {
            if x == b {
                return true;
            }
            for &i in from.get(&x).map_or(&[][..], Vec::as_slice) {
                if seen.insert(edges[i].to) {
                    stack.push(edges[i].to);
                }
            }
        }
        false
    };
    let mut reported: Vec<Span> = Vec::new();
    let mut seen: Vec<(ParamId, ParamId, &Type)> = Vec::new();
    for e in edges.iter() {
        if !e.growing || e.undecided || reported.contains(&e.span) || (e.auto && seen.contains(&(e.from, e.to, &e.arg))) || !reaches(e.to, e.from) {
            continue;
        }
        reported.push(e.span);
        seen.push((e.from, e.to, &e.arg));
        let q = &g.params[e.to].name;
        let arg = g.show(&e.arg);
        let mut dg = Diag::error(e.span, format!("`{}` gives `{q}` the type `{arg}` on a path that comes back to it: each instance would need a bigger one, without end", e.what))
            .note(None, "generic code is compiled once per list of type arguments (monomorphization), so the type arguments around a cycle of calls must stay the same")
            .help("keep the type arguments the same around the cycle, or make the part that changes a value");
        // A closure passed on by view each time round (milestone J, plan
        // §30.8, the verification's NIT 3): the `f: *F` form.
        if let Type::Ptr(x, View::Mut | View::Const) = &e.arg
            && let Type::Param(p) = &**x
            && g.params[*p].insts.iter().any(|i| g.traits.lang.fn_kind(i.trait_).is_some())
        {
            let pn = &g.params[*p].name;
            dg = dg.help(format!("take the closure by view in the recursive function, `f: *{pn}`, and pass `f` itself on: a helper called once with `&f` starts it"));
        }
        diags.push(dg);
    }
    // The parameters in a cycle that may grow (mono.rs's budget).
    may_grow_of(&g.params, &d, edges.iter())
}

/// Per parameter, the cycle of the graph of `edges` (and an edge from a
/// projection's owner to the projection parameter) it is in, if that
/// cycle holds a growing or a projection edge.
fn may_grow_of<'e>(params: &[crate::types::ParamDef], d: &crate::types::Defs, edges: impl Iterator<Item = &'e crate::names::Edge>) -> Vec<Option<usize>> {
    let n = params.len();
    let mut plain: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    let mut flagged: Vec<(usize, usize)> = Vec::new();
    for e in edges {
        if e.from < n && e.to < n {
            plain[e.from].push((0, e.to));
            if e.growing {
                flagged.push((e.from, e.to));
            }
        }
    }
    for (r, pd) in params.iter().enumerate() {
        if let Some((owner, _, _)) = &pd.proj {
            let mut ps = Vec::new();
            params_of(owner, d, &mut ps);
            for p in ps.into_iter().filter(|&p| p < n) {
                plain[p].push((0, r));
                flagged.push((p, r));
            }
        }
    }
    let pc = components(&plain);
    let mut grows_c = vec![false; pc.iter().copied().max().map_or(0, |m| m + 1)];
    for (a, b) in flagged {
        if pc[a] == pc[b] {
            grows_c[pc[a]] = true;
        }
    }
    (0..n).map(|p| grows_c[pc[p]].then_some(pc[p])).collect()
}

/// The automatic drops' part in the expansive-cycle test (milestone I,
/// the fourth and fifth verifications), after the drop plans: their edges
/// (`traits::auto_drop_edges`, what each body really drops) refuse
/// nothing; they take part only in `may_grow`, the cycles whose instances
/// the recursion budget counts. A growing `Drop` that is reached is then
/// stopped by the budget (main hangs on it); one never reached costs
/// nothing, as on main. (An explicit `drop(x)` keeps main's D11.)
pub(crate) fn expansion_auto(prog: &hir::Program, edges: &[crate::names::Edge], auto: &[crate::names::Edge]) -> Vec<Option<usize>> {
    let d = prog.defs();
    may_grow_of(&prog.params, &d, edges.iter().chain(auto))
}

/// The strongly connected components of a graph given by its out-edges
/// (`(label, target)`), as a component number per node (Tarjan's
/// algorithm, without recursion).
fn components(out: &[Vec<(usize, usize)>]) -> Vec<usize> {
    let n = out.len();
    let (mut index, mut low, mut comp) = (vec![usize::MAX; n], vec![0; n], vec![usize::MAX; n]);
    let (mut on_stack, mut stack) = (vec![false; n], Vec::new());
    let (mut next, mut n_comp) = (0, 0);
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        // (node, next out-edge to look at)
        let mut call: Vec<(usize, usize)> = vec![(root, 0)];
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&mut (x, ref mut k)) = call.last_mut() {
            if *k < out[x].len() {
                let y = out[x][*k].1;
                *k += 1;
                if index[y] == usize::MAX {
                    index[y] = next;
                    low[y] = next;
                    next += 1;
                    stack.push(y);
                    on_stack[y] = true;
                    call.push((y, 0));
                } else if on_stack[y] {
                    low[x] = low[x].min(index[y]);
                }
                continue;
            }
            call.pop();
            if let Some(&(parent, _)) = call.last() {
                low[parent] = low[parent].min(low[x]);
            }
            if low[x] == index[x] {
                while let Some(y) = stack.pop() {
                    on_stack[y] = false;
                    comp[y] = n_comp;
                    if y == x {
                        break;
                    }
                }
                n_comp += 1;
            }
        }
    }
    comp
}

impl FnChecker<'_> {
    /// Why a type's arguments don't meet an `impl`'s bounds (milestone W):
    /// "its `impl<T: Eq> PartialEq for Stack<T>` needs `f64: Eq`".
    pub(super) fn impl_bound_text(&self, i: usize, q: ParamId, qb: Bound, t: &Type) -> String {
        let im = &self.g.traits.impls[i];
        let d = self.g.defs();
        let args = crate::names::head_args(t, &d);
        let arg = im.params.iter().position(|&p| p == q).and_then(|k| args.get(k)).map_or_else(|| self.g.params[q].name.clone(), |a| self.show(a).to_string());
        let ps: Vec<String> = im
            .params
            .iter()
            .map(|&p| {
                let bs: Vec<String> = self.g.params[p].written.iter().map(|b| self.g.trait_name(*b)).collect();
                if bs.is_empty() { self.g.params[p].name.clone() } else { format!("{}: {}", self.g.params[p].name, bs.join(" + ")) }
            })
            .collect();
        let head = format!("impl<{}> {} for {}", ps.join(", "), self.g.trait_name(im.trait_), self.show(&im.ty));
        format!("its `{head}` needs `{arg}: {}`", self.g.trait_name(qb))
    }
}

impl FnChecker<'_> {
    /// `types::own_where_note` for projection `p` (the verification's
    /// MAJOR 1).
    pub(super) fn own_where_note(&self, p: ParamId) -> Option<String> {
        self.own_where_note_ty(&Type::Param(p))
    }

    /// The same for any type (`Bx<I.A>`: the second verification's MINOR
    /// 1), from the list check.rs made once (NIT 1).
    pub(super) fn own_where_note_ty(&self, t: &Type) -> Option<String> {
        crate::types::own_where_note(t, &self.g.defs(), &self.g.own_list)
    }
}
