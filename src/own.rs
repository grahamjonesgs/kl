//! Ownership checks on the typed tree (KL_LANGUAGE_PLAN.md, milestone D).
//!
//! - Static strings: a `str` stored anywhere but a local variable (a
//!   field, an element, a global, the target of a `*str`) must be static:
//!   a literal, a constant, or a str read from another such place, so it
//!   can never outlive the bytes it views.

use crate::diag::{Diag, Diags, Span};
use crate::hir::{self, ExprKind as H, Func, Program, Stmt};
use crate::types::Type;

pub fn check(prog: &Program, diags: &mut Diags) {
    HOLDERS.with(|h| h.borrow_mut().clear());
    // A C function (`extern fn`) has no body to check.
    for (id, f) in prog.funcs.iter().enumerate().filter(|(_, f)| !f.bodiless()) {
        let n0 = diags.list.len();
        StaticStrs::new(prog, f, id).run(diags);
        // (Hidden, self-hosting SH5a0.)
        crate::dump_hir::sh5::own_diags(id, &diags.list[n0..]);
    }
}

/// `check` of the functions `ids` only, as concrete code (milestone LT2u,
/// G2c: the instances given a plain view).
pub fn check_funcs(prog: &Program, ids: &[usize], diags: &mut Diags) {
    for &id in ids {
        let n0 = diags.list.len();
        StaticStrs::new(prog, &prog.funcs[id], id).run(diags);
        crate::dump_hir::sh5::own_diags(id, &diags.list[n0..]);
    }
}

/// What own.rs judges of a function's str holders (milestone LT2x, plan
/// §38.36.2, X4, LD557, LD587): its `[dyn]str`/`[N]str` locals that may
/// hold a str that isn't static; the spans of the holder-typed expressions
/// it judges so (a dynamic local, a `collect`, a literal); and the spans of
/// the strs stored into a holder local that aren't static (borrow.rs's W4
/// joins only those).
#[derive(Default, Debug)]
pub struct HolderInfo {
    pub dynamic: Vec<usize>,
    pub dyn_exprs: std::collections::HashSet<(u32, u32)>,
    pub nonstatic: std::collections::HashSet<(u32, u32)>,
}

/// Forget every kept judgement (borrow.rs, once it has taken what it
/// needs: none outlives the pass it was made for, the built review's NIT 9).
pub fn forget_holders() {
    HOLDERS.with(|h| h.borrow_mut().clear());
}

thread_local! {
    /// What `run` worked out of each function's str holders, by the
    /// function's address, for borrow.rs, which runs next on the same
    /// program (milestone LT2x: no second fixpoint).
    static HOLDERS: std::cell::RefCell<std::collections::HashMap<usize, HolderInfo>> = Default::default();
}

/// own.rs's judgement of function `id`'s str holders (borrow.rs asks it,
/// milestone LT2x).
pub fn holder_info(prog: &Program, f: &Func, id: &dyn Fn() -> usize, recheck: bool) -> HolderInfo {
    if let Some(i) = HOLDERS.with(|h| h.borrow_mut().remove(&(f as *const Func as usize))) {
        return i;
    }
    let info = HolderInfo::default();
    // (Only a function with a str holder: most have none.)
    if !f.locals.iter().any(|l| crate::types::str_holder(&l.ty)) {
        let mut any = false;
        walk_block(&f.body, &mut |e| any |= crate::types::str_holder(&e.ty), &mut |_| {});
        if !any {
            return info;
        }
    }
    let mut me = StaticStrs::with_mode(prog, f, id(), recheck);
    me.fixpoint();
    me.info()
}

/// `check` of the functions `ids` only (milestone U: the instances), for
/// mono.rs's debug recheck (milestone LT3b, G, LD472): a `str` that klc's
/// owning iterators give (`IntoIter<str>`'s and `BoxIter<str>`'s `next`
/// and `next_back`) is static, an element of the `[dyn]str` or `box
/// []str` the program gave by value (E3′). Release builds never run it.
pub fn recheck_funcs(prog: &Program, ids: &[usize], diags: &mut Diags) {
    // (No entry of the whole program's check stays: mono.rs has made new
    // functions since, at new addresses.)
    HOLDERS.with(|h| h.borrow_mut().clear());
    for &id in ids {
        StaticStrs::with_mode(prog, &prog.funcs[id], id, true).run(diags);
    }
}

/// Is function `f` (an instance) `next` or `next_back` of klc's owning
/// iterators (milestone LT3b, G)?
fn owning_iter_next(prog: &Program, f: usize) -> bool {
    let fd = &prog.funcs[f];
    // (By its name and its receiver's type: an `impl`'s functions are
    // keyed `impl#N::next`.)
    if !(fd.name.ends_with("::next") || fd.name.ends_with("::next_back")) {
        return false;
    }
    let Some(recv) = fd.params.first().and_then(|&p| fd.locals.get(p)) else { return false };
    let d = prog.defs();
    let target = match &recv.ty {
        Type::Ptr(x, _) => (**x).clone(),
        t => t.clone(),
    };
    crate::types::template_name(&target, &d).is_some_and(|n| n == "$iter.IntoIter" || n == "$iter.BoxIter")
}

// ---- static strings --------------------------------------------------------

