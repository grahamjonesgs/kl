//! What the language server (lsp.rs) learns from the checker: which
//! definition each name refers to, the type of each expression, and where
//! each local variable is visible.
//!
//! The checker reports as it goes, through a thread-local recorder that
//! the server turns on around one analysis (`start`, `take`). When it is
//! off, as in every ordinary compilation, each report is a no-op.
//!
//! Each record keeps where klc made it (`Sites`, `#[track_caller]` on the
//! reports, self-hosting SH6a0): `klc dump-ide` prints it, and klk's
//! harness counts the sites reached. Nothing reads it otherwise.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::device::{DeviceDef, RegDef};
use crate::diag::Span;
use crate::names::Globals;
use crate::types::{Defs, Enums, Structs, Type};

/// What a name refers to.
#[derive(Clone, Debug, PartialEq)]
pub enum Def {
    /// A local variable or parameter, by where it is declared.
    Local(Span),
    /// A top-level variable (`Globals::globals`).
    Global(usize),
    Func(usize),
    Struct(usize),
    /// A struct's field: the struct and the field's index.
    Field(usize, usize),
    Enum(usize),
    /// An enum's variant: the enum and the variant's index.
    Variant(usize, usize),
    Device(usize),
    Reg(usize),
    /// A register's field: the register and the field's index.
    RegField(usize, usize),
    /// A built-in: `print`, `alloc`, ..., `.len`, `.cap`, `.trigger()`.
    Builtin(&'static str),
    /// A type parameter (milestone U).
    Param(usize),
    /// A trait (milestone W).
    Trait(crate::types::TraitId),
    /// An associated type of a trait (milestone I): the trait and the
    /// type's index in `TraitDef::assoc`; at the trait's `type Item;`, an
    /// `impl`'s `type Item = ...;`, a projection (`T.Item`, `<T as
    /// Tr>.Item`) and a binding (`Item = u8`).
    AssocType(crate::types::TraitId, usize),
    /// An associated constant of a trait (milestone I), by its index in
    /// `TraitDef::consts`: at the trait's `let MIN: Self;`, an `impl`'s
    /// `let MIN: u8 = 0;` and a use (`T.MIN`, `<u8 as Tr>.MIN`).
    AssocConst(crate::types::TraitId, usize),
}

/// A local variable as declared.
#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub ty: Type,
    /// Its name where it is declared.
    pub decl: Span,
    /// `let`, `var`, `param`, `for` or `match`.
    pub kind: &'static str,
    /// Where the name can be used: its block (from the declaration on).
    pub scope: Span,
}

/// A function's signature, for hovers.
#[derive(Clone, Debug)]
pub struct Sig {
    pub name: String,
    pub params: Vec<(String, Type)>,
    pub ret: Type,
    pub span: Span,
    /// `extern fn` (a C function) or `export fn` (C calls it), milestone F.
    pub abi: crate::ast::FnAbi,
    /// `unsafe fn`.
    pub unsafe_: bool,
    /// A function of an `impl` block (milestone R): its type, receiver
    /// and `pub`.
    pub method: Option<crate::names::MethodSig>,
    /// `test fn` (milestone P).
    pub test: bool,
    /// `...` (milestone Q2): a C variadic function.
    pub variadic: bool,
    /// Its type parameters (milestone U): a method's `impl`'s first
    /// (`impl_generics` of them), then its own.
    pub generics: Vec<usize>,
    pub impl_generics: usize,
    /// A trait's method or a function of a trait's `impl` (milestone W),
    /// and its receiver (`method` is None for them).
    pub trait_fn: Option<crate::names::TraitFn>,
    pub recv: Option<crate::ast::Recv>,
    /// Its `where` (milestone I; for the hovers since the tools review of
    /// I-b, NIT 3): assumptions on other types, and its own bounds on a
    /// shared projection (`where Self.Item: Ord`).
    pub wheres: Vec<(Type, crate::types::TraitInst)>,
    pub local_bounds: Vec<(crate::types::ParamId, crate::types::TraitInst)>,
    /// Its lifetimes (milestone LT1, plan §38.7.4): the hover's line.
    pub regions: Option<std::rc::Rc<crate::names::regions::FnRegions>>,
}

/// A top-level variable, for hovers.
#[derive(Clone, Debug)]
pub struct GlobalInfo {
    pub name: String,
    pub ty: Option<Type>,
    pub mutable: bool,
    pub shared: bool,
    pub span: Span,
    /// Its attributes as written, `#[align(64)]` (milestone H review).
    pub attrs: Vec<String>,
    /// `extern let` or `extern var` (milestone Q2): a C global.
    pub extern_: bool,
}

