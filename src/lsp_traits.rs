//! The language server on trait code (milestone W's review): what answers
//! a trait method's call and an operation (`==`, `<`, `print`, ...) for
//! hover, go to definition, go to implementation and references; a trait's
//! declaration in its hover; completion of a trait's or a type parameter's
//! functions (`Shape.`, `T.`), of traits after `impl ` and in
//! `#[derive(`, and of an `impl`'s missing methods; the family of a trait
//! method for references and rename.

use super::*;
use crate::names::TraitFn;
use crate::types::TraitId;

/// A trait's function: its trait, the method's index, and the `impl` (an
/// index into `Traits::impls`) for a function an `impl` writes (None for
/// the trait's declaration).
pub(super) fn trait_fn(a: &Analysis, f: usize) -> Option<(TraitId, usize, Option<usize>)> {
    let ix = &a.index;
    match ix.funcs.get(f)?.trait_fn? {
        TraitFn::Decl(t, mi) => Some((t, mi, None)),
        TraitFn::Impl(i, mi) => {
            let im = ix.traits.impls.get(i)?;
            (im.trait_.0 != usize::MAX && mi != usize::MAX).then_some((im.trait_, mi, Some(i)))
        }
    }
}

/// `impl Shape for Square` (a derive: `#[derive(PartialOrd)]` on `Square`).
pub(super) fn impl_words(a: &Analysis, i: usize) -> String {
    let ix = &a.index;
    let Some(im) = ix.traits.impls.get(i) else { return "an `impl`".into() };
    let ty = show(a, &im.ty);
    if im.derived { format!("`#[derive({})]` on `{ty}`", ix.traits.name(im.trait_)) } else { format!("`impl {} for {ty}`", impl_trait_text(a, i)) }
}

/// The trait an `impl` implements, with its arguments (milestone I; the
/// tools review's T21): `From<i16>`, `ops.Mul<i32>`; the trailing ones equal
/// to their defaults left out (`ops.Add`, not `ops.Add<V>`).
pub(super) fn impl_trait_text(a: &Analysis, i: usize) -> String {
    let ix = &a.index;
    let Some(im) = ix.traits.impls.get(i) else { return String::new() };
    inst_text(a, &im.inst(), &im.ty)
}

/// A trait instance as written (milestone I; the tools review's T7):
/// `ops.Add<Output = T>`, `Conv<i16>`; trailing arguments equal to their
/// defaults (for `Self` = `self_ty`) left out, the bindings after.
pub(super) fn inst_text(a: &Analysis, inst: &crate::types::TraitInst, self_ty: &Type) -> String {
    let ix = &a.index;
    let name = ix.traits.name(inst.trait_);
    let Some(td) = ix.traits.defs.get(inst.trait_.0) else { return name };
    let d = ix.defs();
    // The `Fn` traits as written (milestone J): `FnMut(i64) -> bool`, the
    // result from the parameter's `FnOnce` binding.
    let l = &ix.traits.lang;
    if l.fn_kind(inst.trait_).is_some()
        && let Some(ps) = inst.args.first().and_then(|x| crate::types::fn_args(x, &d))
    {
        let out = inst.bindings.iter().find(|(k, _)| *k == 0).map(|(_, t)| t.clone()).or_else(|| match self_ty {
            Type::Param(p) => ix.params.get(*p).and_then(|pd| pd.insts.iter().find(|j| Some(j.trait_) == l.fn_once && j.args == inst.args).and_then(|j| j.bindings.iter().find(|(k, _)| *k == 0).map(|(_, t)| t.clone()))),
            _ => None,
        });
        let ret = match out {
            Some(Type::Unit) | None => String::new(),
            Some(t) => format!(" -> {}", show(a, &t)),
        };
        return format!("{name}({}){ret}", ps.iter().map(|t| show(a, t)).collect::<Vec<_>>().join(", "));
    }
    let mut keep = inst.args.len();
    while keep > 0 {
        let k = keep - 1;
        let Some(Some(def)) = td.defaults.get(k) else { break };
        let mut map = vec![(td.self_param, self_ty.clone())];
        map.extend(td.params.iter().copied().zip(inst.args.iter().cloned()));
        if crate::types::subst(def, &map, d) != inst.args[k] {
            break;
        }
        keep -= 1;
    }
    let mut parts: Vec<String> = inst.args[..keep].iter().map(|t| show(a, t)).collect();
    parts.extend(inst.bindings.iter().map(|(k, t)| format!("{} = {}", td.assoc.get(*k).map_or("?", |x| x.name.as_str()), show(a, t))));
    if parts.is_empty() { name } else { format!("{name}<{}>", parts.join(", ")) }
}

/// A type parameter's written bounds (milestone I: with their arguments
/// and bindings), `ops.Add<Output = T> + Copy`.
pub(super) fn bounds_text(a: &Analysis, p: usize) -> String {
    let ix = &a.index;
    let Some(pd) = ix.params.get(p) else { return String::new() };
    if pd.written_insts.len() == pd.written.len() {
        pd.written_insts.iter().map(|i| inst_text(a, i, &Type::Param(p))).collect::<Vec<_>>().join(" + ")
    } else {
        pd.written.iter().map(|b| ix.traits.name(*b)).collect::<Vec<_>>().join(" + ")
    }
}

