//! Call-only and result-only type parameters (milestone J, plan §30.5.5,
//! §30.5.9): worked out from the templates after every body is checked,
//! by a walk over every mention of the parameter (in a type, written or
//! inferred) and a fixpoint over the calls between functions; then the
//! calls that gave a view closure (or a view of one) to an `Fn`-bounded
//! parameter, or `()` to a result parameter, are checked against it.
//!
//! A parameter `F` with an `Fn`-family bound is *call-only* when it is the
//! whole type of parameters (or `*F`, `*const F`) and nowhere else in the
//! signature (rule 1), and in the body every value of a type mentioning
//! `F` is `F`, `*F`, `*const F` or a closure capturing one, only called,
//! bound to a local, given to another call-only parameter, captured, or
//! left to be dropped (rule 2). A parameter `R` is *result-only* when its
//! values are only results: a call's, bound to locals, returned, wrapped
//! in `Some`/`Ok`/`Err` and matched out, or discarded. A trait's method
//! decides for every `impl` of it, which must keep it (rule 3).

use super::*;
use crate::names::TraitFn;
use crate::types::{ParamId, ParamOf};

/// Why a parameter isn't call-only (or result-only): where, and what.
pub(crate) type Reason = (Span, String);

/// The verdicts: (function, parameter) → None when it is call-only
/// (result-only), else the first reason it isn't.
#[derive(Default, Debug)]
pub(crate) struct Verdicts {
    pub call_only: HashMap<(usize, ParamId), Option<Reason>>,
    pub result_only: HashMap<(usize, ParamId), Option<Reason>>,
}

impl Verdicts {
    pub fn is_call_only(&self, f: usize, p: ParamId) -> bool {
        matches!(self.call_only.get(&(f, p)), Some(None))
    }

    pub fn is_result_only(&self, f: usize, p: ParamId) -> bool {
        matches!(self.result_only.get(&(f, p)), Some(None))
    }
}

/// A call that gave an `Fn`-bounded parameter a view (a view closure, a
/// view of a closure or of a parameter), or a result parameter `()`:
/// accepted while checking, and checked here once the verdicts are known.
#[derive(Clone, Debug)]
pub(crate) struct Obligation {
    pub func: usize,
    pub param: ParamId,
    pub arg: Type,
    pub span: Span,
    /// `()` for a result parameter (else a view for an `Fn` one).
    pub unit: bool,
    /// Where the statement with the call starts (a quick fix's `let`).
    pub stmt_lo: Option<u32>,
}

/// How a type mentions the parameter being judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum M {
    /// Not at all.
    No,
    /// As one of the values the rule allows (`F`, `*F`, `*const F`, a
    /// closure holding one by value; `R`, `Option<R>`, `Result<R, E>`):
    /// allowed only where the rule allows such a value.
    Val,
    /// Only inside closures that hold a view of it (call-only), or only
    /// in a closure's result (result-only): allowed anywhere.
    Free,
    /// Anywhere else: the parameter isn't call-only (result-only).
    Bad,
}

struct Ctx<'a> {
    g: &'a Globals,
    funcs: &'a HashMap<usize, &'a hir::Func>,
    v: &'a Verdicts,
    p: ParamId,
    pname: String,
    result: bool,
}

