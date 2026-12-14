//! Monomorphization (milestone U, plan §23.6): the one walk that decides
//! which functions a build reaches. From U4 on it also makes the instances
//! of generic functions and types; lower.rs lowers what it reached
//! (`Program::reached`), so a function can't be lowered without being
//! reached, nor reached for nothing (D26).

use crate::hir::{self, ExprKind as H, Program};

/// Which functions to lower: every function, handler and C declaration,
/// and the methods and associated functions (milestone R, keyed with
/// `::`) that they refer to, directly or through other methods, or that
/// a top-level variable's value does. A library's methods a program
/// doesn't use cost nothing, and the IR of a program that uses no
/// methods is what it was before methods existed. The same for klc's
/// libraries' functions that take or return an f64 (milestone N,
/// `Program::lazy`): only when reached. With `test`, the test program of
/// `klc test` (milestone P), whose tests are reached too.
pub fn reached(prog: &Program, test: bool) -> Vec<bool> {
    // (Never a template, nor an instance but where a call reaches it,
    // milestone U.)
    // (A closure's body, milestone J, only where it is called or taken.)
    let mut keep: Vec<bool> = prog.funcs.iter().enumerate().map(|(i, f)| !f.name.contains("::") && !f.name.contains("{closure#") && !prog.lazy.get(i).copied().unwrap_or(false) && f.tparams.is_empty() && f.inst.is_none()).collect();
    // The tests (milestone P) only in the test program (`klc test`).
    for t in &prog.tests {
        keep[t.func] = test && !t.library;
        keep[t.run] = test && !t.library;
    }
    // The functions the lowering's helpers call (milestone W).
    for &f in prog.impl_fns.values() {
        keep[f] = true;
    }
    let mut todo: Vec<usize> = (0..prog.funcs.len()).filter(|&i| keep[i]).collect();
    let mut found: Vec<usize> = Vec::new();
    for gl in &prog.globals {
        crate::own::walk_expr(&gl.init, &mut |e| called(e, &mut found), &mut |_| {});
    }
    // A vtable's filled slots' functions, with the function whose
    // coercion makes it (milestone Y, plan §36.6.3): referred to only from
    // the vtable's constant.
    let vt_of: std::collections::HashMap<(&Type, &crate::types::DynTrait), usize> = prog.vtables.iter().enumerate().map(|(i, v)| ((&v.concrete, &v.dt), i)).collect();
    let unsize_roots = |e: &hir::Expr, out: &mut Vec<usize>| {
        if let (H::Unsize(x), Type::DynPtr(dt, _)) = (&e.kind, &e.ty)
            && let Type::Ptr(s, _) = &x.ty
            && let Some(&i) = vt_of.get(&(&**s, &**dt))
        {
            out.extend(dynobjs::slot_funcs(&prog.vtables[i]));
        }
    };
    loop {
        for f in found.drain(..) {
            if !keep[f] {
                keep[f] = true;
                todo.push(f);
            }
        }
        let Some(id) = todo.pop() else { break };
        crate::own::walk_block(&prog.funcs[id].body, &mut |e| {
            called(e, &mut found);
            unsize_roots(e, &mut found);
        }, &mut |_| {});
    }
    keep
}

/// The function `e` calls or refers to, if any.
fn called(e: &hir::Expr, out: &mut Vec<usize>) {
    if let H::Call(f, _, _, _) | H::FuncRef(f, _) = &e.kind {
        out.push(*f);
    }
}

// ---- instances (milestone U) ---------------------------------------------

use std::collections::{HashMap, VecDeque};

use crate::diag::{Diag, Diags, Span};
use crate::hir::{Block, Expr, FuncId, Stmt};
use crate::types::{Defs, Form, ParamId, Type};

/// The deepest a type argument may nest, and its longest name (Rust's
/// `type_length_limit`): a backstop for chains of calls the
/// expansive-cycle test can't bound (plan §23.6).
const MAX_DEPTH: usize = 32;
const MAX_NAME: usize = 1024;

/// The budget of recursion (milestone I, plan §28.19; the core review's
/// BLOCKER 1 and its verifications): a backstop for chains of calls in
/// which each instance makes bigger ones, which the expansive-cycle test
/// doesn't judge (through a call on a bare parameter, an associated
/// type). It counts only what recursion that may grow makes: an instance
/// of a function with a parameter in a cycle of the test's graph with a
/// growing or a projection edge (`Program::may_grow`), made by an instance
/// of a function in the same cycle. A chain of instances may hold
/// `MAX_RECURSION_DEPTH` instances of one function since it entered such a
/// cycle (Rust's recursion limit, which counts per function). The cost of
/// an instance that repeats a function of its chain there (and of what
/// such instances make) is counted in cost units, its expressions plus
/// `INSTANCE_COST`: all together may be `MAX_RECURSIVE_COST` (a size
/// limit). One pass round a cycle is free, so a cycle of K functions each
/// making two instances of the next costs up to 2^K uncounted instances
/// before a function repeats (what its finite cut-off would cost; the
/// fifth verification's MINOR 1, recorded). The first
/// time either is passed, or a type argument passes `MAX_DEPTH` or
/// `MAX_NAME` in counted recursion, monomorphization stops.
///
/// A program main accepts has such a cycle only where an automatic drop
/// closes one (plan §28.19: its other edges are a subset of main's, which
/// has no projections, and main's test accepted them); it is then counted
/// only where a chain repeats a function round that cycle with other type
/// arguments, and meets these limits only past 128 such instances of one
/// function on a chain or 400,000 cost units: not provably never, so the
/// plan says so.
const MAX_RECURSION_DEPTH: usize = 128;
const MAX_RECURSIVE_COST: usize = 400_000;
/// What an instance costs the budget besides its expressions (cost
/// units: 8 keeps the fifth verification's c7_120, a finite cycle of 120
/// functions rustc compiles, and bounds a cycle of tiny functions).
const INSTANCE_COST: usize = 8;