/// `x.into()` or `x.try_into()` at `span` (milestone I, plan §28.4): the
/// `from` (`try_from`) of the program's `impl From<S> for T` it runs, and
/// that `impl`; None for a built-in conversion or anything else.
pub(super) fn conversion_at(a: &Analysis, span: Span, def: &Def) -> Option<(usize, usize)> {
    let ix = &a.index;
    let Def::Func(f) = def else { return None };
    let (t, _, None) = trait_fn(a, *f)? else { return None };
    let l = &ix.traits.lang;
    let target = if l.into == Some(t) { l.from? } else if l.try_into == Some(t) { l.try_from? } else { return None };
    let td = ix.traits.defs.get(t.0)?;
    let (_, targs) = ix.insts.iter().find(|(s, _)| *s == span)?;
    let get = |p: usize| targs.iter().find(|(q, _)| *q == p).map(|(_, ty)| ty.clone());
    let (s, to) = (get(td.self_param)?, get(*td.params.first()?)?);
    let inst = crate::types::TraitInst { trait_: target, args: vec![s.clone()], bindings: Vec::new() };
    let (i, _) = crate::gtraits::impl_for_inst(&to, &inst, &ix.defs())?;
    Some((ix.traits.impls.get(i)?.methods.first().copied().flatten()?, i))
}

