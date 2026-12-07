//! Milestone LT2u (plan §38.37): a program's own generic code given plain
//! view type arguments (PVAs). Each such instance is checked as concrete
//! code after mono (G2), and its callers route by its signature: the
//! template's regions with one lifetime label per class of type parameters
//! linked by bounds (G3, `inst_regions`). Every rule here acts only on an
//! `Own` admission record (`Admitted::own`), which the checker makes only
//! where main reports U's refusal (G1), and on the instances such a call
//! made or reached: no program main compiles has one.

use crate::diag::{Diag, Diags, Span};
use crate::hir::{Block, Expr, ExprKind as H, FuncId, Pat, Program};
use crate::names::regions::{FnRegions, Ret, STATIC};
use crate::types::{self, Defs, ParamId, Type, View};

/// Is `g` one of klc's library templates (its module's `$` name, or a
/// function of one of klc's trait `impl`s)? The one test for "klc's
/// library" (the built review's MINOR 5): mono's admission and backstop and
/// the debug assertions use it.
pub fn lib_template(prog: &Program, g: FuncId) -> bool {
    let n = &prog.funcs[g].name;
    n.starts_with('$') || n.starts_with("impl#") && crate::check::plainargs::identity(n, &prog.defs()).is_some()
}

/// Is a struct or enum named `name` one of klc's library's (`$` module)?
/// The type-side test `mark` and `holds_unmarked_instance` share.
fn lib_def(name: &str) -> bool {
    name.starts_with('$')
}

/// G2a at G1's literal site in concrete code: a struct literal or variant
/// of a type LT2u marked (`H<str>`) forms that type there, so its fields
/// must be ones concrete code could declare (`formable`), as in an
/// instance, where G2a judges every expression's type. Without it, `H {
/// v: s[..], kids: [] }` with `kids: [dyn]W<T>` made a `[dyn]W<str>` no
/// rule follows, and a `push` into it outlived the text (found with fix
/// round 1's MAJOR 2). The reason, if refused.
pub fn literal_formable(t: &Type, d: &Defs) -> Option<String> {
    let marked = match t {
        Type::Struct(id) => d.structs.lt2u_marked(*id),
        Type::Tagged(id) | Type::Enum(id) => d.enums.lt2u_marked(*id),
        _ => false,
    };
    if marked { formable(t, d, 0) } else { None }
}

/// BLOCKER 3 of LT2u's fix round 2 check: a type walk stopped at its depth
/// limit (`types::too_deep`) gave its conservative answer, but its callers
/// read answers both ways, so the program is refused, fail closed, at the
/// expression being checked when the walk stopped: "not yet: klc doesn't
/// follow types nested this deep". A listed cost (plan §38.37.16).
pub fn too_deep_refusal(diags: &mut Diags) {
    let Some((shown, site)) = types::take_too_deep() else { return };
    diags.push(
        Diag::error(site.unwrap_or(Span::new(0, 0)), format!("not yet: klc doesn't follow types nested this deep (`{shown}`)"))
            .note(None, "klc's view rules walk a type 16 levels deep (owners, views, `Option`s, tuples, instances' fields and arguments); past that they would judge it only in part, so the program is refused (plan §38.37.16's costs)")
            .help("name a struct for some of the levels, or hold indexes instead of the nested values"),
    );
}

/// MAJOR 2 of LT2u's fix round 1 check: refuse each concrete instance of a
/// generic struct or enum that holds views and holds itself (`List<str>`
/// with `next: Option<box List<str>>`, `Tree<str>` with `kids:
/// [dyn]Tree<str>`, a generic view struct's `L<i64>` with `[dyn]L<i64>`).
/// Fail closed: klc's view rules don't follow a view instance through an
/// owner of itself (`lts_elem` says no to any instance), so such a type's
/// inner views would be ones klc doesn't see. Main refuses these too (U's
/// text) or overflowed its stack (a generic view struct's). Reported at the
/// template's declaration, once per template.
pub fn recursive_views(d: &Defs, spans: &(Vec<Span>, Vec<Span>), diags: &mut Diags) {
    let mut told: Vec<(bool, usize)> = Vec::new();
    let concrete = |args: &[Type]| !args.iter().any(|a| types::has_param(a, d));
    let mut found: Vec<(bool, usize, Type)> = Vec::new();
    for id in 0..d.structs.len() {
        let s = &d.structs[id];
        let Some((tm, args)) = &s.inst else { continue };
        if s.tuple || s.closure.is_some() || d.structs[*tm].closure.is_some() || !concrete(args) {
            continue;
        }
        found.push((false, *tm, Type::Struct(id)));
    }
    for id in 0..d.enums.len() {
        let e = &d.enums[id];
        let Some((tm, args)) = &e.inst else { continue };
        if e.generic.is_some() || !concrete(args) {
            continue;
        }
        found.push((true, *tm, e.ty(id)));
    }
    for (is_enum, tm, t) in found {
        if told.contains(&(is_enum, tm)) || !(types::view_struct(&t, d) || types::view_like(&t, d)) {
            continue;
        }
        let parts: Vec<(String, Type)> = match &t {
            Type::Struct(id) => d.structs[*id].fields.iter().map(|(n, f)| (format!("`{n}`"), f.clone())).collect(),
            Type::Tagged(id) | Type::Enum(id) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().map(move |f| (format!("`{}`", v.name), f.clone()))).collect(),
            _ => Vec::new(),
        };
        let Some((via, _)) = parts.iter().find(|(_, f)| reaches(f, &t, d)) else { continue };
        told.push((is_enum, tm));
        let span = if is_enum { spans.1.get(tm) } else { spans.0.get(tm) };
        let Some(&span) = span else { continue };
        let shown = types::type_name(&t, *d, types::Form::Shown);
        diags.push(
            Diag::error(span, format!("not yet: `{shown}` holds itself (in {via}) and holds views: klc doesn't follow the views of a recursive generic type"))
                .note(None, "a list or tree of views through a generic type of yours (`List<str>`, `Tree<str>`) is a later step (plan §38.37.16's costs): its inner values' views would be ones klc can't see")
                .help("hold indexes into the text, or owners (`List<String>`), in the recursive type"),
        );
    }
}

/// Does a value of type `from` hold a value of type `target` (through
/// fields, payloads, `Option`s and `Result`s, tuples, owners and views; not
/// raw pointers, which klc's view rules don't follow)? (`seen` is an exact
/// cut, not a limit: a type already walked reaches nothing new.)
fn reaches(from: &Type, target: &Type, d: &Defs) -> bool {
    let mut seen: Vec<Type> = Vec::new();
    let mut work = vec![from.clone()];
    while let Some(t) = work.pop() {
        if t == *target {
            return true;
        }
        if seen.contains(&t) {
            continue;
        }
        seen.push(t.clone());
        match &t {
            Type::Ptr(e, k) | Type::Slice(e, k) if *k != View::Raw => work.push((**e).clone()),
            Type::Array(e, _) | Type::Dyn(e) => work.push((**e).clone()),
            Type::Struct(id) => work.extend(d.structs[*id].fields.iter().map(|(_, f)| f.clone())),
            Type::Tagged(id) | Type::Enum(id) => match &d.enums[*id].generic {
                Some((_, args)) => work.extend(args.iter().cloned()),
                None => work.extend(d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().cloned())),
            },
            _ => {}
        }
    }
    false
}

