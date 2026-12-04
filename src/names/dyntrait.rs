//! Trait objects' types (milestone Y, plan §36.3, §36.5): resolving `dyn
//! Trait` behind `box`, `*` and `*const` into a dyn type, the object-safety
//! rules at each dyn type (§36.5.1), the cycle through supertraits'
//! arguments (§36.9, YD37), and which methods have slots (§36.5.2).

use super::*;
use crate::types::{Dispatch, DynTrait, TraitId, TraitInst};

impl Globals {
    /// The dyn type `dyn B` names (written at `span`, behind a pointer),
    /// or None after an error (reported).
    pub fn resolve_dyn(&self, b: &ast::BoundRef, span: Span, sc: Scope, diags: &mut Diags) -> Option<DynTrait> {
        let tid = self.trait_ref(&b.name, "trait", diags)?;
        let tname = self.trait_name(tid);
        let td = &self.traits.defs[tid.0];
        // `dyn Fn(A) -> R` before klc's traits are known by identity (a
        // struct's field, resolved before them): J's sugar resolved here.
        if b.paren.is_some() && self.traits.lang.fn_once.is_none() {
            let lang = super::traits::lang_traits(self);
            if lang.fn_kind(tid).is_some() {
                return self.early_fn_dyn(tid, b, span, sc, &lang, diags);
            }
        }
        // Rule 3 (Rust's E0393): a parameter whose default names `Self`,
        // left out.
        if b.paren.is_none() && b.args.len() < td.params.len() {
            for k in b.args.len()..td.params.len() {
                if let Some(Some(def)) = td.defaults.get(k)
                    && names_self(def, td.self_param, &self.defs())
                {
                    let pn = &self.params[td.params[k]].name;
                    diags.push(
                        Diag::error(b.span, format!("`{tname}` can't be a `dyn` type here: write the argument `{pn}`: its default is `Self`, which a `dyn` type can't name"))
                            .help(format!("write it: `dyn {tname}<TYPE>`")),
                    );
                    return None;
                }
            }
        }
        // Before the traits' headers are known (a struct's field), a
        // binding of a supertrait's associated type is found through W's
        // supertraits (a supertrait without arguments).
        let b = &*b;
        let (inst, extra) = if !self.headers_ready && b.paren.is_none() && b.bindings.iter().any(|(n, _)| !td.assoc.iter().any(|a| a.name == n.name)) {
            let own: Vec<(ast::Ident, ast::TypeExpr)> = b.bindings.iter().filter(|(n, _)| td.assoc.iter().any(|a| a.name == n.name)).cloned().collect();
            let rest: Vec<(ast::Ident, ast::TypeExpr)> = b.bindings.iter().filter(|(n, _)| !td.assoc.iter().any(|a| a.name == n.name)).cloned().collect();
            let mine = ast::BoundRef { bindings: own, ..b.clone() };
            let (inst, mut extra) = self.resolve_bound(&mine, &Type::Error, sc, diags)?;
            for (n, te) in rest {
                let Some(s) = crate::dynobj::all_traits(tid, &self.defs()).into_iter().find(|s| self.traits.defs.get(s.0).is_some_and(|x| x.assoc.iter().any(|a| a.name == n.name) && x.params.is_empty())) else {
                    diags.push(Diag::error(n.span, format!("`{tname}` has no associated type `{}`", n.name)));
                    return None;
                };
                let a = self.traits.defs[s.0].assoc.iter().position(|x| x.name == n.name).unwrap();
                let t = self.resolve_in(&te, Scope { behind_ptr: false, ..sc }, diags);
                if t.contains_error() || !self.type_arg_ok(&t, te.span, diags) {
                    return None;
                }
                match extra.iter_mut().find(|x| x.trait_ == s) {
                    Some(x) => x.bindings.push((a, t)),
                    None => extra.push(TraitInst { trait_: s, args: Vec::new(), bindings: vec![(a, t)] }),
                }
            }
            (inst, extra)
        } else {
            self.resolve_bound(b, &Type::Error, sc, diags)?
        };
        let mut supers = extra;
        for s in &mut supers {
            s.bindings.sort_by_key(|x| x.0);
        }
        supers.sort_by(|x, y| (x.trait_, format!("{:?}", x.args)).cmp(&(y.trait_, format!("{:?}", y.args))));
        let dt = DynTrait { inst, supers };
        if self.headers_ready {
            if !self.check_dyn(&dt, span, diags) {
                return None;
            }
        } else {
            self.dyn_pending.borrow_mut().push((dt.clone(), span));
        }
        Some(dt)
    }

