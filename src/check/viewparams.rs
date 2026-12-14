//! Type parameters that admit views (milestone V-a, plan §32.4): worked
//! out from the templates after every body is checked, as J's call-only
//! verdicts are (check/callonly.rs), by a walk over every mention of the
//! parameter and a greatest fixpoint over the items' relations; then the
//! type arguments that were closure-held views (VA2) are checked against
//! them (the obligations, §32.4.2).
//!
//! A parameter `P` *admits views* when every mention of it is in a
//! carrier position (`P`, `*P`, `*const P`, a tuple, `Option` or `Result`
//! holding a carrier, an instance `S<.., X, ..>` with `X` a carrier at a
//! position of `S` that admits views, a closure holding a carrier by value
//! whose signature doesn't mention `P`) or inside a projection (rule 1'),
//! and every value of a carrier type is only bound, assigned, written
//! through a view, given to a callee's admitting parameter, put in a
//! literal, captured, called (an `Fn` call's receiver), returned, read,
//! viewed, matched or dropped (rule 2'). The items judged: a function's
//! own parameters, an `impl`'s (over all its methods and its header), a
//! struct's or enum's (its fields, no `Drop`, and every `impl` for it),
//! and a trait's `Self` and own parameters (over every method's signature
//! and provided body). The mixed rule for the instances (VA28) is checked
//! on the concrete types instead (`mixed_types`, VA29).

use super::callonly::Reason;
use super::*;
use crate::names::TraitFn;
use crate::types::{Head, ParamId, ParamOf, TraitId};

/// The verdicts: parameter → None when it admits views, else the first
/// reason it doesn't.
#[derive(Default, Debug, Clone)]
pub(crate) struct ViewVerdicts {
    pub admits: HashMap<ParamId, Option<Reason>>,
}

/// A closure-held view given as a type argument (milestone V-a): accepted
/// while checking, checked here once the verdicts are known.
#[derive(Clone, Debug)]
pub(crate) struct ViewObligation {
    pub param: ParamId,
    pub arg: Type,
    pub span: Span,
    /// The callee's (or the type's) parameters and the type arguments
    /// given, all of them (`Self`'s at a trait method's call).
    pub gens: Vec<ParamId>,
    pub targs: Vec<Type>,
    pub stmt_lo: Option<u32>,
    /// Also J's obligation (an `Fn`-bounded parameter given a view
    /// closure): J's check reports it unless this one is met.
    pub j: bool,
    /// An implicit trait call's note (fix OP).
    pub implicit: Option<String>,
    /// Milestone E (plan §35.3.4, ED25): a use of a `FromIterator` rule,
    /// for this `Option<V>` or `Result<V, E>`: `V`'s `from_iter` must take
    /// the view instance the rule's function gives it (`param` is
    /// `FromIterator.from_iter`'s `I`).
    pub rule: Option<Type>,
}

/// Whether V-a's type arguments are accepted (milestone V-a's switch,
/// plan §32.17: on once D sees view instances).
const ENABLED: bool = true;

thread_local! {
    /// Work the verdicts out for every program (the unit tests).
    pub(crate) static FORCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How a type mentions the parameter judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum C {
    No,
    /// In a carrier position: allowed where rule 2' allows such a value.
    Car,
    /// Anywhere else: the parameter doesn't admit views.
    Bad,
}

/// An `impl` for a struct or enum template: its parameter at each of the
/// type's positions (the parameters the position's argument mentions).
#[derive(Clone, Debug)]
struct OwnerImpl {
    at: Vec<Vec<ParamId>>,
    /// Its index in `Traits::impls` (None: an inherent `impl`).
    idx: Option<usize>,
}

pub(crate) struct Model<'a> {
    g: &'a Globals,
    funcs: HashMap<usize, &'a hir::Func>,
    inner: HashMap<usize, Vec<usize>>,
    jv: &'a Verdicts,
    /// An `impl`'s parameter → the functions of its `impl`.
    impl_fns: HashMap<ParamId, Vec<usize>>,
    /// A struct (false) or enum (true) template → the `impl`s for it.
    owner_impls: HashMap<(bool, usize), Vec<OwnerImpl>>,
    pub v: ViewVerdicts,
}

fn mentions_in(g: &Globals, t: &Type, p: ParamId) -> bool {
    let mut ps = Vec::new();
    generic::params_of(t, &g.defs(), &mut ps);
    ps.contains(&p)
}

