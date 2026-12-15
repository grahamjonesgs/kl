//! The typed tree: the checker's output and the lowering's input.
//!
//! Every expression carries its type, names are resolved to local or
//! function ids, literals have concrete types, built-ins are explicit and
//! `-literal` is folded. Lowering never has to look anything up or infer.

use crate::ast::{BinOp, UnOp};
use crate::device::{RegDef, RegId};
use crate::diag::Span;
use crate::types::{Defs, EnumId, Enums, Structs, Type};

pub type LocalId = usize;
pub type FuncId = usize;
/// Index into `Program::globals`.
pub type GlobalId = usize;

pub struct Program {
    pub structs: Structs,
    pub enums: Enums,
    pub funcs: Vec<Func>,
    /// Every device register (RegAccess::reg indexes this).
    pub regs: Vec<RegDef>,
    /// The function called `main`.
    pub main: FuncId,
    /// Top-level variables (K5).
    pub globals: Vec<Global>,
    /// `klc build --lib` (milestone Q2): a library for a C program, with no
    /// `main`; a constructor initialises the runtime instead.
    pub c_library: bool,
    /// Interrupt handlers and the `every` handler; each body is a function
    /// in `funcs` (with no parameters, returning nothing).
    pub handlers: Vec<Handler>,
    /// The program uses klc's library `os` (milestone S): main passes argc
    /// and argv to the runtime.
    pub os: bool,
    /// The program loads the library `process` (SH0): the runtime is built
    /// with its helpers (decided here, never from the IR text).
    pub process: bool,
    /// The `test fn`s of the program and its modules (milestone P), in
    /// declaration order (the program's file first).
    pub tests: Vec<Test>,
    /// Per function: one of klc's libraries' that takes or returns an f64
    /// (milestone N), lowered only when the program reaches it, so that
    /// the IR of a program using no f64 stays what it was before f64.
    pub lazy: Vec<bool>,
    /// The type parameters of the generic items (milestone U).
    pub params: Vec<crate::types::ParamDef>,
    /// Per function: reached by the build (mono.rs `reached`), so lowered.
    pub reached: Vec<bool>,
    /// The traits and their implementations (milestone W).
    pub traits: crate::types::Traits,
    /// The functions the lowering's helpers call for the program's
    /// implementations (milestone W, mono.rs): (trait, method, type).
    pub impl_fns: std::collections::HashMap<(crate::types::TraitId, usize, Type), FuncId>,
    /// Per module, where its text starts and whether a name of its own
    /// hides the prelude's `drop` (milestone W's review, tools R3): only
    /// where `drop` is the prelude's do messages suggest it.
    pub drop_hidden: Vec<(u32, bool)>,
    /// The source files' texts, with their base positions (names.rs `Globals::texts`, milestone X's
    /// fix), and whether each is klc's library's (its module's, `in_library`, KF8b).
    pub texts: Vec<(usize, String)>,
    pub texts_lib: Vec<bool>,
    /// The associated constants' values, checked (milestone I), by their
    /// index in `Traits::values`.
    pub assoc_values: Vec<Option<Expr>>,
    /// Per type parameter (milestone I, plan §28.19): the cycle of the
    /// expansive-cycle test's graph it is in, if that may grow (a growing
    /// or a projection edge in it); mono.rs's budget counts the instances
    /// recursion through such a cycle makes.
    pub may_grow: Vec<Option<usize>>,
    /// The methods' own `where` bounds on shared projections (milestone
    /// I-b): (parameter, "`Tr.twice`'s `where Self.A: Copy`"), for the
    /// messages (`types::own_where_note`).
    pub own_wheres: Vec<(Type, String)>,
    /// Where a type parameter's projections stopped: (root parameter, the
    /// note, the help) for the error at a use past them (milestone I-b).
    pub proj_stops: Vec<(crate::types::ParamId, String, String)>,
    /// Per function (its span), where the check first lost a type.
    pub lost_at: Vec<(Span, Span)>,
    /// Which functions' type parameters are call-only or result-only
    /// (milestone J, check/callonly.rs), for the tools.
    #[allow(dead_code)] // the unit tests' (check/closures_tests.rs)
    pub verdicts: crate::check::Verdicts,
    /// The type parameters that admit views (milestone V-a), when they
    /// were worked out (a program giving a closure-held view to a type
    /// parameter that isn't call-only).
    pub view_verdicts: Option<crate::check::ViewVerdicts>,
    /// The spans of the calls `c[i]` makes, which the program doesn't
    /// write (the loans' messages, plan §29).
    pub index_calls: std::collections::HashSet<(u32, u32)>,
    /// The admissions of plain view type arguments into klc's audited
    /// library templates (milestone LT2, plan §38.29.12.2, LD221): the
    /// calls the checker admitted one at, and the closure literals whose
    /// parameters are R9's views of plain views.
    pub admitted: Admitted,
    /// The vtables (milestone Y, plan §36.6.2, §36.9): one per (concrete
    /// type, dyn type) a coercion makes, in the order mono.rs made them.
    pub vtables: Vec<Vtable>,
    /// Milestone LT1b-2 (plan §38.30.3 D1): each two-lifetime
    /// declaration's leaves, keyed by its template's id: the maximal
    /// by-value parts whose views all live for one of its lifetimes, by
    /// TH's holder paths, each with that lifetime's index (0 or 1).
    pub lt_leaves: std::collections::HashMap<crate::names::regions::DeclKey, Vec<(Vec<u32>, u8)>>,
    /// Milestone LT2u (LD604): each function's `T: 'a` bounds, by its type
    /// parameters (`static` included).
    pub t_outlives: std::collections::HashMap<FuncId, Vec<(crate::types::ParamId, String)>>,
    /// Milestone LT2u (plan §38.37.2 G3): the regions of each (template,
    /// type arguments) a call with an `Own` admission names, or an admitted
    /// instance is made for: the template's, with a label per class of type
    /// parameters given a plain view. Callers and the instance read the same
    /// value (`regions_of`, `sources_of`, `call_regions`).
    pub inst_regions: std::collections::HashMap<(FuncId, Vec<crate::types::Type>), std::rc::Rc<crate::names::regions::FnRegions>>,
    /// Milestone LT2u (G2): the instances checked as concrete code.
    pub own_instances: std::collections::HashSet<FuncId>,
    /// The last call id the checker gave (`Globals::call_id`): G8's fresh
    /// ids at instances' set calls are taken above it (NIT 2 of the built
    /// review).
    pub last_call_id: u32,
    /// The declarations' name spans of the structs and enums (by template
    /// id; `Globals::struct_spans`, `enum_spans`): where mono reports a
    /// recursive instance holding views (MAJOR 2 of LT2u's fix round 1
    /// check, `lt2u::recursive_views`).
    pub type_spans: (Vec<Span>, Vec<Span>),
    /// Milestone LT1+ (plan §38.35 F8, LD517): the program has an F8 form
    /// (`&x` of a `str` local, ...) or an F8 position in a signature; then
    /// `Defs::f8`.
    pub f8: bool,
    /// Milestone LT1+ (F8, LD532): the spans of the `&` expressions that are
    /// F8 forms (check.rs lifted their refusal).
    pub f8_forms: std::collections::HashSet<(u32, u32)>,
    /// Milestone LT1+ (LD723, LT1p-c8): the locals (their names' spans)
    /// whose written type is an F8 view's: no F8 view may be given to one.
    pub f8_written: std::collections::HashSet<(u32, u32)>,
    /// Milestone LT1+ (F9, LD543): each function's F8 locals (its F8
    /// parameters and the locals given F8 views), by the walk (check/f8walk.rs).
    pub f8_locals: std::collections::HashMap<usize, std::collections::BTreeSet<usize>>,
    /// Milestone LT1+ (F8, LD720 as LT1p-c7 scoped it): the functions
    /// (templates) where an F8 view may be: one with an F8 form, an F8
    /// parameter or result, or a call of a function with an F8 position.
    /// `Defs::f8` is on only while borrow.rs checks one of them
    /// (`with_f8`), so an F8 form leaves every other function as main
    /// checks it.
    pub f8_fns: std::collections::HashSet<usize>,
    /// `Defs::f8` now (`with_f8`): false outside borrow.rs's check of an
    /// F8 function.
    pub f8_on: std::cell::Cell<bool>,
}

/// A call's id (milestone LT2, plan §38.29.13.1, LD249): the checker gives
/// every `H::Call` and `H::DynCall` it makes a new one; mono's clones keep
/// it, so an instance's calls have their template's ids. `CallId::NONE` on
/// the calls klc makes after checking (mono's dispatch, the entry
/// wrappers), which the admitted instances' flag covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CallId(pub u32);

