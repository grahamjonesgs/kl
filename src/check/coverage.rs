//! Exhaustiveness and unreachable arms of `match` (milestone Q: nested
//! patterns), by usefulness over a pattern matrix (Maranget, "Warnings for
//! pattern matching", 2007).
//!
//! A value's type gives its constructors: a bool's `true` and `false`, an
//! enum's variants, and a struct's, tuple's or `()`'s one constructor.
//! Those types are finite: a column holding every constructor of its type
//! needs no `_`. Integers (since milestone Q2, with range patterns) are
//! finite too, as in rustc: a literal is the range of one value, and a
//! column of ranges is split at their ends into pieces each range holds
//! whole or not at all (rustc's `IntRange` splitting), so ranges and
//! literals covering every value of the type need no `_`, and what is
//! missing is shown as ranges (`i64.MIN..=-1`). Strings are an infinite
//! domain: only `_` or a name covers them. Any other type (pointers,
//! slices, function values) can only be matched by `_` or a name.
//!
//! - An alternative is unreachable when it isn't useful against the rows
//!   above it (the earlier arms without a guard, and the earlier
//!   alternatives of its own arm).
//! - A match is exhaustive when `_` isn't useful against all its rows
//!   (arms with a guard don't count); else the message shows values not
//!   covered (witnesses), built by the same recursion.
//!
//! Alternatives are expanded into rows only where they head one, and the
//! constructors (or alternatives) that leave the same sub-problem are
//! tried once, so `(A | B | C | D, A | B | C | D, ...)` is checked in
//! linear time. The problem is NP-complete in general all the same: a
//! check that takes more than `COVERAGE_LIMIT` steps stops with an error
//! (as rustc's pattern complexity limit does).

use super::*;

/// A constructor: what a pattern tests at one place.
#[derive(Clone, Debug, PartialEq)]
enum Ctor {
    Bool(bool),
    /// An enum's variant, by index.
    Variant(usize),
    /// A struct's, a tuple's or `()`'s only constructor.
    Single,
    /// The integers from the first to the second, both included, as
    /// values of the column's type (milestone Q2; before, `Int(u64)`, one
    /// value): a literal is the range of one value.
    Range(i128, i128),
    Str(Vec<u8>),
}

impl Ctor {
    /// Does every value of `c` have this constructor? (For integers: is
    /// the range `c` inside this one; after splitting, a piece is either
    /// inside a range of the column or apart from it.)
    fn covers(&self, c: &Ctor) -> bool {
        match (self, c) {
            (Ctor::Range(a, b), Ctor::Range(x, y)) => a <= x && y <= b,
            _ => self == c,
        }
    }
}

/// The range of integers `lo..=hi` cut at the ends of the ranges `heads`
/// (milestone Q2): pieces each of which is inside or apart from every
/// head, in order.
fn split(lo: i128, hi: i128, heads: &[(i128, i128)]) -> Vec<Ctor> {
    let mut cuts: Vec<i128> = heads.iter().flat_map(|&(a, b)| [a, b + 1]).filter(|&c| c > lo && c <= hi).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::with_capacity(cuts.len() + 1);
    let mut start = lo;
    for c in cuts {
        out.push(Ctor::Range(start, c - 1));
        start = c;
    }
    out.push(Ctor::Range(start, hi));
    out
}

/// The integer ranges heading `rows` (expanded).
fn int_heads(rows: &[Row]) -> Vec<(i128, i128)> {
    rows.iter().filter_map(|r| if let P::C(Ctor::Range(a, b), _) = &r[0] { Some((*a, *b)) } else { None }).collect()
}

/// The value of an integer pattern's bit pattern `v` in type `t`.
fn int_value(v: u64, t: &Type) -> i128 {
    match t {
        Type::Int(it) if !it.signed() => v as i128,
        _ => v as i64 as i128,
    }
}

/// A pattern as the algorithm sees it: `_` (also a name), or a
/// constructor with a pattern for each of its values.
#[derive(Clone, Debug, PartialEq)]
enum P {
    Wild,
    C(Ctor, Vec<P>),
    /// Alternatives (expanded into rows where they head one).
    Or(Vec<P>),
}