impl Ctx<'_> {
    fn mentions(&self, t: &Type) -> bool {
        let mut ps = Vec::new();
        generic::params_of(t, &self.g.defs(), &mut ps);
        ps.contains(&self.p)
    }

    fn show(&self, t: &Type) -> String {
        self.g.show(t).to_string()
    }

    /// A closure's type: its fields' and signature's types.
    fn closure_parts(&self, t: &Type) -> Option<(Vec<Type>, Vec<Type>, Type)> {
        let d = self.g.defs();
        let (_, ps, r) = crate::types::closure_sig(t, &d)?;
        let Type::Struct(id) = t else { return None };
        Some((d.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect(), ps, r))
    }

    /// The types `t` is made of (as `params_of` goes through them).
    fn parts(&self, t: &Type) -> Vec<Type> {
        let d = self.g.defs();
        match t {
            Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => vec![(**e).clone()],
            Type::Fn(ps, r) => ps.iter().cloned().chain(std::iter::once((**r).clone())).collect(),
            Type::Struct(id) if d.structs[*id].tuple || d.structs[*id].generic.is_some() => d.structs[*id].fields.iter().map(|(_, x)| x.clone()).collect(),
            Type::Tagged(id) if d.enums[*id].generic.is_some() => d.enums[*id].generic.as_ref().unwrap().1.clone(),
            _ => crate::types::generic_parts(t, &d).map(|(_, _, a)| a).unwrap_or_default(),
        }
    }

    fn class(&self, t: &Type) -> M {
        if !self.mentions(t) {
            return M::No;
        }
        if self.result { self.class_r(t) } else { self.class_f(t) }
    }

    fn class_f(&self, t: &Type) -> M {
        let f = Type::Param(self.p);
        if *t == f || matches!(t, Type::Ptr(x, View::Mut | View::Const) if **x == f) {
            return M::Val;
        }
        // A view of a closure holding `f` by value (rule 2(d): it is called,
        // and an `Fn`/`FnMut` call takes `&h`; the core review's M3) is as
        // `*F` is.
        if let Type::Ptr(x, View::Mut | View::Const) = t
            && self.closure_parts(x).is_some()
            && self.class_f(x) == M::Val
        {
            return M::Val;
        }
        if let Some((fields, ps, r)) = self.closure_parts(t) {
            if ps.iter().chain(std::iter::once(&r)).any(|x| self.mentions(x)) {
                return M::Bad;
            }
            let mut by_value = false;
            for x in fields.iter().filter(|x| self.mentions(x)) {
                match (x, self.class_f(x)) {
                    // A view of `f` (or of a closure holding one).
                    (Type::Ptr(..), M::Val | M::Free) => {}
                    (_, M::Val) => by_value = true,
                    (_, M::Free) => {}
                    _ => return M::Bad,
                }
            }
            return if by_value { M::Val } else { M::Free };
        }
        // Inside another type: only through closures that view it.
        let parts = self.parts(t);
        let free = !parts.is_empty() && parts.iter().filter(|x| self.mentions(x)).all(|x| self.class_f(x) == M::Free);
        if free && !matches!(t, Type::Ptr(_, View::Own) | Type::Dyn(_) | Type::Array(..)) {
            M::Free
        } else {
            M::Bad
        }
    }

    fn class_r(&self, t: &Type) -> M {
        let r = Type::Param(self.p);
        if *t == r {
            return M::Val;
        }
        let d = self.g.defs();
        if let Type::Tagged(id) = t
            && let Some((_, args)) = &d.enums[*id].generic
            && args.iter().all(|a| *a == r || !self.mentions(a))
        {
            return M::Val;
        }
        if let Some((fields, ps, ret)) = self.closure_parts(t) {
            if fields.iter().chain(&ps).any(|x| self.mentions(x)) || self.class_r(&ret) == M::Bad {
                return M::Bad;
            }
            return M::Free;
        }
        M::Bad
    }

    /// Is `f` a call of an `Fn` trait's method (the template's call)?
    fn fn_trait_call(&self, f: usize) -> bool {
        matches!(self.g.funcs.get(f).and_then(|s| s.trait_fn.clone()), Some(TraitFn::Decl(t, _)) if self.g.traits.lang.fn_kind(t).is_some())
    }

    /// A closure's body function.
    fn closure_body(&self, f: usize) -> bool {
        f >= self.g.funcs.len() && self.funcs.get(&f).is_some_and(|x| x.name.contains("{closure#"))
    }

    fn callee_name(&self, f: usize) -> String {
        match self.g.funcs.get(f) {
            Some(s) => crate::names::shown_msg(&s.key),
            None => self.funcs.get(&f).map_or_else(String::new, |x| x.name.clone()),
        }
    }

    /// The parameter types of function `f` (its receiver first).
    fn param_types(&self, f: usize) -> Vec<Type> {
        match self.funcs.get(&f) {
            Some(x) => x.params.iter().map(|&l| x.locals[l].ty.clone()).collect(),
            None => self.g.funcs.get(f).map(|s| s.params.clone()).unwrap_or_default(),
        }
    }
}

/// The walk over one body (a function's, or a closure's in it) for one
/// parameter: the first mention the rule doesn't allow.
struct Walk<'a, 'b> {
    c: &'b Ctx<'a>,
    /// The closure body's receiver (always allowed in its own body).
    recv: Option<LocalId>,
    bad: Option<Reason>,
}

impl Walk<'_, '_> {
    fn fail(&mut self, span: Span, what: String) {
        if self.bad.is_none() {
            self.bad = Some((span, what));
        }
    }

    fn block(&mut self, b: &hir::Block, tail_ok: bool) {
        for s in &b.stmts {
            self.stmt(s);
        }
        if let Some(t) = &b.tail {
            self.expr(t, tail_ok);
        }
    }

    fn stmt(&mut self, s: &hir::Stmt) {
        match s {
            hir::Stmt::Let(_, x) => self.expr(x, true),
            // Discarded: a result may be (result-only); a call-only value
            // isn't dropped early by hand.
            hir::Stmt::Expr(x) => self.expr(x, self.c.result),
            hir::Stmt::Assign(p, x, _) | hir::Stmt::CompoundAssign(_, p, x) => {
                self.expr(p, false);
                self.expr(x, false);
            }
            hir::Stmt::Defer(s) => self.stmt(s),
        }
    }

    /// What the rule calls a value used where it can't be.
    fn misuse(&self, e: &hir::Expr) -> String {
        let n = &self.c.pname;
        let t = self.c.show(&e.ty);
        if self.c.result {
            format!("a value of type `{t}` (holding an `{n}`) used other than as a result")
        } else {
            format!("a value of type `{t}` used other than by a call, a `let`, a call-only parameter or a closure")
        }
    }

