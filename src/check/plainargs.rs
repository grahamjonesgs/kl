//! Milestone LT2 (plan §38.29.12–§38.29.14): read-only plain views as type
//! arguments, admitted only into a fixed, audited set of klc's library
//! templates, each admission recorded.
//!
//! A *plain view argument* (a PVA, LD201) is a type argument that is
//! view-like (types.rs `view_like`) and not only closure-held (types.rs
//! `closure_held`): one U refuses ("`str` is a view, and a type parameter
//! stands for a type that can be stored"). LT2 admits one only
//!
//! - at a call of a template in `SET`, for a parameter the set lists for
//!   it, at `targs_ok`'s final fallthrough (after every exemption U already
//!   has, LD238), or at one of the built-in methods `iter()`, `iter_mut()`,
//!   `bytes()`, `copied()`, `cloned()` (LD223);
//! - when it holds no writable view (R1, `pva_writable`) and runs no drop
//!   code (R6, `drop_code`, a template's own parameters counting as none,
//!   LD247);
//!
//! and walks the admitted call's result (R3′, `hidden_owner`): no `[dyn]X`
//! it reaches may hold a view `X` that isn't LT-S's rule 1 element.
//!
//! Each admission is recorded by the call's id (`Program::admitted`,
//! LD221, LD249); every LT2 rule (R5's children in borrow.rs, R7's and R9's
//! readings in own.rs, R9's in-place walk, mono.rs's backstop) keys on the
//! record, never on a type's shape, so no program main (or LT1) compiles
//! is checked, routed or lowered differently (§38.29.12.6).

use super::*;

/// Whether admissions are made (LD217: LT2a's record and backstop are
/// built with it off; LT2b turns it on with the rules that need it).
pub(crate) const ENABLED: bool = true;