    /// `dyn Fn(A, B) -> R` written before klc's traits are known by
    /// identity: J's `resolve_fn_bound`, with them looked up.
    fn early_fn_dyn(&self, tid: TraitId, b: &ast::BoundRef, span: Span, sc: Scope, lang: &crate::types::LangTraits, diags: &mut Diags) -> Option<DynTrait> {
        let sci = Scope { behind_ptr: false, ..sc };
        let a = b.args.first()?;
        let elems: Vec<&ast::TypeExpr> = match &a.kind {
            ast::TypeExprKind::Tuple(ts) => ts.iter().collect(),
            ast::TypeExprKind::Unit => Vec::new(),
            _ => vec![a],
        };
        let mut ps = Vec::new();
        for te in elems {
            let t = self.resolve_in(te, sci, diags);
            if t.contains_error() {
                return None;
            }
            if matches!(t, Type::Unit | Type::Never) {
                diags.error(te.span, format!("a closure's parameter can't be of type {}", self.show(&t)));
                return None;
            }
            ps.push(t);
        }
        let args = crate::types::fn_args_type(&ps, &self.defs());
        let (_, rte) = b.bindings.first()?;
        let r = self.resolve_in(rte, sci, diags);
        if r.contains_error() {
            return None;
        }
        if r == Type::Never || crate::types::view_like(&r, &self.defs()) {
            diags.error(rte.span, format!("a closure's result can't be {}", self.show(&r)));
            return None;
        }
        crate::ide::use_(b.name.span, crate::ide::Def::Trait(tid));
        let once = lang.fn_once?;
        let out = TraitInst { trait_: once, args: vec![args.clone()], bindings: vec![(0, r)] };
        let dt = if tid == once { DynTrait { inst: out, supers: Vec::new() } } else { DynTrait { inst: TraitInst { trait_: tid, args: vec![args], bindings: Vec::new() }, supers: vec![out] } };
        self.dyn_pending.borrow_mut().push((dt.clone(), span));
        Some(dt)
    }

    /// The object-safety rules at a dyn type (§36.5.1, §36.5.5): false
    /// after an error (reported).
    pub fn check_dyn(&self, dt: &DynTrait, span: Span, diags: &mut Diags) -> bool {
        let d = self.defs();
        let t = dt.inst.trait_;
        let tname = self.trait_name(t);
        if let Some((why, at)) = crate::dynobj::trait_refusal(t, &d) {
            let mut x = Diag::error(span, format!("`{tname}` can't be a `dyn` type: {why}"));
            if let Some(at) = at {
                x = x.note(Some(at), "declared here");
            }
            diags.push(x);
            return false;
        }
        let missing = crate::dynobj::unbound(dt, &d);
        if let Some((st, name)) = missing.first() {
            let whose = if *st == t { String::new() } else { format!("{}'s ", self.trait_name(*st)) };
            let all: Vec<String> = missing.iter().map(|(_, n)| format!("{n} = T")).collect();
            diags.push(
                Diag::error(span, format!("`{tname}` needs {whose}`{name}` here: `dyn {tname}<{}>`", all.join(", ")))
                    .note(None, "a trait object's methods must have the same signature for every type behind it, so it says what each associated type is"),
            );
            return false;
        }
        true
    }
}

/// Does type `t` name the parameter `p` (a trait's `Self`)?
fn names_self(t: &Type, p: crate::types::ParamId, d: &crate::types::Defs) -> bool {
    let mut ps = Vec::new();
    crate::types::params_in(t, d, &mut ps);
    ps.contains(&p)
}

/// The dyn types of every type `t` holds (at any depth).
fn dyn_traits_in(t: &Type, d: &crate::types::Defs, out: &mut Vec<TraitId>) {
    match t {
        Type::DynPtr(dt, _) | Type::Erased(dt) => {
            if !out.contains(&dt.inst.trait_) {
                out.push(dt.inst.trait_);
            }
            for x in dt.types() {
                dyn_traits_in(x, d, out);
            }
        }
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => dyn_traits_in(e, d, out),
        Type::Fn(ps, r) => {
            ps.iter().for_each(|p| dyn_traits_in(p, d, out));
            dyn_traits_in(r, d, out);
        }
        Type::Struct(id) if d.structs.get(*id).is_some_and(|s| s.tuple) => d.structs[*id].fields.iter().for_each(|(_, f)| dyn_traits_in(f, d, out)),
        _ => {
            if let Some((_, _, args)) = crate::types::generic_parts(t, d) {
                args.iter().for_each(|a| dyn_traits_in(a, d, out));
            } else if let Type::Tagged(id) = t
                && let Some((_, args)) = &d.enums[*id].generic
            {
                args.iter().for_each(|a| dyn_traits_in(a, d, out));
            }
        }
    }
}

