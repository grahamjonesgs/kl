//! Ownership checks on the typed tree (KL_LANGUAGE_PLAN.md, milestone D).
//!
//! - Static strings: a `str` stored anywhere but a local variable (a
//!   field, an element, a global, the target of a `*str`) must be static:
//!   a literal, a constant, or a str read from another such place, so it
//!   can never outlive the bytes it views.

use crate::diag::{Diag, Diags, Span};
use crate::hir::{self, ExprKind as H, Func, Program, Stmt};
use crate::types::Type;

pub fn check(prog: &Program, diags: &mut Diags) {
    // A C function (`extern fn`) has no body to check.
    for (id, f) in prog.funcs.iter().enumerate().filter(|(_, f)| !f.bodiless()) {
        StaticStrs::new(prog, f, id).run(diags);
    }
}

/// `check` of the functions `ids` only (milestone U: the instances), for
/// mono.rs's debug recheck (milestone LT3b, G, LD472): a `str` that klc's
/// owning iterators give (`IntoIter<str>`'s and `BoxIter<str>`'s `next`
/// and `next_back`) is static, an element of the `[dyn]str` or `box
/// []str` the program gave by value (E3′). Release builds never run it.
pub fn recheck_funcs(prog: &Program, ids: &[usize], diags: &mut Diags) {
    for &id in ids {
        StaticStrs::with_mode(prog, &prog.funcs[id], id, true).run(diags);
    }
}

/// Is function `f` (an instance) `next` or `next_back` of klc's owning
/// iterators (milestone LT3b, G)?
fn owning_iter_next(prog: &Program, f: usize) -> bool {
    let fd = &prog.funcs[f];
    // (By its name and its receiver's type: an `impl`'s functions are
    // keyed `impl#N::next`.)
    if !(fd.name.ends_with("::next") || fd.name.ends_with("::next_back")) {
        return false;
    }
    let Some(recv) = fd.params.first().and_then(|&p| fd.locals.get(p)) else { return false };
    let d = prog.defs();
    let target = match &recv.ty {
        Type::Ptr(x, _) => (**x).clone(),
        t => t.clone(),
    };
    crate::types::template_name(&target, &d).is_some_and(|n| n == "$iter.IntoIter" || n == "$iter.BoxIter")
}

// ---- static strings --------------------------------------------------------

/// The static-string rule for one function. A `str` local is static when
/// every value it is given is (worked out for the whole function at once,
/// not per program point); a parameter never is.
struct StaticStrs<'a> {
    prog: &'a Program,
    f: &'a Func,
    /// For each local: may it hold a str that isn't static?
    dynamic: Vec<bool>,
    /// Why, for those that may (the first value found that isn't static).
    whys: Vec<Option<String>>,
    /// Locals a `match` binds to the whole value it matches (milestone Q:
    /// a str can be matched), with that value: as a `let`.
    whole: Vec<(usize, &'a hir::Expr)>,
    /// Its R9 parameters, if it is an admitted closure's body (milestone
    /// LT2, LD232): a str read through one is never static.
    r9: &'a [usize],
    /// mono.rs's debug recheck (milestone LT3b, G): `recheck_funcs`.
    recheck: bool,
    /// Milestone LT1+ (plan §38.35 F9, LD519, LD543): this function's F8
    /// locals and parameters (check/f8walk.rs).
    f8: std::collections::BTreeSet<usize>,
}

/// Why a str value isn't static, for messages: what it views, and where
/// that is declared.
struct Why {
    what: String,
    at: Option<Span>,
}

impl<'a> StaticStrs<'a> {
    fn new(prog: &'a Program, f: &'a Func, id: usize) -> Self {
        Self::with_mode(prog, f, id, false)
    }