/// The audited set (plan §38.29.12.1, completed in §38.29.13.2, LD222,
/// LD245, LD400): each template by its identity (`identity`) and the type
/// parameters that may take a plain view. Adding one is a plan change with
/// its audit row. `check_audit` (a unit test) reads each one's body for
/// sinks.
pub(crate) const SET: &[(&str, &[&str])] = &[
    // Iterator's required method and its provided ones (lib/prelude.kl).
    ("$prelude.Iterator::next", &["Self"]),
    ("$prelude.Iterator::count", &["Self"]),
    ("$prelude.Iterator::last", &["Self"]),
    ("$prelude.Iterator::nth", &["Self"]),
    ("$prelude.Iterator::sum", &["Self"]),
    ("$prelude.Iterator::product", &["Self"]),
    ("$prelude.Iterator::max", &["Self"]),
    ("$prelude.Iterator::min", &["Self"]),
    ("$prelude.Iterator::enumerate", &["Self"]),
    ("$prelude.Iterator::zip", &["Self", "U"]),
    ("$prelude.Iterator::chain", &["Self", "U"]),
    ("$prelude.Iterator::take", &["Self"]),
    ("$prelude.Iterator::skip", &["Self"]),
    ("$prelude.Iterator::step_by", &["Self"]),
    ("$prelude.Iterator::peekable", &["Self"]),
    ("$prelude.Iterator::map", &["Self"]),
    ("$prelude.Iterator::filter", &["Self"]),
    ("$prelude.Iterator::filter_map", &["Self"]),
    ("$prelude.Iterator::take_while", &["Self"]),
    ("$prelude.Iterator::skip_while", &["Self"]),
    ("$prelude.Iterator::map_while", &["Self"]),
    ("$prelude.Iterator::inspect", &["Self"]),
    ("$prelude.Iterator::flat_map", &["Self"]),
    ("$prelude.Iterator::scan", &["Self"]),
    ("$prelude.Iterator::for_each", &["Self"]),
    ("$prelude.Iterator::fold", &["Self"]),
    ("$prelude.Iterator::reduce", &["Self"]),
    ("$prelude.Iterator::any", &["Self"]),
    ("$prelude.Iterator::all", &["Self"]),
    ("$prelude.Iterator::find", &["Self"]),
    ("$prelude.Iterator::find_map", &["Self"]),
    ("$prelude.Iterator::position", &["Self"]),
    ("$prelude.Iterator::max_by_key", &["Self"]),
    ("$prelude.Iterator::min_by_key", &["Self"]),
    ("$prelude.Iterator::max_by", &["Self"]),
    ("$prelude.Iterator::min_by", &["Self"]),
    ("$prelude.Iterator::collect", &["Self", "B"]),
    ("$prelude.Iterator::partition", &["Self"]),
    // DoubleEndedIterator's (E's region).
    ("$prelude.DoubleEndedIterator::next_back", &["Self"]),
    ("$prelude.DoubleEndedIterator::rev", &["Self"]),
    ("$prelude.DoubleEndedIterator::nth_back", &["Self"]),
    ("$prelude.DoubleEndedIterator::rfind", &["Self"]),
    ("$prelude.DoubleEndedIterator::rfold", &["Self"]),
    // `FromIterator` and klc's rules' functions (E's).
    ("$prelude.FromIterator::from_iter", &["Self", "A", "I"]),
    ("$prelude.FromIterator for [dyn]::from_iter", &["T", "I"]),
    ("$prelude.FromIterator for String::from_iter", &["I"]),
    ("$iter.collect_option", &["A", "V", "I"]),
    ("$iter.collect_result", &["A", "E", "V", "I"]),
    ("$iter.unzip_of", &["A", "B", "I"]),
    // `Sum`/`Product` and klc's number types' functions (LD233, LD215).
    ("$iter.Sum::sum", &["A", "I"]),
    ("$iter.Product::product", &["A", "I"]),
    ("$iter.sum_of", &["I"]),
    ("$iter.product_of", &["I"]),
    ("$iter.sum_ref_of", &["I"]),
    ("$iter.product_ref_of", &["I"]),
    // The comparisons' provided methods (LD245, LD400).
    ("$prelude.Ord::cmp", &["Self"]),
    ("$prelude.Ord::max", &["Self"]),
    ("$prelude.Ord::min", &["Self"]),
    ("$prelude.Ord::clamp", &["Self"]),
    ("$prelude.PartialOrd::partial_cmp", &["Self"]),
    ("$prelude.PartialOrd::lt", &["Self"]),
    ("$prelude.PartialOrd::le", &["Self"]),
    ("$prelude.PartialOrd::gt", &["Self"]),
    ("$prelude.PartialOrd::ge", &["Self"]),
    ("$prelude.PartialEq::eq", &["Self"]),
    ("$prelude.PartialEq::ne", &["Self"]),
    // The adapters' `impl`s (lib/iter.kl): `next`, and `next_back` where
    // E's region gives one.
    ("$prelude.Iterator for $iter.Enumerate::next", &["I"]),
    ("$prelude.Iterator for $iter.Zip::next", &["A", "B"]),
    ("$prelude.Iterator for $iter.Chain::next", &["A", "B"]),
    ("$prelude.DoubleEndedIterator for $iter.Chain::next_back", &["A", "B"]),
    ("$prelude.Iterator for $iter.Take::next", &["I"]),
    ("$prelude.Iterator for $iter.Skip::next", &["I"]),
    ("$prelude.Iterator for $iter.StepBy::next", &["I"]),
    ("$prelude.Iterator for $iter.Peekable::next", &["I", "T"]),
    ("$prelude.DoubleEndedIterator for $iter.Peekable::next_back", &["I", "T"]),
    ("$prelude.Iterator for $iter.Map::next", &["I"]),
    ("$prelude.DoubleEndedIterator for $iter.Map::next_back", &["I"]),
    ("$prelude.Iterator for $iter.Filter::next", &["I"]),
    ("$prelude.DoubleEndedIterator for $iter.Filter::next_back", &["I"]),
    ("$prelude.Iterator for $iter.FilterMap::next", &["I"]),
    ("$prelude.DoubleEndedIterator for $iter.FilterMap::next_back", &["I"]),
    ("$prelude.Iterator for $iter.TakeWhile::next", &["I"]),
    ("$prelude.Iterator for $iter.SkipWhile::next", &["I"]),
    ("$prelude.Iterator for $iter.MapWhile::next", &["I"]),
    ("$prelude.Iterator for $iter.Inspect::next", &["I"]),
    ("$prelude.DoubleEndedIterator for $iter.Inspect::next_back", &["I"]),
    ("$prelude.Iterator for $iter.FlatMap::next", &["I"]),
    ("$prelude.Iterator for $iter.Scan::next", &["I"]),
    ("$prelude.Iterator for $iter.Rev::next", &["I"]),
    ("$prelude.DoubleEndedIterator for $iter.Rev::next_back", &["I"]),
    // The borrowing iterators (LT2c's `//# views` region).
    ("$iter.iter_of", &["T"]),
    ("$iter.Bytes::of", &[]),
    ("$prelude.Iterator for $iter.Iter::next", &["T"]),
    ("$prelude.DoubleEndedIterator for $iter.Iter::next_back", &["T"]),
    ("$prelude.Iterator for $iter.Bytes::next", &[]),
    ("$prelude.DoubleEndedIterator for $iter.Bytes::next_back", &[]),
    ("$prelude.Iterator for $iter.Copied::next", &["I", "T"]),
    ("$prelude.DoubleEndedIterator for $iter.Copied::next_back", &["I", "T"]),
    ("$prelude.Iterator for $iter.Cloned::next", &["I", "T"]),
    ("$prelude.DoubleEndedIterator for $iter.Cloned::next_back", &["I", "T"]),
];

/// The set's positions that hand concrete code a view of an item (plan
/// §38.29.13.1, LD239): each method and the index of its `Fn` argument
/// (after the receiver), which must be a closure literal at the admitted
/// call when its parameter is a view of a plain view.
pub(crate) const R9_POSITIONS: &[(&str, usize)] = &[
    ("$prelude.Iterator::filter", 0),
    ("$prelude.Iterator::take_while", 0),
    ("$prelude.Iterator::skip_while", 0),
    ("$prelude.Iterator::inspect", 0),
    ("$prelude.Iterator::find", 0),
    ("$prelude.Iterator::partition", 0),
    ("$prelude.Iterator::max_by_key", 0),
    ("$prelude.Iterator::min_by_key", 0),
    ("$prelude.Iterator::max_by", 0),
    ("$prelude.Iterator::min_by", 0),
    ("$prelude.DoubleEndedIterator::rfind", 0),
];

/// A function's identity for the set: its key (`$prelude.Iterator::map`,
/// `$iter.sum_of`), or for a function of one of klc's libraries' trait
/// `impl`s, the trait, the type's head and the method (`$prelude.Iterator
/// for $iter.Map::next`); a closure's body is its enclosing function's.
/// None for a function of a program's `impl`.
pub(crate) fn identity(key: &str, d: &crate::types::Defs) -> Option<String> {
    use crate::types::Head;
    let key = match key.find(".{closure#") {
        Some(i) => &key[..i],
        None => key,
    };
    let Some(rest) = key.strip_prefix("impl#") else { return Some(key.to_string()) };
    let (n, m) = rest.split_once("::")?;
    let n: u32 = n.parse().ok()?;
    let im = d.traits.impls.iter().find(|im| im.key == n && !im.derived)?;
    if !im.library {
        return None;
    }
    let head = match &im.head {
        Head::Struct(id) => d.structs[*id].name.clone(),
        Head::Enum(id) => d.enums[*id].name.clone(),
        Head::Dyn => "[dyn]".to_string(),
        Head::String => "String".to_string(),
        _ => return None,
    };
    Some(format!("{} for {head}::{m}", d.traits.defs.get(im.trait_.0)?.name))
}