impl<'a> Model<'a> {
    pub fn new(g: &'a Globals, funcs: &'a [(usize, hir::Func)], jv: &'a Verdicts) -> Model<'a> {
        let index: HashMap<usize, &hir::Func> = funcs.iter().map(|(i, f)| (*i, f)).collect();
        let inner = super::callonly::closures_by_root_pub(g, &index);
        let mut impl_fns: HashMap<ParamId, Vec<usize>> = HashMap::new();
        let mut owner_impls: HashMap<(bool, usize), Vec<OwnerImpl>> = HashMap::new();
        let d = g.defs();
        // (The inherent `impl`s by their parameters, in the order first
        // seen, so that a reason naming one of them is the same from run to
        // run: KF6, the SH5b-1 review's MINOR 1.)
        let mut inherent: HashMap<Vec<ParamId>, (bool, usize)> = HashMap::new();
        let mut inherent_order: Vec<Vec<ParamId>> = Vec::new();
        for f in 0..g.funcs.len() {
            let s = &g.funcs[f];
            for &q in &s.generics[..s.impl_generics.min(s.generics.len())] {
                impl_fns.entry(q).or_default().push(f);
            }
            if s.trait_fn.is_none()
                && s.impl_generics > 0
                && let Some(m) = &s.method
            {
                let key = s.generics[..s.impl_generics].to_vec();
                let owner = match m.owner {
                    Owner::Struct(id) => (false, d.structs[id].inst.as_ref().map_or(id, |(tm, _)| *tm)),
                    Owner::Enum(id) => (true, d.enums[id].inst.as_ref().map_or(id, |(tm, _)| *tm)),
                };
                if inherent.insert(key.clone(), owner).is_none() {
                    inherent_order.push(key);
                }
            }
        }
        for ps in inherent_order {
            let owner = inherent[&ps];
            owner_impls.entry(owner).or_default().push(OwnerImpl { at: ps.iter().map(|p| vec![*p]).collect(), idx: None });
        }
        for (idx, im) in g.traits.impls.iter().enumerate() {
            let owner = match im.head {
                Head::Struct(id) => (false, id),
                Head::Enum(id) => (true, id),
                _ => continue,
            };
            for &q in &im.params {
                impl_fns.entry(q).or_default();
            }
            let args = crate::types::generic_parts(&im.ty, &d).map(|(_, _, a)| a).unwrap_or_default();
            let at = args
                .iter()
                .map(|a| {
                    let mut ps = Vec::new();
                    generic::params_of(a, &d, &mut ps);
                    ps
                })
                .collect();
            owner_impls.entry(owner).or_default().push(OwnerImpl { at, idx: Some(idx) });
        }
        Model { g, funcs: index, inner, jv, impl_fns, owner_impls, v: ViewVerdicts::default() }
    }

    fn admits(&self, p: ParamId) -> bool {
        matches!(self.v.admits.get(&p), Some(None))
    }

    fn mentions(&self, t: &Type, p: ParamId) -> bool {
        mentions_in(self.g, t, p)
    }

    fn show(&self, t: &Type) -> String {
        self.g.show(t).to_string()
    }

    /// A struct or enum template and its parameters, for an instance type
    /// (or the template itself).
    fn instance(&self, t: &Type) -> Option<((bool, usize), Vec<Type>)> {
        let d = self.g.defs();
        match t {
            Type::Struct(id) => {
                let s = &d.structs[*id];
                if s.tuple || s.closure.is_some() || s.generic.is_some() {
                    return None;
                }
                match &s.inst {
                    Some((tm, args)) if d.structs[*tm].closure.is_none() => Some(((false, *tm), args.clone())),
                    None if !s.params.is_empty() => Some(((false, *id), s.params.iter().map(|p| Type::Param(*p)).collect())),
                    _ => None,
                }
            }
            Type::Tagged(id) | Type::Enum(id) => {
                let e = &d.enums[*id];
                if e.generic.is_some() {
                    return None;
                }
                match &e.inst {
                    Some((tm, args)) => Some(((true, *tm), args.clone())),
                    None if !e.params.is_empty() => Some(((true, *id), e.params.iter().map(|p| Type::Param(*p)).collect())),
                    None => None,
                }
            }
            _ => None,
        }
    }

    fn owner_params(&self, o: (bool, usize)) -> Vec<ParamId> {
        if o.0 { self.g.enums[o.1].params.clone() } else { self.g.structs[o.1].params.clone() }
    }

    fn is_closure_ty(&self, t: &Type) -> bool {
        crate::types::is_closure(t, &self.g.defs())
    }

    /// How `t` mentions `p` (rule 1', the carrier positions).
    fn class(&self, t: &Type, p: ParamId) -> C {
        if !self.mentions(t, p) {
            return C::No;
        }
        let d = self.g.defs();
        let all = |xs: &[Type]| {
            let mut any = false;
            for x in xs {
                match self.class(x, p) {
                    C::Bad => return C::Bad,
                    C::Car => any = true,
                    C::No => {}
                }
            }
            if any { C::Car } else { C::No }
        };
        match t {
            Type::Param(q) if *q == p => C::Car,
            Type::Ptr(x, View::Mut | View::Const) => {
                if self.class(x, p) == C::Car {
                    C::Car
                } else {
                    C::Bad
                }
            }
            Type::Struct(id) if d.structs[*id].tuple => {
                let fs: Vec<Type> = d.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect();
                all(&fs)
            }
            Type::Tagged(id) if d.enums[*id].generic.is_some() => {
                let args = d.enums[*id].generic.as_ref().unwrap().1.clone();
                all(&args)
            }
            t if self.is_closure_ty(t) => {
                let Some((_, ps, r)) = crate::types::closure_sig(t, &d) else { return C::Bad };
                // A closure whose signature mentions `P` could return a view
                // (VA23).
                if ps.iter().chain(std::iter::once(&r)).any(|x| self.mentions(x, p)) {
                    return C::Bad;
                }
                let Type::Struct(id) = t else { return C::Bad };
                let caps = crate::types::closure_of(*id, &d).map(|(c, _)| c.captures.clone()).unwrap_or_default();
                let mut by_value = false;
                for (k, (_, ft)) in d.structs[*id].fields.iter().enumerate() {
                    if !self.mentions(ft, p) {
                        continue;
                    }
                    let view = caps.get(k).is_some_and(|c| matches!(c.mode, crate::types::CaptureMode::View(_)));
                    match self.class(ft, p) {
                        C::Bad => return C::Bad,
                        // A view of a local of `P`'s: a view closure in the
                        // template already, checked there (D).
                        C::Car if view => {}
                        C::Car => by_value = true,
                        C::No => {}
                    }
                }
                if by_value { C::Car } else { C::No }
            }
            t => match self.instance(t) {
                Some((o, args)) => {
                    let ps = self.owner_params(o);
                    let mut any = false;
                    for (k, a) in args.iter().enumerate() {
                        if !self.mentions(a, p) {
                            continue;
                        }
                        if self.class(a, p) != C::Car || !ps.get(k).is_some_and(|q| self.admits(*q)) {
                            return C::Bad;
                        }
                        any = true;
                    }
                    if any { C::Car } else { C::No }
                }
                None => C::Bad,
            },
        }
    }

    fn param_types(&self, f: usize) -> Vec<Type> {
        match self.funcs.get(&f) {
            Some(x) => x.params.iter().map(|&l| x.locals[l].ty.clone()).collect(),
            None => self.g.funcs.get(f).map(|s| s.params.clone()).unwrap_or_default(),
        }
    }

    fn pname(&self, p: ParamId) -> String {
        self.g.params[p].name.clone()
    }

    /// Rule 1' for `p` in function `f`'s signature: parameter and result
    /// types in carrier positions; bounds and `where`s mention it only in
    /// projections.
    fn rule1(&self, f: usize, p: ParamId) -> Option<Reason> {
        let sig = &self.g.funcs[f];
        let span = self.g.params[p].span;
        let n = self.pname(p);
        for t in self.param_types(f) {
            if self.class(&t, p) == C::Bad {
                return Some((span, format!("its parameter type `{}` holds `{n}` in another type", self.show(&t))));
            }
        }
        if self.class(&sig.ret, p) == C::Bad {
            return Some((span, format!("its result `{}` holds `{n}` in another type", self.show(&sig.ret))));
        }
        for &q in &sig.generics {
            if matches!(self.g.params[q].of, ParamOf::Trait(_)) {
                continue;
            }
            for i in &self.g.params[q].insts {
                if i.args.iter().chain(i.bindings.iter().map(|(_, b)| b)).any(|a| self.mentions(a, p)) {
                    return Some((span, format!("the bound `{}` of `{}` holds `{n}`", self.g.inst_text(i, &Type::Param(q)), self.g.params[q].name)));
                }
            }
        }
        for (t, i) in sig.wheres.iter().chain(&sig.local_assumptions) {
            if self.mentions(t, p) || i.args.iter().chain(i.bindings.iter().map(|(_, b)| b)).any(|a| self.mentions(a, p)) {
                return Some((span, format!("a `where` clause holds `{n}`")));
            }
        }
        for (_, i) in &sig.local_bounds {
            if i.args.iter().chain(i.bindings.iter().map(|(_, b)| b)).any(|a| self.mentions(a, p)) {
                return Some((span, format!("a `where` clause holds `{n}`")));
            }
        }
        None
    }

    /// Rule 2' over function `f`'s body and the closures in it.
    fn rule2(&self, f: usize, p: ParamId) -> Option<Reason> {
        let none = Vec::new();
        let inner = self.inner.get(&f).unwrap_or(&none);
        for &b in std::iter::once(&f).chain(inner) {
            let Some(func) = self.funcs.get(&b) else { continue };
            for l in &func.locals {
                if self.class(&l.ty, p) == C::Bad {
                    return Some((l.span, format!("`{}` is {}, which holds `{}` in another type", l.name, crate::names::a_code(&self.show(&l.ty)), self.pname(p))));
                }
            }
            let mut w = Walk { m: self, p, bad: None };
            w.block(&func.body, true);
            if w.bad.is_some() {
                return w.bad;
            }
        }
        None
    }

    /// The own parameters of function `f`, in order.
    fn own_params(&self, f: usize) -> Vec<ParamId> {
        self.g.funcs[f].generics.iter().copied().filter(|&q| self.g.params[q].of == ParamOf::Func(f)).collect()
    }

    /// Is `f` one of milestone E's rules' functions (`collect_option`,
    /// `collect_result`)?
    fn rule_fn(&self, f: usize) -> bool {
        let l = &self.g.traits.lang;
        [l.collect_option, l.collect_result].contains(&Some(f))
    }

    /// `FromIterator.from_iter`'s declaration and its `I` (milestone E).
    fn from_iter_decl(&self) -> Option<(usize, ParamId)> {
        let t = self.g.traits.lang.from_iterator?;
        let f = self.g.traits.defs[t.0].methods.first()?.func;
        let i = *self.own_params(f).first()?;
        Some((f, i))
    }

    /// May `b`'s `from_iter` be given a view instance (milestone E, plan
    /// §35.3.4, §35.7.1)? None: yes; else why not. A type parameter: the
    /// conjunction over every `from_iter` (V-a's rule, VA10); an `Option` or
    /// `Result`: by the rule, its `V`'s; klc's `[dyn]T` and `String`: yes
    /// (their `for` loops); a type of the program's: its `impl`'s.
    /// `a`: the items' type when known (the trait's argument), which picks
    /// the `impl` of a type with several.
    fn from_iter_why(&self, b: &Type, a: Option<&Type>) -> Option<Reason> {
        let (f, i) = self.from_iter_decl()?;
        let g = self.g;
        let d = g.defs();
        if let Some((v, _)) = rule_parts(b, &d) {
            let inner = a.and_then(|a| crate::gtraits::from_iter_rule(b, Some(a), &d)).map(|(_, x)| x);
            return self.from_iter_why(&v, inner.as_ref());
        }
        match b {
            Type::Dyn(_) | Type::String => None,
            Type::Param(_) => {
                if self.decl_any(f, i) {
                    return None;
                }
                Some(self.conj_why(f, i).unwrap_or((g.params[i].span, "a `from_iter` of the program keeps its iterator".into())))
            }
            _ => {
                let targs: Vec<Type> = a.into_iter().cloned().collect();
                if let Some(qi) = self.override_params(f, i, b, &targs).into_iter().find(|qi| !self.admits(*qi)) {
                    let (sp, w) = self.v.admits.get(&qi).cloned().flatten().unwrap_or((g.params[qi].span, "it keeps it".into()));
                    return Some((sp, format!("`{}`'s `from_iter` keeps its iterator: {w}", self.show(b))));
                }
                None
            }
        }
    }

    /// The first member of `decl_any(f, q)`'s conjunction that doesn't
    /// admit (the `impl`s writing that method: the review's m1, plan
    /// §35.17).
    fn conj_why(&self, f: usize, q: ParamId) -> Option<Reason> {
        let g = self.g;
        if let Some(Some(r)) = self.v.admits.get(&q) {
            return Some(r.clone());
        }
        let Some(TraitFn::Decl(t, mi)) = g.funcs[f].trait_fn.clone() else { return None };
        let k = self.own_params(f).iter().position(|x| *x == q)?;
        for im in g.traits.impls.iter().filter(|im| im.trait_ == t) {
            if let Some(fi) = im.methods.get(mi).copied().flatten()
                && let Some(&qi) = self.own_params(fi).get(k)
                && let Some(Some((sp, w))) = self.v.admits.get(&qi)
            {
                return Some((*sp, format!("`impl {} for {}` writes it: {w}", g.trait_name(t), self.show(&im.ty))));
            }
        }
        None
    }

    /// The verdict of `p` (None: admits), given the others' so far.
    fn judge(&self, p: ParamId) -> Option<Reason> {
        let g = self.g;
        let d = g.defs();
        let n = self.pname(p);
        match g.params[p].of {
            // Milestone E's rules' functions (plan §35.3.4, the
            // verification's m1'): out of the fixpoint, their `I` admits
            // (each use of a rule records `V`'s obligation), `A`, `E`, `V`
            // don't (item and collection types).
            ParamOf::Func(f) if self.rule_fn(f) => {
                if n == "I" {
                    None
                } else {
                    Some((g.params[p].span, format!("`{n}` is an item or collection type of klc's `FromIterator` rule")))
                }
            }
            ParamOf::Func(f) => self.rule1(f, p).or_else(|| self.rule2(f, p)),
            ParamOf::Impl(_) | ParamOf::TraitImpl(_) => {
                for &f in self.impl_fns.get(&p).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if let Some(r) = self.rule1(f, p).or_else(|| self.rule2(f, p)) {
                        return Some(r);
                    }
                }
                let ParamOf::TraitImpl(idx) = g.params[p].of else { return None };
                self.header(idx, p)
            }
            ParamOf::Struct(_) | ParamOf::Enum(_) => {
                let o = match g.params[p].of {
                    ParamOf::Struct(s) => (false, s),
                    ParamOf::Enum(e) => (true, e),
                    _ => unreachable!(),
                };
                if let Some(r) = self.owner_own(o, p) {
                    return Some(r);
                }
                let k = self.owner_params(o).iter().position(|q| *q == p)?;
                for oi in self.owner_impls.get(&o).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if let Some(r) = self.owner_impl(oi, k, None) {
                        return Some(r);
                    }
                }
                let _ = n;
                let _ = d;
                None
            }
            ParamOf::Trait(t) | ParamOf::TraitParam(t) => {
                for m in &g.traits.defs[t.0].methods {
                    if let Some(r) = self.rule1(m.func, p) {
                        return Some(r);
                    }
                    // (`collect`'s body, `B.from_iter(self)`, is judged at
                    // each call instead: milestone E, ED25.)
                    let collect = g.traits.lang.iterator == Some(t) && m.name == "collect";
                    if m.provided
                        && !collect
                        && let Some(r) = self.rule2(m.func, p)
                    {
                        return Some(r);
                    }
                }
                None
            }
            ParamOf::Projection(_) => Some((g.params[p].span, format!("`{n}` is an associated type"))),
        }
    }

    /// A struct's or enum's own part of its parameter's verdict: its
    /// fields, and no `Drop` (VA8).
    fn owner_own(&self, o: (bool, usize), p: ParamId) -> Option<Reason> {
        let g = self.g;
        let n = self.pname(p);
        let span = g.params[p].span;
        let fields: Vec<Type> = if o.0 { g.enums[o.1].variants.iter().flat_map(|v| v.fields.clone()).collect() } else { g.structs[o.1].fields.iter().map(|(_, t)| t.clone()).collect() };
        for t in fields {
            if self.class(&t, p) == C::Bad {
                return Some((span, format!("a field's type `{}` holds `{n}` in another type", self.show(&t))));
            }
        }
        let h = if o.0 { Head::Enum(o.1) } else { Head::Struct(o.1) };
        if let Some(&i) = g.traits.table.get(&(TraitId::Drop, h)) {
            let name = if o.0 { g.enums[o.1].name.clone() } else { g.structs[o.1].name.clone() };
            return Some((g.traits.impls[i].span, format!("`{name}` has a `Drop`, which could call what its `{n}` holds")));
        }
        None
    }

    /// An `impl` for a struct or enum, at position `k`: its parameters
    /// there must admit views. `arg` (a concrete obligation's argument):
    /// an `impl` whose bounds it doesn't meet doesn't count (VA22).
    fn owner_impl(&self, oi: &OwnerImpl, k: usize, arg: Option<&Type>) -> Option<Reason> {
        let g = self.g;
        if let Some(i) = oi.idx
            && g.traits.impls[i].derived
        {
            return None;
        }
        for &q in oi.at.get(k).map(|v| v.as_slice()).unwrap_or(&[]) {
            if let Some(a) = arg
                && !self.may_meet(q, a)
            {
                continue;
            }
            if !self.admits(q) {
                let why = self.v.admits.get(&q).cloned().flatten();
                let what = match oi.idx {
                    Some(i) => format!("`impl {} for {}`", g.trait_name(g.traits.impls[i].trait_), self.show(&g.traits.impls[i].ty)),
                    None => "an `impl` for it".to_string(),
                };
                return Some(match why {
                    Some((sp, w)) => (sp, format!("{what}: {w}")),
                    None => (g.params[q].span, format!("{what} keeps its `{}`", self.pname(q))),
                });
            }
        }
        None
    }

    /// Might `a` meet parameter `q`'s bounds? Only a program's (or the
    /// prelude's) trait other than the `Fn` traits, `Copy` and `Clone`
    /// rules an `impl` out (VA22).
    fn may_meet(&self, q: ParamId, a: &Type) -> bool {
        let g = self.g;
        let d = g.defs();
        for i in &g.params[q].insts {
            if g.traits.lang.fn_kind(i.trait_).is_some() || i.trait_ == TraitId::Copy || i.trait_ == TraitId::Clone {
                continue;
            }
            if crate::gtraits::satisfies_inst(a, i, &d, g.os_module().is_some()).is_err() {
                return false;
            }
        }
        true
    }

    /// A trait `impl`'s header for its parameter `p` (rule 1' and VA7,
    /// VA27): its type, its trait's arguments, its associated types, its
    /// `where`s and its parameters' bounds; the provided methods it
    /// inherits (judged through the trait's `Self` and parameters).
    fn header(&self, idx: usize, p: ParamId) -> Option<Reason> {
        let g = self.g;
        let im = &g.traits.impls[idx];
        // (An `impl` of an unknown trait, after an error: it keeps.)
        let Some(td) = g.traits.defs.get(im.trait_.0) else { return Some((im.span, "an `impl` of an unknown trait".into())) };
        let n = self.pname(p);
        let span = im.span;
        let tn = g.trait_name(im.trait_);
        if self.class(&im.ty, p) == C::Bad {
            return Some((span, format!("`impl {tn} for {}` holds `{n}` in another type", self.show(&im.ty))));
        }
        let inherits = td.methods.iter().enumerate().any(|(mi, m)| m.provided && im.methods.get(mi).is_none_or(|x| x.is_none()));
        if inherits && self.mentions(&im.ty, p) && !self.admits(td.self_param) {
            let why = self.v.admits.get(&td.self_param).cloned().flatten();
            return Some(why.map_or((span, format!("`{tn}`'s provided methods keep their `Self`")), |(sp, w)| (sp, format!("`{tn}`'s `Self`: {w}"))));
        }
        for (j, a) in im.trait_args.iter().enumerate() {
            if !self.mentions(a, p) {
                continue;
            }
            if self.class(a, p) == C::Bad {
                return Some((span, format!("`impl {tn}<..>` holds `{n}` in another type")));
            }
            if let Some(&x) = td.params.get(j)
                && !self.admits(x)
            {
                let why = self.v.admits.get(&x).cloned().flatten();
                return Some(why.map_or((span, format!("`{tn}` keeps its `{}`", self.pname(x))), |(sp, w)| (sp, format!("`{tn}`'s `{}`: {w}", self.pname(x)))));
            }
        }
        for a in &im.assoc {
            if self.mentions(a, p) {
                return Some((span, format!("`{n}` is in an associated type (`{}`): an iterator's items can't be views yet", self.show(a))));
            }
        }
        for (t, i) in &im.wheres {
            if self.mentions(t, p) || i.args.iter().chain(i.bindings.iter().map(|(_, b)| b)).any(|a| self.mentions(a, p)) {
                return Some((span, format!("a `where` clause holds `{n}`")));
            }
        }
        for &q in &im.params {
            for i in &g.params[q].insts {
                if i.args.iter().chain(i.bindings.iter().map(|(_, b)| b)).any(|a| self.mentions(a, p)) {
                    return Some((span, format!("the bound `{}` of `{}` holds `{n}`", g.inst_text(i, &Type::Param(q)), g.params[q].name)));
                }
            }
        }
        None
    }

    /// The verdict of a trait method's own parameter `q` (of the
    /// declaration `f`) through a type parameter: its provided body's and
    /// every `impl`'s that writes it (VA10).
    fn decl_any(&self, f: usize, q: ParamId) -> bool {
        if !self.admits(q) {
            return false;
        }
        let g = self.g;
        let Some(TraitFn::Decl(t, mi)) = g.funcs[f].trait_fn.clone() else { return true };
        let k = self.own_params(f).iter().position(|x| *x == q);
        let Some(k) = k else { return true };
        for im in g.traits.impls.iter().filter(|im| im.trait_ == t) {
            match im.methods.get(mi).copied().flatten() {
                Some(fi) => {
                    if let Some(&qi) = self.own_params(fi).get(k)
                        && !self.admits(qi)
                    {
                        return false;
                    }
                }
                // klc's own (`Sum` and `Product` of the number types call
                // `sum_of`/`product_of`, judged as functions).
                None if !g.traits.defs[t.0].methods[mi].provided => {
                    if let Some(h) = self.builtin_body(t) {
                        for qq in self.own_params(h) {
                            if !self.admits(qq) {
                                return false;
                            }
                        }
                    }
                }
                None => {}
            }
        }
        true
    }

    /// The own parameter, matching `q` of the trait method declared by `f`,
    /// of the `impl` for `self_t`'s head that writes the method (None if
    /// none does).
    ///
    /// Every such `impl` whose trait arguments may be `targs` (all of them
    /// when `targs` is empty, unknown): a type with several `impl`s of a
    /// generic trait (`FromIterator<i32>` and `FromIterator<i64>`) is judged
    /// by the one the call reaches, or by them all (the E verification's
    /// MAJOR 1: the first in the source was taken, also on main).
    fn override_params(&self, f: usize, q: ParamId, self_t: &Type, targs: &[Type]) -> Vec<ParamId> {
        let g = self.g;
        let d = g.defs();
        let Some(TraitFn::Decl(t, mi)) = g.funcs[f].trait_fn.clone() else { return Vec::new() };
        let Some(h) = crate::types::head_of(self_t, &d) else { return Vec::new() };
        let Some(k) = self.own_params(f).iter().position(|x| *x == q) else { return Vec::new() };
        let fits = |im: &crate::types::ImplDef| {
            if targs.is_empty() || im.trait_args.len() != targs.len() {
                return true;
            }
            let map = crate::gtraits::impl_map(g.traits.impls.iter().position(|x| std::ptr::eq(x, im)).unwrap_or(0), self_t, &d);
            im.trait_args.iter().zip(targs).all(|(a, b)| {
                let a = crate::types::subst(a, &map, d);
                a == *b || crate::types::has_param(&a, &d) || crate::types::has_param(b, &d)
            })
        };
        g.traits.impls.iter().filter(|im| im.trait_ == t && im.head == h && fits(im)).filter_map(|im| im.methods.get(mi).copied().flatten()).filter_map(|fi| self.own_params(fi).get(k).copied()).collect()
    }

    /// The library function a built-in `impl` of trait `t` calls (`Sum`:
    /// `sum_of`; `Product`: `product_of`).
    fn builtin_body(&self, t: TraitId) -> Option<usize> {
        let g = self.g;
        let name = g.trait_name(t);
        let want = match name.rsplit('.').next()? {
            "Sum" => "sum_of",
            "Product" => "product_of",
            _ => return None,
        };
        (0..g.funcs.len()).find(|&f| g.funcs[f].key.ends_with(&format!("iter.{want}")) || g.funcs[f].key == format!("$iter.{want}"))
    }

    /// `Self` of trait `t` through a type parameter: its declaration's
    /// verdict and every `impl` for an `Option`, `Result` or tuple (VA21).
    fn self_any(&self, t: TraitId) -> bool {
        let g = self.g;
        if !self.admits(g.traits.defs[t.0].self_param) {
            return false;
        }
        g.traits.impls.iter().filter(|im| im.trait_ == t && matches!(im.head, Head::Option | Head::Result | Head::Tuple(_))).all(|im| im.derived || im.params.iter().all(|q| self.admits(*q)))
    }

    /// Trait `t`'s own parameter `x` (its `j`th) through a type parameter:
    /// its declaration's verdict and every `impl`'s parameters named in
    /// that argument (VA27).
    fn tparam_any(&self, t: TraitId, x: ParamId) -> bool {
        let g = self.g;
        if !self.admits(x) {
            return false;
        }
        let Some(j) = g.traits.defs[t.0].params.iter().position(|q| *q == x) else { return true };
        let d = g.defs();
        g.traits.impls.iter().filter(|im| im.trait_ == t).all(|im| {
            let mut ps = Vec::new();
            if let Some(a) = im.trait_args.get(j) {
                generic::params_of(a, &d, &mut ps);
            }
            im.derived || ps.iter().all(|q| self.admits(*q))
        })
    }

    /// May callee `f`'s parameter `q` be given a carrier, with the type
    /// arguments `ts` (rule 2' (b))? Through a type parameter, a trait
    /// method's verdicts are the conjunctions (VA10, VA21, VA22, VA27).
    fn callee_admits(&self, f: usize, q: ParamId, ts: &[Type]) -> bool {
        let g = self.g;
        if self.jv.is_call_only(f, q) {
            return true;
        }
        let d = g.defs();
        let through_param = ts.first().is_some_and(|t| crate::types::has_param(t, &d));
        match g.params[q].of {
            // (`B.from_iter(it)`: by `B`, milestone E.)
            ParamOf::Func(ff) if self.from_iter_decl().is_some_and(|(f, i)| f == ff && i == q) => ts.first().is_none_or(|b| self.from_iter_why(b, ts.get(1)).is_none()),
            ParamOf::Func(ff) if matches!(g.funcs[ff].trait_fn, Some(TraitFn::Decl(..))) => {
                if through_param {
                    self.decl_any(ff, q)
                } else {
                    self.admits(q)
                }
            }
            ParamOf::Trait(t) => {
                let head_known = ts.first().is_some_and(|s| self.instance(s).is_some());
                if head_known { self.admits(q) } else { self.self_any(t) }
            }
            ParamOf::TraitParam(t) => self.tparam_any(t, q),
            ParamOf::Projection(_) => false,
            _ => self.admits(q),
        }
    }

    /// The greatest fixpoint over every parameter of the program (VA1).
    pub fn run(&mut self) {
        let g = self.g;
        let mut cands: Vec<ParamId> = Vec::new();
        for p in 0..g.params.len() {
            if g.params[p].copy_of.is_some() {
                continue;
            }
            match g.params[p].of {
                ParamOf::Projection(_) => continue,
                ParamOf::Struct(s) if g.structs[s].inst.is_some() => continue,
                ParamOf::Enum(e) if g.enums[e].inst.is_some() => continue,
                _ => {}
            }
            cands.push(p);
        }
        for &p in &cands {
            self.v.admits.insert(p, None);
        }
        loop {
            let mut changed = false;
            for &p in &cands {
                if !self.admits(p) {
                    continue;
                }
                if let Some(r) = self.judge(p) {
                    self.v.admits.insert(p, Some(r));
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Is the obligation `o` met?
    fn met(&self, o: &ViewObligation) -> bool {
        let g = self.g;
        let d = g.defs();
        let q = o.param;
        // Milestone E (plan §35.3.4): a rule's use, and a view instance
        // given to `B.from_iter` (`collect`'s body at its call), by `B`.
        if let Some(r) = &o.rule {
            return self.from_iter_why(r, o.targs.first()).is_none();
        }
        if self.from_iter_decl().is_some_and(|(_, i)| i == q) {
            return o.targs.first().is_none_or(|b| self.from_iter_why(b, o.targs.get(1)).is_none());
        }
        let k = o.gens.iter().position(|x| *x == q);
        let self_t = o.gens.first().and_then(|s| matches!(g.params[*s].of, ParamOf::Trait(_)).then(|| o.targs.first()).flatten());
        match g.params[q].of {
            ParamOf::Func(ff) => {
                if self.jv.is_call_only(ff, q) && crate::types::is_closure(&o.arg, &d) {
                    return true;
                }
                if matches!(g.funcs[ff].trait_fn, Some(TraitFn::Decl(..))) && self_t.is_some_and(|s| crate::types::has_param(s, &d)) {
                    return self.decl_any(ff, q);
                }
                // At a known head, the `impl` that overrides the method, if
                // one does (VA22).
                if let Some(s) = self_t {
                    let qis = self.override_params(ff, q, s, &self.trait_args_of_decl(ff, o));
                    if !qis.is_empty() {
                        return self.admits(q) && qis.iter().all(|qi| self.admits(*qi));
                    }
                }
                self.admits(q)
            }
            ParamOf::Trait(t) => {
                if self.instance(&o.arg).is_some() {
                    self.admits(q)
                } else if let Some(r) = self.head_impl(t, &o.arg, &self.trait_args_of(t, o)) {
                    self.admits(q) && r.is_none()
                } else {
                    self.self_any(t)
                }
            }
            ParamOf::TraitParam(t) => self.tparam_any(t, q),
            ParamOf::Impl(_) | ParamOf::TraitImpl(_) => self.admits(q),
            ParamOf::Struct(_) | ParamOf::Enum(_) => {
                let o2 = match g.params[q].of {
                    ParamOf::Struct(s) => (false, s),
                    ParamOf::Enum(e) => (true, e),
                    _ => unreachable!(),
                };
                let Some(k) = k.or_else(|| self.owner_params(o2).iter().position(|x| *x == q)) else { return false };
                self.owner_own(o2, q).is_none() && self.owner_impls.get(&o2).map(|v| v.as_slice()).unwrap_or(&[]).iter().all(|oi| self.owner_impl(oi, k, Some(&o.arg)).is_none())
            }
            ParamOf::Projection(_) => false,
        }
    }

    /// The `impl` of trait `t` for the `Option`, `Result` or tuple `arg`
    /// (a concrete `Self`, VA22): Some(None) when each of its parameters
    /// given a closure-held view admits views, Some(Some(reason)) when one
    /// doesn't; None when there is no such `impl`.
    /// The trait `t`'s arguments at obligation `o`'s call (empty if not
    /// known).
    /// The trait arguments at obligation `o`'s call of the trait method
    /// declared by `f` (empty if not a generic trait's or not known).
    fn trait_args_of_decl(&self, f: usize, o: &ViewObligation) -> Vec<Type> {
        match self.g.funcs[f].trait_fn.clone() {
            Some(TraitFn::Decl(t, _)) => self.trait_args_of(t, o),
            _ => Vec::new(),
        }
    }

    fn trait_args_of(&self, t: TraitId, o: &ViewObligation) -> Vec<Type> {
        let g = self.g;
        g.traits.defs[t.0].params.iter().filter_map(|x| o.gens.iter().position(|q| q == x).and_then(|k| o.targs.get(k).cloned())).collect()
    }

    fn head_impl(&self, t: TraitId, arg: &Type, targs: &[Type]) -> Option<Option<Reason>> {
        let g = self.g;
        let d = g.defs();
        let h = crate::types::head_of(arg, &d)?;
        if !matches!(h, Head::Option | Head::Result | Head::Tuple(_)) {
            return None;
        }
        // (Every `impl` of the trait for the head: a generic trait may have
        // several, `Add<L>` and `Add<N>`; each must do.)
        // (Only those whose trait arguments may be the call's: the built
        // core review's NIT 2, `AddAssign<L>` and `AddAssign<M>`.)
        let d = g.defs();
        let fits = |im: &crate::types::ImplDef| targs.is_empty() || (im.trait_args.len() == targs.len() && im.trait_args.iter().zip(targs).all(|(a, b)| a == b || crate::types::has_param(a, &d)));
        let cands: Vec<&crate::types::ImplDef> = g.traits.impls.iter().filter(|im| im.trait_ == t && im.head == h && fits(im)).collect();
        if cands.is_empty() {
            return None;
        }
        for im in cands {
            if let Some(r) = self.one_head_impl(im, arg) {
                return Some(Some(r));
            }
        }
        Some(None)
    }

    fn one_head_impl(&self, im: &crate::types::ImplDef, arg: &Type) -> Option<Reason> {
        let g = self.g;
        let d = g.defs();
        let mut binds: Vec<(ParamId, Type)> = Vec::new();
        fn unify(a: &Type, b: &Type, d: &crate::types::Defs, out: &mut Vec<(ParamId, Type)>) {
            match (a, b) {
                (Type::Param(p), t) => out.push((*p, t.clone())),
                (Type::Struct(x), Type::Struct(y)) if d.structs[*x].tuple && d.structs[*y].tuple => {
                    for ((_, fa), (_, fb)) in d.structs[*x].fields.iter().zip(&d.structs[*y].fields) {
                        unify(fa, fb, d, out);
                    }
                }
                (Type::Tagged(x), Type::Tagged(y)) => {
                    if let (Some((_, aa)), Some((_, bb))) = (&d.enums[*x].generic, &d.enums[*y].generic) {
                        for (fa, fb) in aa.iter().zip(bb) {
                            unify(fa, fb, d, out);
                        }
                    }
                }
                _ => {}
            }
        }
        unify(&im.ty, arg, &d, &mut binds);
        if im.derived {
            return None;
        }
        for (p, t) in binds {
            if crate::types::closure_held(&t, &d) && !self.admits(p) {
                return Some(self.v.admits.get(&p).cloned().flatten().unwrap_or((g.params[p].span, format!("it keeps its `{}`", self.pname(p)))));
            }
        }
        None
    }

    /// Why obligation `o` isn't met (the first reason found).
    fn why(&self, o: &ViewObligation) -> Option<Reason> {
        let g = self.g;
        let q = o.param;
        if let Some(r) = &o.rule {
            return self.from_iter_why(r, o.targs.first());
        }
        if self.from_iter_decl().is_some_and(|(_, i)| i == q)
            && let Some(b) = o.targs.first()
        {
            return self.from_iter_why(b, o.targs.get(1));
        }
        if let ParamOf::Trait(t) = g.params[q].of
            && self.instance(&o.arg).is_none()
            && let Some(Some(r)) = self.head_impl(t, &o.arg, &self.trait_args_of(t, o))
        {
            return Some(r);
        }
        if let ParamOf::Struct(_) | ParamOf::Enum(_) = g.params[q].of {
            let o2 = match g.params[q].of {
                ParamOf::Struct(s) => (false, s),
                ParamOf::Enum(e) => (true, e),
                _ => unreachable!(),
            };
            if let Some(r) = self.owner_own(o2, q) {
                return Some(r);
            }
            let k = self.owner_params(o2).iter().position(|x| *x == q)?;
            for oi in self.owner_impls.get(&o2).map(|v| v.as_slice()).unwrap_or(&[]) {
                if let Some(r) = self.owner_impl(oi, k, Some(&o.arg)) {
                    return Some(r);
                }
            }
            return None;
        }
        if let Some(Some(r)) = self.v.admits.get(&q) {
            return Some(r.clone());
        }
        let self_t = o.gens.first().and_then(|s| matches!(g.params[*s].of, ParamOf::Trait(_)).then(|| o.targs.first()).flatten());
        if let ParamOf::Func(ff) = g.params[q].of
            && let Some(qi) = self_t.and_then(|s| self.override_params(ff, q, s, &self.trait_args_of_decl(ff, o)).into_iter().find(|qi| !self.admits(*qi)))
            && let Some(Some((sp, w))) = self.v.admits.get(&qi)
        {
            return Some((*sp, format!("the `impl` for `{}` writes it: {w}", self.show(self_t.unwrap()))));
        }
        // A conjunction's member: the first that doesn't admit, among the
        // members the conjunction tests (the review's m1, plan §35.17).
        match g.params[q].of {
            ParamOf::Func(ff) => self.conj_why(ff, q),
            ParamOf::Trait(t) => g.traits.impls.iter().filter(|im| im.trait_ == t && matches!(im.head, Head::Option | Head::Result | Head::Tuple(_)) && !im.derived).find_map(|im| {
                im.params.iter().find_map(|p| self.v.admits.get(p).cloned().flatten().map(|(sp, w)| (sp, format!("`impl {} for {}`: {w}", g.trait_name(t), self.show(&im.ty)))))
            }),
            ParamOf::TraitParam(t) => {
                let j = g.traits.defs[t.0].params.iter().position(|x| *x == q)?;
                let d = g.defs();
                g.traits.impls.iter().filter(|im| im.trait_ == t && !im.derived).find_map(|im| {
                    let mut ps = Vec::new();
                    if let Some(a) = im.trait_args.get(j) {
                        generic::params_of(a, &d, &mut ps);
                    }
                    ps.iter().find_map(|p| self.v.admits.get(p).cloned().flatten().map(|(sp, w)| (sp, format!("`impl {} for {}`: {w}", g.trait_name(t), self.show(&im.ty)))))
                })
            }
            _ => None,
        }
    }

    /// Who the parameter `q` belongs to, for the message.
    fn owner_text(&self, q: ParamId) -> String {
        let g = self.g;
        match g.params[q].of {
            ParamOf::Func(f) => format!("`{}`", crate::names::shown_msg(&g.funcs[f].key)),
            ParamOf::Struct(s) => format!("`{}`", crate::jlib::shown_j(&g.structs[s].name)),
            ParamOf::Enum(e) => format!("`{}`", crate::jlib::shown_j(&g.enums[e].name)),
            ParamOf::Trait(t) | ParamOf::TraitParam(t) => format!("`{}`", g.trait_name(t)),
            ParamOf::TraitImpl(i) => format!("`impl {} for {}`", g.trait_name(g.traits.impls[i].trait_), self.show(&g.traits.impls[i].ty)),
            ParamOf::Impl(_) => match self.impl_fns.get(&q).and_then(|fs| fs.first()) {
                Some(&f) => match g.impl_self(f) {
                    Some(t) => format!("`impl {}`", self.show(&t)),
                    None => "the `impl`".to_string(),
                },
                None => "the `impl`".to_string(),
            },
            ParamOf::Projection(_) => "the associated type".to_string(),
        }
    }
}

/// The walk over one body for one parameter (rule 2'): the first value
/// of a carrier type used where it can't be.
struct Walk<'m, 'a> {
    m: &'m Model<'a>,
    p: ParamId,
    bad: Option<Reason>,
}

impl Walk<'_, '_> {
    fn fail(&mut self, span: Span, what: String) {
        if self.bad.is_none() {
            self.bad = Some((span, what));
        }
    }

    fn block(&mut self, b: &hir::Block, tail_ok: bool) {
        for s in &b.stmts {
            self.stmt(s);
        }
        if let Some(t) = &b.tail {
            self.expr(t, tail_ok);
        }
    }

    fn stmt(&mut self, s: &hir::Stmt) {
        match s {
            hir::Stmt::Let(_, x) => self.expr(x, true),
            // Discarded (h).
            hir::Stmt::Expr(x) => self.expr(x, true),
            // Bound or written through a view (a), VA19.
            hir::Stmt::Assign(p, x, _) => {
                self.expr(p, true);
                self.expr(x, true);
            }
            hir::Stmt::CompoundAssign(_, p, x) => {
                self.expr(p, false);
                self.expr(x, false);
            }
            hir::Stmt::Defer(s) => self.stmt(s),
        }
    }

    fn expr(&mut self, e: &hir::Expr, ok: bool) {
        if self.bad.is_some() {
            return;
        }
        let m = self.m;
        let p = self.p;
        let n = m.pname(p);
        match m.class(&e.ty, p) {
            C::Bad => return self.fail(e.span, format!("`{}` holds `{n}` in another type", m.show(&e.ty))),
            C::Car if !ok => return self.fail(e.span, format!("a value of type `{}` used other than by a `let`, a call that only moves it, a literal, a closure, a view or a return", m.show(&e.ty))),
            _ => {}
        }
        match &e.kind {
            H::LayoutOf(_, t, _) if m.mentions(t, p) => self.fail(e.span, format!("`size_of`/`align_of` of a type holding `{n}`")),
            H::AssocConst(_, ts, _) | H::FuncRef(_, ts) if ts.iter().any(|t| m.mentions(t, p)) => self.fail(e.span, format!("a function value or constant of `{n}`")),
            H::Call(f, ts, args, _) => self.call(*f, ts, args, e.span),
            // Milestone Y (plan §36.4.3): `box e` or a trait object made of
            // a value of a type naming the parameter keeps it.
            H::BoxNew(x) | H::Unsize(x) if m.mentions(&x.ty, p) => self.fail(e.span, format!("a `box` or a trait object of a value of `{n}`")),
            H::StructLit(fs) => {
                for (_, x) in fs {
                    self.expr(x, true);
                }
            }
            H::Variant(_, _, xs) => {
                for x in xs {
                    self.expr(x, true);
                }
            }
            H::AddrOf(x) | H::Deref(x) | H::Field(x, _) => self.expr(x, true),
            H::Temp(x, _) | H::MoveOut(x) => self.expr(x, ok),
            H::Block(b) => self.block(b, ok),
            H::If(c, t, els) => {
                self.expr(c, false);
                self.block(t, ok);
                if let Some(x) = els {
                    self.expr(x, ok);
                }
            }
            H::Match(s, arms) => {
                self.expr(s, true);
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.expr(g, false);
                    }
                    self.expr(&a.body, ok);
                }
            }
            H::Return(x, _) => {
                if let Some(x) = x {
                    self.expr(x, true);
                }
            }
            H::Break(_, x, _) => {
                if let Some(x) = x {
                    self.expr(x, true);
                }
            }
            H::Drop(x) => self.expr(x, true),
            // (Named, the built tools review's NIT 5.)
            // `take` of an `Option` leaves `None`, its empty value, and moves
            // the value out (the built verification's NIT 1): as a read.
            H::Take(x) if matches!(&x.ty, Type::Ptr(o, View::Mut) if matches!(&**o, Type::Tagged(id) if matches!(m.g.enums[*id].generic, Some((crate::types::Builtin::Option, _))))) => self.expr(x, true),
            H::Take(x) if m.mentions(&x.ty, p) => self.fail(e.span, format!("`take` of a `{}`: it leaves a zero value of `{n}` behind", m.show(&x.ty))),
            H::Swap(a, b) => {
                self.expr(a, true);
                self.expr(b, true);
            }
            _ => self.children(e),
        }
    }

    /// Every child, where no carrier value is allowed.
    fn children(&mut self, e: &hir::Expr) {
        let mut kids: Vec<&hir::Expr> = Vec::new();
        let mut blocks: Vec<&hir::Block> = Vec::new();
        match &e.kind {
            H::IrqRestore(x) | H::WaitShared(x) | H::WaitPoll(x) | H::Free(x) | H::Forget(x) | H::Take(x) | H::Clone(x) | H::Retype(x) | H::Panic(x) | H::Unary(_, x) | H::Cast(x) | H::ArrayRepeat(x, _) | H::RegWrite(_, x) | H::RegCompound(_, _, x) | H::Len(x) | H::Cap(x) | H::BoxNew(x) | H::Unsize(x) => kids.push(x),
            H::Alloc(x) => kids.extend(x.iter().map(|b| &**b)),
            H::DynCall(_, _, xs, _) => kids.extend(xs),
            H::Cmp(_, a, b) | H::Binary(_, a, b) | H::Index(a, b) | H::Equal(_, a, b) | H::Order(_, a, b) => {
                kids.push(a);
                kids.push(b);
            }
            H::Atomic(_, p, xs, _) => {
                kids.push(p);
                kids.extend(xs);
            }
            H::Append(p, xs) => {
                kids.push(p);
                kids.extend(xs);
            }
            H::Reserve(p, n) => {
                kids.push(p);
                kids.push(n);
            }
            H::ArrayLit(xs) | H::Print(xs, _) | H::FloatOp(_, xs) => kids.extend(xs),
            H::CallIndirect(c, xs) => {
                kids.push(c);
                kids.extend(xs);
            }
            H::RegWait(w) => {
                kids.extend(w.old.iter());
                if let Some((t, _, b)) = &w.within {
                    kids.push(t);
                    blocks.push(b);
                }
            }
            H::Slice(b, lo, hi, _) => {
                kids.push(b);
                kids.extend(lo.iter().map(|x| &**x));
                kids.extend(hi.iter().map(|x| &**x));
            }
            H::While(c, b) => {
                kids.push(c);
                blocks.push(b);
            }
            H::Loop(b) => blocks.push(b),
            H::ForRange(_, lo, hi, _, b) => {
                kids.push(lo);
                kids.push(hi);
                blocks.push(b);
            }
            H::ForEach(_, s, b) | H::ForEachRef(_, s, b, _) => {
                kids.push(s);
                blocks.push(b);
            }
            _ => {}
        }
        for k in kids {
            self.expr(k, false);
        }
        for b in blocks {
            self.block(b, false);
        }
    }

    fn call(&mut self, f: usize, ts: &[Type], args: &[hir::Expr], span: Span) {
        let m = self.m;
        let p = self.p;
        let n = m.pname(p);
        let g = m.g;
        // The `Fn` traits' call (e): the receiver may be a carrier, never
        // its other arguments.
        let fn_trait = matches!(g.funcs.get(f).and_then(|s| s.trait_fn.clone()), Some(TraitFn::Decl(t, _)) if g.traits.lang.fn_kind(t).is_some());
        if fn_trait {
            if ts.get(1).is_some_and(|a| m.mentions(a, p)) {
                return self.fail(span, format!("a call whose arguments hold `{n}`"));
            }
            for (i, a) in args.iter().enumerate() {
                self.expr(a, i == 0);
            }
            return;
        }
        // A closure's body called: the closure is its receiver.
        if f >= g.funcs.len() {
            for (i, a) in args.iter().enumerate() {
                self.expr(a, i == 0);
            }
            return;
        }
        let gens = g.funcs[f].generics.clone();
        let name = crate::names::shown_msg(&g.funcs[f].key);
        for (q, t) in gens.iter().zip(ts) {
            if !m.mentions(t, p) {
                continue;
            }
            if m.class(t, p) != C::Car {
                return self.fail(span, format!("gives `{}` to `{name}`, which holds `{n}` in another type", m.show(t)));
            }
            if !m.callee_admits(f, *q, ts) {
                return self.fail(span, format!("gives `{n}` to `{name}`, which keeps its `{}`", g.params[*q].name));
            }
        }
        // `it.collect()` is judged as its body there, `B.from_iter(it)`
        // (milestone E, ED25).
        if g.traits.lang.iterator.is_some_and(|it| matches!(g.funcs[f].trait_fn, Some(TraitFn::Decl(t, mi)) if t == it && g.traits.defs[t.0].methods[mi].name == "collect"))
            && ts.first().is_some_and(|s| m.mentions(s, p))
            && let Some(b) = ts.get(1)
            && let Some((sp, w)) = m.from_iter_why(b, None)
        {
            let _ = sp;
            return self.fail(span, format!("collects `{n}` into `{}`: {w}", m.show(b)));
        }
        for a in args {
            self.expr(a, true);
        }
    }
}

impl FnChecker<'_> {
    /// May the type argument `t` for parameter `p` (of the parameters
    /// `gens`, given `targs`) be accepted for now, pending V-a's verdicts?
    /// A closure-held view (VA2), not for a function value.
    pub(super) fn view_pending(&self, p: ParamId, t: &Type, gens: &[ParamId], targs: &[Type], span: Span) -> bool {
        if !ENABLED || self.fn_value_targs || matches!(self.g.params[p].of, ParamOf::Projection(_)) {
            return false;
        }
        let d = self.g.defs();
        if !crate::types::closure_held(t, &d) {
            return false;
        }
        // (An implicit call's: all the call's type arguments.)
        let (gens, targs) = match &self.implicit_targs {
            Some((g, t)) => (g.clone(), t.clone()),
            None => (gens.to_vec(), targs.to_vec()),
        };
        self.g.view_obligations.borrow_mut().push(ViewObligation { param: p, arg: t.clone(), span, gens, targs, stmt_lo: self.stmt_los.last().copied().flatten(), j: false, implicit: self.implicit_note.clone(), rule: None });
        true
    }

    /// J's obligation just recorded for `p`: V-a's too, if `t` is
    /// closure-held, met if `p` isn't call-only but admits views (VA1).
    pub(super) fn view_pending_j(&self, p: ParamId, t: &Type, gens: &[ParamId], targs: &[Type], span: Span) {
        let d = self.g.defs();
        if !ENABLED || self.fn_value_targs || !crate::types::closure_held(t, &d) {
            return;
        }
        self.g.view_obligations.borrow_mut().push(ViewObligation { param: p, arg: t.clone(), span, gens: gens.to_vec(), targs: targs.to_vec(), stmt_lo: self.stmt_los.last().copied().flatten(), j: true, implicit: self.implicit_note.clone(), rule: None });
    }
}