    fn expr(&mut self, e: &hir::Expr, ok: bool) {
        if self.bad.is_some() {
            return;
        }
        // The closure body's own receiver.
        if let Some(r) = self.recv {
            match &e.kind {
                H::Local(id) if *id == r => return,
                H::Deref(x) if matches!(x.kind, H::Local(id) if id == r) => return,
                _ => {}
            }
        }
        let n = self.c.pname.clone();
        match self.c.class(&e.ty) {
            M::Bad => return self.fail(e.span, format!("`{}` holds `{n}` {}", self.c.show(&e.ty), if self.c.result { "other than as a result" } else { "in another type" })),
            M::Val if !ok => {
                let what = self.misuse(e);
                return self.fail(e.span, what);
            }
            _ => {}
        }
        let res = self.c.result;
        match &e.kind {
            H::LayoutOf(_, t, _) if self.c.mentions(t) => self.fail(e.span, format!("`size_of`/`align_of` of a type holding `{n}`")),
            H::AssocConst(_, ts, _) | H::FuncRef(_, ts) if ts.iter().any(|t| self.c.mentions(t)) => self.fail(e.span, format!("a function value or constant of `{n}`")),
            H::Call(f, ts, args, _) => self.call(*f, ts, args, e.span),
            // Milestone Y (plan §36.4.3): `box e` or a trait object made of
            // a value of a type naming the parameter keeps it.
            H::BoxNew(x) | H::Unsize(x) if self.c.mentions(&x.ty) => self.fail(e.span, format!("a `box` or a trait object of a value of `{n}`")),
            H::StructLit(fs) => {
                let closure = crate::types::is_closure(&e.ty, &self.c.g.defs());
                for (_, x) in fs {
                    self.expr(x, closure);
                }
            }
            H::AddrOf(x) => {
                let v = self.c.class(&e.ty) == M::Val;
                self.expr(x, ok && v && !res);
            }
            H::Deref(x) | H::Temp(x, _) | H::MoveOut(x) => self.expr(x, ok),
            H::Variant(_, _, xs) => {
                for x in xs {
                    self.expr(x, ok && res);
                }
            }
            H::Block(b) => self.block(b, ok && res),
            H::If(c, t, els) => {
                self.expr(c, false);
                self.block(t, ok && res);
                if let Some(x) = els {
                    self.expr(x, ok && res);
                }
            }
            H::Match(s, arms) => {
                self.expr(s, res);
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.expr(g, false);
                    }
                    self.expr(&a.body, ok && res);
                }
            }
            H::Return(x, _) => {
                if let Some(x) = x {
                    self.expr(x, res);
                }
            }
            _ => self.children(e),
        }
    }

    /// Every child, where nothing is allowed.
    fn children(&mut self, e: &hir::Expr) {
        let mut kids: Vec<&hir::Expr> = Vec::new();
        let mut blocks: Vec<&hir::Block> = Vec::new();
        match &e.kind {
            H::IrqRestore(x) | H::WaitShared(x) | H::WaitPoll(x) | H::Free(x) | H::Drop(x) | H::Forget(x) | H::Take(x) | H::Clone(x) | H::Retype(x) | H::Panic(x) | H::Unary(_, x) | H::Cast(x) | H::ArrayRepeat(x, _) | H::RegWrite(_, x) | H::RegCompound(_, _, x) | H::Len(x) | H::Cap(x) | H::BoxNew(x) | H::Unsize(x) => kids.push(x),
            H::Alloc(x) => kids.extend(x.iter().map(|b| &**b)),
            H::DynCall(_, _, xs, _) => kids.extend(xs),
            H::Cmp(_, a, b) | H::Swap(a, b) | H::Binary(_, a, b) | H::Index(a, b) | H::Equal(_, a, b) | H::Order(_, a, b) => {
                kids.push(a);
                kids.push(b);
            }
            H::Atomic(_, p, xs, _) => {
                kids.push(p);
                kids.extend(xs);
            }
            H::Append(p, xs) => {
                kids.push(p);
                kids.extend(xs);
            }
            H::Reserve(p, n) => {
                kids.push(p);
                kids.push(n);
            }
            H::ArrayLit(xs) | H::Print(xs, _) | H::FloatOp(_, xs) => kids.extend(xs),
            H::CallIndirect(c, xs) => {
                kids.push(c);
                kids.extend(xs);
            }
            H::RegWait(w) => {
                kids.extend(w.old.iter());
                if let Some((t, _, b)) = &w.within {
                    kids.push(t);
                    blocks.push(b);
                }
            }
            H::Field(b, _) => kids.push(b),
            H::Slice(b, lo, hi, _) => {
                kids.push(b);
                kids.extend(lo.iter().map(|x| &**x));
                kids.extend(hi.iter().map(|x| &**x));
            }
            H::While(c, b) => {
                kids.push(c);
                blocks.push(b);
            }
            H::Loop(b) => blocks.push(b),
            H::ForRange(_, lo, hi, _, b) => {
                kids.push(lo);
                kids.push(hi);
                blocks.push(b);
            }
            H::ForEach(_, s, b) | H::ForEachRef(_, s, b, _) => {
                kids.push(s);
                blocks.push(b);
            }
            H::Break(_, x, _) => kids.extend(x.iter().map(|b| &**b)),
            _ => {}
        }
        // A field read off the closure's own receiver: the capture itself,
        // as allowed as its use.
        for k in kids {
            self.expr(k, false);
        }
        for b in blocks {
            self.block(b, false);
        }
    }

    fn call(&mut self, f: usize, ts: &[Type], args: &[hir::Expr], span: Span) {
        let c = self.c;
        let n = c.pname.clone();
        // The `Fn` traits' call: the receiver may be `f`.
        if c.fn_trait_call(f) {
            if ts.get(1).is_some_and(|a| c.mentions(a)) {
                return self.fail(span, format!("a call whose arguments hold `{n}`"));
            }
            if let Some(r) = args.first() {
                self.expr(r, !c.result);
            }
            for a in args.iter().skip(1) {
                self.expr(a, false);
            }
            return;
        }
        // A closure's body called: the closure is its receiver.
        if c.closure_body(f) {
            for (i, a) in args.iter().enumerate() {
                self.expr(a, i == 0 && !c.result);
            }
            return;
        }
        let gens: Vec<ParamId> = c.g.funcs.get(f).map(|s| s.generics.clone()).unwrap_or_default();
        let pts = c.param_types(f);
        let name = c.callee_name(f);
        // The type arguments: each holding the parameter must be the
        // callee's call-only (result-only) parameter's.
        for (q, t) in gens.iter().zip(ts) {
            match c.class(t) {
                M::No | M::Free => {}
                _ if c.result => {
                    if !(*t == Type::Param(c.p) && c.v.is_result_only(f, *q)) {
                        return self.fail(span, format!("gives `{n}` to `{name}`, which does more with its `{}` than return it", c.g.params[*q].name));
                    }
                }
                M::Val if c.v.is_call_only(f, *q) => {}
                _ => return self.fail(span, format!("gives `{n}` to `{name}`, which keeps its `{}`", c.g.params[*q].name)),
            }
        }
        for (i, a) in args.iter().enumerate() {
            // The argument may hold `f` if its parameter is `G`, `*G` or
            // `*const G` of a call-only `G`.
            let allowed = !c.result
                && pts.get(i).is_some_and(|pt| {
                    let q = match pt {
                        Type::Param(q) => Some(*q),
                        Type::Ptr(x, View::Mut | View::Const) => match &**x {
                            Type::Param(q) => Some(*q),
                            _ => None,
                        },
                        _ => None,
                    };
                    q.is_some_and(|q| gens.contains(&q) && c.v.is_call_only(f, q))
                });
            if !allowed && c.class(&a.ty) == M::Val {
                let t = c.show(&a.ty);
                return self.fail(a.span, if c.result { format!("gives a value of type `{t}` to `{name}`") } else { format!("gives `{t}` to `{name}`, which keeps it") });
            }
            self.expr(a, allowed);
        }
    }
}

