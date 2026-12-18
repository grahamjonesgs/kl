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
    /// The items of every module of the program (modules.rs): the
    /// program's file first, then the modules it uses. A module's items
    /// are named by their key (`display.text`); the program's own by their
    /// plain name.
    pub items: Vec<Item>,
    /// `use NAME;` and `use NAME.{a, b};` declarations, of one file as
    /// parsed (modules.rs moves them into `mods`).
    pub uses: Vec<Use>,
    /// The program's modules and their items (modules.rs).
    pub mods: crate::modules::Modules,
    /// Names (keys) of items that failed to parse, or that a qualified
    /// name couldn't find. Uses of them aren't reported again as unknown
    /// names.
    pub broken: Vec<String>,
    /// Each `impl T` header, as written (an empty block's too): the
    /// language server renames the type with them (milestone L), and a
    /// generic `impl`'s parameters (milestone U).
    pub impls: Vec<ImplHeader>,
    /// Where a file that names a value `move` writes `move |` or `move ||`
    /// where an operand starts (milestone J, plan §30.3): the statement's
    /// tokens from `move` on, and the declaration that made `move` an
    /// ordinary name there. The first error in such a span gets a note.
    pub move_names: Vec<(Span, Span)>,
    /// What a quick fix deleting a lifetime deletes, where that is more
    /// than the lifetime (KF16, the parser's `item_cut`): by the
    /// lifetime's start, a lifetime written in a signature's type, and a
    /// lifetime parameter bounded by `'static` (with its bounds).
    pub lt_cuts: Vec<(u32, Span)>,
}

/// An `impl` block's header: `impl Name`, or `impl<T: Ord> Name<T>`
/// (milestone U).
#[derive(Clone, Debug)]
#[allow(dead_code)] // the language server renames parameters from U5 on
pub struct ImplHeader {
    /// The type `impl` names, as written.
    pub ty: Ident,
    /// The `impl`'s own type parameters, `impl<T, U>`.
    pub generics: Vec<GenericParam>,
    /// The type's arguments as written, `Name<T, U>` (names only).
    pub args: Vec<Ident>,
    /// Its lifetimes (milestone LT1): `impl<'a>`, and the type's lifetime
    /// arguments, `Lexer<'a>`.
    pub lifetimes: Vec<LifetimeParam>,
    pub arg_lts: Vec<Ident>,
}

/// A type parameter, `T` or `T: Ord + Copy` (milestone U): its name and
/// the bounds written after it.
#[derive(Clone, Debug)]
pub struct GenericParam {
    pub name: Ident,
    pub bounds: Vec<BoundRef>,
    /// From the name to the last bound.
    pub span: Span,
}

/// A trait named with its arguments (milestone I, plan §28.2): a bound
/// (`Ord`, `m.Shape`, `ops.Add<i64>`, `Iterator<Item = u8>`), a
/// supertrait, an `impl`'s trait, the trait of a qualified form.
#[derive(Clone, Debug)]
pub struct BoundRef {
    /// The trait's name (`m.Shape` qualified) and its span.
    pub name: Ident,
    /// Written with Rust's parenthesized sugar (milestone J, plan §30.3):
    /// `Fn(A, B) -> R` is `args` = `[(A, B)]` and `bindings` = `[Output =
    /// R]` (`Output = ()` without the arrow); the span of the `(`.
    pub paren: Option<Span>,
    /// Its type arguments, in order (`Add<i64>`).
    pub args: Vec<TypeExpr>,
    /// Its bindings, after the arguments (`Item = u8`).
    pub bindings: Vec<(Ident, TypeExpr)>,
    /// From the name to the closing `>`.
    pub span: Span,
}

impl BoundRef {
    /// A trait named without arguments.
    pub fn plain(name: Ident) -> BoundRef {
        let span = name.span;
        BoundRef { name, args: Vec::new(), bindings: Vec::new(), span, paren: None }
    }
}

/// A predicate of a `where` clause (milestone I): `T: Ord`, `I.Item:
/// Display`, `i32: ops.Mul<T>`.
#[derive(Clone, Debug)]
pub struct WherePred {
    pub ty: TypeExpr,
    pub bounds: Vec<BoundRef>,
    /// From the type to the last bound.
    pub span: Span,
}

/// A trait's type parameter (milestone I): `T` or `Rhs = Self`.
#[derive(Clone, Debug)]
pub struct TraitParam {
    pub name: Ident,
    pub default: Option<TypeExpr>,
}

