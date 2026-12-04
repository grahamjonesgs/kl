//! Automatic drop (milestone A, KL_LANGUAGE_PLAN.md §27): where each owner
//! is dropped, worked out on the typed tree before monomorphization.

use crate::hir::{ExprKind as H, Program};

/// Number every `return`, `break` and `continue` of each function (from
/// 1), so that a drop's plan can say which exit it is for (plan §27.8).
pub fn number_exits(prog: &mut Program) {
    for f in &mut prog.funcs {
        let mut n = 0;
        crate::mono::walk_block_mut(&mut f.body, &mut |e| {
            if let H::Return(_, id) | H::Break(_, _, id) | H::Continue(_, id) = &mut e.kind {
                n += 1;
                *id = n;
            }
        });
    }
}

// ---- the analysis (plan §27.4) -------------------------------------------

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::borrow::{rpo, Cfg, Ev, MoveSite, Owner, Path, Place, Proj, Root};
use crate::hir::{ExitId, Func, Plan};
use crate::types::{owns, Type};

/// What the analysis of one function decided (milestone A): each drop
/// point's plan, the moves whose place gets the empty value back, and
/// what `apply` needs to find the tree's nodes.
#[derive(Default)]
pub struct FnDrops {
    /// Each drop point (by its `Ev::Drop` id): whose, at which exit, its
    /// plan, and the moves that made it not held there (for a merge).
    pub points: HashMap<u32, (Owner, Option<ExitId>, Plan, Vec<u32>)>,
    /// The moves (by id) written back.
    pub writebacks: BTreeSet<u32>,
    pub move_sites: HashMap<u32, MoveSite>,
    /// Each temporary's expression address, by its root number.
    pub temp_addr: HashMap<u32, usize>,
    pub rests: Vec<(usize, Plan)>,
    pub temp_locals: BTreeSet<usize>,
    /// The automatic drops of a local a raw pointer was made from
    /// (milestone A, plan §27.6): the local, the drop's span, the raw
    /// pointer's, and whether the local surely holds its value there.
    pub escapes: Vec<(usize, crate::diag::Span, crate::diag::Span, bool, Option<crate::diag::Span>)>,
}

impl FnDrops {
    /// The drop points that drop something (their calls count).
    pub fn live(&self) -> BTreeSet<u32> {
        self.points.iter().filter(|(_, (_, _, p, _))| !p.is_none()).map(|(id, _)| *id).collect()
    }
}

/// What may still be held at a point: the paths that may have been moved
/// (with the moves), and those surely not held (moved, empty or dropped
/// on every way here).
#[derive(Clone, PartialEq, Eq, Default)]
struct State {
    mv: BTreeMap<Path, BTreeSet<u32>>,
    nh: BTreeSet<Path>,
    /// The temporaries surely made (the dominance assertion, AD35).
    made: BTreeSet<u32>,
    /// The locals a raw pointer may have been made from since their value
    /// (plan §27.6), with where.
    esc: BTreeMap<usize, crate::diag::Span>,
}

impl State {
    fn join(&mut self, o: &State) {
        for (p, ids) in &o.mv {
            self.mv.entry(p.clone()).or_default().extend(ids.iter().copied());
        }
        self.nh.retain(|p| o.nh.contains(p));
        self.made.retain(|t| o.made.contains(t));
        for (l, s) in &o.esc {
            self.esc.entry(*l).or_insert(*s);
        }
    }
}

struct An<'a> {
    prog: &'a crate::hir::Program,
    f: &'a Func,
    cfg: &'a Cfg,
}