impl CallId {
    pub const NONE: CallId = CallId(0);

    pub fn is_some(self) -> bool {
        self.0 != 0
    }
}

/// What the checker admitted (milestone LT2, plan §38.29.12.2, LD221,
/// LD238): every LT2 rule keys on these records, never on a type's shape.
#[derive(Clone, Debug, Default)]
pub struct Admitted {
    /// The calls at which a plain view type argument was admitted into the
    /// audited set (check/plainargs.rs).
    pub calls: std::collections::HashSet<CallId>,
    /// The closure literals (their body functions) written at an admitted
    /// call whose parameters include R9's views of plain views, with those
    /// parameters' locals in the body.
    pub closures: std::collections::HashMap<FuncId, Vec<LocalId>>,
    /// While checking: those closures by their struct, with the indexes
    /// of those parameters (made `closures` once bodies have their ids).
    pub closure_structs: Vec<(crate::types::StructId, Vec<usize>)>,
    /// Debug builds: the calls whose plain view type arguments one of
    /// `targs_ok`'s exemptions took (the debug assertion's other half).
    pub exempt: std::collections::HashSet<CallId>,
    /// Milestone LT2u (plan §38.37.2 G1): the calls at which a plain view
    /// type argument was admitted into a program's template (an `Own`
    /// record): made only where main reports U's refusal.
    pub own: std::collections::HashSet<CallId>,
    /// Milestone LT2u (G6): the function values of a program's templates
    /// given a plain view, by (template, type arguments).
    pub own_values: std::collections::HashSet<(FuncId, Vec<crate::types::Type>)>,
    /// Milestone LT2x (plan §38.36.2, X2): the spans of the coercions of a
    /// view-like value into a `box dyn` at a non-`'static` position, which
    /// the checker accepted. A function whose body has one is active (T1);
    /// mono_dyn.rs's invariant 3 skips them (X9).
    pub boxed_views: std::collections::HashSet<(u32, u32)>,
    /// Whether any function writes a `+ 'a` object bound or any coercion
    /// was recorded (milestone LT2x): else no function is active, and
    /// borrow.rs looks no further (worked out once).
    pub lt2x_any: std::cell::Cell<Option<bool>>,
    /// X10 lifted R3′ for a `collect` into `[dyn]str` somewhere.
    pub str_collect: bool,
    /// Milestone LT2w (plan §38.38, LD675): the admitted calls given a
    /// writable plain view, or W2's element (`iter_mut()` over `[dyn]Rest`):
    /// R5's borrows of their results are clamped in borrow.rs.
    pub w_calls: std::collections::HashSet<CallId>,
}

impl Admitted {
    /// May any function of `prog` be active (milestone LT2x, T1–T3)?
    pub fn lt2x(&self, funcs: &[Func]) -> bool {
        if let Some(b) = self.lt2x_any.get() {
            return b;
        }
        let b = self.lt2x_now(funcs);
        self.lt2x_any.set(Some(b));
        b
    }

    /// `lt2x`'s answer now, without filling its cache (`klc dump-hir`:
    /// filling it at hook B would be wrong, since mono adds functions).
    pub fn lt2x_now(&self, funcs: &[Func]) -> bool {
        !self.boxed_views.is_empty() || funcs.iter().any(|f| f.regions.as_ref().is_some_and(|r| r.any_obj()))
    }

    pub fn call(&self, id: CallId) -> bool {
        id.is_some() && self.calls.contains(&id)
    }

    /// A call with an `Own` admission (milestone LT2u).
    pub fn own(&self, id: CallId) -> bool {
        id.is_some() && self.own.contains(&id)
    }

    /// Any admission at all, LT2's or LT2u's (LT2w's `w_calls` are among
    /// `calls`).
    pub fn any(&self) -> bool {
        !self.calls.is_empty() || !self.own.is_empty() || !self.own_values.is_empty()
    }

    /// An admitted call with a writable plain view (milestone LT2w).
    pub fn w_call(&self, id: CallId) -> bool {
        id.is_some() && self.w_calls.contains(&id)
    }

    /// The R9 parameters of function `id` (an admitted closure's body).
    pub fn r9(&self, id: FuncId) -> &[LocalId] {
        self.closures.get(&id).map_or(&[], |v| &v[..])
    }
}

/// A vtable (milestone Y, plan §36.6.2): for the concrete type behind a
/// trait object of dyn type `dt`, the function in each slot the program
/// calls (None: a slot no call reaches, YD9), and its symbol.
#[derive(Clone, Debug)]
pub struct Vtable {
    pub concrete: Type,
    pub dt: crate::types::DynTrait,
    pub slots: Vec<Option<SlotFn>>,
    /// Its symbol (quoted) and its name in debug information.
    pub sym: (String, String),
    /// A view-like concrete type behind a `box dyn` (milestone LT2x, a
    /// coercion the checker recorded, LD598): its by-value slots are
    /// filled, as any boxed type's.
    pub boxed: bool,
}

/// What a vtable's slot holds (plan §36.6.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotFn {
    /// The function itself: it takes the data's address as its receiver.
    Direct(FuncId),
    /// A by-value method (`self: Self`, `call_once`): a shim copies the
    /// value out of the block, frees the block, and calls it.
    ByValue(FuncId),
    /// A function value's `call`/`call_mut`: a shim loads the `fn` pointer
    /// from the block, tests it for null and calls it (`ByValue`'s
    /// `call_once` frees the block too).
    FnPtr,
    /// A function value's `call_once`.
    FnPtrOnce,
    /// A view closure's `call`/`call_mut` (YD33): a shim copies the closure
    /// out of the block and calls its body (which takes it by value).
    CopyThen(FuncId),
    /// A capture-free closure's slot: a shim drops the receiver and calls
    /// the body; `ByValue` frees the block too (`once`).
    NoRecv(FuncId, bool),
    /// `call_once` of a closure whose body takes a view of it: a shim
    /// copies the closure out of the block, frees the block, calls the
    /// body with the copy's address, then drops the copy (J's rule).
    OnceRef(FuncId),
    /// The slot of a `box dyn F` boxed again (YD31): a shim loads the inner
    /// trait object from the block and calls through its vtable's slot (by
    /// value: the inner box moved out and the outer block freed first).
    Forward(usize),
    ForwardOnce(usize),
}

/// A `test fn` (milestone P).
#[derive(Clone, Debug)]
pub struct Test {
    /// The test's function.
    pub func: FuncId,
    /// What the test program's entry calls: the function itself, or for
    /// one returning a `Result`, a wrapper that panics on an `Err`.
    pub run: FuncId,
    /// As `klc test` shows it: `name`, or `module.name` in a module.
    pub name: String,
    /// The test's name in its declaration.
    pub span: Span,
    /// In one of klc's built-in libraries (lib/*.kl) the program uses:
    /// not run by the program's `klc test` (`klc test lib/NAME.kl` runs
    /// them), and never lowered.
    pub library: bool,
}

/// The error type of `fn main() -> Result<(), E>`, which says how main
/// prints an `Err(e)` before it exits with status 1 (check.rs
/// `main_wrapper`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MainErr {
    /// `os.Error`: its errno's message.
    Errno,
    /// Any other value, printed as `print` prints it (milestone P; S took
    /// only C-like enums, str and String); an owner (`box`, `[dyn]`,
    /// String) is then freed.
    Value,
}

/// A top-level variable and its constant initial value.
#[derive(Clone)]
pub struct Global {
    pub name: String,
    pub ty: Type,
    pub mutable: bool,
    /// Every access is volatile.
    pub shared: bool,
    pub init: Expr,
    /// Where it is declared (its name), for debug info.
    pub span: Span,
    /// `#[link_section = "..."]` (milestone H): the ELF section it goes in.
    pub section: Option<String>,
    /// `#[align(N)]` (milestone H): at least N-aligned.
    pub align: Option<u128>,
    /// `extern let` or `extern var` (milestone Q2): C defines it, under the
    /// C symbol of its name; `init` is `()` and unused.
    pub extern_: bool,
}

pub struct Handler {
    pub kind: HandlerKind,
    /// The interrupt source (0 for `every`, the timer).
    pub source: u32,
    /// Written when the handler starts (a level-triggered source's
    /// acknowledge).
    pub ack: Option<(RegId, u64)>,
    pub func: FuncId,
}