impl FnChecker<'_> {
    /// A use of one of milestone E's `FromIterator` rules, for `h` (an
    /// `Option<V>` or `Result<V, E>`), at `span` (plan §35.3.4, ED25): the
    /// rule's function gives `V`'s `from_iter` a view instance, so `V`'s
    /// must take one. klc's own `[dyn]T` and `String` do (their verdicts
    /// are fixed), so only another `V` records the obligation.
    pub(super) fn rule_obligation(&self, h: &(Type, Type), span: Span) {
        if self.rule_template {
            return;
        }
        rule_use(self.g, h, span, self.stmt_los.last().copied().flatten());
    }

    /// `it.collect()` into `b`, `it` of type `recv` (milestone E, ED25):
    /// judged as its body there, `B.from_iter(it)`, when `it` is a view
    /// instance.
    pub(super) fn collect_obligation(&self, recv: &Type, b: &Type, item: Option<Type>, span: Span) {
        let d = self.g.defs();
        if !ENABLED || self.rule_template || !crate::types::closure_held(recv, &d) {
            return;
        }
        let mut v = b.clone();
        while let Some((x, _)) = rule_parts(&v, &d) {
            v = x;
        }
        if matches!(v, Type::Dyn(_) | Type::String) {
            return;
        }
        let Some(t) = self.g.traits.lang.from_iterator else { return };
        let Some(f) = self.g.traits.defs[t.0].methods.first().map(|m| m.func) else { return };
        let gens = self.g.funcs[f].generics.clone();
        let Some(&i) = gens.last() else { return };
        self.g.view_obligations.borrow_mut().push(ViewObligation { param: i, arg: recv.clone(), span, gens, targs: std::iter::once(b.clone()).chain(item).collect(), stmt_lo: self.stmt_los.last().copied().flatten(), j: false, implicit: None, rule: None });
    }
}