/// An associated type's or constant's declaration as its trait writes it
/// (milestone I): `type Item: Copy;`, `let MIN: Self;`, from its source
/// (the `type`/`let` before the name to the `;` after it); and its name's
/// span (for its doc comment).
pub(super) fn assoc_decl(a: &Analysis, def: &Def) -> Option<(String, Span)> {
    let ix = &a.index;
    let span = match def {
        Def::AssocType(t, k) => ix.traits.defs.get(t.0)?.assoc.get(*k)?.span,
        Def::AssocConst(t, k) => ix.traits.defs.get(t.0)?.consts.get(*k)?.span,
        _ => return None,
    };
    let f = a.src.file(span.lo);
    let rel = (span.lo as usize).checked_sub(f.base)?;
    let text = &f.text;
    let line_start = text[..rel].rfind('\n').map_or(0, |i| i + 1);
    // From its own `type`/`let` (a trait on one line has more before it:
    // the verification's MINOR 4).
    let kw = if matches!(def, Def::AssocType(..)) { "type" } else { "let" };
    let start = text[line_start..rel].rfind(kw).map_or(line_start, |i| line_start + i);
    let end = text[rel..].find(';').map_or(text.len(), |i| rel + i + 1);
    let decl: String = text[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    Some((crate::modules::shown_key(&decl).into_owned(), span))
}

/// What an associated item's use at `span` is there (milestone I): its
/// type (a projection's normal form, `T.Item` = `u64`) and the `impl` that
/// gives it, in words for the hover; None where nothing was recorded.
pub(super) fn assoc_here(a: &Analysis, span: Span, def: &Def) -> Option<String> {
    let ix = &a.index;
    let (_, imp, ty) = ix.assoc.iter().rev().find(|(sp, _, _)| *sp == span)?;
    let name = super::rename::def_name(a, def)?;
    let at_impl = imp.is_some_and(|i| ix.traits.impls.get(i).is_some_and(|im| im.span.lo <= span.lo && span.hi <= im.span.hi));
    let mut out = Vec::new();
    match def {
        Def::AssocType(..) if !ty.contains_error() && !at_impl => {
            // A projection parameter (`T.Item` in generic code) is its own
            // name: nothing more to say.
            let shown = show(a, ty);
            if shown != name && !shown.ends_with(&format!(".{name}")) {
                out.push(md_code(&format!("{name} = {shown}")));
            }
        }
        Def::AssocConst(..) if !ty.contains_error() && !at_impl => out.push(md_code(&format!("{name}: {}", show(a, ty)))),
        _ => {}
    }
    match imp {
        Some(i) if at_impl => out.push(format!("given in {}", impl_words(a, *i))),
        Some(i) => out.push(format!("given here by {}", impl_words(a, *i))),
        None => {}
    }
    (!out.is_empty()).then(|| out.join("\n\n"))
}

/// Where an associated item's use at `span` is given (milestone I): the
/// `impl`'s `type Item = ...;` or `let MIN: ... = ...;` where the `impl`
/// is known and writes it, else None (the trait's declaration).
pub(super) fn assoc_target(a: &Analysis, span: Span, def: &Def) -> Option<Span> {
    let ix = &a.index;
    let (_, imp, _) = ix.assoc.iter().rev().find(|(sp, _, _)| *sp == span)?;
    let im = ix.traits.impls.get((*imp)?)?;
    // The `impl`'s own item: a use of the same definition inside it,
    // recorded with that `impl`.
    ix.assoc
        .iter()
        .find(|(sp, i, _)| *i == *imp && im.span.lo <= sp.lo && sp.hi <= im.span.hi && ix.uses.iter().any(|(u, d)| u == sp && d == def))
        .map(|(sp, _, _)| *sp)
}

/// The type a use at `span` gives the trait `t`'s `Self` (from the type
/// arguments the checker recorded there), if any.
fn self_at(a: &Analysis, span: Span, t: TraitId) -> Option<Type> {
    let sp = a.index.traits.defs.get(t.0)?.self_param;
    let (_, targs) = a.index.insts.iter().find(|(s, _)| *s == span)?;
    targs.iter().find(|(p, _)| *p == sp).map(|(_, ty)| ty.clone())
}

/// What answers a use (at `span`) of the trait method's function `f`, in
/// words for its hover: "method of trait `Shape`", and which `impl`, the
/// provided body, a derive or klc answers it here.
pub(super) fn method_role(a: &Analysis, f: usize, span: Span) -> Option<String> {
    let (t, mi, imp) = trait_fn(a, f)?;
    let ix = &a.index;
    let tname = ix.traits.name(t);
    let td = ix.traits.defs.get(t.0)?;
    let at_decl = ix.funcs.get(f).is_some_and(|s| s.span == span);
    if let Some(i) = imp {
        return Some(if at_decl { format!("method of trait `{tname}`, in {}", impl_words(a, i)) } else { format!("method of trait `{tname}`, answered here by {}", impl_words(a, i)) });
    }
    let what = if td.methods.get(mi).is_some_and(|m| m.provided) { "provided" } else { "required" };
    let kind = if td.methods.get(mi).is_some_and(|m| m.recv) { "method" } else { "associated function" };
    let Some(st) = self_at(a, span, t).filter(|_| !at_decl) else { return Some(format!("{what} {kind} of trait `{tname}`")) };
    let d = ix.defs();
    // `x.into()` in generic code (milestone I; the verification's NIT 18):
    // klc's rule, from the `From` bound.
    let l = &ix.traits.lang;
    if (l.into == Some(t) || l.try_into == Some(t))
        && matches!(st, Type::Param(_))
        && let Some(to) = td.params.first().and_then(|&p| a.index.insts.iter().find(|(s, _)| *s == span).and_then(|(_, ts)| ts.iter().find(|(q, _)| *q == p)).map(|(_, ty)| ty.clone()))
    {
        let (into, from) = if l.into == Some(t) { ("into", "From") } else { ("try_into", "TryFrom") };
        let (s_, to_) = (show(a, &st), show(a, &to));
        return Some(format!("{kind} of trait `{tname}`, klc's rule: `x.{into}()` is `{to_}.{}(x)`, which `{to_}: {from}<{s_}>` gives", into.replace("into", "from")));
    }
    let answer = match &st {
        Type::Param(p) => format!("answered by the implementation of each type `{}` is made for", ix.params.get(*p).map_or("?", |x| x.name.as_str())),
        _ => match ix.traits.impl_for(t, &st, &d) {
            Some(im) if im.derived => format!("derived here (`#[derive({tname})]` on `{}`)", show(a, &st)),
            Some(im) => format!("answered here by the trait's provided body (`impl {tname} for {}` doesn't write it)", show(a, &im.ty)),
            None => format!("built into Kl for `{}`", show(a, &st)),
        },
    };
    Some(format!("{kind} of trait `{tname}`, {answer}"))
}

/// A trait's declaration as its module writes it: its supertraits and its
/// methods' signatures (a provided one with `{ ... }`).
pub(super) fn trait_decl(a: &Analysis, t: TraitId) -> Option<String> {
    let ix = &a.index;
    let td = ix.traits.defs.get(t.0)?;
    let m = a.module.mods.at(td.span.lo);
    let d = ix.defs();
    // Milestone I (the verification's MINOR 5): its parameters with their
    // defaults, its supertraits with their arguments, its associated types
    // and constants before its methods.
    let me = Type::Param(td.self_param);
    let supers: Vec<String> = if td.super_insts.len() == td.supers.len() && !td.super_insts.is_empty() {
        td.super_insts.iter().map(|i| inst_text(a, i, &me)).collect()
    } else {
        td.supers.iter().map(|s| ix.traits.name(*s)).collect()
    };
    let name = ix.traits.name(t);
    let name = name.rsplit('.').next().unwrap_or(&name);
    let params: Vec<String> = td
        .params
        .iter()
        .enumerate()
        .map(|(k, &p)| {
            let pn = ix.params.get(p).map_or("?".to_string(), |x| x.name.clone());
            match td.defaults.get(k) {
                Some(Some(dt)) => format!("{pn} = {}", show(a, dt)),
                _ => pn,
            }
        })
        .collect();
    let name = if params.is_empty() { name.to_string() } else { format!("{name}<{}>", params.join(", ")) };
    let head = if supers.is_empty() { format!("trait {name}") } else { format!("trait {name}: {}", supers.join(" + ")) };
    let mut items: Vec<String> = Vec::new();
    for k in 0..td.assoc.len() {
        items.extend(assoc_decl(a, &Def::AssocType(t, k)).map(|(x, _)| x));
    }
    for k in 0..td.consts.len() {
        items.extend(assoc_decl(a, &Def::AssocConst(t, k)).map(|(x, _)| x));
    }
    if td.methods.is_empty() && items.is_empty() {
        return Some(format!("{head} {{}}"));
    }
    let mut lines = vec![format!("{head} {{")];
    lines.extend(items.into_iter().map(|x| format!("    {x}")));
    for m_ in &td.methods {
        let Some(f) = ix.funcs.get(m_.func) else { continue };
        let (decl, _) = decl_in(a, f, &m_.name, m, &d);
        lines.push(format!("    {decl}{}", if m_.provided { " { ... }" } else { ";" }));
    }
    lines.push("}".into());
    Some(lines.join("\n"))
}

/// A trait method's declaration (`names::traits::method_decl_in`) as module
/// `m` writes it, from the language server's copy of its signature.
fn decl_in(a: &Analysis, f: &crate::ide::Sig, name: &str, m: usize, d: &crate::types::Defs) -> (String, Vec<String>) {
    let names: Vec<String> = f.params.iter().map(|(n, _)| n.clone()).collect();
    let tys: Vec<Type> = f.params.iter().map(|(_, t)| t.clone()).collect();
    // (Its own: after `Self` and, milestone I, the trait's parameters.)
    let own = f.generics.get(f.impl_generics.max(1)..).unwrap_or_default();
    let parts = crate::names::MethodParts { name, recv: f.recv, param_names: &names, params: &tys, ret: &f.ret, own };
    let (mut text, mut needs) = crate::names::method_decl_in(d, &a.module.mods, &parts, m);
    // Its `where` (the tools review of I-b, NIT 3: `Iterator.max`'s
    // `where Self.Item: Ord`).
    let mut preds: Vec<String> = Vec::new();
    for (p, i) in &f.local_bounds {
        let t = Type::Param(*p);
        preds.push(format!("{}: {}", crate::types::type_name(&t, *d, crate::types::Form::Shown), crate::names::inst_decl_in(d, &a.module.mods, m, i, &t, &mut needs)));
    }
    for (t, i) in &f.wheres {
        let p = format!("{}: {}", crate::types::type_name(t, *d, crate::types::Form::Shown), crate::names::inst_decl_in(d, &a.module.mods, m, i, t, &mut needs));
        if !preds.contains(&p) {
            preds.push(p);
        }
    }
    if !preds.is_empty() {
        text = format!("{text} where {}", preds.join(", "));
    }
    (crate::modules::shown_key(&text).into_owned(), needs)
}

/// The operation (`==`, `<`, `print`, `drop`, ...) at `off`, with what
/// answers it (`ide::Index::ops`).
pub(super) fn op_at(a: &Analysis, off: usize) -> Option<(Span, crate::ide::OpAnswers)> {
    a.index.ops.iter().filter(|(sp, _)| a.in_main(sp.lo) && contains(*sp, off)).min_by_key(|(sp, _)| sp.hi - sp.lo).cloned()
}

/// Where an operation's answers are: each `impl`'s function, or a
/// derive's attribute.
pub(super) fn op_targets(a: &Analysis, answers: &[(usize, Option<usize>)]) -> Vec<Span> {
    let ix = &a.index;
    answers
        .iter()
        .filter_map(|&(i, f)| match f {
            Some(f) => ix.funcs.get(f).map(|s| s.span),
            None => ix.traits.impls.get(i).map(|im| im.span),
        })
        .collect()
}

/// An operation's hover: what runs for each value.
pub(super) fn op_hover(a: &Analysis, span: Span, answers: &[(usize, Option<usize>)]) -> String {
    let ix = &a.index;
    let op = a.text().get(span.lo as usize..span.hi as usize).unwrap_or("");
    let mut out = Vec::new();
    for &(i, f) in answers {
        let Some(im) = ix.traits.impls.get(i) else { continue };
        let ty = show(a, &im.ty);
        match f.and_then(|f| ix.funcs.get(f)) {
            Some(sig) => {
                let short = sig.name.rsplit('.').next().unwrap_or(&sig.name);
                out.push(format!("{}\n\n`{op}` on `{ty}` calls `{short}` of {}", md_code(&signature(a, sig)), impl_words(a, i)));
            }
            None => out.push(format!("`{op}` on `{ty}`: klc's code, from {}", impl_words(a, i))),
        }
    }
    let mut text = out.join("\n\n---\n\n");
    // A built-in's own description after it (`print`, `drop`).
    let doc = builtin_doc(op);
    if !doc.is_empty() && op.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
        text = format!("{text}\n\n---\n\n{doc}");
    }
    text
}

