//! Range values (milestone Q2): `let r = 0..10;`, of the built-in generic
//! struct `Range<T>` (or `RangeInclusive<T>` for `a..=b`), T an integer
//! type. Each instantiation is an ordinary struct in the struct table
//! (types.rs `Structs::range`), with the fields `start` and `end`, so its
//! layout, copies, `==`, printing and debug information are a struct's
//! (with the printing as Rust's `Debug`, `0..10`, lower/print.rs).
//!
//! - `a..b` is a struct literal; its ends are typed as a `for` loop's are
//!   (a literal takes the other end's type, else the expected one's, else
//!   i64).
//! - `r.start` and `r.end` are a `Range`'s fields (Rust's are public); a
//!   `RangeInclusive`'s are read by the methods `start()` and `end()`.
//! - `contains(x)`, `is_empty()` and `len()` (a u64; a `RangeInclusive`
//!   whose length is 2^64 panics) are worked out here in the HIR, the
//!   receiver in a hidden local, so it is evaluated once.
//! - `for i in r`, `for i in r.rev().step_by(k)` (also on a call's result
//!   or a field) are the loops `for` makes of `lo..hi` (check.rs
//!   `for_loop`, check/ranges.rs `stepped_range`), on the value's ends.
//!   While a loop's sequence is checked, the `.rev()` and `.step_by(k)`
//!   calls at its top (`adapter_calls`) that turn out to be on a range are
//!   noted as its adapters (`range_adapters`) and give the range itself;
//!   on anything else they are its own methods (a struct's `rev`).
//!   Anywhere else `.rev()` makes no value (Kl's iterators only go
//!   forwards), and `.step_by(k)` is `Iterator`'s (milestone I-b).

use super::*;
use crate::ast::RangeOp;
use crate::types::{range_of, BuiltinStruct};

const U64: Type = Type::Int(IntTy::U64);

/// Rust's `Iterator` methods Kl doesn't have yet (milestone J, plan
/// §30.6.2's "Not in J"): what each needs, for the "has no method"
/// messages. Only the names main's note about closures covered
/// (`partition`, `try_fold`, `rposition`; J's 21 are found now) get one:
/// every other keeps main's message (plan §30.13, invariant 1).
pub(super) fn not_in_j(m: &str) -> Option<&'static str> {
    Some(match m {
        "try_fold" => "it needs Rust's `Try` trait, which Kl doesn't have yet: use `fold` with a `match`, or a `for` loop with `?`",
        // (Milestone E: `partition` is there; `rposition` needs the length.)
        "rposition" => "it goes backwards counting from the front, which needs the iterator's length (`ExactSizeIterator`), which Kl doesn't have yet: `rev()` then `position`, and count from the back",
        _ => return None,
    })
}

/// Methods that make or need an iterator value.
/// (Milestone E: a range has `collect` and `next_back` now.)
const ITERATOR_METHODS: &[&str] = &["zip", "enumerate", "chain", "take", "skip", "cycle", "peekable", "into_iter", "iter", "next", "by_ref", "fuse"];

/// The calls of `.rev()` and `.step_by(k)` at the top of a `for` loop's
/// sequence (`r.rev().step_by(2)`: both), by their spans: on a range, they
/// are the loop's adapters (`range_method`).
pub(super) fn adapter_calls(e: &ast::Expr) -> Vec<Span> {
    let mut calls = Vec::new();
    let mut cur = e;
    while let A::Call(f, args) = &cur.kind
        && let A::Field(base, m) = &f.kind
        && ((m.name == "rev" && args.is_empty()) || (m.name == "step_by" && args.len() == 1))
    {
        calls.push(cur.span);
        cur = base;
    }
    calls
}

fn ex(kind: H, ty: Type, span: Span) -> hir::Expr {
    hir::Expr { kind, ty, span }
}

