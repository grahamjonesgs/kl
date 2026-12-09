//! Calls of traits' methods in the checker (milestone W, plan §25.8,
//! §25.10, §25.11): `x.m(...)` found through the traits the file sees
//! (after inherent methods and fields), `Trait.m(...)`, `T.m(...)`,
//! `Type.m(...)`, and their function values.
//!
//! Every such call is a call of the trait's method, its declaration's
//! function (`Trait::m`, a template over `Self`), with `Self` as its first
//! type argument: `H::Call(decl, [Self, own...], args)`. The checkers see a
//! call with the trait's signature (its view sources, invariant 4);
//! monomorphization resolves it, per type, to the `impl`'s method, the
//! provided body's instance or the built-in operation (mono.rs
//! `resolve_method`).

use super::*;
use crate::check::ops;
use crate::names::TraitFn;
use crate::types::{ParamId, TraitId};

/// What a `fmt` may do with its `*Formatter` (milestone W's review, core
/// B-2).
use crate::names::FORMATTER_USE;

impl FnChecker<'_> {
    /// The traits code at `at` sees (plan §25.8, WD12): the prelude's (but
    /// those a name of the file's hides), its module's, and the `pub` ones
    /// of the modules it uses.
    pub(super) fn traits_visible(&self, at: Span) -> Vec<TraitId> {
        let m = self.g.mods.at(at.lo);
        let uses: Vec<usize> = self.g.mods.list.get(m).map(|x| x.uses.iter().filter_map(|(_, d, _)| *d).collect()).unwrap_or_default();
        (0..self.g.traits.defs.len())
            .map(TraitId)
            .filter(|t| {
                let d = &self.g.traits.defs[t.0];
                if t.prelude() {
                    return !self.g.mods.hides_prelude(m, t.name());
                }
                // The prelude's conversions (milestone I), unless a name of
                // the module's hides them.
                if self.g.traits.lang.is_conversion(*t) || self.g.traits.lang.iterator == Some(*t) || self.g.traits.lang.is_e(*t) {
                    return !self.g.mods.hides_prelude(m, crate::modules::shown_key(&d.name).as_ref());
                }
                d.module == m || (d.public && uses.contains(&d.module))
            })
            .collect()
    }

    /// Where code at `at` can't name the prelude's trait `t` (`Iterator`,
    /// `From`, ...: its module has an item of that name, milestone I-b,
    /// plan §28.3.9), a note saying that a message's `t` is the prelude's.
    pub(super) fn hidden_prelude_note(&self, t: TraitId, at: Span) -> Option<String> {
        let l = &self.g.traits.lang;
        if !(l.is_conversion(t) || l.iterator == Some(t) || l.is_e(t)) {
            return None;
        }
        let name = crate::modules::shown_key(&self.g.traits.defs[t.0].name).into_owned();
        let m = self.g.mods.at(at.lo);
        self.g.mods.hides_prelude(m, &name).then(|| format!("`{name}` here is the prelude's: a name of this module's own hides it, so it can't be named in this module"))
    }

    /// Does type `t` have trait `tr`: a type parameter by its bounds,
    /// another type by the predicate (the prelude's) or an `impl` (a
    /// program's trait)?
    pub(super) fn trait_why(&self, t: &Type, tr: TraitId) -> Result<(), ops::Why> {
        ops::satisfies(t, tr, &self.g.defs(), self.g.os_module().is_some())
    }

    /// The methods named `m` of the traits `traits` that type `st` has:
    /// first through the program's implementations and bounds; only when
    /// none has it, through klc's built-in implementations of I's traits
    /// (milestone I, plan §28.3.9, ID13: a program's own trait keeps its
    /// calls).
    fn candidates(&self, st: &Type, m: &str, traits: &[TraitId]) -> Vec<(TraitId, usize)> {
        // Milestone J's methods of the prelude's `Iterator` (`map`,
        // `fold`, ...) are found after every other (plan §30.6.1, JD15):
        // a program's own `map` keeps its meaning.
        // (And milestone E's, `collect`, `rev`, ..., plan §35.6, ED9.)
        let j = |t: TraitId| (self.g.traits.lang.iterator == Some(t) && crate::jlib::iter_method(m)) || crate::jlib::e_method(&self.g.traits.lang, t, m);
        for (builtin, last) in [(false, false), (true, false), (true, true)] {
            let mut out = Vec::new();
            for &t in traits {
                let Some(mi) = self.g.traits.defs[t.0].methods.iter().position(|x| x.name == m) else { continue };
                if builtin && !self.g.traits.lang.is_lang(t) {
                    continue;
                }
                if j(t) != last {
                    continue;
                }
                if self.has_trait(st, t, builtin) {
                    out.push((t, mi));
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
        Vec::new()
    }

    /// Does type `st` have trait `t` for some arguments (milestone I): a
    /// trait without parameters as W decides (not one of I's built-in
    /// implementations); a generic one (or one of I's) by a bound, a
    /// `where` assumption or a written `impl`, and with `builtin` by klc's
    /// built-in implementations and rules too.
    pub(super) fn has_trait(&self, st: &Type, t: TraitId, builtin: bool) -> bool {
        let d = self.g.defs();
        let l = &self.g.traits.lang;
        let lang = l.is_lang(t);
        if !self.g.traits.defs[t.0].generic() && !lang {
            return match st {
                Type::Param(p) => self.g.params[*p].bounds.has(t),
                _ => self.trait_why(st, t).is_ok(),
            };
        }
        if let Type::Param(p) = st
            && self.g.params[*p].insts.iter().any(|i| i.trait_ == t)
        {
            return true;
        }
        if self.g.traits.assumptions.iter().any(|(ty, i)| ty == st && i.trait_ == t) {
            return true;
        }
        if !matches!(st, Type::Param(_))
            && let Some(h) = crate::types::head_of(st, &d)
            && !crate::gtraits::impls_of(t, h, &d).is_empty()
        {
            return true;
        }
        if !builtin {
            return false;
        }
        // The rules (plan §28.4): every type converts from and into.
        if l.into == Some(t) || l.try_into == Some(t) || l.from == Some(t) {
            return true;
        }
        if matches!(st, Type::Param(_)) {
            return false;
        }
        if self.g.traits.defs[t.0].generic() {
            !crate::gtraits::builtin_candidates(st, t, &d).is_empty()
        } else {
            crate::gtraits::builtin_holds(st, &crate::types::TraitInst::bare(t), &d)
        }
    }

    /// What a call of generic trait `t`'s function on `Self` = `st` knows
    /// of the trait's arguments (milestone I, plan §28.3.4): the
    /// arguments of `st`'s bounds, assumptions, `impl`s and built-in
    /// implementations of `t`.
    pub(super) fn trait_hint_for(&self, t: TraitId, st: &Type) -> Option<generic::TraitHint> {
        let td = &self.g.traits.defs[t.0];
        if !td.generic() || st.is_flexible() {
            return None;
        }
        let d = self.g.defs();
        let mut cands: Vec<Vec<Type>> = Vec::new();
        let mut add = |c: Vec<Type>| {
            if !cands.contains(&c) {
                cands.push(c);
            }
        };
        match st {
            Type::Param(p) => self.g.params[*p].insts.iter().filter(|i| i.trait_ == t).for_each(|i| add(i.args.clone())),
            _ => {
                if let Some(h) = crate::types::head_of(st, &d) {
                    for i in crate::gtraits::impls_of(t, h, &d) {
                        let map = crate::gtraits::impl_map(i, st, &d);
                        add(self.g.traits.impls[i].trait_args.iter().map(|a| crate::types::subst(a, &map, d)).collect());
                    }
                }
                for c in crate::gtraits::builtin_candidates(st, t, &d) {
                    add(vec![c]);
                }
            }
        }
        self.g.traits.assumptions.iter().filter(|(ty, i)| ty == st && i.trait_ == t).for_each(|(_, i)| add(i.args.clone()));
        if cands.is_empty() {
            return None;
        }
        let shown = self.show(st).to_string();
        let blanks = vec!["_"; td.params.len()].join(", ");
        Some(generic::TraitHint { params: td.params.clone(), cands, what: format!("`impl {}<{blanks}> for {shown}`", self.g.trait_name(t)), self_shown: shown })
    }

    /// `Into` and `TryInto` for a type parameter `T` where some type has
    /// the bound `From<T>` or `TryFrom<T>` (milestone I, plan §28.4's
    /// rule): `x.into()` finds them as a bound's methods (the core
    /// review's MINOR 3).
    fn into_by_rule(&self, st: &Type) -> Vec<TraitId> {
        let l = &self.g.traits.lang;
        let mut out = Vec::new();
        // (Indexed as the parameters and assumptions grow: a scan per call
        // was quadratic in the number of generic functions.)
        let mut ix = self.g.bound_args.borrow_mut();
        for q in ix.0..self.g.params.len() {
            for i in &self.g.params[q].insts {
                if let Some(a) = i.args.first() {
                    ix.2.insert((i.trait_, a.clone()));
                }
            }
        }
        for (_, i) in &self.g.traits.assumptions[ix.1.min(self.g.traits.assumptions.len())..] {
            if let Some(a) = i.args.first() {
                ix.2.insert((i.trait_, a.clone()));
            }
        }
        ix.0 = self.g.params.len();
        ix.1 = self.g.traits.assumptions.len();
        for (from, into) in [(l.from, l.into), (l.try_from, l.try_into)] {
            let (Some(from), Some(into)) = (from, into) else { continue };
            if ix.2.contains(&(from, st.clone())) {
                out.push(into);
            }
        }
        out
    }

    /// The traits a type parameter's bounds bring (with their supertraits).
    fn bound_traits(&self, p: ParamId) -> Vec<TraitId> {
        self.g.params[p].bounds.iter().collect()
    }

    /// The types a receiver of type `t` may be the `Self` of, outer first
    /// (plan §25.8, Rust's autoderef order): the value's own type, then
    /// through a view or a box, then through a view of a box. (Raw pointers
    /// aren't followed: an `impl` on `*raw _` is for the pointer.)
    fn receiver_levels(t: &Type) -> Vec<(usize, Type)> {
        let mut out = Vec::new();
        if !matches!(t, Type::Ptr(_, View::Mut | View::Const) | Type::Slice(_, View::Mut | View::Const) | Type::Str) {
            out.push((0, t.clone()));
        }
        if let Type::Ptr(e, v @ (View::Mut | View::Const | View::Own)) = t {
            out.push((1, (**e).clone()));
            if let (Type::Ptr(x, View::Own), View::Mut | View::Const) = (&**e, v) {
                out.push((2, (**x).clone()));
            }
        }
        out
    }

    /// `b.m(args)` through a trait (plan §25.8 step 3), `b` checked (at
    /// `bspan`). Err(b) when no trait the file sees gives `m` to the type
    /// or what it reaches: the caller reports it as before W.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn trait_method_call(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], own: Option<Vec<Type>>, expected: Option<&Type>, span: Span) -> Result<hir::Expr, hir::Expr> {
        if b.ty.is_flexible() || b.ty.contains_error() {
            return Err(b);
        }
        let visible = self.traits_visible(name.span);
        for (level, st) in Self::receiver_levels(&b.ty) {
            let traits = match &st {
                Type::Param(p) => {
                    let mut ts = self.bound_traits(*p);
                    for t in self.into_by_rule(&st) {
                        if !ts.contains(&t) {
                            ts.push(t);
                        }
                    }
                    ts
                }
                _ => visible.clone(),
            };
            let cands = self.candidates(&st, &name.name, &traits);
            match cands.len() {
                0 => continue,
                1 => {
                    let (t, mi) = cands[0];
                    // One of milestone J's methods given something that
                    // can't be a function where it takes one (`it.map(2)`,
                    // the J-b reviews' core NIT 3 and tools MINOR 2): on a
                    // type parameter whose program has a trait of its own
                    // with that method, main's missing-bound error (a
                    // program main refuses keeps its message); else that
                    // the argument isn't a function.
                    if self.g.traits.lang.iterator == Some(t)
                        && let Some(k) = crate::jlib::fn_arg(&name.name)
                        && args.get(k).is_some_and(not_a_function)
                    {
                        let it = self.g.traits.lang.iterator;
                        let own = visible.iter().any(|v| Some(*v) != it && !self.g.traits.lang.is_lang(*v) && self.g.traits.defs[v.0].methods.iter().any(|x| x.name == name.name));
                        if matches!(st, Type::Param(_)) && own {
                            continue;
                        }
                        let xs: Vec<hir::Expr> = args.iter().map(|a| self.expr(a, None)).collect();
                        if !xs[k].ty.contains_error() {
                            let shown = self.show(&xs[k].ty).to_string();
                            self.diags.push(
                                Diag::error(args[k].span, format!("`{}` takes a function here, and this is {}", name.name, crate::names::a_code(&shown)))
                                    .note(None, format!("`Iterator.{}` calls it with each value", name.name))
                                    .help(format!("give a closure: `{}`", crate::jlib::closure_shape(&name.name))),
                            );
                        }
                        return Ok(err_expr(span));
                    }
                    return Ok(self.trait_call_on(t, mi, st, level, b, bspan, name, args, own, expected, span));
                }
                _ => {
                    self.ambiguous(&cands, &st, name, Some(bspan), span);
                    for a in args {
                        self.expr(a, None);
                    }
                    return Ok(err_expr(span));
                }
            }
        }
        // A trait seen here whose `impl` for the type has bounds that its
        // type arguments lack: U's "an `impl`'s bounds at a method call"
        // (plan §25.8; milestone W's review, core NIT 3).
        for (_, st) in Self::receiver_levels(&b.ty) {
            if matches!(st, Type::Param(_)) {
                continue;
            }
            for &t in &visible {
                if !self.g.traits.defs[t.0].methods.iter().any(|x| x.name == name.name) {
                    continue;
                }
                let Err(ops::Why::ImplBound(i, q, _)) = self.trait_why(&st, t) else { continue };
                let targs = crate::names::head_args(&st, &self.g.defs());
                let Some(arg) = self.g.traits.impls[i].params.iter().position(|&p| p == q).and_then(|k| targs.get(k)).cloned() else { continue };
                let who = format!("{}.{}", self.show(&st), name.name);
                self.arg_bounds(q, &arg, &who, span);
                for a in args {
                    self.expr(a, None);
                }
                return Ok(err_expr(span));
            }
        }
        // A type parameter whose bounds lack the trait that has `m`: U's
        // missing-bound error, with the fix adding it (plan §25.8).
        for (_, st) in Self::receiver_levels(&b.ty) {
            if let Type::Param(p) = st
                && let Some(&t) = visible.iter().find(|t| self.g.traits.defs[t.0].methods.iter().any(|x| x.name == name.name) && **t != TraitId::Drop)
            {
                // A generic trait's bound with its arguments (milestone I:
                // `T: Into<U>`, the type wanted, the core review's MINOR 3);
                // unknown ones as `_` (`require`).
                let l = &self.g.traits.lang;
                let w = if !self.g.traits.defs[t.0].generic() {
                    ops::Why::Bound(p, t)
                } else {
                    let conv = [l.into, l.try_into].contains(&Some(t));
                    match expected {
                        Some(e) if conv && !e.is_flexible() && !e.contains_error() => ops::Why::BoundInst(p, crate::types::TraitInst { trait_: t, args: vec![e.clone()], bindings: Vec::new() }),
                        _ => ops::Why::Bound(p, t),
                    }
                };
                self.require(&w, &format!("the method `{}`", name.name), name.span);
                for a in args {
                    self.expr(a, None);
                }
                return Ok(err_expr(span));
            }
        }
        // A trait the file doesn't see would have it (plan §25.8).
        if !matches!(b.ty, Type::Param(_)) {
            let all: Vec<TraitId> = (0..self.g.traits.defs.len()).map(TraitId).filter(|t| !visible.contains(t)).collect();
            for (_, st) in Self::receiver_levels(&b.ty) {
                let cands = self.candidates(&st, &name.name, &all);
                // (A hidden prelude trait's built-in implementation, a
                // range's `Iterator`, keeps main's message: milestone I-b.)
                let cands: Vec<(TraitId, usize)> = cands.into_iter().filter(|(t, _)| !(self.g.traits.lang.is_lang(*t) && !self.has_trait(&st, *t, false))).collect();
                if let Some(&(t, _)) = cands.first() {
                    let td = &self.g.traits.defs[t.0];
                    let tname = self.g.trait_name(t);
                    let shown = self.show(&st).to_string();
                    let mut d = Diag::error(name.span, format!("{} has no method `{}` here", crate::names::a_code(&shown), name.name));
                    let here = self.g.mods.at(name.span.lo);
                    // (A library loaded under its internal identity, `$ops`,
                    // is `use ops;`, milestone I: unless the program's own
                    // module `ops` hides it, plan §28.3.9.)
                    let mname = self.g.mods.list[td.module].name.trim_start_matches('$').to_string();
                    let hidden = self.g.mods.list[td.module].name.starts_with('$') && self.g.mods.list.iter().skip(1).any(|m| m.name == mname && !m.builtin);
                    if hidden {
                        d = d.note(None, format!("the trait `{tname}` has it, but this program's own module `{mname}` hides klc's library `{mname}`, so the trait can't be named here"));
                    } else if self.g.mods.list[td.module].name == crate::modules::PRELUDE {
                        // A prelude trait a name of this module's hides
                        // (milestone I-b, plan §28.3.9: `Iterator`, `From`).
                        d = d
                            .note(None, format!("the prelude's `{tname}` has it, but this module's own `{tname}` hides the prelude's here, so its methods aren't found"))
                            .help(format!("rename this module's `{tname}`, or call `{}` from a module that doesn't hide it", name.name));
                    } else if td.public && td.module != 0 && td.module != here {
                        let at = Span { lo: self.g.mods.list[here].base, hi: self.g.mods.list[here].base };
                        d = d
                            .note(None, format!("the trait `{tname}` has it, and a trait's methods are found only where the trait is seen"))
                            .help(format!("add `use {mname};`"))
                            .fix(format!("add `use {mname};`"), vec![(at, format!("use {mname};\n"))]);
                    } else {
                        d = d.note(Some(td.span), format!("the trait `{tname}` has it, but it is private to its module"));
                    }
                    self.diags.push(d);
                    for a in args {
                        self.expr(a, None);
                    }
                    return Ok(err_expr(span));
                }
            }
        }
        Err(b)
    }

    /// Two traits giving one method (Rust's E0034), with both qualified
    /// forms as fixes.
    fn ambiguous(&mut self, cands: &[(TraitId, usize)], st: &Type, name: &ast::Ident, recv: Option<Span>, span: Span) {
        let names: Vec<String> = cands.iter().map(|(t, _)| self.g.trait_name(*t)).collect();
        let shown = self.show(st).to_string();
        let mut d = Diag::error(name.span, format!("`{}` is a method of both {} for {}: say which", name.name, names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(" and "), crate::names::a_code(&shown)));
        // The qualified forms (Rust's E0034), with the receiver as written.
        let recv_text = recv.and_then(|r| self.g.text_of(r));
        let args_text = self.g.text_of(Span { lo: name.span.hi, hi: span.hi });
        match (recv_text, args_text) {
            (Some(r), Some(a)) if a.starts_with('(') && a.ends_with(')') => {
                let inner = a[1..a.len() - 1].trim();
                let mut forms = Vec::new();
                for (n, (t, mi)) in names.iter().zip(cands) {
                    // A `self: Self` method takes the value, not a view of
                    // it (the core review's NIT 1).
                    let f = self.g.traits.defs[t.0].methods[*mi].func;
                    let by_value = self.g.funcs[f].params.first().is_some_and(|p| *p == Type::Param(self.g.traits.defs[t.0].self_param));
                    let r = if by_value { r.clone() } else { format!("&{r}") };
                    let text = if inner.is_empty() { format!("{n}.{}({r})", name.name) } else { format!("{n}.{}({r}, {inner})", name.name) };
                    forms.push(format!("`{text}`"));
                    d = d.fix(format!("write `{text}`"), vec![(Span { lo: recv.unwrap().lo, hi: span.hi }, text)]);
                }
                d = d.help(format!("write {}", forms.join(" or ")));
            }
            // `Sq.zero()`, `T.zero()` (an associated function, called or
            // not): the qualified form `<Sq as Zero>.zero()` (milestone I;
            // the tools review's T11), one fix per trait.
            (None, Some(a)) if a.is_empty() || (a.starts_with('(') && a.ends_with(')')) => {
                let ty_span = Span { lo: span.lo, hi: name.span.lo.saturating_sub(1) };
                let ty_text = self.g.text_of(ty_span).filter(|t| !t.is_empty() && !t.contains(['(', '{', ';'])).unwrap_or_else(|| shown.clone());
                let mut forms = Vec::new();
                for n in &names {
                    let text = format!("<{ty_text} as {n}>.{}{a}", name.name);
                    forms.push(format!("`{text}`"));
                    d = d.fix(format!("write `{text}`"), vec![(span, text)]);
                }
                d = d.help(format!("write {}", forms.join(" or ")));
            }
            _ => {
                let forms: Vec<String> = names.iter().map(|n| format!("`{n}.{}(...)`", name.name)).collect();
                d = d.help(format!("write {}", forms.join(" or ")));
            }
        }
        self.diags.push(d);
    }

    /// The call of trait `t`'s method `mi` on `b`, whose type (or what it
    /// reaches at `level`: 0 the value itself, 1 or more through views and
    /// boxes) is `st`, `Self`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn trait_call_on(&mut self, t: TraitId, mi: usize, st: Type, level: usize, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], own: Option<Vec<Type>>, expected: Option<&Type>, span: Span) -> hir::Expr {
        let tm = self.g.traits.defs[t.0].methods[mi].clone();
        let tname = self.g.trait_name(t);
        let shown = format!("{tname}.{}", tm.name);
        let check_rest = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
            err_expr(span)
        };
        if self.fn_trait_named(t, name) {
            return check_rest(self);
        }
        // `x.drop()` (Rust's E0040): the cleanup without the freeing.
        if t == TraitId::Drop {
            let fix_text = self.g.text_of(bspan).map(|x| format!("drop({x})"));
            let mut d = Diag::error(name.span, "`Drop`'s `drop` isn't called directly: `drop(x)` runs it and then frees what `x` owns")
                .note(None, "calling the cleanup alone would leave the value usable, and the next `drop` would run it again");
            if let Some(fx) = fix_text {
                d = d.help(format!("write `{fx}`")).fix(format!("write `{fx}`"), vec![(Span { lo: bspan.lo, hi: span.hi }, fx)]);
            }
            self.diags.push(d);
            return check_rest(self);
        }
        let fid = tm.func;
        let resolved = self.resolved_fn(t, mi, &st);
        if self.g.traits.defs[t.0].params.is_empty() {
            crate::ide::use_(name.span, crate::ide::Def::Func(resolved));
        }
        let sig = &self.g.funcs[fid];
        let Some(kind) = sig.recv else {
            self.diags.push(
                Diag::error(name.span, format!("`{}` is an associated function of trait `{tname}` (it has no `self`), so it isn't called on a value", tm.name))
                    .note(Some(sig.span), "it is declared here")
                    .help(format!("call it `{}.{}(...)`", self.show(&st), tm.name)),
            );
            return check_rest(self);
        };
        let (params, ret, names) = (sig.params.clone(), sig.ret.clone(), sig.param_names.clone());
        let gens = sig.generics.clone();
        // (After `Self`, a generic trait's parameters: milestone I.)
        let k = sig.impl_generics;
        let mut known: Vec<Option<Type>> = vec![None; gens.len()];
        known[0] = Some(st.clone());
        if let Some(ts) = own {
            if ts.len() != gens.len() - k {
                let n = gens.len() - k;
                self.diags.push(Diag::error(span, format!("`{shown}` takes {n} type argument{} of its own, but {} {} given", if n == 1 { "" } else { "s" }, ts.len(), if ts.len() == 1 { "was" } else { "were" })));
                return check_rest(self);
            }
            for (i, x) in ts.into_iter().enumerate() {
                known[k + i] = Some(x);
            }
        }
        // `x.into()` with nothing to say what it converts to (plan §28.3.4).
        let l = self.g.traits.lang.clone();
        if (l.into == Some(t) || l.try_into == Some(t)) && known[1].is_none() && expected.is_none_or(|e| e.is_flexible()) {
            let (m, x) = if l.into == Some(t) { ("into", "from") } else { ("try_into", "try_from") };
            let recv = self.g.text_of(bspan).unwrap_or_else(|| "x".into());
            // A placeholder that isn't one of the item's names, or the
            // type a bound `U: From<T>` says it converts to (the
            // verification's NIT 2).
            let from = if l.into == Some(t) { l.from } else { l.try_from };
            let target = matches!(st, Type::Param(_)).then(|| self.g.params.iter().find(|q| q.proj.is_none() && q.insts.iter().any(|i| Some(i.trait_) == from && i.args.first() == Some(&st))).map(|q| q.name.clone())).flatten();
            let ty = target.unwrap_or_else(|| "TYPE".to_string());
            self.diags.push(
                Diag::error(span, format!("can't infer what `{recv}.{m}()` converts to: nothing here says which type"))
                    .help(format!("give it a type (`let y: {ty} = {recv}.{m}();`) or call `{ty}.{x}({recv})`")),
            );
            return check_rest(self);
        }
        // `it.collect()` with nothing to say what it builds (milestone E,
        // plan §35.3.2, ED2): E's message, the item type filled in.
        if l.iterator == Some(t) && tm.name == "collect" && known[k].is_none() && expected.is_none_or(|e| e.is_flexible()) {
            self.collect_untyped(&st, name, span);
            return check_rest(self);
        }
        if l.iterator == Some(t)
            && tm.name == "collect"
            && let Some(b) = known[k].clone().or_else(|| expected.filter(|e| !e.is_flexible() && !e.contains_error()).cloned())
            && !self.collect_target_ok(&st, &b, bspan, name, span)
        {
            return check_rest(self);
        }
        let want = self.subst_known(&params[0], &gens, &known);
        // (A temporary for J's `var self` methods: plan §30.6.2.)
        self.j_temp = (self.g.traits.lang.iterator == Some(t) && crate::jlib::VAR_SELF.contains(&tm.name.as_str())) || (self.g.traits.lang.double_ended == Some(t) && crate::jlib::E_VAR_SELF.contains(&tm.name.as_str()));
        let (temp, recv) = self.trait_receiver(b, bspan, kind, &want, level, &shown);
        self.j_temp = false;
        let what = format!("the method `{shown}`");
        self.trait_hint = self.trait_hint_for(t, &st);
        self.method_own = Some(k);
        // A view struct's own `impl`'s method (milestone V-b, plan §37.9.1):
        // `Self` is the `impl`'s concrete head, which no template stores.
        let d = self.g.defs();
        if crate::types::view_struct(&st, &d) && !crate::types::has_param(&st, &d) && self.resolved_fn(t, mi, &st) != fid {
            self.vs_self = gens.first().copied();
        }
        let r = self.generic_args(fid, &params[1..], &ret, args, known, expected, &what, Some((&shown, &names[1..])), span);
        self.vs_self = None;
        self.method_own = None;
        self.trait_hint = None;
        let Some((targs, rest)) = r else {
            return err_expr(span);
        };
        let ret = self.subst_all(&ret, &gens, &targs);
        self.call_edges(fid, &targs, span);
        self.trait_edges(t, Some(mi), &targs[0], span);
        crate::ide::inst(name.span, &gens, &targs);
        if l.iterator == Some(t) && tm.name == "collect" {
            let item = self.g.traits.lang.iterator.and_then(|it| crate::gtraits::project(&targs[0], &crate::types::TraitInst::bare(it), 0, self.g.defs()));
            self.collect_obligation(&targs[0], &targs[1], item, span);
            if crate::ide::on() {
                crate::ide::note(name.span, self.collect_builder(&targs[0], &targs[1]));
            }
        }
        // (The editor: the `impl` of the arguments found, milestone I.)
        let np = self.g.traits.defs[t.0].params.len();
        if np > 0 {
            crate::ide::use_(name.span, crate::ide::Def::Func(self.resolved_fn_args(t, mi, &targs[0], &targs[1..1 + np])));
        }
        let mut vals = vec![recv];
        vals.extend(rest);
        let call = hir::Expr { kind: H::Call(fid, targs, vals, self.take_call()), ty: ret.clone(), span };
        match temp {
            Some((id, init)) => {
                let blk = hir::Block { stmts: vec![hir::Stmt::Let(id, init)], tail: Some(Box::new(call)), ty: ret.clone(), end: Default::default(), drops: Vec::new() };
                hir::Expr { kind: H::Block(blk), ty: ret, span }
            }
            None => call,
        }
    }

    /// The receiver of a trait method of `kind` whose parameter type is
    /// `want`, from `b`: at level 0 `b` is `Self` itself (its address for a
    /// view receiver, even when `Self` is a box or a raw pointer); further
    /// in, through views and boxes, as R's methods take it.
    fn trait_receiver(&mut self, b: hir::Expr, bspan: Span, kind: ast::Recv, want: &Type, level: usize, shown: &str) -> (Option<(LocalId, hir::Expr)>, hir::Expr) {
        if level == 0 && matches!(b.ty, Type::Ptr(..)) {
            return self.receiver_place(b, bspan, kind, want, shown);
        }
        // A view of a box whose `impl` is the box's (`impl<T: Shape> Shape
        // for box T`, level 1): the view itself is the receiver, as in
        // `Shape.area(p)` (milestone W's review, core NIT 2).
        if level == 1
            && let Type::Ptr(inner, v) = &b.ty
            && matches!(v, View::Mut | View::Const)
            && matches!(**inner, Type::Ptr(_, View::Own))
        {
            let v = *v;
            return match kind {
                ast::Recv::Ref => (None, hir::Expr { ty: want.clone(), ..b }),
                ast::Recv::Mut if v == View::Mut => (None, b),
                ast::Recv::Mut => {
                    self.recv_read_only(&b, bspan, shown);
                    (None, err_expr(bspan))
                }
                // `self` by value: the box, moved out of what the view
                // points to (refused there, as `*p` would be).
                ast::Recv::Value => {
                    let ty = (**inner).clone();
                    (None, hir::Expr { kind: H::Deref(Box::new(b)), ty, span: bspan })
                }
            };
        }
        self.receiver(b, bspan, kind, want, shown)
    }

    /// The function a call of trait `t`'s method `mi` on `Self` = `st`
    /// reaches, for the editor (go to definition): the `impl`'s method, or
    /// the trait's.
    pub(super) fn resolved_fn(&self, t: TraitId, mi: usize, st: &Type) -> usize {
        self.resolved_fn_args(t, mi, st, &[])
    }

    /// `resolved_fn` for a generic trait's instance (milestone I): the
    /// `impl` of those arguments (or the one `impl` of the head, when
    /// they aren't known).
    pub(super) fn resolved_fn_args(&self, t: TraitId, mi: usize, st: &Type, args: &[Type]) -> usize {
        let decl = self.g.traits.defs[t.0].methods[mi].func;
        let d = self.g.defs();
        let np = self.g.traits.defs[t.0].params.len();
        if np > 0 || self.g.traits.lang.is_lang(t) {
            let inst = crate::types::TraitInst { trait_: t, args: args.to_vec(), bindings: Vec::new() };
            if args.len() == np
                && let Some((i, _)) = crate::gtraits::impl_for_inst(st, &inst, &d)
            {
                return self.g.traits.impls[i].methods.get(mi).copied().flatten().unwrap_or(decl);
            }
            if let Some(h) = crate::types::head_of(st, &d)
                && let [i] = crate::gtraits::impls_of(t, h, &d)[..]
            {
                return self.g.traits.impls[i].methods.get(mi).copied().flatten().unwrap_or(decl);
            }
            return decl;
        }
        match self.g.traits.impl_for(t, st, &d) {
            Some(im) => im.methods.get(mi).copied().flatten().unwrap_or(decl),
            None => decl,
        }
    }

    /// The trait named by `e` (not a local, a type or a type parameter),
    /// if it names one: `Shape`, `m.Shape`, `Ord`.
    pub(super) fn trait_name_expr(&self, e: &ast::Expr) -> Option<TraitId> {
        let A::Name(n) = &e.kind else { return None };
        if self.lookup(n).is_some() || self.param_named(n).is_some() {
            return None;
        }
        self.g.trait_named(n, e.span)
    }

    /// The type parameter in scope named `n` (not `Self` of an `impl`).
    pub(super) fn param_named(&self, n: &str) -> Option<ParamId> {
        self.tparams.iter().copied().find(|&p| self.g.params[p].name == n)
    }

    /// The type named by `e` as the `Self` of `Type.m(...)`: a type
    /// parameter (`T`, a trait's `Self`), `Self` of an `impl`, or a
    /// built-in type's name (`i64`, `String`). (Structs and enums go
    /// through `assoc_call`.)
    pub(super) fn self_type_expr(&self, e: &ast::Expr) -> Option<Type> {
        let A::Name(n) = &e.kind else { return None };
        if self.lookup(n).is_some() {
            return None;
        }
        if let Some(p) = self.param_named(n) {
            return Some(Type::Param(p));
        }
        if n == "Self" {
            return self.self_ty.clone();
        }
        if self.g.global_ids.contains_key(self.g.key(n, e.span).as_ref()) || self.g.func_ids.contains_key(self.g.key(n, e.span).as_ref()) {
            return None;
        }
        match n.as_str() {
            "bool" => Some(Type::Bool),
            "f64" => Some(Type::F64),
            "String" => Some(Type::String),
            _ => IntTy::from_name(n).map(Type::Int),
        }
    }

    /// `Trait.m(args)` (plan §25.2): the trait's method or associated
    /// function, `Self` inferred from the arguments or the type expected.
    pub(super) fn trait_path_call(&mut self, t: TraitId, name: &ast::Ident, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        self.trait_path_call_with(t, None, name, args, expected, span)
    }

    /// `Trait.m(args)`, or with the trait's arguments written,
    /// `From.<u16>.from(x)` (milestone I, ID35: all of them).
    pub(super) fn trait_path_call_with(&mut self, t: TraitId, targs_written: Option<Vec<Type>>, name: &ast::Ident, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        let tname = self.g.trait_name(t);
        let Some(mi) = self.trait_method_named(t, name, span) else {
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        };
        if self.fn_trait_named(t, name) {
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        if t == TraitId::Drop {
            self.diags.push(Diag::error(name.span, "`Drop.drop` isn't called directly: `drop(x)` runs it and then frees what `x` owns").help("write `drop(x)`"));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        // `Shape.area(d)` with `d` a trait object (milestone Y, YD21): the
        // call through its vtable.
        if let Some(x) = self.dyn_path_call(t, targs_written.as_deref(), mi, name, args, span) {
            return x;
        }
        let fid = self.g.traits.defs[t.0].methods[mi].func;
        let sig = &self.g.funcs[fid];
        let (params, ret, names, n) = (sig.params.clone(), sig.ret.clone(), sig.param_names.clone(), sig.generics.len());
        let shown = format!("{tname}.{}", name.name);
        let mut known: Vec<Option<Type>> = vec![None; n];
        if let Some(ts) = targs_written {
            let np = self.g.traits.defs[t.0].params.len();
            if ts.len() != np {
                let d = if np == 0 {
                    Diag::error(span, format!("`{tname}` takes no type arguments")).help(format!("write `{tname}.{}(...)`", name.name))
                } else {
                    Diag::error(span, format!("`{tname}` takes {np} type argument{}, but {} {} given", if np == 1 { "" } else { "s" }, ts.len(), if ts.len() == 1 { "was" } else { "were" })).note(None, "all of them are given, or none (then they are inferred)")
                };
                self.diags.push(d);
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
            for (i, x) in ts.into_iter().enumerate() {
                known[1 + i] = Some(x);
            }
        }
        // `Self` from nothing (plan §25.2): the result's type must say it.
        let sp = self.g.traits.defs[t.0].self_param;
        let d = self.g.defs();
        let mut in_params = Vec::new();
        params.iter().for_each(|p| super::generic::params_of(p, &d, &mut in_params));
        let from_ret = expected.is_some_and(|e| !e.is_flexible());
        if !in_params.contains(&sp) && !from_ret {
            crate::ide::use_(name.span, crate::ide::Def::Func(fid));
            self.diags.push(
                Diag::error(span, format!("can't infer `Self` for `{shown}`: nothing here says which type it is for"))
                    .note(None, format!("`{}` takes no value of its type, so only the type its result is given can say it", name.name))
                    .help(format!("give the result a type (`let x: TYPE = {shown}(...)`), or call it on the type: `TYPE.{}(...)`", name.name)),
            );
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        self.lazy_hint = Some(t);
        let r = self.generic_args(fid, &params, &ret, args, known, expected, &format!("`{shown}`"), Some((&shown, &names)), span);
        self.lazy_hint = None;
        let Some((targs, vals)) = r else {
            crate::ide::use_(name.span, crate::ide::Def::Func(fid));
            return err_expr(span);
        };
        // For the editor: the function that answers it, `Self` now known
        // (the `impl`'s method, milestone W's review).
        crate::ide::use_(name.span, crate::ide::Def::Func(self.resolved_fn(t, mi, &targs[0])));
        let gens = self.g.funcs[fid].generics.clone();
        let ret = self.subst_all(&ret, &gens, &targs);
        self.call_edges(fid, &targs, span);
        self.trait_edges(t, Some(mi), &targs[0], span);
        crate::ide::inst(name.span, &gens, &targs);
        hir::Expr { kind: H::Call(fid, targs, vals, self.take_call()), ty: ret, span }
    }

    /// The method `name` of trait `t`, reported if it has none.
    fn trait_method_named(&mut self, t: TraitId, name: &ast::Ident, span: Span) -> Option<usize> {
        let td = &self.g.traits.defs[t.0];
        if let Some(mi) = td.methods.iter().position(|m| m.name == name.name) {
            return Some(mi);
        }
        let tname = self.g.trait_name(t);
        let names: Vec<&str> = td.methods.iter().map(|m| m.name.as_str()).collect();
        let mut d = Diag::error(name.span, format!("trait `{tname}` has no method `{}`", name.name));
        d = if names.is_empty() { d.note(None, format!("`{tname}` has no methods")) } else { d.note(None, format!("its methods are: {}", names.join(", "))) };
        let _ = span;
        self.diags.push(d.did_you_mean(&name.name, name.span, names.iter().copied()));
        None
    }

    /// `Type.m(args)`, `Self` known (`T.unit()`, `Self.unit()`,
    /// `Square.area(&s)`, `i64.unit()`): a method of a trait it has that
    /// the file sees (a type parameter: of its bounds), with all its
    /// arguments, a method's receiver first. None if none has `m`.
    pub(super) fn type_trait_call(&mut self, st: &Type, name: &ast::Ident, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> Option<hir::Expr> {
        let traits = match st {
            Type::Param(p) => self.bound_traits(*p),
            _ => self.traits_visible(name.span),
        };
        let cands = self.candidates(st, &name.name, &traits);
        let (t, mi) = match cands.len() {
            0 => return None,
            1 => cands[0],
            _ => {
                self.ambiguous(&cands, st, name, None, span);
                for a in args {
                    self.expr(a, None);
                }
                return Some(err_expr(span));
            }
        };
        if t == TraitId::Drop {
            self.diags.push(Diag::error(name.span, "`Drop`'s `drop` isn't called directly: `drop(x)` runs it and then frees what `x` owns").help("write `drop(x)`"));
            for a in args {
                self.expr(a, None);
            }
            return Some(err_expr(span));
        }
        let fid = self.g.traits.defs[t.0].methods[mi].func;
        // (A generic trait's: once its arguments are known, below.)
        if self.g.traits.defs[t.0].params.is_empty() {
            crate::ide::use_(name.span, crate::ide::Def::Func(self.resolved_fn(t, mi, st)));
        }
        let sig = &self.g.funcs[fid];
        let (params, ret, names, n) = (sig.params.clone(), sig.ret.clone(), sig.param_names.clone(), sig.generics.len());
        let shown = format!("{}.{}", self.show(st), name.name);
        let mut known = vec![None; n];
        known[0] = Some(st.clone());
        self.trait_hint = self.trait_hint_for(t, st);
        let r = self.generic_args(fid, &params, &ret, args, known, expected, &format!("`{shown}`"), Some((&shown, &names)), span);
        self.trait_hint = None;
        let Some((targs, vals)) = r else {
            return Some(err_expr(span));
        };
        let gens = self.g.funcs[fid].generics.clone();
        let ret = self.subst_all(&ret, &gens, &targs);
        self.call_edges(fid, &targs, span);
        self.trait_edges(t, Some(mi), &targs[0], span);
        crate::ide::inst(name.span, &gens, &targs);
        let np = self.g.traits.defs[t.0].params.len();
        if np > 0 {
            crate::ide::use_(name.span, crate::ide::Def::Func(self.resolved_fn_args(t, mi, &targs[0], &targs[1..1 + np])));
        }
        Some(hir::Expr { kind: H::Call(fid, targs, vals, self.take_call()), ty: ret, span })
    }

    /// The trait method `m` that `Type.m` names where `Type` names a
    /// generic struct or enum `o` bare (`Wrap.area`, milestone W's review,
    /// core NIT 1, and milestone X): the one trait the file sees with an
    /// `impl` for `Type<...>` and a method `m`, with that head and the
    /// type's name. None if no such trait has `m` (or it is `Drop`'s);
    /// `Some(Err(()))` when several do (reported).
    fn bare_generic_trait(&mut self, o: Owner, base: &ast::Expr, name: &ast::Ident, value: bool) -> Option<Result<(TraitId, usize, crate::types::Head, String), ()>> {
        let A::Name(n) = &base.kind else { return None };
        let (head, tname) = match o {
            Owner::Struct(id) if !self.g.structs[id].params.is_empty() => (crate::types::Head::Struct(id), self.g.structs[id].name.clone()),
            Owner::Enum(id) if !self.g.enums[id].params.is_empty() => (crate::types::Head::Enum(id), self.g.enums[id].name.clone()),
            _ => return None,
        };
        if n == "Self" {
            return None;
        }
        let cands = self.generic_trait_cands(o, name);
        let (t, mi) = match cands.as_slice() {
            [] => return None,
            [c] => *c,
            _ => {
                let call = if value { "" } else { "(...)" };
                let names: Vec<String> = cands.iter().map(|(t, _)| format!("`{}.{}{call}`", self.g.trait_name(*t), name.name)).collect();
                self.diags.push(Diag::error(name.span, format!("`{}` is a method of more than one trait `{tname}` implements: say which", name.name)).help(format!("write {}", names.join(" or "))));
                return Some(Err(()));
            }
        };
        // `Drop`'s `drop` (milestone X's review): what `Type.drop` says
        // of every type.
        if t == TraitId::Drop {
            if value {
                self.diags.push(Diag::error(base.span.to(name.span), "`drop` takes a value of any type: call it, `drop(x)`").note(None, "`Drop`'s `drop` isn't a function value"));
            } else {
                self.diags.push(Diag::error(name.span, "`Drop`'s `drop` isn't called directly: `drop(x)` runs it and then frees what `x` owns").help("write `drop(x)`"));
            }
            return Some(Err(()));
        }
        Some(Ok((t, mi, head, tname)))
    }

    /// The methods named `name` of the traits the file sees that the
    /// generic struct or enum `o` has for some type arguments: those with
    /// an `impl` (or a derived order) for it; failing those (milestone X's
    /// review), the prelude's it has automatically or by a checked derive
    /// (equality, `Clone`, `Debug`, `Display`), as its instance at `i64`,
    /// which has every one, has them (klc doc's "Automatic" decides so
    /// too).
    fn generic_trait_cands(&mut self, o: Owner, name: &ast::Ident) -> Vec<(TraitId, usize)> {
        let head = match o {
            Owner::Struct(id) => crate::types::Head::Struct(id),
            Owner::Enum(id) => crate::types::Head::Enum(id),
        };
        let visible = self.traits_visible(name.span);
        let method = |c: &Self, t: TraitId| c.g.traits.defs[t.0].methods.iter().position(|m| m.name == name.name);
        let cands: Vec<(TraitId, usize)> = visible.iter().filter(|t| self.g.traits.table.contains_key(&(**t, head))).filter_map(|&t| method(self, t).map(|mi| (t, mi))).collect();
        if !cands.is_empty() {
            return cands;
        }
        let auto: Vec<(TraitId, usize)> = visible.iter().filter(|t| TraitId::ALL.contains(t)).filter_map(|&t| method(self, t).map(|mi| (t, mi))).collect();
        if auto.is_empty() {
            return auto;
        }
        let i64_ = || Type::Int(crate::types::IntTy::I64);
        let d = self.g.defs();
        let inst = match o {
            Owner::Struct(id) => Type::Struct(crate::types::struct_instance(id, vec![i64_(); self.g.structs[id].params.len()], d)),
            Owner::Enum(id) => {
                let i = crate::types::enum_instance(id, vec![i64_(); self.g.enums[id].params.len()], d);
                self.g.enums[id].ty(i)
            }
        };
        auto.into_iter().filter(|(t, _)| self.trait_why(&inst, *t).is_ok()).collect()
    }

    /// Does a trait the file sees give the struct or enum `o` a function
    /// `name` (for a generic one, for some type arguments)?
    pub(super) fn has_trait_fn(&mut self, o: Owner, name: &ast::Ident) -> bool {
        let (generic, ty) = match o {
            Owner::Struct(id) => (!self.g.structs[id].params.is_empty(), Type::Struct(id)),
            Owner::Enum(id) => (!self.g.enums[id].params.is_empty(), self.g.enums[id].ty(id)),
        };
        if generic {
            !self.generic_trait_cands(o, name).is_empty()
        } else {
            !self.candidates(&ty, &name.name, &self.traits_visible(name.span)).is_empty()
        }
    }

    /// `Type.m` or `Type.m(...)` for the instance `st` of the generic
    /// struct or enum `o` (`Tree.<bool>.m`, `Self.m`) where no trait gives
    /// it `m` but one gives it to other instances (milestone X's review):
    /// reported (why `st` doesn't have the trait), true; false if none.
    pub(super) fn trait_fn_unmet(&mut self, o: Owner, st: &Type, name: &ast::Ident, call: bool, span: Span) -> bool {
        let (head, tname) = match o {
            Owner::Struct(id) if !self.g.structs[id].params.is_empty() => (crate::types::Head::Struct(id), self.g.structs[id].name.clone()),
            Owner::Enum(id) if !self.g.enums[id].params.is_empty() => (crate::types::Head::Enum(id), self.g.enums[id].name.clone()),
            _ => return false,
        };
        let [(t, _)] = self.generic_trait_cands(o, name)[..] else { return false };
        if self.trait_why(st, t).is_ok() {
            return false;
        }
        let shown = format!("{tname}.{}", name.name);
        !self.bare_generic_self_ok(t, st, head, &tname, &shown, name, call, span)
    }

    /// The error for type arguments written on the struct or enum `o`
    /// (`base`, `Level.<i64>`) that don't fit it: it isn't generic, or
    /// takes another number (the inherent path's words, `type_args`).
    pub(super) fn assoc_args_error(&mut self, o: Owner, base: &ast::Expr) {
        let A::TypeArgs(_, tys) = &base.kind else { return };
        let tn = self.g.owner_name(o).to_string();
        let params = match o {
            Owner::Struct(id) => self.g.structs[id].params.clone(),
            Owner::Enum(id) => self.g.enums[id].params.clone(),
        };
        if params.is_empty() {
            self.diags.push(Diag::error(base.span, format!("`{tn}` isn't generic, so it takes no type arguments")).help("leave out the `.<...>`"));
            return;
        }
        let names: Vec<&str> = params.iter().map(|&p| self.g.params[p].name.as_str()).collect();
        self.diags.push(
            Diag::error(base.span, format!("`{tn}` takes {} type argument{} (`{}`), but {} {} given", params.len(), if params.len() == 1 { "" } else { "s" }, names.join(", "), tys.len(), if tys.len() == 1 { "was" } else { "were" }))
                .note(None, "all of them are given, or none (then they are inferred)"),
        );
    }

    /// Is `st`, which `Type.m` (`shown`) inferred for the bare generic
    /// type `tname`, an instance of it with trait `t`? Reported at `span`
    /// if not.
    #[allow(clippy::too_many_arguments)]
    fn bare_generic_self_ok(&mut self, t: TraitId, st: &Type, head: crate::types::Head, tname: &str, shown: &str, name: &ast::Ident, call: bool, span: Span) -> bool {
        if crate::types::head_of(st, &self.g.defs()) != Some(head) {
            let sshown = self.show(st).to_string();
            self.diags.push(Diag::error(span, format!("`{shown}` is `{}`'s method for {}, and this {} it for {}", self.g.trait_name(t), crate::names::a_code(tname), if call { "calls" } else { "takes" }, crate::names::a_code(&sshown))).help(format!("write `{}.{}{}`", self.g.trait_name(t), name.name, if call { "(...)" } else { "" })));
            return false;
        }
        if let Err(w) = self.trait_why(st, t) {
            let sshown = self.show(st).to_string();
            let mut d = Diag::error(span, format!("`{sshown}` isn't `{}`, which `{sshown}.{}` needs", self.g.trait_name(t), name.name));
            // Why (the verification's N3): an `impl`'s bound; a type
            // parameter without the bound, with U's fix adding it; or what
            // the instance holds.
            d = match &w {
                ops::Why::ImplBound(i, q, b) => d.note(None, self.impl_bound_text(*i, *q, *b, st)),
                ops::Why::Bound(q, qb) => {
                    let (help, fix) = self.bound_fix(*q, *qb);
                    let qn = self.g.params[*q].name.clone();
                    d.note(None, format!("`{qn}` isn't `{}`", self.g.trait_name(*qb))).help(help.clone()).fix(help, fix)
                }
                w => {
                    let text = self.why_text(w, st, t);
                    if text.is_empty() { d } else { d.note(None, text) }
                }
            };
            self.diags.push(d);
            return false;
        }
        true
    }

    /// `Type.m` as a function value where `Type` names a generic struct or
    /// enum `o` bare (`let h: fn(*const S<i64>) -> i64 = S.m;`, milestone
    /// X): a method of a trait the file sees with an `impl` for
    /// `Type<...>`, `Self` inferred from the function type expected, as
    /// `Trait.m` infers it. None if no such trait has `m`.
    pub(super) fn bare_generic_trait_value(&mut self, o: Owner, base: &ast::Expr, name: &ast::Ident, expected: Option<&Type>, span: Span) -> Option<hir::Expr> {
        let (t, mi, head, tname) = match self.bare_generic_trait(o, base, name, true)? {
            Ok(c) => c,
            Err(()) => return Some(err_expr(span)),
        };
        let fid = self.g.traits.defs[t.0].methods[mi].func;
        let sig = &self.g.funcs[fid];
        let gens = sig.generics.clone();
        let fty = Type::Fn(sig.params.clone(), Box::new(sig.ret.clone()));
        let shown = format!("{tname}.{}", name.name);
        let mut map: Vec<Option<Type>> = vec![None; gens.len()];
        if let Some(e) = expected {
            self.unify(&fty, e, &gens, &mut map);
        }
        // `Self` in `Type.m`'s function type (milestone X's review): a
        // function type expected that doesn't fit it is a mismatch (shown
        // with `Self` the generic type); without `Self` in it, only the
        // type arguments written can say which instance it is.
        let mut ps = Vec::new();
        super::generic::params_of(&fty, &self.g.defs(), &mut ps);
        let has_self = ps.contains(&gens[0]);
        if map[0].is_none()
            && has_self
            && let Some(e) = expected.filter(|e| !e.is_flexible() && !crate::types::has_param(e, &self.g.defs()))
        {
            let tmpl = match o {
                Owner::Struct(id) => Type::Struct(id),
                Owner::Enum(id) => self.g.enums[id].ty(id),
            };
            let found = self.subst_all(&fty, &gens[..1], &[tmpl]);
            self.diags.push(
                Diag::error(span, format!("mismatched types: expected {}, found {}", self.show(e), self.show(&found)))
                    .note(None, format!("`{shown}` is `{}`'s method for {}", self.g.trait_name(t), crate::names::a_code(&tname))),
            );
            return Some(err_expr(span));
        }
        let Some(st) = map[0].clone() else {
            let ps: Vec<String> = match o {
                Owner::Struct(id) => self.g.structs[id].params.iter().map(|p| self.g.params[*p].name.clone()).collect(),
                Owner::Enum(id) => self.g.enums[id].params.iter().map(|p| self.g.params[*p].name.clone()).collect(),
            };
            let ts = vec!["TYPE"; ps.len()].join(", ");
            let list = ps.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", ");
            let them = if ps.len() == 1 { "it stands" } else { "they stand" };
            let d = Diag::error(span, format!("can't infer {list} for `{shown}`: nothing here says which type {them} for"));
            self.diags.push(if has_self {
                d.note(None, "a function value's type arguments are inferred from the function type the context expects")
                    .help(format!("give them on the type, `{tname}.<{ts}>.{}`, or give the value a function type (`let f: fn(...) -> ... = {shown};`)", name.name))
            } else {
                d.note(None, format!("`{}`'s function type doesn't say which {} it is for", name.name, crate::names::a_code(&tname).split_once(' ').map_or("", |x| x.1)))
                    .help(format!("give them on the type, `{tname}.<{ts}>.{}`", name.name))
            });
            return Some(err_expr(span));
        };
        if st.contains_error() || !self.bare_generic_self_ok(t, &st, head, &tname, &shown, name, false, span) {
            return Some(err_expr(span));
        }
        Some(self.trait_fn_value(t, mi, Some(st), name, expected, span))
    }

    /// `Type.m(args)` where `Type` names a generic struct or enum `o` bare
    /// (`Wrap.area(&w)`, milestone W's review, core NIT 1): a method of a
    /// trait the file sees with an `impl` for `Type<...>`, `Self` inferred
    /// from the arguments, as the inherent path infers its `impl`'s type
    /// arguments. None if no such trait has `m`.
    pub(super) fn bare_generic_trait_call(&mut self, o: Owner, base: &ast::Expr, name: &ast::Ident, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> Option<hir::Expr> {
        let (t, mi, head, tname) = match self.bare_generic_trait(o, base, name, false)? {
            Ok(c) => c,
            Err(()) => {
                for a in args {
                    self.expr(a, None);
                }
                return Some(err_expr(span));
            }
        };
        let fid = self.g.traits.defs[t.0].methods[mi].func;
        let sig = &self.g.funcs[fid];
        let (params, ret, names, n) = (sig.params.clone(), sig.ret.clone(), sig.param_names.clone(), sig.generics.len());
        let shown = format!("{tname}.{}", name.name);
        let known = vec![None; n];
        let Some((targs, vals)) = self.generic_args(fid, &params, &ret, args, known, expected, &format!("`{shown}`"), Some((&shown, &names)), span) else {
            return Some(err_expr(span));
        };
        let st = targs[0].clone();
        if !self.bare_generic_self_ok(t, &st, head, &tname, &shown, name, true, span) {
            return Some(err_expr(span));
        }
        crate::ide::use_(name.span, crate::ide::Def::Func(self.resolved_fn(t, mi, &st)));
        let gens = self.g.funcs[fid].generics.clone();
        let ret = self.subst_all(&ret, &gens, &targs);
        self.call_edges(fid, &targs, span);
        self.trait_edges(t, Some(mi), &targs[0], span);
        crate::ide::inst(name.span, &gens, &targs);
        Some(hir::Expr { kind: H::Call(fid, targs, vals, self.take_call()), ty: ret, span })
    }

    /// `Trait.m` or `Type.m` as a function value (plan §25.2): `Self` from
    /// `st` when known, else from the function type expected.
    pub(super) fn trait_fn_value(&mut self, t: TraitId, mi: usize, st: Option<Type>, name: &ast::Ident, expected: Option<&Type>, span: Span) -> hir::Expr {
        if self.fn_trait_named(t, name) {
            return err_expr(span);
        }
        if t == TraitId::Drop {
            self.diags.push(Diag::error(span, "`drop` takes a value of any type: call it, `drop(x)`").note(None, "`Drop`'s `drop` isn't a function value"));
            return err_expr(span);
        }
        let fid = self.g.traits.defs[t.0].methods[mi].func;
        crate::ide::use_(name.span, crate::ide::Def::Func(match &st {
            Some(s) => self.resolved_fn(t, mi, s),
            None => fid,
        }));
        let n = self.g.funcs[fid].generics.len();
        let mut known = vec![None; n];
        known[0] = st;
        // (No `.<...>` can be written on a trait's method taken as a value:
        // the help says what can, the verification's NIT 1.)
        self.trait_fn_as_value = true;
        let v = self.generic_fn_value_known(fid, known, expected, span);
        self.trait_fn_as_value = false;
        if let H::FuncRef(_, ts) = &v.kind
            && let Some(s) = ts.first()
        {
            let s = s.clone();
            self.trait_edges(t, Some(mi), &s, span);
        }
        v
    }

    /// `Type.m` (not called) through a trait, if one the file sees gives
    /// `m` to `st`.
    pub(super) fn type_trait_value(&mut self, st: &Type, name: &ast::Ident, expected: Option<&Type>, span: Span) -> Option<hir::Expr> {
        let traits = match st {
            Type::Param(p) => self.bound_traits(*p),
            _ => self.traits_visible(name.span),
        };
        let cands = self.candidates(st, &name.name, &traits);
        match cands.len() {
            0 => None,
            1 => Some(self.trait_fn_value(cands[0].0, cands[0].1, Some(st.clone()), name, expected, span)),
            _ => {
                self.ambiguous(&cands, st, name, None, span);
                Some(err_expr(span))
            }
        }
    }

    /// `Trait.m` as a value.
    pub(super) fn trait_path_value(&mut self, t: TraitId, name: &ast::Ident, expected: Option<&Type>, span: Span) -> hir::Expr {
        let Some(mi) = self.trait_method_named(t, name, span) else { return err_expr(span) };
        self.trait_fn_value(t, mi, None, name, expected, span)
    }

    /// The expansive-cycle test's edges of a trait call (plan §25.11):
    /// with `Self` of a known head, the `impl`'s parameters get the head's
    /// arguments (growing where an argument isn't a bare parameter); on a
    /// bare parameter `U`, non-growing edges from `U` to the provided
    /// bodies' `Self` and to every `impl`'s parameters.
    pub(super) fn trait_edges(&mut self, t: TraitId, mi: Option<usize>, st: &Type, span: Span) {
        let edges = trait_edges_of(&self.g.defs(), t, mi, st, span, self.g.trait_name(t));
        self.g.expansion_edges.borrow_mut().extend(edges);
    }
}

/// `FnChecker::trait_edges`'s edges for a call of trait `t`'s method `mi`
/// on `Self` = `st` at `span` (said as `what`). Milestone I (plan
/// §28.3.8, the review's B1): a call of a known method gets the edge to
/// the provided bodies' `Self` only when that method has a provided body
/// the call may reach (on a bare parameter, or a head whose `impl`
/// doesn't write it); the edges from a bare parameter to every `impl`'s
/// parameters are undecided: left out of the expansive-cycle test, and a
/// cycle through them is recursion that may grow, which monomorphization's
/// budget counts (`generic::expansion`). (An operation, `mi` None, keeps
/// W's edges.)
fn trait_edges_of(d: &crate::types::Defs, t: TraitId, mi: Option<usize>, st: &Type, span: Span, what: String) -> Vec<crate::names::Edge> {
    let d = *d;
    let g = d;
    let mut edges = Vec::new();
    let provided = mi.is_none_or(|m| g.traits.defs[t.0].methods.get(m).is_some_and(|x| x.provided));
    match st {
        Type::Param(u) => {
            let sp = g.traits.defs[t.0].self_param;
            if provided {
                edges.push(crate::names::Edge { from: *u, to: sp, growing: false, span, what: what.clone(), arg: st.clone(), undecided: false, auto: false });
            }
            for im in g.traits.impls.iter().filter(|im| im.trait_ == t) {
                for &q in &im.params {
                    edges.push(crate::names::Edge { from: *u, to: q, growing: false, span, what: what.clone(), arg: st.clone(), undecided: mi.is_some(), auto: false });
                }
            }
        }
        _ => {
            let h = crate::types::head_of(st, &d);
            let impls: Vec<usize> = h.map(|h| crate::gtraits::impls_of(t, h, &d)).unwrap_or_default();
            let mut writes = false;
            for i in impls {
                let im = &g.traits.impls[i];
                if mi.is_some_and(|m| im.methods.get(m).copied().flatten().is_some()) {
                    writes = true;
                }
                let args = crate::names::head_args(st, &d);
                for (q, a) in im.params.iter().zip(&args) {
                    let mut ps = Vec::new();
                    super::generic::params_of(a, &d, &mut ps);
                    for p in ps {
                        edges.push(crate::names::Edge { from: p, to: *q, growing: *a != Type::Param(p), span, what: what.clone(), arg: a.clone(), undecided: false, auto: false });
                    }
                }
            }
            // A provided body's `Self`, from the parameters `st` holds.
            if provided && !writes {
                let sp = g.traits.defs[t.0].self_param;
                let mut ps = Vec::new();
                super::generic::params_of(st, &d, &mut ps);
                for p in ps {
                    edges.push(crate::names::Edge { from: p, to: sp, growing: *st != Type::Param(p), span, what: what.clone(), arg: st.clone(), undecided: false, auto: false });
                }
            }
        }
    }
    edges
}

/// The expansive-cycle test's edges of the operations that run the
/// program's implementations (the review's m-5): `==`, `<`, `cmp`,
/// `clone`, `drop`, printing and `append` on a value of a type holding a
/// type parameter make instances as trait calls do, so they get the edges
/// a trait call gets, at each part their helper visits (mono_traits.rs
/// `need`): a part with the program's `impl` (a `Drop`'s parts too), and a
/// part that is a bare parameter (every `impl` of the trait). A program
/// without its own `impl`s of a trait gets none for it.
pub(super) fn operation_edges(g: &Globals, funcs: &[(usize, hir::Func)]) {
    use crate::ast::BinOp;
    let d = g.defs();
    let written = |t: TraitId| g.traits.impls.iter().any(|im| im.trait_ == t && !im.derived && !im.library);
    let mut edges = Vec::new();
    for (_, f) in funcs {
        crate::own::walk_block(&f.body, &mut |e| {
            let mut ops: Vec<(TraitId, &str, &Type)> = Vec::new();
            match &e.kind {
                H::Equal(ne, a, _) => ops.push((TraitId::PartialEq, if *ne { "!=" } else { "==" }, &a.ty)),
                H::Order(op, a, _) => {
                    let w = match op {
                        BinOp::Lt => "<",
                        BinOp::Le => "<=",
                        BinOp::Gt => ">",
                        _ => ">=",
                    };
                    ops.push((TraitId::PartialOrd, w, &a.ty));
                }
                H::Cmp(total, a, _) => {
                    ops.push((TraitId::PartialOrd, if *total { "cmp" } else { "partial_cmp" }, &a.ty));
                    if *total {
                        ops.push((TraitId::Ord, "cmp", &a.ty));
                    }
                }
                H::Clone(x) => ops.push((TraitId::Clone, "clone", &x.ty)),
                H::Drop(x) => ops.push((TraitId::Drop, "drop", &x.ty)),
                H::Print(xs, to) => {
                    let (skip, w) = match to {
                        hir::PrintTo::Formatter(_) => (1, "write"),
                        hir::PrintTo::Format => (0, "format"),
                        hir::PrintTo::Err => (0, "os.eprint"),
                        hir::PrintTo::Panic(_) => (0, "panic"),
                        _ => (0, "print"),
                    };
                    for x in xs.iter().skip(skip) {
                        ops.push((TraitId::Debug, w, &x.ty));
                        ops.push((TraitId::Display, w, &x.ty));
                    }
                }
                H::Append(p, xs) if matches!(&p.ty, Type::Ptr(t, _) if **t == Type::String) => {
                    for x in xs {
                        ops.push((TraitId::Debug, "append", &x.ty));
                        ops.push((TraitId::Display, "append", &x.ty));
                    }
                }
                _ => {}
            }
            for (t, w, ty) in ops {
                if written(t) {
                    parts_edges(&d, t, w, ty, e.span, false, &mut edges);
                }
            }
        }, &mut |_| {});
    }
    g.expansion_edges.borrow_mut().extend(edges);
}

/// The edges of operation `t` (said `w`) on a value of type `ty`, at the
/// parts the operation's helper visits (mono_traits.rs `need`): a part
/// with the program's `impl` (a `Drop`'s parts too), and a part that is a
/// bare parameter (every `impl` of the trait: W's over-wide edges; for an
/// automatic drop's, `auto`, undecided).
fn parts_edges(d: &crate::types::Defs, t: TraitId, w: &str, ty: &Type, span: Span, auto: bool, edges: &mut Vec<crate::names::Edge>) {
    let d = *d;
    if !crate::types::has_param(ty, &d) {
        return;
    }
    let mut todo = vec![ty.clone()];
    let mut seen: Vec<Type> = Vec::new();
    while let Some(x) = todo.pop() {
        if seen.contains(&x) || !crate::types::has_param(&x, &d) {
            continue;
        }
        seen.push(x.clone());
        let user = crate::types::user_impl_of(&x, t, &d).filter(|&i| !d.traits.impls[i].derived);
        let at = edges.len();
        match &x {
            Type::Param(_) => {
                edges.extend(trait_edges_of(&d, t, None, &x, span, w.to_string()).into_iter().map(|e| crate::names::Edge { undecided: auto, ..e }));
                for e in &mut edges[at..] {
                    e.auto = auto;
                }
                continue;
            }
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if user.is_some() => {
                edges.extend(trait_edges_of(&d, t, None, &x, span, w.to_string()));
                for e in &mut edges[at..] {
                    e.auto = auto;
                }
                if t != TraitId::Drop {
                    continue;
                }
            }
            _ => {}
        }
        match &x {
            Type::Struct(id) => todo.extend(d.structs[*id].fields.iter().map(|(_, f)| f.clone())),
            Type::Tagged(id) => todo.extend(d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().cloned())),
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, _) | Type::Ptr(e, _) => todo.push((**e).clone()),
            _ => {}
        }
    }
}

/// The expansive-cycle test's edges of the automatic drops (milestone A;
/// the third and fourth verifications' MINOR 2 and MAJOR 1): what each
/// generic function's drop plan drops (`drops::dropped_types`, after
/// moves and `forget`), the `Drop`s it runs as `drop(x)` would. A program
/// without its own `Drop` gets none.
pub(crate) fn auto_drop_edges(prog: &hir::Program) -> Vec<crate::names::Edge> {
    let d = prog.defs();
    if !prog.traits.impls.iter().any(|im| im.trait_ == TraitId::Drop && !im.derived && !im.library) {
        return Vec::new();
    }
    let mut edges = Vec::new();
    for f in prog.funcs.iter().filter(|f| !f.tparams.is_empty() && !f.bodiless()) {
        let mut tys: Vec<Type> = Vec::new();
        for (t, span) in crate::drops::dropped_types(f) {
            if !tys.contains(&t) && crate::types::has_param(&t, &d) {
                tys.push(t.clone());
                parts_edges(&d, TraitId::Drop, "drop", &t, span, true, &mut edges);
            }
        }
    }
    edges
}

impl FnChecker<'_> {
    /// The type `Type.m` names for a struct or enum `o` written `base`
    /// (milestone W): the type itself, an instance written with its
    /// arguments (`Stack.<i64>`), or `Self` of an `impl`.
    pub(super) fn assoc_self(&mut self, o: Owner, base: &ast::Expr) -> Assoc {
        let (params, ty) = match o {
            Owner::Struct(id) => (self.g.structs[id].params.clone(), Type::Struct(id)),
            Owner::Enum(id) => (self.g.enums[id].params.clone(), self.g.enums[id].ty(id)),
        };
        if params.is_empty() {
            // Type arguments on a type without parameters (milestone X's
            // review: they were ignored).
            if let A::TypeArgs(..) = &base.kind {
                return Assoc::BadArgs(false);
            }
            return Assoc::Type(ty);
        }
        match &base.kind {
            A::Name(n) if n == "Self" => self.self_ty.clone().map_or(Assoc::Bare, Assoc::Type),
            A::TypeArgs(_, tys) => {
                let ts: Vec<Type> = tys.iter().map(|t| self.resolve_type(t)).collect();
                if ts.iter().any(Type::contains_error) {
                    return Assoc::BadArgs(true);
                }
                if ts.len() != params.len() {
                    return Assoc::BadArgs(false);
                }
                let d = self.g.defs();
                Assoc::Type(match o {
                    Owner::Struct(id) => Type::Struct(crate::types::struct_instance(id, ts, d)),
                    Owner::Enum(id) => {
                        let inst = crate::types::enum_instance(id, ts, d);
                        self.g.enums[id].ty(inst)
                    }
                })
            }
            _ => Assoc::Bare,
        }
    }
}

/// The type `Type.m` names (`FnChecker::assoc_self`).
pub(super) enum Assoc {
    /// The type itself, an instance written with its arguments, or `Self`.
    Type(Type),
    /// A generic type named bare: its arguments are inferred.
    Bare,
    /// Type arguments that don't fit the type: an error in one (reported,
    /// true), or the wrong number (not reported yet: `assoc_args_error`).
    BadArgs(bool),
}

impl FnChecker<'_> {
    /// `drop(x)` (milestone W, plan §25.6): the prelude's, where no name
    /// of the file's hides it. `x` moves; its `Drop`s run and what it owns
    /// is freed, deep.
    pub(super) fn drop_call(&mut self, args: &[ast::Expr], name_span: Span, span: Span) -> hir::Expr {
        crate::ide::use_(name_span, crate::ide::Def::Builtin("drop"));
        if args.len() != 1 {
            self.diags.push(Diag::error(span, format!("`drop` takes one argument, the value to drop, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" })));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        let x = self.expr(&args[0], None);
        let d = self.g.defs();
        match &x.ty {
            t if t.is_flexible() => {}
            Type::Ptr(_, View::Mut | View::Const) | Type::Slice(_, View::Mut | View::Const) | Type::Str => {
                self.diags.push(
                    Diag::error(args[0].span, format!("`drop` frees what an owner holds, and {} is a view, which owns nothing", crate::names::a_code(&self.show(&x.ty).to_string())))
                        .note(None, "drop the owner the view views, where it is owned"),
                );
                return err_expr(span);
            }
            Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw) => {
                self.diags.push(
                    Diag::error(args[0].span, "`drop` frees what an owner holds, and a raw pointer is untracked: `free` it in `unsafe`")
                        .note(None, "Kl doesn't know what a raw pointer points to, or whether anything else frees it"),
                );
                return err_expr(span);
            }
            t if !crate::types::has_param(t, &d) && !crate::types::owns(t, &d) && !self.in_internal() => {
                let shown = self.show(t).to_string();
                self.diags.push(
                    Diag::warning(span, format!("`drop` of {} does nothing: it owns no memory and has no `Drop`", crate::names::a_code(&shown)))
                        .note(None, "a value that owns nothing is copied, and nothing frees it")
                        .help("remove the call"),
                );
            }
            _ => {}
        }
        hir::Expr { kind: H::Drop(Box::new(x)), ty: Type::Unit, span }
    }

    /// `forget(x)` (milestone A, plan §27.6): Rust's `mem::forget`, the
    /// prelude's where no name of the file's hides it. `x` moves, and
    /// nothing is done with it: it is never dropped.
    pub(super) fn forget_call(&mut self, args: &[ast::Expr], name_span: Span, span: Span) -> hir::Expr {
        crate::ide::use_(name_span, crate::ide::Def::Builtin("forget"));
        if args.len() != 1 {
            self.diags.push(Diag::error(span, format!("`forget` takes one argument, the value to forget, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" })));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        let x = self.expr(&args[0], None);
        let d = self.g.defs();
        match &x.ty {
            t if t.is_flexible() => {}
            Type::Ptr(_, View::Mut | View::Const) | Type::Slice(_, View::Mut | View::Const) | Type::Str => {
                self.diags.push(
                    Diag::error(args[0].span, format!("`forget` gives up an owner without dropping it, and {} is a view, which owns nothing", crate::names::a_code(&self.show(&x.ty).to_string())))
                        .note(None, "forget the owner the view views, where it is owned"),
                );
                return err_expr(span);
            }
            Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw) => {
                self.diags.push(
                    Diag::error(args[0].span, "a raw pointer is never dropped: there is nothing to forget")
                        .note(None, "Kl doesn't know what a raw pointer points to, and never frees it by itself"),
                );
                return err_expr(span);
            }
            t if !crate::types::has_param(t, &d) && !crate::types::owns(t, &d) && !self.in_internal() => {
                let shown = self.show(t).to_string();
                self.diags.push(
                    Diag::warning(span, format!("`forget` of {} does nothing: it owns no memory and has no `Drop`", crate::names::a_code(&shown)))
                        .note(None, "a value that owns nothing is copied, and nothing drops it")
                        .help("remove the call"),
                );
            }
            _ => {}
        }
        hir::Expr { kind: H::Forget(Box::new(x)), ty: Type::Unit, span }
    }

    /// Is the code being checked the prelude's (milestone W)?
    pub(super) fn in_internal(&self) -> bool {
        self.func_id.is_some_and(|f| crate::modules::internal(&self.g.mods.list[self.g.mods.at(self.g.funcs[f].span.lo)].name))
    }
}