/// Make the instances of the generic functions the program reaches from
/// its roots (its tests too, so that every consumer of `check` gets the
/// same diagnostics), each `(function, type arguments)` once, in the order
/// first reached (plan §23.6): a copy of the template with its types
/// substituted and the nodes that depend on them chosen again. Calls of
/// generic functions become calls of instances.
pub fn instantiate(prog: &mut Program, diags: &mut Diags) {
    if prog.params.is_empty() {
        return;
    }
    let roots: Vec<FuncId> = (0..prog.funcs.len()).filter(|&i| prog.funcs[i].tparams.is_empty()).collect();
    // A non-generic trait `impl`'s methods (milestone W): named from the
    // `impl`, `Trait<Type>.m`.
    for id in 0..prog.funcs.len() {
        if prog.funcs[id].trait_decl.is_some() && prog.funcs[id].tparams.is_empty() && prog.funcs[id].sym.is_none() {
            prog.funcs[id].sym = traits::trait_fn_names(prog, id, &[]);
        }
    }
    // The closures' bodies outside generic code (milestone J, plan §30.7):
    // named after the function they are in, `"kl.main.{closure#0}"`.
    for id in 0..prog.funcs.len() {
        if prog.funcs[id].tparams.is_empty() && prog.funcs[id].sym.is_none() && prog.funcs[id].name.contains("{closure#") {
            prog.funcs[id].sym = closure_names(prog, id, &[]);
        }
    }
    let first = prog.funcs.len();
    let mut m = Mono { insts: HashMap::new(), todo: roots.into_iter().collect(), made_by: HashMap::new(), builtins: HashMap::new(), rec: HashMap::new(), dense: HashMap::new(), under: Default::default(), cost: 0, sizes: HashMap::new(), stopped: false, too_deep: Default::default(), dyn_state: Default::default(), reach: Vec::new(), cur_admitted: false };
    // The top-level variables' values first (a function's name is a
    // constant, `let F: fn(i64, i64) -> i64 = max;`): their instances are
    // made by the variable (the review's M1).
    for g in 0..prog.globals.len() {
        let mut init = std::mem::replace(&mut prog.globals[g].init, Expr { kind: H::Bool(false), ty: Type::Bool, span: Span::default() });
        m.calls_in(prog, &mut |f| walk_expr_mut(&mut init, f), By::Global(g), diags);
        prog.globals[g].init = init;
    }
    while let Some(id) = m.todo.pop_front() {
        // The recursion budget was passed: reported, nothing more is made.
        if m.stopped {
            break;
        }
        let mut body = std::mem::replace(&mut prog.funcs[id].body, Block::new(Vec::new(), None, Type::Unit));
        m.calls_in(prog, &mut |f| walk_block_mut(&mut body, f), By::Func(id), diags);
        prog.funcs[id].body = body;
        // The `Drop`s its automatic drops run (milestone A, the review's m1).
        for (t, span) in crate::drops::dropped_types(&prog.funcs[id]) {
            m.drop_impls(prog, &t, span, By::Func(id), diags);
        }
    }
    // The admitted instances (milestone LT2, LD221, LD244): made or reached
    // by an admitted call, or from an admitted instance, to a fixpoint.
    // With LT2u (plan §38.37.16, the built review's B1): also every
    // instance of a program's template given a read-only plain view however
    // it was made (a call, a trait call, `for`'s `next`, drop glue, the
    // lowering's `==`/`<`/`cmp`/`clone`/`print`/`format`, a vtable, a
    // value), what those reach, and klc's instances whose type arguments
    // hold a type LT2u marked (G4). The backstop on them (LD226): klc's
    // templates outside LT2's set refused, a program's checked as concrete
    // code (G2).
    // (The instances only mono's bodies made: a recursive one holding
    // views refused as the checker's are, MAJOR 2 of LT2u's fix round 1
    // check.)
    // (Hidden, self-hosting SH5a0: `--sh5`'s pass ranges, inside `mono`.)
    let n0 = diags.list.len();
    crate::lt2u::recursive_views(&prog.defs(), &prog.type_spans, diags);
    crate::dump_hir::sh5::pass("recursive_views_inst", n0, diags.list.len());
    let flagged = m.admitted_instances(prog);
    let n_flagged = flagged.len();
    let (admitted, own_ids) = lt2u_admitted(prog, &m, flagged);
    let lt2u = admitted.len() > n_flagged || !prog.admitted.own.is_empty() || !prog.admitted.own_values.is_empty();
    let n0 = diags.list.len();
    if !admitted.is_empty() && !diags.has_errors() {
        m.backstop(prog, &admitted, lt2u, diags);
    }
    crate::dump_hir::sh5::pass("backstop", n0, diags.list.len());
    // Every other instance given a plain view must be one of the earlier
    // milestones' routes (J, V-a, J-b, LT-S, LT2's set): refused if not
    // (the backstop's default, B1).
    let n0 = diags.list.len();
    if !diags.has_errors() {
        m.unaccounted(prog, &admitted, &own_ids, diags);
    }
    crate::dump_hir::sh5::pass("unaccounted", n0, diags.list.len());
    // The instances of a program's templates given a plain view (milestone
    // LT2u, plan §38.37.2 G2): their regions (G3), then each checked as
    // concrete code.
    let n0 = diags.list.len();
    if !own_ids.is_empty() && !diags.has_errors() {
        for &id in &own_ids {
            let (g, targs) = prog.funcs[id].inst.clone().unwrap();
            if !prog.inst_regions.contains_key(&(g, targs.clone())) {
                let r = crate::lt2u::inst_regions(prog, g, &targs);
                prog.inst_regions.insert((g, targs), std::rc::Rc::new(r));
            }
        }
        prog.own_instances = own_ids.iter().copied().collect();
        // (LD636: those reached from klc's library instances, whose
        // callers route no flow.)
        let lt2_reached: std::collections::HashSet<FuncId> = m.reach.iter().filter(|(by, to, _)| own_ids.contains(to) && by.is_some_and(|f| prog.funcs[f].inst.as_ref().is_some_and(|(g, _)| crate::lt2u::lib_template(prog, *g)))).map(|x| x.1).collect();
        crate::lt2u::check_instances(prog, &own_ids, &lt2_reached, &|p, id, d| m.chain(p, id, d), diags);
    }
    crate::dump_hir::sh5::pass("check_instances", n0, diags.list.len());
    // The mixed rule on the instances' types (milestone V-a, VA29).
    let n0 = diags.list.len();
    if !diags.has_errors() {
        let d = prog.defs();
        let call_only = |q: crate::types::ParamId| matches!(prog.params[q].of, crate::types::ParamOf::Func(ff) if prog.verdicts.is_call_only(ff, q));
        let mut told = Vec::new();
        for id in first..prog.funcs.len() {
            let f = &prog.funcs[id];
            let name = f.sym.as_ref().map_or_else(|| f.name.clone(), |s| s.1.clone());
            crate::check::mixed_in(&d, f, &call_only, Some(&name), &mut told, diags);
        }
    }
    crate::dump_hir::sh5::pass("mixed_inst", n0, diags.list.len());
    if cfg!(debug_assertions) && !diags.has_errors() {
        recheck(prog, first, &admitted, diags);
        traits::recheck_drops(prog, diags);
    }
}

/// The admitted instances and LT2u's checked ones (plan §38.37.16, B1 of
/// the built review). `flagged` are LT2's (an admitted call's reach). The
/// seeds added: every instance of a program's template whose type
/// arguments hold a read-only plain view, however made, and every instance
/// of klc's whose type arguments hold a type LT2u marked (G4); then all
/// they reach, to a fixpoint. The checked ones (G2): the program's
/// templates' instances in that set given a plain view.
fn lt2u_admitted(prog: &Program, m: &Mono, flagged: std::collections::HashSet<FuncId>) -> (std::collections::HashSet<FuncId>, Vec<FuncId>) {
    use crate::check::plainargs as pa;
    let d = prog.defs();
    let mut set = flagged;
    for &id in m.insts.values() {
        let Some((g, targs)) = &prog.funcs[id].inst else { continue };
        let lib = crate::lt2u::lib_template(prog, *g);
        if !lib && targs.iter().any(|a| crate::lt2u::ro_pva(a, &d)) || lib && targs.iter().any(|a| crate::lt2u::holds_marked(a, &d)) {
            set.insert(id);
        }
    }
    loop {
        let n = set.len();
        for &(by, to, _) in &m.reach {
            if by.is_some_and(|f| set.contains(&f)) {
                set.insert(to);
            }
        }
        if set.len() == n {
            break;
        }
    }
    let mut own: Vec<FuncId> = set
        .iter()
        .copied()
        .filter(|&id| prog.funcs[id].inst.as_ref().is_some_and(|(g, targs)| !crate::lt2u::lib_template(prog, *g) && targs.iter().any(|a| pa::is_pva(a, &d))))
        .collect();
    own.sort_unstable();
    (set, own)
}