/// The functions of one trait method: its declaration and each `impl`'s
/// (for `def` one of them); empty for anything else.
pub(super) fn family(a: &Analysis, def: &Def) -> Vec<usize> {
    let Def::Func(f) = def else { return Vec::new() };
    let Some((t, mi, _)) = trait_fn(a, *f) else { return Vec::new() };
    let ix = &a.index;
    let Some(td) = ix.traits.defs.get(t.0) else { return Vec::new() };
    let mut out = vec![td.methods[mi].func];
    for im in ix.traits.impls.iter().filter(|im| im.trait_ == t) {
        if let Some(g) = im.methods.get(mi).copied().flatten() {
            out.push(g);
        }
    }
    out
}

/// Go to implementation at `off` (plan §25.13): from a trait (a bound, an
/// `impl` header) or one of its methods (its declaration, a call in
/// generic code) to every `impl` of it (a derive's attribute for a derived
/// one); from a call on a known type to what answers it (the `impl`'s
/// method, the provided body, the derive); from an `impl`'s method to the
/// trait's declaration of it; from an operation to what it runs.
pub(super) fn implementations(a: &Analysis, off: usize) -> Vec<Span> {
    let ix = &a.index;
    if let Some((_, answers)) = op_at(a, off) {
        return op_targets(a, &answers);
    }
    let Some((span, def)) = def_at(a, off) else { return Vec::new() };
    let mut spans: Vec<Span> = Vec::new();
    let tr = match &def {
        Def::Trait(t) => Some(*t),
        Def::Builtin(n) => TraitId::prelude_named(n),
        _ => None,
    };
    if let Some(t) = tr {
        spans.extend(ix.traits.impls.iter().filter(|im| im.trait_ == t).map(|im| im.trait_span));
    }
    if let Def::Func(f) = &def
        && let Some((t, mi, imp)) = trait_fn(a, *f)
    {
        let decl = ix.traits.defs.get(t.0).map(|td| td.methods[mi].func);
        let at_decl = ix.funcs.get(*f).is_some_and(|s| s.span == span);
        match imp {
            // An `impl`'s method: at its declaration, the trait's; at a
            // call, itself.
            Some(_) if at_decl => spans.extend(decl.and_then(|g| ix.funcs.get(g)).map(|s| s.span)),
            Some(_) => spans.extend(ix.funcs.get(*f).map(|s| s.span)),
            None => match self_at(a, span, t).filter(|st| !at_decl && !matches!(st, Type::Param(_))) {
                // A call on a known type that the trait's body or klc answers.
                Some(st) => match ix.traits.impl_for(t, &st, &ix.defs()) {
                    Some(im) if im.derived => spans.push(im.span),
                    Some(_) => spans.extend(ix.funcs.get(*f).map(|s| s.span)),
                    None => {}
                },
                None => {
                    for im in ix.traits.impls.iter().filter(|im| im.trait_ == t) {
                        match im.methods.get(mi).copied().flatten() {
                            Some(g) => spans.extend(ix.funcs.get(g).map(|s| s.span)),
                            None if im.derived => spans.push(im.span),
                            None => {}
                        }
                    }
                }
            },
        }
    }
    spans.sort_by_key(|s| (s.lo, s.hi));
    spans.dedup();
    spans
}

