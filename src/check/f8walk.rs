//! Milestone LT1+'s F8 views stay on the direct-call path (plan §38.35 F8,
//! LD532, LD542, LD544): after checking, in a program with an F8 form or
//! position, every function's F8 views (the `&` forms check.rs lifted, its
//! F8 parameters, the results of calls at an F8 result position, and the
//! locals given one) are found, flow-insensitively; each is allowed only
//! as the operand of `*` (a field, an element or a method through it are
//! read through that `*`), the value of a `let` or of an assignment to a
//! local, an argument of a direct call at an F8 position, an argument of
//! `swap` or `take`, or the function's result at an F8 position. A block's
//! tail, an `if`'s or `match`'s arm and a `return` take the context their
//! value goes to. Anywhere else (a closure's capture, a tuple, `Option`,
//! variant or struct literal, an indirect or `dyn` call, a call at a
//! `'static` position, a cast, a `break` value, a global) it is refused.
//! A view of static storage (any other view of an F8 pointee type) may not
//! go where an F8 view must (LD542, LD544): a writable F8 parameter, a
//! writable F8 result, an F8 local, the other side of an F8 view's `swap`,
//! or an arm of a join whose other arm is an F8 view.

use std::collections::{BTreeSet, HashMap};

use crate::diag::{Diag, Diags};
use crate::hir::{self, ExprKind as H, Program, Stmt};
use crate::types::{Type, View};

/// The defs with `f8` set (the walk asks about F8 types whatever the
/// program's flag).
fn defs(prog: &Program) -> crate::types::Defs<'_> {
    let mut d = prog.defs();
    d.f8 = true;
    d
}

/// Is parameter `k` of function `g` at an F8 position (a top-level view of
/// an F8 pointee whose lifetime isn't `'static`), and is it writable?
pub fn param_f8(prog: &Program, g: usize, k: usize) -> Option<bool> {
    let f = &prog.funcs[g];
    let t = f.params.get(k).map(|&p| &f.locals[p].ty)?;
    if !crate::types::f8_ptr(t, &defs(prog)) {
        return None;
    }
    let r = f.inst.as_ref().map_or(f, |(b, _)| &prog.funcs[*b]).regions.as_deref()?;
    let held = r.held.get(k)?;
    if held.is_empty() || held.iter().all(|&l| r.outlives(l, crate::names::regions::STATIC)) {
        return None;
    }
    Some(matches!(t, Type::Ptr(_, View::Mut)))
}

/// Is function `g`'s result at an F8 position, and is it writable?
pub fn ret_f8(prog: &Program, g: usize) -> Option<bool> {
    let f = &prog.funcs[g];
    if !crate::types::f8_ptr(&f.ret, &defs(prog)) {
        return None;
    }
    let r = f.inst.as_ref().map_or(f, |(b, _)| &prog.funcs[*b]).regions.as_deref()?;
    let ls = r.ret_labels();
    if ls.is_empty() || ls.iter().all(|&l| r.outlives(l, crate::names::regions::STATIC)) {
        return None;
    }
    Some(matches!(f.ret, Type::Ptr(_, View::Mut)))
}

/// How a value is used by what contains it.
#[derive(Clone, Copy)]
enum Ctx {
    /// Read through: `*e`, `e[i]`.
    Through,
    /// Given to a local.
    Local(usize),
    /// A direct call's argument at parameter `k` of `g`.
    Arg(usize, usize),
    /// `swap`'s side, with whether the other side is an F8 view.
    Swap(bool),
    Take,
    /// The function's result (a `return` or the body's tail).
    Ret,
    /// Anything else.
    Other,
}

struct Walk<'p> {
    prog: &'p Program,
    f: usize,
    locals: BTreeSet<usize>,
    out: Vec<Diag>,
}