/// The differential recheck of the instances (milestone U, D19 as built,
/// D35), in debug builds of klc only: each instance (and each function
/// calling one, the review's B1) must pass own.rs and
/// borrow.rs as code written by hand would, and its tree must be one
/// lowering can take: no type parameter left, a binding by address only
/// into a pointer to the value's type, `==`/`<` of scalars normalized. Any
/// failure is a klc bug, reported as an internal error.
fn recheck(prog: &Program, first: FuncId, admitted: &std::collections::HashSet<FuncId>, diags: &mut Diags) {
    let ids: Vec<FuncId> = (first..prog.funcs.len()).collect();
    // V-a's instances (a closure-held view given for a parameter that
    // isn't J's call-only one, milestone V-a, VA17 as built, VA30): their
    // loans are the caller's, checked by §32.4.3's argument, not as code
    // written by hand; own.rs and borrow.rs aren't run again on them or on
    // the functions calling them (their shape checks below still are).
    let d = prog.defs();
    // (And LT2's admitted instances with a plain view argument, and the
    // functions calling them, plan §38.29.2, LD203: their correctness is
    // §38.29.12's argument, not a recheck, which would read a `*const str`
    // of theirs as static.)
    let va = |id: FuncId| {
        let Some((t, targs)) = &prog.funcs[id].inst else { return false };
        if admitted.contains(&id) && targs.iter().any(|a| crate::check::plainargs::is_pva(a, &d)) {
            return true;
        }
        // (LT2u's instances: checked as concrete code already, G2.)
        if prog.own_instances.contains(&id) {
            return true;
        }
        prog.funcs[*t].tparams.iter().zip(targs).any(|(q, a)| {
            let call_only = matches!(prog.params[*q].of, crate::types::ParamOf::Func(ff) if prog.verdicts.is_call_only(ff, *q));
            crate::types::holds_view_instance(a, &d) || (crate::types::closure_held(a, &d) && !(call_only && crate::types::is_closure(a, &d)))
        })
    };
    let va_ids: Vec<FuncId> = ids.iter().copied().filter(|&i| va(i)).collect();
    // The non-generic functions calling instances are checked again too,
    // now against the instances rather than the templates: their calls'
    // view sources and the moves of their arguments must come out the
    // same (invariant 9; a caller mixing a template's parameters with the
    // call's types, the review's B1, fails here).
    let callers: Vec<FuncId> = (0..first)
        .filter(|&i| prog.funcs[i].tparams.is_empty() && !prog.funcs[i].bodiless())
        .filter(|&i| {
            let mut calls = false;
            let mut calls_va = false;
            crate::own::walk_block(&prog.funcs[i].body, &mut |e| {
                if let H::Call(g, ..) | H::FuncRef(g, _) = &e.kind {
                    calls |= *g >= first;
                    calls_va |= va_ids.contains(g);
                }
            }, &mut |_| {});
            calls && !calls_va
        })
        .collect();
    let all: Vec<FuncId> = callers.iter().chain(&ids).copied().filter(|i| !va_ids.contains(i)).collect();
    let mut inner = Diags::default();
    crate::own::recheck_funcs(prog, &all, &mut inner);
    let _ = crate::borrow::check_funcs(prog, &all, &mut inner);
    let d = prog.defs();
    for &id in &ids {
        let f = &prog.funcs[id];
        let name = f.sym.as_ref().map_or_else(|| f.name.clone(), |s| s.1.clone());
        let mut bad: Vec<(Span, String)> = Vec::new();
        for l in &f.locals {
            if crate::types::has_param(&l.ty, &d) || !laid_out(&l.ty, &d, &mut Vec::new()) {
                bad.push((l.span, format!("the local `{}` ({}) still has a type parameter", l.name, crate::types::type_name(&l.ty, d, Form::Shown))));
            }
        }
        crate::own::walk_block(&f.body, &mut |e| {
            if crate::types::has_param(&e.ty, &d) || !laid_out(&e.ty, &d, &mut Vec::new()) {
                bad.push((e.span, format!("an expression's type ({}) still has a type parameter", crate::types::type_name(&e.ty, d, Form::Shown))));
            }
            let block_ty = match &e.kind {
                H::If(_, b, _) | H::While(_, b) | H::Loop(b) | H::Block(b) | H::ForRange(_, _, _, _, b) | H::ForEach(_, _, b) | H::ForEachRef(_, _, b, _) => Some(&b.ty),
                _ => None,
            };
            if block_ty.is_some_and(|t| !laid_out(t, &d, &mut Vec::new())) {
                bad.push((e.span, "a block's type still has a type parameter".into()));
            }
            match &e.kind {
                H::Equal(_, a, _) if scalar(&a.ty) && crate::types::user_impl_of(&a.ty, crate::types::TraitId::PartialEq, &d).is_none() => bad.push((e.span, "an `H::Equal` of scalars".into())),
                H::Order(_, a, _) if a.ty.is_int() || a.ty == Type::F64 => bad.push((e.span, "an `H::Order` of scalars".into())),
                H::LayoutOf(..) => bad.push((e.span, "an `H::LayoutOf` left".into())),
                H::Call(_, ts, _, _) | H::FuncRef(_, ts) if !ts.is_empty() => bad.push((e.span, "a call with type arguments left".into())),
                H::Match(s, arms) => {
                    for a in arms {
                        for p in &a.pats {
                            check_modes(p, &s.ty, f, &d, &mut bad);
                        }
                    }
                }
                _ => {}
            }
        }, &mut |_| {});
        for (span, what) in bad {
            diags.push(Diag::error(span, format!("klc bug: the instance `{name}` fails a check its generic body passed: {what}")));
        }
    }
    for e in inner.list.iter().filter(|e| !e.warning) {
        diags.push(Diag::error(e.span, format!("klc bug: an instance, or a function calling one, fails a check its generic code passed: {}", e.msg)));
    }
}

