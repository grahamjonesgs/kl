//! `for` loops of milestone Q: a pattern for the loop variable (`for (a, b)
//! in pairs`), and ranges with adapters, `(lo..hi).rev()`,
//! `(lo..=hi).step_by(k)` and any chain of them.
//!
//! A range with adapters becomes a `loop` over an arithmetic progression,
//! worked out once when the loop starts, in u64 (two's complement, so
//! signed ranges work too):
//!
//! ```text
//! let lo$ = lo; let hi$ = hi;             // in order, then each step:
//! let k$ = k; if k$ <= 0 { panic }        // step_by(0) panics
//! var cur$: u64 = lo$ as u64;             // the first value
//! var m$: u64 = hi$ - lo$ (- 1 for `..`); // how many values after it
//! var s$: u64 = 1;                        // the stride; `up` is static
//! step_by(k): m$ = m$ / k; s$ = s$ * k
//! rev():      cur$ = cur$ +/- m$ * s$; up = !up
//! if lo$ < hi$ (<= for `..=`) {
//!     var first$ = true;
//!     'label: loop {
//!         if first$ { first$ = false } else {
//!             if m$ == 0 { break }
//!             m$ = m$ - 1; cur$ = cur$ +/- s$;
//!         }
//!         let i = cur$ as T;
//!         body
//!     }
//! }
//! ```
//!
//! The next value is made only when there is one, so nothing passes the
//! range's ends: `(250..=255).step_by(2)` on a u8 stops after 254. `m$ *
//! s$` (in `rev`) is at most the range's width, and a stride that wraps
//! (several `step_by`s whose product passes 2^64) leaves `m$` at 0, so it
//! is never used. A `continue` goes to the loop's top, where the next
//! value is made.

use super::*;
use crate::ast::RangeOp;

const U64: Type = Type::Int(IntTy::U64);

fn ex(kind: H, ty: Type, span: Span) -> hir::Expr {
    hir::Expr { kind, ty, span }
}