    /// `recheck`: mono.rs's debug recheck (milestone LT3b, G).
    fn with_mode(prog: &'a Program, f: &'a Func, id: usize, recheck: bool) -> Self {
        // (A `str<'static>` parameter is static, milestone LT1, LD32: its
        // callers give it only static text, LD31.)
        let regions = prog.regions_of(f);
        let dynamic = f.locals.iter().enumerate().map(|(id, l)| l.param && l.ty == Type::Str && !regions.zip(f.params.iter().position(|&p| p == id)).is_some_and(|(r, k)| r.all_static(k, false))).collect();
        let f8 = prog.f8_locals.get(&id).cloned().unwrap_or_default();
        let mut me = StaticStrs { prog, f, dynamic, whys: vec![None; f.locals.len()], whole: Vec::new(), r9: prog.admitted.r9(id), recheck, f8 };
        // (Milestone LT1+, F9: a `str` local whose address an F8 form takes
        // isn't static: what is stored through the view isn't checked here,
        // LD543.)
        if prog.f8 {
            walk_block(
                &f.body,
                &mut |e| {
                    if let H::AddrOf(x) = &e.kind
                        && prog.f8_forms.contains(&(e.span.lo, e.span.hi))
                        && let H::Local(id) = crate::borrow::strip(x).kind
                        && f.locals[id].ty == Type::Str
                    {
                        me.dynamic[id] = true;
                        me.whys[id] = Some(format!("what is stored through `&{}`", f.locals[id].name));
                    }
                },
                &mut |_| {},
            );
        }
        // A str bound by a `match` (at any depth, milestone Q) is static
        // only when it was read from storage: a str field of a struct or
        // of the program's enum. Through an `Option`, `Result` or tuple (a
        // local value, not storage: the str it holds may be any, a
        // parameter's or a String's), or a String's text bound as a str
        // (through a view), it isn't. One bound to the whole value is as a
        // `let` of it.
        walk_block(
            &f.body,
            &mut |e| {
                if let H::Match(s, arms) = &e.kind {
                    // (The debug recheck: what klc's owning iterators give
                    // is static, LT3b's G.)
                    if recheck && matches!(&s.kind, H::Call(g, ..) if owning_iter_next(prog, *g)) {
                        return;
                    }
                    for a in arms {
                        for p in &a.pats {
                            let mut out = Vec::new();
                            str_binds(prog, p, &s.ty, None, &mut out);
                            for (id, why) in out {
                                if f.locals[id].ty != Type::Str {
                                    continue;
                                }
                                match why {
                                    Some(Some(w)) => {
                                        me.dynamic[id] = true;
                                        me.whys[id] = Some(w);
                                    }
                                    Some(None) => {}
                                    None => me.whole.push((id, &**s)),
                                }
                            }
                        }
                    }
                }
            },
            &mut |_| {},
        );
        me
    }

