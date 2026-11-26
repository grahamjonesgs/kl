//! Conversions of milestone Q: `n as bool` (`n != 0`), `n as E` for a
//! C-like enum E (checked: a value that is no variant's panics, in every
//! build), and `E.from_int(n)`, the form that gives an `Option<E>`.
//!
//! Both enum forms become a `match` on the integer, with one arm per
//! variant value the integer's type can hold:
//!
//! - `n as E` is `{ let value$ = n; match value$ { 0 => E.A, 1 => E.B, _ =>
//!   panic(value$, " is no variant of E") } }`;
//! - `E.from_int(n)` is the same with `Some(E.A)`, ... and `_ => None`.
//!
//! So the ownership checks and the lowering see only an integer `match`.

use super::*;
use crate::types::Builtin;

/// The name of an enum's built-in function from an integer.
pub const FROM_INT: &str = "from_int";

impl FnChecker<'_> {
    /// `v as bool`: `v != 0` (v an integer).
    pub(super) fn int_to_bool(&mut self, v: hir::Expr, span: Span) -> hir::Expr {
        let ty = v.ty.clone();
        let zero = hir::Expr { kind: H::Int(0), ty, span: v.span };
        hir::Expr { kind: H::Binary(BinOp::Ne, Box::new(v), Box::new(zero)), ty: Type::Bool, span }
    }

    /// `v as E` (`option` None) or `E.from_int(v)` (`option` the id of
    /// `Option<E>`), v an integer and E (`eid`) a C-like enum.
    pub(super) fn int_to_enum(&mut self, v: hir::Expr, eid: usize, option: Option<usize>, span: Span) -> hir::Expr {
        let vt = v.ty.clone();
        let Some(it) = vt.int() else { return err_expr(span) };
        let (lo, hi) = it.range();
        let ety = Type::Enum(eid);
        let def = &self.g.enums[eid];
        let ename = def.name.clone();
        let values: Vec<(usize, i128)> = def.variants.iter().enumerate().map(|(k, var)| (k, var.value)).collect();
        // The value in a hidden local (read twice by the panic).
        let id = self.declare_hidden("value$", vt.clone(), false, v.span);
        let local = || hir::Expr { kind: H::Local(id), ty: vt.clone(), span };
        let out_ty = match option {
            Some(oid) => Type::Tagged(oid),
            None => ety.clone(),
        };
        let mut arms = Vec::new();
        let mut seen: Vec<i128> = Vec::new();
        for (k, value) in values {
            // A variant value the integer's type can't hold is never it.
            if value < lo || value > hi || seen.contains(&value) {
                continue;
            }
            seen.push(value);
            let var = hir::Expr { kind: H::Variant(eid, k, Vec::new()), ty: ety.clone(), span };
            let body = match option {
                Some(oid) => hir::Expr { kind: H::Variant(oid, 1, vec![var]), ty: out_ty.clone(), span },
                None => var,
            };
            arms.push(hir::Arm { pats: vec![hir::Pat::Int(value as i64 as u64)], guard: None, body, drops: Vec::new(), rest: hir::Plan::None, iflet_else: false });
        }
        let other = match option {
            Some(oid) => hir::Expr { kind: H::Variant(oid, 0, Vec::new()), ty: out_ty.clone(), span },
            None => {
                let msg = format!(" is no variant of {ename} (`as {ename}`)");
                let text = hir::Expr { kind: H::Str(msg.into_bytes()), ty: Type::Str, span };
                hir::Expr { kind: H::Print(vec![local(), text], hir::PrintTo::Panic(0)), ty: Type::Never, span }
            }
        };
        arms.push(hir::Arm { pats: vec![hir::Pat::Wild], guard: None, body: other, drops: Vec::new(), rest: hir::Plan::None, iflet_else: false });
        let m = hir::Expr { kind: H::Match(Box::new(local()), arms), ty: out_ty.clone(), span };
        let blk = hir::Block { stmts: vec![hir::Stmt::Let(id, v)], tail: Some(Box::new(m)), ty: out_ty.clone(), end: Default::default(), drops: Vec::new() };
        hir::Expr { kind: H::Block(blk), ty: out_ty, span }
    }

    /// `E.from_int(args)` for a C-like enum E: `Some(variant)` if an
    /// integer is one's value, else `None`.
    pub(super) fn from_int_call(&mut self, eid: usize, name: &ast::Ident, args: &[ast::Expr], span: Span) -> hir::Expr {
        crate::ide::use_(name.span, crate::ide::Def::Builtin(FROM_INT));
        let ename = self.g.enums[eid].name.clone();
        if args.len() != 1 {
            self.error(span, format!("`{ename}.{FROM_INT}` takes 1 argument (an integer) but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" }));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        let v = self.expr(&args[0], None);
        if v.ty.is_flexible() {
            return err_expr(span);
        }
        if !v.ty.is_int() {
            let msg = format!("`{ename}.{FROM_INT}` takes an integer, not {}", crate::names::a_type(&self.show(&v.ty)));
            self.error(args[0].span, msg);
            return err_expr(span);
        }
        let t = self.g.generic(Builtin::Option, vec![Type::Enum(eid)], span, self.diags);
        let Type::Tagged(oid) = t else { return err_expr(span) };
        self.int_to_enum(v, eid, Some(oid), span)
    }
}
