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
    /// Names of items that failed to parse. Uses of them aren't reported
    /// again as unknown names.
    pub broken: Vec<String>,
}

#[derive(Debug)]
pub enum Item {
    Fn(FnDecl),
    Struct(StructDecl),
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
    /// `callee(args)`. The callee is an expression so first-class functions
    /// (K3) fit in; in K1 it must name a function or a built-in.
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
    Return(Option<Box<Expr>>),
    Break,
    Continue,
}

#[derive(Debug)]
pub enum ForIter {
    /// `for i in lo..hi`.
    Range(Box<Expr>, Box<Expr>),
    /// `for x in array_or_slice_or_str`.
    Each(Box<Expr>),
}
