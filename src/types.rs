//! Kl's semantic types.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntTy {
    pub fn bits(self) -> u32 {
        match self {
            IntTy::I8 | IntTy::U8 => 8,
            IntTy::I16 | IntTy::U16 => 16,
            IntTy::I32 | IntTy::U32 => 32,
            IntTy::I64 | IntTy::U64 => 64,
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64)
    }

    pub fn name(self) -> &'static str {
        match self {
            IntTy::I8 => "i8",
            IntTy::I16 => "i16",
            IntTy::I32 => "i32",
            IntTy::I64 => "i64",
            IntTy::U8 => "u8",
            IntTy::U16 => "u16",
            IntTy::U32 => "u32",
            IntTy::U64 => "u64",
        }
    }

    pub fn from_name(s: &str) -> Option<IntTy> {
        Some(match s {
            "i8" => IntTy::I8,
            "i16" => IntTy::I16,
            "i32" => IntTy::I32,
            "i64" => IntTy::I64,
            "u8" => IntTy::U8,
            "u16" => IntTy::U16,
            "u32" => IntTy::U32,
            "u64" => IntTy::U64,
            _ => return None,
        })
    }

    /// Smallest and largest value, as i128 so both signednesses fit.
    pub fn range(self) -> (i128, i128) {
        let b = self.bits();
        if self.signed() {
            (-(1i128 << (b - 1)), (1i128 << (b - 1)) - 1)
        } else {
            (0, (1i128 << b) - 1)
        }
    }
}

/// What a pointer or slice is: a view that may be written through (`*T`,
/// `[]T`: Mut), a read-only view (`*const T`, `[]const T`: Const), an
/// owner of heap memory (`box T`, `box []T`: Own), or a raw pointer
/// (`*raw T`, `[]raw T`: Raw), which the compiler doesn't track. Only the
/// checker cares; the generated code is the same for all four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum View {
    Mut,
    Const,
    Own,
    Raw,
}

/// Index into `Program::structs`.
pub type StructId = usize;
/// Index into `Program::enums`.
pub type EnumId = usize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    Int(IntTy),
    Bool,
    /// A read-only byte slice: pointer + length.
    Str,
    /// `[N]T`, a value.
    Array(Box<Type>, u64),
    /// `[]T` or `[]const T`: pointer + length, a view of elements stored
    /// elsewhere; `box []T`, an owned heap slice; `[]raw T`, untracked.
    Slice(Box<Type>, View),
    Struct(StructId),
    /// `*T` or `*const T`: an address, or null (a view); `box T`, an owned
    /// heap object (from `alloc`); `*raw T`, untracked.
    Ptr(Box<Type>, View),
    /// `[dyn]T`: a growable array, a handle `{ data, len, cap }` to heap
    /// elements. Copies of the handle share the elements.
    Dyn(Box<Type>),
    /// The growable string builder: like `[dyn]u8`, with `append` that
    /// formats like `print`.
    String,
    /// `fn(A, B) -> R`: a pointer to a top-level function (no captures),
    /// or null. The result is Unit for `fn(A)`.
    Fn(Vec<Type>, Box<Type>),
    /// An enum whose variants carry no values (C-like): just the tag, an
    /// integer of the enum's tag type.
    Enum(EnumId),
    /// An enum with at least one variant carrying values (a tagged union):
    /// the tag and a payload area big enough for every variant, in memory.
    Tagged(EnumId),
    /// The type of statements and of functions that return nothing.
    Unit,
    /// The type of expressions that never produce a value (`return`,
    /// `break`, `loop` without `break`). Fits wherever any type is expected.
    Never,
    /// Stands in after an error, and matches anything, so one mistake
    /// doesn't cascade into many messages.
    Error,
}

pub const I64: Type = Type::Int(IntTy::I64);

impl Type {
    pub fn is_int(&self) -> bool {
        matches!(self, Type::Int(_))
    }

