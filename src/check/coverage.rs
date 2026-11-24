//! Exhaustiveness and unreachable arms of `match` (milestone Q: nested
//! patterns), by usefulness over a pattern matrix (Maranget, "Warnings for
//! pattern matching", 2007).
//!
//! A value's type gives its constructors: a bool's `true` and `false`, an
//! enum's variants, and a struct's, tuple's or `()`'s one constructor.
//! Those types are finite: a column holding every constructor of its type
//! needs no `_`. Integers and strings are infinite domains: their
//! literals never cover the type, so only a `_` or a name does (a `u8`
//! matched with all 256 values still needs a `_`, as before milestone Q).
//! Any other type (pointers, slices, function values) can only be matched
//! by `_` or a name.
//!
//! - An alternative is unreachable when it isn't useful against the rows
//!   above it (the earlier arms without a guard, and the earlier
//!   alternatives of its own arm).
//! - A match is exhaustive when `_` isn't useful against all its rows
//!   (arms with a guard don't count); else the message shows values not
//!   covered (witnesses), built by the same recursion.

use super::*;

/// A constructor: what a pattern tests at one place.
#[derive(Clone, Debug, PartialEq)]
enum Ctor {
    Bool(bool),
    /// An enum's variant, by index.
    Variant(usize),
    /// A struct's, a tuple's or `()`'s only constructor.
    Single,
    Int(u64),
    Str(Vec<u8>),
}

/// A pattern as the algorithm sees it: `_` (also a name), or a
/// constructor with a pattern for each of its values.
#[derive(Clone, Debug)]
enum P {
    Wild,
    C(Ctor, Vec<P>),
    /// Alternatives (expanded into rows where they head one).
    Or(Vec<P>),
}

impl P {
    fn of(p: &hir::Pat) -> P {
        match p {
            hir::Pat::Wild | hir::Pat::Bind(_) => P::Wild,
            hir::Pat::Int(v) => P::C(Ctor::Int(*v), Vec::new()),
            hir::Pat::Bool(b) => P::C(Ctor::Bool(*b), Vec::new()),
            hir::Pat::Str(b) => P::C(Ctor::Str(b.clone()), Vec::new()),
            hir::Pat::Variant(vi, ps) => P::C(Ctor::Variant(*vi), ps.iter().map(P::of).collect()),
            hir::Pat::Struct(ps) => P::C(Ctor::Single, ps.iter().map(P::of).collect()),
            hir::Pat::Or(ps) => P::Or(ps.iter().map(P::of).collect()),
        }
    }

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

impl FnChecker<'_> {
    /// Does the pattern match every value of type `t`?
    pub(super) fn covers_all(&self, p: &hir::Pat, t: &Type) -> bool {
        self.missing(&[vec![P::of(p)]], std::slice::from_ref(t)).is_none()
    }

