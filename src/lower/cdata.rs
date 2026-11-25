//! The code of C unions and bitfields (milestone Q2; types.rs `c_layout`
//! lays them out, check/cdata.rs checks their uses).
//!
//! A union's LLVM type is its bytes, `%union.U = type <{ [N x i8] }>`
//! (explicit, types.rs `struct_elems`), every field at element 0, so a
//! field's address is the union's and it is loaded and stored as its own
//! type; an alloca or global gets the union's alignment (`align_suffix`).
//! A struct with bitfields is explicit too, its bitfields' bytes in the
//! padding. A bitfield is read by loading the 1 to 8 bytes that hold it as
//! one integer (little-endian on both targets), shifting and masking (or
//! sign-extending), and written by loading them, clearing its bits and
//! or-ing the new value in: only the bytes holding the bitfield are
//! touched, so a neighbouring ordinary field is never rewritten. A union
//! or bitfield struct literal is zeroed before its fields are stored, and a
//! constant one is written with its bytes.

use super::*;
use crate::types::BitPlace;

/// The low `w` bits set.
fn mask(w: u32) -> u64 {
    if w >= 64 { u64::MAX } else { (1u64 << w) - 1 }
}

/// What reading or writing a bitfield needs (`Module::bit_access`).
pub(super) struct BitAccess {
    bp: BitPlace,
    /// The field's type: an integer type or bool.
    ft: Type,
    /// The alignment its bytes' accesses may claim.
    align: u128,
}

/// The pointer to a bitfield's bytes.
fn bit_ptr(a: &BitAccess, base: &str, val: &mut dyn FnMut(String) -> String) -> String {
    if a.bp.byte == 0 { base.to_string() } else { val(format!("getelementptr inbounds i8, ptr {base}, i64 {}", a.bp.byte)) }
}

/// The IR reading a bitfield of the struct at `base`: its value as the
/// field's type (`val` emits an instruction and names its result).
pub(super) fn bit_read(a: &BitAccess, base: &str, volatile: bool, val: &mut dyn FnMut(String) -> String) -> String {
    let (bp, al) = (&a.bp, a.align);
    let p = bit_ptr(a, base, val);
    let k = bp.bytes * 8;
    let vol = if volatile { "volatile " } else { "" };
    let x = val(format!("load {vol}i{k}, ptr {p}, align {al}"));
    let signed = matches!(a.ft, Type::Int(it) if it.signed());
    let r = if signed {
        let up = k - bp.shift - bp.width;
        let l = if up > 0 { val(format!("shl i{k} {x}, {up}")) } else { x };
        if k > bp.width { val(format!("ashr i{k} {l}, {}", k - bp.width)) } else { l }
    } else {
        let r = if bp.shift > 0 { val(format!("lshr i{k} {x}, {}", bp.shift)) } else { x };
        if bp.width < k { val(format!("and i{k} {r}, {}", const_int(k, mask(bp.width)))) } else { r }
    };
    let (to, ext) = match a.ft {
        Type::Bool => (1, "zext"),
        Type::Int(it) => (it.bits(), if it.signed() { "sext" } else { "zext" }),
        _ => unreachable!("a bitfield is an integer or a bool"),
    };
    match to.cmp(&k) {
        std::cmp::Ordering::Less => val(format!("trunc i{k} {r} to i{to}")),
        std::cmp::Ordering::Greater => val(format!("{ext} i{k} {r} to i{to}")),
        std::cmp::Ordering::Equal => r,
    }
}

