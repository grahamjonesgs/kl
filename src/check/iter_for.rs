//! `for x in it` over an iterator (milestone I-b, plan §28.7.2): where
//! main's `for` reports "cannot iterate over X", a value whose type has
//! `Iterator` (a user `impl`, an adapter, a bounded type parameter), a
//! writable view of one (advanced in place, Kl's `by_ref`) or a box of one
//! is looped over by calling its `next`:
//!
//! ```text
//! {
//!     var it$ = EXPR;                      // moved in (a view or a box: itself)
//!     'label: loop {
//!         match Iterator.next(&it$) {      // `it$` itself for a view, through the box
//!             Some(PAT) => BODY,
//!             None => break 'label,
//!         }
//!     }
//! }                                        // it$ dropped here, on every exit
//! ```
//!
//! built from main's nodes, so ownership, borrows, drops and lowering see
//! nothing new.

use super::*;

impl FnChecker<'_> {
    /// Can `for` loop over a value of type `t` by calling `next`: an
    /// iterator, a view of one or a box of one (milestone I-b)? Not a
    /// built-in sequence or a range value, which main's loops take first.
    pub(super) fn iterates(&self, t: &Type) -> bool {
        let Some(it) = self.g.traits.lang.iterator else { return false };
        let inner = match t {
            // (A view of a box of one too, `for x in &b`: the core
            // review's NIT 1.)
            Type::Ptr(inner, View::Mut | View::Const) if matches!(**inner, Type::Ptr(_, View::Own)) => match &**inner {
                Type::Ptr(x, _) => x,
                _ => unreachable!(),
            },
            Type::Ptr(inner, View::Mut | View::Const | View::Own) => inner,
            Type::Ptr(..) => return false,
            // A trait object having `Iterator` (milestone Y, plan §36.8.4).
            Type::DynPtr(dt, _) => return crate::dynobj::has_trait(dt, it, &self.g.defs()),
            t => t,
        };
        !inner.is_flexible() && !inner.contains_error() && self.has_trait(inner, it, true)
    }

    /// The loop of `for PAT in s` over an iterator (`iterates`), `s`
    /// checked (at `sspan`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn iterator_loop(&mut self, label: &Option<ast::Ident>, pat: &ast::Pattern, s: hir::Expr, sspan: Span, body: &ast::Block, span: Span) -> hir::Expr {
        let unit = Type::Unit;
        let ex = |kind, ty| hir::Expr { kind, ty, span };
        let blk = |stmts: Vec<hir::Stmt>, tail: Option<hir::Expr>, ty: Type| hir::Block { stmts, tail: tail.map(Box::new), ty, end: Default::default(), drops: Vec::new() };
        let it = self.g.traits.lang.iterator.expect("an iterator");
        let mi = self.g.traits.defs[it.0].methods.iter().position(|m| m.name == "next").expect("`next`");
        let (level, st) = match &s.ty {
            Type::Ptr(inner, View::Mut | View::Const) if matches!(**inner, Type::Ptr(_, View::Own)) => match &**inner {
                Type::Ptr(x, _) => (2, (**x).clone()),
                _ => unreachable!(),
            },
            Type::Ptr(inner, _) => (1, (**inner).clone()),
            t => (0, t.clone()),
        };
        // A read-only view: `next` advances the iterator in place.
        if let Type::Ptr(_, View::Const) | Type::DynPtr(_, View::Const) = &s.ty {
            let shown = self.show(&st).to_string();
            let what = self.g.text_of(sspan).unwrap_or_else(|| "it".into());
            let mut d = Diag::error(sspan, format!("`for` over `{what}`, a read-only view of {}: `next` advances the iterator, which needs a writable view", crate::names::a_code(&shown)));
            d = match &s.kind {
                H::AddrOf(x) if matches!(x.kind, H::Local(_)) => {
                    let name = what.trim_start_matches('&').to_string();
                    d.help(format!("declare `{name}` with `var`, or loop over `{name}` itself, which moves it into the loop"))
                }
                _ => d.help(format!("take a writable view (`*{shown}`) where it comes from, or the iterator itself")),
            };
            self.diags.push(d);
            self.scopes.push(HashMap::new());
            self.push_loop(label, "for", None);
            let _ = match &pat.kind {
                ast::PatKind::Bind(n) => {
                    let vid = self.declare(&n.name, Type::Error, false, n.span);
                    self.local_info[vid].kind = LocalKind::Loop;
                    self.unit_block(body)
                }
                _ => self.for_pattern_body(pat, Type::Error, body).1,
            };
            self.loops.pop();
            self.scopes.pop();
            return err_expr(span);
        }
        // The iterator (or the view, or the box), moved into a hidden
        // local of the loop's block.
        let ty = s.ty.clone();
        let id = self.declare_hidden("it$", ty.clone(), true, sspan);
        let mut stmts = vec![hir::Stmt::Let(id, s)];
        // `next`'s call, named at the `for`'s `in` (hover and go to
        // definition there show it).
        let at = self.for_in_span(pat.span, sspan);
        let name = ast::Ident { name: "next".into(), span: at };
        self.push_loop(label, "for", None);
        let recv = hir::Expr { kind: H::Local(id), ty, span: sspan };
        // Through a `*dyn Iterator` (milestone Y): its `next` slot.
        let call = match &recv.ty {
            Type::DynPtr(dt, View::Mut) => {
                let dt = (**dt).clone();
                let inst = crate::dynobj::closed(&dt, &self.g.defs()).into_iter().find(|i| i.trait_ == it).unwrap();
                self.dyn_call(recv, sspan, &dt, &inst, mi, &name, &[], sspan)
            }
            _ => self.trait_call_on(it, mi, st, level, recv, sspan, &name, &[], None, None, sspan),
        };
        let item = match &call.ty {
            Type::Tagged(rid) => match &self.g.enums[*rid].generic {
                Some((crate::types::Builtin::Option, args)) => args[0].clone(),
                _ => Type::Error,
            },
            _ => Type::Error,
        };
        let (some_i, none_i) = match &call.ty {
            Type::Tagged(rid) => {
                let vi = |n: &str| self.g.enums[*rid].variants.iter().position(|v| v.name == n).unwrap_or(0);
                (vi("Some"), vi("None"))
            }
            _ => (1, 0),
        };
        self.scopes.push(HashMap::new());
        let mark = crate::ide::mark();
        let (vid, body_blk) = match &pat.kind {
            ast::PatKind::Bind(_) | ast::PatKind::Wild => {
                let name = match &pat.kind {
                    ast::PatKind::Bind(n) => n.clone(),
                    _ => ast::Ident { name: "_".into(), span: pat.span },
                };
                let vid = self.declare(&name.name, item.clone(), false, name.span);
                self.local_info[vid].kind = LocalKind::Loop;
                (vid, self.unit_block(body))
            }
            _ => self.for_pattern_body(pat, item.clone(), body),
        };
        crate::ide::rescope(mark, pat.span.to(body.span), "for");
        self.scopes.pop();
        self.loops.pop();
        if call.ty.contains_error() {
            stmts.push(hir::Stmt::Expr(call));
            return ex(H::Block(blk(stmts, None, unit.clone())), unit);
        }
        let bty = body_blk.ty.clone();
        let arms = vec![
            hir::Arm {
                pats: vec![hir::Pat::Variant(some_i, vec![hir::Pat::Bind(vid, hir::BindMode::Value)])],
                guard: None,
                body: hir::Expr { kind: H::Block(body_blk), ty: bty, span: body.span },
                drops: Vec::new(),
                rest: hir::Plan::None,
            },
            hir::Arm { pats: vec![hir::Pat::Variant(none_i, Vec::new())], guard: None, body: ex(H::Break(0, None, 0), Type::Never), drops: Vec::new(), rest: hir::Plan::None },
        ];
        let m = ex(H::Match(Box::new(call), arms), unit.clone());
        let lp = ex(H::Loop(blk(Vec::new(), Some(m), unit.clone())), unit.clone());
        stmts.push(hir::Stmt::Expr(lp));
        ex(H::Block(blk(stmts, None, unit.clone())), unit)
    }

    /// The span of the `in` between a `for`'s pattern and its sequence
    /// (the sequence's start if it can't be found).
    pub(super) fn for_in_span(&self, pat: Span, seq: Span) -> Span {
        let gap = Span { lo: pat.hi, hi: seq.lo };
        if let Some(text) = self.g.text_of(gap) {
            let b = text.as_bytes();
            let word = |i: usize| i + 2 <= b.len() && &b[i..i + 2] == b"in" && (i == 0 || !b[i - 1].is_ascii_alphanumeric() && b[i - 1] != b'_') && (i + 2 == b.len() || !b[i + 2].is_ascii_alphanumeric() && b[i + 2] != b'_');
            if let Some(i) = (0..b.len()).find(|&i| word(i)) {
                let lo = pat.hi + i as u32;
                return Span { lo, hi: lo + 2 };
            }
        }
        Span { lo: seq.lo, hi: seq.lo }
    }
}

