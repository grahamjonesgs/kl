//! Trait objects (milestone Y, plan §36): what a dyn type is made of, at
//! the level of types, shared by names.rs, the checker, mono.rs and the
//! lowering, so that every part asks one function: which traits may be
//! `dyn` (object safety, §36.5.1), the trait instances a dyn type has
//! (its trait's and its supertraits', §36.5.3), and its vtable's slots
//! (§36.6.2: the dispatchable methods, supertraits first, each trait
//! instance once, each trait's in declaration order).

use crate::types::{Defs, Dispatch, DynTrait, TraitId, TraitInst, Type};

/// The prelude's traits that can't be `dyn` (§36.5.1 rule 2): those Rust
/// refuses for `Sized` or for `Self` in their methods' signatures, and
/// `Drop` (whose `drop` can't be called). The reason, in words.
pub fn refused_prelude(t: TraitId, d: &Defs) -> Option<&'static str> {
    let l = &d.traits.lang;
    Some(match t {
        TraitId::Copy => "a copy needs the type's size, which a trait object doesn't know",
        TraitId::Clone => "`clone` returns `Self`, which a trait object can't give",
        TraitId::PartialEq | TraitId::Eq => "its `eq` takes another `Self` to compare with, and the type behind a `dyn` isn't known",
        TraitId::PartialOrd | TraitId::Ord => "its methods take another `Self` to compare with, and the type behind a `dyn` isn't known",
        TraitId::Drop => "`drop` can't be called, so a `dyn Drop` could do nothing",
        _ if l.is_conversion(t) => "its conversions name `Self`, which a trait object can't",
        _ => return None,
    })
}