/// The places an operation runs one of the functions `fns` (references of
/// a user `eq`, `fmt`, ...: the `==` and `print` sites).
pub(super) fn op_uses(a: &Analysis, fns: &[usize]) -> Vec<Span> {
    a.index.ops.iter().filter(|(_, ans)| ans.iter().any(|(_, f)| f.is_some_and(|f| fns.contains(&f)))).map(|(sp, _)| *sp).collect()
}

/// The traits code at `pos` sees by name: the prelude's (where no name of
/// its own hides them), its module's and those the `use x.{...}` lists
/// bring in; as written there, with each trait's id. `qualified`: also the
/// `pub` traits of the modules it uses, as `m.Shape`.
pub(super) fn traits_seen(a: &Analysis, pos: u32, qualified: bool) -> Vec<(String, TraitId)> {
    let ix = &a.index;
    let mods = &a.module.mods;
    let m = mods.at(pos);
    let mut out = Vec::new();
    for (k, td) in ix.traits.defs.iter().enumerate() {
        let t = TraitId(k);
        if t.prelude() {
            if !mods.hides_prelude(m, t.name()) {
                out.push((t.name().to_string(), t));
            }
            continue;
        }
        // Milestone I: the prelude's new traits (`From`, ...) as W's, unless
        // hidden; a library's (`$ops`) as `ops.Add` where the module uses
        // it (and klc's library is what `ops` names there).
        let (lib, bare) = td.name.split_once('.').unwrap_or(("", &td.name));
        if lib == crate::modules::PRELUDE {
            if !mods.hides_prelude(m, bare) {
                out.push((bare.to_string(), t));
            }
            continue;
        }
        if crate::modules::internal(lib) {
            let tm = mods.at(td.span.lo);
            if qualified
                && let Some(md) = mods.list.get(m)
                && let Some((u, _, _)) = md.uses.iter().find(|(_, id, _)| *id == Some(tm))
            {
                out.push((format!("{u}.{bare}"), t));
            }
            continue;
        }
        let tm = mods.at(td.span.lo);
        if tm == m {
            out.push((td.name.rsplit('.').next().unwrap_or(&td.name).to_string(), t));
            continue;
        }
        if let Some(md) = mods.list.get(m) {
            for (n, (key, _)) in &md.imports {
                if *key == td.name {
                    out.push((n.clone(), t));
                }
            }
            if qualified
                && td.public
                && let Some((u, _, _)) = md.uses.iter().find(|(_, id, _)| *id == Some(tm))
            {
                out.push((format!("{u}.{}", td.name.rsplit('.').next().unwrap_or(&td.name)), t));
            }
        }
    }
    out
}

/// A trait's functions as completion items: its methods and associated
/// functions with their signatures.
pub(super) fn trait_items(a: &Analysis, t: TraitId) -> Vec<Json> {
    let ix = &a.index;
    let Some(td) = ix.traits.defs.get(t.0) else { return Vec::new() };
    let d = ix.defs();
    let m = a.module.mods.at(td.span.lo);
    td.methods
        .iter()
        .filter(|x| x.name != "drop" || t != TraitId::Drop)
        .filter_map(|x| {
            let f = ix.funcs.get(x.func)?;
            let (decl, _) = decl_in(a, f, &x.name, m, &d);
            Some(item(&x.name, if x.recv { kind::CI_METHOD } else { kind::CI_FUNCTION }, format!("{decl} (trait {})", ix.traits.name(t)), &doc_comment(a, f.span)))
        })
        .collect()
}

/// A trait method's declaration as its trait's module writes it, with the
/// trait: a completion item's detail.
pub(super) fn method_detail(a: &Analysis, t: TraitId, mi: usize) -> String {
    let ix = &a.index;
    let Some(td) = ix.traits.defs.get(t.0) else { return String::new() };
    let Some(f) = td.methods.get(mi).and_then(|x| ix.funcs.get(x.func)) else { return String::new() };
    let (decl, _) = decl_in(a, f, &td.methods[mi].name, a.module.mods.at(td.span.lo), &ix.defs());
    format!("{decl} (trait {})", ix.traits.name(t))
}

/// `Self` under the cursor where the checker records nothing (milestone
/// W's review): in a trait, the type implementing it; in an `impl`, its
/// type.
pub(super) fn self_hover(a: &Analysis, off: usize) -> Option<(Span, String)> {
    let text = a.text();
    let b = text.as_bytes();
    let (mut lo, mut hi) = (off.min(b.len()), off.min(b.len()));
    while lo > 0 && is_ident(b[lo - 1]) {
        lo -= 1;
    }
    while hi < b.len() && is_ident(b[hi]) {
        hi += 1;
    }
    if &text[lo..hi] != "Self" {
        return None;
    }
    let span = Span { lo: lo as u32, hi: hi as u32 };
    if let Some(ty) = enclosing_impl(text, lo) {
        return Some((span, format!("{}\n\nthe type of the `impl` around", md_code(&format!("Self = {ty}")))));
    }
    let tn = enclosing_trait(text, lo)?;
    Some((span, format!("{}\n\nthe type implementing trait `{tn}` (in an `impl`, the type it is for)", md_code(&format!("Self: {tn}")))))
}