/// The parameters of the set's template `id` (an identity) that admit a
/// plain view; None for a template not in the set.
pub(crate) fn admits(id: &str) -> Option<&'static [&'static str]> {
    SET.iter().find(|(k, _)| *k == id).map(|(_, ps)| *ps)
}

/// Is `t` a plain view argument (LD201): view-like, not only closure-held?
pub(crate) fn is_pva(t: &Type, d: &crate::types::Defs) -> bool {
    crate::types::view_like(t, d) && !crate::types::closure_held(t, d)
}

/// R1 (LD202): does a plain view argument hold a writable view at any
/// depth: `holds_writable`'s (owners' elements, view structs' fields,
/// tuples, `Option`s, `Result`s, a type parameter), and a view instance's
/// fields, a program's generic enum instance's payloads, and any trait
/// object view (`*const dyn` too: its content can't be judged from its
/// type, LD37). A closure is V-a's: its captures are judged by V-a's
/// verdict (LD27), not here. `holds_writable` itself is unchanged for its
/// callers.
pub(crate) fn pva_writable(t: &Type, d: &crate::types::Defs) -> bool {
    fn go(t: &Type, d: &crate::types::Defs, depth: usize, path: &mut Vec<Type>) -> bool {
        // (A struct or enum met again on its own path adds nothing the outer
        // walk doesn't see: an exact cut, BLOCKER 3 of LT2u's fix round 2
        // check, in place of the old depth 16. Past the cap: `true`, the
        // safe answer, refuse; and the program is refused.)
        if depth > crate::types::TYPE_DEPTH_CAP {
            crate::types::too_deep(t, d);
            return true;
        }
        if path.contains(t) {
            return false;
        }
        path.push(t.clone());
        let r = go_one(t, d, depth, path);
        path.pop();
        r
    }
    fn go_one(t: &Type, d: &crate::types::Defs, depth: usize, path: &mut Vec<Type>) -> bool {
        use crate::types::View;
        let mut go = |t: &Type, d: &crate::types::Defs, depth: usize| go(t, d, depth, path);
        match t {
            Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut) => true,
            Type::DynPtr(_, View::Mut | View::Const) => true,
            Type::Param(_) => true,
            _ if crate::types::lts_owner(t, d) => go(crate::types::owner_elem(t).unwrap(), d, depth + 1),
            Type::Ptr(e, View::Const) | Type::Slice(e, View::Const) => {
                // What a read-only view views is read only through it; a
                // view of a value holding a writable view could write
                // through that one (a read of the `*T` it holds).
                crate::types::view_like(e, d) && go(e, d, depth + 1)
            }
            Type::Struct(_) if crate::types::is_closure(t, d) => false,
            Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| go(f, d, depth + 1)),
            Type::Tagged(id) => match &d.enums[*id].generic {
                Some((_, args)) => args.iter().any(|a| go(a, d, depth + 1)),
                None => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, depth + 1))),
            },
            _ => false,
        }
    }
    crate::types::holds_writable(t, d) || go(t, d, 0, &mut Vec::new())
}

/// R6 (LD230, LD247): does a plain view argument's drop glue run code?
/// `drop_runs_code`, but a type parameter (of the template the admission
/// is in) counts as none: it can never stand for a plain view (LD220).
pub(crate) fn drop_code(t: &Type, d: &crate::types::Defs) -> bool {
    fn go(t: &Type, d: &crate::types::Defs, seen: &mut Vec<Type>) -> bool {
        use crate::types::View;
        // (A type already walked adds nothing: an exact cut, and it ends the
        // walk, so no size limit is needed; BLOCKER 3 of LT2u's fix round 2
        // check took out the old one, 64 types, past which it said no.)
        if seen.contains(t) {
            return false;
        }
        match t {
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if crate::types::has_drop(t, d) => true,
            Type::DynPtr(_, View::Own) => true,
            Type::Param(_) => false,
            Type::Array(e, _) | Type::Dyn(e) | Type::Ptr(e, View::Own) | Type::Slice(e, View::Own) => {
                seen.push(t.clone());
                go(e, d, seen)
            }
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen)))
            }
            _ => false,
        }
    }
    if d.traits.impls.is_empty() {
        return false;
    }
    go(t, d, &mut Vec::new())
}

/// R3′ (LD240, LD401): the first owner in an admitted call's result type
/// (through `Option`s, `Result`s, tuples and the library's instances, not
/// into a closure's captures) whose element holds a view that isn't LT-S's
/// rule 1 element: a `[dyn]str` (static storage to the caller's own.rs),
/// a `[dyn]` of a library view instance. None when there is none.
pub(crate) fn hidden_owner(t: &Type, d: &crate::types::Defs) -> Option<Type> {
    fn go(t: &Type, d: &crate::types::Defs, depth: usize) -> Option<Type> {
        // (Through `Option`s', `Result`s' and tuples' elements and the
        // library's instances: no cycle, so exact. Past the cap: `t`, the
        // safe answer, refuse; and the program is refused, BLOCKER 3.)
        if depth > crate::types::TYPE_DEPTH_CAP {
            crate::types::too_deep(t, d);
            return Some(t.clone());
        }
        if let Some(e) = crate::types::owner_elem(t) {
            if crate::types::view_like(e, d) && !crate::types::lts_elem(e, d) {
                return Some(t.clone());
            }
            return None;
        }
        match t {
            Type::Tagged(id) => match &d.enums[*id].generic {
                Some((_, args)) => args.iter().find_map(|a| go(a, d, depth + 1)),
                // A library enum instance's payloads (none has one today).
                None if d.enums[*id].inst.is_some() => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter()).find_map(|f| go(f, d, depth + 1)),
                None => None,
            },
            // (A closure's captures: LD401.)
            Type::Struct(_) if crate::types::is_closure(t, d) => None,
            Type::Struct(id) if d.structs[*id].tuple || d.structs[*id].inst.is_some() => d.structs[*id].fields.iter().find_map(|(_, f)| go(f, d, depth + 1)),
            _ => None,
        }
    }
    go(t, d, 0)
}