impl FnChecker<'_> {
    /// The fix adding `#[derive(NAME)]` to the program's struct or enum
    /// `t` (milestone W), if it is one of the program's own.
    pub(super) fn derive_fix(&self, t: &Type, name: &str) -> Option<Vec<(Span, String)>> {
        let (span, declared) = match t {
            Type::Struct(id) => {
                let tm = self.g.structs[*id].inst.as_ref().map_or(*id, |(tm, _)| *tm);
                (self.g.struct_spans.get(tm).copied(), self.g.structs[tm].tuple || self.g.structs[tm].generic.is_some())
            }
            Type::Enum(id) | Type::Tagged(id) => {
                let tm = self.g.enums[*id].inst.as_ref().map_or(*id, |(tm, _)| *tm);
                (self.g.enum_spans.get(tm).copied(), self.g.enums[tm].generic.is_some())
            }
            _ => return None,
        };
        let sp = span?;
        if declared || self.g.mods.list[self.g.mods.at(sp.lo)].builtin {
            return None;
        }
        let before = self.g.text_before(sp.lo);
        let n = before.rfind('\n').map_or(before.len(), |i| before.len() - i - 1);
        let at = sp.lo - n as u32;
        Some(vec![(Span { lo: at, hi: at }, format!("#[derive({name})]\n"))])
    }
}

