//! Checking C unions and bitfields (milestone Q2; src/cdata.rs has the
//! rules for their declarations, types.rs `c_layout` their layout).
//!
//! - Reading a union's field is `unsafe` (Rust's rule: the bytes may be
//!   another field's), and so is `&u.f` (a view of a field another write
//!   may reinterpret); `u.f = v` alone is safe. A union literal names
//!   exactly one field. Unions have no `==` or ordering, and no struct
//!   patterns.
//! - A bitfield reads as its type (sign-extended when signed) and is
//!   written masked into place, as C does (a value too wide is truncated);
//!   a literal that doesn't fit is an error. It has no address (`&s.f`,
//!   `offset_of`), and patterns don't name it.

use super::*;

impl FnChecker<'_> {
    /// Is `t` a union (milestone Q2)?
    pub(super) fn is_union(&self, t: &Type) -> bool {
        matches!(t, Type::Struct(id) if self.g.structs[*id].union)
    }

    /// `e`, a field access just checked: reading a union's field needs
    /// `unsafe`, unless it is the place `u.f = v` writes (`store`).
    pub(super) fn union_access(&mut self, e: &hir::Expr, field: &ast::Ident, store: bool) {
        let H::Field(b, _) = &e.kind else { return };
        let Type::Struct(id) = b.ty else { return };
        if !self.g.structs[id].union || store {
            return;
        }
        if self.unsafe_depth > 0 {
            self.unsafe_used += 1;
            return;
        }
        let name = self.g.structs[id].name.clone();
        self.diags.push(
            Diag::error(field.span, format!("using the field `{}` of the union `{name}` needs an `unsafe` block", field.name))
                .note(None, "a union's fields share their bytes, so reading one (or pointing to it) may see another field's value; only writing one (`u.f = v`) is safe")
                .help("write the use inside `unsafe { ... }`, where knowing which field was written last is up to you"),
        );
    }

    /// The struct and field of `e` if it is a bitfield (milestone Q2).
    pub(super) fn bitfield_of(&self, e: &hir::Expr) -> Option<(usize, usize)> {
        let H::Field(b, i) = &e.kind else { return None };
        let Type::Struct(id) = b.ty else { return None };
        self.g.structs[id].bit_width(*i).map(|_| (id, *i))
    }

    /// `v`, a value written to the bitfield `i` of struct `id`: a literal
    /// must fit in its width (a run-time value is truncated, as in C).
    pub(super) fn bit_fits(&mut self, id: usize, i: usize, v: &hir::Expr) {
        let (H::Int(bits), Type::Int(t)) = (&v.kind, &v.ty) else { return };
        let Some(w) = self.g.structs[id].bit_width(i) else { return };
        let n = if t.signed() { (*bits as i64) as i128 } else { *bits as i128 };
        let (lo, hi) = if t.signed() { (-(1i128 << (w - 1)), (1i128 << (w - 1)) - 1) } else { (0, (1i128 << w) - 1) };
        if n < lo || n > hi {
            let def = &self.g.structs[id];
            let (sname, fname) = (def.name.clone(), def.fields[i].0.clone());
            self.diags.push(
                Diag::error(v.span, format!("{n} doesn't fit in the bitfield `{sname}.{fname}` ({w} {} of {}: {lo}..={hi})", if w == 1 { "bit" } else { "bits" }, t.name()))
                    .note(None, "a value that doesn't fit is cut to the field's bits, as in C; a literal that doesn't is surely a mistake"),
            );
        }
    }

    /// `&s.f` of a bitfield (milestone Q2): refused, as in C. True when it
    /// is one (reported).
    pub(super) fn bitfield_no_view(&mut self, p: &hir::Expr, span: Span, what: &str) -> bool {
        let Some((id, i)) = self.bitfield_of(p) else { return false };
        let def = &self.g.structs[id];
        let msg = format!("can't {what} the bitfield `{}.{}`: it has no address", def.name, def.fields[i].0);
        self.diags.push(Diag::error(span, msg).note(None, "a bitfield is some of the bits of a byte or more, as in C").help("copy its value into a variable, and use that"));
        true
    }

    /// Does a value of type `t` hold a union by value (in a field, an
    /// element or a variant)? Such values have no `==`.
    pub(super) fn holds_union(&self, t: &Type) -> Option<String> {
        fn go(c: &FnChecker<'_>, t: &Type, seen: &mut Vec<Type>) -> Option<String> {
            if seen.contains(t) {
                return None;
            }
            match t {
                Type::Struct(id) if c.g.structs[*id].union => Some(c.g.structs[*id].name.clone()),
                Type::Struct(id) => {
                    seen.push(t.clone());
                    c.g.structs[*id].fields.iter().find_map(|(_, f)| go(c, f, seen))
                }
                Type::Tagged(id) => {
                    seen.push(t.clone());
                    c.g.enums[*id].variants.iter().find_map(|v| v.fields.iter().find_map(|f| go(c, f, seen)))
                }
                Type::Array(e, _) | Type::Slice(e, _) | Type::Dyn(e) => go(c, e, seen),
                _ => None,
            }
        }
        go(self, t, &mut Vec::new())
    }

    /// `==`, `!=` or an ordering of values of type `t` holding a union:
    /// refused (as in Rust: which field would it compare?). True when
    /// reported.
    pub(super) fn union_compare(&mut self, t: &Type, op: &str, span: Span) -> bool {
        let Some(u) = self.holds_union(t) else { return false };
        let what = if self.is_union(t) { format!("the union `{u}`") } else { format!("{}, which holds the union `{u}`", self.show(t)) };
        self.diags.push(
            Diag::error(span, format!("`{op}` can't compare {what}"))
                .note(None, "a union doesn't know which of its fields it holds, so there is nothing to compare (as in Rust)")
                .help("compare the field you know it holds, in `unsafe`"),
        );
        true
    }
}
