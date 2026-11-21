//! Devices: memory-mapped registers and their bit fields (`device` blocks).
//!
//! A register is a 64-bit doubleword at an 8-byte aligned address. It has
//! a read and/or a write side, each with an integer value type and a width
//! in bits (`RW u16`, `RW u12`, or `W u16, R u32` when the two differ), or
//! no value type at all (a register used only through its fields, or a
//! `trigger`). This module resolves the declarations; the checker
//! (check.rs) checks accesses and lowering (lower.rs) emits them.

use std::collections::HashMap;

use crate::ast::{self, Mode};
use crate::diag::{Diag, Diags, Span};
use crate::types::{IntTy, Type};

/// Index into `Globals::regs` (and `hir::Program::regs`).
pub type RegId = usize;

#[derive(Clone, Debug)]
pub struct DeviceDef {
    pub name: String,
    /// The device's registers, in declaration order.
    pub regs: Vec<RegId>,
    /// Its interrupt sources (`interrupt tick = 0;`).
    pub irqs: Vec<IrqDef>,
}

/// KlaussCPU's interrupt controller has sources 0 to 3 (CPU_ARCHITECTURE.md
/// §13.1): the timer, the blitter, Ethernet/SD and VGA vsync.
pub const IRQ_SOURCES: u128 = 4;

/// An interrupt source declared in a device.
#[derive(Clone, Debug)]
pub struct IrqDef {
    pub name: String,
    /// `Device.name`, for messages.
    pub full_name: String,
    /// The source number (bit of INT_MASK, INT_VECn).
    pub source: u32,
    /// The register and value written when a handler starts, for a
    /// level-triggered source that needs it (`ack Blit.status = 2`).
    pub ack: Option<(RegId, u64)>,
    pub span: Span,
}

/// What a field's `as E` names: the enum's type, tag type, tag values and
/// name. None after an error (reported).
pub type FieldEnum = Option<(Type, IntTy, Vec<i128>, String)>;
/// Resolves the type after a field's `as`.
pub type EnumResolver<'a> = &'a dyn Fn(&ast::TypeExpr, &mut Diags) -> FieldEnum;

/// One side (read or write) of a register: its value type and width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// The value type: the smallest integer type that holds `width` bits,
    /// or the type written (`i32`).
    pub ty: IntTy,
    /// Bits that matter (1 to 64). A value is written with only these
    /// bits, and a read gives only these.
    pub width: u32,
}

#[derive(Clone, Debug)]
pub struct RegDef {
    /// `Device.reg`, for messages and the runtime.
    pub full_name: String,
    pub name: String,
    pub addr: u64,
    /// May it be read / written? (`R`, `W`, `RW`.)
    pub readable: bool,
    pub writable: bool,
    /// The value types; None for a side without one (fields only, or a
    /// trigger).
    pub read: Option<Side>,
    pub write: Option<Side>,
    /// A read has a side effect (pops a FIFO, say).
    pub consuming: bool,
    /// Any write acts; the value is irrelevant (`Dev.reg.trigger()`).
    pub trigger: bool,
    /// The compiler keeps a copy of the last value written; a field write
    /// starts from the copy instead of reading the register.
    pub shadowed: bool,
    /// /dev/klausscpu-mmio allows it (klausscpu-linux programs may use it).
    pub linux: bool,
    /// The driver can wait in the kernel for it to change (KLMMIO_WAIT), so
    /// klausscpu-linux programs may `wait change` on it.
    pub waitable: bool,
    pub fields: Vec<FieldDef>,
}

#[derive(Clone, Debug)]
pub struct FieldDef {
    pub name: String,
    /// Lowest bit and number of bits.
    pub lo: u32,
    pub width: u32,
    /// bool for `bit N`, the smallest unsigned type for `bits HI..LO`, or
    /// the C-like enum after `as`.
    pub ty: Type,
}

impl RegDef {
    pub fn field(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name)
    }
}