/// Where klc made a record (SH6a0).
pub type Site = &'static std::panic::Location<'static>;

/// Where each record of an `Index` was made (SH6a0), beside its lists
/// (`uses[i]` was made at `sites.uses[i]`), and the calls that set or
/// edit a list, in call order.
#[derive(Default)]
pub struct Sites {
    pub uses: Vec<Site>,
    pub exprs: Vec<Site>,
    pub locals: Vec<Site>,
    pub insts: Vec<Site>,
    pub ops: Vec<Site>,
    pub drops: Vec<Site>,
    pub notes: Vec<Site>,
    pub assoc: Vec<Site>,
    pub held: Vec<Site>,
    /// The calls that set a whole part (`top_level`, `enums`, `verdicts`,
    /// `view_verdicts`) or edit records (`unuse`, `reuse`, `retype`,
    /// `rescope`, `rekind`, `forget`): the report, what it was given, the
    /// lengths of `uses` and `locals` when it was made, and its site.
    pub calls: Vec<(&'static str, String, usize, usize, Site)>,
}

#[derive(Default)]
pub struct Index {
    /// Each name used (or declared), and what it refers to.
    pub uses: Vec<(Span, Def)>,
    /// Each expression checked, and its type.
    pub exprs: Vec<(Span, Type)>,
    pub locals: Vec<Local>,
    /// The top level, as the checker saw it.
    pub structs: Structs,
    pub struct_spans: Vec<Span>,
    pub enums: Enums,
    pub enum_spans: Vec<Span>,
    pub devices: Vec<DeviceDef>,
    pub device_spans: Vec<Span>,
    pub regs: Vec<RegDef>,
    pub funcs: Vec<Sig>,
    pub globals: Vec<GlobalInfo>,
    /// The type parameters (milestone U).
    pub params: Vec<crate::types::ParamDef>,
    /// The type arguments each use of a generic item gives (milestone U):
    /// the name's span, and each parameter with its type.
    pub insts: Vec<(Span, Vec<(usize, Type)>)>,
    /// The traits and their implementations (milestone W).
    pub traits: crate::types::Traits,
    /// The operations that run the program's implementations (milestone
    /// W's review): `==`, `<` (the operator), `print`, `format`, `append`,
    /// `f.write`, `clone`, `drop` (the name), each with what answers it
    /// for each value: the `impl` (index into `traits.impls`) and its
    /// written function, None for a derive.
    pub ops: Vec<(Span, OpAnswers)>,
    /// Where each local that owns is dropped (milestone A), by its
    /// declaration: the hover's line.
    pub drops: Vec<(Span, String)>,
    /// A line more for the hover of the name at a span (milestone E: what
    /// builds a `collect`'s target).
    pub notes: Vec<(Span, String)>,
    /// At each use of an associated type or constant (milestone I): the
    /// `impl` that gives it there, where the type is known (an index into
    /// `traits.impls`), and what it is there (a projection's type, a
    /// constant's type).
    pub assoc: Vec<(Span, Option<usize>, Type)>,
    /// What each function does with its `Fn`-bounded and result type
    /// parameters (milestone J, plan §30.5.5, §30.5.9): (function,
    /// parameter, call-only (else result-only), None when it does only
    /// that, else why not).
    pub verdicts: Vec<(usize, usize, bool, Option<String>)>,
    /// Which type parameters admit views (milestone V-a, plan §32.12):
    /// None when one does, else why not (worked out only in a program
    /// with a closure or an `Fn` bound).
    pub view_verdicts: HashMap<usize, Option<String>>,
    /// What each function with a view parameter whose target is a view
    /// struct returns a view of (milestone V-b, plan §37.14), by the
    /// function's span: the hover's line.
    pub held: Vec<(Span, String)>,
    /// Where each record was made (SH6a0).
    pub sites: Sites,
}

impl Index {
    /// A call that sets or edits records (`Sites::calls`).
    fn call(&mut self, what: &'static str, args: String, at: Site) {
        let (u, l) = (self.uses.len(), self.locals.len());
        self.sites.calls.push((what, args, u, l, at));
    }
}

/// The held results' classes (milestone V-b, plan §37.4.3), for the hover.
#[track_caller]
pub fn held_results(prog: &crate::hir::Program) {
    if !recording() {
        return;
    }
    let at = std::panic::Location::caller();
    let classes = crate::borrow::last_classes(prog);
    with(|ix| {
        for (f, (class, _)) in &classes {
            let fd = &prog.funcs[*f];
            let Some(&k) = prog.sources_of(fd).first() else { continue };
            let p = fd.locals.get(fd.params[k]).map_or("it".to_string(), |l| format!("`{}`", l.name));
            let text = match class {
                crate::borrow::HeldClass::Copy => format!("its result views what {p} holds (a copy: {p} may advance while it is used)"),
                crate::borrow::HeldClass::Child => format!("its result views what {p} holds (a view made through it)"),
                crate::borrow::HeldClass::Place => format!("its result views {p} itself, and what it holds"),
            };
            ix.held.push((fd.span, text));
            ix.sites.held.push(at);
        }
        // (Milestone LT1x, plan §38.28: a function that stores across its
        // parameter's parts, or calls one that does.)
        let xpart = crate::borrow::last_xpart();
        for &f in xpart.keys() {
            let fd = &prog.funcs[f];
            if fd.inst.is_none() {
                let what = crate::borrow::xpart_what(prog, &xpart, f);
                ix.sites.held.push(at);
                ix.held.push((fd.span, format!("it {what}: its callers forget what they knew of what they lend it, and it is called only directly from plain functions (not from a closure, a trait's method or an `export fn`, nor as a function value)")));
            }
        }
        // (Milestone LT1+, plan §38.35, T1: a function with a store effect,
        // which has no syntax, LD525.)
        for f in crate::borrow::last_flowing() {
            let fd = &prog.funcs[f];
            if fd.inst.is_none() {
                ix.held.push((fd.span, STORE_EFFECT.to_string()));
                ix.sites.held.push(at);
            }
        }
    });
}

/// T1's and T4's line (milestone LT1+, plan §38.35, LD525): a function
/// with a store effect.
pub const STORE_EFFECT: &str = "it stores views into what its writable parameters point to (a store effect): each direct caller keeps, in what it lends, the views of every argument whose lifetime outlives what is stored into, as Rust's signature says; it is called only directly, never as a function value";

/// The call-only and result-only verdicts (milestone J).
#[track_caller]
pub fn verdicts(v: &crate::check::Verdicts) {
    let at = std::panic::Location::caller();
    with(|ix| {
        let mut out: Vec<(usize, usize, bool, Option<String>)> = Vec::new();
        for (call, m) in [(true, &v.call_only), (false, &v.result_only)] {
            for ((f, p), r) in m {
                out.push((*f, *p, call, r.as_ref().map(|(_, w)| w.clone())));
            }
        }
        out.sort_by_key(|x| (x.0, x.1, x.2));
        ix.verdicts = out;
        ix.call("verdicts", String::new(), at);
    });
}

/// Is the index being recorded (the language server)?
pub fn recording() -> bool {
    INDEX.with(|i| i.borrow().is_some())
}

/// V-a's verdicts (milestone V-a).
#[track_caller]
pub fn view_verdicts(v: &crate::check::ViewVerdicts, src: &dyn Fn(crate::diag::Span) -> Option<u32>) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("view_verdicts", String::new(), at);
        ix.view_verdicts = v.admits.iter().map(|(p, r)| (*p, r.as_ref().map(|(sp, w)| match src(*sp) {
            Some(line) => format!("{w} (line {line})"),
            None => w.clone(),
        }))).collect();
    });
}