/// The analysis of plan §27.4 over the graph `cfg` of `f`.
pub fn analyse(prog: &crate::hir::Program, f: &Func, cfg: &Cfg) -> FnDrops {
    if std::env::var("KLC_DUMP_CFG").is_ok_and(|v| f.name.contains(&v)) {
        for (i, b) in cfg.blocks.iter().enumerate() {
            eprintln!("block {i} -> {:?}", b.succ);
            for ev in &b.evs {
                eprintln!("    {ev:?}");
            }
        }
    }
    let an = An { prog, f, cfg };
    let n = cfg.blocks.len();
    let mut states: Vec<Option<State>> = vec![None; n];
    states[0] = Some(State::default());
    let order = rpo(cfg);
    let mut work: BTreeSet<(usize, usize)> = [(order[0], 0)].into_iter().collect();
    while let Some((_, b)) = work.pop_first() {
        let mut st = states[b].clone().unwrap();
        for ev in &cfg.blocks[b].evs {
            an.step(&mut st, ev, None);
        }
        for &s in &cfg.blocks[b].succ {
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
    let mut out = FnDrops { move_sites: cfg.move_sites.clone(), rests: cfg.rests.clone(), temp_locals: cfg.temp_locals.clone(), ..Default::default() };
    out.temp_addr = cfg.temps.iter().map(|(id, (a, _, _))| (*id, *a)).collect();
    for (b, st) in states.iter().enumerate() {
        let Some(st) = st else { continue };
        let mut st = st.clone();
        for ev in &cfg.blocks[b].evs {
            an.step(&mut st, ev, Some(&mut out));
        }
    }
    out
}

impl An<'_> {
    fn defs(&self) -> crate::types::Defs<'_> {
        self.prog.defs()
    }

    /// The type of the place a path names (a temporary's from its
    /// expression).
    fn ty_of(&self, p: &Path) -> Type {
        let mut ty = match p.root {
            Root::Temp(t) => self.cfg.temps.get(&t).map_or(Type::Error, |(_, ty, _)| ty.clone()),
            _ => return crate::borrow::path_ty(self.prog, self.f, p),
        };
        for &pr in &p.proj {
            ty = crate::borrow::step_ty(&ty, pr, self.prog);
        }
        ty
    }

    fn tracked(p: &Path) -> bool {
        matches!(p.root, Root::Local(_) | Root::Temp(_))
    }

    fn step(&self, st: &mut State, ev: &Ev, out: Option<&mut FnDrops>) {
        match ev {
            Ev::Move { place: Place::Path(p), id, .. } | Ev::Consume { path: p, id } if Self::tracked(p) => {
                st.mv.insert(p.clone(), [*id].into_iter().collect());
                st.nh.insert(p.clone());
            }
            Ev::Escape { local, span } => {
                st.esc.entry(*local).or_insert(*span);
            }
            Ev::Init(Place::Path(p)) if Self::tracked(p) => {
                if let (Root::Local(l), true) = (p.root, p.proj.is_empty()) {
                    st.esc.remove(&l);
                }
                st.mv.retain(|q, _| !p.prefix_of(q));
                st.nh.retain(|q| !p.prefix_of(q));
                // A part given a value inside a value that held nothing:
                // its other parts still hold nothing.
                let prefixes: Vec<Path> = st.nh.iter().filter(|q| q.prefix_of(p)).cloned().collect();
                for q in prefixes {
                    st.nh.remove(&q);
                    self.split(st, &q, p);
                }
                if let Root::Temp(t) = p.root
                    && p.proj.is_empty()
                {
                    st.made.insert(t);
                }
            }
            Ev::Empty(p) if Self::tracked(p) => {
                st.nh.insert(p.clone());
            }
            Ev::Bound { local, from } if Self::tracked(from) => {
                let ty = self.ty_of(from);
                if self.dead(st, from, &ty, 0) {
                    st.nh.insert(local.clone());
                }
            }
            // A writable view may fill what it views.
            Ev::Borrow { place: Place::Path(p), write: true, .. } if Self::tracked(p) => {
                st.nh.retain(|q| !q.prefix_of(p) && !p.prefix_of(q));
            }
            Ev::Drop { id, owner, path, exit, .. } => {
                if let Some(out) = out {
                    let (plan, overlap) = match path {
                        Some(p) => {
                            if let (Root::Temp(t), true) = (p.root, p.proj.is_empty())
                                && !st.made.contains(&t)
                            {
                                panic!("klc bug: a temporary dropped where it may not have been made ({}, {:?})", self.f.name, owner);
                            }
                            let ty = self.ty_of(p);
                            let mut wb = Vec::new();
                            let plan = self.plan(st, p, &ty, 0, &mut wb);
                            let overlap: Vec<u32> = st.mv.iter().filter(|(q, _)| q.prefix_of(p) || p.prefix_of(q)).flat_map(|(_, ids)| ids.iter().copied()).collect();
                            (plan, (wb, overlap))
                        }
                        // A place the analysis doesn't follow: held.
                        None => (Plan::Whole, (Vec::new(), Vec::new())),
                    };
                    let (wb, overlap) = overlap;
                    // A temporary's moves (consumed) are never written
                    // back: a plan that would need one leaks instead.
                    let (plan, wb) = if wb.iter().any(|m| matches!(self.cfg.move_sites.get(m), Some(MoveSite::Temp) | None)) { (Plan::None, Vec::new()) } else { (plan, wb) };
                    // A local a raw pointer was made from (plan §27.6).
                    if let Some(Path { root: Root::Local(l), proj }) = path
                        && proj.is_empty()
                        && !plan.is_none()
                        && let Some(es) = st.esc.get(l)
                    {
                        let sure = plan == Plan::Whole && wb.is_empty() && overlap.is_empty();
                        if let Ev::Drop { span, after, .. } = ev {
                            out.escapes.push((*l, *span, *es, sure, *after));
                        }
                    }
                    out.writebacks.extend(wb);
                    out.points.insert(*id, (*owner, *exit, plan, overlap));
                }
                if let Some(p) = path {
                    st.mv.retain(|q, _| !p.prefix_of(q));
                    st.nh.retain(|q| !p.prefix_of(q));
                    st.nh.insert(p.clone());
                    if let Root::Temp(t) = p.root {
                        st.made.remove(&t);
                    }
                }
            }
            _ => {}
        }
    }

    /// `q` held nothing and its part `p` is given a value: the other parts
    /// on the way from `q` to `p` still hold nothing.
    fn split(&self, st: &mut State, q: &Path, p: &Path) {
        let d = self.defs();
        let mut at = q.clone();
        for &step in &p.proj[q.proj.len()..] {
            let ty = self.ty_of(&at);
            match (&ty, step) {
                (Type::Struct(id), Proj::Field(k)) => {
                    for (i, (_, ft)) in d.structs[*id].fields.iter().enumerate() {
                        if i as u32 != k && owns(ft, &d) {
                            let mut s = at.clone();
                            s.proj.push(Proj::Field(i as u32));
                            st.nh.insert(s);
                        }
                    }
                }
                (Type::Tagged(id), Proj::Payload(v, k)) => {
                    for (vi, vd) in d.enums[*id].variants.iter().enumerate() {
                        for (i, ft) in vd.fields.iter().enumerate() {
                            if (vi as u32, i as u32) != (v, k) && owns(ft, &d) {
                                let mut s = at.clone();
                                s.proj.push(Proj::Payload(vi as u32, i as u32));
                                st.nh.insert(s);
                            }
                        }
                    }
                }
                // (A box's target, a `[dyn]`'s elements: one path.)
                _ => {}
            }
            at.proj.push(step);
        }
    }

    /// Does `p` (of type `ty`) surely hold nothing?
    fn dead(&self, st: &State, p: &Path, ty: &Type, depth: usize) -> bool {
        let d = self.defs();
        if !owns(ty, &d) || st.nh.iter().any(|q| q.prefix_of(p)) {
            return true;
        }
        if depth > 8 || crate::types::has_drop(ty, &d) {
            return false;
        }
        match ty {
            Type::Struct(id) if !d.structs[*id].union => d.structs[*id].fields.iter().enumerate().all(|(k, (_, ft))| {
                let mut q = p.clone();
                q.proj.push(Proj::Field(k as u32));
                self.dead(st, &q, ft, depth + 1)
            }),
            Type::Tagged(id) => d.enums[*id].variants.iter().enumerate().all(|(v, vd)| {
                vd.fields.iter().enumerate().all(|(k, ft)| {
                    let mut q = p.clone();
                    q.proj.push(Proj::Payload(v as u32, k as u32));
                    self.dead(st, &q, ft, depth + 1)
                })
            }),
            _ => false,
        }
    }

    /// The plan for `p` (of type `ty`) at a drop point, and the moves to
    /// write back for it (plan §27.4).
    fn plan(&self, st: &State, p: &Path, ty: &Type, depth: usize, wb: &mut Vec<u32>) -> Plan {
        let d = self.defs();
        if self.dead(st, p, ty, depth) {
            return Plan::None;
        }
        let overlapping: Vec<(&Path, &BTreeSet<u32>)> = st.mv.iter().filter(|(q, _)| q.prefix_of(p) || p.prefix_of(q)).collect();
        if overlapping.is_empty() {
            return Plan::Whole;
        }
        // Moved on some paths: dropped through the empty value, written
        // back where it moved.
        let whole_dynamic = |wb: &mut Vec<u32>| {
            wb.extend(overlapping.iter().flat_map(|(_, ids)| ids.iter().copied()));
            Plan::Whole
        };
        if overlapping.iter().any(|(q, _)| q.prefix_of(p)) || depth > 8 || crate::types::has_drop(ty, &d) {
            return whole_dynamic(wb);
        }
        // Parts in different states.
        match ty {
            Type::Struct(id) if !d.structs[*id].union => {
                let mut parts = Vec::new();
                for (k, (_, ft)) in d.structs[*id].fields.iter().enumerate() {
                    let mut q = p.clone();
                    q.proj.push(Proj::Field(k as u32));
                    let sub = self.plan(st, &q, ft, depth + 1, wb);
                    if !sub.is_none() {
                        parts.push((k as u32, sub));
                    }
                }
                if parts.is_empty() { Plan::None } else { Plan::Parts(parts) }
            }
            Type::Ptr(t, crate::types::View::Own) => {
                let mut q = p.clone();
                q.proj.push(Proj::Deref);
                Plan::Box(Box::new(self.plan(st, &q, t, depth + 1, wb)))
            }
            Type::Tagged(id) => {
                let mut vs = Vec::new();
                for (v, vd) in d.enums[*id].variants.iter().enumerate() {
                    let mut ps = Vec::new();
                    for (k, ft) in vd.fields.iter().enumerate() {
                        let mut q = p.clone();
                        q.proj.push(Proj::Payload(v as u32, k as u32));
                        let sub = self.plan(st, &q, ft, depth + 1, wb);
                        if !sub.is_none() {
                            ps.push((k as u32, sub));
                        }
                    }
                    if !ps.is_empty() {
                        vs.push((v as u32, ps));
                    }
                }
                if vs.is_empty() { Plan::None } else { Plan::Variants(vs) }
            }
            // Never partly moved (an element, a String's bytes): whole, with
            // the parts' moves written back.
            _ => whole_dynamic(wb),
        }
    }
}

