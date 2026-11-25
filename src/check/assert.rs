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
//! Each side is evaluated once, the left first. A literal, or a side that
//! is a place read again unchanged (a local, a global, fields, `*p`,
//! constant or variable indexes) is used as it is, so nothing moves, unless
//! it is the left side and the right side runs code (a call, which might
//! change it): then it is held, as any other side is. A side that owns
//! memory and is a place is held as a read-only pointer to it (`left$ =
//! &v[i + 1]`, used as `*left$`), so nothing moves (and a right side that
//! changes it is a borrow error); any other side (a call's result, a view,
//! a place's value that owns nothing) is held in the hidden local itself.

use super::*;

/// A place that reading again gives again (check/option.rs `pure_place`),
/// or a literal.
fn reread(e: &hir::Expr) -> bool {
    match &e.kind {
        H::Int(_) | H::Float(_) | H::Bool(_) | H::Str(_) | H::Null => true,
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

/// A condition's source text as `assert` shows it: exactly as written,
/// but with comments left out, and each run of white space that holds a
/// line break (a condition over several lines) made one space; string and
/// character literals are kept as they are (milestone P's review, n1).
fn condition_text(src: &str) -> String {
    let b = src.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            q @ (b'"' | b'\'') => {
                // A literal, escapes and all.
                let start = i;
                i += 1;
                while i < b.len() && b[i] != q {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                out.extend_from_slice(&b[start..i]);
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                // Block comments nest.
                let mut depth = 0;
                while i < b.len() {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                        depth += 1;
                        i += 2;
                    } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            c if c.is_ascii_whitespace() => {
                let start = i;
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                let run = &b[start..i];
                if run.contains(&b'\n') || out.last().is_some_and(|l| *l == b' ') {
                    if !out.is_empty() && out.last() != Some(&b' ') {
                        out.push(b' ');
                    }
                } else {
                    out.extend_from_slice(run);
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

impl FnChecker<'_> {
    /// `assert(...)`, `assert_eq(...)` or `assert_ne(...)`.
    pub(super) fn assert_call(&mut self, name: &str, args: &[ast::Expr], span: Span) -> hir::Expr {
        let unit_block = || hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() };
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
                    let text = self.g.text_of(args[0].span).map_or_else(|| "the condition".into(), |t| condition_text(&t));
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
        if a.ty.contains_error() || b.ty.contains_error() {
            return err_expr(span);
        }
        // Its values are printed inside a message (check/ops.rs, milestone U).
        if let Err(w) = super::ops::printable_inside(&a.ty, &self.g.defs()) {
            self.missing_bound(&w, &format!("`{name}`"), &a.ty, span);
            return err_expr(span);
        }
        // A side that never completes (`!`, milestone P's review m2): the
        // sides run in order, and the assertion never completes.
        if a.ty == Type::Never || b.ty == Type::Never {
            let stmts = vec![hir::Stmt::Expr(a), hir::Stmt::Expr(b)];
            return hir::Expr { kind: H::Block(hir::Block { stmts, tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() }), ty: Type::Unit, span };
        }
        // The left side is read before the right side runs: when the right
        // side runs code (a call that may change the left place), the left
        // is held first, even when it is a place read again (milestone P's
        // review, M1).
        let right_runs = !reread(&b);
        let (sa, la) = self.hold(a, "left$", right_runs);
        let (sb, lb) = self.hold(b, "right$", false);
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
        hir::Expr { kind: H::Block(hir::Block { stmts, tail: Some(Box::new(tail)), ty: Type::Unit, end: Default::default(), drops: Vec::new() }), ty: Type::Unit, span }
    }

    /// One side of `assert_eq`: a statement that holds it, if one is
    /// needed, and the expression that reads it.
    fn hold(&mut self, e: hir::Expr, name: &str, always: bool) -> (Option<hir::Stmt>, hir::Expr) {
        let literal = matches!(e.kind, H::Int(_) | H::Float(_) | H::Bool(_) | H::Str(_) | H::Null);
        if literal || (reread(&e) && !always) {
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
