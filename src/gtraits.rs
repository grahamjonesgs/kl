//! Generic traits at the level of types (milestone I, plan §28.3): which
//! implementation a (type, trait instance) has (`satisfies_inst`), what a
//! projection normalizes to (`project`), the built-in implementations of
//! I's traits (operators and conversions, by rule, §28.4–§28.6), and the
//! unification behind overlap and `impl` selection (§28.3.4, §28.3.6).
//!
//! One function each, shared by names.rs, the checker and mono.rs, so the
//! answer for a (type, trait, arguments) is the same everywhere
//! (invariants 3 and 5).

use crate::check::ops::{self, Why};
use crate::types::{head_of, has_param, subst, Defs, Head, IntTy, ParamId, TraitId, TraitInst, Type};

/// How deep normalization may go (U's backstop's number, plan §28.3.3).
pub const MAX_DEPTH: usize = 32;

/// The `impl`s of trait `t` for head `h`: W's table for a trait without
/// parameters, I's list for a generic one.
pub fn impls_of(t: TraitId, h: Head, d: &Defs) -> Vec<usize> {
    if let Some(v) = d.traits.multi.get(&(t, h)) {
        return v.clone();
    }
    d.traits.table.get(&(t, h)).map(|&i| vec![i]).unwrap_or_default()
}

/// The substitution of `impl` `i`'s parameters that makes it an `impl` for
/// type `t` (D13: `Self` is the head applied to the parameters, in order).
pub fn impl_map(i: usize, t: &Type, d: &Defs) -> Vec<(ParamId, Type)> {
    let im = &d.traits.impls[i];
    let args = crate::names::head_args(t, d);
    im.params.iter().copied().zip(args).collect()
}

/// The `impl` of `t`'s head whose trait arguments, with `t`'s arguments
/// for its parameters, are exactly `inst`'s (parameters are rigid, plan
/// §28.3.1): its index and the substitution.
pub fn impl_for_inst(t: &Type, inst: &TraitInst, d: &Defs) -> Option<(usize, Vec<(ParamId, Type)>)> {
    let h = head_of(t, d)?;
    for i in impls_of(inst.trait_, h, d) {
        let im = &d.traits.impls[i];
        if im.trait_ != inst.trait_ {
            continue;
        }
        let map = impl_map(i, t, d);
        let args: Vec<Type> = im.trait_args.iter().map(|a| subst(a, &map, *d)).collect();
        if args == inst.args || (args.is_empty() && inst.args.is_empty()) {
            return Some((i, map));
        }
    }
    None
}

/// The trait (of `inst`'s trait and its supertraits, through the
/// supertraits' arguments) that declares the associated type named `name`,
/// as an instance for `inst`'s `Self`, and the type's index there.
pub fn assoc_named(inst: &TraitInst, name: &str, self_ty: &Type, d: &Defs) -> Option<(TraitInst, usize)> {
    let mut todo = vec![inst.clone()];
    let mut seen: Vec<TraitInst> = Vec::new();
    while let Some(x) = todo.pop() {
        if seen.contains(&x) {
            continue;
        }
        seen.push(x.clone());
        let Some(td) = d.traits.defs.get(x.trait_.0) else { continue };
        if let Some(a) = td.assoc.iter().position(|a| a.name == name) {
            return Some((x, a));
        }
        let map = trait_map(&x, self_ty, d);
        for s in &td.super_insts {
            todo.push(s.subst(&map, *d));
        }
    }
    None
}

/// The substitution of trait `inst.trait_`'s `Self` and parameters by
/// `self_ty` and `inst`'s arguments.
pub fn trait_map(inst: &TraitInst, self_ty: &Type, d: &Defs) -> Vec<(ParamId, Type)> {
    let Some(td) = d.traits.defs.get(inst.trait_.0) else { return Vec::new() };
    let mut map = vec![(td.self_param, self_ty.clone())];
    map.extend(td.params.iter().copied().zip(inst.args.iter().cloned()));
    map
}

/// The binding instance `inst` gives the associated type `a`, if any.
pub fn binding(inst: &TraitInst, a: usize) -> Option<&Type> {
    inst.bindings.iter().find(|(i, _)| *i == a).map(|(_, t)| t)
}