impl FnChecker<'_> {
    /// `Range<T>` or `RangeInclusive<T>`, or a pointer to one (a method's
    /// receiver): which, and T.
    pub(super) fn range_receiver(&self, t: &Type) -> Option<(BuiltinStruct, IntTy)> {
        let d = self.g.defs();
        match t {
            Type::Ptr(inner, _) => range_of(inner, &d),
            t => range_of(t, &d),
        }
    }

    /// The bounds of `lo..hi`, checked (a `for` loop's, or a range
    /// value's): a literal takes the other bound's type (`0..n`), else
    /// `hint`'s, else i64. Both must be integers of one type: the type
    /// (Error after an error, or flexible).
    pub(super) fn range_bounds(&mut self, lo: &ast::Expr, hi: &ast::Expr, hint: Option<&Type>) -> (hir::Expr, hir::Expr, Type) {
        let (a, b) = if literal_like(lo) && !literal_like(hi) {
            let b = self.expr(hi, hint);
            let a = self.operand_like(lo, &b, hint);
            (a, b)
        } else {
            let a = self.expr(lo, hint);
            let b = self.operand_like(hi, &a, hint);
            (a, b)
        };
        self.require_int(&a, lo.span, "a range bound");
        self.require_int(&b, hi.span, "a range bound");
        if a.ty.is_int() && b.ty.is_int() && a.ty != b.ty {
            let msg = format!("range bounds have different types: {} and {}", self.show(&a.ty), self.show(&b.ty));
            self.error(lo.span.to(hi.span), msg);
        }
        let ty = if a.ty.is_flexible() { b.ty.clone() } else { a.ty.clone() };
        (a, b, ty)
    }

    /// `lo..hi` or `lo..=hi` as a value: a `Range<T>` or
    /// `RangeInclusive<T>`, T from the bounds (or from `expected`).
    pub(super) fn range_lit(&mut self, lo: &ast::Expr, hi: &ast::Expr, inclusive: bool, expected: Option<&Type>, span: Span) -> hir::Expr {
        let hint = expected.and_then(|t| self.range_receiver(t).filter(|_| !matches!(t, Type::Ptr(..)))).map(|(_, t)| Type::Int(t));
        let (a, b, ty) = self.range_bounds(lo, hi, hint.as_ref());
        // A bound that never gives a value (`return`): neither does the
        // range; the bounds run in order up to it.
        if a.ty == Type::Never || b.ty == Type::Never {
            let stmts = vec![hir::Stmt::Expr(a), hir::Stmt::Expr(b)];
            return ex(H::Block(hir::Block { stmts, tail: None, ty: Type::Never, end: Default::default(), drops: Vec::new() }), Type::Never, span);
        }
        if !ty.is_int() || !a.ty.is_int() || !b.ty.is_int() || a.ty != b.ty {
            return err_expr(span);
        }
        let k = if inclusive { BuiltinStruct::RangeInclusive } else { BuiltinStruct::Range };
        let rt = Type::Struct(self.g.structs.range(k, ty));
        ex(H::StructLit(vec![(0, a), (1, b)]), rt, span)
    }

    /// `r.name` without a call, `r` a range (through a pointer, `auto_deref`
    /// made it the range): a `Range`'s `start` and `end` are fields; a
    /// `RangeInclusive`'s are read by its methods, as in Rust; the methods
    /// must be called.
    pub(super) fn range_field(&mut self, r: hir::Expr, field: &ast::Ident, call: bool, span: Span) -> Option<hir::Expr> {
        let (k, _) = self.range_receiver(&r.ty)?;
        let tname = self.show(&r.ty);
        let n = field.name.as_str();
        if k == BuiltinStruct::Range && matches!(n, "start" | "end") {
            return None; // an ordinary field
        }
        let methods = k.methods();
        let d = if k == BuiltinStruct::RangeInclusive && matches!(n, "start" | "end") && !call {
            let at = Span { lo: field.span.hi, hi: field.span.hi };
            Diag::error(field.span, format!("a `RangeInclusive`'s `{n}` is read by its method: `.{n}()`"))
                .note(None, format!("`{tname}` has no public fields (as in Rust)"))
                .fix(format!("call `.{n}()`"), vec![(at, "()".to_string())])
        } else if methods.contains(&n) && !call {
            Diag::error(field.span, format!("`{n}` is a method of `{tname}`, so it must be called: `.{n}()`")).note(None, "the built-in methods of a range aren't function values")
        } else if call {
            return None; // reported by `range_method`
        } else {
            let fields = if k == BuiltinStruct::Range { "its fields are: start, end; " } else { "" };
            Diag::error(field.span, format!("`{tname}` has no field `{n}`")).note(None, format!("{fields}its methods are: {}", methods.join(", ")))
        };
        self.diags.push(d);
        Some(err_expr(span))
    }

    /// `r.name(args)`, `r` a range or a pointer to one: its built-in
    /// methods.
    pub(super) fn range_method(&mut self, r: hir::Expr, rspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> hir::Expr {
        let (k, it) = self.range_receiver(&r.ty).expect("a range");
        let t = Type::Int(it);
        let rt = Type::Struct(self.g.structs.range(k, t.clone()));
        let tname = self.show(&rt);
        let m = name.name.as_str();
        let check_all = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
        };
        let methods = k.methods();
        // A `for` loop's adapter: the range itself, the adapter noted
        // (`for_loop` makes the loop).
        if matches!(m, "rev" | "step_by") && self.range_adapters.0.contains(&span) {
            let recv = match &r.ty {
                Type::Ptr(_, View::Raw) if !self.raw_needs_unsafe(rspan, "call a method through a raw pointer") => return err_expr(span),
                Type::Ptr(..) => ex(H::Deref(Box::new(r)), rt.clone(), rspan),
                _ => r,
            };
            let op = if m == "rev" { RangeOp::Rev(name.span) } else { RangeOp::StepBy(Box::new(args[0].clone()), Span { lo: name.span.lo, hi: span.hi }) };
            self.range_adapters.1.push(op);
            return recv;
        }
        if matches!(m, "rev" | "step_by") {
            let want = usize::from(m == "step_by");
            let d = if args.len() == want && m == "rev" && self.g.traits.lang.double_ended.is_some() {
                // (Milestone E: here only where a name of the module's own
                // hides the prelude's `DoubleEndedIterator`, the E tools
                // review's n4.)
                Diag::error(name.span, "`.rev()` off a `for` loop's top is the prelude's `DoubleEndedIterator.rev`, and this module's own `DoubleEndedIterator` hides it here")
                    .help("rename this module's `DoubleEndedIterator`, or loop over it where it is made: `for i in r.rev() { ... }`")
            } else if args.len() != want {
                Diag::error(span, format!("`{m}` takes {}, but {} {} given", if want == 0 { "no arguments" } else { "one argument, the step" }, args.len(), if args.len() == 1 { "was" } else { "were" }))
            } else {
                let call = if m == "rev" { "rev()" } else { "step_by(k)" };
                // (`.rev()`: there is no `DoubleEndedIterator`, the tools
                // review of I-b, MINOR 3. `.step_by(k)` comes here only where
                // the prelude's `Iterator` is hidden.)
                let why = if m == "rev" { "Kl's iterators only go forwards (there is no `DoubleEndedIterator`)" } else { "Kl has no iterator values here" };
                Diag::error(name.span, format!("`.{call}` makes no value: {why}, so a range takes it only as a `for` loop's sequence"))
                    .help(format!("loop over it where it is made: `for i in r.{call} {{ ... }}`"))
            };
            self.diags.push(d);
            check_all(self);
            return err_expr(span);
        }
        if k == BuiltinStruct::Range && matches!(m, "start" | "end") {
            let mut d = Diag::error(name.span, format!("`{m}` is a field of `{tname}`, not a method: `r.{m}`")).note(None, "a `RangeInclusive`'s ends are read by methods, a `Range`'s are its fields (as in Rust)");
            if args.is_empty() {
                d = d.fix("remove the `()`", vec![(Span { lo: name.span.hi, hi: span.hi }, String::new())]);
            }
            self.diags.push(d);
            check_all(self);
            return err_expr(span);
        }
        if !methods.contains(&m) {
            let mut d = Diag::error(name.span, format!("`{tname}` has no method `{m}`")).note(None, format!("its methods are: {}", methods.join(", ")));
            if crate::jlib::iter_method(m) {
                // (`Iterator`'s, which a range has; not seen here: plan
                // §30.6.2.)
                d = d.note(None, format!("`{m}` is a method of the prelude's `Iterator`, which this module's own `Iterator` hides here"));
            } else if let Some(n) = not_in_j(m) {
                d = d.note(None, format!("`{m}`: {n}"));
            } else if ITERATOR_METHODS.contains(&m) {
                d = d.note(None, "Kl has no iterator values: a range is its two ends, and only `for` goes through it (with `.rev()` and `.step_by(k)`)");
            } else if let Some(h) = match m {
                "count" => Some("`len()` counts its values".to_string()),
                "min" | "first" => Some(format!("its smallest value is its start (`{}`), when it isn't empty", if k == BuiltinStruct::Range { "r.start" } else { "r.start()" })),
                "max" | "last" => Some(format!("its largest value is {}, when it isn't empty", if k == BuiltinStruct::Range { "`r.end - 1`" } else { "its end, `r.end()`" })),
                "nth" => Some("its value number n is `start + n`, when n is below `len()`".to_string()),
                "sum" | "product" => Some(format!("add them up in a `for` loop: `for i in r {{ {} }}`", if m == "sum" { "total += i;" } else { "total *= i;" })),
                _ => None,
            } {
                d = d.help(h);
            }
            self.diags.push(d);
            check_all(self);
            return err_expr(span);
        }
        crate::ide::use_(name.span, crate::ide::Def::Builtin(BuiltinStruct::doc_name(m)));
        let want = usize::from(m == "contains");
        if args.len() != want {
            let what = if want == 1 { "one argument, the value" } else { "no arguments" };
            self.diags.push(Diag::error(span, format!("`{m}` takes {what}, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" })));
            check_all(self);
            return err_expr(span);
        }
        // The receiver's value: through a pointer, what it points to.
        let recv = match &r.ty {
            Type::Ptr(_, View::Raw) if !self.raw_needs_unsafe(rspan, "call a method through a raw pointer") => return err_expr(span),
            Type::Ptr(..) => ex(H::Deref(Box::new(r)), rt.clone(), rspan),
            _ => r,
        };
        let field = |x: hir::Expr, i: usize| ex(H::Field(Box::new(x), i), t.clone(), span);
        // A value, not a place (a block whose tail is the field), so that
        // `r.end() = 5`, `r.start() += 1` and `&r.end()` are a call's
        // result, as in Rust (the review of Q2, M1): only these methods
        // read a `RangeInclusive`'s ends.
        let value = |x: hir::Expr| ex(H::Block(hir::Block { stmts: Vec::new(), tail: Some(Box::new(x)), ty: t.clone(), end: Default::default(), drops: Vec::new() }), t.clone(), span);
        match m {
            "start" => return value(field(recv, 0)),
            "end" => return value(field(recv, 1)),
            _ => {}
        }
        // The rest read both ends: the receiver in a hidden local.
        let rid = self.declare_hidden("range$", rt.clone(), false, span);
        let mut stmts = vec![hir::Stmt::Let(rid, recv)];
        let local = |id: LocalId, ty: &Type| ex(H::Local(id), ty.clone(), span);
        let start = || field(local(rid, &rt), 0);
        let end = || field(local(rid, &rt), 1);
        let bin = |op: BinOp, x: hir::Expr, y: hir::Expr, ty: &Type| ex(H::Binary(op, Box::new(x), Box::new(y)), ty.clone(), span);
        let below = if k.inclusive() { BinOp::Le } else { BinOp::Lt };
        let value = match m {
            // `start <= x && x < end` (`<=` for `..=`).
            "contains" => {
                let x = self.expr_into(&args[0], &t, &Dest::Arg { func: Some(format!("{tname}.contains")), param: Some("x".into()), callee: None });
                if x.ty.contains_error() {
                    return err_expr(span);
                }
                let xid = self.declare_hidden("x$", t.clone(), false, span);
                stmts.push(hir::Stmt::Let(xid, x));
                let lo = bin(BinOp::Le, start(), local(xid, &t), &Type::Bool);
                let hi = bin(below, local(xid, &t), end(), &Type::Bool);
                bin(BinOp::LogAnd, lo, hi, &Type::Bool)
            }
            // `!(start < end)` (`<=` for `..=`).
            "is_empty" => bin(if k.inclusive() { BinOp::Gt } else { BinOp::Ge }, start(), end(), &Type::Bool),
            // `if start < end { end - start } else { 0 }` in u64 (two's
            // complement, so a signed range's width is right too); `..=`
            // adds one, which only a 64-bit type's whole range overflows.
            _ => {
                let cast = |x: hir::Expr| ex(H::Cast(Box::new(x)), U64, span);
                let width = bin(BinOp::Sub, cast(end()), cast(start()), &U64);
                let full = if k.inclusive() {
                    let wid = self.declare_hidden("width$", U64, false, span);
                    let mut inner = vec![hir::Stmt::Let(wid, width)];
                    if it.bits() == 64 {
                        // `0..=u64.MAX` and `i64.MIN..=i64.MAX` have 2^64
                        // values.
                        let msg = |s: &str| ex(H::Str(s.as_bytes().to_vec()), Type::Str, name.span);
                        let parts = vec![msg("the length of "), start(), msg("..="), end(), msg(" doesn't fit in a u64 (`len()`)")];
                        let panic = ex(H::Print(parts, hir::PrintTo::Panic(0)), Type::Never, name.span);
                        let all = bin(BinOp::Eq, local(wid, &U64), ex(H::Int(u64::MAX), U64, span), &Type::Bool);
                        let then = hir::Block { stmts: vec![hir::Stmt::Expr(panic)], tail: None, ty: Type::Never, end: Default::default(), drops: Vec::new() };
                        inner.push(hir::Stmt::Expr(ex(H::If(Box::new(all), then, None), Type::Unit, span)));
                    }
                    let one = bin(BinOp::Add, local(wid, &U64), ex(H::Int(1), U64, span), &U64);
                    ex(H::Block(hir::Block { stmts: inner, tail: Some(Box::new(one)), ty: U64, end: Default::default(), drops: Vec::new() }), U64, span)
                } else {
                    width
                };
                let some = bin(below, start(), end(), &Type::Bool);
                let then = hir::Block { stmts: Vec::new(), tail: Some(Box::new(full)), ty: U64, end: Default::default(), drops: Vec::new() };
                let zero = ex(H::Int(0), U64, span);
                ex(H::If(Box::new(some), then, Some(Box::new(zero))), U64, span)
            }
        };
        let ty = value.ty.clone();
        ex(H::Block(hir::Block { stmts, tail: Some(Box::new(value)), ty: ty.clone(), end: Default::default(), drops: Vec::new() }), ty, span)
    }

    /// `for PATTERN in r` with the adapters `ops` (innermost first; see
    /// `adapter_calls`), `r` a range value: the loop `for` makes of
    /// `lo..hi`, on r's ends (r evaluated once, before the steps).
    pub(super) fn range_value_loop(&mut self, label: &Option<ast::Ident>, pat: &ast::Pattern, r: hir::Expr, ops: Vec<RangeOp>, body: &ast::Block, span: Span) -> hir::Expr {
        let (k, it) = self.range_receiver(&r.ty).expect("a range");
        let ty = Type::Int(it);
        let rt = r.ty.clone();
        let rid = self.declare_hidden("range$", rt.clone(), false, span);
        let end_of = |i: usize| ex(H::Field(Box::new(ex(H::Local(rid), rt.clone(), span)), i), ty.clone(), span);
        let (lo, hi) = (end_of(0), end_of(1));
        let inner = match &pat.kind {
            ast::PatKind::Bind(var) if ops.is_empty() => {
                self.scopes.push(HashMap::new());
                let mark = crate::ide::mark();
                let id = self.declare(&var.name, ty.clone(), false, var.span);
                crate::ide::rescope(mark, var.span.to(body.span), "for");
                self.local_info[id].kind = LocalKind::Loop;
                self.push_loop(label, "for", None);
                let blk = self.unit_block(body);
                self.loops.pop();
                self.scopes.pop();
                ex(H::ForRange(id, Box::new(lo), Box::new(hi), k.inclusive(), blk), Type::Unit, span)
            }
            _ => self.stepped_range(label, pat, lo, hi, k.inclusive(), &ops, ty, body, span),
        };
        let stmts = vec![hir::Stmt::Let(rid, r), hir::Stmt::Expr(inner)];
        ex(H::Block(hir::Block { stmts, tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() }), Type::Unit, span)
    }
}
