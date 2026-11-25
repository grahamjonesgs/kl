//! f64 (milestone N): its methods (`x.sqrt()`), and the associated items of
//! the number types, written after the type's name as Rust writes them
//! after `::`: `f64.PI`, `f64.INFINITY`, `f64.from_bits(b)`, `u8.MAX`.
//!
//! A method is `H::FloatOp` on the receiver's value and its arguments
//! (lower/float.rs): a pure function of them, so the ownership and borrow
//! checks see values only. A receiver through a pointer (`p.sqrt()`, p a
//! `*f64`) is read through it, as `Option`'s methods do.

use super::*;
use hir::{FloatArgs, FloatOp};

/// f64's associated constants: Rust's (`f64::MAX`, ...) and all of
/// `std::f64::consts` (milestone N had the most used; Q2 the rest), by the
/// name klc doc and the language server know them by. The values are
/// Rust's own, so bit for bit the same.
pub const F64_CONSTS: [(&str, f64); 26] = [
    ("f64.INFINITY", f64::INFINITY),
    ("f64.NEG_INFINITY", f64::NEG_INFINITY),
    ("f64.NAN", f64::NAN),
    ("f64.MAX", f64::MAX),
    ("f64.MIN", f64::MIN),
    ("f64.MIN_POSITIVE", f64::MIN_POSITIVE),
    ("f64.EPSILON", f64::EPSILON),
    ("f64.E", std::f64::consts::E),
    ("f64.FRAC_1_PI", std::f64::consts::FRAC_1_PI),
    ("f64.FRAC_1_SQRT_2", std::f64::consts::FRAC_1_SQRT_2),
    ("f64.FRAC_2_PI", std::f64::consts::FRAC_2_PI),
    ("f64.FRAC_2_SQRT_PI", std::f64::consts::FRAC_2_SQRT_PI),
    ("f64.FRAC_PI_2", std::f64::consts::FRAC_PI_2),
    ("f64.FRAC_PI_3", std::f64::consts::FRAC_PI_3),
    ("f64.FRAC_PI_4", std::f64::consts::FRAC_PI_4),
    ("f64.FRAC_PI_6", std::f64::consts::FRAC_PI_6),
    ("f64.FRAC_PI_8", std::f64::consts::FRAC_PI_8),
    ("f64.LN_10", std::f64::consts::LN_10),
    ("f64.LN_2", std::f64::consts::LN_2),
    ("f64.LOG10_2", std::f64::consts::LOG10_2),
    ("f64.LOG10_E", std::f64::consts::LOG10_E),
    ("f64.LOG2_10", std::f64::consts::LOG2_10),
    ("f64.LOG2_E", std::f64::consts::LOG2_E),
    ("f64.PI", std::f64::consts::PI),
    ("f64.SQRT_2", std::f64::consts::SQRT_2),
    ("f64.TAU", std::f64::consts::TAU),
];

/// f64's integer associated constants (milestone Q2), of Rust's types:
/// the mantissa's bits, its decimal digits, the radix (u32), and the
/// exponents' limits (i32).
pub const F64_INT_CONSTS: [(&str, IntTy, i64); 7] = [
    ("f64.MANTISSA_DIGITS", IntTy::U32, f64::MANTISSA_DIGITS as i64),
    ("f64.DIGITS", IntTy::U32, f64::DIGITS as i64),
    ("f64.RADIX", IntTy::U32, f64::RADIX as i64),
    ("f64.MAX_EXP", IntTy::I32, f64::MAX_EXP as i64),
    ("f64.MIN_EXP", IntTy::I32, f64::MIN_EXP as i64),
    ("f64.MAX_10_EXP", IntTy::I32, f64::MAX_10_EXP as i64),
    ("f64.MIN_10_EXP", IntTy::I32, f64::MIN_10_EXP as i64),
];

/// The integer types' associated constants.
pub const INT_CONSTS: [&str; 2] = ["MIN", "MAX"];

/// f64's methods, for messages and completion.
pub fn method_names() -> Vec<&'static str> {
    FloatOp::ALL.iter().filter(|o| **o != FloatOp::FromBits).map(|o| o.name()).collect()
}

