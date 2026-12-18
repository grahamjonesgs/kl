//! The ownership checker (KL_LANGUAGE_PLAN.md §9.3–9.5), on a control flow
//! graph built from each function's typed tree.
//!
//! The graph's blocks hold events: moves of owners, reads and writes of
//! places, views created (`Borrow`) and copied, and their uses. A forward
//! dataflow over it finds the paths that may have been moved (or freed) at
//! each point, so a use of one is an error.


// Evaluation order: what this graph assumes against what lower.rs emits
// (checked 2026-11-23). A mismatch is a hole: the checker would tie a use
// to a value, or a point in time, the code doesn't.
//
// | Kind | Checker | Code | Same? |
// |---|---|---|---|
// | `let x = e` | e, then x holds it | e, store | yes |
// | `p = e`, `p op= e` | e, then the place (its indexes), write | e (copied first unless p is a local), place, store | yes |
// | `defer s` | s at every way out, innermost first, after the block's/return's/break's value | the same; the value is copied or stored first | yes |
// | scalar read (local, global, `*p` of a scalar, field) | at evaluation | loaded at evaluation | yes |
// | slice/str variable as an operand | its value taken at evaluation (a temporary) | its header read where it is used: at once for a call argument, a literal's field, `let`, `return`/`break` (before defers), `print`, `free`, `.len`; `==` copies it first when the right side runs code; `for` at the loop's start; an index or slice, below | yes |
// | `b[i]`, `&b[i]`, `b[a..b]`, any base `b` (a variable, a block, a field, through a pointer, an owner) | base first: its value or place, then the index or bounds, the base held (or its value's loans live) while they run | base first: pointers on the way loaded, then a slice's/str's/[dyn]'s/String's header (before an index or bound that runs code; when they run none, the order can't matter), then the index or bounds, then the element | yes, since the lowering change of the third review (it read the header after the index or bounds, so `{ v }[{ v = b; 0 }..]` sliced the new value; the checker had a special case for a bare variable only, now gone) |
// | a fixed array indexed or sliced | its place, held while the index runs | its address first, the element read after the index | yes (the hold stops any write to the array meanwhile) |
// | `a == b` | a (held, or its value taken), b, then both read | a (copied if b runs code), b, compare | yes |
// | call `f(a, b)` | callee, each argument in order, then the call's accesses | callee, each argument copied in order, call | yes |
// | `append(&xs, v...)` | target, values (String values lent until the append), write | target, values (aggregates copied; a String's length now, its bytes at the append) | yes (the loan covers the bytes) |
// | `take`, `swap`, `clone`, `free`, `panic` | operands in order, then the effect | the same | yes |
// | struct/array/variant literal | fields in order, each moved or read | each evaluated and stored in order | yes |
// | `&&`, `||`, `if`, `match`, loops | branches | branches | yes |
// | `for x in xs` over a `[dyn]`/String | a view for the whole loop | data pointer read again each pass, length at the start | yes (the view stops any write) |
// | `match` | place (tag read), held from there until the arm taken has bound its values when any arm has a guard; per arm: bindings (views through the hold), guard, the hold's end, moves, body | tag once; bindings at each arm's start, from the place itself | yes (it bound later arms from a copy made before every guard, while the checker held the place only through a guard whose own arm moved: a guard could change the place, and by-address bindings pointed into the copy; the copy is gone, and every guard is held) |
// | `return e` | e, defers, then e's view used | e stored, defers, ret | yes |
//
// Value or storage: an aggregate's value in lower.rs is an address, either
// a fresh temporary's or a place's own storage. Storage can change before a
// late reader reads it, so the checker must take such a value for that
// place (borrowed, and held until read), or the lowering must copy it
// (checked 2026-11-23).
//
// | Value | Code gives | Checker takes it for | Same? |
// |---|---|---|---|
// | a local, global, field, element, `*p` | the place's storage | the place: read, moved or borrowed where it is evaluated; the late readers (`for`, a String `append`ed, an index or slice, `==`) borrow or hold it, or the code copies it at once (call arguments, literals, `let`, `return`) | yes |
// | `{ e }`, `unsafe { e }` with a place as `e` | was: that place's storage | a temporary (`e` moved or read into it) | NO, fixed: the code copies it into a temporary |
// | a block with deferred statements, `critical { e }` | a copy, made before the deferred statements | a temporary | yes |
// | `if`, `match`, a `loop`'s `break` value | stored into the expression's own slot | a temporary | yes |
// | a call's result, a literal, a slice, `take`, `clone`, `null`, `[]` | a fresh temporary | a temporary | yes |
// | an implicit borrow of a box or `box []` (`Retype`) | the owner place's storage (a `box []`'s header) | a view of that place, live until used | yes |
// | `return e` | stored into the result before the deferred statements | its view used after them | yes |
// | `for x in seq` | a place's storage (re-read each pass for a `[dyn]`/String), or a temporary; a fixed array is copied first | a view of the place for the whole loop, or of the temporary; a fixed array's elements are read (the loop variable is a copy, so nothing views the copy) | yes |
// | what `match` matches | the place's storage (a temporary is copied when an arm has a guard and binds: nothing else can reach it) | the place, held while guards run; a temporary's values move out | yes (was: a copy of a place too, which by-address bindings pointed into) |
// | other copies the code makes: an assigned value before the place is worked out, `==`'s left side, `append`'s values, call arguments, `take`'s value, a `shared` variable's value | copies | values, taken (moved, read or held) where they are evaluated | yes |
//
// The other kind of mismatch, value identity: a variable's value taken for
// an operand is its own view; a loan the variable gets afterwards (from a
// later operand) is not the operand's (loans.rs `conflicts`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::diag::{Diag, Diags, Span};
use crate::types::TraitId;
use crate::hir::{self, ExprKind as H, Func, LocalId, Pat, Program, Stmt};
use crate::types::{owns, view_like, view_writes, Type, View};

/// Is function `f` active (milestone LT2x, plan §38.36.1, X5, LD577,
/// LD578, LD588)? T1: its own body has a coercion the checker recorded;
/// T2: its signature writes a `+ 'a` object bound; T3: it calls a function
/// that does; T4: own.rs judges one of its str holders dynamic. Each is a
/// form main refuses, so no function of a program main compiles is.
fn active_fn(prog: &Program, f: &Func, info: &crate::own::HolderInfo) -> bool {
    if !info.dynamic.is_empty() || !info.dyn_exprs.is_empty() {
        return true;
    }
    if !prog.admitted.lt2x(&prog.funcs) {
        return false;
    }
    if prog.regions_of(f).is_some_and(|r| r.any_obj()) {
        return true;
    }
    let mut any = false;
    crate::own::walk_block(
        &f.body,
        &mut |e| match &e.kind {
            H::Unsize(x) if prog.admitted.boxed_views.contains(&(x.span.lo, x.span.hi)) => any = true,
            H::Call(g, ..) if prog.funcs.get(*g).is_some_and(|g| prog.regions_of(g).is_some_and(|r| r.any_obj())) => any = true,
            _ => {}
        },
        &mut |_| {},
    );
    any
}

/// Is `f` klc's `truncate` or `rotate_in` (lib/slice.kl), whose bodies
/// only move or drop elements within the `[dyn]` they are given (milestone
/// LT2x, LD585: the one exception to the place rule; lt2x_tests pins
/// their bodies)?
fn lib_moves_only(prog: &Program, f: usize) -> bool {
    let n = &prog.funcs[f].name;
    n == "$slice.truncate" || n == "$slice.rotate_in"
}

/// "`keep`'s parameter `b`", or by its number where the callee has no
/// names (a function value, a trait method through `dyn`: the fix round's
/// NIT).
fn param_text(name: &str, pname: &str, i: usize) -> String {
    let who = if name.starts_with("the ") { name.to_string() } else { format!("`{name}`") };
    if pname.is_empty() { format!("{who}'s parameter {}", i + 1) } else { format!("{who}'s parameter `{pname}`") }
}

/// Is `e` reached through raw memory: a raw slice or pointer, or a place
/// through a raw pointer's deref or a raw slice's element (milestone LT2x,
/// fix round 3)?
fn through_raw(e: &hir::Expr) -> bool {
    match &e.kind {
        _ if matches!(e.ty, Type::Slice(_, View::Raw) | Type::Ptr(_, View::Raw)) => true,
        H::Deref(x) | H::Index(x, _) | H::Slice(x, ..) | H::Field(x, _) | H::Temp(x, _) | H::MoveOut(x) | H::Retype(x) => through_raw(x),
        _ => false,
    }
}

/// A view-typed expression that is provably static, a literal (milestone
/// LT2x, LD587's invariant): no other loan-free view is trusted in an
/// active function.
fn static_view(e: &hir::Expr) -> bool {
    matches!(e.kind, H::Str(_) | H::Null | H::EmptyGrowable | H::FuncRef(..) | H::Int(_) | H::Float(_) | H::Bool(_) | H::AssocConst(..) | H::LayoutOf(..) | H::RegRead(_) | H::IrqDisable)
}

pub fn confine_diag_pub(span: Span, head: &str, what: Option<&str>) -> Diag {
    confine_diag(span, head, what)
}

/// Is function `id` active (milestone LT2x; the unit tests ask)?
#[cfg(test)]
pub fn active_of(prog: &Program, id: usize) -> bool {
    let f = &prog.funcs[id];
    let info = crate::own::holder_info(prog, f, &|| id, false);
    active_fn(prog, f, &info)
}

/// Is `f` active by T1–T3 (own.rs asks, milestone LT2x, LD587)?
pub fn active_basic(prog: &Program, f: &Func) -> bool {
    active_fn(prog, f, &Default::default())
}

/// X7's error (milestone LT2x, LD568): `head`, and the loan's path when
/// borrow.rs knows it.
fn confine_diag(span: Span, head: &str, what: Option<&str>) -> Diag {
    let msg = match what {
        Some(w) => format!("{head}: it holds {w}"),
        None => format!("{head}: it holds strs that aren't static"),
    };
    Diag::error(span, msg).note(
        None,
        "a `box dyn` whose bound is inferred or written `+ 'a`, and a `[dyn]str` or `[N]str` of strs that aren't static, hold views their type doesn't show: klc follows them only in their function, where they may be moved to a local, read, called through, lent as a `*dyn`, and passed or returned where a signature writes `+ 'a` (plan §38.36)",
    )
}

pub fn check(prog: &Program, diags: &mut Diags) -> Vec<(usize, crate::drops::FnDrops)> {
    let all: Vec<usize> = (0..prog.funcs.len()).collect();
    let classes = held_classes(prog);
    // (Hidden, self-hosting SH5a0: `--sh5`'s records and pass ranges.)
    crate::dump_hir::sh5::classes(&classes);
    #[cfg(debug_assertions)]
    elision_agrees(prog);
    let n0 = diags.list.len();
    let (plans, xpart, flowing) = check_with(prog, &all, diags, &classes, &Xpart::new(), &BTreeSet::new());
    crate::dump_hir::sh5::pass("borrow", n0, diags.list.len());
    crate::dump_hir::sh5::final_sets(&xpart, &flowing);
    crate::own::forget_holders();
    // (The function values outside bodies, milestone LT1x's fix round 1:
    // B0, B1; milestone LT1+'s flowing functions, LD533.)
    let n0 = diags.list.len();
    held_value_gates(prog, &xpart, &flowing, diags);
    crate::dump_hir::sh5::pass("held_value_gates", n0, diags.list.len());
    LAST_FLOWING.with(|c| *c.borrow_mut() = Some(flowing));
    let n0 = diags.list.len();
    view_items(prog, diags, &classes);
    crate::dump_hir::sh5::pass("view_items", n0, diags.list.len());
    LAST_CLASSES.with(|c| *c.borrow_mut() = Some(classes));
    LAST_XPART.with(|c| *c.borrow_mut() = Some(xpart));
    plans
}

/// An `impl` whose associated type is a view (milestone V-b, plan §37.9.1,
/// VB15, VB37): each of its methods returning a view returns only what its
/// view parameter's view struct holds (held copy or child), or static
/// views (no view parameter). Else an item could view the iterator itself,
/// and change when it advances (Rust has no lending iterators either).
fn view_items(prog: &Program, diags: &mut Diags, classes: &Classes) {
    let d = prog.defs();
    if !prog.traits.impls.iter().any(|i| i.assoc.iter().any(|t| view_like(t, &d))) {
        return;
    }
    for im in &prog.traits.impls {
        let Some(a) = im.assoc.iter().position(|t| view_like(t, &d)) else { continue };
        let Some(td) = prog.traits.defs.get(im.trait_.0) else { continue };
        let an = td.assoc.get(a).map_or("Item".to_string(), |x| x.name.clone());
        let shown = crate::jlib::shown_j(&crate::types::TypeDisplay { ty: &im.ty, defs: d }.to_string());
        for &fid in im.methods.iter().flatten() {
            let f = &prog.funcs[fid];
            if f.bodiless() || !view_like(&f.ret, &d) || prog.sources_of(f).is_empty() {
                continue;
            }
            // (A method taking the struct by value, `self: Self`: its result
            // views what the struct held, never the iterator, which is
            // gone: Vbf-17, the fix verification's b24.)
            if prog.sources_of(f).iter().all(|&k| !matches!(f.locals[f.params[k]].ty, Type::Ptr(..))) {
                continue;
            }
            if matches!(classes.get(&fid), Some((HeldClass::Copy | HeldClass::Child, _))) {
                continue;
            }
            let full = prog.msg_name(fid);
            let name = full.rsplit(['.', ':']).next().unwrap_or(&full).to_string();
            let span = f.body.tail.as_ref().map_or(f.span, |t| t.span);
            diags.push(
                Diag::error(span, format!("`{shown}`'s `{an}` is a view, but `{name}` returns a view of the iterator itself"))
                    .note(None, "an iterator's items may view what it holds (a slice, a str), never its own fields: the next call would change what the item views")
                    .help(format!("give out a copy (`type {an} = i64`), or an index")),
            );
        }
    }
}

/// `check` of the functions `ids` only (milestone U: the instances); with
/// what drops.rs decided for each (milestone A).
pub fn check_funcs(prog: &Program, ids: &[usize], diags: &mut Diags) -> Vec<(usize, crate::drops::FnDrops)> {
    // The held results' classes (milestone V-b, plan §37.4.3), before any
    // function is checked: its callers' checks use them.
    let classes = held_classes(prog);
    // (Hidden, self-hosting SH5a0.)
    crate::dump_hir::sh5::classes(&classes);
    // (Milestone LT1x, R5, LD163: the last whole-program check's xpart
    // functions, and every instance whose template is one.)
    let last = LAST_XPART.with(|c| c.borrow().clone()).unwrap_or_default();
    let mut seed = last.clone();
    for &i in ids {
        if let Some((t, _)) = &prog.funcs[i].inst
            && let Some(w) = last.get(t)
        {
            seed.insert(i, *w);
        }
    }
    // (Milestone LT1+, LD522: an instance flows if its template does.)
    let lastf = LAST_FLOWING.with(|c| c.borrow().clone()).unwrap_or_default();
    let mut seedf = lastf.clone();
    for &i in ids {
        if let Some((t, _)) = &prog.funcs[i].inst
            && lastf.contains(t)
        {
            seedf.insert(i);
        }
    }
    let (out, x, fl) = check_with(prog, ids, diags, &classes, &seed, &seedf);
    crate::dump_hir::sh5::final_sets(&x, &fl);
    crate::own::forget_holders();
    out
}

/// One function's check (`check_with`): its diagnostics, its drops'
/// plan, and whether it stores across a parameter's parts (milestone
/// LT1x, R1).
fn check_one(prog: &Program, id: usize, classes: &Classes, xpart: &BTreeSet<usize>, flowing: &BTreeSet<usize>) -> (Vec<Diag>, crate::drops::FnDrops, bool, bool) {
    // (Milestone LT1+, LD720 as LT1p-c7 scoped it: `Defs::f8` is on only
    // in a function where an F8 view may be.)
    prog.with_f8(id, || check_one_in(prog, id, classes, xpart, flowing))
}

fn check_one_in(prog: &Program, id: usize, classes: &Classes, xpart: &BTreeSet<usize>, flowing: &BTreeSet<usize>) -> (Vec<Diag>, crate::drops::FnDrops, bool, bool) {
    let mut out: Vec<Diag> = Vec::new();
    let f = &prog.funcs[id];
    let cfg = Builder::build(prog, id, classes, xpart, flowing);
    // (Hidden, self-hosting SH5a0.)
    crate::dump_hir::sh5::cfg(prog, id, &cfg, xpart, flowing);
    out.extend(cfg.errors.iter().cloned());
    Moves::new(prog, f, &cfg).run(&mut out);
    // The drops (milestone A), before the loans: a drop that drops
    // nothing calls no `Drop`.
    let fd = crate::drops::analyse(prog, f, &cfg);
    let mut loans = crate::loans::Loans::new(prog, f, &cfg).with_drops(fd.live());
    loans.run(&mut out);
    let cross = loans.cross();
    let flows = loans.flows();
    escape_warnings(prog, f, &fd, &mut out);
    // (U's warning for `free` of a box of a `T`, milestone U, D23: the
    // only one left of D23's, AD19.)
    overwrites(&cfg, &rpo(&cfg), &mut out);
    crate::dump_hir::sh5::fn_diags(id, &out);
    (out, fd, cross, flows)
}

/// `check_funcs` with the held results' classes computed; with the
/// functions known to store across parts (milestone LT1x, R5: none for a
/// whole program, the inherited ones for mono's recheck), and returning
/// the xpart functions found.
fn check_with(prog: &Program, ids: &[usize], diags: &mut Diags, classes: &Classes, seed: &Xpart, seedf: &BTreeSet<usize>) -> (Vec<(usize, crate::drops::FnDrops)>, Xpart, BTreeSet<usize>) {
    // A C function (`extern fn`) has no body to check; calls of it are
    // checked as calls of a Kl function with its signature.
    // (Milestone LT1x, R5, LD156: pass 1, with no xpart function.)
    let none = BTreeSet::new();
    let mut per: Vec<(usize, Vec<Diag>, crate::drops::FnDrops)> = Vec::new();
    let mut local: BTreeSet<usize> = BTreeSet::new();
    // (Milestone LT1+, F3: the functions found to flow; an instance of a
    // flowing template is one already, LD522.)
    let mut flowing: BTreeSet<usize> = seedf.clone();
    let mut fresh: BTreeSet<usize> = seedf.clone();
    crate::dump_hir::sh5::cfg_at("pass1");
    for &id in ids.iter().filter(|&&i| !prog.funcs[i].bodiless()) {
        let (ds, fd, cross, flows) = check_one(prog, id, classes, &none, &none);
        if cross {
            local.insert(id);
        }
        if flows && flowing.insert(id) {
            fresh.insert(id);
        }
        per.push((id, ds, fd));
    }
    #[cfg(test)]
    local.extend(test_seed(prog));
    let mut xpart: Xpart = seed.clone();
    for &i in &local {
        xpart.insert(i, None);
    }
    let mut gates = Vec::new();
    let mut set: BTreeSet<usize> = xpart.keys().copied().collect();
    if !xpart.is_empty() {
        // R2: the least set closed under direct calls (each with a callee
        // it reaches xpart code through, for the messages).
        let calls: BTreeMap<usize, BTreeSet<usize>> = ids.iter().filter(|&&i| !prog.funcs[i].bodiless()).map(|&i| (i, direct_callees(prog, i))).collect();
        loop {
            let more: Vec<(usize, usize)> = calls.iter().filter(|(i, _)| !xpart.contains_key(i)).filter_map(|(i, cs)| cs.iter().find(|g| xpart.contains_key(g)).map(|g| (*i, *g))).collect();
            if more.is_empty() {
                break;
            }
            for (i, g) in more {
                xpart.insert(i, Some(g));
            }
        }
        set = xpart.keys().copied().collect();
        // R3: only direct calls in plain functions reach an xpart function.
        gates = xpart_gates(prog, ids, &xpart);
        // Pass 2: the functions calling an xpart function, again, with the
        // merges; their diagnostics and drops' plans replace pass 1's.
        crate::dump_hir::sh5::cfg_at("pass2");
        for (id, ds, fd) in per.iter_mut() {
            if calls.get(id).is_some_and(|cs| cs.iter().any(|g| xpart.contains_key(g))) {
                let (ds2, fd2, cross2, flows2) = check_one(prog, *id, classes, &set, &flowing);
                if flows2 && flowing.insert(*id) {
                    fresh.insert(*id);
                }
                // (LD156: a merge drops records only, which R1 doesn't read.)
                debug_assert!(!cross2 || local.contains(id) || seed.contains_key(id), "LT1x: pass 2 found a cross-part store pass 1 didn't");
                #[cfg(test)]
                XPART_TRACE.with(|t| t.borrow_mut().push(("pass 2".to_string(), [prog.funcs[*id].name.clone()].into_iter().collect())));
                *ds = ds2;
                *fd = fd2;
            }
        }
    }
    #[cfg(test)]
    XPART_TRACE.with(|t| t.borrow_mut().push(("xpart".to_string(), xpart.keys().map(|&i| prog.funcs[i].name.clone()).collect())));
    // Milestone LT1+ (plan §38.35 F3, LD506): the direct callers of the
    // functions found to flow, checked again with `Ev::Flow` at those
    // calls, until no more is found to flow.
    if !fresh.is_empty() {
        let calls: BTreeMap<usize, BTreeSet<usize>> = ids.iter().filter(|&&i| !prog.funcs[i].bodiless()).map(|&i| (i, direct_callees(prog, i))).collect();
        crate::dump_hir::sh5::cfg_at("flow");
        while !fresh.is_empty() {
            let now = std::mem::take(&mut fresh);
            for (id, ds, fd) in per.iter_mut() {
                if calls.get(id).is_some_and(|cs| cs.iter().any(|g| now.contains(g))) {
                    let (ds2, fd2, _, flows2) = check_one(prog, *id, classes, &set, &flowing);
                    if flows2 && flowing.insert(*id) {
                        fresh.insert(*id);
                    }
                    #[cfg(test)]
                    FLOWING_TRACE.with(|t| t.borrow_mut().push(("flow pass".to_string(), [prog.funcs[*id].name.clone()].into_iter().collect())));
                    *ds = ds2;
                    *fd = fd2;
                }
            }
        }
        // F6 (LD533): only direct calls reach a flowing function, checked
        // against the final set.
        gates.extend(flowing_gates(prog, ids, &flowing));
    }
    #[cfg(test)]
    FLOWING_TRACE.with(|t| t.borrow_mut().push(("flowing".to_string(), flowing.iter().map(|&i| prog.funcs[i].name.clone()).collect())));
    let mut out: Vec<Diag> = Vec::new();
    let mut plans = Vec::new();
    for (id, ds, fd) in per {
        out.extend(ds);
        plans.push((id, fd));
    }
    out.extend(gates);
    // A deferred statement is in the graph once for each way out of its
    // block: report each problem once.
    let mut seen: Vec<(u32, String)> = Vec::new();
    for d in out {
        if !seen.contains(&(d.span.lo, d.msg.clone())) {
            seen.push((d.span.lo, d.msg.clone()));
            diags.push(d);
        }
    }
    (plans, xpart, flowing)
}

/// F6 (milestone LT1+, plan §38.35, LD533): a flowing function can't be a
/// function value in any body (a closure's, an instance's included); a
/// global's or constant's value is `held_value_gates`'.
fn flowing_gates(prog: &Program, ids: &[usize], flowing: &BTreeSet<usize>) -> Vec<Diag> {
    let mut out = Vec::new();
    for &id in ids.iter().filter(|&&i| !prog.funcs[i].bodiless()) {
        crate::own::walk_block(
            &prog.funcs[id].body,
            &mut |e| {
                if let H::FuncRef(g, _) = &e.kind
                    && flowing.contains(g)
                {
                    out.push(flowing_value(prog, *g, e.span, "a function value"));
                }
            },
            &mut |_| {},
        );
    }
    out
}

/// F6's error (milestone LT1+).
fn flowing_value(prog: &Program, g: usize, span: Span, what: &str) -> Diag {
    let name = prog.msg_name(g);
    Diag::error(span, format!("`{name}` can't be {what}: it stores views into what its parameter points to, which a function type can't say; call it directly"))
        .note(None, "a call of a function that stores into its parameters' targets is followed by its callers (plan §38.35, F4); a call through a function value can't be")
}

/// The functions function `i`'s body calls directly (milestone LT1x, R2):
/// each `H::Call`'s callee, an `impl`'s own function where `vs_impl_fn`
/// finds it.
fn direct_callees(prog: &Program, i: usize) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    crate::own::walk_block(
        &prog.funcs[i].body,
        &mut |e| {
            if let H::Call(g, targs, _, _) = &e.kind {
                out.insert(prog.vs_impl_fn(*g, targs).unwrap_or(*g));
            }
        },
        &mut |_| {},
    );
    out
}

/// The functions that store across their parameters' parts (milestone
/// LT1x, R2), each with None when it does so itself (R1), or a callee it
/// reaches such a function through.
pub type Xpart = BTreeMap<usize, Option<usize>>;

/// What an xpart function does, for messages: "stores into one of its
/// parameter's parts from another", or "calls `Lexer.peek`, which stores
/// into one of its parameter's parts from another" (the fix round's
/// MINOR 3: a function xpart by R2 alone may have no parameter).
pub fn xpart_what(prog: &Program, xpart: &Xpart, g: usize) -> String {
    let mut chain: Vec<usize> = Vec::new();
    let mut at = g;
    while let Some(Some(w)) = xpart.get(&at) {
        // (To the chain's end, milestone LT3b, M4, LD466: it is acyclic,
        // each witness was in `xpart` before its caller; the guard stays.)
        if chain.contains(w) {
            break;
        }
        chain.push(*w);
        at = *w;
    }
    match chain.last() {
        Some(&end) if end != g => format!("calls `{}`, which stores into one of its parameter's parts from another", prog.msg_name(end)),
        _ => "stores into one of its parameter's parts from another".to_string(),
    }
}

/// Every expression the program holds outside function bodies (milestone
/// LT1x's fix round 1, B0, B1): the globals' initializers and the
/// associated constants' values (a trait's default ones included), each
/// with its every subexpression. A function value written there is made
/// without any body's check seeing it.
fn held_exprs<'p>(prog: &'p Program, f: &mut dyn FnMut(&'p hir::Expr)) {
    for g in prog.globals.iter().filter(|g| !g.extern_) {
        crate::own::walk_expr(&g.init, f, &mut |_| {});
    }
    for v in prog.assoc_values.iter().flatten() {
        crate::own::walk_expr(v, f, &mut |_| {});
    }
}

/// The function-value gates for what no body's check sees (milestone
/// LT1x's fix round 1): a function with a `'static` parameter (LD36, B0)
/// or an xpart one (R3, B1) can't be a global's or a constant's value. In
/// a body, `Builder` (LD36) and `xpart_gates` (R3) refuse them.
fn held_value_gates(prog: &Program, xpart: &Xpart, flowing: &BTreeSet<usize>, diags: &mut Diags) {
    let mut out: Vec<Diag> = Vec::new();
    held_exprs(prog, &mut |e| {
        if let H::FuncRef(g, _) = &e.kind {
            // (A closure is "this closure", milestone LT3b, M5, LD467.)
            let name = if prog.closure_shown(*g).is_some() { "this closure".to_string() } else { format!("`{}`", prog.msg_name(*g)) };
            // (Milestone LT2x, LD561: a written `+ 'a` object bound.)
            if prog.regions_of(&prog.funcs[*g]).is_some_and(|r| r.any_obj()) {
                out.push(Diag::error(e.span, format!("{name} has a `box dyn` written `+ 'a` in its signature, which a function type can't say: it can't be a global's or a constant's value")));
            }
            if prog.regions_of(&prog.funcs[*g]).is_some_and(|r| r.any_static()) {
                out.push(
                    Diag::error(e.span, format!("{name} has a `'static` parameter, which a function type can't say: it can't be a global's or a constant's value"))
                        .note(None, "a function value's type (`fn(str)`) has no lifetimes, so a call through it couldn't check that the argument lives as long as the program"),
                );
            }
            if xpart.contains_key(g) {
                out.push(Diag::error(e.span, format!("{name} can't be a global's or a constant's value: it {}, which a function type can't say", xpart_what(prog, xpart, *g))).note(None, XPART_NOT_YET));
            } else if flowing.contains(g) {
                out.push(flowing_value(prog, *g, e.span, "a global's or a constant's value"));
            }
        }
    });
    for d in out {
        diags.push(d);
    }
}

/// R3's note (milestone LT1x).
const XPART_NOT_YET: &str = "a function's callers forget what they knew of what they lend it when it moves views between its parameter's parts; a call they can't see (through `dyn`, a trait's bound, a function value, a drop or C) can't do that";

/// R3 (milestone LT1x, plan §38.28, LD152): an xpart function is reached
/// only by a direct call in a plain function, whose caller can merge. Its
/// value, and a call of it in a closure's body, a trait's method (an
/// `impl`'s, `Drop`'s, a provided body) or an `export fn`, are errors:
/// what calls those can't see what they call. (A function value outside
/// any body: `held_value_gates`.)
fn xpart_gates(prog: &Program, ids: &[usize], xpart: &Xpart) -> Vec<Diag> {
    let mut out = Vec::new();
    let d = prog.defs();
    for &id in ids.iter().filter(|&&i| !prog.funcs[i].bodiless()) {
        let f = &prog.funcs[id];
        let full = prog.msg_name(id);
        let short = full.rsplit(['.', ':']).next().unwrap_or(&full).to_string();
        let trait_name = |t: TraitId| prog.traits.defs.get(t.0).map_or_else(|| "a trait".to_string(), |td| td.name.clone());
        let base = f.inst.as_ref().map_or(id, |(g, _)| *g);
        let kind: Option<String> = if prog.closure_shown(id).is_some() {
            Some("a closure".to_string())
        } else if let Some((t, _)) = crate::types::trait_method_of(base, &d) {
            Some(format!("`{short}` is `{}`'s provided method:", trait_name(t)))
        } else if prog.is_trait_method(id) {
            let decl = f.trait_decl.or(prog.funcs[base].trait_decl);
            let t = decl.and_then(|g| crate::types::trait_method_of(g, &d)).map(|(t, _)| t);
            Some(match t {
                Some(t) => {
                    let n = trait_name(t);
                    let a = if n.rsplit('.').next().unwrap_or(&n).starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" };
                    format!("`{short}` is {a} `{n}` method:")
                }
                None => format!("`{short}` is a trait's method:"),
            })
        } else if matches!(f.abi, crate::ast::FnAbi::Export(_)) {
            Some(format!("`{short}` is an exported function:"))
        } else {
            None
        };
        crate::own::walk_block(
            &f.body,
            &mut |e| match &e.kind {
                H::FuncRef(g, _) if xpart.contains_key(g) => {
                    let name = prog.msg_name(*g);
                    out.push(Diag::error(e.span, format!("`{name}` can't be a function value: it {}, which a function type can't say; call it directly", xpart_what(prog, xpart, *g))).note(None, XPART_NOT_YET));
                }
                H::Call(g, targs, _, _) if kind.is_some() && xpart.contains_key(&prog.vs_impl_fn(*g, targs).unwrap_or(*g)) => {
                    let g = prog.vs_impl_fn(*g, targs).unwrap_or(*g);
                    let name = prog.msg_name(g);
                    let who = kind.as_deref().unwrap_or_default();
                    let head = if who == "a closure" { format!("a closure can't call `{name}`") } else { format!("{who} it can't call `{name}`") };
                    out.push(
                        Diag::error(e.span, format!("{head}, which {} (not yet)", xpart_what(prog, xpart, g)))
                            .note(None, XPART_NOT_YET)
                            .help("call it from a plain function (not a closure, a trait's method or an `export fn`)"),
                    );
                }
                _ => {}
            },
            &mut |_| {},
        );
    }
    out
}

#[cfg(test)]
thread_local! {
    /// Unit tests (milestone LT1x-a): function names taken to store across
    /// parts, as R1 would find (the seeding hook, plan §38.28.7).
    pub static TEST_XPART: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    /// Unit tests (milestone LT1x): each `check_with`'s xpart functions
    /// (`("xpart", names)`), and each function pass 2 rechecks (`("pass
    /// 2", name)`), in order.
    pub static XPART_TRACE: std::cell::RefCell<Vec<(String, BTreeSet<String>)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Unit tests (milestone LT1+, F3): each function a flow pass rechecks
    /// (`("flow pass", name)`), and each `check_with`'s flowing set
    /// (`("flowing", names)`), in order.
    pub static FLOWING_TRACE: std::cell::RefCell<Vec<(String, BTreeSet<String>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The seeded functions (by name, or an `impl`'s method by `::name`).
#[cfg(test)]
fn test_seed(prog: &Program) -> Vec<usize> {
    TEST_XPART.with(|t| {
        let t = t.borrow();
        (0..prog.funcs.len()).filter(|&i| prog.funcs[i].inst.is_none() && t.iter().any(|n| prog.funcs[i].name == *n || prog.funcs[i].name.ends_with(&format!("::{n}")))).collect()
    })
}

/// Unit tests (milestone LT1x, X6): function `f`'s graph built with these
/// xpart functions, its events as text.
#[cfg(test)]
pub fn cfg_events(prog: &Program, f: usize, xpart: &BTreeSet<usize>) -> Vec<String> {
    let classes = last_classes(prog);
    let cfg = prog.with_f8(f, || Builder::build(prog, f, &classes, xpart, &BTreeSet::new()));
    cfg.blocks.iter().flat_map(|b| b.evs.iter().map(|e| format!("{e:?}")).chain([format!("-> {:?}", b.succ)])).collect()
}

/// Unit tests (milestone LT1b-2, R1): function `f`'s parameter named `p`,
/// split: its placeholders and seeded records (`Loans::split_seed`).
#[cfg(test)]
#[allow(clippy::type_complexity)]
pub fn split_seed(prog: &Program, f: usize, p: &str) -> Option<(Vec<(u8, bool)>, Vec<(Vec<u32>, Vec<u8>)>)> {
    let classes = last_classes(prog);
    let func = &prog.funcs[f];
    prog.with_f8(f, || {
        let cfg = Builder::build(prog, f, &classes, &BTreeSet::new(), &BTreeSet::new());
        let id = func.params.iter().copied().find(|&q| func.locals[q].name == p)?;
        crate::loans::Loans::new(prog, func, &cfg).split_seed(id)
    })
}

/// A held result's class (milestone V-b, plan §37.4.3, VB28), weakest
/// first: what the caller gives the result of a function whose one view
/// parameter's target is a view struct.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeldClass {
    /// Main's rule: a view made through the argument.
    Place,
    /// A view made through the argument's held loans.
    Child,
    /// A copy of the argument's held loans (at the part).
    Copy,
}

/// Each function's held result (milestone V-b, plan §37.4.3, VB28, VB48):
/// its class and part (None: ⊤, it returns no view), for the functions
/// whose one view parameter the result may view has a view struct as its
/// target and whose result is a view.
pub type Classes = HashMap<usize, (HeldClass, Option<(Vec<u32>, bool)>)>;

/// LD103 (milestone LT1, plan §38.25.4): for every signature with no
/// written lifetime, the elided routing `Regions` gives equals main's,
/// V-b1's and LT-S's: `sources_of`, and E6-pending exactly where
/// `held_classes` judges the function. A debug build's assertion.
#[cfg(debug_assertions)]
fn elision_agrees(prog: &Program) {
    use crate::names::regions::Ret;
    let d = prog.defs();
    for (i, f) in prog.funcs.iter().enumerate() {
        let d = crate::types::Defs { f8: prog.f8_fn(i), ..d };
        let Some(r) = f.regions.as_deref() else { continue };
        if r.by_regions || r.trait_fn || f.inst.is_some() || f.trait_decl.is_some() || r.ret == Ret::NotView {
            continue;
        }
        let srcs = prog.sources_of(f);
        assert_eq!(r.sources(), srcs, "LD103: `{}`'s elided routing differs from sources_of ({:?})", f.name, r);
        let held = matches!(srcs[..], [k] if crate::types::viewed_struct(&f.locals[f.params[k]].ty, &d).is_some());
        assert_eq!(matches!(r.ret, Ret::E6Pending(_)), held, "LD103: `{}`'s E6-pending differs from held_classes' candidates", f.name);
    }
}

/// The functions `held_classes` judges: (function, its view parameter).
fn held_candidates(prog: &Program) -> Vec<usize> {
    let d = prog.defs();
    (0..prog.funcs.len())
        .filter(|&i| {
            let f = &prog.funcs[i];
            // (A signature routed by its lifetimes, milestone LT1, LD102:
            // its E6-pending result, or one routed from one parameter's
            // held lifetimes only, LD20.)
            let one = match prog.regions_of(f) {
                Some(r) => matches!(r.sources()[..], [k] if r.held_only(k)),
                None => true,
            };
            // (Milestone LT1+, LD720: an F8 pointee is a held target only
            // in an F8 function.)
            !f.bodiless() && view_like(&f.ret, &d) && one && matches!(prog.sources_of(f)[..], [k] if crate::types::viewed_struct(&f.locals[f.params[k]].ty, &crate::types::Defs { f8: prog.f8_fn(i), ..d }).is_some())
        })
        .collect()
}

/// The held results' greatest fixpoint (milestone V-b, plan §37.4.3,
/// VB48): every candidate starts at (held copy, ⊤); borrow.rs's loans run
/// on each under the current values (their errors kept, not reported), and
/// one whose returns are weaker is lowered (the class to child, then place;
/// the part to the common start of its returns' parts, never longer than
/// before), until nothing changes. Sound by induction on the call depth.
pub fn held_classes(prog: &Program) -> Classes {
    let cands = held_candidates(prog);
    let mut classes: Classes = cands.iter().map(|&i| (i, (HeldClass::Copy, None))).collect();
    if cands.is_empty() {
        return classes;
    }
    // (Vbf-3: a worklist. The candidates each one calls, directly or by a
    // trait method an `impl` of which is a candidate; a candidate is judged
    // again only when one of those changed. Seeded callees first.)
    let d = prog.defs();
    let is_cand: BTreeSet<usize> = cands.iter().copied().collect();
    let mut callees: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for &i in &cands {
        let mut out = BTreeSet::new();
        crate::own::walk_block(
            &prog.funcs[i].body,
            &mut |e| {
                if let H::Call(g, _, _, _) | H::DynCall(g, _, _, _) | H::FuncRef(g, _) = &e.kind {
                    if is_cand.contains(g) {
                        out.insert(*g);
                    }
                    if let Some((t, mi)) = crate::types::trait_method_of(*g, &d) {
                        for im in prog.traits.impls.iter().filter(|im| im.trait_ == t) {
                            if let Some(Some(h)) = im.methods.get(mi)
                                && is_cand.contains(h)
                            {
                                out.insert(*h);
                            }
                        }
                    }
                }
            },
            &mut |_| {},
        );
        callees.insert(i, out);
    }
    let mut callers: HashMap<usize, Vec<usize>> = HashMap::new();
    for (&i, cs) in &callees {
        for &c in cs {
            callers.entry(c).or_default().push(i);
        }
    }
    // Callees first (a depth-first post-order of the call graph).
    let mut order: Vec<usize> = Vec::new();
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    for &root in &cands {
        let mut stack: Vec<(usize, bool)> = vec![(root, false)];
        while let Some((n, done)) = stack.pop() {
            if done {
                order.push(n);
                continue;
            }
            if !seen.insert(n) {
                continue;
            }
            stack.push((n, true));
            for &c in callees.get(&n).into_iter().flatten() {
                if !seen.contains(&c) {
                    stack.push((c, false));
                }
            }
        }
    }
    let mut work: std::collections::VecDeque<usize> = order.into_iter().collect();
    let mut queued: BTreeSet<usize> = work.iter().copied().collect();
    crate::dump_hir::sh5::cfg_at("classes");
    while let Some(i) = work.pop_front() {
        queued.remove(&i);
        let f = &prog.funcs[i];
        // (Milestone LT1+, LD720: `Defs::f8` only in an F8 function.)
        let (c, p) = prog.with_f8(i, || {
            let cfg = Builder::build(prog, i, &classes, &BTreeSet::new(), &BTreeSet::new());
            crate::dump_hir::sh5::cfg(prog, i, &cfg, &BTreeSet::new(), &BTreeSet::new());
            // (Its one source's held loan, E6/VB28, regions or not: KF7.)
            let k = f.params[prog.sources_of(f)[0]];
            crate::loans::Loans::new(prog, f, &cfg).classify(k)
        });
        let old = classes[&i].clone();
        let class = old.0.min(c);
        let part = match (&old.1, p) {
            (None, p) => p,
            (Some(a), None) => Some(a.clone()),
            (Some((a, ae)), Some((b, be))) => {
                let n = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
                Some((a[..n].to_vec(), *ae && be && n == a.len() && n == b.len()))
            }
        };
        if (class, part.clone()) != old {
            classes.insert(i, (class, part));
            for &k in callers.get(&i).into_iter().flatten() {
                if queued.insert(k) {
                    work.push_back(k);
                }
            }
        }
    }
    classes
}

thread_local! {
    /// The held results' classes of the last whole program `check` judged
    /// (milestone V-b, Vbf-11): computed once a compile, for the editor's
    /// hover too.
    static LAST_CLASSES: std::cell::RefCell<Option<Classes>> = const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// The xpart functions of the last whole program `check` judged
    /// (milestone LT1x, R5, LD163): mono's recheck inherits them.
    static LAST_XPART: std::cell::RefCell<Option<Xpart>> = const { std::cell::RefCell::new(None) };
    /// The flowing functions of the last whole program `check` judged
    /// (milestone LT1+, F3, LD522): mono's recheck inherits them.
    static LAST_FLOWING: std::cell::RefCell<Option<BTreeSet<usize>>> = const { std::cell::RefCell::new(None) };
}

/// The flowing functions `check` found for the program it checked last
/// (milestone LT1+: the editor's hover, T1).
pub fn last_flowing() -> BTreeSet<usize> {
    LAST_FLOWING.with(|c| c.borrow().clone()).unwrap_or_default()
}

/// The xpart functions `check` found for the program it checked last
/// (milestone LT1x: the editor's hover).
pub fn last_xpart() -> Xpart {
    LAST_XPART.with(|c| c.borrow().clone()).unwrap_or_default()
}

/// The classes `check` computed for the program it checked last (or a new
/// computation, if none).
pub fn last_classes(prog: &Program) -> Classes {
    LAST_CLASSES.with(|c| c.borrow().clone()).unwrap_or_else(|| held_classes(prog))
}

/// The view of a view struct a place expression is reached through
/// (milestone V-b, plan §37.4.2): `*x` with `x` a view of a view struct,
/// then fields of view structs (and tuples) by value: `x` and the fields'
/// path. None for any other place (a static struct's field inside is
/// main's).
fn held_path<'e>(e: &'e hir::Expr, d: &crate::types::Defs) -> Option<(&'e hir::Expr, Vec<u32>)> {
    match &e.kind {
        H::Deref(x) if crate::types::viewed_struct(&x.ty, d).is_some() => Some((x, Vec::new())),
        H::Field(b, k) if crate::types::tuple_like(&b.ty, d) && view_like(&b.ty, d) => {
            let (x, mut p) = held_path(b, d)?;
            p.push(*k as u32);
            Some((x, p))
        }
        _ => None,
    }
}

/// A place reached through a view of a rule 4 target with a rule 1 owner
/// on the way (milestone LT-S, rule 4, LD64: `p[0].f` with `p: *[dyn]S`,
/// `w.all[0]`, `v[i]` with `v: []S`): the view, the fields' path to the
/// first owner (the leaf), the place's projections from the view's target
/// down to inside that leaf, and whether a field of an element is below
/// the leaf (`sub`). None where no owner is on the way (V-b1's
/// `held_path`) or the place isn't reached so.
#[allow(clippy::type_complexity)]
fn held_path_lts<'e>(e: &'e hir::Expr, d: &crate::types::Defs) -> Option<(&'e hir::Expr, Vec<u32>, Vec<Proj>, bool)> {
    // (From the place to the view: a field, or an owner's step with its
    // projection; the first owner's is the leaf.)
    let mut steps: Vec<Result<u32, Option<Proj>>> = Vec::new();
    let mut x = e;
    let base = loop {
        match &x.kind {
            H::Field(b, k) if crate::types::tuple_like(&b.ty, d) && view_like(&b.ty, d) => {
                steps.push(Ok(*k as u32));
                x = b;
            }
            H::Index(b, _) if crate::types::lts_owner(&b.ty, d) => {
                steps.push(Err(Some(if matches!(b.ty, Type::Array(..)) { Proj::Index } else { Proj::Deref })));
                x = b;
            }
            H::Deref(b) if matches!(b.ty, Type::Ptr(_, View::Own)) && crate::types::lts_owner(&b.ty, d) => {
                steps.push(Err(Some(Proj::Deref)));
                x = b;
            }
            // A slice of view structs or owners, indexed: its elements.
            H::Index(b, _) if matches!(b.ty, Type::Slice(_, View::Mut | View::Const)) && crate::types::viewed_struct(&b.ty, d).is_some() => {
                steps.push(Err(None));
                break b;
            }
            H::Deref(b) if crate::types::viewed_struct(&b.ty, d).is_some() => break b,
            _ => return None,
        }
    };
    steps.reverse();
    let first = steps.iter().position(|s| s.is_err())?;
    let path: Vec<u32> = steps[..first].iter().map(|s| *s.as_ref().unwrap()).collect();
    let mut projs = field_projs(&path);
    if let Err(Some(pr)) = steps[first] {
        projs.push(pr);
    }
    let sub = steps[first..].iter().any(|s| s.is_ok());
    Some((&**base, path, projs, sub))
}

/// Does a value of type `t` hold, at any depth through tuples, `Option`s
/// and `Result`s, a view struct or enum holding a writable view (milestone
/// V-b, VB54)?
fn writable_vs(t: &Type, d: &crate::types::Defs) -> bool {
    match t {
        _ if crate::types::view_struct(t, d) => crate::types::holds_writable(t, d),
        Type::Struct(id) if d.structs[*id].tuple => d.structs[*id].fields.iter().any(|(_, f)| writable_vs(f, d)),
        Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| writable_vs(a, d))),
        // (A fixed array of them: LTSfu9, LD306, the re-verification's
        // MAJOR 2.)
        Type::Array(e, _) => writable_vs(e, d),
        _ => false,
    }
}

/// Fields' projections for a part's path of fields.
fn field_projs(path: &[u32]) -> Vec<Proj> {
    path.iter().map(|k| Proj::Field(*k)).collect()
}

// ---- the graph ---------------------------------------------------------------

/// A variable that holds a view: a view-typed local, or a temporary.
pub type Var = usize;
type BlockId = usize;

/// Where a place starts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Root {
    Local(LocalId),
    Global(usize),
    /// A temporary value, by the site that makes it.
    Temp(u32),
    /// What the view parameter (a local) points to.
    Param(LocalId),
    /// What the views held by what the view parameter points to view
    /// (milestone V-b, plan §37.4.2, VB4): a view of a view struct's
    /// `H_p`, one level (what a held view struct holds in turn shares it,
    /// told apart by TH's parts). Milestone LT1b-2 (plan §38.30.3 R1,
    /// LD252): a split parameter's has one per lifetime, by the
    /// declaration's index, with disjoint roots; every other's is `0`.
    Held(LocalId, u8),
}

/// A step from a place to a part of it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Proj {
    Field(u32),
    /// Any element of a fixed array (all elements are one path).
    Index,
    /// What an owner holds: a box's value, the elements of a `box []`, a
    /// `[dyn]` array or a String.
    Deref,
    /// A value (the second number) of a tagged union's variant (the first).
    Payload(u32, u32),
    /// Any field of a union (milestone Q2): its fields share their bytes,
    /// so they are all one place, and nothing inside one is a place of its
    /// own (a path ends here: further steps are left out).
    Union,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Path {
    pub root: Root,
    pub proj: Vec<Proj>,
}

impl Path {
    /// Is `self` a prefix of `other` (or the same)?
    pub fn prefix_of(&self, other: &Path) -> bool {
        self.root == other.root && other.proj.starts_with(&self.proj)
    }
}

/// A place: a path, or a path reached through a view (the view's loans say
/// where it is), or memory the checker doesn't follow (raw pointers).
#[derive(Clone, Debug)]
pub enum Place {
    Path(Path),
    View(Var, Vec<Proj>),
    Untracked,
}

impl Place {
    fn push(&mut self, p: Proj) {
        match self {
            Place::Path(path) if path.proj.last() != Some(&Proj::Union) => path.proj.push(p),
            Place::View(_, proj) if proj.last() != Some(&Proj::Union) => proj.push(p),
            Place::Path(_) | Place::View(..) | Place::Untracked => {}
        }
    }

    fn with(mut self, p: Proj) -> Place {
        self.push(p);
        self
    }
}

/// What a write does (for messages).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WriteKind {
    Assign,
    Append,
    Take,
    Swap,
    /// A writable view given to a call (which may write through it).
    Lend,
    /// A view instance, or a view of one, given to a call (milestone V-a,
    /// plan §32.8.1): the call may write through each writable loan it
    /// holds and read through each read-only one.
    LendHeld,
    /// A local's slot gets a new value (a `let` run again in a loop).
    Rebind,
    /// A `match` guard failed: its owner bindings end (the next arm binds
    /// the values again).
    GuardEnd,
    /// A temporary value is made again (its expression runs again, in a
    /// loop).
    Remake,
    /// An automatic drop (milestone A, plan §27.5): a deep write, as a
    /// `free`'s, at the place said.
    Drop(DropAt),
}

/// Where an automatic drop is (milestone A), for messages.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropAt {
    /// The end of the local's block.
    Block,
    Return,
    Break,
    Continue,
    /// The end of a `match` arm (its bindings).
    Arm,
    /// The end of a temporary's statement, a block's last expression, a
    /// condition, a guard or an arm's body.
    Stmt,
    Tail,
    Cond,
    Guard,
    ArmBody,
}

/// Whose value an automatic drop drops (milestone A).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Owner {
    Local(LocalId),
    /// A temporary, by its root number (`Root::Temp`).
    Temp(u32),
    /// The old value of an assignment: the address of its place expression.
    Assign(usize),
}

/// What a move moves out of, for its write-back (milestone A, plan §27.4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MoveSite {
    /// The place expression at this address (`H::MoveOut`).
    Expr(usize),
    /// A `match` binding by value (`BindMode::Take`).
    Bind(LocalId),
    /// A temporary consumed: never written back.
    Temp,
}

#[derive(Clone, Debug)]
pub enum Ev {
    /// The owner at `place` moves out (`free` when `free`; a free is
    /// shallow: parts already moved out of it are fine).
    Move { place: Place, span: Span, free: bool, id: u32, defer: Option<Span> },
    /// The place holds a value again (after an assignment).
    Init(Place),
    /// A read of a place: of all of it, through its owners (`deep`), or
    /// only its own bytes (`.len`, `== null`).
    Read { place: Place, span: Span, deep: bool, defer: Option<Span> },
    /// A write to a place.
    Write { place: Place, span: Span, what: WriteKind, defer: Option<Span> },
    /// `dst` = a new view of `place`. A `reserved` loan (a call's argument)
    /// acts as a read until the call (`Activate`).
    /// `clamp` (milestone LT2w, LD675): the new view is writable only
    /// through `place`'s writable loans; through a read-only one it is a
    /// read (an admitted call's result with a writable plain view, R5).
    Borrow { dst: Var, site: u32, place: Place, write: bool, span: Span, reserved: bool, defer: Option<Span>, opaque: bool, clamp: bool },
    /// `dst` = a view with the loans of all of `srcs`.
    Copy { dst: Var, srcs: Vec<Var> },
    /// `dst` = a view with no loans (a static str, a raw pointer made safe).
    Clear(Var),
    /// `dst` = the view parameter `LocalId`.
    Param(Var, LocalId),
    /// `dst` = what the view struct the view parameter `LocalId` points to
    /// holds (milestone V-b, plan §37.4.2): the loan `H_p`, its parts apart.
    /// (With a field: what the view of a view struct a view closure's
    /// receiver captured at that field holds, milestone V-b, VB11.)
    ParamHeld(Var, LocalId, Option<u32>),
    /// A view field of a view struct written through a view of it
    /// (milestone V-b, plan §37.5.2, VB6): `new` (None: no view) must be
    /// static or a copy of what `via` (the view's `held_of`) holds at
    /// `path`. `dest`: the place, `src`: the new value's text, `holder`:
    /// the view's name, `ty`: the struct's name, for messages.
    /// `static_only` (milestone LT-S, rule 3): a store inside a rule 1
    /// owner reached through a view, which takes only static values (no
    /// flow in LT-S, LD46; VB45's store-back isn't judged below a leaf).
    /// `target` (milestone LT1x): the viewed struct, for R6's notes.
    /// `view` (milestone LT1+, F1): the variable holding the writing view's
    /// place loans, where borrow.rs knows it (a flow needs its roots).
    HeldWrite { new: Option<Var>, via: Var, path: Vec<u32>, span: Span, dest: String, src: Option<String>, holder: String, ty: String, static_only: bool, leaf: Option<Vec<u32>>, target: Option<Type>, view: Option<Var> },
    /// A flow (milestone LT1+, plan §38.35 F2): what `from` holds joins every
    /// variable that may read what `lent`'s writable loans reach (the write
    /// closure `Λw`: marked locals, views of them, and `Cfg::held_pairs`'
    /// snapshots of those), whose records are forgotten. `store`: right after an F1
    /// `HeldWrite`, applied only where that store is a flow (F1 accepts
    /// it); else at a direct call of a flowing function (F4), always.
    /// A parameter root of `Λw` is F5's: the flowed loans must live for
    /// what it points to (`dest`, the lifetimes there), and the function
    /// flows (F3).
    Flow { lent: Vec<Var>, from: Vec<Var>, span: Span, store: bool, callee: Option<String> },
    /// A use of a view of a view struct that needs its `held_of`, which
    /// borrow.rs couldn't find (milestone V-b, VB39): an error, failing
    /// closed. (Never made by a program the tests have: a klc bug in a
    /// debug build.)
    /// (The flag: the view is an owner's lend, so the advice is the box's.)
    HeldUnknown(Span, String, bool),
    /// `dst` = what field `u32` of the view closure `LocalId` (its body's
    /// receiver) views: each capture its own (milestone J, the
    /// verification's MAJOR 1).
    ParamPart(Var, LocalId, u32),
    /// The view in `Var` is used here.
    Use(Var, Span),
    /// The call that the reserved loans of `Var` are for happens here
    /// (checked against the other live loans when the flag is set; a
    /// built-in's write checks them itself).
    Activate(Var, Span, bool),
    /// A call of a Kl function (by name), or of a C function ("the C
    /// function `f`"), which may call back into Kl.
    Call(Span, String),
    /// After a call of a function that stores across its parameters'
    /// parts (milestone LT1x, plan §38.28, R4, LD150): the callee may have
    /// moved read-only views between the parts of what `lent` (the call's
    /// view arguments and their held snapshots) reaches, so every record
    /// (`eloans`, TH's facts) of what they reach is forgotten; loan sets,
    /// taint and origins stay. Emitted only at a direct call of an xpart
    /// function.
    Merge { lent: Vec<Var> },
    /// A call's view arguments, each with whether its parameter is
    /// writable: two that view the same place, one of them writably, are
    /// an error (the callee takes its view parameters to be apart).
    Args(Vec<(Var, bool)>, Span),
    /// A view closure's captures, each with whether it writes (milestone
    /// J, the second verification's BLOCKER 1): checked as a call's
    /// arguments are, since the closure's body takes them to be apart.
    /// Each capture: its variable, whether it writes (its field's type),
    /// its name, its first use in the body, and whether it is a closure.
    Captures(Vec<(Var, bool, String, Span, bool)>, Span),
    /// A tuple literal's views (milestone TH, plan §31): checked as a
    /// call's view arguments are, since whatever gets the tuple takes its
    /// views to be apart (a function its tuple parameter's elements, a
    /// closure the tuple it captures, a copy out of one element beside a
    /// write through another).
    Elems(Vec<Elem>, Span),
    /// `dst` (just given the loans of `srcs`) is a new value made of
    /// theirs: a tuple literal, an `Option` or `Result` of a view
    /// (milestone TH: its facts are theirs, plan §31.3). For a tuple
    /// literal or a variant, `fields` gives each element's path (`[k]`, a
    /// variant's `[VARIANT | v, k]`), its variable (None: it holds no
    /// view) and whether it holds no writable view (§31.3).
    Made { dst: Var, srcs: Vec<Var>, fields: Vec<(Vec<u32>, Option<Var>, bool)> },
    /// `dst`, just set by a copy of one variable, is not that variable's
    /// value (milestone V-b, Vbf-22): a closure of one capture, a call's
    /// result, a view's own loans standing in for what its struct holds.
    /// For `State::vbid` and `origin` only (VB45's store-back); emitted
    /// only in a program with a view struct.
    Fresh(Var),
    /// `dst` (a call's result, just made) is a tuple value of type `ty`
    /// (milestone TH, §31.3): its elements are apart (the callee made it).
    Valid { dst: Var, ty: Type },
    /// `dst` (a call's result of a split two-lifetime type `ty`, just made
    /// of `per`'s loans) holds at the leaves of each lifetime `k` the
    /// loans of `per[k]`, what the call routed to it (milestone LT1b-2,
    /// plan §38.30.3 R3, LD257): its records, as a parameter's are seeded.
    Records { dst: Var, ty: Type, per: [Var; 2] },
    /// `dst` (just given the loans of `src`) is the part of `src`'s value
    /// at `path` (milestone TH, plan §31): an element of a tuple (`t.0`,
    /// a pattern's `(x, _)`), a variant's value; `exact` unless the path
    /// stops short of it (through what a view or an owner holds).
    /// `narrow` (milestone LT1b-2, plan §38.30.3 R2, LD253, LD269): the
    /// part is of a split two-lifetime value, of one of its lifetimes:
    /// `dst`'s loans are kept only where the records (`eloans`) of the
    /// variable TH's transfer reads hold them, at these paths (each
    /// path's longest recorded prefix, or all of that variable's loans).
    /// Only the `Part` that defines `dst` narrows it, never later.
    Part { dst: Var, src: Var, path: Vec<u32>, exact: bool, narrow: Option<Vec<Vec<u32>>> },
    /// A value given to the element at `at` of a tuple holding views (`t.0
    /// = v`, milestone TH): `new` (None: it holds no view), checked against
    /// `old`, the tuple's value before; `write` when the element or another
    /// one is a writable view; `others`, the paths of the tuple's other
    /// elements holding views (siblings of `at` and of its prefixes). The
    /// new view is apart from each other element by the must-apart
    /// relation (§31.3: made from the replaced element, from another one
    /// apart from it, ...) or by the loans (the element's own, where
    /// known); else the tuple may hold two views of one place, an error if
    /// it is used before an element assignment makes them apart again
    /// (§31.2: a swap, `let x = t.0; t.0 = t.1; t.1 = x;`).
    /// `leaves`: the paths of the tuple's views (its elements that aren't
    /// tuples), by which an element is apart from another when no fact says
    /// so of the two whole. `ty`: the tuple's type.
    /// `in_leaf` (milestone LT-S, rule 3c, LD68, LD73, LD77): the value is
    /// stored inside the owner (the leaf) at `at` (`push`, `all[i] = w`,
    /// `b.f = w`): the leaf's record is the union of the old one and the
    /// new value's, it is checked apart from the leaf and its siblings
    /// unconditionally and refused where made, and no fact of the new
    /// value is mapped at or below the leaf.
    ElemAssign { new: Option<Var>, old: Var, tuple: Var, ty: Type, at: Vec<u32>, others: Vec<Vec<u32>>, leaves: Vec<Vec<u32>>, write: bool, span: Span, name: String, in_leaf: bool },
    /// `swap`'s two places (milestone I, the second verification's
    /// BLOCKER 1): refused if they overlap and one is a view a call made
    /// (`index_mut`'s, a method's): two writable views of one owner, as
    /// Rust's E0499. (Two places of a variable written directly keep
    /// main's rules.)
    Apart(Var, Var, Span),
    /// The view in `Var` is returned.
    Ret(Var, Span),
    /// The view in `Var` goes to a `'static` position of a callee's
    /// signature (milestone LT1, LD31): it must hold no loan, but copies
    /// of a `'static` placeholder. The message's head.
    Static(Var, Span, String),
    /// A holder used outside the allow-list (milestone LT2x, X7): it must
    /// hold no loan here (LD49's value test, LD557). The message's head.
    Confine(Var, Span, String),
    /// `take` left the zero value, which owns nothing, at the place this
    /// key names (`place_key`): until a write or a call, assigning to it
    /// drops nothing (milestone U's drop warning, the review's m1).
    Emptied(String),
    /// A value owning memory only through a type parameter is overwritten
    /// at the place `key` names (if it has one): the drop warning `warn`,
    /// unless `take` emptied the place.
    Overwrite { key: Option<String>, warn: Diag },
    /// Where the drop warning's `drop(x);` fix would go (milestone X's
    /// review, N1): before an assignment to a local (the place's span), a
    /// `return` (its span), or the body's end (its closing brace). No
    /// analysis but the fixes' looks at it.
    Mark(Span),
    /// An automatic drop point (milestone A, plan §27.5): `owner`'s value
    /// at `path` (None: a place drops.rs doesn't follow, reached through a
    /// view, a raw pointer or a global), at its scope's end (`exit` None)
    /// or at an exit leaving the scope early.
    /// `id` numbers the drop points; `call`: the user `Drop` it may run
    /// (a call for the loans and the handler rules, where it drops
    /// anything: drops.rs says).
    /// `after`: a deferred statement of the same exit that runs before
    /// it (the escape warning's note; the drop is still at the exit).
    /// `held` (milestone V-b, VB56, Vbf-1's corpus): a view struct whose
    /// drop runs code uses and lends these loans, where it drops something.
    Drop { id: u32, owner: Owner, path: Option<Path>, exit: Option<hir::ExitId>, span: Span, call: Option<String>, after: Option<Span>, held: Option<Var> },
    /// A temporary consumed by what it is given to (milestone A): a move,
    /// for drops.rs only.
    Consume { path: Path, id: u32 },
    /// The place holds the empty value (milestone A, plan §27.4's
    /// refinements: `[]`, `null`, `take`, `alloc`'s zeroed target, a
    /// variant an arm rules out, a null test).
    Empty(Path),
    /// A binding by value gets the part `from` of the matched place: it
    /// holds nothing if that held nothing (milestone A).
    Bound { local: Path, from: Path },
    /// A raw pointer is made from the local owner (from a part of it, what
    /// it owns, or a view of these): its later automatic drops warn
    /// (milestone A, plan §27.6).
    Escape { local: LocalId, span: Span },
}

pub struct Block {
    pub evs: Vec<Ev>,
    pub succ: Vec<BlockId>,
}

pub struct Cfg {
    pub blocks: Vec<Block>,
    /// Errors found while building (a move out of a borrowed place, ...).
    pub errors: Vec<Diag>,
    /// The source span of each loan site.
    pub sites: Vec<Span>,
    /// The sites that are `for` loops' views of their sequence.
    pub loop_sites: BTreeSet<u32>,
    /// The sites that are a `for` loop's view of each element (milestone
    /// LT1+, LD726's message only).
    pub elem_sites: BTreeSet<u32>,
    /// The sites that are a `match`'s hold of what it matches.
    pub match_sites: BTreeSet<u32>,
    /// The sites that are the view a call returns, with the callee's name
    /// for messages (`get`, `VN.index_mut`, "the function value") and
    /// whether the program doesn't write the call (`c[i]`'s `index`/
    /// `index_mut`).
    pub call_sites: HashMap<u32, (String, bool)>,
    /// The sites of the results of admitted calls (milestone LT2, R5),
    /// a side set beside `call_sites` (milestone LT3b, M9, LD471): only
    /// R6's note reads it.
    pub r5_sites: HashSet<u32>,
    /// For each temporary view variable made from another view (`&p.f`,
    /// `s[1..]`, a call's result): that view.
    pub bases: Vec<Option<Var>>,
    /// Milestone A: each temporary that owns, by its root number: its
    /// expression's address, type and span.
    pub temps: HashMap<u32, (usize, Type, Span)>,
    /// What each move (by id) moves out of.
    pub move_sites: HashMap<u32, MoveSite>,
    /// Each arm (by address) of a `match` on a temporary that owns, with
    /// what it drops of the temporary (the parts no binding takes).
    pub rests: Vec<(usize, hir::Plan)>,
    /// The method receivers' hidden locals, temporaries of their statement.
    pub temp_locals: BTreeSet<LocalId>,
    /// A call's arguments that are view instances or views of one
    /// (milestone V-a): two conflict only where one of the overlapping
    /// loans is writable (`Ev::Args`).
    pub per_loan: BTreeSet<Var>,
    /// The literals of view instances (milestone V-a), by span: their
    /// struct's name, for TH's messages.
    pub lit_names: HashMap<(u32, u32), String>,
    /// Each local's variable (milestone LT1x, R4: `Ev::Merge`'s lent
    /// closure follows a loan rooted at a local to what that local holds).
    pub local_var: Vec<Option<Var>>,
    /// Each view and its hidden held snapshot (milestone LT1+, F2's link):
    /// `held_of`'s pairs, the view locals' and the parameters'. Read only
    /// by `Ev::Flow`.
    pub held_pairs: Vec<(Var, Var)>,
    /// The variables holding views' place loans only (`place_of`'s, the
    /// view locals'): a flow doesn't change where a view points (the built
    /// review's MINOR 2). Read only by `Ev::Flow`.
    pub place_vars: BTreeSet<Var>,
    /// Does the function have an `Ev::Flow` (milestone LT1+)? (For
    /// messages only.)
    pub any_flow: bool,
}

/// What runs at a scope's exits (milestone A): its deferred statements
/// and its drops, in the order they were written.
#[derive(Clone)]
enum Item<'a> {
    Defer(&'a Stmt),
    Local(LocalId),
    Temp(u32),
    /// A matched temporary's remainder, of this type (only a call, for the
    /// loans: its plan is the arm's), with the matched value's variable.
    Rest(Type, Span, Option<Var>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    /// The function's parameters.
    Params,
    Block,
    /// A `match` arm's bindings.
    Arm,
    /// A temporary scope.
    Temp(DropAt),
}

struct Frame<'a> {
    items: Vec<Item<'a>>,
    kind: FrameKind,
}

/// One enclosing loop.
struct LoopCtx {
    head: BlockId,
    exit: BlockId,
    /// How many frames (milestone A; before, defer scopes) were open
    /// outside the loop.
    defers: usize,
    /// The variable a `loop` with a view value collects it in.
    result: Option<Var>,
}

struct Builder<'a> {
    prog: &'a Program,
    f: &'a Func,
    blocks: Vec<Block>,
    /// The block being filled; None after a jump (what follows is
    /// unreachable, and goes into a block with no way in).
    cur: Option<BlockId>,
    exit: BlockId,
    vars: Vec<Option<LocalId>>,
    local_var: Vec<Option<Var>>,
    loops: Vec<LoopCtx>,
    /// What runs at each scope's exits (milestone A: the deferred
    /// statements, the locals' and temporaries' drops), innermost last.
    frames: Vec<Frame<'a>>,
    /// The span of the statement being built (where its drops are told).
    cur_span: Span,
    /// The drop points so far (milestone A).
    drop_ids: u32,
    /// The owners a view local may view, by the form of the values it was
    /// given (milestone A, for the escape warning), and the depth of the
    /// blocks at its `let`: an assignment there replaces them, one in a
    /// block within (on some paths only) adds to them.
    view_roots: HashMap<LocalId, (Vec<LocalId>, Vec<LocalId>, usize)>,
    /// Each expression's temporary root number, by address.
    temp_ids: HashMap<usize, u32>,
    temps: HashMap<u32, (usize, Type, Span)>,
    move_sites: HashMap<u32, MoveSite>,
    rests: Vec<(usize, hir::Plan)>,
    temp_locals: BTreeSet<LocalId>,
    /// Emitting a deferred statement: where it is.
    in_defer: Option<Span>,
    /// Running an exit's items: the last deferred statement run so far.
    after_defer: Option<Span>,
    /// The owner bindings of a `match` arm whose guard is being built:
    /// they can't move there.
    guard_locals: Vec<LocalId>,
    /// The next borrow is a call's argument (two-phase).
    reserve_next: bool,
    /// The next borrow is only read through (`==`, `print`): read-only.
    read_next: bool,
    /// The next place read is a `match`'s scrutinee reached through a
    /// read-only view (LTSfu, LD302): `Some(None)` when every binding is
    /// read-only by type (the copy is accepted), `Some(Some(t))` when the
    /// binding of type `t` would keep a writable view (VB54's refusal, a
    /// pattern's help).
    ro_scrut: Option<Option<Type>>,
    sites: HashMap<(u32, u32, u8), u32>,
    site_spans: Vec<Span>,
    loop_sites: BTreeSet<u32>,
    elem_sites: BTreeSet<u32>,
    match_sites: BTreeSet<u32>,
    call_sites: HashMap<u32, (String, bool)>,
    r5_sites: HashSet<u32>,
    /// `call_result` is making an admitted call's result (milestone LT3b,
    /// M9): its sites go into `r5_sites` too.
    r5_mark: bool,
    /// `call_result` is making the result of an admitted call with a
    /// writable plain view or W2's element (milestone LT2w, LD675): its
    /// borrows are clamped (`Ev::Borrow`'s `clamp`).
    clamp_r5: bool,
    bases: Vec<Option<Var>>,
    /// A view closure's receiver's captures' variables (milestone J).
    capture_vars: HashMap<(LocalId, usize), Var>,
    /// A view of a view instance (milestone V-a): the variable with the
    /// loans the instance holds (not the loan of its place).
    held_of: HashMap<Var, Var>,
    per_loan: BTreeSet<Var>,
    lit_names: HashMap<(u32, u32), String>,
    /// Loans by type (milestone V-a, plan §32.5, VA26): in a function
    /// whose typed tree has a view instance type, each view closure type
    /// made here (its template struct) and the variable with the loans of
    /// its last evaluation.
    tv: BTreeMap<usize, Var>,
    /// A view of a view struct (milestone V-b, plan §37.4.2, VB52, VB62):
    /// the variable with the loans of its place only (a place through it
    /// is resolved through these), where known; else all its loans.
    place_of: HashMap<Var, Var>,
    /// Each local holding a view of a view struct (milestone V-b, VB53,
    /// VB58): its hidden held and place variables, which every assignment
    /// to it sets and the dataflow joins.
    local_vs: Vec<Option<(Var, Var)>>,
    /// A literal holding views (milestone V-b): its elements' paths and
    /// variables, for a whole write through a view (§37.5.3).
    lit_fields: HashMap<Var, Vec<(Vec<u32>, Option<Var>)>>,
    /// Does the program declare a view struct or enum (milestone V-b)?
    /// `Ev::Fresh` only then.
    any_vs: bool,
    /// The held results' classes (milestone V-b, §37.4.3).
    classes: &'a Classes,
    /// The functions that store across their parameters' parts, directly
    /// or through a call (milestone LT1x, R2): a call of one is followed
    /// by `Ev::Merge`. Empty in pass 1 and for `held_classes`.
    xpart: &'a BTreeSet<usize>,
    /// The functions that store into what a parameter points to (milestone
    /// LT1+, plan §38.35 F3): a direct call of one is followed by
    /// `Ev::Flow`s routed by its signature (F4), in place of the merge.
    flowing: &'a BTreeSet<usize>,
    /// Was an `Ev::Flow` emitted (milestone LT1+)?
    any_flow: bool,
    /// Each owning temporary's (or value in flight's) variable, by its
    /// root number (milestone V-b: its drop may use its views, VB56).
    temp_vars: HashMap<u32, Var>,
    /// A view closure's captured views of view structs (milestone V-b,
    /// VB11): what each holds, by the receiver and field.
    capture_held: HashMap<(LocalId, usize), (Var, Var)>,
    /// The loans the next `Ev::Drop` uses and lends if it drops (milestone
    /// V-b, `drop_uses`).
    drop_held: Option<Var>,
    /// The place each hidden `vec$` local (`insert`'s receiver, check/
    /// dyn_methods.rs) views (milestone LT-S, rule 3: `insert` stores into
    /// it as `push` does).
    vec_places: HashMap<LocalId, &'a hir::Expr>,
    moves: u32,
    errors: Vec<Diag>,
    /// The call `call_shared` is about to route is an admitted call
    /// (milestone LT2, R5: its result is a child of every view argument).
    r5_next: bool,
    /// The type arguments of the call `call_shared` is about to route, when
    /// it has an `Own` admission (milestone LT2u, G3): its callee's regions
    /// are its instance's.
    own_targs: Option<&'a [Type]>,
    /// And it admitted a writable plain view (milestone LT2w, LD675).
    clamp_next: bool,
    /// An admitted closure's R9 parameters (milestone LT2, LD232), and
    /// each one's held placeholder: what a read in place through it gives.
    r9: Vec<LocalId>,
    r9_held: HashMap<LocalId, Var>,
    /// Milestone LT2x (plan §38.36, X5): the function is active, so its
    /// holders (`box dyn Tr`, `[dyn]str`, `[N]str`) carry loans and are
    /// confined (X7). `hold_ok`: the next expression's parent is one of
    /// the allow-list's forms; `trans_ok`, `tail_ok`: that permission on
    /// its way through a block's tail, an `if`'s or a `match`'s arms;
    /// `place_ok`: the next place borrow may be rooted at a holder local.
    /// `hinfo`: own.rs's judgement of its str holders (LD557, LD587).
    /// `use_what`: what the parent does with a holder, for X7's message.
    active: bool,
    hold_ok: bool,
    trans_ok: bool,
    tail_ok: bool,
    place_ok: bool,
    hinfo: crate::own::HolderInfo,
    use_what: Option<String>,
    /// Debug builds (milestone LT2x, X7's coverage walk, §38.36.6): the
    /// holder-typed nodes `expr` or `place` reached, by address.
    seen_holders: HashSet<usize>,
    /// Debug builds: the holder-typed nodes `place` reached since the last
    /// form that covers them (a borrow, W2's read); one a statement leaves
    /// here was used through `place` by a form X7 doesn't know (the built
    /// review's MINOR 5).
    placed: Vec<usize>,
}

/// A view element of a tuple literal (milestone TH): its variable,
/// whether its type is a writable view (or holds one), its span, and its
/// name if it is a local. Which elements of which tuple values it is made
/// from is loans.rs's dataflow (`Ev::Part`, plan §31).
#[derive(Clone, Debug)]
pub struct Elem {
    pub var: Var,
    /// Its type, as the tuple's element (which elements its value has:
    /// `Loans::holders_apart`).
    pub ty: Type,
    pub write: bool,
    pub span: Span,
    pub name: Option<String>,
}

/// How an expression's value is used.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Taken: an owner place moves out.
    Value,
    /// Only read (print, ==): nothing moves.
    Read,
}

fn is_place(e: &hir::Expr) -> bool {
    matches!(e.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_))
}

/// The start of an `Ev::Call`'s name that is an automatic drop running a
/// user `Drop` (milestone A): the message says so.
pub const DROP_CALL: &str = "\u{1}";

/// The local a place of it reached through no view is (milestone LT1+,
/// F7; check.rs's `take` of a local too): `x`, `x.f`, `x[i]` of an owner
/// `x` holds.
pub fn local_of_place(x: &hir::Expr) -> Option<LocalId> {
    match &strip(x).kind {
        H::Local(id) => Some(*id),
        H::Field(b, _) => local_of_place(b),
        H::Index(b, _) if !b.ty.is_view() => local_of_place(b),
        _ => None,
    }
}

/// The expression a drop's wrapper (`H::Temp`, `H::MoveOut`, milestone A)
/// holds, or `e`.
pub fn strip(e: &hir::Expr) -> &hir::Expr {
    match &e.kind {
        H::Temp(x, _) | H::MoveOut(x) => strip(x),
        _ => e,
    }
}

/// Is the value of a block, `if` or `match` read in place (milestone A):
/// a place's own storage (`print({ s })`), which isn't a temporary?
fn aliases(e: &hir::Expr) -> bool {
    let tail = |b: &hir::Block| b.tail.as_ref().is_some_and(|t| is_place(strip(t)) || aliases(t));
    match &strip(e).kind {
        H::Block(b) => tail(b),
        H::If(_, t, els) => tail(t) || els.as_ref().is_some_and(|x| is_place(strip(x)) || aliases(x)),
        H::Match(_, arms) => arms.iter().any(|a| is_place(strip(&a.body)) || aliases(&a.body)),
        _ => false,
    }
}

/// Does the value of `e` own nothing at run time, though its type may
/// (milestone A): `[]`, `null`, a literal whose owning parts are such?
fn empty_value(e: &hir::Expr, d: &crate::types::Defs) -> bool {
    let part = |x: &hir::Expr| !owns(&x.ty, d) || empty_value(x, d);
    // (A value of a type with a `Drop` is never empty: its `Drop` runs.)
    if crate::types::has_drop(&e.ty, d) {
        return false;
    }
    match &strip(e).kind {
        H::Null | H::EmptyGrowable => true,
        H::Variant(_, _, xs) | H::ArrayLit(xs) => xs.iter().all(part),
        H::StructLit(fs) => !crate::types::has_drop(&e.ty, d) && fs.iter().all(|(_, x)| part(x)),
        H::ArrayRepeat(x, _) => part(x),
        _ => false,
    }
}

/// The parts (projections from the value) that the value of `x` leaves
/// empty (milestone A, plan §27.4): all of an empty value, the target of
/// `alloc` (zeroed), a literal's empty owners, the variants a variant
/// literal isn't.
fn empty_paths(x: &hir::Expr, d: &crate::types::Defs, at: &mut Vec<Proj>, out: &mut Vec<Vec<Proj>>) {
    if !owns(&x.ty, d) {
        return;
    }
    if empty_value(x, d) {
        out.push(at.clone());
        return;
    }
    match &x.kind {
        H::Alloc(_) => {
            at.push(Proj::Deref);
            out.push(at.clone());
            at.pop();
        }
        H::StructLit(fs) if !crate::types::has_drop(&x.ty, d) && matches!(&x.ty, Type::Struct(id) if !d.structs[*id].union) => {
            for (i, f) in fs {
                at.push(Proj::Field(*i as u32));
                empty_paths(f, d, at, out);
                at.pop();
            }
        }
        H::Variant(eid, vi, xs) if !crate::types::has_drop(&x.ty, d) => {
            for (v, vd) in d.enums[*eid].variants.iter().enumerate() {
                for (k, ft) in vd.fields.iter().enumerate() {
                    at.push(Proj::Payload(v as u32, k as u32));
                    if v != *vi {
                        if owns(ft, d) {
                            out.push(at.clone());
                        }
                    } else if let Some(x) = xs.get(k) {
                        empty_paths(x, d, at, out);
                    }
                    at.pop();
                }
            }
        }
        _ => {}
    }
}

/// Does a value of type `t` hold a raw pointer?
fn holds_raw(t: &Type, prog: &Program) -> bool {
    match t {
        Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw) => true,
        Type::Struct(id) => prog.structs[*id].fields.iter().any(|(_, f)| holds_raw(f, prog)),
        Type::Tagged(id) => prog.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| holds_raw(f, prog))),
        Type::Array(e, _) => holds_raw(e, prog),
        _ => false,
    }
}

/// The locals the place or view `x` is made from, by its form (milestone
/// A, for the escape warning): through `&`, fields, elements, boxes,
/// slices and retypes, a block's, `if`'s or `match`'s value, and, with
/// `calls`, a call that returns a view of its arguments (those of
/// `sources_of`; through a function value, every view argument). `base`
/// gives a local's own (with `calls` as given): an owner's itself, a view
/// local's what it was made from.
///
/// Without `calls` for what a C function or a function value is given:
/// that the raw pointer it returns is made from its view arguments is a
/// guess (AD36), kept to the forms it had (`strdup(c.ptr(name))` isn't an
/// escape of `name`).
fn roots_of(prog: &Program, x: &hir::Expr, calls: bool, base: &dyn Fn(LocalId, bool) -> Vec<LocalId>, out: &mut Vec<LocalId>) {
    let d = prog.defs();
    let go = |x: &hir::Expr, out: &mut Vec<LocalId>| roots_of(prog, x, calls, base, out);
    match &strip(x).kind {
        H::Local(id) => {
            for l in base(*id, calls) {
                if !out.contains(&l) {
                    out.push(l);
                }
            }
        }
        H::AddrOf(b) | H::Field(b, _) | H::Index(b, _) | H::Deref(b) | H::Slice(b, ..) | H::Retype(b) | H::Unsize(b) => go(b, out),
        H::Block(b) => {
            if let Some(t) = &b.tail {
                go(t, out);
            }
        }
        H::If(_, t, els) => {
            if let Some(t) = &t.tail {
                go(t, out);
            }
            if let Some(e) = els {
                go(e, out);
            }
        }
        H::Match(_, arms) => {
            for a in arms {
                go(&a.body, out);
            }
        }
        H::Call(g, _, args, _) | H::DynCall(g, _, args, _) if calls && view_like(&x.ty, &d) => {
            for k in prog.sources_of(&prog.funcs[*g]) {
                if let Some(a) = args.get(k) {
                    go(a, out);
                }
            }
        }
        H::CallIndirect(_, args) if calls && view_like(&x.ty, &d) => {
            for a in args.iter().filter(|a| view_like(&a.ty, &d)) {
                go(a, out);
            }
        }
        _ => {}
    }
}

/// The view parameters (by index) the raw pointer function `f` returns
/// may be made from (milestone A, AD36, the review's m4): for a C
/// function, each; for Kl's, those a raw pointer of its body is made from
/// (by their form: `&b[0] as *raw u8`, also through a view local made
/// from one, `let v = b[1..]; &v[0] as *raw u8`, or a view a call
/// returned), or that it gives a function returning one, transitively
/// (`ptr_of(b)` of such a function; a C function or a function value
/// returning a raw pointer counts each view argument, by its form).
pub fn raw_sources_of(prog: &Program, f: usize) -> Vec<usize> {
    raw_sources_in(prog, f, &mut Vec::new())
}

/// `raw_sources_of`, with the functions being worked out (a recursive
/// call among them adds nothing more).
fn raw_sources_in(prog: &Program, f: usize, visiting: &mut Vec<usize>) -> Vec<usize> {
    let fd = &prog.funcs[f];
    if !holds_raw(&fd.ret, prog) || visiting.contains(&f) {
        return Vec::new();
    }
    let views: Vec<usize> = (0..fd.params.len()).filter(|&k| fd.locals[fd.params[k]].ty.is_view()).collect();
    if fd.is_extern() {
        return views;
    }
    visiting.push(f);
    let d = prog.defs();
    // The view locals, each with the view parameters it may view (by
    // form; and through calls too), in the order their values are given.
    let mut lets: Vec<(LocalId, &hir::Expr)> = Vec::new();
    crate::own::walk_block(&fd.body, &mut |_| {}, &mut |s| match s {
        Stmt::Let(id, x) if view_like(&fd.locals[*id].ty, &d) => lets.push((*id, x)),
        Stmt::Assign(p, x, _) if matches!(p.kind, H::Local(id) if view_like(&fd.locals[id].ty, &d)) => {
            if let H::Local(id) = p.kind {
                lets.push((id, x));
            }
        }
        _ => {}
    });
    let param_of = |l: LocalId| views.iter().any(|&k| fd.params[k] == l);
    let mut local_roots: HashMap<(LocalId, bool), Vec<LocalId>> = HashMap::new();
    for (id, x) in lets {
        for calls in [false, true] {
            let mut r = Vec::new();
            roots_of(prog, x, calls, &|l, c| if param_of(l) { vec![l] } else { local_roots.get(&(l, c)).cloned().unwrap_or_default() }, &mut r);
            let e = local_roots.entry((id, calls)).or_default();
            for l in r {
                if !e.contains(&l) {
                    e.push(l);
                }
            }
        }
    }
    let base = |l: LocalId, c: bool| if param_of(l) { vec![l] } else { local_roots.get(&(l, c)).cloned().unwrap_or_default() };
    let mut roots: Vec<LocalId> = Vec::new();
    let mut made: Vec<&hir::Expr> = Vec::new();
    crate::own::walk_block(&fd.body, &mut |e| {
        let raw = matches!(e.ty, Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw));
        match &e.kind {
            H::Retype(x) | H::Cast(x) | H::Slice(x, ..) if raw => made.push(x),
            H::Call(..) | H::CallIndirect(..) if holds_raw(&e.ty, prog) => made.push(e),
            _ => {}
        }
    }, &mut |_| {});
    for x in made {
        match &x.kind {
            H::Call(g, _, args, _) => {
                let calls = !prog.funcs[*g].is_extern();
                for k in raw_sources_in(prog, *g, visiting) {
                    if let Some(a) = args.get(k) {
                        roots_of(prog, a, calls, &base, &mut roots);
                    }
                }
            }
            H::CallIndirect(_, args) => {
                for a in args.iter().filter(|a| view_like(&a.ty, &d)) {
                    roots_of(prog, a, false, &base, &mut roots);
                }
            }
            _ => roots_of(prog, x, true, &base, &mut roots),
        }
    }
    visiting.pop();
    views.into_iter().filter(|&k| roots.contains(&fd.params[k])).collect()
}

/// A test of a box for null (`p == null`, `p != null`, milestone A): its
/// path, and whether it is null when the test is true.
fn null_test(c: &hir::Expr) -> Option<(Path, bool)> {
    let H::Binary(op @ (crate::ast::BinOp::Eq | crate::ast::BinOp::Ne), a, b) = &strip(c).kind else { return None };
    let x = match (&strip(a).kind, &strip(b).kind) {
        (_, H::Null) => a,
        (H::Null, _) => b,
        _ => return None,
    };
    if !matches!(x.ty, Type::Ptr(_, View::Own)) {
        return None;
    }
    Some((static_path(x)?, *op == crate::ast::BinOp::Eq))
}

/// The path of a place made of a local, fields and boxes (no view, no
/// index, no code): what a null test or `take(&p)` is about (milestone A).
fn static_path(e: &hir::Expr) -> Option<Path> {
    match &strip(e).kind {
        H::Local(id) => Some(Path { root: Root::Local(*id), proj: Vec::new() }),
        H::Field(b, i) => {
            let mut p = static_path(b)?;
            p.proj.push(Proj::Field(*i as u32));
            Some(p)
        }
        H::Deref(b) if matches!(b.ty, Type::Ptr(_, View::Own)) => {
            let mut p = static_path(b)?;
            p.proj.push(Proj::Deref);
            Some(p)
        }
        _ => None,
    }
}

/// Does a tuple of type `t` hold a writable view outside its element at
/// `path` (milestone TH)? `path` is a tuple's element path, never empty.
fn writes_besides(t: &Type, path: &[u32], d: &crate::types::Defs) -> bool {
    let (Some(&k), Type::Struct(sid)) = (path.first(), t) else {
        debug_assert!(false, "writes_besides: {path:?} isn't an element path of a tuple");
        return true;
    };
    d.structs[*sid].fields.iter().enumerate().any(|(j, (_, ft))| if j as u32 == k { path.len() > 1 && writes_besides(ft, &path[1..], d) } else { view_writes(ft, d) })
}

/// The element path (milestone TH) from the tuple `root` to `e`, a chain
/// of elements of tuples holding views over it (`t.0.1`: [0, 1]).
/// None (an internal error at the caller: closed, never a shorter path)
/// if it isn't one.
fn elem_path(e: &hir::Expr, root: &hir::Expr) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    let mut x = e;
    while !std::ptr::eq(x, root) {
        let H::Field(b, k) = &x.kind else { return None };
        out.push(*k as u32);
        x = b;
    }
    out.reverse();
    Some(out)
}

/// The paths of a tuple's views: its elements holding views that aren't
/// tuples (milestone TH).
/// The type at `path` (fields of tuple-like structs) in a value of type
/// `t` (milestone V-b).
fn type_at(t: &Type, path: &[u32], d: &crate::types::Defs) -> Option<Type> {
    let mut t = t.clone();
    for &k in path {
        t = match &t {
            Type::Struct(sid) if crate::types::tuple_like(&t, d) => d.structs[*sid].fields.get(k as usize)?.1.clone(),
            _ => return None,
        };
    }
    Some(t)
}

/// How many views a value of type `t` may hold, 0, 1 or 2 for more (or
/// not known): through tuple-like structs and every variant of an enum
/// (milestone V-b, Vbf-23).
fn views_in(t: &Type, d: &crate::types::Defs, depth: usize) -> usize {
    if !view_like(t, d) {
        return 0;
    }
    if t.is_view() {
        return 1;
    }
    if depth >= 8 {
        return 2;
    }
    let n: usize = match t {
        Type::Struct(sid) if crate::types::tuple_like(t, d) => d.structs[*sid].fields.iter().map(|(_, f)| views_in(f, d, depth + 1)).sum(),
        Type::Tagged(id) | Type::Enum(id) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter()).map(|f| views_in(f, d, depth + 1)).sum(),
        _ => 2,
    };
    n.min(2)
}

/// The one view leaf of a value of type `t` (milestone V-b, Vbf-23): its
/// path (`leaf_paths`), when it is the only one and holds one view. A
/// store through a view of a view struct of a value of this type from
/// somewhere within a part (an inexact origin) is a store-back only when
/// that part is within this leaf's place.
fn single_leaf(t: &Type, d: &crate::types::Defs) -> Option<Vec<u32>> {
    let mut ls = leaf_paths(t, d);
    if ls.len() != 1 {
        return None;
    }
    let l = ls.pop()?;
    (views_in(&type_at(t, &l, d)?, d, 0) == 1).then_some(l)
}

fn leaf_paths(t: &Type, d: &crate::types::Defs) -> Vec<Vec<u32>> {
    fn walk(t: &Type, path: &mut Vec<u32>, d: &crate::types::Defs, out: &mut Vec<Vec<u32>>) {
        if !view_like(t, d) {
            return;
        }
        // (Deeper than 8: the path cut here is a leaf covering all the views
        // below it, never dropped: the third verification's BLOCKER 1. Past
        // 64 views, each later element is such a leaf, covering its
        // subtree: the list isn't capped, only the descent.)
        if out.len() >= 64 || path.len() >= 8 {
            out.push(path.clone());
            return;
        }
        match t {
            Type::Struct(sid) if crate::types::tuple_like(t, d) => {
                for (k, (_, ft)) in d.structs[*sid].fields.iter().enumerate() {
                    path.push(k as u32);
                    walk(ft, path, d, out);
                    path.pop();
                }
            }
            _ => out.push(path.clone()),
        }
    }
    let mut out = Vec::new();
    walk(t, &mut Vec::new(), d, &mut out);
    out
}

/// The paths of a tuple's elements holding views, other than the one at
/// `at` and what holds it (milestone TH): the siblings of `at` and of each
/// of its prefixes (`((A, B), C)` at `[0, 1]`: `[0, 0]`, `[1]`).
fn sibling_paths(t: &Type, at: &[u32], d: &crate::types::Defs) -> Vec<Vec<u32>> {
    let mut out = Vec::new();
    let mut t = t.clone();
    for (l, &k) in at.iter().enumerate() {
        let Type::Struct(sid) = t else { break };
        for (j, (_, ft)) in d.structs[sid].fields.iter().enumerate() {
            if j as u32 != k && view_like(ft, d) {
                let mut p = at[..l].to_vec();
                p.push(j as u32);
                out.push(p);
            }
        }
        let Some(f) = d.structs[sid].fields.get(k as usize) else { break };
        t = f.1.clone();
    }
    out
}

/// A pattern's projections as a part's path (milestone TH, plan §31):
/// fields and variants' values, exactly; at anything else (what an owner
/// holds, an element of an array, a union's field) the path stops, and
/// isn't exact.
pub fn proj_path(projs: &[Proj]) -> (Vec<u32>, bool) {
    let mut out = Vec::new();
    for p in projs {
        match p {
            Proj::Field(k) => out.push(*k),
            Proj::Payload(v, k) => out.extend([VARIANT | *v, *k]),
            Proj::Index | Proj::Deref | Proj::Union => return (out, false),
        }
    }
    (out, true)
}

/// A variant's step in a part's path (`proj_path`), apart from fields.
pub const VARIANT: u32 = 1 << 31;

/// The span of a body's end that the drop warning reports at (its closing
/// brace).
fn body_end(f: &Func) -> Span {
    Span { lo: f.end.hi.saturating_sub(1), hi: f.end.hi }
}

/// The span of a statement (for a `defer`'s notes).
fn stmt_span(s: &Stmt) -> Span {
    match s {
        Stmt::Let(_, x) | Stmt::Expr(x) => x.span,
        Stmt::Assign(p, x, _) | Stmt::CompoundAssign(_, p, x) => p.span.to(x.span),
        Stmt::Defer(inner) => stmt_span(inner),
    }
}

impl<'a> Builder<'a> {
    fn build(prog: &'a Program, id: usize, classes: &'a Classes, xpart: &'a BTreeSet<usize>, flowing: &'a BTreeSet<usize>) -> Cfg {
        let f = &prog.funcs[id];
        let mut b = Builder {
            prog,
            f,
            blocks: Vec::new(),
            cur: None,
            exit: 0,
            vars: Vec::new(),
            local_var: vec![None; f.locals.len()],
            loops: Vec::new(),
            frames: Vec::new(),
            cur_span: Span::default(),
            drop_ids: 0,
            view_roots: HashMap::new(),
            temp_ids: HashMap::new(),
            temps: HashMap::new(),
            move_sites: HashMap::new(),
            rests: Vec::new(),
            temp_locals: BTreeSet::new(),
            in_defer: None,
            after_defer: None,
            guard_locals: Vec::new(),
            reserve_next: false,
            read_next: false,
            ro_scrut: None,
            sites: HashMap::new(),
            site_spans: Vec::new(),
            loop_sites: BTreeSet::new(),
            elem_sites: BTreeSet::new(),
            match_sites: BTreeSet::new(),
            call_sites: HashMap::new(),
            r5_sites: HashSet::new(),
            r5_mark: false,
            clamp_r5: false,
            bases: Vec::new(),
            capture_vars: HashMap::new(),
            held_of: HashMap::new(),
            per_loan: BTreeSet::new(),
            lit_names: HashMap::new(),
            tv: BTreeMap::new(),
            place_of: HashMap::new(),
            local_vs: vec![None; f.locals.len()],
            lit_fields: HashMap::new(),
            any_vs: prog.structs.iter().any(|s| s.views) || prog.enums.iter().any(|e| e.views) || (0..prog.structs.len()).any(|i| prog.structs.is_views(i)) || (0..prog.enums.len()).any(|i| prog.enums.is_views(i)),
            classes,
            xpart,
            flowing,
            any_flow: false,
            temp_vars: HashMap::new(),
            capture_held: HashMap::new(),
            drop_held: None,
            vec_places: HashMap::new(),
            moves: 0,
            errors: Vec::new(),
            r5_next: false,
            own_targs: None,
            clamp_next: false,
            r9: Vec::new(),
            r9_held: HashMap::new(),
            active: false,
            hold_ok: false,
            trans_ok: false,
            tail_ok: false,
            place_ok: false,
            hinfo: Default::default(),
            use_what: None,
            seen_holders: HashSet::new(),
            placed: Vec::new(),
        };
        // Milestone LT2x (X5): is the function active? (Never one of a
        // program main compiles: each trigger is a form main refuses.)
        let gate = prog.admitted.lt2x(&prog.funcs) || prog.admitted.str_collect || f.locals.iter().any(|l| crate::types::str_holder(&l.ty));
        if gate {
            b.hinfo = crate::own::holder_info(prog, f, &|| prog.funcs.iter().position(|g| std::ptr::eq(g, f)).unwrap_or(usize::MAX), f.inst.is_some());
            b.active = active_fn(prog, f, &b.hinfo);
        }
        // An admitted closure's R9 parameters (milestone LT2, LD232).
        if !prog.admitted.closures.is_empty()
            && let Some(id) = prog.funcs.iter().position(|g| std::ptr::eq(g, f))
        {
            b.r9 = prog.admitted.r9(id).to_vec();
        }
        // (Hidden, self-hosting SH3a0: `klc dump-hir --raw --at B`'s
        // per-function inputs.)
        crate::dump_hir::builder_inputs(prog, id, gate, b.active, &b.hinfo, &b.r9);
        // Milestone LT2x (LD569): the hover of each holder local of an
        // active function says what it may hold and where it may go.
        if b.active && crate::ide::recording() {
            let regions = prog.regions_of(f);
            for (id, l) in f.locals.iter().enumerate().filter(|(_, l)| crate::types::holder_type(&l.ty)) {
                let k = f.params.iter().position(|&p| p == id);
                let text = if crate::types::str_holder(&l.ty) {
                    if !b.hinfo.dynamic.contains(&id) {
                        continue;
                    }
                    format!("`{}` holds strs that aren't static (they view other text): it stays in this function, where it is read, pushed to and looped over (plan §38.36)", l.name)
                } else {
                    match k.and_then(|k| regions.and_then(|r| r.obj.get(k).copied().flatten().map(|x| r.show(x)))) {
                        Some(lt) => format!("`{}` may hold views that live for `{lt}` (its written bound): it is called, lent as a `*dyn`, moved, or passed on where a signature writes `+ {lt}` (plan §38.36)", l.name),
                        None if k.is_some() => continue,
                        None => format!("`{}` may hold views (its bound is inferred in this body: `+ '_`): it stays in this function, its calls and `+ 'a` parameters (plan §38.36)", l.name),
                    }
                };
                crate::ide::note(l.span, text);
            }
        }
        let entry = b.new_block();
        b.exit = b.new_block();
        b.cur = Some(entry);
        for (id, l) in f.locals.iter().enumerate() {
            // A view, or an `Option`/`Result` holding one (milestone O):
            // a variable with the loans of what it holds.
            if view_like(&l.ty, &prog.defs()) || (b.active && crate::types::holder_type(&l.ty)) {
                b.local_var[id] = Some(b.vars.len());
                b.vars.push(Some(id));
            }
        }
        // A view of a view struct (milestone V-b, plan §37.4.2): a held
        // and a place variable of its own.
        for (id, l) in f.locals.iter().enumerate() {
            if b.local_var[id].is_some() && crate::types::viewed_struct(&l.ty, &prog.defs()).is_some() {
                let h = b.temp();
                let pl = b.temp();
                b.local_vs[id] = Some((h, pl));
            }
        }
        for (k, &p) in f.params.iter().enumerate() {
            // (Milestone LT2x, LD599: a holder parameter not written `+ 'a`,
            // a `box dyn Tr` (`'static` by E8) or a `[dyn]str`/`[N]str` (E3),
            // holds nothing: plain data, as on main.)
            if let Some(v) = b.local_var[p]
                && b.holder_local(p)
                && !prog.regions_of(f).is_some_and(|r| r.obj.get(k).is_some_and(|o| o.is_some()))
            {
                b.emit(Ev::Clear(v));
                continue;
            }
            if let Some(v) = b.local_var[p] {
                b.emit(Ev::Param(v, p));
                // R9 (milestone LT2, LD232): a view of a plain view, read only
                // in place; what it views holds the caller's loans, `H_p`.
                if b.r9.contains(&p) {
                    let h = b.temp();
                    b.emit(Ev::ParamHeld(h, p, None));
                    b.r9_held.insert(p, h);
                }
                // A view parameter whose target is a view struct (milestone
                // V-b, §37.4.2, VB46): its place is `Param(p)`; what the
                // struct holds is `H_p`, which the parameter's own variable
                // holds too (every value built from `p` carries it).
                // (Milestone LT1+, F8, LD721: a view of an F8 pointee not at
                // an F8 position views static storage, LD532: an empty held
                // set, main's reading.)
                // (By the function's id, LT1p-c7: an instance's are its
                // own types' and its template's lifetimes.)
                let f8_static = prog.f8_on.get() && crate::types::f8_ptr(&f.locals[p].ty, &prog.defs()) && !crate::check::f8_param(prog, id, k);
                if let Some((h, pl)) = b.local_vs[p] {
                    if f8_static {
                        b.emit(Ev::Copy { dst: pl, srcs: vec![v] });
                        b.emit(Ev::Clear(h));
                    } else {
                        b.emit(Ev::Copy { dst: pl, srcs: vec![v] });
                        b.emit(Ev::ParamHeld(h, p, None));
                        b.emit(Ev::Copy { dst: v, srcs: vec![v, h] });
                    }
                }
            }
            // A view closure's receiver (milestone J): a variable per
            // capture holding a view, each apart from the others, as a
            // function's view parameters are (the closure expression
            // checked them against each other, as a call's arguments).
            if let Type::Struct(cid) = &f.locals[p].ty
                && crate::types::closure_of(*cid, &prog.defs()).is_some()
                && view_like(&f.locals[p].ty, &prog.defs())
            {
                for (k, (_, ft)) in prog.structs[*cid].fields.iter().enumerate() {
                    if view_like(ft, &prog.defs()) {
                        let v = b.vars.len();
                        b.vars.push(None);
                        b.capture_vars.insert((p, k), v);
                        b.emit(Ev::ParamPart(v, p, k as u32));
                        // A view of a view struct captured (milestone V-b,
                        // VB11): what it holds, as a parameter's.
                        if crate::types::viewed_struct(ft, &prog.defs()).is_some() {
                            let (h, pl) = (b.temp(), b.temp());
                            b.emit(Ev::Copy { dst: pl, srcs: vec![v] });
                            b.emit(Ev::ParamHeld(h, p, Some(k as u32)));
                            b.emit(Ev::Copy { dst: v, srcs: vec![v, h] });
                            b.capture_held.insert((p, k), (h, pl));
                        }
                    }
                }
            }
        }
        // Loans by type (milestone V-a, plan §32.5, VA26): in a function
        // whose typed tree has a view instance type (not an instance's
        // recheck, D19: its closure types are keyed by its template's), a
        // variable per view closure type made here.
        if f.inst.is_none() {
            let d = prog.defs();
            let mut any = f.locals.iter().any(|l| crate::types::holds_view_instance(&l.ty, &d));
            let mut made: Vec<usize> = Vec::new();
            crate::own::walk_block(
                &f.body,
                &mut |e| {
                    any |= crate::types::holds_view_instance(&e.ty, &d);
                    if let (H::StructLit(_), Type::Struct(cid)) = (&e.kind, &e.ty)
                        && crate::types::is_closure(&e.ty, &d)
                        && view_like(&e.ty, &d)
                    {
                        let tm = prog.structs[*cid].inst.as_ref().map_or(*cid, |(tm, _)| *tm);
                        if !made.contains(&tm) {
                            made.push(tm);
                        }
                    }
                },
                &mut |_| {},
            );
            if any {
                for c in made {
                    let v = b.vars.len();
                    b.vars.push(None);
                    b.tv.insert(c, v);
                }
            }
        }
        // The parameters that own are dropped after the body's locals, the
        // last first (milestone A).
        b.push_frame(FrameKind::Params);
        for &p in &f.params {
            if b.owner_local(p) {
                b.frames[0].items.push(Item::Local(p));
            }
        }
        // (W10: the body's value is returned, a holder only at a written
        // `+ 'a` result.)
        b.tail_ok = b.ret_ok();
        let v = b.block_of(&f.body, Mode::Value, true);
        // The returned view is used after every deferred statement and
        // drop has run (the caller has it): a returned view of a local is
        // D4's error, the drop's conflict with the same loan isn't told
        // again (loans.rs, AD41).
        // (A holder result only at a written `+ 'a`: else X7 refused it, the
        // built review's MINOR 7.)
        if let (Some(v), true) = (v, b.view_like(&f.ret) && (!b.holder(&f.ret) || b.ret_ok())) {
            let span = f.body.tail.as_ref().map_or(Span::default(), |t| t.span);
            b.emit(Ev::Ret(v, span));
        }
        // X7's coverage walk (debug builds, milestone LT2x): every holder-
        // typed node of an active function was reached by `expr` (which
        // confines it unless its parent permits) or by `place` (a borrow,
        // the place rule; an element's store or read); else a form escaped
        // the allow-list.
        #[cfg(debug_assertions)]
        if b.active {
            let mut missed = Vec::new();
            crate::own::walk_block(&f.body, &mut |e| {
                if crate::types::holder_type(&e.ty) && !b.seen_holders.contains(&(e as *const hir::Expr as usize)) && !matches!(e.kind, H::Temp(..) | H::MoveOut(_)) {
                    missed.push(e.span);
                }
            }, &mut |_| {});
            for sp in missed {
                b.errors.push(Diag::error(sp, "klc bug: a holder's use that X7 doesn't see (plan §38.36.6)"));
            }
        }
        b.frames.clear();
        let exit = b.exit;
        b.goto(exit);
        let held_pairs = if b.any_flow { b.held_pairs() } else { Vec::new() };
        let place_vars: BTreeSet<Var> = if b.any_flow { b.place_of.values().copied().chain(b.local_vs.iter().flatten().map(|x| x.1)).collect() } else { BTreeSet::new() };
        let mut bases = b.bases;
        bases.resize(b.vars.len(), None);
        Cfg {
            blocks: b.blocks,
            errors: b.errors,
            sites: b.site_spans,
            loop_sites: b.loop_sites,
            elem_sites: b.elem_sites,
            match_sites: b.match_sites,
            call_sites: b.call_sites,
            r5_sites: b.r5_sites,
            bases,
            temps: b.temps,
            move_sites: b.move_sites,
            rests: b.rests,
            temp_locals: b.temp_locals,
            per_loan: b.per_loan,
            lit_names: b.lit_names,
            local_var: b.local_var,
            held_pairs,
            place_vars,
            any_flow: b.any_flow,
        }
    }

    // ---- blocks and events ---------------------------------------------

    fn new_block(&mut self) -> BlockId {
        self.blocks.push(Block { evs: Vec::new(), succ: Vec::new() });
        self.blocks.len() - 1
    }

    /// The block being filled (a fresh unreachable one after a jump).
    fn here(&mut self) -> BlockId {
        match self.cur {
            Some(b) => b,
            None => {
                let b = self.new_block();
                self.cur = Some(b);
                b
            }
        }
    }

    fn emit(&mut self, ev: Ev) {
        let b = self.here();
        self.blocks[b].evs.push(ev);
    }

    /// An `Ev::Mark`, where code is reachable (no block is made for it).
    fn mark(&mut self, span: Span) {
        if let Some(b) = self.cur {
            self.blocks[b].evs.push(Ev::Mark(span));
        }
    }

    /// End the block with a jump to `to`.
    fn goto(&mut self, to: BlockId) {
        if let Some(b) = self.cur.take() {
            self.blocks[b].succ.push(to);
        }
    }

    /// End the block with a branch to each of `to`.
    fn branch(&mut self, to: &[BlockId]) {
        if let Some(b) = self.cur.take() {
            self.blocks[b].succ.extend_from_slice(to);
        }
    }

    /// A local gets a new value (a `let`, a loop variable, a binding): its
    /// slot is written (a view of the last value it had there, in a loop,
    /// must be done with), and it holds a value again.
    fn bind_local(&mut self, id: LocalId) {
        let p = Place::Path(Path { root: Root::Local(id), proj: Vec::new() });
        let span = self.f.locals[id].span;
        self.write(p.clone(), span, WriteKind::Rebind);
        self.emit(Ev::Init(p));
    }

    /// Keep the place `p` from changing until `release`: a read-only view
    /// of it, used then.
    fn hold(&mut self, p: &Place, span: Span) -> Option<Var> {
        match p {
            Place::Untracked => None,
            _ => Some(self.borrow(p.clone(), &Type::Str, span, false)),
        }
    }

    fn release(&mut self, g: Option<Var>, span: Span) {
        if let Some(g) = g {
            self.emit(Ev::Use(g, span));
        }
    }

    /// The variable of the view closure's capture `e` is in (a field of
    /// the body's receiver, at any depth below it), if it has one.
    fn capture_var<'e>(&self, e: &'e hir::Expr) -> Option<(Var, &'e hir::Expr)> {
        let mut x = e;
        loop {
            let H::Field(b, k) = &x.kind else { return None };
            if let H::Local(id) = b.kind {
                return self.capture_vars.get(&(id, *k)).map(|&v| (v, x));
            }
            x = b;
        }
    }

    /// The element path (milestone TH) from the captured value `cap` to
    /// `e`, made of elements of tuples holding views: exact if all of it
    /// is (else the elements down to the first step that isn't one).
    fn tuple_path(&self, e: &hir::Expr, cap: &hir::Expr) -> (Vec<u32>, bool) {
        let d = self.prog.defs();
        let mut steps = Vec::new();
        let mut x = e;
        while !std::ptr::eq(x, cap) {
            let H::Field(b, k) = &x.kind else { return (Vec::new(), false) };
            steps.push((*k as u32, crate::types::tuple_like(&b.ty, &d) && view_like(&b.ty, &d)));
            x = b;
        }
        steps.reverse();
        let n = steps.iter().take_while(|s| s.1).count();
        (steps[..n].iter().map(|s| s.0).collect(), n == steps.len())
    }

    /// Is `t` a view of a view struct (milestone V-b)?
    fn vs(&self, t: &Type) -> bool {
        crate::types::viewed_struct(t, &self.prog.defs()).is_some()
    }

    /// The variable a place through the view `v` is resolved by (milestone
    /// V-b, VB52, VB62): its place loans, where known.
    fn place_var(&self, v: Var) -> Var {
        self.place_of.get(&v).copied().unwrap_or(v)
    }

    /// The held loans of the view of a view struct in `v` (milestone V-b,
    /// plan §37.4.2), a snapshot; failing closed (VB39) where borrow.rs
    /// can't find them: an error, and the view's own loans.
    /// Milestone LT1b-2 (plan §38.30.3 R2, LD253, LD269, LD273): the
    /// narrowing of a part read at `path` of a value of type `ty`: walking
    /// through tuples, `Option`s and `Result`s to the first split
    /// two-lifetime declaration (the read's root: never below a
    /// one-lifetime declaration or a two-lifetime instance kept whole),
    /// the lifetimes of its leaves at, under or around the rest of the
    /// path; when that is one lifetime, the paths of all its leaves there.
    /// None otherwise: a part of both lifetimes, or of none.
    fn narrow_of(&self, ty: Option<&Type>, path: &[u32]) -> Option<Vec<Vec<u32>>> {
        if self.prog.lt_leaves.is_empty() {
            return None;
        }
        let d = self.prog.defs();
        let mut t = ty?.clone();
        let mut i = 0;
        let leaves = loop {
            if let Some(l) = self.prog.split_leaves(&t) {
                break l;
            }
            t = match &t {
                Type::Struct(sid) if d.structs[*sid].tuple => {
                    let k = *path.get(i)?;
                    i += 1;
                    d.structs[*sid].fields.get(k as usize)?.1.clone()
                }
                Type::Tagged(eid) if d.enums[*eid].generic.is_some() => {
                    let v = *path.get(i)?;
                    let k = *path.get(i + 1)?;
                    if v & VARIANT == 0 {
                        return None;
                    }
                    i += 2;
                    d.enums[*eid].variants.get((v & !VARIANT) as usize)?.fields.get(k as usize)?.clone()
                }
                _ => return None,
            };
        };
        let (base, rest) = path.split_at(i);
        let lts: BTreeSet<u8> = leaves.iter().filter(|(p, _)| p.starts_with(rest) || rest.starts_with(p)).map(|x| x.1).collect();
        let [k] = lts.into_iter().collect::<Vec<u8>>()[..] else { return None };
        Some(leaves.iter().filter(|x| x.1 == k).map(|(p, _)| base.iter().chain(p).copied().collect()).collect())
    }

    /// Milestone LT1b-2 (R3, LD257): a split result made per declared
    /// lifetime from `pf[j]`, what reaches its label, with its records.
    fn split_result(&mut self, ret: &Type, span: Span, name: &str, pf: [Vec<Var>; 2]) -> Var {
        let mut per = [0; 2];
        for (pj, fj) in per.iter_mut().zip(pf) {
            *pj = match self.call_result(ret, span, name, fj) {
                Some(x) => x,
                None => self.static_var(),
            };
        }
        let d = self.temp();
        self.emit(Ev::Copy { dst: d, srcs: per.to_vec() });
        self.emit(Ev::Valid { dst: d, ty: ret.clone() });
        self.emit(Ev::Records { dst: d, ty: ret.clone(), per });
        d
    }

    /// Milestone LT1b-2 (R3, LD256): what the split value `base` (of the
    /// declaration type `ty`) holds at the lifetimes `lts`: `base` itself
    /// for both, a variable narrowed to the records of their leaves
    /// (`Ev::Part`'s narrowing, defined here) for one, none for none.
    fn narrow_to(&mut self, base: Var, ty: &Type, lts: &BTreeSet<u8>) -> Var {
        if lts.len() >= 2 {
            return base;
        }
        let Some(leaves) = self.prog.split_leaves(ty) else { return base };
        if lts.is_empty() {
            return self.static_var();
        }
        let paths: Vec<Vec<u32>> = leaves.iter().filter(|x| lts.contains(&x.1)).map(|x| x.0.clone()).collect();
        let n = self.temp();
        self.set_base(n, base);
        self.emit(Ev::Copy { dst: n, srcs: vec![base] });
        self.emit(Ev::Part { dst: n, src: base, path: Vec::new(), exact: true, narrow: Some(paths) });
        n
    }

    /// The parts of lifetime `k` of a split declaration `ty`, for
    /// messages (milestone LT1b-2): `t.x`, `t.{x, z}`.
    fn lt_parts(&self, ty: &Type, k: u8, name: &str) -> String {
        let fs = self.prog.split_leaves(ty).map_or_else(Vec::new, |l| lt_part_names(self.prog, ty, l, k));
        format!("`{}`", parts_text(name, &fs))
    }

    /// F4 (milestone LT1+, plan §38.35): the `Ev::Flow`s of a direct call of
    /// the flowing `g`. Each parameter whose type reaches a view through a
    /// writable step is a destination: a writable view (its target's
    /// lifetimes, `held`) or a value holding one (its own). Its sources are
    /// every argument set whose lifetime outlives one of the destination's
    /// (LT1's routing, LD33): an argument's own value, and what a view of a
    /// view struct holds (its held snapshot). Without `Regions`, every view
    /// argument (fail closed).
    #[allow(clippy::too_many_arguments)]
    fn flow_call(&mut self, g: usize, params: &[Type], args: &'a [hir::Expr], arg_vars: &[(usize, Var)], held_lend: &[(Var, Var)], span: Span, name: &str, inst: Option<&'a crate::names::regions::FnRegions>) {
        let d = self.prog.defs();
        let gf = &self.prog.funcs[g];
        // (A callee given a plain view, milestone LT2u G5: its instance's
        // regions, the class labels its destinations and sources carry.)
        let r = inst.or_else(|| gf.inst.as_ref().map_or(gf, |(t, _)| &self.prog.funcs[*t]).regions.as_deref());
        let held_of = |v: Var| held_lend.iter().find(|x| x.0 == v).map(|x| x.1);
        for &(i, v) in arg_vars {
            let pt = params.get(i).unwrap_or(&args[i].ty);
            let ptr = matches!(pt, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut));
            if !ptr && !crate::types::holds_writable(pt, &d) {
                continue;
            }
            // (A writable view's destinations are its target's positions,
            // `held`; a writable slice's elements too where they are held
            // (the built review's MINOR 1), else its own labels.)
            let dest: Vec<u32> = match r {
                Some(r) if ptr && r.held.get(i).is_some_and(|h| !h.is_empty()) => r.held[i].clone(),
                Some(r) => r.own.get(i).cloned().unwrap_or_default(),
                None => Vec::new(),
            };
            let mut from: Vec<Var> = Vec::new();
            for &(j, w) in arg_vars {
                match r {
                    Some(r) => {
                        let reach = |ls: Option<&Vec<u32>>| ls.is_some_and(|ls| dest.iter().any(|&x| r.reaches_label(ls, x)));
                        if reach(r.own.get(j)) {
                            from.push(w);
                        }
                        if reach(r.held.get(j)) {
                            from.push(held_of(w).unwrap_or(w));
                        }
                    }
                    None => {
                        from.push(w);
                        if let Some(h) = held_of(w) {
                            from.push(h);
                        }
                    }
                }
            }
            let mut lent = vec![v];
            lent.extend(held_of(v));
            let callee = crate::jlib::shown_j(name);
            self.emit_flow(lent, from, span, false, Some(callee));
        }
    }

    /// `Ev::Flow` (milestone LT1+, plan §38.35 F2), with the held snapshots
    /// known here (`held_of`'s, the view locals', the parameters'): each
    /// (view, snapshot) pair, for the link.
    fn emit_flow(&mut self, lent: Vec<Var>, from: Vec<Var>, span: Span, store: bool, callee: Option<String>) {
        self.any_flow = true;
        self.emit(Ev::Flow { lent, from, span, store, callee });
    }

    /// F2's link (milestone LT1+): each view and its held snapshot.
    fn held_pairs(&self) -> Vec<(Var, Var)> {
        let mut held: Vec<(Var, Var)> = self.held_of.iter().map(|(v, h)| (*v, *h)).collect();
        for (id, x) in self.local_vs.iter().enumerate() {
            if let Some((h, pl)) = x {
                held.push((*pl, *h));
                if let Some(v) = self.local_var[id] {
                    held.push((v, *h));
                }
            }
        }
        held.sort_unstable();
        held.dedup();
        held
    }

    /// `Ev::Fresh(v)`, in a program with a view struct (Vbf-22).
    fn fresh(&mut self, v: Var) {
        if self.any_vs {
            self.emit(Ev::Fresh(v));
        }
    }

    fn held_or_fail(&mut self, v: Var, span: Span, t: &Type) -> Var {
        let h = match self.held_of.get(&v) {
            Some(&h) => h,
            None => {
                let shown = crate::types::viewed_struct(t, &self.prog.defs()).map_or_else(|| self.prog_show(t), |s| self.prog_show(&s));
                self.emit(Ev::HeldUnknown(span, shown, false));
                v
            }
        };
        let t = self.temp();
        self.emit(Ev::Copy { dst: t, srcs: vec![h] });
        t
    }

    /// The local `id`, a view of a view struct, gets the value `v`
    /// (milestone V-b, VB53, VB58): its hidden held and place variables
    /// get `v`'s, or `v`'s own loans where those are unknown (never none).
    fn vs_assign(&mut self, id: LocalId, v: Option<Var>) {
        let Some((h, pl)) = self.local_vs[id] else { return };
        let (hs, ps) = match v {
            Some(v) => (self.held_of.get(&v).copied().unwrap_or(v), self.place_var(v)),
            None => {
                self.emit(Ev::Clear(h));
                self.emit(Ev::Clear(pl));
                return;
            }
        };
        self.emit(Ev::Copy { dst: h, srcs: vec![hs] });
        if v == Some(hs) {
            self.fresh(h);
        }
        self.emit(Ev::Copy { dst: pl, srcs: vec![ps] });
    }

    /// A join's result variable `r` of type `t` (an `if`, a `match`, a
    /// `loop`'s `break`s): for a view of a view struct, hidden held and
    /// place variables of its own (milestone V-b, VB53, VB58).
    fn vs_join_var(&mut self, r: Option<Var>, t: &Type) {
        if let Some(r) = r
            && self.vs(t)
        {
            let h = self.temp();
            let pl = self.temp();
            self.held_of.insert(r, h);
            self.place_of.insert(r, pl);
        }
    }

    fn set_base(&mut self, dst: Var, base: Var) {
        if self.bases.len() <= dst {
            self.bases.resize(dst + 1, None);
        }
        self.bases[dst] = Some(base);
    }

    fn temp(&mut self) -> Var {
        self.vars.push(None);
        self.vars.len() - 1
    }

    /// A view variable with no loans.
    fn static_var(&mut self) -> Var {
        let v = self.temp();
        self.emit(Ev::Clear(v));
        v
    }

    fn site(&mut self, span: Span, tag: u8) -> u32 {
        let n = self.site_spans.len() as u32;
        let id = *self.sites.entry((span.lo, span.hi, tag)).or_insert(n);
        if id == n {
            self.site_spans.push(span);
        }
        id
    }

    fn defer(&self) -> Option<Span> {
        self.in_defer
    }

    fn read(&mut self, place: Place, span: Span, deep: bool) {
        let defer = self.defer();
        self.emit(Ev::Read { place, span, deep, defer });
    }

    fn write(&mut self, place: Place, span: Span, what: WriteKind) {
        let defer = self.defer();
        self.emit(Ev::Write { place, span, what, defer });
    }

    /// A new view of `place`, of type `ty`.
    fn borrow(&mut self, place: Place, ty: &Type, span: Span, reserved: bool) -> Var {
        self.place_rule(&place, span);
        self.cover_placed();
        if let Place::Untracked = place {
            if self.active {
                return self.untracked(span);
            }
            let dst = self.temp();
            self.emit(Ev::Clear(dst));
            return dst;
        }
        let dst = self.temp();
        let write = matches!(ty, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut));
        let site = self.site(span, 0);
        let defer = self.defer();
        if let Place::View(v, _) = place {
            self.set_base(dst, v);
        }
        self.emit(Ev::Borrow { dst, site, place, write, span, reserved, defer, opaque: false, clamp: false });
        dst
    }

    // ---- statements ------------------------------------------------------

    fn block(&mut self, b: &'a hir::Block, mode: Mode) -> Option<Var> {
        self.block_of(b, mode, false)
    }

    /// A block; the function's body (`body`) runs every frame's items
    /// (its tail's temporaries, its deferred statements and locals, the
    /// parameters) where it ends, in the order the code runs them (the
    /// review's B1: interleaved, as at a `return`).
    fn block_of(&mut self, b: &'a hir::Block, mode: Mode, body: bool) -> Option<Var> {
        let tail_ok = std::mem::take(&mut self.tail_ok);
        self.push_frame(FrameKind::Block);
        for s in &b.stmts {
            self.stmt(s);
        }
        // The last expression's temporaries are dropped after its value is
        // taken, before the block's locals (Rust 2024, plan §27.3.5).
        self.push_frame(FrameKind::Temp(DropAt::Tail));
        self.hold_ok = tail_ok;
        if body && !tail_ok && self.holder(&self.f.ret) {
            self.use_what = Some(format!("it is returned, and the result is `{}` (`'static`)", self.prog_show(&self.f.ret)));
        }
        let v = b.tail.as_ref().and_then(|t| self.expr(t, mode));
        self.hold_ok = false;
        if let Some(t) = &b.tail {
            self.consume(t);
        }
        let end = if b.end == Span::default() { b.tail.as_ref().map_or(self.cur_span, |t| t.span) } else { b.end };
        if body {
            self.mark(body_end(self.f));
            self.cur_span = end;
            self.run_frames(0, None, None);
            self.cur_span = end;
            return v;
        }
        self.cur_span = end;
        self.pop_frame();
        self.cur_span = end;
        self.pop_frame();
        v
    }

    fn deferred(&mut self, s: &'a Stmt) {
        let saved = self.in_defer.replace(stmt_span(s));
        self.stmt(s);
        self.in_defer = saved;
    }

    // ---- frames: deferred statements and drops (milestone A) -------------

    fn push_frame(&mut self, kind: FrameKind) {
        self.frames.push(Frame { items: Vec::new(), kind });
    }

    /// The innermost frame ends where it is: its items run, last first.
    fn pop_frame(&mut self) {
        let k = self.frames.len() - 1;
        self.run_frames(k, None, None);
        self.frames.pop();
    }

    /// The items of the frames from `depth` out, innermost first, each
    /// frame's last first: for a jump out of them (`exit`, with `at` for
    /// messages), or a frame's own end (`exit` None). The frames stay (code
    /// after the jump in the same scope is built as well).
    fn run_frames(&mut self, depth: usize, exit: Option<hir::ExitId>, at: Option<DropAt>) {
        self.after_defer = None;
        for k in (depth..self.frames.len()).rev() {
            self.run_frame(k, exit, at);
        }
        self.after_defer = None;
    }

    /// The items of frame `k` alone, its last first (`run_frames`).
    fn run_frame(&mut self, k: usize, exit: Option<hir::ExitId>, at: Option<DropAt>) {
        let items = self.frames[k].items.clone();
        let at = at.unwrap_or(match self.frames[k].kind {
            FrameKind::Params | FrameKind::Block => DropAt::Block,
            FrameKind::Arm => DropAt::Arm,
            FrameKind::Temp(at) => at,
        });
        for it in items.iter().rev() {
            match it {
                // (The drops after it are still at the exit: the tools
                // verification's N2.)
                Item::Defer(s) => {
                    let span = self.cur_span;
                    self.deferred(s);
                    self.cur_span = span;
                    self.after_defer = Some(stmt_span(s));
                }
                Item::Local(id) => {
                    let p = Path { root: Root::Local(*id), proj: Vec::new() };
                    let ty = self.f.locals[*id].ty.clone();
                    let span = self.cur_span;
                    let what = format!("`{}`", self.f.locals[*id].name);
                    self.drop_point(Owner::Local(*id), Some(p), exit, span, at, &ty, &what);
                }
                Item::Temp(t) => {
                    let p = Path { root: Root::Temp(*t), proj: Vec::new() };
                    let (ty, tspan) = self.temps.get(t).map(|(_, ty, s)| (ty.clone(), *s)).unwrap_or((Type::Error, Span::default()));
                    self.drop_point(Owner::Temp(*t), Some(p), exit, tspan, at, &ty, "this temporary");
                }
                Item::Rest(ty, span, v) => {
                    self.drop_uses(ty, *v, *span, true);
                    self.drop_call(ty, *span, "what the arm leaves of the value it matched", at)
                }
            }
        }
    }

    /// An automatic drop point (milestone A, plan §27.5): the analysis's
    /// event, a deep write of the place for the loans, and, when the type
    /// may run a user `Drop`, a call.
    #[allow(clippy::too_many_arguments)]
    fn drop_point(&mut self, owner: Owner, path: Option<Path>, exit: Option<hir::ExitId>, span: Span, at: DropAt, ty: &Type, what: &str) {
        if self.cur.is_none() {
            return;
        }
        if let Some(p) = &path {
            self.write(Place::Path(p.clone()), span, WriteKind::Drop(at));
        }
        // (Milestone V-b, VB56, VB61: a view struct's drop that runs code
        // uses and lends its views.)
        let v = match owner {
            Owner::Local(id) => self.local_var[id],
            Owner::Temp(t) => self.temp_vars.get(&t).copied(),
            Owner::Assign(_) => None,
        };
        self.drop_uses(ty, v.or(Some(usize::MAX)), span, false);
        let call = self.drop_call_name(ty, what, at);
        let id = self.drop_ids;
        self.drop_ids += 1;
        let after = self.after_defer;
        let held = self.drop_held.take();
        self.emit(Ev::Drop { id, owner, path, exit, span, call, after, held });
    }

    /// The drop of a value of type `ty` (in `v`) holding a view struct
    /// whose drop glue reaches an `impl Drop` (milestone V-b, plan §37.7.3,
    /// VB33, VB56, VB60): a use of its views, and a `LendHeld` of its
    /// loans, as a `var self` call's. (`usize::MAX`: its variable unknown,
    /// failing closed.)
    fn drop_uses(&mut self, ty: &Type, v: Option<Var>, span: Span, direct: bool) {
        let d = self.prog.defs();
        // (Milestone LT2x, X8, LD564: a holder `box dyn`'s drop is a use of
        // what it holds: its glue is unknown.)
        let held = crate::types::holds_held(ty, &d) || (self.active && matches!(ty, Type::DynPtr(_, View::Own)));
        if self.cur.is_none() || !held || !crate::types::drop_runs_code(ty, &d) {
            return;
        }
        let v = match v {
            Some(v) if v != usize::MAX => v,
            _ => {
                let shown = self.prog_show(ty);
                self.emit(Ev::HeldUnknown(span, shown, false));
                return;
            }
        };
        if direct {
            let t = self.temp();
            self.emit(Ev::Copy { dst: t, srcs: vec![v] });
            self.emit(Ev::Use(t, span));
            self.write(Place::View(t, Vec::new()), span, WriteKind::LendHeld);
        } else {
            // (With the `Ev::Drop` that follows, the variable itself: used
            // only where it drops something, drops.rs says, so a value
            // moved out keeps no loan alive to its scope's end.)
            self.drop_held = Some(v);
        }
    }

    /// A drop of a value of type `ty` that may run a user `Drop` is a call
    /// (milestone A, plan §27.5, the review's B1), where it drops anything.
    fn drop_call(&mut self, ty: &Type, span: Span, what: &str, at: DropAt) {
        if self.cur.is_none() {
            return;
        }
        if let Some(name) = self.drop_call_name(ty, what, at) {
            self.emit(Ev::Call(span, name));
        }
    }

    /// The name of the call that dropping a `ty` is, if it may run a user
    /// `Drop`, for messages.
    fn drop_call_name(&self, ty: &Type, what: &str, at: DropAt) -> Option<String> {
        let d = self.prog.defs();
        if let Some(i) = crate::types::runs_user(&[TraitId::Drop], ty, &d) {
            let i = if i.starts_with("the ") { i } else { format!("the {i}") };
            let when = match at {
                DropAt::Block => "at the end of its block",
                DropAt::Return => "at the `return`",
                DropAt::Break => "at the `break`",
                DropAt::Continue => "at the `continue`",
                DropAt::Arm | DropAt::ArmBody => "at the end of its `match` arm",
                DropAt::Stmt => "at the end of the statement",
                DropAt::Tail => "at the end of the block",
                DropAt::Cond => "after the condition",
                DropAt::Guard => "after the guard",
            };
            return Some(format!("{DROP_CALL}{i} that dropping {what} runs here, {when}"));
        }
        None
    }

    /// The local owners the place or view `x` is made from, by its form
    /// (`roots_of`), through the view locals made from them (milestone A,
    /// for the escape warning).
    fn owner_roots(&self, x: &hir::Expr, calls: bool) -> Vec<LocalId> {
        let base = |id: LocalId, c: bool| {
            if self.owner_local(id) {
                vec![id]
            } else {
                self.view_roots.get(&id).map_or(Vec::new(), |(form, all, _)| if c { all.clone() } else { form.clone() })
            }
        };
        let mut out = Vec::new();
        roots_of(self.prog, x, calls, &base, &mut out);
        out
    }

    /// How many blocks are open (milestone A: a view local's value given
    /// at the depth of its `let` replaces what it viewed).
    fn block_depth(&self) -> usize {
        self.frames.iter().filter(|f| f.kind == FrameKind::Block).count()
    }

    /// A raw pointer kept (in a `let`, an assignment) that was made from a
    /// view of a temporary that owns: the temporary is dropped at the
    /// statement's end (milestone A, plan §27.6). (One made from the owning
    /// temporary itself takes it, AD9.)
    fn raw_of_temp(&mut self, x: &hir::Expr) {
        let x = strip(x);
        let (H::Retype(y) | H::Cast(y)) = &x.kind else { return };
        if !matches!(x.ty, Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw)) || !matches!(strip(y).kind, H::Slice(..) | H::AddrOf(_) | H::Field(..) | H::Index(..) | H::Retype(_)) {
            return;
        }
        let mut r = strip(y);
        while let H::Slice(b, ..) | H::AddrOf(b) | H::Field(b, _) | H::Index(b, _) | H::Retype(b) | H::Deref(b) = &r.kind {
            r = strip(b);
        }
        if !is_place(r) && self.owning_temp(r, Mode::Value) {
            self.errors.push(
                Diag::warning(x.span, "this temporary is dropped at the end of the statement, and the raw pointer made from it would point at freed memory")
                    .note(Some(r.span), "the temporary")
                    .help("keep the value in a variable (`let s = ...;`) and make the raw pointer from that"),
            );
        }
    }

    /// A raw pointer is made from `x` (milestone A, plan §27.6).
    fn escape_of(&mut self, x: &hir::Expr, span: Span) {
        for local in self.owner_roots(x, true) {
            self.emit(Ev::Escape { local, span });
        }
    }

    /// `x` given to a C function or a function value that returns a raw
    /// pointer: an escape of what it views by its form (`roots_of`).
    fn escape_by_form(&mut self, x: &hir::Expr, span: Span) {
        for local in self.owner_roots(x, false) {
            self.emit(Ev::Escape { local, span });
        }
    }

    /// Does local `id` own something it is dropped for (milestone A)?
    fn owner_local(&self, id: LocalId) -> bool {
        self.owner_type(&self.f.locals[id].ty)
    }

    fn owner_type(&self, t: &Type) -> bool {
        let d = self.prog.defs();
        // (A view instance that owns is both: milestone V-a, plan §32.8.2.)
        !matches!(t, Type::Never | Type::Error | Type::Unit) && crate::types::owner_value(t, &d)
    }

    /// The place `p` was given the value of `x`: the parts of it that are
    /// empty (`[]`, `null`, a literal's empty owners) hold nothing
    /// (milestone A, plan §27.4), and `alloc`'s target is zeroed.
    fn empty_parts(&mut self, p: &Path, x: &hir::Expr) {
        let d = self.prog.defs();
        let mut out = Vec::new();
        empty_paths(strip(x), &d, &mut Vec::new(), &mut out);
        for proj in out {
            let mut q = p.clone();
            q.proj.extend(proj);
            self.emit(Ev::Empty(q));
        }
    }

    /// The temporary root of the expression `e` (by its address: each
    /// expression of the tree is one temporary, made again each time it
    /// runs).
    fn temp_root(&mut self, e: &'a hir::Expr) -> u32 {
        let key = e as *const hir::Expr as usize;
        if let Some(&id) = self.temp_ids.get(&key) {
            return id;
        }
        let id = self.site_spans.len() as u32;
        self.site_spans.push(e.span);
        self.temp_ids.insert(key, id);
        id
    }

    /// Is the value of `e` (evaluated in `mode`) a temporary that owns
    /// something and is dropped where its scope ends unless it is consumed
    /// (milestone A, plan §27.3.5)? Not a place, an empty value, a view, or
    /// (read only, `print({ s })`) a block whose value is a place's.
    fn owning_temp(&self, e: &hir::Expr, mode: Mode) -> bool {
        let d = self.prog.defs();
        !is_place(e) && !matches!(e.ty, Type::Never | Type::Error | Type::Unit) && crate::types::owner_value(&e.ty, &d) && !empty_value(e, &d) && !(mode == Mode::Read && aliases(e))
    }

    /// `e` was evaluated: if it is an owning temporary, it is held from
    /// here, in the innermost temporary scope.
    fn made(&mut self, e: &'a hir::Expr, mode: Mode) {
        if self.cur.is_none() || !self.owning_temp(e, mode) {
            return;
        }
        let id = self.temp_root(e);
        self.temps.insert(id, (e as *const hir::Expr as usize, e.ty.clone(), e.span));
        self.emit(Ev::Init(Place::Path(Path { root: Root::Temp(id), proj: Vec::new() })));
        let k = self.frames.iter().rposition(|f| matches!(f.kind, FrameKind::Temp(_))).unwrap_or(self.frames.len() - 1);
        self.frames[k].items.push(Item::Temp(id));
    }

    /// The value of the place `e` (of a local) was moved out: it is held
    /// from here as a temporary, in the innermost temporary scope, until
    /// it is consumed (milestone A, AD34, the core review's M4).
    fn in_flight(&mut self, e: &'a hir::Expr) {
        if self.cur.is_none() || !self.owner_type(&e.ty) {
            return;
        }
        let id = self.temp_root(e);
        self.temps.insert(id, (e as *const hir::Expr as usize, e.ty.clone(), e.span));
        self.emit(Ev::Init(Place::Path(Path { root: Root::Temp(id), proj: Vec::new() })));
        let k = self.frames.iter().rposition(|f| matches!(f.kind, FrameKind::Temp(_))).unwrap_or(self.frames.len() - 1);
        self.frames[k].items.push(Item::Temp(id));
    }

    /// The value of `e`, evaluated before, is consumed here (moved into a
    /// `let`, an argument, a literal, ...): an owning temporary (or a
    /// local's value in flight) is no longer the temporary scope's to
    /// drop.
    fn consume(&mut self, e: &'a hir::Expr) {
        let e = strip(e);
        let key = e as *const hir::Expr as usize;
        let Some(&id) = self.temp_ids.get(&key) else { return };
        if !self.temps.contains_key(&id) {
            return;
        }
        let mid = self.moves;
        self.moves += 1;
        self.move_sites.insert(mid, MoveSite::Temp);
        self.emit(Ev::Consume { path: Path { root: Root::Temp(id), proj: Vec::new() }, id: mid });
    }

    fn stmt(&mut self, s: &'a Stmt) {
        if let Stmt::Defer(inner) = s {
            let k = self.frames.iter().rposition(|f| f.kind == FrameKind::Block).unwrap();
            self.frames[k].items.push(Item::Defer(inner));
            return;
        }
        let span = stmt_span(s);
        self.cur_span = span;
        self.push_frame(FrameKind::Temp(DropAt::Stmt));
        self.stmt_inner(s);
        // (Debug builds: what `place` reached and no form covered stays
        // uncovered: the coverage walk reports it.)
        self.placed.clear();
        self.cur_span = span;
        self.pop_frame();
        // A local that owns is dropped where its block ends; a method's
        // temporary receiver (`self$T.f$`) where its statement ends (plan
        // §27.3.5, the review's M2), and so is an owner lent out of a
        // branch (`lent$`, hoist.rs, the core review's M3).
        if let Stmt::Let(id, _) = s
            && self.owner_local(*id)
        {
            let at = if self.f.locals[*id].name.starts_with("self$") || self.f.locals[*id].name == "lent$" {
                self.temp_locals.insert(*id);
                // The temporary scope around the hidden block.
                let top = self.frames.len() - 1;
                self.frames[..top].iter().rposition(|f| matches!(f.kind, FrameKind::Temp(_))).unwrap_or(top)
            } else {
                self.frames.iter().rposition(|f| f.kind == FrameKind::Block).unwrap()
            };
            self.frames[at].items.push(Item::Local(*id));
        }
    }

    fn stmt_inner(&mut self, s: &'a Stmt) {
        match s {
            Stmt::Let(id, x) => {
                self.raw_of_temp(x);
                // Milestone E's `insert`/`remove`/`swap_remove` take their
                // receiver's view first (Rust's order) as a call's argument
                // takes it: reserved until the `append` or the library call
                // that uses it, so the arguments may read the place but not
                // write it (Rust's two-phase borrow; the E verification's
                // MAJOR 2, check/dyn_methods.rs).
                self.reserve_next = self.f.locals[*id].name == "vec$" && matches!(x.kind, H::AddrOf(_));
                if self.f.locals[*id].name == "vec$"
                    && let H::AddrOf(t) = &strip(x).kind
                {
                    self.vec_places.insert(*id, t);
                }
                // (Milestone LT2x: W1, a holder given to a local; W4's
                // `insert` takes its receiver's view first, into `vec$`.)
                self.hold_ok = self.holder_local(*id);
                self.place_ok = self.f.locals[*id].name == "vec$" && self.receiver_holder(x).is_some();
                let v = self.expr(x, Mode::Value);
                self.hold_ok = false;
                self.place_ok = false;
                self.reserve_next = false;
                self.consume(x);
                match self.local_var[*id] {
                    Some(lv) => {
                        // A view instance that owns (milestone V-a, plan
                        // §32.8.2): an owner too, bound as one.
                        if self.owner_local(*id) {
                            self.bind_local(*id);
                        }
                        let srcs = v.into_iter().collect();
                        self.emit(Ev::Copy { dst: lv, srcs });
                        self.vs_assign(*id, v);
                        let (form, all) = (self.owner_roots(x, false), self.owner_roots(x, true));
                        let depth = self.block_depth();
                        self.view_roots.insert(*id, (form, all, depth));
                    }
                    None => {
                        self.bind_local(*id);
                        let p = Path { root: Root::Local(*id), proj: Vec::new() };
                        self.empty_parts(&p, x);
                    }
                }
            }
            Stmt::Assign(p, x, _) => {
                if let H::Local(_) = p.kind {
                    self.mark(p.span);
                }
                // (Milestone LT2x: W1, a holder given to a local; else, for
                // X7's message, where it goes.)
                if cfg!(debug_assertions) && self.active {
                    // (The assignment's target, a W1 or W4 store: no use.)
                    let seen = &mut self.seen_holders;
                    crate::own::walk_expr(p, &mut |x| {
                        if crate::types::holder_type(&x.ty) {
                            seen.insert(x as *const hir::Expr as usize);
                        }
                    }, &mut |_| {});
                }
                match &p.kind {
                    H::Local(id) => self.hold_ok = self.holder_local(*id),
                    H::Global(g) => self.use_what = Some(format!("it is stored in the top-level variable `{}`, which holds only `'static` values", crate::names::shown(&self.prog.globals[*g].name))),
                    _ => self.use_what = Some(format!("it is stored in {}, which holds only `'static` values", place_text(p, self.f, self.prog).map_or("this place".to_string(), |t| format!("`{t}`")))),
                }
                let v = self.expr(x, Mode::Value);
                self.hold_ok = false;
                self.use_what = None;
                // (W4: a str stored into an element of a holder local joins
                // its loans when own.rs judges it non-static, LD557.)
                if self.active
                    && let H::Index(b, _) = &p.kind
                    && let H::Local(h) = strip(b).kind
                    && self.holder_local(h)
                    && let (Some(hv), Some(xv)) = (self.local_var[h], v)
                    && self.hinfo.nonstatic.contains(&(x.span.lo, x.span.hi))
                {
                    self.emit(Ev::Copy { dst: hv, srcs: vec![hv, xv] });
                }
                if let H::Local(id) = p.kind
                    && let Some(lv) = self.local_var[id]
                {
                    // A view instance that owns (milestone V-a): its old
                    // value is dropped, as an owner's.
                    if self.owner_local(id) && self.cur.is_some() {
                        let pl = Place::Path(Path { root: Root::Local(id), proj: Vec::new() });
                        self.consume(x);
                        self.write(pl.clone(), p.span, WriteKind::Assign);
                        // (Milestone V-b, VB56: the old value's drop.)
                        self.drop_uses(&p.ty, Some(lv), p.span, false);
                        let call = self.drop_call_name(&p.ty, "the old value", DropAt::Stmt);
                        let did = self.drop_ids;
                        self.drop_ids += 1;
                        let path = Some(Path { root: Root::Local(id), proj: Vec::new() });
                        let held = self.drop_held.take();
                        self.emit(Ev::Drop { id: did, owner: Owner::Assign(p as *const hir::Expr as usize), path, exit: None, span: p.span, call, after: None, held });
                        self.emit(Ev::Init(pl));
                    } else if self.cur.is_some() && crate::types::holds_held(&p.ty, &self.prog.defs()) {
                        // A view struct's place is written (milestone V-b,
                        // Vbf-7): a live `&lx` would read what it held. (And a
                        // rule 1 owner's that doesn't drop, `[2]S`, or a tuple
                        // holding one: milestone LT-S, LTSf-7.)
                        let pl = Place::Path(Path { root: Root::Local(id), proj: Vec::new() });
                        self.write(pl, p.span, WriteKind::Assign);
                    }
                    let srcs = v.into_iter().collect();
                    self.emit(Ev::Copy { dst: lv, srcs });
                    self.vs_assign(id, v);
                    // What the view local views now (the review's MINOR 2:
                    // not what its `let` gave it).
                    let (form, all) = (self.owner_roots(x, false), self.owner_roots(x, true));
                    let depth = self.block_depth();
                    let e = self.view_roots.entry(id).or_insert((Vec::new(), Vec::new(), usize::MAX));
                    if e.2 == depth {
                        (e.0, e.1) = (form, all);
                    } else {
                        for (old, new) in [(&mut e.0, form), (&mut e.1, all)] {
                            for l in new {
                                if !old.contains(&l) {
                                    old.push(l);
                                }
                            }
                        }
                    }
                    return;
                }
                // An element of a tuple holding views (milestone Q): the
                // variable keeps the loans it had (its other elements) and
                // gets the new value's.
                if let Some(root) = tuple_root(p, &self.prog.defs())
                    && let H::Local(id) = root.kind
                    && let Some(lv) = self.local_var[id]
                {
                    let pl = self.place(p);
                    // A part that owns (of a view instance, milestone V-a, the
                    // built core review's BLOCKER 2): the new value is the
                    // place's now, and the old one is dropped, as below.
                    let owner = self.owner_type(&p.ty) && self.cur.is_some();
                    if owner {
                        self.consume(x);
                    }
                    self.write(pl.clone(), p.span, WriteKind::Assign);
                    if owner {
                        let path = match &pl {
                            Place::Path(q) if matches!(q.root, Root::Local(_) | Root::Temp(_)) => Some(q.clone()),
                            _ => None,
                        };
                        // (Milestone V-b, VB56: the old value's drop.)
                        self.drop_uses(&p.ty, Some(lv), p.span, false);
                        let call = self.drop_call_name(&p.ty, "the old value", DropAt::Stmt);
                        let did = self.drop_ids;
                        self.drop_ids += 1;
                        let held = self.drop_held.take();
                        self.emit(Ev::Drop { id: did, owner: Owner::Assign(p as *const hir::Expr as usize), path, exit: None, span: p.span, call, after: None, held });
                    }
                    // The new view is apart from the tuple's other elements
                    // (milestone TH), unless it is made from the element it
                    // replaces (`t.0 = next(t.0)`): loans.rs decides, by the
                    // tuple's value before.
                    let Some(at) = elem_path(p, root) else {
                        self.errors.push(Diag::error(p.span, "internal error: an element assigned that isn't a chain of a tuple's elements (milestone TH)"));
                        return;
                    };
                    let old = self.temp();
                    self.emit(Ev::Copy { dst: old, srcs: vec![lv] });
                    let d = self.prog.defs();
                    let write = view_writes(&p.ty, &d) || writes_besides(&root.ty, &at, &d);
                    let others = sibling_paths(&root.ty, &at, &d);
                    let leaves = leaf_paths(&root.ty, &d);
                    let mut srcs = vec![lv];
                    srcs.extend(v);
                    self.emit(Ev::Copy { dst: lv, srcs });
                    // A new value (milestone TH), made of the old one's other
                    // elements and the new view: loans.rs.
                    let name = self.f.locals[id].name.clone();
                    let ty = root.ty.clone();
                    self.emit(Ev::ElemAssign { new: v, old, tuple: lv, ty, at, others, leaves, write, span: x.span, name, in_leaf: false });
                    self.emit(Ev::Init(pl));
                    return;
                }
                // A place reached through a view of a view struct (milestone
                // V-b, plan §37.5): resolved through the view's place loans;
                // a view field written is the held write's (VB6).
                let d = self.prog.defs();
                let held = held_path(p, &d).filter(|_| self.view_like(&p.ty));
                // (Milestone LT-S, rule 3: inside a rule 1 owner reached
                // through a view, a static value only.)
                let lts_held = if held.is_none() && self.view_like(&p.ty) { held_path_lts(p, &d) } else { None };
                let mut lts_via: Option<(Var, &'a hir::Expr, Var)> = None;
                let (pl, hw) = match held {
                    Some((xs, path)) => {
                        let xv = self.view(xs);
                        let pl = Place::View(self.place_var(xv), field_projs(&path));
                        let h = self.held_or_fail(xv, p.span, &xs.ty);
                        let pv = self.place_var(xv);
                        (pl, Some((h, path, xs, pv)))
                    }
                    None => match lts_held {
                        Some((xs, _, projs, _)) => {
                            let xv = self.view(xs);
                            let pl = Place::View(self.place_var(xv), projs);
                            let h = self.held_or_fail(xv, p.span, &xs.ty);
                            let pv = self.place_var(xv);
                            lts_via = Some((h, xs, pv));
                            (pl, None)
                        }
                        None => (self.place(p), None),
                    },
                };
                // The value was in flight while the place was worked out
                // (milestone A: dropped at an exit there).
                self.consume(x);
                self.raw_of_temp(x);
                self.write(pl.clone(), p.span, WriteKind::Assign);
                if let Some((h, path, xs, pv)) = &hw {
                    self.held_writes(v, *h, path.clone(), p, x, xs, *pv);
                }
                if let (Some((h, xs, pv)), Some(v)) = (lts_via, v) {
                    let dest = place_text(p, self.f, self.prog).unwrap_or_else(|| "this place".to_string());
                    let holder = place_text(xs, self.f, self.prog).unwrap_or_else(|| "the view".to_string());
                    let ty = crate::types::viewed_struct(&xs.ty, &d).map_or_else(String::new, |t| crate::jlib::shown_j(&self.prog_show(&t)));
                    self.emit(Ev::HeldWrite { new: Some(v), via: h, path: Vec::new(), span: x.span, dest, src: place_text(strip(x), self.f, self.prog), holder, ty, static_only: true, leaf: None, target: None, view: Some(pv) });
                    // (Milestone LT1+, F7, LD514: a flow where F1 accepts it.)
                    self.emit_flow(vec![pv], vec![v], x.span, true, None);
                }
                // A store inside a rule 1 owner a local holds (milestone
                // LT-S, rule 3, LD64: `all[0].f = w`, `b.f = w`, `all[i] = s`).
                if hw.is_none()
                    && lts_via.is_none()
                    && let Some(v) = v
                    && let Some(op) = owner_place(p, &d)
                {
                    let ty = op.root.ty.clone();
                    self.leaf_store(op.id, &ty, op.at, v, x.span);
                }
                if let Some(v) = v {
                    self.emit(Ev::Use(v, x.span));
                }
                // The old value is dropped (milestone A, plan §27.3.4): after
                // the new one is stored, which the graph needn't tell apart.
                // Not through a raw pointer (`*r = v`, `(*r).f = v`,
                // `xs[i] = v` of a `[]raw T`): a store into memory the
                // program manages, as Rust's `ptr::write` (the core review's
                // M1, decided by Claude): C's, recycled or not yet
                // initialized memory holds no value to drop.
                if self.owner_type(&p.ty) && self.cur.is_some() && !matches!(pl, Place::Untracked) {
                    let path = match &pl {
                        Place::Path(q) if matches!(q.root, Root::Local(_) | Root::Temp(_)) => Some(q.clone()),
                        _ => None,
                    };
                    // The old value's drop (milestone V-b, VB56, VB61): at a
                    // place through a view of a view struct, it uses and
                    // lends that view's held loans at the place's part.
                    let old = match &hw {
                        Some((h, path, _, _)) => {
                            let t = self.temp();
                            self.emit(Ev::Copy { dst: t, srcs: vec![*h] });
                            if !path.is_empty() {
                                self.emit(Ev::Part { dst: t, src: *h, path: path.clone(), exact: true, narrow: None });
                            }
                            Some(t)
                        }
                        None => match &pl {
                            Place::Path(q) => match q.root {
                                Root::Local(id) => self.local_var[id],
                                _ => None,
                            },
                            _ => None,
                        },
                    };
                    self.drop_uses(&p.ty, old, p.span, false);
                    let call = self.drop_call_name(&p.ty, "the old value", DropAt::Stmt);
                    let id = self.drop_ids;
                    self.drop_ids += 1;
                    let held = self.drop_held.take();
                    self.emit(Ev::Drop { id, owner: Owner::Assign(p as *const hir::Expr as usize), path, exit: None, span: p.span, call, after: None, held });
                }
                self.emit(Ev::Init(pl.clone()));
                if let Place::Path(q) = &pl {
                    self.empty_parts(q, x);
                }
            }
            Stmt::CompoundAssign(_, p, x) => {
                self.expr(x, Mode::Value);
                let pl = self.place(p);
                self.write(pl, p.span, WriteKind::Assign);
            }
            Stmt::Defer(_) => unreachable!("`stmt` keeps deferred statements"),
            // A value nothing takes is a temporary (milestone A): dropped
            // at the statement's end.
            Stmt::Expr(x) => {
                self.expr(x, Mode::Value);
            }
        }
    }

    /// `swap` of two places holding views of a view struct's kind
    /// (milestone V-b, plan §37.5.3, VB8): two local places exchange their
    /// loans (each takes both: flow-sensitive, as a whole reassignment);
    /// through a view of a view struct, the place takes the other's value
    /// by the held write's rule (so only within one holder at one place).
    /// Is local `id`, `for`'s element view over `seq`, an F8 view of an
    /// owner's element that the held machinery doesn't follow (`ws:
    /// [dyn]str`; milestone LT1+, LT1p-c7)?
    fn f8_owner_elem(&self, seq: &hir::Expr, id: LocalId) -> bool {
        let d = self.prog.defs();
        d.f8 && crate::types::f8_ptr(&self.f.locals[id].ty, &d) && crate::types::viewed_struct(&seq.ty, &d).is_none()
    }

    fn swap_views(&mut self, a: &'a hir::Expr, b: &'a hir::Expr, va: Var, vb: Var) {
        let d = self.prog.defs();
        let (Type::Ptr(ta, _), Type::Ptr(_, _)) = (&a.ty, &b.ty) else { return };
        if !self.view_like(ta) {
            return;
        }
        // Two places of raw memory (milestone LT-S: lib/slice.kl's
        // `swap_at`, JD36's helpers, instantiated for rule 1's elements by
        // `insert`'s `rotate_in`): elements permuted within one leaf, which
        // no record tells apart. (A program can't make a raw pointer to a
        // value holding views: LD71.)
        if [a, b].iter().all(|x| matches!(&strip(x).kind, H::AddrOf(p) if through_raw_place(p))) {
            return;
        }
        // A side reached through a view with a rule 1 owner below it
        // (milestone LT-S, rule 3b, LD59: `swap(&p[0], &x)`, `p: *[dyn]S`):
        // a flow between holders, LT1+'s.
        for x in [a, b] {
            let through = match &strip(x).kind {
                H::AddrOf(p) => held_path_lts(p, &d).map(|h| h.0).or_else(|| held_path(p, &d).map(|h| h.0).filter(|w| crate::types::viewed_struct(&w.ty, &d).is_some_and(|t| !crate::types::view_struct(&t, &d)))),
                _ if crate::types::viewed_struct(&x.ty, &d).is_some_and(|t| !crate::types::view_struct(&t, &d)) => Some(x),
                _ => None,
            };
            if let Some(w) = through {
                let holder = place_text(w, self.f, self.prog).unwrap_or_else(|| "the view".to_string());
                let ty = crate::types::viewed_struct(&w.ty, &d).map_or_else(String::new, |t| crate::jlib::shown_j(&self.prog_show(&t)));
                self.errors.push(
                    Diag::error(x.span, format!("`swap` through `{holder}`, a view of a view-holding `{ty}`, would move its views between holders"))
                        .note(None, "whoever lent the view knows only the views it lent; a swap through it would give them views they don't know of (Kl doesn't follow an owner's views swapped through a view yet)")
                        .help("swap where the owner is a local, or assign through the view only static values"),
                );
                return;
            }
        }
        let (sa, sb) = (self.swap_side(a), self.swap_side(b));
        let held = matches!(sa, Some(Err(_))) || matches!(sb, Some(Err(_)));
        // (Milestone LT1+, LT1p-c7, the built review's B2: F8's pointees by
        // F8's own predicate, `swap(&a, &b)` of two `str` locals moving
        // their loans as a view struct's swap does.)
        if !crate::types::holds_held(ta, &d) && !(d.f8 && crate::types::f8_pointee(ta, &d)) && !held {
            return;
        }
        // The value each side had (before the swap's writes).
        #[allow(clippy::type_complexity)]
        let val = |me: &mut Self, s: &Option<Result<(Var, Option<(Type, Vec<u32>, String, bool)>), (&'a hir::Expr, Vec<u32>)>>, v: Var| -> Var {
            match s {
                // A whole local's value, or its part's (Vbf-19, Vbf-20: a copy
                // of what it was, with its records, as a read of it).
                Some(Ok((lv, at))) => {
                    let t = me.temp();
                    me.emit(Ev::Copy { dst: t, srcs: vec![*lv] });
                    // (Inside a leaf, milestone LT-S: inexact, LT0i's NIT 3.)
                    if let Some((_, at, _, in_leaf)) = at {
                        me.emit(Ev::Part { dst: t, src: *lv, path: at.clone(), exact: !*in_leaf, narrow: None });
                    }
                    t
                }
                Some(Err((w, path))) => {
                    let wv = me.view(w);
                    let h = me.held_or_fail(wv, w.span, &w.ty);
                    let t = me.temp();
                    me.emit(Ev::Copy { dst: t, srcs: vec![h] });
                    if !path.is_empty() {
                        me.emit(Ev::Part { dst: t, src: h, path: path.clone(), exact: true, narrow: None });
                    }
                    t
                }
                None => {
                    let shown = me.prog_show(&a.ty);
                    me.emit(Ev::HeldUnknown(a.span, shown, false));
                    v
                }
            }
        };
        // Two places of one local (Vbf-20: `swap(&h.a, &h.b)`): its loans stay
        // the union they are; its records about its parts are forgotten
        // (the parts change places), so the loans judge from here.
        if let (Some(Ok((la, _))), Some(Ok((lb, _)))) = (&sa, &sb)
            && la == lb
        {
            self.forget_facts(*la);
            return;
        }
        let (xa, xb) = (val(self, &sa, va), val(self, &sb, vb));
        for (side, other, dest) in [(&sa, xb, a), (&sb, xa, b)] {
            match side {
                // A whole local (Vbf-19): the other side's value, its loans
                // and its records (a copy of more than one source kept the
                // local's old records beside the new loans).
                Some(Ok((lv, None))) => self.emit(Ev::Copy { dst: *lv, srcs: vec![other] }),
                // A part of a local (Vbf-18): as an assignment to that
                // element (TH's), the new view checked apart from the
                // local's other parts.
                Some(Ok((lv, Some((rty, at, name, in_leaf))))) => {
                    let lv = *lv;
                    let old = self.temp();
                    self.emit(Ev::Copy { dst: old, srcs: vec![lv] });
                    let pty = match &dest.ty {
                        Type::Ptr(t, _) => (**t).clone(),
                        t => t.clone(),
                    };
                    let write = *in_leaf || view_writes(&pty, &d) || writes_besides(rty, at, &d);
                    let others = sibling_paths(rty, at, &d);
                    let leaves = leaf_paths(rty, &d);
                    self.emit(Ev::Copy { dst: lv, srcs: vec![lv, other] });
                    self.emit(Ev::ElemAssign { new: Some(other), old, tuple: lv, ty: rty.clone(), at: at.clone(), others, leaves, write, span: dest.span, name: name.clone(), in_leaf: *in_leaf });
                }
                Some(Err((w, path))) => {
                    let wv = self.view(w);
                    let h = self.held_or_fail(wv, w.span, &w.ty);
                    let dest_text = match &strip(dest).kind {
                        H::AddrOf(p) => place_text(p, self.f, self.prog).unwrap_or_else(|| "this place".to_string()),
                        _ => place_text(dest, self.f, self.prog).map_or_else(|| "this place".to_string(), |t| format!("*{t}")),
                    };
                    let holder = place_text(w, self.f, self.prog).unwrap_or_else(|| "the view".to_string());
                    let ty = crate::types::viewed_struct(&w.ty, &d).map_or_else(String::new, |t| crate::jlib::shown_j(&self.prog_show(&t)));
                    let pty = match &dest.ty {
                        Type::Ptr(t, _) => (**t).clone(),
                        t => t.clone(),
                    };
                    let leaf = single_leaf(&pty, &d);
                    let pv = self.place_var(wv);
                    self.emit(Ev::HeldWrite { new: Some(other), via: h, path: path.clone(), span: dest.span, dest: dest_text, src: None, holder, ty, leaf, static_only: false, target: crate::types::viewed_struct(&w.ty, &d), view: Some(pv) });
                    // (Milestone LT1+, F7: each side a store, a flow where F1
                    // accepts it.)
                    self.emit_flow(vec![pv], vec![other], dest.span, true, None);
                }
                None => {}
            }
        }
    }

    /// The variable `v` keeps its loans and loses TH's records about its
    /// parts (milestone V-b, Vbf-20): a copy of it with a static value
    /// beside (a copy of more than one source into a new variable starts
    /// with none), copied back; its origin is no longer exact (Vbf-22).
    fn forget_facts(&mut self, v: Var) {
        let s0 = self.static_var();
        let t = self.temp();
        self.emit(Ev::Copy { dst: t, srcs: vec![v, s0] });
        self.emit(Ev::Copy { dst: v, srcs: vec![t] });
        // (Vbf-22: its parts changed places, so where its views lie is no
        // longer exactly the part it was: a value made of them.)
        self.emit(Ev::Made { dst: v, srcs: Vec::new(), fields: Vec::new() });
    }

    /// One side of `swap` (milestone V-b): the variable of a local whose
    /// place it is, with the element path when it is a part of one (its
    /// root's type, the path, the local's name: Vbf-18), or the view of a
    /// view struct it is reached through and the part's path; None for
    /// anything else.
    #[allow(clippy::type_complexity)]
    fn swap_side(&self, x: &'a hir::Expr) -> Option<Result<(Var, Option<(Type, Vec<u32>, String, bool)>), (&'a hir::Expr, Vec<u32>)>> {
        let d = self.prog.defs();
        match &strip(x).kind {
            H::AddrOf(p) => {
                if let Some((w, path)) = held_path(p, &d) {
                    return Some(Err((w, path)));
                }
                // Inside a rule 1 owner a local holds (milestone LT-S, rule
                // 3c's case iii with the in-leaf flag).
                if let Some(op) = owner_place(p, &d) {
                    let lv = self.local_var[op.id]?;
                    return Some(Ok((lv, Some((op.root.ty.clone(), op.at, self.f.locals[op.id].name.clone(), true)))));
                }
                let root = tuple_root(p, &d).unwrap_or(p);
                match &strip(root).kind {
                    H::Local(id) => {
                        let lv = self.local_var[*id]?;
                        if std::ptr::eq(root, &**p) {
                            return Some(Ok((lv, None)));
                        }
                        // (A part not reached by a chain of elements: closed.)
                        let at = elem_path(p, root)?;
                        Some(Ok((lv, Some((root.ty.clone(), at, self.f.locals[*id].name.clone(), false)))))
                    }
                    _ => None,
                }
            }
            // `swap(p, q)` of views of view structs: their targets.
            _ if self.vs(&x.ty) => Some(Err((x, Vec::new()))),
            _ => None,
        }
    }

    /// The held write of `v` (the value of `x`) at the place `p`, `path`
    /// from the view of a view struct `xs` whose held loans are `h`
    /// (milestone V-b, plan §37.5.2, §37.5.3): a literal's view elements
    /// each at its own path, any other value at `p`'s.
    #[allow(clippy::too_many_arguments)]
    fn held_writes(&mut self, v: Option<Var>, h: Var, path: Vec<u32>, p: &hir::Expr, x: &hir::Expr, xs: &hir::Expr, pv: Var) {
        let d = self.prog.defs();
        let dest = place_text(p, self.f, self.prog).unwrap_or_else(|| "this field".to_string());
        let holder = place_text(xs, self.f, self.prog).unwrap_or_else(|| "the view".to_string());
        let ty = crate::types::viewed_struct(&xs.ty, &d).map_or_else(String::new, |t| crate::jlib::shown_j(&self.prog_show(&t)));
        let src = place_text(strip(x), self.f, self.prog);
        let parts = match v.and_then(|v| self.lit_fields.get(&v)) {
            Some(fs) if crate::types::view_struct(&p.ty, &d) => fs.clone(),
            _ => vec![(Vec::new(), v)],
        };
        for (sub, nv) in parts {
            let leaf = type_at(&p.ty, &sub, &d).and_then(|t| single_leaf(&t, &d));
            let mut at = path.clone();
            at.extend(sub);
            self.emit(Ev::HeldWrite { new: nv, via: h, path: at, span: x.span, dest: dest.clone(), src: src.clone(), holder: holder.clone(), ty: ty.clone(), leaf, static_only: false, target: crate::types::viewed_struct(&xs.ty, &d), view: Some(pv) });
            // (Milestone LT1+, F2: applied only where F1 makes it a flow.)
            if let Some(nv) = nv {
                self.emit_flow(vec![pv], vec![nv], x.span, true, None);
            }
        }
    }

    /// The place of the rule 1 owner `b` and a snapshot of what it holds
    /// (milestone LT-S, rule 4, invariant 30), for a view made of it: a
    /// local's (at its leaf's path), or through a view of a rule 4 target.
    fn owner_view_held(&mut self, b: &'a hir::Expr) -> Option<(Place, Var)> {
        let d = self.prog.defs();
        let snap = |me: &mut Self, src: Var, path: Option<(Vec<u32>, bool)>| -> Var {
            let t = me.temp();
            me.emit(Ev::Copy { dst: t, srcs: vec![src] });
            if let Some((path, exact)) = path {
                me.emit(Ev::Part { dst: t, src, path, exact, narrow: None });
            }
            t
        };
        if let Some((w, path, projs, _)) = held_path_lts(b, &d) {
            let wv = self.view(w);
            let p = Place::View(self.place_var(wv), projs);
            let h = self.held_or_fail(wv, b.span, &w.ty);
            let t = snap(self, h, Some((path, false)));
            return Some((p, t));
        }
        if let Some((w, path)) = held_path(b, &d) {
            let wv = self.view(w);
            let p = Place::View(self.place_var(wv), field_projs(&path));
            let h = self.held_or_fail(wv, b.span, &w.ty);
            let t = snap(self, h, (!path.is_empty()).then_some((path, true)));
            return Some((p, t));
        }
        if let H::Deref(w) = &strip(b).kind
            && self.vs(&w.ty)
        {
            let wv = self.view(w);
            let p = Place::View(self.place_var(wv), Vec::new());
            let h = self.held_or_fail(wv, b.span, &w.ty);
            return Some((p, h));
        }
        if let Some(op) = owner_place(b, &d)
            && let Some(lv) = self.local_var[op.id]
        {
            let p = self.place(b);
            let t = snap(self, lv, Some((op.at, false)));
            return Some((p, t));
        }
        if let H::Local(id) = strip(b).kind
            && let Some(lv) = self.local_var[id]
        {
            let p = self.place(b);
            let t = snap(self, lv, None);
            return Some((p, t));
        }
        if let Some(root) = tuple_root(b, &d)
            && let H::Local(id) = strip(root).kind
            && let Some(lv) = self.local_var[id]
            && let Some(path) = elem_path(b, root)
        {
            let p = self.place(b);
            let t = snap(self, lv, Some((path, true)));
            return Some((p, t));
        }
        None
    }

    /// `append` (`push`, `insert`) of `vals` (their variables) to the rule 1
    /// owner `p` views (milestone LT-S, rule 3): into a local's place, each
    /// a store inside that leaf (and checked apart from each other); through
    /// a view, only static values (VB45's, as V-b1 will build it).
    fn owner_append(&mut self, p: &'a hir::Expr, pv: Var, vals: &[(Option<Var>, &'a hir::Expr)], span: Span) {
        let d = self.prog.defs();
        let target: Option<&'a hir::Expr> = match &strip(p).kind {
            H::AddrOf(t) => Some(&**t),
            H::Local(id) => self.vec_places.get(id).copied(),
            _ => None,
        };
        let leaf = target.and_then(|t| self.store_leaf(t));
        let views: Vec<(Var, &'a hir::Expr)> = vals.iter().filter_map(|(v, x)| v.map(|v| (v, *x))).collect();
        if views.len() > 1 {
            let et = match &p.ty {
                Type::Ptr(t, _) => t.elem().unwrap_or(Type::Error),
                _ => Type::Error,
            };
            let elems: Vec<Elem> = views.iter().map(|(v, x)| Elem { var: *v, ty: et.clone(), write: view_writes(&et, &d), span: x.span, name: None }).collect();
            self.emit(Ev::Elems(elems, span));
        }
        match leaf {
            Some((id, root_ty, at)) => {
                for (v, x) in views {
                    self.leaf_store(id, &root_ty, at.clone(), v, x.span);
                }
            }
            None => {
                // Through a view (a parameter, a view variable): no flow in
                // LT-S (LD46); a static value only.
                // (The view it is reached through, for messages.)
                let mut w = target.unwrap_or(p);
                while let H::Deref(b) | H::Index(b, _) | H::Field(b, _) = &strip(w).kind {
                    if b.ty.is_view() {
                        w = b;
                        break;
                    }
                    w = b;
                }
                let holder = place_text(strip(w), self.f, self.prog).unwrap_or_else(|| "the view".to_string());
                let what = target.and_then(|t| place_text(t, self.f, self.prog)).unwrap_or_else(|| format!("*{holder}"));
                let h = self.held_of.get(&pv).copied().unwrap_or(pv);
                let ty = match &p.ty {
                    Type::Ptr(t, _) => crate::jlib::shown_j(&self.prog_show(t)),
                    t => self.prog_show(t),
                };
                let pl = self.place_var(pv);
                for (v, x) in views {
                    self.emit(Ev::HeldWrite { new: Some(v), via: h, path: Vec::new(), span: x.span, dest: what.clone(), src: place_text(strip(x), self.f, self.prog), holder: holder.clone(), ty: ty.clone(), static_only: true, leaf: None, target: None, view: Some(pl) });
                    // (Milestone LT1+, F7, LD514: a flow where F1 accepts it.)
                    self.emit_flow(vec![pl], vec![v], x.span, true, None);
                }
            }
        }
    }

    /// The local, its type and the tuple-like path of the leaf a store
    /// into the rule 1 owner place `t` goes inside (milestone LT-S, rule 3):
    /// `all`, `h.v`, `nest[0]` (inside `nest`, whose leaf it is).
    fn store_leaf(&self, t: &'a hir::Expr) -> Option<(LocalId, Type, Vec<u32>)> {
        let d = self.prog.defs();
        if let Some(op) = owner_place(t, &d) {
            return self.local_var[op.id].map(|_| (op.id, op.root.ty.clone(), op.at));
        }
        let t = strip(t);
        if let H::Local(id) = t.kind {
            return self.local_var[id].map(|_| (id, t.ty.clone(), Vec::new()));
        }
        let root = tuple_root(t, &d)?;
        let H::Local(id) = strip(root).kind else { return None };
        let at = elem_path(t, root)?;
        self.local_var[id].map(|_| (id, root.ty.clone(), at))
    }

    /// The value `v` stored inside the leaf at `at` of local `id` (of type
    /// `root_ty`) (milestone LT-S, rule 3, rule 3c): joined to the local's
    /// loans, the leaf's record a union, checked apart from the leaf and its
    /// siblings where it is made (an in-leaf `Ev::ElemAssign`).
    fn leaf_store(&mut self, id: LocalId, root_ty: &Type, at: Vec<u32>, v: Var, span: Span) {
        let Some(lv) = self.local_var[id] else { return };
        if self.cur.is_none() {
            return;
        }
        let d = self.prog.defs();
        let old = self.temp();
        self.emit(Ev::Copy { dst: old, srcs: vec![lv] });
        self.emit(Ev::Copy { dst: lv, srcs: vec![lv, v] });
        let others = sibling_paths(root_ty, &at, &d);
        let leaves = leaf_paths(root_ty, &d);
        let name = self.f.locals[id].name.clone();
        self.emit(Ev::ElemAssign { new: Some(v), old, tuple: lv, ty: root_ty.clone(), at, others, leaves, write: true, span, name, in_leaf: true });
    }

    // ---- places ------------------------------------------------------------

    /// The place a place expression names, evaluating what it needs (the
    /// views it goes through, its indexes).
    fn place(&mut self, e: &'a hir::Expr) -> Place {
        if cfg!(debug_assertions) && self.active && crate::types::holder_type(&e.ty) {
            self.placed.push(e as *const hir::Expr as usize);
        }
        match &e.kind {
            H::Local(id) => Place::Path(Path { root: Root::Local(*id), proj: Vec::new() }),
            H::Global(g) => Place::Path(Path { root: Root::Global(*g), proj: Vec::new() }),
            H::Field(b, _) if matches!(b.ty, Type::Struct(id) if self.prog.structs[id].union) => self.place_or_temp(b).with(Proj::Union),
            H::Field(b, i) => self.place_or_temp(b).with(Proj::Field(*i as u32)),
            H::Index(b, i) => {
                let p = match &b.ty {
                    Type::Array(..) => self.place_or_temp(b).with(Proj::Index),
                    Type::Slice(_, View::Raw) => {
                        self.expr(b, Mode::Value);
                        Place::Untracked
                    }
                    t if t.is_owner() => self.place_or_temp(b).with(Proj::Deref),
                    _ => {
                        let v = self.view(b);
                        Place::View(v, Vec::new())
                    }
                };
                // The element's address is worked out from the base before
                // the index runs: the base is held while it does.
                let g = if matches!(i.kind, H::Int(_) | H::Local(_)) { None } else { self.hold(&p, b.span) };
                self.expr(i, Mode::Value);
                self.release(g, i.span);
                p
            }
            H::Deref(x) => match &x.ty {
                Type::Ptr(_, View::Own) => self.place_or_temp(x).with(Proj::Deref),
                Type::Ptr(_, View::Raw) => {
                    self.expr(x, Mode::Value);
                    Place::Untracked
                }
                _ => {
                    let v = self.view(x);
                    Place::View(self.place_var(v), Vec::new())
                }
            },
            _ => self.temp_place(e),
        }
    }

    fn place_or_temp(&mut self, e: &'a hir::Expr) -> Place {
        if is_place(e) { self.place(e) } else { self.temp_place(e) }
    }

    /// A temporary value as a place: a fresh one each time the expression
    /// runs.
    fn temp_place(&mut self, e: &'a hir::Expr) -> Place {
        self.expr(e, Mode::Value);
        let site = self.temp_root(e);
        let p = Place::Path(Path { root: Root::Temp(site), proj: Vec::new() });
        self.write(p.clone(), e.span, WriteKind::Remake);
        p
    }

    /// The value of a view-typed expression, in a variable.
    fn view(&mut self, e: &'a hir::Expr) -> Var {
        match self.expr(e, Mode::Value) {
            Some(v) => v,
            None => self.static_var(),
        }
    }

    /// A read in place through R9 parameter `p` (`*x`, `**x`, `(*x).0`,
    /// `x[i]`): the index expressions evaluated, the parameter read, and
    /// a view value read so holds `p`'s placeholder (milestone LT2).
    fn r9_read(&mut self, e: &'a hir::Expr, p: LocalId, is_view: bool) -> Option<Var> {
        let mut x = e;
        loop {
            // (KF12: the holder-typed nodes walked through are covered, X7's audit.)
            if cfg!(debug_assertions) {
                self.seen_holders.insert(x as *const hir::Expr as usize);
            }
            match &x.kind {
                H::Index(b, i) => {
                    self.expr(i, Mode::Value);
                    x = b;
                }
                H::Field(b, _) | H::Deref(b) | H::Temp(b, _) | H::MoveOut(b) => x = b,
                _ => break,
            }
        }
        if let Some(v) = self.local_var[p] {
            self.read(Place::View(v, Vec::new()), e.span, true);
        }
        if !is_view {
            return None;
        }
        let h = self.r9_held[&p];
        let t = self.temp();
        self.emit(Ev::Copy { dst: t, srcs: vec![h] });
        Some(t)
    }

    /// A move out of the item R9 parameter `p` views (milestone R9H, LD740,
    /// LD741): refused with `mov_from`'s text for a view, naming `p`.
    fn r9_move(&mut self, e: &'a hir::Expr, p: LocalId) {
        let what = self.prog_show(&e.ty);
        let name = self.f.locals[p].name.clone();
        let text = r9_place_text(e, self.f, self.prog);
        let place = text.as_ref().map_or("this place".to_string(), |t| format!("`{t}`"));
        let copy = text.filter(|t| !t.contains("[..]")).map_or("clone(...)".to_string(), |t| format!("clone({t})"));
        let bound = if matches!(e.ty, Type::Param(_)) { format!(", or bound `{what}: Copy`") } else { String::new() };
        self.errors.push(
            Diag::error(e.span, format!("cannot move this {what} out of {place}: it is reached through `{name}`, a view"))
                .note(None, format!("`{name}` views an item of klc's iterator (plan §38.29, R9): it is read in place, and {} read out of it would be a second owner of the item's memory", crate::names::a_code(&what)))
                .help(format!("read a part in place (a field, `.len`, a comparison), or copy it: `{copy}`{bound}")),
        );
    }

    /// A call's argument of a view type: a borrow made in it is reserved
    /// until the call.
    fn arg_view(&mut self, e: &'a hir::Expr) -> Var {
        self.reserve_next = matches!(e.kind, H::AddrOf(_) | H::Slice(..) | H::Retype(_));
        let v = self.view(e);
        self.reserve_next = false;
        v
    }

    /// Move the owner out of `p` (`free` when `free`).
    fn mov(&mut self, p: Place, e: &'a hir::Expr, free: bool) {
        let site = MoveSite::Expr(e as *const hir::Expr as usize);
        self.mov_from(p, e, free, site);
    }

    /// `mov`, the move's write-back (milestone A) at `site`.
    fn mov_from(&mut self, p: Place, e: &'a hir::Expr, free: bool, site: MoveSite) {
        let span = e.span;
        let what = self.prog_show(&e.ty);
        let bad = match &p {
            Place::Path(path) => match path.root {
                Root::Global(g) => Some((
                    format!("cannot move this {what} out of the top-level variable `{}`", crate::names::shown(&self.prog.globals[g].name)),
                    "moves of a top-level variable can't be followed from function to function: `take(&x)` moves the value out and leaves the empty value (null, `[]`) behind, and `clone(x)` copies it".to_string(),
                )),
                _ if path.proj.contains(&Proj::Index) || through_index(e) => Some((
                    format!("cannot move this {what} out of an element of an array"),
                    "an element can't be moved out and leave a hole: `take(&xs[i])` moves it out and leaves the empty value (null, `[]`) behind, `swap` exchanges two, and `clone(xs[i])` copies it".to_string(),
                )),
                _ => None,
            },
            Place::View(..) => {
                let through = view_root_text(e, self.f).map_or("a view".to_string(), |n| format!("`{n}`, a view"));
                // An iterator moved out of a view (milestone I-b, ID38):
                // `it.take(3)` on a `*Fib`.
                let note = if crate::types::is_iterator(&e.ty, &self.prog.defs()) {
                    let v = view_root_text(e, self.f).unwrap_or_else(|| "it".into());
                    format!("a view can't give away what it views, and an adapter or a consumer (`take`, `sum`, `enumerate`, ...) takes the iterator itself; through the view, loop over it (`for x in {v}`, which advances it in place) or call `next` or `nth`, which take `var self`")
                } else {
                    "a view can't give away what it views: `take(&...)` moves the value out and leaves the empty value (null, `[]`) behind, and `clone(...)` copies it; to move it, the function must own it (take a `box T`, not a `*T`)".to_string()
                };
                Some((format!("cannot move this {what} out of {}: it is reached through {through}", place_text(e, self.f, self.prog).map_or("this place".to_string(), |t| format!("`{t}`"))), note))
            }
            Place::Untracked => return,
        };
        if let Some((msg, note)) = bad {
            let msg = if free { msg.replacen("cannot move this", "cannot free this", 1).replacen(" out of ", " in ", 1) } else { msg };
            self.errors.push(Diag::error(span, msg).note(None, note));
            return;
        }
        // A part of a value whose type has a `Drop` (milestone A, plan
        // §27.3.9, Rust's E0509): the `Drop` runs on the whole value.
        if let Some(b) = drop_base(e, &self.prog.defs()) {
            let t = self.prog_show(&b.ty);
            let whole = place_text(b, self.f, self.prog).map_or(format!("this temporary `{t}`"), |n| format!("`{n}`"));
            let field = match (&e.kind, &b.ty) {
                (H::Field(_, i), Type::Struct(id)) => format!("the field `{}`", self.prog.structs[*id].fields[*i].0),
                _ => "this part".to_string(),
            };
            let part = place_text(e, self.f, self.prog).map_or(field, |n| format!("`{n}`"));
            let when = match place_text(b, self.f, self.prog) {
                Some(n) => format!("when `{n}` is dropped"),
                None => "when it is dropped".to_string(),
            };
            let what = if free { format!("free {part}, a part of {whole}") } else { format!("move {part} out of {whole}") };
            let help = match place_text(e, self.f, self.prog) {
                Some(n) => format!("take it out with `take(&{n})`, which leaves the empty value for the `Drop` to see, or `swap` it"),
                None => "take it out with `take`, which leaves the empty value for the `Drop` to see, or `swap` it".to_string(),
            };
            self.errors.push(Diag::error(span, format!("cannot {what}: `{t}` has a `Drop`, which runs on the whole `{t}` {when}")).help(help));
            return;
        }
        if let Place::Path(path) = &p
            && let Root::Local(id) = path.root
            && self.guard_locals.contains(&id)
        {
            let n = &self.f.locals[id].name;
            let what = if path.proj.is_empty() { format!("`{n}`") } else { format!("a part of `{n}`") };
            self.errors.push(
                Diag::error(span, format!("cannot move {what} in a `match` guard"))
                    .note(None, "if the guard fails, the next arm binds the value again, so the guard may only read it; move it in the arm's body"),
            );
            return;
        }
        let id = self.moves;
        self.moves += 1;
        self.move_sites.insert(id, site);
        let defer = self.defer();
        self.emit(Ev::Move { place: p, span, free, id, defer });
    }

    /// A view, or an `Option`/`Result` holding one (types.rs `view_like`);
    /// in an active function, a holder too (milestone LT2x, X5: an owning
    /// view value whose element klc can't see).
    fn view_like(&self, t: &Type) -> bool {
        view_like(t, &self.prog.defs()) || (self.active && crate::types::holder_type(t))
    }

    /// Is `t` a holder type in an active function (milestone LT2x)?
    fn holder(&self, t: &Type) -> bool {
        self.active && crate::types::holder_type(t)
    }

    /// Is the function's result a holder written `+ 'a` (W10)?
    fn ret_ok(&self) -> bool {
        self.active && self.prog.regions_of(self.f).is_some_and(|r| r.obj_ret.is_some())
    }

    /// Is the local a holder (milestone LT2x)?
    fn holder_local(&self, id: LocalId) -> bool {
        self.holder(&self.f.locals[id].ty)
    }

    /// Does own.rs judge the str holder value `e` dynamic (LD587)?
    fn own_dynamic(&self, e: &hir::Expr) -> bool {
        match &strip(e).kind {
            H::Local(id) => self.hinfo.dynamic.contains(id),
            _ => self.hinfo.dyn_exprs.contains(&(e.span.lo, e.span.hi)),
        }
    }

    /// X7 (milestone LT2x, plan §38.36.2, LD551, LD559): the holder value
    /// `v` of expression `e` (or a view of the holder local) is used by a
    /// form outside the allow-list: refused if it may hold a loan, or if
    /// own.rs judges a str holder dynamic (LD587). The message names the
    /// use (`use_what`, set by the parent), else a general one.
    fn confine(&mut self, v: Option<Var>, e: &hir::Expr, ty: &Type) {
        let name = place_text(e, self.f, self.prog).map_or_else(|| format!("this `{}`", self.prog_show(ty)), |n| format!("`{n}`"));
        let dynamic = crate::types::str_holder(ty) && self.own_dynamic(e);
        self.confine_at(v, e.span, name, dynamic);
    }

    fn confine_at(&mut self, v: Option<Var>, span: Span, name: String, dynamic: bool) {
        let what = self.use_what.take().unwrap_or_else(|| "it is used here in a way klc can't follow yet".to_string());
        let head = format!("{name} may hold views, and {what}");
        if dynamic {
            self.errors.push(confine_diag(span, &head, None));
            return;
        }
        if let Some(v) = v {
            self.emit(Ev::Confine(v, span, head));
        }
    }

    /// X7's place rule (milestone LT2x, LD576, LD584): a borrow of a place
    /// rooted at a holder local, unless its parent is W3–W6 or W8's
    /// (`place_ok`). (One rooted at a temporary holder was confined where
    /// the temporary was made: its parent, the borrow, permits nothing.)
    /// (LD739 relies on this, its argument 3: no view of an LT2x holder
    /// holding views, so no result views a String's text through one.)
    fn place_rule(&mut self, place: &Place, span: Span) {
        let ok = std::mem::take(&mut self.place_ok);
        if !self.active || ok {
            return;
        }
        if let Place::Path(p) = place
            && let Root::Local(id) = p.root
            && self.holder_local(id)
        {
            self.use_what = Some("a view of it is taken here, which klc can't follow yet (a view of a value holding views needs LT1+)".to_string());
            let v = self.local_var[id];
            let name = format!("`{}`", self.f.locals[id].name);
            let dynamic = crate::types::str_holder(&self.f.locals[id].ty) && self.hinfo.dynamic.contains(&id);
            self.confine_at(v, span, name, dynamic);
        }
    }

    /// A call of a holder `box dyn F`'s `Fn`-family method (W7, milestone
    /// LT2x): the receiver `&h` (or `h`, moved, for `FnOnce`) of a holder
    /// local `h` of an `Fn`-family `dyn` type; its variable, and whether by
    /// value.
    fn fn_call_holder(&self, callee: Option<usize>, name: &str, a: &hir::Expr) -> Option<(Var, bool)> {
        let _ = callee;
        if !name.contains(".call") {
            return None;
        }
        let (h, by_value) = match &strip(a).kind {
            H::AddrOf(t) => match strip(t).kind {
                H::Local(h) => (h, false),
                _ => return None,
            },
            H::Local(h) => (*h, true),
            _ => return None,
        };
        let Type::DynPtr(dt, View::Own) = &self.f.locals[h].ty else { return None };
        if !self.holder_local(h) || crate::gtraits::dyn_fn_kind(dt, &self.prog.defs()).is_none() {
            return None;
        }
        Some((self.local_var[h]?, by_value))
    }

    /// A view of memory klc doesn't follow (raw memory) in an active
    /// function (milestone LT2x, LD587, the built review's MAJOR 4): a loan
    /// of a place of its own that nothing writes, so it conflicts with
    /// nothing but makes a holder holding it non-empty, which X7 refuses.
    fn untracked(&mut self, span: Span) -> Var {
        let id = self.site_spans.len() as u32;
        self.site_spans.push(span);
        let site = self.site(span, 0);
        let dst = self.temp();
        let defer = self.defer();
        self.emit(Ev::Borrow { dst, site, place: Place::Path(Path { root: Root::Temp(id), proj: Vec::new() }), write: false, span, reserved: false, defer, opaque: false, clamp: false });
        dst
    }

    /// Debug builds: the holder-typed nodes `place` reached are covered by
    /// the form that reached them (a borrow, the place rule; W2's read).
    fn cover_placed(&mut self) {
        let placed = std::mem::take(&mut self.placed);
        self.seen_holders.extend(placed);
    }

    /// The variable of the holder local a W4/W5 receiver (`&h`, `insert`'s
    /// `vec$`) names (milestone LT2x).
    fn receiver_holder(&self, p: &hir::Expr) -> Option<LocalId> {
        let t = match &strip(p).kind {
            H::AddrOf(t) => &**t,
            H::Local(v) => self.vec_places.get(v).copied()?,
            _ => return None,
        };
        match strip(t).kind {
            H::Local(h) if self.holder_local(h) => Some(h),
            _ => None,
        }
    }

    fn prog_show(&self, t: &Type) -> String {
        crate::types::TypeDisplay { ty: t, defs: self.prog.defs() }.to_string()
    }

    // ---- expressions -------------------------------------------------------

    /// Build an expression. Returns the variable holding its value when
    /// that is a view.
    fn expr(&mut self, e: &'a hir::Expr, mode: Mode) -> Option<Var> {
        // A tree the drops were written into (milestone A: a debug build's
        // recheck of an instance) is the tree they were worked out on.
        if let H::Temp(x, _) | H::MoveOut(x) = &e.kind {
            return self.expr(x, mode);
        }
        // Milestone LT2x (X7): a holder's parent permits it (the allow-list,
        // `hold_ok`), or the value is confined here; a block, `if` or
        // `match` passes the permission to its tails (`trans_ok`).
        let ok = std::mem::take(&mut self.hold_ok);
        let hold = self.holder(&e.ty);
        if cfg!(debug_assertions) && hold {
            self.seen_holders.insert(e as *const hir::Expr as usize);
        }
        let transparent = matches!(e.kind, H::Block(_) | H::If(..) | H::Match(..));
        if hold {
            self.trans_ok = ok;
        }
        let what = self.use_what.take();
        let v = self.expr_kind(e, mode);
        // Milestone LT2x (LD587, fix rounds 2 and 3): THE INVARIANT. In an active
        // function a holder's set is empty only if every view in it is
        // provably static: a view-typed value borrow.rs made with no tracked
        // source (a retype from raw memory, a raw pointer cast to a view, a
        // slice of raw memory, anything else that gave no variable) carries
        // `untracked()`'s loan, which flows on like any (calls, patterns,
        // tuples, fields) and which X7 refuses in a holder. Only a literal
        // and a read of static storage are static (`static_view` below and
        // place_value's storage read).
        //
        // The audit of every other origin of an empty set for a view
        // variable (fix round 3; plan §38.36.17 lists the same):
        // - `Ev::Clear` of a holder parameter not written `+ 'a` (build):
        //   static by E8/E3 (LD599);
        // - `static_var` where `expr` gave no variable (`view`, `view_read`,
        //   a tuple's root, a match's scrutinee, `split_result`'s
        //   `call_result`): `expr` now gives a view an untracked loan
        //   instead, so these only meet non-views or inactive functions;
        // - `vs_assign`'s `Ev::Clear` of a value with no variable: as above;
        // - `narrow_to` with no lifetime: a split part of no lifetime is
        //   static by its type (LT1b-2);
        // - `forget_facts`' static source: one source of a union, never the
        //   only one; its `Made { srcs: [] }` resets TH's record of where
        //   the views lie, not a set;
        // - W2's copy of a `[dyn]str`/`[N]str` base with no variable that
        //   isn't a place (`expr` of an index): static by E3, as the base is
        //   a holder-typed temporary (a `'static` call result, a `take`
        //   through raw memory) and the strs in any str container are
        //   static (own.rs refuses every store of a non-static str through
        //   raw memory);
        // - place_value's owning view instance moved out through a place
        //   that isn't a view: unreachable (a raw pointer can't point to
        //   one, and a `box` can't keep one);
        // - `HeldUnknown`'s `Ev::Clear`/static held sets: an error is
        //   reported there;
        // - the tuple literal's internal error: reported;
        // - `held_classes`' ⊤ (no return seen): the fixpoint's identity,
        //   not a value;
        // - `&x` of a rule 1 element through a raw place: only klc's
        //   lib/slice.kl helpers reach it (a program can't make a raw view of
        //   a view struct, Vbf-10);
        // - `borrow` of an `Untracked` place: untracked when active;
        // - place_value's storage read: untracked when the place is;
        // - a pattern's view part through an `Untracked` place, and a str
        //   part read through one: untracked when active (fix round 3);
        // - a `for` variable over a non-holder sequence: static (E3), but
        //   untracked over raw memory when active (fix round 3);
        //   `through_raw` sees only a raw deref or slice, and a sequence
        //   reached through a view cast from raw memory stays static, which
        //   holds as for W2's base above;
        // - `call_result` with no source: the callee's signature says the
        //   result is static (E4), main's trust for `unsafe` callees.
        let v = match v {
            None if self.active && view_like(&e.ty, &self.prog.defs()) && !static_view(e) => Some(self.untracked(e.span)),
            v => v,
        };
        if hold && !ok && !transparent {
            self.use_what = what;
            self.confine(v, e, &e.ty);
        }
        self.use_what = None;
        // An owning temporary is held from here (milestone A).
        self.made(e, mode);
        if let (Some(v), Some(&id)) = (v, self.temp_ids.get(&(e as *const hir::Expr as usize))) {
            self.temp_vars.insert(id, v);
        }
        // Loans by type (milestone V-a, VA26): a value whose type holds a
        // view closure type made here carries that closure's loans.
        if let Some(v) = v
            && !self.tv.is_empty()
            && self.cur.is_some()
        {
            let mut cs = Vec::new();
            crate::types::held_closures(&e.ty, &self.prog.defs(), &mut cs);
            let tvs: Vec<Var> = cs.iter().filter_map(|c| self.tv.get(c).copied()).collect();
            if !tvs.is_empty() {
                let mut srcs = vec![v];
                srcs.extend(tvs);
                self.emit(Ev::Copy { dst: v, srcs });
            }
        }
        v
    }

    fn expr_kind(&mut self, e: &'a hir::Expr, mode: Mode) -> Option<Var> {
        let reserved = std::mem::take(&mut self.reserve_next);
        let read_only = std::mem::take(&mut self.read_next);
        let is_view = self.view_like(&e.ty);
        // A read in place through an R9 parameter (milestone LT2, LD232):
        // its held placeholder.
        if !self.r9_held.is_empty()
            && let Some(p) = crate::check::plainargs::r9_root(e, &self.r9)
        {
            // R9H (plan §38.39, LD740): a read in place gives a copy only of
            // what a copy can be. A value that moves (an owner, a part that
            // owns, a non-`Copy` `T`: `place_value`'s own test) would move out
            // of the item the parameter views, a second owner of its memory:
            // refused, as a move out of any view is (Rust's E0507).
            if mode == Mode::Value && self.owner_type(&e.ty) {
                self.r9_move(e, p);
            }
            return self.r9_read(e, p, is_view);
        }
        if is_place(e) {
            return self.place_value(e, mode);
        }
        // The arms that return early produce a view of their own; the rest
        // evaluate the parts, and a view-typed result of theirs (a str
        // literal, null) views nothing: static.
        let _done: Option<()> = match &e.kind {
            // A function with a `'static` position as a value (milestone LT1,
            // LD36): its `fn` type can't say it, and an indirect call
            // wouldn't check it.
            // (And one with a written `+ 'a` object bound, milestone LT2x,
            // LD561: by E8 its `fn` type would read `'static`.)
            H::FuncRef(g, _) if self.prog.regions_of(&self.prog.funcs[*g]).is_some_and(|r| r.any_obj()) => {
                let name = self.prog.msg_name(*g);
                self.errors.push(
                    Diag::error(e.span, format!("`{name}` has a `box dyn` written `+ 'a` in its signature, which a function type can't say: call it directly, or wrap it in a closure"))
                        .note(None, "a function value's type (`fn(..) -> box dyn Tr`) has no lifetimes, and its `box dyn` would be `'static` (plan §38.36, LD561)"),
                );
                None
            }
            H::FuncRef(g, ts) if self.prog.call_regions(*g, ts).is_some_and(|r| r.any_static()) => {
                let name = self.prog.msg_name(*g);
                self.errors.push(
                    Diag::error(e.span, format!("`{name}` has a `'static` parameter, which a function type can't say: call it directly, or wrap it in a closure"))
                        .note(None, "a function value's type (`fn(str)`) has no lifetimes, so a call through it couldn't check that the argument lives as long as the program"),
                );
                None
            }
            H::Int(_) | H::Float(_) | H::Bool(_) | H::Str(_) | H::Null | H::EmptyGrowable | H::FuncRef(..) | H::IrqDisable | H::RegRead(_) | H::LayoutOf(..) | H::AssocConst(..) => None,
            H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_) => unreachable!("places are handled above"),
            // A view of a view instance (milestone V-a, plan §32.8.1, VA6):
            // a loan of its place, and the loans the instance holds.
            // (And `&c` of a view closure, the operand of a coercion to a
            // `*dyn` (milestone Y, YD33): its loans held directly, as
            // VA32's `&m`.)
            // A view of a view struct (milestone V-b, plan §37.4.2, VB62): its
            // place's loan, and what the struct holds: through a view `w`,
            // `held_of[w]` at the part; of a local (or a part of one), a
            // snapshot of its loans; of a temporary, the temporary's.
            // (And a view of LT-S's rule 4 targets, a rule 1 owner or a
            // view struct inside one: `&all`, `&all[0]`, `&*b`: invariant 30.)
            H::AddrOf(x) if crate::types::held_target(&x.ty, &self.prog.defs()) => {
                let ty = if read_only { Type::Str } else { e.ty.clone() };
                let d = self.prog.defs();
                let (p, held) = if crate::types::lts_elem(&x.ty, &d) && through_raw_place(x) {
                    // (Raw memory, untracked: lib/slice.kl's helpers for
                    // rule 1's elements, milestone LT-S.)
                    let p = self.place(x);
                    let h = self.static_var();
                    (p, h)
                } else if let Some((w, path, projs, _)) = held_path_lts(x, &d) {
                    let wv = self.view(w);
                    let p = Place::View(self.place_var(wv), projs);
                    let h = self.held_or_fail(wv, x.span, &w.ty);
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![h] });
                    self.emit(Ev::Part { dst: ht, src: h, path, exact: false, narrow: None });
                    (p, ht)
                } else if let Some(op) = owner_place(x, &d)
                    && let Some(lv) = self.local_var[op.id]
                {
                    let p = self.place(x);
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![lv] });
                    self.emit(Ev::Part { dst: ht, src: lv, path: op.at, exact: false, narrow: None });
                    (p, ht)
                } else if let Some((w, path)) = held_path(x, &d) {
                    let wv = self.view(w);
                    let p = Place::View(self.place_var(wv), field_projs(&path));
                    let h = self.held_or_fail(wv, x.span, &w.ty);
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![h] });
                    if !path.is_empty() {
                        let narrow = self.narrow_of(crate::types::viewed_struct(&w.ty, &d).as_ref(), &path);
                        self.emit(Ev::Part { dst: ht, src: h, path, exact: true, narrow });
                    }
                    (p, ht)
                } else if let Some(root) = tuple_root(x, &d).filter(|r| !is_place(r))
                    && let Some(path) = elem_path(x, root)
                {
                    let v = self.view(root);
                    let site = self.temp_root(root);
                    let p = Place::Path(Path { root: Root::Temp(site), proj: field_projs(&path) });
                    self.write(p.clone(), root.span, WriteKind::Remake);
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![v] });
                    let narrow = self.narrow_of(Some(&root.ty), &path);
                    self.emit(Ev::Part { dst: ht, src: v, path, exact: true, narrow });
                    (p, ht)
                } else if is_place(x) {
                    let root = tuple_root(x, &d).unwrap_or(x);
                    let lv = match &strip(root).kind {
                        H::Local(id) => self.local_var[*id],
                        _ => None,
                    };
                    let p = self.place(x);
                    let ht = self.temp();
                    match lv {
                        Some(lv) => {
                            self.emit(Ev::Copy { dst: ht, srcs: vec![lv] });
                            if let Some(path) = elem_path(x, root).filter(|p| !p.is_empty()) {
                                let h2 = self.temp();
                                self.emit(Ev::Copy { dst: h2, srcs: vec![ht] });
                                let narrow = self.narrow_of(Some(&root.ty), &path);
                                self.emit(Ev::Part { dst: h2, src: ht, path, exact: true, narrow });
                                let d = self.borrow(p, &ty, e.span, reserved);
                                let t = self.temp();
                                self.set_base(t, d);
                                self.emit(Ev::Copy { dst: t, srcs: vec![d, h2] });
                                self.held_of.insert(t, h2);
                                self.place_of.insert(t, d);
                                return Some(t);
                            }
                        }
                        // (Milestone LT1+, F8, LD542: an F8 pointee in static
                        // storage, a plain struct's field or a global: static.)
                        None if d.f8 && crate::types::f8_pointee(&x.ty, &d) => {
                            self.emit(Ev::Clear(ht));
                        }
                        None => {
                            let shown = self.prog_show(&x.ty);
                            self.emit(Ev::HeldUnknown(x.span, shown, false));
                            self.emit(Ev::Clear(ht));
                        }
                    }
                    (p, ht)
                } else {
                    let v = self.view(x);
                    let site = self.temp_root(x);
                    let p = Place::Path(Path { root: Root::Temp(site), proj: Vec::new() });
                    self.write(p.clone(), x.span, WriteKind::Remake);
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![v] });
                    (p, ht)
                };
                let d = self.borrow(p, &ty, e.span, reserved);
                let t = self.temp();
                self.set_base(t, d);
                self.emit(Ev::Copy { dst: t, srcs: vec![d, held] });
                self.held_of.insert(t, held);
                self.place_of.insert(t, d);
                return Some(t);
            }
            H::AddrOf(x) if crate::types::view_instance(&x.ty, &self.prog.defs()) || (crate::types::is_closure(&x.ty, &self.prog.defs()) && self.view_like(&x.ty)) => {
                let ty = if read_only { Type::Str } else { e.ty.clone() };
                let troot = tuple_root(x, &self.prog.defs()).filter(|r| !is_place(r));
                let (p, held) = if let Some(root) = troot
                    && let Some(path) = elem_path(x, root)
                {
                    // A part of a temporary view instance (`mkw(..).it`): the
                    // temporary's loans (the built core review's MAJOR 1).
                    let v = self.expr(root, Mode::Value);
                    let site = self.temp_root(root);
                    let p = Place::Path(Path { root: Root::Temp(site), proj: path.iter().map(|k| Proj::Field(*k)).collect() });
                    self.write(p.clone(), root.span, WriteKind::Remake);
                    (p, v)
                } else if is_place(x) {
                    let p = self.place(x);
                    let held = match &p {
                        Place::Path(q) => match q.root {
                            Root::Local(id) => self.local_var[id].map(|lv| {
                                let t = self.temp();
                                self.emit(Ev::Copy { dst: t, srcs: vec![lv] });
                                t
                            }),
                            _ => None,
                        },
                        Place::View(v, _) => Some(*v),
                        Place::Untracked => None,
                    };
                    (p, held)
                } else {
                    let v = self.expr(x, Mode::Value);
                    let site = self.temp_root(x);
                    let p = Place::Path(Path { root: Root::Temp(site), proj: Vec::new() });
                    self.write(p.clone(), x.span, WriteKind::Remake);
                    (p, v)
                };
                let d = self.borrow(p, &ty, e.span, reserved);
                let Some(h) = held else { return Some(d) };
                let t = self.temp();
                self.set_base(t, d);
                self.emit(Ev::Copy { dst: t, srcs: vec![d, h] });
                self.held_of.insert(t, h);
                return Some(t);
            }
            H::AddrOf(x) => {
                let p = self.place(x);
                let ty = if read_only { Type::Str } else { e.ty.clone() };
                return Some(self.borrow(p, &ty, e.span, reserved));
            }
            H::Slice(b, lo, hi, _) => {
                let p = match &b.ty {
                    // (A slice of a fixed array of view structs or owners goes
                    // to LT-S's arm below first: LTSf-2.)
                    Type::Array(..) if !self.vs(&e.ty) => Some(self.place_or_temp(b).with(Proj::Index)),
                    // A raw slice, or a raw pointer sliced (`p[a..n]`):
                    // untracked.
                    Type::Slice(_, View::Raw) | Type::Ptr(_, View::Raw) => {
                        self.expr(b, Mode::Value);
                        None
                    }
                    // `x as []raw T` of an owning temporary (a String's or
                    // `[dyn]`'s): the raw slice takes it, as a raw pointer
                    // does (AD9; the tools review's D2): not dropped.
                    t if t.is_owner() && matches!(e.ty, Type::Slice(_, View::Raw)) && lo.is_none() && hi.is_none() && !is_place(strip(b)) => {
                        self.expr(b, Mode::Value);
                        self.consume(b);
                        return None;
                    }
                    // A slice of a rule 1 owner (milestone LT-S, rule 4,
                    // invariant 30: `all[..]`): a view holding what the owner
                    // holds.
                    t if (t.is_owner() || matches!(t, Type::Array(..))) && self.vs(&e.ty) => {
                        let proj = if matches!(t, Type::Array(..)) { Proj::Index } else { Proj::Deref };
                        let (p, held) = match self.owner_view_held(b) {
                            Some((p, h)) => (p, h),
                            None => {
                                let p = self.place_or_temp(b);
                                let shown = self.prog_show(&b.ty);
                                self.emit(Ev::HeldUnknown(b.span, shown, false));
                                let h = self.static_var();
                                (p, h)
                            }
                        };
                        let impure = [lo, hi].into_iter().flatten().any(|x| !matches!(x.kind, H::Int(_) | H::Local(_)));
                        let p = p.with(proj);
                        let g = if impure { self.hold(&p, b.span) } else { None };
                        for x in [lo, hi].into_iter().flatten() {
                            self.expr(x, Mode::Value);
                        }
                        self.release(g, b.span);
                        let ty = if read_only { Type::Str } else { e.ty.clone() };
                        let d = self.borrow(p, &ty, e.span, reserved);
                        let t = self.temp();
                        self.set_base(t, d);
                        self.emit(Ev::Copy { dst: t, srcs: vec![d, held] });
                        self.held_of.insert(t, held);
                        self.place_of.insert(t, d);
                        return Some(t);
                    }
                    t if t.is_owner() => Some(self.place_or_temp(b).with(Proj::Deref)),
                    _ => {
                        // A slice of a view views what it views. The base
                        // comes first (its header is read before the bounds
                        // run, in the code too).
                        let v = self.view(b);
                        for x in [lo, hi].into_iter().flatten() {
                            self.expr(x, Mode::Value);
                        }
                        let d = self.temp();
                        self.set_base(d, v);
                        self.emit(Ev::Copy { dst: d, srcs: vec![v] });
                        // (A reslice of a view of a rule 4 target holds what
                        // it held: milestone LT-S, invariant 30.)
                        if self.vs(&e.ty) {
                            let h = self.held_or_fail(v, b.span, &b.ty);
                            self.held_of.insert(d, h);
                            let pv = self.place_var(v);
                            self.place_of.insert(d, pv);
                        }
                        return Some(d);
                    }
                };
                // The base's header is read before the bounds run: the
                // base is held while they do.
                let impure = [lo, hi].into_iter().flatten().any(|x| !matches!(x.kind, H::Int(_) | H::Local(_)));
                let g = match &p {
                    Some(p) if impure => self.hold(p, b.span),
                    _ => None,
                };
                for x in [lo, hi].into_iter().flatten() {
                    self.expr(x, Mode::Value);
                }
                self.release(g, b.span);
                // A raw slice of a `[dyn]` array or String place (`d as
                // []raw T`): an escape of it (the review's D1).
                if p.is_some() && b.ty.is_owner() && is_place(b) && matches!(e.ty, Type::Slice(_, View::Raw)) {
                    self.escape_of(b, e.span);
                }
                match p {
                    Some(p) if is_view => {
                        let ty = if read_only { Type::Str } else { e.ty.clone() };
                        return Some(self.borrow(p, &ty, e.span, reserved));
                    }
                    _ => None,
                }
            }
            H::Retype(x) => {
                // (Milestone LT2x, W7/W8: a holder `box dyn` lent as a `*dyn`:
                // the view's set is its place loan and the box's set, rule 7's
                // object set, LD563.)
                if self.holder(&x.ty) && matches!(x.ty, Type::DynPtr(_, View::Own)) && matches!(e.ty, Type::DynPtr(_, View::Mut | View::Const)) {
                    let ty = if read_only { Type::Str } else { e.ty.clone() };
                    let (p, hv) = match strip(x).kind {
                        H::Local(h) if self.local_var[h].is_some() => {
                            self.place_ok = true;
                            (self.place(x).with(Proj::Deref), self.local_var[h])
                        }
                        _ if is_place(x) => (self.place(x).with(Proj::Deref), None),
                        _ => {
                            self.hold_ok = true;
                            let hv = self.expr(x, Mode::Value);
                            self.hold_ok = false;
                            let site = self.temp_root(x);
                            let p = Place::Path(Path { root: Root::Temp(site), proj: Vec::new() });
                            self.write(p.clone(), x.span, WriteKind::Remake);
                            (p.with(Proj::Deref), hv)
                        }
                    };
                    self.place_ok = true;
                    let bv = self.borrow(p, &ty, e.span, reserved);
                    let t = self.temp();
                    self.set_base(t, bv);
                    let mut srcs = vec![bv];
                    srcs.extend(hv);
                    self.emit(Ev::Copy { dst: t, srcs });
                    return Some(t);
                }
                if x.ty.is_owner() && is_view && self.vs(&e.ty) {
                    // An implicit lend of an owner of a held target (a `box
                    // W` used as a `*W`, `let w: *W = b`): the view holds
                    // what the owner holds, as `&*b` does (LT-S rule 4,
                    // invariant 30) (milestone VBH, plan §38.40, LD750: the
                    // lend had no held set, and `vs_assign`'s and
                    // `collect`'s fallback gave it the loan of `*b`). A
                    // temporary owner (a call's result, a `box` literal)
                    // holds its value's loans, recorded the same way, so a
                    // literal or a call it reaches sees them (LD751, the VBH
                    // review's BLOCKER 1). An owner lent out of an `if`, a
                    // `match` or a block is a hidden local (hoist.rs), a place.
                    let (p, held) = if is_place(x) {
                        match self.owner_view_held(x) {
                            Some((p, h)) => (p.with(Proj::Deref), h),
                            None => {
                                // Defensive: no program the tests or the
                                // review's probes have reaches it (k01–k09).
                                let p = self.place(x).with(Proj::Deref);
                                let shown = self.prog_show(&x.ty);
                                self.emit(Ev::HeldUnknown(x.span, shown, true));
                                (p, self.static_var())
                            }
                        }
                    } else {
                        let v = self.expr(x, Mode::Value);
                        let site = self.temp_root(x);
                        let p = Place::Path(Path { root: Root::Temp(site), proj: Vec::new() });
                        self.write(p.clone(), x.span, WriteKind::Remake);
                        let src = v.unwrap_or_else(|| self.static_var());
                        let h = self.temp();
                        self.emit(Ev::Copy { dst: h, srcs: vec![src] });
                        (p.with(Proj::Deref), h)
                    };
                    let ty = if read_only { Type::Str } else { e.ty.clone() };
                    let d = self.borrow(p, &ty, e.span, reserved);
                    let t = self.temp();
                    self.set_base(t, d);
                    self.emit(Ev::Copy { dst: t, srcs: vec![d, held] });
                    self.held_of.insert(t, held);
                    self.place_of.insert(t, d);
                    return Some(t);
                }
                if x.ty.is_owner() && is_view {
                    // An implicit borrow of what the owner holds.
                    let p = self.place_or_temp(x).with(Proj::Deref);
                    let ty = if read_only { Type::Str } else { e.ty.clone() };
                    return Some(self.borrow(p, &ty, e.span, reserved));
                }
                if x.ty.is_owner() {
                    // A raw pointer made from an owner: no move. From an
                    // owning temporary, it takes the ownership (milestone A,
                    // AD9, Rust's `Box::into_raw`).
                    if is_place(x) {
                        let p = self.place(x);
                        self.read(p, x.span, false);
                        self.escape_of(x, e.span);
                    } else {
                        self.expr(x, Mode::Value);
                        self.consume(x);
                    }
                    None
                } else if e.ty == Type::Str && matches!(x.ty, Type::Slice(_, crate::types::View::Mut | crate::types::View::Const)) {
                    // `bytes as str` (milestone S; the review's fix): the
                    // str views what the slice views, read-only (a slice
                    // made here is borrowed so).
                    self.read_next = matches!(x.kind, H::Slice(..) | H::Retype(_));
                    let v = self.expr(x, Mode::Value)?;
                    let d = self.temp();
                    self.set_base(d, v);
                    self.emit(Ev::Copy { dst: d, srcs: vec![v] });
                    return Some(d);
                } else {
                    // Only a raw pointer is left (made from a view, or a
                    // view made from one in `unsafe`): it carries no loan.
                    let v = self.expr(x, Mode::Value);
                    if let Some(v) = v {
                        self.emit(Ev::Use(v, x.span));
                    }
                    if matches!(e.ty, Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw)) {
                        self.escape_of(x, e.span);
                    }
                    None
                }
            }
            H::Alloc(n) => {
                if let Some(n) = n {
                    self.expr(n, Mode::Value);
                }
                None
            }
            // An owner literal holding views (milestone LT-S, rule 3c): its
            // elements' loans, checked apart from each other (`Ev::Elems`);
            // the elements are one leaf. `box e` of one: `e`'s loans.
            H::ArrayLit(xs) if is_view => {
                let d = self.prog.defs();
                let et = e.ty.elem().unwrap_or(Type::Error);
                let mut elems: Vec<Elem> = Vec::new();
                for x in xs {
                    if let Some(v) = self.expr(x, Mode::Value) {
                        let name = match &strip(x).kind {
                            H::Local(id) => Some(self.f.locals[*id].name.clone()),
                            _ => None,
                        };
                        elems.push(Elem { var: v, ty: et.clone(), write: view_writes(&et, &d), span: x.span, name });
                    }
                }
                for x in xs {
                    self.consume(x);
                }
                if elems.len() > 1 {
                    self.emit(Ev::Elems(elems.clone(), e.span));
                }
                let dst = self.temp();
                self.emit(Ev::Copy { dst, srcs: elems.iter().map(|el| el.var).collect() });
                // (A value of its own, never an element's: Vbf-22's.)
                self.fresh(dst);
                return Some(dst);
            }
            H::ArrayRepeat(x, n) if is_view => {
                let v = self.expr(x, Mode::Value);
                self.consume(x);
                if *n > 1 && view_writes(&x.ty, &self.prog.defs()) {
                    let shown = self.prog_show(&x.ty);
                    self.errors.push(
                        Diag::error(e.span, format!("`[x; n]` can't repeat this `{shown}`: each copy would hold the same writable view"))
                            .note(None, "the views an owner holds must not overlap where one of them is writable, as Rust's `&mut` isn't `Copy`")
                            .help("make each element with its own view, or hold read-only views (`*const T`)"),
                    );
                }
                let dst = self.temp();
                self.emit(Ev::Copy { dst, srcs: v.into_iter().collect() });
                self.fresh(dst);
                return Some(dst);
            }
            // (Milestone LT2x: a view closure boxed for a recorded coercion
            // keeps its loans, VA26's.)
            H::BoxNew(x) if is_view || (self.active && crate::types::is_closure(&x.ty, &self.prog.defs()) && view_like(&x.ty, &self.prog.defs())) => {
                let v = self.expr(x, Mode::Value);
                self.consume(x);
                let dst = self.temp();
                self.emit(Ev::Copy { dst, srcs: v.into_iter().collect() });
                self.fresh(dst);
                return Some(dst);
            }
            // `box e` (milestone Y): `e` moves into the new box.
            H::BoxNew(x) => {
                self.expr(x, Mode::Value);
                self.consume(x);
                None
            }
            // A holder made (milestone LT2x, X6): the `box` moves into it,
            // and its set is the boxed value's.
            H::Unsize(x) if self.holder(&e.ty) => {
                let v = self.expr(x, Mode::Value);
                self.consume(x);
                let t = self.temp();
                self.emit(Ev::Copy { dst: t, srcs: v.into_iter().collect() });
                return Some(t);
            }
            // A trait object view (milestone Y, plan §36.7.2): the identity
            // on the view it is made from, its loans and holders.
            H::Unsize(x) if is_view => {
                self.reserve_next = reserved;
                self.read_next = read_only;
                return self.expr(x, mode);
            }
            // A `box dyn` made from a `box S`: the box moves into it.
            H::Unsize(x) => {
                self.expr(x, Mode::Value);
                self.consume(x);
                None
            }
            // `drop(x)` (milestone W): `x` moves into it; a `Drop` it runs is
            // a call.
            H::Drop(x) => {
                self.hold_ok = true;
                let v = self.expr(x, Mode::Value);
                self.consume(x);
                // (Milestone V-b, VB56: a view struct's `Drop` uses and
                // lends its views.)
                self.drop_uses(&x.ty, v.or(Some(usize::MAX)), e.span, true);
                if let Some(name) = self.runs_user(&[TraitId::Drop], [&**x].into_iter(), "`drop`") {
                    self.emit(Ev::Call(e.span, name));
                }
                None
            }
            // `forget(x)` (milestone A): `x` moves into it, and nothing runs.
            H::Forget(x) => {
                self.expr(x, Mode::Value);
                self.consume(x);
                None
            }
            H::Temp(..) | H::MoveOut(_) => unreachable!("unwrapped above"),
            H::Free(x) => {
                // `free` is shallow (milestone D): what a box holds isn't
                // freed. A generic body can't free a `T`, so freeing a box
                // of one, unless its value was moved out or taken, leaks
                // for an owner (milestone U, D23; the review's m3). (Not
                // for an array: emptying one by `take`ing every element,
                // then freeing it, is how a generic container gives its
                // elements back, and isn't tracked element by element.)
                if let Type::Ptr(t, View::Own) = &x.ty
                    && let Some(q) = dropped_param(t, self.prog)
                {
                    let shown = crate::types::TypeDisplay { ty: t, defs: self.prog.defs() }.to_string();
                    let fix = self.prog.text_around(e.span.lo).1.starts_with("free").then(|| ("use `drop`, which frees the box and what it holds".to_string(), vec![(Span { lo: e.span.lo, hi: e.span.lo + 4 }, "drop".to_string())]));
                    let warn = drop_warning(self.prog, Diag::warning(e.span, format!("`free` frees the box, not the `{shown}` in it")), q, fix);
                    let key = place_key(x).map(|k| format!("*{k}"));
                    self.emit(Ev::Overwrite { key, warn });
                }
                if is_place(x) && owns(&x.ty, &self.prog.defs()) && !matches!(&x.kind, H::Local(id) if self.local_var[*id].is_some()) {
                    let p = self.place(x);
                    self.mov(p, x, true);
                } else {
                    // (Milestone LT2x, W11: `free` of a holder.)
                    self.hold_ok = true;
                    self.expr(x, Mode::Value);
                    self.hold_ok = false;
                    self.consume(x);
                }
                None
            }
            H::Append(p, vals) if matches!(&p.ty, Type::Ptr(t, _) if **t == Type::String) && let Some(name) = self.runs_user(&[TraitId::Debug, TraitId::Display], vals.iter(), "`append`") => {
                let vs: Vec<&'a hir::Expr> = vals.iter().collect();
                self.user_op(&vs, Some(p), e.span, &name);
                None
            }
            H::Reserve(p, n) => {
                self.place_ok = self.receiver_holder(p).is_some();
                let pv = self.arg_view(p);
                self.place_ok = false;
                self.expr(n, Mode::Value);
                self.consume(n);
                self.emit(Ev::Activate(pv, e.span, false));
                // (Through its place loans only, for a view of a rule 1 owner:
                // milestone LT-S, as VB62's.)
                let pp = self.place_var(pv);
                self.write(Place::View(pp, Vec::new()), e.span, WriteKind::Append);
                self.emit(Ev::Use(pv, e.span));
                None
            }
            H::Append(p, vals) => {
                let holder = self.receiver_holder(p);
                self.place_ok = holder.is_some();
                let pv = self.arg_view(p);
                self.place_ok = false;
                let to_string = matches!(&p.ty, Type::Ptr(t, _) if **t == Type::String);
                let mut lent = Vec::new();
                let mut stored: Vec<(Option<Var>, &'a hir::Expr)> = Vec::new();
                for v in vals {
                    if to_string {
                        if let Some(l) = self.lend_read(v) {
                            lent.push(l);
                        }
                    } else {
                        let x = self.expr(v, Mode::Value);
                        stored.push((x, v));
                    }
                }
                if !to_string {
                    for v in vals {
                        self.consume(v);
                    }
                }
                self.emit(Ev::Activate(pv, e.span, false));
                // (Through its place loans only, for a view of a rule 1 owner:
                // milestone LT-S, as VB62's.)
                let pp = self.place_var(pv);
                self.write(Place::View(pp, Vec::new()), e.span, WriteKind::Append);
                self.emit(Ev::Use(pv, e.span));
                // Values holding views stored in a rule 1 owner (milestone
                // LT-S, rule 3).
                if !to_string && matches!(&p.ty, Type::Ptr(t, _) if crate::types::lts_owner(t, &self.prog.defs())) {
                    self.owner_append(p, pv, &stored, e.span);
                }
                // (Milestone LT2x, W4: the strs own.rs judges non-static join
                // the holder's set, LD557.)
                if let Some(hv) = holder.and_then(|h| self.local_var[h]) {
                    for (x, v) in &stored {
                        if let Some(x) = x
                            && self.hinfo.nonstatic.contains(&(v.span.lo, v.span.hi))
                        {
                            self.emit(Ev::Copy { dst: hv, srcs: vec![hv, *x] });
                        }
                    }
                }
                for l in lent {
                    self.emit(Ev::Use(l, e.span));
                }
                None
            }
            H::Panic(x) => {
                self.read_expr(x);
                self.cur = None;
                None
            }
            // A tuple holding views (milestone Q) is a view with the loans
            // of the views it is made of, as an `Option` of one.
            // A view closure (milestone J): its captures are apart in its
            // body (each its own root, `Ev::ParamPart`), so two that view
            // one place, one writably, are refused here, as two such
            // arguments of a call are.
            H::StructLit(fs) if is_view && crate::types::is_closure(&e.ty, &self.prog.defs()) => {
                let d = self.prog.defs();
                let mut caps: Vec<(Var, bool, String, Span, bool)> = Vec::new();
                let Type::Struct(cid) = &e.ty else { unreachable!() };
                let info = crate::types::closure_of(*cid, &d).map(|(c, _)| c.captures.clone()).unwrap_or_default();
                for (k, x) in fs {
                    if let Some(v) = self.expr(x, Mode::Value) {
                        let ft = self.prog.structs[*cid].fields.get(*k).map(|f| f.1.clone()).unwrap_or(Type::Error);
                        let (name, used) = info.get(*k).map(|c| (c.name.clone(), c.used)).unwrap_or_else(|| (String::new(), e.span));
                        caps.push((v, view_writes(&ft, &d), name, used, crate::types::is_closure(&ft, &d)));
                    }
                }
                if caps.len() > 1 {
                    self.emit(Ev::Captures(caps.clone(), e.span));
                }
                let dst = self.temp();
                self.emit(Ev::Copy { dst, srcs: caps.into_iter().map(|c| c.0).collect() });
                self.fresh(dst);
                // This evaluation's loans, for every value of a type that
                // holds this closure type (milestone V-a, VA26).
                let tm = self.prog.structs[*cid].inst.as_ref().map_or(*cid, |(tm, _)| *tm);
                if let Some(&tv) = self.tv.get(&tm) {
                    self.emit(Ev::Copy { dst: tv, srcs: vec![dst] });
                }
                return Some(dst);
            }
            // A tuple's views are apart (milestone TH, plan §31): two
            // elements that view one place, one of them writably (its
            // type), are refused where the tuple is made.
            H::StructLit(fs) if is_view => {
                let d = self.prog.defs();
                let Type::Struct(sid) = &e.ty else {
                    // (A tuple's type is a struct's: check.rs makes it.)
                    self.errors.push(Diag::error(e.span, "internal error: a tuple literal whose type isn't a tuple (milestone TH)"));
                    return Some(self.static_var());
                };
                let mut elems: Vec<Elem> = Vec::new();
                let mut fields: Vec<(Vec<u32>, Option<Var>, bool)> = Vec::new();
                for (k, x) in fs {
                    let v = self.expr(x, Mode::Value);
                    // (Whether it holds no writable view: by the tuple's
                    // type, `x`'s may be what it is given as.)
                    let ro = !view_writes(&self.prog.structs[*sid].fields[*k].1, &d);
                    fields.push((vec![*k as u32], v, ro));
                    if let Some(v) = v {
                        let ft = &self.prog.structs[*sid].fields[*k].1;
                        let name = match &strip(x).kind {
                            H::Local(id) => Some(self.f.locals[*id].name.clone()),
                            _ => None,
                        };
                        elems.push(Elem { var: v, ty: ft.clone(), write: view_writes(ft, &d), span: x.span, name });
                    }
                }
                // The fields that own are the value's now (a view instance
                // may own, milestone V-a; a tuple holding a view owns
                // nothing, so this is nothing for it).
                for (_, x) in fs {
                    self.consume(x);
                }
                let srcs: Vec<Var> = elems.iter().map(|el| el.var).collect();
                if elems.len() > 1 {
                    if crate::types::view_instance(&e.ty, &d) {
                        let n = self.prog.structs[*sid].inst.as_ref().map_or(*sid, |(tm, _)| *tm);
                        self.lit_names.insert((e.span.lo, e.span.hi), crate::jlib::shown_j(&self.prog.structs[n].name));
                    }
                    self.emit(Ev::Elems(elems, e.span));
                }
                let d = self.temp();
                self.emit(Ev::Copy { dst: d, srcs: srcs.clone() });
                // (Milestone V-b: its elements, for a held write, §37.5.3.)
                if crate::types::view_struct(&e.ty, &self.prog.defs()) {
                    self.lit_fields.insert(d, fields.iter().map(|(p, v, _)| (p.clone(), *v)).collect());
                }
                self.emit(Ev::Made { dst: d, srcs, fields });
                return Some(d);
            }
            H::StructLit(fs) => {
                for (_, x) in fs {
                    self.expr(x, Mode::Value);
                }
                for (_, x) in fs {
                    self.consume(x);
                }
                None
            }
            // An `Option` or `Result` holding a view (milestone O) is a view
            // with the loans of the views it is made of.
            H::Variant(eid, vi, xs) if is_view => {
                let d = self.prog.defs();
                let mut fields = Vec::new();
                for (k, x) in xs.iter().enumerate() {
                    let v = self.expr(x, Mode::Value);
                    let ft = self.prog.enums[*eid].variants.get(*vi).and_then(|var| var.fields.get(k)).unwrap_or(&x.ty);
                    fields.push((vec![VARIANT | *vi as u32, k as u32], v, !view_writes(ft, &d)));
                }
                // (Milestone LT1b-2: a split two-lifetime enum's other
                // variants' values hold nothing, so that a read of one
                // lifetime finds their records, R2.)
                if let Some(leaves) = self.prog.split_leaves(&e.ty) {
                    for (p, _) in leaves {
                        if p.len() >= 2 && p[0] != VARIANT | *vi as u32 && !fields.iter().any(|f| f.0[..] == p[..2]) {
                            fields.push((p[..2].to_vec(), None, true));
                        }
                    }
                }
                // (A view instance's variant may own: milestone V-a.)
                for x in xs {
                    self.consume(x);
                }
                let srcs: Vec<Var> = fields.iter().filter_map(|f| f.1).collect();
                let d = self.temp();
                self.emit(Ev::Copy { dst: d, srcs: srcs.clone() });
                self.emit(Ev::Made { dst: d, srcs, fields });
                return Some(d);
            }
            H::ArrayLit(xs) | H::Variant(_, _, xs) | H::FloatOp(_, xs) => {
                for x in xs {
                    self.expr(x, Mode::Value);
                }
                for x in xs {
                    self.consume(x);
                }
                None
            }
            H::ArrayRepeat(x, _) | H::Unary(_, x) | H::Cast(x) | H::IrqRestore(x) | H::RegWrite(_, x) | H::RegCompound(_, _, x) => {
                if let H::Cast(_) = e.kind
                    && matches!(e.ty, Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw))
                {
                    self.escape_of(x, e.span);
                }
                self.expr(x, Mode::Value);
                // (A cast of an owner is to a raw pointer, which takes it:
                // AD9.)
                self.consume(x);
                None
            }
            H::Binary(crate::ast::BinOp::LogAnd | crate::ast::BinOp::LogOr, l, r) => {
                self.expr(l, Mode::Value);
                let (rhs, join) = (self.new_block(), self.new_block());
                self.branch(&[rhs, join]);
                self.cur = Some(rhs);
                // The right operand is a temporary scope (milestone A).
                self.push_frame(FrameKind::Temp(DropAt::Cond));
                self.expr(r, Mode::Value);
                self.pop_frame();
                self.goto(join);
                self.cur = Some(join);
                None
            }
            H::Binary(_, l, r) => {
                for x in [l, r] {
                    // Comparing boxes (with null) reads only the pointers.
                    if x.ty.is_box() && is_place(x) {
                        let p = self.place(x);
                        self.read(p, x.span, false);
                    } else if let Some(v) = self.expr(x, Mode::Value) {
                        self.emit(Ev::Use(v, x.span));
                    }
                }
                None
            }
            H::Equal(_, l, r) if let Some(name) = self.runs_user(&[TraitId::PartialEq], [&**l].into_iter(), "`==`") => {
                self.user_op(&[l, r], None, e.span, &name);
                None
            }
            H::Order(_, l, r) | H::Cmp(false, l, r) if let Some(name) = self.runs_user(&[TraitId::PartialOrd], [&**l].into_iter(), "`<`") => {
                self.user_op(&[l, r], None, e.span, &name);
                None
            }
            // A total comparison (`cmp`) runs the parts' `cmp`s (milestone
            // W's review, core M-3).
            H::Cmp(true, l, r) if let Some(name) = self.runs_user(&[TraitId::Ord], [&**l].into_iter(), "`cmp`") => {
                self.user_op(&[l, r], None, e.span, &name);
                None
            }
            H::Equal(_, l, r) | H::Order(_, l, r) | H::Cmp(_, l, r) => {
                // Both sides are read when they are compared, after the
                // right one runs: the left one is held until then.
                if self.view_like(&l.ty) {
                    self.read_next = matches!(l.kind, H::AddrOf(_) | H::Slice(..) | H::Retype(_));
                    let v = self.view_read(l);
                    self.read_expr(r);
                    self.read(Place::View(v, Vec::new()), l.span, true);
                } else if is_place(l) {
                    let p = self.place(l);
                    let g = self.hold(&p, l.span);
                    self.read_expr(r);
                    self.read(p, l.span, true);
                    self.release(g, l.span);
                } else {
                    self.expr(l, Mode::Read);
                    self.read_expr(r);
                }
                None
            }
            // A call through a trait object (milestone Y, plan §36.7.4): a
            // call of the trait's method, the receiver its first argument,
            // its result's sources the trait signature's (§36.8.5).
            H::DynCall(f, _, args, cid) => {
                let fd = &self.prog.funcs[*f];
                let params: Vec<Type> = fd.params.iter().map(|&p| fd.locals[p].ty.clone()).collect();
                let sources = self.prog.sources_of(fd);
                let name = self.prog.msg_name(*f);
                self.r5_next = self.prog.admitted.call(*cid);
                self.clamp_next = self.prog.admitted.w_call(*cid);
                let r = self.call_shared(&params, &e.ty, args, &name, e.span, &sources, &[], None);
                if fd.ret == Type::Never {
                    self.cur = None;
                }
                return r;
            }
            H::Call(f, targs, args, cid) => {
                let r5 = self.prog.admitted.call(*cid);
                // A trait method called with a view struct as `Self` (milestone
                // V-b, Vbf-2): the `impl`'s own function, whose signature says
                // what its result views (VB71) and whose held class is known
                // (the trait's declaration would give no source: a use after
                // free).
                // (A call with an `Own` admission, milestone LT2u, G3: its
                // instance's signature, labels for its type parameters; a
                // trait's method by its declaration's, LD35.)
                let own = self.prog.admitted.own(*cid);
                let f = &if own { *f } else { self.prog.vs_impl_fn(*f, targs).unwrap_or(*f) };
                let fd = &self.prog.funcs[*f];
                let params: Vec<Type> = fd.params.iter().map(|&p| fd.locals[p].ty.clone()).collect();
                // The callee's own signature, never its parameters with the
                // call's substituted result (the review's B1).
                let mut sources = if own { self.prog.call_sources(*f, targs) } else { self.prog.sources_of(fd) };
                // (Fail closed, Vbf-2: a view result of a call given a view
                // of a view struct, or one by value, with no source found,
                // views what every such argument views.)
                if !own && is_view && sources.is_empty() && !self.view_like(&fd.ret) && args.iter().any(|a| crate::types::holds_held(&a.ty, &self.prog.defs()) || self.vs(&a.ty)) {
                    sources = (0..args.len()).filter(|&i| self.view_like(&args[i].ty)).collect();
                }
                // A C function is checked as a Kl call of its signature:
                // C may call back into Kl (an `export fn`), so it reaches
                // what any Kl function can (loans.rs `across_call`).
                let name = if fd.is_extern() { format!("the C function `{}`", fd.name) } else { self.prog.msg_name(*f) };
                // A result that is a view only through its type arguments
                // (milestone V-a, plan §32.6, VA5): the arguments sharing a
                // type parameter with it.
                let shared = if is_view && !own && !self.view_like(&fd.ret) { shared_args(self.prog, &params, &fd.ret) } else { Vec::new() };
                self.r5_next = r5;
                if own {
                    self.own_targs = Some(&targs[..]);
                }
                self.clamp_next = self.prog.admitted.w_call(*cid);
                let r = self.call_shared(&params, &e.ty, args, &name, e.span, &sources, &shared, Some(*f));
                // A raw pointer it returns made from a view argument is an
                // escape of what that views (milestone A, the review's m4).
                for k in raw_sources_of(self.prog, *f) {
                    if let Some(a) = args.get(k) {
                        if fd.is_extern() { self.escape_by_form(a, e.span) } else { self.escape_of(a, e.span) }
                    }
                }
                if fd.ret == Type::Never {
                    self.cur = None; // `-> !` (milestone S): nothing follows
                }
                return r;
            }
            H::CallIndirect(fv, args) => {
                self.expr(fv, Mode::Value);
                let params = match &fv.ty {
                    Type::Fn(ps, _) => ps.clone(),
                    _ => Vec::new(),
                };
                let sources: Vec<usize> = (0..params.len()).filter(|&i| self.view_like(&params[i])).collect();
                let r = self.call(&params, &e.ty, args, "the function value", e.span, &sources);
                // A raw pointer a function value returns may be made from
                // any view argument (as a C function's, AD36): an escape
                // of what each views.
                if holds_raw(&e.ty, self.prog) {
                    for a in args {
                        if self.view_like(&a.ty) {
                            self.escape_by_form(a, e.span);
                        }
                    }
                }
                if matches!(&fv.ty, Type::Fn(_, r) if **r == Type::Never) {
                    self.cur = None;
                }
                return r;
            }
            // An operation that may run the program's code (milestone W,
            // plan §25.10) is a call, every value it evaluates held.
            H::Print(args, to) if let Some(name) = self.runs_user(&[TraitId::Debug, TraitId::Display], args.iter(), match to {
                crate::hir::PrintTo::Out => "`print`",
                crate::hir::PrintTo::Err => "`os.eprint`",
                crate::hir::PrintTo::Format => "`format`",
                crate::hir::PrintTo::Panic(_) => "the panic's printing",
                crate::hir::PrintTo::Formatter(_) => "`f.write`",
            }) => {
                let vals: Vec<&'a hir::Expr> = args.iter().collect();
                self.user_op(&vals, None, e.span, &name);
                if matches!(to, crate::hir::PrintTo::Panic(_)) {
                    self.cur = None;
                }
                None
            }
            H::Print(args, to) => {
                for a in args {
                    self.read_expr(a);
                }
                if matches!(to, crate::hir::PrintTo::Panic(_)) {
                    self.cur = None; // a panic (milestone P): nothing follows
                }
                None
            }
            H::RegWait(w) => {
                if let Some(o) = &w.old {
                    self.expr(o, Mode::Value);
                }
                if let Some((t, _, b)) = &w.within {
                    self.expr(t, Mode::Value);
                    let (els, join) = (self.new_block(), self.new_block());
                    self.branch(&[els, join]);
                    self.cur = Some(els);
                    self.block(b, Mode::Value);
                    self.goto(join);
                    self.cur = Some(join);
                }
                None
            }
            H::Len(x) | H::Cap(x) => {
                if is_place(x) && !matches!(&x.kind, H::Local(id) if self.local_var[*id].is_some()) {
                    let p = self.place(x);
                    self.read(p, x.span, false);
                    // (W3: a header's read, through a field, a global or a
                    // view; it gives out no str.)
                    self.cover_placed();
                } else if self.view_like(&x.ty) {
                    // (An owner holding views is read, not moved: milestone
                    // LT-S, as `view_read`'s Vbf-16; W3.)
                    self.hold_ok = self.holder(&x.ty);
                    let v = self.view_read(x);
                    self.emit(Ev::Use(v, x.span));
                } else if let Some(v) = self.expr(x, Mode::Value) {
                    self.emit(Ev::Use(v, x.span));
                }
                None
            }
            H::If(c, t, els) => {
                let tok = std::mem::take(&mut self.trans_ok);
                // The condition is a temporary scope (milestone A).
                self.push_frame(FrameKind::Temp(DropAt::Cond));
                self.expr(c, Mode::Value);
                self.pop_frame();
                let (tb, eb, join) = (self.new_block(), self.new_block(), self.new_block());
                self.branch(&[tb, eb]);
                let r = if is_view { Some(self.temp()) } else { None };
                self.vs_join_var(r, &e.ty);
                // A box tested for null holds nothing where it is null.
                let null = null_test(c);
                self.cur = Some(tb);
                if let Some((p, true)) = &null {
                    self.emit(Ev::Empty(p.clone()));
                }
                self.tail_ok = tok;
                let tv = self.block(t, mode);
                self.collect(r, tv);
                self.goto(join);
                self.cur = Some(eb);
                if let Some((p, false)) = &null {
                    self.emit(Ev::Empty(p.clone()));
                }
                if let Some(x) = els {
                    // (The `else` block's value is made on this branch only:
                    // a temporary scope of its own, which it leaves at once.)
                    self.push_frame(FrameKind::Temp(DropAt::Tail));
                    self.hold_ok = tok;
                    let ev = self.expr(x, mode);
                    self.consume(x);
                    self.pop_frame();
                    self.collect(r, ev);
                }
                self.goto(join);
                self.cur = Some(join);
                return r;
            }
            H::While(c, b) => {
                let (head, body, exit) = (self.new_block(), self.new_block(), self.new_block());
                self.goto(head);
                self.cur = Some(head);
                self.push_frame(FrameKind::Temp(DropAt::Cond));
                self.expr(c, Mode::Value);
                self.pop_frame();
                match null_test(c) {
                    // `while p != null`: `p` is null where the loop ends
                    // (not at a `break`).
                    Some((p, true)) => {
                        let (bb, ends) = (self.new_block(), self.new_block());
                        self.branch(&[bb, ends]);
                        self.cur = Some(bb);
                        self.emit(Ev::Empty(p));
                        self.goto(body);
                        self.cur = Some(ends);
                        self.goto(exit);
                    }
                    Some((p, false)) => {
                        let ends = self.new_block();
                        self.branch(&[body, ends]);
                        self.cur = Some(ends);
                        self.emit(Ev::Empty(p));
                        self.goto(exit);
                    }
                    None => self.branch(&[body, exit]),
                }
                self.cur = Some(body);
                self.loop_body(b, head, exit, None);
                self.cur = Some(exit);
                None
            }
            H::Loop(b) => {
                let (head, exit) = (self.new_block(), self.new_block());
                let r = if is_view { Some(self.temp()) } else { None };
                self.vs_join_var(r, &e.ty);
                self.goto(head);
                self.cur = Some(head);
                self.loop_body(b, head, exit, r);
                self.cur = Some(exit);
                return r;
            }
            H::ForRange(id, lo, hi, _, b) => {
                self.expr(lo, Mode::Value);
                self.expr(hi, Mode::Value);
                let (head, body, exit) = (self.new_block(), self.new_block(), self.new_block());
                self.goto(head);
                self.cur = Some(head);
                self.branch(&[body, exit]);
                self.cur = Some(body);
                self.bind_local(*id);
                self.loop_body(b, head, exit, None);
                self.cur = Some(exit);
                None
            }
            H::ForEach(id, seq, b) => {
                // (Milestone LT2x, W6: a holder local's own loop view; the
                // loop's str is a copy of what it holds.)
                let hv = match strip(seq).kind {
                    H::Local(h) if self.holder_local(h) => self.local_var[h],
                    _ => None,
                };
                if hv.is_some() {
                    if matches!(seq.ty, Type::Array(..)) {
                        self.hold_ok = true;
                    } else {
                        self.place_ok = true;
                    }
                }
                let sv = self.loop_view(seq);
                self.hold_ok = false;
                self.place_ok = false;
                let (head, body, exit) = (self.new_block(), self.new_block(), self.new_block());
                self.goto(head);
                self.cur = Some(head);
                if let Some(sv) = sv {
                    self.emit(Ev::Use(sv, seq.span));
                }
                self.branch(&[body, exit]);
                self.cur = Some(body);
                if let Some(sv) = sv {
                    self.read(Place::View(sv, Vec::new()), seq.span, true);
                }
                match (self.local_var[*id], hv) {
                    (Some(lv), Some(hv)) => self.emit(Ev::Copy { dst: lv, srcs: vec![hv] }),
                    // (Milestone LT2x, fix round 3: an element of raw memory
                    // is untracked in an active function; else static, E3.)
                    (Some(lv), None) if self.active && through_raw(seq) => {
                        let u = self.untracked(seq.span);
                        self.emit(Ev::Copy { dst: lv, srcs: vec![u] });
                    }
                    (Some(lv), None) => self.emit(Ev::Clear(lv)),
                    (None, _) => self.bind_local(*id),
                }
                self.loop_body(b, head, exit, None);
                self.cur = Some(exit);
                None
            }
            // `for x in e` over a view of an array, `[dyn]T` or `box []T`
            // (milestone V-b, plan §37.10.1): `e`'s view is live through the
            // loop, read-only unless the body writes through `x` (VB30); `x`
            // is a view of each element made through it.
            H::ForEachRef(id, seq, b, w) => {
                let site0 = self.site(seq.span, 0);
                self.loop_sites.insert(site0);
                if !*w {
                    self.read_next = matches!(seq.kind, H::AddrOf(_) | H::Slice(..) | H::Retype(_));
                }
                let sv0 = self.view(seq);
                self.read_next = false;
                // The loop's own view, made through `e`'s (Vbf-14: Rust's
                // reborrow), live through the loop: a write through another
                // copy of `e`'s loan conflicts with it.
                let sv = self.temp();
                let site = self.site(seq.span, 6);
                self.loop_sites.insert(site);
                let defer = self.defer();
                let write = *w && matches!(seq.ty, Type::Ptr(_, View::Mut));
                self.set_base(sv, sv0);
                // (Through `e`'s place loans only, LD85's form (LTSfu1,
                // LD300): `e`'s own set also holds what its elements hold,
                // which the loop doesn't view; a write through an element's
                // held view (`x.w.push(1)`) is judged by those loans.)
                let sp = self.place_var(sv0);
                self.emit(Ev::Borrow { dst: sv, site, place: Place::View(sp, Vec::new()), write, span: seq.span, reserved: false, defer, opaque: false, clamp: false });
                let (head, body, exit) = (self.new_block(), self.new_block(), self.new_block());
                self.goto(head);
                self.cur = Some(head);
                self.emit(Ev::Use(sv, seq.span));
                self.branch(&[body, exit]);
                self.cur = Some(body);
                // The length, read each step.
                self.read(Place::View(sv, Vec::new()), seq.span, false);
                let proj = match &seq.ty {
                    Type::Ptr(t, _) if matches!(**t, Type::Array(..)) => Proj::Index,
                    _ => Proj::Deref,
                };
                match self.local_var[*id] {
                    // A view of each element of a rule 1 owner (milestone LT-S,
                    // rule 4, invariant 30): what the owner holds, inexact.
                    Some(lv) if self.local_vs[*id].is_some() && !self.f8_owner_elem(seq, *id) => {
                        let write = *w && matches!(seq.ty, Type::Ptr(_, View::Mut));
                        let h0 = self.held_or_fail(sv0, seq.span, &seq.ty);
                        let ht = self.temp();
                        self.emit(Ev::Copy { dst: ht, srcs: vec![h0] });
                        self.emit(Ev::Part { dst: ht, src: h0, path: Vec::new(), exact: false, narrow: None });
                        let site = self.site(seq.span, 5);
                        self.elem_sites.insert(site);
                        let defer = self.defer();
                        let bt = self.temp();
                        self.set_base(bt, sv);
                        self.emit(Ev::Borrow { dst: bt, site, place: Place::View(sv, vec![proj]), write, span: seq.span, reserved: false, defer, opaque: false, clamp: false });
                        self.set_base(lv, sv);
                        self.emit(Ev::Copy { dst: lv, srcs: vec![bt, ht] });
                        if let Some((h, pl)) = self.local_vs[*id] {
                            self.emit(Ev::Copy { dst: h, srcs: vec![ht] });
                            self.emit(Ev::Copy { dst: pl, srcs: vec![bt] });
                        }
                    }
                    Some(lv) => {
                        let write = *w && matches!(seq.ty, Type::Ptr(_, View::Mut));
                        let site = self.site(seq.span, 5);
                        self.elem_sites.insert(site);
                        let defer = self.defer();
                        self.set_base(lv, sv);
                        self.emit(Ev::Borrow { dst: lv, site, place: Place::View(sv, vec![proj]), write, span: seq.span, reserved: false, defer, opaque: false, clamp: false });
                        // (Milestone LT1+, LT1p-c7, the built review's M3: a
                        // view of an element of an owner of F8 pointees
                        // (`for w in &ws`, `ws: [dyn]str`) in an F8 function.
                        // The owner holds static text (LD722): an empty held
                        // set. An LT2x holder may hold a local's text: the
                        // element's loans, read through it.)
                        if let Some((h, pl)) = self.local_vs[*id] {
                            self.emit(Ev::Copy { dst: pl, srcs: vec![lv] });
                            if self.active {
                                self.emit(Ev::Copy { dst: h, srcs: vec![lv] });
                            } else {
                                self.emit(Ev::Clear(h));
                            }
                        }
                    }
                    None => self.bind_local(*id),
                }
                self.loop_body(b, head, exit, None);
                self.cur = Some(exit);
                None
            }
            H::Block(b) => {
                self.tail_ok = std::mem::take(&mut self.trans_ok);
                return self.block(b, mode);
            }
            H::Match(s, arms) => return self.match_expr(e, s, arms, mode),
            H::Return(x, xid) => {
                self.mark(e.span);
                // (Milestone LT2x, W10.)
                if self.ret_ok() {
                    self.hold_ok = true;
                } else {
                    self.use_what = Some(format!("it is returned, and the result is `{}` (`'static`)", self.prog_show(&self.f.ret)));
                }
                let v = x.as_ref().and_then(|x| self.expr(x, Mode::Value));
                self.hold_ok = false;
                if let Some(x) = x {
                    self.consume(x);
                }
                // The deferred statements and the drops, interleaved as the
                // code runs them (the review's B1), then the returned
                // view's use (the caller's: a returned view of a local is
                // D4's error, the drop's conflict isn't told again, AD41).
                self.cur_span = e.span;
                self.run_frames(0, Some(*xid), Some(DropAt::Return));
                if let (Some(v), true) = (v, self.view_like(&self.f.ret) && (!self.holder(&self.f.ret) || self.ret_ok())) {
                    self.emit(Ev::Ret(v, x.as_ref().unwrap().span));
                }
                let exit = self.exit;
                self.goto(exit);
                None
            }
            H::Break(depth, x, xid) => {
                let v = x.as_ref().and_then(|x| self.expr(x, Mode::Value));
                if let Some(x) = x {
                    self.consume(x);
                }
                let k = self.loops.len() - 1 - depth;
                if let (Some(r), Some(v)) = (self.loops[k].result, v) {
                    self.collect(Some(r), Some(v));
                }
                let (depth, exit) = (self.loops[k].defers, self.loops[k].exit);
                self.cur_span = e.span;
                self.run_frames(depth, Some(*xid), Some(DropAt::Break));
                self.goto(exit);
                None
            }
            H::Continue(depth, xid) => {
                let k = self.loops.len() - 1 - depth;
                let (depth, head) = (self.loops[k].defers, self.loops[k].head);
                self.cur_span = e.span;
                self.run_frames(depth, Some(*xid), Some(DropAt::Continue));
                self.goto(head);
                None
            }
            H::WaitShared(x) | H::WaitPoll(x) => {
                let (head, exit) = (self.new_block(), self.new_block());
                self.goto(head);
                self.cur = Some(head);
                self.push_frame(FrameKind::Temp(DropAt::Cond));
                self.expr(x, Mode::Value);
                self.pop_frame();
                self.branch(&[head, exit]);
                self.cur = Some(exit);
                None
            }
            H::Take(p) => {
                // `take(&w.opt)` of a view-holding `Option` field reached
                // through a view of a view struct (milestone V-b, plan
                // §37.5.3, VB50, VB55): the result is what the place held,
                // a copy of the view's held loans at the field's part.
                let d = self.prog.defs();
                let held = match &strip(p).kind {
                    H::AddrOf(x) if is_view => held_path(x, &d),
                    _ => None,
                };
                if let Some((w, path)) = held {
                    let wv = self.view(w);
                    let pl = Place::View(self.place_var(wv), field_projs(&path));
                    self.write(pl, e.span, WriteKind::Take);
                    let h = self.held_or_fail(wv, e.span, &w.ty);
                    let t = self.temp();
                    self.set_base(t, h);
                    self.emit(Ev::Copy { dst: t, srcs: vec![h] });
                    if !path.is_empty() {
                        // (Milestone LT1b-2, R2: a part read through a view,
                        // of one lifetime of a split value.)
                        let narrow = self.narrow_of(crate::types::viewed_struct(&w.ty, &d).as_ref(), &path);
                        self.emit(Ev::Part { dst: t, src: h, path, exact: true, narrow });
                    }
                    return Some(t);
                }
                // (Milestone LT1+, F7, LD515: `take` of a view-holding value
                // of a local, through no view: the result is a copy of what
                // the local holds, a read of it.)
                if let H::AddrOf(x) = &strip(p).kind
                    && (crate::types::holds_held(&x.ty, &d) || (d.f8 && crate::types::f8_pointee(&x.ty, &d)))
                    && let Some(id) = local_of_place(x)
                    && let Some(lv) = self.local_var[id]
                {
                    let v = self.view(p);
                    let pv = self.place_var(v);
                    self.write(Place::View(pv, Vec::new()), e.span, WriteKind::Take);
                    let t = self.temp();
                    self.emit(Ev::Copy { dst: t, srcs: vec![lv] });
                    self.fresh(t);
                    if let Some(k) = taken_key(p) {
                        self.emit(Ev::Emptied(k));
                    }
                    if let Some(q) = static_path(x) {
                        self.emit(Ev::Empty(q));
                    }
                    self.emit(Ev::Use(v, e.span));
                    return Some(t);
                }
                // (Any other `take` of a view is main's: J-b's `str`
                // elements in an instance's recheck; check.rs lets no other
                // operand holding a view struct's views through.)
                let v = self.view(p);
                self.write(Place::View(v, Vec::new()), e.span, WriteKind::Take);
                if let Some(k) = taken_key(p) {
                    self.emit(Ev::Emptied(k));
                }
                // The place holds the empty value (milestone A).
                if let H::AddrOf(x) = &strip(p).kind
                    && let Some(q) = static_path(x)
                {
                    self.emit(Ev::Empty(q));
                }
                self.emit(Ev::Use(v, e.span));
                None
            }
            // An atomic operation (milestone H): its values, then a read or
            // a write through the pointer, as `take` writes through one.
            H::Atomic(op, p, args, _) => {
                let v = self.arg_view(p);
                for a in args {
                    self.expr(a, Mode::Value);
                }
                self.emit(Ev::Activate(v, e.span, false));
                if op.writes() {
                    self.write(Place::View(v, Vec::new()), e.span, WriteKind::Swap);
                }
                self.emit(Ev::Use(v, e.span));
                None
            }
            H::Swap(a, b) => {
                let va = self.arg_view(a);
                let vb = self.arg_view(b);
                self.emit(Ev::Activate(va, e.span, false));
                self.emit(Ev::Activate(vb, e.span, false));
                // (Milestone V-b, Vbf-8: the places of views of view structs
                // through their place loans only, VB62; what they hold is
                // exchanged below.)
                let (pa, pb) = (self.place_var(va), self.place_var(vb));
                self.emit(Ev::Apart(pa, pb, e.span));
                self.write(Place::View(pa, Vec::new()), a.span, WriteKind::Swap);
                self.write(Place::View(pb, Vec::new()), b.span, WriteKind::Swap);
                self.emit(Ev::Use(va, e.span));
                self.emit(Ev::Use(vb, e.span));
                // Values holding views of view structs exchanged (milestone
                // V-b, plan §37.5.3, VB8).
                self.swap_views(a, b, va, vb);
                None
            }
            // (A view's clone is an error, check.rs; were it not, the copy
            // would view what the view does.)
            H::Clone(x) if is_view => {
                let v = self.view(x);
                let d = self.temp();
                self.emit(Ev::Copy { dst: d, srcs: vec![v] });
                return Some(d);
            }
            H::Clone(x) if let Some(name) = self.runs_user(&[TraitId::Clone], [&**x].into_iter(), "`clone`") => {
                self.user_op(&[x], None, e.span, &name);
                None
            }
            H::Clone(x) => {
                self.read_expr(x);
                None
            }
        };
        // (A view-typed value no arm above made: static only when provably
        // so, a literal; in an active function anything else is untracked,
        // the invariant in `expr`.)
        // (A holder no arm gave a variable comes from static storage: a
        // `take` of a global's element, say; a holder local can't be taken.)
        if is_view && self.active && view_like(&e.ty, &self.prog.defs()) && !static_view(e) {
            return Some(self.untracked(e.span));
        }
        if is_view { Some(self.static_var()) } else { None }
    }

    /// Put a branch's view value into the result variable `r`.
    fn collect(&mut self, r: Option<Var>, v: Option<Var>) {
        if let Some(r) = r {
            let srcs = v.into_iter().collect();
            self.emit(Ev::Copy { dst: r, srcs });
            // A join of views of view structs (milestone V-b, VB53, VB58):
            // each arm's held and place loans (its own where unknown).
            if let Some(&h) = self.held_of.get(&r) {
                let (hs, ps) = match v {
                    Some(v) => (vec![self.held_of.get(&v).copied().unwrap_or(v)], vec![self.place_var(v)]),
                    None => (Vec::new(), Vec::new()),
                };
                let own = v.is_some() && hs == v.into_iter().collect::<Vec<_>>();
                self.emit(Ev::Copy { dst: h, srcs: hs });
                if own {
                    self.fresh(h);
                }
                if let Some(&pl) = self.place_of.get(&r) {
                    self.emit(Ev::Copy { dst: pl, srcs: ps });
                }
            }
        }
    }

    fn loop_body(&mut self, b: &'a hir::Block, head: BlockId, exit: BlockId, result: Option<Var>) {
        self.loops.push(LoopCtx { head, exit, defers: self.frames.len(), result });
        self.block(b, Mode::Value);
        self.goto(head);
        self.loops.pop();
    }

    /// The value of a place expression.
    fn place_value(&mut self, e: &'a hir::Expr, mode: Mode) -> Option<Var> {
        // No value holding a view struct that holds a writable view is
        // copied out of a place reached through a read-only view of a view
        // struct (milestone V-b, plan §37.4.5, VB49, VB54: Rust's E0507).
        let ro_scrut = self.ro_scrut.take();
        if mode == Mode::Value && !matches!(ro_scrut, Some(None)) && crate::check::ro_through_vs(e, &self.prog.defs()) && writable_vs(&e.ty, &self.prog.defs()) {
            // (A whole `*x`, also through a closure's rewrite: NIT.)
            let what = place_text(e, self.f, self.prog).map_or("this value".to_string(), |t| if matches!(strip(e).kind, H::Deref(_)) && !t.starts_with('*') { format!("`*{t}`") } else { format!("`{t}`") });
            let shown = self.prog_show(&e.ty);
            // (A `match`'s scrutinee, LD302: only a binding that keeps a
            // writable view needs the copy refused.)
            let help = match ro_scrut {
                Some(Some(t)) => {
                    let shown = self.prog_show(&t);
                    let pat = match &t {
                        Type::Struct(id) if !self.prog.structs[*id].tuple => {
                            let fs: Vec<&str> = self.prog.structs[*id].fields.iter().map(|(n, _)| n.as_str()).collect();
                            format!(" (`{shown} {{ {} }}` in place of a name)", fs.join(", "))
                        }
                        _ => String::new(),
                    };
                    format!("bind the parts you read with patterns of their own{pat}: through a read-only view, a pattern binds them read-only, but a whole `{shown}` keeps its writable view")
                }
                _ => "take `var self` (a writable view), or copy only the fields you read".to_string(),
            };
            self.errors.push(
                Diag::error(e.span, format!("can't copy {what} out of a read-only view: it holds a writable view"))
                    .note(None, format!("{} copied out would let what is only read here be written through the copy", crate::names::a_code(&shown)))
                    .help(help),
            );
        }
        // W2 (milestone LT2x, X6, LD576): a str read out of a holder, as a
        // value: a copy of what the holder holds (the str is a copy of a
        // stored one, not a view of the holder's buffer).
        if self.active
            && e.ty == Type::Str
            && let H::Index(b, i) = &e.kind
            && self.holder(&b.ty)
        {
            let hv = match strip(b).kind {
                H::Local(h) if self.local_var[h].is_some() => {
                    let p = self.place(e);
                    self.read(p, e.span, true);
                    self.cover_placed();
                    self.local_var[h]
                }
                // (A field's, a global's, or a view's `[dyn]str`/`[N]str`: read
                // in place, static storage (gate 35: no view of a holder
                // exists, and no holder is stored but in a local), LD599.)
                _ if is_place(b) => {
                    let p = self.place(e);
                    self.read(p, e.span, true);
                    self.cover_placed();
                    None
                }
                _ => {
                    self.hold_ok = true;
                    let v = self.expr(b, Mode::Value);
                    self.hold_ok = false;
                    self.expr(i, Mode::Value);
                    v
                }
            };
            let t = self.temp();
            self.emit(Ev::Copy { dst: t, srcs: hv.into_iter().collect() });
            return Some(t);
        }
        if self.view_like(&e.ty) {
            if let H::Local(id) = e.kind
                && let Some(v) = self.local_var[id]
            {
                // Its value now, in a temporary: what runs next (a later
                // operand, a deferred statement) may give the variable a
                // new value, but the code has the old one.
                let t = self.temp();
                self.set_base(t, v);
                self.emit(Ev::Copy { dst: t, srcs: vec![v] });
                // A view of a view struct (milestone V-b, VB47): its held
                // and place loans now, snapshots.
                if let Some((h, pl)) = self.local_vs[id] {
                    let (ht, pt) = (self.temp(), self.temp());
                    self.emit(Ev::Copy { dst: ht, srcs: vec![h] });
                    self.emit(Ev::Copy { dst: pt, srcs: vec![pl] });
                    self.held_of.insert(t, ht);
                    self.place_of.insert(t, pt);
                }
                // A view instance that owns moves (milestone V-a, §32.8.2).
                if mode == Mode::Value && self.owner_type(&e.ty) {
                    let p = Place::Path(Path { root: Root::Local(id), proj: Vec::new() });
                    let before = self.moves;
                    self.mov(p, e, false);
                    if self.moves != before {
                        self.in_flight(e);
                    }
                }
                return Some(t);
            }
            // A view a view closure's capture holds, in its body (milestone
            // J): that capture's own loans; an element of a captured tuple
            // is that part of its value (milestone TH).
            if let Some((v, cap)) = self.capture_var(e) {
                let t = self.temp();
                self.set_base(t, v);
                self.emit(Ev::Copy { dst: t, srcs: vec![v] });
                if !std::ptr::eq(cap, e) {
                    let (path, exact) = self.tuple_path(e, cap);
                    self.emit(Ev::Part { dst: t, src: v, path, exact, narrow: None });
                } else if let H::Field(b, k) = &e.kind
                    && let H::Local(r) = b.kind
                    && let Some(&(h, pl)) = self.capture_held.get(&(r, *k))
                {
                    // (A captured view of a view struct, milestone V-b.)
                    let (ht, pt) = (self.temp(), self.temp());
                    self.emit(Ev::Copy { dst: ht, srcs: vec![h] });
                    self.emit(Ev::Copy { dst: pt, srcs: vec![pl] });
                    self.held_of.insert(t, ht);
                    self.place_of.insert(t, pt);
                }
                return Some(t);
            }
            // A view read through a view of a view struct (milestone V-b,
            // plan §37.4.2, VB4, VB57): the place is read through the view's
            // place loans, and the value is the view's held loans at the
            // part (never static); a whole `*u` is a copy of them only.
            let d = self.prog.defs();
            if !(mode == Mode::Value && self.owner_type(&e.ty))
                && let Some((x, path)) = held_path(e, &d)
            {
                let xv = self.view(x);
                let pl = Place::View(self.place_var(xv), field_projs(&path));
                self.read(pl, e.span, true);
                let h = self.held_or_fail(xv, e.span, &x.ty);
                let t = self.temp();
                self.set_base(t, h);
                self.emit(Ev::Copy { dst: t, srcs: vec![h] });
                // (Milestone LT1b-2, R2: of one lifetime of a split value.)
                let narrow = self.narrow_of(crate::types::viewed_struct(&x.ty, &d).as_ref(), &path);
                if !path.is_empty() {
                    self.emit(Ev::Part { dst: t, src: h, path: path.clone(), exact: true, narrow: narrow.clone() });
                }
                // A view of a view struct read out (`self.lx` of a `*Lexer`
                // field): its held loans are what this one's struct holds,
                // at the part (one level, §37.4.2).
                if self.vs(&e.ty) {
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![h] });
                    if !path.is_empty() {
                        self.emit(Ev::Part { dst: ht, src: h, path, exact: true, narrow });
                    }
                    self.held_of.insert(t, ht);
                }
                return Some(t);
            }
            // A view inside a rule 1 owner (milestone LT-S, rule 1, rule 3c):
            // a local's (`all[0].f`, `b.f` of a `box S`): the place is read,
            // and the value is the local's loans at the leaf, inexact (no
            // record lies below a leaf); through a view of a rule 4 target
            // (`p[0].f`): the view's held loans at the leaf.
            if let Some(op) = owner_place(e, &d)
                && let Some(lv) = self.local_var[op.id]
            {
                let p = self.place(e);
                let t = self.temp();
                self.set_base(t, lv);
                self.emit(Ev::Copy { dst: t, srcs: vec![lv] });
                self.emit(Ev::Part { dst: t, src: lv, path: op.at.clone(), exact: false, narrow: None });
                if self.vs(&e.ty) {
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![lv] });
                    self.emit(Ev::Part { dst: ht, src: lv, path: op.at, exact: false, narrow: None });
                    self.held_of.insert(t, ht);
                }
                if mode == Mode::Value && self.owner_type(&e.ty) {
                    let before = self.moves;
                    self.mov(p, e, false);
                    if self.moves != before {
                        self.in_flight(e);
                    }
                } else {
                    self.read(p, e.span, true);
                }
                return Some(t);
            }
            if !(mode == Mode::Value && self.owner_type(&e.ty))
                && let Some((x, path, projs, _)) = held_path_lts(e, &d)
            {
                let xv = self.view(x);
                let pl = Place::View(self.place_var(xv), projs);
                self.read(pl, e.span, true);
                let h = self.held_or_fail(xv, e.span, &x.ty);
                let t = self.temp();
                self.set_base(t, h);
                self.emit(Ev::Copy { dst: t, srcs: vec![h] });
                self.emit(Ev::Part { dst: t, src: h, path: path.clone(), exact: false, narrow: None });
                if self.vs(&e.ty) {
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![h] });
                    self.emit(Ev::Part { dst: ht, src: h, path, exact: false, narrow: None });
                    self.held_of.insert(t, ht);
                }
                return Some(t);
            }
            // A view a tuple holds (milestone Q): the tuple's loans (its
            // value now, as for a variable), and that part of its value
            // (milestone TH).
            if let Some(root) = tuple_root(e, &self.prog.defs()) {
                // A part that owns of an owning temporary view instance
                // (`mkw(..).it`, milestone V-a, the built core review's
                // MAJOR 1): the temporary is made (in flight, its remainder
                // dropped at its scope's end, as main's owner temporaries),
                // and the part moves out of it.
                if mode == Mode::Value && !is_place(root) && self.owner_type(&root.ty) && self.owner_type(&e.ty)
                    && let Some(path) = elem_path(e, root)
                {
                    let v = match self.expr(root, Mode::Value) {
                        Some(v) => v,
                        None => self.static_var(),
                    };
                    let site = self.temp_root(root);
                    let t = self.temp();
                    self.set_base(t, v);
                    self.emit(Ev::Copy { dst: t, srcs: vec![v] });
                    let narrow = self.narrow_of(Some(&root.ty), &path);
                    self.emit(Ev::Part { dst: t, src: v, path: path.clone(), exact: true, narrow });
                    let pl = Place::Path(Path { root: Root::Temp(site), proj: path.iter().map(|k| Proj::Field(*k)).collect() });
                    let before = self.moves;
                    self.mov(pl, e, false);
                    if self.moves != before {
                        self.in_flight(e);
                    }
                    return Some(t);
                }
                // (Read, not moved: a part of a view instance that owns
                // moves out of it, below, milestone V-a.)
                let v = match self.expr(root, Mode::Read) {
                    Some(v) => v,
                    None => self.static_var(),
                };
                let t = self.temp();
                self.set_base(t, v);
                self.emit(Ev::Copy { dst: t, srcs: vec![v] });
                // (A chain of elements, by `tuple_root`; were it not, a part
                // somewhere in the tuple, not exact: closed.)
                let (path, exact) = elem_path(e, root).map_or((Vec::new(), false), |p| (p, true));
                let narrow = self.narrow_of(Some(&root.ty), &path);
                self.emit(Ev::Part { dst: t, src: v, path: path.clone(), exact, narrow: narrow.clone() });
                // A view of a view struct taken out of a value (milestone
                // V-b, VB38, VB47): its held loans are a snapshot of the
                // value's, at the part.
                if self.vs(&e.ty) {
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![v] });
                    self.emit(Ev::Part { dst: ht, src: v, path, exact, narrow });
                    self.held_of.insert(t, ht);
                }
                // A part of a view instance that owns moves out of it
                // (milestone V-a, §32.8.2).
                if mode == Mode::Value && self.owner_type(&e.ty) {
                    let p = self.place(e);
                    let before = self.moves;
                    self.mov(p, e, false);
                    if self.moves != before {
                        self.in_flight(e);
                    }
                }
                return Some(t);
            }
            // A view instance that owns, reached through a view (`*p`):
            // moved, as an owner (refused through a view), with the loans
            // of the view (milestone V-a, the built core review's audit).
            if mode == Mode::Value && self.owner_type(&e.ty) {
                let p = self.place(e);
                let v = match &p {
                    Place::View(v, _) => Some(*v),
                    _ => None,
                };
                self.mov(p, e, false);
                return Some(match v {
                    Some(v) => {
                        let t = self.temp();
                        self.set_base(t, v);
                        self.emit(Ev::Copy { dst: t, srcs: vec![v] });
                        t
                    }
                    None => self.static_var(),
                });
            }
            // A str in storage: static. (Milestone LT2x, LD587: in an active
            // function, what raw memory gives is marked, never static.)
            let p = self.place(e);
            if self.active && matches!(p, Place::Untracked) {
                return Some(self.untracked(e.span));
            }
            self.read(p, e.span, true);
            return Some(self.static_var());
        }
        let p = self.place(e);
        if mode == Mode::Value && owns(&e.ty, &self.prog.defs()) {
            let tracked = matches!(&p, Place::Path(q) if matches!(q.root, Root::Local(_)));
            let before = self.moves;
            self.mov(p, e, false);
            // The moved value is in flight until what it is given to takes
            // it (milestone A, AD34; the core review's M4): a temporary of
            // the statement, dropped at an exit taken before that
            // (`f(x, g()?)`), as in Rust.
            if tracked && self.moves != before {
                self.in_flight(e);
            }
        } else {
            self.read(p, e.span, true);
        }
        None
    }

    /// The value of a view-like expression only read (`print`, `==`): an
    /// owning view struct (or V-a instance) isn't moved (milestone V-b,
    /// Vbf-16).
    fn view_read(&mut self, e: &'a hir::Expr) -> Var {
        if is_place(e) && self.owner_type(&e.ty) && (crate::types::holds_held(&e.ty, &self.prog.defs()) || self.holder(&e.ty)) {
            return match self.expr(e, Mode::Read) {
                Some(v) => v,
                None => self.static_var(),
            };
        }
        self.view(e)
    }

    /// Read `e` without moving it (`print`, `==`, `clone`).
    fn read_expr(&mut self, e: &'a hir::Expr) {
        if self.view_like(&e.ty) {
            self.read_next = matches!(e.kind, H::AddrOf(_) | H::Slice(..) | H::Retype(_));
            let v = self.view_read(e);
            self.read(Place::View(v, Vec::new()), e.span, true);
        } else if is_place(e) {
            let p = self.place(e);
            self.read(p, e.span, true);
        } else {
            self.expr(e, Mode::Read);
        }
    }

    /// A value `append` formats into a String: a str, or a String lent for
    /// the call (read-only); its variable, if it is a view.
    fn lend_read(&mut self, e: &'a hir::Expr) -> Option<Var> {
        if self.view_like(&e.ty) {
            return Some(self.view(e));
        }
        if e.ty == Type::String {
            let p = self.place_or_temp(e).with(Proj::Deref);
            return Some(self.borrow(p, &Type::Str, e.span, true));
        }
        self.expr(e, Mode::Value);
        None
    }

    /// The view a `for` loop keeps of its sequence.
    fn loop_view(&mut self, seq: &'a hir::Expr) -> Option<Var> {
        let ro = Type::Str;
        let site = self.site(seq.span, 0);
        self.loop_sites.insert(site);
        match &seq.ty {
            // A fixed array is copied when the loop starts: no view.
            Type::Array(..) => {
                self.read_expr(seq);
                None
            }
            Type::Slice(_, View::Raw) => {
                self.expr(seq, Mode::Value);
                None
            }
            t if t.is_owner() => {
                let p = self.place_or_temp(seq).with(Proj::Deref);
                Some(self.borrow(p, &ro, seq.span, false))
            }
            _ => Some(self.view(seq)),
        }
    }

    /// The program's implementation an operation (`op`, as written) on
    /// these values may run, as the callee in messages (milestone W).
    fn runs_user<'v>(&self, trs: &[TraitId], vals: impl Iterator<Item = &'v hir::Expr>, op: &str) -> Option<String> {
        let d = self.prog.defs();
        vals.filter_map(|v| crate::types::runs_user(trs, &v.ty, &d)).next().map(|i| if i.starts_with("the ") { format!("{i} that {op} may run") } else { format!("the {i} that {op} may run") })
    }

    /// An operation that may run the program's code (milestone W, plan
    /// §25.10): a call for the global-owner rule, every value it evaluates
    /// held across it as a read-only view, `append`'s target (`target`) as
    /// a writable one.
    fn user_op(&mut self, vals: &[&'a hir::Expr], target: Option<&'a hir::Expr>, span: Span, name: &str) {
        let tv = target.map(|p| self.arg_view(p));
        let mut held: Vec<Var> = Vec::new();
        for a in vals {
            if self.view_like(&a.ty) {
                // (A view made here is read-only: the operation only reads.)
                self.read_next = matches!(a.kind, H::AddrOf(_) | H::Slice(..) | H::Retype(_));
                let v = self.view_read(a);
                self.read(Place::View(v, Vec::new()), a.span, true);
                held.push(v);
            } else if is_place(a) {
                let p = self.place(a);
                if let Some(g) = self.hold(&p, a.span) {
                    held.push(g);
                }
                self.read(p, a.span, true);
            } else {
                self.expr(a, Mode::Read);
            }
        }
        if let Some(pv) = tv {
            self.emit(Ev::Activate(pv, span, false));
            self.write(Place::View(pv, Vec::new()), span, WriteKind::Append);
        }
        self.emit(Ev::Call(span, name.to_string()));
        for v in held {
            self.emit(Ev::Use(v, span));
        }
        if let Some(pv) = tv {
            self.emit(Ev::Use(pv, span));
        }
    }

    /// A call with these parameter types; the result's variable if it is a
    /// view (it has the loans of the one view argument: the one-input rule).
    /// `sources`: the parameters the result may view (the one-input rule).
    fn call(&mut self, params: &[Type], ret: &Type, args: &'a [hir::Expr], name: &str, span: Span, sources: &[usize]) -> Option<Var> {
        self.call_shared(params, ret, args, name, span, sources, &[], None)
    }

    /// `call`, and the arguments (`shared`) whose held loans a result
    /// that is a view only through its type arguments carries (milestone
    /// V-a, plan §32.6, VA5).
    #[allow(clippy::too_many_arguments)]
    fn call_shared(&mut self, params: &[Type], ret: &Type, args: &'a [hir::Expr], name: &str, span: Span, sources: &[usize], shared: &[usize], callee: Option<usize>) -> Option<Var> {
        let r = self.call_shared_inner(params, ret, args, name, span, sources, shared, callee);
        self.r5_mark = false;
        // (LT1p-c11, LD739: in a function where F8 views can be, a result
        // that views an F8 pointee from a function without an F8 result
        // (a direct call's, a `dyn` call's, a function value's: neither
        // can name an F8 pointee's lifetime, LD738) views static storage:
        // its held set is empty, as an F8 parameter's not at an F8
        // position is (LD721). An F8 result's held set is the callee's
        // routing's, or unknown (refused). Sound because of four
        // refusals, each marked "LD739 relies on this": (1) f8walk.rs
        // `Ctx::Ret`, an F8 view to a result naming no F8 lifetime; (2)
        // f8walk.rs `Ctx::Arg`, an F8 view to a non-F8 parameter; (3) a
        // view of an owner (check.rs, `&` of a view-holding value) or an
        // LT2x holder (`place_rule`) holding views; (4) a written lifetime
        // on a trait's method (regions.rs) and LD738's `fn_value_gate`.
        // A change to any of them must be checked against this branch.)
        if let Some(v) = r
            && self.prog.f8_on.get()
            && !self.held_of.contains_key(&v)
            && crate::types::f8_ptr(ret, &self.prog.defs())
            && callee.is_none_or(|g| !crate::check::f8_result(self.prog, g))
        {
            let h = self.static_var();
            self.held_of.insert(v, h);
        }
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn call_shared_inner(&mut self, params: &[Type], ret: &Type, args: &'a [hir::Expr], name: &str, span: Span, sources: &[usize], shared: &[usize], callee: Option<usize>) -> Option<Var> {
        // (Taken before the arguments, whose calls route their own.)
        let r5 = std::mem::take(&mut self.r5_next);
        // (The callee's regions: an `Own` call's instance's, milestone LT2u.)
        let prog = self.prog;
        let own_targs = self.own_targs.take();
        let creg = callee.and_then(|f| match own_targs {
            Some(t) => prog.call_regions(f, t),
            None => prog.regions_of(&prog.funcs[f]),
        });
        let clamp = std::mem::take(&mut self.clamp_next);
        let mut views = Vec::new();
        let mut from = Vec::new();
        let mut held_from = Vec::new();
        let mut args_w = Vec::new();
        let mut owned: Vec<&'a hir::Expr> = Vec::new();
        let mut held_lend: Vec<(Var, Var)> = Vec::new();
        let mut arg_vars: Vec<(usize, Var)> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            // An argument beyond the parameters (a C variadic function's,
            // milestone Q2) is one of its own type.
            // (A view closure given to a type parameter, milestone J: a
            // view argument, its loans the closure's, plan §30.5.6.)
            let pt = params.get(i).filter(|t| self.view_like(t)).or_else(|| self.view_like(&a.ty).then_some(&a.ty)).or(params.get(i)).or(Some(&a.ty));
            // Milestone LT2x: W9, a holder given to a parameter written `+
            // 'a`; W5, klc's `truncate<str>`/`rotate_in<str>` given a holder
            // local's view (LD585: their bodies only move or drop elements
            // within it); else, for X7's message, where it goes.
            // (W7 for a `box dyn F`: its `Fn`-family call, the receiver `&h`
            // lent, or `h` moved for `FnOnce`.)
            let fn_holder = if self.active && i == 0 { self.fn_call_holder(callee, name, a) } else { None };
            if self.active {
                let regions = callee.and_then(|f| self.prog.regions_of(&self.prog.funcs[f]));
                if let Some((_, by_value)) = fn_holder {
                    if by_value {
                        self.hold_ok = true;
                    } else {
                        self.place_ok = true;
                    }
                } else if self.holder(&a.ty) && regions.is_some_and(|r| r.obj.get(i).is_some_and(|o| o.is_some())) {
                    self.hold_ok = true;
                } else if self.holder(&a.ty) {
                    let pname = callee.and_then(|f| self.prog.funcs[f].params.get(i).map(|&p| self.prog.funcs[f].locals[p].name.clone())).unwrap_or_default();
                    self.use_what = Some(match params.get(i) {
                        // (A `self: Self` call through its trait object, the
                        // built review's MINOR 7.)
                        Some(Type::Param(_)) if callee.is_none() && i == 0 => format!("it is moved into `{name}` (`self: Self`) through its trait object, which klc doesn't follow yet"),
                        Some(Type::Param(_)) => format!("it is given to `{name}` as a type argument, which stands for a type that can be stored"),
                        Some(t) if crate::types::holder_type(t) && matches!(t, Type::DynPtr(..)) => format!("it is given to {}, which is `{}` (`'static`): a parameter takes a value holding views only where its type is written `+ 'a`", param_text(name, &pname, i), self.prog_show(t)),
                        Some(t) if crate::types::holder_type(t) => format!("it is given to {}, a `{}` whose strs are static", param_text(name, &pname, i), self.prog_show(t)),
                        _ => format!("it is given to `{name}`"),
                    });
                } else if callee.is_some_and(|f| lib_moves_only(self.prog, f)) && i == 0 && self.receiver_holder(a).is_some() {
                    self.place_ok = true;
                }
            }
            match pt {
                Some(t) if self.view_like(t) => {
                    let v = self.arg_view(a);
                    self.hold_ok = false;
                    self.place_ok = false;
                    self.use_what = None;
                    // (The lent receiver carries what the box holds: rule 7's
                    // object set, LD563.)
                    let v = match fn_holder {
                        Some((hv, false)) => {
                            let t = self.temp();
                            self.set_base(t, v);
                            self.emit(Ev::Copy { dst: t, srcs: vec![v, hv] });
                            t
                        }
                        _ => v,
                    };
                    views.push(v);
                    arg_vars.push((i, v));
                    // (A result a signature routes from this argument's held
                    // lifetimes only, beside other sources: a view made
                    // through what it holds, not through it. Milestone LT1,
                    // LD20, m1.)
                    let held_src = sources.len() > 1 && sources.contains(&i) && self.vs(&a.ty) && creg.is_some_and(|r| r.held_only(i));
                    if sources.contains(&i) && !held_src {
                        from.push(v);
                    }
                    // A view of a view struct (milestone V-b, VB41): the call
                    // lends through its held loans too; a view struct or a
                    // value holding one lends per loan (VA31's rule).
                    if self.vs(&a.ty) {
                        let h = self.held_or_fail(v, a.span, &a.ty);
                        held_lend.push((v, h));
                        if held_src {
                            from.push(h);
                        }
                        self.per_loan.insert(v);
                    } else if crate::types::holds_held(&a.ty, &self.prog.defs()) {
                        self.per_loan.insert(v);
                    }
                    if shared.contains(&i) {
                        held_from.push(self.held_of.get(&v).copied().unwrap_or(v));
                    }
                    // (And, at a call given a view instance, a closure
                    // beside it: its captures are apart too, milestone V-a,
                    // VA31.)
                    if crate::types::holds_view_instance(&a.ty, &self.prog.defs()) || (crate::types::is_closure(&a.ty, &self.prog.defs()) && args.iter().any(|b| crate::types::holds_view_instance(&b.ty, &self.prog.defs()))) {
                        self.per_loan.insert(v);
                    }
                    args_w.push((v, view_writes(t, &self.prog.defs())));
                    // A view instance that owns is also consumed (milestone
                    // V-a, plan §32.8.2), and so is a view struct that owns
                    // (milestone V-b, Vbf-1: it was dropped twice).
                    if (crate::types::view_instance(&a.ty, &self.prog.defs()) || crate::types::holds_held(&a.ty, &self.prog.defs()) || self.holder(&a.ty)) && self.owner_type(&a.ty) {
                        owned.push(a);
                    }
                }
                _ => {
                    self.expr(a, Mode::Value);
                    self.hold_ok = false;
                    self.place_ok = false;
                    self.use_what = None;
                    owned.push(a);
                }
            }
        }
        // The values in flight are the callee's now (milestone A).
        for a in owned {
            self.consume(a);
        }
        // Milestone LT1b-2 (plan §38.30.3 R3, LD256, LD271): the split
        // arguments (a split parameter of the instance's type, LD273), each
        // with what it holds (a view's held snapshot, a value's own loans);
        // what a non-split result routes from each, narrowed to the
        // lifetimes that reach it (`swap`: the source `from` takes in its
        // place). Made before the call: they read the records there.
        let lt_r = creg.filter(|r| r.split.iter().any(|s| s.is_some()) || r.ret_split.is_some());
        let mut splits: Vec<(usize, Var, Var, crate::names::regions::Split, Type)> = Vec::new();
        let mut swap: HashMap<Var, Var> = HashMap::new();
        // (A split result's sources per declared lifetime, R3, LD257.)
        let mut per_from: Option<[Vec<Var>; 2]> = None;
        if let Some(r) = lt_r {
            for &(i, v) in &arg_vars {
                let Some(sp) = r.split.get(i).cloned().flatten() else { continue };
                let Some((held, dt, _)) = params.get(i).and_then(|t| self.prog.split_ty(t)) else { continue };
                if held != sp.held {
                    continue;
                }
                let base = if held {
                    match held_lend.iter().find(|x| x.0 == v) {
                        Some(x) => x.1,
                        None => continue,
                    }
                } else {
                    v
                };
                splits.push((i, v, base, sp, dt));
            }
            if let Some((_, rl)) = r.ret_split
                && self.prog.split_leaves(ret).is_some()
            {
                let mut pf: [Vec<Var>; 2] = [Vec::new(), Vec::new()];
                for (j, fj) in pf.iter_mut().enumerate() {
                    for &(i, v) in &arg_vars {
                        if let Some((_, _, base, sp, dt)) = splits.iter().find(|x| x.0 == i).cloned() {
                            let reach: BTreeSet<u8> = (0..2u8).filter(|&k| r.reaches_label(&[sp.lts[k as usize]], rl[j])).collect();
                            if sp.held && r.reaches_label(&r.own[i], rl[j]) {
                                fj.push(self.place_var(v));
                            }
                            if !reach.is_empty() {
                                fj.push(self.narrow_to(base, &dt, &reach));
                            }
                        } else if r.reaches_label(&r.own[i], rl[j]) || r.reaches_label(&r.held[i], rl[j]) {
                            fj.push(v);
                        }
                    }
                }
                per_from = Some(pf);
            } else {
                let rl = r.ret_labels().to_vec();
                for (_, v, base, sp, dt) in splits.clone() {
                    let reach: BTreeSet<u8> = (0..2u8).filter(|&j| rl.iter().any(|&x| r.reaches_label(&[sp.lts[j as usize]], x))).collect();
                    if reach.len() != 1 {
                        continue;
                    }
                    let n = self.narrow_to(base, &dt, &reach);
                    swap.insert(base, n);
                    // (A view whose own lifetime routes too: its place and
                    // the narrowed held set.)
                    if sp.held && from.contains(&v) {
                        let w = self.temp();
                        let pl = self.place_var(v);
                        self.emit(Ev::Copy { dst: w, srcs: vec![pl, n] });
                        swap.insert(v, w);
                    } else if !sp.held {
                        swap.insert(v, n);
                    }
                }
            }
        }
        for &v in &views {
            self.emit(Ev::Activate(v, span, false));
        }
        if args_w.len() > 1 {
            self.emit(Ev::Args(args_w.clone(), span));
        }
        // The callee may write what a writable argument views, and read
        // what any views.
        for &(v, w) in &args_w {
            if self.per_loan.contains(&v) {
                self.write(Place::View(v, Vec::new()), span, WriteKind::LendHeld);
            } else if w {
                self.write(Place::View(v, Vec::new()), span, WriteKind::Lend);
            } else {
                self.read(Place::View(v, Vec::new()), span, true);
            }
            if let Some(&(_, h)) = held_lend.iter().find(|x| x.0 == v) {
                self.write(Place::View(h, Vec::new()), span, WriteKind::LendHeld);
            }
        }
        // A callee's `'static` positions (milestone LT1, LD31): its own
        // value's (a `str`'s is own.rs's judgement), or what its target
        // holds (LD113: the held set, not the place loan).
        if let Some(r) = creg {
            for &(i, v) in &arg_vars {
                let pname = callee.and_then(|f| self.prog.funcs[f].params.get(i).map(|&p| self.prog.funcs[f].locals[p].name.clone())).unwrap_or_default();
                // (Milestone LT1b-2, LD31 per lifetime: a split argument's
                // narrowed set of each `'static` lifetime only.)
                if let Some((_, _, base, sp, dt)) = splits.iter().find(|x| x.0 == i).cloned() {
                    // (A view's own lifetime, LT1's: its value.)
                    if sp.held && r.static_own(i) {
                        self.emit(Ev::Static(v, args[i].span, format!("`{name}`'s parameter `{pname}` is `'static`")));
                    }
                    for j in 0..2u8 {
                        if r.outlives(sp.lts[j as usize], crate::names::regions::STATIC) {
                            let n = self.narrow_to(base, &dt, &[j].into_iter().collect());
                            let part = self.lt_parts(&dt, j, &pname);
                            self.emit(Ev::Static(n, args[i].span, format!("what `{name}`'s parameter `{pname}` holds in {part} is `'static`")));
                        }
                    }
                    continue;
                }
                if r.static_own(i) && params.get(i).is_some_and(|t| *t != Type::Str) {
                    self.emit(Ev::Static(v, args[i].span, format!("`{name}`'s parameter `{pname}` is `'static`")));
                }
                if r.static_held(i)
                    && let Some(&(_, h)) = held_lend.iter().find(|x| x.0 == v)
                {
                    self.emit(Ev::Static(h, args[i].span, format!("what `{name}`'s parameter `{pname}` holds is `'static`")));
                }
            }
        }
        self.emit(Ev::Call(span, name.to_string()));
        // (Milestone LT1x, R4: the callee may have moved views between the
        // parts of what it was lent; its caller forgets its records of them.)
        // (Milestone LT1+, F4: a flowing callee may store, into what each of
        // its writable parameters reaches, every argument set whose lifetime
        // outlives that place's: routed by its signature, in place of the
        // merge.)
        // (Milestone LT2u G5, LD613: a call of a program's template given a
        // plain view flows by its instance's signature into every writable
        // destination, as Rust's invariance; so does one of such an instance.)
        let own_flow = own_targs.is_some() || callee.is_some_and(|g| prog.own_instances.contains(&g));
        if let Some(g) = callee.filter(|g| self.flowing.contains(g) || own_flow) {
            self.flow_call(g, params, args, &arg_vars, &held_lend, span, name, if own_flow { creg } else { None });
        } else if callee.is_some_and(|g| self.xpart.contains(&g)) {
            let mut lent = views.clone();
            lent.extend(held_lend.iter().map(|x| x.1));
            self.emit(Ev::Merge { lent });
        }
        for &v in &views {
            self.emit(Ev::Use(v, span));
        }
        if !self.view_like(ret) {
            return None;
        }
        // Its result's sites into `r5_sites` (milestone LT3b, M9, LD471,
        // LD477): an admitted call's, or one of klc's lib/iter.kl
        // functions' (`iter()`, `bytes()`, an iterator's `next`). Only R6's
        // note reads them.
        self.r5_mark = r5 || callee.is_some_and(|g| self.prog.funcs[g].name.contains("$iter."));
        // An admitted call (milestone LT2, R5, LD229): the result is a child
        // of what every view argument holds (a view of a view struct's or
        // view instance's held loans, or a value's own), never a copy: an
        // item made through a held loan that copies a writable one must
        // conflict with a write through that one (`s15`, `s16`).
        if r5 {
            // (A view of a value, `&it` for `var self`: what the value
            // holds, its held set; the items never view its own fields
            // (VB63). Any other view argument, a slice `rs[..]` or a value:
            // its own set, which holds what its views view.)
            let srcs: Vec<Var> = arg_vars
                .iter()
                .map(|&(i, v)| match &args[i].ty {
                    Type::Ptr(_, View::Mut | View::Const) => held_lend.iter().find(|x| x.0 == v).map(|x| x.1).or_else(|| self.held_of.get(&v).copied()).unwrap_or(v),
                    _ => v,
                })
                .collect();
            // (Milestone LT2w, LD675: through a read-only loan the result
            // views read-only, `*Rest`'s strs of `t`.)
            self.clamp_r5 = clamp;
            let r = self.call_result(ret, span, name, srcs);
            self.clamp_r5 = false;
            return r;
        }
        // A split result (milestone LT1b-2, R3, LD257): made per declared
        // lifetime `j` from what reaches its label (each split argument
        // narrowed, before the call, to the lifetimes that do), with its
        // records. Also where the held class would copy what one split view
        // argument holds (LD282: the class's copy may permute the parts,
        // `flip`; per lifetime, each part is what reaches its label).
        // (Verify1 MINOR 1, LD289: first only where the held class's one
        // view argument is a split one; a non-split view struct's goes to
        // the held class, as before LD282, and the per-lifetime result
        // after it.)
        let class_case = callee.is_some_and(|f| self.classes.contains_key(&f)) && matches!(from[..], [v] if held_lend.iter().any(|x| x.0 == v));
        let split_src = matches!(from[..], [v] if splits.iter().any(|x| x.1 == v));
        let early = !class_case || split_src;
        if early
            && let Some(pf) = per_from.take()
        {
            return Some(self.split_result(ret, span, name, pf));
        }
        // A held result (milestone V-b, plan §37.4.3, VB28, VB42): a copy of
        // the argument's held loans at the callee's part, or a view made
        // through them; a result that is itself a view of a view struct
        // holds what the argument's struct holds.
        if let Some(f) = callee
            && let Some((class, part)) = self.classes.get(&f).cloned()
            && let [v] = from[..]
            && let Some(&(_, h)) = held_lend.iter().find(|x| x.0 == v)
        {
            // (Milestone LT1b-2, R3: a split argument's held set narrowed to
            // the lifetimes reaching the result.)
            let h = swap.get(&h).copied().unwrap_or(h);
            let r = match class {
                // ⊤: no return seen yet (or none: the callee never returns a
                // view), the identity of the fixpoint's join (VB48).
                HeldClass::Copy if part.is_none() => Some(self.static_var()),
                HeldClass::Copy => {
                    let r = self.temp();
                    self.set_base(r, h);
                    self.emit(Ev::Copy { dst: r, srcs: vec![h] });
                    // (Vbf-22: a part, or somewhere within, not all of it.)
                    if let Some((path, exact)) = part.filter(|p| !p.0.is_empty() || !p.1) {
                        self.emit(Ev::Part { dst: r, src: h, path, exact, narrow: None });
                    }
                    Some(r)
                }
                HeldClass::Child => self.call_result(ret, span, name, vec![h]),
                HeldClass::Place => None,
            };
            if let Some(r) = r {
                if self.vs(ret) {
                    let ht = self.temp();
                    self.emit(Ev::Copy { dst: ht, srcs: vec![h] });
                    self.fresh(ht);
                    self.held_of.insert(r, ht);
                }
                return Some(r);
            }
        }
        if let Some(pf) = per_from {
            return Some(self.split_result(ret, span, name, pf));
        }
        let from: Vec<Var> = from.iter().map(|v| swap.get(v).copied().unwrap_or(*v)).collect();
        if self.vs(ret) {
            let r = self.call_result(ret, span, name, from.clone());
            if let (Some(r), [v]) = (r, &from[..])
                && let Some(&(_, h)) = held_lend.iter().find(|x| x.0 == *v)
            {
                let ht = self.temp();
                self.emit(Ev::Copy { dst: ht, srcs: vec![h] });
                self.fresh(ht);
                self.held_of.insert(r, ht);
            }
            return r;
        }
        // A result that is a view only through its type arguments (milestone
        // V-a, VA5): the loans the sharing arguments hold, not the loans
        // of the places their views view.
        if !held_from.is_empty() {
            let r = self.call_result(ret, span, name, from);
            let d = self.temp();
            let mut srcs: Vec<Var> = r.into_iter().collect();
            srcs.extend(held_from);
            self.emit(Ev::Copy { dst: d, srcs });
            self.fresh(d);
            return Some(d);
        }
        self.call_result(ret, span, name, from)
    }

    /// A call's view result, from the view arguments `from` that the
    /// one-input rule names.
    fn call_result(&mut self, ret: &Type, span: Span, name: &str, from: Vec<Var>) -> Option<Var> {
        // The result is a view made through the view argument: a view of
        // its own, so a write through the argument conflicts with it. It
        // points somewhere inside what the argument views, not at it, so
        // its loan is opaque there: what is projected from its target
        // isn't a part of the argument's path (milestone I, the second
        // verification's BLOCKER 2; main took `vn.at(0).d` for `vn.b`).
        let write = view_writes(ret, &self.prog.defs());
        let hidden = self.prog.index_calls.contains(&(span.lo, span.hi));
        if let [v] = from[..] {
            let site = self.site(span, 3);
            self.call_sites.insert(site, (name.to_string(), hidden));
            if self.r5_mark {
                self.r5_sites.insert(site);
            }
            let defer = self.defer();
            let d = self.temp();
            self.set_base(d, v);
            self.emit(Ev::Borrow { dst: d, site, place: Place::View(v, Vec::new()), write, span, reserved: false, defer, opaque: true, clamp: self.clamp_r5 });
            // A tuple the callee made: its elements are apart (milestone TH).
            self.emit(Ev::Valid { dst: d, ty: ret.clone() });
            return Some(d);
        }
        let mut each = Vec::new();
        for v in from {
            let site = self.site(span, 3);
            self.call_sites.insert(site, (name.to_string(), hidden));
            if self.r5_mark {
                self.r5_sites.insert(site);
            }
            let defer = self.defer();
            let t = self.temp();
            self.emit(Ev::Borrow { dst: t, site, place: Place::View(v, Vec::new()), write, span, reserved: false, defer, opaque: true, clamp: self.clamp_r5 });
            each.push(t);
        }
        let d = self.temp();
        self.emit(Ev::Copy { dst: d, srcs: each });
        self.emit(Ev::Valid { dst: d, ty: ret.clone() });
        Some(d)
    }

    fn match_expr(&mut self, e: &'a hir::Expr, s: &'a hir::Expr, arms: &'a [hir::Arm], mode: Mode) -> Option<Var> {
        // (Milestone LT2x: the arms' bodies take the `match`'s permission.)
        let tok = std::mem::take(&mut self.trans_ok);
        // An `Option` or `Result` holding a view (milestone O): its views
        // are bound with its loans. It lives only in a local (or is a
        // temporary): views can't be stored anywhere else, or pointed to.
        // A view instance that owns (milestone V-a, the built review's
        // BLOCKER 1) is an owner too: a place is matched in place (its
        // loans read, not moved), a temporary is taken by the arms.
        let owning = self.view_like(&s.ty) && self.owner_type(&s.ty);
        // An owning scrutinee reached through a read-only view is matched in
        // place, but a binding by value of a view struct or enum holding a
        // writable view would copy it out writable: VB54's refusal, with
        // LD302's help (LTSfu9, LD307).
        if owning && crate::check::ro_through_vs(s, &self.prog.defs()) {
            let d = self.prog.defs();
            if let Some(t) = arms.iter().flat_map(|a| &a.pats).flat_map(Pat::binds).map(|id| &self.f.locals[id].ty).find(|t| writable_vs(t, &d)).cloned() {
                let what = place_text(s, self.f, self.prog).map_or("this value".to_string(), |t| if matches!(strip(s).kind, H::Deref(_)) && !t.starts_with('*') { format!("`*{t}`") } else { format!("`{t}`") });
                let shown = self.prog_show(&t);
                let pat = match &t {
                    Type::Struct(id) if !self.prog.structs[*id].tuple => {
                        let fs: Vec<&str> = self.prog.structs[*id].fields.iter().map(|(n, _)| n.as_str()).collect();
                        format!(" (`{shown} {{ {} }}` in place of a name)", fs.join(", "))
                    }
                    _ => String::new(),
                };
                self.errors.push(
                    Diag::error(s.span, format!("can't copy a part of {what} out of a read-only view: it binds {} whole, which holds a writable view", crate::names::a_code(&shown)))
                        .note(None, format!("{} copied out would let what is only read here be written through the copy", crate::names::a_code(&shown)))
                        .help(format!("bind the parts you read with patterns of their own{pat}: through a read-only view, a pattern binds them read-only, but a whole `{shown}` keeps its writable view")),
                );
            }
        }
        // An owning part of an owning temporary view instance
        // (`mkwe(..).e`, the built verification's MAJOR 1): moved out of
        // the temporary (`place_value`'s part of a temporary), then matched
        // as a temporary in flight.
        let part_of_temp = owning && is_place(s) && tuple_root(s, &self.prog.defs()).is_some_and(|r| !is_place(r)) && elem_path(s, tuple_root(s, &self.prog.defs()).unwrap()).is_some();
        let sv = if part_of_temp {
            Some(match self.expr(s, Mode::Value) {
                Some(v) => v,
                None => self.static_var(),
            })
        } else if owning {
            Some(match self.expr(s, if is_place(s) { Mode::Read } else { Mode::Value }) {
                Some(v) => v,
                None => self.static_var(),
            })
        } else if self.view_like(&s.ty) {
            // A place reached through a read-only view (VB49, LD92) is copied
            // only into the bindings (LTSfu, LD302): each has the read-only
            // type (check.rs `ro_pat`), so the copy is accepted unless one
            // still holds a writable view (a whole view struct or enum, or
            // a tuple or `Option` around one: VB54).
            let d = self.prog.defs();
            if crate::check::ro_through_vs(s, &d) {
                let bad = arms.iter().flat_map(|a| &a.pats).flat_map(Pat::binds).map(|id| &self.f.locals[id].ty).find(|t| view_writes(t, &d)).cloned();
                self.ro_scrut = Some(bad);
            }
            let v = self.view(s);
            self.ro_scrut = None;
            Some(v)
        } else {
            None
        };
        let d = self.prog.defs();
        let sp = match &s.kind {
            H::Local(id) if sv.is_some() => Some(Place::Path(Path { root: Root::Local(*id), proj: Vec::new() })),
            _ if part_of_temp => None,
            // A place reached through a view of a view struct held in a
            // local (milestone V-b): by its place loans, for the bindings
            // by address.
            _ if sv.is_some() && held_path(s, &d).is_some_and(|(x, _)| matches!(x.kind, H::Local(_))) => {
                let (x, path) = held_path(s, &d).unwrap();
                let xv = self.view(x);
                Some(Place::View(self.place_var(xv), field_projs(&path)))
            }
            _ if owning && is_place(s) => Some(self.place(s)),
            _ if sv.is_some() => None,
            _ if is_place(s) => Some(self.place(s)),
            _ => {
                self.expr(s, Mode::Value);
                None
            }
        };
        // A temporary that owns (milestone A): each arm takes it, and drops
        // what its bindings leave at its end (plan §27.3.5).
        let scrut_temp = ((sv.is_none() || owning) && !is_place(s) && self.owning_temp(s, Mode::Value)) || (part_of_temp && { let id = self.temp_root(s); self.temps.contains_key(&id) });
        // The variants the arms so far took without a guard (milestone A):
        // a later arm knows the value isn't one of them.
        let mut covered: BTreeSet<usize> = BTreeSet::new();
        let nvariants = match &s.ty {
            Type::Tagged(id) => self.prog.enums[*id].variants.len(),
            _ => 0,
        };
        if let Some(p) = &sp {
            // The tag and the values the patterns test are the place's own
            // bytes (a shallow read), but a string pattern (milestone Q)
            // reads a String's bytes too.
            let deep = arms.iter().flat_map(|a| &a.pats).any(has_str);
            self.read(p.clone(), s.span, deep);
        }
        // With a guard, the place is held from the tag's read until the
        // arm taken has bound its values (from the place itself: the code
        // makes no copy), so no guard can change it. Views bound from it
        // are made through the hold.
        let hold = match &sp {
            Some(p) if arms.iter().any(|a| a.guard.is_some()) => {
                let g = self.hold(p, s.span);
                if g.is_some() {
                    let site = self.site(s.span, 0);
                    self.match_sites.insert(site);
                }
                g
            }
            _ => None,
        };
        let r = if self.view_like(&e.ty) { Some(self.temp()) } else { None };
        self.vs_join_var(r, &e.ty);
        let join = self.new_block();
        for arm in arms {
            let (body, next) = (self.new_block(), self.new_block());
            self.branch(&[body, next]);
            self.cur = Some(body);
            let mut moves: Vec<(Place, &'a hir::Expr, LocalId)> = Vec::new();
            for p in &arm.pats {
                self.bind(p, &sp, s, &mut moves, hold, sv);
            }
            if let Some(g) = &arm.guard {
                // The owner bindings (moved out of the place, or out of a
                // temporary) are only on loan to the guard: if it fails, the
                // next arm binds the same values again. So the guard can't
                // move them, and no view of them may outlive it.
                let defs = self.prog.defs();
                let owned: Vec<LocalId> = arm.pats.iter().flat_map(Pat::binds).filter(|&id| owns(&self.f.locals[id].ty, &defs)).collect();
                self.guard_locals = owned.clone();
                // A guard is a temporary scope (milestone A, the review's
                // B2): it runs only when its arm is tried.
                self.cur_span = g.span;
                self.push_frame(FrameKind::Temp(DropAt::Guard));
                self.expr(g, Mode::Value);
                self.cur_span = g.span;
                self.pop_frame();
                self.guard_locals.clear();
                let (pass, fail) = (self.new_block(), self.new_block());
                self.branch(&[pass, fail]);
                self.cur = Some(fail);
                for id in owned {
                    let p = Place::Path(Path { root: Root::Local(id), proj: Vec::new() });
                    self.write(p, g.span, WriteKind::GuardEnd);
                }
                self.goto(next);
                self.cur = Some(pass);
            }
            // The arm is chosen: the hold ends (before the values move).
            self.release(hold, arm.body.span);
            for (p, x, local) in moves {
                if let Place::Path(from) = &p {
                    self.emit(Ev::Bound { local: Path { root: Root::Local(local), proj: Vec::new() }, from: from.clone() });
                }
                self.mov_from(p, x, false, MoveSite::Bind(local));
            }
            // Milestone A: the arm's frame, with what it drops at its end
            // (and at an exit from its body): a matched temporary's
            // remainder, then its bindings that own, last first.
            self.push_frame(FrameKind::Arm);
            if scrut_temp {
                self.consume(s);
                let rest = if arm.pats.len() == 1 { self.rest_of(&arm.pats[0], &s.ty, &covered, nvariants) } else { self.rest_of(&Pat::Wild, &s.ty, &covered, nvariants) };
                if !rest.is_none() {
                    self.rests.push((arm as *const hir::Arm as usize, rest));
                    let k = self.frames.len() - 1;
                    self.frames[k].items.push(Item::Rest(s.ty.clone(), arm.body.span, sv));
                }
            }
            // A local matched in place: the variants this arm rules out
            // hold nothing here (plan §27.4).
            if let (Some(Place::Path(p)), Type::Tagged(eid)) = (&sp, &s.ty)
                && matches!(p.root, Root::Local(_))
            {
                let live = self.live_variants(arm, &covered, nvariants);
                let d = self.prog.defs();
                for (vi, vd) in self.prog.enums[*eid].variants.iter().enumerate() {
                    if live.contains(&vi) {
                        continue;
                    }
                    for (k, ft) in vd.fields.iter().enumerate() {
                        if owns(ft, &d) {
                            let mut q = p.clone();
                            q.proj.push(Proj::Payload(vi as u32, k as u32));
                            self.emit(Ev::Empty(q));
                        }
                    }
                }
            }
            for p in &arm.pats {
                for id in p.binds() {
                    // (A view instance that owns too: milestone V-a.)
                    if self.owner_local(id) {
                        let k = self.frames.len() - 1;
                        self.frames[k].items.push(Item::Local(id));
                    }
                }
            }
            // The arm's body is a temporary scope.
            self.push_frame(FrameKind::Temp(DropAt::ArmBody));
            self.hold_ok = tok;
            let v = self.expr(&arm.body, mode);
            self.consume(&arm.body);
            let end = Span { lo: arm.body.span.hi.saturating_sub(1), hi: arm.body.span.hi };
            self.cur_span = end;
            self.pop_frame();
            self.cur_span = end;
            self.pop_frame();
            self.collect(r, v);
            self.goto(join);
            self.cur = Some(next);
            if arm.guard.is_none() {
                covered.extend(self.taken_variants(arm, nvariants));
            }
        }
        // No arm matched: only a zeroed enum, which panics.
        self.cur = None;
        self.cur = Some(join);
        r
    }

    /// The variants an arm may see (milestone A): its patterns' variants,
    /// or, for a pattern matching any, those no earlier unguarded arm took.
    fn live_variants(&self, arm: &hir::Arm, covered: &BTreeSet<usize>, n: usize) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        for p in &arm.pats {
            match p {
                Pat::Variant(vi, _) => {
                    out.insert(*vi);
                }
                Pat::At(_, _, q) if matches!(**q, Pat::Variant(..)) => {
                    if let Pat::Variant(vi, _) = **q {
                        out.insert(vi);
                    }
                }
                _ => out.extend((0..n).filter(|v| !covered.contains(v))),
            }
        }
        out
    }

    /// The variants an unguarded arm takes whatever their values (a variant
    /// pattern whose parts all match anything), for later arms.
    fn taken_variants(&self, arm: &hir::Arm, n: usize) -> Vec<usize> {
        let mut out = Vec::new();
        for p in &arm.pats {
            match p {
                Pat::Variant(vi, ps) if ps.iter().all(Pat::irrefutable) => out.push(*vi),
                p if p.irrefutable() => out.extend(0..n),
                _ => {}
            }
        }
        out
    }

    /// What an arm with pattern `p` leaves of a matched temporary of type
    /// `t` (milestone A, plan §27.3.5): the parts no binding takes, of the
    /// variants it may be (`covered`: those earlier arms took).
    fn rest_of(&self, p: &Pat, t: &Type, covered: &BTreeSet<usize>, n: usize) -> hir::Plan {
        let d = self.prog.defs();
        if !owns(t, &d) {
            return hir::Plan::None;
        }
        let parts = |plans: Vec<(u32, hir::Plan)>| -> Vec<(u32, hir::Plan)> { plans.into_iter().filter(|(_, p)| !p.is_none()).collect() };
        match (p, t) {
            (Pat::Bind(..) | Pat::At(..), _) => hir::Plan::None,
            (Pat::Variant(vi, ps), Type::Tagged(eid)) if !crate::types::has_drop(t, &d) => {
                let fs = &self.prog.enums[*eid].variants[*vi].fields;
                let v = parts(ps.iter().zip(fs).enumerate().map(|(k, (q, ft))| (k as u32, self.rest_of(q, ft, &BTreeSet::new(), 0))).collect());
                if v.is_empty() { hir::Plan::None } else { hir::Plan::Variants(vec![(*vi as u32, v)]) }
            }
            (Pat::Struct(ps), Type::Struct(sid)) if !crate::types::has_drop(t, &d) && !self.prog.structs[*sid].union => {
                let fs: Vec<Type> = self.prog.structs[*sid].fields.iter().map(|(_, f)| f.clone()).collect();
                let v = parts(ps.iter().zip(&fs).enumerate().map(|(k, (q, ft))| (k as u32, self.rest_of(q, ft, &BTreeSet::new(), 0))).collect());
                if v.is_empty() { hir::Plan::None } else { hir::Plan::Parts(v) }
            }
            // Anything else binds nothing here: what is left is the whole
            // value, of the variants it may still be.
            (_, Type::Tagged(eid)) if n > 0 && !covered.is_empty() && !crate::types::has_drop(t, &d) => {
                let mut vs = Vec::new();
                for (vi, vd) in self.prog.enums[*eid].variants.iter().enumerate() {
                    if covered.contains(&vi) {
                        continue;
                    }
                    let ps: Vec<(u32, hir::Plan)> = vd.fields.iter().enumerate().filter(|(_, ft)| owns(ft, &d)).map(|(k, _)| (k as u32, hir::Plan::Whole)).collect();
                    if !ps.is_empty() {
                        vs.push((vi as u32, ps));
                    }
                }
                if vs.is_empty() { hir::Plan::None } else { hir::Plan::Variants(vs) }
            }
            _ => hir::Plan::Whole,
        }
    }

    /// Bind a pattern's names from the matched place `sp` (None: a
    /// temporary value). Owner values that move out are added to `moves`
    /// (they move once the guard, if any, has passed).
    fn bind(&mut self, p: &Pat, sp: &Option<Place>, s: &'a hir::Expr, moves: &mut Vec<(Place, &'a hir::Expr, LocalId)>, hold: Option<Var>, sv: Option<Var>) {
        // From a value holding views (`sv`: an `Option` or `Result` of
        // them, milestone O, or a tuple, milestone Q): a view bound from it
        // (the whole value, or a view it holds, at any depth) has its
        // loans; its other values are copies (it owns nothing).
        if let Some(sv) = sv {
            let mut ids = Vec::new();
            self.binds_at(p, &s.ty, &mut Vec::new(), &mut ids);
            for (id, projs, pt) in ids {
                // A part bound by value that owns (a view instance that owns,
                // milestone V-a): moved out of the place (a temporary's arm
                // takes it, `scrut_temp`).
                let owning = self.f.locals[id].ty == pt && self.owner_type(&pt);
                let pp = sp.clone().map(|pl| {
                    let mut pl = pl;
                    for pr in &projs {
                        pl.push(*pr);
                    }
                    pl
                });
                if owning && let Some(pl) = &pp {
                    moves.push((pl.clone(), s, id));
                }
                match self.local_var[id] {
                    // A view of a view struct bound by address (milestone
                    // V-b, VB38): a view of the matched place, holding what
                    // the matched value holds at the part.
                    Some(lv) if self.local_vs[id].is_some() && self.f.locals[id].ty != pt => {
                        let (path, exact) = proj_path(&projs);
                        let ht = self.temp();
                        self.emit(Ev::Copy { dst: ht, srcs: vec![sv] });
                        let narrow = self.narrow_of(Some(&s.ty), &path);
                        self.emit(Ev::Part { dst: ht, src: sv, path, exact, narrow });
                        let span = self.f.locals[id].span;
                        let bt = match &pp {
                            Some(pl) => {
                                let write = matches!(self.f.locals[id].ty, Type::Ptr(_, View::Mut));
                                let site = self.site(span, 2);
                                let defer = self.defer();
                                let bt = self.temp();
                                self.emit(Ev::Borrow { dst: bt, site, place: pl.clone(), write, span, reserved: false, defer, opaque: false, clamp: false });
                                bt
                            }
                            None => {
                                let shown = self.prog_show(&pt);
                                self.emit(Ev::HeldUnknown(span, shown, false));
                                ht
                            }
                        };
                        self.emit(Ev::Copy { dst: lv, srcs: vec![bt, ht] });
                        if let Some((h, pl)) = self.local_vs[id] {
                            self.emit(Ev::Copy { dst: h, srcs: vec![ht] });
                            self.emit(Ev::Copy { dst: pl, srcs: vec![bt] });
                        }
                    }
                    Some(lv) => {
                        self.emit(Ev::Copy { dst: lv, srcs: vec![sv] });
                        // The part of the matched value it is (milestone TH).
                        if !projs.is_empty() {
                            let (path, exact) = proj_path(&projs);
                            let narrow = self.narrow_of(Some(&s.ty), &path);
                            self.emit(Ev::Part { dst: lv, src: sv, path, exact, narrow });
                        }
                        // A view of a view struct bound by copy (milestone
                        // V-b, VB38): what the matched value holds there.
                        if let Some((h, pl)) = self.local_vs[id] {
                            self.emit(Ev::Copy { dst: h, srcs: vec![sv] });
                            if !projs.is_empty() {
                                let (path, exact) = proj_path(&projs);
                                let narrow = self.narrow_of(Some(&s.ty), &path);
                                self.emit(Ev::Part { dst: h, src: sv, path, exact, narrow });
                            } else {
                                self.fresh(h);
                            }
                            self.emit(Ev::Copy { dst: pl, srcs: vec![lv] });
                        }
                        if owning {
                            self.bind_local(id);
                        }
                    }
                    None => {
                        if let Some(pl) = pp
                            && !owning
                        {
                            self.read(pl, self.f.locals[id].span, true);
                        }
                        self.bind_local(id);
                    }
                }
            }
            return;
        }
        let defs = self.prog.defs();
        let mut ids = Vec::new();
        self.binds_at(p, &s.ty, &mut Vec::new(), &mut ids);
        // The copies first, then the views: `x @ Msg.Say(_, n)` through a
        // writable view copies n out before x views the whole (the review
        // of Q2, N2), as the lowered code does before x is used.
        ids.sort_by_key(|(id, _, _)| self.local_var[*id].is_some());
        // A part bound by value out of a value whose type has a `Drop`
        // (milestone A, plan §27.3.9, Rust's E0509), from a place or a
        // temporary.
        for (id, projs, pt) in &ids {
            if projs.is_empty() || self.local_var[*id].is_some() || self.f.locals[*id].ty != *pt || !owns(pt, &defs) {
                continue;
            }
            let mut t = s.ty.clone();
            for pr in projs {
                if crate::types::has_drop(&t, &defs) {
                    let n = &self.f.locals[*id].name;
                    let shown = self.prog_show(&t);
                    let whole = place_text(s, self.f, self.prog).map_or("the value matched".to_string(), |w| format!("`{w}`"));
                    self.errors.push(
                        Diag::error(self.f.locals[*id].span, format!("cannot move `{n}` out of {whole}: `{shown}` has a `Drop`, which runs on the whole `{shown}` when it is dropped"))
                            .help("match through a view (`match *(&x)`) to bind a view of it, or take it out with `take`, which leaves the empty value for the `Drop` to see"),
                    );
                    break;
                }
                t = step_ty(&t, *pr, self.prog);
            }
        }
        for (id, projs, pt) in ids {
            // The whole value (bound as a view of it when matched through a
            // view, by `x @ p`, milestone Q2: as a part below).
            if projs.is_empty() && self.f.locals[id].ty == pt {
                if let Some(pl) = sp {
                    if owns(&s.ty, &defs) {
                        moves.push((pl.clone(), s, id));
                    } else {
                        self.read(pl.clone(), s.span, true);
                    }
                }
                self.bind_local(id);
                continue;
            }
            // A part of it (a variant's value, a field, at any depth).
            let lt = self.f.locals[id].ty.clone();
            let pp = sp.clone().map(|p| {
                let mut p = p;
                for pr in &projs {
                    p.push(*pr);
                }
                p
            });
            let span = self.f.locals[id].span;
            match self.local_var[id] {
                // A view of an owner value (matched through a view).
                Some(lv) if lt != pt => {
                    // Through the match's hold, when it has one.
                    let pp = match (hold, &pp) {
                        (Some(g), Some(_)) => Some(Place::View(g, projs.clone())),
                        _ => pp,
                    };
                    let place = match pp {
                        Some(p) if pt.is_owner() => p.with(Proj::Deref),
                        Some(p) => p,
                        None => Place::Untracked,
                    };
                    let write = matches!(lt, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut));
                    let site = self.site(span, 2);
                    let defer = self.defer();
                    if let Place::Untracked = place {
                        // (Milestone LT2x, LD587's invariant, fix round 3: a
                        // view bound through raw memory, `match *p`, is
                        // untracked in an active function, never empty.)
                        if self.active {
                            let u = self.untracked(span);
                            self.emit(Ev::Copy { dst: lv, srcs: vec![u] });
                        } else {
                            self.emit(Ev::Clear(lv));
                        }
                    } else {
                        self.emit(Ev::Borrow { dst: lv, site, place, write, span, reserved: false, defer, opaque: false, clamp: false });
                    }
                }
                // A str value: static. (Milestone LT2x, fix round 3: read
                // through raw memory, untracked in an active function.)
                Some(lv) => {
                    let raw = matches!(pp, Some(Place::Untracked));
                    if let Some(p) = pp {
                        self.read(p, span, true);
                    }
                    if raw && self.active {
                        let u = self.untracked(span);
                        self.emit(Ev::Copy { dst: lv, srcs: vec![u] });
                    } else {
                        self.emit(Ev::Clear(lv));
                    }
                }
                None => {
                    if let Some(p) = pp {
                        if owns(&pt, &defs) {
                            moves.push((p, s, id));
                        } else {
                            self.read(p, span, true);
                        }
                    }
                    self.bind_local(id);
                }
            }
        }
    }

    /// The names pattern `p` (matching a value of type `t`) binds, each with
    /// the projections from the matched value to its part and that part's
    /// type, in order.
    fn binds_at(&self, p: &Pat, t: &Type, projs: &mut Vec<Proj>, out: &mut Vec<(LocalId, Vec<Proj>, Type)>) {
        match (p, t) {
            (Pat::Bind(id, _), _) => out.push((*id, projs.clone(), t.clone())),
            // `x @ q` (milestone Q2): x at this place, then q's names.
            (Pat::At(id, _, q), _) => {
                out.push((*id, projs.clone(), t.clone()));
                self.binds_at(q, t, projs, out);
            }
            (Pat::Variant(vi, ps), Type::Tagged(eid)) => {
                for (k, q) in ps.iter().enumerate() {
                    let Some(ft) = self.prog.enums[*eid].variants[*vi].fields.get(k) else { continue };
                    projs.push(Proj::Payload(*vi as u32, k as u32));
                    self.binds_at(q, ft, projs, out);
                    projs.pop();
                }
            }
            (Pat::Struct(ps), Type::Struct(sid)) => {
                for (k, q) in ps.iter().enumerate() {
                    let Some((_, ft)) = self.prog.structs[*sid].fields.get(k) else { continue };
                    projs.push(Proj::Field(k as u32));
                    self.binds_at(q, ft, projs, out);
                    projs.pop();
                }
            }
            _ => {}
        }
    }
}

/// The value holding views that `e`, an element of a tuple holding views
/// (at any depth), is part of (milestone Q): a local or a temporary (such
/// a value can be nowhere else).
fn tuple_root<'e>(e: &'e hir::Expr, d: &crate::types::Defs) -> Option<&'e hir::Expr> {
    let H::Field(b, _) = &e.kind else { return None };
    // (A closure holding views, milestone J, is one too: its captures are
    // its elements, the review's B1.)
    if !crate::types::tuple_like(&b.ty, d) && !(crate::types::is_closure(&b.ty, d) && view_like(&b.ty, d)) {
        return None;
    }
    match tuple_root(b, d) {
        Some(r) => Some(r),
        None if view_like(&b.ty, d) => Some(b),
        None => None,
    }
}

/// Is the place `e` reached through a raw pointer or raw slice (memory the
/// checker doesn't follow)?
fn through_raw_place(e: &hir::Expr) -> bool {
    match &strip(e).kind {
        H::Index(b, _) | H::Deref(b) if b.ty.is_raw() => true,
        H::Field(b, _) | H::Index(b, _) | H::Deref(b) => through_raw_place(b),
        _ => false,
    }
}

/// A place inside a rule 1 owner held by a local (milestone LT-S, rule 3,
/// rule 3c's owner-aware place walk, LD64): reached from the local `id`
/// (the expression `root`) through fields of tuple-like values and `Index`
/// and box derefs of rule 1 owners, with no view on the way; `at`, the
/// tuple-like path to the first owner (the leaf the place is inside).
struct OwnerPlace<'e> {
    id: LocalId,
    root: &'e hir::Expr,
    at: Vec<u32>,
}

/// `e` as an `OwnerPlace`, if it is a place inside a rule 1 owner a local
/// holds (an `Index` or box deref of one on its path).
fn owner_place<'e>(e: &'e hir::Expr, d: &crate::types::Defs) -> Option<OwnerPlace<'e>> {
    // (Each step, from the place to the root: a field, or "inside".)
    let mut steps: Vec<Option<u32>> = Vec::new();
    let mut x = strip(e);
    let (id, root) = loop {
        match &x.kind {
            H::Local(id) => break (*id, x),
            H::Field(b, k) if crate::types::tuple_like(&b.ty, d) && view_like(&b.ty, d) => {
                steps.push(Some(*k as u32));
                x = strip(b);
            }
            H::Index(b, _) if crate::types::lts_owner(&b.ty, d) => {
                steps.push(None);
                x = strip(b);
            }
            H::Deref(b) if matches!(b.ty, Type::Ptr(_, View::Own)) && crate::types::lts_owner(&b.ty, d) => {
                steps.push(None);
                x = strip(b);
            }
            _ => return None,
        }
    };
    steps.reverse();
    let first = steps.iter().position(|s| s.is_none())?;
    let at: Vec<u32> = steps[..first].iter().map(|s| s.unwrap()).collect();
    Some(OwnerPlace { id, root, at })
}

/// The type parameters `t` mentions outside projections (milestone V-a),
/// a trait's `Self` and own parameters as one (they share through an
/// `impl`'s header, plan §32.6).
fn type_params(prog: &Program, t: &Type, out: &mut Vec<usize>) {
    use crate::types::ParamOf;
    let d = prog.defs();
    match t {
        Type::Param(p) => {
            let key = match prog.params[*p].of {
                ParamOf::Projection(_) => return,
                ParamOf::Trait(tr) | ParamOf::TraitParam(tr) => usize::MAX - tr.0,
                _ => *p,
            };
            if !out.contains(&key) {
                out.push(key);
            }
        }
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => type_params(prog, e, out),
        Type::Fn(ps, r) => {
            ps.iter().for_each(|x| type_params(prog, x, out));
            type_params(prog, r, out);
        }
        Type::Struct(id) if d.structs[*id].tuple || d.structs[*id].generic.is_some() || d.structs[*id].closure.is_some() => d.structs[*id].fields.iter().for_each(|(_, f)| type_params(prog, f, out)),
        Type::Tagged(id) if d.enums[*id].generic.is_some() => d.enums[*id].generic.as_ref().unwrap().1.iter().for_each(|a| type_params(prog, a, out)),
        _ => {
            if let Some((_, _, args)) = crate::types::generic_parts(t, &d) {
                args.iter().for_each(|a| type_params(prog, a, out));
            }
        }
    }
}

/// The arguments whose template parameter type shares a type parameter
/// with the template result type `ret` (milestone V-a, VA5).
fn shared_args(prog: &Program, params: &[Type], ret: &Type) -> Vec<usize> {
    let mut rs = Vec::new();
    type_params(prog, ret, &mut rs);
    if rs.is_empty() {
        return Vec::new();
    }
    (0..params.len())
        .filter(|&i| {
            let mut ps = Vec::new();
            type_params(prog, &params[i], &mut ps);
            ps.iter().any(|p| rs.contains(p))
        })
        .collect()
}

/// Does the pattern test a string (milestone Q)?
fn has_str(p: &Pat) -> bool {
    match p {
        Pat::Str(_) => true,
        Pat::Variant(_, ps) | Pat::Struct(ps) | Pat::Or(ps) => ps.iter().any(has_str),
        Pat::At(_, _, q) => has_str(q),
        _ => false,
    }
}

/// A place through an R9 parameter as written (`(**x).name`, `*(*p).1`,
/// `(**x)[..]`), for R9H's text (milestone R9H, LD741).
fn r9_place_text(e: &hir::Expr, f: &Func, prog: &Program) -> Option<String> {
    let inner = |b: &hir::Expr| {
        let t = r9_place_text(b, f, prog)?;
        Some(if t.starts_with('*') { format!("({t})") } else { t })
    };
    match &e.kind {
        H::Local(id) => Some(f.locals[*id].name.clone()),
        H::Temp(x, _) | H::MoveOut(x) => r9_place_text(x, f, prog),
        H::Deref(x) => Some(format!("*{}", r9_place_text(x, f, prog)?)),
        H::Field(b, i) => {
            let name = match &b.ty {
                Type::Struct(id) if !prog.structs[*id].tuple => prog.structs[*id].fields[*i].0.clone(),
                _ => i.to_string(),
            };
            Some(format!("{}.{name}", inner(b)?))
        }
        H::Index(b, _) => Some(format!("{}[..]", inner(b)?)),
        _ => None,
    }
}

/// The source form of a place expression, for messages (`p.next`,
/// `xs[..]`), when it is made of names.
fn place_text(e: &hir::Expr, f: &Func, prog: &Program) -> Option<String> {
    match &e.kind {
        H::Local(id) => Some(f.locals[*id].name.clone()),
        H::Global(g) => Some(prog.globals[*g].name.clone()),
        // A closure's capture in its body (milestone J): its name.
        H::Field(b, i) if closure_capture(b, *i, prog).is_some() => closure_capture(b, *i, prog),
        H::Deref(x) if matches!(&x.kind, H::Field(b, i) if closure_capture(b, *i, prog).is_some()) => place_text(x, f, prog),
        H::Field(b, i) => {
            let base = match &b.kind {
                // `p.f` through a pointer or box: the `*` is implicit.
                H::Deref(p) => place_text(p, f, prog)?,
                _ => place_text(b, f, prog)?,
            };
            let name = match &b.ty {
                Type::Struct(id) => prog.structs[*id].fields[*i].0.clone(),
                _ => i.to_string(),
            };
            Some(format!("{base}.{name}"))
        }
        H::Index(b, _) => Some(format!("{}[..]", place_text(b, f, prog)?)),
        H::Deref(p) => Some(format!("*{}", place_text(p, f, prog)?)),
        _ => None,
    }
}

/// What a view closure's views point to, as source, when it holds one
/// view: the `var` it views (`v`), or through the view it copied (`*p`,
/// `xs[..]`); and that place's type.
fn closure_param_text(prog: &Program, cid: usize) -> Option<(String, Type)> {
    let d = prog.defs();
    let (c, _) = crate::types::closure_of(cid, &d)?;
    let views: Vec<(usize, &crate::types::Capture)> = c.captures.iter().enumerate().filter(|(k, _)| prog.structs[cid].fields.get(*k).is_some_and(|(_, t)| view_like(t, &d))).collect();
    let [(k, cap)] = views[..] else { return None };
    let ft = prog.structs[cid].fields[k].1.clone();
    Some(match (&cap.mode, &ft) {
        (crate::types::CaptureMode::View(_), Type::Ptr(t, _)) => (cap.name.clone(), (**t).clone()),
        (_, Type::Ptr(t, _)) => (cap.name.clone(), (**t).clone()),
        (_, t) => (format!("{}[..]", cap.name), t.elem().unwrap_or(Type::Error)),
    })
}

/// The name of capture `i` of the closure `b` is (or points to), when `b`
/// is a closure's receiver (milestone J).
fn closure_capture(b: &hir::Expr, i: usize, prog: &Program) -> Option<String> {
    let t = match &b.ty {
        Type::Ptr(t, _) => (**t).clone(),
        t => t.clone(),
    };
    let Type::Struct(id) = t else { return None };
    let (c, _) = crate::types::closure_of(id, &prog.defs())?;
    c.captures.get(i).map(|x| x.name.clone())
}

/// The value whose type has a `Drop` that moving the place `e` would take
/// a part out of (milestone A, plan §27.3.9): a field of it, through boxes
/// and fields.
fn drop_base<'e>(e: &'e hir::Expr, d: &crate::types::Defs) -> Option<&'e hir::Expr> {
    let mut x = e;
    loop {
        match &x.kind {
            H::Field(b, _) => {
                if crate::types::has_drop(&b.ty, d) {
                    return Some(b);
                }
                x = b;
            }
            // `*b` moves what the box holds: the box itself has no `Drop`,
            // but a box reached through a field of one is a part of it.
            H::Deref(b) | H::Index(b, _) => x = b,
            _ => return None,
        }
    }
}

/// Is the place an element of an array, `[dyn]` array or String (or a
/// part of one)?
fn through_index(e: &hir::Expr) -> bool {
    match &e.kind {
        H::Index(..) => true,
        H::Field(b, _) | H::Deref(b) => through_index(b),
        _ => false,
    }
}

/// The view variable a place is reached through, as source (`p` in
/// `p.next`).
fn view_root_text(e: &hir::Expr, f: &Func) -> Option<String> {
    match &e.kind {
        H::Field(b, _) => view_root_text(b, f),
        H::Index(b, _) | H::Deref(b) => match &b.kind {
            H::Local(id) if b.ty.is_view() => Some(f.locals[*id].name.clone()),
            _ if b.ty.is_view() => None,
            _ => view_root_text(b, f),
        },
        _ => None,
    }
}

// ---- moves ---------------------------------------------------------------------

/// What is (maybe) moved at a point: each moved path, with the moves that
/// moved it; and the paths moved on every way here.
#[derive(Clone, PartialEq, Eq, Default)]
struct MoveState {
    may: BTreeMap<Path, BTreeSet<u32>>,
    must: BTreeSet<Path>,
}

impl MoveState {
    fn join(&mut self, other: &MoveState) {
        for (p, ids) in &other.may {
            self.may.entry(p.clone()).or_default().extend(ids.iter().copied());
        }
        self.must.retain(|p| other.must.contains(p));
    }
}

struct Moves<'a> {
    prog: &'a Program,
    f: &'a Func,
    cfg: &'a Cfg,
    /// Each move's span and whether it was a `free`.
    info: HashMap<u32, (Span, bool)>,
}

/// How a place is used, for the check against moved paths.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    /// All of it: a read, a move, a borrow.
    Deep(&'static str),
    /// Its own bytes (`.len`, `== null`).
    Shallow,
    /// `free`: what was moved out of it doesn't matter.
    Free,
    /// An assignment: it gets a new value, but what holds it must be there.
    Write,
}

impl<'a> Moves<'a> {
    fn new(prog: &'a Program, f: &'a Func, cfg: &'a Cfg) -> Self {
        let mut info = HashMap::new();
        for b in &cfg.blocks {
            for ev in &b.evs {
                if let Ev::Move { span, free, id, .. } = ev {
                    info.insert(*id, (*span, *free));
                }
            }
        }
        Moves { prog, f, cfg, info }
    }

    fn run(&self, out: &mut Vec<Diag>) {
        let n = self.cfg.blocks.len();
        let mut states: Vec<Option<MoveState>> = vec![None; n];
        states[0] = Some(MoveState::default());
        let order = rpo(self.cfg);
        let mut work: BTreeSet<(usize, BlockId)> = [(order[0], 0)].into_iter().collect();
        while let Some((_, b)) = work.pop_first() {
            let mut st = states[b].clone().unwrap();
            for ev in &self.cfg.blocks[b].evs {
                self.step(&mut st, ev, None);
            }
            for &s in &self.cfg.blocks[b].succ {
                let changed = match &mut states[s] {
                    None => {
                        states[s] = Some(st.clone());
                        true
                    }
                    Some(old) => {
                        let before = old.clone();
                        old.join(&st);
                        *old != before
                    }
                };
                if changed {
                    work.insert((order[s], s));
                }
            }
        }
        for (b, st) in states.iter().enumerate() {
            let Some(st) = st else { continue };
            let mut st = st.clone();
            for ev in &self.cfg.blocks[b].evs {
                self.step(&mut st, ev, Some(out));
            }
        }
    }

    /// Apply one event; with `out`, report its uses of moved paths.
    fn step(&self, st: &mut MoveState, ev: &Ev, mut out: Option<&mut Vec<Diag>>) {
        let check = |p: &Place, u: Use, span: Span, defer: Option<Span>, out: &mut Option<&mut Vec<Diag>>| {
            if let (Place::Path(path), Some(out)) = (p, out.as_deref_mut())
                && matches!(path.root, Root::Local(_))
            {
                self.check_use(st, path, u, span, defer, out);
            }
        };
        match ev {
            Ev::Move { place, span, free, id, defer } => {
                check(place, if *free { Use::Free } else { Use::Deep("moved") }, *span, *defer, &mut out);
                if let Place::Path(p) = place
                    && matches!(p.root, Root::Local(_))
                {
                    st.may.insert(p.clone(), [*id].into_iter().collect());
                    st.must.insert(p.clone());
                }
            }
            Ev::Init(Place::Path(p)) => {
                st.may.retain(|q, _| !p.prefix_of(q));
                st.must.retain(|q| !p.prefix_of(q));
            }
            Ev::Read { place, span, deep, defer } => check(place, if *deep { Use::Deep("used") } else { Use::Shallow }, *span, *defer, &mut out),
            // An automatic drop (milestone A) uses nothing: a moved path
            // is just not dropped.
            Ev::Write { what: WriteKind::Drop(_), .. } => {}
            Ev::Write { place, span, what, defer } => {
                let u = if matches!(what, WriteKind::Assign | WriteKind::Rebind | WriteKind::GuardEnd | WriteKind::Remake) { Use::Write } else { Use::Deep("changed") };
                check(place, u, *span, *defer, &mut out)
            }
            Ev::Borrow { place, span, defer, .. } => check(place, Use::Deep("borrowed"), *span, *defer, &mut out),
            _ => {}
        }
    }

    /// Report a use of `p` if it touches a moved path.
    fn check_use(&self, st: &MoveState, p: &Path, u: Use, span: Span, defer: Option<Span>, out: &mut Vec<Diag>) {
        let hit = st.may.iter().find(|(q, _)| match u {
            Use::Deep(_) => q.prefix_of(p) || p.prefix_of(q),
            Use::Shallow | Use::Free => q.prefix_of(p),
            Use::Write => q.prefix_of(p) && q.proj.len() < p.proj.len(),
        });
        let Some((q, ids)) = hit else { return };
        let must = st.must.contains(q);
        let freed = ids.iter().all(|id| self.info.get(id).is_some_and(|(_, f)| *f));
        let gone = if freed { "freed" } else { "moved" };
        let pn = self.path_text(p);
        let qn = self.path_text(q);
        let verb = match u {
            Use::Deep(v) => v,
            Use::Shallow => "used",
            Use::Free => "freed",
            Use::Write => "assigned to",
        };
        // A deferred statement's use, after a move: point at the move.
        if let Some(dspan) = defer
            && !ids.iter().any(|id| self.info.get(id).is_some_and(|(m, _)| m.lo >= dspan.lo && m.hi <= dspan.hi))
        {
            for id in ids {
                let Some(&(mspan, f)) = self.info.get(id) else { continue };
                let what = if f { "free" } else { "move" };
                out.push(
                    Diag::error(mspan, format!("cannot {what} `{qn}` here: a deferred statement uses it when the block ends"))
                        .note(Some(dspan), "the deferred statement")
                        .note(None, format!("remove the `defer` and give `{qn}` back where it should be, or move its value out with `take(&{qn})`, which leaves the empty value (null, `[]`) for the deferred statement")),
                );
            }
            return;
        }
        let msg = match (u, freed && must, q == p) {
            (Use::Free, true, true) => format!("`{pn}` is freed twice"),
            _ if q == p && must => format!("`{pn}` is {verb} here after it was {gone}"),
            _ if q == p => format!("`{pn}` is {verb} here, but it may have been {gone}"),
            _ if q.prefix_of(p) && must => format!("`{pn}` is {verb} here, but `{qn}` was {gone}"),
            _ if q.prefix_of(p) => format!("`{pn}` is {verb} here, but `{qn}` may have been {gone}"),
            _ if must => format!("`{pn}` is {verb} here, but `{qn}` was moved out of it"),
            _ => format!("`{pn}` is {verb} here, but `{qn}` may have been moved out of it"),
        };
        let mut d = Diag::error(span, msg);
        let mut sites: Vec<(Span, bool)> = ids.iter().filter_map(|id| self.info.get(id).copied()).collect();
        sites.sort_by_key(|(s, _)| s.lo);
        sites.dedup();
        for (s, f) in sites.iter().take(3) {
            let how = if *f { "freed" } else { "moved" };
            // A move after the use in the source comes first in a loop, or
            // in the order of evaluation (`a == id(a)`: the right side
            // runs before the left one is read; the review's n6).
            let when = match s.lo >= span.lo {
                true if in_one_loop(&self.f.body, *s, span) => ", on an earlier pass through the loop",
                true => ", before this use is evaluated",
                false => "",
            };
            d = d.note(Some(*s), format!("`{qn}` is {how} here{when}"));
        }
        let ty = self.path_ty(q);
        let t = crate::types::TypeDisplay { ty: &ty, defs: self.prog.defs() }.to_string();
        // A type parameter without `Copy` (milestone U): it may own memory.
        if !freed
            && let Err(crate::check::ops::Why::Bound(p, b)) = crate::check::ops::copies(&ty, &self.prog.defs())
        {
            let pd = &self.prog.params[p];
            let n = &pd.name;
            let edit = if pd.written.is_empty() { format!(": {}", b.name()) } else { format!(" + {}", b.name()) };
            let at = Span { lo: pd.decl.hi, hi: pd.decl.hi };
            let mut d = d.note(Some(pd.span), format!("`{n}` isn't `Copy`, so {} may own memory (a String, a `[dyn]` array), and using it moves it", crate::names::a_code(n)));
            // (Another method's own `where` on it: milestone I-b, the
            // verification's MAJOR 1.)
            if let Some(note) = crate::types::own_where_note(&Type::Param(p), &self.prog.defs(), &self.prog.own_wheres) {
                d = d.note(None, note);
            }
            let d = d.help(if pd.bounds.has(crate::types::Bound::Clone) {
                format!("require `{n}: Copy`, or copy it with `clone({qn})`")
            } else {
                format!("require `{n}: Copy`, or copy it with `clone({qn})` (with `{n}: Clone`)")
            });
            // (A projection's bound goes in a `where`, not at its owner.)
            out.push(if pd.proj.is_some() { d } else { d.fix(format!("add the bound `{n}: Copy`"), vec![(at, edit)]) });
            return;
        }
        let help = if freed {
            format!("after `free`, `{qn}` has no value: give it a new one (`{qn} = ...`) before using it again")
        } else if self.prog.os && t == "os.File" {
            // Milestone S: no `clone` for a File (see check.rs).
            format!(
                "`{qn}` is an os.File, which owns an open file: `let`, assignment, passing it by value and returning it move it, and `close` takes it. To use it without moving it, lend it (a function whose parameter is a `*os.File` borrows it), or give it a new value before using it again"
            )
        } else if let Some(why) = crate::types::moves_for_drop(&ty, &self.prog.defs()).filter(|_| crate::types::drop_part(&ty, &self.prog.defs()).is_none()) {
            // Milestone I-b (ID38): a type that moves for being an
            // `Iterator`; a `for` over it moves it too.
            if crate::types::is_iterator(&ty, &self.prog.defs()) {
                format!(
                    "`{qn}` is {}, which {why}: `let`, assignment, `for`, passing it by value and returning it move it. To go on using it, loop over a view of it (`for x in &{qn}`, which advances it in place) or call `next`; `clone({qn})` copies it",
                    crate::names::a_type(&t)
                )
            } else {
                format!(
                    "`{qn}` is {}, which {why}: `let`, assignment, passing it by value and returning it move it. To use it without moving it, lend it (a function whose parameter is a view, `*T` or `[]T`, borrows it), copy it with `clone({qn})`, or give it a new value before using it again",
                    crate::names::a_type(&t)
                )
            }
        } else if crate::types::drop_part(&ty, &self.prog.defs()).is_some() || crate::check::ops::drop_uncloned(&ty, &self.prog.defs()).is_some() {
            // Milestone W: a type that moves for a `Drop` (the review's
            // NIT 5), and is `Clone` only by its own `impl` (M-1).
            let d = self.prog.defs();
            let why = crate::types::moves_for_drop(&ty, &d).unwrap_or_else(|| "owns memory".into());
            let copy = if crate::check::ops::drop_uncloned(&ty, &d).is_none() && !holds_box_dyn(&ty, &d) { format!(", copy it with `clone({qn})`") } else { String::new() };
            format!(
                "`{qn}` is {}, which {why}: `let`, assignment, passing it by value and returning it move it. To use it without moving it, lend it (a function whose parameter is a view, `*T` or `[]T`, borrows it){copy}, or give it a new value before using it again",
                crate::names::a_type(&t)
            )
        } else {
            // A `box dyn` (or a value holding one) has no `clone` (the built
            // review's core NIT 2).
            let copy = if !holds_box_dyn(&ty, &self.prog.defs()) { format!(", copy it with `clone({qn})`") } else { String::new() };
            format!(
                "`{qn}` is {}, which owns memory: `let`, assignment, passing it by value and returning it move it. To use it without moving it, lend it (a function whose parameter is a view, `*T` or `[]T`, borrows it){copy}, or give it a new value before using it again",
                crate::names::a_type(&t)
            )
        };
        out.push(d.note(None, help));
    }

    fn path_text(&self, p: &Path) -> String {
        path_text(self.prog, self.f, p)
    }

    fn path_ty(&self, p: &Path) -> Type {
        path_ty(self.prog, self.f, p)
    }
}

/// Each block's place in a reverse postorder of the graph (unreachable
/// blocks after the rest), so a dataflow that takes blocks in this order
/// settles each loop before going on past it.
pub fn rpo(cfg: &Cfg) -> Vec<usize> {
    let n = cfg.blocks.len();
    let mut post = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    let mut stack: Vec<(BlockId, usize)> = vec![(0, 0)];
    seen[0] = true;
    while let Some((b, i)) = stack.pop() {
        if let Some(&s) = cfg.blocks[b].succ.get(i) {
            stack.push((b, i + 1));
            if !seen[s] {
                seen[s] = true;
                stack.push((s, 0));
            }
        } else {
            post.push(b);
        }
    }
    let mut order = vec![usize::MAX; n];
    for (k, &b) in post.iter().rev().enumerate() {
        order[b] = k;
    }
    for (next, o) in (post.len()..).zip(order.iter_mut().filter(|o| **o == usize::MAX)) {
        *o = next;
    }
    order
}

/// Is there a loop in `b` holding both spans?
fn in_one_loop(b: &hir::Block, x: Span, y: Span) -> bool {
    let mut found = false;
    crate::own::walk_block(b, &mut |e| {
        if matches!(e.kind, H::While(..) | H::Loop(_) | H::ForRange(..) | H::ForEach(..) | H::ForEachRef(..)) && e.span.lo <= x.lo.min(y.lo) && e.span.hi >= x.hi.max(y.hi) {
            found = true;
        }
    }, &mut |_| {});
    found
}

/// The type of a part of a value of type `t`.
pub fn step_ty(t: &Type, p: Proj, prog: &Program) -> Type {
    match (t, p) {
        (Type::Struct(id), Proj::Field(k)) => prog.structs[*id].fields.get(k as usize).map_or(Type::Error, |f| f.1.clone()),
        (Type::Ptr(e, _), Proj::Deref) => (**e).clone(),
        (t, Proj::Deref | Proj::Index) => t.elem().unwrap_or(Type::Error),
        (Type::Tagged(id), Proj::Payload(vi, k)) => prog.enums[*id].variants.get(vi as usize).and_then(|v| v.fields.get(k as usize)).cloned().unwrap_or(Type::Error),
        (t, Proj::Union) => t.clone(),
        _ => Type::Error,
    }
}

/// A path as source (`p.next`, `*p`, `xs`).
pub fn path_text(prog: &Program, f: &Func, p: &Path) -> String {
    let (mut s, mut ty) = match p.root {
        Root::Local(id) => (f.locals[id].name.clone(), f.locals[id].ty.clone()),
        Root::Global(g) => (prog.globals[g].name.clone(), prog.globals[g].ty.clone()),
        Root::Param(id) => match &f.locals[id].ty {
            Type::Ptr(t, _) if p.proj.is_empty() => (format!("*{}", f.locals[id].name), (**t).clone()),
            Type::Ptr(t, _) => (f.locals[id].name.clone(), (**t).clone()),
            // An `Option` or `Result` of views (milestone O): what its view
            // points to.
            t @ Type::Tagged(_) => (format!("*{}", f.locals[id].name), param_target(prog, t)),
            // A view closure, the receiver of its own body (milestone J,
            // the review's N1): what its one view views, by its name.
            t @ Type::Struct(cid) if crate::types::closure_of(*cid, &prog.defs()).is_some() => closure_param_text(prog, *cid).unwrap_or_else(|| (format!("what {}'s views point to", crate::types::closure_of(*cid, &prog.defs()).map_or_else(|| "the closure".to_string(), |(c, _)| c.shown.clone())), t.elem().unwrap_or(Type::Error))),
            t => (format!("{}[..]", f.locals[id].name), t.elem().unwrap_or(Type::Error)),
        },
        Root::Temp(_) => ("a temporary".to_string(), Type::Error),
        // (One level, milestone V-b: what it holds at any depth.)
        Root::Held(id, k) => return held_text(prog, f, id, k, &p.proj),
    };
    let mut i = 0;
    // A closure's capture, in its body (milestone J, the review's N1):
    // the variable's name, as the source writes it.
    if let Root::Local(id) | Root::Param(id) = p.root {
        let d = prog.defs();
        let cl = match &f.locals[id].ty {
            Type::Ptr(t, _) => (**t).clone(),
            t => t.clone(),
        };
        if let Type::Struct(cid) = cl
            && let Some((c, _)) = crate::types::closure_of(cid, &d)
        {
            let j = usize::from(p.proj.first() == Some(&Proj::Deref));
            if let Some(Proj::Field(k)) = p.proj.get(j)
                && let Some(cap) = c.captures.get(*k as usize)
            {
                let ft = prog.structs[cid].fields.get(*k as usize).map_or(Type::Error, |x| x.1.clone());
                s = cap.name.clone();
                i = j + 1;
                ty = ft;
                if matches!(cap.mode, crate::types::CaptureMode::View(_)) {
                    ty = step_ty(&ty, Proj::Deref, prog);
                    if p.proj.get(i) == Some(&Proj::Deref) {
                        i += 1;
                    }
                }
            }
        }
    }
    while i < p.proj.len() {
        match p.proj[i] {
            Proj::Field(k) => {
                if let Type::Struct(id) = ty
                    && let Some(fd) = prog.structs[id].fields.get(k as usize)
                {
                    s = format!("{s}.{}", fd.0);
                }
            }
            Proj::Deref => {
                if !matches!(ty, Type::Ptr(..) | Type::DynPtr(..)) {
                    s = format!("{s}[..]");
                } else if !matches!(p.proj.get(i + 1), Some(Proj::Field(_))) {
                    s = format!("*{s}");
                }
            }
            Proj::Index => s = format!("{s}[..]"),
            Proj::Union => {}
            Proj::Payload(vi, k) => {
                if let Type::Tagged(eid) = ty
                    && let Some(v) = prog.enums[eid].variants.get(vi as usize)
                {
                    s = format!("{s}.{}.{k}", v.name);
                }
            }
        }
        ty = step_ty(&ty, p.proj[i], prog);
        i += 1;
    }
    s
}

/// The top-level parts of a split declaration `ty` holding its leaves of
/// lifetime `k` (milestone LT1b-2, for messages): fields by name, a
/// variant's values `A.0`.
fn lt_part_names(prog: &Program, ty: &Type, leaves: &[(Vec<u32>, u8)], k: u8) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for (p, _) in leaves.iter().filter(|x| x.1 == k) {
        let n = match (ty, p.first()) {
            (Type::Struct(sid), Some(x)) => prog.structs[*sid].fields.get(*x as usize).map(|f| f.0.clone()),
            (Type::Tagged(eid), Some(x)) if x & VARIANT != 0 => prog.enums[*eid].variants.get((x & !VARIANT) as usize).map(|var| format!("{}.{}", var.name, p.get(1).copied().unwrap_or(0))),
            _ => None,
        };
        if let Some(n) = n
            && !v.contains(&n)
        {
            v.push(n);
        }
    }
    v
}

/// Parts of `name` as a message shows them: `t.x`, `t.{x, z}`, `*t`.
fn parts_text(name: &str, parts: &[String]) -> String {
    match parts {
        [one] => format!("{name}.{one}"),
        [] => format!("*{name}"),
        many => format!("{name}.{{{}}}", many.join(", ")),
    }
}

/// The text of `Root::Held(id)` (milestone V-b): the view fields of the
/// view struct the view parameter (or a closure's capture, at `proj`'s
/// field) points to, as source writes them: `self.src`, `p.{a, b}`.
fn held_text(prog: &Program, f: &Func, id: LocalId, k: u8, proj: &[Proj]) -> String {
    let d = prog.defs();
    // (Milestone LT1b-2: a split parameter's lifetime `k`, by its leaves'
    // fields: `t.x`, `self.{lx, toks}`.)
    if proj.is_empty()
        && let Some((_, st, leaves)) = prog.split_ty(&f.locals[id].ty)
    {
        let name = &f.locals[id].name;
        return parts_text(name, &lt_part_names(prog, &st, leaves, k));
    }
    let (name, t) = match (proj.first(), &f.locals[id].ty) {
        (Some(Proj::Field(k)), Type::Struct(cid)) => match crate::types::closure_of(*cid, &d) {
            Some((c, _)) => (c.captures.get(*k as usize).map_or(f.locals[id].name.clone(), |x| x.name.clone()), prog.structs[*cid].fields.get(*k as usize).map(|x| x.1.clone())),
            None => (f.locals[id].name.clone(), None),
        },
        (_, t) => (f.locals[id].name.clone(), Some(t.clone())),
    };
    let Some(st) = t.and_then(|t| crate::types::viewed_struct(&t, &d)) else { return name };
    let fields: Vec<String> = match &st {
        Type::Struct(sid) => prog.structs[*sid].fields.iter().filter(|(_, ft)| view_like(ft, &d)).map(|(n, _)| n.clone()).collect(),
        _ => Vec::new(),
    };
    match &fields[..] {
        [one] => format!("{name}.{one}"),
        [] => format!("*{name}"),
        many => format!("{name}.{{{}}}", many.join(", ")),
    }
}

/// The type of the place a path names.
pub fn path_ty(prog: &Program, f: &Func, p: &Path) -> Type {
    let mut ty = match p.root {
        Root::Local(id) => f.locals[id].ty.clone(),
        Root::Global(g) => prog.globals[g].ty.clone(),
        Root::Param(id) => match &f.locals[id].ty {
            Type::Ptr(t, _) => (**t).clone(),
            t @ Type::Tagged(_) => param_target(prog, t),
            t => t.elem().unwrap_or(Type::Error),
        },
        Root::Temp(_) | Root::Held(..) => Type::Error,
    };
    for &pr in &p.proj {
        ty = step_ty(&ty, pr, prog);
    }
    ty
}

/// What a view parameter of type `t`, an `Option` or `Result` of views,
/// points to (milestone O): its view's target, when it holds one kind.
fn param_target(prog: &Program, t: &Type) -> Type {
    match crate::types::view_targets(t, &prog.defs())[..] {
        [ref one] => one.clone(),
        _ => Type::Error,
    }
}

// ---- values a generic body drops (milestone U) ---------------------------

/// The overwrite warnings (`Ev::Overwrite`), but at a place `take` has
/// emptied on every path to it, with no write or call since (a dataflow of
/// "must be empty"; the review's m1: `let old = take(&p.a); p.a = v;` is
/// the idiom chapter 6 recommends, and drops nothing).
fn overwrites(cfg: &Cfg, order: &[usize], out: &mut Vec<Diag>) {
    if !cfg.blocks.iter().any(|b| b.evs.iter().any(|e| matches!(e, Ev::Overwrite { .. }))) {
        return;
    }
    let step = |st: &mut BTreeSet<String>, ev: &Ev, out: &mut Option<&mut Vec<Diag>>| match ev {
        Ev::Emptied(k) => {
            st.insert(k.clone());
        }
        // A local written (a `let`, an assignment) changes only the places
        // reached from it; any other write, or a call, may fill any.
        // An automatic drop (milestone A) fills nothing.
        Ev::Write { what: WriteKind::Drop(_), .. } => {}
        Ev::Write { place: Place::Path(Path { root: Root::Local(id), .. }), .. } => {
            let root = format!("l{id}");
            // (Also a key indexed by that local.)
            st.retain(|k| !k.split(|c: char| !c.is_ascii_alphanumeric()).any(|t| t == root));
        }
        Ev::Write { .. } | Ev::Call(..) => st.clear(),
        // A box's value moved out (`let v = *b;`): nothing left to drop.
        Ev::Move { place: Place::Path(Path { root: Root::Local(id), proj }), .. } if proj[..] == [Proj::Deref] => {
            st.insert(format!("*l{id}"));
        }
        Ev::Overwrite { key, warn } => {
            if let Some(o) = out.as_deref_mut()
                && !key.as_ref().is_some_and(|k| st.contains(k))
            {
                o.push(warn.clone());
            }
        }
        _ => {}
    };
    let n = cfg.blocks.len();
    let mut states: Vec<Option<BTreeSet<String>>> = vec![None; n];
    states[0] = Some(BTreeSet::new());
    let mut work: BTreeSet<(usize, BlockId)> = [(order[0], 0)].into_iter().collect();
    while let Some((_, b)) = work.pop_first() {
        let mut st = states[b].clone().unwrap();
        for ev in &cfg.blocks[b].evs {
            step(&mut st, ev, &mut None);
        }
        for &s in &cfg.blocks[b].succ {
            let changed = match &mut states[s] {
                None => {
                    states[s] = Some(st.clone());
                    true
                }
                Some(old) => {
                    let before = old.len();
                    old.retain(|k| st.contains(k));
                    old.len() != before
                }
            };
            if changed {
                work.insert((order[s], s));
            }
        }
    }
    for (b, st) in states.iter().enumerate() {
        let Some(st) = st else { continue };
        let mut st = st.clone();
        for ev in &cfg.blocks[b].evs {
            step(&mut st, ev, &mut Some(&mut *out));
        }
    }
}

/// The type parameter without `Copy` through which a value of type `t`
/// owns memory, when it owns memory only through such parameters (a `T`,
/// a `Pair<T, i64>`, an `Option<T>`): dropping one unmoved leaks for an
/// owner instance, and a generic body can't free it (plan §23.4, D23).
fn dropped_param(t: &Type, prog: &Program) -> Option<usize> {
    match crate::check::ops::copies(t, &prog.defs()) {
        Err(crate::check::ops::Why::Bound(p, _)) => Some(p),
        _ => None,
    }
}

/// A name for the place expression `e` (a local, its fields, what
/// views point to, and elements at a constant or a local index), to tell that an
/// assignment writes the place a `take` emptied.
fn place_key(e: &hir::Expr) -> Option<String> {
    match &e.kind {
        H::Local(id) => Some(format!("l{id}")),
        H::Field(b, k) => place_key(b).map(|s| format!("{s}.{k}")),
        H::Deref(b) => place_key(b).map(|s| format!("*{s}")),
        // An element at a constant or a local index (the review's V1): the
        // same place until the local, or the array, is written.
        H::Index(b, i) => match &i.kind {
            H::Int(n) => place_key(b).map(|s| format!("{s}[c{n}]")),
            H::Local(id) => place_key(b).map(|s| format!("{s}[l{id}]")),
            _ => None,
        },
        _ => None,
    }
}

/// The place `take(p)` empties: `&place`'s, or what the view `p` points to.
fn taken_key(p: &hir::Expr) -> Option<String> {
    match &p.kind {
        H::AddrOf(x) => place_key(x),
        _ => place_key(p).map(|s| format!("*{s}")),
    }
}

/// The escape warning (milestone A, plan §27.6, AD10): an automatic drop
/// of a local a raw pointer was made from, with the fixes `forget(x);`
/// and `drop(x);` before the drop where they compile as written: the
/// local surely holds its value there, its name is the local's (no other
/// local of the function has it, nor is named `drop` or `forget`), no
/// `defer` reads it; at a block's end the block gives no value; at a
/// `return`, `break` or `continue`, it is a statement of its own and its
/// value reads neither the local nor a view (the review's MINOR 1).
fn escape_warnings(prog: &Program, f: &Func, fd: &crate::drops::FnDrops, out: &mut Vec<Diag>) {
    let mut done: Vec<(usize, u32)> = Vec::new();
    let mut deferred: BTreeSet<LocalId> = BTreeSet::new();
    // The blocks by their closing brace, and the exits' values by where
    // they start.
    let mut blocks: HashMap<u32, &hir::Block> = HashMap::new();
    let mut exits: HashMap<u32, Option<&hir::Expr>> = HashMap::new();
    blocks.insert(f.body.end.lo, &f.body);
    crate::own::walk_block(&f.body, &mut |e| {
        for k in crate::own::children(e) {
            if let crate::own::Child::B(b) = k {
                blocks.insert(b.end.lo, b);
            }
        }
        match &e.kind {
            H::Return(v, _) | H::Break(_, v, _) => {
                exits.insert(e.span.lo, v.as_deref());
            }
            H::Continue(..) => {
                exits.insert(e.span.lo, None);
            }
            _ => {}
        }
    }, &mut |s| {
        if let Stmt::Defer(inner) = s {
            crate::own::walk_stmt(inner, &mut |e| {
                if let H::Local(id) = e.kind {
                    deferred.insert(id);
                }
            }, &mut |_| {});
        }
    });
    let d = prog.defs();
    // Does `e` read local `l`, or any view (which may be of `l`)?
    let reads = |e: &hir::Expr, l: LocalId| {
        let mut found = false;
        crate::own::walk_expr(e, &mut |x| {
            if let H::Local(id) = x.kind
                && (id == l || view_like(&f.locals[id].ty, &d))
            {
                found = true;
            }
        }, &mut |_| {});
        found
    };
    for &(l, at, made, sure, after) in &fd.escapes {
        if done.contains(&(l, at.lo)) {
            continue;
        }
        done.push((l, at.lo));
        let name = &f.locals[l].name;
        // A value that owns no memory, only a `Drop` (the review's NIT in
        // MINOR 2): nothing is freed, its `Drop` runs.
        let mut d = if crate::types::owns_heap(&f.locals[l].ty, &d) {
            Diag::warning(at, format!("`{name}` is dropped here, freeing the memory a raw pointer was made from"))
                .note(Some(made), "the raw pointer is made here")
                .help(format!("if anything still uses that pointer after this (C code, a structure of raw pointers), keep the memory alive with `forget({name})`; if nothing does, say so with `drop({name})` before this point"))
        } else {
            Diag::warning(at, format!("`{name}` is dropped here, running its `Drop`, and a raw pointer was made from it"))
                .note(Some(made), "the raw pointer is made here")
                .help(format!("if anything still uses that pointer after this and needs `{name}` not dropped, keep its `Drop` from running with `forget({name})`; if nothing does, say so with `drop({name})` before this point"))
        };
        if let Some(a) = after {
            d = d.note(Some(a), "after this deferred statement, which runs first");
        }
        let unique = f.locals.iter().filter(|x| x.name == *name).count() == 1 && !f.locals.iter().any(|x| x.name == "drop" || x.name == "forget");
        if sure && unique && !deferred.contains(&l) && !name.contains('$') {
            let (before, after) = prog.text_around(at.lo);
            let prev = before.trim_end();
            let fixes: Vec<DropFix> = if after.starts_with('}') {
                // A block's end: only where the block gives no value (its
                // tail, if any, is of type `()` and ends with a brace: an
                // `if` or a `match` that is a statement).
                let no_value = blocks.get(&at.lo).is_some_and(|b| b.tail.as_ref().is_none_or(|t| t.ty == Type::Unit && prev.ends_with('}')));
                if no_value && (prev.ends_with(';') || prev.ends_with('{') || prev.ends_with('}')) { ["forget", "drop"].iter().map(|v| call_at_end(prog, v, name, at.lo)).collect() } else { Vec::new() }
            } else if (after.starts_with("return") || after.starts_with("break") || after.starts_with("continue"))
                && (prev.ends_with(';') || prev.ends_with('{') || prev.ends_with('}'))
                && exits.get(&at.lo).is_some_and(|v| v.is_none_or(|v| !reads(v, l)))
            {
                ["forget", "drop"].iter().map(|v| call_before(prog, v, name, at.lo)).collect()
            } else {
                Vec::new()
            };
            for (title, edits) in fixes.into_iter().flatten() {
                d = d.fix(title, edits);
            }
        }
        out.push(d);
    }
}

/// The drop warning's `drop(x);` fix (milestone X; the help says it):
/// its title and edits, where `drop` is the prelude's.
type DropFix = Option<(String, Vec<(Span, String)>)>;

/// `drop(name);` inserted before the statement starting at `at` (on a
/// line of its own when the statement starts its line).
fn call_before(prog: &Program, verb: &str, name: &str, at: u32) -> DropFix {
    let (before, _) = prog.text_around(at);
    let prefix = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
    let text = if prefix.trim().is_empty() { format!("{verb}({name});\n{prefix}") } else { format!("{verb}({name}); ") };
    Some((format!("insert `{verb}({name});`"), vec![(Span { lo: at, hi: at }, text)]))
}

/// `drop(name);` inserted as the last statement of a block whose closing
/// brace is at `close`.
fn call_at_end(prog: &Program, verb: &str, name: &str, close: u32) -> DropFix {
    let (before, _) = prog.text_around(close);
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    let prefix = &before[start..];
    let indent: String = prefix.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let (span, text) = if prefix.trim().is_empty() {
        // The brace on a line of its own.
        let lo = close - prefix.len() as u32;
        (Span { lo, hi: lo }, format!("{indent}    {verb}({name});\n"))
    } else if prefix.trim_end().ends_with('{') {
        // An empty body, `{}`: the statement on a line between the braces.
        let lo = close - (prefix.len() - prefix.trim_end().len()) as u32;
        (Span { lo, hi: close }, format!("\n{indent}    {verb}({name});\n{indent}"))
    } else {
        let sp = if prefix.ends_with(char::is_whitespace) { "" } else { " " };
        (Span { lo: close, hi: close }, format!("{sp}{verb}({name}); "))
    };
    Some((format!("insert `{verb}({name});`"), vec![(span, text)]))
}


/// The drop warning's notes, for parameter `p`, and its `drop` fix.
fn drop_warning(prog: &Program, d: Diag, p: usize, fix: DropFix) -> Diag {
    let pd = &prog.params[p];
    let n = &pd.name;
    // (The quick fix the use-after-move error has, the review's N1.)
    let edit = if pd.written.is_empty() { ": Copy".to_string() } else { " + Copy".to_string() };
    let d = d.fix(format!("add the bound `{n}: Copy`"), vec![(Span { lo: pd.decl.hi, hi: pd.decl.hi }, edit)]);
    let at = d.span.lo;
    let d = d
        .note(Some(prog.params[p].span), format!("`{n}` isn't `Copy`, so for {} that owns memory (a String, a `[dyn]` array) this leaks", crate::names::a_code(n)))
        .help(format!("return or store it, give it back to the caller, or require `{n}: Copy`"));
    // Milestone W (plan §25.6): the deep drop, where `drop` is the
    // prelude's (its review, tools R3).
    if !prog.drop_is_prelude(at) {
        return d;
    }
    let d = d.help("`drop(x)` frees a value and everything it owns");
    match fix {
        Some((title, edits)) => d.fix(title, edits),
        None => d,
    }
}

/// Does a value of type `t` own a `box dyn` (milestone Y), which `clone`
/// refuses (plan §36.7.3; the built review's core NIT 2)?
fn holds_box_dyn(t: &Type, d: &crate::types::Defs) -> bool {
    fn go(t: &Type, d: &crate::types::Defs, seen: &mut Vec<Type>) -> bool {
        if seen.contains(t) {
            return false;
        }
        seen.push(t.clone());
        match t {
            Type::DynPtr(_, View::Own) => true,
            Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen)),
            Type::Tagged(id) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen))),
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Own) | Type::Ptr(e, View::Own) => go(e, d, seen),
            _ => false,
        }
    }
    go(t, d, &mut Vec::new())
}
