//! The typed tree: the checker's output and the lowering's input.
//!
//! Every expression carries its type, names are resolved to local or
//! function ids, literals have concrete types, built-ins are explicit and
//! `-literal` is folded. Lowering never has to look anything up or infer.

use crate::ast::{BinOp, UnOp};
use crate::diag::Span;
use crate::types::{StructDef, Type};

pub type LocalId = usize;
pub type FuncId = usize;

pub struct Program {
    pub structs: Vec<StructDef>,
    pub funcs: Vec<Func>,
    /// The function called `main`.
    pub main: FuncId,
}

pub struct Func {
    pub name: String,
    /// Locals of the parameters, in order.
    pub params: Vec<LocalId>,
    pub ret: Type,
    /// Every local of the function (parameters, `let`/`var`, loop
    /// variables), indexed by `LocalId`. Shadowing makes new locals.
    pub locals: Vec<Local>,
    pub body: Block,
}

pub struct Local {
    pub name: String,
    pub ty: Type,
}

pub struct Block {
    pub stmts: Vec<Stmt>,
    pub tail: Option<Box<Expr>>,
    pub ty: Type,
}

pub enum Stmt {
    Let(LocalId, Expr),
    /// `place = value`. The place is a Local, Field or Index expression.
    Assign(Expr, Expr),
    /// `place op= value`: the place is evaluated once.
    CompoundAssign(BinOp, Expr, Expr),
    /// `defer stmt`: lowered at every exit from the enclosing block.
    Defer(Box<Stmt>),
    Expr(Expr),
}

pub struct Expr {
    pub kind: ExprKind,
    pub ty: Type,
    pub span: Span,
}

pub enum ExprKind {
    /// An integer literal or char, as the bit pattern for `ty`
    /// (negative values are two's complement in 64 bits).
    Int(u64),
    Bool(bool),
    Str(Vec<u8>),
    Local(LocalId),
    /// The null pointer (`ty` is the pointer type).
    Null,
    /// `&place`.
    AddrOf(Box<Expr>),
    /// `*pointer`, null-checked. Also inserted for `p.field`, `p[i]`.
    Deref(Box<Expr>),
    /// `alloc(T)` (`ty` is `*T`) or `alloc([]T, n)` (`ty` is `[]T`):
    /// zeroed heap memory.
    Alloc(Option<Box<Expr>>),
    /// `free(x)` of a pointer, slice, `[dyn]T` or String.
    Free(Box<Expr>),
    /// `append(p, values...)`, p pointing to a `[dyn]T` or String.
    Append(Box<Expr>, Vec<Expr>),
    /// `panic(message)`.
    Panic(Box<Expr>),
    /// `[]` as an empty `[dyn]T` or String.
    EmptyGrowable,
    /// Field initialisers in source order (they run in that order), each
    /// with its field index.
    StructLit(Vec<(usize, Expr)>),
    ArrayLit(Vec<Expr>),
    ArrayRepeat(Box<Expr>, u64),
    Unary(UnOp, Box<Expr>),
    /// Arithmetic, bitwise, shift, comparison and logical operators.
    /// Operands of arithmetic/bitwise/comparison have the same type; a
    /// shift's right operand may be any integer type.
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// `e as T` where `T` is `ty`.
    Cast(Box<Expr>),
    Call(FuncId, Vec<Expr>),
    /// The `print` built-in.
    Print(Vec<Expr>),
    Field(Box<Expr>, usize),
    /// Bounds-checked indexing of an array, slice or str.
    Index(Box<Expr>, Box<Expr>),
    /// `base[lo..hi]`; missing bounds mean 0 and the length.
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>),
    /// `x.len` of an array, slice, str, `[dyn]T` or String (i64).
    Len(Box<Expr>),
    /// `x.cap` of a `[dyn]T` or String (i64).
    Cap(Box<Expr>),
    If(Box<Expr>, Block, Option<Box<Expr>>),
    While(Box<Expr>, Block),
    Loop(Block),
    /// `for var in lo..hi`.
    ForRange(LocalId, Box<Expr>, Box<Expr>, Block),
    /// `for var in seq` over an array, slice or str.
    ForEach(LocalId, Box<Expr>, Block),
    Block(Block),
    Return(Option<Box<Expr>>),
    Break,
    Continue,
}