// ---- writing the decisions into the tree (plan §27.8) ---------------------

use crate::hir::{Arm, BindMode, Block, DropPlans, Expr, Pat, ScopeDrop, Stmt};

/// What `apply` writes into one function, found by local, by address or
/// by exit.
#[derive(Default)]
struct Decided {
    locals: HashMap<usize, DropPlans>,
    temps: HashMap<usize, DropPlans>,
    assigns: HashMap<usize, Plan>,
    move_out: BTreeSet<usize>,
    take: BTreeSet<usize>,
    rests: HashMap<usize, Plan>,
    temp_locals: BTreeSet<usize>,
}

/// Merge the plans of one drop (a deferred statement is in the graph once
/// for each way out: each copy has its plan): the same, or whole with
/// every move that made a copy's value empty written back.
fn merge(a: &mut (Plan, Vec<u32>), b: (Plan, Vec<u32>), wb: &mut BTreeSet<u32>) {
    if a.0 != b.0 {
        wb.extend(a.1.iter().copied());
        wb.extend(b.1.iter().copied());
        a.0 = Plan::Whole;
    }
    a.1.extend(b.1);
}

fn decide(fd: FnDrops) -> Decided {
    let mut by: BTreeMap<(Owner, Option<ExitId>), (Plan, Vec<u32>)> = BTreeMap::new();
    let mut wb = fd.writebacks.clone();
    let mut ids: Vec<u32> = fd.points.keys().copied().collect();
    ids.sort();
    for id in ids {
        let (owner, exit, plan, overlap) = fd.points[&id].clone();
        match by.get_mut(&(owner, exit)) {
            Some(a) => merge(a, (plan, overlap), &mut wb),
            None => {
                by.insert((owner, exit), (plan, overlap));
            }
        }
    }
    let mut d = Decided { temp_locals: fd.temp_locals.clone(), ..Default::default() };
    for ((owner, exit), (plan, _)) in by {
        let plans = match owner {
            Owner::Local(id) => d.locals.entry(id).or_default(),
            Owner::Temp(t) => match fd.temp_addr.get(&t) {
                Some(a) => d.temps.entry(*a).or_default(),
                None => continue,
            },
            Owner::Assign(a) => {
                d.assigns.insert(a, plan);
                continue;
            }
        };
        match exit {
            None => plans.end = plan,
            Some(x) => {
                if !plan.is_none() {
                    plans.exits.push((x, plan));
                }
            }
        }
    }
    for m in wb {
        match fd.move_sites.get(&m) {
            Some(MoveSite::Expr(a)) => {
                d.move_out.insert(*a);
            }
            Some(MoveSite::Bind(l)) => {
                d.take.insert(*l);
            }
            _ => {}
        }
    }
    d.rests = fd.rests.into_iter().collect();
    d
}