pub enum HandlerKind {
    /// `interrupt Dev.name { }` (bare metal only).
    Interrupt(String),
    /// `every N ms { }`, with N in milliseconds.
    Every(u64),
}

impl Program {
    /// Milestone LT1b-2: the leaves of `t`'s declaration if it is one of
    /// two lifetimes (an instance's are its template's).
    pub fn two_lts(&self, t: &Type) -> Option<&Vec<(Vec<u32>, u8)>> {
        use crate::names::regions::DeclKey;
        let k = match t {
            Type::Struct(id) => DeclKey::Struct(self.structs.get(*id)?.inst.as_ref().map_or(*id, |x| x.0)),
            Type::Tagged(id) | Type::Enum(id) => DeclKey::Enum(self.enums.get(*id)?.inst.as_ref().map_or(*id, |x| x.0)),
            _ => return None,
        };
        self.lt_leaves.get(&k)
    }

    /// Milestone LT1b-2 (plan §38.30.3 D3, LD273): the leaves of a split
    /// value's type `t`, a two-lifetime declaration whose instance's type
    /// arguments hold no view (any other is LT1's, whole).
    pub fn split_leaves(&self, t: &Type) -> Option<&Vec<(Vec<u32>, u8)>> {
        let d = self.defs();
        let args = match t {
            Type::Struct(id) => self.structs.get(*id)?.inst.as_ref().map(|x| &x.1),
            Type::Tagged(id) | Type::Enum(id) => self.enums.get(*id)?.inst.as_ref().map(|x| &x.1),
            _ => None,
        };
        if args.is_some_and(|a| a.iter().any(|x| crate::types::view_like(x, &d))) {
            return None;
        }
        self.two_lts(t)
    }

    /// Milestone LT1b-2 (D3): a split position's type `t`, a split value by
    /// value (`false`) or a `*`/`*const` view of one (`true`): with the
    /// declaration's type and its leaves.
    pub fn split_ty(&self, t: &Type) -> Option<(bool, Type, &Vec<(Vec<u32>, u8)>)> {
        match t {
            Type::Ptr(e, crate::types::View::Mut | crate::types::View::Const) => self.split_leaves(e).map(|l| (true, (**e).clone(), l)),
            _ => self.split_leaves(t).map(|l| (false, t.clone(), l)),
        }
    }

    /// The timer's period in milliseconds for the `every` handlers, if the
    /// program has any: the one handler's period, or (milestone Q) the
    /// greatest common divisor of their periods, the tick from which a
    /// dispatcher runs each when it is due on bare metal (lower.rs
    /// `every_dispatcher`; hosted, several are dispatched by the runtime
    /// from a one-shot timer, milestone Q2).
    pub fn every_ms(&self) -> Option<u64> {
        self.every_periods().into_iter().reduce(gcd)
    }

    /// The `every` handlers' periods in milliseconds, in declaration order.
    pub fn every_periods(&self) -> Vec<u64> {
        self.handlers
            .iter()
            .filter_map(|h| match h.kind {
                HandlerKind::Every(ms) => Some(ms),
                HandlerKind::Interrupt(_) => None,
            })
            .collect()
    }
}

/// A register, or a field of one, as read or written.
#[derive(Clone, Debug)]
pub struct RegAccess {
    pub reg: RegId,
    /// The field's lowest bit and width; None for the whole register.
    pub field: Option<(u32, u32)>,
    /// The value's type: the register side's integer type, or the field's
    /// (bool, an unsigned integer or a C-like enum).
    pub ty: Type,
}

/// `wait change REG [from OLD] [within T else { ... }]`.
#[derive(Clone)]
pub struct RegWait {
    pub acc: RegAccess,
    /// The value it must differ from, of the access's type; None: the
    /// register's value when the wait starts.
    pub old: Option<Expr>,
    /// The timeout (an integer, in units of `scale` ms: 1 or 1000), and the
    /// block that runs when it passes without a change.
    pub within: Option<(Expr, u64, Block)>,
}

impl Program {
    /// The name users see for function `f` in a message (milestone W's
    /// review, core m-6): a trait `impl`'s method as `Square.area`
    /// (`Wrap<i64>.eq` for an instance of a generic `impl`), a trait's
    /// provided body at a type as `Wrap<i64>.ne`, a generic function's
    /// instance with its type arguments as written (`gdrop<Option<box
    /// i64>>`), any other as `names::shown` gives it, with klc's internal
    /// modules as users write them (`cmp.max`). Never an internal key
    /// (`impl#N::m`) or a symbol's form.
    /// A closure's body (or an instance of one), as messages show the
    /// closure: `{closure@main.kl:12:15}` (milestone J).
    pub fn closure_shown(&self, f: FuncId) -> Option<String> {
        let base = self.funcs.get(f)?.inst.as_ref().map_or(f, |(b, _)| *b);
        if !self.funcs.get(base)?.name.contains("{closure#") {
            return None;
        }
        self.structs.iter().find_map(|s| s.closure.as_ref().filter(|c| c.body == base).map(|c| c.shown.clone()))
    }

    pub fn fn_shown(&self, f: FuncId) -> String {
        if let Some(c) = self.closure_shown(f) {
            return c;
        }
        use crate::types::{type_name, Form};
        let d = self.defs();
        let (base, targs) = self.funcs[f].inst.clone().unwrap_or((f, Vec::new()));
        let list = |ts: &[Type]| if ts.is_empty() { String::new() } else { format!("<{}>", ts.iter().map(|t| type_name(t, d, Form::Shown)).collect::<Vec<_>>().join(", ")) };
        // A trait `impl`'s method: its type's, the `impl`'s parameters
        // given by the instance's first type arguments.
        for im in &self.traits.impls {
            if let Some(mi) = im.methods.iter().position(|m| *m == Some(base)) {
                let k = im.params.len().min(targs.len());
                let map: Vec<(crate::types::ParamId, Type)> = im.params.iter().copied().zip(targs[..k].iter().cloned()).collect();
                let ty = crate::types::subst(&im.ty, &map, d);
                let m = self.traits.defs.get(im.trait_.0).and_then(|t| t.methods.get(mi)).map_or("?", |m| m.name.as_str());
                return format!("{}.{m}{}", type_name(&ty, d, Form::Shown), list(&targs[k..]));
            }
        }
        // A trait's method (a provided body) at a type: `Self` first.
        if let Some((t, mi)) = crate::types::trait_method_of(base, &d)
            && let Some(st) = targs.first()
        {
            let m = &self.traits.defs[t.0].methods[mi].name;
            return format!("{}.{m}{}", type_name(st, d, Form::Shown), list(&targs[1..]));
        }
        let name = crate::modules::shown_key(&crate::names::shown(&self.funcs[base].name)).into_owned();
        format!("{name}{}", list(&targs))
    }

    /// Is `f` (or the template it is an instance of) a trait's method or
    /// a trait `impl`'s (milestone W)?
    pub fn is_trait_fn(&self, f: FuncId) -> bool {
        let base = self.funcs[f].inst.as_ref().map_or(f, |(g, _)| *g);
        self.funcs[base].name.contains('#') || crate::types::trait_method_of(base, &self.defs()).is_some()
    }

    /// Is `f` a trait's method (milestone LT1x, plan §38.28 R1 (e), R3,
    /// LD152): an `impl`'s (`Drop`'s included), or a trait's provided body,
    /// or an instance of one? Decided on the program, not on the `Func`: a
    /// provided body is the trait declaration's own function, whose
    /// `trait_decl` is None, as are its instances' (the review's MAJOR 1).
    pub fn is_trait_method(&self, f: FuncId) -> bool {
        let base = self.funcs[f].inst.as_ref().map_or(f, |(g, _)| *g);
        self.funcs[f].trait_decl.is_some() || self.funcs[base].trait_decl.is_some() || crate::types::trait_method_of(base, &self.defs()).is_some()
    }

    /// The name of function `f` in a message: `fn_shown`'s for a trait's
    /// or a trait `impl`'s method (milestone W's review, core m-6), else
    /// its name as before W (`names::shown`).
    pub fn msg_name(&self, f: FuncId) -> String {
        // A closure's body (milestone J): the closure, as messages show it.
        if let Some(c) = self.closure_shown(f) {
            return c;
        }
        // LT2's built-in methods' functions (milestone LT2): the method.
        match self.funcs[f].name.as_str() {
            "$iter.iter_of" => return "iter".into(),
            "$iter.iter_mut_of" => return "iter_mut".into(),
            "$iter.Bytes::of" => return "bytes".into(),
            _ => {}
        }
        if self.is_trait_fn(f) { self.fn_shown(f) } else { crate::names::shown(&self.funcs[f].name) }
    }

