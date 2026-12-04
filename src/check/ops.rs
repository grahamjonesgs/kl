//! The shared predicates (milestone U, plan §23.3, D20): for each operation
//! Kl's built-ins perform on values, the one function deciding which types
//! it accepts. check.rs's operations call them for their concrete operands
//! (giving the messages they always gave), and `satisfies` (check/generic.rs)
//! calls them for a type argument: so which types have a bound is never a
//! second, hand-written table, and when an operation learns a new type the
//! bound follows. A predicate walks the type; at a type parameter it asks
//! the parameter's bounds.

use crate::types::{user_impl_of, Bound, Defs, ParamId, TraitId, Type, View};

/// Why a type fails a predicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// It owns memory, so it moves (not `Copy`).
    Owns,
    /// It is a view, or holds one (`clone`; a type argument).
    View,
    /// It holds an `os.File` (milestone S): a copy would close its file
    /// descriptor twice.
    File,
    /// It has the program's `Drop`, or holds a part that has one, with no
    /// `impl Clone` of its own (milestone W, the review's M-1): a copy of
    /// its bytes would run that `Drop` twice. The type with the `Drop`.
    Drop(Type),
    /// Comparing it reads through a raw slice, which needs `unsafe`.
    RawSlice,
    /// It holds a union (milestone Q2), whose `==` has nothing to compare;
    /// the union's name.
    Union(String),
    /// `<` doesn't order it: not an integer, f64 or a sequence of integers.
    NotOrdered,
    /// `()` or `!` (a type argument): it holds nothing.
    Valueless,
    /// A type parameter without the bound the operation needs.
    Bound(ParamId, Bound),
    /// A type without an implementation of a program's trait (milestone
    /// W: they have no built-in ones).
    NoImpl,
    /// An `impl` (by index) whose bounds the type's arguments don't meet:
    /// its parameter, and the trait it lacks (milestone W).
    ImplBound(usize, ParamId, TraitId),
    /// A type with its own `PartialEq` but no `impl Eq` (milestone W): its
    /// `Eq` is its promise.
    UserEq,
    /// A binding unmet (milestone I, plan §28.3.1): the associated type's
    /// name, what the type gives, what was wanted.
    Binding(String, Type, Type),
    /// A type parameter without a bound with arguments (milestone I): the
    /// parameter and the instance it lacks.
    BoundInst(ParamId, crate::types::TraitInst),
    /// A closure (milestone J, plan §30.4.1): never compared, ordered or
    /// printed. The closure's type.
    Closure(Type),
}

/// The first closure a value of type `t` holds by value (milestone J):
/// itself, a field's, an element's, a variant's value.
pub fn holds_closure(t: &Type, d: &Defs) -> Option<Type> {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> Option<Type> {
        if seen.contains(t) {
            return None;
        }
        match t {
            t if crate::types::is_closure(t, d) => Some(t.clone()),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().find_map(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| go(f, d, seen)))
            }
            Type::Array(e, _) | Type::Slice(e, _) | Type::Dyn(e) | Type::Ptr(e, View::Own) => go(e, d, seen),
            _ => None,
        }
    }
    go(t, d, &mut Vec::new())
}