/// An associated type of a trait (milestone I): `type Item;` or `type
/// Unit: Copy + Display;`.
#[derive(Clone, Debug)]
pub struct AssocTypeDecl {
    pub name: Ident,
    pub bounds: Vec<BoundRef>,
    /// From `type` to the `;`.
    pub span: Span,
}

/// An associated constant (milestone I): `let MIN: Self;` or `let BITS:
/// u32 = 32;` in a trait, `let MIN: Fixed = ...;` in an `impl`.
#[derive(Clone, Debug)]
pub struct ConstDecl {
    pub name: Ident,
    pub ty: TypeExpr,
    /// None in a trait for a required one.
    pub value: Option<Expr>,
    /// `pub` (an inherent constant's).
    pub public: bool,
    /// From `let` to the `;`.
    pub span: Span,
}

/// `use NAME;`, or `use NAME.{a, b};`, which also brings those of the
/// module's `pub` items in unqualified.
#[derive(Clone, Debug)]
pub struct Use {
    pub name: Ident,
    pub names: Vec<Ident>,
    /// Written with a list, `use NAME.{...}` (perhaps an empty one).
    pub listed: bool,
    /// From `use` to the `;`.
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Item {
    Fn(FnDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Device(DeviceDecl),
    /// `var NAME: T = e;`, `let NAME = e;` or `shared var NAME: T = e;` at
    /// the top level (K5).
    Global(GlobalDecl),
    /// `interrupt Dev.source { ... }`: a bare-metal interrupt handler (K5).
    Interrupt(InterruptDecl),
    /// `every N ms { ... }`: a periodic handler (K5).
    Every(EveryDecl),
    /// `trait Name: Supers { ... }` (milestone W): its methods are items of
    /// their own (`Item::Fn`, keyed `Name::m`, `MethodDecl::trait_` a
    /// `TraitPart::Decl`).
    Trait(TraitDecl),
    /// `impl<P> Trait for Type { ... }` (milestone W): its methods are items
    /// of their own (`Item::Fn`, keyed `impl#N::m`, `MethodDecl::trait_` a
    /// `TraitPart::Impl`).
    Impl(ImplDecl),
}

/// `[pub] trait Name: A + B { fn ...; fn ... { } }` (milestone W).
#[derive(Clone, Debug)]
pub struct TraitDecl {
    pub name: Ident,
    pub public: bool,
    /// Its type parameters, `trait From<T>`, `Add<Rhs = Self>` (milestone I).
    pub params: Vec<TraitParam>,
    /// The supertraits after `:`, as written (`m.Shape` qualified).
    pub supers: Vec<BoundRef>,
    /// Its methods' names, in order (the functions are items of their own).
    pub methods: Vec<Ident>,
    /// Its associated types and constants (milestone I), in order.
    pub assoc: Vec<AssocTypeDecl>,
    pub consts: Vec<ConstDecl>,
    /// From `trait` to the closing `}`.
    pub span: Span,
}

/// `impl<P> Trait for Type { ... }` (milestone W).
#[derive(Clone, Debug)]
pub struct ImplDecl {
    /// The `impl`'s identity: its key's `N` (`impl#N::m`), the position of
    /// the word `impl`, unique in the program (all files share one
    /// position space).
    pub id: u32,
    pub generics: Vec<GenericParam>,
    /// Its lifetime parameters, `impl<'a> Show for Rest<'a>` (milestone LT1).
    pub lifetimes: Vec<LifetimeParam>,
    /// The trait, as written (`Shape`, `m.Shape`, `From<i16>`).
    pub trait_: BoundRef,
    /// The type it is for, as written.
    pub head: TypeExpr,
    /// The functions it writes, in order (items of their own).
    pub methods: Vec<Ident>,
    /// Its associated types' values and constants (milestone I).
    pub assoc: Vec<(Ident, TypeExpr)>,
    pub consts: Vec<ConstDecl>,
    /// Its `where` clause (milestone I).
    pub wheres: Vec<WherePred>,
    /// `pub` written before a method (refused): where.
    pub span: Span,
}

/// How a function of a `trait` or a trait's `impl` belongs to it
/// (milestone W).
#[derive(Clone, Debug)]
pub enum TraitPart {
    /// A method declared in `trait T { ... }`: with a body (provided) or
    /// without (`;`, required). `MethodDecl::ty` is the trait's name.
    Decl { provided: bool },
    /// A function of `impl Trait for Type { ... }`: the `impl`'s id
    /// (`ImplDecl::id`).
    Impl { id: u32 },
}

/// A top-level variable. The initial value must be a constant.
#[derive(Clone, Debug)]
pub struct GlobalDecl {
    pub name: Ident,
    /// `pub`: other modules may use it.
    pub public: bool,
    pub mutable: bool,
    /// `shared`, with its span: every access is volatile, so the main
    /// program and interrupt handlers see each other's writes.
    pub shared: Option<Span>,
    pub ty: Option<TypeExpr>,
    /// An `extern let`/`extern var`'s is `()` at its `;`: C defines it.
    pub init: Expr,
    /// `#[unsafe(link_section = ".name")]`, `#[align(N)]` (milestone H).
    pub attrs: Vec<Attr>,
    /// `extern let NAME: T;` or `extern var NAME: T;` (milestone Q2): a
    /// global variable C defines, under the C symbol NAME; the span is the
    /// word `extern`.
    pub extern_: Option<Span>,
    /// An inherent constant, `impl Fixed { pub let ONE: Fixed = ...; }`
    /// (milestone I): the type the `impl` names. Keyed `Type::NAME`.
    pub owner: Option<Ident>,
}

/// An attribute before an item, `#[name]`, `#[name(args)]` or `#[name =
/// "text"]` (milestone H, Rust's syntax): `#[repr(C, packed)]`,
/// `#[repr(align(16))]` on a struct, `#[unsafe(link_section = ".dma")]` and
/// `#[align(32)]` on a top-level variable, `#[intrinsic]` on a function of
/// klc's own libraries.
#[derive(Clone, Debug)]
pub struct Attr {
    pub name: Ident,
    /// The arguments in parentheses (None without them).
    pub args: Option<Vec<AttrArg>>,
    /// The string after `=`, and its span.
    pub value: Option<(Vec<u8>, Span)>,
    /// `#[unsafe(name ...)]` (Rust 2024's spelling of an unsafe attribute,
    /// `link_section`): the `unsafe` keyword's span.
    pub unsafe_: Option<Span>,
    /// From `#` to `]`.
    pub span: Span,
}

/// An attribute's argument: a word (`C`, `packed`), an integer, or a word
/// with arguments (`align(16)`).
#[derive(Clone, Debug)]
pub enum AttrArg {
    Word(Ident),
    Int(u128, Span),
    Call(Ident, Vec<AttrArg>, Span),
}

/// `interrupt Dev.source { body }`.
#[derive(Clone, Debug)]
pub struct InterruptDecl {
    pub device: Ident,
    pub source: Ident,
    pub body: Block,
    /// From `interrupt` to the source's name.
    pub span: Span,
}

/// `every N ms { body }` (or `N s`).
#[derive(Clone, Debug)]
pub struct EveryDecl {
    /// The number and its span.
    pub period: (u128, Span),
    /// `ms` or `s`.
    pub unit: Ident,
    pub body: Block,
    /// From `every` to the unit.
    pub span: Span,
}

/// `device Name at 0xADDR { reg ...; }`: memory-mapped registers.
#[derive(Clone, Debug)]
pub struct DeviceDecl {
    pub name: Ident,
    /// The base address and its span.
    pub base: (u128, Span),
    pub regs: Vec<RegDecl>,
    /// `interrupt NAME = N [ack Dev.reg = V];` (K5).
    pub irqs: Vec<IrqDecl>,
}

/// An interrupt source of a device: `interrupt tick = 0;`, or with an
/// acknowledge the compiler writes when a handler starts:
/// `interrupt blitter = 1 ack Blit.status = 2;`.
#[derive(Clone, Debug)]
pub struct IrqDecl {
    pub name: Ident,
    pub source: (u128, Span),
    /// The register (device and name) and the value written.
    pub ack: Option<(Ident, Ident, (u128, Span))>,
}

/// An access mode in a register declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    R,
    W,
    RW,
}

/// `reg name : MODE [TYPE] [, MODE TYPE] @ OFFSET [attributes] [{ fields }]`.
#[derive(Clone, Debug)]
pub struct RegDecl {
    pub name: Ident,
    /// Each mode with its value type, if any (`RW u16`, or `W u16, R u32`
    /// when reads and writes differ).
    pub modes: Vec<(Mode, Option<TypeExpr>, Span)>,
    pub offset: (u128, Span),
    /// `consuming`, `trigger`, `shadowed`, `linux`, `waitable`.
    pub attrs: Vec<Ident>,
    pub fields: Vec<RegFieldDecl>,
}

/// `name: bit N [as T]` or `name: bits HI..LO [as T]`.
#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub name: Ident,
    /// `pub`: other modules may use it.
    pub public: bool,
    /// Its own type parameters, `fn max<T: Ord>` (milestone U); a method's
    /// `impl`'s are in `method`.
    pub generics: Vec<GenericParam>,
    /// Its own lifetime parameters, `fn f<'a, 'b: 'a>` (milestone LT1).
    pub lifetimes: Vec<LifetimeParam>,
    /// `extern fn` (a C function, declared without a body) or `export fn`
    /// (a Kl function C can call by its plain name), milestone F.
    pub abi: FnAbi,
    /// `unsafe fn`: only `unsafe` code may call it, and its body is
    /// `unsafe` (milestone F's review). The span is the word `unsafe`.
    pub unsafe_: Option<Span>,
    pub params: Vec<Param>,
    /// `...` after the parameters of an `extern fn` (milestone Q2): a C
    /// variadic function, such as `printf`; the span is the `...`.
    pub variadic: Option<Span>,
    pub ret: Option<TypeExpr>,
    /// Its `where` clause (milestone I); a trait's `impl`'s functions have
    /// their `impl`'s too (in `method`).
    pub wheres: Vec<WherePred>,
    /// Its `T: 'a` bounds, in its generics or its `where` clause (milestone
    /// LT2u, LD604): each type parameter's name and the lifetime. Read only
    /// for a call given a plain view (plan §38.37.2, G3).
    pub t_outlives: Vec<(String, Ident)>,
    /// An `extern fn`'s is empty (at its `;`).
    pub body: Block,
    /// A function of an `impl` block (milestone R): a method or an
    /// associated function. Its receiver, if any, is `params[0]`, named
    /// `self`, of the type the receiver stands for (`*const T`, `*T` or
    /// `T`).
    pub method: Option<MethodDecl>,
    /// `test fn` (milestone P): a test that `klc test` runs; the span is
    /// the word `test`. Checked in every build, lowered only in the test
    /// program.
    pub test: Option<Span>,
    /// `#[intrinsic]` (milestone H; klc's own libraries only).
    pub attrs: Vec<Attr>,
}