/// The projection parameter for (`owner`, `inst`, `a`), if one was made.
pub fn proj_param(owner: &Type, inst: &TraitInst, a: usize, d: &Defs) -> Option<ParamId> {
    let bare = TraitInst { bindings: Vec::new(), ..inst.clone() };
    let mut ix = d.traits.proj_index.0.lock().unwrap_or_else(|e| e.into_inner());
    // The parameters made since it was last looked at (they are only
    // appended; the first made for a key wins, as a scan would find it).
    if ix.0 > d.params.len() {
        *ix = Default::default();
    }
    for p in ix.0..d.params.len() {
        if let Some((o, i, x)) = &d.params[p].proj {
            ix.1.entry((o.clone(), i.clone(), *x)).or_insert(p);
        }
    }
    ix.0 = d.params.len();
    ix.1.get(&(owner.clone(), bare, a)).copied()
}

/// `project(type, instance, name)` (plan §28.3.3): the associated type `a`
/// of trait instance `inst` for `ty`, normalized. A type parameter (or
/// projection parameter): its bound's binding, else its projection
/// parameter; a type with a head: its `impl`'s value, substituted; a
/// built-in implementation's by rule. None when nothing gives one.
pub fn project(ty: &Type, inst: &TraitInst, a: usize, d: Defs) -> Option<Type> {
    project_depth(ty, inst, a, &d, 0)
}

fn project_depth(ty: &Type, inst: &TraitInst, a: usize, d: &Defs, depth: usize) -> Option<Type> {
    if depth > MAX_DEPTH || ty.is_flexible() {
        return Some(Type::Error);
    }
    // The type behind a trait object (milestone Y, plan §36.6.1): its dyn
    // type's binding, else unknown (conservative).
    if let Type::Erased(dt) = ty {
        return Some(crate::dynobj::binding(dt, inst, a, d).unwrap_or(Type::Error));
    }
    if let Type::Param(p) = ty {
        let pd = d.params.get(*p)?;
        for bi in &pd.insts {
            if bi.same_trait(inst)
                && let Some(b) = binding(bi, a)
            {
                return Some(b.clone());
            }
        }
        // `TryInto<U>`'s `Error` by rule, from `U: TryFrom<T>` (the core
        // review's MINOR 3).
        return proj_param(ty, inst, a, d).map(Type::Param).or_else(|| builtin_assoc(ty, inst, a, d));
    }
    if let Some((i, map)) = impl_for_inst(ty, inst, d) {
        let v = d.traits.impls[i].assoc.get(a)?.clone();
        return Some(subst(&v, &map, *d));
    }
    // A `where` assumption's projection (`<i32 as ops.Mul<T>>.Output`).
    if let Some(q) = proj_param(ty, inst, a, d) {
        return Some(Type::Param(q));
    }
    builtin_assoc(ty, inst, a, d)
}

/// The associated type of a built-in implementation, by rule (plan
/// §28.4–§28.6): an operator's `Output` is `Self`; `TryFrom`'s `Error` is
/// `num.TryFromIntError`; `TryInto<T>`'s is `T`'s `TryFrom<Self>.Error`.
fn builtin_assoc(ty: &Type, inst: &TraitInst, a: usize, d: &Defs) -> Option<Type> {
    let l = &d.traits.lang;
    let t = inst.trait_;
    if builtin_holds(ty, inst, d) {
        if l.binary.contains(&Some(t)) || l.neg == Some(t) || l.not == Some(t) {
            return Some(ty.clone());
        }
        if l.try_from == Some(t) {
            return l.try_from_int_error.map(Type::Struct);
        }
        // A range's `Item` is its ends' type (milestone I-b); a trait
        // object's, its binding (milestone Y).
        if l.iterator == Some(t) {
            if let Type::DynPtr(dt, _) = ty {
                return crate::dynobj::binding(dt, inst, a, d);
            }
            return crate::types::range_of(ty, d).map(|(_, i)| Type::Int(i));
        }
        // A closure's or function value's `Output` (milestone J).
        if l.fn_kind(t).is_some() {
            return fn_output(ty, inst.args.first()?, d, 0);
        }
    }
    if l.try_into == Some(t) && a == 0 {
        let target = inst.args.first()?;
        let tf = TraitInst { trait_: l.try_from?, args: vec![ty.clone()], bindings: Vec::new() };
        return project_depth(target, &tf, 0, d, 1);
    }
    None
}

