//! Owners lent out of an `if`, `match` or block (milestone A, the core
//! review's M3; plan §27.19).
//!
//! An `if`, `match` or block whose value is a view, and whose branches
//! make an owner and lend it (`show(if c { format(a) } else { "-" })`: the
//! check lends each branch's String where it is made), would drop that
//! owner at the end of its branch, before the view is used. In Rust the
//! construct's value is a temporary of the enclosing statement, and a
//! `let`'s extends through `if`/`else` branches, `match` arms and block
//! tails. So here each such owner is kept in a hidden local made empty
//! before the construct: `{ let lent$ = []; if c { lent$ = format(a);
//! lent$[..] } else { "-" } }`, the local a temporary of the enclosing
//! temporary scope (as a method's temporary receiver, `self$`), or, for a
//! `let`'s value, a local of the `let`'s block (`let$tmp`, AD6). A local
//! the branch declares that is lent as its value (`{ let s = ...; s }`,
//! an arm's binding) is moved into the hidden local the same way, as
//! Rust's block moves it out.
//!
//! It runs on the typed tree, before the borrow checker; the programs it
//! changes were refused before it (the owner was dropped under the view).

use std::collections::BTreeSet;

use crate::hir::{Block, Expr, ExprKind as H, Local, LocalId, Plan, Program, Stmt};
use crate::types::{Defs, Type};

pub fn hoist_lends(prog: &mut Program) {
    let mut funcs = std::mem::take(&mut prog.funcs);
    {
        let d = prog.defs();
        for f in funcs.iter_mut().filter(|f| !f.bodiless()) {
            hoist_func(&mut f.body, &mut f.locals, &d);
        }
    }
    prog.funcs = funcs;
}

fn hoist_func(body: &mut Block, locals: &mut Vec<Local>, d: &Defs) {
    // The constructs on another's way to its value (handled with it), and
    // the values a function gives back (a view of what the function makes
    // is D4's error whatever is done here).
    let mut inner: BTreeSet<usize> = BTreeSet::new();
    let mut skip: BTreeSet<usize> = BTreeSet::new();
    if let Some(t) = &body.tail {
        skip.insert(&**t as *const Expr as usize);
    }
    crate::own::walk_block(body, &mut |e| {
        if is_construct(e) {
            tail_constructs(e, &mut inner);
        }
        if let H::Return(Some(x), _) = &e.kind {
            skip.insert(&**x as *const Expr as usize);
        }
    }, &mut |_| {});
    crate::mono::walk_block_mut(body, &mut |e| {
        let key = e as *const Expr as usize;
        if !is_construct(e) || inner.contains(&key) || skip.contains(&key) {
            return;
        }
        let mut found: Vec<&mut Expr> = Vec::new();
        leaves(e, &mut Vec::new(), d, &mut found);
        if found.is_empty() {
            return;
        }
        let mut lets = Vec::new();
        for leaf in found {
            let (id, ty) = rewrite(leaf, locals);
            lets.push(Stmt::Let(id, empty(&ty, leaf_span(leaf))));
        }
        let ty = e.ty.clone();
        let span = e.span;
        let c = std::mem::replace(e, Expr { kind: H::Null, ty: ty.clone(), span });
        *e = Expr { kind: H::Block(Block::new(lets, Some(Box::new(c)), ty.clone())), ty, span };
    });
    // A `let`'s value: its hidden locals are the `let`'s block's (the
    // lifetime extension of AD6, through branches).
    lets_of_block(body, locals);
    crate::mono::walk_block_mut(body, &mut |e| match &mut e.kind {
        H::Block(b) | H::Loop(b) | H::While(_, b) | H::ForRange(.., b) | H::ForEach(_, _, b) | H::If(_, b, _) => lets_of_block(b, locals),
        H::RegWait(w) => {
            if let Some((_, _, b)) = &mut w.within {
                lets_of_block(b, locals);
            }
        }
        _ => {}
    });
}

fn is_construct(e: &Expr) -> bool {
    matches!(e.kind, H::If(..) | H::Match(..) | H::Block(_))
}

/// The constructs on the way to `e`'s value, other than `e` (by address).
fn tail_constructs(e: &Expr, out: &mut BTreeSet<usize>) {
    let each = |x: &Expr, out: &mut BTreeSet<usize>| {
        if is_construct(x) {
            out.insert(x as *const Expr as usize);
            tail_constructs(x, out);
        }
    };
    match &e.kind {
        H::Block(b) => {
            if let Some(t) = &b.tail {
                each(t, out);
            }
        }
        H::If(_, then, els) => {
            if let Some(t) = &then.tail {
                each(t, out);
            }
            if let Some(x) = els {
                each(x, out);
            }
        }
        H::Match(_, arms) => {
            for a in arms {
                each(&a.body, out);
            }
        }
        _ => {}
    }
}