/// What makes a function of an `impl T { ... }` block one (milestone R).
#[derive(Clone, Debug)]
pub struct MethodDecl {
    /// The type `impl` names, as written (`Self` stands for it inside).
    pub ty: Ident,
    /// The receiver and the span of its declaration (`self`, `var self`,
    /// `self: Self`); None for an associated function (`Point.new`).
    pub recv: Option<(Recv, Span)>,
    /// The `impl`'s type parameters, `impl<T>` (milestone U), shared by
    /// every function of the block (which `ty`'s span identifies).
    pub generics: Vec<GenericParam>,
    /// The type's arguments as written in the header, `Stack<T>`.
    pub args: Vec<Ident>,
    /// The `impl`'s lifetimes as written (milestone LT1): `impl<'a>`.
    pub lifetimes: Vec<LifetimeParam>,
    /// A function of a `trait` or of a trait's `impl` (milestone W).
    pub trait_: Option<TraitPart>,
    /// The `impl` block's `where` clause (milestone I), shared by every
    /// function of the block as its parameters are.
    pub wheres: Vec<WherePred>,
}

/// How a method takes the value it is called on (milestone R).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recv {
    /// `self`: a read-only view, `*const Self`.
    Ref,
    /// `var self`: a writable view, `*Self`.
    Mut,
    /// `self: Self`: the value (a copy, or a move for owners).
    Value,
}