/// Can type `t` be laid out: no type parameter in it, nor in the fields
/// and payloads of the structs and enums it holds?
fn laid_out(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> bool {
    if seen.contains(t) {
        return true;
    }
    seen.push(t.clone());
    match t {
        Type::Param(_) => false,
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => laid_out(e, d, seen),
        Type::Fn(ps, r) => ps.iter().all(|p| laid_out(p, d, seen)) && laid_out(r, d, seen),
        Type::Struct(id) => d.structs[*id].fields.iter().all(|(_, f)| laid_out(f, d, seen)),
        Type::Tagged(id) => d.enums[*id].variants.iter().all(|v| v.fields.iter().all(|f| laid_out(f, d, seen))),
        _ => true,
    }
}

/// A binding by address goes into a pointer to the value's own type; a
/// binding by value into the value's type (pattern `p` on a value of
/// type `t`).
fn check_modes(p: &crate::hir::Pat, t: &Type, f: &crate::hir::Func, d: &Defs, bad: &mut Vec<(Span, String)>) {
    use crate::hir::{BindMode, Pat};
    let local_ok = |id: usize, mode: BindMode, part: &Type, bad: &mut Vec<(Span, String)>| {
        let lt = &f.locals[id].ty;
        let ok = match mode {
            BindMode::Value | BindMode::Take => lt == part || part.is_flexible() || matches!(lt, Type::Unit | Type::Error),
            BindMode::Address => matches!(lt, Type::Ptr(x, _) if **x == *part),
            BindMode::View => part.is_owner(),
        };
        if !ok {
            bad.push((f.locals[id].span, format!("`{}` is bound {mode:?} as {} from {}", f.locals[id].name, crate::types::type_name(lt, *d, Form::Shown), crate::types::type_name(part, *d, Form::Shown))));
        }
    };
    match (p, t) {
        (Pat::Bind(id, mode), t) => {
            // (At the top, the scrutinee is bound whole: a copy.)
            let _ = (id, mode, t);
        }
        (Pat::At(_, _, q), t) => check_modes(q, t, f, d, bad),
        (Pat::Variant(vi, ps), Type::Tagged(eid)) => {
            let fields = &d.enums[*eid].variants[*vi].fields;
            for (q, ft) in ps.iter().zip(fields) {
                part(q, ft, f, d, bad, &local_ok);
            }
        }
        (Pat::Struct(ps), Type::Struct(sid)) => {
            let fields: Vec<Type> = d.structs[*sid].fields.iter().map(|(_, t)| t.clone()).collect();
            for (q, ft) in ps.iter().zip(&fields) {
                part(q, ft, f, d, bad, &local_ok);
            }
        }
        (Pat::Or(ps), t) => ps.iter().for_each(|q| check_modes(q, t, f, d, bad)),
        _ => {}
    }
    fn part(q: &crate::hir::Pat, ft: &Type, f: &crate::hir::Func, d: &Defs, bad: &mut Vec<(Span, String)>, ok: &dyn Fn(usize, crate::hir::BindMode, &Type, &mut Vec<(Span, String)>)) {
        match q {
            crate::hir::Pat::Bind(id, mode) | crate::hir::Pat::At(id, mode, _) => {
                ok(*id, *mode, ft, bad);
                if let crate::hir::Pat::At(_, _, inner) = q {
                    check_modes(inner, ft, f, d, bad);
                }
            }
            _ => check_modes(q, ft, f, d, bad),
        }
    }
}

struct Mono {
    insts: HashMap<(FuncId, Vec<Type>), FuncId>,
    /// Functions whose calls of generic functions are still to be made
    /// calls of instances, first in, first out.
    todo: VecDeque<FuncId>,
    /// Each instance: the function and the call that first made it.
    made_by: HashMap<FuncId, (By, Span)>,
    /// The functions made for built-in implementations used as values
    /// (milestone W): `PartialEq<i64>.eq`.
    builtins: HashMap<(FuncId, Vec<Type>), FuncId>,
    /// The recursion budget: each counted instance's steps through a cycle
    /// that may grow, the instances made under counted ones, the
    /// expressions in all of them, each template's size, and whether the
    /// budget was passed (monomorphization then stops).
    /// Per instance in recursion that may grow: how many instances of each
    /// function its chain holds since it entered the recursion (a
    /// persistent map, shared with its parent's: O(1) per instance, the
    /// fourth verification's MAJOR 2), the functions numbered densely.
    rec: HashMap<FuncId, PMap>,
    dense: HashMap<FuncId, u32>,
    under: std::collections::HashSet<FuncId>,
    cost: usize,
    sizes: HashMap<FuncId, usize>,
    stopped: bool,
    /// Where a type argument nested too deeply was reported (a chain's
    /// start), once each.
    too_deep: std::collections::HashSet<u32>,
    /// The vtables made and the slots called (milestone Y).
    dyn_state: dynobjs::DynState,
    /// Each instance made or reached (milestone LT2): by which function
    /// (None: a top-level variable's value), and whether by an admitted
    /// call (`Program::admitted`).
    reach: Vec<(Option<FuncId>, FuncId, bool)>,
    /// The expression `calls_in` is at is an admitted call.
    cur_admitted: bool,
}

/// What made an instance: a function's body or a top-level variable's
/// value.
#[derive(Clone, Copy)]
enum By {
    Func(FuncId),
    Global(usize),
}

impl Mono {
    /// Make `walk`'s calls of generic functions (a body's or a value's)
    /// calls of their instances.
    fn calls_in(&mut self, prog: &mut Program, walk: &mut dyn FnMut(&mut dyn FnMut(&mut Expr)), at: By, diags: &mut Diags) {
        let mut f = |e: &mut Expr, prog: &mut Program, diags: &mut Diags| {
            let span = e.span;
            // (An admitted call, milestone LT2: what it makes or reaches is
            // admitted.)
            self.cur_admitted = matches!(&e.kind, H::Call(.., c) | H::DynCall(.., c) if prog.admitted.call(*c) || prog.admitted.own(*c)) || matches!(&e.kind, H::FuncRef(g, ts) if !prog.admitted.own_values.is_empty() && prog.admitted.own_values.contains(&(*g, ts.clone())));
            // An associated constant (milestone I): its value.
            traits::resolve_assoc_const(prog, e, diags);
            // A trait's method (milestone W): resolved for its `Self`.
            self.resolve_trait_call(prog, e, at, diags);
            match &mut e.kind {
                H::Call(g, targs, _, _) | H::FuncRef(g, targs) if !targs.is_empty() => {
                    let ts = std::mem::take(targs);
                    if let Some(id) = self.instance(prog, *g, ts, at, span, diags) {
                        *g = id;
                    }
                }
                _ => {}
            }
            // The program's implementations its lowering calls.
            self.helper_impls(prog, e, at, diags);
            // Trait objects (milestone Y): vtables and their slots.
            self.dyn_nodes(prog, e, at, diags);
            self.cur_admitted = false;
        };
        walk(&mut |e| f(e, prog, diags));
    }

    /// The instance of function `g` for `targs`, made (and queued) when
    /// new; None after an error (reported).
    fn instance(&mut self, prog: &mut Program, g: FuncId, targs: Vec<Type>, at: By, span: Span, diags: &mut Diags) -> Option<FuncId> {
        let r = self.instance_made(prog, g, targs, at, span, diags);
        // (Every reach, made now or before: the admitted flag's edges,
        // milestone LT2, LD244.)
        if let Some(id) = r {
            let by = match at {
                By::Func(f) => Some(f),
                By::Global(_) => None,
            };
            self.reach.push((by, id, self.cur_admitted));
        }
        r
    }

    /// `instance`'s work: the instance found or made.
    fn instance_made(&mut self, prog: &mut Program, g: FuncId, targs: Vec<Type>, at: By, span: Span, diags: &mut Diags) -> Option<FuncId> {
        if let Some(&id) = self.insts.get(&(g, targs.clone())) {
            return Some(id);
        }
        let d = Defs { structs: &prog.structs, enums: &prog.enums, params: &prog.params, traits: &prog.traits, f8: prog.f8 };
        // Only concrete code is walked, so an instance's type arguments
        // hold no type parameter (the backstop of the core review's B3: a
        // closure body shared by instances that named one).
        if targs.iter().any(|t| crate::types::has_param(t, &d)) {
            diags.push(Diag::error(span, format!("klc bug: an instance of `{}` with a type parameter left in its type arguments", prog.funcs[g].name)));
            self.stopped = true;
            return None;
        }
        // The recursion budget: counted only in recursion that may grow.
        if self.stopped {
            return None;
        }
        let parent = match at {
            By::Func(f) => Some(f),
            By::Global(_) => None,
        };
        let cycles = |f: FuncId| -> Vec<usize> { prog.funcs[f].tparams.iter().filter_map(|p| prog.may_grow.get(*p).copied().flatten()).collect() };
        let mine = cycles(g);
        let through = !mine.is_empty() && parent.and_then(|f| prog.funcs[f].inst.as_ref().map(|(t, _)| *t)).is_some_and(|t| cycles(t).iter().any(|c| mine.contains(c)));
        // How many instances of `g` the chain already holds in this
        // recursion: Rust's recursion limit counts per function (the
        // third verification's MINOR 1).
        let next = self.dense.len() as u32;
        let key = *self.dense.entry(g).or_insert(next) & 0xffff;
        let base = if through { parent.and_then(|f| self.rec.get(&f)).cloned().unwrap_or_default() } else { PMap::default() };
        let rec_depth = base.get(key);
        // What the budget counts: an instance that repeats a function of
        // its chain in such recursion, and what such instances make (the
        // fourth verification's MINOR 1: one pass round a cycle, such as a
        // generic `Drop` handing `self` to code that drops a value of its
        // parameter, is not counted).
        let under = (through && rec_depth >= 1) || parent.is_some_and(|f| self.under.contains(&f));
        for t in &targs {
            let name = crate::types::type_name(t, d, Form::Shown);
            if depth(t, &d) > MAX_DEPTH || name.len() > MAX_NAME {
                let shown = if name.len() > 80 { format!("{}...", &name[..80]) } else { name };
                // (Once per chain of calls: `.skip(0)` written 200 times
                // starts each call where the chain does, the core review's
                // NIT 2.)
                if !self.too_deep.insert(span.lo) {
                    return None;
                }
                diags.push(self.chain_from(prog, at, Diag::error(span, format!("this call would make an instance of `{}` with a type argument nested too deeply (`{shown}`)", prog.msg_name(g)))
                    .note(None, format!("type arguments may nest {MAX_DEPTH} levels deep and be {MAX_NAME} characters long: a chain of generic calls that makes each type bigger never ends"))));
                // In counted recursion it is fatal, as the budget is (the
                // third verification's NIT 1): reported once.
                if under || through {
                    self.stopped = true;
                }
                return None;
            }
        }
        if under {
            // An instance's cost: its expressions, and a fixed part for
            // what every instance holds (its signature, locals, symbol).
            let size = *self.sizes.entry(g).or_insert_with(|| expr_count(&prog.funcs[g].body)) + INSTANCE_COST;
            if rec_depth > MAX_RECURSION_DEPTH || self.cost + size > MAX_RECURSIVE_COST {
                self.stopped = true;
                let d = if rec_depth > MAX_RECURSION_DEPTH {
                    Diag::error(span, format!("this call would make an instance of `{}` {MAX_RECURSION_DEPTH} calls of it deep in a recursion whose types change", prog.msg_name(g)))
                        .note(None, format!("a function may be instantiated {MAX_RECURSION_DEPTH} calls of itself deep in recursion whose type arguments change (Rust's recursion limit): past that the recursion is taken to be endless, and klc stops"))
                } else {
                    Diag::error(span, format!("this call would make too many instances of recursion whose types change: more than {MAX_RECURSIVE_COST} cost units (here of `{}`)", prog.msg_name(g)))
                        .note(None, format!("klc makes at most {MAX_RECURSIVE_COST} cost units (expressions, plus {INSTANCE_COST} per instance) of instances that recursion makes when its type arguments change in a way the expansive-cycle test doesn't judge (through a call on a type parameter, an associated type, or an automatic drop); this size limit bounds its time and memory, and klc stops here"))
                };
                diags.push(self.chain_from(prog, at, d));
                return None;
            }
            self.cost += size;
        }
        let mut f = prog.funcs[g].clone();
        let map: Vec<(ParamId, Type)> = f.tparams.iter().copied().zip(targs.iter().cloned()).collect();
        f.ret = crate::types::subst(&f.ret, &map, d);
        for l in &mut f.locals {
            l.ty = crate::types::subst(&l.ty, &map, d);
        }
        let mut errors: Vec<Diag> = Vec::new();
        // A value too large for any (1 TiB, plan §23.6): only an instance
        // knows its size. (The locals first: an expression of a type a
        // local has already reported isn't reported again.)
        for l in &f.locals {
            let (size, _) = crate::types::size_align(&l.ty, &d);
            if size > crate::types::MAX_SIZE {
                errors.push(Diag::error(l.span, format!("`{}` would be {} here, which is too large ({size} bytes; the limit is 1 TiB)", l.name, crate::types::type_name(&l.ty, d, Form::Shown))));
            }
        }
        walk_block_mut(&mut f.body, &mut |e| subst_expr(e, &map, &d, &mut errors));
        f.body.ty = crate::types::subst(&f.body.ty, &map, d);
        let shown = inst_name(&f.name, f.impl_tparams, &targs, &d, Form::Shown);
        // A trait `impl`'s method or a provided body (milestone W):
        // `Trait<Type>.m`.
        let sym = match traits::trait_fn_names(prog, g, &targs).or_else(|| closure_names(prog, g, &targs)) {
            Some(s) => s,
            None => (instance_symbol(&f.name, f.impl_tparams, &targs, &d, Form::Symbol), inst_name(&f.name, f.impl_tparams, &targs, &d, Form::Symbol)),
        };
        let shown = if f.name.contains('#') || crate::types::trait_method_of(g, &d).is_some() { sym.1.clone() } else { shown };
        f.tparams = Vec::new();
        f.inst = Some((g, targs.clone()));
        f.sym = Some(sym);
        let id = prog.funcs.len();
        prog.funcs.push(f);
        self.insts.insert((g, targs), id);
        self.made_by.insert(id, (at, span));
        if !mine.is_empty() {
            self.rec.insert(id, base.insert(key, rec_depth + 1));
        }
        if under {
            self.under.insert(id);
        }
        self.todo.push_back(id);
        for e in errors {
            let e = e.note(None, format!("in the instance `{shown}`"));
            diags.push(self.chain(prog, id, e));
        }
        Some(id)
    }

    /// The admitted instances (milestone LT2, plan §38.29.13.1, LD244):
    /// those an admitted call made or reached, and those an admitted
    /// instance made or reached, to a fixpoint.
    fn admitted_instances(&self, prog: &Program) -> std::collections::HashSet<FuncId> {
        let mut set: std::collections::HashSet<FuncId> = std::collections::HashSet::new();
        if !prog.admitted.any() {
            return set;
        }
        for &(_, to, adm) in &self.reach {
            if adm {
                set.insert(to);
            }
        }
        loop {
            let n = set.len();
            for &(by, to, _) in &self.reach {
                if by.is_some_and(|f| set.contains(&f)) {
                    set.insert(to);
                }
            }
            if set.len() == n {
                return set;
            }
        }
    }

    /// The backstop (milestone LT2, plan §38.29.12.2, LD226, LD244): an
    /// admitted instance with a plain view type argument for a parameter
    /// its template doesn't admit (a template outside klc's audited set: a
    /// program's, reached through a bound) is refused here.
    fn backstop(&self, prog: &Program, admitted: &std::collections::HashSet<FuncId>, lt2u: bool, diags: &mut Diags) {
        use crate::check::plainargs as pa;
        let d = prog.defs();
        let mut ids: Vec<FuncId> = admitted.iter().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let Some((g, targs)) = &prog.funcs[id].inst else { continue };
            let ident = pa::identity(&prog.funcs[*g].name, &d);
            let ok = ident.as_deref().and_then(pa::admits).unwrap_or(&[]);
            let tps = &prog.funcs[*g].tparams;
            // (Milestone LT2w, LD658: a writable one also needs its tier,
            // W_SET's row and W1 or LD670, after normalization.)
            let ids: Vec<&str> = ident.as_deref().into_iter().collect();
            let tier = |q: &crate::types::ParamId, a: &Type| !pa::pva_writable(a, &d) || pa::w_ok(&ids, &prog.params[*q].name, a, &d);
            let Some((q, a)) = tps.iter().zip(targs).find(|(q, a)| pa::is_pva(a, &d) && (!ok.contains(&prog.params[**q].name.as_str()) || !tier(q, a))) else { continue };
            let shown = crate::types::type_name(a, d, Form::Shown);
            let what = prog.funcs[id].sym.as_ref().map_or_else(|| crate::names::shown_msg(&prog.funcs[*g].name), |s| s.1.clone());
            let qn = &prog.params[*q].name;
            // (At the program's call that made the chain: the first maker
            // that isn't an instance, plan §38.29.3's B1.)
            let mut span = self.made_by.get(&id).map_or(prog.funcs[id].span, |(_, s)| *s);
            let mut at = id;
            // (Made inside an instance of a program's template, KF3: the
            // template's check admitted a borrowing iterator of its own
            // `T` (`xs.iter_mut().map(..)`, W1's `w_elem_ok` of a
            // parameter), which this instance's `T` fails.)
            let mut in_template = false;
            for _ in 0..64 {
                let Some(&(By::Func(by), s)) = self.made_by.get(&at) else { break };
                span = s;
                let Some((bg, _)) = &prog.funcs[by].inst else { break };
                in_template |= !crate::lt2u::lib_template(prog, *bg);
                at = by;
            }
            let lib = crate::lt2u::lib_template(prog, *g);
            // (A program's template: checked as concrete code, milestone
            // LT2u G2, not refused here.)
            if !lib {
                continue;
            }
            let owning = ["$iter.IntoIter", "$iter.BoxIter"].iter().any(|k| ident.as_deref().is_some_and(|i| i.contains(&format!("for {k}::"))));
            let diag = if owning {
                Diag::error(span, format!("not yet: `{what}` would give a plain view (`{qn} = {shown}`) beside a borrowing iterator"))
                    .note(None, "an owning iterator (`into_iter()`) isn't in the set of klc's templates that take views (plan §38.29.13, LD244)")
                    .help("collect one side first, or loop over the two in concrete code")
            } else if lt2u {
                // (Reached from a program's template given a plain view,
                // milestone LT2u: klc's templates outside LT2's set aren't
                // checked as instances, LD617 as built.)
                Diag::error(span, format!("not yet: `{what}` (klc's library) would get a plain view (`{qn} = {shown}`) from a template of yours"))
                    .note(None, "klc's templates outside its audited set don't take plain views yet (plan §38.37, LD617 as built)")
                    .help("write it for the concrete type, or loop over the elements in concrete code")
            } else if in_template && pa::pva_writable(a, &d) {
                // (KF3, LT2w-a-f MINOR 3: LD658 took a library instance
                // failing W1 after normalization for a klc bug, but a
                // program's template reaches one: LD671's cost there.)
                let note = if pa::holds_trait_object(a, &d) {
                    "klc's adapters take writable views only from `iter_mut()`, with no trait object beside them (plan §38.38, W1, LD671): what a trait object holds can't be judged from its type"
                } else {
                    "klc's adapters take writable views only from `iter_mut()` (plan §38.38, W1): a writable view another iterator gives could be invalidated by its own next `next`, which klc's generic code can't see"
                };
                Diag::error(span, format!("not yet: `{what}` (klc's library) would get a writable view (`{qn} = {shown}`) from a template of yours"))
                    .note(None, note)
                    .note(None, "a template's own `iter_mut()` is judged for each type it is given")
                    .help("loop over `iter_mut()` with `for` in the template, or write it for the concrete type")
            } else if in_template {
                Diag::error(span, format!("not yet: `{what}` (klc's library) would get a plain view (`{qn} = {shown}`) from a template of yours"))
                    .note(None, "klc's templates outside its audited set don't take plain views yet (plan §38.37, LD617 as built)")
                    .help("write it for the concrete type, or loop over the elements in concrete code")
            } else {
                Diag::error(span, format!("klc bug: `{what}` would get a plain view (`{qn} = {shown}`), and it isn't in LT2's audited set (or LT2w's W_SET, for a writable one)"))
            };
            diags.push(self.chain(prog, id, diag));
            return;
        }
    }

    /// The backstop's default (plan §38.37.16, the built review's B1): an
    /// instance given a plain view that isn't admitted (LT2's reach, LT2u's
    /// checked instances and theirs, `lt2u_admitted`) must be taken by one
    /// of the earlier milestones' routes, else it is refused. For each
    /// parameter `q` given a plain view `a`:
    /// - J's call-only or result-only verdict, or V-a's view verdict, on `q`;
    /// - klc's `$slice` functions with `a` a `str` or an LT-S element (J-b's
    ///   JD36, LT-S's rule 8);
    /// - klc's template in LT2's set with `q` listed (an implicit call of
    ///   one: `!=` of view structs, a `for`'s `next`);
    /// - or the instance is made or reached by an instance of klc's taken
    ///   by one of these (LD244's reach).
    fn unaccounted(&self, prog: &Program, admitted: &std::collections::HashSet<FuncId>, own: &[FuncId], diags: &mut Diags) {
        use crate::check::plainargs as pa;
        let d = prog.defs();
        let routed = |id: FuncId| -> Option<(crate::types::ParamId, Type)> {
            let (g, targs) = prog.funcs[id].inst.as_ref()?;
            let lib = crate::lt2u::lib_template(prog, *g);
            let ident = pa::identity(&prog.funcs[*g].name, &d);
            let listed = ident.as_deref().and_then(pa::admits).unwrap_or(&[]);
            prog.funcs[*g].tparams.iter().zip(targs).find_map(|(q, a)| {
                if !pa::is_pva(a, &d) {
                    return None;
                }
                let ff = match prog.params[*q].of {
                    crate::types::ParamOf::Func(f) => f,
                    _ => *g,
                };
                let j = [ff, *g].iter().any(|&f| prog.verdicts.is_call_only(f, *q) || prog.verdicts.is_result_only(f, *q));
                let va = prog.view_verdicts.as_ref().is_some_and(|v| matches!(v.admits.get(q), Some(None)));
                let jb = lib && ident.as_deref().is_some_and(|i| i.starts_with("$slice.")) && (*a == Type::Str || crate::types::lts_elem(a, &d));
                let set = lib && listed.contains(&prog.params[*q].name.as_str());
                (!(j || va || jb || set)).then(|| (*q, a.clone()))
            })
        };
        let mut ok: std::collections::HashSet<FuncId> = admitted.clone();
        ok.extend(own.iter().copied());
        let mut bad: Vec<(FuncId, crate::types::ParamId, Type)> = Vec::new();
        let mut ids: Vec<FuncId> = self.insts.values().copied().filter(|id| !ok.contains(id)).collect();
        ids.sort_unstable();
        for id in ids {
            let Some((_, targs)) = &prog.funcs[id].inst else { continue };
            if !targs.iter().any(|a| pa::is_pva(a, &d)) {
                continue;
            }
            match routed(id) {
                Some((q, a)) => bad.push((id, q, a)),
                None => {
                    ok.insert(id);
                }
            }
        }
        // (LD244's reach: made or reached by an instance that is taken, or
        // given no plain view at all: `IntoIter<str>`'s `next` from
        // `position` on it, J-b's rows, or from a program's `mk<I:
        // Iterator>` at `I = IntoIter<str>`. Admitted and LT2u's are in `ok`
        // already; concrete code's own reach isn't a route.)
        loop {
            let n = bad.len();
            let still: std::collections::HashSet<FuncId> = bad.iter().map(|x| x.0).collect();
            bad.retain(|(id, ..)| !self.reach.iter().any(|(by, to, _)| to == id && by.is_some_and(|f| !still.contains(&f) && prog.funcs[f].inst.is_some())));
            if bad.len() == n {
                break;
            }
        }
        if let Some((id, q, a)) = bad.first() {
            let g = prog.funcs[*id].inst.as_ref().unwrap().0;
            let what = prog.funcs[*id].sym.as_ref().map_or_else(|| crate::names::shown_msg(&prog.funcs[g].name), |s| s.1.clone());
            let shown = crate::types::type_name(a, d, Form::Shown);
            let span = self.made_by.get(id).map_or(prog.funcs[*id].span, |(_, s)| *s);
            let diag = Diag::error(span, format!("not yet: `{what}` would get a plain view (`{} = {shown}`) by a route klc doesn't check", prog.params[*q].name))
                .note(None, "an instance given a plain view must be checked as concrete code, or be in klc's audited set (plan §38.37.16)");
            diags.push(self.chain(prog, *id, diag));
        }
    }

    /// Notes on `d` naming the chain of calls that made instance `id`
    /// ("called from `main` at ..."), as Rust's post-monomorphization
    /// errors.
    fn chain(&self, prog: &Program, mut id: FuncId, mut d: Diag) -> Diag {
        let mut n = 0;
        while let Some(&(by, span)) = self.made_by.get(&id) {
            let by = match by {
                By::Func(f) => f,
                By::Global(g) => {
                    let what = if prog.is_trait_fn(id) { prog.fn_shown(id) } else { prog.funcs[id].sym.as_ref().map_or_else(|| crate::names::shown(&prog.funcs[id].name), |s| s.1.clone()) };
                    return d.note(Some(span), format!("`{what}` is made here, in the value of `{}`", crate::names::shown(&prog.globals[g].name)));
                }
            };
            // (A trait's or an `impl`'s method as `Wrap<i64>.eq`: milestone
            // W's review, core m-6.)
            let who = match &prog.funcs[by].sym {
                _ if prog.is_trait_fn(by) => prog.fn_shown(by),
                Some((_, s)) => s.clone(),
                None => crate::names::shown(&prog.funcs[by].name),
            };
            let what = match &prog.funcs[id].sym {
                _ if prog.is_trait_fn(id) => prog.fn_shown(id),
                Some((_, s)) => s.clone(),
                None => crate::names::shown(&prog.funcs[id].name),
            };
            d = d.note(Some(span), format!("`{what}` is made here, in `{who}`"));
            id = by;
            n += 1;
            if n > 8 {
                break;
            }
        }
        d
    }

    /// `chain` from what makes a call: nothing more for a variable's value.
    fn chain_from(&self, prog: &Program, at: By, d: Diag) -> Diag {
        match at {
            By::Func(f) => self.chain(prog, f, d),
            By::Global(_) => d,
        }
    }
}