/// The bounds of the type parameter named `name` declared before `pos`
/// (the nearest such declaration: the item being written).
pub(super) fn param_bounds(a: &Analysis, name: &str, pos: u32) -> Option<Vec<TraitId>> {
    let pd = a.index.params.iter().filter(|p| p.name == name && p.span.lo < pos && a.in_main(p.span.lo)).max_by_key(|p| p.span.lo)?;
    Some(pd.bounds.iter().collect())
}

/// The trait whose declaration's braces are open at `at` (from the text,
/// which may not parse): `Self.` inside it.
pub(super) fn enclosing_trait(text: &str, at: usize) -> Option<&str> {
    let before = &text[..at];
    let mut from = before.len();
    while let Some(i) = before[..from].rfind("trait ") {
        from = i;
        if i > 0 && is_ident(before.as_bytes()[i - 1]) {
            continue;
        }
        let rest = &before[i + 6..];
        let name_len = rest.bytes().take_while(|&b| is_ident(b)).count();
        let Some(open) = rest[name_len..].find('{') else { continue };
        if name_len == 0 || rest[name_len..name_len + open].contains(['}', ';', '(']) {
            continue;
        }
        let body = &rest[name_len + open..];
        let mut depth = 0i64;
        for b in body.bytes() {
            match b {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
        }
        return (depth > 0).then(|| &rest[..name_len]);
    }
    None
}

/// Completion where a trait's name goes: after `impl ` (with the program's
/// types, for an `impl` of a type's own), in `#[derive(` (the derivable
/// ones), after `trait NAME: ` or `+` there (the supertraits). None
/// elsewhere.
pub(super) fn trait_name_completion(a: &Analysis, uri: &str, toks: &[Token], start: usize, target: Target) -> Option<Vec<Json>> {
    let line_start = a.text()[..start].rfind('\n').map_or(0, |i| i + 1);
    let line = &a.text()[line_start..start];
    // `#[` and `#[allow(` (milestone A, plan §27.10; the tools review's
    // MINOR 9): `allow(all_zero_drop)`, the attribute a struct or enum
    // whose `Drop` may see an all-zero value takes.
    let doc = "`#[allow(all_zero_drop)]` on a struct or enum with a `Drop`: no warning for a value of it that may be all zero, whose `Drop` would never run (plan §27.4.1).";
    if line.trim_end().ends_with("#[") {
        return Some(vec![item("allow(all_zero_drop)", kind::CI_KEYWORD, "attribute".into(), doc)]);
    }
    if let Some(i) = line.rfind("#[allow(")
        && !line[i..].contains(')')
    {
        let written: Vec<&str> = line[i + 8..].split(',').map(str::trim).collect();
        return Some(if written.contains(&"all_zero_drop") { Vec::new() } else { vec![item("all_zero_drop", kind::CI_KEYWORD, "lint".into(), doc)] });
    }
    // `#[derive(A, ` : the derivable traits not hidden.
    if let Some(i) = line.rfind("#[derive(")
        && !line[i..].contains(')')
    {
        let m = a.module.mods.at(start as u32);
        let written: Vec<&str> = line[i + 9..].split(',').map(str::trim).collect();
        return Some(
            ["PartialOrd", "Ord", "Copy", "Clone", "PartialEq", "Eq", "Debug"]
                .iter()
                .filter(|n| !a.module.mods.hides_prelude(m, n) && !written.contains(n))
                .map(|n| item(n, kind::CI_INTERFACE, if matches!(*n, "PartialOrd" | "Ord") { "derive: generated".into() } else { "derive: checked".into() }, &builtin_doc(n)))
                .collect(),
        );
    }
    // The program's traits and types: from an analysis without this line
    // (being typed, it may not parse).
    let probe = std::cell::OnceCell::new();
    let p = || probe.get_or_init(|| without_line(a, uri, start, target));
    let trait_items = |qualified: bool| -> Vec<Json> {
        let a = p();
        let ix = &a.index;
        traits_seen(a, start as u32, qualified)
            .into_iter()
            .map(|(n, t)| {
                let doc = if t.prelude() { builtin_doc(t.name()) } else { ix.traits.defs.get(t.0).map_or(String::new(), |td| doc_comment(a, td.span)) };
                item(&n, kind::CI_INTERFACE, "trait".into(), &doc)
            })
            .collect()
    };
    let n = toks.len();
    // `box dyn `, `*dyn `, `*const dyn ` (milestone Y, plan §36.11): the
    // traits that can be `dyn`.
    if n >= 2 && matches!(&toks[n - 1].tok, Tok::Ident(w) if w == "dyn") && matches!(toks[n - 2].tok, Tok::Box | Tok::Star | Tok::Const) {
        // The names and the refusals from this analysis, as the bounds'
        // completion takes them (the built review's tools MINOR 3: the
        // analysis without this line of a file never analysed cleanly saw
        // only a library's traits).
        let ix = &a.index;
        let d = ix.defs();
        return Some(
            traits_seen(a, start as u32, true)
                .into_iter()
                .filter(|(_, t)| crate::dynobj::trait_refusal(*t, &d).is_none())
                .map(|(n, t)| {
                    let doc = if t.prelude() { builtin_doc(t.name()) } else { ix.traits.defs.get(t.0).map_or(String::new(), |td| doc_comment(a, td.span)) };
                    item(&n, kind::CI_INTERFACE, "trait".into(), &doc)
                })
                .collect(),
        );
    }
    // `trait NAME: A + `: supertraits.
    if n >= 3 && matches!(toks[n - 1].tok, Tok::Colon | Tok::Plus) {
        let lt = toks.iter().rposition(|t| !matches!(t.tok, Tok::Ident(_) | Tok::Colon | Tok::Plus | Tok::Dot));
        let from = lt.map_or(0, |i| i + 1);
        let word = |k: usize| match toks.get(k).map(|t| &t.tok) {
            Some(Tok::Ident(w)) => w.as_str(),
            _ => "",
        };
        let at = if word(from) == "pub" { from + 1 } else { from };
        if word(at) == "trait" && !word(at + 1).is_empty() && matches!(toks.get(at + 2).map(|t| &t.tok), Some(Tok::Colon)) {
            return Some(trait_items(true));
        }
    }
    // `impl ` and `impl<T: Ord> `: traits, then the program's types.
    let last_impl = toks.iter().rposition(|t| matches!(&t.tok, Tok::Ident(w) if w == "impl"))?;
    let rest = &toks[last_impl + 1..];
    let generics_closed = match rest.first().map(|t| &t.tok) {
        None => true,
        Some(Tok::Lt) => {
            let mut depth = 0;
            let mut end = None;
            for (k, t) in rest.iter().enumerate() {
                match t.tok {
                    Tok::Lt => depth += 1,
                    Tok::Gt => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(k);
                            break;
                        }
                    }
                    Tok::Shr => {
                        depth -= 2;
                        if depth <= 0 {
                            end = Some(k);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            end == Some(rest.len() - 1)
        }
        _ => false,
    };
    // At the item level only (`impl` starts the line's item).
    let item_start = last_impl == 0 || matches!(toks[last_impl - 1].tok, Tok::RBrace | Tok::Semi | Tok::RBracket);
    if !generics_closed || !item_start {
        return None;
    }
    let mut out = trait_items(true);
    let a = p();
    let ix = &a.index;
    let label = |key: &str| -> Option<String> {
        let mods = &a.module.mods;
        let m = mods.at(start as u32);
        match key.rsplit_once('.') {
            None if m == 0 => Some(key.to_string()),
            Some((mn, x)) if mods.list.get(m).is_some_and(|md| md.name == mn) => Some(x.to_string()),
            _ => mods.list.get(m)?.imports.iter().find(|(_, (k, _))| k == key).map(|(n, _)| n.clone()),
        }
    };
    for st in ix.structs.iter().filter(|st| !st.tuple && st.generic.is_none() && st.inst.is_none()) {
        if let Some(l) = label(&st.name) {
            out.push(item(&l, kind::CI_STRUCT, if st.union { "union".into() } else { "struct".into() }, ""));
        }
    }
    for e in ix.enums.iter().filter(|e| e.generic.is_none() && e.inst.is_none()) {
        if let Some(l) = label(&e.name) {
            out.push(item(&l, kind::CI_ENUM, "enum".into(), ""));
        }
    }
    Some(out)
}

/// An analysis of the document with the line holding `at` left empty
/// (being typed, it may not parse): same offsets before it.
pub(super) fn without_line(a: &Analysis, uri: &str, at: usize, target: Target) -> Analysis {
    let text = a.text();
    let ls = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let le = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let probe = format!("{}{}", &text[..ls], &text[le..]);
    analyze(uri, &probe, target, &a.open, &probe_context(a), a.program.clone())
}

/// Inside `impl Trait for X {`, where an item starts: the trait's methods
/// the `impl` doesn't write, each as its whole declaration with a body
/// that panics (plan §25.13). `start`: the word being typed's start.
pub(super) fn missing_methods(a: &Analysis, uri: &str, start: usize, off: usize, target: Target) -> Option<Vec<Json>> {
    let text = a.text();
    let ls = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let before = text[ls..start].trim();
    if !(before.is_empty() || before == "fn") {
        return None;
    }
    // Nothing after the cursor on its line: a new item is being written.
    let le = text[off..].find('\n').map_or(text.len(), |i| off + i);
    if !text[off..le].trim().is_empty() {
        return None;
    }
    // Cheaply first: the innermost open brace is an `impl ... for ... {`.
    let mut depth = 0i64;
    let open = text[..ls].bytes().enumerate().rev().find_map(|(k, b)| {
        match b {
            b'}' => depth += 1,
            b'{' if depth == 0 => return Some(k),
            b'{' => depth -= 1,
            _ => {}
        }
        None
    })?;
    let head_start = text[..open].rfind(['}', ';']).map_or(0, |k| k + 1);
    let head = &text[head_start..open];
    let k = head.rfind("impl")?;
    if k > 0 && is_ident(head.as_bytes()[k - 1]) {
        return None;
    }
    let head = &head[k + 4..];
    if !head.contains(" for ") && !head.contains("\tfor ") && !head.contains("\nfor ") {
        return None;
    }
    // The `impl` around: from an analysis of the text without this line
    // (which may not parse while it is typed).
    let p = without_line(a, uri, start, target);
    let probe = p.text();
    let at = ls as u32;
    let ix = &p.index;
    let (i, im) = ix.traits.impls.iter().enumerate().find(|(_, im)| !im.derived && p.in_main(im.span.lo) && im.span.lo < at && at < im.span.hi)?;
    let td = ix.traits.defs.get(im.trait_.0)?;
    // Directly in the `impl`'s braces, not in a method's body.
    let inner = &probe[im.span.lo as usize..ls];
    let depth = inner.bytes().fold(0i64, |d, b| match b {
        b'{' => d + 1,
        b'}' => d - 1,
        _ => d,
    });
    if depth != 1 {
        return None;
    }
    let m = p.module.mods.at(im.span.lo);
    let d = ix.defs();
    let mut out = Vec::new();
    for (mi, x) in td.methods.iter().enumerate() {
        if im.methods.get(mi).copied().flatten().is_some() || (im.trait_ == TraitId::Drop && x.name != "drop") {
            continue;
        }
        let Some(f) = ix.funcs.get(x.func) else { continue };
        // The trait's arguments substituted (milestone I; the tools
        // review's T6): `rhs: V`, not the trait's `rhs: Rhs`.
        let (params, ret) = crate::names::impl_method_types(&d, i, &f.params.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>(), &f.ret);
        let f = crate::ide::Sig { params: f.params.iter().map(|(n, _)| n.clone()).zip(params).collect(), ret, ..f.clone() };
        let (decl, _) = decl_in(&p, &f, &x.name, m, &d);
        let body = format!("{decl} {{\n    panic(\"not implemented\");\n}}");
        let insert = if before == "fn" { body.strip_prefix("fn ").unwrap_or(&body).to_string() } else { body };
        let what = if x.provided { "provided: write it to replace the trait's" } else { "required" };
        let mut j = item(&x.name, kind::CI_METHOD, decl.clone(), what);
        if let Json::Obj(fs) = &mut j {
            fs.push(("insertText".into(), s(insert)));
            fs.push(("filterText".into(), s(x.name.clone())));
            fs.push(("sortText".into(), s(format!("{}{mi:03}", u8::from(x.provided)))));
        }
        out.push(j);
    }
    // Its associated types and constants it doesn't give (milestone I,
    // plan §28.10): `type Output = ` and `let MIN: u8 = `, the value for the
    // author to write (`before` an empty line only: neither starts with
    // `fn`).
    if before.is_empty() {
        let decl = p.module.items.iter().find_map(|it| match it {
            ast::Item::Impl(x) if x.span == im.span => Some(x),
            _ => None,
        });
        let types: Vec<&str> = decl.map(|x| x.assoc.iter().map(|(n, _)| n.name.as_str()).collect()).unwrap_or_default();
        let consts: Vec<&str> = decl.map(|x| x.consts.iter().map(|c| c.name.name.as_str()).collect()).unwrap_or_default();
        let map = crate::gtraits::trait_map(&im.inst(), &im.ty, &d);
        for (k, x) in td.assoc.iter().enumerate() {
            if types.contains(&x.name.as_str()) {
                continue;
            }
            let mut j = item(&x.name, kind::CI_TYPE_PARAMETER, format!("type {} (trait {})", x.name, ix.traits.name(im.trait_)), "required: its value");
            if let Json::Obj(fs) = &mut j {
                fs.push(("insertText".into(), s(format!("type {} = ", x.name))));
                fs.push(("sortText".into(), s(format!("/{k:03}"))));
            }
            out.push(j);
        }
        for (k, c) in td.consts.iter().enumerate() {
            if consts.contains(&c.name.as_str()) {
                continue;
            }
            let ty = show(&p, &crate::types::subst(&c.ty, &map, d));
            let what = if c.default.is_some() { "provided: write it to replace the trait's default" } else { "required: its value" };
            let mut j = item(&c.name, kind::CI_CONSTANT, format!("let {}: {ty} (trait {})", c.name, ix.traits.name(im.trait_)), what);
            if let Json::Obj(fs) = &mut j {
                fs.push(("insertText".into(), s(format!("let {}: {ty} = ", c.name))));
                fs.push(("sortText".into(), s(format!("/{}{k:03}", u8::from(c.default.is_some())))));
            }
            out.push(j);
        }
    }
    Some(out)
}

/// The inherent constants of `t`'s struct or enum (milestone I, IB2: the
/// top-level constants keyed `Type::NAME`) as completion items after
/// `Type.` (the tools review's T9).
pub(super) fn inherent_consts(a: &Analysis, t: &Type) -> Vec<Json> {
    let ix = &a.index;
    let key = match crate::types::head_of(t, &ix.defs()) {
        Some(crate::types::Head::Struct(s)) => ix.structs.get(s).map(|x| x.name.clone()),
        Some(crate::types::Head::Enum(e)) => ix.enums.get(e).map(|x| x.name.clone()),
        _ => None,
    };
    let Some(key) = key else { return Vec::new() };
    let prefix = format!("{key}::");
    ix.globals
        .iter()
        .filter_map(|g| {
            let name = g.name.strip_prefix(&prefix)?;
            let ty = g.ty.as_ref().map_or("?".to_string(), |t| show(a, t));
            Some(item(name, kind::CI_CONSTANT, format!("let {name}: {ty} (inherent constant)"), &doc_comment(a, g.span)))
        })
        .collect()
}

/// A trait's associated types (`types`) or constants as completion items
/// (milestone I, plan §28.10): after `T.` in a type, its bounds' types; in
/// an expression, their constants beside the functions.
pub(super) fn assoc_items(a: &Analysis, t: TraitId, types: bool) -> Vec<Json> {
    let ix = &a.index;
    let Some(td) = ix.traits.defs.get(t.0) else { return Vec::new() };
    let tn = ix.traits.name(t);
    let n = if types { td.assoc.len() } else { td.consts.len() };
    (0..n)
        .filter_map(|k| {
            let def = if types { Def::AssocType(t, k) } else { Def::AssocConst(t, k) };
            let (decl, span) = assoc_decl(a, &def)?;
            let name = super::rename::def_name(a, &def)?;
            Some(item(&name, if types { kind::CI_TYPE_PARAMETER } else { kind::CI_CONSTANT }, format!("{decl} (trait {tn})"), &doc_comment(a, span)))
        })
        .collect()
}