impl Recv {
    /// The receiver as declared.
    pub fn written(self) -> &'static str {
        match self {
            Recv::Ref => "self",
            Recv::Mut => "var self",
            Recv::Value => "self: Self",
        }
    }
}

/// How a function meets C (milestone F).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FnAbi {
    /// An ordinary Kl function.
    Kl,
    /// `extern fn name(...) -> R;`: a C function, called with C's
    /// calling convention under its plain symbol `name`. The span is the
    /// word `extern`.
    Extern(Span),
    /// `export fn name(...) { ... }`: a Kl function that C can call as
    /// `name` (klc adds a wrapper with C's calling convention). The span is
    /// the word `export`.
    Export(Span),
    /// `#[intrinsic] fn name(...) -> R;` (milestone H, klc's libraries
    /// only): no body; klc makes each call's code (lib/cpu.kl).
    Intrinsic,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: Ident,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug)]
pub struct StructDecl {
    pub name: Ident,
    /// `pub`: other modules may use it (and all its fields).
    pub public: bool,
    /// Its type parameters, `struct Pair<A, B>` (milestone U).
    pub generics: Vec<GenericParam>,
    /// The view mark, `struct Lexer<'a>` (milestone V-b, plan §37.3.2,
    /// VB25): the lifetime's name (without `'`) and span. A marked struct
    /// is a view struct: its `str` fields may view what it doesn't own.
    pub views: Option<Ident>,
    /// All its lifetime parameters (milestone LT1): the mark first.
    pub lifetimes: Vec<LifetimeParam>,
    pub fields: Vec<FieldDecl>,
    /// `#[repr(...)]` (milestone H).
    pub attrs: Vec<Attr>,
    /// `union Name { ... }` (milestone Q2): the word `union`'s span. A
    /// union is a struct whose fields all start at offset 0.
    pub union: Option<Span>,
}