/// Do the type `t`'s arguments meet the bounds of the `impl` `idx` of its
/// head (milestone W)? A derived order: each field (payload) has the
/// trait, and an `Ord` its `Eq` (plan §25.4: structural bounds).
pub fn impl_holds(idx: usize, t: &Type, d: &Defs, os: bool) -> Result<(), Why> {
    let im = &d.traits.impls[idx];
    if im.derived {
        let tr = im.trait_;
        let fields: Vec<Type> = match t {
            Type::Struct(id) => d.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect(),
            Type::Tagged(id) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().cloned()).collect(),
            _ => Vec::new(),
        };
        for f in &fields {
            satisfies(f, tr, d, os)?;
        }
        if tr == TraitId::Ord {
            comparable_total(t, d)?;
        }
        return Ok(());
    }
    let args = crate::names::head_args(t, d);
    let map: Vec<(ParamId, Type)> = im.params.iter().copied().zip(args.iter().cloned()).collect();
    for (q, a) in im.params.iter().zip(&args) {
        for b in &d.params[*q].written_insts {
            // (A bound with arguments, milestone I: they may name the
            // `impl`'s parameters.)
            let r = if b.args.is_empty() && b.bindings.is_empty() { satisfies(a, b.trait_, d, os) } else { crate::gtraits::satisfies_inst(a, &b.subst(&map, *d), d, os) };
            if r.is_err() {
                return Err(Why::ImplBound(idx, *q, b.trait_));
            }
        }
    }
    // Its `where` assumptions on other types (milestone I).
    for (ty, inst) in &im.wheres {
        if crate::gtraits::satisfies_inst(&crate::types::subst(ty, &map, *d), &inst.subst(&map, *d), d, os).is_err() {
            return Err(Why::NoImpl);
        }
    }
    Ok(())
}

/// The bound `b` on parameter `p`, or the reason it is missing.
fn bound(p: ParamId, b: Bound, d: &Defs) -> Result<(), Why> {
    if d.params.get(p).is_some_and(|x| x.bounds.has(b)) { Ok(()) } else { Err(Why::Bound(p, b)) }
}

/// `Copy`: a value of the type is plain data, used and kept (`owns` is
/// false); a type parameter needs `Copy`.
pub fn copies(t: &Type, d: &Defs) -> Result<(), Why> {
    if let Type::Param(p) = t {
        return bound(*p, Bound::Copy, d);
    }
    if !crate::types::owns(t, d) {
        return Ok(());
    }
    // A type that owns memory only through its parameters (`Pair<T, i64>`)
    // copies when they do: the first that doesn't is why.
    if !owns_without_params(t, d) {
        let mut ps = Vec::new();
        params_in(t, d, &mut ps);
        if let Some(p) = ps.into_iter().find(|&p| bound(p, Bound::Copy, d).is_err()) {
            return Err(Why::Bound(p, Bound::Copy));
        }
    }
    Err(Why::Owns)
}

/// Does `t` own memory with every type parameter taken as `Copy`?
fn owns_without_params(t: &Type, d: &Defs) -> bool {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> bool {
        if seen.contains(t) {
            return false;
        }
        match t {
            Type::Param(_) => false,
            t if t.is_owner() => true,
            // A `Drop` (milestone W) makes a type move-only.
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if crate::types::has_drop(t, d) => true,
            // So does an `Iterator` (milestone I-b, ID38).
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if crate::types::is_iterator(t, d) => true,
            Type::Array(e, _) => go(e, d, seen),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen)))
            }
            _ => false,
        }
    }
    go(t, d, &mut Vec::new())
}

/// The type parameters `t` holds by value or through owners, in order.
fn params_in(t: &Type, d: &Defs, out: &mut Vec<ParamId>) {
    fn go(t: &Type, d: &Defs, out: &mut Vec<ParamId>, seen: &mut Vec<Type>) {
        if seen.contains(t) {
            return;
        }
        match t {
            Type::Param(p) => {
                if !out.contains(p) {
                    out.push(*p);
                }
            }
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Own) | Type::Ptr(e, View::Own) => go(e, d, out, seen),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().for_each(|(_, f)| go(f, d, out, seen));
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().for_each(|v| v.fields.iter().for_each(|f| go(f, d, out, seen)));
            }
            _ => {}
        }
    }
    go(t, d, out, &mut Vec::new())
}