/// The IR writing `v` (of the field's type) to a bitfield of the struct at
/// `base`: its bits replaced, the rest of its bytes kept; a value too wide
/// is cut to the field's bits, as in C. Returns the final store.
pub(super) fn bit_write(a: &BitAccess, base: &str, v: &str, volatile: bool, val: &mut dyn FnMut(String) -> String) -> String {
    let (bp, al) = (&a.bp, a.align);
    let p = bit_ptr(a, base, val);
    let k = bp.bytes * 8;
    let from = match a.ft {
        Type::Bool => 1,
        Type::Int(it) => it.bits(),
        _ => unreachable!("a bitfield is an integer or a bool"),
    };
    let vz = match from.cmp(&k) {
        std::cmp::Ordering::Less => val(format!("zext i{from} {v} to i{k}")),
        std::cmp::Ordering::Greater => val(format!("trunc i{from} {v} to i{k}")),
        std::cmp::Ordering::Equal => v.to_string(),
    };
    let vm = if bp.width < k { val(format!("and i{k} {vz}, {}", const_int(k, mask(bp.width)))) } else { vz };
    let vs = if bp.shift > 0 { val(format!("shl i{k} {vm}, {}", bp.shift)) } else { vm };
    let vol = if volatile { "volatile " } else { "" };
    let old = val(format!("load {vol}i{k}, ptr {p}, align {al}"));
    let keep = !(mask(bp.width) << bp.shift) & mask(k);
    let kept = val(format!("and i{k} {old}, {}", const_int(k, keep)));
    let new = val(format!("or i{k} {kept}, {vs}"));
    format!("store {vol}i{k} {new}, ptr {p}, align {al}")
}

impl Module<'_> {
    /// Field `i` of the struct of type `t` if it is a bitfield: how to
    /// reach it in a struct at an address aligned to the struct's type, or
    /// not (`under`, milestone H).
    pub(super) fn bit_access(&self, t: &Type, i: usize, under: bool) -> Option<BitAccess> {
        let Type::Struct(sid) = t else { return None };
        let d = self.prog.defs();
        let def = &self.prog.structs[*sid];
        let bp = crate::types::bit_place(def, i, &d)?;
        let sa = crate::types::struct_layout(def, &d).1;
        let align = if under { 1 } else if bp.byte == 0 { sa } else { sa.min(1 << bp.byte.trailing_zeros()) };
        Some(BitAccess { bp, ft: def.fields[i].1.clone(), align })
    }

    /// The bytes of a constant (a folded global value) of a type a union
    /// may hold: plain data (src/cdata.rs `union_fields`), little-endian.
    fn const_bytes(&self, e: &hir::Expr, out: &mut [u8]) {
        let d = self.prog.defs();
        let le = |v: u64, out: &mut [u8]| {
            for (k, b) in out.iter_mut().enumerate().take(8) {
                *b = (v >> (8 * k)) as u8;
            }
        };
        match &e.kind {
            H::Int(v) | H::Float(v) => le(*v, out),
            H::Bool(b) => out[0] = *b as u8,
            H::Null => {}
            H::Cast(x) => self.const_bytes(x, out),
            H::Variant(id, vi, _) => le(self.prog.enums[*id].variants[*vi].value as i64 as u64, out),
            H::ArrayLit(xs) => {
                let n = e.ty.elem().map_or(0, |t| crate::types::size_align(&t, &d).0 as usize);
                for (k, x) in xs.iter().enumerate() {
                    self.const_bytes(x, &mut out[k * n..(k + 1) * n]);
                }
            }
            H::ArrayRepeat(x, count) => {
                let n = crate::types::size_align(&x.ty, &d).0 as usize;
                for k in 0..*count as usize {
                    self.const_bytes(x, &mut out[k * n..(k + 1) * n]);
                }
            }
            H::StructLit(fields) => {
                let Type::Struct(sid) = e.ty else { return };
                let def = &self.prog.structs[sid];
                let offsets = crate::types::field_offsets(def, &d);
                for (i, x) in fields {
                    if let Some(bp) = crate::types::bit_place(def, *i, &d) {
                        let v = match x.kind {
                            H::Int(v) => v,
                            H::Bool(b) => b as u64,
                            _ => 0,
                        };
                        let bits = (v & mask(bp.width)) << bp.shift;
                        let at = bp.byte as usize;
                        for (k, b) in out[at..at + bp.bytes as usize].iter_mut().enumerate() {
                            *b |= (bits >> (8 * k)) as u8;
                        }
                        continue;
                    }
                    let at = offsets[*i] as usize;
                    let n = crate::types::size_align(&x.ty, &d).0 as usize;
                    self.const_bytes(x, &mut out[at..at + n]);
                }
            }
            _ => debug_assert!(false, "a union's constant holds plain data"),
        }
    }

    /// The LLVM constant of a union or of a struct with bitfields (a
    /// folded global value): its bytes, for a union; for a struct its
    /// ordinary fields' constants and the bitfields' bytes in the padding.
    pub(super) fn c_laid_const(&mut self, sid: usize, fields: &[(usize, hir::Expr)]) -> String {
        let d = self.prog.defs();
        let def = self.prog.structs[sid].clone();
        let size = crate::types::struct_layout(&def, &d).0 as usize;
        let mut bytes = vec![0u8; size];
        let lit = hir::Expr { kind: H::StructLit(fields.to_vec()), ty: Type::Struct(sid), span: crate::diag::Span::new(0, 0) };
        if def.union {
            self.const_bytes(&lit, &mut bytes);
            return format!("<{{ {} }}>", byte_array(&bytes));
        }
        // Only the bitfields' bits go in the bytes; the ordinary fields
        // are elements of their own.
        let bitfields: Vec<(usize, hir::Expr)> = fields.iter().filter(|(i, _)| def.bit_width(*i).is_some()).cloned().collect();
        self.const_bytes(&hir::Expr { kind: H::StructLit(bitfields), ..lit }, &mut bytes);
        let (elems, _) = crate::types::struct_elems(&def, &d);
        let offsets = crate::types::field_offsets(&def, &d);
        let plain: Vec<usize> = (0..def.fields.len()).filter(|&i| def.bit_width(i).is_none()).collect();
        let mut plain_iter = plain.iter();
        let mut at = 0usize;
        let mut parts = Vec::new();
        for e in &elems {
            match e {
                Some(k) => {
                    parts.push(byte_array(&bytes[at..at + *k as usize]));
                    at += *k as usize;
                }
                None => {
                    let i = *plain_iter.next().expect("an element per ordinary field");
                    let x = fields.iter().find(|(j, _)| *j == i).map(|(_, x)| x.clone());
                    let ft = def.fields[i].1.clone();
                    let v = x.map_or_else(|| "zeroinitializer".to_string(), |x| self.const_val(&x));
                    parts.push(format!("{} {v}", self.llty(&ft)));
                    at = offsets[i] as usize + crate::types::size_align(&ft, &d).0 as usize;
                }
            }
        }
        format!("<{{ {} }}>", parts.join(", "))
    }
}