/// Does `ty` have trait instance `inst` (plan §28.3.1's `satisfies`): a
/// type parameter by its bounds; a type holding a parameter by the
/// item's `where` assumptions, then as any; a type with a head by its
/// `impl` (whose bounds its arguments must meet), or by a built-in
/// implementation; then each binding against the type's projection.
pub fn satisfies_inst(ty: &Type, inst: &TraitInst, d: &Defs, os: bool) -> Result<(), Why> {
    let Some(td) = d.traits.defs.get(inst.trait_.0) else { return Err(Why::NoImpl) };
    if ty.is_flexible() || ty.contains_error() || inst.args.iter().any(|a| a.contains_error()) {
        return Ok(());
    }
    if !td.generic() && !d.traits.lang.is_lang(inst.trait_) {
        ops::satisfies(ty, inst.trait_, d, os)?;
    } else {
        has_inst(ty, inst, d, os)?;
    }
    for (a, want) in &inst.bindings {
        let got = project(ty, inst, *a, *d).unwrap_or(Type::Error);
        if got != *want && !got.is_flexible() && !want.is_flexible() {
            let name = td.assoc.get(*a).map_or("?", |x| x.name.as_str());
            return Err(Why::Binding(name.to_string(), got, want.clone()));
        }
    }
    Ok(())
}

/// `satisfies_inst` without the bindings, for a generic trait or one of
/// I's.
fn has_inst(ty: &Type, inst: &TraitInst, d: &Defs, os: bool) -> Result<(), Why> {
    let l = &d.traits.lang;
    if let Type::Param(p) = ty {
        let pd = d.params.get(*p).ok_or(Why::NoImpl)?;
        if pd.insts.iter().any(|bi| bi.same_trait(inst)) {
            return Ok(());
        }
        // The rules (plan §28.4) hold for parameters too: `From<T> for T`,
        // and `T: Into<U>` when `U: From<T>`.
        if l.from == Some(inst.trait_) && inst.args.first() == Some(ty) {
            return Ok(());
        }
        if l.into == Some(inst.trait_)
            && let Some(target) = inst.args.first()
            && target != ty
            && rule_into(ty, target, l.from, d, os)
        {
            return Ok(());
        }
        if l.try_into == Some(inst.trait_)
            && let (Some(target), Some(tf)) = (inst.args.first(), l.try_from)
            && satisfies_inst(target, &TraitInst { trait_: tf, args: vec![ty.clone()], bindings: Vec::new() }, d, os).is_ok()
        {
            return Ok(());
        }
        return Err(Why::BoundInst(*p, TraitInst { bindings: Vec::new(), ..inst.clone() }));
    }
    // A `where` assumption on a type holding a parameter.
    let bare = TraitInst { bindings: Vec::new(), ..inst.clone() };
    if d.traits.assumptions.iter().any(|(t, i)| t == ty && *i == bare) {
        return Ok(());
    }
    if let Some((i, _)) = impl_for_inst(ty, inst, d) {
        return ops::impl_holds(i, ty, d, os);
    }
    if builtin_holds(ty, inst, d) {
        return Ok(());
    }
    if l.into == Some(inst.trait_)
        && let Some(target) = inst.args.first()
        && rule_into(ty, target, l.from, d, os)
    {
        return Ok(());
    }
    if l.try_into == Some(inst.trait_)
        && let (Some(target), Some(tf)) = (inst.args.first(), l.try_from)
        && satisfies_inst(target, &TraitInst { trait_: tf, args: vec![ty.clone()], bindings: Vec::new() }, d, os).is_ok()
    {
        return Ok(());
    }
    // Milestone E's rules (plan §35.3.4): `Option<V>: FromIterator<Option<A>>`
    // and `Result<V, E>: FromIterator<Result<A, E>>` exactly when `V:
    // FromIterator<A>`; each success noted for V-a's obligation (`rule_hits`).
    if l.from_iterator == Some(inst.trait_)
        && let Some((v, a)) = from_iter_rule(ty, inst.args.first(), d)
        && satisfies_inst(&v, &TraitInst { trait_: inst.trait_, args: vec![a], bindings: Vec::new() }, d, os).is_ok()
    {
        RULE_HITS.with(|h| {
            let hit = (ty.clone(), inst.args[0].clone());
            if let Some(h) = h.borrow_mut().as_mut()
                && !h.contains(&hit)
            {
                h.push(hit);
            }
        });
        return Ok(());
    }
    Err(Why::NoImpl)
}