/// Why a plain view argument can't be admitted where it would be (R1, R6),
/// or None.
pub(crate) fn refusal(t: &Type, d: &crate::types::Defs) -> Option<&'static str> {
    if pva_writable(t, d) {
        return Some("writable");
    }
    if drop_code(t, d) {
        return Some("drop");
    }
    None
}

/// Is `t` an R9 parameter's type (LD212, LD232): `*const X` with `X`
/// holding a plain view, and `X` not a target V-b1's and LT-S's held
/// machinery already follows (a view struct or a rule 1 owner, whose
/// `*const X` is a held view in concrete code: LD402)?
pub(crate) fn r9_type(t: &Type, d: &crate::types::Defs) -> bool {
    use crate::types::View;
    matches!(t, Type::Ptr(x, View::Const) if crate::types::view_like(x, d) && !crate::types::held_target(x, d))
}

/// The R9 parameter a place expression reads through (`*x`, `**x`,
/// `(*x).0`, `x[i]` of a `*const str`): the local of `params` at its root.
pub(crate) fn r9_root(e: &hir::Expr, params: &[hir::LocalId]) -> Option<hir::LocalId> {
    match &e.kind {
        H::Deref(x) => match &x.kind {
            H::Local(id) if params.contains(id) => Some(*id),
            _ => r9_root(x, params),
        },
        H::Field(b, _) | H::Index(b, _) => r9_root(b, params),
        H::Temp(x, _) | H::MoveOut(x) => r9_root(x, params),
        _ => None,
    }
}

/// R9's in-place walk (plan §38.29.12.3, LD232, LD243): in an admitted
/// closure's body, each R9 parameter is only read in place: `*x`, `**x`,
/// a field or an element through it, and what those give. Any other use
/// (the parameter as a value, an address of anything reached through it,
/// a binding by address from it) is refused: a use the walk doesn't
/// classify is refused, never read.
pub(crate) fn r9_walk(prog: &hir::Program, diags: &mut Diags) {
    let mut ids: Vec<(&usize, &Vec<hir::LocalId>)> = prog.admitted.closures.iter().collect();
    ids.sort();
    for (&fid, ps) in ids {
        let f = &prog.funcs[fid];
        let mut bad: Vec<(Span, String)> = Vec::new();
        walk_r9(&f.body, ps, f, &mut bad);
        bad.sort_by_key(|(s, _)| s.lo);
        if let Some((span, name)) = bad.into_iter().next() {
            diags.push(
                Diag::error(span, format!("a view of a view can only be read here: write `*{name}`"))
                    .note(None, format!("`{name}` views an item of klc's iterator that is itself a view (plan §38.29, R9): it may be read in place (`*{name}`, a field, an element), not passed on, kept, or borrowed from"))
                    .help(format!("read what you need from `*{name}` here (`let v = *{name};`), or `.copied()` the items first")),
            );
        }
    }
}

fn walk_r9(b: &hir::Block, ps: &[hir::LocalId], f: &hir::Func, bad: &mut Vec<(Span, String)>) {
    for s in &b.stmts {
        r9_stmt(s, ps, f, bad);
    }
    if let Some(t) = &b.tail {
        r9_expr(t, ps, f, bad);
    }
}

fn r9_stmt(s: &hir::Stmt, ps: &[hir::LocalId], f: &hir::Func, bad: &mut Vec<(Span, String)>) {
    match s {
        hir::Stmt::Let(_, x) | hir::Stmt::Expr(x) => r9_expr(x, ps, f, bad),
        hir::Stmt::Assign(p, x, _) | hir::Stmt::CompoundAssign(_, p, x) => {
            r9_expr(p, ps, f, bad);
            r9_expr(x, ps, f, bad);
        }
        hir::Stmt::Defer(inner) => r9_stmt(inner, ps, f, bad),
    }
}

/// A binding by address (or view) from a place through an R9 parameter.
fn r9_pat_through(p: &hir::Pat, s: &hir::Expr, ps: &[hir::LocalId], f: &hir::Func, bad: &mut Vec<(Span, String)>) {
    let Some(x) = r9_root(s, ps) else { return };
    let mut addr = false;
    pat_modes(p, &mut |m| addr |= !matches!(m, hir::BindMode::Value | hir::BindMode::Take));
    if addr {
        bad.push((s.span, f.locals[x].name.clone()));
    }
}

fn pat_modes(p: &hir::Pat, out: &mut dyn FnMut(hir::BindMode)) {
    use hir::Pat;
    match p {
        Pat::Bind(_, m) => out(*m),
        Pat::At(_, m, q) => {
            out(*m);
            pat_modes(q, out);
        }
        Pat::Variant(_, qs) | Pat::Struct(qs) | Pat::Or(qs) => qs.iter().for_each(|q| pat_modes(q, out)),
        _ => {}
    }
}

