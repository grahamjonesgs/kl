//! `klc dump-hir --raw --at B|C|D --sh5` (hidden, self-hosting SH5a0; SH5's
//! design §2.1 and Revision 1): the `sh5` section of a raw dump, what klk's
//! port of the ownership, borrowing and lifetime passes is compared with.
//!
//! Every hook here is a no-op unless `--sh5` is on (`on`), and records only
//! between its hooks, as `builder_inputs` does; nothing here changes what
//! klc does. The section, after the builder's `inputs` lines and before
//! `diagnostics`:
//!
//! - `sh5-a diagnostics N`: the diagnostics' count at hook A (those before
//!   are the checker's, SH2's);
//! - the records at A: `obligation` and `view-obligation` lines, as pushed;
//! - the records at B (hook B reached): `verdicts`, `view_verdicts`,
//!   `lt_leaves`, `t_outlives`, maps sorted;
//! - `pass LABEL FROM TO`: the diagnostics each pass after hook A pushed
//!   (indices into the list, `TO` exclusive; `-`: to the list's end, the
//!   passes after mono, which may return early), each when it ends: a
//!   pass inside another (mono's, inside `mono`) comes before it, and a
//!   diagnostic is its innermost pass's. `debug` is a debug klc's checks;
//!   `mono` and `late` hold SH3's and SH4b's passes after hook C;
//! - at B, what ran between hooks B and C; at C, between C and D:
//!   `classes`, each graph borrow.rs built (`cfg #K F<id> at LABEL xpart
//!   [..] flowing [..]`, its blocks, events and fields, `end-cfg`; one
//!   built again the same is `cfg #K F<id> at LABEL ... same`),
//!   `fn-diags` (a function's check, before `check_with`'s dedup),
//!   `own-diags` (own.rs's), `final xpart [..] flowing [..]` and
//!   `inst-regions`;
//! - at D: `inst_regions` whole and `own_instances`;
//! - `site I FILE:LINE`: where klc made each diagnostic of the list;
//! - `end-sh5`.
//!
//! Types are by raw id (`Canon`'s raw mode), maps sorted, strings `{:?}`;
//! an expression's or a match arm's address (borrow.rs keys temporaries,
//! moves, assignments' old values and arms' remainders by it) is its
//! number in a pre-order walk of the function's body (`own::walk_block`):
//! `x7`, `a2`. Each printer destructures fully: a new field or variant
//! doesn't compile until it is printed.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use super::{esc, plan_text, regions_text, sp, Canon, RAW};
use crate::borrow::{Cfg, Ev, MoveSite, Owner, Path, Place, Proj, Root};
use crate::diag::{Diag, Span};
use crate::hir::{self, Program};
use crate::names::Globals;
use crate::types::Type;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    /// 0 before hook B, 1 between B and C, 2 between C and D, 3 after D.
    static PHASE: Cell<u8> = const { Cell::new(0) };
    /// What the next graphs are built for (`cfg_at`).
    static AT: Cell<&'static str> = const { Cell::new("other") };
    static AT_A: Cell<Option<usize>> = const { Cell::new(None) };
    static RECS_A: RefCell<String> = const { RefCell::new(String::new()) };
    static RECS_B: RefCell<String> = const { RefCell::new(String::new()) };
    static PASSES: RefCell<Vec<(&'static str, usize, usize)>> = const { RefCell::new(Vec::new()) };
    /// The lines between the dump's hook and the next.
    static LINES: RefCell<String> = const { RefCell::new(String::new()) };
    static AT_D: RefCell<String> = const { RefCell::new(String::new()) };
    /// Each graph's text printed so far, with its number.
    static SEEN: RefCell<HashMap<String, usize>> = RefCell::new(HashMap::new());
    /// `KLC_SH5_TIMES` set: when the dump started (each hook's time goes to
    /// stderr, for the gate's cost, SH5's design R6).
    static START: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

/// `KLC_SH5_TIMES`: the seconds since the dump started, at hook `h`.
fn time(h: &str) {
    if let Some(t) = START.with(Cell::get) {
        eprintln!("sh5-time {h} {:.3}", t.elapsed().as_secs_f64());
    }
}

/// `--sh5` given.
pub fn set(on: bool) {
    ON.with(|x| x.set(on));
    PHASE.with(|x| x.set(0));
    AT.with(|x| x.set("other"));
    AT_A.with(|x| x.set(None));
    for c in [&RECS_A, &RECS_B, &LINES, &AT_D] {
        c.with(|x| x.borrow_mut().clear());
    }
    PASSES.with(|x| x.borrow_mut().clear());
    SEEN.with(|x| x.borrow_mut().clear());
    START.with(|x| x.set((on && std::env::var_os("KLC_SH5_TIMES").is_some()).then(std::time::Instant::now)));
}

pub fn on() -> bool {
    ON.with(Cell::get)
}

/// Hooks B, C and D reached (dump_hir's hooks).
pub(super) fn phase(n: u8) {
    if on() {
        PHASE.with(|x| x.set(n));
        time(["A", "B", "C", "D"][n as usize]);
    }
}

/// Is this between the raw dump's hook and the next?
fn recording() -> bool {
    if !on() {
        return false;
    }
    let p = PHASE.with(Cell::get);
    match RAW.with(Cell::get) {
        Some('B') => p == 1,
        Some('C') => p == 2,
        _ => false,
    }
}

/// A pass after hook A pushed the diagnostics `from..to` (check.rs, borrow.rs
/// and mono.rs, around each pass).
pub fn pass(label: &'static str, from: usize, to: usize) {
    if on() {
        PASSES.with(|x| x.borrow_mut().push((label, from, to)));
    }
}

/// What the graphs borrow.rs builds next are for: `classes`, `pass1`,
/// `pass2` or `flow`.
pub fn cfg_at(label: &'static str) {
    if on() {
        AT.with(|x| x.set(label));
    }
}

fn opt_sp(s: &Option<Span>) -> String {
    s.map_or("-".to_string(), sp)
}

/// A diagnostic as `dump::diagnostics` prints it, indented, with its site.
fn diag_lines(o: &mut String, d: &Diag, ind: &str) {
    let Diag { span, warning, msg, notes, helps, fixes: _, site } = d;
    let _ = writeln!(o, "{ind}diag {} {} {} {}", span.lo, span.hi, if *warning { "warning" } else { "error" }, esc(msg));
    for (s, n) in notes {
        match s {
            Some(s) => {
                let _ = writeln!(o, "{ind}  note {} {} {}", s.lo, s.hi, esc(n));
            }
            None => {
                let _ = writeln!(o, "{ind}  note - - {}", esc(n));
            }
        }
    }
    for h in helps {
        let _ = writeln!(o, "{ind}  help {}", esc(h));
    }
    let _ = writeln!(o, "{ind}  site {}:{}", site.file(), site.line());
}

// ---- at hook A and B ----------------------------------------------------------

/// Hook A: the obligations callonly.rs and viewparams.rs check once the
/// verdicts are known, as pushed.
pub fn at_a(g: &Globals, ndiags: usize) {
    if !on() {
        return;
    }
    AT_A.with(|x| x.set(Some(ndiags)));
    time("A");
    let c = Canon { d: g.defs(), fns: Vec::new(), raw: true };
    let mut o = String::new();
    for ob in g.obligations.borrow().iter() {
        let crate::check::Obligation { func, param, arg, span, unit, stmt_lo } = ob;
        let _ = writeln!(o, "obligation F{func} P{param} {} {} {} unit {unit} stmt {stmt_lo:?}", c.ty(arg), span.lo, span.hi);
    }
    for ob in g.view_obligations.borrow().iter() {
        let crate::check::ViewObligation { param, arg, span, gens, targs, stmt_lo, j, implicit, rule } = ob;
        let gs: Vec<String> = gens.iter().map(|p| format!("P{p}")).collect();
        let ts: Vec<String> = targs.iter().map(|t| c.ty(t)).collect();
        let _ = writeln!(o, "view-obligation P{param} {} {} {} gens [{}] targs [{}] stmt {stmt_lo:?} j {j} implicit {implicit:?} rule {}", c.ty(arg), span.lo, span.hi, gs.join(" "), ts.join(", "), rule.as_ref().map_or("-".to_string(), |t| c.ty(t)));
    }
    RECS_A.with(|x| *x.borrow_mut() = o);
}

/// Hook B: the verdicts and the lifetimes' records the program carries.
pub(super) fn at_b(prog: &Program) {
    if !on() {
        return;
    }
    let reason = |r: &Option<(Span, String)>| match r {
        None => "ok".to_string(),
        Some((s, m)) => format!("{} {m:?}", sp(*s)),
    };
    let crate::check::Verdicts { call_only, result_only } = &prog.verdicts;
    let mut o = String::new();
    for (name, m) in [("call_only", call_only), ("result_only", result_only)] {
        let mut v: Vec<(&(usize, usize), &Option<(Span, String)>)> = m.iter().collect();
        v.sort_by_key(|x| *x.0);
        let l: Vec<String> = v.iter().map(|((f, p), r)| format!("(F{f} P{p} {})", reason(r))).collect();
        let _ = writeln!(o, "verdicts {name} [{}]", l.join(" "));
    }
    match &prog.view_verdicts {
        None => o.push_str("view_verdicts none\n"),
        Some(crate::check::ViewVerdicts { admits }) => {
            let mut v: Vec<(&usize, &Option<(Span, String)>)> = admits.iter().collect();
            v.sort_by_key(|x| *x.0);
            let l: Vec<String> = v.iter().map(|(p, r)| format!("(P{p} {})", reason(r))).collect();
            let _ = writeln!(o, "view_verdicts admits [{}]", l.join(" "));
        }
    }
    let mut ll: Vec<_> = prog.lt_leaves.iter().collect();
    ll.sort_by_key(|x| *x.0);
    let ll: Vec<String> = ll
        .iter()
        .map(|(k, v)| {
            let k = match k {
                crate::names::regions::DeclKey::Struct(i) => format!("S{i}"),
                crate::names::regions::DeclKey::Enum(i) => format!("E{i}"),
            };
            format!("({k} {v:?})")
        })
        .collect();
    let _ = writeln!(o, "lt_leaves [{}]", ll.join(" "));
    let mut to: Vec<_> = prog.t_outlives.iter().collect();
    to.sort_by_key(|x| *x.0);
    let to: Vec<String> = to.iter().map(|(f, v)| format!("(F{f} [{}])", v.iter().map(|(p, n)| format!("(P{p} {n:?})")).collect::<Vec<_>>().join(" "))).collect();
    let _ = writeln!(o, "t_outlives [{}]", to.join(" "));
    RECS_B.with(|x| *x.borrow_mut() = o);
}

/// Hook D: LT2u's regions of every instance it checks, and which.
pub(super) fn at_d(prog: &Program) {
    if !on() || RAW.with(Cell::get) != Some('D') {
        return;
    }
    let c = Canon { d: prog.defs(), fns: Vec::new(), raw: true };
    let mut v: Vec<String> = prog.inst_regions.iter().map(|((g, targs), r)| format!("inst-region F{g} [{}] {}", c.tys(targs), regions_text(r))).collect();
    v.sort();
    let mut o = String::new();
    for l in v {
        let _ = writeln!(o, "{l}");
    }
    let mut oi: Vec<usize> = prog.own_instances.iter().copied().collect();
    oi.sort_unstable();
    let _ = writeln!(o, "own_instances {oi:?}");
    AT_D.with(|x| *x.borrow_mut() = o);
}

// ---- between B and C, and C and D --------------------------------------------------

fn line(s: String) {
    LINES.with(|x| {
        let mut x = x.borrow_mut();
        x.push_str(&s);
        x.push('\n');
    });
}

/// `held_classes`' answer.
pub fn classes(c: &crate::borrow::Classes) {
    if !recording() {
        return;
    }
    let mut v: Vec<_> = c.iter().collect();
    v.sort_by_key(|x| *x.0);
    let l: Vec<String> = v
        .iter()
        .map(|(f, (class, part))| {
            let part = match part {
                None => "top".to_string(),
                Some((p, exact)) => format!("{p:?}:{exact}"),
            };
            format!("(F{f} {class:?} {part})")
        })
        .collect();
    line(format!("classes [{}]", l.join(" ")));
}

/// `check_with`'s xpart and flowing functions, at its end.
pub fn final_sets(xpart: &crate::borrow::Xpart, flowing: &BTreeSet<usize>) {
    if !recording() {
        return;
    }
    let x: Vec<String> = xpart.iter().map(|(f, g)| format!("(F{f} {})", g.map_or("-".to_string(), |g| format!("F{g}")))).collect();
    line(format!("final xpart [{}] flowing {:?}", x.join(" "), flowing.iter().collect::<Vec<_>>()));
}

/// One function's check in `check_with`: its diagnostics before the dedup.
pub fn fn_diags(id: usize, ds: &[Diag]) {
    if !recording() {
        return;
    }
    let mut o = format!("fn-diags F{id} {}\n", ds.len());
    for d in ds {
        diag_lines(&mut o, d, "  ");
    }
    LINES.with(|x| x.borrow_mut().push_str(&o));
}

/// own.rs's check of one function: what it pushed.
pub fn own_diags(id: usize, ds: &[Diag]) {
    if !recording() {
        return;
    }
    let mut o = format!("own-diags F{id} {}\n", ds.len());
    for d in ds {
        diag_lines(&mut o, d, "  ");
    }
    LINES.with(|x| x.borrow_mut().push_str(&o));
}

/// `fill_call_regions`: an admitted call's callee and type arguments, and
/// their regions.
pub fn inst_regions(prog: &Program, g: usize, targs: &[Type], r: &crate::names::regions::FnRegions) {
    if !recording() {
        return;
    }
    let c = Canon { d: prog.defs(), fns: Vec::new(), raw: true };
    line(format!("inst-regions F{g} [{}] {}", c.tys(targs), regions_text(r)));
}

/// The numbers of a function's expressions and match arms (pre-order),
/// by address.
struct Addrs {
    exprs: HashMap<usize, usize>,
    arms: HashMap<usize, usize>,
}

impl Addrs {
    fn of(f: &hir::Func) -> Addrs {
        let mut exprs = HashMap::new();
        let mut arms = HashMap::new();
        crate::own::walk_block(
            &f.body,
            &mut |e| {
                let n = exprs.len();
                exprs.insert(e as *const hir::Expr as usize, n);
                if let hir::ExprKind::Match(_, a) = &e.kind {
                    for arm in a {
                        let n = arms.len();
                        arms.insert(arm as *const hir::Arm as usize, n);
                    }
                }
            },
            &mut |_| {},
        );
        Addrs { exprs, arms }
    }

    fn x(&self, a: usize) -> String {
        self.exprs.get(&a).map_or("x?".to_string(), |n| format!("x{n}"))
    }

    fn arm(&self, a: usize) -> String {
        self.arms.get(&a).map_or("a?".to_string(), |n| format!("a{n}"))
    }
}

fn path_s(p: &Path) -> String {
    let Path { root, proj } = p;
    let mut o = match root {
        Root::Local(l) => format!("L{l}"),
        Root::Global(g) => format!("G{g}"),
        Root::Temp(t) => format!("T{t}"),
        Root::Param(l) => format!("P{l}"),
        Root::Held(l, k) => format!("H{l}:{k}"),
    };
    projs(&mut o, proj);
    o
}

fn projs(o: &mut String, proj: &[Proj]) {
    for p in proj {
        match p {
            Proj::Field(k) => {
                let _ = write!(o, ".{k}");
            }
            Proj::Index => o.push_str("[]"),
            Proj::Deref => o.push('*'),
            Proj::Payload(v, k) => {
                let _ = write!(o, ".v{v}:{k}");
            }
            Proj::Union => o.push('|'),
        }
    }
}

fn place_s(p: &Place) -> String {
    match p {
        Place::Path(p) => path_s(p),
        Place::View(v, proj) => {
            let mut o = format!("v{v}");
            projs(&mut o, proj);
            o
        }
        Place::Untracked => "?".to_string(),
    }
}

fn opt_v(v: &Option<usize>) -> String {
    v.map_or("-".to_string(), |v| format!("v{v}"))
}

fn vars(v: &[usize]) -> String {
    v.iter().map(|x| format!("v{x}")).collect::<Vec<_>>().join(" ")
}

/// One event, on one line (an `Overwrite`'s warning on the lines after).
fn ev(o: &mut String, c: &Canon, ad: &Addrs, e: &Ev) {
    match e {
        Ev::Move { place, span, free, id, defer } => {
            let _ = writeln!(o, "ev Move {} {} free {free} id {id} defer {}", place_s(place), sp(*span), opt_sp(defer));
        }
        Ev::Init(p) => {
            let _ = writeln!(o, "ev Init {}", place_s(p));
        }
        Ev::Read { place, span, deep, defer } => {
            let _ = writeln!(o, "ev Read {} {} deep {deep} defer {}", place_s(place), sp(*span), opt_sp(defer));
        }
        Ev::Write { place, span, what, defer } => {
            let _ = writeln!(o, "ev Write {} {} {what:?} defer {}", place_s(place), sp(*span), opt_sp(defer));
        }
        Ev::Borrow { dst, site, place, write, span, reserved, defer, opaque, clamp } => {
            let _ = writeln!(o, "ev Borrow v{dst} site {site} {} write {write} {} reserved {reserved} defer {} opaque {opaque} clamp {clamp}", place_s(place), sp(*span), opt_sp(defer));
        }
        Ev::Copy { dst, srcs } => {
            let _ = writeln!(o, "ev Copy v{dst} [{}]", vars(srcs));
        }
        Ev::Clear(v) => {
            let _ = writeln!(o, "ev Clear v{v}");
        }
        Ev::Param(v, l) => {
            let _ = writeln!(o, "ev Param v{v} L{l}");
        }
        Ev::ParamHeld(v, l, f) => {
            let _ = writeln!(o, "ev ParamHeld v{v} L{l} {f:?}");
        }
        Ev::HeldWrite { new, via, path, span, dest, src, holder, ty, static_only, leaf, target, view } => {
            let _ = writeln!(
                o,
                "ev HeldWrite new {} via v{via} path {path:?} {} dest {dest:?} src {src:?} holder {holder:?} ty {ty:?} static_only {static_only} leaf {leaf:?} target {} view {}",
                opt_v(new),
                sp(*span),
                target.as_ref().map_or("-".to_string(), |t| c.ty(t)),
                opt_v(view)
            );
        }
        Ev::Flow { lent, from, span, store, callee } => {
            let _ = writeln!(o, "ev Flow lent [{}] from [{}] {} store {store} callee {callee:?}", vars(lent), vars(from), sp(*span));
        }
        Ev::HeldUnknown(s, m, b) => {
            let _ = writeln!(o, "ev HeldUnknown {} {m:?} {b}", sp(*s));
        }
        Ev::ParamPart(v, l, k) => {
            let _ = writeln!(o, "ev ParamPart v{v} L{l} {k}");
        }
        Ev::Use(v, s) => {
            let _ = writeln!(o, "ev Use v{v} {}", sp(*s));
        }
        Ev::Activate(v, s, b) => {
            let _ = writeln!(o, "ev Activate v{v} {} {b}", sp(*s));
        }
        Ev::Call(s, n) => {
            let _ = writeln!(o, "ev Call {} {n:?}", sp(*s));
        }
        Ev::Merge { lent } => {
            let _ = writeln!(o, "ev Merge [{}]", vars(lent));
        }
        Ev::Args(a, s) => {
            let l: Vec<String> = a.iter().map(|(v, w)| format!("v{v}:{w}")).collect();
            let _ = writeln!(o, "ev Args [{}] {}", l.join(" "), sp(*s));
        }
        Ev::Captures(a, s) => {
            let l: Vec<String> = a.iter().map(|(v, w, n, at, cl)| format!("(v{v} {w} {n:?} {} {cl})", sp(*at))).collect();
            let _ = writeln!(o, "ev Captures [{}] {}", l.join(" "), sp(*s));
        }
        Ev::Elems(es, s) => {
            let l: Vec<String> = es
                .iter()
                .map(|x| {
                    let crate::borrow::Elem { var, ty, write, span, name } = x;
                    format!("(v{var} {} {write} {} {name:?})", c.ty(ty), sp(*span))
                })
                .collect();
            let _ = writeln!(o, "ev Elems [{}] {}", l.join(" "), sp(*s));
        }
        Ev::Made { dst, srcs, fields } => {
            let l: Vec<String> = fields.iter().map(|(p, v, ro)| format!("({p:?} {} {ro})", opt_v(v))).collect();
            let _ = writeln!(o, "ev Made v{dst} [{}] fields [{}]", vars(srcs), l.join(" "));
        }
        Ev::Fresh(v) => {
            let _ = writeln!(o, "ev Fresh v{v}");
        }
        Ev::Valid { dst, ty } => {
            let _ = writeln!(o, "ev Valid v{dst} {}", c.ty(ty));
        }
        Ev::Records { dst, ty, per } => {
            let _ = writeln!(o, "ev Records v{dst} {} per [v{} v{}]", c.ty(ty), per[0], per[1]);
        }
        Ev::Part { dst, src, path, exact, narrow } => {
            let _ = writeln!(o, "ev Part v{dst} v{src} {path:?} exact {exact} narrow {narrow:?}");
        }
        Ev::ElemAssign { new, old, tuple, ty, at, others, leaves, write, span, name, in_leaf } => {
            let _ = writeln!(o, "ev ElemAssign new {} old v{old} tuple v{tuple} {} at {at:?} others {others:?} leaves {leaves:?} write {write} {} {name:?} in_leaf {in_leaf}", opt_v(new), c.ty(ty), sp(*span));
        }
        Ev::Apart(a, b, s) => {
            let _ = writeln!(o, "ev Apart v{a} v{b} {}", sp(*s));
        }
        Ev::Ret(v, s) => {
            let _ = writeln!(o, "ev Ret v{v} {}", sp(*s));
        }
        Ev::Static(v, s, m) => {
            let _ = writeln!(o, "ev Static v{v} {} {m:?}", sp(*s));
        }
        Ev::Confine(v, s, m) => {
            let _ = writeln!(o, "ev Confine v{v} {} {m:?}", sp(*s));
        }
        Ev::Emptied(k) => {
            let _ = writeln!(o, "ev Emptied {k:?}");
        }
        Ev::Overwrite { key, warn } => {
            let _ = writeln!(o, "ev Overwrite {key:?}");
            diag_lines(o, warn, "  ");
        }
        Ev::Mark(s) => {
            let _ = writeln!(o, "ev Mark {}", sp(*s));
        }
        Ev::Drop { id, owner, path, exit, span, call, after, held } => {
            let owner = match owner {
                Owner::Local(l) => format!("L{l}"),
                Owner::Temp(t) => format!("T{t}"),
                Owner::Assign(a) => format!("assign {}", ad.x(*a)),
            };
            let _ = writeln!(o, "ev Drop {id} {owner} {} exit {exit:?} {} call {call:?} after {} held {}", path.as_ref().map_or("-".to_string(), path_s), sp(*span), opt_sp(after), opt_v(held));
        }
        Ev::Consume { path, id } => {
            let _ = writeln!(o, "ev Consume {} {id}", path_s(path));
        }
        Ev::Empty(p) => {
            let _ = writeln!(o, "ev Empty {}", path_s(p));
        }
        Ev::Bound { local, from } => {
            let _ = writeln!(o, "ev Bound {} {}", path_s(local), path_s(from));
        }
        Ev::Escape { local, span } => {
            let _ = writeln!(o, "ev Escape L{local} {}", sp(*span));
        }
    }
}

/// A graph borrow.rs built for function `id`, with the xpart and flowing
/// functions it was built with.
pub fn cfg(prog: &Program, id: usize, g: &Cfg, xpart: &BTreeSet<usize>, flowing: &BTreeSet<usize>) {
    if !recording() {
        return;
    }
    let Cfg { blocks, errors, sites, loop_sites, elem_sites, match_sites, call_sites, r5_sites, bases, temps, move_sites, rests, temp_locals, per_loan, lit_names, local_var, held_pairs, place_vars, any_flow } = g;
    let c = Canon { d: prog.defs(), fns: Vec::new(), raw: true };
    let ad = Addrs::of(&prog.funcs[id]);
    let mut o = String::new();
    for (k, b) in blocks.iter().enumerate() {
        let crate::borrow::Block { evs, succ } = b;
        let _ = writeln!(o, "b {k} succ {succ:?}");
        for e in evs {
            ev(&mut o, &c, &ad, e);
        }
    }
    let _ = writeln!(o, "errors {}", errors.len());
    for d in errors {
        diag_lines(&mut o, d, "  ");
    }
    let _ = writeln!(o, "sites [{}]", sites.iter().map(|s| sp(*s)).collect::<Vec<_>>().join(" "));
    let _ = writeln!(o, "loop_sites {:?}", loop_sites.iter().collect::<Vec<_>>());
    let _ = writeln!(o, "elem_sites {:?}", elem_sites.iter().collect::<Vec<_>>());
    let _ = writeln!(o, "match_sites {:?}", match_sites.iter().collect::<Vec<_>>());
    let mut cs: Vec<_> = call_sites.iter().collect();
    cs.sort_by_key(|x| *x.0);
    let _ = writeln!(o, "call_sites [{}]", cs.iter().map(|(s, (n, h))| format!("({s} {n:?} {h})")).collect::<Vec<_>>().join(" "));
    let mut r5: Vec<_> = r5_sites.iter().collect();
    r5.sort_unstable();
    let _ = writeln!(o, "r5_sites {r5:?}");
    let _ = writeln!(o, "bases [{}]", bases.iter().map(opt_v).collect::<Vec<_>>().join(" "));
    let mut ts: Vec<_> = temps.iter().collect();
    ts.sort_by_key(|x| *x.0);
    let _ = writeln!(o, "temps [{}]", ts.iter().map(|(t, (a, ty, s))| format!("(T{t} {} {} {})", ad.x(*a), c.ty(ty), sp(*s))).collect::<Vec<_>>().join(" "));
    let mut ms: Vec<_> = move_sites.iter().collect();
    ms.sort_by_key(|x| *x.0);
    let ms: Vec<String> = ms
        .iter()
        .map(|(m, s)| {
            let s = match s {
                MoveSite::Expr(a) => ad.x(*a),
                MoveSite::Bind(l) => format!("L{l}"),
                MoveSite::Temp => "temp".to_string(),
            };
            format!("({m} {s})")
        })
        .collect();
    let _ = writeln!(o, "move_sites [{}]", ms.join(" "));
    let _ = writeln!(o, "rests [{}]", rests.iter().map(|(a, p)| format!("({} {})", ad.arm(*a), plan_text(p))).collect::<Vec<_>>().join(" "));
    let _ = writeln!(o, "temp_locals {:?}", temp_locals.iter().collect::<Vec<_>>());
    let _ = writeln!(o, "per_loan {:?}", per_loan.iter().collect::<Vec<_>>());
    let mut ln: Vec<_> = lit_names.iter().collect();
    ln.sort_by_key(|x| *x.0);
    let _ = writeln!(o, "lit_names [{}]", ln.iter().map(|((lo, hi), n)| format!("({lo}-{hi} {n:?})")).collect::<Vec<_>>().join(" "));
    let _ = writeln!(o, "local_var [{}]", local_var.iter().map(opt_v).collect::<Vec<_>>().join(" "));
    let _ = writeln!(o, "held_pairs [{}]", held_pairs.iter().map(|(a, b)| format!("v{a}:v{b}")).collect::<Vec<_>>().join(" "));
    let _ = writeln!(o, "place_vars {:?}", place_vars.iter().collect::<Vec<_>>());
    let _ = writeln!(o, "any_flow {any_flow}");
    let at = AT.with(Cell::get);
    let x: Vec<&usize> = xpart.iter().collect();
    let fl: Vec<&usize> = flowing.iter().collect();
    let head = |k: usize| format!("cfg #{k} F{id} at {at} xpart {x:?} flowing {fl:?}");
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        let key = format!("F{id}\n{o}");
        match s.get(&key) {
            Some(&k) => line(format!("{} same", head(k))),
            None => {
                let k = s.len();
                s.insert(key, k);
                line(head(k));
                LINES.with(|l| {
                    let mut l = l.borrow_mut();
                    l.push_str(&o);
                    l.push_str("end-cfg\n");
                });
            }
        }
    });
}

// ---- the section --------------------------------------------------------------------

/// The `sh5` section (raw_main, after the builder's inputs), with each
/// diagnostic's site.
pub(super) fn section(out: &mut String, diags: &crate::diag::Diags) {
    if !on() {
        return;
    }
    out.push_str("sh5\n");
    let _ = writeln!(out, "sh5-a diagnostics {}", AT_A.with(Cell::get).map_or("-".to_string(), |n| n.to_string()));
    for c in [&RECS_A, &RECS_B] {
        out.push_str(&c.with(|x| std::mem::take(&mut *x.borrow_mut())));
    }
    PASSES.with(|x| {
        for (l, a, b) in x.borrow().iter() {
            let b = if *b == usize::MAX { "-".to_string() } else { b.to_string() };
            let _ = writeln!(out, "pass {l} {a} {b}");
        }
    });
    out.push_str(&LINES.with(|x| std::mem::take(&mut *x.borrow_mut())));
    out.push_str(&AT_D.with(|x| std::mem::take(&mut *x.borrow_mut())));
    for (i, d) in diags.list.iter().enumerate() {
        let _ = writeln!(out, "site {i} {}:{}", d.site.file(), d.site.line());
    }
    out.push_str("end-sh5\n");
    time("end");
}