/// `Clone`: what `clone` accepts: no view (assignment copies one), and,
/// when the program uses `os` (`os`), no `os.File` inside; a type
/// parameter needs `Clone` (each one the value holds through owners).
pub fn clonable(t: &Type, d: &Defs, os: bool) -> Result<(), Why> {
    // A type with its own `Clone` (milestone W): its `impl`'s bounds.
    if let Some(i) = user_impl_of(t, TraitId::Clone, d) {
        return impl_holds(i, t, d, os);
    }
    if crate::types::view_like(t, d) {
        return Err(Why::View);
    }
    if os && holds_file(t, d) {
        return Err(Why::File);
    }
    if let Some(p) = drop_uncloned(t, d) {
        return Err(Why::Drop(p));
    }
    // Each type parameter held through owners needs `Clone`; a part with
    // its own `Clone` answers from its `impl` (milestone W).
    fn go(t: &Type, d: &Defs, os: bool, seen: &mut Vec<Type>) -> Result<(), Why> {
        if seen.contains(t) {
            return Ok(());
        }
        match t {
            Type::Param(p) => bound(*p, Bound::Clone, d),
            // A `box dyn` (milestone Y, plan §36.7.3): the type behind it
            // isn't known, so it isn't copied.
            Type::DynPtr(_, View::Own) => Err(Why::NoImpl),
            Type::Struct(_) | Type::Tagged(_) if user_impl_of(t, TraitId::Clone, d).is_some() => impl_holds(user_impl_of(t, TraitId::Clone, d).unwrap(), t, d, os),
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Own) | Type::Ptr(e, View::Own) => go(e, d, os, seen),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().try_for_each(|(_, f)| go(f, d, os, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().try_for_each(|v| v.fields.iter().try_for_each(|f| go(f, d, os, seen)))
            }
            _ => Ok(()),
        }
    }
    go(t, d, os, &mut Vec::new())
}

/// Does a value of type `t` hold an os.File (milestone S), in a field, an
/// element, a variant or a box? (A non-generic struct's name: never an
/// instance's.)
pub fn holds_file(t: &Type, d: &Defs) -> bool {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> bool {
        if seen.contains(t) {
            return false;
        }
        match t {
            Type::Struct(id) if d.structs[*id].name == "os.File" && d.structs[*id].inst.is_none() => true,
            // A part with its own `Clone` copies as it says (milestone W).
            Type::Struct(_) | Type::Tagged(_) if user_impl_of(t, TraitId::Clone, d).is_some() => false,
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().any(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, seen)))
            }
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Own) | Type::Ptr(e, View::Own) => go(e, d, seen),
            _ => false,
        }
    }
    go(t, d, &mut Vec::new())
}

/// The first part of a value of type `t` (itself, a field, an element, a
/// variant's value, a box's target) that has the program's `Drop` and no
/// `impl Clone` of its own, which `clone` would copy byte by byte
/// (milestone W, the review's M-1: as Rust's, a type with a `Drop` is
/// `Clone` only by its own `impl`). A part with its own `Clone` copies as
/// it says.
pub fn drop_uncloned(t: &Type, d: &Defs) -> Option<Type> {
    if d.traits.impls.is_empty() {
        return None;
    }
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> Option<Type> {
        if seen.contains(t) {
            return None;
        }
        match t {
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if user_impl_of(t, TraitId::Clone, d).is_some() => None,
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if crate::types::has_drop(t, d) => Some(t.clone()),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().find_map(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| go(f, d, seen)))
            }
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Own) | Type::Ptr(e, View::Own) => go(e, d, seen),
            _ => None,
        }
    }
    go(t, d, &mut Vec::new())
}

/// Does a value of type `t` hold a union by value (in a field, an element
/// or a variant)? Such values have no `==` (milestone Q2). Its name.
pub fn holds_union(t: &Type, d: &Defs) -> Option<String> {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> Option<String> {
        if seen.contains(t) {
            return None;
        }
        match t {
            Type::Struct(id) if d.structs[*id].union => Some(d.structs[*id].name.clone()),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().find_map(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| go(f, d, seen)))
            }
            Type::Array(e, _) | Type::Slice(e, _) | Type::Dyn(e) => go(e, d, seen),
            _ => None,
        }
    }
    go(t, d, &mut Vec::new())
}