/// `enum Name: T { A, B = 3, C(T1, T2) }`.
#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub name: Ident,
    /// `pub`: other modules may use it (and all its variants).
    pub public: bool,
    /// Its type parameters, `enum Tree<T>` (milestone U).
    pub generics: Vec<GenericParam>,
    /// The view mark, `enum Tok<'a>` (milestone V-b, VB25).
    pub views: Option<Ident>,
    /// All its lifetime parameters (milestone LT1): the mark first.
    pub lifetimes: Vec<LifetimeParam>,
    /// The tag type after `:`, if given.
    pub tag: Option<TypeExpr>,
    pub variants: Vec<VariantDecl>,
    /// `#[derive(...)]` (milestone W).
    pub attrs: Vec<Attr>,
}

#[derive(Clone, Debug)]
pub struct VariantDecl {
    pub name: Ident,
    /// The types in `C(T1, T2)`; None for a variant without values.
    pub fields: Option<Vec<TypeExpr>>,
    /// An explicit tag value `= N` (or `= -N`) and its span.
    pub value: Option<(i128, Span)>,
}

#[derive(Clone, Debug)]
pub struct FieldDecl {
    /// `_` for an unnamed bitfield (`_: u32 bits 4`, milestone Q2).
    pub name: Ident,
    pub ty: TypeExpr,
    /// `name: T bits N` (milestone Q2), C's bitfield `T name : N;`: the
    /// width N and its span (from the word `bits`).
    pub bits: Option<(u128, Span)>,
}

#[derive(Clone, Debug)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
    /// The lifetimes written in it (milestone LT1, plan §38.3.2, LD115),
    /// apart from `kind` so that arity checks, instance keys and mangling
    /// never see them: a view's (`*'a T`, `[]'a T`), a struct's, enum's
    /// or `str`'s arguments (`Lexer<'a>`, `str<'a>`), a trait object's
    /// bound (`dyn Tr + 'a`). Names without `'` (`a`, `static`, `_`).
    pub lts: Vec<Ident>,
}

/// A lifetime parameter (milestone LT1, plan §38.3.1): `'a`, or `'b: 'a`
/// with the lifetimes it outlives.
#[derive(Clone, Debug)]
pub struct LifetimeParam {
    pub name: Ident,
    pub bounds: Vec<Ident>,
}

