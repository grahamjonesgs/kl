//! `klc dump-hir` (hidden, self-hosting SH2): the oracle klk's names and
//! type checker are compared with (klk/tools/oracle.py). Nothing here
//! changes what klc does: the hooks in check.rs only record while a dump is
//! being made (`active`).
//!
//! - `klc dump-hir --sigs [--target T] [--mmio M] [--lib] FILE`: after
//!   `names::collect`: each declaration (struct, enum, device, register,
//!   function signature, method, global, trait, `impl`, type parameter) on
//!   lines of its own, with types written by structure; then the tables in id
//!   order (`{:?}`, ids and all: the strict check); then the diagnostics.
//! - `klc dump-hir [--digest-builtin] [...] FILE`: the whole front end. At
//!   hook A (check.rs, before `callonly::analyse`, which every program
//!   reaches) each function, global, handler and associated constant, as
//!   S-expressions with types by structure, and the tables; at hook B (before
//!   `hoist_lends`, reached by the programs checking accepts up to there) the
//!   functions made after A, the `Program`'s fields and the tables made since
//!   A. With `--digest-builtin` a function of a built-in module prints as the
//!   FNV digest of its lines.
//!
//! The diagnostics follow, as `klc dump-ast` prints them, then `phases`
//! (how many were pushed by `names::collect`, by hook A and by hook B, or `-`
//! where a hook wasn't reached), `items` (the diagnostics pushed while each
//! item was checked: `item LABEL FROM TO`, nested ones inner) and `sites`
//! (where klc made each: `Diag::site`).
//!
//! Everything printed is destructured without `..` and matched without `_`,
//! so a new field or kind is a compile error here until it is printed or
//! named as left out (SH2's design, R5). Left out on purpose: what the
//! later passes fill in (drop plans, instances, symbols) and the SH5
//! analyses' records (`verdicts`, `lt_leaves`, `t_outlives`,
//! `inst_regions`, `own_instances`). Printed because SH2 decides them (R1):
//! each function's regions whole (`fnregions`, and `regions` in hook A's
//! functions, with `sources`, `all_static` and `any_obj`), `Admitted`
//! whole (`--sigs`, A and B), `lt2x` and `f8_fn` (B), and the marks the
//! tables keep beside their defs (`marks`: LT2u's view marks, `j_lazy`,
//! the promoted enums' `order_key`); hook B prints the structs and enums
//! renamed since A. `--test` checks as `klc test` does.

use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use crate::diag::{Diags, Source, Span};
use crate::hir::{self, Arm, Block, Expr, ExprKind, Func, Pat, Stmt};
use crate::names::Globals;
use crate::target::{Mmio, Target};
use crate::types::{Defs, DynTrait, ParamOf, TraitInst, Type, View};
use crate::{check, driver, modules, names};

const USAGE: &str = "usage: klc dump-hir [--sigs] [--digest-builtin] [--test] [--target TARGET] [--mmio linux|mock] [--lib] FILE";

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static DIGEST: Cell<bool> = const { Cell::new(false) };
    static OUT: RefCell<String> = const { RefCell::new(String::new()) };
    /// The items checked: (label, first diagnostic, end).
    static ITEMS: RefCell<Vec<(String, usize, usize)>> = const { RefCell::new(Vec::new()) };
    /// The items being checked: (index into ITEMS).
    static STACK: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// The diagnostics' count at hook A and hook B, and the functions and
    /// tables at A.
    static AT_A: Cell<Option<(usize, usize, usize, usize, usize)>> = const { Cell::new(None) };
    static AT_B: Cell<Option<usize>> = const { Cell::new(None) };
    /// The diagnostics' count after `names::collect`.
    static AT_NAMES: Cell<Option<usize>> = const { Cell::new(None) };
    /// The structs' and enums' names at hook A (hook B prints those the
    /// passes between rename: `name_dyn_enums`).
    static A_NAMES: RefCell<(Vec<String>, Vec<String>)> = const { RefCell::new((Vec::new(), Vec::new())) };
}

/// `names::collect` is done (check.rs, as `check` starts).
pub fn names_done(n: usize) {
    if active() {
        AT_NAMES.with(|x| x.set(Some(n)));
    }
}

/// Is a dump being made? (Every hook is a no-op otherwise.)
pub fn active() -> bool {
    ON.with(Cell::get)
}

/// An item's check starts (`label` is made only while a dump is made); `n`
/// is the diagnostics' count.
pub fn enter(label: impl FnOnce() -> String, n: usize) {
    if !active() {
        return;
    }
    let l = label();
    ITEMS.with(|it| {
        let mut it = it.borrow_mut();
        it.push((l, n, n));
        STACK.with(|s| s.borrow_mut().push(it.len() - 1));
    });
}

/// The innermost item's check ends.
pub fn exit(n: usize) {
    if !active() {
        return;
    }
    if let Some(i) = STACK.with(|s| s.borrow_mut().pop()) {
        ITEMS.with(|it| it.borrow_mut()[i].2 = n);
    }
}

// ---- types, by structure ----------------------------------------------------

/// What printing a type or an expression reads.
struct Canon<'a> {
    d: Defs<'a>,
    /// The functions' names (keys), by id.
    fns: Vec<String>,
}