    /// The text of `pos`'s file before it, and after it (empty if
    /// unknown).
    pub fn text_around(&self, pos: u32) -> (&str, &str) {
        let pos = pos as usize;
        match self.texts.iter().rev().find(|(b, _)| *b <= pos) {
            Some((base, text)) if pos - base <= text.len() => text.split_at(pos - base),
            _ => ("", ""),
        }
    }

    /// Does `drop`, written at `pos`, mean the prelude's (no name of the
    /// module's own hides it)?
    pub fn drop_is_prelude(&self, pos: u32) -> bool {
        self.drop_hidden.iter().rev().find(|(base, _)| *base <= pos).is_none_or(|(_, hidden)| !hidden)
    }

    /// `f`'s regions when its calls and returns are routed by them
    /// (milestone LT1): an instance's are its template's.
    pub fn regions_of<'p>(&'p self, f: &'p Func) -> Option<&'p crate::names::regions::FnRegions> {
        // (An instance given a plain view, milestone LT2u G3: its own.)
        if let Some(r) = self.inst_regions_of(f) {
            return Some(r);
        }
        let t = f.inst.as_ref().map_or(f, |(g, _)| &self.funcs[*g]);
        t.regions.as_deref().filter(|r| r.by_regions)
    }

    /// An instance's G3 regions (milestone LT2u), if it is one given a
    /// plain view.
    pub fn inst_regions_of(&self, f: &Func) -> Option<&crate::names::regions::FnRegions> {
        if self.inst_regions.is_empty() {
            return None;
        }
        let (g, targs) = f.inst.as_ref()?;
        self.inst_regions.get(&(*g, targs.clone())).map(|r| &**r)
    }

    /// The regions a call of `f` with type arguments `targs` is routed by
    /// (milestone LT2u G3: a template's call with an `Own` admission takes
    /// its instance's), else `regions_of`.
    pub fn call_regions(&self, f: FuncId, targs: &[crate::types::Type]) -> Option<&crate::names::regions::FnRegions> {
        if !targs.is_empty()
            && !self.inst_regions.is_empty()
            && let Some(r) = self.inst_regions.get(&(f, targs.to_vec()))
        {
            return Some(r);
        }
        self.regions_of(&self.funcs[f])
    }

    /// `sources_of` for a call with type arguments `targs` (milestone LT2u).
    pub fn call_sources(&self, f: FuncId, targs: &[crate::types::Type]) -> Vec<usize> {
        if !targs.is_empty()
            && !self.inst_regions.is_empty()
            && let Some(r) = self.inst_regions.get(&(f, targs.to_vec()))
        {
            return r.sources();
        }
        self.sources_of(&self.funcs[f])
    }

    pub fn defs(&self) -> Defs<'_> {
        Defs { structs: &self.structs, enums: &self.enums, params: &self.params, traits: &self.traits, f8: self.f8_on.get() }
    }

    /// Is function `id` (an instance: its template) one where an F8 view
    /// may be (milestone LT1+, LD720, `f8_fns`)?
    pub fn f8_fn(&self, id: usize) -> bool {
        self.f8 && self.f8_fns.contains(&self.funcs.get(id).and_then(|f| f.inst.as_ref()).map_or(id, |(t, _)| *t))
    }

    /// `k` run with `Defs::f8` on exactly when `id` is an F8 function
    /// (milestone LT1+, LD720): borrow.rs's check of one function.
    pub fn with_f8<R>(&self, id: usize, k: impl FnOnce() -> R) -> R {
        let old = self.f8_on.replace(self.f8_fn(id));
        let r = k();
        self.f8_on.set(old);
        r
    }

    /// The `impl`'s function a call of trait method `f` reaches when its
    /// `Self` (`targs[0]`) is a concrete view struct, or a view of one, that
    /// has the method in its own `impl` (milestone V-b, Vbf-2: borrow.rs's;
    /// own.rs's too since OWNFIX, LD350).
    pub fn vs_impl_fn(&self, f: FuncId, targs: &[crate::types::Type]) -> Option<FuncId> {
        let d = self.defs();
        let st = targs.first()?;
        let st = crate::types::viewed_struct(st, &d).unwrap_or_else(|| st.clone());
        if !crate::types::view_struct(&st, &d) || crate::types::has_param(&st, &d) {
            return None;
        }
        let (t, mi) = crate::types::trait_method_of(f, &d)?;
        let h = crate::types::head_of(&st, &d)?;
        let i = *self.traits.table.get(&(t, h))?;
        // (A method with type parameters of its own: its template, whose
        // signature and held class stand for every instance, Vbf-15.)
        self.traits.impls[i].methods.get(mi).copied().flatten()
    }

    /// Can't the callee `f`'s declaration vouch for what a view result of
    /// its call (type `ty`, arguments `args`) views (own.rs, OWNFIX,
    /// LD351)? So when `f` is a trait's method (its declaration or a
    /// provided one) or an `impl`'s, its declared result isn't a view but
    /// the call's is (a view only through an associated type, `Self` or a
    /// type parameter: `Self.Out = str`), `sources_of` finds nothing, and
    /// an argument is or holds a view: the result may view what it views.
    pub fn unvouched_result(&self, f: FuncId, ty: &crate::types::Type, args: &[Expr]) -> bool {
        let d = self.defs();
        let fd = &self.funcs[f];
        crate::types::view_like(ty, &d)
            && !crate::types::view_like(&fd.ret, &d)
            && self.sources_of(fd).is_empty()
            && (fd.trait_decl.is_some() || crate::types::trait_method_of(f, &d).is_some())
            && args.iter().any(|a| crate::types::view_like(&a.ty, &d) || crate::types::holds_held(&a.ty, &d))
    }

    /// The view sources of `f`'s calls (plan §9.5's one-input rule): the
    /// parameters its result may view. For an instance they are its
    /// template's (plan §23.14, invariant 9), computed from the template's
    /// parameter and result types together: an instance's signature may
    /// let more parameters reach the result (`get<i64>(s: *const
    /// Stack<i64>, k: *const i64) -> *const i64`) than its body can view,
    /// and mixing a template's parameters with an instance's result finds
    /// none (plan §23.17, the review's B1).
    pub fn sources_of(&self, f: &Func) -> Vec<usize> {
        if let Some(r) = self.inst_regions_of(f) {
            return r.sources();
        }
        let t = f.inst.as_ref().map_or(f, |(g, _)| &self.funcs[*g]);
        // A signature routed by its lifetimes (milestone LT1, LD33): the
        // parameters the result's lifetimes route from.
        if let Some(r) = t.regions.as_ref().filter(|r| r.by_regions) {
            return r.sources();
        }
        // A trait `impl`'s method: the trait's declaration (milestone W);
        // its own where the declared result is a view only through an
        // associated type the `impl` makes a view (milestone V-b, plan
        // §37.9.1, VB15: main refuses every such `impl`).
        let d = self.defs();
        let t = match t.trait_decl {
            Some(dc) if !crate::types::view_like(&self.funcs[dc].ret, &d) && crate::types::view_like(&t.ret, &d) => t,
            Some(dc) => &self.funcs[dc],
            None => t,
        };
        let params: Vec<crate::types::Type> = t.params.iter().map(|&p| t.locals[p].ty.clone()).collect();
        crate::types::view_sources(&params, &t.ret, &self.defs()).unwrap_or_default()
    }
}

#[derive(Clone)]
pub struct Func {
    pub name: String,
    /// Locals of the parameters, in order.
    pub params: Vec<LocalId>,
    pub ret: Type,
    /// Every local of the function (parameters, `let`/`var`, loop
    /// variables), indexed by `LocalId`. Shadowing makes new locals.
    pub locals: Vec<Local>,
    pub body: Block,
    /// The name (a handler's declaration), and the body's closing brace,
    /// for debug info.
    pub span: Span,
    pub end: Span,
    /// `extern fn` (a C function: no body, not lowered, only declared) or
    /// `export fn` (lowered as usual, plus a C wrapper), milestone F.
    pub abi: crate::ast::FnAbi,
    /// An `extern fn` declared with `...` (milestone Q2): its calls pass
    /// more arguments than `params`, promoted as C promotes them.
    pub variadic: bool,
    /// A generic function's type parameters (milestone U): a *template*,
    /// checked but never lowered (its instances are).
    pub tparams: Vec<crate::types::ParamId>,
    /// How many of `tparams` are its `impl`'s (a method's), first.
    pub impl_tparams: usize,
    /// An instance (mono.rs): its template and type arguments, its symbol
    /// (quoted, `"kl::max<i64>"`) and its name in debug information
    /// (`max<i64>`), made by types.rs `type_name` (D16).
    pub inst: Option<(FuncId, Vec<Type>)>,
    pub sym: Option<(String, String)>,
    /// A function of a trait's `impl` (milestone W): the trait's method it
    /// implements (its declaration), whose signature gives its calls' view
    /// sources (plan §25.10, invariant 4).
    pub trait_decl: Option<FuncId>,
    /// The owning parameters' automatic drops (milestone A, plan §27.8),
    /// in order: dropped at the function's exits after the body's locals,
    /// the last first.
    pub param_drops: Vec<ScopeDrop>,
    /// Its lifetimes (milestone LT1, plan §38.5.1): an instance's are its
    /// template's.
    pub regions: Option<std::rc::Rc<crate::names::regions::FnRegions>>,
}