/// The number of expressions in a body (the recursion budget's cost).
fn expr_count(b: &Block) -> usize {
    let mut n = 0;
    crate::own::walk_block(b, &mut |_| n += 1, &mut |_| {});
    n
}

/// How deeply type `t` nests.
fn depth(t: &Type, d: &Defs) -> usize {
    match t {
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => 1 + depth(e, d),
        Type::Fn(ps, r) => 1 + ps.iter().chain(std::iter::once(&**r)).map(|x| depth(x, d)).max().unwrap_or(0),
        Type::Struct(id) if d.structs[*id].tuple => 1 + d.structs[*id].fields.iter().map(|(_, f)| depth(f, d)).max().unwrap_or(0),
        Type::Tagged(id) if d.enums[*id].generic.is_some() => 1 + d.enums[*id].generic.as_ref().unwrap().1.iter().map(|x| depth(x, d)).max().unwrap_or(0),
        _ => match crate::types::generic_parts(t, d) {
            Some((_, _, args)) => 1 + args.iter().map(|x| depth(x, d)).max().unwrap_or(0),
            None => 0,
        },
    }
}

/// An instance's name: the template's key (`f`, `m.f`, `T::f`, `m.T::f`:
/// no `<`, so splitting it is safe) with the `impl`'s arguments after the
/// type and the function's own after its name: `max<i64>`,
/// `Stack<i64>.push`, `util.max<geo.Point>`, `Pair<i64,str>.map_a<String>`.
fn inst_name(key: &str, k: usize, targs: &[Type], d: &Defs, form: Form) -> String {
    let args = |ts: &[Type]| {
        if ts.is_empty() {
            return String::new();
        }
        let sep = if form != Form::Shown { "," } else { ", " };
        format!("<{}>", ts.iter().map(|t| crate::types::type_name(t, *d, form)).collect::<Vec<_>>().join(sep))
    };
    match key.split_once("::") {
        Some((ty, f)) => format!("{ty}{}.{f}{}", args(&targs[..k]), args(&targs[k..])),
        None => format!("{key}{}", args(targs)),
    }
}

