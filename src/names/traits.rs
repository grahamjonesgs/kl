//! Traits and their implementations at the top level (milestone W, plan
//! §25.2–§25.7, §25.11): the trait table (the prelude's nine first), the
//! trait methods' functions, the `impl`s (their heads, the orphan rule,
//! overlap, the built-in methods' names, the methods against the trait's)
//! and the derives.

use super::*;
use crate::types::{Head, ImplDef, TraitDef, TraitId, TraitMethod};

/// What a function is to a trait (milestone W).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraitFn {
    /// A trait's method, its declaration (a template over `Self`, with the
    /// provided body if it has one): the trait and the method's index.
    Decl(TraitId, usize),
    /// A function an `impl` writes: the `impl` (index into
    /// `Traits::impls`) and the trait's method (its index; `usize::MAX`
    /// for one the trait doesn't have, reported).
    Impl(usize, usize),
}

impl Globals {
    /// The trait named `n` where code at `at` names it (a bound, a
    /// supertrait, an `impl`'s header, `Trait.m`): the module's own, one
    /// brought in, `m.Shape`, else the prelude's (lowest priority, plan
    /// §25.3).
    pub fn trait_named(&self, n: &str, at: Span) -> Option<TraitId> {
        let key = self.key(n, at);
        if let Some(&t) = self.trait_ids.get(key.as_ref()) {
            return Some(t);
        }
        // A name of U's bounds is the prelude's trait even where the
        // program has an item so named, which is refused (`reserved_names`),
        // as U's bound was (milestone W's review, R6: no cascade).
        let reserved = crate::types::Bound::from_name(n).is_some();
        if n.contains('.') || (self.mods.hides_prelude(self.mods.at(at.lo), n) && !reserved) {
            return None;
        }
        self.trait_ids.get(&format!("{}.{n}", crate::modules::PRELUDE)).copied()
    }

    /// The trait's name as users see it.
    pub fn trait_name(&self, t: TraitId) -> String {
        self.traits.name(t)
    }

    /// The trait `n` names at `at` for a bound or a supertrait, reported
    /// when it isn't one (`what`: "bound", "supertrait").
    pub(super) fn trait_ref(&self, id: &ast::Ident, what: &str, diags: &mut Diags) -> Option<TraitId> {
        let n = &id.name;
        if let Some(t) = self.trait_named(n, id.span) {
            // (The prelude's as U's bounds were, for the editor.)
            crate::ide::use_(id.span, if t.prelude() { crate::ide::Def::Builtin(t.name()) } else { crate::ide::Def::Trait(t) });
            return Some(t);
        }
        let key = self.key(n, id.span);
        let k = key.as_ref();
        if self.broken.iter().any(|b| b == k) {
            return None;
        }
        let kind = if self.struct_ids.contains_key(k) {
            Some("a struct")
        } else if self.enum_ids.contains_key(k) {
            Some("an enum")
        } else if self.func_ids.contains_key(k) {
            Some("a function")
        } else if self.global_ids.contains_key(k) {
            Some("a variable")
        } else if self.device_ids.contains_key(n) {
            Some("a device")
        } else {
            None
        };
        let d = match kind {
            Some(kind) => Diag::error(id.span, format!("`{n}` is {kind}, not a trait")).note(None, format!("a {what} is a trait")),
            None => match self.module_note(n, id.span, "trait") {
                Some(d) => d,
                None => {
                    let seen = self.traits_seen(id.span);
                    let mut d = Diag::error(id.span, format!("unknown {what} `{n}`")).note(None, format!("a {what} is a trait: one of the prelude's (`Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Debug`, `Display`) or one this file declares or brings in"));
                    d = d.did_you_mean(n, id.span, seen.iter().map(String::as_str).filter(|x| *x != "Drop"));
                    d
                }
            },
        };
        diags.push(d);
        None
    }

    /// The traits code at `at` sees, by the names it writes them with.
    pub fn traits_seen(&self, at: Span) -> Vec<String> {
        let mut out = self.names_seen(at, self.trait_ids.keys().filter(|k| !k.starts_with('$')));
        let m = self.mods.at(at.lo);
        for t in TraitId::PRELUDE {
            if !self.mods.hides_prelude(m, t.name()) {
                out.push(t.name().to_string());
            }
        }
        out.sort();
        out.dedup();
        out
    }

}

/// The traits (step 1t, before the functions' names): registered, the
/// prelude's nine first (ids 0 to 8, whatever the module order), each
/// with its `Self`; then their supertraits, without cycles, and each
/// `Self`'s bounds.
pub(super) fn collect_traits(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    let prelude = format!("{}.", crate::modules::PRELUDE);
    let mut decls: Vec<&ast::TraitDecl> = Vec::new();
    for want in TraitId::PRELUDE {
        let key = format!("{prelude}{}", want.name());
        if let Some(t) = module.items.iter().find_map(|i| match i {
            Item::Trait(t) if t.name.name == key => Some(t),
            _ => None,
        }) {
            decls.push(t);
        }
    }
    assert_eq!(decls.len(), TraitId::PRELUDE.len(), "lib/prelude.kl declares the prelude's nine traits");
    for item in &module.items {
        if let Item::Trait(t) = item
            && !decls.iter().any(|d| std::ptr::eq(*d, t))
        {
            decls.push(t);
        }
    }
    let mut registered: Vec<(TraitId, &ast::TraitDecl)> = Vec::new();
    for t in decls {
        let n = &t.name.name;
        if is_builtin_type(bare(n)) {
            diags.error(t.name.span, format!("`{}` is a built-in type and can't name a trait", bare(n)));
            g.broken.push(n.clone());
            continue;
        }
        if let Some(prev) = g.type_span(n) {
            diags.push(twice(module, t.name.span, prev, n, format!("`{n}` is already the name of a type or device"), "defined here"));
            g.broken.push(n.clone());
            continue;
        }
        if let Some(&prev) = g.trait_ids.get(n) {
            diags.push(Diag::error(t.name.span, format!("trait `{}` is defined twice", crate::modules::shown_key(n))).note(Some(g.traits.defs[prev.0].span), "first defined here"));
            continue;
        }
        let tid = TraitId(g.traits.defs.len());
        let self_param = g.params.len();
        g.params.push(ParamDef::new("Self".into(), vec![tid], Bounds::default(), t.name.span, t.name.span, ParamOf::Trait(tid)));
        g.trait_ids.insert(n.clone(), tid);
        let module_id = g.mods.at(t.name.span.lo);
        // Its type parameters (milestone I): U's rules for their names, and
        // none an associated type's.
        let mut params = Vec::new();
        for tp in &t.params {
            let pn = &tp.name.name;
            let bad = if pn == "Self" || pn == "self" {
                Some("it names the type implementing the trait".to_string())
            } else if is_builtin_type(pn) || crate::types::BuiltinStruct::from_name(pn).is_some() {
                Some("it is a built-in type".to_string())
            } else if t.params.iter().take_while(|x| !std::ptr::eq(*x, tp)).any(|x| x.name.name == *pn) {
                Some("the trait has a parameter of that name already".to_string())
            } else if t.assoc.iter().any(|a| a.name.name == *pn) {
                Some("the trait has an associated type of that name".to_string())
            } else {
                None
            };
            if let Some(why) = bad {
                diags.push(Diag::error(tp.name.span, format!("`{pn}` can't name a trait's type parameter: {why}")).help("pick another name"));
            }
            params.push(g.params.len());
            g.params.push(ParamDef::new(pn.clone(), Vec::new(), Bounds::default(), tp.name.span, tp.name.span, ParamOf::TraitParam(tid)));
        }
        let assoc = t.assoc.iter().map(|a| crate::types::AssocType { name: a.name.name.clone(), span: a.name.span, bounds: Vec::new() }).collect();
        let consts = t.consts.iter().map(|c| crate::types::AssocConst { name: c.name.name.clone(), span: c.name.span, ty: Type::Error, default: None }).collect();
        g.traits.defs.push(TraitDef {
            name: n.clone(),
            public: t.public,
            span: t.name.span,
            module: module_id,
            supers: Vec::new(),
            methods: Vec::new(),
            self_param,
            view_targets: Vec::new(),
            defaults: vec![None; params.len()],
            params,
            super_insts: Vec::new(),
            assoc,
            consts,
            head: match g.lt_cuts.iter().find(|(lo, _)| *lo == t.name.span.lo) {
                Some(x) => x.1,
                None => Span { lo: t.name.span.hi, hi: t.name.span.hi },
            },
        });
        // For the editor (milestone I): the declarations of its associated
        // items.
        for (k, a) in t.assoc.iter().enumerate() {
            crate::ide::use_(a.name.span, crate::ide::Def::AssocType(tid, k));
        }
        for (k, c) in t.consts.iter().enumerate() {
            crate::ide::use_(c.name.span, crate::ide::Def::AssocConst(tid, k));
        }
        registered.push((tid, t));
    }
    // Supertraits.
    for (tid, t) in &registered {
        let mut supers = Vec::new();
        for s in &t.supers {
            let Some(st) = g.trait_ref(&s.name, "supertrait", diags) else { continue };
            if st == TraitId::Drop {
                diags.push(drop_bound(s.span, "a supertrait"));
                continue;
            }
            if supers.contains(&st) && s.args.is_empty() {
                diags.push(Diag::error(s.span, format!("`{}` is a supertrait twice", s.name.name)));
                continue;
            }
            if !supers.contains(&st) {
                supers.push(st);
            }
        }
        g.traits.defs[tid.0].supers = supers;
    }
    // A trait can't be its own supertrait, through others or not.
    for (tid, t) in &registered {
        let mut stack = g.traits.defs[tid.0].supers.clone();
        let mut seen: Vec<TraitId> = Vec::new();
        let mut cycle = false;
        while let Some(x) = stack.pop() {
            if x == *tid {
                cycle = true;
                break;
            }
            if !seen.contains(&x) {
                seen.push(x);
                stack.extend(g.traits.defs[x.0].supers.iter().copied());
            }
        }
        if cycle {
            diags.push(
                Diag::error(t.name.span, format!("trait `{}` is its own supertrait", crate::modules::shown_key(&t.name.name)))
                    .note(None, "a type implementing it would have to implement it first: supertraits can't go round in a cycle"),
            );
            g.traits.defs[tid.0].supers.clear();
        }
    }
    // Each trait's `Self`: bounded by the trait and its supertraits.
    for (tid, _) in &registered {
        let p = g.traits.defs[tid.0].self_param;
        g.params[p].bounds = Bounds::default().with_supers(*tid, &g.traits);
    }
}

/// A bound or supertrait naming `Drop` (plan §25.2).
#[track_caller]
pub(super) fn drop_bound(at: Span, what: &str) -> Diag {
    Diag::error(at, format!("`Drop` can't be {what}"))
        .note(None, "every type can be given to `drop`; `Drop` only adds cleanup, so a bound on it says nothing")
}

/// The `impl`s (step 1b): each registered with its parameters and trait
/// (its head comes in step 4, `impl_heads`), keyed by its `ImplDecl::id`.
pub(super) fn collect_impls(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    for item in &module.items {
        let Item::Impl(i) = item else { continue };
        let idx = g.traits.impls.len();
        let params = declare_params(g, &i.generics, ParamOf::TraitImpl(idx), None, diags);
        let trait_ = g.trait_ref(&i.trait_.name, "trait", diags);
        let methods = Vec::new();
        g.impl_ids.insert(i.id, idx);
        g.traits.impls.push(ImplDef {
            trait_: trait_.unwrap_or(TraitId(usize::MAX)),
            head: Head::Bool,
            ty: Type::Error,
            params,
            methods,
            module: g.mods.at(i.span.lo),
            span: i.span,
            trait_span: i.trait_.name.span,
            derived: false,
            key: i.id,
            trait_args: Vec::new(),
            assoc: Vec::new(),
            consts: Vec::new(),
            wheres: Vec::new(),
            library: g.mods.list[g.mods.at(i.span.lo)].builtin,
        });
    }
}

/// A function of a `trait` (step 1b): registered as the trait's method,
/// a template whose first type parameter is `Self`.
pub(super) fn trait_method(g: &mut Globals, f: &ast::FnDecl, md: &ast::MethodDecl, provided: bool, diags: &mut Diags) {
    let key = f.name.name.clone();
    let (tkey, name) = key.rsplit_once("::").map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
    let Some(&tid) = g.trait_ids.get(&tkey) else {
        g.broken.push(key);
        return;
    };
    if let Some(prev) = g.traits.defs[tid.0].methods.iter().find(|m| m.name == name) {
        diags.push(
            Diag::error(f.name.span, format!("trait `{}` has two methods named `{name}`", crate::modules::shown_key(&tkey)))
                .note(Some(g.funcs[prev.func].span), "the first is here"),
        );
        return;
    }
    let id = g.funcs.len();
    let self_param = g.traits.defs[tid.0].self_param;
    // `Self`, the trait's parameters (milestone I), then its own.
    let mut generics = vec![self_param];
    generics.extend(g.traits.defs[tid.0].params.iter().copied());
    let k = generics.len();
    generics.extend(declare_params(g, &f.generics, ParamOf::Func(id), None, diags));
    if let Some(c) = g.traits.defs[tid.0].consts.iter().find(|c| c.name == name) {
        diags.push(Diag::error(f.name.span, format!("trait `{}` has a constant and a function named `{name}`", crate::modules::shown_key(&tkey))).note(Some(c.span), "the constant is here"));
    }
    let idx = g.traits.defs[tid.0].methods.len();
    g.traits.defs[tid.0].methods.push(TraitMethod { name: name.clone(), func: id, provided, recv: md.recv.is_some(), dispatch: crate::types::Dispatch::Unknown });
    g.func_ids.insert(key.clone(), id);
    g.funcs.push(FnSig {
                regions: None,
        key,
        params: Vec::new(),
        param_names: f.params.iter().map(|p| p.name.name.clone()).collect(),
        ret: Type::Error,
        span: f.name.span,
        abi: f.abi,
        unsafe_: false,
        variadic: false,
        method: None,
        test: false,
        generics,
        impl_generics: k,
        trait_fn: Some(TraitFn::Decl(tid, idx)),
        recv: md.recv.map(|(r, _)| r),
        wheres: Vec::new(),
        local_bounds: Vec::new(),
        local_assumptions: Vec::new(),
                t_outlives: Vec::new(),
    });
}

/// A function of a trait's `impl` (step 1b): keyed `impl#N::m`, its
/// generics the `impl`'s then its own; matched to the trait's method in
/// `impl_methods`.
pub(super) fn impl_method(g: &mut Globals, f: &ast::FnDecl, md: &ast::MethodDecl, id_of_impl: u32, diags: &mut Diags) {
    let key = f.name.name.clone();
    let Some(&idx) = g.impl_ids.get(&id_of_impl) else {
        g.broken.push(key);
        return;
    };
    if let Some(&prev) = g.func_ids.get(&key) {
        diags.push(Diag::error(f.name.span, format!("this `impl` has two functions named `{}`", f.name.name.rsplit("::").next().unwrap_or(""))).note(Some(g.funcs[prev].span), "the first is here"));
        return;
    }
    if let ast::FnAbi::Extern(at) | ast::FnAbi::Export(at) = f.abi {
        diags.push(Diag::error(at, "a trait's method can't be `extern` or `export`: C names its functions by plain names").help("declare the C function outside the `impl`, and call it from the method"));
        g.broken.push(key);
        return;
    }
    if let Some(at) = f.unsafe_ {
        diags.push(Diag::error(at, "a trait's method can't be `unsafe` (Kl has no `unsafe fn` in traits)").help("make the method safe, with an `unsafe` block inside"));
    }
    let id = g.funcs.len();
    let mut generics = g.traits.impls[idx].params.clone();
    let k = generics.len();
    generics.extend(declare_params(g, &f.generics, ParamOf::Func(id), None, diags));
    g.func_ids.insert(key.clone(), id);
    g.funcs.push(FnSig {
                regions: None,
        key,
        params: Vec::new(),
        param_names: f.params.iter().map(|p| p.name.name.clone()).collect(),
        ret: Type::Error,
        span: f.name.span,
        abi: f.abi,
        unsafe_: false,
        variadic: false,
        method: None,
        test: false,
        generics,
        impl_generics: k,
        trait_fn: Some(TraitFn::Impl(idx, usize::MAX)),
        recv: md.recv.map(|(r, _)| r),
        wheres: Vec::new(),
        local_bounds: Vec::new(),
        local_assumptions: Vec::new(),
                t_outlives: Vec::new(),
    });
}

/// Each `impl`'s functions matched to its trait's methods by name (after
/// step 1b): one the trait doesn't have is reported, as are required
/// methods the `impl` doesn't write (with the fix that writes them).
pub(super) fn impl_methods(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    for item in &module.items {
        let Item::Impl(i) = item else { continue };
        let Some(&idx) = g.impl_ids.get(&i.id) else { continue };
        let tid = g.traits.impls[idx].trait_;
        if tid.0 == usize::MAX {
            continue;
        }
        let tname = g.trait_name(tid);
        let n = g.traits.defs[tid.0].methods.len();
        g.traits.impls[idx].methods = vec![None; n];
        for m in &i.methods {
            let key = format!("impl#{}::{}", i.id, m.name);
            let Some(&fid) = g.func_ids.get(&key) else { continue };
            if g.funcs[fid].span != m.span {
                continue;
            }
            match g.traits.defs[tid.0].methods.iter().position(|x| x.name == m.name) {
                Some(mi) => {
                    g.funcs[fid].trait_fn = Some(TraitFn::Impl(idx, mi));
                    g.traits.impls[idx].methods[mi] = Some(fid);
                }
                None => {
                    let names: Vec<String> = g.traits.defs[tid.0].methods.iter().map(|x| x.name.clone()).collect();
                    let mut d = Diag::error(m.span, format!("`{}` isn't a method of trait `{tname}`", m.name));
                    d = if names.is_empty() { d.note(None, format!("`{tname}` has no methods")) } else { d.note(None, format!("its methods are: {}", names.join(", "))) };
                    d = d.note(None, "a trait's `impl` holds only the trait's methods; write other functions in an `impl` of the type itself, or outside");
                    diags.push(d.did_you_mean(&m.name, m.span, names.iter().map(String::as_str)));
                    g.broken.push(key);
                }
            }
        }
        // The required methods it doesn't write: reported by check.rs
        // (`missing_methods`), which has the text for the fix.
        let missing: Vec<usize> = g.traits.defs[tid.0].methods.iter().enumerate().filter(|(mi, x)| !x.provided && g.traits.impls[idx].methods[*mi].is_none()).map(|(mi, _)| mi).collect();
        if !missing.is_empty() {
            g.missing.push((idx, missing));
        }
    }
}