/// The rule of milestone E (plan §35.3.4) for `ty: FromIterator<arg>`: `V`
/// and `A` when `ty` is `Option<V>` and `arg` `Option<A>`, or `ty` is
/// `Result<V, E>` and `arg` `Result<A, E>` (the same `E`).
pub fn from_iter_rule(ty: &Type, arg: Option<&Type>, d: &Defs) -> Option<(Type, Type)> {
    let (Type::Tagged(x), Some(Type::Tagged(y))) = (ty, arg) else { return None };
    let (Some((bx, ax)), Some((by, ay))) = (&d.enums[*x].generic, &d.enums[*y].generic) else { return None };
    if bx != by {
        return None;
    }
    match bx {
        crate::types::Builtin::Option => Some((ax[0].clone(), ay[0].clone())),
        crate::types::Builtin::Result if ax[1] == ay[1] => Some((ax[0].clone(), ay[0].clone())),
        crate::types::Builtin::Result => None,
    }
}

thread_local! {
    /// The `Option`/`Result` types `satisfies_inst` found `FromIterator` of
    /// by milestone E's rules, while a checker listens (`listen_rules`):
    /// each use of a rule records V-a's obligation (plan §35.3.4, ED25).
    static RULE_HITS: std::cell::RefCell<Option<Vec<(Type, Type)>>> = const { std::cell::RefCell::new(None) };
}

/// Run `f`, and the types milestone E's `FromIterator` rules held for
/// while it ran, each with the trait's argument (outermost first; nested
/// listeners each see their own).
pub fn listen_rules<R>(f: impl FnOnce() -> R) -> (R, Vec<(Type, Type)>) {
    let saved = RULE_HITS.with(|h| h.replace(Some(Vec::new())));
    let r = f();
    let hits = RULE_HITS.with(|h| h.replace(saved)).unwrap_or_default();
    (r, hits)
}

/// `S: Into<T>` exactly when `T: From<S>` (plan §28.4).
fn rule_into(s: &Type, t: &Type, from: Option<TraitId>, d: &Defs, os: bool) -> bool {
    let Some(from) = from else { return false };
    satisfies_inst(t, &TraitInst { trait_: from, args: vec![s.clone()], bindings: Vec::new() }, d, os).is_ok()
}

