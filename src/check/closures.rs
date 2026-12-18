//! Closures (milestone J, plan §30): the closure expression checked inside
//! its enclosing function (its body sees the enclosing scopes), then made
//! a struct of what it captures and a function of its body (§30.5.8): the
//! capture walk and modes (§30.5.2), the kind (§30.4.3), the struct, the
//! body function, its type's name; calls of closure values (§30.4.4); and
//! the closure's parameter and result types from what is expected of it
//! (§30.4.5).

use super::*;
use crate::types::{Capture, CaptureMode, ClosureDef, FnKind};

/// Closure bodies get function ids from here while the program is being
/// checked; `check` gives them their places after the named functions and
/// the handlers (`renumber`).
pub(super) const CLOSURE_BASE: usize = 1 << 40;

/// What a closure's context says of it (plan §30.4.5): the parameter
/// types an `Fn`-family bound gives (each known), its result if known,
/// and who gives them, for messages ("`apply`").
#[derive(Clone, Debug)]
pub(super) struct ClosureHint {
    pub params: Vec<Type>,
    pub ret: Option<Type>,
    pub who: String,
}

/// A closure whose body is being checked.
pub(super) struct Frame {
    /// The closures directly inside it so far (their numbers).
    pub count: usize,
    /// Its body's key, `main.{closure#0}`.
    pub key: String,
    /// Its body function's (provisional) id.
    pub body: usize,
    /// While its result type is being worked out (plan §30.4.5): what
    /// its `return`s and `?`s say.
    pub infer: Option<Partial>,
    /// The loops outside it (their labels), which its body can't leave
    /// (plan §30.5.8, JD22).
    pub outer: Vec<Option<String>>,
    /// Its first local: below it, a capture of an enclosing frame's
    /// (milestone LT2x, LD577: a `'static` destination for X2).
    pub start: usize,
}

/// A closure's result type as its `return`s and `?`s have told it so far
/// (plan §30.4.5, JD24).
#[derive(Clone, Debug)]
pub(super) enum Partial {
    Unknown,
    /// An `Option` of a type not known yet (a `?` on an `Option`).
    Option,
    /// A `Result` with this error type, its value not known yet.
    Result(Type),
    Full(Type),
    /// Two answers disagreed: the two, shown.
    Bad(String, String),
    /// An answer had no type (an error was reported: `return None` with
    /// nothing saying which `Option`).
    Errored,
}

/// How the body uses a variable it captures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    Read,
    /// The variable itself is written (assigned, borrowed writably).
    Write,
    /// Something it views is written through it (`*p = 1`, `xs[i] = 0`).
    WriteThrough,
    /// It is used by value and owns memory: moved.
    Move,
}

/// The context of an expression in the capture walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ctx {
    /// Its value is taken (a copy, or a move of an owner).
    Value,
    Read,
    /// It is a place written (or borrowed writably).
    Write,
    /// It is a view through which something is written.
    Through,
}

/// Each use of a variable declared before `start` in `b`: (local, use,
/// where).
fn uses_in(b: &hir::Block, start: LocalId, locals: &[hir::Local], d: &crate::types::Defs) -> Vec<(LocalId, Use, Span)> {
    let mut w = Walk { start, locals, d, out: Vec::new() };
    w.block(b, Ctx::Value);
    w.out
}

/// Does the body `b` of `for x in &v` (milestone V-b, plan §37.10.1, VB30,
/// VB44) write through `x` (the local `x`), or through a view made from it:
/// any use of it but a read (a copy of a writable view counts)?
pub fn writes_through(b: &hir::Block, x: LocalId, locals: &[hir::Local], d: &crate::types::Defs) -> bool {
    uses_in(b, x + 1, locals, d).iter().any(|(id, u, _)| *id == x && *u != Use::Read)
}

struct Walk<'a> {
    start: LocalId,
    locals: &'a [hir::Local],
    d: &'a crate::types::Defs<'a>,
    out: Vec<(LocalId, Use, Span)>,
}