impl FnChecker<'_> {
    /// A `Formatter` used as a value (milestone W's review, core B-2): it
    /// is used only through a `*Formatter`, by its methods or passed on to
    /// a `*Formatter` parameter. Reports an expression `x` whose type is
    /// `Formatter` or holds one other than as a `*Formatter` (`*f`,
    /// `take(f)`, `Some(f)`, `&f`), and a call whose type argument is or
    /// holds one (`keep(*f)`, `Clone.clone(f)`). True if reported.
    pub(super) fn formatter_value(&mut self, x: &hir::Expr) -> bool {
        let defs = self.g.defs();
        let targ = match &x.kind {
            H::Call(_, targs, _, _) | H::FuncRef(_, targs) => targs.iter().find(|t| crate::types::holds_formatter(t, &defs)).cloned(),
            _ => None,
        };
        let d = if let Some(t) = targ {
            let shown = self.show(&t).to_string();
            Diag::error(x.span, format!("a `Formatter` can't be a type argument, and here one is `{shown}`"))
        } else if x.ty == Type::Formatter {
            Diag::error(x.span, "a `Formatter` is no value: it exists only behind a `*Formatter`, the parameter of `fmt`")
        } else if crate::types::holds_formatter(&x.ty, &defs) && !matches!(&x.ty, Type::Ptr(t, View::Mut | View::Const) if **t == Type::Formatter) {
            let shown = self.show(&x.ty).to_string();
            Diag::error(x.span, format!("a `*Formatter` can't be held in another value, and this is {}", crate::names::a_code(&shown)))
        } else {
            return false;
        };
        self.diags.push(d.note(None, FORMATTER_USE));
        true
    }

    /// An operation on a value holding a `*Formatter` (milestone W's
    /// review, core B-2): `==`, `<`, `swap`, `clone`, `append`... would read
    /// or copy the `Formatter` it points to, which is no value. Reports
    /// the first such operand of `op` (as written: "`==`"); true if so.
    #[track_caller]
    pub(super) fn formatter_operand(&mut self, xs: &[&hir::Expr], op: &str, span: Span) -> bool {
        let defs = self.g.defs();
        let Some(x) = xs.iter().find(|x| crate::types::holds_formatter(&x.ty, &defs)) else {
            return false;
        };
        let shown = self.show(&x.ty).to_string();
        self.diags.push(Diag::error(span, format!("{op} can't be applied to a `{shown}`: a `Formatter` is no value")).note(None, FORMATTER_USE));
        true
    }

    /// `f.write(values)` or `f.write_debug(values)` on a `*Formatter`
    /// (milestone W, plan §25.5): each value printed to the sink, as `print`
    /// shows it at the top or (`write_debug`) inside another value.
    pub(super) fn formatter_call(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> hir::Expr {
        let debug = match name.name.as_str() {
            "write" => false,
            "write_debug" => true,
            _ => {
                self.diags.push(
                    Diag::error(name.span, format!("a `Formatter` has no method `{}`", name.name))
                        .note(None, "its methods are: write (values as `print` shows them), write_debug (as inside another value: Rust's `{:?}`)")
                        .did_you_mean(&name.name, name.span, ["write", "write_debug"]),
                );
                for a in args {
                    self.expr(a, None);
                }
                return err_expr(span);
            }
        };
        crate::ide::use_(name.span, crate::ide::Def::Builtin(if debug { "Formatter.write_debug" } else { "Formatter.write" }));
        if let Type::Ptr(_, View::Const) = b.ty {
            self.diags.push(Diag::error(bspan, "a `*const Formatter` can't be written to: `fmt` gets a `*Formatter`").note(None, "writing to the sink changes it"));
            for a in args {
                self.expr(a, None);
            }
            return err_expr(span);
        }
        let mut vals = vec![b];
        let what = format!("`f.{}`", name.name);
        for a in args {
            let x = self.expr(a, None);
            let why = if debug { ops::printable_inside(&x.ty, &self.g.defs()) } else { ops::printable_top(&x.ty, &self.g.defs()) };
            if let Err(w) = why {
                self.missing_bound(&w, &what, &x.ty, a.span);
            }
            if matches!(x.ty, Type::Formatter) || matches!(&x.ty, Type::Ptr(t, _) if **t == Type::Formatter) {
                self.diags.push(Diag::error(a.span, "a `Formatter` isn't printed: it is where the printing goes"));
            }
            // `f.write(*self)` in `Display.fmt` (or `write_debug` in
            // `Debug.fmt`) calls the same `fmt` again, without end; so
            // does `f.write(self)`, which prints what the view points to
            // (milestone W's review, core m-1).
            let p = if let H::Deref(p) = &x.kind { &**p } else { &x };
            if let Some(TraitFn::Impl(i, _)) = self.func_id.and_then(|f| self.g.funcs[f].trait_fn)
                && self.g.traits.impls.get(i).is_some_and(|im| im.trait_ == if debug { TraitId::Debug } else { TraitId::Display })
                && let H::Local(l) = p.kind
                && self.locals[l].name == "self"
            {
                self.diags.push(
                    Diag::warning(a.span, format!("this prints `self` with the `{}` being written, which calls this `fmt` again, without end", if debug { "Debug" } else { "Display" }))
                        .help("write its fields (`f.write(self.x)`), or print it the other way (`write_debug` in `Display`)"),
                );
            }
            vals.push(x);
        }
        let e = hir::Expr { kind: H::Print(vals, hir::PrintTo::Formatter(debug)), ty: Type::Unit, span };
        self.ide_op(name.span, &e);
        e
    }
}

