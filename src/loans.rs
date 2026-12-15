//! Loans of views (KL_LANGUAGE_PLAN.md §9.4), on borrow.rs's graph.
//!
//! Taking a view makes a *loan* of the place it views: a path from a local,
//! a global, a temporary or what a view parameter points to, writable or
//! read-only. A view made through another view gets a loan of its own,
//! whose parents are the other view's loans. Each view variable holds the
//! loans of the views it may hold (a forward dataflow), and is live until
//! its last use (a backward one); a loan is live where a live variable
//! holds it. An access to a place conflicts with each live loan of an
//! overlapping path, unless the access goes through that loan (or one of
//! its ancestors): any access while a writable loan is live, a write while
//! a read-only one is.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::borrow::{path_text, path_ty, Cfg, DropAt, Elem, Ev, Path, Place, Proj, Root, Var, WriteKind};
use crate::diag::{Diag, Span};
use crate::hir::{Func, Program};
use crate::types::{owns, Type};

/// The longest path a loan keeps; longer ones (a view that follows a list
/// in a loop) are cut here and cover everything below.
const MAX_PROJ: usize = 8;

type LoanId = u32;

/// An error's loan when it is about none (`HeldUnknown`'s, a store or a
/// flow with no loan of its own): not an index into `Loans.loans`, so the
/// rules between errors that compare loans don't apply to it (KF5: it was
/// 0, a loan of the function's or, with none, an index out of bounds).
const NO_LOAN: LoanId = LoanId::MAX;

/// An error, the loan it is about (or `NO_LOAN`), and how telling it is.
type Found = (Diag, LoanId, u8);

struct Loan {
    /// Where the view is taken (an index into Cfg::sites, or a parameter).
    site: u32,
    path: Path,
    /// The path was cut: the loan covers everything below it.
    approx: bool,
    write: bool,
    /// The loans of the view this one was made through.
    parents: BTreeSet<LoanId>,
    /// A view of a global's heap memory (or of a global holding owners):
    /// a called function could free or grow it.
    global_owner: bool,
    /// A view parameter's own loan.
    param: Option<usize>,
}

#[derive(Clone, PartialEq, Eq, Default)]
struct State {
    /// The loans of each view variable that has any.
    vars: BTreeMap<Var, BTreeSet<LoanId>>,
    /// Loans of call arguments taken before the call: read-only until it.
    reserved: BTreeSet<LoanId>,
    /// The reserved loans made through a writable view already in use (a
    /// view a call returned, a view variable): that view stays in use
    /// until the call, so to an access not made through it they are
    /// writable loans (the two-phase loan hole, plan §29). With the value
    /// of the view each was made through (None: different ones on
    /// different paths): an access through that very value is through the
    /// same view (LH5).
    held: BTreeMap<LoanId, Option<Vid>>,
    /// The value each view variable holds, by where it was made: a copy of
    /// one variable holds the same value, a join of different ones a value
    /// of its own (the verification's MAJOR: "the same view" is decided by
    /// value, on every path, not by the loans it may hold).
    vids: BTreeMap<Var, Vid>,
    /// The views made from a variable (copies of its value, views made
    /// through it) whose variable got a new value since, on some path.
    stale: BTreeSet<Var>,
    /// Pairs of view holders known not to conflict (milestone TH, plan
    /// §31.3): neither holds a writable view overlapping a view the other
    /// holds. A holder is a variable's value or an element of it, by path
    /// (`t`, `t.0`, `t.0.1`; a variant's value `[VARIANT | v, k]`). A
    /// tuple's elements are such pairs (the rule TH checks where one is
    /// made), and the facts move with the values: a copy, an element taken
    /// out, a view made from one, a tuple made of them. Symmetric; joined
    /// by intersection (a fact holds on every path), so the dataflow is
    /// monotone over the finite pairs of a function's holders.
    apart: BTreeMap<Holder, BTreeSet<Holder>>,
    /// The loans each element of a tuple value holds, where known (a
    /// literal's, an element assignment's; for an element assignment's
    /// check, where the tuple's own loans are all its elements'). Each
    /// entry over-approximates its holder's loans, and the entries come in
    /// complete families (the fourth verification's BLOCKER 1): an
    /// element's entry only with its tuple's, and a tuple with any of its
    /// elements' with all of them (`Loans::holders_apart` splits a tuple by
    /// them; it also checks the family against the type, failing closed).
    eloans: BTreeMap<Holder, BTreeSet<LoanId>>,
    /// The element assignments (by block and event) after which a
    /// variable's tuple value may hold two views of one place, one of them
    /// writable (§31.2): an error where the value is used, unless a later
    /// element assignment makes them apart (a swap).
    taint: BTreeMap<Var, BTreeSet<(u32, u32)>>,
    /// The variables that may hold a view copied out of a tuple's element
    /// (all that tuple's loans): for messages.
    inh: BTreeSet<Var>,
    /// Where each variable's views lie (milestone V-b, plan §37.5.2): all
    /// within the part at the path of the value `Vid` (a view struct's
    /// held loans, `Ev::ParamHeld`, or a value a view of one was read out
    /// of), exactly at it (`true`) or somewhere below the path. Set by a
    /// copy, a reslice, a part taken out (`Ev::Part`) and a value made of
    /// such views; gone at anything else, and at a join of two that differ.
    origin: BTreeMap<Var, (Vid, Vec<u32>, bool)>,
    /// Each variable's value, for `origin` (milestone V-b, Vbf-21,
    /// Vbf-22): as main's `vids` (LH5), a copy of one variable is that
    /// variable's value, but a part read out (`Ev::Part`), a literal or
    /// variant (`Ev::Made`) and the other copies of one variable whose
    /// value isn't its (`Ev::Fresh`: a closure of one capture, a call's
    /// result, a view's loans for what its struct holds) are values of
    /// their own. A join of different ones is a value of its own. Where
    /// a value lies within another is `origin`'s alone, built by
    /// `Ev::Part` from this; an origin naming a value made again (a
    /// loop's next turn) is dropped there.
    vbid: BTreeMap<Var, Vid>,
}

#[cfg(test)]
thread_local! {
    /// Unit tests (milestone LT1x): at each `Ev::Merge` the fixpoint or the
    /// check steps over, the function's name and the locals it forgets.
    pub static MERGE_TRACE: std::cell::RefCell<Vec<(String, BTreeSet<String>)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Unit tests (milestone LT1+): at each applied `Ev::Flow`, the
    /// function's name, the locals `Λw` marked and its parameter roots.
    #[allow(clippy::type_complexity)]
    pub static FLOW_TRACE: std::cell::RefCell<Vec<(String, BTreeSet<String>, BTreeSet<String>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A view holder (`State::apart`): a variable, and the path of an element
/// of its value (empty: all of it).
type Holder = (Var, Vec<u32>);

/// Can a part's path be extended (milestone V-b, `State::origin`): an
/// inexact one stays where it stopped.
fn base_exact(_p: &[u32], exact: bool) -> bool {
    exact
}

/// Does the path `p` from a value of type `t` stay in its own parts, by
/// value (milestone LT1x, R1 (b), LD164): each step a field of a tuple-like
/// struct or a variant's value, never through a view or an owner; and, for
/// an inexact path (somewhere within the part), does every view inside the
/// part view what holds no views (a reslice of one is still one of its own
/// parts, a view read through one isn't)? Else whether it left them
/// through an owner.
fn own_part(t: &Type, p: &[u32], exact: bool, d: &crate::types::Defs, prog: &Program) -> Result<(), bool> {
    // (Ok, or Err(whether an owner is where it fails).)
    fn leaf_views(t: &Type, d: &crate::types::Defs, prog: &Program, depth: usize) -> Result<(), bool> {
        use crate::types::{view_like, Type as T};
        if depth > 8 {
            return Err(false);
        }
        match t {
            _ if !view_like(t, d) => Ok(()),
            _ if crate::types::lts_owner(t, d) => Err(true),
            T::Str => Ok(()),
            T::Ptr(x, _) | T::Slice(x, _) if !view_like(x, d) => Ok(()),
            T::Struct(sid) if crate::types::tuple_like(t, d) => prog.structs[*sid].fields.iter().try_for_each(|(_, f)| leaf_views(f, d, prog, depth + 1)),
            T::Tagged(eid) => prog.enums[*eid].variants.iter().try_for_each(|v| v.fields.iter().try_for_each(|f| leaf_views(f, d, prog, depth + 1))),
            _ => Err(false),
        }
    }
    let mut t = t.clone();
    let mut i = 0;
    while i < p.len() {
        let next = match &t {
            Type::Struct(sid) if crate::types::tuple_like(&t, d) => {
                let f = prog.structs[*sid].fields.get(p[i] as usize).map(|f| f.1.clone());
                i += 1;
                f
            }
            Type::Tagged(eid) if p[i] & crate::borrow::VARIANT != 0 && i + 1 < p.len() && !crate::types::lts_owner(&t, d) => {
                let f = prog.enums[*eid].variants.get((p[i] & !crate::borrow::VARIANT) as usize).and_then(|v| v.fields.get(p[i + 1] as usize).cloned());
                i += 2;
                f
            }
            _ => None,
        };
        let Some(n) = next else { return Err(crate::types::lts_owner(&t, d)) };
        t = n;
    }
    if exact { Ok(()) } else { leaf_views(&t, d, prog, 0) }
}

/// Is one path a prefix of the other?
fn related(a: &[u32], b: &[u32]) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// A view value: made by event `i` of block `b`, or the join of different
/// values of a variable where block `b` starts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Vid {
    At(u32, u32),
    Phi(u32, Var),
}

static NONE: BTreeSet<LoanId> = BTreeSet::new();

impl State {
    /// `o` joined into this state, where block `at` starts.
    fn join(&mut self, o: &State, at: usize) {
        // (Milestone V-b: the variables holding loans on this path.)
        let had: BTreeSet<Var> = self.vars.keys().copied().collect();
        // (Milestone TH: the variables holding no loans on this path, before
        // the loans are joined.)
        let none_mine: BTreeSet<Var> = self.apart.keys().chain(o.apart.keys()).map(|h| h.0).filter(|v| !self.vars.contains_key(v)).collect();
        for (v, b) in &o.vars {
            self.vars.entry(*v).or_default().extend(b.iter().copied());
        }
        self.reserved.extend(o.reserved.iter().copied());
        for (l, x) in &o.held {
            match self.held.get(l) {
                Some(y) if y != x => {
                    self.held.insert(*l, None);
                }
                Some(_) => {}
                None => {
                    self.held.insert(*l, *x);
                }
            }
        }
        let keys: BTreeSet<Var> = self.vids.keys().chain(o.vids.keys()).copied().collect();
        for v in keys {
            if self.vids.get(&v) != o.vids.get(&v) {
                self.vids.insert(v, Vid::Phi(at as u32, v));
            }
        }
        self.stale.extend(o.stale.iter().copied());
        // (Milestone TH: a fact on every path, where on a path it may also
        // hold as a variable holds no loans there: a static `str` or `None`
        // can't conflict with anything, and a view made from a raw pointer
        // in `unsafe` is no more checked here than by the loans (main's);
        // an element's loans known on every path, all of them; a taint on
        // any.)
        let none_theirs: BTreeSet<Var> = self.apart.keys().chain(o.apart.keys()).map(|h| h.0).filter(|v| !o.vars.contains_key(v)).collect();
        let mut facts: Vec<(Holder, Holder)> = Vec::new();
        for (h, ns) in &self.apart {
            for n in ns {
                if h < n && (o.apart.get(h).is_some_and(|t| t.contains(n)) || none_theirs.contains(&h.0) || none_theirs.contains(&n.0)) {
                    facts.push((h.clone(), n.clone()));
                }
            }
        }
        for (h, ns) in &o.apart {
            for n in ns {
                if h < n && (none_mine.contains(&h.0) || none_mine.contains(&n.0)) {
                    facts.push((h.clone(), n.clone()));
                }
            }
        }
        self.apart.clear();
        for (a, b) in facts {
            self.add_fact(a, b);
        }
        self.eloans.retain(|h, ls| match o.eloans.get(h) {
            Some(theirs) => {
                ls.extend(theirs.iter().copied());
                true
            }
            None => false,
        });
        for (v, t) in &o.taint {
            self.taint.entry(*v).or_default().extend(t.iter().copied());
        }
        self.inh.extend(o.inh.iter().copied());
        // (Milestone V-b: an origin on every path, the same; a path where
        // the variable holds no loans doesn't count, as for TH's facts.)
        let mut origin = BTreeMap::new();
        let none_mine: BTreeSet<Var> = o.origin.keys().filter(|v| !had.contains(v)).copied().collect();
        for (v, x) in &self.origin {
            match o.origin.get(v) {
                Some(y) if y == x => {
                    origin.insert(*v, x.clone());
                }
                None if !o.vars.contains_key(v) => {
                    origin.insert(*v, x.clone());
                }
                _ => {}
            }
        }
        for (v, y) in &o.origin {
            if !self.origin.contains_key(v) && none_mine.contains(v) {
                origin.insert(*v, y.clone());
            }
        }
        self.origin = origin;
        let keys: BTreeSet<Var> = self.vbid.keys().chain(o.vbid.keys()).copied().collect();
        for v in keys {
            if self.vbid.get(&v) != o.vbid.get(&v) {
                self.vbid.insert(v, Vid::Phi(at as u32, v));
            }
        }
        // (Vbf-22: a value made where this block starts is new each time;
        // an origin naming one made here before is an earlier turn's.)
        self.origin.retain(|_, o| !matches!(o.0, Vid::Phi(a, _) if a as usize == at));
    }

    /// Do `a` and `b` not conflict, by the facts (milestone TH)? Also when
    /// what holds them don't (an element of a holder lies within it).
    fn has_fact(&self, a: &Holder, b: &Holder) -> bool {
        (0..=a.1.len()).any(|i| {
            self.apart.get(&(a.0, a.1[..i].to_vec())).is_some_and(|ns| (0..=b.1.len()).any(|j| ns.contains(&(b.0, b.1[..j].to_vec()))))
        })
    }

    fn add_fact(&mut self, a: Holder, b: Holder) {
        if a != b {
            self.apart.entry(a.clone()).or_default().insert(b.clone());
            self.apart.entry(b).or_default().insert(a);
        }
    }

    /// Forget the facts about the holders of `v` whose path `keep` rejects.
    fn kill_holders(&mut self, v: Var, keep: impl Fn(&[u32]) -> bool) {
        let gone: Vec<Holder> = self.apart.range((v, Vec::new())..).take_while(|(h, _)| h.0 == v).map(|(h, _)| h.clone()).filter(|h| !keep(&h.1)).collect();
        for h in gone {
            if let Some(ns) = self.apart.remove(&h) {
                for n in ns {
                    if let Some(m) = self.apart.get_mut(&n) {
                        m.remove(&h);
                        if m.is_empty() {
                            self.apart.remove(&n);
                        }
                    }
                }
            }
        }
        let gone: Vec<Holder> = self.eloans.range((v, Vec::new())..).take_while(|(h, _)| h.0 == v).map(|(h, _)| h.clone()).filter(|h| !keep(&h.1)).collect();
        for h in gone {
            self.eloans.remove(&h);
        }
    }

    /// (Debug builds: each element's entry in `eloans` comes with its
    /// tuple's, the fourth verification's BLOCKER 1; `Loans::children`
    /// checks the rest of a family against the type.)
    fn check_families(&self) {
        for (v, p) in self.eloans.keys() {
            if p.is_empty() {
                continue;
            }
            let up = if p.len() >= 2 && p[p.len() - 2] & crate::borrow::VARIANT != 0 { p.len() - 2 } else { p.len() - 1 };
            assert!(self.eloans.contains_key(&(*v, p[..up].to_vec())), "milestone TH: an element's loans at {p:?} of {v} without its tuple's");
        }
    }

    /// The facts with a holder of `v` (each once).
    fn facts_of(&self, v: Var) -> Vec<(Holder, Holder)> {
        let mut out = Vec::new();
        for (h, ns) in self.apart.range((v, Vec::new())..).take_while(|(h, _)| h.0 == v) {
            for n in ns {
                if n.0 != v || n > h {
                    out.push((h.clone(), n.clone()));
                }
            }
        }
        out
    }

    /// New facts for holders made from those of `src` (milestone TH):
    /// `map` gives, for a holder of `src`, the new holders lying within it
    /// (none, or holders of the variable being set). Each fact with a
    /// holder of `src` gives a fact for each combination of its holders and
    /// their images with at least one image.
    /// (`dies`: `src` is dead after this event, so its own facts with the
    /// new holders are left out.)
    fn derive(&mut self, src: Var, dies: bool, map: &dyn Fn(&Holder) -> Vec<Holder>) {
        // (By the holders of `src` with images, not by all its facts: an
        // element taken out of a wide tuple has two, the fourth
        // verification's MAJOR 1. A fact `(a, b)` gives `(a', b)` and
        // `(a', b')` from `a`'s side, `(b', a)` from `b`'s.)
        let imgs: BTreeMap<Holder, Vec<Holder>> = self
            .apart
            .range((src, Vec::new())..)
            .take_while(|(h, _)| h.0 == src)
            .filter_map(|(h, _)| {
                let m = map(h);
                (!m.is_empty()).then(|| (h.clone(), m))
            })
            .collect();
        let mut new = Vec::new();
        for (h, ih) in &imgs {
            for n in &self.apart[h] {
                let inn = if n.0 == src { imgs.get(n) } else { None };
                for x in ih {
                    if !(dies && n.0 == src) {
                        new.push((x.clone(), n.clone()));
                    }
                    for y in inn.into_iter().flatten() {
                        new.push((x.clone(), y.clone()));
                    }
                }
            }
        }
        for (a, b) in new {
            self.add_fact(a, b);
        }
    }

    fn get(&self, v: Var) -> &BTreeSet<LoanId> {
        self.vars.get(&v).unwrap_or(&NONE)
    }

    fn set(&mut self, v: Var, loans: BTreeSet<LoanId>) {
        if loans.is_empty() {
            self.vars.remove(&v);
        } else {
            self.vars.insert(v, loans);
        }
    }
}

/// How a place is accessed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Acc {
    /// Read all of it (through its owners).
    Read,
    /// Read its own bytes only (`.len`, `== null`).
    Shallow,
    Write(Doing),
}

/// What a write does, for messages.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Assign,
    Append,
    Change,
    Move,
    Free,
    BorrowWrite,
    Lend,
    Rebind,
    GuardEnd,
    Remake,
    /// An automatic drop (milestone A, plan §27.5): a deep write.
    Drop(DropAt),
}

pub struct Loans<'a> {
    prog: &'a Program,
    f: &'a Func,
    cfg: &'a Cfg,
    loans: Vec<Loan>,
    index: HashMap<(u32, Path, bool, bool), LoanId>,
    /// For each block and event: the variables live after it.
    live: Vec<Vec<BTreeSet<Var>>>,
    /// For each block: the variables live when it starts.
    live_in: Vec<BTreeSet<Var>>,
    anc_cache: std::cell::RefCell<HashMap<LoanId, std::rc::Rc<BTreeSet<LoanId>>>>,
    /// `conflicts` through this loan of the place only (milestone V-a).
    only: std::cell::Cell<Option<LoanId>>,
    /// A clamped borrow is being checked (milestone LT2w, LD675): through
    /// a read-only loan its access is a read.
    clamp: std::cell::Cell<bool>,
    /// The loans a clamped borrow made read-only through a read-only loan
    /// (milestone LT2w, LD678): a write or a writable borrow through one is
    /// a read there too (a view never writes through a read-only loan).
    clamped_ro: std::cell::RefCell<std::collections::HashSet<LoanId>>,
    /// For each variable, the views made from it (`Cfg::bases` reversed).
    made_from: HashMap<Var, Vec<Var>>,
    /// The automatic drops that drop something (milestone A): their user
    /// `Drop`s are calls.
    live_drops: BTreeSet<u32>,
    /// The element assignments' errors (milestone TH, §31.2), by block and
    /// event, reported if the tuple is used while they hold
    /// (`elem_fired`: where it is first used).
    elem_diags: std::cell::RefCell<BTreeMap<(u32, u32), Found>>,
    elem_fired: std::cell::RefCell<BTreeMap<(u32, u32), Option<Span>>>,
    /// For each block and event: the variables it names that nothing reads
    /// after it (by milestone TH's reads too: `th_vars`), whose TH facts
    /// go there, not only where the block ends (the fourth verification's
    /// MAJOR 1: a wide tuple's temporaries).
    th_dead: Vec<Vec<Vec<Var>>>,
    /// Milestone TH: an element of a variable's tuple taken out (`t.0`):
    /// the variable's value copied to a temporary, the temporary to
    /// another, the part of it, the first temporary then dead. The
    /// copies' facts are left out, and the part (by block and event) is
    /// taken from the variable itself (the fourth verification's MAJOR 1:
    /// a copy of a wide tuple per element read).
    th_direct: HashMap<(usize, usize), Var>,
    /// Milestone V-b (plan §37.4.3): each view parameter's held loan
    /// `H_p` and the value its `Ev::ParamHeld` makes. (Milestone LT1b-2,
    /// R1: a split parameter's two, one per lifetime.)
    held_loans: std::cell::RefCell<HashMap<usize, (BTreeSet<LoanId>, Vid)>>,
    /// Milestone LT1b-2 (R1, LD270): each split parameter's variable whose
    /// records are seeded (its `ParamHeld` value, or a by-value one's
    /// `Param` value), with the declaration's type and the placeholders.
    seeded: std::cell::RefCell<BTreeMap<Var, (Type, [LoanId; 2])>>,
    /// The returned views, judged for the held results' fixpoint
    /// (`classify`): each return's class and part.
    rets: std::cell::RefCell<Vec<(crate::borrow::HeldClass, Option<(Vec<u32>, bool)>)>>,
    /// Milestone LT1x (plan §38.28, R1): the check accepted a store across
    /// a parameter's parts (`xpart_local`).
    cross: std::cell::Cell<bool>,
    /// Milestone LT1+ (plan §38.35 F3): a flow reached what a parameter
    /// points to (the function flows).
    flows: std::cell::Cell<bool>,
    /// The last `held_write` (in the check) accepted its store as a flow
    /// (F1): the next `Ev::Flow` must agree (the built review's NIT).
    last_flow: std::cell::Cell<bool>,
    /// Each loan a flow put into a holder, and where (milestone LT1+, T6:
    /// the provenance note on an error about it; LD726's message, the
    /// final verification's MINOR 2); every flow that carried it (LT1p-c8,
    /// the built review's MINOR 5: a note per flow, so none names a holder
    /// that no longer holds it alone), at most four.
    flowed: std::cell::RefCell<BTreeMap<LoanId, Vec<(Span, Option<Path>)>>>,
}

impl<'a> Loans<'a> {
    pub fn new(prog: &'a Program, f: &'a Func, cfg: &'a Cfg) -> Self {
        // TH's events follow the `Copy` they belong to (see `transfer`).
        #[cfg(debug_assertions)]
        for bl in &cfg.blocks {
            for (i, ev) in bl.evs.iter().enumerate() {
                let after = |d: Var| i > 0 && matches!(&bl.evs[i - 1], Ev::Copy { dst, .. } if *dst == d);
                match ev {
                    Ev::Part { dst, .. } | Ev::Made { dst, .. } => debug_assert!(after(*dst), "milestone TH: a Part or Made not after its Copy"),
                    Ev::ElemAssign { tuple, .. } => debug_assert!(after(*tuple), "milestone TH: an ElemAssign not after its Copy"),
                    _ => {}
                }
            }
        }
        let (live, live_in) = liveness(cfg, &BTreeSet::new());
        let mut made_from: HashMap<Var, Vec<Var>> = HashMap::new();
        for (v, b) in cfg.bases.iter().enumerate() {
            if let Some(b) = b {
                made_from.entry(*b).or_default().push(v);
            }
        }
        let th_dead = th_dead(cfg);
        let mut th_direct = HashMap::new();
        for (b, bl) in cfg.blocks.iter().enumerate() {
            for k in 0..bl.evs.len() {
                if let Some(s) = th_origin(&bl.evs, k)
                    && let Ev::Part { src: v, .. } = &bl.evs[k]
                    && th_dead[b][k].contains(v)
                {
                    th_direct.insert((b, k), s);
                }
            }
        }
        Loans { prog, f, cfg, loans: Vec::new(), index: HashMap::new(), live, live_in, anc_cache: Default::default(), only: Default::default(), clamp: Default::default(), clamped_ro: Default::default(), made_from, live_drops: BTreeSet::new(), elem_diags: Default::default(), elem_fired: Default::default(), th_dead, th_direct, held_loans: Default::default(), seeded: Default::default(), rets: Default::default(), cross: Default::default(), flows: Default::default(), last_flow: Default::default(), flowed: Default::default() }
    }

