//! `assert`, `assert_eq` and `assert_ne` in the checker (milestone P).
//!
//! Each becomes existing typed-tree forms, so the ownership and borrow
//! checks and the lowering see nothing new:
//!
//! - `assert(c)` is `if c {} else { panic("assertion failed: TEXT") }`,
//!   TEXT the condition's source text; `assert(c, msg)` panics with `msg`;
//! - `assert_eq(a, b)` is `{ let left$ = a; let right$ = b; if left$ ==
//!   right$ {} else { PANIC } }`, where PANIC is an `H::Print` to
//!   `PrintTo::Panic`: `panic at LOC: assertion failed: left == right`,
//!   then `  left: ` and ` right: ` with each value as inside another value
//!   (strings quoted). `assert_ne` is the same with `!=`.
//!
//! Each side is evaluated once. A side that is a place read again
//! unchanged (a local, a global, fields, `*p`, constant or variable
//! indexes) or a literal is used as it is, so nothing moves; a side that
//! owns memory and is another place (`v[i + 1]`) is held as a read-only
//! pointer to it (`left$ = &v[i + 1]`, used as `*left$`), so nothing moves
//! either; any other side (a call's result, a view) is held in the hidden
//! local itself.

use super::*;

/// A place that reading again gives again (check/option.rs `pure_place`),
/// or a literal.
fn reread(e: &hir::Expr) -> bool {
    match &e.kind {
        H::Int(_) | H::Bool(_) | H::Str(_) | H::Null => true,
        H::Local(_) | H::Global(_) => true,
        H::Field(b, _) | H::Deref(b) => reread(b),
        H::Index(b, i) => reread(b) && matches!(i.kind, H::Int(_) | H::Local(_)),
        _ => false,
    }
}

/// Storage of a variable, or reached through a pointer: `&` of it makes
/// a pointer that stays valid while the hidden local holds it.
fn storage(e: &hir::Expr) -> bool {
    match &e.kind {
        H::Local(_) | H::Global(_) | H::Deref(_) => true,
        H::Field(b, _) | H::Index(b, _) => storage(b),
        _ => false,
    }
}

impl FnChecker<'_> {
    /// `assert(...)`, `assert_eq(...)` or `assert_ne(...)`.
    pub(super) fn assert_call(&mut self, name: &str, args: &[ast::Expr], span: Span) -> hir::Expr {
        let unit_block = || hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit };
        if name == "assert" {
            if args.is_empty() || args.len() > 2 {
                self.diags.push(
                    Diag::error(span, format!("`assert` takes a condition and perhaps a message, but {} argument{} given", args.len(), if args.len() == 1 { " was" } else { "s were" }))
                        .help("`assert(x > 0)`, or `assert(x > 0, \"x must be positive\")`"),
                );
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
            let c = self.expr_as(&args[0], &Type::Bool);
            let msg = match args.get(1) {
                Some(m) => {
                    let x = self.expr(m, Some(&Type::Str));
                    if !matches!(x.ty, Type::Str | Type::String) && !x.ty.is_flexible() {
                        let msg = format!("`assert`'s message is a str or String, not {}", self.show(&x.ty));
                        self.diags.push(Diag::error(m.span, msg).help("build one with `format(...)`, which takes any values"));
                    }
                    x
                }
                None => {
                    let text = self.g.text_of(args[0].span).unwrap_or_else(|| "the condition".into());
                    hir::Expr { kind: H::Str(format!("assertion failed: {text}").into_bytes()), ty: Type::Str, span: args[0].span }
                }
            };
            let fail = hir::Expr { kind: H::Panic(Box::new(msg)), ty: Type::Never, span };
            return hir::Expr { kind: H::If(Box::new(c), unit_block(), Some(Box::new(fail))), ty: Type::Unit, span };
        }
        let ne = name == "assert_ne";
        if args.len() != 2 {
            self.diags.push(
                Diag::error(span, format!("`{name}` takes two values, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" }))
                    .help(format!("`{name}(got, want)`")),
            );
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        // The comparison as `==` checks it (its errors are `==`'s).
        let cmp = self.equality(BinOp::Eq, &args[0], &args[1], span);
        let (a, b, how) = match cmp.kind {
            H::Binary(_, a, b) => (*a, *b, 0),
            H::Equal(_, a, b) => (*a, *b, 1),
            H::Block(blk) if blk.stmts.len() == 2 => {
                let mut it = blk.stmts.into_iter();
                let (Some(hir::Stmt::Expr(a)), Some(hir::Stmt::Expr(b))) = (it.next(), it.next()) else { return err_expr(span) };
                (a, b, 2)
            }
            _ => return err_expr(span),
        };
        if a.ty.is_flexible() || b.ty.is_flexible() || a.ty.contains_error() || b.ty.contains_error() {
            return err_expr(span);
        }
        let (sa, la) = self.hold(a, "left$");
        let (sb, lb) = self.hold(b, "right$");
        let op = if ne { BinOp::Ne } else { BinOp::Eq };
        let kind = match how {
            0 => H::Binary(op, Box::new(la.clone()), Box::new(lb.clone())),
            1 => H::Equal(ne, Box::new(la.clone()), Box::new(lb.clone())),
            // `()` (milestone S): always equal.
            _ => H::Bool(!ne),
        };
        let cond = hir::Expr { kind, ty: Type::Bool, span };
        let text = |s: &str| hir::Expr { kind: H::Str(s.as_bytes().to_vec()), ty: Type::Str, span };
        let head = format!("assertion failed: left {} right\n  left: ", op.symbol());
        let values = vec![text(&head), la, text("\n right: "), lb];
        let fail = hir::Expr { kind: H::Print(values, hir::PrintTo::Panic(0b1010)), ty: Type::Never, span };
        let stmts: Vec<hir::Stmt> = sa.into_iter().chain(sb).collect();
        let tail = hir::Expr { kind: H::If(Box::new(cond), unit_block(), Some(Box::new(fail))), ty: Type::Unit, span };
        hir::Expr { kind: H::Block(hir::Block { stmts, tail: Some(Box::new(tail)), ty: Type::Unit }), ty: Type::Unit, span }
    }

    /// One side of `assert_eq`: a statement that holds it, if one is
    /// needed, and the expression that reads it.
    fn hold(&mut self, e: hir::Expr, name: &str) -> (Option<hir::Stmt>, hir::Expr) {
        if reread(&e) {
            return (None, e);
        }
        let (ty, sp) = (e.ty.clone(), e.span);
        if crate::types::owns(&ty, &self.g.defs()) && storage(&e) {
            let pty = Type::Ptr(Box::new(ty.clone()), View::Const);
            let id = self.declare_hidden(name, pty.clone(), false, sp);
            let addr = hir::Expr { kind: H::AddrOf(Box::new(e)), ty: pty.clone(), span: sp };
            let p = hir::Expr { kind: H::Local(id), ty: pty, span: sp };
            return (Some(hir::Stmt::Let(id, addr)), hir::Expr { kind: H::Deref(Box::new(p)), ty, span: sp });
        }
        let id = self.declare_hidden(name, ty.clone(), false, sp);
        (Some(hir::Stmt::Let(id, e)), hir::Expr { kind: H::Local(id), ty, span: sp })
    }
}