impl Func {
    /// A C function (`extern fn`): its body is empty and isn't checked or
    /// lowered.
    pub fn is_extern(&self) -> bool {
        matches!(self.abi, crate::ast::FnAbi::Extern(_))
    }

    /// An `#[intrinsic]` (milestone H): no body; each call is lowered by
    /// klc (lower/intrinsics.rs).
    pub fn is_intrinsic(&self) -> bool {
        matches!(self.abi, crate::ast::FnAbi::Intrinsic)
    }

    /// No body to check or lower: an `extern fn` or an intrinsic.
    pub fn bodiless(&self) -> bool {
        self.is_extern() || self.is_intrinsic()
    }
}

#[derive(Clone)]
pub struct Local {
    pub name: String,
    pub ty: Type,
    /// Where it is declared (for messages).
    pub span: Span,
    /// A parameter of the function.
    pub param: bool,
}

#[derive(Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub tail: Option<Box<Expr>>,
    pub ty: Type,
    /// The closing brace (milestone A: where the block's drops are, for
    /// debug information); empty for a block klc made.
    pub end: Span,
    /// The automatic drops of the block's locals (milestone A, plan §27.8):
    /// each after the statement at its index (a `let`), on the block's
    /// list of what runs at its exits, interleaved with its `defer`s.
    pub drops: Vec<(usize, ScopeDrop)>,
}

impl Block {
    /// A block klc makes (a desugaring): no closing brace, no drops yet.
    pub fn new(stmts: Vec<Stmt>, tail: Option<Box<Expr>>, ty: Type) -> Block {
        Block { stmts, tail, ty, end: Span::default(), drops: Vec::new() }
    }
}

/// Which `return`, `break` or `continue` an exit is (milestone A): numbered
/// per function by drops.rs, so that a drop's plan can differ from exit to
/// exit. 0 is none (not numbered yet).
pub type ExitId = u32;

/// How an automatic drop drops a value at one point (milestone A, plan
/// §27.4): what is still held there.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Plan {
    /// Nothing: moved on every path, or empty.
    #[default]
    None,
    /// All of it: W's drop helper (a zero value drops to nothing).
    Whole,
    /// A struct's or tuple's fields (by index), each by its plan.
    Parts(Vec<(u32, Plan)>),
    /// A box: its target by the plan, then its block freed (nothing when
    /// it is null).
    Box(Box<Plan>),
    /// An enum: for each variant (by index) whose payloads are held, each
    /// payload (by index) by its plan, after a test of the tag.
    Variants(Vec<(u32, Vec<(u32, Plan)>)>),
}

impl Plan {
    pub fn is_none(&self) -> bool {
        *self == Plan::None
    }
}

/// The plans of one value at each point where it may be dropped
/// (milestone A): its scope's own end, and each exit leaving the scope
/// early (a missing exit drops nothing).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DropPlans {
    pub end: Plan,
    pub exits: Vec<(ExitId, Plan)>,
}

impl DropPlans {
    /// The plan at the scope's end (`None`) or at exit `x`.
    pub fn at(&self, x: Option<ExitId>) -> &Plan {
        static NONE: Plan = Plan::None;
        match x {
            None => &self.end,
            Some(x) => self.exits.iter().find(|(e, _)| *e == x).map_or(&NONE, |(_, p)| p),
        }
    }

    /// Nothing is dropped anywhere.
    pub fn is_none(&self) -> bool {
        self.end.is_none() && self.exits.iter().all(|(_, p)| p.is_none())
    }
}

/// A local's automatic drop (milestone A): a `let`'s, a parameter's, a
/// `match` binding's. `temp`: a method's temporary receiver (`self$T.f$`),
/// which lives as a temporary of the enclosing statement (plan §27.3.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeDrop {
    pub local: LocalId,
    pub plans: DropPlans,
    pub temp: bool,
}

#[derive(Clone)]
pub enum Stmt {
    Let(LocalId, Expr),
    /// `place = value`. The place is a Local, Field or Index expression.
    /// The plan drops the place's old value after the new one is stored
    /// (milestone A, plan §27.3.4).
    Assign(Expr, Expr, Plan),
    /// `place op= value`: the place is evaluated once.
    CompoundAssign(BinOp, Expr, Expr),
    /// `defer stmt`: lowered at every exit from the enclosing block.
    Defer(Box<Stmt>),
    Expr(Expr),
}

#[derive(Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Type,
    pub span: Span,
}

/// An atomic operation (milestone H): Rust's names on its atomic integers
/// (and, since milestone Q2, its `AtomicBool`'s).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomicOp {
    Load,
    Store,
    Swap,
    CompareExchange,
    FetchAdd,
    FetchSub,
    FetchAnd,
    FetchOr,
    FetchXor,
    FetchMax,
    FetchMin,
    FetchNand,
}

impl AtomicOp {
    pub const ALL: [AtomicOp; 12] = [
        AtomicOp::Load,
        AtomicOp::Store,
        AtomicOp::Swap,
        AtomicOp::CompareExchange,
        AtomicOp::FetchAdd,
        AtomicOp::FetchSub,
        AtomicOp::FetchAnd,
        AtomicOp::FetchOr,
        AtomicOp::FetchXor,
        AtomicOp::FetchMax,
        AtomicOp::FetchMin,
        AtomicOp::FetchNand,
    ];

    pub fn name(self) -> &'static str {
        match self {
            AtomicOp::Load => "load",
            AtomicOp::Store => "store",
            AtomicOp::Swap => "swap",
            AtomicOp::CompareExchange => "compare_exchange",
            AtomicOp::FetchAdd => "fetch_add",
            AtomicOp::FetchSub => "fetch_sub",
            AtomicOp::FetchAnd => "fetch_and",
            AtomicOp::FetchOr => "fetch_or",
            AtomicOp::FetchXor => "fetch_xor",
            AtomicOp::FetchMax => "fetch_max",
            AtomicOp::FetchMin => "fetch_min",
            AtomicOp::FetchNand => "fetch_nand",
        }
    }

    pub fn from_name(n: &str) -> Option<AtomicOp> {
        AtomicOp::ALL.into_iter().find(|o| o.name() == n)
    }

    /// The number of values it takes.
    pub fn arity(self) -> usize {
        match self {
            AtomicOp::Load => 0,
            AtomicOp::CompareExchange => 2,
            _ => 1,
        }
    }

    /// Does it write the integer?
    pub fn writes(self) -> bool {
        self != AtomicOp::Load
    }

    /// Is it one of Rust's `AtomicBool` (milestone Q2)? (Not the
    /// arithmetic: `fetch_add`, `fetch_sub`, `fetch_max`, `fetch_min`.)
    pub fn on_bool(self) -> bool {
        !matches!(self, AtomicOp::FetchAdd | AtomicOp::FetchSub | AtomicOp::FetchMax | AtomicOp::FetchMin)
    }
}

/// An atomic operation's memory ordering (milestone Q2): lib/atomic.kl's
/// `Ordering`, Rust's `std::sync::atomic::Ordering`, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomicOrder {
    Relaxed,
    Release,
    Acquire,
    AcqRel,
    SeqCst,
}

impl AtomicOrder {
    /// The variant of `Ordering` named `n`.
    pub fn from_name(n: &str) -> Option<AtomicOrder> {
        Some(match n {
            "Relaxed" => AtomicOrder::Relaxed,
            "Release" => AtomicOrder::Release,
            "Acquire" => AtomicOrder::Acquire,
            "AcqRel" => AtomicOrder::AcqRel,
            "SeqCst" => AtomicOrder::SeqCst,
            _ => return None,
        })
    }