/// The names of closure body `g` (milestone J, plan §30.7, invariant 9)
/// for its type arguments `targs`: the enclosing function's (its
/// instance's, with the closure's arguments for the parameters it uses
/// and the others' names) followed by `.{closure#N}`: the symbol
/// `"kl.main.{closure#0}"`, `"kl::largest<i64>.{closure#1}"`, and the
/// debug name `main.{closure#0}`. None for any other function.
pub fn closure_names(prog: &Program, g: FuncId, targs: &[Type]) -> Option<(String, String)> {
    let d = prog.defs();
    let (sid, c) = prog.structs.iter().enumerate().find_map(|(i, s)| s.closure.as_deref().filter(|c| c.body == g).map(|c| (i, c)))?;
    let map: Vec<(ParamId, Type)> = prog.structs[sid].params.iter().copied().zip(targs.iter().cloned()).collect();
    let n = c.key.rfind(".{closure#")?;
    let suffix = &c.key[n..];
    let unquote = |s: &str| s.trim_matches('"').to_string();
    let (sym, shown) = match c.enc {
        Some(e) => {
            let ef = &prog.funcs[e];
            let eargs: Vec<Type> = ef.tparams.iter().map(|p| map.iter().find(|(q, _)| q == p).map_or(Type::Param(*p), |(_, t)| t.clone())).collect();
            if ef.name.contains("{closure#") {
                let (s, n) = closure_names(prog, e, &eargs)?;
                (unquote(&s), n)
            } else if let Some((s, n)) = traits::trait_fn_names(prog, e, &eargs) {
                (unquote(&s), n)
            } else if eargs.is_empty() {
                let s = ef.sym.as_ref().map_or_else(|| crate::lower::func_symbol(&ef.name), |(s, _)| s.clone());
                (unquote(&s), crate::modules::shown_key(&crate::names::shown(&ef.name)).into_owned())
            } else {
                (unquote(&instance_symbol(&ef.name, ef.impl_tparams, &eargs, &d, Form::Symbol)), inst_name(&ef.name, ef.impl_tparams, &eargs, &d, Form::Symbol))
            }
        }
        // In a handler or a top-level constant: its name.
        None => (format!("kl.{}", &c.key[..n]), c.key[..n].to_string()),
    };
    Some((format!("\"{sym}{suffix}\""), format!("{shown}{suffix}")))
}