impl Walk<'_> {
    fn owns(&self, t: &Type) -> bool {
        crate::types::owns(t, self.d)
    }

    fn block(&mut self, b: &hir::Block, ctx: Ctx) {
        for s in &b.stmts {
            self.stmt(s);
        }
        if let Some(t) = &b.tail {
            self.expr(t, ctx);
        }
    }

    fn stmt(&mut self, s: &hir::Stmt) {
        match s {
            hir::Stmt::Let(_, x) | hir::Stmt::Expr(x) => self.expr(x, Ctx::Value),
            hir::Stmt::Assign(p, x, _) | hir::Stmt::CompoundAssign(_, p, x) => {
                self.expr(p, Ctx::Write);
                self.expr(x, Ctx::Value);
            }
            hir::Stmt::Defer(s) => self.stmt(s),
        }
    }

    /// The context of a value given on: a writable view is written
    /// through by what takes it.
    fn given(x: &hir::Expr) -> Ctx {
        if matches!(x.ty, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut) | Type::DynPtr(_, View::Mut)) { Ctx::Through } else { Ctx::Value }
    }

    /// A closure type of kind `Fn` (its kind is worked out when it is
    /// made, before any body that captures it).
    fn fn_closure(&self, t: &Type) -> bool {
        crate::types::closure_sig(t, self.d).is_some_and(|(k, _, _)| k == FnKind::Fn)
    }

    /// A type parameter whose strongest `Fn`-family bound is `FnMut` or
    /// `FnOnce` (only such a bound lets a view closure stand for it).
    fn writing_param(&self, t: &Type) -> bool {
        let Type::Param(p) = t else { return false };
        let Some(pd) = self.d.params.get(*p) else { return false };
        let l = &self.d.traits.lang;
        pd.insts.iter().filter_map(|i| l.fn_kind(i.trait_)).max().is_some_and(|k| k != FnKind::Fn)
    }

    /// A view's own context: a write through it is a `Through`.
    fn through(ctx: Ctx) -> Ctx {
        if matches!(ctx, Ctx::Write | Ctx::Through) { Ctx::Through } else { Ctx::Read }
    }

    fn expr(&mut self, e: &hir::Expr, ctx: Ctx) {
        use H::*;
        match &e.kind {
            Local(id) => {
                if *id < self.start {
                    let u = match ctx {
                        Ctx::Value if self.owns(&self.locals[*id].ty) => Use::Move,
                        // A writable view taken as a value (copied into a
                        // local or a literal, given to a function value):
                        // what has it may write through it, so the closure
                        // does (invariant 6, the verification's MINOR 1).
                        // An `Fn` closure only reads through its views,
                        // called, copied or given on (JD58, the third
                        // verification's MINOR 2); an `FnMut` one, or a
                        // type parameter's, as any writable view.
                        Ctx::Value if self.fn_closure(&e.ty) => Use::Read,
                        // A copy of a type parameter bounded `FnMut` or
                        // `FnOnce` (and `Copy`): a view closure that writes
                        // may stand for it, and copies of a view closure
                        // share its views (JD42; the fourth verification's
                        // MINOR 1).
                        Ctx::Value if self.writing_param(&e.ty) => Use::WriteThrough,
                        Ctx::Value if crate::types::view_writes(&e.ty, self.d) => Use::WriteThrough,
                        Ctx::Value | Ctx::Read => Use::Read,
                        Ctx::Write => Use::Write,
                        Ctx::Through => Use::WriteThrough,
                    };
                    self.out.push((*id, u, e.span));
                }
            }
            Int(_) | Float(_) | Bool(_) | Str(_) | Global(_) | IrqDisable | Null | EmptyGrowable | LayoutOf(..) | AssocConst(..) | FuncRef(..) | RegRead(_) | Continue(..) => {}
            Field(b, _) => {
                let c = match ctx {
                    Ctx::Value if self.owns(&e.ty) => Ctx::Value,
                    // A writable view taken out of a captured tuple (the
                    // second verification's MINOR 2): a write through it.
                    Ctx::Value if self.fn_closure(&e.ty) => Ctx::Read,
                    Ctx::Value if self.writing_param(&e.ty) => Ctx::Through,
                    Ctx::Value if crate::types::view_writes(&e.ty, self.d) => Ctx::Through,
                    Ctx::Value => Ctx::Read,
                    c => c,
                };
                self.expr(b, c);
            }
            Index(b, i) => {
                let c = match &b.ty {
                    Type::Array(..) => match ctx {
                        Ctx::Value if self.owns(&e.ty) => Ctx::Value,
                        Ctx::Value => Ctx::Read,
                        c => c,
                    },
                    // A `[dyn]` array's or String's elements: its own.
                    Type::Dyn(_) | Type::String => match ctx {
                        Ctx::Value if self.owns(&e.ty) => Ctx::Value,
                        Ctx::Value => Ctx::Read,
                        c => c,
                    },
                    Type::Ptr(_, View::Own) | Type::Slice(_, View::Own) => match ctx {
                        Ctx::Write | Ctx::Through => Ctx::Write,
                        _ => Ctx::Read,
                    },
                    // Through a view.
                    _ => Self::through(ctx),
                };
                self.expr(b, c);
                self.expr(i, Ctx::Value);
            }
            Deref(x) => {
                let c = match &x.ty {
                    // What a box holds is its own.
                    Type::Ptr(_, View::Own) => match ctx {
                        Ctx::Value if self.owns(&e.ty) => Ctx::Value,
                        Ctx::Write | Ctx::Through => Ctx::Write,
                        _ => Ctx::Read,
                    },
                    _ => Self::through(ctx),
                };
                self.expr(x, c);
            }
            AddrOf(x) => {
                let c = if matches!(e.ty, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut) | Type::DynPtr(_, View::Mut)) { Ctx::Write } else { Ctx::Read };
                self.expr(x, c);
            }
            Retype(x) => {
                let c = if matches!(e.ty, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut) | Type::DynPtr(_, View::Mut)) { Ctx::Write } else { Ctx::Read };
                self.expr(x, c);
            }
            // Milestone Y (plan §36.12's walk table): a trait object is
            // the value it is made from, in the target's context; `box e`
            // moves its operand.
            Unsize(x) => self.expr(x, ctx),
            BoxNew(x) => self.expr(x, Ctx::Value),
            Slice(b, lo, hi, _) => {
                let writable = matches!(e.ty, Type::Slice(_, View::Mut));
                let c = match &b.ty {
                    Type::Array(..) | Type::Dyn(_) | Type::String | Type::Ptr(_, View::Own) | Type::Slice(_, View::Own) => {
                        if writable {
                            Ctx::Write
                        } else {
                            Ctx::Read
                        }
                    }
                    _ => {
                        if writable {
                            Ctx::Through
                        } else {
                            Ctx::Read
                        }
                    }
                };
                self.expr(b, c);
                for x in [lo, hi].into_iter().flatten() {
                    self.expr(x, Ctx::Value);
                }
            }
            Len(x) | Cap(x) | Clone(x) | Panic(x) | WaitShared(x) | WaitPoll(x) => self.expr(x, Ctx::Read),
            Equal(_, a, b) | Order(_, a, b) | Cmp(_, a, b) => {
                self.expr(a, Ctx::Read);
                self.expr(b, Ctx::Read);
            }
            Print(xs, _) => xs.iter().for_each(|x| self.expr(x, Ctx::Read)),
            // A writable view given on (an argument, `append`'s, `swap`'s,
            // `take`'s or an atomic's operand) is written through: the
            // closure is `FnMut` (invariant 6, the core review's M1).
            Take(x) => self.expr(x, Self::given(x)),
            IrqRestore(x) | Free(x) | Drop(x) | Forget(x) | Unary(_, x) | Cast(x) | ArrayRepeat(x, _) | RegWrite(_, x) | RegCompound(_, _, x) => self.expr(x, Ctx::Value),
            Temp(x, _) | MoveOut(x) => self.expr(x, ctx),
            Alloc(n) => {
                if let Some(n) = n {
                    self.expr(n, Ctx::Value);
                }
            }
            Swap(a, b) => {
                self.expr(a, Self::given(a));
                self.expr(b, Self::given(b));
            }
            Binary(_, a, b) => {
                self.expr(a, Ctx::Value);
                self.expr(b, Ctx::Value);
            }
            Reserve(p, n) => {
                self.expr(p, Self::given(p));
                self.expr(n, Ctx::Value);
            }
            Append(p, xs) => {
                self.expr(p, Self::given(p));
                let to_string = matches!(&p.ty, Type::Ptr(t, _) if **t == Type::String);
                xs.iter().for_each(|x| self.expr(x, if to_string { Ctx::Read } else { Ctx::Value }));
            }
            Atomic(_, p, xs, _) => {
                self.expr(p, Self::given(p));
                xs.iter().for_each(|x| self.expr(x, Ctx::Value));
            }
            // A closure inside (milestone J): a writable view it captures is
            // written through only if it writes (its kind); an `Fn` one only
            // reads through it (the second verification's MINOR 1).
            StructLit(fs) if crate::types::is_closure(&e.ty, self.d) => {
                let kind = crate::types::closure_sig(&e.ty, self.d).map(|(k, _, _)| k);
                for (_, x) in fs {
                    let c = if crate::types::view_writes(&x.ty, self.d) {
                        if kind == Some(FnKind::Fn) { Ctx::Read } else { Ctx::Through }
                    } else {
                        Ctx::Value
                    };
                    self.expr(x, c);
                }
            }
            StructLit(fs) => fs.iter().for_each(|(_, x)| self.expr(x, Ctx::Value)),
            // A view closure that writes through its views, called by copy
            // (plan §30.4.4): the call writes through the copy (the caller
            // is `FnMut` too, JD42).
            Call(_, _, xs, _) if xs.first().is_some_and(|r| crate::types::closure_sig(&r.ty, self.d).is_some_and(|(k, _, _)| k != FnKind::Fn) && crate::types::view_like(&r.ty, self.d)) => {
                self.expr(&xs[0], Ctx::Through);
                xs[1..].iter().for_each(|x| self.expr(x, Ctx::Value));
            }
            Call(_, _, xs, _) | DynCall(_, _, xs, _) => xs.iter().for_each(|x| self.expr(x, Self::given(x))),
            ArrayLit(xs) | Variant(_, _, xs) | FloatOp(_, xs) => xs.iter().for_each(|x| self.expr(x, Ctx::Value)),
            CallIndirect(c, xs) => {
                self.expr(c, Ctx::Read);
                xs.iter().for_each(|x| self.expr(x, Ctx::Value));
            }
            RegWait(w) => {
                if let Some(x) = &w.old {
                    self.expr(x, Ctx::Value);
                }
                if let Some((t, _, b)) = &w.within {
                    self.expr(t, Ctx::Value);
                    self.block(b, Ctx::Value);
                }
            }
            If(c, t, els) => {
                self.expr(c, Ctx::Value);
                self.block(t, ctx);
                if let Some(x) = els {
                    self.expr(x, ctx);
                }
            }
            While(c, b) => {
                self.expr(c, Ctx::Value);
                self.block(b, Ctx::Value);
            }
            Loop(b) => self.block(b, Ctx::Value),
            Block(b) => self.block(b, ctx),
            ForRange(_, lo, hi, _, b) => {
                self.expr(lo, Ctx::Value);
                self.expr(hi, Ctx::Value);
                self.block(b, Ctx::Value);
            }
            ForEach(_, s, b) => {
                self.expr(s, Ctx::Read);
                self.block(b, Ctx::Value);
            }
            // `for x in e` over a view (milestone V-b, plan §37.10.1, VB44):
            // `e` is written through when the loop's lend is writable.
            ForEachRef(_, s, b, w) => {
                self.expr(s, if *w { Ctx::Through } else { Ctx::Read });
                self.block(b, Ctx::Value);
            }
            Match(s, arms) => {
                // The scrutinee: moved if an arm binds an owning part by
                // value (or takes it), written if one binds a writable view
                // of a part, else read.
                let mut c = Ctx::Read;
                for a in arms {
                    for p in &a.pats {
                        self.pat_ctx(p, &mut c);
                    }
                }
                self.expr(s, c);
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.expr(g, Ctx::Value);
                    }
                    self.expr(&a.body, ctx);
                }
            }
            Return(x, _) | Break(_, x, _) => {
                if let Some(x) = x {
                    self.expr(x, Ctx::Value);
                }
            }
        }
    }

    fn pat_ctx(&self, p: &hir::Pat, c: &mut Ctx) {
        use hir::{BindMode, Pat};
        let mut one = |id: LocalId, m: BindMode| {
            let t = &self.locals[id].ty;
            match m {
                BindMode::Value if self.owns(t) => *c = Ctx::Value,
                // A writable view bound by value out of a captured value
                // (`let (q, _) = t;`, a `match` arm): written through.
                BindMode::Value if crate::types::view_writes(t, self.d) && *c != Ctx::Value => *c = Ctx::Through,
                BindMode::Take => *c = Ctx::Value,
                BindMode::Address | BindMode::View if matches!(t, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut)) && *c != Ctx::Value => *c = Ctx::Write,
                _ => {}
            }
        };
        match p {
            Pat::Bind(id, m) => one(*id, *m),
            Pat::At(id, m, q) => {
                one(*id, *m);
                self.pat_ctx(q, c);
            }
            Pat::Variant(_, ps) | Pat::Struct(ps) | Pat::Or(ps) => ps.iter().for_each(|q| self.pat_ctx(q, c)),
            _ => {}
        }
    }
}

/// Does `e` mention `return` or `?` for the closure itself (not inside a
/// closure in it)?
fn returns_in(e: &ast::Expr) -> bool {
    let mut found = false;
    ast_walk(e, &mut |x| {
        if matches!(x.kind, A::Return(_) | A::Try(_)) {
            found = true;
        }
    });
    found
}