/// Write the drops decided for each function into the tree (plan §27.8),
/// before mono.rs copies it for the instances: the scopes' drops in side
/// fields, temporaries wrapped in `H::Temp`, write-backs as `H::MoveOut`
/// and `BindMode::Take`, assignments' and arms' plans. Each node is looked
/// up by its address before it or a node around it is wrapped.
pub fn apply(prog: &mut Program, plans: Vec<(usize, FnDrops)>) {
    let dump = std::env::var("KLC_DUMP_DROPS").is_ok();
    for (fid, fd) in plans {
        let d = decide(fd);
        let f = &mut prog.funcs[fid];
        let params = f.params.clone();
        for p in params {
            if let Some(plans) = d.locals.get(&p).filter(|p| !p.is_none()) {
                f.param_drops.push(ScopeDrop { local: p, plans: plans.clone(), temp: false });
            }
        }
        let mut body = std::mem::replace(&mut f.body, Block::new(Vec::new(), None, Type::Unit));
        crate::mono::walk_block_mut(&mut body, &mut |e| apply_expr(e, &d));
        apply_block(&mut body, &d);
        prog.funcs[fid].body = body;
        if dump {
            dump_func(prog, fid);
        }
        if crate::ide::on() {
            hover_texts(prog, fid);
        }
    }
}

fn apply_expr(e: &mut Expr, d: &Decided) {
    let key = e as *const Expr as usize;
    match &mut e.kind {
        H::Block(b) | H::Loop(b) | H::While(_, b) | H::ForRange(.., b) | H::ForEach(_, _, b) | H::ForEachRef(_, _, b, _) => apply_block(b, d),
        H::If(_, b, _) => apply_block(b, d),
        H::RegWait(w) => {
            if let Some((_, _, b)) = &mut w.within {
                apply_block(b, d);
            }
        }
        H::Match(_, arms) => {
            for a in arms.iter_mut() {
                apply_arm(a, d);
            }
        }
        _ => {}
    }
    if d.move_out.contains(&key) {
        wrap(e, |x| H::MoveOut(Box::new(x)));
    }
    // (A local's value in flight may be written back too: the temporary
    // holds the moved value, the place the empty one.)
    if let Some(plans) = d.temps.get(&key).filter(|p| !p.is_none()) {
        let plans = plans.clone();
        wrap(e, |x| H::Temp(Box::new(x), Box::new(plans)));
    }
}

