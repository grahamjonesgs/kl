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