/// Does the program write an `impl FromIterator` of its own (milestone E)?
fn program_from_iter(g: &Globals) -> bool {
    let Some(t) = g.traits.lang.from_iterator else { return false };
    g.traits.impls.iter().any(|im| im.trait_ == t && !g.mods.list[g.mods.at(im.span.lo)].builtin)
}

/// Why an instance of `collect_option`/`collect_result` at `V` = `v` would
/// give a view instance to a `from_iter` that keeps its iterator (milestone
/// E, the built review's MAJOR 1): checked by monomorphization at every
/// instance, whatever route made it, so invariant 4 holds by construction.
/// `v` has no type parameter. None: it may.
pub(crate) fn rule_instance_why(prog: &crate::hir::Program, v: &Type, a: &Type) -> Option<String> {
    let d = prog.defs();
    let (mut v, mut a) = (v.clone(), a.clone());
    while let Some((x, y)) = crate::gtraits::from_iter_rule(&v, Some(&a), &d) {
        v = x;
        a = y;
    }
    if matches!(v, Type::Dyn(_) | Type::String) {
        return None;
    }
    let t = prog.traits.lang.from_iterator?;
    let mi = 0;
    // (The `impl` of the instance's `A`: a type may have several, the E
    // verification's MAJOR 1.)
    let inst = crate::types::TraitInst { trait_: t, args: vec![a], bindings: Vec::new() };
    let (i, _) = crate::gtraits::impl_for_inst(&v, &inst, &d)?;
    let fi = prog.traits.impls[i].methods.get(mi).copied().flatten()?;
    let decl_i = prog.funcs[fi].tparams.iter().copied().skip(prog.funcs[fi].impl_tparams).find(|q| prog.params[*q].name == "I").or_else(|| prog.funcs[fi].tparams.last().copied())?;
    let vv = prog.view_verdicts.as_ref()?;
    match vv.admits.get(&decl_i) {
        Some(Some((_, w))) => Some(format!("`{}`'s `from_iter` keeps its iterator: {w}", crate::types::type_name(&v, d, crate::types::Form::Shown))),
        _ => None,
    }
}

