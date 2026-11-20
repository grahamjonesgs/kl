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

/// Index into `Program::structs`.
pub type StructId = usize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    Int(IntTy),
    Bool,
    /// A read-only byte slice: pointer + length.
    Str,
    /// `[N]T`, a value.
    Array(Box<Type>, u64),
    /// `[]T`: pointer + length, a view of elements stored elsewhere.
    Slice(Box<Type>),
    Struct(StructId),
    /// `*T`: an address, or null.
    Ptr(Box<Type>),
    /// `[dyn]T`: a growable array, a handle `{ data, len, cap }` to heap
    /// elements. Copies of the handle share the elements.
    Dyn(Box<Type>),
    /// The growable string builder: like `[dyn]u8`, with `append` that
    /// formats like `print`.
    String,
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
            Type::Str | Type::Array(..) | Type::Slice(_) | Type::Struct(_) | Type::Dyn(_) | Type::String
        )
    }

    /// The element type when indexing or iterating.
    pub fn elem(&self) -> Option<Type> {
        match self {
            Type::Array(t, _) | Type::Slice(t) | Type::Dyn(t) => Some((**t).clone()),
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
            Type::Array(t, _) | Type::Slice(t) | Type::Ptr(t) | Type::Dyn(t) => t.contains_error(),
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<(String, Type)>,
}

/// Formats types with struct names, for messages.
pub struct TypeDisplay<'a> {
    pub ty: &'a Type,
    pub structs: &'a [StructDef],
}

impl fmt::Display for TypeDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sub = |ty| TypeDisplay { ty, structs: self.structs };
        match self.ty {
            Type::Int(t) => write!(f, "{}", t.name()),
            Type::Bool => write!(f, "bool"),
            Type::Str => write!(f, "str"),
            Type::Array(t, n) => write!(f, "[{n}]{}", sub(t)),
            Type::Slice(t) => write!(f, "[]{}", sub(t)),
            Type::Struct(id) => write!(f, "{}", self.structs[*id].name),
            Type::Ptr(t) => write!(f, "*{}", sub(t)),
            Type::Dyn(t) => write!(f, "[dyn]{}", sub(t)),
            Type::String => write!(f, "String"),
            Type::Unit => write!(f, "()"),
            Type::Never => write!(f, "!"),
            Type::Error => write!(f, "{{error}}"),
        }
    }
}
