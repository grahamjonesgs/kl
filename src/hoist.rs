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
    // The constructs on another's way to its value (handled with it), the
    // values a function gives back (a view of what the function makes is
    // D4's error whatever is done here), and the constructs whose value is
    // read in place (`print`, `==`, `clone`, ...: the core verification's
    // NB1).
    let mut inner: BTreeSet<usize> = BTreeSet::new();
    let mut skip: BTreeSet<usize> = BTreeSet::new();
    let mut reads: BTreeSet<usize> = BTreeSet::new();
    let mut let_values: BTreeSet<usize> = BTreeSet::new();
    if let Some(t) = &body.tail {
        skip.insert(&**t as *const Expr as usize);
    }
    crate::own::walk_block(body, &mut |e| {
        if is_construct(e) {
            tail_constructs(e, &mut inner);
        }
        let key = |x: &Expr| x as *const Expr as usize;
        match &e.kind {
            H::Return(Some(x), _) => {
                skip.insert(key(x));
            }
            H::Print(xs, _) => reads.extend(xs.iter().map(key)),
            H::Equal(_, a, b) | H::Order(_, a, b) | H::Cmp(_, a, b) => {
                reads.insert(key(a));
                reads.insert(key(b));
            }
            H::Panic(x) | H::Clone(x) => {
                reads.insert(key(x));
            }
            H::Append(p, xs) if matches!(&p.ty, Type::Ptr(t, _) if **t == Type::String) => reads.extend(xs.iter().map(key)),
            H::ForEach(_, seq, _) if matches!(seq.ty, Type::Array(..)) => {
                reads.insert(key(seq));
            }
            _ => {}
        }
    }, &mut |s| {
        if let Stmt::Let(_, x) = s {
            let_values.insert(x as *const Expr as usize);
        }
    });
    crate::mono::walk_block_mut(body, &mut |e| {
        let key = e as *const Expr as usize;
        if !is_construct(e) || inner.contains(&key) || skip.contains(&key) {
            return;
        }
        let mut found: Vec<&mut Expr> = Vec::new();
        if e_ty_view(&e.ty, d) {
            leaves(e, &mut Vec::new(), d, &mut found);
        } else if reads.contains(&key) && crate::types::owns(&e.ty, d) {
            let mut vals: Vec<(&mut Expr, Root)> = Vec::new();
            values(e, &mut Vec::new(), d, &mut vals);
            // Read in place when any value is a place's (`aliases` in
            // borrow.rs): then every value that isn't an outer place's is
            // kept in a hidden local, so that all live to the statement's
            // end (else a value made fresh would leak, the verification's
            // NM1, and one of a local or temporary dropped on the way would
            // be read after its drop, NB1).
            if vals.iter().any(|(_, r)| *r != Root::Fresh) {
                found = vals.into_iter().filter(|(_, r)| *r != Root::Outer).map(|(x, _)| x).collect();
            }
        }
        if found.is_empty() {
            return;
        }
        let mut lets = Vec::new();
        for leaf in found {
            let span = leaf.span;
            let (id, ty) = rewrite(leaf, locals, d, let_values.contains(&key));
            lets.push(Stmt::Let(id, empty(&ty, span)));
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
        H::Block(b) | H::Loop(b) | H::While(_, b) | H::ForRange(.., b) | H::ForEach(_, _, b) | H::ForEachRef(_, _, b, _) | H::If(_, b, _) => lets_of_block(b, locals),
        H::RegWait(w) => {
            if let Some((_, _, b)) = &mut w.within {
                lets_of_block(b, locals);
            }
        }
        _ => {}
    });
}

/// Where the value of a construct's branch comes from, by its root (the
/// value under its fields, elements and boxes).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Root {
    /// A place that outlives the construct: read in place.
    Outer,
    /// A local the construct declares (or a part of one), or a part of a
    /// temporary: dropped before the value is used.
    Dropped,
    /// A value made there, whole (a call's result, a literal).
    Fresh,
    /// A value that owns nothing, or never comes (`return`).
    Nothing,
}

/// The values on the way to the value of `e` (through block tails, `if`
/// branches and `match` arms), each with where it comes from.
fn values<'e>(e: &'e mut Expr, inner: &mut Vec<LocalId>, d: &Defs, out: &mut Vec<(&'e mut Expr, Root)>) {
    let n = inner.len();
    if !is_construct(e) {
        let r = root_kind(e, inner, d);
        if r != Root::Nothing {
            out.push((e, r));
        }
        return;
    }
    match &mut e.kind {
        H::Block(b) => {
            let Block { stmts, tail, .. } = b;
            inner.extend(stmts.iter().filter_map(|s| if let Stmt::Let(id, _) = s { Some(*id) } else { None }));
            if let Some(t) = tail {
                values(t, inner, d, out);
            }
        }
        H::If(_, then, els) => {
            let Block { stmts, tail, .. } = then;
            inner.extend(stmts.iter().filter_map(|s| if let Stmt::Let(id, _) = s { Some(*id) } else { None }));
            if let Some(t) = tail {
                values(t, inner, d, out);
            }
            inner.truncate(n);
            if let Some(x) = els {
                values(x, inner, d, out);
            }
        }
        H::Match(_, arms) => {
            for a in arms.iter_mut() {
                inner.extend(a.pats.iter().flat_map(|p| p.binds()));
                values(&mut a.body, inner, d, out);
                inner.truncate(n);
            }
        }
        _ => {}
    }
    inner.truncate(n);
}