/// The static-string rule for one function. A `str` local is static when
/// every value it is given is (worked out for the whole function at once,
/// not per program point); a parameter never is.
struct StaticStrs<'a> {
    prog: &'a Program,
    f: &'a Func,
    /// For each local: may it hold a str that isn't static?
    dynamic: Vec<bool>,
    /// For each str local: may it hold text made from raw memory
    /// (milestone LT2x, LD587, the built review's MAJOR 4)?
    raws: Vec<bool>,
    /// Why, for those that may (the first value found that isn't static).
    whys: Vec<Option<String>>,
    /// Locals a `match` binds to the whole value it matches (milestone Q:
    /// a str can be matched), with that value: as a `let`.
    whole: Vec<(usize, &'a hir::Expr)>,
    /// Its R9 parameters, if it is an admitted closure's body (milestone
    /// LT2, LD232): a str read through one is never static.
    r9: &'a [usize],
    /// mono.rs's debug recheck (milestone LT3b, G): `recheck_funcs`.
    recheck: bool,
    /// Milestone LT1+ (plan §38.35 F9, LD519, LD543): this function's F8
    /// locals and parameters (check/f8walk.rs).
    f8: std::collections::BTreeSet<usize>,
    /// The function's id (`Program::f8_fn`, F9's fail-closed reading).
    id: usize,
}

/// Why a str value isn't static, for messages: what it views, and where
/// that is declared.
struct Why {
    what: String,
    at: Option<Span>,
}

impl<'a> StaticStrs<'a> {
    fn new(prog: &'a Program, f: &'a Func, id: usize) -> Self {
        Self::with_mode(prog, f, id, false)
    }

    /// `recheck`: mono.rs's debug recheck (milestone LT3b, G).
    fn with_mode(prog: &'a Program, f: &'a Func, id: usize, recheck: bool) -> Self {
        // (A `str<'static>` parameter is static, milestone LT1, LD32: its
        // callers give it only static text, LD31.)
        let regions = prog.regions_of(f);
        let dynamic = f.locals.iter().enumerate().map(|(id, l)| l.param && l.ty == Type::Str && !regions.zip(f.params.iter().position(|&p| p == id)).is_some_and(|(r, k)| r.all_static(k, false))).collect();
        // (Keyed by the template, LT1p-c7, M4: an instance's locals are its
        // template's, and mono's debug recheck judges the instance.)
        let f8 = prog.f8_locals.get(&f.inst.as_ref().map_or(id, |(t, _)| *t)).cloned().unwrap_or_default();
        let mut me = StaticStrs { prog, f, dynamic, raws: vec![false; f.locals.len()], whys: vec![None; f.locals.len()], whole: Vec::new(), r9: prog.admitted.r9(id), recheck, f8, id };
        // (Milestone LT1+, F9: a `str` local whose address an F8 form takes
        // isn't static: what is stored through the view isn't checked here,
        // LD543.)
        if prog.f8 {
            walk_block(
                &f.body,
                &mut |e| {
                    if let H::AddrOf(x) = &e.kind
                        && prog.f8_forms.contains(&(e.span.lo, e.span.hi))
                        && let H::Local(id) = crate::borrow::strip(x).kind
                        && f.locals[id].ty == Type::Str
                    {
                        me.dynamic[id] = true;
                        me.whys[id] = Some(format!("what is stored through `&{}`", f.locals[id].name));
                    }
                },
                &mut |_| {},
            );
        }
        // A str bound by a `match` (at any depth, milestone Q) is static
        // only when it was read from storage: a str field of a struct or
        // of the program's enum. Through an `Option`, `Result` or tuple (a
        // local value, not storage: the str it holds may be any, a
        // parameter's or a String's), or a String's text bound as a str
        // (through a view), it isn't. One bound to the whole value is as a
        // `let` of it.
        walk_block(
            &f.body,
            &mut |e| {
                if let H::Match(s, arms) = &e.kind {
                    // (The debug recheck: what klc's owning iterators give
                    // is static, LT3b's G.)
                    if recheck && matches!(&s.kind, H::Call(g, ..) if owning_iter_next(prog, *g)) {
                        return;
                    }
                    for a in arms {
                        for p in &a.pats {
                            let mut out = Vec::new();
                            str_binds(prog, p, &s.ty, None, &mut out);
                            for (id, why) in out {
                                if f.locals[id].ty != Type::Str {
                                    continue;
                                }
                                match why {
                                    Some(Some(w)) => {
                                        me.dynamic[id] = true;
                                        me.whys[id] = Some(w);
                                    }
                                    Some(None) => {}
                                    None => me.whole.push((id, &**s)),
                                }
                            }
                        }
                    }
                }
            },
            &mut |_| {},
        );
        me
    }

    /// The strs stored into a str holder local (milestone LT2x, X4, LD586):
    /// exactly `append(&h, s..)` and `push`/`insert` (`insert`'s `vec$`
    /// whose `let` is `&h`), `h[i] = s`, and the elements of an array
    /// literal or repeat that a `let` or an assignment gives `h`. Each with
    /// the holder local. A store through any other view keeps main's error.
    fn holder_stores(&self) -> Vec<(usize, &'a hir::Expr)> {
        let f = self.f;
        let holder = |id: usize| crate::types::str_holder(&f.locals[id].ty);
        let mut vecs: Vec<(usize, usize)> = Vec::new();
        walk_block(&f.body, &mut |_| {}, &mut |s| {
            if let Stmt::Let(v, x) = s
                && f.locals[*v].name == "vec$"
                && let H::AddrOf(t) = &crate::borrow::strip(x).kind
                && let H::Local(h) = crate::borrow::strip(t).kind
                && holder(h)
            {
                vecs.push((*v, h));
            }
        });
        let out = std::cell::RefCell::new(Vec::new());
        walk_block(&f.body, &mut |e| {
            if let H::Append(p, xs) = &e.kind {
                let h = match &crate::borrow::strip(p).kind {
                    H::AddrOf(t) => match crate::borrow::strip(t).kind {
                        H::Local(h) if holder(h) => Some(h),
                        _ => None,
                    },
                    H::Local(v) => vecs.iter().find(|x| x.0 == *v).map(|x| x.1),
                    _ => None,
                };
                if let Some(h) = h {
                    out.borrow_mut().extend(xs.iter().filter(|x| x.ty == Type::Str).map(|x| (h, x)));
                }
            }
        }, &mut |s| {
            let (h, x) = match s {
                Stmt::Let(h, x) if holder(*h) => (*h, x),
                Stmt::Assign(p, x, _) => match &p.kind {
                    H::Local(h) if holder(*h) => (*h, x),
                    H::Index(b, _) if x.ty == Type::Str => {
                        if let H::Local(h) = crate::borrow::strip(b).kind
                            && holder(h)
                        {
                            out.borrow_mut().push((h, x));
                        }
                        return;
                    }
                    _ => return,
                },
                _ => return,
            };
            match &x.kind {
                H::ArrayLit(xs) => out.borrow_mut().extend(xs.iter().filter(|x| x.ty == Type::Str).map(|x| (h, x))),
                H::ArrayRepeat(y, _) if y.ty == Type::Str => out.borrow_mut().push((h, &**y)),
                _ => {}
            }
        });
        out.into_inner()
    }