/// The `impl`s missing required methods (from check.rs, once the source
/// texts are known): reported, with the fix that writes them.
pub fn missing_methods(g: &Globals, diags: &mut Diags) {
    for (idx, missing) in &g.missing {
        let im = &g.traits.impls[*idx];
        if im.trait_.0 == usize::MAX {
            continue;
        }
        let tid = im.trait_;
        let tname = g.trait_name(tid);
        let names: Vec<String> = missing.iter().map(|&mi| format!("`{}`", g.traits.defs[tid.0].methods[mi].name)).collect();
        let s = if missing.len() == 1 { "" } else { "s" };
        // The fix: the signatures, each type as the `impl`'s module names
        // it, with a body that panics, before the `impl`'s closing `}` (on
        // a line of their own); a `use` for a module the types need (klc's
        // `cmp` for `cmp.Ordering`).
        let m = g.mods.at(im.span.lo);
        let mut needs: Vec<String> = Vec::new();
        let text: Vec<String> = missing
            .iter()
            .map(|&mi| {
                let f = &g.funcs[g.traits.defs[tid.0].methods[mi].func];
                // (The trait's arguments substituted: T6.)
                let (params, ret) = impl_method_types(&g.defs(), *idx, &f.params, &f.ret);
                let parts = MethodParts { params: &params, ret: &ret, ..MethodParts::of(f, &g.traits.defs[tid.0].methods[mi].name) };
                let (decl, more) = method_decl_in(&g.defs(), &g.mods, &parts, m);
                needs.extend(more);
                format!("    {decl} {{\n        panic(\"not implemented\");\n    }}\n")
            })
            .collect();
        let close = Span { lo: im.span.hi - 1, hi: im.span.hi - 1 };
        let line = g.text_before(close.lo).rsplit('\n').next().unwrap_or("");
        let lead = if line.trim().is_empty() { "" } else { "\n" };
        let mut edits = vec![(close, format!("{lead}{}", text.join("")))];
        needs.sort();
        needs.dedup();
        for u in needs {
            let at = Span { lo: g.mods.list[m].base, hi: g.mods.list[m].base };
            edits.insert(0, (at, format!("use {u};\n")));
        }
        let d = Diag::error(im.trait_span, format!("`impl {tname}` is missing the method{s} {}", names.join(", ")))
            .note(Some(g.traits.defs[tid.0].span), format!("trait `{tname}` is declared here"))
            .help(format!("implement the missing method{s}"))
            .fix(format!("implement the missing method{s}"), edits);
        diags.push(d);
    }
}

/// The fix of `impl Into<W> for S` (and `TryInto`), added to the error
/// `impl_rules` reported once the source texts are known (milestone I,
/// plan §28.4; the verification's MINOR 6): `impl From<S> for W`, its
/// `into` written as `fn from(value: S)`, `self` in the body `value` and
/// `Self` (which meant `S`) `S` (rust-analyzer's `convert_into_to_from`).
pub fn into_fixes(g: &Globals, module: &ast::Module, diags: &mut Diags) {
    let l = &g.traits.lang;
    for item in &module.items {
        let ast::Item::Impl(i) = item else { continue };
        let Some(tid) = g.trait_named(&i.trait_.name.name, i.trait_.name.span) else { continue };
        let (from, m_old, m_new) = if l.into == Some(tid) {
            ("From", "into", "from")
        } else if l.try_into == Some(tid) {
            ("TryFrom", "try_into", "try_from")
        } else {
            continue;
        };
        let word = impl_word(i.span);
        let Some(k) = diags.list.iter().position(|d| d.span == word && d.msg.contains("isn't implemented: implement")) else { continue };
        let (Some(tt), Some(ht)) = (i.trait_.args.first().and_then(|a| g.text_of(a.span)), g.text_of(i.head.span)) else { continue };
        let mut edits = vec![(Span { lo: i.trait_.span.lo, hi: i.head.span.hi }, format!("{from}<{ht}> for {tt}"))];
        let mut whole = true;
        for it in &module.items {
            let ast::Item::Fn(f) = it else { continue };
            let Some(md) = &f.method else { continue };
            if !matches!(md.trait_, Some(ast::TraitPart::Impl { id }) if id == i.id) {
                continue;
            }
            let short = f.name.name.rsplit("::").next().unwrap_or(&f.name.name);
            let Some((_, rspan)) = md.recv.filter(|(r, _)| *r == ast::Recv::Value).filter(|_| short == m_old) else {
                whole = false;
                continue;
            };
            let name_span = Span { lo: f.name.span.hi - m_old.len() as u32, hi: f.name.span.hi };
            edits.push((name_span, m_new.to_string()));
            edits.push((rspan, format!("value: {ht}")));
            // The body's `self` and `Self`, by its tokens.
            let Some(body) = g.text_of(f.body.span) else {
                whole = false;
                continue;
            };
            let mut quiet = Diags::default();
            for t in crate::lexer::lex(&body, f.body.span.lo as usize, &mut quiet) {
                match &t.tok {
                    crate::lexer::Tok::Ident(w) if w == "self" => edits.push((t.span, "value".into())),
                    crate::lexer::Tok::Ident(w) if w == "Self" => edits.push((t.span, ht.clone())),
                    _ => {}
                }
            }
        }
        if whole {
            let d = diags.list[k].clone();
            diags.list[k] = d.fix(format!("write `impl {from}<{ht}> for {tt}`"), edits);
        }
    }
}

/// The parts of a trait method's declaration (`method_decl_in`).
pub struct MethodParts<'a> {
    pub name: &'a str,
    pub recv: Option<ast::Recv>,
    pub param_names: &'a [String],
    pub params: &'a [Type],
    pub ret: &'a Type,
    /// Its own type parameters (not the trait's `Self`).
    pub own: &'a [ParamId],
}

impl<'a> MethodParts<'a> {
    /// A trait method's function's parts; `name` its own name.
    pub fn of(f: &'a FnSig, name: &'a str) -> MethodParts<'a> {
        MethodParts { name, recv: f.recv, param_names: &f.param_names, params: &f.params, ret: &f.ret, own: f.generics.get(f.impl_generics..).unwrap_or_default() }
    }
}

/// A trait method's parameter and result types as `impl` `i` must write
/// them (milestone I; the tools review's T6): the trait's arguments (its
/// defaults filled in) for its parameters, `Self` the `impl`'s type and
/// projections normalized where the `impl` gives them (`Self.Output` is
/// `V`), left as `Self.Output` where it doesn't yet.
pub fn impl_method_types(d: &Defs, i: usize, params: &[Type], ret: &Type) -> (Vec<Type>, Type) {
    let im = &d.traits.impls[i];
    let Some(td) = d.traits.defs.get(im.trait_.0) else { return (params.to_vec(), ret.clone()) };
    let map = crate::gtraits::trait_map(&im.inst(), &im.ty, d);
    let args_only: Vec<(crate::types::ParamId, Type)> = map.iter().filter(|(p, _)| *p != td.self_param).cloned().collect();
    // `Self` stays `Self` (W's fix writes `other: *const Self`), but a
    // projection of it is written as the `impl` gives it.
    let one = |t: &Type| {
        let y = crate::types::subst(t, &args_only, *d);
        let y = if y.contains_error() { t.clone() } else { y };
        if crate::types::type_name(&y, *d, crate::types::Form::Shown).contains("Self.") {
            let x = crate::types::subst(t, &map, *d);
            if !x.contains_error() {
                return x;
            }
        }
        y
    };
    (params.iter().map(one).collect(), one(ret))
}

/// A trait method's declaration as code in module `m` writes it (milestone
/// W's review): `fn name<own>(receiver, params) -> ret`, each type and
/// bound named as module `m` names it; and the modules `m` would have to
/// `use` for that (klc's `cmp` for `cmp.Ordering`).
pub fn method_decl_in(d: &Defs, mods: &crate::modules::Modules, f: &MethodParts, m: usize) -> (String, Vec<String>) {
    let mut needs = Vec::new();
    let ty = |t: &Type, needs: &mut Vec<String>| respell(&crate::types::type_name(t, *d, crate::types::Form::Shown), mods, m, needs);
    let mut ps: Vec<String> = Vec::new();
    for (i, t) in f.params.iter().enumerate() {
        match (i, f.recv) {
            (0, Some(r)) => ps.push(r.written().to_string()),
            _ => {
                let n = f.param_names.get(i).map_or("_", String::as_str);
                ps.push(format!("{n}: {}", ty(t, &mut needs)));
            }
        }
    }
    let gens: Vec<String> = f
        .own
        .iter()
        .filter_map(|&p| d.params.get(p).map(|pd| (p, pd)))
        .map(|(p, pd)| {
            if pd.written.is_empty() {
                pd.name.clone()
            } else if pd.written_insts.len() == pd.written.len() {
                // With their arguments and bindings (the tools review of
                // I-b, NIT 3): `S: iter.Sum<Self.Item>`.
                let me = Type::Param(p);
                let bs: Vec<String> = pd.written_insts.iter().map(|i| inst_decl_in(d, mods, m, i, &me, &mut needs)).collect();
                format!("{}: {}", pd.name, bs.join(" + "))
            } else {
                let bs: Vec<String> = pd.written.iter().map(|b| d.traits.defs.get(b.0).map_or_else(|| b.name().to_string(), |td| respell(&td.name, mods, m, &mut needs))).collect();
                format!("{}: {}", pd.name, bs.join(" + "))
            }
        })
        .collect();
    let gens = if gens.is_empty() { String::new() } else { format!("<{}>", gens.join(", ")) };
    let ret = if matches!(f.ret, Type::Unit) { String::new() } else { format!(" -> {}", ty(f.ret, &mut needs)) };
    (format!("fn {}{gens}({}){ret}", f.name, ps.join(", ")), needs)
}

/// A bound on `self_ty` as module `m` writes it: the trait, its
/// arguments (those equal to their defaults at the end left out, as
/// written) and its bindings, `ops.Add<Output = T>`, `iter.Sum<Self.Item>`.
pub fn inst_decl_in(d: &Defs, mods: &crate::modules::Modules, m: usize, inst: &crate::types::TraitInst, self_ty: &Type, needs: &mut Vec<String>) -> String {
    let Some(td) = d.traits.defs.get(inst.trait_.0) else { return inst.trait_.name().to_string() };
    let name = respell(&td.name, mods, m, needs);
    let ty = |t: &Type, needs: &mut Vec<String>| respell(&crate::types::type_name(t, *d, crate::types::Form::Shown), mods, m, needs);
    let mut keep = inst.args.len();
    while keep > 0 {
        let k = keep - 1;
        let Some(Some(def)) = td.defaults.get(k) else { break };
        let mut map = vec![(td.self_param, self_ty.clone())];
        map.extend(td.params.iter().copied().zip(inst.args.iter().cloned()));
        if crate::types::subst(def, &map, *d) != inst.args[k] {
            break;
        }
        keep -= 1;
    }
    let mut parts: Vec<String> = inst.args[..keep].iter().map(|t| ty(t, needs)).collect();
    parts.extend(inst.bindings.iter().map(|(k, t)| format!("{} = {}", td.assoc.get(*k).map_or("?", |x| x.name.as_str()), ty(t, needs))));
    if parts.is_empty() { name } else { format!("{name}<{}>", parts.join(", ")) }
}

/// A type's or trait's name as shown (its items by their keys: `geo.Point`,
/// `$cmp.Ordering`) with each key as module `m` writes it: bare for its own
/// items, the prelude's and those its `use x.{...}` brings in, `x.Name` for
/// a module it uses (or must use: added to `needs`).
fn respell(text: &str, mods: &crate::modules::Modules, m: usize, needs: &mut Vec<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '$') {
        out.push_str(&rest[..i]);
        let w = &rest[i..];
        let mut end = 1;
        let b = w.as_bytes();
        while end < b.len() && (b[end].is_ascii_alphanumeric() || b[end] == b'_' || (b[end] == b'.' && b.get(end + 1).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_'))) {
            end += 1;
        }
        out.push_str(&key_in(&w[..end], mods, m, needs));
        rest = &w[end..];
    }
    out.push_str(rest);
    out
}

/// How module `m` writes the item keyed `key` (`respell`).
fn key_in(key: &str, mods: &crate::modules::Modules, m: usize, needs: &mut Vec<String>) -> String {
    let Some((modname, x)) = key.rsplit_once('.') else { return key.to_string() };
    if modname == "$prelude" {
        return x.to_string();
    }
    let Some(j) = mods.list.iter().position(|md| md.name == modname) else { return key.to_string() };
    if j == m {
        return x.to_string();
    }
    let Some(here) = mods.list.get(m) else { return key.to_string() };
    if let Some((n, _)) = here.imports.iter().find(|(_, (k, _))| k == key) {
        return n.clone();
    }
    if let Some((u, _, _)) = here.uses.iter().find(|(_, id, _)| *id == Some(j)) {
        return format!("{u}.{x}");
    }
    let u = modname.trim_start_matches('$').to_string();
    if !here.uses.iter().any(|(n, _, _)| *n == u) && !needs.contains(&u) {
        needs.push(u.clone());
    }
    format!("{u}.{x}")
}