impl Canon<'_> {
    fn fname(&self, f: usize) -> String {
        self.fns.get(f).cloned().unwrap_or_else(|| format!("#{f}"))
    }

    fn ty(&self, t: &Type) -> String {
        let mut o = String::new();
        self.write_ty(&mut o, t);
        o
    }

    fn tys(&self, ts: &[Type]) -> String {
        ts.iter().map(|t| self.ty(t)).collect::<Vec<_>>().join(", ")
    }

    fn view(v: &View) -> &'static str {
        match v {
            View::Mut => "mut",
            View::Const => "const",
            View::Own => "own",
            View::Raw => "raw",
        }
    }

    fn param(&self, p: usize) -> String {
        let Some(pd) = self.d.params.get(p) else { return format!("?param{p}") };
        let crate::types::ParamDef { name, written: _, bounds: _, span: _, decl: _, of, insts: _, written_insts: _, proj, copy_of } = pd;
        let owner = match of {
            ParamOf::Func(f) => format!("fn {}", self.fname(*f)),
            ParamOf::Struct(s) => format!("struct {}", self.d.structs.get(*s).map_or("?", |x| x.name.as_str())),
            ParamOf::Enum(e) => format!("enum {}", self.d.enums.get(*e).map_or("?", |x| x.name.as_str())),
            ParamOf::Impl(sp) => format!("impl {}", sp.lo),
            ParamOf::Trait(t) => format!("trait {}", self.trait_name(t.0)),
            ParamOf::TraitImpl(i) => format!("trait impl {}", self.d.traits.impls.get(*i).map_or(0, |x| x.key)),
            ParamOf::TraitParam(t) => format!("trait param {}", self.trait_name(t.0)),
            ParamOf::Projection(q) => format!("projection of {}", self.param(*q)),
        };
        let proj = match proj {
            Some((t, ti, k)) => format!(" proj({}, {}, {k})", self.ty(t), self.inst(ti)),
            None => String::new(),
        };
        let copy = match copy_of {
            Some(q) => format!(" copy_of({})", self.param(*q)),
            None => String::new(),
        };
        format!("{name}@({owner}){proj}{copy}")
    }

    fn trait_name(&self, t: usize) -> String {
        self.d.traits.defs.get(t).map_or_else(|| format!("?trait{t}"), |x| x.name.clone())
    }

    fn inst(&self, i: &TraitInst) -> String {
        let TraitInst { trait_, args, bindings } = i;
        let b: Vec<String> = bindings.iter().map(|(k, t)| format!("{k}={}", self.ty(t))).collect();
        format!("{}<{}; {}>", self.trait_name(trait_.0), self.tys(args), b.join(", "))
    }

    fn dyn_trait(&self, dt: &DynTrait) -> String {
        let DynTrait { inst, supers } = dt;
        format!("dyn {} + [{}]", self.inst(inst), supers.iter().map(|s| self.inst(s)).collect::<Vec<_>>().join(", "))
    }

    fn struct_name(&self, id: usize) -> String {
        let Some(s) = self.d.structs.get(id) else { return format!("?struct{id}") };
        if let Some((tm, args)) = &s.inst {
            let base = self.struct_name(*tm);
            return format!("{base}<{}>", self.tys(args));
        }
        if let Some(c) = &s.closure {
            return format!("{{closure {}}}", c.key);
        }
        if s.tuple {
            let fs: Vec<Type> = s.fields.iter().map(|(_, t)| t.clone()).collect();
            return format!("({})", self.tys(&fs));
        }
        if let Some((b, t)) = &s.generic {
            return format!("{b:?}<{}>", self.ty(t));
        }
        s.name.clone()
    }

    fn enum_name(&self, id: usize) -> String {
        let Some(e) = self.d.enums.get(id) else { return format!("?enum{id}") };
        if let Some((tm, args)) = &e.inst {
            return format!("{}<{}>", self.enum_name(*tm), self.tys(args));
        }
        if let Some((b, args)) = &e.generic {
            return format!("{}<{}>", b.name(), self.tys(args));
        }
        e.name.clone()
    }

    fn write_ty(&self, o: &mut String, t: &Type) {
        match t {
            Type::Int(i) => o.push_str(i.name()),
            Type::F64 => o.push_str("f64"),
            Type::Bool => o.push_str("bool"),
            Type::Str => o.push_str("str"),
            Type::String => o.push_str("String"),
            Type::Unit => o.push_str("()"),
            Type::Never => o.push('!'),
            Type::Error => o.push_str("{error}"),
            Type::Formatter => o.push_str("Formatter"),
            Type::Param(p) => {
                let _ = write!(o, "P[{}]", self.param(*p));
            }
            Type::Array(e, n) => {
                let _ = write!(o, "[{n}]");
                self.write_ty(o, e);
            }
            Type::Slice(e, v) => {
                let _ = write!(o, "[]{} ", Self::view(v));
                self.write_ty(o, e);
            }
            Type::Ptr(e, v) => {
                let _ = write!(o, "*{} ", Self::view(v));
                self.write_ty(o, e);
            }
            Type::Dyn(e) => {
                o.push_str("[dyn]");
                self.write_ty(o, e);
            }
            Type::Fn(ps, r) => {
                let _ = write!(o, "fn({}) -> {}", self.tys(ps), self.ty(r));
            }
            Type::Struct(id) => {
                let _ = write!(o, "S[{}]", self.struct_name(*id));
            }
            Type::Enum(id) => {
                let _ = write!(o, "E[{}]", self.enum_name(*id));
            }
            Type::Tagged(id) => {
                let _ = write!(o, "T[{}]", self.enum_name(*id));
            }
            Type::DynPtr(dt, v) => {
                let _ = write!(o, "*{} {}", Self::view(v), self.dyn_trait(dt));
            }
            Type::Erased(dt) => {
                let _ = write!(o, "erased {}", self.dyn_trait(dt));
            }
        }
    }
}

/// A span as `lo-hi`.
fn sp(s: Span) -> String {
    format!("{}-{}", s.lo, s.hi)
}

/// A string on one line (`dump::escaped`'s rule).
fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

// ---- the typed tree ---------------------------------------------------------

struct Pr<'a> {
    c: &'a Canon<'a>,
    o: String,
}