    /// Is the str `e` text made from raw memory, or read through a raw
    /// pointer or a raw slice (milestone LT2x, LD587, the built review's
    /// MAJOR 4: by the expression, not by `why`'s text)? It never enters a
    /// holder: borrow.rs gives what is reached through raw memory no loan.
    fn raw_of(&self, e: &hir::Expr) -> bool {
        match &e.kind {
            H::Local(id) => self.raws.get(*id).copied().unwrap_or(false),
            H::Retype(x) => matches!(x.ty, Type::Slice(_, crate::types::View::Raw) | Type::Ptr(_, crate::types::View::Raw)) || self.raw_of(x),
            H::Deref(x) => matches!(x.ty, Type::Ptr(_, crate::types::View::Raw)) || self.raw_of(x),
            H::Index(b, _) | H::Slice(b, ..) => matches!(b.ty, Type::Slice(_, crate::types::View::Raw) | Type::Ptr(_, crate::types::View::Raw)) || self.raw_of(b),
            H::Field(b, _) | H::Temp(b, _) | H::MoveOut(b) | H::Unsize(b) => self.raw_of(b),
            H::Block(b) => b.tail.as_ref().is_some_and(|t| self.raw_of(t)),
            H::If(_, t, els) => t.tail.as_ref().is_some_and(|x| self.raw_of(x)) || els.as_ref().is_some_and(|x| self.raw_of(x)),
            H::Match(_, arms) => arms.iter().any(|a| self.raw_of(&a.body)),
            _ => false,
        }
    }

    /// None if the str holder value `e` (`[dyn]str`, `[N]str`) holds only
    /// static strs; else what one may view (milestone LT2x, X4).
    fn why_holder(&self, e: &hir::Expr) -> Option<Why> {
        match &e.kind {
            H::Local(id) if self.dynamic[*id] => {
                let l = &self.f.locals[*id];
                Some(Why { what: format!("what `{}` holds", l.name), at: Some(l.span) })
            }
            H::Call(_, _, _, c) | H::DynCall(_, _, _, c) if self.prog.admitted.call(*c) => self.why(e).or(Some(Why { what: "what klc's library collects".into(), at: None })),
            H::ArrayLit(xs) => xs.iter().find_map(|x| self.why(x)),
            H::ArrayRepeat(x, _) => self.why(x),
            H::Block(b) => b.tail.as_ref().and_then(|t| self.why_holder(t)),
            H::If(_, t, els) => t.tail.as_ref().and_then(|x| self.why_holder(x)).or_else(|| els.as_ref().and_then(|x| self.why_holder(x))),
            H::Match(_, arms) => arms.iter().find_map(|a| self.why_holder(&a.body)),
            _ => None,
        }
    }

    /// The locals given a value that isn't static, until nothing changes.
    /// Has the function a str holder, a local or an expression (milestone
    /// LT2x)? Most have none, and skip X4's walks.
    fn has_holders(&self) -> bool {
        if self.f.locals.iter().any(|l| crate::types::str_holder(&l.ty)) {
            return true;
        }
        let mut any = false;
        walk_block(&self.f.body, &mut |e| any |= crate::types::str_holder(&e.ty), &mut |_| {});
        any
    }

    /// The holders' judgement once `fixpoint` has run (milestone LT2x).
    fn info(&self) -> HolderInfo {
        let f = self.f;
        let mut info = HolderInfo { dynamic: (0..f.locals.len()).filter(|&i| self.dynamic[i] && crate::types::str_holder(&f.locals[i].ty)).collect(), ..Default::default() };
        walk_block(&f.body, &mut |e| {
            if crate::types::str_holder(&e.ty) && self.why_holder(e).is_some() {
                info.dyn_exprs.insert((e.span.lo, e.span.hi));
            }
        }, &mut |_| {});
        for (_, x) in self.holder_stores() {
            if self.why(x).is_some() {
                info.nonstatic.insert((x.span.lo, x.span.hi));
            }
        }
        info
    }