/// `PartialEq`: what `==` accepts for two operands of type `t` outside
/// `unsafe`: no union held by value (nothing to compare), no raw slice
/// compared by value at any depth (it reads memory the program can't vouch
/// for: `RawSlice`, which `unsafe` allows; milestone U's M1, D29), and
/// each type parameter compared by value `PartialEq`. Behind a pointer or
/// a `box` nothing counts: they compare by address.
pub fn comparable(t: &Type, d: &Defs) -> Result<(), Why> {
    // A type with its own `PartialEq` (milestone W): its `impl`'s bounds.
    if let Some(i) = user_impl_of(t, TraitId::PartialEq, d) {
        return impl_holds(i, t, d, false);
    }
    if let Some(c) = holds_closure(t, d) {
        return Err(Why::Closure(c));
    }
    if let Some(u) = holds_union_eq(t, d) {
        return Err(Why::Union(u));
    }
    if crate::types::compares_raw(t, d) {
        return Err(Why::RawSlice);
    }
    eq_walk(t, Bound::PartialEq, d)
}

/// `Eq`: `comparable`, and no f64 compared by value (an f64 may be NaN,
/// not equal to itself); a type parameter needs `Eq`. A type with its own
/// `PartialEq` is `Eq` only by its `impl Eq` (milestone W).
pub fn comparable_total(t: &Type, d: &Defs) -> Result<(), Why> {
    if user_impl_of(t, TraitId::PartialEq, d).is_none()
        && let Some(c) = holds_closure(t, d)
    {
        return Err(Why::Closure(c));
    }
    if user_impl_of(t, TraitId::PartialEq, d).is_some() {
        comparable(t, d)?;
        return match user_impl_of(t, TraitId::Eq, d) {
            Some(i) => impl_holds(i, t, d, false),
            None => Err(Why::UserEq),
        };
    }
    if let Some(u) = holds_union_eq(t, d) {
        return Err(Why::Union(u));
    }
    if crate::types::compares_raw(t, d) {
        return Err(Why::RawSlice);
    }
    eq_walk(t, Bound::Eq, d)?;
    if crate::types::compares_f64(t, d) { Err(Why::NotOrdered) } else { Ok(()) }
}

/// `holds_union`, but a part with its own `PartialEq` compares as it says
/// (milestone W).
fn holds_union_eq(t: &Type, d: &Defs) -> Option<String> {
    if d.traits.impls.is_empty() {
        return holds_union(t, d);
    }
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> Option<String> {
        if seen.contains(t) {
            return None;
        }
        match t {
            Type::Struct(_) | Type::Tagged(_) if user_impl_of(t, TraitId::PartialEq, d).is_some() => None,
            Type::Struct(id) if d.structs[*id].union => Some(d.structs[*id].name.clone()),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().find_map(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| go(f, d, seen)))
            }
            Type::Array(e, _) | Type::Slice(e, _) | Type::Dyn(e) => go(e, d, seen),
            _ => None,
        }
    }
    go(t, d, &mut Vec::new())
}

/// The type parameters `==` on a `t` compares by value (in fields,
/// elements, payloads and the contents of `[dyn]`s, `box []`s and slices)
/// each have `b` (`PartialEq` or `Eq`); a part with its own `PartialEq`
/// answers from its `impl` (milestone W).
fn eq_walk(t: &Type, b: Bound, d: &Defs) -> Result<(), Why> {
    fn go(t: &Type, b: Bound, d: &Defs, seen: &mut Vec<Type>) -> Result<(), Why> {
        if seen.contains(t) {
            return Ok(());
        }
        match t {
            Type::Param(p) => bound(*p, b, d),
            Type::Struct(_) | Type::Tagged(_) if user_impl_of(t, TraitId::PartialEq, d).is_some() => {
                if b == Bound::Eq { comparable_total(t, d) } else { comparable(t, d) }
            }
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, _) => go(e, b, d, seen),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().try_for_each(|(_, f)| go(f, b, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().try_for_each(|v| v.fields.iter().try_for_each(|f| go(f, b, d, seen)))
            }
            _ => Ok(()),
        }
    }
    go(t, b, d, &mut Vec::new())
}