/// A read-only plain view argument: G1's admission and G4's mark take only
/// these (a writable one is U's, or LT2w's).
pub fn ro_pva(a: &Type, d: &Defs) -> bool {
    crate::check::plainargs::is_pva(a, d) && !crate::check::plainargs::pva_writable(a, d) && !types::closure_held(a, d)
}

/// Does `t` hold, at any depth through type arguments, elements and views,
/// an instance LT2u marked (G4)? Such a type exists only by LT2u's
/// admissions (B1 of the built review: klc's instances of it are LT2u's).
pub fn holds_marked(t: &Type, d: &Defs, depth: usize) -> bool {
    // (Through type arguments, tuples' elements, owners, views and
    // function types only: no cycle, so the answer is exact. Past the cap,
    // BLOCKER 3 of the fix round 2 check: `true`, the safe answer, LT2u's
    // and so checked or refused; and the program is refused,
    // `types::too_deep`.)
    if depth > types::TYPE_DEPTH_CAP {
        types::too_deep(t, d);
        return true;
    }
    match t {
        Type::Struct(id) => d.structs.get(*id).is_some_and(|s| {
            d.structs.lt2u_marked(*id) || s.tuple && s.fields.iter().any(|(_, f)| holds_marked(f, d, depth + 1)) || s.inst.as_ref().is_some_and(|(_, a)| a.iter().any(|x| holds_marked(x, d, depth + 1)))
        }),
        Type::Tagged(id) | Type::Enum(id) => d.enums.get(*id).is_some_and(|e| {
            d.enums.lt2u_marked(*id) || e.generic.as_ref().is_some_and(|(_, a)| a.iter().any(|x| holds_marked(x, d, depth + 1))) || e.inst.as_ref().is_some_and(|(_, a)| a.iter().any(|x| holds_marked(x, d, depth + 1)))
        }),
        Type::Ptr(e, _) | Type::Slice(e, _) | Type::Array(e, _) | Type::Dyn(e) => holds_marked(e, d, depth + 1),
        Type::DynPtr(..) => false,
        Type::Fn(ps, r) => ps.iter().any(|x| holds_marked(x, d, depth + 1)) || holds_marked(r, d, depth + 1),
        _ => false,
    }
}

