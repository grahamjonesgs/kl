//! C unions and bitfields (milestone Q2): the rules for their declarations
//! (called from names.rs while the structs' fields are resolved). Their
//! layout is types.rs `c_layout`; their checking check/cdata.rs; their
//! code lower/cdata.rs.
//!
//! `union U { a: i32, b: f64 }` is Rust's: a struct in the struct table
//! (`StructDef::union`) whose fields all start at offset 0. Its fields hold
//! plain data (as a packed struct's, but no function values: Kl's have no
//! C type, and a union's constant is written as bytes). Reading a field is
//! `unsafe`, writing one is safe.
//!
//! A bitfield is `name: T bits N` in a struct or union (C's `T name : N;`):
//! T an integer type (its size is C's storage unit, its signedness the
//! field's) or bool, N from 1 to T's bits (1 for bool). `_: T bits N` is an
//! unnamed one (C's `T : N;`), padding only, and `_: T bits 0` C's
//! zero-width one, which moves the next field to T's next aligned unit.

use crate::ast;
use crate::diag::{Diag, Diags};
use crate::names::Globals;
use crate::types::{Type, View};

/// The width of the bitfield `f` of type `t` (milestone Q2), checked: T an
/// integer type or bool, N at most T's bits (1 for bool), and not 0 for a
/// named one. None after an error.
pub fn bit_width(g: &Globals, owner: &str, f: &ast::FieldDecl, t: &Type, n: u128, diags: &mut Diags) -> Option<u32> {
    let (_, span) = f.bits?;
    let named = f.name.name != "_";
    let what = if named { format!("the bitfield `{owner}.{}`", f.name.name) } else { "an unnamed bitfield".to_string() };
    let max = match t {
        Type::Int(i) => i.bits() as u128,
        Type::Bool => 1,
        Type::Error => return None,
        t => {
            diags.push(
                Diag::error(f.ty.span, format!("{what} must have an integer type or bool, not {}", g.show(t)))
                    .note(None, "a bitfield is C's `T name : N;`: T is an integer type (`unsigned x : 3;` is `x: u32 bits 3`) or C's `_Bool`"),
            );
            return None;
        }
    };
    if n > max {
        let unit = if max == 1 { "bit" } else { "bits" };
        diags.push(
            Diag::error(span, format!("{what} is {n} bits wide, but its type {} has only {max} {unit}", g.show(t)))
                .note(None, "a bitfield lies within its type's storage unit, as in C"),
        );
        return None;
    }
    // A literal too large for 64 bits was reported by the lexer, which
    // gives 0 for it: not a zero width (the review of Q2, n4).
    if n == 0 && diags.list.iter().any(|d| !d.warning && d.span.lo >= span.lo && d.span.hi <= span.hi) {
        return None;
    }
    if n == 0 && named {
        diags.push(
            Diag::error(span, format!("{what} is 0 bits wide: only an unnamed bitfield can be"))
                .note(None, "a zero-width bitfield (C's `T : 0;`) moves the next field to the next unit of T; it holds no value")
                .help(format!("write `_: {} bits 0`", g.show(t))),
        );
        return None;
    }
    Some(n as u32)
}

/// The fields of union `id` (milestone Q2): plain data, as C's union
/// holds (integers, f64, bools, C-like enums, raw pointers, and arrays,
/// structs and unions of those); no owners, views, strings, tagged unions
/// or `Option`s, which a union can't tell apart from the other fields'
/// bytes; no function values (Kl's have no C type). A union needs a field.
pub fn union_fields(g: &Globals, id: usize, s: &ast::StructDecl, diags: &mut Diags) {
    fn plain(t: &Type, g: &Globals, seen: &mut Vec<usize>) -> Result<(), String> {
        match t {
            Type::Int(_) | Type::F64 | Type::Bool | Type::Enum(_) | Type::Ptr(_, View::Raw) | Type::Error => Ok(()),
            // (A union can't be generic, milestone U.)
            Type::Param(_) => Err("a type parameter may stand for any type".into()),
            Type::Formatter => Err("a `Formatter` is no value".into()),
            Type::Array(e, _) => plain(e, g, seen),
            Type::Struct(sid) => {
                if seen.contains(sid) {
                    return Ok(());
                }
                let def = &g.structs[*sid];
                if def.tuple {
                    return Err("a tuple has no C layout".into());
                }
                if def.generic.is_some() {
                    return Err("a range has no C layout".into());
                }
                seen.push(*sid);
                for (n, f) in &def.fields {
                    plain(f, g, seen).map_err(|why| format!("its field `{n}` is {}: {why}", g.show(f)))?;
                }
                seen.pop();
                Ok(())
            }
            Type::Fn(..) => Err("a function value has no C type".into()),
            Type::Tagged(_) => Err("an enum whose variants hold values (a tagged union, `Option`, `Result`) isn't plain data".into()),
            Type::Ptr(_, View::Own) | Type::Slice(_, View::Own) | Type::Dyn(_) | Type::String => Err("an owner of heap memory can't be in a union".into()),
            Type::Str | Type::Slice(..) => Err("a str or slice can't be in a union".into()),
            Type::Ptr(..) => Err("a view can't be in a union (use a raw pointer, `*raw T`)".into()),
            Type::DynPtr(_, View::Own) => Err("an owner of heap memory can't be in a union".into()),
            Type::DynPtr(..) | Type::Erased(_) => Err("a view can't be in a union (use a raw pointer, `*raw T`)".into()),
            Type::Unit | Type::Never => Err("it has no value".into()),
        }
    }
    let def = &g.structs[id];
    if def.fields.is_empty() {
        diags.push(
            Diag::error(s.name.span, format!("the union `{}` has no fields", def.name)).note(None, "a union holds one of its fields at a time, so it needs at least one (as in Rust and C)"),
        );
        return;
    }
    for (k, (n, t)) in def.fields.iter().enumerate() {
        if let Err(why) = plain(t, g, &mut vec![id]) {
            let span = s.fields.iter().filter(|f| f.name.name != "_" || f.bits.is_none()).nth(k).map_or(s.name.span, |f| f.ty.span);
            diags.push(
                Diag::error(span, format!("the union `{}` can't hold the field `{n}` of type {}: {why}", def.name, g.show(t)))
                    .note(None, "a union's fields share their bytes, so they hold plain data: integers, f64, bools, C-like enums, raw pointers, and arrays, structs and unions of those"),
            );
        }
    }
}

/// A union or a struct with bitfields can't be `#[repr(packed)]`
/// (milestone Q2): C's packed bitfields follow other rules.
pub fn packed_bits(g: &Globals, id: usize, s: &ast::StructDecl, diags: &mut Diags) {
    let def = &g.structs[id];
    if def.packed.is_some() && def.has_bits() {
        let at = s.fields.iter().find_map(|f| f.bits.map(|b| b.1)).unwrap_or(s.name.span);
        let what = if def.union { "union" } else { "struct" };
        diags.push(
            Diag::error(at, format!("the packed {what} `{}` can't have bitfields", def.name))
                .note(None, "C compilers lay out packed bitfields bit after bit, with rules of their own, which klc doesn't follow"),
        );
    }
}