impl Pr<'_> {
    fn exprs(&mut self, xs: &[Expr]) {
        for x in xs {
            self.o.push(' ');
            self.expr(x);
        }
    }

    fn opt(&mut self, x: &Option<Box<Expr>>) {
        match x {
            Some(x) => {
                self.o.push(' ');
                self.expr(x);
            }
            None => self.o.push_str(" -"),
        }
    }

    fn sub(&mut self, x: &Expr) {
        self.o.push(' ');
        self.expr(x);
    }

    fn expr(&mut self, e: &Expr) {
        let Expr { kind, ty, span } = e;
        let t = self.c.ty(ty);
        let _ = write!(self.o, "({} :{t} @{}", kind_name(kind), sp(*span));
        match kind {
            ExprKind::Int(v) | ExprKind::Float(v) => {
                let _ = write!(self.o, " {v}");
            }
            ExprKind::Bool(b) => {
                let _ = write!(self.o, " {b}");
            }
            ExprKind::Str(b) => {
                let _ = write!(self.o, " {:?}", String::from_utf8_lossy(b));
                if std::str::from_utf8(b).is_err() {
                    let _ = write!(self.o, " bytes{b:?}");
                }
            }
            ExprKind::Local(l) => {
                let _ = write!(self.o, " L{l}");
            }
            ExprKind::Global(g) => {
                let _ = write!(self.o, " G{g}");
            }
            ExprKind::IrqDisable | ExprKind::Null | ExprKind::EmptyGrowable => {}
            ExprKind::IrqRestore(x)
            | ExprKind::WaitShared(x)
            | ExprKind::WaitPoll(x)
            | ExprKind::AddrOf(x)
            | ExprKind::Deref(x)
            | ExprKind::Free(x)
            | ExprKind::Drop(x)
            | ExprKind::Forget(x)
            | ExprKind::MoveOut(x)
            | ExprKind::Take(x)
            | ExprKind::Clone(x)
            | ExprKind::Retype(x)
            | ExprKind::Panic(x)
            | ExprKind::Cast(x)
            | ExprKind::Len(x)
            | ExprKind::Cap(x)
            | ExprKind::BoxNew(x)
            | ExprKind::Unsize(x) => self.sub(x),
            ExprKind::Alloc(n) => self.opt(n),
            ExprKind::Temp(x, plans) => {
                self.sub(x);
                let _ = write!(self.o, " {plans:?}");
            }
            ExprKind::Cmp(total, a, b) => {
                let _ = write!(self.o, " {total}");
                self.sub(a);
                self.sub(b);
            }
            ExprKind::Swap(a, b) | ExprKind::Reserve(a, b) | ExprKind::Index(a, b) => {
                self.sub(a);
                self.sub(b);
            }
            ExprKind::Atomic(op, p, xs, ord) => {
                let _ = write!(self.o, " {op:?} {ord:?}");
                self.sub(p);
                self.exprs(xs);
            }
            ExprKind::Append(p, xs) => {
                self.sub(p);
                self.exprs(xs);
            }
            ExprKind::StructLit(fs) => {
                for (k, x) in fs {
                    let _ = write!(self.o, " .{k}");
                    self.sub(x);
                }
            }
            ExprKind::ArrayLit(xs) => self.exprs(xs),
            ExprKind::ArrayRepeat(x, n) => {
                let _ = write!(self.o, " x{n}");
                self.sub(x);
            }
            ExprKind::Unary(op, x) => {
                let _ = write!(self.o, " {op:?}");
                self.sub(x);
            }
            ExprKind::Binary(op, a, b) | ExprKind::Order(op, a, b) => {
                let _ = write!(self.o, " {op:?}");
                self.sub(a);
                self.sub(b);
            }
            ExprKind::Equal(eq, a, b) => {
                let _ = write!(self.o, " {eq}");
                self.sub(a);
                self.sub(b);
            }
            ExprKind::LayoutOf(op, t, f) => {
                let _ = write!(self.o, " {op:?} {} {f:?}", self.c.ty(t));
            }
            ExprKind::AssocConst(tr, ts, k) => {
                let _ = write!(self.o, " {} <{}> {k}", self.c.trait_name(tr.0), self.c.tys(ts));
            }
            ExprKind::Call(f, ts, xs, id) => {
                let _ = write!(self.o, " {} <{}> {}", self.c.fname(*f), self.c.tys(ts), if id.is_some() { "id" } else { "noid" });
                self.exprs(xs);
            }
            ExprKind::FuncRef(f, ts) => {
                let _ = write!(self.o, " {} <{}>", self.c.fname(*f), self.c.tys(ts));
            }
            ExprKind::CallIndirect(f, xs) => {
                self.sub(f);
                self.exprs(xs);
            }
            ExprKind::Variant(eid, k, xs) => {
                let et = self.c.d.enums.get(*eid).map_or(Type::Error, |x| x.ty(*eid));
                let _ = write!(self.o, " {} {k}", self.c.ty(&et));
                self.exprs(xs);
            }
            ExprKind::Print(xs, to) => {
                let _ = write!(self.o, " {to:?}");
                self.exprs(xs);
            }
            ExprKind::RegRead(a) => {
                let _ = write!(self.o, " {}", self.reg(a));
            }
            ExprKind::RegWrite(a, x) => {
                let _ = write!(self.o, " {}", self.reg(a));
                self.sub(x);
            }
            ExprKind::RegCompound(op, a, x) => {
                let _ = write!(self.o, " {op:?} {}", self.reg(a));
                self.sub(x);
            }
            ExprKind::RegWait(w) => {
                let hir::RegWait { acc, old, within } = &**w;
                let _ = write!(self.o, " {}", self.reg(acc));
                match old {
                    Some(x) => self.sub(x),
                    None => self.o.push_str(" -"),
                }
                match within {
                    Some((t, scale, b)) => {
                        let _ = write!(self.o, " within {scale}");
                        self.sub(t);
                        self.o.push(' ');
                        self.block(b);
                    }
                    None => self.o.push_str(" -"),
                }
            }
            ExprKind::Field(x, k) => {
                let _ = write!(self.o, " .{k}");
                self.sub(x);
            }
            ExprKind::Slice(x, lo, hi, incl) => {
                let _ = write!(self.o, " {incl}");
                self.sub(x);
                self.opt(lo);
                self.opt(hi);
            }
            ExprKind::If(c, then, els) => {
                self.sub(c);
                self.o.push(' ');
                self.block(then);
                self.opt(els);
            }
            ExprKind::While(c, b) => {
                self.sub(c);
                self.o.push(' ');
                self.block(b);
            }
            ExprKind::Loop(b) | ExprKind::Block(b) => {
                self.o.push(' ');
                self.block(b);
            }
            ExprKind::ForRange(l, lo, hi, incl, b) => {
                let _ = write!(self.o, " L{l} {incl}");
                self.sub(lo);
                self.sub(hi);
                self.o.push(' ');
                self.block(b);
            }
            ExprKind::ForEach(l, x, b) => {
                let _ = write!(self.o, " L{l}");
                self.sub(x);
                self.o.push(' ');
                self.block(b);
            }
            ExprKind::ForEachRef(l, x, b, w) => {
                let _ = write!(self.o, " L{l} {w}");
                self.sub(x);
                self.o.push(' ');
                self.block(b);
            }
            ExprKind::Match(x, arms) => {
                self.sub(x);
                for a in arms {
                    self.o.push(' ');
                    self.arm(a);
                }
            }
            ExprKind::Return(x, exit) => {
                let _ = write!(self.o, " x{exit}");
                self.opt(x);
            }
            ExprKind::Break(k, x, exit) => {
                let _ = write!(self.o, " {k} x{exit}");
                self.opt(x);
            }
            ExprKind::Continue(k, exit) => {
                let _ = write!(self.o, " {k} x{exit}");
            }
            ExprKind::FloatOp(op, xs) => {
                let _ = write!(self.o, " {op:?}");
                self.exprs(xs);
            }
            ExprKind::DynCall(f, slot, xs, id) => {
                let _ = write!(self.o, " {} {slot} {}", self.c.fname(*f), if id.is_some() { "id" } else { "noid" });
                self.exprs(xs);
            }
        }
        self.o.push(')');
    }

    fn reg(&self, a: &hir::RegAccess) -> String {
        let hir::RegAccess { reg, field, ty } = a;
        format!("reg{reg:?} {field:?} {}", self.c.ty(ty))
    }

    fn block(&mut self, b: &Block) {
        // (`drops`: milestone A's plans, written by the drop pass after hook B.)
        let Block { stmts, tail, ty, end, drops: _ } = b;
        let _ = write!(self.o, "{{:{} @{}", self.c.ty(ty), sp(*end));
        for s in stmts {
            self.o.push(' ');
            self.stmt(s);
        }
        if let Some(t) = tail {
            self.o.push_str(" tail ");
            self.expr(t);
        }
        self.o.push('}');
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let(l, x) => {
                let _ = write!(self.o, "[let L{l} ");
                self.expr(x);
            }
            Stmt::Assign(p, x, plan) => {
                let _ = write!(self.o, "[assign {plan:?} ");
                self.expr(p);
                self.sub(x);
            }
            Stmt::CompoundAssign(op, p, x) => {
                let _ = write!(self.o, "[assign{op:?} ");
                self.expr(p);
                self.sub(x);
            }
            Stmt::Defer(s) => {
                self.o.push_str("[defer ");
                self.stmt(s);
            }
            Stmt::Expr(x) => {
                self.o.push_str("[expr ");
                self.expr(x);
            }
        }
        self.o.push(']');
    }

    fn arm(&mut self, a: &Arm) {
        // (`drops` and `rest`: the drop pass's, after hook B.)
        let Arm { pats, guard, body, drops: _, rest: _ } = a;
        self.o.push_str("<arm");
        for p in pats {
            self.o.push(' ');
            self.pat(p);
        }
        match guard {
            Some(g) => {
                self.o.push_str(" if ");
                self.expr(g);
            }
            None => self.o.push_str(" -"),
        }
        self.o.push_str(" => ");
        self.expr(body);
        self.o.push('>');
    }

    fn pat(&mut self, p: &Pat) {
        match p {
            Pat::Wild => self.o.push_str("(Wild)"),
            Pat::Bind(l, m) => {
                let _ = write!(self.o, "(Bind L{l} {m:?})");
            }
            Pat::Int(v) => {
                let _ = write!(self.o, "(Int {v})");
            }
            Pat::Bool(b) => {
                let _ = write!(self.o, "(Bool {b})");
            }
            Pat::Variant(k, ps) => {
                let _ = write!(self.o, "(Variant {k}");
                for q in ps {
                    self.o.push(' ');
                    self.pat(q);
                }
                self.o.push(')');
            }
            Pat::Struct(ps) => {
                self.o.push_str("(Struct");
                for q in ps {
                    self.o.push(' ');
                    self.pat(q);
                }
                self.o.push(')');
            }
            Pat::Str(b) => {
                let _ = write!(self.o, "(Str {b:?})");
            }
            Pat::Or(ps) => {
                self.o.push_str("(Or");
                for q in ps {
                    self.o.push(' ');
                    self.pat(q);
                }
                self.o.push(')');
            }
            Pat::Range(lo, hi) => {
                let _ = write!(self.o, "(Range {lo} {hi})");
            }
            Pat::At(l, m, q) => {
                let _ = write!(self.o, "(At L{l} {m:?} ");
                self.pat(q);
                self.o.push(')');
            }
        }
    }

    /// A function: its header, locals and body, each statement on a line.
    fn func(&mut self, id: usize, f: &Func) {
        // Left out: `inst` and `sym` (mono's), `param_drops` (the drop
        // pass's).
        let Func { name, params, ret, locals, body, span, end, abi, variadic, tparams, impl_tparams, inst: _, sym: _, trait_decl, param_drops: _, regions } = f;
        let tps: Vec<String> = tparams.iter().map(|p| self.c.param(*p)).collect();
        let td = trait_decl.map_or_else(|| "-".to_string(), |t| self.c.fname(t));
        let _ = writeln!(
            self.o,
            "fn {id} {name:?} params {params:?} ret {} span {} end {} abi {abi:?} variadic {variadic} tparams [{}] impl_tparams {impl_tparams} trait_decl {td}",
            self.c.ty(ret),
            sp(*span),
            sp(*end),
            tps.join(", ")
        );
        if let Some(r) = regions {
            let _ = writeln!(self.o, "  regions {}", regions_text(r));
        }
        for (k, l) in locals.iter().enumerate() {
            let hir::Local { name, ty, span, param } = l;
            let _ = writeln!(self.o, "  local L{k} {name:?} {} @{} {param}", self.c.ty(ty), sp(*span));
        }
        let Block { stmts, tail, ty, end, drops: _ } = body;
        let _ = writeln!(self.o, "  body :{} @{}", self.c.ty(ty), sp(*end));
        for s in stmts {
            self.o.push_str("  ");
            self.stmt(s);
            self.o.push('\n');
        }
        if let Some(t) = tail {
            self.o.push_str("  tail ");
            self.expr(t);
            self.o.push('\n');
        }
    }

    fn global(&mut self, id: usize, g: &hir::Global) {
        let hir::Global { name, ty, mutable, shared, init, span, section, align, extern_ } = g;
        let _ = write!(self.o, "global {id} {name:?} {} mutable {mutable} shared {shared} @{} section {section:?} align {align:?} extern {extern_} init ", self.c.ty(ty), sp(*span));
        self.expr(init);
        self.o.push('\n');
    }
}