impl FnChecker<'_> {
    /// Is `e` the name of a number type (`f64`, `u8`, ...) and of nothing
    /// in scope? Then `e.X` is one of the type's associated items.
    pub(super) fn number_type(&self, e: &ast::Expr) -> Option<Type> {
        let A::Name(n) = &e.kind else { return None };
        let t = match IntTy::from_name(n) {
            Some(i) => Type::Int(i),
            None if n == "f64" => Type::F64,
            None => return None,
        };
        if self.lookup(n).is_some() || self.g.global_ids.contains_key(self.g.key(n, e.span).as_ref()) || self.g.func_ids.contains_key(self.g.key(n, e.span).as_ref()) {
            return None;
        }
        Some(t)
    }

    /// Does number type `t` have an associated item `n` of its own (a
    /// constant, `f64.from_bits`, an f64 method)? (Milestone W: else a
    /// trait's function may be it.)
    pub(super) fn number_has(&self, t: &Type, n: &str) -> bool {
        match t {
            Type::F64 => F64_CONSTS.iter().any(|(d, _)| &d[4..] == n) || F64_INT_CONSTS.iter().any(|(d, _, _)| &d[4..] == n) || n == "from_bits" || FloatOp::method(n).is_some(),
            _ => matches!(n, "MIN" | "MAX" | "BITS"),
        }
    }

    /// `T.NAME`, T a number type: a constant.
    pub(super) fn number_const(&mut self, t: &Type, field: &ast::Ident, span: Span) -> hir::Expr {
        let n = field.name.as_str();
        match t {
            Type::F64 => {
                if let Some((doc, v)) = F64_CONSTS.iter().find(|(d, _)| &d[4..] == n) {
                    crate::ide::use_(field.span, crate::ide::Def::Builtin(doc));
                    return hir::Expr { kind: H::Float(v.to_bits()), ty: Type::F64, span };
                }
                if let Some((doc, ty, v)) = F64_INT_CONSTS.iter().find(|(d, _, _)| &d[4..] == n) {
                    crate::ide::use_(field.span, crate::ide::Def::Builtin(doc));
                    return hir::Expr { kind: H::Int(*v as u64), ty: Type::Int(*ty), span };
                }
                if let Some(op) = FloatOp::method(n).or((n == "from_bits").then_some(FloatOp::FromBits)) {
                    let d = Diag::error(field.span, format!("`{n}` is a method of f64: it is called on a value, `x.{n}(...)`"));
                    let d = if op == FloatOp::FromBits { Diag::error(field.span, "`f64.from_bits` must be called: `f64.from_bits(bits)`") } else { d };
                    self.diags.push(d.note(None, "f64's methods aren't function values"));
                    return err_expr(span);
                }
                let names: Vec<&str> = F64_CONSTS.iter().map(|(d, _)| &d[4..]).chain(F64_INT_CONSTS.iter().map(|(d, _, _)| &d[4..])).collect();
                self.diags.push(
                    Diag::error(field.span, format!("f64 has no associated constant `{n}`"))
                        .note(None, format!("its constants are: {}; and `f64.from_bits(bits)`", names.join(", ")))
                        .did_you_mean(n, field.span, names.iter().copied()),
                );
                err_expr(span)
            }
            Type::Int(i) => {
                let (lo, hi) = i.range();
                let v = match n {
                    "MIN" => lo,
                    "MAX" => hi,
                    _ => {
                        self.diags.push(
                            Diag::error(field.span, format!("{} has no associated item `{n}`", i.name()))
                                .note(None, "an integer type's associated constants are `MIN` and `MAX`")
                                .did_you_mean(n, field.span, INT_CONSTS),
                        );
                        return err_expr(span);
                    }
                };
                crate::ide::use_(field.span, crate::ide::Def::Builtin(if n == "MIN" { "int.MIN" } else { "int.MAX" }));
                hir::Expr { kind: H::Int(v as i64 as u64), ty: t.clone(), span }
            }
            _ => unreachable!("a number type"),
        }
    }

    /// `T.f(args)`, T a number type: `f64.from_bits(bits)`, the one
    /// associated function.
    pub(super) fn number_call(&mut self, t: &Type, name: &ast::Ident, args: &[ast::Expr], span: Span) -> hir::Expr {
        if *t == Type::F64 && name.name == "from_bits" {
            crate::ide::use_(name.span, crate::ide::Def::Builtin(FloatOp::FromBits.doc_name()));
            if args.len() != 1 {
                self.diags.push(Diag::error(span, format!("`f64.from_bits` takes one argument, the bits (a u64), but {} given", given(args.len()))));
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
            let b = self.expr_as(&args[0], &Type::Int(IntTy::U64));
            return hir::Expr { kind: H::FloatOp(FloatOp::FromBits, vec![b]), ty: Type::F64, span };
        }
        for a in args {
            self.expr(a, None);
        }
        let shown = self.show(t);
        let is_const = F64_CONSTS.iter().map(|(d, _)| &d[4..]).chain(F64_INT_CONSTS.iter().map(|(d, _, _)| &d[4..])).any(|c| c == name.name);
        let d = match t {
            // (milestone Q2)
            Type::F64 if is_const => {
                let d = Diag::error(name.span, format!("`f64.{}` is a constant, not a function: write it without `(...)`", name.name));
                if args.is_empty() { d.fix("remove the `()`", vec![(Span::new(name.span.hi as usize, span.hi as usize), String::new())]) } else { d }
            }
            Type::F64 if FloatOp::method(&name.name).is_some() => Diag::error(name.span, format!("`{}` is a method of f64: call it on a value, `x.{}(...)`", name.name, name.name)),
            Type::F64 => Diag::error(name.span, format!("f64 has no associated function `{}`", name.name)).note(None, "its one associated function is `f64.from_bits(bits)`"),
            _ => Diag::error(name.span, format!("{shown} has no associated function `{}`", name.name)).note(None, format!("{shown}'s associated items are the constants `{shown}.MIN` and `{shown}.MAX`")),
        };
        self.diags.push(d);
        err_expr(span)
    }

    /// `x.name(args)` on an f64, or through a pointer to one.
    pub(super) fn float_method(&mut self, r: hir::Expr, rspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> hir::Expr {
        let check_all = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
        };
        let Some(op) = FloatOp::method(&name.name) else {
            let names = method_names();
            let d = Diag::error(name.span, format!("f64 has no method `{}`", name.name)).note(None, format!("its methods are: {}", names.join(", ")));
            let d = if name.name == "from_bits" {
                d.help("`from_bits` makes an f64: `f64.from_bits(bits)`")
            } else if hir::AtomicOp::from_name(&name.name).is_some() {
                d.note(None, "there are no atomic operations on f64: a `shared` f64 is read and written whole, each access volatile; use `critical { ... }` for a read-modify-write")
            } else {
                d.did_you_mean(&name.name, name.span, names.iter().copied())
            };
            self.diags.push(d);
            check_all(self);
            return err_expr(span);
        };
        crate::ide::use_(name.span, crate::ide::Def::Builtin(op.doc_name()));
        let params: Vec<Type> = match op.args() {
            FloatArgs::None => vec![],
            FloatArgs::F64 => vec![Type::F64],
            FloatArgs::F64F64 => vec![Type::F64, Type::F64],
            FloatArgs::I32 => vec![Type::Int(IntTy::I32)],
        };
        if args.len() != params.len() {
            let what = match op.args() {
                FloatArgs::None => "no arguments".to_string(),
                FloatArgs::F64 => "one argument, an f64".to_string(),
                FloatArgs::F64F64 => "two arguments, the least and the greatest value (f64s)".to_string(),
                FloatArgs::I32 => "one argument, the exponent (an i32)".to_string(),
            };
            self.diags.push(Diag::error(span, format!("`{}` takes {what}, but {} given", name.name, given(args.len()))));
            check_all(self);
            return err_expr(span);
        }
        // A method calling the C library's function (`sin`, ...) calls the
        // program's own `extern fn` of that name, if it declares one
        // (milestone N's review): it must have C's type, f64s to an f64.
        if let Some(lib) = op.libm() {
            let arity = params.len() + 1;
            let ext = self.g.funcs.iter().find(|f| matches!(f.abi, ast::FnAbi::Extern(_)) && crate::names::c_symbol(&f.key) == lib);
            if let Some(f) = ext.filter(|f| f.params.len() != arity || f.params.iter().any(|p| *p != Type::F64) || f.ret != Type::F64) {
                let want = (0..arity).map(|i| ["x", "y"][i]).map(|p| format!("{p}: f64")).collect::<Vec<_>>().join(", ");
                let have = self.g.show(&Type::Fn(f.params.clone(), Box::new(f.ret.clone()))).to_string();
                self.diags.push(
                    Diag::error(name.span, format!("`.{}()` calls the C library's `{lib}`, which this program declares with another type", name.name))
                        .note(Some(f.span), format!("`{}` is declared here as {have}", f.key))
                        .note(None, "C names are global: the method and the `extern fn` are the same C function")
                        .help(format!("declare it as the C library's: `extern fn {lib}({want}) -> f64;`")),
                );
                check_all(self);
                return err_expr(span);
            }
        }
        // The receiver's value: through a pointer, what it points to.
        let recv = match &r.ty {
            Type::Ptr(_, View::Raw) if !self.raw_needs_unsafe(rspan, "call a method through a raw pointer") => {
                check_all(self);
                return err_expr(span);
            }
            Type::Ptr(t, _) => {
                let t = (**t).clone();
                hir::Expr { kind: H::Deref(Box::new(r)), ty: t, span: rspan }
            }
            _ => r,
        };
        let mut vals = vec![recv];
        for (a, p) in args.iter().zip(&params) {
            vals.push(self.expr_as(a, p));
        }
        hir::Expr { kind: H::FloatOp(op, vals), ty: op.result(), span }
    }
}

/// "1 was" / "2 were".
fn given(n: usize) -> String {
    format!("{n} {}", if n == 1 { "was" } else { "were" })
}