/// The smallest unsigned type with at least `bits` bits.
pub fn uint_for(bits: u32) -> IntTy {
    match bits {
        0..=8 => IntTy::U8,
        9..=16 => IntTy::U16,
        17..=32 => IntTy::U32,
        _ => IntTy::U64,
    }
}

/// A register's value type as written: `u8`..`u64`, `i8`..`i64`, or `uN`
/// (1 <= N <= 64) for an N-bit register.
fn resolve_side(te: &ast::TypeExpr, diags: &mut Diags) -> Option<Side> {
    if let ast::TypeExprKind::Name(n) = &te.kind {
        if let Some(t) = IntTy::from_name(n) {
            return Some(Side { ty: t, width: t.bits() });
        }
        if let Some(bits) = n.strip_prefix('u').and_then(|d| d.parse::<u32>().ok()).filter(|_| !n[1..].starts_with('0')) {
            if (1..=64).contains(&bits) {
                return Some(Side { ty: uint_for(bits), width: bits });
            }
            diags.error(te.span, format!("a register is 64 bits at most, so `{n}` is too wide"));
            return None;
        }
    }
    diags.push(
        Diag::error(te.span, "a register's value type must be an integer type")
            .note(None, "write `u8`..`u64` or `i8`..`i64`, or `uN` for an N-bit register (`RW u12`)"),
    );
    None
}

/// Resolve the `device` declarations. `enum_type` resolves the type after a
/// field's `as` (the checker's names are not built yet).
pub fn collect(
    decls: &[&ast::DeviceDecl],
    enum_type: EnumResolver,
    diags: &mut Diags,
) -> (Vec<DeviceDef>, Vec<RegDef>) {
    let mut devices = Vec::new();
    let mut regs: Vec<RegDef> = Vec::new();
    for d in decls {
        let (base, bspan) = d.base;
        let base = if base > u64::MAX as u128 {
            diags.error(bspan, "the base address is too large (more than 64 bits)");
            0
        } else {
            base as u64
        };
        if base % 8 != 0 {
            diags.error(bspan, format!("the base address 0x{base:X} isn't 8-byte aligned (registers are 64-bit doublewords)"));
        }
        let mut ids = Vec::new();
        let mut by_name: HashMap<&str, Span> = HashMap::new();
        let mut by_offset: HashMap<u128, (&str, Span)> = HashMap::new();
        for r in &d.regs {
            let n = r.name.name.as_str();
            if let Some(&prev) = by_name.get(n) {
                diags.push(
                    Diag::error(r.name.span, format!("register `{n}` is declared twice in `{}`", d.name.name))
                        .note(Some(prev), "first declared here"),
                );
                continue;
            }
            by_name.insert(n, r.name.span);
            let (off, ospan) = r.offset;
            if off % 8 != 0 {
                diags.error(ospan, format!("offset 0x{off:X} isn't a multiple of 8 (registers are 64-bit doublewords at 8-byte offsets)"));
            }
            if let Some(&(other, at)) = by_offset.get(&off) {
                diags.push(
                    Diag::error(ospan, format!("`{n}` and `{other}` are both at offset 0x{off:X}"))
                        .note(Some(at), format!("`{other}` is declared here")),
                );
            }
            by_offset.insert(off, (n, r.name.span));
            let addr = (base as u128).checked_add(off).filter(|a| *a <= u64::MAX as u128 - 7);
            let addr = match addr {
                Some(a) => a as u64,
                None => {
                    diags.error(ospan, "the register's address is beyond 64 bits");
                    0
                }
            };
            let reg = reg_def(d, r, addr, enum_type, diags);
            ids.push(regs.len());
            regs.push(reg);
        }
        devices.push(DeviceDef { name: d.name.name.clone(), regs: ids, irqs: Vec::new() });
    }
    // Interrupt sources, now that every register is known (an acknowledge
    // may name another device's register).
    for (di, d) in decls.iter().enumerate() {
        let mut irqs: Vec<IrqDef> = Vec::new();
        for q in &d.irqs {
            let n = &q.name.name;
            let full_name = format!("{}.{n}", d.name.name);
            if let Some(prev) = irqs.iter().find(|x| x.name == *n) {
                diags.push(
                    Diag::error(q.name.span, format!("interrupt `{full_name}` is declared twice"))
                        .note(Some(prev.span), "first declared here"),
                );
                continue;
            }
            if devices[di].regs.iter().any(|&r| regs[r].name == *n) {
                diags.error(q.name.span, format!("`{n}` is already a register of `{}`", d.name.name));
                continue;
            }
            let (src, sspan) = q.source;
            if src >= IRQ_SOURCES {
                diags.push(
                    Diag::error(sspan, format!("there is no interrupt source {src}"))
                        .note(None, "KlaussCPU's interrupt controller has sources 0 to 3 (timer, blitter, Ethernet/SD, VGA vsync)"),
                );
                continue;
            }
            let ack = q.ack.as_ref().and_then(|(dev, reg, val)| resolve_ack(&devices, &regs, dev, reg, *val, diags));
            irqs.push(IrqDef { name: n.clone(), full_name, source: src as u32, ack, span: q.name.span });
        }
        devices[di].irqs = irqs;
    }
    (devices, regs)
}

