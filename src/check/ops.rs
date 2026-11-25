//! The shared predicates (milestone U, plan §23.3, D20): for each operation
//! Kl's built-ins perform on values, the one function deciding which types
//! it accepts. check.rs's operations call them for their concrete operands
//! (giving the messages they always gave), and `satisfies` (check/generic.rs)
//! calls them for a type argument: so which types have a bound is never a
//! second, hand-written table, and when an operation learns a new type the
//! bound follows. A predicate walks the type; at a type parameter it asks
//! the parameter's bounds.

use crate::types::{Bound, Defs, ParamId, Type, View};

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
    if crate::types::view_like(t, d) {
        return Err(Why::View);
    }
    if os && holds_file(t, d) {
        return Err(Why::File);
    }
    let mut ps = Vec::new();
    params_in(t, d, &mut ps);
    for p in ps {
        bound(p, Bound::Clone, d)?;
    }
    Ok(())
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
    if let Some(u) = holds_union(t, d) {
        return Err(Why::Union(u));
    }
    if crate::types::compares_raw(t, d) {
        return Err(Why::RawSlice);
    }
    for p in compared_params(t, d) {
        bound(p, Bound::PartialEq, d)?;
    }
    Ok(())
}

/// `Eq`: `comparable`, and no f64 compared by value (an f64 may be NaN,
/// not equal to itself); a type parameter needs `Eq`.
pub fn comparable_total(t: &Type, d: &Defs) -> Result<(), Why> {
    if let Some(u) = holds_union(t, d) {
        return Err(Why::Union(u));
    }
    if crate::types::compares_raw(t, d) {
        return Err(Why::RawSlice);
    }
    for p in compared_params(t, d) {
        bound(p, Bound::Eq, d)?;
    }
    if crate::types::compares_f64(t, d) { Err(Why::NotOrdered) } else { Ok(()) }
}

/// The type parameters `==` on a `t` compares by value: in fields,
/// elements, payloads and the contents of `[dyn]`s, `box []`s and slices.
fn compared_params(t: &Type, d: &Defs) -> Vec<ParamId> {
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
            Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, _) => go(e, d, out, seen),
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
    let mut out = Vec::new();
    go(t, d, &mut out, &mut Vec::new());
    out
}

/// `PartialOrd`: what `<` accepts outside `unsafe`: integers, f64, and
/// sequences of an integer type (str, String, arrays, slices, `[dyn]`s,
/// `box []`s; a raw slice needs `unsafe`: `RawSlice`); a type parameter
/// needs `PartialOrd`. No struct, enum or sequence holding a parameter.
pub fn orderable(t: &Type, d: &Defs) -> Result<(), Why> {
    match t {
        Type::Param(p) => bound(*p, Bound::PartialOrd, d),
        Type::Int(_) | Type::F64 => Ok(()),
        Type::Slice(e, View::Raw) if e.is_int() => Err(Why::RawSlice),
        t if t.elem().is_some_and(|e| e.is_int()) => Ok(()),
        _ => Err(Why::NotOrdered),
    }
}

/// `Ord`: `orderable`, without f64 (NaN isn't ordered); a type parameter
/// needs `Ord`.
pub fn orderable_total(t: &Type, d: &Defs) -> Result<(), Why> {
    match t {
        Type::Param(p) => bound(*p, Bound::Ord, d),
        Type::F64 => Err(Why::NotOrdered),
        t => orderable(t, d),
    }
}

/// `Display`: what `print`, `os.eprint`, `format` and `append` to a
/// String accept at the top: any value (milestone P); a type parameter at
/// the top (or at the end of views and boxes) needs `Display`, one inside
/// a value `Debug` (`printable_inside`).
pub fn printable_top(t: &Type, d: &Defs) -> Result<(), Why> {
    match t {
        Type::Param(p) => bound(*p, Bound::Display, d),
        Type::Ptr(e, View::Mut | View::Const | View::Own) => printable_top(e, d),
        t => printable_inside(t, d),
    }
}

/// `Debug`: a value printed inside another (`print(Some(x))`, a struct's
/// field, `assert_eq`'s values, an `Err(e)` that `unwrap` prints): any
/// value; a type parameter needs `Debug`. Behind a raw pointer or in a
/// function type nothing is printed.
pub fn printable_inside(t: &Type, d: &Defs) -> Result<(), Why> {
    fn go(t: &Type, d: &Defs, seen: &mut Vec<Type>) -> Result<(), Why> {
        if seen.contains(t) {
            return Ok(());
        }
        match t {
            Type::Param(p) => bound(*p, Bound::Debug, d),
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

/// Does type `t` have an implementation of the program's trait `b`
/// (milestone W): an `impl` for its head (whose bounds its arguments must
/// meet).
pub fn implements(t: &Type, b: Bound, d: &Defs) -> Result<(), Why> {
    match d.traits.impl_for(b, t, d) {
        Some(_) => Ok(()),
        None => Err(Why::NoImpl),
    }
}
