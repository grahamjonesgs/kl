//! Tuples and labelled blocks in the checker (milestone Q).
//!
//! A tuple type is an anonymous struct in the struct table (types.rs
//! `Structs::tuple`), with fields `0`, `1`, ...: `(a, b)` is a struct
//! literal of it, `t.0` a field, and its layout, moves, `==`, `clone` and
//! debug information are a struct's. A tuple holding a view is a view
//! (`view_like`), as an `Option` of one is (milestone O).
//!
//! `'a: { ... }` is a `loop` whose body ends with `break 'a value`, so a
//! `break 'a v` inside and its deferred statements work as for loops.

use super::*;

impl FnChecker<'_> {
    /// `(a, b)` or `(a,)`: a tuple, its element types from the context
    /// when it gives a tuple of as many.
    pub(super) fn tuple_lit(&mut self, xs: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        let want: Option<Vec<Type>> = match expected {
            Some(Type::Struct(id)) if self.g.structs[*id].tuple && self.g.structs[*id].fields.len() == xs.len() => Some(self.g.structs[*id].fields.iter().map(|(_, t)| t.clone()).collect()),
            _ => None,
        };
        let mut vals = Vec::new();
        for (i, x) in xs.iter().enumerate() {
            vals.push(match &want {
                Some(ts) => self.expr_into(x, &ts[i], &Dest::Other),
                None => self.expr(x, None),
            });
        }
        // An element that never gives a value (`return`): neither does the
        // tuple; the elements run in order up to it.
        if vals.iter().any(|v| v.ty == Type::Never) {
            let stmts = vals.into_iter().map(hir::Stmt::Expr).collect();
            return hir::Expr { kind: H::Block(hir::Block { stmts, tail: None, ty: Type::Never, end: Default::default(), drops: Vec::new() }), ty: Type::Never, span };
        }
        if vals.iter().any(|v| v.ty.contains_error()) {
            return err_expr(span);
        }
        let mut ok = true;
        for (x, v) in xs.iter().zip(&vals) {
            ok &= self.g.valueless(&v.ty, x.span, "a tuple's element", self.diags);
        }
        if !ok {
            return err_expr(span);
        }
        let tys: Vec<Type> = vals.iter().map(|v| v.ty.clone()).collect();
        let ty = self.g.tuple(tys, span, self.diags);
        if !self.check_size(&ty, span) {
            return err_expr(span);
        }
        if ty.is_flexible() {
            return err_expr(span);
        }
        hir::Expr { kind: H::StructLit(vals.into_iter().enumerate().collect()), ty, span }
    }

    /// `'label: { ... }`: a block that `break 'label value` leaves.
    pub(super) fn labeled_block(&mut self, label: &ast::Ident, b: &ast::Block, expected: Option<&Type>, span: Span) -> hir::Expr {
        let hint = expected.filter(|t| !t.is_flexible() && **t != Type::Unit).cloned();
        let snapshot = (self.diags.list.len(), self.locals.len(), self.warned_at.len());
        self.push_loop(&Some(label.clone()), "block", hint.clone());
        let mut blk = self.block(b, expected);
        let mut ctx = self.loops.pop().unwrap();
        // A first `break 'a 0` makes the block an i64 one, but a block value
        // of u8 means u8: checked again with it, as `loop` does.
        let tail_ty = blk.tail.as_ref().map(|t| t.ty.clone());
        let retry = ctx.retry.take().or_else(|| match (&tail_ty, ctx.from_literal) {
            (Some(t), true) if !t.is_flexible() && *t != Type::Unit && ctx.ty.as_ref() != Some(t) => Some(t.clone()),
            _ => None,
        });
        if let Some(t) = retry {
            self.diags.list.truncate(snapshot.0);
            self.locals.truncate(snapshot.1);
            self.local_info.truncate(snapshot.1);
            self.warned_at.truncate(snapshot.2);
            self.push_loop(&Some(label.clone()), "block", Some(t.clone()));
            blk = self.block(b, Some(&t));
            ctx = self.loops.pop().unwrap();
        }
        // The block's type: its own value's and its `break`s' values'.
        let own = blk.ty.clone();
        let ty = if !ctx.broke {
            own.clone()
        } else if ctx.bad {
            Type::Error
        } else {
            let bt = ctx.ty.clone().unwrap_or(Type::Unit);
            if own == Type::Never {
                bt
            } else if let Some(j) = join(&own, &bt) {
                j
            } else if self.compatible(&own, &bt) || self.compatible(&bt, &own) {
                if bt.is_flexible() { own.clone() } else { bt }
            } else {
                let at = b.tail.as_ref().map_or(b.span, |t| t.span);
                let msg = format!("mismatched types: the block gives {}, but a `break '{}` gives {}", self.show(&own), label.name, self.show(&bt));
                self.diags.push(Diag::error(at, msg).note(None, "a labelled block's value is its last expression's or a `break`'s, so they must have the same type"));
                Type::Error
            }
        };
        // The block's own end is a `break` out of it, with its value.
        let value = blk.tail.take();
        match value {
            Some(v) if v.ty == Type::Never => blk.stmts.push(hir::Stmt::Expr(*v)),
            Some(v) if matches!(ty, Type::Unit) || v.ty == Type::Unit => {
                let vspan = v.span;
                blk.stmts.push(hir::Stmt::Expr(*v));
                blk.stmts.push(hir::Stmt::Expr(hir::Expr { kind: H::Break(0, None, 0), ty: Type::Never, span: vspan }));
            }
            Some(v) => {
                let vspan = v.span;
                let mut v = *v;
                if lendable(&v.ty, &ty) {
                    v = self.lend(v, &ty, &Dest::Other);
                }
                blk.stmts.push(hir::Stmt::Expr(hir::Expr { kind: H::Break(0, Some(Box::new(v)), 0), ty: Type::Never, span: vspan }));
            }
            None if own == Type::Never => {}
            None => blk.stmts.push(hir::Stmt::Expr(hir::Expr { kind: H::Break(0, None, 0), ty: Type::Never, span })),
        }
        blk.ty = Type::Unit;
        hir::Expr { kind: H::Loop(blk), ty, span }
    }
}