impl FnChecker<'_> {
    /// For the editor (milestone W's review, plan §25.13): the program's
    /// implementations the operation `e` (named or written at `at`: `==`,
    /// `<`, `print`, `f.write`, `clone`, `drop`...) runs on its values at
    /// the top, recorded (`ide::op`). Nothing else changes.
    pub(super) fn ide_op(&self, at: Span, e: &hir::Expr) {
        if !crate::ide::on() {
            return;
        }
        let mut out: Vec<(usize, Option<usize>)> = Vec::new();
        let mut add = |x: Option<(usize, Option<usize>)>| {
            if let Some(x) = x
                && !out.contains(&x)
            {
                out.push(x);
            }
        };
        match &e.kind {
            H::Equal(ne, a, _) => add(self.ide_answer(TraitId::PartialEq, &a.ty, if *ne { &["ne", "eq"] } else { &["eq"] })),
            H::Order(op, a, _) => {
                let m = match op {
                    ast::BinOp::Lt => "lt",
                    ast::BinOp::Le => "le",
                    ast::BinOp::Gt => "gt",
                    _ => "ge",
                };
                add(self.ide_answer(TraitId::PartialOrd, &a.ty, &[m, "partial_cmp"]));
            }
            H::Clone(x) => add(self.ide_answer(TraitId::Clone, &x.ty, &["clone"])),
            H::Drop(x) => add(self.ide_answer(TraitId::Drop, &x.ty, &["drop"])),
            H::Print(xs, to) => {
                let (skip, debug) = match to {
                    hir::PrintTo::Formatter(d) => (1, *d),
                    _ => (0, false),
                };
                for x in xs.iter().skip(skip) {
                    let display = if debug { None } else { self.ide_answer(TraitId::Display, &x.ty, &["fmt"]) };
                    add(display.or_else(|| self.ide_answer(TraitId::Debug, &x.ty, &["fmt"])));
                }
            }
            H::Append(p, xs) if matches!(&p.ty, Type::Ptr(t, _) if **t == Type::String) => {
                for x in xs {
                    add(self.ide_answer(TraitId::Display, &x.ty, &["fmt"]).or_else(|| self.ide_answer(TraitId::Debug, &x.ty, &["fmt"])));
                }
            }
            _ => {}
        }
        crate::ide::op(at, out);
    }

    /// The program's `impl` of trait `t` for type `ty` (its struct or enum),
    /// if it has one: its index, and the first of the methods `prefer` it
    /// writes (None for a derive, whose code is klc's).
    fn ide_answer(&self, t: TraitId, ty: &Type, prefer: &[&str]) -> Option<(usize, Option<usize>)> {
        let i = crate::types::user_impl_of(ty, t, &self.g.defs())?;
        let im = &self.g.traits.impls[i];
        if im.derived {
            return Some((i, None));
        }
        let td = &self.g.traits.defs[t.0];
        let f = prefer.iter().find_map(|m| im.methods.get(td.methods.iter().position(|x| x.name == *m)?).copied().flatten());
        Some((i, f))
    }
}

