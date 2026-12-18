//! Name resolution of the top level: struct, enum and function declarations.
//!
//! This pass runs before any function body is checked, so items may be used
//! before they are declared. It resolves type expressions, rejects
//! duplicate names and types that contain themselves, gives enum variants
//! their tag values, and records each function's signature. Local names are
//! resolved by the checker (check.rs).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::ast::{self, Item, TypeExpr, TypeExprKind, ViewKw};
use crate::check::CheckOptions;
use crate::device::{DeviceDef, RegDef};
use crate::diag::{Diag, Diags, Span};
use crate::hir::FuncId;
use crate::types::{Bound, Bounds, Builtin, Defs, EnumDef, EnumId, Enums, IntTy, ParamDef, ParamId, ParamOf, StructDef, StructId, Structs, Type, TypeDisplay, VariantDef, View};

mod dyntrait;
mod traits;
pub mod regions;
pub use traits::{head_args, impl_method_wheres, MAX_PROJ_DEPTH, impl_rules, impl_method_types, inst_decl_in, into_fixes, method_decl_in, missing_methods, MethodParts, TraitFn};
#[cfg(test)]
pub use traits::builtin_methods;


/// An edge of the expansive-cycle test (milestone U, D11): the type
/// argument `arg`, which holds parameter `from`, given to parameter `to`
/// (growing unless `arg` is `from` itself), at `span` (a call or a type of
/// `what`).
#[derive(Clone, Debug)]
pub struct Edge {
    pub from: ParamId,
    pub to: ParamId,
    pub growing: bool,
    pub span: Span,
    pub what: String,
    pub arg: Type,
    /// From a call of a trait's method on a bare type parameter to an
    /// `impl`'s parameter (milestone I, plan §28.3.8, §28.19): left out
    /// of the expansive-cycle test (it over-approximates); a cycle through
    /// it is recursion that may grow, counted at monomorphization.
    pub undecided: bool,
    /// From an automatic drop (milestone I, the third and fourth
    /// verifications): reported only where no explicit operation's edge
    /// with the same parameters and argument was (main's messages stay).
    pub auto: bool,
}

/// The type parameters a type is resolved with (milestone U): those of
/// the item it is written in, and `Self` of a generic `impl`.
#[derive(Clone, Copy, Default)]
pub struct Scope<'s> {
    pub params: &'s [ParamId],
    pub self_ty: Option<&'s Type>,
    /// Directly behind a view, `*T` or `*const T` (milestone W): the only
    /// place the prelude's `Formatter` may be.
    pub behind_ptr: bool,
}

/// Names the language reserves for built-in functions.
pub const BUILTIN_FUNCS: &[&str] = &[
    "print", "alloc", "free", "append", "panic", "take", "swap", "clone", "format", "assert", "assert_eq", "assert_ne", "size_of", "align_of", "offset_of",
];

pub struct FnSig {
    /// Its key: `f`, `module.f`, or for a method `Type::f`,
    /// `module.Type::f` (`shown` gives the name users see).
    pub key: String,
    pub params: Vec<Type>,
    /// The parameters' names (for messages).
    pub param_names: Vec<String>,
    pub ret: Type,
    pub span: Span,
    /// `extern fn` or `export fn` (milestone F).
    pub abi: ast::FnAbi,
    /// `unsafe fn`: calls need `unsafe`.
    pub unsafe_: bool,
    /// An `extern fn` declared with `...` (milestone Q2): a C variadic
    /// function, called with more arguments than `params`.
    pub variadic: bool,
    /// A function of an `impl` block (milestone R).
    pub method: Option<MethodSig>,
    /// `test fn` (milestone P): only `klc test` calls it.
    pub test: bool,
    /// Its type parameters (milestone U): a method's `impl`'s first
    /// (`impl_generics` of them), then its own. Empty: not generic.
    pub generics: Vec<ParamId>,
    pub impl_generics: usize,
    /// A trait's method or a function of a trait's `impl` (milestone W;
    /// `method` is None for them).
    pub trait_fn: Option<TraitFn>,
    /// Its `where` assumptions on types that aren't its parameters
    /// (milestone I, `where i32: ops.Mul<T>`), and its `impl`'s: checked
    /// at each call.
    pub wheres: Vec<(Type, crate::types::TraitInst)>,
    /// The bounds its own `where` puts on a projection of its trait's
    /// `Self` or of its `impl`'s parameters (milestone I-b: `where
    /// Self.Item: Ord` on `Iterator.max`): the other functions of the trait
    /// or `impl` share that parameter, so the bound holds in its body only
    /// (check.rs adds it there) and is checked at its calls (`wheres`).
    pub local_bounds: Vec<(ParamId, crate::types::TraitInst)>,
    /// Its own `where` assumptions on types holding such a shared
    /// parameter (`where Bx<I.Item>: Weigh`, the verification's MAJOR 5):
    /// in force only while it is resolved and checked.
    pub local_assumptions: Vec<(Type, crate::types::TraitInst)>,
    /// Its `T: 'a` bounds (milestone LT2u, LD604): each of its type
    /// parameters with a lifetime's name it outlives (`static` included).
    pub t_outlives: Vec<(ParamId, String)>,
    /// A trait function's receiver (milestone W).
    pub recv: Option<ast::Recv>,
    /// Its lifetimes (milestone LT1, plan §38.5.1): None for a function
    /// with no view parameter or result, or not yet resolved.
    pub regions: Option<std::rc::Rc<regions::FnRegions>>,
}

/// A struct or an enum, which may have methods (milestone R).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Struct(StructId),
    Enum(EnumId),
}

/// What a function of an `impl` block is (milestone R).
#[derive(Clone, Debug)]
pub struct MethodSig {
    pub owner: Owner,
    /// Its own name (`len`).
    pub name: String,
    /// The receiver; None for an associated function.
    pub recv: Option<ast::Recv>,
    pub public: bool,
}

/// The name users see for the function keyed `key`: a method's
/// `Type::name` key is `Type.name` (`m.Type.name` in module `m`), as it
/// is written and as debuggers show it; other keys are their names.
pub fn shown(key: &str) -> String {
    key.replacen("::", ".", 1)
}

/// `shown` for a message: milestone I's libraries as they are written,
/// `iter.Peekable.peek` for `$iter.Peekable::peek` (the core review's NIT
/// 3). (Not for symbols and debug names, which keep `shown`'s.)
pub fn shown_msg(key: &str) -> String {
    shown(key).replace("$iter.", "iter.").replace("$ops.", "ops.").replace("$num.", "num.").replace("$slice.", "slice.")
}

/// The source text `e` as the operand of a postfix (`e.len`, `e[i]`) in a
/// message's code (LTSfu, LD303): a name, a parenthesized expression, a
/// field chain, an index or a call stays as it is; anything else (`*b`,
/// `a + 1`) is parenthesized, since `*b.len` is `*(b.len)`.
pub fn postfix_operand(e: &str) -> String {
    let mut depth = 0i32;
    let simple = e.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '(')
        && e.chars().all(|c| {
            let top = depth == 0;
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                _ => {}
            }
            !top || c.is_alphanumeric() || matches!(c, '_' | '.' | '(' | '[')
        });
    if simple { e.to_string() } else { format!("({e})") }
}

impl FnSig {
    /// An `extern fn`: a C function.
    pub fn is_extern(&self) -> bool {
        matches!(self.abi, ast::FnAbi::Extern(_))
    }
}

/// The C symbol of an `extern fn` or `export fn` keyed `key`: its own name
/// (`c.strlen` is `strlen`), unmangled.
pub fn c_symbol(key: &str) -> &str {
    bare(key)
}

/// A top-level variable (K5). Its type is the one written, or else its
/// initial value's (the checker fills it in).
pub struct GlobalSig {
    pub name: String,
    pub ty: Option<Type>,
    pub mutable: bool,
    pub shared: bool,
    pub span: Span,
    /// The declaration, for the constant evaluator (check.rs
    /// `const_global`): a `let` is evaluated when something first needs
    /// its value, which may be an array length in a type.
    pub decl: ast::GlobalDecl,
    /// `#[link_section]` and `#[align]` (milestone H).
    pub attrs: crate::attrs::GlobalAttrs,
    /// `extern let` or `extern var` (milestone Q2): C defines it, under
    /// the C symbol of its name (`c_symbol`); every use is `unsafe`, and it
    /// is never a constant.
    pub extern_: bool,
}

impl GlobalSig {
    /// A top-level `let` constant, a compile-time value (not a C global's
    /// `extern let`, milestone Q2).
    pub fn constant(&self) -> bool {
        !self.mutable && !self.extern_
    }
}

/// How far the evaluation of a top-level `let` constant has got.
#[derive(Clone)]
pub enum ConstState {
    Todo,
    /// Being evaluated: meeting it again is a cycle.
    Busy,
    /// Its checked and folded value (an Error type after an error).
    Done(Box<crate::hir::Global>),
}

pub struct Globals {
    pub structs: Structs,
    pub struct_ids: HashMap<String, StructId>,
    /// Where each struct is declared (for messages).
    pub struct_spans: Vec<Span>,
    pub enums: Enums,
    pub enum_ids: HashMap<String, EnumId>,
    pub enum_spans: Vec<Span>,
    pub devices: Vec<DeviceDef>,
    pub device_ids: HashMap<String, usize>,
    pub device_spans: Vec<Span>,
    /// Every device's registers (DeviceDef::regs indexes this).
    pub regs: Vec<RegDef>,
    pub funcs: Vec<FnSig>,
    pub func_ids: HashMap<String, FuncId>,
    /// The methods and associated functions of each struct and enum, by
    /// their own names (milestone R).
    pub methods: HashMap<(Owner, String), FuncId>,
    pub main: Option<FuncId>,
    /// How main prints its `Err` (milestone S), when it returns a `Result`.
    pub main_err: Option<crate::hir::MainErr>,
    /// Top-level variables, in declaration order.
    pub globals: Vec<GlobalSig>,
    pub global_ids: HashMap<String, usize>,
    /// Items that failed to parse (ast::Module::broken).
    pub broken: Vec<String>,
    /// Each top-level variable's evaluation state (used for `let`s).
    pub consts: RefCell<Vec<ConstState>>,
    /// The constants being evaluated, outermost first (for cycle messages).
    pub const_stack: RefCell<Vec<usize>>,
    /// The constants whose dependencies are being evaluated first
    /// (check.rs `const_deps_first`), outermost first.
    pub const_pre: RefCell<Vec<usize>>,
    /// The target's checks, for evaluating constants.
    pub opts: CheckOptions,
    /// The structs' and enums' layouts are final (step 3 has removed any
    /// type that contains itself): sizes can be computed, and an array
    /// length may use any constant.
    pub layouts_ready: bool,
    /// The constants evaluated before that, whose sizes check.rs checks.
    pub early_consts: RefCell<Vec<usize>>,
    /// Where an array length's error was reported (`length_ok` meets a
    /// constant again for each length that uses it).
    pub length_errors: RefCell<Vec<Span>>,
    /// The program's modules (modules.rs), for `key`.
    pub mods: crate::modules::Modules,
    /// Under Linux, the registers Linux refuses that klc's libraries'
    /// functions use (function, register, where), and the calls made
    /// (caller, callee, where): check.rs `linux_library_uses`.
    pub linux_lib: RefCell<Vec<(FuncId, usize, Span)>>,
    pub linux_calls: RefCell<Vec<(Option<FuncId>, FuncId, Span)>>,
    /// `Option`/`Result` types written before the fields were resolved,
    /// for the owner-and-view check (`mixed_later`).
    pub pending_mixed: RefCell<Vec<(Option<Builtin>, Vec<Type>, Span)>>,
    /// Dyn types written before the traits' headers were resolved
    /// (milestone Y): their object-safety check waits (`dyn_later`).
    pub dyn_pending: RefCell<Vec<(crate::types::DynTrait, Span)>>,
    /// The traits' headers (supertraits' instances, parameters' defaults)
    /// are resolved (milestone Y).
    pub headers_ready: bool,
    /// The source files' texts, with their base positions (driver.rs
    /// `front_end`): `assert(cond)` panics with its condition's text
    /// (milestone P).
    pub texts: Vec<(usize, String)>,
    /// Each function's `where` predicates: which of its `wheres` each
    /// wrote, and its span (milestone I-b, for `impl_method_wheres`).
    pub where_spans: Vec<(usize, std::ops::Range<usize>, Span)>,
    /// Every method's own `where` bounds, for the messages (`own_wheres`,
    /// made once before the bodies are checked).
    pub own_list: Vec<(Type, String)>,
    /// The spans of the calls `c[i]` makes (`ops.Index.index`, later
    /// `index_mut`): calls the program doesn't write (plan §29).
    pub index_calls: RefCell<Vec<(u32, u32)>>,
    /// The last call id given (milestone LT2, LD249: `call_id`).
    pub call_ids: std::cell::Cell<u32>,
    /// The admissions of plain view type arguments made so far (milestone
    /// LT2, check/plainargs.rs), moved into `Program::admitted`.
    pub admitted: RefCell<crate::hir::Admitted>,
    /// Milestone LT1+ (F8): an F8 form or position was met; and the F8
    /// forms' spans.
    pub f8: std::cell::Cell<bool>,
    pub f8_forms: RefCell<std::collections::HashSet<(u32, u32)>>,
    /// The locals (their names' spans) declared with a written type that
    /// is an F8 view's (`let p: *str = ..`; LD723 as LT1p-c8 holds it).
    pub f8_written: RefCell<std::collections::HashSet<(u32, u32)>>,
    /// Set while a signature's parameter or result type that is an F8
    /// position as written is resolved: its top `*`'s target may hold views
    /// (milestone LT1+, F8, LD518).
    pub f8_sig: std::cell::Cell<bool>,
    /// While the structs' and enums' fields are resolved (step 2 to 2b'),
    /// the owners' elements `no_view_in_owner` took as a rule 1 owner's,
    /// with where and what: the fields of the struct being declared and of
    /// the later ones aren't known yet, so `lts_elem` walked them empty.
    /// Asked again once every field is known (KF15's review, MAJOR 1).
    pub owner_rechecks: RefCell<Option<Vec<(Type, Span, String)>>>,
    /// The type arguments `type_arg_ok` judges are a call's of klc's own
    /// generic code (milestone LT3b, the built review's MINOR 2): LT2u's
    /// help then offers only collecting (a function of the sequence would
    /// meet the same refusal inside).
    pub lib_callee: std::cell::Cell<bool>,
    /// Milestone LT1b-2 (plan §38.30.3 D1): each two-lifetime
    /// declaration's leaves, moved into `Program::lt_leaves`.
    pub lt_leaves: HashMap<regions::DeclKey, Vec<(Vec<u32>, u8)>>,
    /// Where projections stopped (`make_projs`): (root parameter, the
    /// last one made, the limit that applied).
    pub proj_stops: Vec<(ParamId, ParamId, usize)>,
    /// The names each module's code sees, by kind, for "did you mean"
    /// (`item_names`): made once per module, not per unknown name.
    pub names_cache: RefCell<HashMap<(usize, &'static str), NameList>>,
    /// The type parameters of every generic item (milestone U).
    pub params: Vec<ParamDef>,
    /// Each generic `impl` block's parameters, by where its type is named
    /// (`ImplHeader::ty`'s span); None after an error in its header.
    pub impl_params: HashMap<u32, Option<Vec<ParamId>>>,
    /// The type arguments generic code gives (calls, and types written in
    /// signatures and bodies), for the expansive-cycle test (check.rs).
    pub expansion_edges: RefCell<Vec<Edge>>,
    /// The closures' body functions made while checking (milestone J, plan
    /// §30.5.8), by provisional id (`check::closures::CLOSURE_BASE` + k).
    pub closure_funcs: RefCell<Vec<crate::hir::Func>>,
    /// The closure structs a first pass over a closure's body made and
    /// threw away (milestone J, check/closures.rs `closure_ret_probe`).
    pub closure_dead: RefCell<Vec<crate::types::StructId>>,
    /// The calls that gave a view closure to an `Fn`-bounded parameter, or
    /// `()` to a result parameter, accepted pending the verdicts (milestone
    /// J, check/callonly.rs).
    pub obligations: RefCell<Vec<crate::check::Obligation>>,
    /// The parser's `lt_cuts` (KF16): what a quick fix deleting a
    /// lifetime deletes, by the lifetime's start.
    pub lt_cuts: Vec<(u32, Span)>,
    /// Where the statement making each closure starts, by the closure's
    /// head (KF16: the quick fix's `let` copies go there).
    pub closure_stmts: RefCell<HashMap<u32, u32>>,
    /// The closure-held views given as type arguments (milestone V-a,
    /// check/viewparams.rs), checked once the verdicts are known.
    pub view_obligations: RefCell<Vec<crate::check::ViewObligation>>,
    /// The projection parameters of each root parameter (milestone I: a
    /// call's bounds check visits only its own, the fifth verification's
    /// MINOR 3), indexed as `params` grows.
    pub proj_roots: RefCell<(usize, HashMap<ParamId, Vec<ParamId>>)>,
    /// The projection parameters (not a method's own copies) of each
    /// owner parameter, for `local_param_copies`, indexed as `params` grows
    /// (KF15: rebuilt for each method with its own bounds, it was linear in
    /// all the parameters per method).
    pub proj_children: (usize, HashMap<ParamId, Vec<ParamId>>),
    /// The (trait, first argument) pairs of every parameter's bounds and
    /// every `where` assumption, indexed as they grow: `x.into()` by rule
    /// looks up `From<T>` bounds in O(1) (milestone I). Only what holds
    /// everywhere: the parameters as declared and the global assumptions
    /// (`index_bound_args`); the function being checked's own are read
    /// where they are, `local_on` (KF14).
    pub bound_args: RefCell<(usize, usize, std::collections::HashSet<(crate::types::TraitId, Type)>)>,
    /// The parameters `push_local_bounds` gave the function being checked
    /// its local bounds on, and where its own assumptions begin
    /// (`usize::MAX` outside one): what `bound_args` leaves out (KF14).
    pub local_on: (Vec<ParamId>, usize),
    /// The traits and their implementations (milestone W), and the traits
    /// by key.
    pub traits: crate::types::Traits,
    pub trait_ids: HashMap<String, crate::types::TraitId>,
    /// Each trait `impl` by its `ast::ImplDecl::id`: its index.
    pub impl_ids: HashMap<u32, usize>,
    /// The derives of automatic traits (checked assertions, W2b): the
    /// type's head, the trait, where, the type.
    pub asserted: Vec<(crate::types::Head, crate::types::TraitId, Span, Type)>,
    /// The `impl`s missing required methods (reported by check.rs, which
    /// has the source text for the fix): the `impl`, the methods' indexes.
    pub missing: Vec<(usize, Vec<usize>)>,
    /// The bounds with arguments or bindings, or of generic traits, of each
    /// type parameter (milestone I): resolved in `traits::bound_instances`.
    pub bound_refs: HashMap<ParamId, Vec<(crate::types::TraitId, ast::BoundRef)>>,
    /// Where each type parameter's written bounds are (KF1, OPEN_ITEMS
    /// §1h item 5), by (parameter, trait): the bound in its `<...>`, or the
    /// `where` predicate that gives it. "the bound is here" points there.
    pub bound_spans: HashMap<(ParamId, crate::types::TraitId), Span>,
    /// The associated constants' values as written (milestone I), by their
    /// index in `Traits::values`: checked by check.rs.
    pub const_exprs: Vec<ast::Expr>,
}

/// A list of names, shared (Globals::item_names).
pub type NameList = std::rc::Rc<Vec<String>>;

impl Globals {
    /// The source text of `span`, if it is known, exactly.
    pub fn text_of(&self, span: Span) -> Option<String> {
        let (lo, hi) = (span.lo as usize, span.hi as usize);
        let (base, text) = self.texts.iter().rev().find(|(b, _)| *b <= lo)?;
        text.get(lo - base..hi.checked_sub(*base)?).map(str::to_string)
    }

    /// The text of `pos`'s file before it (empty if unknown): quick fixes
    /// look at the words before a name (milestone L).
    pub fn text_before(&self, pos: u32) -> &str {
        let pos = pos as usize;
        match self.texts.iter().rev().find(|(b, _)| *b <= pos) {
            Some((base, text)) => text.get(..pos - base).unwrap_or(""),
            None => "",
        }
    }

    /// What a quick fix deleting the lifetime at `span` deletes (KF16):
    /// the parser's `lt_cuts`, or `span`.
    pub fn lt_cut(&self, span: Span) -> Span {
        self.lt_cuts.iter().find(|(lo, _)| *lo == span.lo).map_or(span, |x| x.1)
    }

    /// The indentation of the line `pos` is on, when only white space is
    /// before `pos` on it (milestone J: a quick fix inserting a statement
    /// before the one at `pos`).
    pub fn line_indent_before(&self, pos: u32) -> Option<String> {
        let before = self.text_before(pos);
        let line = before.rsplit('\n').next().unwrap_or("");
        line.chars().all(|c| c == ' ' || c == '\t').then(|| line.to_string())
    }

    /// The keyword `word` just before position `pos` (white space between),
    /// if it is there as a word: quick fixes (milestone L).
    pub fn word_before(&self, pos: u32, word: &str) -> Option<Span> {
        let before = self.text_before(pos);
        let rest = before.trim_end().strip_suffix(word)?;
        if rest.bytes().last().is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        let lo = pos as usize - (before.len() - rest.len());
        Some(Span::new(lo, lo + word.len()))
    }

    /// The names of the items code in module `m` sees, of a kind, sorted
    /// (milestone L's "did you mean"): "values" (top-level variables and
    /// the functions that can be values: not `extern`, `unsafe` or `test`),
    /// "consts" (`let` constants, for a constant's value), "callables"
    /// (functions but tests), "types" (structs and enums).
    pub fn item_names(&self, m: usize, kind: &'static str) -> std::rc::Rc<Vec<String>> {
        if let Some(v) = self.names_cache.borrow().get(&(m, kind)) {
            return v.clone();
        }
        let base = self.mods.list.get(m).map_or(0, |x| x.base);
        let at = Span { lo: base, hi: base };
        let globals = |consts: bool| self.global_ids.iter().filter(move |(_, id)| !consts || self.globals[**id].constant()).map(|(k, _)| k);
        let funcs = |values: bool| {
            self.func_ids.iter().filter(move |(_, id)| {
                let f = &self.funcs[**id];
                !f.test && (!values || (!f.unsafe_ && !f.is_extern()))
            })
        };
        let v = match kind {
            "values" => self.names_seen(at, globals(false).chain(funcs(true).map(|(k, _)| k))),
            "consts" => self.names_seen(at, globals(true)),
            "callables" => self.names_seen(at, funcs(false).map(|(k, _)| k)),
            "types" => self.names_seen(at, self.struct_ids.keys().chain(self.enum_ids.keys())),
            _ => Vec::new(),
        };
        let v: Vec<String> = v.into_iter().filter(|n| n != "main").collect();
        let v = std::rc::Rc::new(v);
        self.names_cache.borrow_mut().insert((m, kind), v.clone());
        v
    }

    /// The text of `pos`'s file after it (empty if unknown).
    pub fn text_after(&self, pos: u32) -> &str {
        let pos = pos as usize;
        match self.texts.iter().rev().find(|(b, _)| *b <= pos) {
            Some((base, text)) => text.get(pos - base..).unwrap_or(""),
            None => "",
        }
    }