    /// LLVM's name of it.
    pub fn llvm(self) -> &'static str {
        match self {
            AtomicOrder::Relaxed => "monotonic",
            AtomicOrder::Release => "release",
            AtomicOrder::Acquire => "acquire",
            AtomicOrder::AcqRel => "acq_rel",
            AtomicOrder::SeqCst => "seq_cst",
        }
    }
}

/// An atomic operation's orderings: the one it has (on success, for a
/// `compare_exchange`), and a `compare_exchange`'s on failure.
pub type AtomicOrders = [AtomicOrder; 2];

/// What an atomic operation without an ordering has: SeqCst.
pub const SEQ_CST: AtomicOrders = [AtomicOrder::SeqCst, AtomicOrder::SeqCst];

/// A method of f64 (milestone N), or the associated `f64.from_bits`:
/// Rust's names and meanings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatOp {
    Abs,
    Sqrt,
    Floor,
    Ceil,
    Round,
    Trunc,
    Fract,
    Min,
    Max,
    Clamp,
    Powi,
    Powf,
    Exp,
    Ln,
    Log10,
    Log2,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Hypot,
    IsNan,
    IsFinite,
    IsInfinite,
    IsSignNegative,
    IsSignPositive,
    Signum,
    Copysign,
    ToDegrees,
    ToRadians,
    ToBits,
    FromBits,
}

/// What a float operation takes besides the receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatArgs {
    None,
    /// One more f64 (`min`, `atan2`, ...).
    F64,
    /// Two more f64s (`clamp`).
    F64F64,
    /// An i32 (`powi`).
    I32,
}

impl FloatOp {
    /// Every method, in the order the docs list them (`FromBits` last:
    /// it is no method).
    pub const ALL: [FloatOp; 35] = [
        FloatOp::Abs,
        FloatOp::Sqrt,
        FloatOp::Floor,
        FloatOp::Ceil,
        FloatOp::Round,
        FloatOp::Trunc,
        FloatOp::Fract,
        FloatOp::Min,
        FloatOp::Max,
        FloatOp::Clamp,
        FloatOp::Powi,
        FloatOp::Powf,
        FloatOp::Exp,
        FloatOp::Ln,
        FloatOp::Log10,
        FloatOp::Log2,
        FloatOp::Sin,
        FloatOp::Cos,
        FloatOp::Tan,
        FloatOp::Asin,
        FloatOp::Acos,
        FloatOp::Atan,
        FloatOp::Atan2,
        FloatOp::Hypot,
        FloatOp::IsNan,
        FloatOp::IsFinite,
        FloatOp::IsInfinite,
        FloatOp::IsSignNegative,
        FloatOp::IsSignPositive,
        FloatOp::Signum,
        FloatOp::Copysign,
        FloatOp::ToDegrees,
        FloatOp::ToRadians,
        FloatOp::ToBits,
        FloatOp::FromBits,
    ];

    /// The name as written after the `.`.
    pub fn name(self) -> &'static str {
        self.doc_name().trim_start_matches("f64.")
    }

    /// The name klc doc and the language server know it by.
    pub fn doc_name(self) -> &'static str {
        match self {
            FloatOp::Abs => "f64.abs",
            FloatOp::Sqrt => "f64.sqrt",
            FloatOp::Floor => "f64.floor",
            FloatOp::Ceil => "f64.ceil",
            FloatOp::Round => "f64.round",
            FloatOp::Trunc => "f64.trunc",
            FloatOp::Fract => "f64.fract",
            FloatOp::Min => "f64.min",
            FloatOp::Max => "f64.max",
            FloatOp::Clamp => "f64.clamp",
            FloatOp::Powi => "f64.powi",
            FloatOp::Powf => "f64.powf",
            FloatOp::Exp => "f64.exp",
            FloatOp::Ln => "f64.ln",
            FloatOp::Log10 => "f64.log10",
            FloatOp::Log2 => "f64.log2",
            FloatOp::Sin => "f64.sin",
            FloatOp::Cos => "f64.cos",
            FloatOp::Tan => "f64.tan",
            FloatOp::Asin => "f64.asin",
            FloatOp::Acos => "f64.acos",
            FloatOp::Atan => "f64.atan",
            FloatOp::Atan2 => "f64.atan2",
            FloatOp::Hypot => "f64.hypot",
            FloatOp::IsNan => "f64.is_nan",
            FloatOp::IsFinite => "f64.is_finite",
            FloatOp::IsInfinite => "f64.is_infinite",
            FloatOp::IsSignNegative => "f64.is_sign_negative",
            FloatOp::IsSignPositive => "f64.is_sign_positive",
            FloatOp::Signum => "f64.signum",
            FloatOp::Copysign => "f64.copysign",
            FloatOp::ToDegrees => "f64.to_degrees",
            FloatOp::ToRadians => "f64.to_radians",
            FloatOp::ToBits => "f64.to_bits",
            FloatOp::FromBits => "f64.from_bits",
        }
    }

    /// The method of this name (not `from_bits`, which is no method).
    pub fn method(n: &str) -> Option<FloatOp> {
        FloatOp::ALL.into_iter().find(|o| *o != FloatOp::FromBits && o.name() == n)
    }

    pub fn args(self) -> FloatArgs {
        match self {
            FloatOp::Min | FloatOp::Max | FloatOp::Powf | FloatOp::Atan2 | FloatOp::Hypot | FloatOp::Copysign => FloatArgs::F64,
            FloatOp::Clamp => FloatArgs::F64F64,
            FloatOp::Powi => FloatArgs::I32,
            _ => FloatArgs::None,
        }
    }

    /// The result's type.
    pub fn result(self) -> crate::types::Type {
        use crate::types::{IntTy, Type};
        match self {
            FloatOp::IsNan | FloatOp::IsFinite | FloatOp::IsInfinite | FloatOp::IsSignNegative | FloatOp::IsSignPositive => Type::Bool,
            FloatOp::ToBits => Type::Int(IntTy::U64),
            _ => Type::F64,
        }
    }

    /// The C library's function (libm) it is, if it is one.
    pub fn libm(self) -> Option<&'static str> {
        Some(match self {
            FloatOp::Powf => "pow",
            FloatOp::Exp => "exp",
            FloatOp::Ln => "log",
            FloatOp::Log10 => "log10",
            FloatOp::Log2 => "log2",
            FloatOp::Sin => "sin",
            FloatOp::Cos => "cos",
            FloatOp::Tan => "tan",
            FloatOp::Asin => "asin",
            FloatOp::Acos => "acos",
            FloatOp::Atan => "atan",
            FloatOp::Atan2 => "atan2",
            FloatOp::Hypot => "hypot",
            _ => return None,
        })
    }
}

