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
        g.params.push(ParamDef { name: "Self".into(), written: vec![tid], bounds: Bounds::default(), span: t.name.span, decl: t.name.span, of: ParamOf::Trait(tid) });
        g.trait_ids.insert(n.clone(), tid);
        let module_id = g.mods.at(t.name.span.lo);
        g.traits.defs.push(TraitDef { name: n.clone(), public: t.public, span: t.name.span, module: module_id, supers: Vec::new(), methods: Vec::new(), self_param, view_targets: Vec::new() });
        registered.push((tid, t));
    }
    // Supertraits.
    for (tid, t) in &registered {
        let mut supers = Vec::new();
        for s in &t.supers {
            let Some(st) = g.trait_ref(s, "supertrait", diags) else { continue };
            if st == TraitId::Drop {
                diags.push(drop_bound(s.span, "a supertrait"));
                continue;
            }
            if supers.contains(&st) {
                diags.push(Diag::error(s.span, format!("`{}` is a supertrait twice", s.name)));
                continue;
            }
            supers.push(st);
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
        let trait_ = g.trait_ref(&i.trait_, "trait", diags);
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
            trait_span: i.trait_.span,
            derived: false,
            key: i.id,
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
    let mut generics = vec![self_param];
    generics.extend(declare_params(g, &f.generics, ParamOf::Func(id), None, diags));
    let idx = g.traits.defs[tid.0].methods.len();
    g.traits.defs[tid.0].methods.push(TraitMethod { name: name.clone(), func: id, provided, recv: md.recv.is_some() });
    g.func_ids.insert(key.clone(), id);
    g.funcs.push(FnSig {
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
        impl_generics: 1,
        trait_fn: Some(TraitFn::Decl(tid, idx)),
        recv: md.recv.map(|(r, _)| r),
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
                let (decl, more) = method_decl_in(&g.defs(), &g.mods, &MethodParts::of(f, &g.traits.defs[tid.0].methods[mi].name), m);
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
        MethodParts { name, recv: f.recv, param_names: &f.param_names, params: &f.params, ret: &f.ret, own: f.generics.get(1..).unwrap_or_default() }
    }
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
        .filter_map(|&p| d.params.get(p))
        .map(|pd| {
            if pd.written.is_empty() {
                pd.name.clone()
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
        let ty = g.resolve_in(&i.head, sc, diags);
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
        // The orphan rule (plan §25.7): in the trait's module or the head's.
        let here = g.mods.at(i.span.lo);
        let trait_mod = (!tid.prelude()).then(|| g.traits.defs[tid.0].module);
        let head_mod = match head {
            Head::Struct(s) => Some(g.mods.at(g.struct_spans[s].lo)),
            Head::Enum(e) if e < g.enum_spans.len() => Some(g.mods.at(g.enum_spans[e].lo)),
            _ => None,
        };
        if trait_mod != Some(here) && head_mod != Some(here) {
            let mname = |m: usize| if m == 0 { "the program's file".to_string() } else { format!("module `{}`", g.mods.list[m].name) };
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
                g.traits.impls.push(ImplDef { trait_: t, head, ty: ty.clone(), params, methods: vec![None; n], module: g.mods.at(name.span.lo), span: d.span, trait_span: d.span, derived: true, key: 0 });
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
            // The trait's own parameters (after `Self`), positionally.
            let theirs = &decl.generics[1..];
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
                map.extend(theirs.iter().zip(mine).map(|(a, b)| (*a, Type::Param(*b))));
                let d = g.defs();
                let want_params: Vec<Type> = decl.params.iter().map(|t| crate::types::subst(t, &map, d)).collect();
                let want_ret = crate::types::subst(&decl.ret, &map, d);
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
                let entry = if ps.iter().any(|&p| p != sp) { None } else { Some(target) };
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
        let names: Vec<String> = f.params.iter().map(|p| p.name.name.clone()).collect();
        let (params, ret) = (g.funcs[id].params.clone(), g.funcs[id].ret.clone());
        g.one_input(&params, &ret, rt.span, &format!("`{}`", shown(&f.name.name)), Some(&names), true, diags);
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
        let supers: Vec<TraitId> = if tid.prelude() { tid.implies().to_vec() } else { g.traits.defs[tid.0].supers.clone() };
        let missing: Vec<TraitId> = supers.into_iter().filter(|s| ops::satisfies(&im.ty, *s, &d, os).is_err()).collect();
        if !missing.is_empty() {
            let names: Vec<String> = missing.iter().map(|s| g.trait_name(*s)).collect();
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