    /// The names code written at `at` uses for those of the items `keys`
    /// it sees (its module's own, and those its `use m.{...}` brought in),
    /// sorted, for "did you mean" (milestone L). Methods are left out.
    pub fn names_seen<'k>(&self, at: Span, keys: impl IntoIterator<Item = &'k String>) -> Vec<String> {
        let m = self.mods.at(at.lo);
        let prefix = self.mods.list.get(m).filter(|_| m != 0).map(|x| format!("{}.", x.name));
        let imports = self.mods.list.get(m).map(|x| &x.imports);
        let mut out: Vec<String> = Vec::new();
        for k in keys {
            if k.contains("::") {
                continue;
            }
            let own = match &prefix {
                Some(p) => k.strip_prefix(p.as_str()).filter(|r| !r.contains('.')),
                None => (!k.contains('.')).then_some(k.as_str()),
            };
            if let Some(n) = own {
                out.push(n.to_string());
            }
            if let Some(imp) = imports {
                out.extend(imp.iter().filter(|(_, (key, _))| key == k).map(|(n, _)| n.clone()));
            }
        }
        out.sort();
        out.dedup();
        out
    }

    pub fn show<'a>(&'a self, ty: &'a Type) -> TypeDisplay<'a> {
        TypeDisplay { ty, defs: self.defs() }
    }

    pub fn defs(&self) -> Defs<'_> {
        Defs { structs: &self.structs, enums: &self.enums, params: &self.params, traits: &self.traits, f8: false }
    }

    /// An unknown name `n` (a `what`, at `span`) that the modules explain:
    /// a module's name, another module's item not brought in, or (in a
    /// module) the program's item.
    pub fn module_note(&self, n: &str, span: Span, what: &str) -> Option<Diag> {
        let mods = &self.mods;
        let m = mods.at(span.lo);
        if let Some((_, at)) = mods.used(m, n) {
            return Some(
                Diag::error(span, format!("`{n}` is a module, not a {}", if what == "name" { "value" } else { what }))
                    .note(Some(at), format!("`use {n};` brings it in here"))
                    .help(format!("its items are written `{n}.name`")),
            );
        }
        for (mn, dep, _) in &mods.list.get(m)?.uses {
            let key = format!("{mn}.{n}");
            if dep.is_some() && mods.items.get(&key).is_some_and(|it| it.public) {
                let d = Diag::error(span, format!("unknown {what} `{n}`")).help(format!("`{n}` is module `{mn}`'s: write `{key}`, or bring it in with `use {mn}.{{{n}}};`"));
                return Some(d.fix(format!("write `{key}`"), vec![(span, key)]));
            }
        }
        if m != 0
            && let Some(it) = mods.items.get(n).filter(|it| it.module == 0)
        {
            return Some(
                Diag::error(span, format!("unknown {what} `{n}`"))
                    .note(Some(it.span), format!("the program's file defines a {} `{n}`, but a module can't see the program's items", it.kind))
                    .help("move it into a module that both use"),
            );
        }
        None
    }

    /// The key of the item a name written at `at` stands for, if it isn't
    /// a local (modules.rs `Modules::key`).
    pub fn key<'n>(&self, n: &'n str, at: Span) -> std::borrow::Cow<'n, str> {
        self.mods.key(n, at.lo)
    }

    /// Resolve a written type. Unknown names are reported and become
    /// `Type::Error`.
    pub fn resolve_type(&self, te: &TypeExpr, diags: &mut Diags) -> Type {
        self.resolve_in(te, Scope::default(), diags)
    }

    /// Resolve a written type in a generic item's scope (milestone U): its
    /// type parameters' names, and `Self` of a generic `impl`.
    pub fn resolve_in(&self, te: &TypeExpr, sc: Scope, diags: &mut Diags) -> Type {
        let sci = Scope { behind_ptr: false, ..sc };
        match &te.kind {
            // `T.Item`, `Self.Item`, `Fib.Item`, `m.Type.Item` (milestone I,
            // plan §28.2): a projection.
            TypeExprKind::Name(n) if n.contains('.') && self.projection_base(n, te.span, sc).is_some() => {
                let (base, rest) = self.projection_base(n, te.span, sc).unwrap();
                // The names' spans from the end: the base may be written
                // otherwise than it reads here (`Self` in a non-generic
                // `impl` is the type's name, the parser's substitution; the
                // verification's MAJOR 1).
                let names: Vec<&str> = rest.split('.').collect();
                let mut spans: Vec<Span> = Vec::new();
                let mut hi = te.span.hi;
                for name in names.iter().rev() {
                    let lo = hi.saturating_sub(name.len() as u32).max(te.span.lo);
                    spans.push(Span { lo, hi });
                    hi = lo.saturating_sub(1).max(te.span.lo);
                }
                spans.reverse();
                let base_hi = spans.first().map_or(te.span.hi, |s| s.lo.saturating_sub(1).max(te.span.lo));
                let base_te = TypeExpr { lts: Vec::new(), kind: TypeExprKind::Name(base.clone()), span: Span { lo: te.span.lo, hi: base_hi } };
                let mut t = self.resolve_in(&base_te, sc, diags);
                for (name, span) in names.iter().zip(spans) {
                    if t.contains_error() {
                        return Type::Error;
                    }
                    t = self.project_named(&t, name, span, diags);
                }
                t
            }
            TypeExprKind::Qualified(x, b, names) => self.resolve_qualified(x, b, names, te.span, sc, diags),
            TypeExprKind::Name(n) => {
                if let Some(t) = IntTy::from_name(n) {
                    return Type::Int(t);
                }
                if let Some(&p) = sc.params.iter().find(|&&p| self.params[p].name == *n) {
                    // A trait's `Self` (milestone W) stands for the trait.
                    let def = match self.params[p].of {
                        ParamOf::Trait(t) => crate::ide::Def::Trait(t),
                        _ => crate::ide::Def::Param(p),
                    };
                    crate::ide::use_(te.span, def);
                    return Type::Param(p);
                }
                if let (Some(t), "Self") = (sc.self_ty, n.as_str()) {
                    // `Self` of a generic `impl` is its template, for the
                    // editor (hover, definition).
                    match crate::types::generic_parts(t, &self.defs()) {
                        Some((true, tm, _)) => crate::ide::use_(te.span, crate::ide::Def::Enum(tm)),
                        Some((false, tm, _)) => crate::ide::use_(te.span, crate::ide::Def::Struct(tm)),
                        None => {}
                    }
                    return t.clone();
                }
                let key = self.key(n, te.span);
                let k = key.as_ref();
                match n.as_str() {
                    "bool" => Type::Bool,
                    "f64" => Type::F64,
                    // Milestone N: one float type (Graham, 2026-11-24).
                    "f32" | "float" | "double" if !self.struct_ids.contains_key(k) && !self.enum_ids.contains_key(k) => {
                        diags.push(
                            Diag::error(te.span, format!("unknown type `{n}`: Kl's one floating-point type is `f64`"))
                                .note(None, "f64 is IEEE 754 double precision (C's `double`), software floating point on KlaussCPU")
                                .fix("use `f64`", vec![(te.span, "f64".into())]),
                        );
                        Type::Error
                    }
                    "str" => Type::Str,
                    "String" => Type::String,
                    "Option" | "Result" => {
                        let args = if n == "Option" { "<T>" } else { "<T, E>" };
                        diags.push(
                            Diag::error(te.span, format!("`{n}` needs its type argument{}: `{n}{args}`", if n == "Option" { "" } else { "s" }))
                                .help(format!("for example `{n}{}`", if n == "Option" { "<i64>" } else { "<i64, text.ParseError>" })),
                        );
                        Type::Error
                    }
                    _ => match self.struct_ids.get(k) {
                        // A generic struct or enum without its arguments
                        // (milestone U), as `Option` without them.
                        Some(&id) if !self.structs[id].params.is_empty() => {
                            crate::ide::use_(te.span, crate::ide::Def::Struct(id));
                            self.needs_args(n, &self.structs[id].params, te.span, diags);
                            Type::Error
                        }
                        Some(&id) => {
                            crate::ide::use_(te.span, crate::ide::Def::Struct(id));
                            Type::Struct(id)
                        }
                        None if self.enum_ids.contains_key(k) && !self.enums[self.enum_ids[k]].params.is_empty() => {
                            let id = self.enum_ids[k];
                            crate::ide::use_(te.span, crate::ide::Def::Enum(id));
                            self.needs_args(n, &self.enums[id].params, te.span, diags);
                            Type::Error
                        }
                        None if self.enum_ids.contains_key(k) => {
                            let id = self.enum_ids[k];
                            crate::ide::use_(te.span, crate::ide::Def::Enum(id));
                            self.enums[id].ty(id)
                        }
                        None if self.broken.iter().any(|b| b == k) => Type::Error,
                        // The prelude's `Formatter` (milestone W), unless the
                        // file has something of its own so named.
                        None if n == "Formatter" && !self.mods.hides_prelude(self.mods.at(te.span.lo), n) => {
                            crate::ide::use_(te.span, crate::ide::Def::Builtin("Formatter"));
                            if !sc.behind_ptr {
                                diags.push(
                                    Diag::error(te.span, "a `Formatter` is no value: it exists only behind a `*Formatter`, the parameter of `fmt`")
                                        .note(None, "it is where printed text goes (standard output, a String being built, a panic's message); a `fmt` writes to it with `f.write(...)`"),
                                );
                                return Type::Error;
                            }
                            Type::Formatter
                        }
                        // The built-in range types (milestone Q2), unless
                        // the program has a type of that name.
                        None if crate::types::BuiltinStruct::from_name(n).is_some() => {
                            diags.push(Diag::error(te.span, format!("`{n}` needs its type argument: `{n}<T>`, T an integer type")).help(format!("for example `{n}<i64>`")));
                            Type::Error
                        }
                        None if n == "Self" => {
                            diags.push(
                                Diag::error(te.span, "`Self` names the type of an `impl` block, and this isn't in one")
                                    .help("write the type's name"),
                            );
                            Type::Error
                        }
                        None => {
                            match self.module_note(n, te.span, "type") {
                                Some(d) => diags.push(d),
                                None => {
                                    let mut names = self.names_seen(te.span, self.struct_ids.keys().chain(self.enum_ids.keys()));
                                    names.extend(["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f64", "bool", "str", "String", "Option", "Result"].map(String::from));
                                    diags.push(Diag::error(te.span, format!("unknown type `{n}`")).did_you_mean(n, te.span, names.iter().map(String::as_str)));
                                }
                            }
                            Type::Error
                        }
                    },
                }
            }
            TypeExprKind::Array(n, elem_te) => {
                // A length can't depend on a type parameter (milestone U).
                let names: Vec<&str> = sc.params.iter().map(|&p| self.params[p].name.as_str()).collect();
                if !names.is_empty() && expr_names_type(n, &names) {
                    diags.push(length_names_param(n.span));
                    return Type::Error;
                }
                let len = self.array_len(n, diags);
                let elem = self.resolve_in(elem_te, sci, diags);
                self.no_view_in_owner(&elem, elem_te.span, "an array's elements", diags);
                match len {
                    Some(len) => Type::Array(Box::new(elem), len),
                    None => Type::Error,
                }
            }
            TypeExprKind::Slice(elem, _) if matches!(elem.kind, TypeExprKind::Object(_)) => {
                diags.push(dyn_pointer_kind(te.span));
                Type::Error
            }
            TypeExprKind::Ptr(elem, k) if matches!(elem.kind, TypeExprKind::Object(_)) => {
                let TypeExprKind::Object(b) = &elem.kind else { unreachable!() };
                if *k == ViewKw::Raw {
                    diags.push(dyn_pointer_kind(te.span));
                    return Type::Error;
                }
                match self.resolve_dyn(b, te.span, sc, diags) {
                    Some(dt) => Type::DynPtr(Box::new(dt), view(*k)),
                    None => Type::Error,
                }
            }
            TypeExprKind::Slice(elem, k) => {
                let e = self.resolve_in(elem, sci, diags);
                if *k != ViewKw::Raw {
                    // A slice of view structs or of rule 1 owners (milestone
                    // LT-S, rule 4: `[]S`, `[]const [dyn]S`).
                    if !crate::types::held_target(&e, &self.defs()) {
                        self.no_view_in(&e, elem.span, "a slice's elements", diags);
                    }
                } else if crate::types::holds_held(&e, &self.defs()) {
                    diags.push(raw_view_struct(&self.show(&e).to_string(), elem.span));
                    return Type::Error;
                } else {
                    self.valueless(&e, elem.span, "a slice's elements", diags);
                }
                let t = Type::Slice(Box::new(e), view(*k));
                // A raw slice of `*Formatter`s (milestone X's review), as a
                // raw pointer to one.
                if *k == ViewKw::Raw && self.formatter_held(&t, std::slice::from_ref(elem_of(&t)), te.span, diags) {
                    return Type::Error;
                }
                t
            }
            TypeExprKind::Ptr(elem, k) => {
                let top_f8 = self.f8_sig.replace(false);
                let e = self.resolve_in(elem, Scope { behind_ptr: *k != ViewKw::Raw, ..sc }, diags);
                // A view of a view struct (milestone V-b, plan §37.4.2:
                // `p: *const Lexer`, `var self`).
                if *k != ViewKw::Raw && crate::types::view_struct(&e, &self.defs()) {
                } else if *k != ViewKw::Raw && crate::types::lts_owner(&e, &self.defs()) {
                    // A view of a rule 1 owner (milestone LT-S, rule 4:
                    // `p: *[dyn]S`).
                } else if *k != ViewKw::Raw && top_f8 && crate::types::f8_pointee(&e, &crate::types::Defs { f8: true, ..self.defs() }) {
                    // An F8 position (milestone LT1+, F8, LD518): `*str<'a>`,
                    // `*Option<str<'a>>`, at the top of a signature's type.
                    self.f8.set(true);
                } else if *k != ViewKw::Raw {
                    self.no_view_in(&e, elem.span, "what a pointer points to", diags);
                } else if crate::types::holds_held(&e, &self.defs()) {
                    // (Milestone V-b, Vbf-13: no raw pointer to a view
                    // struct, rule 2.)
                    diags.push(raw_view_struct(&self.show(&e).to_string(), elem.span));
                    return Type::Error;
                } else {
                    self.valueless(&e, elem.span, "what a pointer points to", diags);
                }
                let t = Type::Ptr(Box::new(e), view(*k));
                if *k == ViewKw::Raw && self.formatter_held(&t, std::slice::from_ref(elem_of(&t)), te.span, diags) {
                    return Type::Error;
                }
                t
            }
            TypeExprKind::Box(inner) => match &inner.kind {
                // `box dyn Trait` (milestone Y).
                TypeExprKind::Object(b) => match self.resolve_dyn(b, te.span, sc, diags) {
                    Some(dt) => Type::DynPtr(Box::new(dt), View::Own),
                    None => Type::Error,
                },
                TypeExprKind::Slice(elem, ViewKw::Plain) => {
                    let e = self.resolve_in(elem, sci, diags);
                    self.no_view_in_owner(&e, elem.span, "a `box []T`'s elements", diags);
                    Type::Slice(Box::new(e), View::Own)
                }
                TypeExprKind::Slice(_, kw) => {
                    let w = if *kw == ViewKw::Const { "const" } else { "raw" };
                    diags.push(
                        Diag::error(te.span, format!("`box []{w} T` isn't a type: a `box []T` owns its elements"))
                            .note(None, "write `box []T` (it lends a `[]const T` wherever one is needed)"),
                    );
                    Type::Error
                }
                _ => {
                    let e = self.resolve_in(inner, Scope { behind_ptr: false, ..sc }, diags);
                    self.no_view_in_owner(&e, inner.span, "what a `box` holds", diags);
                    Type::Ptr(Box::new(e), View::Own)
                }
            },
            TypeExprKind::Dyn(elem) => {
                let e = self.resolve_in(elem, sci, diags);
                self.no_view_in_owner(&e, elem.span, "a [dyn] array's elements", diags);
                Type::Dyn(Box::new(e))
            }
            TypeExprKind::Fn(params, ret) => {
                let ps: Vec<Type> = params.iter().map(|p| self.resolve_in(p, sci, diags)).collect();
                for (p, t) in params.iter().zip(&ps) {
                    self.valueless(t, p.span, "a parameter", diags);
                }
                let r = match ret {
                    Some(r) => self.resolve_in(r, sci, diags),
                    None => Type::Unit,
                };
                if let Some(rt) = ret {
                    self.one_input(&ps, &r, rt.span, "a function of this type", None, false, diags);
                }
                Type::Fn(ps, Box::new(r))
            }
            // Milestone S. Where they may stand is checked by the type
            // around them (`valueless`) and by the declaration.
            TypeExprKind::Unit => Type::Unit,
            TypeExprKind::Tuple(elems) => {
                let ts: Vec<Type> = elems.iter().map(|e| self.resolve_in(e, sci, diags)).collect();
                let mut ok = true;
                for (e, t) in elems.iter().zip(&ts) {
                    ok &= self.valueless(t, e.span, "a tuple's element", diags);
                }
                if !ok || ts.iter().any(Type::contains_error) {
                    return Type::Error;
                }
                let t = self.tuple(ts.clone(), te.span, diags);
                if self.formatter_held(&t, &ts, te.span, diags) {
                    return Type::Error;
                }
                t
            }
            TypeExprKind::Never => Type::Never,
            // `dyn Trait` not directly behind `box`, `*` or `*const`
            // (milestone Y, plan §36.3.1; Rust's E0277).
            TypeExprKind::Object(b) => {
                let shown = format!("dyn {}", crate::parser::bound_text(b));
                diags.push(
                    Diag::error(te.span, format!("`{shown}` has no size: put it behind `box`, `*` or `*const`"))
                        .note(None, "a trait object is a pointer to a value of some type that implements the trait, and its methods' table: `box dyn T` owns the value, `*dyn T` and `*const dyn T` view it")
                        .fix("box it: `box dyn ...`", vec![(Span { lo: te.span.lo, hi: te.span.lo }, "box ".into())]),
                );
                Type::Error
            }
            TypeExprKind::Generic(name, args) => {
                let ts: Vec<Type> = args.iter().map(|a| self.resolve_in(a, sci, diags)).collect();
                // `Range<T>`, `RangeInclusive<T>` (milestone Q2), unless the
                // program has a type of that name.
                if let Some(b) = crate::types::BuiltinStruct::from_name(&name.name)
                    && !self.struct_ids.contains_key(self.key(&name.name, name.span).as_ref())
                    && !self.enum_ids.contains_key(self.key(&name.name, name.span).as_ref())
                {
                    crate::ide::use_(name.span, crate::ide::Def::Builtin(b.name()));
                    if ts.len() != 1 {
                        diags.push(Diag::error(te.span, format!("`{}` takes one type argument, `{}<T>`, but {} {} given", b.name(), b.name(), ts.len(), if ts.len() == 1 { "was" } else { "were" })));
                        return Type::Error;
                    }
                    return match &ts[0] {
                        // A type parameter's range may be stored and passed
                        // (milestone U), not iterated.
                        Type::Int(_) | Type::Param(_) => Type::Struct(self.structs.range(b, ts[0].clone())),
                        Type::Error => Type::Error,
                        t => {
                            diags.push(
                                Diag::error(args[0].span, format!("a `{}`'s ends are integers, not {}", b.name(), self.show(t)))
                                    .note(None, "Kl's ranges are of integers only (i8 to u64), as `for` and `contains` count through them"),
                            );
                            Type::Error
                        }
                    };
                }
                let Some(b) = Builtin::from_name(&name.name) else {
                    return self.user_generic(name, args, ts, te.span, sc, diags);
                };
                if ts.len() != b.arity() {
                    let want = if b == Builtin::Option { "one type argument, `Option<T>`" } else { "two type arguments, `Result<T, E>`" };
                    diags.push(Diag::error(te.span, format!("`{}` takes {want}, but {} {} given", b.name(), ts.len(), if ts.len() == 1 { "was" } else { "were" })));
                    return Type::Error;
                }
                if ts.iter().any(Type::contains_error) {
                    return Type::Error;
                }
                let t = self.generic(b, ts.clone(), te.span, diags);
                if self.formatter_held(&t, &ts, te.span, diags) {
                    return Type::Error;
                }
                t
            }
        }
    }

    /// Is one of `parts`, the types written inside type `outer` (at
    /// `span`), a `*Formatter` (milestone X, the verification's NIT 2
    /// after W)? A `*Formatter` is only ever a parameter's whole type, or
    /// a local's: never held in another value, so a type holding one is
    /// refused where it is written, as an expression of it is. Reported.
    #[track_caller]
    fn formatter_held(&self, outer: &Type, parts: &[Type], span: Span, diags: &mut Diags) -> bool {
        if !parts.iter().any(formatter_view) {
            return false;
        }
        let shown = self.show(outer).to_string();
        diags.push(Diag::error(span, format!("a `*Formatter` can't be held in another value, and this is {}", a_code(&shown))).note(None, FORMATTER_USE));
        true
    }

    /// `Name<A, B>` where `Name` isn't `Option` or `Result` (milestone U):
    /// an instance of a generic struct or enum, its arguments `ts`
    /// (resolved from `args`).
    fn user_generic(&self, name: &ast::Ident, args: &[TypeExpr], ts: Vec<Type>, span: Span, sc: Scope, diags: &mut Diags) -> Type {
        let n = &name.name;
        let key = self.key(n, name.span);
        let k = key.as_ref();
        let (params, template) = if sc.params.iter().any(|&p| self.params[p].name == *n) {
            diags.push(Diag::error(span, format!("`{n}` is a type parameter, and takes no type arguments")).note(None, "Kl's type parameters stand for types, not for generic types"));
            return Type::Error;
        } else if let Some(&id) = self.struct_ids.get(k) {
            crate::ide::use_(name.span, crate::ide::Def::Struct(id));
            (self.structs[id].params.clone(), (false, id))
        } else if let Some(&id) = self.enum_ids.get(k) {
            crate::ide::use_(name.span, crate::ide::Def::Enum(id));
            (self.enums[id].params.clone(), (true, id))
        } else if self.broken.iter().any(|b| b == k) {
            return Type::Error;
        } else if is_builtin_type(n) || n == "Self" {
            diags.push(Diag::error(span, format!("`{n}` takes no type arguments")));
            return Type::Error;
        } else {
            match self.module_note(n, name.span, "type") {
                Some(d) => diags.push(d),
                None => diags.push(Diag::error(name.span, format!("unknown type `{n}`"))),
            }
            return Type::Error;
        };
        if params.is_empty() {
            let mut d = Diag::error(span, format!("`{n}` takes no type arguments")).note(None, format!("`{n}` isn't generic: it is declared without type parameters"));
            // A program's own `Range` (milestone Q2).
            if crate::types::BuiltinStruct::from_name(n).is_some() {
                d = d.note(None, format!("this program's own type `{n}` takes the name of the built-in `{n}<T>`: rename it to write both"));
            }
            diags.push(d);
            return Type::Error;
        }
        if ts.len() != params.len() {
            let want: Vec<&str> = params.iter().map(|&p| self.params[p].name.as_str()).collect();
            diags.push(Diag::error(
                span,
                format!(
                    "`{n}` takes {} type argument{}, `{n}<{}>`, but {} {} given",
                    params.len(),
                    if params.len() == 1 { "" } else { "s" },
                    want.join(", "),
                    ts.len(),
                    if ts.len() == 1 { "was" } else { "were" }
                ),
            ));
            return Type::Error;
        }
        let mut ok = true;
        // (A written type of a program's generic struct or enum, or of one
        // of klc's view structs, given a read-only plain view: admitted,
        // milestone LT2u G1, LD607; a program's marked a view struct, G4.)
        let tmpl_ok = match template {
            (false, id) => !self.structs[id].name.starts_with('$') || self.structs[id].views,
            (true, id) => !self.enums[id].name.starts_with('$') || self.enums[id].views,
        };
        let mut admitted = false;
        for (t, a) in ts.iter().zip(args) {
            let d = self.defs();
            if tmpl_ok && crate::check::plainargs::is_pva(t, &d) && !crate::check::plainargs::pva_writable(t, &d) && !crate::types::closure_held(t, &d) {
                admitted = true;
                continue;
            }
            ok &= self.type_arg_ok(t, a.span, diags);
        }
        if !ok || ts.iter().any(Type::contains_error) {
            return Type::Error;
        }
        // Types written in generic signatures and bodies, for the
        // expansive-cycle test (the templates' fields have their own).
        if self.layouts_ready && !sc.params.is_empty() {
            let d = self.defs();
            for (q, a) in params.iter().zip(&ts) {
                let mut ps = Vec::new();
                collect_params(a, &d, &mut ps);
                for p in ps {
                    self.expansion_edges.borrow_mut().push(Edge { from: p, to: *q, growing: *a != Type::Param(p), span, what: n.clone(), arg: a.clone(), undecided: false, auto: false });
                }
            }
        }
        // The use's arguments, for the hover (milestone LT3b, H2, LD452):
        // `T = i64` on `iter.Iter<i64>`.
        crate::ide::inst(name.span, &params, &ts);
        let d = self.defs();
        let t = match template {
            (false, id) => Type::Struct(crate::types::struct_instance(id, ts, d)),
            (true, id) => {
                let inst = crate::types::enum_instance(id, ts, d);
                self.enums[id].ty(inst)
            }
        };
        if admitted {
            crate::lt2u::mark(&t, &self.defs());
        }
        t
    }

    /// Report a generic struct or enum `n` written without its type
    /// arguments (milestone U).
    fn needs_args(&self, n: &str, params: &[ParamId], span: Span, diags: &mut Diags) {
        let names: Vec<&str> = params.iter().map(|&p| self.params[p].name.as_str()).collect();
        let s = if params.len() == 1 { "" } else { "s" };
        diags.push(Diag::error(span, format!("`{n}` needs its type argument{s}: `{n}<{}>`", names.join(", "))).note(None, format!("`{n}` is generic: each use of it names the type{s} it holds")));
    }

    /// Can `t` be a type argument (milestone U, plan §23.4): a storable
    /// type (check/ops.rs `storable_arg`), never a view (or a type holding
    /// one), `()` or `!`? Reports it if not (written at `span`). (A type
    /// aligned beyond 8 is fine: the heap aligns it, milestone Q2.)
    pub fn type_arg_ok(&self, t: &Type, span: Span, diags: &mut Diags) -> bool {
        use crate::check::ops::{storable_arg, Why};
        let d = match storable_arg(t, &self.defs()) {
            Ok(()) => return true,
            Err(Why::Valueless) if *t == Type::Unit => Diag::error(span, "`()` holds nothing, so it can't be a type argument")
                .note(None, "a generic item may store, pass and box its type parameters, which `()` can't be")
                .help("`Option<()>` and `Result<(), E>` accept it"),
            Err(Why::Valueless) => Diag::error(span, "`!` has no value, so it can't be a type argument").note(None, "`!` is only a function's result type, for a function that never returns"),
            Err(_) => {
                let shown = self.show(t).to_string();
                let what = if t.is_view() { format!("`{shown}` is a view") } else { format!("`{shown}` holds a view") };
                let help = if *t == Type::Str {
                    "use `String`, or write the function for `str`"
                } else if matches!(t, Type::DynPtr(..)) {
                    // A trait object view (milestone Y, YD47): a closure
                    // copying it may be given where the view can't.
                    "a `*dyn` is a plain view: wrap it in a closure (`|x| d(x)`), or take the trait object as a parameter of its own (`*const dyn ..`)"
                } else if crate::types::lts_owner(t, &self.defs()) {
                    // (An owner holding views, milestone LT-S: an owner already,
                    // and a view of it is view-like too.)
                    "write the function for this type, or keep its elements in an owner that holds no views (indexes, Strings)"
                } else {
                    "pass a view of the parameter instead (`*const T`, `[]const T`), or an owner"
                };
                let d = Diag::error(span, format!("{what}, and a type parameter stands for a type that can be stored"))
                    .note(None, "a generic body may store its `T` (in a field, an array, a `box`), and a view can't be stored: it lives only in parameters, locals and temporaries");
                // One of klc's borrowing iterators (milestone LT2, LT2u): no
                // program main compiles or refuses has one.
                if self.holds_views_iter(t, 0) {
                    // (Milestone LT3b, M2, LD463: only signatures Kl takes.)
                    let defs = self.defs();
                    let storable = |x: &Type| storable_arg(x, &defs).is_ok();
                    let collect = "collect the values and pass an owning iterator (`xs.into_iter()`)";
                    let h = if self.lib_callee.get() { collect.to_string() } else { crate::types::iter_fn_help(t, &defs, &storable).unwrap_or_else(|| collect.to_string()) };
                    // (Milestone LT2u: a read-only one is taken; what is left is
                    // a writable view, LT2w's, or klc's templates outside its set.)
                    let note = if crate::check::plainargs::pva_writable(t, &defs) {
                        "a writable view (`iter_mut()`'s) reaches klc's own adapters and consumers only: a generic function or type of yours doesn't take one yet (plan §38.38, LT2w)"
                    } else {
                        "klc's borrowing iterators reach klc's adapters, consumers and your generic code, but not klc's other templates yet (plan §38.37, LD617)"
                    };
                    d.note(None, note).help(h)
                } else {
                    d.help(help)
                }
            }
        };
        diags.push(d);
        false
    }

    /// Does `t` hold an instance of one of LT2's library types (`Iter`,
    /// `IterMut`, `Bytes`, `Copied`, `Cloned`), at any depth of type
    /// arguments?
    fn holds_views_iter(&self, t: &Type, depth: usize) -> bool {
        if depth > 16 {
            return false;
        }
        match t {
            Type::Struct(id) => {
                let s = &self.structs[*id];
                let tm = s.inst.as_ref().map_or(*id, |(tm, _)| *tm);
                let name = &self.structs[tm].name;
                (name.strip_prefix("$iter.").is_some_and(|n| crate::jlib::V_TYPES.contains(&n))) || s.inst.as_ref().is_some_and(|(_, args)| args.iter().any(|a| self.holds_views_iter(a, depth + 1)))
            }
            Type::Tagged(id) => self.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().any(|a| self.holds_views_iter(a, depth + 1))),
            Type::Ptr(e, _) | Type::Slice(e, _) | Type::Dyn(e) | Type::Array(e, _) => self.holds_views_iter(e, depth + 1),
            _ => false,
        }
    }

    /// The type `Option<T>` or `Result<T, E>` (written at `span`), made
    /// once per instantiation (`Enums::intern`). An argument may be any
    /// value type; a `Result` can't hold both an owner and a view (it
    /// would be both: moved, and live only where views may).
    pub fn generic(&self, b: Builtin, args: Vec<Type>, span: Span, diags: &mut Diags) -> Type {
        // Whether an argument owns memory needs its fields: before the
        // structs and enums are resolved, the check waits (`mixed_later`).
        if !self.layouts_ready {
            self.pending_mixed.borrow_mut().push((Some(b), args.clone(), span));
        } else if self.mixed(Some(b), &args, span, diags) {
            return Type::Error;
        }
        // `Result<(), E>` (milestone S); never `!`, which has no value.
        if let Some(t) = args.iter().find(|t| matches!(t, Type::Never)) {
            diags.error(span, format!("`{}` can't hold {}", b.name(), self.show(t)));
            return Type::Error;
        }
        // (Made for milestone J's library regions: `Enums::j_ctx`.)
        let j = self.in_j_region(span) && !self.enums.j_ctx.replace(true);
        let id = self.enums.intern(b, args, &self.structs, &self.params);
        if j {
            self.enums.j_ctx.set(false);
        }
        Type::Tagged(id)
    }

    /// A new call id (milestone LT2, plan §38.29.13.1, LD249): one for each
    /// `H::Call` and `H::DynCall` the checker makes.
    pub fn call_id(&self) -> crate::hir::CallId {
        let n = self.call_ids.get() + 1;
        self.call_ids.set(n);
        crate::hir::CallId(n)
    }

    /// Is `span` in one of milestone J's library regions (plan §30.7)?
    pub fn in_j_region(&self, span: Span) -> bool {
        self.mods.j_regions.iter().any(|&(lo, hi)| lo <= span.lo && span.lo < hi)
    }

    /// The tuple type of `elems` (milestone Q), made once per list of
    /// element types (`Structs::tuple`). It can't hold both an owner and a
    /// view, as a `Result` can't.
    pub fn tuple(&self, elems: Vec<Type>, span: Span, diags: &mut Diags) -> Type {
        if !self.layouts_ready {
            self.pending_mixed.borrow_mut().push((None, elems.clone(), span));
        } else if self.mixed(None, &elems, span, diags) {
            return Type::Error;
        }
        Type::Struct(self.structs.tuple(elems, &self.enums, &self.params))
    }

    /// Report a `b<args>` (written at `span`) that holds both an owner and
    /// a view; `b` None: a tuple of `args` (milestone Q).
    fn mixed(&self, b: Option<Builtin>, args: &[Type], span: Span, diags: &mut Diags) -> bool {
        let defs = self.defs();
        let owner = args.iter().find(|t| crate::types::owns(t, &defs));
        let viewer = args.iter().find(|t| crate::types::view_like(t, &defs));
        let (Some(o), Some(v)) = (owner, viewer) else { return false };
        // An owning view value (milestone LT-S, rule 6: an owning view
        // struct, a rule 1 owner): the aggregate holding it is one too, moved
        // and dropped as an owner, its loans followed as a view's.
        if args.iter().any(|t| crate::types::owning_view_value(t, &defs)) && !args.iter().any(|t| crate::types::view_instance(t, &defs)) {
            return false;
        }
        // A view instance that is an owner itself (an iterator adapter
        // holding a view closure, milestone V-a; the built tools review's
        // MINOR 2): said once, as V-a's mixed rule says it.
        if let Some(both) = args.iter().find(|t| crate::types::owns(t, &defs) && crate::types::view_instance(t, &defs)) {
            let what = match b {
                None => "a tuple".to_string(),
                Some(Builtin::Option) => "an `Option`".to_string(),
                Some(b) => format!("a `{}`", b.name()),
            };
            let iter = crate::types::is_iterator(both, &defs);
            // (A value holding no closure, a type of yours given a plain view
            // with an owner field, `H<str>` (milestone LT2u, NIT 4 of the fix
            // round 2 check): its own words, no closure.)
            let mut cs = Vec::new();
            crate::types::held_closures(both, &defs, &mut cs);
            let error = Diag::error(span, format!("{what} can't hold {}, which is both an owner and a view: `{}`", if iter { "this iterator" } else { "this value" }, self.show(both)));
            diags.push(if cs.is_empty() {
                error.note(None, "it owns memory and holds a view; a tuple, `Option` or `Result` can't be both").help("keep it in a local variable of its own, or hold owners (a String) or indexes instead of the views")
            } else {
                error
                    .note(None, if iter { "an iterator is an owner (it moves), and one holding a closure that holds a view is a view too; a tuple, `Option` or `Result` can't be both" } else { "it owns memory and holds a closure that holds a view; a tuple, `Option` or `Result` can't be both" })
                    .help("use it where it is made (`.sum()`, a `for` loop), or give its closure what it needs by value (`move`)")
            });
            return true;
        }
        let Some(b) = b else {
            diags.push(
                Diag::error(span, format!("a tuple can't hold both an owner ({}) and a view ({})", self.show(o), self.show(v)))
                    .note(None, "a tuple holding an owner is an owner (it moves), and one holding a view is a view (it lives only in parameters, locals and temporaries); one type can't be both")
                    .help("make the view an owner (a String instead of a str), or return an index instead of the view"),
            );
            return true;
        };
        diags.push(
            Diag::error(span, format!("a `{}` can't hold both an owner ({}) and a view ({})", b.name(), self.show(o), self.show(v)))
                .note(None, "an `Option` or `Result` holding an owner is an owner (it moves), and one holding a view is a view (it lives only in parameters, locals and temporaries); one type can't be both")
                .help("make the error an owner too (a String, an enum of codes), or return an index instead of the view"),
        );
        true
    }

    /// The `Option`s and `Result`s written before the structs' and enums'
    /// fields were known, checked now that they are.
    fn mixed_later(&self, diags: &mut Diags) {
        let pending = std::mem::take(&mut *self.pending_mixed.borrow_mut());
        for (b, args, span) in pending {
            self.mixed(b, &args, span, diags);
        }
    }

    /// The name of a struct or enum (its key).
    pub fn owner_name(&self, o: Owner) -> &str {
        match o {
            Owner::Struct(id) => &self.structs[id].name,
            Owner::Enum(id) => &self.enums[id].name,
        }
    }

    /// The name users see for function `id` (`shown`).
    pub fn func_name(&self, id: FuncId) -> String {
        shown(&self.funcs[id].key)
    }

    /// Where a type or device name is declared, if it is a struct, an enum
    /// or a device (they share one namespace).
    fn type_span(&self, n: &str) -> Option<Span> {
        match (self.struct_ids.get(n), self.enum_ids.get(n), self.device_ids.get(n)) {
            (Some(&id), _, _) => Some(self.struct_spans[id]),
            (_, Some(&id), _) => Some(self.enum_spans[id]),
            (_, _, Some(&id)) => Some(self.device_spans[id]),
            // A trait (milestone W) shares the namespace of types.
            _ => self.trait_ids.get(n).map(|t| self.traits.defs[t.0].span),
        }
    }
}