/// An associated item's use at `span` (milestone I): its definition, the
/// `impl` giving it there (if known) and its type there.
#[track_caller]
pub fn assoc(span: Span, def: Def, imp: Option<usize>, ty: &Type) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.uses.push((span, def));
        ix.assoc.push((span, imp, ty.clone()));
        ix.sites.uses.push(at);
        ix.sites.assoc.push(at);
    });
}

/// Forget the use of `def` recorded at `span` (milestone I: `Type.NAME`
/// checked as its key `Type::NAME` over the whole span, which isn't the
/// name's).
#[track_caller]
pub fn unuse(span: Span, def: &Def) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("unuse", format!("{} {} {def:?}", span.lo, span.hi), at);
        if let Some(i) = ix.uses.iter().rposition(|(sp, d)| *sp == span && d == def) {
            ix.uses.remove(i);
            ix.sites.uses.remove(i);
        }
    });
}

/// The name (or operation) at `span` refers to `def` after all: the last
/// use recorded there changes (milestone I: `g[i] = v` calls `index_mut`,
/// not the `index` first recorded).
#[track_caller]
pub fn reuse(span: Span, def: Def) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("reuse", format!("{} {} {def:?}", span.lo, span.hi), at);
        match ix.uses.iter().rposition(|(sp, _)| *sp == span) {
            Some(i) => {
                ix.uses[i].1 = def;
                ix.sites.uses[i] = at;
            }
            None => {
                ix.uses.push((span, def));
                ix.sites.uses.push(at);
            }
        }
    });
}