fn wrap(e: &mut Expr, f: impl FnOnce(Expr) -> crate::hir::ExprKind) {
    let ty = e.ty.clone();
    let span = e.span;
    let inner = std::mem::replace(e, Expr { kind: H::Null, ty: ty.clone(), span });
    *e = Expr { kind: f(inner), ty, span };
}

fn apply_block(b: &mut Block, d: &Decided) {
    for (i, s) in b.stmts.iter_mut().enumerate() {
        if let Stmt::Let(id, _) = s
            && let Some(plans) = d.locals.get(id).filter(|p| !p.is_none())
        {
            b.drops.push((i, ScopeDrop { local: *id, plans: plans.clone(), temp: d.temp_locals.contains(id) }));
        }
        apply_stmt(s, d);
    }
}

fn apply_stmt(s: &mut Stmt, d: &Decided) {
    match s {
        Stmt::Assign(p, _, plan) => {
            if let Some(q) = d.assigns.get(&(p as *const Expr as usize)) {
                *plan = q.clone();
            }
        }
        Stmt::Defer(inner) => apply_stmt(inner, d),
        _ => {}
    }
}

fn apply_arm(a: &mut Arm, d: &Decided) {
    if let Some(r) = d.rests.get(&(a as *const Arm as usize)) {
        a.rest = r.clone();
    }
    for p in a.pats.iter_mut() {
        take_binds(p, d);
    }
    for id in a.pats.iter().flat_map(Pat::binds) {
        if let Some(plans) = d.locals.get(&id).filter(|p| !p.is_none()) {
            a.drops.push(ScopeDrop { local: id, plans: plans.clone(), temp: false });
        }
    }
}

/// The bindings whose part is written back (`BindMode::Take`).
fn take_binds(p: &mut Pat, d: &Decided) {
    match p {
        Pat::Bind(id, mode) if d.take.contains(id) && *mode == BindMode::Value => *mode = BindMode::Take,
        Pat::At(id, mode, q) => {
            if d.take.contains(id) && *mode == BindMode::Value {
                *mode = BindMode::Take;
            }
            take_binds(q, d);
        }
        Pat::Variant(_, ps) | Pat::Struct(ps) | Pat::Or(ps) => ps.iter_mut().for_each(|q| take_binds(q, d)),
        _ => {}
    }
}

// ---- the language server's hover (plan §27.10, AD17) ----------------------