/// Visit `e` and every expression in it, but not inside closures in it.
fn ast_walk(e: &ast::Expr, f: &mut dyn FnMut(&ast::Expr)) {
    f(e);
    let blk = |b: &ast::Block, f: &mut dyn FnMut(&ast::Expr)| {
        for s in &b.stmts {
            ast_stmt(s, f);
        }
        if let Some(t) = &b.tail {
            ast_walk(t, f);
        }
    };
    match &e.kind {
        A::Closure(_) => {}
        A::Int(_) | A::Float(_) | A::Char(_) | A::Bool(_) | A::Str(_) | A::Name(_) | A::Null | A::Unit | A::Continue(_) | A::Layout(..) | A::Qualified(..) => {}
        A::AddrOf(x) | A::Deref(x) | A::BoxNew(x) | A::Unary(_, x) | A::Try(x) | A::Cast(x, _) | A::Field(x, _) | A::TypeArgs(x, _) => ast_walk(x, f),
        A::Alloc(_, n) => {
            if let Some(n) = n {
                ast_walk(n, f);
            }
        }
        A::StructLit { fields, .. } => fields.iter().for_each(|(_, v)| ast_walk(v, f)),
        A::ArrayLit(xs) | A::Tuple(xs) => xs.iter().for_each(|x| ast_walk(x, f)),
        A::ArrayRepeat(x, y) | A::Binary(_, x, y) | A::Index(x, y) | A::Range(x, y, _) => {
            ast_walk(x, f);
            ast_walk(y, f);
        }
        A::Call(c, xs) => {
            ast_walk(c, f);
            xs.iter().for_each(|x| ast_walk(x, f));
        }
        A::Slice(x, lo, hi, _) => {
            ast_walk(x, f);
            for y in [lo, hi].into_iter().flatten() {
                ast_walk(y, f);
            }
        }
        A::If(c, t, els) | A::IfLet(_, c, t, els) => {
            ast_walk(c, f);
            blk(t, f);
            if let Some(x) = els {
                ast_walk(x, f);
            }
        }
        A::While(_, c, b) | A::WhileLet(_, _, c, b) => {
            ast_walk(c, f);
            blk(b, f);
        }
        A::Loop(_, b) | A::Block(b) | A::Critical(b) | A::Unsafe(b) | A::LabeledBlock(_, b) => blk(b, f),
        A::For(_, _, it, b) => {
            match it {
                ForIter::Range(lo, hi, _, ops) => {
                    ast_walk(lo, f);
                    ast_walk(hi, f);
                    for op in ops {
                        if let ast::RangeOp::StepBy(k, _) = op {
                            ast_walk(k, f);
                        }
                    }
                }
                ForIter::Each(x) => ast_walk(x, f),
            }
            blk(b, f);
        }
        A::Match(x, arms, _) => {
            ast_walk(x, f);
            for a in arms {
                if let Some(g) = &a.guard {
                    ast_walk(g, f);
                }
                ast_walk(&a.body, f);
            }
        }
        A::Return(x) | A::Break(_, x) => {
            if let Some(x) = x {
                ast_walk(x, f);
            }
        }
        A::WaitChange(w) => {
            ast_walk(&w.reg, f);
            if let Some(x) = &w.from {
                ast_walk(x, f);
            }
            if let Some((t, _, b)) = &w.within {
                ast_walk(t, f);
                if let Some(b) = b {
                    blk(b, f);
                }
            }
        }
    }
}

fn ast_stmt(s: &ast::Stmt, f: &mut dyn FnMut(&ast::Expr)) {
    match s {
        ast::Stmt::Let { init, .. } => ast_walk(init, f),
        ast::Stmt::Assign { place, value, .. } => {
            ast_walk(place, f);
            ast_walk(value, f);
        }
        ast::Stmt::Defer(s) => ast_stmt(s, f),
        ast::Stmt::WaitUntil(e, _) => ast_walk(e, f),
        ast::Stmt::Expr { expr, .. } => ast_walk(expr, f),
        ast::Stmt::LetElse { init, els, .. } => {
            ast_walk(init, f);
            if let Some(b) = els {
                for s in &b.stmts {
                    ast_stmt(s, f);
                }
                if let Some(t) = &b.tail {
                    ast_walk(t, f);
                }
            }
        }
    }
}

/// Every local id in `b` (uses, declarations, bindings), mutably.
pub(super) fn each_local_mut(b: &mut hir::Block, f: &mut dyn FnMut(&mut LocalId)) {
    fn stmts(b: &mut hir::Block, f: &mut dyn FnMut(&mut LocalId)) {
        for s in &mut b.stmts {
            let mut s = s;
            while let hir::Stmt::Defer(inner) = s {
                s = inner;
            }
            if let hir::Stmt::Let(id, _) = s {
                f(id);
            }
        }
    }
    fn pat(p: &mut hir::Pat, f: &mut dyn FnMut(&mut LocalId)) {
        use hir::Pat;
        match p {
            Pat::Bind(id, _) => f(id),
            Pat::At(id, _, q) => {
                f(id);
                pat(q, f);
            }
            Pat::Variant(_, ps) | Pat::Struct(ps) | Pat::Or(ps) => ps.iter_mut().for_each(|q| pat(q, f)),
            _ => {}
        }
    }
    stmts(b, f);
    crate::mono::walk_block_mut(b, &mut |e| match &mut e.kind {
        H::Local(id) => f(id),
        H::ForRange(id, _, _, _, b) | H::ForEach(id, _, b) | H::ForEachRef(id, _, b, _) => {
            f(id);
            stmts(b, f);
        }
        H::If(_, b, _) | H::While(_, b) | H::Loop(b) | H::Block(b) => stmts(b, f),
        H::RegWait(w) => {
            if let Some((_, _, b)) = &mut w.within {
                stmts(b, f);
            }
        }
        H::Match(_, arms) => {
            for a in arms {
                a.pats.iter_mut().for_each(|p| pat(p, f));
            }
        }
        _ => {}
    });
}

/// Is `t` built only of `Copy`-bounded type parameters and types that
/// copy (plan §30.5.2, JD34, JD43): a capture of it is copied whatever
/// its size, which only an instance knows.
fn copy_params_only(t: &Type, d: &crate::types::Defs) -> bool {
    crate::types::has_param(t, d) && crate::check::ops::copies(t, d).is_ok()
}

/// The largest a `let` of a `Copy` type a closure copies may be (plan
/// §30.5.2, JD34): two words.
const COPY_MAX: u128 = 16;
/// A view closure larger than this is copied at each call: warned (JD43).
const VIEW_CLOSURE_WARN: u128 = 64;