/// The register and value of an interrupt's `ack Dev.reg = V`, or None
/// (reported).
fn resolve_ack(
    devices: &[DeviceDef],
    regs: &[RegDef],
    dev: &ast::Ident,
    reg: &ast::Ident,
    (val, vspan): (u128, Span),
    diags: &mut Diags,
) -> Option<(RegId, u64)> {
    let Some(d) = devices.iter().find(|d| d.name == dev.name) else {
        diags.error(dev.span, format!("unknown device `{}`", dev.name));
        return None;
    };
    let Some(&r) = d.regs.iter().find(|&&r| regs[r].name == reg.name) else {
        let names: Vec<_> = d.regs.iter().map(|&r| regs[r].name.as_str()).collect();
        diags.push(
            Diag::error(reg.span, format!("device `{}` has no register `{}`", d.name, reg.name))
                .note(None, format!("its registers are: {}", names.join(", "))),
        );
        return None;
    };
    let def = &regs[r];
    if !def.writable {
        diags.error(reg.span, format!("`{}` is read-only, so it can't acknowledge an interrupt", def.full_name));
        return None;
    }
    let width = match def.write {
        Some(side) => side.width,
        None if def.trigger => 64,
        None => {
            diags.error(reg.span, format!("`{}` has no value type, so it can't be written as a whole", def.full_name));
            return None;
        }
    };
    if val > u64::MAX as u128 || (width < 64 && val >> width != 0) {
        diags.error(vspan, format!("{val} is too wide for the {width}-bit register `{}`", def.full_name));
        return None;
    }
    Some((r, val as u64))
}