impl FnChecker<'_> {
    /// The struct or enum `base` names as the `Self` of a constant (not a
    /// generic one named bare).
    pub(super) fn const_owner_type(&mut self, base: &ast::Expr) -> Option<Type> {
        let (is_enum, id) = self.lookup_type_name(base)?;
        let o = if is_enum { Owner::Enum(id) } else { Owner::Struct(id) };
        match self.assoc_self(o, base) {
            Assoc::Type(t) => Some(t),
            _ => None,
        }
    }

    /// The type an expression names through associated types (milestone
    /// I): `T`, `Self`, `Fixed`, `I.Item`, `I.Item.Output`. None when it
    /// doesn't name one (quietly).
    pub(super) fn type_path_expr(&mut self, e: &ast::Expr) -> Option<Type> {
        match &e.kind {
            A::Name(_) => {
                if let Some(t) = self.self_type_expr(e) {
                    return Some(t);
                }
                self.const_owner_type(e)
            }
            A::Field(b, n) => {
                let t = self.type_path_expr(b)?;
                let mut quiet = Diags::default();
                let r = self.g.project_named(&t, &n.name, n.span, &mut quiet);
                if quiet.has_errors() || r.contains_error() {
                    return None;
                }
                // (`project_named` told the editor.)
                Some(r)
            }
            _ => None,
        }
    }

    /// The traits giving `st` an associated constant `name` (milestone
    /// I): a type parameter's bounds; another type's `impl`s of the
    /// traits the file sees. Each with its instance and the constant's
    /// index.
    fn const_cands(&self, st: &Type, name: &str, at: Span) -> Vec<(crate::types::TraitInst, usize)> {
        let d = self.g.defs();
        let mut out: Vec<(crate::types::TraitInst, usize)> = Vec::new();
        let add = |i: crate::types::TraitInst, k: usize, out: &mut Vec<(crate::types::TraitInst, usize)>| {
            let bare = crate::types::TraitInst { bindings: Vec::new(), ..i };
            if !out.iter().any(|(x, _)| *x == bare) {
                out.push((bare, k));
            }
        };
        match st {
            Type::Param(p) => {
                for i in &self.g.params[*p].insts {
                    if let Some(k) = self.g.traits.defs[i.trait_.0].consts.iter().position(|c| c.name == name) {
                        add(i.clone(), k, &mut out);
                    }
                }
            }
            _ => {
                let visible = self.traits_visible(at);
                let Some(h) = crate::types::head_of(st, &d) else { return out };
                for t in visible {
                    let Some(k) = self.g.traits.defs[t.0].consts.iter().position(|c| c.name == name) else { continue };
                    for i in crate::gtraits::impls_of(t, h, &d) {
                        let map = crate::gtraits::impl_map(i, st, &d);
                        let inst = crate::types::TraitInst { trait_: t, args: self.g.traits.impls[i].trait_args.iter().map(|a| crate::types::subst(a, &map, d)).collect(), bindings: Vec::new() };
                        add(inst, k, &mut out);
                    }
                }
            }
        }
        out
    }

    /// `T.NAME` where `T`'s bounds (or `impl`s) give it the constant
    /// `NAME` (milestone I, plan §28.2): `H::AssocConst`, worked out per
    /// instance. None if none gives it one.
    pub(super) fn assoc_const(&mut self, st: &Type, field: &ast::Ident, span: Span) -> Option<hir::Expr> {
        let cands = self.const_cands(st, &field.name, field.span);
        match cands.len() {
            0 => None,
            1 => {
                let (inst, k) = cands.into_iter().next().unwrap();
                Some(self.assoc_const_of(st, &inst, k, field.span, span))
            }
            _ => {
                let shown = self.show(st).to_string();
                let names: Vec<String> = cands.iter().map(|(i, _)| self.g.inst_text(i, st)).collect();
                let forms: Vec<String> = names.iter().map(|n| format!("`<{shown} as {n}>.{}`", field.name)).collect();
                let mut d = Diag::error(field.span, format!("`{shown}.{}` could be {}: say which", field.name, names.iter().map(|n| format!("`{n}`'s")).collect::<Vec<_>>().join(" or "))).help(format!("write {}", forms.join(" or ")));
                for n in &names {
                    d = d.fix(format!("write `<{shown} as {n}>.{}`", field.name), vec![(span, format!("<{shown} as {n}>.{}", field.name))]);
                }
                self.diags.push(d);
                Some(err_expr(span))
            }
        }
    }

    /// The constant `k` of trait instance `inst` for `Self` = `st`.
    fn assoc_const_of(&mut self, st: &Type, inst: &crate::types::TraitInst, k: usize, name_span: Span, span: Span) -> hir::Expr {
        let td = &self.g.traits.defs[inst.trait_.0];
        let c = &td.consts[k];
        let map = crate::gtraits::trait_map(inst, st, &self.g.defs());
        let ty = crate::types::subst(&c.ty, &map, self.g.defs());
        // For the editor: the `impl`'s constant where the type is known,
        // else the trait's.
        if crate::ide::on() {
            let imp = if matches!(st, Type::Param(_)) { None } else { crate::gtraits::impl_for_inst(st, inst, &self.g.defs()).map(|(i, _)| i) };
            crate::ide::assoc(name_span, crate::ide::Def::AssocConst(inst.trait_, k), imp, &ty);
        }
        let mut targs = vec![st.clone()];
        targs.extend(inst.args.iter().cloned());
        hir::Expr { kind: H::AssocConst(inst.trait_, targs, k), ty, span }
    }

    /// `<T as Trait<A>>` and its names (milestone I): the type, the trait
    /// instance (checked: `T` has it), and the type the names before the
    /// last reach through associated types (with the instance the last
    /// one is looked up in: the trait's own when there is one name).
    fn qualified_parts(&mut self, t: &ast::TypeExpr, b: &ast::BoundRef, names: &[ast::Ident], span: Span) -> Option<(Type, crate::types::TraitInst, Type)> {
        let ty = self.resolve_type(t);
        if ty.contains_error() {
            return None;
        }
        let sc = crate::names::Scope { params: &self.tparams.clone(), self_ty: self.self_ty.as_ref(), behind_ptr: false };
        let (inst, _) = self.g.resolve_bound(b, &ty, sc, self.diags)?;
        crate::ide::use_(b.name.span, crate::ide::Def::Trait(inst.trait_));
        let os = self.g.os_module().is_some();
        if let Err(w) = crate::gtraits::satisfies_inst(&ty, &inst, &self.g.defs(), os) {
            let shown = self.show(&ty).to_string();
            let it = self.g.inst_text(&inst, &ty);
            let mut d = Diag::error(span, format!("`{shown}` isn't `{it}`"));
            let text = self.why_text(&w, &ty, inst.trait_);
            if !text.is_empty() {
                d = d.note(None, text);
            }
            self.diags.push(d);
            return None;
        }
        if names.len() == 1 {
            return Some((ty.clone(), inst, ty));
        }
        // The associated types before the last name.
        let first = &names[0];
        let Some((decl, a)) = crate::gtraits::assoc_named(&inst, &first.name, &ty, &self.g.defs()) else {
            self.diags.push(Diag::error(first.span, format!("trait `{}` has no associated type `{}`", self.g.trait_name(inst.trait_), first.name)));
            return None;
        };
        let mut cur = crate::gtraits::project(&ty, &decl, a, self.g.defs()).unwrap_or(Type::Error);
        for n in &names[1..names.len() - 1] {
            if cur.contains_error() {
                return None;
            }
            cur = self.g.project_named(&cur, &n.name, n.span, self.diags);
        }
        if cur.contains_error() {
            return None;
        }
        Some((ty, inst, cur))
    }

    /// `<T as Trait>.A.C.f.g` where the names after the associated types
    /// and the constant `C` are fields (or a method): the expression with
    /// them as field accesses of `<T as Trait>.A.C`. None when every name
    /// is an associated type but the last.
    fn qualified_split(&mut self, t: &ast::TypeExpr, b: &ast::BoundRef, names: &[ast::Ident]) -> Option<ast::Expr> {
        if names.len() < 2 {
            return None;
        }
        // How many names are associated types, quietly.
        let ty = {
            let mut quiet = Diags::default();
            let sc = crate::names::Scope { params: &self.tparams.clone(), self_ty: self.self_ty.as_ref(), behind_ptr: false };
            self.g.resolve_in(t, sc, &mut quiet)
        };
        if ty.contains_error() {
            return None;
        }
        let mut quiet = Diags::default();
        let sc = crate::names::Scope { params: &self.tparams.clone(), self_ty: self.self_ty.as_ref(), behind_ptr: false };
        let (inst, _) = self.g.resolve_bound(b, &ty, sc, &mut quiet)?;
        let mut k = 0;
        let mut cur = ty.clone();
        if let Some((decl, a)) = crate::gtraits::assoc_named(&inst, &names[0].name, &ty, &self.g.defs()) {
            cur = crate::gtraits::project(&ty, &decl, a, self.g.defs()).unwrap_or(Type::Error);
            k = 1;
            while k < names.len() - 1 {
                let mut q = Diags::default();
                let next = self.g.project_named(&cur, &names[k].name, names[k].span, &mut q);
                if q.has_errors() {
                    break;
                }
                cur = next;
                k += 1;
            }
        }
        let _ = cur;
        // names[k] is the constant (or function); the rest are fields.
        if k + 1 >= names.len() {
            return None;
        }
        let head_span = Span { lo: names[0].span.lo, hi: names[k].span.hi };
        let mut e = ast::Expr { kind: A::Qualified(Box::new(t.clone()), Box::new(b.clone()), names[..=k].to_vec()), span: head_span };
        for n in &names[k + 1..] {
            let span = e.span.to(n.span);
            e = ast::Expr { kind: A::Field(Box::new(e), n.clone()), span };
        }
        Some(e)
    }

    /// `<T as Trait>.NAME` as a value (milestone I): an associated constant
    /// or function of the trait for `T`; with more names, a constant of the
    /// type they reach (`<I as Iterator>.Item.ZERO`).
    pub(super) fn qualified_value(&mut self, t: &ast::TypeExpr, b: &ast::BoundRef, names: &[ast::Ident], expected: Option<&Type>, span: Span) -> hir::Expr {
        // `<P as Bounded>.MIN.x`: after the constant, fields.
        if let Some(e) = self.qualified_split(t, b, names) {
            return self.expr(&e, expected);
        }
        let Some((ty, inst, cur)) = self.qualified_parts(t, b, names, span) else { return err_expr(span) };
        let last = names.last().unwrap();
        if names.len() > 1 {
            return match self.assoc_const(&cur, last, span) {
                Some(x) => x,
                None => {
                    self.diags.push(Diag::error(last.span, format!("`{}` has no associated constant `{}` here", self.show(&cur), last.name)));
                    err_expr(span)
                }
            };
        }
        let td = &self.g.traits.defs[inst.trait_.0];
        if let Some(k) = td.consts.iter().position(|c| c.name == last.name) {
            return self.assoc_const_of(&ty, &inst, k, last.span, span);
        }
        let Some(mi) = td.methods.iter().position(|m| m.name == last.name) else {
            let tn = self.g.trait_name(inst.trait_);
            self.diags.push(Diag::error(last.span, format!("trait `{tn}` has no constant or function `{}`", last.name)));
            return err_expr(span);
        };
        let fid = td.methods[mi].func;
        let n = self.g.funcs[fid].generics.len();
        let mut known: Vec<Option<Type>> = vec![None; n];
        known[0] = Some(ty.clone());
        for (i, a) in inst.args.iter().enumerate() {
            known[1 + i] = Some(a.clone());
        }
        crate::ide::use_(last.span, crate::ide::Def::Func(fid));
        let v = self.generic_fn_value_known(fid, known, expected, span);
        if let H::FuncRef(_, ts) = &v.kind
            && let Some(s) = ts.first()
        {
            let s = s.clone();
            self.trait_edges(inst.trait_, Some(mi), &s, span);
        }
        v
    }

    /// `<T as Trait<A>>.f(args)` (milestone I): the trait's function for
    /// `T`, its arguments known.
    pub(super) fn qualified_call(&mut self, t: &ast::TypeExpr, b: &ast::BoundRef, names: &[ast::Ident], args: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        // `<P as Bounded>.MIN.f(...)`: a method of the constant.
        if let Some(callee) = self.qualified_split(t, b, names) {
            let call = ast::Expr { kind: A::Call(Box::new(callee), args.to_vec()), span };
            return self.expr(&call, expected);
        }
        let check_rest = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
            err_expr(span)
        };
        let Some((ty, inst, cur)) = self.qualified_parts(t, b, names, span) else { return check_rest(self) };
        let last = names.last().unwrap();
        if names.len() > 1 {
            return match self.type_trait_call(&cur, last, args, expected, span) {
                Some(x) => x,
                None => {
                    self.diags.push(Diag::error(last.span, format!("`{}` has no function `{}` here", self.show(&cur), last.name)));
                    check_rest(self)
                }
            };
        }
        if self.fn_trait_named(inst.trait_, last) {
            return check_rest(self);
        }
        let td = &self.g.traits.defs[inst.trait_.0];
        let Some(mi) = td.methods.iter().position(|m| m.name == last.name) else {
            let tn = self.g.trait_name(inst.trait_);
            self.diags.push(Diag::error(last.span, format!("trait `{tn}` has no function `{}`", last.name)));
            return check_rest(self);
        };
        let fid = td.methods[mi].func;
        let sig = &self.g.funcs[fid];
        let (params, ret, pnames, n) = (sig.params.clone(), sig.ret.clone(), sig.param_names.clone(), sig.generics.len());
        let mut known: Vec<Option<Type>> = vec![None; n];
        known[0] = Some(ty.clone());
        for (i, a) in inst.args.iter().enumerate() {
            known[1 + i] = Some(a.clone());
        }
        let shown = format!("<{} as {}>.{}", self.show(&ty), self.g.inst_text(&inst, &ty), last.name);
        crate::ide::use_(last.span, crate::ide::Def::Func(self.resolved_fn(inst.trait_, mi, &ty)));
        let Some((targs, vals)) = self.generic_args(fid, &params, &ret, args, known, expected, &format!("`{shown}`"), Some((&shown, &pnames)), span) else {
            return err_expr(span);
        };
        let gens = self.g.funcs[fid].generics.clone();
        let ret = self.subst_all(&ret, &gens, &targs);
        self.call_edges(fid, &targs, span);
        self.trait_edges(inst.trait_, Some(mi), &targs[0], span);
        crate::ide::inst(last.span, &gens, &targs);
        hir::Expr { kind: H::Call(fid, targs, vals, self.take_call()), ty: ret, span }
    }
}