/// The `impl`s' types (step 4, before the signatures): resolved, then
/// checked: an allowed head applied to the `impl`'s parameters, each
/// once, in order (D13); the orphan rule; one `impl` per (trait, head);
/// the prelude's traits' own rules (no `impl Copy`, no `Drop` on a union);
/// a user trait's methods can't take a built-in method's name on its head.
pub(super) fn impl_heads(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    for item in &module.items {
        let Item::Impl(i) = item else { continue };
        let Some(&idx) = g.impl_ids.get(&i.id) else { continue };
        let params = g.traits.impls[idx].params.clone();
        let sc = Scope { params: &params, self_ty: None, behind_ptr: false };
        // `impl Tr for dyn Tr` (milestone Y, plan §36.8.7; Rust's E0371).
        let ty = if let ast::TypeExprKind::Object(b) = &i.head.kind {
            let shown = format!("dyn {}", crate::parser::bound_text(b));
            diags.push(Diag::error(i.head.span, format!("`{shown}` has no size, so it has no `impl`s of its own: implement the trait for the types, or for `box T`")).note(None, "a trait object's methods are its trait's, called through its table"));
            Type::Error
        } else {
            g.resolve_in(&i.head, sc, diags)
        };
        g.traits.impls[idx].ty = ty.clone();
        let tid = g.traits.impls[idx].trait_;
        if tid.0 == usize::MAX || ty.contains_error() {
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        let tname = g.trait_name(tid);
        let shown = g.show(&ty).to_string();
        let refuse = |why: String, help: Option<&str>| {
            let d = Diag::error(i.head.span, format!("`{tname}` can't be implemented for {}: {why}", crate::names::a_code(&shown)));
            match help {
                Some(h) => d.help(h.to_string()),
                None => d,
            }
        };
        // What it may be for.
        let bad = match &ty {
            Type::Param(_) => Some(refuse(
                "an `impl` for a type parameter would be for every type (a blanket `impl`), which Kl doesn't have".into(),
                Some("give the types the trait one by one, or ask for the trait as a bound (`T: Display`), or make it a supertrait"),
            )),
            Type::Ptr(_, View::Mut | View::Const) | Type::Slice(_, View::Mut | View::Const) | Type::Str => Some(refuse(
                "it is a view, and a method's `self` would be a view of a view".into(),
                Some("implement it for `String`, or for the type the view points to"),
            )),
            Type::Unit | Type::Never => Some(refuse("it holds no value".into(), None)),
            Type::Fn(..) => Some(refuse("a function type has no `impl`s".into(), Some("put the function in a struct and implement the trait for the struct"))),
            Type::Formatter => Some(refuse("`Formatter` is the prelude's printing sink".into(), None)),
            _ => None,
        };
        if let Some(d) = bad {
            diags.push(d);
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        let Some(head) = crate::types::head_of(&ty, &g.defs()) else {
            diags.push(refuse("it isn't a type an `impl` can be for".into(), None));
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        };
        // The head applied to the `impl`'s parameters, each once, in order.
        let args = head_args(&ty, &g.defs());
        let want: Vec<Type> = params.iter().map(|&p| Type::Param(p)).collect();
        if args != want {
            let concrete = !args.iter().any(|a| crate::types::has_param(a, &g.defs())) && !args.is_empty();
            let d = if concrete && params.is_empty() && tid == TraitId::Drop {
                // (Rust's E0366: whether a value has a `Drop` can't depend
                // on its type's arguments.)
                Diag::error(i.head.span, format!("`impl Drop for {shown}` is for one instance of a generic type, which Kl doesn't have"))
                    .note(None, "a `Drop` is for every instance of its type, with no bounds: `impl<T> Drop for Stack<T>`")
            } else if concrete && params.is_empty() {
                Diag::error(i.head.span, format!("`impl {tname} for {shown}` is for one instance of a generic type, which Kl doesn't have"))
                    .note(None, "an `impl` is for all of a type: `impl<T> Shape for Stack<T>`; bounds limit it to the instances that have them (`impl<T: Shape> ...`)")
            } else {
                Diag::error(i.head.span, format!("an `impl` of a trait is written for all of a type, its parameters each once and in order: `impl<{}> {tname} for ...`", params.iter().map(|&p| g.params[p].name.clone()).collect::<Vec<_>>().join(", ")))
                    .note(None, "each of the `impl`'s type parameters is one of the type's arguments, once and in order; a blanket or per-instance `impl` isn't in Kl")
            };
            diags.push(d);
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        g.traits.impls[idx].head = head;
        // A program's generic `impl` for one of klc's generic view structs
        // (`impl<T> Tr for iter.Iter<T>`, milestone LT2, LD413): not yet.
        // Its `T` could be a plain view (`iter()` over `[dyn]Rest`), which a
        // program's template doesn't take (LT2u); main has no such type.
        if let Head::Struct(sid) = head
            && !g.traits.impls[idx].library
            && !params.is_empty()
            && g.structs[sid].views
            && g.mods.list.get(g.mods.at(g.struct_spans[sid].lo)).is_some_and(|m| m.builtin)
        {
            diags.push(
                Diag::error(impl_word(i.span), format!("not yet: an `impl` of yours for klc's generic `{}`", crate::names::shown_msg(&shown)))
                    .note(None, "its type parameter may be a view (`iter()` over view structs gives `Iter<Rest>`), and klc's own `next` must stay the only one its iterators run (plan §38.37, LD637; LT2w's W1)")
                    .help(format!("write a function for the concrete iterator (`fn take_two(it: *{}<i64>)`), or implement the trait for a struct of yours", crate::names::shown_msg(&g.structs[sid].name))),
            );
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        // A generic trait's `impl` (milestone I): its orphan rule, table and
        // overlap once its arguments are known (`impl_args`).
        if g.traits.defs[tid.0].generic() {
            continue;
        }
        // `impl Into`/`impl TryInto` (plan §28.4): the rules give them.
        // (Not generic only when the prelude's are hidden: never.)
        // The orphan rule (plan §25.7): in the trait's module or the head's.
        let here = g.mods.at(i.span.lo);
        let trait_mod = (!tid.prelude()).then(|| g.traits.defs[tid.0].module);
        let head_mod = match head {
            Head::Struct(s) => Some(g.mods.at(g.struct_spans[s].lo)),
            Head::Enum(e) if e < g.enum_spans.len() => Some(g.mods.at(g.enum_spans[e].lo)),
            _ => None,
        };
        if trait_mod != Some(here) && head_mod != Some(here) {
            // (klc's prelude and libraries by what they are, milestone I-b.)
            let mname = |m: usize| {
                let n = &g.mods.list[m].name;
                if m == 0 {
                    "the program's file".to_string()
                } else if n == crate::modules::PRELUDE {
                    "klc's prelude".to_string()
                } else if crate::modules::internal(n) {
                    format!("klc's library `{}`", &n[1..])
                } else {
                    format!("module `{n}`")
                }
            };
            let mut d = Diag::error(impl_word(i.span), format!("`impl {tname} for {shown}` must be in the module of the trait or of the type"));
            d = match (trait_mod, head_mod) {
                (None, None) => d.note(None, format!("`{tname}` is the prelude's and {shown} is built in: only klc implements the prelude's traits for built-in types")),
                (Some(tm), None) => d.note(None, format!("`{tname}` is declared in {}, and {shown} is built in", mname(tm))),
                (None, Some(hm)) => d.note(None, format!("`{tname}` is the prelude's, and {shown} is declared in {}", mname(hm))),
                (Some(tm), Some(hm)) => d.note(None, format!("`{tname}` is declared in {}, and {shown} in {}", mname(tm), mname(hm))),
            };
            diags.push(d.note(None, "so no two modules can give a type the same trait, and combining modules never makes a conflict (Rust's orphan rule, with modules for crates)"));
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        // One per (trait, head).
        if let Some(&prev) = g.traits.table.get(&(tid, head)) {
            let what = if g.traits.impls[prev].derived { "derived" } else { "implemented" };
            diags.push(
                Diag::error(impl_word(i.span), format!("{} implements `{tname}` twice", crate::names::a_code(&shown)))
                    .note(Some(g.traits.impls[prev].span), format!("it is {what} here first"))
                    .note(None, "a type has at most one implementation of a trait, for all of it"),
            );
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        // The prelude's own rules.
        if tid == TraitId::Copy {
            let at = impl_word(i.span);
            let mut d = Diag::error(at, "`Copy` can't be implemented: Kl's `Copy` is structural").note(None, "a type is `Copy` when it owns no memory and has no `Drop`");
            if let Head::Struct(_) | Head::Enum(_) = head {
                d = d.help("to check that a type is `Copy`, derive it: `#[derive(Copy)]`");
            }
            diags.push(d);
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        if tid == TraitId::Drop
            && let Head::Struct(s) = head
            && g.structs[s].union
        {
            diags.push(Diag::error(i.head.span, format!("a union can't have a `Drop`: `{shown}`'s fields are plain data, which nothing frees")));
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        if tid == TraitId::Drop && !matches!(head, Head::Struct(_) | Head::Enum(_)) {
            diags.push(Diag::error(i.head.span, format!("`Drop` can be implemented only for a struct or an enum, not for {}", crate::names::a_code(&shown))));
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        // A `Drop` is for every instance of its type (the review's B-1,
        // Rust's E0367): a type's parameters take no bounds, so an `impl
        // Drop`'s can't either, or whether a value has a `Drop`, and what
        // its `drop` may assume, would depend on its type's arguments.
        // (The `impl` is kept, with its bounds, for the rest of the check:
        // the type has its `Drop`, and the body isn't reported again. The
        // error stops the build before any instance is made.)
        for &p in params.iter().filter(|_| tid == TraitId::Drop) {
            let pd = &g.params[p];
            if pd.written.is_empty() {
                continue;
            }
            let bounds = pd.written.iter().map(|b| g.trait_name(*b)).collect::<Vec<_>>().join(" + ");
            let at = Span { lo: pd.span.hi, hi: pd.decl.hi };
            diags.push(
                Diag::error(pd.span.to(pd.decl), format!("`impl Drop for {shown}` can't bound `{}`: a `Drop` is for every `{shown}`", pd.name))
                    .note(None, format!("a struct's or enum's parameters take no bounds, so every `{shown}` has this `Drop`, whatever `{}` is: its `drop` can't assume `{}: {bounds}`", pd.name, pd.name))
                    .help("remove the bounds; cleanup that needs an operation of a parameter goes in a method of an `impl` with the bound, called before `drop`")
                    .fix("remove the bounds", vec![(at, String::new())]),
            );
        }
        // A user trait's methods can't take a built-in method's name on its
        // head (plan §25.7: `x.max(...)` on an f64 would call f64's).
        if !tid.prelude() {
            let builtin = builtin_methods(head, &ty, &g.defs());
            for m in &g.traits.defs[tid.0].methods {
                if builtin.contains(&m.name.as_str()) {
                    diags.push(
                        Diag::error(i.head.span, format!("{} has a built-in method `{}`, which `x.{}(...)` would call instead of `{tname}.{}`", crate::names::a_code(&shown), m.name, m.name, m.name))
                            .note(Some(g.funcs[m.func].span), format!("`{tname}` has a method `{}`", m.name))
                            .help("rename the trait's method"),
                    );
                }
            }
        }
        g.traits.table.insert((tid, head), idx);
    }
}

/// A type's arguments as an `impl`'s head takes them (D13).
pub fn head_args(t: &Type, d: &Defs) -> Vec<Type> {
    match t {
        Type::Array(e, _) | Type::Dyn(e) | Type::Ptr(e, _) | Type::Slice(e, _) => vec![(**e).clone()],
        Type::Struct(id) if d.structs[*id].tuple => d.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect(),
        Type::Struct(id) if d.structs[*id].generic.is_some() => vec![d.structs[*id].generic.as_ref().unwrap().1.clone()],
        Type::Tagged(id) | Type::Enum(id) if d.enums[*id].generic.is_some() => d.enums[*id].generic.as_ref().unwrap().1.clone(),
        _ => crate::types::generic_parts(t, d).map(|(_, _, a)| a).unwrap_or_default(),
    }
}

/// The built-in methods of a head (plan §25.7): `Option`'s and `Result`'s,
/// ranges', f64's, the atomic operations on integers and bools.
pub fn builtin_methods(head: Head, ty: &Type, d: &Defs) -> Vec<&'static str> {
    let _ = (ty, d);
    match head {
        Head::Option => vec!["is_some", "is_none", "unwrap", "expect", "unwrap_or"],
        Head::Result => vec!["is_ok", "is_err", "unwrap", "unwrap_err", "expect", "unwrap_or"],
        Head::Range(b) => {
            let mut v: Vec<&'static str> = b.methods().to_vec();
            v.extend(["rev", "step_by"]);
            if b == crate::types::BuiltinStruct::RangeInclusive {
                v.extend(["start", "end"]);
            }
            v
        }
        Head::F64 => crate::hir::FloatOp::ALL.iter().filter(|o| **o != crate::hir::FloatOp::FromBits).map(|o| o.name()).collect(),
        Head::Int(_) => crate::hir::AtomicOp::ALL.iter().map(|o| o.name()).collect(),
        Head::Bool => crate::hir::AtomicOp::ALL.iter().filter(|o| o.on_bool()).map(|o| o.name()).collect(),
        _ => Vec::new(),
    }
}

/// The derives of the structs and enums (step 2c'): `PartialOrd` and `Ord`
/// recorded as implementations (the order is generated, plan §25.4); the
/// automatic traits' kept for their check (`derive_checks`); `Display`,
/// `Drop`, user traits and unknown names refused.
pub(super) fn collect_derives(g: &mut Globals, module: &ast::Module, diags: &mut Diags) -> Vec<(Head, TraitId, Span, Type)> {
    let mut asserted = Vec::new();
    for item in &module.items {
        let (attrs, name, on, head, union) = match item {
            Item::Struct(s) => {
                let Some(&id) = g.struct_ids.get(&s.name.name) else { continue };
                if g.struct_spans[id] != s.name.span {
                    continue;
                }
                (&s.attrs, &s.name, if s.union.is_some() { "a union" } else { "a struct" }, Head::Struct(id), s.union.is_some())
            }
            Item::Enum(e) => {
                let ds = crate::attrs::derives(&e.attrs, "an enum", diags);
                let Some(&id) = g.enum_ids.get(&e.name.name) else { continue };
                if g.enum_spans[id] != e.name.span {
                    continue;
                }
                record(g, &ds, &e.name, "an enum", Head::Enum(id), false, &mut asserted, diags);
                continue;
            }
            _ => continue,
        };
        let ds = crate::attrs::derives(attrs, on, diags);
        record(g, &ds, name, on, head, union, &mut asserted, diags);
    }
    return asserted;

    #[allow(clippy::too_many_arguments)]
    fn record(g: &mut Globals, ds: &[ast::Ident], name: &ast::Ident, on: &str, head: Head, union: bool, asserted: &mut Vec<(Head, TraitId, Span, Type)>, diags: &mut Diags) {
        let ty = match head {
            Head::Struct(id) => match crate::types::generic_parts(&Type::Struct(id), &g.defs()) {
                Some((_, tm, args)) => Type::Struct(crate::types::struct_instance(tm, args, g.defs())),
                None => Type::Struct(id),
            },
            Head::Enum(id) => match crate::types::generic_parts(&g.enums[id].ty(id), &g.defs()) {
                Some((_, tm, args)) => {
                    let inst = crate::types::enum_instance(tm, args, g.defs());
                    g.enums[tm].ty(inst)
                }
                None => g.enums[id].ty(id),
            },
            _ => unreachable!(),
        };
        let has = |n: &str| ds.iter().any(|d| d.name == n);
        for d in ds {
            let Some(t) = TraitId::prelude_named(&d.name).filter(|_| !g.mods.hides_prelude(g.mods.at(d.span.lo), &d.name)) else {
                let user = g.trait_named(&d.name, d.span).is_some();
                let mut e = Diag::error(d.span, format!("`{}` can't be derived", d.name));
                e = if user {
                    e.note(None, "only the prelude's traits are derived; Kl has no procedural macros").help(format!("write `impl {} for {} {{ ... }}`", d.name, bare(&name.name)))
                } else {
                    e.note(None, "`#[derive]` takes `PartialOrd` and `Ord` (generated), and `Copy`, `Clone`, `PartialEq`, `Eq`, `Debug` (checked)")
                        .did_you_mean(&d.name, d.span, ["PartialOrd", "Ord", "Copy", "Clone", "PartialEq", "Eq", "Debug"])
                };
                diags.push(e);
                continue;
            };
            crate::ide::use_(d.span, crate::ide::Def::Builtin(t.name()));
            if t == TraitId::Display || t == TraitId::Drop {
                let why = if t == TraitId::Display { "how a value is shown to users is for its type to say: write `impl Display for ...`" } else { "cleanup is code of the type's own: write `impl Drop for ...`" };
                diags.push(Diag::error(d.span, format!("`{}` can't be derived", d.name)).note(None, why));
                continue;
            }
            if union {
                diags.push(Diag::error(d.span, format!("a union can't derive `{}`", d.name)).note(None, "a union's fields are plain data with no `==` and no order: which field is live isn't known"));
                continue;
            }
            if t == TraitId::Ord && !has("PartialOrd") {
                diags.push(
                    Diag::error(d.span, "`Ord` needs `PartialOrd`: write `#[derive(PartialOrd, Ord)]`")
                        .fix("derive `PartialOrd` too", vec![(Span { lo: d.span.lo, hi: d.span.lo }, "PartialOrd, ".into())]),
                );
                continue;
            }
            if matches!(t, TraitId::PartialOrd | TraitId::Ord) {
                let idx = g.traits.impls.len();
                let params = match &ty {
                    t => crate::types::generic_parts(t, &g.defs()).map(|(_, _, a)| a.iter().filter_map(|x| if let Type::Param(p) = x { Some(*p) } else { None }).collect()).unwrap_or_default(),
                };
                let n = g.traits.defs[t.0].methods.len();
                g.traits.impls.push(ImplDef { trait_: t, head, ty: ty.clone(), params, methods: vec![None; n], module: g.mods.at(name.span.lo), span: d.span, trait_span: d.span, derived: true, key: 0, trait_args: Vec::new(), assoc: Vec::new(), consts: Vec::new(), wheres: Vec::new(), library: false });
                g.traits.table.insert((t, head), idx);
                continue;
            }
            let _ = on;
            asserted.push((head, t, d.span, ty.clone()));
        }
    }
}

/// The signatures of each `impl`'s methods against the trait's (after
/// step 4, plan §25.2, WD13): the trait's with `Self` the `impl`'s type and
/// the trait method's own parameters the `impl` method's, exactly: the
/// same receiver, parameters, result, type parameters and bounds.
pub(super) fn impl_signatures(g: &Globals, diags: &mut Diags) {
    for (idx, im) in g.traits.impls.iter().enumerate() {
        if im.trait_.0 == usize::MAX || im.derived {
            continue;
        }
        let td = &g.traits.defs[im.trait_.0];
        let tname = g.trait_name(im.trait_);
        for (mi, slot) in im.methods.iter().enumerate() {
            let Some(fid) = *slot else { continue };
            let f = &g.funcs[fid];
            let decl = &g.funcs[td.methods[mi].func];
            let mname = &td.methods[mi].name;
            // The trait method's own parameters (after `Self` and the
            // trait's), positionally.
            let theirs = &decl.generics[decl.impl_generics..];
            let mine = &f.generics[f.impl_generics..];
            let mut problem: Option<String> = None;
            if decl.recv != f.recv {
                let w = |r: Option<ast::Recv>| r.map_or("no receiver (an associated function)".to_string(), |r| format!("`{}`", r.written()));
                problem = Some(format!("the trait's takes {}, this one {}", w(decl.recv), w(f.recv)));
            } else if theirs.len() != mine.len() {
                problem = Some(format!("the trait's has {} type parameter{} of its own, this one {}", theirs.len(), if theirs.len() == 1 { "" } else { "s" }, mine.len()));
            } else if theirs.iter().zip(mine).any(|(a, b)| g.params[*a].bounds != g.params[*b].bounds) {
                problem = Some("its type parameters' bounds differ from the trait's".into());
            } else if decl.params.len() != f.params.len() {
                problem = Some(format!("the trait's takes {} argument{}, this one {}", decl.params.len(), if decl.params.len() == 1 { "" } else { "s" }, f.params.len()));
            } else {
                let mut map: Vec<(ParamId, Type)> = vec![(td.self_param, im.ty.clone())];
                // The trait's parameters: the `impl`'s arguments (milestone I).
                map.extend(td.params.iter().copied().zip(im.trait_args.iter().cloned()));
                map.extend(theirs.iter().zip(mine).map(|(a, b)| (*a, Type::Param(*b))));
                let d = g.defs();
                // (An `impl` of a library region: the types made here are the
                // region's, `Enums::j_ctx`, as its own code's are: LT2's
                // `Bytes`'s `Option<u8>`, which a program that loads the
                // region and never uses `Bytes` doesn't lower.)
                let j = g.in_j_region(im.span) && !g.enums.j_ctx.replace(true);
                let want_params: Vec<Type> = decl.params.iter().map(|t| crate::types::subst(t, &map, d)).collect();
                let want_ret = crate::types::subst(&decl.ret, &map, d);
                if j {
                    g.enums.j_ctx.set(false);
                }
                if want_params.iter().chain([&want_ret]).chain(f.params.iter()).chain([&f.ret]).any(Type::contains_error) {
                    continue;
                }
                for (k, (w, h)) in want_params.iter().zip(&f.params).enumerate() {
                    if w != h && problem.is_none() {
                        let pn = f.param_names.get(k).cloned().unwrap_or_default();
                        // The file's own `Formatter` hides the prelude's.
                        if matches!(w, Type::Ptr(x, _) if **x == Type::Formatter) && g.mods.hides_prelude(g.mods.at(f.span.lo), "Formatter") {
                            diags.push(
                                Diag::error(f.span, format!("`{mname}` takes the prelude's `*Formatter`, but in this file `Formatter` names its own type"))
                                    .note(None, "a program's own `Formatter` hides the prelude's in its module, where a `Debug` or `Display` `impl` can't name it")
                                    .help("rename this module's `Formatter`, or write the `impl` in another module"),
                            );
                            problem = Some(String::new());
                            continue;
                        }
                        problem = Some(format!("`{pn}` is {} here, but {} in the trait", g.show(h), g.show(w)));
                    }
                }
                if problem.is_none() && want_ret != f.ret {
                    problem = Some(format!("it returns {} here, but {} in the trait", g.show(&f.ret), g.show(&want_ret)));
                }
            }
            if let Some(p) = problem.filter(|p| !p.is_empty()) {
                diags.push(
                    Diag::error(f.span, format!("`{mname}` doesn't have the signature of `{tname}.{mname}`: {p}"))
                        .note(Some(decl.span), "the trait's method is declared here")
                        .note(None, "a method of an `impl` has exactly the trait's signature, with `Self` the `impl`'s type"),
                );
            }
        }
        let _ = idx;
    }
}

/// A written method named like a field of its struct or a variant of its
/// enum (plan §25.8: R's rule, for the methods an `impl` writes).
pub(super) fn impl_clashes(g: &Globals, diags: &mut Diags) {
    for im in &g.traits.impls {
        if im.trait_.0 == usize::MAX || im.derived {
            continue;
        }
        for (mi, slot) in im.methods.iter().enumerate() {
            let Some(fid) = *slot else { continue };
            let mname = &g.traits.defs[im.trait_.0].methods[mi].name;
            let (what, tn) = match im.head {
                Head::Struct(s) if g.structs[s].fields.iter().any(|(n, _)| n == mname) => ("field", g.structs[s].name.clone()),
                Head::Enum(e) if g.enums[e].variants.iter().any(|v| v.name == *mname) => ("variant", g.enums[e].name.clone()),
                _ => continue,
            };
            let call = if what == "field" { format!("`x.{mname}(...)`") } else { format!("`{tn}.{mname}`") };
            diags.push(
                Diag::error(g.funcs[fid].span, format!("`{mname}` is a {what} of `{tn}`: the trait's method would be hidden by it in {call}"))
                    .help(format!("rename the {what}")),
            );
        }
    }
}

/// The word `impl` of an `impl` spanning `span`.
fn impl_word(span: Span) -> Span {
    Span { lo: span.lo, hi: span.lo + 4 }
}

/// Each trait's view targets (plan §25.10): for each method with a view
/// receiver whose result holds a view, the types that result views (a
/// method's own type parameter there stands for every type); then each
/// trait method's one-input rule, which a `Self` reaching those targets
/// takes part in (`fn tag(self, s: str) -> str` is refused at the trait).
pub(super) fn view_targets(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    for t in 0..g.traits.defs.len() {
        let mut out: Vec<Option<Type>> = Vec::new();
        let sp = g.traits.defs[t].self_param;
        for m in g.traits.defs[t].methods.clone() {
            let f = &g.funcs[m.func];
            if !matches!(f.recv, Some(ast::Recv::Ref | ast::Recv::Mut)) {
                continue;
            }
            let d = g.defs();
            if !crate::types::view_like(&f.ret, &d) {
                continue;
            }
            for target in crate::types::view_targets(&f.ret, &d) {
                let mut ps = Vec::new();
                collect_params(&target, &d, &mut ps);
                // (A projection of `Self`, `Self.Output`, is determined by
                // `Self`: not another type parameter, milestone I §28.9.)
                let own = |p: ParamId| p == sp || matches!(&g.params[p].proj, Some((Type::Param(o), _, _)) if *o == sp);
                let entry = if ps.iter().any(|&p| !own(p)) { None } else { Some(target) };
                if !out.contains(&entry) {
                    out.push(entry);
                }
            }
        }
        g.traits.defs[t].view_targets = out;
    }
    // The one-input rule of each trait method, now that `Self` reaches
    // what it does.
    for item in &module.items {
        let Item::Fn(f) = item else { continue };
        let Some(ast::TraitPart::Decl { .. }) = f.method.as_ref().and_then(|m| m.trait_.as_ref()) else { continue };
        let Some(&id) = g.func_ids.get(&f.name.name) else { continue };
        let Some(rt) = &f.ret else { continue };
        // (One that writes a lifetime is "not yet" already: milestone LT1.)
        if super::regions::writes_lifetimes(f) {
            continue;
        }
        let names: Vec<String> = f.params.iter().map(|p| p.name.name.clone()).collect();
        let (params, ret) = (g.funcs[id].params.clone(), g.funcs[id].ret.clone());
        // (A trait's method takes no lifetime yet, milestone LT1: no help
        // naming one.)
        super::NO_LT_HELP.with(|c| c.set(true));
        g.one_input(&params, &ret, rt.span, &format!("`{}`", shown(&f.name.name)), Some(&names), true, diags);
        super::NO_LT_HELP.with(|c| c.set(false));
    }
}

/// The prelude's traits' own rules for `impl`s and derives, which need
/// the predicates (check/ops.rs), so after the signatures (from check.rs):
/// `impl Eq` only after the program's `PartialEq`; no `Clone` for a `Copy`
/// type; printing `impl`s bounded by printing traits only; an `impl`'s
/// type has its trait's supertraits; derives' fields have the trait (the
/// automatic traits' derives are checked assertions).
pub fn impl_rules(g: &Globals, diags: &mut Diags) {
    use crate::check::ops;
    let os = g.os_module().is_some();
    let d = g.defs();
    for (idx, im) in g.traits.impls.iter().enumerate() {
        let tid = im.trait_;
        if tid.0 == usize::MAX {
            continue;
        }
        let tname = g.trait_name(tid);
        let shown = g.show(&im.ty).to_string();
        if im.derived {
            // A derived order: each field whose type holds no parameter has
            // it now; the others per instance (plan §25.4).
            let fields: Vec<(String, Type)> = match &im.ty {
                Type::Struct(id) => d.structs[*id].fields.clone(),
                Type::Tagged(id) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().enumerate().map(move |(i, f)| (format!("{}.{i}", v.name), f.clone()))).collect(),
                _ => Vec::new(),
            };
            let base = bare_type_name(&shown);
            let mut reported = false;
            for (fname, ft) in fields {
                if crate::types::has_param(&ft, &d) {
                    continue;
                }
                if let Err(w) = ops::satisfies(&ft, tid, &d, os) {
                    let fshown = g.show(&ft).to_string();
                    let mut e = Diag::error(im.span, format!("`{base}` can't derive `{tname}`: its field `{fname}` is {}, which isn't `{tname}`", crate::names::a_code(&fshown)));
                    if let ops::Why::NotOrdered = w
                        && crate::types::has_f64(&ft, &d)
                    {
                        e = e.note(None, if tid == TraitId::Ord { "an f64 may be NaN, which isn't ordered against anything: f64 is `PartialOrd` only" } else { "an f64 is ordered only partially" });
                    }
                    // The fix: derive it on the field's type, when the
                    // program declares it.
                    if let Type::Struct(fid) | Type::Enum(fid) | Type::Tagged(fid) = &ft {
                        let (span, ok) = match &ft {
                            Type::Struct(_) => (g.struct_spans.get(*fid).copied(), *fid < g.struct_spans.len()),
                            _ => (g.enum_spans.get(*fid).copied(), *fid < g.enum_spans.len()),
                        };
                        if let (Some(sp), true) = (span, ok)
                            && !g.mods.list[g.mods.at(sp.lo)].builtin
                        {
                            let line_start = line_start(g, sp.lo);
                            let what = if tid == TraitId::Ord { "PartialOrd, Ord" } else { "PartialOrd" };
                            e = e.fix(format!("add `#[derive({what})]` to `{fshown}`"), vec![(Span { lo: line_start, hi: line_start }, format!("#[derive({what})]\n"))]);
                        }
                    }
                    diags.push(e);
                    reported = true;
                    break;
                }
            }
            if !reported && tid == TraitId::Ord && !crate::types::has_param(&im.ty, &d) && ops::comparable_total(&im.ty, &d).is_err() {
                diags.push(Diag::error(im.span, format!("`{base}` can't derive `Ord`: it isn't `Eq` (it holds an f64, or its `PartialEq` is its own without `impl Eq`)")));
            }
            continue;
        }
        let word = Span { lo: im.span.lo, hi: im.span.lo + 4 };
        match tid {
            TraitId::Eq if ops::user_impl_head(&im.ty, TraitId::PartialEq, &d).is_none() => {
                let why = if crate::types::compares_f64(&im.ty, &d) { format!("{shown} holds an f64, which may be NaN: it can't be `Eq`") } else { format!("{shown}'s equality is automatic, and it is `Eq` already") };
                diags.push(
                    Diag::error(word, format!("`impl Eq` needs the program's own `impl PartialEq for {shown}`: {why}"))
                        .note(None, "`Eq` is the promise that a type's own `==` is an equivalence"),
                );
            }
            TraitId::Clone if !crate::types::has_param(&im.ty, &d) && ops::copies(&im.ty, &d).is_ok() => {
                diags.push(
                    Diag::error(word, format!("{shown} is `Copy`, so it is cloned by copying: it can't have its own `Clone`"))
                        .note(None, "a `Copy` type owns no memory, so a copy is all a clone could be"),
                );
            }
            TraitId::Debug | TraitId::Display => {
                for &p in &im.params {
                    if let Some(b) = g.params[p].written.iter().find(|b| !matches!(**b, TraitId::Debug | TraitId::Display)) {
                        diags.push(
                            Diag::error(g.params[p].decl, format!("a `{tname}` `impl` may bound its parameters only by `Debug` and `Display`, not `{}`", g.trait_name(*b)))
                                .note(None, format!("printing must work for every {} whose parameters print, as every value prints", bare_type_name(&shown))),
                        );
                    }
                }
            }
            _ => {}
        }
        // The supertraits.
        // (With their arguments and bindings, milestone I.)
        let supers: Vec<TraitInst> = if tid.prelude() {
            tid.implies().iter().map(|&t| TraitInst::bare(t)).collect()
        } else {
            let td = &g.traits.defs[tid.0];
            let map = crate::gtraits::trait_map(&im.inst(), &im.ty, &d);
            let mut v: Vec<TraitInst> = td.super_insts.iter().map(|x| x.subst(&map, d)).collect();
            v.extend(td.supers.iter().filter(|s| !td.super_insts.iter().any(|x| x.trait_ == **s)).map(|&t| TraitInst::bare(t)));
            v
        };
        let missing: Vec<TraitInst> = supers.into_iter().filter(|s| crate::gtraits::satisfies_inst(&im.ty, s, &d, os).is_err()).collect();
        if !missing.is_empty() {
            let names: Vec<String> = missing.iter().map(|s| g.inst_text(s, &im.ty)).collect();
            let missing: Vec<TraitId> = missing.iter().map(|s| s.trait_).collect();
            let mut e = Diag::error(word, format!("`impl {tname} for {shown}` needs {shown} to be {}", names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(" and ")))
                .note(None, format!("{} {} supertrait{} of `{tname}`", names.join(" and "), if names.len() == 1 { "is a" } else { "are" }, if names.len() == 1 { "" } else { "s" }));
            if missing.iter().all(|s| matches!(*s, TraitId::PartialOrd)) {
                e = e.help(format!("derive it: `#[derive(PartialOrd)]` on {shown}, or implement it"));
            }
            diags.push(e);
        }
        let _ = idx;
    }
    // The automatic traits' derives: checked, for every instance whose
    // parameters have the trait.
    for (head, tid, span, ty) in &g.asserted {
        let tname = tid.name();
        if g.traits.table.get(&(*tid, *head)).is_some_and(|&i| !g.traits.impls[i].derived) {
            let i = g.traits.table[&(*tid, *head)];
            diags.push(Diag::error(*span, format!("`{}` implements `{tname}` twice", bare_type_name(&g.show(ty).to_string()))).note(Some(g.traits.impls[i].span), "it is implemented here"));
            continue;
        }
        // The type's parameters as having every prelude trait.
        let mut params = g.params.clone();
        for p in crate::types::generic_parts(ty, &d).map(|(_, _, a)| a).unwrap_or_default() {
            if let Type::Param(p) = p {
                let mut b = crate::types::Bounds::default();
                for t in TraitId::ALL {
                    b = b.with(t);
                }
                params[p].bounds = b;
            }
        }
        let da = Defs { params: &params, ..d };
        if let Err(w) = ops::satisfies(ty, *tid, &da, os) {
            let base = bare_type_name(&g.show(ty).to_string());
            let fields: Vec<(String, Type)> = match ty {
                Type::Struct(id) => d.structs[*id].fields.clone(),
                Type::Tagged(id) => d.enums[*id].variants.iter().flat_map(|v| v.fields.iter().enumerate().map(move |(i, f)| (format!("{}.{i}", v.name), f.clone()))).collect(),
                _ => Vec::new(),
            };
            let culprit = fields.iter().find(|(_, f)| ops::satisfies(f, *tid, &da, os).is_err());
            let why = match (&w, culprit) {
                (ops::Why::Owns, Some((n, f))) => match crate::types::moves_for_drop(f, &da) {
                    // (Milestone W: a field that moves only for a `Drop`.)
                    Some(w) => format!("its field `{n}` is {}, which {w}", crate::names::a_code(&g.show(f).to_string())),
                    None => format!("its field `{n}` owns memory"),
                },
                (_, Some((n, f))) => format!("its field `{n}` is {}, which isn't `{tname}`", crate::names::a_code(&g.show(f).to_string())),
                (ops::Why::Owns, None) => crate::types::moves_for_drop(ty, &da).map_or_else(|| "it owns memory".into(), |w| format!("it {w}")),
                // Milestone W (the review's M-1): a `Drop` type's `Clone` is
                // its own `impl`.
                (ops::Why::Drop(_), None) => "it has a `Drop`".into(),
                _ => format!("it isn't `{tname}`"),
            };
            let mut e = Diag::error(*span, format!("`{base}` can't be `{tname}`: {why}")).note(None, format!("`#[derive({tname})]` checks that the type is `{tname}` already: Kl's `{tname}` is automatic"));
            if let (ops::Why::Drop(_), None) = (&w, culprit) {
                e = e.note(None, "but a type with a `Drop` is `Clone` only by an `impl Clone` of its own, which makes a copy its `drop` can clean up").help(format!("remove the derive and write `impl Clone for {base}`"));
            }
            // (Milestone I-b, ID38.)
            if *tid == TraitId::Copy && crate::types::iterator_part(ty, &da).is_some() {
                e = e.note(None, "an `Iterator` isn't `Copy`: a copy would run on its own, and the original would start again from where the copy was made").help("remove the derive; `clone(it)` copies one where that is what you want");
            }
            diags.push(e);
        }
    }
}

/// A type's name without its type arguments (`Pair<A, B>` is `Pair`).
fn bare_type_name(s: &str) -> String {
    s.split('<').next().unwrap_or(s).to_string()
}

/// Where the line holding position `pos` starts.
fn line_start(g: &Globals, pos: u32) -> u32 {
    let before = g.text_before(pos);
    let n = before.rfind('\n').map_or(0, |i| before.len() - i - 1);
    pos - n as u32
}

// ---- generic traits (milestone I, plan §28.2, §28.3) ---------------------

use crate::types::{AssocType, TraitInst};

/// How deep a type parameter's projections are made along a chain that
/// doesn't branch (the second verification's MAJOR 4).
pub const MAX_PROJ_DEPTH: usize = 15;

impl Globals {
    /// The dotted type `n` (written at `at`) as a projection's start and the
    /// associated types' names after it (milestone I): `T.Item` is (`T`,
    /// `Item`), `geo.Path.Item` is (`geo.Path`, `Item`), `Self.A.B` is
    /// (`Self`, `A.B`). None when `n` is `m.Type` or names no projection.
    pub fn projection_base(&self, n: &str, at: Span, sc: Scope) -> Option<(String, String)> {
        let (head, rest) = n.split_once('.')?;
        let param = sc.params.iter().any(|&p| self.params[p].name == head);
        let is_type = |k: &str| self.struct_ids.contains_key(k) || self.enum_ids.contains_key(k);
        if param || head == "Self" || (is_type(self.key(head, at).as_ref()) && self.mods.used(self.mods.at(at.lo), head).is_none()) {
            return Some((head.to_string(), rest.to_string()));
        }
        // `m.Type.Item`: a module's type (its key) and the rest.
        let (x, more) = rest.split_once('.')?;
        let key = format!("{head}.{x}");
        if is_type(&key) {
            return Some((key, more.to_string()));
        }
        None
    }

    /// The instances of `t`'s bounds (or `impl`s) whose trait declares an
    /// associated type named `name` (milestone I).
    fn assoc_cands(&self, t: &Type, name: &str) -> Vec<(TraitInst, usize)> {
        let d = self.defs();
        let mut out: Vec<(TraitInst, usize)> = Vec::new();
        match t {
            Type::Param(p) => {
                for bi in &self.params[*p].insts {
                    if let Some(a) = self.traits.defs.get(bi.trait_.0).and_then(|td| td.assoc.iter().position(|x| x.name == name)) {
                        let bare = TraitInst { bindings: Vec::new(), ..bi.clone() };
                        if !out.iter().any(|(i, _)| *i == bare) {
                            out.push((bare, a));
                        }
                    }
                }
            }
            _ => {
                let Some(h) = crate::types::head_of(t, &d) else { return out };
                let mut idxs: Vec<usize> = self.traits.table.iter().filter(|((_, hh), _)| *hh == h).map(|(_, &i)| i).collect();
                idxs.extend(self.traits.multi.iter().filter(|((_, hh), _)| *hh == h).flat_map(|(_, v)| v.iter().copied()));
                idxs.sort();
                for i in idxs {
                    let im = &self.traits.impls[i];
                    if im.trait_.0 == usize::MAX || im.derived {
                        continue;
                    }
                    let Some(a) = self.traits.defs[im.trait_.0].assoc.iter().position(|x| x.name == name) else { continue };
                    let map = crate::gtraits::impl_map(i, t, &d);
                    let inst = TraitInst { trait_: im.trait_, args: im.trait_args.iter().map(|x| crate::types::subst(x, &map, d)).collect(), bindings: Vec::new() };
                    out.push((inst, a));
                }
            }
        }
        out
    }

    /// `t.name` in a type (milestone I, plan §28.2): the associated type
    /// `name` of the one bound (or `impl`) of `t` that has one; reported
    /// when none has, or several have.
    pub fn project_named(&self, t: &Type, name: &str, span: Span, diags: &mut Diags) -> Type {
        let cands = self.assoc_cands(t, name);
        let shown = self.show(t).to_string();
        match cands.len() {
            1 => {
                let (inst, a) = &cands[0];
                match crate::gtraits::project(t, inst, *a, self.defs()) {
                    Some(x) => {
                        self.record_projection(t, inst, *a, span, &x);
                        x
                    }
                    None => {
                        let mut d = Diag::error(span, format!("`{shown}.{name}` can't be worked out here")).note(None, "its bound's associated type isn't known in this item");
                        // (Deeper than klc makes projections: the third
                        // verification's NIT 1.)
                        if shown.matches('.').count() >= 3 {
                            d = d.note(None, format!("klc follows a type parameter's associated types {} levels deep (4 where more than one leads further)", MAX_PROJ_DEPTH + 1));
                        }
                        diags.push(d);
                        Type::Error
                    }
                }
            }
            0 => {
                let mut have: Vec<String> = Vec::new();
                match t {
                    Type::Param(p) => {
                        for bi in &self.params[*p].insts {
                            for x in &self.traits.defs[bi.trait_.0].assoc {
                                if !have.contains(&x.name) {
                                    have.push(x.name.clone());
                                }
                            }
                        }
                    }
                    _ => {
                        for (i, _) in self.all_assoc_of(t) {
                            have.push(i);
                        }
                    }
                }
                let mut d = Diag::error(span, format!("`{shown}` has no associated type `{name}`"));
                d = if have.is_empty() {
                    match t {
                        // (The name asked for, not `Iterator`'s `Item`: the
                        // second verification's MAJOR 1.)
                        Type::Param(_) => d.note(None, format!("its bounds give it none: an associated type comes from a bound's trait (`{shown}: Tr` gives `{shown}.{name}` when trait `Tr` declares `type {name};`), and a bound of a method's own `where` only in that method")),
                        _ => d.note(None, format!("no trait `{shown}` implements gives it one")),
                    }
                } else {
                    let list = have.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ");
                    let whose = if matches!(t, Type::Param(_)) { "its bounds give it" } else { "its `impl`s give it" };
                    d.note(None, format!("{whose} {list}"))
                };
                diags.push(d.did_you_mean(name, span, have.iter().map(String::as_str)));
                Type::Error
            }
            _ => {
                let names: Vec<String> = cands.iter().map(|(i, _)| self.inst_text(i, t)).collect();
                let forms: Vec<String> = names.iter().map(|n| format!("`<{shown} as {n}>.{name}`")).collect();
                let mut d = Diag::error(span, format!("`{shown}.{name}` could be {}: say which", names.iter().map(|n| format!("`{n}`'s")).collect::<Vec<_>>().join(" or ")))
                    .help(format!("write {}", forms.join(" or ")));
                // The fixes: the qualified form for each (the whole path).
                if let Some(text) = self.text_of(Span { lo: span.lo.saturating_sub(shown.len() as u32 + 1), hi: span.hi })
                    && text.starts_with(&shown)
                {
                    let whole = Span { lo: span.lo - shown.len() as u32 - 1, hi: span.hi };
                    for n in &names {
                        d = d.fix(format!("write `<{shown} as {n}>.{name}`"), vec![(whole, format!("<{shown} as {n}>.{name}"))]);
                    }
                }
                diags.push(d);
                Type::Error
            }
        }
    }

    /// For the editor (milestone I): the projection of `t`'s associated
    /// type `a` of `inst` at `span` is `x`, given by the `impl` of `t`'s
    /// head where it is known.
    fn record_projection(&self, t: &Type, inst: &TraitInst, a: usize, span: Span, x: &Type) {
        if !crate::ide::on() {
            return;
        }
        let imp = if matches!(t, Type::Param(_)) { None } else { crate::gtraits::impl_for_inst(t, inst, &self.defs()).map(|(i, _)| i) };
        crate::ide::assoc(span, crate::ide::Def::AssocType(inst.trait_, a), imp, x);
    }

    /// The associated types the `impl`s of `t`'s head give it: (name, the
    /// trait).
    fn all_assoc_of(&self, t: &Type) -> Vec<(String, TraitId)> {
        let d = self.defs();
        let Some(h) = crate::types::head_of(t, &d) else { return Vec::new() };
        let mut out = Vec::new();
        for im in &self.traits.impls {
            if im.head == h && im.trait_.0 != usize::MAX && !im.derived {
                for x in &self.traits.defs[im.trait_.0].assoc {
                    out.push((x.name.clone(), im.trait_));
                }
            }
        }
        out
    }

    /// A trait instance as written in a message: `ops.Add<i64>`,
    /// `Iterator<Item = u8>`, the defaults left out where they are `Self`
    /// = `self_ty` (`ops.Add`).
    pub fn inst_text(&self, i: &TraitInst, self_ty: &Type) -> String {
        // The `Fn` traits (milestone J) as they are written: `Fn(i64) ->
        // bool`, the result from the `FnOnce` binding (a parameter's own
        // when it is the parameter's bound).
        let l = &self.traits.lang;
        if l.fn_kind(i.trait_).is_some()
            && let Some(a) = i.args.first()
            && let Some(ps) = crate::types::fn_args(a, &self.defs())
        {
            let n = self.trait_name(i.trait_);
            let ps: Vec<String> = ps.iter().map(|t| self.show(t).to_string()).collect();
            let out = i.bindings.iter().find(|(k, _)| *k == 0).map(|(_, t)| t.clone()).or_else(|| match self_ty {
                Type::Param(p) => self.params.get(*p).and_then(|pd| pd.insts.iter().find(|j| Some(j.trait_) == l.fn_once && j.args == i.args).and_then(|j| j.bindings.iter().find(|(k, _)| *k == 0).map(|(_, t)| t.clone()))),
                _ => None,
            });
            let ret = match out {
                Some(Type::Unit) | None => String::new(),
                Some(t) => format!(" -> {}", self.show(&t)),
            };
            return format!("{n}({}){ret}", ps.join(", "));
        }
        let td = &self.traits.defs[i.trait_.0];
        let mut parts: Vec<String> = Vec::new();
        // Trailing arguments equal to their defaults are left out.
        let mut keep = i.args.len();
        while keep > 0 {
            let k = keep - 1;
            let Some(Some(def)) = td.defaults.get(k) else { break };
            let mut map = vec![(td.self_param, self_ty.clone())];
            map.extend(td.params.iter().copied().zip(i.args.iter().cloned()));
            if crate::types::subst(def, &map, self.defs()) != i.args[k] {
                break;
            }
            keep -= 1;
        }
        parts.extend(i.args[..keep].iter().map(|a| self.show(a).to_string()));
        parts.extend(i.bindings.iter().map(|(a, t)| format!("{} = {}", td.assoc.get(*a).map_or("?", |x| x.name.as_str()), self.show(t))));
        let n = self.trait_name(i.trait_);
        if parts.is_empty() { n } else { format!("{n}<{}>", parts.join(", ")) }
    }

    /// `<X as Trait<A>>.Name.More` in a type (milestone I).
    pub fn resolve_qualified(&self, x: &TypeExpr, b: &ast::BoundRef, names: &[ast::Ident], span: Span, sc: Scope, diags: &mut Diags) -> Type {
        let t = self.resolve_in(x, Scope { behind_ptr: false, ..sc }, diags);
        if t.contains_error() {
            return Type::Error;
        }
        let Some((inst, extra)) = self.resolve_bound(b, &t, sc, diags) else { return Type::Error };
        let _ = extra;
        let first = &names[0];
        let Some((decl, a)) = crate::gtraits::assoc_named(&inst, &first.name, &t, &self.defs()) else {
            let td = &self.traits.defs[inst.trait_.0];
            let have: Vec<&str> = td.assoc.iter().map(|x| x.name.as_str()).collect();
            let mut d = Diag::error(first.span, format!("trait `{}` has no associated type `{}`", self.trait_name(inst.trait_), first.name));
            if !have.is_empty() {
                d = d.note(None, format!("its associated types are: {}", have.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")));
            }
            diags.push(d.did_you_mean(&first.name, first.span, have.iter().copied()));
            return Type::Error;
        };
        let os = self.os_module().is_some();
        if let Err(w) = crate::gtraits::satisfies_inst(&t, &inst, &self.defs(), os) {
            let shown = self.show(&t).to_string();
            let mut d = Diag::error(span, format!("`{shown}` isn't `{}`", self.inst_text(&inst, &t)));
            if let crate::check::ops::Why::BoundInst(p, _) | crate::check::ops::Why::Bound(p, _) = w {
                d = d.note(Some(self.params[p].span), format!("`{}` is declared here, without that bound", self.params[p].name));
            }
            diags.push(d);
            return Type::Error;
        }
        let mut ty = crate::gtraits::project(&t, &decl, a, self.defs()).unwrap_or(Type::Error);
        self.record_projection(&t, &decl, a, first.span, &ty);
        for n in &names[1..] {
            if ty.contains_error() {
                return Type::Error;
            }
            ty = self.project_named(&ty, &n.name, n.span, diags);
        }
        ty
    }

    /// A bound (or supertrait, `impl` trait, qualified form's trait) as a
    /// trait instance for `Self` = `self_ty` (milestone I): its arguments
    /// resolved in scope `sc`, the defaults filled in, its bindings by
    /// associated type; and the instances of supertraits whose associated
    /// types its bindings name (`T: Num<Output = T>`, `Output` being
    /// `ops.Add`'s). None after an error (reported).
    pub fn resolve_bound(&self, b: &ast::BoundRef, self_ty: &Type, sc: Scope, diags: &mut Diags) -> Option<(TraitInst, Vec<TraitInst>)> {
        self.resolve_bound_for(b, self_ty, None, sc, diags)
    }

    /// `resolve_bound`, with the bounded type `bounded` (when it isn't
    /// `self_ty`) standing for `Self` in the trait's defaults: an
    /// associated type's bound, `type U: ops.Add`, is `ops.Add<Self.U>`, as
    /// in Rust (KF1; SH2a2's built review, NIT 6).
    pub fn resolve_bound_for(&self, b: &ast::BoundRef, self_ty: &Type, bounded: Option<&Type>, sc: Scope, diags: &mut Diags) -> Option<(TraitInst, Vec<TraitInst>)> {
        let tid = self.trait_named(&b.name.name, b.name.span)?;
        // The `Fn` traits (milestone J, plan §30.3, §30.4.2): only Rust's
        // parenthesized sugar names their arguments, and only they take it.
        let fn_kind = self.traits.lang.fn_kind(tid);
        if let Some(open) = b.paren
            && fn_kind.is_none()
        {
            let tname = self.trait_name(tid);
            diags.push(Diag::error(b.name.span.to(open), format!("`{tname}(...)`: only `Fn`, `FnMut` and `FnOnce` take their arguments in parentheses")).help(format!("write `{tname}<...>`")));
            return None;
        }
        // (The prelude names them so: `FnMut<Args>: FnOnce<Args>`.)
        let in_prelude = self.mods.list.get(self.mods.at(b.span.lo)).is_some_and(|m| m.name == crate::modules::PRELUDE);
        if let Some(k) = fn_kind
            && b.paren.is_none()
            && !in_prelude
        {
            let tname = self.trait_name(tid);
            let mut d = Diag::error(b.span, format!("`{tname}`'s argument types are written in parentheses: `{tname}(i64) -> i64`"));
            // `Fn<(A, B)>` (Rust's unstable form): the fix.
            if let [a] = &b.args[..]
                && b.bindings.is_empty()
            {
                let inner = match &a.kind {
                    ast::TypeExprKind::Tuple(ts) => ts.iter().map(crate::parser::type_text).collect::<Vec<_>>().join(", "),
                    ast::TypeExprKind::Unit => String::new(),
                    _ => crate::parser::type_text(a),
                };
                let fixed = format!("{tname}({inner})");
                d = d.fix(format!("write `{fixed}`"), vec![(b.span, fixed.clone())]).help(format!("write `{fixed}`"));
            } else {
                d = d.note(None, "Rust's angle-bracket form of these traits is unstable; Kl has only the parentheses");
            }
            let _ = k;
            diags.push(d);
            return None;
        }
        if fn_kind.is_some() && b.paren.is_some() {
            crate::ide::use_(b.name.span, crate::ide::Def::Trait(tid));
            return self.resolve_fn_bound(tid, b, self_ty, sc, diags);
        }
        // For the editor (the tools review's T10: a `where` predicate's and
        // a qualified type's trait are uses of it).
        crate::ide::use_(b.name.span, if tid.prelude() { crate::ide::Def::Builtin(tid.name()) } else { crate::ide::Def::Trait(tid) });
        let td = &self.traits.defs[tid.0];
        let tname = self.trait_name(tid);
        let sci = Scope { behind_ptr: false, ..sc };
        let mut args: Vec<Type> = Vec::new();
        for a in &b.args {
            let t = self.resolve_in(a, sci, diags);
            if t.contains_error() {
                return None;
            }
            if !self.type_arg_ok(&t, a.span, diags) {
                return None;
            }
            args.push(t);
        }
        let n = td.params.len();
        if args.len() > n {
            let d = if n == 0 {
                Diag::error(b.span, format!("`{tname}` takes no type arguments")).help(format!("write `{tname}`"))
            } else {
                Diag::error(b.span, format!("`{tname}` takes {n} type argument{}, but {} {} given", if n == 1 { "" } else { "s" }, args.len(), if args.len() == 1 { "was" } else { "were" }))
            };
            diags.push(d);
            return None;
        }
        // The defaults, with `Self` and the arguments before them.
        while args.len() < n {
            let k = args.len();
            let Some(Some(def)) = td.defaults.get(k) else {
                let names: Vec<&str> = td.params.iter().map(|&p| self.params[p].name.as_str()).collect();
                diags.push(
                    Diag::error(b.span, format!("`{tname}` takes {n} type argument{} (`{}`), but {} {} given", if n == 1 { "" } else { "s" }, names.join(", "), args.len(), if args.len() == 1 { "was" } else { "were" }))
                        .help(format!("write `{tname}<{}>`", vec!["TYPE"; n].join(", "))),
                );
                return None;
            };
            let mut map = vec![(td.self_param, bounded.unwrap_or(self_ty).clone())];
            map.extend(td.params.iter().copied().zip(args.iter().cloned()));
            args.push(crate::types::subst(def, &map, self.defs()));
        }
        let mut inst = TraitInst { trait_: tid, args, bindings: Vec::new() };
        let mut extra: Vec<TraitInst> = Vec::new();
        for (name, te) in &b.bindings {
            let t = self.resolve_in(te, sci, diags);
            if t.contains_error() {
                return None;
            }
            // A view in a binding: klc's library files only (milestone LT2,
            // plan §38.29.13.1, LD248: `Copied`'s `I: Iterator<Item =
            // *const T>`, `sum_ref_of`'s); a program's stays refused (LD211).
            let library_view = crate::types::view_like(&t, &self.defs()) && self.mods.list.get(self.mods.at(te.span.lo)).is_some_and(|m| m.builtin);
            if !library_view && !self.type_arg_ok(&t, te.span, diags) {
                return None;
            }
            let Some((decl, a)) = crate::gtraits::assoc_named(&inst, &name.name, self_ty, &self.defs()) else {
                let have: Vec<&str> = td.assoc.iter().map(|x| x.name.as_str()).collect();
                let mut d = Diag::error(name.span, format!("`{tname}` has no associated type `{}`", name.name));
                d = if have.is_empty() { d.note(None, format!("`{tname}` has no associated types")) } else { d.note(None, format!("its associated types are: {}", have.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", "))) };
                diags.push(d.did_you_mean(&name.name, name.span, have.iter().copied()));
                return None;
            };
            let target = if decl.same_trait(&inst) { &mut inst } else {
                if !extra.iter().any(|x| x.same_trait(&decl)) {
                    extra.push(decl.clone());
                }
                extra.iter_mut().find(|x| x.same_trait(&decl)).unwrap()
            };
            if target.bindings.iter().any(|(x, _)| *x == a) {
                diags.push(Diag::error(name.span, format!("`{}` is bound twice", name.name)));
                return None;
            }
            crate::ide::assoc(name.span, crate::ide::Def::AssocType(decl.trait_, a), None, &t);
            target.bindings.push((a, t));
            target.bindings.sort_by_key(|x| x.0);
        }
        Some((inst, extra))
    }

    /// A bound `Fn(A, B) -> R` (milestone J, plan §30.4.2): the trait's
    /// `Args` is the tuple of the parameter types (`()` for none), never
    /// checked as a value type (it may hold views, or owners and views);
    /// `Output` is bound to `R` (`()` without the arrow), which may be `()`
    /// but never a view or `!`.
    fn resolve_fn_bound(&self, tid: TraitId, b: &ast::BoundRef, self_ty: &Type, sc: Scope, diags: &mut Diags) -> Option<(TraitInst, Vec<TraitInst>)> {
        let sci = Scope { behind_ptr: false, ..sc };
        let tname = self.trait_name(tid);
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
        if r == Type::Never {
            diags.push(Diag::error(rte.span, format!("`{tname}(...) -> !`: a closure's result can't be `!`")).note(None, "a function value with a `!` result has none of the `Fn` traits: its result could never be passed on"));
            return None;
        }
        if crate::types::view_like(&r, &self.defs()) {
            diags.push(Diag::error(rte.span, format!("a closure can't return a view in Kl yet (`-> {}`): return an index, a copy or an owned value", self.show(&r))).note(None, "a closure's result can't hold a view of its parameters or of what it captures (views in structs, milestone V, will allow it)"));
            return None;
        }
        let inst = TraitInst { trait_: tid, args: vec![args.clone()], bindings: Vec::new() };
        // `Output` is `FnOnce`'s: bound on the `FnOnce` instance.
        let once = self.traits.lang.fn_once?;
        let out = TraitInst { trait_: once, args: vec![args], bindings: vec![(0, r)] };
        let _ = self_ty;
        if tid == once {
            return Some((out, Vec::new()));
        }
        Some((inst, vec![out]))
    }

    /// The instances `written` (for `Self` = `self_ty`) closed under their
    /// traits' supertraits, merged per (trait, arguments) with their
    /// bindings joined (plan §28.3.1, the review's m8); the conflicting
    /// bindings: (trait, associated type, one, the other).
    pub fn close_insts(&self, written: &[TraitInst], self_ty: &Type) -> (Vec<TraitInst>, Vec<(TraitId, usize, Type, Type)>) {
        let d = self.defs();
        let mut out: Vec<TraitInst> = Vec::new();
        let mut conflicts = Vec::new();
        let mut todo: Vec<TraitInst> = written.to_vec();
        todo.reverse();
        let mut guard = 0;
        while let Some(i) = todo.pop() {
            guard += 1;
            if guard > 512 {
                break;
            }
            let Some(td) = self.traits.defs.get(i.trait_.0) else { continue };
            // (A generic trait named before its arguments were resolved:
            // a placeholder, `bound_instances` gives the instance.)
            if i.args.len() != td.params.len() {
                continue;
            }
            match out.iter_mut().find(|x| x.same_trait(&i)) {
                Some(x) => {
                    for (a, t) in &i.bindings {
                        match x.bindings.iter().find(|(b, _)| b == a) {
                            Some((_, u)) if u != t => conflicts.push((i.trait_, *a, u.clone(), t.clone())),
                            Some(_) => {}
                            None => {
                                x.bindings.push((*a, t.clone()));
                                x.bindings.sort_by_key(|y| y.0);
                            }
                        }
                    }
                    continue;
                }
                None => out.push(i.clone()),
            }
            if i.trait_.prelude() {
                for &s in i.trait_.implies() {
                    todo.push(TraitInst::bare(s));
                }
                continue;
            }
            let map = crate::gtraits::trait_map(&i, self_ty, &d);
            for s in &td.super_insts {
                todo.push(s.subst(&map, d));
            }
            // (Supertraits named without arguments, before their instances
            // are known: W's ids.)
            for &s in &td.supers {
                if !td.super_insts.iter().any(|x| x.trait_ == s) {
                    todo.push(TraitInst::bare(s));
                }
            }
        }
        (out, conflicts)
    }

    /// Give type parameter `p` the bound instances `insts` (milestone I):
    /// its `insts` closed, `bounds` their traits, and its projection
    /// parameters made (plan §28.3.2). Conflicting bindings are reported
    /// at `span`.
    pub(in crate::names) fn bound_param(&mut self, p: ParamId, insts: Vec<TraitInst>, span: Span, depth: usize, diags: &mut Diags) {
        let me = Type::Param(p);
        let mut all = self.params[p].insts.clone();
        all.extend(insts);
        let (closed, conflicts) = self.close_insts(&all, &me);
        for (t, a, x, y) in conflicts {
            let an = self.traits.defs[t.0].assoc.get(a).map_or("?".to_string(), |z| z.name.clone());
            diags.push(Diag::error(span, format!("`{}.{an}` is bound to two types: `{}` and `{}`", self.params[p].name, self.show(&x), self.show(&y))).note(None, "an associated type has one value per type"));
        }
        let mut bounds = self.params[p].bounds.clone();
        for i in &closed {
            bounds = bounds.with_supers(i.trait_, &self.traits);
        }
        self.params[p].bounds = bounds;
        self.params[p].insts = closed.clone();
        self.make_projs(p, depth);
    }

    /// The projection parameters of `p` (milestone I): one per (bound
    /// instance, associated type) without a binding, bounded by the
    /// associated type's declared bounds; their own, `depth` levels deep.
    pub(in crate::names) fn make_projs(&mut self, p: ParamId, depth: usize) {
        // Projections are made 4 levels deep, as I-a made them; a chain
        // that doesn't branch (one associated type to follow: `type N:
        // Nest`) is followed on to 16 levels, so a recursive associated
        // type works as deep as a program goes in practice; deeper, a use
        // is an error that says so (the second verification's MAJOR 4:
        // I-a stopped at 4 and lowering panicked). (A branching one stays
        // at 4: its projections multiply each level.)
        let root = match self.params[p].of {
            ParamOf::Projection(r) => r,
            _ => p,
        };
        // The open associated types that lead further: a bound of a trait
        // with associated types of its own (`type N: Nest`). A leaf (`type
        // Val;`, `type Val: Copy`) or a supertrait's `Item` doesn't branch
        // (the third verification's MINOR 2).
        let leading: usize = if depth > 3 {
            self.params[p]
                .insts
                .iter()
                .map(|i| {
                    self.traits.defs.get(i.trait_.0).map_or(0, |td| {
                        td.assoc.iter().enumerate().filter(|(a, at)| crate::gtraits::binding(i, *a).is_none() && at.bounds.iter().any(|b| self.traits.defs.get(b.trait_.0).is_some_and(|bt| !bt.assoc.is_empty()))).count()
                    })
                })
                .sum()
        } else {
            0
        };
        if depth > MAX_PROJ_DEPTH || (depth > 3 && leading > 1) {
            // (Where the projections stop, for the error at a use past
            // them, `proj_stops`.)
            if leading > 0 && !self.proj_stops.iter().any(|(r, q, _)| *r == root && *q == p) {
                self.proj_stops.push((root, p, if depth > MAX_PROJ_DEPTH { MAX_PROJ_DEPTH + 1 } else { 4 }));
            }
            return;
        }
        let me = Type::Param(p);
        let insts = self.params[p].insts.clone();
        for inst in &insts {
            let Some(td) = self.traits.defs.get(inst.trait_.0) else { continue };
            let assoc: Vec<AssocType> = td.assoc.clone();
            for (a, at) in assoc.iter().enumerate() {
                if crate::gtraits::binding(inst, a).is_some() {
                    continue;
                }
                let bare = TraitInst { bindings: Vec::new(), ..inst.clone() };
                if crate::gtraits::proj_param(&me, &bare, a, &self.defs()).is_some() {
                    continue;
                }
                // `T.Item`, or `<T as ops.Add>.Output` when another bound
                // of `T` has an `Output` too.
                let clash = insts.iter().filter(|x| !x.same_trait(inst)).any(|x| self.traits.defs[x.trait_.0].assoc.iter().any(|y| y.name == at.name));
                let pname = self.params[p].name.clone();
                let name = if clash { format!("<{pname} as {}>.{}", self.inst_text(&bare, &me), at.name) } else { format!("{pname}.{}", at.name) };
                let q = self.params.len();
                let (span, decl) = (self.params[p].span, self.params[p].decl);
                let mut pd = crate::types::ParamDef::new(name, Vec::new(), Bounds::default(), span, decl, ParamOf::Projection(root));
                pd.proj = Some((me.clone(), bare.clone(), a));
                self.params.push(pd);
                // Its declared bounds, `Self` the owner.
                let mut map = crate::gtraits::trait_map(&bare, &me, &self.defs());
                // (`Self` written in the bound's own arguments is the
                // owner, as in Rust; a trait's default `Self` there is the
                // projection, KF1.)
                if let Some(ph) = self.assoc_self(inst.trait_, a) {
                    map.push((ph, Type::Param(q)));
                }
                let bs: Vec<TraitInst> = at.bounds.iter().map(|b| b.subst(&map, self.defs())).collect();
                let written: Vec<TraitId> = bs.iter().map(|b| b.trait_).collect();
                self.params[q].written = written;
                self.params[q].written_insts = bs.clone();
                self.bound_param(q, bs, span, depth + 1, &mut Diags::default());
            }
        }
    }
}

/// The bounds with arguments, the traits' parameters' defaults,
/// supertraits and associated items, the `where` clauses and the `impl`s'
/// trait arguments and associated values (milestone I; step 4t', after the
/// `impl` heads, before the signatures).
pub(super) fn bound_instances(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    // 1. The traits: defaults, supertraits' instances, associated types'
    //    bounds and constants' types, over `Self` and the parameters.
    for item in &module.items {
        let Item::Trait(t) = item else { continue };
        let Some(&tid) = g.trait_ids.get(&t.name.name) else { continue };
        if g.traits.defs[tid.0].span != t.name.span {
            continue;
        }
        let td = g.traits.defs[tid.0].clone();
        let mut scope = vec![td.self_param];
        scope.extend(td.params.iter().copied());
        for (k, tp) in t.params.iter().enumerate() {
            let Some(de) = &tp.default else { continue };
            // A default names `Self` and the parameters before it.
            let sc = Scope { params: &scope[..1 + k], self_ty: None, behind_ptr: false };
            if let Some(later) = t.params[k..].iter().find(|x| crate::names::expr_type_names(de, &x.name.name)) {
                diags.push(Diag::error(de.span, format!("the default of `{}` names `{}`, a parameter after it", tp.name.name, later.name.name)).note(None, "a default may name `Self` and the parameters before it"));
                continue;
            }
            let ty = g.resolve_in(de, sc, diags);
            if !ty.contains_error() && g.type_arg_ok(&ty, de.span, diags) {
                g.traits.defs[tid.0].defaults[k] = Some(ty);
            }
        }
    }
    // (Every trait's defaults first: a supertrait may be another module's
    // trait named without its defaulted arguments.)
    for item in &module.items {
        let Item::Trait(t) = item else { continue };
        let Some(&tid) = g.trait_ids.get(&t.name.name) else { continue };
        if g.traits.defs[tid.0].span != t.name.span {
            continue;
        }
        let td = g.traits.defs[tid.0].clone();
        let mut scope = vec![td.self_param];
        scope.extend(td.params.iter().copied());
        let me = Type::Param(td.self_param);
        let sc = Scope { params: &scope, self_ty: None, behind_ptr: false };
        let mut supers = Vec::new();
        for s in &t.supers {
            if let Some((i, extra)) = g.resolve_bound(s, &me, sc, diags) {
                if i.trait_ == TraitId::Drop {
                    continue;
                }
                supers.push(i);
                supers.extend(extra);
            }
        }
        g.traits.defs[tid.0].super_insts = supers;
        for (a, at) in t.assoc.iter().enumerate() {
            // A default `Self` in its bounds' traits (`Rhs` of `type U:
            // ops.Add`) is the associated type, `Self.U`, not the trait's
            // `Self` (KF1; SH2a2's built review, NIT 6): a placeholder
            // parameter, the projection, kept only when a bound uses it;
            // where the bounds are given a type it becomes that type
            // (`assoc_self`).
            let ph = g.params.len();
            let mut pd = crate::types::ParamDef::new(format!("Self.{}", at.name.name), Vec::new(), Bounds::default(), at.name.span, at.name.span, ParamOf::Projection(td.self_param));
            pd.proj = Some((me.clone(), td.own_inst(tid), a));
            g.params.push(pd);
            let mut bs = Vec::new();
            for b in &at.bounds {
                if let Some((i, extra)) = g.resolve_bound_for(b, &me, Some(&Type::Param(ph)), sc, diags) {
                    bs.push(i);
                    bs.extend(extra);
                }
            }
            if g.params.len() == ph + 1 && !bs.iter().any(|b| inst_mentions(b, ph, &g.defs())) {
                g.params.pop();
            }
            g.traits.defs[tid.0].assoc[a].bounds = bs;
        }
    }
    // Each trait's `Self`: its own instance, closed.
    for t in 0..g.traits.defs.len() {
        let tid = TraitId(t);
        let sp = g.traits.defs[t].self_param;
        let own = g.traits.defs[t].own_inst(tid);
        let (closed, _) = g.close_insts(std::slice::from_ref(&own), &Type::Param(sp));
        g.params[sp].insts = closed;
        // (A call of its method needs `Self: Trait<args>`: check_bounds.)
        g.params[sp].written_insts = vec![own];
    }
    // Then its projection parameters, and its constants' types (which may
    // name them).
    for t in 0..g.traits.defs.len() {
        let sp = g.traits.defs[t].self_param;
        g.make_projs(sp, 0);
    }
    for item in &module.items {
        let Item::Trait(t) = item else { continue };
        let Some(&tid) = g.trait_ids.get(&t.name.name) else { continue };
        if g.traits.defs[tid.0].span != t.name.span {
            continue;
        }
        let mut scope = vec![g.traits.defs[tid.0].self_param];
        scope.extend(g.traits.defs[tid.0].params.iter().copied());
        for (c, cd) in t.consts.iter().enumerate() {
            let sc = Scope { params: &scope, self_ty: None, behind_ptr: false };
            let ty = g.resolve_in(&cd.ty, sc, diags);
            g.traits.defs[tid.0].consts[c].ty = ty.clone();
            if let Some(v) = &cd.value {
                let k = g.traits.values.len();
                g.traits.values.push(crate::types::ConstValue { name: cd.name.name.clone(), ty, params: scope.clone(), self_ty: None, span: cd.name.span });
                g.const_exprs.push(v.clone());
                g.traits.defs[tid.0].consts[c].default = Some(k);
            }
        }
    }
    // 2. The `impl`s' trait arguments (their parameters' bounds may name
    //    them only after: `impl<T: Add> Tr<T> for S<T>` needs none).
    impl_args(g, module, diags);
    // 3. Each type parameter's bounds with arguments, in order, so that a
    //    later bound may name an earlier parameter's projection.
    let mut todo: Vec<(ParamId, Vec<ParamId>, Option<Type>)> = Vec::new();
    for (i, im) in g.traits.impls.iter().enumerate() {
        let _ = i;
        for &p in &im.params {
            todo.push((p, im.params.clone(), Some(im.ty.clone())));
        }
    }
    for f in 0..g.funcs.len() {
        let self_ty = g.impl_self(f);
        for &p in &g.funcs[f].generics {
            todo.push((p, g.funcs[f].generics.clone(), self_ty.clone()));
        }
    }
    // (An `impl`'s method's own parameters after the `impl`s' associated
    // types, below: their bounds may name `Self.Out`, which only the
    // `impl`'s value gives, as a `where` may: the verification of I-b's
    // tools fixes, MINOR 1, Rust's rule.)
    let own_of_impl_method = |p: ParamId| {
        (0..g.funcs.len()).any(|f| matches!(g.funcs[f].trait_fn, Some(TraitFn::Impl(..))) && g.funcs[f].generics[g.funcs[f].impl_generics.min(g.funcs[f].generics.len())..].contains(&p))
    };
    let (later, todo): (Vec<_>, Vec<_>) = todo.into_iter().partition(|(p, _, _)| own_of_impl_method(*p));
    let mut done: Vec<ParamId> = Vec::new();
    param_bounds(g, todo, &mut done, diags);
    // Every other parameter's projections (bounds without arguments of
    // traits with associated types: `T: Shape`).
    for p in 0..g.params.len() {
        if !matches!(g.params[p].of, ParamOf::Projection(_)) && g.params[p].proj.is_none() && !later.iter().any(|(q, _, _)| *q == p) {
            let me = Type::Param(p);
            if g.params[p].insts.iter().any(|i| !g.traits.defs.get(i.trait_.0).is_some_and(|td| td.assoc.is_empty())) {
                let _ = me;
                g.make_projs(p, 0);
            }
        }
    }
    // 4. `where` clauses: the `impl`s' first, then (5) the `impl`s'
    //    associated types and constants, then the functions', so that a
    //    method's `where` can name a projection of `Self` through its
    //    `impl`'s value (`where Self.Item: Ord`, milestone I-b: the core
    //    review's MINOR 2).
    for item in &module.items {
        if let Item::Impl(i) = item {
            let Some(&idx) = g.impl_ids.get(&i.id) else { continue };
            let scope = g.traits.impls[idx].params.clone();
            let self_ty = g.traits.impls[idx].ty.clone();
            let mut assumed = Vec::new();
            for w in &i.wheres {
                where_pred(g, w, &scope, Some(&self_ty), &mut assumed, None, false, None, diags);
            }
            g.traits.impls[idx].wheres = assumed;
        }
    }
    // 5. The `impl`s' associated types and constants.
    impl_assoc(g, module, diags);
    // Then the `impl`s' methods' own parameters' bounds (above), and their
    // projections.
    param_bounds(g, later, &mut done, diags);
    for p in 0..g.params.len() {
        if !matches!(g.params[p].of, ParamOf::Projection(_)) && g.params[p].proj.is_none() && g.params[p].insts.iter().any(|i| !g.traits.defs.get(i.trait_.0).is_some_and(|td| td.assoc.is_empty())) {
            g.make_projs(p, 0);
        }
    }
    // (Each function's predicates' spans: which of its `wheres` each
    // wrote.)
    let mut spans: Vec<(usize, std::ops::Range<usize>, Span)> = Vec::new();
    for item in &module.items {
        if let Item::Fn(f) = item {
            let Some(&id) = g.func_ids.get(&f.name.name) else { continue };
            if g.funcs[id].span != f.name.span {
                continue;
            }
            let scope = g.funcs[id].generics.clone();
            let self_ty = g.impl_self(id);
            // (An inherent `impl`'s `where` first, so a method's own may
            // name what it gives: the third verification's MINOR 1.)
            let mut preds: Vec<&ast::WherePred> = Vec::new();
            if let Some(md) = &f.method
                && md.trait_.is_none()
            {
                preds.extend(md.wheres.iter());
            }
            preds.extend(f.wheres.iter());
            let mut assumed = Vec::new();
            // (The parameters it shares with its trait or `impl`: a
            // bound on their projections is its own, milestone I-b.)
            let shared = scope[..g.funcs[id].impl_generics].to_vec();
            let impl_method = matches!(g.funcs[id].trait_fn, Some(TraitFn::Impl(..)));
            let mut local = Vec::new();
            let mut local_assume = Vec::new();
            // (The method's own bounds so far stay in force while the rest
            // of its `where` is resolved, so `where I.A: It, I.A.Item: Copy`
            // names `I.A.Item`: the second verification's MAJOR 1.)
            // (The local assumptions installed sit at the end of the global
            // list while each predicate is resolved; it may add global ones
            // after them, so they are taken out by position after it.)
            let mut installed: Vec<(ParamId, crate::types::ParamDef)> = Vec::new();
            let mut n_installed = 0;
            // (In any order: a predicate whose type names a projection a
            // later one gives waits for it, as Rust resolves a `where` as a
            // whole; the third verification's NIT 2.)
            let mut pending: std::collections::VecDeque<&ast::WherePred> = preds.into_iter().collect();
            let mut waited = 0;
            while let Some(w) = pending.pop_front() {
                if waited < pending.len() + 1 && !pending.is_empty() {
                    let sc = Scope { params: &scope, self_ty: self_ty.as_ref(), behind_ptr: false };
                    let mut quiet = Diags::default();
                    if crate::ide::unrecorded(|| g.resolve_in(&w.ty, sc, &mut quiet)).contains_error() {
                        pending.push_back(w);
                        waited += 1;
                        continue;
                    }
                }
                waited = 0;
                let start = g.traits.assumptions.len() - n_installed;
                let k = assumed.len();
                where_pred(g, w, &scope, self_ty.as_ref(), &mut assumed, Some((&shared, &mut local)), impl_method, Some(&mut local_assume), diags);
                spans.push((id, k..assumed.len(), w.span));
                for (p, d) in installed.drain(..).rev() {
                    g.params[p] = d;
                }
                for (p, d) in g.bounded_defs(&local) {
                    installed.push((p, std::mem::replace(&mut g.params[p], d)));
                }
                g.traits.assumptions.drain(start..start + n_installed);
                g.traits.assumptions.extend(local_assume.iter().cloned());
                n_installed = local_assume.len();
            }
            for (p, d) in installed.drain(..).rev() {
                g.params[p] = d;
            }
            let n = g.traits.assumptions.len();
            g.traits.assumptions.truncate(n - n_installed);
            g.funcs[id].wheres = assumed;
            g.funcs[id].local_bounds = local;
            g.funcs[id].local_assumptions = local_assume;
        }
    }
    // The `impl`s' functions have their `impl`'s assumptions too.
    for f in 0..g.funcs.len() {
        if let Some(TraitFn::Impl(i, _)) = g.funcs[f].trait_fn {
            let mut w = g.traits.impls[i].wheres.clone();
            w.extend(g.funcs[f].wheres.clone());
            g.funcs[f].wheres = w;
        }
    }
    // An `impl`'s method may not require more than its trait's (Rust's
    // E0276; the core review's MAJOR 2): checked with the source texts
    // known, for the fix (check.rs, `impl_method_wheres`).
    g.where_spans = spans;
}

/// Each type parameter's bounds with arguments (`bound_instances`' step
/// 3), for the parameters of `todo` (with their scope and `Self`) not in
/// `done`.
fn param_bounds(g: &mut Globals, todo: Vec<(ParamId, Vec<ParamId>, Option<Type>)>, done: &mut Vec<ParamId>, diags: &mut Diags) {
    for (p, scope, self_ty) in todo {
        if done.contains(&p) {
            continue;
        }
        done.push(p);
        let Some(refs) = g.bound_refs.get(&p).cloned() else {
            // (Its bounds' supertraits with arguments: `T: Real` with `trait
            // Real: From<i16>`.)
            if g.params[p].insts.iter().any(|i| !i.trait_.prelude()) {
                let span = g.params[p].decl;
                g.bound_param(p, Vec::new(), span, 0, diags);
            }
            continue;
        };
        let sc = Scope { params: &scope, self_ty: self_ty.as_ref(), behind_ptr: false };
        let me = Type::Param(p);
        let mut insts: Vec<TraitInst> = Vec::new();
        let mut written_insts = g.params[p].written_insts.clone();
        for (tid, b) in refs {
            let Some((i, extra)) = g.resolve_bound(&b, &me, sc, diags) else { continue };
            if let Some(w) = written_insts.iter_mut().find(|w| w.trait_ == tid && w.args.is_empty() && w.bindings.is_empty()) {
                *w = i.clone();
            } else {
                written_insts.push(i.clone());
            }
            insts.push(i);
            insts.extend(extra);
        }
        g.params[p].written_insts = written_insts;
        let span = g.params[p].decl;
        g.bound_param(p, insts, span, 0, diags);
    }
}

/// An `impl`'s method whose `where` asks more than its trait's method's
/// (Rust's E0276): refused, since a call is checked against the trait's
/// method and would reach this one for types that don't meet it (the core
/// review's MAJOR 2; klc panicked or ordered unordered values). A
/// predicate is allowed when the trait's method has it (with `Self` the
/// `impl`'s type) or when it holds already by the `impl`'s bounds.
pub fn impl_method_wheres(g: &mut Globals, diags: &mut Diags) {
    let spans = g.where_spans.clone();
    for (fid, range, span) in &spans {
        let Some(TraitFn::Impl(i, mi)) = g.funcs[*fid].trait_fn else { continue };
        let im = &g.traits.impls[i];
        if im.trait_.0 == usize::MAX || mi == usize::MAX || im.derived {
            continue;
        }
        let td = &g.traits.defs[im.trait_.0];
        let Some(tm) = td.methods.get(mi) else { continue };
        let decl = &g.funcs[tm.func];
        let f = &g.funcs[*fid];
        let d = g.defs();
        let theirs = &decl.generics[decl.impl_generics.min(decl.generics.len())..];
        let mine = &f.generics[f.impl_generics.min(f.generics.len())..];
        let mut map: Vec<(ParamId, Type)> = vec![(td.self_param, im.ty.clone())];
        map.extend(td.params.iter().copied().zip(im.trait_args.iter().cloned()));
        map.extend(theirs.iter().zip(mine).map(|(a, b)| (*a, Type::Param(*b))));
        // The trait method's predicates, substituted: put in force while
        // the `impl`'s method's are asked of them, so what they imply
        // through supertraits, bindings and `impl`s counts (Rust's rule;
        // the verifications' MAJOR 4 and the second's MAJOR 2).
        let wanted: Vec<(Type, TraitInst)> = decl.wheres.iter().map(|(t, inst)| (crate::types::subst(t, &map, d), inst.subst(&map, d))).collect();
        // (The `impl`'s own `where` comes first in the method's.)
        let own = im.wheres.len();
        let preds: Vec<(Type, TraitInst)> = range.clone().filter_map(|k| f.wheres.get(own + k).cloned()).collect();
        let (on_params, others): (Vec<(Type, TraitInst)>, Vec<(Type, TraitInst)>) = wanted.into_iter().partition(|(t, _)| matches!(t, Type::Param(_)));
        let on_params: Vec<(ParamId, TraitInst)> = on_params.into_iter().filter_map(|(t, i)| match t {
            Type::Param(p) => Some((p, i)),
            _ => None,
        }).collect();
        let mut installed = Vec::new();
        for (p, pd) in g.bounded_defs(&on_params) {
            installed.push((p, std::mem::replace(&mut g.params[p], pd)));
        }
        let n_assume = g.traits.assumptions.len();
        g.traits.assumptions.extend(others.iter().map(|(t, i)| (t.clone(), TraitInst { bindings: Vec::new(), ..i.clone() })));
        let failing: Vec<(Type, TraitInst)> = {
            let d = g.defs();
            // Each type as the bounds now in force give it: `I.A.Item` is
            // `i64` under the trait's `I.A: It<Item = i64>` (the third
            // verification's MAJOR 2).
            preds.into_iter().filter(|(ty, inst)| !ty.contains_error() && crate::gtraits::satisfies_inst(&normalized(ty, &d), inst, &d, false).is_err()).collect()
        };
        g.traits.assumptions.truncate(n_assume);
        for (p, pd) in installed.into_iter().rev() {
            g.params[p] = pd;
        }
        let im = &g.traits.impls[i];
        let td = &g.traits.defs[im.trait_.0];
        let tm = &td.methods[mi];
        let decl = &g.funcs[tm.func];
        for (ty, inst) in &failing {
            let (ty, inst) = (ty, inst);
            let tname = g.trait_name(im.trait_);
            let mname = &tm.name;
            let shown = g.show(ty).to_string();
            let it = g.inst_text(inst, ty);
            let mut dg = Diag::error(*span, format!("`{mname}` requires `{shown}: {it}`, which `{tname}.{mname}` doesn't"))
                .note(Some(decl.span), "the trait's method is declared here")
                .note(None, "a call is checked against the trait's method, so an `impl`'s method can't require more of its types than that (Rust's E0276)")
                .help(format!("remove it from the `where`, put it on the trait's method (`{tname}.{mname}`'s `where`, for every `impl`), or put `{shown}: {it}` on the `impl` (`impl<...> {tname} for ... where {shown}: {it}`), which then is for the types that have it"));
            // The fix: the whole `where` when this is its one predicate,
            // else the predicate and its comma.
            let before = g.text_before(span.lo);
            let after = g.text_of(Span { lo: span.hi, hi: span.hi + 64 }).or_else(|| g.text_of(Span { lo: span.hi, hi: span.hi + 1 })).unwrap_or_default();
            let trimmed = before.trim_end();
            let rest = after.trim_start();
            let comma = rest.starts_with(',');
            let after_comma = if comma { rest[1..].trim_start() } else { rest };
            if let Some(w) = trimmed.strip_suffix("where").filter(|w| !w.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
                && (after_comma.starts_with('{') || after_comma.starts_with(';'))
            {
                let lo = w.trim_end().len() as u32 + (span.lo - before.len() as u32);
                let hi = span.hi + (after.len() - after_comma.len()) as u32;
                let tail = if after_comma.starts_with('{') { " " } else { "" };
                dg = dg.fix("remove the `where`", vec![(Span { lo, hi }, tail.to_string())]);
            } else if comma {
                let hi = span.hi + (after.len() - after_comma.len()) as u32;
                dg = dg.fix("remove the predicate", vec![(Span { lo: span.lo, hi }, String::new())]);
            }
            diags.push(dg);
        }
    }
}

/// A `where` predicate (milestone I, plan §28.2): on a type parameter (or
/// a projection), its bounds; on another type holding a parameter of the
/// item, an assumption (`assumed`); on a type holding none, an error.
///
/// `shared`: a function's parameters that its trait or `impl` shares with
/// the other functions (`Self` of a trait's method, an `impl`'s), and the
/// list of the bounds its `where` puts on their projections, which hold in
/// its body alone (milestone I-b: `where Self.Item: Ord` on `max` doesn't
/// make `next` need `Ord`).
#[allow(clippy::type_complexity)]
fn where_pred(g: &mut Globals, w: &ast::WherePred, scope: &[ParamId], self_ty: Option<&Type>, assumed: &mut Vec<(Type, TraitInst)>, shared: Option<(&[ParamId], &mut Vec<(ParamId, TraitInst)>)>, impl_method: bool, local_assume: Option<&mut Vec<(Type, TraitInst)>>, diags: &mut Diags) {
    // (The parameters shared with the trait or `impl`, for an assumption
    // that must stay the method's: the verification's MAJOR 5.)
    let shared_ps: Vec<ParamId> = shared.as_ref().map(|(sh, _)| sh.to_vec()).unwrap_or_default();
    let sc = Scope { params: scope, self_ty, behind_ptr: false };
    let ty = g.resolve_in(&w.ty, sc, diags);
    if ty.contains_error() {
        return;
    }
    let mut insts = Vec::new();
    // (Each bound's own span, for "the bound is here", KF1.)
    let mut at: Vec<(TraitId, Span)> = Vec::new();
    for b in &w.bounds {
        if g.trait_named(&b.name.name, b.name.span).is_none() {
            g.trait_ref(&b.name, "bound", diags);
            continue;
        }
        if let Some((i, extra)) = g.resolve_bound(b, &ty, sc, diags) {
            if i.trait_ == TraitId::Drop {
                diags.push(drop_bound(b.span, "a bound"));
                continue;
            }
            at.push((i.trait_, b.span));
            insts.push(i);
            insts.extend(extra);
        }
    }
    let d = g.defs();
    match &ty {
        Type::Param(p)
            if let Some((sh, local)) = shared
                && let ParamOf::Projection(root) = g.params[*p].of
                && sh.contains(&root) =>
        {
            let p = *p;
            for i in insts {
                assumed.push((ty.clone(), i.clone()));
                local.push((p, i.clone()));
                // The projections it gives (`Self.A.Item` of `where Self.A:
                // It`), made now as `bound_param` makes a bound's; reached
                // only where the bound is in force (the verification's
                // MAJOR 2).
                let saved = g.params[p].clone();
                let mut all = g.params[p].insts.clone();
                all.push(i);
                let (closed, _) = g.close_insts(&all, &Type::Param(p));
                g.params[p].insts = closed;
                g.make_projs(p, 0);
                let made = g.params.len();
                g.params[p] = saved;
                let _ = made;
            }
        }
        Type::Param(p) => {
            let p = *p;
            for i in &insts {
                if !g.params[p].written.contains(&i.trait_) {
                    g.params[p].written.push(i.trait_);
                }
                g.params[p].written_insts.push(i.clone());
                let span = at.iter().find(|(t, _)| *t == i.trait_).map_or(w.span, |x| x.1);
                g.bound_spans.entry((p, i.trait_)).or_insert(span);
            }
            g.bound_param(p, insts, w.span, 0, diags);
        }
        _ if !crate::types::has_param(&ty, &d) && !insts.iter().any(|i| i.args.iter().chain(i.bindings.iter().map(|(_, t)| t)).any(|a| crate::types::has_param(a, &d))) => {
            // In an `impl`'s method, the trait method's `where` written as
            // the trait writes it (`where Self.Item: Ord` at a concrete
            // `Self`): true, it asks nothing; false, an error (milestone
            // I-b, the core review's MINOR 2; Rust's trivial bounds).
            if impl_method {
                for i in &insts {
                    if crate::gtraits::satisfies_inst(&ty, i, &d, false).is_err() {
                        diags.push(Diag::error(w.span, format!("`{}` isn't `{}`, which this `where` requires", g.show(&ty), g.inst_text(i, &ty))).note(None, "a bound on a type without parameters is true or false for every use: here it is false"));
                    }
                }
                return;
            }
            diags.push(
                Diag::error(w.span, "a `where` bound must mention the item's type parameters")
                    .note(None, format!("`{}` holds none, so the bound would be true or false for every use", g.show(&ty))),
            );
        }
        _ => {
            // On a type holding a parameter the method shares with its trait
            // or `impl` (`where Bx<I.Item>: Weigh`), the assumption is the
            // method's own, in force only while it is checked (the
            // verification's MAJOR 5: it held in every sibling, and the
            // E0276 test proved an override's from it); else every use of
            // the item's own parameters may see it.
            let d0 = g.defs();
            let holds_shared = |t: &Type| {
                let mut ps = Vec::new();
                crate::types::params_in(t, &d0, &mut ps);
                ps.iter().any(|p| shared_ps.contains(p) || matches!(d0.params[*p].of, ParamOf::Projection(r) if shared_ps.contains(&r)))
            };
            let own = !shared_ps.is_empty() && (holds_shared(&ty) || insts.iter().any(|i| i.args.iter().any(&holds_shared)));
            let mut local_assume = local_assume;
            for i in insts {
                let bare = TraitInst { bindings: Vec::new(), ..i.clone() };
                match (&mut local_assume, own) {
                    (Some(la), true) => la.push((ty.clone(), bare.clone())),
                    _ => g.traits.assumptions.push((ty.clone(), bare.clone())),
                }
                assumed.push((ty.clone(), i.clone()));
                // Its projections (`<i32 as ops.Mul<T>>.Output`).
                let Some(td) = g.traits.defs.get(i.trait_.0) else { continue };
                for (a, at) in td.assoc.clone().iter().enumerate() {
                    if crate::gtraits::binding(&i, a).is_some() || crate::gtraits::proj_param(&ty, &bare, a, &g.defs()).is_some() {
                        continue;
                    }
                    let root = scope.first().copied().unwrap_or(0);
                    let name = format!("<{} as {}>.{}", g.show(&ty), g.inst_text(&bare, &ty), at.name);
                    let mut pd = crate::types::ParamDef::new(name, Vec::new(), Bounds::default(), w.span, w.span, ParamOf::Projection(root));
                    pd.proj = Some((ty.clone(), bare.clone(), a));
                    g.params.push(pd);
                }
            }
        }
    }
}

/// The `impl`s' trait arguments (milestone I): resolved with the defaults
/// (`Self` the `impl`'s type), then the generic traits' table with its
/// overlap check (by unification, plan §28.3.6), the orphan rule's case
/// (c) (§28.3.7), and the rules' refusals (§28.4).
fn impl_args(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    for item in &module.items {
        let Item::Impl(i) = item else { continue };
        let Some(&idx) = g.impl_ids.get(&i.id) else { continue };
        let tid = g.traits.impls[idx].trait_;
        if tid.0 == usize::MAX {
            continue;
        }
        // (A trait without parameters: W's table has it already.)
        if !g.traits.defs[tid.0].generic() {
            if !i.trait_.args.is_empty() {
                diags.push(Diag::error(i.trait_.span, format!("`{}` takes no type arguments", g.trait_name(tid))).help(format!("write `{}`", g.trait_name(tid))));
            }
            continue;
        }
        // The `Fn` traits (milestone J, plan §30.4.2): held by rule only.
        if g.traits.lang.fn_kind(tid).is_some() {
            diags.push(
                Diag::error(impl_word(i.span), format!("closures and function values implement `Fn`, `FnMut` and `FnOnce`; a type of yours can't implement `{}`", g.trait_name(tid)))
                    .note(None, "klc gives them by rule (Rust's `impl`s of them are unstable)")
                    .help("give the type a method, and pass a closure that calls it: `|x| v.apply(x)`"),
            );
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        let params = g.traits.impls[idx].params.clone();
        let ty = g.traits.impls[idx].ty.clone();
        let sc = Scope { params: &params, self_ty: Some(&ty), behind_ptr: false };
        let bare = ast::BoundRef { bindings: Vec::new(), ..i.trait_.clone() };
        let Some((inst, _)) = g.resolve_bound(&bare, &ty, sc, diags) else {
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        };
        g.traits.impls[idx].trait_args = inst.args.clone();
        let head = g.traits.impls[idx].head;
        let tname = g.trait_name(tid);
        let shown = g.show(&ty).to_string();
        let header = format!("impl {} for {shown}", g.inst_text(&inst, &ty));
        let word = impl_word(i.span);
        let l = g.traits.lang.clone();
        // `impl Into`/`impl TryInto` (plan §28.4): the rules give them.
        if l.into == Some(tid) || l.try_into == Some(tid) {
            let (from, what) = if l.into == Some(tid) { ("From", "Into") } else { ("TryFrom", "TryInto") };
            let target = inst.args.first().map_or("T".to_string(), |a| g.show(a).to_string());
            let d = Diag::error(word, format!("`{what}` isn't implemented: implement `{from}<{shown}> for {target}`, and `{shown}: {what}<{target}>` follows from it"))
                .note(None, format!("klc gives every type `{what}<T>` exactly when `T: {from}` of it (Rust's blanket `impl`, as a rule)"));
            // The fix (the whole `impl` turned round, its method too) is
            // added by `into_fixes`, once klc has the source texts.
            diags.push(d);
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        // `impl From<X> for X` (plan §28.4): the reflexive rule's.
        if l.from == Some(tid)
            && let Some(a) = inst.args.first()
            && crate::gtraits::unify(&ty, a, &params, &mut Vec::new(), &g.defs())
        {
            diags.push(
                Diag::error(word, format!("`{header}` conflicts with klc's `impl<T> From<T> for T`"))
                    .note(None, "every type converts from itself already: `From.from(x)` with `x` of the type is `x`"),
            );
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        // The orphan rule (plan §25.7, §28.3.7): the trait's module, the
        // head's, or (c) a struct or enum argument's, with no bare type
        // parameter before it.
        let here = g.mods.at(i.span.lo);
        let module_of = |g: &Globals, h: Head| match h {
            Head::Struct(s) if s < g.struct_spans.len() => Some(g.mods.at(g.struct_spans[s].lo)),
            Head::Enum(e) if e < g.enum_spans.len() => Some(g.mods.at(g.enum_spans[e].lo)),
            _ => None,
        };
        // (klc's library's own `impl`s of its own traits count too: the
        // prelude's `FromIterator` for `[dyn]T`, milestone E.)
        let tm = g.traits.defs[tid.0].module;
        let trait_mod = (!tid.prelude() && (!g.mods.list[tm].builtin || tm == here)).then_some(tm);
        let head_mod = module_of(g, head);
        let mut arg_mod = None;
        for a in &inst.args {
            if let Type::Param(_) = a {
                break;
            }
            if let Some(m) = crate::types::head_of(a, &g.defs()).and_then(|h| module_of(g, h))
                && m == here
            {
                arg_mod = Some(m);
                break;
            }
        }
        if trait_mod != Some(here) && head_mod != Some(here) && arg_mod.is_none() {
            // (klc's prelude and libraries by what they are, milestone I-b.)
            let mname = |m: usize| {
                let n = &g.mods.list[m].name;
                if m == 0 {
                    "the program's file".to_string()
                } else if n == crate::modules::PRELUDE {
                    "klc's prelude".to_string()
                } else if crate::modules::internal(n) {
                    format!("klc's library `{}`", &n[1..])
                } else {
                    format!("module `{n}`")
                }
            };
            let mut d = Diag::error(word, format!("`{header}` must be in the module of the trait, of the type, or of a type among the trait's arguments"));
            d = match (trait_mod, head_mod) {
                (None, None) => d.note(None, format!("`{tname}` is klc's and {shown} is built in")),
                (Some(tm), None) => d.note(None, format!("`{tname}` is declared in {}, and {shown} is built in", mname(tm))),
                (None, Some(hm)) => d.note(None, format!("`{tname}` is klc's, and {shown} is declared in {}", mname(hm))),
                (Some(tm), Some(hm)) => d.note(None, format!("`{tname}` is declared in {}, and {shown} in {}", mname(tm), mname(hm))),
            };
            diags.push(d.note(None, "so no two modules can give a type the same implementation (Rust's orphan rule, with modules for crates)"));
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        // Overlap with the `impl`s of the trait for the head so far.
        let prev: Vec<usize> = g.traits.multi.get(&(tid, head)).cloned().unwrap_or_default();
        let mut clash = None;
        for &j in &prev {
            if let Some(at) = crate::gtraits::overlap(idx, j, &g.defs()) {
                clash = Some((j, at));
                break;
            }
        }
        // (klc's own `impl` met after a program's that overlaps it, the
        // prelude being loaded last: the program's is the one refused,
        // milestone E's `FromIterator` for `[dyn]T`.)
        if let Some((j, at)) = clash.clone()
            && g.mods.list[g.mods.at(g.traits.impls[idx].span.lo)].builtin
            && !g.mods.list[g.mods.at(g.traits.impls[j].span.lo)].builtin
        {
            let other = g.traits.impls[j].clone();
            let mine = &g.traits.impls[idx];
            let oh = format!("impl {} for {}", g.inst_text(&other.inst(), &other.ty), g.show(&other.ty));
            let kh = format!("impl {} for {}", g.inst_text(&mine.inst(), &mine.ty), g.show(&mine.ty));
            diags.push(
                Diag::error(other.span, format!("`{oh}` conflicts with klc's `{kh}` for {}", crate::names::a_code(&g.show(&at).to_string())))
                    .note(None, "a type has at most one implementation of a trait instance; two `impl`s overlap when some type would match both (their bounds aren't consulted)"),
            );
            g.traits.impls[j].trait_ = TraitId(usize::MAX);
            if let Some(v) = g.traits.multi.get_mut(&(tid, head)) {
                v.retain(|x| *x != j);
            }
            g.traits.multi.entry((tid, head)).or_default().push(idx);
            continue;
        }
        if let Some((j, at)) = clash {
            let other = &g.traits.impls[j];
            let oh = format!("impl {} for {}", g.inst_text(&other.inst(), &other.ty), g.show(&other.ty));
            diags.push(
                Diag::error(word, format!("`{header}` conflicts with `{oh}` for {}", crate::names::a_code(&g.show(&at).to_string())))
                    .note(Some(other.span), "the other `impl` is here")
                    .note(None, "a type has at most one implementation of a trait instance; two `impl`s overlap when some type would match both (their bounds aren't consulted)"),
            );
            g.traits.impls[idx].trait_ = TraitId(usize::MAX);
            continue;
        }
        // A built-in implementation by rule counts as an `impl` (the
        // operators' and conversions' are on built-in heads with built-in
        // arguments, which no `impl` can be: §28.3.7).
        g.traits.multi.entry((tid, head)).or_default().push(idx);
    }
}

/// The `impl`s' associated types' values and constants (milestone I): each
/// of the trait's, once; resolved in the `impl`'s scope.
fn impl_assoc(g: &mut Globals, module: &ast::Module, diags: &mut Diags) {
    // Two passes, so that a value may name another `impl`'s, written
    // later; what is left an error names itself (a cycle).
    for pass in 0..2 {
        for item in &module.items {
            let Item::Impl(i) = item else { continue };
            let Some(&idx) = g.impl_ids.get(&i.id) else { continue };
            let tid = g.traits.impls[idx].trait_;
            if tid.0 == usize::MAX {
                continue;
            }
            let td = g.traits.defs[tid.0].clone();
            let params = g.traits.impls[idx].params.clone();
            let ty = g.traits.impls[idx].ty.clone();
            let sc = Scope { params: &params, self_ty: Some(&ty), behind_ptr: false };
            if pass == 0 {
                g.traits.impls[idx].assoc = vec![Type::Error; td.assoc.len()];
            }
            let mut quiet = Diags::default();
            for (n, te) in &i.assoc {
                let Some(a) = td.assoc.iter().position(|x| x.name == n.name) else {
                    if pass == 0 {
                        let tname = g.trait_name(tid);
                        let have: Vec<&str> = td.assoc.iter().map(|x| x.name.as_str()).collect();
                        let mut d = Diag::error(n.span, format!("`{}` isn't an associated type of trait `{tname}`", n.name));
                        d = if have.is_empty() { d.note(None, format!("`{tname}` has no associated types")) } else { d.note(None, format!("its associated types are: {}", have.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", "))) };
                        diags.push(d.did_you_mean(&n.name, n.span, have.iter().copied()));
                    }
                    continue;
                };
                let d = if pass == 1 { &mut *diags } else { &mut quiet };
                let before = d.list.len();
                let t = g.resolve_in(te, sc, d);
                // A value naming itself through other `impl`s' (plan §28.3.3):
                // its projections give nothing, and nothing was reported.
                if pass == 1 && t.contains_error() && diags.list.len() == before && crate::names::expr_has_projection(te) {
                    let shown = g.show(&ty).to_string();
                    diags.push(
                        Diag::error(te.span, format!("`{shown}.{}` is defined through itself", n.name))
                            .note(None, "an associated type's value can't depend on itself, through other `impl`s or a growing type (Rust's \"overflow evaluating\")"),
                    );
                }
                if pass == 1 && !t.contains_error() && g.valueless(&t, te.span, &format!("`{}`", n.name), diags) {
                    // A view (milestone V-b, plan §37.9.1, VB15): when every
                    // method of the `impl` returning a view returns only what
                    // its view parameter's struct holds, or static views
                    // (borrow.rs checks it, `view_items`). Not a value
                    // holding a view struct itself, nor one holding a
                    // closure (V-a's VA7 stands for those).
                    let d = g.defs();
                    // (In V-b1 only on a view struct's own `impl`: no
                    // template can be given a view struct, so none sees a
                    // projection that is a view, VB63.)
                    // (And a generic view struct's own `impl` in klc's
                    // library: `impl<T> Iterator for Iter<T> { type Item =
                    // *const T; }`, milestone LT2, LD214; a program's keeps
                    // VB63.)
                    let library = g.traits.impls[idx].library;
                    let view_item = crate::types::view_struct(&ty, &d) && crate::types::view_like(&t, &d) && !crate::types::closure_held(&t, &d) && ((!crate::types::has_param(&t, &d) && !crate::types::has_param(&ty, &d)) || library);
                    if !view_item && crate::check::ops::storable_arg(&t, &g.defs()).is_err() {
                        diags.push(Diag::error(te.span, format!("`{}` can't be {}: an associated type's value is stored, as a type argument is", n.name, crate::names::a_type(&format!("`{}`", g.show(&t))))).note(None, "it may not be a view (or hold one), `()` or `!`"));
                        continue;
                    }
                }
                if pass == 1 {
                    crate::ide::assoc(n.span, crate::ide::Def::AssocType(tid, a), Some(idx), &t);
                }
                g.traits.impls[idx].assoc[a] = t;
            }
            if pass == 1 {
                // Each value has its associated type's bounds.
                let os = g.os_module().is_some();
                let map = crate::gtraits::trait_map(&g.traits.impls[idx].inst(), &ty, &g.defs());
                for (a, at) in td.assoc.iter().enumerate() {
                    let v = g.traits.impls[idx].assoc[a].clone();
                    if v.contains_error() {
                        continue;
                    }
                    // (A default `Self` in a bound is the value, KF1.)
                    let mut map = map.clone();
                    if let Some(ph) = g.assoc_self(tid, a) {
                        map.push((ph, v.clone()));
                    }
                    for b in &at.bounds {
                        let b = b.subst(&map, g.defs());
                        let at_te = i.assoc.iter().find(|(n, _)| n.name == at.name).map_or(i.trait_.name.span, |(_, t)| t.span);
                        // (A value meeting its bound by one of milestone E's
                        // `FromIterator` rules: V-a's obligation, the
                        // verification's m2'.)
                        let (r, hits) = crate::gtraits::listen_rules(|| crate::gtraits::satisfies_inst(&v, &b, &g.defs(), os));
                        if r.is_ok() {
                            hits.iter().for_each(|h| crate::check::rule_use(g, h, at_te, None));
                        }
                        if r.is_err() {
                            let tname = g.trait_name(tid);
                            diags.push(
                                Diag::error(at_te, format!("`{}` can't be `{}`: it isn't `{}`", g.show(&v), at.name, g.inst_text(&b, &v)))
                                    .note(Some(at.span), format!("trait `{tname}` needs `{}: {}`", at.name, g.inst_text(&b, &v))),
                            );
                        }
                    }
                }
                // The trait's types this `impl` doesn't give.
                let missing: Vec<&str> = td.assoc.iter().filter(|x| !i.assoc.iter().any(|(n, _)| n.name == x.name)).map(|x| x.name.as_str()).collect();
                if !missing.is_empty() {
                    let tname = g.trait_name(tid);
                    let s = if missing.len() == 1 { "" } else { "s" };
                    let text: String = missing.iter().map(|m| format!("    type {m} = TYPE;
")).collect();
                    let close = Span { lo: i.span.hi - 1, hi: i.span.hi - 1 };
                    diags.push(
                        Diag::error(i.trait_.name.span, format!("`impl {tname}` is missing the associated type{s} {}", missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ")))
                            .note(Some(td.span), format!("trait `{tname}` is declared here"))
                            .help(format!("give it its value: `type {} = ...;`", missing[0]))
                            .fix(format!("add the missing type{s}"), vec![(close, text)]),
                    );
                }
            }
        }
    }
    // The constants.
    for item in &module.items {
        let Item::Impl(i) = item else { continue };
        let Some(&idx) = g.impl_ids.get(&i.id) else { continue };
        let tid = g.traits.impls[idx].trait_;
        if tid.0 == usize::MAX {
            continue;
        }
        let td = g.traits.defs[tid.0].clone();
        let params = g.traits.impls[idx].params.clone();
        let ty = g.traits.impls[idx].ty.clone();
        let mut map = vec![(td.self_param, ty.clone())];
        map.extend(td.params.iter().copied().zip(g.traits.impls[idx].trait_args.iter().cloned()));
        g.traits.impls[idx].consts = vec![None; td.consts.len()];
        let tname = g.trait_name(tid);
        for c in &i.consts {
            let Some(k) = td.consts.iter().position(|x| x.name == c.name.name) else {
                let have: Vec<&str> = td.consts.iter().map(|x| x.name.as_str()).collect();
                let mut d = Diag::error(c.name.span, format!("`{}` isn't an associated constant of trait `{tname}`", c.name.name));
                d = if have.is_empty() { d.note(None, format!("`{tname}` has no associated constants")) } else { d.note(None, format!("its constants are: {}", have.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", "))) };
                diags.push(d.did_you_mean(&c.name.name, c.name.span, have.iter().copied()));
                continue;
            };
            // A variant's name (the review's m6, WD11's rule).
            if let Head::Enum(e) = g.traits.impls[idx].head
                && g.enums[e].variants.iter().any(|v| v.name == c.name.name)
            {
                let en = g.enums[e].name.clone();
                diags.push(Diag::error(c.name.span, format!("`{}` is a variant of `{en}`: `{en}.{}` would mean the variant", c.name.name, c.name.name)).help("the trait's constant is reached as `<E as Trait>.NAME`; rename the variant to give it here"));
                continue;
            }
            let sc = Scope { params: &params, self_ty: Some(&ty), behind_ptr: false };
            let written = g.resolve_in(&c.ty, sc, diags);
            let want = crate::types::subst(&td.consts[k].ty, &map, g.defs());
            if !written.contains_error() && !want.contains_error() && written != want {
                diags.push(Diag::error(c.ty.span, format!("`{}` is {} in trait `{tname}`, so here too", c.name.name, crate::names::a_code(&g.show(&want).to_string()))).note(Some(td.consts[k].span), "the trait's constant is declared here"));
                continue;
            }
            crate::ide::assoc(c.name.span, crate::ide::Def::AssocConst(tid, k), Some(idx), &want);
            let Some(v) = &c.value else { continue };
            let vi = g.traits.values.len();
            g.traits.values.push(crate::types::ConstValue { name: c.name.name.clone(), ty: want, params: params.clone(), self_ty: Some(ty.clone()), span: c.name.span });
            g.const_exprs.push(v.clone());
            g.traits.impls[idx].consts[k] = Some(vi);
        }
        let missing: Vec<&str> = td.consts.iter().enumerate().filter(|(k, x)| x.default.is_none() && g.traits.impls[idx].consts[*k].is_none() && !i.consts.iter().any(|c| c.name.name == x.name)).map(|(_, x)| x.name.as_str()).collect();
        if !missing.is_empty() {
            let s = if missing.len() == 1 { "" } else { "s" };
            // The fix (plan §28.10, ID33): each as a line without its value,
            // its type substituted, which klc then asks the value of.
            let text: String = td
                .consts
                .iter()
                .filter(|x| missing.contains(&x.name.as_str()))
                .map(|x| format!("    let {}: {};\n", x.name, g.show(&crate::types::subst(&x.ty, &map, g.defs()))))
                .collect();
            let close = Span { lo: i.span.hi - 1, hi: i.span.hi - 1 };
            diags.push(
                Diag::error(i.trait_.name.span, format!("`impl {tname}` is missing the constant{s} {}", missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ")))
                    .note(Some(td.span), format!("trait `{tname}` is declared here"))
                    .help(format!("give it its value: `let {}: ... = ...;`", missing[0]))
                    .fix(format!("add the missing constant{s}"), vec![(close, text)]),
            );
        }
    }
}

/// klc's traits the operations reach by identity (milestone I, plan
/// §28.3.9): `$ops`'s and the prelude's conversions, found by their keys,
/// never by the names a file sees.
pub fn lang_traits(g: &Globals) -> crate::types::LangTraits {
    let t = |k: &str| g.trait_ids.get(k).copied();
    let ops = |n: &str| t(&format!("$ops.{n}"));
    let names = ["Add", "Sub", "Mul", "Div", "Rem", "BitAnd", "BitOr", "BitXor", "Shl", "Shr"];
    let mut l = crate::types::LangTraits::default();
    for (k, n) in names.iter().enumerate() {
        l.binary[k] = ops(n);
        l.assign[k] = ops(&format!("{n}Assign"));
    }
    l.neg = ops("Neg");
    l.not = ops("Not");
    l.index = ops("Index");
    l.index_mut = ops("IndexMut");
    let p = crate::modules::PRELUDE;
    l.from = t(&format!("{p}.From"));
    l.into = t(&format!("{p}.Into"));
    l.try_from = t(&format!("{p}.TryFrom"));
    l.try_into = t(&format!("{p}.TryInto"));
    l.try_from_int_error = g.struct_ids.get("$num.TryFromIntError").copied();
    l.iterator = t(&format!("{p}.Iterator"));
    l.sum = t("$iter.Sum");
    l.product = t("$iter.Product");
    l.sum_of = g.func_ids.get("$iter.sum_of").copied();
    l.product_of = g.func_ids.get("$iter.product_of").copied();
    l.sum_ref_of = g.func_ids.get("$iter.sum_ref_of").copied();
    l.product_ref_of = g.func_ids.get("$iter.product_ref_of").copied();
    l.into_iter = g.struct_ids.get("$iter.IntoIter").copied();
    l.box_iter = g.struct_ids.get("$iter.BoxIter").copied();
    l.fn_once = t(&format!("{p}.FnOnce"));
    l.fn_mut = t(&format!("{p}.FnMut"));
    l.fn_ = t(&format!("{p}.Fn"));
    l.from_iterator = t(&format!("{p}.FromIterator"));
    l.double_ended = t(&format!("{p}.DoubleEndedIterator"));
    l.collect_option = g.func_ids.get("$iter.collect_option").copied();
    l.collect_result = g.func_ids.get("$iter.collect_result").copied();
    l.unzip_of = g.func_ids.get("$iter.unzip_of").copied();
    l
}

impl Globals {
    /// Function `id`'s bounds on shared projections (`local_bounds`,
    /// milestone I-b): each parameter they bound, as it is with them (the
    /// one place they are put on a parameter: `push_local_bounds` while the
    /// body is checked, `local_param_copies` for every later pass).
    fn local_param_defs(&self, id: usize) -> Vec<(ParamId, crate::types::ParamDef)> {
        self.bounded_defs(&self.funcs[id].local_bounds)
    }

    /// The parameters `list` bounds, each as it is with those bounds
    /// (closed under supertraits).
    fn bounded_defs(&self, list: &[(ParamId, TraitInst)]) -> Vec<(ParamId, crate::types::ParamDef)> {
        let mut out: Vec<(ParamId, crate::types::ParamDef)> = Vec::new();
        for (p, i) in list.iter().cloned() {
            let k = match out.iter().position(|(q, _)| *q == p) {
                Some(k) => k,
                None => {
                    out.push((p, self.params[p].clone()));
                    out.len() - 1
                }
            };
            let pd = &mut out[k].1;
            let mut all = pd.insts.clone();
            all.push(i);
            let (closed, _) = self.close_insts(&all, &Type::Param(p));
            let mut bounds = pd.bounds.clone();
            for x in &closed {
                bounds = bounds.with_supers(x.trait_, &self.traits);
            }
            pd.bounds = bounds;
            pd.insts = closed;
        }
        out
    }

    /// Every method's own `where` bounds on shared projections, for the
    /// messages (`types::own_where_note`).
    pub fn own_wheres(&self) -> Vec<(Type, String)> {
        let mut out = Vec::new();
        for f in &self.funcs {
            for (p, i) in &f.local_bounds {
                let text = format!("`{}`'s `where {}: {}`", crate::names::shown_msg(&f.key), self.params[*p].name, self.inst_text(i, &Type::Param(*p)));
                out.push((Type::Param(*p), text));
            }
            // (Its own assumptions on types holding a shared parameter too:
            // the second verification's MINOR 1.)
            for (t, i) in &f.local_assumptions {
                let text = format!("`{}`'s `where {}: {}`", crate::names::shown_msg(&f.key), self.show(t), self.inst_text(i, t));
                out.push((t.clone(), text));
            }
        }
        out
    }

    /// Put function `id`'s local bounds on their parameters for its
    /// body's check; the parameters as they were, for `pop_local_bounds`.
    pub fn push_local_bounds(&mut self, id: usize) -> (Vec<(ParamId, crate::types::ParamDef)>, usize) {
        let mut saved = Vec::new();
        for (p, pd) in self.local_param_defs(id) {
            saved.push((p, std::mem::replace(&mut self.params[p], pd)));
        }
        // Its own assumptions on types holding a shared parameter (the
        // verification's MAJOR 5), after the global ones.
        let n = self.traits.assumptions.len();
        self.traits.assumptions.extend(self.funcs[id].local_assumptions.clone());
        self.local_on = (saved.iter().map(|(p, _)| *p).collect(), n);
        (saved, n)
    }

    /// The parameters and assumptions as `push_local_bounds` found them.
    pub fn pop_local_bounds(&mut self, saved: (Vec<(ParamId, crate::types::ParamDef)>, usize)) {
        let (saved, n) = saved;
        for (p, d) in saved.into_iter().rev() {
            self.params[p] = d;
        }
        self.traits.assumptions.truncate(n);
        self.local_on = (Vec::new(), usize::MAX);
    }

    /// `bound_args` brought up to date: the parameters added since, and the
    /// global assumptions (not those of the function being checked, which
    /// `pop_local_bounds` takes away again). The checker calls it before
    /// each `push_local_bounds`, so a parameter is indexed as declared,
    /// never with a function's local bounds on it (KF14: the count of
    /// assumptions passed a function's own, and a later function's, put
    /// at the same places, were never read).
    pub fn index_bound_args(&self) {
        let mut ix = self.bound_args.borrow_mut();
        for q in ix.0..self.params.len() {
            for i in &self.params[q].insts {
                if let Some(a) = i.args.first() {
                    ix.2.insert((i.trait_, a.clone()));
                }
            }
        }
        let n = self.local_on.1.min(self.traits.assumptions.len());
        for (_, i) in &self.traits.assumptions[ix.1.min(n)..n] {
            if let Some(a) = i.args.first() {
                ix.2.insert((i.trait_, a.clone()));
            }
        }
        ix.0 = self.params.len();
        ix.1 = n;
    }

    /// Whether the function being checked's own local bounds or
    /// assumptions say some type is `trait_<st, ..>` (what `bound_args`
    /// leaves out, KF14).
    pub fn local_bound_arg(&self, trait_: crate::types::TraitId, st: &Type) -> bool {
        let (on, n) = &self.local_on;
        let n = (*n).min(self.traits.assumptions.len());
        on.iter().any(|&p| self.params[p].insts.iter().any(|i| i.trait_ == trait_ && i.args.first() == Some(st)))
            || self.traits.assumptions[n..].iter().any(|(_, i)| i.trait_ == trait_ && i.args.first() == Some(st))
    }

    /// After function `id`'s body is checked: a parameter of its own for
    /// each shared projection its `where` bounds, with those bounds (the
    /// same projection: an instance resolves it as the shared one), and
    /// the substitution that puts them in its body (`hir::retype`), so
    /// that ownership, moves, drops and loans see the bounds as the check
    /// did (the core review's MAJOR 1).
    pub fn local_param_copies(&mut self, id: usize) -> Vec<(ParamId, Type)> {
        let mut map: Vec<(ParamId, Type)> = Vec::new();
        for (p, mut pd) in self.local_param_defs(id) {
            pd.copy_of = Some(p);
            let q = self.params.len();
            self.params.push(pd);
            map.push((p, Type::Param(q)));
        }
        // And the projections of those (`Self.A.Item` of `where Self.A:
        // It`), owned by the copies, to any depth (the verification's
        // MAJOR 2): an instance resolves them through the copy. Only the
        // shared parameters' own projections, found once by owner: other
        // methods' copies are never copied again (the third
        // verification's MAJOR 1: klc's time grew as N^4).
        // (Indexed as the parameters grow, KF15: a parameter's owner and
        // `copy_of` never change once it is pushed, but for the copies'.)
        let mut children = std::mem::take(&mut self.proj_children);
        for r in children.0..self.params.len() {
            if self.params[r].copy_of.is_none()
                && let Some((Type::Param(o), _, _)) = &self.params[r].proj
            {
                children.1.entry(*o).or_default().push(r);
            }
        }
        children.0 = self.params.len();
        let mut k = 0;
        while k < map.len() {
            let (p, copy) = map[k].clone();
            for &r in children.1.get(&p).map(Vec::as_slice).unwrap_or(&[]) {
                if map.iter().any(|(x, _)| *x == r) {
                    continue;
                }
                let mut pd = self.params[r].clone();
                if let Some((_, inst, a)) = pd.proj.clone() {
                    pd.proj = Some((copy.clone(), inst, a));
                }
                pd.copy_of = Some(r);
                let q = self.params.len();
                self.params.push(pd);
                map.push((r, Type::Param(q)));
            }
            k += 1;
        }
        self.proj_children = children;
        // (A copy of a projection whose owner was copied too is owned by
        // the owner's copy.)
        for (_, c) in &map {
            let Type::Param(c) = c else { continue };
            if let Some((Type::Param(o), inst, a)) = self.params[*c].proj.clone()
                && let Some((_, oc)) = map.iter().find(|(x, _)| *x == o)
            {
                self.params[*c].proj = Some((oc.clone(), inst, a));
            }
        }
        map
    }
}

/// Type `t` with each projection parameter in it replaced by what its
/// owner's bounds in force give it (a binding), as the body's check would
/// see it (the third verification's MAJOR 2).
fn normalized(t: &Type, d: &Defs) -> Type {
    let mut cur = t.clone();
    for _ in 0..8 {
        let mut ps = Vec::new();
        crate::types::params_in(&cur, d, &mut ps);
        let mut map: Vec<(ParamId, Type)> = Vec::new();
        for q in ps {
            let Some((owner, inst, a)) = d.params.get(q).and_then(|pd| pd.proj.clone()) else { continue };
            let owner = normalized(&owner, d);
            if let Some(x) = crate::gtraits::project(&owner, &inst, a, *d)
                && x != Type::Param(q)
                && !x.contains_error()
            {
                map.push((q, x));
            }
        }
        if map.is_empty() {
            break;
        }
        cur = crate::types::subst(&cur, &map, *d);
    }
    cur
}

impl Globals {
    /// Where a type parameter's projections stopped (`make_projs`), said
    /// for the error at a use past them: per root parameter, the message's
    /// note and help, naming the program's parameter, trait and associated
    /// type (the third verification's MINOR 2).
    pub fn proj_stop_texts(&self) -> Vec<(ParamId, String, String)> {
        let mut out: Vec<(ParamId, String, String)> = Vec::new();
        for (root, p, limit) in &self.proj_stops {
            if out.iter().any(|(r, _, _)| r == root) {
                continue;
            }
            // The chain's first level, and the stop's associated types
            // that lead further.
            let mut q = *p;
            let mut first = None;
            for _ in 0..64 {
                let Some((owner, inst, a)) = self.params[q].proj.clone() else { break };
                let tn = self.trait_name(inst.trait_);
                let an = self.traits.defs.get(inst.trait_.0).and_then(|td| td.assoc.get(a)).map_or("?".to_string(), |x| x.name.clone());
                first = Some((tn, an));
                match owner {
                    Type::Param(o) => q = o,
                    _ => break,
                }
            }
            let Some((tn, an)) = first else { continue };
            let rn = self.params[*root].name.clone();
            let mut leading: Vec<String> = Vec::new();
            for i in &self.params[*p].insts {
                let Some(td) = self.traits.defs.get(i.trait_.0) else { continue };
                for (a, at) in td.assoc.iter().enumerate() {
                    if crate::gtraits::binding(i, a).is_none() && at.bounds.iter().any(|b| self.traits.defs.get(b.trait_.0).is_some_and(|bt| !bt.assoc.is_empty())) {
                        leading.push(format!("`{}`", at.name));
                    }
                }
            }
            let note = if *limit == 4 {
                format!("klc follows `{rn}`'s associated types 4 levels deep where more than one of them leads further ({}), and {limit} levels deep otherwise", leading.join(" and "), limit = MAX_PROJ_DEPTH + 1)
            } else {
                format!("klc follows `{rn}`'s associated types {limit} levels deep (`{rn}.{an}.{an}...`)")
            };
            let help = format!("bind a level to a type (`{rn}: {tn}<{an} = ...>`), or pass a value a few levels down to a generic function of its own, so that fewer levels are followed from one type parameter");
            out.push((*root, note, help));
        }
        out
    }
}

/// Does trait instance `i` mention type parameter `p` (in its arguments or
/// bindings)?
fn inst_mentions(i: &TraitInst, p: ParamId, d: &crate::types::Defs) -> bool {
    let mut ps = Vec::new();
    for t in i.args.iter().chain(i.bindings.iter().map(|(_, t)| t)) {
        crate::types::params_in(t, d, &mut ps);
    }
    ps.contains(&p)
}

impl Globals {
    /// The placeholder for associated type `a` of trait `t` in its bounds'
    /// arguments (a trait's default `Self`, KF1), if they use one.
    pub fn assoc_self(&self, t: TraitId, a: usize) -> Option<ParamId> {
        let td = self.traits.defs.get(t.0)?;
        let d = self.defs();
        let mut ps = Vec::new();
        for b in &td.assoc.get(a)?.bounds {
            for x in b.args.iter().chain(b.bindings.iter().map(|(_, t)| t)) {
                crate::types::params_in(x, &d, &mut ps);
            }
        }
        ps.into_iter().find(|&p| self.params[p].of == ParamOf::Projection(td.self_param) && self.params[p].proj.as_ref().is_some_and(|(o, i, k)| *o == Type::Param(td.self_param) && i.trait_ == t && *k == a))
    }
}