/// After the traits' headers are resolved (milestone Y): the cycle through
/// supertraits' arguments (YD37), then the object-safety rules at the dyn
/// types written before.
pub(super) fn dyn_later(g: &mut Globals, diags: &mut Diags) {
    let d = g.defs();
    let n = g.traits.defs.len();
    // Edges: a trait's header names `dyn B` (needs B's table), and its
    // supertraits (whose headers its table reads).
    let mut dyn_edges: Vec<Vec<TraitId>> = vec![Vec::new(); n];
    for (a, td) in g.traits.defs.iter().enumerate() {
        let mut out = Vec::new();
        for s in &td.super_insts {
            for x in s.args.iter().chain(s.bindings.iter().map(|(_, t)| t)) {
                dyn_traits_in(x, &d, &mut out);
            }
        }
        dyn_edges[a] = out;
    }
    let mut cyclic: Vec<TraitId> = Vec::new();
    for a in 0..n {
        if dyn_edges[a].is_empty() {
            continue;
        }
        // Is `a` reached again from one of its dyn edges?
        for &b in &dyn_edges[a] {
            let mut stack = vec![b];
            let mut seen: Vec<TraitId> = Vec::new();
            let mut found = false;
            while let Some(x) = stack.pop() {
                if x.0 == a {
                    found = true;
                    break;
                }
                if seen.contains(&x) {
                    continue;
                }
                seen.push(x);
                stack.extend(crate::dynobj::all_traits(x, &d));
                if let Some(e) = dyn_edges.get(x.0) {
                    stack.extend(e.iter().copied());
                }
            }
            if found {
                let an = g.trait_name(TraitId(a));
                let bn = g.trait_name(b);
                let msg = if b.0 == a {
                    format!("`{an}` names its own trait object in its supertraits' arguments: its object-safety table needs its supertraits, which need the table (a cycle)")
                } else {
                    format!("`{an}` needs `{bn}`'s object-safety table, which needs `{an}`'s: a cycle through their supertraits' arguments")
                };
                diags.push(Diag::error(g.traits.defs[a].span, msg).note(None, "a trait object of a trait is checked against the trait's supertraits, so they can't name it (Rust's E0391)"));
                cyclic.push(TraitId(a));
                break;
            }
        }
    }
    g.headers_ready = true;
    let pending = std::mem::take(&mut *g.dyn_pending.borrow_mut());
    for (dt, span) in pending {
        if cyclic.contains(&dt.inst.trait_) {
            continue;
        }
        g.check_dyn(&dt, span, diags);
    }
}

/// Which methods of each trait a trait object can call (§36.5.2), once
/// the signatures are resolved.
pub(super) fn dispatch(g: &mut Globals) {
    let d = g.defs();
    let mut all: Vec<(usize, usize, Dispatch)> = Vec::new();
    for (t, td) in g.traits.defs.iter().enumerate() {
        for (mi, m) in td.methods.iter().enumerate() {
            let sig = &g.funcs[m.func];
            let me = td.self_param;
            let k = match sig.recv {
                None => Dispatch::NoRecv,
                Some(_) if sig.generics.len() > sig.impl_generics => Dispatch::Generic,
                Some(_) if !sig.local_bounds.is_empty() || !sig.local_assumptions.is_empty() || !sig.wheres.is_empty() => Dispatch::Where,
                Some(_) if sig.params.iter().skip(1).chain(std::iter::once(&sig.ret)).any(|p| names_self(p, me, &d)) => Dispatch::SelfIn,
                Some(ast::Recv::Ref) => Dispatch::Ref,
                Some(ast::Recv::Mut) => Dispatch::Mut,
                Some(ast::Recv::Value) => Dispatch::Value,
            };
            all.push((t, mi, k));
        }
    }
    for (t, mi, k) in all {
        g.traits.defs[t].methods[mi].dispatch = k;
    }
}