impl FnChecker<'_> {
    /// `call`, `call_mut` or `call_once` named (milestone J, plan §30.4.2):
    /// refused, as Rust's are unstable; the value is called instead.
    #[track_caller]
    pub(super) fn fn_trait_named(&mut self, t: TraitId, name: &ast::Ident) -> bool {
        if self.g.traits.lang.fn_kind(t).is_none() {
            return false;
        }
        self.diags.push(
            Diag::error(name.span, format!("`{}` can't be called by its name: call the value, `f(x)`", name.name))
                .note(None, "closures and function values are called with parentheses; `f(x)` makes the `Fn` trait's call"),
        );
        true
    }
}

impl FnChecker<'_> {
    /// `Type.NAME` naming an inherent constant of the struct or enum
    /// `Type` (milestone I, plan §28.2, ID3): the constant, as its key
    /// (`Type::NAME`) names it; None when it isn't one.
    pub(super) fn inherent_const(&mut self, base: &ast::Expr, field: &ast::Ident, expected: Option<&Type>, span: Span) -> Option<hir::Expr> {
        let (is_enum, tid) = self.lookup_type_name(base)?;
        let tkey = if is_enum { self.g.enums[tid].name.clone() } else { self.g.structs[tid].name.clone() };
        let key = format!("{tkey}::{}", field.name);
        let &k = self.g.global_ids.get(&key)?;
        // The type's name is a use of it (the tools review's T10: renaming
        // the type renames `V` in `V.ZERO`).
        crate::ide::use_(base.span, if is_enum { crate::ide::Def::Enum(tid) } else { crate::ide::Def::Struct(tid) });
        let sig = &self.g.globals[k];
        // Another module's private constant.
        if !sig.decl.public && self.g.mods.at(sig.span.lo) != self.g.mods.at(span.lo) {
            let (tn, at) = (crate::modules::shown_key(&tkey).into_owned(), sig.span);
            self.diags.push(Diag::error(field.span, format!("the constant `{tn}.{}` is private to its module", field.name)).note(Some(at), "it is declared here, without `pub`"));
            return Some(err_expr(span));
        }
        crate::ide::use_(field.span, crate::ide::Def::Global(k));
        let e = ast::Expr { kind: A::Name(key), span };
        let x = self.expr(&e, expected);
        // (Its use is the name's, not the whole `Type.NAME`'s.)
        crate::ide::unuse(span, &crate::ide::Def::Global(k));
        Some(x)
    }
}