#[derive(Clone, Debug)]
pub enum TypeExprKind {
    /// A named type: a built-in such as `i32` or `str`, a struct or an
    /// enum; `module.Name` for another module's. With more dots, a
    /// projection (milestone I): `T.Item`, `Self.Item`, `m.Type.Item`.
    Name(String),
    /// `[N]T`. The length is a constant expression (an integer literal,
    /// `let` constants and arithmetic on them), evaluated by names.rs.
    Array(Box<Expr>, Box<TypeExpr>),
    /// `[]T`, `[]const T` (a read-only view) or `[]raw T`.
    Slice(Box<TypeExpr>, ViewKw),
    /// `*T`, `*const T` or `*raw T`.
    Ptr(Box<TypeExpr>, ViewKw),
    /// `box T`, an owned heap object, or `box []T` (the inner type a plain
    /// slice), an owned heap slice.
    Box(Box<TypeExpr>),
    /// `[dyn]T`, a growable array.
    Dyn(Box<TypeExpr>),
    /// `fn(A, B) -> R`; no result type for `fn(A)`.
    Fn(Vec<TypeExpr>, Option<Box<TypeExpr>>),
    /// `<T as Trait<A>>.Name.Name2` (milestone I): a projection named with
    /// its trait (the qualified form), then any more associated types.
    Qualified(Box<TypeExpr>, Box<BoundRef>, Vec<Ident>),
    /// `Name<A, B>`: a built-in generic type, `Option<T>` or `Result<T, E>`
    /// (milestone O), or an instance of a generic struct or enum,
    /// `Stack<i64>`, `m.Pair<A, B>` (milestone U). The name and its span,
    /// and the arguments.
    Generic(Ident, Vec<TypeExpr>),
    /// `()`, the unit type (milestone S): what a function without `-> T`
    /// returns.
    Unit,
    /// `(A, B)`, a tuple type (milestone Q); `(A,)` has one element.
    Tuple(Vec<TypeExpr>),
    /// `!`, a function's result type when it never returns (milestone S:
    /// `os.exit`).
    Never,
    /// `dyn Trait` (milestone Y, plan §36.3): a trait object's trait, the
    /// trait as a bound writes it (J's sugar included); a type only
    /// directly behind `box`, `*` or `*const`.
    Object(Box<BoundRef>),
}

/// The word after `*` or `[]` in a type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKw {
    Plain,
    Const,
    Raw,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    /// A final expression without a semicolon: the block's value.
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Clone, Debug)]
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
    /// `let PATTERN = e else { ... };` (milestone O): the pattern's names
    /// are bound for the rest of the block (with `var`, as variables); when
    /// it doesn't match, the `else` block runs, which must not end
    /// normally. `span` is from `let` to the `;`.
    /// Without `else` (milestone Q: `let (a, b) = e;`), the pattern must
    /// match every value.
    /// A type may follow the pattern (`let (a, b): (u8, u8) = ...;`).
    LetElse { pat: Pattern, mutable: bool, ty: Option<TypeExpr>, init: Expr, els: Option<Block>, span: Span },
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

/// What `ExprKind::Layout` asks of a type (milestone H).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutOp {
    SizeOf,
    AlignOf,
    OffsetOf,
}