    pub fn int(&self) -> Option<IntTy> {
        match self {
            Type::Int(t) => Some(*t),
            _ => None,
        }
    }

    /// Error or Never: anything is acceptable where this was found.
    pub fn is_flexible(&self) -> bool {
        matches!(self, Type::Error | Type::Never)
    }

    /// Stored in memory and handled by address in the generated code
    /// (structs, arrays, slices, str), as opposed to a scalar in a register.
    pub fn is_aggregate(&self) -> bool {
        matches!(
            self,
            Type::Str
                | Type::Array(..)
                | Type::Slice(..)
                | Type::Struct(_)
                | Type::Dyn(_)
                | Type::String
                | Type::Tagged(_)
        )
    }

    /// The element type when indexing or iterating.
    pub fn elem(&self) -> Option<Type> {
        match self {
            Type::Array(t, _) | Type::Slice(t, _) | Type::Dyn(t) => Some((**t).clone()),
            Type::Str | Type::String => Some(Type::Int(IntTy::U8)),
            _ => None,
        }
    }

    /// A growable sequence: `[dyn]T` or String (same layout).
    pub fn is_growable(&self) -> bool {
        matches!(self, Type::Dyn(_) | Type::String)
    }

    pub fn contains_error(&self) -> bool {
        match self {
            Type::Error => true,
            Type::Array(t, _) | Type::Slice(t, _) | Type::Ptr(t, _) | Type::Dyn(t) => t.contains_error(),
            Type::Fn(ps, r) => ps.iter().any(Type::contains_error) || r.contains_error(),
            _ => false,
        }
    }

    /// A read-only view: `*const T` or `[]const T`.
    pub fn is_const_view(&self) -> bool {
        matches!(self, Type::Ptr(_, View::Const) | Type::Slice(_, View::Const))
    }

    /// A view: a pointer, slice or str that points into storage owned by
    /// something else (`*T`, `*const T`, `[]T`, `[]const T`, `str`). Views
    /// live only in parameters, local variables and temporaries (str also
    /// in storage, when it is static).
    pub fn is_view(&self) -> bool {
        matches!(self, Type::Ptr(_, View::Mut | View::Const) | Type::Slice(_, View::Mut | View::Const) | Type::Str)
    }

    /// `box T` or `box []T`.
    pub fn is_box(&self) -> bool {
        matches!(self, Type::Ptr(_, View::Own) | Type::Slice(_, View::Own))
    }

    /// `*raw T` or `[]raw T`.
    pub fn is_raw(&self) -> bool {
        matches!(self, Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw))
    }

    /// One of the four types that own heap memory directly: `box T`,
    /// `box []T`, `[dyn]T` and String (what `free` takes).
    pub fn is_owner(&self) -> bool {
        self.is_box() || self.is_growable()
    }

    /// The type with every `const` removed, at every depth: the generated
    /// code doesn't distinguish them.
    pub fn erase_const(&self) -> Type {
        match self {
            Type::Ptr(t, _) => Type::Ptr(Box::new(t.erase_const()), View::Mut),
            Type::Slice(t, _) => Type::Slice(Box::new(t.erase_const()), View::Mut),
            Type::Array(t, n) => Type::Array(Box::new(t.erase_const()), *n),
            Type::Dyn(t) => Type::Dyn(Box::new(t.erase_const())),
            Type::Fn(ps, r) => Type::Fn(ps.iter().map(Type::erase_const).collect(), Box::new(r.erase_const())),
            t => t.clone(),
        }
    }

    /// The enum of a C-like enum or a tagged union.
    pub fn enum_id(&self) -> Option<EnumId> {
        match self {
            Type::Enum(id) | Type::Tagged(id) => Some(*id),
            _ => None,
        }
    }
}