    fn run(mut self, diags: &mut Diags) {
        // The locals given a value that isn't static, until nothing changes.
        loop {
            let mut sets: Vec<(usize, &hir::Expr)> = self.whole.clone();
            walk_block(&self.f.body, &mut |_| {}, &mut |s| {
                if let Stmt::Let(id, x) = s {
                    sets.push((*id, x));
                }
                if let Stmt::Assign(p, x, _) = s
                    && let H::Local(id) = p.kind
                {
                    sets.push((id, x));
                }
            });
            let mut changed = false;
            for (id, x) in sets {
                if self.f.locals[id].ty == Type::Str
                    && !self.dynamic[id]
                    && let Some(w) = self.why(x)
                {
                    self.dynamic[id] = true;
                    // The text it views, not the locals it came through.
                    let base = w.what.split(" (through").next().unwrap_or(&w.what).to_string();
                    self.whys[id] = Some(base);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut errs = Vec::new();
        walk_block(&self.f.body, &mut |e| self.stores_in(e, &mut errs), &mut |_| {});
        walk_block(&self.f.body, &mut |_| {}, &mut |s| {
            // (A tuple's element isn't storage, milestone Q: the tuple is a
            // local value, and the str it holds is never static.)
            // (Nor a view struct's field, milestone V-b: borrow.rs checks
            // what a view struct's fields take, §37.5.)
            if let Stmt::Assign(p, x, _) = s
                && !matches!(p.kind, H::Local(_))
                && !self.through_f8(p)
                && p.ty == Type::Str
                && !matches!(&p.kind, H::Field(b, _) if crate::types::is_tuple(&b.ty, &self.prog.defs()) || crate::types::view_struct(&b.ty, &self.prog.defs()))
            {
                errs.push((x, self.place_name(p)));
            }
        });
        errs.sort_by_key(|(x, _)| x.span.lo);
        for (x, dest) in errs {
            if let Some(w) = self.why(x) {
                let mut d = Diag::error(x.span, format!("can't store this str in {dest}: it views {}, which may not live as long", w.what));
                if let Some(at) = w.at {
                    d = d.note(Some(at), "declared here");
                }
                let d = d.note(
                    None,
                    "a str kept in a field, an element or a global must be static: a string literal, a constant, or a str read from another such place; to keep other text, use a String (it owns its bytes)",
                );
                // A field of a struct or enum the program declares (milestone
                // V-b, VB26): marked, it could hold views.
                let d = match mark_target(self.prog, &dest) {
                    Some((kw, name)) if name.contains('<') => d.help(format!("to hold views, mark the {kw}: `{kw} {name} {{ .. }}`")),
                    Some((kw, name)) => d.help(format!("to hold views, mark the {kw}: `{kw} {name}<'a> {{ .. }}`")),
                    None => d,
                };
                diags.push(d);
            }
        }
    }

    /// The str values `e` stores somewhere other than a local, and where.
    fn stores_in(&self, e: &'a hir::Expr, out: &mut Vec<(&'a hir::Expr, String)>) {
        let defs = self.prog.defs();
        match &e.kind {
            H::StructLit(fs) => {
                let Type::Struct(id) = e.ty else { return };
                let def = &defs.structs[id];
                // A tuple isn't storage either (milestone Q): one holding a
                // str is a view, kept only in locals. Nor is a closure that
                // holds a view (milestone J); one that doesn't holds static
                // strings only (checked here).
                // Nor a view instance (milestone V-a, plan §32.8.3).
                // Nor a view struct (milestone V-b, plan §37.7.1): it lives
                // where views live, and its `str` fields may view any text.
                if def.tuple || (crate::types::is_closure(&e.ty, &defs) && crate::types::view_like(&e.ty, &defs)) || crate::types::view_instance(&e.ty, &defs) || crate::types::view_struct(&e.ty, &defs) {
                    return;
                }
                for (i, x) in fs {
                    if x.ty == Type::Str {
                        out.push((x, format!("the field `{}.{}`", def.name, def.fields[*i].0)));
                    }
                }
            }
            H::ArrayLit(xs) => {
                for x in xs.iter().filter(|x| x.ty == Type::Str) {
                    out.push((x, "an array's element".into()));
                }
            }
            H::ArrayRepeat(x, _) if x.ty == Type::Str => out.push((x, "an array's elements".into())),
            // An `Option` or `Result` isn't storage: it holds a str only as
            // a local value (it can't be stored when it does, milestone O).
            H::Variant(eid, _, _) if defs.enums[*eid].generic.is_some() => {}
            // Nor a view enum's payload (milestone V-b).
            H::Variant(eid, _, _) if defs.enums[*eid].views => {}
            H::Variant(eid, vi, xs) => {
                let def = &defs.enums[*eid];
                for x in xs.iter().filter(|x| x.ty == Type::Str) {
                    out.push((x, format!("a value of `{}.{}`", def.name, def.variants[*vi].name)));
                }
            }
            // A `str` given at a `'static` position of a signature
            // (milestone LT1, LD31): own.rs's judgement.
            H::Call(f, _, args, _) if let Some(r) = self.prog.regions_of(&self.prog.funcs[*f]) => {
                let fd = &self.prog.funcs[*f];
                for (k, x) in args.iter().enumerate() {
                    if x.ty == Type::Str && r.static_own(k) && fd.params.get(k).is_some_and(|&p| fd.locals[p].ty == Type::Str) {
                        out.push((x, format!("`{}`'s `'static` parameter `{}`", self.prog.msg_name(*f), fd.locals[fd.params[k]].name)));
                    }
                }
            }
            H::Append(p, xs) if matches!(&p.ty, Type::Ptr(t, _) if matches!(&**t, Type::Dyn(e) if **e == Type::Str)) => {
                for x in xs {
                    out.push((x, "a [dyn]str array".into()));
                }
            }
            _ => {}
        }
    }

    /// A place's description: "the field `P.name`".
    fn place_name(&self, p: &hir::Expr) -> String {
        match &p.kind {
            H::Field(b, i) => match &b.ty {
                Type::Struct(id) => {
                    let def = &self.prog.structs[*id];
                    format!("the field `{}.{}`", def.name, def.fields[*i].0)
                }
                _ => "this field".into(),
            },
            H::Index(..) => "an element".into(),
            H::Global(g) => format!("the top-level variable `{}`", crate::names::shown(&self.prog.globals[*g].name)),
            _ => "what the pointer points to".into(),
        }
    }

    /// None if the str value `e` is static; else what it may view.
    fn why(&self, e: &hir::Expr) -> Option<Why> {
        let local = |id: usize| {
            let l = &self.f.locals[id];
            let what = match &self.whys[id] {
                _ if l.param => format!("`{}`, a parameter's text", l.name),
                Some(w) => format!("{w} (through `{}`)", l.name),
                None => format!("what `{}` holds", l.name),
            };
            Some(Why { what, at: Some(l.span) })
        };
        // A str read through an R9 parameter (milestone LT2, LD232): what
        // an item of klc's iterator views, never static.
        if !self.r9.is_empty()
            && let Some(p) = crate::check::plainargs::r9_root(e, self.r9)
        {
            return Some(Why { what: format!("what `{}` views (an item of klc's iterator)", self.f.locals[p].name), at: Some(self.f.locals[p].span) });
        }
        // (Milestone LT1+, F9: a str read through an F8 view, never static.)
        if self.through_f8(e) {
            let at = match &crate::borrow::strip(e).kind {
                H::Deref(q) => match &crate::borrow::strip(q).kind {
                    H::Local(id) => Some(self.f.locals[*id].span),
                    _ => None,
                },
                _ => None,
            };
            return Some(Why { what: "text read through a view of a variable (an F8 view)".to_string(), at });
        }
        match &e.kind {
            _ if e.ty.is_flexible() => None,
            H::Local(id) if self.dynamic[*id] => local(*id),
            H::Slice(b, ..) => match &b.ty {
                Type::Str => self.why(b),
                Type::String => Some(Why { what: "a String's bytes".into(), at: None }),
                _ => None,
            },
            H::Block(b) => b.tail.as_ref().and_then(|t| self.why(t)),
            // A str a tuple holds (milestone Q): a local value, which may
            // hold any str.
            // A str a closure copied (milestone J, the review's B2): a
            // static one stays static; any other is a parameter's or a
            // local's text, which may not live as long.
            H::Field(b, i) if crate::types::is_closure(&b.ty, &self.prog.defs()) => match &b.ty {
                Type::Struct(id) => crate::types::closure_of(*id, &self.prog.defs()).and_then(|(c, _)| c.captures.get(*i).filter(|x| x.mode != crate::types::CaptureMode::StaticStr).map(|x| Why { what: format!("`{}`, a str the closure copied", x.name), at: Some(x.decl) })),
                _ => None,
            },
            // A str a view struct holds (milestone V-b, plan §37.7.1): not
            // static, directly or through a view.
            H::Field(b, _) if crate::types::view_struct(&b.ty, &self.prog.defs()) => {
                let holder = match &crate::borrow::strip(b).kind {
                    H::Local(id) => format!("`{}`", self.f.locals[*id].name),
                    H::Deref(p) => match &crate::borrow::strip(p).kind {
                        H::Local(id) => format!("`{}`", self.f.locals[*id].name),
                        _ => format!("the `{}`", crate::types::TypeDisplay { ty: &b.ty, defs: self.prog.defs() }),
                    },
                    _ => format!("the `{}`", crate::types::TypeDisplay { ty: &b.ty, defs: self.prog.defs() }),
                };
                Some(Why { what: format!("the text {holder} holds"), at: None })
            }
            H::Field(b, _) if crate::types::is_tuple(&b.ty, &self.prog.defs()) => Some(Why { what: format!("the str {} holds", crate::names::a_type(&crate::types::TypeDisplay { ty: &b.ty, defs: self.prog.defs() }.to_string())), at: None }),
            H::If(_, t, els) => t.tail.as_ref().and_then(|x| self.why(x)).or_else(|| els.as_ref().and_then(|x| self.why(x))),
            H::Match(_, arms) => arms.iter().find_map(|a| self.why(&a.body)),
            H::Unsize(x) => self.why(x),
            // An admitted call's (milestone LT2, R7, LD231): a str in its
            // result is never static.
            H::Call(f, _, _, c) | H::DynCall(f, _, _, c) if self.prog.admitted.call(*c) => Some(Why { what: format!("what `{}` returns (a view through klc's library)", self.prog.msg_name(*f)), at: None }),
            // (The debug recheck: klc's owning iterators' strs, LT3b's G.)
            H::Call(f, _, _, _) if self.recheck && owning_iter_next(self.prog, *f) => None,
            H::Call(f, targs, args, _) => self.why_call(*f, targs, args, &e.ty),
            H::DynCall(f, _, args, _) => self.why_call(*f, &[], args, &e.ty),
            H::CallIndirect(fv, args) => match &fv.ty {
                Type::Fn(ps, _) => {
                    // (An `Option` or `Result` of views counts, milestone O.)
                    let views: Vec<usize> = (0..ps.len()).filter(|&i| crate::types::view_like(&ps[i], &self.prog.defs())).collect();
                    self.why_result(ps, &views, args, "the function value")
                }
                _ => None,
            },
            H::Loop(_) => Some(Why { what: "a value a `break` gives".into(), at: None }),
            H::Retype(x) => Some(Why {
                what: match &x.ty {
                    Type::Slice(_, crate::types::View::Raw) => "memory through a raw pointer",
                    // `bytes as str` (milestone S).
                    Type::Slice(..) => "the bytes of a slice",
                    _ => "a String's bytes",
                }
                .into(),
                at: None,
            }),
            _ => None,
        }
    }

    /// Is `e` a place read through an F8 view (milestone LT1+, F9): `*q`, a
    /// field or element of one, with `q` an F8 local or parameter, an F8
    /// form or a call at an F8 result position?
    fn through_f8(&self, e: &hir::Expr) -> bool {
        if !self.prog.f8 {
            return false;
        }
        match &crate::borrow::strip(e).kind {
            H::Deref(q) => match &crate::borrow::strip(q).kind {
                H::Local(id) => self.f8.contains(id),
                H::AddrOf(_) => self.prog.f8_forms.contains(&(q.span.lo, q.span.hi)),
                H::Call(g, ..) => crate::check::f8_ret(self.prog, *g),
                _ => false,
            },
            H::Field(b, _) | H::Index(b, _) => self.through_f8(b),
            _ => false,
        }
    }

    /// Why the str a call of `f` (type arguments `targs`) returns isn't
    /// static.
    fn why_call(&self, f: usize, targs: &[Type], args: &[hir::Expr], ty: &Type) -> Option<Why> {
        // A trait method called with a view struct as `Self` (VB70): the
        // `impl`'s own function, whose signature says what its result views
        // (VB71), as borrow.rs takes it (Vbf-2). The trait's declaration
        // (`fn first(self) -> Self.Out`) gives no source, and its `str`
        // result was read as static: a use after free (OWNFIX, LD350).
        let f = self.prog.vs_impl_fn(f, targs).unwrap_or(f);
        let fd = &self.prog.funcs[f];
        // (Fail closed, LD351: a result that is a view only through the
        // declaration's associated type, `Self` or type parameter, given a
        // view, may view what that views.)
        if self.prog.unvouched_result(f, ty, args) {
            return Some(Why { what: format!("what `{}` returns (it may view what an argument views)", self.prog.msg_name(f)), at: None });
        }
        let ps: Vec<Type> = fd.params.iter().map(|&p| fd.locals[p].ty.clone()).collect();
        let views = self.prog.sources_of(fd);
        self.why_result(&ps, &views, args, &self.prog.msg_name(f))
    }

    /// Why the str a call returns isn't static: a function with one view
    /// parameter returns a view of what that argument views.
    fn why_result(&self, params: &[Type], views: &[usize], args: &[hir::Expr], name: &str) -> Option<Why> {
        match views {
            [] => None,
            [i] if params[*i] == Type::Str => self.why(&args[*i]),
            _ => Some(Why { what: format!("what `{name}` returns (it may view what an argument views)"), at: None }),
        }
    }
}

/// The str bindings of pattern `p` (matching a value of type `t`): each
/// local with None if it is the whole value, else Some(None) if it was read
/// from storage (static) or Some(why) if it isn't static. `through`: the
/// first `Option`, `Result` or tuple on the way, if any.
fn str_binds(prog: &Program, p: &hir::Pat, t: &Type, through: Option<&Type>, out: &mut Vec<(usize, Option<Option<String>>)>) {
    let shown = |t: &Type| crate::names::a_type(&crate::types::TypeDisplay { ty: t, defs: prog.defs() }.to_string());
    match (p, t) {
        (hir::Pat::Bind(id, _), _) => out.push((*id, None)),
        // `x @ q` (milestone Q2): x is the whole value too.
        (hir::Pat::At(id, _, q), _) => {
            out.push((*id, None));
            str_binds(prog, q, t, through, out);
        }
        (hir::Pat::Variant(vi, ps), Type::Tagged(eid)) => {
            let def = &prog.enums[*eid];
            // (A view enum's payloads, milestone V-b: any str.)
            let through = through.or((def.generic.is_some() || def.views).then_some(t));
            for (k, q) in ps.iter().enumerate() {
                let Some(ft) = def.variants[*vi].fields.get(k) else { continue };
                part(prog, q, ft, through, out, &shown);
            }
        }
        (hir::Pat::Struct(ps), Type::Struct(sid)) => {
            let def = &prog.structs[*sid];
            let through = through.or((def.tuple || def.views).then_some(t));
            for (k, q) in ps.iter().enumerate() {
                let Some((_, ft)) = def.fields.get(k) else { continue };
                part(prog, q, ft, through, out, &shown);
            }
        }
        _ => {}
    }
    // A value at a part: a name there, or a pattern inside it.
    fn part(prog: &Program, q: &hir::Pat, ft: &Type, through: Option<&Type>, out: &mut Vec<(usize, Option<Option<String>>)>, shown: &dyn Fn(&Type) -> String) {
        match q {
            hir::Pat::Bind(id, _) => {
                let why = match through {
                    Some(h) => Some(format!("the str {} holds", shown(h))),
                    None if *ft != Type::Str => Some("a String's bytes".to_string()),
                    None => None,
                };
                out.push((*id, Some(why)));
            }
            // `x @ p` (milestone Q2): x as a name here, then p's.
            hir::Pat::At(id, _, p) => {
                part(prog, &hir::Pat::Bind(*id, hir::BindMode::Value), ft, through, out, shown);
                part(prog, p, ft, through, out, shown);
            }
            _ => {
                let mut inner = Vec::new();
                str_binds(prog, q, ft, through, &mut inner);
                // Nothing inside binds the whole of its value.
                out.extend(inner.into_iter().filter_map(|(id, w)| w.map(|w| (id, Some(w)))));
            }
        }
    }
}

/// Call `fe` on every expression and `fs` on every statement of a block,
/// at any depth.
pub fn walk_block<'a>(b: &'a hir::Block, fe: &mut dyn FnMut(&'a hir::Expr), fs: &mut dyn FnMut(&'a Stmt)) {
    for s in &b.stmts {
        walk_stmt(s, fe, fs);
    }
    if let Some(t) = &b.tail {
        walk_expr(t, fe, fs);
    }
}

pub fn walk_stmt<'a>(s: &'a Stmt, fe: &mut dyn FnMut(&'a hir::Expr), fs: &mut dyn FnMut(&'a Stmt)) {
    fs(s);
    match s {
        Stmt::Let(_, x) | Stmt::Expr(x) => walk_expr(x, fe, fs),
        Stmt::Assign(p, x, _) | Stmt::CompoundAssign(_, p, x) => {
            walk_expr(x, fe, fs);
            walk_expr(p, fe, fs);
        }
        Stmt::Defer(inner) => walk_stmt(inner, fe, fs),
    }
}