/// The closure bodies under each function (nested ones too), by the
/// function they are in.
fn closures_by_root(g: &Globals, funcs: &HashMap<usize, &hir::Func>) -> HashMap<usize, Vec<usize>> {
    let mut enc: HashMap<usize, usize> = HashMap::new();
    for s in g.structs.iter() {
        if let Some(c) = &s.closure
            && let Some(e) = c.enc
            && funcs.contains_key(&c.body)
        {
            enc.insert(c.body, e);
        }
    }
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    for &b in enc.keys() {
        let mut r = b;
        let mut n = 0;
        while let Some(&e) = enc.get(&r) {
            r = e;
            n += 1;
            if n > 1000 {
                break;
            }
        }
        out.entry(r).or_default().push(b);
    }
    for v in out.values_mut() {
        v.sort();
    }
    out
}

/// `closures_by_root` for V-a's walk (check/viewparams.rs).
pub(super) fn closures_by_root_pub(g: &Globals, funcs: &HashMap<usize, &hir::Func>) -> HashMap<usize, Vec<usize>> {
    closures_by_root(g, funcs)
}

/// Rule 1 (the signature) for parameter `p` of function `f`.
fn rule1(c: &Ctx, f: usize) -> Option<Reason> {
    let sig = &c.g.funcs[f];
    let span = c.g.params[c.p].span;
    let n = &c.pname;
    let pts = c.param_types(f);
    if c.result {
        if pts.iter().any(|t| c.mentions(t)) {
            return Some((span, format!("a parameter's type holds `{n}`")));
        }
        if c.class(&sig.ret) == M::Bad {
            return Some((span, format!("the result `{}` holds `{n}` in another type", c.show(&sig.ret))));
        }
    } else {
        let whole = |t: &Type| c.class_f(t) == M::Val && !crate::types::is_closure(t, &c.g.defs());
        if !pts.iter().any(&whole) {
            return Some((span, format!("no parameter is an `{n}` or a view of one")));
        }
        if let Some(t) = pts.iter().find(|t| c.mentions(t) && !whole(t)) {
            return Some((span, format!("the parameter type `{}` holds `{n}`", c.show(t))));
        }
        if c.mentions(&sig.ret) {
            return Some((span, format!("the result `{}` holds `{n}`", c.show(&sig.ret))));
        }
    }
    // Other bounds' arguments (an `Fn` bound's result may be `R`).
    let once = c.g.traits.lang.fn_once;
    for &q in &sig.generics {
        for i in &c.g.params[q].insts {
            if i.args.iter().any(|a| c.mentions(a)) {
                return Some((span, format!("the bound `{}` of `{}` holds `{n}`", c.g.inst_text(i, &Type::Param(q)), c.g.params[q].name)));
            }
            for (k, b) in &i.bindings {
                let fn_output = Some(i.trait_) == once && *k == 0;
                if c.mentions(b) && !(c.result && fn_output && c.class_r(b) == M::Val) {
                    return Some((span, format!("the bound `{}` of `{}` holds `{n}`", c.g.inst_text(i, &Type::Param(q)), c.g.params[q].name)));
                }
            }
        }
    }
    for (t, i) in &sig.wheres {
        if c.mentions(t) || i.args.iter().any(|a| c.mentions(a)) {
            return Some((span, format!("a `where` clause holds `{n}`")));
        }
    }
    None
}