impl FnChecker<'_> {
    /// `for PATTERN in ...` where the pattern isn't a name: the element in
    /// a hidden local, then `let PATTERN = element;` before the body. The
    /// pattern must match every element. Returns the element's local and
    /// the body.
    pub(super) fn for_pattern_body(&mut self, pat: &ast::Pattern, elem: Type, body: &ast::Block) -> (LocalId, hir::Block) {
        let id = self.declare_hidden("for$", elem, false, pat.span);
        self.local_info[id].kind = LocalKind::Loop;
        self.scopes.last_mut().unwrap().insert("for$".into(), id);
        let init = ast::Expr { kind: A::Name("for$".into()), span: pat.span };
        let saved = std::mem::take(&mut self.pending_stmts);
        let (first, _) = self.let_else(pat, false, None, &init, None, pat.span);
        let mut lets = vec![first];
        lets.append(&mut self.pending_stmts);
        self.pending_stmts = saved;
        let mut blk = self.unit_block(body);
        lets.append(&mut blk.stmts);
        blk.stmts = lets;
        (id, blk)
    }

    /// A range with adapters (`ops` not empty): `a` and `b` are its checked
    /// bounds (of type `ty`, an integer), and the loop variable `var`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn stepped_range(&mut self, label: &Option<ast::Ident>, var: &ast::Pattern, a: hir::Expr, b: hir::Expr, inclusive: bool, ops: &[RangeOp], ty: Type, body: &ast::Block, span: Span) -> hir::Expr {
        let unit = Type::Unit;
        let mut stmts: Vec<hir::Stmt> = Vec::new();
        let hidden = |c: &mut Self, n: &str, t: &Type| c.declare_hidden(n, t.clone(), true, span);
        let local = |id: LocalId, t: &Type| ex(H::Local(id), t.clone(), span);
        let int = |v: u64, t: &Type| ex(H::Int(v), t.clone(), span);
        let bin = |op: BinOp, x: hir::Expr, y: hir::Expr, t: &Type| ex(H::Binary(op, Box::new(x), Box::new(y)), t.clone(), span);
        let cast = |x: hir::Expr, t: &Type| if x.ty == *t { x } else { ex(H::Cast(Box::new(x)), t.clone(), span) };
        let blk = |stmts: Vec<hir::Stmt>, tail: Option<hir::Expr>, ty: Type| hir::Block { stmts, tail: tail.map(Box::new), ty, end: Default::default(), drops: Vec::new() };
        let lo = hidden(self, "lo$", &ty);
        let hi = hidden(self, "hi$", &ty);
        stmts.push(hir::Stmt::Let(lo, a));
        stmts.push(hir::Stmt::Let(hi, b));
        // The steps, in order, each checked when it is worked out.
        let mut steps: Vec<Option<(LocalId, Type)>> = Vec::new();
        for op in ops {
            match op {
                RangeOp::Rev(at) => {
                    crate::ide::use_(*at, crate::ide::Def::Builtin("rev"));
                    steps.push(None);
                }
                RangeOp::StepBy(k, at) => {
                    crate::ide::use_(Span { lo: at.lo, hi: at.lo + "step_by".len() as u32 }, crate::ide::Def::Builtin("step_by"));
                    let kv = self.expr(k, None);
                    self.require_int(&kv, k.span, "a step");
                    let kt = if kv.ty.is_int() { kv.ty.clone() } else { Type::Error };
                    if kt == Type::Error {
                        steps.push(None);
                        continue;
                    }
                    let kid = hidden(self, "step$", &kt);
                    stmts.push(hir::Stmt::Let(kid, kv));
                    let bad = bin(BinOp::Le, local(kid, &kt), int(0, &kt), &Type::Bool);
                    let msg = ex(H::Str(b"step_by needs a step above 0, not ".to_vec()), Type::Str, *at);
                    let panic = ex(H::Print(vec![msg, local(kid, &kt)], hir::PrintTo::Panic(0)), Type::Never, *at);
                    let then = blk(vec![hir::Stmt::Expr(panic)], None, Type::Never);
                    stmts.push(hir::Stmt::Expr(ex(H::If(Box::new(bad), then, None), unit.clone(), span)));
                    steps.push(Some((kid, kt)));
                }
            }
        }
        if ty.is_flexible() {
            return ex(H::Block(blk(stmts, None, unit.clone())), unit, span);
        }
        let cur = hidden(self, "cur$", &U64);
        let m = hidden(self, "m$", &U64);
        let s = hidden(self, "s$", &U64);
        stmts.push(hir::Stmt::Let(cur, cast(local(lo, &ty), &U64)));
        let width = bin(BinOp::Sub, cast(local(hi, &ty), &U64), cast(local(lo, &ty), &U64), &U64);
        let width = if inclusive { width } else { bin(BinOp::Sub, width, int(1, &U64), &U64) };
        stmts.push(hir::Stmt::Let(m, width));
        stmts.push(hir::Stmt::Let(s, int(1, &U64)));
        let assign = |id: LocalId, v: hir::Expr| hir::Stmt::Assign(local(id, &U64), v, hir::Plan::None);
        let mut up = true;
        for st in &steps {
            match st {
                Some((kid, kt)) => {
                    let k = cast(local(*kid, kt), &U64);
                    stmts.push(assign(m, bin(BinOp::Div, local(m, &U64), k.clone(), &U64)));
                    stmts.push(assign(s, bin(BinOp::Mul, local(s, &U64), k, &U64)));
                }
                None => {
                    let dist = bin(BinOp::Mul, local(m, &U64), local(s, &U64), &U64);
                    let op = if up { BinOp::Add } else { BinOp::Sub };
                    stmts.push(assign(cur, bin(op, local(cur, &U64), dist, &U64)));
                    up = !up;
                }
            }
        }
        // The loop.
        let first = hidden(self, "first$", &Type::Bool);
        self.scopes.push(HashMap::new());
        let mark = crate::ide::mark();
        self.push_loop(label, "for", None);
        let (vid, mut body_blk) = match &var.kind {
            ast::PatKind::Bind(_) | ast::PatKind::Wild => {
                let name = match &var.kind {
                    ast::PatKind::Bind(id) => id.clone(),
                    _ => ast::Ident { name: "_".into(), span: var.span },
                };
                let id = self.declare(&name.name, ty.clone(), false, name.span);
                self.local_info[id].kind = LocalKind::Loop;
                (id, self.unit_block(body))
            }
            _ => self.for_pattern_body(var, ty.clone(), body),
        };
        crate::ide::rescope(mark, var.span.to(body.span), "for");
        self.loops.pop();
        self.scopes.pop();
        let step = if up { BinOp::Add } else { BinOp::Sub };
        let brk = blk(vec![hir::Stmt::Expr(ex(H::Break(0, None, 0), Type::Never, span))], None, Type::Never);
        let done = bin(BinOp::Eq, local(m, &U64), int(0, &U64), &Type::Bool);
        let later = blk(
            vec![
                hir::Stmt::Expr(ex(H::If(Box::new(done), brk, None), unit.clone(), span)),
                assign(m, bin(BinOp::Sub, local(m, &U64), int(1, &U64), &U64)),
                assign(cur, bin(step, local(cur, &U64), local(s, &U64), &U64)),
            ],
            None,
            unit.clone(),
        );
        let now = blk(vec![hir::Stmt::Assign(local(first, &Type::Bool), ex(H::Bool(false), Type::Bool, span), hir::Plan::None)], None, unit.clone());
        let latch = ex(H::If(Box::new(local(first, &Type::Bool)), now, Some(Box::new(ex(H::Block(later), unit.clone(), span)))), unit.clone(), span);
        let mut loop_stmts = vec![hir::Stmt::Expr(latch), hir::Stmt::Let(vid, cast(local(cur, &U64), &ty))];
        loop_stmts.append(&mut body_blk.stmts);
        if let Some(t) = body_blk.tail.take() {
            loop_stmts.push(hir::Stmt::Expr(*t));
        }
        let lp = ex(H::Loop(blk(loop_stmts, None, unit.clone())), unit.clone(), span);
        let start = blk(vec![hir::Stmt::Let(first, ex(H::Bool(true), Type::Bool, span)), hir::Stmt::Expr(lp)], None, unit.clone());
        let some = bin(if inclusive { BinOp::Le } else { BinOp::Lt }, local(lo, &ty), local(hi, &ty), &Type::Bool);
        stmts.push(hir::Stmt::Expr(ex(H::If(Box::new(some), start, None), unit.clone(), span)));
        ex(H::Block(blk(stmts, None, unit.clone())), unit, span)
    }
}