/// Is a built-in implementation of `inst` there for `ty` (plan §28.5's and
/// §28.6's tables, by rule): the operators exactly where main's operators
/// accept their operands (invariant 3), the lossless `From`s, `TryFrom`
/// between integers, the reflexive `From<T> for T`.
pub fn builtin_holds(ty: &Type, inst: &TraitInst, d: &Defs) -> bool {
    let l = &d.traits.lang;
    let t = inst.trait_;
    let rhs = inst.args.first();
    if let Some(k) = l.binary.iter().position(|x| *x == Some(t)).or_else(|| l.assign.iter().position(|x| *x == Some(t))) {
        return binary_builtin(k, ty, rhs);
    }
    if l.neg == Some(t) {
        return matches!(ty, Type::Int(i) if i.signed()) || *ty == Type::F64;
    }
    if l.not == Some(t) {
        return ty.is_int() || *ty == Type::Bool;
    }
    if l.from == Some(t) {
        let Some(s) = rhs else { return false };
        return s == ty || lossless(s, ty);
    }
    if l.try_from == Some(t) {
        return ty.is_int() && rhs.is_some_and(Type::is_int);
    }
    // Milestone I-b (plan §28.7): the ranges of integers are iterators;
    // every number type adds and multiplies up its own (`S: Sum<S>`).
    if l.iterator == Some(t) {
        // A `box dyn Tr` with `Iterator` among `Tr`'s traits (milestone Y,
        // plan §36.8.4, YD17).
        if let Type::DynPtr(dt, crate::types::View::Own) = ty {
            return crate::dynobj::has_trait(dt, t, d);
        }
        return crate::types::range_of(ty, d).is_some();
    }
    if l.sum == Some(t) || l.product == Some(t) {
        // (And of views of them, milestone LT2, LD215: Rust's `impl
        // Sum<&i64> for i64`; reached only from an admitted `sum`, as no
        // program can write the bound.)
        return (ty.is_int() || *ty == Type::F64) && rhs.is_none_or(|a| a == ty || matches!(a, Type::Ptr(x, crate::types::View::Const) if **x == *ty));
    }
    // Milestone E (plan §35.5.3): the ranges of integers go backwards too.
    if l.double_ended == Some(t) {
        return crate::types::range_of(ty, d).is_some();
    }
    // Milestone J (plan §30.4.3): closures by their kind and signature,
    // function values (without a view or `!` result) all three, and
    // views of what has them by Rust's `&mut F`/`&F` rules.
    if let Some(k) = l.fn_kind(t) {
        return fn_holds(ty, k, rhs, d);
    }
    false
}

/// Does `ty` have the `Fn` trait of kind `k` with `Args` = `args`
/// (milestone J, plan §30.4.3's table)?
pub fn fn_holds(ty: &Type, k: crate::types::FnKind, args: Option<&Type>, d: &Defs) -> bool {
    use crate::types::{FnKind, View};
    let Some(args) = args.and_then(|a| crate::types::fn_args(a, d)) else { return false };
    if let Some((kind, ps, _)) = crate::types::closure_sig(ty, d) {
        return kind >= k && ps == args;
    }
    match ty {
        Type::Fn(ps, r) => *ps == args && **r != Type::Never && !crate::types::view_like(r, d),
        // A trait object of an `Fn` trait (milestone Y, plan §36.8.3, YD17):
        // `box dyn F` and `*dyn F` have `F` and what `F` implies; `*const dyn
        // F` has all three when `F` is `Fn`.
        Type::DynPtr(dt, v) => {
            let Some(have) = dyn_fn_kind(dt, d) else { return false };
            let a = crate::types::fn_args_type(&args, d);
            if dt.inst.args.first() != Some(&a) {
                return false;
            }
            // J's view rows (YD17): a `*dyn F` has `FnMut` and `FnOnce`
            // where `F` is at least `FnMut` (as Rust's `&mut F`: not `Fn`,
            // the corpus of the built reviews' shapes), a view of an
            // `FnOnce` trait object none (its `call_once` would move out of
            // what it views); a `*const dyn F` all three where `F` is `Fn`.
            match v {
                View::Const => have == FnKind::Fn,
                View::Mut => have >= FnKind::Mut && k <= FnKind::Mut,
                _ => have >= k,
            }
        }
        // `*G`: `FnMut` and `FnOnce` where `G: FnMut`; `*const G`: all
        // three where `G: Fn`.
        Type::Ptr(g, View::Mut) if k != FnKind::Fn => fn_holds_any(g, FnKind::Mut, &crate::types::fn_args_type(&args, d), d),
        Type::Ptr(g, View::Const) => fn_holds_any(g, FnKind::Fn, &crate::types::fn_args_type(&args, d), d),
        _ => false,
    }
}

/// The strongest `Fn` trait a dyn type's trait is or has (milestone Y).
pub fn dyn_fn_kind(dt: &crate::types::DynTrait, d: &Defs) -> Option<crate::types::FnKind> {
    let l = &d.traits.lang;
    crate::dynobj::closed(dt, d).iter().filter_map(|i| l.fn_kind(i.trait_)).max()
}