    fn fixpoint(&mut self) {
        let holders = self.has_holders();
        let stores = if holders { self.holder_stores() } else { Vec::new() };
        let holder = |f: &Func, id: usize| crate::types::str_holder(&f.locals[id].ty);
        loop {
            let mut sets: Vec<(usize, &hir::Expr)> = self.whole.clone();
            walk_block(&self.f.body, &mut |_| {}, &mut |s| {
                if let Stmt::Let(id, x) = s {
                    sets.push((*id, x));
                }
                if let Stmt::Assign(p, x, _) = s
                    && let H::Local(id) = p.kind
                {
                    sets.push((id, x));
                }
            });
            let mut loops: Vec<(usize, &hir::Expr)> = Vec::new();
            if holders {
                walk_block(&self.f.body, &mut |e| {
                    if let H::ForEach(w, seq, _) = &e.kind
                        && crate::types::str_holder(&seq.ty)
                    {
                        loops.push((*w, seq));
                    }
                }, &mut |_| {});
            }
            let mut changed = false;
            for (id, x) in sets {
                if self.f.locals[id].ty == Type::Str && !self.raws[id] && self.raw_of(x) {
                    self.raws[id] = true;
                    changed = true;
                }
                if self.f.locals[id].ty == Type::Str
                    && !self.dynamic[id]
                    && let Some(w) = self.why(x)
                {
                    self.dynamic[id] = true;
                    // The text it views, not the locals it came through.
                    let base = w.what.split(" (through").next().unwrap_or(&w.what).to_string();
                    self.whys[id] = Some(base);
                    changed = true;
                }
                // (Milestone LT2x, X4: a holder local given a dynamic holder.)
                if holder(self.f, id)
                    && !self.dynamic[id]
                    && let Some(w) = self.why_holder(x)
                {
                    self.dynamic[id] = true;
                    self.whys[id] = Some(w.what);
                    changed = true;
                }
            }
            // (Milestone LT2x, X4: a non-static str stored into a holder local
            // makes it dynamic; text made from raw memory keeps the error.)
            for &(h, x) in &stores {
                if !self.dynamic[h]
                    && let Some(w) = self.why(x)
                    && !self.raw_of(x)
                {
                    self.dynamic[h] = true;
                    let base = w.what.split(" (through").next().unwrap_or(&w.what).to_string();
                    self.whys[h] = Some(base);
                    changed = true;
                }
            }
            // (A `for` loop's str over a dynamic holder, W6.)
            for (w, seq) in loops {
                if self.f.locals[w].ty == Type::Str
                    && !self.dynamic[w]
                    && let Some(why) = self.why_holder(seq)
                {
                    self.dynamic[w] = true;
                    self.whys[w] = Some(why.what);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn run(mut self, diags: &mut Diags) {
        self.fixpoint();
        // (Milestone LT2x, X4: stores into a holder local aren't errors,
        // but raw-made text, LD587; the judgement kept for borrow.rs.)
        let holders = self.has_holders();
        if holders {
            let info = self.info();
            HOLDERS.with(|h| h.borrow_mut().insert(self.f as *const Func as usize, info));
        }
        let local_stores: std::collections::HashSet<usize> = (if holders { self.holder_stores() } else { Vec::new() }).into_iter().map(|(_, x)| x as *const hir::Expr as usize).collect();
        let mut errs = Vec::new();
        walk_block(&self.f.body, &mut |e| self.stores_in(e, &mut errs), &mut |_| {});
        walk_block(&self.f.body, &mut |_| {}, &mut |s| {
            // (A tuple's element isn't storage, milestone Q: the tuple is a
            // local value, and the str it holds is never static.)
            // (Nor a view struct's field, milestone V-b: borrow.rs checks
            // what a view struct's fields take, §37.5.)
            if let Stmt::Assign(p, x, _) = s
                && !matches!(p.kind, H::Local(_))
                && !self.through_f8(p)
                && p.ty == Type::Str
                && !matches!(&p.kind, H::Field(b, _) if crate::types::is_tuple(&b.ty, &self.prog.defs()) || crate::types::view_struct(&b.ty, &self.prog.defs()))
            {
                errs.push((x, self.place_name(p)));
            }
        });
        // (Milestone LT2x, LD587: in an active function, text made from raw
        // memory never enters a view struct's or view enum's literal: a
        // holder could keep it, and borrow.rs gives it no loan.)
        if self.dynamic.iter().enumerate().any(|(i, &d)| d && crate::types::str_holder(&self.f.locals[i].ty)) || crate::borrow::active_basic(self.prog, self.f) {
            let defs = self.prog.defs();
            walk_block(&self.f.body, &mut |e| {
                let fields: Vec<(&'a hir::Expr, String)> = match (&e.kind, &e.ty) {
                    (H::StructLit(fs), Type::Struct(id)) if crate::types::view_struct(&e.ty, &defs) => fs.iter().filter(|(_, x)| x.ty == Type::Str).map(|(i, x)| (x, format!("the field `{}.{}`", defs.structs[*id].name, defs.structs[*id].fields[*i].0))).collect(),
                    (H::Variant(eid, _, xs), _) if defs.enums[*eid].views => xs.iter().filter(|x| x.ty == Type::Str).map(|x| (x, format!("a value of `{}`", defs.enums[*eid].name))).collect(),
                    _ => Vec::new(),
                };
                for (x, dest) in fields {
                    if self.raw_of(x) {
                        errs.push((x, dest));
                    }
                }
            }, &mut |_| {});
        }
        errs.sort_by_key(|(x, _)| x.span.lo);
        for (x, dest) in errs {
            if let Some(w) = self.why(x) {
                if local_stores.contains(&(x as *const hir::Expr as usize)) && !self.raw_of(x) {
                    continue;
                }
                let mut d = Diag::error(x.span, format!("can't store this str in {dest}: it views {}, which may not live as long", w.what));
                if let Some(at) = w.at {
                    d = d.note(Some(at), "declared here");
                }
                let d = d.note(
                    None,
                    "a str kept in a field, an element or a global must be static: a string literal, a constant, or a str read from another such place; to keep other text, use a String (it owns its bytes)",
                );
                // A field of a struct or enum the program declares (milestone
                // V-b, VB26): marked, it could hold views.
                let d = match mark_target(self.prog, &dest) {
                    Some((kw, name)) if name.contains('<') => d.help(format!("to hold views, mark the {kw}: `{kw} {name} {{ .. }}`")),
                    Some((kw, name)) => d.help(format!("to hold views, mark the {kw}: `{kw} {name}<'a> {{ .. }}`")),
                    None => d,
                };
                diags.push(d);
            }
        }
    }

    /// The str values `e` stores somewhere other than a local, and where.
    fn stores_in(&self, e: &'a hir::Expr, out: &mut Vec<(&'a hir::Expr, String)>) {
        let defs = self.prog.defs();
        match &e.kind {
            H::StructLit(fs) => {
                let Type::Struct(id) = e.ty else { return };
                let def = &defs.structs[id];
                // A tuple isn't storage either (milestone Q): one holding a
                // str is a view, kept only in locals. Nor is a closure that
                // holds a view (milestone J); one that doesn't holds static
                // strings only (checked here).
                // Nor a view instance (milestone V-a, plan §32.8.3).
                // Nor a view struct (milestone V-b, plan §37.7.1): it lives
                // where views live, and its `str` fields may view any text.
                if def.tuple || (crate::types::is_closure(&e.ty, &defs) && crate::types::view_like(&e.ty, &defs)) || crate::types::view_instance(&e.ty, &defs) || crate::types::view_struct(&e.ty, &defs) {
                    return;
                }
                for (i, x) in fs {
                    if x.ty == Type::Str {
                        out.push((x, format!("the field `{}.{}`", def.name, def.fields[*i].0)));
                    }
                }
            }
            H::ArrayLit(xs) => {
                for x in xs.iter().filter(|x| x.ty == Type::Str) {
                    out.push((x, "an array's element".into()));
                }
            }
            H::ArrayRepeat(x, _) if x.ty == Type::Str => out.push((x, "an array's elements".into())),
            // An `Option` or `Result` isn't storage: it holds a str only as
            // a local value (it can't be stored when it does, milestone O).
            H::Variant(eid, _, _) if defs.enums[*eid].generic.is_some() => {}
            // Nor a view enum's payload (milestone V-b).
            H::Variant(eid, _, _) if defs.enums.is_views(*eid) => {}
            H::Variant(eid, vi, xs) => {
                let def = &defs.enums[*eid];
                for x in xs.iter().filter(|x| x.ty == Type::Str) {
                    out.push((x, format!("a value of `{}.{}`", def.name, def.variants[*vi].name)));
                }
            }
            // A `str` given at a `'static` position of a signature
            // (milestone LT1, LD31): own.rs's judgement.
            H::Call(f, targs, args, c) if let Some(r) = if self.prog.admitted.own(*c) { self.prog.call_regions(*f, targs) } else { self.prog.regions_of(&self.prog.funcs[*f]) } => {
                let fd = &self.prog.funcs[*f];
                // (An `Own` call's parameter types, substituted: milestone LT2u.)
                let pty = |k: usize| -> Option<Type> {
                    let t = fd.params.get(k).map(|&p| fd.locals[p].ty.clone())?;
                    if self.prog.admitted.own(*c) {
                        let map: Vec<(crate::types::ParamId, Type)> = fd.tparams.iter().copied().zip(targs.iter().cloned()).collect();
                        return Some(crate::types::subst(&t, &map, self.prog.defs()));
                    }
                    Some(t)
                };
                for (k, x) in args.iter().enumerate() {
                    if x.ty == Type::Str && r.static_own(k) && pty(k).is_some_and(|t| t == Type::Str) {
                        out.push((x, format!("`{}`'s `'static` parameter `{}`", self.prog.msg_name(*f), fd.locals[fd.params[k]].name)));
                    }
                }
            }
            H::Append(p, xs) if matches!(&p.ty, Type::Ptr(t, _) if matches!(&**t, Type::Dyn(e) if **e == Type::Str)) => {
                for x in xs {
                    out.push((x, "a [dyn]str array".into()));
                }
            }
            _ => {}
        }
    }

    /// A place's description: "the field `P.name`".
    fn place_name(&self, p: &hir::Expr) -> String {
        match &p.kind {
            H::Field(b, i) => match &b.ty {
                Type::Struct(id) => {
                    let def = &self.prog.structs[*id];
                    format!("the field `{}.{}`", def.name, def.fields[*i].0)
                }
                _ => "this field".into(),
            },
            H::Index(..) => "an element".into(),
            H::Global(g) => format!("the top-level variable `{}`", crate::names::shown(&self.prog.globals[*g].name)),
            _ => "what the pointer points to".into(),
        }
    }

    /// None if the str value `e` is static; else what it may view.
    fn why(&self, e: &hir::Expr) -> Option<Why> {
        let local = |id: usize| {
            let l = &self.f.locals[id];
            let what = match &self.whys[id] {
                _ if l.param => format!("`{}`, a parameter's text", l.name),
                Some(w) => format!("{w} (through `{}`)", l.name),
                None => format!("what `{}` holds", l.name),
            };
            Some(Why { what, at: Some(l.span) })
        };
        // A str read through an R9 parameter (milestone LT2, LD232): what
        // an item of klc's iterator views, never static.
        if !self.r9.is_empty()
            && let Some(p) = crate::check::plainargs::r9_root(e, self.r9)
        {
            return Some(Why { what: format!("what `{}` views (an item of klc's iterator)", self.f.locals[p].name), at: Some(self.f.locals[p].span) });
        }
        // (Milestone LT1+, F9: a str read through an F8 view, never static.)
        if self.through_f8(e) {
            let at = match &crate::borrow::strip(e).kind {
                H::Deref(q) => match &crate::borrow::strip(q).kind {
                    H::Local(id) => Some(self.f.locals[*id].span),
                    _ => None,
                },
                _ => None,
            };
            return Some(Why { what: "text read through a view of a variable (an F8 view)".to_string(), at });
        }
        match &e.kind {
            _ if e.ty.is_flexible() => None,
            H::Local(id) if self.dynamic[*id] => local(*id),
            // An element of a dynamic str holder (milestone LT2x, X4, W2).
            H::Index(b, _) if crate::types::str_holder(&b.ty) && self.why_holder(b).is_some() => self.why_holder(b),
            H::Slice(b, ..) => match &b.ty {
                Type::Str => self.why(b),
                Type::String => Some(Why { what: "a String's bytes".into(), at: None }),
                _ => None,
            },
            H::Block(b) => b.tail.as_ref().and_then(|t| self.why(t)),
            // A str a tuple holds (milestone Q): a local value, which may
            // hold any str.
            // A str a closure copied (milestone J, the review's B2): a
            // static one stays static; any other is a parameter's or a
            // local's text, which may not live as long.
            H::Field(b, i) if crate::types::is_closure(&b.ty, &self.prog.defs()) => match &b.ty {
                Type::Struct(id) => crate::types::closure_of(*id, &self.prog.defs()).and_then(|(c, _)| c.captures.get(*i).filter(|x| x.mode != crate::types::CaptureMode::StaticStr).map(|x| Why { what: format!("`{}`, a str the closure copied", x.name), at: Some(x.decl) })),
                _ => None,
            },
            // A str a view struct holds (milestone V-b, plan §37.7.1): not
            // static, directly or through a view.
            H::Field(b, _) if crate::types::view_struct(&b.ty, &self.prog.defs()) => {
                let holder = match &crate::borrow::strip(b).kind {
                    H::Local(id) => format!("`{}`", self.f.locals[*id].name),
                    H::Deref(p) => match &crate::borrow::strip(p).kind {
                        H::Local(id) => format!("`{}`", self.f.locals[*id].name),
                        _ => format!("the `{}`", crate::types::TypeDisplay { ty: &b.ty, defs: self.prog.defs() }),
                    },
                    _ => format!("the `{}`", crate::types::TypeDisplay { ty: &b.ty, defs: self.prog.defs() }),
                };
                Some(Why { what: format!("the text {holder} holds"), at: None })
            }
            H::Field(b, _) if crate::types::is_tuple(&b.ty, &self.prog.defs()) => Some(Why { what: format!("the str {} holds", crate::names::a_type(&crate::types::TypeDisplay { ty: &b.ty, defs: self.prog.defs() }.to_string())), at: None }),
            H::If(_, t, els) => t.tail.as_ref().and_then(|x| self.why(x)).or_else(|| els.as_ref().and_then(|x| self.why(x))),
            H::Match(_, arms) => arms.iter().find_map(|a| self.why(&a.body)),
            H::Unsize(x) => self.why(x),
            // An admitted call's (milestone LT2, R7, LD231): a str in its
            // result is never static.
            H::Call(f, _, _, c) | H::DynCall(f, _, _, c) if self.prog.admitted.call(*c) => Some(Why { what: format!("what `{}` returns (a view through klc's library)", self.prog.msg_name(*f)), at: None }),
            // (The debug recheck: klc's owning iterators' strs, LT3b's G.)
            H::Call(f, _, _, _) if self.recheck && owning_iter_next(self.prog, *f) => None,
            // (An `Own` call, milestone LT2u G7: by its instance's routes.)
            H::Call(f, targs, args, c) if self.prog.admitted.own(*c) => {
                let fd = &self.prog.funcs[*f];
                let map: Vec<(crate::types::ParamId, Type)> = fd.tparams.iter().copied().zip(targs.iter().cloned()).collect();
                let ps: Vec<Type> = fd.params.iter().map(|&p| crate::types::subst(&fd.locals[p].ty, &map, self.prog.defs())).collect();
                let views = self.prog.call_sources(*f, targs);
                self.why_result(&ps, &views, args, &self.prog.msg_name(*f))
            }
            H::Call(f, targs, args, _) => self.why_call(*f, targs, args, &e.ty),
            H::DynCall(f, _, args, _) => self.why_call(*f, &[], args, &e.ty),
            H::CallIndirect(fv, args) => match &fv.ty {
                Type::Fn(ps, _) => {
                    // (An `Option` or `Result` of views counts, milestone O.)
                    let views: Vec<usize> = (0..ps.len()).filter(|&i| crate::types::view_like(&ps[i], &self.prog.defs())).collect();
                    self.why_result(ps, &views, args, "the function value")
                }
                _ => None,
            },
            H::Loop(_) => Some(Why { what: "a value a `break` gives".into(), at: None }),
            H::Retype(x) => Some(Why {
                what: match &x.ty {
                    Type::Slice(_, crate::types::View::Raw) => "memory through a raw pointer",
                    // `bytes as str` (milestone S).
                    Type::Slice(..) => "the bytes of a slice",
                    _ => "a String's bytes",
                }
                .into(),
                at: None,
            }),
            _ => None,
        }
    }

    /// Is `e` a place read through an F8 view (milestone LT1+, F9): `*q`, a
    /// field or element of one, with `q` an F8 local or parameter, an F8
    /// form or a call at an F8 result position?
    /// (Fail closed, LT1p-c7: any view the walk doesn't recognise as static
    /// storage's, `&*q` of an F8 view among them.)
    fn through_f8(&self, e: &hir::Expr) -> bool {
        if !self.prog.f8_fn(self.id) {
            return false;
        }
        match &crate::borrow::strip(e).kind {
            H::Deref(q) => crate::check::f8_value(self.prog, self.id, &self.f8, q),
            H::Field(b, _) | H::Index(b, _) => self.through_f8(b),
            _ => false,
        }
    }

    /// Why the str a call of `f` (type arguments `targs`) returns isn't
    /// static.
    fn why_call(&self, f: usize, targs: &[Type], args: &[hir::Expr], ty: &Type) -> Option<Why> {
        // A trait method called with a view struct as `Self` (VB70): the
        // `impl`'s own function, whose signature says what its result views
        // (VB71), as borrow.rs takes it (Vbf-2). The trait's declaration
        // (`fn first(self) -> Self.Out`) gives no source, and its `str`
        // result was read as static: a use after free (OWNFIX, LD350).
        let f = self.prog.vs_impl_fn(f, targs).unwrap_or(f);
        let fd = &self.prog.funcs[f];
        // (Fail closed, LD351: a result that is a view only through the
        // declaration's associated type, `Self` or type parameter, given a
        // view, may view what that views.)
        if self.prog.unvouched_result(f, ty, args) {
            return Some(Why { what: format!("what `{}` returns (it may view what an argument views)", self.prog.msg_name(f)), at: None });
        }
        let ps: Vec<Type> = fd.params.iter().map(|&p| fd.locals[p].ty.clone()).collect();
        let views = self.prog.sources_of(fd);
        self.why_result(&ps, &views, args, &self.prog.msg_name(f))
    }

    /// Why the str a call returns isn't static: a function with one view
    /// parameter returns a view of what that argument views.
    fn why_result(&self, params: &[Type], views: &[usize], args: &[hir::Expr], name: &str) -> Option<Why> {
        match views {
            [] => None,
            [i] if params[*i] == Type::Str => self.why(&args[*i]),
            _ => Some(Why { what: format!("what `{name}` returns (it may view what an argument views)"), at: None }),
        }
    }
}

/// The str bindings of pattern `p` (matching a value of type `t`): each
/// local with None if it is the whole value, else Some(None) if it was read
/// from storage (static) or Some(why) if it isn't static. `through`: the
/// first `Option`, `Result` or tuple on the way, if any.
fn str_binds(prog: &Program, p: &hir::Pat, t: &Type, through: Option<&Type>, out: &mut Vec<(usize, Option<Option<String>>)>) {
    let shown = |t: &Type| crate::names::a_type(&crate::types::TypeDisplay { ty: t, defs: prog.defs() }.to_string());
    match (p, t) {
        (hir::Pat::Bind(id, _), _) => out.push((*id, None)),
        // `x @ q` (milestone Q2): x is the whole value too.
        (hir::Pat::At(id, _, q), _) => {
            out.push((*id, None));
            str_binds(prog, q, t, through, out);
        }
        (hir::Pat::Variant(vi, ps), Type::Tagged(eid)) => {
            let def = &prog.enums[*eid];
            // (A view enum's payloads, milestone V-b: any str.)
            let through = through.or((def.generic.is_some() || prog.enums.is_views(*eid)).then_some(t));
            for (k, q) in ps.iter().enumerate() {
                let Some(ft) = def.variants[*vi].fields.get(k) else { continue };
                part(prog, q, ft, through, out, &shown);
            }
        }
        (hir::Pat::Struct(ps), Type::Struct(sid)) => {
            let def = &prog.structs[*sid];
            let through = through.or((def.tuple || prog.structs.is_views(*sid)).then_some(t));
            for (k, q) in ps.iter().enumerate() {
                let Some((_, ft)) = def.fields.get(k) else { continue };
                part(prog, q, ft, through, out, &shown);
            }
        }
        _ => {}
    }
    // A value at a part: a name there, or a pattern inside it.
    fn part(prog: &Program, q: &hir::Pat, ft: &Type, through: Option<&Type>, out: &mut Vec<(usize, Option<Option<String>>)>, shown: &dyn Fn(&Type) -> String) {
        match q {
            hir::Pat::Bind(id, _) => {
                let why = match through {
                    Some(h) => Some(format!("the str {} holds", shown(h))),
                    None if *ft != Type::Str => Some("a String's bytes".to_string()),
                    None => None,
                };
                out.push((*id, Some(why)));
            }
            // `x @ p` (milestone Q2): x as a name here, then p's.
            hir::Pat::At(id, _, p) => {
                part(prog, &hir::Pat::Bind(*id, hir::BindMode::Value), ft, through, out, shown);
                part(prog, p, ft, through, out, shown);
            }
            _ => {
                let mut inner = Vec::new();
                str_binds(prog, q, ft, through, &mut inner);
                // Nothing inside binds the whole of its value.
                out.extend(inner.into_iter().filter_map(|(id, w)| w.map(|w| (id, Some(w)))));
            }
        }
    }
}

/// Call `fe` on every expression and `fs` on every statement of a block,
/// at any depth.
pub fn walk_block<'a>(b: &'a hir::Block, fe: &mut dyn FnMut(&'a hir::Expr), fs: &mut dyn FnMut(&'a Stmt)) {
    for s in &b.stmts {
        walk_stmt(s, fe, fs);
    }
    if let Some(t) = &b.tail {
        walk_expr(t, fe, fs);
    }
}

pub fn walk_stmt<'a>(s: &'a Stmt, fe: &mut dyn FnMut(&'a hir::Expr), fs: &mut dyn FnMut(&'a Stmt)) {
    fs(s);
    match s {
        Stmt::Let(_, x) | Stmt::Expr(x) => walk_expr(x, fe, fs),
        Stmt::Assign(p, x, _) | Stmt::CompoundAssign(_, p, x) => {
            walk_expr(x, fe, fs);
            walk_expr(p, fe, fs);
        }
        Stmt::Defer(inner) => walk_stmt(inner, fe, fs),
    }
}

pub fn walk_expr<'a>(e: &'a hir::Expr, fe: &mut dyn FnMut(&'a hir::Expr), fs: &mut dyn FnMut(&'a Stmt)) {
    fe(e);
    for k in children(e) {
        match k {
            Child::E(x) => walk_expr(x, fe, fs),
            Child::B(b) => walk_block(b, fe, fs),
        }
    }
}