/// Does a value of type `t` own heap memory, so that copying it moves it?
/// The owners (`box T`, `box []T`, `[dyn]T`, String), and structs, enums
/// and arrays holding one.
pub fn owns(t: &Type, d: &Defs) -> bool {
    match t {
        t if t.is_owner() => true,
        Type::Array(e, _) => owns(e, d),
        Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| owns(f, d)),
        Type::Tagged(id) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| owns(f, d))),
        _ => false,
    }
}

/// The parameters a returned view may view (the one-input rule): the view
/// parameters through whose target the view's own target type can be
/// reached (through fields, elements and what owners hold; views can't be
/// stored, so nothing else leads further). None if `ret` isn't a view.
pub fn view_sources(params: &[Type], ret: &Type, d: &Defs) -> Option<Vec<usize>> {
    let target = match ret {
        Type::Ptr(t, View::Mut | View::Const) | Type::Slice(t, View::Mut | View::Const) => (**t).clone(),
        Type::Str => Type::Int(IntTy::U8),
        _ => return None,
    };
    let pointee = |t: &Type| match t {
        Type::Ptr(e, View::Mut | View::Const) | Type::Slice(e, View::Mut | View::Const) => Some((**e).clone()),
        Type::Str => Some(Type::Int(IntTy::U8)),
        _ => None,
    };
    Some((0..params.len()).filter(|&i| pointee(&params[i]).is_some_and(|p| reaches(&p, &target, d, &mut Vec::new()))).collect())
}

/// Can a place of type `from` hold (or be) a `to`?
fn reaches(from: &Type, to: &Type, d: &Defs, seen: &mut Vec<Type>) -> bool {
    if from.erase_const() == to.erase_const() || from.is_flexible() || to.is_flexible() {
        return true;
    }
    if seen.contains(from) {
        return false;
    }
    seen.push(from.clone());
    match from {
        Type::Array(e, _) | Type::Dyn(e) | Type::Ptr(e, View::Own) | Type::Slice(e, View::Own) => reaches(e, to, d, seen),
        Type::String => reaches(&Type::Int(IntTy::U8), to, d, seen),
        Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| reaches(f, to, d, seen)),
        Type::Tagged(id) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| reaches(f, to, d, seen))),
        _ => false,
    }
}

/// The largest value klc accepts (1 TiB). Bigger types can't be allocated
/// anyway, and LLVM's size arithmetic overflows near 2^63 bytes.
pub const MAX_SIZE: u128 = 1 << 40;

/// Size and alignment in bytes, the same on both targets (LP64, natural
/// alignment). Saturates far above MAX_SIZE.
pub fn size_align(t: &Type, d: &Defs) -> (u128, u128) {
    match t {
        Type::Int(i) => (i.bits() as u128 / 8, i.bits() as u128 / 8),
        Type::Bool => (1, 1),
        Type::Ptr(..) | Type::Fn(..) => (8, 8),
        Type::Str | Type::Slice(..) => (16, 8),
        Type::Dyn(_) | Type::String => (24, 8),
        Type::Array(e, n) => {
            let (s, a) = size_align(e, d);
            ((s * *n as u128).min(HUGE), a)
        }
        Type::Struct(id) => record_layout(d.structs[*id].fields.iter().map(|(_, t)| t), d),
        Type::Enum(id) => {
            let b = d.enums[*id].tag.bits() as u128 / 8;
            (b, b)
        }
        Type::Tagged(id) => {
            let e = &d.enums[*id];
            let tag = e.tag.bits() as u128 / 8;
            let (psize, palign) = e.payload_layout(d);
            let align = palign.max(tag);
            let size = (tag.div_ceil(palign) * palign + psize).min(HUGE);
            (size.div_ceil(align) * align, align)
        }
        Type::Unit | Type::Never | Type::Error => (0, 1),
    }
}

const HUGE: u128 = 1 << 100;

