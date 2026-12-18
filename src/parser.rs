//! Recursive-descent parser: tokens to the syntax tree (ast.rs).
//!
//! Errors are pushed to the diagnostics list and the failing rule returns
//! `Err(())`. Statement and item rules then resynchronise (skip to the next
//! `;`, `}` or item keyword), so a file with several mistakes reports
//! several errors.
//!
//! Precedence, loosest first (as in Rust):
//!   `..` `..=` (not chainable), `||`, `&&`, comparisons (not chainable),
//!   `|`, `^`, `&`, `<< >>`, `+ -`, `* / %`, `as`, unary `- !`, postfix
//!   (call, field, index). Inside `[ ]`, `a..b` is a slice's bounds.

use crate::ast::*;
use crate::diag::{Diag, Diags, Span};
use crate::lexer::{Tok, Token};

type PResult<T> = Result<T, ()>;

/// A receiver as parsed: its parameter (None when there is nothing to
/// check it as), and its kind (None after an error).
type Receiver = (Option<Param>, Option<(Recv, Span)>);

pub fn parse(tokens: Vec<Token>, diags: &mut Diags) -> Module {
    parse_with_roles(tokens, diags).0
}

/// What the parser decided a token is, where its spelling alone doesn't
/// say: `klc fmt` (fmt.rs) spaces tokens by it. Indexed like the tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Role {
    #[default]
    None,
    /// A prefix operator: `-x`, `!x`, `&x`, `*p` (and `-1` in a pattern or
    /// an enum's value).
    Unary,
    /// The `*` of a pointer type (`*T`, `*const T`).
    TypeStar,
    /// The `]` of a slice, `[dyn]` or array type, before the element type.
    TypeClose,
    /// The `<` of type arguments (`Option<T>`).
    AngleOpen,
    /// The token closing type arguments: `>`, or the `>>`, `>=` or `>>=`
    /// that starts with it.
    AngleClose,
    /// The `(` of a call or the `[` of an index or slice.
    Postfix,
    /// `raw` after `*` or `[]`: a word, though spelt as a name (`*raw [4]u8`).
    Word,
    /// The `:` after a register's name (`reg data : R u8 @ 0x00;`).
    RegColon,
    /// The `..` or `..=` of a range pattern with no lower bound (`..=9`,
    /// milestone Q2): written against its bound.
    RangeTo,
    /// The `..` of a range pattern with no upper bound (`5..`): written
    /// against its bound.
    RangeFrom,
    /// The `..` of a tuple or variant pattern (`(a, ..)`, milestone Q2):
    /// spaced as a pattern is.
    Rest,
    /// Any other token of a register declaration, from `reg` to its end.
    Reg,
    /// The `<` starting a qualified form, `<T as Trait>.Name` (milestone I):
    /// spaced before as any operand, not after.
    QualOpen,
    /// The word `where` starting a `where` clause (milestone I).
    Where,
    /// The `|` opening a closure's parameters (milestone J): written
    /// against the first parameter.
    ClosureOpen,
    /// The `|` closing a closure's parameters, or the `||` of a closure
    /// without parameters (milestone J): written against the last
    /// parameter.
    ClosureClose,
}

/// The `impl` block a function is parsed in (milestone R): its type, and
/// for a generic `impl` (milestone U) its parameters and the type's
/// arguments as written.
struct ImplCtx {
    ty: Ident,
    generics: Vec<GenericParam>,
    args: Vec<Ident>,
    /// The `impl`'s lifetimes and its type's lifetime arguments (milestone
    /// LT1).
    lifetimes: Vec<LifetimeParam>,
    arg_lts: Vec<Ident>,
    /// A `trait`'s or a trait's `impl`'s (milestone W): the type the
    /// receiver stands for as written (`Self` in a trait, the `impl`'s
    /// type), and what the functions are to the trait.
    head: Option<TypeExpr>,
    trait_: Option<TraitPart>,
    /// `Self` was replaced by the type's name in the block's tokens (R's
    /// way, for a non-generic struct or enum); else the resolver gives it.
    subst: bool,
    /// An inherent `impl`'s `where` clause (milestone I).
    wheres: Vec<WherePred>,
}

impl ImplCtx {
    /// `impl<T> Stack<T>`: `Self` isn't substituted, and the receiver's
    /// type has arguments (also a `trait`, and a trait's `impl` for a
    /// built-in or generic type, milestone W).
    fn generic(&self) -> bool {
        !self.subst
    }

    /// The type the block is for, written at its name: `Stack`, or
    /// `Stack<T>` with the `impl`'s parameters.
    fn own_type(&self) -> TypeExpr {
        if let Some(h) = &self.head {
            return h.clone();
        }
        if self.args.is_empty() {
            return TypeExpr { lts: self.arg_lts.clone(), kind: TypeExprKind::Name(self.ty.name.clone()), span: self.ty.span };
        }
        let args = self.args.iter().map(|a| TypeExpr { lts: Vec::new(), kind: TypeExprKind::Name(a.name.clone()), span: a.span }).collect();
        TypeExpr { lts: self.arg_lts.clone(), kind: TypeExprKind::Generic(self.ty.clone(), args), span: self.ty.span }
    }

    /// Is `t` the block's type, as `self: Self` writes it?
    fn is_self(&self, t: &TypeExpr) -> bool {
        if self.generic() && matches!(&t.kind, TypeExprKind::Name(n) if n == "Self") {
            return true;
        }
        if let Some(h) = &self.head {
            return same_type_expr(h, t);
        }
        match &t.kind {
            TypeExprKind::Name(n) => *n == self.ty.name,
            TypeExprKind::Generic(n, _) => self.generic() && n.name == self.ty.name,
            _ => false,
        }
    }
}

/// How deeply expressions, blocks, types, patterns (KF1), prefix operators
/// and `else if`s may nest, together. The parser, the checker and lowering recurse that deep, and
/// a file of 100 000 nested parentheses would overflow klc's stack (64 MB,
/// main.rs): 512 levels is far beyond real code and leaves the debug
/// build, whose frames are larger, room to spare (it survives 1000).
pub const MAX_NESTING: u32 = 512;

/// How long an expression's chains may be (KF2), with klc's full stack
/// (main.rs): a chain's links (binary operators, casts, and a call, method
/// call, field, index, `?` or type arguments after an operand) each count
/// one, and so do the levels nested in its operands (`nested`) below its
/// last link; up to MAX_NESTING levels may be nested above that. A chain
/// doesn't nest, so MAX_NESTING doesn't bound it, but every pass after the
/// parser recurses down it, and 12,000 `+`s or method calls overflowed
/// klc's stack (a SIGABRT). 16,384 is far beyond real code. With less
/// stack (an address space limit, `ulimit -v`), the limit is less
/// (`set_height`), so that a long chain is refused, not a crash.
pub const MAX_HEIGHT: u32 = 16384;

thread_local! {
    /// This thread's limit on a chain's height: MAX_HEIGHT unless klc's
    /// stack is smaller (`set_height`).
    static HEIGHT: std::cell::Cell<u32> = const { std::cell::Cell::new(MAX_HEIGHT) };
}

/// The height limit for this thread's parses (main.rs, from the stack it
/// has; at most MAX_HEIGHT).
pub fn set_height(h: u32) {
    HEIGHT.with(|c| c.set(h.min(MAX_HEIGHT)));
}

/// `parse`, and each token's role (fmt.rs).
pub fn parse_with_roles(tokens: Vec<Token>, diags: &mut Diags) -> (Module, Vec<Role>) {
    let roles = vec![Role::None; tokens.len()];
    let move_decl = move_scan(&tokens);
    let mut p = Parser { toks: tokens, pos: 0, impls: Vec::new(), diags, no_struct: false, in_cast: false, body_depth: 0, bound_lts: Vec::new(), t_outlives: Vec::new(), roles, intrinsic_next: false, depth: 0, too_deep: false, height: 0, too_long: false, bound_subject: None, move_decl, move_names: Vec::new(), lt_cuts: Vec::new() };
    let mut m = p.module();
    m.move_names = std::mem::take(&mut p.move_names);
    m.lt_cuts = std::mem::take(&mut p.lt_cuts);
    (m, p.roles)
}

/// The `move` scan (milestone J, plan §30.3): `move` starts a closure only
/// in a file whose every other identifier token `move` is followed by `|`
/// or `||`, "other" leaving out a `move` after `.` (a field, method or
/// variant), after `fn` (a declaration) and before `(` (a call or a
/// declaration). None when the file's `move`s allow closures; else the
/// first other `move` (one that may name a value: `let move`, a parameter,
/// `use m.{move}`).
pub fn move_scan(toks: &[Token]) -> Option<Span> {
    for (i, t) in toks.iter().enumerate() {
        if !matches!(&t.tok, Tok::Ident(n) if n == "move") {
            continue;
        }
        let before = if i > 0 { Some(&toks[i - 1].tok) } else { None };
        let after = toks.get(i + 1).map(|t| &t.tok);
        if matches!(before, Some(Tok::Dot | Tok::Fn)) || matches!(after, Some(Tok::LParen | Tok::Pipe | Tok::OrOr)) {
            continue;
        }
        return Some(t.span);
    }
    None
}

struct Parser<'a> {
    toks: Vec<Token>,
    pos: usize,
    /// Each `impl T` header (ast::Module::impls).
    impls: Vec<ImplHeader>,
    diags: &'a mut Diags,
    /// Set while parsing the head of `if`, `while` and `for`, where `x {`
    /// starts the body rather than a struct literal (Rust's rule).
    no_struct: bool,
    /// Parsing the type after `as`: `x as i8 < 0` compares, so a built-in
    /// type without parameters takes no `<` type arguments there (milestone
    /// U; before, only `Option` and `Result` took them).
    in_cast: bool,
    /// Inside a function's body (milestone LT1, LD112): a lifetime written
    /// in a type there is refused, but `'_`.
    body_depth: u32,
    /// The lifetimes named by `T: 'a` bounds since the last check
    /// (milestone LT1, LT1f-4).
    bound_lts: Vec<Ident>,
    /// Each `T: 'a` since the last function: its type parameter's name and
    /// the lifetime (milestone LT2u, LD604: read for plain view arguments).
    t_outlives: Vec<(String, Ident)>,
    /// Each token's role, for the formatter.
    roles: Vec<Role>,
    /// The next function has `#[intrinsic]` (milestone H): it may end in
    /// `;` without a body.
    intrinsic_next: bool,
    /// How deeply the rules that recurse are nested (`nested`).
    depth: u32,
    /// The nesting limit was reported (once per file).
    too_deep: bool,
    /// The height of the parts parsed so far at this level (KF2): each
    /// `nested` level and each link of a chain (`chain_link`) adds one to
    /// the tallest part under it; `nested` and the chains keep the tallest
    /// of the parts beside each other.
    height: u32,
    /// The chain limit was reported (once per file).
    too_long: bool,
    /// The type parameter whose bounds are being parsed (milestone I: the
    /// associated type bound's help names it).
    bound_subject: Option<String>,
    /// The file names a value `move` (`move_scan`), here: `move |` is then
    /// main's parse, an operand and an operator (milestone J).
    move_decl: Option<Span>,
    /// `ast::Module::move_names`.
    move_names: Vec<(Span, Span)>,
    /// `ast::Module::lt_cuts`.
    lt_cuts: Vec<(u32, Span)>,
}