pub fn walk_expr<'a>(e: &'a hir::Expr, fe: &mut dyn FnMut(&'a hir::Expr), fs: &mut dyn FnMut(&'a Stmt)) {
    fe(e);
    for k in children(e) {
        match k {
            Child::E(x) => walk_expr(x, fe, fs),
            Child::B(b) => walk_block(b, fe, fs),
        }
    }
}

/// A sub-expression or a nested block.
pub enum Child<'a> {
    E(&'a hir::Expr),
    B(&'a hir::Block),
}

/// The direct children of an expression, in evaluation order.
pub fn children(e: &hir::Expr) -> Vec<Child<'_>> {
    use Child::{B, E};
    match &e.kind {
        H::Int(_)
        | H::Float(_)
        | H::LayoutOf(..)
        | H::AssocConst(..)
        | H::Bool(_)
        | H::Str(_)
        | H::Local(_)
        | H::Global(_)
        | H::IrqDisable
        | H::Null
        | H::EmptyGrowable
        | H::FuncRef(..)
        | H::RegRead(_)
        | H::Continue(..) => vec![],
        H::IrqRestore(x)
        | H::WaitShared(x)
        | H::WaitPoll(x)
        | H::AddrOf(x)
        | H::Deref(x)
        | H::Free(x)
        | H::Drop(x)
        | H::Forget(x)
        | H::Temp(x, _)
        | H::MoveOut(x)
        | H::Retype(x)
        | H::Take(x)
        | H::Clone(x)
        | H::Panic(x)
        | H::ArrayRepeat(x, _)
        | H::Unary(_, x)
        | H::Cast(x)
        | H::Field(x, _)
        | H::Len(x)
        | H::Cap(x)
        | H::RegWrite(_, x)
        | H::BoxNew(x)
        | H::Unsize(x)
        | H::RegCompound(_, _, x) => vec![E(x)],
        H::DynCall(_, _, xs, _) => xs.iter().map(E).collect(),
        H::Alloc(n) => n.iter().map(|x| E(x)).collect(),
        H::Append(p, xs) => std::iter::once(E(p)).chain(xs.iter().map(E)).collect(),
        H::Reserve(p, n) => vec![E(p), E(n)],
        H::StructLit(fs) => fs.iter().map(|(_, x)| E(x)).collect(),
        H::ArrayLit(xs) | H::Call(_, _, xs, _) | H::Variant(_, _, xs) | H::Print(xs, _) | H::FloatOp(_, xs) => xs.iter().map(E).collect(),
        H::Binary(_, a, b) | H::Index(a, b) | H::Equal(_, a, b) | H::Order(_, a, b) | H::Cmp(_, a, b) | H::Swap(a, b) => vec![E(a), E(b)],
        H::Atomic(_, p, args, _) => std::iter::once(E(p)).chain(args.iter().map(E)).collect(),
        H::CallIndirect(f, xs) => std::iter::once(E(f)).chain(xs.iter().map(E)).collect(),
        H::RegWait(w) => {
            let mut v: Vec<Child> = w.old.iter().map(E).collect();
            if let Some((t, _, b)) = &w.within {
                v.push(E(t));
                v.push(B(b));
            }
            v
        }
        H::Slice(b, lo, hi, _) => std::iter::once(E(b)).chain(lo.iter().map(|x| E(x))).chain(hi.iter().map(|x| E(x))).collect(),
        H::If(c, t, els) => {
            let mut v = vec![E(c), B(t)];
            if let Some(x) = els {
                v.push(E(x));
            }
            v
        }
        H::While(c, b) => vec![E(c), B(b)],
        H::Loop(b) | H::Block(b) => vec![B(b)],
        H::ForRange(_, lo, hi, _, b) => vec![E(lo), E(hi), B(b)],
        H::ForEach(_, s, b) | H::ForEachRef(_, s, b, _) => vec![E(s), B(b)],
        H::Match(x, arms) => {
            let mut v = vec![E(x)];
            for a in arms {
                if let Some(g) = &a.guard {
                    v.push(E(g));
                }
                v.push(E(&a.body));
            }
            v
        }
        H::Return(x, _) | H::Break(_, x, _) => x.iter().map(|x| E(x)).collect(),
    }
}

