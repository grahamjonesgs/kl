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
//! A view of static storage may not go where an F8 view must (LD542,
//! LD544): a writable F8 parameter, a writable F8 result, an F8 local, the
//! other side of an F8 view's `swap`, or an arm of a join whose other arm
//! is an F8 view.
//!
//! Fail closed (LT1p-c7, the built review's B1): in a function where an
//! F8 view may be (`origin`), a value of an F8 pointee's view type is an
//! F8 view unless it is recognisably a view of static storage (`storage`):
//! `&` of a global, of a plain struct's field or of an owner's element, a
//! local only ever given such views, a call at a non-F8 result position, a
//! field or element read from a value (which no F8 view may enter), `&*q`
//! of such a `q`. So `&*q` of an F8 view `q` is an F8 view. In any other
//! function no F8 view can be (each way in is refused), and every such
//! value is static storage, as main reads it.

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
    // (LT1p-c11, LD739: the pointee's lifetimes, as `param_f8` tests
    // `held`; the view's own label isn't F8. An unwritten `-> *const str`
    // has no F8 pointee label.)
    let r = f.inst.as_ref().map_or(f, |(b, _)| &prog.funcs[*b]).regions.as_deref()?;
    let ls = &r.ret_f8;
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
    /// `swap`'s side, with whether the other side is an F8 view, and whether
    /// it is a storage view (which reports the mix, once: LT1p-c8, NIT 10).
    Swap(bool, bool),
    Take,
    /// The function's result (a `return` or the body's tail).
    Ret,
    /// Anything else.
    Other,
}

/// Does function `g`'s signature have an F8 position (a parameter or the
/// result)?
fn has_f8_pos(prog: &Program, g: usize) -> bool {
    ret_f8(prog, g).is_some() || (0..prog.funcs[g].params.len()).any(|k| param_f8(prog, g, k).is_some())
}

/// Can an F8 view be in function `id` (LT1p-c7, LD720 scoped): it has an
/// F8 position, an F8 form, or a call or value of a function with one.
/// (`pos`: `has_f8_pos` of each function.)
fn origin(prog: &Program, id: usize, pos: &[bool]) -> bool {
    let f = &prog.funcs[id];
    if pos[id] {
        return true;
    }
    let mut found = false;
    crate::own::walk_block(
        &f.body,
        &mut |e| match &e.kind {
            H::AddrOf(_) if prog.f8_forms.contains(&(e.span.lo, e.span.hi)) => found = true,
            H::Call(g, ..) | H::FuncRef(g, _) | H::DynCall(g, ..) if pos.get(*g).copied().unwrap_or(false) => found = true,
            _ => {}
        },
        &mut |_| {},
    );
    found
}

struct Walk<'p> {
    prog: &'p Program,
    f: usize,
    locals: BTreeSet<usize>,
    /// An F8 view may be in this function (`origin`).
    on: bool,
    out: Vec<Diag>,
}

