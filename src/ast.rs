//! The syntax tree produced by the parser. Untyped and unresolved: names are
//! strings, and the checker (check.rs) turns this into the typed tree (hir.rs).

use crate::diag::Span;

#[derive(Clone, Debug)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Default)]
pub struct Module {
    pub items: Vec<Item>,
    /// `use NAME;` declarations: libraries built into klc (`board`).
    pub uses: Vec<Ident>,
    /// Names of items that failed to parse. Uses of them aren't reported
    /// again as unknown names.
    pub broken: Vec<String>,
}

#[derive(Debug)]
pub enum Item {
    Fn(FnDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Device(DeviceDecl),
}

/// `device Name at 0xADDR { reg ...; }`: memory-mapped registers.
#[derive(Debug)]
pub struct DeviceDecl {
    pub name: Ident,
    /// The base address and its span.
    pub base: (u128, Span),
    pub regs: Vec<RegDecl>,
}

/// An access mode in a register declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    R,
    W,
    RW,
}

/// `reg name : MODE [TYPE] [, MODE TYPE] @ OFFSET [attributes] [{ fields }]`.
#[derive(Debug)]
pub struct RegDecl {
    pub name: Ident,
    /// Each mode with its value type, if any (`RW u16`, or `W u16, R u32`
    /// when reads and writes differ).
    pub modes: Vec<(Mode, Option<TypeExpr>, Span)>,
    pub offset: (u128, Span),
    /// `consuming`, `trigger`, `shadowed`, `linux`.
    pub attrs: Vec<Ident>,
    pub fields: Vec<RegFieldDecl>,
}

/// `name: bit N [as T]` or `name: bits HI..LO [as T]`.
#[derive(Debug)]
pub struct RegFieldDecl {
    pub name: Ident,
    pub hi: u32,
    pub lo: u32,
    /// Written `bit N` (a bool unless `as T` says otherwise).
    pub single: bool,
    /// The type after `as` (a C-like enum).
    pub ty: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Debug)]
pub struct FnDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
}

#[derive(Debug)]
pub struct Param {
    pub name: Ident,
    pub ty: TypeExpr,
}

#[derive(Debug)]
pub struct StructDecl {
    pub name: Ident,
    pub fields: Vec<FieldDecl>,
}

/// `enum Name: T { A, B = 3, C(T1, T2) }`.
#[derive(Debug)]
pub struct EnumDecl {
    pub name: Ident,
    /// The tag type after `:`, if given.
    pub tag: Option<TypeExpr>,
    pub variants: Vec<VariantDecl>,
}

#[derive(Debug)]
pub struct VariantDecl {
    pub name: Ident,
    /// The types in `C(T1, T2)`; None for a variant without values.
    pub fields: Option<Vec<TypeExpr>>,
    /// An explicit tag value `= N` (or `= -N`) and its span.
    pub value: Option<(i128, Span)>,
}

#[derive(Debug)]
pub struct FieldDecl {
    pub name: Ident,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TypeExprKind {
    /// A named type: a built-in such as `i32` or `str`, or a struct.
    Name(String),
    /// `[N]T`. The length is a literal in K1 (constants come later).
    Array(u64, Box<TypeExpr>),
    /// `[]T`.
    Slice(Box<TypeExpr>),
    /// `*T`.
    Ptr(Box<TypeExpr>),
    /// `[dyn]T`, a growable array.
    Dyn(Box<TypeExpr>),
    /// `fn(A, B) -> R`; no result type for `fn(A)`.
    Fn(Vec<TypeExpr>, Option<Box<TypeExpr>>),
}

#[derive(Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    /// A final expression without a semicolon: the block's value.
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Debug)]
pub enum Stmt {
    /// `let x: T = e;` or `var x: T = e;`.
    Let { name: Ident, mutable: bool, ty: Option<TypeExpr>, init: Expr },
    /// `place = e;`, or a compound assignment `place op= e;` when `op` is set.
    Assign { op: Option<BinOp>, place: Expr, value: Expr, span: Span },
    /// `defer stmt;`: run `stmt` when the enclosing block is left.
    Defer(Box<Stmt>),
    /// `wait until cond;`: poll until `cond` holds.
    WaitUntil(Expr, Span),
    /// An expression evaluated for its effect. `semi` is false for a
    /// block-like expression (`if`, `while`, ...) written without `;`, whose
    /// value must then be ().
    Expr { expr: Expr, semi: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    LogAnd,
    LogOr,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::And => "&",
            BinOp::Or => "|",
            BinOp::Xor => "^",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::LogAnd => "&&",
            BinOp::LogOr => "||",
        }
    }

    pub fn is_comparison(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    /// `-x`: wrapping negation of a signed integer.
    Neg,
    /// `!x`: logical not of a bool, bitwise not of an integer.
    Not,
}

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum ExprKind {
    Int(u128),
    Char(u8),
    Bool(bool),
    Str(Vec<u8>),
    Name(String),
    /// `null`, a pointer of the expected type.
    Null,
    /// `&place`.
    AddrOf(Box<Expr>),
    /// `*pointer`.
    Deref(Box<Expr>),
    /// `alloc(T)` or `alloc([]T, n)`: the first argument is a type.
    Alloc(TypeExpr, Option<Box<Expr>>),
    /// `Name { field: e, ... }`.
    StructLit { name: Ident, fields: Vec<(Ident, Expr)> },
    /// `[a, b, c]`.
    ArrayLit(Vec<Expr>),
    /// `[value; N]`.
    ArrayRepeat(Box<Expr>, u64),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cast(Box<Expr>, TypeExpr),
    /// `callee(args)`: a function, a built-in, a function value, or an enum
    /// variant with values (`Shape.Circle(5)`).
    Call(Box<Expr>, Vec<Expr>),
    Field(Box<Expr>, Ident),
    Index(Box<Expr>, Box<Expr>),
    /// `base[lo..hi]`, either bound optional.
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>),
    If(Box<Expr>, Block, Option<Box<Expr>>),
    While(Box<Expr>, Block),
    Loop(Block),
    For(Ident, ForIter, Block),
    Block(Block),
    /// `match scrutinee { arms }`; the flag is set when an arm failed to
    /// parse (so missing variants aren't reported on top).
    Match(Box<Expr>, Vec<Arm>, bool),
    Return(Option<Box<Expr>>),
    Break,
    Continue,
}

/// `pat | pat if guard => body`.
#[derive(Debug)]
pub struct Arm {
    /// The alternatives, separated by `|` (at least one).
    pub pats: Vec<Pattern>,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Debug)]
pub struct Pattern {
    pub kind: PatKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum PatKind {
    /// `_`: anything.
    Wild,
    /// `name`: anything, bound to a new variable.
    Bind(Ident),
    /// An integer or character literal, maybe negative.
    Int(i128),
    Bool(bool),
    /// `Enum.Variant` or `Enum.Variant(a, _, c)`: each field is bound to a
    /// name or ignored with `_` (None).
    Variant { enum_name: Ident, variant: Ident, fields: Option<Vec<Option<Ident>>> },
}

#[derive(Debug)]
pub enum ForIter {
    /// `for i in lo..hi`.
    Range(Box<Expr>, Box<Expr>),
    /// `for x in array_or_slice_or_str`.
    Each(Box<Expr>),
}