impl Walk<'_> {
    fn d(&self) -> crate::types::Defs<'_> {
        defs(self.prog)
    }

    /// Is `e`'s value an F8 view (a transparent node: any of its values)?
    fn is_f8(&self, e: &hir::Expr) -> bool {
        match &e.kind {
            H::AddrOf(_) => self.prog.f8_forms.contains(&(e.span.lo, e.span.hi)),
            H::Local(id) => self.locals.contains(id),
            H::Call(g, _, _, _) => ret_f8(self.prog, *g).is_some(),
            H::Temp(x, _) => self.is_f8(x),
            H::Block(b) => b.tail.as_ref().is_some_and(|t| self.is_f8(t)),
            H::If(_, t, els) => t.tail.as_ref().is_some_and(|x| self.is_f8(x)) || els.as_ref().is_some_and(|x| self.is_f8(x)),
            H::Match(_, arms) => arms.iter().any(|a| self.is_f8(&a.body)),
            _ => false,
        }
    }

    /// Is `e` a view of an F8 pointee's type that isn't an F8 view (static
    /// storage, by LD542)?
    fn is_storage_view(&self, e: &hir::Expr) -> bool {
        crate::types::f8_ptr(&e.ty, &self.d()) && !self.is_f8(e) && !matches!(e.ty, Type::Never)
    }

    fn refuse(&mut self, e: &hir::Expr, why: &str) {
        let what = match &crate::borrow::strip(e).kind {
            H::Local(id) => format!("`{}`", self.prog.funcs[self.f].locals[*id].name),
            _ => "this view".to_string(),
        };
        self.out.push(
            Diag::error(e.span, format!("{what} is a view of a variable's text or views (plan §38.35, F8): it can go only to a function that names its lifetime (`p: *str<'a>`), {why}"))
                .note(None, "such a view is followed only along direct calls whose signatures name its lifetime: a closure, a function value, a `dyn` call, a tuple, `Option` or struct, or a parameter whose `str` is `'static` couldn't keep its views apart from static ones")
                .help("pass it directly to a function whose parameter names the lifetime (`fn f<'a>(p: *str<'a>)`), or read through it here (`*q`)"),
        );
    }

    fn refuse_storage(&mut self, e: &hir::Expr, why: &str) {
        self.out.push(
            Diag::error(e.span, format!("this view is of static storage (a `[dyn]str`'s element, a plain struct's field, a global): {why}"))
                .note(None, "static storage holds only static text, which klc reads as `'static`; a view of a variable's text may be stored through a view given here, so the two can't mix (plan §38.35, LD542)")
                .help("give a view of a local variable (`&x`) here, or copy the text into one first"),
        );
    }

    /// Check an F8 view `e` used in context `c`.
    fn check_use(&mut self, e: &hir::Expr, c: Ctx) {
        let f8 = self.is_f8(e);
        let storage = self.is_storage_view(e);
        match c {
            Ctx::Through | Ctx::Take => {}
            Ctx::Local(id) => {
                if self.locals.contains(&id) && storage {
                    self.refuse_storage(e, "it is given to a variable that holds views of variables' text (LD544)");
                }
            }
            Ctx::Arg(g, k) => match param_f8(self.prog, g, k) {
                Some(true) if storage => self.refuse_storage(e, &format!("`{}` may store text through it (LD542)", self.prog.msg_name(g))),
                Some(_) => {}
                None if f8 => self.refuse(e, "and this parameter's doesn't"),
                None => {}
            },
            Ctx::Swap(other) => {
                if f8 && !other {
                    self.refuse(e, "and `swap` exchanges it with a view of static storage (LD542)");
                } else if storage && other {
                    self.refuse_storage(e, "`swap` would put a variable's text in it (LD542)");
                }
            }
            Ctx::Ret => match ret_f8(self.prog, self.f) {
                Some(true) if storage => self.refuse_storage(e, "the result's lifetime is named, so callers may store text through it (LD544)"),
                Some(_) => {}
                None if f8 => self.refuse(e, "and this function's result doesn't"),
                None => {}
            },
            Ctx::Other if f8 => self.refuse(e, "and it is used here otherwise"),
            Ctx::Other => {}
        }
    }

    /// Walk `e`, whose value is used in context `c`.
    fn expr(&mut self, e: &hir::Expr, c: Ctx) {
        match &e.kind {
            // Transparent: the value's context is the parent's.
            H::Temp(x, _) => return self.expr(x, c),
            H::Block(b) => return self.block(b, c),
            H::If(cond, t, els) => {
                self.expr(cond, Ctx::Other);
                // (A join: if one arm is an F8 view, every arm is, LD544.)
                if self.is_f8(e) {
                    let arms: Vec<&hir::Expr> = t.tail.as_deref().into_iter().chain(els.as_deref()).collect();
                    for a in arms {
                        if self.is_storage_view(a) {
                            self.refuse_storage(a, "another arm of this join is a view of a variable's text (LD544)");
                        }
                    }
                }
                self.block(t, c);
                if let Some(x) = els {
                    self.expr(x, c);
                }
                return;
            }
            H::Match(x, arms) => {
                self.expr(x, Ctx::Other);
                let join = self.is_f8(e);
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.expr(g, Ctx::Other);
                    }
                    if join && self.is_storage_view(&a.body) {
                        self.refuse_storage(&a.body, "another arm of this join is a view of a variable's text (LD544)");
                    }
                    self.expr(&a.body, c);
                }
                return;
            }
            H::Return(Some(x), _) => return self.expr(x, Ctx::Ret),
            _ => {}
        }
        if self.is_f8(e) || self.is_storage_view(e) {
            self.check_use(e, c);
        }
        // The children's contexts.
        match &e.kind {
            H::Deref(x) | H::Field(x, _) | H::Len(x) | H::Cap(x) => self.expr(x, Ctx::Through),
            H::Index(b, i) => {
                self.expr(b, Ctx::Through);
                self.expr(i, Ctx::Other);
            }
            H::Slice(b, lo, hi, _) => {
                self.expr(b, Ctx::Through);
                for x in [lo, hi].into_iter().flatten() {
                    self.expr(x, Ctx::Other);
                }
            }
            H::Call(g, _, xs, _) => {
                for (k, x) in xs.iter().enumerate() {
                    self.expr(x, Ctx::Arg(*g, k));
                }
            }
            H::Swap(a, b) => {
                let (fa, fb) = (self.is_f8(a), self.is_f8(b));
                self.expr(a, Ctx::Swap(fb));
                self.expr(b, Ctx::Swap(fa));
            }
            H::Take(x) => self.expr(x, Ctx::Take),
            // (A `&` of a place: the place is read through, not used.)
            H::AddrOf(x) => self.expr(x, Ctx::Through),
            _ => {
                for ch in crate::own::children(e) {
                    match ch {
                        crate::own::Child::E(x) => self.expr(x, Ctx::Other),
                        crate::own::Child::B(b) => self.block(b, Ctx::Other),
                    }
                }
            }
        }
    }

    fn block(&mut self, b: &hir::Block, c: Ctx) {
        for s in &b.stmts {
            self.stmt(s);
        }
        if let Some(t) = &b.tail {
            self.expr(t, c);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let(id, x) => self.expr(x, Ctx::Local(*id)),
            Stmt::Assign(p, x, _) => {
                match &crate::borrow::strip(p).kind {
                    H::Local(id) => self.expr(x, Ctx::Local(*id)),
                    _ => {
                        self.expr(p, Ctx::Through);
                        self.expr(x, Ctx::Other);
                    }
                }
            }
            Stmt::CompoundAssign(_, p, x) => {
                self.expr(p, Ctx::Through);
                self.expr(x, Ctx::Other);
            }
            Stmt::Defer(s) => self.stmt(s),
            Stmt::Expr(x) => self.expr(x, Ctx::Other),
        }
    }
}