impl FnChecker<'_> {
    /// `{closure@main.kl:12:15}`: the closure at `span` as messages show
    /// it (plan §30.4.1).
    fn closure_shown(&self, span: Span) -> String {
        let m = self.g.mods.at(span.lo);
        let info = &self.g.mods.list[m];
        let file = std::path::Path::new(&info.path).file_name().map_or_else(|| info.path.clone(), |s| s.to_string_lossy().into_owned());
        let (line, col) = match self.g.texts.iter().rev().find(|(b, _)| *b as u32 <= span.lo) {
            Some((base, text)) => {
                let pos = (span.lo as usize - base).min(text.len());
                let before = &text[..pos];
                let line = before.matches('\n').count() + 1;
                let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
                (line, col)
            }
            None => (0, 0),
        };
        format!("{{closure@{file}:{line}:{col}}}")
    }

    /// The key the next closure's body gets: `main.{closure#0}`, numbered
    /// within its directly enclosing function or closure (plan §30.7).
    fn next_closure_key(&mut self) -> String {
        match self.closures.last_mut() {
            Some(f) => {
                let k = format!("{}.{{closure#{}}}", f.key, f.count);
                f.count += 1;
                k
            }
            None => {
                let k = format!("{}.{{closure#{}}}", self.closure_base, self.closure_count);
                self.closure_count += 1;
                k
            }
        }
    }

    /// A closure expression (plan §30.3–§30.5).
    pub(super) fn closure(&mut self, c: &ast::Closure, expected: Option<&Type>, span: Span) -> hir::Expr {
        let stmt = match self.tail_los.last() {
            Some((depth, lo)) if *depth == self.stmt_los.len() => Some(*lo),
            _ => self.stmt_los.last().copied().flatten(),
        };
        if let Some(lo) = stmt {
            self.g.closure_stmts.borrow_mut().insert(c.head.lo, lo);
        }
        let hint = self.closure_hint.take();
        let fn_want = match expected {
            Some(Type::Fn(ps, r)) => Some((ps.clone(), (**r).clone())),
            _ => None,
        };
        // The parameters' types: written, else the bound's, else the
        // expected function type's.
        let given: Option<(Vec<Type>, String)> = match (&hint, &fn_want) {
            (Some(h), _) => Some((h.params.clone(), h.who.clone())),
            (None, Some((ps, _))) => Some((ps.clone(), "the function type expected".to_string())),
            _ => None,
        };
        if let Some((ps, who)) = &given
            && ps.len() != c.params.len()
        {
            let n = ps.len();
            let names: Vec<String> = (0..n).map(|i| ["x", "y", "z", "w"].get(i).map_or_else(|| format!("a{i}"), |s| s.to_string())).collect();
            let gives = if who.starts_with("the function type") { format!("{who} takes {n}") } else { format!("{who} gives its closure {n}") };
            self.diags.push(
                Diag::error(c.head, format!("this closure takes {} parameter{}, but {gives}: `|{}|`", c.params.len(), if c.params.len() == 1 { "" } else { "s" }, names.join(", "))),
            );
            return err_expr(span);
        }
        let mut params: Vec<Type> = Vec::new();
        for (i, (p, te)) in c.params.iter().enumerate() {
            let given_t = given.as_ref().map(|(ps, _)| ps[i].clone());
            let t = match te {
                Some(te) => {
                    let t = self.resolve_type(te);
                    if let (Some(g), Some((_, who))) = (&given_t, &given)
                        && !t.contains_error()
                        && !g.contains_error()
                        && t != *g
                    {
                        let pname = self.g.text_of(p.span).unwrap_or_default();
                        self.diags.push(Diag::error(te.span, format!("`|{pname}: {}|` here, but {who} gives {}", self.show(&t), crate::names::a_code(&self.show(g)))).help(format!("write `|{pname}: {}|`, or leave the type out", self.show(g))));
                        return err_expr(span);
                    }
                    t
                }
                None => match given_t {
                    Some(t) => t,
                    // (An error in the statement already: the closure's
                    // types were left unknown by it, the tools review's
                    // NIT 4; the closure's body is still checked.)
                    None if self.diags.list.iter().filter(|d| !d.warning).count() > self.stmt_errs => Type::Error,
                    None => {
                        let pname = self.g.text_of(p.span).unwrap_or_else(|| "x".into());
                        self.diags.push(
                            Diag::error(p.span, format!("can't infer the type of `{pname}`: write `|{pname}: i64|` (or its type)"))
                                .note(None, "a closure's parameter types come from the function it is given to (its `Fn` bound), or from a `fn` type expected; here nothing says them"),
                        );
                        return err_expr(span);
                    }
                },
            };
            if t == Type::Never || t == Type::Unit {
                self.error(te.as_ref().map_or(p.span, |t| t.span), format!("a closure's parameter can't be of type {}", self.show(&t)));
                return err_expr(span);
            }
            params.push(t);
        }
        // The result type: written, else the bound's or the function
        // type's, else the body's.
        let written_ret = c.ret.as_ref().map(|te| self.resolve_type(te));
        let want_ret = written_ret.clone().or_else(|| hint.as_ref().and_then(|h| h.ret.clone())).or_else(|| fn_want.as_ref().map(|(_, r)| r.clone()));
        if want_ret.as_ref().is_some_and(|t| t.contains_error()) {
            return err_expr(span);
        }
        // `return` and `?` with no result type known: a first pass works
        // it out (plan §30.4.5), its messages and locals thrown away.
        let ret = match want_ret {
            Some(r) => Some(r),
            None if returns_in(&c.body) => match self.closure_ret_probe(c, &params) {
                Ok(r) => Some(r),
                Err(msg) => {
                    self.diags.push(Diag::error(c.head, msg).help("write the closure's return type: `|x| -> T { ... }`"));
                    return err_expr(span);
                }
            },
            None => None,
        };
        // A closure's result is never a view in J (plan §30.4.7, JD19).
        if let Some(r) = &ret
            && crate::types::view_like(r, &self.g.defs())
        {
            self.closure_returns_view(c, r);
            return err_expr(span);
        }
        let key = self.next_closure_key();
        let start = self.locals.len();
        // Its body's id, taken now (a closure inside names it as its
        // enclosing function).
        let enc = match self.closures.last() {
            Some(f) => Some(f.body),
            None => self.func_id,
        };
        let body_id = CLOSURE_BASE + self.g.closure_funcs.borrow().len();
        self.g.closure_funcs.borrow_mut().push(placeholder(&key, c.head));
        let (param_ids, pre, body, ret) = self.closure_body(c, &params, ret.as_ref(), &key, start, expected, body_id);
        if crate::types::view_like(&ret, &self.g.defs()) {
            self.closure_returns_view(c, &ret);
            self.locals.truncate(start);
            self.local_info.truncate(start);
            return err_expr(span);
        }
        self.make_closure(c, &key, start, params, param_ids, pre, body, ret, fn_want.is_some(), span, body_id, enc)
    }

    /// A closure whose result would be a view, refused (plan §30.4.7).
    fn closure_returns_view(&mut self, c: &ast::Closure, r: &Type) {
        self.diags.push(
            Diag::error(c.body.span, format!("a closure can't return a view in Kl yet (this one would return {}): return an index, a copy or an owned value", crate::names::a_code(&self.show(r))))
                .note(None, "a closure's result can't hold a view of its parameters or of what it captures (views in structs, milestone V, will allow it)"),
        );
    }

    /// The first pass of a closure whose result type isn't known and whose
    /// body has a `return` or a `?` (plan §30.4.5): what they and the
    /// tail say, combined; or why it can't be said.
    fn closure_ret_probe(&mut self, c: &ast::Closure, params: &[Type]) -> Result<Type, String> {
        let n_diags = self.diags.list.len();
        let n_structs = self.g.structs.len();
        let n_obligations = self.g.obligations.borrow().len();
        let n_locals = self.locals.len();
        let n_bodies = self.g.closure_funcs.borrow().len();
        let counts = (self.closure_count, self.closures.last().map(|f| f.count));
        let saved_lost = self.lost_at;
        let start = self.locals.len();
        let key = "probe".to_string();
        self.closures.push(Frame { count: 0, key: key.clone(), body: usize::MAX, infer: Some(Partial::Unknown), outer: Vec::new(), start });
        // (Recorded for the language server only once: by the second pass.)
        let (ids, pre, body, _) = crate::ide::unrecorded(|| self.closure_body_in(c, params, None, start));
        let frame = self.closures.pop().unwrap();
        let _ = (ids, pre);
        let mut p = frame.infer.unwrap_or(Partial::Unknown);
        // The tail.
        if !matches!(body.ty, Type::Never) {
            self.combine(&mut p, &body.ty);
        }
        // Back as before (but an answer that had no type keeps the
        // errors that say why). The closures made inside are dropped.
        if matches!(p, Partial::Errored) {
            // (Less the ones that only say the type isn't known: this
            // closure's error says what to write.)
            let mut i = n_diags;
            while i < self.diags.list.len() {
                if self.diags.list[i].msg.starts_with("can't tell which") {
                    self.diags.list.remove(i);
                } else {
                    i += 1;
                }
            }
        } else {
            self.diags.list.truncate(n_diags);
        }
        self.g.closure_dead.borrow_mut().extend(n_structs..self.g.structs.len());
        // (And its calls' obligations: the second pass makes them again,
        // with its closures; the core review's N2.)
        self.g.obligations.borrow_mut().truncate(n_obligations);
        self.locals.truncate(n_locals);
        self.local_info.truncate(n_locals);
        self.g.closure_funcs.borrow_mut().truncate(n_bodies);
        self.closure_count = counts.0;
        if let (Some(f), Some(k)) = (self.closures.last_mut(), counts.1) {
            f.count = k;
        }
        self.lost_at = saved_lost;
        match p {
            Partial::Full(t) if !t.contains_error() => Ok(t),
            Partial::Full(_) => Err("can't work out the closure's return type".into()),
            Partial::Unknown => Ok(Type::Unit),
            Partial::Option => Err("can't work out the closure's return type: its `?` says it is an `Option`, and nothing says of what".into()),
            Partial::Result(_) => Err("can't work out the closure's return type: its `?` says it is a `Result`, and nothing says of what".into()),
            Partial::Bad(a, b) => Err(format!("can't work out the closure's return type: one part of its body says {a}, another {b}")),
            Partial::Errored => Err("can't work out the closure's return type from its body".into()),
        }
    }

    /// Combine what a `return`, a `?` or the tail says of the closure's
    /// result (type `t`, or for a `?` the `Option`/`Result` it was on).
    pub(super) fn combine(&self, p: &mut Partial, t: &Type) {
        if t.contains_error() {
            if !matches!(p, Partial::Bad(..)) {
                *p = Partial::Errored;
            }
            return;
        }
        if t.is_flexible() {
            return;
        }
        let shown = |c: &Self, t: &Type| crate::names::a_code(&c.show(t));
        *p = match std::mem::replace(p, Partial::Unknown) {
            Partial::Unknown => Partial::Full(t.clone()),
            Partial::Full(u) if u == *t => Partial::Full(u),
            Partial::Full(u) => Partial::Bad(shown(self, &u), shown(self, t)),
            Partial::Option => match self.builtin_of(t) {
                Some((crate::types::Builtin::Option, _)) => Partial::Full(t.clone()),
                _ => Partial::Bad("an `Option`".into(), shown(self, t)),
            },
            Partial::Result(e) => match self.builtin_of(t) {
                Some((crate::types::Builtin::Result, rid)) if self.g.enums[rid].variants[1].fields[0] == e => Partial::Full(t.clone()),
                _ => Partial::Bad(format!("a `Result` with the error {}", shown(self, &e)), shown(self, t)),
            },
            b @ (Partial::Bad(..) | Partial::Errored) => b,
        };
    }

    /// What a `?` on a value of type `t` says of the closure's result.
    pub(super) fn combine_try(&self, p: &mut Partial, t: &Type) {
        let Some((b, id)) = self.builtin_of(t) else { return };
        *p = match (std::mem::replace(p, Partial::Unknown), b) {
            (Partial::Unknown, crate::types::Builtin::Option) => Partial::Option,
            (Partial::Unknown, crate::types::Builtin::Result) => Partial::Result(self.g.enums[id].variants[1].fields[0].clone()),
            (Partial::Option, crate::types::Builtin::Option) => Partial::Option,
            (Partial::Result(e), crate::types::Builtin::Result) if e == self.g.enums[id].variants[1].fields[0] => Partial::Result(e),
            (Partial::Full(u), _) => match self.builtin_of(&u) {
                Some((ub, uid)) if ub == b && (b == crate::types::Builtin::Option || self.g.enums[uid].variants[1].fields[0] == self.g.enums[id].variants[1].fields[0]) => Partial::Full(u),
                _ => Partial::Bad(crate::names::a_code(&self.show(&u)), format!("a `?` on {}", crate::names::a_code(&self.show(t)))),
            },
            (b @ (Partial::Bad(..) | Partial::Errored), _) => b,
            (old, _) => Partial::Bad(
                match old {
                    Partial::Option => "an `Option`".to_string(),
                    Partial::Result(e) => format!("a `Result` with the error {}", crate::names::a_code(&self.show(&e))),
                    _ => "something else".to_string(),
                },
                format!("a `?` on {}", crate::names::a_code(&self.show(t))),
            ),
        };
    }

    /// The closure being checked whose result type is being worked out
    /// (the innermost), if any.
    pub(super) fn ret_infer(&mut self) -> Option<&mut Partial> {
        self.closures.last_mut().and_then(|f| f.infer.as_mut())
    }

    /// Check a closure's body (its frame pushed): its parameters declared
    /// in a new scope, the body checked against `ret` (or its own type).
    /// The parameters' locals, the statements binding their patterns, the
    /// body, and the result type.
    fn closure_body(&mut self, c: &ast::Closure, params: &[Type], ret: Option<&Type>, key: &str, start: LocalId, expected: Option<&Type>, body_id: usize) -> (Vec<LocalId>, Vec<hir::Stmt>, hir::Expr, Type) {
        self.closures.push(Frame { count: 0, key: key.to_string(), body: body_id, infer: None, outer: Vec::new(), start });
        // (Milestone LT2x, X2: a closure's result is `'static`.)
        let saved = std::mem::replace(&mut self.outer_pos, false);
        let (ids, pre, body, ty) = self.closure_body_in(c, params, ret, start);
        self.outer_pos = saved;
        self.closures.pop();
        // A body of type `!` takes the expected result, else `()` (JD24).
        let ty = match ty {
            Type::Never if ret.is_none() => match expected {
                Some(Type::Fn(_, r)) => (**r).clone(),
                _ => Type::Unit,
            },
            t => t,
        };
        (ids, pre, body, ty)
    }

    fn closure_body_in(&mut self, c: &ast::Closure, params: &[Type], ret: Option<&Type>, start: LocalId) -> (Vec<LocalId>, Vec<hir::Stmt>, hir::Expr, Type) {
        let _ = start;
        // What the enclosing code's context was: a closure's body is a
        // function of its own (no loops to leave, its own `return`).
        let saved_ret = std::mem::replace(&mut self.ret, ret.cloned().unwrap_or(Type::Error));
        let saved_loops = std::mem::take(&mut self.loops);
        if let Some(f) = self.closures.last_mut() {
            f.outer = saved_loops.iter().map(|l| l.label.clone()).collect();
        }
        let saved_defer = std::mem::replace(&mut self.in_defer, false);
        let saved_labels = std::mem::take(&mut self.defer_labels);
        let saved_guard = self.guard_floor.take();
        let saved_bind = self.bind_view.take();
        let saved_pending = std::mem::take(&mut self.pending_stmts);
        self.scopes.push(HashMap::new());
        let mark = crate::ide::mark();
        let mut ids = Vec::new();
        let mut pre = Vec::new();
        for (i, (p, _)) in c.params.iter().enumerate() {
            let t = params[i].clone();
            match &p.kind {
                ast::PatKind::Bind(n) => {
                    let id = self.declare(&n.name, t, false, n.span);
                    self.local_info[id].kind = LocalKind::Param;
                    self.locals[id].param = true;
                    ids.push(id);
                }
                ast::PatKind::Wild => {
                    let id = self.declare_hidden("_", t, false, p.span);
                    self.locals[id].param = true;
                    ids.push(id);
                }
                _ => {
                    // A pattern (`|(i, x)|`): a hidden parameter, then a
                    // `let PATTERN = it;` as the body's first statement.
                    let name = format!("arg${i}");
                    let id = self.declare_hidden(&name, t, false, p.span);
                    self.locals[id].param = true;
                    self.scopes.last_mut().unwrap().insert(name.clone(), id);
                    ids.push(id);
                    let st = ast::Stmt::LetElse { pat: p.clone(), mutable: false, ty: None, init: ast::Expr { kind: A::Name(name), span: p.span }, els: None, span: p.span };
                    self.closure_param = true;
                    let (s, _) = self.stmt(&st);
                    self.closure_param = false;
                    pre.push(s);
                    pre.append(&mut self.pending_stmts);
                }
            }
        }
        // The parameters are seen in the body (the language server).
        crate::ide::rescope(mark, c.body.span, "param");
        let body = match ret {
            Some(r) if *r != Type::Unit => {
                let x = self.expr(&c.body, Some(r));
                self.fit(x, r, c.body.span, &Dest::Return)
            }
            Some(r) => {
                let x = self.expr(&c.body, Some(r));
                if !matches!(x.ty, Type::Unit | Type::Never | Type::Error) {
                    let msg = format!("this closure must return (), but its body is {}", crate::names::a_code(&self.show(&x.ty)));
                    self.diags.push(Diag::error(c.body.span, msg).help("end it with `;` inside a block: `|x| { ...; }`"));
                }
                x
            }
            None => self.expr(&c.body, None),
        };
        let ty = match ret {
            Some(r) => r.clone(),
            None => body.ty.clone(),
        };
        self.scopes.pop();
        self.ret = saved_ret;
        self.loops = saved_loops;
        self.in_defer = saved_defer;
        self.defer_labels = saved_labels;
        self.guard_floor = saved_guard;
        self.bind_view = saved_bind;
        self.pending_stmts = saved_pending;
        (ids, pre, body, ty)
    }

    /// The closure's struct, its body function and its value, from its
    /// checked body (plan §30.5.2–§30.5.8).
    #[allow(clippy::too_many_arguments)]
    fn make_closure(&mut self, c: &ast::Closure, key: &str, start: LocalId, params: Vec<Type>, param_ids: Vec<LocalId>, pre: Vec<hir::Stmt>, body: hir::Expr, ret: Type, coerce: bool, span: Span, body_id: usize, enc: Option<usize>) -> hir::Expr {
        let d = self.g.defs();
        let mut blk = hir::Block::new(pre, Some(Box::new(body)), ret.clone());
        blk.end = Span { lo: c.body.span.hi.saturating_sub(1), hi: c.body.span.hi };
        // The captured variables, in the order the body first mentions
        // them, and how it uses each.
        let uses = uses_in(&blk, start, &self.locals, &d);
        let mut order: Vec<LocalId> = Vec::new();
        for (id, _, _) in &uses {
            if !order.contains(id) {
                order.push(*id);
            }
        }
        let move_ = c.move_.is_some();
        let mut caps: Vec<(LocalId, Capture, Type)> = Vec::new();
        let mut bad = false;
        for &id in &order {
            let mine: Vec<&(LocalId, Use, Span)> = uses.iter().filter(|(x, _, _)| *x == id).collect();
            let used = mine[0].2;
            let writes = mine.iter().any(|(_, u, _)| *u == Use::Write);
            let through = mine.iter().any(|(_, u, _)| *u == Use::WriteThrough);
            let moves = mine.iter().any(|(_, u, _)| *u == Use::Move);
            let l = &self.locals[id];
            let info = &self.local_info[id];
            let ty = l.ty.clone();
            let name = l.name.clone();
            let decl = info.span;
            let is_var = info.mutable;
            let view = crate::types::view_like(&ty, &d);
            let owns = crate::types::owns(&ty, &d);
            let copy = crate::check::ops::copies(&ty, &d).is_ok();
            // A captured view (or a part of one) is never assigned (plan
            // §30.5.3, JD25): writes go through it.
            // (A `let` assigned is main's error already.)
            if writes && view && !info.mutable {
                bad = true;
                continue;
            }
            if writes && view && move_ {
                let at = mine.iter().find(|(_, u, _)| *u == Use::Write).unwrap().2;
                self.diags.push(
                    Diag::error(at, format!("`{name}` is a view the closure copied; a closure can't change its views"))
                        .note(Some(c.head), "the closure holds a copy of the view, which stays what it was when the closure was made")
                        .help("write through it (`*p = v`), or pass the new view as a parameter"),
                );
                bad = true;
                continue;
            }
            let mode = if move_ {
                if copy {
                    if ty == Type::Str && info.static_str { CaptureMode::StaticStr } else { CaptureMode::Copy }
                } else {
                    CaptureMode::Move
                }
            } else if is_var && view && !crate::types::view_instance(&ty, &d) && !crate::types::view_struct(&ty, &d) {
                // A `var` holding a view would need a view of a view (but a
                // view instance may be viewed: milestone V-a, VA13; and a
                // view struct: milestone V-b, VB11).
                self.diags.push(
                    Diag::error(used, format!("the closure would need a view of `{name}`, which is itself a view (a `var` of type `{}`)", self.show(&ty)))
                        .note(Some(decl), format!("`{name}` is declared here"))
                        // (An owner holding views can't be moved in either, the mixed
                        // rule for closures: milestone LT-S, LTSf-5.)
                        .help(if crate::types::owning_view_value(&ty, &d) && !crate::types::view_struct(&ty, &d) {
                            format!("make it a `let`: `let {name} = {name};` before the closure (a closure views a `let` owner)")
                        } else {
                            format!("make it a `let` (closures copy views): `let {name} = {name};` before the closure, or write `move`")
                        }),
                );
                bad = true;
                continue;
            } else if moves {
                CaptureMode::Move
            } else if writes {
                // (A `let` written was refused by the checker.)
                CaptureMode::View(View::Mut)
            } else if ty == Type::Str && !is_var && info.static_str {
                CaptureMode::StaticStr
            } else if !is_var && copy {
                // A `let` of a `Copy` type: copied if it holds a view, or
                // is at most two words, or is made of `Copy`-bounded type
                // parameters; else viewed.
                if view || copy_params_only(&ty, &d) || (!crate::types::has_param(&ty, &d) && crate::types::size_align(&ty, &d).0 <= COPY_MAX) {
                    CaptureMode::Copy
                } else {
                    CaptureMode::View(View::Const)
                }
            } else {
                CaptureMode::View(View::Const)
            };
            // Under `move`, a variable written must be a `var` (the checker
            // refused a `let`'s write already).
            let field_ty = match mode {
                CaptureMode::View(v) => Type::Ptr(Box::new(ty.clone()), v),
                _ => ty.clone(),
            };
            let _ = owns;
            let write_at = mine.iter().find(|(_, u, _)| matches!(u, Use::Write | Use::WriteThrough)).map(|x| x.2);
            let move_at = mine.iter().find(|(_, u, _)| *u == Use::Move).map(|x| x.2);
            caps.push((id, Capture { name, mode, decl, used, writes: writes || through, assigns: writes, of_var: is_var, moves, write_at, move_at }, field_ty));
        }
        if bad {
            return err_expr(span);
        }
        // The kind (plan §30.4.3): moves out of a capture make it `FnOnce`;
        // writes (to a capture, through one, or the call of an `FnMut`
        // capture) `FnMut`.
        let moved_out = caps.iter().any(|(_, cp, _)| cp.moves && (move_ || cp.mode == CaptureMode::Move));
        let wrote = caps.iter().any(|(_, cp, _)| cp.writes);
        let kind = if moved_out {
            FnKind::Once
        } else if wrote {
            FnKind::Mut
        } else {
            FnKind::Fn
        };
        // Mixed captures (plan §30.5.2): a view and an owner.
        let fields: Vec<(String, Type)> = caps.iter().map(|(_, cp, t)| (cp.name.clone(), t.clone())).collect();
        let holds_view = caps.iter().any(|(_, cp, t)| cp.mode != CaptureMode::StaticStr && crate::types::view_like(t, &d));
        let owner = caps.iter().find(|(_, _, t)| crate::types::owns(t, &d));
        if holds_view && let Some((_, o, _)) = owner {
            let (_, v, _) = caps.iter().find(|(_, cp, t)| cp.mode != CaptureMode::StaticStr && crate::types::view_like(t, &d)).unwrap();
            let writes_var = caps.iter().any(|(_, cp, _)| cp.mode == CaptureMode::View(View::Mut));
            let mut dg = Diag::error(c.head, format!("this closure would hold a view of `{}` and own `{}`, and a closure, like a tuple, can't hold both", v.name, o.name))
                .note(Some(o.used), format!("it owns `{}`: {}", o.name, if o.moves { "its body uses it by value" } else { "`move` moves it in" }))
                .note(Some(v.used), format!("it holds a view of `{}`", v.name));
            // An iterator adapter holding a view closure, moved in
            // (milestone V-a; the built tools review's MINOR 2): it is both.
            let o_ty = caps.iter().find(|(_, cp, _)| cp.name == o.name).map(|(_, _, t)| t.clone()).unwrap_or(Type::Error);
            dg = if crate::types::view_instance(&o_ty, &d) {
                dg.note(None, format!("`{}` holds a closure that holds a view, and moves: it is both an owner and a view", o.name)).help(format!("use `{}` where it is made (`.sum()`, a `for` loop) rather than in a closure, or give its closure what it needs by value (`move`)", o.name))
            } else if o.moves && writes_var {
                dg.help("neither `move` nor a view of the owner works here: write a `match` or `if let` on the value with the closure's body in the arm")
            } else if writes_var {
                dg.help(format!("take what it needs from `{}` first (`let k = {}.len;`), or view it through a `let` (`let text: str = {};`), and the closure views both", o.name, o.name, o.name))
                    .note(None, "`move` would give the closure its own copy of the variable it writes, and the variable would stay as it is")
            } else if !move_ {
                dg.help("write `move`: the closure then copies what it reads, and owns the rest")
            } else {
                dg.help(format!("take what it needs from `{}` first (`let k = {}.len;`), and capture that", o.name, o.name))
            };
            self.diags.push(dg);
            return err_expr(span);
        }
        // A view closure has no state of its own that changes (JD26).
        // (A write *to* the copy; writing *through* a copied view is
        // allowed, `move` or not: the core review's M2.)
        if holds_view && let Some((_, cp, _)) = caps.iter().find(|(_, cp, _)| cp.assigns && matches!(cp.mode, CaptureMode::Copy | CaptureMode::Move) && move_) {
            let name = cp.name.clone();
            self.diags.push(
                Diag::error(cp.used, format!("a closure that holds a view can't change state of its own (`{name}`)"))
                    .note(Some(c.head), format!("under `move` it writes its own copy of `{name}`; a closure holding a view is passed by copy, so the change would be lost"))
                    .help(format!("keep `{name}` in a `var` outside, which the closure then views (leave out `move`)")),
            );
            return err_expr(span);
        }
        // The closure's type parameters: those of the enclosing item its
        // captures, signature and body mention (plan §30.4.1, JD38), in the
        // enclosing item's order.
        let mut mentioned: Vec<crate::types::ParamId> = Vec::new();
        {
            let mut add = |t: &Type| generic::params_of(t, &d, &mut mentioned);
            for (_, _, t) in &caps {
                add(t);
            }
            for t in params.iter().chain(std::iter::once(&ret)) {
                add(t);
            }
            for l in &self.locals[start..] {
                add(&l.ty);
            }
            // Every type the body names, not only its expressions' (the
            // core review's B3): a call's, a function value's and an
            // associated constant's type arguments, `size_of`'s type. A
            // closure whose body names `T` only so (`width.<T>()`,
            // `size_of(T)`, `T.len()`) is generic in `T`, a body per
            // instance; only one that names none of the parameters anywhere
            // shares one body (JD45 as revised).
            crate::own::walk_block(
                &blk,
                &mut |e| {
                    add(&e.ty);
                    match &e.kind {
                        H::Call(_, ts, _, _) | H::FuncRef(_, ts) | H::AssocConst(_, ts, _) => ts.iter().for_each(&mut add),
                        H::LayoutOf(_, t, _) => add(t),
                        _ => {}
                    }
                },
                &mut |_| {},
            );
        }
        let mut tparams: Vec<crate::types::ParamId> = self.tparams.iter().copied().filter(|p| mentioned.contains(p)).collect();
        for p in mentioned {
            if !tparams.contains(&p) {
                tparams.push(p);
            }
        }
        let shown = self.closure_shown(c.head);
        let cdef = ClosureDef {
            shown: shown.clone(),
            span: c.head,
            move_,
            kind,
            params: params.clone(),
            ret: ret.clone(),
            body: body_id,
            captures: caps.iter().map(|(_, cp, _)| cp.clone()).collect(),
            key: key.to_string(),
                        enc,
        };
        let sid = self.g.structs.push(crate::types::StructDef { params: tparams.clone(), closure: Some(Box::new(cdef)), ..crate::types::StructDef::plain(shown.clone(), fields.clone()) });
        let cty = Type::Struct(sid);
        // The body function: the receiver (by the kind: `self` for `Fn`,
        // `var self` for `FnMut`, `self: Self` for `FnOnce`; a view
        // closure's always by value, plan §30.4.4), the parameters, the
        // locals the body declared.
        let recv: Option<Type> = if caps.is_empty() {
            None
        } else if holds_view {
            Some(cty.clone())
        } else {
            Some(match kind {
                FnKind::Fn => Type::Ptr(Box::new(cty.clone()), View::Const),
                FnKind::Mut => Type::Ptr(Box::new(cty.clone()), View::Mut),
                FnKind::Once => cty.clone(),
            })
        };
        let offset = usize::from(recv.is_some());
        let mut locals: Vec<hir::Local> = Vec::new();
        if let Some(t) = &recv {
            locals.push(hir::Local { name: "self".into(), ty: t.clone(), span: c.head, param: true });
        }
        locals.extend(self.locals[start..].iter().cloned());
        // Each use of a capture becomes the receiver's field (a viewed one
        // read through it), and the body's locals are renumbered.
        // (The receiver is marked `usize::MAX` until the body's own locals
        // are renumbered.)
        let recv_place = |span: Span| -> Option<hir::Expr> {
            let rt = recv.clone()?;
            let local = hir::Expr { kind: H::Local(usize::MAX), ty: rt.clone(), span };
            Some(match rt {
                Type::Ptr(t, _) => hir::Expr { kind: H::Deref(Box::new(local)), ty: (*t).clone(), span },
                _ => local,
            })
        };
        let cap_of: HashMap<LocalId, usize> = caps.iter().enumerate().map(|(i, (id, _, _))| (*id, i)).collect();
        crate::mono::walk_block_mut(&mut blk, &mut |e| {
            if let H::Local(id) = e.kind
                && id < start
                && let Some(&i) = cap_of.get(&id)
            {
                let sp = e.span;
                let base = recv_place(sp).expect("a capture has a receiver");
                let (_, cp, ft) = &caps[i];
                let field = hir::Expr { kind: H::Field(Box::new(base), i), ty: ft.clone(), span: sp };
                *e = match cp.mode {
                    CaptureMode::View(_) => hir::Expr { kind: H::Deref(Box::new(field)), ty: e.ty.clone(), span: sp },
                    _ => hir::Expr { ty: e.ty.clone(), ..field },
                };
            }
        });
        each_local_mut(&mut blk, &mut |id| {
            if *id == usize::MAX {
                *id = 0;
            } else if *id >= start {
                *id = *id - start + offset;
            }
        });
        let mut fparams: Vec<LocalId> = Vec::new();
        if recv.is_some() {
            fparams.push(0);
        }
        fparams.extend(param_ids.iter().map(|id| id - start + offset));
        let func = hir::Func {
            name: key.to_string(),
            params: fparams,
            ret: ret.clone(),
            locals,
            body: blk,
            span: c.head,
            end: Span { lo: c.body.span.hi.saturating_sub(1), hi: c.body.span.hi },
            abi: ast::FnAbi::Kl,
            variadic: false,
            tparams: tparams.clone(),
            impl_tparams: 0,
            inst: None,
            sym: None,
            trait_decl: None,
            param_drops: Vec::new(), regions: None,
        };
        self.g.closure_funcs.borrow_mut()[body_id - CLOSURE_BASE] = func;
        // The body's locals belong to the body function now.
        self.locals.truncate(start);
        self.local_info.truncate(start);
        let targs: Vec<Type> = tparams.iter().map(|&p| Type::Param(p)).collect();
        // A closure that captures nothing, where a `fn` type is expected:
        // the body itself is the function value (plan §30.4.6).
        if coerce {
            if !caps.is_empty() {
                let names: Vec<String> = caps.iter().map(|(_, cp, _)| format!("`{}`", cp.name)).collect();
                let fty = Type::Fn(params.clone(), Box::new(ret.clone()));
                let first = caps[0].1.used;
                self.diags.push(
                    Diag::error(c.head, format!("this closure captures {}, so it isn't {}: a function value holds no state", names.join(", "), crate::names::a_code(&self.show(&fty))))
                        .note(Some(first), format!("it captures {} here", names[0]))
                        .help(format!("pass {} as a parameter, or make the parameter generic: `F: Fn({}){}`", names.join(", "), params.iter().map(|t| self.show(t)).collect::<Vec<_>>().join(", "), if ret == Type::Unit { String::new() } else { format!(" -> {}", self.show(&ret)) })),
                );
                return err_expr(span);
            }
            return hir::Expr { kind: H::FuncRef(body_id, targs), ty: Type::Fn(params, Box::new(ret)), span };
        }
        // Its value: a struct literal of the captures (copies, moves,
        // views), as `(&n, x)` is a tuple literal (plan §30.5.6).
        let mut vals = Vec::new();
        for (i, (id, cp, ft)) in caps.iter().enumerate() {
            let at = cp.used;
            let local = hir::Expr { kind: H::Local(*id), ty: self.locals[*id].ty.clone(), span: at };
            let v = match cp.mode {
                CaptureMode::View(_) => hir::Expr { kind: H::AddrOf(Box::new(local)), ty: ft.clone(), span: at },
                _ => local,
            };
            vals.push((i, v));
        }
        let size = crate::types::size_align(&cty, &d).0;
        if holds_view && size > VIEW_CLOSURE_WARN && !crate::types::has_param(&cty, &d) {
            let big = caps.iter().max_by_key(|(_, _, t)| crate::types::size_align(t, &d).0).map(|(_, cp, _)| cp.name.clone()).unwrap_or_default();
            self.diags.push(Diag::warning(c.head, format!("this closure is {size} bytes and is copied at each call: bind the part of `{big}` it needs to a `let` first")).note(None, format!("it holds views, so it is passed to its body by copy; its largest capture is `{big}`")));
        }
        hir::Expr { kind: H::StructLit(vals), ty: cty, span }
    }
}