#[derive(Clone)]
pub enum ExprKind {
    /// An integer literal or char, as the bit pattern for `ty`
    /// (negative values are two's complement in 64 bits).
    Int(u64),
    /// An f64 literal (milestone N), as its bits.
    Float(u64),
    Bool(bool),
    Str(Vec<u8>),
    Local(LocalId),
    /// A top-level variable (a place, like a local); volatile if shared.
    Global(GlobalId),
    /// Turn interrupts off (Linux: block the timer signal); the value
    /// (an i64) says whether they were on, for `IrqRestore`. `critical`.
    IrqDisable,
    /// Turn interrupts back on if the value of an `IrqDisable` says they
    /// were on.
    IrqRestore(Box<Expr>),
    /// `wait until cond` where only an interrupt handler can make `cond`
    /// true (it reads shared variables, and no registers or calls): sleep
    /// until an interrupt (bare metal `WAIT`, Linux `sigsuspend`) between
    /// tests, without a lost-wakeup race.
    WaitShared(Box<Expr>),
    /// `wait until cond`, polling, where `cond` reads a C global (`extern
    /// var`/`extern let`, milestone Q2's review): `while !cond {}`, but
    /// the condition's reads of C globals are volatile, since only C's code
    /// (a signal handler, a callback) can change them while Kl waits.
    WaitPoll(Box<Expr>),
    /// The null pointer (`ty` is the pointer type).
    Null,
    /// `&place`.
    AddrOf(Box<Expr>),
    /// `*pointer`, null-checked. Also inserted for `p.field`, `p[i]`.
    Deref(Box<Expr>),
    /// `alloc(T)` (`ty` is `*T`) or `alloc([]T, n)` (`ty` is `[]T`):
    /// zeroed heap memory.
    Alloc(Option<Box<Expr>>),
    /// `free(x)` of a `box T`, `box []T`, `[dyn]T` or String.
    Free(Box<Expr>),
    /// `drop(x)` (milestone W, plan §25.6): `x` moved, its `Drop`s run and
    /// everything it owns freed, deep.
    Drop(Box<Expr>),
    /// `forget(x)` (milestone A, plan §27.6): `x` moved, and nothing done
    /// with it (it is never dropped).
    Forget(Box<Expr>),
    /// A temporary that owns something (milestone A, plan §27.3.5): the
    /// value, dropped by the plans at the end of its temporary scope (or at
    /// an exit leaving it early).
    Temp(Box<Expr>, Box<DropPlans>),
    /// A move out of a place (milestone A, plan §27.4): the value, then the
    /// type's zero value written back into the place, which a later
    /// automatic drop then finds empty.
    MoveOut(Box<Expr>),
    /// `a.partial_cmp(&b)` (false: an `Option<cmp.Ordering>`) or
    /// `a.cmp(&b)` (true: a `cmp.Ordering`) of a built-in or derived
    /// order (milestone W): the type's comparison function.
    Cmp(bool, Box<Expr>, Box<Expr>),
    /// `take(p)`: the value `p` points to, leaving the type's zero value
    /// there (null, `[]`, an empty String, zero).
    Take(Box<Expr>),
    /// `swap(a, b)`: exchange the values two pointers point to.
    Swap(Box<Expr>, Box<Expr>),
    /// An atomic operation (milestone H) on the integer (or, milestone
    /// Q2, bool) the pointer (the first operand) points to: `&G` for a
    /// `shared` variable `G` (or an element of a shared array), or the
    /// pointer a method was called on (`p.fetch_add(1)`); then the
    /// operation's values, and its orderings (milestone Q2; SeqCst when
    /// the program gives none).
    Atomic(AtomicOp, Box<Expr>, Vec<Expr>, AtomicOrders),
    /// `clone(x)`: a deep copy of an owner (each owner in it copied too).
    Clone(Box<Expr>),
    /// The operand's value as another type with the same representation:
    /// an implicit borrow (a `box T` lent as a `*T` or `*const T`, a
    /// `box []T` as a `[]T` or `[]const T`).
    Retype(Box<Expr>),
    /// `append(p, values...)`, p pointing to a `[dyn]T` or String.
    Append(Box<Expr>, Vec<Expr>),
    /// `v.reserve(n)` (milestone E, plan §35.4): `append`'s growth for
    /// `n` more elements and nothing appended, `p` pointing to a `[dyn]T`.
    /// Every pass treats it as an `append` of the one value `n`, but
    /// lowering.
    Reserve(Box<Expr>, Box<Expr>),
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
    /// `size_of(T)`, `align_of(T)` or `offset_of(T, field)` (the field's
    /// index) of a type holding a type parameter (milestone U): a constant
    /// only an instance knows (monomorphization makes it an `Int`).
    LayoutOf(crate::ast::LayoutOp, Type, Option<usize>),
    /// An associated constant (milestone I, plan §28.8): the trait, its
    /// `Self` and arguments, the constant's index. Monomorphization makes it
    /// the value its `impl` (or the trait's default) gives, substituted;
    /// none reaches lowering.
    AssocConst(crate::types::TraitId, Vec<Type>, usize),
    /// A direct call of a top-level function, with its type arguments
    /// (milestone U; empty for a non-generic function), and its call id
    /// (milestone LT2, LD249: set by the checker, kept by mono's clones).
    Call(FuncId, Vec<Type>, Vec<Expr>, CallId),
    /// A top-level function as a value (`ty` is its `Type::Fn`), with its
    /// type arguments (milestone U).
    FuncRef(FuncId, Vec<Type>),
    /// A call of a function value: the callee is evaluated first, then the
    /// arguments; a null callee panics.
    CallIndirect(Box<Expr>, Vec<Expr>),
    /// `Enum.Variant` or `Enum.Variant(values)`: the variant's index.
    Variant(EnumId, usize, Vec<Expr>),
    /// `print(...)`, `os.eprint(...)` to stderr (milestone S), `format(...)`
    /// into a new String, or a panic that prints its values (milestone P:
    /// `assert_eq`, `unwrap` of an `Err`, a test's `Err`).
    Print(Vec<Expr>, PrintTo),
    /// Read a register or a field (`Board.switches`, `Uart.status.tx_busy`).
    RegRead(RegAccess),
    /// Write a register or a field; `ty` is Unit. A field write starts from
    /// the register's shadow copy if it has one, else from a read of the
    /// register (read-modify-write). The value is evaluated first.
    RegWrite(RegAccess, Box<Expr>),
    /// `reg op= value`: the value, then a read (or the shadow), then the
    /// write. `ty` is Unit.
    RegCompound(BinOp, RegAccess, Box<Expr>),
    /// `wait change`: wait until the register or field differs from `old`
    /// (or from its value when the wait starts), or the time is up. `ty`
    /// is the access's type (the new value, or the `else` block's on a
    /// timeout), or Unit when the `else` block gives no value.
    RegWait(Box<RegWait>),
    Field(Box<Expr>, usize),
    /// Bounds-checked indexing of an array, slice or str.
    Index(Box<Expr>, Box<Expr>),
    /// `base[lo..hi]`; missing bounds mean 0 and the length. With the
    /// flag, `base[lo..=hi]` (`hi` is then present).
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>, bool),
    /// `x.len` of an array, slice, str, `[dyn]T` or String (i64).
    Len(Box<Expr>),
    /// `x.cap` of a `[dyn]T` or String (i64).
    Cap(Box<Expr>),
    If(Box<Expr>, Block, Option<Box<Expr>>),
    While(Box<Expr>, Block),
    Loop(Block),
    /// `for var in lo..hi`, or `lo..=hi` with the flag.
    ForRange(LocalId, Box<Expr>, Box<Expr>, bool, Block),
    /// `for var in seq` over an array, slice or str.
    ForEach(LocalId, Box<Expr>, Block),
    /// `for x in e` over a view `e` of an array, a `[dyn]T` or a `box []T`
    /// (milestone V-b, plan §37.10.1, VB17): `x` is a view of each
    /// element, `&(*e)[i]`; the flag: the body writes through `x` (or a
    /// view made from it), so the loop's lend of `e` is writable (VB30).
    ForEachRef(LocalId, Box<Expr>, Block, bool),
    Block(Block),
    /// `match scrutinee { arms }`. The arms are tried in order; an
    /// exhaustive match over an enum panics if the tag is no variant's
    /// (possible only in zeroed memory).
    Match(Box<Expr>, Vec<Arm>),
    /// (Each exit with its `ExitId`, milestone A.)
    Return(Option<Box<Expr>>, ExitId),
    /// `break`, leaving the loop `depth` loops out (0: the innermost), with
    /// a value for a `loop` whose type isn't ().
    Break(usize, Option<Box<Expr>>, ExitId),
    /// `continue` with the loop `depth` loops out.
    Continue(usize, ExitId),
    /// `a == b` or `a != b` (the flag) on values that aren't scalars:
    /// strings, arrays, slices, `[dyn]`, structs and tagged unions, by
    /// content. The operands' types are the same, or both sequences of
    /// the same element type (check.rs `seq_elem`).
    Equal(bool, Box<Expr>, Box<Expr>),
    /// An f64 method (milestone N) on its values, the receiver first; or
    /// `f64.from_bits(bits)`. A pure function of them; `clamp` panics when
    /// its bounds are out of order or NaN.
    FloatOp(FloatOp, Vec<Expr>),
    /// `box e` (milestone Y, plan §36.3.3): `e` evaluated, a heap block
    /// allocated for it, the value moved in; `ty` is `box T`.
    BoxNew(Box<Expr>),
    /// A trait object made from a thin pointer (milestone Y, plan §36.4):
    /// the operand is a `box S`, `*S` or `*const S` (`ty` the `box dyn`,
    /// `*dyn` or `*const dyn`); the identity on the data's address, and
    /// `S`'s vtable for the dyn type added (mono.rs makes it).
    Unsize(Box<Expr>),
    /// A call through a trait object's vtable (milestone Y, plan §36.6.5):
    /// the method's declaration (`Trait::m`, whose signature the checks
    /// read, as a trait call's through a bound), its slot in the dyn
    /// type's vtables, and the arguments, the receiver first (the trait
    /// object: a view of it for a `self` or `var self` method, the `box
    /// dyn` moved for a `self: Self` one), and its call id (milestone LT2).
    DynCall(FuncId, usize, Vec<Expr>, CallId),
    /// `a < b` (`<=`, `>`, `>=`) on two sequences of one integer element
    /// type (milestone Q): str, String, slices, arrays and `[dyn]` arrays,
    /// in lexicographic order (element by element, then the length; bytes
    /// unsigned, as memcmp). Evaluated as `Equal` is.
    Order(BinOp, Box<Expr>, Box<Expr>),
}