impl FnChecker<'_> {
    /// `v.into_iter()` with `v` a `[dyn]T` or a `box []T` (milestone I-b,
    /// plan §28.7.4, ID39): lib/iter.kl's `IntoIter<T>` or `BoxIter<T>`,
    /// which owns `v` and gives its elements by value. Found after every
    /// trait (a program's own `into_iter` keeps its calls). Err(b) for
    /// anything else.
    pub(super) fn into_iter_call(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> Result<hir::Expr, hir::Expr> {
        if name.name != "into_iter" {
            return Err(b);
        }
        let l = &self.g.traits.lang;
        let (tmpl, elem) = match &b.ty {
            Type::Dyn(e) => (l.into_iter, (**e).clone()),
            Type::Slice(e, View::Own) => (l.box_iter, (**e).clone()),
            Type::Ptr(inner, View::Mut | View::Const) if matches!(**inner, Type::Dyn(_) | Type::Slice(_, View::Own)) => {
                let shown = self.show(inner).to_string();
                self.diags.push(
                    Diag::error(name.span, format!("`into_iter` takes {} itself, and this is a view of one", crate::names::a_code(&shown)))
                        .note(None, "it moves the elements out, so it consumes what holds them: a view can't give them away")
                        .help("loop over the view's elements by index (`for i in 0..v.len`), or move the owner itself: `v.into_iter()` on the variable"),
                );
                for a in args {
                    self.expr(a, None);
                }
                return Ok(err_expr(span));
            }
            _ => return Err(b),
        };
        let Some(tmpl) = tmpl else { return Err(b) };
        // Elements holding views (milestone LT-S, rule 8, LD58): `IntoIter<T>`
        // would carry them where klc doesn't follow them, and its drop isn't
        // a use of them.
        if crate::types::lts_elem(&elem, &self.g.defs()) {
            let shown = self.show(&elem).to_string();
            self.diags.push(
                Diag::error(name.span, format!("`into_iter` can't give out elements that hold views ({})", crate::names::a_code(&shown)))
                    .note(None, "klc follows the views an owner holds only where the owner is, not through the library's iterator")
                    .help(format!("loop over views of the elements: `for x in &{}`", self.g.text_of(bspan).unwrap_or_else(|| "v".into()))),
            );
            for a in args {
                self.expr(a, None);
            }
            return Ok(err_expr(span));
        }
        if !args.is_empty() {
            self.diags.push(Diag::error(span, format!("`into_iter` takes no arguments, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" })));
            for a in args {
                self.expr(a, None);
            }
            return Ok(err_expr(span));
        }
        crate::ide::use_(name.span, crate::ide::Def::Builtin("into_iter"));
        let _ = bspan;
        let id = crate::types::struct_instance(tmpl, vec![elem], self.g.defs());
        let zero = hir::Expr { kind: H::Int(0), ty: Type::Int(IntTy::I64), span };
        Ok(hir::Expr { kind: H::StructLit(vec![(0, b), (1, zero)]), ty: Type::Struct(id), span })
    }
}