fn r9_expr(e: &hir::Expr, ps: &[hir::LocalId], f: &hir::Func, bad: &mut Vec<(Span, String)>) {
    // A read in place: what it gives is a value (a copy; a move of a
    // value that moves is borrow.rs's refusal, R9H, LD740); its index
    // expressions are walked.
    if r9_root(e, ps).is_some() {
        let mut x = e;
        loop {
            match &x.kind {
                H::Index(b, i) => {
                    r9_expr(i, ps, f, bad);
                    x = b;
                }
                H::Field(b, _) | H::Deref(b) | H::Temp(b, _) | H::MoveOut(b) => x = b,
                _ => return,
            }
        }
    }
    match &e.kind {
        H::Local(id) if ps.contains(id) => bad.push((e.span, f.locals[*id].name.clone())),
        // An address of a place reached through one (`&*x`, `&**x`,
        // `&(*x).0`), or its elements bound by address in a `for`.
        H::AddrOf(p) | H::ForEachRef(_, p, _, _) if r9_root(p, ps).is_some() => bad.push((e.span, f.locals[r9_root(p, ps).unwrap()].name.clone())),
        H::Match(s, arms) => {
            r9_expr(s, ps, f, bad);
            for a in arms {
                for p in &a.pats {
                    r9_pat_through(p, s, ps, f, bad);
                }
                if let Some(g) = &a.guard {
                    r9_expr(g, ps, f, bad);
                }
                r9_expr(&a.body, ps, f, bad);
            }
        }
        _ => {
            for k in crate::own::children(e) {
                match k {
                    crate::own::Child::E(x) => r9_expr(x, ps, f, bad),
                    crate::own::Child::B(b) => walk_r9(b, ps, f, bad),
                }
            }
        }
    }
}

/// Where a call would admit a plain view (the checker sets it for the call
/// whose type arguments `targs_ok` judges next): the identities admitting
/// there (the declaration's, and the function `Self`'s `impl` gives when it
/// is a library one of the set; none for a program's override, LD414), the
/// call's id, and the `impl`'s parameters as `Self`'s type binds them.
#[derive(Clone, Debug)]
pub(crate) struct AdmitAt {
    pub ids: Vec<String>,
    pub call: hir::CallId,
    /// The callee (milestone LT2u: a program's template admits through
    /// `admit_own`).
    pub fid: usize,
    /// The function `Self`'s `impl` gives, when it isn't the declaration.
    pub resolved: Option<usize>,
    /// The resolved `impl` function's own parameters, as `Self`'s type
    /// binds them (LD225): (its identity, name, type argument).
    pub impl_args: Vec<(Option<String>, String, Type)>,
}