/// A closure's body function before it is made (its id is taken first).
fn placeholder(key: &str, span: Span) -> hir::Func {
    hir::Func { name: key.to_string(), params: Vec::new(), ret: Type::Unit, locals: Vec::new(), body: hir::Block::new(Vec::new(), None, Type::Unit), span, end: span, abi: ast::FnAbi::Kl, variadic: false, tparams: Vec::new(), impl_tparams: 0, inst: None, sym: None, trait_decl: None, param_drops: Vec::new(), regions: None }
}

/// Give the closures' bodies their function ids (milestone J): after the
/// named functions and the handlers, from `base`, in the order they were
/// made; every call and function value of one, and each closure's
/// `ClosureDef::body`, renumbered.
pub(super) fn renumber(g: &mut crate::names::Globals, funcs: &mut Vec<(usize, hir::Func)>, globals: &mut [Option<hir::Global>], assoc: &mut [Option<hir::Expr>], base: usize) {
    // The closures a first pass made and threw away (`closure_ret_probe`)
    // are no closures.
    for id in std::mem::take(&mut *g.closure_dead.borrow_mut()) {
        g.structs[id].closure = None;
    }
    let bodies = std::mem::take(&mut *g.closure_funcs.borrow_mut());
    if bodies.is_empty() {
        return;
    }
    let fix = |id: &mut usize| {
        if *id >= CLOSURE_BASE {
            *id = *id - CLOSURE_BASE + base;
        }
    };
    let fix_expr = |e: &mut hir::Expr| {
        if let H::Call(f, _, _, _) | H::FuncRef(f, _) = &mut e.kind {
            fix(f);
        }
    };
    for (k, f) in bodies.into_iter().enumerate() {
        funcs.push((base + k, f));
    }
    for (_, f) in funcs.iter_mut() {
        crate::mono::walk_block_mut(&mut f.body, &mut |e| fix_expr(e));
    }
    for gl in globals.iter_mut().flatten() {
        crate::mono::walk_expr_mut(&mut gl.init, &mut |e| fix_expr(e));
    }
    for x in assoc.iter_mut().flatten() {
        crate::mono::walk_expr_mut(x, &mut |e| fix_expr(e));
    }
    for id in 0..g.structs.len() {
        if let Some(c) = g.structs[id].closure.as_mut() {
            fix(&mut c.body);
            if let Some(e) = c.enc.as_mut() {
                fix(e);
            }
        }
    }
}