/// The struct or enum the program declares whose field (or variant's
/// value) a place description names ("the field `P.name`", "a value of
/// `E.V`"), for the mark's help (milestone V-b, VB26): (`struct`, `P`).
fn mark_target(prog: &Program, dest: &str) -> Option<(&'static str, String)> {
    if let Some(rest) = dest.strip_prefix("the field `") {
        // (An instance's `GenH<i64>` is its template's `GenH`: Vbf-17.)
        let name = rest.split('.').next()?.split('<').next()?.to_string();
        let s = prog.structs.iter().find(|s| s.name == name && !s.tuple && !s.union && s.closure.is_none() && s.inst.is_none() && s.generic.is_none())?;
        let ps: Vec<String> = s.params.iter().filter_map(|&p| prog.params.get(p).map(|q| q.name.clone())).collect();
        let marked = if ps.is_empty() { name.clone() } else { format!("{name}<'a, {}>", ps.join(", ")) };
        return (!s.views).then_some(("struct", marked));
    }
    if let Some(rest) = dest.strip_prefix("a value of `") {
        let name = rest.split('.').next()?.split('<').next()?.to_string();
        let e = prog.enums.iter().find(|e| e.name == name && e.generic.is_none() && e.inst.is_none())?;
        let ps: Vec<String> = e.params.iter().filter_map(|&p| prog.params.get(p).map(|q| q.name.clone())).collect();
        let marked = if ps.is_empty() { name.clone() } else { format!("{name}<'a, {}>", ps.join(", ")) };
        return (!e.views).then_some(("enum", marked));
    }
    None
}