impl FnChecker<'_> {
    /// The admission context of a call of function `fid` (a declaration or
    /// a function) whose `Self`, if a trait method, is `st`: set before
    /// the call's arguments are inferred, taken by `infer` and given back
    /// to `settle` (so no call nested in the arguments sees it).
    pub(super) fn admit_ctx(&self, fid: usize, st: Option<&Type>, resolved: Option<usize>) -> AdmitAt {
        let d = self.g.defs();
        // The identity admitting: the function that runs, when `Self`'s
        // `impl` gives one other than the declaration (an override of a
        // provided method is judged as itself: a program's is no admission,
        // LD414); else the declaration's.
        let over = resolved.filter(|r| *r != fid);
        let ids: Vec<String> = match over {
            Some(r) => identity(&self.g.funcs[r].key, &d).filter(|id| admits(id).is_some()).into_iter().flat_map(|rid| identity(&self.g.funcs[fid].key, &d).into_iter().chain([rid])).collect(),
            None => identity(&self.g.funcs[fid].key, &d).into_iter().collect(),
        };
        // The resolved `impl` function's parameters as `Self` binds them:
        // `impl<T> Iterator for Iter<T>` at `Iter<str>` gives `T = str`;
        // a program's `impl`'s too, with no identity (LD413: each plain
        // view among them meets U's refusal).
        let mut impl_args = Vec::new();
        if let (Some(st), Some(r)) = (st, over)
            && let Some((_, _, args)) = crate::types::generic_parts(st, &d)
        {
            let rid = identity(&self.g.funcs[r].key, &d);
            let k = self.g.funcs[r].impl_generics;
            let ps = &self.g.funcs[r].generics[..k];
            // Bound by name only where the `impl`'s type is its head over
            // its parameters in order (`Iter<T>`, `Copied<I, T>`); else each
            // argument with no name, which no identity admits.
            let named = ps.len() == args.len() && self.impl_over_params(r, ps);
            for (i, a) in args.into_iter().enumerate() {
                let name = if named { self.g.params[ps[i]].name.clone() } else { String::new() };
                impl_args.push((rid.clone(), name, a));
            }
        }
        AdmitAt { ids, call: hir::CallId::NONE, fid, resolved: over, impl_args }
    }

    /// Is function `r`'s `impl` for its head over exactly the parameters
    /// `ps`, in order?
    fn impl_over_params(&self, r: usize, ps: &[crate::types::ParamId]) -> bool {
        let Some(crate::names::TraitFn::Impl(i, _)) = self.g.funcs[r].trait_fn else { return false };
        let Some(im) = self.g.traits.impls.get(i) else { return false };
        let d = self.g.defs();
        match crate::types::generic_parts(&im.ty, &d) {
            Some((_, _, args)) => args.len() == ps.len() && args.iter().zip(ps).all(|(a, p)| *a == Type::Param(*p)),
            None => false,
        }
    }

    /// May the plain view argument `t` for the callee's parameter `p` be
    /// admitted at the call `targs_ok` is judging (its context `at`)? None
    /// when the call can't admit it (U's refusal follows); Some(Ok) when it
    /// is admitted (recorded); Some(Err) when R1 or R6 refuses it (reported
    /// here).
    pub(super) fn admit_param(&mut self, at: &AdmitAt, p: crate::types::ParamId, t: &Type, span: Span) -> Option<bool> {
        let d = self.g.defs();
        if !ENABLED || !at.call.is_some() || !is_pva(t, &d) {
            return None;
        }
        let name = &self.g.params[p].name;
        let listed = at.ids.iter().any(|id| admits(id).is_some_and(|ps| ps.contains(&name.as_str())));
        if !listed {
            return None;
        }
        Some(self.admit_checked(at, t, span))
    }

    /// The `impl` parameters `Self`'s type binds at a call `vs_self`
    /// exempts (LD225): each plain view among them must be admitted into
    /// the set as the resolved function's parameter; reported if not.
    pub(super) fn admit_impl_args(&mut self, at: &AdmitAt, span: Span) -> bool {
        let d = self.g.defs();
        let mut ok = true;
        for (rid, name, a) in at.impl_args.clone() {
            if !is_pva(&a, &d) {
                continue;
            }
            let listed = ENABLED && at.call.is_some() && rid.as_deref().and_then(admits).is_some_and(|ps| ps.contains(&name.as_str()));
            if !listed {
                // (A program's generic `impl`, milestone LT2u G1: its
                // function, admitted as a program's template.)
                if rid.is_none()
                    && let Some(r) = at.resolved
                {
                    let mut at2 = at.clone();
                    at2.fid = r;
                    let g = self.g.funcs[r].generics.clone();
                    let k = self.g.funcs[r].impl_generics.min(g.len());
                    let ts: Vec<Type> = at.impl_args.iter().map(|x| x.2.clone()).collect();
                    if ts.len() == k
                        && let Some(x) = self.admit_own(&at2, &a, &g[..k], &ts, span)
                    {
                        ok &= x;
                        continue;
                    }
                }
                ok &= self.g.type_arg_ok(&a, span, self.diags);
                continue;
            }
            ok &= self.admit_checked(at, &a, span);
        }
        ok
    }

    /// Milestone LT2u (plan §38.37.2 G1, LT2u-a's sites): a plain view
    /// argument `t` for parameter `p` of a call of a program's generic
    /// function, where U would refuse it. None: not such a call (U's
    /// refusal follows). Some(true): admitted, an `Own` record (once per
    /// call). Some(false): refused here, with the step that lifts it.
    pub(super) fn admit_own(&mut self, at: &AdmitAt, t: &Type, gens: &[crate::types::ParamId], targs: &[Type], span: Span) -> Option<bool> {
        let d = self.g.defs();
        if !ENABLED || !at.call.is_some() || !is_pva(t, &d) {
            return None;
        }
        let fd = &self.g.funcs[at.fid];
        // A program's function only (klc's templates outside LT2's set keep
        // U's refusal, LD617 as built), with type parameters of its own (a
        // generic `impl`'s methods and trait methods come here too, by
        // `admit_impl_args` and the call's own parameters).
        let lib = self.g.mods.list.get(self.g.mods.at(fd.span.lo)).is_some_and(|m| m.builtin);
        if lib || fd.generics.is_empty() {
            return None;
        }
        // (A writable view: R1's text, LT2w's step, MINOR 7 of the built
        // review; a pointer to a closure or a trait object keeps J's and
        // U's.)
        if pva_writable(t, &d) {
            let closureish = match t {
                Type::Ptr(e, _) => crate::types::is_closure(e, &d) || crate::types::closure_held(e, &d),
                Type::DynPtr(..) => true,
                _ => crate::types::closure_held(t, &d),
            };
            // (Only where U refuses it too: the text changes, not the
            // verdict. U's notes and helps past its first note, LT3b's
            // for an adapter, are kept.)
            let mut u = Diags::default();
            if closureish || self.g.type_arg_ok(t, span, &mut u) {
                return None;
            }
            let shown = self.show(t).to_string();
            let mut e = Diag::error(span, format!("`{shown}` holds a writable view: it can't be a type argument yet")).note(None, "a program's templates take read-only plain views (plan §38.37); a writable one through generic code is a later step (LT2w, LT2u-e)");
            let kept = u.list.into_iter().find(|x| !x.warning);
            match kept {
                Some(x) if !x.helps.is_empty() => {
                    e.notes.extend(x.notes.into_iter().skip(1));
                    e.helps = x.helps;
                }
                _ => e = e.help("give it a read-only view (`*const`, `[]const`), or write the function for the concrete type"),
            }
            self.diags.push(e);
            return Some(false);
        }
        if self.g.admitted.borrow().own.contains(&at.call) {
            return Some(true);
        }
        let name = crate::names::shown(&fd.key).rsplit(['.', ':']).next().unwrap_or("").to_string();
        let shown = self.show(t).to_string();
        // (LD619: a plain view beside a closure that holds views, which
        // V-a's verdicts judge with `T` opaque.)
        if let Some(c) = targs.iter().find(|a| crate::types::closure_held(a, &d)) {
            let cs = self.show(c).to_string();
            self.diags.push(
                Diag::error(span, format!("not yet: `{name}` given a plain view (`{shown}`) beside a closure that holds views (`{cs}`)"))
                    .note(None, "a program's template takes a plain view, or a closure holding views, but not both in one call yet (plan §38.37, LD619)")
                    .help("give the closure owned values, or write the function for the concrete type"),
            );
            return Some(false);
        }
        // (A writable view parameter is an F4 destination its callers route
        // by signature: G5, LD613.)
        let params = fd.params.clone();
        let ret = fd.ret.clone();
        // (G4: a generic type of the program it takes or gives, marked.)
        for pt in params.iter().chain(std::iter::once(&ret)) {
            let st = self.subst_all(pt, gens, targs);
            crate::lt2u::mark(&st, &d, 0);
        }
        self.g.admitted.borrow_mut().own.insert(at.call);
        // (Its hover line, milestone LT2u T1: the instance, and which
        // parameters its result views; at the callee's name, a method
        // call's included, NIT 1 of the built review.)
        if crate::ide::recording() {
            let ts = targs.iter().map(|a| self.show(a).to_string()).collect::<Vec<_>>().join(", ");
            // (A type mentions a parameter given a plain view when putting
            // `()` there instead changes it.)
            let alt: Vec<Type> = targs.iter().map(|a| if is_pva(a, &d) { Type::Unit } else { a.clone() }).collect();
            let pnames = self.g.funcs[at.fid].param_names.clone();
            let mut views = Vec::new();
            for (k, pt) in params.iter().enumerate() {
                if self.subst_all(pt, gens, targs) != self.subst_all(pt, gens, &alt) {
                    views.push(format!("`{}`", pnames.get(k).cloned().unwrap_or_default()));
                }
            }
            let res = if self.subst_all(&ret, gens, targs) == self.subst_all(&ret, gens, &alt) {
                "its result holds none of them".to_string()
            } else if views.is_empty() {
                "its result's views are static".to_string()
            } else {
                format!("its result views what {} view", views.join(" and "))
            };
            // (At the callee's name, where the hover is.)
            let at_name = crate::ide::func_use_in(span, at.fid).unwrap_or(Span { lo: span.lo, hi: span.lo + name.len() as u32 });
            crate::ide::note(at_name, format!("`{name}<{ts}>` is given a plain view (`{shown}`) and checked as if written for it; {res} (plan §38.37, T1)"));
        }
        Some(true)
    }

    /// Milestone LT2u (G6, LD611, LD613): a function value of a program's
    /// template given a read-only plain view. Recorded (`own_values`), its
    /// instance checked (G2); refused when the template has a writable
    /// destination (F6's rule, by signature: u_c08).
    pub(super) fn admit_value(&mut self, fid: usize, t: &Type, gens: &[crate::types::ParamId], targs: &[Type], span: Span) -> Option<bool> {
        let d = self.g.defs();
        if !ENABLED || !is_pva(t, &d) || pva_writable(t, &d) || crate::types::closure_held(t, &d) {
            return None;
        }
        let fd = &self.g.funcs[fid];
        let lib = self.g.mods.list.get(self.g.mods.at(fd.span.lo)).is_some_and(|m| m.builtin);
        if lib || fd.generics.is_empty() || targs.len() != gens.len() {
            return None;
        }
        let name = crate::names::shown(&fd.key).rsplit(['.', ':']).next().unwrap_or("").to_string();
        if let Some(k) = fd.params.iter().position(|pt| crate::lt2u::writable_dest(pt, &d, 0)) {
            let pn = fd.param_names.get(k).cloned().unwrap_or_default();
            self.diags.push(
                Diag::error(span, format!("`{name}` can't be a function value given a plain view: it may store through `{pn}`, which a function type can't say; call it directly"))
                    .note(None, "a call of a template given a plain view stores by its signature (plan §38.37, G5); an indirect call routes no store (F6)"),
            );
            return Some(false);
        }
        let (params, ret) = (fd.params.clone(), fd.ret.clone());
        for pt in params.iter().chain(std::iter::once(&ret)) {
            let st = self.subst_all(pt, gens, targs);
            crate::lt2u::mark(&st, &d, 0);
        }
        self.g.admitted.borrow_mut().own_values.insert((fid, targs.to_vec()));
        Some(true)
    }

    /// R1 and R6 on an admissible plain view; recorded when they pass.
    fn admit_checked(&mut self, at: &AdmitAt, t: &Type, span: Span) -> bool {
        let d = self.g.defs();
        let shown = self.show(t).to_string();
        match refusal(t, &d) {
            Some("writable") => {
                self.diags.push(
                    Diag::error(span, format!("`{shown}` holds a writable view: it can't be a type argument yet"))
                        .note(None, "klc's iterators and adapters take read-only views only (plan §38.29, R1): a writable view through generic code is a later step (LT2w)")
                        .help("use the view in concrete code here (`for x in v.iter_mut()`), or copy the values out"),
                );
                false
            }
            Some(_) => {
                self.diags.push(
                    Diag::error(span, format!("`{shown}` holds a view and runs drop code: it can't go through an adapter yet"))
                        .note(None, "a value with a `Drop` (or holding one) that holds views is followed by its drops in concrete code only (plan §38.29, R6)")
                        .help("loop over it in concrete code (`while let Some(x) = it.next()`)"),
                );
                false
            }
            None => {
                self.g.admitted.borrow_mut().calls.insert(at.call);
                true
            }
        }
    }

    /// R9 at an admitted call (plan §38.29.13.1, LD239): at each of the
    /// set's positions that hands concrete code a view of an item, an `Fn`
    /// argument whose parameter is an R9 type must be a closure literal
    /// written here; it is recorded, and its body walked (`r9_walk`).
    pub(super) fn r9_args(&mut self, fid: usize, params: &[Type], gens: &[crate::types::ParamId], targs: &[Type], args: &[ast::Expr], vals: &[hir::Expr]) -> bool {
        let d = self.g.defs();
        let Some(id) = identity(&self.g.funcs[fid].key, &d) else { return true };
        let shift = self.g.funcs[fid].params.len() - params.len();
        let mut ok = true;
        for k in R9_POSITIONS.iter().filter(|(p, _)| *p == id).map(|(_, k)| *k) {
            let Some(i) = (k + 1).checked_sub(shift) else { continue };
            let (Some(a), Some(x)) = (args.get(i), vals.get(i)) else { continue };
            // The parameter types the bound gives, at this call.
            let Type::Param(p) = &params[i] else { continue };
            let Some((_, at)) = self.param_fn(*p) else { continue };
            let at = self.subst_all(&at, gens, targs);
            let Some(pts) = crate::types::fn_args(&at, &d) else { continue };
            let r9: Vec<usize> = (0..pts.len()).filter(|&j| r9_type(&pts[j], &d)).collect();
            if r9.is_empty() {
                continue;
            }
            let literal = matches!(a.kind, ast::ExprKind::Closure(_));
            let sid = match &x.ty {
                Type::Struct(sid) if crate::types::is_closure(&x.ty, &d) => Some(sid),
                _ => None,
            };
            match (literal, sid) {
                (true, Some(sid)) => self.g.admitted.borrow_mut().closure_structs.push((*sid, r9)),
                _ => {
                    let m = id.rsplit("::").next().unwrap_or("filter").to_string();
                    let shown = self.show(&pts[r9[0]]).to_string();
                    // What was given, by its name (milestone LT3b, M8,
                    // LD470; not a fixed example's).
                    let given = match &a.kind {
                        ast::ExprKind::Closure(_) => "this closure".to_string(),
                        ast::ExprKind::Name(n) => format!("`{n}`"),
                        _ => "a function value".to_string(),
                    };
                    self.diags.push(
                        Diag::error(a.span, format!("not yet: give `{m}` a closure written here, not {given}"))
                            .note(None, format!("`{m}` hands its function `{shown}`, a view of a view: only a closure written here is checked to read it in place (plan §38.29, R9)"))
                            .help("write the closure at the call, reading the item in place there (`|w| .. *w ..`), or `.copied()` the items first"),
                    );
                    ok = false;
                }
            }
        }
        ok
    }

    /// R3′ (LD240): an admitted call's result, after substitution, may
    /// hide no view in an owner (reported at `span`; `what` names the
    /// callee).
    pub(super) fn admitted_result_ok(&mut self, call: hir::CallId, ret: &Type, what: &str, span: Span) -> bool {
        if !self.g.admitted.borrow().call(call) {
            return true;
        }
        // (Milestone LT2x, X10, LD565: a result that is exactly a `[dyn]str`
        // is a str holder, judged by own.rs (R7) and confined by borrow.rs.)
        if matches!(ret, Type::Dyn(e) if **e == Type::Str) {
            self.g.admitted.borrow_mut().str_collect = true;
            return true;
        }
        let d = self.g.defs();
        let Some(o) = hidden_owner(ret, &d) else { return true };
        let shown = self.show(&o).to_string();
        self.diags.push(
            Diag::error(span, format!("{what} would put views in `{shown}`, whose elements klc reads as static or untracked"))
                .note(None, "an owner keeps views only as LT-S's tracked elements (`[dyn]*const i64`, `[dyn]S` of a view struct); a `[dyn]str`'s strs are static storage to the rest of the program")
                .help("collect `String`s (`.map(|s| format(s))`), or keep indexes"),
        );
        false
    }
}