/// The traits trait `t` has: itself, then its supertraits, transitively
/// (each once).
pub fn all_traits(t: TraitId, d: &Defs) -> Vec<TraitId> {
    let mut out = vec![t];
    let mut i = 0;
    while i < out.len() {
        let x = out[i];
        i += 1;
        let supers: Vec<TraitId> = if x.prelude() { x.implies().to_vec() } else { d.traits.defs.get(x.0).map(|td| td.supers.clone()).unwrap_or_default() };
        for s in supers {
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// Why trait `t` can't be `dyn` at all (§36.5.1 rules 1 and 2): the
/// reason, and the declaration to point a note at.
pub fn trait_refusal(t: TraitId, d: &Defs) -> Option<(String, Option<crate::diag::Span>)> {
    let name = |x: TraitId| d.traits.name(x);
    for x in all_traits(t, d) {
        let Some(td) = d.traits.defs.get(x.0) else { continue };
        // Rule 1: an associated constant.
        if let Some(c) = td.consts.first() {
            let whose = if x == t { "it has".to_string() } else { format!("its supertrait `{}` has", name(x)) };
            return Some((format!("{whose} the constant `{}`, which a trait object can't provide (it has no receiver to find the type by)", c.name), Some(c.span)));
        }
        // Rule 2: a prelude trait refused, or a supertrait naming `Self`.
        if let Some(why) = refused_prelude(x, d) {
            let whose = if x == t { String::new() } else { format!("its supertrait `{}` can't: ", name(x)) };
            return Some((format!("{whose}{why}"), None));
        }
        for s in &td.super_insts {
            let me = Type::Param(td.self_param);
            if s.args.iter().chain(s.bindings.iter().map(|(_, b)| b)).any(|a| mentions(a, &me, d)) {
                let whose = if x == t { "its" } else { "a supertrait's" };
                return Some((format!("{whose} supertrait `{}` names `Self`, which a trait object can't", name(s.trait_)), Some(td.span)));
            }
        }
    }
    None
}

/// Does type `t` mention `me` (a parameter) anywhere?
fn mentions(t: &Type, me: &Type, d: &Defs) -> bool {
    let Type::Param(p) = me else { return false };
    let mut ps = Vec::new();
    crate::types::params_in(t, d, &mut ps);
    ps.contains(p)
}

/// The trait instances dyn type `dt` has, supertraits first (depth first,
/// in the order each trait lists them), each instance once, then the
/// trait's own; each with every binding `dt` and the supertraits' headers
/// give (§36.5.3, §36.6.2).
pub fn closed(dt: &DynTrait, d: &Defs) -> Vec<TraitInst> {
    let me = Type::Erased(Box::new(dt.clone()));
    let mut out: Vec<TraitInst> = Vec::new();
    fn visit(i: TraitInst, me: &Type, d: &Defs, out: &mut Vec<TraitInst>, depth: usize) {
        if depth > 32 {
            return;
        }
        if let Some(x) = out.iter_mut().find(|x| x.same_trait(&i)) {
            for (a, t) in i.bindings {
                if !x.bindings.iter().any(|(b, _)| *b == a) {
                    x.bindings.push((a, t));
                    x.bindings.sort_by_key(|y| y.0);
                }
            }
            return;
        }
        let Some(td) = d.traits.defs.get(i.trait_.0) else { return };
        if i.trait_.prelude() {
            for &s in i.trait_.implies() {
                visit(TraitInst::bare(s), me, d, out, depth + 1);
            }
        } else {
            let map = crate::gtraits::trait_map(&i, me, d);
            for s in &td.super_insts {
                visit(s.subst(&map, *d), me, d, out, depth + 1);
            }
            // (Supertraits named before their instances are known: W's.)
            for &s in &td.supers {
                if !td.super_insts.iter().any(|x| x.trait_ == s) {
                    visit(TraitInst::bare(s), me, d, out, depth + 1);
                }
            }
        }
        if let Some(x) = out.iter_mut().find(|x| x.same_trait(&i)) {
            // (Reached again through a supertrait: one instance.)
            for (a, t) in i.bindings {
                if !x.bindings.iter().any(|(b, _)| *b == a) {
                    x.bindings.push((a, t));
                }
            }
            return;
        }
        out.push(i);
    }
    visit(TraitInst { bindings: Vec::new(), ..dt.inst.clone() }, &me, d, &mut out, 0);
    // The bindings written in the dyn type.
    for w in std::iter::once(&dt.inst).chain(dt.supers.iter()) {
        if let Some(x) = out.iter_mut().find(|x| x.same_trait(w)) {
            for (a, t) in &w.bindings {
                match x.bindings.iter_mut().find(|(b, _)| b == a) {
                    Some(slot) => slot.1 = t.clone(),
                    None => x.bindings.push((*a, t.clone())),
                }
            }
            x.bindings.sort_by_key(|y| y.0);
        }
    }
    out
}

/// The associated types dyn type `dt` leaves unbound (§36.5.1 rule 4):
/// (the trait declaring it, its name).
pub fn unbound(dt: &DynTrait, d: &Defs) -> Vec<(TraitId, String)> {
    let mut out = Vec::new();
    for i in closed(dt, d) {
        let Some(td) = d.traits.defs.get(i.trait_.0) else { continue };
        for (k, a) in td.assoc.iter().enumerate() {
            if !i.bindings.iter().any(|(b, _)| *b == k) {
                out.push((i.trait_, a.name.clone()));
            }
        }
    }
    out
}

/// The binding dyn type `dt` gives associated type `a` of trait instance
/// `inst` (`Self.Item` of `dyn Iterator<Item = i64>`).
pub fn binding(dt: &DynTrait, inst: &TraitInst, a: usize, d: &Defs) -> Option<Type> {
    closed(dt, d).into_iter().find(|x| x.same_trait(inst)).and_then(|x| crate::gtraits::binding(&x, a).cloned())
}

/// Does dyn type `dt` have trait instance `inst` (its trait or a
/// supertrait at those arguments)?
pub fn has_inst(dt: &DynTrait, inst: &TraitInst, d: &Defs) -> bool {
    closed(dt, d).iter().any(|x| x.same_trait(inst))
}

/// Does dyn type `dt` have trait `t` (at any arguments)?
pub fn has_trait(dt: &DynTrait, t: TraitId, d: &Defs) -> bool {
    closed(dt, d).iter().any(|x| x.trait_ == t)
}

/// One slot of a vtable (§36.6.2): the trait instance and method it
/// calls, the method's declaration, and its receiver.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub inst: TraitInst,
    pub mi: usize,
    pub decl: usize,
    pub kind: Dispatch,
}

/// The slots of dyn type `dt`'s vtables, in order (after the three header
/// words): every dispatchable method of its trait instances, supertraits
/// first, each trait's in declaration order.
pub fn slots(dt: &DynTrait, d: &Defs) -> Vec<Slot> {
    let mut out = Vec::new();
    for i in closed(dt, d) {
        let Some(td) = d.traits.defs.get(i.trait_.0) else { continue };
        for (mi, m) in td.methods.iter().enumerate() {
            if m.dispatch.slot() {
                out.push(Slot { inst: i.clone(), mi, decl: m.func, kind: m.dispatch });
            }
        }
    }
    out
}

/// The methods named `name` that a call through dyn type `dt` may mean:
/// (trait instance, method index), in `closed`'s order.
pub fn methods_named(dt: &DynTrait, name: &str, d: &Defs) -> Vec<(TraitInst, usize)> {
    let mut out = Vec::new();
    for i in closed(dt, d) {
        let Some(td) = d.traits.defs.get(i.trait_.0) else { continue };
        if let Some(mi) = td.methods.iter().position(|m| m.name == name) {
            out.push((i, mi));
        }
    }
    out
}

/// Why a method can't be called through a trait object, in words (§36.5.5).
pub fn not_dispatchable(k: Dispatch) -> &'static str {
    match k {
        Dispatch::NoRecv => "it has no receiver, so there is no value to find its type by",
        Dispatch::Generic => "it is generic, so it has no single function to put in the table",
        Dispatch::Where => "it has a `where` of its own, which the type behind a `dyn` can't be checked against",
        Dispatch::SelfIn => "it names `Self` outside its receiver, and the type behind a `dyn` isn't known",
        _ => "it has no slot",
    }
}

/// The substitution of `inst`'s trait's `Self` (the erased type of `dt`)
/// and parameters, for a slot method's signature at dyn type `dt`.
pub fn slot_map(dt: &DynTrait, inst: &TraitInst, d: &Defs) -> Vec<(crate::types::ParamId, Type)> {
    crate::gtraits::trait_map(inst, &Type::Erased(Box::new(dt.clone())), d)
}