/// The values `let` and assignments give each local (for the fixpoint).
fn local_sources<'a>(b: &'a hir::Block, out: &mut Vec<(usize, &'a hir::Expr)>) {
    crate::own::walk_block(
        b,
        &mut |_| {},
        &mut |s| match s {
            Stmt::Let(id, x) => out.push((*id, x)),
            Stmt::Assign(p, x, _) => {
                if let H::Local(id) = crate::borrow::strip(p).kind {
                    out.push((id, x));
                }
            }
            _ => {}
        },
    );
}

/// The walk over every function (milestone LT1+, LD532): its errors, and
/// each function's F8 locals in `prog.f8_locals` (own.rs's F9).
pub fn walk(prog: &mut Program, diags: &mut Diags) {
    let mut all: HashMap<usize, BTreeSet<usize>> = HashMap::new();
    let mut out = Vec::new();
    for id in 0..prog.funcs.len() {
        let f = &prog.funcs[id];
        if f.bodiless() {
            continue;
        }
        let mut w = Walk { prog, f: id, locals: BTreeSet::new(), out: Vec::new() };
        for (k, &p) in f.params.iter().enumerate() {
            if param_f8(prog, id, k).is_some() {
                w.locals.insert(p);
            }
        }
        let mut srcs = Vec::new();
        local_sources(&f.body, &mut srcs);
        loop {
            let more: Vec<usize> = srcs.iter().filter(|(l, _)| !w.locals.contains(l)).filter(|(_, x)| w.is_f8(x)).map(|(l, _)| *l).collect();
            if more.is_empty() {
                break;
            }
            w.locals.extend(more);
        }
        w.block(&f.body, Ctx::Ret);
        out.append(&mut w.out);
        if !w.locals.is_empty() {
            all.insert(id, w.locals);
        }
    }
    out.sort_by_key(|d| (d.span.lo, d.span.hi));
    out.dedup_by(|a, b| a.span == b.span && a.msg == b.msg);
    for d in out {
        diags.push(d);
    }
    prog.f8_locals = all;
}
