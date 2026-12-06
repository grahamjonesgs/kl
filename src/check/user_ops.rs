//! Operators on the program's types (milestone I, plan §28.5): `a + b`,
//! `-a`, `a += b` and `a[i]` where an operand is a struct, enum or type
//! parameter call the `ops` trait's method, `H::Call(ops.Add.add, [L, R],
//! [a, b])`. klc's own operands keep check.rs's code, first and unchanged
//! (invariant 2): the trait path starts only where that code would report
//! an error.

use super::*;
use crate::ast::BinOp;
use crate::types::{TraitId, TraitInst};

/// The `ops` trait's index of a binary operator (`LangTraits::binary`).
pub(super) fn op_index(op: BinOp) -> Option<usize> {
    Some(match op {
        BinOp::Add => 0,
        BinOp::Sub => 1,
        BinOp::Mul => 2,
        BinOp::Div => 3,
        BinOp::Rem => 4,
        BinOp::And => 5,
        BinOp::Or => 6,
        BinOp::Xor => 7,
        BinOp::Shl => 8,
        BinOp::Shr => 9,
        _ => return None,
    })
}

/// How `p op= v` is checked (`FnChecker::trait_compound`).
pub(super) enum Compound {
    /// Main's code, the value not checked yet.
    Main(hir::Expr),
    /// Main's code, the value checked as main's `compound_operand` checks
    /// it.
    MainChecked(hir::Expr, hir::Expr),
    /// The trait's method's call (or an error, reported).
    Trait(hir::Expr),
}

/// The trait's name as the messages and fixes write it.
const OP_NAMES: [&str; 10] = ["Add", "Sub", "Mul", "Div", "Rem", "BitAnd", "BitOr", "BitXor", "Shl", "Shr"];

/// Can a value of type `t` be a trait operand (plan §28.5.2): a struct,
/// enum or union of the program's, or a type parameter? (klc's own types
/// keep main's operators.)
pub(super) fn trait_operand(t: &Type) -> bool {
    matches!(t, Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) | Type::Param(_))
}

