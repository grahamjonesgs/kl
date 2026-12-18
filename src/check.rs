//! Type checking of function bodies, with local name resolution: the
//! syntax tree (ast.rs) to the typed tree (hir.rs).
//!
//! Types flow both ways in a simple form ("bidirectional" checking):
//! `expr(e, expected)` gets an optional expected type, which integer
//! literals take on (otherwise they are i64). There is no other inference;
//! `let x = e` takes the type of `e`.
//!
//! After an error the offending expression gets `Type::Error`, which is
//! compatible with everything, so checking continues without cascades.

use std::collections::HashMap;

use crate::ast::{self, BinOp, ExprKind as A, ForIter, UnOp};
use crate::device::RegId;
use crate::diag::{Diag, Diags, Span};
use crate::hir::{self, ExprKind as H, LocalId};
use crate::names::{Globals, Owner};
use crate::types::{IntTy, Type, View, I64};

mod assert;
mod callonly;
mod closures;
#[cfg(test)]
mod closures_tests;
pub(crate) mod combinators;
mod sorts;
mod dyn_methods;
mod f8walk;
mod collect;
mod convert;
mod coverage;
mod float;
mod generic;
mod iter_for;
pub(crate) mod plainargs;
pub use float::{F64_CONSTS, F64_INT_CONSTS};
pub(crate) use callonly::{Obligation, Verdicts};
pub(crate) use viewparams::{mixed_in, rule_instance_why, rule_use, ViewObligation, ViewVerdicts};

/// Work V-a's verdicts out for every program checked while `on` (klc doc's
/// "View parameters", milestone V-a).
pub fn force_view_verdicts(on: bool) {
    viewparams::FORCE.with(|f| f.set(on));
}

/// Does the program (not the library) write a closure or an `Fn` bound
/// (JD53's gate for the tools' V-a lines)?
pub fn closures_written(g: &Globals) -> bool {
    viewparams::closures_written(g)
}
pub mod ops;
mod option;
mod range_values;
mod ranges;
mod c_globals;
mod cdata;
mod dyn_;
mod tuples;
mod traits;
mod user_ops;
mod varargs;
mod viewparams;
#[cfg(test)]
mod viewparams_tests;

/// What the checker needs to know about the target.
#[derive(Clone, Copy, Default)]
pub struct CheckOptions {
    /// Register accesses go through /dev/klausscpu-mmio (klausscpu-linux),
    /// so only the registers marked `linux` may be used.
    pub linux_mmio: bool,
    /// Bare metal (klausscpu-none): `interrupt` handlers are allowed.
    pub baremetal: bool,
    /// The board's Linux (klausscpu-linux): the program runs in user mode,
    /// so the intrinsics that need supervisor mode are refused (milestone
    /// H, lib/cpu.kl).
    pub user_mode: bool,
    /// The language server checks a file without `fn main` as a module:
    /// no `main` is needed, and nothing is lowered.
    pub library: bool,
    /// `klc test` (milestone P): the program is built to run its `test fn`s,
    /// so it needs no `main`.
    pub test: bool,
    /// `klc build --lib` (milestone Q2): a library a C program links, with
    /// no `main` (an error if it has one), no handlers, its `export fn`s
    /// its entry points.
    pub c_library: bool,
}

/// The longest `every` period, in milliseconds: TIMER_PERIOD is a 32-bit
/// count of 100 MHz cycles. The same limit applies on every target, so a
/// program means the same everywhere.
pub const EVERY_MAX_MS: u128 = u32::MAX as u128 / 100_000;

impl<'a> FnChecker<'a> {
    fn new(g: &'a Globals, diags: &'a mut Diags, ret: Type, opts: CheckOptions) -> Self {
        FnChecker {
            g,
            diags,
            locals: Vec::new(),
            local_info: Vec::new(),
            scopes: Vec::new(),
            ret,
            loops: Vec::new(),
            in_defer: false,
            opts,
            warned_at: Vec::new(),
            handler: None,
            critical: 0,
            in_global: false,
            unsafe_depth: 0,
            no_raw_view_warning: false,
            raw_cast_operand: false,
            unsafe_used: 0,
            in_extern: false,
            bind_view: None,
            guard_floor: None,
            poisoned: false,
            defer_labels: Vec::new(),
            fn_name: None,
            recv: None,
            in_params: false,
            func_id: None,
            block_spans: Vec::new(),
            pending_stmts: Vec::new(),
            range_adapters: (Vec::new(), Vec::new()),
            cov_steps: std::cell::Cell::new(0),
            union_store: false,
            tparams: Vec::new(),
            trait_hint: None,
            method_own: None,
            trait_fn_as_value: false,
            fn_value_targs: false,
            fn_value_of: None,
            implicit_note: None,
            implicit_targs: None,
            lost_at: None,
            refused_ctx: 0,
            take_arg: false,
            vs_self: None,
            ro_pat: false,
            lazy_hint: None,
            self_ty: None,
            closures: Vec::new(),
            closure_count: 0,
            closure_base: String::new(),
            closure_hint: None,
            j_temp: false,
            let_untyped: None,
            rule_template: false,
            slice_str: None,
            stmt_los: Vec::new(),
            tail_los: Vec::new(),
            body_first: None,
            own_where: None,
            fixed_params: Vec::new(),
            closure_param: false,
            stmt_errs: 0,
            admit_next: None,
            let_static: false,
            dyn_cast: false,
            outer_pos: false,
            admit_live: None,
            form_live: None,
            last_call: hir::CallId::NONE,
        }
    }
}

pub fn check(module: &ast::Module, mut g: Globals, opts: CheckOptions, diags: &mut Diags) -> Option<hir::Program> {
    // (Hidden, self-hosting SH2: `klc dump-hir`'s count after names.)
    crate::dump_hir::names_done(diags.list.len());
    // Top-level variables first: their types (written, or their initial
    // value's) are needed by the functions.
    // A `let` is evaluated by `const_global` (perhaps already, for an
    // array length), a `var` here.
    let mut globals: Vec<Option<hir::Global>> = (0..g.globals.len()).map(|_| None).collect();
    for item in &module.items {
        let ast::Item::Global(v) = item else { continue };
        let Some(&id) = g.global_ids.get(&v.name.name) else { continue };
        if g.globals[id].span != v.name.span {
            continue;
        }
        if g.globals[id].extern_ {
            crate::dump_hir::enter(|| format!("extern {}", v.name.name), diags.list.len());
            globals[id] = Some(c_globals::declaration(&g, id, &mut *diags, opts));
            crate::dump_hir::exit(diags.list.len());
            continue;
        }
        if !g.globals[id].mutable {
            crate::dump_hir::enter(|| format!("let {}", v.name.name), diags.list.len());
            if g.early_consts.borrow().contains(&id)
                && let Some(gl) = g.const_global(id, diags)
            {
                let mut c = FnChecker::new(&g, &mut *diags, Type::Unit, opts);
                c.check_size(&gl.ty, gl_span(&g, id));
            }
            globals[id] = Some(g.const_global(id, diags).unwrap_or_else(|| {
                let sig = &g.globals[id];
                hir::Global { name: sig.name.clone(), ty: Type::Error, mutable: false, shared: false, init: err_expr(sig.span), span: sig.span, section: None, align: None, extern_: false }
            }));
            crate::dump_hir::exit(diags.list.len());
            continue;
        }
        let written = g.globals[id].ty.clone();
        crate::dump_hir::enter(|| format!("global {}", v.name.name), diags.list.len());
        let mut c = FnChecker::new(&g, &mut *diags, Type::Unit, opts);
        c.in_global = true;
        globals[id] = Some(c.global(v, id, written));
        crate::dump_hir::exit(diags.list.len());
    }
    for (k, gl) in globals.iter().enumerate() {
        if g.globals[k].ty.is_none() {
            g.globals[k].ty = Some(gl.as_ref().map_or(Type::Error, |x| x.ty.clone()));
        }
    }
    crate::ide::top_level(&g);
    // (The item-level passes' diagnostics, each its own item in
    // `klc dump-hir`'s list.)
    crate::dump_hir::enter(|| "pass private_in_public".to_string(), diags.list.len());
    private_in_public(&g, diags);
    crate::dump_hir::exit(diags.list.len());
    crate::dump_hir::enter(|| "pass missing_methods".to_string(), diags.list.len());
    crate::names::missing_methods(&g, diags);
    crate::dump_hir::exit(diags.list.len());
    g.own_list = g.own_wheres();
    crate::dump_hir::enter(|| "pass into_fixes".to_string(), diags.list.len());
    crate::names::into_fixes(&g, module, diags);
    crate::dump_hir::exit(diags.list.len());
    crate::dump_hir::enter(|| "pass impl_method_wheres".to_string(), diags.list.len());
    crate::names::impl_method_wheres(&mut g, diags);
    crate::dump_hir::exit(diags.list.len());
    crate::dump_hir::enter(|| "pass impl_rules".to_string(), diags.list.len());
    crate::names::impl_rules(&g, diags);
    crate::dump_hir::exit(diags.list.len());
    let mut funcs = Vec::new();
    let mut lost_at: Vec<(Span, Span)> = Vec::new();
    for item in &module.items {
        if let ast::Item::Fn(f) = item {
            // Skip duplicates and built-in names that `names` rejected.
            let Some(&id) = g.func_ids.get(&f.name.name) else { continue };
            if g.funcs[id].span != f.name.span {
                continue;
            }
            // A trait's required method (milestone W) has no body: it stands
            // for the implementations, which calls reach through it.
            if matches!(f.method.as_ref().and_then(|m| m.trait_.as_ref()), Some(ast::TraitPart::Decl { provided: false })) {
                funcs.push((id, stub(&g, f, id)));
                continue;
            }
            // (Its `where` on its trait's `Self.Item`: in force here only,
            // milestone I-b; `x.into()`'s index first, as declared, KF14.)
            g.index_bound_args();
            let saved = g.push_local_bounds(id);
            crate::dump_hir::enter(|| format!("fn {}", f.name.name), diags.list.len());
            let mut c = FnChecker::new(&g, &mut *diags, g.funcs[id].ret.clone(), opts);
            // (Milestone E's rules' functions: their view instance's
            // obligation is recorded where a rule is used, ED25.)
            c.rule_template = [g.traits.lang.collect_option, g.traits.lang.collect_result].contains(&Some(id));
            // (Milestone J's library regions: what they make is theirs,
            // `Enums::j_ctx`.)
            let j = g.in_j_region(f.name.span);
            g.enums.j_ctx.set(j);
            let mut hf = c.func(f, id);
            hf.regions = g.funcs[id].regions.clone();
            g.enums.j_ctx.set(false);
            if let Some(at) = c.lost_at {
                lost_at.push((hf.span, at));
            }
            drop(c);
            g.pop_local_bounds(saved);
            // (And for every later pass: the body's own copies of those
            // parameters, the core review's MAJOR 1.)
            if !g.funcs[id].local_bounds.is_empty() {
                let before = hir::error_types(&hf);
                let map = g.local_param_copies(id);
                hir::retype(&mut hf, &map, &g.defs());
                // (A type the copies can't give is klc's error, reported
                // rather than left for lowering: the verification's MAJOR
                // 2.)
                if hir::error_types(&hf) > before {
                    diags.push(Diag::error(f.name.span, format!("klc bug: a type in `{}` can't be worked out with its own `where`", crate::names::shown_msg(&g.funcs[id].key))));
                }
            }
            crate::dump_hir::exit(diags.list.len());
            hf.tparams = g.funcs[id].generics.clone();
            hf.impl_tparams = g.funcs[id].impl_generics;
            // A trait `impl`'s method: the trait's, for its view sources.
            if let Some(crate::names::TraitFn::Impl(i, mi)) = g.funcs[id].trait_fn
                && let Some(t) = g.traits.impls.get(i).map(|im| im.trait_).filter(|t| t.0 != usize::MAX)
                && let Some(m) = g.traits.defs[t.0].methods.get(mi)
            {
                hf.trait_decl = Some(m.func);
            }
            funcs.push((id, hf));
        }
    }
    // A library for C (milestone Q2) has no handlers: Kl's `main` starts
    // them, and the C program owns the process's timer, signals and
    // interrupts.
    if opts.c_library {
        crate::dump_hir::enter(|| "pass c_library handlers".to_string(), diags.list.len());
        for item in &module.items {
            let (span, what) = match item {
                ast::Item::Every(e) => (e.span, "an `every` handler"),
                ast::Item::Interrupt(d) => (d.span, "an interrupt handler"),
                _ => continue,
            };
            diags.push(
                Diag::error(span, format!("a library for C (`klc build --lib`) can't have {what}"))
                    .note(None, "handlers are started by a Kl program's `main`; in a library the C program owns the process's timer, signals and interrupts")
                    .help("build it as a program (with `fn main`), or have the C program call an `export fn` when it is time"),
            );
        }
        crate::dump_hir::exit(diags.list.len());
    }
    // Handlers: each body becomes a function after the named ones.
    let mut handlers: Vec<(hir::Handler, Span, String)> = Vec::new();
    for item in &module.items {
        let (body, span, what, kind, source, ack) = match item {
            ast::Item::Interrupt(d) => {
                crate::dump_hir::enter(|| format!("handler interrupt {}.{}", d.device.name, d.source.name), diags.list.len());
                let Some((irq, name)) = interrupt_source(&g, d, opts, diags) else {
                    // Still check the body for its own errors.
                    let mut c = FnChecker::new(&g, &mut *diags, Type::Unit, opts);
                    c.handler = Some(format!("the interrupt handler `{}.{}`", d.device.name, d.source.name));
                    c.handler_body(&d.body, "irq", d.span);
                    drop(c);
                    crate::dump_hir::exit(diags.list.len());
                    continue;
                };
                let what = format!("the interrupt handler `{name}`");
                (&d.body, d.span, what, hir::HandlerKind::Interrupt(name), irq.source, irq.ack)
            }
            ast::Item::Every(e) => {
                crate::dump_hir::enter(|| format!("handler every {} {}", e.period.0, e.unit.name), diags.list.len());
                let ms = every_period(e, diags);
                // With several (milestone Q), each is named by its period.
                let several = module.items.iter().filter(|i| matches!(i, ast::Item::Every(_))).count() > 1;
                let what = if several { format!("the `every {} {}` handler", e.period.0, e.unit.name) } else { "the `every` handler".to_string() };
                (&e.body, e.span, what, hir::HandlerKind::Every(ms), 0, None)
            }
            _ => continue,
        };
        // Several `every` handlers share the timer (milestone Q).
        if let Some((prev, at, _)) = handlers.iter().find(|(h, _, _)| h.source == source && !(matches!(h.kind, hir::HandlerKind::Every(_)) && matches!(kind, hir::HandlerKind::Every(_)))) {
            let d = match (&prev.kind, &kind) {
                (hir::HandlerKind::Every(_), _) | (_, hir::HandlerKind::Every(_)) => {
                    Diag::error(span, "`every` and an interrupt handler for source 0 can't both be used: `every` runs from the timer interrupt (source 0)")
                        .note(Some(*at), "the other one is here")
                }
                _ => Diag::error(span, format!("interrupt source {source} already has a handler")).note(Some(*at), "the first handler is here"),
            };
            diags.push(d);
        }
        let mut c = FnChecker::new(&g, &mut *diags, Type::Unit, opts);
        c.handler = Some(what.clone());
        let everies = module.items.iter().filter(|i| matches!(i, ast::Item::Every(_))).count();
        let name = match &kind {
            hir::HandlerKind::Interrupt(n) => format!("irq.{n}"),
            hir::HandlerKind::Every(_) if everies == 1 => "every".to_string(),
            // Several (milestone Q): `every.1`, `every.2`, ... in order.
            hir::HandlerKind::Every(_) => format!("every.{}", handlers.iter().filter(|(h, _, _)| matches!(h.kind, hir::HandlerKind::Every(_))).count() + 1),
        };
        let f = c.handler_body(body, &name, span);
        drop(c);
        crate::dump_hir::exit(diags.list.len());
        let id = g.funcs.len() + handlers.len();
        funcs.push((id, f));
        handlers.push((hir::Handler { kind, source, ack, func: id }, span, what));
    }
    // The associated constants' values (milestone I, plan §28.2): each
    // checked once, in its trait or `impl`, a constant expression.
    let mut assoc_values: Vec<Option<hir::Expr>> = Vec::new();
    for k in 0..g.traits.values.len() {
        let cv = g.traits.values[k].clone();
        let e = &g.const_exprs[k];
        let before = diags.list.iter().filter(|x| !x.warning).count();
        crate::dump_hir::enter(|| format!("assoc {}", cv.name), diags.list.len());
        let mut c = FnChecker::new(&g, &mut *diags, Type::Unit, opts);
        c.tparams = cv.params.clone();
        c.self_ty = cv.self_ty.clone();
        c.in_global = true;
        c.scopes.push(HashMap::new());
        let x = c.expr_into(e, &cv.ty, &Dest::Var(cv.name.clone(), VarAt::Global));
        let mut ok = c.const_value_ok(&x, &cv.name);
        // Worked out now where it can be: one that would panic is refused,
        // as a top-level `let`'s is (the core review's MINOR 4); one that
        // depends on the instance, when the instance is made (mono.rs).
        if ok && let Some((span, why, _)) = const_panic(&x, &g) {
            diags.push(Diag::error(span, format!("`{}` must be a constant{why}", cv.name)).note(None, "an associated constant's value is worked out when the program is compiled, as a top-level `let`'s is"));
            ok = false;
        }
        if crate::types::owns(&cv.ty, &g.defs()) && !cv.ty.contains_error() {
            diags.push(Diag::error(cv.span, format!("the constant `{}` would own memory: {}", cv.name, crate::names::a_type(&g.show(&cv.ty).to_string()))).note(None, "a constant is copied wherever it is used, so it holds plain data"));
        }
        crate::dump_hir::exit(diags.list.len());
        let after = diags.list.iter().filter(|x| !x.warning).count();
        assoc_values.push((ok && after == before).then_some(x));
    }
    // The closures' bodies (milestone J): after the handlers.
    let closure_base = g.funcs.len() + handlers.len();
    closures::renumber(&mut g, &mut funcs, &mut globals, &mut assoc_values, closure_base);
    // Call-only and result-only parameters (milestone J, plan §30.5.5,
    // §30.5.9), and the calls that needed them.
    // (Hidden, self-hosting SH2: `klc dump-hir`'s hook A.)
    crate::dump_hir::hook_a(&g, &funcs, &globals, &handlers, &assoc_values, diags.list.len());
    // (Hidden, self-hosting SH5a0: `--sh5`'s pass ranges, `n0`.)
    let n0 = diags.list.len();
    let verdicts = callonly::analyse(&g, &funcs);
    crate::dump_hir::sh5::pass("callonly", n0, diags.list.len());
    let n0 = diags.list.len();
    callonly::impls_keep(&g, &verdicts, diags);
    crate::dump_hir::sh5::pass("impls_keep", n0, diags.list.len());
    // Type parameters that admit views (milestone V-a, plan §32.4), and
    // the closure-held views given for them.
    let n0 = diags.list.len();
    let (rescued, j_why, view_verdicts) = viewparams::check(&g, &verdicts, &funcs, diags);
    crate::dump_hir::sh5::pass("viewparams", n0, diags.list.len());
    let n0 = diags.list.len();
    callonly::check_obligations(&g, &verdicts, &funcs, &rescued, &j_why, diags);
    crate::dump_hir::sh5::pass("obligations", n0, diags.list.len());
    // The language server's hover (milestone V-a, plan §32.12, VA25): in a
    // program with a closure or an `Fn` bound, as JD53's lines.
    if crate::ide::recording() && viewparams::closures_written(&g) {
        let vv = view_verdicts.clone().unwrap_or_else(|| viewparams::verdicts(&g, &funcs, &verdicts));
        crate::ide::view_verdicts(&vv, &|sp| Some(g.text_before(sp.lo).matches('\n').count() as u32 + 1));
    }
    // The mixed rule on the concrete code's types (milestone V-a, VA29),
    // in every program (the built tools review's MAJOR 1).
    let n0 = diags.list.len();
    if !diags.has_errors() {
        let d = g.defs();
        let call_only = |q: crate::types::ParamId| matches!(g.params[q].of, crate::types::ParamOf::Func(ff) if verdicts.is_call_only(ff, q));
        let mut told = Vec::new();
        for (_, f) in &funcs {
            if f.tparams.is_empty() {
                viewparams::mixed_in(&d, f, &call_only, None, &mut told, diags);
            }
        }
    }
    crate::dump_hir::sh5::pass("mixed", n0, diags.list.len());
    crate::ide::verdicts(&verdicts);
    // The instantiations the bodies made, for the language server.
    crate::ide::enums(&g);
    let n0 = diags.list.len();
    linux_library_uses(&g, diags);
    crate::dump_hir::sh5::pass("linux", n0, diags.list.len());
    // Polymorphic recursion and expanding types (milestone U, D11), also
    // through the operations that run the program's `impl`s (milestone W,
    // the review's m-5).
    let n0 = diags.list.len();
    traits::operation_edges(&g, &funcs);
    let may_grow = generic::expansion(&g, diags);
    crate::dump_hir::sh5::pass("expansion", n0, diags.list.len());
    let static_edges = g.expansion_edges.borrow().clone();
    // (Hidden, self-hosting SH3c-fix: the raw dumps carry these edges.)
    crate::dump_hir::static_edges(&static_edges);
    // A recursive generic type holding views (MAJOR 2 of LT2u's fix round
    // 1 check): refused, fail closed. (Mono looks again at the instances
    // only its bodies make.)
    let type_spans = (g.struct_spans.clone(), g.enum_spans.clone());
    let n0 = diags.list.len();
    crate::lt2u::recursive_views(&g.defs(), &type_spans, diags);
    crate::dump_hir::sh5::pass("recursive_views", n0, diags.list.len());
    if diags.has_errors() {
        return None;
    }
    // Order the functions by id so `Call(id)` indexes `funcs`.
    funcs.sort_by_key(|(id, _)| *id);
    let funcs: Vec<hir::Func> = funcs.into_iter().map(|(_, f)| f).collect();
    let globals: Vec<hir::Global> = globals.into_iter().map(Option::unwrap).collect();
    // The main program: `main` and the tests (milestone P), which run as
    // `main` does. A module checked on its own (the language server) may
    // have neither.
    let test_ids: Vec<usize> = (0..g.funcs.len()).filter(|&f| g.funcs[f].test).collect();
    let mut roots: Vec<usize> = g.main.into_iter().chain(test_ids.iter().copied()).collect();
    // A library for C (milestone Q2): C calls its `export fn`s.
    if opts.c_library {
        roots.extend((0..g.funcs.len()).filter(|&f| matches!(g.funcs[f].abi, ast::FnAbi::Export(_))));
    }
    let n0 = diags.list.len();
    if !roots.is_empty() {
        contexts(&funcs, &globals, &g, &roots, &handlers, diags);
    }
    crate::dump_hir::sh5::pass("contexts", n0, diags.list.len());
    if diags.has_errors() {
        return None;
    }
    let handler_info: Vec<(usize, Span, String)> = handlers.iter().map(|(h, sp, w)| (h.func, *sp, w.clone())).collect();
    let handlers = handlers.into_iter().map(|(h, _, _)| h).collect();
    let os = g.os_module().is_some();
    let process = !g.family_modules().is_empty();
    // `fn main() -> Result<(), E>` (milestone S): the C entry runs a wrapper
    // that prints an `Err` and gives the exit status.
    let mut funcs = funcs;
    let main = match (g.main, g.main_err) {
        (Some(m), Some(how)) => {
            funcs.push(main_wrapper(&g, &funcs[m], m, how));
            funcs.len() - 1
        }
        (m, _) => m.unwrap_or(0),
    };
    // The tests (milestone P); one returning a `Result` runs through a
    // wrapper that panics on an `Err`.
    let mut tests = Vec::new();
    for &t in &test_ids {
        let run = if funcs[t].ret == Type::Unit {
            t
        } else {
            funcs.push(test_wrapper(&g, &funcs[t], t));
            funcs.len() - 1
        };
        let library = g.mods.list[g.mods.at(g.funcs[t].span.lo)].builtin;
        tests.push(hir::Test { func: t, run, name: crate::names::shown_msg(&g.funcs[t].key), span: g.funcs[t].span, library });
    }
    let lazy = (0..funcs.len())
        .map(|id| {
            id < g.funcs.len() && g.mods.list[g.mods.at(g.funcs[id].span.lo)].builtin && {
                let f = &funcs[id];
                let d = g.defs();
                f.params.iter().any(|&l| crate::types::has_f64(&f.locals[l].ty, &d)) || crate::types::has_f64(&f.ret, &d)
            }
        })
        .collect();
    let drop_hidden: Vec<(u32, bool)> = (0..g.mods.list.len()).map(|m| (g.mods.list[m].base, g.mods.hides_prelude(m, "drop"))).collect();
    let own_wheres = std::mem::take(&mut g.own_list);
    let proj_stops = g.proj_stop_texts();
    let index_calls = g.index_calls.take().into_iter().collect();
    let admitted = g.admitted.take();
    // (Milestone LT2u, LD604: each function's `T: 'a`, by parameter.)
    let t_outlives: std::collections::HashMap<usize, Vec<(crate::types::ParamId, String)>> = g.funcs.iter().enumerate().filter(|(_, f)| !f.t_outlives.is_empty()).map(|(i, f)| (i, f.t_outlives.clone())).collect();
    let lt_leaves = std::mem::take(&mut g.lt_leaves);
    let last_call_id = g.call_ids.get();
    let mut prog = hir::Program { structs: g.structs, enums: g.enums, funcs, regs: g.regs, main, globals, handlers, os, process, tests, lazy, c_library: opts.c_library, params: g.params, reached: Vec::new(), traits: g.traits, impl_fns: Default::default(), drop_hidden, texts_lib: g.texts.iter().map(|(b, _)| g.mods.list.get(g.mods.at(*b as u32)).is_some_and(|m| m.builtin || m.own_library)).collect(), texts: g.texts, assoc_values, may_grow, own_wheres, proj_stops, lost_at, index_calls, admitted, verdicts, view_verdicts, vtables: Vec::new(), lt_leaves, f8: g.f8.get(), f8_forms: g.f8_forms.take(), f8_written: g.f8_written.take(), f8_locals: Default::default(), f8_fns: Default::default(), f8_on: Default::default(), t_outlives, inst_regions: Default::default(), own_instances: Default::default(), last_call_id, type_spans };
    name_dyn_enums(&mut prog);
    // Debug builds (milestone LT2, plan §38.29.14 NIT 2): every call of the
    // audited set given a plain view for a parameter it admits was
    // admitted (recorded) or taken by one of U's exemptions.
    let n0 = diags.list.len();
    if cfg!(debug_assertions) {
        plainargs::assert_recorded(&prog, diags);
        crate::lt2u::assert_own_recorded(&prog, diags);
    }
    crate::dump_hir::sh5::pass("debug", n0, diags.list.len());
    // R9's closures (milestone LT2, LD232): by their bodies, now numbered;
    // each one's parameters read in place only.
    for (sid, idx) in std::mem::take(&mut prog.admitted.closure_structs) {
        let Some(c) = prog.structs.get(sid).and_then(|s| s.closure.as_deref()) else { continue };
        let f = &prog.funcs[c.body];
        let Some(off) = f.params.len().checked_sub(c.params.len()) else { continue };
        let ls: Vec<usize> = idx.iter().filter_map(|j| f.params.get(off + j).copied()).collect();
        // Its hover line (milestone LT3b, H6, LD456).
        if crate::ide::recording() {
            for &l in &ls {
                if let Some(x) = f.locals.get(l) {
                    crate::ide::note(x.span, format!("`{}` is a view of an item that is itself a view (plan §38.29, R9): read it in place here (`*{}`, a field, an element); it can't be passed on, kept or borrowed from", x.name, x.name));
                }
            }
        }
        prog.admitted.closures.insert(c.body, ls);
    }
    let n0 = diags.list.len();
    if !prog.admitted.closures.is_empty() {
        plainargs::r9_walk(&prog, diags);
    }
    crate::dump_hir::sh5::pass("r9_walk", n0, diags.list.len());
    // Milestone LT1+ (plan §38.35 F8, LD532, LD542, LD544): F8 views stay
    // on the direct-call path; each function's F8 locals for own.rs.
    let n0 = diags.list.len();
    if prog.f8 {
        f8walk::walk(&mut prog, diags);
        // T2: the hover's line on an F8 view (a local or a parameter).
        if crate::ide::recording() {
            // (A sorted list, not a set: the build's instruction count, the
            // full checks' compile time.)
            // (A read-only view: no store through it, LT1p-c8, NIT 9.)
            let mut at: Vec<(u32, u32, bool)> = Vec::new();
            let ro = |l: &hir::Local| matches!(l.ty, Type::Ptr(_, View::Const));
            for (f, ls) in &prog.f8_locals {
                at.extend(ls.iter().map(|&l| &prog.funcs[*f].locals[l]).map(|l| (l.span.lo, l.span.hi, ro(l))));
            }
            for (g, fd) in prog.funcs.iter().enumerate() {
                for (k, &l) in fd.params.iter().enumerate() {
                    if f8_param(&prog, g, k) {
                        at.push((fd.locals[l].span.lo, fd.locals[l].span.hi, ro(&fd.locals[l])));
                    }
                }
            }
            at.sort_unstable();
            at.dedup();
            for (lo, hi, ro) in at {
                crate::ide::note(Span { lo, hi }, if ro { F8_HOVER_RO } else { F8_HOVER }.to_string());
            }
        }
    }
    crate::dump_hir::sh5::pass("f8walk", n0, diags.list.len());
    // (Hidden, self-hosting SH2: `klc dump-hir`'s hook B.)
    crate::dump_hir::hook_b(&prog, diags.list.len());
    // Each exit numbered (milestone A), for the drops' plans.
    crate::hoist::hoist_lends(&mut prog);
    crate::drops::number_exits(&mut prog);
    // (Milestone LT2u, G3: the regions of each call with an `Own` admission.)
    crate::lt2u::fill_call_regions(&mut prog);
    let n0 = diags.list.len();
    crate::own::check(&prog, diags);
    crate::dump_hir::sh5::pass("own", n0, diags.list.len());
    let drop_plans = if diags.has_errors() {
        Vec::new()
    } else {
        let plans = crate::borrow::check(&prog, diags);
        // (The editor: what a view struct's methods return, milestone V-b.)
        crate::ide::held_results(&prog);
        plans
    };
    let n0 = diags.list.len();
    hidden_names(diags);
    crate::dump_hir::sh5::pass("hidden_names", n0, diags.list.len());
    if diags.has_errors() {
        return None;
    }
    // The drops (milestone A), written into the tree before the instances
    // copy it.
    let mut prog = prog;
    crate::drops::apply(&mut prog, drop_plans);
    // (Hidden, self-hosting SH3a0: `klc dump-hir --raw`'s hook C.)
    crate::dump_hir::hook_c(&prog, diags.list.len());
    // The automatic drops' edges, from what each body drops (milestone I,
    // the fourth and fifth verifications): only for the budget.
    let auto = traits::auto_drop_edges(&prog);
    if !auto.is_empty() {
        prog.may_grow = generic::expansion_auto(&prog, &static_edges, &auto);
    }
    // The instances of generic code (milestone U, mono.rs).
    let n0 = diags.list.len();
    crate::mono::instantiate(&mut prog, diags);
    crate::dump_hir::sh5::pass("mono", n0, diags.list.len());
    // (SH3's and SH4b's passes, to hook D: to the list's end, `-`.)
    crate::dump_hir::sh5::pass("late", diags.list.len(), usize::MAX);
    name_dyn_enums(&mut prog);
    if !diags.has_errors() {
        parts_too_large(&prog, diags);
    }
    if diags.has_errors() {
        return None;
    }
    // `drop` in a handler's instances (milestone W, plan §25.11): heap use
    // only where the instance's type owns memory.
    handler_drops(&prog, &handler_info, diags);
    // Automatic drops there (milestone A, plan §27.3.7).
    handler_auto_drops(&prog, &handler_info, diags);
    // Calls of I's traits there, per instance (milestone I, plan §28.9).
    if !diags.has_errors() {
        handler_lang_calls(&prog, &handler_info, diags);
    }
    if diags.has_errors() {
        return None;
    }
    // What the build reaches, which lower.rs lowers (milestone U).
    prog.reached = crate::mono::reached(&prog, opts.test);
    // A type klc couldn't work out (an associated type nested deeper than
    // klc follows them), in a function the build reaches: an error here,
    // never a panic in lowering; one never instantiated is dropped as I-a
    // dropped it (the second and third verifications' MAJOR 3).
    for (i, f) in prog.funcs.iter().enumerate() {
        if !prog.reached.get(i).copied().unwrap_or(false) || !f.tparams.is_empty() {
            continue;
        }
        let Some(at) = hir::first_error_type(f) else { continue };
        let at = prog.lost_at.iter().find(|(fs, _)| *fs == f.span).map_or(at, |(_, l)| *l);
        let name = f.sym.as_ref().map_or_else(|| crate::names::shown_msg(&f.name), |s| s.1.clone());
        let mut d = Diag::error(at, format!("klc can't work out a type here, in `{name}`: an associated type nested deeper than klc follows them"));
        // (The template's parameters: where their projections stopped.)
        let tmpl = f.inst.as_ref().map_or(i, |(t, _)| *t);
        let roots: Vec<crate::types::ParamId> = prog.funcs[tmpl].tparams.clone();
        let stop = prog.proj_stops.iter().find(|(r, _, _)| roots.contains(r)).or(prog.proj_stops.first());
        d = match stop {
            Some((_, note, help)) => d.note(None, note.clone()).help(help.clone()),
            None => d.note(None, format!("klc follows a type parameter's associated types {} levels deep (4 where more than one leads further)", crate::names::MAX_PROJ_DEPTH + 1)),
        };
        diags.push(d);
        return None;
    }
    // Its symbols unique (milestone I-b's tools review, MAJOR 1).
    crate::mono::unique_symbols(&mut prog);
    // Literals that can make a live all-zero value of a type with a
    // `Drop` (milestone A, AD30), per instance.
    crate::drops::all_zero_warnings(&prog, diags);
    // (Hidden, self-hosting SH3a0: `klc dump-hir --raw`'s hook D, what
    // lowering is given.)
    crate::dump_hir::hook_d(&prog, diags.list.len());
    Some(prog)
}

/// A type over the size limit (types::MAX_SIZE, 1 TiB) wherever klc
/// lays one out, not only as a value (KF1, the built review's MINOR 2):
/// behind a pointer, a slice, a `[dyn]`, a function type or a `[0]`
/// array, in a field, a global, a local, a signature or an expression, of
/// the program's own types and of every instance (not in what is never
/// lowered: an associated type's value nothing uses, a closure a generic
/// instance never calls; the fix check's NIT A). No value
/// of such a type can exist, but klc lays out every type it names: a
/// tagged enum's payload size and debug info's sizes in bits went into the
/// IR past LLVM's range (`*Option<H>`; with `-g`, any pointee of 2^61
/// bytes or more), so clang refused the IR. One rule, here after the
/// instances, covers every path that prints a size. Each such type is
/// reported once, where it is first met: the declarations, then the
/// globals, then the functions.
fn parts_too_large(prog: &hir::Program, diags: &mut Diags) {
    // (Each struct's layout once, KF9.)
    crate::types::layout_scope(|| parts_too_large_in(prog, diags))
}

fn parts_too_large_in(prog: &hir::Program, diags: &mut Diags) {
    let d = prog.defs();
    let mut seen: std::collections::HashSet<Type> = std::collections::HashSet::new();
    // The first part of `t` (itself, or a type it holds or points at) over
    // the limit, with its size; each type is looked at once.
    fn part(t: &Type, d: &crate::types::Defs, seen: &mut std::collections::HashSet<Type>) -> Option<(Type, u128)> {
        if seen.contains(t) || crate::types::has_param(t, d) {
            return None;
        }
        seen.insert(t.clone());
        let (size, _) = crate::types::size_align(t, d);
        if size > crate::types::MAX_SIZE {
            return Some((t.clone(), size));
        }
        match t {
            Type::Ptr(e, _) | Type::Slice(e, _) | Type::Dyn(e) | Type::Array(e, _) => part(e, d, seen),
            Type::Fn(ps, r) => ps.iter().chain(std::iter::once(&**r)).find_map(|x| part(x, d, seen)),
            Type::Struct(id) => d.structs[*id].fields.iter().find_map(|(_, f)| part(f, d, seen)),
            Type::Tagged(id) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter()).find_map(|f| part(f, d, seen)),
            _ => None,
        }
    }
    let report = |t: &Type, span: Span, seen: &mut std::collections::HashSet<Type>, diags: &mut Diags| {
        if let Some((big, size)) = part(t, &d, seen) {
            let shown = crate::types::type_name(&big, d, crate::types::Form::Shown);
            diags.push(
                Diag::error(span, format!("type {shown} is too large ({size} bytes; the limit is 1 TiB)"))
                    .note(None, "a type is limited to 1 TiB wherever it is named: behind a pointer, a slice or a `[dyn]` too"),
            );
        }
    };
    let (sspans, espans) = &prog.type_spans;
    for (id, span) in sspans.iter().enumerate() {
        report(&Type::Struct(id), *span, &mut seen, diags);
    }
    for (id, span) in espans.iter().enumerate() {
        if prog.enums[id].tagged {
            report(&Type::Tagged(id), *span, &mut seen, diags);
        }
    }
    for g in &prog.globals {
        report(&g.ty, g.span, &mut seen, diags);
        crate::own::walk_expr(&g.init, &mut |e| report(&e.ty, e.span, &mut seen, diags), &mut |_| {});
    }
    for f in prog.funcs.iter().filter(|f| f.tparams.is_empty()) {
        for l in &f.locals {
            report(&l.ty, l.span, &mut seen, diags);
        }
        report(&f.ret, f.span, &mut seen, diags);
        crate::own::walk_block(&f.body, &mut |e| report(&e.ty, e.span, &mut seen, diags), &mut |_| {});
    }
}

/// `drop` of a type that owns memory, reached from a handler through
/// instances of generic code (milestone W, plan §25.11, the review's m10):
/// the check of `contexts` decided per instance, after monomorphization.
/// (A type that only has a `Drop` frees nothing: the review's
/// m-4, as `contexts` decides.)
/// The names of the `Option`s, `Result`s and tuples of trait objects
/// (milestone Y), made where the traits' table wasn't at hand: named again
/// with it (their IR and debug names; tuples: the built review's core
/// MINOR 1).
fn name_dyn_enums(prog: &mut hir::Program) {
    let fixed: Vec<(usize, String)> = (0..prog.enums.len())
        .filter(|&id| prog.enums[id].generic.is_some() && prog.enums[id].name.contains("dyn ?"))
        .map(|id| (id, crate::types::type_name(&Type::Tagged(id), prog.defs(), crate::types::Form::Shown)))
        .collect();
    for (id, n) in fixed {
        prog.enums[id].name = n;
    }
    let tuples: Vec<(usize, String)> = (0..prog.structs.len())
        .filter(|&id| prog.structs[id].tuple && prog.structs[id].name.contains("dyn ?"))
        .map(|id| (id, crate::types::type_name(&Type::Struct(id), prog.defs(), crate::types::Form::Shown)))
        .collect();
    for (id, n) in tuples {
        prog.structs[id].name = n;
    }
}

fn handler_drops(prog: &hir::Program, handlers: &[(usize, Span, String)], diags: &mut Diags) {
    let d = prog.defs();
    for (root, hspan, what) in handlers {
        let mut seen = vec![false; prog.funcs.len()];
        let mut todo = vec![*root];
        let mut reported = false;
        while let Some(f) = todo.pop() {
            if f >= seen.len() || std::mem::replace(&mut seen[f], true) {
                continue;
            }
            let generic = prog.funcs[f].inst.is_some();
            crate::own::walk_block(&prog.funcs[f].body, &mut |e| {
                match &e.kind {
                    H::Call(g, ..) | H::FuncRef(g, _) => todo.push(*g),
                    H::DynCall(_, slot, args, _) => todo.extend(dyn_targets(&prog.vtables, &args[0].ty, *slot)),
                    H::Print(xs, _) => xs.iter().for_each(|x| todo.extend(print_targets(&prog.vtables, &x.ty, &d))),
                    H::Drop(x) if generic && !reported && crate::types::owns_heap(&x.ty, &d) => {
                        reported = true;
                        let shown = crate::types::type_name(&x.ty, d, crate::types::Form::Shown);
                        diags.push(
                            Diag::error(*hspan, format!("{what} drops {} here, through generic code, and that frees memory", crate::names::a_code(&shown)))
                                .note(Some(e.span), format!("`drop` of {} is in `{}`", crate::names::a_code(&shown), prog.fn_shown(f)))
                                .note(None, "the heap isn't safe in an interrupt or `every` handler: it may interrupt the program inside malloc"),
                        );
                    }
                    _ => {}
                }
            }, &mut |_| {});
        }
    }
}

/// Calls of I's traits (the `ops` traits, the conversions) in code a
/// handler runs (milestone I, plan §28.9, the review's M2, ID40):
/// `contexts` skipped those on type parameters; here, after
/// monomorphization, the functions the handler reaches (the same
/// instances mono.rs made) are walked, and heap use (but `drop`, which
/// `handler_drops` decides) or a wait in any of them is reported at the
/// handler, with the chain of calls. (Everything else they reach was
/// checked by `contexts` already, which passed.)
fn handler_lang_calls(prog: &hir::Program, handlers: &[(usize, Span, String)], diags: &mut Diags) {
    let init_refs: Vec<Vec<usize>> = prog
        .globals
        .iter()
        .map(|gl| {
            let mut v = Vec::new();
            func_refs(&gl.init, &mut v);
            v
        })
        .collect();
    for (root, hspan, what) in handlers {
        let mut from: Vec<Option<usize>> = vec![None; prog.funcs.len()];
        let mut seen = vec![false; prog.funcs.len()];
        let mut todo = std::collections::VecDeque::from([*root]);
        seen[*root] = true;
        while let Some(f) = todo.pop_front() {
            let mut x = Facts {
                calls: Vec::new(),
                crit_calls: Vec::new(),
                waits: Vec::new(),
                mask_writes: Vec::new(),
                crit: 0,
                regs: &prog.regs,
                heap: Vec::new(),
                reads: Vec::new(),
                writes: Vec::new(),
                init_refs: &init_refs,
                vtables: &prog.vtables,
                defs: prog.defs(),
            };
            x.block(&prog.funcs[f].body);
            let bad = x.heap.iter().find(|(w, _)| *w != "`drop`").map(|(w, sp)| (format!("{w} (the heap)"), *sp)).or_else(|| x.waits.first().map(|sp| ("a wait".to_string(), *sp)));
            if let Some((desc, sp)) = bad {
                let mut dg = Diag::error(*hspan, format!("{what} reaches {desc} in `{}`, through a trait's operation", prog.fn_shown(f))).note(Some(sp), "it is here");
                let mut k = f;
                let mut n = 0;
                while let Some(c) = from[k] {
                    dg = dg.note(None, format!("`{}` is called from `{}`", prog.fn_shown(k), prog.fn_shown(c)));
                    k = c;
                    n += 1;
                    if n > 8 {
                        break;
                    }
                }
                diags.push(dg.note(None, "the heap isn't safe in an interrupt or `every` handler: it may interrupt the program inside malloc"));
                break;
            }
            for c in x.calls {
                if c < seen.len() && !seen[c] {
                    seen[c] = true;
                    from[c] = Some(f);
                    todo.push_back(c);
                }
            }
        }
    }
}

/// Automatic drops in code a handler runs (milestone A, plan §27.3.7, AD16):
/// one that frees memory (of a type that owns heap memory, in the
/// instance) is heap use, refused as `drop` and `free` are; and the
/// `Drop`s automatic drops run there are code the handler runs (the
/// review's m1), whose heap use is refused too. Only drops that drop
/// something (a plan) count.
fn handler_auto_drops(prog: &hir::Program, handlers: &[(usize, Span, String)], diags: &mut Diags) {
    let d = prog.defs();
    let mi = prog.traits.defs.get(crate::types::TraitId::Drop.0).and_then(|td| td.methods.iter().position(|m| m.name == "drop"));
    for (root, hspan, what) in handlers {
        let mut seen = vec![false; prog.funcs.len()];
        let mut todo = vec![(*root, None::<(String, Span)>)];
        let mut reported = false;
        while let Some((f, by)) = todo.pop() {
            if f >= seen.len() || std::mem::replace(&mut seen[f], true) {
                continue;
            }
            let func = &prog.funcs[f];
            crate::own::walk_block(&func.body, &mut |e| {
                if let H::Call(g, ..) | H::FuncRef(g, _) = &e.kind {
                    todo.push((*g, by.clone()));
                }
                if let H::DynCall(_, slot, args, _) = &e.kind {
                    for g in dyn_targets(&prog.vtables, &args[0].ty, *slot) {
                        todo.push((g, by.clone()));
                    }
                }
                if let H::Print(xs, _) = &e.kind {
                    for g in xs.iter().flat_map(|x| print_targets(&prog.vtables, &x.ty, &d)) {
                        todo.push((g, by.clone()));
                    }
                }
            }, &mut |_| {});
            for (ty, span, desc) in crate::drops::emitted(func) {
                if !reported && crate::types::owns_heap(&ty, &d) {
                    reported = true;
                    let shown = crate::types::type_name(&ty, d, crate::types::Form::Shown);
                    let mut dg = Diag::error(span, format!("{what} drops {desc} ({}), and that frees memory", crate::names::a_code(&shown)));
                    if f != *root {
                        dg = dg.note(Some(*hspan), format!("`{}` is called from {what}", prog.fn_shown(f)));
                    }
                    diags.push(
                        dg.note(None, "the heap isn't safe in an interrupt or `every` handler: it may interrupt the program inside malloc")
                            .help("give the value up with `forget(...)`, or keep it out of the handler (a `shared` variable the main program empties)"),
                    );
                }
                // The `Drop`s it runs: their code runs in the handler.
                let Some(mi) = mi else { continue };
                let mut parts = vec![ty.clone()];
                let mut done: Vec<Type> = Vec::new();
                while let Some(t) = parts.pop() {
                    if done.contains(&t) {
                        continue;
                    }
                    done.push(t.clone());
                    if let Some(&g) = prog.impl_fns.get(&(crate::types::TraitId::Drop, mi, t.clone())) {
                        todo.push((g, Some((desc.clone(), span))));
                    }
                    match &t {
                        Type::Struct(id) => parts.extend(d.structs[*id].fields.iter().map(|(_, f)| f.clone())),
                        Type::Tagged(id) => parts.extend(d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().cloned())),
                        Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Own) | Type::Ptr(e, View::Own) => parts.push((**e).clone()),
                        _ => {}
                    }
                }
            }
            // A `Drop` reached through an automatic drop only (the checks
            // before monomorphization didn't follow it): its heap use.
            if let Some((desc, dspan)) = &by
                && !reported
            {
                crate::own::walk_block(&func.body, &mut |e| {
                    let op = match &e.kind {
                        H::Append(..) => Some("`append`"),
                        H::Reserve(..) => Some("`reserve`"),
                        H::Print(_, hir::PrintTo::Format) => Some("`format`"),
                        H::Alloc(_) => Some("`alloc`"),
                        H::BoxNew(_) => Some("`box`"),
                        H::Free(_) => Some("`free`"),
                        H::Clone(x) if crate::types::owns_heap(&x.ty, &d) => Some("`clone`"),
                        H::Drop(x) if crate::types::owns_heap(&x.ty, &d) => Some("`drop`"),
                        _ => None,
                    };
                    if let (Some(op), false) = (op, reported) {
                        reported = true;
                        diags.push(
                            Diag::error(e.span, format!("{op} can't be used in an interrupt or `every` handler, or in code it calls"))
                                .note(Some(*dspan), format!("`{}` runs here, dropping {desc}, in {what}", prog.fn_shown(f)))
                                .note(None, "the heap isn't safe there: it may interrupt the program inside malloc"),
                        );
                    }
                }, &mut |_| {});
            }
        }
    }
}

/// A function standing in for one whose body isn't checked (milestone W's
/// W1: trait code), with its parameters and no body.
fn stub(g: &Globals, f: &ast::FnDecl, id: usize) -> hir::Func {
    let sig = &g.funcs[id];
    let locals: Vec<hir::Local> = f.params.iter().zip(&sig.params).map(|(p, t)| hir::Local { name: p.name.name.clone(), ty: t.clone(), span: p.name.span, param: true }).collect();
    hir::Func {
        name: f.name.name.clone(),
        params: (0..locals.len()).collect(),
        ret: sig.ret.clone(),
        locals,
        body: hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() },
        span: f.name.span,
        end: block_end(&f.body),
        abi: ast::FnAbi::Intrinsic,
        variadic: false,
        tparams: sig.generics.clone(),
        impl_tparams: sig.impl_generics,
        inst: None,
        sym: None,
        trait_decl: None,
        param_drops: Vec::new(), regions: sig.regions.clone(),
    }
}

/// The value a place made of fields, elements and boxes of it is in (not
/// through a view): its root (milestone A's lifetime extension).
fn lent_root(r: &mut hir::Expr) -> &mut hir::Expr {
    let down = matches!(&r.kind, H::Field(b, _) | H::Index(b, _) | H::Deref(b) if !b.ty.is_view() && !matches!(b.ty, Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw)));
    if !down {
        return r;
    }
    match &mut r.kind {
        H::Field(b, _) | H::Index(b, _) | H::Deref(b) => lent_root(b),
        _ => unreachable!(),
    }
}

/// The type of a block expression's value: its block's (milestone A's
/// lifetime extension changes it).
fn b_ty(e: &hir::Expr) -> Type {
    match &e.kind {
        H::Block(b) => b.ty.clone(),
        _ => e.ty.clone(),
    }
}

/// The hidden locals of check/option.rs (milestone O), and what messages
/// call them instead.
const HIDDEN_O: [(&str, &str); 11] = [
    ("failed$", "the value `unwrap` or `expect` panics with"),
    ("left$", "`assert_eq`'s left value"),
    ("right$", "`assert_eq`'s right value"),
    ("value$", "the value taken out of the `Option` or `Result`"),
    ("error$", "the error `?` returns"),
    ("let-else$", "the value the let-else matches"),
    ("timeout$", "the `wait change`'s timeout flag"),
    ("wait$", "the `wait change`'s new value"),
    ("let$tmp", "the temporary the `let`'s view keeps alive"),
    ("lent$", "the temporary an `if`, `match` or block lends its value from"),
    // (Milestone E's `insert`, check/dyn_methods.rs.)
    ("insert.value$", "the value `insert` puts in"),
];

/// A method call's temporary receiver is the hidden local `self$T.f$`
/// (milestone R); the messages that name a local name it so, quoted
/// (`` `self$T.f$` ``, or a path `` `self$T.f$.items[..]` ``). Say what it
/// is instead: "the temporary receiver of `T.f`".
fn hidden_names(diags: &mut Diags) {
    fn fix(s: &str) -> String {
        let mut out = String::new();
        let mut rest = s;
        while let Some(i) = rest.find("`self$") {
            let after = &rest[i + 6..];
            let (Some(d), Some(q)) = (after.find('$'), after.find('`')) else { break };
            if d > q {
                out.push_str(&rest[..i + 6]);
                rest = after;
                continue;
            }
            out.push_str(&rest[..i]);
            let (method, path) = (&after[..d], &after[d + 1..q]);
            if path.is_empty() {
                out.push_str(&format!("the temporary receiver of `{method}`"));
            } else {
                out.push_str(&format!("`{}` of the temporary receiver of `{method}`", path.trim_start_matches('.')));
            }
            rest = &after[q + 1..];
            if let Some(r) = rest.strip_prefix(", a local variable") {
                out.push_str(", a local the call keeps it in");
                rest = r;
            }
        }
        out.push_str(rest);
        // The hidden locals of Option and Result (milestone O,
        // check/option.rs), alone or as the start of a path.
        for (name, what) in HIDDEN_O {
            let quoted = format!("`{name}`");
            while let Some(i) = out.find(&quoted) {
                out.replace_range(i..i + quoted.len(), what);
            }
            let start = format!("`{name}");
            while let Some(i) = out.find(&start) {
                let Some(q) = out[i + 1..].find('`') else { break };
                let path = out[i + start.len()..i + 1 + q].trim_start_matches('.').to_string();
                out.replace_range(i..i + 2 + q, &format!("`{path}` of {what}"));
            }
        }
        out
    }
    let hidden = |t: &str| t.contains("`self$") || HIDDEN_O.iter().any(|(n, _)| t.contains(&format!("`{n}")));
    for d in &mut diags.list {
        if !hidden(&d.msg) && !d.notes.iter().any(|(_, n)| hidden(n)) && !d.helps.iter().any(|h| hidden(h)) {
            continue;
        }
        d.msg = fix(&d.msg);
        for (_, n) in &mut d.notes {
            *n = fix(n);
        }
        for h in &mut d.helps {
            *h = fix(h);
        }
    }
}

/// The structs and enums a type names (through pointers, arrays, function
/// types, ...): (is a struct, id).
fn named_types(t: &Type, g: &Globals, out: &mut Vec<(bool, usize)>) {
    match t {
        // A tuple names what its elements name (milestone Q), a range
        // nothing (milestone Q2).
        Type::Struct(id) if g.structs[*id].tuple || g.structs[*id].generic.is_some() => {
            for (_, f) in &g.structs[*id].fields {
                named_types(f, g, out);
            }
        }
        // An instance names its template and what its arguments name
        // (milestone U).
        Type::Struct(id) if g.structs[*id].inst.is_some() => {
            let (tm, args) = g.structs[*id].inst.clone().unwrap();
            out.push((true, tm));
            args.iter().for_each(|a| named_types(a, g, out));
        }
        Type::Struct(id) => out.push((true, *id)),
        Type::Enum(id) | Type::Tagged(id) if g.enums[*id].inst.is_some() => {
            let (tm, args) = g.enums[*id].inst.clone().unwrap();
            out.push((false, tm));
            args.iter().for_each(|a| named_types(a, g, out));
        }
        // `Option<T>` names what T names (milestone O).
        Type::Tagged(id) if g.enums[*id].generic.is_some() => {
            for a in &g.enums[*id].generic.as_ref().unwrap().1 {
                named_types(a, g, out);
            }
        }
        Type::Enum(id) | Type::Tagged(id) => out.push((false, *id)),
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => named_types(e, g, out),
        Type::Fn(ps, r) => {
            ps.iter().for_each(|p| named_types(p, g, out));
            named_types(r, g, out);
        }
        _ => {}
    }
}

/// A module's `pub` item can't show a private type of the module in its
/// interface (Rust's "private type in public interface"): a pub function's
/// parameters and result, a pub struct's fields, a pub enum's values and a
/// pub global's type. Other modules couldn't name such a type, though
/// they'd hold its values.
fn private_in_public(g: &Globals, diags: &mut Diags) {
    // A private trait (milestone W) as a `pub` function's bound or a `pub`
    // trait's supertrait: other modules couldn't name what they must meet.
    for f in &g.funcs {
        let public = match &f.method {
            Some(m) => m.public,
            None => g.mods.items.get(&f.key).is_some_and(|it| it.public),
        };
        if !public || g.mods.at(f.span.lo) == 0 || f.trait_fn.is_some() {
            continue;
        }
        for &p in &f.generics {
            for &b in &g.params[p].written {
                if !b.prelude() && !g.traits.defs[b.0].public {
                    diags.push(
                        Diag::error(g.params[p].decl, format!("`{}` is a `pub` function, but its bound `{}` is a private trait", crate::names::shown_msg(&f.key), g.trait_name(b)))
                            .note(Some(g.traits.defs[b.0].span), "the trait is declared here, without `pub`")
                            .help("make the trait `pub`, or the function private"),
                    );
                }
            }
        }
    }
    for td in &g.traits.defs {
        if !td.public || td.module == 0 {
            continue;
        }
        for &sp in &td.supers {
            if !sp.prelude() && !g.traits.defs[sp.0].public {
                diags.push(
                    Diag::error(td.span, format!("`{}` is a `pub` trait, but its supertrait `{}` is private", g.traits.name(crate::types::TraitId(g.trait_ids[&td.name].0)), g.trait_name(sp)))
                        .note(Some(g.traits.defs[sp.0].span), "the supertrait is declared here, without `pub`")
                        .help("make the supertrait `pub`"),
                );
            }
        }
    }
    let mods = &g.mods;
    let mut items: Vec<(String, crate::modules::ItemMeta)> = mods.items.iter().filter(|(_, it)| it.module != 0 && it.public).map(|(k, it)| (k.clone(), it.clone())).collect();
    // A pub method of a pub type is part of the module's interface too
    // (milestone R); a private type's methods aren't.
    for f in &g.funcs {
        let Some(m) = &f.method else { continue };
        let tkey = g.owner_name(m.owner);
        if m.public && mods.items.get(tkey).is_some_and(|t| t.public && t.module != 0) {
            let kind = if m.recv.is_some() { "method" } else { "function" };
            items.push((f.key.clone(), crate::modules::ItemMeta { module: mods.at(f.span.lo), name: crate::names::shown_msg(&f.key), public: true, span: f.span, kind }));
        }
    }
    items.sort_by_key(|(_, it)| it.span.lo);
    for (key, it) in &items {
        // (the part of the interface, its type)
        let mut parts: Vec<(String, Type)> = Vec::new();
        match it.kind {
            "method" | "function" if key.contains("::") => {
                let sig = &g.funcs[g.func_ids[key.as_str()]];
                for (n, t) in sig.param_names.iter().zip(&sig.params).skip(if it.kind == "method" { 1 } else { 0 }) {
                    parts.push((format!("its parameter `{n}`"), t.clone()));
                }
                parts.push(("its result".into(), sig.ret.clone()));
            }
            "function" => {
                if let Some(&f) = g.func_ids.get(key.as_str()) {
                    let sig = &g.funcs[f];
                    for (n, t) in sig.param_names.iter().zip(&sig.params) {
                        parts.push((format!("its parameter `{n}`"), t.clone()));
                    }
                    parts.push(("its result".into(), sig.ret.clone()));
                }
            }
            "struct" => {
                if let Some(&id) = g.struct_ids.get(key.as_str()) {
                    parts.extend(g.structs[id].fields.iter().map(|(n, t)| (format!("its field `{n}`"), t.clone())));
                }
            }
            "enum" => {
                if let Some(&id) = g.enum_ids.get(key.as_str()) {
                    for v in &g.enums[id].variants {
                        parts.extend(v.fields.iter().map(|t| (format!("its variant `{}`", v.name), t.clone())));
                    }
                }
            }
            _ => {
                if let Some(&k) = g.global_ids.get(key.as_str())
                    && let Some(t) = &g.globals[k].ty
                {
                    parts.push(("its type".into(), t.clone()));
                }
            }
        }
        for (part, t) in parts {
            let mut named = Vec::new();
            named_types(&t, g, &mut named);
            for (is_struct, id) in named {
                let (tkey, kind, span) = if is_struct { (&g.structs[id].name, "struct", g.struct_spans[id]) } else { (&g.enums[id].name, "enum", g.enum_spans[id]) };
                let Some(ti) = mods.items.get(tkey.as_str()) else { continue };
                if ti.public || ti.module != it.module {
                    continue;
                }
                diags.push(
                    Diag::error(it.span, format!("the pub {} `{}` shows the private {kind} `{}` in {part}", it.kind, it.name, ti.name))
                        .note(Some(span), format!("`{}` is declared here, without `pub`", ti.name))
                        .note(None, "other modules couldn't name the type of what they get or give here")
                        .help(format!("make `{}` pub, or `{}` private", ti.name, it.name)),
                );
                break;
            }
        }
    }
}

/// Under Linux, the functions of klc's libraries that use registers Linux
/// doesn't allow (directly, or through the library's other functions) are
/// errors where the program's code calls them: `uart.puts` is for bare
/// metal, but `use uart;` alone, or a library's portable functions beside
/// such ones, are fine.
fn linux_library_uses(g: &Globals, diags: &mut Diags) {
    let direct = g.linux_lib.borrow();
    if direct.is_empty() {
        return;
    }
    let calls = g.linux_calls.borrow();
    let mods = &g.mods;
    let in_library = |sp: Span| {
        let m = mods.at(sp.lo);
        m != 0 && mods.list[m].builtin
    };
    // Each tainted function: the register and where it is used.
    let mut tainted: HashMap<usize, (RegId, Span)> = HashMap::new();
    for &(f, r, sp) in direct.iter() {
        tainted.entry(f).or_insert((r, sp));
    }
    loop {
        let mut more = false;
        for &(caller, callee, sp) in calls.iter() {
            if let (Some(c), Some(&t)) = (caller, tainted.get(&callee))
                && in_library(sp)
                && !tainted.contains_key(&c)
            {
                tainted.insert(c, t);
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    let allowed: Vec<&str> = g.regs.iter().filter(|r| r.linux).map(|r| r.full_name.as_str()).collect();
    let mut reported: Vec<usize> = Vec::new();
    let mut sites: Vec<&(Option<usize>, usize, Span)> = calls.iter().filter(|(_, callee, sp)| tainted.contains_key(callee) && !in_library(*sp)).collect();
    sites.sort_by_key(|(_, _, sp)| sp.lo);
    for &&(_, callee, sp) in &sites {
        if reported.contains(&callee) {
            continue;
        }
        reported.push(callee);
        let (r, at) = tainted[&callee];
        let name = g.func_name(callee);
        let lib = name.split_once('.').map_or(name.as_str(), |(m, _)| m).to_string();
        let def = &g.regs[r];
        let mut d = Diag::error(sp, format!("`{name}` is for bare metal only: it uses `{}` (0x{:X}), which Linux doesn't allow a program", def.full_name, def.addr))
            .note(Some(at), format!("module `{lib}` uses `{}` here", def.full_name));
        if reported.len() == 1 {
            d = d.note(None, format!("a klausscpu-linux program may use only the registers /dev/klausscpu-mmio whitelists: {}", allowed.join(", ")));
        }
        diags.push(d.help("build for bare metal (`--target klausscpu-none`)"));
    }
}

/// The source `interrupt Dev.name` names, and `Dev.name`; None after an
/// error (reported).
fn interrupt_source(g: &Globals, d: &ast::InterruptDecl, opts: CheckOptions, diags: &mut Diags) -> Option<(crate::device::IrqDef, String)> {
    if !opts.baremetal {
        diags.push(
            Diag::error(d.span, "`interrupt` handlers are for bare metal only (`--target klausscpu-none`)")
                .note(None, "under Linux the kernel owns every interrupt source a program could use: the timer, Ethernet/SD and VGA vsync (and the blitter's can't be given to user space)")
                .note(None, "for periodic work use `every N ms { ... }`: it runs from a timer signal under Linux and from the timer interrupt on bare metal"),
        );
        return None;
    }
    let Some(&dev) = g.device_ids.get(&d.device.name) else {
        if !g.broken.contains(&d.device.name) {
            diags.error(d.device.span, format!("unknown device `{}`", d.device.name));
        }
        return None;
    };
    let def = &g.devices[dev];
    match def.irqs.iter().find(|q| q.name == d.source.name) {
        Some(q) => Some((q.clone(), q.full_name.clone())),
        None => {
            let names: Vec<_> = def.irqs.iter().map(|q| format!("`{}` (source {})", q.full_name, q.source)).collect();
            let note = if names.is_empty() {
                format!("`{}` declares no interrupts (`interrupt NAME = N;` in its `device` block)", def.name)
            } else {
                format!("its interrupts are: {}", names.join(", "))
            };
            diags.push(Diag::error(d.source.span, format!("device `{}` has no interrupt `{}`", def.name, d.source.name)).note(None, note));
            None
        }
    }
}

/// An `every` period in milliseconds (1 after an error, reported).
fn every_period(e: &ast::EveryDecl, diags: &mut Diags) -> u64 {
    let (n, span) = e.period;
    let ms = if e.unit.name == "s" { n.saturating_mul(1000) } else { n };
    if ms == 0 || ms > EVERY_MAX_MS {
        diags.push(
            Diag::error(span.to(e.unit.span), format!("an `every` period must be 1 ms to {EVERY_MAX_MS} ms"))
                .note(None, "on bare metal the period is TIMER_PERIOD, a 32-bit count of 100 MHz cycles"),
        );
        return 1;
    }
    ms as u64
}

struct LocalInfo {
    mutable: bool,
    span: Span,
    kind: LocalKind,
    /// A `let` of a `str` given a static string (a literal, a constant, or
    /// another such `let`): a closure copies it as a static string
    /// (milestone J, plan §30.5.2). own.rs checks it again.
    static_str: bool,
}

/// What declared a local (for messages).
#[derive(Clone, Copy, PartialEq, Eq)]
enum LocalKind {
    /// `let` or `var`.
    Let,
    Param,
    /// A loop variable.
    Loop,
    /// A name bound by a `match` pattern.
    Pattern,
}

/// A loop being checked, for `break` and `continue`.
struct LoopCtx {
    label: Option<String>,
    /// `loop`, `while` or `for`.
    kind: &'static str,
    /// A `break` leaves it. (A `loop` without one never finishes, so its
    /// type is Never.)
    broke: bool,
    /// A `loop`'s type so far: the type of its first `break`'s value (()
    /// for `break;`).
    ty: Option<Type>,
    /// The type the context expects of a `loop`, for the values' literals.
    hint: Option<Type>,
    /// Two `break`s gave different types (reported).
    bad: bool,
    /// The type came from a literal (`break 0`, `break null`) with no hint.
    from_literal: bool,
    /// A later `break` gave this type, which the literal should have had:
    /// the loop is checked again with it as the hint.
    retry: Option<Type>,
}

struct FnChecker<'a> {
    /// Checking the statement of a `defer`, which may not `return` or
    /// `break`/`continue` out of itself.
    in_defer: bool,
    g: &'a Globals,
    diags: &'a mut Diags,
    locals: Vec<hir::Local>,
    local_info: Vec<LocalInfo>,
    /// Innermost scope last; a name maps to its newest local.
    scopes: Vec<HashMap<String, LocalId>>,
    ret: Type,
    /// The enclosing loops, innermost last.
    loops: Vec<LoopCtx>,
    opts: CheckOptions,
    /// Consuming-read warnings already given (register, second read).
    warned_at: Vec<(RegId, u32)>,
    /// Checking an interrupt or `every` handler: its description.
    handler: Option<String>,
    /// How many `critical` blocks enclose the code being checked.
    critical: usize,
    /// Checking a top-level variable's initial value.
    in_global: bool,
    /// How many `unsafe` blocks enclose the code being checked.
    unsafe_depth: usize,
    /// Checking `take`'s or `swap`'s operands: a writable view of raw
    /// memory there gets no M1-b warning (they drop nothing).
    no_raw_view_warning: bool,
    /// The next `&` is the operand of a cast to a raw pointer (NN1).
    raw_cast_operand: bool,
    /// How many uses of raw pointers needed `unsafe` so far.
    unsafe_used: usize,
    /// The field access about to be checked is the place `u.f = v` writes
    /// (milestone Q2: writing a union's field is safe, reading it isn't).
    union_store: bool,
    /// Declaring an `extern fn`'s parameters, which are only names (no
    /// code uses them, so a module's name may be one).
    in_extern: bool,
    /// Checking a `match` whose owner values are bound as views (of this
    /// kind): the value matched isn't owned here.
    bind_view: Option<View>,
    /// Checking a `match` guard: how many loops enclose the `match` (a
    /// guard can't jump out of them, or return).
    guard_floor: Option<usize>,
    /// The labels of the loops around the deferred statement being
    /// checked (which it can't leave).
    defer_labels: Vec<String>,
    /// A constant used here failed (reported where it is declared): its
    /// user isn't a constant either, but needs no message of its own.
    poisoned: bool,
    /// The function being checked (for messages).
    fn_name: Option<String>,
    /// The receiver of the method being checked (milestone R).
    recv: Option<ast::Recv>,
    /// Declaring a function's parameters (which may be `self`).
    in_params: bool,
    /// The function being checked (None for a handler or a global).
    func_id: Option<usize>,
    /// The blocks being checked, innermost last (for the language
    /// server: where a local can be used).
    block_spans: Vec<Span>,
    /// Statements a statement adds after itself in its block (a let-else
    /// with several names binds each with a `let` of its own).
    pending_stmts: Vec<hir::Stmt>,
    /// The `.rev()` and `.step_by(k)` calls (their spans) that may be the
    /// adapters of the `for` loop whose sequence is being checked, and
    /// those taken so far, innermost first (milestone Q2,
    /// check/range_values.rs).
    range_adapters: (Vec<Span>, Vec<ast::RangeOp>),
    /// Steps taken by the coverage check of one pattern or `match`
    /// (check/coverage.rs), which gives up past `COVERAGE_LIMIT`.
    cov_steps: std::cell::Cell<u64>,
    /// The type parameters in scope (milestone U): the generic function's,
    /// its `impl`'s first; and `Self` of a generic `impl`.
    tparams: Vec<crate::types::ParamId>,
    /// The next generic call's trait arguments' candidates (milestone I,
    /// plan §28.3.4): taken by `infer`, so nested calls don't see it.
    trait_hint: Option<generic::TraitHint>,
    /// While a trait method's call is inferred: how many of its type
    /// parameters its receiver gives (`Self`, the trait's), so that the
    /// help for `.<...>` names only its own (milestone I-b; taken as `admit_next`, KF10).
    method_own: Option<usize>,
    /// While a trait's method taken as a value is inferred (no `.<...>`
    /// can be written there: the verification's NIT 1).
    trait_fn_as_value: bool,
    /// The type arguments being settled are a generic function value's
    /// (milestone V-a): no closure-held view (a `fn` type can't carry its
    /// loans).
    fn_value_targs: bool,
    /// The program template a function value with type arguments is made
    /// of (milestone LT2u, G6): a read-only plain view is admitted.
    fn_value_of: Option<usize>,
    /// An implicit trait call's type arguments are being checked (fix
    /// OP): the note naming the call, for V-a's obligations.
    implicit_note: Option<String>,
    /// And all its parameters and type arguments (V-a judges an
    /// implicit call's `impl`s by its trait's arguments).
    implicit_targs: Option<(Vec<crate::types::ParamId>, Vec<Type>)>,
    /// The first expression checked whose type holds `Type::Error`: where
    /// a type was first lost (the innermost, for the error a reached
    /// instance gets; the third verification's NIT 1).
    lost_at: Option<Span>,
    /// Inside an expression whose expected type was already refused
    /// (`Type::Error`): a `null` in it adds no error (YN2, YD70's reach).
    refused_ctx: u32,
    /// Typing `take`'s argument (milestone V-b, VB50, VB55): `&` of a
    /// view-holding `Option` field reached through a view of a view struct
    /// is accepted there only.
    take_arg: bool,
    /// A concrete call of a view struct's own `impl`'s trait method
    /// (milestone V-b, plan §37.9.1): its `Self`, a view struct, is the
    /// `impl`'s, not a type argument a template stores.
    vs_self: Option<crate::types::ParamId>,
    /// Binding a pattern's names out of a place reached through a
    /// read-only view of a view struct (milestone V-b, VB49): their views
    /// read-only.
    ro_pat: bool,
    /// `trait_hint`'s trait when `Self` isn't known yet (`Trait.f(x)`).
    lazy_hint: Option<generic::LazyHint>,
    self_ty: Option<Type>,
    /// The closures whose bodies are being checked, innermost last
    /// (milestone J).
    closures: Vec<closures::Frame>,
    /// The closures directly in the function so far (their numbers), and
    /// the key their bodies are named after (`main`, `Stack::push`).
    closure_count: usize,
    closure_base: String,
    /// What the next closure's context says of it (`infer`'s closure rank,
    /// plan §30.4.5): taken by the closure.
    closure_hint: Option<closures::ClosureHint>,
    /// The receiver being taken is that of one of milestone J's `var self`
    /// methods of the prelude's `Iterator` (`any`, `find`, ...): a
    /// temporary one goes in a hidden `var` (plan §30.6.2).
    /// While the receiver of one of `Iterator`'s `var self` methods that
    /// take a function (`any`, `all`, `find`, `find_map`, `position`) is
    /// checked: a temporary may be its receiver, in a hidden `var` (Rust's
    /// `&mut` of a temporary: `(0..n).any(f)`; milestone J-b, §30.6.2).
    j_temp: bool,
    /// The `let` without a type whose value is being checked: its name's
    /// span and its value's (for `collect`'s fix, milestone E).
    let_untyped: Option<(Span, Span)>,
    /// Checking lib/iter.kl's `collect_option` or `collect_result`
    /// (milestone E, plan §35.3.4, ED25): the view instance they make (a
    /// `map_while` holding a closure that views their local) records no
    /// obligation here; each use of a rule records one for its `V`.
    rule_template: bool,
    /// The `T` of the lib/slice.kl function a sort or `retain` calls with
    /// `str` elements (milestone J-b, JD36): `T = str` is accepted there.
    slice_str: Option<crate::types::ParamId>,
    /// Where each statement being checked starts (innermost last).
    stmt_los: Vec<Option<u32>>,
    /// Where the tails of the blocks being checked start (KF16b), with the
    /// depth of `stmt_los` there: a closure in a tail gets its `let` copies
    /// before the tail, inside the block.
    tail_los: Vec<(usize, u32)>,
    /// The function's body (its `{`) and where its first statement starts.
    body_first: Option<(u32, u32)>,
    /// The function's body (its `{`) and its own `where` predicates (each
    /// its type and itself): a quick fix's `where` on a projection goes
    /// there (KF16); None outside a function and in a trait's `impl`.
    own_where: Option<(u32, Vec<(Span, Span)>)>,
    /// The parameters given the fix `var f = f;` already (once each).
    fixed_params: Vec<Span>,
    /// A closure's parameter's pattern is being bound (its message).
    closure_param: bool,
    /// The errors reported before the statement being checked (a closure
    /// whose types an earlier error left unknown adds none, milestone J).
    stmt_errs: usize,
    /// The call whose arguments are about to be inferred (milestone LT2,
    /// check/plainargs.rs): its callee and id, taken by `infer`.
    admit_next: Option<(usize, hir::CallId)>,
    /// Milestone LT2x (X1, X2): a `let` whose written type is `box dyn Tr
    /// + 'static` is being checked (LD572), or a cast to a `box dyn` whose
    /// bound is inferred.
    let_static: bool,
    dyn_cast: bool,
    /// Milestone LT2x (X2): the position of the destination an `if`'s or
    /// `match`'s branches are coerced for (`Dest::Branch`).
    outer_pos: bool,
    /// The call whose type arguments `targs_ok` judges now: its callee, id
    /// and all its type arguments (`implicit_call_ok` judges one at a
    /// time). Only a call with one can admit a plain view (LD223).
    admit_live: Option<(usize, hir::CallId, Option<Vec<Type>>)>,
    /// A literal of a program's generic struct, or a variant of its generic
    /// enum, is inferring its type arguments (milestone LT2u, G1's type
    /// sites): a read-only plain view among them is admitted, its instance
    /// marked (G4). The literal's type's parameters: only `targs_ok` for
    /// those is its (not a call's or a coercion's inside its fields).
    form_live: Option<Vec<crate::types::ParamId>>,
    /// The id `generic_args` gave the call it checked last (its caller's
    /// `H::Call` takes it: `take_call`).
    last_call: hir::CallId,
}

/// A diagnostic's notes, each maybe pointing somewhere.
type Notes = Vec<(Option<Span>, String)>;

/// Where a checked value goes, for the message when a read-only view is
/// given where a writable one is needed.
enum Dest {
    /// An argument of the function `func` (None: a function value), for
    /// its parameter `param`; `callee`: the function and the parameter's
    /// index, when a direct call of one (milestone LT2x, LD579: X2 reads
    /// its `FnRegions`).
    Arg { func: Option<String>, param: Option<String>, callee: Option<(usize, usize)> },
    Return,
    /// A variable, by name, and which (milestone LT2x, LD579).
    Var(String, VarAt),
    /// A struct's field: the struct and the field.
    Field(String, String),
    /// An `if`'s or `match`'s branch, coerced to the whole's type
    /// (milestone LT2x: X2 takes the whole's destination, `outer_pos`).
    Branch,
    /// An element of an array literal of this type.
    Elem(Type),
    Other,
}

/// Is `te` a `box dyn Tr + 'static` written (milestone LT2x, LD572)?
fn static_object(te: &ast::TypeExpr) -> bool {
    matches!(&te.kind, ast::TypeExprKind::Box(inner) if matches!(inner.kind, ast::TypeExprKind::Object(_)) && inner.lts.first().is_some_and(|l| l.name == "static"))
}

/// Which variable a `Dest::Var` is (milestone LT2x, LD579): X2 takes a
/// body's local as an inferred position, a global's as `'static`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum VarAt {
    Global,
    /// The local a `let` declares (not yet in scope while its value is
    /// checked).
    NewLocal,
    Local(LocalId),
}

/// Whether a place can be written (check.rs `place_access`).
enum Access {
    Write,
    Read(ReadOnly),
    /// Not a place: a temporary value.
    Temp,
}

/// Why a place is read-only.
#[derive(Clone)]
enum ReadOnly {
    /// It is (part of) a variable that isn't a `var`; `through` is set
    /// when it is an element of a `[dyn]` array or String held there.
    Root { name: String, decl: Span, kind: RootKind, through: Option<&'static str> },
    /// It is reached through a `*const T` or `[]const T` (of type `ty`),
    /// held in the variable or field `holder` (with its declaration).
    View { holder: Option<(String, Option<Span>)>, ty: Type },
    /// A byte of a `str`.
    Str,
    /// An element of a temporary `[dyn]` array or String (`what`): a
    /// call's result, an `if` or `match` value. Its handle may be a copy of
    /// a read-only one.
    Temp { what: &'static str },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RootKind {
    Let,
    Global,
    Param,
    Loop,
    Pattern,
}

/// The type of the variable the place `p` is rooted in.
fn p_root_ty(p: &hir::Expr) -> Type {
    match &p.kind {
        H::Field(b, _) | H::Index(b, _) => p_root_ty(b),
        _ => p.ty.clone(),
    }
}

/// `*const T` as `*T`, `[]const T` as `[]T` (the outermost view only).
fn mutable_view(t: &Type) -> Type {
    match t {
        Type::Ptr(e, _) => Type::Ptr(e.clone(), View::Mut),
        Type::Slice(e, _) => Type::Slice(e.clone(), View::Mut),
        t => t.clone(),
    }
}

/// `*T` as `*const T`, `[]T` as `[]const T` (the outermost view only).
fn const_view(t: &Type) -> Type {
    match t {
        Type::Ptr(e, _) => Type::Ptr(e.clone(), View::Const),
        Type::Slice(e, _) => Type::Slice(e.clone(), View::Const),
        t => t.clone(),
    }
}

/// Can a value of type `found` be used where `want` is expected? The
/// same type, or with the one implicit conversion: `*T` to `*const T` and
/// `[]T` to `[]const T`, at the top only (`[]*T` doesn't become
/// `[]*const T`, which would let a `*const T` be stored where a `*T` is
/// read back).
fn coerces(found: &Type, want: &Type) -> bool {
    match (found, want) {
        // Only a view becomes a read-only view: an owner lends one (an
        // implicit borrow, `lend`), and a raw pointer needs `unsafe`.
        (Type::Ptr(a, View::Mut | View::Const), Type::Ptr(b, View::Const)) | (Type::Slice(a, View::Mut | View::Const), Type::Slice(b, View::Const)) => a == b,
        // A `*dyn` is a `*const dyn` (milestone Y).
        (Type::DynPtr(a, View::Mut | View::Const), Type::DynPtr(b, View::Const)) => a == b,
        // A str is a read-only view of bytes (milestone S: `f.write("hi")`).
        (Type::Str, Type::Slice(b, View::Const)) => **b == Type::Int(IntTy::U8),
        _ => found == want,
    }
}

/// The view an owner value `t` is bound as when it can't move out: a box
/// or `box []`'s contents, a `[dyn]`'s elements, a String's text, or a
/// pointer to an aggregate holding owners.
/// Why a tuple's or variant's patterns with `..` don't fit its values.
enum RestError {
    /// A second `..` (its span).
    Twice(Span),
    /// More patterns (this many, and whether there is a `..`) than values.
    Count(usize, bool),
}

/// The pattern for each of `n` values from a tuple's or variant's
/// patterns `ps`, `..` among them standing for as many values as the
/// others leave (None: `_`; milestone Q2). Without `..`, `ps` must have
/// `n` patterns.
fn rest_slots(ps: &[ast::Pattern], n: usize) -> Result<Vec<Option<&ast::Pattern>>, RestError> {
    let rests: Vec<usize> = ps.iter().enumerate().filter(|(_, q)| matches!(q.kind, ast::PatKind::Rest)).map(|(k, _)| k).collect();
    if let Some(&k) = rests.get(1) {
        return Err(RestError::Twice(ps[k].span));
    }
    let given = ps.len() - rests.len();
    let Some(&r) = rests.first() else {
        return if given == n { Ok(ps.iter().map(Some).collect()) } else { Err(RestError::Count(given, false)) };
    };
    if given > n {
        return Err(RestError::Count(given, true));
    }
    let mut out: Vec<Option<&ast::Pattern>> = ps[..r].iter().map(Some).collect();
    out.extend(std::iter::repeat_n(None, n - given));
    out.extend(ps[r + 1..].iter().map(Some));
    Ok(out)
}

/// A range as Kl writes it (`lo..=hi`, `6..=u8.MAX`, `i64.MIN..0`), the
/// type's limits by name (milestone Q2).
pub(crate) fn range_text(lo: i128, hi: i128, op: &str, t: crate::types::IntTy) -> String {
    format!("{}{op}{}", int_text(lo, t), int_text(hi, t))
}

/// An integer of type `t` as a witness shows it: its type's limits by
/// name (`u8.MAX`, `i64.MIN`; an unsigned type's 0 as 0).
pub(crate) fn int_text(v: i128, t: crate::types::IntTy) -> String {
    let (min, max) = t.range();
    match v {
        _ if v == max => format!("{}.MAX", t.name()),
        _ if v == min && t.signed() => format!("{}.MIN", t.name()),
        _ => v.to_string(),
    }
}

fn view_of(t: &Type, v: View) -> Type {
    match t {
        Type::Ptr(e, View::Own) => Type::Ptr(e.clone(), v),
        // A `box dyn` lends a `*dyn` (milestone Y).
        Type::DynPtr(dt, View::Own) => Type::DynPtr(dt.clone(), v),
        Type::Slice(e, View::Own) | Type::Dyn(e) => Type::Slice(e.clone(), v),
        Type::String => Type::Str,
        t => Type::Ptr(Box::new(t.clone()), v),
    }
}

/// Is `x` an empty value that owns nothing (`null`, `[]`, a variant whose
/// values own nothing, or a repeat or array of them), so it may be
/// repeated?
fn empty_value(x: &hir::Expr, d: &crate::types::Defs) -> bool {
    match &x.kind {
        H::Null | H::EmptyGrowable => true,
        // `None`, `Ok(0)`: a variant whose values own nothing (milestone O).
        H::Variant(_, _, xs) => xs.iter().all(|v| !crate::types::owns(&v.ty, d) || empty_value(v, d)),
        H::ArrayRepeat(e, _) => empty_value(e, d),
        H::ArrayLit(xs) => xs.iter().all(|v| empty_value(v, d)),
        _ => false,
    }
}

/// The kind of the outermost pointer or slice of a type.
fn outer_view(t: &Type) -> Option<View> {
    match t {
        Type::Ptr(_, v) | Type::Slice(_, v) => Some(*v),
        _ => None,
    }
}

/// Can an owner of type `found` lend a view of type `want` (an implicit
/// borrow)? `box T` as `*T` or `*const T`, `box []T` and `[dyn]T` as `[]T`
/// or `[]const T`, String as `str`.
fn lendable(found: &Type, want: &Type) -> bool {
    match (found, want) {
        (Type::Ptr(a, View::Own), Type::Ptr(b, View::Mut | View::Const)) => a == b,
        // A `box dyn` lends a `*dyn` (milestone Y).
        (Type::DynPtr(a, View::Own), Type::DynPtr(b, View::Mut | View::Const)) => a == b,
        (Type::Slice(a, View::Own) | Type::Dyn(a), Type::Slice(b, View::Mut | View::Const)) => a == b,
        (Type::String, Type::Str) => true,
        // A String lends its bytes too (milestone S).
        (Type::String, Type::Slice(b, View::Const)) => **b == Type::Int(IntTy::U8),
        _ => false,
    }
}

/// Is the place `p` reached through a raw pointer (`*r`, `(*r).f`, an
/// element of a `[]raw T`)?
fn through_raw(p: &hir::Expr) -> bool {
    match &p.kind {
        H::Deref(x) => matches!(x.ty, Type::Ptr(_, View::Raw)),
        H::Field(b, _) => through_raw(b),
        H::Index(b, _) => matches!(b.ty, Type::Slice(_, View::Raw) | Type::Ptr(_, View::Raw)) || through_raw(b),
        _ => false,
    }
}

/// Is `found` the read-only form of `want` (`*const T` for `*T`, or
/// `[]const T` for `[]T`), which never converts?
fn const_for_mut(found: &Type, want: &Type) -> bool {
    match (found, want) {
        (Type::Ptr(a, View::Const), Type::Ptr(b, View::Mut)) | (Type::Slice(a, View::Const), Type::Slice(b, View::Mut)) => a == b,
        _ => false,
    }
}

/// What `a` and `b` both convert to, for two branches or two operands:
/// the more read-only of them when they differ only in the outermost
/// `const`.
fn join(a: &Type, b: &Type) -> Option<Type> {
    if coerces(a, b) {
        Some(b.clone())
    } else if coerces(b, a) {
        Some(a.clone())
    } else {
        None
    }
}

/// What `Dev.reg` or `Dev.reg.field` names, before it is checked.
enum RegPath {
    /// Not a device access.
    No,
    /// A device access with an error (reported).
    Bad,
    /// A register, and maybe one of its fields.
    Reg(RegId, Option<usize>),
}

/// Is `e` built only from integer literals? Then its type comes from the
/// other operand of a binary operator: in `1 + x` the `1` takes `x`'s type.
fn literal_like(e: &ast::Expr) -> bool {
    match &e.kind {
        // `size_of(T)` and friends (milestone H) are integer constants.
        A::Int(_) | A::Null | A::Layout(..) => true,
        A::Unary(_, x) => literal_like(x),
        A::Binary(op, l, r) => match op {
            BinOp::Shl | BinOp::Shr => literal_like(l),
            op if op.is_comparison() || matches!(op, BinOp::LogAnd | BinOp::LogOr) => false,
            _ => literal_like(l) && literal_like(r),
        },
        _ => false,
    }
}

/// Does `e` take its type from its context alone (milestone O): `None`,
/// `Ok(x)`, `Err(e)`, `Some` of one of those, or a block ending in one?
fn needs_context(e: &ast::Expr) -> bool {
    match &e.kind {
        A::Name(n) => n == "None",
        A::Call(f, args) => match &f.kind {
            A::Name(n) if n == "Ok" || n == "Err" => true,
            A::Name(n) if n == "Some" => args.len() == 1 && needs_context(&args[0]),
            _ => false,
        },
        A::Block(b) | A::Unsafe(b) => b.tail.as_deref().is_some_and(needs_context),
        _ => false,
    }
}

/// How much `e` wants its type from the other branch of an `if` or
/// `match`, the other side of `==` or the other elements of an array,
/// which are checked first when they want it less: 0, it has a type of its
/// own; 1, it has one only when nothing says otherwise (literals, `[1, 2]`,
/// `Some(1)`: an `Option<i64>`, unless the other side is an `Option<u8>`);
/// 2, it has none (`None`, `Ok(x)`, `Err(e)`: `needs_context`).
fn context_rank(e: &ast::Expr) -> u8 {
    let some_literal = |e: &ast::Expr| matches!(&e.kind, A::Call(f, args) if matches!(&f.kind, A::Name(n) if n == "Some") && args.len() == 1 && untyped_literal(&args[0]));
    match &e.kind {
        _ if needs_context(e) => 2,
        _ if untyped_literal(e) || some_literal(e) => 1,
        // `box e` (milestone Y, YD41): a sibling's trait object type first.
        A::BoxNew(_) => 1,
        A::Block(b) | A::Unsafe(b) if b.stmts.is_empty() => b.tail.as_deref().map_or(0, context_rank),
        // A tuple wants it as much as its neediest element (milestone Q).
        A::Tuple(xs) => xs.iter().map(context_rank).max().unwrap_or(0),
        _ => 0,
    }
}

/// Is `e` only literals, with no type of its own: integers, or an array
/// literal of them (`[1, 2]`, `[0; 4]`, `[]`)? In a comparison it takes the
/// other operand's type.
fn untyped_literal(e: &ast::Expr) -> bool {
    match &e.kind {
        A::ArrayLit(xs) => xs.iter().all(untyped_literal),
        A::ArrayRepeat(x, _) => untyped_literal(x),
        _ => literal_like(e),
    }
}

/// The type an operand of `==` suggests for the other: its own, except
/// that a slice's or `[dyn]`'s elements type an array literal.
fn cmp_hint(t: &Type) -> Option<Type> {
    match t {
        _ if t.is_flexible() => None,
        Type::Slice(e, _) | Type::Dyn(e) => Some(Type::Array(e.clone(), 0)),
        t => Some(t.clone()),
    }
}

/// When `a` and `b` are both sequences that `==` compares element by
/// element, their element type: str and String (bytes), or arrays, slices
/// and `[dyn]` arrays of one element type (arrays of different lengths are
/// different types, never equal, and rejected).
pub fn seq_elem(a: &Type, b: &Type) -> Option<Type> {
    let text = |t: &Type| matches!(t, Type::Str | Type::String);
    let list = |t: &Type| matches!(t, Type::Array(..) | Type::Slice(..) | Type::Dyn(_));
    match (a, b) {
        (Type::Array(_, n), Type::Array(_, m)) if n != m => None,
        _ if text(a) && text(b) => Some(Type::Int(IntTy::U8)),
        // Comparing only reads, so `const` makes no difference.
        _ if list(a) && list(b) && a.elem().map(|t| t.erase_const()) == b.elem().map(|t| t.erase_const()) => a.elem(),
        _ => None,
    }
}

/// Does the call at `span` start with an integer literal receiver
/// (`3.into()`, milestone I)?
fn literal_value_span(c: &FnChecker, span: Span) -> bool {
    c.g.text_of(span).is_some_and(|t| t.trim_start().starts_with(|ch: char| ch.is_ascii_digit()))
}

/// The value of an integer literal, or of `-literal`.
fn literal_value(e: &ast::Expr) -> Option<i128> {
    match &e.kind {
        A::Int(v) => Some(*v as i128),
        A::Unary(UnOp::Neg, x) => match &x.kind {
            A::Int(v) => Some(-(*v as i128)),
            _ => None,
        },
        _ => None,
    }
}

/// Does an operand that is always evaluated have type Never?
fn operands_diverge(e: &hir::Expr) -> bool {
    let never = |x: &hir::Expr| x.ty == Type::Never;
    match &e.kind {
        H::Unary(_, x)
        | H::Cast(x)
        | H::Field(x, _)
        | H::Len(x)
        | H::Cap(x)
        | H::ArrayRepeat(x, _)
        | H::AddrOf(x)
        | H::Deref(x)
        | H::Retype(x)
        | H::Take(x)
        | H::Clone(x)
        | H::Free(x)
        | H::Drop(x)
        | H::Forget(x)
        | H::Temp(x, _)
        | H::BoxNew(x)
        | H::Unsize(x)
        | H::MoveOut(x) => never(x),
        H::Swap(a, b) => never(a) || never(b),
        H::Atomic(_, p, args, _) => never(p) || args.iter().any(never),
        H::Alloc(n) => n.as_deref().is_some_and(never),
        H::RegWrite(_, v) | H::RegCompound(_, _, v) => never(v),
        H::Append(p, args) => never(p) || args.iter().any(never),
        H::Reserve(p, n) => never(p) || never(n),
        // Only the left operand of `&&` and `||` always runs.
        H::Binary(BinOp::LogAnd | BinOp::LogOr, l, _) => never(l),
        H::Binary(_, l, r) | H::Index(l, r) | H::Equal(_, l, r) | H::Order(_, l, r) | H::Cmp(_, l, r) => never(l) || never(r),
        H::Call(_, _, args, _) | H::DynCall(_, _, args, _) | H::Print(args, _) | H::ArrayLit(args) | H::Variant(_, _, args) | H::FloatOp(_, args) => args.iter().any(never),
        H::CallIndirect(f, args) => never(f) || args.iter().any(never),
        H::Match(x, _) => never(x),
        H::StructLit(fields) => fields.iter().any(|(_, x)| never(x)),
        H::Slice(b, lo, hi, _) => never(b) || lo.as_deref().is_some_and(never) || hi.as_deref().is_some_and(never),
        H::ForRange(_, lo, hi, _, _) => never(lo) || never(hi),
        H::ForEach(_, seq, _) | H::ForEachRef(_, seq, _, _) => never(seq),
        H::RegWait(w) => w.old.as_ref().is_some_and(never) || w.within.as_ref().is_some_and(|(t, _, _)| never(t)),
        _ => false,
    }
}

/// `p.field`, `p[i]` and `p[a..b]` on a pointer look through it (once).
fn auto_deref(b: hir::Expr) -> hir::Expr {
    match &b.ty {
        Type::Ptr(t, _) => {
            let (ty, span) = ((**t).clone(), b.span);
            hir::Expr { kind: H::Deref(Box::new(b)), ty, span }
        }
        _ => b,
    }
}

/// Can a value of type `t` be sliced (`x[a..b]`)?
fn sliceable(t: &Type) -> bool {
    matches!(t, Type::Array(..) | Type::Slice(..) | Type::Str | Type::Dyn(_) | Type::String | Type::Error | Type::Never)
}

/// What `append` to a String formats with the runtime's parts (milestone
/// P formats the rest through a temporary String). C-like enums append the
/// variant's name.
pub fn printable(t: &Type) -> bool {
    t.is_int() || matches!(t, Type::Bool | Type::Str | Type::String | Type::Enum(_)) || t.is_flexible()
}

/// May a `shared` variable have type `t`? Scalars that one volatile
/// access reads or writes whole, and fixed arrays of them.
fn shareable(t: &Type) -> bool {
    match t {
        // An f64 too (milestone N): one 64-bit load or store.
        Type::Int(_) | Type::F64 | Type::Bool | Type::Enum(_) => true,
        Type::Array(e, _) => shareable(e),
        _ => false,
    }
}

/// `v` (a bit pattern) as the canonical pattern of integer type `t`:
/// sign- or zero-extended from its width.
fn norm(v: u64, t: IntTy) -> u64 {
    let shift = 64 - t.bits();
    if t.signed() { (((v << shift) as i64) >> shift) as u64 } else { (v << shift) >> shift }
}

/// Fold a global's initial value to a constant tree: integer arithmetic
/// and casts become literals, with Kl's run-time semantics (wrapping,
/// masked shift amounts). Err gives the span of what isn't constant and
/// a reason.
/// Is a folded constant all zero bytes (milestone H review: what a
/// variable in a NOBITS section such as `.bss` can start as)? Padding is
/// always written as zeroes.
fn const_is_zero(e: &hir::Expr, g: &Globals) -> bool {
    match &e.kind {
        H::Int(v) => *v == 0,
        H::Bool(b) => !b,
        H::Null | H::EmptyGrowable => true,
        H::Cast(x) => const_is_zero(x, g),
        H::Variant(id, vi, xs) => xs.is_empty() && g.enums[*id].variants[*vi].value == 0,
        H::ArrayLit(xs) => xs.iter().all(|x| const_is_zero(x, g)),
        H::ArrayRepeat(x, n) => *n == 0 || const_is_zero(x, g),
        H::StructLit(fs) => fs.iter().all(|(_, x)| const_is_zero(x, g)),
        _ => false,
    }
}

/// What `fold_const` needs of the program: the enums' tag values, and the
/// folded value of a top-level `let` constant (the checker's `Globals`;
/// milestone I: mono.rs's `Program`, for an associated constant's value
/// at an instance).
pub(crate) trait ConstEnv {
    fn variant_value(&self, id: usize, vi: usize) -> i64;
    /// Err: not a constant, with the reason ("" or " (...)").
    fn constant(&self, k: usize, span: Span) -> Result<hir::Expr, (Span, String)>;
}

impl ConstEnv for Globals {
    fn variant_value(&self, id: usize, vi: usize) -> i64 {
        self.enums[id].variants[vi].value as i64
    }

    fn constant(&self, k: usize, span: Span) -> Result<hir::Expr, (Span, String)> {
        match &*self.consts.borrow() {
            v if !self.globals[k].mutable => match &v[k] {
                crate::names::ConstState::Done(gl) if const_ok(gl) => Ok(hir::Expr { span, ..gl.init.clone() }),
                _ => Err((span, String::new())),
            },
            _ => Err((span, " (it can't refer to another variable)".into())),
        }
    }
}

impl ConstEnv for hir::Program {
    fn variant_value(&self, id: usize, vi: usize) -> i64 {
        self.enums[id].variants[vi].value as i64
    }

    fn constant(&self, k: usize, span: Span) -> Result<hir::Expr, (Span, String)> {
        match self.globals.get(k) {
            Some(gl) if !gl.mutable && !gl.extern_ && const_ok(gl) => Ok(hir::Expr { span, ..gl.init.clone() }),
            Some(gl) if gl.mutable => Err((span, " (it can't refer to another variable)".into())),
            _ => Err((span, String::new())),
        }
    }
}

/// The first part of a constant's value that would panic when worked out
/// (milestone I, the core review's MINOR 4: an associated constant is
/// inlined, not folded): a division by zero or an index out of bounds
/// whose operands are constants, with `fold_const`'s reason.
/// (With the divisor's place, for a division by zero.)
pub(crate) fn const_panic<G: ConstEnv + ?Sized>(x: &hir::Expr, g: &G) -> Option<(Span, String, Option<Span>)> {
    let mut found = None;
    crate::own::walk_expr(x, &mut |e| {
        if found.is_none()
            && matches!(e.kind, H::Binary(BinOp::Div | BinOp::Rem, ..) | H::Index(..))
            && let Err((span, why)) = fold_const(e.clone(), g)
            && (why.contains("divides by zero") || why.contains("index out of bounds"))
        {
            let divisor = match &e.kind {
                H::Binary(_, _, r) if why.contains("divides by zero") => Some(r.span),
                _ => None,
            };
            found = Some((span, why, divisor));
        }
    }, &mut |_| {});
    found
}

pub(crate) fn fold_const<G: ConstEnv + ?Sized>(e: hir::Expr, g: &G) -> Result<hir::Expr, (Span, String)> {
    let span = e.span;
    let ty = e.ty.clone();
    let mk = |kind| Ok(hir::Expr { kind, ty: ty.clone(), span });
    let int_of = |x: &hir::Expr| match x.kind {
        H::Int(v) => Some(v),
        H::Bool(b) => Some(b as u64),
        _ => None,
    };
    match e.kind {
        H::Int(_) | H::Float(_) | H::Bool(_) | H::Str(_) | H::Null | H::EmptyGrowable | H::FuncRef(..) => Ok(e),
        H::Variant(id, vi, vals) => {
            // A tagged union's variant without values is its tag and a
            // zeroed payload: `None` (milestone O), `Shape.Empty`.
            if !vals.is_empty() {
                return Err((span, " (a variant holding values isn't one; only one without, such as `None`)".into()));
            }
            mk(H::Variant(id, vi, vals))
        }
        H::ArrayLit(xs) => mk(H::ArrayLit(xs.into_iter().map(|x| fold_const(x, g)).collect::<Result<_, _>>()?)),
        H::ArrayRepeat(x, n) => mk(H::ArrayRepeat(Box::new(fold_const(*x, g)?), n)),
        H::StructLit(fs) => mk(H::StructLit(fs.into_iter().map(|(i, x)| fold_const(x, g).map(|x| (i, x))).collect::<Result<_, _>>()?)),
        H::Cast(x) => {
            let from = x.ty.clone();
            let x = fold_const(*x, g)?;
            // Milestone N: between integers and f64, with `as`'s semantics
            // (Rust's own: rounding to nearest, saturating, NaN to 0).
            match (&x.kind, &from, &ty) {
                (H::Float(b), _, Type::F64) => return mk(H::Float(*b)),
                (H::Float(b), _, Type::Int(t)) => return mk(H::Int(f64_to_int(f64::from_bits(*b), *t))),
                (H::Int(v), Type::Int(f), Type::F64) => {
                    let x = if f.signed() { *v as i64 as f64 } else { *v as f64 };
                    return mk(H::Float(x.to_bits()));
                }
                _ => {}
            }
            // The operand's pattern is canonical for its type, so a signed
            // value is already sign-extended: `norm` then truncates or
            // extends as `as` does.
            let v = match &x.kind {
                H::Int(v) => *v,
                H::Bool(b) => *b as u64,
                H::Variant(id, vi, _) => g.variant_value(*id, *vi) as u64,
                _ => return Err((span, String::new())),
            };
            match ty {
                Type::Int(t) => mk(H::Int(norm(v, t))),
                Type::Bool => mk(H::Bool(v != 0)),
                // An address as a raw pointer (milestone H).
                Type::Ptr(_, View::Raw) => mk(H::Cast(Box::new(x))),
                _ => Err((span, String::new())),
            }
        }
        H::Unary(op, x) => {
            let x = fold_const(*x, g)?;
            match (op, &x.kind, &ty) {
                (UnOp::Not, H::Bool(b), _) => mk(H::Bool(!b)),
                (UnOp::Not, H::Int(v), Type::Int(t)) => mk(H::Int(norm(!v, *t))),
                (UnOp::Neg, H::Int(v), Type::Int(t)) => mk(H::Int(norm(v.wrapping_neg(), *t))),
                (UnOp::Neg, H::Float(b), Type::F64) => mk(H::Float(b ^ (1 << 63))),
                _ => Err((span, String::new())),
            }
        }
        H::Binary(op, l, r) => {
            let lt = l.ty.clone();
            let (l, r) = (fold_const(*l, g)?, fold_const(*r, g)?);
            if let (H::Float(a), H::Float(b)) = (&l.kind, &r.kind) {
                return fold_f64(op, f64::from_bits(*a), f64::from_bits(*b)).map(|kind| hir::Expr { kind, ty: ty.clone(), span }).ok_or((span, String::new()));
            }
            let (Some(a), Some(b)) = (int_of(&l), int_of(&r)) else { return Err((span, String::new())) };
            if let Type::Bool = lt {
                let v = match op {
                    BinOp::LogAnd | BinOp::And => a & b,
                    BinOp::LogOr | BinOp::Or => a | b,
                    BinOp::Xor | BinOp::Ne => a ^ b,
                    BinOp::Eq => !(a ^ b) & 1,
                    _ => return Err((span, String::new())),
                };
                return mk(H::Bool(v != 0));
            }
            let Type::Int(t) = lt else { return Err((span, String::new())) };
            let bits = t.bits() as u64;
            let (sa, sb) = (a as i64, b as i64);
            let cmp = |c: bool| mk(H::Bool(c));
            let v = match op {
                BinOp::Add => a.wrapping_add(b),
                BinOp::Sub => a.wrapping_sub(b),
                BinOp::Mul => a.wrapping_mul(b),
                BinOp::And => a & b,
                BinOp::Or => a | b,
                BinOp::Xor => a ^ b,
                BinOp::Shl => a << (b & (bits - 1)),
                BinOp::Shr if t.signed() => (sa >> (b & (bits - 1))) as u64,
                BinOp::Shr => a >> (b & (bits - 1)),
                BinOp::Div | BinOp::Rem if b == 0 => return Err((span, " (it divides by zero)".into())),
                BinOp::Div if t.signed() => sa.wrapping_div(sb) as u64,
                BinOp::Rem if t.signed() => sa.wrapping_rem(sb) as u64,
                BinOp::Div => a / b,
                BinOp::Rem => a % b,
                BinOp::Eq => return cmp(a == b),
                BinOp::Ne => return cmp(a != b),
                BinOp::Lt => return cmp(if t.signed() { sa < sb } else { a < b }),
                BinOp::Le => return cmp(if t.signed() { sa <= sb } else { a <= b }),
                BinOp::Gt => return cmp(if t.signed() { sa > sb } else { a > b }),
                BinOp::Ge => return cmp(if t.signed() { sa >= sb } else { a >= b }),
                BinOp::LogAnd | BinOp::LogOr => return Err((span, String::new())),
            };
            mk(H::Int(norm(v, t)))
        }
        // A `let` constant (evaluated when it was named).
        H::Global(k) => g.constant(k, span),
        // Milestone I (the core review's NIT 5): not worked out before the
        // `impl`s' values are checked; Rust allows a concrete type's.
        H::AssocConst(..) => Err((span, " (a trait's associated constant isn't one here; an inherent constant, `impl P { let A: i64 = 3; }`, is)".into())),
        H::Len(x) => {
            let n = match &x.ty {
                Type::Array(_, n) => Some(*n),
                _ => None,
            };
            let x = fold_const(*x, g)?;
            match (&x.kind, n) {
                (_, Some(n)) => mk(H::Int(n)),
                (H::Str(b), None) => mk(H::Int(b.len() as u64)),
                _ => Err((span, String::new())),
            }
        }
        H::Field(x, i) => match fold_const(*x, g)?.kind {
            H::StructLit(fs) => fs.into_iter().find(|(k, _)| *k == i).map(|(_, v)| v).ok_or((span, String::new())),
            _ => Err((span, String::new())),
        },
        H::Index(b, i) => {
            let signed = i.ty.int().is_some_and(IntTy::signed);
            let (b, i) = (fold_const(*b, g)?, fold_const(*i, g)?);
            let H::Int(raw) = i.kind else { return Err((span, String::new())) };
            // A negative index is out of bounds.
            let at = if signed && (raw as i64) < 0 { u64::MAX } else { raw };
            let (len, item) = match b.kind {
                H::ArrayLit(xs) => (xs.len() as u64, xs.into_iter().nth(at as usize)),
                H::ArrayRepeat(x, n) => (n, (at < n).then_some(*x)),
                H::Str(bytes) => (bytes.len() as u64, bytes.get(at as usize).map(|&c| hir::Expr { kind: H::Int(c as u64), ty: ty.clone(), span })),
                _ => return Err((span, String::new())),
            };
            match item {
                Some(x) if at < len => Ok(hir::Expr { span, ..x }),
                _ => {
                    let shown = if signed { (raw as i64).to_string() } else { raw.to_string() };
                    Err((span, format!(" (index out of bounds: the len is {len} but the index is {shown})")))
                }
            }
        }
        _ => Err((span, String::new())),
    }
}

/// `x as T` for an integer type T (milestone N): Rust's `as`, toward
/// zero, saturating at T's limits, NaN to 0; the bit pattern for T.
pub fn f64_to_int(x: f64, t: IntTy) -> u64 {
    match t {
        IntTy::I8 => x as i8 as i64 as u64,
        IntTy::I16 => x as i16 as i64 as u64,
        IntTy::I32 => x as i32 as i64 as u64,
        IntTy::I64 => x as i64 as u64,
        IntTy::U8 => x as u8 as u64,
        IntTy::U16 => x as u16 as u64,
        IntTy::U32 => x as u32 as u64,
        IntTy::U64 => x as u64,
    }
}

/// `a op b` on two f64 constants (milestone N): IEEE arithmetic (Rust's,
/// so `%` is C's fmod), a NaN result as `f64.NAN` whatever the host makes
/// (x86 gives a NaN with the sign set); None for an operator f64 hasn't.
fn fold_f64(op: BinOp, a: f64, b: f64) -> Option<H> {
    let v = match op {
        BinOp::Add => a + b,
        BinOp::Sub => a - b,
        BinOp::Mul => a * b,
        BinOp::Div => a / b,
        BinOp::Rem => a % b,
        BinOp::Eq => return Some(H::Bool(a == b)),
        BinOp::Ne => return Some(H::Bool(a != b)),
        BinOp::Lt => return Some(H::Bool(a < b)),
        BinOp::Le => return Some(H::Bool(a <= b)),
        BinOp::Gt => return Some(H::Bool(a > b)),
        BinOp::Ge => return Some(H::Bool(a >= b)),
        _ => return None,
    };
    Some(H::Float(if v.is_nan() { f64::NAN.to_bits() } else { v.to_bits() }))
}

/// A block's closing brace.
fn block_end(b: &ast::Block) -> Span {
    Span { lo: b.span.hi.saturating_sub(1).max(b.span.lo), hi: b.span.hi }
}

/// The function the C entry runs for `fn main() -> Result<(), E>`
/// (milestone S), `main$`:
///
/// ```text
/// match main() {
///     Ok(()) => 0,
///     Err(e) => { os.eprint("error: ", TEXT, "\n"); free(e); 1 }
/// }
/// ```
///
/// TEXT is `e.message()` for an os.Error, else `e` (a C-like enum prints
/// its variant's name); `free(e)` only for a String. Ordinary code, so it
/// is checked, and lowered, as any other.
fn main_wrapper(g: &Globals, main: &hir::Func, main_id: usize, how: hir::MainErr) -> hir::Func {
    let span = main.span;
    let ex = |kind, ty| hir::Expr { kind, ty, span };
    let rty = main.ret.clone();
    let eid = rty.enum_id().expect("main returns a Result");
    let ety = g.enums[eid].variants[1].fields[0].clone();
    let e: LocalId = 0;
    let locals = vec![hir::Local { name: "error$".into(), ty: ety.clone(), span, param: false }];
    let text = match how {
        hir::MainErr::Errno => {
            let Type::Struct(sid) = ety else { unreachable!("os.Error is a struct") };
            let mid = g.methods[&(Owner::Struct(sid), "message".to_string())];
            let recv = ex(H::AddrOf(Box::new(ex(H::Local(e), ety.clone()))), Type::Ptr(Box::new(ety.clone()), View::Const));
            ex(H::Call(mid, Vec::new(), vec![recv], hir::CallId::NONE), Type::Str)
        }
        _ => ex(H::Local(e), ety.clone()),
    };
    let print = ex(H::Print(vec![ex(H::Str(b"error: ".to_vec()), Type::Str), text, ex(H::Str(b"\n".to_vec()), Type::Str)], hir::PrintTo::Err), Type::Unit);
    let mut stmts = vec![hir::Stmt::Expr(print)];
    if how == hir::MainErr::Value && ety.is_owner() {
        stmts.push(hir::Stmt::Expr(ex(H::Free(Box::new(ex(H::Local(e), ety.clone()))), Type::Unit)));
    }
    let i32t = Type::Int(IntTy::I32);
    let err_body = ex(H::Block(hir::Block { stmts, tail: Some(Box::new(ex(H::Int(1), i32t.clone()))), ty: i32t.clone(), end: Default::default(), drops: Vec::new() }), i32t.clone());
    let arms = vec![
        hir::Arm { pats: vec![hir::Pat::Variant(0, vec![hir::Pat::Wild])], guard: None, body: ex(H::Int(0), i32t.clone()), drops: Vec::new(), rest: hir::Plan::None },
        hir::Arm { pats: vec![hir::Pat::Variant(1, vec![hir::Pat::Bind(e, hir::BindMode::Value)])], guard: None, body: err_body, drops: Vec::new(), rest: hir::Plan::None },
    ];
    let m = ex(H::Match(Box::new(ex(H::Call(main_id, Vec::new(), Vec::new(), hir::CallId::NONE), rty)), arms), i32t.clone());
    hir::Func {
        name: "main$".into(),
        params: Vec::new(),
        ret: i32t.clone(),
        locals,
        body: hir::Block { stmts: Vec::new(), tail: Some(Box::new(m)), ty: i32t, end: Default::default(), drops: Vec::new() },
        span,
        end: main.end,
        abi: ast::FnAbi::Kl,
        variadic: false,
        tparams: Vec::new(),
        impl_tparams: 0,
        inst: None,
        sym: None,
        trait_decl: None,
        param_drops: Vec::new(), regions: None,
    }
}

/// A `test fn` called, or used as a value (milestone P).
#[track_caller]
/// The error for function `sig`, named `n`, used as a value at `span`
/// when it can only be called: an `unsafe fn`, an intrinsic or a C
/// function. (Also for one given its type arguments, `u.<i64>`, KF3.)
pub(crate) fn only_called(sig: &crate::names::FnSig, n: &str, span: Span) -> Option<Diag> {
    if sig.unsafe_ {
        return Some(
            Diag::error(span, format!("`{n}` is an `unsafe fn`: it can only be called, in `unsafe` code, not used as a function value"))
                .note(Some(sig.span), "it is declared here")
                .note(None, "a call of a function value needs no `unsafe`, so it would call `{n}` unchecked".replace("{n}", n))
                .help(format!("wrap the call in a Kl function that ensures what `{n}` needs, and use that")),
        );
    }
    if sig.abi == ast::FnAbi::Intrinsic {
        return Some(
            Diag::error(span, format!("`{n}` is an intrinsic: klc makes each call's code, so it can only be called, not used as a function value"))
                .help(format!("wrap it in a Kl function that calls `{n}`, and use that")),
        );
    }
    if sig.is_extern() {
        return Some(
            Diag::error(span, format!("`{n}` is a C function (`extern fn`): it can only be called, not used as a function value"))
                .note(Some(sig.span), "it is declared here")
                .note(None, "a Kl function value is called with Kl's calling convention, which C functions don't follow")
                .help(format!("wrap it in a Kl function that calls `{n}`, and use that")),
        );
    }
    None
}

fn test_called(name: &str, span: Span, decl: Span) -> Diag {
    Diag::error(span, format!("`{name}` is a `test fn`: only `klc test` runs it"))
        .note(Some(decl), "it is declared here")
        .note(None, "a test's body is checked in every build but built only by `klc test`, so nothing else can call it")
        .help("move what the test and the program share into an ordinary function, and call that")
}

/// `test$NAME`, which `klc test` runs for `test fn NAME() -> Result<(), E>`
/// (milestone P): `match NAME() { Ok(()) => {}, Err(e) => PANIC }`, the
/// panic at the test's name: "the test returned Err(e)", e as inside a
/// value.
fn test_wrapper(g: &Globals, test: &hir::Func, id: usize) -> hir::Func {
    let span = test.span;
    let ex = |kind, ty| hir::Expr { kind, ty, span };
    let rty = test.ret.clone();
    let eid = rty.enum_id().expect("a test returns a Result");
    let ety = g.enums[eid].variants[1].fields[0].clone();
    let e: LocalId = 0;
    let locals = vec![hir::Local { name: "error$".into(), ty: ety.clone(), span, param: false }];
    let text = |s: &str| ex(H::Str(s.as_bytes().to_vec()), Type::Str);
    let values = vec![text("the test returned Err("), ex(H::Local(e), ety.clone()), text(")")];
    let fail = ex(H::Print(values, hir::PrintTo::Panic(0b010)), Type::Never);
    let arms = vec![
        hir::Arm { pats: vec![hir::Pat::Variant(0, vec![hir::Pat::Wild])], guard: None, body: ex(H::Block(hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() }), Type::Unit), drops: Vec::new(), rest: hir::Plan::None },
        hir::Arm { pats: vec![hir::Pat::Variant(1, vec![hir::Pat::Bind(e, hir::BindMode::Value)])], guard: None, body: fail, drops: Vec::new(), rest: hir::Plan::None },
    ];
    let m = ex(H::Match(Box::new(ex(H::Call(id, Vec::new(), Vec::new(), hir::CallId::NONE), rty)), arms), Type::Unit);
    hir::Func {
        name: format!("test${}", test.name),
        params: Vec::new(),
        ret: Type::Unit,
        locals,
        body: hir::Block { stmts: vec![hir::Stmt::Expr(m)], tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() },
        span,
        end: test.end,
        abi: ast::FnAbi::Kl,
        variadic: false,
        tparams: Vec::new(),
        impl_tparams: 0,
        inst: None,
        sym: None,
        trait_decl: None,
        param_drops: Vec::new(), regions: None,
    }
}

/// Is the place `p` an element (at any depth) of a tuple holding views
/// (milestone Q)?
/// Is the place `p` a field (at any depth) of a view struct reached
/// through a view of one (milestone V-b, VB55): `self.peeked`, `p.a.b`?
pub fn through_vs(p: &hir::Expr, d: &crate::types::Defs) -> bool {
    match &p.kind {
        H::Field(b, _) => matches!(&b.kind, H::Deref(x) if crate::types::viewed_struct(&x.ty, d).is_some()) || (crate::types::view_struct(&b.ty, d) && through_vs(b, d)),
        _ => false,
    }
}

/// Is the place `p` reached through a read-only view of a view struct
/// (milestone V-b, plan §37.4.5, VB49): every place reached through one,
/// by any path, is read-only?
pub fn ro_through_vs(p: &hir::Expr, d: &crate::types::Defs) -> bool {
    match &p.kind {
        // (And a read-only view of a rule 1 owner, `*const [dyn]W`, and what
        // its elements, boxes and slices reach: milestone LT-S, LTSf-6.)
        H::Deref(x) if matches!(&x.ty, Type::Ptr(t, View::Const) if crate::types::view_struct(t, d) || crate::types::lts_owner(t, d)) => true,
        H::Deref(x) if matches!(x.ty, Type::Ptr(_, View::Own)) && crate::types::lts_owner(&x.ty, d) => ro_through_vs(x, d),
        H::Deref(_) => false,
        H::Index(b, _) if crate::types::lts_owner(&b.ty, d) => ro_through_vs(b, d),
        // (And a `[]const` of writable views, which a pattern binds out of
        // an owner of them through a read-only place: its elements are
        // read-only too, LTSfu's LD304, Rust's E0596 for `&[&mut T]`.)
        H::Index(b, _) => matches!(&b.ty, Type::Slice(t, View::Const) if crate::types::held_target(t, d) || crate::types::view_writes(t, d)),
        H::Field(b, _) => ro_through_vs(b, d),
        H::Temp(x, _) | H::MoveOut(x) => ro_through_vs(x, d),
        _ => false,
    }
}

fn in_view_tuple(p: &hir::Expr, d: &crate::types::Defs) -> bool {
    match &p.kind {
        H::Field(b, _) if crate::types::is_tuple(&b.ty, d) => crate::types::view_like(&b.ty, d) || in_view_tuple(b, d),
        _ => false,
    }
}

/// A sequence of integers: what `<` compares besides integers (milestone
/// Q).
/// The struct or enum type a method's receiver of type `t` is, or points
/// to (as names.rs `owner_of`).
fn receiver_owner(t: &Type) -> Option<&Type> {
    match t {
        Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) => Some(t),
        Type::Ptr(inner, _) => match &**inner {
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) => Some(inner),
            Type::Ptr(b, View::Own) if matches!(**b, Type::Struct(_) | Type::Enum(_) | Type::Tagged(_)) => Some(b),
            _ => None,
        },
        _ => None,
    }
}

/// Where a type's name is written in `e` (`Stack` in `Stack.<i64>`).
fn type_name_span(e: &ast::Expr) -> Span {
    match &e.kind {
        A::TypeArgs(inner, _) => inner.span,
        _ => e.span,
    }
}

fn ordered_seq(t: &Type) -> bool {
    t.elem().is_some_and(|e| e.is_int())
}

const ORDER_NOTE: &str = "`<`, `<=`, `>` and `>=` compare integers, and strings, slices and arrays of integers (a str or String with a str or String, the others with one element type), in lexicographic order; `==` and `!=` compare any values";

/// What `match` (and the other forms with patterns) can match on: since
/// milestone Q also structs, tuples and strings.
fn matchable_type(t: &Type) -> bool {
    t.is_int() || matches!(t, Type::Bool | Type::Enum(_) | Type::Tagged(_) | Type::Struct(_) | Type::Str | Type::String) || t.is_flexible()
}

const MATCHABLE: &str = "match works on integers, bools, enums, structs, tuples and strings";

fn err_expr(span: Span) -> hir::Expr {
    hir::Expr { kind: H::Int(0), ty: Type::Error, span }
}

/// The array lengths written in a type.
fn array_lens<'e>(te: &'e ast::TypeExpr, out: &mut Vec<&'e ast::Expr>) {
    match &te.kind {
        ast::TypeExprKind::Name(_) | ast::TypeExprKind::Unit | ast::TypeExprKind::Never => {}
        ast::TypeExprKind::Array(n, t) => {
            out.push(n);
            array_lens(t, out);
        }
        ast::TypeExprKind::Slice(t, _) | ast::TypeExprKind::Ptr(t, _) | ast::TypeExprKind::Dyn(t) | ast::TypeExprKind::Box(t) => array_lens(t, out),
        ast::TypeExprKind::Fn(ps, r) => {
            ps.iter().for_each(|p| array_lens(p, out));
            r.iter().for_each(|r| array_lens(r, out));
        }
        ast::TypeExprKind::Generic(_, args) | ast::TypeExprKind::Tuple(args) => args.iter().for_each(|a| array_lens(a, out)),
        ast::TypeExprKind::Qualified(t, b, _) => {
            array_lens(t, out);
            b.args.iter().chain(b.bindings.iter().map(|(_, t)| t)).for_each(|a| array_lens(a, out));
        }
        ast::TypeExprKind::Object(b) => b.args.iter().chain(b.bindings.iter().map(|(_, t)| t)).for_each(|a| array_lens(a, out)),
    }
}

/// The names an array length expression uses (as far as one can: the
/// rest is rejected by `Globals::length_ok`).
fn expr_names(e: &ast::Expr, out: &mut Vec<(String, Span)>) {
    match &e.kind {
        A::Name(n) => out.push((n.clone(), e.span)),
        A::Unary(_, x) | A::Cast(x, _) | A::Field(x, _) => expr_names(x, out),
        A::Binary(_, l, r) | A::Index(l, r) | A::ArrayRepeat(l, r) => {
            expr_names(l, out);
            expr_names(r, out);
        }
        A::ArrayLit(xs) | A::Tuple(xs) => xs.iter().for_each(|x| expr_names(x, out)),
        _ => {}
    }
}

/// The largest array length: `.len` is an i64. (A big array is usually
/// rejected for its size first: types::MAX_SIZE.)
pub const MAX_LEN: u64 = i64::MAX as u64;

impl Globals {
    /// The value of the array length `e` (in `[N]T` or `[x; N]`): a
    /// constant integer expression, evaluated as a top-level initial value
    /// is (checked, then folded), from 0 to MAX_LEN. None after an error
    /// (reported).
    pub fn array_len(&self, e: &ast::Expr, diags: &mut Diags) -> Option<u64> {
        // A literal is any size (not an i64 as it would be in an
        // expression); too large is reported by the size check.
        if let Some(v) = literal_value(e) {
            if v < 0 {
                diags.error(e.span, format!("an array length can't be negative (this one is {v})"));
                return None;
            }
            return self.len_in_range(v as u64, e.span, diags);
        }
        // The lengths in struct fields and enum payloads are worked out
        // before the layouts are known, so they are computed from integers
        // only: never a struct (which could even contain this array).
        if let Err((at, why)) = if self.layouts_ready { Ok(()) } else { self.length_ok(e, &mut Vec::new()) } {
            if self.length_errors.borrow().contains(&at) {
                return None; // reported for another length that uses it
            }
            self.length_errors.borrow_mut().push(at);
            let d = Diag::error(at, format!("an array length in a struct or enum must be a constant integer expression, and {why}"))
                .note(None, "struct and enum layouts are worked out first, so such a length can use integer literals, `let` constants, C-like enum variants, `.len` of constant arrays and strings, integer operators and `as`, but no structs");
            let d = if at.lo < e.span.lo || at.hi > e.span.hi { d.note(Some(e.span), "in this array length") } else { d };
            diags.push(d);
            return None;
        }
        let errors = |d: &Diags| d.list.iter().filter(|x| !x.warning).count();
        let before = errors(diags);
        let mut c = FnChecker::new(self, diags, Type::Unit, self.opts);
        c.in_global = true;
        c.scopes.push(HashMap::new());
        let x = c.expr(e, None);
        if x.ty.contains_error() || c.poisoned || errors(c.diags) > before {
            return None;
        }
        let Type::Int(t) = x.ty else {
            let msg = format!("an array length must be an integer, found {}", self.show(&x.ty));
            diags.error(e.span, msg);
            return None;
        };
        let v = match fold_const(x, self) {
            Ok(hir::Expr { kind: H::Int(v), .. }) => v,
            Ok(_) => return None,
            Err((span, why)) => {
                diags.error(span, format!("an array length must be a constant{why}"));
                return None;
            }
        };
        if t.signed() && (v as i64) < 0 {
            diags.error(e.span, format!("an array length can't be negative (this one is {})", v as i64));
            return None;
        }
        self.len_in_range(v, e.span, diags)
    }

    /// `v` if it is a valid array length (at most MAX_LEN), else None
    /// (reported).
    fn len_in_range(&self, v: u64, span: Span, diags: &mut Diags) -> Option<u64> {
        if v > MAX_LEN {
            diags.push(
                Diag::error(span, format!("the array length {v} is too large"))
                    .note(None, format!("an array's `.len` is an i64, so the largest length is {MAX_LEN}")),
            );
            return None;
        }
        Some(v)
    }

    /// Can `e` be computed before the structs' fields are known? Err gives
    /// what can't, and why. Follows the `let` constants it uses (`seen`
    /// stops at a cycle, which `const_global` reports).
    fn length_ok(&self, e: &ast::Expr, seen: &mut Vec<usize>) -> Result<(), (Span, String)> {
        let span = e.span;
        match &e.kind {
            A::Int(_) | A::Float(_) | A::Char(_) | A::Bool(_) | A::Str(_) => Ok(()),
            A::Name(n) => match self.global_ids.get(self.key(n, span).as_ref()) {
                Some(&k) if self.globals[k].mutable => {
                    Err((span, format!("`{n}` is a `var` (only `let` constants are compile-time values)")))
                }
                Some(&k) if self.globals[k].extern_ => Err((span, format!("`{n}` is a C global (only `let` constants are compile-time values)"))),
                Some(&k) if seen.contains(&k) => Ok(()),
                Some(&k) => {
                    seen.push(k);
                    let init = self.globals[k].decl.init.clone();
                    self.length_ok(&init, seen)
                }
                None if self.func_ids.contains_key(self.key(n, span).as_ref()) => Err((span, format!("`{n}` is a function"))),
                // An unknown name: the checker reports it.
                None => Ok(()),
            },
            A::Unary(_, x) | A::Cast(x, _) => self.length_ok(x, seen),
            A::Binary(_, l, r) | A::Index(l, r) => {
                self.length_ok(l, seen)?;
                self.length_ok(r, seen)
            }
            A::ArrayLit(xs) => xs.iter().try_for_each(|x| self.length_ok(x, seen)),
            A::ArrayRepeat(x, n) => {
                self.length_ok(x, seen)?;
                self.length_ok(n, seen)
            }
            A::Field(base, f) => {
                if let A::Name(n) = &base.kind
                    && !self.global_ids.contains_key(self.key(n, base.span).as_ref())
                    && let Some(&id) = self.enum_ids.get(self.key(n, base.span).as_ref())
                {
                    if self.enums[id].tagged {
                        return Err((span, format!("`{n}.{}` is a variant of an enum whose variants hold values", f.name)));
                    }
                    return Ok(());
                }
                if f.name == "len" {
                    return self.length_ok(base, seen);
                }
                Err((span, format!("`.{}` reads a struct's field or a register", f.name)))
            }
            A::Layout(op, ..) => Err((span, format!("`{}` needs the layouts, which are being worked out", op.name()))),
            A::StructLit { .. } => Err((span, "a struct isn't one".into())),
            A::Call(..) => Err((span, "a call isn't one".into())),
            _ => Err((span, "this isn't one".into())),
        }
    }

    /// Evaluate the top-level `let` constant `k`, if it hasn't been: check
    /// its declaration and fold its initial value. Constants may use each
    /// other in any order; a cycle is reported. None after an error.
    pub fn const_global(&self, k: usize, diags: &mut Diags) -> Option<hir::Global> {
        let state = self.consts.borrow()[k].clone();
        match state {
            crate::names::ConstState::Done(gl) => return const_ok(&gl).then_some(*gl),
            crate::names::ConstState::Busy => {
                let stack = self.const_stack.borrow().clone();
                let from = stack.iter().position(|&x| x == k).unwrap_or(0);
                // The cycle, each using the next, from the one declared first.
                let mut cycle: Vec<usize> = stack[from..].to_vec();
                let first = (0..cycle.len()).min_by_key(|&i| cycle[i]).unwrap_or(0);
                cycle.rotate_left(first);
                let k = cycle.first().copied().unwrap_or(k);
                let names: Vec<String> = cycle.iter().chain([&k]).map(|&x| format!("`{}`", crate::names::shown_msg(&self.globals[x].name))).collect();
                let chain = if names.len() == 2 {
                    format!("{} uses itself", names[0])
                } else {
                    let mut c = format!("{} uses {}", names[0], names[1]);
                    for n in &names[2..] {
                        c.push_str(&format!(", which uses {n}"));
                    }
                    c
                };
                diags.push(
                    Diag::error(self.globals[k].span, format!("the constant `{}` depends on itself: {chain}", crate::names::shown_msg(&self.globals[k].name)))
                        .note(None, "a constant's value can't depend on itself, directly or through other constants"),
                );
                return None;
            }
            crate::names::ConstState::Todo => {}
        }
        self.const_deps_first(k, diags);
        if let crate::names::ConstState::Done(gl) = self.consts.borrow()[k].clone() {
            return const_ok(&gl).then_some(*gl);
        }
        self.consts.borrow_mut()[k] = crate::names::ConstState::Busy;
        self.const_stack.borrow_mut().push(k);
        if !self.layouts_ready {
            self.early_consts.borrow_mut().push(k);
        }
        let decl = self.globals[k].decl.clone();
        let written = decl.ty.as_ref().map(|t| self.resolve_type(t, diags));
        let mut c = FnChecker::new(self, diags, Type::Unit, self.opts);
        c.in_global = true;
        let gl = c.global(&decl, k, written);
        self.const_stack.borrow_mut().pop();
        self.consts.borrow_mut()[k] = crate::names::ConstState::Done(Box::new(gl.clone()));
        const_ok(&gl).then_some(gl)
    }
}

impl Globals {
    /// Evaluate the constants that constant `k` names, and those they
    /// name, leaves first, with a loop rather than recursion: a chain of
    /// thousands of constants, each using the next, then needs no deep
    /// stack. (Cycles are left to `const_global`, which reports them.)
    fn const_deps_first(&self, k: usize, diags: &mut Diags) {
        let deps = |x: usize| {
            let mut names = Vec::new();
            let d = &self.globals[x].decl;
            const_names(&d.init, &mut names);
            if let Some(t) = &d.ty {
                let mut lens = Vec::new();
                array_lens(t, &mut lens);
                lens.into_iter().for_each(|e| const_names(e, &mut names));
            }
            let todo = |&j: &usize| self.globals[j].constant() && matches!(self.consts.borrow()[j], crate::names::ConstState::Todo);
            // The names are in the constant's module.
            let at = d.name.span;
            names.into_iter().filter_map(|n| self.global_ids.get(self.key(&n, at).as_ref()).copied()).filter(todo).collect::<Vec<usize>>()
        };
        // One path for every pass under way: a constant on it is being
        // dealt with further out (a cycle, which `const_global` reports).
        if self.const_pre.borrow().contains(&k) {
            return;
        }
        let depth = self.const_pre.borrow().len();
        let mut stack = vec![(k, false)];
        while let Some((x, done)) = stack.pop() {
            if done {
                self.const_pre.borrow_mut().pop();
                if x != k {
                    self.const_global(x, diags);
                }
                continue;
            }
            let todo = matches!(self.consts.borrow()[x], crate::names::ConstState::Todo);
            if self.const_pre.borrow().contains(&x) || !todo {
                continue;
            }
            self.const_pre.borrow_mut().push(x);
            stack.push((x, true));
            for d in deps(x) {
                if !self.const_pre.borrow().contains(&d) {
                    stack.push((d, false));
                }
            }
        }
        debug_assert_eq!(self.const_pre.borrow().len(), depth);
    }
}

/// The names an initial value uses, in the forms a constant can have.
fn const_names(e: &ast::Expr, out: &mut Vec<String>) {
    let mut go = |x: &ast::Expr| const_names(x, out);
    match &e.kind {
        A::Name(n) => out.push(n.clone()),
        A::Unary(_, x) | A::Cast(x, _) | A::Field(x, _) => go(x),
        A::Binary(_, l, r) | A::Index(l, r) | A::ArrayRepeat(l, r) => {
            go(l);
            go(r);
        }
        A::ArrayLit(xs) | A::Tuple(xs) => xs.iter().for_each(go),
        A::StructLit { fields, .. } => fields.iter().for_each(|(_, x)| go(x)),
        A::Call(f, args) => {
            go(f);
            args.iter().for_each(go);
        }
        _ => {}
    }
}

/// Where top-level variable `k` is declared.
fn gl_span(g: &Globals, k: usize) -> Span {
    g.globals[k].span
}

/// Did a constant's evaluation succeed?
fn const_ok(gl: &hir::Global) -> bool {
    !gl.ty.contains_error() && !gl.init.ty.contains_error()
}

impl FnChecker<'_> {
    fn show(&self, t: &Type) -> String {
        self.g.show(t).to_string()
    }

    #[track_caller]
    fn error(&mut self, span: Span, msg: impl Into<String>) {
        self.diags.error(span, msg);
    }

    /// G2a at a literal of a type LT2u marked (`lt2u::literal_formable`):
    /// its fields as concrete code could declare them.
    fn literal_formable(&mut self, t: &Type, span: Span) {
        if let Some(why) = crate::lt2u::literal_formable(t, &self.g.defs()) {
            let shown = self.show(t);
            self.diags.push(Diag::error(span, why).note(None, format!("`{shown}` is given a plain view here: its fields are judged as if you had declared them for it, as in an instance of a template (G2a, plan §38.37.16)")));
        }
    }

    // ---- scopes --------------------------------------------------------

    /// Report a type too big to be a value (types::MAX_SIZE).
    fn check_size(&mut self, ty: &Type, span: Span) -> bool {
        // Before the layouts are final a struct may still contain itself
        // (then its size is infinite): check.rs checks the constants
        // evaluated so early afterwards.
        if !self.g.layouts_ready {
            return true;
        }
        let (size, _) = crate::types::size_align(ty, &self.g.defs());
        if size > crate::types::MAX_SIZE {
            let msg = format!("type {} is too large ({} bytes; the limit is 1 TiB)", self.show(ty), size);
            self.error(span, msg);
            return false;
        }
        true
    }

    /// Resolve a written type in a function: as names.rs does, but an
    /// array length may not use a local variable.
    fn resolve_type(&mut self, te: &ast::TypeExpr) -> Type {
        let mut lens = Vec::new();
        array_lens(te, &mut lens);
        if !lens.iter().all(|e| self.local_free(e)) {
            return Type::Error;
        }
        // In a generic function, its type parameters (milestone U).
        let sc = crate::names::Scope { params: &self.tparams, self_ty: self.self_ty.as_ref(), behind_ptr: false };
        self.g.resolve_in(te, sc, self.diags)
    }

    /// Does an array length use no local variable? (Reported if it does:
    /// the constant evaluator would see a top-level name instead.)
    fn local_free(&mut self, e: &ast::Expr) -> bool {
        let mut names = Vec::new();
        expr_names(e, &mut names);
        for (n, span) in names {
            if let Some(id) = self.lookup(&n) {
                let decl = self.local_info[id].span;
                self.diags.push(
                    Diag::error(span, format!("an array length must be a constant, and `{n}` is a local variable"))
                        .note(Some(decl), format!("`{n}` is declared here"))
                        .note(None, "an array's length is fixed when the program is compiled; for a length known only when it runs, use `alloc([]T, n)` or a `[dyn]T`"),
                );
                return false;
            }
        }
        true
    }

    fn module_note(&self, n: &str, span: Span, what: &str) -> Option<Diag> {
        self.g.module_note(n, span, what)
    }

    fn declare(&mut self, name: &str, ty: Type, mutable: bool, span: Span) -> LocalId {
        let ty = if self.check_size(&ty, span) { ty } else { Type::Error };
        if name == "self" && !self.in_params {
            self.diags.push(
                Diag::error(span, "`self` can't name a variable: it is a method's receiver")
                    .help("pick another name (`me`, `this`, or what it is)"),
            );
        }
        if name == "Self" {
            self.diags.push(Diag::error(span, "`Self` can't name a variable: it names the type of an `impl` block").help("pick another name"));
        }
        if let Some(b) = crate::names::builtin_variant(name) {
            self.diags.push(Diag::error(span, format!("`{name}` can't name a variable: it is a variant of the built-in `{}`, written bare", b.name())).help("pick another name"));
        }
        if let Some((_, at)) = self.g.mods.used(self.g.mods.at(span.lo), name).filter(|_| !self.in_extern) {
            self.diags.push(
                Diag::error(span, format!("`{name}` is the name of a module this file uses, so it can't name a local variable"))
                    .note(Some(at), format!("`use {name};` brings it in here"))
                    .note(None, format!("`{name}.x` must mean one thing: an item of module `{name}`"))
                    .help("rename the variable"),
            );
        }
        let id = self.locals.len();
        self.locals.push(hir::Local { name: name.to_string(), ty, span, param: false });
        self.local_info.push(LocalInfo { mutable, span, kind: LocalKind::Let, static_str: false });
        self.scopes.last_mut().unwrap().insert(name.to_string(), id);
        if !name.contains('.') {
            let end = self.block_spans.last().map_or(span.hi, |b| b.hi);
            crate::ide::local(name, &self.locals[id].ty, span, mutable, Span { lo: span.lo, hi: end });
        }
        id
    }

    /// The keyword `word` just before position `pos` (white space between),
    /// if it is there as a word: quick fixes (milestone L).
    fn word_before(&self, pos: u32, word: &str) -> Option<Span> {
        self.g.word_before(pos, word)
    }

    fn lookup(&self, name: &str) -> Option<LocalId> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    /// The names of values code at `at` sees, sorted: its locals, the
    /// top-level variables and functions of its module (and those brought
    /// in), the built-in functions and the modules it uses. For "did you
    /// mean" (milestone L).
    /// `before_dot`: the name is followed by `.` (it may be a module, a type
    /// or a device); else a value is needed (no built-in function, module,
    /// `extern` or `unsafe` fn). In a constant's value, only constants.
    fn value_names(&self, at: Span, before_dot: bool) -> (Vec<String>, std::rc::Rc<Vec<String>>) {
        let m = self.g.mods.at(at.lo);
        let mut local: Vec<String> = Vec::new();
        if !self.in_global {
            local.extend(self.scopes.iter().flat_map(|s| s.keys().cloned()));
        }
        if before_dot {
            if let Some(md) = self.g.mods.list.get(m) {
                local.extend(md.uses.iter().map(|(n, _, _)| n.clone()));
            }
            local.extend(self.g.item_names(m, "types").iter().cloned());
            local.extend(self.g.devices.iter().map(|d| d.name.clone()));
        }
        local.retain(|n| !n.contains('.'));
        local.sort();
        local.dedup();
        (local, self.g.item_names(m, if self.in_global { "consts" } else { "values" }))
    }

    // ---- functions, blocks, statements --------------------------------

    fn func(&mut self, f: &ast::FnDecl, id: usize) -> hir::Func {
        let sig = &self.g.funcs[id];
        // A generic function's scope (milestone U).
        self.tparams = sig.generics.clone();
        self.self_ty = self.g.impl_self(id);
        self.scopes.push(HashMap::new());
        let mark = crate::ide::mark();
        let mut params = Vec::new();
        self.in_extern = matches!(f.abi, ast::FnAbi::Extern(_));
        for (p, ty) in f.params.iter().zip(sig.params.clone()) {
            if self.scopes[0].contains_key(&p.name.name) {
                self.error(p.name.span, format!("parameter `{}` is declared twice", p.name.name));
            }
            // (`self` as a parameter is the parser's to judge.)
            self.in_params = true;
            let id = self.declare(&p.name.name, ty, false, p.name.span);
            self.in_params = false;
            self.local_info[id].kind = LocalKind::Param;
            self.locals[id].param = true;
            params.push(id);
        }
        crate::ide::rescope(mark, f.body.span, "param");
        crate::ide::use_(f.name.span, crate::ide::Def::Func(id));
        if matches!(f.abi, ast::FnAbi::Extern(_) | ast::FnAbi::Intrinsic) {
            // A C function or an intrinsic: its parameters are names only.
            self.scopes.pop();
            let body = hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() };
            return hir::Func { name: f.name.name.clone(), params, ret: self.ret.clone(), locals: std::mem::take(&mut self.locals), body, span: f.name.span, end: f.body.span, abi: f.abi, variadic: f.variadic.is_some(), tparams: Vec::new(), impl_tparams: 0, inst: None, sym: None, trait_decl: None, param_drops: Vec::new(), regions: None };
        }
        self.fn_name = Some(crate::names::shown_msg(&f.name.name));
        self.recv = f.method.as_ref().and_then(|m| m.recv.map(|(r, _)| r));
        self.func_id = Some(id);
        // (Milestone LT2x, X2: a branch of the body's value is coerced for
        // its result.)
        self.outer_pos = self.boxed_view_ok(&Dest::Return);
        self.closure_base = f.name.name.clone();
        // Where the body's first statement starts (milestone J: the fix
        // `var f = f;` for a parameter called as `FnMut` goes there).
        self.own_where = match f.method.as_ref().and_then(|m| m.trait_.as_ref()) {
            Some(ast::TraitPart::Impl { .. }) => None,
            _ => Some((f.body.span.lo, f.wheres.iter().map(|w| (w.ty.span, w.span)).collect())),
        };
        self.body_first = match (f.body.stmts.first(), &f.body.tail) {
            (Some(st), _) => self.stmt_lo(st).map(|lo| (f.body.span.lo, lo)),
            (None, Some(t)) => Some((f.body.span.lo, t.span.lo)),
            _ => None,
        };
        // An `unsafe fn`'s body is `unsafe` code (no warning if it does
        // nothing that needs it, as in Rust).
        if f.unsafe_.is_some() {
            self.unsafe_depth = 1;
        }
        let ret = self.ret.clone();
        if ret == Type::Never {
            // `-> !` (milestone S): the body must never complete.
            let body = self.block(&f.body, None);
            if !matches!(body.ty, Type::Never | Type::Error) {
                let end = Span { lo: f.body.span.hi - 1, hi: f.body.span.hi };
                self.diags.push(
                    Diag::error(end, format!("function `{}` is declared `-> !`, but its body can reach its end", crate::names::shown_msg(&f.name.name)))
                        .note(Some(f.name.span), "the function is declared here")
                        .note(None, "a `-> !` function never returns: its body must end in a call of another `-> !` function (`os.exit`), a `panic`, or a `loop` without `break`"),
                );
            }
            self.scopes.pop();
            return hir::Func { name: f.name.name.clone(), params, ret, locals: std::mem::take(&mut self.locals), body, span: f.name.span, end: block_end(&f.body), abi: f.abi, variadic: false, tparams: Vec::new(), impl_tparams: 0, inst: None, sym: None, trait_decl: None, param_drops: Vec::new(), regions: None };
        }
        let mut body = self.block(&f.body, Some(&ret));
        if lendable(&body.ty, &ret) {
            body = self.lend_block(body, &ret, &Dest::Return);
        }
        // A trait object returned (milestone Y): the tail converts.
        if matches!(ret, Type::DynPtr(..)) && body.ty != ret && !body.ty.is_flexible() {
            body = self.dyn_block(body, &ret, f.body.span, &Dest::Return);
        }
        if !self.compatible(&body.ty, &ret) {
            match (&f.body.tail, &body.tail) {
                (Some(t), Some(x)) => self.mismatch_value(t.span, &ret, &x.clone(), &Dest::Return),
                (Some(t), None) => self.mismatch(t.span, &ret, &body.ty),
                (None, _) if body.ty == Type::Unit => {
                    let end = Span { lo: f.body.span.hi - 1, hi: f.body.span.hi };
                    self.diags.push(
                        Diag::error(end, format!("function `{}` must return {}, but its body can end without a value", crate::names::shown_msg(&f.name.name), self.show(&ret)))
                            .note(Some(f.name.span), "the function is declared here"),
                    );
                }
                (None, _) => self.mismatch(f.body.span, &ret, &body.ty),
            }
        }
        self.scopes.pop();
        hir::Func {
            name: f.name.name.clone(),
            params,
            ret,
            locals: std::mem::take(&mut self.locals),
            body,
            span: f.name.span,
            end: block_end(&f.body),
            abi: f.abi,
            variadic: false,
            tparams: Vec::new(),
            impl_tparams: 0,
            inst: None,
            sym: None,
            trait_decl: None,
            param_drops: Vec::new(), regions: None,
        }
    }

    /// A handler's body: a function without parameters returning nothing.
    fn handler_body(&mut self, body: &ast::Block, name: &str, span: Span) -> hir::Func {
        self.scopes.push(HashMap::new());
        self.closure_base = name.to_string();
        let b = self.block(body, Some(&Type::Unit));
        if !matches!(b.ty, Type::Unit | Type::Never | Type::Error) {
            let at = body.tail.as_ref().map_or(body.span, |t| t.span);
            let msg = format!("a handler's body can't produce a value (found {}); add `;`", self.show(&b.ty));
            self.error(at, msg);
        }
        self.scopes.pop();
        hir::Func { name: name.to_string(), params: Vec::new(), ret: Type::Unit, locals: std::mem::take(&mut self.locals), body: b, span, end: block_end(body), abi: ast::FnAbi::Kl, variadic: false, tparams: Vec::new(), impl_tparams: 0, inst: None, sym: None, trait_decl: None, param_drops: Vec::new(), regions: None }
    }

    /// A top-level variable: its type (`written`, or its initial value's),
    /// and its initial value, which must be a constant (folded here).
    fn global(&mut self, v: &ast::GlobalDecl, id: usize, written: Option<Type>) -> hir::Global {
        let errors = |d: &Diags| d.list.iter().filter(|x| !x.warning).count();
        let before = errors(self.diags);
        self.scopes.push(HashMap::new());
        self.closure_base = v.name.name.clone();
        let (init, ty) = match &written {
            Some(t) => {
                let t = t.clone();
                (self.expr_into(&v.init, &t, &Dest::Var(v.name.name.clone(), VarAt::Global)), t)
            }
            None => {
                let x = self.expr(&v.init, None);
                let t = match &x.ty {
                    Type::Unit | Type::Never => {
                        self.error(v.init.span, "this expression has no value to give the variable");
                        Type::Error
                    }
                    t => t.clone(),
                };
                (x, t)
            }
        };
        self.scopes.pop();
        let ty = if self.check_size(&ty, v.name.span) { ty } else { Type::Error };
        let ty = if self.g.no_view_in(&ty, v.name.span, &format!("the top-level variable `{}`", v.name.name), self.diags) { ty } else { Type::Error };
        let init = if init.ty.contains_error() || ty.contains_error() {
            init
        } else if errors(self.diags) > before || self.poisoned {
            // Reported inside (a `var` used, say): no second message.
            err_expr(v.init.span)
        } else {
            match fold_const(init, self.g) {
                Ok(x) => x,
                Err((span, why)) => {
                    self.diags.push(
                        Diag::error(span, format!("a top-level variable's initial value must be a constant{why}"))
                            .note(None, "constants are literals, `null`, `[]`, enum variants without values (C-like ones, `None`), function names, top-level `let` constants, integer arithmetic and casts of them, and arrays and structs of them"),
                    );
                    err_expr(v.init.span)
                }
            }
        };
        let sig = &self.g.globals[id];
        // A zero-filled section can't hold a non-zero start (milestone H
        // review; clang's "SHT_NOBITS section cannot have non-zero
        // initializers" otherwise).
        if let Some(sec) = sig.attrs.section.as_deref().filter(|s| crate::attrs::nobits_section(s)) {
            if !init.ty.contains_error() && !const_is_zero(&init, self.g) {
                self.diags.push(
                    Diag::error(v.init.span, format!("a variable in the section `{sec}` must start as zero"))
                        .note(None, format!("`{sec}` takes no space in the program file: the loader fills it with zeroes"))
                        .help("start it at zero and set it in `main`, or give it another section"),
                );
            }
        }
        if sig.shared && !shareable(&ty) && !ty.contains_error() {
            self.diags.push(
                Diag::error(v.name.span, format!("a `shared` variable can't have type {}", self.show(&ty)))
                    .note(None, "`shared` variables are integers, f64, bools, C-like enums, or fixed arrays of them: values that one volatile access reads or writes whole"),
            );
        }
        hir::Global { name: sig.name.clone(), ty, mutable: sig.mutable, shared: sig.shared, init, span: sig.span, section: sig.attrs.section.clone(), align: sig.attrs.align, extern_: false }
    }

    /// `size_of(T)`, `align_of(T)` or `offset_of(T, field)` (milestone
    /// H): the layout klc gives T on every target (the same as C's for a
    /// struct that crosses to C), as an integer constant that takes the
    /// expected integer type, as a literal does (else i64).
    fn layout(&mut self, op: ast::LayoutOp, te: &ast::TypeExpr, field: Option<&ast::Ident>, expected: Option<&Type>, span: Span) -> hir::Expr {
        // The name, for the language server's hover.
        crate::ide::use_(Span { lo: span.lo, hi: span.lo + op.name().len() as u32 }, crate::ide::Def::Builtin(op.name()));
        let t = self.resolve_type(te);
        if t.contains_error() {
            return err_expr(span);
        }
        if t == Type::Never {
            self.error(te.span, format!("`!` has no values, so no `{}`", op.name()));
            return err_expr(span);
        }
        let d = self.g.defs();
        let it = expected.and_then(|t| t.int()).unwrap_or(IntTy::I64);
        // Of a type holding a type parameter (milestone U): each instance's
        // own constant, its range checked there (D25).
        if crate::types::has_param(&t, &d) {
            let k = match (op, &t, field) {
                (ast::LayoutOp::OffsetOf, Type::Struct(sid), Some(f)) => match self.g.structs[*sid].fields.iter().position(|(n, _)| *n == f.name) {
                    Some(k) => {
                        // For the editor: hover and definition on the field,
                        // the template's (an instance's isn't declared).
                        if !self.g.structs[*sid].tuple {
                            let tmpl = self.g.structs[*sid].inst.as_ref().map_or(*sid, |(tm, _)| *tm);
                            crate::ide::use_(f.span, crate::ide::Def::Field(tmpl, k));
                        }
                        Some(k)
                    }
                    None => {
                        self.diags.push(Diag::error(f.span, format!("struct `{}` has no field `{}`", self.g.structs[*sid].name, f.name)));
                        return err_expr(span);
                    }
                },
                (ast::LayoutOp::OffsetOf, _, _) => {
                    self.diags.push(Diag::error(te.span, format!("`offset_of` takes a struct or a tuple, not {}", self.show(&t))));
                    return err_expr(span);
                }
                _ => None,
            };
            return hir::Expr { kind: H::LayoutOf(op, t, k), ty: Type::Int(it), span };
        }
        let (size, align) = crate::types::size_align(&t, &d);
        if size > crate::types::MAX_SIZE {
            self.error(te.span, format!("{} is too large ({size} bytes; the limit is 1 TiB)", self.show(&t)));
            return err_expr(span);
        }
        let v = match op {
            ast::LayoutOp::SizeOf => size,
            ast::LayoutOp::AlignOf => align,
            ast::LayoutOp::OffsetOf => {
                let f = field.expect("the parser requires a field");
                let Type::Struct(sid) = t else {
                    self.diags.push(
                        Diag::error(te.span, format!("`offset_of` takes a struct or a tuple, not {}", self.show(&t)))
                            .note(None, "`offset_of(T, field)` gives the field's offset in bytes from the start of a T"),
                    );
                    return err_expr(span);
                };
                let def = &self.g.structs[sid];
                let Some(k) = def.fields.iter().position(|(n, _)| *n == f.name) else {
                    let names: Vec<&str> = def.fields.iter().map(|(n, _)| n.as_str()).collect();
                    let what = if def.tuple { format!("the tuple {} has no element {}", def.name, f.name) } else { format!("struct `{}` has no field `{}`", def.name, f.name) };
                    let d = Diag::error(f.span, what);
                    let d = if def.tuple { d } else { d.note(None, format!("its fields are: {}", names.join(", "))).did_you_mean(&f.name, f.span, names.iter().copied()) };
                    self.diags.push(d);
                    return err_expr(span);
                };
                if !def.tuple {
                    crate::ide::use_(f.span, crate::ide::Def::Field(sid, k));
                }
                // A bitfield has no offset in bytes (milestone Q2), as C's
                // `offsetof` refuses one.
                if def.bit_width(k).is_some() {
                    self.diags.push(
                        Diag::error(f.span, format!("`{}.{}` is a bitfield, which has no offset in bytes", def.name, f.name))
                            .note(None, "a bitfield is some of the bits of a byte or more; C's `offsetof` refuses one too"),
                    );
                    return err_expr(span);
                }
                crate::types::field_offsets(def, &d)[k]
            }
        };
        self.int_literal(v as i128, it, span)
    }

    /// Can a value of type `found` be used where `want` is expected? The
    /// same type, `*T` for `*const T` and `[]T` for `[]const T` (check.rs
    /// `coerces`), or after an error.
    fn compatible(&self, found: &Type, want: &Type) -> bool {
        coerces(found, want) || found.is_flexible() || want.contains_error() || found.contains_error()
    }

    #[track_caller]
    fn mismatch(&mut self, span: Span, want: &Type, found: &Type) {
        let msg = format!("mismatched types: expected {}, found {}", self.show(want), self.show(found));
        let d = Diag::error(span, msg);
        // `[]*T` for `[]*const T`: only the outermost view converts.
        let d = if found.is_raw() && want.is_view() && found.erase_const() == want.erase_const() {
            d.note(None, format!("a raw pointer becomes a view only by `as`, in `unsafe` code: `unsafe {{ p as {} }}`", self.show(want)))
        } else if want.is_owner() && (found.is_view() || found.is_raw()) && found.erase_const() == want.erase_const() {
            d.note(None, "a view (or raw pointer) can't become an owner: a `box` comes from `alloc`, or is moved from another box; to refer to something owned elsewhere, keep an index, or use a `*raw T` in `unsafe` code")
        } else if let (Type::Fn(..), true) = (want, found.erase_const() == want.erase_const()) {
            d.note(None, "function types must match exactly, `const` included: a function whose parameter is a `[]T` or `*T` may write through it")
        } else if found.erase_const() == want.erase_const() && !const_for_mut(found, want) && outer_view(found) == outer_view(want) {
            d.note(None, "only the outermost `*` or `[]` converts to `const` (a `*T` is a `*const T`, but a `[]*T` isn't a `[]*const T`); the `const`s inside must match")
        } else {
            d
        };
        let d = self.two_closures(d, want, found);
        let d = self.dyn_mismatch(d, span, want, found);
        self.diags.push(d);
    }

    /// Two closures' types where one type is wanted (milestone J, plan
    /// §30.4.1): the note that they differ, and the help when neither
    /// captures anything.
    pub(super) fn two_closures(&self, d: Diag, a: &Type, b: &Type) -> Diag {
        let defs = self.g.defs();
        let (Some((_, pa, ra)), Some((_, pb, rb))) = (crate::types::closure_sig(a, &defs), crate::types::closure_sig(b, &defs)) else { return d };
        let d = d.note(None, "no two closures have the same type, even when they look alike: each closure expression has its own");
        let empty = |t: &Type| matches!(t, Type::Struct(id) if self.g.structs[*id].fields.is_empty());
        if pa == pb && ra == rb && empty(a) && empty(b) {
            let f = Type::Fn(pa, Box::new(ra));
            d.help(format!("give it {} type: neither captures anything", crate::names::a_code(&self.show(&f))))
        } else {
            d
        }
    }

    /// Check `e` against a required type.
    fn expr_as(&mut self, e: &ast::Expr, want: &Type) -> hir::Expr {
        self.expr_into(e, want, &Dest::Other)
    }

    /// Check `e` against a required type, where the value goes to `dest`
    /// (for the message when a read-only view is given for a writable one).
    fn expr_into(&mut self, e: &ast::Expr, want: &Type, dest: &Dest) -> hir::Expr {
        // (Milestone LT2x, X2: an `if`'s or `match`'s branches coerced inside
        // `e` take this destination's position.)
        let pos = self.boxed_view_ok(dest);
        let saved = std::mem::replace(&mut self.outer_pos, pos);
        let x = self.expr(e, Some(want));
        self.outer_pos = saved;
        self.fit(x, want, e.span, dest)
    }

    /// Fit the checked value `x` (written at `span`) to the type `want`
    /// (milestone U split it from `expr_into`: a generic call's arguments
    /// are checked before their parameters' types are known).
    fn fit(&mut self, mut x: hir::Expr, want: &Type, span: Span, dest: &Dest) -> hir::Expr {
        if lendable(&x.ty, want) {
            return self.lend(x, want, dest);
        }
        // A trait object where one is expected (milestone Y, plan §36.4).
        if matches!(want, Type::DynPtr(..)) && x.ty != *want && !x.ty.is_flexible() && !coerces(&x.ty, want) {
            match self.to_dyn(x, want, span, dest) {
                Ok(v) => return v,
                Err(v) => x = v,
            }
        }
        if !self.compatible(&x.ty, want) {
            self.mismatch_value(span, want, &x, dest);
        } else if x.ty != *want && x.ty.is_view() && want.is_view() {
            // A writable view used as a read-only one is a read-only view
            // (what the borrow checker sees; the code is the same).
            x.ty = want.clone();
        }
        x
    }

    /// An owner `x` used where a view of what it holds (`want`) is
    /// expected: an implicit borrow, `box T` as `*T` or `*const T`, `box
    /// []T` or `[dyn]T` as `[]T` or `[]const T`, String as `str`. A value
    /// that comes from an `if`, `match` or block is lent where each branch
    /// produces it. A writable view needs a writable owner.
    fn lend(&mut self, x: hir::Expr, want: &Type, dest: &Dest) -> hir::Expr {
        let span = x.span;
        match x.kind {
            H::Block(b) if b.tail.is_some() => {
                let b = self.lend_block(b, want, dest);
                let ty = b.ty.clone();
                hir::Expr { kind: H::Block(b), ty, span }
            }
            H::If(c, then, Some(els)) => {
                let then = self.lend_block(then, want, dest);
                let els = if els.ty == Type::Never { els } else { Box::new(self.lend(*els, want, dest)) };
                hir::Expr { kind: H::If(c, then, Some(els)), ty: want.clone(), span }
            }
            H::Match(sc, arms) => {
                let arms = arms
                    .into_iter()
                    .map(|a| {
                        let body = if a.body.ty == Type::Never { a.body } else { self.lend(a.body, want, dest) };
                        hir::Arm { body, ..a }
                    })
                    .collect();
                hir::Expr { kind: H::Match(sc, arms), ty: want.clone(), span }
            }
            kind => {
                let x = hir::Expr { kind, ..x };
                let writable = matches!(self.place_access(&x), Access::Write);
                let view = if writable { View::Mut } else { View::Const };
                let ty = match (&x.ty, want) {
                    (Type::String, Type::Slice(..)) => Type::Slice(Box::new(Type::Int(IntTy::U8)), View::Const),
                    (Type::String, _) => Type::Str,
                    (Type::Ptr(t, _), _) => Type::Ptr(t.clone(), view),
                    (Type::DynPtr(dt, _), _) => Type::DynPtr(dt.clone(), view),
                    (Type::Slice(t, _) | Type::Dyn(t), _) => Type::Slice(t.clone(), view),
                    _ => want.clone(),
                };
                let v = if x.ty.is_growable() {
                    hir::Expr { kind: H::Slice(Box::new(x), None, None, false), ty, span }
                } else {
                    hir::Expr { kind: H::Retype(Box::new(x)), ty, span }
                };
                if !self.compatible(&v.ty, want) {
                    self.mismatch_value(span, want, &v, dest);
                }
                hir::Expr { ty: want.clone(), ..v }
            }
        }
    }

    fn lend_block(&mut self, mut b: hir::Block, want: &Type, dest: &Dest) -> hir::Block {
        if b.ty == Type::Never {
            return b;
        }
        if let Some(t) = b.tail.take() {
            b.tail = Some(Box::new(self.lend(*t, want, dest)));
            b.ty = want.clone();
        }
        b
    }

    /// Report the value `x`, which doesn't fit `want`.
    #[track_caller]
    fn mismatch_value(&mut self, span: Span, want: &Type, x: &hir::Expr, dest: &Dest) {
        if !const_for_mut(&x.ty, want) {
            return self.mismatch(span, want, &x.ty);
        }
        // A read-only view where a writable one is needed: say why it is
        // read-only and what to change.
        let kind = if matches!(want, Type::Ptr(..)) { "pointer" } else { "slice" };
        let (origin, notes, fix) = self.const_origin(x, kind);
        let needs = match dest {
            Dest::Arg { func: Some(f), .. } => format!("`{f}` takes a writable {kind}"),
            Dest::Arg { func: None, .. } => format!("this function value takes a writable {kind}"),
            Dest::Return => match &self.fn_name {
                Some(f) => format!("`{f}` returns a writable {kind}"),
                None => format!("a writable {kind} is returned here"),
            },
            Dest::Var(n, _) => format!("`{n}` is a writable {kind}"),
            Dest::Field(s, f) => format!("the field `{s}.{f}` is a writable {kind}"),
            Dest::Elem(t) => format!("the elements of a {} are writable", self.show(t)),
            Dest::Other | Dest::Branch => format!("a writable {kind} is needed here"),
        };
        let msg = format!("{origin}, but {needs}: expected {}, found {}", self.show(want), self.show(&x.ty));
        let mut d = Diag::error(span, msg);
        for (at, n) in notes {
            d = d.note(at, n);
        }
        let ro = self.show(&const_view(want));
        let help = match dest {
            Dest::Arg { func: Some(f), param: Some(p), .. } => Some(format!("if `{f}` doesn't write to `{p}`, declare its parameter `{p}: {ro}`")),
            Dest::Return => Some(format!("if callers only read through the result, declare the function `-> {ro}`")),
            Dest::Var(n, _) => Some(format!("if `{n}` is only read through, declare it `{n}: {ro}`")),
            Dest::Field(_, f) => Some(format!("if the field is only read through, declare it `{f}: {ro}`")),
            Dest::Elem(_) => Some(format!("if the elements are only read through, make them {ro}")),
            _ => None,
        };
        let help = match (help, fix) {
            (Some(h), Some(f)) => Some(format!("{h}; otherwise {f}")),
            (Some(h), None) => Some(h),
            (None, Some(f)) => Some(format!("to pass a writable {kind}, {f}")),
            (None, None) => None,
        };
        if let Some(h) = help {
            d = d.note(None, h);
        }
        self.diags.push(d);
    }

    /// Why the value `x`, of a `*const T` or `[]const T` type, is
    /// read-only: a headline ("a slice of a `let` array is read-only"),
    /// notes, and a fix at the source ("declare `nums` with `var`").
    fn const_origin(&self, x: &hir::Expr, kind: &str) -> (String, Notes, Option<String>) {
        let root = |name: &str, decl: Span, rk: RootKind| -> (Notes, Option<String>) {
            match rk {
                RootKind::Let | RootKind::Global => (vec![(Some(decl), format!("`{name}` is declared with `let` here"))], Some(format!("declare `{name}` with `var`"))),
                RootKind::Param => (vec![(Some(decl), format!("`{name}` is a parameter, which can't be changed"))], None),
                RootKind::Loop => (vec![(Some(decl), format!("`{name}` is a loop variable, which can't be changed"))], None),
                RootKind::Pattern => (vec![(Some(decl), format!("`{name}` is bound by a pattern, which can't be changed"))], None),
            }
        };
        let owner = |rk: RootKind| match rk {
            RootKind::Let | RootKind::Global => "a `let`",
            RootKind::Param => "a parameter's",
            RootKind::Loop => "a loop variable's",
            RootKind::Pattern => "a pattern's",
        };
        let holder_note = |h: &Option<(String, Option<Span>)>, ty: &Type| -> Notes {
            match h {
                Some((n, Some(at))) => vec![(Some(*at), format!("`{n}` is declared here as {}", self.show(ty)))],
                _ => Vec::new(),
            }
        };
        match &x.kind {
            H::Slice(b, ..) => match (&b.ty, self.place_access(b)) {
                (Type::Slice(..), _) => {
                    let h = self.holder(b);
                    let n = holder_note(&h, &b.ty);
                    ("a slice of a read-only slice is read-only".into(), n, None)
                }
                (t, Access::Read(ReadOnly::Root { name, decl, kind: rk, .. })) => {
                    let what = if t.is_growable() { "[dyn] array" } else { "array" };
                    let (n, f) = root(&name, decl, rk);
                    (format!("a slice of {} {what} is read-only", owner(rk)), n, f)
                }
                (_, Access::Read(ReadOnly::View { holder, ty })) => {
                    let n = holder_note(&holder, &ty);
                    ("a slice reached through a read-only pointer is read-only".into(), n, None)
                }
                (_, Access::Read(ReadOnly::Temp { what })) => (format!("a slice of a temporary {what} is read-only"), Vec::new(), Some(format!("store the {what} in a `var` and slice that"))),
                (t, Access::Temp) if t.is_growable() => ("a slice of a temporary [dyn] array is read-only".into(), Vec::new(), Some("store the [dyn] array in a `var` and slice that".into())),
                _ => (format!("this {kind} is read-only"), Vec::new(), None),
            },
            H::Retype(b) => match self.place_access(b) {
                Access::Read(ReadOnly::Root { name, decl, kind: rk, .. }) => {
                    let (n, f) = root(&name, decl, rk);
                    (format!("what {} box holds is read-only", owner(rk)), n, f)
                }
                Access::Read(ReadOnly::View { holder, ty }) => {
                    let n = holder_note(&holder, &ty);
                    ("a box reached through a read-only view lends only a read-only view".into(), n, None)
                }
                Access::Temp | Access::Read(ReadOnly::Temp { .. }) => ("a temporary box lends only a read-only view".into(), Vec::new(), Some("store the box in a `var` first".into())),
                _ => (format!("this {kind} is read-only"), Vec::new(), None),
            },
            H::AddrOf(p) => match self.place_access(p) {
                Access::Read(ReadOnly::Root { name, decl, kind: rk, through }) => {
                    let (n, f) = root(&name, decl, rk);
                    let head = match (through, rk) {
                        (Some("box"), _) => format!("a pointer into what {} box holds is read-only", owner(rk)),
                        (Some(t), _) => format!("a pointer to an element of {} {t} is read-only", owner(rk)),
                        (None, RootKind::Let | RootKind::Global) if matches!(p.kind, H::Local(_) | H::Global(_)) => "a pointer to a `let` variable is read-only".into(),
                        (None, RootKind::Let | RootKind::Global) => "a pointer into a `let` variable is read-only".into(),
                        (None, RootKind::Param) => "a pointer to a parameter is read-only".into(),
                        (None, RootKind::Loop) => "a pointer to a loop variable is read-only".into(),
                        (None, RootKind::Pattern) => "a pointer to a pattern's variable is read-only".into(),
                    };
                    (head, n, f)
                }
                Access::Read(ReadOnly::View { holder, ty }) => {
                    let n = holder_note(&holder, &ty);
                    ("a pointer into data reached through a read-only view is read-only".into(), n, None)
                }
                Access::Read(ReadOnly::Str) => ("a pointer into a `str` is read-only".into(), Vec::new(), None),
                Access::Read(ReadOnly::Temp { what }) => (format!("a pointer to an element of a temporary {what} is read-only"), Vec::new(), None),
                _ => (format!("this {kind} is read-only"), Vec::new(), None),
            },
            H::Local(_) | H::Global(_) => {
                let h = self.holder(x);
                let name = h.as_ref().map(|(n, _)| n.clone()).unwrap_or_default();
                (format!("`{name}` is a read-only {kind}"), holder_note(&h, &x.ty), None)
            }
            H::Field(..) => match self.holder(x) {
                Some((n, _)) => (format!("the field `{n}` is a read-only {kind}"), Vec::new(), None),
                None => (format!("this {kind} is read-only"), Vec::new(), None),
            },
            H::Call(f, _, _, _) => (format!("`{}` returns a read-only {kind}", self.g.func_name(*f)), Vec::new(), None),
            _ => (format!("this {kind} is read-only"), Vec::new(), None),
        }
    }

    fn block(&mut self, b: &ast::Block, expected: Option<&Type>) -> hir::Block {
        self.scopes.push(HashMap::new());
        self.block_spans.push(b.span);
        let mut stmts = Vec::new();
        let mut diverges = false;
        for s in &b.stmts {
            let (st, d) = self.stmt(s);
            diverges |= d;
            stmts.push(st);
            stmts.append(&mut self.pending_stmts);
        }
        let tail = b.tail.as_ref().map(|t| {
            self.tail_los.push((self.stmt_los.len(), t.span.lo));
            let x = Box::new(self.expr(t, expected));
            self.tail_los.pop();
            x
        });
        if let Some(t) = &tail {
            self.warn_consuming(&[t]);
        }
        if let (true, Some(t), Some(want)) = (diverges, &tail, expected) {
            // Unreachable, but still checked, as in Rust.
            if !self.compatible(&t.ty, want) {
                let span = b.tail.as_ref().unwrap().span;
                self.mismatch(span, want, &t.ty);
            }
        }
        self.scopes.pop();
        self.block_spans.pop();
        let ty = match &tail {
            Some(t) if !diverges => t.ty.clone(),
            _ if diverges => Type::Never,
            _ => Type::Unit,
        };
        hir::Block { stmts, tail, ty, end: block_end(b), drops: Vec::new() }
    }

    /// Returns the statement and whether it never completes.
    /// Where statement `s` starts.
    fn stmt_lo(&self, s: &ast::Stmt) -> Option<u32> {
        match s {
            ast::Stmt::Let { name, mutable, .. } => self.word_before(name.span.lo, if *mutable { "var" } else { "let" }).map(|w| w.lo),
            ast::Stmt::Assign { place, .. } => Some(place.span.lo),
            ast::Stmt::Expr { expr, .. } => Some(expr.span.lo),
            ast::Stmt::LetElse { span, .. } => Some(span.lo),
            // (`defer` and `wait until`: their keywords, the verification's
            // NIT 1.)
            ast::Stmt::Defer(inner) => self.stmt_lo(inner).and_then(|lo| self.word_before(lo, "defer")).map(|w| w.lo),
            ast::Stmt::WaitUntil(e, _) => self.word_before(e.span.lo, "until").and_then(|u| self.word_before(u.lo, "wait")).map(|w| w.lo),
        }
    }

    fn stmt(&mut self, s: &ast::Stmt) -> (hir::Stmt, bool) {
        // Where it starts (milestone J: a quick fix's `let` goes there).
        let lo = self.stmt_lo(s);
        self.stmt_los.push(lo);
        let errs_before = std::mem::replace(&mut self.stmt_errs, self.diags.list.iter().filter(|d| !d.warning).count());
        let (st, d) = self.stmt_inner(s);
        self.stmt_los.pop();
        self.stmt_errs = errs_before;
        match &st {
            hir::Stmt::Let(_, x) | hir::Stmt::Expr(x) => self.warn_consuming(&[x]),
            hir::Stmt::Assign(p, v, _) | hir::Stmt::CompoundAssign(_, p, v) => self.warn_consuming(&[v, p]),
            hir::Stmt::Defer(_) => {} // the deferred statement was checked on its own
        }
        (st, d)
    }

    fn stmt_inner(&mut self, s: &ast::Stmt) -> (hir::Stmt, bool) {
        match s {
            ast::Stmt::Let { name, mutable, ty, init } => {
                let ty_written = ty.is_some();
                let (value, ty) = match ty {
                    Some(te) => {
                        let ty = self.resolve_type(te);
                        let ty = if ty == Type::Never && !self.g.valueless(&ty, te.span, "a variable", self.diags) { Type::Error } else { ty };
                        // (Milestone LT2x, LD572: a body's type written `box dyn
                        // Tr + 'static` keeps YD30.)
                        let saved = std::mem::replace(&mut self.let_static, static_object(te));
                        let v = self.expr_into(init, &ty, &Dest::Var(name.name.clone(), VarAt::NewLocal));
                        self.let_static = saved;
                        (v, ty)
                    }
                    None => {
                        // `let x = f();` of a function returning nothing
                        // binds `()` (milestone S); `let x = return;`: x is
                        // never used (what follows is unreachable), so
                        // Never is fine.
                        let saved = self.let_untyped.replace((name.span, init.span));
                        let v = self.expr(init, None);
                        self.let_untyped = saved;
                        let ty = v.ty.clone();
                        (v, ty)
                    }
                };
                let d = value.ty == Type::Never;
                // `let _ = e` binds nothing (milestone A, plan §27.3.5,
                // AD7, as Rust's): a place that owns stays where it is (its
                // address is worked out, as its indexes may run code), any
                // other value that owns is a temporary, dropped at the
                // statement's end. A value that owns nothing is stored in a
                // local named `_`, as before.
                let defs = self.g.defs();
                if name.name == "_" && !d && crate::types::owner_value(&value.ty, &defs) {
                    let span = value.span;
                    if matches!(value.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_)) {
                        let ty = Type::Ptr(Box::new(value.ty.clone()), View::Const);
                        return (hir::Stmt::Expr(hir::Expr { kind: H::AddrOf(Box::new(value)), ty, span }), false);
                    }
                    return (hir::Stmt::Expr(value), false);
                }
                // A view `let` of a temporary that owns, lent directly (milestone
                // A, plan §27.3.5, AD6: Rust's lifetime extension): the
                // temporary lives to the block's end, in a hidden local
                // declared just before.
                let mut value = value;
                let mut ext = Vec::new();
                if !d && crate::types::view_like(&ty, &defs) {
                    self.extend_temps(&mut value, &mut ext);
                }
                let static_str = !*mutable && ty == Type::Str && self.static_str_value(&value);
                // (Milestone LT1+, LD723: a written type in a body is main's
                // reading, a view of static text; the walk refuses an F8
                // view given to it.)
                if ty_written && crate::types::f8_ptr(&ty, &crate::types::Defs { f8: true, ..defs }) {
                    self.g.f8_written.borrow_mut().insert((name.span.lo, name.span.hi));
                }
                let id = self.declare(&name.name, ty, *mutable, name.span);
                self.local_info[id].static_str = static_str;
                if !ext.is_empty() {
                    let first = ext.remove(0);
                    ext.push(hir::Stmt::Let(id, value));
                    for (k, s) in ext.into_iter().enumerate() {
                        self.pending_stmts.insert(k, s);
                    }
                    return (first, d);
                }
                (hir::Stmt::Let(id, value), d)
            }
            ast::Stmt::Assign { op, place, value, span } => {
                match self.reg_path(place) {
                    RegPath::Bad => {
                        self.discarded_value(value, None);
                        return (hir::Stmt::Expr(err_expr(*span)), false);
                    }
                    RegPath::Reg(r, f) => {
                        let x = self.reg_write(r, f, value, *op, place.span, *span);
                        let d = x.ty == Type::Never;
                        return (hir::Stmt::Expr(x), d);
                    }
                    RegPath::No => {}
                }
                self.union_store = op.is_none() && matches!(place.kind, A::Field(..));
                let p = self.expr(place, None);
                self.union_store = false;
                // A place reached through a user index is written through
                // `index_mut` (milestone I, plan §28.5.5).
                let p = self.writable_place(p);
                // `p op= v` on a type of the program's (milestone I).
                let (p, checked_v) = match op {
                    Some(o) => match self.trait_compound(*o, p, place.span, value, *span) {
                        user_ops::Compound::Trait(x) => {
                            let d = x.ty == Type::Never;
                            return (hir::Stmt::Expr(x), d);
                        }
                        user_ops::Compound::MainChecked(p, v) => (p, Some(v)),
                        user_ops::Compound::Main(p) => (p, None),
                    },
                    _ => (p, None),
                };
                let place_ok = self.check_assignable(&p, place.span);
                let st = match op {
                    // Not a place at all (reported): check the value alone.
                    _ if !place_ok => {
                        let v = match checked_v {
                            Some(v) => v,
                            None => self.expr(value, None),
                        };
                        hir::Stmt::Assign(p, v, hir::Plan::None)
                    }
                    None => {
                        let v = if p.ty == Type::Never {
                            self.expr(value, None) // never reached
                        } else {
                            let dest = self.dest_of(&p);
                            self.expr_into(value, &p.ty.clone(), &dest)
                        };
                        if let Some((id, i)) = self.bitfield_of(&p) {
                            self.bit_fits(id, i, &v);
                        }
                        hir::Stmt::Assign(p, v, hir::Plan::None)
                    }
                    Some(op) => {
                        let pt = p.ty.clone();
                        let v = match checked_v {
                            Some(v) => v,
                            None => self.compound_operand(*op, &pt, value, *span),
                        };
                        hir::Stmt::CompoundAssign(*op, p, v)
                    }
                };
                let d = match &st {
                    hir::Stmt::Assign(p, v, _) | hir::Stmt::CompoundAssign(_, p, v) => {
                        p.ty == Type::Never || v.ty == Type::Never
                    }
                    _ => false,
                };
                (st, d)
            }
            ast::Stmt::Defer(inner) => {
                // The deferred statement runs at block exit, so it can't
                // leave its own code: loops outside it aren't visible.
                let saved_loops = std::mem::take(&mut self.loops);
                let saved = std::mem::replace(&mut self.in_defer, true);
                let n = self.defer_labels.len();
                self.defer_labels.extend(saved_loops.iter().filter_map(|c| c.label.clone()));
                let (st, _) = self.stmt(inner);
                self.defer_labels.truncate(n);
                self.in_defer = saved;
                self.loops = saved_loops;
                (hir::Stmt::Defer(Box::new(st)), false)
            }
            ast::Stmt::WaitUntil(cond, span) => {
                let c = self.expr_as(cond, &Type::Bool);
                let d = c.ty == Type::Never;
                let mut shared = false;
                if !d && interrupt_only(&c, self.g, &mut shared) && shared {
                    // Only an interrupt handler can end the wait.
                    if self.critical > 0 || self.handler.is_some() {
                        let here = if self.critical > 0 { "inside `critical`".to_string() } else { format!("in {}", self.handler.clone().unwrap()) };
                        self.diags.push(
                            Diag::error(*span, format!("this `wait until` can never end: it waits for a `shared` variable, but interrupts are off {here}"))
                                .note(None, "only an interrupt handler (or `every`) can change the variable, and none can run here"),
                        );
                    }
                    return (hir::Stmt::Expr(hir::Expr { kind: H::WaitShared(Box::new(c)), ty: Type::Unit, span: *span }), false);
                }
                // A polling loop: `while !cond {}`; with volatile reads of
                // the C globals in cond (milestone Q2's review: at -O2 a
                // plain load was hoisted out of the loop).
                if !d && reads_c_global(&c, self.g) {
                    return (hir::Stmt::Expr(hir::Expr { kind: H::WaitPoll(Box::new(c)), ty: Type::Unit, span: *span }), false);
                }
                let not = hir::Expr { kind: H::Unary(UnOp::Not, Box::new(c)), ty: Type::Bool, span: cond.span };
                let body = hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() };
                (hir::Stmt::Expr(hir::Expr { kind: H::While(Box::new(not), body), ty: Type::Unit, span: *span }), d)
            }
            ast::Stmt::LetElse { pat, mutable, ty, init, els, span } => self.let_else(pat, *mutable, ty.as_ref(), init, els.as_ref(), *span),
            ast::Stmt::Expr { expr: e, semi } => {
                let x = self.expr(e, None);
                // A closure made and dropped (milestone J, plan §30.3:
                // Rust's `unused_must_use` for closures).
                if let A::Closure(c) = &e.kind
                    && !x.ty.contains_error()
                {
                    self.diags.push(Diag::warning(c.head, "this closure is never called").note(None, "a closure runs only when it is called: `(|x| ...)(5)`, or give it to a function that calls it"));
                }
                if !semi && !matches!(x.ty, Type::Unit | Type::Never | Type::Error) {
                    let msg = format!(
                        "this has a value of type {} but isn't the block's last expression; add `;` to discard it",
                        self.show(&x.ty)
                    );
                    self.error(e.span, msg);
                }
                let d = x.ty == Type::Never;
                (hir::Stmt::Expr(x), d)
            }
        }
    }

    /// `free(x)`, `append(&a, values...)` and `panic(message)`.
    fn memory_builtin(&mut self, name: &str, args: &[ast::Expr], span: Span) -> hir::Expr {
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        let arity_ok = match name {
            "append" => args.len() >= 2,
            "swap" => args.len() == 2,
            _ => args.len() == 1,
        };
        if !arity_ok {
            let want = match name {
                "append" => "a pointer and values",
                "swap" => "two pointers",
                _ => "one argument",
            };
            self.error(span, format!("`{name}` takes {want}"));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        match name {
            "free" => {
                let x = self.expr(&args[0], None);
                if let Some(d) = self.dyn_free(&x, args[0].span, span) {
                    self.diags.push(d);
                    return err_expr(span);
                }
                if x.ty.is_raw() && !self.raw_needs_unsafe(args[0].span, "free a raw pointer") {
                    return err_expr(span);
                }
                let ok = x.ty.is_owner() || x.ty.is_flexible() || x.ty.is_raw();
                if matches!(x.ty, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut) | Type::Str) {
                    let (n, at) = match self.holder(&x) {
                        Some((n, Some(at))) => (Some(n), Some(at)),
                        _ => (None, None),
                    };
                    let msg = match &n {
                        Some(n) => format!("cannot free `{n}`: it is a {}, a view of memory that something else owns", self.show(&x.ty)),
                        None => format!("cannot free this {}: it is a view of memory that something else owns", self.show(&x.ty)),
                    };
                    let mut d = Diag::error(args[0].span, msg);
                    if let (Some(n), Some(at)) = (n, at) {
                        d = d.note(Some(at), format!("`{n}` is declared here as {}", self.show(&x.ty)));
                    }
                    self.diags.push(d.note(None, "`free` takes an owner: a `box T` or `box []T` (from `alloc`), a [dyn] array or a String; free the owner, not a view of it"));
                    return err_expr(span);
                }
                if x.ty.is_const_view() {
                    let (view, kind) = self.view_words(&self.holder(&x), &x.ty);
                    let owner = self.show(&mutable_view(&x.ty));
                    let mut d = Diag::error(args[0].span, format!("cannot free {view}"));
                    if let Some((n, Some(at))) = self.holder(&x) {
                        d = d.note(Some(at), format!("`{n}` is declared here as {}", self.show(&x.ty)));
                    }
                    let cw = if kind == "pointer" { "`*const`" } else { "`[]const`" };
                    self.diags.push(d.note(
                        None,
                        format!("a {cw} {kind} only reads memory that something else owns; free the {owner} that `alloc` gave (or the [dyn] array or String)"),
                    ));
                    return err_expr(span);
                }
                if !ok {
                    let msg = format!(
                        "`free` takes an owner (`box T`, `box []T`, a [dyn] array or a String), not {}",
                        self.show(&x.ty)
                    );
                    let mut d = Diag::error(args[0].span, msg);
                    // A type parameter (milestone U, D6, D23).
                    // (A type parameter itself: an enum or struct holding one
                    // is no owner either, the review's n4.)
                    if matches!(x.ty, Type::Param(_)) {
                        d = d
                            .note(None, "a type parameter may stand for a type that owns nothing, and `free` is shallow: what a value owns is freed by the code that knows its type")
                            .help("give the value back to the caller (return it, or store it where the caller finds it), which can free it");
                    }
                    self.diags.push(d);
                    return err_expr(span);
                }
                // `free` destroys what the value refers to, so that must be
                // writable. A `[dyn]` array's or String's elements are as
                // writable as the place holding the handle: one held in
                // read-only data (through a `*const`, a `let`'s field or
                // element) can't be freed, though a plain `let` variable
                // can (it owns its elements). A pointer's or slice's
                // target is as writable as the value says (a `*T` or `[]T`
                // in a `let` struct still writes, so it may free).
                // Moving it out of a place a variable owns is fine (`free(s.xs)`
                // of a `let s`); through a read-only view it isn't.
                if x.ty.is_owner()
                    && !matches!(x.kind, H::Local(_) | H::Global(_))
                    && let Access::Read(ro) = self.place_access(&x)
                    && !matches!(ro, ReadOnly::Root { .. })
                {
                    self.free_read_only(&ro, &x, args[0].span);
                    return err_expr(span);
                }
                mk(H::Free(Box::new(x)), Type::Unit)
            }
            "take" | "swap" => {
                // (`take(&*r)` and `swap` move values without dropping any:
                // no warning for a view of raw memory there, M1-b.)
                let saved = std::mem::replace(&mut self.no_raw_view_warning, true);
                let ps: Vec<hir::Expr> = args
                    .iter()
                    .map(|a| {
                        self.take_arg = name == "take";
                        let x = self.expr(a, None);
                        self.take_arg = false;
                        x
                    })
                    .collect();
                // (`take(&g[i])`: written through `index_mut`, milestone I.)
                let ps: Vec<hir::Expr> = ps.into_iter().map(|p| self.writable_addr(p)).collect();
                self.no_raw_view_warning = saved;
                let mut target: Option<Type> = None;
                for (p, a) in ps.iter().zip(args) {
                    match &p.ty {
                        Type::Ptr(t, View::Mut) => match &target {
                            Some(prev) if prev != &**t && !prev.is_flexible() && !t.is_flexible() => {
                                let msg = format!("`swap` exchanges two values of one type, not {} and {}", self.show(prev), self.show(t));
                                self.error(a.span, msg);
                                return err_expr(span);
                            }
                            _ => target = Some((**t).clone()),
                        },
                        Type::Ptr(_, View::Const) => {
                            self.write_read_only(p, a.span, "write to");
                            return err_expr(span);
                        }
                        t if t.is_flexible() => target = target.or(Some(Type::Error)),
                        t => {
                            let msg = format!("`{name}` takes a pointer to the place to change (`&x`), not {}", self.show(t));
                            self.error(a.span, msg);
                            return err_expr(span);
                        }
                    }
                }
                let t = target.unwrap_or(Type::Error);
                // A view instance has no zero value: the closure it holds
                // would be left with null captures (milestone V-a, the built
                // core review's MAJOR 2; rustc E0277, a closure isn't
                // `Default`). `swap` with a value of its type stays.
                // (Milestone V-b: an `Option` field reached through a view of
                // a view struct is left `None`, VB55; any other value
                // holding a plain view has no zero value.)
                let d = self.g.defs();
                let held_option = matches!(&t, Type::Tagged(id) if matches!(d.enums[*id].generic, Some((crate::types::Builtin::Option, _)))) && ps.first().is_some_and(|p| matches!(&p.kind, H::AddrOf(x) if through_vs(x, &d)));
                if name == "take" && crate::types::view_like(&t, &d) && !held_option && crate::types::holds_view_struct(&t, &d) {
                    let shown = self.show(&t);
                    self.diags.push(
                        Diag::error(span, format!("`take` can't empty this `{shown}`: a view has no zero value"))
                            .note(None, "`take` leaves the zero value behind, and a view (a `str`, a `*T`, a slice) or a struct holding one has none that views anything")
                            .help("`swap` it with another value of its type, or assign a new value"),
                    );
                    return err_expr(span);
                }
                // (Milestone LT-S, rule 3b, LD59: an owner holding views, or a
                // value holding one, would take its views where klc can't
                // follow them.)
                // (Milestone LT1+, F7, LD515: `take` of a value of a local,
                // not through a view, is a read of the local's loans and a
                // static store; through a view of an owner it stays refused.)
                // (The built review's MAJOR 2: only where the zero value holds no
                // view, a `[dyn]` owner or an `Option`; a `[N]S` or `box S`
                // would be left with null views.)
                let zero_ok = matches!(&t, Type::Dyn(_)) || matches!(&t, Type::Tagged(id) if matches!(d.enums[*id].generic, Some((crate::types::Builtin::Option, _))));
                let of_local = zero_ok && ps.first().is_some_and(|p| matches!(&p.kind, H::AddrOf(x) if crate::borrow::local_of_place(x).is_some()));
                if name == "take" && crate::types::view_like(&t, &d) && !held_option && crate::types::holds_held(&t, &d) && !of_local {
                    let what = ps.first().and_then(|p| match &p.kind {
                        H::AddrOf(x) => self.place_words(x),
                        _ => None,
                    });
                    let w = what.clone().map_or("its".to_string(), |w| format!("`{w}`'s"));
                    let fix = what.map_or("move it, or `clear()` it".to_string(), |w| format!("move `{w}` (`let old = {w};`), or `{w}.clear()` it"));
                    self.diags.push(
                        Diag::error(span, format!("`take` would move {w} views out where klc can't follow them"))
                            .note(None, "`take` leaves the empty value behind and gives the old one out; the views it holds would leave the place klc follows them in (klc follows them for a local's `[dyn]`, whose empty value holds no view (an `Option` holding views can't be pointed to yet); through a view, or for an array or a `box`, whose empty value would hold null views, it doesn't)")
                            .help(fix),
                    );
                    return err_expr(span);
                }
                if name == "take" && crate::types::view_like(&t, &d) && !held_option && !(of_local && (crate::types::holds_held(&t, &d) || crate::types::f8_pointee(&t, &crate::types::Defs { f8: true, ..d }))) {
                    let shown = self.show(&t);
                    self.diags.push(
                        Diag::error(span, format!("`take` can't empty this `{shown}`: it holds a closure that holds a view, which has no zero value"))
                            .note(None, "`take` leaves the zero value behind, and a closure's zero value has null captures: calling it would read through a null pointer")
                            .help("`swap` it with another value of its type, or move it out of a local (`let old = w;`)"),
                    );
                    return err_expr(span);
                }
                let mut ps = ps.into_iter().map(Box::new);
                if name == "take" {
                    mk(H::Take(ps.next().unwrap()), t)
                } else {
                    mk(H::Swap(ps.next().unwrap(), ps.next().unwrap()), Type::Unit)
                }
            }
            "clone" => {
                let x = self.expr(&args[0], None);
                if let Some(d) = self.dyn_clone(&x, args[0].span) {
                    self.diags.push(d);
                    return err_expr(span);
                }
                // What `clone` takes (check/ops.rs `clonable`).
                let why = if x.ty.contains_error() { Ok(()) } else { ops::clonable(&x.ty, &self.g.defs(), self.g.os_module().is_some()) };
                // (An `Option` or `Result` of a view is a view too.)
                if why == Err(ops::Why::View) {
                    let msg = format!("`clone` copies an owner, and {} is a view: assignment already copies it", crate::names::a_type(&self.show(&x.ty)));
                    self.diags.push(Diag::error(args[0].span, msg).note(None, "to copy what a view points to, read it (`*p`), or append a str to a String"));
                    return err_expr(span);
                }
                // Milestone S: a copy of an os.File would close its
                // descriptor a second time.
                if why == Err(ops::Why::File) {
                    let what = self.show(&x.ty).to_string();
                    let msg = if what == "os.File" {
                        "`clone` can't copy an os.File: the copy would have the same file descriptor, closed twice".to_string()
                    } else {
                        format!("`clone` can't copy {}: it holds an os.File, whose copy would have the same file descriptor, closed twice", crate::names::a_type(&what))
                    };
                    self.diags.push(Diag::error(args[0].span, msg).note(None, "an os.File is the one owner of its open file; lend it (`*os.File`) instead, or open the file again"));
                    return err_expr(span);
                }
                // Milestone W (the review's M-1): a copy of a value with a
                // `Drop` would run it twice; as in Rust, such a type is
                // `Clone` only by its own `impl Clone`.
                if let Err(ops::Why::Drop(p)) = &why {
                    let what = self.show(&x.ty).to_string();
                    let pn = self.show(p).to_string();
                    let msg = if *p == x.ty {
                        format!("`clone` can't copy {}: it has a `Drop`, and a copy of its bytes would run its `drop` twice", crate::names::a_code(&what))
                    } else {
                        format!("`clone` can't copy {}: it holds {}, which has a `Drop`, and a copy of its bytes would run its `drop` twice", crate::names::a_code(&what), crate::names::a_code(&pn))
                    };
                    let base = pn.split('<').next().unwrap_or(&pn).to_string();
                    self.diags.push(
                        Diag::error(args[0].span, msg)
                            .note(None, "a type with a `Drop` is `Clone` only by an `impl Clone` of its own, which makes a copy its `drop` can clean up")
                            .help(format!("implement `Clone` for `{base}`, or lend the value (a view, `*T`) instead of copying it")),
                    );
                    return err_expr(span);
                }
                if let Err(w @ ops::Why::Bound(..)) = why {
                    self.missing_bound(&w, "`clone`", &x.ty, args[0].span);
                    return err_expr(span);
                }
                // An `impl`'s bounds unmet (milestone W).
                if let Err(ops::Why::ImplBound(i, q, b)) = why {
                    let shown = self.show(&x.ty).to_string();
                    let note = self.impl_bound_text(i, q, b, &x.ty);
                    self.diags.push(Diag::error(args[0].span, format!("`clone` can't copy {}: it isn't `Clone`", crate::names::a_code(&shown))).note(None, note));
                    return err_expr(span);
                }
                let t = x.ty.clone();
                mk(H::Clone(Box::new(x)), t)
            }
            "panic" => {
                let x = self.expr(&args[0], None);
                if !matches!(x.ty, Type::Str | Type::String) && !x.ty.is_flexible() {
                    let msg = format!("`panic` takes a message (str or String), not {}", self.show(&x.ty));
                    self.error(args[0].span, msg);
                }
                mk(H::Panic(Box::new(x)), Type::Never)
            }
            _ => {
                let p = self.expr(&args[0], None);
                // (`append(&c[i].d, x)`: written through `index_mut`, as
                // `take` and `swap` are: milestone I, the third
                // verification's MINOR 3.)
                let p = self.writable_addr(p);
                let mut read_only = false;
                let target = match &p.ty {
                    Type::Ptr(t, view) if t.is_growable() => {
                        if *view == View::Const {
                            read_only = true;
                            self.append_read_only(&p, args[0].span);
                        }
                        Some((**t).clone())
                    }
                    // (`*{error}`: reported, by `writable_addr` say; the
                    // fourth verification's NIT 1.)
                    t if t.is_flexible() || t.contains_error() => None,
                    t => {
                        let msg = format!(
                            "the first argument of `append` must point to a [dyn] array or String (`&a`), not {}",
                            self.show(t)
                        );
                        self.error(args[0].span, msg);
                        None
                    }
                };
                let mut vals = Vec::new();
                for a in &args[1..] {
                    vals.push(match &target {
                        Some(Type::Dyn(t)) => {
                            let t = (**t).clone();
                            self.expr_as(a, &t)
                        }
                        // A String: values are formatted like `print`
                        // (any value, milestone P; check/ops.rs).
                        Some(_) => {
                            let x = self.expr(a, None);
                            if let Err(w) = ops::printable_top(&x.ty, &self.g.defs()) {
                                self.missing_bound(&w, "`append` to a String", &x.ty, a.span);
                            }
                            x
                        }
                        None => self.expr(a, None),
                    });
                }
                if read_only || (target.is_none() && !p.ty.is_flexible()) {
                    return err_expr(span);
                }
                mk(H::Append(Box::new(p), vals), Type::Unit)
            }
        }
    }

    /// Where an assignment to the place `p` puts its value (for messages).
    fn dest_of(&self, p: &hir::Expr) -> Dest {
        match (&p.kind, self.holder(p)) {
            (H::Local(id), Some((n, _))) => Dest::Var(n, VarAt::Local(*id)),
            (H::Global(_), Some((n, _))) => Dest::Var(n, VarAt::Global),
            (H::Field(b, i), _) => match &b.ty {
                Type::Struct(id) => {
                    let def = &self.g.structs[*id];
                    Dest::Field(def.name.clone(), def.fields[*i].0.clone())
                }
                _ => Dest::Other,
            },
            _ => Dest::Other,
        }
    }

    /// Report `free(x)` of a value held in a read-only place.
    fn free_read_only(&mut self, ro: &ReadOnly, x: &hir::Expr, span: Span) {
        let thing = match &x.ty {
            Type::Dyn(_) => "[dyn] array",
            Type::String => "String",
            Type::Ptr(_, View::Own) => "box",
            Type::Slice(_, View::Own) => "box []T",
            Type::Ptr(..) => "pointer",
            _ => "slice",
        };
        let d = match ro {
            ReadOnly::Root { name, decl, kind, .. } => {
                let how = match kind {
                    RootKind::Let | RootKind::Global => "is not declared with `var`",
                    RootKind::Param => "is a parameter",
                    RootKind::Loop => "is a loop variable",
                    RootKind::Pattern => "is bound by a pattern",
                };
                Diag::error(span, format!("cannot free this {thing}: it is part of `{name}`, which {how}"))
                    .note(Some(*decl), format!("`{name}` is declared here; what a read-only variable holds can't be freed through it (a plain `let` variable itself can be freed)"))
            }
            ReadOnly::View { holder, ty } => {
                let (view, _) = self.view_words(holder, ty);
                let d = Diag::error(span, format!("cannot free this {thing}: it is reached through {view}"));
                let d = match holder {
                    Some((n, Some(at))) => d.note(Some(*at), format!("`{n}` is declared here as {}", self.show(ty))),
                    _ => d,
                };
                d.note(None, "a read-only view can't free what it reaches; free it where it is owned, through a writable `*T` or the variable itself")
            }
            ReadOnly::Temp { what } => Diag::error(span, format!("cannot free this {thing}: it is an element of a temporary {what}")),
            ReadOnly::Str => Diag::error(span, format!("cannot free this {thing}: it is part of a `str`")),
        };
        self.diags.push(d);
    }

    /// Report `append(p, ...)` where `p` is a `*const` pointer: `&xs` of a
    /// `let` (named), or a read-only pointer.
    fn append_read_only(&mut self, p: &hir::Expr, span: Span) {
        self.write_read_only(p, span, "append to");
    }

    /// Report a write (`what`: "append to") through `p`, a `*const`
    /// pointer: `&xs` of a `let` (named), or a read-only pointer.
    fn write_read_only(&mut self, p: &hir::Expr, span: Span, what: &str) {
        if let H::AddrOf(place) = &p.kind
            && let Access::Read(ro) = self.place_access(place)
        {
            return self.report_read_only(&ro, place, span, what);
        }
        let ro = ReadOnly::View { holder: self.holder(p), ty: p.ty.clone() };
        self.report_read_only(&ro, p, span, what);
    }

    /// The right operand of `place op= value`.
    fn compound_operand(&mut self, op: BinOp, pt: &Type, value: &ast::Expr, span: Span) -> hir::Expr {
        let pt = pt.clone();
        if pt.is_flexible() {
            return self.expr(value, None);
        }
        match op {
            BinOp::Shl | BinOp::Shr => {
                if !pt.is_int() {
                    self.error(span, format!("`{}=` needs an integer, found {}", op.symbol(), self.show(&pt)));
                }
                let v = self.expr(value, None);
                self.require_int(&v, value.span, "shift amount");
                v
            }
            BinOp::And | BinOp::Or | BinOp::Xor => {
                if !(pt.is_int() || pt == Type::Bool) {
                    self.error(span, format!("`{}=` needs an integer or bool, found {}", op.symbol(), self.show(&pt)));
                }
                self.expr_as(value, &pt)
            }
            _ => {
                // `+=`, `-=`, `*=`, `/=` and `%=` on an f64 too (milestone N).
                if !pt.is_int() && pt != Type::F64 {
                    self.error(span, format!("`{}=` needs an integer or f64, found {}", op.symbol(), self.show(&pt)));
                }
                self.expr_as(value, &pt)
            }
        }
    }

    /// May `p` appear on the left of `=`? False when it isn't a place at
    /// all (reported). A place that can't be written is reported too.
    fn check_assignable(&mut self, p: &hir::Expr, span: Span) -> bool {
        let is_place = p.ty.is_flexible()
            || matches!(p.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_));
        if p.ty == Type::Never {
            return is_place; // `(return)[0] = 1`: never reached
        }
        match self.place_access(p) {
            Access::Write => {}
            Access::Read(ro) => self.report_read_only(&ro, p, span, "assign to"),
            Access::Temp if p.ty == Type::Error => {}
            Access::Temp => self.error(span, "invalid left-hand side of assignment"),
        }
        is_place
    }

    /// Can the place `p` be written? A place is writable when it is rooted
    /// in a `var`, or reached through a `*T` or `[]T`, or is an element of
    /// a writable `[dyn]T` or String. It is read-only when it is rooted in
    /// a `let` (or a parameter, a loop variable or a pattern's name), or
    /// reached through a `*const T` or `[]const T`, or is a `str`'s byte.
    /// What counts for a view is the constness of the pointer or slice
    /// value, not of the variable holding it; inline data (arrays,
    /// structs) and a `[dyn]` array's elements follow their variable.
    fn place_access(&self, p: &hir::Expr) -> Access {
        match &p.kind {
            H::Local(id) => {
                let info = &self.local_info[*id];
                if info.mutable {
                    return Access::Write;
                }
                let kind = match info.kind {
                    LocalKind::Let => RootKind::Let,
                    LocalKind::Param => RootKind::Param,
                    LocalKind::Loop => RootKind::Loop,
                    LocalKind::Pattern => RootKind::Pattern,
                };
                Access::Read(ReadOnly::Root { name: self.locals[*id].name.clone(), decl: info.span, kind, through: None })
            }
            H::Global(id) => {
                let sig = &self.g.globals[*id];
                if sig.mutable {
                    return Access::Write;
                }
                Access::Read(ReadOnly::Root { name: sig.name.clone(), decl: sig.span, kind: RootKind::Global, through: None })
            }
            H::Field(base, _) => self.place_access(base),
            H::Deref(ptr) => match &ptr.ty {
                Type::Ptr(_, View::Const) => Access::Read(ReadOnly::View { holder: self.holder(ptr), ty: ptr.ty.clone() }),
                // What a box holds is as writable as the box's place.
                Type::Ptr(_, View::Own) => match self.place_access(ptr) {
                    Access::Temp => Access::Read(ReadOnly::Temp { what: "box" }),
                    Access::Read(ReadOnly::Root { name, decl, kind, through: None }) => Access::Read(ReadOnly::Root { name, decl, kind, through: Some("box") }),
                    a => a,
                },
                _ => Access::Write,
            },
            H::Index(base, _) => match &base.ty {
                Type::Slice(_, View::Const) => Access::Read(ReadOnly::View { holder: self.holder(base), ty: base.ty.clone() }),
                Type::Str => Access::Read(ReadOnly::Str),
                Type::Array(..) => self.place_access(base),
                Type::Dyn(_) | Type::String | Type::Slice(_, View::Own) => {
                    let what = match &base.ty {
                        Type::String => "String",
                        Type::Dyn(_) => "[dyn] array",
                        _ => "box []T",
                    };
                    match self.place_access(base) {
                        // A handle that is a temporary (a call's result, an
                        // `if` or `match` value) may be a copy of a
                        // read-only one (`id(xs)` with `let xs`): read-only.
                        Access::Temp => Access::Read(ReadOnly::Temp { what }),
                        Access::Read(ReadOnly::Root { name, decl, kind, through: None }) => {
                            Access::Read(ReadOnly::Root { name, decl, kind, through: Some(what) })
                        }
                        a => a,
                    }
                }
                _ => Access::Write,
            },
            _ => Access::Temp,
        }
    }

    /// The variable (or field) a pointer or slice value is held in, and
    /// where it is declared, for messages.
    fn holder(&self, e: &hir::Expr) -> Option<(String, Option<Span>)> {
        match &e.kind {
            H::Local(id) => Some((self.locals[*id].name.clone(), Some(self.local_info[*id].span))),
            H::Global(id) => Some((crate::names::shown_msg(&self.g.globals[*id].name), Some(self.g.globals[*id].span))),
            H::Field(b, i) => match &b.ty {
                Type::Struct(sid) => {
                    let def = &self.g.structs[*sid];
                    Some((format!("{}.{}", def.name, def.fields[*i].0), None))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The view `p` reaches its place through, described: "`xs`, a
    /// read-only slice ([]const i64)".
    fn view_words(&self, holder: &Option<(String, Option<Span>)>, ty: &Type) -> (String, &'static str) {
        let kind = if matches!(ty, Type::Ptr(..)) { "pointer" } else { "slice" };
        let what = match holder {
            Some((n, None)) => format!("the field `{n}`, a read-only {kind} ({})", self.show(ty)),
            Some((n, Some(_))) => format!("`{n}`, a read-only {kind} ({})", self.show(ty)),
            None => format!("a read-only {kind} ({})", self.show(ty)),
        };
        (what, kind)
    }

    /// Report that the place `p` can't be written (`what`: "assign to").
    fn report_read_only(&mut self, ro: &ReadOnly, p: &hir::Expr, span: Span, what: &str) {
        match ro {
            ReadOnly::Root { name, decl, kind, through } => {
                let msg = match through {
                    None => format!("cannot {what} `{name}`, which is not declared with `var`"),
                    Some("box") => format!("cannot {what} what `{name}` holds, which is not declared with `var`"),
                    Some(_) => format!("cannot {what} an element of `{name}`, which is not declared with `var`"),
                };
                let note = match (kind, through) {
                    (RootKind::Let | RootKind::Global, None) => format!("`{name}` is declared here; use `var` to make it mutable"),
                    (RootKind::Let | RootKind::Global, Some("box")) => {
                        format!("`{name}` is declared here; what a `let` box holds is read-only, so use `var` to change it")
                    }
                    (RootKind::Let | RootKind::Global, Some(t)) => {
                        format!("`{name}` is declared here; the elements of a `let` {t} are read-only, so use `var` to change them")
                    }
                    (RootKind::Param, Some("box")) => format!(
                        "`{name}` is a parameter, and what a box parameter holds is read-only; move it into a `var` to change it (`var b = {name};`)"
                    ),
                    (RootKind::Param, None) => format!("`{name}` is a parameter, and parameters can't be changed; copy it into a `var`, or pass a pointer to what should change"),
                    (RootKind::Param, Some(t)) => format!(
                        "`{name}` is a parameter, and the elements of a {t} parameter are read-only; to change the caller's, take a `*{}` (or a `[]T` slice of the elements)",
                        self.show(&p_root_ty(p))
                    ),
                    (RootKind::Loop, _) => format!("`{name}` is a loop variable, which can't be changed; copy it into a `var`"),
                    (RootKind::Pattern, _) => format!("`{name}` is bound by a pattern, which can't be changed; copy it into a `var`"),
                };
                let mut d = Diag::error(span, msg).note(Some(*decl), note);
                // A local `let`: the quick fix makes it a `var` (milestone L).
                if matches!(kind, RootKind::Let)
                    && let Some(at) = self.word_before(decl.lo, "let")
                {
                    d = d.fix(format!("declare `{name}` with `var`"), vec![(at, "var".to_string())]);
                }
                self.diags.push(d);
            }
            ReadOnly::Str => self.error(span, format!("cannot {what} an element of a `str` (strings are read-only)")),
            ReadOnly::Temp { what: kind } => {
                self.diags.push(
                    Diag::error(span, format!("cannot {what} an element of a temporary {kind} (a call's result, or an `if` or `match` value)"))
                        .note(None, format!("its handle may be a copy of a read-only one, so its elements are read-only; to change them, store the {kind} in a `var` first, or take a pointer to the one that holds them")),
                );
            }
            ReadOnly::View { holder, ty } => {
                let (view, kind) = self.view_words(holder, ty);
                let target = match &p.kind {
                    H::Index(b, _) if matches!(b.ty, Type::Slice(..)) => "an element of ".to_string(),
                    _ => String::new(),
                };
                let msg = if let Some(w) = what.strip_suffix(" into") {
                    // (`write through `[]` into`, milestone I.)
                    format!("cannot {w} into what {view}{} points to", if view.contains(", ") { "," } else { "" })
                } else if target.is_empty() || kind == "pointer" {
                    format!("cannot {} through {view}", what.trim_end_matches(" to"))
                } else {
                    format!("cannot {what} {target}{view}")
                };
                let mut d = Diag::error(span, msg);
                let writable = self.show(&mutable_view(ty));
                let (cw, source) = if kind == "pointer" {
                    ("`*const`", "`&` of a `var`, or `alloc`'s")
                } else {
                    ("`[]const`", "a slice of a `var` array or `[dyn]` array, or `alloc`'s")
                };
                if let Some((n, Some(at))) = holder {
                    d = d.note(Some(*at), format!("`{n}` is declared here as {}", self.show(ty)));
                    let help = if n == "self" && self.recv == Some(ast::Recv::Ref) && self.is_param_named(n) {
                        format!("a {cw} {kind} only reads; if this method writes through `self`, declare it `var self` (callers then need a writable value)")
                    } else if self.is_param_named(n) {
                        format!("a {cw} {kind} only reads; if this function writes through `{n}`, declare the parameter `{n}: {writable}` (callers then pass a writable one)")
                    } else {
                        format!("a {cw} {kind} only reads; to write through `{n}`, make it a {writable}: {source}")
                    };
                    d = d.note(None, help);
                } else {
                    d = d.note(None, format!("a {cw} {kind} only reads; writing needs a {writable}"));
                }
                self.diags.push(d);
            }
        }
    }

    /// Can owner values move out of `e`: a temporary, or a place the
    /// function owns (a local, its fields, what its boxes hold), not one
    /// reached through a view, an index or a global?
    /// A place's text, of locals, fields and `*` (milestone V-b, for
    /// messages): `lx.src`, `self.lx`.
    fn place_words(&self, p: &hir::Expr) -> Option<String> {
        match &p.kind {
            H::Local(id) => Some(self.locals[*id].name.clone()),
            H::Deref(x) => self.place_words(x),
            H::Field(b, i) => {
                let Type::Struct(id) = &b.ty else { return None };
                let f = &self.g.structs[*id].fields.get(*i)?.0;
                Some(format!("{}.{f}", self.place_words(b)?))
            }
            _ => None,
        }
    }

    /// The read-only type of `t` (milestone V-b, plan §37.4.5, VB49): each
    /// writable view in it (`*T`, `[]T`, `*dyn Tr`), at any depth through
    /// tuples, `Option`s and `Result`s, read-only.
    fn ro_type(&self, t: &Type) -> Type {
        match t {
            Type::Ptr(e, View::Mut) => Type::Ptr(e.clone(), View::Const),
            Type::Slice(e, View::Mut) => Type::Slice(e.clone(), View::Const),
            Type::DynPtr(dt, View::Mut) => Type::DynPtr(dt.clone(), View::Const),
            // (A fixed array and a box of writable views too: LTSfu7, LD304,
            // the verification's MAJOR 1; Rust's E0508 and E0596.)
            Type::Array(e, n) => {
                let r = self.ro_type(e);
                if r == **e { t.clone() } else { Type::Array(Box::new(r), *n) }
            }
            Type::Ptr(e, View::Own) => {
                let r = self.ro_type(e);
                if r == **e { t.clone() } else { Type::Ptr(Box::new(r), View::Own) }
            }
            Type::Struct(id) if self.g.structs[*id].tuple => {
                let fs: Vec<Type> = self.g.structs[*id].fields.iter().map(|(_, f)| self.ro_type(f)).collect();
                if fs.iter().zip(&self.g.structs[*id].fields).all(|(a, (_, b))| a == b) {
                    return t.clone();
                }
                Type::Struct(self.g.structs.tuple(fs, &self.g.enums, &self.g.params))
            }
            Type::Tagged(id) => match self.g.enums[*id].generic.clone() {
                Some((b, args)) => {
                    let ro: Vec<Type> = args.iter().map(|a| self.ro_type(a)).collect();
                    if ro == args {
                        return t.clone();
                    }
                    Type::Tagged(self.g.enums.intern(b, ro, &self.g.structs, &self.g.params))
                }
                None => t.clone(),
            },
            _ => t.clone(),
        }
    }

    /// The declared type of the place `p`, without the read-only type that
    /// reading it through a read-only view gave it (LTSfu9, LD305): a
    /// field's declared type, an element of its base's declared type, a
    /// pointer's target. Main's own read-only types (views, tuples and
    /// generic enums of them) are kept as reading gives them.
    fn declared_type(&self, p: &hir::Expr) -> Type {
        let d = self.g.defs();
        match &p.kind {
            H::Field(b, i) => match &b.ty {
                Type::Struct(id) if !self.g.structs[*id].tuple => self.g.structs[*id].fields.get(*i).map_or_else(|| p.ty.clone(), |f| f.1.clone()),
                _ => p.ty.clone(),
            },
            H::Index(b, _) if matches!(b.ty, Type::Array(..)) => self.declared_type(b).elem().unwrap_or_else(|| p.ty.clone()),
            H::Index(b, _) if crate::types::lts_owner(&b.ty, &d) => b.ty.elem().unwrap_or_else(|| p.ty.clone()),
            H::Deref(x) => match self.declared_type(x) {
                Type::Ptr(t, _) => *t,
                _ => p.ty.clone(),
            },
            H::Temp(x, _) | H::MoveOut(x) => self.declared_type(x),
            _ => p.ty.clone(),
        }
    }

    fn movable(&self, e: &hir::Expr) -> bool {
        match &e.kind {
            H::Field(b, _) => self.movable(b),
            H::Deref(p) => matches!(p.ty, Type::Ptr(_, View::Own)) && self.movable(p),
            H::Global(_) | H::Index(..) => false,
            _ => true,
        }
    }

    /// Is `n` a parameter of the function being checked (in scope)?
    fn is_param_named(&self, n: &str) -> bool {
        self.lookup(n).is_some_and(|id| self.local_info[id].kind == LocalKind::Param)
    }

    /// Using a raw pointer (`what`: "dereference a raw pointer") needs an
    /// `unsafe` block; reports it outside one. True inside one.
    /// A view made from a raw pointer (`r as *T`, `&*r`, `&(*r).f`) of a
    /// `T` that owns something (milestone A, the core verification's M1-b,
    /// decided by Claude): an assignment through the view drops the old
    /// value, so the memory must already hold a valid `T`, which C's or
    /// recycled memory doesn't.
    #[track_caller]
    fn raw_view_warning(&mut self, span: Span, t: &Type) {
        if !crate::types::owns(t, &self.g.defs()) || crate::types::view_like(t, &self.g.defs()) {
            return;
        }
        let shown = self.show(t);
        self.diags.push(
            Diag::warning(span, format!("a writable view made from a raw pointer: assigning through it drops the old value, so this memory must already hold a valid `{shown}`"))
                .note(None, format!("`{shown}` owns memory, and the old value an assignment replaces is dropped; memory from C (`c.malloc`) or recycled holds no value, only bytes"))
                .help("write uninitialised memory through the raw pointer (`*r = v`, `(*r).f = v`), which drops nothing, and make the view after that"),
        );
    }

    #[track_caller]
    fn raw_needs_unsafe(&mut self, span: Span, what: &str) -> bool {
        if self.unsafe_depth > 0 {
            self.unsafe_used += 1;
            return true;
        }
        self.diags.push(
            Diag::error(span, format!("can't {what} outside an `unsafe` block"))
                .note(None, "the compiler doesn't check what a raw pointer points to; write the use inside `unsafe { ... }`, where checking it is up to you (a `--checked` build still checks it when it runs)"),
        );
        false
    }

    /// A call of the C function (`c`) or `unsafe fn` `name` (declared at
    /// `decl`) needs an `unsafe` block; reports it outside one.
    #[track_caller]
    fn extern_needs_unsafe(&mut self, name: &str, span: Span, decl: Span, c: bool, call: Span) {
        if self.unsafe_depth > 0 {
            self.unsafe_used += 1;
            return;
        }
        let d = if c {
            Diag::error(span, format!("calling the C function `{name}` needs an `unsafe` block"))
                .note(Some(decl), "it is declared `extern fn` here")
                .note(None, "the compiler can't check what C code does with the pointers and memory it is given; write the call inside `unsafe { ... }`, where that is up to you")
        } else {
            Diag::error(span, format!("calling the unsafe fn `{name}` needs an `unsafe` block"))
                .note(Some(decl), "it is declared `unsafe fn` here")
                .note(None, "an `unsafe fn` relies on its caller for something the compiler can't check (its doc comment says what); write the call inside `unsafe { ... }` once you have made sure of it")
        };
        // The quick fix wraps the call (milestone L); in parentheses when a
        // postfix follows (`(unsafe { mk() }).show()`): at a statement's
        // start, `unsafe { mk() }.show()` would be a block, then `.show()`.
        let after = self.g.text_after(call.hi).trim_start();
        let postfix = (after.starts_with('.') && !after.starts_with("..")) || after.starts_with('[') || after.starts_with('?');
        let (open, close) = if postfix { ("(unsafe { ", " })") } else { ("unsafe { ", " }") };
        let fix = vec![(Span { lo: call.lo, hi: call.lo }, open.to_string()), (Span { lo: call.hi, hi: call.hi }, close.to_string())];
        self.diags.push(d.help(format!("`unsafe {{ {name}(...) }}`")).fix("wrap the call in `unsafe { }`", fix));
    }

    #[track_caller]
    fn require_int(&mut self, x: &hir::Expr, span: Span, what: &str) {
        if !x.ty.is_int() && !x.ty.is_flexible() {
            let msg = format!("{what} must be an integer, found {}", self.show(&x.ty));
            let mut d = Diag::error(span, msg);
            // A range value as an index (the review of Q2, N5): slicing
            // takes its ends.
            if what == "an index"
                && let Type::Struct(_) = x.ty
                && let Some((k, _)) = self.range_receiver(&x.ty)
            {
                d = d.help(if k == crate::types::BuiltinStruct::Range { "slice with the range's ends: `xs[r.start..r.end]`" } else { "slice with the range's ends: `xs[r.start()..=r.end()]`" });
            }
            self.diags.push(d);
        }
    }

    // ---- expressions ---------------------------------------------------

    /// Check an expression. When an operand that is always evaluated never
    /// completes (`f(return)`, `x + loop {}`), neither does the expression:
    /// its type becomes Never, and lowering stops after that operand.
    fn expr(&mut self, e: &ast::Expr, expected: Option<&Type>) -> hir::Expr {
        let refused = matches!(expected, Some(Type::Error));
        self.refused_ctx += u32::from(refused);
        let mut x = self.expr_inner(e, expected);
        self.refused_ctx -= u32::from(refused);
        if self.lost_at.is_none() && x.ty.contains_error() {
            self.lost_at = Some(x.span);
        }
        if x.ty != Type::Never && operands_diverge(&x) {
            x.ty = Type::Never;
        }
        // A `Formatter` is used only through a `*Formatter` (milestone W's
        // review, core B-2).
        if self.formatter_value(&x) {
            x = err_expr(x.span);
        }
        // For the language server: the type, and what a name refers to.
        crate::ide::expr(e.span, &x.ty);
        if let A::Name(_) = &e.kind {
            use crate::ide::Def;
            match &x.kind {
                H::Local(id) => crate::ide::use_(e.span, Def::Local(self.locals[*id].span)),
                H::Global(id) => crate::ide::use_(e.span, Def::Global(*id)),
                H::FuncRef(id, _) => crate::ide::use_(e.span, Def::Func(*id)),
                _ => {}
            }
        }
        x
    }

    fn expr_inner(&mut self, e: &ast::Expr, expected: Option<&Type>) -> hir::Expr {
        let span = e.span;
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        // A closure where a `box dyn Fn..` is expected (milestone Y): typed
        // from it, then the mismatch says to box it (YD26).
        if let (A::Closure(_), Some(Type::DynPtr(dt, View::Own))) = (&e.kind, expected)
            && self.closure_hint.is_none()
            && let Some(h) = self.dyn_closure_hint(dt)
        {
            self.closure_hint = Some(h);
            let x = self.expr_inner(e, None);
            self.closure_hint = None;
            return x;
        }
        match &e.kind {
            // Explicit type arguments (milestone U): only generic items
            // take them.
            A::TypeArgs(inner, tys) => self.type_args_value(inner, tys, expected, span),
            // `<T as Trait>.NAME` (milestone I): a constant or a function value.
            A::Qualified(t, b, names) => self.qualified_value(t, b, names, expected, span),
            // A closure (milestone J, plan §30).
            A::Closure(c) => self.closure(c, expected, span),
            // Where the type is unknown after an error, a literal adds no
            // second message (an i64 range error, say).
            A::Int(_) | A::Unary(UnOp::Neg, _) if literal_value(e).is_some() && expected == Some(&Type::Error) => err_expr(span),
            // An integer literal never becomes an f64 (milestone N, as in
            // Rust): `2.0`, not `2`.
            A::Int(_) | A::Unary(UnOp::Neg, _) if literal_value(e).is_some() && expected == Some(&Type::F64) => {
                let v = literal_value(e).unwrap();
                let lit = format!("{v}.0");
                let d = Diag::error(span, "expected f64, found an integer literal")
                    .note(None, "an integer literal is never an f64: a float literal has a `.` or an exponent");
                // A literal the lexer refused (`1i64`: its value is the
                // lexer's guess) gets no fix (milestone N's review).
                let bad = self.diags.list.iter().any(|d| !d.warning && d.span.lo >= span.lo && d.span.hi <= span.hi);
                self.diags.push(if bad { d } else { d.help(format!("write `{lit}`")).fix(format!("write `{lit}`"), vec![(span, lit.clone())]) });
                err_expr(span)
            }
            A::Float(bits) => mk(H::Float(*bits), Type::F64),
            A::Unary(UnOp::Neg, x) if matches!(x.kind, A::Float(_)) => {
                // `-1.5` is a literal too (folded, as `-1` is).
                let A::Float(bits) = x.kind else { unreachable!() };
                mk(H::Float(bits ^ (1 << 63)), Type::F64)
            }
            A::Int(_) | A::Unary(UnOp::Neg, _) if literal_value(e).is_some() => {
                let v = literal_value(e).unwrap();
                let t = match expected.and_then(|t| t.int()) {
                    Some(t) => t,
                    None => IntTy::I64,
                };
                self.int_literal(v, t, span)
            }
            A::Layout(op, te, field) => self.layout(*op, te, field.as_ref(), expected, span),
            A::Char(c) => mk(H::Int(*c as u64), Type::Int(IntTy::U8)),
            A::Bool(b) => mk(H::Bool(*b), Type::Bool),
            A::Str(s) => mk(H::Str(s.clone()), Type::Str),
            // `()`: the empty block's value (milestone S), so everything
            // after the checker sees what `{}` gives.
            A::Unit => mk(H::Block(hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() }), Type::Unit),
            A::Name(n) => match self.lookup(n) {
                Some(id) => mk(H::Local(id), self.locals[id].ty.clone()),
                // `self` is only ever a receiver (even if, by mistake,
                // something else is named so: that is reported).
                None if n == "self" => {
                    let d = Diag::error(span, "`self` is a method's receiver, and this function has none");
                    let d = if self.fn_name.as_deref().is_some_and(|f| f.contains('.')) {
                        d.note(None, "an associated function (declared without `self`) isn't called on a value").help("give it a receiver, `fn name(self, ...)`, or a parameter for the value")
                    } else {
                        d.help("a method is declared in `impl Type { ... }` with `self` as its first parameter")
                    };
                    self.diags.push(d);
                    err_expr(span)
                }
                // `None` (and `Some`, `Ok`, `Err` without their value).
                None if crate::names::builtin_variant(n).is_some() => self.bare_variant(n, span, None, expected, span),
                None => {
                    let key = self.g.key(n, span);
                    let k = key.as_ref();
                    if let Some(&id) = self.g.global_ids.get(k) {
                        let sig = &self.g.globals[id];
                        // A C global (milestone Q2).
                        if sig.extern_ {
                            return self.c_global(id, span);
                        }
                        if self.in_global && sig.mutable {
                            // Not a constant, and its type may not be known yet.
                            let n = sig.name.clone();
                            self.diags.push(
                                Diag::error(span, format!("`{n}` is a `var`, so its value isn't known when the program is compiled"))
                                    .note(Some(sig.span), format!("only `let` constants are compile-time values; make `{n}` a `let`, or set this in `main`")),
                            );
                            return err_expr(span);
                        }
                        let ty = match &sig.ty {
                            Some(t) => t.clone(),
                            // A `let` not evaluated yet (while checking
                            // constants): evaluate it now.
                            None if !sig.mutable => match self.g.const_global(id, self.diags) {
                                Some(gl) if !gl.ty.contains_error() => gl.ty,
                                _ => {
                                    self.poisoned = true;
                                    return err_expr(span);
                                }
                            },
                            None => Type::Error,
                        };
                        if self.in_global && ty.contains_error() {
                            self.poisoned = true;
                        }
                        return mk(H::Global(id), ty);
                    }
                    if let Some(&id) = self.g.func_ids.get(k) {
                        // A top-level function as a value.
                        let sig = &self.g.funcs[id];
                        if sig.test {
                            crate::ide::use_(span, crate::ide::Def::Func(id));
                            self.diags.push(test_called(n, span, sig.span));
                            return err_expr(span);
                        }
                        if let Some(d) = only_called(sig, n, span) {
                            crate::ide::use_(span, crate::ide::Def::Func(id));
                            self.diags.push(d);
                            return err_expr(span);
                        }
                        if !sig.generics.is_empty() {
                            return self.generic_fn_value(id, None, expected, span);
                        }
                        let ty = Type::Fn(sig.params.clone(), Box::new(sig.ret.clone()));
                        if self.opts.linux_mmio {
                            self.g.linux_calls.borrow_mut().push((self.func_id, id, span));
                        }
                        return mk(H::FuncRef(id, Vec::new()), ty);
                    }
                    if crate::names::BUILTIN_FUNCS.contains(&n.as_str()) || (k == "os.eprint" && self.g.os_module().is_some()) {
                        self.error(span, format!("`{n}` is a built-in function; it can only be called, not used as a value"));
                    } else if n == "drop" && !self.g.mods.hides_prelude(self.g.mods.at(span.lo), "drop") {
                        // The prelude's `drop` (milestone W).
                        self.diags.push(Diag::error(span, "`drop` takes a value of any type: call it, `drop(x)`").note(None, "it is a built-in, not a function value"));
                    } else if n == "forget" && !self.g.mods.hides_prelude(self.g.mods.at(span.lo), "forget") {
                        // The prelude's `forget` (milestone A).
                        self.diags.push(Diag::error(span, "`forget` takes a value of any type: call it, `forget(x)`").note(None, "it is a built-in, not a function value"));
                    } else if self.g.struct_ids.contains_key(k) || self.g.enum_ids.contains_key(k) {
                        let hint = if self.g.enum_ids.contains_key(k) { format!(" (a variant is written `{n}.Name`)") } else { String::new() };
                        self.error(span, format!("`{n}` is a type, not a value{hint}"));
                    } else if let Some(&d) = self.g.device_ids.get(k) {
                        let ex = self.g.devices[d].regs.first().map_or("reg".to_string(), |&r| self.g.regs[r].name.clone());
                        self.error(span, format!("`{n}` is a device, not a value; use one of its registers (`{n}.{ex}`)"));
                    } else if n == "Self" {
                        self.diags.push(Diag::error(span, "`Self` names the type of an `impl` block, and this isn't in one").help("write the type's name"));
                    } else if crate::types::Builtin::from_name(n).is_some() {
                        let vs = if n == "Option" { "`Some(x)` and `None`" } else { "`Ok(x)` and `Err(e)`" };
                        let mut d = Diag::error(span, format!("`{n}` is a type, not a value")).help(format!("its variants are written bare: {vs}"));
                        // `Option.Some(x)`: the quick fix leaves out `Option.` (milestone L).
                        let after = self.g.text_after(span.hi);
                        if let Some(dot) = after.find(|c: char| !c.is_whitespace()).filter(|&i| after[i..].starts_with('.'))
                        {
                            let rest = after[dot + 1..].trim_start();
                            let skip = after.len() - rest.len();
                            let variant: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                            if crate::names::builtin_variant(&variant).is_some_and(|b| b.name() == n) {
                                d = d.fix(format!("write `{variant}` without `{n}.`"), vec![(Span { lo: span.lo, hi: span.hi + skip as u32 }, String::new())]);
                            }
                        }
                        self.diags.push(d);
                    } else if let Some(d) = self.module_note(n, span, "name") {
                        self.diags.push(d);
                    } else if !self.g.broken.iter().any(|b| b == k) {
                        let after = self.g.text_after(span.hi).trim_start();
                        let before_dot = after.starts_with('.') && !after.starts_with("..");
                        let (local, items) = self.value_names(span, before_dot);
                        let cands = local.iter().chain(items.iter()).map(String::as_str);
                        let shown = crate::names::shown_msg(n);
                        self.diags.push(Diag::error(span, format!("unknown name `{shown}`")).did_you_mean(n, span, cands));
                    }
                    err_expr(span)
                }
            },
            A::StructLit { name, fields } => self.struct_lit(name, fields, expected, span),
            A::ArrayLit(elems) => {
                if let (true, Some(t)) = (elems.is_empty(), expected.filter(|t| t.is_growable())) {
                    // `[]` is the empty `[dyn]T` or String (no allocation).
                    return mk(H::EmptyGrowable, t.clone());
                }
                let want_elem = match expected {
                    Some(Type::Array(t, _)) => Some((**t).clone()),
                    _ => None,
                };
                let mut out: Vec<Option<hir::Expr>> = elems.iter().map(|_| None).collect();
                let mut elem_ty = want_elem.clone();
                // Without an expected type, the first element that isn't
                // just literals sets the type: `[1, x]` with x: u8 is [2]u8.
                let first = elems.iter().position(|el| context_rank(el) == 0).or_else(|| elems.iter().position(|el| context_rank(el) == 1 && !literal_like(el)));
                if let (None, Some(k)) = (&elem_ty, first) {
                    let x = self.expr(&elems[k], None);
                    if !x.ty.is_flexible() {
                        elem_ty = Some(x.ty.clone());
                    }
                    out[k] = Some(x);
                }
                for (k, el) in elems.iter().enumerate() {
                    if out[k].is_some() {
                        continue;
                    }
                    let x = match &elem_ty {
                        // The context's element type: each converts to it.
                        Some(t) if !t.is_flexible() && want_elem.is_some() => {
                            let dest = Dest::Elem(Type::Array(Box::new(t.clone()), elems.len() as u64));
                            self.expr_into(el, &t.clone(), &dest)
                        }
                        // The type so far, from other elements: `[&v, &l]`
                        // and `[&l, &v]` both join to `*const` (as `if`
                        // branches do).
                        Some(t) if !t.is_flexible() => {
                            let t = t.clone();
                            let mut x = self.expr(el, Some(&t));
                            // A trait object so far (milestone Y, YD41): the
                            // element converts to it.
                            if matches!(t, Type::DynPtr(..)) && x.ty != t && !x.ty.is_flexible() && !coerces(&x.ty, &t) {
                                x = self.to_dyn(x, &t, el.span, &Dest::Other).unwrap_or_else(|v| v);
                            }
                            match join(&x.ty, &t) {
                                Some(j) => elem_ty = Some(j),
                                None if self.compatible(&x.ty, &t) => {}
                                None => self.mismatch_value(el.span, &t, &x, &Dest::Other),
                            }
                            x
                        }
                        _ => self.expr(el, None),
                    };
                    if elem_ty.as_ref().is_none_or(|t| t.is_flexible()) && !x.ty.is_flexible() {
                        elem_ty = Some(x.ty.clone());
                    }
                    out[k] = Some(x);
                }
                // Elements run in source order whatever order they were checked in.
                let out: Vec<hir::Expr> = out.into_iter().map(Option::unwrap).collect();
                let elem_ty = match elem_ty {
                    Some(t) => t,
                    None if out.iter().any(|x| x.ty == Type::Never) => Type::Never,
                    // The expected type is wrong already (reported).
                    None if out.is_empty() && expected.is_some_and(Type::contains_error) => Type::Error,
                    None if out.is_empty() && expected.is_some() => {
                        let msg = format!(
                            "an empty array literal is a fixed array such as `[0]i64`, not {}",
                            self.show(expected.unwrap())
                        );
                        self.error(span, msg);
                        Type::Error
                    }
                    None if out.is_empty() => {
                        self.error(span, "can't tell the element type of an empty array here; give the variable a type");
                        Type::Error
                    }
                    None => Type::Error,
                };
                if elem_ty == Type::Unit {
                    self.error(span, "array elements must have a value");
                    return err_expr(span);
                }
                if !self.g.no_view_in_owner(&elem_ty, span, "an array's elements", self.diags) {
                    return err_expr(span);
                }
                let n = out.len() as u64;
                mk(H::ArrayLit(out), Type::Array(Box::new(elem_ty), n))
            }
            A::ArrayRepeat(v, n) => {
                // (Not "unknown type `T`": the review's n5.)
                let names: Vec<String> = self.tparams.iter().map(|&p| self.g.params[p].name.clone()).collect();
                if crate::names::expr_names_type(n, &names.iter().map(String::as_str).collect::<Vec<_>>()) {
                    self.diags.push(crate::names::length_names_param(n.span));
                    return err_expr(span);
                }
                let n = self.local_free(n).then(|| self.g.array_len(n, self.diags)).flatten();
                let x = match expected {
                    Some(et @ Type::Array(t, _)) => self.expr_into(v, &t.clone(), &Dest::Elem(et.clone())),
                    _ => self.expr(v, None),
                };
                // The context's element type, which the value converts to
                // (`[&v; 3]` as a `[3]*const i64`); a mismatch is reported.
                let t = match expected {
                    Some(Type::Array(e, _)) if !e.contains_error() && x.ty != Type::Never => (**e).clone(),
                    _ => x.ty.clone(),
                };
                if t == Type::Unit {
                    self.error(v.span, "array elements must have a value");
                    return err_expr(span);
                }
                if !self.g.no_view_in_owner(&t, span, "an array's elements", self.diags) {
                    return err_expr(span);
                }
                if crate::types::owns(&t, &self.g.defs()) && !empty_value(&x, &self.g.defs()) {
                    let ts = self.show(&t);
                    self.diags.push(
                        Diag::error(v.span, match crate::types::moves_for_drop(&t, &self.g.defs()) {
                            // (Milestone W: a `Drop` would run for each copy.)
                            Some(w) => format!("`[x; n]` can't repeat {}: it {w}, and each copy would run it again", crate::names::a_type(&ts)),
                            None => format!("`[x; n]` can't repeat {}: it owns memory, and copies would own it too", crate::names::a_type(&ts)),
                        })
                            .note(None, "repeat the empty value (`null` or `[]`) and fill the elements in, or write each one"),
                    );
                    return err_expr(span);
                }
                let Some(n) = n else { return err_expr(span) };
                let ty = Type::Array(Box::new(t), n);
                if !self.check_size(&ty, span) {
                    return err_expr(span);
                }
                mk(H::ArrayRepeat(Box::new(x), n), ty)
            }
            A::Unary(op, x) => self.unary(*op, x, expected, span),
            A::Binary(op, l, r) => {
                let e = self.binary(*op, l, r, expected, span);
                // The operator, for the editor: the `impl` it runs
                // (milestone W's review).
                if crate::ide::on()
                    && let Some(gap) = self.g.text_of(Span { lo: l.span.hi, hi: r.span.lo })
                    && let Some(i) = gap.find(op.symbol())
                {
                    let lo = l.span.hi + i as u32;
                    self.ide_op(Span { lo, hi: lo + op.symbol().len() as u32 }, &e);
                }
                e
            }
            A::Cast(x, te) => self.cast(x, te, span),
            // `Some(x)`, `Ok(x)`, `Err(e)`: they may take their type from
            // the context.
            A::Call(callee, args) if matches!(&callee.kind, A::Name(n) if crate::names::builtin_variant(n).is_some() && self.lookup(n).is_none()) => {
                let A::Name(n) = &callee.kind else { unreachable!() };
                self.bare_variant(n, callee.span, Some(args), expected, span)
            }
            A::Call(callee, args) => self.call(callee, args, expected, span),
            A::Field(base, field) => {
                // Only this access is the place written (milestone Q2).
                let store = std::mem::take(&mut self.union_store);
                // `Fixed.ONE`: an inherent constant (milestone I).
                if let Some(x) = self.inherent_const(base, field, expected, span) {
                    return x;
                }
                if let Some(eid) = self.enum_name(base) {
                    if self.g.methods.contains_key(&(Owner::Enum(eid), field.name.clone())) {
                        return self.method_value(Owner::Enum(eid), field, base, expected, span);
                    }
                    // A trait's constant (milestone I): a variant of its
                    // name wins (`E.Red` keeps meaning the variant).
                    if !self.g.enums[eid].variants.iter().any(|v| v.name == field.name)
                        && let Some(st) = self.const_owner_type(base)
                        && let Some(x) = self.assoc_const(&st, field, span)
                    {
                        return x;
                    }
                    // A trait's function of the enum as a value (milestone
                    // X and its review), as a struct's: `Level.unit`,
                    // `Tree.size`, `Tree.<i64>.clone`.
                    if !self.g.enums[eid].variants.iter().any(|v| v.name == field.name) && field.name != convert::FROM_INT && self.has_trait_fn(Owner::Enum(eid), field) {
                        return self.method_value(Owner::Enum(eid), field, base, expected, span);
                    }
                    return self.variant(eid, field, None, base, expected, span);
                }
                if let Some(sid) = self.struct_name(base) {
                    // A trait's constant (milestone I).
                    if !self.g.methods.contains_key(&(Owner::Struct(sid), field.name.clone()))
                        && let Some(st) = self.const_owner_type(base)
                        && let Some(x) = self.assoc_const(&st, field, span)
                    {
                        return x;
                    }
                    return self.method_value(Owner::Struct(sid), field, base, expected, span);
                }
                match self.reg_path(e) {
                    RegPath::Bad => return err_expr(span),
                    RegPath::Reg(r, f) => return self.reg_read(r, f, span),
                    RegPath::No => {}
                }
                // `Trait.m`, `T.m` as values (milestone W).
                if let Some(t) = self.trait_name_expr(base) {
                    crate::ide::use_(base.span, crate::ide::Def::Trait(t));
                    return self.trait_path_value(t, field, expected, span);
                }
                // `T.ZERO`, `Self.MAX`, `i64.ZERO` (not a built-in's own
                // item, which comes first): a trait's constant (milestone I).
                if let Some(st) = self.self_type_expr(base)
                    && (matches!(st, Type::Param(_)) || self.number_type(base).is_none() || !self.number_has(&st, &field.name))
                    && let Some(x) = self.assoc_const(&st, field, span)
                {
                    return x;
                }
                // `I.Item.ZERO`: through associated types.
                if let A::Field(..) = &base.kind
                    && let Some(st) = self.type_path_expr(base)
                {
                    if let Some(x) = self.assoc_const(&st, field, span) {
                        return x;
                    }
                    if let Some(x) = self.type_trait_value(&st, field, expected, span) {
                        return x;
                    }
                }
                if let Some(st) = self.self_type_expr(base)
                    && (matches!(st, Type::Param(_)) || self.number_type(base).is_none() || !self.number_has(&st, &field.name))
                    && let Some(x) = self.type_trait_value(&st, field, expected, span)
                {
                    return x;
                }
                // `f64.PI`, `u8.MAX` (milestone N).
                if let Some(t) = self.number_type(base) {
                    return self.number_const(&t, field, span);
                }
                let b = self.expr(base, None);
                let x = self.field_access(b, base.span, field, span, false);
                self.union_access(&x, field, store);
                x
            }
            A::Index(base, idx) => {
                let b = self.expr(base, None);
                if b.ty.is_raw() && !self.raw_needs_unsafe(base.span, "index through a raw pointer") {
                    self.expr(idx, None);
                    return err_expr(span);
                }
                let b = auto_deref(b);
                // `a[i]` on a type of the program's (milestone I, plan
                // §28.5.5): `*Index.index(&a, i)`.
                let b = if b.ty.elem().is_none() {
                    match self.trait_index(b, base.span, idx, span) {
                        Ok(x) => return x,
                        Err(b) => b,
                    }
                } else {
                    b
                };
                let i = self.expr(idx, None);
                self.require_int(&i, idx.span, "an index");
                match b.ty.elem() {
                    // (Read-only is deep through a read-only view of a rule 1
                    // owner too: milestone LT-S, LTSf-6, VB49.)
                    Some(t) => {
                        let x = mk(H::Index(Box::new(b), Box::new(i)), t);
                        if ro_through_vs(&x, &self.g.defs()) {
                            let rt = self.ro_type(&x.ty);
                            hir::Expr { ty: rt, ..x }
                        } else {
                            x
                        }
                    }
                    None if b.ty == Type::Never => b,
                    None => {
                        if !b.ty.is_flexible() {
                            let msg = format!("cannot index a value of type {}", self.show(&b.ty));
                            self.error(base.span, msg);
                        }
                        err_expr(span)
                    }
                }
            }
            A::Slice(base, lo, hi, inclusive) => {
                let b = self.expr(base, None);
                if self.shared_root(&b).is_some() {
                    self.shared_no_view(&b, base.span, "slice");
                }
                if self.misaligned(&b).is_some() {
                    self.misaligned_no_view(&b, base.span, "slice");
                }
                if let Type::Ptr(e, View::Raw) = &b.ty {
                    // Through a raw pointer: in `unsafe` only.
                    let what = if sliceable(e) { "slice through a raw pointer" } else { "slice a raw pointer" };
                    if !self.raw_needs_unsafe(base.span, what) {
                        self.slice_bound(lo);
                        self.slice_bound(hi);
                        return err_expr(span);
                    }
                    if !sliceable(e) {
                        // `p[a..b]`: the elements from p's a-th to before
                        // its b-th, as a raw slice (C's pointer and length).
                        let t = (**e).clone();
                        if hi.is_none() {
                            self.diags.push(
                                Diag::error(span, "slicing a raw pointer needs an end: `p[a..b]` or `p[..n]`")
                                    .note(None, "a pointer doesn't know how many elements follow it"),
                            );
                            self.slice_bound(lo);
                            return err_expr(span);
                        }
                        let lo = self.slice_bound(lo);
                        let hi = self.slice_bound(hi);
                        return mk(H::Slice(Box::new(b), lo, hi, *inclusive), Type::Slice(Box::new(t), View::Raw));
                    }
                }
                let b = auto_deref(b);
                let lo = self.slice_bound(lo);
                let hi = self.slice_bound(hi);
                // A slice of read-only data is read-only.
                let ty = match &b.ty {
                    Type::Slice(_, View::Raw) if !self.raw_needs_unsafe(base.span, "slice a raw slice") => Type::Error,
                    Type::Slice(t, view) if *view != View::Own => Type::Slice(t.clone(), *view),
                    // A temporary array is a fresh copy, but a temporary
                    // `[dyn]` handle may be a copy of a read-only one.
                    Type::Array(t, _) | Type::Dyn(t) | Type::Slice(t, _) => match self.place_access(&b) {
                        Access::Read(_) => Type::Slice(t.clone(), View::Const),
                        Access::Temp if b.ty.is_growable() => Type::Slice(t.clone(), View::Const),
                        Access::Write | Access::Temp => Type::Slice(t.clone(), View::Mut),
                    },
                    Type::Str | Type::String => Type::Str,
                    Type::Never => return b,
                    Type::Error => Type::Error,
                    t => {
                        let msg = format!("cannot slice a value of type {}", self.show(t));
                        self.error(base.span, msg);
                        Type::Error
                    }
                };
                // (Milestone LT-S, rule 4, LTSf-1: a slice of elements holding
                // views that aren't view structs or owners keeps main's
                // refusal.)
                if let Type::Slice(t, View::Mut | View::Const) = &ty
                    && self.elem_view_refused(t, span, "this slice would view each element", &self.g.text_of(base.span).unwrap_or_else(|| "v".into()), "x")
                {
                    return err_expr(span);
                }
                mk(H::Slice(Box::new(b), lo, hi, *inclusive), ty)
            }
            A::If(cond, then, els) => {
                let c = self.expr_as(cond, &Type::Bool);
                // `if c { null } else { p }` with no expected type: the else
                // branch types the literal, as `p == null` does.
                // (Also `if c { None } else { Some(1) }`: milestone O.)
                let then_rank = if then.stmts.is_empty() { then.tail.as_deref().map_or(0, context_rank) } else { 0 };
                let then_literal = then_rank > 0;
                let else_typed = els.as_deref().filter(|x| context_rank(x) < then_rank);
                if let (None, true, Some(x)) = (expected, then_literal, else_typed) {
                    let else_span = x.span;
                    let x = self.expr(x, None);
                    let want = if x.ty.is_flexible() { None } else { Some(x.ty.clone()) };
                    let mut t = self.block(then, want.as_ref());
                    if let Some(w @ Type::DynPtr(..)) = &want
                        && t.ty != *w
                        && !t.ty.is_flexible()
                    {
                        t = self.dyn_block(t, w, then.span, &Dest::Branch);
                    }
                    let ty = if x.ty == Type::Never { t.ty.clone() } else { x.ty.clone() };
                    if !self.compatible(&t.ty, &x.ty) {
                        let msg = format!("`if` and `else` have different types: {} and {}", self.show(&t.ty), self.show(&x.ty));
                        let d = self.two_closures(Diag::error(else_span, msg), &t.ty, &x.ty);
                        self.diags.push(d);
                        return mk(H::If(Box::new(c), t, Some(Box::new(x))), Type::Error);
                    }
                    return mk(H::If(Box::new(c), t, Some(Box::new(x))), ty);
                }
                let mut t = self.block(then, expected);
                if let Some(w) = expected
                    && lendable(&t.ty, w)
                {
                    t = self.lend_block(t, w, &Dest::Other);
                }
                // A trait object expected (milestone Y): each branch
                // converts.
                if let Some(w @ Type::DynPtr(..)) = expected
                    && t.ty != *w
                    && !t.ty.is_flexible()
                {
                    t = self.dyn_block(t, w, then.span, &Dest::Branch);
                }
                let Some(els) = els else {
                    if !matches!(t.ty, Type::Unit | Type::Never | Type::Error) {
                        let at = then.tail.as_ref().map_or(then.span, |t| t.span);
                        let msg = format!("`if` without `else` can't produce a value (found {})", self.show(&t.ty));
                        self.error(at, msg);
                        return mk(H::If(Box::new(c), t, None), Type::Error);
                    }
                    return mk(H::If(Box::new(c), t, None), Type::Unit);
                };
                // The else branch is checked against the then branch's type,
                // so `if c { x } else { 0 }` types the 0 like x.
                let want = if t.ty.is_flexible() { expected.cloned() } else { Some(t.ty.clone()) };
                let mut x = self.expr(els, want.as_ref());
                // A trait object on one side (milestone Y, YD41): the other
                // converts to it.
                if matches!(t.ty, Type::DynPtr(..)) && x.ty != t.ty && !x.ty.is_flexible() && !coerces(&x.ty, &t.ty) {
                    let w = t.ty.clone();
                    x = self.to_dyn(x, &w, els.span, &Dest::Branch).unwrap_or_else(|v| v);
                }
                // An owner on one side and a view of what it holds on the
                // other: the owner lends it.
                if lendable(&x.ty, &t.ty) {
                    let w = t.ty.clone();
                    x = self.lend(x, &w, &Dest::Other);
                } else if lendable(&t.ty, &x.ty) {
                    let w = x.ty.clone();
                    t = self.lend_block(t, &w, &Dest::Other);
                }
                let ty = if t.ty == Type::Never {
                    x.ty.clone()
                } else if x.ty == Type::Never {
                    t.ty.clone()
                } else if let Some(j) = join(&x.ty, &t.ty) {
                    j // the more read-only of `*T` and `*const T`
                } else if self.compatible(&x.ty, &t.ty) {
                    if t.ty == Type::Error { x.ty.clone() } else { t.ty.clone() }
                } else {
                    let msg = format!(
                        "`if` and `else` have different types: {} and {}",
                        self.show(&t.ty),
                        self.show(&x.ty)
                    );
                    let d = self.two_closures(Diag::error(els.span, msg), &t.ty, &x.ty);
                    self.diags.push(d);
                    Type::Error
                };
                mk(H::If(Box::new(c), t, Some(Box::new(x))), ty)
            }
            A::While(label, cond, body) => {
                let c = self.expr_as(cond, &Type::Bool);
                self.push_loop(label, "while", None);
                let b = self.unit_block(body);
                self.loops.pop();
                mk(H::While(Box::new(c), b), Type::Unit)
            }
            A::Loop(label, body) => {
                let hint = expected.filter(|t| !t.is_flexible() && **t != Type::Unit).cloned();
                // A first `break 0` makes the loop an i64 one, but a later
                // `break y` with a u8 means u8 (as for `if` and `match`):
                // then the loop is checked again, with u8 for the literals.
                let snapshot = (self.diags.list.len(), self.locals.len(), self.warned_at.len());
                self.push_loop(label, "loop", hint);
                let mut b = self.unit_block(body);
                let mut ctx = self.loops.pop().unwrap();
                if let Some(t) = ctx.retry.take() {
                    self.diags.list.truncate(snapshot.0);
                    self.locals.truncate(snapshot.1);
                    self.local_info.truncate(snapshot.1);
                    self.warned_at.truncate(snapshot.2);
                    self.push_loop(label, "loop", Some(t));
                    b = self.unit_block(body);
                    ctx = self.loops.pop().unwrap();
                }
                // Without a `break` it never finishes; else its type is that
                // of the `break` values.
                let ty = match (ctx.broke, ctx.bad) {
                    (false, _) => Type::Never,
                    (true, true) => Type::Error,
                    (true, false) => ctx.ty.unwrap_or(Type::Unit),
                };
                mk(H::Loop(b), ty)
            }
            A::For(label, var, iter, body) => self.for_loop(label, var, iter, body, span),
            A::Block(b) => {
                let b = self.block(b, expected);
                let ty = b.ty.clone();
                mk(H::Block(b), ty)
            }
            A::LabeledBlock(label, b) => self.labeled_block(label, b, expected, span),
            A::Tuple(xs) => self.tuple_lit(xs, expected, span),
            A::Range(lo, hi, inclusive) => self.range_lit(lo, hi, *inclusive, expected, span),
            A::Match(scrut, arms, broken) => self.match_expr(scrut, arms, *broken, expected, span),
            A::WaitChange(w) => self.wait_change(w, span),
            A::Unsafe(b) => {
                let (depth, used) = (self.unsafe_depth, self.unsafe_used);
                self.unsafe_depth += 1;
                let inner = self.block(b, expected);
                self.unsafe_depth = depth;
                if self.unsafe_used == used && depth == 0 {
                    self.diags.push(
                        Diag::warning(span, "this `unsafe` block does nothing that needs it")
                            .note(None, "`unsafe` is for following raw pointers, converting them to views or owners, freeing them, and calling C functions; remove it")
                            .fix("remove `unsafe`", vec![(Span { lo: span.lo, hi: b.span.lo }, String::new())]),
                    );
                }
                if depth > 0 {
                    self.unsafe_used = used.max(self.unsafe_used);
                }
                let ty = inner.ty.clone();
                mk(H::Block(inner), ty)
            }
            A::Critical(b) => {
                if self.handler.is_some() && self.critical == 0 {
                    let what = self.handler.clone().unwrap();
                    self.diags.push(
                        Diag::warning(span, "`critical` has no effect here")
                            .note(None, format!("{what} already runs with interrupts off (under Linux, with the timer signal blocked)")),
                    );
                }
                // `{ let on = IrqDisable; defer IrqRestore(on); { body } }`:
                // the restore runs on every way out, after the value is taken.
                self.critical += 1;
                let inner = self.block(b, expected);
                self.critical -= 1;
                let ty = inner.ty.clone();
                self.scopes.push(HashMap::new());
                let on = self.declare("critical.on", I64, false, span);
                self.scopes.pop();
                let local = |id| hir::Expr { kind: H::Local(id), ty: I64, span };
                let off = hir::Expr { kind: H::IrqDisable, ty: I64, span };
                let restore = hir::Expr { kind: H::IrqRestore(Box::new(local(on))), ty: Type::Unit, span };
                let body = hir::Expr { kind: H::Block(inner), ty: ty.clone(), span };
                let blk = hir::Block {
                    stmts: vec![hir::Stmt::Let(on, off), hir::Stmt::Defer(Box::new(hir::Stmt::Expr(restore)))],
                    tail: Some(Box::new(body)),
                    ty: ty.clone(), end: Default::default(), drops: Vec::new() 
                };
                mk(H::Block(blk), ty)
            }
            A::Return(v) => {
                if self.in_defer {
                    self.error(span, "`return` can't be used in a deferred statement");
                }
                self.no_jump_from_guard(None, "return", span);
                // A closure whose result type is being worked out (milestone
                // J, plan §30.4.5): what the value says.
                if self.ret_infer().is_some() {
                    let known = match self.ret_infer() {
                        Some(closures::Partial::Full(t)) => Some(t.clone()),
                        _ => None,
                    };
                    let x = match v {
                        Some(v) => self.expr(v, known.as_ref()),
                        None => mk(H::Block(hir::Block::new(Vec::new(), None, Type::Unit)), Type::Unit),
                    };
                    let mut p = std::mem::replace(self.ret_infer().unwrap(), closures::Partial::Unknown);
                    self.combine(&mut p, &x.ty);
                    *self.ret_infer().unwrap() = p;
                    return mk(H::Return(Some(Box::new(x)), 0), Type::Never);
                }
                let ret = self.ret.clone();
                if ret == Type::Never {
                    let name = self.fn_name.clone().unwrap_or_default();
                    self.error(span, format!("`{name}` is declared `-> !`, so it never returns: it can't `return`"));
                    if let Some(v) = v {
                        self.expr(v, None);
                    }
                    return mk(H::Return(None, 0), Type::Never);
                }
                let v = match v {
                    Some(v) => {
                        if ret == Type::Unit {
                            // `return f();` with f returning nothing is fine.
                            let x = self.expr(v, None);
                            if !matches!(x.ty, Type::Unit | Type::Never | Type::Error) {
                                self.error(v.span, "this function returns nothing, so `return` takes no value");
                            }
                            Some(Box::new(x))
                        } else {
                            Some(Box::new(self.expr_into(v, &ret, &Dest::Return)))
                        }
                    }
                    None => {
                        if ret != Type::Unit && !ret.is_flexible() {
                            let msg = format!("`return` needs a value of type {}", self.show(&ret));
                            self.error(span, msg);
                        }
                        None
                    }
                };
                mk(H::Return(v, 0), Type::Never)
            }
            A::Break(label, value) => self.break_expr(label.as_ref(), value.as_deref(), span),
            A::Continue(label) => {
                let target = self.loop_target(label.as_ref(), "continue", span);
                if let Some(k) = target {
                    self.no_jump_from_guard(Some(k), "continue", span);
                }
                let depth = target.map(|k| self.loops.len() - 1 - k);
                mk(H::Continue(depth.unwrap_or(0), 0), Type::Never)
            }
            A::Null => match expected {
                Some(t @ (Type::Ptr(..) | Type::Fn(..) | Type::Slice(_, View::Own | View::Raw) | Type::DynPtr(..))) => mk(H::Null, t.clone()),
                // A type already refused (a `dyn Ord`, the built review's
                // tools NIT 5): nothing more said.
                Some(Type::Error) => err_expr(span),
                // (Also `null` inside a value given that type:
                // `d = Some(null)`.)
                None if self.refused_ctx > 0 => err_expr(span),
                _ => {
                    self.error(span, "can't tell which pointer or function type `null` is here; give the variable a type");
                    err_expr(span)
                }
            },
            // `box e` (milestone Y, plan §36.3.3).
            A::BoxNew(x) => self.box_new(x, expected, span),
            A::AddrOf(x) => {
                let cast_back = std::mem::take(&mut self.raw_cast_operand);
                let hint = match expected {
                    Some(Type::Ptr(t, _)) => Some((**t).clone()),
                    _ => None,
                };
                let p = self.expr(x, hint.as_ref());
                // `&g[i].f` where a `*T` is expected: written through
                // `index_mut` (milestone I, plan §28.5.5).
                let p = if matches!(expected, Some(Type::Ptr(_, View::Mut))) { self.writable_place(p) } else { p };
                match (&p.kind, &p.ty) {
                    (_, Type::Never) => p,
                    (_, Type::Error) => err_expr(span),
                    (_, Type::Unit) => {
                        self.diags.push(
                            Diag::error(x.span, "can't take a pointer to (): it holds nothing")
                                .note(None, "`()` has one value and needs no storage (milestone S), so there is nothing to point to"),
                        );
                        err_expr(span)
                    }
                    (H::RegRead(_), _) => {
                        self.error(x.span, "a device register has no address to point to (each use reads the register)");
                        err_expr(span)
                    }
                    (_, _) if self.shared_root(&p).is_some() => {
                        self.shared_no_view(&p, x.span, "point to");
                        err_expr(span)
                    }
                    (_, _) if self.misaligned(&p).is_some() => {
                        self.misaligned_no_view(&p, x.span, "point to");
                        err_expr(span)
                    }
                    (_, _) if self.bitfield_no_view(&p, x.span, "point to") => err_expr(span),
                    // A view a tuple holds (milestone Q): the tuple's loans
                    // follow the variable; a pointer could store another.
                    // Milestone LT1+ (plan §38.35 F8, A1–A5, LD516): `&` of a
                    // place holding a `str` or read-only views, a view with a
                    // held set; walked by check/f8walk.rs (LD532).
                    // (Out of line, as `f8_addr_of`: `expr_inner`'s debug
                    // frame is per nesting level, LT1p-c12.)
                    (_, _) if self.is_f8_addr(&p) => self.f8_addr_of(p, x.span, span),
                    (H::Field(..), t) if crate::types::view_like(t, &self.g.defs()) && in_view_tuple(&p, &self.g.defs()) => {
                        let t = self.show(t);
                        self.diags.push(
                            Diag::error(x.span, format!("can't take a pointer to this {t}: it is part of a tuple that holds views, which is a view itself"))
                                .note(None, crate::names::VIEW_STORAGE_NOTE)
                                .help("copy it instead (`let s = t.0;`), or assign to the element (`t.0 = ...`)"),
                        );
                        err_expr(span)
                    }
                    // A str a view struct holds (milestone V-b, plan §37.5.3,
                    // VB7): so every `*str` points at static storage.
                    (H::Field(b, _), Type::Str) if crate::types::view_struct(&b.ty, &self.g.defs()) => {
                        let what = self.place_words(&p).map_or("this str".to_string(), |n| format!("`{n}`"));
                        let whole = self.place_words(b).map_or("the struct".to_string(), |n| format!("`&{n}`"));
                        let shown = self.show(&b.ty);
                        self.diags.push(
                            Diag::error(x.span, format!("can't take a pointer to {what}, a str a view struct holds"))
                                .note(None, format!("a `{shown}`'s `str` fields may view text it doesn't own, and a `*str` points only at static storage"))
                                .help(format!("take {whole} instead")),
                        );
                        err_expr(span)
                    }
                    // `take(&p.opt)` of a view-holding `Option` field reached
                    // through a view of a view struct (milestone V-b, VB50,
                    // VB55): `take`'s argument only.
                    (H::Field(..), t) if self.take_arg && matches!(t, Type::Tagged(id) if matches!(self.g.enums[*id].generic, Some((crate::types::Builtin::Option, _)))) && crate::types::view_like(t, &self.g.defs()) && through_vs(&p, &self.g.defs()) => {
                        let view = match self.place_access(&p) {
                            Access::Write => View::Mut,
                            _ => View::Const,
                        };
                        let ty = Type::Ptr(Box::new(p.ty.clone()), view);
                        mk(H::AddrOf(Box::new(p)), ty)
                    }
                    (H::Local(id), Type::Str) => {
                        let (n, at) = (self.locals[*id].name.clone(), self.local_info[*id].span);
                        self.diags.push(
                            Diag::error(x.span, format!("can't take a pointer to `{n}`, a str variable"))
                                .note(Some(at), format!("`{n}` is declared here"))
                                .note(None, "a str variable may view a String's or a parameter's text, and a `*str` stores str values where they could outlive it; copy the str instead"),
                        );
                        err_expr(span)
                    }
                    (_, t) if t.is_view() && *t != Type::Str => {
                        let t = self.show(t);
                        self.diags.push(Diag::error(x.span, format!("can't take a pointer to a view ({t})")).note(None, crate::names::VIEW_STORAGE_NOTE));
                        err_expr(span)
                    }
                    // An `Option` or `Result` holding a view is a view
                    // (milestone O): a pointer to it could store another.
                    // (A view instance may be viewed: milestone V-a, plan
                    // §32.3, VA6.)
                    // (A view closure viewed as a trait object, the operand of
                    // the unsizing coercion: milestone Y, YD33.)
                    // (A view struct may be viewed: milestone V-b, plan §37.4.2;
                    // so may a rule 1 owner: milestone LT-S, rule 4.)
                    // (LD739 relies on this, its argument 3: no view of an
                    // owner holding views, so no result views a String's
                    // text through one; and borrow.rs `place_rule`.)
                    (_, t) if crate::types::view_like(t, &self.g.defs()) && *t != Type::Str && !crate::types::view_instance(t, &self.g.defs()) && !crate::types::view_struct(t, &self.g.defs()) && !crate::types::lts_owner(t, &self.g.defs()) && !(matches!(expected, Some(Type::DynPtr(_, View::Mut | View::Const))) && crate::types::is_closure(t, &self.g.defs()) && !crate::types::has_param(t, &self.g.defs())) => {
                        let closure = crate::types::is_closure(t, &self.g.defs());
                        let owning = crate::types::owning_view_value(t, &self.g.defs()) && !crate::types::view_struct(t, &self.g.defs());
                        let t = self.show(t);
                        // A view closure (milestone J, plan §30.5.4): given
                        // by copy.
                        let help = if closure { "pass the closure itself: it is `Copy`, and a copy shares its views" } else if owning { "it owns: move it, or match it in place and take what you need" } else { "copy it instead (it is a value), or match it and take what you need" };
                        self.diags.push(Diag::error(x.span, format!("can't take a pointer to {t}: it holds a view, so it is a view itself")).note(None, crate::names::VIEW_STORAGE_NOTE).help(help));
                        err_expr(span)
                    }
                    // `&` of read-only data is a `*const T`.
                    (H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_), _) => {
                        let view = match self.place_access(&p) {
                            Access::Write => View::Mut,
                            Access::Read(_) => View::Const,
                            Access::Temp => {
                                self.error(x.span, "cannot take the address of a temporary value; store it in a `var` first");
                                return err_expr(span);
                            }
                        };
                        if view == View::Mut && through_raw(&p) && !self.no_raw_view_warning && !cast_back {
                            self.raw_view_warning(span, &p.ty);
                        }
                        // (A `*const` to a place reached through a read-only
                        // view points at its declared type: everything behind
                        // the `*const` is read-only all the way down, and a
                        // copy through it takes the read-only type again;
                        // LTSfu9, LD305.)
                        let target = if view == View::Const && ro_through_vs(&p, &self.g.defs()) { self.declared_type(&p) } else { p.ty.clone() };
                        let ty = Type::Ptr(Box::new(target), view);
                        mk(H::AddrOf(Box::new(p)), ty)
                    }
                    _ => {
                        self.error(x.span, "cannot take the address of a temporary value; store it in a `var` first");
                        err_expr(span)
                    }
                }
            }
            A::Deref(x) => {
                let hint = expected.map(|t| Type::Ptr(Box::new(t.clone()), View::Mut));
                let p = self.expr(x, hint.as_ref());
                match &p.ty {
                    Type::Ptr(_, View::Raw) if !self.raw_needs_unsafe(span, "dereference a raw pointer") => err_expr(span),
                    Type::Ptr(t, _) => {
                        let t = (**t).clone();
                        let x = mk(H::Deref(Box::new(p)), t);
                        // (A whole value read through a read-only view of a
                        // rule 1 owner or a box in one has its read-only
                        // type: `*b` of a `*const [2]*[dyn]i64`, LTSfu7,
                        // LD304.)
                        if ro_through_vs(&x, &self.g.defs()) {
                            let rt = self.ro_type(&x.ty);
                            hir::Expr { ty: rt, ..x }
                        } else {
                            x
                        }
                    }
                    Type::Never => p,
                    Type::Error => err_expr(span),
                    // A trait object (milestone Y, plan §36.7.3).
                    t @ Type::DynPtr(..) => {
                        let what = self.g.text_of(x.span).unwrap_or_else(|| "b".into());
                        self.diags.push(Diag::error(span, format!("`*{what}` of a `{}` has no size: call its methods", self.show(t))).note(None, "the type behind a trait object isn't known here; its methods are called through its table"));
                        err_expr(span)
                    }
                    t => {
                        let msg = format!("cannot dereference a value of type {} (not a pointer)", self.show(t));
                        self.error(span, msg);
                        err_expr(span)
                    }
                }
            }
            A::Alloc(te, n) => {
                let t = self.resolve_type(te);
                let n = n.as_ref().map(|n| {
                    let v = self.expr(n, None);
                    self.require_int(&v, n.span, "a length");
                    Box::new(v)
                });
                // A view has no zero value (milestone LT-S, LD61): zeroed
                // memory would hold null views.
                let zero_view = match (&t, &n) {
                    (Type::Slice(e, View::Mut), Some(_)) => crate::types::lts_elem(e, &self.g.defs()),
                    (t, None) if !matches!(t, Type::Slice(..)) => crate::types::lts_elem(t, &self.g.defs()),
                    _ => false,
                };
                if zero_view {
                    let shown = self.show(&t);
                    self.diags.push(
                        Diag::error(te.span, format!("`alloc` can't make {}: a view has no zero value", crate::names::a_code(&shown.to_string())))
                            .note(None, "`alloc` gives zeroed memory, and a view (a `str`, a `*T`, a slice) or a value holding one has no zero value that views anything")
                            .help(format!("make a `{shown}` value first, then box it (`box x`)")),
                    );
                    return err_expr(span);
                }
                match (&t, &n) {
                    (Type::Slice(_, v @ (View::Const | View::Raw)), _) => {
                        let w = if *v == View::Const { "const" } else { "raw" };
                        let msg = format!("`alloc([]{w} T, n)` isn't a thing: `alloc([]T, n)` gives a `box []T`, the owner of new memory");
                        self.diags.push(Diag::error(te.span, msg).note(None, "write `alloc([]T, n)`: a `box []T` lends a `[]T` or `[]const T` wherever one is needed"));
                        err_expr(span)
                    }
                    (Type::Slice(e, _), Some(_)) if !self.check_size(&e.clone(), te.span) => err_expr(span),
                    (Type::Slice(e, _), Some(_)) => {
                        let e = e.clone();
                        mk(H::Alloc(n), Type::Slice(e, View::Own))
                    }
                    (Type::Slice(..), None) => {
                        self.error(span, "`alloc([]T, n)` needs the number of elements");
                        err_expr(span)
                    }
                    (_, Some(_)) => {
                        let msg = format!("`alloc(T, n)` needs a slice type `[]T`, not {}", self.show(&t));
                        self.error(te.span, msg);
                        err_expr(span)
                    }
                    (_, None) if !self.check_size(&t, te.span) => err_expr(span),
                    (_, None) if !self.g.no_view_in(&t, te.span, "what a `box` holds", self.diags) => err_expr(span),
                    (_, None) => mk(H::Alloc(None), Type::Ptr(Box::new(t), View::Own)),
                }
            }
            A::Try(x) => self.try_expr(x, expected, span),
            A::IfLet(pat, x, then, els) => self.if_let(pat, x, then, els.as_deref(), expected, span),
            A::WhileLet(label, pat, x, body) => self.while_let(label, pat, x, body, span),
            A::Int(_) => unreachable!("integer literals are handled above"),
        }
    }

    /// Enter a loop, with its label (a label already used by an enclosing
    /// loop is an error).
    fn push_loop(&mut self, label: &Option<ast::Ident>, kind: &'static str, hint: Option<Type>) {
        if let Some(l) = label
            && self.loops.iter().any(|c| c.label.as_deref() == Some(l.name.as_str()))
        {
            self.error(l.span, format!("the label `'{}` is already used by an enclosing loop", l.name));
        }
        let label = label.as_ref().map(|l| l.name.clone());
        self.loops.push(LoopCtx { label, kind, broke: false, ty: None, hint, bad: false, from_literal: false, retry: None });
    }

    /// The loop a `break` or `continue` (`what`) leaves: the innermost, or
    /// the one with the label. None after an error (reported).
    fn loop_target(&mut self, label: Option<&ast::Ident>, what: &str, span: Span) -> Option<usize> {
        let Some(l) = label else {
            // Without a label, the innermost loop: a labelled block
            // (milestone Q) is left only by name.
            let Some(k) = self.loops.iter().rposition(|c| c.kind != "block") else {
                // A closure's body can't leave a loop outside it (milestone
                // J, plan §30.5.8; Rust's E0267).
                if self.closures.last().is_some_and(|f| !f.outer.is_empty()) {
                    self.diags.push(
                        Diag::error(span, format!("`{what}` inside a closure can't leave a loop outside it"))
                            .note(None, "a closure's body is a function of its own: `return` leaves the closure"),
                    );
                    return None;
                }
                if self.in_defer {
                    self.error(span, format!("`{what}` can't leave a deferred statement"));
                } else if let Some(b) = self.loops.last().and_then(|c| c.label.clone()) {
                    self.diags.push(
                        Diag::error(span, format!("`{what}` outside of a loop"))
                            .note(None, format!("a labelled block is left with its label: `break '{b}`")),
                    );
                } else {
                    self.error(span, format!("`{what}` outside of a loop"));
                }
                return None;
            };
            return Some(k);
        };
        if let Some(k) = self.loops.iter().rposition(|c| c.label.as_deref() == Some(l.name.as_str())) {
            if what == "continue" && self.loops[k].kind == "block" {
                self.diags.push(
                    Diag::error(l.span, format!("`continue '{}` names a labelled block, not a loop", l.name))
                        .note(None, "`continue` starts a loop's next pass; a block is left with `break`"),
                );
                return None;
            }
            return Some(k);
        }
        if self.defer_labels.contains(&l.name) {
            self.error(l.span, format!("`{what} '{}` can't leave a deferred statement", l.name));
            return None;
        }
        if self.closures.iter().any(|f| f.outer.iter().any(|x| x.as_deref() == Some(l.name.as_str()))) {
            self.diags.push(
                Diag::error(l.span, format!("`{what} '{}` inside a closure can't leave a loop outside it", l.name))
                    .note(None, "the labels of the loops around a closure aren't visible in its body"),
            );
            return None;
        }
        let labels: Vec<String> = self.loops.iter().filter_map(|c| c.label.as_ref().map(|n| format!("`'{n}`"))).collect();
        let note = if self.in_defer {
            "a deferred statement can't leave the loops around it".to_string()
        } else if labels.is_empty() {
            "a label names an enclosing loop: `'outer: for ... { ... break 'outer; }`".to_string()
        } else {
            format!("the enclosing loops' labels are: {}", labels.join(", "))
        };
        self.diags.push(Diag::error(l.span, format!("unknown label `'{}`: no enclosing loop has it", l.name)).note(None, note));
        None
    }

    /// Report a `return` (`k` None) or a `break`/`continue` to the loop
    /// `k` that leaves a `match` guard: if the guard ends that way, its
    /// bindings (which the next arm may bind again) could leave with it.
    #[track_caller]
    fn no_jump_from_guard(&mut self, k: Option<usize>, what: &str, span: Span) {
        if let Some(floor) = self.guard_floor
            && k.is_none_or(|k| k < floor)
        {
            self.diags.push(
                Diag::error(span, format!("`{what}` can't leave a `match` guard"))
                    .note(None, "a guard only tests: its bindings are on loan to it, and if it fails the next arm binds the same values again; test in the guard, and jump in the arm's body"),
            );
        }
    }

    /// `break ['label] [value]`.
    fn break_expr(&mut self, label: Option<&ast::Ident>, value: Option<&ast::Expr>, span: Span) -> hir::Expr {
        let mk = |kind| hir::Expr { kind, ty: Type::Never, span };
        let target = self.loop_target(label, "break", span);
        if let Some(k) = target {
            self.no_jump_from_guard(Some(k), "break", span);
        }
        let Some(k) = target else {
            if let Some(v) = value {
                self.expr(v, None);
            }
            return mk(H::Break(0, None, 0));
        };
        let depth = self.loops.len() - 1 - k;
        self.loops[k].broke = true;
        if !matches!(self.loops[k].kind, "loop" | "block") {
            if let Some(v) = value {
                let kind = self.loops[k].kind;
                self.diags.push(
                    Diag::error(v.span, format!("`break` with a value only works in `loop`; this one leaves a `{kind}` loop"))
                        .note(None, format!("a `{kind}` loop has no value; store the result in a variable, or use `loop`")),
                );
                self.expr(v, None);
            }
            return mk(H::Break(depth, None, 0));
        }
        // The value's type must be that of the loop's other `break`s; the
        // first one with a value sets it (or the context's type, for
        // literals).
        let known = self.loops[k].ty.clone().filter(|t| !t.is_flexible() && *t != Type::Unit);
        let hint = known.or_else(|| self.loops[k].hint.clone());
        let mut v = value.map(|v| self.expr(v, hint.as_ref()));
        // An owner given where the loop's value is a view lends it, as an
        // `if` or `match` branch does.
        if let (Some(x), Some(h)) = (&v, &hint)
            && lendable(&x.ty, h)
        {
            let (x, h) = (v.take().unwrap(), h.clone());
            v = Some(self.lend(x, &h, &Dest::Other));
        }
        let vty = v.as_ref().map_or(Type::Unit, |x| x.ty.clone());
        let at = value.map_or(span, |v| v.span);
        let literal = value.is_some_and(literal_like);
        if self.loops[k].from_literal && !literal && !vty.is_flexible() && vty != Type::Unit && self.loops[k].ty.as_ref() != Some(&vty) {
            // Check the loop again with this type for the literal.
            if self.loops[k].retry.is_none() {
                self.loops[k].retry = Some(vty);
            }
            return mk(H::Break(depth, v.map(Box::new), 0));
        }
        match self.loops[k].ty.clone() {
            _ if vty == Type::Never => {}
            None => {
                self.loops[k].from_literal = literal && hint.is_none();
                self.loops[k].ty = Some(vty.clone());
            }
            Some(t) if t.is_flexible() => self.loops[k].ty = Some(vty.clone()),
            Some(t) if join(&vty, &t).is_some() => self.loops[k].ty = join(&vty, &t),
            Some(t) if self.compatible(&vty, &t) || self.compatible(&t, &vty) => {}
            Some(t) => {
                let msg = match (&t, &vty) {
                    (Type::Unit, _) => format!("mismatched types: this `break` gives {}, but an earlier `break` of this loop gives no value", self.show(&vty)),
                    (_, Type::Unit) => format!("`break` without a value in a `loop` whose `break`s give {}", self.show(&t)),
                    _ => format!("mismatched types: this `break` gives {}, but an earlier `break` of this loop gives {}", self.show(&vty), self.show(&t)),
                };
                self.diags.push(
                    Diag::error(at, msg).note(None, "every `break` of a `loop` gives its value, so they must all give the same type"),
                );
                self.loops[k].bad = true;
            }
        }
        mk(H::Break(depth, v.map(Box::new), 0))
    }

    fn slice_bound(&mut self, x: &Option<Box<ast::Expr>>) -> Option<Box<hir::Expr>> {
        x.as_ref().map(|x| {
            let v = self.expr(x, None);
            self.require_int(&v, x.span, "a slice bound");
            Box::new(v)
        })
    }

    /// A loop body: its value, if any, is discarded, as in Rust it must be ().
    #[track_caller]
    fn unit_block(&mut self, b: &ast::Block) -> hir::Block {
        let blk = self.block(b, Some(&Type::Unit));
        if !matches!(blk.ty, Type::Unit | Type::Never | Type::Error) {
            let at = b.tail.as_ref().map_or(b.span, |t| t.span);
            let msg = format!("a loop body can't produce a value (found {}); add `;`", self.show(&blk.ty));
            self.error(at, msg);
        }
        blk
    }

    /// An integer literal of value `v` given type `t`, with a range check.
    fn int_literal(&mut self, v: i128, t: IntTy, span: Span) -> hir::Expr {
        let (lo, hi) = t.range();
        if v < lo || v > hi {
            self.error(span, format!("literal {v} is out of range for {} ({lo}..={hi})", t.name()));
            return err_expr(span);
        }
        hir::Expr { kind: H::Int(v as i64 as u64), ty: Type::Int(t), span }
    }

    fn struct_lit(&mut self, name: &ast::Ident, fields: &[(ast::Ident, ast::Expr)], expected: Option<&Type>, span: Span) -> hir::Expr {
        let key = self.g.key(&name.name, name.span);
        // A generic `impl`'s `Self { ... }` (milestone U).
        let self_tm = if name.name == "Self" { self.self_ty.as_ref().and_then(|t| crate::types::generic_parts(t, &self.g.defs())).filter(|p| !p.0).map(|p| p.1) } else { None };
        let Some(&id) = self_tm.as_ref().or_else(|| self.g.struct_ids.get(key.as_ref())) else {
            if let Some(&eid) = self.g.enum_ids.get(key.as_ref()) {
                let e = &self.g.enums[eid];
                let ex = format!("{}.{}", e.name, e.variants.first().map_or("Name", |v| v.name.as_str()));
                self.error(name.span, format!("`{}` is an enum, not a struct; its values are variants such as `{ex}`", name.name));
            } else if name.name == "Self" {
                self.diags.push(Diag::error(name.span, "`Self` names the type of an `impl` block, and this isn't in one").help("write the type's name"));
            } else if let Some(d) = builtin_range_struct(name, false) {
                self.diags.push(d);
            } else if !self.g.broken.iter().any(|b| b == key.as_ref()) {
                let names = self.g.names_seen(name.span, self.g.struct_ids.keys());
                self.diags.push(Diag::error(name.span, format!("unknown struct `{}`", name.name)).did_you_mean(&name.name, name.span, names.iter().map(String::as_str)));
            }
            for (_, v) in fields {
                self.expr(v, None);
            }
            return err_expr(span);
        };
        // A generic struct (milestone U): the instance its fields' values
        // and the type expected say, its fields checked once here.
        let mut pre: Vec<Option<hir::Expr>> = (0..fields.len()).map(|_| None).collect();
        let tmpl = id;
        let id = if self.g.structs[id].params.is_empty() {
            id
        } else {
            let tps = self.g.structs[id].params.clone();
            let mut known: Vec<Option<Type>> = vec![None; tps.len()];
            if let Some((_, _, args)) = self_tm.and(self.self_ty.as_ref()).and_then(|t| crate::types::generic_parts(t, &self.g.defs())) {
                known = args.into_iter().map(Some).collect();
            }
            // The fields written once, each with its type in the template.
            let mut ks: Vec<usize> = Vec::new();
            let mut tys: Vec<Type> = Vec::new();
            for (k, (f, _)) in fields.iter().enumerate() {
                if let Some(i) = self.g.structs[id].fields.iter().position(|(n, _)| *n == f.name)
                    && !fields[..k].iter().any(|(g, _)| g.name == f.name)
                {
                    ks.push(k);
                    tys.push(self.g.structs[id].fields[i].1.clone());
                }
            }
            let vals: Vec<ast::Expr> = ks.iter().map(|&k| fields[k].1.clone()).collect();
            let what = format!("`{}`", self.g.structs[id].name);
            // (G1's type site, LT2u: the literal's own type arguments only,
            // by its parameters; saved and restored around an inner one,
            // MAJOR 1 of the built review.)
            let live = (!self.g.structs[id].name.starts_with('$')).then(|| tps.clone());
            let saved = std::mem::replace(&mut self.form_live, live);
            let r = self.infer(&tps, &tys, &Type::Struct(id), &vals, known, expected, &what, span);
            self.form_live = saved;
            let Some((targs, xs)) = r else {
                return err_expr(span);
            };
            for (k, x) in ks.into_iter().zip(xs) {
                pre[k] = Some(x);
            }
            crate::ide::inst(name.span, &tps, &targs);
            let inst = crate::types::struct_instance(id, targs, self.g.defs());
            // (G4, milestone LT2u: marked if it holds a plain view; and G2a
            // on its fields, as in an instance.)
            crate::lt2u::mark(&Type::Struct(inst), &self.g.defs());
            self.literal_formable(&Type::Struct(inst), span);
            inst
        };
        let def = &self.g.structs[id];
        crate::ide::use_(name.span, crate::ide::Def::Struct(tmpl));
        let mut seen = vec![false; def.fields.len()];
        let mut out = Vec::new();
        for (k, (f, v)) in fields.iter().enumerate() {
            match def.fields.iter().position(|(n, _)| *n == f.name) {
                Some(i) => {
                    crate::ide::use_(f.span, crate::ide::Def::Field(tmpl, i));
                    if seen[i] {
                        self.error(f.span, format!("field `{}` is given twice", f.name));
                    }
                    seen[i] = true;
                    let t = def.fields[i].1.clone();
                    let dest = Dest::Field(def.name.clone(), f.name.clone());
                    let x = match pre[k].take() {
                        Some(x) => self.fit(x, &t, v.span, &dest),
                        None => self.expr_into(v, &t, &dest),
                    };
                    self.bit_fits(id, i, &x);
                    out.push((i, x));
                }
                None => {
                    let msg = format!("struct `{}` has no field `{}`", def.name, f.name);
                    let d = Diag::error(f.span, msg).did_you_mean(&f.name, f.span, def.fields.iter().map(|(n, _)| n.as_str()));
                    self.diags.push(d);
                    self.expr(v, None);
                }
            }
        }
        let def = &self.g.structs[id];
        // A union literal names exactly one field (milestone Q2, Rust's
        // E0784); the bytes past it are zero.
        if def.union {
            if out.len() != 1 && fields.len() != 1 {
                let names: Vec<&str> = def.fields.iter().map(|(n, _)| n.as_str()).collect();
                let given = if fields.is_empty() { "none".to_string() } else { fields.len().to_string() };
                self.diags.push(
                    Diag::error(span, format!("a union literal names exactly one field, and this `{}` literal names {given}", def.name))
                        .note(None, format!("a union holds one of its fields at a time; `{}`'s are: {}", def.name, names.join(", "))),
                );
            }
            return hir::Expr { kind: H::StructLit(out), ty: Type::Struct(id), span };
        }
        let missing: Vec<_> = def
            .fields
            .iter()
            .zip(&seen)
            .filter(|(_, s)| !**s)
            .map(|((n, _), _)| format!("`{n}`"))
            .collect();
        if !missing.is_empty() {
            let msg = format!("missing field{} {} in `{}` literal", if missing.len() > 1 { "s" } else { "" }, missing.join(", "), def.name);
            self.error(span, msg);
        }
        hir::Expr { kind: H::StructLit(out), ty: Type::Struct(id), span }
    }

    fn unary(&mut self, op: UnOp, x: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        let v = self.expr(x, expected);
        // `-a`, `!a` on a type of the program's (milestone I, plan §28.5.6).
        let v = match self.trait_unary(op, v, Span { lo: span.lo, hi: span.lo + 1 }, span) {
            Ok(call) => return call,
            Err(v) => v,
        };
        let ty = v.ty.clone();
        match (op, &ty) {
            (_, t) if t.is_flexible() => {}
            (UnOp::Neg, Type::Int(t)) if t.signed() => {}
            (UnOp::Neg, Type::F64) => {}
            (UnOp::Neg, Type::Int(t)) => {
                self.error(span, format!("cannot negate a value of unsigned type {}", t.name()));
            }
            (UnOp::Not, Type::Int(_) | Type::Bool) => {}
            (op, t) => {
                let what = if op == UnOp::Neg { "negate" } else { "apply `!` to" };
                let msg = format!("cannot {what} a value of type {}", self.show(t));
                // (Milestone I: the help naming `ops.Neg`/`ops.Not`.)
                let d = self.op_help(Diag::error(span, msg), if op == UnOp::Neg { "Neg" } else { "Not" }, if op == UnOp::Neg { "-" } else { "!" }, t);
                self.diags.push(d);
                return err_expr(span);
            }
        }
        hir::Expr { kind: H::Unary(op, Box::new(v)), ty, span }
    }

    fn binary(&mut self, op: BinOp, l: &ast::Expr, r: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        match op {
            BinOp::LogAnd | BinOp::LogOr => {
                let a = self.expr_as(l, &Type::Bool);
                let b = self.expr_as(r, &Type::Bool);
                mk(H::Binary(op, Box::new(a), Box::new(b)), Type::Bool)
            }
            BinOp::Eq | BinOp::Ne => self.equality(op, l, r, span),
            BinOp::Shl | BinOp::Shr => {
                let a = self.expr(l, expected.filter(|t| t.is_int()));
                // A shift of a type of the program's (milestone I).
                let op_span = self.op_span(op, l, r);
                let a = match self.trait_binary_first(op, a, r, op_span, span) {
                    Ok(call) => return call,
                    Err(a) => a,
                };
                let b = self.expr(r, None);
                let (a, b) = match self.trait_binary_second(op, a, b, op_span, span) {
                    Ok(call) => return call,
                    Err(ab) => ab,
                };
                self.require_int(&a, l.span, &format!("the left operand of `{}`", op.symbol()));
                self.require_int(&b, r.span, "a shift amount");
                let ty = a.ty.clone();
                mk(H::Binary(op, Box::new(a), Box::new(b)), ty)
            }
            _ => {
                // Both operands have one type. A side made only of literals
                // takes the other side's type.
                let cmp = op.is_comparison();
                let hint = if cmp { None } else { expected.filter(|t| t.is_int() || **t == Type::Bool || **t == Type::F64) };
                // Milestone I (plan §28.5.2): an operand of the program's
                // types takes the `ops` trait's path, only where the code
                // below would report an error.
                let op_span = self.op_span(op, l, r);
                let (a, b) = if literal_like(l) && !literal_like(r) {
                    let b = self.expr(r, hint);
                    // `2 * f`: the literal from the integer heads with an
                    // `impl` for `f`'s type.
                    if !cmp
                        && let Some(lt) = self.trait_binary_literal_first(op, l, &b)
                    {
                        let a = self.expr(l, Some(&lt));
                        match self.trait_binary_second(op, a, b, op_span, span) {
                            Ok(call) => return call,
                            Err(ab) => ab,
                        }
                    } else {
                        let a = self.operand_like(l, &b, hint);
                        if !cmp {
                            match self.trait_binary_second(op, a, b, op_span, span) {
                                Ok(call) => return call,
                                Err(ab) => ab,
                            }
                        } else {
                            (a, b)
                        }
                    }
                } else {
                    let a = self.expr(l, hint);
                    let a = if cmp {
                        a
                    } else {
                        match self.trait_binary_first(op, a, r, op_span, span) {
                            Ok(call) => return call,
                            Err(a) => a,
                        }
                    };
                    let b = self.operand_like(r, &a, hint);
                    if !cmp {
                        match self.trait_binary_second(op, a, b, op_span, span) {
                            Ok(call) => return call,
                            Err(ab) => ab,
                        }
                    } else {
                        (a, b)
                    }
                };
                if self.formatter_operand(&[&a, &b], &format!("`{}`", op.symbol()), span) {
                    return err_expr(span);
                }
                // Strings, slices and arrays of integers in order
                // (milestone Q).
                if cmp && (ordered_seq(&a.ty) || ordered_seq(&b.ty)) {
                    return self.order_seqs(op, a, b, span);
                }
                let t = if a.ty.is_flexible() { b.ty.clone() } else { a.ty.clone() };
                if !self.compatible(&b.ty, &a.ty) && !self.compatible(&a.ty, &b.ty) {
                    // `as` helps between integers (and from a C-like enum),
                    // and between integers and f64.
                    let castable = |t: &Type| t.is_int() || matches!(t, Type::Bool | Type::Enum(_) | Type::F64);
                    let hint = if castable(&a.ty) && castable(&b.ty) { " (convert one with `as`)" } else { "" };
                    let msg = format!("mismatched types for `{}`: {} and {}{hint}", op.symbol(), self.show(&a.ty), self.show(&b.ty));
                    self.error(span, msg);
                    return err_expr(span);
                }
                let ok = match op {
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => ops::orderable(&t, &self.g.defs()).is_ok(),
                    BinOp::And | BinOp::Or | BinOp::Xor => t.is_int() || t == Type::Bool,
                    _ => t.is_int() || t == Type::F64,
                };
                // `<` on a type parameter needs `PartialOrd` (milestone U),
                // and is an `H::Order`, chosen per instance (plan §23.4).
                if op.is_comparison()
                    && let Err(w @ ops::Why::Bound(..)) = ops::orderable(&t, &self.g.defs())
                {
                    self.missing_bound(&w, &format!("`{}`", op.symbol()), &t, span);
                    return err_expr(span);
                }
                if op.is_comparison() && ok && crate::types::has_param(&t, &self.g.defs()) {
                    return mk(H::Order(op, Box::new(a), Box::new(b)), Type::Bool);
                }
                // A struct or enum ordered by a derive or its own `impl`
                // (milestone W): an `H::Order`, but a C-like enum's derived
                // order, its value's (an `H::Binary`).
                if op.is_comparison() && ok && matches!(t, Type::Struct(_) | Type::Tagged(_) | Type::Enum(_)) {
                    let derived_c = matches!(t, Type::Enum(_)) && crate::types::user_impl_of(&t, crate::types::TraitId::PartialOrd, &self.g.defs()).is_some_and(|i| self.g.traits.impls[i].derived);
                    if !derived_c {
                        return mk(H::Order(op, Box::new(a), Box::new(b)), Type::Bool);
                    }
                }
                // An operator on a type parameter (milestone I): U's
                // missing-bound error, with the fix adding `ops`' bound.
                if !ok && !cmp && matches!(t, Type::Param(_)) && self.op_trait(op, false).is_some() {
                    self.op_error(op, &t, None, span);
                    return err_expr(span);
                }
                if !ok && !t.is_flexible() {
                    let msg = format!("operator `{}` can't be applied to {}", op.symbol(), self.show(&t));
                    let mut d = Diag::error(span, msg);
                    // (Milestone I: the help naming the `ops` trait.)
                    if !cmp && let Some(k) = user_ops::op_index(op) {
                        d = self.op_help(d, ["Add", "Sub", "Mul", "Div", "Rem", "BitAnd", "BitOr", "BitXor", "Shl", "Shr"][k], op.symbol(), &t);
                    }
                    if let Err(ops::Why::ImplBound(i, q, b)) = ops::orderable(&t, &self.g.defs()) {
                        d = d.note(None, self.impl_bound_text(i, q, b, &t));
                    }
                    // A struct or enum of the program's: it may derive an
                    // order (milestone W).
                    if op.is_comparison()
                        && crate::types::user_impl_of(&t, crate::types::TraitId::PartialOrd, &self.g.defs()).is_none()
                        && let Some(fix) = self.derive_fix(&t, "PartialOrd")
                    {
                        d = d.help(format!("to order {}, derive it: `#[derive(PartialOrd)]`", self.show(&t))).fix(format!("add `#[derive(PartialOrd)]` to `{}`", self.show(&t)), fix);
                    }
                    let d = match &t {
                        _ if !t.is_int() && op.is_comparison() => d.note(None, ORDER_NOTE),
                        Type::F64 => d.note(None, "an f64's bits are `x.to_bits()` (a u64), and `f64.from_bits(b)` makes one"),
                        _ => d,
                    };
                    self.diags.push(d);
                    return err_expr(span);
                }
                let ty = if cmp { Type::Bool } else { t };
                mk(H::Binary(op, Box::new(a), Box::new(b)), ty)
            }
        }
    }

    /// `a < b` (`<=`, `>`, `>=`) where a side is a sequence of integers
    /// (milestone Q): both must be sequences of one integer type (a str or
    /// String with a str or String), compared in lexicographic order.
    fn order_seqs(&mut self, op: BinOp, a: hir::Expr, b: hir::Expr, span: Span) -> hir::Expr {
        if a.ty.is_flexible() || b.ty.is_flexible() || a.ty.contains_error() || b.ty.contains_error() {
            return err_expr(span);
        }
        let defs = self.g.defs();
        if ops::orderable(&a.ty, &defs) == Err(ops::Why::RawSlice) || ops::orderable(&b.ty, &defs) == Err(ops::Why::RawSlice) {
            self.raw_needs_unsafe(span, "compare what a raw slice points to");
        }
        match seq_elem(&a.ty, &b.ty) {
            Some(_) if ops::orderable(&a.ty, &self.g.defs()) != Err(ops::Why::NotOrdered) => hir::Expr { kind: H::Order(op, Box::new(a), Box::new(b)), ty: Type::Bool, span },
            Some(e) => {
                let msg = format!("operator `{}` can't be applied to {} (its elements are {})", op.symbol(), self.show(&a.ty), self.show(&e));
                self.diags.push(Diag::error(span, msg).note(None, ORDER_NOTE));
                err_expr(span)
            }
            None => {
                let msg = format!("mismatched types for `{}`: {} and {}", op.symbol(), self.show(&a.ty), self.show(&b.ty));
                self.diags.push(Diag::error(span, msg).note(None, ORDER_NOTE));
                err_expr(span)
            }
        }
    }

    /// `l == r` or `l != r`. Scalars (integers, bools, C-like enums,
    /// pointers and function values) compare as before; other values by
    /// content: strings (str and String with each other), arrays, slices
    /// and `[dyn]` arrays of one element type with each other, structs
    /// field by field, tagged unions by variant and values.
    fn equality(&mut self, op: BinOp, l: &ast::Expr, r: &ast::Expr, span: Span) -> hir::Expr {
        let mk = |kind| hir::Expr { kind, ty: Type::Bool, span };
        // A side that is only literals (`[1, 2]`, `0`) takes the other
        // side's type, so the other side is checked first.
        let (a, b) = if context_rank(l) > context_rank(r) {
            let b = self.expr(r, None);
            let a = self.expr(l, cmp_hint(&b.ty).as_ref());
            (a, b)
        } else {
            let a = self.expr(l, None);
            // After an error on the left, the right side reports nothing
            // that came of it (`None == None`).
            let hint = if a.ty == Type::Error { Some(Type::Error) } else { cmp_hint(&a.ty) };
            let b = self.expr(r, hint.as_ref());
            (a, b)
        };
        if self.formatter_operand(&[&a, &b], &format!("`{}`", op.symbol()), span) {
            return err_expr(span);
        }
        if a.ty.is_flexible() || b.ty.is_flexible() || a.ty.contains_error() || b.ty.contains_error() {
            return mk(H::Binary(op, Box::new(a), Box::new(b)));
        }
        // A raw slice compared by value, at any depth (milestone U, D29),
        // reads memory the program can't vouch for (check/ops.rs).
        let defs = self.g.defs();
        let raw = |t: &Type| crate::types::compares_raw(t, &defs);
        if raw(&a.ty) || raw(&b.ty) {
            let what = if matches!(a.ty, Type::Slice(_, View::Raw)) || matches!(b.ty, Type::Slice(_, View::Raw)) {
                "compare what a raw slice points to"
            } else {
                "compare a value holding a raw slice (it compares what the slice points to)"
            };
            self.raw_needs_unsafe(span, what);
        }
        let seq = seq_elem(&a.ty, &b.ty);
        // Comparing only reads: types that differ only in `const` compare.
        if a.ty.erase_const() != b.ty.erase_const() && seq.is_none() {
            let castable = |t: &Type| t.is_int() || matches!(t, Type::Bool | Type::Enum(_) | Type::F64);
            let hint = if castable(&a.ty) && castable(&b.ty) { " (convert one with `as`)" } else { "" };
            let msg = format!("mismatched types for `{}`: {} and {}{hint}", op.symbol(), self.show(&a.ty), self.show(&b.ty));
            let d = Diag::error(span, msg);
            let d = match (&a.ty, &b.ty) {
                (Type::Array(x, n), Type::Array(y, m)) if x == y && n != m => d.note(None, "arrays of different lengths are never equal; compare slices (`a[..] == b[..]`) to compare contents of any length"),
                (Type::Str | Type::String, _) | (_, Type::Str | Type::String) => d.note(None, "a str or String compares with a str or String"),
                (t, u) if t.elem().is_some() && u.elem().is_some() => d.note(None, "arrays, slices and [dyn] arrays compare with each other when their elements have the same type"),
                _ => d,
            };
            self.diags.push(d);
            return err_expr(span);
        }
        if self.union_compare(&a.ty, op.symbol(), span) {
            return err_expr(span);
        }
        if let Err(w @ ops::Why::Closure(_)) = ops::comparable(&a.ty, &self.g.defs()) {
            self.missing_bound(&w, &format!("`{}`", op.symbol()), &a.ty, span);
            return err_expr(span);
        }
        // A type parameter compared needs `PartialEq` (milestone U).
        if let Err(w @ ops::Why::Bound(..)) = ops::comparable(&a.ty, &self.g.defs()) {
            self.missing_bound(&w, &format!("`{}`", op.symbol()), &a.ty, span);
            return err_expr(span);
        }
        // An `impl`'s bounds unmet (milestone W).
        if let Err(ops::Why::ImplBound(i, q, b)) = ops::comparable(&a.ty, &self.g.defs()) {
            let shown = self.show(&a.ty).to_string();
            let note = self.impl_bound_text(i, q, b, &a.ty);
            self.diags.push(Diag::error(span, format!("`{}` can't compare two values of type `{shown}`: it isn't `PartialEq`", op.symbol())).note(None, note));
            return err_expr(span);
        }
        if a.ty == Type::Unit {
            // `()` has one value (milestone S): both sides run, and are equal.
            let stmts = vec![hir::Stmt::Expr(a), hir::Stmt::Expr(b)];
            let tail = hir::Expr { kind: H::Bool(op == BinOp::Eq), ty: Type::Bool, span };
            return mk(H::Block(hir::Block { stmts, tail: Some(Box::new(tail)), ty: Type::Bool, end: Default::default(), drops: Vec::new() }));
        }
        let scalar = a.ty.is_int() || matches!(a.ty, Type::Bool | Type::Ptr(..) | Type::Fn(..) | Type::Enum(_) | Type::F64);
        // A C-like enum with its own `PartialEq` (milestone W): its `eq`.
        let user = matches!(a.ty, Type::Enum(_)) && crate::types::user_impl_of(&a.ty, crate::types::TraitId::PartialEq, &self.g.defs()).is_some();
        if scalar && !user {
            return mk(H::Binary(op, Box::new(a), Box::new(b)));
        }
        mk(H::Equal(op == BinOp::Ne, Box::new(a), Box::new(b)))
    }

    /// A type parameter without the bound an operation needs (milestone
    /// U): the operation (`op`, as written: "`==`") on a value of type `t`,
    /// reported at `span` with the fix (check/generic.rs `require`).
    pub(super) fn missing_bound(&mut self, w: &ops::Why, op: &str, t: &Type, span: Span) {
        let shown = self.show(t);
        let what = if op.starts_with("`==`") || op.starts_with("`!=`") || op.starts_with("`<") || op.starts_with("`>") || op.starts_with("`assert") {
            format!("{op} on two values of type `{shown}`")
        } else {
            format!("{op} of {}", crate::names::a_type(&format!("`{shown}`")))
        };
        self.require(w, &what, span);
    }

    /// Where binary operator `op` is written between `l` and `r` (the
    /// editor's span for it; the operands' gap when it can't be found).
    fn op_span(&self, op: BinOp, l: &ast::Expr, r: &ast::Expr) -> Span {
        match self.g.text_of(Span { lo: l.span.hi, hi: r.span.lo }).and_then(|gap| gap.find(op.symbol())) {
            Some(i) => {
                let lo = l.span.hi + i as u32;
                Span { lo, hi: lo + op.symbol().len() as u32 }
            }
            None => Span { lo: l.span.hi, hi: r.span.lo },
        }
    }

    /// Check the second operand with the first operand's type as the hint.
    fn operand_like(&mut self, e: &ast::Expr, other: &hir::Expr, hint: Option<&Type>) -> hir::Expr {
        if other.ty.is_flexible() {
            self.expr(e, hint)
        } else {
            let t = other.ty.clone();
            self.expr(e, Some(&t))
        }
    }

    /// A view of an element of type `elem` of a rule 1 owner (milestone
    /// LT-S, rule 4, LTSf-1): refused (reported, true) when the element holds
    /// views but is neither a view struct or enum nor a rule 1 owner (a tuple
    /// or `Option` of views, a plain view, a `*dyn`), as main refuses a view
    /// of one (`&v[i]`, VB7).
    fn elem_view_refused(&mut self, elem: &Type, span: Span, what: &str, v: &str, x: &str) -> bool {
        let d = self.g.defs();
        if !crate::types::lts_elem(elem, &d) || crate::types::held_target(elem, &d) {
            return false;
        }
        // (The help's code indexes `v`: `*b` is written `(*b)`, LTSfu's
        // LD303.)
        let v = &crate::names::postfix_operand(v);
        let shown = self.show(elem).to_string();
        self.diags.push(
            Diag::error(span, format!("{what}, and an element `{shown}` holds views: a view of it is a view of a view"))
                .note(None, "a view of an owner's element follows what the owner holds only for view structs and owners; a tuple, an `Option` or a plain view in it is read by copying it out")
.help(if crate::types::owns(elem, &d) {
                    // (An element that owns can't be copied out: LTSf-9.)
                    format!("go through the indexes, and match each element in place or read its parts: `for i in 0..{v}.len {{ match {v}[i] {{ .. }} }}`")
                } else {
                    format!("go through the indexes and copy each element: `for i in 0..{v}.len {{ let {x} = {v}[i]; .. }}`")
                }),
        );
        true
    }

    fn cast(&mut self, x: &ast::Expr, te: &ast::TypeExpr, span: Span) -> hir::Expr {
        let target = self.resolve_type(te);
        // No raw pointer to a view struct (milestone V-b, plan §37.2's rule
        // 2, Vbf-10): its views would outlive their loans unchecked.
        if let Type::Ptr(t, View::Raw) | Type::Slice(t, View::Raw) = &target
            && crate::types::holds_held(t, &self.g.defs())
        {
            let shown = self.show(t).to_string();
            self.diags.push(crate::names::raw_view_struct(&shown, te.span));
            self.expr(x, None);
            return err_expr(span);
        }
        // `e as box dyn Tr` (milestone Y, plan §36.4.2, YD42): the unsizing
        // coercion, the operand checked against the target.
        if matches!(target, Type::DynPtr(..)) {
            let v = self.expr(x, Some(&target));
            // (Milestone LT2x, X1: a cast's bound is inferred, unless the
            // cast writes `+ 'static`.)
            let saved = std::mem::replace(&mut self.dyn_cast, !static_object(te) && !self.in_global);
            let v = self.fit(v, &target, x.span, &Dest::Other);
            self.dyn_cast = saved;
            return hir::Expr { span, ..v };
        }
        // A literal operand takes the target type when it fits, else i64 (or
        // u64 above i64's range): `300 as u8` is 44, `-1 as u64` is all ones.
        let v = if let Some(n) = literal_value(x) {
            let t = match target.int() {
                // An address (milestone H): `0xF000_0000 as *raw u64`.
                None if target.is_raw() && n >= 0 => IntTy::U64,
                Some(t) if n >= t.range().0 && n <= t.range().1 => t,
                _ if n > i64::MAX as i128 => IntTy::U64,
                _ => IntTy::I64,
            };
            self.int_literal(n, t, x.span)
        } else if matches!(target, Type::Ptr(_, View::Raw)) && matches!(x.kind, ast::ExprKind::Binary(..) | ast::ExprKind::Unary(..)) {
            // An address computed from literals (milestone H review):
            // `(BASE + 4) as *raw u32` takes u64, as a bare literal does.
            self.expr(x, Some(&Type::Int(IntTy::U64)))
        } else {
            // `&(*r).f as *raw T`: the view is made only to be cast back to
            // a raw pointer, nothing stores through it (no M1-b warning,
            // the verification's NN1).
            self.raw_cast_operand = target.is_raw() && matches!(x.kind, ast::ExprKind::AddrOf(_));
            let v = self.expr(x, None);
            self.raw_cast_operand = false;
            v
        };
        // To a raw pointer (safe: it makes nothing, and moves nothing), and
        // back (`unsafe`: nothing checks what it points to).
        let raw_from = |t: &Type| match t {
            Type::Ptr(e, View::Mut | View::Const | View::Own) => Some(Type::Ptr(e.clone(), View::Raw)),
            Type::Slice(e, View::Mut | View::Const | View::Own) | Type::Dyn(e) => Some(Type::Slice(e.clone(), View::Raw)),
            Type::Str | Type::String => Some(Type::Slice(Box::new(Type::Int(IntTy::U8)), View::Raw)),
            _ => None,
        };
        if target.is_raw() && raw_from(&v.ty).as_ref() == Some(&target) {
            let kind = if v.ty.is_growable() { H::Slice(Box::new(v), None, None, false) } else { H::Retype(Box::new(v)) };
            return hir::Expr { kind, ty: target, span };
        }
        // Between raw pointers of any two types (C's `void *`): safe to
        // make, like any raw pointer; following it needs `unsafe`.
        if matches!((&v.ty, &target), (Type::Ptr(_, View::Raw), Type::Ptr(_, View::Raw))) {
            return hir::Expr { kind: H::Retype(Box::new(v)), ty: target, span };
        }
        if v.ty.is_raw() && raw_from(&target).as_ref() == Some(&v.ty) && !target.is_growable() {
            if !self.raw_needs_unsafe(span, &format!("convert a raw pointer to a {}", self.show(&target))) {
                return err_expr(span);
            }
            if let Type::Ptr(t, View::Mut) | Type::Slice(t, View::Mut) = &target {
                let t = (**t).clone();
                self.raw_view_warning(span, &t);
            }
            return hir::Expr { kind: H::Retype(Box::new(v)), ty: target, span };
        }
        // Milestone H: a pointer's address, and a raw pointer from one, as
        // Rust's `p as usize` and `a as *const T` (Kl's addresses are u64):
        // safe both ways; following the raw pointer needs `unsafe`.
        match (&v.ty, &target) {
            (Type::Ptr(_, View::Mut | View::Const | View::Raw), Type::Int(IntTy::U64)) | (Type::Int(IntTy::U64), Type::Ptr(_, View::Raw)) => {
                return hir::Expr { kind: H::Cast(Box::new(v)), ty: target, span };
            }
            (Type::Ptr(..), Type::Int(_)) | (Type::Int(_), Type::Ptr(..)) => {
                let d = Diag::error(span, format!("cannot cast {} to {}", self.show(&v.ty), self.show(&target)));
                let d = match (&v.ty, &target) {
                    (Type::Ptr(_, View::Own), _) => d.note(None, "a box's address: make a raw pointer first (`b as *raw T as u64`)"),
                    (_, Type::Ptr(_, View::Raw)) | (Type::Ptr(..), _) => d.note(None, "an address is a u64: `p as u64`, and `a as *raw T` (from a u64)"),
                    _ => d.note(None, "an address converts only to a raw pointer, `a as *raw T`: a view must point at something Kl knows"),
                };
                self.diags.push(d);
                return err_expr(span);
            }
            _ => {}
        }
        // Bytes as a str (milestone S): both are views of bytes, and a str
        // needn't be UTF-8. The str views what the slice views.
        if matches!((&v.ty, &target), (Type::Slice(e, View::Mut | View::Const), Type::Str) if **e == Type::Int(IntTy::U8)) {
            return hir::Expr { kind: H::Retype(Box::new(v)), ty: target, span };
        }
        // Milestone Q: an integer as a bool (`n != 0`), or as a C-like
        // enum (checked: a value that is no variant's panics).
        match (&v.ty, &target) {
            (Type::Int(_), Type::Bool) => return self.int_to_bool(v, span),
            (Type::Int(_), Type::Enum(eid)) => {
                let eid = *eid;
                return self.int_to_enum(v, eid, None, span);
            }
            (Type::Int(_), Type::Tagged(eid)) => {
                let name = self.g.enums[*eid].name.clone();
                self.diags.push(
                    Diag::error(span, format!("cannot cast {} to {name}: an integer converts only to a C-like enum, and `{name}`'s variants hold values", self.show(&v.ty)))
                        .help("build the variant you mean (`E.V(...)`), or match the integer"),
                );
                return err_expr(span);
            }
            _ => {}
        }
        let ok = match (&v.ty, &target) {
            (a, b) if a.is_flexible() || b.is_flexible() => true,
            (Type::Int(_) | Type::Bool | Type::Enum(_), Type::Int(_)) => true,
            (Type::Bool, Type::Bool) => true,
            // Milestone N: between integers and f64, as Rust's `as`: to
            // f64 rounding to nearest, from f64 toward zero, saturating at
            // the integer type's limits, NaN to 0.
            (Type::Int(_) | Type::F64, Type::F64) | (Type::F64, Type::Int(_)) => true,
            _ => false,
        };
        if !ok {
            let msg = format!(
                "cannot cast {} to {} (`as` converts between integers and f64, bools and C-like enums to integers, and integers to bools and C-like enums)",
                self.show(&v.ty),
                self.show(&target)
            );
            let d = Diag::error(span, msg);
            let d = if v.ty == Type::F64 && target == Type::Bool {
                d.help("compare it: `x != 0.0`")
            } else if matches!(v.ty, Type::Bool | Type::Enum(_)) && target == Type::F64 {
                d.help(format!("convert to an integer first: `x as i64 as f64`"))
            } else if raw_from(&v.ty).is_some() || v.ty.is_raw() || target.is_raw() {
                d.note(None, "`as` also makes a raw pointer of the same type from a view or an owner (`p as *raw T`, `xs as []raw T`), and, in `unsafe`, a view or owner back from one; and a raw pointer of any type from another (`p as *raw u8`)")
            } else {
                d
            };
            self.diags.push(d);
            return err_expr(span);
        }
        hir::Expr { kind: H::Cast(Box::new(v)), ty: target, span }
    }

    fn call(&mut self, callee: &ast::Expr, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        // `Dev.reg.trigger()`.
        if let A::Field(base, m) = &callee.kind
            && m.name == "trigger"
        {
            match self.reg_path(base) {
                RegPath::No => {}
                RegPath::Bad => return err_expr(span),
                RegPath::Reg(r, f) => {
                    crate::ide::use_(m.span, crate::ide::Def::Builtin("trigger"));
                    return self.trigger(r, f, args, base.span, span);
                }
            }
        }
        // `Enum.Variant(values)`, or `Enum.f(...)`, an enum's function.
        if let A::Field(base, variant) = &callee.kind
            && let Some(eid) = self.enum_name(base)
        {
            if self.g.methods.contains_key(&(Owner::Enum(eid), variant.name.clone())) {
                return self.assoc_call(Owner::Enum(eid), variant, args, base, expected, span);
            }
            // A trait's function of the enum (milestone W), `Level.unit()`;
            // of a generic enum (milestone X and its review), as a generic
            // struct's: `Tree.size(&t)`, `Tree.<i64>.eq(&t, &u)`.
            let from_int = if self.g.enums[eid].params.is_empty() { variant.name == convert::FROM_INT && !self.g.enums[eid].tagged } else { variant.name == convert::FROM_INT };
            if !self.g.enums[eid].variants.iter().any(|v| v.name == variant.name) && !from_int && self.has_trait_fn(Owner::Enum(eid), variant) {
                return self.assoc_call(Owner::Enum(eid), variant, args, base, expected, span);
            }
            // `E.from_int(n)` of a C-like enum (milestone Q).
            if variant.name == convert::FROM_INT && !self.g.enums[eid].variants.iter().any(|v| v.name == variant.name) {
                if self.g.enums[eid].tagged {
                    let name = self.g.enums[eid].name.clone();
                    self.diags.push(
                        Diag::error(variant.span, format!("`{name}` has no `from_int`: only a C-like enum has one, and `{name}`'s variants hold values"))
                            .help("build the variant you mean (`E.V(...)`), or match the integer"),
                    );
                    for a in args {
                        self.expr(a, None);
                    }
                    return err_expr(span);
                }
                return self.from_int_call(eid, variant, args, span);
            }
            return self.variant(eid, variant, Some(args), base, expected, span);
        }
        // `Struct.f(...)`: a struct's function.
        if let A::Field(base, name) = &callee.kind
            && let Some(sid) = self.struct_name(base)
        {
            return self.assoc_call(Owner::Struct(sid), name, args, base, expected, span);
        }
        // `f.<A>(...)`, `x.m.<A>(...)` (milestone U).
        if let A::TypeArgs(inner, tys) = &callee.kind {
            return self.call_with_type_args(inner, tys, callee.span, args, expected, span);
        }
        // `f64.from_bits(b)` (milestone N); `i64.unit()` (milestone W).
        if let A::Field(base, name) = &callee.kind
            && let Some(t) = self.number_type(base)
        {
            if !(t == Type::F64 && name.name == "from_bits")
                && let Some(x) = self.type_trait_call(&t, name, args, expected, span)
            {
                return x;
            }
            return self.number_call(&t, name, args, span);
        }
        // `<T as Trait>.f(...)` (milestone I).
        if let A::Qualified(t, b, names) = &callee.kind {
            return self.qualified_call(t, b, names, args, expected, span);
        }
        // `Trait.m(...)`, and `T.m(...)` on a type parameter, `Self` or a
        // built-in type (milestone W).
        if let A::Field(base, name) = &callee.kind {
            if let Some(t) = self.trait_name_expr(base) {
                crate::ide::use_(base.span, crate::ide::Def::Trait(t));
                return self.trait_path_call(t, name, args, expected, span);
            }
            // `From.<u16>.from(x)`: the trait's arguments written (milestone
            // I).
            if let A::TypeArgs(tb, tys) = &base.kind
                && let Some(t) = self.trait_name_expr(tb)
            {
                crate::ide::use_(tb.span, crate::ide::Def::Trait(t));
                let ts: Vec<Type> = tys.iter().map(|x| self.resolve_type(x)).collect();
                if ts.iter().any(Type::contains_error) {
                    for a in args {
                        self.expr(a, None);
                    }
                    return err_expr(span);
                }
                return self.trait_path_call_with(t, Some(ts), name, args, expected, span);
            }
            // `I.Item.from(x)`: through associated types (milestone I).
            if let A::Field(..) = &base.kind
                && let Some(st) = self.type_path_expr(base)
            {
                if let Some(x) = self.type_trait_call(&st, name, args, expected, span) {
                    return x;
                }
                let shown = self.show(&st).to_string();
                self.diags.push(Diag::error(name.span, format!("{} has no function `{}` here", crate::names::a_code(&shown), name.name)).note(None, "its functions here are those of the traits it has that this file sees"));
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
            if let Some(st) = self.self_type_expr(base) {
                if let Some(x) = self.type_trait_call(&st, name, args, expected, span) {
                    return x;
                }
                let shown = self.show(&st).to_string();
                self.diags.push(Diag::error(name.span, format!("{} has no function `{}` here", crate::names::a_code(&shown), name.name)).note(None, "its functions here are those of the traits it has that this file sees"));
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
        }
        // `x.f(...)`: a method of x's value, or a function value in its
        // field `f` (not a device's register, which the code below reports).
        if let A::Field(base, name) = &callee.kind
            && !self.names_device(base)
        {
            // The receiver of one of milestone J's combinators takes its
            // type from the one expected of the call where the method's
            // result gives it (plan §30.6.3): only written as `Some(..)`
            // or `None`, and only where no trait of the program has a
            // method of that name (which would come first, §30.6.1).
            let lit = matches!(&base.kind, A::Call(c, _) if matches!(&c.kind, A::Name(n) if matches!(n.as_str(), "Some" | "Ok" | "Err") && self.lookup(n).is_none()));
            let hint = self.combinator_receiver_hint(base, name, expected);
            let b = self.expr(base, hint.as_ref());
            // An atomic operation on an integer (milestone H) or a bool
            // (milestone Q2): a `shared` variable's, or one a pointer
            // points to.
            if let Some(op) = hir::AtomicOp::from_name(&name.name)
                && (b.ty.is_int() || b.ty == Type::Bool || matches!(&b.ty, Type::Ptr(t, _) if t.is_int() || **t == Type::Bool))
            {
                return self.atomic(op, b, base.span, name, args, span);
            }
            // `f.write(...)`, `f.write_debug(...)` (milestone W).
            if matches!(&b.ty, Type::Ptr(t, _) if **t == Type::Formatter) {
                return self.formatter_call(b, base.span, name, args, span);
            }
            // A method of a trait object's trait (milestone Y, plan §36.8.1).
            let b = match self.dyn_method_call(b, base.span, name, args, span) {
                Ok(x) => return x,
                Err(b) => b,
            };
            if hir::AtomicOp::from_name(&name.name).is_some() && matches!(b.ty, Type::Enum(_)) {
                self.diags.push(
                    Diag::error(name.span, format!("`{}` is an atomic operation on an integer or a bool, and this is {}", name.name, self.show(&b.ty)))
                        .note(None, "a `shared` C-like enum is read and written whole, each access volatile: use an integer for a read-modify-write (`shared var state: u8`)"),
                );
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
            // Each built-in type's methods act as inherent ones; another
            // name goes on to the traits (milestone W, plan §25.8).
            let builtin = |c: &Self, ty: &Type| -> Option<u8> {
                if let Some((bk, _)) = c.builtin_receiver(ty) {
                    let ms: &[&str] = match bk {
                        crate::types::Builtin::Option => &["is_some", "is_none", "unwrap", "expect", "unwrap_or"],
                        crate::types::Builtin::Result => &["is_ok", "is_err", "unwrap", "unwrap_err", "expect", "unwrap_or"],
                    };
                    return Some(if ms.contains(&name.name.as_str()) { 1 } else { 0 });
                }
                if let Some((k, _)) = c.range_receiver(ty) {
                    // (`step_by` outside a `for`'s sequence is `Iterator`'s,
                    // milestone I-b, plan §28.7.4; at its top the loop's.)
                    // (So is `rev`, milestone E, plan §35.5.3: `DoubleEndedIterator`'s
                    // off a `for`'s top, main's message where that is hidden.)
                    // (`rev(x)` keeps main's message, the range's.)
                    let adapter = (matches!(name.name.as_str(), "step_by" | "rev") && c.range_adapters.0.contains(&span)) || (name.name == "rev" && !args.is_empty());
                    let own = (k.methods().contains(&name.name.as_str()) && name.name != "rev") || matches!(name.name.as_str(), "start" | "end") || adapter;
                    return Some(if own { 2 } else { 0 });
                }
                if *ty == Type::F64 || matches!(ty, Type::Ptr(t, _) if **t == Type::F64) {
                    return Some(if hir::FloatOp::method(&name.name).is_some() { 3 } else { 0 });
                }
                None
            };
            let b = match builtin(self, &b.ty) {
                Some(0) => match self.trait_method_call(b, base.span, name, args, None, expected, span) {
                    Ok(x) => return x,
                    // (A range's `unzip`: milestone E's message.)
                    Err(b) => match self.unzip_call(b, base.span, name, args, span) {
                        Ok(x) => return x,
                        Err(b) => b,
                    },
                },
                _ => b,
            };
            // A method of `Option` or `Result` (milestone O).
            if self.builtin_receiver(&b.ty).is_some() {
                return self.builtin_method(b, base.span, lit, name, args, expected, span);
            }
            // A method of `Range` or `RangeInclusive` (milestone Q2).
            if self.range_receiver(&b.ty).is_some() {
                return self.range_method(b, base.span, name, args, span);
            }
            // A method of f64 (milestone N).
            if b.ty == Type::F64 || matches!(&b.ty, Type::Ptr(t, _) if **t == Type::F64) {
                return self.float_method(b, base.span, name, args, span);
            }
            // (An instance's methods are its template's, milestone U.)
            if let Some(o) = self.g.template_of(&b.ty)
                && let Some(&fid) = self.g.methods.get(&(o, name.name.clone()))
            {
                return self.method_call(b, base.span, fid, name, args, None, expected, span);
            }
            // A field holding a function value comes before the traits'
            // methods (milestone W); then a trait's method.
            let field_fn = matches!(&auto_deref(b.clone()).ty, Type::Struct(id) if self.g.structs[*id].fields.iter().any(|(n, _)| *n == name.name));
            let b = if field_fn {
                b
            } else {
                match self.trait_method_call(b, base.span, name, args, None, expected, span) {
                    Ok(x) => return x,
                    Err(b) => b,
                }
            };
            // `v.into_iter()` on a `[dyn]T` or `box []T` (milestone I-b,
            // plan §28.7.4, ID39): after every trait.
            let b = match self.into_iter_call(b, base.span, name, args, span) {
                Ok(x) => return x,
                Err(b) => b,
            };
            // The sorts and `retain` (milestone J-b, plan §30.6.4), and an
            // atomic's `fetch_update`: after every trait too.
            let b = match self.slice_method(b, base.span, name, args, expected, span) {
                Ok(x) => return x,
                Err(b) => b,
            };
            // Milestone E's (plan §35.4, §35.3.5): the vector's methods and
            // `unzip`, after every trait too.
            let b = match self.dyn_method(b, base.span, name, args, span) {
                Ok(x) => return x,
                Err(b) => b,
            };
            let b = match self.unzip_call(b, base.span, name, args, span) {
                Ok(x) => return x,
                Err(b) => b,
            };
            // Milestone LT2's (plan §38.29.4): `iter`, `iter_mut`, `bytes`,
            // `copied`, `cloned`, after every other method.
            let b = match self.views_method(b, base.span, name, args, span) {
                Ok(x) => return x,
                Err(b) => b,
            };
            let b = match self.not_double_ended(b, name, args, span) {
                Ok(x) => return x,
                Err(b) => b,
            };
            let b = match self.fetch_update(b, base.span, name, args, span) {
                Ok(x) => return x,
                Err(b) => b,
            };
            let f = self.field_access(b, base.span, name, callee.span, true);
            crate::ide::expr(callee.span, &f.ty);
            return self.call_value(f, callee, args, span);
        }
        if let A::Name(name) = &callee.kind {
            let var_ty = match self.lookup(name) {
                Some(id) => Some(self.locals[id].ty.clone()),
                None => self.g.global_ids.get(self.g.key(name, callee.span).as_ref()).map(|&k| self.g.globals[k].ty.clone().unwrap_or(Type::Error)),
            };
            if let Some(ty) = var_ty {
                // A closure or a value of an `Fn`-bounded type (milestone J).
                if self.callable(&ty) {
                    let f = self.expr(callee, None);
                    return self.call_callable(f, callee.span, Some(name), args, span);
                }
                if !matches!(ty, Type::Fn(..)) && !ty.is_flexible() {
                    let msg = format!("`{name}` is a variable of type {}, not a function", self.show(&ty));
                    self.error(callee.span, msg);
                    for a in args {
                        self.expr(a, None);
                    }
                    return err_expr(span);
                }
                // A function value in a variable: an indirect call, below.
            } else {
                return self.named_call(name, callee.span, args, expected, span);
            }
        }
        let f = self.expr(callee, None);
        self.call_value(f, callee, args, span)
    }

    /// A call of the function value `f` (written `callee`).
    fn call_value(&mut self, f: hir::Expr, callee: &ast::Expr, args: &[ast::Expr], span: Span) -> hir::Expr {
        // A closure, a value of an `Fn`-bounded type, or a view of one
        // (milestone J, plan §30.4.4): a field `s.f(x)` too (JD11).
        if self.callable(&f.ty) {
            let name = match &callee.kind {
                A::Name(n) => Some(n.clone()),
                A::Field(_, n) => Some(n.name.clone()),
                _ => None,
            };
            return self.call_callable(f, callee.span, name.as_deref(), args, span);
        }
        let (params, ret) = match &f.ty {
            Type::Fn(ps, r) => (ps.clone(), (**r).clone()),
            Type::Never | Type::Error => {
                let vals = args.iter().map(|a| self.expr(a, None)).collect();
                let ty = f.ty.clone();
                return hir::Expr { kind: H::CallIndirect(Box::new(f), vals), ty, span };
            }
            t => {
                let msg = format!("cannot call a value of type {} (not a function)", self.show(t));
                let mut d = Diag::error(callee.span, msg);
                if let A::Field(_, n) = &callee.kind
                    && matches!(n.name.as_str(), "len" | "cap")
                    && matches!(f.kind, H::Len(_) | H::Cap(_))
                {
                    d = d.note(None, format!("`.{}` is a built-in field, written without `()`", n.name));
                }
                // A field named like one of `Iterator`'s methods on an
                // iterator (IB17's trap; the tools review of I-b, NIT 4).
                if let A::Field(_, n) = &callee.kind
                    && let H::Field(base, _) = &f.kind
                    && let Some(it) = self.g.traits.lang.iterator
                    && self.g.traits.defs[it.0].methods.iter().any(|m| m.name == n.name)
                    && crate::types::is_iterator(&base.ty, &self.g.defs())
                {
                    let ty = self.show(&base.ty).to_string();
                    d = d.note(None, format!("`{}` is a field of `{ty}`, which comes before `Iterator.{}`: a struct's field is found before a trait's method", n.name, n.name)).help(format!("call the method as `Iterator.{}(x)`, or rename the field", n.name));
                }
                self.diags.push(d);
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
        };
        let what = match &callee.kind {
            A::Name(n) => format!("`{n}`"),
            _ => format!("this function value ({})", self.show(&f.ty)),
        };
        match self.args(&params, args, &what, None, span, None, None) {
            Some(vals) => hir::Expr { kind: H::CallIndirect(Box::new(f), vals), ty: ret, span },
            None => err_expr(span),
        }
    }

    /// `base.field` once the base is checked (`b`): a struct's field, `.len`
    /// or `.cap`, through a pointer if need be. For a call (`call`), the
    /// field holds the function value called; a method of that name is
    /// handled before (milestone R), and is an error here otherwise.
    fn field_access(&mut self, b: hir::Expr, base_span: Span, field: &ast::Ident, span: Span, call: bool) -> hir::Expr {
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        // (A raw slice's `.len` is its own: no `unsafe`.)
        if matches!(b.ty, Type::Ptr(_, View::Raw)) && !self.raw_needs_unsafe(base_span, "read a field through a raw pointer") {
            return err_expr(span);
        }
        // `p.len` without `()` of a method `len`.
        if !call
            && let Some(o) = crate::names::owner_of(&b.ty)
            && let Some(&fid) = self.g.methods.get(&(o, field.name.clone()))
        {
            crate::ide::use_(field.span, crate::ide::Def::Func(fid));
            let tn = self.g.owner_name(o).to_string();
            let sig = &self.g.funcs[fid];
            let d = if sig.method.as_ref().is_some_and(|m| m.recv.is_some()) {
                Diag::error(field.span, format!("`{}` is a method of `{tn}`, so it must be called: `.{}(...)`", field.name, field.name))
                    .note(Some(sig.span), "it is declared here")
                    .help(format!("as a function value, it is `{tn}.{}` (it takes the receiver as its first argument)", field.name))
            } else {
                Diag::error(field.span, format!("`{}` is an associated function of `{tn}` (it has no `self`), so it isn't reached through a value", field.name))
                    .note(Some(sig.span), "it is declared here")
                    .help(format!("call it `{tn}.{}(...)`", field.name))
            };
            self.diags.push(d);
            return err_expr(span);
        }
        if !call && self.builtin_receiver(&b.ty).is_some() {
            return self.builtin_field(&b, field, span);
        }
        let b = auto_deref(b);
        // A range's fields and methods (milestone Q2).
        if self.range_receiver(&b.ty).is_some()
            && let Some(x) = self.range_field(b.clone(), field, call, span)
        {
            return x;
        }
        // A range of a type parameter (milestone U, D10): no methods, as
        // no `for` (the review's m4).
        if call
            && let Type::Struct(id) = &b.ty
            && self.g.structs[*id].generic.as_ref().is_some_and(|(_, a)| crate::types::has_param(a, &self.g.defs()))
        {
            let shown = self.show(&b.ty).to_string();
            self.error(field.span, format!("`{}` of {} needs its ends to be of an integer type, and a type parameter can't promise that", field.name, crate::names::a_code(&shown)));
            return err_expr(span);
        }
        match &b.ty {
            // A closure (milestone J): its captures aren't fields, and it
            // has no methods; it is called, `f(x)`.
            Type::Struct(id) if crate::types::closure_of(*id, &self.g.defs()).is_some() => {
                let shown = self.show(&b.ty).to_string();
                if call && matches!(field.name.as_str(), "call" | "call_mut" | "call_once") {
                    self.diags.push(
                        Diag::error(field.span, format!("`{}` can't be called by its name: call the value, `f(x)`", field.name))
                            .note(None, "closures and function values are called with parentheses; `f(x)` makes the `Fn` trait's call"),
                    );
                } else {
                    let what = if call { "method" } else { "field" };
                    self.diags.push(Diag::error(field.span, format!("{} has no {what} `{}`", crate::names::a_code(&shown), field.name)).note(None, "a closure's captures aren't fields, and a closure has no methods: it is called, `f(x)`"));
                }
                err_expr(span)
            }
            Type::Struct(id) => {
                let def = &self.g.structs[*id];
                match def.fields.iter().position(|(n, _)| *n == field.name) {
                    Some(i) => {
                        crate::ide::use_(field.span, crate::ide::Def::Field(*id, i));
                        let t = def.fields[i].1.clone();
                        // Read-only is deep through a view struct (milestone
                        // V-b, plan §37.4.5, VB40, VB49): a field reached
                        // through a read-only view of one has its read-only
                        // type.
                        let t = if ro_through_vs(&b, &self.g.defs()) { self.ro_type(&t) } else { t };
                        mk(H::Field(Box::new(b), i), t)
                    }
                    // A tuple's elements are `.0`, `.1`, ... (milestone Q).
                    None if def.tuple => {
                        let n = def.fields.len();
                        let which = if n == 1 { "`.0`".to_string() } else { format!("`.0` to `.{}`", n - 1) };
                        let msg = format!("the tuple {} has no element `.{}`: it has {n} ({which})", def.name, field.name);
                        self.error(field.span, msg);
                        err_expr(span)
                    }
                    None => {
                        let names: Vec<_> = def.fields.iter().map(|(n, _)| n.as_str()).collect();
                        let methods = self.method_names(Owner::Struct(*id), true);
                        // (klc's library types as they are written,
                        // `iter.IntoIter<i64>`: milestone LT3b, M10, LD476.)
                        let dn = crate::names::shown_msg(&def.name);
                        let (msg, note) = if call {
                            let mut note = format!("its fields are: {}", names.join(", "));
                            if !methods.is_empty() {
                                note = format!("its methods are: {}; {note}", methods.join(", "));
                            }
                            (format!("struct `{dn}` has no method `{}`", field.name), note)
                        } else {
                            (format!("struct `{dn}` has no field `{}`", field.name), format!("its fields are: {}", names.join(", ")))
                        };
                        let seen = self.visible_method_names(Owner::Struct(*id), true, field.span);
                        let cands: Vec<&str> = if call { seen.iter().map(String::as_str).collect() } else { names.clone() };
                        let mut d = Diag::error(field.span, msg).note(None, note);
                        if call && let Some(n) = self.iterator_method_note(&b.ty, &field.name, field.span) {
                            d = d.note(None, n);
                        }
                        // (Another method's own `where` on this type: the
                        // second verification's MINOR 1.)
                        if call && let Some(n) = self.own_where_note_ty(&b.ty) {
                            d = d.note(None, n);
                        }
                        self.diags.push(d.did_you_mean(&field.name, field.span, cands));
                        err_expr(span)
                    }
                }
            }
            Type::Enum(id) | Type::Tagged(id) if call => {
                let id = *id;
                let name = self.g.enums[id].name.clone();
                let mut d = Diag::error(field.span, format!("enum `{name}` has no method `{}`", field.name));
                let methods = self.method_names(Owner::Enum(id), true);
                if !methods.is_empty() {
                    d = d.note(None, format!("its methods are: {}", methods.join(", ")));
                }
                if let Some(n) = self.iterator_method_note(&b.ty, &field.name, field.span) {
                    d = d.note(None, n);
                }
                let seen = self.visible_method_names(Owner::Enum(id), true, field.span);
                self.diags.push(d.did_you_mean(&field.name, field.span, seen.iter().map(String::as_str)));
                err_expr(span)
            }
            Type::Array(..) | Type::Slice(..) | Type::Str | Type::Dyn(_) | Type::String if field.name == "len" => {
                crate::ide::use_(field.span, crate::ide::Def::Builtin("len"));
                mk(H::Len(Box::new(b)), I64)
            }
            Type::Dyn(_) | Type::String if field.name == "cap" => {
                crate::ide::use_(field.span, crate::ide::Def::Builtin("cap"));
                mk(H::Cap(Box::new(b)), I64)
            }
            Type::Never => b,
            Type::Error => err_expr(span),
            // A trait object (milestone Y, plan §36.7.3): no fields.
            t @ Type::DynPtr(..) if !call => {
                let msg = format!("a `{}` has no fields: the type behind it isn't known here; call its methods", self.show(t));
                self.error(field.span, msg);
                err_expr(span)
            }
            t if call => {
                let msg = format!("type {} has no method `{}`", self.show(t), field.name);
                // A trait seen here has a method of that name (milestone
                // W's review, tools D10): a built-in type has the methods
                // of the traits it implements, so U's note would be wrong.
                let tr = self.traits_visible(field.span).into_iter().find(|t| self.g.traits.defs[t.0].methods.iter().any(|m| m.name == field.name));
                let note = match tr {
                    Some(_) if matches!(t, Type::Str | Type::Slice(..)) => format!("a trait's method can't be called on {}, a view: its `self` would be a view of a view", crate::names::a_code(&self.show(t).to_string())),
                    Some(tr) => format!("`{}` is a method of the trait `{}`, which {} doesn't implement", field.name, self.g.trait_name(tr), crate::names::a_code(&self.show(t).to_string())),
                    // (Not "built-in types have none": ranges, `[dyn]T` and
                    // `box []T` have some since I-b, the tools review's
                    // MINOR 3.)
                    None if field.name == "into_iter" => format!("`into_iter()` is a `[dyn]T`'s or a `box []T`'s (it moves the elements out); {} has none: loop over it with `for`", crate::names::a_code(&self.show(t).to_string())),
                    None => "methods are declared on structs and enums (in `impl Type { ... }`) and by traits; a built-in type has only the few Kl gives it (the guide's chapter 21)".to_string(),
                };
                self.diags.push(Diag::error(field.span, msg).note(None, note));
                err_expr(span)
            }
            Type::F64 if hir::FloatOp::method(&field.name).is_some() => {
                let n = &field.name;
                self.diags.push(Diag::error(field.span, format!("`{n}` is a method of f64, so it must be called: `.{n}()`")).note(None, "f64's methods aren't function values"));
                err_expr(span)
            }
            t => {
                let msg = format!("type {} has no field `{}`", self.show(t), field.name);
                self.error(field.span, msg);
                err_expr(span)
            }
        }
    }

    /// The names of the methods of `o` (with a receiver, when `recv`; else
    /// its associated functions), for messages.
    /// The methods (`recv`) or associated functions of `o` that code at
    /// `at` may call (a private one only in its own module), for "did you
    /// mean".
    fn visible_method_names(&self, o: Owner, recv: bool, at: Span) -> Vec<String> {
        let here = self.g.mods.at(at.lo);
        self.method_names(o, recv)
            .into_iter()
            .filter(|n| {
                self.g.methods.get(&(o, n.clone())).is_some_and(|&id| {
                    let f = &self.g.funcs[id];
                    f.method.as_ref().is_some_and(|m| m.public) || self.g.mods.at(f.span.lo) == here
                })
            })
            .collect()
    }

    fn method_names(&self, o: Owner, recv: bool) -> Vec<String> {
        let mut v: Vec<(u32, String)> = self
            .g
            .methods
            .iter()
            .filter(|((ow, _), _)| *ow == o)
            .filter(|(_, id)| self.g.funcs[**id].method.as_ref().is_some_and(|m| m.recv.is_some() == recv))
            .map(|((_, n), id)| (self.g.funcs[*id].span.lo, n.clone()))
            .collect();
        v.sort();
        v.into_iter().map(|(_, n)| n).collect()
    }

    /// Is `e` the name of a struct (and not of a local)? Then `e.f` is one
    /// of its functions (milestone R).
    fn struct_name(&self, e: &ast::Expr) -> Option<usize> {
        let id = match self.lookup_type_name(e) {
            Some((false, id)) => Some(id),
            _ => None,
        };
        if let Some(id) = id {
            crate::ide::use_(type_name_span(e), crate::ide::Def::Struct(id));
        }
        id
    }

    /// Does `e` name a device (`Dev`) or a register (`Dev.reg`), not a
    /// local? (Without reporting anything.)
    fn names_device(&self, e: &ast::Expr) -> bool {
        let dev = |e: &ast::Expr| matches!(&e.kind, A::Name(n) if self.lookup(n).is_none() && self.g.device_ids.contains_key(n));
        match &e.kind {
            A::Field(b, _) => dev(b),
            _ => dev(e),
        }
    }

    /// The function `fid` of a type, used at `span` (its name): a private
    /// one only in its own module (reported).
    fn method_visible(&mut self, fid: usize, span: Span) -> bool {
        let sig = &self.g.funcs[fid];
        let Some(m) = &sig.method else { return true };
        let (here, there) = (self.g.mods.at(span.lo), self.g.mods.at(sig.span.lo));
        if m.public || here == there {
            return true;
        }
        let info = &self.g.mods.list[there];
        let what = if m.recv.is_some() { "method" } else { "function" };
        let tn = self.g.owner_name(m.owner).to_string();
        let uns = if sig.unsafe_ { "unsafe " } else { "" };
        self.diags.push(
            Diag::error(span, format!("the {what} `{}` of `{tn}` is private to module `{}`", m.name, info.name))
                .note(Some(sig.span), format!("`{}` is declared here, without `pub`", m.name))
                .help(format!("if other modules should use it, add `pub` in {}: `pub {uns}fn {}`", info.path, m.name)),
        );
        false
    }

    /// `T.f` without a call: function `f` of the struct or enum `o` as a
    /// function value (a method takes its receiver as the first argument).
    fn method_value(&mut self, o: Owner, name: &ast::Ident, base: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        // A trait's function of the type as a value (milestone W); one
        // the type has for other type arguments, or type arguments that
        // don't fit, said so (milestone X's review).
        if !self.g.methods.contains_key(&(o, name.name.clone())) {
            match self.assoc_self(o, base) {
                traits::Assoc::Type(st) => {
                    if let Some(x) = self.type_trait_value(&st, name, expected, span) {
                        return x;
                    }
                    if self.trait_fn_unmet(o, &st, name, false, span) {
                        return err_expr(span);
                    }
                }
                traits::Assoc::BadArgs(reported) if self.has_trait_fn(o, name) => {
                    if !reported {
                        self.assoc_args_error(o, base);
                    }
                    return err_expr(span);
                }
                _ => {}
            }
        }
        // A generic type named bare: `Self` inferred from the function
        // type expected (milestone X).
        if !self.g.methods.contains_key(&(o, name.name.clone()))
            && let Some(x) = self.bare_generic_trait_value(o, base, name, expected, span)
        {
            return x;
        }
        let tn = self.g.owner_name(o).to_string();
        let Some(&fid) = self.g.methods.get(&(o, name.name.clone())) else {
            let fns: Vec<String> = self.method_names(o, false).into_iter().chain(self.method_names(o, true)).collect();
            let mut d = Diag::error(name.span, format!("`{tn}` has no function `{}`", name.name));
            if fns.is_empty() {
                d = d.note(None, format!("`{tn}` is a type: `{tn}.f` names one of its functions, declared in `impl {tn} {{ ... }}`"));
            } else {
                d = d.note(None, format!("its functions are: {}", fns.join(", ")));
            }
            let seen: Vec<String> = self.visible_method_names(o, false, name.span).into_iter().chain(self.visible_method_names(o, true, name.span)).collect();
            self.diags.push(d.did_you_mean(&name.name, name.span, seen.iter().map(String::as_str)));
            return err_expr(span);
        };
        crate::ide::use_(name.span, crate::ide::Def::Func(fid));
        if !self.method_visible(fid, name.span) {
            return err_expr(span);
        }
        let sig = &self.g.funcs[fid];
        if sig.unsafe_ {
            let n = crate::names::shown_msg(&sig.key);
            self.diags.push(
                Diag::error(span, format!("`{n}` is an `unsafe fn`: it can only be called, in `unsafe` code, not used as a function value"))
                    .note(Some(sig.span), "it is declared here")
                    .note(None, format!("a call of a function value needs no `unsafe`, so it would call `{n}` unchecked"))
                    .help(format!("wrap the call in a Kl function that ensures what `{n}` needs, and use that")),
            );
            return err_expr(span);
        }
        // A generic type's function (milestone U): its `impl`'s type
        // arguments written on the type, the rest inferred.
        if !sig.generics.is_empty() {
            let Some(known) = self.impl_args_written(fid, base) else { return err_expr(span) };
            return self.generic_fn_value_known(fid, known, expected, span);
        }
        if let A::TypeArgs(..) = &base.kind {
            let tn = self.g.owner_name(o).to_string();
            self.diags.push(Diag::error(base.span, format!("`{tn}` isn't generic, so it takes no type arguments")).help("leave out the `.<...>`"));
            return err_expr(span);
        }
        let ty = Type::Fn(sig.params.clone(), Box::new(sig.ret.clone()));
        if self.opts.linux_mmio {
            self.g.linux_calls.borrow_mut().push((self.func_id, fid, name.span));
        }
        hir::Expr { kind: H::FuncRef(fid, Vec::new()), ty, span }
    }

    /// `T.f(args)`: function `f` of the struct or enum `o`, called with
    /// all its arguments (a method's receiver first, as written).
    fn assoc_call(&mut self, o: Owner, name: &ast::Ident, args: &[ast::Expr], base: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        // A trait's function of the type (milestone W): `Square.unit()`,
        // `Square.area(&s)`; one the type has for other type arguments,
        // or type arguments that don't fit, said so (milestone X's review).
        if !self.g.methods.contains_key(&(o, name.name.clone())) {
            let refused = match self.assoc_self(o, base) {
                traits::Assoc::Type(st) => {
                    if let Some(x) = self.type_trait_call(&st, name, args, expected, span) {
                        return x;
                    }
                    self.trait_fn_unmet(o, &st, name, true, span)
                }
                traits::Assoc::BadArgs(reported) if self.has_trait_fn(o, name) => {
                    if !reported {
                        self.assoc_args_error(o, base);
                    }
                    true
                }
                _ => false,
            };
            if refused {
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
        }
        // A generic type named bare: `Self` inferred (milestone W's review,
        // core NIT 1).
        if !self.g.methods.contains_key(&(o, name.name.clone()))
            && let Some(x) = self.bare_generic_trait_call(o, base, name, args, expected, span)
        {
            return x;
        }
        let Some(&fid) = self.g.methods.get(&(o, name.name.clone())) else {
            self.method_value(o, name, base, None, span); // reports it
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        };
        crate::ide::use_(name.span, crate::ide::Def::Func(fid));
        if !self.method_visible(fid, name.span) {
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        let sig = &self.g.funcs[fid];
        let (params, ret, decl, names) = (sig.params.clone(), sig.ret.clone(), sig.span, sig.param_names.clone());
        let shown = crate::names::shown_msg(&sig.key);
        if sig.unsafe_ {
            self.extern_needs_unsafe(&shown, name.span, decl, false, span);
        }
        // A generic type's function (milestone U): `Stack.new()`,
        // `Stack.<i64>.new()`, `Self.new()`.
        if !sig.generics.is_empty() {
            let Some(known) = self.impl_args_written(fid, base) else {
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            };
            let Some((targs, vals)) = self.generic_args(fid, &params, &ret, args, known, expected, &format!("`{shown}`"), Some((&shown, &names)), span) else {
                return err_expr(span);
            };
            self.call_edges(fid, &targs, span);
            crate::ide::inst(name.span, &self.g.funcs[fid].generics, &targs);
            let ty = self.subst_all(&ret, &self.g.funcs[fid].generics.clone(), &targs);
            return hir::Expr { kind: H::Call(fid, targs, vals, self.take_call()), ty, span };
        }
        if let A::TypeArgs(..) = &base.kind {
            let tn = self.g.owner_name(o).to_string();
            self.diags.push(Diag::error(base.span, format!("`{tn}` isn't generic, so it takes no type arguments")).help("leave out the `.<...>`"));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        match self.args(&params, args, &format!("`{shown}`"), Some(decl), span, Some((&shown, &names)), Some((fid, 0))) {
            Some(vals) => {
                if self.opts.linux_mmio {
                    self.g.linux_calls.borrow_mut().push((self.func_id, fid, name.span));
                }
                hir::Expr { kind: H::Call(fid, Vec::new(), vals, self.g.call_id()), ty: ret, span }
            }
            None => err_expr(span),
        }
    }

    /// `r.f(args)` (`r` checked, written at `rspan`): the method `fid`,
    /// with the receiver passed as its first argument, exactly as the
    /// explicit form would pass it: `T.f(&r, args)` for `self` and `var
    /// self`, `T.f(r, args)` for `self: Self` (on a view `r`, `r` and `*r`).
    #[allow(clippy::too_many_arguments)]
    fn method_call(&mut self, r: hir::Expr, rspan: Span, fid: usize, name: &ast::Ident, args: &[ast::Expr], own: Option<Vec<Type>>, expected: Option<&Type>, span: Span) -> hir::Expr {
        crate::ide::use_(name.span, crate::ide::Def::Func(fid));
        let sig = &self.g.funcs[fid];
        let m = sig.method.clone().unwrap();
        let (params, ret, decl, names) = (sig.params.clone(), sig.ret.clone(), sig.span, sig.param_names.clone());
        let shown = crate::names::shown_msg(&sig.key);
        let unsafe_ = sig.unsafe_;
        if !self.method_visible(fid, name.span) {
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        let Some(kind) = m.recv else {
            let tn = self.g.owner_name(m.owner).to_string();
            self.diags.push(
                Diag::error(name.span, format!("`{}` is an associated function of `{tn}` (it has no `self`), so it isn't called on a value", m.name))
                    .note(Some(decl), "it is declared here")
                    .help(format!("call it `{tn}.{}(...)`", m.name)),
            );
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        };
        if unsafe_ {
            self.extern_needs_unsafe(&shown, name.span, decl, false, span);
        }
        let what = format!("the method `{shown}`");
        // A generic type's method (milestone U): its `impl`'s type
        // arguments are the receiver's, its own written (`own`) or inferred.
        let (targs, rest, recv_want, ret, temp, recv) = if self.g.funcs[fid].generics.is_empty() {
            let (temp, recv) = self.receiver(r, rspan, kind, &params[0], &shown);
            let rest = self.args(&params[1..], args, &what, Some(decl), span, Some((&shown, &names[1..])), Some((fid, 1)));
            (Vec::new(), rest, params[0].clone(), ret, temp, recv)
        } else {
            let gens = self.g.funcs[fid].generics.clone();
            let k = self.g.funcs[fid].impl_generics;
            let mut known: Vec<Option<Type>> = vec![None; gens.len()];
            if let Some((_, _, rargs)) = receiver_owner(&r.ty).and_then(|t| crate::types::generic_parts(t, &self.g.defs()))
                && rargs.len() == k
            {
                for (i, a) in rargs.into_iter().enumerate() {
                    known[i] = Some(a);
                }
            }
            if let Some(ts) = own {
                for (i, t) in ts.into_iter().enumerate() {
                    known[k + i] = Some(t);
                }
            }
            let want = self.subst_known(&params[0], &gens, &known);
            let (temp, recv) = self.receiver(r, rspan, kind, &want, &shown);
            match self.generic_args(fid, &params[1..], &ret, args, known, expected, &what, Some((&shown, &names[1..])), span) {
                Some((targs, rest)) => {
                    let ret = self.subst_all(&ret, &gens, &targs);
                    self.call_edges(fid, &targs, span);
                    crate::ide::inst(name.span, &gens, &targs);
                    (targs, Some(rest), want, ret, temp, recv)
                }
                None => return err_expr(span),
            }
        };
        let _ = recv_want;
        let Some(rest) = rest else { return err_expr(span) };
        if self.opts.linux_mmio {
            self.g.linux_calls.borrow_mut().push((self.func_id, fid, name.span));
        }
        let mut vals = vec![recv];
        vals.extend(rest);
        let call = hir::Expr { kind: H::Call(fid, targs, vals, self.take_call()), ty: ret.clone(), span };
        match temp {
            // A temporary receiver lives in a hidden local for the call:
            // `{ let tmp = r; T.f(&tmp, args) }`.
            Some((id, init)) => {
                let blk = hir::Block { stmts: vec![hir::Stmt::Let(id, init)], tail: Some(Box::new(call)), ty: ret.clone(), end: Default::default(), drops: Vec::new() };
                hir::Expr { kind: H::Block(blk), ty: ret, span }
            }
            None => call,
        }
    }

    /// The receiver argument of a method call: `r` (checked, written at
    /// `rspan`) passed for a receiver of `kind` whose parameter type is
    /// `want`. A view of a temporary needs a place: then the hidden local
    /// and its value come first.
    fn receiver(&mut self, r: hir::Expr, rspan: Span, kind: ast::Recv, want: &Type, shown: &str) -> (Option<(LocalId, hir::Expr)>, hir::Expr) {
        use ast::Recv;
        // A `var self` receiver reached through a user index is written
        // through `index_mut` (milestone I, plan §28.5.5).
        let r = if kind == Recv::Mut { self.writable_place(r) } else { r };
        let with_ty = |x: hir::Expr, ty: &Type| hir::Expr { ty: ty.clone(), ..x };
        if r.ty.is_flexible() || want.contains_error() {
            return (None, r);
        }
        let deref = |x: hir::Expr| {
            let ty = match &x.ty {
                Type::Ptr(t, _) => (**t).clone(),
                t => t.clone(),
            };
            hir::Expr { kind: H::Deref(Box::new(x)), ty, span: rspan }
        };
        // A view of a box (`*box T`): the box it points to is the receiver,
        // as `*r` would be the explicit argument.
        let r = match &r.ty {
            Type::Ptr(inner, View::Mut | View::Const) if matches!(&**inner, Type::Ptr(_, View::Own)) => deref(r),
            _ => r,
        };
        match &r.ty {
            Type::Ptr(_, View::Raw) => {
                if !self.raw_needs_unsafe(rspan, "call a method through a raw pointer") {
                    return (None, err_expr(rspan));
                }
                match kind {
                    // `*r`, as the explicit `T.f(*r)` (in `unsafe`).
                    Recv::Value => (None, deref(r)),
                    _ => {
                        let r = hir::Expr { kind: H::Retype(Box::new(r.clone())), ty: mutable_view(&r.ty), span: rspan };
                        (None, with_ty(r, want))
                    }
                }
            }
            Type::Ptr(_, View::Own) => match kind {
                // What the box holds: a move out of it for owners (`*b`).
                Recv::Value => (None, deref(r)),
                Recv::Ref => (None, self.lend(r, want, &Dest::Other)),
                Recv::Mut => {
                    let lent = self.lend(r.clone(), &const_view(want), &Dest::Other);
                    if matches!(self.place_access(&r), Access::Write) {
                        (None, with_ty(lent, want))
                    } else {
                        self.recv_read_only(&lent, rspan, shown);
                        (None, err_expr(rspan))
                    }
                }
            },
            Type::Ptr(_, v) => match kind {
                Recv::Value => (None, deref(r)),
                Recv::Ref => (None, with_ty(r, want)),
                Recv::Mut if *v == View::Mut => (None, r),
                Recv::Mut => {
                    self.recv_read_only(&r, rspan, shown);
                    (None, err_expr(rspan))
                }
            },
            // The value itself: a copy, or a move of an owner.
            _ => self.receiver_place(r, rspan, kind, want, shown),
        }
    }

    /// The receiver of a method of `kind` that takes the value `r` itself
    /// (a copy or a move for `self: Self`), or its address (a temporary's,
    /// in a hidden local, if need be).
    fn receiver_place(&mut self, r: hir::Expr, rspan: Span, kind: ast::Recv, want: &Type, shown: &str) -> (Option<(LocalId, hir::Expr)>, hir::Expr) {
        use ast::Recv;
        match &r.ty {
            _ if kind == Recv::Value => (None, r),
            _ => {
                if self.shared_root(&r).is_some() {
                    self.shared_no_view(&r, rspan, "call a method of");
                    return (None, err_expr(rspan));
                }
                if self.misaligned(&r).is_some() {
                    self.misaligned_no_view(&r, rspan, "call a method of");
                    return (None, err_expr(rspan));
                }
                let place = matches!(r.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_));
                let access = if place { self.place_access(&r) } else { Access::Temp };
                match access {
                    Access::Write => {
                        // A `var self` method on raw memory (M1-b).
                        if kind == Recv::Mut && through_raw(&r) {
                            let t = r.ty.clone();
                            self.raw_view_warning(rspan, &t);
                        }
                        (None, hir::Expr { kind: H::AddrOf(Box::new(r)), ty: want.clone(), span: rspan })
                    }
                    Access::Read(_) => {
                        let p = hir::Expr { kind: H::AddrOf(Box::new(r)), ty: const_view(want), span: rspan };
                        if kind == Recv::Mut {
                            self.recv_read_only(&p, rspan, shown);
                            return (None, err_expr(rspan));
                        }
                        (None, p)
                    }
                    Access::Temp => {
                        if let Some(why) = self.no_temp_receiver(&r, kind) {
                            self.recv_not_place(&r, rspan, shown, kind, why);
                            return (None, err_expr(rspan));
                        }
                        let ty = r.ty.clone();
                        let id = self.declare_hidden(&format!("self${shown}$"), ty.clone(), kind == Recv::Mut, rspan);
                        let local = hir::Expr { kind: H::Local(id), ty, span: rspan };
                        (Some((id, r)), hir::Expr { kind: H::AddrOf(Box::new(local)), ty: want.clone(), span: rspan })
                    }
                }
            }
        }
    }

    /// Why a receiver that isn't a place (`r`) can't be kept in a hidden
    /// local for a view receiver, as the explicit `&r` couldn't be taken:
    /// `var self` needs a place (what it changes must be stored back
    /// somewhere: a register field, or a temporary nobody sees again);
    /// and an `if`, `match` or block whose value owns memory would move
    /// the owner it gives (a local's) into the temporary. A call's or a
    /// literal's value is fresh, so `self` may view a copy of it.
    fn no_temp_receiver(&self, r: &hir::Expr, kind: ast::Recv) -> Option<&'static str> {
        if kind == ast::Recv::Mut && !(self.j_temp && !matches!(r.kind, H::RegRead(_))) {
            return Some(if matches!(r.kind, H::RegRead(_)) { "register" } else { "temporary" });
        }
        let moves = matches!(r.kind, H::If(..) | H::Match(..) | H::Block(_) | H::Loop(_));
        (moves && crate::types::owns(&r.ty, &self.g.defs())).then_some("owner")
    }

    /// A view receiver that isn't a place, refused (`no_temp_receiver`).
    fn recv_not_place(&mut self, r: &hir::Expr, span: Span, shown: &str, kind: ast::Recv, why: &str) {
        let mname = shown.rsplit('.').next().unwrap_or(shown);
        let ty = self.show(&r.ty);
        let reg = match &r.kind {
            H::RegRead(acc) => {
                let def = &self.g.regs[acc.reg];
                match acc.field.and_then(|(lo, _)| def.fields.iter().find(|f| f.lo == lo)) {
                    Some(f) => format!("{}.{}", def.full_name, f.name),
                    None => def.full_name.clone(),
                }
            }
            _ => String::new(),
        };
        let d = match (why, kind) {
            ("register", _) => Diag::error(span, format!("a device register has no address to point to (each use reads the register), so the method `{shown}` (`var self`) can't change it"))
                .note(None, "the explicit call would take `&` of the register, which is refused")
                .help(format!("read the register into a `var`, call the method, and write it back: `var v = {reg}; v.{mname}(); {reg} = v;`")),
            ("temporary", _) => Diag::error(span, format!("the method `{shown}` takes `var self`, which needs a place to change, and this {ty} is a temporary value"))
                .note(None, "the explicit call would take `&` of the value, and a temporary has no address; what the method changed would be lost")
                .help("store it in a `var` first, and call the method on that"),
            _ => Diag::error(span, format!("this {ty} comes from an `if`, `match` or block, so viewing it for the method `{shown}` would move the owner it gives into a temporary"))
                .note(None, "the explicit call would take `&` of a temporary value, which is refused")
                .help("store it in a variable first, or call the method in each branch"),
        };
        self.diags.push(d);
    }

    /// A `var self` method called on a read-only receiver (`p`, the view
    /// it would be given).
    #[track_caller]
    fn recv_read_only(&mut self, p: &hir::Expr, span: Span, shown: &str) {
        let (origin, notes, fix) = self.const_origin(p, "pointer");
        let mname = shown.rsplit('.').next().unwrap_or(shown);
        let mut d = Diag::error(span, format!("the method `{shown}` takes `var self`, a writable view, but {origin}"));
        for (at, n) in notes {
            d = d.note(at, n);
        }
        if let H::Local(id) = &p.kind
            && self.locals[*id].name == "self"
            && self.recv == Some(ast::Recv::Ref)
        {
            d = d.help("this method has a read-only `self`: declare it `var self` to call methods that change it");
        } else if let Some(f) = fix {
            d = d.help(format!("{f}; or, if `{mname}` doesn't change `self`, declare it `self`"));
        } else {
            d = d.help(format!("if `{mname}` doesn't change `self`, declare it `self`"));
        }
        self.diags.push(d);
    }

    /// A local the code needs and the program can't name (a method call's
    /// temporary receiver): no debug variable, nothing for the language
    /// server.
    /// The temporaries that own which the view value `e` lends directly
    /// (an implicit borrow, `&`, a slice, through fields, elements and
    /// boxes; inside a tuple literal; as a block's last expression) go into
    /// hidden locals `let$tmp` (milestone A, AD6), whose `let`s are added
    /// to `out`; `e` views those locals instead.
    fn extend_temps(&mut self, e: &mut hir::Expr, out: &mut Vec<hir::Stmt>) {
        let d = self.g.defs();
        match &mut e.kind {
            H::Retype(x) | H::AddrOf(x) | H::Slice(x, ..) => {
                // The place's root, through fields, elements and boxes.
                let r = lent_root(x);
                let place = matches!(r.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_));
                if place || !crate::types::owns(&r.ty, &d) || crate::types::view_like(&r.ty, &d) || matches!(r.kind, H::Null | H::EmptyGrowable) {
                    return;
                }
                let ty = r.ty.clone();
                let span = r.span;
                let id = self.declare_hidden("let$tmp", ty.clone(), false, span);
                let tmp = std::mem::replace(r, hir::Expr { kind: H::Local(id), ty, span });
                out.push(hir::Stmt::Let(id, tmp));
            }
            H::StructLit(fs) => {
                for (_, x) in fs {
                    self.extend_temps(x, out);
                }
            }
            // A trait object view (milestone Y, YD49): what it is made of.
            H::Unsize(x) if e.ty.is_view() => self.extend_temps(x, out),
            // `{ ...; &make() }`: the block's value becomes the temporary,
            // kept in the hidden local, and the view is of that.
            H::Block(b) if b.tail.as_ref().is_some_and(|t| matches!(t.kind, H::Retype(_) | H::AddrOf(_) | H::Slice(..))) => {
                let mut inner = Vec::new();
                let tail = b.tail.as_mut().unwrap();
                self.extend_temps(tail, &mut inner);
                if inner.len() == 1 {
                    // `let$tmp = { ...; make() }`, and the view as the value.
                    let hir::Stmt::Let(id, tmp) = inner.remove(0) else { unreachable!() };
                    let view = std::mem::replace(&mut **tail, tmp);
                    b.ty = tail.ty.clone();
                    let blk = std::mem::replace(e, view);
                    let blk = hir::Expr { ty: b_ty(&blk), ..blk };
                    out.push(hir::Stmt::Let(id, blk));
                } else {
                    // (Several: they stay in the block.)
                    b.stmts.extend(inner);
                }
            }
            _ => {}
        }
    }

    /// Is the `str` value `x` static: a literal, a constant, or a `let`
    /// given one (milestone J: what a closure may copy as a static string,
    /// plan §30.5.2)? own.rs checks the closure's fields again.
    fn static_str_value(&self, x: &hir::Expr) -> bool {
        match &x.kind {
            H::Str(_) => true,
            H::Global(g) => !self.g.globals[*g].mutable,
            H::Local(id) => self.local_info.get(*id).is_some_and(|i| i.static_str),
            _ => false,
        }
    }

    fn declare_hidden(&mut self, name: &str, ty: Type, mutable: bool, span: Span) -> LocalId {
        let id = self.locals.len();
        self.locals.push(hir::Local { name: name.to_string(), ty, span, param: false });
        self.local_info.push(LocalInfo { mutable, span, kind: LocalKind::Let, static_str: false });
        id
    }

    /// Check call arguments against parameter types. None after a wrong
    /// argument count (reported, naming the callee as `what`).
    /// `func` and `names` name the function and its parameters (None for a
    /// function value).
    fn args(&mut self, params: &[Type], args: &[ast::Expr], what: &str, decl: Option<Span>, span: Span, func: Option<(&str, &[String])>, callee: Option<(usize, usize)>) -> Option<Vec<hir::Expr>> {
        if args.len() != params.len() {
            let msg = format!(
                "{what} takes {} argument{} but {} {} given",
                params.len(),
                if params.len() == 1 { "" } else { "s" },
                args.len(),
                if args.len() == 1 { "was" } else { "were" }
            );
            let d = Diag::error(span, msg);
            self.diags.push(match decl {
                Some(at) => d.note(Some(at), "the function is declared here"),
                None => d,
            });
        }
        let mut out = Vec::new();
        for (i, a) in args.iter().enumerate() {
            out.push(match params.get(i) {
                Some(t) => {
                    let dest = Dest::Arg { func: func.map(|(f, _)| f.to_string()), param: func.and_then(|(_, ns)| ns.get(i).cloned()), callee: callee.map(|(f, k)| (f, k + i)) };
                    self.expr_into(a, t, &dest)
                }
                None => self.expr(a, None),
            });
        }
        if out.len() != params.len() { None } else { Some(out) }
    }

    /// A call of a name that isn't a local: a built-in or a top-level
    /// function.
    fn named_call(&mut self, name: &str, name_span: Span, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        let key = self.g.key(name, name_span);
        if let Some(b) = crate::names::BUILTIN_FUNCS.iter().find(|b| **b == name) {
            crate::ide::use_(name_span, crate::ide::Def::Builtin(b));
        } else if let Some(&id) = self.g.func_ids.get(key.as_ref()) {
            crate::ide::use_(name_span, crate::ide::Def::Func(id));
        }
        // In a module that declares an `extern fn` with a built-in's name
        // (`pub extern fn free`), a plain `free(...)` could mean either.
        if crate::names::BUILTIN_FUNCS.contains(&name) {
            let m = self.g.mods.at(name_span.lo);
            if m != 0 {
                let mname = self.g.mods.list[m].name.clone();
                let own = format!("{mname}.{name}");
                if let Some(&id) = self.g.func_ids.get(&own) {
                    self.diags.push(
                        Diag::error(name_span, format!("`{name}` here could be Kl's built-in or this module's C function `{own}`"))
                            .note(Some(self.g.funcs[id].span), format!("module `{mname}` declares `extern fn {name}` here"))
                            .note(None, format!("a module's `extern fn` with a built-in's name is called only qualified, from other modules (`{own}(...)`); in its own module neither can be called unqualified"))
                            .help(format!("call `{own}` from another module (a wrapper there), or move what needs Kl's `{name}` to another module")),
                    );
                    if self.unsafe_depth > 0 {
                        self.unsafe_used += 1; // no second message about the `unsafe`
                    }
                    for a in args {
                        self.expr(a, None);
                    }
                    return err_expr(span);
                }
            }
        }
        // `os.eprint(...)` (milestone S): `print` to stderr, a built-in of
        // klc's `os` library.
        let eprint = key == "os.eprint" && self.g.os_module().is_some();
        if eprint {
            crate::ide::use_(name_span, crate::ide::Def::Builtin("eprint"));
        }
        // `print`, `os.eprint` and `format` (milestone P) take any value.
        if name == "print" || name == "format" || eprint {
            let (to, ty) = match (eprint, name) {
                (true, _) => (hir::PrintTo::Err, Type::Unit),
                (_, "format") => (hir::PrintTo::Format, Type::String),
                _ => (hir::PrintTo::Out, Type::Unit),
            };
            let out: Vec<hir::Expr> = args.iter().map(|a| self.expr(a, None)).collect();
            // Any value prints (check/ops.rs `printable_top`).
            let what = format!("`{name}`");
            for (x, a) in out.iter().zip(args) {
                if let Err(w) = ops::printable_top(&x.ty, &self.g.defs()) {
                    self.missing_bound(&w, &what, &x.ty, a.span);
                }
                // The prelude's `Formatter` (milestone W) isn't a value.
                if matches!(&x.ty, Type::Ptr(t, _) if **t == Type::Formatter) {
                    self.diags.push(Diag::error(a.span, "a `Formatter` isn't printed: it is where printing goes, in a `fmt`").help("write to it: `f.write(...)`"));
                }
            }
            let e = hir::Expr { kind: H::Print(out, to), ty, span };
            self.ide_op(name_span, &e);
            return e;
        }
        if matches!(name, "assert" | "assert_eq" | "assert_ne") {
            return self.assert_call(name, args, span);
        }
        if matches!(name, "free" | "append" | "panic" | "take" | "swap" | "clone") {
            let x = self.memory_builtin(name, args, span);
            // Not through a `*Formatter` (milestone W's review, core B-2).
            let ops: Vec<&hir::Expr> = match &x.kind {
                H::Swap(a, b) => vec![a, b],
                H::Clone(a) | H::Free(a) | H::Panic(a) => vec![a],
                H::Append(a, vals) => std::iter::once(&**a).chain(vals).collect(),
                _ => Vec::new(),
            };
            if self.formatter_operand(&ops, &format!("`{name}`"), span) {
                return err_expr(span);
            }
            self.ide_op(name_span, &x);
            return x;
        }
        // The prelude's `drop` (milestone W), unless a name of the file's
        // hides it (it resolves like any name: plan §25.6).
        if name == "drop" && !self.g.func_ids.contains_key(key.as_ref()) && !self.g.mods.hides_prelude(self.g.mods.at(name_span.lo), "drop") {
            let e = self.drop_call(args, name_span, span);
            self.ide_op(name_span, &e);
            return e;
        }
        // The prelude's `forget` (milestone A, plan §27.6), resolved as
        // `drop` is.
        if name == "forget" && !self.g.func_ids.contains_key(key.as_ref()) && !self.g.mods.hides_prelude(self.g.mods.at(name_span.lo), "forget") {
            return self.forget_call(args, name_span, span);
        }
        let Some(&id) = self.g.func_ids.get(key.as_ref()) else {
            if self.g.struct_ids.contains_key(key.as_ref()) || self.g.enum_ids.contains_key(key.as_ref()) {
                self.error(name_span, format!("`{name}` is a type, not a function"));
            } else if let Some(d) = self.module_note(name, name_span, "function") {
                self.diags.push(d);
            } else if !self.g.broken.iter().any(|b| b == key.as_ref()) {
                // Functions, the built-ins, and locals that are function values.
                let items = self.g.item_names(self.g.mods.at(name_span.lo), "callables");
                let mut local: Vec<&str> = self.scopes.iter().flat_map(|s| s.iter()).filter(|(_, id)| matches!(self.locals[**id].ty, Type::Fn(..))).map(|(n, _)| n.as_str()).collect();
                local.sort();
                let cands = local.into_iter().chain(items.iter().map(String::as_str)).chain(crate::names::BUILTIN_FUNCS.iter().copied());
                let d = Diag::error(name_span, format!("unknown function `{name}`")).did_you_mean(name, name_span, cands);
                self.diags.push(d);
            } else if self.unsafe_depth > 0 {
                // A function that failed to parse (perhaps an `extern fn`):
                // the `unsafe` around its call isn't reported as useless.
                self.unsafe_used += 1;
            }
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        };
        let sig = &self.g.funcs[id];
        if sig.test {
            let decl = sig.span;
            self.diags.push(test_called(name, span, decl));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        // A generic function (milestone U).
        if !sig.generics.is_empty() {
            crate::ide::use_(name_span, crate::ide::Def::Func(id));
            return self.generic_fn_call(id, None, args, expected, name_span, span);
        }
        let params = sig.params.clone();
        let ret = sig.ret.clone();
        let decl = sig.span;
        let names = sig.param_names.clone();
        if sig.is_extern() || sig.unsafe_ {
            self.extern_needs_unsafe(name, name_span, decl, sig.is_extern(), span);
        }
        // A C variadic function (milestone Q2): the named parameters, then
        // any number of values, promoted as C promotes them.
        let (args, extra) = match sig.variadic {
            true if args.len() < params.len() => {
                let n = params.len();
                self.diags.push(
                    Diag::error(span, format!("`{name}` takes at least {n} argument{} but {} {} given", if n == 1 { "" } else { "s" }, args.len(), if args.len() == 1 { "was" } else { "were" }))
                        .note(Some(decl), "the function is declared here"),
                );
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
            true => args.split_at(params.len()),
            false => (args, &[][..]),
        };
        let vals = self.args(&params, args, &format!("`{name}`"), Some(decl), span, Some((name, &names)), Some((id, 0)));
        let vals = match vals {
            Some(mut v) if !extra.is_empty() => {
                v.extend(self.variadic_args(extra, name));
                Some(v)
            }
            v => v,
        };
        match vals {
            Some(vals) if self.g.funcs[id].abi == ast::FnAbi::Intrinsic && !vals.iter().any(|v| v.ty.contains_error()) && !self.intrinsic_ok(id, &vals, name_span, span) => err_expr(span),
            Some(vals) => {
                if self.opts.linux_mmio {
                    self.g.linux_calls.borrow_mut().push((self.func_id, id, name_span));
                }
                hir::Expr { kind: H::Call(id, Vec::new(), vals, self.g.call_id()), ty: ret, span }
            }
            None => err_expr(span),
        }
    }

    /// Is `e` the name of an enum (and not of a local)? Then `e.X` is a
    /// variant.
    fn enum_name(&self, e: &ast::Expr) -> Option<usize> {
        // `E`, `E.<A>` and a generic `impl`'s `Self` (milestone U).
        let id = match self.lookup_type_name(e) {
            Some((true, id)) => Some(id),
            _ => None,
        };
        if let Some(id) = id {
            crate::ide::use_(type_name_span(e), crate::ide::Def::Enum(id));
        }
        id
    }

    /// The variant `name` of enum `eid`, or None (reported).
    fn find_variant(&mut self, eid: usize, name: &ast::Ident) -> Option<usize> {
        let def = &self.g.enums[eid];
        if let Some(i) = def.variants.iter().position(|v| v.name == name.name) {
            crate::ide::use_(name.span, crate::ide::Def::Variant(eid, i));
            return Some(i);
        }
        let names: Vec<_> = def.variants.iter().map(|v| v.name.as_str()).collect();
        let msg = format!("enum `{}` has no variant `{}`", def.name, name.name);
        let mut note = format!("its variants are: {}", names.join(", "));
        let fns: Vec<String> = self.method_names(Owner::Enum(eid), false).into_iter().chain(self.method_names(Owner::Enum(eid), true)).collect();
        if !fns.is_empty() {
            note = format!("{note}; its functions are: {}", fns.join(", "));
        }
        let seen: Vec<String> = self.visible_method_names(Owner::Enum(eid), false, name.span).into_iter().chain(self.visible_method_names(Owner::Enum(eid), true, name.span)).collect();
        let cands = names.iter().copied().chain(seen.iter().map(String::as_str));
        self.diags.push(Diag::error(name.span, msg).note(None, note).did_you_mean(&name.name, name.span, cands));
        None
    }

    /// `Enum.Variant` (args None) or `Enum.Variant(args)`.
    fn variant(&mut self, eid: usize, name: &ast::Ident, args: Option<&[ast::Expr]>, base: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        let Some(vi) = self.find_variant(eid, name) else {
            for a in args.unwrap_or(&[]) {
                self.expr(a, None);
            }
            return err_expr(span);
        };
        let def = &self.g.enums[eid];
        let full = format!("{}.{}", def.name, name.name);
        let fields = def.variants[vi].fields.clone();
        let ty = def.ty(eid);
        let n = fields.len();
        let tps = def.params.clone();
        // A generic enum's variant (milestone U): its type arguments written
        // (`Tree.<i64>.Leaf`, `Self.Leaf`) or inferred from its values and
        // the type expected.
        if !tps.is_empty() && (args.is_some() == (n > 0)) && args.is_none_or(|a| a.len() == n) {
            let what = format!("`{full}`");
            let Some(written) = self.written_type_args(base, &tps, &format!("`{}`", def.name)) else {
                for a in args.unwrap_or(&[]) {
                    self.expr(a, None);
                }
                return err_expr(span);
            };
            let known: Vec<Option<Type>> = written.map_or_else(|| vec![None; tps.len()], |ts| ts.into_iter().map(Some).collect());
            let args = args.unwrap_or(&[]);
            let live = (!self.g.enums[eid].name.starts_with('$')).then(|| tps.clone());
            let saved = std::mem::replace(&mut self.form_live, live);
            let r = self.infer(&tps, &fields, &ty, args, known, expected, &what, span);
            self.form_live = saved;
            let Some((targs, xs)) = r else { return err_expr(span) };
            let inst = crate::types::enum_instance(eid, targs.clone(), self.g.defs());
            // (G4, milestone LT2u; and G2a on its payloads.)
            crate::lt2u::mark(&self.g.enums[eid].ty(inst), &self.g.defs());
            self.literal_formable(&self.g.enums[eid].ty(inst), span);
            crate::ide::inst(name.span, &tps, &targs);
            let ity = self.g.enums[eid].ty(inst);
            let mut vals = Vec::new();
            for (i, x) in xs.into_iter().enumerate() {
                let want = self.subst_all(&fields[i], &tps, &targs);
                vals.push(self.fit(x, &want, args[i].span, &Dest::Other));
            }
            return hir::Expr { kind: H::Variant(inst, vi, vals), ty: ity, span };
        }
        if let A::TypeArgs(..) = &base.kind
            && tps.is_empty()
        {
            let tn = def.name.clone();
            self.diags.push(Diag::error(base.span, format!("`{tn}` isn't generic, so it takes no type arguments")).help("leave out the `.<...>`"));
        }
        let vals = match args {
            None if n > 0 => {
                let tys: Vec<String> = fields.iter().map(|t| self.show(t)).collect();
                let msg = format!(
                    "`{full}` holds {n} value{} ({}); give {}: `{full}(...)`",
                    if n == 1 { "" } else { "s" },
                    tys.join(", "),
                    if n == 1 { "it" } else { "them" }
                );
                self.error(span, msg);
                return err_expr(span);
            }
            None => Vec::new(),
            Some(args) if n == 0 => {
                self.error(span, format!("`{full}` holds no values; write it without `()`"));
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
            Some(args) => {
                if args.len() != n {
                    let msg = format!(
                        "`{full}` holds {n} value{} but {} {} given",
                        if n == 1 { "" } else { "s" },
                        args.len(),
                        if args.len() == 1 { "was" } else { "were" }
                    );
                    self.error(span, msg);
                }
                let mut out = Vec::new();
                for (i, a) in args.iter().enumerate() {
                    out.push(match fields.get(i) {
                        Some(t) => self.expr_as(a, t),
                        None => self.expr(a, None),
                    });
                }
                if args.len() != n {
                    return err_expr(span);
                }
                out
            }
        };
        hir::Expr { kind: H::Variant(eid, vi, vals), ty, span }
    }

    // ---- match ---------------------------------------------------------

    fn match_expr(&mut self, scrut: &ast::Expr, arms: &[ast::Arm], broken: bool, expected: Option<&Type>, span: Span) -> hir::Expr {
        let s = self.expr(scrut, None);
        let sty = s.ty.clone();
        // On a place the function owns (or a temporary) owner values move
        // out into the bindings; on one reached through a view, an index
        // or a global, they are bound as views of the values.
        let bind_view = if self.movable(&s) {
            None
        } else {
            Some(if matches!(self.place_access(&s), Access::Write) { View::Mut } else { View::Const })
        };
        let matchable = matchable_type(&sty);
        if !matchable {
            let msg = format!("can't match on a value of type {} ({MATCHABLE})", self.show(&sty));
            let d = Diag::error(scrut.span, msg);
            let d = match &sty {
                Type::Ptr(t, _) if t.enum_id().is_some() => d.note(None, "dereference the pointer: `match *p { ... }`"),
                _ => d,
            };
            self.diags.push(d);
        }
        // Without an expected type, the arms that aren't just literals are
        // checked first, and the first of them with a value sets the type,
        // so `match x { 0 => 1, _ => y }` with y: u8 is u8.
        let mut order: Vec<usize> = (0..arms.len()).collect();
        if expected.is_none() {
            order.sort_by_key(|&k| context_rank(&arms[k].body));
        }
        let mut want: Option<Type> = expected.cloned();
        let mut ty: Option<Type> = None;
        let mut bad_types = false;
        let mut pat_errors = broken;
        let mut out: Vec<Option<hir::Arm>> = arms.iter().map(|_| None).collect();
        for k in order {
            let arm = &arms[k];
            self.scopes.push(HashMap::new());
            let multi = arm.pats.len() > 1;
            let before = self.diags.list.len();
            self.bind_view = bind_view;
            self.ro_pat = ro_through_vs(&s, &self.g.defs());
            let mark = crate::ide::mark();
            let pats: Vec<hir::Pat> = arm.pats.iter().map(|p| self.pattern(p, &sty, matchable, multi)).collect();
            self.ro_pat = false;
            if let Some(p) = arm.pats.first() {
                crate::ide::rescope(mark, p.span.to(arm.body.span), "match");
            }
            self.bind_view = None;
            pat_errors |= self.diags.list.len() > before;
            let saved = self.guard_floor.replace(self.loops.len());
            // In the guard, an `x @ p` binding of the whole value through a
            // writable view is read-only (the review of Q2, M2): through it
            // the guard could replace or empty the value it is matching,
            // changing its variant (Rust: "variables bound in patterns are
            // immutable until the end of the pattern guard", E0594).
            let whole: Vec<(LocalId, Type)> = if arm.guard.is_some() {
                pats.iter()
                    .filter_map(|p| match p {
                        hir::Pat::At(x, _, _) => Some(*x),
                        _ => None,
                    })
                    .filter_map(|x| {
                        let t = self.locals[x].ty.clone();
                        let ro = match &t {
                            Type::Ptr(e, View::Mut) => Type::Ptr(e.clone(), View::Const),
                            Type::Slice(e, View::Mut) => Type::Slice(e.clone(), View::Const),
                            _ => return None,
                        };
                        self.locals[x].ty = ro;
                        Some((x, t))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let in_guard = self.diags.list.len();
            let guard = arm.guard.as_ref().map(|g| self.expr_as(g, &Type::Bool));
            for (x, _) in &whole {
                let n = format!("`{}`", self.locals[*x].name);
                for d in self.diags.list[in_guard..].iter_mut().filter(|d| !d.warning && d.msg.contains(&n)) {
                    d.notes.push((None, format!("in a `match` guard, {n} (an `@` binding of the whole value matched) is read-only: writing through it could replace or empty the value, changing the variant the match is testing; write through it in the arm's body")));
                }
            }
            for (x, t) in whole {
                self.locals[x].ty = t;
            }
            self.guard_floor = saved;
            let mut body = self.expr(&arm.body, want.as_ref());
            if let Some(w) = want.clone().filter(|w| lendable(&body.ty, w)) {
                body = self.lend(body, &w, &Dest::Other);
            }
            // A trait object expected, or given by an earlier arm
            // (milestone Y, YD41): the arm converts.
            if let Some(w) = want.clone().filter(|w| matches!(w, Type::DynPtr(..)) && body.ty != *w && !body.ty.is_flexible() && !coerces(&body.ty, w)) {
                body = self.to_dyn(body, &w, arm.body.span, &Dest::Branch).unwrap_or_else(|v| v);
            }
            self.scopes.pop();
            if body.ty != Type::Never {
                match &ty {
                    None => ty = Some(body.ty.clone()),
                    Some(t) if join(&body.ty, t).is_some() => ty = join(&body.ty, t),
                    // An earlier arm gave an owner, this one a view of what
                    // it holds: the owners lend (below).
                    Some(t) if lendable(t, &body.ty) => ty = Some(body.ty.clone()),
                    // An earlier arm's `box S`, this one's trait object:
                    // the earlier converts (below).
                    Some(t) if matches!(body.ty, Type::DynPtr(..)) && matches!(t, Type::Ptr(_, View::Own)) => ty = Some(body.ty.clone()),
                    Some(t) if !self.compatible(&body.ty, t) && !self.compatible(t, &body.ty) => {
                        let msg = format!("match arms have different types: {} and {}", self.show(t), self.show(&body.ty));
                        let d = self.two_closures(Diag::error(arm.body.span, msg), t, &body.ty);
                        self.diags.push(d);
                        bad_types = true;
                    }
                    Some(t) if t.is_flexible() => ty = Some(body.ty.clone()),
                    Some(_) => {}
                }
                if want.as_ref().is_none_or(|w| w.is_flexible()) && !body.ty.is_flexible() {
                    want = Some(body.ty.clone());
                }
            }
            out[k] = Some(hir::Arm { pats, guard, body, drops: Vec::new(), rest: hir::Plan::None });
        }
        let mut out: Vec<hir::Arm> = out.into_iter().map(Option::unwrap).collect();
        if let Some(t) = ty.clone().filter(|t| matches!(t, Type::DynPtr(..))) {
            for a in out.iter_mut() {
                if a.body.ty != t && a.body.ty != Type::Never && !a.body.ty.is_flexible() && !coerces(&a.body.ty, &t) {
                    let sp = a.body.span;
                    let body = std::mem::replace(&mut a.body, err_expr(sp));
                    a.body = self.to_dyn(body, &t, sp, &Dest::Branch).unwrap_or_else(|v| v);
                }
            }
        }
        if let Some(t) = ty.clone().filter(Type::is_view) {
            for a in out.iter_mut() {
                if lendable(&a.body.ty, &t) {
                    let sp = a.body.span;
                    let body = std::mem::replace(&mut a.body, err_expr(sp));
                    a.body = self.lend(body, &t, &Dest::Other);
                }
            }
        }
        // A pattern that failed to check became `_`: don't report
        // coverage on top of its error.
        if matchable && !sty.is_flexible() && !pat_errors {
            self.check_coverage(&sty, arms, &out, span);
        }
        let ty = if bad_types {
            Type::Error
        } else {
            match ty {
                Some(t) => t,
                None if arms.is_empty() => Type::Error,
                None => Type::Never,
            }
        };
        hir::Expr { kind: H::Match(Box::new(s), out), ty, span }
    }

    /// Check a pattern against the scrutinee type `sty`, declaring its
    /// bindings in the current scope.
    fn pattern(&mut self, p: &ast::Pattern, sty: &Type, matchable: bool, multi: bool) -> hir::Pat {
        let skip = !matchable || sty.is_flexible();
        let mut seen = Vec::new();
        self.sub_pattern(p, sty, skip, multi, true, &mut seen)
    }

    /// A pattern at any depth (milestone Q: nested patterns) against a
    /// value of type `ty` (`skip`: unknown, after an error: only declare
    /// the names). `top`: the whole matched value. `seen`: the names bound
    /// so far in the whole pattern.
    pub(super) fn sub_pattern(&mut self, p: &ast::Pattern, ty: &Type, skip: bool, multi: bool, top: bool, seen: &mut Vec<String>) -> hir::Pat {
        let skip = skip || ty.is_flexible();
        let mismatch = |c: &mut Self, what: &str| {
            let msg = format!("mismatched types: the value is {}, but this pattern is {what}", c.show(ty));
            c.error(p.span, msg);
        };
        match &p.kind {
            ast::PatKind::Wild => hir::Pat::Wild,
            ast::PatKind::Bind(id) => {
                let (x, mode) = self.bind_name(id, ty, skip, multi, top, seen, false);
                hir::Pat::Bind(x, mode)
            }
            // `x @ p` (milestone Q2): x is bound as a name there would be
            // (a view of the value when matched through a view, even the
            // whole one); p's names too, but not an owner part as well as
            // the owner it is part of (moved twice).
            ast::PatKind::At(id, q) => {
                // Through a writable view, with names inside that are views
                // too: all of them read-only views (two writable views of
                // one value, as Rust's `ref mut x @ Some(ref mut y)`, could
                // never both be used). Names that are copies (parts owning
                // nothing) leave x writable, as Rust's `ref mut x @
                // Msg::Say(_, n)` (the review of Q2, N2).
                let saved = self.bind_view;
                let demoted = saved == Some(View::Mut) && !q.names().is_empty();
                if demoted {
                    self.bind_view = Some(View::Const);
                }
                let (x, mode) = self.bind_name(id, ty, skip, multi, top, seen, true);
                let inner = self.sub_pattern(q, ty, skip, multi, top, seen);
                self.bind_view = saved;
                let is_view = |t: &Type| matches!(t, Type::Ptr(_, View::Const | View::Mut) | Type::Slice(_, View::Const | View::Mut) | Type::Str);
                if demoted && !inner.binds().iter().any(|&l| is_view(&self.locals[l].ty)) {
                    let w = match &self.locals[x].ty {
                        Type::Ptr(e, View::Const) => Some(Type::Ptr(e.clone(), View::Mut)),
                        Type::Slice(e, View::Const) => Some(Type::Slice(e.clone(), View::Mut)),
                        _ => None,
                    };
                    if let Some(w) = w {
                        crate::ide::retype(self.local_info[x].span, &w);
                        self.locals[x].ty = w;
                    }
                }
                if !skip && self.bind_view.is_none() && crate::types::owns(ty, &self.g.defs()) {
                    let defs = self.g.defs();
                    let moved: Vec<LocalId> = inner.binds().into_iter().filter(|&l| crate::types::owns(&self.locals[l].ty, &defs)).collect();
                    for l in moved {
                        let (y, sp) = (self.locals[l].name.clone(), self.locals[l].span);
                        let t = self.show(ty);
                        self.diags.push(
                            Diag::error(sp, format!("`{y}` can't be bound here: `{} @` moves the whole value ({}) into `{}`, so a part of it that owns memory can't move into `{y}` too", id.name, crate::names::a_type(&t), id.name))
                                .note(None, "a part that owns nothing (an integer, a bool, a view) may be bound beside the whole: it is copied")
                                .help(format!("use `_` here and take the part from `{}` in the arm, or match through a view to bind views of both", id.name)),
                        );
                    }
                }
                hir::Pat::At(x, mode, Box::new(inner))
            }
            // A range of integers (milestone Q2).
            ast::PatKind::Range { lo, hi, inclusive } => self.range_pattern(lo.as_deref(), hi.as_deref(), *inclusive, ty, skip, p.span),
            ast::PatKind::Rest if skip => hir::Pat::Wild,
            ast::PatKind::Rest => {
                self.diags.push(
                    Diag::error(p.span, "`..` can't be a pattern here")
                        .note(None, "`..` stands for the values not matched in a tuple or variant pattern, `(a, ..)`, `V(x, .., z)`, and for the fields not named in a struct pattern")
                        .help("use `_` to match any one value"),
                );
                hir::Pat::Wild
            }
            ast::PatKind::Int(v) => match ty {
                _ if skip => hir::Pat::Wild,
                Type::Int(t) => {
                    let (lo, hi) = t.range();
                    if *v < lo || *v > hi {
                        self.error(p.span, format!("literal {v} is out of range for {} ({lo}..={hi})", t.name()));
                    }
                    hir::Pat::Int(*v as i64 as u64)
                }
                _ => {
                    mismatch(self, "an integer");
                    hir::Pat::Wild
                }
            },
            ast::PatKind::Bool(b) => match ty {
                _ if skip => hir::Pat::Wild,
                Type::Bool => hir::Pat::Bool(*b),
                _ => {
                    mismatch(self, "a bool");
                    hir::Pat::Wild
                }
            },
            ast::PatKind::Str(b) => match ty {
                _ if skip => hir::Pat::Wild,
                Type::Str | Type::String => hir::Pat::Str(b.clone()),
                _ => {
                    mismatch(self, "a string");
                    hir::Pat::Wild
                }
            },
            // `Ok(())` (milestone S).
            ast::PatKind::Unit => {
                if !skip && *ty != Type::Unit {
                    let msg = format!("mismatched types: `()` matches a value of type (), but this value is {}", self.show(ty));
                    self.diags.push(Diag::error(p.span, msg).help("bind it to a name, or ignore it with `_`"));
                }
                hir::Pat::Wild
            }
            ast::PatKind::Tuple(ps) => {
                let elems: Option<Vec<Type>> = match ty {
                    Type::Struct(id) if self.g.structs[*id].tuple => Some(self.g.structs[*id].fields.iter().map(|(_, t)| t.clone()).collect()),
                    _ => None,
                };
                match elems {
                    _ if skip => {
                        self.patterns_as_error(ps.iter(), multi, seen);
                        hir::Pat::Wild
                    }
                    Some(ts) => match rest_slots(ps, ts.len()) {
                        Ok(slots) => hir::Pat::Struct(slots.iter().zip(&ts).map(|(q, t)| q.map_or(hir::Pat::Wild, |q| self.sub_pattern(q, t, false, multi, false, seen))).collect()),
                        Err(RestError::Twice(sp)) => {
                            self.error(sp, "`..` can only be used once per tuple pattern");
                            self.patterns_as_error(ps.iter(), multi, seen);
                            hir::Pat::Wild
                        }
                        Err(RestError::Count(given, rest)) => {
                            let besides = if rest { " besides `..`" } else { "" };
                            let msg = format!("mismatched types: the value is {}, a tuple of {}, but this pattern has {given}{besides}", self.show(ty), ts.len());
                            self.error(p.span, msg);
                            self.patterns_as_error(ps.iter(), multi, seen);
                            hir::Pat::Wild
                        }
                    },
                    None => {
                        mismatch(self, &format!("a tuple of {}", ps.iter().filter(|q| !matches!(q.kind, ast::PatKind::Rest)).count()));
                        self.patterns_as_error(ps.iter(), multi, seen);
                        hir::Pat::Wild
                    }
                }
            }
            ast::PatKind::Struct { name, fields, rest } => self.struct_pattern(name, fields, *rest, ty, skip, multi, p.span, seen),
            // Alternatives inside (milestone Q): none may bind a name.
            ast::PatKind::Or(alts) => {
                let ps: Vec<hir::Pat> = alts.iter().map(|a| self.sub_pattern(a, ty, skip, true, top, seen)).collect();
                if skip { hir::Pat::Wild } else { hir::Pat::Or(ps) }
            }
            ast::PatKind::Variant { enum_name, variant, fields } => {
                // `u8.MAX`, `i64.MIN` (milestone Q2), as in an expression.
                if let Some(bt) = crate::types::IntTy::from_name(&enum_name.name) {
                    let Some(v) = self.int_const(bt, variant, fields.is_some()) else {
                        self.patterns_as_error(fields.iter().flatten(), multi, seen);
                        return hir::Pat::Wild;
                    };
                    return match ty {
                        _ if skip => hir::Pat::Wild,
                        Type::Int(t) if *t == bt => hir::Pat::Int(v as i64 as u64),
                        _ => {
                            mismatch(self, &format!("`{}.{}`, {}", bt.name(), variant.name, crate::names::a_type(bt.name())));
                            hir::Pat::Wild
                        }
                    };
                }
                let key = self.g.key(&enum_name.name, enum_name.span);
                // A generic `impl`'s `Self.V` (milestone U).
                let self_enum = if enum_name.name == "Self" { self.self_ty.as_ref().and_then(|t| crate::types::generic_parts(t, &self.g.defs())).filter(|p| p.0).map(|p| p.1) } else { None };
                let Some(&eid) = self_enum.as_ref().or_else(|| self.g.enum_ids.get(key.as_ref())) else {
                    if let Some(b) = crate::types::Builtin::from_name(&enum_name.name) {
                        // `Option.Some(x)`: as for the expression, the
                        // variants are written bare (milestone O).
                        let vs = if b == crate::types::Builtin::Option { "`Some(x)` and `None`" } else { "`Ok(x)` and `Err(e)`" };
                        let mut d = Diag::error(p.span, format!("`{}` is a built-in type, and its variants are written bare", enum_name.name))
                            .help(format!("write {vs}, without `{}.`", enum_name.name));
                        if crate::names::builtin_variant(&variant.name) == Some(b) {
                            d = d.fix(format!("write `{}` without `{}.`", variant.name, enum_name.name), vec![(Span { lo: enum_name.span.lo, hi: variant.span.lo }, String::new())]);
                        }
                        self.diags.push(d);
                    } else if !self.g.broken.iter().any(|b| b == key.as_ref()) {
                        let names = self.g.names_seen(enum_name.span, self.g.enum_ids.keys());
                        self.diags.push(Diag::error(enum_name.span, format!("unknown enum `{}`", enum_name.name)).did_you_mean(&enum_name.name, enum_name.span, names.iter().map(String::as_str)));
                    }
                    self.patterns_as_error(fields.iter().flatten(), multi, seen);
                    return hir::Pat::Wild;
                };
                crate::ide::use_(enum_name.span, crate::ide::Def::Enum(eid));
                let vi = self.find_variant(eid, variant);
                if skip {
                    self.patterns_as_error(fields.iter().flatten(), multi, seen);
                    return hir::Pat::Wild;
                }
                // A generic enum's variant matches its instances (milestone
                // U): the values' types are the instance's.
                let eid = self.instance_of(ty, true, eid).unwrap_or(eid);
                if ty.enum_id() != Some(eid) {
                    let msg = format!("mismatched types: the value is {}, but this pattern is a variant of `{}`", self.show(ty), enum_name.name);
                    let d = Diag::error(p.span, msg);
                    let d = match ty {
                        Type::Ptr(t, _) if t.enum_id() == Some(eid) => d.note(None, "dereference the pointer: `match *p { ... }`"),
                        _ => d,
                    };
                    self.diags.push(d);
                    self.patterns_as_error(fields.iter().flatten(), multi, seen);
                    return hir::Pat::Wild;
                }
                let Some(vi) = vi else {
                    self.patterns_as_error(fields.iter().flatten(), multi, seen);
                    return hir::Pat::Wild;
                };
                self.variant_pattern(eid, vi, fields, p.span, multi, seen)
            }
            ast::PatKind::Builtin { variant, fields } => {
                if skip {
                    self.patterns_as_error(fields.iter().flatten(), multi, seen);
                    return hir::Pat::Wild;
                }
                self.builtin_pattern(variant, fields, ty, p.span, multi, seen)
            }
        }
    }

    /// `T.MIN` or `T.MAX` of integer type `bt` in a pattern (milestone Q2;
    /// `call`: written with `(...)`), reported if it is neither.
    fn int_const(&mut self, bt: crate::types::IntTy, item: &ast::Ident, call: bool) -> Option<i128> {
        let (lo, hi) = bt.range();
        let v = match item.name.as_str() {
            "MIN" => lo,
            "MAX" => hi,
            n => {
                self.diags.push(
                    Diag::error(item.span, format!("{} has no associated item `{n}`", bt.name()))
                        .note(None, "an integer type's associated constants are `MIN` and `MAX`")
                        .did_you_mean(n, item.span, float::INT_CONSTS),
                );
                return None;
            }
        };
        crate::ide::use_(item.span, crate::ide::Def::Builtin(if v == lo { "int.MIN" } else { "int.MAX" }));
        if call {
            self.error(item.span, format!("`{}.{}` is a constant, not a variant: write it without `(...)`", bt.name(), item.name));
            return None;
        }
        Some(v)
    }

    /// A range pattern (milestone Q2), `lo..=hi` or `lo..hi` with either
    /// bound left out, against a value of type `ty`: both ends included,
    /// as the value's bit patterns.
    #[allow(clippy::too_many_arguments)]
    fn range_pattern(&mut self, lo: Option<&ast::Pattern>, hi: Option<&ast::Pattern>, inclusive: bool, ty: &Type, skip: bool, span: Span) -> hir::Pat {
        if skip {
            return hir::Pat::Wild;
        }
        let Type::Int(t) = ty else {
            let msg = format!("mismatched types: the value is {}, but this pattern is a range of integers", self.show(ty));
            self.diags.push(Diag::error(span, msg).note(None, "range patterns match integers (and characters, which are u8)"));
            return hir::Pat::Wild;
        };
        let (min, max) = t.range();
        let bound = |me: &mut Self, b: Option<&ast::Pattern>, dflt: i128| -> Option<i128> {
            let Some(b) = b else { return Some(dflt) };
            match &b.kind {
                ast::PatKind::Int(v) => {
                    if *v < min || *v > max {
                        me.error(b.span, format!("literal {v} is out of range for {} ({min}..={max})", t.name()));
                        return None;
                    }
                    Some(*v)
                }
                ast::PatKind::Variant { enum_name, variant, fields } if let Some(bt) = crate::types::IntTy::from_name(&enum_name.name) => {
                    let v = me.int_const(bt, variant, fields.is_some())?;
                    if bt != *t {
                        let msg = format!("mismatched types: the value is {}, but this bound is `{}.{}`, {}", t.name(), bt.name(), variant.name, crate::names::a_type(bt.name()));
                        me.error(b.span, msg);
                        return None;
                    }
                    Some(v)
                }
                _ => {
                    me.diags.push(
                        Diag::error(b.span, "a range pattern's bounds are integer or character literals, or `T.MIN` and `T.MAX`")
                            .help("for example `1..=9`, `'a'..='z'`, `-5..0`, `10..`, `..=i64.MAX`"),
                    );
                    None
                }
            }
        };
        let l = bound(self, lo, min);
        let h = bound(self, hi, max);
        let (Some(l), Some(h)) = (l, h) else { return hir::Pat::Wild };
        let exclusive = hi.is_some() && !inclusive;
        if exclusive && h <= l {
            self.diags.push(
                Diag::error(span, format!("lower range bound must be less than upper: `{}` matches no value", range_text(l, h, "..", *t)))
                    .note(None, "`a..b` leaves out b"),
            );
            return hir::Pat::Wild;
        }
        if !exclusive && h < l {
            self.error(span, format!("lower range bound must be less than or equal to upper: `{}` matches no value", range_text(l, h, "..=", *t)));
            return hir::Pat::Wild;
        }
        let h = if exclusive { h - 1 } else { h };
        hir::Pat::Range(l as i64 as u64, h as i64 as u64)
    }

    /// A name bound by a pattern (a plain one, or the `x` of `x @ p`:
    /// `at`), declared in the current scope with the type it gets there.
    #[allow(clippy::too_many_arguments)]
    fn bind_name(&mut self, id: &ast::Ident, ty: &Type, skip: bool, multi: bool, top: bool, seen: &mut Vec<String>, at: bool) -> (LocalId, hir::BindMode) {
        if multi {
            self.error(id.span, "a pattern with `|` alternatives can't bind names; use `_`");
        }
        if seen.contains(&id.name) {
            self.error(id.span, format!("`{}` is bound twice in this pattern", id.name));
        }
        seen.push(id.name.clone());
        if let Some(eid) = ty.enum_id().filter(|_| !skip) {
            let e = &self.g.enums[eid];
            if e.variants.iter().any(|v| v.name == id.name) {
                let msg = format!(
                    "`{}` here is a new name that matches every value, not the variant; write `{}.{}`",
                    id.name, e.name, id.name
                );
                self.error(id.span, msg);
            }
        }
        let owning = !skip && crate::types::owns(ty, &self.g.defs());
        // How the value is bound (milestone U, D22): lowering follows this.
        let mut mode = hir::BindMode::Value;
        let lty = match self.bind_view {
            _ if skip => Type::Error,
            Some(_) if top && owning && !at => {
                let t = self.show(ty);
                self.diags.push(
                    Diag::error(id.span, format!("`{}` can't be bound to the whole value here: {} owns memory, and the value is reached through a view, an index or a global", id.name, crate::names::a_type(&t)))
                        .note(None, "match its variants instead: their owner values are bound as views of them"),
                );
                ty.clone()
            }
            // A part that owns memory, matched through a view: a
            // view of it: an owner's lent view (`view_of`), or the part's
            // address.
            Some(v) if owning => {
                mode = if ty.is_owner() { hir::BindMode::View } else { hir::BindMode::Address };
                view_of(ty, v)
            }
            _ => ty.clone(),
        };
        // (Milestone V-b, VB49: out of a place reached through a read-only
        // view of a view struct, a view is bound read-only.)
        let lty = if self.ro_pat { self.ro_type(&lty) } else { lty };
        let local = self.declare(&id.name, lty, false, id.span);
        self.local_info[local].kind = LocalKind::Pattern;
        (local, mode)
    }

    /// The pattern `Name { a, b: p, .. }` against a value of type `ty`.
    #[allow(clippy::too_many_arguments)]
    fn struct_pattern(&mut self, name: &ast::Ident, fields: &[(ast::Ident, ast::Pattern)], rest: bool, ty: &Type, skip: bool, multi: bool, pspan: Span, seen: &mut Vec<String>) -> hir::Pat {
        let all = |c: &mut Self, seen: &mut Vec<String>| c.patterns_as_error(fields.iter().map(|(_, p)| p), multi, seen);
        let key = self.g.key(&name.name, name.span);
        let self_struct = if name.name == "Self" { self.self_ty.as_ref().and_then(|t| crate::types::generic_parts(t, &self.g.defs())).filter(|p| !p.0).map(|p| p.1) } else { None };
        let Some(&id) = self_struct.as_ref().or_else(|| self.g.struct_ids.get(key.as_ref())) else {
            if self.g.enum_ids.contains_key(key.as_ref()) {
                self.error(name.span, format!("`{}` is an enum, not a struct; match its variants (`{}.V(...)`)", name.name, name.name));
            } else if let Some(d) = builtin_range_struct(name, true) {
                self.diags.push(d);
            } else if !self.g.broken.iter().any(|b| b == key.as_ref()) {
                let names = self.g.names_seen(name.span, self.g.struct_ids.keys());
                self.diags.push(Diag::error(name.span, format!("unknown struct `{}`", name.name)).did_you_mean(&name.name, name.span, names.iter().map(String::as_str)));
            }
            all(self, seen);
            return hir::Pat::Wild;
        };
        crate::ide::use_(name.span, crate::ide::Def::Struct(id));
        if skip {
            all(self, seen);
            return hir::Pat::Wild;
        }
        // A generic struct's pattern matches its instances (milestone U).
        let id = self.instance_of(ty, false, id).unwrap_or(id);
        if *ty != Type::Struct(id) {
            let msg = format!("mismatched types: the value is {}, but this pattern is a `{}`", self.show(ty), name.name);
            let d = Diag::error(pspan, msg);
            let d = match ty {
                Type::Ptr(t, _) if **t == Type::Struct(id) => d.note(None, "dereference the pointer: `match *p { ... }`"),
                _ => d,
            };
            self.diags.push(d);
            all(self, seen);
            return hir::Pat::Wild;
        }
        let def = self.g.structs[id].clone();
        // Milestone Q2: no union patterns (which field would they read?).
        if def.union {
            self.diags.push(
                Diag::error(pspan, format!("a union (`{}`) can't be matched by its fields", def.name))
                    .note(None, "a union doesn't know which of its fields it holds")
                    .help("bind it to a name (or `_`), and read the field you know it holds in `unsafe`"),
            );
            all(self, seen);
            return hir::Pat::Wild;
        }
        let mut out = vec![hir::Pat::Wild; def.fields.len()];
        let mut named = vec![false; def.fields.len()];
        for (f, p) in fields {
            match def.fields.iter().position(|(n, _)| *n == f.name) {
                Some(i) if def.bit_width(i).is_some() => {
                    crate::ide::use_(f.span, crate::ide::Def::Field(id, i));
                    named[i] = true;
                    self.diags.push(
                        Diag::error(f.span, format!("`{}.{}` is a bitfield, which a pattern can't name", def.name, f.name))
                            .help(format!("leave it to `..`, and read it as `x.{}`", f.name)),
                    );
                    self.patterns_as_error(std::iter::once(p), multi, seen);
                }
                Some(i) => {
                    crate::ide::use_(f.span, crate::ide::Def::Field(id, i));
                    if named[i] {
                        self.error(f.span, format!("field `{}` is named twice in this pattern", f.name));
                    }
                    named[i] = true;
                    out[i] = self.sub_pattern(p, &def.fields[i].1, false, multi, false, seen);
                }
                None => {
                    let msg = format!("struct `{}` has no field `{}`", def.name, f.name);
                    let d = Diag::error(f.span, msg).did_you_mean(&f.name, f.span, def.fields.iter().map(|(n, _)| n.as_str()));
                    self.diags.push(d);
                    self.patterns_as_error(std::iter::once(p), multi, seen);
                }
            }
        }
        let missing: Vec<String> = def.fields.iter().zip(&named).filter(|(_, n)| !**n).map(|((n, _), _)| format!("`{n}`")).collect();
        if !rest && !missing.is_empty() {
            self.diags.push(
                Diag::error(pspan, format!("this pattern doesn't name the field{} {} of `{}`", if missing.len() == 1 { "" } else { "s" }, missing.join(", "), def.name))
                    .help("name each field, or end the pattern with `..` to ignore the others"),
            );
        }
        hir::Pat::Struct(out)
    }

    /// The pattern `E.V(fields)` (variant `vi` of enum `eid`, matching the
    /// value), declaring its bindings.
    pub(super) fn variant_pattern(&mut self, eid: usize, vi: usize, fields: &Option<Vec<ast::Pattern>>, pspan: Span, multi: bool, seen: &mut Vec<String>) -> hir::Pat {
        let def = &self.g.enums[eid];
        let full = self.variant_shown(eid, vi);
        let ftys = def.variants[vi].fields.clone();
        let n = ftys.len();
        // With `..` (milestone Q2): the values it stands for are `_`.
        if let Some(fs) = fields.as_ref().filter(|fs| n > 0 && fs.iter().any(|q| matches!(q.kind, ast::PatKind::Rest))) {
            return match rest_slots(fs, n) {
                Ok(slots) => hir::Pat::Variant(vi, slots.iter().zip(&ftys).map(|(q, t)| q.map_or(hir::Pat::Wild, |q| self.sub_pattern(q, t, false, multi, false, seen))).collect()),
                Err(e) => {
                    match e {
                        RestError::Twice(sp) => self.error(sp, "`..` can only be used once per variant pattern"),
                        RestError::Count(given, _) => {
                            let msg = format!("`{full}` holds {n} value{}, but the pattern has {given} besides `..`", if n == 1 { "" } else { "s" });
                            self.error(pspan, msg);
                        }
                    }
                    self.patterns_as_error(fs.iter(), multi, seen);
                    hir::Pat::Wild
                }
            };
        }
        let given = fields.as_ref().map_or(0, Vec::len);
        match fields {
            None if n > 0 => {
                let blanks = vec!["_"; n].join(", ");
                let msg = format!(
                    "`{full}` holds {n} value{}; match them with names or `_`: `{full}({blanks})`",
                    if n == 1 { "" } else { "s" }
                );
                self.error(pspan, msg);
            }
            Some(_) if n == 0 => {
                self.error(pspan, format!("`{full}` holds no values; write it without `()`"));
            }
            Some(_) if given != n => {
                let msg = format!(
                    "`{full}` holds {n} value{}, but the pattern has {given}",
                    if n == 1 { "" } else { "s" }
                );
                self.error(pspan, msg);
            }
            _ => {}
        }
        if given != n {
            // Reported above; keep lowering's view consistent.
            self.patterns_as_error(fields.iter().flatten(), multi, seen);
            return hir::Pat::Wild;
        }
        let pats = fields.iter().flatten().zip(&ftys).map(|(p, t)| self.sub_pattern(p, t, false, multi, false, seen)).collect();
        hir::Pat::Variant(vi, pats)
    }

    /// Declare the names of patterns with the Error type after a bad
    /// pattern, so the arm's uses of them aren't reported as unknown.
    pub(super) fn patterns_as_error<'p>(&mut self, ps: impl Iterator<Item = &'p ast::Pattern>, multi: bool, seen: &mut Vec<String>) {
        for p in ps {
            self.sub_pattern(p, &Type::Error, true, multi, false, seen);
        }
    }

    fn for_loop(&mut self, label: &Option<ast::Ident>, pat: &ast::Pattern, iter: &ForIter, body: &ast::Block, span: Span) -> hir::Expr {
        let mk = |kind| hir::Expr { kind, ty: Type::Unit, span };
        // A name (or `_`, a local of that name, as before milestone Q), or
        // a pattern (`for$` holds the element, `for_pattern_body`).
        let var = match &pat.kind {
            ast::PatKind::Bind(id) => Some(id.clone()),
            ast::PatKind::Wild => Some(ast::Ident { name: "_".into(), span: pat.span }),
            _ => None,
        };
        match iter {
            ForIter::Range(lo, hi, inclusive, ops) => {
                let (a, b, ty) = self.range_bounds(lo, hi, None);
                // `(lo..hi).rev().step_by(k)` (milestone Q).
                if !ops.is_empty() || var.is_none() {
                    let ty = if ty.is_int() { ty } else { Type::Error };
                    return self.stepped_range(label, pat, a, b, *inclusive, ops, ty, body, span);
                }
                let var = var.unwrap();
                self.scopes.push(HashMap::new());
                let mark = crate::ide::mark();
                let id = self.declare(&var.name, ty, false, var.span);
                crate::ide::rescope(mark, var.span.to(body.span), "for");
                self.local_info[id].kind = LocalKind::Loop;
                self.push_loop(label, "for", None);
                let blk = self.unit_block(body);
                self.loops.pop();
                self.scopes.pop();
                mk(H::ForRange(id, Box::new(a), Box::new(b), *inclusive, blk))
            }
            ForIter::Each(seq) => {
                // A range value (milestone Q2): `for i in r`, `for i in
                // r.rev().step_by(2)`: `range_method` takes these `.rev()`
                // and `.step_by(k)` calls on a range as the loop's
                // adapters (on anything else they are its own methods).
                let saved = std::mem::replace(&mut self.range_adapters, (range_values::adapter_calls(seq), Vec::new()));
                let s = self.expr(seq, None);
                let (_, ops) = std::mem::replace(&mut self.range_adapters, saved);
                if self.range_receiver(&s.ty).is_some() && !matches!(s.ty, Type::Ptr(..)) {
                    return self.range_value_loop(label, pat, s, ops, body, span);
                }
                if s.ty.is_raw() {
                    self.raw_needs_unsafe(seq.span, "loop over a raw slice");
                }
                // An iterator, a view of one, a box of one (milestone I-b,
                // plan §28.7.2): where main can't iterate.
                if s.ty.elem().is_none() && self.iterates(&s.ty) {
                    return self.iterator_loop(label, pat, s, seq.span, body, span);
                }
                // `for x in e` over a view of an array, a `[dyn]T` or a
                // `box []T` (milestone V-b, plan §37.10.1, VB17): `x` views
                // each element; the loop lends `e` writably only if the body
                // writes through `x` (VB30, the kinds walk).
                if let Type::Ptr(t, vk @ (View::Mut | View::Const)) = &s.ty
                    && matches!(**t, Type::Array(..) | Type::Dyn(_) | Type::Slice(_, View::Own))
                {
                    let elem = t.elem().unwrap();
                    // (Milestone LT-S, rule 4, LTSf-1: an element holding
                    // views that isn't a view struct or an owner keeps main's
                    // refusal of a view of it, as `&v[i]` does.)
                    // (The sequence as written, and its base for the help's
                    // indexes: LTSfu's LD303.)
                    let written = self.g.text_of(seq.span).unwrap_or_else(|| "&v".into());
                    let text = written.strip_prefix('&').map_or(written.as_str(), str::trim_start).to_string();
                    let name = var.as_ref().map(|v| v.name.as_str()).filter(|n| *n != "_").unwrap_or("x");
                    if self.elem_view_refused(&elem, seq.span, &format!("`for {name} in {written}` would give a view of each element"), &text, name) {
                        return err_expr(span);
                    }
                    let xty = Type::Ptr(Box::new(elem), *vk);
                    let Some(var) = var else {
                        self.diags.push(
                            Diag::error(pat.span, "`for` over a view binds one name to a view of each element")
                                .help("bind a name, and match the element in the body: `for x in &v { let (a, b) = *x; }`"),
                        );
                        return err_expr(span);
                    };
                    self.scopes.push(HashMap::new());
                    let mark = crate::ide::mark();
                    self.push_loop(label, "for", None);
                    let id = self.declare(&var.name, xty, false, var.span);
                    self.local_info[id].kind = LocalKind::Loop;
                    let blk = self.unit_block(body);
                    crate::ide::rescope(mark, pat.span.to(body.span), "for");
                    self.loops.pop();
                    self.scopes.pop();
                    let w = *vk == View::Mut && closures::writes_through(&blk, id, &self.locals, &self.g.defs());
                    return mk(H::ForEachRef(id, Box::new(s), blk, w));
                }
                let elem = match s.ty.elem() {
                    Some(t) => t,
                    None => {
                        // A range of a type parameter (milestone U, D10).
                        let param_range = match &s.ty {
                            Type::Struct(id) => self.g.structs[*id].generic.as_ref().is_some_and(|(_, a)| matches!(a, Type::Param(_))),
                            _ => false,
                        };
                        if param_range {
                            self.diags.push(
                                Diag::error(seq.span, format!("`for` over a `{}` needs its ends to be of an integer type, and a type parameter can't promise that", self.show(&s.ty)))
                                    .note(None, "Kl has no bound for integer types: a generic body can store and pass a range of a `T`, not count through it")
                                    .help("take the range's ends as `i64`s (or another integer type), or write the function for that type"),
                            );
                        } else if !s.ty.is_flexible() {
                            let msg = format!(
                                "cannot iterate over {} (use an array, slice, str or a range `a..b`)",
                                self.show(&s.ty)
                            );
                            // A struct or enum of the program's (milestone
                            // I-b, plan §28.7.2): it could be an iterator.
                            let target = match &s.ty {
                                Type::Ptr(t, _) => (**t).clone(),
                                t => t.clone(),
                            };
                            let own = matches!(target, Type::Struct(_) | Type::Enum(_) | Type::Tagged(_))
                                && crate::types::range_of(&target, &self.g.defs()).is_none()
                                && !crate::types::is_tuple(&target, &self.g.defs())
                                && matches!(crate::types::head_of(&target, &self.g.defs()), Some(crate::types::Head::Struct(_) | crate::types::Head::Enum(_)))
                                && !matches!(&target, Type::Tagged(id) if self.g.enums[*id].generic.is_some());
                            if own && let Some(it) = self.g.traits.lang.iterator {
                                let shown = self.show(&target).to_string();
                                let d = match self.hidden_prelude_note(it, seq.span) {
                                    Some(note) => Diag::error(seq.span, msg).help(format!("implement the prelude's `Iterator` for `{shown}` to loop over it")).note(None, note),
                                    None => Diag::error(seq.span, msg).help(format!("implement `Iterator` for `{shown}` to loop over it: `impl Iterator for {shown} {{ type Item = ...; fn next(var self) -> Option<Self.Item> {{ ... }} }}`")),
                                };
                                self.diags.push(d);
                            } else {
                                self.error(seq.span, msg);
                            }
                        }
                        Type::Error
                    }
                };
                // Elements holding views, by value (milestone LT-S, rule 8,
                // LD58): klc doesn't follow their views out of the owner;
                // `for x in &all` does.
                if crate::types::lts_elem(&elem, &self.g.defs()) {
                    let t = self.show(&elem).to_string();
                    let text = self.g.text_of(seq.span).unwrap_or_else(|| "xs".into());
                    self.diags.push(
                        Diag::error(seq.span, format!("`for` can't give the elements by value here: they hold views (`{t}`)"))
                            .note(None, "klc follows the views an owner holds only where the owner is; a copy taken out by a loop would carry them where it can't")
                            .help(if matches!(s.ty, Type::Slice(..)) {
                                // (A slice is a view: `&` of it is refused; LT-S has
                                // no `for` over a slice of view structs yet, a cost.)
                                let base = text.strip_suffix("[..]").unwrap_or(&text);
                                format!("go through the indexes: `for i in 0..{base}.len {{ let x = &{base}[i]; .. }}`")
                            } else {
                                format!("loop over views of the elements: `for x in &{text}`")
                            }),
                    );
                    if !matches!(s.ty, Type::Slice(..))
                        && let Some(d) = self.diags.list.last_mut()
                    {
                        *d = d.clone().fix("loop over `&`", vec![(Span { lo: seq.span.lo, hi: seq.span.lo }, "&".into())]);
                    }
                    return err_expr(span);
                }
                if crate::types::owns(&elem, &self.g.defs()) {
                    let t = self.show(&elem);
                    let what = match &var {
                        Some(v) => format!("`{}`", v.name),
                        None => "the pattern".to_string(),
                    };
                    // A type parameter without `Copy` may own memory (milestone U).
                    let bound = ops::copies(&elem, &self.g.defs());
                    let owns = if matches!(bound, Err(ops::Why::Bound(..))) { "may own" } else { "owns" };
                    // (Through a read-only view, an element can't be taken.)
                    let read_only = matches!(&s.ty, Type::Slice(_, crate::types::View::Const) | Type::Ptr(_, crate::types::View::Const));
                    let how = if read_only {
                        "go through the indexes (`for i in 0..xs.len`) and use `&xs[i]`, a view of each"
                    } else {
                        "go through the indexes (`for i in 0..xs.len`) and use `xs[i]`, `&xs[i]`, or `take(&xs[i])` to move one out"
                    };
                    let each = if owns == "owns" { crate::names::a_type(&t) } else { crate::names::a_code(&t) };
                    // (A type that moves only for a `Drop` has one, milestone W.)
                    let why = match crate::types::moves_for_drop(&elem, &self.g.defs()) {
                        Some(w) if owns == "owns" => w,
                        _ => format!("{owns} memory"),
                    };
                    let mut d = Diag::error(pat.span, format!("`for` can't give {what} the elements by value: each is {each}, which {why}")).note(None, how);
                    // An owner itself can be consumed (milestone I-b's
                    // `into_iter`; the tools review's NIT 6).
                    // (Only where it can be moved: not through a view, `*p`
                    // or an element, the verification's MINOR 2.)
                    if matches!(&s.ty, Type::Dyn(_) | Type::Slice(_, crate::types::View::Own)) && self.g.traits.lang.iterator.is_some() && movable_owner(&s) {
                        let help = "or consume the array, which gives the elements by value: `.into_iter()`";
                        // (Parentheses around what a postfix call wouldn't
                        // take whole: an `if`, a block.)
                        let bare = matches!(seq.kind, A::Name(_) | A::Field(..) | A::Call(..) | A::TypeArgs(..));
                        let edits = if bare {
                            vec![(Span { lo: seq.span.hi, hi: seq.span.hi }, ".into_iter()".into())]
                        } else {
                            vec![(Span { lo: seq.span.lo, hi: seq.span.lo }, "(".into()), (Span { lo: seq.span.hi, hi: seq.span.hi }, ").into_iter()".into())]
                        };
                        d = d.help(help).fix("add `.into_iter()`", edits);
                    }
                    if let Err(ops::Why::Bound(p, b)) = bound {
                        let (help, fix) = self.bound_fix(p, b);
                        d = d.note(None, format!("`{}` isn't `Copy`, so it may own memory", self.g.params[p].name)).help(help.clone()).fix(help, fix);
                    }
                    self.diags.push(d);
                }
                self.scopes.push(HashMap::new());
                let mark = crate::ide::mark();
                self.push_loop(label, "for", None);
                let (id, blk) = match var {
                    Some(var) => {
                        let id = self.declare(&var.name, elem, false, var.span);
                        self.local_info[id].kind = LocalKind::Loop;
                        (id, self.unit_block(body))
                    }
                    None => self.for_pattern_body(pat, elem, body),
                };
                crate::ide::rescope(mark, pat.span.to(body.span), "for");
                self.loops.pop();
                self.scopes.pop();
                mk(H::ForEach(id, Box::new(s), blk))
            }
        }
    }
}

// ---- device registers ----------------------------------------------------

/// The consuming-register reads that one evaluation of `e` can make, with
/// their spans. Where control goes one of several ways (`if` branches,
/// `match` arms), each register counts with the way that reads it most.
/// A nested block counts with its value (its tail); its statements, and
/// loop bodies, are counted on their own, statement by statement.
fn consuming_reads(e: &hir::Expr, g: &Globals, out: &mut Vec<(RegId, Span)>) {
    let mut go = |x: &hir::Expr| consuming_reads(x, g, out);
    match &e.kind {
        H::RegRead(a) => {
            if g.regs[a.reg].consuming {
                out.push((a.reg, e.span));
            }
        }
        H::RegWrite(_, v) | H::RegCompound(_, _, v) => go(v),
        H::Unary(_, x)
        | H::Cast(x)
        | H::Field(x, _)
        | H::Len(x)
        | H::Cap(x)
        | H::ArrayRepeat(x, _)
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
        | H::BoxNew(x)
        | H::Unsize(x)
        | H::Panic(x) => go(x),
        H::Swap(a, b) => {
            go(a);
            go(b);
        }
        H::Atomic(_, p, args, _) => {
            go(p);
            args.iter().for_each(go);
        }
        H::Alloc(Some(n)) => go(n),
        H::Append(p, args) => {
            go(p);
            args.iter().for_each(go);
        }
        H::Reserve(p, n) => {
            go(p);
            go(n);
        }
        H::Binary(_, l, r) | H::Index(l, r) => {
            go(l);
            go(r);
        }
        H::Call(_, _, args, _) | H::DynCall(_, _, args, _) | H::Print(args, _) | H::ArrayLit(args) | H::Variant(_, _, args) | H::FloatOp(_, args) => args.iter().for_each(go),
        H::CallIndirect(f, args) => {
            go(f);
            args.iter().for_each(go);
        }
        H::StructLit(fields) => fields.iter().for_each(|(_, x)| go(x)),
        H::Slice(b, lo, hi, _) => {
            go(b);
            [lo, hi].into_iter().flatten().for_each(|x| go(x));
        }
        H::Block(b) => {
            if let Some(t) = &b.tail {
                go(t);
            }
        }
        H::If(c, then, els) => {
            go(c);
            let mut a = Vec::new();
            if let Some(t) = &then.tail {
                consuming_reads(t, g, &mut a);
            }
            let mut b = Vec::new();
            if let Some(x) = els {
                consuming_reads(x, g, &mut b);
            }
            out.extend(most_per_reg(vec![a, b]));
        }
        H::While(c, _) => go(c),
        H::ForRange(_, lo, hi, _, _) => {
            go(lo);
            go(hi);
        }
        H::ForEach(_, seq, _) | H::ForEachRef(_, seq, _, _) => go(seq),
        H::Match(x, arms) => {
            go(x);
            // Arm k runs after the guards of the arms before it.
            let mut guards = Vec::new();
            let mut ways = Vec::new();
            for arm in arms {
                if let Some(gd) = &arm.guard {
                    consuming_reads(gd, g, &mut guards);
                }
                let mut w = guards.clone();
                consuming_reads(&arm.body, g, &mut w);
                ways.push(w);
            }
            out.extend(most_per_reg(ways));
        }
        H::Return(Some(x), _) | H::Break(_, Some(x), _) => go(x),
        H::Equal(_, l, r) | H::Order(_, l, r) | H::Cmp(_, l, r) => {
            go(l);
            go(r);
        }
        H::RegWait(w) => {
            // The `else` block runs or not: an alternative to nothing.
            w.old.iter().for_each(&mut go);
            if let Some((t, _, b)) = &w.within {
                go(t);
                if let Some(x) = &b.tail {
                    go(x);
                }
            }
        }
        _ => {}
    }
}

/// The reads of alternative ways: for each register, those of the way
/// that reads it most often.
fn most_per_reg(ways: Vec<Vec<(RegId, Span)>>) -> Vec<(RegId, Span)> {
    let mut regs: Vec<RegId> = ways.iter().flatten().map(|(r, _)| *r).collect();
    regs.sort();
    regs.dedup();
    let mut out = Vec::new();
    for r in regs {
        let best = ways.iter().max_by_key(|w| w.iter().filter(|(x, _)| *x == r).count()).unwrap();
        out.extend(best.iter().filter(|(x, _)| *x == r).copied());
    }
    out
}

/// Can only an interrupt handler change the value of `cond`? It reads
/// locals, variables and constants, without register reads, calls or
/// pointers (so nothing but a handler's write to a `shared` variable can
/// change it while the main program waits). Sets `shared` when it reads
/// a shared variable.
fn interrupt_only(e: &hir::Expr, g: &Globals, shared: &mut bool) -> bool {
    let mut go = |x: &hir::Expr| interrupt_only(x, g, shared);
    match &e.kind {
        H::Int(_) | H::Float(_) | H::Bool(_) | H::Local(_) => true,
        H::Variant(_, _, vals) => vals.is_empty(),
        H::Global(id) => {
            *shared |= g.globals[*id].shared;
            true
        }
        H::Unary(_, x) | H::Cast(x) | H::Field(x, _) | H::Len(x) | H::ArrayRepeat(x, _) => go(x),
        H::Binary(_, l, r) => go(l) && go(r),
        // `==` on values in variables (arrays and structs: no pointers
        // behind them) and literals.
        H::Equal(_, l, r) | H::Order(_, l, r) | H::Cmp(_, l, r) => !has_view(&l.ty, g) && !has_view(&r.ty, g) && go(l) && go(r),
        H::ArrayLit(xs) | H::FloatOp(_, xs) => xs.iter().all(go),
        H::StructLit(fs) => fs.iter().all(|(_, x)| go(x)),
        H::Str(_) => true,
        H::Index(b, i) => matches!(b.ty, Type::Array(..)) && go(b) && go(i),
        // `X.load()` of a `shared` variable (milestone H).
        H::Atomic(hir::AtomicOp::Load, p, _, _) => matches!(&p.kind, H::AddrOf(x) if go(x)),
        _ => false,
    }
}

/// `Range { .. }` or `RangeInclusive { .. }` as a struct literal or
/// pattern, when the program has no type of that name: the built-in
/// ranges are made and taken apart otherwise (the review of Q2, N4).
fn builtin_range_struct(name: &ast::Ident, pattern: bool) -> Option<Diag> {
    let inclusive = match name.name.as_str() {
        "Range" => false,
        "RangeInclusive" => true,
        _ => return None,
    };
    let (ends, make) = if inclusive { ("`r.start()` and `r.end()`", "`a..=b`") } else { ("`r.start` and `r.end`", "`a..b`") };
    let what = if pattern { "matched with a struct pattern" } else { "built with a struct literal" };
    Some(
        Diag::error(name.span, format!("the built-in `{}` can't be {what}", name.name))
            .help(if pattern { format!("bind the whole range and read its ends, {ends}, or compare it with `==`") } else { format!("write {make}") }),
    )
}

/// Does `e` read a C global (`extern var`/`extern let`) itself, outside
/// the functions it calls?
fn reads_c_global(e: &hir::Expr, g: &Globals) -> bool {
    let mut found = false;
    crate::own::walk_expr(
        e,
        &mut |x| {
            if let H::Global(id) = x.kind {
                found |= g.globals[id].extern_;
            }
        },
        &mut |_| {},
    );
    found
}

/// Does a value of type `t` lead elsewhere in memory (a pointer, slice,
/// string or `[dyn]`), so that comparing it reads memory other than its
/// own? (A string literal's bytes never change, but a `str` variable may
/// view anything.)
fn has_view(t: &Type, g: &Globals) -> bool {
    match t {
        Type::Array(e, _) => has_view(e, g),
        Type::Struct(id) => g.structs[*id].fields.iter().any(|(_, f)| has_view(f, g)),
        Type::Tagged(id) => g.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| has_view(f, g))),
        Type::Int(_) | Type::Bool | Type::Enum(_) | Type::Fn(..) => false,
        _ => true,
    }
}

impl FnChecker<'_> {
    /// The `shared` variable a place is part of (`buf`, `buf[i]`).
    fn shared_root(&self, p: &hir::Expr) -> Option<usize> {
        match &p.kind {
            H::Global(id) if self.g.globals[*id].shared => Some(*id),
            H::Index(b, _) | H::Field(b, _) if matches!(b.ty, Type::Array(..) | Type::Struct(_)) => self.shared_root(b),
            _ => None,
        }
    }

    /// A place that may be misaligned (milestone H): a field of a packed
    /// struct whose type is more than 1-aligned, or a part of one; the
    /// packed struct's name and the field's. A pointer or slice to it
    /// would break its type's alignment, which KlaussCPU's 16- and 32-bit
    /// stores and LR/SC require (a misaligned one traps): refused, as in
    /// Rust (E0793).
    fn misaligned(&self, p: &hir::Expr) -> Option<(String, String)> {
        let d = self.g.defs();
        let align = |t: &Type| crate::types::size_align(t, &d).1;
        match &p.kind {
            H::Field(b, i) => {
                let Type::Struct(sid) = &b.ty else { return None };
                let def = &self.g.structs[*sid];
                let (fname, ft) = def.fields.get(*i)?;
                if align(ft) <= 1 {
                    return None;
                }
                // In a `packed(N)` struct (milestone Q2) only a field more
                // than N-aligned.
                if def.packed.is_some_and(|n| align(ft) > n) {
                    return Some((def.name.clone(), fname.clone()));
                }
                self.misaligned(b)
            }
            H::Index(b, _) if matches!(b.ty, Type::Array(..)) && align(&p.ty) > 1 => self.misaligned(b),
            _ => None,
        }
    }

    /// Report a pointer or slice into a field of a packed struct.
    /// Is `&p` an F8 form (milestone LT1+, plan §38.35 F8, A1–A5, LD516):
    /// `&` of a place holding a `str` or read-only views? (Out of
    /// `expr_inner`, whose debug frame each nesting level pays.)
    #[inline(never)]
    fn is_f8_addr(&self, p: &hir::Expr) -> bool {
        let d = self.g.defs();
        f8_form(p, &p.ty, &d) && !(self.take_arg && through_vs(p, &d))
    }

    /// `&p` as an F8 form: a view with a held set, walked by
    /// check/f8walk.rs (LD532).
    #[inline(never)]
    fn f8_addr_of(&mut self, p: hir::Expr, x_span: Span, span: Span) -> hir::Expr {
        self.g.f8.set(true);
        self.g.f8_forms.borrow_mut().insert((span.lo, span.hi));
        let view = match self.place_access(&p) {
            Access::Write => View::Mut,
            Access::Read(_) => View::Const,
            Access::Temp => {
                self.error(x_span, "cannot take the address of a temporary value; store it in a `var` first");
                return err_expr(span);
            }
        };
        let ty = Type::Ptr(Box::new(p.ty.clone()), view);
        hir::Expr { kind: H::AddrOf(Box::new(p)), ty, span }
    }

    #[track_caller]
    fn misaligned_no_view(&mut self, p: &hir::Expr, span: Span, what: &str) {
        let (sname, fname) = self.misaligned(p).unwrap();
        let t = self.show(&p.ty).to_string();
        let (_, a) = crate::types::size_align(&p.ty, &self.g.defs());
        self.diags.push(
            Diag::error(span, format!("can't {what} this {t}: it is in the field `{fname}` of the packed struct `{sname}`, which may be misaligned"))
                .note(None, format!("a pointer or slice to a {t} must be {a}-aligned, and KlaussCPU's 16- and 32-bit stores and LR/SC trap on a misaligned address"))
                .help(format!("copy it into a local first (`let v = x.{fname};`), and write it back with an assignment")),
        );
    }

    /// `x.op(values)`, an atomic operation (milestone H) on the integer
    /// `b` (a `shared` variable, or an element of a shared array) or on
    /// the one the pointer `b` points to (`*T`, or `*raw T` in `unsafe`;
    /// only `load` through a `*const T`). Rust's names and results:
    /// `compare_exchange(current, new)` gives `Ok(previous)` when it
    /// stored, `Err(actual)` when it didn't. Milestone Q2: on a bool too
    /// (Rust's `AtomicBool`: no arithmetic), and with Rust's orderings as
    /// the last values (`atomic_orders`), SeqCst without.
    fn atomic(&mut self, op: hir::AtomicOp, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> hir::Expr {
        crate::ide::use_(name.span, crate::ide::Def::Builtin(op.name()));
        let fail = |me: &mut Self| {
            for a in args {
                me.expr(a, None);
            }
            err_expr(span)
        };
        let (ptr, t) = match &b.ty {
            Type::Ptr(t, view) => {
                let t = (**t).clone();
                match view {
                    View::Raw if !self.raw_needs_unsafe(bspan, &format!("call the atomic `{}` through a raw pointer", op.name())) => return fail(self),
                    View::Const if op.writes() => {
                        self.diags.push(
                            Diag::error(bspan, format!("`{}` writes, and this is a read-only pointer ({})", op.name(), self.show(&b.ty)))
                                .note(None, "only `load` reads through a `*const T`"),
                        );
                        return fail(self);
                    }
                    View::Own => {
                        self.diags.push(
                            Diag::error(bspan, format!("an atomic operation takes a pointer, not a box ({})", self.show(&b.ty)))
                                .help("call it on a `shared` variable, or through a raw pointer to the memory (`b as *raw T`, in `unsafe`)"),
                        );
                        return fail(self);
                    }
                    _ => {}
                }
                (b, t)
            }
            _ => {
                if self.shared_root(&b).is_none() {
                    let what = match &b.kind {
                        H::Local(id) => format!("`{}` is a local variable", self.locals[*id].name),
                        H::Global(id) => format!("`{}` isn't `shared`", self.g.globals[*id].name),
                        _ => "this isn't a `shared` variable".into(),
                    };
                    self.diags.push(
                        Diag::error(bspan, format!("`{}` is an atomic operation: it works on a `shared` variable, or through a pointer, and {what}", op.name()))
                            .note(None, "atomic operations are for memory that interrupt handlers (or C, or a device) use too: `shared var` variables, and memory a pointer points to")
                            .help("declare it `shared var`, or use plain operations (`x += 1`) on a variable only this code uses"),
                    );
                    return fail(self);
                }
                if self.bitfield_no_view(&b, bspan, "work atomically on") {
                    return fail(self);
                }
                let t = b.ty.clone();
                let ptr = hir::Expr { kind: H::AddrOf(Box::new(b)), ty: Type::Ptr(Box::new(t.clone()), View::Mut), span: bspan };
                (ptr, t)
            }
        };
        if !t.is_int() && t != Type::Bool {
            return fail(self);
        }
        if t == Type::Bool && !op.on_bool() {
            self.diags.push(
                Diag::error(name.span, format!("`{}` is an atomic operation on an integer, and this is bool", op.name()))
                    .note(None, "a bool's atomic operations are Rust's `AtomicBool`'s: load, store, swap, compare_exchange, fetch_and, fetch_or, fetch_xor and fetch_nand"),
            );
            return fail(self);
        }
        // The values, then (milestone Q2) the orderings: one, or a
        // `compare_exchange`'s two, or none.
        let n_orders = if op == hir::AtomicOp::CompareExchange { 2 } else { 1 };
        if args.len() != op.arity() && args.len() != op.arity() + n_orders {
            let want = match op.arity() {
                0 => "no values".to_string(),
                1 => "one value".to_string(),
                _ => "two values, the current one and the new one".to_string(),
            };
            let n = args.len();
            let d = Diag::error(span, format!("`{}` takes {want}, but {n} {} given", op.name(), if n == 1 { "was" } else { "were" }));
            let d = match (op, n > op.arity()) {
                (hir::AtomicOp::CompareExchange, true) => d.note(None, "then, if you give orderings, both: the one on success and the one on failure (`Ordering.AcqRel, Ordering.Acquire`)"),
                (_, true) => d.note(None, "then, if you give one, an ordering (`Ordering.Acquire`, `use atomic.{Ordering};`)"),
                _ => d,
            };
            self.diags.push(d);
            return fail(self);
        }
        let (vargs, oargs) = args.split_at(op.arity());
        let vals: Vec<hir::Expr> = vargs.iter().map(|a| self.expr_as(a, &t)).collect();
        let orders = self.atomic_orders(op, oargs);
        if vals.iter().any(|v| v.ty.contains_error()) {
            return err_expr(span);
        }
        let Some(orders) = orders else { return err_expr(span) };
        let ty = match op {
            hir::AtomicOp::Store => Type::Unit,
            hir::AtomicOp::CompareExchange => self.g.generic(crate::types::Builtin::Result, vec![t.clone(), t.clone()], span, self.diags),
            _ => t,
        };
        hir::Expr { kind: H::Atomic(op, Box::new(ptr), vals, orders), ty, span }
    }

    /// An `atomic.Ordering` given as a constant (milestone Q2): its
    /// variant, or None (reported). `what` names the argument.
    fn ordering_const(&mut self, a: &ast::Expr, what: &str) -> Option<hir::AtomicOrder> {
        // klc's library's (milestone X: a program's own `atomic.kl` hides
        // it, and its `Ordering`, if it has one, is no ordering here).
        let want = self.g.enum_ids.get("atomic.Ordering").filter(|_| self.g.atomic_library()).map(|&id| Type::Enum(id));
        let e = self.expr(a, want.as_ref());
        if e.ty.contains_error() {
            return None;
        }
        if let H::Variant(eid, vi, _) = &e.kind
            && want == Some(Type::Enum(*eid))
        {
            return hir::AtomicOrder::from_name(&self.g.enums[*eid].variants[*vi].name);
        }
        // (A module `atomic` of the program's, not its own file, module 0:
        // a program whose file is atomic.kl hides nothing, the review's
        // NIT 8.)
        let d = if !self.g.atomic_library() && self.g.mods.list.iter().skip(1).any(|m| m.name == "atomic") {
            Diag::error(a.span, format!("{what} is klc's `atomic.Ordering`, and this program's own module `atomic` hides klc's library `atomic`"))
                .note(None, "a program's own `atomic.kl` takes the name `atomic`, so klc's orderings can't be named")
                .help("leave the ordering out (every atomic operation is `SeqCst` without one), or rename the program's `atomic.kl`")
        } else if want.as_ref() == Some(&e.ty) {
            Diag::error(a.span, format!("{what} must be a constant, such as `Ordering.Acquire`"))
                .note(None, "it is part of the instruction klc makes, so it must be known when compiling (Rust also takes one chosen while the program runs, and branches on it; Kl doesn't)")
        } else {
            Diag::error(a.span, format!("{what} is an `atomic.Ordering`, not {}", self.show(&e.ty)))
                .help("`use atomic.{Ordering};`, then `Ordering.Relaxed`, `Ordering.Acquire`, `Ordering.Release`, `Ordering.AcqRel` or `Ordering.SeqCst`")
        };
        self.diags.push(d);
        None
    }

    /// The orderings of an atomic operation `op` given as its last
    /// values `oargs` (none: SeqCst), checked as Rust's lint
    /// `invalid_atomic_ordering` checks them (a load can't release, a
    /// store can't acquire, a failed `compare_exchange` writes nothing).
    /// None after an error (reported).
    fn atomic_orders(&mut self, op: hir::AtomicOp, oargs: &[ast::Expr]) -> Option<hir::AtomicOrders> {
        use hir::AtomicOrder as O;
        if oargs.is_empty() {
            return Some(hir::SEQ_CST);
        }
        let what = if op == hir::AtomicOp::CompareExchange { "the ordering on success" } else { "the ordering" };
        let first = self.ordering_const(&oargs[0], what);
        let second = oargs.get(1).map(|a| self.ordering_const(a, "the ordering on failure"));
        let first = first?;
        match (op, first) {
            (hir::AtomicOp::Load, O::Release | O::AcqRel) => {
                self.diags.push(
                    Diag::error(oargs[0].span, "atomic loads cannot have `Release` or `AcqRel` ordering")
                        .help("consider using ordering modes `Acquire`, `SeqCst` or `Relaxed`"),
                );
                return None;
            }
            (hir::AtomicOp::Store, O::Acquire | O::AcqRel) => {
                self.diags.push(
                    Diag::error(oargs[0].span, "atomic stores cannot have `Acquire` or `AcqRel` ordering")
                        .help("consider using ordering modes `Release`, `SeqCst` or `Relaxed`"),
                );
                return None;
            }
            _ => {}
        }
        let Some(second) = second else { return Some([first, first]) };
        let second = second?;
        if matches!(second, O::Release | O::AcqRel) {
            self.diags.push(
                Diag::error(oargs[1].span, "`compare_exchange`'s failure ordering may not be `Release` or `AcqRel`, since a failed `compare_exchange` does not result in a write")
                    .help("consider using `Acquire` or `Relaxed` failure ordering instead"),
            );
            return None;
        }
        Some([first, second])
    }


    /// A call of an intrinsic (milestone H, lib/cpu.kl): a system
    /// register given as a constant (it is part of the instruction), and
    /// only what the target's mode allows: a klausscpu-linux program runs
    /// in user mode, where MFSR reads only STATUS, TP and CYCLE, and MTSR,
    /// WAIT, DELAY, the TLB instructions and the cache controller (MMIO)
    /// are the kernel's; SYSCALL needs a kernel, so not on bare metal
    /// (milestone Q2). False after an error (reported).
    fn intrinsic_ok(&mut self, id: usize, vals: &[hir::Expr], name_span: Span, span: Span) -> bool {
        let key = self.g.funcs[id].key.clone();
        let name = key.rsplit('.').next().unwrap_or(&key).to_string();
        let shown = crate::names::shown_msg(&key);
        // lib/atomic.kl's fences (milestone Q2): the ordering a constant,
        // not `Relaxed` (Rust: "there is no such thing as a relaxed
        // fence"); fine on every target.
        if key == "atomic.fence" || key == "atomic.compiler_fence" {
            return match vals.first().map(|v| &v.kind) {
                Some(H::Variant(eid, vi, _)) if self.g.enums[*eid].variants[*vi].name == "Relaxed" => {
                    self.diags.push(
                        Diag::error(vals[0].span, "memory fences cannot have `Relaxed` ordering")
                            .help("consider using ordering modes `Acquire`, `Release`, `AcqRel` or `SeqCst`"),
                    );
                    false
                }
                Some(H::Variant(..)) => true,
                _ => {
                    let at = vals.first().map_or(span, |v| v.span);
                    self.diags.push(
                        Diag::error(at, format!("`{shown}` needs the ordering as a constant, such as `Ordering.Acquire`"))
                            .note(None, "it is part of the instruction LLVM makes, so it can't be chosen while the program runs"),
                    );
                    false
                }
            };
        }
        // The system register, a constant `Sr.X`.
        let sr = if matches!(name.as_str(), "mfsr" | "mtsr") {
            match vals.first().map(|v| &v.kind) {
                Some(H::Variant(eid, vi, _)) => Some((self.g.enums[*eid].variants[*vi].name.clone(), self.g.enums[*eid].variants[*vi].value)),
                // Not a `cpu.Sr` at all: the type's mismatch is reported.
                _ if !matches!(vals.first().map(|v| &v.ty), Some(Type::Enum(_))) => return false,
                _ => {
                    let at = vals.first().map_or(span, |v| v.span);
                    self.diags.push(
                        Diag::error(at, format!("`{shown}` needs the system register as a constant, such as `cpu.Sr.CYCLE`"))
                            .note(None, "the register's number is part of the MFSR or MTSR instruction, so it can't be chosen while the program runs"),
                    );
                    return false;
                }
            }
        } else {
            None
        };
        if name == "mtsr" && sr.as_ref().is_some_and(|(n, _)| n == "CYCLE") {
            self.diags.push(
                Diag::error(vals[0].span, "`Sr.CYCLE` is read-only: MTSR to it is an illegal instruction")
                    .note(None, "the cycle counter counts from reset; measure a difference of two reads"),
            );
            return false;
        }
        // SYSCALL asks a kernel, and bare metal has none (milestone Q2).
        if name == "syscall" && self.opts.baremetal {
            self.diags.push(
                Diag::error(name_span, format!("`{shown}` asks the kernel for a system call, and a bare-metal program has no kernel"))
                    .note(None, "SYSCALL raises an exception, and with no exception vector installed (Kl's bare-metal runtime installs none) the CPU stops")
                    .help("call it under the board's Linux (`--target klausscpu-linux`), or use the devices directly on bare metal"),
            );
            return false;
        }
        if !self.opts.user_mode {
            return true;
        }
        let user_ok = match name.as_str() {
            "mfsr" => sr.as_ref().is_some_and(|(n, _)| matches!(n.as_str(), "STATUS" | "TP" | "CYCLE")),
            "cycle" | "fence" | "dcbz" | "syscall" => true,
            _ => false,
        };
        if user_ok {
            return true;
        }
        let what = match (&sr, name.as_str()) {
            (Some((n, _)), _) => format!("`{shown}(Sr.{n})`"),
            _ => format!("`{shown}`"),
        };
        let d = Diag::error(name_span, format!("{what} needs supervisor mode, and a klausscpu-linux program runs in user mode"));
        let d = match name.as_str() {
            "mfsr" => d.note(None, "user mode may read only `Sr.STATUS`, `Sr.TP` and `Sr.CYCLE` (CPU_ARCHITECTURE.md §13.2); the others belong to the kernel"),
            "mtsr" => d.note(None, "under Linux the system registers are the kernel's, and `Sr.TP`, the one user mode may write, is musl's thread pointer"),
            "wait" | "delay" => d.note(None, "WAIT and DELAY are privileged; under Linux, sleep (`os.sleep_ms`) or wait for a register (`wait change`)"),
            "tlbwi" | "tlbr" | "tlbp" | "tlbinv" => d.note(None, "the TLB instructions are privileged: under Linux the TLB is the kernel's"),
            _ => d.note(None, "the cache controller's registers are the kernel's; a Linux program's buffers are kept coherent by the kernel"),
        };
        self.diags.push(d.help("build it for bare metal (`--target klausscpu-none`), where the program runs in supervisor mode"));
        false
    }

    /// Report a pointer or slice into a `shared` variable.
    #[track_caller]
    fn shared_no_view(&mut self, p: &hir::Expr, span: Span, what: &str) {
        let id = self.shared_root(p).unwrap();
        let name = self.g.globals[id].name.clone();
        self.diags.push(
            Diag::error(span, format!("can't {what} the `shared` variable `{name}`"))
                .note(None, "every access to a `shared` variable is volatile, and a pointer or slice would lose that; copy the value into a local first"),
        );
    }

    /// Is `e` the name of a device (and not of a local)?
    fn device_name(&self, e: &ast::Expr) -> Option<usize> {
        let id = match &e.kind {
            A::Name(n) if self.lookup(n).is_none() => self.g.device_ids.get(n).copied(),
            _ => None,
        };
        if let Some(id) = id {
            crate::ide::use_(e.span, crate::ide::Def::Device(id));
        }
        id
    }

    /// The register of device `d` called `name`, or None (reported).
    fn find_reg(&mut self, d: usize, name: &ast::Ident) -> Option<RegId> {
        let dev = &self.g.devices[d];
        if let Some(&r) = dev.regs.iter().find(|&&r| self.g.regs[r].name == name.name) {
            crate::ide::use_(name.span, crate::ide::Def::Reg(r));
            return Some(r);
        }
        let names: Vec<_> = dev.regs.iter().map(|&r| self.g.regs[r].name.as_str()).collect();
        let msg = format!("device `{}` has no register `{}`", dev.name, name.name);
        let note = format!("its registers are: {}", names.join(", "));
        self.diags.push(Diag::error(name.span, msg).note(None, note).did_you_mean(&name.name, name.span, names.iter().copied()));
        None
    }

    /// Classify `Dev.reg` and `Dev.reg.field`.
    fn reg_path(&mut self, e: &ast::Expr) -> RegPath {
        let A::Field(base, last) = &e.kind else { return RegPath::No };
        if let Some(d) = self.device_name(base) {
            return match self.find_reg(d, last) {
                Some(r) => RegPath::Reg(r, None),
                None => RegPath::Bad,
            };
        }
        let A::Field(dev, reg) = &base.kind else { return RegPath::No };
        let Some(d) = self.device_name(dev) else { return RegPath::No };
        let Some(r) = self.find_reg(d, reg) else { return RegPath::Bad };
        let def = &self.g.regs[r];
        match def.field(&last.name) {
            Some(f) => {
                crate::ide::use_(last.span, crate::ide::Def::RegField(r, f));
                RegPath::Reg(r, Some(f))
            }
            None => {
                let msg = format!("register `{}` has no field `{}`", def.full_name, last.name);
                let d = Diag::error(last.span, msg);
                let d = if def.fields.is_empty() {
                    d.note(None, format!("`{}` has no fields", def.full_name))
                } else {
                    let names: Vec<_> = def.fields.iter().map(|f| f.name.as_str()).collect();
                    d.note(None, format!("its fields are: {}", names.join(", ")))
                };
                self.diags.push(d);
                RegPath::Bad
            }
        }
    }

    /// Under Linux only the registers /dev/klausscpu-mmio allows can be
    /// used; reports the others.
    fn check_linux(&mut self, r: RegId, span: Span) -> bool {
        let def = &self.g.regs[r];
        if !self.opts.linux_mmio || def.linux {
            return true;
        }
        let allowed: Vec<&str> = self.g.regs.iter().filter(|r| r.linux).map(|r| r.full_name.as_str()).collect();
        // In one of klc's libraries: allowed here, and an error only if
        // the program calls the function (`linux_library_uses`), so that a
        // library can have functions for bare metal beside portable ones.
        let m = self.g.mods.at(span.lo);
        if m != 0 && self.g.mods.list[m].builtin {
            if let Some(f) = self.func_id {
                self.g.linux_lib.borrow_mut().push((f, r, span));
            }
            return true;
        }
        let msg = format!(
            "`{}` (0x{:X}) can't be used in a klausscpu-linux program: Linux allows only the registers that /dev/klausscpu-mmio whitelists",
            def.full_name, def.addr
        );
        let note = if allowed.is_empty() {
            "no register of this program's devices is marked `linux`".to_string()
        } else {
            format!("the whitelisted registers are: {}", allowed.join(", "))
        };
        // The notes once per compilation.
        let first = !self.diags.list.iter().any(|d| d.msg.contains("/dev/klausscpu-mmio whitelists"));
        let d = Diag::error(span, msg);
        let d = if first {
            d.note(None, note).note(None, "a bare-metal program (`--target klausscpu-none`) can use every register")
        } else {
            d
        };
        self.diags.push(d);
        false
    }

    fn access(&self, r: RegId, f: Option<usize>, ty: Type) -> hir::RegAccess {
        let field = f.map(|f| {
            let fd = &self.g.regs[r].fields[f];
            (fd.lo, fd.width)
        });
        hir::RegAccess { reg: r, field, ty }
    }

    /// The name of a register or field for messages: `Rgb.led1.r`.
    fn reg_name(&self, r: RegId, f: Option<usize>) -> String {
        let def = &self.g.regs[r];
        match f {
            Some(f) => format!("{}.{}", def.full_name, def.fields[f].name),
            None => def.full_name.clone(),
        }
    }

    /// A read of `Dev.reg` or `Dev.reg.field`.
    fn reg_read(&mut self, r: RegId, f: Option<usize>, span: Span) -> hir::Expr {
        if !self.check_linux(r, span) {
            return err_expr(span);
        }
        let def = &self.g.regs[r];
        let name = self.reg_name(r, f);
        if !def.readable {
            let d = Diag::error(span, format!("`{}` is write-only, so `{name}` can't be read", def.full_name));
            let d = if def.trigger { d.note(None, format!("`{}` is a trigger: write it with `{}.trigger()`", def.full_name, def.full_name)) } else { d };
            self.diags.push(d);
            return err_expr(span);
        }
        let ty = match f {
            Some(f) => def.fields[f].ty.clone(),
            None => match def.read {
                Some(side) => Type::Int(side.ty),
                None => {
                    let names: Vec<_> = def.fields.iter().map(|f| format!("`{}.{}`", def.full_name, f.name)).collect();
                    let d = Diag::error(span, format!("`{name}` has no value type, so it can't be read as a whole"));
                    let d = if names.is_empty() { d } else { d.note(None, format!("read one of its fields: {}", names.join(", "))) };
                    self.diags.push(d);
                    return err_expr(span);
                }
            },
        };
        let acc = self.access(r, f, ty.clone());
        hir::Expr { kind: H::RegRead(acc), ty, span }
    }

    /// `wait change REG [from OLD] [within T ms else { ... }]`.
    fn wait_change(&mut self, w: &ast::WaitChange, span: Span) -> hir::Expr {
        // After an error the rest is still checked for its own errors.
        let rest = |c: &mut Self, hint: Option<Type>| {
            if let Some(o) = &w.from {
                c.discarded_value(o, hint.clone());
            }
            if let Some((t, _, b)) = &w.within {
                c.expr(t, None);
                if let Some(b) = b {
                    c.block(b, hint.as_ref());
                }
            }
            err_expr(span)
        };
        let (r, f) = match self.reg_path(&w.reg) {
            RegPath::Reg(r, f) => (r, f),
            RegPath::Bad => return rest(self, None),
            RegPath::No => {
                // Not a register: unless that is already reported (an
                // unknown name, say).
                if self.expr(&w.reg, None).ty != Type::Error {
                    self.diags.push(
                        Diag::error(w.reg.span, "`wait change` waits for a device register or a field of one")
                            .note(None, "for example `wait change Board.switches` or `wait change Board.switches.sw0`; `wait until COND;` waits for a condition"),
                    );
                }
                return rest(self, None);
            }
        };
        let read = self.reg_read(r, f, w.reg.span);
        let H::RegRead(acc) = read.kind else { return rest(self, None) };
        let def = &self.g.regs[r];
        let name = self.reg_name(r, f);
        let ty = acc.ty.clone();
        if def.consuming {
            self.diags.push(
                Diag::error(w.reg.span, format!("can't wait for `{name}` to change: reading `{}` has a side effect (`consuming`)", def.full_name))
                    .note(None, "a wait reads the register again and again"),
            );
            return rest(self, Some(ty));
        }
        if self.opts.linux_mmio && !def.waitable {
            let waitable: Vec<&str> = self.g.regs.iter().filter(|r| r.waitable && r.linux).map(|r| r.full_name.as_str()).collect();
            let d = Diag::error(w.reg.span, format!("can't wait for `{name}` to change in a klausscpu-linux program: `{}` isn't `waitable`", def.full_name));
            // The notes once per compilation.
            let first = !self.diags.list.iter().any(|d| d.msg.contains("isn't `waitable`"));
            let d = match (first, waitable.is_empty()) {
                (false, _) => d,
                (true, true) => d.note(None, "no register of this program's devices is marked `waitable`"),
                (true, false) => d.note(None, format!("/dev/klausscpu-mmio waits in the kernel only for registers that change by themselves: {}", waitable.join(", "))),
            };
            let d = if first {
                d.note(None, "poll it with `wait until`, or build for bare metal (`--target klausscpu-none`), where any register can be waited for")
            } else {
                d
            };
            self.diags.push(d);
            return rest(self, Some(ty));
        }
        // Interrupts off, no timeout: if only the program writes the
        // register (the LEDs, say), nothing can change it.
        if w.within.is_none() && def.writable && (self.critical > 0 || self.handler.is_some()) {
            let here = if self.critical > 0 { "inside `critical`".to_string() } else { format!("in {}", self.handler.clone().unwrap()) };
            self.diags.push(
                Diag::warning(span, format!("this `wait change` has no timeout and runs with interrupts off ({here})"))
                    .note(None, format!("`{}` can be written: if only the program changes it, no handler can run to do so, and the wait never ends", def.full_name))
                    .note(None, "add `within T ms else { ... }`, or wait outside"),
            );
        }
        let width = match acc.field {
            Some((_, wd)) => wd,
            None => def.read.map_or(64, |s| s.width),
        };
        let old = w.from.as_ref().map(|o| self.write_value(o, &ty, width, &name, f.is_some()));
        // `within T ms` without `else`: an `Option` (milestone O).
        if let Some((t, unit, None)) = &w.within {
            let tv = self.expr(t, None);
            self.require_int(&tv, t.span, "the timeout");
            return self.wait_option(acc, old, tv, if unit.name == "s" { 1000 } else { 1 }, span);
        }
        let mut result = ty.clone();
        let within = match &w.within {
            None => None,
            Some((_, _, None)) => unreachable!("handled above"),
            Some((t, unit, Some(b))) => {
                let tv = self.expr(t, None);
                self.require_int(&tv, t.span, "the timeout");
                let els = self.block(b, Some(&ty));
                match &els.ty {
                    Type::Unit if ty != Type::Unit => result = Type::Unit,
                    found if self.compatible(found, &ty) => {}
                    found => {
                        let at = b.tail.as_ref().map_or(b.span, |x| x.span);
                        let msg = format!(
                            "mismatched types: the `else` block gives {}, but `{name}` is {} (give a {} or nothing)",
                            self.show(found),
                            self.show(&ty),
                            self.show(&ty)
                        );
                        self.error(at, msg);
                    }
                }
                Some((tv, if unit.name == "s" { 1000 } else { 1 }, els))
            }
        };
        let mut x = hir::Expr { kind: H::RegWait(Box::new(hir::RegWait { acc, old, within })), ty: result, span };
        if operands_diverge(&x) {
            x.ty = Type::Never;
        }
        x
    }

    /// `Dev.reg = value`, `Dev.reg.field = value` and their `op=` forms.
    fn reg_write(&mut self, r: RegId, f: Option<usize>, value: &ast::Expr, op: Option<BinOp>, pspan: Span, span: Span) -> hir::Expr {
        let def = self.g.regs[r].clone();
        // After an error the value is still checked, with the type it
        // would have had (so a u64 literal isn't reported as out of range
        // for i64).
        let hint = match f {
            Some(fi) => Some(def.fields[fi].ty.clone()),
            None => def.write.or(def.read).map(|s| Type::Int(s.ty)),
        };
        let bad = |c: &mut Self| {
            c.discarded_value(value, hint.clone());
            err_expr(span)
        };
        if !self.check_linux(r, pspan) {
            return bad(self);
        }
        let name = self.reg_name(r, f);
        let full = &def.full_name;
        if !def.writable {
            self.error(pspan, format!("`{full}` is read-only, so `{name}` can't be written"));
            return bad(self);
        }
        if def.trigger {
            self.diags.push(
                Diag::error(pspan, format!("`{full}` is a trigger: any write acts and the value is ignored"))
                    .note(None, format!("write `{full}.trigger();`")),
            );
            return bad(self);
        }
        // What the value must be, and whether the write needs a read first.
        let (ty, width, reads) = match f {
            Some(fi) => {
                let fd = &def.fields[fi];
                (fd.ty.clone(), fd.width, true)
            }
            None => match def.write {
                Some(side) => (Type::Int(side.ty), side.width, op.is_some()),
                None => {
                    let names: Vec<_> = def.fields.iter().map(|f| format!("`{full}.{}`", f.name)).collect();
                    let d = Diag::error(pspan, format!("`{full}` has no value type, so it can't be written as a whole"));
                    let d = if names.is_empty() { d } else { d.note(None, format!("write its fields: {}", names.join(", "))) };
                    self.diags.push(d);
                    return bad(self);
                }
            },
        };
        // A field write (or `op=`) starts from the current value: the shadow
        // copy, or a read of the register.
        if reads && !def.shadowed {
            let what = if f.is_some() { format!("writing the field `{name}`") } else { format!("`{}=` on `{full}`", op.unwrap().symbol()) };
            if !def.readable {
                let note = if f.is_some() {
                    format!("a field write sends the whole register; declare `{full}` `shadowed` so the compiler keeps a copy, or write the whole register")
                } else {
                    format!("`op=` reads the register first; declare `{full}` `shadowed` so the compiler keeps a copy, or write a whole value")
                };
                self.diags.push(Diag::error(pspan, format!("{what} needs the register's current value, but `{full}` is write-only")).note(None, note));
                return bad(self);
            }
            if def.consuming {
                self.diags.push(
                    Diag::error(pspan, format!("{what} would read `{full}` first, but reading it has a side effect (`consuming`)"))
                        .note(None, format!("write the whole register, or declare `{full}` `shadowed`")),
                );
                return bad(self);
            }
            if def.read != def.write && f.is_none() {
                self.error(pspan, format!("`{}=` would read `{full}`, but its reads and writes have different formats", op.unwrap().symbol()));
                return bad(self);
            }
        }
        let v = match op {
            Some(op) => self.compound_operand(op, &ty, value, span),
            None => self.write_value(value, &ty, width, &name, f.is_some()),
        };
        let acc = self.access(r, f, ty);
        let kind = match op {
            Some(op) => H::RegCompound(op, acc, Box::new(v)),
            None => H::RegWrite(acc, Box::new(v)),
        };
        let mut x = hir::Expr { kind, ty: Type::Unit, span };
        if operands_diverge(&x) {
            x.ty = Type::Never;
        }
        x
    }

    /// Check the value of a write that was rejected, so its own errors are
    /// still reported, but not as a literal out of i64's range when its
    /// type isn't known.
    fn discarded_value(&mut self, value: &ast::Expr, hint: Option<Type>) {
        match hint {
            Some(t) => {
                self.expr(value, Some(&t));
            }
            None if literal_like(value) => {}
            None => {
                self.expr(value, None);
            }
        }
    }

    /// The value of a plain write to a register or field of type `ty` and
    /// `width` bits. A constant must fit the width; a 1-bit (bool) field
    /// also takes the literals 0 and 1.
    fn write_value(&mut self, value: &ast::Expr, ty: &Type, width: u32, name: &str, field: bool) -> hir::Expr {
        let what = if field { "field" } else { "register" };
        if *ty == Type::Bool
            && let Some(n) = literal_value(value)
        {
            if n == 0 || n == 1 {
                return hir::Expr { kind: H::Bool(n == 1), ty: Type::Bool, span: value.span };
            }
            self.error(value.span, format!("{n} is too wide for the 1-bit {what} `{name}` (it takes 0, 1, false or true)"));
            return err_expr(value.span);
        }
        let v = self.expr_as(value, ty);
        if let (H::Int(bits), Type::Int(t)) = (&v.kind, ty)
            && width < t.bits()
            && bits >> width != 0
        {
            let max = (1u64 << width) - 1;
            let shown = if t.signed() { (*bits as i64).to_string() } else { bits.to_string() };
            self.error(value.span, format!("{shown} is too wide for the {width}-bit {what} `{name}` (0..={max}, 0x{max:X})"));
            return err_expr(value.span);
        }
        v
    }

    /// `Dev.reg.trigger()`.
    fn trigger(&mut self, r: RegId, f: Option<usize>, args: &[ast::Expr], base: Span, span: Span) -> hir::Expr {
        for a in args {
            self.expr(a, None);
        }
        if !self.check_linux(r, base) {
            return err_expr(span);
        }
        let def = &self.g.regs[r];
        let full = def.full_name.clone();
        if f.is_some() || !def.trigger {
            let d = Diag::error(span, format!("`.trigger()` is for trigger registers, and `{}` isn't one", self.reg_name(r, f)));
            let d = if def.writable && f.is_none() { d.note(None, format!("write a value: `{full} = ...;`")) } else { d };
            self.diags.push(d);
            return err_expr(span);
        }
        if !args.is_empty() {
            self.error(span, "`.trigger()` takes no arguments (the value written doesn't matter)");
            return err_expr(span);
        }
        let ty = Type::Int(IntTy::U64);
        let zero = hir::Expr { kind: H::Int(0), ty: ty.clone(), span };
        let acc = self.access(r, None, ty);
        hir::Expr { kind: H::RegWrite(acc, Box::new(zero)), ty: Type::Unit, span }
    }

    /// Warn when one evaluation of these expressions reads a consuming
    /// register more than once: each read has a side effect.
    fn warn_consuming(&mut self, exprs: &[&hir::Expr]) {
        let mut reads = Vec::new();
        for e in exprs {
            consuming_reads(e, self.g, &mut reads);
        }
        reads.sort_by_key(|(_, s)| s.lo);
        let mut warned: Vec<RegId> = Vec::new();
        for (i, (r, span)) in reads.iter().enumerate() {
            if warned.contains(r) {
                continue;
            }
            if let Some((_, second)) = reads[i + 1..].iter().find(|(r2, _)| r2 == r) {
                warned.push(*r);
                // A block's value is counted on its own and with what
                // contains it: warn once.
                if self.warned_at.contains(&(*r, second.lo)) {
                    continue;
                }
                self.warned_at.push((*r, second.lo));
                let name = self.g.regs[*r].full_name.clone();
                self.diags.push(
                    Diag::warning(*second, format!("`{name}` is read twice here, and each read has a side effect (it is `consuming`)"))
                        .note(Some(*span), "the first read")
                        .note(None, format!("read it once into a variable: `let v = {name};`")),
                );
            }
        }
    }
}

// ---- handlers and the main program ---------------------------------------

/// What a function does that matters for handlers: the functions it may
/// call (directly, or as a value: a function named as a value may be
/// called from wherever the value goes), its uses of the heap, and its
/// reads and writes of top-level variables.
struct Facts<'a> {
    calls: Vec<usize>,
    /// Calls (and function values) inside `critical`.
    crit_calls: Vec<usize>,
    /// `wait until` on shared variables (H::WaitShared).
    waits: Vec<Span>,
    /// Writes of INT_MASK.
    mask_writes: Vec<Span>,
    /// How many `critical` blocks enclose the code being walked.
    crit: usize,
    regs: &'a [crate::device::RegDef],
    heap: Vec<(&'static str, Span)>,
    reads: Vec<(usize, Span)>,
    writes: Vec<(usize, Span)>,
    /// The functions named in each top-level variable's initial value:
    /// reading the variable may give one of them, to be called.
    init_refs: &'a [Vec<usize>],
    /// The program's vtables, after monomorphization (milestone Y): a call
    /// through a trait object may run every function its slot holds.
    vtables: &'a [hir::Vtable],
    /// The types (milestone W: `drop` frees per type).
    defs: crate::types::Defs<'a>,
}

/// The functions a call through a trait object of type `t` may run in
/// slot `slot` (milestone Y, plan §36.8.8, YD23): each vtable's of its dyn
/// type (a shim's target for a shim).
fn dyn_targets(vtables: &[hir::Vtable], t: &Type, slot: usize) -> Vec<usize> {
    let Type::DynPtr(dt, _) = t else { return Vec::new() };
    vtables.iter().filter(|v| v.dt == **dt).filter_map(|v| match v.slots.get(slot).copied().flatten() {
        Some(hir::SlotFn::Direct(f) | hir::SlotFn::ByValue(f) | hir::SlotFn::CopyThen(f) | hir::SlotFn::NoRecv(f, _) | hir::SlotFn::OnceRef(f)) => Some(f),
        _ => None,
    }).collect()
}

/// The functions a print of a value of type `t` may run through a vtable
/// (the built review's core MAJOR 2): the `Display` and `Debug` slots of
/// every trait object inside it (YD23's walk through every slot function).
fn print_targets(vtables: &[hir::Vtable], t: &Type, d: &crate::types::Defs) -> Vec<usize> {
    fn go(vtables: &[hir::Vtable], t: &Type, d: &crate::types::Defs, seen: &mut Vec<Type>, out: &mut Vec<usize>) {
        if seen.contains(t) {
            return;
        }
        seen.push(t.clone());
        match t {
            Type::DynPtr(dt, _) => {
                for (k, s) in crate::dynobj::slots(dt, d).iter().enumerate() {
                    if matches!(s.inst.trait_, crate::types::TraitId::Display | crate::types::TraitId::Debug) {
                        out.extend(dyn_targets(vtables, t, k));
                    }
                }
            }
            Type::Struct(id) => d.structs[*id].fields.iter().for_each(|(_, f)| go(vtables, f, d, seen, out)),
            Type::Tagged(id) => d.enums[*id].variants.iter().for_each(|v| v.fields.iter().for_each(|f| go(vtables, f, d, seen, out))),
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, _) | Type::Ptr(e, _) => go(vtables, e, d, seen, out),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if !vtables.is_empty() {
        go(vtables, t, d, &mut Vec::new(), &mut out);
    }
    out
}

/// The top-level variable whose storage a place is part of: `g`, `g.f`,
/// `g[i]` of an array (not through a pointer or slice, which lead
/// elsewhere).
fn global_root(p: &hir::Expr) -> Option<usize> {
    match &p.kind {
        H::Global(id) => Some(*id),
        H::Field(b, _) => global_root(b),
        H::Index(b, _) if matches!(b.ty, Type::Array(..)) => global_root(b),
        _ => None,
    }
}

/// The functions named as values in a constant.
fn func_refs(e: &hir::Expr, out: &mut Vec<usize>) {
    match &e.kind {
        H::FuncRef(f, _) => out.push(*f),
        H::ArrayLit(xs) => xs.iter().for_each(|x| func_refs(x, out)),
        H::ArrayRepeat(x, _) => func_refs(x, out),
        H::StructLit(fs) => fs.iter().for_each(|(_, x)| func_refs(x, out)),
        _ => {}
    }
}

impl Facts<'_> {
    /// A place that is written (assigned, or has its address taken): its
    /// root variable is written; what its index expressions read is read.
    fn place(&mut self, p: &hir::Expr) {
        match &p.kind {
            H::Global(id) => self.writes.push((*id, p.span)),
            H::Field(b, _) if global_root(b).is_some() => self.place(b),
            H::Index(b, i) if global_root(b).is_some() => {
                self.place(b);
                self.expr(i);
            }
            _ => self.expr(p),
        }
    }

    fn block(&mut self, b: &hir::Block) {
        // `critical`, as check.rs desugars it.
        let crit = matches!(b.stmts.first(), Some(hir::Stmt::Let(_, x)) if matches!(x.kind, H::IrqDisable));
        self.crit += crit as usize;
        for s in &b.stmts {
            self.stmt(s);
        }
        if let Some(t) = &b.tail {
            self.expr(t);
        }
        self.crit -= crit as usize;
    }

    fn call(&mut self, f: usize) {
        self.calls.push(f);
        if self.crit > 0 {
            self.crit_calls.push(f);
        }
    }

    /// A call of a trait's method (milestone W): of the `impl`'s function
    /// `Self`'s type reaches, or for a type parameter of every `impl`'s
    /// (the worst case, plan §25.11, WD16).
    fn trait_call(&mut self, f: usize, targs: &[Type]) {
        let Some((t, mi)) = crate::types::trait_method_of(f, &self.defs) else { return };
        let Some(st) = targs.first() else { return };
        let d = self.defs;
        // `Clone.clone` of a `Copy` instance is a copy (core m-3).
        if t == crate::types::TraitId::Clone && !crate::types::has_param(st, &d) && !crate::types::owns(st, &d) {
            return;
        }
        // A call of one of I's traits on a parameter (milestone I, plan
        // §28.9, the review's M2): followed per instance after
        // monomorphization (`handler_lang_calls`), not every `impl`.
        if d.traits.lang.is_lang(t) && targs.iter().any(|x| crate::types::has_param(x, &d)) {
            return;
        }
        let np = d.traits.defs[t.0].params.len();
        let fns: Vec<usize> = if crate::types::has_param(st, &d) {
            d.traits.impls.iter().filter(|im| im.trait_ == t).filter_map(|im| im.methods.get(mi).copied().flatten()).collect()
        } else if np > 0 || d.traits.lang.is_lang(t) {
            // A generic trait (milestone I): the `impl` of the call's
            // arguments.
            let inst = crate::types::TraitInst { trait_: t, args: targs.get(1..1 + np).map(<[Type]>::to_vec).unwrap_or_default(), bindings: Vec::new() };
            crate::gtraits::impl_for_inst(st, &inst, &d).and_then(|(i, _)| d.traits.impls[i].methods.get(mi).copied().flatten()).into_iter().collect()
        } else {
            d.traits.impl_for(t, st, &d).and_then(|im| im.methods.get(mi).copied().flatten()).into_iter().collect()
        };
        for g in fns {
            self.call(g);
        }
    }

    /// An operation of the traits `trs` on a value of type `t` (milestone
    /// W): the program's implementations it may run are called.
    fn user_op(&mut self, trs: &[crate::types::TraitId], t: &Type) {
        for g in crate::types::user_fns(trs, t, &self.defs) {
            self.call(g);
        }
    }

    fn reg_write(&mut self, acc: &hir::RegAccess, span: Span) {
        if self.regs[acc.reg].addr == crate::target::INT_MASK {
            self.mask_writes.push(span);
        }
    }

    fn stmt(&mut self, s: &hir::Stmt) {
        match s {
            hir::Stmt::Let(_, x) | hir::Stmt::Expr(x) => self.expr(x),
            hir::Stmt::Assign(p, v, _) => {
                self.expr(v);
                self.place(p);
            }
            hir::Stmt::CompoundAssign(_, p, v) => {
                self.expr(v);
                self.place(p);
                if let Some(id) = global_root(p) {
                    self.reads.push((id, p.span));
                }
            }
            hir::Stmt::Defer(inner) => self.stmt(inner),
        }
    }

    fn expr(&mut self, e: &hir::Expr) {
        match &e.kind {
            H::Global(id) => {
                self.reads.push((*id, e.span));
                let refs = self.init_refs;
                for &f in &refs[*id] {
                    self.call(f);
                }
            }
            H::Call(f, targs, args, _) => {
                self.call(*f);
                self.trait_call(*f, targs);
                args.iter().for_each(|a| self.expr(a));
            }
            H::FuncRef(f, targs) => {
                self.call(*f);
                self.trait_call(*f, targs);
            }
            // An operation that may run the program's code (milestone W):
            // a call of those `impl`s' functions.
            H::Equal(_, a, b) => {
                self.user_op(&[crate::types::TraitId::PartialEq], &a.ty);
                self.expr(a);
                self.expr(b);
            }
            H::Order(_, a, b) | H::Cmp(false, a, b) => {
                self.user_op(&[crate::types::TraitId::PartialOrd], &a.ty);
                self.expr(a);
                self.expr(b);
            }
            // A total comparison runs the parts' `cmp`s (milestone W's
            // review, core M-3).
            H::Cmp(true, a, b) => {
                self.user_op(&[crate::types::TraitId::Ord], &a.ty);
                self.expr(a);
                self.expr(b);
            }
            H::WaitShared(x) => {
                self.waits.push(e.span);
                self.expr(x);
            }
            H::WaitPoll(x) => self.expr(x),
            H::RegWrite(acc, x) | H::RegCompound(_, acc, x) => {
                self.reg_write(acc, e.span);
                self.expr(x);
            }
            H::Alloc(n) => {
                self.heap.push(("`alloc`", e.span));
                n.iter().for_each(|x| self.expr(x));
            }
            // `box e` (milestone Y): heap use, as `alloc`.
            H::BoxNew(x) => {
                self.heap.push(("`box`", e.span));
                self.expr(x);
            }
            H::Unsize(x) => self.expr(x),
            // A call through a trait object: its slot functions are walked
            // per instance after monomorphization (plan §36.8.8), as a call
            // through a bound is.
            H::DynCall(_, slot, args, _) => {
                for f in dyn_targets(self.vtables, &args[0].ty, *slot) {
                    self.call(f);
                }
                args.iter().for_each(|a| self.expr(a));
            }
            H::Free(x) => {
                self.heap.push(("`free`", e.span));
                self.expr(x);
            }
            // `drop(x)` (milestone W) frees when the type owns memory; of a
            // type parameter, per instance (plan §25.11, W2c). A `Drop`
            // alone frees nothing (the review's m-4): its `drop`'s body is
            // followed as the program's code.
            H::Forget(x) | H::Temp(x, _) | H::MoveOut(x) => self.expr(x),
            H::Drop(x) => {
                if crate::types::owns_heap(&x.ty, &self.defs) && !crate::types::has_param(&x.ty, &self.defs) {
                    self.heap.push(("`drop`", e.span));
                }
                self.user_op(&[crate::types::TraitId::Drop], &x.ty);
                self.expr(x);
            }
            H::Reserve(p, n) => {
                self.heap.push(("`reserve`", e.span));
                self.expr(p);
                self.expr(n);
            }
            H::Append(p, args) => {
                self.heap.push(("`append`", e.span));
                self.expr(p);
                for a in args {
                    self.user_op(&[crate::types::TraitId::Debug, crate::types::TraitId::Display], &a.ty);
                    self.expr(a);
                }
            }
            // A pointer to (or a slice of) a variable's storage may be
            // written through.
            H::AddrOf(p) => self.place(p),
            H::Slice(b, lo, hi, _) => {
                if global_root(b).is_some() && matches!(b.ty, Type::Array(..)) {
                    self.place(b);
                } else {
                    self.expr(b);
                }
                [lo, hi].into_iter().flatten().for_each(|x| self.expr(x));
            }
            H::Int(_) | H::Float(_) | H::Bool(_) | H::Str(_) | H::Local(_) | H::Null | H::EmptyGrowable | H::IrqDisable | H::Continue(..) | H::LayoutOf(..) | H::AssocConst(..) => {}
            H::Break(_, x, _) => x.iter().for_each(|x| self.expr(x)),
            H::RegRead(_) => {}
            H::Deref(x)
            | H::Panic(x)
            | H::ArrayRepeat(x, _)
            | H::Unary(_, x)
            | H::Cast(x)
            | H::Field(x, _)
            | H::Len(x)
            | H::Cap(x)
            | H::Retype(x)
            | H::Take(x)
            | H::IrqRestore(x) => self.expr(x),
            H::Swap(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            H::Atomic(_, p, args, _) => {
                self.expr(p);
                args.iter().for_each(|a| self.expr(a));
            }
            H::Clone(x) => {
                self.heap.push(("`clone`", e.span));
                self.user_op(&[crate::types::TraitId::Clone], &x.ty);
                self.expr(x);
            }
            H::StructLit(fs) => fs.iter().for_each(|(_, x)| self.expr(x)),
            H::Print(xs, to) => {
                if *to == hir::PrintTo::Format {
                    self.heap.push(("`format`", e.span));
                }
                for x in xs {
                    self.user_op(&[crate::types::TraitId::Debug, crate::types::TraitId::Display], &x.ty);
                    for f in print_targets(self.vtables, &x.ty, &self.defs) {
                        self.call(f);
                    }
                    self.expr(x);
                }
            }
            H::ArrayLit(xs) | H::Variant(_, _, xs) | H::FloatOp(_, xs) => xs.iter().for_each(|x| self.expr(x)),
            H::Binary(_, l, r) | H::Index(l, r) => {
                self.expr(l);
                self.expr(r);
            }
            H::CallIndirect(f, args) => {
                self.expr(f);
                args.iter().for_each(|a| self.expr(a));
            }
            H::If(c, t, els) => {
                self.expr(c);
                self.block(t);
                els.iter().for_each(|x| self.expr(x));
            }
            H::While(c, b) => {
                self.expr(c);
                self.block(b);
            }
            H::Loop(b) | H::Block(b) => self.block(b),
            H::ForRange(_, lo, hi, _, b) => {
                self.expr(lo);
                self.expr(hi);
                self.block(b);
            }
            H::ForEach(_, seq, b) | H::ForEachRef(_, seq, b, _) => {
                self.expr(seq);
                self.block(b);
            }
            H::Match(x, arms) => {
                self.expr(x);
                for a in arms {
                    a.guard.iter().for_each(|g| self.expr(g));
                    self.expr(&a.body);
                }
            }
            H::Return(x, _) => x.iter().for_each(|x| self.expr(x)),
            H::RegWait(w) => {
                w.old.iter().for_each(|x| self.expr(x));
                if let Some((t, _, b)) = &w.within {
                    self.expr(t);
                    self.block(b);
                }
            }
        }
    }
}

/// The functions reachable from `root` (itself included).
fn reachable(facts: &[Facts], root: usize) -> Vec<bool> {
    let mut seen = vec![false; facts.len()];
    let mut todo = vec![root];
    while let Some(f) = todo.pop() {
        if !std::mem::replace(&mut seen[f], true) {
            todo.extend(facts[f].calls.iter().copied());
        }
    }
    seen
}

/// The rules for code that runs in an interrupt or `every` handler,
/// including every function it may call:
/// - no heap (`alloc`, `free`, `append`): an interrupt may come while the
///   main program is inside malloc, and under Linux a signal handler may
///   not call it;
/// - a top-level `var` that the handler and the main program both use,
///   one of them writing it, must be `shared`: otherwise the compiler may
///   keep it in a register on either side, and neither sees the other's
///   writes.
fn contexts(funcs: &[hir::Func], globals: &[hir::Global], g: &Globals, roots: &[usize], handlers: &[(hir::Handler, Span, String)], diags: &mut Diags) {
    let init_refs: Vec<Vec<usize>> = globals
        .iter()
        .map(|gl| {
            let mut v = Vec::new();
            func_refs(&gl.init, &mut v);
            v
        })
        .collect();
    let facts: Vec<Facts> = funcs
        .iter()
        .map(|f| {
            let mut x = Facts {
                calls: Vec::new(),
                crit_calls: Vec::new(),
                waits: Vec::new(),
                mask_writes: Vec::new(),
                crit: 0,
                regs: &g.regs,
                heap: Vec::new(),
                reads: Vec::new(),
                writes: Vec::new(),
                init_refs: &init_refs,
                vtables: &[],
                defs: g.defs(),
            };
            x.block(&f.body);
            x
        })
        .collect();
    // C can call back into Kl through any `export fn` while a C function
    // runs, so a call of an `extern fn` may reach every export (the
    // assumption loans.rs `across_call` makes too): the handler rules then
    // cover export bodies that C reaches.
    let exports: Vec<usize> = (0..funcs.len()).filter(|&f| matches!(funcs[f].abi, ast::FnAbi::Export(_))).collect();
    let mut facts = facts;
    let via_c = |f: usize| if exports.contains(&f) { " (perhaps through C, which may call any `export fn` while it runs)" } else { "" };
    // A trait `impl`'s method by the name users see, `Square.area` (not its
    // key, `impl#N::area`: milestone W's review, core m-6); others as before.
    let fname = |f: usize| match g.funcs.get(f) {
        Some(sig) if sig.trait_fn.is_some() => crate::ide::fn_shown(g, sig),
        // A closure's body (milestone J): the closure, as messages show it.
        _ if funcs[f].name.contains("{closure#") => g.structs.iter().find_map(|s| s.closure.as_ref().filter(|c| c.body == f).map(|c| c.shown.clone())).unwrap_or_else(|| funcs[f].name.clone()),
        _ => funcs[f].name.clone(),
    };
    for fx in facts.iter_mut() {
        if fx.calls.iter().any(|&c| funcs[c].is_extern()) {
            fx.calls.extend(exports.iter().copied());
        }
        if fx.crit_calls.iter().any(|&c| funcs[c].is_extern()) {
            fx.crit_calls.extend(exports.iter().copied());
        }
    }
    // The main program: `main`, and the tests (milestone P).
    let mut in_main = vec![false; facts.len()];
    for &r in roots {
        for (f, seen) in reachable(&facts, r).into_iter().enumerate() {
            in_main[f] |= seen;
        }
    }
    let mut reported: Vec<u32> = Vec::new();
    // A `wait until` on shared variables that runs where interrupts are
    // off never ends. Those written inside `critical` or a handler were
    // reported while checking; these are reached through calls.
    let mut waits_reported: Vec<u32> = Vec::new();
    let mut deadlock = |f: usize, why: String, at: Option<Span>, diags: &mut Diags| {
        for span in &facts[f].waits {
            if waits_reported.contains(&span.lo) {
                continue;
            }
            waits_reported.push(span.lo);
            let d = Diag::error(*span, format!("this `wait until` can never end: it waits for a `shared` variable, but {why}"))
                .note(None, "only an interrupt handler (or `every`) can change the variable, and none can run there");
            diags.push(match at {
                Some(a) => d.note(Some(a), format!("`{}` is called here{}", fname(f), via_c(f))),
                None => d,
            });
        }
    };
    if handlers.is_empty() {
        for (f, _) in in_main.iter().enumerate().filter(|(_, r)| **r) {
            deadlock(f, "the program has no interrupt handler or `every` to change it".into(), None, diags);
        }
    }
    for (h, hspan, what) in handlers {
        let in_h = reachable(&facts, h.func);
        for (f, _) in in_h.iter().enumerate().filter(|(f, r)| **r && *f != h.func) {
            deadlock(f, format!("it is called from {what}, which runs with interrupts off"), Some(*hspan), diags);
        }
        for (f, _) in in_h.iter().enumerate().filter(|(_, r)| **r) {
            for span in &facts[f].mask_writes {
                diags.push(
                    Diag::error(*span, format!("{what} (or code it calls) can't change INT_MASK"))
                        .note(None, "`iret` restores the mask the interrupt found, so the write would be undone")
                        .note(None, "mask the source from the main program, or turn the interrupt off at its device"),
                );
            }
        }
    }
    for fx in &facts {
        for &callee in &fx.crit_calls {
            let r = reachable(&facts, callee);
            for (k, _) in r.iter().enumerate().filter(|(_, r)| **r) {
                deadlock(k, "it is called inside `critical`, where interrupts are off".into(), None, diags);
            }
        }
    }
    for (h, hspan, what) in handlers {
        let in_h = reachable(&facts, h.func);
        let why = match h.kind {
            hir::HandlerKind::Every(_) => "under Linux it runs in a signal handler, where malloc isn't safe; on bare metal it interrupts the program, which may be inside malloc",
            hir::HandlerKind::Interrupt(_) => "it may interrupt the program inside malloc",
        };
        // (Who first calls each function from the handler: a heap use in
        // klc's library, E's `partition`, `unzip`, `extend`, is reported at
        // the handler with the calls to it, as a trait's per-instance one
        // is: the E tools review's m2.)
        let mut parent: Vec<Option<usize>> = vec![None; facts.len()];
        {
            let mut seen = vec![false; facts.len()];
            let mut todo = std::collections::VecDeque::from([h.func]);
            seen[h.func] = true;
            while let Some(c) = todo.pop_front() {
                for &k in &facts[c].calls {
                    if !seen[k] {
                        seen[k] = true;
                        parent[k] = Some(c);
                        todo.push_back(k);
                    }
                }
            }
        }
        let in_lib = |f: usize| g.mods.list.get(g.mods.at(funcs[f].span.lo)).is_some_and(|m| m.builtin);
        let mut lib_told: Vec<usize> = Vec::new();
        for (f, _) in in_h.iter().enumerate().filter(|(_, r)| **r) {
            for (op, span) in &facts[f].heap {
                if reported.contains(&span.lo) {
                    continue;
                }
                reported.push(span.lo);
                if f != h.func && in_lib(f) && parent[f].is_some() {
                    if lib_told.contains(&f) {
                        continue;
                    }
                    lib_told.push(f);
                    let shown = |k: usize| crate::jlib::shown_j(&crate::modules::shown_key(&fname(k)));
                    let mut d = Diag::error(*hspan, format!("{what} reaches {op} (the heap) in `{}`, klc's library", shown(f))).note(Some(*span), "it is here");
                    let mut k = f;
                    while let Some(c) = parent[k] {
                        let by = if c == h.func { what.to_string() } else { format!("`{}`", shown(c)) };
                        d = d.note(None, format!("`{}` is called from {by}", shown(k)));
                        k = c;
                    }
                    diags.push(d.note(None, format!("the heap isn't safe there: {why}")));
                    continue;
                }
                let d = Diag::error(*span, format!("{op} can't be used in an interrupt or `every` handler, or in code it calls"))
                    .note(None, format!("the heap isn't safe there: {why}"));
                let d = if f == h.func { d } else { d.note(Some(*hspan), format!("`{}` is called from {what}{}", fname(f), via_c(f))) };
                diags.push(d);
            }
        }
        for (k, gl) in globals.iter().enumerate() {
            // A C global's every use is `unsafe` (milestone Q2): the
            // program has promised to keep it consistent, as it can't be
            // `shared`.
            if !gl.mutable || gl.shared || gl.extern_ {
                continue;
            }
            // The first access (a write if `write`) to `k` among the functions `reach` marks.
            let first = |write: bool, reach: &[bool]| {
                reach
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| **r)
                    .flat_map(|(f, _)| if write { &facts[f].writes } else { &facts[f].reads }.iter().filter(|(id, _)| *id == k).map(|(_, s)| *s))
                    .min_by_key(|s| s.lo)
            };
            let (hr, hw) = (first(false, &in_h), first(true, &in_h));
            let (mr, mw) = (first(false, &in_main), first(true, &in_main));
            let clash = match (hr.or(hw), hw, mr.or(mw), mw) {
                (Some(h_any), _, _, Some(m_w)) => Some((hw.unwrap_or(h_any), m_w, "written")),
                (_, Some(h_w), Some(m_any), None) => Some((h_w, m_any, "used")),
                _ => None,
            };
            if let Some((at, other, how)) = clash {
                let name = g.mods.written(&gl.name, at.lo);
                let decl = gl.name.split_once('.').map_or(gl.name.as_str(), |(_, n)| n);
                let mut d = Diag::error(at, format!("`{name}` is used by {what} and {how} by the main program, so it must be `shared`"))
                    .note(Some(other), format!("the main program's {}", if how == "written" { "write" } else { "use" }))
                    .note(Some(g.globals[k].span), format!("declare it `shared var {decl}`, so that every access reads or writes memory"));
                // The quick fix adds `shared` (milestone L), if the type
                // can be shared.
                if g.globals[k].ty.as_ref().is_some_and(shareable)
                    && let Some(v) = g.word_before(g.globals[k].span.lo, "var")
                {
                    d = d.fix(format!("declare `{decl}` `shared var`"), vec![(Span { lo: v.lo, hi: v.lo }, "shared ".to_string())]);
                }
                diags.push(d);
            }
        }
    }
}

/// Can `.into_iter()` take the owner `e` evaluates to (the verification
/// of I-b's tools fixes, MINOR 2): a local, a field of one (not through a
/// view), or a value made there (a call's, a block's); not a place reached
/// through a view or `*p`, an element, or a top-level variable, which the
/// move checker refuses.
pub fn movable_owner(e: &hir::Expr) -> bool {
    match &e.kind {
        H::Local(_) => true,
        H::Field(b, _) => !matches!(b.ty, Type::Ptr(..)) && movable_owner(b),
        H::Deref(_) | H::Index(..) | H::Global(_) => false,
        _ => true,
    }
}

/// Is `&p` (of type `t`) one of milestone LT1+'s F8 forms (plan §38.35 F8,
/// LD516): a place of a local (through fields of tuples and view structs,
/// or through a view) holding a `str` or only read-only views; not static
/// storage (a global, a plain struct's field, an owner's element), whose
/// `&` main already takes, nor through a raw pointer.
fn f8_form(p: &hir::Expr, t: &Type, d: &crate::types::Defs) -> bool {
    fn place_ok(x: &hir::Expr, d: &crate::types::Defs, top: bool) -> bool {
        match &crate::borrow::strip(x).kind {
            H::Local(_) => true,
            // (Through a view: its target, a view struct's or an F8 view's.)
            H::Deref(b) => matches!(b.ty, Type::Ptr(_, View::Mut | View::Const)),
            H::Field(b, _) => (crate::types::tuple_like(&b.ty, d) || crate::types::view_struct(&b.ty, d)) && place_ok(b, d, false),
            _ => top && false,
        }
    }
    let mut dd = crate::types::Defs { ..*d };
    dd.f8 = true;
    crate::types::f8_pointee(t, &dd) && !matches!(crate::borrow::strip(p).kind, H::Deref(_)) && place_ok(p, d, true) && !is_static_place(p, d)
}

/// A place main reads as static storage (milestone LT1+, LD542): a plain
/// struct's field (not a view struct's or a tuple's), at any depth.
fn is_static_place(p: &hir::Expr, d: &crate::types::Defs) -> bool {
    match &crate::borrow::strip(p).kind {
        H::Field(b, _) => (!crate::types::tuple_like(&b.ty, d) && !crate::types::view_struct(&b.ty, d)) || is_static_place(b, d),
        _ => false,
    }
}

/// T2's line (milestone LT1+, plan §38.35): the hover on a read-only F8 view.
pub const F8_HOVER_RO: &str = "a read-only view of a value that holds views (plan §38.35, F8): klc follows the views it holds as the value's own, so what they view stays in use while this view is";

/// T2's line on a writable F8 view.
pub const F8_HOVER: &str = "a view of a value that holds views (plan §38.35, F8): klc follows the views it holds as the value's own, so what they view stays in use while this view is, and a store through it is a setter's store";

/// Is `q`'s value an F8 view in function `id` with F8 locals `locals`
/// (milestone LT1+, own.rs's F9; the walk's fail-closed reading, LT1p-c7)?
pub fn f8_value(prog: &hir::Program, id: usize, locals: &std::collections::BTreeSet<usize>, q: &hir::Expr) -> bool {
    f8walk::f8_value(prog, id, locals, q)
}

/// Is parameter `k` of function `g` at an F8 position (milestone LT1+,
/// borrow.rs's held set for it)?
pub fn f8_param(prog: &hir::Program, g: usize, k: usize) -> bool {
    f8walk::param_f8(prog, g, k).is_some()
}

/// Is function `g`'s result at an F8 position (LT1p-c11, borrow.rs's held
/// set for a call's result)?
pub fn f8_result(prog: &hir::Program, g: usize) -> bool {
    f8walk::ret_f8(prog, g).is_some()
}