impl FnChecker<'_> {
    /// For a method an iterator of the program's doesn't have (milestone
    /// I-b): why, for Rust's adapters Kl's `Iterator` lacks.
    pub(super) fn iterator_method_note(&self, t: &Type, name: &str, at: Span) -> Option<String> {
        let it = self.g.traits.lang.iterator?;
        if !crate::types::is_iterator(t, &self.g.defs()) || self.hidden_prelude_note(it, at).is_some() {
            return None;
        }
        if let Some(n) = super::range_values::not_in_j(name) {
            return Some(format!("`{name}`: {n}"));
        }
        // (The whole list, J's methods too, loaded or not: plan §30.7.)
        let mut ms: Vec<&str> = self.g.traits.defs[it.0].methods.iter().map(|m| m.name.as_str()).collect();
        // (`unzip` is a built-in method of iterators, not `Iterator`'s: the
        // E tools review's n1.)
        for m in crate::jlib::ITER_METHODS.into_iter().chain(["collect", "partition"]) {
            if !ms.contains(&m) {
                ms.push(m);
            }
        }
        Some(format!("Kl's `Iterator` has: {}", ms.join(", ")))
    }
}

impl FnChecker<'_> {
    /// Milestone LT2's built-in methods (plan §38.29.4, LD213, LD241,
    /// LD234), found after every other method (a program's own `iter`,
    /// `copied`, ... keep their calls): `xs.iter()` on a `[dyn]T`, `[N]T`,
    /// `[]T`, `[]const T` or `box []T` (or a view of one), lib/iter.kl's
    /// `iter_of(xs)` with `xs` lent read-only; `xs.iter_mut()` likewise,
    /// `iter_mut_of`, lent writably; `s.bytes()` on a `str` or `String`,
    /// `Bytes.of`; `it.copied()` and `it.cloned()` on an iterator of
    /// `*const T`, `Copied { iter: it }` / `Cloned`. Err(b) for anything
    /// else, or when the views region isn't loaded.
    pub(super) fn views_method(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> Result<hir::Expr, hir::Expr> {
        let m = name.name.as_str();
        if !crate::jlib::V_METHODS.contains(&m) || b.ty.contains_error() || b.ty.is_flexible() {
            return Err(b);
        }
        let fn_of = |c: &Self, n: &str| c.g.func_ids.get(&format!("$iter.{n}")).copied();
        let tmpl_of = |c: &Self, n: &str| c.g.struct_ids.get(&format!("$iter.{n}")).copied();
        // (The region not loaded: nothing here.)
        let Some(iter_of) = fn_of(self, "iter_of") else { return Err(b) };
        let d = self.g.defs();
        // What a view of the receiver reaches (`v.iter()` on a `*[dyn]T`).
        let container = |t: &Type| -> Option<Type> {
            let mut t = t.clone();
            while let Type::Ptr(x, View::Mut | View::Const) = &t {
                t = (**x).clone();
            }
            Some(t)
        };
        let fail = |c: &mut Self, d: Diag| {
            c.diags.push(d);
            for a in args {
                c.expr(a, None);
            }
            Ok(err_expr(span))
        };
        if !args.is_empty() {
            let n = args.len();
            return fail(self, Diag::error(span, format!("`{m}` takes no arguments, but {n} {} given", if n == 1 { "was" } else { "were" })));
        }
        let deref_all = |mut x: hir::Expr| {
            while let Type::Ptr(t, View::Mut | View::Const) = &x.ty {
                let t = (**t).clone();
                x = hir::Expr { kind: H::Deref(Box::new(x)), ty: t, span: bspan };
            }
            x
        };
        match m {
            "iter" | "iter_mut" => {
                let Some(ct) = container(&b.ty) else { return Err(b) };
                let elem = match &ct {
                    Type::Dyn(e) | Type::Array(e, _) | Type::Slice(e, View::Mut | View::Const | View::Own) => (**e).clone(),
                    _ => return Err(b),
                };
                let writable = m == "iter_mut";
                let fid = if writable { fn_of(self, "iter_mut_of") } else { Some(iter_of) };
                let Some(fid) = fid else { return Err(b) };
                crate::ide::use_(name.span, crate::ide::Def::Builtin(if writable { "iter_mut" } else { "iter" }));
                let is_pva = super::plainargs::is_pva(&elem, &d);
                if writable && matches!(ct, Type::Slice(_, View::Const)) {
                    let shown = self.show(&b.ty).to_string();
                    return fail(self, Diag::error(bspan, format!("`iter_mut` needs a writable sequence, and this is a read-only slice ({shown})")).help("use `iter()`, or take a writable view where it comes from"));
                }
                // `iter_mut()`: `IterMut`'s `T` admits a plain view only as
                // W2's element, a view struct or enum holding no writable view
                // (milestone LT2w, plan §38.38.2, LD654; LT2's c18 otherwise).
                if writable && is_pva && !super::plainargs::w2_elem(&elem, &d) {
                    let shown = self.show(&elem).to_string();
                    return fail(
                        self,
                        Diag::error(name.span, format!("not yet: `iter_mut()` over elements that hold views (`{shown}`)"))
                            .note(None, "`iter_mut()` takes view structs' elements, not `str`s or elements holding writable views or trait objects: a writable view of such an element would let a write replace what other views see (plan §38.38, W2; a later step)")
                            .help("loop over the indexes: `for i in 0..v.len { ... v[i] ... }`"),
                    );
                }
                // `iter()`'s slice check (LD241): an element that holds views
                // is admitted only as concrete code's slice of it would be:
                // a `str` of static storage, or a held target.
                if is_pva && !(elem == Type::Str || crate::types::held_target(&elem, &d)) {
                    let shown = self.show(&elem).to_string();
                    return fail(
                        self,
                        Diag::error(name.span, format!("`iter()` would view each element, and an element `{shown}` holds views: a view of it is a view of a view"))
                            .note(None, "klc follows views of views only where they are a view struct's or an owner's of view structs (plan §38.29, LD241)")
                            .help("loop over the indexes (`for i in 0..v.len`), or keep the elements in a view struct"),
                    );
                }
                let want = Type::Slice(Box::new(elem.clone()), if writable { View::Mut } else { View::Const });
                let recv = deref_all(b);
                // (An array: a slice of all of it, as `a[..]`.)
                let arg = if matches!(recv.ty, Type::Array(..)) {
                    if writable && !matches!(self.place_access(&recv), Access::Write) {
                        let shown = self.show(&recv.ty).to_string();
                        return fail(self, Diag::error(bspan, format!("`iter_mut` needs a writable array, and this one ({shown}) is read-only")).help("declare it with `var`"));
                    }
                    hir::Expr { kind: H::Slice(Box::new(recv), None, None, false), ty: want.clone(), span: bspan }
                } else {
                    self.fit(recv, &want, bspan, &Dest::Arg { func: Some(m.to_string()), param: Some("self".into()), callee: None })
                };
                if arg.ty.contains_error() {
                    return Ok(err_expr(span));
                }
                let gens = self.g.funcs[fid].generics.clone();
                let targs = vec![elem.clone()];
                // (A plain view element: an admission into the set, LD223;
                // any other view element meets U's rule.)
                if !self.targs_ok_at(fid, &gens, &targs, span) {
                    return Ok(err_expr(span));
                }
                let cid = self.take_call();
                let ret = self.subst_all(&self.g.funcs[fid].ret.clone(), &gens, &targs);
                self.call_edges(fid, &targs, span);
                Ok(hir::Expr { kind: H::Call(fid, targs, vec![arg], cid), ty: ret, span })
            }
            "bytes" => {
                let Some(ct) = container(&b.ty) else { return Err(b) };
                if !matches!(ct, Type::Str | Type::String) {
                    return Err(b);
                }
                let Some(fid) = fn_of(self, "Bytes::of") else { return Err(b) };
                crate::ide::use_(name.span, crate::ide::Def::Builtin("bytes"));
                let recv = deref_all(b);
                let arg = self.fit(recv, &Type::Str, bspan, &Dest::Arg { func: Some("bytes".into()), param: Some("self".into()), callee: None });
                if arg.ty.contains_error() {
                    return Ok(err_expr(span));
                }
                let ret = self.g.funcs[fid].ret.clone();
                Ok(hir::Expr { kind: H::Call(fid, Vec::new(), vec![arg], self.g.call_id()), ty: ret, span })
            }
            _ => {
                // `copied()`/`cloned()` (LD234): an iterator of `*const T`.
                let Some(it) = self.g.traits.lang.iterator else { return Err(b) };
                if !self.has_trait(&b.ty, it, true) {
                    return Err(b);
                }
                let item = crate::gtraits::project(&b.ty, &crate::types::TraitInst::bare(it), 0, d).unwrap_or(Type::Error);
                let Type::Ptr(t, View::Const) = &item else { return Err(b) };
                let t = (**t).clone();
                let (tn, bound) = if m == "copied" { ("Copied", crate::types::TraitId::Copy) } else { ("Cloned", crate::types::TraitId::Clone) };
                let Some(tmpl) = tmpl_of(self, tn) else { return Err(b) };
                crate::ide::use_(name.span, crate::ide::Def::Builtin(if m == "copied" { "copied" } else { "cloned" }));
                if crate::check::ops::satisfies(&t, bound, &d, self.g.os_module().is_some()).is_err() {
                    let shown = self.show(&t).to_string();
                    let bn = if m == "copied" { "Copy" } else { "Clone" };
                    return fail(self, Diag::error(name.span, format!("`{m}` needs items whose values are `{bn}`, and `{shown}` isn't")).help(if m == "copied" { "use `cloned()` for a `Clone` type" } else { "copy what you need out of each item in a `map`" }));
                }
                // The iterator and the values: each a plain view admitted
                // (R1, R6), as at a call into the set (LD223).
                for x in [&b.ty, &t] {
                    if super::plainargs::is_pva(x, &d)
                        && let Some(why) = super::plainargs::refusal(x, &d)
                    {
                        let shown = self.show(x).to_string();
                        let msg = if why == "writable" { format!("`{shown}` holds a writable view: it can't be a type argument yet") } else { format!("`{shown}` holds a view and runs drop code: it can't go through an adapter yet") };
                        return fail(self, Diag::error(name.span, msg).note(None, "klc's iterators and adapters take read-only views without drop code only (plan §38.29, R1, R6)"));
                    }
                }
                let id = crate::types::struct_instance(tmpl, vec![b.ty.clone(), t], self.g.defs());
                Ok(hir::Expr { kind: H::StructLit(vec![(0, b)]), ty: Type::Struct(id), span })
            }
        }
    }
}