/// A sub-expression or a nested block.
pub enum Child<'a> {
    E(&'a hir::Expr),
    B(&'a hir::Block),
}

/// The direct children of an expression, in evaluation order.
pub fn children(e: &hir::Expr) -> Vec<Child<'_>> {
    use Child::{B, E};
    match &e.kind {
        H::Int(_)
        | H::Float(_)
        | H::LayoutOf(..)
        | H::AssocConst(..)
        | H::Bool(_)
        | H::Str(_)
        | H::Local(_)
        | H::Global(_)
        | H::IrqDisable
        | H::Null
        | H::EmptyGrowable
        | H::FuncRef(..)
        | H::RegRead(_)
        | H::Continue(..) => vec![],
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
        | H::RegCompound(_, _, x) => vec![E(x)],
        H::DynCall(_, _, xs, _) => xs.iter().map(E).collect(),
        H::Alloc(n) => n.iter().map(|x| E(x)).collect(),
        H::Append(p, xs) => std::iter::once(E(p)).chain(xs.iter().map(E)).collect(),
        H::Reserve(p, n) => vec![E(p), E(n)],
        H::StructLit(fs) => fs.iter().map(|(_, x)| E(x)).collect(),
        H::ArrayLit(xs) | H::Call(_, _, xs, _) | H::Variant(_, _, xs) | H::Print(xs, _) | H::FloatOp(_, xs) => xs.iter().map(E).collect(),
        H::Binary(_, a, b) | H::Index(a, b) | H::Equal(_, a, b) | H::Order(_, a, b) | H::Cmp(_, a, b) | H::Swap(a, b) => vec![E(a), E(b)],
        H::Atomic(_, p, args, _) => std::iter::once(E(p)).chain(args.iter().map(E)).collect(),
        H::CallIndirect(f, xs) => std::iter::once(E(f)).chain(xs.iter().map(E)).collect(),
        H::RegWait(w) => {
            let mut v: Vec<Child> = w.old.iter().map(E).collect();
            if let Some((t, _, b)) = &w.within {
                v.push(E(t));
                v.push(B(b));
            }
            v
        }
        H::Slice(b, lo, hi, _) => std::iter::once(E(b)).chain(lo.iter().map(|x| E(x))).chain(hi.iter().map(|x| E(x))).collect(),
        H::If(c, t, els) => {
            let mut v = vec![E(c), B(t)];
            if let Some(x) = els {
                v.push(E(x));
            }
            v
        }
        H::While(c, b) => vec![E(c), B(b)],
        H::Loop(b) | H::Block(b) => vec![B(b)],
        H::ForRange(_, lo, hi, _, b) => vec![E(lo), E(hi), B(b)],
        H::ForEach(_, s, b) | H::ForEachRef(_, s, b, _) => vec![E(s), B(b)],
        H::Match(x, arms) => {
            let mut v = vec![E(x)];
            for a in arms {
                if let Some(g) = &a.guard {
                    v.push(E(g));
                }
                v.push(E(&a.body));
            }
            v
        }
        H::Return(x, _) | H::Break(_, x, _) => x.iter().map(|x| E(x)).collect(),
    }
}