/// A use of one of milestone E's `FromIterator` rules for `h` at `span`
/// (`FnChecker::rule_obligation`; also an associated type's value meeting
/// its bound, names/traits.rs: the verification's m2').
pub(crate) fn rule_use(g: &Globals, hit: &(Type, Type), span: Span, stmt_lo: Option<u32>) {
    if !ENABLED {
        return;
    }
    let (h, a) = hit;
    let d = g.defs();
    let mut v = h.clone();
    while let Some((x, _)) = rule_parts(&v, &d) {
        v = x;
    }
    if matches!(v, Type::Dyn(_) | Type::String) {
        return;
    }
    let Some(t) = g.traits.lang.from_iterator else { return };
    let Some(f) = g.traits.defs[t.0].methods.first().map(|m| m.func) else { return };
    let Some(&i) = g.funcs[f].generics.last() else { return };
    g.view_obligations.borrow_mut().push(ViewObligation { param: i, arg: h.clone(), span, gens: Vec::new(), targs: vec![a.clone()], stmt_lo, j: false, implicit: None, rule: Some(h.clone()) });
}

/// The word for what a closure-held argument is (§32.11).
fn word(g: &Globals, t: &Type) -> &'static str {
    let d = g.defs();
    if crate::types::is_closure(t, &d) {
        "closure"
    } else if crate::types::is_iterator(t, &d) {
        "iterator"
    } else {
        "value"
    }
}