/// What answers an operation for each of its values (`Index::ops`): the
/// `impl` and its function (None for a derive).
pub type OpAnswers = Vec<(usize, Option<usize>)>;

impl Index {
    pub fn defs(&self) -> Defs<'_> {
        Defs { structs: &self.structs, enums: &self.enums, params: &self.params, traits: &self.traits, f8: false }
    }

    /// The local declared at `decl`.
    pub fn local(&self, decl: Span) -> Option<&Local> {
        self.locals.iter().find(|l| l.decl == decl)
    }
}

thread_local! {
    static INDEX: RefCell<Option<Index>> = const { RefCell::new(None) };
}

/// Start recording.
pub fn start() {
    INDEX.with(|i| *i.borrow_mut() = Some(Index::default()));
}

/// Stop recording; what was recorded.
pub fn take() -> Index {
    INDEX.with(|i| i.borrow_mut().take()).unwrap_or_default()
}

/// Run `f` without recording (a trial resolution, milestone I-b).
pub fn unrecorded<R>(f: impl FnOnce() -> R) -> R {
    let saved = INDEX.with(|i| i.borrow_mut().take());
    let r = f();
    INDEX.with(|i| *i.borrow_mut() = saved);
    r
}

/// (Every report runs `f` through here, SH6a0's `Sites` beside it.)
fn with(f: impl FnOnce(&mut Index)) {
    INDEX.with(|i| {
        if let Some(ix) = i.borrow_mut().as_mut() {
            f(ix);
        }
    });
}

/// A name at `span` refers to `def`.
#[track_caller]
pub fn use_(span: Span, def: Def) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.uses.push((span, def));
        ix.sites.uses.push(at);
    });
}

/// The last use of function `fid` recorded inside `within` (a call's
/// name: milestone LT2u's hover line, NIT 1 of the built review).
pub fn func_use_in(within: Span, fid: usize) -> Option<Span> {
    let mut r = None;
    with(|ix| r = ix.uses.iter().rev().find(|(sp, d)| matches!(d, Def::Func(f) if *f == fid) && within.lo <= sp.lo && sp.hi <= within.hi).map(|(sp, _)| *sp));
    r
}

/// Is the recorder on (an analysis for the language server)? Work done
/// only to report to it is skipped otherwise.
pub fn on() -> bool {
    INDEX.with(|i| i.borrow().is_some())
}

/// The operation at `span` runs these implementations (`Index::ops`).
#[track_caller]
pub fn op(span: Span, answers: OpAnswers) {
    let at = std::panic::Location::caller();
    if !answers.is_empty() {
        with(|ix| {
            ix.ops.push((span, answers));
            ix.sites.ops.push(at);
        });
    }
}

/// The generic item named at `span` gets the type arguments `targs` for
/// its parameters `gens` (milestone U): hover shows `T = i64`.
#[track_caller]
pub fn inst(span: Span, gens: &[usize], targs: &[Type]) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.insts.push((span, gens.iter().copied().zip(targs.iter().cloned()).collect()));
        ix.sites.insts.push(at);
    });
}

/// The expression at `span` has type `ty`.
#[track_caller]
pub fn expr(span: Span, ty: &Type) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.exprs.push((span, ty.clone()));
        ix.sites.exprs.push(at);
    });
}

/// A line more for the hover of the name at `span` (milestone E).
#[track_caller]
pub fn note(span: Span, text: String) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.notes.push((span, text));
        ix.sites.notes.push(at);
    });
}

/// Where the local declared at `decl` is dropped (milestone A).
#[track_caller]
pub fn dropped(decl: Span, text: String) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.drops.push((decl, text));
        ix.sites.drops.push(at);
    });
}

/// A local is declared; visible in `scope`.
#[track_caller]
pub fn local(name: &str, ty: &Type, decl: Span, mutable: bool, scope: Span) {
    let at = std::panic::Location::caller();
    with(|ix| {
        let kind = if mutable { "var" } else { "let" };
        ix.locals.push(Local { name: name.to_string(), ty: ty.clone(), decl, kind, scope });
        ix.uses.push((decl, Def::Local(decl)));
        ix.sites.locals.push(at);
        ix.sites.uses.push(at);
    });
}

