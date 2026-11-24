//! Calls of C variadic functions (milestone Q2): `extern fn printf(fmt:
//! *const u8, ...) -> i32;` declares one, and a call passes the named
//! parameters as any extern's, then any number of further values, each
//! given C's default argument promotions (C17 6.5.2.2p6–7), so that the C
//! function's `va_arg` reads what it expects:
//!
//! - `bool`, `i8`, `i16` become an `i32` (C's `int`), sign-extended (a bool
//!   0 or 1); `u8` and `u16` an `i32` too, zero-extended, as C promotes
//!   `unsigned char` and `unsigned short` to `int`;
//! - `i32`, `u32`, `i64`, `u64`, `f64` and pointers (`*T`, `*const T`,
//!   `*raw T`) are passed as they are; `null` is a `*raw u8` (C's `NULL`);
//! - an integer literal without a type is an `i32` (C's `int`, what `%d`
//!   reads, and Rust's fallback for a literal), and one that doesn't fit is
//!   an error asking for a type, rather than a silent `i64` where C reads
//!   an `int`;
//! - anything else (structs, tuples, arrays, slices, strs, Strings, boxes,
//!   `Option`s, enums, function values, `()`) is refused, each with what to
//!   pass instead.
//!
//! The promoted values are ordinary HIR casts, so the ownership checks see
//! a call with more arguments than parameters (borrow.rs takes an extra
//! view argument as a parameter of its own type), and the lowering
//! (lower.rs `c_call`) passes each as a C scalar of its type with the
//! target's extension attribute, as clang does: `call i32 (ptr, ...)
//! @printf(ptr %f, i32 %x, double %y)` (KlaussCPU: `i32 signext`).

use super::*;

impl FnChecker<'_> {
    /// The arguments `args` of a call of the variadic C function `name`
    /// after its named parameters, checked and promoted.
    pub(super) fn variadic_args(&mut self, args: &[ast::Expr], name: &str) -> Vec<hir::Expr> {
        args.iter().map(|a| self.vararg(a, name)).collect()
    }

    fn vararg(&mut self, a: &ast::Expr, name: &str) -> hir::Expr {
        let span = a.span;
        let i32t = Type::Int(IntTy::I32);
        // An integer literal is C's `int`.
        if let Some(v) = literal_value(a) {
            let (lo, hi) = IntTy::I32.range();
            if v < lo || v > hi {
                let (ty, c) = if v > i64::MAX as i128 { ("u64", "`unsigned long`, `%lu`") } else { ("i64", "`long`, `%ld`") };
                self.diags.push(
                    Diag::error(span, format!("the integer literal {v} doesn't fit in C's `int`, the type of a literal passed through `...` to `{name}`"))
                        .note(None, "an integer literal without a type is passed to a variadic C function as an i32 (C's `int`, what `%d` reads)")
                        .help(format!("give it the type the C function reads: `{v} as {ty}` (C's {c})")),
                );
                return err_expr(span);
            }
            return self.expr(a, Some(&i32t));
        }
        // `null` is C's NULL, a `void *`.
        if matches!(a.kind, A::Null) {
            return self.expr(a, Some(&Type::Ptr(Box::new(Type::Int(IntTy::U8)), View::Raw)));
        }
        let x = self.expr(a, None);
        let promote = |x: hir::Expr, ty: Type| hir::Expr { kind: H::Cast(Box::new(x)), ty, span };
        let shown = self.show(&x.ty).to_string();
        let refuse = |me: &mut Self, why: String, help: String| {
            let t = &shown;
            me.diags.push(
                Diag::error(span, format!("{} can't be passed through `...` to the C function `{name}`: {why}", crate::names::a_type(&t)))
                    .note(None, "a variadic C function takes integers, f64 and pointers after its named parameters (C's default argument promotions)")
                    .help(help),
            );
            err_expr(span)
        };
        match &x.ty.clone() {
            Type::Error | Type::Never => x,
            // C's default argument promotions: to `int`.
            Type::Bool => promote(x, i32t),
            Type::Int(i) if i.bits() < 32 => promote(x, i32t),
            Type::Int(_) | Type::F64 => x,
            Type::Ptr(_, View::Raw | View::Mut | View::Const) => x,
            Type::Str => refuse(
                self,
                "it is a pointer and a length, and isn't NUL-terminated".into(),
                "for `%s`, pass a C string: `let cs = c.string(s);` makes a NUL-terminated copy and `c.ptr(cs)` is its pointer (`use c;`); or pass the length and the bytes to `%.*s` (`s.len as i32, c.ptr(...)`)".into(),
            ),
            Type::Unit => refuse(self, "() has no C value".into(), "leave it out".into()),
            Type::Enum(id) => {
                let tag = self.g.enums[*id].tag.name();
                refuse(self, "C passes an enum as its integer".into(), format!("pass its integer (`v as {tag}`)"))
            }
            Type::Array(e, _) => {
                let e = self.show(e).to_string();
                refuse(self, "C passes no array by value".into(), format!("pass a pointer to its first element (`*const {e}`: `&a[0]`)"))
            }
            t => {
                let why = match crate::cabi::problem(t, crate::cabi::Pos::Param, &self.g.defs()) {
                    Some((why, help)) => return refuse(self, why, help),
                    None => "klc passes only integers, f64 and pointers through `...` (C reads a struct there with `va_arg` by its own rules)",
                };
                let t = self.show(t).to_string();
                refuse(self, why.into(), format!("pass a pointer to it (`&v`, a `*const {t}`)"))
            }
        }
    }
}