fn kind_name(k: &ExprKind) -> &'static str {
    match k {
        ExprKind::Int(_) => "Int",
        ExprKind::Float(_) => "Float",
        ExprKind::Bool(_) => "Bool",
        ExprKind::Str(_) => "Str",
        ExprKind::Local(_) => "Local",
        ExprKind::Global(_) => "Global",
        ExprKind::IrqDisable => "IrqDisable",
        ExprKind::IrqRestore(_) => "IrqRestore",
        ExprKind::WaitShared(_) => "WaitShared",
        ExprKind::WaitPoll(_) => "WaitPoll",
        ExprKind::Null => "Null",
        ExprKind::AddrOf(_) => "AddrOf",
        ExprKind::Deref(_) => "Deref",
        ExprKind::Alloc(_) => "Alloc",
        ExprKind::Free(_) => "Free",
        ExprKind::Drop(_) => "Drop",
        ExprKind::Forget(_) => "Forget",
        ExprKind::Temp(..) => "Temp",
        ExprKind::MoveOut(_) => "MoveOut",
        ExprKind::Cmp(..) => "Cmp",
        ExprKind::Take(_) => "Take",
        ExprKind::Swap(..) => "Swap",
        ExprKind::Atomic(..) => "Atomic",
        ExprKind::Clone(_) => "Clone",
        ExprKind::Retype(_) => "Retype",
        ExprKind::Append(..) => "Append",
        ExprKind::Reserve(..) => "Reserve",
        ExprKind::Panic(_) => "Panic",
        ExprKind::EmptyGrowable => "EmptyGrowable",
        ExprKind::StructLit(_) => "StructLit",
        ExprKind::ArrayLit(_) => "ArrayLit",
        ExprKind::ArrayRepeat(..) => "ArrayRepeat",
        ExprKind::Unary(..) => "Unary",
        ExprKind::Binary(..) => "Binary",
        ExprKind::Cast(_) => "Cast",
        ExprKind::LayoutOf(..) => "LayoutOf",
        ExprKind::AssocConst(..) => "AssocConst",
        ExprKind::Call(..) => "Call",
        ExprKind::FuncRef(..) => "FuncRef",
        ExprKind::CallIndirect(..) => "CallIndirect",
        ExprKind::Variant(..) => "Variant",
        ExprKind::Print(..) => "Print",
        ExprKind::RegRead(_) => "RegRead",
        ExprKind::RegWrite(..) => "RegWrite",
        ExprKind::RegCompound(..) => "RegCompound",
        ExprKind::RegWait(_) => "RegWait",
        ExprKind::Field(..) => "Field",
        ExprKind::Index(..) => "Index",
        ExprKind::Slice(..) => "Slice",
        ExprKind::Len(_) => "Len",
        ExprKind::Cap(_) => "Cap",
        ExprKind::If(..) => "If",
        ExprKind::While(..) => "While",
        ExprKind::Loop(_) => "Loop",
        ExprKind::ForRange(..) => "ForRange",
        ExprKind::ForEach(..) => "ForEach",
        ExprKind::ForEachRef(..) => "ForEachRef",
        ExprKind::Block(_) => "Block",
        ExprKind::Match(..) => "Match",
        ExprKind::Return(..) => "Return",
        ExprKind::Break(..) => "Break",
        ExprKind::Continue(..) => "Continue",
        ExprKind::Equal(..) => "Equal",
        ExprKind::FloatOp(..) => "FloatOp",
        ExprKind::BoxNew(_) => "BoxNew",
        ExprKind::Unsize(_) => "Unsize",
        ExprKind::DynCall(..) => "DynCall",
        ExprKind::Order(..) => "Order",
    }
}

/// FNV-1a, 64 bits (dump.rs's).
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// A function's text, or its digest when it is a built-in module's and
/// `--digest-builtin` is on.
fn func_text(c: &Canon, mods: &modules::Modules, id: usize, f: &Func) -> String {
    let mut p = Pr { c, o: String::new() };
    p.func(id, f);
    let builtin = mods.list.get(mods.at(f.span.lo)).is_some_and(|m| m.builtin) && f.span.lo != 0;
    if DIGEST.with(Cell::get) && builtin {
        format!("fn {id} {:?} digest {:016x}\n", f.name, fnv(p.o.as_bytes()))
    } else {
        p.o
    }
}

// ---- the tables, in id order --------------------------------------------------

/// The structs, enums and type parameters from `from` (ids) on, as `{:?}`
/// gives them (ids and all), and the traits whole.
fn tables(o: &mut String, d: &Defs, from: (usize, usize, usize)) {
    for id in from.0..d.structs.len() {
        let _ = writeln!(o, "table struct {id} {:?}", d.structs[id]);
    }
    for id in from.1..d.enums.len() {
        let _ = writeln!(o, "table enum {id} {:?}", d.enums[id]);
    }
    for id in from.2..d.params.len() {
        let _ = writeln!(o, "table param {id} {:?}", d.params[id]);
    }
}