/// Rule 2 (the body, and the bodies of the closures in it).
fn rule2(c: &Ctx, f: usize, inner: &[usize]) -> Option<Reason> {
    let d = c.g.defs();
    let n = &c.pname;
    for &b in std::iter::once(&f).chain(inner) {
        let Some(func) = c.funcs.get(&b) else { continue };
        let recv = if b == f { None } else { func.params.first().copied().filter(|&l| func.locals[l].name == "self") };
        for (i, l) in func.locals.iter().enumerate() {
            if Some(i) == recv || (b == f && func.params.contains(&i)) {
                continue;
            }
            if c.class(&l.ty) == M::Bad {
                return Some((l.span, format!("`{}` is {}, which holds `{n}` {}", l.name, crate::names::a_code(&c.show(&l.ty)), if c.result { "other than as a result" } else { "in another type" })));
            }
        }
        let mut w = Walk { c, recv, bad: None };
        let res = c.result && (b == f || c.class_r(&func.ret) == M::Val);
        w.block(&func.body, res);
        if w.bad.is_some() {
            return w.bad;
        }
        let _ = &d;
    }
    None
}

/// The verdicts for every function's own parameters (the fixpoint).
pub(crate) fn analyse(g: &Globals, funcs: &[(usize, hir::Func)]) -> Verdicts {
    let index: HashMap<usize, &hir::Func> = funcs.iter().map(|(i, f)| (*i, f)).collect();
    let inner = closures_by_root(g, &index);
    let mut v = Verdicts::default();
    let lang = &g.traits.lang;
    let mut cands: Vec<(usize, ParamId, bool)> = Vec::new();
    for f in 0..g.funcs.len() {
        for &p in &g.funcs[f].generics {
            if g.params[p].of != ParamOf::Func(f) {
                continue;
            }
            let fn_bound = g.params[p].insts.iter().any(|i| lang.fn_kind(i.trait_).is_some());
            // (A result parameter only where an `Fn` bound's result names
            // it: only then may `()` be given for it, `pending_arg`.)
            if fn_bound || in_fn_output(g, f, p) {
                cands.push((f, p, !fn_bound));
            }
        }
    }
    if cands.is_empty() {
        return v;
    }
    let ctx = |v: &Verdicts, f: usize, p: ParamId, result: bool| -> Option<Reason> {
        let c = Ctx { g, funcs: &index, v, p, pname: g.params[p].name.clone(), result };
        if let Some(r) = rule1(&c, f) {
            return Some(r);
        }
        let none = Vec::new();
        rule2(&c, f, inner.get(&f).unwrap_or(&none))
    };
    // Every candidate starts call-only (result-only); one whose body
    // breaks the rule (given the others' verdicts so far) is removed.
    for &(f, p, result) in &cands {
        if result {
            v.result_only.insert((f, p), None);
        } else {
            v.call_only.insert((f, p), None);
        }
    }
    loop {
        let mut changed = false;
        for &(f, p, result) in &cands {
            let now = if result { v.result_only[&(f, p)].is_none() } else { v.call_only[&(f, p)].is_none() };
            if !now {
                continue;
            }
            if let Some(r) = ctx(&v, f, p, result) {
                if result {
                    v.result_only.insert((f, p), Some(r));
                } else {
                    v.call_only.insert((f, p), Some(r));
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    v
}

/// Does an `Fn` bound's result of one of function `f`'s parameters name
/// parameter `p`?
fn in_fn_output(g: &Globals, f: usize, p: ParamId) -> bool {
    let once = g.traits.lang.fn_once;
    let d = g.defs();
    g.funcs[f].generics.iter().any(|&q| {
        g.params[q].insts.iter().filter(|i| Some(i.trait_) == once).any(|i| {
            i.bindings.iter().any(|(_, b)| {
                let mut ps = Vec::new();
                generic::params_of(b, &d, &mut ps);
                ps.contains(&p)
            })
        })
    })
}

/// The parameters of `f` of its own, in order.
fn own_params(g: &Globals, f: usize) -> Vec<ParamId> {
    g.funcs[f].generics.iter().copied().filter(|&p| g.params[p].of == ParamOf::Func(f)).collect()
}

/// Rule 3: an `impl`'s method keeps what its trait's declaration
/// promises (plan §30.5.5, §30.5.9; rustc's E0276 for a stricter `impl`).
pub(crate) fn impls_keep(g: &Globals, v: &Verdicts, diags: &mut Diags) {
    for f in 0..g.funcs.len() {
        let Some(TraitFn::Impl(idx, mi)) = g.funcs[f].trait_fn.clone() else { continue };
        let t = g.traits.impls[idx].trait_;
        if t.0 == usize::MAX || mi == usize::MAX {
            continue;
        }
        let Some(m) = g.traits.defs[t.0].methods.get(mi) else { continue };
        let decl = m.func;
        let (dp, ip) = (own_params(g, decl), own_params(g, f));
        for (a, b) in dp.iter().zip(&ip) {
            let tm = format!("{}.{}", g.trait_name(t), m.name);
            let mname = &m.name;
            if v.is_call_only(decl, *a)
                && let Some(Some((span, why))) = v.call_only.get(&(f, *b))
            {
                let pn = &g.params[*b].name;
                diags.push(
                    Diag::error(*span, format!("`{mname}` here doesn't only call its `{pn}` ({why}), but `{tm}` may be given a closure that holds views"))
                        .note(Some(g.params[*a].span), format!("`{tm}` only calls its `{}`", g.params[*a].name))
                        .help("only call it, bind it to a local, or pass it on to a function that only calls it"),
                );
            }
            if v.is_result_only(decl, *a)
                && let Some(Some((span, why))) = v.result_only.get(&(f, *b))
            {
                let pn = &g.params[*b].name;
                diags.push(
                    Diag::error(*span, format!("`{mname}` here does more with its `{pn}` than return it ({why}), but `{tm}` may be given `()` for it"))
                        .note(Some(g.params[*a].span), format!("`{tm}` only passes its `{}` on as a result", g.params[*a].name)),
                );
            }
        }
    }
}

impl FnChecker<'_> {
    /// May the type argument `t` for parameter `p` be accepted for now,
    /// pending the verdicts (milestone J)? A view (a view closure, a view
    /// of a closure or of a parameter) for an `Fn`-bounded function
    /// parameter; `()` for any other of a function's own parameters.
    pub(super) fn pending_arg(&self, p: ParamId, t: &Type, span: Span) -> bool {
        let ParamOf::Func(f) = self.g.params[p].of else { return false };
        let d = self.g.defs();
        let fn_bound = self.g.params[p].insts.iter().any(|i| self.g.traits.lang.fn_kind(i.trait_).is_some());
        // (`()` only for a parameter some `Fn` bound's result names: any
        // other keeps U's error as it is, `id(h())`; main's programs have
        // no `Fn` bounds.)
        let unit = *t == Type::Unit && in_fn_output(self.g, f, p);
        let view = !unit && crate::types::view_like(t, &d) && fn_bound && callable_view(t, &d);
        if !(view || unit && !fn_bound) {
            return false;
        }
        self.g.obligations.borrow_mut().push(Obligation { func: f, param: p, arg: t.clone(), span, unit, stmt_lo: self.stmt_los.last().copied().flatten() });
        true
    }
}

/// A view that can be called: a view closure, or a view of a closure or
/// of a type parameter (`*F`), or a `*dyn`/`*const dyn` of an `Fn` trait
/// (milestone Y, YD18; the built review's core MAJOR 3).
fn callable_view(t: &Type, d: &crate::types::Defs) -> bool {
    match t {
        Type::Ptr(x, View::Mut | View::Const) => crate::types::is_closure(x, d) || matches!(**x, Type::Param(_)),
        Type::DynPtr(dt, View::Mut | View::Const) => crate::gtraits::dyn_fn_kind(dt, d).is_some(),
        t => crate::types::is_closure(t, d),
    }
}

/// The calls accepted pending the verdicts, checked (milestone J).
pub(crate) fn check_obligations(g: &Globals, v: &Verdicts, funcs: &[(usize, hir::Func)], rescued: &[(Span, ParamId)], j_why: &[((Span, ParamId), Reason)], diags: &mut Diags) {
    let obs = std::mem::take(&mut *g.obligations.borrow_mut());
    let mut seen: Vec<(Span, ParamId)> = Vec::new();
    for o in obs {
        if seen.contains(&(o.span, o.param)) {
            continue;
        }
        seen.push((o.span, o.param));
        let who = crate::names::shown_msg(&g.funcs[o.func].key);
        let pn = g.params[o.param].name.clone();
        if o.unit {
            if v.is_result_only(o.func, o.param) {
                continue;
            }
            let why = v.result_only.get(&(o.func, o.param)).cloned().flatten();
            // (U's message, and why this parameter isn't result-only.)
            let mut d = Diag::error(o.span, "`()` holds nothing, so it can't be a type argument").note(None, "a generic item may store, pass and box its type parameters, which `()` can't be");
            if let Some((at, what)) = why {
                d = d.note(Some(at), format!("`{who}`'s `{pn}` may be `()` only if it is only passed on as a result, and it isn't: {what}"));
            }
            // (One of J's lazy adapters given a closure that returns
            // nothing: what to call instead, plan §30.6.2.)
            if let Some((m, _)) = crate::jlib::adapter_fn(g, o.func) {
                // (Its items, not the closure's result, which may be an
                // `Option<()>`: the J-b core review's NIT 6.)
                d = d.note(None, format!("`{m}`'s items would be `()` values"));
                let help = match m {
                    "filter_map" | "map_while" => "to keep or count the values a test accepts, `filter` with a `bool` (`.filter(|x| ...).count()`)",
                    _ => "to run the closure on each item, call `for_each` with it; to look at each item as it passes, `inspect`",
                };
                diags.push(d.help(help));
                continue;
            }
            diags.push(d.help("`Option<()>` and `Result<(), E>` accept it"));
            continue;
        }
        if v.is_call_only(o.func, o.param) {
            continue;
        }
        // A closure-held view for a parameter that admits views
        // (milestone V-a, VA1).
        if rescued.contains(&(o.span, o.param)) {
            continue;
        }
        let why = v.call_only.get(&(o.func, o.param)).cloned().flatten();
        let shown = g.show(&o.arg).to_string();
        // One of J's lazy adapters (plan §30.6.6): what it keeps the
        // closure in, and the consumers, which take it.
        if let Some((m, t)) = crate::jlib::adapter_fn(g, o.func) {
            let mut d = Diag::error(o.span, format!("`{m}` keeps its closure (in an `iter.{t}`), so the closure can't hold a view"))
                .note(None, format!("the closure (`{shown}`) holds a view, so it can be given only to a function that only calls it; a lazy adapter keeps it until the values are asked for"));
            // Why it can't hold one even as a view adapter (milestone V-a).
            if let Some((_, (at, what))) = j_why.iter().find(|(k, _)| *k == (o.span, o.param)) {
                d = d.note(Some(*at), format!("`{m}` can't hold one here: {what}"));
            }
            d = closure_helps(g, &o.arg, o.stmt_lo, &|decl: Span, after: u32| written_after(funcs, decl, after), d);
            // (In a method: what it needs from `self`, copied first;
            // §30.6.6's table.)
            if captures_self(g, &o.arg) {
                d = d.help("copy what the closure needs from `self` into a `let` first (`let k = self.k;`), so that it copies that instead");
            }
            d = d.help("`for_each`, `fold`, `any`, `all`, `find` and the other consumers only call their closure, and take one that holds views (the guide's chapter 12 has a table of rewrites)");
            diags.push(d);
            continue;
        }
        let mut d = Diag::error(o.span, format!("`{who}` keeps its `{pn}`, so the closure given for it can't hold a view"))
            .note(None, format!("the closure (`{shown}`) holds a view, so it can be given only to a function that only calls it"));
        if let Some((at, what)) = why {
            d = d.note(Some(at), format!("`{who}` keeps it: {what}"));
        }
        // Why it can't hold one through V-a either (milestone V-a), where
        // that is another reason.
        if let Some((_, (at, what))) = j_why.iter().find(|(k, _)| *k == (o.span, o.param))
            && !d.notes.iter().any(|(_, n)| n.ends_with(what.as_str()))
        {
            d = d.note(Some(*at), format!("`{who}` can't hold one here: {what}"));
        }
        d = closure_helps(g, &o.arg, o.stmt_lo, &|decl: Span, after: u32| written_after(funcs, decl, after), d);
        diags.push(d);
    }
}

/// Is the local declared at `decl` written (assigned, or lent writably:
/// `n += 1`, `&n`, `append(&n, ..)`) after position `after`, in the
/// function that declares it?
fn written_after(funcs: &[(usize, hir::Func)], decl: Span, after: u32) -> bool {
    fn root(e: &hir::Expr) -> Option<LocalId> {
        match &e.kind {
            H::Local(id) => Some(*id),
            H::Field(b, _) | H::Index(b, _) => root(b),
            _ => None,
        }
    }
    for (_, f) in funcs {
        let Some(id) = f.locals.iter().position(|l| l.span == decl) else { continue };
        let found = std::cell::Cell::new(false);
        crate::own::walk_block(
            &f.body,
            &mut |e| {
                // A writable `&` or a writable slice (`n[..]`, the second
                // verification's NIT 1) of the `var`.
                if e.span.lo > after
                    && let H::AddrOf(x) | H::Slice(x, ..) = &e.kind
                    && matches!(e.ty, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut))
                    && root(x) == Some(id)
                {
                    found.set(true);
                }
            },
            &mut |st| {
                if let hir::Stmt::Assign(p, _, _) | hir::Stmt::CompoundAssign(_, p, _) = st
                    && p.span.lo > after
                    && root(p) == Some(id)
                {
                    found.set(true);
                }
            },
        );
        if found.get() {
            return true;
        }
    }
    false
}

/// The helps for a view closure where a value closure is needed (plan
/// §30.5.5, JD31: `move` only when it writes no `var` it views).
/// Does the closure type `t` hold `self` (a view, in a method)?
fn captures_self(g: &Globals, t: &Type) -> bool {
    let defs = g.defs();
    let Type::Struct(id) = t else { return false };
    crate::types::closure_of(*id, &defs).is_some_and(|(c, _)| c.captures.iter().any(|x| x.name == "self"))
}

pub(crate) fn closure_helps(g: &Globals, t: &Type, stmt_lo: Option<u32>, written: &dyn Fn(Span, u32) -> bool, mut d: Diag) -> Diag {
    let defs = g.defs();
    let t = match t {
        Type::Ptr(x, _) => (**x).clone(),
        t => t.clone(),
    };
    let Type::Struct(id) = t else { return d };
    let Some((c, _)) = crate::types::closure_of(id, &defs) else { return d };
    let views: Vec<&crate::types::Capture> = c.captures.iter().filter(|x| matches!(x.mode, crate::types::CaptureMode::View(_))).collect();
    let writes = views.iter().any(|x| x.mode == crate::types::CaptureMode::View(View::Mut));
    for x in &c.captures {
        let note = match x.mode {
            crate::types::CaptureMode::View(View::Mut) => format!("the closure holds a writable view of `{}`: it changes `{}`", x.name, x.name),
            crate::types::CaptureMode::View(_) => format!("the closure holds a read-only view of `{}`: it reads `{}`", x.name, x.name),
            crate::types::CaptureMode::Copy => {
                let ft = defs.structs[id].fields.iter().find(|(n, _)| *n == x.name).map(|(_, t)| t.clone());
                if ft.is_some_and(|t| crate::types::view_like(&t, &defs)) {
                    format!("the closure holds a copy of `{}`, which is a view", x.name)
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        d = d.note(Some(x.used), note);
    }
    if writes {
        d = d
            .help("a function that only calls its closure may change what it views: `for_each`, `fold`, or a `for` loop")
            .note(None, "`move` would give the closure its own copy of what it changes, and the variable would stay as it is");
    } else if !views.is_empty() {
        // `move` (with its fix) where it leaves no view: every view the
        // closure holds is one of a variable (JD31: none written).
        let view_copies = c.captures.iter().any(|x| x.mode == crate::types::CaptureMode::Copy && defs.structs[id].fields.iter().any(|(n, t)| *n == x.name && crate::types::view_like(t, &defs)));
        let names: Vec<String> = views.iter().map(|x| format!("`{}`", x.name)).collect();
        if !c.move_ && !view_copies {
            d = d.help(format!("write `move` to copy (or move) {} into the closure", names.join(", "))).fix("write `move`", vec![(Span { lo: c.span.lo, hi: c.span.lo }, "move ".into())]);
        }
        // A `let` copy of each viewed `var` the closure would then copy (a
        // `Copy` one of at most 16 bytes, the capture rule's: the tools
        // review's MINOR 4), before the statement that makes the closure
        // (KF16: not the call's, which may be a later one).
        let stmt_lo = g.closure_stmts.borrow().get(&c.span.lo).copied().or(stmt_lo);
        let copies: Vec<&str> = views
            .iter()
            // (Not when the `var` is written after the closure: the `let`
            // would shadow it there, the verification's MINOR 2.)
            .filter(|x| x.of_var && !written(x.decl, c.span.lo) && defs.structs[id].fields.iter().any(|(n, t)| *n == x.name && matches!(t, Type::Ptr(inner, _) if crate::check::ops::copies(inner, &defs).is_ok() && !crate::types::has_param(inner, &defs) && crate::types::size_align(inner, &defs).0 <= 16)))
            .map(|x| x.name.as_str())
            .collect();
        if !copies.is_empty() {
            let text: String = copies.iter().map(|n| format!("let {n} = {n};")).collect::<Vec<_>>().join(" ");
            d = d.help(format!("or copy it into a `let` first: `{text}`"));
            if let Some(lo) = stmt_lo
                && let Some(ind) = g.line_indent_before(lo)
            {
                d = d.fix(format!("copy into a `let` first: `{text}`"), vec![(Span { lo, hi: lo }, format!("{text}\n{ind}"))]);
            }
        }
    } else {
        d = d.help("pass what the closure needs as a parameter, or use a function that only calls its closure (`for_each`, `fold`) or a `for` loop");
    }
    d
}