/// `fn_holds`, or for a type parameter its bounds.
fn fn_holds_any(g: &Type, k: crate::types::FnKind, args: &Type, d: &Defs) -> bool {
    let Some(t) = d.traits.lang.fn_trait(k) else { return false };
    satisfies_inst(g, &TraitInst { trait_: t, args: vec![args.clone()], bindings: Vec::new() }, d, false).is_ok()
}

/// The result type of a call of `ty` with `args` (its `FnOnce.Output`,
/// milestone J): a closure's, a function type's, or through a view its
/// target's.
fn fn_output(ty: &Type, args: &Type, d: &Defs, depth: usize) -> Option<Type> {
    if let Some((_, _, r)) = crate::types::closure_sig(ty, d) {
        return Some(r);
    }
    match ty {
        Type::Fn(_, r) => Some((**r).clone()),
        // A trait object's (milestone Y): its `FnOnce`'s binding.
        Type::DynPtr(dt, _) => {
            let once = d.traits.lang.fn_once?;
            crate::dynobj::binding(dt, &TraitInst { trait_: once, args: vec![args.clone()], bindings: Vec::new() }, 0, d)
        }
        Type::Ptr(g, _) => {
            let once = d.traits.lang.fn_once?;
            project_depth(g, &TraitInst { trait_: once, args: vec![args.clone()], bindings: Vec::new() }, 0, d, depth + 1)
        }
        _ => None,
    }
}

/// The built-in implementation of the binary operator trait `k` (in
/// `BinOp` order from Add: Add, Sub, Mul, Div, Rem, BitAnd, BitOr, BitXor,
/// Shl, Shr) or its `...Assign` for `Self` = `ty` and `Rhs` = `rhs`
/// (`Self` when not given): what check.rs's `binary` accepts.
pub fn binary_builtin(k: usize, ty: &Type, rhs: Option<&Type>) -> bool {
    let rhs = rhs.unwrap_or(ty);
    match k {
        0..=4 => (ty.is_int() || *ty == Type::F64) && rhs == ty,
        5..=7 => (ty.is_int() || *ty == Type::Bool) && rhs == ty,
        8 | 9 => ty.is_int() && rhs.is_int(),
        _ => false,
    }
}

/// Rust's lossless conversions (plan §28.6): `From<s> for t` built in,
/// lowered as `s as t`.
pub fn lossless(s: &Type, t: &Type) -> bool {
    use IntTy::*;
    match (s, t) {
        (Type::Bool, Type::Int(_) | Type::F64) => true,
        (Type::Int(a), Type::F64) => matches!(a, I8 | U8 | I16 | U16 | I32 | U32),
        (Type::Int(a), Type::Int(b)) => {
            if a == b {
                return false;
            }
            match (a.signed(), b.signed()) {
                (false, false) | (true, true) => b.bits() > a.bits(),
                (false, true) => b.bits() > a.bits(),
                (true, false) => false,
            }
        }
        _ => false,
    }
}

/// The types a built-in implementation of the generic trait `t` takes as
/// its first argument for `Self` = `ty` (plan §28.3.4's candidates): the
/// integer types an operator's `Rhs` or a `From`'s source may be.
pub fn builtin_candidates(ty: &Type, t: TraitId, d: &Defs) -> Vec<Type> {
    let l = &d.traits.lang;
    let ints = || IntTy::ALL.iter().map(|&i| Type::Int(i)).collect::<Vec<_>>();
    if let Some(k) = l.binary.iter().position(|x| *x == Some(t)).or_else(|| l.assign.iter().position(|x| *x == Some(t))) {
        return match k {
            8 | 9 if ty.is_int() => ints(),
            _ if binary_builtin(k, ty, None) => vec![ty.clone()],
            _ => Vec::new(),
        };
    }
    if l.from == Some(t) {
        let mut out = vec![ty.clone()];
        let mut srcs = ints();
        srcs.push(Type::Bool);
        out.extend(srcs.into_iter().filter(|s| lossless(s, ty)));
        return out;
    }
    if l.try_from == Some(t) && ty.is_int() {
        return ints();
    }
    if (l.sum == Some(t) || l.product == Some(t)) && (ty.is_int() || *ty == Type::F64) {
        return vec![ty.clone()];
    }
    Vec::new()
}

// ---- unification (overlap, plan §28.3.6) ---------------------------------