/// For each local of function `fid` that owns, where it is dropped: "dropped
/// at the end of its block (line 14) and at the `return` on line 9", or
/// "moved on every path: never dropped automatically".
fn hover_texts(prog: &Program, fid: usize) {
    let f = &prog.funcs[fid];
    if f.locals.is_empty() {
        return;
    }
    // Each exit's kind and line.
    let mut exits: HashMap<ExitId, (&'static str, u32)> = HashMap::new();
    crate::own::walk_block(&f.body, &mut |e| match &e.kind {
        H::Return(_, x) => {
            let q = if prog.text_around(e.span.lo).1.starts_with('?') { "`?`" } else { "`return`" };
            exits.insert(*x, (q, e.span.lo));
        }
        H::Break(_, _, x) => {
            exits.insert(*x, ("`break`", e.span.lo));
        }
        H::Continue(_, x) => {
            exits.insert(*x, ("`continue`", e.span.lo));
        }
        _ => {}
    }, &mut |_| {});
    let mut found: Vec<(usize, String)> = Vec::new();
    let add = |sd: &ScopeDrop, end: &str, at: u32, found: &mut Vec<(usize, String)>| {
        let mut parts = Vec::new();
        if !sd.plans.end.is_none() {
            parts.push(format!("{end} (line {})", line_of(prog, at)));
        }
        for (x, p) in &sd.plans.exits {
            if let (false, Some((k, lo))) = (p.is_none(), exits.get(x)) {
                parts.push(format!("at the {k} on line {}", line_of(prog, *lo)));
            }
        }
        if !parts.is_empty() {
            found.push((sd.local, format!("dropped {}", parts.join(" and "))));
        }
    };
    for sd in &f.param_drops {
        add(sd, "when the function returns", f.end.lo, &mut found);
    }
    let mut blocks: Vec<&Block> = vec![&f.body];
    // Each arm with what the program wrote: a `match`, or an `if let` or
    // `while let` (made into one).
    let mut arms: Vec<(&Arm, &'static str)> = Vec::new();
    crate::own::walk_block(&f.body, &mut |e| match &e.kind {
        H::Block(b) | H::Loop(b) | H::While(_, b) | H::ForRange(.., b) | H::ForEach(_, _, b) | H::ForEachRef(_, _, b, _) | H::If(_, b, _) => blocks.push(b),
        H::Match(_, a) => {
            let text = prog.text_around(e.span.lo).1;
            let end = if text.starts_with("if") {
                "at the end of its `if let` block"
            } else if text.starts_with("while") {
                "at the end of its `while let` body"
            } else {
                "at the end of its `match` arm"
            };
            arms.extend(a.iter().map(|a| (a, end)));
        }
        _ => {}
    }, &mut |_| {});
    for b in blocks {
        for (_, sd) in &b.drops {
            add(sd, "at the end of its block", b.end.lo, &mut found);
        }
    }
    for (a, end) in arms {
        for sd in &a.drops {
            add(sd, end, a.body.span.hi.saturating_sub(1), &mut found);
        }
    }
    let d = prog.defs();
    // A name a `let` pattern or a `let ... else` binds is two locals at the
    // same place, the pattern's (moved into the other) and the one the
    // program uses (the tools review's MINOR 3): what is dropped of any of
    // them is said.
    let mut texts: Vec<(crate::diag::Span, Option<String>)> = Vec::new();
    for (id, l) in f.locals.iter().enumerate() {
        if l.name.contains('$') || !crate::types::owner_value(&l.ty, &d) {
            continue;
        }
        let text = found.iter().find(|(x, _)| *x == id).map(|(_, t)| t.clone());
        match texts.iter_mut().find(|(sp, _)| *sp == l.span) {
            Some((_, t)) => {
                if t.is_none() {
                    *t = text;
                }
            }
            None => texts.push((l.span, text)),
        }
    }
    for (span, text) in texts {
        crate::ide::dropped(span, text.unwrap_or_else(|| "moved on every path: never dropped automatically".to_string()));
    }
}

// ---- KLC_DUMP_DROPS (AD22) -------------------------------------------------

fn line_of(prog: &Program, pos: u32) -> usize {
    prog.text_around(pos).0.matches('\n').count() + 1
}

fn plan_text(p: &Plan) -> String {
    match p {
        Plan::None => "none".into(),
        Plan::Whole => "whole".into(),
        Plan::Parts(ps) => format!("parts({})", ps.iter().map(|(k, q)| format!("{k}:{}", plan_text(q))).collect::<Vec<_>>().join(",")),
        Plan::Box(q) => format!("box({})", plan_text(q)),
        Plan::Variants(vs) => format!("variants({})", vs.iter().map(|(v, ps)| format!("{v}:[{}]", ps.iter().map(|(k, q)| format!("{k}:{}", plan_text(q))).collect::<Vec<_>>().join(","))).collect::<Vec<_>>().join(",")),
    }
}

fn plans_text(p: &DropPlans) -> String {
    let mut parts = Vec::new();
    if !p.end.is_none() {
        parts.push(format!("end {}", plan_text(&p.end)));
    }
    for (x, q) in &p.exits {
        if !q.is_none() {
            parts.push(format!("exit{x} {}", plan_text(q)));
        }
    }
    parts.join(" ")
}

/// Each drop and write-back of function `fid` on standard error: the
/// list of A8's comparison (`KLC_DUMP_DROPS=1`, AD22).
fn dump_func(prog: &Program, fid: usize) {
    for l in describe(prog, fid) {
        eprintln!("drop: {l}");
    }
}

/// Each drop and write-back of function `fid`, by line: `NAME:LINE: what`.
pub fn describe(prog: &Program, fid: usize) -> Vec<String> {
    let f = &prog.funcs[fid];
    let name = crate::names::shown(&f.name);
    let mut lines: Vec<(u32, String)> = Vec::new();
    for sd in &f.param_drops {
        lines.push((f.locals[sd.local].span.lo, format!("param `{}` {}", f.locals[sd.local].name, plans_text(&sd.plans))));
    }
    let each_block = |b: &Block, lines: &mut Vec<(u32, String)>| {
        for (_, sd) in &b.drops {
            let what = match (sd.temp, f.locals[sd.local].name == "lent$") {
                (true, true) => "lent temporary",
                (true, false) => "receiver",
                _ => "local",
            };
            lines.push((f.locals[sd.local].span.lo, format!("{what} `{}` {}", f.locals[sd.local].name, plans_text(&sd.plans))));
        }
        for s in &b.stmts {
            if let Stmt::Assign(p, _, plan) = s
                && !plan.is_none()
            {
                lines.push((p.span.lo, format!("assign old value {}", plan_text(plan))));
            }
        }
    };
    each_block(&f.body, &mut lines);
    crate::own::walk_block(&f.body, &mut |e| {
        match &e.kind {
            H::Block(b) | H::Loop(b) | H::While(_, b) | H::ForRange(.., b) | H::ForEach(_, _, b) | H::ForEachRef(_, _, b, _) | H::If(_, b, _) => each_block(b, &mut lines),
            H::Match(_, arms) => {
                for a in arms {
                    for sd in &a.drops {
                        lines.push((f.locals[sd.local].span.lo, format!("binding `{}` {}", f.locals[sd.local].name, plans_text(&sd.plans))));
                    }
                    if !a.rest.is_none() {
                        lines.push((a.body.span.lo, format!("arm rest {}", plan_text(&a.rest))));
                    }
                }
            }
            H::Temp(x, plans) => lines.push((x.span.lo, format!("temporary {}", plans_text(plans)))),
            H::MoveOut(x) => lines.push((x.span.lo, "write-back".to_string())),
            _ => {}
        }
    }, &mut |_| {});
    lines.sort();
    lines.into_iter().map(|(lo, l)| format!("{name}:{}: {l}", line_of(prog, lo))).collect()
}

#[cfg(test)]
#[path = "drops_tests.rs"]
mod tests;

/// The types function `f`'s automatic drops may drop (milestone A, plan
/// §27.8): its parameters', locals' and bindings' with a plan, an
/// assignment's place's, a temporary's, a matched temporary's (its
/// remainder); each with where, for messages. mono.rs makes the `Drop`s
/// they run.
pub fn dropped_types(f: &Func) -> Vec<(Type, crate::diag::Span)> {
    emitted(f).into_iter().map(|(t, s, _)| (t, s)).collect()
}

/// `dropped_types`, each with what is dropped and where, for messages
/// ("`s` ... at the end of its block").
pub fn emitted(f: &Func) -> Vec<(Type, crate::diag::Span, String)> {
    let mut out: Vec<(Type, crate::diag::Span, String)> = Vec::new();
    let local = |id: usize, at: &str, out: &mut Vec<(Type, crate::diag::Span, String)>| {
        let name = if f.locals[id].name.starts_with("self$") {
            "a method's temporary receiver".to_string()
        } else if f.locals[id].name == "lent$" {
            "a temporary an `if`, `match` or block lends its value from".to_string()
        } else {
            format!("`{}`", f.locals[id].name)
        };
        out.push((f.locals[id].ty.clone(), f.locals[id].span, format!("{name} {at}")));
    };
    for sd in &f.param_drops {
        local(sd.local, "when the function returns", &mut out);
    }
    let block = |b: &Block, out: &mut Vec<(Type, crate::diag::Span, String)>| {
        for (_, sd) in &b.drops {
            let at = if sd.temp { "at the end of its statement" } else { "at the end of its block" };
            local(sd.local, at, out);
        }
        for s in &b.stmts {
            let mut s = s;
            while let Stmt::Defer(inner) = s {
                s = inner;
            }
            if let Stmt::Assign(p, _, plan) = s
                && !plan.is_none()
            {
                out.push((p.ty.clone(), p.span, "the old value here, which this assignment replaces".to_string()));
            }
        }
    };
    block(&f.body, &mut out);
    crate::own::walk_block(&f.body, &mut |e| match &e.kind {
        H::Block(b) | H::Loop(b) | H::While(_, b) | H::ForRange(.., b) | H::ForEach(_, _, b) | H::ForEachRef(_, _, b, _) | H::If(_, b, _) => block(b, &mut out),
        H::RegWait(w) => {
            if let Some((_, _, b)) = &w.within {
                block(b, &mut out);
            }
        }
        H::Match(s, arms) => {
            for a in arms {
                for sd in &a.drops {
                    local(sd.local, "at the end of its `match` arm", &mut out);
                }
                if !a.rest.is_none() {
                    out.push((s.ty.clone(), a.body.span, "what this arm leaves of the value it matched, at the arm's end".to_string()));
                }
            }
        }
        H::Temp(x, _) => out.push((x.ty.clone(), x.span, "this temporary at the end of its statement".to_string())),
        _ => {}
    }, &mut |_| {});
    out
}

// ---- live values that are all zero (plan §27.4.1, AD30) --------------------

use crate::diag::{Diag, Diags};

/// A literal of a type with a user `Drop` that can make a value all zero
/// while it is live (W's rule then skips its `Drop`): a warning at each,
/// per instance, unless a field is non-zero while live (a non-zero
/// constant, or a type never all zero while live) or the type says
/// `#[allow(all_zero_drop)]`. After monomorphization, over the reached
/// functions.
pub fn all_zero_warnings(prog: &Program, diags: &mut Diags) {
    let d = prog.defs();
    if !prog.traits.impls.iter().any(|i| i.trait_ == crate::types::TraitId::Drop) {
        return;
    }
    // Every literal of a type with a `Drop`, with its function.
    let mut lits: Vec<(&Expr, usize)> = Vec::new();
    for (fid, f) in prog.funcs.iter().enumerate() {
        if !f.tparams.is_empty() || f.bodiless() || prog.reached.get(fid) == Some(&false) {
            continue;
        }
        crate::own::walk_block(&f.body, &mut |e| {
            if matches!(e.kind, H::StructLit(_) | H::Variant(..)) && crate::types::has_drop(&e.ty, &d) && !allowed(&e.ty, &d) {
                lits.push((e, fid));
            }
        }, &mut |_| {});
    }
    let mut memo: HashMap<Type, bool> = HashMap::new();
    let mut seen_spans: BTreeSet<u32> = BTreeSet::new();
    for (e, _) in &lits {
        let mut stack = Vec::new();
        if literal_may_be_zero(e, &lits, &d, &mut memo, &mut stack) && seen_spans.insert(e.span.lo) {
            let shown = crate::types::type_name(&e.ty, d, crate::types::Form::Shown);
            let at = prog.traits.impls.iter().find(|i| i.trait_ == crate::types::TraitId::Drop && crate::types::user_impl_of(&e.ty, crate::types::TraitId::Drop, &d).is_some_and(|k| std::ptr::eq(&prog.traits.impls[k], *i))).map(|i| i.span);
            let when = zero_when(e, &d);
            let note = format!("`{shown}` has a `Drop`, which then wouldn't run{when}");
            let help = format!("give `{shown}` a field that is non-zero in every value you make (`live: bool`, `true` in each literal), or, for an enum, put a variant that is never live first; if an all-zero `{shown}` is meant to be \"not live\", say so with `#[allow(all_zero_drop)]` on the type");
            diags.push(Diag::warning(e.span, format!("this `{shown}` can be all zero while it is live, and a `drop` never runs on an all-zero value")).note(at, note).help(help));
        }
    }
}

/// `#[allow(all_zero_drop)]` on the type (or its template).
fn allowed(t: &Type, d: &crate::types::Defs) -> bool {
    match t {
        Type::Struct(id) => d.structs[*id].allow_zero,
        Type::Tagged(id) | Type::Enum(id) => d.enums[*id].allow_zero,
        _ => false,
    }
}

/// "(when its `prev` is 0)": the fields a literal gives values that
/// aren't constants.
fn zero_when(e: &Expr, d: &crate::types::Defs) -> String {
    let names: Vec<String> = match (&e.kind, &e.ty) {
        (H::StructLit(fs), Type::Struct(id)) => fs.iter().filter(|(_, x)| !is_const(x)).map(|(i, _)| format!("`{}`", d.structs[*id].fields[*i].0)).collect(),
        _ => Vec::new(),
    };
    match names.len() {
        0 => String::new(),
        1 => format!(" (when its {} is 0)", names[0]),
        _ => format!(" (when its {} are all 0)", names.join(", ")),
    }
}

fn is_const(e: &Expr) -> bool {
    matches!(e.kind, H::Int(_) | H::Bool(_) | H::Float(_) | H::Str(_) | H::Null | H::EmptyGrowable)
}

/// Can this literal (of a type with a `Drop`) make an all-zero value?
fn literal_may_be_zero(e: &Expr, lits: &[(&Expr, usize)], d: &crate::types::Defs, memo: &mut HashMap<Type, bool>, stack: &mut Vec<Type>) -> bool {
    match &e.kind {
        H::StructLit(fs) => !fs.iter().any(|(_, x)| nonzero_value(x, lits, d, memo, stack)),
        H::Variant(eid, vi, xs) => {
            let v = &d.enums[*eid].variants[*vi];
            v.value == 0 && !xs.iter().any(|x| nonzero_value(x, lits, d, memo, stack))
        }
        _ => false,
    }
}

/// Is this value non-zero while live: a non-zero constant, or of a type
/// that never is all zero while live?
fn nonzero_value(x: &Expr, lits: &[(&Expr, usize)], d: &crate::types::Defs, memo: &mut HashMap<Type, bool>, stack: &mut Vec<Type>) -> bool {
    match &x.kind {
        H::Int(n) => *n != 0,
        H::Bool(b) => *b,
        H::Float(b) => *b != 0,
        H::Str(s) => !s.is_empty(),
        // `alloc` never gives null (it panics instead).
        H::Alloc(_) | H::BoxNew(_) => true,
        H::Retype(y) | H::Cast(y) | H::Unsize(y) => nonzero_value(y, lits, d, memo, stack),
        H::Variant(eid, vi, _) if matches!(x.ty, Type::Enum(_)) => d.enums[*eid].variants[*vi].value != 0,
        _ => never_zero(&x.ty, lits, d, memo, stack),
    }
}

/// Is a live value of type `t` never all zero?
fn never_zero(t: &Type, lits: &[(&Expr, usize)], d: &crate::types::Defs, memo: &mut HashMap<Type, bool>, stack: &mut Vec<Type>) -> bool {
    if let Some(&m) = memo.get(t) {
        return m;
    }
    if stack.contains(t) {
        return false; // a cycle: may be zero
    }
    stack.push(t.clone());
    let r = match t {
        Type::Enum(id) => !d.enums[*id].variants.iter().any(|v| v.value == 0),
        _ if crate::types::has_drop(t, d) => {
            // None of its literals can make a zero value.
            let mine: Vec<&Expr> = lits.iter().filter(|(e, _)| e.ty == *t).map(|(e, _)| *e).collect();
            !mine.is_empty() && !mine.iter().any(|e| literal_may_be_zero(e, lits, d, memo, stack))
        }
        Type::Struct(id) if !d.structs[*id].union => d.structs[*id].fields.iter().any(|(_, f)| never_zero(f, lits, d, memo, stack)),
        Type::Tagged(id) => d.enums[*id].variants.iter().all(|v| v.value != 0 || v.fields.iter().any(|f| never_zero(f, lits, d, memo, stack))),
        Type::Array(e, n) => *n > 0 && never_zero(e, lits, d, memo, stack),
        _ => false,
    };
    stack.pop();
    memo.insert(t.clone(), r);
    r
}