/// The struct or enum the program declares whose field (or variant's
/// value) a place description names ("the field `P.name`", "a value of
/// `E.V`"), for the mark's help (milestone V-b, VB26): (`struct`, `P`).
fn mark_target(prog: &Program, dest: &str) -> Option<(&'static str, String)> {
    if let Some(rest) = dest.strip_prefix("the field `") {
        // (An instance's `GenH<i64>` is its template's `GenH`: Vbf-17.)
        let name = rest.split('.').next()?.split('<').next()?.to_string();
        let s = prog.structs.iter().find(|s| s.name == name && !s.tuple && !s.union && s.closure.is_none() && s.inst.is_none() && s.generic.is_none())?;
        let ps: Vec<String> = s.params.iter().filter_map(|&p| prog.params.get(p).map(|q| q.name.clone())).collect();
        let marked = if ps.is_empty() { name.clone() } else { format!("{name}<'a, {}>", ps.join(", ")) };
        return (!s.views).then_some(("struct", marked));
    }
    if let Some(rest) = dest.strip_prefix("a value of `") {
        let name = rest.split('.').next()?.split('<').next()?.to_string();
        let e = prog.enums.iter().find(|e| e.name == name && e.generic.is_none() && e.inst.is_none())?;
        let ps: Vec<String> = e.params.iter().filter_map(|&p| prog.params.get(p).map(|q| q.name.clone())).collect();
        let marked = if ps.is_empty() { name.clone() } else { format!("{name}<'a, {}>", ps.join(", ")) };
        return (!e.views).then_some(("enum", marked));
    }
    None
}