/// Where `H::Print` writes its values (milestone P).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintTo {
    /// `print`: standard output (the UART on bare metal). Type ().
    Out,
    /// `os.eprint`: standard error. Type ().
    Err,
    /// `format`: a new String (its type), which the values are appended to.
    Format,
    /// A panic at the expression's span: `panic at FILE:LINE:COL: ` and
    /// the values on standard error, then the exit with status 101. Type !.
    /// Bit k set: value k prints as inside another value (a string quoted,
    /// `assert_eq`'s `left: "a"`).
    Panic(u64),
    /// `f.write(...)` (false) or `f.write_debug(...)` (true) in a `fmt`
    /// (milestone W): the first value is the `*Formatter`, the sink; the
    /// others print to it, at the top or as inside another value. Type ().
    Formatter(bool),
}

#[derive(Clone)]
pub struct Arm {
    /// Alternatives (`a | b`); only a single pattern binds names.
    pub pats: Vec<Pat>,
    pub guard: Option<Expr>,
    pub body: Expr,
    /// The automatic drops of the arm's owning bindings by value (milestone
    /// A), in order, from the start of its body.
    pub drops: Vec<ScopeDrop>,
    /// What the arm drops of a temporary it matched (milestone A, plan
    /// §27.3.5): the parts no binding took, at the arm's end.
    pub rest: Plan,
}

#[derive(Clone, Debug)]
pub enum Pat {
    /// `_`.
    Wild,
    /// A name bound to the whole value (at its depth), in the way the
    /// checker chose (milestone U: lowering follows it).
    Bind(LocalId, BindMode),
    /// An integer literal, as the bit pattern for the value's type.
    Int(u64),
    Bool(bool),
    /// A variant (by index) with a pattern for each of its values (since
    /// milestone Q any pattern; before, a name or `_`).
    Variant(usize, Vec<Pat>),
    /// A struct or a tuple (milestone Q): a pattern for each field, in the
    /// fields' order (`_` for those a struct pattern doesn't name).
    Struct(Vec<Pat>),
    /// A string literal (milestone Q): a str or String with these bytes.
    Str(Vec<u8>),
    /// Alternatives inside a pattern (milestone Q), binding no names.
    Or(Vec<Pat>),
    /// An integer range (milestone Q2), both ends included, as bit
    /// patterns for the value's type (`lo <= hi` in its signedness).
    Range(u64, u64),
    /// `name @ p` (milestone Q2): the whole value (at its depth) bound, if
    /// `p` matches.
    At(LocalId, BindMode, Box<Pat>),
}

/// How a pattern binds a value to its local (milestone U, plan §23.4,
/// D22): decided by the checker and written in the typed tree, so that
/// lowering branches on one type at a time, never on how the local's type
/// and the value's relate (an instance can relate types, `*const box X`
/// and `box X`, that non-generic code never does).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindMode {
    /// The value itself, copied (or moved) into the local, of its type.
    Value,
    /// The value's address: a part that owns memory, matched through a
    /// view, bound as a view of it (`*const T`, `*T`).
    Address,
    /// A view read from the value's memory, of the local's type: a str of
    /// a String, a slice of a `[dyn]T` or `box []T`, the pointer a
    /// `box T` holds (an owner matched through a view, lent).
    View,
    /// `Value`, and then the type's zero value written back into the part
    /// (milestone A, plan §27.4): a later automatic drop of the matched
    /// place finds it empty.
    Take,
}

impl Pat {
    /// Matches every value (at the top: no test is needed).
    pub fn irrefutable(&self) -> bool {
        match self {
            Pat::Wild | Pat::Bind(..) => true,
            Pat::Struct(ps) => ps.iter().all(Pat::irrefutable),
            Pat::Or(ps) => ps.iter().any(Pat::irrefutable),
            Pat::At(_, _, p) => p.irrefutable(),
            _ => false,
        }
    }

    /// The names the pattern binds, at any depth, in order.
    pub fn binds(&self) -> Vec<LocalId> {
        let mut out = Vec::new();
        self.each_bind(&mut |id| out.push(id));
        out
    }

    fn each_bind(&self, f: &mut dyn FnMut(LocalId)) {
        match self {
            Pat::Bind(id, _) => f(*id),
            Pat::Variant(_, ps) | Pat::Struct(ps) | Pat::Or(ps) => ps.iter().for_each(|p| p.each_bind(f)),
            Pat::At(id, _, p) => {
                f(*id);
                p.each_bind(f);
            }
            Pat::Wild | Pat::Int(_) | Pat::Bool(_) | Pat::Str(_) | Pat::Range(..) => {}
        }
    }

    /// Only names and `_` below the top (no test inside): the forms of
    /// before milestone Q.
    pub fn flat(&self) -> bool {
        match self {
            Pat::Variant(_, ps) => ps.iter().all(|p| matches!(p, Pat::Wild | Pat::Bind(..))),
            Pat::Struct(_) | Pat::Str(_) | Pat::Or(_) | Pat::Range(..) | Pat::At(..) => false,
            _ => true,
        }
    }
}

/// The greatest common divisor.
pub fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Substitute the type parameters `map` (parameters for parameters) in
/// every type of function `f`: its locals, its result, each expression's
/// and block's type, calls' type arguments, variants' enums (milestone
/// I-b: a method's own copies of the projections its `where` bounds,
/// names.rs `local_param_copies`).
pub fn retype(f: &mut Func, map: &[(crate::types::ParamId, Type)], d: &Defs) {
    use crate::types::subst;
    if map.is_empty() {
        return;
    }
    for l in &mut f.locals {
        l.ty = subst(&l.ty, map, *d);
    }
    f.ret = subst(&f.ret, map, *d);
    f.body.ty = subst(&f.body.ty, map, *d);
    crate::mono::walk_block_mut(&mut f.body, &mut |e| {
        e.ty = subst(&e.ty, map, *d);
        match &mut e.kind {
            ExprKind::If(_, b, _) | ExprKind::While(_, b) | ExprKind::Loop(b) | ExprKind::Block(b) | ExprKind::ForRange(_, _, _, _, b) | ExprKind::ForEach(_, _, b) | ExprKind::ForEachRef(_, _, b, _) => b.ty = subst(&b.ty, map, *d),
            ExprKind::Call(_, ts, _, _) | ExprKind::FuncRef(_, ts) | ExprKind::AssocConst(_, ts, _) => {
                for t in ts.iter_mut() {
                    *t = subst(t, map, *d);
                }
            }
            ExprKind::LayoutOf(_, t, _) => *t = subst(t, map, *d),
            ExprKind::Variant(eid, _, _) => {
                if let Some(id) = subst(&d.enums[*eid].ty(*eid), map, *d).enum_id() {
                    *eid = id;
                }
            }
            ExprKind::RegWait(w) => {
                if let Some((_, _, b)) = &mut w.within {
                    b.ty = subst(&b.ty, map, *d);
                }
            }
            _ => {}
        }
    });
}

/// How many of function `f`'s locals and expressions have a type holding
/// `Type::Error` (milestone I-b: `retype` must make none, the
/// verification's MAJOR 2).
pub fn error_types(f: &Func) -> usize {
    let mut n = f.locals.iter().filter(|l| l.ty.contains_error()).count();
    crate::own::walk_block(&f.body, &mut |e| n += usize::from(e.ty.contains_error()), &mut |_| {});
    n
}

/// The first expression of function `f` whose type holds `Type::Error`
/// (its span), if any: with no error reported, a type klc couldn't work
/// out (the second verification's MAJOR 3 and 4).
pub fn first_error_type(f: &Func) -> Option<Span> {
    // The innermost such expression under the first: where the type is
    // first lost (the third verification's NIT 1).
    let mut all: Vec<Span> = Vec::new();
    crate::own::walk_block(&f.body, &mut |e| {
        if e.ty.contains_error() {
            all.push(e.span);
        }
    }, &mut |_| {});
    let at = all.first().map(|first| *all.iter().filter(|s| s.lo >= first.lo && s.hi <= first.hi).min_by_key(|s| s.hi - s.lo).unwrap_or(first));
    at.or_else(|| f.locals.iter().find(|l| l.ty.contains_error()).map(|l| l.span))
}