/// Check V-a's obligations (milestone V-a, plan §32.4.2): each needs its
/// parameter to admit views. The verdicts are worked out only when there
/// is one to check (VA14): a closure-held view given to a parameter that
/// isn't J's call-only one. Returns J's obligations V-a meets (J's check
/// leaves them), and the verdicts if they were worked out.
pub(crate) fn check(g: &Globals, jv: &Verdicts, funcs: &[(usize, hir::Func)], diags: &mut Diags) -> (Vec<(Span, ParamId)>, Vec<((Span, ParamId), Reason)>, Option<ViewVerdicts>) {
    let obs = std::mem::take(&mut *g.view_obligations.borrow_mut());
    // (Also with a program's own `impl FromIterator`: monomorphization
    // checks each instance of E's rules' functions against its `from_iter`,
    // the review's MAJOR 1, `rule_instance_why`.)
    let needed = FORCE.with(|f| f.get()) || obs.iter().any(|o| !o.j || !matches!(g.params[o.param].of, ParamOf::Func(f) if jv.is_call_only(f, o.param))) || program_from_iter(g);
    if !needed {
        return (Vec::new(), Vec::new(), None);
    }
    let mut m = Model::new(g, funcs, jv);
    m.run();
    let mut rescued = Vec::new();
    let mut j_why = Vec::new();
    let mut seen: Vec<(Span, ParamId)> = Vec::new();
    for o in obs {
        if o.j {
            if m.met(&o) {
                rescued.push((o.span, o.param));
            } else if let Some(r) = m.why(&o) {
                j_why.push(((o.span, o.param), r));
            }
            continue;
        }
        if seen.contains(&(o.span, o.param)) {
            continue;
        }
        seen.push((o.span, o.param));
        if m.met(&o) {
            continue;
        }
        // Milestone E's (plan §35.3.4): said of the collection.
        let from_iter = m.from_iter_decl().is_some_and(|(_, i)| i == o.param);
        if from_iter {
            let (target, how) = match &o.rule {
                Some(h) => (g.show(h).to_string(), format!("collecting into {} gives it an adapter holding a view", if matches!(rule_parts(h, &g.defs()), Some((_, None))) { "an `Option`" } else { "a `Result`" })),
                None => (o.targs.first().map(|b| g.show(b).to_string()).unwrap_or_default(), format!("this iterator (`{}`) holds a closure that holds a view", g.show(&o.arg))),
            };
            let mut diag = Diag::error(o.span, format!("`{target}` can't be collected here: a `from_iter` it uses keeps its iterator, and {how}"));
            if let Some((at, what)) = m.why(&o) {
                diag = diag.note(Some(at), what);
            }
            diags.push(diag);
            continue;
        }
        let who = m.owner_text(o.param);
        let pn = g.params[o.param].name.clone();
        let w = word(g, &o.arg);
        let shown = g.show(&o.arg).to_string();
        let holds = if w == "closure" { "holds a view" } else { "holds a closure that holds a view" };
        let mut diag = Diag::error(o.span, format!("{who} keeps its `{pn}`, so the {w} given for it can't hold a view")).note(None, format!("the {w} (`{shown}`) {holds}"));
        if let Some((at, what)) = m.why(&o) {
            diag = diag.note(Some(at), format!("{who} keeps it: {what}"));
        }
        if let Some(n) = &o.implicit {
            diag = diag.note(None, n.clone());
        }
        // J's helps, for the closure the value holds.
        if let Some(c) = held_closure(g, &o.arg) {
            diag = super::callonly::closure_helps(g, &c, o.stmt_lo, &|_, _| true, diag);
        }
        diags.push(diag);
    }
    (rescued, j_why, Some(m.v))
}