/// The struct or enum a value of type `t` is, or points to (through a
/// view, a box or a raw pointer, or a view of a box).
pub fn owner_of(t: &Type) -> Option<Owner> {
    match t {
        Type::Struct(id) => Some(Owner::Struct(*id)),
        Type::Enum(id) | Type::Tagged(id) => Some(Owner::Enum(*id)),
        Type::Ptr(inner, _) => match &**inner {
            Type::Struct(id) => Some(Owner::Struct(*id)),
            Type::Enum(id) | Type::Tagged(id) => Some(Owner::Enum(*id)),
            // A view of a box (`*box T`): the box's.
            Type::Ptr(b, View::Own) => match &**b {
                Type::Struct(id) => Some(Owner::Struct(*id)),
                Type::Enum(id) | Type::Tagged(id) => Some(Owner::Enum(*id)),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// The word after `*` or `[]`.
/// `*raw dyn T` or `[]dyn T` (milestone Y, YD1).
#[track_caller]
fn dyn_pointer_kind(span: Span) -> Diag {
    Diag::error(span, "a trait object is `box dyn`, `*dyn` or `*const dyn`")
        .note(None, "a raw pointer and a slice point to values of one known type; a trait object is a pointer and a table of methods")
}

fn view(kw: ViewKw) -> View {
    match kw {
        ViewKw::Plain => View::Mut,
        ViewKw::Const => View::Const,
        ViewKw::Raw => View::Raw,
    }
}

/// The note every "a view can't be stored here" error ends with.
/// Does type `t` name a view struct anywhere (an array's, a box's element:
/// a field the storage rules refuse, whose error comes before E0392's;
/// Vbf-17)?
fn mentions_view_struct(t: &Type, d: &crate::types::Defs) -> bool {
    match t {
        _ if crate::types::view_struct(t, d) => true,
        Type::Array(e, _) | Type::Ptr(e, _) | Type::Slice(e, _) | Type::Dyn(e) => mentions_view_struct(e, d),
        Type::Struct(id) if d.structs[*id].tuple => d.structs[*id].fields.iter().any(|(_, f)| mentions_view_struct(f, d)),
        Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, a)| a.iter().any(|x| mentions_view_struct(x, d))),
        _ => false,
    }
}

/// A raw pointer (or raw slice) to a value holding a view struct, refused
/// (milestone V-b, plan §37.2's rule 2, Vbf-10, Vbf-13).
#[track_caller]
pub fn raw_view_struct(shown: &str, span: Span) -> Diag {
    Diag::error(span, format!("a raw pointer can't point to {}: it holds views, which a raw pointer would let outlive what they view", a_code(shown)))
        .note(None, "a view struct lives only in locals, parameters and temporaries, where the compiler checks that its views don't outlive what they view")
        .help("keep indexes into the text, or a String, in what the raw pointer points to")
}

/// The help of an unmarked struct's or enum's refusal of a view (milestone
/// V-b, plan §37.3.2, VB26): mark it, with the quick fix that does.
pub fn mark_help(d: Diag, kw: &str, name: &crate::ast::Ident, generics: &[crate::ast::GenericParam]) -> Diag {
    let fix = match generics.first() {
        Some(g0) => (Span { lo: g0.span.lo, hi: g0.span.lo }, "'a, ".to_string()),
        None => (Span { lo: name.span.hi, hi: name.span.hi }, "<'a>".to_string()),
    };
    let ps: Vec<&str> = generics.iter().map(|g| g.name.name.as_str()).collect();
    let marked = if ps.is_empty() { "<'a>".to_string() } else { format!("<'a, {}>", ps.join(", ")) };
    d.help(format!("to hold views, mark the {kw}: `{kw} {}{marked} {{ .. }}`", name.name)).fix(format!("mark `{}` as holding views", name.name), vec![fix])
}

thread_local! {
    /// `one_input` of a trait's method (milestone LT1): no help naming a
    /// lifetime, which a trait's method can't take yet.
    pub static NO_LT_HELP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The lifetimes declared around the function whose one-input rule is
    /// checked (milestone LT3b, M7, LD469): LD139's help declares another.
    pub static LT_TAKEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub const VIEW_STORAGE_NOTE: &str = "views (`*T`, `[]T` and their `const` forms) live only in parameters, local variables and temporaries, so the compiler can check that none outlives what it views; store an index, an owner (`box T`, `box []T`, `[dyn]T`, String), or a raw pointer (`*raw T`, used in `unsafe`)";

impl Globals {
    /// The one-input rule: a function (`what`) may return a view only when
    /// exactly one of its parameters is a view (the result views what that
    /// argument views), or a static `str` when none is. Reports a result
    /// type (at `span`) that breaks it.
    ///
    /// For a function (`refined`), a view parameter counts only when the
    /// returned view could view something in what it views (a `*i64`
    /// out-parameter can't be what a `str` result views). A function type
    /// counts every view parameter (its structs may not be laid out yet).
    /// `t` as Kl writes it with `'a` at each view position (milestone LT1,
    /// LD139's help): `*'a const i64`, `str<'a>`, `Option<*'a T>`, `L<'a>`;
    /// a `str` in storage (behind a view, an element) stays static.
    pub fn lt_text(&self, t: &Type, storage: bool) -> String {
        let d = self.defs();
        let elem = |e: &Type| if **&e == Type::Str { "str".to_string() } else { self.lt_text(e, true) };
        match t {
            Type::Str if storage => "str".to_string(),
            Type::Str => "str<'a>".to_string(),
            Type::Ptr(e, v @ (View::Mut | View::Const)) => format!("*'a {}{}", if *v == View::Const { "const " } else { "" }, elem(e)),
            Type::Slice(e, v @ (View::Mut | View::Const)) => format!("[]'a {}{}", if *v == View::Const { "const " } else { "" }, elem(e)),
            Type::Dyn(e) => format!("[dyn]{}", elem(e)),
            Type::Array(e, n) => format!("[{n}]{}", elem(e)),
            Type::Struct(id) if d.structs[*id].tuple => {
                let fs: Vec<String> = d.structs[*id].fields.iter().map(|(_, f)| self.lt_text(f, false)).collect();
                if fs.len() == 1 { format!("({},)", fs[0]) } else { format!("({})", fs.join(", ")) }
            }
            Type::Tagged(id) if d.enums[*id].generic.is_some() => {
                let (b, args) = d.enums[*id].generic.as_ref().unwrap();
                let name = match b {
                    crate::types::Builtin::Option => "Option",
                    crate::types::Builtin::Result => "Result",
                };
                format!("{name}<{}>", args.iter().map(|a| self.lt_text(a, false)).collect::<Vec<_>>().join(", "))
            }
            _ if crate::types::view_struct(t, &d) => {
                let shown = self.show(t).to_string();
                // (Milestone LT1b-2: a declaration of two lifetimes takes
                // both, here the one named.)
                let key = match t {
                    Type::Struct(id) => Some(regions::DeclKey::Struct(d.structs[*id].inst.as_ref().map_or(*id, |x| x.0))),
                    Type::Tagged(id) | Type::Enum(id) => Some(regions::DeclKey::Enum(d.enums[*id].inst.as_ref().map_or(*id, |x| x.0))),
                    _ => None,
                };
                let lts = if key.is_some_and(|k| self.lt_leaves.contains_key(&k)) { "'a, 'a" } else { "'a" };
                match shown.find('<') {
                    Some(k) => format!("{}<{lts}, {}", &shown[..k], &shown[k + 1..]),
                    None => format!("{shown}<{lts}>"),
                }
            }
            _ => self.show(t).to_string(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn one_input(&self, params: &[Type], ret: &Type, span: Span, what: &str, names: Option<&[String]>, refined: bool, diags: &mut Diags) {
        let defs = self.defs();
        if !crate::types::view_like(ret, &defs) {
            return;
        }
        let views: Vec<usize> = if refined {
            crate::types::view_sources(params, ret, &defs).unwrap_or_default()
        } else {
            (0..params.len()).filter(|&i| crate::types::view_like(&params[i], &defs)).collect()
        };
        let r = self.show(ret);
        let rule = "a function may return a view only when exactly one of its parameters is a view that it could view (one whose target holds, or is, what the result points at): the result then views what that argument views (with none, it may return only a static str)";
        let msg = match views.len() {
            1 => return,
            0 if only_strs(ret, &defs) => return,
            0 => format!("{what} returns a view ({r}), but has no view parameter for it to view"),
            n => {
                let list = match names {
                    Some(ns) => format!(" ({})", views.iter().map(|&i| format!("`{}`", ns[i])).collect::<Vec<_>>().join(", ")),
                    None => String::new(),
                };
                format!("{what} returns a view ({r}), but has {n} view parameters it could view{list}: callers couldn't tell which one the result views")
            }
        };
        // (An owner holding views is a view, milestone LT-S: the owners named
        // below would be one too.)
        let fix = if crate::types::lts_owner(ret, &defs) || (crate::types::owning_view_value(ret, &defs) && !crate::types::view_struct(ret, &defs)) {
            "return an index (or several), an owner holding no views (a String, a `[dyn]` of indexes), or split the function so that one view parameter is left"
        } else {
            "return an index (or several), an owner (a `box T`, a `[dyn]T`, a String), or a copy of the value; or split the function so that one view parameter is left"
        };
        let mut d = Diag::error(span, msg).note(None, rule).note(None, fix);
        // (Milestone LT1: a function's own result may name its lifetime.)
        if views.len() > 1 && refined && !NO_LT_HELP.with(|c| c.get()) {
            let f = what.trim_matches('`');
            let f = f.rsplit(['.', ':']).next().unwrap_or(f);
            // (Every view position of a parameter the result may view, and of
            // the result, gets `'a`; LT1f-3.)
            let ps: Vec<String> = match names {
                Some(ns) => (0..params.len().min(ns.len())).map(|i| if views.contains(&i) { format!("{}: {}", ns[i], self.lt_text(&params[i], false)) } else { format!("{}: {}", ns[i], self.show(&params[i])) }).collect(),
                None => Vec::new(),
            };
            let generic = params.iter().chain([ret]).any(|t| crate::types::has_param(t, &self.defs()));
            let gens = if generic { "<'a, ..>" } else { "<'a>" };
            let help = format!("`fn {f}{gens}({}) -> {}`", ps.join(", "), self.lt_text(ret, false));
            // A lifetime nothing around declares (milestone LT3b, M7,
            // LD469): not the `impl`'s `'a` (Rust's E0496).
            let taken = LT_TAKEN.with(|c| c.borrow().clone());
            let help = match (b'a'..=b'z').map(|c| (c as char).to_string()).find(|n| !taken.contains(n)) {
                Some(n) if n != "a" => rename_lifetime(&help, "a", &n),
                _ => help,
            };
            d = d.help(format!("or name the lifetime the result lives for, on the result and on the parameters it may view: {help}"));
        }
        diags.push(d);
    }

    /// Report a view type `t` (written at `span`) in a storage position
    /// (`what`: "an array's elements"). A `str` may be stored (a static
    /// string there).
    pub fn no_view_in(&self, t: &Type, span: Span, what: &str, diags: &mut Diags) -> bool {
        if !self.valueless(t, span, what, diags) {
            return false;
        }
        if !crate::types::view_like(t, &self.defs()) || *t == Type::Str {
            return true;
        }
        let d = if crate::types::owning_view_value(t, &self.defs()) && !crate::types::view_struct(t, &self.defs()) {
            // An owner holding views (milestone LT-S, rule 2): it lives
            // where views live, in locals, parameters, results and marked
            // structs' fields.
            Diag::error(span, format!("{what} can't be {}: it holds views, so it lives only where views live", crate::names::a_code(&self.show(t).to_string())))
                .note(None, "an owner holding views is a view itself: it lives only in parameters, local variables, temporaries and marked structs' fields, so the compiler can check that none outlives what it views")
                .help("keep it in a local variable (or a marked struct's field), or store owners (a String) or indexes instead of the views")
        } else if t.is_view() {
            Diag::error(span, format!("{what} can't be a view ({})", self.show(t))).note(None, VIEW_STORAGE_NOTE)
        } else if crate::types::view_struct(t, &self.defs()) {
            // A view struct (milestone V-b, plan §37.3.3): a view wherever
            // it goes.
            Diag::error(span, format!("{what} can't be a view ({})", self.show(t))).note(None, VIEW_STORAGE_NOTE).help("keep indexes into the text, or a String")
        } else if crate::types::is_tuple(t, &self.defs()) {
            // A tuple holding a view (milestone Q).
            Diag::error(span, format!("{what} can't be the tuple {}: it holds a view, so it is a view itself", self.show(t)))
                .note(None, VIEW_STORAGE_NOTE)
                .help("store a struct instead (its str fields hold static strings), or indexes instead of the views")
        } else {
            // An `Option` or `Result` holding a view (milestone O).
            Diag::error(span, format!("{what} can't be {}: it holds a view, so it is a view itself", a_type(&self.show(t).to_string())))
                .note(None, VIEW_STORAGE_NOTE)
                .help("store an `Option` of an index or of an owner instead (`Option<i64>`, `Option<String>`)")
        };
        diags.push(d);
        false
    }
}

impl Globals {
    /// Is module `atomic` klc's library (not a program's own `atomic.kl`,
    /// which hides it from milestone X on)?
    pub fn atomic_library(&self) -> bool {
        self.mods.list.iter().any(|m| m.builtin && m.name == "atomic")
    }

    /// The module of klc's library `os` (milestone S), if the program uses
    /// it: a file os.kl of the program's own is another module.
    pub fn os_module(&self) -> Option<usize> {
        self.mods.list.iter().position(|m| m.builtin && m.name == "os")
    }

    /// The module of klc's library `process` (SH0), if the program uses it.
    pub fn process_module(&self) -> Option<usize> {
        self.mods.list.iter().position(|m| (m.builtin || m.own_library) && m.name == "process")
    }

    /// `no_view_in` for an owner's element type (milestone LT-S, rule 1,
    /// plan §38.5.11): an owner may hold views (`[dyn]S`, `[2]S`, `box S`,
    /// `[dyn]*[dyn]i64`), but no view closure or V-a view instance (LD62),
    /// and a bare `str` is static storage, as on main.
    pub fn no_view_in_owner(&self, t: &Type, span: Span, what: &str, diags: &mut Diags) -> bool {
        if crate::types::lts_elem(t, &self.defs()) {
            // (Not yet known for good while the fields are resolved: asked
            // again after them, step 2b'.)
            if let Some(v) = self.owner_rechecks.borrow_mut().as_mut() {
                v.push((t.clone(), span, what.to_string()));
            }
            return self.valueless(t, span, what, diags);
        }
        self.no_view_in(t, span, what, diags)
    }

    /// Report `()` or `!` (milestone S) where a value is kept or passed
    /// (`what`: "a parameter", "the field `P.x`"): `()` has nothing to
    /// keep, and `!` is only a function's result. They stand as a
    /// function's result, `()` also as a local's type and in `Option` and
    /// `Result` (`Result<(), E>`).
    #[track_caller]
    pub fn valueless(&self, t: &Type, span: Span, what: &str, diags: &mut Diags) -> bool {
        let d = match t {
            Type::Unit => Diag::error(span, format!("{what} can't be (): it holds nothing"))
                .note(None, "`()` is the type of a function that returns nothing; its one value, `()`, needs no storage")
                .help("leave it out (`Result<(), E>` and `Option<()>` hold it where a value is needed)"),
            Type::Never => Diag::error(span, format!("{what} can't be !: `!` is only a function's result type"))
                .note(None, "`-> !` says that a function never returns (as `os.exit`); there is no value of type `!`"),
            _ => return true,
        };
        diags.push(d);
        false
    }
}

/// A type's name with its article: "an Option<str>", "a Result<...>".
pub fn a_type(t: &str) -> String {
    // (`u8` is said "you eight": a u8.)
    let an = t.starts_with(['A', 'E', 'I', 'O', 'U', 'a', 'e', 'i', 'o', 'u']) && !t.strip_prefix('u').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    format!("{} {t}", if an { "an" } else { "a" })
}

/// What a `*Formatter` is for (milestone W's review, core B-2), the note of
/// every refusal of one held in another value.
pub const FORMATTER_USE: &str = "a `fmt`'s `f` is only written to (`f.write(...)`, `f.write_debug(...)`) or passed on to a `*Formatter` parameter (another value's `fmt`)";

/// Is `t` a view of the prelude's `Formatter`, `*Formatter` or `*const
/// Formatter` (milestone X)?
pub fn formatter_view(t: &Type) -> bool {
    matches!(t, Type::Ptr(e, View::Mut | View::Const) if **e == Type::Formatter)
}

/// The type a pointer type points to, or a slice type's elements.
fn elem_of(t: &Type) -> &Type {
    match t {
        Type::Ptr(e, _) | Type::Slice(e, _) => e,
        _ => t,
    }
}

/// A type's name in backquotes with its article: "an `Option<T>`", "a
/// `T`". A one-letter name (a type parameter's) is said as its letter: "an
/// `E`", "an `S`", "a `U`".
pub fn a_code(t: &str) -> String {
    let an = match t.as_bytes() {
        [c] if c.is_ascii_uppercase() => b"AEFHILMNORSX".contains(c),
        // "an `f64`" (said "eff sixty-four").
        _ if t == "f64" => true,
        _ => a_type(t).starts_with("an "),
    };
    format!("{} `{t}`", if an { "an" } else { "a" })
}

/// Text `s` with each lifetime `'from` written `'to` (milestone LT3b,
/// M7): not inside a longer name (`'ab`).
fn rename_lifetime(s: &str, from: &str, to: &str) -> String {
    let pat = format!("'{from}");
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(&pat) {
        let after = &rest[i + pat.len()..];
        out.push_str(&rest[..i]);
        if after.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            out.push_str(&pat);
        } else {
            out.push('\'');
            out.push_str(to);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Is every view a value of type `t` holds a `str` (so that, from a
/// function with no view parameter, it may be static)?
fn only_strs(t: &Type, d: &Defs) -> bool {
    match t {
        Type::Str => true,
        Type::Tagged(id) => d.enums[*id].generic.as_ref().is_some_and(|(_, args)| args.iter().all(|a| !crate::types::view_like(a, d) || only_strs(a, d))),
        _ => false,
    }
}

/// The module (`use NAME;`) whose text holds `sp`; None for the program's.
pub fn library_of(module: &ast::Module, sp: Span) -> Option<&str> {
    match module.mods.at(sp.lo) {
        0 => None,
        m => Some(module.mods.list[m].name.as_str()),
    }
}

/// Name `n`, defined at `at`, was defined before at `prev`: the error
/// `msg` at `at`, with `note` at `prev`. Only devices, which are global,
/// can clash across modules: when one of the two comes from a module and
/// the other from the program, the error is at the program's, the one its
/// author can rename, whichever came first.
#[track_caller]
fn twice(module: &ast::Module, at: Span, prev: Span, n: &str, msg: String, note: &str) -> Diag {
    let (mine, lib, theirs) = match (library_of(module, at), library_of(module, prev)) {
        (Some(lib), None) => (prev, lib, at),
        (None, Some(lib)) => (at, lib, prev),
        _ => return Diag::error(at, msg).note(Some(prev), note),
    };
    Diag::error(mine, format!("`{n}` is already defined by `use {lib};`"))
        .note(Some(theirs), format!("`use {lib};` defines `{n}` here"))
        .note(None, "a device is visible in every module, so its name can't be used for anything else: rename yours")
}

/// An item's own name: its key without the module (`log.print` is
/// `print`).
fn bare(key: &str) -> &str {
    key.split_once('.').map_or(key, |(_, n)| n)
}

fn is_builtin_type(n: &str) -> bool {
    IntTy::from_name(n).is_some() || matches!(n, "bool" | "f64" | "str" | "String") || Builtin::from_name(n).is_some()
}

/// `Some`, `None`, `Ok` or `Err`, the built-in enums' variants, which are
/// written bare (milestone O): the built-in enum the name is a variant of.
pub fn builtin_variant(n: &str) -> Option<Builtin> {
    crate::types::BUILTIN_VARIANTS.iter().find(|(v, _, _)| *v == n).map(|(_, b, _)| *b)
}

/// An item's key, if it has one.
fn item_key(item: &Item) -> Option<&str> {
    Some(match item {
        Item::Fn(f) => &f.name.name,
        Item::Struct(s) => &s.name.name,
        Item::Enum(e) => &e.name.name,
        Item::Global(g) => &g.name.name,
        Item::Trait(t) => &t.name.name,
        _ => return None,
    })
}

/// `self` and `Self` name nothing but a method's receiver and an `impl`
/// block's type (milestone R): no item, field, variant or method may take
/// them, so `self.x` in a method and `Self { ... }` mean one thing.
fn reserved_names(module: &ast::Module, diags: &mut Diags) {
    let mut bad: Vec<(Span, String, &str)> = Vec::new();
    let mut check = |id: &ast::Ident, what: &'static str, n: &str| {
        // A variant or field named `None` is written qualified (`E.None`,
        // `p.None`), so it means one thing.
        let variant = builtin_variant(n).is_some() && !matches!(what, "a variant" | "a field" | "a method");
        // The bounds' names are W's prelude traits' (milestone U, D24).
        let bound = Bound::from_name(n).is_some() && !matches!(what, "a variant" | "a field" | "a method");
        if n == "self" || n == "Self" || variant || bound {
            bad.push((id.span, n.to_string(), what));
        }
    };
    for item in &module.items {
        // The prelude's own (milestone W) declares the bounds' traits.
        if let Some((m, _)) = item_key(item).and_then(|k| k.split_once('.'))
            && crate::modules::internal(m)
        {
            continue;
        }
        match item {
            Item::Trait(t) => check(&t.name, "a trait", bare(&t.name.name)),
            Item::Impl(_) => {}
            Item::Fn(f) => {
                let n = f.name.name.rsplit("::").next().unwrap_or(&f.name.name);
                check(&f.name, if f.method.is_some() { "a method" } else { "a function" }, bare(n));
            }
            Item::Struct(st) => {
                check(&st.name, "a struct", bare(&st.name.name));
                st.fields.iter().for_each(|f| check(&f.name, "a field", &f.name.name));
            }
            Item::Enum(e) => {
                check(&e.name, "an enum", bare(&e.name.name));
                e.variants.iter().for_each(|v| check(&v.name, "a variant", &v.name.name));
            }
            Item::Global(g) => check(&g.name, "a variable", bare(&g.name.name)),
            Item::Device(d) => check(&d.name, "a device", &d.name.name),
            Item::Interrupt(_) | Item::Every(_) => {}
        }
    }
    for (span, n, what) in bad {
        let why = match builtin_variant(&n) {
            Some(b) => format!("it is a variant of the built-in `{}`, written bare (`{n}`)", b.name()),
            // A trait's (milestone W's review, T19: U's words stay for
            // what U refused, a struct, an enum, a function, a variable).
            None if Bound::from_name(&n).is_some() && what == "a trait" => format!("the prelude has a trait `{n}`, which every file sees"),
            None if Bound::from_name(&n).is_some() => "it is the name of a bound (a trait from milestone W on)".to_string(),
            None if n == "self" => "it is a method's receiver".to_string(),
            None => "it names the type of an `impl` block".to_string(),
        };
        diags.push(Diag::error(span, format!("`{n}` can't name {what}: {why}")).help("pick another name"));
    }
}

pub fn collect(module: &ast::Module, opts: CheckOptions, diags: &mut Diags) -> Globals {
    reserved_names(module, diags);
    let mut g = Globals {
        structs: Structs::default(),
        struct_ids: HashMap::new(),
        struct_spans: Vec::new(),
        enums: Enums::default(),
        enum_ids: HashMap::new(),
        enum_spans: Vec::new(),
        devices: Vec::new(),
        device_ids: HashMap::new(),
        device_spans: Vec::new(),
        regs: Vec::new(),
        funcs: Vec::new(),
        func_ids: HashMap::new(),
        methods: HashMap::new(),
        main: None,
        main_err: None,
        globals: Vec::new(),
        global_ids: HashMap::new(),
        broken: module.broken.clone(),
        consts: RefCell::new(Vec::new()),
        const_stack: RefCell::new(Vec::new()),
        const_pre: RefCell::new(Vec::new()),
        opts,
        layouts_ready: false,
        early_consts: RefCell::new(Vec::new()),
        length_errors: RefCell::new(Vec::new()),
        mods: module.mods.clone(),
        linux_lib: RefCell::new(Vec::new()),
        linux_calls: RefCell::new(Vec::new()),
        pending_mixed: RefCell::new(Vec::new()),
        texts: Vec::new(),
        where_spans: Vec::new(),
        own_list: Vec::new(),
        index_calls: RefCell::new(Vec::new()),
        call_ids: std::cell::Cell::new(0),
        admitted: RefCell::new(Default::default()),
        f8: Default::default(),
        f8_forms: Default::default(),
        f8_written: Default::default(),
        f8_sig: Default::default(),
        owner_rechecks: RefCell::new(None),
        lib_callee: std::cell::Cell::new(false),
        lt_leaves: HashMap::new(),
        proj_stops: Vec::new(),
        names_cache: RefCell::new(HashMap::new()),
        params: Vec::new(),
        impl_params: HashMap::new(),
        expansion_edges: RefCell::new(Vec::new()),
        closure_funcs: RefCell::new(Vec::new()),
        closure_dead: RefCell::new(Vec::new()),
        obligations: RefCell::new(Vec::new()),
        closure_stmts: RefCell::new(HashMap::new()),
        lt_cuts: module.lt_cuts.clone(),
        view_obligations: RefCell::new(Vec::new()),
        proj_roots: RefCell::new((0, HashMap::new())),
        proj_children: (0, HashMap::new()),
        bound_args: RefCell::new((0, 0, std::collections::HashSet::new())),
        local_on: (Vec::new(), usize::MAX),
        dyn_pending: RefCell::new(Vec::new()),
        headers_ready: false,
        traits: crate::types::Traits::default(),
        trait_ids: HashMap::new(),
        impl_ids: HashMap::new(),
        asserted: Vec::new(),
        missing: Vec::new(),
        bound_refs: HashMap::new(),
        bound_spans: HashMap::new(),
        const_exprs: Vec::new(),
    };
    // Instances of generic types made before the templates' fields are
    // known get theirs after step 2b (milestone U).
    *g.structs.deferred.borrow_mut() = Some(Vec::new());
    *g.enums.deferred.borrow_mut() = Some(Vec::new());

    // 0. klc's `os` library is for Linux (milestone S).
    if opts.baremetal
        && let Some(os) = g.os_module()
    {
        // (A klc library's own `use os;`, `process`'s, isn't the program's to be told of.)
        for m in g.mods.list.iter().filter(|m| !m.builtin) {
            for (_, _, span) in m.uses.iter().filter(|(n, id, _)| n == "os" && *id == Some(os)) {
                diags.push(
                    Diag::error(*span, "module `os` is for programs under Linux, and this one is built for bare metal (klausscpu-none)")
                        .note(None, "on bare metal there is no operating system: no arguments, files, environment or exit status")
                        .help("for the UART (input and output), `use uart;`; or build with `--target klausscpu-linux`"),
                );
            }
        }
    }

    if opts.baremetal { baremetal_family_uses(&g, diags); } // 0b. klc's `process` library is for Linux too (SH0); `fs` and `child` too (SH6a, at the end of the file).
    if opts.baremetal
        && let Some(pm) = g.process_module()
    {
        for m in g.mods.list.iter().filter(|m| !m.builtin) {
            for (_, _, span) in m.uses.iter().filter(|(n, id, _)| n == "process" && *id == Some(pm)) {
                diags.push(
                    Diag::error(*span, "module `process` is for programs under Linux, and this one is built for bare metal (klausscpu-none)")
                        .note(None, "on bare metal there is no operating system: no processes to run and no temporary files")
                        .help("build with `--target klausscpu-linux`"),
                );
            }
        }
    }

    // 1. Struct and enum names, so field types and signatures can refer to
    //    any of them. Whether an enum is a tagged union is known from the
    //    syntax, so its type is known from here on.
    let mut struct_decls = Vec::new();
    let mut enum_decls = Vec::new();
    let mut device_decls = Vec::new();
    for item in &module.items {
        let (name, what) = match item {
            Item::Struct(s) => (&s.name, "struct"),
            Item::Enum(e) => (&e.name, "enum"),
            Item::Device(d) => (&d.name, "device"),
            Item::Fn(_) | Item::Global(_) | Item::Interrupt(_) | Item::Every(_) | Item::Trait(_) | Item::Impl(_) => continue,
        };
        let n = &name.name;
        if is_builtin_type(bare(n)) {
            diags.error(name.span, format!("`{}` is a built-in type and can't be redefined", bare(n)));
            g.broken.push(n.clone());
            continue;
        }
        if let Some(prev) = g.type_span(n) {
            diags.push(twice(module, name.span, prev, n, format!("{what} `{n}` is defined twice"), "first defined here"));
            continue;
        }
        match item {
            Item::Struct(s) => {
                let id = g.structs.len();
                let params = declare_params(&mut g, &s.generics, ParamOf::Struct(id), Some(if s.union.is_some() { "a union's" } else { "a struct's" }), diags);
                g.struct_ids.insert(n.clone(), id);
                g.structs.push(StructDef { union: s.union.is_some(), params, views: s.views.is_some(), ..StructDef::plain(n.clone(), Vec::new()) });
                g.struct_spans.push(s.name.span);
                struct_decls.push(s);
            }
            Item::Enum(e) => {
                let tagged = e.variants.iter().any(|v| v.fields.is_some());
                let id = g.enums.len();
                let params = declare_params(&mut g, &e.generics, ParamOf::Enum(id), Some("an enum's"), diags);
                g.enum_ids.insert(n.clone(), id);
                g.enums.push(EnumDef { name: n.clone(), tag: IntTy::I64, variants: Vec::new(), tagged, generic: None, params, inst: None, allow_zero: false, views: e.views.is_some() });
                g.enum_spans.push(e.name.span);
                enum_decls.push(e);
            }
            Item::Device(d) => {
                // Registered now so names collide; resolved after the enums.
                g.device_ids.insert(n.clone(), g.device_spans.len());
                g.device_spans.push(d.name.span);
                device_decls.push(d);
            }
            _ => unreachable!(),
        }
    }

    // 1t. Traits (milestone W): before the functions, whose bounds name
    //     them; then the trait `impl`s, whose functions come next.
    traits::collect_traits(&mut g, module, diags);
    traits::collect_impls(&mut g, module, diags);

    // 1b. Function names (their signatures come in step 4) and top-level
    //     variables, so that the array lengths in types can use constants.
    for item in &module.items {
        if let Item::Fn(f) = item
            && let Some(md) = &f.method
        {
            match &md.trait_ {
                Some(ast::TraitPart::Decl { provided }) => traits::trait_method(&mut g, f, md, *provided, diags),
                Some(ast::TraitPart::Impl { id }) => traits::impl_method(&mut g, f, md, *id, diags),
                None => method_name(&mut g, module, f, md, diags),
            }
            continue;
        }
        if let Item::Fn(f) = item {
            let n = &f.name.name;
            // A module's C function may have a built-in's name (`c.free`,
            // C's free): it is called only qualified, so `free` stays Kl's.
            let c_in_module = matches!(f.abi, ast::FnAbi::Extern(_)) && n.contains('.');
            if BUILTIN_FUNCS.contains(&bare(n)) && !c_in_module {
                let d = Diag::error(f.name.span, format!("`{}` is a built-in function and can't be redefined", bare(n)));
                diags.push(match f.abi {
                    ast::FnAbi::Extern(_) => d.note(None, "a module's `extern fn` may have a built-in's name, since it is called qualified").help(format!("C's `{0}` is `c.{0}` (`use c;`)", bare(n))),
                    _ => d,
                });
                g.broken.push(n.clone());
                continue;
            }
            if let Some(&prev) = g.func_ids.get(n) {
                diags.push(twice(module, f.name.span, g.funcs[prev].span, n, format!("function `{n}` is defined twice"), "first defined here"));
                continue;
            }
            if let Some(&t) = g.trait_ids.get(n) {
                diags.push(twice(module, f.name.span, g.traits.defs[t.0].span, n, format!("`{n}` is already the name of a trait"), "the trait is defined here"));
                continue;
            }
            let library = g.mods.list[g.mods.at(f.name.span.lo)].builtin;
            let intrinsic = crate::attrs::fn_attrs(&f.attrs, library, diags);
            if intrinsic && (f.abi != ast::FnAbi::Intrinsic || f.test.is_some() || !f.body.stmts.is_empty() || f.body.tail.is_some()) {
                diags.error(f.name.span, "an `#[intrinsic]` fn is an ordinary `fn` (perhaps `unsafe`) declared without a body");
            }
            let id = g.funcs.len();
            let generics = declare_params(&mut g, &f.generics, ParamOf::Func(id), None, diags);
            g.func_ids.insert(n.clone(), id);
            g.funcs.push(FnSig {
                regions: None,
                key: n.clone(),
                params: Vec::new(),
                param_names: f.params.iter().map(|p| p.name.name.clone()).collect(),
                ret: Type::Error,
                span: f.name.span,
                abi: f.abi,
                unsafe_: f.unsafe_.is_some(),
                variadic: f.variadic.is_some(),
                method: None,
                test: f.test.is_some(),
                generics,
                impl_generics: 0,
                trait_fn: None,
                recv: None,
                wheres: Vec::new(),
                local_bounds: Vec::new(),
                local_assumptions: Vec::new(),
                t_outlives: Vec::new(),
            });
        }
    }
    traits::impl_methods(&mut g, module, diags);
    globals_names(&mut g, module, diags);
    param_names(&g, diags);

    // A module's type or variable can't take a device's name: devices are
    // visible in every module (the program's own are checked above).
    let mut clash: Vec<(Span, String, &str)> = Vec::new();
    for (key, it) in &g.mods.items {
        if it.module != 0
            && it.kind != "function"
            && let Some(&d) = g.device_ids.get(&it.name)
        {
            clash.push((it.span, key.clone(), it.kind));
            let _ = d;
        }
    }
    clash.sort_by_key(|c| c.0.lo);
    for (span, key, kind) in clash {
        let name = key.split_once('.').map_or(key.as_str(), |(_, n)| n);
        let d = g.device_ids[name];
        diags.push(
            Diag::error(span, format!("the {kind} `{name}` has the name of a device"))
                .note(Some(g.device_spans[d]), format!("the device `{name}` is declared here"))
                .note(None, "devices are visible in every module, so their names can't be used for anything else"),
        );
    }

    // 1c. Enums' tag types and values (their payloads come in step 2b), so
    //     that a constant can use a C-like enum's variant.
    for (id, e) in enum_decls.iter().enumerate() {
        let mut def = enum_def(&g, e, diags);
        def.params = std::mem::take(&mut g.enums[id].params);
        g.enums[id] = def;
    }

    // 2. Field types.
    *g.owner_rechecks.borrow_mut() = Some(Vec::new());
    for (id, s) in struct_decls.iter().enumerate() {
        let mut fields: Vec<(String, Type)> = Vec::new();
        let ps = g.structs[id].params.clone();
        let sc = Scope { params: &ps, self_ty: None, behind_ptr: false };
        // C bitfields (milestone Q2): each field's width, and the unnamed ones.
        let (mut bits, mut pads) = (Vec::new(), Vec::new());
        for f in &s.fields {
            if let (Some((n, _)), "_") = (f.bits, f.name.name.as_str()) {
                let ty = g.resolve_type(&f.ty, diags);
                if let Some(w) = crate::cdata::bit_width(&g, &s.name.name, f, &ty, n, diags) {
                    pads.push((fields.len(), ty, w));
                }
                continue;
            }
            if fields.iter().any(|(n, _)| *n == f.name.name) {
                diags.error(f.name.span, format!("field `{}` is declared twice", f.name.name));
                continue;
            }
            let ty = g.resolve_in(&f.ty, sc, diags);
            // A marked struct's fields may be views (milestone V-b, plan
            // §37.3.2, VB25); an unmarked one's refusal says how.
            let ty = if s.views.is_some() {
                if g.valueless(&ty, f.ty.span, &format!("the field `{}.{}`", s.name.name, f.name.name), diags) { ty } else { Type::Error }
            } else {
                let n = diags.list.len();
                if g.no_view_in(&ty, f.ty.span, &format!("the field `{}.{}`", s.name.name, f.name.name), diags) {
                    ty
                } else {
                    // (Not a union's: a union can't be marked, VB64.)
                    if diags.list.len() > n && s.union.is_none() && crate::types::view_like(&ty, &g.defs()) {
                        let d = diags.list.pop().unwrap();
                        diags.push(mark_help(d, "struct", &s.name, &s.generics));
                    }
                    Type::Error
                }
            };
            let w = f.bits.and_then(|(n, _)| crate::cdata::bit_width(&g, &s.name.name, f, &ty, n, diags));
            bits.push(w);
            fields.push((f.name.name.clone(), if f.bits.is_some() && w.is_none() { Type::Error } else { ty }));
        }
        if bits.iter().all(Option::is_none) {
            bits.clear();
        }
        g.structs[id].bits = bits;
        g.structs[id].pads = pads;
        g.structs[id].fields = fields;
        let repr = crate::attrs::struct_repr(&s.attrs, diags);
        g.structs[id].allow_zero = crate::attrs::allow_zero(&s.attrs, diags);
        // A generic struct's layout depends on its arguments (milestone
        // U, D14): no `#[repr]`, no bitfields, no generic union.
        if !ps.is_empty() {
            let generics = s.generics[0].name.span.to(s.generics[s.generics.len() - 1].span);
            if let Some(at) = s.union {
                diags.push(
                    Diag::error(at.to(generics), format!("a union can't be generic: the layout of `{}` would depend on its type arguments", s.name.name))
                        .note(None, "a union's fields are plain data laid out as C lays them out, fixed when it is declared; a non-generic union may be a type argument"),
                );
            }
            if let Some(f) = s.fields.iter().find(|f| f.bits.is_some()) {
                diags.push(
                    Diag::error(f.bits.unwrap().1, format!("a generic struct can't have bitfields: the layout of `{}` depends on its type arguments", s.name.name))
                        .note(None, "bitfields are laid out as C lays them out, fixed when the struct is declared; a non-generic struct with bitfields may be a type argument"),
                );
                g.structs[id].bits.clear();
                g.structs[id].pads.clear();
            }
            if repr.packed.is_some() || repr.align.is_some() {
                let at = s.attrs.iter().find(|a| a.name.name == "repr").map_or(s.name.span, |a| a.span);
                diags.push(
                    Diag::error(at, format!("a generic struct can't take `#[repr(...)]`: the layout of `{}` depends on its type arguments", s.name.name))
                        .note(None, "a packed or aligned layout is fixed when the struct is declared; a non-generic `#[repr]` struct may be a type argument"),
                );
                continue;
            }
        }
        g.structs[id].packed = repr.packed;
        g.structs[id].align = repr.align;
    }

    // 2b. Enums: the values each variant holds (step 1c skipped the
    //     duplicate variants).
    for (id, e) in enum_decls.iter().enumerate() {
        let mut di = 0;
        let ps = g.enums[id].params.clone();
        let sc = Scope { params: &ps, self_ty: None, behind_ptr: false };
        for (vi, v) in e.variants.iter().enumerate() {
            if e.variants[..vi].iter().any(|x| x.name.name == v.name.name) {
                continue;
            }
            let fields: Vec<Type> = v
                .fields
                .iter()
                .flatten()
                .map(|t| {
                    let ty = g.resolve_in(t, sc, diags);
                    let what = format!("a value of `{}.{}`", e.name.name, v.name.name);
                    // A marked enum's payloads may be views (milestone V-b).
                    if e.views.is_some() {
                        return if g.valueless(&ty, t.span, &what, diags) { ty } else { Type::Error };
                    }
                    let n = diags.list.len();
                    if g.no_view_in(&ty, t.span, &what, diags) {
                        ty
                    } else {
                        if diags.list.len() > n && crate::types::view_like(&ty, &g.defs()) {
                            let d = diags.list.pop().unwrap();
                            diags.push(mark_help(d, "enum", &e.name, &e.generics));
                        }
                        Type::Error
                    }
                })
                .collect();
            g.enums[id].variants[di].fields = fields;
            di += 1;
        }
    }

    // 2b'. Generic types (milestone U): none may give itself ever bigger
    //      type arguments; then the instances made so far get their fields.
    type_expansion(&mut g, &struct_decls, &enum_decls, diags);
    fill_instances(&mut g);
    // An owner's element taken as a rule 1 owner's while the fields were
    // resolved is asked again, now that every field is known (KF15's
    // review, MAJOR 1): `lts_elem(*const S)` walked `S` empty when `S` is
    // the struct being declared or a later one, and answered `true` even
    // if `S` holds a view instance; such an owner is then neither a rule 1
    // owner nor view-like, and its views' loans went untracked. Refused
    // now as with `S` declared first, once per element written.
    let rechecks = g.owner_rechecks.take().unwrap_or_default();
    for (t, span, what) in rechecks {
        if !crate::types::lts_elem(&t, &g.defs()) {
            g.no_view_in(&t, span, &what, diags);
        }
    }

    // 2b''. A marked struct or enum must hold a view (milestone V-b, plan
    //       §37.3.2: Rust's E0392); a union can't be marked.
    {
        let d = g.defs();
        let unmark = |m: &crate::ast::Ident, generics: &[crate::ast::GenericParam]| -> Span {
            match generics.first() {
                Some(g0) => Span { lo: m.span.lo - 1, hi: g0.span.lo },
                None => Span { lo: m.span.lo.saturating_sub(2), hi: m.span.hi + 1 },
            }
        };
        let mut out = Vec::new();
        for (id, s) in struct_decls.iter().enumerate() {
            let Some(m) = &s.views else { continue };
            if s.union.is_some() {
                let mut del = unmark(m, &s.generics);
                if s.generics.is_empty() {
                    del = Span { lo: s.name.span.hi, hi: del.hi };
                }
                out.push(Diag::error(m.span, format!("the union `{}` can't hold views: its fields share their bytes, so klc couldn't tell which view it holds", s.name.name)).note(None, "keep indexes or owners in the union").fix("remove the mark", vec![(del, String::new())]));
                continue;
            }
            // (Not after an error in a field's type: that one is told, NIT.)
            if crate::types::view_targets(&Type::Struct(id), &d).is_empty() && !d.structs[id].fields.iter().any(|(_, t)| t.contains_error() || mentions_view_struct(t, &d)) {
                let mut del = unmark(m, &s.generics);
                if s.generics.is_empty() {
                    del = Span { lo: s.name.span.hi, hi: del.hi };
                }
                // (Milestone LT1b-2: two lifetimes declared, both go.)
                let d2 = if let [a, b] = &s.lifetimes[..] {
                    Diag::error(m.span, format!("`{}` declares `<'{}, '{}>` but holds no view: remove both", s.name.name, a.name.name, b.name.name)).note(None, "a struct's lifetimes are those of the views it holds (its `str` fields, `[]const T`, `*T`, ...); this one has none")
                } else {
                    Diag::error(m.span, format!("`{}` is marked `<'{}>` but holds no view: remove `'{}`", s.name.name, m.name, m.name))
                        .note(None, "the mark says that the struct's `str` fields (or its view fields: `[]const T`, `*T`, ...) may view what it doesn't own; this one has none")
                        .fix("remove the mark", vec![(del, String::new())])
                };
                out.push(d2);
            }
        }
        for (id, e) in enum_decls.iter().enumerate() {
            let Some(m) = &e.views else { continue };
            if crate::types::view_targets(&Type::Tagged(id), &d).is_empty() && !d.enums[id].variants.iter().any(|v| v.fields.iter().any(|t| t.contains_error() || mentions_view_struct(t, &d))) {
                let mut del = unmark(m, &e.generics);
                if e.generics.is_empty() {
                    del = Span { lo: e.name.span.hi, hi: del.hi };
                }
                let d2 = if let [a, b] = &e.lifetimes[..] {
                    Diag::error(m.span, format!("`{}` declares `<'{}, '{}>` but holds no view: remove both", e.name.name, a.name.name, b.name.name)).note(None, "an enum's lifetimes are those of the views it holds (its `str` values, its view values); this one has none")
                } else {
                    Diag::error(m.span, format!("`{}` is marked `<'{}>` but holds no view: remove `'{}`", e.name.name, m.name, m.name))
                        .note(None, "the mark says that the enum's `str` values (or its view values) may view what it doesn't own; this one has none")
                        .fix("remove the mark", vec![(del, String::new())])
                };
                out.push(d2);
            }
        }
        for x in out {
            diags.push(x);
        }
    }

    // 2c'. A method can't take a field's or a variant's name (milestone R):
    //     `p.x` and `E.V` must each mean one thing.
    method_clashes(&mut g, diags);

    // 2c''. Derives (milestone W).
    g.asserted = traits::collect_derives(&mut g, module, diags);

    // 2c. Devices: registers and fields (a field's `as E` names an enum).
    let enum_type = |te: &TypeExpr, diags: &mut Diags| match g.resolve_type(te, diags) {
        Type::Enum(id) => {
            let e = &g.enums[id];
            Some((Type::Enum(id), e.tag, e.variants.iter().map(|v| v.value).collect(), e.name.clone()))
        }
        Type::Error => None,
        t => {
            diags.push(
                Diag::error(te.span, format!("a field's type after `as` must be a C-like enum, not {}", g.show(&t)))
                    .note(None, "a `bit N` field is a bool and a `bits HI..LO` field an unsigned integer without `as`"),
            );
            None
        }
    };
    let (devices, regs) = crate::device::collect(&device_decls, &enum_type, diags);
    g.devices = devices;
    g.regs = regs;

    // 3. A struct or enum may not contain itself by value (its size would
    //    be infinite). Replace the offending field types with Error.
    // (KF9: by the strongly connected components, `Containment`; each
    // node's own depth-first search, `contains_node`, was cubic.)
    let mut cyc = Containment::new(&g);
    for node in all_nodes(&g) {
        if !cyc.on_cycle(node) {
            continue;
        }
        // An `Option` or `Result` can't hold itself but through a struct or
        // enum of the program, which comes first and is reported (and cut).
        if let Node::Enum(id) = node
            && g.enums[id].generic.is_some()
        {
            continue;
        }
        // An instance of a generic type holds itself only if its template
        // does (milestone U), which is reported: the instance is cut (the
        // structs' instances come last, `all_nodes`).
        let declared = match node {
            Node::Struct(id) => id < g.struct_spans.len(),
            Node::Enum(id) => id < g.enum_spans.len(),
        };
        if declared {
            let (what, name, span) = match node {
                // A union is a struct in the table (milestone Q2).
                Node::Struct(id) if g.structs[id].union => ("union", &g.structs[id].name, g.struct_spans[id]),
                Node::Struct(id) => ("struct", &g.structs[id].name, g.struct_spans[id]),
                Node::Enum(id) => ("enum", &g.enums[id].name, g.enum_spans[id]),
            };
            diags.push(
                Diag::error(span, format!("{what} `{name}` contains itself, so its size would be infinite"))
                    .note(None, match what {
                        "union" => format!("a union can't hold itself by value; refer to it through a raw pointer (`*raw {name}`: a union's fields are plain data)"),
                        _ => format!("{} can't hold itself by value; refer to it through a pointer (`*{name}`)", if what == "enum" { "an enum" } else { "a struct" }),
                    }),
            );
        }
        match node {
            Node::Struct(id) => {
                for i in 0..g.structs[id].fields.len() {
                    if cyc.holds(&g.structs[id].fields[i].1, node) {
                        g.structs[id].fields[i].1 = Type::Error;
                    }
                }
            }
            Node::Enum(id) => {
                for v in 0..g.enums[id].variants.len() {
                    for i in 0..g.enums[id].variants[v].fields.len() {
                        if cyc.holds(&g.enums[id].variants[v].fields[i], node) {
                            g.enums[id].variants[v].fields[i] = Type::Error;
                        }
                    }
                }
            }
        }
        // (Cut, it is on no cycle: the rest of its component is looked at
        // again.)
        cyc.remove(node);
    }

    // A struct or enum can't be larger than any value may be.
    // (Tuples, milestone Q, are checked where they are used, as `Option`s.)
    // (Each struct's layout once, KF9: `layout_forget` where one changes.)
    crate::types::layout_scope(|| too_large(&mut g, diags));

    // 3b. A packed struct holds plain data only, nothing aligned beyond
    //     its fields' own types (milestone H). (The heap takes any
    //     alignment since milestone Q2.)
    for (id, s) in struct_decls.iter().enumerate() {
        if g.structs[id].packed.is_some() {
            packed_fields(&g, id, s, diags);
            crate::cdata::packed_bits(&g, id, s, diags);
        }
        // A union's fields hold plain data (milestone Q2).
        if g.structs[id].union && g.structs[id].params.is_empty() {
            crate::cdata::union_fields(&g, id, s, diags);
        }
    }

    g.layouts_ready = true;
    g.mixed_later(diags);

    // 4t. The trait `impl`s' types (milestone W), which their functions'
    //     `Self` is.
    traits::impl_heads(&mut g, module, diags);
    // 4t'. Milestone I: klc's traits by identity; the traits' parameters,
    //      supertraits and associated items, the bounds with arguments,
    //      `where`, the `impl`s' arguments and associated values.
    g.traits.lang = traits::lang_traits(&g);
    traits::bound_instances(&mut g, module, diags);
    // The dyn types written so far (milestone Y), now that the traits'
    // headers are known.
    dyntrait::dyn_later(&mut g, diags);

    // 4. Function signatures (of the functions step 1b registered), with
    //    their lifetimes (milestone LT1): the declarations' and headers'
    //    first.
    let dl = regions::DeclLts::new(&g, module);
    regions::check_items(&g, &dl, module, diags);
    g.lt_leaves = dl.leaves.clone();
    let mut later_one_input: Vec<(usize, Span, Vec<String>, Vec<String>)> = Vec::new();
    for item in &module.items {
        if let Item::Fn(f) = item {
            let Some(&id) = g.func_ids.get(&f.name.name) else { continue };
            if g.funcs[id].span != f.name.span {
                continue;
            }
            // A function of an `impl` refused at its header (milestone W):
            // its signature isn't looked at.
            if let Some(TraitFn::Impl(idx, _)) = g.funcs[id].trait_fn
                && g.traits.impls[idx].trait_.0 == usize::MAX
            {
                g.funcs[id].params = vec![Type::Error; f.params.len()];
                g.funcs[id].ret = Type::Error;
                continue;
            }
            // A generic function's parameters, and `Self` of a generic
            // `impl` (milestone U).
            let gens = g.funcs[id].generics.clone();
            let self_ty = g.impl_self(id);
            let sc = Scope { params: &gens, self_ty: self_ty.as_ref(), behind_ptr: false };
            if !f.generics.is_empty() {
                generic_fn_refusals(f, diags);
            }
            // (Its own `where` on a shared projection in force: the
            // signature may name what it gives, `Option<Self.A.Item>`, the
            // verification's MAJOR 2.)
            let saved = g.push_local_bounds(id);
            let params: Vec<Type> = f
                .params
                .iter()
                .map(|p| {
                    g.f8_sig.set(crate::names::regions::f8_sig(&p.ty));
                    let t = g.resolve_in(&p.ty, sc, diags);
                    g.f8_sig.set(false);
                    t
                })
                .collect();
            let params: Vec<Type> = f.params.iter().zip(params).map(|(p, t)| if g.valueless(&t, p.ty.span, &format!("the parameter `{}`", p.name.name), diags) { t } else { Type::Error }).collect();
            let ret = match &f.ret {
                Some(t) => {
                    g.f8_sig.set(crate::names::regions::f8_sig(t));
                    let r = g.resolve_in(t, sc, diags);
                    g.f8_sig.set(false);
                    r
                }
                None => Type::Unit,
            };
            g.pop_local_bounds(saved);
            // klc's libraries may return a read-only view of memory that
            // lives as long as the program, made in `unsafe` code, from a
            // function with no view parameter (milestone S: `os.args()`).
            // The body is still checked: what it returns carries no loan.
            let defs = g.defs();
            let static_view = g.mods.list[g.mods.at(f.name.span.lo)].builtin
                && matches!(ret, Type::Slice(_, View::Const) | Type::Ptr(_, View::Const))
                && !params.iter().any(|p| crate::types::view_like(p, &defs));
            // (A trait's methods once the traits' view targets are known;
            // an `impl`'s have the trait's signature: milestone W.)
            // A function whose type parameters have a program's trait as a
            // bound, also once they are known (they may reach more).
            let user_bounds = gens.iter().any(|&p| g.params[p].bounds.iter().any(|t| !t.prelude()));
            // Its regions (milestone LT1): a signature routed by them is
            // checked by them, not by the one-input rule (but main's E4
            // error for a view with no view parameter at all).
            let rg = regions::of_fn(&g, &dl, f, id, &params, &ret, diags);
            // (Its `T: 'a` bounds, by parameter: milestone LT2u, LD604.)
            let touts: Vec<(ParamId, String)> = f.t_outlives.iter().filter_map(|(n, l)| gens.iter().copied().find(|&p| g.params[p].name == *n).map(|p| (p, l.name.clone()))).collect();
            let by_regions = rg.as_ref().is_some_and(|r| r.by_regions) && !crate::types::view_sources(&params, &ret, &defs).is_some_and(|v| v.is_empty());
            g.funcs[id].regions = rg.map(std::rc::Rc::new);
            g.funcs[id].t_outlives = touts;
            if let Some(rt) = &f.ret
                && !static_view
                && !by_regions
                && g.funcs[id].trait_fn.is_none()
            {
                let names: Vec<String> = f.params.iter().map(|p| p.name.name.clone()).collect();
                let taken = regions::around(&g, &dl, f);
                if user_bounds {
                    later_one_input.push((id, rt.span, names, taken));
                } else {
                    LT_TAKEN.with(|c| *c.borrow_mut() = taken);
                    g.one_input(&params, &ret, rt.span, &format!("`{}`", shown(&f.name.name)), Some(&names), true, diags);
                    LT_TAKEN.with(|c| c.borrow_mut().clear());
                }
            }
            if matches!(f.abi, ast::FnAbi::Extern(_) | ast::FnAbi::Export(_)) {
                c_signature(&g, f, &params, &ret, diags);
            }
            if let Some(at) = f.test {
                test_signature(&g, f, at, &params, &ret, diags);
            }
            g.funcs[id].params = params;
            g.funcs[id].ret = ret;
        }
    }
    c_names(&g, module, diags);
    // The traits' view targets, then their methods' one-input rule
    // (milestone W, plan §25.10); the `impl`s' methods against their
    // traits'.
    traits::view_targets(&mut g, module, diags);
    // (The functions' regions again, now that the traits' view targets
    // are known, which E2's candidates reach through: milestone LT1. Their
    // errors were reported above.)
    for item in &module.items {
        if let Item::Fn(f) = item
            && let Some(&id) = g.func_ids.get(&f.name.name)
            && g.funcs[id].span == f.name.span
            && g.funcs[id].regions.is_some()
        {
            let (params, ret) = (g.funcs[id].params.clone(), g.funcs[id].ret.clone());
            let mut scratch = Diags::default();
            let rg = regions::of_fn(&g, &dl, f, id, &params, &ret, &mut scratch);
            // (Its "name the lifetime" error, which the first pass couldn't
            // see through a projection: a function the one-input rule waits
            // for, LT1f-5.)
            if later_one_input.iter().any(|x| x.0 == id) {
                for d in scratch.list.into_iter().filter(|d| d.msg.contains("but its parameters have several lifetimes it could view")) {
                    diags.push(d);
                }
            }
            g.funcs[id].regions = rg.map(std::rc::Rc::new);
        }
    }
    // Which trait methods a trait object can call (milestone Y).
    dyntrait::dispatch(&mut g);
    for (id, at, names, taken) in later_one_input {
        let (params, ret, key) = (g.funcs[id].params.clone(), g.funcs[id].ret.clone(), g.funcs[id].key.clone());
        // (A signature routed by its lifetimes, now that its view sources
        // are known: no one-input rule, but main's E4. LT1f-2.)
        if g.funcs[id].regions.as_ref().is_some_and(|r| r.by_regions) && !crate::types::view_sources(&params, &ret, &g.defs()).is_some_and(|v| v.is_empty()) {
            continue;
        }
        LT_TAKEN.with(|c| *c.borrow_mut() = taken);
        g.one_input(&params, &ret, at, &format!("`{}`", shown(&key)), Some(&names), true, diags);
        LT_TAKEN.with(|c| c.borrow_mut().clear());
    }
    traits::impl_signatures(&g, diags);
    traits::impl_clashes(&g, diags);

    // 4b. The written types of top-level `var`s. A `let`'s type is known
    //     when it is evaluated (check.rs).
    for k in 0..g.globals.len() {
        if !g.globals[k].constant()
            && let Some(te) = g.globals[k].decl.ty.clone()
        {
            g.globals[k].ty = Some(g.resolve_type(&te, diags));
        }
    }

    c_globals(&g, module, diags);

    // 5. `main`: no parameters, returning nothing or i32 (the exit code).
    //    A library for C (milestone Q2) has none: the C program has its own.
    if let (true, Some(&id)) = (opts.c_library, g.func_ids.get("main")) {
        diags.push(
            Diag::error(g.funcs[id].span, "a library for C (`klc build --lib`) has no `main`: the C program that links it has its own")
                .note(None, "C calls the library's `export fn`s; Kl's runtime is set up when the C program starts")
                .help("rename it, and export what C should call (`export fn`), or build the file as a program (without `--lib`)"),
        );
        return g;
    }
    match g.func_ids.get("main") {
        // After a syntax error `main` may just have failed to parse.
        None if diags.has_errors() || opts.library || opts.test || opts.c_library => {}
        None => diags.error(Span::new(0, 0), "the program has no `main` function"),
        Some(&id) => {
            let sig = &g.funcs[id];
            if !sig.params.is_empty() {
                diags.error(sig.span, "`main` takes no parameters");
            }
            if !sig.generics.is_empty() {
                diags.push(Diag::error(sig.span, "`main` can't be generic").note(None, "nothing could say which types its type parameters stand for: the program starts at `main` with none"));
            }
            if sig.unsafe_ {
                diags.error(sig.span, "`main` can't be an `unsafe fn`: nothing calls it from `unsafe` code (write an `unsafe` block inside it)");
            }
            match main_result(&g, &sig.ret, sig.span) {
                Ok(e) => g.main_err = e,
                Err(d) => diags.push(d),
            }
            g.main = Some(id);
        }
    }
    g
}

/// The fields of the packed struct `id` (milestone H): plain data only
/// (integers, bools, C-like enums, raw pointers, function values, and
/// arrays, structs and tuples of those), as a C struct shared with a
/// device or a file holds, and no `#[repr(align(N))]` type inside (as in
/// Rust). The generated code reads and writes such a field byte-wise
/// where it may be misaligned; views of one are refused (check.rs).
fn packed_fields(g: &Globals, id: usize, s: &ast::StructDecl, diags: &mut Diags) {
    fn plain(t: &Type, g: &Globals, seen: &mut Vec<usize>) -> Result<(), String> {
        match t {
            Type::Int(_) | Type::F64 | Type::Bool | Type::Enum(_) | Type::Fn(..) | Type::Ptr(_, View::Raw) | Type::Error => Ok(()),
            // (A generic struct can't be packed, milestone U.)
            Type::Param(_) => Err("a type parameter may stand for any type".into()),
            Type::Formatter => Err("a `Formatter` is no value".into()),
            Type::Array(e, _) => plain(e, g, seen),
            Type::Struct(sid) => {
                if seen.contains(sid) {
                    return Ok(());
                }
                let def = &g.structs[*sid];
                if def.align.is_some() {
                    return Err(format!("`{}` is `#[repr(align(N))]`, and a packed struct can't hold an aligned type", def.name));
                }
                seen.push(*sid);
                for (n, f) in &def.fields {
                    plain(f, g, seen).map_err(|why| format!("its field `{n}` is {}: {why}", g.show(f)))?;
                }
                seen.pop();
                Ok(())
            }
            Type::Tagged(_) => Err("an enum whose variants hold values (a tagged union, `Option`, `Result`) isn't plain data".into()),
            Type::Ptr(_, View::Own) | Type::Slice(_, View::Own) | Type::Dyn(_) | Type::String => Err("an owner of heap memory can't be packed".into()),
            Type::Str | Type::Slice(..) => Err("a str or slice can't be packed".into()),
            Type::Ptr(..) => Err("a view can't be packed".into()),
            Type::DynPtr(_, View::Own) => Err("an owner of heap memory can't be packed".into()),
            Type::DynPtr(..) | Type::Erased(_) => Err("a view can't be packed".into()),
            Type::Unit | Type::Never => Err("it has no value".into()),
        }
    }
    let def = &g.structs[id];
    for (k, (n, t)) in def.fields.iter().enumerate() {
        if let Err(why) = plain(t, g, &mut vec![id]) {
            let span = s.fields.get(k).map_or(s.name.span, |f| f.ty.span);
            diags.push(
                Diag::error(span, format!("the packed struct `{}` can't hold the field `{n}` of type {}: {why}", def.name, g.show(t)))
                    .note(None, "a `#[repr(packed)]` struct holds plain data: integers, bools, C-like enums, raw pointers, function values, and arrays and structs of those"),
            );
        }
    }
}

/// What `main` may return: nothing, an i32 (the exit status), or (milestone
/// S) a `Result<(), E>` whose error main prints: an os.Error's message, or
/// any other value as `print` prints it (milestone P). Some(how) for a
/// `Result`.
fn main_result(g: &Globals, ret: &Type, span: Span) -> Result<Option<crate::hir::MainErr>, Diag> {
    use crate::hir::MainErr;
    let what = "`main` must return nothing, an i32 (the exit status), or a `Result<(), E>`";
    if matches!(ret, Type::Unit | Type::Int(IntTy::I32) | Type::Error) {
        return Ok(None);
    }
    let Some((Builtin::Result, args)) = ret.enum_id().and_then(|id| g.enums[id].generic.clone()) else {
        return Err(Diag::error(span, format!("{what}, not {}", g.show(ret))));
    };
    if args[0] != Type::Unit {
        return Err(Diag::error(span, format!("{what}, not {}", g.show(ret)))
            .note(None, "`Ok` holds nothing in main's result: the program's success is its exit status 0")
            .help(format!("return `Result<(), {}>`", g.show(&args[1]))));
    }
    match &args[1] {
        Type::Struct(id) if g.os_module().is_some() && g.structs[*id].name == "os.Error" => Ok(Some(MainErr::Errno)),
        Type::Error => Ok(None),
        // Any other error prints as `print` prints it (milestone P).
        _ => Ok(Some(MainErr::Value)),
    }
}

/// A `test fn` (milestone P): it takes nothing and returns nothing or a
/// `Result<(), E>` (an `Err` fails the test, printed); it is no `main`,
/// `unsafe fn` or C function.
fn test_signature(g: &Globals, f: &ast::FnDecl, at: Span, params: &[Type], ret: &Type, diags: &mut Diags) {
    let name = bare(&f.name.name);
    if name == "main" {
        diags.push(Diag::error(f.name.span, "`main` can't be a `test fn`").help("give the test another name; `klc test` runs the tests, not `main`"));
    }
    if let Some(u) = f.unsafe_ {
        diags.push(Diag::error(u, "a `test fn` can't be `unsafe`").help("write an `unsafe` block inside it"));
    }
    if let Some(p) = f.params.first() {
        diags.push(
            Diag::error(p.name.span.to(f.params.last().unwrap().ty.span), format!("the test `{name}` takes parameters, but `klc test` passes none"))
                .note(Some(at), "a `test fn` takes no parameters"),
        );
    }
    let _ = params;
    let ok = match ret {
        Type::Unit | Type::Error => true,
        t => t.enum_id().and_then(|id| g.enums[id].generic.clone()).is_some_and(|(b, args)| b == Builtin::Result && matches!(args[0], Type::Unit | Type::Error)),
    };
    if !ok {
        let sp = f.ret.as_ref().map_or(f.name.span, |r| r.span);
        diags.push(
            Diag::error(sp, format!("a `test fn` returns nothing or a `Result<(), E>`, not {}", g.show(ret)))
                .note(None, "a test passes when it returns (or returns `Ok(())`); a panic, an `Err` or a non-zero exit fails it")
                .help("check the value inside the test with `assert_eq(...)`"),
        );
    }
}

/// An `extern fn` or `export fn` (milestone F): each parameter and the
/// result must be a type C has (cabi.rs `problem`).
fn c_signature(g: &Globals, f: &ast::FnDecl, params: &[Type], ret: &Type, diags: &mut Diags) {
    let word = if matches!(f.abi, ast::FnAbi::Extern(_)) { "extern" } else { "export" };
    let name = bare(&f.name.name);
    for (p, t) in f.params.iter().zip(params) {
        if let Some((why, help)) = crate::cabi::problem(t, crate::cabi::Pos::Param, &g.defs()) {
            let msg = format!("the {word} fn `{name}` can't pass {} (parameter `{}`) to or from C: {why}", g.show(t), p.name.name);
            diags.push(Diag::error(p.ty.span, msg).help(help));
        }
    }
    // A Kl function can't make a writable view of what a read-only view
    // parameter views (its body is checked); an extern has no body, so its
    // signature mustn't claim to.
    if matches!(f.abi, ast::FnAbi::Extern(_))
        && matches!(ret, Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut))
        && let Some(src) = crate::types::view_sources(params, ret, &g.defs())
        && let [k] = src[..]
        && params[k].is_const_view()
    {
        let at = f.ret.as_ref().map_or(f.name.span, |r| r.span);
        let ro = g.show(ret).to_string().replacen('*', "*const ", 1).replacen("[]", "[]const ", 1);
        diags.push(
            Diag::error(at, format!("the extern fn `{name}` returns a writable view ({}) of what its read-only parameter `{}` views", g.show(ret), f.params[k].name.name))
                .note(None, "the result views what that argument views (the one-input rule), so through it the caller could write data it may only read")
                .help(format!("return a read-only view (`{ro}`), or a raw pointer (`*raw ...`) if the memory is C's")),
        );
    }
    if let Some((why, help)) = crate::cabi::problem(ret, crate::cabi::Pos::Result, &g.defs()) {
        let at = f.ret.as_ref().map_or(f.name.span, |r| r.span);
        diags.push(Diag::error(at, format!("the {word} fn `{name}` can't return {} across C: {why}", g.show(ret))).help(help));
    }
}

/// The C symbols of `extern fn`s and `export fn`s (milestone F): one name
/// each in the whole program, none of klc's own, and no `main`.
fn c_names(g: &Globals, module: &ast::Module, diags: &mut Diags) {
    // (C name, key, the declaration, its span)
    let mut seen: Vec<(&str, &str, &ast::FnDecl)> = Vec::new();
    for item in &module.items {
        let Item::Fn(f) = item else { continue };
        // An intrinsic (lib/cpu.kl's, lib/atomic.kl's) has no C symbol:
        // `cpu.fence` and `atomic.fence`, or `cpu.syscall` and a program's
        // `extern fn syscall`, don't clash.
        if matches!(f.abi, ast::FnAbi::Kl | ast::FnAbi::Intrinsic) {
            continue;
        }
        let Some(&id) = g.func_ids.get(&f.name.name) else { continue };
        if g.funcs[id].span != f.name.span {
            continue;
        }
        let sym = c_symbol(&f.name.name);
        let export = matches!(f.abi, ast::FnAbi::Export(_));
        if sym == "main" && export {
            diags.push(
                Diag::error(f.name.span, "`main` can't be an `export fn`")
                    .note(None, "klc makes the program's C `main`, which runs Kl's `fn main`")
                    .help("write `fn main` without `export`")
                    .fix("remove `export`", match f.abi {
                        ast::FnAbi::Export(at) => vec![(at, String::new())],
                        _ => Vec::new(),
                    }),
            );
            continue;
        }
        // SH0, SH6a: a program that loads lib/process.kl, fs.kl or child.kl gets the runtime's process helpers.
        let family = g.family_modules(); let proc_loaded = !family.is_empty();
        let own_proc = family.contains(&g.mods.at(f.name.span.lo));
        if proc_loaded && !own_proc && (crate::cabi::PROCESS_RUNTIME.contains(&sym) || (export && crate::cabi::PROCESS_LIBC.contains(&sym))) {
            diags.push(
                Diag::error(f.name.span, format!("`{sym}` is a C name klc's runtime uses in a program that loads `{}`, so it can't be an `{}`", g.mods.list[g.family_shown(&family)].name, if export { "export fn" } else { "extern fn" }))
                    .note(None, format!("this program uses `{}`, whose runtime calls `{sym}`: the program would define it in the runtime's place", g.mods.list[g.family_shown(&family)].name))
                    .help("rename the function"),
            );
            continue;
        }
        if export && crate::cabi::RUNTIME_LIBC.contains(&sym) {
            diags.push(
                Diag::error(f.name.span, format!("`{sym}` is a C library function klc's runtime calls, so an `export fn` can't take its name"))
                    .note(None, format!("the program would define `{sym}` in the C library's place, and the runtime's (and the C library's) calls of it would reach this function"))
                    .help("rename the function"),
            );
            continue;
        }
        if !export && f.variadic.is_none() && crate::cabi::C_VARIADIC.contains(&sym) {
            // Declared with a fixed parameter list, a variadic function is
            // called wrongly (on x86-64 the caller says in %al how many
            // vector registers carry arguments; f64s would arrive wrong).
            let ps: Vec<String> = f.params.iter().zip(&g.funcs[id].params).map(|(p, t)| format!("{}: {}", p.name.name, g.show(t))).collect();
            let with = if ps.is_empty() { "...".to_string() } else { format!("{}, ...", ps.join(", ")) };
            let at = f.params.last().map_or(f.name.span, |p| p.ty.span);
            let mut d = Diag::error(f.name.span, format!("`{sym}` is a variadic C function (`...` in C's declaration), so its `extern fn` must say so"))
                .note(None, "declared with a fixed parameter list, it would be called as a different function (on x86-64 f64 arguments arrive wrong)")
                .help(format!("declare it with `...` after its named parameters: `extern fn {sym}({with})`"));
            if !f.params.is_empty() {
                d = d.fix("add `, ...`", vec![(Span { lo: at.hi, hi: at.hi }, ", ...".to_string())]);
            }
            diags.push(d);
            continue;
        }
        if export && crate::cabi::f64_runtime(sym) {
            let lib = if crate::cabi::F64_LIBM.contains(&sym) { "the C library's (libm's)" } else { "compiler-rt's soft-float" };
            diags.push(
                Diag::error(f.name.span, format!("`{sym}` is {lib} function klc's f64 code calls, so an `export fn` can't take its name"))
                    .note(None, format!("the program would define `{sym}` in its place, and klc's f64 operations (its methods, `%`, or every operation on KlaussCPU's soft float) would call this function"))
                    .help("rename the function"),
            );
            continue;
        }
        // klc's `os` library calls the runtime's `kl_os_` functions, which
        // klc's own IR never declares (milestone S); its `text` and `fmt`
        // libraries the `kl_f64_` ones (milestone N).
        let os_runtime = !export
            && ((sym.starts_with("kl_os_") && {
                // lib/process.kl, fs.kl and child.kl (SH0, SH6a) call the runtime's helpers.
                let at = g.mods.at(f.name.span.lo);
                g.os_module() == Some(at) || g.family_modules().contains(&at)
            })
                || (sym.starts_with("kl_f64_") && {
                    let m = &g.mods.list[g.mods.at(f.name.span.lo)];
                    m.builtin || m.own_library
                }));
        if crate::cabi::reserved(sym) && !os_runtime {
            let kind = if export { "export" } else { "extern" };
            let mut d = Diag::error(f.name.span, format!("`{sym}` is a C name klc's runtime uses, so it can't be an `{kind} fn`"));
            if sym == "memcmp" {
                d = d.help("compare with `==`: it compares strings, slices, arrays and structs by content");
            } else {
                d = d.help("rename the function");
            }
            diags.push(d);
            continue;
        }
        if let Some((_, pkey, prev)) = seen.iter().find(|(s, _, _)| *s == sym) {
            let pexport = matches!(prev.abi, ast::FnAbi::Export(_));
            let pid = g.func_ids[*pkey];
            if export || pexport {
                let what = if export && pexport { "exported twice" } else { "both declared `extern` and exported" };
                diags.push(
                    Diag::error(f.name.span, format!("the C function `{sym}` is {what}"))
                        .note(Some(prev.name.span), format!("`{pkey}` is `{sym}` too"))
                        .note(None, "C names are global: one program can define each only once")
                        .help("rename one of them"),
                );
            } else {
                let (a, b) = (&g.funcs[pid], &g.funcs[id]);
                let same = a.params.len() == b.params.len()
                    && a.variadic == b.variadic
                    && a.params.iter().zip(&b.params).all(|(x, y)| crate::cabi::same_c_type(x, y, &g.defs()))
                    && crate::cabi::same_c_type(&a.ret, &b.ret, &g.defs());
                if !same {
                    // The error goes on the program's declaration, not into
                    // one of klc's libraries (lib/c.kl's private strlen).
                    let builtin = |sp: Span| module.mods.list.get(module.mods.at(sp.lo)).is_some_and(|m| m.builtin);
                    let (here, there, here_sig, there_sig, there_key) = if builtin(f.name.span) && !builtin(prev.name.span) {
                        (prev.name.span, f.name.span, a, b, f.name.name.as_str())
                    } else {
                        (f.name.span, prev.name.span, b, a, *pkey)
                    };
                    let lib = if builtin(there) { format!(" (in klc's library `{}`)", there_key.split('.').next().unwrap_or("")) } else { String::new() };
                    diags.push(
                        Diag::error(here, format!("the C function `{sym}` is declared twice with different types"))
                            .note(Some(there), format!("`{there_key}`{lib} declares it as {}", show_sig(g, there_sig)))
                            .note(None, format!("here it is {}", show_sig(g, here_sig)))
                            .help("declare it with the same parameter and result types (pointers of any kind to the same type are the same in C, and a raw pointer is any pointer)"),
                    );
                }
            }
            continue;
        }
        seen.push((sym, &f.name.name, f));
    }
}

/// The C globals, `extern let` and `extern var` (milestone Q2): a type C
/// can hold (plain data: no views, owners, `Option`s or tuples), and a C
/// name that is no C function's of the program, none of klc's runtime's,
/// and not a thread-local; the same C global may be declared in several
/// modules with the same C type.
fn c_globals(g: &Globals, module: &ast::Module, diags: &mut Diags) {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for item in &module.items {
        let Item::Global(v) = item else { continue };
        let Some(at) = v.extern_ else { continue };
        let Some(&k) = g.global_ids.get(&v.name.name) else { continue };
        if g.globals[k].span != v.name.span {
            continue;
        }
        let word = if v.mutable { "var" } else { "let" };
        let sym = c_symbol(&v.name.name);
        let ty = g.globals[k].ty.clone().unwrap_or(Type::Error);
        let tspan = v.ty.as_ref().map_or(v.name.span, |t| t.span);
        if let Type::Ptr(inner, View::Mut | View::Const) = &ty {
            let ro = format!("*raw {}", g.show(inner));
            diags.push(
                Diag::error(tspan, format!("the C global `{sym}` can't hold a view ({}): C may change it at any time, so the compiler can't track what it points to", g.show(&ty)))
                    .help(format!("declare it a raw pointer (`{ro}`; C's `const char *` is `*raw u8`), and view what it points to in `unsafe` code")),
            );
            continue;
        }
        if ty == Type::Never {
            diags.error(tspan, format!("the C global `{sym}` can't have type `!`, which has no values"));
            continue;
        }
        if let Some((why, help)) = crate::cabi::problem(&ty, crate::cabi::Pos::Memory, &g.defs()) {
            diags.push(Diag::error(tspan, format!("the C global `{sym}` can't have type {}: {why}", g.show(&ty))).help(help));
            continue;
        }
        if sym == "errno" {
            diags.push(
                Diag::error(v.name.span, "`errno` can't be an `extern` variable: C's errno is thread-local, a macro over a function in the C libraries")
                    .note(Some(at), format!("`extern {word}` declares an ordinary global variable"))
                    .help("call the C library's function: `extern fn __errno_location() -> *raw i32;` (glibc and musl), or use Kl's `os` library, whose errors carry the errno"),
            );
            continue;
        }
        if crate::cabi::reserved(sym) {
            diags.push(Diag::error(v.name.span, format!("`{sym}` is a C name klc's runtime uses, so it can't be an `extern {word}`")).help("rename it"));
            continue;
        }
        if let Some(f) = g.funcs.iter().find(|f| matches!(f.abi, ast::FnAbi::Extern(_) | ast::FnAbi::Export(_)) && c_symbol(&f.key) == sym) {
            let what = if f.is_extern() { "declared as an `extern fn`" } else { "an `export fn`" };
            diags.push(
                Diag::error(v.name.span, format!("the C name `{sym}` is both a C global and {what}"))
                    .note(Some(f.span), format!("`{}` is `{sym}` too", shown(&f.key)))
                    .note(None, "C names are global: one symbol is a variable or a function, not both")
                    .help("rename one of them"),
            );
            continue;
        }
        if let Some(&(_, pk)) = seen.iter().find(|(s, _)| *s == sym) {
            let pty = g.globals[pk].ty.clone().unwrap_or(Type::Error);
            if !crate::cabi::same_c_type(&pty, &ty, &g.defs()) {
                diags.push(
                    Diag::error(tspan, format!("the C global `{sym}` is declared twice with different types"))
                        .note(Some(g.globals[pk].span), format!("`{}` declares it as {}", g.globals[pk].name, g.show(&pty)))
                        .note(None, format!("here it is {}", g.show(&ty)))
                        .help("declare it with the same type (C names are global: it is one variable)"),
                );
            }
            continue;
        }
        seen.push((sym, k));
    }
}

/// `fn(A, B) -> R`, for messages.
fn show_sig(g: &Globals, s: &FnSig) -> String {
    if !s.variadic {
        return g.show(&Type::Fn(s.params.clone(), Box::new(s.ret.clone()))).to_string();
    }
    // `fn(A, ...) -> R` (milestone Q2).
    let mut ps: Vec<String> = s.params.iter().map(|p| g.show(p).to_string()).collect();
    ps.push("...".into());
    let ret = if s.ret == Type::Unit { String::new() } else { format!(" -> {}", g.show(&s.ret)) };
    format!("fn({}){ret}", ps.join(", "))
}

/// Register the top-level variables: one namespace with functions, and no
/// name of a type or device.
fn globals_names(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    for item in &module.items {
        let Item::Global(v) = item else { continue };
        let n = &v.name.name;
        // An inherent constant (milestone I, plan §28.2, ID3): of a struct
        // or enum that isn't generic; not named like its functions or, on
        // an enum, its variants.
        if let (Some(owner), Some((okey, cname))) = (&v.owner, n.split_once("::")) {
            let o = match (g.struct_ids.get(okey), g.enum_ids.get(okey)) {
                (Some(&s), _) => Some(Owner::Struct(s)),
                (_, Some(&e)) => Some(Owner::Enum(e)),
                _ => None,
            };
            let Some(o) = o else {
                // (The `impl`'s own error reports an unknown type.)
                g.broken.push(n.clone());
                continue;
            };
            let generic = match o {
                Owner::Struct(s) => !g.structs[s].params.is_empty(),
                Owner::Enum(e) => !g.enums[e].params.is_empty(),
            };
            let tn = g.owner_name(o).to_string();
            let why = if generic {
                Some(format!("`{tn}` is generic, and an inherent constant is one value for every instance: Kl has none for a generic type yet"))
            } else if let Some(&f) = g.methods.get(&(o, cname.to_string())) {
                let _ = f;
                Some(format!("`{tn}` has a function `{cname}`: `{tn}.{cname}` must mean one thing"))
            } else if let Owner::Enum(e) = o
                && g.enums[e].variants.iter().any(|x| x.name == cname)
            {
                Some(format!("`{tn}.{cname}` is a variant of `{tn}`"))
            } else if g.global_ids.contains_key(n) {
                Some(format!("`{tn}` has a constant `{cname}` already"))
            } else {
                None
            };
            if let Some(why) = why {
                diags.push(Diag::error(v.name.span, format!("`{cname}` can't be a constant of `{tn}`: {why}")).note(Some(owner.span), "in this `impl`"));
                g.broken.push(n.clone());
                continue;
            }
            g.global_ids.insert(n.clone(), g.globals.len());
            g.globals.push(GlobalSig { name: n.clone(), ty: None, mutable: false, shared: false, span: v.name.span, decl: v.clone(), attrs: crate::attrs::GlobalAttrs::default(), extern_: false });
            g.consts.borrow_mut().push(ConstState::Todo);
            continue;
        }
        let clash = if BUILTIN_FUNCS.contains(&bare(n)) {
            Some(format!("`{}` is a built-in function", bare(n)))
        } else if is_builtin_type(bare(n)) {
            Some(format!("`{}` is a built-in type", bare(n)))
        } else if let Some(&f) = g.func_ids.get(n) {
            diags.push(twice(module, v.name.span, g.funcs[f].span, n, format!("`{n}` is already a function"), "the function is defined here"));
            continue;
        } else if let Some(&k) = g.global_ids.get(n) {
            diags.push(twice(module, v.name.span, g.globals[k].span, n, format!("variable `{n}` is defined twice"), "first defined here"));
            continue;
        } else {
            g.type_span(n).map(|at| {
                diags.push(twice(module, v.name.span, at, n, format!("`{n}` is already the name of a type or device"), "defined here"));
                String::new()
            })
        };
        match clash {
            Some(m) if m.is_empty() => continue,
            Some(m) => {
                diags.error(v.name.span, format!("{m}, so it can't name a variable"));
                g.broken.push(n.clone());
                continue;
            }
            None => {}
        }
        if let (Some(at), false) = (v.shared, v.mutable) {
            diags.push(
                Diag::error(at, format!("`shared let {n}` would never change, so it needs no `shared`"))
                    .note(None, "`shared` is for variables that interrupt handlers and the main program both use: `shared var`")
                    .fix("remove `shared`", vec![(at, String::new())]),
            );
        }
        // A C global's section and alignment are C's (milestone Q2).
        if let (Some(at), Some(a)) = (v.extern_, v.attrs.first()) {
            diags.push(
                Diag::error(a.span, format!("an `extern` variable takes no attributes: `{}` is defined in C, which places and aligns it", bare(n)))
                    .note(Some(at), "declared `extern` here")
                    .help("give the section or alignment in C (`__attribute__((section(\"...\")))`, `_Alignas(N)`)"),
            );
        }
        let attrs = if v.extern_.is_some() { crate::attrs::GlobalAttrs::default() } else { crate::attrs::global_attrs(&v.attrs, diags) };
        g.global_ids.insert(n.clone(), g.globals.len());
        g.globals.push(GlobalSig { name: n.clone(), ty: None, mutable: v.mutable, shared: v.shared.is_some(), span: v.name.span, decl: v.clone(), attrs, extern_: v.extern_.is_some() });
        g.consts.borrow_mut().push(ConstState::Todo);
    }
}

/// The enum's tag type, variants and tag values, without the types of the
/// values the variants hold (step 2b). Variants without an explicit `= N`
/// take the previous value plus one (the first takes 0).
fn enum_def(g: &Globals, e: &ast::EnumDecl, diags: &mut Diags) -> EnumDef {
    let tagged = e.variants.iter().any(|v| v.fields.is_some());
    let tag = match &e.tag {
        None => IntTy::I64,
        Some(te) => match g.resolve_type(te, diags) {
            Type::Int(t) => t,
            Type::Error => IntTy::I64,
            t => {
                let msg = format!("an enum's tag type must be an integer type, not {}", g.show(&t));
                diags.error(te.span, msg);
                IntTy::I64
            }
        },
    };
    if e.variants.is_empty() {
        diags.error(e.name.span, format!("enum `{}` has no variants", e.name.name));
    }
    let (lo, hi) = tag.range();
    let mut variants: Vec<VariantDef> = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut next: i128 = 0;
    for v in &e.variants {
        if let Some(k) = variants.iter().position(|x| x.name == v.name.name) {
            diags.push(
                Diag::error(v.name.span, format!("variant `{}` is declared twice", v.name.name))
                    .note(Some(spans[k]), "first declared here"),
            );
            continue;
        }
        let (value, at) = match v.value {
            Some((n, span)) => (n, span),
            None => (next, v.name.span),
        };
        if value < lo || value > hi {
            let msg = if v.value.is_some() {
                format!("value {value} of `{}` is out of range for the tag type {} ({lo}..={hi})", v.name.name, tag.name())
            } else {
                format!("`{}` would get the value {value}, out of range for the tag type {} ({lo}..={hi})", v.name.name, tag.name())
            };
            diags.error(at, msg);
        } else if let Some(k) = variants.iter().position(|x| x.value == value) {
            let msg = format!("`{}` and `{}` have the same value {value}", variants[k].name, v.name.name);
            diags.push(Diag::error(at, msg).note(Some(spans[k]), format!("`{}` is declared here", variants[k].name)));
        }
        next = value + 1;
        variants.push(VariantDef { name: v.name.name.clone(), value, fields: Vec::new() });
        spans.push(v.name.span);
    }
    EnumDef { name: e.name.name.clone(), tag, variants, tagged, generic: None, params: Vec::new(), inst: None, allow_zero: crate::attrs::allow_zero(&e.attrs, diags), views: e.views.is_some() }
}

/// Step 3's size check: a struct or enum can't be larger than any value
/// may be (reported, and its fields cut).
fn too_large(g: &mut Globals, diags: &mut Diags) {
    for id in 0..g.struct_spans.len() {
        // A generic struct's size is its instances' (milestone U).
        if !g.structs[id].params.is_empty() {
            continue;
        }
        let (size, _) = crate::types::size_align(&Type::Struct(id), &g.defs());
        if size > crate::types::MAX_SIZE {
            let name = g.structs[id].name.clone();
            diags.error(g.struct_spans[id], format!("struct `{name}` is too large ({size} bytes; the limit is 1 TiB)"));
            g.structs[id].fields.iter_mut().for_each(|f| f.1 = Type::Error);
            crate::types::layout_forget();
        }
    }
    for id in 0..g.enums.len() {
        // An `Option` or `Result` too large is reported where it is used
        // (a variable's type is checked when it is declared).
        if g.enums[id].generic.is_some() || g.enums[id].inst.is_some() || !g.enums[id].params.is_empty() {
            continue;
        }
        let (size, _) = crate::types::size_align(&g.enums[id].ty(id), &g.defs());
        if size > crate::types::MAX_SIZE {
            let name = g.enums[id].name.clone();
            diags.error(g.enum_spans[id], format!("enum `{name}` is too large ({size} bytes; the limit is 1 TiB)"));
            g.enums[id].variants.iter_mut().for_each(|v| v.fields.iter_mut().for_each(|f| *f = Type::Error));
            crate::types::layout_forget();
        }
    }
}

/// A struct or an enum, for the containment check.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Struct(StructId),
    Enum(EnumId),
}

fn all_nodes(g: &Globals) -> Vec<Node> {
    // Tuples (milestone Q) aren't nodes of their own: a struct holding
    // itself through one is found from the struct.
    // (The structs' instances last, KF9's review: an instance of a struct
    // that holds itself, `W<u8>` of `struct W<T> { w: W<T> }`, was never
    // cut, and its layout recursed for ever. Last, after every declared
    // node and enum, so the cycles left are of instances alone, cut without
    // a report: their templates' are made.)
    (0..g.struct_spans.len()).map(Node::Struct).chain((0..g.enums.len()).map(Node::Enum)).chain((g.struct_spans.len()..g.structs.len()).map(Node::Struct)).collect()
}

/// The types a struct's fields or an enum's payloads hold by value.
fn node_types(g: &Globals, n: Node) -> Vec<&Type> {
    match n {
        Node::Struct(id) => g.structs[id].fields.iter().map(|(_, t)| t).collect(),
        Node::Enum(id) => g.enums[id].variants.iter().flat_map(|v| v.fields.iter()).collect(),
    }
}

/// The node a type holds by value, if any: a struct's or an enum's, or
/// an array's element's.
fn type_node(t: &Type) -> Option<Node> {
    match t {
        Type::Struct(s) => Some(Node::Struct(*s)),
        Type::Tagged(e) => Some(Node::Enum(*e)),
        Type::Array(e, _) => type_node(e),
        // Slices, pointers, growable arrays and function values hold a
        // pointer, so `[]Self`, `*Self` and `[dyn]Self` are fine.
        _ => None,
    }
}

/// The containment check's graph (KF9): the structs and enums (all of
/// them: instances and tuples are on paths too), an edge for each type a
/// field or payload holds by value, and the graph's strongly connected
/// components (Tarjan's, iteratively).
///
/// The check (step 3 of `collect`) takes the nodes in order. A node on a
/// cycle is reported, unless a generic enum, and cut: each of its fields
/// holding a node that reaches it back becomes Error. A cut node is on no
/// cycle any more, and its other edges lead to nodes that don't reach it,
/// so the check goes on as if it were gone (`remove`): a later node is on
/// a cycle iff its component without the cut nodes has two or more nodes,
/// or it holds itself; a field of it holds a node reaching it back iff
/// that node is in its component, or is itself. This is what a search from
/// each node in the cut graph found (one cycle, reported at its first
/// node, once), in time linear in the fields but for the components split
/// again after each cut (each cut node's component's size).
struct Containment {
    /// Structs first, then enums: a node's index.
    structs: usize,
    /// The nodes each node holds by value (by index).
    next: Vec<Vec<usize>>,
    /// Holds itself by value.
    holds_self: Vec<bool>,
    /// Cut (`remove`).
    gone: Vec<bool>,
    /// Each node's component, and each component's nodes.
    comp: Vec<usize>,
    members: Vec<Vec<usize>>,
    /// Tarjan's: each node's place in the search, the least place it
    /// reaches, and whether it is on the stack.
    order: Vec<usize>,
    low: Vec<usize>,
    on_stack: Vec<bool>,
}

impl Containment {
    fn new(g: &Globals) -> Containment {
        let structs = g.structs.len();
        let n = structs + g.enums.len();
        let mut c = Containment { structs, next: Vec::with_capacity(n), holds_self: vec![false; n], gone: vec![false; n], comp: vec![0; n], members: vec![(0..n).collect()], order: vec![0; n], low: vec![0; n], on_stack: vec![false; n] };
        for k in 0..n {
            let node = if k < structs { Node::Struct(k) } else { Node::Enum(k - structs) };
            let next: Vec<usize> = node_types(g, node).into_iter().filter_map(type_node).map(|m| c.index(m)).collect();
            c.holds_self[k] = next.contains(&k);
            c.next.push(next);
        }
        c.split(0);
        c
    }

    fn index(&self, n: Node) -> usize {
        match n {
            Node::Struct(id) => id,
            Node::Enum(id) => self.structs + id,
        }
    }

    /// Is `n` on a cycle (of nodes not cut)?
    fn on_cycle(&self, n: Node) -> bool {
        let k = self.index(n);
        !self.gone[k] && (self.holds_self[k] || self.members[self.comp[k]].len() > 1)
    }

    /// Does type `t`, a field of `n`'s, hold a node reaching `n` back?
    fn holds(&self, t: &Type, n: Node) -> bool {
        let k = self.index(n);
        type_node(t).map(|m| self.index(m)).is_some_and(|j| j == k || (!self.gone[j] && self.comp[j] == self.comp[k]))
    }

    /// `n` is cut: its component is split again without it.
    fn remove(&mut self, n: Node) {
        let k = self.index(n);
        self.gone[k] = true;
        if self.members[self.comp[k]].len() > 1 {
            self.split(self.comp[k]);
        }
    }

    /// Component `c`'s nodes (but the cut ones) in new components of their
    /// own, by Tarjan's algorithm with an explicit stack.
    fn split(&mut self, c: usize) {
        const NONE: usize = usize::MAX;
        let nodes = std::mem::take(&mut self.members[c]);
        for &v in &nodes {
            self.order[v] = NONE;
        }
        let start = self.members.len();
        let mut stack: Vec<usize> = Vec::new();
        let mut count = 0usize;
        for &s in &nodes {
            if self.gone[s] || self.order[s] != NONE {
                continue;
            }
            // (The depth-first search's frames: a node and its next edge.)
            let mut calls: Vec<(usize, usize)> = Vec::new();
            self.enter(s, &mut count, &mut stack, &mut calls);
            while let Some(&(v, e)) = calls.last() {
                if e < self.next[v].len() {
                    calls.last_mut().unwrap().1 += 1;
                    let w = self.next[v][e];
                    if self.gone[w] || self.comp[w] != c {
                        continue;
                    }
                    if self.order[w] == NONE {
                        self.enter(w, &mut count, &mut stack, &mut calls);
                    } else if self.on_stack[w] {
                        self.low[v] = self.low[v].min(self.order[w]);
                    }
                    continue;
                }
                calls.pop();
                if let Some(&(u, _)) = calls.last() {
                    self.low[u] = self.low[u].min(self.low[v]);
                }
                if self.low[v] == self.order[v] {
                    let mut part = Vec::new();
                    while let Some(w) = stack.pop() {
                        self.on_stack[w] = false;
                        part.push(w);
                        if w == v {
                            break;
                        }
                    }
                    self.members.push(part);
                }
            }
        }
        // (Only now: `comp` was the search's scope.)
        for id in start..self.members.len() {
            for &w in &self.members[id] {
                self.comp[w] = id;
            }
        }
    }

    /// The search reaches node `v`.
    fn enter(&mut self, v: usize, count: &mut usize, stack: &mut Vec<usize>, calls: &mut Vec<(usize, usize)>) {
        self.order[v] = *count;
        self.low[v] = *count;
        *count += 1;
        stack.push(v);
        self.on_stack[v] = true;
        calls.push((v, 0));
    }
}

/// Register a function of an `impl` block (milestone R), keyed
/// `Type::name` by modules.rs: its type must be a struct or enum of the
/// same module, and no other function of the type may have its name.
fn method_name(g: &mut Globals, module: &ast::Module, f: &ast::FnDecl, md: &ast::MethodDecl, diags: &mut Diags) {
    let key = f.name.name.clone();
    let name = key.rsplit("::").next().unwrap_or(&key).to_string();
    let tn = &md.ty.name;
    let tkey = g.key(tn, md.ty.span).into_owned();
    let owner = if is_builtin_type(tn) {
        diags.push(
            Diag::error(md.ty.span, format!("`{tn}` is a built-in type, and built-in types have no methods"))
                .note(None, "methods can be added only to the program's own structs and enums")
                .help(format!("write a function that takes the `{tn}` as a parameter instead")),
        );
        None
    } else if let Some(&id) = g.struct_ids.get(&tkey) {
        Some(Owner::Struct(id))
    } else if let Some(&id) = g.enum_ids.get(&tkey) {
        Some(Owner::Enum(id))
    } else if g.device_ids.contains_key(tn) {
        diags.push(Diag::error(md.ty.span, format!("`{tn}` is a device, not a struct or enum: it can't have methods")).help("write functions that use its registers"));
        None
    } else if g.broken.contains(&tkey) {
        None
    } else if g.func_ids.contains_key(&tkey) || g.global_ids.contains_key(&tkey) || module.mods.items.contains_key(&tkey) {
        diags.push(Diag::error(md.ty.span, format!("`{tn}` isn't a struct or enum, so it can't have methods")));
        None
    } else {
        match g.module_note(tn, md.ty.span, "type") {
            Some(d) => diags.push(d),
            None => diags.error(md.ty.span, format!("unknown type `{tn}`")),
        }
        None
    };
    let Some(owner) = owner else {
        g.broken.push(key);
        return;
    };
    // The same module as the type (`use m.{T}` brings another's in).
    let here = g.mods.at(md.ty.span.lo);
    let decl = match owner {
        Owner::Struct(id) => g.struct_spans[id],
        Owner::Enum(id) => g.enum_spans[id],
    };
    if g.mods.at(decl.lo) != here {
        let tm = g.mods.list[g.mods.at(decl.lo)].name.clone();
        diags.push(
            Diag::error(md.ty.span, format!("methods of `{tkey}` can only be defined in module `{tm}`"))
                .note(Some(decl), format!("`{tkey}` is declared here"))
                .note(None, "an `impl` block must be in the same module as its type, so a type's methods are all in one place")
                .help(format!("write a function here that takes a `{tkey}`, or add the method in module `{tm}`")),
        );
        g.broken.push(key);
        return;
    }
    if matches!(f.abi, ast::FnAbi::Extern(_) | ast::FnAbi::Export(_)) {
        let (word, at) = match f.abi {
            ast::FnAbi::Extern(at) => ("extern", at),
            ast::FnAbi::Export(at) => ("export", at),
            ast::FnAbi::Kl | ast::FnAbi::Intrinsic => unreachable!(),
        };
        diags.push(
            Diag::error(at, format!("an `{word} fn` can't be a method: C names its functions by plain names"))
                .help(format!("declare the `{word} fn` outside the `impl` block, and call it from a method")),
        );
        g.broken.push(key);
        return;
    }
    if let Some(&prev) = g.func_ids.get(&key) {
        diags.push(
            Diag::error(f.name.span, format!("`{tkey}` has two functions named `{name}`"))
                .note(Some(g.funcs[prev].span), "the first is here")
                .note(None, "a type's methods and associated functions share one namespace, across all its `impl` blocks"),
        );
        return;
    }
    // A generic `impl`'s parameters, then the method's own (milestone U).
    let Some(mut generics) = g.impl_generics(md, owner, diags) else {
        g.broken.push(key);
        return;
    };
    let impl_generics = generics.len();
    let id = g.funcs.len();
    generics.extend(declare_params(g, &f.generics, ParamOf::Func(id), None, diags));
    g.func_ids.insert(key.clone(), id);
    g.methods.insert((owner, name.clone()), id);
    g.funcs.push(FnSig {
                regions: None,
        key,
        params: Vec::new(),
        param_names: f.params.iter().map(|p| p.name.name.clone()).collect(),
        ret: Type::Error,
        span: f.name.span,
        abi: f.abi,
        unsafe_: f.unsafe_.is_some(),
        variadic: false,
        method: Some(MethodSig { owner, name, recv: md.recv.map(|(r, _)| r), public: f.public }),
        test: false,
        generics,
        impl_generics,
        trait_fn: None,
        recv: md.recv.map(|(r, _)| r),
        wheres: Vec::new(),
        local_bounds: Vec::new(),
        local_assumptions: Vec::new(),
                t_outlives: Vec::new(),
    });
}

/// A method named like a field of its struct, or a variant of its enum.
fn method_clashes(g: &mut Globals, diags: &mut Diags) {
    let mut found: Vec<(Span, Diag)> = Vec::new();
    let mut out: Vec<(Owner, String)> = Vec::new();
    for f in &g.funcs {
        let Some(m) = &f.method else { continue };
        let (what, at) = match m.owner {
            Owner::Struct(id) => match g.structs[id].fields.iter().position(|(n, _)| *n == m.name) {
                Some(_) => ("field", g.struct_spans[id]),
                None => continue,
            },
            Owner::Enum(id) => match g.enums[id].variants.iter().position(|v| v.name == m.name) {
                Some(_) => ("variant", g.enum_spans[id]),
                // A C-like enum's built-in `from_int` (milestone Q).
                None if !g.enums[id].tagged && m.name == "from_int" => {
                    let tn = g.owner_name(m.owner);
                    out.push((m.owner, m.name.clone()));
                    found.push((
                        f.span,
                        Diag::error(f.span, format!("`{tn}` is a C-like enum, so it has a built-in function `from_int` (an integer to an `Option<{tn}>`), and it can't have a method of that name"))
                            .note(None, format!("`{tn}.from_int(n)` must mean one thing"))
                            .help("rename the method"),
                    ));
                    continue;
                }
                None => continue,
            },
        };
        let tn = g.owner_name(m.owner);
        out.push((m.owner, m.name.clone()));
        let (call, other) = if what == "field" { (format!("`value.{}`", m.name), "a field") } else { (format!("`{tn}.{}`", m.name), "a variant") };
        found.push((
            f.span,
            Diag::error(f.span, format!("`{tn}` has a {what} `{}`, so it can't have a method of that name", m.name))
                .note(Some(at), format!("`{tn}` is declared here"))
                .note(None, format!("{call} must mean one thing: {other} or a method"))
                .help("rename the method"),
        ));
    }
    found.sort_by_key(|(sp, _)| sp.lo);
    for (_, d) in found {
        diags.push(d);
    }
    // The field or variant keeps the name (the method's body is still
    // checked).
    for k in out {
        g.methods.remove(&k);
    }
}

// ---- generics (milestone U) -------------------------------------------

/// Register a list of type parameters (of what `of` says), with their
/// bounds; `no_bounds` names the owner of a list whose parameters take
/// none (a struct's or enum's, D4), whose bounds are reported.
fn declare_params(g: &mut Globals, list: &[ast::GenericParam], of: ParamOf, no_bounds: Option<&str>, diags: &mut Diags) -> Vec<ParamId> {
    let mut out = Vec::new();
    for gp in list {
        let mut written = Vec::new();
        let mut bounds = Bounds::default();
        if let (Some(whose), Some(last)) = (no_bounds, gp.bounds.last()) {
            let at = Span { lo: gp.name.span.hi, hi: last.span.hi };
            diags.push(
                Diag::error(gp.name.span.to(last.span), format!("{whose} type parameters take no bounds: put them on the `impl` or function that needs them"))
                    .note(None, "a bound on a type's parameter would have to be repeated wherever the type is named; Kl's bounds belong to the code that uses the operations (`impl<T: Ord> Stack<T>`)")
                    .fix("remove the bounds", vec![(at, String::new())]),
            );
        } else {
            let mut refs = Vec::new();
            for b in &gp.bounds {
                // A bound is a trait the file sees (milestone W).
                let Some(x) = g.trait_ref(&b.name, "bound", diags) else { continue };
                if x == crate::types::TraitId::Drop {
                    diags.push(traits::drop_bound(b.span, "a bound"));
                    continue;
                }
                // (With arguments or bindings, milestone I: resolved once
                // the types are known, `traits::bound_instances`.)
                if !b.args.is_empty() || !b.bindings.is_empty() || g.traits.defs[x.0].generic() {
                    refs.push((x, b.clone()));
                }
                if !written.contains(&x) {
                    written.push(x);
                }
                g.bound_spans.entry((g.params.len(), x)).or_insert(b.span);
                bounds = bounds.with_supers(x, &g.traits);
            }
            if !refs.is_empty() {
                g.bound_refs.insert(g.params.len(), refs);
            }
        }
        out.push(g.params.len());
        // (A struct's bounds are refused, and removed by the fix.)
        let decl = if no_bounds.is_some() { gp.name.span } else { gp.span };
        g.params.push(ParamDef::new(gp.name.name.clone(), written, bounds, gp.name.span, decl, of));
    }
    out
}

/// The names of type parameters (milestone U): no built-in type's, `Self`
/// or a bound's, nor the name of a type, device, function or top-level
/// variable the item's module sees; and no two of one list, or of a method
/// and its `impl`, alike.
fn param_names(g: &Globals, diags: &mut Diags) {
    for p in &g.params {
        let n = p.name.as_str();
        // A trait's `Self` (milestone W) is the compiler's.
        if matches!(p.of, ParamOf::Trait(_)) {
            continue;
        }
        let why = if n == "Self" || n == "self" {
            Some(("it names the type of an `impl` block".to_string(), None))
        } else if is_builtin_type(n) || crate::types::BuiltinStruct::from_name(n).is_some() {
            Some(("it is a built-in type".to_string(), None))
        } else if Bound::from_name(n).is_some() {
            Some(("it is the name of a bound (a trait from milestone W on)".to_string(), None))
        } else {
            let key = g.key(n, p.span);
            let k = key.as_ref();
            if let Some(&id) = g.struct_ids.get(k) {
                Some((format!("the struct `{n}` has that name"), Some(g.struct_spans[id])))
            } else if let Some(&id) = g.enum_ids.get(k) {
                Some((format!("the enum `{n}` has that name"), Some(g.enum_spans[id])))
            } else if let Some(&id) = g.device_ids.get(n) {
                Some((format!("the device `{n}` has that name"), Some(g.device_spans[id])))
            } else if let Some(&id) = g.func_ids.get(k) {
                Some((format!("the function `{n}` has that name"), Some(g.funcs[id].span)))
            } else {
                g.global_ids.get(k).map(|&id| (format!("the top-level variable `{n}` has that name"), Some(g.globals[id].span)))
            }
        };
        if let Some((why, at)) = why {
            let mut d = Diag::error(p.span, format!("`{n}` can't name a type parameter: {why}")).help("pick another name (type parameters are usually single capitals: `T`, `U`, `K`, `V`)");
            if let Some(at) = at {
                d = d.note(Some(at), "it is declared here");
            }
            diags.push(d);
        }
    }
    // Two parameters of one list, or of a method and its `impl`.
    let mut lists: Vec<&[ParamId]> = Vec::new();
    for s in g.structs.iter().take(g.struct_spans.len()) {
        lists.push(&s.params);
    }
    for e in g.enums.iter().take(g.enum_spans.len()) {
        lists.push(&e.params);
    }
    for f in &g.funcs {
        lists.push(&f.generics);
    }
    let mut seen: Vec<Span> = Vec::new();
    for list in lists {
        for (i, &p) in list.iter().enumerate() {
            let Some(&q) = list[..i].iter().find(|&&q| g.params[q].name == g.params[p].name) else { continue };
            if seen.contains(&g.params[p].span) {
                continue;
            }
            seen.push(g.params[p].span);
            let of_impl = matches!(g.params[q].of, ParamOf::Impl(_)) && !matches!(g.params[p].of, ParamOf::Impl(_));
            let msg = if of_impl {
                format!("the type parameter `{}` is the `impl`'s already", g.params[p].name)
            } else {
                format!("the type parameter `{}` is declared twice", g.params[p].name)
            };
            diags.push(Diag::error(g.params[p].span, msg).note(Some(g.params[q].span), "it is declared here first").help("rename one of them"));
        }
    }
}

/// The refusals of plan §23.7 for a function with type parameters of its
/// own: C knows nothing of them, and nothing could say which types a test
/// or an intrinsic's would be.
fn generic_fn_refusals(f: &ast::FnDecl, diags: &mut Diags) {
    let at = f.generics[0].name.span.to(f.generics[f.generics.len() - 1].span);
    let name = shown(&f.name.name);
    match f.abi {
        ast::FnAbi::Extern(_) => diags.push(Diag::error(at, "an `extern fn` can't be generic: C has no type parameters").help("declare the C function for the types it takes")),
        ast::FnAbi::Export(_) => diags.push(
            Diag::error(at, "an `export fn` can't be generic: C calls one function by one name")
                .help(format!("export a wrapper per type, `export fn {}_i64(...) {{ {}.<i64>(...) }}`", bare(&name), bare(&name))),
        ),
        ast::FnAbi::Intrinsic => diags.push(Diag::error(at, "an `#[intrinsic]` fn can't be generic")),
        ast::FnAbi::Kl => {}
    }
    if f.test.is_some() {
        diags.push(Diag::error(at, "a `test fn` can't be generic: nothing could say which types it is for").help("write a test per type"));
    }
}

/// The expansive-cycle test on the generic types' fields (milestone U,
/// D11; ECMA-335's finite instantiation closure): a template whose fields
/// give a type parameter ever bigger type arguments around a cycle
/// (`struct N<T> { next: box N<[2]T> }`) would need infinitely many
/// instances. Reported at the field, which is cut.
fn type_expansion(g: &mut Globals, structs: &[&ast::StructDecl], enums: &[&ast::EnumDecl], diags: &mut Diags) {
    // An edge `p -> q`: `p` occurs in the type argument given to `q`;
    // growing when that argument isn't `p` itself. And where: the struct
    // or enum (true), its id, and the field (a variant's index and value's
    // index for an enum).
    type Site = (bool, usize, usize, usize);
    let mut edges: Vec<(ParamId, ParamId, bool, Site, Type)> = Vec::new();
    fn walk(t: &Type, d: &Defs, site: Site, edges: &mut Vec<(ParamId, ParamId, bool, Site, Type)>, depth: u32) {
        if depth > 64 {
            return;
        }
        let params_in = |a: &Type, out: &mut Vec<ParamId>| collect_params(a, d, out);
        match t {
            Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => walk(e, d, site, edges, depth + 1),
            Type::Fn(ps, r) => ps.iter().chain(std::iter::once(&**r)).for_each(|x| walk(x, d, site, edges, depth + 1)),
            Type::Struct(id) if d.structs[*id].tuple || d.structs[*id].generic.is_some() => d.structs[*id].fields.iter().for_each(|(_, f)| walk(f, d, site, edges, depth + 1)),
            Type::Tagged(id) if d.enums[*id].generic.is_some() => d.enums[*id].generic.as_ref().unwrap().1.iter().for_each(|a| walk(a, d, site, edges, depth + 1)),
            _ => {
                let Some((is_enum, tm, args)) = crate::types::generic_parts(t, d) else { return };
                let qs = if is_enum { d.enums[tm].params.clone() } else { d.structs[tm].params.clone() };
                for (a, &q) in args.iter().zip(&qs) {
                    let mut ps = Vec::new();
                    params_in(a, &mut ps);
                    for p in ps {
                        edges.push((p, q, *a != Type::Param(p), site, t.clone()));
                    }
                    walk(a, d, site, edges, depth + 1);
                }
            }
        }
    }
    let d = g.defs();
    for id in 0..g.struct_spans.len() {
        if d.structs[id].params.is_empty() {
            continue;
        }
        for (k, (_, f)) in d.structs[id].fields.iter().enumerate() {
            walk(f, &d, (false, id, k, 0), &mut edges, 0);
        }
    }
    for id in 0..g.enum_spans.len() {
        if d.enums[id].params.is_empty() {
            continue;
        }
        for (vi, v) in d.enums[id].variants.iter().enumerate() {
            for (k, f) in v.fields.iter().enumerate() {
                walk(f, &d, (true, id, vi, k), &mut edges, 0);
            }
        }
    }
    let reaches = |from: ParamId, to: ParamId| {
        let mut stack = vec![from];
        let mut seen = vec![from];
        while let Some(x) = stack.pop() {
            if x == to {
                return true;
            }
            for e in edges.iter().filter(|e| e.0 == x) {
                if !seen.contains(&e.1) {
                    seen.push(e.1);
                    stack.push(e.1);
                }
            }
        }
        false
    };
    let mut cut: Vec<Site> = Vec::new();
    for (p, q, growing, site, t) in &edges {
        if !*growing || cut.contains(site) || !reaches(*q, *p) {
            continue;
        }
        cut.push(*site);
        let (is_enum, id, a, b) = *site;
        let (owner, span) = if is_enum {
            let name = &d.enums[id].variants[a].name;
            let span = enums[id].variants.iter().find(|v| v.name.name == *name).and_then(|v| v.fields.as_ref()?.get(b)).map_or(g.enum_spans[id], |t| t.span);
            (d.enums[id].name.clone(), span)
        } else {
            let name = &d.structs[id].fields[a].0;
            let span = structs[id].fields.iter().find(|f| f.name.name == *name).map_or(g.struct_spans[id], |f| f.ty.span);
            (d.structs[id].name.clone(), span)
        };
        let qn = &g.params[*q].name;
        diags.push(
            Diag::error(span, format!("`{owner}` holds a `{}`, which gives `{qn}` a bigger type on a path that comes back to `{owner}`: each instance would need a bigger one, without end", g.show(t)))
                .help("keep the type arguments the same around the cycle (`N<T>`), or make the part that changes a value"),
        );
    }
    for (is_enum, id, a, b) in cut {
        if is_enum {
            g.enums[id].variants[a].fields[b] = Type::Error;
        } else {
            g.structs[id].fields[a].1 = Type::Error;
        }
    }
}

/// The type parameters occurring in `t`.
fn collect_params(t: &Type, d: &Defs, out: &mut Vec<ParamId>) {
    match t {
        Type::Param(p) => {
            if !out.contains(p) {
                out.push(*p);
            }
        }
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => collect_params(e, d, out),
        Type::Fn(ps, r) => ps.iter().chain(std::iter::once(&**r)).for_each(|x| collect_params(x, d, out)),
        Type::Struct(id) if d.structs[*id].tuple || d.structs[*id].generic.is_some() => d.structs[*id].fields.iter().for_each(|(_, f)| collect_params(f, d, out)),
        Type::Tagged(id) if d.enums[*id].generic.is_some() => d.enums[*id].generic.as_ref().unwrap().1.iter().for_each(|a| collect_params(a, d, out)),
        _ => {
            if let Some((_, _, args)) = crate::types::generic_parts(t, d) {
                args.iter().for_each(|a| collect_params(a, d, out));
            }
        }
    }
}

/// The instances of generic types made while the templates' fields
/// weren't all known get their fields (milestone U); from here on an
/// instance gets them when it is made.
fn fill_instances(g: &mut Globals) {
    let ss = g.structs.deferred.borrow_mut().take().unwrap_or_default();
    let es = g.enums.deferred.borrow_mut().take().unwrap_or_default();
    for id in ss {
        let (tm, args) = g.structs[id].inst.clone().expect("an instance");
        let fields = crate::types::struct_inst_fields(tm, &args, g.defs());
        g.structs[id].fields = fields;
    }
    for id in es {
        let (tm, args) = g.enums[id].inst.clone().expect("an instance");
        let fields = crate::types::enum_inst_fields(tm, &args, g.defs());
        for (v, fs) in g.enums[id].variants.iter_mut().zip(fields) {
            v.fields = fs;
        }
    }
}

impl Globals {
    /// The generic struct or enum whose instance `t` is (or holds through
    /// a view, a box or a raw pointer, as `owner_of`), or the struct or
    /// enum itself (milestone U): methods are found through templates.
    #[allow(dead_code)] // the checker asks from U3 on
    pub fn template_of(&self, t: &Type) -> Option<Owner> {
        match owner_of(t)? {
            Owner::Struct(id) => Some(Owner::Struct(self.structs[id].inst.as_ref().map_or(id, |(tm, _)| *tm))),
            Owner::Enum(id) => Some(Owner::Enum(self.enums[id].inst.as_ref().map_or(id, |(tm, _)| *tm))),
        }
    }

    /// `Self` in a function of a generic `impl` (milestone U): the type
    /// with the `impl`'s parameters, `Stack<T>`. None elsewhere. In a
    /// trait (milestone W), its `Self` parameter; in a trait's `impl`, the
    /// `impl`'s type.
    pub fn impl_self(&self, fid: FuncId) -> Option<Type> {
        let f = &self.funcs[fid];
        match f.trait_fn {
            Some(TraitFn::Decl(t, _)) => return Some(Type::Param(self.traits.defs[t.0].self_param)),
            Some(TraitFn::Impl(i, _)) => return Some(self.traits.impls[i].ty.clone()),
            None => {}
        }
        let m = f.method.as_ref().filter(|_| f.impl_generics > 0)?;
        let args: Vec<Type> = f.generics[..f.impl_generics].iter().map(|p| Type::Param(*p)).collect();
        let d = self.defs();
        Some(match m.owner {
            Owner::Struct(s) => Type::Struct(crate::types::struct_instance(s, args, d)),
            Owner::Enum(e) => {
                let id = crate::types::enum_instance(e, args, d);
                self.enums[e].ty(id)
            }
        })
    }

    /// A generic `impl` block's parameters (milestone U), registered once
    /// per block: it is written for all of its type, `impl<T> Stack<T>`,
    /// each parameter once, in order, as the type's arguments (D13). None
    /// after an error in the header (reported).
    fn impl_generics(&mut self, md: &ast::MethodDecl, owner: Owner, diags: &mut Diags) -> Option<Vec<ParamId>> {
        let key = md.ty.span.lo;
        if let Some(r) = self.impl_params.get(&key) {
            return r.clone();
        }
        let (tparams, tn) = match owner {
            Owner::Struct(id) => (self.structs[id].params.clone(), self.structs[id].name.clone()),
            Owner::Enum(id) => (self.enums[id].params.clone(), self.enums[id].name.clone()),
        };
        let header = md.args.last().map_or(md.ty.span, |a| md.ty.span.to(a.span));
        let r = if tparams.is_empty() {
            if md.generics.is_empty() && md.args.is_empty() {
                Some(Vec::new())
            } else {
                diags.push(Diag::error(header, format!("`{tn}` isn't generic, so its `impl` takes no type parameters")).help(format!("write `impl {tn}`")));
                None
            }
        } else {
            let ok = md.args.len() == tparams.len() && md.generics.len() == md.args.len() && md.args.iter().zip(&md.generics).all(|(a, gp)| a.name == gp.name.name);
            if ok {
                Some(declare_params(self, &md.generics, ParamOf::Impl(md.ty.span), None, diags))
            } else {
                let names: Vec<&str> = tparams.iter().map(|&p| self.params[p].name.as_str()).collect();
                let all = names.join(", ");
                diags.push(
                    Diag::error(header, format!("an `impl` of a generic type is written for all of it: `impl<{all}> {tn}<{all}>`"))
                        .note(None, "each of the `impl`'s type parameters is one of the type's arguments, once and in order; methods belong to the whole generic type, never to one of its instances")
                        .help("bounds on the parameters limit the methods to the types that have them: `impl<T: Ord> Stack<T>`"),
                );
                None
            }
        };
        self.impl_params.insert(key, r.clone());
        r
    }
}

/// The error for an array length naming a type parameter (`[size_of(T)]u8`,
/// `[x; size_of(T)]`).
#[track_caller]
pub fn length_names_param(at: Span) -> Diag {
    Diag::error(at, "an array's length can't depend on a type parameter: Kl has no const generics")
        .note(None, "a fixed array's length is one constant, the same for every instance; `size_of(T)` is a constant only per instance")
        .help("use a `[dyn]T` (`alloc([]u8, size_of(T))` makes a `box []u8` of that length)")
}

/// Does the written type `t` hold a projection (milestone I)?
pub fn expr_has_projection(t: &TypeExpr) -> bool {
    match &t.kind {
        TypeExprKind::Name(x) => x.contains('.'),
        TypeExprKind::Qualified(..) => true,
        TypeExprKind::Array(_, e) | TypeExprKind::Slice(e, _) | TypeExprKind::Ptr(e, _) | TypeExprKind::Box(e) | TypeExprKind::Dyn(e) => expr_has_projection(e),
        TypeExprKind::Fn(ps, r) => ps.iter().any(expr_has_projection) || r.as_deref().is_some_and(expr_has_projection),
        TypeExprKind::Generic(_, args) | TypeExprKind::Tuple(args) => args.iter().any(expr_has_projection),
        TypeExprKind::Object(b) => b.args.iter().chain(b.bindings.iter().map(|(_, t)| t)).any(expr_has_projection),
        TypeExprKind::Unit | TypeExprKind::Never => false,
    }
}

/// Does the type `t` name `n` (a type parameter's name) anywhere (milestone
/// I: a trait parameter's default naming a later one)?
pub fn expr_type_names(t: &TypeExpr, n: &str) -> bool {
    match &t.kind {
        TypeExprKind::Name(x) => x == n || x.split('.').next() == Some(n),
        TypeExprKind::Array(_, e) | TypeExprKind::Slice(e, _) | TypeExprKind::Ptr(e, _) | TypeExprKind::Box(e) | TypeExprKind::Dyn(e) => expr_type_names(e, n),
        TypeExprKind::Fn(ps, r) => ps.iter().any(|p| expr_type_names(p, n)) || r.as_ref().is_some_and(|r| expr_type_names(r, n)),
        TypeExprKind::Generic(_, args) | TypeExprKind::Tuple(args) => args.iter().any(|a| expr_type_names(a, n)),
        TypeExprKind::Qualified(t, b, _) => expr_type_names(t, n) || b.args.iter().any(|a| expr_type_names(a, n)),
        TypeExprKind::Object(b) => b.args.iter().chain(b.bindings.iter().map(|(_, t)| t)).any(|a| expr_type_names(a, n)),
        TypeExprKind::Unit | TypeExprKind::Never => false,
    }
}

/// Does the expression `e` (an array's length) write one of the type
/// names `names` (in `size_of(T)`, `align_of(T)`, `offset_of(T, f)`)?
pub fn expr_names_type(e: &ast::Expr, names: &[&str]) -> bool {
    fn ty(t: &TypeExpr, names: &[&str]) -> bool {
        match &t.kind {
            TypeExprKind::Name(n) => names.contains(&n.as_str()),
            TypeExprKind::Array(n, e) => expr_names_type(n, names) || ty(e, names),
            TypeExprKind::Slice(e, _) | TypeExprKind::Ptr(e, _) | TypeExprKind::Box(e) | TypeExprKind::Dyn(e) => ty(e, names),
            TypeExprKind::Fn(ps, r) => ps.iter().any(|p| ty(p, names)) || r.as_ref().is_some_and(|r| ty(r, names)),
            TypeExprKind::Generic(_, args) | TypeExprKind::Tuple(args) => args.iter().any(|a| ty(a, names)),
            TypeExprKind::Unit | TypeExprKind::Never => false,
            TypeExprKind::Qualified(t, b, _) => ty(t, names) || b.args.iter().any(|a| ty(a, names)),
            TypeExprKind::Object(b) => b.args.iter().chain(b.bindings.iter().map(|(_, t)| t)).any(|a| ty(a, names)),
        }
    }
    use ast::ExprKind as E;
    match &e.kind {
        E::Layout(_, t, _) => ty(t, names),
        E::Unary(_, x) | E::Cast(x, _) => expr_names_type(x, names),
        E::Binary(_, a, b) => expr_names_type(a, names) || expr_names_type(b, names),
        _ => false,
    }
}

impl Globals {
    /// The module of klc's library `NAME` of the process family (`process`, `fs`, `child`;
    /// SH0 and SH6a), if the program uses it. (Kept here, at the end of the file, so that the
    /// line numbers the dumps cite for the diagnostics above stay as they were.)
    pub fn family_module(&self, name: &str) -> Option<usize> {
        self.mods.list.iter().position(|m| (m.builtin || m.own_library) && m.name == name)
    }

    /// The modules of the process family the program loads (`process`, `fs`, `child`): they
    /// share klrt.c's KL_PROCESS part and may call its `kl_os_` helpers.
    pub fn family_modules(&self) -> Vec<usize> {
        self.process_module().into_iter().chain(["fs", "child"].iter().filter_map(|n| self.family_module(n))).collect()
    }

    /// The module of `family` (`family_modules`, not empty) a diagnostic names: the first one a
    /// module of the program's own uses itself (`use child;` gives `child`, not the `process`
    /// that `child` loads), or else the first.
    pub fn family_shown(&self, family: &[usize]) -> usize {
        let used = |fm: usize| self.mods.list.iter().enumerate().any(|(i, m)| !m.builtin && !family.contains(&i) && m.uses.iter().any(|(_, id, _)| *id == Some(fm)));
        family.iter().copied().find(|&fm| used(fm)).unwrap_or(family[0])
    }
}

/// klc's `fs` and `child` libraries are for Linux too (SH6a), as `process` (SH0; its refusal is in
/// `collect`): a program that loads one of them for bare metal gets one error per `use` (never in
/// klc's own libraries, so `use child;` reports `child` alone, though `child` uses `process`).
fn baremetal_family_uses(g: &Globals, diags: &mut Diags) {
    for (lib, what) in [("fs", "no files or directories to look at"), ("child", "no processes to run")] {
        let Some(pm) = g.family_module(lib) else { continue };
        for m in g.mods.list.iter().filter(|m| !m.builtin) {
            for (_, _, span) in m.uses.iter().filter(|(n, id, _)| n == lib && *id == Some(pm)) {
                diags.push(
                    Diag::error(*span, format!("module `{lib}` is for programs under Linux, and this one is built for bare metal (klausscpu-none)"))
                        .note(None, format!("on bare metal there is no operating system: {what}"))
                        .help("build with `--target klausscpu-linux`"),
                );
            }
        }
    }
}