impl FnChecker<'_> {
    /// Is `x`, an associated constant's value (named `name`), a constant
    /// expression (milestone I, plan §28.2, ID44): literals, `let`
    /// constants, other associated constants, arithmetic and casts of
    /// klc's numbers, and struct, tuple, array and variant literals of
    /// them; no call (a user operator is one). Reported if not.
    pub(super) fn const_value_ok(&mut self, x: &hir::Expr, name: &str) -> bool {
        let mut bad: Option<(Span, String)> = None;
        crate::own::walk_expr(x, &mut |e| {
            if bad.is_some() {
                return;
            }
            let why = match &e.kind {
                H::Int(_) | H::Float(_) | H::Bool(_) | H::Str(_) | H::Null | H::EmptyGrowable | H::AssocConst(..) | H::LayoutOf(..) => None,
                H::Unary(..) | H::Binary(..) | H::Cast(_) | H::StructLit(_) | H::ArrayLit(_) | H::ArrayRepeat(..) | H::Variant(..) | H::Field(..) => None,
                H::Global(k) if !self.g.globals[*k].mutable => None,
                H::Global(k) => Some(format!("`{}` is a `var`", self.g.globals[*k].name)),
                H::Call(f, ts, _, _) => Some(match crate::types::trait_method_of(*f, &self.g.defs()) {
                    Some((t, _)) => format!("a constant can't call {}'s `{}`: write its value", ts.first().map_or("a type".to_string(), |s| format!("`{}`", self.show(s))), self.g.trait_name(t)),
                    None => format!("a constant can't call `{}`: write its value", crate::names::shown_msg(&self.g.funcs.get(*f).map_or(String::new(), |s| s.key.clone()))),
                }),
                H::FuncRef(..) => None,
                _ => Some("this isn't a constant expression".to_string()),
            };
            if let Some(w) = why {
                bad = Some((e.span, w));
            }
        }, &mut |_| {});
        match bad {
            Some((span, why)) => {
                self.diags.push(Diag::error(span, format!("`{name}` must be a constant: {why}")).note(None, "an associated constant's value is a constant expression, as a top-level `let`'s: literals, constants, arithmetic on klc's numbers, and struct, tuple and array literals of them"));
                false
            }
            None => true,
        }
    }
}

/// Can't be a function, whatever its type (milestone J-b): a literal, an
/// operator's result, an array, tuple, range or struct literal.
fn not_a_function(a: &ast::Expr) -> bool {
    use ast::ExprKind as K;
    matches!(
        a.kind,
        K::Int(_) | K::Float(_) | K::Char(_) | K::Bool(_) | K::Str(_) | K::Null | K::Alloc(..) | K::Layout(..) | K::StructLit { .. } | K::ArrayLit(_) | K::ArrayRepeat(..) | K::Unary(..) | K::Binary(..) | K::Cast(..) | K::Range(..) | K::Tuple(_)
    )
}