fn reg_def(
    d: &ast::DeviceDecl,
    r: &ast::RegDecl,
    addr: u64,
    enum_type: EnumResolver,
    diags: &mut Diags,
) -> RegDef {
    let full_name = format!("{}.{}", d.name.name, r.name.name);
    let (mut readable, mut writable) = (false, false);
    let (mut read, mut write) = (None, None);
    for (mode, te, mspan) in &r.modes {
        let side = te.as_ref().and_then(|t| resolve_side(t, diags));
        let (want_r, want_w) = match mode {
            Mode::R => (true, false),
            Mode::W => (false, true),
            Mode::RW => (true, true),
        };
        if (want_r && readable) || (want_w && writable) {
            diags.error(*mspan, format!("`{full_name}` gives an access mode twice"));
            continue;
        }
        if want_r {
            readable = true;
            read = side;
        }
        if want_w {
            writable = true;
            write = side;
        }
    }
    let mut def = RegDef {
        full_name: full_name.clone(),
        name: r.name.name.clone(),
        addr,
        readable,
        writable,
        read,
        write,
        consuming: false,
        trigger: false,
        shadowed: false,
        linux: false,
        waitable: false,
        fields: Vec::new(),
    };
    for a in &r.attrs {
        let flag = match a.name.as_str() {
            "consuming" => &mut def.consuming,
            "trigger" => &mut def.trigger,
            "shadowed" => &mut def.shadowed,
            "linux" => &mut def.linux,
            "waitable" => &mut def.waitable,
            other => {
                diags.push(
                    Diag::error(a.span, format!("unknown register attribute `{other}`"))
                        .note(None, "the attributes are `consuming`, `trigger`, `shadowed`, `linux` and `waitable`"),
                );
                continue;
            }
        };
        if *flag {
            diags.error(a.span, format!("`{}` is given twice", a.name));
        }
        *flag = true;
    }
    let attr_span = |name: &str| r.attrs.iter().find(|a| a.name == name).map_or(r.name.span, |a| a.span);
    if def.consuming && !readable {
        diags.error(attr_span("consuming"), format!("`{full_name}` is `consuming` but can't be read"));
    }
    if def.waitable && (!readable || def.consuming) {
        let why = if readable { "reading it has a side effect (`consuming`)" } else { "it can't be read" };
        diags.error(attr_span("waitable"), format!("`{full_name}` is `waitable`, but {why}: waiting for a change reads it again and again"));
    }
    if def.shadowed && !writable {
        diags.error(attr_span("shadowed"), format!("`{full_name}` is `shadowed` but can't be written"));
    }
    if def.trigger {
        let span = attr_span("trigger");
        if readable {
            diags.error(span, format!("`{full_name}` is a `trigger` (any write acts), so it must be write-only (`W`)"));
        }
        if write.is_some() || !r.fields.is_empty() {
            diags.error(span, format!("a `trigger` register's value is ignored, so `{full_name}` can't have a value type or fields"));
        }
        if def.shadowed {
            diags.error(span, "a `trigger` register can't be `shadowed`");
        }
    }
    if let (Some(a), Some(b)) = (read, write)
        && a != b
        && !r.fields.is_empty()
    {
        diags.error(
            r.name.span,
            format!("`{full_name}` is read and written in different formats, so it can't have fields (they would mean different bits)"),
        );
    }
    // Fields live in the register's width: its value type's, else 64 bits.
    let width = read.or(write).map_or(64, |s| s.width);
    for f in &r.fields {
        if def.fields.iter().any(|g| g.name == f.name.name) {
            diags.error(f.name.span, format!("field `{}` is declared twice", f.name.name));
            continue;
        }
        if f.name.name == "trigger" {
            diags.error(f.name.span, "a field can't be called `trigger` (`.trigger()` writes a trigger register)");
        }
        if f.hi < f.lo {
            diags.error(f.span, format!("`bits {}..{}` must name the highest bit first (`bits {}..{}`)", f.hi, f.lo, f.lo, f.hi));
            continue;
        }
        if f.hi >= width {
            diags.error(f.span, format!("bit {} is outside `{full_name}`, which has {width} bits", f.hi));
            continue;
        }
        let fw = f.hi - f.lo + 1;
        let ty = match &f.ty {
            None if f.single => Type::Bool,
            None => Type::Int(uint_for(fw)),
            Some(te) => match enum_type(te, diags) {
                None => Type::Error,
                Some((t, tag, values, ename)) => {
                    if values.iter().any(|v| *v < 0 || *v >= 1i128 << fw) {
                        diags.error(te.span, format!("enum `{ename}` has values that don't fit the {fw}-bit field `{}`", f.name.name));
                    }
                    if tag.bits() < fw {
                        diags.error(te.span, format!("enum `{ename}`'s tag type {} is narrower than the {fw}-bit field", tag.name()));
                    }
                    t
                }
            },
        };
        for g in &def.fields {
            if f.lo < g.lo + g.width && g.lo < f.lo + fw {
                diags.error(f.span, format!("field `{}` overlaps field `{}`", f.name.name, g.name));
            }
        }
        def.fields.push(FieldDef { name: f.name.name.clone(), lo: f.lo, width: fw, ty });
    }
    def
}