/// The first view closure a value of type `t` holds, for the helps.
fn held_closure(g: &Globals, t: &Type) -> Option<Type> {
    let d = g.defs();
    if crate::types::is_closure(t, &d) {
        return crate::types::view_like(t, &d).then(|| t.clone());
    }
    match t {
        Type::Struct(id) => d.structs[*id].fields.iter().find_map(|(_, f)| held_closure(g, f)),
        Type::Tagged(id) => match &d.enums[*id].generic {
            Some((_, args)) => args.iter().find_map(|a| held_closure(g, a)),
            None => d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| held_closure(g, f))),
        },
        _ => None,
    }
}

/// Does the program write a closure or an `Fn` bound (JD53's gate for the
/// tools' verdict lines)? (The library's own aren't counted.)
pub(crate) fn closures_written(g: &Globals) -> bool {
    let lib = |sp: Span| g.mods.list[g.mods.at(sp.lo)].builtin;
    g.structs.iter().any(|s| s.closure.as_ref().is_some_and(|c| !lib(c.span))) || g.params.iter().any(|p| !lib(p.span) && p.insts.iter().any(|i| g.traits.lang.fn_kind(i.trait_).is_some()))
}

/// The verdicts for every parameter, for the unit tests and the tools.
pub(crate) fn verdicts(g: &Globals, funcs: &[(usize, hir::Func)], jv: &Verdicts) -> ViewVerdicts {
    let mut m = Model::new(g, funcs, jv);
    m.run();
    m.v
}

