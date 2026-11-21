//! Type checking of function bodies, with local name resolution: the
//! syntax tree (ast.rs) to the typed tree (hir.rs).
//!
//! Types flow both ways in a simple form ("bidirectional" checking):
//! `expr(e, expected)` gets an optional expected type, which integer
//! literals take on (otherwise they are i64). There is no other inference;
//! `let x = e` takes the type of `e`.
//!
//! After an error the offending expression gets `Type::Error`, which is
//! compatible with everything, so checking continues without cascades.

use std::collections::HashMap;

use crate::ast::{self, BinOp, ExprKind as A, ForIter, UnOp};
use crate::device::RegId;
use crate::diag::{Diag, Diags, Span};
use crate::hir::{self, ExprKind as H, LocalId};
use crate::names::Globals;
use crate::types::{IntTy, Type, I64};

/// What the checker needs to know about the target.
#[derive(Clone, Copy, Default)]
pub struct CheckOptions {
    /// Register accesses go through /dev/klausscpu-mmio (klausscpu-linux),
    /// so only the registers marked `linux` may be used.
    pub linux_mmio: bool,
}

pub fn check(module: &ast::Module, g: Globals, opts: CheckOptions, diags: &mut Diags) -> Option<hir::Program> {
    let mut funcs = Vec::new();
    for item in &module.items {
        if let ast::Item::Fn(f) = item {
            // Skip duplicates and built-in names that `names` rejected.
            let Some(&id) = g.func_ids.get(&f.name.name) else { continue };
            if g.funcs[id].span != f.name.span {
                continue;
            }
            let mut c = FnChecker {
                g: &g,
                diags: &mut *diags,
                locals: Vec::new(),
                local_info: Vec::new(),
                scopes: Vec::new(),
                ret: g.funcs[id].ret.clone(),
                loops: Vec::new(),
                in_defer: false,
                opts,
                warned_at: Vec::new(),
            };
            funcs.push((id, c.func(f, id)));
        }
    }
    if diags.has_errors() {
        return None;
    }
    // Order the functions by id so `Call(id)` indexes `funcs`.
    funcs.sort_by_key(|(id, _)| *id);
    let funcs = funcs.into_iter().map(|(_, f)| f).collect();
    Some(hir::Program { structs: g.structs, enums: g.enums, funcs, regs: g.regs, main: g.main.unwrap() })
}

struct LocalInfo {
    mutable: bool,
    span: Span,
}

struct FnChecker<'a> {
    /// Checking the statement of a `defer`, which may not `return` or
    /// `break`/`continue` out of itself.
    in_defer: bool,
    g: &'a Globals,
    diags: &'a mut Diags,
    locals: Vec<hir::Local>,
    local_info: Vec<LocalInfo>,
    /// Innermost scope last; a name maps to its newest local.
    scopes: Vec<HashMap<String, LocalId>>,
    ret: Type,
    /// For each enclosing loop: has a `break` been seen? (A `loop` without
    /// one never finishes, so its type is Never.)
    loops: Vec<bool>,
    opts: CheckOptions,
    /// Consuming-read warnings already given (register, second read).
    warned_at: Vec<(RegId, u32)>,
}

/// What `Dev.reg` or `Dev.reg.field` names, before it is checked.
enum RegPath {
    /// Not a device access.
    No,
    /// A device access with an error (reported).
    Bad,
    /// A register, and maybe one of its fields.
    Reg(RegId, Option<usize>),
}

/// Is `e` built only from integer literals? Then its type comes from the
/// other operand of a binary operator: in `1 + x` the `1` takes `x`'s type.
fn literal_like(e: &ast::Expr) -> bool {
    match &e.kind {
        A::Int(_) | A::Null => true,
        A::Unary(_, x) => literal_like(x),
        A::Binary(op, l, r) => match op {
            BinOp::Shl | BinOp::Shr => literal_like(l),
            op if op.is_comparison() || matches!(op, BinOp::LogAnd | BinOp::LogOr) => false,
            _ => literal_like(l) && literal_like(r),
        },
        _ => false,
    }
}

/// The value of an integer literal, or of `-literal`.
fn literal_value(e: &ast::Expr) -> Option<i128> {
    match &e.kind {
        A::Int(v) => Some(*v as i128),
        A::Unary(UnOp::Neg, x) => match &x.kind {
            A::Int(v) => Some(-(*v as i128)),
            _ => None,
        },
        _ => None,
    }
}

/// Does an operand that is always evaluated have type Never?
fn operands_diverge(e: &hir::Expr) -> bool {
    let never = |x: &hir::Expr| x.ty == Type::Never;
    match &e.kind {
        H::Unary(_, x)
        | H::Cast(x)
        | H::Field(x, _)
        | H::Len(x)
        | H::Cap(x)
        | H::ArrayRepeat(x, _)
        | H::AddrOf(x)
        | H::Deref(x)
        | H::Free(x) => never(x),
        H::Alloc(n) => n.as_deref().is_some_and(never),
        H::RegWrite(_, v) | H::RegCompound(_, _, v) => never(v),
        H::Append(p, args) => never(p) || args.iter().any(never),
        // Only the left operand of `&&` and `||` always runs.
        H::Binary(BinOp::LogAnd | BinOp::LogOr, l, _) => never(l),
        H::Binary(_, l, r) | H::Index(l, r) => never(l) || never(r),
        H::Call(_, args) | H::Print(args) | H::ArrayLit(args) | H::Variant(_, _, args) => args.iter().any(never),
        H::CallIndirect(f, args) => never(f) || args.iter().any(never),
        H::Match(x, _) => never(x),
        H::StructLit(fields) => fields.iter().any(|(_, x)| never(x)),
        H::Slice(b, lo, hi) => never(b) || lo.as_deref().is_some_and(never) || hi.as_deref().is_some_and(never),
        H::ForRange(_, lo, hi, _) => never(lo) || never(hi),
        H::ForEach(_, seq, _) => never(seq),
        _ => false,
    }
}

/// `p.field`, `p[i]` and `p[a..b]` on a pointer look through it (once).
fn auto_deref(b: hir::Expr) -> hir::Expr {
    match &b.ty {
        Type::Ptr(t) => {
            let (ty, span) = ((**t).clone(), b.span);
            hir::Expr { kind: H::Deref(Box::new(b)), ty, span }
        }
        _ => b,
    }
}

/// What `print` and `append` to a String accept. C-like enums print the
/// variant's name.
fn printable(t: &Type) -> bool {
    t.is_int() || matches!(t, Type::Bool | Type::Str | Type::String | Type::Enum(_)) || t.is_flexible()
}

fn err_expr(span: Span) -> hir::Expr {
    hir::Expr { kind: H::Int(0), ty: Type::Error, span }
}