impl FnChecker<'_> {
    /// The strongest of the `Fn`-family bounds of type parameter `p`
    /// (plan §30.4.4: "the strongest of its bounds decides"), with its
    /// `Args`.
    pub(super) fn param_fn(&self, p: crate::types::ParamId) -> Option<(FnKind, Type)> {
        let l = &self.g.traits.lang;
        let pd = self.g.params.get(p)?;
        pd.insts.iter().filter_map(|i| Some((l.fn_kind(i.trait_)?, i.args.first()?.clone()))).max_by_key(|(k, _)| *k)
    }

    /// Can a value of type `t` be called as `f(...)` (milestone J): a
    /// closure, a type parameter with an `Fn`-family bound, or a view of
    /// either that has one of the traits?
    pub(super) fn callable(&self, t: &Type) -> bool {
        let d = self.g.defs();
        match t {
            t if crate::types::is_closure(t, &d) => true,
            Type::Param(p) => self.param_fn(*p).is_some(),
            // A trait object of an `Fn` trait (milestone Y, plan §36.8.3).
            Type::DynPtr(dt, _) => crate::gtraits::dyn_fn_kind(dt, &d).is_some(),
            Type::Ptr(g, View::Mut | View::Const) if matches!(&**g, Type::DynPtr(dt, View::Own) if crate::gtraits::dyn_fn_kind(dt, &d).is_some()) => true,
            Type::Ptr(g, View::Mut | View::Const) => crate::types::is_closure(g, &d) || matches!(&**g, Type::Param(p) if self.param_fn(*p).is_some()),
            _ => false,
        }
    }

    /// `f(args)` where `f` (checked, written at `fspan`) is callable
    /// (plan §30.4.4).
    pub(super) fn call_callable(&mut self, f: hir::Expr, fspan: Span, name: Option<&str>, args: &[ast::Expr], span: Span) -> hir::Expr {
        self.call_callable_with(f, fspan, name, CallArgs::Ast(args), span)
    }

    /// `call_callable` with the arguments written (`CallArgs::Ast`) or
    /// already checked (`CallArgs::Hir`, of the parameters' types exactly:
    /// the desugared combinators of `Option` and `Result`, milestone J-b).
    pub(super) fn call_callable_with(&mut self, f: hir::Expr, fspan: Span, name: Option<&str>, args: CallArgs, span: Span) -> hir::Expr {
        let d = self.g.defs();
        let what = match name {
            Some(n) => format!("`{n}`"),
            None => format!("this closure ({})", self.show(&f.ty)),
        };
        if let Some((kind, ps, ret)) = crate::types::closure_sig(&f.ty, &d) {
            return self.call_closure(f, fspan, &what, kind, ps, ret, args, span);
        }
        match f.ty.clone() {
            Type::Param(p) => {
                let (k, a) = self.param_fn(p).unwrap();
                self.call_trait(f, fspan, &what, k, a, args, span)
            }
            // A trait object (milestone Y, plan §36.8.3): a `box dyn F` as a
            // value of `F` (J's table: `Fn` lent, `FnMut` lent writably,
            // `FnOnce` moved); through a view, its `call_mut` or `call`
            // slot, the view copied (`call_once` of a `*dyn FnOnce` refused).
            Type::DynPtr(dt, v) => {
                let k = crate::gtraits::dyn_fn_kind(&dt, &d).unwrap();
                let a = dt.inst.args.first().cloned().unwrap_or(Type::Unit);
                match v {
                    View::Own => self.call_trait(f, fspan, &what, k, a, args, span),
                    _ if k == FnKind::Once => {
                        self.diags.push(Diag::error(fspan, format!("{what} is a view of an `FnOnce` trait object, which can't be called through it")).help("call the `box dyn FnOnce` itself"));
                        self.check_rest(args);
                        err_expr(span)
                    }
                    View::Const if k != FnKind::Fn => {
                        self.diags.push(Diag::error(fspan, format!("{what} is a read-only view of a `{}` trait object, which can't be called through it: only an `Fn` can", k.name())).help("take a `*dyn FnMut(..)` (a writable view) where this one comes from"));
                        self.check_rest(args);
                        err_expr(span)
                    }
                    _ => self.call_trait(f, fspan, &what, FnKind::Once, a, args, span),
                }
            }
            // A view of a `box dyn F` (milestone Y): the box it points to.
            Type::Ptr(g, _) if matches!(*g, Type::DynPtr(_, View::Own)) => {
                let x = hir::Expr { kind: H::Deref(Box::new(f)), ty: (*g).clone(), span: fspan };
                self.call_callable_with(x, fspan, name, args, span)
            }
            Type::Ptr(g, v) => {
                // Through a view (plan §30.4.3's view rows, JD39): the
                // view itself is the receiver of `G`'s call.
                let mut x = f;
                if let Some((kind, ps, ret)) = crate::types::closure_sig(&g, &d) {
                    let need = if v == View::Const { FnKind::Fn } else { FnKind::Mut };
                    if kind < need {
                        self.diags.push(Diag::error(fspan, format!("{what} is a {} view of a closure that is `{}`, which can't be called through it", if v == View::Const { "read-only" } else { "writable" }, kind.name())).help("call the closure itself"));
                        self.check_rest(args);
                        return err_expr(span);
                    }
                    return self.call_closure_through(x, &what, ps, ret, args, span);
                }
                let Type::Param(p) = *g else { unreachable!() };
                let (k, a) = self.param_fn(p).unwrap();
                let k = if v == View::Const {
                    if k < FnKind::Fn {
                        self.diags.push(Diag::error(fspan, format!("{what} is a read-only view of a `{}` value, which can't be called through it: only an `Fn` can", k.name())));
                        self.check_rest(args);
                        return err_expr(span);
                    }
                    FnKind::Fn
                } else {
                    if k < FnKind::Mut {
                        self.diags.push(Diag::error(fspan, format!("{what} is a view of an `FnOnce` value, which can't be called through it")));
                        self.check_rest(args);
                        return err_expr(span);
                    }
                    FnKind::Mut
                };
                // `G`'s call with the view as its receiver.
                x.ty = Type::Ptr(g.clone(), if k == FnKind::Fn { View::Const } else { View::Mut });
                self.trait_call_with(x, *g, k, a, &what, args, span)
            }
            // A callee already refused (a `var` global of a `box dyn Fn`
            // type in a top-level initial value, the built review's tools
            // MAJOR 1): its arguments checked, nothing more said.
            Type::Error => {
                self.check_rest(args);
                err_expr(span)
            }
            _ => unreachable!("not callable"),
        }
    }

    /// The receiver of a call of an `FnMut` value: a writable place, or a
    /// temporary (its own local), else the error of plan §30.4.4.
    fn mut_receiver(&mut self, f: hir::Expr, fspan: Span, what: &str, want: &Type) -> (Option<(LocalId, hir::Expr)>, hir::Expr) {
        let place = matches!(f.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_));
        if !place {
            let id = self.declare_hidden("call$", f.ty.clone(), true, fspan);
            let local = hir::Expr { kind: H::Local(id), ty: f.ty.clone(), span: fspan };
            return (Some((id, f)), hir::Expr { kind: H::AddrOf(Box::new(local)), ty: want.clone(), span: fspan });
        }
        if let Access::Read(ro) = self.place_access(&f) {
            let mut d = Diag::error(fspan, format!("calling {what} changes it (it is `FnMut`), so it must be a `var`"));
            if let ReadOnly::Root { name, decl, kind, .. } = &ro {
                d = d.note(Some(*decl), format!("`{name}` is declared here"));
                match kind {
                    RootKind::Let => {
                        if let Some(at) = self.word_before(decl.lo, "let") {
                            d = d.fix(format!("declare `{name}` with `var`"), vec![(at, "var".into())]);
                        }
                        d = d.help(format!("declare it `var {name}`"));
                    }
                    RootKind::Param => {
                        let help = format!("a parameter can't change: write `var {name} = {name};` first, and call that");
                        // As the body's first statement (not in a loop, nor
                        // between two calls; the tools review's MINOR 1),
                        // once for all the calls; a function's parameter only.
                        if let Some((open, lo)) = self.body_first
                            && decl.lo < open
                            && !self.fixed_params.contains(decl)
                        {
                            // (On the `{`'s line, `fn f(..) { f() }`: in
                            // that line, the verification's NIT 1.)
                            let fix = match self.g.line_indent_before(lo) {
                                Some(ind) => (Span { lo, hi: lo }, format!("var {name} = {name};\n{ind}")),
                                None => (Span { lo, hi: lo }, format!("var {name} = {name}; ")),
                            };
                            self.fixed_params.push(*decl);
                            d = d.fix(format!("write `var {name} = {name};` first"), vec![fix]);
                        }
                        d = d.help(help);
                    }
                    _ => {}
                }
            }
            self.diags.push(d);
            return (None, err_expr(fspan));
        }
        self.receiver(f, fspan, ast::Recv::Mut, want, "call")
    }

    /// A call of a closure value (plan §30.4.4): its body, given the
    /// closure by its kind's receiver (a view closure by copy).
    #[allow(clippy::too_many_arguments)]
    fn call_closure(&mut self, f: hir::Expr, fspan: Span, what: &str, kind: FnKind, ps: Vec<Type>, ret: Type, args: CallArgs, span: Span) -> hir::Expr {
        let d = self.g.defs();
        let Type::Struct(sid) = f.ty else { unreachable!() };
        let (c, cargs) = crate::types::closure_of(sid, &d).unwrap();
        let (body, captures) = (c.body, !c.captures.is_empty());
        let view = crate::types::view_like(&f.ty, &d);
        let (temp, recv) = if !captures {
            // Nothing to pass: the value is evaluated (a place needn't be).
            let place = matches!(f.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_));
            if place { (None, None) } else {
                let id = self.declare_hidden("call$", f.ty.clone(), false, fspan);
                (Some((id, f)), None)
            }
        } else if view {
            (None, Some(f))
        } else {
            let cty = f.ty.clone();
            let (t, r) = match kind {
                FnKind::Fn => self.receiver(f, fspan, ast::Recv::Ref, &Type::Ptr(Box::new(cty), View::Const), "call"),
                FnKind::Mut => self.mut_receiver(f, fspan, what, &Type::Ptr(Box::new(cty), View::Mut)),
                FnKind::Once => self.receiver(f, fspan, ast::Recv::Value, &cty, "call"),
            };
            (t, Some(r))
        };
        let Some(vals) = self.call_args(&ps, args, what, span) else { return err_expr(span) };
        let mut all: Vec<hir::Expr> = recv.into_iter().collect();
        all.extend(vals);
        let call = hir::Expr { kind: H::Call(body, cargs, all, self.g.call_id()), ty: ret.clone(), span };
        wrap_temp(temp, call)
    }

    /// A call of a closure through a view of it (`f: *C`, `*const C`):
    /// its body with the view as the receiver.
    fn call_closure_through(&mut self, f: hir::Expr, what: &str, ps: Vec<Type>, ret: Type, args: CallArgs, span: Span) -> hir::Expr {
        let d = self.g.defs();
        let Type::Ptr(g, _) = &f.ty else { unreachable!() };
        let Type::Struct(sid) = **g else { unreachable!() };
        let (c, cargs) = crate::types::closure_of(sid, &d).unwrap();
        let (body, captures, kind) = (c.body, !c.captures.is_empty(), c.kind);
        let Some(vals) = self.call_args(&ps, args, what, span) else { return err_expr(span) };
        let mut all = Vec::new();
        if captures {
            let want = Type::Ptr(g.clone(), if kind == FnKind::Fn { View::Const } else { View::Mut });
            all.push(hir::Expr { ty: want, ..f });
        }
        all.extend(vals);
        hir::Expr { kind: H::Call(body, cargs, all, self.g.call_id()), ty: ret, span }
    }

    /// A call of a value of a type parameter with an `Fn`-family bound of
    /// kind `k` and `Args` `a` (plan §30.4.4): the trait's call, the
    /// arguments packed in a tuple literal (resolved at monomorphization).
    #[allow(clippy::too_many_arguments)]
    fn call_trait(&mut self, f: hir::Expr, fspan: Span, what: &str, k: FnKind, a: Type, args: CallArgs, span: Span) -> hir::Expr {
        let st = f.ty.clone();
        let (temp, recv) = match k {
            FnKind::Fn => self.receiver(f, fspan, ast::Recv::Ref, &Type::Ptr(Box::new(st.clone()), View::Const), "call"),
            FnKind::Mut => self.mut_receiver(f, fspan, what, &Type::Ptr(Box::new(st.clone()), View::Mut)),
            FnKind::Once => self.receiver(f, fspan, ast::Recv::Value, &st, "call"),
        };
        let call = self.trait_call_with(recv, st, k, a, what, args, span);
        wrap_temp(temp, call)
    }

    /// The trait call `Tr.call..(recv, (args))` for `Self` = `st`.
    #[allow(clippy::too_many_arguments)]
    fn trait_call_with(&mut self, recv: hir::Expr, st: Type, k: FnKind, a: Type, what: &str, args: CallArgs, span: Span) -> hir::Expr {
        let d = self.g.defs();
        let l = self.g.traits.lang.clone();
        let ps = crate::types::fn_args(&a, &d).unwrap_or_default();
        let Some(vals) = self.call_args(&ps, args, what, span) else { return err_expr(span) };
        let once = crate::types::TraitInst { trait_: l.fn_once.unwrap(), args: vec![a.clone()], bindings: Vec::new() };
        let ret = crate::gtraits::project(&st, &once, 0, d).unwrap_or(Type::Error);
        let t = l.fn_trait(k).unwrap();
        let decl = self.g.traits.defs[t.0].methods[0].func;
        let tuple = if ps.is_empty() {
            hir::Expr { kind: H::Block(hir::Block::new(Vec::new(), None, Type::Unit)), ty: Type::Unit, span }
        } else {
            hir::Expr { kind: H::StructLit(vals.into_iter().enumerate().collect()), ty: a.clone(), span }
        };
        hir::Expr { kind: H::Call(decl, vec![st, a], vec![recv, tuple], self.g.call_id()), ty: ret, span }
    }
}