/// The lends on the way to the value of `e` (through block tails, `if`
/// branches and `match` arms) whose owner would be dropped before the
/// value is used: an owner made there (not a place, not empty), or a
/// local declared on the way (`inner`), or a field of one.
fn leaves<'e>(e: &'e mut Expr, inner: &mut Vec<LocalId>, d: &Defs, out: &mut Vec<&'e mut Expr>) {
    let leaf = match &e.kind {
        H::Retype(x) | H::Slice(x, None, None, false) => lent(e_ty_view(&e.ty, d), x, inner, d),
        _ => false,
    };
    if leaf {
        out.push(e);
        return;
    }
    let n = inner.len();
    match &mut e.kind {
        H::Block(b) => {
            let Block { stmts, tail, .. } = b;
            inner.extend(stmts.iter().filter_map(|s| if let Stmt::Let(id, _) = s { Some(*id) } else { None }));
            if let Some(t) = tail {
                leaves(t, inner, d, out);
            }
        }
        H::If(_, then, els) => {
            let Block { stmts, tail, .. } = then;
            inner.extend(stmts.iter().filter_map(|s| if let Stmt::Let(id, _) = s { Some(*id) } else { None }));
            if let Some(t) = tail {
                leaves(t, inner, d, out);
            }
            inner.truncate(n);
            if let Some(x) = els {
                leaves(x, inner, d, out);
            }
        }
        H::Match(_, arms) => {
            for a in arms.iter_mut() {
                inner.extend(a.pats.iter().flat_map(|p| p.binds()));
                leaves(&mut a.body, inner, d, out);
                inner.truncate(n);
            }
        }
        _ => {}
    }
    inner.truncate(n);
}

fn e_ty_view(t: &Type, d: &Defs) -> bool {
    crate::types::view_like(t, d) && !t.is_raw()
}

/// Is `x` (lent as a view when `view`) an owner that the way to the value
/// would drop: made there, or a local declared on the way (or a field of
/// one)?
fn lent(view: bool, x: &Expr, inner: &[LocalId], d: &Defs) -> bool {
    if !view || !x.ty.is_owner() || !crate::types::owns(&x.ty, d) {
        return false;
    }
    let mut r = x;
    while let H::Field(b, _) = &r.kind {
        r = b;
    }
    match &r.kind {
        H::Local(id) => inner.contains(id),
        H::Null | H::EmptyGrowable => false,
        _ => !matches!(x.kind, H::Global(_) | H::Index(..) | H::Deref(_) | H::Field(..)),
    }
}

fn leaf_span(e: &Expr) -> crate::diag::Span {
    e.span
}

/// The lend `leaf` (`Retype(x)` or `Slice(x)`) becomes `{ lent$ = x;
/// Retype(lent$) }`, with a new hidden local: its id and type.
fn rewrite(leaf: &mut Expr, locals: &mut Vec<Local>) -> (LocalId, Type) {
    let (H::Retype(x) | H::Slice(x, ..)) = &mut leaf.kind else { unreachable!("a leaf is a lend") };
    let ty = x.ty.clone();
    let span = x.span;
    let id = locals.len();
    locals.push(Local { name: "lent$".to_string(), ty: ty.clone(), span, param: false });
    let local = Expr { kind: H::Local(id), ty: ty.clone(), span };
    let value = std::mem::replace(&mut **x, local.clone());
    let lty = leaf.ty.clone();
    let lspan = leaf.span;
    let lend = std::mem::replace(leaf, Expr { kind: H::Null, ty: lty.clone(), span: lspan });
    let b = Block::new(vec![Stmt::Assign(local, value, Plan::None)], Some(Box::new(lend)), lty.clone());
    *leaf = Expr { kind: H::Block(b), ty: lty, span: lspan };
    (id, ty)
}

/// The empty value of the owner type `t`: `[]` or `null`.
fn empty(t: &Type, span: crate::diag::Span) -> Expr {
    let kind = if t.is_growable() { H::EmptyGrowable } else { H::Null };
    Expr { kind, ty: t.clone(), span }
}

/// The hidden block `hoist_func` made around a `let`'s value: its
/// `lent$` locals become the block's (`let$tmp`), before the `let`.
fn lets_of_block(b: &mut Block, locals: &mut [Local]) {
    let mut i = 0;
    while i < b.stmts.len() {
        let Stmt::Let(_, x) = &mut b.stmts[i] else {
            i += 1;
            continue;
        };
        let H::Block(hb) = &mut x.kind else {
            i += 1;
            continue;
        };
        let ours = !hb.stmts.is_empty() && hb.stmts.iter().all(|s| matches!(s, Stmt::Let(id, _) if locals[*id].name == "lent$"));
        if !ours || hb.tail.is_none() {
            i += 1;
            continue;
        }
        let lets = std::mem::take(&mut hb.stmts);
        let c = *hb.tail.take().unwrap();
        *x = c;
        let k = lets.len();
        for s in &lets {
            if let Stmt::Let(id, _) = s {
                locals[*id].name = "let$tmp".to_string();
            }
        }
        b.stmts.splice(i..i, lets);
        i += k + 1;
    }
}