/// The marks `Structs` and `Enums` keep beside their defs (SH2a0's built
/// review, MAJOR 1): LT2u's view marks (`lt2u_views`, read by
/// `view_struct`), and an enum's `j_lazy` and `order_key` (the IR's type
/// order). Every id, by its name.
fn marks(o: &mut String, c: &Canon) {
    let d = &c.d;
    let ss: Vec<String> = (0..d.structs.len()).filter(|&i| d.structs.lt2u_marked(i)).map(|i| c.struct_name(i)).collect();
    let es: Vec<String> = (0..d.enums.len()).filter(|&i| d.enums.lt2u_marked(i)).map(|i| c.enum_name(i)).collect();
    let jl: Vec<String> = (0..d.enums.len()).filter(|&i| d.enums.j_lazy(i)).map(|i| c.enum_name(i)).collect();
    let pr: Vec<String> = (0..d.enums.len())
        .filter_map(|i| {
            let (at, k, n) = d.enums.order_key(i);
            (k == 0).then(|| format!("{} ({at}, {k}, {n})", c.enum_name(i)))
        })
        .collect();
    let _ = writeln!(o, "marks lt2u structs {ss:?} enums {es:?} j_lazy {jl:?} promoted {pr:?}");
}

/// A function's regions (names/regions.rs), whole, and the answers SH2
/// takes from them (`sources`, `all_static`, `any_obj`).
fn regions_text(r: &crate::names::regions::FnRegions) -> String {
    let crate::names::regions::FnRegions { trait_fn, by_regions, names, own, held, ret, out, split, ret_split, t_out, obj, obj_ret, ret_f8 } = r;
    let out: Vec<String> = out.iter().map(|row| row.iter().map(|b| if *b { '1' } else { '0' }).collect()).collect();
    let st = |held: bool| -> Vec<bool> { (0..own.len()).map(|k| r.all_static(k, held)).collect() };
    format!(
        "trait_fn {trait_fn} by_regions {by_regions} names {names:?} own {own:?} held {held:?} ret {ret:?} out {out:?} split {split:?} ret_split {ret_split:?} t_out {t_out:?} obj {obj:?} obj_ret {obj_ret:?} ret_f8 {ret_f8:?} sources {:?} all_static own {:?} held {:?} any_obj {}",
        r.sources(),
        st(false),
        st(true),
        r.any_obj()
    )
}

/// What the checker admitted (hir.rs's `Admitted`), whole, sets sorted.
fn admitted_text(c: &Canon, a: &hir::Admitted) -> String {
    let hir::Admitted { calls, closures, closure_structs, exempt, own, own_values, boxed_views, lt2x_any, str_collect, w_calls } = a;
    let ids = |s: &std::collections::HashSet<hir::CallId>| {
        let mut v: Vec<u32> = s.iter().map(|c| c.0).collect();
        v.sort();
        v
    };
    let mut cl: Vec<String> = closures.iter().map(|(f, ls)| format!("{} {ls:?}", c.fname(*f))).collect();
    cl.sort();
    let cs: Vec<String> = closure_structs.iter().map(|(s, ks)| format!("{} {ks:?}", c.struct_name(*s))).collect();
    let mut ov: Vec<String> = own_values.iter().map(|(f, ts)| format!("{} <{}>", c.fname(*f), c.tys(ts))).collect();
    ov.sort();
    let mut bv: Vec<(u32, u32)> = boxed_views.iter().copied().collect();
    bv.sort();
    format!(
        "admitted calls {:?} closures {cl:?} closure_structs {cs:?} exempt {:?} own {:?} own_values {ov:?} boxed_views {bv:?} lt2x_any {:?} str_collect {str_collect} w_calls {:?}",
        ids(calls),
        ids(exempt),
        ids(own),
        lt2x_any.get(),
        ids(w_calls)
    )
}

fn traits(o: &mut String, c: &Canon) {
    let crate::types::Traits { defs, impls, table, multi, assumptions, values, proj_index, lang } = c.d.traits;
    for (k, t) in defs.iter().enumerate() {
        let crate::types::TraitDef { name, public, span, module, supers, methods, self_param, view_targets, params, defaults, super_insts, assoc, consts } = t;
        let _ = writeln!(
            o,
            "trait {k} {name:?} public {public} @{} module {module} supers {supers:?} self {} params [{}] defaults [{}] view_targets [{}] super_insts [{}]",
            sp(*span),
            c.param(*self_param),
            params.iter().map(|p| c.param(*p)).collect::<Vec<_>>().join(", "),
            defaults.iter().map(|t| t.as_ref().map_or("-".into(), |t| c.ty(t))).collect::<Vec<_>>().join(", "),
            view_targets.iter().map(|t| t.as_ref().map_or("-".into(), |t| c.ty(t))).collect::<Vec<_>>().join(", "),
            super_insts.iter().map(|i| c.inst(i)).collect::<Vec<_>>().join(", "),
        );
        for m in methods {
            let crate::types::TraitMethod { name, func, provided, recv, dispatch } = m;
            let _ = writeln!(o, "  method {name:?} {} provided {provided} recv {recv} {dispatch:?}", c.fname(*func));
        }
        for a in assoc {
            let crate::types::AssocType { name, span, bounds } = a;
            let _ = writeln!(o, "  assoc {name:?} @{} [{}]", sp(*span), bounds.iter().map(|i| c.inst(i)).collect::<Vec<_>>().join(", "));
        }
        for a in consts {
            let crate::types::AssocConst { name, span, ty, default } = a;
            let _ = writeln!(o, "  const {name:?} @{} {} {default:?}", sp(*span), c.ty(ty));
        }
    }
    for (k, im) in impls.iter().enumerate() {
        let crate::types::ImplDef { trait_, head, ty, params, methods, module, span, trait_span, derived, key, trait_args, assoc, consts, wheres, library } = im;
        let _ = writeln!(
            o,
            "impl {k} {} for {} head {head:?} params [{}] methods [{}] module {module} @{} trait@{} derived {derived} key {key} args [{}] assoc [{}] consts {consts:?} wheres [{}] library {library}",
            c.trait_name(trait_.0),
            c.ty(ty),
            params.iter().map(|p| c.param(*p)).collect::<Vec<_>>().join(", "),
            methods.iter().map(|m| m.map_or("-".into(), |f| c.fname(f))).collect::<Vec<_>>().join(", "),
            sp(*span),
            sp(*trait_span),
            c.tys(trait_args),
            c.tys(assoc),
            wheres.iter().map(|(t, i)| format!("{}: {}", c.ty(t), c.inst(i))).collect::<Vec<_>>().join(", "),
        );
    }
    let mut tb: Vec<String> = table.iter().map(|((t, h), i)| format!("trait-table {} {h:?} {i}", c.trait_name(t.0))).collect();
    tb.sort();
    let mut mu: Vec<String> = multi.iter().map(|((t, h), i)| format!("trait-multi {} {h:?} {i:?}", c.trait_name(t.0))).collect();
    mu.sort();
    for l in tb.iter().chain(&mu) {
        let _ = writeln!(o, "{l}");
    }
    for (t, i) in assumptions {
        let _ = writeln!(o, "assumption {}: {}", c.ty(t), c.inst(i));
    }
    for (k, v) in values.iter().enumerate() {
        let crate::types::ConstValue { name, ty, params, self_ty, span } = v;
        let _ = writeln!(
            o,
            "value {k} {name:?} {} params [{}] self {} @{}",
            c.ty(ty),
            params.iter().map(|p| c.param(*p)).collect::<Vec<_>>().join(", "),
            self_ty.as_ref().map_or("-".into(), |t| c.ty(t)),
            sp(*span)
        );
    }
    let pi = proj_index.0.lock().map(|g| {
        let mut v: Vec<String> = g.1.iter().map(|((t, i, k), p)| format!("proj {} {} {k} -> {}", c.ty(t), c.inst(i), c.param(*p))).collect();
        v.sort();
        (g.0, v)
    });
    if let Ok((n, v)) = pi {
        let _ = writeln!(o, "proj-count {n}");
        for l in v {
            let _ = writeln!(o, "{l}");
        }
    }
    let _ = writeln!(o, "lang {lang:?}");
}