/// `PartialOrd`: what `<` accepts outside `unsafe`: integers, f64, and
/// sequences of an integer type (str, String, arrays, slices, `[dyn]`s,
/// `box []`s; a raw slice needs `unsafe`: `RawSlice`); a type parameter
/// needs `PartialOrd`. No struct, enum or sequence holding a parameter.
pub fn orderable(t: &Type, d: &Defs) -> Result<(), Why> {
    match t {
        Type::Param(p) => bound(*p, Bound::PartialOrd, d),
        // `bool` is ordered from milestone W on (`false < true`, Rust's).
        Type::Int(_) | Type::F64 | Type::Bool => Ok(()),
        Type::Slice(e, View::Raw) if e.is_int() => Err(Why::RawSlice),
        t if t.elem().is_some_and(|e| e.is_int()) => Ok(()),
        // A struct or enum ordered by a derive or its own `impl`.
        Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) => match user_impl_of(t, TraitId::PartialOrd, d) {
            Some(i) => impl_holds(i, t, d, false),
            None => Err(Why::NotOrdered),
        },
        _ => Err(Why::NotOrdered),
    }
}

/// `Ord`: `orderable`, without f64 (NaN isn't ordered); a type parameter
/// needs `Ord`; a struct or enum its derived or own `Ord`.
pub fn orderable_total(t: &Type, d: &Defs) -> Result<(), Why> {
    match t {
        Type::Param(p) => bound(*p, Bound::Ord, d),
        Type::F64 => Err(Why::NotOrdered),
        Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if !t.elem().is_some() => match user_impl_of(t, TraitId::Ord, d) {
            Some(i) => impl_holds(i, t, d, false),
            None => Err(Why::NotOrdered),
        },
        t => orderable(t, d),
    }
}

/// `Display`: what `print`, `os.eprint`, `format` and `append` to a
/// String accept at the top: any value (milestone P); a type parameter at
/// the top (or at the end of views and boxes) needs `Display`, one inside
/// a value `Debug` (`printable_inside`).
pub fn printable_top(t: &Type, d: &Defs) -> Result<(), Why> {
    if user_impl_of(t, TraitId::Display, d).is_none()
        && let Some(c) = holds_closure(t, d)
    {
        return Err(Why::Closure(c));
    }
    match t {
        Type::Param(p) => bound(*p, Bound::Display, d),
        // Its own `Display` (milestone W).
        Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if user_impl_of(t, TraitId::Display, d).is_some() => impl_holds(user_impl_of(t, TraitId::Display, d).unwrap(), t, d, false),
        Type::Ptr(e, View::Mut | View::Const | View::Own) => printable_top(e, d),
        t => printable_inside(t, d),
    }
}

/// `Debug`: a value printed inside another (`print(Some(x))`, a struct's
/// field, `assert_eq`'s values, an `Err(e)` that `unwrap` prints): any
/// value; a type parameter needs `Debug`. Behind a raw pointer or in a
/// function type nothing is printed.
pub fn printable_inside(t: &Type, d: &Defs) -> Result<(), Why> {
    if user_impl_of(t, TraitId::Debug, d).is_none()
        && let Some(c) = holds_closure(t, d)
    {
        return Err(Why::Closure(c));
    }
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> Result<(), Why> {
        if seen.contains(t) {
            return Ok(());
        }
        match t {
            Type::Param(p) => bound(*p, Bound::Debug, d),
            // Its own `Debug` (milestone W).
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if user_impl_of(t, TraitId::Debug, d).is_some() => impl_holds(user_impl_of(t, TraitId::Debug, d).unwrap(), t, d, false),
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, View::Mut | View::Const | View::Own) | Type::Ptr(e, View::Mut | View::Const | View::Own) => go(e, d, seen),
            Type::Struct(id) => {
                seen.push(t.clone());
                d.structs[*id].fields.iter().try_for_each(|(_, f)| go(f, d, seen))
            }
            Type::Tagged(id) => {
                seen.push(t.clone());
                d.enums[*id].variants.iter().try_for_each(|v| v.fields.iter().try_for_each(|f| go(f, d, seen)))
            }
            _ => Ok(()),
        }
    }
    go(t, d, &mut Vec::new())
}