/// The mixed rule on the concrete types (milestone V-a, VA29, in place of
/// VA28's sets): no tuple, `Option`, `Result` or closure type in `f`'s
/// typed tree (its locals' and expressions' types, and every type they
/// hold) both owns memory and holds a view, but J's own closures that
/// capture a call-only parameter by value (`call_only`: the closure
/// template's field type is such a parameter). Reported once per type, at
/// its first expression (with `inst`, the instance's name).
pub(crate) fn mixed_in(d: &crate::types::Defs, f: &hir::Func, call_only: &dyn Fn(ParamId) -> bool, inst: Option<&str>, told: &mut Vec<Type>, diags: &mut Diags) {
    fn mixed_part(t: &Type, d: &crate::types::Defs, call_only: &dyn Fn(ParamId) -> bool, seen: &mut std::collections::HashSet<Type>) -> Option<Type> {
        if !seen.insert(t.clone()) {
            return None;
        }
        if !crate::types::view_like(t, d) {
            return None;
        }
        let container = match t {
            Type::Struct(id) => {
                let s = &d.structs[*id];
                let tm = s.inst.as_ref().map_or(*id, |(tm, _)| *tm);
                let jkind = jkind(tm, d, call_only, 0);
                (s.tuple || d.structs[tm].closure.is_some()) && !jkind
            }
            Type::Tagged(id) => d.enums[*id].generic.is_some(),
            _ => false,
        };
        // (Milestone LT-S, rule 6: lifted for a tuple, `Option` or `Result`
        // holding an owning view value; kept for closures.)
        let lifted = !matches!(t, Type::Struct(id) if d.structs[*id].closure.is_some() || d.structs[*id].inst.as_ref().is_some_and(|(tm, _)| d.structs[*tm].closure.is_some())) && crate::types::owning_view_value(t, d);
        if container && crate::types::owns(t, d) && !lifted {
            return Some(t.clone());
        }
        match t {
            Type::Ptr(e, _) | Type::Slice(e, _) | Type::Array(e, _) | Type::Dyn(e) => mixed_part(e, d, call_only, seen),
            Type::Struct(id) => d.structs[*id].fields.iter().find_map(|(_, ft)| mixed_part(ft, d, call_only, seen)),
            Type::Tagged(id) => match &d.enums[*id].generic {
                Some((_, args)) => args.iter().find_map(|a| mixed_part(a, d, call_only, seen)),
                None => d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|ft| mixed_part(ft, d, call_only, seen))),
            },
            _ => None,
        }
    }
    // J's kind (VA28's exclusion), at any depth (the built tools review's
    // MAJOR 1): a closure capturing by value a call-only parameter, or a
    // closure of J's kind.
    fn jkind(tm: usize, d: &crate::types::Defs, call_only: &dyn Fn(ParamId) -> bool, depth: usize) -> bool {
        depth < 16
            && d.structs[tm].closure.is_some()
            && d.structs[tm].fields.iter().any(|(_, ft)| match ft {
                Type::Param(q) => call_only(*q),
                Type::Struct(id) => {
                    let t2 = d.structs[*id].inst.as_ref().map_or(*id, |(t, _)| *t);
                    t2 != tm && jkind(t2, d, call_only, depth + 1)
                }
                _ => false,
            })
    }
    let mut seen: std::collections::HashSet<Type> = std::collections::HashSet::new();
    let mut found: Vec<(Span, Type, Type)> = Vec::new();
    let mut look = |t: &Type, span: Span| {
        if let Some(m) = mixed_part(t, d, call_only, &mut seen)
            && !told.contains(&m)
        {
            told.push(m.clone());
            found.push((span, t.clone(), m));
        }
    };
    for l in &f.locals {
        look(&l.ty, l.span);
    }
    crate::own::walk_block(&f.body, &mut |e| look(&e.ty, e.span), &mut |_| {});
    for (span, t, m) in found {
        let show = |t: &Type| crate::types::TypeDisplay { ty: t, defs: *d }.to_string();
        let what = match &m {
            Type::Tagged(id) => match &d.enums[*id].generic {
                Some((crate::types::Builtin::Option, _)) => "an `Option`",
                _ => "a `Result`",
            },
            Type::Struct(id) if d.structs[*id].tuple => "a tuple",
            _ => "a closure",
        };
        let mut diag = Diag::error(span, format!("{what} can't both be an owner and hold a view: `{}`", show(&m)));
        if t != m {
            diag = diag.note(None, format!("it is part of this value, of type `{}`", show(&t)));
        }
        if let Some(name) = inst {
            diag = diag.note(None, format!("in `{name}`, made for these type arguments"));
        }
        diags.push(diag.note(None, "an iterator (or another value that moves) holding a closure that holds a view is both an owner and a view, which a tuple, `Option`, `Result` or closure can't be").help("use it where it is made: `.sum()`, a `for` loop; or give its closure what it needs by value (`move`)"));
    }
}

/// `V` (and `E`) of an `Option<V>` or a `Result<V, E>` (milestone E's
/// `FromIterator` rules).
fn rule_parts(t: &Type, d: &crate::types::Defs) -> Option<(Type, Option<Type>)> {
    let Type::Tagged(id) = t else { return None };
    let (b, args) = d.enums[*id].generic.clone()?;
    match b {
        crate::types::Builtin::Option => Some((args[0].clone(), None)),
        crate::types::Builtin::Result => Some((args[0].clone(), Some(args[1].clone()))),
    }
}