impl Parser<'_> {
    // ---- token helpers -------------------------------------------------

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, k: usize) -> &Tok {
        &self.toks[(self.pos + k).min(self.toks.len() - 1)].tok
    }

    fn span(&self) -> Span {
        self.toks[self.pos].span
    }

    fn peek_span_at(&self, k: usize) -> Span {
        self.toks[(self.pos + k).min(self.toks.len() - 1)].span
    }

    /// Span of the most recently consumed token.
    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }

    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if t.tok != Tok::Eof {
            self.pos += 1;
        }
        t
    }

    /// Run `f` one level deeper, or fail with an error if that is more than
    /// MAX_NESTING levels.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.depth >= MAX_NESTING {
            if !self.too_deep {
                self.too_deep = true;
                self.diags.error(self.span(), format!("this is nested too deeply: more than {MAX_NESTING} levels of expressions, blocks, types, patterns or `else if`s"));
            }
            return Err(());
        }
        self.depth += 1;
        let beside = std::mem::replace(&mut self.height, 0);
        let r = f(self);
        self.height = beside.max(self.height + 1);
        self.depth -= 1;
        r
    }

    /// The start of a chain (KF2): the height of the parts beside it,
    /// for `chain_end`; its first operand's is counted from 0.
    fn chain_start(&mut self) -> u32 {
        std::mem::replace(&mut self.height, 0)
    }

    /// One more link of a chain of height `h` (KF2), whose new part (an
    /// operand, the arguments, an index), parsed since the last link, is
    /// `self.height` tall; `at` is its operator. Fails, with an error, past
    /// this thread's limit (`set_height`, MAX_HEIGHT at most).
    fn chain_link(&mut self, h: u32, at: Span) -> PResult<u32> {
        let h = h.max(self.height) + 1;
        self.height = 0;
        let max = HEIGHT.with(|c| c.get());
        if h > max {
            if !self.too_long {
                self.too_long = true;
                self.diags.push(
                    crate::diag::Diag::error(at, format!("this expression is too long: more than {max} levels of operators, calls, fields, indexes and casts, with what is nested in them"))
                        .help(format!("split it up with `let`s (the limit depends on the stack klc has: {MAX_HEIGHT} with its full stack, less under an address space limit)")),
                );
            }
            return Err(());
        }
        Ok(h)
    }

    /// A part of a chain of height `h` that isn't a link of its own (KF2: a
    /// method call's arguments), `self.height` tall.
    fn chain_join(&mut self, h: u32) -> u32 {
        let h = h.max(self.height);
        self.height = 0;
        h
    }

    /// The end of a chain of height `h` (KF2), beside parts of height
    /// `beside` (`chain_start`).
    fn chain_end(&mut self, beside: u32, h: u32) {
        self.height = beside.max(h);
    }

    /// Mark the next token's role (fmt.rs).
    fn mark(&mut self, r: Role) {
        if let Some(x) = self.roles.get_mut(self.pos) {
            *x = r;
        }
    }

    fn at(&self, t: &Tok) -> bool {
        self.peek() == t
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.at(t) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn error_here(&mut self, what: &str) {
        if matches!(self.peek(), Tok::Error) {
            return; // the lexer has explained this one
        }
        if matches!(self.peek(), Tok::Eof) && self.diags.has_errors() {
            return; // most likely a consequence of the earlier error
        }
        let found = self.peek().describe();
        // A missing `;` is shown just after the previous token, where it
        // belongs, rather than at the start of the next line.
        let span = if what.starts_with("`;`") && self.pos > 0 {
            let end = self.prev_span().hi;
            Span { lo: end, hi: end + 1 }
        } else {
            self.span()
        };
        self.diags.error(span, format!("expected {what}, found {found}"));
    }

    fn expect(&mut self, t: &Tok, what: &str) -> PResult<Span> {
        if self.at(t) {
            Ok(self.bump().span)
        } else {
            self.error_here(what);
            Err(())
        }
    }

    fn ident(&mut self, what: &str) -> PResult<Ident> {
        if let Tok::Ident(name) = self.peek() {
            let name = name.clone();
            let span = self.bump().span;
            Ok(Ident { name, span })
        } else {
            self.error_here(what);
            Err(())
        }
    }

    /// An array length: a constant expression, evaluated by names.rs.
    fn length(&mut self) -> PResult<Expr> {
        if matches!(self.peek(), Tok::RBracket | Tok::Semi | Tok::Eof) {
            self.error_here("an array length (a constant such as `16` or `SIZE * 2`)");
            return Err(());
        }
        self.with_no_struct(false, |p| p.expr())
    }

    /// Run `f` with the struct-literal restriction set to `no_struct`.
    fn with_no_struct<T>(&mut self, no_struct: bool, f: impl FnOnce(&mut Self) -> T) -> T {
        let saved = self.no_struct;
        self.no_struct = no_struct;
        let r = f(self);
        self.no_struct = saved;
        r
    }

    // ---- items ---------------------------------------------------------

    /// Is the next token the contextual keyword `kw` followed by a name
    /// (`device Uart`, `use board`)? Then it starts an item.
    fn at_contextual_item(&self, kw: &str) -> bool {
        matches!(self.peek(), Tok::Ident(k) if k == kw) && matches!(self.peek_at(1), Tok::Ident(_))
    }

    /// `impl Name` or `impl<T> Name<T>` (milestone U).
    fn at_impl(&self) -> bool {
        self.at_contextual_item("impl") || (matches!(self.peek(), Tok::Ident(k) if k == "impl") && *self.peek_at(1) == Tok::Lt)
    }

    /// `extern fn` or `export fn` (contextual words: `extern` and `export`
    /// stay ordinary names elsewhere).
    fn at_abi_fn(&self) -> bool {
        matches!(self.peek(), Tok::Ident(k) if k == "extern" || k == "export") && matches!(self.peek_at(1), Tok::Fn)
    }

    /// `test fn` (milestone P; `test` stays an ordinary name elsewhere).
    fn at_test_fn(&self) -> bool {
        matches!(self.peek(), Tok::Ident(k) if k == "test") && matches!(self.peek_at(1), Tok::Fn)
    }

    /// `unsafe fn` (or `unsafe extern fn`, rejected in fn_decl).
    fn at_unsafe_fn(&self) -> bool {
        self.at(&Tok::Unsafe) && match self.peek_at(1) {
            Tok::Fn => true,
            Tok::Ident(k) => (k == "extern" || k == "export") && matches!(self.peek_at(2), Tok::Fn),
            _ => false,
        }
    }

    fn module(&mut self) -> Module {
        let mut items = Vec::new();
        let mut broken = Vec::new();
        let mut uses = Vec::new();
        while !self.at(&Tok::Eof) {
            if self.at_contextual_item("use") {
                match self.use_decl() {
                    Ok(u) => uses.push(u),
                    Err(()) => self.sync_item(),
                }
                continue;
            }
            if self.at_impl() {
                self.impl_decl(&mut items, &mut broken);
                continue;
            }
            // `trait Name { ... }` (milestone W).
            if self.at_trait() {
                self.trait_decl(false, &mut items, &mut broken);
                continue;
            }
            if matches!(self.peek(), Tok::Ident(p) if p == "pub") && {
                let save = self.pos;
                self.pos += 1;
                let t = self.at_trait();
                self.pos = save;
                t
            } {
                self.bump();
                self.trait_decl(true, &mut items, &mut broken);
                continue;
            }
            if self.at(&Tok::Unsafe) && matches!(self.peek_at(1), Tok::Ident(t) if t == "trait") && matches!(self.peek_at(2), Tok::Ident(_)) {
                self.diags.push(
                    crate::diag::Diag::error(self.span(), "Kl has no `unsafe trait`")
                        .note(None, "an `unsafe trait` makes its implementations promise what the compiler can't check; Kl's traits are all safe"),
                );
                self.bump();
                self.trait_decl(false, &mut items, &mut broken);
                continue;
            }
            // `#[...]` attributes (milestone H), before `pub`.
            let mut attrs = self.attrs();
            // An enum takes `#[derive(...)]` (milestone W) and
            // `#[allow(...)]` (milestone A) only: any other attribute is
            // refused as before.
            let on_enum = {
                let k = usize::from(matches!(self.peek(), Tok::Ident(p) if p == "pub"));
                *self.peek_at(k) == Tok::Enum
            };
            if on_enum && attrs.iter().any(|a| a.name.name != "derive" && a.name.name != "allow") {
                let span = attrs[0].span.to(attrs[attrs.len() - 1].span);
                self.diags.push(
                    crate::diag::Diag::error(span, "an attribute must come before a struct, a top-level variable or a function")
                        .note(None, "`#[repr(...)]` goes on a struct, `#[unsafe(link_section = \"...\")]` and `#[align(N)]` on a top-level variable"),
                );
                attrs.retain(|a| a.name.name == "derive" || a.name.name == "allow");
            }
            if !attrs.is_empty() && !self.at_attr_target() {
                let span = attrs[0].span.to(attrs[attrs.len() - 1].span);
                self.diags.push(
                    crate::diag::Diag::error(span, "an attribute must come before a struct, a top-level variable or a function")
                        .note(None, "`#[repr(...)]` goes on a struct, `#[unsafe(link_section = \"...\")]` and `#[align(N)]` on a top-level variable"),
                );
            }
            self.intrinsic_next = attrs.iter().any(|a| a.name.name == "intrinsic");
            // `pub` before an item another module may use.
            let public = self.at_pub();
            if public {
                let at = self.bump().span;
                let what = match self.peek() {
                    Tok::Fn | Tok::Struct | Tok::Enum | Tok::Let | Tok::Var => None,
                    _ if self.at_shared() || self.at_abi_fn() || self.at_unsafe_fn() || self.at_extern_global() || self.at_contextual_item("union") => None,
                    _ if self.at_contextual_item("device") => Some("a device is visible in every module, so it takes no `pub`"),
                    _ if self.at_contextual_item("interrupt") || self.at_every() => Some("a handler belongs to the program, not to a module's interface, so it takes no `pub`"),
                    _ if self.at_contextual_item("use") => Some("`use` brings a module in for this file only; it can't be `pub`"),
                    _ if self.at_impl() => Some("an `impl` block isn't exported itself: write `pub` before each method other modules may call"),
                    _ if self.at_test_fn() => Some("a test belongs to its module and only `klc test` runs it, so it takes no `pub`"),
                    _ => {
                        self.error_here("`fn`, `struct`, `enum`, `let` or `var` after `pub`");
                        self.sync_item();
                        continue;
                    }
                };
                if let Some(why) = what {
                    self.diags.push(crate::diag::Diag::error(at, "`pub` isn't allowed here").note(None, why));
                }
            }
            // The item's name, if the parse gets that far.
            let at = if self.at_unsafe_fn() {
                if matches!(self.peek_at(1), Tok::Fn) { 2 } else { 3 }
            } else if self.at_shared() || self.at_abi_fn() || self.at_test_fn() || self.at_extern_global() {
                2
            } else {
                1
            };
            let name = match self.peek_at(at) {
                Tok::Ident(n) => Some(n.clone()),
                _ => None,
            };
            let r = match self.peek() {
                Tok::Fn => self.fn_decl().map(|mut f| {
                    f.public = public;
                    Item::Fn(f)
                }),
                _ if self.at_abi_fn() || self.at_unsafe_fn() => self.fn_decl().map(|mut f| {
                    f.public = public;
                    Item::Fn(f)
                }),
                _ if self.at_test_fn() => {
                    let at = self.bump().span; // `test`
                    self.fn_decl().map(|mut f| {
                        f.test = Some(at);
                        Item::Fn(f)
                    })
                }
                Tok::Struct => self.struct_decl().map(|mut d| {
                    d.public = public;
                    Item::Struct(d)
                }),
                _ if self.at_contextual_item("union") => self.struct_decl().map(|mut d| {
                    d.public = public;
                    Item::Struct(d)
                }),
                Tok::Enum => self.enum_decl().map(|mut d| {
                    d.public = public;
                    Item::Enum(d)
                }),
                Tok::Let | Tok::Var => self.global_decl().map(|mut g| {
                    g.public = public;
                    Item::Global(g)
                }),
                _ if self.at_shared() => self.global_decl().map(|mut g| {
                    g.public = public;
                    Item::Global(g)
                }),
                _ if self.at_extern_global() => self.extern_global_decl().map(|mut g| {
                    g.public = public;
                    Item::Global(g)
                }),
                _ if self.at_contextual_item("device") => self.device_decl().map(Item::Device),
                _ if self.at_contextual_item("interrupt") => self.interrupt_decl().map(Item::Interrupt),
                _ if self.at_every() => self.every_decl().map(Item::Every),
                _ if self.at_impl() => {
                    // After `pub` (reported).
                    self.impl_decl(&mut items, &mut broken);
                    continue;
                }
                _ if self.at_contextual_item("use") => {
                    // After `pub` (reported): parse it as a `use`.
                    match self.use_decl() {
                        Ok(u) => uses.push(u),
                        Err(()) => self.sync_item(),
                    }
                    continue;
                }
                Tok::Const => {
                    self.const_item();
                    Err(())
                }
                _ => {
                    self.error_here("`fn`, `struct`, `enum`, `device`, `use`, a variable, `interrupt`, `every` or `test fn`");
                    Err(())
                }
            };
            match r {
                Ok(mut item) => {
                    match &mut item {
                        Item::Fn(f) => f.attrs = attrs,
                        Item::Struct(d) => d.attrs = attrs,
                        Item::Enum(d) => d.attrs = attrs,
                        Item::Global(g) => g.attrs = attrs,
                        _ => {}
                    }
                    items.push(item)
                }
                Err(()) => {
                    broken.extend(name);
                    self.sync_item();
                }
            }
        }
        Module { items, uses, broken, mods: Default::default(), impls: std::mem::take(&mut self.impls), move_names: Vec::new(), lt_cuts: Vec::new() }
    }

    /// Attributes before an item (milestone H): `#[name]`, `#[name(args)]`,
    /// `#[name = "text"]`, and `#[unsafe(...)]` around one. One that fails
    /// to parse is skipped to its `]`.
    fn attrs(&mut self) -> Vec<Attr> {
        let mut out = Vec::new();
        while self.at(&Tok::Hash) {
            match self.attr() {
                Ok(a) => out.push(a),
                Err(()) => {
                    while !matches!(self.peek(), Tok::RBracket | Tok::Eof | Tok::LBrace | Tok::Semi) {
                        self.bump();
                    }
                    self.eat(&Tok::RBracket);
                }
            }
        }
        out
    }

    fn attr(&mut self) -> PResult<Attr> {
        let start = self.bump().span; // `#`
        self.expect(&Tok::LBracket, "`[` (an attribute is written `#[name]`)")?;
        // `#[unsafe(link_section = ".x")]`: Rust 2024's unsafe attribute.
        let unsafe_ = if self.at(&Tok::Unsafe) {
            let sp = self.bump().span;
            self.expect(&Tok::LParen, "`(` (an unsafe attribute is written `#[unsafe(name = \"...\")]`)")?;
            Some(sp)
        } else {
            None
        };
        let name = self.ident("an attribute's name")?;
        let args = if self.at(&Tok::LParen) { Some(self.attr_args()?) } else { None };
        let value = if args.is_none() && self.eat(&Tok::Eq) {
            match self.peek().clone() {
                Tok::Str(text) => {
                    let sp = self.bump().span;
                    Some((text, sp))
                }
                _ => {
                    self.error_here("a string after `=`");
                    return Err(());
                }
            }
        } else {
            None
        };
        if unsafe_.is_some() {
            self.expect(&Tok::RParen, "`)` (closing `unsafe(`)")?;
        }
        let end = self.expect(&Tok::RBracket, "`]`")?;
        Ok(Attr { name, args, value, unsafe_, span: start.to(end) })
    }

    /// `(a, b(c), 16)`, an attribute's arguments (`(` is next).
    fn attr_args(&mut self) -> PResult<Vec<AttrArg>> {
        self.bump();
        let mut v = Vec::new();
        while !self.at(&Tok::RParen) {
            if let Tok::Int(n) = self.peek().clone() {
                let sp = self.bump().span;
                v.push(AttrArg::Int(n, sp));
            } else {
                let id = self.ident("an attribute's argument")?;
                if self.at(&Tok::LParen) {
                    let inner = self.attr_args()?;
                    let sp = id.span.to(self.prev_span());
                    v.push(AttrArg::Call(id, inner, sp));
                } else {
                    v.push(AttrArg::Word(id));
                }
            }
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)` or `,`")?;
        Ok(v)
    }

    /// Can an attribute stand before what comes next: a struct, a
    /// top-level variable or a function (after an optional `pub`)?
    fn at_attr_target(&self) -> bool {
        let k = usize::from(matches!(self.peek(), Tok::Ident(p) if p == "pub"));
        match self.peek_at(k) {
            Tok::Fn | Tok::Struct | Tok::Enum | Tok::Let | Tok::Var | Tok::Unsafe => true,
            Tok::Ident(n) => matches!(n.as_str(), "shared" | "extern" | "export") || (n == "union" && matches!(self.peek_at(k + 1), Tok::Ident(_))),
            _ => false,
        }
    }

    /// `pub` before an item.
    fn at_pub(&self) -> bool {
        matches!(self.peek(), Tok::Ident(k) if k == "pub")
            && match self.peek_at(1) {
                Tok::Fn | Tok::Struct | Tok::Enum | Tok::Let | Tok::Var | Tok::Unsafe => true,
                Tok::Ident(n) => matches!(n.as_str(), "shared" | "device" | "interrupt" | "every" | "use" | "extern" | "export" | "impl")
                    || (n == "union" && matches!(self.peek_at(2), Tok::Ident(_)))
                    || (n == "test" && matches!(self.peek_at(2), Tok::Fn)),
                _ => false,
            }
    }

    /// `use NAME;` or `use NAME.{a, b};` (`use` is next).
    fn use_decl(&mut self) -> PResult<Use> {
        let start = self.bump().span; // `use`
        let name = self.ident("a module name")?;
        let mut names = Vec::new();
        let listed = self.at(&Tok::Dot);
        if self.eat(&Tok::Dot) {
            if !self.at(&Tok::LBrace) {
                self.diags.push(
                    crate::diag::Diag::error(self.span(), "expected `{` and the names to bring in")
                        .note(None, format!("write `use {}.{{a, b}};` to use a module's items without `{}.` (there are no glob imports)", name.name, name.name)),
                );
                return Err(());
            }
            self.bump();
            while !self.at(&Tok::RBrace) {
                names.push(self.ident("a name to bring in")?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            let close = self.expect(&Tok::RBrace, "`}` or `,`")?;
            if names.is_empty() {
                self.diags.error(close, "`use NAME.{}` brings in nothing: list some names, or write `use NAME;`");
            }
        }
        let end = self.expect(&Tok::Semi, "`;`")?;
        Ok(Use { name, names, listed, span: start.to(end) })
    }

    /// After an error at item level: skip to the next `fn`, `struct` or
    /// `enum` that is outside any braces.
    fn sync_item(&mut self) {
        let mut depth = 0i32;
        // Always make progress.
        if !self.at(&Tok::Eof) {
            match self.bump().tok {
                Tok::LBrace => depth += 1,
                Tok::RBrace => depth -= 1,
                _ => {}
            }
        }
        loop {
            match self.peek() {
                Tok::Eof => return,
                // `fn NAME`, not a function type such as `f: fn(i64)`.
                Tok::Fn | Tok::Struct | Tok::Enum if depth <= 0 && matches!(self.peek_at(1), Tok::Ident(_)) => return,
                _ if depth <= 0
                    && (self.at_contextual_item("device")
                        || self.at_contextual_item("union")
                        || self.at_impl()
                        || self.at_trait()
                        || self.at_pub()
                        || self.at_contextual_item("use")
                        || self.at_contextual_item("interrupt")
                        || self.at_shared()
                        || self.at_abi_fn()
                        || self.at_extern_global()
                        || self.at_unsafe_fn()
                        || self.at_test_fn()
                        || self.at_every()) =>
                {
                    return;
                }
                Tok::Let | Tok::Var if depth <= 0 => return,
                Tok::Hash if depth <= 0 && *self.peek_at(1) == Tok::LBracket => return,
                Tok::LBrace => depth += 1,
                Tok::RBrace => depth -= 1,
                _ => {}
            }
            self.bump();
        }
    }

    /// `const NAME = ...` (as in Rust or C): Kl's constants are `let`s.
    fn const_item(&mut self) {
        self.diags.push(
            crate::diag::Diag::error(self.span(), "Kl has no `const` declarations: a constant is `let NAME = value;`")
                .note(None, "`const` only makes read-only views: `*const T` and `[]const T`"),
        );
    }

    /// `shared var` or `shared let` (the latter is rejected later).
    fn at_shared(&self) -> bool {
        matches!(self.peek(), Tok::Ident(k) if k == "shared") && matches!(self.peek_at(1), Tok::Var | Tok::Let)
    }

    /// `every N`.
    fn at_every(&self) -> bool {
        matches!(self.peek(), Tok::Ident(k) if k == "every") && matches!(self.peek_at(1), Tok::Int(_))
    }

    /// `[shared] var NAME [: T] = e;` or `let NAME [: T] = e;` at the top level.
    fn global_decl(&mut self) -> PResult<GlobalDecl> {
        let shared = if self.at_shared() { Some(self.bump().span) } else { None };
        let mutable = self.bump().tok == Tok::Var;
        let name = self.ident("a variable name")?;
        if self.at(&Tok::Lt) {
            self.diags.push(
                crate::diag::Diag::error(self.span(), format!("a top-level variable can't be generic: `{}` has one type", name.name))
                    .note(None, "Kl has no generic constants: only functions, structs, enums and `impl` blocks take type parameters"),
            );
            return Err(());
        }
        let ty = if self.eat(&Tok::Colon) { Some(self.type_expr()?) } else { None };
        if !self.at(&Tok::Eq) {
            self.error_here("`=` and an initial value (variables must be initialised)");
            return Err(());
        }
        self.bump();
        let init = self.expr()?;
        self.expect(&Tok::Semi, "`;`")?;
        Ok(GlobalDecl { name, public: false, mutable, shared, ty, init, attrs: Vec::new(), extern_: None, owner: None })
    }

    /// `extern let NAME: T;` or `extern var NAME: T;` (milestone Q2): `extern`
    /// is a word only before `fn`, `let` and `var`.
    fn at_extern_global(&self) -> bool {
        matches!(self.peek(), Tok::Ident(k) if k == "extern") && matches!(self.peek_at(1), Tok::Let | Tok::Var)
    }

    /// `extern let NAME: T;` or `extern var NAME: T;`: a C global, declared
    /// with its type and no value (C defines it).
    fn extern_global_decl(&mut self) -> PResult<GlobalDecl> {
        use crate::diag::Diag;
        let at = self.bump().span; // `extern`
        let mutable = self.bump().tok == Tok::Var;
        let word = if mutable { "var" } else { "let" };
        let name = self.ident("a variable name")?;
        if !self.at(&Tok::Colon) {
            self.diags.push(
                Diag::error(self.span(), format!("a C global needs its type: `extern {word} {}: T;`", name.name))
                    .note(Some(at), "`extern` declares a variable C defines, and the compiler can't see C's declaration"),
            );
            return Err(());
        }
        self.bump();
        let ty = self.type_expr()?;
        if self.at(&Tok::Eq) {
            let eq = self.bump().span;
            let v = self.expr()?;
            self.diags.push(
                Diag::error(eq.to(v.span), format!("an `extern {word}` has no value here: `{}` is a C variable, and C gives it its value", name.name))
                    .note(Some(at), "`extern` declares a variable defined in C (in a C file or library klc links)")
                    .help(format!("end the declaration after the type, or remove `extern` to define the variable in Kl (`{word} {}: T = value;`)", name.name))
                    .fix("remove the value", vec![(Span { lo: ty.span.hi, hi: v.span.hi }, String::new())]),
            );
        }
        self.expect(&Tok::Semi, "`;` (an `extern` variable is declared without a value)")?;
        let end = self.prev_span();
        let init = Expr { kind: ExprKind::Unit, span: end };
        Ok(GlobalDecl { name, public: false, mutable, shared: None, ty: Some(ty), init, attrs: Vec::new(), extern_: Some(at), owner: None })
    }

    /// `interrupt Dev.source { body }`.
    fn interrupt_decl(&mut self) -> PResult<InterruptDecl> {
        let start = self.bump().span; // `interrupt`
        let device = self.ident("a device name")?;
        self.expect(&Tok::Dot, "`.` and the interrupt's name (`interrupt Timer.tick { ... }`)")?;
        let source = self.ident("the interrupt's name")?;
        let span = start.to(source.span);
        let body = self.block()?;
        Ok(InterruptDecl { device, source, body, span })
    }

    /// `every N ms { body }`.
    fn every_decl(&mut self) -> PResult<EveryDecl> {
        let start = self.bump().span; // `every`
        let period = self.int_lit("the period (an integer literal)")?;
        let unit = match self.peek() {
            Tok::Ident(u) if u == "ms" || u == "s" => self.ident("a unit")?,
            _ => {
                self.error_here("a unit, `ms` or `s` (`every 100 ms { ... }`)");
                return Err(());
            }
        };
        let span = start.to(unit.span);
        let body = self.block()?;
        Ok(EveryDecl { period, unit, body, span })
    }

    /// `fn NAME(...) -> R { ... }`, `extern fn NAME(...) -> R;` or
    /// `export fn NAME(...) -> R { ... }`.
    fn fn_decl(&mut self) -> PResult<FnDecl> {
        self.fn_decl_in(None)
    }

    /// A function, of the `impl` block for the type `of` if given (then
    /// its first parameter may be a receiver).
    fn fn_decl_in(&mut self, of: Option<&ImplCtx>) -> PResult<FnDecl> {
        let unsafe_ = if self.at(&Tok::Unsafe) { Some(self.bump().span) } else { None };
        let abi = match self.peek() {
            Tok::Ident(k) if k == "extern" => FnAbi::Extern(self.bump().span),
            Tok::Ident(k) if k == "export" => FnAbi::Export(self.bump().span),
            _ if self.intrinsic_next && of.is_none() => FnAbi::Intrinsic,
            _ => FnAbi::Kl,
        };
        self.expect(&Tok::Fn, "`fn`")?;
        let name = self.ident("a function name")?;
        let mut lifetimes = Vec::new();
        self.bound_lts.clear();
        self.t_outlives.clear();
        let generics = if self.at(&Tok::Lt) { self.generic_params(&mut lifetimes)? } else { Vec::new() };
        if let (Some(at), FnAbi::Extern(_) | FnAbi::Export(_)) = (unsafe_, abi) {
            let why = if matches!(abi, FnAbi::Extern(_)) {
                "every call of an `extern fn` needs `unsafe` already"
            } else {
                "C calls an `export fn`, so `unsafe` would say nothing to C; write an `unsafe fn` that the export calls"
            };
            self.diags.push(
                crate::diag::Diag::error(at, "`unsafe` can't go with `extern` or `export`").note(None, why).help("leave out `unsafe`").fix("remove `unsafe`", vec![(at, String::new())]),
            );
        }
        self.expect(&Tok::LParen, "`(`")?;
        let mut params = Vec::new();
        let mut recv = None;
        let mut variadic = None;
        while !self.at(&Tok::RParen) {
            if self.at(&Tok::DotDotDot) {
                variadic = Some(self.variadic_dots(abi, &name, params.is_empty())?);
                break;
            }
            if self.at_receiver() {
                let first = params.is_empty() && recv.is_none();
                let (p, r) = self.receiver(of, first)?;
                if r.is_some() {
                    recv = r;
                }
                params.extend(p);
                if !self.eat(&Tok::Comma) {
                    break;
                }
                continue;
            }
            let pname = self.ident("a parameter name")?;
            self.expect(&Tok::Colon, "`:` and the parameter's type")?;
            let ty = self.type_expr()?;
            params.push(Param { name: pname, ty });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)` or `,`")?;
        let ret = if self.eat(&Tok::Arrow) { Some(self.type_expr()?) } else { None };
        let wheres = self.where_clause()?;
        // (The lifetimes `T: 'a` names are declared: the function's or its
        // `impl`'s. In an `impl` that writes none, its type's declared
        // names are bound (LD6), which the parser doesn't know. LT1f-4.)
        let named = std::mem::take(&mut self.bound_lts);
        if of.is_none_or(|c| !c.lifetimes.is_empty()) {
            for l in named {
                let known = l.name == "static" || l.name == "_" || lifetimes.iter().any(|x| x.name.name == l.name) || of.is_some_and(|c| c.lifetimes.iter().any(|x| x.name.name == l.name));
                if !known {
                    self.diags.push(crate::diag::Diag::error(l.span, format!("`'{}` isn't declared: add it to the function's generics, `fn {}<'{}>`", l.name, name.name, l.name)));
                }
            }
        }
        let body = match abi {
            FnAbi::Extern(at) => {
                if self.at(&Tok::LBrace) {
                    self.diags.push(
                        crate::diag::Diag::error(self.span(), format!("an `extern fn` has no body: `{}` is a C function, defined in C", name.name))
                            .note(Some(at), "`extern` declares a function written in C (in a C file or library klc links)")
                            .help("end the declaration with `;`, or remove `extern` to write the function in Kl (`export fn` lets C call it)"),
                    );
                    self.block()?;
                } else {
                    self.expect(&Tok::Semi, "`;` (an `extern fn` is declared without a body)")?;
                }
                let at = self.prev_span();
                Block { stmts: Vec::new(), tail: None, span: at }
            }
            // `#[intrinsic] fn name(...) -> R;` (milestone H): klc makes
            // each call's code.
            FnAbi::Intrinsic if self.at(&Tok::Semi) => {
                let at = self.bump().span;
                Block { stmts: Vec::new(), tail: None, span: at }
            }
            // A trait's required method (milestone W).
            _ if self.at(&Tok::Semi) && matches!(of.and_then(|c| c.trait_.as_ref()), Some(TraitPart::Decl { .. })) => {
                let at = self.bump().span;
                let t_outlives = std::mem::take(&mut self.t_outlives);
                let mut f = FnDecl { name, public: false, generics, lifetimes, abi, unsafe_, params, variadic, ret, wheres, t_outlives, body: Block { stmts: Vec::new(), tail: None, span: at }, method: None, test: None, attrs: Vec::new() };
                f.method = of.map(|c| MethodDecl { ty: c.ty.clone(), recv, generics: c.generics.clone(), args: c.args.clone(), lifetimes: c.lifetimes.clone(), trait_: Some(TraitPart::Decl { provided: false }), wheres: c.wheres.clone() });
                return Ok(f);
            }
            _ if self.at(&Tok::Semi) => {
                self.diags.push(
                    crate::diag::Diag::error(self.span(), "expected `{` and the function's body")
                        .help(format!("a function written in C is declared `extern fn {}(...);`", name.name)),
                );
                return Err(());
            }
            _ => {
                self.body_depth += 1;
                let b = self.block();
                self.body_depth -= 1;
                b?
            }
        };
        let method = of.map(|c| MethodDecl { ty: c.ty.clone(), recv, generics: c.generics.clone(), args: c.args.clone(), lifetimes: c.lifetimes.clone(), trait_: c.trait_.clone(), wheres: c.wheres.clone() });
        let t_outlives = std::mem::take(&mut self.t_outlives);
        Ok(FnDecl { name, public: false, generics, lifetimes, abi, unsafe_, params, variadic, ret, wheres, t_outlives, body, method, test: None, attrs: Vec::new() })
    }

    /// The `...` of a variadic `extern fn` (milestone Q2), next: last, and
    /// after at least one named parameter, as in C and Rust. Anywhere else
    /// it is reported (and given back, so that the rest still parses).
    fn variadic_dots(&mut self, abi: FnAbi, name: &Ident, first: bool) -> PResult<Span> {
        use crate::diag::Diag;
        let at = self.bump().span;
        match abi {
            FnAbi::Extern(_) if first => self.diags.push(
                Diag::error(at, format!("`...` needs a named parameter before it: C's variadic functions have at least one (`extern fn {}(fmt: *const u8, ...)`)", name.name))
                    .note(None, "the C function reads the named parameters to know what the others are (printf's format string, a count)"),
            ),
            FnAbi::Extern(_) => {}
            FnAbi::Export(_) => self.diags.push(
                Diag::error(at, "an `export fn` can't be variadic: Kl can't define a function taking `...`")
                    .note(None, "Kl reads no C `va_list` (Rust's own `...` definitions, `c_variadic`, are unstable)")
                    .help("take the values as fixed parameters, or a pointer to an array of them and its length"),
            ),
            _ => self.diags.push(
                Diag::error(at, "only an `extern fn` (a C function) can take `...`")
                    .note(None, "`...` declares a C variadic function such as `printf`; Kl's own functions have a fixed parameter list")
                    .help("take a slice (`[]const T`) for any number of values"),
            ),
        }
        if !self.at(&Tok::RParen) {
            self.error_here("`)`: `...` comes last, after the named parameters");
            return Err(());
        }
        Ok(at)
    }

    /// Is a receiver next in a parameter list: `self` (not `self_x`) or
    /// `var self`?
    fn at_receiver(&self) -> bool {
        matches!(self.peek(), Tok::Ident(n) if n == "self") || (self.at(&Tok::Var) && matches!(self.peek_at(1), Tok::Ident(n) if n == "self"))
    }

    /// A receiver, `self`, `var self` or `self: Self` (the next tokens),
    /// as the parameter `self` of the type it stands for, for a function
    /// of `impl of`. One anywhere else (`first` false, or not in an
    /// `impl`) is reported, and None given for its kind.
    fn receiver(&mut self, of: Option<&ImplCtx>, first: bool) -> PResult<Receiver> {
        use crate::diag::Diag;
        let var = if self.at(&Tok::Var) { Some(self.bump().span) } else { None };
        let me = self.ident("`self`")?;
        let mut span = var.map_or(me.span, |v| v.to(me.span));
        let written = if self.eat(&Tok::Colon) {
            let t = self.type_expr()?;
            span = span.to(t.span);
            Some(t)
        } else {
            None
        };
        let Some(of) = of else {
            self.diags.push(
                Diag::error(span, "`self` is a method's receiver, and this function isn't in an `impl` block")
                    .note(None, "a method is declared in `impl Type { ... }`, and called `value.method(...)`")
                    .help("rename the parameter, or move the function into an `impl` block of its type"),
            );
            return Ok((written.map(|ty| Param { name: me, ty }), None));
        };
        // The type the receiver stands for is written nowhere: its name is
        // the `impl`'s (so the language server's uses of the type are at
        // `impl Name`, not at `self`), the pointer around it at `self`. A
        // generic `impl`'s is the type with the `impl`'s parameters,
        // `Stack<T>` (milestone U).
        let own_ty = || of.own_type();
        if !first {
            self.diags.push(
                Diag::error(span, "`self` can only be a method's first parameter")
                    .note(None, "the receiver comes first: `fn name(self, ...)`, `fn name(var self, ...)` or `fn name(self: Self, ...)`"),
            );
            let ty = written.unwrap_or(TypeExpr { span, ..own_ty() });
            return Ok((Some(Param { name: me, ty }), None));
        }
        let named = |kind| TypeExpr { lts: Vec::new(), kind, span: me.span };
        let own = || Box::new(own_ty());
        let is_self = |t: &TypeExpr| of.is_self(t);
        let r = match (&var, &written) {
            (None, None) => Recv::Ref,
            (Some(_), None) => Recv::Mut,
            (None, Some(t)) if is_self(t) => Recv::Value,
            (Some(at), Some(t)) if is_self(t) => {
                self.diags.push(
                    Diag::error(*at, "a parameter can't be `var`, so neither can `self: Self`")
                        .note(None, "`self: Self` takes the value (a copy, or a move for owners); `var self` is a writable view of the caller's")
                        .help("copy it into a variable to change it: `var me = self;`"),
                );
                Recv::Value
            }
            (_, Some(t)) => {
                let shown = match &t.kind {
                    TypeExprKind::Ptr(e, ViewKw::Const) if is_self(e) => Some("write `self` for a read-only view (`*const Self`)"),
                    TypeExprKind::Ptr(e, ViewKw::Plain) if is_self(e) => Some("write `var self` for a writable view (`*Self`)"),
                    _ => None,
                };
                let mut d = Diag::error(t.span, "a receiver is `self`, `var self` or `self: Self`")
                    .note(None, "`self` is a read-only view (`*const Self`), `var self` a writable one (`*Self`), and `self: Self` takes the value");
                if let Some(h) = shown {
                    d = d.help(h);
                }
                self.diags.push(d);
                return Ok((Some(Param { name: me, ty: t.clone() }), None));
            }
        };
        let ty = match r {
            Recv::Ref => named(TypeExprKind::Ptr(own(), ViewKw::Const)),
            Recv::Mut => named(TypeExprKind::Ptr(own(), ViewKw::Plain)),
            Recv::Value => TypeExpr { span: written.as_ref().map_or(of.ty.span, |t| t.span), ..own_ty() },
        };
        Ok((Some(Param { name: me, ty }), Some((r, span))))
    }

    /// A list of type parameters, `<T, U: Ord + Copy>` (`<` is next;
    /// milestone U), and the lifetimes before them (milestone LT1, plan
    /// §38.3: `fn f<'a, 'b: 'a, T>`, `impl<'a>`).
    fn generic_params(&mut self, lts: &mut Vec<LifetimeParam>) -> PResult<Vec<GenericParam>> {
        self.generic_params_marked(None, "", lts)
    }

    /// `generic_params`, and for a struct's or enum's declaration
    /// (`mark` given) its view mark, a lifetime first in the list (milestone
    /// V-b, plan §37.3.2, VB25: `struct Lexer<'a>`, `struct Window<'a, T>`).
    /// Every lifetime goes in `lts` (milestone LT1), the mark first.
    fn generic_params_marked(&mut self, mut mark: Option<&mut Option<Ident>>, _kind: &str, lts: &mut Vec<LifetimeParam>) -> PResult<Vec<GenericParam>> {
        use crate::diag::Diag;
        self.mark(Role::AngleOpen);
        let open = self.bump().span;
        let mut out = Vec::new();
        loop {
            if let Tok::Label(l) = self.peek().clone() {
                let span = self.span();
                let first = out.is_empty() && mark.as_ref().is_some_and(|m| m.is_none());
                if first && l != "static" {
                    self.bump();
                    if let Some(m) = mark.as_deref_mut() {
                        *m = Some(Ident { name: l.clone(), span });
                    }
                    let bounds = self.lifetime_bounds();
                    lts.push(LifetimeParam { name: Ident { name: l, span }, bounds });
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    continue;
                }
                // The text to delete: the lifetime and its comma.
                let after = *self.peek_at(1) == Tok::Comma;
                let del = if after && out.is_empty() && lts.is_empty() && matches!(self.peek_at(2), Tok::Gt | Tok::Shr | Tok::Ge | Tok::ShrEq) {
                    // (Alone with a trailing comma, `<'static,>`: the `<>` too.)
                    Span { lo: open.lo, hi: self.peek_span_at(2).lo + 1 }
                } else if after {
                    Span { lo: span.lo, hi: self.peek_span_at(2).lo }
                } else {
                    // (After a lifetime its bounds too; alone, its `<>` too:
                    // KF16.)
                    let prev = out.last().map(|g: &GenericParam| g.span.hi).or_else(|| lts.last().map(|g| g.bounds.last().map_or(g.name.span.hi, |b| b.span.hi)));
                    match prev {
                        Some(prev) => Span { lo: prev, hi: span.hi },
                        None if *self.peek_at(1) == Tok::Gt => Span { lo: open.lo, hi: self.peek_span_at(1).hi },
                        None => span,
                    }
                };
                let err = match &mark {
                    Some(_) if l == "static" => Some(Diag::error(span, "`'static` doesn't mark a struct: a struct that holds views is marked with one lifetime, `<'a>`")
                        .note(None, "the mark says that the struct's `str` fields (and its view fields) may view what it doesn't own; a struct of static strs needs no mark")
                        .fix("use `'a`", vec![(span, "'a".to_string())])),
                    // (Vbf-5: moved, not deleted: the struct still holds views.)
                    Some(None) => Some(Diag::error(span, format!("the mark `'{l}` comes first, before the type parameters"))
                        .fix("move the mark first", vec![(Span { lo: open.hi, hi: open.hi }, format!("'{l}, ")), (del, String::new())])),
                    _ if l == "static" => Some(Diag::error(span, "`'static` is no lifetime parameter: it is always there, and needs no declaring").fix("delete it", vec![(del, String::new())])),
                    _ if l == "_" => Some(Diag::error(span, "`'_` can't be declared: name the lifetime (`'a`)").fix("name it `'a`", vec![(span, "'a".to_string())])),
                    _ if !out.is_empty() => Some(Diag::error(span, format!("lifetimes come before type parameters: move `'{l}` first"))
                        .fix("move it first", vec![(Span { lo: open.hi, hi: open.hi }, format!("'{l}, ")), (del, String::new())])),
                    _ => None,
                };
                // (Out of order in a function's or `impl`'s list: reported,
                // and kept, so its uses aren't "undeclared", LT1f-4.)
                let keep = mark.is_none() && !out.is_empty() && l != "static" && l != "_" && !lts.iter().any(|x| x.name.name == l);
                let k0 = self.pos;
                self.bump();
                let bounds = self.lifetime_bounds();
                // (What deleting it deletes, for the fix "write `'static`
                // for `'a`": KF16.)
                if bounds.iter().any(|b| b.name == "static") {
                    let cut = self.item_cut(k0, self.pos - 1);
                    self.lt_cuts.push((span.lo, cut));
                }
                match err {
                    Some(d) => {
                        self.diags.push(d);
                        if keep {
                            lts.push(LifetimeParam { name: Ident { name: l, span }, bounds });
                        }
                    }
                    None if lts.iter().any(|x| x.name.name == l) => self.diags.push(Diag::error(span, format!("`'{l}` is declared twice")).help("give each lifetime its own name")),
                    None => lts.push(LifetimeParam { name: Ident { name: l, span }, bounds }),
                }
                if !self.eat(&Tok::Comma) {
                    break;
                }
                continue;
            }
            if self.at_close_angle() {
                if out.is_empty() && lts.is_empty() && mark.as_ref().is_none_or(|m| m.is_none()) {
                    self.diags.push(Diag::error(open.to(self.span()), "`<>` declares no type parameters").help("leave out `<>`, or name the parameters: `<T>`"));
                }
                break;
            }
            match self.peek().clone() {
                Tok::Const => {
                    self.diags.push(
                        Diag::error(self.span(), "Kl has no const generics: a type parameter stands for a type, not a value")
                            .note(None, "an array's length is a constant (`[16]T`); pass a length that varies as a slice, `[]T`"),
                    );
                    return Err(());
                }
                Tok::Ident(_) => {}
                _ => {
                    self.error_here("a type parameter's name");
                    return Err(());
                }
            }
            let name = self.ident("a type parameter's name")?;
            let mut span = name.span;
            let mut bounds = Vec::new();
            self.bound_subject = Some(name.name.clone());
            if self.eat(&Tok::Colon) {
                loop {
                    // `T: 'a` (milestone LT1, LD115): parsed and ignored,
                    // a template's `T` holding no loans (its name checked).
                    if let Tok::Label(l) = self.peek().clone() {
                        let span = self.bump().span;
                        self.t_outlives.push((name.name.clone(), Ident { name: l.clone(), span }));
                        self.bound_lts.push(Ident { name: l, span });
                        if !self.eat(&Tok::Plus) {
                            break;
                        }
                        continue;
                    }
                    if self.at(&Tok::Question) {
                        self.diags.push(no_sized_or_lifetime(self.span(), matches!(self.peek(), Tok::Label(_))));
                        return Err(());
                    }
                    let b = self.bound_ref("a bound (`Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Debug` or `Display`)")?;
                    span = span.to(b.span);
                    bounds.push(b);
                    if !self.eat(&Tok::Plus) {
                        break;
                    }
                }
            }
            if self.at(&Tok::Eq) {
                self.diags.push(
                    Diag::error(self.span(), format!("Kl has no default type arguments: `{}` is given at each use, or inferred", name.name))
                        .note(None, "write the parameter alone, `<T>`; a call infers it from its arguments, and `f.<i64>(...)` names it"),
                );
                return Err(());
            }
            out.push(GenericParam { name, bounds, span });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        if !self.at_close_angle() {
            self.error_here("`>` or `,` after the type parameters");
            return Err(());
        }
        self.close_angle()?;
        Ok(out)
    }

    /// The bounds after a lifetime parameter, `'b: 'a + 'c` (milestone LT1).
    fn lifetime_bounds(&mut self) -> Vec<Ident> {
        let mut out = Vec::new();
        if *self.peek() == Tok::Colon && matches!(self.peek_at(1), Tok::Label(_)) {
            self.bump();
            while let Tok::Label(b) = self.peek().clone() {
                let span = self.bump().span;
                out.push(Ident { name: b, span });
                if !(*self.peek() == Tok::Plus && matches!(self.peek_at(1), Tok::Label(_))) {
                    break;
                }
                self.bump();
            }
        }
        out
    }

    /// `impl Type { fn ... }` (`impl` is next): each function becomes an
    /// item of its own, a method or associated function of `Type`
    /// (milestone R). `Self` inside stands for `Type`.
    fn impl_decl(&mut self, items: &mut Vec<Item>, broken: &mut Vec<String>) {
        use crate::diag::Diag;
        let start = self.bump().span; // `impl`
        // `impl<T: Ord> Stack<T>` (milestone U), `impl<'a> Lexer<'a>`
        // (milestone LT1).
        let mut lifetimes = Vec::new();
        let generics = if self.at(&Tok::Lt) {
            match self.generic_params(&mut lifetimes) {
                Ok(g) => g,
                Err(()) => {
                    self.sync_item();
                    return;
                }
            }
        } else {
            Vec::new()
        };
        // `impl Trait for Type`, `impl m.Trait for Type` (milestone W) and
        // `impl Trait<A> for Type` (milestone I).
        if self.trait_impl_next() {
            self.trait_impl(start, generics, lifetimes, items, broken);
            return;
        }
        let Ok(ty) = self.ident("a type name") else {
            self.sync_item();
            return;
        };
        let mut args = Vec::new();
        let mut arg_lts: Vec<Ident> = Vec::new();
        if self.at(&Tok::Lt) {
            self.mark(Role::AngleOpen);
            self.bump();
            loop {
                match self.peek().clone() {
                    Tok::Ident(_) => {
                        let a = self.ident("a type parameter").expect("at a name");
                        args.push(a)
                    },
                    // A lifetime argument (milestone LT1): `impl<'a> Lexer<'a>`.
                    Tok::Label(l) => {
                        let span = self.bump().span;
                        if let Some(a) = args.last() {
                            self.diags.push(Diag::error(span, format!("lifetimes come before type arguments: move `'{l}` before `{}`", a.name)));
                        }
                        arg_lts.push(Ident { name: l, span });
                    }
                    _ => {
                        self.diags.push(
                            Diag::error(self.span(), "an `impl` of a generic type names it with its own parameters: `impl<T> Stack<T>`")
                                .note(None, "methods belong to the whole generic type, never to one of its instances"),
                        );
                        self.sync_item();
                        return;
                    }
                }
                if !self.eat(&Tok::Comma) || self.at_close_angle() {
                    break;
                }
            }
            if self.close_angle().is_err() {
                self.sync_item();
                return;
            }
        }
        let header = ImplHeader { ty: ty.clone(), generics: generics.clone(), args: args.clone(), lifetimes: lifetimes.clone(), arg_lts: arg_lts.clone() };
        self.impls.push(header);
        if self.at(&Tok::Dot) && matches!(self.peek_at(1), Tok::Ident(_)) {
            self.bump();
            let t = self.bump();
            let Tok::Ident(tn) = t.tok else { unreachable!() };
            self.diags.push(
                Diag::error(ty.span.to(t.span), format!("methods of `{}.{tn}` can only be defined in module `{}`", ty.name, ty.name))
                    .note(None, "an `impl` block must be in the same module as its type, so a type's methods are all in one place")
                    .help(format!("write a function here that takes a `{}.{tn}`, or add the method in module `{}`", ty.name, ty.name)),
            );
            self.sync_item();
            return;
        }
        let Ok(wheres) = self.where_clause() else {
            self.sync_item();
            return;
        };
        if !self.at(&Tok::LBrace) {
            self.error_here("`{` and the `impl` block's functions");
            self.sync_item();
            return;
        }
        let subst = generics.is_empty() && args.is_empty();
        let ctx = ImplCtx { ty: ty.clone(), generics, args, lifetimes, arg_lts, head: None, trait_: None, subst, wheres };
        // `Self` is the type, everywhere in the block; in a generic `impl`
        // (milestone U), the resolver gives `Self` the type with the
        // `impl`'s parameters, so the name stays.
        let mut depth = 0usize;
        let mut after_dot = false;
        for t in &mut self.toks[self.pos..] {
            match &t.tok {
                Tok::LBrace => depth += 1,
                Tok::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                // Not after a `.`: `x.Self` would be a field (refused
                // elsewhere), not the type.
                Tok::Ident(n) if n == "Self" && !after_dot && ctx.subst => t.tok = Tok::Ident(ty.name.clone()),
                _ => {}
            }
            after_dot = t.tok == Tok::Dot;
        }
        self.bump(); // `{`
        while !self.at(&Tok::RBrace) && !self.at(&Tok::Eof) {
            let public = matches!(self.peek(), Tok::Ident(k) if k == "pub") && matches!(self.peek_at(1), Tok::Fn | Tok::Unsafe | Tok::Ident(_) | Tok::Let | Tok::Const);
            if public {
                self.bump();
            }
            // An inherent constant (milestone I): `pub let ONE: Fixed = ...;`,
            // a top-level constant keyed `Type::ONE`.
            if self.at(&Tok::Let) || self.at(&Tok::Const) {
                match self.const_decl(public, true) {
                    Ok(c) => {
                        let init = c.value.unwrap_or(Expr { kind: ExprKind::Unit, span: c.span });
                        items.push(Item::Global(GlobalDecl { name: c.name, public: c.public, mutable: false, shared: None, ty: Some(c.ty), init, attrs: Vec::new(), extern_: None, owner: Some(ty.clone()) }));
                    }
                    Err(()) => self.sync_method(),
                }
                continue;
            }
            if matches!(self.peek(), Tok::Ident(k) if k == "type") && matches!(self.peek_at(1), Tok::Ident(_)) {
                let at = self.span();
                self.diags.push(
                    Diag::error(at, "an `impl` of a type itself has no associated types: `type NAME = ...;` gives a trait's associated type its value in that trait's `impl`")
                        .help("write the type itself where it is used, or declare a trait with the associated type"),
                );
                self.skip_past_semi();
                continue;
            }
            if !(self.at(&Tok::Fn) || self.at_unsafe_fn() || self.at_abi_fn()) {
                self.error_here("`fn` (an `impl` block holds functions) or `}`");
                self.sync_method();
                continue;
            }
            let at = if self.at_unsafe_fn() || self.at_abi_fn() { 2 } else { 1 };
            let name = match self.peek_at(at) {
                Tok::Ident(n) => Some(n.clone()),
                _ => None,
            };
            match self.fn_decl_in(Some(&ctx)) {
                Ok(mut f) => {
                    f.public = public;
                    items.push(Item::Fn(f));
                }
                Err(()) => {
                    broken.extend(name.map(|n| format!("{}::{n}", ty.name)));
                    self.sync_method();
                }
            }
        }
        let _ = self.expect(&Tok::RBrace, "`}`");
    }

    /// Is a trait's `impl` next, after `impl` and its parameters: `Trait
    /// for`, `m.Trait for`, or either with type arguments before `for`
    /// (milestone I)?
    fn trait_impl_next(&self) -> bool {
        if !matches!(self.peek(), Tok::Ident(_)) {
            return false;
        }
        let mut k = 1;
        if *self.peek_at(k) == Tok::Dot && matches!(self.peek_at(k + 1), Tok::Ident(_)) {
            k += 2;
        }
        if matches!(self.peek_at(k), Tok::Lt | Tok::Shl) {
            // The arguments: balanced angle brackets, then `for`.
            let mut depth = 0i64;
            loop {
                match self.peek_at(k) {
                    Tok::Lt => depth += 1,
                    Tok::Shl => depth += 2,
                    Tok::Gt => depth -= 1,
                    Tok::Shr => depth -= 2,
                    Tok::Ge => depth -= 1,
                    Tok::ShrEq => depth -= 2,
                    Tok::LBrace | Tok::RBrace | Tok::Semi | Tok::Eof => return false,
                    _ => {}
                }
                k += 1;
                if depth <= 0 {
                    break;
                }
            }
        }
        *self.peek_at(k) == Tok::For
    }

    /// `trait Name`, `trait Name:` or `trait Name<` (milestone W): `trait`
    /// is a contextual word, a keyword only there.
    fn at_trait(&self) -> bool {
        matches!(self.peek(), Tok::Ident(k) if k == "trait") && matches!(self.peek_at(1), Tok::Ident(_)) && (matches!(self.peek_at(2), Tok::LBrace | Tok::Colon | Tok::Lt) || matches!(self.peek_at(2), Tok::Ident(w) if w == "where"))
    }

    /// A trait's name where one is written (milestone W): `Shape` or
    /// `m.Shape` (one name, the key of a qualified one), with its type
    /// arguments and bindings (milestone I): `ops.Add<i64>`, `Iterator<Item
    /// = u8>`.
    fn bound_ref(&mut self, what: &str) -> PResult<BoundRef> {
        use crate::diag::Diag;
        let mut id = self.ident(what)?;
        if self.at(&Tok::Dot) && matches!(self.peek_at(1), Tok::Ident(_)) {
            self.bump();
            let t = self.ident(what)?;
            id = Ident { name: format!("{}.{}", id.name, t.name), span: id.span.to(t.span) };
        }
        let mut b = BoundRef::plain(id);
        // `Fn(A, B) -> R` (milestone J, plan §30.3): Rust's sugar, the
        // trait's argument a tuple of the parameters' types and its
        // `Output` bound to `R` (`()` without the arrow). Which traits take
        // it is the resolver's to say.
        if self.at(&Tok::LParen) {
            let open = self.bump().span;
            let mut tys = Vec::new();
            while !self.at(&Tok::RParen) {
                tys.push(self.type_expr()?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            let close = self.expect(&Tok::RParen, "`)` or `,`")?;
            let args = if tys.is_empty() { TypeExpr { lts: Vec::new(), kind: TypeExprKind::Unit, span: open.to(close) } } else { TypeExpr { lts: Vec::new(), kind: TypeExprKind::Tuple(tys), span: open.to(close) } };
            let out_name = Ident { name: "Output".into(), span: open.to(close) };
            let (out, end) = if self.eat(&Tok::Arrow) {
                let t = self.type_expr()?;
                let end = t.span;
                (t, end)
            } else {
                (TypeExpr { lts: Vec::new(), kind: TypeExprKind::Unit, span: close }, close)
            };
            b.args.push(args);
            b.bindings.push((out_name, out));
            b.paren = Some(open);
            b.span = b.span.to(end);
            return Ok(b);
        }
        if !self.at_open_angle() {
            return Ok(b);
        }
        self.open_angle();
        loop {
            if self.at_close_angle() {
                if b.args.is_empty() && b.bindings.is_empty() {
                    self.error_here("a type argument");
                    return Err(());
                }
                break;
            }
            // `Item = u8`: a binding; `Item: Ord`: Rust's associated type
            // bound, refused.
            if let Tok::Ident(n) = self.peek().clone()
                && matches!(self.peek_at(1), Tok::Eq | Tok::Colon)
                && !matches!(self.peek_at(2), Tok::Colon)
            {
                let name = self.ident("an associated type")?;
                if self.at(&Tok::Colon) {
                    let at = name.span.to(self.span());
                    let subject = self.bound_subject.clone().unwrap_or_else(|| "T".into());
                    self.diags.push(
                        Diag::error(at, format!("a bound can't bound an associated type inside its arguments (`{n}: ...`)"))
                            .help(format!("write it as a `where` predicate: `where {subject}.{n}: ...`")),
                    );
                    return Err(());
                }
                self.bump(); // `=`
                let t = self.type_expr()?;
                b.bindings.push((name, t));
            } else {
                if !b.bindings.is_empty() {
                    self.diags.push(Diag::error(self.span(), "a trait's type arguments come before its bindings: `Trait<A, Name = T>`"));
                    return Err(());
                }
                b.args.push(self.type_expr()?);
            }
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        let end = self.close_angle()?;
        b.span = b.span.to(end);
        Ok(b)
    }

    /// Is a `<` opening type arguments next (milestone I: or the first half
    /// of a `<<`, as in `Option<<T as Iterator>.Item>`)?
    fn at_open_angle(&self) -> bool {
        matches!(self.peek(), Tok::Lt | Tok::Shl)
    }

    /// The `<` opening type arguments: a `<<` is split, its second `<`
    /// left for what follows (plan §28.2, the review's m3).
    fn open_angle(&mut self) -> Span {
        self.mark(Role::AngleOpen);
        if self.at(&Tok::Shl) {
            let t = &mut self.toks[self.pos];
            let first = Span { lo: t.span.lo, hi: t.span.lo + 1 };
            t.tok = Tok::Lt;
            t.span.lo += 1;
            return first;
        }
        self.bump().span
    }

    /// A `where` clause (milestone I), if one is next: `where T: Ord, I.Item:
    /// Display` up to the `{` or `;`.
    fn where_clause(&mut self) -> PResult<Vec<WherePred>> {
        let mut out = Vec::new();
        if !matches!(self.peek(), Tok::Ident(w) if w == "where") {
            return Ok(out);
        }
        self.mark(Role::Where);
        self.bump();
        loop {
            if matches!(self.peek(), Tok::LBrace | Tok::Semi | Tok::Eof) {
                if out.is_empty() {
                    self.error_here("a predicate after `where` (`T: Ord`)");
                    return Err(());
                }
                break;
            }
            let ty = self.type_expr()?;
            self.expect(&Tok::Colon, "`:` and the bounds")?;
            let mut bounds = Vec::new();
            let mut span = ty.span;
            loop {
                // `where T: 'a` (milestone LT1, LD115): parsed and ignored.
                if let Tok::Label(l) = self.peek().clone() {
                    let span = self.bump().span;
                    // (Its subject, when it is a type parameter's bare name.)
                    if let TypeExprKind::Name(n) = &ty.kind
                        && !n.contains('.')
                    {
                        self.t_outlives.push((n.clone(), Ident { name: l.clone(), span }));
                    }
                    self.bound_lts.push(Ident { name: l, span });
                    if !self.eat(&Tok::Plus) {
                        break;
                    }
                    continue;
                }
                if self.at(&Tok::Question) {
                    self.diags.push(no_sized_or_lifetime(self.span(), matches!(self.peek(), Tok::Label(_))));
                    return Err(());
                }
                let b = self.bound_ref("a bound")?;
                span = span.to(b.span);
                bounds.push(b);
                if !self.eat(&Tok::Plus) {
                    break;
                }
            }
            if !bounds.is_empty() {
                out.push(WherePred { ty, bounds, span });
            }
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        Ok(out)
    }

    /// `where` on an item that takes none (milestone I: a trait or a
    /// struct), `what` saying why. Reported, and skipped to the `{`.
    fn where_refused(&mut self, what: &str) -> PResult<()> {
        if !matches!(self.peek(), Tok::Ident(w) if w == "where") {
            return Ok(());
        }
        self.diags.push(crate::diag::Diag::error(self.span(), format!("{what} has no `where` clause")).note(None, match what {
            "a trait" => "a trait's requirements are its supertraits (`trait Num: Copy + ops.Add<Output = Self>`) and its associated types' bounds",
            _ => "a struct's or enum's type parameters take no bounds: the functions and `impl`s that need one say it",
        }));
        while !matches!(self.peek(), Tok::LBrace | Tok::Semi | Tok::Eof) {
            self.bump();
        }
        Ok(())
    }

    /// A trait's type parameters, `<T, Rhs = Self>` (`<` is next; milestone
    /// I): no bounds (a fix removes them), defaults last.
    fn trait_params(&mut self) -> PResult<Vec<TraitParam>> {
        use crate::diag::Diag;
        let open = self.open_angle();
        let mut out: Vec<TraitParam> = Vec::new();
        loop {
            if self.at_close_angle() {
                if out.is_empty() {
                    self.diags.push(Diag::error(open.to(self.span()), "`<>` declares no type parameters").help("leave out `<>`, or name the parameters: `<T>`"));
                }
                break;
            }
            if self.at(&Tok::Const) {
                self.diags.push(Diag::error(self.span(), "Kl has no const generics: a type parameter stands for a type, not a value"));
                return Err(());
            }
            let name = self.ident("a type parameter's name")?;
            if self.at(&Tok::Colon) {
                let colon = self.bump().span;
                let end = loop {
                    let b = self.bound_ref("a bound")?;
                    if !self.eat(&Tok::Plus) {
                        break b.span;
                    }
                };
                let at = Span { lo: name.span.hi, hi: end.hi };
                self.diags.push(
                    Diag::error(colon.to(end), format!("a trait's type parameter takes no bounds: the function or `impl` that needs `{}` bounded says so", name.name))
                        .note(None, "as a struct's parameters, a trait's are bounded where they are used (`impl<T: Copy> Tr<T> for S<T>`, `fn f<T: Copy, X: Tr<T>>`)")
                        .fix("remove the bounds", vec![(at, String::new())]),
                );
            }
            let default = if self.eat(&Tok::Eq) {
                Some(self.type_expr()?)
            } else {
                if let Some(prev) = out.iter().rev().find(|p| p.default.is_some()) {
                    self.diags.push(
                        Diag::error(name.span, format!("`{}` has no default, but comes after `{}`, which has one", name.name, prev.name.name))
                            .note(None, "the parameters with defaults come last: `trait Tr<A, B = A>`"),
                    );
                }
                None
            };
            out.push(TraitParam { name, default });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.close_angle()?;
        Ok(out)
    }

    /// An associated constant, `let NAME: T [= value];` (milestone I;
    /// `let` or `const` is next): Rust's `const` is reported with the fix.
    /// `needs_value`: an `impl`'s, which must give one.
    fn const_decl(&mut self, public: bool, needs_value: bool) -> PResult<ConstDecl> {
        use crate::diag::Diag;
        let start = self.span();
        if self.at(&Tok::Const) {
            let at = self.bump().span;
            self.diags.push(
                Diag::error(at, "an associated constant is written `let NAME: T`, Kl's constant, not `const`")
                    .note(None, "in Kl `const` only makes a view read-only (`*const T`); a constant is a `let`")
                    .fix("write `let`", vec![(at, "let".into())]),
            );
        } else {
            self.expect(&Tok::Let, "`let`")?;
        }
        let name = self.ident("the constant's name")?;
        if !self.at(&Tok::Colon) {
            self.diags.push(Diag::error(self.span(), format!("an associated constant's type is written: `let {}: T = ...;`", name.name)));
            return Err(());
        }
        self.bump();
        let ty = self.type_expr()?;
        let value = if self.eat(&Tok::Eq) {
            Some(self.with_no_struct(false, |p| p.expr())?)
        } else {
            if needs_value {
                self.diags.push(Diag::error(self.span(), format!("give `{}` its value: `let {}: T = ...;`", name.name, name.name)));
            }
            None
        };
        let end = self.expect(&Tok::Semi, "`;`")?;
        Ok(ConstDecl { name, ty, value, public, span: start.to(end) })
    }

    /// `[pub] trait Name<P>: A + B { fn ...; type T; let C: T; }` (`trait`
    /// is next; milestone W, I): the trait, then each method as an item of
    /// its own.
    fn trait_decl(&mut self, public: bool, items: &mut Vec<Item>, broken: &mut Vec<String>) {
        use crate::diag::Diag;
        let start = self.bump().span; // `trait`
        let Ok(name) = self.ident("a trait's name") else {
            self.sync_item();
            return;
        };
        let params = if self.at(&Tok::Lt) {
            match self.trait_params() {
                Ok(ps) => ps,
                Err(()) => {
                    broken.push(name.name.clone());
                    self.sync_item();
                    return;
                }
            }
        } else {
            Vec::new()
        };
        let mut supers = Vec::new();
        let colon = self.span().lo;
        let has_supers = self.at(&Tok::Colon);
        if self.eat(&Tok::Colon) {
            loop {
                if self.at(&Tok::Question) || matches!(self.peek(), Tok::Label(_)) {
                    self.diags.push(no_sized_or_lifetime(self.span(), matches!(self.peek(), Tok::Label(_))));
                    broken.push(name.name.clone());
                    self.sync_item();
                    return;
                }
                match self.bound_ref("a supertrait's name") {
                    Ok(t) => supers.push(t),
                    Err(()) => {
                        broken.push(name.name.clone());
                        self.sync_item();
                        return;
                    }
                }
                if !self.eat(&Tok::Plus) {
                    break;
                }
            }
        }
        if self.where_refused("a trait").is_err() || !self.at(&Tok::LBrace) {
            if !self.at(&Tok::LBrace) {
                self.error_here("`{` and the trait's methods");
            }
            broken.push(name.name.clone());
            self.sync_item();
            return;
        }
        // (Where a quick fix adding a bound to `Self` goes, KF16b: the
        // header's end, after the supertraits; from the `:` if it has some.)
        let head_end = self.toks[self.pos - 1].span.hi;
        self.lt_cuts.push((name.span.lo, Span { lo: if has_supers { colon } else { head_end }, hi: head_end }));
        self.bump(); // `{`
        let ctx = ImplCtx {
            ty: name.clone(),
            // The trait's parameters (milestone I), by name: its methods'
            // types may name them.
            generics: params.iter().map(|p| GenericParam { name: p.name.clone(), bounds: Vec::new(), span: p.name.span }).collect(),
            args: Vec::new(),
            lifetimes: Vec::new(),
            arg_lts: Vec::new(),
            head: Some(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Name("Self".into()), span: name.span }),
            trait_: Some(TraitPart::Decl { provided: true }),
            subst: false,
            wheres: Vec::new(),
        };
        let mut methods = Vec::new();
        let mut assoc: Vec<AssocTypeDecl> = Vec::new();
        let mut consts: Vec<ConstDecl> = Vec::new();
        while !self.at(&Tok::RBrace) && !self.at(&Tok::Eof) {
            if matches!(self.peek(), Tok::Ident(k) if k == "pub") && matches!(self.peek_at(1), Tok::Fn | Tok::Unsafe | Tok::Let | Tok::Const) || (matches!(self.peek(), Tok::Ident(k) if k == "pub") && matches!(self.peek_at(1), Tok::Ident(t) if t == "type")) {
                let at = self.bump().span;
                self.diags.push(
                    Diag::error(at, "a trait's items take no `pub`: they are as visible as their trait")
                        .fix("remove `pub`", vec![(Span { lo: at.lo, hi: self.span().lo }, String::new())]),
                );
            }
            if self.at_unsafe_fn() {
                let at = self.span();
                self.diags.push(
                    Diag::error(at, "a trait's method can't be `unsafe` (Kl has no `unsafe fn` in traits)")
                        .note(None, "a trait method may be called from generic code, which can't know it needs `unsafe`")
                        .help("make the method safe, with an `unsafe` block inside its implementations"),
                );
                self.sync_method();
                continue;
            }
            match self.peek() {
                // `type Item;`, `type Unit: Copy;` (milestone I).
                Tok::Ident(k) if k == "type" && matches!(self.peek_at(1), Tok::Ident(_)) => {
                    match self.assoc_type_decl() {
                        Ok(a) => {
                            if let Some(prev) = assoc.iter().find(|x| x.name.name == a.name.name) {
                                self.diags.push(Diag::error(a.name.span, format!("trait `{}` declares `{}` twice", name.name, a.name.name)).note(Some(prev.name.span), "the first is here"));
                            } else {
                                assoc.push(a);
                            }
                        }
                        Err(()) => self.sync_method(),
                    }
                    continue;
                }
                Tok::Let | Tok::Const => {
                    match self.const_decl(false, false) {
                        Ok(c) => {
                            if let Some(prev) = consts.iter().find(|x| x.name.name == c.name.name) {
                                self.diags.push(Diag::error(c.name.span, format!("trait `{}` declares `{}` twice", name.name, c.name.name)).note(Some(prev.name.span), "the first is here"));
                            } else {
                                consts.push(c);
                            }
                        }
                        Err(()) => self.sync_method(),
                    }
                    continue;
                }
                Tok::Fn => {}
                _ => {
                    self.error_here("`fn`, `type` or `let` (a trait holds methods, associated types and constants) or `}`");
                    self.sync_method();
                    continue;
                }
            }
            let mname = match self.peek_at(1) {
                Tok::Ident(n) => Some(n.clone()),
                _ => None,
            };
            match self.fn_decl_in(Some(&ctx)) {
                Ok(f) => {
                    methods.push(f.name.clone());
                    items.push(Item::Fn(f));
                }
                Err(()) => {
                    broken.extend(mname.map(|n| format!("{}::{n}", name.name)));
                    self.sync_method();
                }
            }
        }
        let end = self.span();
        let _ = self.expect(&Tok::RBrace, "`}`");
        items.push(Item::Trait(TraitDecl { name, public, params, supers, methods, assoc, consts, span: start.to(end) }));
    }

    /// `type NAME [: BOUND + ...];` in a trait (milestone I; `type` is next).
    fn assoc_type_decl(&mut self) -> PResult<AssocTypeDecl> {
        use crate::diag::Diag;
        let start = self.bump().span; // `type`
        let name = self.ident("the associated type's name")?;
        if self.at(&Tok::Lt) {
            self.diags.push(Diag::error(self.span(), "an associated type takes no parameters").note(None, "Kl has no generic associated types (Rust's GATs)"));
            return Err(());
        }
        let mut bounds = Vec::new();
        if self.eat(&Tok::Colon) {
            loop {
                if self.at(&Tok::Question) || matches!(self.peek(), Tok::Label(_)) {
                    self.diags.push(no_sized_or_lifetime(self.span(), matches!(self.peek(), Tok::Label(_))));
                    return Err(());
                }
                bounds.push(self.bound_ref("a bound")?);
                if !self.eat(&Tok::Plus) {
                    break;
                }
            }
        }
        if self.at(&Tok::Eq) {
            let at = self.span();
            self.diags.push(
                Diag::error(at, format!("an associated type has no default: every `impl` gives `{}` its value", name.name))
                    .note(None, "Rust's associated type defaults are unstable; an `impl` writes `type NAME = TYPE;`"),
            );
            return Err(());
        }
        let end = self.expect(&Tok::Semi, "`;`")?;
        Ok(AssocTypeDecl { name, bounds, span: start.to(end) })
    }

    /// `impl[<P>] Trait<A> for Type where ... { fn ...; type X = T; let C:
    /// T = v; }` (milestone W, I), after `impl` and its parameters
    /// (`start` is the word `impl`): each function an item of its own, and
    /// the `impl` itself.
    fn trait_impl(&mut self, start: Span, generics: Vec<GenericParam>, lifetimes: Vec<LifetimeParam>, items: &mut Vec<Item>, broken: &mut Vec<String>) {
        use crate::diag::Diag;
        let Ok(mut trait_) = self.bound_ref("a trait's name") else {
            self.sync_item();
            return;
        };
        let _ = self.expect(&Tok::For, "`for`");
        let head = match self.type_expr() {
            Ok(t) => t,
            Err(()) => {
                self.sync_item();
                return;
            }
        };
        let Ok(wheres) = self.where_clause() else {
            self.sync_item();
            return;
        };
        if !self.at(&Tok::LBrace) {
            self.error_here("`{` and the `impl`'s functions");
            self.sync_item();
            return;
        }
        // Bindings belong inside the braces (milestone I).
        let mut assoc: Vec<(Ident, TypeExpr)> = Vec::new();
        if !trait_.bindings.is_empty() {
            let open = self.span();
            let text: Vec<String> = trait_.bindings.iter().map(|(n, t)| format!("    type {} = {};\n", n.name, type_text(t))).collect();
            let first = trait_.bindings[0].0.span;
            let last = trait_.bindings.last().unwrap().1.span;
            // The binding list's text, from the `,` or `<` before it to the
            // `>` after it (the args stay).
            let remove_lo = if trait_.args.is_empty() { trait_.name.span.hi } else { trait_.args.last().unwrap().span.hi };
            let remove = Span { lo: remove_lo, hi: if trait_.args.is_empty() { trait_.span.hi } else { last.hi } };
            self.diags.push(
                Diag::error(first.to(last), "an `impl` gives an associated type its value inside its braces, not in its header")
                    .help(format!("write `type {} = ...;` in the `impl`", trait_.bindings[0].0.name))
                    .fix("move the bindings into the `impl`", vec![(remove, String::new()), (Span { lo: open.hi, hi: open.hi }, format!("\n{}", text.join("")))]),
            );
            // (Kept as the values they give, so nothing else is reported.)
            assoc.extend(std::mem::take(&mut trait_.bindings));
        }
        let id = start.lo;
        // `Self` is replaced by the type's name for a struct or enum named
        // alone (R's way); for a built-in or generic type it is resolved.
        let subst_name = match &head.kind {
            TypeExprKind::Name(n) if generics.is_empty() && !n.contains('.') && !plain_builtin_type(n) && n != "Self" => Some(n.clone()),
            _ => None,
        };
        let tyname = match &head.kind {
            TypeExprKind::Name(n) => Ident { name: n.clone(), span: head.span },
            TypeExprKind::Generic(n, _) => n.clone(),
            _ => Ident { name: "Self".into(), span: head.span },
        };
        let ctx = ImplCtx { ty: tyname, generics: generics.clone(), args: Vec::new(), lifetimes: lifetimes.clone(), arg_lts: head.lts.clone(), head: Some(head.clone()), trait_: Some(TraitPart::Impl { id }), subst: subst_name.is_some(), wheres: Vec::new() };
        if let Some(n) = &subst_name {
            let mut depth = 0usize;
            let mut after_dot = false;
            for t in &mut self.toks[self.pos..] {
                match &t.tok {
                    Tok::LBrace => depth += 1,
                    Tok::RBrace => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    Tok::Ident(x) if x == "Self" && !after_dot => t.tok = Tok::Ident(n.clone()),
                    _ => {}
                }
                after_dot = t.tok == Tok::Dot;
            }
        }
        self.bump(); // `{`
        let mut methods = Vec::new();
        let mut consts: Vec<ConstDecl> = Vec::new();
        while !self.at(&Tok::RBrace) && !self.at(&Tok::Eof) {
            if matches!(self.peek(), Tok::Ident(k) if k == "pub") && matches!(self.peek_at(1), Tok::Fn | Tok::Unsafe | Tok::Ident(_) | Tok::Let | Tok::Const) {
                let at = self.bump().span;
                self.diags.push(
                    Diag::error(at, "a function of a trait's `impl` takes no `pub`: it is as visible as its trait")
                        .fix("remove `pub`", vec![(Span { lo: at.lo, hi: self.span().lo }, String::new())]),
                );
            }
            // `type Item = u64;` (milestone I).
            if matches!(self.peek(), Tok::Ident(k) if k == "type") && matches!(self.peek_at(1), Tok::Ident(_)) {
                self.bump();
                let Ok(n) = self.ident("the associated type's name") else {
                    self.sync_method();
                    continue;
                };
                if self.at(&Tok::Lt) {
                    self.diags.push(Diag::error(self.span(), "an associated type takes no parameters").note(None, "Kl has no generic associated types (Rust's GATs)"));
                    self.sync_method();
                    continue;
                }
                if self.at(&Tok::Colon) {
                    self.diags.push(Diag::error(self.span(), format!("an `impl` gives `{}` its value, `type {} = TYPE;`: its bounds are the trait's", n.name, n.name)));
                    self.sync_method();
                    continue;
                }
                if self.at(&Tok::Semi) {
                    // The missing-items fix writes it so (plan §28.10, ID33).
                    self.diags.push(Diag::error(n.span, format!("give `{}` its type: `type {} = TYPE;`", n.name, n.name)));
                    self.bump();
                    continue;
                }
                if self.expect(&Tok::Eq, "`=` and the type").is_err() {
                    self.sync_method();
                    continue;
                }
                let Ok(t) = self.type_expr() else {
                    self.sync_method();
                    continue;
                };
                let _ = self.expect(&Tok::Semi, "`;`");
                if let Some((prev, _)) = assoc.iter().find(|(x, _)| x.name == n.name) {
                    self.diags.push(Diag::error(n.span, format!("this `impl` gives `{}` its value twice", n.name)).note(Some(prev.span), "the first is here"));
                    continue;
                }
                assoc.push((n, t));
                continue;
            }
            if self.at(&Tok::Let) || self.at(&Tok::Const) {
                match self.const_decl(false, true) {
                    Ok(c) => {
                        if let Some(prev) = consts.iter().find(|x| x.name.name == c.name.name) {
                            self.diags.push(Diag::error(c.name.span, format!("this `impl` gives `{}` its value twice", c.name.name)).note(Some(prev.name.span), "the first is here"));
                        } else {
                            consts.push(c);
                        }
                    }
                    Err(()) => self.sync_method(),
                }
                continue;
            }
            if !(self.at(&Tok::Fn) || self.at_unsafe_fn() || self.at_abi_fn()) {
                self.error_here("`fn`, `type` or `let` (an `impl` block holds functions, associated types and constants) or `}`");
                self.sync_method();
                continue;
            }
            let at = if self.at_unsafe_fn() || self.at_abi_fn() { 2 } else { 1 };
            let name = match self.peek_at(at) {
                Tok::Ident(n) => Some(n.clone()),
                _ => None,
            };
            match self.fn_decl_in(Some(&ctx)) {
                Ok(f) => {
                    methods.push(f.name.clone());
                    items.push(Item::Fn(f));
                }
                Err(()) => {
                    broken.extend(name.map(|n| format!("impl#{id}::{n}")));
                    self.sync_method();
                }
            }
        }
        let end = self.span();
        let _ = self.expect(&Tok::RBrace, "`}`");
        items.push(Item::Impl(ImplDecl { id, generics, lifetimes, trait_, head, methods, assoc, consts, wheres, span: start.to(end) }));
    }

    /// Skip to after the next `;` at this level (or to a `}`).
    fn skip_past_semi(&mut self) {
        while !matches!(self.peek(), Tok::Semi | Tok::RBrace | Tok::Eof) {
            self.bump();
        }
        self.eat(&Tok::Semi);
    }

    /// After an error in an `impl` block: skip to its next function or
    /// its closing `}` (not consumed).
    fn sync_method(&mut self) {
        let mut depth = 0i32;
        if !self.at(&Tok::Eof) && !self.at(&Tok::RBrace) {
            match self.bump().tok {
                Tok::LBrace => depth += 1,
                Tok::RBrace => depth -= 1,
                _ => {}
            }
        }
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::RBrace if depth <= 0 => return,
                Tok::Fn if depth <= 0 && matches!(self.peek_at(1), Tok::Ident(_)) => return,
                Tok::Ident(k) if depth <= 0 && k == "pub" && matches!(self.peek_at(1), Tok::Fn | Tok::Unsafe) => return,
                _ if depth <= 0 && (self.at_unsafe_fn() || self.at_abi_fn()) => return,
                Tok::LBrace => depth += 1,
                Tok::RBrace => depth -= 1,
                _ => {}
            }
            self.bump();
        }
    }

    /// `struct Name { a: T, ... }`, or (milestone Q2) `union Name { ... }`
    /// (`union` is a contextual word, as in Rust: an item only when a name
    /// follows). A field may be a C bitfield, `name: T bits N`, or an
    /// unnamed one, `_: T bits N`.
    fn struct_decl(&mut self) -> PResult<StructDecl> {
        let union = if self.at_contextual_item("union") {
            Some(self.bump().span)
        } else {
            self.expect(&Tok::Struct, "`struct`")?;
            None
        };
        let name = self.ident(if union.is_some() { "a union name" } else { "a struct name" })?;
        let mut views = None;
        let mut lifetimes = Vec::new();
        let generics = if self.at(&Tok::Lt) { self.generic_params_marked(Some(&mut views), if union.is_some() { "a union" } else { "a struct" }, &mut lifetimes)? } else { Vec::new() };
        self.where_refused("a struct")?;
        self.expect(&Tok::LBrace, "`{`")?;
        let mut fields = Vec::new();
        while !self.at(&Tok::RBrace) {
            let fname = self.ident("a field name")?;
            self.expect(&Tok::Colon, "`:` and the field's type")?;
            let ty = self.type_expr()?;
            let bits = if matches!(self.peek(), Tok::Ident(b) if b == "bits") {
                let at = self.bump().span;
                let (n, end) = self.int_lit("the bitfield's width in bits (`bits 3`)")?;
                Some((n, at.to(end)))
            } else {
                None
            };
            fields.push(FieldDecl { name: fname, ty, bits });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RBrace, "`}` or `,`")?;
        Ok(StructDecl { name, public: false, generics, views, lifetimes, fields, attrs: Vec::new(), union })
    }

    fn enum_decl(&mut self) -> PResult<EnumDecl> {
        self.expect(&Tok::Enum, "`enum`")?;
        let name = self.ident("an enum name")?;
        let mut views = None;
        let mut lifetimes = Vec::new();
        let generics = if self.at(&Tok::Lt) { self.generic_params_marked(Some(&mut views), "an enum", &mut lifetimes)? } else { Vec::new() };
        let tag = if self.eat(&Tok::Colon) { Some(self.type_expr()?) } else { None };
        self.expect(&Tok::LBrace, "`{`")?;
        let mut variants = Vec::new();
        while !self.at(&Tok::RBrace) {
            let vname = self.ident("a variant name")?;
            let fields = if self.at(&Tok::LParen) {
                let open = self.bump().span;
                let mut tys = Vec::new();
                while !self.at(&Tok::RParen) {
                    tys.push(self.type_expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                let close = self.expect(&Tok::RParen, "`)` or `,`")?;
                if tys.is_empty() {
                    self.diags.error(open.to(close), "a variant without values is written without `()`");
                }
                Some(tys)
            } else {
                None
            };
            let value = if self.eat(&Tok::Eq) {
                let start = self.span();
                if self.at(&Tok::Minus) {
                    self.mark(Role::Unary);
                }
                let neg = self.eat(&Tok::Minus);
                match *self.peek() {
                    Tok::Int(v) => {
                        let span = start.to(self.bump().span);
                        Some((if neg { -(v as i128) } else { v as i128 }, span))
                    }
                    _ => {
                        self.error_here("an integer literal (the variant's value)");
                        return Err(());
                    }
                }
            } else {
                None
            };
            variants.push(VariantDecl { name: vname, fields, value });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RBrace, "`}` or `,`")?;
        Ok(EnumDecl { name, public: false, generics, views, lifetimes, tag, variants, attrs: Vec::new() })
    }

    /// An integer literal (an address, offset or bit number) and its span.
    fn int_lit(&mut self, what: &str) -> PResult<(u128, Span)> {
        if let Tok::Int(v) = *self.peek() {
            let span = self.bump().span;
            Ok((v, span))
        } else {
            self.error_here(what);
            Err(())
        }
    }

    /// `device Name at ADDR { reg ...; ... }`.
    fn device_decl(&mut self) -> PResult<DeviceDecl> {
        self.bump(); // `device`
        let name = self.ident("a device name")?;
        if !matches!(self.peek(), Tok::Ident(a) if a == "at") {
            self.error_here("`at` and the device's base address");
            return Err(());
        }
        self.bump();
        let base = self.int_lit("the device's base address (an integer literal)")?;
        self.expect(&Tok::LBrace, "`{`")?;
        let mut regs = Vec::new();
        let mut irqs = Vec::new();
        while !self.at(&Tok::RBrace) {
            match self.peek() {
                Tok::Ident(k) if k == "reg" => {
                    let start = self.pos;
                    self.bump();
                    let r = self.reg_decl();
                    // The register's tokens, for the formatter's alignment.
                    for (i, role) in self.roles.iter_mut().enumerate().take(self.pos).skip(start) {
                        if *role == Role::None {
                            *role = if i == start + 2 { Role::RegColon } else { Role::Reg };
                        }
                    }
                    regs.push(r?);
                }
                Tok::Ident(k) if k == "interrupt" => {
                    self.bump();
                    irqs.push(self.irq_decl()?);
                }
                Tok::Semi => {
                    self.bump();
                }
                _ => {
                    self.error_here("`reg`, `interrupt` or `}`");
                    return Err(());
                }
            }
        }
        self.bump();
        Ok(DeviceDecl { name, base, regs, irqs })
    }

    /// After `interrupt` in a device: `NAME = N [ack Dev.reg = V];`.
    fn irq_decl(&mut self) -> PResult<IrqDecl> {
        let name = self.ident("the interrupt's name")?;
        self.expect(&Tok::Eq, "`=` and the interrupt source's number (`interrupt tick = 0;`)")?;
        let source = self.int_lit("the interrupt source's number (an integer literal)")?;
        let ack = if matches!(self.peek(), Tok::Ident(a) if a == "ack") {
            self.bump();
            let dev = self.ident("a device name")?;
            self.expect(&Tok::Dot, "`.` and a register name (`ack Blit.status = 2`)")?;
            let reg = self.ident("a register name")?;
            self.expect(&Tok::Eq, "`=` and the value to write")?;
            let v = self.int_lit("the value to write (an integer literal)")?;
            Some((dev, reg, v))
        } else {
            None
        };
        self.expect(&Tok::Semi, "`;`")?;
        Ok(IrqDecl { name, source, ack })
    }

    /// After `reg`: `name : MODE [TYPE] [, MODE TYPE] @ OFFSET [attrs] [{ fields }] [;]`.
    fn reg_decl(&mut self) -> PResult<RegDecl> {
        let name = self.ident("a register name")?;
        self.expect(&Tok::Colon, "`:` and the register's access mode (`R`, `W` or `RW`)")?;
        let mut modes = Vec::new();
        loop {
            let mode = match self.peek() {
                Tok::Ident(m) if m == "R" => Mode::R,
                Tok::Ident(m) if m == "W" => Mode::W,
                Tok::Ident(m) if m == "RW" => Mode::RW,
                _ => {
                    self.error_here("an access mode (`R`, `W` or `RW`)");
                    return Err(());
                }
            };
            let mspan = self.bump().span;
            let ty = if matches!(self.peek(), Tok::At | Tok::Comma) { None } else { Some(self.type_expr()?) };
            modes.push((mode, ty, mspan));
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::At, "`@` and the register's offset")?;
        let offset = self.int_lit("the register's offset (an integer literal)")?;
        let mut attrs = Vec::new();
        // Attributes up to `;` or `{`; `reg` means the `;` is missing.
        while matches!(self.peek(), Tok::Ident(a) if a != "reg") {
            attrs.push(self.ident("an attribute")?);
        }
        let mut fields = Vec::new();
        if self.eat(&Tok::LBrace) {
            while !self.at(&Tok::RBrace) {
                let fname = self.ident("a field name")?;
                self.expect(&Tok::Colon, "`:` and the field's bits (`bit N` or `bits HI..LO`)")?;
                let (single, start) = match self.peek() {
                    Tok::Ident(b) if b == "bit" => (true, self.bump().span),
                    Tok::Ident(b) if b == "bits" => (false, self.bump().span),
                    _ => {
                        self.error_here("`bit N` or `bits HI..LO`");
                        return Err(());
                    }
                };
                let (hi, hspan) = self.int_lit("a bit number")?;
                let (lo, mut end) = if single {
                    (hi, hspan)
                } else {
                    self.expect(&Tok::DotDot, "`..` and the lowest bit (`bits HI..LO`)")?;
                    self.int_lit("a bit number")?
                };
                let ty = if self.eat(&Tok::As) {
                    let t = self.type_expr()?;
                    end = t.span;
                    Some(t)
                } else {
                    None
                };
                let clamp = |v: u128| v.min(1000) as u32;
                fields.push(RegFieldDecl { name: fname, hi: clamp(hi), lo: clamp(lo), single, ty, span: start.to(end) });
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(&Tok::RBrace, "`}` or `,`")?;
            self.eat(&Tok::Semi);
        } else {
            self.expect(&Tok::Semi, "`;`")?;
        }
        Ok(RegDecl { name, modes, offset, attrs, fields })
    }

    fn type_expr(&mut self) -> PResult<TypeExpr> {
        self.nested(|p| p.type_expr_in())
    }

    fn type_expr_in(&mut self) -> PResult<TypeExpr> {
        let start = self.span();
        match self.peek() {
            Tok::Fn => {
                // `fn(A, B) -> R`. A result type after `->` binds to the
                // innermost `fn`: `fn() -> fn() -> i64` returns a function.
                self.bump();
                self.expect(&Tok::LParen, "`(` and the parameter types")?;
                let mut params = Vec::new();
                while !self.at(&Tok::RParen) {
                    params.push(self.type_expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                let mut end = self.expect(&Tok::RParen, "`)` or `,`")?;
                let ret = if self.eat(&Tok::Arrow) {
                    let r = self.type_expr()?;
                    end = r.span;
                    Some(Box::new(r))
                } else {
                    None
                };
                Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Fn(params, ret), span: start.to(end) })
            }
            // `dyn Trait` (milestone Y, plan §36.3): a trait object's trait,
            // where `dyn` is followed by a name other than `where` (a type
            // named `dyn` before a `where` clause, `-> dyn where T: Copy`).
            // `dyn` stays a contextual word: everywhere else it is a name.
            Tok::Ident(k) if k == "dyn" && matches!(self.peek_at(1), Tok::Ident(n) if n != "where") => {
                self.mark(Role::Word);
                self.bump();
                let b = self.bound_ref("a trait's name")?;
                let span = start.to(b.span);
                // `dyn A + B` (Rust's E0225): one trait. Outside a cast only:
                // after `as` the `+` is the operator (`x as box dyn A + 1`).
                if !self.in_cast && self.at(&Tok::Plus) && matches!(self.peek_at(1), Tok::Ident(_)) {
                    let at = self.span().to(self.peek_span_at(1));
                    self.diags.push(
                        crate::diag::Diag::error(at, "a trait object has one trait")
                            .help(format!("declare one with both, `trait AB: {} + B {{}}`, and `impl AB for S {{}}`", b.name.name)),
                    );
                    return Err(());
                }
                // `dyn Tr + 'a` (milestone LT1, plan §38.3.2): the object's
                // bound, casts included (no program main compiles adds a
                // labelled block to a trait object).
                let mut lts = Vec::new();
                let mut span = span;
                if self.at(&Tok::Plus) && matches!(self.peek_at(1), Tok::Label(_)) {
                    self.bump();
                    let at = self.span();
                    self.view_lifetime(&mut lts);
                    span = span.to(at);
                }
                Ok(TypeExpr { lts, kind: TypeExprKind::Object(Box::new(b)), span })
            }
            // `impl Trait` (milestone W): not in Kl.
            Tok::Ident(k) if k == "impl" && matches!(self.peek_at(1), Tok::Ident(_)) => {
                let at = self.span().to(self.peek_span_at(1));
                self.diags.push(crate::diag::Diag::error(at, "Kl has no `impl Trait` types").help("write a type parameter: `fn f<T: Shape>(x: T)`"));
                Err(())
            }
            Tok::Ident(_) => {
                let mut id = self.ident("a type")?;
                // `module.Type`: another module's; with more names, a
                // projection (milestone I): `T.Item`, `m.Type.Item`.
                while self.at(&Tok::Dot) && matches!(self.peek_at(1), Tok::Ident(_)) {
                    self.bump();
                    let t = self.ident("a type")?;
                    id = Ident { name: format!("{}.{}", id.name, t.name), span: id.span.to(t.span) };
                }
                // `Option<T>`, `Result<T, E>`, `Stack<i64>`: a generic type
                // and its arguments (any other name with `<` is reported by
                // the checker). After `as`, a built-in type without
                // parameters isn't one, so `n as i8 < 0` compares
                // (milestone U). A `<<` outside a cast opens two (milestone
                // I: `Option<<T as Iterator>.Item>`).
                if (self.at(&Tok::Lt) || (self.at(&Tok::Shl) && !self.in_cast)) && (!self.in_cast || !plain_builtin_type(&id.name)) {
                    let _open = self.open_angle();
                    let mut args: Vec<TypeExpr> = Vec::new();
                    let mut lts: Vec<Ident> = Vec::new();
                    loop {
                        // A lifetime argument (milestone LT1, plan §38.3.2):
                        // `Lexer<'a>`, `str<'a>`, `Two<'a, T>`; before the
                        // type arguments.
                        if let Tok::Label(l) = self.peek().clone() {
                            if let Some(a) = args.last() {
                                let at = self.span();
                                self.diags.push(crate::diag::Diag::error(at, format!("lifetimes come before type arguments: move `'{l}` before `{}`", type_text(a))));
                            }
                            self.view_lifetime(&mut lts);
                            if !self.eat(&Tok::Comma) || self.at_close_angle() {
                                break;
                            }
                            continue;
                        }
                        args.push(self.type_expr()?);
                        if !self.eat(&Tok::Comma) || self.at_close_angle() {
                            break;
                        }
                    }
                    let end = self.close_angle()?;
                    if args.is_empty() {
                        return Ok(TypeExpr { lts, kind: TypeExprKind::Name(id.name), span: id.span.to(end) });
                    }
                    return Ok(TypeExpr { lts, kind: TypeExprKind::Generic(id.clone(), args), span: id.span.to(end) });
                }
                Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Name(id.name), span: id.span })
            }
            // `<T as Trait>.Name` (milestone I): the qualified form.
            Tok::Lt | Tok::Shl if !self.in_cast || self.at(&Tok::Lt) => {
                let (ty, b, names, end) = self.qualified()?;
                Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Qualified(Box::new(ty), Box::new(b), names), span: start.to(end) })
            }
            Tok::Star => {
                self.mark(Role::TypeStar);
                self.bump();
                // `*'a T`, `*'a const T` (milestone LT1, plan §38.3.1).
                let mut lts = Vec::new();
                self.view_lifetime(&mut lts);
                let kw = self.view_kw();
                if kw == ViewKw::Raw {
                    self.view_lifetime(&mut lts);
                }
                let elem = self.type_expr()?;
                let span = start.to(elem.span);
                Ok(TypeExpr { lts, kind: TypeExprKind::Ptr(Box::new(elem), kw), span })
            }
            Tok::Box => {
                self.bump();
                // (Milestone LT1, §38.3.3: an owner has no lifetime.)
                if let Tok::Label(l) = self.peek().clone() {
                    let at = self.bump().span;
                    self.diags.push(
                        crate::diag::Diag::error(at, format!("a `box` owns what it points at: it has no lifetime (`'{l}`)"))
                            .fix("delete the lifetime", vec![(Span { lo: at.lo, hi: self.span().lo }, String::new())]),
                    );
                }
                let inner = self.type_expr()?;
                let span = start.to(inner.span);
                Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Box(Box::new(inner)), span })
            }
            Tok::LBracket => {
                self.bump();
                if matches!(self.peek(), Tok::Ident(d) if d == "dyn") {
                    self.bump();
                    self.mark(Role::TypeClose);
                    self.expect(&Tok::RBracket, "`]`")?;
                    let elem = self.type_expr()?;
                    let span = start.to(elem.span);
                    return Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Dyn(Box::new(elem)), span });
                }
                if self.at(&Tok::RBracket) {
                    self.mark(Role::TypeClose);
                }
                if self.eat(&Tok::RBracket) {
                    // `[]'a T` (milestone LT1).
                    let mut lts = Vec::new();
                    self.view_lifetime(&mut lts);
                    let kw = self.view_kw();
                    if kw == ViewKw::Raw {
                        self.view_lifetime(&mut lts);
                    }
                    let elem = self.type_expr()?;
                    let span = start.to(elem.span);
                    return Ok(TypeExpr { lts, kind: TypeExprKind::Slice(Box::new(elem), kw), span });
                }
                let n = self.length()?;
                self.mark(Role::TypeClose);
                self.expect(&Tok::RBracket, "`]`")?;
                let elem = self.type_expr()?;
                let span = start.to(elem.span);
                Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Array(Box::new(n), Box::new(elem)), span })
            }
            // `()`, the unit type, and `!` (milestone S).
            Tok::LParen if *self.peek_at(1) == Tok::RParen => {
                self.bump();
                let end = self.bump().span;
                Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Unit, span: start.to(end) })
            }
            // `(A, B)` or `(A,)`, a tuple (milestone Q); `(A)` is A.
            Tok::LParen => {
                self.bump();
                let mut elems = vec![self.type_expr()?];
                let mut comma = false;
                while self.eat(&Tok::Comma) {
                    comma = true;
                    if self.at(&Tok::RParen) {
                        break;
                    }
                    elems.push(self.type_expr()?);
                }
                let end = self.expect(&Tok::RParen, "`)` or `,`")?;
                if !comma {
                    let mut t = elems.pop().unwrap();
                    t.span = start.to(end);
                    return Ok(t);
                }
                Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Tuple(elems), span: start.to(end) })
            }
            Tok::Bang => {
                self.bump();
                Ok(TypeExpr { lts: Vec::new(), kind: TypeExprKind::Never, span: start })
            }
            Tok::Const => {
                self.diags.push(
                    crate::diag::Diag::error(self.span(), "`const` goes after `*` or `[]`: `*const T` and `[]const T` are read-only views")
                        .note(None, "arrays, structs and `[dyn]` arrays are read-only when the variable holding them is a `let`"),
                );
                Err(())
            }
            _ => {
                self.error_here("a type");
                Err(())
            }
        }
    }

    /// `<TYPE as BOUND>.NAME { .NAME }` (milestone I; `<` or `<<` is next):
    /// the type, the trait, the names after it, and the last one's span.
    fn qualified(&mut self) -> PResult<(TypeExpr, BoundRef, Vec<Ident>, Span)> {
        // (The second half of a `<<` split here is the first's token, which
        // `klc fmt` spaces as an argument list's `<`.)
        if self.at(&Tok::Lt) && self.roles.get(self.pos) != Some(&Role::AngleOpen) {
            self.mark(Role::QualOpen);
            self.bump();
        } else {
            self.open_angle();
        }
        let ty = self.nested(|p| p.with_cast(false, |p| p.type_expr_in()))?;
        if !self.at(&Tok::As) {
            self.error_here("`as` and a trait (`<T as Trait>.Name`)");
            return Err(());
        }
        self.bump();
        let b = self.bound_ref("a trait's name")?;
        self.close_angle()?;
        let mut names = Vec::new();
        if !self.at(&Tok::Dot) {
            self.error_here("`.` and an associated item's name (`<T as Trait>.Name`)");
            return Err(());
        }
        while self.at(&Tok::Dot) && matches!(self.peek_at(1), Tok::Ident(_)) {
            self.bump();
            names.push(self.ident("an associated item's name")?);
        }
        if names.is_empty() {
            self.error_here("an associated item's name");
            return Err(());
        }
        let end = names.last().unwrap().span;
        Ok((ty, b, names, end))
    }

    /// Run `f` with `in_cast` set as given (restored after).
    fn with_cast<T>(&mut self, in_cast: bool, f: impl FnOnce(&mut Self) -> T) -> T {
        let saved = std::mem::replace(&mut self.in_cast, in_cast);
        let r = f(self);
        self.in_cast = saved;
        r
    }

    /// Is the next token a `>` closing type arguments (or the start of
    /// `>>`, `>=`, `>>=`)?
    fn at_close_angle(&self) -> bool {
        matches!(self.peek(), Tok::Gt | Tok::Shr | Tok::Ge | Tok::ShrEq)
    }

    /// The `>` closing type arguments: `>>` closes two (`Option<Option<T>>`),
    /// so it is split, and the second `>` stays for the outer type.
    fn close_angle(&mut self) -> PResult<Span> {
        if self.at_close_angle() {
            self.mark(Role::AngleClose);
        }
        // `>>`, `>=` and `>>=` start with this `>`: the rest stays
        // (`Option<i64>= None`, `Option<Option<i64>>= None`).
        let rest = match self.peek() {
            Tok::Shr => Some(Tok::Gt),
            Tok::Ge => Some(Tok::Eq),
            Tok::ShrEq => Some(Tok::Ge),
            _ => None,
        };
        if let Some(rest) = rest {
            let t = &mut self.toks[self.pos];
            let first = Span { lo: t.span.lo, hi: t.span.lo + 1 };
            t.tok = rest;
            t.span.lo += 1;
            return Ok(first);
        }
        self.expect(&Tok::Gt, "`>` or `,` after the type arguments")
    }

    /// `const` or `raw` after `*` or `[]` (`raw` is a word only there,
    /// before a type).
    /// A lifetime written in a type, if one is next (milestone LT1): kept
    /// in `lts`; in a body refused (LD112: lifetimes are inferred there),
    /// but `'_`, which means nothing there.
    fn view_lifetime(&mut self, lts: &mut Vec<Ident>) {
        let Tok::Label(l) = self.peek().clone() else { return };
        let span = self.bump().span;
        if self.body_depth > 0 {
            if l != "_" {
                let del = self.item_cut(self.pos - 1, self.pos - 1);
                self.diags.push(
                    crate::diag::Diag::error(span, format!("lifetimes are inferred in a body: delete `'{l}`"))
                        .note(None, "a lifetime is written in a signature or a declaration; in a body the checker works out how long each view lives")
                        .fix("delete the lifetime", vec![(del, String::new())]),
                );
            }
            return;
        }
        // (What deleting it deletes, for the checker's quick fixes: KF16.)
        let cut = self.item_cut(self.pos - 1, self.pos - 1);
        if cut != span {
            self.lt_cuts.push((span.lo, cut));
        }
        lts.push(Ident { name: l, span });
    }

    /// What deleting the tokens `k0` to `k1` deletes so that what is left
    /// still parses (KF16): after a `+` (`dyn Tr + 'a`) the `+` too; alone
    /// in a `<...>` list the `<>` too; one of several its comma; else the
    /// tokens.
    fn item_cut(&self, k0: usize, k1: usize) -> Span {
        let tok = |i: usize| &self.toks[i.min(self.toks.len() - 1)];
        let (lo, hi) = (tok(k0).span.lo, tok(k1).span.hi);
        let (prev, next) = (if k0 > 0 { &tok(k0 - 1).tok } else { &Tok::Eof }, &tok(k1 + 1).tok);
        let closes = matches!(next, Tok::Gt | Tok::Shr | Tok::Ge | Tok::ShrEq);
        match prev {
            Tok::Plus if k0 >= 2 => Span { lo: tok(k0 - 2).span.hi, hi },
            Tok::Lt if closes => Span { lo: tok(k0 - 1).span.lo, hi: tok(k1 + 1).span.lo + 1 },
            // (Alone with a trailing comma, `<'b,>`: the `<>` too.)
            Tok::Lt if *next == Tok::Comma && matches!(tok(k1 + 2).tok, Tok::Gt | Tok::Shr | Tok::Ge | Tok::ShrEq) => Span { lo: tok(k0 - 1).span.lo, hi: tok(k1 + 2).span.lo + 1 },
            _ if *next == Tok::Comma => Span { lo, hi: tok(k1 + 2).span.lo },
            Tok::Comma if closes && k0 >= 2 => Span { lo: tok(k0 - 2).span.hi, hi },
            _ => Span { lo, hi },
        }
    }

    fn view_kw(&mut self) -> ViewKw {
        if self.eat(&Tok::Const) {
            return ViewKw::Const;
        }
        if matches!(self.peek(), Tok::Ident(r) if r == "raw") && (self.starts_type(1) || matches!(self.peek_at(1), Tok::Label(_))) {
            self.mark(Role::Word);
            self.bump();
            return ViewKw::Raw;
        }
        ViewKw::Plain
    }

    /// Does the token `k` ahead start a type?
    fn starts_type(&self, k: usize) -> bool {
        // `()` (milestone S), `(A, B)` (milestone Q)
        matches!(self.peek_at(k), Tok::Ident(_) | Tok::Star | Tok::LBracket | Tok::Fn | Tok::Box | Tok::Const | Tok::Bang | Tok::LParen)
    }

    // ---- blocks and statements ----------------------------------------

    fn block(&mut self) -> PResult<Block> {
        let start = self.expect(&Tok::LBrace, "`{`")?;
        // Inside braces struct literals are allowed again.
        self.nested(|p| p.with_no_struct(false, |p| p.block_rest(start)))
    }

    fn block_rest(&mut self, start: Span) -> PResult<Block> {
        let mut stmts = Vec::new();
        let mut tail = None;
        loop {
            if self.at(&Tok::RBrace) {
                break;
            }
            if self.at(&Tok::Eof) {
                if !self.diags.has_errors() {
                    self.diags.error(start, "unclosed `{`");
                }
                return Err(());
            }
            match self.stmt() {
                Ok(StmtOrTail::Stmt(s)) => stmts.push(s),
                Ok(StmtOrTail::Tail(e)) => tail = Some(Box::new(e)),
                Ok(StmtOrTail::Empty) => {}
                Err(()) => self.sync_stmt(),
            }
        }
        let end = self.bump().span;
        Ok(Block { stmts, tail, span: start.to(end) })
    }

    /// After an error in a statement: skip past the next `;` or stop before
    /// the `}` that closes the current block.
    fn sync_stmt(&mut self) {
        let mut depth = 0i32;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Semi if depth == 0 => {
                    self.bump();
                    return;
                }
                Tok::RBrace if depth == 0 => return,
                Tok::LBrace => depth += 1,
                Tok::RBrace => depth -= 1,
                Tok::Let | Tok::Var if depth == 0 => return,
                _ => {}
            }
            self.bump();
        }
    }

    fn stmt(&mut self) -> PResult<StmtOrTail> {
        match self.peek() {
            Tok::Fn if matches!(self.peek_at(1), Tok::Ident(_)) => {
                self.diags.push(
                    crate::diag::Diag::error(self.span(), "functions can only be declared at the top level, not inside a block")
                        .note(None, "functions don't capture local variables; declare it outside and pass what it needs as parameters"),
                );
                // Skip the whole nested function: its header, then its body.
                while !matches!(self.peek(), Tok::LBrace | Tok::Eof | Tok::RBrace) {
                    self.bump();
                }
                if self.at(&Tok::LBrace) {
                    let _ = self.block();
                }
                Ok(StmtOrTail::Empty)
            }
            Tok::Semi => {
                self.bump();
                Ok(StmtOrTail::Empty)
            }
            Tok::Const => {
                self.const_item();
                Err(())
            }
            Tok::Defer => {
                let start = self.bump().span;
                if matches!(self.peek(), Tok::Let | Tok::Var | Tok::Defer) {
                    let what = self.peek().describe();
                    self.diags.error(self.span(), format!("{what} can't be deferred; defer an expression, assignment or block"));
                    return Err(());
                }
                let s = match self.stmt()? {
                    StmtOrTail::Stmt(s) => s,
                    StmtOrTail::Tail(e) => Stmt::Expr { expr: e, semi: true },
                    StmtOrTail::Empty => {
                        self.diags.error(start, "`defer` needs a statement");
                        return Err(());
                    }
                };
                Ok(StmtOrTail::Stmt(Stmt::Defer(Box::new(s))))
            }
            Tok::Ident(w) if w == "wait" && matches!(self.peek_at(1), Tok::Ident(u) if u == "until") => {
                let start = self.bump().span;
                self.bump();
                let cond = self.expr()?;
                let end = self.expect(&Tok::Semi, "`;`")?;
                Ok(StmtOrTail::Stmt(Stmt::WaitUntil(cond, start.to(end))))
            }
            Tok::Let | Tok::Var if self.at_let_pattern() => {
                // `let PATTERN = e else { ... };`
                let start = self.span();
                let mutable = self.bump().tok == Tok::Var;
                let pat = self.or_pattern()?;
                let ty = if self.eat(&Tok::Colon) { Some(self.type_expr()?) } else { None };
                self.expect(&Tok::Eq, "`=` and the value to match")?;
                let init = self.expr()?;
                // `let Some(v) = wait change R within T ms else { ... };`: the
                // `else` went to the wait.
                if !self.at(&Tok::Else)
                    && let ExprKind::WaitChange(w) = &init.kind
                    && matches!(w.within, Some((_, _, Some(_))))
                {
                    self.diags.push(
                        crate::diag::Diag::error(init.span, "this `else` is the `wait change`'s, so the let-else has none")
                            .note(None, "a `wait change ... within` takes the `else` after it as what to do on a timeout")
                            .help("put the wait in parentheses: `let Some(v) = (wait change R within T ms) else { ... };`"),
                    );
                    return Err(());
                }
                // Without `else` (milestone Q): the pattern must match every
                // value (`let (a, b) = pair;`), which the checker checks.
                if !self.at(&Tok::Else) {
                    let end = self.expect(&Tok::Semi, "`;`, or `else { ... }` (a let-else)")?;
                    return Ok(StmtOrTail::Stmt(Stmt::LetElse { pat, mutable, ty, init, els: None, span: start.to(end) }));
                }
                self.bump();
                let els = Some(self.block()?);
                let end = self.expect(&Tok::Semi, "`;` after the `else` block")?;
                Ok(StmtOrTail::Stmt(Stmt::LetElse { pat, mutable, ty, init, els, span: start.to(end) }))
            }
            Tok::Let | Tok::Var => {
                let mutable = self.bump().tok == Tok::Var;
                let name = self.ident("a variable name")?;
                let ty = if self.eat(&Tok::Colon) { Some(self.type_expr()?) } else { None };
                if !self.at(&Tok::Eq) {
                    self.error_here("`=` and an initial value (variables must be initialised)");
                    return Err(());
                }
                self.bump();
                let init = self.expr()?;
                // Keep the declaration even without its `;`, so later uses
                // of the name aren't reported as unknown.
                let _ = self.expect(&Tok::Semi, "`;`");
                Ok(StmtOrTail::Stmt(Stmt::Let { name, mutable, ty, init }))
            }
            _ if self.at_block_like() => {
                // A block-like expression ends the statement by itself (no `;`
                // needed), unless it is the last thing in the block.
                let e = self.block_like()?;
                if self.eat(&Tok::Semi) {
                    Ok(StmtOrTail::Stmt(Stmt::Expr { expr: e, semi: true }))
                } else if self.at(&Tok::RBrace) {
                    Ok(StmtOrTail::Tail(e))
                } else {
                    Ok(StmtOrTail::Stmt(Stmt::Expr { expr: e, semi: false }))
                }
            }
            _ => {
                let e = self.expr()?;
                if let Some(op) = assign_op(self.peek()) {
                    self.bump();
                    let value = self.expr()?;
                    let span = e.span.to(value.span);
                    // `x += 1 }` is accepted without the `;`, as in Rust.
                    if !self.at(&Tok::RBrace) {
                        self.expect(&Tok::Semi, "`;`")?;
                    }
                    return Ok(StmtOrTail::Stmt(Stmt::Assign { op, place: e, value, span }));
                }
                if self.eat(&Tok::Semi) {
                    Ok(StmtOrTail::Stmt(Stmt::Expr { expr: e, semi: true }))
                } else if self.at(&Tok::RBrace) {
                    Ok(StmtOrTail::Tail(e))
                } else {
                    self.error_here("`;`");
                    Err(())
                }
            }
        }
    }

    /// After `let` or `var`: a pattern rather than a name? `Some(x)`,
    /// `None`, `Ok(v)`, `Err(e)` or `Enum.Variant(...)` (let-else), or
    /// (milestone Q) `(a, b)`, `Point { x, y }`, `_` or a literal.
    fn at_let_pattern(&self) -> bool {
        match self.peek_at(1) {
            Tok::Ident(n) if is_builtin_variant(n) => true,
            Tok::Ident(_) => matches!(self.peek_at(2), Tok::Dot | Tok::LBrace | Tok::At),
            Tok::LParen | Tok::Int(_) | Tok::Char(_) | Tok::Str(_) | Tok::True | Tok::False | Tok::Minus | Tok::DotDot | Tok::DotDotEq => true,
            _ => false,
        }
    }

    // ---- expressions ---------------------------------------------------

    pub fn expr(&mut self) -> PResult<Expr> {
        self.nested(|p| p.range_expr())
    }

    /// An expression that may not be a range at its top: an index or a
    /// slice's bound (`a[i..j]` is a slice, not an index by a range).
    fn expr_no_range(&mut self) -> PResult<Expr> {
        self.nested(|p| p.binary(0))
    }

    /// `a..b` or `a..=b` (milestone Q2: a range value, as in Rust the
    /// loosest operator but assignment), or an expression without one.
    fn range_expr(&mut self) -> PResult<Expr> {
        if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
            let op = if self.at(&Tok::DotDot) { ".." } else { "..=" };
            self.diags.push(
                Diag::error(self.span(), format!("a range value needs its start: Kl has no `{op}b` or `..` values (Rust's `RangeTo` and `RangeFull`)"))
                    .help("write both ends, `0..b`"),
            );
            return Err(());
        }
        let lo = self.binary(0)?;
        if !matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
            return Ok(lo);
        }
        let inclusive = self.bump().tok == Tok::DotDotEq;
        if matches!(self.peek(), Tok::Semi | Tok::RParen | Tok::RBracket | Tok::RBrace | Tok::Comma | Tok::Eof) || (self.no_struct && self.at(&Tok::LBrace)) {
            let msg = if inclusive {
                "an inclusive range needs its end (`a..=b`)".to_string()
            } else {
                "a range value needs its end: Kl has no `a..` values (Rust's `RangeFrom`)".to_string()
            };
            self.diags.push(Diag::error(self.prev_span(), msg).help("write both ends, `a..b`"));
            return Err(());
        }
        let hi = self.binary(0)?;
        if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
            self.diags.error(self.span(), "ranges can't be chained (`a..b..c`); use parentheses");
            return Err(());
        }
        let span = lo.span.to(hi.span);
        Ok(Expr { kind: ExprKind::Range(Box::new(lo), Box::new(hi), inclusive), span })
    }

    /// An expression in the head of `if`/`while`/`for`.
    fn cond_expr(&mut self) -> PResult<Expr> {
        self.with_no_struct(true, |p| p.expr())
    }

    /// Precedence climbing over the binary operators.
    fn binary(&mut self, min_prec: u8) -> PResult<Expr> {
        let beside = self.chain_start();
        let mut lhs = self.cast()?;
        let mut h = self.height;
        while let Some((op, prec)) = binop_of(self.peek()) {
            if prec < min_prec {
                break;
            }
            let at = self.bump().span;
            self.height = 0;
            let rhs = self.binary(prec + 1)?;
            h = self.chain_link(h, at)?;
            if let Some((op2, _)) = binop_of(self.peek()).filter(|(o, _)| op.is_comparison() && o.is_comparison()) {
                self.diags.error(
                    self.span(),
                    format!("comparison operators cannot be chained (`{}` after `{}`); use parentheses", op2.symbol(), op.symbol()),
                );
                return Err(());
            }
            let span = lhs.span.to(rhs.span);
            lhs = Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span };
        }
        self.chain_end(beside, h);
        Ok(lhs)
    }

    fn cast(&mut self) -> PResult<Expr> {
        let beside = self.chain_start();
        let mut e = self.unary()?;
        let mut h = self.height;
        while self.at(&Tok::As) {
            let at = self.bump().span;
            self.height = 0;
            let saved = std::mem::replace(&mut self.in_cast, true);
            let ty = self.type_expr();
            self.in_cast = saved;
            let ty = ty?;
            h = self.chain_link(h, at)?;
            let span = e.span.to(ty.span);
            e = Expr { kind: ExprKind::Cast(Box::new(e), ty), span };
        }
        self.chain_end(beside, h);
        Ok(e)
    }

    fn unary(&mut self) -> PResult<Expr> {
        if matches!(self.peek(), Tok::Minus | Tok::Bang | Tok::Amp | Tok::Star) {
            self.mark(Role::Unary);
            return self.nested(|p| p.unary_in());
        }
        // `box e` (milestone Y): a word, spaced as one (`box |x| x`, `box
        // (a, b)`).
        if self.at(&Tok::Box) {
            return self.nested(|p| p.unary_in());
        }
        self.unary_in()
    }

    fn unary_in(&mut self) -> PResult<Expr> {
        let op = match self.peek() {
            Tok::Minus => UnOp::Neg,
            Tok::Bang => UnOp::Not,
            Tok::Amp | Tok::Star | Tok::Box => {
                let tok = self.bump().tok.clone();
                let start = self.prev_span();
                let e = self.unary()?;
                let span = start.to(e.span);
                let kind = match tok {
                    Tok::Amp => ExprKind::AddrOf(Box::new(e)),
                    Tok::Star => ExprKind::Deref(Box::new(e)),
                    // `box e` (milestone Y, plan §36.3.3): a prefix operator.
                    _ => ExprKind::BoxNew(Box::new(e)),
                };
                return Ok(Expr { kind, span });
            }
            _ => return self.postfix(),
        };
        let start = self.bump().span;
        let e = self.unary()?;
        let span = start.to(e.span);
        Ok(Expr { kind: ExprKind::Unary(op, Box::new(e)), span })
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let beside = self.chain_start();
        let mut e = self.primary()?;
        let mut h = self.height;
        loop {
            // (Each operation is a link of the chain, KF2, but a call of a
            // field or of type arguments, a method call, is one with them.)
            let at = self.span();
            let call_of = matches!(e.kind, ExprKind::Field(..) | ExprKind::TypeArgs(..));
            self.height = 0;
            match self.peek() {
                Tok::LParen => {
                    self.mark(Role::Postfix);
                    self.bump();
                    let args = self.with_no_struct(false, |p| p.comma_list(&Tok::RParen))?;
                    let end = self.expect(&Tok::RParen, "`)` or `,`")?;
                    let span = e.span.to(end);
                    e = Expr { kind: ExprKind::Call(Box::new(e), args), span };
                    h = if call_of { self.chain_join(h) } else { self.chain_link(h, at)? };
                    continue;
                }
                // `f::<T>(...)`, Rust's turbofish: Kl's is `f.<T>(...)`
                // (milestone U). Reported with the fix, and read as that.
                Tok::Colon if *self.peek_at(1) == Tok::Colon && *self.peek_at(2) == Tok::Lt => {
                    let colons = self.span().to(self.toks[self.pos + 1].span);
                    self.diags.push(
                        crate::diag::Diag::error(colons, "Kl writes explicit type arguments after a `.`: `f.<T>(...)`, not `f::<T>(...)`")
                            .note(None, "Kl writes Rust's `::` as `.` (`E.from_int`, `module.f`), and so Rust's `::<` as `.<`")
                            .fix("write `.<`", vec![(colons, ".".into())]),
                    );
                    self.bump();
                    self.bump();
                    e = self.type_args(e)?;
                }
                Tok::Dot if matches!(self.peek_at(1), Tok::Lt | Tok::Shl) => {
                    self.bump();
                    e = self.type_args(e)?;
                }
                Tok::Dot => {
                    self.bump();
                    // `t.0`: a tuple's element (milestone Q).
                    let field = match self.peek().clone() {
                        Tok::Int(n) => {
                            let span = self.bump().span;
                            let name = n.to_string();
                            // Only plain decimal, as written: not `t.01`,
                            // `t.0x1` or `t.1_0` (the lexer took them as 1,
                            // 1 and 10).
                            if (span.hi - span.lo) as usize != name.len() {
                                self.diags.error(span, "a tuple's element is named by a plain decimal number (`t.0`, `t.1`), without a leading zero, `_`, prefix or suffix");
                            }
                            Ident { name, span }
                        }
                        _ => self.ident("a field name")?,
                    };
                    let span = e.span.to(field.span);
                    e = Expr { kind: ExprKind::Field(Box::new(e), field), span };
                }
                Tok::LBracket => {
                    self.mark(Role::Postfix);
                    self.bump();
                    e = self.with_no_struct(false, |p| p.index_or_slice(e))?;
                }
                Tok::Question => {
                    let end = self.bump().span;
                    let span = e.span.to(end);
                    e = Expr { kind: ExprKind::Try(Box::new(e)), span };
                }
                _ => {
                    self.chain_end(beside, h);
                    return Ok(e);
                }
            }
            h = self.chain_link(h, at)?;
        }
    }

    /// After `e.`: explicit type arguments `<A, B>` (`<` is next;
    /// milestone U), `max.<i64>`, `Stack.<i64>.new()`.
    fn type_args(&mut self, e: Expr) -> PResult<Expr> {
        self.open_angle();
        let mut args = Vec::new();
        loop {
            if self.at_close_angle() && args.is_empty() {
                self.error_here("a type (`f.<i64>(...)` gives `f` its type arguments)");
                return Err(());
            }
            args.push(self.type_expr()?);
            if !self.eat(&Tok::Comma) || self.at_close_angle() {
                break;
            }
        }
        let end = self.close_angle()?;
        let span = e.span.to(end);
        if self.at(&Tok::LBrace) && !self.no_struct && matches!(e.kind, ExprKind::Name(_) | ExprKind::Field(..)) {
            self.diags.push(
                crate::diag::Diag::error(span, "a struct literal takes no type arguments: its type comes from its fields' values, or from the type expected")
                    .help("write `Name { ... }`, and if nothing says its type, give it one: `let s: Stack<i64> = Stack { ... };`"),
            );
            return Err(());
        }
        Ok(Expr { kind: ExprKind::TypeArgs(Box::new(e), args), span })
    }

    /// After `base[`: an index `base[i]` or a slice `base[lo..hi]` or
    /// `base[lo..=hi]`.
    fn index_or_slice(&mut self, base: Expr) -> PResult<Expr> {
        let lo = if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) { None } else { Some(Box::new(self.expr_no_range()?)) };
        if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
            let inclusive = self.bump().tok == Tok::DotDotEq;
            let hi = if self.at(&Tok::RBracket) {
                if inclusive {
                    self.error_here("the end of an inclusive range (`a[i..=j]`)");
                    return Err(());
                }
                None
            } else {
                Some(Box::new(self.expr_no_range()?))
            };
            let end = self.expect(&Tok::RBracket, "`]`")?;
            let span = base.span.to(end);
            return Ok(Expr { kind: ExprKind::Slice(Box::new(base), lo, hi, inclusive), span });
        }
        let end = self.expect(&Tok::RBracket, "`]` or `..`")?;
        let span = base.span.to(end);
        Ok(Expr { kind: ExprKind::Index(Box::new(base), lo.unwrap()), span })
    }

    /// Comma-separated expressions up to (not including) `close`; a trailing
    /// comma is allowed.
    fn comma_list(&mut self, close: &Tok) -> PResult<Vec<Expr>> {
        let mut v = Vec::new();
        while !self.at(close) {
            v.push(self.expr()?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        Ok(v)
    }

    fn primary(&mut self) -> PResult<Expr> {
        let span = self.span();
        // `<T as Trait>.f` (milestone I): the qualified form (a type after
        // the `<`; anything else keeps main's error).
        if self.at(&Tok::Lt) && (self.starts_type(1) || *self.peek_at(1) == Tok::Lt) {
            let (ty, b, names, end) = self.qualified()?;
            return Ok(Expr { kind: ExprKind::Qualified(Box::new(ty), Box::new(b), names), span: span.to(end) });
        }
        // A closure (milestone J, plan §30.3): `|`, `||`, or `move` before
        // one of them where the file allows `move` closures.
        if self.at_closure() {
            return self.closure();
        }
        if let Some(decl) = self.move_decl
            && matches!(self.peek(), Tok::Ident(n) if n == "move")
            && matches!(self.peek_at(1), Tok::Pipe | Tok::OrOr)
        {
            let end = self.statement_end();
            self.move_names.push((span.to(end), decl));
        }
        let kind = match self.peek().clone() {
            Tok::Int(v) => {
                self.bump();
                ExprKind::Int(v)
            }
            Tok::Float(v) => {
                self.bump();
                ExprKind::Float(v)
            }
            Tok::Char(c) => {
                self.bump();
                ExprKind::Char(c)
            }
            Tok::Str(s) => {
                self.bump();
                ExprKind::Str(s)
            }
            Tok::True | Tok::False => ExprKind::Bool(self.bump().tok == Tok::True),
            Tok::Null => {
                self.bump();
                ExprKind::Null
            }
            Tok::Ident(_) if self.at_block_like() => return self.block_like(),
            Tok::Ident(w) if w == "wait" && matches!(self.peek_at(1), Tok::Ident(c) if c == "change") => return self.wait_change(),
            Tok::Ident(name) if *self.peek_at(1) == Tok::LParen && crate::ast::LayoutOp::from_name(&name).is_some() => {
                // `size_of(T)`, `align_of(T)`, `offset_of(T, field)`
                // (milestone H): the first argument is a type.
                let op = crate::ast::LayoutOp::from_name(&name).unwrap();
                self.bump();
                self.bump();
                let ty = self.type_expr()?;
                let field = if op == crate::ast::LayoutOp::OffsetOf {
                    self.expect(&Tok::Comma, "`,` and a field's name (`offset_of(T, field)`)")?;
                    match self.peek().clone() {
                        // A tuple's element, `offset_of((u8, u32), 1)`.
                        Tok::Int(n) => {
                            let sp = self.bump().span;
                            Some(Ident { name: n.to_string(), span: sp })
                        }
                        _ => Some(self.ident("a field's name")?),
                    }
                } else {
                    None
                };
                self.eat(&Tok::Comma);
                let end = self.expect(&Tok::RParen, "`)`")?;
                return Ok(Expr { kind: ExprKind::Layout(op, ty, field), span: span.to(end) });
            }
            Tok::Ident(name) if name == "alloc" && *self.peek_at(1) == Tok::LParen => {
                // `alloc(T)` / `alloc([]T, n)`: the first argument is a type.
                self.bump();
                self.bump();
                let ty = self.type_expr()?;
                let n = if self.eat(&Tok::Comma) && !self.at(&Tok::RParen) {
                    Some(Box::new(self.with_no_struct(false, |p| p.expr())?))
                } else {
                    None
                };
                self.eat(&Tok::Comma);
                let end = self.expect(&Tok::RParen, "`)`")?;
                return Ok(Expr { kind: ExprKind::Alloc(ty, n), span: span.to(end) });
            }
            Tok::Ident(name) => {
                self.bump();
                if self.at(&Tok::LBrace) && !self.no_struct {
                    return self.struct_lit(Ident { name, span });
                }
                // `module.Type { ... }`: another module's struct.
                if !self.no_struct
                    && self.at(&Tok::Dot)
                    && let Tok::Ident(t) = self.peek_at(1).clone()
                    && *self.peek_at(2) == Tok::LBrace
                {
                    self.bump();
                    let end = self.bump().span;
                    return self.struct_lit(Ident { name: format!("{name}.{t}"), span: span.to(end) });
                }
                ExprKind::Name(name)
            }
            // `()`, the unit value (milestone S).
            Tok::LParen if *self.peek_at(1) == Tok::RParen => {
                self.bump();
                let end = self.bump().span;
                return Ok(Expr { kind: ExprKind::Unit, span: span.to(end) });
            }
            Tok::LParen => {
                self.bump();
                // (`(lo..hi)`, a range, is parsed as any expression is,
                // milestone Q2.)
                let mut e = self.with_no_struct(false, |p| p.expr())?;
                // `(a, b)`, `(a,)`: a tuple (milestone Q).
                if self.at(&Tok::Comma) {
                    let mut elems = vec![e];
                    while self.eat(&Tok::Comma) {
                        if self.at(&Tok::RParen) {
                            break;
                        }
                        elems.push(self.with_no_struct(false, |p| p.expr())?);
                    }
                    let end = self.expect(&Tok::RParen, "`)` or `,`")?;
                    return Ok(Expr { kind: ExprKind::Tuple(elems), span: span.to(end) });
                }
                let end = self.expect(&Tok::RParen, "`)`")?;
                e.span = span.to(end);
                return Ok(e);
            }
            Tok::LBracket => {
                self.bump();
                return self.with_no_struct(false, |p| p.array_lit(span));
            }
            _ if self.at_block_like() => return self.block_like(),
            Tok::Return => {
                self.bump();
                let value = if matches!(self.peek(), Tok::Semi | Tok::RBrace | Tok::RParen | Tok::Comma) {
                    None
                } else {
                    Some(Box::new(self.expr()?))
                };
                let end = value.as_ref().map_or(span, |v| v.span);
                return Ok(Expr { kind: ExprKind::Return(value), span: span.to(end) });
            }
            Tok::Break => {
                self.bump();
                let label = self.opt_label();
                let value = if self.starts_expr() { Some(Box::new(self.expr()?)) } else { None };
                ExprKind::Break(label, value)
            }
            Tok::Continue => {
                self.bump();
                ExprKind::Continue(self.opt_label())
            }
            _ => {
                self.error_here("an expression");
                return Err(());
            }
        };
        Ok(Expr { kind, span: span.to(self.prev_span()) })
    }

    /// Does a closure start here (milestone J, plan §30.3): `|`, `||`, or
    /// `move` before one of them in a file whose `move`s allow it?
    fn at_closure(&self) -> bool {
        match self.peek() {
            Tok::Pipe | Tok::OrOr => true,
            Tok::Ident(n) => n == "move" && self.move_decl.is_none() && matches!(self.peek_at(1), Tok::Pipe | Tok::OrOr),
            _ => false,
        }
    }

    /// The span of the last token of the statement starting here: up to a
    /// `;` or `,` outside brackets, or before a closing bracket of an
    /// enclosing one (for `ast::Module::move_names`).
    fn statement_end(&self) -> Span {
        let mut depth = 0i32;
        let mut last = self.span();
        for t in &self.toks[self.pos..] {
            match t.tok {
                Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
                Tok::RParen | Tok::RBracket | Tok::RBrace if depth == 0 => break,
                Tok::RParen | Tok::RBracket | Tok::RBrace => depth -= 1,
                Tok::Semi | Tok::Comma if depth == 0 => break,
                Tok::Eof => break,
                _ => {}
            }
            last = t.span;
        }
        last
    }

    /// `[move] |params| body`, `[move] || body`, `|params| -> T { ... }`
    /// (milestone J, plan §30.3). The body is any expression (an
    /// assignment, `total += i`, taken as a block holding it, as a match
    /// arm's), so a closure is the loosest of expressions; it keeps the
    /// struct-literal restriction of an `if`'s or `while`'s head.
    fn closure(&mut self) -> PResult<Expr> {
        use crate::diag::Diag;
        let start = self.span();
        let move_ = if matches!(self.peek(), Tok::Ident(n) if n == "move") { Some(self.bump().span) } else { None };
        let mut params = Vec::new();
        let head_end = if self.at(&Tok::OrOr) {
            self.mark(Role::ClosureClose);
            self.bump().span
        } else {
            self.mark(Role::ClosureOpen);
            self.bump();
            loop {
                if self.at(&Tok::Pipe) {
                    break;
                }
                let p = self.pattern()?;
                let t = if self.eat(&Tok::Colon) { Some(self.type_expr()?) } else { None };
                params.push((p, t));
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            if !self.at(&Tok::Pipe) {
                self.error_here(if params.is_empty() { "a closure's parameter, or `|`" } else { "`,` or `|` after the closure's parameter" });
                return Err(());
            }
            self.mark(Role::ClosureClose);
            self.bump().span
        };
        let head = start.to(head_end);
        let ret = if self.eat(&Tok::Arrow) { Some(self.type_expr()?) } else { None };
        let body = if let Some(rt) = &ret {
            if !self.at(&Tok::LBrace) {
                // `|x| -> i64 x + 1`: Rust's error too.
                let at = self.span();
                let e = self.nested(|p| p.expr())?;
                let shown = type_text(rt);
                self.diags.push(
                    Diag::error(at.to(e.span), format!("a closure with a return type needs a block: `-> {shown} {{ ... }}`"))
                        .fix("put the body in a block", vec![(Span { lo: e.span.lo, hi: e.span.lo }, "{ ".into()), (Span { lo: e.span.hi, hi: e.span.hi }, " }".into())]),
                );
                // (Taken as that block, so the rest of the statement is
                // kept: no "unknown name" for the `let` after it, the tools
                // review's NIT 4.)
                let span = e.span;
                Expr { kind: ExprKind::Block(Block { stmts: Vec::new(), tail: Some(Box::new(e)), span }), span }
            } else {
                let b = self.block()?;
                let span = b.span;
                Expr { kind: ExprKind::Block(b), span }
            }
        } else {
            let mut e = self.nested(|p| p.expr())?;
            // `|i| total += i`: an assignment is a statement in Kl; as a
            // closure's body it is taken as a block holding it.
            if let Some(op) = assign_op(self.peek()) {
                self.bump();
                let value = self.nested(|p| p.expr())?;
                let span = e.span.to(value.span);
                let stmt = Stmt::Assign { op, place: e, value, span };
                e = Expr { kind: ExprKind::Block(Block { stmts: vec![stmt], tail: None, span }), span };
            }
            e
        };
        let span = start.to(body.span);
        Ok(Expr { kind: ExprKind::Closure(Box::new(crate::ast::Closure { move_, params, ret, body: Box::new(body), head })), span })
    }

    /// `wait change REG [from OLD] [within T ms|s else BLOCK]` (`wait` and
    /// `change` are next).
    fn wait_change(&mut self) -> PResult<Expr> {
        let start = self.bump().span;
        self.bump();
        let reg = self.postfix()?;
        let from = if matches!(self.peek(), Tok::Ident(w) if w == "from") {
            self.bump();
            // Above comparisons and `&&`/`||`, which apply to the result:
            // `wait change R.f from last == false` compares the new value.
            Some(self.binary(4)?)
        } else {
            None
        };
        let mut end = self.prev_span();
        let within = if matches!(self.peek(), Tok::Ident(w) if w == "within") {
            self.bump();
            let t = self.expr()?;
            let unit = match self.peek() {
                Tok::Ident(u) if u == "ms" || u == "s" => self.ident("a unit")?,
                _ => {
                    self.error_here("`ms` or `s` (the timeout's unit)");
                    return Err(());
                }
            };
            // Without `else`, the wait gives an `Option` (milestone O).
            let els = if self.eat(&Tok::Else) {
                let b = self.block()?;
                end = b.span;
                Some(b)
            } else {
                end = unit.span;
                None
            };
            Some((t, unit, els))
        } else {
            if self.at(&Tok::Else) {
                self.diags.push(
                    crate::diag::Diag::error(self.span(), "`else` after a `wait change` needs a timeout before it")
                        .note(None, "write `wait change REG within N ms else { ... }`; without `within` the wait has no end"),
                );
                return Err(());
            }
            None
        };
        let span = start.to(end);
        Ok(Expr { kind: ExprKind::WaitChange(Box::new(WaitChange { reg, from, within })), span })
    }

    fn struct_lit(&mut self, name: Ident) -> PResult<Expr> {
        self.expect(&Tok::LBrace, "`{`")?;
        let mut fields = Vec::new();
        while !self.at(&Tok::RBrace) {
            let f = self.ident("a field name")?;
            self.expect(&Tok::Colon, "`:`")?;
            let v = self.with_no_struct(false, |p| p.expr())?;
            fields.push((f, v));
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        let end = self.expect(&Tok::RBrace, "`}` or `,`")?;
        let span = name.span.to(end);
        Ok(Expr { kind: ExprKind::StructLit { name, fields }, span })
    }

    /// After `[`: `[a, b, c]` or `[value; N]`.
    fn array_lit(&mut self, start: Span) -> PResult<Expr> {
        if self.at(&Tok::RBracket) {
            let end = self.bump().span;
            return Ok(Expr { kind: ExprKind::ArrayLit(Vec::new()), span: start.to(end) });
        }
        let first = self.expr()?;
        if self.eat(&Tok::Semi) {
            let n = self.length()?;
            let end = self.expect(&Tok::RBracket, "`]`")?;
            return Ok(Expr { kind: ExprKind::ArrayRepeat(Box::new(first), Box::new(n)), span: start.to(end) });
        }
        let mut elems = vec![first];
        if self.eat(&Tok::Comma) {
            elems.extend(self.comma_list(&Tok::RBracket)?);
        }
        let end = self.expect(&Tok::RBracket, "`]` or `,`")?;
        Ok(Expr { kind: ExprKind::ArrayLit(elems), span: start.to(end) })
    }

    /// A label after `break` or `continue`, if there is one.
    fn opt_label(&mut self) -> Option<Ident> {
        match self.peek().clone() {
            Tok::Label(name) => Some(Ident { name, span: self.bump().span }),
            _ => None,
        }
    }

    /// Can the next token start an expression (the value of a `break`)?
    fn starts_expr(&self) -> bool {
        match self.peek() {
            Tok::Int(_)
            | Tok::Float(_)
            | Tok::Char(_)
            | Tok::Str(_)
            | Tok::Ident(_)
            | Tok::Label(_)
            | Tok::True
            | Tok::False
            | Tok::Null
            | Tok::LParen
            | Tok::LBracket
            | Tok::Minus
            | Tok::Bang
            | Tok::Amp
            | Tok::Star
            | Tok::Box
            | Tok::If
            | Tok::Match
            | Tok::Loop
            | Tok::While
            | Tok::For
            | Tok::Return
            | Tok::Break
            | Tok::Continue => true,
            // In a condition `{` starts the body.
            Tok::LBrace => !self.no_struct,
            _ => false,
        }
    }

    /// Does a block-like expression start here: `if`, `while`, `loop`,
    /// `for`, `match`, `{`, `critical {`, or a label (`'outer: loop`)?
    fn at_block_like(&self) -> bool {
        match self.peek() {
            Tok::If | Tok::While | Tok::Loop | Tok::For | Tok::LBrace | Tok::Match | Tok::Unsafe => true,
            Tok::Label(_) => *self.peek_at(1) == Tok::Colon,
            // In a condition `critical {` is a variable and the body (as
            // `x {` isn't a struct literal there).
            Tok::Ident(k) => k == "critical" && *self.peek_at(1) == Tok::LBrace && !self.no_struct,
            _ => false,
        }
    }

    /// `if`, `while`, `loop`, `for`, `match`, `critical` or a `{ }` block;
    /// a loop may have a label (`'outer: for ...`).
    fn block_like(&mut self) -> PResult<Expr> {
        let start = self.span();
        let label = match self.peek().clone() {
            Tok::Label(name) => {
                let span = self.bump().span;
                self.expect(&Tok::Colon, "`:` after the label")?;
                if !matches!(self.peek(), Tok::Loop | Tok::While | Tok::For | Tok::LBrace) {
                    self.diags.push(
                        crate::diag::Diag::error(span, format!("the label `'{name}` must be on a loop or a block"))
                            .note(None, "a label goes before `loop`, `while`, `for` or `{`: `'outer: for i in 0..n { ... }`, `'found: { ... break 'found x; ... }`"),
                    );
                    return Err(());
                }
                Some(Ident { name, span })
            }
            _ => None,
        };
        let kind = match self.peek() {
            Tok::If => return self.if_expr(),
            Tok::While => {
                self.bump();
                // `while let PATTERN = e { ... }`.
                if self.eat(&Tok::Let) {
                    let p = self.or_pattern()?;
                    self.expect(&Tok::Eq, "`=` and the value to match")?;
                    let x = self.cond_expr()?;
                    let body = self.block()?;
                    ExprKind::WhileLet(label, Box::new(p), Box::new(x), body)
                } else {
                    let cond = self.cond_expr()?;
                    let body = self.block()?;
                    ExprKind::While(label, Box::new(cond), body)
                }
            }
            Tok::Loop => {
                self.bump();
                ExprKind::Loop(label, self.block()?)
            }
            Tok::For => {
                self.bump();
                // A name, or (milestone Q) a pattern: `for (a, b) in pairs`.
                let var = self.pattern()?;
                self.expect(&Tok::In, "`in`")?;
                // `lo..hi` is a range expression (milestone Q2), taken
                // apart here as before.
                let first = self.cond_expr()?;
                let iter = range_chain(first);
                let body = self.block()?;
                ExprKind::For(label, var, iter, body)
            }
            Tok::LBrace if label.is_some() => ExprKind::LabeledBlock(label.unwrap(), self.block()?),
            Tok::LBrace => ExprKind::Block(self.block()?),
            Tok::Match => return self.match_expr(),
            Tok::Ident(k) if k == "critical" => {
                self.bump();
                ExprKind::Critical(self.block()?)
            }
            Tok::Unsafe => {
                self.bump();
                ExprKind::Unsafe(self.block()?)
            }
            _ => {
                self.error_here("a block");
                return Err(());
            }
        };
        Ok(Expr { kind, span: start.to(self.prev_span()) })
    }

    fn if_expr(&mut self) -> PResult<Expr> {
        let start = self.expect(&Tok::If, "`if`")?;
        // `if let PATTERN = e { ... }`.
        let pat = if self.eat(&Tok::Let) {
            let p = self.or_pattern()?;
            self.expect(&Tok::Eq, "`=` and the value to match")?;
            Some(p)
        } else {
            None
        };
        let cond = self.cond_expr()?;
        let then = self.block()?;
        let els = if self.eat(&Tok::Else) {
            if self.at(&Tok::If) {
                Some(Box::new(self.nested(|p| p.if_expr())?))
            } else {
                let b = self.block()?;
                let span = b.span;
                Some(Box::new(Expr { kind: ExprKind::Block(b), span }))
            }
        } else {
            None
        };
        let kind = match pat {
            Some(p) => ExprKind::IfLet(Box::new(p), Box::new(cond), then, els),
            None => ExprKind::If(Box::new(cond), then, els),
        };
        Ok(Expr { kind, span: start.to(self.prev_span()) })
    }
}

impl Parser<'_> {
    // ---- match ---------------------------------------------------------

    fn match_expr(&mut self) -> PResult<Expr> {
        let start = self.expect(&Tok::Match, "`match`")?;
        let scrutinee = self.cond_expr()?;
        self.expect(&Tok::LBrace, "`{` and the match arms")?;
        let (arms, broken) = self.with_no_struct(false, |p| p.match_arms())?;
        let end = self.expect(&Tok::RBrace, "`}`")?;
        Ok(Expr { kind: ExprKind::Match(Box::new(scrutinee), arms, broken), span: start.to(end) })
    }

    /// The arms up to the closing `}`. After an error in an arm, parsing
    /// resumes at the next arm.
    fn match_arms(&mut self) -> PResult<(Vec<Arm>, bool)> {
        let mut arms = Vec::new();
        let mut broken = false;
        while !self.at(&Tok::RBrace) {
            if self.at(&Tok::Eof) {
                return Err(());
            }
            match self.match_arm() {
                Ok(arm) => arms.push(arm),
                Err(()) => {
                    broken = true;
                    self.sync_arm();
                }
            }
        }
        Ok((arms, broken))
    }

    /// Skip to the start of the next arm: past a `,` or up to the `}` that
    /// closes the match, outside any brackets.
    fn sync_arm(&mut self) {
        let mut depth = 0i32;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Comma if depth == 0 => {
                    self.bump();
                    return;
                }
                Tok::RBrace if depth == 0 => return,
                Tok::LBrace | Tok::LParen | Tok::LBracket => depth += 1,
                Tok::RBrace | Tok::RParen | Tok::RBracket => depth -= 1,
                _ => {}
            }
            self.bump();
        }
    }

    /// One arm, with the `,` after it.
    fn match_arm(&mut self) -> PResult<Arm> {
        let mut pats = vec![self.pattern()?];
        while self.eat(&Tok::Pipe) {
            pats.push(self.pattern()?);
        }
        let guard = if self.eat(&Tok::If) { Some(self.expr()?) } else { None };
        self.expect(&Tok::FatArrow, "`=>`")?;
        let block_like = self.at_block_like();
        // A block-like body ends the arm (as in Rust), so a following
        // `-1 =>` is the next arm, not a subtraction. A bare `match` as the
        // body is one level deeper, as `expr` is (KF2: `1 => match c { 1 =>
        // match ...` had no depth limit, and 12,000 of them overflowed klc's
        // stack); the other block-like bodies have their block's level.
        let mut body = if !block_like {
            self.expr()?
        } else if self.at(&Tok::Match) {
            self.nested(|p| p.block_like())?
        } else {
            self.block_like()?
        };
        // An assignment is a statement in Kl; as an arm body
        // (`A => n += 1,`) it is taken as a block holding it.
        if let Some(op) = assign_op(self.peek()).filter(|_| !block_like) {
            self.bump();
            let value = self.expr()?;
            let span = body.span.to(value.span);
            let stmt = Stmt::Assign { op, place: body, value, span };
            body = Expr { kind: ExprKind::Block(Block { stmts: vec![stmt], tail: None, span }), span };
        }
        let arm = Arm { pats, guard, body };
        // A comma separates arms; after a block it is optional.
        if !self.eat(&Tok::Comma) && !self.at(&Tok::RBrace) && !block_like {
            self.error_here("`,` or `}` after the match arm");
            return Err(());
        }
        Ok(arm)
    }

    /// A pattern without `|` at its top: one of `pattern_atom`'s, or
    /// (milestone Q2) a range `a..=b`, `a..b`, `a..`, `..=b`, `..b`, or the
    /// `..` of a tuple or variant pattern (`PatKind::Rest`; the checker
    /// refuses it elsewhere). One level deeper (`nested`, KF1): patterns
    /// had no depth limit, and one ~33,000 deep overflowed klc's stack
    /// (OPEN_ITEMS §1h item 21).
    fn pattern(&mut self) -> PResult<Pattern> {
        self.nested(|p| p.pattern_in())
    }

    fn pattern_in(&mut self) -> PResult<Pattern> {
        let start = self.span();
        if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
            let inclusive = self.peek() == &Tok::DotDotEq;
            if !inclusive && !self.at_range_bound(1) {
                self.mark(Role::Rest);
                self.bump();
                return Ok(Pattern { kind: PatKind::Rest, span: start });
            }
            self.mark(Role::RangeTo);
            self.bump();
            let hi = self.pattern_atom()?;
            let span = start.to(hi.span);
            return Ok(Pattern { kind: PatKind::Range { lo: None, hi: Some(Box::new(hi)), inclusive }, span });
        }
        let paren_lo = self.at(&Tok::LParen);
        let lo = self.pattern_atom()?;
        // A name too (`n..=9`), for the checker's error on the bound
        // (the review of Q2, N3).
        let bound = matches!(&lo.kind, PatKind::Int(_) | PatKind::Str(_) | PatKind::Bool(_) | PatKind::Variant { fields: None, .. } | PatKind::Bind(_));
        if !bound || !matches!(self.peek(), Tok::DotDot | Tok::DotDotEq | Tok::DotDotDot) {
            return Ok(lo);
        }
        if paren_lo {
            self.paren_bound(&lo);
        }
        // `a...b`, the old spelling (Rust 2021's E0783).
        if self.at(&Tok::DotDotDot) {
            let op = self.span();
            self.diags.push(
                crate::diag::Diag::error(op, "`...` range patterns are written `..=`")
                    .note(None, "`a...b` was Rust's old spelling of the inclusive range `a..=b`")
                    .fix("write `..=`", vec![(op, "..=".to_string())]),
            );
            self.bump();
            let hi = self.pattern_atom()?;
            let span = start.to(hi.span);
            return Ok(Pattern { kind: PatKind::Range { lo: Some(Box::new(lo)), hi: Some(Box::new(hi)), inclusive: true }, span });
        }
        let inclusive = self.peek() == &Tok::DotDotEq;
        if !self.at_range_bound(1) && *self.peek_at(1) != Tok::LParen {
            let op = self.span();
            if inclusive {
                // Reported; checked as `a..`.
                self.diags.push(
                    crate::diag::Diag::error(op, "inclusive range with no end")
                        .help("a range up to the type's largest value is written `a..`")
                        .fix("write `..`", vec![(op, "..".to_string())]),
                );
            }
            self.mark(Role::RangeFrom);
            self.bump();
            let span = start.to(op);
            return Ok(Pattern { kind: PatKind::Range { lo: Some(Box::new(lo)), hi: None, inclusive: false }, span });
        }
        self.bump();
        let paren_hi = self.at(&Tok::LParen);
        let hi = self.pattern_atom()?;
        if paren_hi {
            self.paren_bound(&hi);
        }
        let span = start.to(hi.span);
        Ok(Pattern { kind: PatKind::Range { lo: Some(Box::new(lo)), hi: Some(Box::new(hi)), inclusive }, span })
    }

    /// A range pattern's bound in parentheses, `0..=(9)`: an error, as
    /// Rust's, with a fix removing them (the review of Q2, N3).
    fn paren_bound(&mut self, b: &Pattern) {
        let (lo, hi) = (b.span.lo, b.span.hi);
        self.diags.push(
            crate::diag::Diag::error(b.span, "a range pattern's bound can't be in parentheses")
                .fix("remove the parentheses", vec![(Span { lo, hi: lo + 1 }, String::new()), (Span { lo: hi - 1, hi }, String::new())]),
        );
    }

    /// Does a range pattern's bound start `k` tokens ahead (a literal,
    /// maybe negative, or `T.MIN`)?
    fn at_range_bound(&self, k: usize) -> bool {
        matches!(self.peek_at(k), Tok::Int(_) | Tok::Char(_) | Tok::Minus | Tok::Float(_) | Tok::Ident(_) | Tok::Str(_) | Tok::True | Tok::False)
    }

    fn pattern_atom(&mut self) -> PResult<Pattern> {
        let start = self.span();
        let kind = match self.peek().clone() {
            Tok::Ident(n) if n == "_" => {
                self.bump();
                PatKind::Wild
            }
            // `name @ p` (milestone Q2).
            Tok::Ident(_) if *self.peek_at(1) == Tok::At => {
                let name = self.ident("a name")?;
                self.bump();
                let p = self.pattern()?;
                PatKind::At(name, Box::new(p))
            }
            // `Some(x)`, `None`, `Ok(v)`, `Err(e)`: a built-in enum's
            // variant, bare.
            Tok::Ident(n) if is_builtin_variant(&n) => {
                let variant = self.ident("a variant name")?;
                let fields = self.variant_fields()?;
                PatKind::Builtin { variant, fields }
            }
            // `Point { x, y }` (milestone Q).
            Tok::Ident(_) if *self.peek_at(1) == Tok::LBrace => {
                let name = self.ident("a struct name")?;
                self.struct_pattern(name)?
            }
            // `module.Point { x, y }`.
            Tok::Ident(_) if *self.peek_at(1) == Tok::Dot && matches!(self.peek_at(2), Tok::Ident(_)) && *self.peek_at(3) == Tok::LBrace => {
                let m = self.ident("a module name")?;
                self.bump();
                let t = self.ident("a struct name")?;
                self.struct_pattern(Ident { name: format!("{}.{}", m.name, t.name), span: m.span.to(t.span) })?
            }
            // `Tree.<i64>.Leaf` (milestone U): a pattern's types come from
            // the value matched.
            Tok::Ident(_) if *self.peek_at(1) == Tok::Dot && *self.peek_at(2) == Tok::Lt => {
                let at = self.toks[self.pos + 1].span;
                self.diags.push(
                    crate::diag::Diag::error(at.to(self.toks[self.pos + 2].span), "a pattern takes no type arguments: its type is the matched value's")
                        .help("write the variant without them: `Tree.Leaf`"),
                );
                return Err(());
            }
            Tok::Ident(_) if *self.peek_at(1) == Tok::Dot => {
                let mut enum_name = self.ident("an enum name")?;
                self.bump();
                let mut variant = self.ident("a variant name")?;
                // `module.Enum.Variant`: another module's enum.
                if self.at(&Tok::Dot) && matches!(self.peek_at(1), Tok::Ident(_)) {
                    self.bump();
                    let v = self.ident("a variant name")?;
                    enum_name = Ident { name: format!("{}.{}", enum_name.name, variant.name), span: enum_name.span.to(variant.span) };
                    variant = v;
                }
                let fields = self.variant_fields()?;
                PatKind::Variant { enum_name, variant, fields }
            }
            Tok::Ident(_) => PatKind::Bind(self.ident("a pattern")?),
            Tok::Int(v) => {
                self.bump();
                PatKind::Int(v as i128)
            }
            // A float literal can't be a pattern (milestone N), as Rust is
            // making it an error: `==` on floats isn't an equivalence (NaN,
            // -0.0). Reported; the arm counts as one that failed to parse.
            Tok::Float(_) | Tok::Minus if matches!(self.peek(), Tok::Float(_)) || matches!(self.peek_at(1), Tok::Float(_)) => {
                let lo = self.span();
                if self.at(&Tok::Minus) {
                    self.mark(Role::Unary);
                    self.bump();
                }
                let hi = self.bump().span;
                self.diags.push(
                    crate::diag::Diag::error(lo.to(hi), "a float literal can't be a pattern")
                        .note(None, "f64's `==` isn't an equivalence (NaN isn't equal to itself, and -0.0 equals 0.0), so match doesn't compare floats")
                        .help("compare in a guard (`x if x == 1.5 =>`) or with `if`"),
                );
                return Err(());
            }
            Tok::Minus if matches!(self.peek_at(1), Tok::Int(_)) => {
                self.mark(Role::Unary);
                self.bump();
                let Tok::Int(v) = self.bump().tok else { unreachable!() };
                PatKind::Int(-(v as i128))
            }
            Tok::Char(c) => {
                self.bump();
                PatKind::Int(c as i128)
            }
            Tok::Str(b) => {
                self.bump();
                PatKind::Str(b)
            }
            Tok::True | Tok::False => PatKind::Bool(self.bump().tok == Tok::True),
            // `()` (milestone S).
            Tok::LParen if *self.peek_at(1) == Tok::RParen => {
                self.bump();
                self.bump();
                PatKind::Unit
            }
            // `(a, b)`, `(a,)` (milestone Q); `(p)` is p.
            Tok::LParen => {
                self.bump();
                let mut ps = vec![self.or_pattern()?];
                let mut comma = false;
                while self.eat(&Tok::Comma) {
                    comma = true;
                    if self.at(&Tok::RParen) {
                        break;
                    }
                    ps.push(self.or_pattern()?);
                }
                let end = self.expect(&Tok::RParen, "`)` or `,`")?;
                // `(..)` is a tuple of any length (milestone Q2).
                if !comma && !matches!(ps[0].kind, PatKind::Rest) {
                    let mut p = ps.pop().unwrap();
                    p.span = start.to(end);
                    return Ok(p);
                }
                PatKind::Tuple(ps)
            }
            _ => {
                self.error_here("a pattern (`Enum.Variant`, `Some(x)`, `None`, `Ok(v)`, `Err(e)`, `(a, b)`, `Point { x, y }`, a literal, a range, a name or `_`)");
                return Err(());
            }
        };
        Ok(Pattern { kind, span: start.to(self.prev_span()) })
    }

    /// A pattern with `|` alternatives (milestone Q: inside another
    /// pattern, `Err(E.A | E.B)`, and in `if let`, `while let` and `let`):
    /// one `PatKind::Or`, or the pattern itself. A `match` arm's
    /// alternatives at the top are the arm's own (`Arm::pats`).
    fn or_pattern(&mut self) -> PResult<Pattern> {
        let first = self.pattern()?;
        if !self.at(&Tok::Pipe) {
            return Ok(first);
        }
        let start = first.span;
        let mut alts = vec![first];
        while self.eat(&Tok::Pipe) {
            alts.push(self.pattern()?);
        }
        let span = start.to(self.prev_span());
        Ok(Pattern { kind: PatKind::Or(alts), span })
    }

    /// A struct pattern's fields after its name: `{ a, b: p, .. }`.
    fn struct_pattern(&mut self, name: Ident) -> PResult<PatKind> {
        self.expect(&Tok::LBrace, "`{`")?;
        let mut fields = Vec::new();
        let mut rest = false;
        while !self.at(&Tok::RBrace) {
            if self.eat(&Tok::DotDot) {
                rest = true;
                break;
            }
            let f = self.ident("a field name")?;
            let p = if self.eat(&Tok::Colon) {
                self.or_pattern()?
            } else {
                Pattern { kind: PatKind::Bind(f.clone()), span: f.span }
            };
            fields.push((f, p));
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RBrace, "`}`, `,` or `..`")?;
        Ok(PatKind::Struct { name, fields, rest })
    }

    /// A variant pattern's values after its name, `(a, _, Some(c))`, if any.
    fn variant_fields(&mut self) -> PResult<Option<Vec<Pattern>>> {
        if !self.eat(&Tok::LParen) {
            return Ok(None);
        }
        let mut fs = Vec::new();
        while !self.at(&Tok::RParen) {
            fs.push(self.or_pattern()?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)` or `,`")?;
        Ok(Some(fs))
    }
}

/// A `for` loop's sequence: a range `lo..hi`, or in parentheses with
/// adapters, `(lo..hi).rev().step_by(k)` (milestone Q), or anything else
/// (an array, slice, str or range value, or an error the checker
/// reports).
fn range_chain(e: Expr) -> ForIter {
    let mut ops = Vec::new();
    let mut cur = &e;
    loop {
        match &cur.kind {
            ExprKind::Range(lo, hi, inclusive) => {
                ops.reverse();
                return ForIter::Range(lo.clone(), hi.clone(), *inclusive, ops);
            }
            ExprKind::Call(f, args) => match &f.kind {
                ExprKind::Field(base, m) if m.name == "rev" && args.is_empty() => {
                    ops.push(RangeOp::Rev(m.span));
                    cur = base;
                }
                ExprKind::Field(base, m) if m.name == "step_by" && args.len() == 1 => {
                    ops.push(RangeOp::StepBy(Box::new(args[0].clone()), Span { lo: m.span.lo, hi: cur.span.hi }));
                    cur = base;
                }
                _ => return ForIter::Each(Box::new(e)),
            },
            _ => return ForIter::Each(Box::new(e)),
        }
    }
}

/// `Some`, `None`, `Ok` or `Err`: the bare variants of the built-in
/// generic enums (milestone O).
/// A built-in type without type parameters (milestone U): after `as`,
/// such a name followed by `<` is a comparison (`n as i8 < 0`).
/// Two written types alike (`self: Self` in an `impl` for a built-in type
/// written by its name, milestone W).
fn same_type_expr(a: &TypeExpr, b: &TypeExpr) -> bool {
    format!("{:?}", strip_spans(a)) == format!("{:?}", strip_spans(b))
}

fn strip_spans(t: &TypeExpr) -> String {
    match &t.kind {
        TypeExprKind::Name(n) => n.clone(),
        TypeExprKind::Generic(n, args) => format!("{}<{}>", n.name, args.iter().map(strip_spans).collect::<Vec<_>>().join(",")),
        TypeExprKind::Slice(e, k) => format!("[]{k:?} {}", strip_spans(e)),
        TypeExprKind::Ptr(e, k) => format!("*{k:?} {}", strip_spans(e)),
        TypeExprKind::Box(e) => format!("box {}", strip_spans(e)),
        TypeExprKind::Dyn(e) => format!("[dyn]{}", strip_spans(e)),
        TypeExprKind::Tuple(es) => format!("({})", es.iter().map(strip_spans).collect::<Vec<_>>().join(",")),
        TypeExprKind::Object(b) => format!("dyn {}", bound_text(b)),
        other => format!("{other:?}"),
    }
}

/// A type as Kl writes it (milestone I: the fixes that move a written
/// type).
pub fn type_text(t: &TypeExpr) -> String {
    let kw = |k: &ViewKw| match k {
        ViewKw::Plain => "",
        ViewKw::Const => "const ",
        ViewKw::Raw => "raw ",
    };
    // Its lifetimes (milestone LT1): `'a ` after a sigil, first among
    // arguments.
    let lt = |sep: &str| t.lts.iter().map(|l| format!("'{}{sep}", l.name)).collect::<String>();
    let lts: Vec<String> = t.lts.iter().map(|l| format!("'{}", l.name)).collect();
    match &t.kind {
        TypeExprKind::Name(n) if !lts.is_empty() => format!("{n}<{}>", lts.join(", ")),
        TypeExprKind::Name(n) => n.clone(),
        TypeExprKind::Generic(n, args) => format!("{}<{}>", n.name, lts.iter().cloned().chain(args.iter().map(type_text)).collect::<Vec<_>>().join(", ")),
        TypeExprKind::Slice(e, k) => format!("[]{}{}{}", lt(" "), kw(k), type_text(e)),
        TypeExprKind::Ptr(e, k) => format!("*{}{}{}", lt(" "), kw(k), type_text(e)),
        TypeExprKind::Box(e) => format!("box {}", type_text(e)),
        TypeExprKind::Dyn(e) => format!("[dyn]{}", type_text(e)),
        TypeExprKind::Array(_, e) => format!("[_]{}", type_text(e)),
        TypeExprKind::Tuple(es) if es.len() == 1 => format!("({},)", type_text(&es[0])),
        TypeExprKind::Tuple(es) => format!("({})", es.iter().map(type_text).collect::<Vec<_>>().join(", ")),
        TypeExprKind::Fn(ps, r) => {
            let ps = ps.iter().map(type_text).collect::<Vec<_>>().join(", ");
            match r {
                Some(r) => format!("fn({ps}) -> {}", type_text(r)),
                None => format!("fn({ps})"),
            }
        }
        TypeExprKind::Unit => "()".into(),
        TypeExprKind::Never => "!".into(),
        TypeExprKind::Qualified(t, b, names) => {
            let ns: Vec<&str> = names.iter().map(|n| n.name.as_str()).collect();
            format!("<{} as {}>.{}", type_text(t), bound_text(b), ns.join("."))
        }
        TypeExprKind::Object(b) if !lts.is_empty() => format!("dyn {} + {}", bound_text(b), lts.join(" + ")),
        TypeExprKind::Object(b) => format!("dyn {}", bound_text(b)),
    }
}

/// A bound as Kl writes it (milestone I).
pub fn bound_text(b: &BoundRef) -> String {
    // Rust's sugar for the `Fn` traits (milestone J): `Fn(i64) -> bool`.
    if b.paren.is_some() {
        let ps = match b.args.first().map(|a| &a.kind) {
            Some(TypeExprKind::Tuple(ts)) => ts.iter().map(type_text).collect::<Vec<_>>().join(", "),
            Some(TypeExprKind::Unit) | None => String::new(),
            Some(_) => b.args.iter().map(type_text).collect::<Vec<_>>().join(", "),
        };
        let ret = match b.bindings.first() {
            Some((_, t)) if !matches!(t.kind, TypeExprKind::Unit) => format!(" -> {}", type_text(t)),
            _ => String::new(),
        };
        return format!("{}({ps}){ret}", b.name.name);
    }
    let mut parts: Vec<String> = b.args.iter().map(type_text).collect();
    parts.extend(b.bindings.iter().map(|(n, t)| format!("{} = {}", n.name, type_text(t))));
    if parts.is_empty() { b.name.name.clone() } else { format!("{}<{}>", b.name.name, parts.join(", ")) }
}

/// `?Sized` or a lifetime as a bound (milestone W).
fn no_sized_or_lifetime(at: Span, lifetime: bool) -> crate::diag::Diag {
    if lifetime {
        return crate::diag::Diag::error(at, "a trait or an associated type takes no lifetime bound: a bound is a trait").note(None, "Kl's traits have no lifetimes (plan §38, LD18)");
    }
    crate::diag::Diag::error(at, "Kl has no `?Sized` bound: a bound is a trait")
        .note(None, "every Kl type has a size")
}

fn plain_builtin_type(n: &str) -> bool {
    matches!(n, "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "bool" | "f64" | "str" | "String")
}

fn is_builtin_variant(n: &str) -> bool {
    crate::types::BUILTIN_VARIANTS.iter().any(|(v, _, _)| *v == n)
}

/// The operator of an assignment token: `=` is `Some(None)`.
fn assign_op(t: &Tok) -> Option<Option<BinOp>> {
    Some(match t {
        Tok::Eq => None,
        Tok::PlusEq => Some(BinOp::Add),
        Tok::MinusEq => Some(BinOp::Sub),
        Tok::StarEq => Some(BinOp::Mul),
        Tok::SlashEq => Some(BinOp::Div),
        Tok::PercentEq => Some(BinOp::Rem),
        Tok::AmpEq => Some(BinOp::And),
        Tok::PipeEq => Some(BinOp::Or),
        Tok::CaretEq => Some(BinOp::Xor),
        Tok::ShlEq => Some(BinOp::Shl),
        Tok::ShrEq => Some(BinOp::Shr),
        _ => return None,
    })
}

enum StmtOrTail {
    Stmt(Stmt),
    Tail(Expr),
    Empty,
}

/// Binary operator and precedence of a token (higher binds tighter).
fn binop_of(t: &Tok) -> Option<(BinOp, u8)> {
    Some(match t {
        Tok::OrOr => (BinOp::LogOr, 1),
        Tok::AndAnd => (BinOp::LogAnd, 2),
        Tok::EqEq => (BinOp::Eq, 3),
        Tok::Ne => (BinOp::Ne, 3),
        Tok::Lt => (BinOp::Lt, 3),
        Tok::Le => (BinOp::Le, 3),
        Tok::Gt => (BinOp::Gt, 3),
        Tok::Ge => (BinOp::Ge, 3),
        Tok::Pipe => (BinOp::Or, 4),
        Tok::Caret => (BinOp::Xor, 5),
        Tok::Amp => (BinOp::And, 6),
        Tok::Shl => (BinOp::Shl, 7),
        Tok::Shr => (BinOp::Shr, 7),
        Tok::Plus => (BinOp::Add, 8),
        Tok::Minus => (BinOp::Sub, 8),
        Tok::Star => (BinOp::Mul, 9),
        Tok::Slash => (BinOp::Div, 9),
        Tok::Percent => (BinOp::Rem, 9),
        _ => return None,
    })
}

#[cfg(test)]
mod closure_tests {
    use super::*;

    fn scan(src: &str) -> Option<String> {
        let mut d = Diags::default();
        let toks = crate::lexer::lex(src, 0, &mut d);
        move_scan(&toks).map(|s| src[s.lo as usize..s.hi as usize].to_string() + &format!("@{}", s.lo))
    }

    /// The `move` scan (plan §30.3): every case of the proof.
    #[test]
    fn move_scan_cases() {
        // Every `move` before `|` or `||`: closures allowed.
        assert_eq!(scan("fn main() { let f = move |x| x; let g = move || 1; }"), None);
        // Left out: after `.`, after `fn`, before `(`.
        assert_eq!(scan("fn move(r: *R, dx: i64) {} fn main() { move(r, 1); r.move(2); E.move; let f = move |x| x; }"), None);
        assert_eq!(scan("impl R { fn move(var self) {} }"), None);
        // `m.move | x` (a module's value): after `.`, and never where an
        // operand starts, so main's parse.
        assert_eq!(scan("fn main() { print(m.move | x); }"), None);
        // A value named `move`, in each form that declares or brings one.
        for (src, at) in [
            ("fn main() { let move = 3; }", 16),
            ("fn main() { var move = 3; }", 16),
            ("let move: i64 = 3;", 4),
            ("fn f(move: i64) {}", 5),
            ("fn main() { match x { Some(move) => {} } }", 27),
            ("fn main() { let (move, y) = t; }", 17),
            ("fn main() { let S { move } = s; }", 20),
            ("fn main() { for move in 0..3 {} }", 16),
            ("fn main() { match x { move @ 1 => {} } }", 22),
            ("fn main() { match x { move => {} } }", 22),
            ("use m.{move};", 7),
            ("extern let move: i64;", 11),
        ] {
            assert_eq!(scan(src), Some(format!("move@{at}")), "{src}");
        }
    }

    fn parses(src: &str) -> (Module, usize) {
        let mut d = Diags::default();
        let toks = crate::lexer::lex(src, 0, &mut d);
        let m = parse(toks, &mut d);
        (m, d.list.iter().filter(|x| !x.warning).count())
    }

    /// `break` and `continue` keep main's parse: `|` and `||` after them
    /// are binary (plan §30.3, JD33); `return ||` returns a closure.
    #[test]
    fn break_continue_return() {
        let body = |m: &Module| match &m.items[0] {
            Item::Fn(f) => f.body.clone(),
            _ => unreachable!(),
        };
        let (m, errs) = parses("fn f() { loop { break | 3; } }");
        assert_eq!(errs, 0);
        let b = body(&m);
        let ExprKind::Loop(_, lb) = &b.tail.as_ref().map(|t| t.kind.clone()).unwrap_or_else(|| match &b.stmts[0] { Stmt::Expr { expr, .. } => expr.kind.clone(), _ => unreachable!() }) else { panic!() };
        assert!(matches!(&lb.stmts[0], Stmt::Expr { expr: Expr { kind: ExprKind::Binary(BinOp::Or, l, _), .. }, .. } if matches!(l.kind, ExprKind::Break(None, None))));
        let (_, errs) = parses("fn f() { loop { break 'a || true; } while true { continue || false; } }");
        assert_eq!(errs, 0);
        let (m, errs) = parses("fn f() { return || true; }");
        assert_eq!(errs, 0);
        let b = body(&m);
        assert!(matches!(&b.stmts[0], Stmt::Expr { expr: Expr { kind: ExprKind::Return(Some(x)), .. }, .. } if matches!(x.kind, ExprKind::Closure(_))));
        // `break (|x| x)`: a closure value, parenthesized.
        let (_, errs) = parses("fn f() { loop { break (|x| x); } }");
        assert_eq!(errs, 0);
    }

    /// The closure's body is the loosest expression; an assignment is a
    /// block holding it; `a || |x| x` is a closure operand.
    #[test]
    fn closure_shapes() {
        let (m, errs) = parses("fn f() { let g = |x| x + 1 == y; let h = |i| total += i; let k = a || |x| x; let n = move |(a, b), _: i64| -> i64 { a }; }");
        assert_eq!(errs, 0);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        let init = |i: usize| match &f.body.stmts[i] {
            Stmt::Let { init, .. } => init.clone(),
            _ => panic!(),
        };
        let ExprKind::Closure(c) = init(0).kind else { panic!() };
        assert!(matches!(c.body.kind, ExprKind::Binary(BinOp::Eq, _, _)));
        let ExprKind::Closure(c) = init(1).kind else { panic!() };
        assert!(matches!(&c.body.kind, ExprKind::Block(b) if matches!(b.stmts[0], Stmt::Assign { .. })));
        assert!(matches!(init(2).kind, ExprKind::Binary(BinOp::LogOr, _, r) if matches!(r.kind, ExprKind::Closure(_))));
        let ExprKind::Closure(c) = init(3).kind else { panic!() };
        assert!(c.move_.is_some() && c.params.len() == 2 && c.ret.is_some());
        // `-> T` needs a block, with a fix.
        let (_, errs) = parses("fn f() { let g = |x| -> i64 x + 1; }");
        assert_eq!(errs, 1);
        // `move |` in a file naming a value `move`: main's parse, recorded.
        let (m, errs) = parses("fn f() { let move = 1; let x = 2; let y = move | x; }");
        assert_eq!(errs, 0);
        assert_eq!(m.move_names.len(), 1);
    }
}

#[cfg(test)]
mod dyn_tests {
    use super::*;

    fn parses(src: &str) -> (Module, usize) {
        let mut d = Diags::default();
        let toks = crate::lexer::lex(src, 0, &mut d);
        let m = parse(toks, &mut d);
        (m, d.list.iter().filter(|x| !x.warning).count())
    }

    fn fn_ret(m: &Module) -> TypeExpr {
        let Item::Fn(f) = &m.items[m.items.len() - 1] else { panic!() };
        f.ret.clone().unwrap()
    }

    fn let_init(m: &Module, i: usize) -> Expr {
        let Item::Fn(f) = &m.items[m.items.len() - 1] else { panic!() };
        match &f.body.stmts[i] {
            Stmt::Let { init, .. } => init.clone(),
            _ => panic!(),
        }
    }

    /// `dyn` + a name starts a trait object in a type (plan §36.3.4); `dyn
    /// where` is a type named `dyn`; elsewhere `dyn` is a name.
    #[test]
    fn dyn_in_types() {
        let (m, errs) = parses("fn f() -> box dyn Shape {}");
        assert_eq!(errs, 0);
        let TypeExprKind::Box(t) = fn_ret(&m).kind else { panic!() };
        assert!(matches!(&t.kind, TypeExprKind::Object(b) if b.name.name == "Shape"));
        // A module's trait, generic arguments and bindings, J's sugar.
        for (src, text) in [
            ("fn f() -> *dyn shapes.Shape {}", "*dyn shapes.Shape"),
            ("fn f() -> *const dyn Sink<i64> {}", "*const dyn Sink<i64>"),
            ("fn f() -> box dyn Iterator<Item = i64> {}", "box dyn Iterator<Item = i64>"),
            ("fn f() -> box dyn Fn(i64) -> bool {}", "box dyn Fn(i64) -> bool"),
            // `->` binds to the innermost `Fn`.
            ("fn f() -> box dyn Fn() -> box dyn Fn() -> i64 {}", "box dyn Fn() -> box dyn Fn() -> i64"),
            ("fn f() -> fn(box dyn Fn() -> i64) -> i64 {}", "fn(box dyn Fn() -> i64) -> i64"),
        ] {
            let (m, errs) = parses(src);
            assert_eq!(errs, 0, "{src}");
            assert_eq!(type_text(&fn_ret(&m)), text);
        }
        let (m, errs) = parses("fn f() -> box dyn Fn() -> box dyn Fn() -> i64 {}");
        assert_eq!(errs, 0);
        let TypeExprKind::Box(t) = fn_ret(&m).kind else { panic!() };
        let TypeExprKind::Object(b) = &t.kind else { panic!() };
        assert!(matches!(&b.bindings[0].1.kind, TypeExprKind::Box(_)));
        // `dyn where`: the type `dyn`, then a `where` clause.
        let (m, errs) = parses("struct dyn {} fn f<T>(t: T) -> dyn where T: Copy { t }");
        assert_eq!(errs, 0);
        assert!(matches!(&fn_ret(&m).kind, TypeExprKind::Name(n) if n == "dyn"));
        // `dyn` as a name: a type, a variable, `[dyn]dyn`.
        let (_, errs) = parses("struct dyn { x: i64 } fn f(d: *dyn) -> i64 { let dyn = 4; var v: [dyn]dyn = []; dyn }");
        assert_eq!(errs, 0);
        // `dyn A + B`: one trait; after `as`, `+` is the operator.
        let (_, errs) = parses("fn f(x: *dyn A + B) {}");
        assert_eq!(errs, 1);
        let (m, errs) = parses("fn f() { let y = x as box dyn A + 1; }");
        assert_eq!(errs, 0);
        assert!(matches!(&let_init(&m, 0).kind, ExprKind::Binary(BinOp::Add, l, _) if matches!(l.kind, ExprKind::Cast(..))));
    }

    /// `box e` is a prefix operator (plan §36.3.3): `box x.f()` boxes the
    /// call, `box a + b` adds to the box, a closure extends as far as it
    /// can, `box x as T` casts the box.
    #[test]
    fn box_precedence() {
        let (m, errs) = parses("fn f() { let a = box x.f(); let b = box a + b; let c = box |x| x + 1; let d = box move || n; let e = box x as box dyn Shape; let g = box Point { x: 1 }; let h = -box 3; let k = box |x| x + 1 as box dyn Fn(i64) -> i64; }");
        assert_eq!(errs, 0);
        assert!(matches!(&let_init(&m, 0).kind, ExprKind::BoxNew(x) if matches!(x.kind, ExprKind::Call(..))));
        assert!(matches!(&let_init(&m, 1).kind, ExprKind::Binary(BinOp::Add, l, _) if matches!(l.kind, ExprKind::BoxNew(_))));
        assert!(matches!(&let_init(&m, 2).kind, ExprKind::BoxNew(x) if matches!(&x.kind, ExprKind::Closure(c) if matches!(c.body.kind, ExprKind::Binary(BinOp::Add, ..)))));
        assert!(matches!(&let_init(&m, 3).kind, ExprKind::BoxNew(x) if matches!(&x.kind, ExprKind::Closure(c) if c.move_.is_some())));
        assert!(matches!(&let_init(&m, 4).kind, ExprKind::Cast(x, _) if matches!(x.kind, ExprKind::BoxNew(_))));
        assert!(matches!(&let_init(&m, 5).kind, ExprKind::BoxNew(x) if matches!(x.kind, ExprKind::StructLit { .. })));
        assert!(matches!(&let_init(&m, 6).kind, ExprKind::Unary(UnOp::Neg, x) if matches!(x.kind, ExprKind::BoxNew(_))));
        // The cast is in the closure's body (plan §36.3.3, NIT 5).
        assert!(matches!(&let_init(&m, 7).kind, ExprKind::BoxNew(x) if matches!(&x.kind, ExprKind::Closure(c) if matches!(c.body.kind, ExprKind::Binary(BinOp::Add, ..)))));
        // `break box x`: a value.
        let (_, errs) = parses("fn f() { let x = loop { break box 1; }; }");
        assert_eq!(errs, 0);
        // `box` alone is still no expression.
        let (_, errs) = parses("fn f() { let x = box; }");
        assert_eq!(errs, 1);
    }
}