impl LayoutOp {
    pub fn name(self) -> &'static str {
        match self {
            LayoutOp::SizeOf => "size_of",
            LayoutOp::AlignOf => "align_of",
            LayoutOp::OffsetOf => "offset_of",
        }
    }

    pub fn from_name(n: &str) -> Option<LayoutOp> {
        match n {
            "size_of" => Some(LayoutOp::SizeOf),
            "align_of" => Some(LayoutOp::AlignOf),
            "offset_of" => Some(LayoutOp::OffsetOf),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Int(u128),
    /// A float literal (milestone N): an f64's bits.
    Float(u64),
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
    /// `box e` (milestone Y, plan §36.3.3): `e`'s value moved into a new
    /// heap block, a `box T`.
    BoxNew(Box<Expr>),
    /// `alloc(T)` or `alloc([]T, n)`: the first argument is a type.
    Alloc(TypeExpr, Option<Box<Expr>>),
    /// `size_of(T)`, `align_of(T)` or `offset_of(T, field)` (milestone H):
    /// a compile-time integer, like a literal. The field is a name, or a
    /// tuple's index.
    Layout(LayoutOp, TypeExpr, Option<Ident>),
    /// `Name { field: e, ... }`.
    StructLit { name: Ident, fields: Vec<(Ident, Expr)> },
    /// `[a, b, c]`.
    ArrayLit(Vec<Expr>),
    /// `[value; N]`; N is a constant expression, as in `[N]T`.
    ArrayRepeat(Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cast(Box<Expr>, TypeExpr),
    /// `callee(args)`: a function, a built-in, a function value, or an enum
    /// variant with values (`Shape.Circle(5)`).
    Call(Box<Expr>, Vec<Expr>),
    Field(Box<Expr>, Ident),
    /// `e.<A, B>` (milestone U): explicit type arguments of a generic
    /// function, type or method, `max.<i64>`, `Stack.<i64>.new()`.
    TypeArgs(Box<Expr>, Vec<TypeExpr>),
    Index(Box<Expr>, Box<Expr>),
    /// `base[lo..hi]`, either bound optional, or `base[lo..=hi]` (the flag
    /// set; `hi` is then present).
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>, bool),
    If(Box<Expr>, Block, Option<Box<Expr>>),
    /// `['label:] while cond { }`.
    While(Option<Ident>, Box<Expr>, Block),
    /// `['label:] loop { }`.
    Loop(Option<Ident>, Block),
    /// `['label:] for pattern in iter { }` (a name, or since milestone Q
    /// any pattern that matches every element: `for (a, b) in pairs`).
    For(Option<Ident>, Pattern, ForIter, Block),
    Block(Block),
    /// `'label: { ... }` (milestone Q): `break 'label value` leaves it with a
    /// value.
    LabeledBlock(Ident, Block),
    /// `(a, b)` or `(a,)`: a tuple (milestone Q).
    Tuple(Vec<Expr>),
    /// `lo..hi` or `lo..=hi` (the flag): a range, a `for` loop's sequence
    /// (milestone Q, where `for` takes it apart) or (milestone Q2) a value
    /// of type `Range<T>` or `RangeInclusive<T>`.
    Range(Box<Expr>, Box<Expr>, bool),
    /// `critical { ... }`: the block runs with interrupts (Linux: the timer
    /// signal) off, and the previous state comes back on every way out.
    Critical(Block),
    /// `unsafe { ... }`: raw pointers may be followed, converted to views
    /// or owners, and freed inside.
    Unsafe(Block),
    /// `match scrutinee { arms }`; the flag is set when an arm failed to
    /// parse (so missing variants aren't reported on top).
    Match(Box<Expr>, Vec<Arm>, bool),
    Return(Option<Box<Expr>>),
    /// `break ['label] [value]`; a value only for a `loop`.
    Break(Option<Ident>, Option<Box<Expr>>),
    /// `continue ['label]`.
    Continue(Option<Ident>),
    /// `wait change REG [from OLD] [within T ms|s else { ... }]`: wait until
    /// a register or field differs from OLD (or from its value when the
    /// wait starts); the value is the new value, or the `else` block's on a
    /// timeout.
    WaitChange(Box<WaitChange>),
    /// `e?` (milestone O): the value in `Some(x)` or `Ok(x)`; on `None` or
    /// `Err(e)` the function returns that at once.
    Try(Box<Expr>),
    /// `if let PATTERN = e { ... } else ...` (milestone O).
    IfLet(Box<Pattern>, Box<Expr>, Block, Option<Box<Expr>>),
    /// `['label:] while let PATTERN = e { ... }` (milestone O).
    WhileLet(Option<Ident>, Box<Pattern>, Box<Expr>, Block),
    /// `()`, the unit value (milestone S).
    Unit,
    /// `<T as Trait<A>>.name...` (milestone I): an associated function,
    /// constant or (before them) types of `T` through the trait named.
    Qualified(Box<TypeExpr>, Box<BoundRef>, Vec<Ident>),
    /// `|x, y| body`, `move |x| body`, `|x: i64| -> i64 { ... }` (milestone
    /// J, plan §30.3): a closure.
    Closure(Box<Closure>),
}

/// A closure expression (milestone J, plan §30.3).
#[derive(Clone, Debug)]
pub struct Closure {
    /// The word `move`, if written.
    pub move_: Option<Span>,
    /// The parameters: an irrefutable pattern (a name, `_`, a tuple, ...)
    /// and the type written after it, if any.
    pub params: Vec<(Pattern, Option<TypeExpr>)>,
    /// `-> T` (the body is then a block).
    pub ret: Option<TypeExpr>,
    /// The body: an expression, a block, or an assignment `total += i`
    /// taken as a block holding it (as a match arm's).
    pub body: Box<Expr>,
    /// From `move` (or the first `|`) to the closing `|`: where messages
    /// and the closure's name (`{closure@main.kl:3:9}`) point.
    pub head: Span,
}

#[derive(Clone, Debug)]
pub struct WaitChange {
    /// `Dev.reg` or `Dev.reg.field`.
    pub reg: Expr,
    pub from: Option<Expr>,
    /// The timeout, its unit (`ms` or `s`), and the block run on a timeout;
    /// without one (milestone O) the wait gives an `Option`: `Some(new
    /// value)`, or `None` when the time is up.
    pub within: Option<(Expr, Ident, Option<Block>)>,
}

/// `pat | pat if guard => body`.
#[derive(Clone, Debug)]
pub struct Arm {
    /// The alternatives, separated by `|` (at least one).
    pub pats: Vec<Pattern>,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Clone, Debug)]