impl Walk<'_> {
    fn d(&self) -> crate::types::Defs<'_> {
        defs(self.prog)
    }

    /// Is `e`'s value an F8 view (a join: any of its values)? Fail closed:
    /// any view of an F8 pointee's type that isn't recognisably static
    /// storage.
    fn is_f8(&self, e: &hir::Expr) -> bool {
        self.on && crate::types::f8_ptr(&e.ty, &self.d()) && !matches!(e.ty, Type::Never) && !self.storage(e)
    }

    /// Is `e` a view of an F8 pointee's type that isn't an F8 view (static
    /// storage, by LD542)?
    fn is_storage_view(&self, e: &hir::Expr) -> bool {
        crate::types::f8_ptr(&e.ty, &self.d()) && !matches!(e.ty, Type::Never) && !self.is_f8(e)
    }

    /// Is `e`'s value (of an F8 pointee's view type) recognisably a view of
    /// static storage (LD542, LD722)? A join: all of its values.
    fn storage(&self, e: &hir::Expr) -> bool {
        match &e.kind {
            H::Temp(x, _) => self.storage(x),
            H::Block(b) => b.tail.as_ref().is_none_or(|t| self.storage(t)),
            H::If(_, t, els) => t.tail.as_ref().is_none_or(|x| self.storage(x)) && els.as_ref().is_none_or(|x| self.storage(x)),
            H::Match(_, arms) => arms.iter().all(|a| self.storage(&a.body)),
            // (A local given only storage views: the fixpoint.)
            H::Local(id) => !self.locals.contains(id),
            H::Call(g, _, _, _) => ret_f8(self.prog, *g).is_none(),
            H::AddrOf(p) => !self.prog.f8_forms.contains(&(e.span.lo, e.span.hi)) && self.storage_place(p),
            // (A call through a function value or `dyn` returns no F8 view:
            // no function with an F8 position can be a function value
            // (`fn_value_gate`, LD738), and a trait's method has no F8
            // result: an F8 result is a written pointee lifetime
            // (`ret_f8`, LT1p-c11, LD739), and a trait's method takes no
            // written lifetime (regions.rs refuses one, "on a trait's
            // method"). An unwritten `-> *const str` views static text.)
            H::DynCall(g, ..) => {
                debug_assert!(ret_f8(self.prog, *g).is_none(), "LD738: a `dyn` call with an F8 result");
                true
            }
            // (No F8 view enters a struct, tuple, array or global, or a
            // `break` value, LD724: each is refused. A box's content holds
            // static text: `&*b` isn't an F8 form.)
            H::Global(_) | H::Null | H::Field(..) | H::Index(..) | H::CallIndirect(..) | H::Loop(_) | H::Retype(_) => true,
            _ => false,
        }
    }

    /// Is the place `p` static storage (`&p` not an F8 form): a global, a
    /// plain struct's field, an owner's element, or `*q` of a storage view
    /// `q`?
    fn storage_place(&self, p: &hir::Expr) -> bool {
        let d = self.d();
        match &crate::borrow::strip(p).kind {
            H::Global(_) | H::Index(..) => true,
            H::Deref(q) => crate::types::f8_ptr(&q.ty, &d) && self.storage(q),
            H::Field(b, _) => (!crate::types::tuple_like(&b.ty, &d) && !crate::types::view_struct(&b.ty, &d)) || self.storage_place(b),
            _ => false,
        }
    }

    #[track_caller]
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

    #[track_caller]
    fn refuse_storage(&mut self, e: &hir::Expr, why: &str) {
        self.out.push(
            Diag::error(e.span, format!("this view is of storage (a `[dyn]str`'s element, a plain struct's field, a global): {why}"))
                .note(None, "klc reads storage as holding only static text (or, in a `[dyn]str` that may hold a variable's text, text that stays in its function: plan §38.36); a view of a variable's text may be stored through a view given here, so the two can't mix (plan §38.35, LD542)")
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
                let l = &self.prog.funcs[self.f].locals[id];
                if f8 && self.prog.f8_written.contains(&(l.span.lo, l.span.hi)) {
                    let (name, shown) = (l.name.clone(), crate::types::TypeDisplay { ty: &l.ty, defs: self.prog.defs() }.to_string());
                    self.out.push(
                        Diag::error(e.span, format!("`{name}`'s type is written, `{shown}`: in a body that is a view of static text, and this is a view of a variable's text or views (plan §38.35, F8, LD723)"))
                            .note(None, "a lifetime can't be written in a body's type, so a written type reads as main's: static text only")
                            .help(format!("leave the type out: `let {name} = ...`")),
                    );
                } else if self.locals.contains(&id) && storage {
                    self.refuse_storage(e, "it is given to a variable that holds views of variables' text (LD544)");
                }
            }
            // (LD739 relies on this, its argument 2: an F8 view given to a
            // parameter that isn't F8 is refused, so a non-F8 callee never
            // receives one to return.)
            Ctx::Arg(g, k) => match param_f8(self.prog, g, k) {
                Some(true) if storage => self.refuse_storage(e, &format!("`{}` may store text through it (LD542)", self.prog.msg_name(g))),
                Some(_) => {}
                None if f8 => self.refuse(e, "and this parameter's doesn't"),
                None => {}
            },
            Ctx::Swap(other, other_storage) => {
                if f8 && !other && !other_storage {
                    self.refuse(e, "and `swap` exchanges it with a view of storage (LD542)");
                } else if storage && other {
                    self.refuse_storage(e, "`swap` would put a variable's text in it (LD542)");
                }
            }
            // (LD739 relies on this, its argument 1: in every body an F8
            // view reaching a result that names no F8 lifetime is refused,
            // so a non-F8 function never returns one.)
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
            // (LD738, the gate: no function value of a function with an F8
            // position.)
            H::FuncRef(g, _) => {
                if let Some(d) = fn_value_gate(self.prog, *g, e.span) {
                    self.out.push(d);
                }
                return;
            }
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
                let (sa, sb) = (self.is_storage_view(a), self.is_storage_view(b));
                self.expr(a, Ctx::Swap(fb, sb));
                self.expr(b, Ctx::Swap(fa, sa));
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

/// LD738 (LT1p-c10, the built review's BLOCKER 12): a function with an F8
/// position can't be a function value, wherever the value is formed (`let
/// g = f`, an argument, a field, a result, a coercion to `Fn` or `dyn Fn`,
/// a global's value): a function type has no lifetimes, so a call through
/// it couldn't follow an F8 view in or out. Direct calls are unchanged.
/// (LD739 relies on this, its argument 4: a function value's call has no
/// F8 result.)
fn fn_value_gate(prog: &Program, g: usize, span: crate::diag::Span) -> Option<Diag> {
    if !has_f8_pos(prog, g) {
        return None;
    }
    let name = if prog.closure_shown(g).is_some() { "this closure".to_string() } else { format!("`{}`", prog.msg_name(g)) };
    Some(
        Diag::error(span, format!("{name} can't be a function value: its signature names the lifetime of what a view of a view points to (plan §38.35, F8), which a function type can't say; call it directly"))
            .note(None, "a view of a value that holds views is followed only along direct calls whose signatures name its lifetime (LD532); a call through a function value can't be")
            .help("call it directly where it is needed, or wrap the call in a function that takes no such view"),
    )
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
    let pos: Vec<bool> = (0..prog.funcs.len()).map(|g| has_f8_pos(prog, g)).collect();
    let on: Vec<bool> = (0..prog.funcs.len()).map(|g| !prog.funcs[g].bodiless() && origin(prog, g, &pos)).collect();
    // (LD738's gate for function values outside bodies: a global's or a
    // constant's value.)
    for e in prog.globals.iter().filter(|g| !g.extern_).map(|g| &g.init).chain(prog.assoc_values.iter().flatten()) {
        crate::own::walk_expr(
            e,
            &mut |x| {
                if let H::FuncRef(g, _) = &x.kind
                    && let Some(d) = fn_value_gate(prog, *g, x.span)
                {
                    out.push(d);
                }
            },
            &mut |_| {},
        );
    }
    for id in 0..prog.funcs.len() {
        let f = &prog.funcs[id];
        if f.bodiless() {
            continue;
        }
        let mut w = Walk { prog, f: id, locals: BTreeSet::new(), on: on[id], out: Vec::new() };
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
    prog.f8_fns = (0..on.len()).filter(|&g| on[g]).collect();
}

/// Is `q`'s value an F8 view in function `id`, whose F8 locals are
/// `locals` (own.rs's F9, by the walk's fail-closed reading)?
pub fn f8_value(prog: &Program, id: usize, locals: &BTreeSet<usize>, q: &hir::Expr) -> bool {
    let w = Walk { prog, f: id, locals: locals.clone(), on: prog.f8_fn(id), out: Vec::new() };
    w.is_f8(q)
}