impl FnChecker<'_> {
    /// The `ops` trait of binary operator `op` (or its `...Assign`), when
    /// klc's library is loaded.
    pub(super) fn op_trait(&self, op: BinOp, assign: bool) -> Option<TraitId> {
        let k = op_index(op)?;
        let l = &self.g.traits.lang;
        if assign { l.assign[k] } else { l.binary[k] }
    }

    /// The `Rhs` hint for the second operand of trait `t` on a first of
    /// type `a` (plan §28.5.2 step 1): the one candidate's `Rhs`; for an
    /// integer literal, Rust's choice among the candidates' integer types.
    fn rhs_hint(&self, t: TraitId, a: &Type, r: &ast::Expr) -> Option<Type> {
        let h = self.trait_hint_for(t, a)?;
        let rhs: Vec<Type> = h.cands.iter().filter_map(|c| c.first().cloned()).collect();
        if rhs.len() == 1 {
            return Some(rhs[0].clone());
        }
        if super::literal_value(r).is_some() {
            let ints: Vec<&Type> = rhs.iter().filter(|t| t.is_int()).collect();
            return match ints.len() {
                1 => Some(ints[0].clone()),
                _ if ints.contains(&&Type::Int(IntTy::I32)) => Some(Type::Int(IntTy::I32)),
                _ => None,
            };
        }
        None
    }

    /// The type an integer literal first operand takes before a trait
    /// operand second (`2 * f`, plan §28.5.2 step 1): Rust's choice among
    /// the integer heads with an `impl` of trait `t` whose `Rhs` is `b`.
    fn literal_lhs(&self, t: TraitId, b: &Type) -> Option<Type> {
        let d = self.g.defs();
        let mut ints: Vec<Type> = Vec::new();
        for it in IntTy::ALL {
            let h = crate::types::Head::Int(it);
            for i in crate::gtraits::impls_of(t, h, &d) {
                if self.g.traits.impls[i].trait_args.first() == Some(b) {
                    ints.push(Type::Int(it));
                }
            }
        }
        match ints.len() {
            0 => None,
            1 => Some(ints[0].clone()),
            _ if ints.contains(&Type::Int(IntTy::I32)) => Some(Type::Int(IntTy::I32)),
            _ => None,
        }
    }

    /// The call of trait `t`'s method `mi` (an operator's) with `Self` =
    /// `a.ty` and its arguments `targs` after `Self`, the values `vals`
    /// (the operator written `sym`: `+`, `+=`, `-`, `[]`): its bounds
    /// checked (`Self` has the instance), its type the `Output`
    /// normalized. None when `Self` hasn't the instance (not reported: the
    /// caller reports it); an error expression after an error reported
    /// here (a type argument refused, fix OP).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn op_call(&mut self, t: TraitId, mi: usize, self_ty: Type, targs: Vec<Type>, vals: Vec<hir::Expr>, sym: &str, op_span: Span, span: Span) -> Option<hir::Expr> {
        let fid = self.g.traits.defs[t.0].methods[mi].func;
        let mut all = vec![self_ty.clone()];
        all.extend(targs);
        let os = self.g.os_module().is_some();
        let inst = TraitInst { trait_: t, args: all[1..1 + self.g.traits.defs[t.0].params.len()].to_vec(), bindings: Vec::new() };
        if crate::gtraits::satisfies_inst(&self_ty, &inst, &self.g.defs(), os).is_err() {
            return None;
        }
        // Its type arguments, as the method call's (fix OP, plan §34):
        // `t + x` is refused where `t.add(x)` is.
        if !self.implicit_call_ok(fid, &all, sym, span) {
            return Some(err_expr(span));
        }
        let gens = self.g.funcs[fid].generics.clone();
        let ret = self.g.funcs[fid].ret.clone();
        let params = self.g.funcs[fid].params.clone();
        let ty = self.subst_all(&ret, &gens, &all);
        // (R3′ on an admitted call's result, milestone LT2.)
        let cid = self.take_call();
        if !self.admitted_result_ok(cid, &ty, &format!("`{sym}`"), span) {
            return Some(err_expr(span));
        }
        self.last_call = cid;
        // Each value fitted to its parameter's type.
        let mut out = Vec::new();
        for (i, x) in vals.into_iter().enumerate() {
            let want = self.subst_all(&params[i], &gens, &all);
            let sp = x.span;
            out.push(self.fit(x, &want, sp, &Dest::Other));
        }
        self.call_edges(fid, &all, span);
        self.trait_edges(t, Some(mi), &self_ty, span);
        let np = self.g.traits.defs[t.0].params.len();
        crate::ide::use_(op_span, crate::ide::Def::Func(self.resolved_fn_args(t, mi, &self_ty, &all[1..1 + np])));
        Some(hir::Expr { kind: H::Call(fid, all, out, self.take_call()), ty, span })
    }

    /// An implicit trait call's type arguments `targs` for function `fid`
    /// (fix OP, plan §34): checked as the method call it stands for checks
    /// them (`targs_ok`: U's rule, J's pending obligations), each error
    /// with a note naming the call, written `sym` (`+`, `[]`, `?`), and a
    /// help for an operand (U's is a generic function's writer's).
    pub(super) fn implicit_call_ok(&mut self, fid: usize, targs: &[Type], sym: &str, span: Span) -> bool {
        let gens = self.g.funcs[fid].generics.clone();
        let mut ok = true;
        self.implicit_targs = Some((gens.clone(), targs.to_vec()));
        // (The call's id, for its `H::Call`: a plain view admitted here is
        // recorded by it, milestone LT2, LD400.)
        let cid = self.g.call_id();
        for (p, t) in gens.iter().zip(targs) {
            let at = self.diags.list.len();
            let shown = crate::modules::shown_key(&crate::names::shown_msg(&self.g.funcs[fid].key)).into_owned();
            let pn = &self.g.params[*p].name;
            let note = format!("`{sym}` here is the call `{shown}`, whose `{pn}` is this type: an implicit call is checked as the method call it stands for");
            // (V-a's obligation, if one is made, carries the note.)
            self.implicit_note = Some(note.clone());
            self.admit_live = Some((fid, cid, Some(targs.to_vec())));
            ok &= self.targs_ok(std::slice::from_ref(p), std::slice::from_ref(t), span);
            self.admit_live = None;
            self.implicit_note = None;
            if self.diags.list.len() > at {
                let help = format!("hold an owner, not a view, in it (a `move` closure, a value): the method call `{shown}` refuses it too, until views in structs (milestone V)");
                for d in &mut self.diags.list[at..] {
                    d.notes.push((None, note.clone()));
                    d.helps = vec![help.clone()];
                }
            }
        }
        self.implicit_targs = None;
        self.last_call = cid;
        ok
    }

    /// A place written through `[]` at `lo` (`writable_place`): the call
    /// made is `index_mut`, so the note of a type argument refused at its
    /// `index` call says so (fix OP, the review's M1).
    pub(super) fn index_note_written(&mut self, lo: u32) {
        let (Some(ix), Some(ixm)) = (self.g.traits.lang.index, self.g.traits.lang.index_mut) else { return };
        let name = |c: &Self, t: TraitId| crate::modules::shown_key(&crate::names::shown_msg(&c.g.funcs[c.g.traits.defs[t.0].methods[0].func].key)).into_owned();
        let (ixn, ixmn) = (format!("`{}`", name(self, ix)), format!("`{}`", name(self, ixm)));
        let old = format!("`[]` here is the call {ixn},");
        for d in self.diags.list.iter_mut().filter(|d| d.span.lo == lo && d.notes.iter().any(|(_, n)| n.starts_with(&old))) {
            for (_, n) in &mut d.notes {
                if n.starts_with(&old) {
                    *n = n.replacen(&old, &format!("`[]` here is the call {ixmn} (the place is written),"), 1);
                }
            }
            for h in &mut d.helps {
                *h = h.replace(&ixn, &ixmn);
            }
        }
    }

    /// `a op b` through the `ops` traits (plan §28.5.2), where `a` is
    /// checked and is a trait operand with some implementation of the
    /// operator's trait: the second operand checked with the candidates'
    /// `Rhs` as its hint, then the call; or the error (main's text with
    /// the help naming the trait). None when `a`'s type has no
    /// implementation at all (main's path, then, checks `r`).
    pub(super) fn trait_binary_first(&mut self, op: BinOp, a: hir::Expr, r: &ast::Expr, op_span: Span, span: Span) -> Result<hir::Expr, hir::Expr> {
        let Some(t) = self.op_trait(op, false) else { return Err(a) };
        if !trait_operand(&a.ty) || !self.has_trait(&a.ty, t, false) {
            return Err(a);
        }
        let hint = self.rhs_hint(t, &a.ty, r);
        let b = self.expr(r, hint.as_ref());
        if a.ty.contains_error() || b.ty.contains_error() {
            return Ok(err_expr(span));
        }
        let (at, bt) = (a.ty.clone(), b.ty.clone());
        match self.op_call(t, 0, at.clone(), vec![bt.clone()], vec![a, b], op.symbol(), op_span, span) {
            Some(x) => Ok(x),
            None => {
                self.op_error(op, &at, Some(&bt), span);
                Ok(err_expr(span))
            }
        }
    }

    /// `a op b` where `a` (checked) is one of klc's types and `b` (checked
    /// with main's hint) a trait operand (rule (c)'s `impl ops.Mul<Fixed>
    /// for i32`): the call if `a`'s type has the operator for `b`'s.
    pub(super) fn trait_binary_second(&mut self, op: BinOp, a: hir::Expr, b: hir::Expr, op_span: Span, span: Span) -> Result<hir::Expr, (hir::Expr, hir::Expr)> {
        let Some(t) = self.op_trait(op, false) else { return Err((a, b)) };
        if !trait_operand(&b.ty) || trait_operand(&a.ty) || a.ty.contains_error() {
            return Err((a, b));
        }
        let os = self.g.os_module().is_some();
        let inst = TraitInst { trait_: t, args: vec![b.ty.clone()], bindings: Vec::new() };
        if crate::gtraits::satisfies_inst(&a.ty, &inst, &self.g.defs(), os).is_err() {
            return Err((a, b));
        }
        let (at, bt) = (a.ty.clone(), b.ty.clone());
        match self.op_call(t, 0, at, vec![bt], vec![a, b], op.symbol(), op_span, span) {
            Some(x) => Ok(x),
            None => Ok(err_expr(span)),
        }
    }

    /// `lit op b` with an integer literal first and a trait operand second
    /// (`2 * f`, plan §28.5.2 step 1): the literal's type from the integer
    /// heads with an `impl` for `b`'s type. None when there are none (main's
    /// path).
    pub(super) fn trait_binary_literal_first(&mut self, op: BinOp, l: &ast::Expr, b: &hir::Expr) -> Option<Type> {
        let t = self.op_trait(op, false)?;
        if !trait_operand(&b.ty) {
            return None;
        }
        let _ = l;
        self.literal_lhs(t, &b.ty)
    }

    /// The error for an operator its operands' types don't have (plan
    /// §28.5.2 step 4): main's text, with the help naming the trait; for a
    /// type parameter, U's missing-bound error with its fix.
    pub(super) fn op_error(&mut self, op: BinOp, a: &Type, b: Option<&Type>, span: Span) {
        let k = op_index(op).unwrap_or(0);
        let tn = OP_NAMES[k];
        let shown = self.show(a).to_string();
        let msg = match b {
            Some(b) if b != a => format!("mismatched types for `{}`: {} and {}", op.symbol(), shown, self.show(b)),
            _ => format!("operator `{}` can't be applied to {shown}", op.symbol()),
        };
        let mut d = Diag::error(span, msg);
        // The program's own `ops.kl` hides klc's `ops` (milestone I, plan
        // §28.3.9; the tools review's T13): no trait it can't name.
        if self.ops_hidden() {
            if matches!(a, Type::Param(_) | Type::Struct(_) | Type::Enum(_) | Type::Tagged(_)) {
                d = d.help(self.ops_hidden_help(tn));
            }
            self.diags.push(d);
            return;
        }
        match a {
            Type::Param(p) => {
                let rhs = b.filter(|b| *b != a).map_or(String::new(), |b| format!("{}, ", self.show(b)));
                let bound = format!("ops.{tn}<{rhs}Output = {shown}>");
                let pd = &self.g.params[*p];
                if !matches!(pd.of, crate::types::ParamOf::Projection(_)) {
                    let at = Span { lo: pd.decl.hi, hi: pd.decl.hi };
                    let edit = if pd.written.is_empty() { format!(": {bound}") } else { format!(" + {bound}") };
                    d = d.help(format!("add the bound: `{}: {bound}` (with `use ops;`)", pd.name)).fix(format!("add the bound `{bound}`"), self.with_use_ops(at, edit, span));
                } else {
                    d = d.help(format!("add `where {}: {bound}` (with `use ops;`)", pd.name));
                }
            }
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) => {
                let base = shown.split('<').next().unwrap_or(&shown).to_string();
                let rhs = match b {
                    Some(b) if b != a => format!(" for {} on the right (`ops.{tn}<{}>`)", crate::names::a_code(&self.show(b).to_string()), self.show(b)),
                    _ => String::new(),
                };
                d = d.help(format!("to apply `{}` to {}, implement `ops.{tn}` for `{base}`{rhs}", op.symbol(), crate::names::a_code(&shown)));
            }
            _ => {}
        }
        self.diags.push(d);
    }

    /// The edit `(at, edit)`, and `use ops;` at the top of the file of `pos`
    /// if it doesn't use `ops` (the bound's fix: the verification's NIT 18).
    fn with_use_ops(&self, at: Span, edit: String, pos: Span) -> Vec<(Span, String)> {
        let m = self.g.mods.at(pos.lo);
        let mut out = Vec::new();
        if self.g.mods.used(m, "ops").is_none() {
            let base = self.g.mods.list[m].base;
            out.push((Span { lo: base, hi: base }, "use ops;\n".to_string()));
        }
        out.push((at, edit));
        out
    }

    /// Does a module of the program's own named `ops` hide klc's library
    /// `ops` (milestone I, plan §28.3.9, XD6's way)?
    pub(super) fn ops_hidden(&self) -> bool {
        (0..self.g.mods.list.len()).any(|m| crate::modules::local_shadow(&self.g.mods, m, "ops"))
    }

    /// The operator error's help where klc's `ops` is hidden (the tools
    /// review's T13): its trait can't be named in this program.
    fn ops_hidden_help(&self, tn: &str) -> String {
        // (Where the program's module has an item of the name, `ops.Add`
        // names it: said; the verification's NIT 18.)
        let own = if self.g.mods.items.contains_key(&format!("ops.{tn}")) { format!(" (`ops.{tn}` names the program's)") } else { String::new() };
        format!("the operator needs klc's `ops.{tn}`, which this program's own module `ops` hides{own}: rename the program's `ops.kl` to implement klc's")
    }

    /// `-a` or `!a` on a trait operand (plan §28.5.6): `Neg.neg(a)`,
    /// `Not.not(a)`; None when `a`'s type has no implementation (main's
    /// error, then).
    pub(super) fn trait_unary(&mut self, op: UnOp, v: hir::Expr, op_span: Span, span: Span) -> Result<hir::Expr, hir::Expr> {
        let l = &self.g.traits.lang;
        let Some(t) = (if op == UnOp::Neg { l.neg } else { l.not }) else { return Err(v) };
        if !trait_operand(&v.ty) || !self.has_trait(&v.ty, t, false) {
            return Err(v);
        }
        let vt = v.ty.clone();
        let sym = if op == UnOp::Neg { "-" } else { "!" };
        match self.op_call(t, 0, vt.clone(), Vec::new(), vec![v], sym, op_span, span) {
            Some(x) => Ok(x),
            None => {
                let what = if op == UnOp::Neg { "negate" } else { "apply `!` to" };
                self.diags.push(Diag::error(span, format!("cannot {what} a value of type {}", self.show(&vt))));
                Ok(err_expr(span))
            }
        }
    }

    /// `p op= v` through the `...Assign` traits (plan §28.5.4): when the
    /// place's type is a trait operand with some implementation (`v`
    /// checked with the candidates' `Rhs`), or one of klc's number types
    /// whose `...Assign` takes `v`'s trait operand type (rule (c), `v`
    /// checked with main's hint): `AddAssign.add_assign(&p, v)`, the place
    /// first. Otherwise main's code (with `v`, if checked here, given back
    /// as main's `compound_operand` makes it).
    pub(super) fn trait_compound(&mut self, op: BinOp, p: hir::Expr, pspan: Span, value: &ast::Expr, span: Span) -> Compound {
        let Some(t) = self.op_trait(op, true) else { return Compound::Main(p) };
        let pt = p.ty.clone();
        if pt.is_flexible() || pt.contains_error() {
            return Compound::Main(p);
        }
        let v = if trait_operand(&pt) {
            if !self.has_trait(&pt, t, false) {
                // A type with `ops.Add` but no `ops.AddAssign`: no fallback
                // to `p = p + v` (Rust's rule, plan §28.5.4, ID17).
                if let Some(a) = self.op_trait(op, false).filter(|&a| self.has_trait(&pt, a, false)) {
                    // (The value with `Add`'s candidates as its hint: the
                    // `Rhs` the help names, the verification's MINOR 7.)
                    let hint = self.rhs_hint(a, &pt, value);
                    let v = self.expr(value, hint.as_ref());
                    self.compound_without_assign(op, &pt, &v.ty, span);
                    return Compound::Trait(err_expr(span));
                }
                return Compound::Main(p);
            }
            let hint = self.rhs_hint(t, &pt, value);
            self.expr(value, hint.as_ref())
        } else {
            // A number or bool place of the kind main's `op=` takes: `v`
            // with main's hint; the trait path only for a trait operand.
            let main_ok = match op {
                BinOp::Shl | BinOp::Shr => pt.is_int(),
                BinOp::And | BinOp::Or | BinOp::Xor => pt.is_int() || pt == Type::Bool,
                _ => pt.is_int() || pt == Type::F64,
            };
            if !main_ok {
                return Compound::Main(p);
            }
            let shift = matches!(op, BinOp::Shl | BinOp::Shr);
            let v = if shift { self.expr(value, None) } else { self.expr(value, Some(&pt)) };
            let os = self.g.os_module().is_some();
            if !trait_operand(&v.ty) || crate::gtraits::satisfies_inst(&pt, &TraitInst { trait_: t, args: vec![v.ty.clone()], bindings: Vec::new() }, &self.g.defs(), os).is_err() {
                // Main's checks of the value, as `compound_operand` does.
                let v = if shift {
                    self.require_int(&v, value.span, "shift amount");
                    v
                } else {
                    self.fit(v, &pt, value.span, &Dest::Other)
                };
                return Compound::MainChecked(p, v);
            }
            v
        };
        if v.ty.contains_error() {
            return Compound::Trait(err_expr(span));
        }
        let os = self.g.os_module().is_some();
        if crate::gtraits::satisfies_inst(&pt, &TraitInst { trait_: t, args: vec![v.ty.clone()], bindings: Vec::new() }, &self.g.defs(), os).is_err() {
            let k = op_index(op).unwrap_or(0);
            self.diags.push(
                Diag::error(span, format!("`{}=` needs `{}: ops.{}Assign<{}>`", op.symbol(), self.show(&pt), OP_NAMES[k], self.show(&v.ty)))
                    .help(format!("implement `ops.{}Assign<{}>` for `{}`", OP_NAMES[k], self.show(&v.ty), self.show(&pt))),
            );
            return Compound::Trait(err_expr(span));
        }
        // The receiver: a writable view of the place (`var self`).
        let place = self.writable_place(p);
        let fid = self.g.traits.defs[t.0].methods[0].func;
        let want = self.subst_all(&self.g.funcs[fid].params[0].clone(), &self.g.funcs[fid].generics.clone(), &[pt.clone(), v.ty.clone()]);
        let shown = format!("ops.{}Assign.{}", OP_NAMES[op_index(op).unwrap_or(0)], self.g.traits.defs[t.0].methods[0].name);
        let (temp, recv) = self.receiver(place, pspan, ast::Recv::Mut, &want, &shown);
        let vt = v.ty.clone();
        // The operator's span (`+=`), for the editor (the tools review's T5).
        let sym = format!("{}=", op.symbol());
        let op_span = match self.g.text_of(Span { lo: pspan.hi, hi: value.span.lo }).and_then(|gap| gap.find(&sym)) {
            Some(i) => Span { lo: pspan.hi + i as u32, hi: pspan.hi + (i + sym.len()) as u32 },
            None => Span { lo: pspan.hi, hi: value.span.lo },
        };
        let Some(call) = self.op_call(t, 0, pt, vec![vt], vec![recv, v], &sym, op_span, span) else { return Compound::Trait(err_expr(span)) };
        Compound::Trait(match temp {
            Some((id, init)) => {
                let blk = hir::Block { stmts: vec![hir::Stmt::Let(id, init)], tail: Some(Box::new(call)), ty: Type::Unit, end: Default::default(), drops: Vec::new() };
                hir::Expr { kind: H::Block(blk), ty: Type::Unit, span }
            }
            None => call,
        })
    }

    /// `+=` on a type with `ops.Add` but no `ops.AddAssign` (plan §28.5.4):
    /// the error, with the `impl` written for a `Copy` type whose `Add`
    /// gives `Self`.
    fn compound_without_assign(&mut self, op: BinOp, pt: &Type, rhs: &Type, span: Span) {
        let k = op_index(op).unwrap_or(0);
        let shown = self.show(pt).to_string();
        let (tn, m) = (OP_NAMES[k], ["add", "sub", "mul", "div", "rem", "bitand", "bitor", "bitxor", "shl", "shr"][k]);
        // The trait with its `Rhs` where it isn't `Self` (`AddAssign<i64>`).
        let rhs_shown = self.show(rhs).to_string();
        let same = rhs == pt || rhs.contains_error();
        let assign = if same { format!("ops.{tn}Assign") } else { format!("ops.{tn}Assign<{rhs_shown}>") };
        let rhs_ty = if same { pt.clone() } else { rhs.clone() };
        let mut d = Diag::error(span, format!("`{}=` needs `{shown}: {assign}`", op.symbol())).note(None, format!("`{shown}` has `ops.{tn}`, but `a {}= b` is `ops.{tn}Assign`'s method, never `a = a {} b` (Rust's rule)", op.symbol(), op.symbol()));
        let copy = crate::check::ops::copies(pt, &self.g.defs()).is_ok();
        let out_self = self.op_trait(op, false).and_then(|t| crate::gtraits::project(pt, &TraitInst { trait_: t, args: vec![rhs_ty.clone()], bindings: Vec::new() }, 0, self.g.defs())).is_some_and(|o| o == *pt);
        // An instance of a generic type (`V2<i64>`): the `impl` is for the
        // type's template, with the bounds its body needs; no fix writes it.
        let d_ = self.g.defs();
        let instance = match pt {
            Type::Struct(id) => d_.structs.get(*id).is_some_and(|x| x.inst.is_some()),
            Type::Enum(id) | Type::Tagged(id) => d_.enums.get(*id).is_some_and(|x| x.inst.is_some()),
            _ => false,
        };
        if instance {
            let base = shown.split('<').next().unwrap_or(&shown).to_string();
            d = d.help(format!("implement `{assign}` for `{base}` (`impl<...> {assign} for {base}<...>`, for every instance, with the bounds its method needs), or write `p = p {} v`", op.symbol()));
        } else if copy && out_self {
            let generics = if same { String::new() } else { format!("<{rhs_shown}>") };
            let text = format!("impl ops.{tn}Assign{generics} for {shown} {{\n    fn {m}_assign(var self, rhs: {}) {{\n        *self = *self {} rhs;\n    }}\n}}\n", if same { shown.clone() } else { rhs_shown.clone() }, op.symbol());
            // After the type's `impl ops.Add` (of that `Rhs`).
            let at = self
                .g
                .traits
                .impls
                .iter()
                .find(|im| Some(im.trait_) == self.op_trait(op, false) && im.ty == *pt && im.trait_args.first().is_none_or(|a| *a == rhs_ty))
                .map(|im| Span { lo: im.span.hi, hi: im.span.hi });
            d = d.help(format!("implement it: `impl {assign} for {shown}`"));
            if let Some(at) = at {
                d = d.fix(format!("implement `{assign}` for `{shown}`"), vec![(at, format!("\n\n{}", text.trim_end()))]);
            }
        } else {
            d = d.help(format!("implement `{assign}` for `{shown}`, or write `p = p {} v`", op.symbol()));
        }
        self.diags.push(d);
    }

    /// `a[i]` where `a` (checked, auto-dereferenced) is a trait operand
    /// with an `ops.Index` (plan §28.5.5): `*Index.index(&a, i)`, a place
    /// read through the view the call returns. None: main's error.
    pub(super) fn trait_index(&mut self, b: hir::Expr, bspan: Span, idx: &ast::Expr, span: Span) -> Result<hir::Expr, hir::Expr> {
        let Some(t) = self.g.traits.lang.index else { return Err(b) };
        if !trait_operand(&b.ty) || !self.has_trait(&b.ty, t, false) {
            return Err(b);
        }
        let hint = self.rhs_hint(t, &b.ty, idx);
        let i = self.expr(idx, hint.as_ref());
        if i.ty.contains_error() || b.ty.contains_error() {
            return Ok(err_expr(span));
        }
        let bt = b.ty.clone();
        let it = i.ty.clone();
        let os = self.g.os_module().is_some();
        if crate::gtraits::satisfies_inst(&bt, &TraitInst { trait_: t, args: vec![it.clone()], bindings: Vec::new() }, &self.g.defs(), os).is_err() {
            self.diags.push(
                Diag::error(span, format!("{} can't be indexed by {}", crate::names::a_code(&self.show(&bt).to_string()), crate::names::a_code(&self.show(&it).to_string())))
                    .help(format!("implement `ops.Index<{}>` for it", self.show(&it))),
            );
            return Ok(err_expr(span));
        }
        let fid = self.g.traits.defs[t.0].methods[0].func;
        let want = self.subst_all(&self.g.funcs[fid].params[0].clone(), &self.g.funcs[fid].generics.clone(), &[bt.clone(), it.clone()]);
        let (temp, recv) = self.receiver(b, bspan, ast::Recv::Ref, &want, "ops.Index.index");
        let Some(call) = self.op_call(t, 0, bt, vec![it], vec![recv, i], "[]", span, span) else { return Ok(err_expr(span)) };
        self.g.index_calls.borrow_mut().push((span.lo, span.hi));
        let call = match temp {
            Some((id, init)) => {
                let ty = call.ty.clone();
                let blk = hir::Block { stmts: vec![hir::Stmt::Let(id, init)], tail: Some(Box::new(call)), ty: ty.clone(), end: Default::default(), drops: Vec::new() };
                hir::Expr { kind: H::Block(blk), ty, span }
            }
            None => call,
        };
        let Type::Ptr(out, _) = &call.ty else { return Ok(err_expr(span)) };
        let out = (**out).clone();
        Ok(hir::Expr { kind: H::Deref(Box::new(call)), ty: out, span })
    }

    /// A place about to be written (plan §28.5.5, ID49): an `ops.Index`
    /// call it is rooted at, through fields, elements and further indexes,
    /// becomes `ops.IndexMut`'s `index_mut` of a writable view of its base
    /// (rustc's mutable place context). Reported when the type has no
    /// `IndexMut` or the base can't be written.
    pub(super) fn writable_place(&mut self, mut p: hir::Expr) -> hir::Expr {
        if p.ty.contains_error() {
            self.index_note_written(p.span.lo);
        }
        let (Some(ix), Some(ixm)) = (self.g.traits.lang.index, self.g.traits.lang.index_mut) else { return p };
        let ix_fn = self.g.traits.defs[ix.0].methods[0].func;
        let ixm_fn = self.g.traits.defs[ixm.0].methods[0].func;
        fn is_ix(x: &hir::Expr, ix_fn: usize) -> u8 {
            match &x.kind {
                H::Call(f, _, _, _) if *f == ix_fn => 1,
                H::Block(b) if b.tail.as_ref().is_some_and(|t| matches!(&t.kind, H::Call(f, _, _, _) if *f == ix_fn)) => 2,
                _ => 0,
            }
        }
        fn find(e: &mut hir::Expr, ix_fn: usize) -> Option<&mut hir::Expr> {
            let k = match &e.kind {
                H::Deref(x) => is_ix(x, ix_fn),
                _ => 0,
            };
            match (&mut e.kind, k) {
                (H::Deref(x), 1) => Some(&mut **x),
                (H::Deref(x), 2) => match &mut x.kind {
                    H::Block(b) => b.tail.as_deref_mut(),
                    _ => None,
                },
                (H::Field(x, _) | H::Index(x, _), _) => find(x, ix_fn),
                // Through an owner in the element (`vn[0].bx.v = 3`: the
                // second verification's MINOR 3): as writable as it.
                (H::Deref(x), 0) if matches!(x.ty, Type::Ptr(_, View::Own)) => find(x, ix_fn),
                _ => None,
            }
        }
        let os = self.g.os_module().is_some();
        let Some(call) = find(&mut p, ix_fn) else { return p };
        let H::Call(f, targs, args, _) = &mut call.kind else { return p };
        let (st, it) = (targs[0].clone(), targs[1].clone());
        let span = call.span;
        if crate::gtraits::satisfies_inst(&st, &TraitInst { trait_: ixm, args: vec![it.clone()], bindings: Vec::new() }, &self.g.defs(), os).is_err() {
            // An `impl ops.IndexMut` for the type that was refused (its
            // `Index` missing): reported there (the core review's NIT 3).
            let d = self.g.defs();
            if self.diags.has_errors() && crate::types::head_of(&st, &d).is_some_and(|h| !crate::gtraits::impls_of(ixm, h, &d).is_empty()) {
                return err_expr(p.span);
            }
            let shown = self.show(&st).to_string();
            self.diags.push(Diag::error(span, format!("{} can't be written through `[]`: it implements `ops.Index`, not `ops.IndexMut`", crate::names::a_code(&shown))).help(format!("implement `ops.IndexMut<{}>` for it", self.show(&it))));
            // (Not reported again as a read-only place.)
            return err_expr(p.span);
        }
        // The receiver: `&base`, writable.
        let recv = args[0].clone();
        let new_recv = match &recv.kind {
            H::AddrOf(base) => {
                // A base itself reached through a user index (`g[i][j] =
                // v`): written too, so `index_mut` there as well (rustc's
                // mutable place context, the core review's MINOR 1).
                let mut base = (**base).clone();
                if find(&mut base, ix_fn).is_some() {
                    base = self.writable_place(base);
                    if base.ty.contains_error() {
                        return err_expr(p.span);
                    }
                }
                let writable = || hir::Expr { kind: H::AddrOf(Box::new(base.clone())), ty: Type::Ptr(Box::new(st.clone()), View::Mut), span: recv.span };
                match self.place_access(&base) {
                    Access::Write | Access::Temp => Some(writable()),
                    Access::Read(ro) => {
                        self.report_read_only(&ro, &base, span, "write through `[]` into");
                        None
                    }
                }
            }
            _ if matches!(recv.ty, Type::Ptr(_, View::Mut)) => Some(recv.clone()),
            _ => {
                self.diags.push(Diag::error(span, "this can't be written through `[]`: what it indexes is read-only here"));
                None
            }
        };
        // (Reported: not again as a read-only place.)
        let Some(new_recv) = new_recv else { return err_expr(p.span) };
        // The editor's `g[i]` names `index_mut` now (the tools review's T4).
        crate::ide::reuse(span, crate::ide::Def::Func(self.resolved_fn_args(ixm, 0, &st, std::slice::from_ref(&it))));
        *f = ixm_fn;
        args[0] = new_recv;
        if let Type::Ptr(_, v) = &mut call.ty {
            *v = View::Mut;
        }
        let _ = (st, it);
        p
    }

    /// `&place` where the place is reached through a user index: the
    /// writable view, through `index_mut` (milestone I: `take(&g[i])`,
    /// `swap(&g[i], &g[j])`). Anything else as it is.
    pub(super) fn writable_addr(&mut self, p: hir::Expr) -> hir::Expr {
        let H::AddrOf(x) = &p.kind else { return p };
        if x.ty.contains_error() {
            self.index_note_written(x.span.lo);
        }
        let Some(ix) = self.g.traits.lang.index else { return p };
        let ix_fn = self.g.traits.defs[ix.0].methods[0].func;
        let mut via_index = false;
        crate::own::walk_expr(x, &mut |e| {
            if matches!(&e.kind, H::Call(f, _, _, _) if *f == ix_fn) {
                via_index = true;
            }
        }, &mut |_| {});
        if !via_index {
            return p;
        }
        let H::AddrOf(x) = p.kind else { unreachable!() };
        let x = self.writable_place(*x);
        let t = x.ty.clone();
        hir::Expr { kind: H::AddrOf(Box::new(x)), ty: Type::Ptr(Box::new(t), View::Mut), span: p.span }
    }

    /// The help naming the `ops` trait for an operator main's code refuses
    /// on a struct, enum or type parameter of the program (milestone I,
    /// plan §28.5.2 step 4), added to main's error `d`.
    pub(super) fn op_help(&self, d: Diag, trait_name: &str, sym: &str, t: &Type) -> Diag {
        if self.g.traits.lang.neg.is_none() {
            return d;
        }
        let shown = self.show(t).to_string();
        if self.ops_hidden() {
            return match t {
                Type::Param(_) | Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) => d.help(self.ops_hidden_help(trait_name)),
                _ => d,
            };
        }
        match t {
            Type::Param(p) if !matches!(self.g.params[*p].of, crate::types::ParamOf::Projection(_)) => {
                let pd = &self.g.params[*p];
                let bound = if trait_name == "Not" || trait_name == "Neg" { format!("ops.{trait_name}<Output = {shown}>") } else { format!("ops.{trait_name}<Output = {shown}>") };
                let at = Span { lo: pd.decl.hi, hi: pd.decl.hi };
                let edit = if pd.written.is_empty() { format!(": {bound}") } else { format!(" + {bound}") };
                d.help(format!("add the bound: `{}: {bound}` (with `use ops;`)", pd.name)).fix(format!("add the bound `{bound}`"), self.with_use_ops(at, edit, pd.decl))
            }
            Type::Struct(_) | Type::Enum(_) | Type::Tagged(_) if !crate::types::is_tuple(t, &self.g.defs()) && crate::types::range_of(t, &self.g.defs()).is_none() && self.builtin_receiver(t).is_none() => {
                let base = shown.split('<').next().unwrap_or(&shown).to_string();
                d.help(format!("to apply `{sym}` to {}, implement `ops.{trait_name}` for `{base}`", crate::names::a_code(&shown)))
            }
            _ => d,
        }
    }
}
