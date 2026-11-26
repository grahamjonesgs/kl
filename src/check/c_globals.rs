//! C's global variables (milestone Q2): `extern let NAME: T;` and `extern
//! var NAME: T;` declare a variable C defines, under the C symbol NAME (as
//! an `extern fn`'s). names.rs `c_globals` checks the type (plain data C
//! can hold) and the C name; here every use of one (a read, a write, `&`)
//! needs `unsafe`, as a Rust `extern static`'s does: C may change it at any
//! time, from code the compiler can't see. An `extern let` is read-only to
//! Kl (`place_access`, as a `let`'s), but not a constant: it never gives a
//! top-level variable its value or an array its length. The lowering
//! declares `@NAME = external global T` (lower.rs).

use super::*;

/// The HIR of the C global `id`'s declaration: its type, and no value.
pub(super) fn declaration(g: &Globals, id: usize, diags: &mut Diags, opts: CheckOptions) -> hir::Global {
    let sig = &g.globals[id];
    let ty = sig.ty.clone().unwrap_or(Type::Error);
    let mut c = FnChecker::new(g, diags, Type::Unit, opts);
    let ty = if !ty.contains_error() && !c.check_size(&ty, sig.span) { Type::Error } else { ty };
    let init = hir::Expr { kind: H::Block(hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() }), ty: Type::Unit, span: sig.span };
    hir::Global { name: sig.name.clone(), ty, mutable: sig.mutable, shared: false, init, span: sig.span, section: None, align: None, extern_: true }
}

impl FnChecker<'_> {
    /// A use of the C global `id` (its name, at `span`).
    pub(super) fn c_global(&mut self, id: usize, span: Span) -> hir::Expr {
        let sig = &self.g.globals[id];
        let (name, decl, ty) = (sig.name.clone(), sig.span, sig.ty.clone().unwrap_or(Type::Error));
        let word = if sig.mutable { "var" } else { "let" };
        if self.in_global {
            self.diags.push(
                Diag::error(span, format!("`{name}` is a C global, so its value isn't known when the program is compiled"))
                    .note(Some(decl), format!("it is declared `extern {word}` here"))
                    .note(None, "a top-level variable's value is a constant: literals and `let` constants; set this in `main`"),
            );
            return err_expr(span);
        }
        if self.unsafe_depth > 0 {
            self.unsafe_used += 1;
        } else {
            self.diags.push(
                Diag::error(span, format!("using the C global `{name}` needs an `unsafe` block"))
                    .note(Some(decl), format!("it is declared `extern {word}` here"))
                    .note(None, "C may change it at any time, from code the compiler can't see; write the use inside `unsafe { ... }`, where keeping it consistent is up to you")
                    .help(format!("`unsafe {{ ... {name} ... }}`")),
            );
        }
        hir::Expr { kind: H::Global(id), ty, span }
    }
}