/// The value under `x`'s fields, elements and boxes.
fn root(x: &Expr) -> &Expr {
    match &x.kind {
        H::Field(b, _) | H::Index(b, _) => root(b),
        H::Deref(b) if matches!(b.ty, Type::Ptr(_, crate::types::View::Own)) => root(b),
        _ => x,
    }
}

fn root_mut(x: &mut Expr) -> &mut Expr {
    let deeper = match &x.kind {
        H::Field(..) | H::Index(..) => true,
        H::Deref(b) => matches!(b.ty, Type::Ptr(_, crate::types::View::Own)),
        _ => false,
    };
    if !deeper {
        return x;
    }
    match &mut x.kind {
        H::Field(b, _) | H::Index(b, _) | H::Deref(b) => root_mut(b),
        _ => unreachable!(),
    }
}

/// Where the value `x` comes from (`Root`), on a way that declares the
/// locals `inner`.
fn root_kind(x: &Expr, inner: &[LocalId], d: &Defs) -> Root {
    if !crate::types::owns(&x.ty, d) || matches!(x.ty, Type::Never) {
        return Root::Nothing;
    }
    let r = root(x);
    if !crate::types::owner_value(&r.ty, d) {
        // Under a view or a raw pointer: what it points to outlives this.
        return if std::ptr::eq(r, x) { Root::Nothing } else { Root::Outer };
    }
    match &r.kind {
        H::Local(id) if inner.contains(id) => Root::Dropped,
        H::Local(_) | H::Global(_) | H::Index(..) | H::Deref(_) | H::Field(..) => Root::Outer,
        H::Null | H::EmptyGrowable => Root::Nothing,
        _ if std::ptr::eq(r, x) => Root::Fresh,
        _ => Root::Dropped,
    }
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
        // A trait object view of a lend (milestone Y, YD49): through it.
        H::Unsize(x) if e.ty.is_view() => leaves(x, inner, d, out),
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
/// would drop: made there, a local declared on the way, or a part of
/// either (the verification's M3-r: `mkw(1).s`)?
fn lent(view: bool, x: &Expr, inner: &[LocalId], d: &Defs) -> bool {
    view && x.ty.is_owner() && matches!(root_kind(x, inner, d), Root::Dropped | Root::Fresh)
}

/// The value `leaf` (a lend, `Retype(x)` or `Slice(x)`, or a value read
/// in place) is kept in a new hidden local: the root of its value (under
/// its fields, elements and boxes) is moved there first, `{ lent$ = r;
/// leaf }` with `r` replaced by `lent$` (and so is every use of `r` in
/// it, when `r` is a local). The local's id and type.
fn rewrite(leaf: &mut Expr, locals: &mut Vec<Local>, d: &Defs, extended: bool) -> (LocalId, Type) {
    let lspan = leaf.span;
    let lty = leaf.ty.clone();
    let x: &mut Expr = match &mut leaf.kind {
        H::Retype(x) | H::Slice(x, ..) if !matches!(lty, Type::Never) && leaf_is_lend(&lty, x) => x,
        _ => leaf,
    };
    // The value itself when it can move out of what holds it (Rust's
    // order: the rest of a temporary or local is dropped where it was);
    // else its root (through an element, or out of a type with a `Drop`,
    // it can't move: E0509). A `let`'s keeps a temporary root, as Rust's
    // extension keeps the whole temporary.
    let temp_root = !matches!(root(x).kind, H::Local(_));
    let r = if movable(x, d) && !(extended && temp_root) { x } else { root_mut(x) };
    let ty = r.ty.clone();
    let span = r.span;
    let id = locals.len();
    locals.push(Local { name: "lent$".to_string(), ty: ty.clone(), span, param: false });
    let local = Expr { kind: H::Local(id), ty: ty.clone(), span };
    let value = std::mem::replace(r, local.clone());
    if let H::Local(old) = value.kind {
        crate::mono::walk_expr_mut(leaf, &mut |e| {
            if let H::Local(l) = &mut e.kind
                && *l == old
            {
                *l = id;
            }
        });
    }
    let lend = std::mem::replace(leaf, Expr { kind: H::Null, ty: lty.clone(), span: lspan });
    let b = Block::new(vec![Stmt::Assign(local, value, Plan::None)], Some(Box::new(lend)), lty.clone());
    *leaf = Expr { kind: H::Block(b), ty: lty, span: lspan };
    (id, ty)
}

/// Can the value `x` move out of what holds it: through fields (and
/// boxes) of values without a `Drop`, not through an element?
fn movable(x: &Expr, d: &Defs) -> bool {
    match &x.kind {
        H::Field(b, _) => !crate::types::has_drop(&b.ty, d) && movable(b, d),
        H::Deref(b) if matches!(b.ty, Type::Ptr(_, crate::types::View::Own)) => movable(b, d),
        H::Index(..) => false,
        _ => true,
    }
}

/// Is a `Retype`/`Slice` of `x`, of type `t`, a lend (a view of an owner)?
fn leaf_is_lend(t: &Type, x: &Expr) -> bool {
    !t.is_raw() && x.ty.is_owner() && t.is_view()
}

/// The empty value of the owner type `t`: `[]` or `null` (for a type
/// parameter, an instance's zero: the lowering gives `H::Null` of a
/// scalar its zero, the verification's NG1).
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