// ---- --sigs: after names::collect ----------------------------------------------

fn sigs(o: &mut String, g: &Globals) {
    let Globals {
        structs: _,
        struct_ids,
        struct_spans,
        enums: _,
        enum_ids,
        enum_spans,
        devices,
        device_ids,
        device_spans,
        regs,
        funcs,
        func_ids,
        methods,
        main,
        main_err,
        globals,
        global_ids,
        broken,
        consts: _,
        const_stack: _,
        const_pre: _,
        opts: _,
        layouts_ready,
        early_consts,
        length_errors,
        mods: _,
        linux_lib,
        linux_calls,
        pending_mixed,
        dyn_pending,
        headers_ready,
        texts: _,
        where_spans,
        own_list,
        index_calls,
        call_ids,
        admitted,
        f8,
        f8_forms: _,
        f8_written: _,
        f8_sig,
        lib_callee,
        lt_leaves: _,
        proj_stops,
        names_cache: _,
        params: _,
        impl_params,
        expansion_edges,
        closure_funcs: _,
        closure_dead: _,
        obligations: _,
        view_obligations: _,
        proj_roots: _,
        bound_args: _,
        traits: _,
        trait_ids,
        impl_ids,
        asserted,
        missing,
        bound_refs,
        // (Spans, left out: they reach diagnostics, which are compared.)
        bound_spans: _,
        const_exprs,
    } = g;
    let c = Canon { d: g.defs(), fns: funcs.iter().map(|f| f.key.clone()).collect() };
    let d = &c.d;
    for id in 0..d.structs.len() {
        let crate::types::StructDef { name, fields, params, inst, tuple, packed, align, generic, union, bits, pads, allow_zero, closure, views } = &d.structs[id];
        let fs: Vec<String> = fields.iter().map(|(n, t)| format!("{n}: {}", c.ty(t))).collect();
        let _ = writeln!(
            o,
            "struct {} name {name:?} fields [{}] params [{}] inst {} tuple {tuple} packed {packed:?} align {align:?} generic {} union {union} bits {bits:?} pads [{}] allow_zero {allow_zero} closure {} views {views} span {}",
            c.struct_name(id),
            fs.join(", "),
            params.iter().map(|p| c.param(*p)).collect::<Vec<_>>().join(", "),
            inst.as_ref().map_or("-".into(), |(t, a)| format!("{}<{}>", c.struct_name(*t), c.tys(a))),
            generic.as_ref().map_or("-".into(), |(b, t)| format!("{b:?}<{}>", c.ty(t))),
            pads.iter().map(|(k, t, w)| format!("{k} {} {w}", c.ty(t))).collect::<Vec<_>>().join(", "),
            closure.as_ref().map_or("-".into(), |x| format!("{}", x.key)),
            struct_spans.get(id).map_or("-".into(), |s| sp(*s)),
        );
    }
    for id in 0..d.enums.len() {
        let crate::types::EnumDef { name, tag, variants, tagged, generic, params, inst, allow_zero, views } = &d.enums[id];
        let vs: Vec<String> = variants
            .iter()
            .map(|v| {
                let crate::types::VariantDef { name, value, fields } = v;
                format!("{name} = {value} ({})", c.tys(fields))
            })
            .collect();
        let _ = writeln!(
            o,
            "enum {} name {name:?} tag {tag:?} variants [{}] tagged {tagged} generic {} params [{}] inst {} allow_zero {allow_zero} views {views} span {}",
            c.enum_name(id),
            vs.join(", "),
            generic.as_ref().map_or("-".into(), |(b, a)| format!("{}<{}>", b.name(), c.tys(a))),
            params.iter().map(|p| c.param(*p)).collect::<Vec<_>>().join(", "),
            inst.as_ref().map_or("-".into(), |(t, a)| format!("{}<{}>", c.enum_name(*t), c.tys(a))),
            enum_spans.get(id).map_or("-".into(), |s| sp(*s)),
        );
    }
    for (k, dv) in devices.iter().enumerate() {
        let _ = writeln!(o, "device {k} {dv:?} span {}", device_spans.get(k).map_or("-".into(), |s| sp(*s)));
    }
    for (k, r) in regs.iter().enumerate() {
        let _ = writeln!(o, "reg {k} {r:?}");
    }
    for (k, f) in funcs.iter().enumerate() {
        let names::FnSig { key, params, param_names, ret, span, abi, unsafe_, variadic, method, test, generics, impl_generics, trait_fn, wheres, local_bounds, local_assumptions, t_outlives: _, recv, regions } = f;
        let m = method.as_ref().map_or("-".into(), |m| {
            let names::MethodSig { owner, name, recv, public } = m;
            let ow = match owner {
                names::Owner::Struct(s) => c.struct_name(*s),
                names::Owner::Enum(e) => c.enum_name(*e),
            };
            format!("{ow}.{name} recv {recv:?} public {public}")
        });
        let tf = match trait_fn {
            Some(names::TraitFn::Decl(t, i)) => format!("decl {} {i}", c.trait_name(t.0)),
            Some(names::TraitFn::Impl(i, m)) => format!("impl {i} {m}"),
            None => "-".into(),
        };
        let _ = writeln!(
            o,
            "fnsig {k} {key:?} params ({}) names {param_names:?} ret {} span {} abi {abi:?} unsafe {unsafe_} variadic {variadic} method {m} test {test} generics [{}] impl_generics {impl_generics} trait_fn {tf} wheres [{}] local_bounds [{}] local_assumptions [{}] recv {recv:?}",
            c.tys(params),
            c.ty(ret),
            sp(*span),
            generics.iter().map(|p| c.param(*p)).collect::<Vec<_>>().join(", "),
            wheres.iter().map(|(t, i)| format!("{}: {}", c.ty(t), c.inst(i))).collect::<Vec<_>>().join(", "),
            local_bounds.iter().map(|(p, i)| format!("{}: {}", c.param(*p), c.inst(i))).collect::<Vec<_>>().join(", "),
            local_assumptions.iter().map(|(t, i)| format!("{}: {}", c.ty(t), c.inst(i))).collect::<Vec<_>>().join(", "),
        );
        if let Some(r) = regions {
            let _ = writeln!(o, "fnregions {k} {key:?} {}", regions_text(r));
        }
    }
    let mut ms: Vec<String> = methods
        .iter()
        .map(|((ow, n), f)| {
            let ow = match ow {
                names::Owner::Struct(s) => c.struct_name(*s),
                names::Owner::Enum(e) => c.enum_name(*e),
            };
            format!("method {ow} {n:?} {}", c.fname(*f))
        })
        .collect();
    ms.sort();
    for l in ms {
        let _ = writeln!(o, "{l}");
    }
    for (k, gl) in globals.iter().enumerate() {
        let names::GlobalSig { name, ty, mutable, shared, span, decl: _, attrs, extern_ } = gl;
        let _ = writeln!(o, "globalsig {k} {name:?} {} mutable {mutable} shared {shared} span {} attrs {attrs:?} extern {extern_}", ty.as_ref().map_or("-".into(), |t| c.ty(t)), sp(*span));
    }
    traits(o, &c);
    for (p, b) in d.params.iter().enumerate() {
        let crate::types::ParamDef { name: _, written, bounds, span, decl, of: _, insts, written_insts, proj: _, copy_of: _ } = b;
        let _ = writeln!(
            o,
            "param {p} {} written {written:?} bounds {bounds:?} span {} decl {} insts [{}] written_insts [{}]",
            c.param(p),
            sp(*span),
            sp(*decl),
            insts.iter().map(|i| c.inst(i)).collect::<Vec<_>>().join(", "),
            written_insts.iter().map(|i| c.inst(i)).collect::<Vec<_>>().join(", "),
        );
    }
    // The name tables, sorted.
    let sorted = |m: Vec<String>| {
        let mut m = m;
        m.sort();
        m
    };
    for l in sorted(struct_ids.iter().map(|(k, v)| format!("struct-id {k:?} {v}")).collect())
        .into_iter()
        .chain(sorted(enum_ids.iter().map(|(k, v)| format!("enum-id {k:?} {v}")).collect()))
        .chain(sorted(device_ids.iter().map(|(k, v)| format!("device-id {k:?} {v}")).collect()))
        .chain(sorted(func_ids.iter().map(|(k, v)| format!("func-id {k:?} {v}")).collect()))
        .chain(sorted(global_ids.iter().map(|(k, v)| format!("global-id {k:?} {v}")).collect()))
        .chain(sorted(trait_ids.iter().map(|(k, v)| format!("trait-id {k:?} {}", v.0)).collect()))
        .chain(sorted(impl_ids.iter().map(|(k, v)| format!("impl-id {k} {v}")).collect()))
        .chain(sorted(impl_params.iter().map(|(k, v)| format!("impl-params {k} {:?}", v.as_ref().map(|ps| ps.iter().map(|p| c.param(*p)).collect::<Vec<_>>()))).collect()))
        .chain(sorted(bound_refs.iter().map(|(k, v)| format!("bound-refs {} {:?}", c.param(*k), v.iter().map(|(t, b)| (c.trait_name(t.0), b)).collect::<Vec<_>>())).collect()))
    {
        let _ = writeln!(o, "{l}");
    }
    let _ = writeln!(o, "main {:?} main_err {main_err:?}", main.map(|m| c.fname(m)));
    let _ = writeln!(o, "broken {broken:?}");
    let _ = writeln!(o, "layouts_ready {layouts_ready} headers_ready {headers_ready} early_consts {:?} length_errors {:?}", early_consts.borrow(), length_errors.borrow());
    let _ = writeln!(o, "linux_lib {:?} linux_calls {:?}", linux_lib.borrow(), linux_calls.borrow());
    let pm: Vec<String> = pending_mixed.borrow().iter().map(|(b, ts, s)| format!("{b:?} ({}) @{}", c.tys(ts), sp(*s))).collect();
    let dp: Vec<String> = dyn_pending.borrow().iter().map(|(dt, s)| format!("{} @{}", c.dyn_trait(dt), sp(*s))).collect();
    let _ = writeln!(o, "pending_mixed {pm:?} dyn_pending {dp:?}");
    let _ = writeln!(o, "where_spans {where_spans:?}");
    let ol: Vec<String> = own_list.iter().map(|(t, s)| format!("{} {s:?}", c.ty(t))).collect();
    let _ = writeln!(o, "own_list {ol:?} index_calls {:?} call_ids {}", index_calls.borrow(), call_ids.get());
    let _ = writeln!(o, "f8 {} f8_sig {} lib_callee {}", f8.get(), f8_sig.get(), lib_callee.get());
    let ps: Vec<String> = proj_stops.iter().map(|(a, b, k)| format!("{} {} {k}", c.param(*a), c.param(*b))).collect();
    let _ = writeln!(o, "proj_stops {ps:?}");
    let ee: Vec<String> = expansion_edges
        .borrow()
        .iter()
        .map(|e| {
            let names::Edge { from, to, growing, span, what, arg, undecided, auto } = e;
            format!("{} -> {} growing {growing} @{} {what:?} {} undecided {undecided} auto {auto}", c.param(*from), c.param(*to), sp(*span), c.ty(arg))
        })
        .collect();
    let _ = writeln!(o, "expansion_edges {ee:?}");
    let asr: Vec<String> = asserted.iter().map(|(h, t, s, ty)| format!("{h:?} {} @{} {}", c.trait_name(t.0), sp(*s), c.ty(ty))).collect();
    let _ = writeln!(o, "asserted {asr:?} missing {missing:?} const_exprs {}", const_exprs.len());
    let _ = writeln!(o, "{}", admitted_text(&c, &admitted.borrow()));
    marks(o, &c);
    tables(o, d, (0, 0, 0));
}