/// What a type argument may be (milestone U, plan §23.4, D5, D21): a
/// storable type, never a view (or a type holding one), `()` or `!`. A
/// type parameter is storable (its own arguments were).
pub fn storable_arg(t: &Type, d: &Defs) -> Result<(), Why> {
    match t {
        Type::Unit | Type::Never => Err(Why::Valueless),
        t if crate::types::view_like(t, d) => Err(Why::View),
        _ => Ok(()),
    }
}

/// Does type `t` have bound `b` (milestone U): the predicate of the
/// operation the bound stands for (`os`: the program uses klc's `os`, whose
/// File isn't `Clone`). Check/generic.rs asks it of each type argument.
#[allow(dead_code)] // the checker asks it from U3 on
pub fn satisfies(t: &Type, b: Bound, d: &Defs, os: bool) -> Result<(), Why> {
    // A `where` assumption on a type holding a parameter (milestone I,
    // plan §28.3.1 rule 1: first; the verification's MINOR 4), of the
    // trait or one it has as a supertrait. (Main's programs have none.)
    if !matches!(t, Type::Param(_)) && d.traits.assumptions.iter().any(|(ty, i)| ty == t && i.args.is_empty() && trait_implies(i.trait_, b, d)) {
        return Ok(());
    }
    match (t, b) {
        (Type::Param(p), b) => bound(*p, b, d),
        (_, Bound::Copy) => copies(t, d),
        (_, Bound::Clone) => clonable(t, d, os),
        (_, Bound::PartialEq) => comparable(t, d),
        (_, Bound::Eq) => comparable_total(t, d),
        (_, Bound::PartialOrd) => orderable(t, d),
        (_, Bound::Ord) => orderable_total(t, d),
        (_, Bound::Debug) => printable_inside(t, d),
        (_, Bound::Display) => printable_top(t, d),
        // A program's trait (milestone W): its `impl`s only.
        (_, b) => implements(t, b, d),
    }
}

/// Whether having trait `t` means having `b`: `b` is `t` or one of its
/// supertraits, at any depth.
pub fn trait_implies(t: TraitId, b: Bound, d: &Defs) -> bool {
    let mut todo = vec![t];
    let mut seen: Vec<TraitId> = Vec::new();
    while let Some(x) = todo.pop() {
        if x == b {
            return true;
        }
        if seen.contains(&x) {
            continue;
        }
        seen.push(x);
        if let Some(td) = d.traits.defs.get(x.0) {
            todo.extend(td.supers.iter().copied());
        }
    }
    false
}

/// Does type `t` have an implementation of the program's trait `b`
/// (milestone W): an `impl` for its head (whose bounds its arguments must
/// meet).
pub fn implements(t: &Type, b: Bound, d: &Defs) -> Result<(), Why> {
    // A generic trait (milestone I): through its instances. One of I's
    // without parameters (`ops.Neg`, `Iterator`): as an instance without
    // arguments, its built-in implementations included (I-b).
    if d.traits.defs.get(b.0).is_some_and(|td| td.generic()) {
        return Err(Why::NoImpl);
    }
    if d.traits.lang.is_lang(b) {
        return crate::gtraits::satisfies_inst(t, &crate::types::TraitInst::bare(b), d, false);
    }
    let idx = crate::types::head_of(t, d).and_then(|h| d.traits.table.get(&(b, h)).copied());
    match idx {
        Some(i) => impl_holds(i, t, d, false),
        None => Err(Why::NoImpl),
    }
}

/// The program's implementation of `tr` for `t`'s head (milestone W).
pub fn user_impl_head(t: &Type, tr: TraitId, d: &Defs) -> Option<usize> {
    user_impl_of(t, tr, d)
}
