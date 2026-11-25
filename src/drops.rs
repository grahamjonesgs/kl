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
}

impl State {
    fn join(&mut self, o: &State) {
        for (p, ids) in &o.mv {
            self.mv.entry(p.clone()).or_default().extend(ids.iter().copied());
        }
        self.nh.retain(|p| o.nh.contains(p));
        self.made.retain(|t| o.made.contains(t));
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
            Ev::Init(Place::Path(p)) if Self::tracked(p) => {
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