// ---- the hooks -------------------------------------------------------------------

fn fn_names(g: &Globals, funcs: &[(usize, Func)]) -> Vec<String> {
    let n = funcs.iter().map(|(i, _)| i + 1).max().unwrap_or(0).max(g.funcs.len());
    let mut v: Vec<String> = (0..n).map(|i| g.funcs.get(i).map_or_else(|| format!("#{i}"), |f| f.key.clone())).collect();
    for (i, f) in funcs {
        v[*i] = f.name.clone();
    }
    v
}

/// Hook A (check.rs, before `callonly::analyse`): every function, global,
/// handler and associated constant as checking made them, and the tables.
pub fn hook_a(g: &Globals, funcs: &[(usize, Func)], globals: &[Option<hir::Global>], handlers: &[(hir::Handler, Span, String)], assoc_values: &[Option<Expr>], ndiags: usize) {
    if !active() {
        return;
    }
    let c = Canon { d: g.defs(), fns: fn_names(g, funcs) };
    let mut o = String::from("hook A\n");
    let mut fs: Vec<&(usize, Func)> = funcs.iter().collect();
    fs.sort_by_key(|(i, _)| *i);
    for (id, f) in fs {
        o.push_str(&func_text(&c, &g.mods, *id, f));
    }
    for (k, gl) in globals.iter().enumerate() {
        match gl {
            Some(gl) => {
                let mut p = Pr { c: &c, o: String::new() };
                p.global(k, gl);
                o.push_str(&p.o);
            }
            None => {
                let _ = writeln!(o, "global {k} none");
            }
        }
    }
    for (h, at, what) in handlers {
        let hir::Handler { kind, source, ack, func } = h;
        let kind = match kind {
            hir::HandlerKind::Interrupt(n) => format!("interrupt {n:?}"),
            hir::HandlerKind::Every(ms) => format!("every {ms}"),
        };
        let _ = writeln!(o, "handler {kind} source {source} ack {ack:?} func {} @{} {what:?}", c.fname(*func), sp(*at));
    }
    for (k, v) in assoc_values.iter().enumerate() {
        match v {
            Some(x) => {
                let mut p = Pr { c: &c, o: format!("assoc {k} ") };
                p.expr(x);
                o.push_str(&p.o);
                o.push('\n');
            }
            None => {
                let _ = writeln!(o, "assoc {k} none");
            }
        }
    }
    traits(&mut o, &c);
    let _ = writeln!(o, "{}", admitted_text(&c, &g.admitted.borrow()));
    marks(&mut o, &c);
    tables(&mut o, &c.d, (0, 0, 0));
    OUT.with(|x| x.borrow_mut().push_str(&o));
    A_NAMES.with(|n| *n.borrow_mut() = (c.d.structs.iter().map(|x| x.name.clone()).collect(), c.d.enums.iter().map(|x| x.name.clone()).collect()));
    let nf = funcs.iter().map(|(i, _)| i + 1).max().unwrap_or(0);
    AT_A.with(|a| a.set(Some((ndiags, nf, c.d.structs.len(), c.d.enums.len(), c.d.params.len()))));
}