    /// A `let` without `else` (milestone Q): its pattern must match every
    /// value (else reported, with one it misses).
    pub(super) fn irrefutable_let(&mut self, p: &hir::Pat, t: &Type, span: Span) {
        let Some(w) = self.missing(&[vec![P::of(p)]], std::slice::from_ref(t)) else { return };
        let shown = self.shown(&w[0], t);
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

    /// The rows with alternatives at their head made one row each.
    fn expand(rows: &[Row]) -> Vec<Row> {
        let mut out = Vec::new();
        for r in rows {
            match r.first() {
                Some(P::Or(alts)) => {
                    let more: Vec<Row> = alts.iter().map(|a| std::iter::once(a.clone()).chain(r[1..].iter().cloned()).collect()).collect();
                    out.extend(Self::expand(&more));
                }
                _ => out.push(r.clone()),
            }
        }
        out
    }

    /// The rows whose first pattern can be `c` (with `n` values), with that
    /// pattern replaced by its values' patterns.
    fn specialize(rows: &[Row], c: &Ctor, n: usize) -> Vec<Row> {
        let rows = Self::expand(rows);
        let mut out = Vec::new();
        for r in &rows {
            match &r[0] {
                P::Wild => {
                    let mut v = vec![P::Wild; n];
                    v.extend(r[1..].iter().cloned());
                    out.push(v);
                }
                P::C(d, ps) if d == c => {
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
        if q.is_empty() {
            return rows.is_empty();
        }
        let rows = &Self::expand(rows);
        let t = &tys[0];
        match &q[0] {
            P::Or(alts) => alts.iter().any(|a| {
                let mut q2 = vec![a.clone()];
                q2.extend(q[1..].iter().cloned());
                self.useful(rows, &q2, tys)
            }),
            P::C(c, ps) => {
                let n = self.ctor_tys(t, c).len().max(ps.len());
                let mut ts = self.ctor_tys(t, c);
                ts.resize(n, Type::Error);
                ts.extend(tys[1..].iter().cloned());
                let mut q2 = ps.clone();
                q2.resize(n, P::Wild);
                q2.extend(q[1..].iter().cloned());
                self.useful(&Self::specialize(rows, c, n), &q2, &ts)
            }
            P::Wild => {
                let heads: Vec<&Ctor> = rows.iter().filter_map(|r| if let P::C(c, _) = &r[0] { Some(c) } else { None }).collect();
                match self.ctors(t) {
                    Some(all) if !all.is_empty() && all.iter().all(|c| heads.contains(&c)) => all.iter().any(|c| {
                        let mut ts = self.ctor_tys(t, c);
                        let n = ts.len();
                        ts.extend(tys[1..].iter().cloned());
                        let mut q2 = vec![P::Wild; n];
                        q2.extend(q[1..].iter().cloned());
                        self.useful(&Self::specialize(rows, c, n), &q2, &ts)
                    }),
                    _ => self.useful(&Self::default_rows(rows), &q[1..], &tys[1..]),
                }
            }
        }
    }

    /// Values of types `tys` that no row matches, if there are any: one
    /// witness pattern per type.
    fn missing(&self, rows: &[Row], tys: &[Type]) -> Option<Vec<P>> {
        if tys.is_empty() {
            return rows.is_empty().then(Vec::new);
        }
        let rows = &Self::expand(rows);
        let t = &tys[0];
        let heads: Vec<&Ctor> = rows.iter().filter_map(|r| if let P::C(c, _) = &r[0] { Some(c) } else { None }).collect();
        let all = self.ctors(t).filter(|a| !a.is_empty());
        if let Some(all) = all.as_ref().filter(|a| a.iter().all(|c| heads.contains(&c))) {
            for c in all {
                let mut ts = self.ctor_tys(t, c);
                let n = ts.len();
                ts.extend(tys[1..].iter().cloned());
                if let Some(mut w) = self.missing(&Self::specialize(rows, c, n), &ts) {
                    let rest = w.split_off(n);
                    let mut out = vec![P::C(c.clone(), w)];
                    out.extend(rest);
                    return Some(out);
                }
            }
            return None;
        }
        let mut w = self.missing(&Self::default_rows(rows), &tys[1..])?;
        // A constructor no row has, if the type has a list of them.
        let head = match all.and_then(|a| a.into_iter().find(|c| !heads.contains(&c))) {
            Some(c) if !heads.is_empty() => {
                let n = self.ctor_tys(t, &c).len();
                P::C(c, vec![P::Wild; n])
            }
            _ => P::Wild,
        };
        w.insert(0, head);
        Some(w)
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
            (Ctor::Int(v), _) => v.to_string(),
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
        let mut rows: Vec<Row> = Vec::new();
        for (a, h) in arms.iter().zip(out) {
            let mut mine: Vec<Row> = Vec::new();
            for (p, hp) in a.pats.iter().zip(&h.pats) {
                let q = vec![P::of(hp)];
                let above: Vec<Row> = rows.iter().chain(&mine).cloned().collect();
                if !self.useful(&above, &q, &tys) {
                    let why = if above.iter().any(|r| r[0].total()) {
                        "an earlier pattern matches every value".to_string()
                    } else {
                        match (&q[0], hp) {
                            (P::C(Ctor::Variant(i), ps), _) if ps.iter().all(|p| matches!(p, P::Wild)) => {
                                format!("`{}` is already matched above", self.variant_shown(sty.enum_id().unwrap(), *i))
                            }
                            (P::C(Ctor::Bool(b), _), _) => format!("`{b}` is already matched above"),
                            (P::C(Ctor::Int(_) | Ctor::Str(_), _), _) => "this value is already matched above".to_string(),
                            _ => "the patterns above match every value it does".to_string(),
                        }
                    };
                    self.error(p.span, format!("this pattern is never reached: {why}"));
                }
                mine.push(q);
            }
            // Only an arm without a guard covers its patterns.
            if h.guard.is_none() {
                rows.extend(mine);
            }
        }
        let Some(_) = self.missing(&rows, &tys) else { return };
        // What isn't covered, per constructor at the top when the type has
        // a list of them.
        let wits: Vec<P> = match self.ctors(sty) {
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