/// An instance's symbol (quoted; D16): `"kl::max<i64>"`,
/// `"kl.util::max<geo.Point>"`, `"kl::Stack<i64>.push"`,
/// `"kl.coll::Stack<i64>.push"`. No other symbol has a `<`. (`form`:
/// `Symbol`, or `Linkage` for `unique_symbols`.)
fn instance_symbol(key: &str, k: usize, targs: &[Type], d: &Defs, form: Form) -> String {
    // `m.T::f` and `m.f`: the module, then the rest.
    let head = key.split_once("::").map_or(key, |(ty, _)| ty);
    let (module, local) = match head.split_once('.') {
        Some((m, _)) => (Some(m), &key[m.len() + 1..]),
        None => (None, key),
    };
    let name = inst_name(&local, k, targs, d, form);
    match module {
        Some(m) => format!("\"kl.{m}::{name}\""),
        None => format!("\"kl::{name}\""),
    }
}

/// Make the symbols of the functions the build reaches unique (the tools
/// review of milestone I-b, MAJOR 1). A symbol writes a trait and the
/// types as users see them, so two functions may get one: the prelude's
/// `Iterator` and a main module's own trait of that name implemented for
/// one type (`"kl::Iterator<counter.Counter>.next"`), or lib/iter.kl's
/// `$iter.Enumerate` and a program's own `iter.kl`'s `Enumerate`. Only a
/// symbol two reached functions share changes: each of those whose
/// `Form::Linkage` symbol differs (klc's internal modules kept,
/// `"kl.$prelude::Iterator<counter.Counter>.next"`) takes it, so the
/// program's own function keeps the plain name; any symbol still shared
/// gets `#2`, `#3`, ... after the second. Every program that built before
/// keeps its symbols: none had two functions with one.
pub fn unique_symbols(prog: &mut Program) {
    // The vtables' symbols (milestone Y, YD46): in the linkage form where
    // two share one, then numbered.
    let mut vt_by: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, v) in prog.vtables.iter().enumerate() {
        vt_by.entry(v.sym.0.clone()).or_default().push(i);
    }
    let mut vt_shared: Vec<Vec<usize>> = vt_by.into_values().filter(|ids| ids.len() > 1).collect();
    vt_shared.sort();
    for ids in &vt_shared {
        for &i in ids {
            let (s, dt) = (prog.vtables[i].concrete.clone(), prog.vtables[i].dt.clone());
            prog.vtables[i].sym.0 = dynobjs::vtable_names_in(prog, &s, &dt, Form::Linkage).0;
        }
        let mut n = 0;
        let mut seen: Vec<String> = Vec::new();
        for &i in ids {
            let s = prog.vtables[i].sym.0.clone();
            if seen.contains(&s) {
                n += 1;
                let base = s.strip_suffix('"').unwrap_or(&s);
                prog.vtables[i].sym.0 = format!("{base}#{n}\"");
            } else {
                seen.push(s);
            }
        }
    }
    let mut by: HashMap<String, Vec<FuncId>> = HashMap::new();
    for (id, f) in prog.funcs.iter().enumerate() {
        if let (true, Some((s, _))) = (prog.reached.get(id).copied().unwrap_or(false), &f.sym) {
            by.entry(s.clone()).or_default().push(id);
        }
    }
    let mut shared: Vec<Vec<FuncId>> = by.into_values().filter(|ids| ids.len() > 1).collect();
    if shared.is_empty() {
        return;
    }
    shared.sort();
    let d = prog.defs();
    let mut renamed: Vec<(FuncId, String)> = Vec::new();
    for ids in &shared {
        for &id in ids {
            let f = &prog.funcs[id];
            let (g, targs): (FuncId, &[Type]) = match &f.inst {
                Some((g, targs)) => (*g, targs),
                None => (id, &[]),
            };
            let exact = match traits::trait_fn_names_in(prog, g, targs, Form::Linkage) {
                Some((s, _)) => s,
                None => instance_symbol(&prog.funcs[g].name, prog.funcs[g].impl_tparams, targs, &d, Form::Linkage),
            };
            if Some(&exact) != f.sym.as_ref().map(|s| &s.0) {
                renamed.push((id, exact));
            }
        }
    }
    for (id, s) in renamed {
        prog.funcs[id].sym.as_mut().unwrap().0 = s;
    }
    // A backstop: whatever is still shared is numbered.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for ids in &shared {
        for &id in ids {
            let s = prog.funcs[id].sym.as_ref().unwrap().0.clone();
            let n = seen.entry(s.clone()).or_insert(0);
            *n += 1;
            if *n > 1 {
                let base = s.strip_suffix('"').unwrap_or(&s);
                prog.funcs[id].sym.as_mut().unwrap().0 = format!("{base}#{n}\"");
            }
        }
    }
}

/// Substitute the type arguments `map` in expression `e` (its children
/// are walked by the caller), and choose again the nodes a generic body
/// left to the instance (`normalize`, plan §23.6): `==` and `<` of
/// scalars, `size_of(T)` and its kin.
pub(super) fn subst_expr(e: &mut Expr, map: &[(ParamId, Type)], d: &Defs, errors: &mut Vec<Diag>) {
    let generic = crate::types::has_param(&e.ty, d);
    e.ty = crate::types::subst(&e.ty, map, *d);
    // A value too large for any (1 TiB, D25), wherever one is made: a
    // temporary, a block's value, or what `alloc` allocates, not only a
    // local (the review's M3: the size wrapped in LLVM).
    let mut sized: Vec<(Type, &str)> = Vec::new();
    if generic {
        sized.push((e.ty.clone(), "a value of type"));
        if let (H::Alloc(_), Type::Ptr(t, crate::types::View::Own) | Type::Slice(t, crate::types::View::Own)) = (&e.kind, &e.ty) {
            sized.push(((**t).clone(), "`alloc` of"));
        }
    }
    // The types of the blocks it holds (their expressions are walked).
    for b in blocks_of(e) {
        if crate::types::has_param(&b.ty, d) {
            b.ty = crate::types::subst(&b.ty, map, *d);
            sized.push((b.ty.clone(), "a block's value of type"));
        }
    }
    for (t, what) in sized {
        let (size, _) = crate::types::size_align(&t, d);
        let shown = crate::types::type_name(&t, *d, Form::Shown);
        if size > crate::types::MAX_SIZE && !errors.iter().any(|x| x.msg.contains(&format!(" {shown} here"))) {
            errors.push(Diag::error(e.span, format!("{what} {shown} here is too large ({size} bytes; the limit is 1 TiB)")));
        }
    }
    match &mut e.kind {
        H::Call(_, targs, _, _) | H::FuncRef(_, targs) => {
            for t in targs.iter_mut() {
                *t = crate::types::subst(t, map, *d);
            }
        }
        H::Variant(eid, _, _) => {
            if let Some(id) = crate::types::subst(&d.enums[*eid].ty(*eid), map, *d).enum_id() {
                *eid = id;
            }
        }
        H::LayoutOf(_, t, _) => *t = crate::types::subst(t, map, *d),
        H::AssocConst(_, ts, _) => {
            for t in ts.iter_mut() {
                *t = crate::types::subst(t, map, *d);
            }
        }
        _ => {}
    }
    normalize(e, d, errors);
}