/// A type's shape for unification: a constructor key and its parts.
fn parts(t: &Type, d: &Defs) -> Option<(String, Vec<Type>)> {
    Some(match t {
        Type::Array(e, n) => (format!("[{n}]"), vec![(**e).clone()]),
        Type::Slice(e, v) => (format!("[]{v:?}"), vec![(**e).clone()]),
        Type::Ptr(e, v) => (format!("*{v:?}"), vec![(**e).clone()]),
        Type::Dyn(e) => ("dyn".into(), vec![(**e).clone()]),
        Type::Fn(ps, r) => {
            let mut v = ps.clone();
            v.push((**r).clone());
            (format!("fn{}", ps.len()), v)
        }
        Type::Struct(id) if d.structs[*id].tuple => (format!("tuple{}", d.structs[*id].fields.len()), d.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect()),
        Type::Struct(id) if d.structs[*id].generic.is_some() => {
            let (b, a) = d.structs[*id].generic.clone().unwrap();
            (format!("range{b:?}"), vec![a])
        }
        Type::Tagged(id) if d.enums[*id].generic.is_some() => {
            let (b, a) = d.enums[*id].generic.clone().unwrap();
            (format!("builtin{b:?}"), a)
        }
        _ => match crate::types::generic_parts(t, d) {
            Some((e, tm, args)) => (format!("{}{tm}", if e { "enum" } else { "struct" }), args),
            None => return None,
        },
    })
}

/// Unify `a` and `b`, the parameters `vars` being variables (with an
/// occurs check): extends `map`; false if they can't be made equal.
pub fn unify(a: &Type, b: &Type, vars: &[ParamId], map: &mut Vec<(ParamId, Type)>, d: &Defs) -> bool {
    let a = resolve(a, map, d);
    let b = resolve(b, map, d);
    if a == b {
        return true;
    }
    if let Type::Param(p) = &a
        && vars.contains(p)
    {
        return bind(*p, &b, vars, map, d);
    }
    if let Type::Param(p) = &b
        && vars.contains(p)
    {
        return bind(*p, &a, vars, map, d);
    }
    match (parts(&a, d), parts(&b, d)) {
        (Some((ka, xs)), Some((kb, ys))) if ka == kb && xs.len() == ys.len() => xs.iter().zip(&ys).all(|(x, y)| unify(x, y, vars, map, d)),
        _ => false,
    }
}

fn resolve(t: &Type, map: &[(ParamId, Type)], d: &Defs) -> Type {
    if map.is_empty() || !has_param(t, d) {
        return t.clone();
    }
    let mut cur = subst(t, map, *d);
    // (Bindings may chain: substitute until nothing changes.)
    for _ in 0..8 {
        let next = subst(&cur, map, *d);
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

fn bind(p: ParamId, t: &Type, vars: &[ParamId], map: &mut Vec<(ParamId, Type)>, d: &Defs) -> bool {
    if occurs(p, t, d) {
        return false;
    }
    let _ = vars;
    map.push((p, t.clone()));
    true
}

fn occurs(p: ParamId, t: &Type, d: &Defs) -> bool {
    let mut ps = Vec::new();
    crate::types::params_in(t, d, &mut ps);
    ps.contains(&p)
}

/// Do two `impl`s of one generic trait for one head overlap (plan
/// §28.3.6): their parameters identified position by position, do their
/// trait arguments unify? The instance where they meet, if they do.
pub fn overlap(i: usize, j: usize, d: &Defs) -> Option<Type> {
    let (a, b) = (&d.traits.impls[i], &d.traits.impls[j]);
    if a.params.len() != b.params.len() {
        return None;
    }
    // B's parameters renamed to A's.
    let rename: Vec<(ParamId, Type)> = b.params.iter().copied().zip(a.params.iter().map(|&p| Type::Param(p))).collect();
    let mut map = Vec::new();
    for (x, y) in a.trait_args.iter().zip(&b.trait_args) {
        let y = subst(y, &rename, *d);
        if !unify(x, &y, &a.params, &mut map, d) {
            return None;
        }
    }
    Some(resolve(&a.ty, &map, d))
}