impl P {
    /// Matches every value.
    fn total(&self) -> bool {
        match self {
            P::Wild => true,
            P::C(Ctor::Single, ps) => ps.iter().all(P::total),
            P::C(..) => false,
            P::Or(ps) => ps.iter().any(P::total),
        }
    }
}

type Row = Vec<P>;

/// The most steps (calls of `useful` and `missing`) the check of one
/// pattern or `match` may take: far beyond any match written by hand
/// (each step is a pass over the rows; this many take a few seconds).
pub(super) const COVERAGE_LIMIT: u64 = 1_000_000;

impl FnChecker<'_> {
    /// A checked pattern matching a value of type `t` as the algorithm
    /// sees it.
    fn p_of(&self, p: &hir::Pat, t: &Type) -> P {
        let parts = |ps: &[hir::Pat], c: &Ctor| -> Vec<P> {
            let ts = self.ctor_tys(t, c);
            ps.iter().enumerate().map(|(k, q)| self.p_of(q, ts.get(k).unwrap_or(&Type::Error))).collect()
        };
        match p {
            hir::Pat::Wild | hir::Pat::Bind(..) => P::Wild,
            // `x @ p` tests what p does.
            hir::Pat::At(_, _, q) => self.p_of(q, t),
            hir::Pat::Int(v) => {
                let x = int_value(*v, t);
                P::C(Ctor::Range(x, x), Vec::new())
            }
            hir::Pat::Range(a, b) => P::C(Ctor::Range(int_value(*a, t), int_value(*b, t)), Vec::new()),
            hir::Pat::Bool(b) => P::C(Ctor::Bool(*b), Vec::new()),
            hir::Pat::Str(b) => P::C(Ctor::Str(b.clone()), Vec::new()),
            hir::Pat::Variant(vi, ps) => P::C(Ctor::Variant(*vi), parts(ps, &Ctor::Variant(*vi))),
            hir::Pat::Struct(ps) => P::C(Ctor::Single, parts(ps, &Ctor::Single)),
            hir::Pat::Or(ps) => P::Or(ps.iter().map(|q| self.p_of(q, t)).collect()),
        }
    }

    /// The pieces of integer type `t`'s values cut at the ends of the
    /// ranges heading `rows`, when `t` is an integer type and a row has
    /// one (milestone Q2): the constructors to try, as an enum's variants
    /// are. None otherwise (only `_` and names: the default rows).
    fn int_pieces(t: &Type, rows: &[Row]) -> Option<Vec<Ctor>> {
        let Type::Int(it) = t else { return None };
        let heads = int_heads(rows);
        if heads.is_empty() {
            return None;
        }
        let (lo, hi) = it.range();
        Some(split(lo, hi, &heads))
    }

    /// Start counting the steps of a new check.
    fn cov_start(&self) {
        self.cov_steps.set(0);
    }

    /// Count a step: true once the check has gone past the limit (its
    /// answers are then meaningless and every caller unwinds at once).
    fn cov_tick(&self) -> bool {
        let n = self.cov_steps.get() + 1;
        self.cov_steps.set(n);
        n > COVERAGE_LIMIT
    }

    fn cov_gave_up(&self) -> bool {
        self.cov_steps.get() > COVERAGE_LIMIT
    }

    #[track_caller]
    fn too_complex(&mut self, span: Span, what: &str) {
        self.diags.push(
            Diag::error(span, format!("this {what} is too complex to check for the values it misses"))
                .note(None, format!("Kl gives up after {COVERAGE_LIMIT} steps, as rustc does past its pattern complexity limit"))
                .help("split it: match on one part, then on the next in an inner `match`"),
        );
    }

    /// Does the pattern match every value of type `t`? (False when that
    /// is too complex to tell: the pattern is then taken as refutable.)
    pub(super) fn covers_all(&self, p: &hir::Pat, t: &Type) -> bool {
        self.cov_start();
        let m = self.missing(&[vec![self.p_of(p, t)]], std::slice::from_ref(t));
        m.is_none() && !self.cov_gave_up()
    }

    /// A `let` without `else` (milestone Q): its pattern must match every
    /// value (else reported, with one it misses).
    pub(super) fn irrefutable_let(&mut self, p: &hir::Pat, t: &Type, span: Span) {
        self.cov_start();
        let m = self.missing(&[vec![self.p_of(p, t)]], std::slice::from_ref(t));
        if self.cov_gave_up() {
            return self.too_complex(span, "pattern");
        }
        let Some(w) = m else { return };
        let shown = self.shown(&w[0], t);
        // A closure's parameter (milestone J, the tools review's NIT 4).
        if self.closure_param {
            self.diags.push(
                Diag::error(span, format!("a closure's parameter must match every value, and this pattern doesn't (`{shown}` isn't matched)"))
                    .help("take the value whole and `match` it in the body: `|o| match o { ... }`"),
            );
            return;
        }
        self.diags.push(
            Diag::error(span, format!("this pattern doesn't match every value (`{shown}` isn't matched), so a `let` without `else` can't use it"))
                .help("add `else { ... }` to say what happens then (a let-else), or use `match` or `if let`"),
        );
    }

    /// All the constructors of type `t`, when it has finitely many (its
    /// signature is complete when a column holds them all); None for the
    /// infinite and opaque types.
    fn ctors(&self, t: &Type) -> Option<Vec<Ctor>> {
        match t {
            Type::Bool => Some(vec![Ctor::Bool(true), Ctor::Bool(false)]),
            Type::Enum(id) | Type::Tagged(id) => Some((0..self.g.enums[*id].variants.len()).map(Ctor::Variant).collect()),
            Type::Struct(_) | Type::Unit => Some(vec![Ctor::Single]),
            _ => None,
        }
    }

    /// The types of constructor `c`'s values, for a value of type `t`.
    fn ctor_tys(&self, t: &Type, c: &Ctor) -> Vec<Type> {
        match (t, c) {
            (Type::Tagged(id), Ctor::Variant(vi)) => self.g.enums[*id].variants[*vi].fields.clone(),
            (Type::Struct(id), Ctor::Single) => self.g.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect(),
            _ => Vec::new(),
        }
    }

    /// The rows with alternatives at their head made one row each (the
    /// rows themselves when none has).
    fn expand(rows: &[Row]) -> std::borrow::Cow<'_, [Row]> {
        if !rows.iter().any(|r| matches!(r.first(), Some(P::Or(_)))) {
            return std::borrow::Cow::Borrowed(rows);
        }
        let mut out = Vec::new();
        for r in rows {
            match r.first() {
                Some(P::Or(alts)) => {
                    let more: Vec<Row> = alts.iter().map(|a| std::iter::once(a.clone()).chain(r[1..].iter().cloned()).collect()).collect();
                    out.extend(Self::expand(&more).into_owned());
                }
                _ => out.push(r.clone()),
            }
        }
        std::borrow::Cow::Owned(out)
    }

    /// Alternatives with the nested ones flattened, in order.
    fn alternatives(alts: &[P]) -> Vec<&P> {
        let mut out = Vec::new();
        for a in alts {
            match a {
                P::Or(more) => out.extend(Self::alternatives(more)),
                _ => out.push(a),
            }
        }
        out
    }

    /// The rows whose first pattern can be `c` (with `n` values), with that
    /// pattern replaced by its values' patterns.
    fn specialize(rows: &[Row], c: &Ctor, n: usize) -> Vec<Row> {
        let rows = Self::expand(rows);
        let mut out = Vec::new();
        for r in rows.iter() {
            match &r[0] {
                P::Wild => {
                    let mut v = vec![P::Wild; n];
                    v.extend(r[1..].iter().cloned());
                    out.push(v);
                }
                P::C(d, ps) if d.covers(c) => {
                    let mut v = ps.clone();
                    v.resize(n, P::Wild);
                    v.extend(r[1..].iter().cloned());
                    out.push(v);
                }
                P::C(..) | P::Or(_) => {}
            }
        }
        out
    }

    /// The rows whose first pattern is `_`, without it.
    fn default_rows(rows: &[Row]) -> Vec<Row> {
        Self::expand(rows).iter().filter(|r| matches!(r[0], P::Wild)).map(|r| r[1..].to_vec()).collect()
    }

    /// Is the row `q` (of values of types `tys`) useful against `rows`: is
    /// there a value it matches that none of them does?
    fn useful(&self, rows: &[Row], q: &[P], tys: &[Type]) -> bool {
        // (Every pattern matches some value: with no rows left, `q` is
        // useful.)
        if q.is_empty() || rows.is_empty() {
            return rows.is_empty();
        }
        if self.cov_tick() {
            return false;
        }
        let rows = &*Self::expand(rows);
        let t = &tys[0];
        match &q[0] {
            P::Or(alts) => {
                // The sub-problem each alternative leaves (after its
                // constructor, if it has one); each different one once.
                let mut tried: Vec<(Vec<Row>, Vec<P>, Vec<Type>)> = Vec::new();
                for a in Self::alternatives(alts) {
                    let sub = match a {
                        // A range: tested in pieces, as a row's head.
                        P::C(Ctor::Range(..), _) => {
                            let mut q2 = vec![a.clone()];
                            q2.extend(q[1..].iter().cloned());
                            (rows.to_vec(), q2, tys.to_vec())
                        }
                        P::C(c, ps) => self.specialized(rows, c, ps, q, tys),
                        _ => {
                            let mut q2 = vec![P::Wild];
                            q2.extend(q[1..].iter().cloned());
                            (rows.to_vec(), q2, tys.to_vec())
                        }
                    };
                    if tried.contains(&sub) {
                        continue;
                    }
                    if self.useful(&sub.0, &sub.1, &sub.2) {
                        return true;
                    }
                    if self.cov_gave_up() {
                        return false;
                    }
                    tried.push(sub);
                }
                false
            }
            // A range (milestone Q2): useful if one of its pieces is.
            P::C(Ctor::Range(a, b), _) => {
                let mut tried: Vec<(Vec<Row>, Vec<P>, Vec<Type>)> = Vec::new();
                // (One value is never cut: the heads aren't gathered for
                // each literal of a `match` on many; KF9.)
                let pieces = if a == b { vec![Ctor::Range(*a, *b)] } else { split(*a, *b, &int_heads(rows)) };
                for c in pieces {
                    let sub = self.specialized(rows, &c, &[], q, tys);
                    if tried.contains(&sub) {
                        continue;
                    }
                    if self.useful(&sub.0, &sub.1, &sub.2) {
                        return true;
                    }
                    if self.cov_gave_up() {
                        return false;
                    }
                    tried.push(sub);
                }
                false
            }
            P::C(c, ps) => {
                let (rows, q2, ts) = self.specialized(rows, c, ps, q, tys);
                self.useful(&rows, &q2, &ts)
            }
            P::Wild => {
                let heads: Vec<&Ctor> = rows.iter().filter_map(|r| if let P::C(c, _) = &r[0] { Some(c) } else { None }).collect();
                // A complete signature: every constructor (every piece of
                // an integer's values, milestone Q2) has a row. Else `_`
                // is useful iff it is against the default rows (a missing
                // constructor leaves just them, and any other more).
                match Self::int_pieces(t, rows).or_else(|| self.ctors(t)) {
                    Some(all) if !all.is_empty() && all.iter().all(|c| heads.iter().any(|h| h.covers(c))) => {
                        let mut tried: Vec<(Vec<Row>, Vec<P>, Vec<Type>)> = Vec::new();
                        for c in &all {
                            let sub = self.specialized(rows, c, &[], q, tys);
                            if tried.contains(&sub) {
                                continue;
                            }
                            if self.useful(&sub.0, &sub.1, &sub.2) {
                                return true;
                            }
                            if self.cov_gave_up() {
                                return false;
                            }
                            tried.push(sub);
                        }
                        false
                    }
                    _ => self.useful(&Self::default_rows(rows), &q[1..], &tys[1..]),
                }
            }
        }
    }

    /// The problem left once the first value is constructor `c` with
    /// values matching `ps` (missing ones `_`): the rows specialized, the
    /// row `q` with its head replaced by `ps`, and the types likewise.
    fn specialized(&self, rows: &[Row], c: &Ctor, ps: &[P], q: &[P], tys: &[Type]) -> (Vec<Row>, Vec<P>, Vec<Type>) {
        let mut ts = self.ctor_tys(&tys[0], c);
        let n = ts.len().max(ps.len());
        ts.resize(n, Type::Error);
        ts.extend(tys[1..].iter().cloned());
        let mut q2 = ps.to_vec();
        q2.resize(n, P::Wild);
        q2.extend(q[1..].iter().cloned());
        (Self::specialize(rows, c, n), q2, ts)
    }

    /// Values of types `tys` that no row matches, if there are any: one
    /// witness pattern per type.
    fn missing(&self, rows: &[Row], tys: &[Type]) -> Option<Vec<P>> {
        if rows.is_empty() {
            return Some(vec![P::Wild; tys.len()]);
        }
        if tys.is_empty() {
            return None;
        }
        if self.cov_tick() {
            return None;
        }
        let rows = &*Self::expand(rows);
        let t = &tys[0];
        let heads: Vec<&Ctor> = rows.iter().filter_map(|r| if let P::C(c, _) = &r[0] { Some(c) } else { None }).collect();
        // An integer's constructors are the pieces of its values (milestone
        // Q2); a piece no row has is a witness itself (`6..=9`).
        let all = Self::int_pieces(t, rows).or_else(|| self.ctors(t)).filter(|a| !a.is_empty());
        if let Some(all) = all.as_ref().filter(|a| a.iter().all(|c| heads.iter().any(|h| h.covers(c)))) {
            // Constructors leaving the same rows (and types) have the same
            // answer: each is tried once.
            let mut tried: Vec<(Vec<Row>, Vec<Type>)> = Vec::new();
            for c in all {
                let mut ts = self.ctor_tys(t, c);
                let n = ts.len();
                ts.extend(tys[1..].iter().cloned());
                let sub = (Self::specialize(rows, c, n), ts);
                if tried.contains(&sub) {
                    continue;
                }
                if let Some(mut w) = self.missing(&sub.0, &sub.1) {
                    let rest = w.split_off(n);
                    let mut out = vec![P::C(c.clone(), w)];
                    out.extend(rest);
                    return Some(out);
                }
                if self.cov_gave_up() {
                    return None;
                }
                tried.push(sub);
            }
            return None;
        }
        let mut w = self.missing(&Self::default_rows(rows), &tys[1..])?;
        // A constructor no row has, if the type has a list of them.
        let head = match all.and_then(|a| a.into_iter().find(|c| !heads.iter().any(|h| h.covers(c)))) {
            Some(c) if !heads.is_empty() => {
                let n = self.ctor_tys(t, &c).len();
                P::C(c, vec![P::Wild; n])
            }
            _ => P::Wild,
        };
        w.insert(0, head);
        Some(w)
    }

    /// The alternatives nested in pattern `ap` (checked as `hp`, of type
    /// `t`), each as its path in `p_of(hp)` (the index of a value, or of
    /// an alternative, at each step) and its alternatives' spans.
    fn nested_ors(&self, ap: &ast::Pattern, hp: &hir::Pat, t: &Type, path: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, Vec<Span>)>) {
        // The parts inside: (index, pattern, checked pattern, type).
        let mut kids: Vec<(usize, &ast::Pattern, &hir::Pat, Type)> = Vec::new();
        match (&ap.kind, hp) {
            (ast::PatKind::Or(aps), hir::Pat::Or(hps)) if aps.len() == hps.len() => {
                out.push((path.clone(), aps.iter().map(|a| a.span).collect()));
                kids.extend(aps.iter().zip(hps).enumerate().map(|(k, (a, h))| (k, a, h, t.clone())));
            }
            (ast::PatKind::Tuple(aps), hir::Pat::Struct(hps)) => {
                let ts = self.ctor_tys(t, &Ctor::Single);
                let Ok(slots) = rest_slots(aps, hps.len()) else { return };
                kids.extend(slots.iter().zip(hps).enumerate().filter_map(|(k, (a, h))| a.map(|a| (k, a, h, ts.get(k).cloned().unwrap_or(Type::Error)))));
            }
            // `x @ p` (milestone Q2): p's, at the same place.
            (ast::PatKind::At(_, a), hir::Pat::At(_, _, h)) => return self.nested_ors(a, h, t, path, out),
            (ast::PatKind::Struct { fields, .. }, hir::Pat::Struct(hps)) => {
                let Type::Struct(id) = t else { return };
                let def = &self.g.structs[*id];
                for (f, a) in fields {
                    if let Some(k) = def.fields.iter().position(|(n, _)| *n == f.name).filter(|&k| k < hps.len()) {
                        kids.push((k, a, &hps[k], def.fields[k].1.clone()));
                    }
                }
            }
            (ast::PatKind::Variant { fields: Some(aps), .. } | ast::PatKind::Builtin { fields: Some(aps), .. }, hir::Pat::Variant(vi, hps)) => {
                let ts = self.ctor_tys(t, &Ctor::Variant(*vi));
                let Ok(slots) = rest_slots(aps, hps.len()) else { return };
                kids.extend(slots.iter().zip(hps).enumerate().filter_map(|(k, (a, h))| a.map(|a| (k, a, h, ts.get(k).cloned().unwrap_or(Type::Error)))));
            }
            _ => {}
        }
        for (k, a, h, t) in kids {
            path.push(k);
            self.nested_ors(a, h, &t, path, out);
            path.pop();
        }
    }

    /// The pattern at `path` in `p` (see `nested_ors`).
    fn at<'p>(p: &'p P, path: &[usize]) -> Option<&'p P> {
        match (path.split_first(), p) {
            (None, _) => Some(p),
            (Some((&k, rest)), P::C(_, ps) | P::Or(ps)) => Self::at(ps.get(k)?, rest),
            _ => None,
        }
    }

    /// `p` with the pattern at `path` replaced by `new`, and each
    /// alternative on the way there by its branch on the path: alone (the
    /// values that reach the pattern at `path`), or with the alternatives
    /// before it when `before` (the values tried before it).
    fn focused(p: &P, path: &[usize], new: P, before: bool) -> P {
        let Some((&k, rest)) = path.split_first() else { return new };
        match p {
            P::C(c, ps) => {
                let mut ps = ps.clone();
                ps[k] = Self::focused(&ps[k], rest, new, before);
                P::C(c.clone(), ps)
            }
            P::Or(ps) if before => {
                let mut alts = ps[..k].to_vec();
                alts.push(Self::focused(&ps[k], rest, new, before));
                P::Or(alts)
            }
            P::Or(ps) => Self::focused(&ps[k], rest, new, before),
            P::Wild => P::Wild,
        }
    }

    /// A witness pattern as Kl writes it.
    fn shown(&self, p: &P, t: &Type) -> String {
        let P::C(c, ps) = p else {
            return match p {
                P::Or(alts) => alts.iter().map(|a| self.shown(a, t)).collect::<Vec<_>>().join(" | "),
                _ => "_".into(),
            };
        };
        let parts = |me: &Self| -> Vec<String> {
            let ts = me.ctor_tys(t, c);
            ps.iter().zip(ts.iter().chain(std::iter::repeat(&Type::Error))).map(|(p, t)| me.shown(p, t)).collect()
        };
        match (c, t) {
            (Ctor::Bool(b), _) => b.to_string(),
            (Ctor::Range(a, b), Type::Int(it)) => {
                let (min, max) = it.range();
                match () {
                    _ if (*a, *b) == (min, max) => "_".into(),
                    _ if a == b => int_text(*a, *it),
                    _ => range_text(*a, *b, "..=", *it),
                }
            }
            (Ctor::Range(a, b), _) => if a == b { a.to_string() } else { format!("{a}..={b}") },
            (Ctor::Str(b), _) => format!("{:?}", String::from_utf8_lossy(b)),
            (Ctor::Variant(vi), Type::Enum(id) | Type::Tagged(id)) => {
                let name = self.variant_shown(*id, *vi);
                if ps.is_empty() { name } else { format!("{name}({})", parts(self).join(", ")) }
            }
            (Ctor::Single, Type::Struct(id)) => {
                let def = &self.g.structs[*id];
                if def.tuple {
                    let ps = parts(self);
                    if ps.len() == 1 { format!("({},)", ps[0]) } else { format!("({})", ps.join(", ")) }
                } else if ps.iter().all(|p| matches!(p, P::Wild)) {
                    format!("{} {{ .. }}", def.name)
                } else {
                    let named: Vec<String> = def.fields.iter().zip(parts(self)).filter(|(_, s)| s != "_").map(|((n, _), s)| format!("{n}: {s}")).collect();
                    format!("{} {{ {}, .. }}", def.name, named.join(", "))
                }
            }
            (Ctor::Single, _) => "()".into(),
            _ => "_".into(),
        }
    }

    /// Unreachable arms and exhaustiveness. Only arms without a guard count
    /// as covering their patterns.
    pub(super) fn check_coverage(&mut self, sty: &Type, arms: &[ast::Arm], out: &[hir::Arm], span: Span) {
        let tys = [sty.clone()];
        self.cov_start();
        let mut rows: Vec<Row> = Vec::new();
        // The ranges of the arms above, for the overlap warning.
        let mut ranges: Vec<(i128, i128)> = Vec::new();
        for (a, h) in arms.iter().zip(out) {
            // (The rows above a pattern are `rows`: the arms above, then this
            // arm's patterns before it, pushed as they are checked and cut
            // off again after a guarded arm. They were copied for each
            // pattern, quadratic in the arms; KF9.)
            let base = rows.len();
            for (p, hp) in a.pats.iter().zip(&h.pats) {
                let q = vec![self.p_of(hp, sty)];
                let above = &rows;
                let useful = self.useful(above, &q, &tys);
                if self.cov_gave_up() {
                    return self.too_complex(span, "match");
                }
                if !useful {
                    let why = if above.iter().any(|r| r[0].total()) {
                        "an earlier pattern matches every value".to_string()
                    } else {
                        match (&q[0], hp) {
                            (P::C(Ctor::Variant(i), ps), _) if ps.iter().all(|p| matches!(p, P::Wild)) => {
                                format!("`{}` is already matched above", self.variant_shown(sty.enum_id().unwrap(), *i))
                            }
                            (P::C(Ctor::Bool(b), _), _) => format!("`{b}` is already matched above"),
                            (P::C(Ctor::Range(x, y), _), _) if x == y => "this value is already matched above".to_string(),
                            (P::C(Ctor::Str(_), _), _) => "this value is already matched above".to_string(),
                            _ => "the patterns above match every value it does".to_string(),
                        }
                    };
                    self.error(p.span, format!("this pattern is never reached: {why}"));
                } else {
                    // Ranges meeting at an end (rustc's lint): `0..=10`
                    // then `10..=20` share 10, likely by mistake.
                    if let (P::C(Ctor::Range(x, y), _), Type::Int(it)) = (&q[0], sty)
                        && x < y
                    {
                        let shared = ranges.iter().find_map(|&(a, b)| if a < b && b == *x { Some(b) } else if a < b && a == *y { Some(a) } else { None });
                        if let Some(v) = shared {
                            self.diags.push(
                                Diag::warning(p.span, format!("multiple patterns overlap on their endpoints: this range and one above both match `{}`", int_text(v, *it)))
                                    .note(None, "the value goes to the arm above")
                                    .help("if the ranges are meant to be apart, end the one above with `..` (`a..b` leaves out b)"),
                            );
                        }
                        ranges.push((*x, *y));
                    }
                    // Each alternative inside, against the rows above and
                    // the alternatives before it (`Some(true | true)`).
                    let mut ors = Vec::new();
                    self.nested_ors(p, hp, sty, &mut Vec::new(), &mut ors);
                    for (path, spans) in ors {
                        let Some(P::Or(alts)) = Self::at(&q[0], &path) else { continue };
                        let alts = alts.clone();
                        for (j, (alt, aspan)) in alts.iter().zip(spans).enumerate() {
                            let qj = vec![Self::focused(&q[0], &path, alt.clone(), false)];
                            rows.push(vec![Self::focused(&q[0], &path, P::Or(alts[..j].to_vec()), true)]);
                            let useful = self.useful(&rows, &qj, &tys);
                            rows.pop();
                            if self.cov_gave_up() {
                                return self.too_complex(span, "match");
                            }
                            if !useful {
                                let why = if j == 0 { "the patterns above match" } else { "the alternatives before it (with the patterns above) match" };
                                self.error(aspan, format!("this pattern is never reached: {why} every value it does"));
                            }
                        }
                    }
                }
                rows.push(q);
            }
            // Only an arm without a guard covers its patterns.
            if h.guard.is_some() {
                rows.truncate(base);
            }
        }
        let m = self.missing(&rows, &tys);
        if self.cov_gave_up() {
            return self.too_complex(span, "match");
        }
        if m.is_none() {
            return;
        }
        // What isn't covered, per constructor at the top when the type has
        // a list of them.
        let wits: Vec<P> = match Self::int_pieces(sty, &Self::expand(&rows)).or_else(|| self.ctors(sty)) {
            Some(all) if !matches!(sty, Type::Struct(_) | Type::Unit) => all
                .into_iter()
                .filter_map(|c| {
                    let ts = self.ctor_tys(sty, &c);
                    let n = ts.len();
                    self.missing(&Self::specialize(&rows, &c, n), &ts).map(|w| P::C(c, w))
                })
                .collect(),
            _ => self.missing(&rows, &tys).into_iter().flatten().collect(),
        };
        if self.cov_gave_up() {
            return self.too_complex(span, "match");
        }
        let flat = wits.iter().all(|w| matches!(w, P::C(_, ps) if ps.iter().all(|p| matches!(p, P::Wild))));
        match sty {
            Type::Enum(e) | Type::Tagged(e) if flat => {
                let missing: Vec<String> = wits.iter().map(|w| format!("`{}`", self.shown(&P::C(match w { P::C(c, _) => c.clone(), _ => unreachable!("a witness is a constructor here") }, Vec::new()), &Type::Enum(*e)))).collect();
                let msg = format!("non-exhaustive match: missing variant{} {}", if missing.len() == 1 { "" } else { "s" }, missing.join(", "));
                self.diags.push(Diag::error(span, msg).note(None, "add an arm for each, or a `_` arm"));
            }
            Type::Bool => {
                let m = wits.iter().map(|w| self.shown(w, sty)).collect::<Vec<_>>().join("` and `");
                self.error(span, format!("non-exhaustive match: `{m}` not covered"));
            }
            _ if wits.iter().all(|w| matches!(w, P::Wild)) => {
                let msg = format!("non-exhaustive match on {}: add a `_` arm for the other values", self.show(sty));
                self.error(span, msg);
            }
            _ => {
                let shown: Vec<String> = wits.iter().take(3).map(|w| format!("`{}`", self.shown(w, sty))).collect();
                let more = if wits.len() > 3 { format!(" and {} more", wits.len() - 3) } else { String::new() };
                let msg = format!("non-exhaustive match: {}{more} not covered", shown.join(", "));
                self.diags.push(Diag::error(span, msg).note(None, "add arms for them, or a `_` arm"));
            }
        }
    }
}