/// The blocks an expression holds directly.
fn blocks_of(e: &mut Expr) -> Vec<&mut Block> {
    match &mut e.kind {
        H::If(_, t, _) => vec![t],
        H::While(_, b) | H::Loop(b) | H::Block(b) | H::ForRange(_, _, _, _, b) | H::ForEach(_, _, b) | H::ForEachRef(_, _, b, _) => vec![b],
        H::RegWait(w) => w.within.as_mut().map(|(_, _, b)| b).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// A C-like enum whose order is derived (milestone W): its value's.
fn derived_c_enum(t: &Type, d: &Defs) -> bool {
    matches!(t, Type::Enum(_)) && crate::types::user_impl_of(t, crate::types::TraitId::PartialOrd, d).is_some_and(|i| d.traits.impls[i].derived)
}

/// Is a value of type `t` compared as a scalar (check.rs `equality`)?
fn scalar(t: &Type) -> bool {
    t.is_int() || matches!(t, Type::Bool | Type::Ptr(..) | Type::Fn(..) | Type::Enum(_) | Type::F64)
}

/// The nodes a generic body chooses for its instances (plan §23.6): an
/// `H::Equal` of scalars becomes `H::Binary(Eq|Ne)`, an `H::Order` of
/// integers or f64 `H::Binary`, an `H::LayoutOf` the integer, checked
/// against its type's range (D25).
fn normalize(e: &mut Expr, d: &Defs, errors: &mut Vec<Diag>) {
    let span = e.span;
    let kind = std::mem::replace(&mut e.kind, H::Bool(false));
    e.kind = match kind {
        H::Equal(ne, a, b) if scalar(&a.ty) && crate::types::user_impl_of(&a.ty, crate::types::TraitId::PartialEq, d).is_none() => H::Binary(if ne { crate::ast::BinOp::Ne } else { crate::ast::BinOp::Eq }, a, b),
        H::Order(op, a, b) if a.ty.is_int() || a.ty == Type::F64 || a.ty == Type::Bool || derived_c_enum(&a.ty, d) => H::Binary(op, a, b),
        H::LayoutOf(op, t, k) => {
            let (size, align) = crate::types::size_align(&t, d);
            let v = match (op, &t, k) {
                (crate::ast::LayoutOp::SizeOf, ..) => size,
                (crate::ast::LayoutOp::AlignOf, ..) => align,
                (crate::ast::LayoutOp::OffsetOf, Type::Struct(sid), Some(k)) => crate::types::field_offsets(&d.structs[*sid], d)[k],
                _ => 0,
            };
            let it = e.ty.int().unwrap_or(crate::types::IntTy::I64);
            let (_, hi) = it.range();
            if size > crate::types::MAX_SIZE {
                errors.push(Diag::error(span, format!("`{}` of {} here: the type is too large ({size} bytes; the limit is 1 TiB)", op.name(), crate::types::type_name(&t, *d, Form::Shown))));
            } else if v as i128 > hi {
                errors.push(
                    Diag::error(span, format!("`{}` of {} here is {v}, out of range for {} (0..={hi})", op.name(), crate::types::type_name(&t, *d, Form::Shown), it.name()))
                        .note(None, "`size_of`, `align_of` and `offset_of` take the integer type the context gives them, as a literal does; only the instance knows the value"),
                );
            }
            H::Int(v as u64)
        }
        k => k,
    };
}

/// Visit every expression of a block, children first (mutably).
pub fn walk_block_mut(b: &mut Block, f: &mut dyn FnMut(&mut Expr)) {
    for s in &mut b.stmts {
        walk_stmt_mut(s, f);
    }
    if let Some(t) = &mut b.tail {
        walk_expr_mut(t, f);
    }
}

fn walk_stmt_mut(s: &mut Stmt, f: &mut dyn FnMut(&mut Expr)) {
    match s {
        Stmt::Let(_, x) | Stmt::Expr(x) => walk_expr_mut(x, f),
        Stmt::Assign(p, x, _) | Stmt::CompoundAssign(_, p, x) => {
            walk_expr_mut(p, f);
            walk_expr_mut(x, f);
        }
        Stmt::Defer(s) => walk_stmt_mut(s, f),
    }
}

/// Visit an expression's children, then the expression (mutably).
pub fn walk_expr_mut(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    match &mut e.kind {
        H::Int(_) | H::Float(_) | H::LayoutOf(..) | H::AssocConst(..) | H::Bool(_) | H::Str(_) | H::Local(_) | H::Global(_) | H::IrqDisable | H::Null | H::EmptyGrowable | H::FuncRef(..) | H::RegRead(_) | H::Continue(..) => {}
        H::IrqRestore(x)
        | H::WaitShared(x)
        | H::WaitPoll(x)
        | H::AddrOf(x)
        | H::Deref(x)
        | H::Free(x)
        | H::Drop(x)
        | H::Forget(x)
        | H::Temp(x, _)
        | H::MoveOut(x)
        | H::Retype(x)
        | H::Take(x)
        | H::Clone(x)
        | H::Panic(x)
        | H::ArrayRepeat(x, _)
        | H::Unary(_, x)
        | H::Cast(x)
        | H::Field(x, _)
        | H::Len(x)
        | H::Cap(x)
        | H::RegWrite(_, x)
        | H::BoxNew(x)
        | H::Unsize(x)
        | H::RegCompound(_, _, x) => walk_expr_mut(x, f),
        H::DynCall(_, _, xs, _) => {
            for x in xs {
                walk_expr_mut(x, f);
            }
        }
        H::Alloc(n) => {
            if let Some(x) = n {
                walk_expr_mut(x, f);
            }
        }
        H::Append(p, xs) => {
            walk_expr_mut(p, f);
            xs.iter_mut().for_each(|x| walk_expr_mut(x, f));
        }
        H::Reserve(p, n) => {
            walk_expr_mut(p, f);
            walk_expr_mut(n, f);
        }
        H::StructLit(fs) => fs.iter_mut().for_each(|(_, x)| walk_expr_mut(x, f)),
        H::ArrayLit(xs) | H::Call(_, _, xs, _) | H::Variant(_, _, xs) | H::Print(xs, _) | H::FloatOp(_, xs) => xs.iter_mut().for_each(|x| walk_expr_mut(x, f)),
        H::Binary(_, a, b) | H::Index(a, b) | H::Equal(_, a, b) | H::Order(_, a, b) | H::Cmp(_, a, b) | H::Swap(a, b) => {
            walk_expr_mut(a, f);
            walk_expr_mut(b, f);
        }
        H::Atomic(_, p, args, _) => {
            walk_expr_mut(p, f);
            args.iter_mut().for_each(|x| walk_expr_mut(x, f));
        }
        H::CallIndirect(c, xs) => {
            walk_expr_mut(c, f);
            xs.iter_mut().for_each(|x| walk_expr_mut(x, f));
        }
        H::RegWait(w) => {
            if let Some(x) = &mut w.old {
                walk_expr_mut(x, f);
            }
            if let Some((t, _, b)) = &mut w.within {
                walk_expr_mut(t, f);
                walk_block_mut(b, f);
            }
        }
        H::Slice(b, lo, hi, _) => {
            walk_expr_mut(b, f);
            if let Some(x) = lo {
                walk_expr_mut(x, f);
            }
            if let Some(x) = hi {
                walk_expr_mut(x, f);
            }
        }
        H::If(c, t, els) => {
            walk_expr_mut(c, f);
            walk_block_mut(t, f);
            if let Some(x) = els {
                walk_expr_mut(x, f);
            }
        }
        H::While(c, b) => {
            walk_expr_mut(c, f);
            walk_block_mut(b, f);
        }
        H::Loop(b) | H::Block(b) => walk_block_mut(b, f),
        H::ForRange(_, lo, hi, _, b) => {
            walk_expr_mut(lo, f);
            walk_expr_mut(hi, f);
            walk_block_mut(b, f);
        }
        H::ForEach(_, s, b) | H::ForEachRef(_, s, b, _) => {
            walk_expr_mut(s, f);
            walk_block_mut(b, f);
        }
        H::Match(x, arms) => {
            walk_expr_mut(x, f);
            for a in arms {
                if let Some(g) = &mut a.guard {
                    walk_expr_mut(g, f);
                }
                walk_expr_mut(&mut a.body, f);
            }
        }
        H::Return(x, _) | H::Break(_, x, _) => {
            if let Some(x) = x {
                walk_expr_mut(x, f);
            }
        }
    }
    f(e);
}

#[path = "mono_traits.rs"]
mod traits;

#[path = "mono_dyn.rs"]
pub mod dynobjs;

#[cfg(test)]
#[path = "generics_tests.rs"]
mod tests;

/// A persistent map from a small key (below 2^16; a larger one shares a
/// slot with another, which only counts more) to a count: a 16-way
/// trie, copied along one path on insert, so a child's map shares its
/// parent's (the recursion budget's per-function counts, O(1) per
/// instance).
#[derive(Clone, Default)]
struct PMap(Option<std::rc::Rc<PNode>>);

#[derive(Clone, Default)]
struct PNode {
    kids: [Option<std::rc::Rc<PNode>>; 16],
    val: usize,
}

impl PMap {
    const LEVELS: u32 = 4;

    fn get(&self, key: u32) -> usize {
        let mut n = self.0.as_deref();
        for l in (0..Self::LEVELS).rev() {
            match n {
                Some(x) => n = x.kids[((key >> (4 * l)) & 15) as usize].as_deref(),
                None => return 0,
            }
        }
        n.map_or(0, |x| x.val)
    }

    fn insert(&self, key: u32, val: usize) -> PMap {
        fn go(n: Option<&PNode>, key: u32, level: u32, val: usize) -> std::rc::Rc<PNode> {
            let mut node = n.cloned().unwrap_or_default();
            if level == 0 {
                node.val = val;
            } else {
                let k = ((key >> (4 * (level - 1))) & 15) as usize;
                node.kids[k] = Some(go(node.kids[k].as_deref(), key, level - 1, val));
            }
            std::rc::Rc::new(node)
        }
        PMap(Some(go(self.0.as_deref(), key, Self::LEVELS, val)))
    }
}