pub struct Pattern {
    pub kind: PatKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum PatKind {
    /// `_`: anything.
    Wild,
    /// `name`: anything, bound to a new variable.
    Bind(Ident),
    /// An integer or character literal, maybe negative.
    Int(i128),
    Bool(bool),
    /// `Enum.Variant` or `Enum.Variant(p1, p2)`: each value matched by a
    /// pattern (since milestone Q any pattern; before, a name or `_`).
    /// Another module's enum is `module.Enum` (one `enum_name`).
    Variant { enum_name: Ident, variant: Ident, fields: Option<Vec<Pattern>> },
    /// A built-in generic enum's variant, written bare (milestone O):
    /// `Some(x)`, `None`, `Ok(v)`, `Err(e)`. Its enum is the matched value's.
    Builtin { variant: Ident, fields: Option<Vec<Pattern>> },
    /// `()`: the unit value (milestone S, in `Ok(())`).
    Unit,
    /// `(p1, p2)` or `(p,)`: a tuple (milestone Q).
    Tuple(Vec<Pattern>),
    /// `Name { a, b: p, .. }` (milestone Q): a struct's fields, each bound
    /// to its own name (`a`) or matched by a pattern (`b: p`); `..` (the
    /// flag) ignores the fields not named. `module.Name` for another
    /// module's struct.
    Struct { name: Ident, fields: Vec<(Ident, Pattern)>, rest: bool },
    /// A string literal (milestone Q), matching a str or String by content.
    Str(Vec<u8>),
    /// `p1 | p2` inside a pattern, or in `if let`, `while let` and `let`
    /// (milestone Q); it can't bind names.
    Or(Vec<Pattern>),
    /// A range of integers (milestone Q2): `a..=b`, `a..b`, `a..`, `..=b`,
    /// `..b`. Each bound is an integer or character literal, maybe
    /// negative (`PatKind::Int`), or `T.MIN`/`T.MAX` (a `Variant` with no
    /// values); `inclusive`: `..=`.
    Range { lo: Option<Box<Pattern>>, hi: Option<Box<Pattern>>, inclusive: bool },
    /// `name @ p` (milestone Q2): the whole value bound to `name`, if `p`
    /// matches it.
    At(Ident, Box<Pattern>),
    /// `..` among a tuple's or a variant's values (milestone Q2): the
    /// values not matched by the others (zero or more).
    Rest,
}

impl Pattern {
    /// The names the pattern binds, in order (at any depth).
    pub fn names(&self) -> Vec<Ident> {
        let mut out = Vec::new();
        self.collect_names(&mut out);
        out
    }

    fn collect_names(&self, out: &mut Vec<Ident>) {
        match &self.kind {
            PatKind::Bind(id) => out.push(id.clone()),
            PatKind::At(id, p) => {
                out.push(id.clone());
                p.collect_names(out);
            }
            PatKind::Variant { fields, .. } | PatKind::Builtin { fields, .. } => {
                for p in fields.iter().flatten() {
                    p.collect_names(out);
                }
            }
            PatKind::Tuple(ps) => {
                for p in ps {
                    p.collect_names(out);
                }
            }
            PatKind::Struct { fields, .. } => {
                for (_, p) in fields {
                    p.collect_names(out);
                }
            }
            // (Alternatives can't bind names: the first's, reported.)
            PatKind::Or(ps) => {
                if let Some(p) = ps.first() {
                    p.collect_names(out);
                }
            }
            PatKind::Wild | PatKind::Int(_) | PatKind::Bool(_) | PatKind::Unit | PatKind::Str(_) | PatKind::Range { .. } | PatKind::Rest => {}
        }
    }
}

#[derive(Clone, Debug)]
pub enum ForIter {
    /// `for i in lo..hi`, or `lo..=hi` when the flag is set; with
    /// adapters (milestone Q), `(lo..hi).rev().step_by(k)`, in order.
    Range(Box<Expr>, Box<Expr>, bool, Vec<RangeOp>),
    /// `for x in array_or_slice_or_str`.
    Each(Box<Expr>),
}

/// An adapter of a range in a `for` loop (milestone Q).
#[derive(Clone, Debug)]
pub enum RangeOp {
    /// `.rev()`: the other way round. The span is the word `rev`.
    Rev(Span),
    /// `.step_by(k)`: every k-th value (k above 0). The span is the call.
    StepBy(Box<Expr>, Span),
}