impl FnChecker<'_> {
    fn show(&self, t: &Type) -> String {
        self.g.show(t).to_string()
    }

    fn error(&mut self, span: Span, msg: impl Into<String>) {
        self.diags.error(span, msg);
    }

    // ---- scopes --------------------------------------------------------

    /// Report a type too big to be a value (types::MAX_SIZE).
    fn check_size(&mut self, ty: &Type, span: Span) -> bool {
        let (size, _) = crate::types::size_align(ty, &self.g.defs());
        if size > crate::types::MAX_SIZE {
            let msg = format!("type {} is too large ({} bytes; the limit is 1 TiB)", self.show(ty), size);
            self.error(span, msg);
            return false;
        }
        true
    }

    fn declare(&mut self, name: &str, ty: Type, mutable: bool, span: Span) -> LocalId {
        let ty = if self.check_size(&ty, span) { ty } else { Type::Error };
        let id = self.locals.len();
        self.locals.push(hir::Local { name: name.to_string(), ty });
        self.local_info.push(LocalInfo { mutable, span });
        self.scopes.last_mut().unwrap().insert(name.to_string(), id);
        id
    }

    fn lookup(&self, name: &str) -> Option<LocalId> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    // ---- functions, blocks, statements --------------------------------

    fn func(&mut self, f: &ast::FnDecl, id: usize) -> hir::Func {
        let sig = &self.g.funcs[id];
        self.scopes.push(HashMap::new());
        let mut params = Vec::new();
        for (p, ty) in f.params.iter().zip(sig.params.clone()) {
            if self.scopes[0].contains_key(&p.name.name) {
                self.error(p.name.span, format!("parameter `{}` is declared twice", p.name.name));
            }
            params.push(self.declare(&p.name.name, ty, false, p.name.span));
        }
        let ret = self.ret.clone();
        let body = self.block(&f.body, Some(&ret));
        if !self.compatible(&body.ty, &ret) {
            match &f.body.tail {
                Some(t) => self.mismatch(t.span, &ret, &body.ty),
                None if body.ty == Type::Unit => {
                    let end = Span { lo: f.body.span.hi - 1, hi: f.body.span.hi };
                    self.diags.push(
                        Diag::error(end, format!("function `{}` must return {}, but its body can end without a value", f.name.name, self.show(&ret)))
                            .note(Some(f.name.span), "the function is declared here"),
                    );
                }
                None => self.mismatch(f.body.span, &ret, &body.ty),
            }
        }
        self.scopes.pop();
        hir::Func {
            name: f.name.name.clone(),
            params,
            ret,
            locals: std::mem::take(&mut self.locals),
            body,
        }
    }

    /// Can a value of type `found` be used where `want` is expected?
    fn compatible(&self, found: &Type, want: &Type) -> bool {
        found == want || found.is_flexible() || want.contains_error() || found.contains_error()
    }

    fn mismatch(&mut self, span: Span, want: &Type, found: &Type) {
        let msg = format!("mismatched types: expected {}, found {}", self.show(want), self.show(found));
        self.error(span, msg);
    }

    /// Check `e` against a required type.
    fn expr_as(&mut self, e: &ast::Expr, want: &Type) -> hir::Expr {
        let x = self.expr(e, Some(want));
        if !self.compatible(&x.ty, want) {
            self.mismatch(e.span, want, &x.ty);
        }
        x
    }

    fn block(&mut self, b: &ast::Block, expected: Option<&Type>) -> hir::Block {
        self.scopes.push(HashMap::new());
        let mut stmts = Vec::new();
        let mut diverges = false;
        for s in &b.stmts {
            let (st, d) = self.stmt(s);
            diverges |= d;
            stmts.push(st);
        }
        let tail = b.tail.as_ref().map(|t| Box::new(self.expr(t, expected)));
        if let Some(t) = &tail {
            self.warn_consuming(&[t]);
        }
        if let (true, Some(t), Some(want)) = (diverges, &tail, expected) {
            // Unreachable, but still checked, as in Rust.
            if !self.compatible(&t.ty, want) {
                let span = b.tail.as_ref().unwrap().span;
                self.mismatch(span, want, &t.ty);
            }
        }
        self.scopes.pop();
        let ty = match &tail {
            Some(t) if !diverges => t.ty.clone(),
            _ if diverges => Type::Never,
            _ => Type::Unit,
        };
        hir::Block { stmts, tail, ty }
    }

    /// Returns the statement and whether it never completes.
    fn stmt(&mut self, s: &ast::Stmt) -> (hir::Stmt, bool) {
        let (st, d) = self.stmt_inner(s);
        match &st {
            hir::Stmt::Let(_, x) | hir::Stmt::Expr(x) => self.warn_consuming(&[x]),
            hir::Stmt::Assign(p, v) | hir::Stmt::CompoundAssign(_, p, v) => self.warn_consuming(&[v, p]),
            hir::Stmt::Defer(_) => {} // the deferred statement was checked on its own
        }
        (st, d)
    }

    fn stmt_inner(&mut self, s: &ast::Stmt) -> (hir::Stmt, bool) {
        match s {
            ast::Stmt::Let { name, mutable, ty, init } => {
                let (value, ty) = match ty {
                    Some(te) => {
                        let ty = self.g.resolve_type(te, self.diags);
                        (self.expr_as(init, &ty), ty)
                    }
                    None => {
                        let v = self.expr(init, None);
                        let ty = match &v.ty {
                            Type::Unit => {
                                self.error(init.span, "this expression has no value to bind (its type is ())");
                                Type::Error
                            }
                            // `let x = return;`: x is never used (what
                            // follows is unreachable), so Never is fine.
                            t => t.clone(),
                        };
                        (v, ty)
                    }
                };
                let d = value.ty == Type::Never;
                let id = self.declare(&name.name, ty, *mutable, name.span);
                (hir::Stmt::Let(id, value), d)
            }
            ast::Stmt::Assign { op, place, value, span } => {
                match self.reg_path(place) {
                    RegPath::Bad => {
                        self.discarded_value(value, None);
                        return (hir::Stmt::Expr(err_expr(*span)), false);
                    }
                    RegPath::Reg(r, f) => {
                        let x = self.reg_write(r, f, value, *op, place.span, *span);
                        let d = x.ty == Type::Never;
                        return (hir::Stmt::Expr(x), d);
                    }
                    RegPath::No => {}
                }
                let p = self.expr(place, None);
                let place_ok = self.check_assignable(&p, place.span);
                let st = match op {
                    // Not a place at all (reported): check the value alone.
                    _ if !place_ok => {
                        let v = self.expr(value, None);
                        hir::Stmt::Assign(p, v)
                    }
                    None => {
                        let v = if p.ty == Type::Never {
                            self.expr(value, None) // never reached
                        } else {
                            self.expr_as(value, &p.ty.clone())
                        };
                        hir::Stmt::Assign(p, v)
                    }
                    Some(op) => {
                        let pt = p.ty.clone();
                        let v = self.compound_operand(*op, &pt, value, *span);
                        hir::Stmt::CompoundAssign(*op, p, v)
                    }
                };
                let d = match &st {
                    hir::Stmt::Assign(p, v) | hir::Stmt::CompoundAssign(_, p, v) => {
                        p.ty == Type::Never || v.ty == Type::Never
                    }
                    _ => false,
                };
                (st, d)
            }
            ast::Stmt::Defer(inner) => {
                // The deferred statement runs at block exit, so it can't
                // leave its own code: loops outside it aren't visible.
                let saved_loops = std::mem::take(&mut self.loops);
                let saved = std::mem::replace(&mut self.in_defer, true);
                let (st, _) = self.stmt(inner);
                self.in_defer = saved;
                self.loops = saved_loops;
                (hir::Stmt::Defer(Box::new(st)), false)
            }
            ast::Stmt::WaitUntil(cond, span) => {
                // A polling loop: `while !cond {}`.
                let c = self.expr_as(cond, &Type::Bool);
                let d = c.ty == Type::Never;
                let not = hir::Expr { kind: H::Unary(UnOp::Not, Box::new(c)), ty: Type::Bool, span: cond.span };
                let body = hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit };
                (hir::Stmt::Expr(hir::Expr { kind: H::While(Box::new(not), body), ty: Type::Unit, span: *span }), d)
            }
            ast::Stmt::Expr { expr: e, semi } => {
                let x = self.expr(e, None);
                if !semi && !matches!(x.ty, Type::Unit | Type::Never | Type::Error) {
                    let msg = format!(
                        "this has a value of type {} but isn't the block's last expression; add `;` to discard it",
                        self.show(&x.ty)
                    );
                    self.error(e.span, msg);
                }
                let d = x.ty == Type::Never;
                (hir::Stmt::Expr(x), d)
            }
        }
    }

    /// `free(x)`, `append(&a, values...)` and `panic(message)`.
    fn memory_builtin(&mut self, name: &str, args: &[ast::Expr], span: Span) -> hir::Expr {
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        let arity_ok = match name {
            "append" => args.len() >= 2,
            _ => args.len() == 1,
        };
        if !arity_ok {
            let want = if name == "append" { "a pointer and values" } else { "one argument" };
            self.error(span, format!("`{name}` takes {want}"));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        match name {
            "free" => {
                let x = self.expr(&args[0], None);
                let ok = matches!(x.ty, Type::Ptr(_) | Type::Slice(_) | Type::Dyn(_) | Type::String) || x.ty.is_flexible();
                if !ok {
                    let msg = format!(
                        "`free` takes a pointer, a slice from `alloc`, a [dyn] array or a String, not {}",
                        self.show(&x.ty)
                    );
                    self.error(args[0].span, msg);
                    return err_expr(span);
                }
                mk(H::Free(Box::new(x)), Type::Unit)
            }
            "panic" => {
                let x = self.expr(&args[0], None);
                if !matches!(x.ty, Type::Str | Type::String) && !x.ty.is_flexible() {
                    let msg = format!("`panic` takes a message (str or String), not {}", self.show(&x.ty));
                    self.error(args[0].span, msg);
                }
                mk(H::Panic(Box::new(x)), Type::Never)
            }
            _ => {
                let p = self.expr(&args[0], None);
                let target = match &p.ty {
                    Type::Ptr(t) if t.is_growable() => Some((**t).clone()),
                    t if t.is_flexible() => None,
                    t => {
                        let msg = format!(
                            "the first argument of `append` must point to a [dyn] array or String (`&a`), not {}",
                            self.show(t)
                        );
                        self.error(args[0].span, msg);
                        None
                    }
                };
                let mut vals = Vec::new();
                for a in &args[1..] {
                    vals.push(match &target {
                        Some(Type::Dyn(t)) => {
                            let t = (**t).clone();
                            self.expr_as(a, &t)
                        }
                        Some(_) => {
                            // A String: values are formatted like `print`.
                            let x = self.expr(a, None);
                            if !printable(&x.ty) {
                                let msg = format!(
                                    "`append` to a String takes integers, bools, strings and C-like enums, not {}",
                                    self.show(&x.ty)
                                );
                                self.error(a.span, msg);
                            }
                            x
                        }
                        None => self.expr(a, None),
                    });
                }
                if target.is_none() && !p.ty.is_flexible() {
                    return err_expr(span);
                }
                mk(H::Append(Box::new(p), vals), Type::Unit)
            }
        }
    }

    /// The right operand of `place op= value`.
    fn compound_operand(&mut self, op: BinOp, pt: &Type, value: &ast::Expr, span: Span) -> hir::Expr {
        let pt = pt.clone();
        if pt.is_flexible() {
            return self.expr(value, None);
        }
        match op {
            BinOp::Shl | BinOp::Shr => {
                if !pt.is_int() {
                    self.error(span, format!("`{}=` needs an integer, found {}", op.symbol(), self.show(&pt)));
                }
                let v = self.expr(value, None);
                self.require_int(&v, value.span, "shift amount");
                v
            }
            BinOp::And | BinOp::Or | BinOp::Xor => {
                if !(pt.is_int() || pt == Type::Bool) {
                    self.error(span, format!("`{}=` needs an integer or bool, found {}", op.symbol(), self.show(&pt)));
                }
                self.expr_as(value, &pt)
            }
            _ => {
                if !pt.is_int() {
                    self.error(span, format!("`{}=` needs an integer, found {}", op.symbol(), self.show(&pt)));
                }
                self.expr_as(value, &pt)
            }
        }
    }

    /// May `p` appear on the left of `=`?
    /// May `p` appear on the left of `=`? False when it isn't a place at
    /// all (reported).
    fn check_assignable(&mut self, p: &hir::Expr, span: Span) -> bool {
        let is_place = p.ty.is_flexible()
            || matches!(p.kind, H::Local(_) | H::Field(..) | H::Index(..) | H::Deref(_));
        self.check_mutable(p, span, "assign to");
        is_place
    }

    /// Is the place `p` mutable, so that we may `what` it ("assign to",
    /// "take the address of")? A place is mutable when it is rooted in a
    /// `var`, or reached through a view: a slice, `[dyn]T`, String or
    /// pointer, whose elements can always be written.
    fn check_mutable(&mut self, p: &hir::Expr, span: Span, what: &str) {
        if p.ty == Type::Never {
            return; // `(return)[0] = 1`: never reached
        }
        match &p.kind {
            H::Local(id) => {
                if !self.local_info[*id].mutable {
                    let name = self.locals[*id].name.clone();
                    let decl = self.local_info[*id].span;
                    self.diags.push(
                        Diag::error(span, format!("cannot {what} `{name}`, which is not declared with `var`"))
                            .note(Some(decl), format!("`{name}` is declared here; use `var` to make it mutable")),
                    );
                }
            }
            H::Field(base, _) => self.check_mutable(base, span, what),
            H::Deref(_) => {}
            H::Index(base, _) => match &base.ty {
                Type::Slice(_) | Type::Dyn(_) | Type::String => {}
                Type::Str => {
                    self.error(span, format!("cannot {what} an element of a `str` (strings are read-only)"))
                }
                _ => self.check_mutable(base, span, what),
            },
            _ if p.ty == Type::Error => {}
            _ if what == "assign to" => self.error(span, "invalid left-hand side of assignment"),
            _ => self.error(span, format!("cannot {what} a temporary value; store it in a `var` first")),
        }
    }

    fn require_int(&mut self, x: &hir::Expr, span: Span, what: &str) {
        if !x.ty.is_int() && !x.ty.is_flexible() {
            let msg = format!("{what} must be an integer, found {}", self.show(&x.ty));
            self.error(span, msg);
        }
    }

    // ---- expressions ---------------------------------------------------

    /// Check an expression. When an operand that is always evaluated never
    /// completes (`f(return)`, `x + loop {}`), neither does the expression:
    /// its type becomes Never, and lowering stops after that operand.
    fn expr(&mut self, e: &ast::Expr, expected: Option<&Type>) -> hir::Expr {
        let mut x = self.expr_inner(e, expected);
        if x.ty != Type::Never && operands_diverge(&x) {
            x.ty = Type::Never;
        }
        x
    }

    fn expr_inner(&mut self, e: &ast::Expr, expected: Option<&Type>) -> hir::Expr {
        let span = e.span;
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        match &e.kind {
            // Where the type is unknown after an error, a literal adds no
            // second message (an i64 range error, say).
            A::Int(_) | A::Unary(UnOp::Neg, _) if literal_value(e).is_some() && expected == Some(&Type::Error) => err_expr(span),
            A::Int(_) | A::Unary(UnOp::Neg, _) if literal_value(e).is_some() => {
                let v = literal_value(e).unwrap();
                let t = match expected.and_then(|t| t.int()) {
                    Some(t) => t,
                    None => IntTy::I64,
                };
                self.int_literal(v, t, span)
            }
            A::Char(c) => mk(H::Int(*c as u64), Type::Int(IntTy::U8)),
            A::Bool(b) => mk(H::Bool(*b), Type::Bool),
            A::Str(s) => mk(H::Str(s.clone()), Type::Str),
            A::Name(n) => match self.lookup(n) {
                Some(id) => mk(H::Local(id), self.locals[id].ty.clone()),
                None => {
                    if let Some(&id) = self.g.func_ids.get(n) {
                        // A top-level function as a value.
                        let sig = &self.g.funcs[id];
                        let ty = Type::Fn(sig.params.clone(), Box::new(sig.ret.clone()));
                        return mk(H::FuncRef(id), ty);
                    }
                    if crate::names::BUILTIN_FUNCS.contains(&n.as_str()) {
                        self.error(span, format!("`{n}` is a built-in function; it can only be called, not used as a value"));
                    } else if self.g.struct_ids.contains_key(n) || self.g.enum_ids.contains_key(n) {
                        let hint = if self.g.enum_ids.contains_key(n) { format!(" (a variant is written `{n}.Name`)") } else { String::new() };
                        self.error(span, format!("`{n}` is a type, not a value{hint}"));
                    } else if let Some(&d) = self.g.device_ids.get(n) {
                        let ex = self.g.devices[d].regs.first().map_or("reg".to_string(), |&r| self.g.regs[r].name.clone());
                        self.error(span, format!("`{n}` is a device, not a value; use one of its registers (`{n}.{ex}`)"));
                    } else if !self.g.broken.contains(n) {
                        self.error(span, format!("unknown name `{n}`"));
                    }
                    err_expr(span)
                }
            },
            A::StructLit { name, fields } => self.struct_lit(name, fields, span),
            A::ArrayLit(elems) => {
                if let (true, Some(t)) = (elems.is_empty(), expected.filter(|t| t.is_growable())) {
                    // `[]` is the empty `[dyn]T` or String (no allocation).
                    return mk(H::EmptyGrowable, t.clone());
                }
                let want_elem = match expected {
                    Some(Type::Array(t, _)) => Some((**t).clone()),
                    _ => None,
                };
                let mut out: Vec<Option<hir::Expr>> = elems.iter().map(|_| None).collect();
                let mut elem_ty = want_elem.clone();
                // Without an expected type, the first element that isn't
                // just literals sets the type: `[1, x]` with x: u8 is [2]u8.
                if let (None, Some(k)) = (&elem_ty, elems.iter().position(|el| !literal_like(el))) {
                    let x = self.expr(&elems[k], None);
                    if !x.ty.is_flexible() {
                        elem_ty = Some(x.ty.clone());
                    }
                    out[k] = Some(x);
                }
                for (k, el) in elems.iter().enumerate() {
                    if out[k].is_some() {
                        continue;
                    }
                    let x = match &elem_ty {
                        Some(t) if !t.is_flexible() => self.expr_as(el, &t.clone()),
                        _ => self.expr(el, None),
                    };
                    if elem_ty.as_ref().is_none_or(|t| t.is_flexible()) && !x.ty.is_flexible() {
                        elem_ty = Some(x.ty.clone());
                    }
                    out[k] = Some(x);
                }
                // Elements run in source order whatever order they were checked in.
                let out: Vec<hir::Expr> = out.into_iter().map(Option::unwrap).collect();
                let elem_ty = match elem_ty {
                    Some(t) => t,
                    None if out.iter().any(|x| x.ty == Type::Never) => Type::Never,
                    None if out.is_empty() && expected.is_some() => {
                        let msg = format!(
                            "an empty array literal is a fixed array such as `[0]i64`, not {}",
                            self.show(expected.unwrap())
                        );
                        self.error(span, msg);
                        Type::Error
                    }
                    None if out.is_empty() => {
                        self.error(span, "can't tell the element type of an empty array here; give the variable a type");
                        Type::Error
                    }
                    None => Type::Error,
                };
                if elem_ty == Type::Unit {
                    self.error(span, "array elements must have a value");
                    return err_expr(span);
                }
                let n = out.len() as u64;
                mk(H::ArrayLit(out), Type::Array(Box::new(elem_ty), n))
            }
            A::ArrayRepeat(v, n) => {
                let x = match expected {
                    Some(Type::Array(t, _)) => self.expr_as(v, &t.clone()),
                    _ => self.expr(v, None),
                };
                let t = x.ty.clone();
                if t == Type::Unit {
                    self.error(v.span, "array elements must have a value");
                    return err_expr(span);
                }
                let ty = Type::Array(Box::new(t), *n);
                if !self.check_size(&ty, span) {
                    return err_expr(span);
                }
                mk(H::ArrayRepeat(Box::new(x), *n), ty)
            }
            A::Unary(op, x) => self.unary(*op, x, expected, span),
            A::Binary(op, l, r) => self.binary(*op, l, r, expected, span),
            A::Cast(x, te) => self.cast(x, te, span),
            A::Call(callee, args) => self.call(callee, args, span),
            A::Field(base, field) => {
                if let Some(eid) = self.enum_name(base) {
                    return self.variant(eid, field, None, span);
                }
                match self.reg_path(e) {
                    RegPath::Bad => return err_expr(span),
                    RegPath::Reg(r, f) => return self.reg_read(r, f, span),
                    RegPath::No => {}
                }
                let b = self.expr(base, None);
                let b = auto_deref(b);
                match &b.ty {
                    Type::Struct(id) => {
                        let def = &self.g.structs[*id];
                        match def.fields.iter().position(|(n, _)| *n == field.name) {
                            Some(i) => {
                                let t = def.fields[i].1.clone();
                                mk(H::Field(Box::new(b), i), t)
                            }
                            None => {
                                let names: Vec<_> = def.fields.iter().map(|(n, _)| n.as_str()).collect();
                                let msg = format!("struct `{}` has no field `{}`", def.name, field.name);
                                let note = format!("its fields are: {}", names.join(", "));
                                self.diags.push(Diag::error(field.span, msg).note(None, note));
                                err_expr(span)
                            }
                        }
                    }
                    Type::Array(..) | Type::Slice(_) | Type::Str | Type::Dyn(_) | Type::String
                        if field.name == "len" =>
                    {
                        mk(H::Len(Box::new(b)), I64)
                    }
                    Type::Dyn(_) | Type::String if field.name == "cap" => mk(H::Cap(Box::new(b)), I64),
                    Type::Never => b,
                    Type::Error => err_expr(span),
                    t => {
                        let msg = format!("type {} has no field `{}`", self.show(t), field.name);
                        self.error(field.span, msg);
                        err_expr(span)
                    }
                }
            }
            A::Index(base, idx) => {
                let b = self.expr(base, None);
                let b = auto_deref(b);
                let i = self.expr(idx, None);
                self.require_int(&i, idx.span, "an index");
                match b.ty.elem() {
                    Some(t) => mk(H::Index(Box::new(b), Box::new(i)), t),
                    None if b.ty == Type::Never => b,
                    None => {
                        if !b.ty.is_flexible() {
                            let msg = format!("cannot index a value of type {}", self.show(&b.ty));
                            self.error(base.span, msg);
                        }
                        err_expr(span)
                    }
                }
            }
            A::Slice(base, lo, hi) => {
                let b = self.expr(base, None);
                let b = auto_deref(b);
                let lo = self.slice_bound(lo);
                let hi = self.slice_bound(hi);
                let ty = match &b.ty {
                    Type::Array(t, _) | Type::Slice(t) | Type::Dyn(t) => Type::Slice(t.clone()),
                    Type::Str | Type::String => Type::Str,
                    Type::Never => return b,
                    Type::Error => Type::Error,
                    t => {
                        let msg = format!("cannot slice a value of type {}", self.show(t));
                        self.error(base.span, msg);
                        Type::Error
                    }
                };
                mk(H::Slice(Box::new(b), lo, hi), ty)
            }
            A::If(cond, then, els) => {
                let c = self.expr_as(cond, &Type::Bool);
                // `if c { null } else { p }` with no expected type: the else
                // branch types the literal, as `p == null` does.
                let then_literal = then.stmts.is_empty() && then.tail.as_deref().is_some_and(literal_like);
                let else_typed = els.as_deref().filter(|x| match &x.kind {
                    A::Block(b) => !b.tail.as_deref().is_some_and(literal_like),
                    _ => true,
                });
                if let (None, true, Some(x)) = (expected, then_literal, else_typed) {
                    let else_span = x.span;
                    let x = self.expr(x, None);
                    let want = if x.ty.is_flexible() { None } else { Some(x.ty.clone()) };
                    let t = self.block(then, want.as_ref());
                    let ty = if x.ty == Type::Never { t.ty.clone() } else { x.ty.clone() };
                    if !self.compatible(&t.ty, &x.ty) {
                        let msg = format!("`if` and `else` have different types: {} and {}", self.show(&t.ty), self.show(&x.ty));
                        self.error(else_span, msg);
                        return mk(H::If(Box::new(c), t, Some(Box::new(x))), Type::Error);
                    }
                    return mk(H::If(Box::new(c), t, Some(Box::new(x))), ty);
                }
                let t = self.block(then, expected);
                let Some(els) = els else {
                    if !matches!(t.ty, Type::Unit | Type::Never | Type::Error) {
                        let at = then.tail.as_ref().map_or(then.span, |t| t.span);
                        let msg = format!("`if` without `else` can't produce a value (found {})", self.show(&t.ty));
                        self.error(at, msg);
                        return mk(H::If(Box::new(c), t, None), Type::Error);
                    }
                    return mk(H::If(Box::new(c), t, None), Type::Unit);
                };
                // The else branch is checked against the then branch's type,
                // so `if c { x } else { 0 }` types the 0 like x.
                let want = if t.ty.is_flexible() { expected.cloned() } else { Some(t.ty.clone()) };
                let x = self.expr(els, want.as_ref());
                let ty = if t.ty == Type::Never {
                    x.ty.clone()
                } else if x.ty == Type::Never {
                    t.ty.clone()
                } else if self.compatible(&x.ty, &t.ty) {
                    if t.ty == Type::Error { x.ty.clone() } else { t.ty.clone() }
                } else {
                    let msg = format!(
                        "`if` and `else` have different types: {} and {}",
                        self.show(&t.ty),
                        self.show(&x.ty)
                    );
                    self.error(els.span, msg);
                    Type::Error
                };
                mk(H::If(Box::new(c), t, Some(Box::new(x))), ty)
            }
            A::While(cond, body) => {
                let c = self.expr_as(cond, &Type::Bool);
                self.loops.push(false);
                let b = self.unit_block(body);
                self.loops.pop();
                mk(H::While(Box::new(c), b), Type::Unit)
            }
            A::Loop(body) => {
                self.loops.push(false);
                let b = self.unit_block(body);
                let has_break = self.loops.pop().unwrap();
                mk(H::Loop(b), if has_break { Type::Unit } else { Type::Never })
            }
            A::For(var, iter, body) => self.for_loop(var, iter, body, span),
            A::Block(b) => {
                let b = self.block(b, expected);
                let ty = b.ty.clone();
                mk(H::Block(b), ty)
            }
            A::Match(scrut, arms, broken) => self.match_expr(scrut, arms, *broken, expected, span),
            A::Return(v) => {
                if self.in_defer {
                    self.error(span, "`return` can't be used in a deferred statement");
                }
                let ret = self.ret.clone();
                let v = match v {
                    Some(v) => {
                        if ret == Type::Unit {
                            // `return f();` with f returning nothing is fine.
                            let x = self.expr(v, None);
                            if !matches!(x.ty, Type::Unit | Type::Never | Type::Error) {
                                self.error(v.span, "this function returns nothing, so `return` takes no value");
                            }
                            Some(Box::new(x))
                        } else {
                            Some(Box::new(self.expr_as(v, &ret)))
                        }
                    }
                    None => {
                        if ret != Type::Unit && !ret.is_flexible() {
                            let msg = format!("`return` needs a value of type {}", self.show(&ret));
                            self.error(span, msg);
                        }
                        None
                    }
                };
                mk(H::Return(v), Type::Never)
            }
            A::Break | A::Continue => {
                let is_break = matches!(e.kind, A::Break);
                match self.loops.last_mut() {
                    Some(seen) => {
                        if is_break {
                            *seen = true;
                        }
                    }
                    None => {
                        let w = if is_break { "break" } else { "continue" };
                        if self.in_defer {
                            self.error(span, format!("`{w}` can't leave a deferred statement"));
                        } else {
                            self.error(span, format!("`{w}` outside of a loop"));
                        }
                    }
                }
                mk(if is_break { H::Break } else { H::Continue }, Type::Never)
            }
            A::Null => match expected {
                Some(t @ (Type::Ptr(_) | Type::Fn(..))) => mk(H::Null, t.clone()),
                _ => {
                    self.error(span, "can't tell which pointer or function type `null` is here; give the variable a type");
                    err_expr(span)
                }
            },
            A::AddrOf(x) => {
                let hint = match expected {
                    Some(Type::Ptr(t)) => Some((**t).clone()),
                    _ => None,
                };
                let p = self.expr(x, hint.as_ref());
                match (&p.kind, &p.ty) {
                    (_, Type::Never) => p,
                    (_, Type::Error) => err_expr(span),
                    (H::RegRead(_), _) => {
                        self.error(x.span, "a device register has no address to point to (each use reads the register)");
                        err_expr(span)
                    }
                    (H::Local(_) | H::Field(..) | H::Index(..) | H::Deref(_), _) => {
                        self.check_mutable(&p, x.span, "take the address of");
                        let ty = Type::Ptr(Box::new(p.ty.clone()));
                        mk(H::AddrOf(Box::new(p)), ty)
                    }
                    _ => {
                        self.error(x.span, "cannot take the address of a temporary value; store it in a `var` first");
                        err_expr(span)
                    }
                }
            }
            A::Deref(x) => {
                let hint = expected.map(|t| Type::Ptr(Box::new(t.clone())));
                let p = self.expr(x, hint.as_ref());
                match &p.ty {
                    Type::Ptr(t) => {
                        let t = (**t).clone();
                        mk(H::Deref(Box::new(p)), t)
                    }
                    Type::Never => p,
                    Type::Error => err_expr(span),
                    t => {
                        let msg = format!("cannot dereference a value of type {} (not a pointer)", self.show(t));
                        self.error(span, msg);
                        err_expr(span)
                    }
                }
            }
            A::Alloc(te, n) => {
                let t = self.g.resolve_type(te, self.diags);
                let n = n.as_ref().map(|n| {
                    let v = self.expr(n, None);
                    self.require_int(&v, n.span, "a length");
                    Box::new(v)
                });
                match (&t, &n) {
                    (Type::Slice(e), Some(_)) if !self.check_size(&e.clone(), te.span) => err_expr(span),
                    (Type::Slice(_), Some(_)) => mk(H::Alloc(n), t),
                    (Type::Slice(_), None) => {
                        self.error(span, "`alloc([]T, n)` needs the number of elements");
                        err_expr(span)
                    }
                    (_, Some(_)) => {
                        let msg = format!("`alloc(T, n)` needs a slice type `[]T`, not {}", self.show(&t));
                        self.error(te.span, msg);
                        err_expr(span)
                    }
                    (_, None) if !self.check_size(&t, te.span) => err_expr(span),
                    (_, None) => mk(H::Alloc(None), Type::Ptr(Box::new(t))),
                }
            }
            A::Int(_) => unreachable!("integer literals are handled above"),
        }
    }

    fn slice_bound(&mut self, x: &Option<Box<ast::Expr>>) -> Option<Box<hir::Expr>> {
        x.as_ref().map(|x| {
            let v = self.expr(x, None);
            self.require_int(&v, x.span, "a slice bound");
            Box::new(v)
        })
    }

    /// A loop body: its value, if any, is discarded, as in Rust it must be ().
    fn unit_block(&mut self, b: &ast::Block) -> hir::Block {
        let blk = self.block(b, Some(&Type::Unit));
        if !matches!(blk.ty, Type::Unit | Type::Never | Type::Error) {
            let at = b.tail.as_ref().map_or(b.span, |t| t.span);
            let msg = format!("a loop body can't produce a value (found {}); add `;`", self.show(&blk.ty));
            self.error(at, msg);
        }
        blk
    }

    /// An integer literal of value `v` given type `t`, with a range check.
    fn int_literal(&mut self, v: i128, t: IntTy, span: Span) -> hir::Expr {
        let (lo, hi) = t.range();
        if v < lo || v > hi {
            self.error(span, format!("literal {v} is out of range for {} ({lo}..={hi})", t.name()));
            return err_expr(span);
        }
        hir::Expr { kind: H::Int(v as i64 as u64), ty: Type::Int(t), span }
    }

    fn struct_lit(&mut self, name: &ast::Ident, fields: &[(ast::Ident, ast::Expr)], span: Span) -> hir::Expr {
        let Some(&id) = self.g.struct_ids.get(&name.name) else {
            if let Some(&eid) = self.g.enum_ids.get(&name.name) {
                let e = &self.g.enums[eid];
                let ex = format!("{}.{}", e.name, e.variants.first().map_or("Name", |v| v.name.as_str()));
                self.error(name.span, format!("`{}` is an enum, not a struct; its values are variants such as `{ex}`", name.name));
            } else if !self.g.broken.contains(&name.name) {
                self.error(name.span, format!("unknown struct `{}`", name.name));
            }
            for (_, v) in fields {
                self.expr(v, None);
            }
            return err_expr(span);
        };
        let def = &self.g.structs[id];
        let mut seen = vec![false; def.fields.len()];
        let mut out = Vec::new();
        for (f, v) in fields {
            match def.fields.iter().position(|(n, _)| *n == f.name) {
                Some(i) => {
                    if seen[i] {
                        self.error(f.span, format!("field `{}` is given twice", f.name));
                    }
                    seen[i] = true;
                    let t = def.fields[i].1.clone();
                    out.push((i, self.expr_as(v, &t)));
                }
                None => {
                    let msg = format!("struct `{}` has no field `{}`", def.name, f.name);
                    self.error(f.span, msg);
                    self.expr(v, None);
                }
            }
        }
        let missing: Vec<_> = def
            .fields
            .iter()
            .zip(&seen)
            .filter(|(_, s)| !**s)
            .map(|((n, _), _)| format!("`{n}`"))
            .collect();
        if !missing.is_empty() {
            let msg = format!("missing field{} {} in `{}` literal", if missing.len() > 1 { "s" } else { "" }, missing.join(", "), def.name);
            self.error(span, msg);
        }
        hir::Expr { kind: H::StructLit(out), ty: Type::Struct(id), span }
    }

    fn unary(&mut self, op: UnOp, x: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        let v = self.expr(x, expected);
        let ty = v.ty.clone();
        match (op, &ty) {
            (_, t) if t.is_flexible() => {}
            (UnOp::Neg, Type::Int(t)) if t.signed() => {}
            (UnOp::Neg, Type::Int(t)) => {
                self.error(span, format!("cannot negate a value of unsigned type {}", t.name()));
            }
            (UnOp::Not, Type::Int(_) | Type::Bool) => {}
            (op, t) => {
                let what = if op == UnOp::Neg { "negate" } else { "apply `!` to" };
                let msg = format!("cannot {what} a value of type {}", self.show(t));
                self.error(span, msg);
                return err_expr(span);
            }
        }
        hir::Expr { kind: H::Unary(op, Box::new(v)), ty, span }
    }

    fn binary(&mut self, op: BinOp, l: &ast::Expr, r: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        match op {
            BinOp::LogAnd | BinOp::LogOr => {
                let a = self.expr_as(l, &Type::Bool);
                let b = self.expr_as(r, &Type::Bool);
                mk(H::Binary(op, Box::new(a), Box::new(b)), Type::Bool)
            }
            BinOp::Shl | BinOp::Shr => {
                let a = self.expr(l, expected.filter(|t| t.is_int()));
                let b = self.expr(r, None);
                self.require_int(&a, l.span, &format!("the left operand of `{}`", op.symbol()));
                self.require_int(&b, r.span, "a shift amount");
                let ty = a.ty.clone();
                mk(H::Binary(op, Box::new(a), Box::new(b)), ty)
            }
            _ => {
                // Both operands have one type. A side made only of literals
                // takes the other side's type.
                let cmp = op.is_comparison();
                let hint = if cmp { None } else { expected.filter(|t| t.is_int() || **t == Type::Bool) };
                let (a, b) = if literal_like(l) && !literal_like(r) {
                    let b = self.expr(r, hint);
                    let a = self.operand_like(l, &b, hint);
                    (a, b)
                } else {
                    let a = self.expr(l, hint);
                    let b = self.operand_like(r, &a, hint);
                    (a, b)
                };
                let t = if a.ty.is_flexible() { b.ty.clone() } else { a.ty.clone() };
                if !self.compatible(&b.ty, &a.ty) && !self.compatible(&a.ty, &b.ty) {
                    // `as` helps between integers (and from a C-like enum).
                    let castable = |t: &Type| t.is_int() || matches!(t, Type::Bool | Type::Enum(_));
                    let hint = if castable(&a.ty) && castable(&b.ty) { " (convert one with `as`)" } else { "" };
                    let msg = format!("mismatched types for `{}`: {} and {}{hint}", op.symbol(), self.show(&a.ty), self.show(&b.ty));
                    self.error(span, msg);
                    return err_expr(span);
                }
                let ok = match op {
                    BinOp::Eq | BinOp::Ne => {
                        t.is_int() || matches!(t, Type::Bool | Type::Ptr(_) | Type::Fn(..) | Type::Enum(_))
                    }
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => t.is_int(),
                    BinOp::And | BinOp::Or | BinOp::Xor => t.is_int() || t == Type::Bool,
                    _ => t.is_int(),
                };
                if !ok && !t.is_flexible() {
                    let msg = format!("operator `{}` can't be applied to {}", op.symbol(), self.show(&t));
                    let d = Diag::error(span, msg);
                    let d = match &t {
                        Type::Tagged(_) if matches!(op, BinOp::Eq | BinOp::Ne) => {
                            d.note(None, "an enum whose variants hold values can't be compared; use `match`")
                        }
                        _ => d,
                    };
                    self.diags.push(d);
                    return err_expr(span);
                }
                let ty = if cmp { Type::Bool } else { t };
                mk(H::Binary(op, Box::new(a), Box::new(b)), ty)
            }
        }
    }

    /// Check the second operand with the first operand's type as the hint.
    fn operand_like(&mut self, e: &ast::Expr, other: &hir::Expr, hint: Option<&Type>) -> hir::Expr {
        if other.ty.is_flexible() {
            self.expr(e, hint)
        } else {
            let t = other.ty.clone();
            self.expr(e, Some(&t))
        }
    }

    fn cast(&mut self, x: &ast::Expr, te: &ast::TypeExpr, span: Span) -> hir::Expr {
        let target = self.g.resolve_type(te, self.diags);
        // A literal operand takes the target type when it fits, else i64 (or
        // u64 above i64's range): `300 as u8` is 44, `-1 as u64` is all ones.
        let v = if let Some(n) = literal_value(x) {
            let t = match target.int() {
                Some(t) if n >= t.range().0 && n <= t.range().1 => t,
                _ if n > i64::MAX as i128 => IntTy::U64,
                _ => IntTy::I64,
            };
            self.int_literal(n, t, x.span)
        } else {
            self.expr(x, None)
        };
        let ok = match (&v.ty, &target) {
            (a, b) if a.is_flexible() || b.is_flexible() => true,
            (Type::Int(_) | Type::Bool | Type::Enum(_), Type::Int(_)) => true,
            (Type::Bool, Type::Bool) => true,
            _ => false,
        };
        if !ok {
            let msg = format!(
                "cannot cast {} to {} (`as` converts integers, bools and C-like enums to integers)",
                self.show(&v.ty),
                self.show(&target)
            );
            self.error(span, msg);
            return err_expr(span);
        }
        hir::Expr { kind: H::Cast(Box::new(v)), ty: target, span }
    }

    fn call(&mut self, callee: &ast::Expr, args: &[ast::Expr], span: Span) -> hir::Expr {
        // `Dev.reg.trigger()`.
        if let A::Field(base, m) = &callee.kind
            && m.name == "trigger"
        {
            match self.reg_path(base) {
                RegPath::No => {}
                RegPath::Bad => return err_expr(span),
                RegPath::Reg(r, f) => return self.trigger(r, f, args, base.span, span),
            }
        }
        // `Enum.Variant(values)`.
        if let A::Field(base, variant) = &callee.kind
            && let Some(eid) = self.enum_name(base)
        {
            return self.variant(eid, variant, Some(args), span);
        }
        if let A::Name(name) = &callee.kind {
            if let Some(id) = self.lookup(name) {
                let ty = self.locals[id].ty.clone();
                if !matches!(ty, Type::Fn(..)) && !ty.is_flexible() {
                    let msg = format!("`{name}` is a variable of type {}, not a function", self.show(&ty));
                    self.error(callee.span, msg);
                    for a in args {
                        self.expr(a, None);
                    }
                    return err_expr(span);
                }
                // A function value in a variable: an indirect call, below.
            } else {
                return self.named_call(name, callee.span, args, span);
            }
        }
        let f = self.expr(callee, None);
        let (params, ret) = match &f.ty {
            Type::Fn(ps, r) => (ps.clone(), (**r).clone()),
            Type::Never | Type::Error => {
                let vals = args.iter().map(|a| self.expr(a, None)).collect();
                let ty = f.ty.clone();
                return hir::Expr { kind: H::CallIndirect(Box::new(f), vals), ty, span };
            }
            t => {
                let msg = format!("cannot call a value of type {} (not a function)", self.show(t));
                self.error(callee.span, msg);
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
        };
        let what = match &callee.kind {
            A::Name(n) => format!("`{n}`"),
            _ => format!("this function value ({})", self.show(&f.ty)),
        };
        match self.args(&params, args, &what, None, span) {
            Some(vals) => hir::Expr { kind: H::CallIndirect(Box::new(f), vals), ty: ret, span },
            None => err_expr(span),
        }
    }

    /// Check call arguments against parameter types. None after a wrong
    /// argument count (reported, naming the callee as `what`).
    fn args(&mut self, params: &[Type], args: &[ast::Expr], what: &str, decl: Option<Span>, span: Span) -> Option<Vec<hir::Expr>> {
        if args.len() != params.len() {
            let msg = format!(
                "{what} takes {} argument{} but {} {} given",
                params.len(),
                if params.len() == 1 { "" } else { "s" },
                args.len(),
                if args.len() == 1 { "was" } else { "were" }
            );
            let d = Diag::error(span, msg);
            self.diags.push(match decl {
                Some(at) => d.note(Some(at), "the function is declared here"),
                None => d,
            });
        }
        let mut out = Vec::new();
        for (i, a) in args.iter().enumerate() {
            out.push(match params.get(i) {
                Some(t) => self.expr_as(a, t),
                None => self.expr(a, None),
            });
        }
        if out.len() != params.len() { None } else { Some(out) }
    }

    /// A call of a name that isn't a local: a built-in or a top-level
    /// function.
    fn named_call(&mut self, name: &str, name_span: Span, args: &[ast::Expr], span: Span) -> hir::Expr {
        if name == "print" {
            let mut out = Vec::new();
            for a in args {
                let x = self.expr(a, None);
                if !printable(&x.ty) {
                    let msg = format!("`print` takes integers, bools, strings and C-like enums, not {}", self.show(&x.ty));
                    self.error(a.span, msg);
                }
                out.push(x);
            }
            return hir::Expr { kind: H::Print(out), ty: Type::Unit, span };
        }
        if matches!(name, "free" | "append" | "panic") {
            return self.memory_builtin(name, args, span);
        }
        let Some(&id) = self.g.func_ids.get(name) else {
            if self.g.struct_ids.contains_key(name) || self.g.enum_ids.contains_key(name) {
                self.error(name_span, format!("`{name}` is a type, not a function"));
            } else if !self.g.broken.contains(&name.to_string()) {
                self.error(name_span, format!("unknown function `{name}`"));
            }
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        };
        let sig = &self.g.funcs[id];
        let params = sig.params.clone();
        let ret = sig.ret.clone();
        let decl = sig.span;
        match self.args(&params, args, &format!("`{name}`"), Some(decl), span) {
            Some(vals) => hir::Expr { kind: H::Call(id, vals), ty: ret, span },
            None => err_expr(span),
        }
    }

    /// Is `e` the name of an enum (and not of a local)? Then `e.X` is a
    /// variant.
    fn enum_name(&self, e: &ast::Expr) -> Option<usize> {
        match &e.kind {
            A::Name(n) if self.lookup(n).is_none() => self.g.enum_ids.get(n).copied(),
            _ => None,
        }
    }

    /// The variant `name` of enum `eid`, or None (reported).
    fn find_variant(&mut self, eid: usize, name: &ast::Ident) -> Option<usize> {
        let def = &self.g.enums[eid];
        if let Some(i) = def.variants.iter().position(|v| v.name == name.name) {
            return Some(i);
        }
        let names: Vec<_> = def.variants.iter().map(|v| v.name.as_str()).collect();
        let msg = format!("enum `{}` has no variant `{}`", def.name, name.name);
        let note = format!("its variants are: {}", names.join(", "));
        self.diags.push(Diag::error(name.span, msg).note(None, note));
        None
    }

    /// `Enum.Variant` (args None) or `Enum.Variant(args)`.
    fn variant(&mut self, eid: usize, name: &ast::Ident, args: Option<&[ast::Expr]>, span: Span) -> hir::Expr {
        let Some(vi) = self.find_variant(eid, name) else {
            for a in args.unwrap_or(&[]) {
                self.expr(a, None);
            }
            return err_expr(span);
        };
        let def = &self.g.enums[eid];
        let full = format!("{}.{}", def.name, name.name);
        let fields = def.variants[vi].fields.clone();
        let ty = def.ty(eid);
        let n = fields.len();
        let vals = match args {
            None if n > 0 => {
                let tys: Vec<String> = fields.iter().map(|t| self.show(t)).collect();
                let msg = format!(
                    "`{full}` holds {n} value{} ({}); give {}: `{full}(...)`",
                    if n == 1 { "" } else { "s" },
                    tys.join(", "),
                    if n == 1 { "it" } else { "them" }
                );
                self.error(span, msg);
                return err_expr(span);
            }
            None => Vec::new(),
            Some(args) if n == 0 => {
                self.error(span, format!("`{full}` holds no values; write it without `()`"));
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
            Some(args) => {
                if args.len() != n {
                    let msg = format!(
                        "`{full}` holds {n} value{} but {} {} given",
                        if n == 1 { "" } else { "s" },
                        args.len(),
                        if args.len() == 1 { "was" } else { "were" }
                    );
                    self.error(span, msg);
                }
                let mut out = Vec::new();
                for (i, a) in args.iter().enumerate() {
                    out.push(match fields.get(i) {
                        Some(t) => self.expr_as(a, t),
                        None => self.expr(a, None),
                    });
                }
                if args.len() != n {
                    return err_expr(span);
                }
                out
            }
        };
        hir::Expr { kind: H::Variant(eid, vi, vals), ty, span }
    }

    // ---- match ---------------------------------------------------------

    fn match_expr(&mut self, scrut: &ast::Expr, arms: &[ast::Arm], broken: bool, expected: Option<&Type>, span: Span) -> hir::Expr {
        let s = self.expr(scrut, None);
        let sty = s.ty.clone();
        let matchable = sty.is_int() || matches!(sty, Type::Bool | Type::Enum(_) | Type::Tagged(_)) || sty.is_flexible();
        if !matchable {
            let msg = format!("can't match on a value of type {} (match works on integers, bools and enums)", self.show(&sty));
            let d = Diag::error(scrut.span, msg);
            let d = match &sty {
                Type::Ptr(t) if t.enum_id().is_some() => d.note(None, "dereference the pointer: `match *p { ... }`"),
                _ => d,
            };
            self.diags.push(d);
        }
        // Without an expected type, the arms that aren't just literals are
        // checked first, and the first of them with a value sets the type,
        // so `match x { 0 => 1, _ => y }` with y: u8 is u8.
        let mut order: Vec<usize> = (0..arms.len()).collect();
        if expected.is_none() {
            order.sort_by_key(|&k| literal_like(&arms[k].body));
        }
        let mut want: Option<Type> = expected.cloned();
        let mut ty: Option<Type> = None;
        let mut bad_types = false;
        let mut pat_errors = broken;
        let mut out: Vec<Option<hir::Arm>> = arms.iter().map(|_| None).collect();
        for k in order {
            let arm = &arms[k];
            self.scopes.push(HashMap::new());
            let multi = arm.pats.len() > 1;
            let before = self.diags.list.len();
            let pats: Vec<hir::Pat> = arm.pats.iter().map(|p| self.pattern(p, &sty, matchable, multi)).collect();
            pat_errors |= self.diags.list.len() > before;
            let guard = arm.guard.as_ref().map(|g| self.expr_as(g, &Type::Bool));
            let body = self.expr(&arm.body, want.as_ref());
            self.scopes.pop();
            if body.ty != Type::Never {
                match &ty {
                    None => ty = Some(body.ty.clone()),
                    Some(t) if !self.compatible(&body.ty, t) && !self.compatible(t, &body.ty) => {
                        let msg = format!("match arms have different types: {} and {}", self.show(t), self.show(&body.ty));
                        self.error(arm.body.span, msg);
                        bad_types = true;
                    }
                    Some(t) if t.is_flexible() => ty = Some(body.ty.clone()),
                    Some(_) => {}
                }
                if want.as_ref().is_none_or(|w| w.is_flexible()) && !body.ty.is_flexible() {
                    want = Some(body.ty.clone());
                }
            }
            out[k] = Some(hir::Arm { pats, guard, body });
        }
        let out: Vec<hir::Arm> = out.into_iter().map(Option::unwrap).collect();
        // A pattern that failed to check became `_`: don't report
        // coverage on top of its error.
        if matchable && !sty.is_flexible() && !pat_errors {
            self.check_coverage(&sty, arms, &out, span);
        }
        let ty = if bad_types {
            Type::Error
        } else {
            match ty {
                Some(t) => t,
                None if arms.is_empty() => Type::Error,
                None => Type::Never,
            }
        };
        hir::Expr { kind: H::Match(Box::new(s), out), ty, span }
    }

    /// Check a pattern against the scrutinee type `sty`, declaring its
    /// bindings in the current scope.
    fn pattern(&mut self, p: &ast::Pattern, sty: &Type, matchable: bool, multi: bool) -> hir::Pat {
        let skip = !matchable || sty.is_flexible();
        let no_bind = |c: &mut Self, at: Span| {
            if multi {
                c.error(at, "a pattern with `|` alternatives can't bind names; use `_`");
            }
        };
        match &p.kind {
            ast::PatKind::Wild => hir::Pat::Wild,
            ast::PatKind::Bind(id) => {
                no_bind(self, id.span);
                if let Some(eid) = sty.enum_id().filter(|_| !skip) {
                    let e = &self.g.enums[eid];
                    if e.variants.iter().any(|v| v.name == id.name) {
                        let msg = format!(
                            "`{}` here is a new name that matches every value, not the variant; write `{}.{}`",
                            id.name, e.name, id.name
                        );
                        self.error(id.span, msg);
                    }
                }
                let ty = if skip { Type::Error } else { sty.clone() };
                hir::Pat::Bind(self.declare(&id.name, ty, false, id.span))
            }
            ast::PatKind::Int(v) => match sty {
                _ if skip => hir::Pat::Wild,
                Type::Int(t) => {
                    let (lo, hi) = t.range();
                    if *v < lo || *v > hi {
                        self.error(p.span, format!("literal {v} is out of range for {} ({lo}..={hi})", t.name()));
                    }
                    hir::Pat::Int(*v as i64 as u64)
                }
                t => {
                    let msg = format!("mismatched types: the value is {}, but this pattern is an integer", self.show(t));
                    self.error(p.span, msg);
                    hir::Pat::Wild
                }
            },
            ast::PatKind::Bool(b) => match sty {
                _ if skip => hir::Pat::Wild,
                Type::Bool => hir::Pat::Bool(*b),
                t => {
                    let msg = format!("mismatched types: the value is {}, but this pattern is a bool", self.show(t));
                    self.error(p.span, msg);
                    hir::Pat::Wild
                }
            },
            ast::PatKind::Variant { enum_name, variant, fields } => {
                let Some(&eid) = self.g.enum_ids.get(&enum_name.name) else {
                    if !self.g.broken.contains(&enum_name.name) {
                        self.error(enum_name.span, format!("unknown enum `{}`", enum_name.name));
                    }
                    self.bind_all_as_error(fields);
                    return hir::Pat::Wild;
                };
                let vi = self.find_variant(eid, variant);
                if !skip && sty.enum_id() != Some(eid) {
                    let msg = format!(
                        "mismatched types: the value is {}, but this pattern is a variant of `{}`",
                        self.show(sty),
                        enum_name.name
                    );
                    let d = Diag::error(p.span, msg);
                    let d = match sty {
                        Type::Ptr(t) if t.enum_id() == Some(eid) => d.note(None, "dereference the pointer: `match *p { ... }`"),
                        _ => d,
                    };
                    self.diags.push(d);
                    self.bind_all_as_error(fields);
                    return hir::Pat::Wild;
                }
                let Some(vi) = vi else {
                    self.bind_all_as_error(fields);
                    return hir::Pat::Wild;
                };
                let def = &self.g.enums[eid];
                let full = format!("{}.{}", def.name, def.variants[vi].name);
                let ftys = def.variants[vi].fields.clone();
                let n = ftys.len();
                let given = fields.as_ref().map_or(0, Vec::len);
                match fields {
                    None if n > 0 => {
                        let blanks = vec!["_"; n].join(", ");
                        let msg = format!(
                            "`{full}` holds {n} value{}; match them with names or `_`: `{full}({blanks})`",
                            if n == 1 { "" } else { "s" }
                        );
                        self.error(p.span, msg);
                    }
                    Some(_) if n == 0 => {
                        self.error(p.span, format!("`{full}` holds no values; write it without `()`"));
                    }
                    Some(_) if given != n => {
                        let msg = format!(
                            "`{full}` holds {n} value{}, but the pattern has {given}",
                            if n == 1 { "" } else { "s" }
                        );
                        self.error(p.span, msg);
                    }
                    _ => {}
                }
                let mut binds = Vec::new();
                let mut seen: Vec<&str> = Vec::new();
                for (i, f) in fields.iter().flatten().enumerate() {
                    binds.push(f.as_ref().map(|id| {
                        no_bind(self, id.span);
                        if seen.contains(&id.name.as_str()) {
                            self.error(id.span, format!("`{}` is bound twice in this pattern", id.name));
                        }
                        seen.push(&id.name);
                        let ty = ftys.get(i).cloned().unwrap_or(Type::Error);
                        self.declare(&id.name, ty, false, id.span)
                    }));
                }
                if given != n {
                    // Reported above; keep lowering's view consistent.
                    return hir::Pat::Wild;
                }
                hir::Pat::Variant(vi, binds)
            }
        }
    }

    /// Declare a pattern's names with the Error type after a bad pattern,
    /// so the arm's uses of them aren't reported as unknown.
    fn bind_all_as_error(&mut self, fields: &Option<Vec<Option<ast::Ident>>>) {
        for id in fields.iter().flatten().flatten() {
            self.declare(&id.name, Type::Error, false, id.span);
        }
    }

    /// Unreachable arms and exhaustiveness. Only arms without a guard count
    /// as covering their patterns.
    fn check_coverage(&mut self, sty: &Type, arms: &[ast::Arm], out: &[hir::Arm], span: Span) {
        let eid = sty.enum_id();
        let nvariants = eid.map_or(0, |e| self.g.enums[e].variants.len());
        let mut variants = vec![false; nvariants];
        let mut bools = [false; 2];
        let mut ints: Vec<u64> = Vec::new();
        let mut all = false;
        for (a, h) in arms.iter().zip(out) {
            // What this arm's alternatives cover, on top of the arms above:
            // an alternative repeating an earlier one is never reached either.
            let (mut v2, mut b2, mut i2, mut all2) = (variants.clone(), bools, ints.clone(), all);
            for (p, hp) in a.pats.iter().zip(&h.pats) {
                let already = match hp {
                    _ if all2 => Some("an earlier pattern matches every value".to_string()),
                    hir::Pat::Variant(i, _) if v2[*i] => {
                        let e = &self.g.enums[eid.unwrap()];
                        Some(format!("`{}.{}` is already matched above", e.name, e.variants[*i].name))
                    }
                    hir::Pat::Bool(b) if b2[*b as usize] => Some(format!("`{b}` is already matched above")),
                    hir::Pat::Int(v) if i2.contains(v) => Some("this value is already matched above".to_string()),
                    _ => None,
                };
                if let Some(why) = already {
                    self.error(p.span, format!("this pattern is never reached: {why}"));
                }
                match hp {
                    hir::Pat::Wild | hir::Pat::Bind(_) => all2 = true,
                    hir::Pat::Variant(i, _) => v2[*i] = true,
                    hir::Pat::Bool(b) => b2[*b as usize] = true,
                    hir::Pat::Int(v) => i2.push(*v),
                }
            }
            // Only an arm without a guard covers its patterns.
            if h.guard.is_none() {
                (variants, bools, ints, all) = (v2, b2, i2, all2);
            }
        }
        if all {
            return;
        }
        match sty {
            Type::Enum(e) | Type::Tagged(e) => {
                let def = &self.g.enums[*e];
                let missing: Vec<String> = def
                    .variants
                    .iter()
                    .zip(&variants)
                    .filter(|(_, c)| !**c)
                    .map(|(v, _)| format!("`{}.{}`", def.name, v.name))
                    .collect();
                if !missing.is_empty() {
                    let msg = format!(
                        "non-exhaustive match: missing variant{} {}",
                        if missing.len() == 1 { "" } else { "s" },
                        missing.join(", ")
                    );
                    self.diags.push(Diag::error(span, msg).note(None, "add an arm for each, or a `_` arm"));
                }
            }
            Type::Bool => {
                if !(bools[0] && bools[1]) {
                    let m = if bools[0] { "true" } else if bools[1] { "false" } else { "true` and `false" };
                    self.error(span, format!("non-exhaustive match: `{m}` not covered"));
                }
            }
            _ => {
                let msg = format!("non-exhaustive match on {}: add a `_` arm for the other values", self.show(sty));
                self.error(span, msg);
            }
        }
    }

    fn for_loop(&mut self, var: &ast::Ident, iter: &ForIter, body: &ast::Block, span: Span) -> hir::Expr {
        let mk = |kind| hir::Expr { kind, ty: Type::Unit, span };
        match iter {
            ForIter::Range(lo, hi) => {
                let (a, b) = if literal_like(lo) && !literal_like(hi) {
                    let b = self.expr(hi, None);
                    let a = self.operand_like(lo, &b, None);
                    (a, b)
                } else {
                    let a = self.expr(lo, None);
                    let b = self.operand_like(hi, &a, None);
                    (a, b)
                };
                self.require_int(&a, lo.span, "a range bound");
                self.require_int(&b, hi.span, "a range bound");
                if a.ty.is_int() && b.ty.is_int() && a.ty != b.ty {
                    let msg = format!("range bounds have different types: {} and {}", self.show(&a.ty), self.show(&b.ty));
                    self.error(lo.span.to(hi.span), msg);
                }
                let ty = if a.ty.is_flexible() { b.ty.clone() } else { a.ty.clone() };
                self.scopes.push(HashMap::new());
                let id = self.declare(&var.name, ty, false, var.span);
                self.loops.push(false);
                let blk = self.unit_block(body);
                self.loops.pop();
                self.scopes.pop();
                mk(H::ForRange(id, Box::new(a), Box::new(b), blk))
            }
            ForIter::Each(seq) => {
                let s = self.expr(seq, None);
                let elem = match s.ty.elem() {
                    Some(t) => t,
                    None => {
                        if !s.ty.is_flexible() {
                            let msg = format!(
                                "cannot iterate over {} (use an array, slice, str or a range `a..b`)",
                                self.show(&s.ty)
                            );
                            self.error(seq.span, msg);
                        }
                        Type::Error
                    }
                };
                self.scopes.push(HashMap::new());
                let id = self.declare(&var.name, elem, false, var.span);
                self.loops.push(false);
                let blk = self.unit_block(body);
                self.loops.pop();
                self.scopes.pop();
                mk(H::ForEach(id, Box::new(s), blk))
            }
        }
    }
}

// ---- device registers ----------------------------------------------------

/// The consuming-register reads that one evaluation of `e` can make, with
/// their spans. Where control goes one of several ways (`if` branches,
/// `match` arms), each register counts with the way that reads it most.
/// A nested block counts with its value (its tail); its statements, and
/// loop bodies, are counted on their own, statement by statement.
fn consuming_reads(e: &hir::Expr, g: &Globals, out: &mut Vec<(RegId, Span)>) {
    let mut go = |x: &hir::Expr| consuming_reads(x, g, out);
    match &e.kind {
        H::RegRead(a) => {
            if g.regs[a.reg].consuming {
                out.push((a.reg, e.span));
            }
        }
        H::RegWrite(_, v) | H::RegCompound(_, _, v) => go(v),
        H::Unary(_, x)
        | H::Cast(x)
        | H::Field(x, _)
        | H::Len(x)
        | H::Cap(x)
        | H::ArrayRepeat(x, _)
        | H::AddrOf(x)
        | H::Deref(x)
        | H::Free(x)
        | H::Panic(x) => go(x),
        H::Alloc(Some(n)) => go(n),
        H::Append(p, args) => {
            go(p);
            args.iter().for_each(go);
        }
        H::Binary(_, l, r) | H::Index(l, r) => {
            go(l);
            go(r);
        }
        H::Call(_, args) | H::Print(args) | H::ArrayLit(args) | H::Variant(_, _, args) => args.iter().for_each(go),
        H::CallIndirect(f, args) => {
            go(f);
            args.iter().for_each(go);
        }
        H::StructLit(fields) => fields.iter().for_each(|(_, x)| go(x)),
        H::Slice(b, lo, hi) => {
            go(b);
            [lo, hi].into_iter().flatten().for_each(|x| go(x));
        }
        H::Block(b) => {
            if let Some(t) = &b.tail {
                go(t);
            }
        }
        H::If(c, then, els) => {
            go(c);
            let mut a = Vec::new();
            if let Some(t) = &then.tail {
                consuming_reads(t, g, &mut a);
            }
            let mut b = Vec::new();
            if let Some(x) = els {
                consuming_reads(x, g, &mut b);
            }
            out.extend(most_per_reg(vec![a, b]));
        }
        H::While(c, _) => go(c),
        H::ForRange(_, lo, hi, _) => {
            go(lo);
            go(hi);
        }
        H::ForEach(_, seq, _) => go(seq),
        H::Match(x, arms) => {
            go(x);
            // Arm k runs after the guards of the arms before it.
            let mut guards = Vec::new();
            let mut ways = Vec::new();
            for arm in arms {
                if let Some(gd) = &arm.guard {
                    consuming_reads(gd, g, &mut guards);
                }
                let mut w = guards.clone();
                consuming_reads(&arm.body, g, &mut w);
                ways.push(w);
            }
            out.extend(most_per_reg(ways));
        }
        H::Return(Some(x)) => go(x),
        _ => {}
    }
}

/// The reads of alternative ways: for each register, those of the way
/// that reads it most often.
fn most_per_reg(ways: Vec<Vec<(RegId, Span)>>) -> Vec<(RegId, Span)> {
    let mut regs: Vec<RegId> = ways.iter().flatten().map(|(r, _)| *r).collect();
    regs.sort();
    regs.dedup();
    let mut out = Vec::new();
    for r in regs {
        let best = ways.iter().max_by_key(|w| w.iter().filter(|(x, _)| *x == r).count()).unwrap();
        out.extend(best.iter().filter(|(x, _)| *x == r).copied());
    }
    out
}

impl FnChecker<'_> {
    /// Is `e` the name of a device (and not of a local)?
    fn device_name(&self, e: &ast::Expr) -> Option<usize> {
        match &e.kind {
            A::Name(n) if self.lookup(n).is_none() => self.g.device_ids.get(n).copied(),
            _ => None,
        }
    }

    /// The register of device `d` called `name`, or None (reported).
    fn find_reg(&mut self, d: usize, name: &ast::Ident) -> Option<RegId> {
        let dev = &self.g.devices[d];
        if let Some(&r) = dev.regs.iter().find(|&&r| self.g.regs[r].name == name.name) {
            return Some(r);
        }
        let names: Vec<_> = dev.regs.iter().map(|&r| self.g.regs[r].name.as_str()).collect();
        let msg = format!("device `{}` has no register `{}`", dev.name, name.name);
        let note = format!("its registers are: {}", names.join(", "));
        self.diags.push(Diag::error(name.span, msg).note(None, note));
        None
    }

    /// Classify `Dev.reg` and `Dev.reg.field`.
    fn reg_path(&mut self, e: &ast::Expr) -> RegPath {
        let A::Field(base, last) = &e.kind else { return RegPath::No };
        if let Some(d) = self.device_name(base) {
            return match self.find_reg(d, last) {
                Some(r) => RegPath::Reg(r, None),
                None => RegPath::Bad,
            };
        }
        let A::Field(dev, reg) = &base.kind else { return RegPath::No };
        let Some(d) = self.device_name(dev) else { return RegPath::No };
        let Some(r) = self.find_reg(d, reg) else { return RegPath::Bad };
        let def = &self.g.regs[r];
        match def.field(&last.name) {
            Some(f) => RegPath::Reg(r, Some(f)),
            None => {
                let msg = format!("register `{}` has no field `{}`", def.full_name, last.name);
                let d = Diag::error(last.span, msg);
                let d = if def.fields.is_empty() {
                    d.note(None, format!("`{}` has no fields", def.full_name))
                } else {
                    let names: Vec<_> = def.fields.iter().map(|f| f.name.as_str()).collect();
                    d.note(None, format!("its fields are: {}", names.join(", ")))
                };
                self.diags.push(d);
                RegPath::Bad
            }
        }
    }

    /// Under Linux only the registers /dev/klausscpu-mmio allows can be
    /// used; reports the others.
    fn check_linux(&mut self, r: RegId, span: Span) -> bool {
        let def = &self.g.regs[r];
        if !self.opts.linux_mmio || def.linux {
            return true;
        }
        let allowed: Vec<&str> = self.g.regs.iter().filter(|r| r.linux).map(|r| r.full_name.as_str()).collect();
        let msg = format!(
            "`{}` (0x{:X}) can't be used in a klausscpu-linux program: Linux allows only the registers that /dev/klausscpu-mmio whitelists",
            def.full_name, def.addr
        );
        let note = if allowed.is_empty() {
            "no register of this program's devices is marked `linux`".to_string()
        } else {
            format!("the whitelisted registers are: {}", allowed.join(", "))
        };
        // The notes once per compilation.
        let first = !self.diags.list.iter().any(|d| d.msg.contains("/dev/klausscpu-mmio whitelists"));
        let d = Diag::error(span, msg);
        let d = if first {
            d.note(None, note).note(None, "a bare-metal program (`--target klausscpu-none`) can use every register")
        } else {
            d
        };
        self.diags.push(d);
        false
    }

    fn access(&self, r: RegId, f: Option<usize>, ty: Type) -> hir::RegAccess {
        let field = f.map(|f| {
            let fd = &self.g.regs[r].fields[f];
            (fd.lo, fd.width)
        });
        hir::RegAccess { reg: r, field, ty }
    }

    /// The name of a register or field for messages: `Rgb.led1.r`.
    fn reg_name(&self, r: RegId, f: Option<usize>) -> String {
        let def = &self.g.regs[r];
        match f {
            Some(f) => format!("{}.{}", def.full_name, def.fields[f].name),
            None => def.full_name.clone(),
        }
    }

    /// A read of `Dev.reg` or `Dev.reg.field`.
    fn reg_read(&mut self, r: RegId, f: Option<usize>, span: Span) -> hir::Expr {
        if !self.check_linux(r, span) {
            return err_expr(span);
        }
        let def = &self.g.regs[r];
        let name = self.reg_name(r, f);
        if !def.readable {
            let d = Diag::error(span, format!("`{}` is write-only, so `{name}` can't be read", def.full_name));
            let d = if def.trigger { d.note(None, format!("`{}` is a trigger: write it with `{}.trigger()`", def.full_name, def.full_name)) } else { d };
            self.diags.push(d);
            return err_expr(span);
        }
        let ty = match f {
            Some(f) => def.fields[f].ty.clone(),
            None => match def.read {
                Some(side) => Type::Int(side.ty),
                None => {
                    let names: Vec<_> = def.fields.iter().map(|f| format!("`{}.{}`", def.full_name, f.name)).collect();
                    let d = Diag::error(span, format!("`{name}` has no value type, so it can't be read as a whole"));
                    let d = if names.is_empty() { d } else { d.note(None, format!("read one of its fields: {}", names.join(", "))) };
                    self.diags.push(d);
                    return err_expr(span);
                }
            },
        };
        let acc = self.access(r, f, ty.clone());
        hir::Expr { kind: H::RegRead(acc), ty, span }
    }

    /// `Dev.reg = value`, `Dev.reg.field = value` and their `op=` forms.
    fn reg_write(&mut self, r: RegId, f: Option<usize>, value: &ast::Expr, op: Option<BinOp>, pspan: Span, span: Span) -> hir::Expr {
        let def = self.g.regs[r].clone();
        // After an error the value is still checked, with the type it
        // would have had (so a u64 literal isn't reported as out of range
        // for i64).
        let hint = match f {
            Some(fi) => Some(def.fields[fi].ty.clone()),
            None => def.write.or(def.read).map(|s| Type::Int(s.ty)),
        };
        let bad = |c: &mut Self| {
            c.discarded_value(value, hint.clone());
            err_expr(span)
        };
        if !self.check_linux(r, pspan) {
            return bad(self);
        }
        let name = self.reg_name(r, f);
        let full = &def.full_name;
        if !def.writable {
            self.error(pspan, format!("`{full}` is read-only, so `{name}` can't be written"));
            return bad(self);
        }
        if def.trigger {
            self.diags.push(
                Diag::error(pspan, format!("`{full}` is a trigger: any write acts and the value is ignored"))
                    .note(None, format!("write `{full}.trigger();`")),
            );
            return bad(self);
        }
        // What the value must be, and whether the write needs a read first.
        let (ty, width, reads) = match f {
            Some(fi) => {
                let fd = &def.fields[fi];
                (fd.ty.clone(), fd.width, true)
            }
            None => match def.write {
                Some(side) => (Type::Int(side.ty), side.width, op.is_some()),
                None => {
                    let names: Vec<_> = def.fields.iter().map(|f| format!("`{full}.{}`", f.name)).collect();
                    let d = Diag::error(pspan, format!("`{full}` has no value type, so it can't be written as a whole"));
                    let d = if names.is_empty() { d } else { d.note(None, format!("write its fields: {}", names.join(", "))) };
                    self.diags.push(d);
                    return bad(self);
                }
            },
        };
        // A field write (or `op=`) starts from the current value: the shadow
        // copy, or a read of the register.
        if reads && !def.shadowed {
            let what = if f.is_some() { format!("writing the field `{name}`") } else { format!("`{}=` on `{full}`", op.unwrap().symbol()) };
            if !def.readable {
                let note = if f.is_some() {
                    format!("a field write sends the whole register; declare `{full}` `shadowed` so the compiler keeps a copy, or write the whole register")
                } else {
                    format!("`op=` reads the register first; declare `{full}` `shadowed` so the compiler keeps a copy, or write a whole value")
                };
                self.diags.push(Diag::error(pspan, format!("{what} needs the register's current value, but `{full}` is write-only")).note(None, note));
                return bad(self);
            }
            if def.consuming {
                self.diags.push(
                    Diag::error(pspan, format!("{what} would read `{full}` first, but reading it has a side effect (`consuming`)"))
                        .note(None, format!("write the whole register, or declare `{full}` `shadowed`")),
                );
                return bad(self);
            }
            if def.read != def.write && f.is_none() {
                self.error(pspan, format!("`{}=` would read `{full}`, but its reads and writes have different formats", op.unwrap().symbol()));
                return bad(self);
            }
        }
        let v = match op {
            Some(op) => self.compound_operand(op, &ty, value, span),
            None => self.write_value(value, &ty, width, &name, f.is_some()),
        };
        let acc = self.access(r, f, ty);
        let kind = match op {
            Some(op) => H::RegCompound(op, acc, Box::new(v)),
            None => H::RegWrite(acc, Box::new(v)),
        };
        let mut x = hir::Expr { kind, ty: Type::Unit, span };
        if operands_diverge(&x) {
            x.ty = Type::Never;
        }
        x
    }

    /// Check the value of a write that was rejected, so its own errors are
    /// still reported, but not as a literal out of i64's range when its
    /// type isn't known.
    fn discarded_value(&mut self, value: &ast::Expr, hint: Option<Type>) {
        match hint {
            Some(t) => {
                self.expr(value, Some(&t));
            }
            None if literal_like(value) => {}
            None => {
                self.expr(value, None);
            }
        }
    }

    /// The value of a plain write to a register or field of type `ty` and
    /// `width` bits. A constant must fit the width; a 1-bit (bool) field
    /// also takes the literals 0 and 1.
    fn write_value(&mut self, value: &ast::Expr, ty: &Type, width: u32, name: &str, field: bool) -> hir::Expr {
        let what = if field { "field" } else { "register" };
        if *ty == Type::Bool
            && let Some(n) = literal_value(value)
        {
            if n == 0 || n == 1 {
                return hir::Expr { kind: H::Bool(n == 1), ty: Type::Bool, span: value.span };
            }
            self.error(value.span, format!("{n} is too wide for the 1-bit {what} `{name}` (it takes 0, 1, false or true)"));
            return err_expr(value.span);
        }
        let v = self.expr_as(value, ty);
        if let (H::Int(bits), Type::Int(t)) = (&v.kind, ty)
            && width < t.bits()
            && bits >> width != 0
        {
            let max = (1u64 << width) - 1;
            let shown = if t.signed() { (*bits as i64).to_string() } else { bits.to_string() };
            self.error(value.span, format!("{shown} is too wide for the {width}-bit {what} `{name}` (0..={max}, 0x{max:X})"));
            return err_expr(value.span);
        }
        v
    }

    /// `Dev.reg.trigger()`.
    fn trigger(&mut self, r: RegId, f: Option<usize>, args: &[ast::Expr], base: Span, span: Span) -> hir::Expr {
        for a in args {
            self.expr(a, None);
        }
        if !self.check_linux(r, base) {
            return err_expr(span);
        }
        let def = &self.g.regs[r];
        let full = def.full_name.clone();
        if f.is_some() || !def.trigger {
            let d = Diag::error(span, format!("`.trigger()` is for trigger registers, and `{}` isn't one", self.reg_name(r, f)));
            let d = if def.writable && f.is_none() { d.note(None, format!("write a value: `{full} = ...;`")) } else { d };
            self.diags.push(d);
            return err_expr(span);
        }
        if !args.is_empty() {
            self.error(span, "`.trigger()` takes no arguments (the value written doesn't matter)");
            return err_expr(span);
        }
        let ty = Type::Int(IntTy::U64);
        let zero = hir::Expr { kind: H::Int(0), ty: ty.clone(), span };
        let acc = self.access(r, None, ty);
        hir::Expr { kind: H::RegWrite(acc, Box::new(zero)), ty: Type::Unit, span }
    }

    /// Warn when one evaluation of these expressions reads a consuming
    /// register more than once: each read has a side effect.
    fn warn_consuming(&mut self, exprs: &[&hir::Expr]) {
        let mut reads = Vec::new();
        for e in exprs {
            consuming_reads(e, self.g, &mut reads);
        }
        reads.sort_by_key(|(_, s)| s.lo);
        let mut warned: Vec<RegId> = Vec::new();
        for (i, (r, span)) in reads.iter().enumerate() {
            if warned.contains(r) {
                continue;
            }
            if let Some((_, second)) = reads[i + 1..].iter().find(|(r2, _)| r2 == r) {
                warned.push(*r);
                // A block's value is counted on its own and with what
                // contains it: warn once.
                if self.warned_at.contains(&(*r, second.lo)) {
                    continue;
                }
                self.warned_at.push((*r, second.lo));
                let name = self.g.regs[*r].full_name.clone();
                self.diags.push(
                    Diag::warning(*second, format!("`{name}` is read twice here, and each read has a side effect (it is `consuming`)"))
                        .note(Some(*span), "the first read")
                        .note(None, format!("read it once into a variable: `let v = {name};`")),
                );
            }
        }
    }
}