/// Size and alignment of a struct (or a variant's payload) with these
/// fields in order, as LLVM lays out a non-packed struct type.
pub fn record_layout<'t>(fields: impl Iterator<Item = &'t Type>, d: &Defs) -> (u128, u128) {
    let (mut size, mut align) = (0u128, 1u128);
    for f in fields {
        let (s, a) = size_align(f, d);
        size = (size.div_ceil(a) * a + s).min(HUGE);
        align = align.max(a);
    }
    (size.div_ceil(align) * align, align)
}

/// The type definitions that types refer to by id.
#[derive(Clone, Copy)]
pub struct Defs<'a> {
    pub structs: &'a [StructDef],
    pub enums: &'a [EnumDef],
}

#[derive(Clone, Debug)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<(String, Type)>,
}

#[derive(Clone, Debug)]
pub struct EnumDef {
    pub name: String,
    /// The tag's integer type (`enum E: u8 { ... }`; i64 by default).
    pub tag: IntTy,
    pub variants: Vec<VariantDef>,
    /// Some variant carries values: a tagged union (`Type::Tagged`), else
    /// C-like (`Type::Enum`).
    pub tagged: bool,
}

#[derive(Clone, Debug)]
pub struct VariantDef {
    pub name: String,
    /// The tag value (fits the tag type).
    pub value: i128,
    /// The values the variant carries, in order (empty for none).
    pub fields: Vec<Type>,
}

impl EnumDef {
    /// The enum's type.
    pub fn ty(&self, id: EnumId) -> Type {
        if self.tagged { Type::Tagged(id) } else { Type::Enum(id) }
    }

    /// Size and alignment of the payload area: the largest payload, aligned
    /// for the most aligned one.
    pub fn payload_layout(&self, d: &Defs) -> (u128, u128) {
        let (mut size, mut align) = (0u128, 1u128);
        for v in &self.variants {
            let (s, a) = record_layout(v.fields.iter(), d);
            size = size.max(s);
            align = align.max(a);
        }
        (size.div_ceil(align) * align, align)
    }
}

/// Formats types with struct and enum names, for messages.
pub struct TypeDisplay<'a> {
    pub ty: &'a Type,
    pub defs: Defs<'a>,
}

impl fmt::Display for TypeDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sub = |ty| TypeDisplay { ty, defs: self.defs };
        match self.ty {
            Type::Int(t) => write!(f, "{}", t.name()),
            Type::Bool => write!(f, "bool"),
            Type::Str => write!(f, "str"),
            Type::Array(t, n) => write!(f, "[{n}]{}", sub(t)),
            Type::Slice(t, View::Mut) => write!(f, "[]{}", sub(t)),
            Type::Slice(t, View::Const) => write!(f, "[]const {}", sub(t)),
            Type::Slice(t, View::Own) => write!(f, "box []{}", sub(t)),
            Type::Slice(t, View::Raw) => write!(f, "[]raw {}", sub(t)),
            Type::Struct(id) => write!(f, "{}", self.defs.structs[*id].name),
            Type::Enum(id) | Type::Tagged(id) => write!(f, "{}", self.defs.enums[*id].name),
            Type::Fn(ps, r) => {
                write!(f, "fn(")?;
                for (i, p) in ps.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", sub(p))?;
                }
                write!(f, ")")?;
                if **r != Type::Unit {
                    write!(f, " -> {}", sub(r))?;
                }
                Ok(())
            }
            Type::Ptr(t, View::Mut) => write!(f, "*{}", sub(t)),
            Type::Ptr(t, View::Const) => write!(f, "*const {}", sub(t)),
            Type::Ptr(t, View::Own) => write!(f, "box {}", sub(t)),
            Type::Ptr(t, View::Raw) => write!(f, "*raw {}", sub(t)),
            Type::Dyn(t) => write!(f, "[dyn]{}", sub(t)),
            Type::String => write!(f, "String"),
            Type::Unit => write!(f, "()"),
            Type::Never => write!(f, "!"),
            Type::Error => write!(f, "{{error}}"),
        }
    }
}