/// A call's arguments: written, or already checked (milestone J-b).
pub(super) enum CallArgs<'a> {
    Ast(&'a [ast::Expr]),
    Hir(Vec<hir::Expr>),
}

impl FnChecker<'_> {
    /// Check what is left of a call's written arguments after an error.
    fn check_rest(&mut self, args: CallArgs) {
        if let CallArgs::Ast(args) = args {
            for a in args {
                self.expr(a, None);
            }
        }
    }

    /// The arguments for parameters of types `ps`: checked if written;
    /// else as given (of those types exactly).
    fn call_args(&mut self, ps: &[Type], args: CallArgs, what: &str, span: Span) -> Option<Vec<hir::Expr>> {
        match args {
            CallArgs::Ast(a) => self.args(ps, a, what, None, span, None, None),
            CallArgs::Hir(v) => {
                debug_assert_eq!(v.len(), ps.len());
                Some(v)
            }
        }
    }
}

/// A call whose callee went into a hidden local first: `{ let tmp = f;
/// call }`.
fn wrap_temp(temp: Option<(LocalId, hir::Expr)>, call: hir::Expr) -> hir::Expr {
    match temp {
        Some((id, init)) => {
            let (ty, span) = (call.ty.clone(), call.span);
            let blk = hir::Block { stmts: vec![hir::Stmt::Let(id, init)], tail: Some(Box::new(call)), ty: ty.clone(), end: Default::default(), drops: Vec::new() };
            hir::Expr { kind: H::Block(blk), ty, span }
        }
        None => call,
    }
}