/// The debug assertion (plan §38.29.14, NIT 2): a call of a template of
/// the set given a plain view for a parameter the set admits there has its
/// id in `Program::admitted` (or was taken by one of U's exemptions).
/// Reported as a klc bug.
pub(crate) fn assert_recorded(prog: &hir::Program, diags: &mut Diags) {
    let d = prog.defs();
    for f in &prog.funcs {
        crate::own::walk_block(&f.body, &mut |e| {
            let H::Call(g, targs, _, cid) = &e.kind else { return };
            if targs.is_empty() || prog.admitted.call(*cid) || prog.admitted.exempt.contains(cid) {
                return;
            }
            let Some(ps) = identity(&prog.funcs[*g].name, &d).as_deref().and_then(admits) else { return };
            let tps = &prog.funcs[*g].tparams;
            if tps.iter().zip(targs).any(|(q, a)| is_pva(a, &d) && ps.contains(&prog.params[*q].name.as_str())) {
                diags.push(Diag::error(e.span, format!("klc bug: a call of `{}` with a plain view type argument wasn't recorded (plan §38.29.14)", crate::names::shown_msg(&prog.funcs[*g].name))));
            }
        }, &mut |_| {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every identity in the set is unique, and the R9 positions are in it.
    #[test]
    fn set_table() {
        let mut seen = std::collections::HashSet::new();
        for (k, _) in SET {
            assert!(seen.insert(*k), "{k} twice");
        }
        for (k, _) in R9_POSITIONS {
            assert!(admits(k).is_some(), "{k} isn't in the set");
        }
        // Excluded on purpose (plan §38.29.12.1, LD236, LD244).
        for k in ["$iter.Peekable::peek", "$prelude.Iterator for $iter.IntoIter::next", "$prelude.Iterator for $iter.BoxIter::next", "$iter.set_dyn_len", "$iter.set_box_len", "$prelude.Iterator for $iter.IterMut::next"] {
            assert!(admits(k).is_none(), "{k} is in the set");
        }
        assert_eq!(admits("$prelude.Iterator::map"), Some(&["Self"][..]));
        assert_eq!(admits("$prelude.Iterator for $iter.Scan::next"), Some(&["I"][..]));
    }
}