/// The class of each of template `g`'s type parameters (by index in its
/// `tparams`): parameters linked by a bound (`B: Mk<A>`, `I: Iterator<Item
/// = T>`) share one (LD603), a projection is its owner's.
pub fn classes(prog: &Program, g: FuncId) -> Vec<usize> {
    let tps = &prog.funcs[g].tparams;
    let n = tps.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut Vec<usize>, i: usize) -> usize {
        let mut i = i;
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let idx = |q: ParamId| tps.iter().position(|&x| x == q);
    for (i, &p) in tps.iter().enumerate() {
        let mut ms = Vec::new();
        for inst in &prog.params[p].insts {
            for t in inst.args.iter().chain(inst.bindings.iter().map(|(_, t)| t)) {
                params_in(prog, t, &mut ms, 0);
            }
        }
        if let Some((owner, inst, _)) = &prog.params[p].proj {
            params_in(prog, owner, &mut ms, 0);
            for t in inst.args.iter() {
                params_in(prog, t, &mut ms, 0);
            }
        }
        for q in ms {
            if let Some(j) = idx(q) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    (0..n).map(|i| find(&mut parent, i)).collect()
}

/// The type parameters type `t` mentions (a projection's owner's too).
pub fn params_in(prog: &Program, t: &Type, out: &mut Vec<ParamId>, depth: usize) {
    // (Structural: exact. Past the cap: the safe answer, every parameter
    // it may mention, can't be listed; the program is refused, BLOCKER 3.)
    if depth > types::TYPE_DEPTH_CAP {
        types::too_deep(t, &prog.defs());
        return;
    }
    match t {
        Type::Param(p) => {
            if !out.contains(p) {
                out.push(*p);
            }
            if let Some((owner, _, _)) = &prog.params[*p].proj {
                params_in(prog, owner, out, depth + 1);
            }
        }
        Type::Array(e, _) | Type::Slice(e, _) | Type::Ptr(e, _) | Type::Dyn(e) => params_in(prog, e, out, depth + 1),
        Type::Fn(ps, r) => {
            for p in ps {
                params_in(prog, p, out, depth + 1);
            }
            params_in(prog, r, out, depth + 1);
        }
        Type::DynPtr(dt, _) | Type::Erased(dt) => {
            for x in dt.types() {
                params_in(prog, x, out, depth + 1);
            }
        }
        Type::Struct(id) => {
            if let Some(s) = prog.structs.get(*id) {
                if s.tuple {
                    for (_, f) in &s.fields {
                        params_in(prog, f, out, depth + 1);
                    }
                } else if let Some((_, args)) = &s.inst {
                    for a in args {
                        params_in(prog, a, out, depth + 1);
                    }
                } else if let Some((_, g)) = &s.generic {
                    params_in(prog, g, out, depth + 1);
                } else {
                    for &p in &s.params {
                        if !out.contains(&p) {
                            out.push(p);
                        }
                    }
                }
            }
        }
        Type::Enum(id) | Type::Tagged(id) => {
            if let Some(e) = prog.enums.get(*id) {
                for a in e.generic.iter().flat_map(|(_, a)| a.iter()).chain(e.inst.iter().flat_map(|(_, a)| a.iter())) {
                    params_in(prog, a, out, depth + 1);
                }
                for &p in &e.params {
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Where a type parameter occurs in a parameter's or the result's type:
/// by value (`Own`) or inside the target of a view (`Held`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ctx {
    Own,
    Held,
}

/// The occurrences of type parameters in template type `t`: each root
/// parameter (a projection's owner's), its context, and whether it is a
/// bare `str` argument at an E3′ storage position (the whole element of an
/// owner, the whole target of a view: `'static`, as concrete code reads
/// it).
pub(crate) fn occurrences(prog: &Program, t: &Type, ctx: Ctx, whole: bool, sub: &dyn Fn(ParamId) -> Option<Type>, out: &mut Vec<(ParamId, Ctx, bool)>, depth: usize) {
    // (Structural: exact. Past the cap: the safe answer, every
    // occurrence, can't be listed; the program is refused, BLOCKER 3.)
    if depth > types::TYPE_DEPTH_CAP {
        types::too_deep(t, &prog.defs());
        return;
    }
    match t {
        Type::Param(p) => {
            let mut roots = Vec::new();
            params_in(prog, t, &mut roots, 0);
            for r in roots {
                // (A projection parameter stands for its owner's class; the
                // projection itself isn't a template parameter.)
                let e3 = whole && sub(*p).is_some_and(|a| a == Type::Str);
                out.push((r, ctx, e3));
            }
        }
        Type::Ptr(e, View::Mut | View::Const) | Type::Slice(e, View::Mut | View::Const) => occurrences(prog, e, Ctx::Held, true, sub, out, depth + 1),
        Type::Ptr(e, View::Own) | Type::Slice(e, View::Own) | Type::Array(e, _) | Type::Dyn(e) => occurrences(prog, e, ctx, true, sub, out, depth + 1),
        Type::Ptr(e, View::Raw) | Type::Slice(e, View::Raw) => occurrences(prog, e, ctx, false, sub, out, depth + 1),
        Type::Struct(id) => {
            if let Some(s) = prog.structs.get(*id) {
                if s.tuple {
                    for (_, f) in &s.fields {
                        occurrences(prog, f, ctx, false, sub, out, depth + 1);
                    }
                } else if let Some((_, args)) = &s.inst {
                    for a in args {
                        occurrences(prog, a, ctx, false, sub, out, depth + 1);
                    }
                }
            }
        }
        Type::Enum(id) | Type::Tagged(id) => {
            if let Some(e) = prog.enums.get(*id) {
                for a in e.generic.iter().flat_map(|(_, a)| a.iter()).chain(e.inst.iter().flat_map(|(_, a)| a.iter())) {
                    occurrences(prog, a, ctx, false, sub, out, depth + 1);
                }
            }
        }
        _ => {}
    }
}

/// The regions of template `g`'s instance for `targs` (plan §38.37.2 G3,
/// LD603, LD604): the template's, plus one lifetime label per class of
/// type parameters whose argument is a plain view, on every parameter and
/// result position that class reaches (by value: own; inside a view's
/// target: held), but a bare `str` at an E3′ position (`'static`); with
/// `T: 'a` as `'T: 'a`. Routed by them (`by_regions`).
pub fn inst_regions(prog: &Program, g: FuncId, targs: &[Type]) -> FnRegions {
    let fd = &prog.funcs[g];
    let d = prog.defs();
    let tps = fd.tparams.clone();
    let np = fd.params.len();
    let mut r = match &fd.regions {
        Some(r) => (**r).clone(),
        None => FnRegions { trait_fn: false, by_regions: true, names: vec!["static".to_string()], own: vec![Vec::new(); np], held: vec![Vec::new(); np], ret: Ret::NotView, out: vec![vec![true]], split: vec![None; np], ret_split: None, obj: vec![None; np], obj_ret: None, t_out: Vec::new() },
    };
    r.own.resize(np, Vec::new());
    r.held.resize(np, Vec::new());
    r.split.resize(np, None);
    let cls = classes(prog, g);
    let pva = |i: usize| targs.get(i).is_some_and(|a| crate::check::plainargs::is_pva(a, &d));
    // A label per class with a plain view argument.
    let mut label: Vec<Option<u32>> = vec![None; tps.len()];
    for i in 0..tps.len() {
        if !pva(i) {
            continue;
        }
        let c = cls[i];
        if label[c].is_none() {
            r.names.push(format!("{}", prog.params[tps[c]].name));
            label[c] = Some((r.names.len() - 1) as u32);
        }
    }
    let class_label = |p: ParamId| -> Option<u32> { tps.iter().position(|&x| x == p).and_then(|i| label[cls[i]]) };
    let sub = |p: ParamId| -> Option<Type> {
        if let Some(i) = tps.iter().position(|&x| x == p) {
            return targs.get(i).cloned();
        }
        // (A projection: its substituted, normalized type.)
        let map: Vec<(ParamId, Type)> = tps.iter().copied().zip(targs.iter().cloned()).collect();
        let t = types::subst(&Type::Param(p), &map, d);
        (!types::has_param(&t, &d)).then_some(t)
    };
    for k in 0..np {
        let pt = &fd.locals[fd.params[k]].ty;
        let mut occ = Vec::new();
        occurrences(prog, pt, Ctx::Own, false, &sub, &mut occ, 0);
        for (p, ctx, e3) in occ {
            let Some(l) = class_label(p) else { continue };
            if e3 {
                continue;
            }
            let set = if ctx == Ctx::Own { &mut r.own[k] } else { &mut r.held[k] };
            if !set.contains(&l) {
                set.push(l);
            }
        }
    }
    let mut ret_cls: Vec<u32> = Vec::new();
    let mut occ = Vec::new();
    occurrences(prog, &fd.ret, Ctx::Own, false, &sub, &mut occ, 0);
    for (p, _, e3) in occ {
        if let Some(l) = class_label(p)
            && !e3
            && !ret_cls.contains(&l)
        {
            ret_cls.push(l);
        }
    }
    if !ret_cls.is_empty() {
        r.ret = match std::mem::replace(&mut r.ret, Ret::NotView) {
            Ret::NotView => Ret::Labels(ret_cls),
            Ret::Labels(mut l) => {
                for x in ret_cls {
                    if !l.contains(&x) {
                        l.push(x);
                    }
                }
                Ret::Labels(l)
            }
            // (E6′ beside a class: the candidate's labels and the class's,
            // the union, fail closed.)
            Ret::E6Pending(k) => {
                let mut l: Vec<u32> = r.own[k].iter().chain(r.held[k].iter()).copied().collect();
                for x in ret_cls {
                    if !l.contains(&x) {
                        l.push(x);
                    }
                }
                Ret::Labels(l)
            }
        };
    }
    // The outlives relation, grown: each new label reflexive, `'static`
    // outlives it; `T: 'a` as `'T: 'a` (LD604).
    let n = r.names.len();
    let mut out = vec![vec![false; n]; n];
    for (a, row) in r.out.iter().enumerate() {
        for (b, &x) in row.iter().enumerate() {
            out[a][b] = x;
        }
    }
    for (a, row) in out.iter_mut().enumerate() {
        row[a] = true;
    }
    for x in out[STATIC as usize].iter_mut() {
        *x = true;
    }
    for (p, lname) in prog.t_outlives.get(&g).into_iter().flatten() {
        let Some(l) = class_label(*p) else { continue };
        let target = if lname == "static" { Some(STATIC) } else { r.names.iter().take(n).position(|x| x == lname).map(|i| i as u32) };
        if let Some(t) = target {
            out[l as usize][t as usize] = true;
            r.t_out.push((l, t));
        }
    }
    for k in 0..n {
        for i in 0..n {
            if out[i][k] {
                for j in 0..n {
                    if out[k][j] {
                        out[i][j] = true;
                    }
                }
            }
        }
    }
    r.out = out;
    r.by_regions = true;
    r
}

/// Fill `Program::inst_regions` for every call with an `Own` admission
/// (before own.rs and borrow.rs check the callers).
pub fn fill_call_regions(prog: &mut Program) {
    if prog.admitted.own.is_empty() && prog.admitted.own_values.is_empty() {
        return;
    }
    let mut keys: Vec<(FuncId, Vec<Type>)> = Vec::new();
    for f in &prog.funcs {
        crate::own::walk_block(
            &f.body,
            &mut |e| {
                let k = match &e.kind {
                    H::Call(g, targs, _, c) if prog.admitted.own(*c) => Some((*g, targs)),
                    H::FuncRef(g, targs) if prog.admitted.own_values.contains(&(*g, targs.clone())) => Some((*g, targs)),
                    _ => None,
                };
                if let Some((g, targs)) = k
                    && !keys.iter().any(|(x, t)| *x == g && t == targs)
                {
                    keys.push((g, targs.clone()));
                }
            },
            &mut |_| {},
        );
    }
    for (g, targs) in keys {
        let r = inst_regions(prog, g, &targs);
        prog.inst_regions.insert((g, targs), std::rc::Rc::new(r));
    }
}

/// Does a template parameter's type reach a writable view (an F4
/// destination, LT2u-c): `*X`, `[]X`, `*dyn`, at any depth through
/// by-value aggregates and owners? A type parameter doesn't count.
pub fn writable_dest(t: &Type, d: &Defs, depth: usize) -> bool {
    fn go(t: &Type, d: &Defs, depth: usize, path: &mut Vec<Type>) -> bool {
        // (A struct or enum met again on its own path, a type holding
        // itself through an owner, adds nothing the outer walk doesn't see:
        // an exact cut, BLOCKER 3 of the fix round 2 check, in place of the
        // old depth 16. Past the cap: `true`, the safe answer, a
        // destination F4 follows; refused, `types::too_deep`.)
        if depth > types::TYPE_DEPTH_CAP {
            types::too_deep(t, d);
            return true;
        }
        if path.contains(t) {
            return false;
        }
        path.push(t.clone());
        let r = match t {
            Type::Ptr(_, View::Mut) | Type::Slice(_, View::Mut) | Type::DynPtr(_, View::Mut) => true,
            Type::Ptr(e, View::Const | View::Own) | Type::Slice(e, View::Const | View::Own) | Type::Array(e, _) | Type::Dyn(e) => go(e, d, depth + 1, path),
            Type::Struct(id) => d.structs.get(*id).is_some_and(|s| s.fields.iter().any(|(_, f)| go(f, d, depth + 1, path)) || s.inst.as_ref().is_some_and(|(_, a)| a.iter().any(|x| go(x, d, depth + 1, path)))),
            Type::Tagged(id) => d.enums.get(*id).is_some_and(|e| e.generic.as_ref().is_some_and(|(_, a)| a.iter().any(|x| go(x, d, depth + 1, path))) || e.variants.iter().any(|v| v.fields.iter().any(|f| go(f, d, depth + 1, path)))),
            _ => false,
        };
        path.pop();
        r
    }
    go(t, d, depth, &mut Vec::new())
}

/// G4 (plan §38.37.2, LD608): mark every instance of a program's generic
/// struct or enum in `t` whose type arguments hold a read-only plain view a
/// view struct (enum), as concrete code would declare it `<'a>`. Called
/// only at an admission (G1's sites) and on an admitted instance's types.
pub fn mark(t: &Type, d: &Defs, depth: usize) {
    // (Through type arguments and tuples' elements, which don't cycle, and
    // into a struct's fields or an enum's payloads only when it is freshly
    // marked, once per instance: the walk ends, and marks all it should.
    // Past the cap, BLOCKER 3 of the fix round 2 check: the safe answer,
    // over-marking, needs the walk that stopped here; the program is
    // refused instead (an instance left unmarked is refused by
    // `holds_unmarked_instance` too).)
    if depth > types::TYPE_DEPTH_CAP {
        types::too_deep(t, d);
        return;
    }
    let pva = |a: &Type| ro_pva(a, d);
    match t {
        Type::Struct(id) => {
            let Some(s) = d.structs.get(*id) else { return };
            if s.tuple {
                for (_, f) in s.fields.clone() {
                    mark(&f, d, depth + 1);
                }
            } else if let Some((tm, args)) = s.inst.clone() {
                let prog_tm = d.structs.get(tm).is_some_and(|x| !lib_def(&x.name) && x.closure.is_none());
                if prog_tm && s.closure.is_none() && args.iter().any(pva) && !d.structs.is_views(*id) {
                    d.structs.mark_views(*id);
                    // (What it holds by value is formed with it: its fields'
                    // instances marked too, B2 of the built review. Once per
                    // instance: a recursive type ends here.)
                    for (_, f) in s.fields.clone() {
                        mark(&f, d, 0);
                    }
                }
                for a in &args {
                    mark(a, d, depth + 1);
                }
            }
        }
        Type::Tagged(id) | Type::Enum(id) => {
            let Some(e) = d.enums.get(*id) else { return };
            if let Some((_, args)) = e.generic.clone() {
                for a in &args {
                    mark(a, d, depth + 1);
                }
            } else if let Some((tm, args)) = e.inst.clone() {
                let prog_tm = d.enums.get(tm).is_some_and(|x| !lib_def(&x.name));
                if prog_tm && args.iter().any(pva) && !d.enums.is_views(*id) {
                    d.enums.mark_views(*id);
                    // (Its payloads' instances too, B2.)
                    for v in e.variants.clone() {
                        for f in &v.fields {
                            mark(f, d, 0);
                        }
                    }
                }
                for a in &args {
                    mark(a, d, depth + 1);
                }
            }
        }
        Type::Ptr(e, _) | Type::Slice(e, _) | Type::Array(e, _) | Type::Dyn(e) => mark(e, d, depth + 1),
        _ => {}
    }
}

/// Is `t` (or does it hold, through tuples, `Option`s, `Result`s, views and
/// owners) an instance of a program's generic struct or enum that holds a
/// plain view and isn't a view struct of its own declaration (G4 is
/// LT2u-b's: until then, refused)?
pub fn holds_unmarked_instance(t: &Type, d: &Defs, depth: usize) -> Option<Type> {
    // (Through tuples' elements, type arguments, owners and views: no
    // cycle, so the answer is exact. Past the cap: refuse, the safe answer,
    // as `Type::Error` (`formable` says why); and the program is refused,
    // BLOCKER 3.)
    if depth > types::TYPE_DEPTH_CAP {
        types::too_deep(t, d);
        return Some(Type::Error);
    }
    match t {
        Type::Struct(id) => {
            let s = d.structs.get(*id)?;
            if s.tuple {
                return s.fields.iter().find_map(|(_, f)| holds_unmarked_instance(f, d, depth + 1));
            }
            // (A closure: LD615's and LD619's rows judge it at its literal.)
            if s.closure.is_some() || s.inst.as_ref().is_some_and(|(tm, _)| d.structs.get(*tm).is_some_and(|x| x.closure.is_some())) {
                return None;
            }
            if let Some((tm, args)) = &s.inst {
                let lib = d.structs.get(*tm).is_some_and(|x| lib_def(&x.name));
                if !lib && !d.structs.is_views(*id) && args.iter().any(|a| crate::check::plainargs::is_pva(a, d)) {
                    return Some(t.clone());
                }
                return args.iter().find_map(|a| holds_unmarked_instance(a, d, depth + 1));
            }
            None
        }
        Type::Tagged(id) | Type::Enum(id) => {
            let e = d.enums.get(*id)?;
            if let Some((_, args)) = &e.generic {
                return args.iter().find_map(|a| holds_unmarked_instance(a, d, depth + 1));
            }
            if let Some((tm, args)) = &e.inst {
                let lib = d.enums.get(*tm).is_some_and(|x| lib_def(&x.name));
                if !lib && !d.enums.is_views(*id) && args.iter().any(|a| crate::check::plainargs::is_pva(a, d)) {
                    return Some(t.clone());
                }
                return args.iter().find_map(|a| holds_unmarked_instance(a, d, depth + 1));
            }
            None
        }
        Type::Ptr(e, _) | Type::Slice(e, _) | Type::Array(e, _) | Type::Dyn(e) => holds_unmarked_instance(e, d, depth + 1),
        _ => None,
    }
}

/// Each local pattern `p` binds.
fn pat_locals(p: &Pat, f: &mut dyn FnMut(usize)) {
    match p {
        Pat::Bind(l, _) => f(*l),
        Pat::At(l, _, q) => {
            f(*l);
            pat_locals(q, f);
        }
        Pat::Variant(_, ps) | Pat::Struct(ps) | Pat::Or(ps) => {
            for q in ps {
                pat_locals(q, f);
            }
        }
        Pat::Wild | Pat::Int(_) | Pat::Bool(_) | Pat::Str(_) | Pat::Range(..) => {}
    }
}

/// Is `x` (an instance `holds_unmarked_instance` found) given a read-only
/// plain view (what G4 marks; a writable one is U's or J's)?
fn unmarked_ro(x: &Type, d: &Defs) -> bool {
    let args = match x {
        Type::Struct(id) => d.structs.get(*id).and_then(|s| s.inst.as_ref()).map(|(_, a)| a.clone()),
        Type::Tagged(id) | Type::Enum(id) => d.enums.get(*id).and_then(|e| e.inst.as_ref()).map(|(_, a)| a.clone()),
        _ => None,
    };
    args.is_some_and(|a| a.iter().any(|y| ro_pva(y, d)))
}

/// Does a view of type `t` point at what holds a view (a `str` or a
/// view-like value): a view of a plain view, which G2e judges by origin?
fn view_of_view(t: &Type, d: &Defs) -> Option<Type> {
    match t {
        Type::Ptr(e, View::Mut | View::Const) | Type::Slice(e, View::Mut | View::Const) if **e == Type::Str || types::view_like(e, d) => Some((**e).clone()),
        _ => None,
    }
}

/// An element type concrete code may view (O3): a bare `str` (E3′
/// storage) or a held target (V-b1's and LT-S's held machinery).
fn viewable_elem(e: &Type, d: &Defs) -> bool {
    *e == Type::Str || types::held_target(e, d)
}

/// The element type of a sequence or owner `t` (through one view).
fn elem_of(t: &Type) -> Option<&Type> {
    match t {
        Type::Array(e, _) | Type::Slice(e, _) | Type::Dyn(e) => Some(e),
        Type::Ptr(x, _) => match &**x {
            Type::Array(e, _) | Type::Slice(e, _) | Type::Dyn(e) => Some(e),
            _ => None,
        },
        _ => None,
    }
}

/// G2a (plan §38.37.2, LD609, LD633): may concrete code form type `t`? A
/// view of a plain view only of a `str` or a held target; an owner's
/// element that holds views only a rule 1 element or a bare `str`; no
/// view under a raw pointer; no generic type of the program holding a
/// plain view (LT2u-b's G4). The reason, if not.
pub(crate) fn formable(t: &Type, d: &Defs, depth: usize) -> Option<String> {
    formable_in(t, d, depth, &mut Vec::new())
}

fn formable_in(t: &Type, d: &Defs, depth: usize, path: &mut Vec<Type>) -> Option<String> {
    // (Past the cap: not formable, the safe answer, BLOCKER 3 of the fix
    // round 2 check, whose `[dyn]` 17 deep around a marked `W<str>` was a
    // use after free under the old depth 16; the program is refused,
    // `too_deep`. A marked instance met again on its own path, one holding
    // itself, adds no reason the outer walk doesn't find: an exact cut.)
    if depth > types::TYPE_DEPTH_CAP {
        types::too_deep(t, d);
        return Some(format!("not yet: klc doesn't follow types nested this deep (`{}`)", types::shown_short(t, d)));
    }
    if let Some(x) = holds_unmarked_instance(t, d, 0) {
        if x == Type::Error {
            return Some(format!("not yet: klc doesn't follow types nested this deep (`{}`)", types::shown_short(t, d)));
        }
        return Some(format!("`{}` is a generic type of yours holding a plain view, which a later step takes (plan §38.37, LT2u-b)", types::type_name(&x, *d, types::Form::Shown)));
    }
    if path.contains(t) {
        return None;
    }
    path.push(t.clone());
    let r = formable_one(t, d, depth, path);
    path.pop();
    r
}

fn formable_one(t: &Type, d: &Defs, depth: usize, path: &mut Vec<Type>) -> Option<String> {
    match t {
        Type::Ptr(e, View::Mut | View::Const) | Type::Slice(e, View::Mut | View::Const) => {
            if **e != Type::Str && types::view_like(e, d) && !types::held_target(e, d) && !types::view_instance(e, d) {
                return Some(format!("what a pointer points to can't be a view ({})", types::type_name(e, *d, types::Form::Shown)));
            }
            formable_in(e, d, depth + 1, path)
        }
        Type::Ptr(e, View::Raw) | Type::Slice(e, View::Raw) => {
            if **e == Type::Str || types::view_like(e, d) || types::holds_held(e, d) {
                return Some(format!("a raw pointer can't point to what holds a view ({})", types::type_name(e, *d, types::Form::Shown)));
            }
            None
        }
        Type::Ptr(e, View::Own) | Type::Slice(e, View::Own) | Type::Array(e, _) | Type::Dyn(e) => {
            if **e != Type::Str && types::view_like(e, d) && !types::lts_elem(e, d) {
                return Some(format!("an owner's elements can't be views klc doesn't follow ({})", types::type_name(e, *d, types::Form::Shown)));
            }
            formable_in(e, d, depth + 1, path)
        }
        Type::Struct(id) if d.structs.get(*id).is_some_and(|s| s.tuple) => d.structs[*id].fields.iter().find_map(|(_, f)| formable_in(f, d, depth + 1, path)),
        // (A marked instance: the fields concrete code would declare, G4.)
        Type::Struct(id) if d.structs.get(*id).is_some_and(|s| s.inst.is_some()) && d.structs.is_views(*id) && !d.structs[*id].views => d.structs[*id].fields.iter().find_map(|(_, f)| formable_in(f, d, depth + 1, path)),
        Type::Tagged(id) if d.enums.get(*id).is_some_and(|e| e.inst.is_some()) && d.enums.is_views(*id) && !d.enums[*id].views => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter()).find_map(|f| formable_in(f, d, depth + 1, path)),
        Type::Tagged(id) => d.enums.get(*id).and_then(|e| e.generic.as_ref()).and_then(|(_, a)| a.iter().find_map(|x| formable_in(x, d, depth + 1, path))),
        // (A function type whose parameters or result hold a view: refused
        // in an instance, fail closed, MINOR 4 of the built review: its
        // callee's regions can't be said by a function type, LD36.)
        Type::Fn(ps, r) if ps.iter().chain(std::iter::once(&**r)).any(|x| holds_view(x, d)) => Some(format!("a function type in a template given a plain view can't take or return a view ({})", types::type_name(t, *d, types::Form::Shown))),
        _ => None,
    }
}

/// Does `t` hold a view (`str`, a view, a view struct or instance) at any
/// depth (a function type's too)?
fn holds_view(t: &Type, d: &Defs) -> bool {
    match t {
        Type::Str => true,
        Type::Fn(ps, r) => ps.iter().any(|x| holds_view(x, d)) || holds_view(r, d),
        _ => types::view_like(t, d),
    }
}

/// The instance checks' findings for one instance.
struct Shapes<'p> {
    prog: &'p Program,
    id: FuncId,
    bad: Vec<(Span, String)>,
}

impl<'p> Shapes<'p> {
    fn d(&self) -> Defs<'p> {
        self.prog.defs()
    }

    fn refuse(&mut self, at: Span, what: String) {
        // (Once per place, and each reason once per instance: a type's
        // reason would be told at every expression of it.)
        if !self.bad.iter().any(|(s, w)| *s == at || *w == what) {
            self.bad.push((at, what));
        }
    }

    fn shown(&self, t: &Type) -> String {
        types::type_name(t, self.d(), types::Form::Shown).to_string()
    }

    /// G2e's O3/O4/O6 for `&place` (and its D14 refusal).
    fn addr_ok(&self, place: &Expr) -> bool {
        let d = self.d();
        // O6: a place whose own type concrete code may view (check.rs's
        // `A::AddrOf` exemptions: a view struct, a view instance, a rule 1
        // owner), wherever it is.
        if types::view_struct(&place.ty, &d) || types::view_instance(&place.ty, &d) || types::lts_owner(&place.ty, &d) {
            return true;
        }
        match &place.kind {
            // O4: a reborrow `&*p` of a view (LT2u-0f, R4-1); O3: the whole
            // target of a `box`.
            H::Deref(p) => match &p.ty {
                Type::Ptr(_, View::Mut | View::Const) => true,
                Type::Ptr(x, View::Own) => viewable_elem(x, &d),
                _ => false,
            },
            // O3: an element of an owner or slice of `str`s or held targets.
            H::Index(b, _) => elem_of(&b.ty).is_some_and(|e| viewable_elem(e, &d)),
            _ => false,
        }
    }

    fn pat(&mut self, p: &Pat, at: Span) {
        let f = &self.prog.funcs[self.id];
        let d = self.d();
        match p {
            Pat::Bind(l, m) | Pat::At(l, m, _) => {
                let t = &f.locals[*l].ty;
                if let Some(e) = view_of_view(t, &d).filter(|_| matches!(m, crate::hir::BindMode::Address | crate::hir::BindMode::View)) {
                    // D1: a binding by address of a part holding a plain view
                    // (its own type not one concrete code may view: a view
                    // struct, a view instance, a rule 1 owner, O6) is
                    // refused; by view (an owner lent: a slice of a `[dyn]T`,
                    // a `box T`'s pointer) only of `str`s or held targets
                    // (O3). By value it copies a view already formed (O4).
                    let o6 = |x: &Type| types::view_struct(x, &d) || types::view_instance(x, &d) || types::lts_owner(x, &d);
                    let ok = match m {
                        crate::hir::BindMode::View => elem_of(t).map_or(viewable_elem(&e, &d), |x| viewable_elem(x, &d)),
                        _ => o6(&e),
                    };
                    if !ok {
                        let n = f.locals[*l].name.clone();
                        self.refuse(f.locals[*l].span, format!("`{n}` would be bound to a view of a part that holds a view ({}): concrete code binds it by value (plan §38.37, G2e, D1)", self.shown(&e)));
                    }
                }
                if let Pat::At(_, _, q) = p {
                    self.pat(q, at);
                }
            }
            Pat::Variant(_, ps) | Pat::Struct(ps) | Pat::Or(ps) => {
                for q in ps {
                    self.pat(q, at);
                }
            }
            Pat::Wild | Pat::Int(_) | Pat::Bool(_) | Pat::Str(_) | Pat::Range(..) => {}
        }
    }

    /// One node (no recursion: `walk_block` visits every node). Every kind
    /// is named: a new one fails to compile here (G2e, NIT R4-3).
    fn node(&mut self, e: &Expr) {
        types::set_site(e.span);
        let d = self.d();
        let prog = self.prog;
        match &e.kind {
            H::AddrOf(place) => {
                if let Some(x) = view_of_view(&e.ty, &d)
                    && !self.addr_ok(place)
                {
                    self.refuse(e.span, format!("can't take a pointer to this {}: it holds a view, so it is a view itself (plan §38.37, G2e)", self.shown(&place.ty).replace(&self.shown(&x), &self.shown(&x))));
                }
            }
            H::Slice(b, ..) => {
                if view_of_view(&e.ty, &d).is_some() && !elem_of(&b.ty).is_some_and(|x| viewable_elem(x, &d)) && !matches!(&b.ty, Type::Str) {
                    self.refuse(e.span, format!("a slice of this `{}` would view views klc doesn't follow: a view of it is a view of a view", self.shown(&b.ty)));
                }
            }
            H::Retype(x) => {
                if let Some(p) = view_of_view(&e.ty, &d) {
                    let ok = match &x.ty {
                        Type::Ptr(_, View::Own) | Type::Slice(_, View::Own) => viewable_elem(&p, &d) || elem_of(&e.ty).is_some_and(|y| viewable_elem(y, &d)),
                        Type::Ptr(_, View::Mut | View::Const) | Type::Slice(_, View::Mut | View::Const) => true,
                        _ => false,
                    };
                    if !ok {
                        self.refuse(e.span, format!("this `{}` would be lent as a view of a view (plan §38.37, G2e)", self.shown(&x.ty)));
                    }
                }
            }
            H::Match(_, arms) => {
                for a in arms {
                    for p in &a.pats {
                        self.pat(p, e.span);
                    }
                }
            }
            H::ForEachRef(l, seq, _, _) => {
                let f = &prog.funcs[self.id];
                if view_of_view(&f.locals[*l].ty, &d).is_some() && !elem_of(&seq.ty).is_some_and(|x| viewable_elem(x, &d)) {
                    self.refuse(e.span, format!("`for` would view each element, and an element of `{}` holds views: a view of it is a view of a view", self.shown(&seq.ty)));
                }
            }
            H::BoxNew(x) => {
                if x.ty == Type::Str || types::view_like(&x.ty, &d) {
                    self.refuse(e.span, format!("a `box` can't keep {}: it is or holds a view (plan §38.37, dyn_.rs's gate)", crate::names::a_code(&self.shown(&x.ty))));
                }
            }
            H::Unsize(x) => {
                let holds = |t: &Type| match t {
                    Type::Ptr(s, _) => **s == Type::Str || types::view_like(s, &d),
                    _ => false,
                };
                if holds(&x.ty) {
                    let ok = matches!(&e.ty, Type::DynPtr(_, View::Mut | View::Const)) && matches!(&x.ty, Type::Ptr(s, View::Mut | View::Const) if types::view_struct(s, &d));
                    if !ok {
                        self.refuse(e.span, format!("a trait object of `{}` would keep views klc can't follow (plan §38.37, LT-S's rule 2)", self.shown(&x.ty)));
                    }
                }
            }
            H::Cast(x) => {
                let raw = |t: &Type| matches!(t, Type::Ptr(_, View::Raw) | Type::Slice(_, View::Raw));
                if (raw(&e.ty) || raw(&x.ty)) && (formable(&e.ty, &d, 0).is_some() || types::view_like(&x.ty, &d) && !raw(&x.ty)) {
                    self.refuse(e.span, "a raw pointer can't be made to what holds a view (plan §38.37, LD71)".into());
                }
            }
            H::Alloc(_) => {
                if let Some(e2) = elem_of(&e.ty).cloned().or_else(|| if let Type::Ptr(x, _) = &e.ty { Some((**x).clone()) } else { None })
                    && (e2 == Type::Str || types::view_like(&e2, &d))
                {
                    self.refuse(e.span, format!("`alloc` can't make {}: a view has no zero value", crate::names::a_code(&self.shown(&e2))));
                }
            }
            H::Free(x) => {
                if types::view_like(&x.ty, &d) {
                    self.refuse(e.span, format!("cannot free {}: it holds views (plan §38.37)", crate::names::a_code(&self.shown(&x.ty))));
                }
            }
            H::Take(_) => {
                if e.ty == Type::Str || types::view_like(&e.ty, &d) {
                    self.refuse(e.span, format!("`take` can't empty this `{}`: a view has no zero value", self.shown(&e.ty)));
                }
            }
            H::StructLit(fs) => {
                // LD619: a closure capturing a view; LD615's boundary: one
                // returning a view.
                if types::is_closure(&e.ty, &d) {
                    if fs.iter().any(|(_, x)| x.ty == Type::Str || types::view_like(&x.ty, &d)) {
                        self.refuse(e.span, "not yet: a closure in a template given a plain view can't capture a view (plan §38.37, LD619)".into());
                    } else if types::closure_sig(&e.ty, &d).is_some_and(|(_, _, r)| r == Type::Str || types::view_like(&r, &d)) {
                        self.refuse(e.span, "a closure can't return a view in Kl yet (plan §38.37, LD615)".into());
                    }
                }
            }
            // G6′ (LD630): a function value of an instance given a plain view:
            // LD36's `'static` rule on its regions, F6's by signature.
            H::FuncRef(g, _) => {
                if prog.funcs[*g].inst.as_ref().is_some_and(|(_, ts)| ts.iter().any(|a| crate::check::plainargs::is_pva(a, &d))) {
                    let gf = &prog.funcs[*g];
                    let pts: Vec<Type> = gf.params.iter().map(|&p| gf.locals[p].ty.clone()).collect();
                    if pts.iter().any(|t| writable_dest(t, &d, 0)) {
                        self.refuse(e.span, format!("`{}` can't be a function value given a plain view: it may store through a parameter, which a function type can't say; call it directly", prog.msg_name(*g)));
                    } else if prog.regions_of(gf).is_some_and(|r| r.any_static()) {
                        self.refuse(e.span, format!("`{}` has a `'static` parameter, which a function type can't say: call it directly, or wrap it in a closure", prog.msg_name(*g)));
                    }
                }
            }
            // Device, atomic and register kinds (G2b): none may touch a view
            // (MINOR 4 of the built review; fail closed).
            H::WaitShared(x) | H::WaitPoll(x) | H::Atomic(_, x, _, _) | H::RegWrite(_, x) | H::RegCompound(_, _, x) => {
                let args: Vec<&Type> = match &e.kind {
                    H::Atomic(_, _, xs, _) => xs.iter().map(|y| &y.ty).collect(),
                    _ => Vec::new(),
                };
                // (Through the pointer an atomic or a wait is given.)
                let xt = match &x.ty {
                    Type::Ptr(p, _) => &**p,
                    t => t,
                };
                if holds_view(&e.ty, &d) || holds_view(xt, &d) || args.iter().any(|t| holds_view(t, &d)) {
                    self.refuse(e.span, "a device, atomic or register operation can't touch a view in a template given a plain view (plan §38.37, G2b)".into());
                }
            }
            H::RegRead(_) | H::RegWait(_) => {
                if holds_view(&e.ty, &d) {
                    self.refuse(e.span, "a register operation can't touch a view in a template given a plain view (plan §38.37, G2b)".into());
                }
            }
            // No view gate: reads, moves, calls (routed by G8), control,
            // and kinds that never touch a view.
            H::Int(_) | H::Float(_) | H::Bool(_) | H::Str(_) | H::Local(_) | H::Global(_) | H::IrqDisable | H::IrqRestore(_) | H::Null | H::Deref(_) | H::Drop(_) | H::Forget(_) | H::Temp(..) | H::MoveOut(_) | H::Cmp(..) | H::Swap(..) | H::Clone(_) | H::Append(..) | H::Reserve(..) | H::Panic(_) | H::EmptyGrowable | H::ArrayLit(_) | H::ArrayRepeat(..) | H::Unary(..) | H::Binary(..) | H::LayoutOf(..) | H::AssocConst(..) | H::Call(..) | H::CallIndirect(..) | H::Variant(..) | H::Print(..) | H::Field(..) | H::Index(..) | H::Len(_) | H::Cap(_) | H::If(..) | H::While(..) | H::Loop(_) | H::ForRange(..) | H::ForEach(..) | H::Block(_) | H::Return(..) | H::Break(..) | H::Continue(..) | H::Equal(..) | H::FloatOp(..) | H::DynCall(..) | H::Order(..) => {}
        }
        if let Some(why) = formable(&e.ty, &d, 0) {
            self.refuse(e.span, why);
        }
    }
}

/// G8's arm 2 (plan §38.37.13, LD648 as built): a call inside an admitted
/// instance into LT2's audited set, given a plain view, replays LT2's
/// admission: the listed parameters, R1 and R6, R3′, `iter()`'s slice
/// check (LD241). R9's positions are refused here (as built: a cost; LT2's
/// in-place walk isn't replayed on instances' closures). The reason, if
/// refused.
fn set_call(prog: &Program, callee: FuncId) -> Option<Option<String>> {
    use crate::check::plainargs as pa;
    let d = prog.defs();
    let (tm, targs) = prog.funcs[callee].inst.as_ref()?;
    let ident = pa::identity(&prog.funcs[*tm].name, &d)?;
    let listed = pa::admits(&ident)?;
    let tps = &prog.funcs[*tm].tparams;
    if !targs.iter().any(|a| pa::is_pva(a, &d)) {
        return None;
    }
    let what = prog.msg_name(*tm);
    for (q, a) in tps.iter().zip(targs) {
        if !pa::is_pva(a, &d) {
            continue;
        }
        let qn = &prog.params[*q].name;
        if !listed.contains(&qn.as_str()) {
            return Some(Some(format!("not yet: `{what}` takes no plain view for `{qn}` (`{}`) (plan §38.29.12.1)", types::type_name(a, d, types::Form::Shown))));
        }
        match pa::refusal(a, &d) {
            Some("writable") => return Some(Some(format!("`{}` holds a writable view: it can't be a type argument yet", types::type_name(a, d, types::Form::Shown)))),
            Some(_) => return Some(Some(format!("`{}` holds a view and runs drop code: it can't go through an adapter yet", types::type_name(a, d, types::Form::Shown)))),
            None => {}
        }
        if ident == "$iter.iter_of" && !viewable_elem(a, &d) {
            return Some(Some(format!("`iter()` would view each element, and an element `{}` holds views: a view of it is a view of a view", types::type_name(a, d, types::Form::Shown))));
        }
    }
    if let Some(o) = pa::hidden_owner(&prog.funcs[callee].ret, &d) {
        return Some(Some(format!("`{what}` would put views in `{}`, whose elements klc reads as static or untracked", types::type_name(&o, d, types::Form::Shown))));
    }
    if pa::R9_POSITIONS.iter().any(|(p, _)| *p == ident) {
        return Some(Some(format!("not yet: `{what}` hands its function a view of a plain view inside a template given one (plan §38.37, LD648 as built)")));
    }
    Some(None)
}

/// G2 (plan §38.37.2): the instances `ids`, each given a plain view, checked
/// as concrete code: their types (G2a) and views of views (G2e), their
/// calls into LT2's set (G8's arm 2), then own.rs and borrow.rs against
/// their regions (`inst_regions`). Errors carry `chain`'s notes.
pub fn check_instances(prog: &mut Program, ids: &[FuncId], lt2_reached: &std::collections::HashSet<FuncId>, chain: &dyn Fn(&Program, FuncId, Diag) -> Diag, diags: &mut Diags) {
    // (A fresh call id for each set call recorded, above every id the
    // checker gave: its counter, NIT 2 of the built review.)
    let mut next = prog.last_call_id;
    // G4: the generic types an admitted instance forms, marked.
    {
        let d = prog.defs();
        for &id in ids {
            for l in &prog.funcs[id].locals {
                mark(&l.ty, &d, 0);
            }
            mark(&prog.funcs[id].ret, &d, 0);
            crate::own::walk_block(&prog.funcs[id].body, &mut |e| mark(&e.ty, &d, 0), &mut |_| {});
        }
    }
    let mut errs: Vec<(FuncId, Span, String)> = Vec::new();
    for &id in ids {
        let mut sh = Shapes { prog, id, bad: Vec::new() };
        for l in &prog.funcs[id].locals {
            if let Some(why) = formable(&l.ty, &prog.defs(), 0) {
                sh.refuse(l.span, why);
            }
        }
        crate::own::walk_block(&prog.funcs[id].body, &mut |e| sh.node(e), &mut |_| {});
        for (s, w) in sh.bad {
            errs.push((id, s, w));
        }
    }
    // LD636: an instance a call of klc's library reaches (its caller routes
    // no flow) may store only through a lone `var self`.
    for &id in ids.iter().filter(|i| lt2_reached.contains(i)) {
        let f = &prog.funcs[id];
        let d = prog.defs();
        let ws: Vec<usize> = (0..f.params.len()).filter(|&k| writable_dest(&f.locals[f.params[k]].ty, &d, 0)).collect();
        let lone_self = ws == [0] && f.locals[f.params[0]].name == "self" && f.params.iter().skip(1).all(|&p| !types::view_like(&f.locals[p].ty, &d));
        if !ws.is_empty() && !lone_self {
            let n = f.locals[f.params[ws[0]]].name.clone();
            errs.push((id, f.span, format!("not yet: `{}` is reached through klc's library, which routes no store, and it may store through `{n}` (plan §38.37, LD636)", prog.msg_name(id))));
        }
    }
    // G8's arm 2: recorded per instance (a fresh id on the call).
    let mut fresh: Vec<crate::hir::CallId> = Vec::new();
    for &id in ids {
        let mut body = std::mem::replace(&mut prog.funcs[id].body, Block::new(Vec::new(), None, Type::Unit));
        crate::mono::walk_block_mut(&mut body, &mut |e| {
            let (H::Call(g, _, _, c) | H::DynCall(g, _, _, c)) = &mut e.kind else { return };
            match set_call(prog, *g) {
                Some(None) => {
                    next += 1;
                    *c = crate::hir::CallId(next);
                    fresh.push(*c);
                }
                Some(Some(why)) => errs.push((id, e.span, why)),
                None => {}
            }
        });
        prog.funcs[id].body = body;
    }
    prog.admitted.calls.extend(fresh);
    prog.last_call_id = next;
    if cfg!(debug_assertions) {
        assert_routed(prog, ids, diags);
    }
    if !errs.is_empty() {
        // (A template's place told once, whichever of its instances found it.)
        let mut told: Vec<(Span, String)> = Vec::new();
        for (id, s, w) in errs {
            if told.contains(&(s, w.clone())) {
                continue;
            }
            told.push((s, w.clone()));
            diags.push(chain(prog, id, Diag::error(s, w)));
        }
        return;
    }
    // G2c and G2d: own.rs and borrow.rs, as on concrete code.
    let mut inner = Diags::default();
    crate::own::check_funcs(prog, ids, &mut inner);
    if !inner.has_errors() {
        let _ = crate::borrow::check_funcs(prog, ids, &mut inner);
    }
    for e in inner.list {
        // (The instance whose template's body holds the error.)
        let at = ids.iter().copied().find(|&i| {
            let f = &prog.funcs[i];
            f.span.lo <= e.span.lo && e.span.hi <= f.end.hi.max(f.span.hi)
        });
        match at {
            Some(i) if !e.warning => diags.push(chain(prog, i, e)),
            _ if !e.warning => diags.push(e),
            _ => {}
        }
    }
}

/// Debug builds (milestone LT2u, the active-record check): every call of a
/// program's template with a plain view type argument, and every such
/// function value, has its `Own` record (or LT2's, or one of U's
/// exemptions'). Reported as a klc bug.
pub fn assert_own_recorded(prog: &Program, diags: &mut Diags) {
    let d = prog.defs();
    // (LD639, B2 of the built review: what concrete code takes out of a
    // type LT2u marked, by a field, an element, a pointer or a pattern, and
    // what a generic literal or an `Own` call forms, holds no unmarked
    // instance given a read-only plain view; own.rs and borrow.rs run next.
    // A type main forms through a projection, `Mine<I, I.Item>` at `I =
    // IntoIter<str>`, holds only static strs and isn't LT2u's: not judged.)
    for f in prog.funcs.iter().filter(|f| f.tparams.is_empty()) {
        let mut told = false;
        let mut check = |t: &Type, at: Span| {
            if !told && let Some(x) = holds_unmarked_instance(t, &d, 0).filter(|x| unmarked_ro(x, &d)) {
                told = true;
                diags.push(Diag::error(at, format!("klc bug: `{}` holds a plain view and isn't marked a view struct (plan §38.37, G4, LD639)", types::type_name(&x, d, types::Form::Shown))));
            }
        };
        crate::own::walk_block(
            &f.body,
            &mut |e| match &e.kind {
                H::Field(b, _) | H::Index(b, _) | H::Deref(b) | H::MoveOut(b) if holds_marked(&b.ty, &d, 0) => check(&e.ty, e.span),
                H::StructLit(_) | H::Variant(..) => check(&e.ty, e.span),
                H::Call(.., c) if prog.admitted.own(*c) => check(&e.ty, e.span),
                H::Match(x, arms) if holds_marked(&x.ty, &d, 0) => {
                    for a in arms {
                        for p in &a.pats {
                            pat_locals(p, &mut |l| check(&f.locals[l].ty, f.locals[l].span));
                        }
                    }
                }
                _ => {}
            },
            &mut |_| {},
        );
    }
    for f in &prog.funcs {
        crate::own::walk_block(
            &f.body,
            &mut |e| {
                let (g, targs, ok) = match &e.kind {
                    H::Call(g, targs, _, c) => (*g, targs, prog.admitted.own(*c) || prog.admitted.call(*c) || prog.admitted.exempt.contains(c)),
                    H::FuncRef(g, targs) => (*g, targs, prog.admitted.own_values.contains(&(*g, targs.clone()))),
                    _ => return,
                };
                let lib = lib_template(prog, g);
                if ok || lib || targs.is_empty() || targs.iter().any(|a| types::has_param(a, &d)) {
                    return;
                }
                if targs.iter().any(|a| ro_pva(a, &d)) {
                    diags.push(Diag::error(e.span, format!("klc bug: a call or value of `{}` with a plain view type argument has no record (plan §38.37, G1)", prog.msg_name(g))));
                }
            },
            &mut |_| {},
        );
    }
}

/// Debug builds (G8's klc-bug arm, LD649): every call inside an admitted
/// instance of an instance given a plain view is routed by one of G8's
/// arms: a checked instance's regions (arm 3), LT2's record (arm 2), or the
/// backstop's refusal (klc's other templates).
fn assert_routed(prog: &Program, ids: &[FuncId], diags: &mut Diags) {
    let d = prog.defs();
    for &id in ids {
        crate::own::walk_block(
            &prog.funcs[id].body,
            &mut |e| {
                let (H::Call(g, _, _, c) | H::DynCall(g, _, _, c)) = &e.kind else { return };
                let Some((tm, targs)) = &prog.funcs[*g].inst else { return };
                if !targs.iter().any(|a| crate::check::plainargs::is_pva(a, &d)) {
                    return;
                }
                let lib = lib_template(prog, *tm);
                if !(prog.own_instances.contains(g) || prog.admitted.call(*c) || lib) {
                    diags.push(Diag::error(e.span, format!("klc bug: a call of `{}` inside `{}` is routed by none of G8's arms (plan §38.37, LD649)", prog.msg_name(*g), prog.msg_name(id))));
                }
            },
            &mut |_| {},
        );
    }
}