/// The local declared at `decl` has the type `ty` after all (an `x @ p`
/// binding, decided once p's names are known).
#[track_caller]
pub fn retype(decl: Span, ty: &Type) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("retype", format!("{} {} {ty:?}", decl.lo, decl.hi), at);
        if let Some(l) = ix.locals.iter_mut().rev().find(|l| l.decl == decl) {
            l.ty = ty.clone();
        }
    });
}

/// How many locals have been declared (for `rescope`).
pub fn mark() -> usize {
    let mut n = 0;
    with(|ix| n = ix.locals.len());
    n
}

/// The locals declared since `mark` are visible in `scope`, and are of
/// this kind (parameters, loop variables, a `match` arm's bindings).
#[track_caller]
pub fn rescope(mark: usize, scope: Span, kind: &'static str) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("rescope", format!("{mark} {} {} {kind}", scope.lo, scope.hi), at);
        for l in ix.locals.iter_mut().skip(mark) {
            l.scope = scope;
            l.kind = kind;
        }
    });
}

/// The locals declared since `mark` are of this kind (a let-else's names).
#[track_caller]
pub fn rekind(mark: usize, kind: &'static str) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("rekind", format!("{mark} {kind}"), at);
        ix.locals.iter_mut().skip(mark).for_each(|l| l.kind = kind);
    });
}

/// Forget the locals declared since `mark` (a let-else's inner bindings,
/// which the program sees only through the `let` after them).
#[track_caller]
pub fn forget(mark: usize) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("forget", format!("{mark}"), at);
        ix.locals.truncate(mark);
        ix.sites.locals.truncate(mark);
    });
}

/// The enums and structs again once every body is checked: the
/// instantiations of `Option` and `Result` (milestone O) and the tuple
/// types (milestone Q) the bodies made are added to the tables then.
#[track_caller]
pub fn enums(g: &Globals) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("enums", String::new(), at);
        ix.enums = g.enums.clone();
        ix.structs = g.structs.clone();
    });
}

/// The top level, once the checker has the top-level variables' types.
#[track_caller]
pub fn top_level(g: &Globals) {
    let at = std::panic::Location::caller();
    with(|ix| {
        ix.call("top_level", String::new(), at);
        ix.structs = g.structs.clone();
        ix.struct_spans = g.struct_spans.clone();
        ix.enums = g.enums.clone();
        ix.enum_spans = g.enum_spans.clone();
        ix.devices = g.devices.clone();
        ix.device_spans = g.device_spans.clone();
        ix.params = g.params.clone();
        ix.traits = g.traits.clone();
        ix.regs = g.regs.clone();
        ix.funcs = g
            .funcs
            .iter()
            .map(|f| Sig {
                name: fn_shown(g, f),
                params: f.param_names.iter().cloned().zip(f.params.iter().cloned()).collect(),
                ret: f.ret.clone(),
                span: f.span,
                abi: f.abi,
                unsafe_: f.unsafe_,
                method: f.method.clone(),
                test: f.test,
                variadic: f.variadic,
                generics: f.generics.clone(),
                impl_generics: f.impl_generics,
                trait_fn: f.trait_fn,
                recv: f.recv,
                wheres: f.wheres.clone(),
                local_bounds: f.local_bounds.clone(),
                regions: f.regions.clone(),
            })
            .collect();
        ix.globals = g.globals.iter().map(|x| GlobalInfo {
                name: x.name.clone(),
                ty: x.ty.clone(),
                mutable: x.mutable,
                shared: x.shared,
                span: x.span,
                attrs: x.decl.attrs.iter().map(crate::attrs::shown).collect(),
                extern_: x.extern_,
            }).collect();
    });
}

/// The name users see for a function (milestone W: a trait `impl`'s
/// method is `Square.area`, a trait's `Shape.area`; the prelude's bare).
pub fn fn_shown(g: &Globals, f: &crate::names::FnSig) -> String {
    match f.trait_fn {
        Some(crate::names::TraitFn::Impl(i, mi)) => match g.traits.impls.get(i) {
            Some(im) if im.trait_.0 != usize::MAX => {
                let m = g.traits.defs[im.trait_.0].methods.get(mi).map_or("?", |m| m.name.as_str());
                format!("{}.{m}", g.show(&im.ty))
            }
            _ => f.key.rsplit("::").next().unwrap_or("").to_string(),
        },
        _ => crate::modules::shown_key(&crate::names::shown(&f.key)).into_owned(),
    }
}