/// Hook B (check.rs, before `hoist_lends`): the functions made after hook
/// A, the program's fields, and the tables made since A.
pub fn hook_b(prog: &hir::Program, ndiags: usize) {
    if !active() {
        return;
    }
    let hir::Program {
        structs: _,
        enums: _,
        funcs,
        regs: _,
        main,
        globals: _,
        c_library,
        handlers: _,
        os,
        process,
        tests,
        lazy,
        params: _,
        reached: _,
        traits: _,
        impl_fns: _,
        drop_hidden,
        texts: _,
        assoc_values: _,
        may_grow,
        own_wheres,
        proj_stops,
        lost_at,
        verdicts: _,
        view_verdicts: _,
        index_calls,
        admitted,
        vtables: _,
        lt_leaves: _,
        t_outlives: _,
        inst_regions: _,
        own_instances: _,
        last_call_id,
        type_spans,
        f8,
        f8_forms,
        f8_written,
        f8_locals: _,
        f8_fns,
        f8_on: _,
    } = prog;
    let c = Canon { d: prog.defs(), fns: funcs.iter().map(|f| f.name.clone()).collect() };
    let (_, nf, ns, ne, np) = AT_A.with(Cell::get).unwrap_or((0, 0, 0, 0, 0));
    let mut o = String::from("hook B\n");
    // (Hook A printed the functions as checking made them; the global
    // passes since may have changed one: `name_dyn_enums` renames types.)
    for (id, f) in funcs.iter().enumerate().skip(nf) {
        o.push_str(&func_text(&c, &modules::Modules::default(), id, f));
    }
    let _ = writeln!(o, "main {} c_library {c_library} os {os} process {process}", c.fname(*main));
    for t in tests {
        let hir::Test { func, run, name, span, library } = t;
        let _ = writeln!(o, "test {} run {} {name:?} @{} library {library}", c.fname(*func), c.fname(*run), sp(*span));
    }
    let lz: Vec<usize> = lazy.iter().enumerate().filter(|(_, b)| **b).map(|(i, _)| i).collect();
    let _ = writeln!(o, "lazy {lz:?}");
    let _ = writeln!(o, "drop_hidden {drop_hidden:?}");
    let _ = writeln!(o, "may_grow {may_grow:?}");
    let ow: Vec<String> = own_wheres.iter().map(|(t, s)| format!("{} {s:?}", c.ty(t))).collect();
    let _ = writeln!(o, "own_wheres {ow:?}");
    let ps: Vec<String> = proj_stops.iter().map(|(p, n, h)| format!("{} {n:?} {h:?}", c.param(*p))).collect();
    let _ = writeln!(o, "proj_stops {ps:?}");
    let _ = writeln!(o, "lost_at {lost_at:?}");
    let sorted = |s: &std::collections::HashSet<(u32, u32)>| {
        let mut v: Vec<(u32, u32)> = s.iter().copied().collect();
        v.sort();
        v
    };
    let _ = writeln!(o, "index_calls {:?}", sorted(index_calls));
    let _ = writeln!(o, "f8 {f8} f8_forms {:?} f8_written {:?}", sorted(f8_forms), sorted(f8_written));
    let _ = writeln!(o, "type_spans {type_spans:?}");
    let _ = writeln!(o, "last_call_id {last_call_id}");
    let _ = writeln!(o, "{}", admitted_text(&c, admitted));
    // (`Admitted::lt2x` as it would answer, without filling its cache.)
    let lt2x = !admitted.boxed_views.is_empty() || funcs.iter().any(|f| f.regions.as_ref().is_some_and(|r| r.any_obj()));
    let mut ff: Vec<String> = f8_fns.iter().map(|f| c.fname(*f)).collect();
    ff.sort();
    let on: Vec<String> = (0..funcs.len()).filter(|&i| prog.f8_fn(i)).map(|i| c.fname(i)).collect();
    let _ = writeln!(o, "lt2x {lt2x} f8_fns {ff:?} f8_fn {on:?}");
    marks(&mut o, &c);
    A_NAMES.with(|n| {
        let n = n.borrow();
        for (id, old) in n.0.iter().enumerate() {
            if c.d.structs.get(id).is_some_and(|x| x.name != *old) {
                let _ = writeln!(o, "renamed struct {id} {old:?} -> {:?}", c.d.structs[id].name);
            }
        }
        for (id, old) in n.1.iter().enumerate() {
            if c.d.enums.get(id).is_some_and(|x| x.name != *old) {
                let _ = writeln!(o, "renamed enum {id} {old:?} -> {:?}", c.d.enums[id].name);
            }
        }
    });
    tables(&mut o, &c.d, (ns, ne, np));
    OUT.with(|x| x.borrow_mut().push_str(&o));
    AT_B.with(|b| b.set(Some(ndiags)));
}

// ---- the command -------------------------------------------------------------------

pub fn main(args: &[String]) -> ExitCode {
    let mut sigs_only = false;
    let mut test = false;
    let mut digest = false;
    let mut target = crate::target::DEFAULT;
    let mut mmio = None;
    let mut c_library = false;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--sigs" => sigs_only = true,
            "--digest-builtin" => digest = true,
            "--lib" => c_library = true,
            "--test" => test = true,
            "--target" => match it.next().and_then(|t| Target::from_name(t)) {
                Some(t) => target = t,
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            "--mmio" => match it.next().and_then(|t| Mmio::from_name(t)) {
                Some(m) => mmio = Some(m),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            s if s.starts_with('-') => {
                eprintln!("klc dump-hir: unknown option `{s}`\n{USAGE}");
                return ExitCode::from(2);
            }
            s => file = Some(s.to_string()),
        }
    }
    let Some(path) = file else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let mmio = mmio.unwrap_or(target.default_mmio());
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            println!("error: klc: can't read {}: {e}", Path::new(&path).display());
            return ExitCode::from(1);
        }
    };
    ON.with(|x| x.set(true));
    DIGEST.with(|x| x.set(digest));
    let mut out = String::new();
    let _ = writeln!(out, "file {path}");
    let files = modules::Files { library: &driver::library, read: &driver::read_file, context: &[] };
    let (src, diags, n_names) = if sigs_only {
        // As driver.rs's `front_end_opts` begins.
        let mut src = Source::new(path.clone(), text);
        let mut diags = Diags::default();
        let module = modules::load(&files, &mut src, &mut diags);
        let opts = check::CheckOptions { linux_mmio: mmio == Mmio::Linux, baremetal: target == Target::KlausscpuNone, user_mode: target == Target::KlausscpuLinux, library: false, test, c_library };
        let g = names::collect(&module, opts, &mut diags);
        out.push_str("sigs\n");
        sigs(&mut out, &g);
        let n = diags.list.len();
        (src, diags, Some(n))
    } else {
        let f = driver::front_end_opts(path.clone(), text, target, mmio, &files, false, test, c_library);
        out.push_str(&OUT.with(|x| std::mem::take(&mut *x.borrow_mut())));
        (f.src, f.diags, AT_NAMES.with(Cell::get))
    };
    crate::dump::diagnostics(&mut out, &diags, &src);
    let show = |n: Option<usize>| n.map_or("-".to_string(), |n| n.to_string());
    let a = AT_A.with(Cell::get).map(|x| x.0);
    let b = AT_B.with(Cell::get);
    let _ = writeln!(out, "phases names {} A {} B {}", show(n_names), show(a), show(b));
    out.push_str("items\n");
    ITEMS.with(|it| {
        for (l, from, to) in it.borrow().iter() {
            if to > from {
                let _ = writeln!(out, "item {} {from} {to}", esc(l));
            }
        }
    });
    out.push_str("sites\n");
    for (i, d) in diags.list.iter().enumerate() {
        let _ = writeln!(out, "site {i} {}:{}", d.site.file(), d.site.line());
    }
    print!("{out}");
    ON.with(|x| x.set(false));
    ExitCode::SUCCESS
}
