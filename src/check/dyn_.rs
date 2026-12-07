//! Trait objects in the checker (milestone Y, plan §36.3–§36.8): `box e`,
//! the unsizing coercion where a `dyn` type is expected and by `as`, and
//! calls through a trait object's vtable (`H::DynCall`).

use super::*;
use crate::types::{Dispatch, DynTrait, TraitInst};

impl FnChecker<'_> {
    /// `box e` (plan §36.3.3): `e` checked (against `T` when a `box T` is
    /// expected), then put on the heap, a `box T`. `T` holds no view (a
    /// static `str` aside: YD30), and has a value.
    pub(super) fn box_new(&mut self, x: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        let hint = match expected {
            Some(Type::Ptr(t, View::Own)) => Some((**t).clone()),
            _ => None,
        };
        // A closure under `box` where a `box dyn Fn..` is expected takes its
        // signature from it (plan §36.4.4, YD26).
        let saved = self.closure_hint.take();
        if let (Some(Type::DynPtr(dt, View::Own)), A::Closure(_)) = (expected, &x.kind) {
            self.closure_hint = self.dyn_closure_hint(dt);
        }
        let mut v = self.expr(x, hint.as_ref());
        self.closure_hint = saved;
        if let Some(h) = &hint
            && !h.is_flexible()
        {
            v = self.fit(v, h, x.span, &Dest::Other);
        }
        let d = self.g.defs();
        let t = v.ty.clone();
        if t.contains_error() {
            return err_expr(span);
        }
        if matches!(t, Type::Unit | Type::Never) {
            self.diags.push(Diag::error(x.span, format!("`box` puts a value on the heap, and {} has none", self.show(&t))).note(None, "a `box` holds a value of a type with one"));
            return err_expr(span);
        }
        if t == Type::Str {
            // A static `str` only (main's storing rule for a boxed `str`).
            if !self.static_str_value(&v) {
                self.diags.push(
                    Diag::error(x.span, "a `box` keeps this str, and it views text that something else owns")
                        .note(None, "a `box str` holds only a static str (a literal or a top-level `let`)")
                        .help("box a String instead (`box format(...)`)"),
                );
                return err_expr(span);
            }
        } else if crate::types::view_like(&t, &d) && !crate::types::lts_elem(&t, &d) && !(matches!(expected, Some(Type::DynPtr(_, View::Own))) && crate::types::is_closure(&t, &d) && !crate::types::view_instance(&t, &d)) {
            // (Milestone LT2x, X2: a view closure boxed where a `box dyn` is
            // expected; the coercion decides by its position.)
            // (A `box S` of a view struct, or of another value LT-S's rule 1
            // lets an owner hold, holds views: milestone LT-S.)
            self.box_holds_view(&v, x.span, "a `box`");
            return err_expr(span);
        }
        hir::Expr { kind: H::BoxNew(Box::new(v)), ty: Type::Ptr(Box::new(t), View::Own), span }
    }

    /// The error for an owner (`what`: "a `box`", "a `box dyn Shape`") that
    /// would hold a view (YD30): the value `v`.
    fn box_holds_view(&mut self, v: &hir::Expr, span: Span, what: &str) {
        let d = self.g.defs();
        let shown = self.show(&v.ty).to_string();
        let copied = self.copied_views(&v.ty);
        // The closure's own kind and signature (`Fn() -> i64`), for the help.
        let bound = crate::types::closure_sig(&v.ty, &d)
            .map(|(k, ps, r)| {
                let ps: Vec<String> = ps.iter().map(|t| self.show(t).to_string()).collect();
                if r == Type::Unit { format!("{}({})", k.name(), ps.join(", ")) } else { format!("{}({}) -> {}", k.name(), ps.join(", "), self.show(&r)) }
            })
            .unwrap_or_else(|| "FnMut()".to_string());
        let mut x = if crate::types::is_closure(&v.ty, &d) && self.viewed_names(&v.ty).is_empty() && !copied.is_empty() {
            // It views no variable: it holds a copy of a view (the built
            // review's core NIT 1).
            let (n, t) = &copied[0];
            Diag::error(span, format!("{what} keeps this closure, and it holds `{n}`, a view ({t}), which a box can't keep"))
                .note(None, "a `box` is an owner and may go anywhere an owner goes; a view lives only in parameters, locals and temporaries")
                .help(format!("pass the closure to a generic `F: {bound}` or as a `*dyn {bound}` view, or take an owner (a `box dyn`) instead of the view"))
        } else if crate::types::is_closure(&v.ty, &d) {
            let names = self.viewed_names(&v.ty);
            let views = if names.is_empty() { "views a variable".to_string() } else { format!("views {}", names.join(", ")) };
            Diag::error(span, format!("{what} keeps this closure, and it {views}: `move` it, or keep the state in the closure"))
                .note(None, "a `box` is an owner and may go anywhere an owner goes; a closure that views a variable can't outlive it")
                .help(format!("a `move` closure keeps its own copies; or pass the closure to a generic `F: {bound}`, or as a `*dyn {bound}` view"))
        } else if crate::types::view_instance(&v.ty, &d) && { let mut cs = Vec::new(); crate::types::held_closures(&v.ty, &d, &mut cs); !cs.is_empty() } {
            // (One holding no closure, an adapter over `iter()`, milestone
            // LT2: the plain text below.)
            let names = self.viewed_names(&v.ty);
            let views = if names.is_empty() { String::new() } else { format!(" {}", names.join(", ")) };
            Diag::error(span, format!("{what} keeps this {shown}, and it holds a closure that views{views}: `move` the closure"))
                .note(None, "a `box` is an owner and may go anywhere an owner goes; an adapter holding a view closure can't outlive what it views")
        } else if what.starts_with("a `box dyn") && crate::types::lts_elem(&v.ty, &d) {
            // (Milestone LT-S: a `box S` holds views; a `box dyn` is `'static`,
            // YD3, LTSf-5.)
            Diag::error(span, format!("{what} can't hold {}: it is or holds a view", crate::names::a_code(&shown)))
                .note(None, "a `box dyn Tr` is `'static`: it may go anywhere an owner goes, so it holds no views; a `box` of the value itself, or a `*dyn Tr` view of it, may")
        } else {
            Diag::error(span, format!("{what} can't hold {}: it is or holds a view", crate::names::a_code(&shown))).note(None, "a `box` is an owner, and a view lives only in parameters, locals and temporaries")
        };
        if let Some(fix) = self.move_fix_of(v) {
            x = x.fix("make the closure `move`", vec![fix]);
        }
        self.diags.push(x);
    }

    /// The views a closure (or a value holding one) holds copies of: its
    /// fields' names and types, as "`*dyn Tr`".
    fn copied_views(&self, t: &Type) -> Vec<(String, String)> {
        let d = self.g.defs();
        let mut cs = Vec::new();
        crate::types::held_closures(t, &d, &mut cs);
        let mut out = Vec::new();
        for c in cs {
            for (n, ft) in &self.g.structs[c].fields {
                if crate::types::view_like(ft, &d) && !crate::types::is_closure(ft, &d) {
                    out.push((n.clone(), format!("`{}`", self.show(ft))));
                }
            }
        }
        out
    }

    /// The variables a view closure (or a value holding one) views, as
    /// "`total`", for the messages.
    fn viewed_names(&self, t: &Type) -> Vec<String> {
        let d = self.g.defs();
        let mut cs = Vec::new();
        crate::types::held_closures(t, &d, &mut cs);
        let mut out = Vec::new();
        for c in cs {
            if let Some(cd) = self.g.structs[c].closure.as_deref() {
                for cap in &cd.captures {
                    if matches!(cap.mode, crate::types::CaptureMode::View(_)) {
                        let n = format!("`{}`", cap.name);
                        if !out.contains(&n) {
                            out.push(n);
                        }
                    }
                }
            }
        }
        out
    }

    /// The `move` quick fix for a closure literal `v` that views a
    /// variable it could copy (J offers it where it compiles; here only
    /// for a closure written in place).
    fn move_fix_of(&self, v: &hir::Expr) -> Option<(Span, String)> {
        let Type::Struct(id) = &v.ty else { return None };
        let cd = self.g.structs.get(*id)?.closure.as_deref()?;
        if cd.move_ || cd.captures.iter().any(|c| c.of_var && c.writes) {
            return None;
        }
        Some((Span { lo: cd.span.lo, hi: cd.span.lo }, "move ".into()))
    }

    /// J's closure hint for a closure under `box` where a `box dyn F(A..)
    /// -> R` is expected (YD26): its parameter types and result.
    pub(super) fn dyn_closure_hint(&self, dt: &DynTrait) -> Option<closures::ClosureHint> {
        let l = &self.g.traits.lang;
        l.fn_kind(dt.inst.trait_)?;
        let d = self.g.defs();
        let params = dt.inst.args.first().and_then(|a| crate::types::fn_args(a, &d))?;
        let ret = crate::dynobj::closed(dt, &d).into_iter().find(|i| Some(i.trait_) == l.fn_once).and_then(|i| i.bindings.first().map(|(_, r)| r.clone()));
        Some(closures::ClosureHint { params, ret, who: format!("`{}`", self.show(&Type::DynPtr(Box::new(dt.clone()), View::Own))) })
    }

    /// The unsizing coercion of `x` to the trait object type `want` (plan
    /// §36.4), at an expected-type site or by `as`: Ok with the converted
    /// value (or an error, reported); Err(x) when `x` isn't a pointer that
    /// converts, for the caller's mismatch.
    pub(super) fn to_dyn(&mut self, x: hir::Expr, want: &Type, span: Span, dest: &Dest) -> Result<hir::Expr, hir::Expr> {
        let Type::DynPtr(dt, wv) = want else { return Err(x) };
        let (dt, wv) = ((**dt).clone(), *wv);
        // A value from an `if`, `match` or block converts where each branch
        // produces it, as `lend` lends.
        match x.kind {
            H::Block(b) if b.tail.is_some() && b.ty != Type::Never && self.dyn_source(&b.ty, wv).is_some() => {
                let mut b = b;
                let t = b.tail.take().unwrap();
                let t = match self.to_dyn(*t, want, span, dest) {
                    Ok(v) | Err(v) => v,
                };
                b.tail = Some(Box::new(t));
                b.ty = want.clone();
                return Ok(hir::Expr { kind: H::Block(b), ty: want.clone(), span: x.span });
            }
            H::If(c, then, Some(els)) if self.dyn_source(&x.ty, wv).is_some() => {
                let then = self.dyn_block(then, want, span, dest);
                let els = if els.ty == Type::Never || els.ty == *want { els } else { Box::new(self.to_dyn(*els, want, span, dest).unwrap_or_else(|v| v)) };
                return Ok(hir::Expr { kind: H::If(c, then, Some(els)), ty: want.clone(), span: x.span });
            }
            H::Match(sc, arms) if self.dyn_source(&x.ty, wv).is_some() => {
                let arms = arms
                    .into_iter()
                    .map(|a| {
                        let body = if a.body.ty == Type::Never || a.body.ty == *want { a.body } else { self.to_dyn(a.body, want, span, dest).unwrap_or_else(|v| v) };
                        hir::Arm { body, ..a }
                    })
                    .collect();
                return Ok(hir::Expr { kind: H::Match(sc, arms), ty: want.clone(), span: x.span });
            }
            kind => {
                let x = hir::Expr { kind, ..x };
                let Some(s) = self.dyn_source(&x.ty, wv) else { return Err(x) };
                Ok(self.unsize(x, s, &dt, wv, want, span, dest))
            }
        }
    }

    pub(super) fn dyn_block(&mut self, mut b: hir::Block, want: &Type, span: Span, dest: &Dest) -> hir::Block {
        if b.ty == Type::Never || b.ty == *want {
            return b;
        }
        if let Some(t) = b.tail.take() {
            let t = self.to_dyn(*t, want, span, dest).unwrap_or_else(|v| v);
            b.tail = Some(Box::new(t));
            b.ty = want.clone();
        }
        b
    }

    /// The concrete type a value of type `t` converts from to a trait
    /// object of pointer kind `wv`: `box S` (to every kind: a `*dyn` is
    /// lent), `*S` (to the views), `*const S` (to `*const dyn`, or reported
    /// for `*dyn`).
    fn dyn_source(&self, t: &Type, wv: View) -> Option<Type> {
        match t {
            Type::Ptr(s, View::Own) => Some((**s).clone()),
            // (A view of a `box dyn` is no trait object of the box: the
            // mismatch says to pass the box, NIT 9.)
            Type::Ptr(s, View::Mut | View::Const) if wv != View::Own && !matches!(**s, Type::DynPtr(..)) => Some((**s).clone()),
            _ => None,
        }
    }

    /// The trait object of dyn type `dt` (pointer kind `wv`) made from `x`,
    /// whose type points to `s`: the trait checked, then the view rule.
    #[allow(clippy::too_many_arguments)]
    fn unsize(&mut self, x: hir::Expr, s: Type, dt: &DynTrait, wv: View, want: &Type, span: Span, dest: &Dest) -> hir::Expr {
        let d = self.g.defs();
        if s.contains_error() || s.is_flexible() {
            return err_expr(span);
        }
        let shown_want = self.show(want).to_string();
        // `S` has the trait, at the dyn type's arguments and bindings.
        for inst in std::iter::once(&dt.inst).chain(dt.supers.iter()) {
            if let Err(w) = crate::gtraits::satisfies_inst(&s, inst, &d, self.g.os_module().is_some()) {
                self.not_dyn_trait(&s, inst, &w, &shown_want, span);
                return err_expr(span);
            }
        }
        // What may be behind it (§36.4.3): never a view behind a `box dyn`
        // (YD30); behind a `*dyn`, a value holding no view (view closures
        // and view instances: YD33).
        let view_like = crate::types::view_like(&s, &d) && s != Type::Str;
        // Milestone LT2x (plan §38.36.2, X2, LD582): a view struct or enum
        // (not a generic `impl`'s parameter) or a view closure may be boxed
        // into a `box dyn` at a non-`'static` position (X1): it is then a
        // holder, confined to its function (borrow.rs, X7). The coercion is
        // recorded by its operand's span.
        let holder_ok = view_like
            && wv == View::Own
            && ((crate::types::view_struct(&s, &d) && !crate::types::has_param(&s, &d)) || (crate::types::is_closure(&s, &d) && !crate::types::view_instance(&s, &d)))
            && self.boxed_view_ok(dest);
        if holder_ok {
            self.g.admitted.borrow_mut().boxed_views.insert((x.span.lo, x.span.hi));
        }
        if view_like {
            // (A view closure's `box` that `box_new` let through for this
            // coercion, refused here: main's text, at the closure, LT2x.)
            if wv == View::Own && !holder_ok
                && let H::BoxNew(inner) = &x.kind
                && crate::types::is_closure(&inner.ty, &d)
            {
                let inner = (**inner).clone();
                self.box_holds_view(&inner, inner.span, "a `box`");
                return err_expr(span);
            }
            if wv == View::Own && !holder_ok {
                let v = hir::Expr { ty: s.clone(), ..x.clone() };
                self.box_holds_view(&v, span, &format!("a `{shown_want}`"));
                return err_expr(span);
            }
            let closure = crate::types::is_closure(&s, &d) || crate::types::view_instance(&s, &d);
            // A view struct (milestone V-b, plan §37.11, VB43): not in V-b1;
            // in LT-S (rule 7, LD57, LD63), a `*dyn` or `*const dyn` of a
            // view struct or enum (not of its own `impl`'s type parameter):
            // a view whose own set is the place's loan and what the struct
            // holds (borrow.rs).
            let lts = crate::types::view_struct(&s, &d) && !crate::types::has_param(&s, &d);
            if crate::types::view_struct(&s, &d) && !lts {
                let shown = self.show(&s).to_string();
                self.diags.push(
                    Diag::error(span, format!("a `{shown}` holds views: a trait object of it isn't supported yet; call its methods directly"))
                        .note(None, "a trait object erases the type whose held loans klc tracks, so a call through it couldn't tell what the struct's views may change")
                        .help("call the methods on the struct itself, or make the function that takes the trait object generic over the struct"),
                );
                return err_expr(span);
            }
            // (LD63, LD70: each selected `impl`'s type arguments pass U, with
            // `targs_ok`'s tiers, as a direct call's would: a generic `impl`
            // was checked with storable arguments.)
            if lts {
                for inst in std::iter::once(&dt.inst).chain(dt.supers.iter()) {
                    if let Some((_, map)) = crate::gtraits::impl_for_inst(&s, inst, &d) {
                        let gens: Vec<crate::types::ParamId> = map.iter().map(|(p, _)| *p).collect();
                        let targs: Vec<Type> = map.iter().map(|(_, t)| t.clone()).collect();
                        if !gens.is_empty() && !self.targs_ok(&gens, &targs, span) {
                            return err_expr(span);
                        }
                    }
                }
            }
            // (A view instance's selected `impl` given a plain view, as an
            // adapter over `iter()`: U's refusal, milestone LT2, LD241,
            // LD415. A coercion is no admission: its vtable's instances would
            // have no record. Main's view instances hold closure-held views
            // only, whose arguments aren't plain views.)
            if !lts && closure {
                for inst in std::iter::once(&dt.inst).chain(dt.supers.iter()) {
                    if let Some((_, map)) = crate::gtraits::impl_for_inst(&s, inst, &d) {
                        for (_, t) in &map {
                            // (No borrowing iterator of klc's in it: a
                            // program's own view-struct iterator, main's
                            // text, the built review's MINOR 1.)
                            if super::plainargs::is_pva(t, &d) && crate::types::borrowing_iters(&s, &d).is_empty() && !self.g.type_arg_ok(t, span, self.diags) {
                                return err_expr(span);
                            }
                            if super::plainargs::is_pva(t, &d) && crate::check::ops::storable_arg(t, &d).is_err() {
                                // Its own text (milestone LT3b, M1, LD462):
                                // nothing here is a type parameter of the
                                // program's.
                                // (Named by the borrowing iterator it holds,
                                // `iter.Bytes` under `Enumerate<Bytes>`.)
                                // (Never silent: the first `if` takes a type
                                // holding none of klc's; this one names `t`.)
                                let b = crate::types::borrowing_iters(&s, &d).into_iter().next().unwrap_or_else(|| t.clone());
                                let (ss, bs) = (self.show(&s).to_string(), self.show(&b).to_string());
                                let head = if s == b { format!("not yet: a trait object of klc's borrowing iterator `{bs}`") } else { format!("not yet: a trait object of `{ss}`: it holds klc's borrowing iterator `{bs}`") };
                                let storable = |x: &Type| crate::check::ops::storable_arg(x, &d).is_ok();
                                let mut dg = Diag::error(span, head).note(None, "a call through a trait object runs an `impl` klc can't follow for the views it carries: klc's borrowing iterators reach klc's adapters and consumers only by direct calls (plan §38.29, LD241)");
                                match crate::types::iter_fn_help(&s, &d, &storable) {
                                    Some(h) => dg = dg.help(format!("call its methods directly (`c.next()`, `let t: i64 = c.sum();`), or {h}")),
                                    None => dg = dg.help("call its methods directly (`c.next()`, `let t: i64 = c.sum();`)"),
                                }
                                self.diags.push(dg);
                                return err_expr(span);
                            }
                        }
                    }
                }
            }
            if !lts && (!closure || crate::types::has_param(&s, &d)) {
                // (An owner holding views, milestone LT-S: rule 7 admits view
                // structs and enums only, LTSf-5.)
                let note = if crate::types::lts_owner(&s, &d) { "a trait object views a value that holds no view, a closure, an adapter holding one, or a view struct or enum; not an owner of views" } else { "a trait object views a value that holds no view, a closure, or an adapter holding one" };
                self.diags.push(Diag::error(span, format!("a `{shown_want}` can't view {}: it is or holds a view", crate::names::a_code(&self.show(&s)))).note(None, note));
                return err_expr(span);
            }
        }
        // The expansive-cycle test's edges (plan §36.9): the coercion may
        // instantiate each slotted method of `S`, as calls of them would.
        if crate::types::has_param(&s, &d) {
            for sl in crate::dynobj::slots(dt, &d) {
                self.trait_edges(sl.inst.trait_, Some(sl.mi), &s, span);
            }
        }
        match (&x.ty, wv) {
            // An owner moved in.
            (Type::Ptr(_, View::Own), View::Own) => {
                let sp = x.span;
                hir::Expr { kind: H::Unsize(Box::new(x)), ty: want.clone(), span: sp }
            }
            // An owner lent: the view of what it holds, then the object.
            (Type::Ptr(_, View::Own), v) => {
                let lent = self.lend(x, &Type::Ptr(Box::new(s.clone()), v), dest);
                hir::Expr { kind: H::Unsize(Box::new(lent)), ty: want.clone(), span }
            }
            (Type::Ptr(_, View::Const), View::Mut) => {
                let fake = Type::Ptr(Box::new(s), View::Mut);
                self.mismatch_value(span, &fake, &x, dest);
                err_expr(span)
            }
            (Type::Ptr(_, _), v) => {
                let x = hir::Expr { ty: Type::Ptr(Box::new(s), v), ..x };
                let sp = x.span;
                hir::Expr { kind: H::Unsize(Box::new(x)), ty: want.clone(), span: sp }
            }
            _ => err_expr(span),
        }
    }

    /// Is the coercion's destination a non-`'static` position (milestone
    /// LT2x, X1, X2, LD577, LD579)? A body's local (a closure's own, not a
    /// capture), a cast, a result or parameter written `+ 'a`.
    pub(super) fn boxed_view_ok(&self, dest: &Dest) -> bool {
        if self.dyn_cast {
            return true;
        }
        let regions = |f: usize| self.g.funcs.get(f).and_then(|x| x.regions.clone());
        match dest {
            Dest::Var(_, VarAt::NewLocal) => !self.let_static,
            Dest::Var(_, VarAt::Local(id)) => self.closures.last().is_none_or(|fr| *id >= fr.start),
            Dest::Return => self.closures.is_empty() && self.func_id.and_then(regions).is_some_and(|r| r.obj_ret.is_some()),
            Dest::Arg { callee: Some((f, k)), .. } => regions(*f).is_some_and(|r| r.obj.get(*k).is_some_and(|o| o.is_some())),
            Dest::Branch => self.outer_pos,
            _ => false,
        }
    }

    /// `S` lacks the trait (instance) a trait object of type `want` needs.
    fn not_dyn_trait(&mut self, s: &Type, inst: &TraitInst, w: &ops::Why, want: &str, span: Span) {
        let ss = self.show(s).to_string();
        let tn = self.g.trait_name(inst.trait_);
        // A closure of a weaker kind (J's message; Rust's E0594).
        let d = self.g.defs();
        // A closure taking other parameters (the coercion infers no type
        // parameter, YD12).
        if self.g.traits.lang.fn_kind(inst.trait_).is_some()
            && let Some((_, ps, _)) = crate::types::closure_sig(s, &d)
            && let Some(want_ps) = inst.args.first().and_then(|a| crate::types::fn_args(a, &d))
            && want_ps != ps
        {
            let list = |ts: &[Type]| ts.iter().map(|t| self.show(t).to_string()).collect::<Vec<_>>().join(", ");
            self.diags.push(
                Diag::error(span, format!("this closure takes ({}), and `{want}` calls it with ({})", list(&ps), list(&want_ps)))
                    .help("a trait object's coercion infers no type parameter: if one was inferred from another argument, write it (`f.<T>(...)`)"),
            );
            return;
        }
        if let (Some(need), Some((kind, ps, _))) = (self.g.traits.lang.fn_kind(inst.trait_), crate::types::closure_sig(s, &d))
            && kind < need
            && inst.args.first().and_then(|a| crate::types::fn_args(a, &d)).is_some_and(|a| a == ps)
            && let Type::Struct(id) = s
            && let Some(cd) = self.g.structs[*id].closure.as_deref()
        {
            let (verb, cap) = match cd.captures.iter().find(|c| c.moves) {
                Some(c) => ("moves", c),
                None => match cd.captures.iter().find(|c| c.writes) {
                    Some(c) => ("writes", c),
                    None => {
                        self.diags.push(Diag::error(span, format!("this closure is `{}`, not `{}`, which `{want}` needs", kind.name(), need.name())));
                        return;
                    }
                },
            };
            let at = if verb == "moves" { cap.move_at } else { cap.write_at };
            let mut x = Diag::error(span, format!("this closure {verb} `{}`, so it is `{}`, not `{}`, which `{want}` needs", cap.name, kind.name(), need.name()));
            if let Some(at) = at {
                x = x.note(Some(at), format!("it {verb} `{}` here", cap.name));
            }
            self.diags.push(x);
            return;
        }
        let d = match w {
            ops::Why::Binding(name, got, wanted) => Diag::error(span, format!("{}'s `{name}` is {}, and `{want}` needs {}", crate::names::a_code(&ss), self.show(got), self.show(wanted))),
            ops::Why::Bound(..) | ops::Why::BoundInst(..) => Diag::error(span, format!("`{ss}` isn't `{tn}`, which `{want}` needs")).note(None, format!("add the bound `{tn}` to `{ss}`")),
            _ => Diag::error(span, format!("`{ss}` isn't `{tn}`, which `{want}` needs")).note(None, format!("{} has no `impl {tn}`", crate::names::a_code(&ss))),
        };
        self.diags.push(d);
    }

    /// `free(b)` of a trait object (plan §36.7.3, YD16): refused, with the
    /// fix `drop(b)` for a `box dyn`.
    pub(super) fn dyn_free(&self, x: &hir::Expr, span: Span, call: Span) -> Option<Diag> {
        let Type::DynPtr(_, v) = &x.ty else { return None };
        let shown = self.show(&x.ty).to_string();
        if *v != View::Own {
            return Some(Diag::error(span, format!("cannot free a `{shown}`: it is a view of memory that something else owns")));
        }
        let text = self.g.text_of(span).unwrap_or_else(|| "b".into());
        Some(
            Diag::error(span, format!("`free` of a `{shown}` could leak what it owns: use `drop({text})`"))
                .note(None, "`free` is shallow, and what the value behind a trait object owns can't be seen here; `drop` runs its drop through the vtable, then frees the block")
                .fix(format!("write `drop({text})`"), vec![(Span { lo: call.lo, hi: call.lo + 4 }, "drop".into())]),
        )
    }

    /// `clone(b)` of a `box dyn` (plan §36.7.3): refused.
    pub(super) fn dyn_clone(&self, x: &hir::Expr, span: Span) -> Option<Diag> {
        let Type::DynPtr(dt, View::Own) = &x.ty else { return None };
        let shown = self.show(&x.ty).to_string();
        let tn = self.g.trait_name(dt.inst.trait_);
        Some(
            Diag::error(span, format!("a `{shown}` can't be cloned: the type behind it isn't known here"))
                .help(format!("give `{tn}` a method `fn clone_box(self) -> {shown}`")),
        )
    }

    /// The notes on a mismatch where a trait object is wanted (plan
    /// §36.4.1, §36.10): `box` missing (with the fix), upcasting, a
    /// `*box dyn` given for a view of the trait object.
    pub(super) fn dyn_mismatch(&self, d: Diag, span: Span, want: &Type, found: &Type) -> Diag {
        let Type::DynPtr(dt, wv) = want else { return d };
        match found {
            Type::DynPtr(other, _) if other.inst.trait_ != dt.inst.trait_ && crate::dynobj::all_traits(other.inst.trait_, &self.g.defs()).contains(&dt.inst.trait_) => {
                d.note(None, "a trait object doesn't convert to one of a supertrait (upcasting isn't in Kl yet): its supertrait's methods can be called through it")
            }
            Type::Ptr(inner, View::Mut | View::Const) if matches!(**inner, Type::DynPtr(_, View::Own)) => d.help("pass the box itself: a box is lent as a view"),
            Type::Ptr(..) | Type::DynPtr(..) | Type::Slice(..) => d,
            _ if *wv == View::Own && !found.is_flexible() => d.help("box it: `box ...`").fix("box it", vec![(Span { lo: span.lo, hi: span.lo }, "box ".into())]),
            _ => d,
        }
    }

    // ---- calls through a trait object (§36.8) --------------------------

    /// The trait object a method call's receiver of type `t` reaches: a
    /// `box dyn`, a `*dyn`, or a view of a `box dyn` (an element of a
    /// `[dyn]` of them through `for`).
    pub(super) fn dyn_receiver(t: &Type) -> Option<&DynTrait> {
        match t {
            Type::DynPtr(dt, _) => Some(dt),
            Type::Ptr(inner, View::Mut | View::Const) => match &**inner {
                Type::DynPtr(dt, View::Own) => Some(dt),
                _ => None,
            },
            _ => None,
        }
    }

    /// `b.m(args)` through a trait object (plan §36.8.1): Err(b) when the
    /// trait object's trait (and supertraits) has no method `m`.
    pub(super) fn dyn_method_call(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> Result<hir::Expr, hir::Expr> {
        let Some(dt) = Self::dyn_receiver(&b.ty).cloned() else { return Err(b) };
        let d = self.g.defs();
        // A `box dyn Iterator` is an `Iterator` itself (plan §36.8.4,
        // YD17): its methods are the box's, found before the dyn trait's
        // (its `next` dispatches through the vtable at monomorphization).
        if let (Type::DynPtr(_, View::Own), Some(it)) = (&b.ty, self.g.traits.lang.iterator)
            && crate::dynobj::has_trait(&dt, it, &d)
            && self.g.traits.defs[it.0].methods.iter().any(|m| m.name == name.name)
        {
            return Err(b);
        }
        let cands = crate::dynobj::methods_named(&dt, &name.name, &d);
        match cands.len() {
            0 => Err(b),
            1 => {
                let (inst, mi) = cands.into_iter().next().unwrap();
                Ok(self.dyn_call(b, bspan, &dt, &inst, mi, name, args, span))
            }
            _ => {
                let names: Vec<String> = cands.iter().map(|(i, _)| format!("`{}`", self.g.g_inst_text(i))).collect();
                let tn = self.g.trait_name(cands[0].0.trait_);
                self.diags.push(
                    Diag::error(name.span, format!("`{}` is a method of {} for this trait object: say which", name.name, names.join(" and ")))
                        .help(format!("call it as `{tn}.{}(...)`, with the trait's arguments if it has them (`{tn}.<A>.{}(...)`)", name.name, name.name)),
                );
                for a in args {
                    self.expr(a, None);
                }
                Ok(err_expr(span))
            }
        }
    }

    /// `Tr.m(d, args)` (plan §36.8.1, YD21) when `d`, a local, is a trait
    /// object having `Tr` (at the arguments written, if any): the call
    /// through its vtable. None for any other call.
    pub(super) fn dyn_path_call(&mut self, t: crate::types::TraitId, targs: Option<&[Type]>, mi: usize, name: &ast::Ident, args: &[ast::Expr], span: Span) -> Option<hir::Expr> {
        let first = args.first()?;
        let A::Name(n) = &first.kind else { return None };
        let id = self.lookup(n)?;
        let dt = Self::dyn_receiver(&self.locals[id].ty)?.clone();
        let d = self.g.defs();
        let cands: Vec<TraitInst> = crate::dynobj::closed(&dt, &d).into_iter().filter(|i| i.trait_ == t && targs.is_none_or(|a| a == i.args.as_slice())).collect();
        let inst = match &cands[..] {
            [one] => one.clone(),
            [] => return None,
            _ => {
                self.diags.push(Diag::error(name.span, format!("`{}` has several instances of `{}` here: write its arguments (`{}.<A>.{}(...)`)", self.show(&self.locals[id].ty), self.g.trait_name(t), self.g.trait_name(t), name.name)));
                for a in args {
                    self.expr(a, None);
                }
                return Some(err_expr(span));
            }
        };
        let b = self.expr(first, None);
        Some(self.dyn_call(b, first.span, &dt, &inst, mi, name, &args[1..], span))
    }

    /// The call of method `mi` of trait instance `inst` through the trait
    /// object `b` (dyn type `dt`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dyn_call(&mut self, b: hir::Expr, bspan: Span, dt: &DynTrait, inst: &TraitInst, mi: usize, name: &ast::Ident, args: &[ast::Expr], span: Span) -> hir::Expr {
        let d = self.g.defs();
        let td = &self.g.traits.defs[inst.trait_.0];
        let m = td.methods[mi].clone();
        let tname = self.g.trait_name(inst.trait_);
        let obj = self.show(&Type::Erased(Box::new(dt.clone()))).to_string();
        crate::ide::use_(name.span, crate::ide::Def::Func(m.func));
        let check_rest = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
            err_expr(span)
        };
        if !m.dispatch.slot() {
            let sig = &self.g.funcs[m.func];
            self.diags.push(
                Diag::error(name.span, format!("`{}` can't be called through a `{obj}`: {}", m.name, crate::dynobj::not_dispatchable(m.dispatch)))
                    .note(Some(sig.span), "declared here")
                    .help(format!("call it on the concrete type, or give `{tname}` a method that does it (one that takes `self`)")),
            );
            return check_rest(self);
        }
        let slots = crate::dynobj::slots(dt, &d);
        let Some(slot) = slots.iter().position(|s| s.inst.same_trait(inst) && s.mi == mi) else {
            self.diags.push(Diag::error(name.span, format!("klc bug: no slot for `{}` in `{obj}`", m.name)));
            return check_rest(self);
        };
        let sig = &self.g.funcs[m.func];
        let map = crate::dynobj::slot_map(dt, inst, &d);
        let params: Vec<Type> = sig.params[1..].iter().map(|p| crate::types::subst(p, &map, d)).collect();
        let ret = crate::types::subst(&sig.ret, &map, d);
        let names: Vec<String> = sig.param_names.get(1..).map(|x| x.to_vec()).unwrap_or_default();
        let shown = format!("{tname}.{}", m.name);
        let Some(recv) = self.dyn_recv(b, bspan, dt, m.dispatch, &shown, &m.name) else { return check_rest(self) };
        let what = format!("the method `{shown}`");
        let Some(rest) = self.args(&params, args, &what, Some(self.g.funcs[m.func].span), span, Some((&shown, &names)), None) else {
            return err_expr(span);
        };
        let mut vals = vec![recv];
        vals.extend(rest);
        hir::Expr { kind: H::DynCall(m.func, slot, vals, self.g.call_id()), ty: ret, span }
    }

    /// The receiver of a call through a trait object (plan §36.8.2): a
    /// read-only or writable view of it (a `box dyn` lent, as a `box S`
    /// is), or for `self: Self` the `box dyn` itself, moved.
    fn dyn_recv(&mut self, b: hir::Expr, bspan: Span, dt: &DynTrait, k: Dispatch, shown: &str, mname: &str) -> Option<hir::Expr> {
        let cview = Type::DynPtr(Box::new(dt.clone()), View::Const);
        let mview = Type::DynPtr(Box::new(dt.clone()), View::Mut);
        // A view of a box: the box it points to, as `*r`.
        let b = match &b.ty {
            Type::Ptr(inner, _) if matches!(**inner, Type::DynPtr(_, View::Own)) => {
                if k == Dispatch::Value {
                    self.diags.push(
                        Diag::error(bspan, format!("`{mname}` takes the value, and this is a view of a `{}`: the box can't be moved out of it", self.show(inner)))
                            .help("take it out first (`take(p)`), and call the method on the box"),
                    );
                    return None;
                }
                let ty = (**inner).clone();
                hir::Expr { kind: H::Deref(Box::new(b)), ty, span: bspan }
            }
            _ => b,
        };
        match (&b.ty, k) {
            (Type::DynPtr(_, View::Own), Dispatch::Value) => Some(b),
            (Type::DynPtr(_, View::Own), Dispatch::Ref) => Some(self.lend(b, &cview, &Dest::Other)),
            (Type::DynPtr(_, View::Own), _) => {
                let lent = self.lend(b.clone(), &cview, &Dest::Other);
                if matches!(self.place_access(&b), Access::Write) {
                    Some(hir::Expr { ty: mview, ..lent })
                } else {
                    self.recv_read_only(&lent, bspan, shown);
                    None
                }
            }
            (Type::DynPtr(_, _), Dispatch::Value) => {
                let ty = self.show(&b.ty).to_string();
                self.diags.push(
                    Diag::error(bspan, format!("`{mname}` takes the value, and a view can't give it: call it on the `box dyn`"))
                        .note(None, format!("this is a `{ty}`; a method taking `self: Self` moves the value out of its box, which only the box's owner can do")),
                );
                None
            }
            (Type::DynPtr(_, _), Dispatch::Ref) => Some(hir::Expr { ty: cview, ..b }),
            (Type::DynPtr(_, View::Mut), _) => Some(b),
            (Type::DynPtr(..), _) => {
                let ty = self.show(&b.ty).to_string();
                let mut d = Diag::error(bspan, format!("`{mname}` takes `var self`, but this is a read-only `{ty}`"));
                if let H::Local(id) = &b.kind {
                    d = Diag::error(bspan, format!("`{mname}` takes `var self`, but `{}` is a read-only `{ty}`", self.locals[*id].name));
                }
                self.diags.push(d.help("take a `*dyn` (a writable view) where this one comes from"));
                None
            }
            _ => None,
        }
    }
}

impl crate::names::Globals {
    /// A trait instance as messages show it (`Sink<i64>`).
    pub(super) fn g_inst_text(&self, i: &TraitInst) -> String {
        let n = self.trait_name(i.trait_);
        if i.args.is_empty() {
            return n;
        }
        format!("{n}<{}>", i.args.iter().map(|a| self.show(a).to_string()).collect::<Vec<_>>().join(", "))
    }
}