/// `[N x i8]` and its bytes as an LLVM constant.
fn byte_array(bytes: &[u8]) -> String {
    if bytes.iter().all(|&b| b == 0) {
        format!("[{} x i8] zeroinitializer", bytes.len())
    } else {
        format!("[{} x i8] c\"{}\"", bytes.len(), escape_bytes(bytes))
    }
}

impl<'a> FnLower<'a, '_> {
    /// Read bitfield `i` of the struct of type `t` at `base`.
    pub(super) fn bit_load(&mut self, t: &Type, base: &str, i: usize, volatile: bool) -> Val {
        let a = self.m.bit_access(t, i, self.under.contains(base)).expect("a bitfield");
        Val::S(bit_read(&a, base, volatile, &mut |s| self.val(s)))
    }

    /// Write `v` to bitfield `i` of the struct of type `t` at `base`.
    pub(super) fn bit_store(&mut self, t: &Type, base: &str, i: usize, v: &str, volatile: bool) {
        let a = self.m.bit_access(t, i, self.under.contains(base)).expect("a bitfield");
        let st = bit_write(&a, base, v, volatile, &mut |s| self.val(s));
        self.emit(st);
    }

    /// Zero the value of type `t` at `addr` (a union or bitfield struct
    /// literal, before its fields are stored).
    pub(super) fn zero(&mut self, t: &Type, addr: &str) {
        self.need_decl("declare void @llvm.memset.p0.i64(ptr, i8, i64, i1)");
        let size = self.size_of(t);
        self.emit(format!("call void @llvm.memset.p0.i64(ptr {addr}, i8 0, i64 {size}, i1 false)"));
    }
}