    /// Unit tests (milestone LT1b-2, R1): parameter `p`'s split
    /// placeholders, right after its `Ev::ParamHeld` (or a by-value one's
    /// `Ev::Param`): each loan's lifetime index and writable flag, and the
    /// seeded records, each path with the lifetime indexes of its loans.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    pub fn split_seed(&mut self, p: usize) -> Option<(Vec<(u8, bool)>, Vec<(Vec<u32>, Vec<u8>)>)> {
        let mut st = State::default();
        for i in 0..self.cfg.blocks[0].evs.len() {
            self.step(&mut st, 0, i, None);
            let dst = match &self.cfg.blocks[0].evs[i] {
                Ev::ParamHeld(d, q, None) | Ev::Param(d, q) if *q == p && self.prog.split_ty(&self.f.locals[p].ty).is_some() => *d,
                _ => continue,
            };
            // (The view parameter's own `Param` comes first: its held value.)
            if matches!(self.cfg.blocks[0].evs[i], Ev::Param(..)) && self.prog.split_ty(&self.f.locals[p].ty).is_some_and(|x| x.0) {
                continue;
            }
            let idx = |l: &LoanId| match self.loans[*l as usize].path.root {
                Root::Held(_, k) => k,
                _ => u8::MAX,
            };
            let loans = st.get(dst).iter().map(|l| (idx(l), self.loans[*l as usize].write)).collect();
            let recs = st.eloans.range((dst, Vec::new())..).take_while(|(h, _)| h.0 == dst).map(|(h, ls)| (h.1.clone(), ls.iter().map(idx).collect())).collect();
            return Some((loans, recs));
        }
        None
    }

    /// Did the check accept a store across a parameter's parts (milestone
    /// LT1x, R1, after `run`)?
    pub fn cross(&self) -> bool {
        self.cross.get()
    }

    /// Did a flow reach what a parameter points to (milestone LT1+, F3,
    /// after `run`)?
    pub fn flows(&self) -> bool {
        self.flows.get()
    }

    /// The automatic drops that drop something (milestone A).
    pub fn with_drops(mut self, live: BTreeSet<u32>) -> Self {
        // (Milestone V-b: a view struct's drop uses its loans only where it
        // drops something.)
        if self.cfg.blocks.iter().any(|bl| bl.evs.iter().any(|e| matches!(e, Ev::Drop { held: Some(_), .. }))) {
            let (l, li) = liveness(self.cfg, &live);
            self.live = l;
            self.live_in = li;
        }
        self.live_drops = live;
        self
    }

    pub fn run(&mut self, out: &mut Vec<Diag>) {
        let states = self.fixpoint();
        let mut found = Vec::new();
        self.anc_cache.borrow_mut().clear();
        for (b, st) in states.iter().enumerate() {
            let Some(st) = st else { continue };
            let mut st = st.clone();
            for i in 0..self.cfg.blocks[b].evs.len() {
                self.step(&mut st, b, i, Some(&mut found));
            }
        }
        // An element assignment that may leave a tuple holding two views of
        // one place is an error where the tuple is used before another one
        // makes them apart (milestone TH, §31.2): at the assignment, with
        // where it is used.
        let diags = std::mem::take(&mut *self.elem_diags.borrow_mut());
        let fired = std::mem::take(&mut *self.elem_fired.borrow_mut());
        for (k, (d, l, prio)) in diags {
            if let Some(used) = fired.get(&k) {
                let d = match used {
                    Some(sp) => d.note(Some(*sp), "and the tuple is used here, while it may hold both"),
                    None => d.note(None, "and an element of the tuple is used while it may hold both, before another element assignment makes them apart"),
                };
                found.push((d, l, prio));
            }
        }
        // One statement may make several accesses that conflict with one
        // loan (`append(&xs, ...)` borrows `xs`, then writes it): report
        // the most telling of them. (`j` hides `k`; `before`: `j` comes
        // first.)
        let hides = |(dj, lj, pj): &Found, (dk, lk, pk): &Found, before: bool| {
            // (Errors about no loan aren't about the same one: KF5.)
            let one = lj == lk && *lj != NO_LOAN;
            let same = one && dj.span.lo <= dk.span.hi && dk.span.lo <= dj.span.hi && (pj > pk || (pj == pk && before));
            // Two views that conflict with each other (`swap(&x, &x)`).
            let mutual = before && *lj != NO_LOAN && *lk != NO_LOAN && dj.span == self.site_span(*lk) && dk.span == self.site_span(*lj);
            // One message per place: the most telling.
            let here = dj.span == dk.span && (pj > pk || (pj == pk && before));
            // A view across several calls: the first.
            let calls = *pj == 6 && *pk == 6 && one && before;
            // A drop's conflict with a loan already reported
            // (milestone A, AD15), or reported at another drop.
            let dropped = *pk == 0 && one && (*pj != 0 || before);
            same || mutual || here || calls || dropped
        };
        let hiders: Vec<Vec<usize>> = (0..found.len()).map(|k| (0..found.len()).filter(|&j| hides(&found[j], &found[k], j < k)).collect()).collect();
        let hidden_by = |k: usize| hiders[k].iter().copied();
        let mut keep: Vec<bool> = (0..found.len()).map(|k| hidden_by(k).next().is_none()).collect();
        // Errors can hide each other in a cycle (`mutual` by order against
        // `same` or `here` by priority), and then none was told and the
        // program was accepted (milestone TH's fourth verification: an
        // error of TH's and one of main's; the fifth: two of main's, a use
        // after free main accepted, tests/fail/hide_cycle.kl). One that
        // no told error hides, directly or through others, is told, the
        // most telling first (so a chain below a told error stays hidden).
        let mut order: Vec<usize> = (0..found.len()).collect();
        order.sort_by_key(|&k| (std::cmp::Reverse(found[k].2), k));
        for k in order {
            if keep[k] {
                continue;
            }
            let mut seen = vec![false; found.len()];
            let mut todo = vec![k];
            let mut told = false;
            while let Some(x) = todo.pop() {
                for j in hidden_by(x) {
                    told |= keep[j];
                    if !seen[j] {
                        seen[j] = true;
                        todo.push(j);
                    }
                }
            }
            if !told {
                keep[k] = true;
            }
        }
        // (Milestone LT1+, LD726, the final verification's MINOR 2: a
        // `for` loop's view of an element made through a loan a store in
        // the loop flowed into the sequence's view isn't a view of what
        // that loan views: say what it is.)
        let flowed = std::mem::take(&mut *self.flowed.borrow_mut());
        out.extend(found.into_iter().zip(keep).filter(|(_, k)| *k).map(|((d, l, _), _)| {
            // (An error about no loan went by no flow: KF5.)
            if l == NO_LOAN {
                return d;
            }
            let ln = &self.loans[l as usize];
            if flowed.is_empty() || flowed.contains_key(&l) || !self.cfg.elem_sites.contains(&ln.site) || !self.ancestors_of(l).iter().any(|a| flowed.contains_key(a)) {
                // (Milestone LT1+, T6: where an error's loan went by a flow.)
                let at = flowed.get(&l).or_else(|| self.ancestors_of(l).iter().find_map(|a| flowed.get(a)));
                let Some(at) = at else { return d };
                let name = path_text(self.prog, self.f, &self.loans[l as usize].path);
                let mut d = d;
                for (sp, into) in at {
                    let note = match into {
                        // (The holder named only as where the view went: it
                        // may have been copied or overwritten since.)
                        Some(p) => format!("the view of `{name}` went into `{}` here (a store effect)", path_text(self.prog, self.f, p)),
                        None => format!("the view of `{name}` was stored here into what a writable view points to (a store effect), so it is in use as long as that is"),
                    };
                    d = d.note(Some(*sp), note);
                }
                return d;
            }
            let mut d = d;
            d.notes.retain(|(sp, n)| sp.is_some() || !(n.starts_with("while a view is in use") || n.starts_with("a function takes its view parameters") || n.contains("LD726")));
            d.helps.clear();
            d.msg = "this `for` loop's view of the next element is made through a view a store in the loop put there: klc can't tell the elements apart".to_string();
            d.note(None, "a store through the loop's view of an element (a setter's, or `x.f = ..`) goes into what the loop views, and the next element's view is made through it (a cost of plan §38.35, LD726)").help("loop over the indexes instead: `for i in 0..xs.len { xs[i].set(..); }` (or `xs[i].f = ..`)")
        }));
    }

    /// The class and part of the views the function returns (milestone
    /// V-b, plan §37.4.3, VB28, VB48), with respect to its view parameter
    /// `p` whose target is a view struct: held copy (every returned loan
    /// is `H_p` itself), held child (each descends from it), or place; the
    /// part, the common start of where the returned views lie in what `p`
    /// holds (None: it returns no view, ⊤). No errors are reported.
    pub fn classify(&mut self, src: usize) -> (crate::borrow::HeldClass, Option<(Vec<u32>, bool)>) {
        use crate::borrow::HeldClass;
        let states = self.fixpoint();
        for (b, st) in states.iter().enumerate() {
            let Some(st) = st else { continue };
            let mut st = st.clone();
            for i in 0..self.cfg.blocks[b].evs.len() {
                if let Ev::Ret(v, _) = &self.cfg.blocks[b].evs[i] {
                    let r = self.ret_class(&st, *v, src);
                    self.rets.borrow_mut().push(r);
                }
                self.step(&mut st, b, i, None);
            }
        }
        let mut class = HeldClass::Copy;
        let mut part: Option<(Vec<u32>, bool)> = None;
        for (c, p) in self.rets.borrow().iter() {
            class = class.min(c.clone());
            part = match (part, p) {
                (None, p) => p.clone(),
                (Some(a), None) => Some(a),
                (Some((a, ae)), Some((b, be))) => {
                    let n = a.iter().zip(b).take_while(|(x, y)| x == y).count();
                    Some((a[..n].to_vec(), ae && *be && n == a.len() && n == b.len()))
                }
            };
        }
        (class, part)
    }

    /// One returned view's class and part (`classify`).
    fn ret_class(&self, st: &State, v: Var, src: usize) -> (crate::borrow::HeldClass, Option<(Vec<u32>, bool)>) {
        use crate::borrow::HeldClass;
        let ls = st.get(v);
        if ls.is_empty() {
            return (HeldClass::Copy, None);
        }
        // (KF7: `src` is `p`, the source, and the class is judged
        // against its entry only, never another view parameter's: the
        // caller reads the class against that argument's held loans. An
        // elided signature took `held_loans`' first, a HashMap's, at random.)
        let held = self.held_loans.borrow();
        let Some((h, hv)) = held.get(&src) else { return (HeldClass::Place, Some((Vec::new(), false))) };
        let hv = *hv;
        let mut class = HeldClass::Copy;
        for &l in ls {
            if h.contains(&l) {
                continue;
            }
            if self.ancestors_of(l).iter().any(|a| h.contains(a)) {
                class = class.min(HeldClass::Child);
            } else {
                return (HeldClass::Place, Some((Vec::new(), false)));
            }
        }
        let part = match st.origin.get(&v) {
            Some((vid, path, exact)) if *vid == hv => (path.clone(), *exact),
            _ => (Vec::new(), false),
        };
        (class, Some(part))
    }

    /// The loans each variable may hold when each block starts (the
    /// forward dataflow, to a fixed point; None: unreachable).
    fn fixpoint(&mut self) -> Vec<Option<State>> {
        let n = self.cfg.blocks.len();
        let mut states: Vec<Option<State>> = vec![None; n];
        states[0] = Some(State::default());
        let order = crate::borrow::rpo(self.cfg);
        let mut work: BTreeSet<(usize, usize)> = [(order[0], 0)].into_iter().collect();
        while let Some((_, b)) = work.pop_first() {
            let mut st = states[b].clone().unwrap();
            for i in 0..self.cfg.blocks[b].evs.len() {
                self.step(&mut st, b, i, None);
            }
            for &s in &self.cfg.blocks[b].succ {
                // Only what live variables hold matters from here on.
                let live = &self.live_in[s];
                let mut out = st.clone();
                out.vars.retain(|v, _| live.contains(v));
                out.vids.retain(|v, _| live.contains(v));
                out.apart.retain(|h, ns| {
                    ns.retain(|n| live.contains(&n.0));
                    live.contains(&h.0) && !ns.is_empty()
                });
                out.eloans.retain(|h, _| live.contains(&h.0));
                out.taint.retain(|v, _| live.contains(v));
                out.inh.retain(|v| live.contains(v));
                out.origin.retain(|v, _| live.contains(v));
                out.vbid.retain(|v, _| live.contains(v));
                let changed = match &mut states[s] {
                    None => {
                        states[s] = Some(out);
                        true
                    }
                    Some(old) => {
                        let before = old.clone();
                        old.join(&out, s);
                        *old != before
                    }
                };
                if changed {
                    work.insert((order[s], s));
                }
            }
        }
        states
    }

    /// The places (`Ev::Mark`, by span: `lo`, `hi`) where moving each of `locals`
    /// conflicts with no view in use (milestone X's review, N1): where the
    /// drop warning's `drop(x);` may go as far as the loans go. A mark in
    /// code no way reaches allows nothing; a mark made more than once (in
    /// a deferred statement) only if every copy does.
    #[allow(dead_code)] // (milestone A5's escape fixes use it)
    pub fn allowed_moves(&mut self, locals: &[usize]) -> BTreeSet<(u32, u32, usize)> {
        let states = self.fixpoint();
        let mut ok: BTreeSet<(u32, u32, usize)> = BTreeSet::new();
        let mut bad: BTreeSet<(u32, u32, usize)> = BTreeSet::new();
        for (b, st) in states.iter().enumerate() {
            let marks: Vec<(usize, Span)> = self.cfg.blocks[b].evs.iter().enumerate().filter_map(|(i, e)| if let Ev::Mark(sp) = e { Some((i, *sp)) } else { None }).collect();
            if marks.is_empty() {
                continue;
            }
            let Some(st) = st else {
                bad.extend(marks.iter().flat_map(|(_, sp)| locals.iter().map(move |&l| (sp.lo, sp.hi, l))));
                continue;
            };
            let mut st = st.clone();
            let mut next = 0;
            for (i, sp) in marks {
                while next <= i {
                    self.step(&mut st, b, next, None);
                    next += 1;
                }
                let live = self.live_loans(&st, b, i, None);
                for &id in locals {
                    let path = Path { root: Root::Local(id), proj: Vec::new() };
                    let held = live.iter().any(|&l| {
                        let ln = &self.loans[l as usize];
                        ln.param.is_none() && overlap(&path, true, &ln.path, ln.approx)
                    });
                    if held { bad.insert((sp.lo, sp.hi, id)) } else { ok.insert((sp.lo, sp.hi, id)) };
                }
            }
        }
        ok.retain(|k| !bad.contains(k));
        ok
    }

    /// The loan of `path` made at `site` (made once, then the same).
    fn loan(&mut self, site: u32, path: Path, approx: bool, write: bool, parents: &BTreeSet<LoanId>, param: Option<usize>) -> LoanId {
        let key = (site, path.clone(), approx, write);
        if let Some(&id) = self.index.get(&key) {
            self.loans[id as usize].parents.extend(parents.iter().copied());
            return id;
        }
        let id = self.loans.len() as LoanId;
        let global_owner = matches!(path.root, Root::Global(_))
            && (path.proj.contains(&Proj::Deref) || owns(&path_ty(self.prog, self.f, &path), &self.prog.defs()));
        self.loans.push(Loan { site, path: path.clone(), approx, write, parents: parents.clone(), global_owner, param });
        self.index.insert(key, id);
        id
    }

    /// A split parameter's placeholders (milestone LT1b-2, plan §38.30.3
    /// R1, LD252): `Root::Held(id, k)` for each lifetime `k`, disjoint
    /// roots, each writable where `writes` says a leaf of its lifetime
    /// holds a writable view. (The first is V-b1's site.)
    fn split_loans(&mut self, id: usize, target: &Type, leaves: &[(Vec<u32>, u8)], writes: &dyn Fn(&Type) -> bool) -> [LoanId; 2] {
        let mut out = [0; 2];
        for (k, l) in out.iter_mut().enumerate() {
            let write = leaves.iter().any(|(p, j)| *j as usize == k && self.type_at(target, p).is_some_and(|t| writes(&t)));
            let site = if k == 0 { u32::MAX - id as u32 } else { u32::MAX - 500_000 - id as u32 };
            *l = self.loan(site, Path { root: Root::Held(id, k as u8), proj: Vec::new() }, false, write, &BTreeSet::new(), Some(id));
        }
        out
    }

    /// A split parameter's records seeded again (milestone LT1b-2, LD270;
    /// milestone LT1+, LT1p-10, the final verification's BLOCKER 1): leaf
    /// `k` holds its placeholder `ls[k]` and every other loan of the
    /// parameter's whole set, so a leaf's record includes everything a
    /// flow stored into it (into either leaf: fail closed, the path isn't
    /// kept).
    ///
    /// The audit of every place a split value's records are seeded or
    /// reset, against "a leaf's set includes everything stored into it":
    /// - `Ev::Param` (a split view or by-value parameter): its placeholders,
    ///   the function's start, nothing stored yet;
    /// - `Ev::Records` (a call's split result): the result's sets per
    ///   lifetime, R3;
    /// - `merge` after a call that may write the parameter (LD270): here,
    ///   with the flowed loans (it was placeholders only: a store before
    ///   the call was lost);
    /// - `flow` after a store, a swap, a `take` or a call routed by a
    ///   signature (F2): here, with `F` (it was placeholders only, m01,
    ///   m05, m10–m12);
    /// - `kill_holders` of a dead variable (TH), `Ev::Made` and
    ///   `Ev::ElemAssign` (a new value's records from its sources): not a
    ///   split parameter's re-seed; a local split holder is re-seeded from
    ///   its whole set (LD521, m06);
    /// - a join (`State::join`): each record is the union of both paths'.
    fn reseed(&self, st: &mut State, v: Var) {
        let Some((ty, ls)) = self.seeded.borrow().get(&v).cloned() else { return };
        let Some(leaves) = self.prog.split_leaves(&ty) else { return };
        let extra: BTreeSet<LoanId> = st.get(v).iter().copied().filter(|l| !ls.contains(l)).collect();
        let per: [BTreeSet<LoanId>; 2] = [extra.iter().copied().chain([ls[0]]).collect(), extra.iter().copied().chain([ls[1]]).collect()];
        self.seed(st, v, &ty, leaves, [&per[0], &per[1]]);
    }

    /// A split value's records (milestone LT1b-2, R1's seeding, LD257's
    /// `Ev::Records`, LD273): each leaf of lifetime `k` (a path of
    /// `leaves` in a value of type `ty`) holds `per[k]`; each part above a
    /// leaf the union of its children's; each other view holder of such a
    /// part an empty entry (it holds no view: every view is in a leaf), so
    /// that the family is complete.
    fn seed(&self, st: &mut State, dst: Var, ty: &Type, leaves: &[(Vec<u32>, u8)], per: [&BTreeSet<LoanId>; 2]) {
        let d = self.prog.defs();
        let mut entries: BTreeMap<Vec<u32>, BTreeSet<LoanId>> = BTreeMap::new();
        entries.insert(Vec::new(), BTreeSet::new());
        for (p, k) in leaves {
            for n in 0..=p.len() {
                // (A variant's first step isn't a holder: `[VARIANT | v, k]`.)
                if n > 0 && p[n - 1] & crate::borrow::VARIANT != 0 {
                    continue;
                }
                entries.entry(p[..n].to_vec()).or_default().extend(per[*k as usize].iter().copied());
            }
        }
        let nodes: Vec<Vec<u32>> = entries.keys().cloned().collect();
        for q in nodes {
            if leaves.iter().any(|(p, _)| *p == q) {
                continue;
            }
            if let Some(t @ Type::Struct(sid)) = self.type_at(ty, &q)
                && crate::types::tuple_like(&t, &d)
            {
                for (c, (_, ft)) in self.prog.structs[sid].fields.iter().enumerate() {
                    let cp: Vec<u32> = q.iter().copied().chain([c as u32]).collect();
                    if crate::types::view_like(ft, &d) && !entries.contains_key(&cp) {
                        entries.insert(cp, BTreeSet::new());
                    }
                }
            }
        }
        for (q, ls) in entries {
            st.eloans.insert((dst, q), ls);
        }
    }

    /// The records of `s` at the path `q` (milestone LT1b-2, R2): the
    /// entry at its longest prefix that has one, or all of `s`'s loans.
    fn rec(&self, st: &State, s: Var, q: &[u32]) -> BTreeSet<LoanId> {
        for n in (0..=q.len()).rev() {
            if let Some(e) = st.eloans.get(&(s, q[..n].to_vec())) {
                return e.clone();
            }
        }
        st.get(s).clone()
    }

    /// The paths a place covers: each with the loans it goes through (none
    /// for a path from a variable), whether it is cut short.
    fn resolve(&self, st: &State, place: &Place) -> Vec<(Path, bool, Option<LoanId>)> {
        match place {
            Place::Path(p) => vec![(p.clone(), false, None)],
            Place::View(v, proj) => st.get(*v)
                .iter()
                .map(|&l| {
                    let ln = &self.loans[l as usize];
                    let (path, approx) = extend(&ln.path, ln.approx, proj);
                    (path, approx, Some(l))
                })
                .collect(),
            Place::Untracked => Vec::new(),
        }
    }

    /// `l` and all the loans it was made through.
    fn ancestors(&self, l: LoanId, out: &mut BTreeSet<LoanId>) {
        if out.insert(l) {
            for &p in &self.loans[l as usize].parents {
                self.ancestors(p, out);
            }
        }
    }

    fn step(&mut self, st: &mut State, b: usize, i: usize, out: Option<&mut Vec<Found>>) {
        self.step_inner(st, b, i, out);
        // (Milestone TH: the facts of the variables no later event reads,
        // as at the block's end.)
        for &v in &self.th_dead[b][i] {
            st.kill_holders(v, |_| false);
            st.taint.remove(&v);
            st.inh.remove(&v);
        }
    }

    fn step_inner(&mut self, st: &mut State, b: usize, i: usize, out: Option<&mut Vec<Found>>) {
        let cfg = self.cfg;
        let ev = &cfg.blocks[b].evs[i];
        // A variable set here: views made from it before are stale now,
        // and the variable itself is fresh.
        if let Ev::Borrow { dst, .. } | Ev::Copy { dst, .. } | Ev::Clear(dst) | Ev::Param(dst, _) | Ev::ParamPart(dst, _, _) | Ev::ParamHeld(dst, _, _) = ev {
            st.stale.remove(dst);
            if let Some(made) = self.made_from.get(dst) {
                st.stale.extend(made.iter().copied());
            }
        }
        // The value the variable set here holds: a copy of one variable's
        // is that value (LH5).
        let new_vid = match ev {
            Ev::Copy { srcs, .. } if srcs.len() == 1 => st.vids.get(&srcs[0]).copied(),
            _ => None,
        };
        if let Ev::Borrow { dst, .. } | Ev::Copy { dst, .. } | Ev::Clear(dst) | Ev::Param(dst, _) | Ev::ParamPart(dst, _, _) | Ev::ParamHeld(dst, _, _) = ev {
            st.vids.insert(*dst, new_vid.unwrap_or(Vid::At(b as u32, i as u32)));
        }
        if out.is_some() {
            self.fire(st, b, i);
        }
        self.origin_step(st, b, i);
        // (V-b's values, Vbf-22: a copy of one variable is its value, as in
        // `vids`, unless an `Ev::Part`, `Ev::Made` or `Ev::Fresh` after it
        // says it isn't; anything else set here is a value made here.)
        match ev {
            Ev::Copy { dst, srcs } if srcs.len() == 1 => {
                if srcs[0] != *dst {
                    let x = st.vbid.get(&srcs[0]).copied().unwrap_or(Vid::At(b as u32, i as u32));
                    st.vbid.insert(*dst, x);
                }
            }
            Ev::Borrow { dst, .. } | Ev::Copy { dst, .. } | Ev::Clear(dst) | Ev::Param(dst, _) | Ev::ParamPart(dst, _, _) | Ev::ParamHeld(dst, _, _) | Ev::Part { dst, .. } | Ev::Made { dst, .. } | Ev::Fresh(dst) => {
                st.vbid.insert(*dst, Vid::At(b as u32, i as u32));
            }
            _ => {}
        }
        self.parts_step(st, b, i);
        // Milestone LT1b-2 (plan §38.30.3 R2, LD269): a part read of a split
        // value, of one lifetime: its loans narrowed to the records of that
        // lifetime's leaves in what TH's transfer read (after its redirect),
        // its own entries with them.
        if let Ev::Part { dst, src, narrow: Some(paths), .. } = ev {
            let s = *self.th_direct.get(&(b, i)).unwrap_or(src);
            let mut keep: BTreeSet<LoanId> = BTreeSet::new();
            for q in paths {
                keep.extend(self.rec(st, s, q));
            }
            let new: BTreeSet<LoanId> = st.get(*dst).intersection(&keep).copied().collect();
            st.set(*dst, new.clone());
            for (_, ls) in st.eloans.range_mut((*dst, Vec::new())..).take_while(|(h, _)| h.0 == *dst) {
                ls.retain(|l| new.contains(l));
            }
        }
        // (A call's result of a split type: its records per lifetime, R3.)
        if let Ev::Records { dst, ty, per } = ev
            && let Some(leaves) = self.prog.split_leaves(ty)
        {
            let (a, c) = (st.get(per[0]).clone(), st.get(per[1]).clone());
            self.seed(st, *dst, ty, leaves, [&a, &c]);
        }
        let check = out.is_some();
        let mut errs: Vec<Found> = Vec::new();
        match ev {
            Ev::Borrow { dst, site, place, write, span, reserved, opaque, clamp, .. } => {
                if check {
                    let acc = if *write && !*reserved { Acc::Write(Doing::BorrowWrite) } else { Acc::Read };
                    self.clamp.set(*clamp);
                    self.conflicts(st, b, i, place, acc, *span, Some(*dst), &mut errs);
                    self.clamp.set(false);
                }
                let mut new = BTreeSet::new();
                for (path, approx, via) in self.resolve(st, place) {
                    let parents: BTreeSet<LoanId> = via.into_iter().collect();
                    // (Milestone LT2w, LD675: no writable view through a
                    // read-only loan.)
                    let down = via.is_some_and(|p| (*clamp && !self.loans[p as usize].write) || self.clamped_ro.borrow().contains(&p));
                    let l = self.loan(*site, path, approx || *opaque, *write && !down, &parents, None);
                    if down && *write {
                        self.clamped_ro.borrow_mut().insert(l);
                    }
                    new.insert(l);
                    // A reservation covers the new loan only: the writable
                    // view it is made through is already in use, and stays
                    // so until the call (plan §29).
                    if *reserved && via.is_some_and(|p| self.loans[p as usize].write && !st.reserved.contains(&p)) {
                        let from = match place {
                            Place::View(v, _) => st.vids.get(v).copied(),
                            _ => None,
                        };
                        st.held.insert(l, from);
                    }
                }
                if *reserved {
                    st.reserved.extend(new.iter().copied());
                }
                st.set(*dst, new);
            }
            Ev::Copy { dst, srcs } => {
                let mut new = BTreeSet::new();
                for s in srcs {
                    new.extend(st.get(*s).iter().copied());
                }
                st.set(*dst, new);
            }
            Ev::Clear(dst) => st.set(*dst, BTreeSet::new()),
            // What the view struct a view parameter points to holds
            // (milestone V-b, plan §37.4.2): `H_p`, writable when the
            // parameter is and the struct holds a writable view (VB52,
            // VB59); a parameter's loan, the caller lent it.
            Ev::ParamHeld(dst, id, field) => {
                let d = self.prog.defs();
                let pt = match field {
                    None => self.f.locals[*id].ty.clone(),
                    Some(k) => match &self.f.locals[*id].ty {
                        crate::types::Type::Struct(cid) => self.prog.structs[*cid].fields.get(*k as usize).map_or(crate::types::Type::Error, |f| f.1.clone()),
                        _ => crate::types::Type::Error,
                    },
                };
                let write = matches!(pt, crate::types::Type::Ptr(_, crate::types::View::Mut)) && crate::types::viewed_struct(&pt, &d).is_some_and(|t| crate::types::holds_writable(&t, &d));
                // (Milestone LT1b-2, R1, LD252: a split view parameter's
                // placeholders, one per lifetime, each writable where its
                // lifetime's leaves hold a writable view; its records
                // seeded.)
                let prog = self.prog;
                if field.is_none()
                    && let Some((true, target, leaves)) = prog.split_ty(&pt)
                {
                    let mutv = matches!(pt, crate::types::Type::Ptr(_, crate::types::View::Mut));
                    let ls = self.split_loans(*id, &target, leaves, &|t| mutv && crate::types::holds_writable(t, &d));
                    st.set(*dst, ls.iter().copied().collect());
                    self.held_loans.borrow_mut().insert(*id, (ls.iter().copied().collect(), Vid::At(b as u32, i as u32)));
                    self.seeded.borrow_mut().insert(*dst, (target.clone(), ls));
                    self.seed(st, *dst, &target, leaves, [&[ls[0]].into_iter().collect(), &[ls[1]].into_iter().collect()]);
                } else {
                    let proj = field.map(|k| vec![Proj::Field(k)]).unwrap_or_default();
                    let site = match field {
                        None => u32::MAX - *id as u32,
                        Some(k) => u32::MAX - 1_000_000 - (*id as u32) * 1024 - *k,
                    };
                    let l = self.loan(site, Path { root: Root::Held(*id, 0), proj }, false, write, &BTreeSet::new(), Some(*id));
                    st.set(*dst, [l].into_iter().collect());
                    if field.is_none() {
                        self.held_loans.borrow_mut().insert(*id, ([l].into_iter().collect(), Vid::At(b as u32, i as u32)));
                    }
                }
            }
            Ev::HeldWrite { new, via, path, span, dest, src, holder, ty, leaf, static_only, target, view } if check => {
                self.last_flow.set(false);
                if let Some(e) = self.held_write(st, *new, *via, path, leaf.as_deref(), *span, dest, src.as_deref(), holder, ty, *static_only, target.as_ref(), *view) {
                    errs.push(e);
                }
            }
            Ev::HeldUnknown(span, ty, owner) if check => {
                let advice = if *owner { "put the box in a `var` first" } else { "copy the struct into a local first" };
                let mut d = Diag::error(*span, format!("klc can't tell what this `{ty}` holds here: {advice}"))
                    .note(None, "a view of a view struct carries the loans of what the struct holds; klc couldn't find them for this view, so it refuses the use rather than guess");
                if cfg!(debug_assertions) {
                    d = d.note(None, "(a klc bug in this debug build: every view of a view struct should have its held loans, plan §37.4.2)");
                }
                errs.push((d, NO_LOAN, 4));
            }
            // (Milestone LT1b-2, R1: a split by-value parameter's
            // placeholders, one per lifetime, in place of its own loan:
            // what a by-value struct holds is what its views view.)
            Ev::Param(dst, id) if self.prog.split_ty(&self.f.locals[*id].ty).is_some_and(|x| !x.0) => {
                let d = self.prog.defs();
                let prog = self.prog;
                let (_, target, leaves) = prog.split_ty(&self.f.locals[*id].ty).unwrap();
                let ls = self.split_loans(*id, &target, leaves, &|t| crate::types::view_writes(t, &d));
                st.set(*dst, ls.iter().copied().collect());
                self.seeded.borrow_mut().insert(*dst, (target.clone(), ls));
                self.seed(st, *dst, &target, leaves, [&[ls[0]].into_iter().collect(), &[ls[1]].into_iter().collect()]);
            }
            Ev::Param(dst, id) => {
                let write = crate::types::view_writes(&self.f.locals[*id].ty, &self.prog.defs());
                let l = self.loan(u32::MAX - *id as u32, Path { root: Root::Param(*id), proj: Vec::new() }, false, write, &BTreeSet::new(), Some(*id));
                st.set(*dst, [l].into_iter().collect());
            }
            // A view closure's capture (milestone J): what that capture
            // views, a part of what the receiver's views point to.
            Ev::ParamPart(dst, id, k) => {
                let d = self.prog.defs();
                let ft = match &self.f.locals[*id].ty {
                    crate::types::Type::Struct(cid) => self.prog.structs[*cid].fields.get(*k as usize).map(|f| f.1.clone()),
                    _ => None,
                };
                let write = ft.as_ref().is_some_and(|t| crate::types::view_writes(t, &d));
                let site = u32::MAX - 1_000_000 - (*id as u32) * 1024 - *k;
                let l = self.loan(site, Path { root: Root::Param(*id), proj: vec![Proj::Field(*k)] }, false, write, &BTreeSet::new(), Some(*id));
                st.set(*dst, [l].into_iter().collect());
            }
            Ev::Activate(v, span, check_it) => {
                let mine: Vec<LoanId> = st.get(*v).iter().copied().filter(|l| st.reserved.contains(l)).collect();
                for l in &mine {
                    st.reserved.remove(l);
                    st.held.remove(l);
                }
                if check && *check_it {
                    for l in mine.iter().copied().filter(|&l| self.loans[l as usize].write) {
                        let ln = &self.loans[l as usize];
                        let exempt = self.ancestors_of(l);
                        let (path, approx) = (ln.path.clone(), ln.approx);
                        let live = self.live_loans(st, b, i, None);
                        self.conflict_at(st, b, i, &live, &path, approx, &exempt, &exempt, &BTreeSet::new(), &|_| false, Acc::Write(Doing::Lend), *span, &mut errs);
                    }
                }
            }
            Ev::Read { place, span, deep, .. } if check => {
                self.conflicts(st, b, i, place, if *deep { Acc::Read } else { Acc::Shallow }, *span, None, &mut errs);
            }
            Ev::Write { place, span, what, .. } if check => {
                let d = match what {
                    WriteKind::Assign => Doing::Assign,
                    WriteKind::Append => Doing::Append,
                    WriteKind::Take | WriteKind::Swap => Doing::Change,
                    WriteKind::Lend | WriteKind::LendHeld => Doing::Lend,
                    WriteKind::Rebind => Doing::Rebind,
                    WriteKind::GuardEnd => Doing::GuardEnd,
                    WriteKind::Remake => Doing::Remake,
                    WriteKind::Drop(at) => Doing::Drop(*at),
                };
                // A view instance given to a call (milestone V-a): a write
                // through each writable loan it holds, a read through each
                // read-only one.
                if *what == WriteKind::LendHeld
                    && let Place::View(v, _) = place
                {
                    for l in st.get(*v).clone() {
                        let acc = if self.loans[l as usize].write { Acc::Write(d) } else { Acc::Read };
                        self.only.set(Some(l));
                        self.conflicts(st, b, i, place, acc, *span, None, &mut errs);
                        self.only.set(None);
                        if !errs.is_empty() {
                            break;
                        }
                    }
                } else {
                    self.conflicts(st, b, i, place, Acc::Write(d), *span, None, &mut errs);
                }
            }
            Ev::Move { place, span, free, .. } if check => {
                let d = if *free { Doing::Free } else { Doing::Move };
                self.conflicts(st, b, i, place, Acc::Write(d), *span, None, &mut errs);
            }
            Ev::Call(span, name) if check => self.across_call(st, b, i, *span, name, &mut errs),
            // An automatic drop that runs a user `Drop` (milestone A, B1).
            // A view struct's drop that runs code (milestone V-b, VB56):
            // a `LendHeld` of its loans, where it drops something.
            Ev::Drop { id, span, call, held: Some(v), .. } if check && self.live_drops.contains(id) => {
                let place = Place::View(*v, Vec::new());
                for l in st.get(*v).clone() {
                    let acc = if self.loans[l as usize].write { Acc::Write(Doing::Lend) } else { Acc::Read };
                    self.only.set(Some(l));
                    self.conflicts(st, b, i, &place, acc, *span, None, &mut errs);
                    self.only.set(None);
                    if !errs.is_empty() {
                        break;
                    }
                }
                if let Some(name) = call {
                    self.across_call(st, b, i, *span, name, &mut errs);
                }
            }
            Ev::Drop { id, span, call: Some(name), .. } if check && self.live_drops.contains(id) => self.across_call(st, b, i, *span, name, &mut errs),
            Ev::Ret(v, span) if check => self.returned(st, *v, *span, &mut errs),
            Ev::Static(v, span, head) if check => self.static_arg(st, *v, *span, head, &mut errs),
            Ev::Confine(v, span, head) if check => self.confine(st, *v, *span, head, &mut errs),
            Ev::Args(args, span) if check => self.apart(st, args, *span, &mut errs),
            Ev::Captures(caps, span) if check => self.apart_captures(st, caps, *span, &mut errs),
            Ev::Elems(elems, span) if check => self.apart_elems(st, elems, *span, &mut errs),
            // (Milestone LT-S, LD69, LD73: a store inside a leaf, checked
            // apart from the leaf and its siblings unconditionally, refused
            // where it is made.)
            Ev::ElemAssign { new, old, ty, at, others, leaves, span, name, in_leaf: true, .. } if check => {
                if let Some(e) = self.leaf_store(st, *new, *old, ty, at, others, leaves, *span, name) {
                    errs.push(e);
                }
            }
            Ev::ElemAssign { new, old, ty, at, others, leaves, write, span, name, .. } if check && *write => self.apart_elem_assign(st, b, i, *new, *old, ty, at, others, leaves, *span, name),
            Ev::Apart(a, b, span) if check => self.apart_swap(st, *a, *b, *span, &mut errs),
            Ev::Merge { lent } => self.merge(st, lent),
            // (Milestone LT1+, F2: a store's flow only where F1 made it one.)
            Ev::Flow { lent, from, span, store, callee } => {
                let apply = !*store || (i > 0 && self.store_is_flow(st, &cfg.blocks[b].evs[i - 1]));
                // (`store_is_flow` repeats `held_write`'s decision: they agree.)
                debug_assert!(!check || !*store || apply == self.last_flow.get(), "LT1+: store_is_flow and held_write disagree");
                if apply && let Some(e) = self.flow(st, lent, from, &cfg.held_pairs, *span, *store, callee.as_deref(), check) {
                    errs.push(e);
                }
            }
            _ => {}
        }
        if let Some(out) = out {
            out.extend(errs);
        }
    }

    /// After a call of an xpart function (milestone LT1x, plan §38.28, R4,
    /// LD150): the callee may have moved read-only views between the parts
    /// of anything it was lent, so every per-path record (`eloans`, TH's
    /// facts) about that memory is forgotten. The lent closure Λ is the
    /// lent variables' loans, closed through the locals its loans are
    /// rooted at (each such local is marked, and its loans join Λ);
    /// forgotten are the marked locals' records and those of every variable
    /// holding a loan that meets Λ (in it, below one of it, or above one).
    /// Loan sets, `taint`, `inh`, origins and values stay (§38.28.3 item 2:
    /// the sets are unions no permutation inside a read-only target makes
    /// stale), and so does every record of a variable that meets nothing.
    fn merge(&self, st: &mut State, lent: &[Var]) {
        let mut lam: BTreeSet<LoanId> = BTreeSet::new();
        for &v in lent {
            lam.extend(st.get(v).iter().copied());
        }
        let mut marked: BTreeSet<Var> = BTreeSet::new();
        loop {
            let mut more: BTreeSet<LoanId> = BTreeSet::new();
            for &l in &lam {
                if let Root::Local(id) = self.loans[l as usize].path.root
                    && let Some(Some(v)) = self.cfg.local_var.get(id)
                    && marked.insert(*v)
                {
                    more.extend(st.get(*v).iter().copied().filter(|x| !lam.contains(x)));
                }
            }
            if more.is_empty() {
                break;
            }
            lam.extend(more);
        }
        // (A loan meets Λ: it is in Λ, or an ancestor of one in Λ, or one of
        // its own ancestors is in Λ.)
        let mut above: BTreeSet<LoanId> = BTreeSet::new();
        for &l in &lam {
            above.extend(self.ancestors_of(l).iter().copied());
        }
        let meets = |l: LoanId| above.contains(&l) || self.ancestors_of(l).iter().any(|a| lam.contains(a));
        let mut gone: BTreeSet<Var> = marked;
        for (v, ls) in &st.vars {
            if ls.iter().any(|&l| meets(l)) {
                gone.insert(*v);
            }
        }
        #[cfg(test)]
        MERGE_TRACE.with(|t| t.borrow_mut().push((self.f.name.clone(), gone.iter().filter_map(|v| self.cfg.local_var.iter().position(|x| *x == Some(*v)).map(|id| self.f.locals[id].name.clone())).collect())));
        for v in gone {
            st.kill_holders(v, |_| false);
            // (Milestone LT1b-2, LD270: a split parameter's records, true
            // after any call by LD267's argument, are seeded again; with
            // what flows stored there before, LT1p-10.)
            self.reseed(st, v);
        }
    }

    /// `Ev::Flow`'s transfer (milestone LT1+, plan §38.35 F2, F5): the
    /// write closure `Λw` from `lent`'s writable loans (each local place
    /// that can hold views, and the writable loans that local holds; the
    /// parameters' targets; unknown roots), then `F` (what `from` holds)
    /// joins every variable that may read a marked place (its local, a
    /// variable holding a loan of it or of a parameter root, and `held`'s
    /// snapshots of those), whose records are forgotten with the merge's.
    /// A parameter root is F5's: at a call, `F` must live for what that
    /// parameter points to, and the function flows; an unknown root
    /// refuses a non-empty `F`.
    #[allow(clippy::too_many_arguments)]
    fn flow(&self, st: &mut State, lent: &[Var], from: &[Var], held: &[(Var, Var)], span: Span, store: bool, callee: Option<&str>, check: bool) -> Option<Found> {
        let d = self.prog.defs();
        let mut f_loans: BTreeSet<LoanId> = BTreeSet::new();
        for &v in from {
            f_loans.extend(st.get(v).iter().copied());
        }
        // Λw
        let mut todo: Vec<LoanId> = Vec::new();
        for &v in lent {
            todo.extend(st.get(v).iter().copied().filter(|&l| self.loans[l as usize].write));
        }
        let mut seen: BTreeSet<LoanId> = BTreeSet::new();
        let mut marked: Vec<Path> = Vec::new();
        let mut marked_vars: BTreeSet<Var> = BTreeSet::new();
        let mut params: BTreeSet<usize> = BTreeSet::new();
        // (Each parameter root's field path below its target, for F5's
        // labels: None where a step isn't a field, the root is a held
        // view, or two loans reach it by different paths: every label.
        // The final verification's MINOR 3, b11.)
        let mut param_paths: BTreeMap<usize, Option<Vec<u32>>> = BTreeMap::new();
        let mut unknown = false;
        while let Some(l) = todo.pop() {
            if !seen.insert(l) {
                continue;
            }
            let path = self.loans[l as usize].path.clone();
            let holds = |t: &Type| crate::types::view_like(t, &d) || crate::types::holds_held(t, &d) || *t == Type::Str;
            match path.root {
                Root::Local(id) => {
                    if !holds(&crate::borrow::path_ty(self.prog, self.f, &path)) {
                        continue;
                    }
                    marked.push(path.clone());
                    if let Some(Some(v)) = self.cfg.local_var.get(id)
                        && marked_vars.insert(*v)
                    {
                        todo.extend(st.get(*v).iter().copied().filter(|&m| self.loans[m as usize].write));
                    }
                }
                Root::Param(q) | Root::Held(q, _) => {
                    params.insert(q);
                    let fp: Option<Vec<u32>> = match path.root {
                        Root::Param(_) => path.proj.iter().map(|p| if let Proj::Field(k) = p { Some(*k) } else { None }).collect(),
                        _ => None,
                    };
                    match param_paths.get(&q) {
                        Some(old) if *old != fp => {
                            param_paths.insert(q, None);
                        }
                        Some(_) => {}
                        None => {
                            param_paths.insert(q, fp);
                        }
                    }
                }
                Root::Temp(_) | Root::Global(_) => {
                    if holds(&crate::borrow::path_ty(self.prog, self.f, &path)) {
                        unknown = true;
                    }
                }
            }
        }
        // U
        let mut u: BTreeSet<Var> = marked_vars.clone();
        for (v, ls) in &st.vars {
            if ls.iter().any(|&m| {
                let p = &self.loans[m as usize].path;
                marked.iter().any(|x| overlap(x, true, p, false)) || matches!(p.root, Root::Param(q) | Root::Held(q, _) if params.contains(&q))
            }) {
                u.insert(*v);
            }
        }
        for (v, h) in held {
            if u.contains(v) {
                u.insert(*h);
            }
        }
        // (A view's place variable keeps its place loans: the view points
        // where it did, the built review's MINOR 2.)
        u.retain(|v| !self.cfg.place_vars.contains(v));
        // F2 step 3 (LD536, debug builds): a new writable loan joins no
        // marked holder that already holds a writable view of an
        // overlapping place (`Ev::Args` kept them apart at the call).
        #[cfg(debug_assertions)]
        for &v in &marked_vars {
            let had = st.get(v);
            for &n in f_loans.iter().filter(|&&n| self.loans[n as usize].write && !had.contains(&n)) {
                let np = &self.loans[n as usize].path;
                let clash = had.iter().any(|&o| {
                    let op = &self.loans[o as usize];
                    op.write && o != n && !self.ancestors_of(n).contains(&o) && !self.ancestors_of(o).contains(&n) && (overlap(np, true, &op.path, op.approx) || overlap(&op.path, true, np, false))
                });
                debug_assert!(!clash, "LT1+, F2 step 3 (LD536): a flow puts a writable view into a holder that already holds one of an overlapping place");
            }
        }
        #[cfg(test)]
        FLOW_TRACE.with(|t| t.borrow_mut().push((self.f.name.clone(), marked_vars.iter().filter_map(|v| self.cfg.local_var.iter().position(|x| *x == Some(*v)).map(|id| self.f.locals[id].name.clone())).collect(), params.iter().map(|&q| self.f.locals[q].name.clone()).collect())));
        if !f_loans.is_empty() {
            for &v in &u {
                let mut s2 = st.get(v).clone();
                s2.extend(f_loans.iter().copied());
                st.set(v, s2);
            }
        }
        self.merge(st, lent);
        for v in u {
            st.kill_holders(v, |_| false);
            self.reseed(st, v);
        }
        // (The built review's NIT 9: a call that flows nothing into a
        // parameter doesn't make its function flow. LT1p-13: a flow of
        // only what the destinations hold already still marks it, since a
        // split parameter's held snapshot holds both leaves' placeholders,
        // and a move across its leaves is a store the caller must follow,
        // n10_eq, n13; c17, d05 are costs, LD730.)
        if !params.is_empty() && !f_loans.is_empty() {
            self.flows.set(true);
        }
        if check {
            let mut fl = self.flowed.borrow_mut();
            for &n in &f_loans {
                let at = (span, (marked.len() == 1).then(|| marked[0].clone()));
                let e = fl.entry(n).or_default();
                if e.len() < 4 && !e.contains(&at) {
                    e.push(at);
                }
            }
        }
        if !check || store {
            return None;
        }
        let what = callee.map_or_else(|| "this call".to_string(), |c| format!("`{c}`"));
        if unknown && !f_loans.is_empty() {
            let l = f_loans.iter().next().copied().unwrap_or(NO_LOAN);
            return Some((
                {
                    let d = Diag::error(span, format!("{what} stores views where klc can't tell where they would be kept"))
                        .note(None, "a store effect (plan §38.35, F5) goes into what the call's writable view points to; here that is a temporary or a global, which klc doesn't follow")
                        .help("keep the struct in a local variable");
                    // (No program is known to reach it: a temporary can't be
                    // lent writably, a global holds no view; the built
                    // review's MINOR 4.)
                    if cfg!(debug_assertions) { d.note(None, "(a klc bug in this debug build: no program should reach LD507's refusal)") } else { d }
                },
                l,
                4,
            ));
        }
        if params.is_empty() {
            return None;
        }
        if !self.plain_fn() {
            let l = f_loans.iter().next().copied().unwrap_or(NO_LOAN);
            return Some((
                Diag::error(span, format!("{what} stores views into what this function's parameter points to, which its callers can't see here"))
                    .note(None, "only a plain function may store into its parameters' targets (not a closure, a trait's method or an exported function): its direct callers follow the store (plan §38.35, F5)"),
                l,
                4,
            ));
        }
        for &m in &f_loans {
            let ok = params.iter().all(|&q| match (self.placeholder_labels(m), self.target_labels(q, param_paths.get(&q).cloned().flatten().as_deref().unwrap_or(&[]))) {
                (Some(ls), Some(dest)) => self.outlive_all(&ls, &dest),
                _ => false,
            });
            if !ok {
                let ln = &self.loans[m as usize];
                let pname = params.iter().next().map_or_else(String::new, |&q| self.f.locals[q].name.clone());
                let (src, tail) = match ln.path.root {
                    Root::Local(id) => (format!("a view of `{}` (a local of this function)", self.f.locals[id].name), ""),
                    Root::Param(q) | Root::Held(q, _) if !ln.parents.is_empty() || !ln.path.proj.is_empty() => (format!("a view made through `{}`", self.f.locals[q].name), ""),
                    Root::Param(q) | Root::Held(q, _) => (format!("`{}`'s views", self.f.locals[q].name), ", which they aren't known to outlive"),
                    _ => ("a view klc can't follow".to_string(), ""),
                };
                return Some((
                    Diag::error(span, format!("{what} stores {src} into what `{pname}` points to{tail}"))
                        .note(None, format!("what `{pname}` points to outlives this function, so a view stored there must live as long: a copy of a parameter's view whose lifetime outlives it (plan §38.35, F5)"))
                        .help(format!("name the lifetime: give the parameter the lifetime of what `{pname}` holds")),
                    m,
                    4,
                ));
            }
        }
        None
    }

    /// Where the views of the variable set at event `i` of block `b` lie
    /// (milestone V-b, `State::origin`).
    fn origin_step(&self, st: &mut State, b: usize, i: usize) {
        let ev = &self.cfg.blocks[b].evs[i];
        // (Vbf-22: the value made here is new; an origin naming the one
        // made here before is an earlier turn's.)
        let here = Vid::At(b as u32, i as u32);
        st.origin.retain(|_, o| o.0 != here);
        match ev {
            Ev::Copy { dst, srcs } => {
                let mut acc: Option<(Vid, Vec<u32>, bool)> = None;
                let mut ok = true;
                for s in srcs {
                    match st.origin.get(s) {
                        // (A static value lies anywhere.)
                        None if st.get(*s).is_empty() => {}
                        None => {
                            ok = false;
                            break;
                        }
                        Some(o) => {
                            acc = match acc {
                                None => Some(o.clone()),
                                // (Within the common start; no longer that part
                                // itself, so not exact: a part of it isn't
                                // the holder's part at the longer path.)
                                Some(a) if a.0 == o.0 => {
                                    let n = a.1.iter().zip(&o.1).take_while(|(x, y)| x == y).count();
                                    Some((a.0, a.1[..n].to_vec(), false))
                                }
                                Some(_) => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                    }
                }
                match acc {
                    Some(a) if ok => {
                        st.origin.insert(*dst, a);
                    }
                    _ => {
                        st.origin.remove(dst);
                    }
                }
            }
            Ev::Part { dst, src, path, exact, .. } => {
                let base = self.whole_origin(st, *src);
                match base {
                    Some((vid, mut p, ex)) => {
                        let ex = ex && *exact;
                        if base_exact(&p, ex) {
                            p.extend(path.iter().copied());
                        }
                        st.origin.insert(*dst, (vid, p, ex));
                    }
                    None => {
                        st.origin.remove(dst);
                    }
                }
            }
            Ev::Borrow { dst, .. } | Ev::Clear(dst) | Ev::Param(dst, _) | Ev::ParamPart(dst, _, _) | Ev::ParamHeld(dst, _, _) => {
                st.origin.remove(dst);
            }
            // A value made of views (a literal, a variant): within where
            // they are, not one of the holder's parts itself.
            // (Vbf-22: and a value that isn't its source's, made of it.)
            Ev::Made { dst, .. } | Ev::Fresh(dst) => {
                if let Some(o) = st.origin.get_mut(dst) {
                    o.2 = false;
                }
            }
            _ => {}
        }
    }

    /// Where the views of `v` lie (milestone V-b): its `origin`, or else
    /// all of its own value (`State::vbid`, Vbf-21, Vbf-22). None: unknown
    /// (VB45 then fails closed).
    fn whole_origin(&self, st: &State, v: Var) -> Option<(Vid, Vec<u32>, bool)> {
        if let Some(o) = st.origin.get(&v) {
            return Some(o.clone());
        }
        st.vbid.get(&v).map(|x| (*x, Vec::new(), true))
    }

    /// A view field written through a view of a view struct (milestone
    /// V-b, plan §37.5.2, VB6 as VB45 narrows it): the new value must hold
    /// no loans (static), or be a copy or reslice of what `via` (the view's
    /// `held_of`) holds at `path`: each of its loans one of `via`'s, and
    /// its views within that part.
    #[allow(clippy::too_many_arguments)]
    fn held_write(&self, st: &State, new: Option<Var>, via: Var, path: &[u32], leaf: Option<&[u32]>, span: Span, dest: &str, src: Option<&str>, holder: &str, ty: &str, static_only: bool, target: Option<&Type>, view: Option<Var>) -> Option<Found> {
        let n = new?;
        let nl = st.get(n);
        if nl.is_empty() {
            return None;
        }
        // (Milestone LT-S, rule 3, LD46: through a view, an owner takes only
        // static values.)
        if static_only {
            // (Milestone LT1+, F7, LD514: through a view of an owner, a flow
            // F1 accepts.)
            if self.flow_case(st, n, via, view, path, target) {
                self.last_flow.set(true);
                return None;
            }
            let what = match src {
                Some(t) => format!("`{t}`"),
                None => "this view".to_string(),
            };
            let l = nl.iter().next().copied().unwrap_or(NO_LOAN);
            return Some((
                Diag::error(span, format!("can't store {what} in `{dest}` through `{holder}`: through a view, a `{ty}` may only take static values"))
                    .note(None, format!("the views `{dest}` holds are what whoever lent `{holder}` knows of; a view stored through `{holder}` would outlive what it views without them knowing (a setter's value must live as long as what it is stored in: name its lifetime as the owner's, `x: S<'a>`)"))
                    .help("store into the owner where it is a local variable; through a view, store only static values (a view from elsewhere: name its lifetime as the owner's, `x: S<'a>`)"),
                l,
                4,
            ));
        }
        let subset = nl.is_subset(st.get(via));
        if self.store_back(st, n, via, path, leaf) {
            return None;
        }
        // (Milestone LT1x, R1, LD158: tried only where Vbf-23 refuses; a
        // refusal keeps LT1's error and gains one note.)
        let xnote = match self.cross_part(st, n, via, path, dest, src, holder, ty, target) {
            Ok(()) => {
                self.cross.set(true);
                return None;
            }
            Err(note) => note,
        };
        // (Milestone LT1+, F1: tried only where Vbf-23 and R1 refuse; a
        // refusal keeps main's texts, LD535.)
        if self.flow_case(st, n, via, view, path, target) {
            self.last_flow.set(true);
            return None;
        }
        let what = match src {
            Some(t) => format!("`{t}`"),
            None => "this view".to_string(),
        };
        // R6's note for a value klc's library made from what the holder
        // holds (milestone LT3b, M9, LD471): an admitted call's result (R5's
        // child, by `r5_sites`), among the value's loans or their
        // ancestors, whose parents are all the via's. Else none (fail
        // closed: a child of another parameter's loans, the review's m9).
        let xnote = xnote.or_else(|| {
            let via_loans = st.get(via);
            let mut seen: BTreeSet<LoanId> = BTreeSet::new();
            for &l in st.get(n) {
                seen.extend(self.ancestors_of(l).iter().copied());
            }
            let m = seen.into_iter().find(|&m| {
                let ln = &self.loans[m as usize];
                // (Each parent one of the via's loans, or made through one:
                // a read of `self.src` is a view of what `self` holds.)
                self.cfg.r5_sites.contains(&ln.site) && !ln.parents.is_empty() && ln.parents.iter().all(|p| via_loans.contains(p) || self.ancestors_of(*p).iter().any(|q| via_loans.contains(q)))
            })?;
            let callee = self.cfg.call_sites.get(&self.loans[m as usize].site).map(|(c, _)| crate::jlib::shown_j(c))?;
            let callee = callee.rsplit(['.', ':']).next().unwrap_or(&callee).to_string();
            Some(format!("{what} is made by `{callee}` from what `{holder}` holds: klc's library's iterators and their items are new views of their arguments (plan §38.29, R5), not `{holder}`'s own, so it is a view made through what `{holder}` holds, which a setter can't store back"))
        });
        let note = if subset {
            format!("`{dest}` may take only static text or a copy of what it holds itself (`{dest}[n..]`): a view of another of the `{ty}`'s parts, or one made through what it holds, would let two of its views overlap, or a view outlive what it views")
        } else {
            format!("`{dest}` would view what isn't `{holder}`'s, but whoever lent `{holder}` only knows the loans `{holder}` carries")
        };
        let l = nl.iter().next().copied().unwrap_or(NO_LOAN);
        Some((
            {
                let d = Diag::error(span, format!("can't store {what} in `{dest}`: through `{holder}`, a `{ty}` may only take views of what it holds")).note(None, note);
                // (LD48, LD111: a signature that names the struct's
                // lifetime doesn't make a setter.)
                let d = if self.prog.regions_of(self.f).is_some() { d.note(None, "a setter's value must live as long as what it is stored in: a parameter's own view (not one made through it, or a local's) whose lifetime outlives the place's, named in the signature (`t: str<'a>`)") } else { d };
                let d = match xnote {
                    Some(x) => d.note(None, x),
                    None => d,
                };
                d.help(format!("build a new `{ty}` where it is kept (`x = {ty} {{ .. }}`), or keep an index instead of the view"))
            },
            l,
            4,
        ))
    }

    /// Vbf-23's identity test (milestone V-b): the value is the part's own
    /// (an exact origin at it), or, for a value of one view, from within
    /// that view's own place; its loans `via`'s.
    fn store_back(&self, st: &State, n: Var, via: Var, path: &[u32], leaf: Option<&[u32]>) -> bool {
        let base = self.whole_origin(st, via);
        let subset = st.get(n).is_subset(st.get(via));
        if let (Some((vid, bp, true)), true) = (&base, subset) {
            let mut want = bp.clone();
            want.extend_from_slice(path);
            // (Vbf-23: the part itself, exactly; or, for a value of one view,
            // from within that view's own place. A value from somewhere
            // within the part, of two views or more, may put one where
            // another was: its holder's parts read since would be stale.)
            let ok = |(v, p, ex): &(Vid, Vec<u32>, bool)| {
                v == vid
                    && ((*ex && *p == want)
                        || leaf.is_some_and(|r| {
                            let mut w = want.clone();
                            w.extend_from_slice(r);
                            p.starts_with(&w)
                        }))
            };
            return st.origin.get(&n).is_some_and(ok);
        }
        false
    }

    /// Is the `HeldWrite` event `ev` a flow (milestone LT1+, F1): a store
    /// with loans that Vbf-23 and LT1x's R1 refuse and F1 accepts? (The
    /// `Ev::Flow` after it applies only then.)
    fn store_is_flow(&self, st: &State, ev: &Ev) -> bool {
        let Ev::HeldWrite { new: Some(n), via, path, dest, src, holder, ty, leaf, static_only, target, view, .. } = ev else { return false };
        if st.get(*n).is_empty() {
            return false;
        }
        if *static_only {
            return self.flow_case(st, *n, *via, *view, path, target.as_ref());
        }
        if self.store_back(st, *n, *via, path, leaf.as_deref()) {
            return false;
        }
        if self.cross_part(st, *n, *via, path, dest, src.as_deref(), holder, ty, target.as_ref()).is_ok() {
            return false;
        }
        self.flow_case(st, *n, *via, *view, path, target.as_ref())
    }

    /// The function's own `Regions` (milestone LT1+): its template's for an
    /// instance, routed by regions or not (F1's labels).
    fn raw_regions(&self) -> Option<&crate::names::regions::FnRegions> {
        // (An instance given a plain view: its own, milestone LT2u G3, so F1
        // (b) and F5 read its class labels, `T: 'k` as `'T: 'k`.)
        if let Some(r) = self.prog.inst_regions_of(self.f) {
            return Some(r);
        }
        let t = self.f.inst.as_ref().map_or(self.f, |(g, _)| &self.prog.funcs[*g]);
        t.regions.as_deref()
    }

    /// The lifetimes a placeholder loan is labelled with (milestone LT1+,
    /// F1 (b), F5): a parameter's own, its held ones, or a split one's
    /// lifetime. None: not a placeholder (a child, a local's).
    fn placeholder_labels(&self, l: LoanId) -> Option<Vec<u32>> {
        let ln = &self.loans[l as usize];
        if !ln.path.proj.is_empty() || !ln.parents.is_empty() || ln.param.is_none() {
            return None;
        }
        let r = self.raw_regions()?;
        match ln.path.root {
            Root::Param(q) => r.own.get(self.param_index(q)?).cloned(),
            Root::Held(q, k) => {
                let i = self.param_index(q)?;
                match r.split.get(i).cloned().flatten() {
                    Some(sp) => Some(vec![sp.lts[k as usize]]),
                    None => r.held.get(i).cloned(),
                }
            }
            _ => None,
        }
    }

    /// The index among the parameters of the local `q`.
    fn param_index(&self, q: usize) -> Option<usize> {
        self.f.params.iter().position(|&p| p == q)
    }

    /// The lifetimes of what parameter `q`'s view points to (milestone
    /// LT1+, F1 (b), F5): its held labels, or, for a split target, the
    /// lifetime of the leaf `path` lies in (all where it lies above one).
    fn target_labels(&self, q: usize, path: &[u32]) -> Option<Vec<u32>> {
        let r = self.raw_regions()?;
        let i = self.param_index(q)?;
        if let Some(sp) = r.split.get(i).cloned().flatten()
            && let Some(t) = crate::types::viewed_struct(&self.f.locals[q].ty, &self.prog.defs())
            && let Some(leaves) = self.prog.split_leaves(&t)
            && let Some((_, k)) = leaves.iter().find(|(lp, _)| path.starts_with(lp))
        {
            return Some(vec![sp.lts[*k as usize]]);
        }
        r.held.get(i).cloned()
    }

    /// May loans labelled `ls` be stored where `dest` is (each outlives each,
    /// fail closed: none known refuses)?
    fn outlive_all(&self, ls: &[u32], dest: &[u32]) -> bool {
        let Some(r) = self.raw_regions() else { return false };
        !ls.is_empty() && !dest.is_empty() && ls.iter().all(|&y| dest.iter().all(|&x| r.outlives(y, x)))
    }

    /// Is this function a plain one (LT1x's R1 (e), milestone LT1+ F1 (e)):
    /// not a closure's body, a trait's method or provided body, or an
    /// `export fn`?
    fn plain_fn(&self) -> bool {
        let Some(id) = self.prog.funcs.iter().position(|g| std::ptr::eq(g, self.f)) else { return false };
        let base = self.f.inst.as_ref().map_or(id, |(g, _)| *g);
        let d = self.prog.defs();
        self.prog.closure_shown(id).is_none() && crate::types::trait_method_of(base, &d).is_none() && !self.prog.is_trait_method(id) && !matches!(self.f.abi, crate::ast::FnAbi::Export(_))
    }

    /// The roots of a view's loans (milestone LT1+, F1 (a), F2): the
    /// locals (with the path) and the parameters (with their place path
    /// below the target) its loans are of; None if one is of a temporary,
    /// a global or nothing is known (fail closed, LD507).
    /// A parameter root's path is its fields' path below the parameter's
    /// target (`Some`), or None where it isn't one: a non-field step (an
    /// element, a deref) or a held placeholder's root (a view the parameter
    /// holds: the path lies in that view's target), for which every label
    /// of the target counts (the built review's BLOCKER 1).
    #[allow(clippy::type_complexity)]
    fn view_roots(&self, st: &State, view: Var) -> Option<(Vec<(usize, Vec<Proj>)>, Vec<(usize, Option<Vec<u32>>)>)> {
        let ls = st.get(view);
        if ls.is_empty() {
            return None;
        }
        let (mut locals, mut params) = (Vec::new(), Vec::new());
        for &l in ls {
            let ln = &self.loans[l as usize];
            match ln.path.root {
                Root::Local(id) => locals.push((id, ln.path.proj.clone())),
                Root::Param(q) => {
                    let fp: Option<Vec<u32>> = ln.path.proj.iter().map(|p| if let Proj::Field(k) = p { Some(*k) } else { None }).collect();
                    params.push((q, fp));
                }
                Root::Held(q, _) => params.push((q, None)),
                Root::Temp(_) | Root::Global(_) => return None,
            }
        }
        Some((locals, params))
    }

    /// F1 (milestone LT1+, plan §38.35): a store Vbf-23 and R1 refuse is a
    /// flow, accepted, when (a) the writing view's roots are known; (b)
    /// where one is a parameter's, every loan of the value is a copy of a
    /// placeholder whose lifetimes outlive the place's; (c) a writable value
    /// is from outside the target; (d) a self-flow's target holds no
    /// writable view; (e) a parameter root needs a plain function; (f) a
    /// whole store of a view struct isn't a self-flow.
    fn flow_case(&self, st: &State, n: Var, via: Var, view: Option<Var>, path: &[u32], target: Option<&Type>) -> bool {
        use crate::types::{holds_writable, view_struct};
        let d = self.prog.defs();
        let Some(view) = view else { return false };
        let Some((locals, params)) = self.view_roots(st, view) else { return false };
        let nl = st.get(n);
        // (b)
        if !params.is_empty() {
            for (q, fp) in &params {
                // (The store's path from the parameter's target: the view's
                // own path below it, then the store's; every label where
                // that isn't known.)
                let full: Vec<u32> = match fp {
                    Some(fp) => fp.iter().chain(path).copied().collect(),
                    None => Vec::new(),
                };
                let Some(dest) = self.target_labels(*q, &full) else { return false };
                for &m in nl {
                    match self.placeholder_labels(m) {
                        Some(ls) if self.outlive_all(&ls, &dest) => {}
                        _ => return false,
                    }
                }
            }
            // (e)
            if !self.plain_fn() {
                return false;
            }
        }
        // The target's own loans: the held set and the view's place loans.
        let mut own: BTreeSet<LoanId> = st.get(via).clone();
        own.extend(st.get(view).iter().copied());
        for (id, _) in &locals {
            if let Some(Some(v)) = self.cfg.local_var.get(*id) {
                own.extend(st.get(*v).iter().copied());
            }
        }
        let self_flow = nl.is_subset(&own);
        // (c)
        if nl.iter().any(|&l| self.loans[l as usize].write) {
            let mut near: BTreeSet<LoanId> = BTreeSet::new();
            for &l in &own {
                near.extend(self.ancestors_of(l).iter().copied());
            }
            if nl.iter().any(|l| near.contains(l) || self.ancestors_of(*l).iter().any(|a| own.contains(a))) {
                return false;
            }
        }
        // (d)
        if self_flow && target.is_some_and(|t| holds_writable(t, &d)) {
            return false;
        }
        // (f) A whole store of the target's own views (LT1x's (f): a view
        // struct's, `*self = flip(self)`; an owner's, `*all = rev(all)`).
        if self_flow && path.is_empty() && target.is_none_or(|t| view_struct(t, &d) || !crate::types::view_like(t, &d) || crate::types::holds_held(t, &d)) {
            return false;
        }
        true
    }

    /// R1 (milestone LT1x, plan §38.28.2, LD153–LD155, LD158): a store
    /// Vbf-23 refused is a cross-part store, accepted, when (e) the function
    /// is a plain one; (a) the via is a view parameter's held value itself
    /// (or a copy of it); (b) the value lies in that same held value; (c)
    /// its loans are among the via's; (d) the target holds no writable view;
    /// and (f) the target is a view struct or enum, written below its top.
    /// Then the store moves a read-only view the target held to another of
    /// its parts (§38.28.3). Else the note for the refusal, by its real
    /// cause (R6; None: LT1's notes say it).
    #[allow(clippy::too_many_arguments)]
    fn cross_part(&self, st: &State, n: Var, via: Var, path: &[u32], dest: &str, src: Option<&str>, holder: &str, ty: &str, target_ev: Option<&Type>) -> Result<(), Option<String>> {
        use crate::types::{has_param, holds_writable, view_struct, viewed_struct};
        let d = self.prog.defs();
        // (d)'s note (LD154, LD161): the field holding a writable view, or
        // the type parameter that may.
        let writable_note = |target: &Type| -> String {
            let fields: Vec<(String, crate::types::Type)> = match target {
                crate::types::Type::Struct(sid) => self.prog.structs[*sid].fields.clone(),
                _ => Vec::new(),
            };
            if let Some((name, t)) = fields.iter().find(|(_, t)| holds_writable(t, &d) && !has_param(t, &d)) {
                let is = if matches!(t, Type::Ptr(_, crate::types::View::Mut) | Type::Slice(_, crate::types::View::Mut)) { "is one" } else { "holds one" };
                return format!("`{dest}` may take another part's view only while the `{ty}` holds no writable view, and `{name}` {is}");
            }
            if fields.is_empty() {
                return format!("`{dest}` may take another part's view only while the `{ty}` holds no writable view, and it holds one");
            }
            let tp = fields.iter().find(|(_, t)| has_param(t, &d)).map_or_else(|| "type parameter".to_string(), |(_, t)| format!("`{}`", crate::types::type_name(t, d, crate::types::Form::Shown)));
            format!("`{ty}`'s {tp} may hold a writable view, as far as this generic `impl` knows")
        };
        // (e) A plain function (LD152): not a closure's body, a trait's
        // method (an `impl`'s, `Drop`'s, a provided body: decided on the
        // program) or an `export fn`. Its callers can't see it.
        let id = self.prog.funcs.iter().position(|g| std::ptr::eq(g, self.f));
        let kind = match id {
            None => Some("this function"),
            Some(id) => {
                let base = self.f.inst.as_ref().map_or(id, |(g, _)| *g);
                if self.prog.closure_shown(id).is_some() {
                    Some("a closure")
                } else if crate::types::trait_method_of(base, &d).is_some() {
                    Some("a trait's provided method")
                } else if self.prog.is_trait_method(id) {
                    Some("a trait's method")
                } else if matches!(self.f.abi, crate::ast::FnAbi::Export(_)) {
                    Some("an exported function")
                } else {
                    None
                }
            }
        };
        if let Some(k) = kind {
            return Err(Some(format!("a store from one of a `{ty}`'s parts into another isn't in Kl yet in {k}: its callers can't see it")));
        }
        // (c) The value's loans are among the via's (its held set): a value
        // from another parameter, a child made through what it holds or a
        // view of the struct's own place isn't (a setter's or a child's:
        // LT1's notes say it; told first, as the real cause, R6).
        if !st.get(n).is_subset(st.get(via)) {
            return Err(None);
        }
        // (d) first among the notes (the fix round's MINOR 2): with a
        // writable view in the target, no other way to write the store can
        // work.
        if let Some(t) = target_ev
            && holds_writable(t, &d)
        {
            return Err(Some(writable_note(t)));
        }
        // A value made fresh (LD108): a view read from a held position.
        let fresh = |v: Vid| matches!(v, Vid::At(b, i) if matches!(self.cfg.blocks[b as usize].evs.get(i as usize), Some(Ev::Fresh(_))));
        // (a) The via is a view parameter's held value itself, or a copy of
        // it (LD153).
        let base = self.whole_origin(st, via);
        let param = match &base {
            Some((vid, bp, true)) if bp.is_empty() => self.held_loans.borrow().iter().find(|(_, (_, hv))| hv == vid).map(|(p, (h, _))| (*p, h.clone())),
            _ => None,
        };
        let Some((p, h)) = param else {
            // (A view read from a held position: through what a parameter
            // holds, or LD108's fresh value.)
            let held_pos = base.as_ref().is_some_and(|(vid, _, _)| fresh(*vid) || self.held_loans.borrow().values().any(|(_, hv)| hv == vid));
            if held_pos && let Some((root, field)) = holder.rsplit_once('.') {
                return Err(Some(format!("`{holder}` is a view `{root}` holds: store through `{field}`'s own parameter, in a method of `{ty}`")));
            }
            let of_part = base.as_ref().is_some_and(|(vid, bp, _)| !bp.is_empty() && self.held_loans.borrow().values().any(|(_, hv)| hv == vid));
            let through = if holder.contains('.') {
                format!("through `{holder}`, which isn't the function's view parameter")
            } else if of_part {
                format!("through `{holder}`, a view of one of a parameter's parts")
            } else {
                format!("through a local view (`{holder}`)")
            };
            return Err(Some(format!("{through}, a part takes only its own views; store through the function's parameter, or call a method that does")));
        };
        debug_assert!(st.get(via).iter().all(|l| h.contains(l)), "LT1x: a parameter's held value holds its H_p only");
        // (f, its first half) The target is a view struct or enum: a whole
        // store through a view of an owner fails closed (the review's NIT 1).
        let Some(target) = viewed_struct(&self.f.locals[p].ty, &d) else { return Err(None) };
        debug_assert!(target_ev.is_none_or(|t| *t == target), "LT1x: the store's target is its parameter's");
        if !view_struct(&target, &d) {
            return Err(Some(format!("through a view of a `{ty}`, only its elements' own views may be stored back: a whole store across them isn't in Kl yet")));
        }
        // Milestone LT1b-2 (plan §38.30.13, LD267, LD268): into a target of
        // two lifetimes. One kept whole (LD273: its type arguments hold a
        // view) has one placeholder, which can't tell them apart: (g),
        // "not yet". A split one: (c′), the destination at or below one
        // leaf of lifetime `k` (LT1x's LD155, a refusal in every build
        // here), and the value within that lifetime's placeholder.
        if self.prog.two_lts(&target).is_some() {
            let Some(leaves) = self.prog.split_leaves(&target) else {
                return Err(Some(format!("`{ty}` has two lifetimes: a store from one of its parts into another isn't in Kl yet")));
            };
            let Some(&(_, k)) = leaves.iter().find(|(lp, _)| path.starts_with(lp)) else {
                return Err(Some(format!("`{dest}` holds views of both of `{ty}`'s lifetimes: a store across its parts there isn't in Kl yet (a view of one lifetime stored where the other is expected must outlive it: `'b: 'a`)")));
            };
            let hk: Vec<LoanId> = h.iter().copied().filter(|&l| matches!(self.loans[l as usize].path.root, Root::Held(_, j) if j == k)).collect();
            if !st.get(n).iter().all(|l| hk.contains(l)) {
                let what = src.map_or_else(|| "this view".to_string(), |t| format!("`{t}`"));
                return Err(Some(format!("{what} may hold views of the other of `{ty}`'s lifetimes than `{dest}`'s: a store across its lifetimes needs the value's to outlive the destination's (`'b: 'a`)")));
            }
        }
        // (b) The value lies in that same held value, in its own parts
        // (LD162, LD164: as built, a value read through a view the target
        // holds gets the via's own value at a path through that view,
        // `[sv, r1]`, or LD108's fresh one; the path must stay in the
        // target's parts by value, and an inexact one end where no view of
        // views lies). A value from where klc can't tell is a setter's.
        let vid = base.as_ref().map(|b| b.0);
        let what = src.map_or_else(|| "this view".to_string(), |t| format!("`{t}`"));
        let through = |owner: bool| {
            let how = if owner { format!("from inside an owner `{holder}` holds") } else { format!("through a view `{holder}` holds") };
            Err(Some(format!("{what} is read {how}, not from `{holder}`'s own parts: storing it is a setter's store, whose value must live as long as the place and be no part of a writable target's own")))
        };
        match st.origin.get(&n) {
            Some((v, op, ex)) if Some(*v) == vid => {
                if let Err(owner) = own_part(&target, op, *ex, &d, self.prog) {
                    return through(owner);
                }
            }
            Some((v, _, _)) if fresh(*v) => return through(false),
            _ => return Err(None),
        }
        // (d) The target holds no writable view, by type (LD154, LD161).
        if holds_writable(&target, &d) {
            return Err(Some(writable_note(&target)));
        }
        // (f, its second half) Written below its top: a whole store of a
        // non-literal value fails closed (the verification's MINOR 1).
        if path.is_empty() {
            let fs: Vec<String> = match &target {
                crate::types::Type::Struct(sid) => self.prog.structs[*sid].fields.iter().take(2).map(|(f, _)| format!("{holder}.{f} = ..")).collect(),
                _ => Vec::new(),
            };
            let eg = if fs.is_empty() { String::new() } else { format!(" (`{}`)", fs.join("; ")) };
            return Err(Some(format!("a whole store of a non-literal value through `{holder}` isn't in Kl yet: assign its fields{eg}")));
        }
        // (LD155: the destination is a held path of tuple-like view types
        // below the view struct, every position of which is at its one
        // lifetime.)
        #[cfg(debug_assertions)]
        {
            let mut t = target.clone();
            for &k in path {
                let next = match &t {
                    crate::types::Type::Struct(sid) if crate::types::tuple_like(&t, &d) && crate::types::view_like(&t, &d) => self.prog.structs[*sid].fields.get(k as usize).map(|f| f.1.clone()),
                    _ => None,
                };
                let Some(n) = next else { panic!("LT1x, LD155: a cross-part store's path {path:?} leaves the tuple-like view types of `{ty}`") };
                t = n;
            }
            assert!(crate::types::view_like(&t, &d), "LT1x, LD155: a cross-part store's destination in `{ty}` isn't view-like");
        }
        Ok(())
    }

    /// The view holders a value of type `ty` has (milestone TH): its own
    /// (the empty path) and its elements', by path, each with whether it
    /// holds no writable view. (Past 8 steps or 64 holders, none more: fewer
    /// facts, which only refuses more; an element below the cut takes the
    /// facts of what holds it, which cover it.)
    fn holders(&self, ty: &crate::types::Type) -> Vec<(Vec<u32>, bool)> {
        fn walk(t: &crate::types::Type, path: Vec<u32>, prog: &Program, d: &crate::types::Defs, out: &mut Vec<(Vec<u32>, bool)>) {
            use crate::types::{view_like, view_writes, Type};
            if out.len() >= 64 || path.len() > 8 || !view_like(t, d) {
                return;
            }
            out.push((path.clone(), !view_writes(t, d)));
            match t {
                Type::Struct(sid) if crate::types::tuple_like(t, d) => {
                    for (k, (_, ft)) in prog.structs[*sid].fields.iter().enumerate() {
                        let mut p = path.clone();
                        p.push(k as u32);
                        walk(ft, p, prog, d, out);
                    }
                }
                Type::Tagged(eid) => {
                    for (v, var) in prog.enums[*eid].variants.iter().enumerate() {
                        for (k, ft) in var.fields.iter().enumerate() {
                            let mut p = path.clone();
                            p.extend([crate::borrow::VARIANT | v as u32, k as u32]);
                            walk(ft, p, prog, d, out);
                        }
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(ty, Vec::new(), self.prog, &self.prog.defs(), &mut out);
        out
    }

    /// A tuple value's own facts (milestone TH): its elements don't
    /// conflict (the rule), nor do it and an element holding no writable
    /// view (its writable views are its other elements, apart from that
    /// one).
    fn valid(&self, st: &mut State, v: Var, ty: &crate::types::Type) {
        let hs = self.holders(ty);
        for (a, _) in &hs {
            for (b, ro) in &hs {
                if a < b && (!related(a, b) || (a.len() < b.len() && *ro)) {
                    st.add_fact((v, a.clone()), (v, b.clone()));
                }
            }
        }
    }

    /// The facts about the view holders (milestone TH, plan §31.3) after
    /// event `i` of block `b`. A variable set here loses its facts, then
    /// gets those of what it is made from: a copy all of its source's (its
    /// holders stand where the source's do); an element taken out
    /// (`Ev::Part`) those of the element and of what holds it; a view made
    /// through a view those of all of that view; a tuple literal or a
    /// variant (`Ev::Made`) its elements', at their paths, and its elements
    /// apart from each other; a parameter or a call's result (`Ev::Valid`)
    /// a tuple's own (`valid`). An element assignment's are below.
    fn parts_step(&self, st: &mut State, b: usize, i: usize) {
        self.parts_step_inner(st, b, i);
        if cfg!(debug_assertions) {
            st.check_families();
        }
    }

    fn parts_step_inner(&self, st: &mut State, b: usize, i: usize) {
        let ev = &self.cfg.blocks[b].evs[i];
        match ev {
            Ev::Copy { dst, srcs } if srcs.len() == 1 => {
                let s = srcs[0];
                if s == *dst {
                    return;
                }
                self.kill_var(st, *dst);
                // (An element taken out: `Ev::Part` next sets all of it, from
                // the source, not through the copy: the fourth
                // verification's MAJOR 1.)
                if let Some(Ev::Part { dst: pd, src: ps, .. }) = self.cfg.blocks[b].evs.get(i + 1)
                    && pd == dst
                    && *ps == s
                {
                    return;
                }
                if self.th_direct.contains_key(&(b, i + 2)) {
                    return;
                }
                let d = *dst;
                st.derive(s, self.th_dead[b][i].contains(&s), &|h| vec![(d, h.1.clone())]);
                let el: Vec<(Holder, BTreeSet<LoanId>)> = st.eloans.range((s, Vec::new())..).take_while(|(h, _)| h.0 == s).map(|(h, l)| ((d, h.1.clone()), l.clone())).collect();
                st.eloans.extend(el);
                if let Some(t) = st.taint.get(&s).cloned() {
                    st.taint.insert(d, t);
                }
                if st.inh.contains(&s) {
                    st.inh.insert(d);
                }
            }
            // (An element assignment's copy of the tuple with the new view:
            // `Ev::ElemAssign`.)
            Ev::Copy { dst, srcs } if srcs.contains(dst) => {}
            Ev::Copy { dst, .. } | Ev::Clear(dst) => self.kill_var(st, *dst),
            Ev::Param(dst, id) => {
                self.kill_var(st, *dst);
                self.valid(st, *dst, &self.f.locals[*id].ty);
            }
            // (Milestone V-b: a parameter's view struct's parts are apart,
            // made so by the caller.)
            Ev::ParamHeld(dst, id, field) => {
                self.kill_var(st, *dst);
                let pt = match field {
                    None => Some(self.f.locals[*id].ty.clone()),
                    Some(k) => match &self.f.locals[*id].ty {
                        crate::types::Type::Struct(cid) => self.prog.structs[*cid].fields.get(*k as usize).map(|f| f.1.clone()),
                        _ => None,
                    },
                };
                if let Some(t) = pt.and_then(|pt| crate::types::viewed_struct(&pt, &self.prog.defs())) {
                    self.valid(st, *dst, &t);
                }
            }
            Ev::ParamPart(dst, id, k) => {
                self.kill_var(st, *dst);
                if let crate::types::Type::Struct(cid) = &self.f.locals[*id].ty
                    && let Some((_, ft)) = self.prog.structs[*cid].fields.get(*k as usize)
                {
                    self.valid(st, *dst, ft);
                }
            }
            Ev::Valid { dst, ty } => self.valid(st, *dst, ty),
            Ev::Part { dst, src, path, exact, .. } => {
                let src = self.th_direct.get(&(b, i)).unwrap_or(src);
                // (Its Copy set `dst` as a copy of `src`: it is the part.)
                self.kill_var(st, *dst);
                let (d, path, exact) = (*dst, path.clone(), *exact);
                st.derive(*src, self.th_dead[b][i].contains(src), &|h| {
                    if path.starts_with(&h.1) {
                        vec![(d, Vec::new())]
                    } else if exact && h.1.starts_with(&path) {
                        vec![(d, h.1[path.len()..].to_vec())]
                    } else {
                        Vec::new()
                    }
                });
                if exact {
                    let el: Vec<(Holder, BTreeSet<LoanId>)> = st
                        .eloans
                        .range((*src, Vec::new())..)
                        .take_while(|(h, _)| h.0 == *src)
                        .filter(|(h, _)| h.1.starts_with(&path))
                        .map(|(h, l)| ((d, h.1[path.len()..].to_vec()), l.clone()))
                        .collect();
                    st.eloans.extend(el);
                }
                st.inh.insert(d);
            }
            Ev::Borrow { dst, place, .. } => {
                self.kill_var(st, *dst);
                if let Place::View(v, _) = place {
                    let d = *dst;
                    st.derive(*v, self.th_dead[b][i].contains(v), &|h| if h.1.is_empty() { vec![(d, Vec::new())] } else { Vec::new() });
                    if st.inh.contains(v) {
                        st.inh.insert(d);
                    }
                }
            }
            Ev::Made { dst, fields, .. } => {
                // (Its Copy set `dst`; its elements' copies fire there.)
                self.kill_var(st, *dst);
                let d = *dst;
                for (path, v, _) in fields {
                    // (An element holding no view holds no loans: its entry
                    // is empty, so the family is complete.)
                    let Some(v) = v else {
                        st.eloans.entry((d, Vec::new())).or_default();
                        st.eloans.insert((d, path.clone()), BTreeSet::new());
                        continue;
                    };
                    let paths: Vec<Vec<u32>> = fields.iter().filter(|f| f.1 == Some(*v)).map(|f| f.0.clone()).collect();
                    st.derive(*v, self.th_dead[b][i].contains(v), &|h| paths.iter().map(|p| (d, p.iter().chain(&h.1).copied().collect())).collect());
                    let own = self.own(st, *v).clone();
                    st.eloans.entry((d, Vec::new())).or_default().extend(own.iter().copied());
                    st.eloans.insert((d, path.clone()), own);
                    // (And its elements' own, at their paths below: a
                    // complete family under `v`'s own entry, or none.)
                    let subs: Vec<(Holder, BTreeSet<LoanId>)> = st
                        .eloans
                        .range((*v, Vec::new())..)
                        .take_while(|(h, _)| h.0 == *v)
                        .filter(|(h, _)| !h.1.is_empty())
                        .map(|(h, l)| ((d, path.iter().chain(&h.1).copied().collect()), l.clone()))
                        .collect();
                    st.eloans.extend(subs);
                }
                // Its elements apart (checked where it is made, `Ev::Elems`),
                // and from it those holding no writable view.
                for (a, va, _) in fields {
                    for (bp, vb, rob) in fields {
                        if a < bp && va.is_some() && vb.is_some() {
                            st.add_fact((d, a.clone()), (d, bp.clone()));
                        }
                        if va.is_some() && vb.is_some() && a == bp && *rob {
                            st.add_fact((d, Vec::new()), (d, a.clone()));
                        }
                    }
                }
                // What it doesn't conflict with: what none of its elements do.
                let views: Vec<&Vec<u32>> = fields.iter().filter(|f| f.1.is_some()).map(|f| &f.0).collect();
                if let Some(first) = views.first() {
                    let mut common: BTreeSet<Holder> = st.apart.get(&(d, (*first).clone())).cloned().unwrap_or_default();
                    for p in &views[1..] {
                        let theirs = st.apart.get(&(d, (*p).clone())).cloned().unwrap_or_default();
                        common.retain(|h| theirs.contains(h));
                    }
                    for h in common {
                        if h.0 != d {
                            st.add_fact((d, Vec::new()), h);
                        }
                    }
                }
            }
            // An element given a value (§31.2): the holders at its path and
            // what holds it lose their facts; the element gets the new
            // value's, and the others the new value doesn't conflict with
            // (by the facts or the loans); what holds it, the others its
            // parts all don't conflict with. The tuple's taint: its old
            // value's, less what the elements now show apart, and this
            // assignment, unless it is apart.
            Ev::ElemAssign { new, old, tuple, ty, at, others, leaves, write, span, in_leaf, .. } => {
                let t = *tuple;
                let ok: Vec<bool> = others.iter().map(|q| self.elem_pair_conflict(st, *new, *old, ty, at, q, leaves, *span).is_none()).collect();
                // (Inside a leaf, LD73: a conflict is refused where it is
                // made, never a taint; a leaf's fact survives only where it
                // held before and is re-proven, LD77.)
                let ok: Vec<bool> = if *in_leaf { others.iter().zip(ok).map(|(q, o)| o && st.has_fact(&(*old, at.clone()), &(*old, q.clone()))).collect() } else { ok };
                let bad = *write && !*in_leaf && ok.iter().any(|o| !o);
                let newf: Vec<(Holder, Holder)> = match new {
                    Some(nv) if !*in_leaf => st.facts_of(*nv),
                    _ => Vec::new(),
                };
                st.kill_holders(t, |p| !related(p, at));
                // The new value's facts, at the element's path (its facts
                // with the old tuple's other holders are the tuple's; with
                // the replaced element's, nothing now).
                let map = |h: &Holder| -> Option<Holder> {
                    if Some(h.0) == *new {
                        Some((t, at.iter().chain(&h.1).copied().collect()))
                    } else if (h.0 == t || h.0 == *old) && related(&h.1, at) {
                        None
                    } else if h.0 == *old {
                        Some((t, h.1.clone()))
                    } else {
                        Some(h.clone())
                    }
                };
                for (a, b2) in newf {
                    if let (Some(ma), Some(mb)) = (map(&a), map(&b2)) {
                        st.add_fact(ma, mb);
                    }
                }
                for (q, ok) in others.iter().zip(&ok) {
                    if *ok {
                        st.add_fact((t, at.clone()), (t, q.clone()));
                    }
                }
                // What holds the element: apart from a sibling if all its
                // parts are.
                for l in (1..at.len()).rev() {
                    let pre = &at[..l];
                    let units: Vec<&[u32]> = std::iter::once(&at[..]).chain(others.iter().map(|q| &q[..]).filter(|q| q.len() > l && q.starts_with(pre))).collect();
                    for sib in others.iter().filter(|q| q.len() == l && q[..l - 1] == pre[..l - 1]) {
                        if units.iter().all(|u| st.has_fact(&(t, u.to_vec()), &(t, sib.clone()))) {
                            st.add_fact((t, pre.to_vec()), (t, sib.clone()));
                        }
                    }
                }
                // The element's own loans: the new view's. What holds it may
                // now hold them too: added, as the old ones may stay. Where
                // the old value's elements there weren't known (a
                // parameter's, a call's, one given whole), what holds the
                // element is split here, each other element of it taking
                // all that its tuple held, so a tuple's elements stay a
                // complete family (the fourth verification's BLOCKER 1).
                let l = match new {
                    Some(nv) => self.own(st, *nv).clone(),
                    None => BTreeSet::new(),
                };
                let d = self.prog.defs();
                let known = (0..=at.len()).take_while(|k| st.eloans.contains_key(&(*old, at[..*k].to_vec()))).count();
                let base: BTreeSet<LoanId> = if known == 0 { st.get(*old).clone() } else { st.eloans[&(*old, at[..known - 1].to_vec())].clone() };
                for k in 0..at.len() {
                    let e: &BTreeSet<LoanId> = if k < known { &st.eloans[&(*old, at[..k].to_vec())] } else { &base };
                    let e: BTreeSet<LoanId> = e.iter().chain(&l).copied().collect();
                    st.eloans.insert((t, at[..k].to_vec()), e);
                    if k + 1 >= known
                        && let Some(Type::Struct(sid)) = self.type_at(ty, &at[..k])
                    {
                        for (c, (_, ft)) in self.prog.structs[sid].fields.iter().enumerate() {
                            if c as u32 != at[k] && crate::types::view_like(ft, &d) {
                                st.eloans.insert((t, at[..k].iter().copied().chain([c as u32]).collect()), base.clone());
                            }
                        }
                    }
                }
                // (Inside a leaf, LD68: the leaf's record is the union of the
                // old one and the new value's; nothing is kept below it.)
                let l = if *in_leaf {
                    let was: BTreeSet<LoanId> = if known > at.len() { st.eloans[&(*old, at.clone())].clone() } else { base.clone() };
                    was.into_iter().chain(l).collect()
                } else {
                    l
                };
                st.eloans.insert((t, at.clone()), l);
                let mut taint = st.taint.get(old).cloned().unwrap_or_default();
                taint.retain(|&(b0, i0)| !self.elem_cleared(st, t, b0, i0));
                if bad {
                    taint.insert((b as u32, i as u32));
                }
                if taint.is_empty() {
                    st.taint.remove(&t);
                } else {
                    st.taint.insert(t, taint);
                }
            }
            _ => {}
        }
    }

    /// The loans of the views `v` holds itself (milestone TH): its own, as
    /// an element of a tuple or a tuple of known elements (`State::eloans`),
    /// else all its variable's (a view taken out of a tuple holds all that
    /// tuple's).
    fn own<'s>(&self, st: &'s State, v: Var) -> &'s BTreeSet<LoanId> {
        st.eloans.get(&(v, Vec::new())).unwrap_or_else(|| st.get(v))
    }

    /// The loans of the views a holder holds itself: its own where known
    /// (`State::eloans`), else all its variable's.
    fn own_at<'s>(&self, st: &'s State, h: &Holder) -> &'s BTreeSet<LoanId> {
        st.eloans.get(h).unwrap_or_else(|| st.get(h.0))
    }

    /// Whether holders `a` and `b`, of types `ta` and `tb`, don't conflict
    /// (milestone TH, §31.4): by the facts, by their own loans (`skip`
    /// leaving out the pairs that can't conflict), or, where one is a tuple
    /// whose elements' own loans are known (a literal's, recorded with all
    /// its elements), by each of its elements in turn, `depth` levels down.
    #[allow(clippy::too_many_arguments)]
    fn holders_apart(&self, st: &State, a: &Holder, ta: &Type, b: &Holder, tb: &Type, skip: &dyn Fn(LoanId, LoanId) -> bool, depth: usize) -> bool {
        if st.has_fact(a, b) || self.overlapping_sets(self.own_at(st, a), self.own_at(st, b), skip).is_none() {
            return true;
        }
        if depth == 0 {
            return false;
        }
        let ca = self.children(st, a, ta);
        if !ca.is_empty() && ca.iter().all(|(c, tc)| self.holders_apart(st, c, tc, b, tb, skip, depth - 1)) {
            return true;
        }
        let cb = self.children(st, b, tb);
        !cb.is_empty() && cb.iter().all(|(c, tc)| self.holders_apart(st, a, ta, c, tc, skip, depth - 1))
    }

    /// The elements holding views of the tuple holder `h` of type `ty`, if
    /// their own loans are known (`State::eloans`), with their types: all
    /// of the type's, or none (the fourth verification's BLOCKER 1: a
    /// tuple split by only some of its elements would leave the others'
    /// loans out; an incomplete family, which `State::eloans` never holds,
    /// is taken as not split, refusing more).
    fn children(&self, st: &State, h: &Holder, ty: &Type) -> Vec<(Holder, Type)> {
        let d = self.prog.defs();
        let Type::Struct(sid) = ty else { return Vec::new() };
        if !crate::types::tuple_like(ty, &d) || !st.eloans.contains_key(h) {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut missing = false;
        for (k, (_, ft)) in self.prog.structs[*sid].fields.iter().enumerate() {
            if !crate::types::view_like(ft, &d) {
                continue;
            }
            let c = (h.0, h.1.iter().copied().chain([k as u32]).collect::<Vec<u32>>());
            if st.eloans.contains_key(&c) {
                out.push((c, ft.clone()));
            } else {
                missing = true;
            }
        }
        if missing {
            debug_assert!(out.is_empty(), "milestone TH: an incomplete family of element loans at {h:?}");
            return Vec::new();
        }
        out
    }

    /// The type of the element at `path` of a value of type `ty` (a
    /// tuple's elements, a variant's `[VARIANT | v, k]`).
    fn type_at(&self, ty: &Type, path: &[u32]) -> Option<Type> {
        let mut t = ty.clone();
        let mut k = 0;
        while k < path.len() {
            t = match &t {
                Type::Struct(sid) if path[k] & crate::borrow::VARIANT == 0 => self.prog.structs[*sid].fields.get(path[k] as usize)?.1.clone(),
                Type::Tagged(eid) if path[k] & crate::borrow::VARIANT != 0 && k + 1 < path.len() => {
                    let v = (path[k] & !crate::borrow::VARIANT) as usize;
                    k += 1;
                    self.prog.enums[*eid].variants.get(v)?.fields.get(path[k] as usize)?.clone()
                }
                _ => return None,
            };
            k += 1;
        }
        Some(t)
    }

    /// Forget all about variable `v` (it is set here).
    fn kill_var(&self, st: &mut State, v: Var) {
        st.kill_holders(v, |_| false);
        st.taint.remove(&v);
        st.inh.remove(&v);
    }

    /// The element assignment at `(b0, i0)` no longer holds in the tuple
    /// `t` (§31.2): the element it gave a view to doesn't conflict with
    /// the others (by the facts), or was given another value with what
    /// holds it.
    fn elem_cleared(&self, st: &State, t: Var, b0: u32, i0: u32) -> bool {
        self.unproven(st, t, b0, i0).is_empty()
    }

    /// The other elements the view given by the element assignment at
    /// `(b0, i0)` may conflict with in `t`, by the facts (§31.2).
    fn unproven(&self, st: &State, t: Var, b0: u32, i0: u32) -> Vec<Vec<u32>> {
        let Some(Ev::ElemAssign { at, others, leaves, .. }) = self.cfg.blocks.get(b0 as usize).and_then(|bl| bl.evs.get(i0 as usize)) else { return Vec::new() };
        others.iter().filter(|q| !self.proven(st, &(t, at.clone()), t, q, leaves)).cloned().collect()
    }

    /// Whether `a` and `t`'s element at `q` don't conflict, by the facts:
    /// of the two, or of `a` (each of `a`'s views, if it is an element of
    /// `t`) with each of the element's views (`leaves`, `t`'s views).
    fn proven(&self, st: &State, a: &Holder, t: Var, q: &[u32], leaves: &[Vec<u32>]) -> bool {
        if st.has_fact(a, &(t, q.to_vec())) {
            return true;
        }
        let under = |p: &[u32]| -> Vec<Vec<u32>> { leaves.iter().filter(|l| l.starts_with(p)).cloned().collect() };
        let mine: Vec<Holder> = if a.0 == t { under(&a.1).into_iter().map(|l| (t, l)).collect() } else { vec![a.clone()] };
        let theirs = under(q);
        !mine.is_empty() && !theirs.is_empty() && mine.iter().all(|m| theirs.iter().all(|l| st.has_fact(m, &(t, l.clone()))))
    }

    /// Whether the value given to an element may conflict with the old
    /// tuple's element at `q`: not by the facts, and the loans overlap, one
    /// of them writable (the element's own loans where known, else all the
    /// tuple's). The pair of loans, for the message.
    #[allow(clippy::too_many_arguments)]
    fn elem_pair_conflict(&self, st: &State, new: Option<Var>, old: Var, ty: &Type, at: &[u32], q: &[u32], leaves: &[Vec<u32>], span: Span) -> Option<(LoanId, LoanId)> {
        let new = new?;
        if st.get(new).is_empty() || self.proven(st, &(new, Vec::new()), old, q, leaves) {
            return None;
        }
        let fresh = |l: LoanId| {
            let ln = &self.loans[l as usize];
            let s = self.site_span(l);
            ln.param.is_none() && ln.parents.is_empty() && s.lo >= span.lo && s.hi <= span.hi && s.hi > s.lo
        };
        let skip = |ln: LoanId, lo: LoanId| !(self.loans[ln as usize].write || self.loans[lo as usize].write) || fresh(ln);
        let theirs = st.eloans.get(&(old, q.to_vec())).unwrap_or_else(|| st.get(old));
        let pair = self.overlapping_sets(self.own(st, new), theirs, &skip)?;
        let (Some(tn), Some(tq)) = (self.type_at(ty, at), self.type_at(ty, q)) else { return Some(pair) };
        if self.holders_apart(st, &(new, Vec::new()), &tn, &(old, q.to_vec()), &tq, &skip, 8) {
            return None;
        }
        Some(pair)
    }

    /// Whether an element assignment (`Ev::ElemAssign`) may give the tuple
    /// two views of one place, one of them writable: the new view may
    /// conflict with one of the other elements (`elem_pair_conflict`).
    #[allow(clippy::too_many_arguments)]
    fn elem_conflict(&self, st: &State, new: Option<Var>, old: Var, ty: &Type, at: &[u32], others: &[Vec<u32>], leaves: &[Vec<u32>], span: Span) -> Option<(LoanId, LoanId)> {
        others.iter().find_map(|q| self.elem_pair_conflict(st, new, old, ty, at, q, leaves, span))
    }

    /// Whether the reserved loan `l` acts as a read-only one for an access
    /// made through the view values `reader`: always, unless it is held
    /// (made through a writable view in use) and the value it was made
    /// through, the same on every path, isn't among them (plan §29, LH5).
    fn acts_reserved(&self, st: &State, l: LoanId, reader: &BTreeSet<Vid>) -> bool {
        st.reserved.contains(&l)
            && match st.held.get(&l) {
                None => true,
                Some(from) => from.is_some_and(|v| reader.contains(&v)),
            }
    }

    /// The loans live after event `i` of block `b` (held by a variable that
    /// is used later), except those of `skip` (a variable this event sets).
    fn live_loans(&self, st: &State, b: usize, i: usize, skip: Option<Var>) -> BTreeSet<LoanId> {
        let mut out = BTreeSet::new();
        for &v in &self.live[b][i] {
            if Some(v) != skip {
                out.extend(st.get(v).iter().copied());
            }
        }
        out
    }

    /// Check an access of `place` against the live loans.
    #[allow(clippy::too_many_arguments)]
    fn conflicts(&self, st: &State, b: usize, i: usize, place: &Place, acc: Acc, span: Span, skip: Option<Var>, errs: &mut Vec<Found>) {
        let mut live = self.live_loans(st, b, i, skip);
        // A read conflicts only with writable loans.
        if matches!(acc, Acc::Read | Acc::Shallow) {
            live.retain(|&l| self.loans[l as usize].write && (!st.reserved.contains(&l) || st.held.contains_key(&l)));
            if live.is_empty() {
                return;
            }
        }
        // Through a view: the view and those it was made from. A loan only
        // they hold is one of the places the view may be at (a cursor
        // following a list holds a loan per step), not another view.
        let chain = match place {
            Place::View(v, _) => self.chain(*v),
            _ => Vec::new(),
        };
        // The view values the access is made through: the view's, and
        // those of the views it was made from (while they still hold the
        // value it was made from). A held argument made through one of
        // them is made through this same view, on every path (plan §29,
        // LH5: by value, so a cursor's loan per step doesn't matter, and a
        // reader that is the view on one path and its source on another
        // isn't the same view). And the loans it may hold, with their
        // ancestors, for the message.
        let mut through: BTreeSet<LoanId> = BTreeSet::new();
        let mut reader: BTreeSet<Vid> = BTreeSet::new();
        if !st.held.is_empty() {
            let mut chain = chain.clone();
            if let Some(k) = chain.iter().position(|v| st.stale.contains(v)) {
                chain.truncate(k + 1);
            }
            for (k, &v) in chain.iter().enumerate() {
                if let Some(x) = st.vids.get(&v) {
                    reader.insert(*x);
                }
                if k == 0 || self.cfg.bases[v].is_some() {
                    for &m in st.get(v) {
                        through.extend(self.ancestors_of(m).iter().copied());
                    }
                }
            }
        }
        for (path, approx, via) in self.resolve(st, place) {
            // (Milestone V-a: one loan of the place at a time, `LendHeld`.)
            if let Some(o) = self.only.get()
                && via != Some(o)
            {
                continue;
            }
            // The loan the place is reached through, and those it was made
            // through, are this access's own.
            let exempt = via.map(|l| self.ancestors_of(l)).unwrap_or_default();
            // A loan is one of the view's own possible places only if the
            // view (or a copy made of a variable for it) held it when it was
            // made: a loan its source variable got later (a new value given
            // by a later operand) is another view's.
            // And the chain stops at a variable that got a new value since
            // the view was made from it: its loans now are another view's.
            let mut chain = chain.clone();
            if let Some(k) = chain.iter().position(|v| st.stale.contains(v)) {
                chain.truncate(k + 1);
            }
            let own = |m: LoanId| {
                !chain.is_empty()
                    && chain.iter().enumerate().any(|(k, &v)| (k == 0 || self.cfg.bases[v].is_some()) && st.get(v).contains(&m))
                    && self.live[b][i].iter().filter(|&&v| Some(v) != skip && st.get(v).contains(&m)).all(|v| chain.contains(v))
            };
            // (Milestone LT2w, LD675: a clamped borrow through a read-only
            // loan is a read there, conflicting only with writable loans.)
            if matches!(acc, Acc::Write(_))
                && via.is_some_and(|l| (self.clamp.get() && !self.loans[l as usize].write) || self.clamped_ro.borrow().contains(&l))
            {
                let ro: BTreeSet<LoanId> = live.iter().copied().filter(|&l| self.loans[l as usize].write && (!st.reserved.contains(&l) || st.held.contains_key(&l))).collect();
                self.conflict_at(st, b, i, &ro, &path, approx, &exempt, &through, &reader, &own, Acc::Read, span, errs);
            } else {
                self.conflict_at(st, b, i, &live, &path, approx, &exempt, &through, &reader, &own, acc, span, errs);
            }
            if !errs.is_empty() {
                // A note on a conflict through a part of a one-lifetime
                // view struct (milestone LT3b, M3, LD465).
                if let Some(last) = errs.last_mut() {
                    let (l, diag) = (last.1, &mut last.0);
                    self.struct_part_note(st, place, l, diag);
                }
                return;
            }
        }
    }

    /// The local or parameter of a one-lifetime view struct (or a view of
    /// one) that view variable `v` was read from a part of (milestone
    /// LT3b, M3, LD465): along `v`'s copies and bases, through temporaries
    /// only, to a named variable of such a type. Not `v` itself, and not a
    /// tuple's element (a tuple isn't such a type: plan §38.34.11).
    fn struct_part(&self, v: Var) -> Option<usize> {
        let chain = self.chain(v);
        let (k, l) = chain.iter().enumerate().find_map(|(k, w)| self.cfg.local_var.iter().position(|x| *x == Some(*w)).map(|l| (k, l)))?;
        if k == 0 {
            return None;
        }
        let d = self.prog.defs();
        let ty = &self.f.locals[l].ty;
        let target = match ty {
            Type::Ptr(x, crate::types::View::Mut | crate::types::View::Const) => (**x).clone(),
            t => t.clone(),
        };
        let Type::Struct(sid) = target else { return None };
        let views = self.prog.structs[sid].fields.iter().filter(|(_, f)| crate::types::view_like(f, &d)).count();
        (crate::types::view_struct(&target, &d) && self.prog.two_lts(&target).is_none() && views >= 2).then_some(l)
    }

    /// M3's note and help (LD465) for conflict `diag` with loan `l`, made
    /// at `place`: the access through a part of a one-lifetime view
    /// struct that may view two places or more, else the loan taken so.
    /// None when the walk can't tell (the message stays main's).
    fn struct_part_note(&self, st: &State, place: &Place, l: LoanId, diag: &mut Diag) {
        let roots = |ls: &mut dyn Iterator<Item = &Path>| -> usize {
            let mut rs: Vec<Root> = Vec::new();
            for p in ls {
                if !rs.contains(&p.root) {
                    rs.push(p.root);
                }
            }
            rs.len()
        };
        let ln = &self.loans[l as usize];
        let root_text = path_text(self.prog, self.f, &Path { root: ln.path.root, proj: Vec::new() });
        // The access's side: the place's view, and its several roots.
        let access = match place {
            Place::View(v, _) if roots(&mut self.resolve(st, place).iter().map(|x| &x.0)) >= 2 => self.struct_part(*v).map(|o| (o, diag.span, true)),
            _ => None,
        };
        // The loan's side: the view the loan was made through.
        let loan = || {
            let site = ln.site;
            if roots(&mut self.loans.iter().filter(|x| x.site == site).map(|x| &x.path)) < 2 {
                return None;
            }
            self.cfg.blocks.iter().flat_map(|b| &b.evs).find_map(|ev| match ev {
                Ev::Borrow { site: s, place: Place::View(v0, _), .. } if *s == site => self.struct_part(*v0).map(|o| (o, self.site_span(l), false)),
                _ => None,
            })
        };
        let Some((o, at, is_access)) = access.or_else(loan) else { return };
        let oname = self.f.locals[o].name.clone();
        let target = match &self.f.locals[o].ty {
            Type::Ptr(x, _) => (**x).clone(),
            t => t.clone(),
        };
        let Type::Struct(sid) = target else { return };
        let sname = crate::names::shown_msg(&self.prog.structs[sid].name);
        let a_o = crate::names::a_code(&sname);
        let note = if is_access {
            format!("`{root_text}` is one of the places this view may view: it is read from a part of `{oname}`, and {a_o} keeps the views of all its parts in one lifetime")
        } else {
            format!("the view taken here may view `{root_text}`: it is made through a part of `{oname}`, and {a_o} keeps the views of all its parts in one lifetime")
        };
        diag.notes.push((if is_access { None } else { Some(at) }, note));
        // The help: a program's declaration, the part named from the text
        // (`o.w`) where it is there.
        if sname.starts_with('$') || self.prog.structs[sid].name.contains('$') {
            return;
        }
        // The span's text (`Program::texts`, by base position).
        let file = self.prog.texts.iter().rev().find(|(base, _)| *base <= at.lo as usize).and_then(|(base, text)| text.get(at.lo as usize - base..(at.hi as usize).saturating_sub(*base)));
        let field = file.and_then(|text| {
            let pat = format!("{oname}.");
            let i = text.find(&pat)?;
            let rest = &text[i + pat.len()..];
            let n: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            self.prog.structs[sid].fields.iter().any(|(f, _)| *f == n).then_some(n)
        });
        let help = match field {
            Some(w) => format!("give `{sname}` two lifetimes, `{w}`'s apart from the others' (`struct {sname}<'a, 'b>`, `{w}` written with `'b` and every other view field with `'a`), so its views are followed apart"),
            None => format!("give `{sname}` two lifetimes, the part this view is read from apart from the others' (`struct {sname}<'a, 'b>`), so its views are followed apart"),
        };
        diag.helps.push(help);
    }

    /// A view variable and the variables it was made from, through views
    /// made for one expression (`&p.next` from `p`).
    fn chain(&self, v: Var) -> Vec<Var> {
        let mut out = vec![v];
        let mut cur = v;
        while let Some(b) = self.cfg.bases[cur] {
            if out.contains(&b) {
                break;
            }
            out.push(b);
            cur = b;
        }
        out
    }

    /// `l` and all the loans it was made through (cached: the table is
    /// complete when conflicts are looked for).
    fn ancestors_of(&self, l: LoanId) -> std::rc::Rc<BTreeSet<LoanId>> {
        if let Some(a) = self.anc_cache.borrow().get(&l) {
            return a.clone();
        }
        let mut set = BTreeSet::new();
        self.ancestors(l, &mut set);
        let rc = std::rc::Rc::new(set);
        self.anc_cache.borrow_mut().insert(l, rc.clone());
        rc
    }

    #[allow(clippy::too_many_arguments)]
    fn conflict_at(&self, st: &State, b: usize, i: usize, live: &BTreeSet<LoanId>, path: &Path, approx: bool, exempt: &BTreeSet<LoanId>, through: &BTreeSet<LoanId>, reader: &BTreeSet<Vid>, own: &dyn Fn(LoanId) -> bool, acc: Acc, span: Span, errs: &mut Vec<Found>) {
        for &l in live {
            if exempt.contains(&l) {
                continue;
            }
            let ln = &self.loans[l as usize];
            if ln.param.is_some() {
                continue; // a parameter's own loan: other paths can't reach it
            }
            let writes = ln.write && !self.acts_reserved(st, l, reader);
            let bad = match acc {
                Acc::Write(_) => true,
                Acc::Read | Acc::Shallow => writes,
            };
            if !bad || !overlap(path, approx || acc != Acc::Shallow, &ln.path, ln.approx) || own(l) {
                continue;
            }
            let prio = match acc {
                // A drop's conflict is told only when the loan has no other
                // error (milestone A, AD15: D4's or GuardEnd's).
                Acc::Write(Doing::Drop(_)) => 0,
                Acc::Write(Doing::BorrowWrite | Doing::Lend) => 2,
                Acc::Write(_) => 3,
                Acc::Read | Acc::Shallow => 1,
            };
            errs.push((self.report(st, b, i, path, acc, span, l, through), l, prio));
            return;
        }
    }

    /// A call of a Kl function while a view of a global's heap memory is
    /// live: the function could free or grow it.
    fn across_call(&self, st: &State, b: usize, i: usize, span: Span, name: &str, errs: &mut Vec<Found>) {
        // (A sort's or `retain`'s library function: by its written name,
        // milestone J-b.)
        let sorts = name.starts_with("$slice.");
        let name = &crate::jlib::shown_j(name);
        for l in self.live_loans(st, b, i, None) {
            let ln = &self.loans[l as usize];
            if !ln.global_owner {
                continue;
            }
            let Root::Global(g) = ln.path.root else { continue };
            let gname = &crate::names::shown(&self.prog.globals[g].name);
            let callee = if name.starts_with("the ") { name.to_string() } else { format!("`{name}`") };
            // An automatic drop running a user `Drop` (milestone A, B1).
            let head = match name.strip_prefix(crate::borrow::DROP_CALL) {
                Some(rest) => format!("a view of `{gname}`, a top-level variable that owns memory, is in use across {rest}"),
                None => format!("a view of `{gname}`, a top-level variable that owns memory, is in use across this call to {callee}"),
            };
            let mut d = Diag::error(span, head).note(Some(self.site_span(l)), "the view is taken here");
            if let Some(u) = self.next_use(st, b, i, l) {
                d = d.note(Some(u), "and used here, after the call");
            }
            if name.starts_with("the C function") {
                d = d.note(None, "C can call back into Kl, through any `export fn`, while it runs");
            }
            if sorts {
                d = d.help(format!("call it on a local instead: `swap` `{gname}` with a local `var`, call it there, and `swap` them back"));
            }
            errs.push((d.note(
                None,
                format!("a function can free or grow what a top-level variable owns (it can use `{gname}` too), which would leave the view pointing at freed memory; pass the function its own owner or a copy, use an index, or take the view after the call"),
            ), l, 6));
            return;
        }
    }

    /// The lifetimes of a parameter's placeholder loan `la` (milestone
    /// LT1, plan §38.5.1; LT1b-2, R4): its parameter's index, whether it
    /// is a held one, and its labels: the parameter's own or held set
    /// (LT1's), or, for a split parameter's `Held(p, k)`, the one label
    /// of its lifetime `k`. None for any other loan.
    fn placeholder(&self, r: &crate::names::regions::FnRegions, la: &Loan) -> Option<(usize, bool, Vec<u32>)> {
        let k = la.param.and_then(|p| self.f.params.iter().position(|&q| q == p))?;
        match la.path.root {
            Root::Param(_) => Some((k, false, r.own.get(k)?.clone())),
            Root::Held(p, j) => {
                let split = self.prog.split_ty(&self.f.locals[p].ty);
                match (split, r.split.get(k).and_then(|s| s.as_ref())) {
                    (Some((h, ..)), Some(s)) if s.held == h => Some((k, true, vec![s.lts[j as usize]])),
                    // (A by-value parameter split by its type but not by
                    // its signature: its own lifetimes, whole.)
                    (Some((false, ..)), _) => Some((k, true, r.own.get(k)?.clone())),
                    _ => Some((k, true, r.held.get(k)?.clone())),
                }
            }
            _ => None,
        }
    }

    /// LD31 (milestone LT1, plan §38.5.1): a value given at a `'static`
    /// position holds no loan but a copy of a `'static` placeholder (a
    /// view made through one, a child, is no copy: it views a part the
    /// caller may change). (Milestone LT1b-2: a split placeholder is
    /// static when its one label outlives `'static`.)
    fn static_arg(&self, st: &State, v: Var, span: Span, head: &str, errs: &mut Vec<Found>) {
        let regions = self.prog.regions_of(self.f);
        for &l in st.get(v) {
            let ln = &self.loans[l as usize];
            let ok = match (ln.param, &ln.path.root) {
                (Some(_), Root::Param(_) | Root::Held(..)) if ln.path.proj.is_empty() => regions.and_then(|r| self.placeholder(r, ln)).is_some_and(|(_, _, ls)| !ls.is_empty() && ls.iter().all(|&x| regions.unwrap().outlives(x, crate::names::regions::STATIC))),
                _ => false,
            };
            if ok {
                continue;
            }
            let what = path_text(self.prog, self.f, &ln.path);
            let site = self.site_span(l);
            let d = Diag::error(span, format!("{head}, but this holds a view of `{what}`, which may not live that long"));
            let d = if site == span || site.hi <= site.lo { d } else { d.note(Some(site), "the view is taken here") };
            let d = d.note(None, "a `'static` position takes only views of what lives as long as the program (string literals, constants, a `'static` parameter's views)");
            errs.push((d, l, 5));
            return;
        }
    }

    /// X7 (milestone LT2x, plan §38.36.2, LD557): a holder used outside the
    /// allow-list must hold no loan, but copies of a `'static` placeholder.
    fn confine(&self, st: &State, v: Var, span: Span, head: &str, errs: &mut Vec<Found>) {
        let regions = self.prog.regions_of(self.f);
        for &l in st.get(v) {
            let ln = &self.loans[l as usize];
            let ok = match (ln.param, &ln.path.root) {
                (Some(_), Root::Param(_) | Root::Held(..)) if ln.path.proj.is_empty() => regions.and_then(|r| self.placeholder(r, ln)).is_some_and(|(_, _, ls)| !ls.is_empty() && ls.iter().all(|&x| regions.unwrap().outlives(x, crate::names::regions::STATIC))),
                _ => false,
            };
            if ok {
                continue;
            }
            // (What the loan is, in words: a parameter's placeholder is the
            // caller's views, a temporary's root raw memory or a temporary,
            // the built review's MINOR 7.)
            let what = match (&ln.param, &ln.path.root) {
                (Some(_), Root::Param(p) | Root::Held(p, _)) => format!("what its caller gave `{}`", self.f.locals[*p].name),
                (_, Root::Temp(_)) => "a temporary, or memory reached through a raw pointer, which klc doesn't follow".to_string(),
                _ => format!("a view of `{}`", path_text(self.prog, self.f, &ln.path)),
            };
            let site = self.site_span(l);
            let d = crate::borrow::confine_diag_pub(span, head, Some(&what));
            let d = if site == span || site.hi <= site.lo { d } else { d.note(Some(site), "the view is taken here") };
            errs.push((d, l, 5));
            return;
        }
    }

    /// `Ev::Ret` by labels (milestone LT1, plan §38.5.1, LD113): in a
    /// function routed by its lifetimes, every loan a returned view holds
    /// is made through a parameter's placeholder whose lifetimes all
    /// outlive the result's (the caller routes it by them), or none.
    /// Milestone LT1b-2 (R4, LD258, LD273): a split result's, per
    /// lifetime: the loans its leaves of lifetime `j` hold (by its
    /// records) against that lifetime's label, and any loan in no leaf's
    /// record against every label.
    fn returned_lt(&self, r: &crate::names::regions::FnRegions, st: &State, v: Var, span: Span, errs: &mut Vec<Found>) {
        use crate::names::regions::Ret;
        let all: Vec<u32> = match &r.ret {
            Ret::Labels(l) => l.clone(),
            _ => Vec::new(),
        };
        if let Some((_, rl)) = r.ret_split
            && let Ret::Labels(_) = r.ret
            && let Some(leaves) = self.prog.split_leaves(&self.f.ret)
        {
            let mut seen: BTreeSet<LoanId> = BTreeSet::new();
            for j in 0..2u8 {
                let mut set: BTreeSet<LoanId> = BTreeSet::new();
                for (p, _) in leaves.iter().filter(|x| x.1 == j) {
                    set.extend(self.rec(st, v, p));
                }
                let set: BTreeSet<LoanId> = set.intersection(st.get(v)).copied().collect();
                seen.extend(set.iter().copied());
                if self.returned_by(r, &set, &[rl[j as usize]], span, errs) {
                    return;
                }
            }
            let rest: BTreeSet<LoanId> = st.get(v).difference(&seen).copied().collect();
            self.returned_by(r, &rest, &all, span, errs);
            return;
        }
        self.returned_by(r, st.get(v), &all, span, errs);
    }

    /// `returned_lt`'s check of the loans `ls` at the result's lifetimes
    /// `rl`; whether it told an error.
    fn returned_by(&self, r: &crate::names::regions::FnRegions, ls: &BTreeSet<LoanId>, rl: &[u32], span: Span, errs: &mut Vec<Found>) -> bool {
        use crate::names::regions::Ret;
        let fname = &match self.prog.funcs.iter().position(|g| std::ptr::eq(g, self.f)) {
            Some(id) => self.prog.msg_name(id),
            None => crate::names::shown(&self.f.name),
        };
        let shown = |ls: &[u32]| ls.iter().map(|&l| format!("`{}`", r.show(l))).collect::<Vec<_>>().join(" and ");
        for &l in ls {
            let mut anc = BTreeSet::new();
            self.ancestors(l, &mut anc);
            let mut wrong: Option<(usize, bool, Vec<u32>, LoanId)> = None;
            let ok = anc.iter().any(|&a| {
                let la = &self.loans[a as usize];
                match self.placeholder(r, la) {
                    Some((k, held, labels)) => {
                        let ok = r.lives_for(k, &labels, rl);
                        if !ok {
                            wrong = Some((k, held, labels, a));
                        }
                        ok
                    }
                    None => false,
                }
            });
            if ok {
                continue;
            }
            let ln = &self.loans[l as usize];
            let site = self.site_span(l);
            let d = match wrong {
                Some((k, held, labels, a)) => {
                    let p = &self.f.locals[self.f.params[k]].name;
                    // (A split parameter's lifetime: its parts, `t.y`.)
                    let what = match self.loans[a as usize].path.root {
                        Root::Held(id, _) if held && self.prog.split_ty(&self.f.locals[id].ty).is_some() && r.split.get(k).is_some_and(|s| s.is_some()) => {
                            // (All the lifetime's parts: the placeholder stands
                            // for them all, N5.)
                            let t = path_text(self.prog, self.f, &self.loans[a as usize].path);
                            if t.contains('{') { format!("one of `{t}`") } else { format!("`{t}`") }
                        }
                        _ if held => format!("what `{p}` holds"),
                        _ => format!("what `{p}` views"),
                    };
                    let lts = shown(&labels);
                    if let Ret::E6Pending(q) = r.ret {
                        let qn = &self.f.locals[self.f.params[q]].name;
                        Diag::error(span, format!("`{fname}` returns a view of {what}, but its result's elided lifetime is `{qn}`'s"))
                            .note(None, format!("with no lifetime written in the result, it views what `{qn}` views or holds (the receiver's, when there are several candidates)"))
                            .help(format!("name the lifetime the result lives for, on `{p}` and the result: `fn f<'b>(.., {p}: ..<'b>) -> ..<'b>`"))
                    } else {
                        Diag::error(span, format!("`{fname}` returns a view of {what}, which lives for {lts}, but its result lives for {}", shown(rl)))
                            .note(None, "the caller takes the result to view only what the parameters of the result's lifetime view (or what outlives it)")
                            .help(format!("give `{p}` the result's lifetime, or declare that its lifetime outlives the result's (`'b: 'a`)"))
                    }
                }
                None => {
                    let (what, gone) = match ln.path.root {
                        Root::Local(id) if self.f.locals[id].param => (format!("`{}`, a parameter passed by value (the function's own copy)", self.f.locals[id].name), true),
                        Root::Local(id) => (format!("`{}`, a local variable", self.f.locals[id].name), true),
                        Root::Temp(_) => ("a temporary value".to_string(), true),
                        Root::Global(g) => (format!("the top-level variable `{}`", crate::names::shown(&self.prog.globals[g].name)), false),
                        Root::Param(id) => (format!("what `{}` views", self.f.locals[id].name), false),
                        Root::Held(id, _) => (format!("what `{}` holds", self.f.locals[id].name), false),
                    };
                    let msg = if gone { format!("`{fname}` returns a view of {what}, which is gone when `{fname}` returns") } else { format!("`{fname}` returns a view of {what}, but its result lives for {}", shown(rl)) };
                    Diag::error(span, msg).note(None, "a returned view must view what a parameter of the result's lifetime views; return a value instead (a copy, an owner, or an index)")
                }
            };
            let d = if site == span || site.hi <= site.lo { d } else { d.note(Some(site), "the view is taken here") };
            errs.push((d, l, 5));
            return true;
        }
        false
    }

    /// The one-input rule in the body: a returned view must view what
    /// the view parameter views (or be static).
    fn returned(&self, st: &State, v: Var, span: Span, errs: &mut Vec<Found>) {
        if let Some(r) = self.prog.regions_of(self.f) {
            return self.returned_lt(r, st, v, span, errs);
        }
        // An instance's are its template's (invariant 9).
        let views: Vec<usize> = self.prog.sources_of(self.f).into_iter().map(|i| self.f.params[i]).collect();
        if views.len() > 1 {
            return; // the signature is reported
        }
        // (A trait `impl`'s method by the name users see: milestone W's
        // review, core m-6.)
        let fname = &match self.prog.funcs.iter().position(|g| std::ptr::eq(g, self.f)) {
            Some(id) => self.prog.msg_name(id),
            None => crate::names::shown(&self.f.name),
        };
        for &l in st.get(v) {
            let mut anc = BTreeSet::new();
            self.ancestors(l, &mut anc);
            if anc.iter().any(|&a| self.loans[a as usize].param.is_some_and(|p| views.contains(&p))) {
                continue;
            }
            let ln = &self.loans[l as usize];
            let (what, gone) = match ln.path.root {
                Root::Local(id) if self.f.locals[id].param => (format!("`{}`, a parameter passed by value (the function's own copy)", self.f.locals[id].name), true),
                Root::Local(id) => (format!("`{}`, a local variable", self.f.locals[id].name), true),
                Root::Temp(_) => ("a temporary value".to_string(), true),
                Root::Global(g) => (format!("the top-level variable `{}`", crate::names::shown(&self.prog.globals[g].name)), false),
                Root::Param(id) => (format!("what `{}` views", self.f.locals[id].name), false),
                Root::Held(id, _) => (format!("what `{}` holds", self.f.locals[id].name), false),
            };
            let msg = if gone {
                format!("`{fname}` returns a view of {what}, which is gone when `{fname}` returns")
            } else if views.is_empty() {
                format!("`{fname}` returns a view of {what}, but a function with no view parameter may return only a static str")
            } else {
                format!("`{fname}` returns a view of {what}, but its callers take the result for a view of what `{}` views", self.f.locals[views[0]].name)
            };
            let help = match views.first() {
                Some(&p) => format!("a returned view must view what the view parameter `{}` views; return a value instead (a copy, an owner, or an index)", self.f.locals[p].name),
                None => "return a value instead (a copy, an owner such as a String or a `box T`, or an index), or take the storage as a view parameter and return a view of it".to_string(),
            };
            let site = self.site_span(l);
            let d = Diag::error(span, msg);
            let d = if site == span { d } else { d.note(Some(site), "the view is taken here") };
            errs.push((d.note(None, help), l, 5));
            return;
        }
    }

    /// A call's view arguments must not view the same place when one of
    /// them may write it, even through copies of one view.
    fn apart(&self, st: &State, args: &[(Var, bool)], span: Span, errs: &mut Vec<Found>) {
        for (i, &(vi, wi)) in args.iter().enumerate() {
            for &(vj, wj) in &args[i + 1..] {
                if !wi && !wj {
                    continue;
                }
                // (A view instance's loans: two read-only ones don't
                // conflict, milestone V-a.)
                let per_loan = self.cfg.per_loan.contains(&vi) || self.cfg.per_loan.contains(&vj);
                let ro = |a: LoanId, b: LoanId| per_loan && !self.loans[a as usize].write && !self.loans[b as usize].write;
                if let Some((li, lj)) = self.overlapping(st, vi, vj, &ro) {
                    let name = path_text(self.prog, self.f, self.wide(li, lj));
                    let d = Diag::error(span, format!("this call gets two views of `{name}`, and may write through one of them"));
                    let d = if li == lj {
                        d.note(Some(self.site_span(li)), "both are this view, passed twice")
                    } else {
                        d.note(Some(self.site_span(li)), "one is taken here").note(Some(self.site_span(lj)), "and the other here")
                    };
                    let d = d.note(None, "a function takes its view parameters to be apart, so it may write through one while it reads through the other; pass one view, or copy the value");
                    // (Milestone LT1+, LD726: a `for` loop's view of an
                    // element, after a setter stored a view in the sequence,
                    // is taken through that view too: the built review's
                    // MINOR 2, a cost.)
                    let d = if self.cfg.any_flow && li != lj && per_loan {
                        d.note(None, "a setter in this function stored a view in what the first view is made from (a sequence's elements, which klc doesn't tell apart, or a struct): the first view now carries it too (a cost of plan §38.35, LD726)").help("in a `for` loop over an owner, loop over the indexes instead: `for i in 0..xs.len { xs[i].set(..); }`")
                    } else {
                        d
                    };
                    errs.push((d, li, 4));
                    return;
                }
            }
        }
    }

    /// A view closure's captures (milestone J, the second verification's
    /// BLOCKER 1): its body takes them to be apart, so two that view one
    /// place, one of them writably (by its field's type, JD57), are
    /// refused where the closure is made. A pair where one is a view the
    /// closure literal itself takes (`&v` of a captured `v`) is left to
    /// the loan check, which reports it at the borrow (the third
    /// verification's NIT 2).
    fn apart_captures(&self, st: &State, caps: &[(Var, bool, String, Span, bool)], span: Span, errs: &mut Vec<Found>) {
        let fresh = |l: LoanId| {
            let ln = &self.loans[l as usize];
            let s = self.site_span(l);
            ln.param.is_none() && s.lo >= span.lo && s.hi <= span.hi && s.hi > s.lo
        };
        for (i, ci) in caps.iter().enumerate() {
            for cj in &caps[i + 1..] {
                if !ci.1 && !cj.1 {
                    continue;
                }
                if let Some((li, lj)) = self.overlapping(st, ci.0, cj.0, &|li, lj| fresh(li) || fresh(lj)) {
                    let (a, b) = (&self.loans[li as usize], &self.loans[lj as usize]);
                    let wide = self.wide(li, lj);
                    let name = path_text(self.prog, self.f, wide);
                    let mut d = Diag::error(span, format!("this closure captures `{}` and `{}`, two views of `{name}`, and may write through one of them", ci.2, cj.2))
                        .note(Some(ci.3), format!("`{}` is used here", ci.2))
                        .note(Some(cj.3), format!("`{}` is used here", cj.2));
                    // Where a copy's view was taken (a parameter's own
                    // view needs no note: it is the parameter).
                    for (c, l, ln) in [(ci, li, a), (cj, lj, b)] {
                        if ln.param.is_none() && (li != lj || l == li && std::ptr::eq(c, ci)) {
                            let s = self.site_span(l);
                            if s.hi > s.lo {
                                d = d.note(Some(s), format!("`{}` holds a view of `{}`, taken here", c.2, path_text(self.prog, self.f, &ln.path)));
                            }
                        }
                    }
                    d = d.note(None, "a closure's body takes what it captures to be apart, as a function takes its view parameters, so it may write through one while it reads through the other");
                    // The help: the capture named as the place's root is
                    // the original; take the other's view inside the
                    // closure from it.
                    let root = match wide.root {
                        Root::Local(id) | Root::Param(id) => Some(self.f.locals[id].name.clone()),
                        _ => None,
                    };
                    let orig = [(ci, a), (cj, b)].into_iter().find(|(c, _)| Some(&c.2) == root.as_ref());
                    let copy = [(ci, a), (cj, b)].into_iter().find(|(c, _)| Some(&c.2) != root.as_ref());
                    let help = match (orig, copy) {
                        // A copied closure beside the view it holds.
                        _ if ci.4 != cj.4 => {
                            let (c, o) = if ci.4 { (ci, cj) } else { (cj, ci) };
                            format!("make `{}` inside this closure, so that it views `{name}` through this closure's `{}`, and the closure captures one view", c.2, o.2)
                        }
                        (Some((o, ol)), Some((c, cl))) if cl.path.proj.len() <= ol.path.proj.len() => {
                            format!("use `{}` in the closure where it uses `{}` (both view `{name}`), so the closure captures one view", o.2, c.2)
                        }
                        // An element or payload: the path doesn't say which.
                        (Some((o, _)), Some((c, cl))) if cl.path.proj.iter().any(|p| !matches!(p, Proj::Field(_))) || cl.approx => format!(
                            "take the view inside the closure: make `{}` there from `{}`, as it is made here (read-only, `*const T` or `[]const T`, if the closure must be `Fn`), so the closure captures only `{}`; or copy what it reads into a value before the closure",
                            c.2, o.2, o.2
                        ),
                        (Some((o, _)), Some((c, cl))) => format!(
                            "take the view inside the closure: write `{}` there in place of `{}`, so the closure captures only `{}`; or copy what it reads into a value before the closure",
                            path_text(self.prog, self.f, &cl.path),
                            c.2,
                            o.2
                        ),
                        _ => format!("capture one of them: use one of `{}` and `{}` in the body, or copy what it reads into a value before the closure", ci.2, cj.2),
                    };
                    errs.push((d.help(help), li, 4));
                    return;
                }
            }
        }
    }

    /// The first two loans of the sets `a` and `b` (in order) whose paths
    /// overlap and that `skip` doesn't leave out.
    fn overlapping_sets(&self, a: &BTreeSet<LoanId>, b: &BTreeSet<LoanId>, skip: &dyn Fn(LoanId, LoanId) -> bool) -> Option<(LoanId, LoanId)> {
        for &la in a {
            for &lb in b {
                let (x, y) = (&self.loans[la as usize], &self.loans[lb as usize]);
                if (x.path.prefix_of(&y.path) || y.path.prefix_of(&x.path)) && !skip(la, lb) {
                    return Some((la, lb));
                }
            }
        }
        None
    }

    /// The first two loans of `a` and `b` (in order) whose paths overlap
    /// and that `skip` doesn't leave out: the check of a call's arguments,
    /// a closure's captures and a tuple's elements (each its own `skip`).
    fn overlapping(&self, st: &State, a: Var, b: Var, skip: &dyn Fn(LoanId, LoanId) -> bool) -> Option<(LoanId, LoanId)> {
        self.overlapping_sets(st.get(a), st.get(b), skip)
    }

    /// The shorter of two overlapping loans' paths (the place named).
    fn wide(&self, a: LoanId, b: LoanId) -> &Path {
        let (x, y) = (&self.loans[a as usize].path, &self.loans[b as usize].path);
        if x.proj.len() <= y.proj.len() { x } else { y }
    }

    /// A place a tuple's views view, for its messages (milestone TH, the
    /// review's MINOR 7): what a tuple or `Option` parameter's views
    /// point to by its name, not as a slice's elements (`t[..]`) or a
    /// pointer's target (`*o`).
    fn tuple_place(&self, p: &Path) -> String {
        if let Root::Param(id) = p.root
            && p.proj.is_empty()
            && !matches!(self.f.locals[id].ty, crate::types::Type::Ptr(..) | crate::types::Type::Slice(..) | crate::types::Type::Str)
            && !crate::types::is_closure(&self.f.locals[id].ty, &self.prog.defs())
        {
            return format!("what `{}` views", self.f.locals[id].name);
        }
        format!("`{}`", path_text(self.prog, self.f, p))
    }

    /// A tuple literal's views (milestone TH, plan §31): whatever gets the
    /// tuple takes them to be apart (a function its tuple parameter's
    /// elements, a closure the tuple it captures; a copy out of one element
    /// doesn't conflict with a write through another), so two that view
    /// one place, one of them writably, are refused where the tuple is
    /// made, as a call's view arguments are. Writably by the loans (the
    /// review's MAJOR 3: one of the two overlapping loans is a write), the
    /// elements' types only the first filter. Two elements the must-apart
    /// relation shows apart (`State::apart`: `(t.1, t.0)`, `let (x, y) = t;
    /// (y, x)`) are; else each element's own loans decide (`own`). A view
    /// the literal itself takes is checked where
    /// it is taken (`(&x, &x)`, `(&x, p)`: the loan check reports it
    /// there), so a pair is left to it when both are taken in the literal,
    /// or one is a view of a place taken there (not through a view).
    fn apart_elems(&self, st: &State, elems: &[Elem], span: Span, errs: &mut Vec<Found>) {
        let fresh = |l: LoanId| {
            let ln = &self.loans[l as usize];
            let s = self.site_span(l);
            ln.param.is_none() && s.lo >= span.lo && s.hi <= span.hi && s.hi > s.lo
        };
        let skip = |li: LoanId, lj: LoanId| {
            let (a, b) = (&self.loans[li as usize], &self.loans[lj as usize]);
            let (fi, fj) = (fresh(li), fresh(lj));
            !(a.write || b.write) || (fi && fj) || (fi && a.parents.is_empty()) || (fj && b.parents.is_empty())
        };
        for (i, ei) in elems.iter().enumerate() {
            for ej in &elems[i + 1..] {
                if !ei.write && !ej.write {
                    continue;
                }
                if st.has_fact(&(ei.var, Vec::new()), &(ej.var, Vec::new())) {
                    continue;
                }
                // (By each element's own loans: a view taken out of a tuple
                // has its element's, where known, not all the tuple's: the
                // third verification's MAJOR 1.)
                let Some((li, lj)) = self.overlapping_sets(self.own(st, ei.var), self.own(st, ej.var), &skip) else { continue };
                // (A tuple element known element by element: apart if each
                // of its elements is, by the facts or their own loans.)
                if self.holders_apart(st, &(ei.var, Vec::new()), &ei.ty, &(ej.var, Vec::new()), &ej.ty, &skip, 8) {
                    continue;
                }
                let (a, b) = (&self.loans[li as usize], &self.loans[lj as usize]);
                let wide = self.wide(li, lj);
                // An element copied out of a tuple's element holds all that
                // tuple's loans: it may view any of them, so no one place is
                // named, nor where one was taken (the verification's MINOR
                // 3).
                let (hi, hj) = (self.inherited(st, ei.var), self.inherited(st, ej.var));
                let name = if hi || hj { "one place".to_string() } else { self.tuple_place(wide) };
                let one = |e: &Elem| e.name.as_ref().map_or_else(|| "this element".to_string(), |n| format!("`{n}`"));
                let mut d = if hi || hj {
                    Diag::error(span, "this tuple holds two views that may view one place, and one of them is writable")
                } else {
                    Diag::error(span, format!("this tuple holds two views of {name}, and one of them is writable"))
                }
                .note(Some(ei.span), format!("one is {}", one(ei)))
                .note(Some(ej.span), format!("and the other is {}", one(ej)));
                for (e, h) in [(ei, hi), (ej, hj)] {
                    if h {
                        d = d.note(Some(e.span), "this is an element of a tuple, so it may view anything that tuple views");
                    }
                }
                // Where a view an element holds was taken (a parameter's own
                // view needs no note: it is the parameter; nor one taken in
                // the element itself).
                if hi || hj {
                } else if li == lj {
                    let s = self.site_span(li);
                    if a.param.is_none() && s.hi > s.lo {
                        d = d.note(Some(s), format!("both are the view of {} taken here", self.tuple_place(&a.path)));
                    }
                } else {
                    for (e, l, ln) in [(ei, li, a), (ej, lj, b)] {
                        let s = self.site_span(l);
                        if ln.param.is_none() && s.hi > s.lo && !(s.lo >= e.span.lo && s.hi <= e.span.hi) {
                            let who = e.name.as_ref().map_or_else(|| "the element".to_string(), |n| format!("`{n}`"));
                            d = d.note(Some(s), format!("{who} holds a view of {}, taken here", self.tuple_place(&ln.path)));
                        }
                    }
                }
                d = d.note(None, "whatever gets a tuple takes its views to be apart, as a function takes its view parameters, so it may write through one of them while it reads through the other");
                // The help: an element named as the place's root is the one
                // to keep; the other's view is taken from it where it is
                // used.
                let root = match wide.root {
                    Root::Local(id) | Root::Param(id) => Some(self.f.locals[id].name.clone()),
                    _ => None,
                };
                let keep = [ei, ej].into_iter().find(|e| e.name.is_some() && e.name == root);
                let other = [ei, ej].into_iter().find(|e| e.name != root);
                let help = match (keep, other) {
                    _ if hi || hj => "give the tuple views of apart places: different elements of one tuple, as it is taken apart (`t.1`, `t.0`), or views made where they are used".to_string(),
                    (Some(k), Some(o)) => format!(
                        "keep one view of {name} in the tuple: drop {} and make its view from {} where it is used, or put a copy of the value it reads in its place",
                        one(o),
                        one(k)
                    ),
                    _ => format!("keep one view of {name} in the tuple: make the other where it is used, from the one kept, or put a copy of the value it reads in its place"),
                };
                // A view instance's literal (milestone V-a, plan §32.8.4):
                // said of it, not of a tuple.
                let d = match self.cfg.lit_names.get(&(span.lo, span.hi)) {
                    Some(n) => {
                        let mut d = d;
                        d.msg = d.msg.replacen("this tuple", &format!("this `{n}`"), 1);
                        for (_, t) in &mut d.notes {
                            if t.starts_with("whatever gets a tuple") {
                                *t = format!("whatever gets a `{n}` takes its views to be apart, as a tuple's, so it may write through one of them while it reads through the other");
                            }
                        }
                        d
                    }
                    None => d,
                };
                errs.push((d.help(help), li, 4));
                return;
            }
        }
    }

    /// A store inside a leaf (milestone LT-S, rule 3, LD58, LD69, LD73):
    /// the new value checked apart from everything the leaf held and from
    /// the leaf's siblings in the root local, whatever their types; an
    /// error where the store is made.
    #[allow(clippy::too_many_arguments)]
    fn leaf_store(&self, st: &State, new: Option<Var>, old: Var, ty: &Type, at: &[u32], others: &[Vec<u32>], leaves: &[Vec<u32>], span: Span, holder: &str) -> Option<Found> {
        // (LTSf-4: an owner whose elements hold no writable view, `[dyn]*const
        // R`, `[dyn]*const dyn Tr`, gives nothing a writable way through its
        // elements, read-only to the end (VB49); the leaf's own record is
        // then no conflict. Its siblings are checked as always.)
        let d = self.prog.defs();
        let leaf_writes = self.type_at(ty, at).and_then(|t| crate::types::owner_elem(&t).cloned()).is_none_or(|e| crate::types::view_writes(&e, &d));
        let mut qs: Vec<Vec<u32>> = if leaf_writes { vec![at.to_vec()] } else { Vec::new() };
        qs.extend(others.iter().cloned());
        let (ln, lo) = qs.iter().find_map(|q| self.elem_pair_conflict(st, new, old, ty, at, q, leaves, span))?;
        let (a, bl) = (&self.loans[ln as usize], &self.loans[lo as usize]);
        let name = self.tuple_place(self.wide(ln, lo));
        let mut d = Diag::error(span, format!("this would give `{holder}` two views of {name}, and one of them is writable"));
        let s = self.site_span(ln);
        if a.param.is_none() && s.hi > s.lo && !(s.lo >= span.lo && s.hi <= span.hi) {
            d = d.note(Some(s), format!("the view stored is taken here, of {}", self.tuple_place(&a.path)));
        }
        let s = self.site_span(lo);
        if bl.param.is_none() && s.hi > s.lo {
            d = d.note(Some(s), format!("`{holder}` already holds a view of {}, taken here", self.tuple_place(&bl.path)));
        } else {
            d = d.note(None, format!("`{holder}` already holds a view of {}", self.tuple_place(&bl.path)));
        }
        let d = d
            .note(None, "the views an owner holds are one holder: whatever is given it, or a view of one of its elements, may write through one view while it reads through another")
            .help("store a view of another place, or keep the two views in different variables");
        Some((d, ln, 4))
    }

    /// A view given to an element of a tuple holding views (milestone TH):
    /// it must be apart from the tuple's other elements (`others`), as a
    /// tuple literal's are: by the must-apart relation, or by the loans,
    /// each other element's own where known (`elem_pair_conflict`). If not,
    /// the error is kept, to be reported where the tuple is used while it
    /// may hold both (§31.2).
    #[allow(clippy::too_many_arguments)]
    fn apart_elem_assign(&self, st: &State, b: usize, i: usize, new: Option<Var>, old: Var, ty: &Type, at: &[u32], others: &[Vec<u32>], leaves: &[Vec<u32>], span: Span, tuple: &str) {
        let Some((ln, lo)) = self.elem_conflict(st, new, old, ty, at, others, leaves, span) else { return };
        let new = new.expect("a conflict has a view");
        let (a, bl) = (&self.loans[ln as usize], &self.loans[lo as usize]);
        // A view copied out of a tuple's element holds all that tuple's
        // loans (the tuple is one view, §9): it may view any of them, so
        // no one of them is named (the verification's MINOR 3).
        let inherited = self.inherited(st, new);
        let mut d = if inherited {
            Diag::error(span, format!("this gives the tuple `{tuple}` two views that may view one place, and one of them is writable"))
                .note(None, "the view given is an element of a tuple, so it may view anything that tuple views")
        } else {
            let name = self.tuple_place(self.wide(ln, lo));
            let mut d = Diag::error(span, format!("this gives the tuple `{tuple}` two views of {name}, and one of them is writable"));
            let s = self.site_span(ln);
            if a.param.is_none() && s.hi > s.lo && !(s.lo >= span.lo && s.hi <= span.hi) {
                d = d.note(Some(s), format!("the view given is taken here, of {}", self.tuple_place(&a.path)));
            }
            let s = self.site_span(lo);
            if bl.param.is_none() && s.hi > s.lo {
                d = d.note(Some(s), format!("`{tuple}` holds a view of {}, taken here", self.tuple_place(&bl.path)));
            } else {
                d = d.note(None, format!("`{tuple}` holds a view of {}", self.tuple_place(&bl.path)));
            }
            d
        };
        d = d.note(None, "whatever gets a tuple takes its views to be apart, as a function takes its view parameters, so it may write through one of them while it reads through the other");
        let help = format!("give the element a view apart from what `{tuple}` holds, or make the view where it is used; to swap two elements, assign both before `{tuple}` is used (`let x = {tuple}.0; {tuple}.0 = {tuple}.1; {tuple}.1 = x;`) or the whole tuple (`{tuple} = ({tuple}.1, {tuple}.0);`)");
        let found = (d.help(help), ln, 4);
        // Where the tuple is used while it may hold both (§31.2).
        self.elem_diags.borrow_mut().insert((b as u32, i as u32), found);
    }

    /// Is `v` a view copied out of a tuple's element (milestone TH): an
    /// exact part below a value, holding that value's loans?
    fn inherited(&self, st: &State, v: Var) -> bool {
        st.inh.contains(&v)
    }

    /// The element assignments a use of a tuple that may hold two views of
    /// one place reports (milestone TH, §31.2): any event reading a
    /// variable with a taint but a copy of it (its taint goes with it), an
    /// element assignment's copy of the tuple before, the tuple's own new
    /// value, and the element (or a part of it) the assignment gave the view
    /// to (`let x = t.0; t.0 = t.1; *t.0 += 1; t.1 = x;`: as Rust, which
    /// takes `t.1` for moved there, `t.0` for usable). The other elements
    /// may be what that view views: using one is the error.
    fn fire(&self, st: &State, b: usize, i: usize) {
        if st.taint.is_empty() {
            return;
        }
        let ev = &self.cfg.blocks[b].evs[i];
        let view = |p: &Place| match p {
            Place::View(v, _) => Some(*v),
            _ => None,
        };
        let reads: Vec<(Var, Option<Span>)> = match ev {
            Ev::Copy { srcs, .. } if srcs.len() == 1 => Vec::new(),
            Ev::Copy { dst, srcs } | Ev::Made { dst, srcs, .. } => srcs.iter().filter(|s| *s != dst).map(|s| (*s, None)).collect(),
            Ev::Part { src, path, exact, .. } => {
                let src = self.th_direct.get(&(b, i)).unwrap_or(src);
                if let Some(t) = st.taint.get(src) {
                    let mut fired = self.elem_fired.borrow_mut();
                    for &(b0, i0) in t {
                        // (Only an element the view given may conflict with,
                        // or what holds one: q04's `t.2` mid-swap is not.)
                        let unproven = self.unproven(st, *src, b0, i0);
                        if !*exact || unproven.iter().any(|q| related(path, q)) {
                            fired.entry((b0, i0)).or_insert(None);
                        }
                    }
                }
                Vec::new()
            }
            Ev::Borrow { place, span, .. } | Ev::Read { place, span, .. } | Ev::Write { place, span, .. } | Ev::Move { place, span, .. } => view(place).map(|v| (v, Some(*span))).into_iter().collect(),
            Ev::Use(v, span) | Ev::Ret(v, span) | Ev::Static(v, span, _) | Ev::Confine(v, span, _) | Ev::Activate(v, span, _) => vec![(*v, Some(*span))],
            Ev::Args(args, span) => args.iter().map(|(v, _)| (*v, Some(*span))).collect(),
            Ev::Captures(caps, span) => caps.iter().map(|c| (c.0, Some(*span))).collect(),
            Ev::Elems(elems, _) => elems.iter().map(|e| (e.var, Some(e.span))).collect(),
            Ev::Apart(a, c, span) => vec![(*a, Some(*span)), (*c, Some(*span))],
            Ev::ElemAssign { new: Some(v), span, .. } => vec![(*v, Some(*span))],
            _ => Vec::new(),
        };
        for (v, sp) in reads {
            if let Some(t) = st.taint.get(&v) {
                let mut fired = self.elem_fired.borrow_mut();
                for k in t {
                    // (Where it is used, by a span when one has one.)
                    let e = fired.entry(*k).or_insert(sp);
                    if e.is_none() {
                        *e = sp;
                    }
                }
            }
        }
    }

    /// `swap`'s two places (milestone I, the second verification's BLOCKER
    /// 1): two views of one owner, one of them made by a call (an opaque
    /// loan: it points somewhere inside what it was made from), are
    /// refused, as Rust refuses two `&mut` of one value (E0499).
    fn apart_swap(&self, st: &State, a: Var, b: Var, span: Span, errs: &mut Vec<Found>) {
        for &li in st.get(a) {
            for &lj in st.get(b) {
                let (x, y) = (&self.loans[li as usize], &self.loans[lj as usize]);
                if !(x.approx || y.approx) || !(x.path.prefix_of(&y.path) || y.path.prefix_of(&x.path)) {
                    continue;
                }
                let name = path_text(self.prog, self.f, if x.path.proj.len() <= y.path.proj.len() { &x.path } else { &y.path });
                let d = Diag::error(span, format!("`swap` gets two writable views of `{name}`"))
                    .note(Some(self.site_span(li)), "one is taken here")
                    .note(Some(self.site_span(lj)), "and the other here")
                    .note(None, "at least one was made by a call (`index_mut`, a method returning a view), which may have moved what the other views; swap through one view, or with `take` and a local");
                errs.push((d, li, 4));
                return;
            }
        }
    }

    /// A view in use across an automatic drop of what it views (milestone
    /// A, plan §27.5).
    #[allow(clippy::too_many_arguments)]
    fn drop_report(&self, st: &State, b: usize, i: usize, path: &Path, at: DropAt, span: Span, l: LoanId) -> Diag {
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
        let (msg, help) = match path.root {
            Root::Local(id) if self.f.locals[id].name == "lent$" => {
                let ty = crate::types::TypeDisplay { ty: &self.f.locals[id].ty, defs: self.prog.defs() }.to_string();
                (
                    format!("this temporary ({}) is dropped {when} while a view of it is in use", crate::names::a_code(&ty)),
                    "keep it in a variable (`let s = ...;`) and use a view of that".to_string(),
                )
            }
            Root::Temp(t) => {
                let ty = self.cfg.temps.get(&t).map(|(_, ty, _)| crate::types::TypeDisplay { ty, defs: self.prog.defs() }.to_string()).unwrap_or_default();
                (
                    format!("this temporary ({}) is dropped {when} while a view of it is in use", crate::names::a_code(&ty)),
                    "keep it in a variable (`let s = ...;`) and use a view of that".to_string(),
                )
            }
            // A method's temporary receiver (`self$T.f$`, plan §27.3.5).
            Root::Local(id) if self.f.locals[id].name.starts_with("self$") => {
                let name = path_text(self.prog, self.f, path);
                (format!("`{name}` is dropped here, {when}, while a view of it is in use"), "keep the value in a variable (`let v = ...;`) and call the method on that".to_string())
            }
            _ => {
                let name = path_text(self.prog, self.f, path);
                (
                    format!("`{name}` is dropped here, {when}, while a view of it is in use"),
                    format!("a view can't outlive what it views: declare `{name}` in the block where the view is used, or copy out what you need"),
                )
            }
        };
        let site = self.site_span(l);
        let mut d = Diag::error(span, msg).note(Some(site), "the view is taken here");
        if let Some(u) = self.next_use(st, b, i, l)
            && u != span
            && u != site
        {
            d = d.note(Some(u), "and used here, later");
        }
        d.help(help)
    }

    fn site_span(&self, l: LoanId) -> Span {
        let ln = &self.loans[l as usize];
        match ln.param {
            Some(id) => self.f.locals[id].span,
            None => self.cfg.sites.get(ln.site as usize).copied().unwrap_or_default(),
        }
    }

    /// Where a view holding loan `l` is next used after event `i` of block
    /// `b` (the first such use found, following copies of it).
    fn next_use(&self, st: &State, b: usize, i: usize, l: LoanId) -> Option<Span> {
        let holders: BTreeSet<Var> = self.live[b][i].iter().copied().filter(|&v| st.get(v).contains(&l)).collect();
        let mut seen = vec![false; self.cfg.blocks.len()];
        let mut todo: Vec<(usize, usize, BTreeSet<Var>)> = vec![(b, i + 1, holders)];
        while let Some((blk, start, mut hs)) = todo.pop() {
            for ev in &self.cfg.blocks[blk].evs[start.min(self.cfg.blocks[blk].evs.len())..] {
                match ev {
                    Ev::Use(v, s) | Ev::Activate(v, s, _) | Ev::Ret(v, s) if hs.contains(v) => return Some(*s),
                    Ev::Read { place: Place::View(v, _), span, .. }
                    | Ev::Write { place: Place::View(v, _), span, .. }
                    | Ev::Move { place: Place::View(v, _), span, .. }
                    | Ev::Borrow { place: Place::View(v, _), span, .. }
                        if hs.contains(v) =>
                    {
                        return Some(*span);
                    }
                    Ev::Copy { dst, srcs } => {
                        if srcs.iter().any(|s| hs.contains(s)) {
                            hs.insert(*dst);
                        } else {
                            hs.remove(dst);
                        }
                    }
                    Ev::Borrow { dst, .. } | Ev::Clear(dst) | Ev::Param(dst, _) | Ev::ParamPart(dst, _, _) => {
                        hs.remove(dst);
                    }
                    _ => {}
                }
            }
            for &s in &self.cfg.blocks[blk].succ {
                if !seen[s] {
                    seen[s] = true;
                    todo.push((s, 0, hs.clone()));
                }
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    fn report(&self, st: &State, b: usize, i: usize, path: &Path, acc: Acc, span: Span, l: LoanId, through: &BTreeSet<LoanId>) -> Diag {
        let ln = &self.loans[l as usize];
        let name = path_text(self.prog, self.f, path);
        let lname = path_text(self.prog, self.f, &ln.path);
        let msg = match acc {
            Acc::Read | Acc::Shallow => format!("cannot use `{name}` while a writable view of `{lname}` is in use"),
            Acc::Write(d) => {
                let verb = match d {
                    Doing::Assign => "assign to",
                    Doing::Append => "append to",
                    Doing::Change => "change",
                    Doing::Move => "move",
                    Doing::Free => "free",
                    Doing::BorrowWrite => "take a writable view of",
                    Doing::Lend => "lend a writable view of",
                    Doing::Rebind => "bind",
                    Doing::GuardEnd => "end",
                    Doing::Remake => "make again",
                    Doing::Drop(_) => "drop",
                };
                let which = if ln.write { "a view" } else { "a read-only view" };
                if let Doing::Drop(at) = d {
                    return self.drop_report(st, b, i, path, at, span, l);
                }
                if d == Doing::Remake {
                    "this value is made again here (on another pass through the loop) while a view of the one made last time is in use".to_string()
                } else if d == Doing::GuardEnd {
                    format!("a view of `{name}` is in use after this guard, but the guard only borrows `{name}`: if it fails, the next arm binds the value again")
                } else if d == Doing::Rebind {
                    format!("`{name}` gets a new value here (again, in a loop) while a view of its old one, `{lname}`, is in use")
                } else if d == Doing::Lend {
                    format!("cannot {verb} `{name}` to this call while {which} of `{lname}` is in use")
                } else {
                    format!("cannot {verb} `{name}` while {which} of `{lname}` is in use")
                }
            }
        };
        let site = self.site_span(l);
        if self.cfg.match_sites.contains(&ln.site) && ln.param.is_none() {
            return Diag::error(span, msg)
                .note(Some(site), "the `match` holds what it matches here, until an arm is chosen")
                .note(None, "a guard may only read what is matched (an arm binds from it after the guard): change it in the arm's body instead");
        }
        let looped = self.cfg.loop_sites.contains(&ln.site) && ln.param.is_none();
        let mut d = Diag::error(span, msg).note(Some(site), if looped { "the `for` loop views it here, until the loop ends" } else { "the view is taken here" });
        // A reserved argument made through a writable view in use: say
        // that view is (plan §29); not through `c[i]`'s `index_mut`, a
        // call the program doesn't write, which keeps the plain message.
        // The view it is made through that the access doesn't go through
        // (one taken before the argument, if any is).
        let mut cands: Vec<LoanId> = ln.parents.iter().copied().filter(|&p| self.site_span(p) != site).collect();
        cands.sort_by_key(|&p| (through.contains(&p), self.site_span(p).lo >= site.lo, std::cmp::Reverse(self.site_span(p).lo)));
        let parent = cands.first().copied();
        let call = parent.and_then(|p| self.cfg.call_sites.get(&self.loans[p as usize].site));
        let from_call = call.is_some();
        let hidden = call.is_some_and(|(_, hidden)| *hidden);
        let held = matches!(acc, Acc::Read | Acc::Shallow) && st.held.contains_key(&l) && parent.is_some() && !hidden;
        if held && let Some(p) = parent {
            let ps = self.site_span(p);
            let what = match call {
                // The read may go through this view's loans, but not
                // through the same value on every path (LH5).
                _ if through.contains(&p) => "from this writable view, which is in use until the call: the read goes through it on some paths only (a join, or a loop), not through the same view on every one".to_string(),
                Some((name, _)) if name.starts_with("the ") => format!("from the view {name} returns, which is in use from its call"),
                Some((name, _)) => format!("from the view `{name}` returns, which is in use from its call"),
                None if ps.lo >= site.lo => "from this writable view, taken on an earlier pass of the loop, which is in use until the call".to_string(),
                None => "from this writable view, which is in use until the call".to_string(),
            };
            d = d.note(Some(ps), what);
        }
        if let Some(u) = self.next_use(st, b, i, l)
            && u != span
            && u != site
        {
            d = d.note(Some(u), if held { "and used here, by the call it is an argument of" } else { "and used here, later" });
        }
        if held {
            let what = if from_call { "the view a call returns, which is in use, writable, from that call on" } else { "a writable view taken before, so what it views stays in use, writable, from that view on" };
            return d
                .note(None, format!("an argument's view of a place is only reserved until its call (two-phase), so later arguments may still read the place; this one is made through {what}"))
                .help(if from_call {
                    "work out the later argument first: bind it to a local before the call (`let x = ...;`) and pass the local"
                } else {
                    "work out the later argument first: bind it to a local before the call (`let x = ...;`) and pass the local; or read the place through the same view the argument is made from"
                });
        }
        if looped {
            let mut seq = ln.path.clone();
            while matches!(seq.proj.last(), Some(Proj::Deref | Proj::Index)) {
                seq.proj.pop();
            }
            let sname = path_text(self.prog, self.f, &seq);
            let base = crate::names::postfix_operand(&sname);
            return d.note(None, format!("to change `{sname}` in the loop, go through its indexes instead (`for i in 0..{base}.len`)"));
        }
        let grows = matches!(acc, Acc::Write(Doing::Append | Doing::Free | Doing::Move | Doing::Assign | Doing::Change)) && ln.path.proj.len() > path.proj.len() && ln.path.proj[path.proj.len()..].contains(&Proj::Deref);
        let help = if acc == Acc::Write(Doing::Remake) {
            "a temporary value lives until its expression runs again; keep the value in a variable declared outside the loop, or copy out what you need"
        } else if acc == Acc::Write(Doing::GuardEnd) {
            "a guard may read its bindings, but keep nothing that views them: copy out what you need, or test in the arm's body"
        } else if grows {
            "growing, freeing, moving or replacing an owner can move what it holds elsewhere, and the view would point at freed memory; finish with the view first (or take it again afterwards), or keep an index instead of a view"
        } else {
            "while a view is in use, nothing else may write what it views (and nothing may read what a writable view views); finish with the view first, keep an index instead of a view, or copy the value out"
        };
        d.note(None, help)
    }
}

/// `path` + `proj`, cut at MAX_PROJ.
fn extend(path: &Path, approx: bool, proj: &[Proj]) -> (Path, bool) {
    if approx {
        return (path.clone(), true);
    }
    let mut p = path.clone();
    p.proj.extend_from_slice(proj);
    if p.proj.len() > MAX_PROJ {
        p.proj.truncate(MAX_PROJ);
        return (p, true);
    }
    (p, false)
}

/// Do an access of path `a` (`deep`: through owners) and a loan of path
/// `l` touch the same memory?
fn overlap(a: &Path, deep: bool, l: &Path, _l_approx: bool) -> bool {
    if a.root != l.root {
        return false;
    }
    if l.prefix_of(a) {
        return true;
    }
    if a.prefix_of(l) {
        // The loan is of a part of the place: a shallow read touches it
        // only if the part is inline (not behind an owner).
        return deep || !l.proj[a.proj.len()..].contains(&Proj::Deref);
    }
    false
}

/// The variables live after each event of each block, and when each block
/// starts.
fn liveness(cfg: &Cfg, drops: &BTreeSet<u32>) -> (Vec<Vec<BTreeSet<Var>>>, Vec<BTreeSet<Var>>) {
    let n = cfg.blocks.len();
    let mut live_in: Vec<BTreeSet<Var>> = vec![BTreeSet::new(); n];
    let mut changed = true;
    while changed {
        changed = false;
        for b in (0..n).rev() {
            let mut live: BTreeSet<Var> = BTreeSet::new();
            for &s in &cfg.blocks[b].succ {
                live.extend(live_in[s].iter().copied());
            }
            for ev in cfg.blocks[b].evs.iter().rev() {
                transfer(ev, &mut live, drops);
            }
            if live != live_in[b] {
                live_in[b] = live;
                changed = true;
            }
        }
    }
    let mut out = Vec::with_capacity(n);
    for b in 0..n {
        let mut live: BTreeSet<Var> = BTreeSet::new();
        for &s in &cfg.blocks[b].succ {
            live.extend(live_in[s].iter().copied());
        }
        let evs = &cfg.blocks[b].evs;
        let mut after = vec![BTreeSet::new(); evs.len()];
        for k in (0..evs.len()).rev() {
            after[k] = live.clone();
            transfer(&evs[k], &mut live, drops);
        }
        out.push(after);
    }
    (out, live_in)
}

/// The variables an event reads for milestone TH's facts (`State::apart`,
/// `eloans`, `taint`, `inh`), and those it names at all.
fn th_vars(ev: &Ev) -> (Vec<Var>, Vec<Var>) {
    let view = |p: &Place| match p {
        Place::View(v, _) => vec![*v],
        _ => Vec::new(),
    };
    let (reads, sets): (Vec<Var>, Vec<Var>) = match ev {
        Ev::Borrow { dst, place, .. } => (view(place), vec![*dst]),
        Ev::Copy { dst, srcs } => (srcs.clone(), vec![*dst]),
        Ev::Clear(v) | Ev::Param(v, _) | Ev::ParamPart(v, _, _) | Ev::ParamHeld(v, _, _) | Ev::Valid { dst: v, .. } => (Vec::new(), vec![*v]),
        Ev::HeldWrite { new, via, .. } => ([*via].into_iter().chain(*new).collect(), Vec::new()),
        Ev::Use(v, _) | Ev::Activate(v, _, _) | Ev::Ret(v, _) | Ev::Static(v, _, _) | Ev::Confine(v, _, _) => (vec![*v], Vec::new()),
        Ev::Read { place, .. } | Ev::Write { place, .. } | Ev::Move { place, .. } => (view(place), Vec::new()),
        Ev::Args(args, _) => (args.iter().map(|a| a.0).collect(), Vec::new()),
        Ev::Captures(caps, _) => (caps.iter().map(|c| c.0).collect(), Vec::new()),
        Ev::Elems(elems, _) => (elems.iter().map(|e| e.var).collect(), Vec::new()),
        Ev::Made { dst, srcs, fields } => (srcs.iter().copied().chain(fields.iter().filter_map(|f| f.1)).collect(), vec![*dst]),
        Ev::Part { dst, src, .. } => (vec![*src], vec![*dst]),
        Ev::ElemAssign { new, old, tuple, .. } => ([*old, *tuple].into_iter().chain(*new).collect(), Vec::new()),
        Ev::Apart(a, b, _) => (vec![*a, *b], Vec::new()),
        Ev::Merge { lent } => (lent.clone(), Vec::new()),
        Ev::Flow { lent, from, .. } => (lent.iter().chain(from).copied().collect(), Vec::new()),
        Ev::Records { dst, per, .. } => (per.to_vec(), vec![*dst]),
        _ => (Vec::new(), Vec::new()),
    };
    let all = reads.iter().chain(&sets).copied().collect();
    (reads, all)
}

/// The variable whose tuple the `Part` at `evs[k]` may be taken from
/// directly (`Loans::th_direct`): a copy of it copied again just before.
fn th_origin(evs: &[Ev], k: usize) -> Option<Var> {
    if k < 2 {
        return None;
    }
    if let Ev::Copy { dst: v, srcs } = &evs[k - 2]
        && let [s] = srcs[..]
        && s != *v
        && let Ev::Copy { dst: t, srcs: s2 } = &evs[k - 1]
        && s2[..] == [*v]
        && t != v
        && let Ev::Part { dst: pd, src: ps, .. } = &evs[k]
        && pd == t
        && ps == v
    {
        return Some(s);
    }
    None
}

/// Milestone TH's dead variables after each event (`Loans::th_dead`): by
/// the liveness of `th_vars`' reads, a superset of `liveness`'s, so the
/// facts at a block's end are as before.
fn th_dead(cfg: &Cfg) -> Vec<Vec<Vec<Var>>> {
    let n = cfg.blocks.len();
    // (Only a `Copy` setting a variable it doesn't read, or the like,
    // ends what it held; `Part`, `Made`, `Valid` follow the `Copy` that
    // set theirs.)
    let back = |evs: &[Ev], k: usize, live: &mut BTreeSet<Var>| {
        match &evs[k] {
            Ev::Borrow { dst, .. } | Ev::Copy { dst, .. } | Ev::Clear(dst) | Ev::Param(dst, _) | Ev::ParamPart(dst, _, _) | Ev::ParamHeld(dst, _, _) => {
                live.remove(dst);
            }
            _ => {}
        }
        live.extend(th_vars(&evs[k]).0);
        live.extend(th_origin(evs, k));
    };
    let mut live_in: Vec<BTreeSet<Var>> = vec![BTreeSet::new(); n];
    let mut changed = true;
    while changed {
        changed = false;
        for b in (0..n).rev() {
            let mut live: BTreeSet<Var> = BTreeSet::new();
            for &s in &cfg.blocks[b].succ {
                live.extend(live_in[s].iter().copied());
            }
            let evs = &cfg.blocks[b].evs;
            for k in (0..evs.len()).rev() {
                back(evs, k, &mut live);
            }
            if live != live_in[b] {
                live_in[b] = live;
                changed = true;
            }
        }
    }
    let mut out = Vec::with_capacity(n);
    for b in 0..n {
        let mut live: BTreeSet<Var> = BTreeSet::new();
        for &s in &cfg.blocks[b].succ {
            live.extend(live_in[s].iter().copied());
        }
        let evs = &cfg.blocks[b].evs;
        let mut dead = vec![Vec::new(); evs.len()];
        for k in (0..evs.len()).rev() {
            let mut d: Vec<Var> = th_vars(&evs[k]).1.into_iter().filter(|v| !live.contains(v)).collect();
            d.sort_unstable();
            d.dedup();
            dead[k] = d;
            back(evs, k, &mut live);
        }
        out.push(dead);
    }
    out
}

/// Liveness backwards across one event.
/// (Milestone TH's `Part`, `Made`, `Elems` and `ElemAssign` read only
/// variables that a `Copy` next to them in the same block reads or sets
/// (`Elems` the literal's, before it; the others their own, after it), so
/// they add nothing here: `Loans::new` checks the latter in debug builds.)
fn transfer(ev: &Ev, live: &mut BTreeSet<Var>, drops: &BTreeSet<u32>) {
    match ev {
        Ev::Borrow { dst, place, .. } => {
            live.remove(dst);
            if let Place::View(v, _) = place {
                live.insert(*v);
            }
        }
        Ev::Copy { dst, srcs } => {
            live.remove(dst);
            live.extend(srcs.iter().copied());
        }
        Ev::Clear(dst) | Ev::Param(dst, _) | Ev::ParamPart(dst, _, _) | Ev::ParamHeld(dst, _, _) => {
            live.remove(dst);
        }
        Ev::Use(v, _) | Ev::Activate(v, _, _) | Ev::Ret(v, _) | Ev::Static(v, _, _) | Ev::Confine(v, _, _) => {
            live.insert(*v);
        }
        Ev::HeldWrite { new, via, .. } => {
            live.insert(*via);
            live.extend(*new);
        }
        Ev::Drop { id, held: Some(v), .. } if drops.contains(id) => {
            live.insert(*v);
        }
        // (Milestone LT1x: the merge reads what the call lent.)
        Ev::Merge { lent } => {
            live.extend(lent.iter().copied());
        }
        // (Milestone LT1+: a flow reads what it lends and flows.)
        Ev::Flow { lent, from, .. } => {
            live.extend(lent.iter().chain(from).copied());
        }
        // (Milestone LT1b-2: a result's records read what was routed.)
        Ev::Records { per, .. } => {
            live.extend(per.iter().copied());
        }
        Ev::Read { place: Place::View(v, _), .. } | Ev::Write { place: Place::View(v, _), .. } | Ev::Move { place: Place::View(v, _), .. } => {
            live.insert(*v);
        }
        _ => {}
    }
}
