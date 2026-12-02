//! The sorts and `retain` (milestone J-b, plan §30.6.4): built-in methods
//! of what lends a writable slice (a `var` array `[N]T`, a `[dyn]T`, a
//! `box []T`, a `[]T`) and of `[dyn]T`, found after every trait's method
//! (§30.6.1). Each is a call of a private generic function of lib/slice.kl
//! (`$slice`, loaded only for a program that names one of them, §30.7),
//! whose function parameter is only called, so a closure that holds views
//! may be given.
//!
//! `xs.sort()`, `xs.sort_by(f)`, `xs.sort_by_key(f)` and the
//! `sort_unstable` names (the same stable sort: it meets their contract)
//! call `$slice.sort`, `sort_by`, `sort_by_key` with `xs[..]`; `v.retain(f)`
//! calls `$slice.retain` with `&v`. The element type may be `str` there
//! (JD36): those functions use `T` only as their sequence's element and
//! behind `*const T`, and move elements only by `swap` (and `retain`'s
//! `take` of a removed one), a property `slice_str_walk` checks.

use super::*;

/// The library function each method calls.
fn library_fn(m: &str) -> Option<&'static str> {
    Some(match m {
        "sort" | "sort_unstable" => "sort",
        "sort_by" | "sort_unstable_by" => "sort_by",
        "sort_by_key" | "sort_unstable_by_key" => "sort_by_key",
        "retain" => "retain",
        _ => return None,
    })
}

impl FnChecker<'_> {
    /// `b.name(args)` with `name` one of the sorts or `retain` on a value
    /// that has them: the call; else `b` back.
    pub(super) fn slice_method(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> Result<hir::Expr, hir::Expr> {
        let m = name.name.as_str();
        let Some(lf) = library_fn(m) else { return Err(b) };
        let x = auto_deref(b.clone());
        let elem = match (&x.ty, m) {
            (Type::Dyn(t), _) => (**t).clone(),
            (Type::Array(t, _) | Type::Slice(t, View::Mut | View::Const | View::Own), _) if m != "retain" => (**t).clone(),
            _ => return Err(b),
        };
        let key = format!("{}.{lf}", crate::modules::SLICE);
        let Some(&fid) = self.g.func_ids.get(&key) else { return Err(b) };
        let doc: &'static str = crate::jlib::SLICE_METHODS.iter().find(|s| **s == m).unwrap();
        crate::ide::use_(name.span, crate::ide::Def::Builtin(doc));
        let fail = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
            Ok(err_expr(span))
        };
        if self.shared_root(&x).is_some() {
            self.shared_no_view(&x, bspan, &format!("call `{m}` on"));
            return fail(self);
        }
        let place = matches!(x.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_));
        let access = if place { self.place_access(&x) } else { Access::Temp };
        let shown = self.show(&x.ty).to_string();
        let read_only = |c: &mut Self, why: String| {
            let what = c.g.text_of(bspan).unwrap_or_else(|| "it".into());
            let d = Diag::error(bspan, format!("`{m}` changes {}, and `{what}` is {why}", if m == "retain" { "the `[dyn]`" } else { "the elements' order" }));
            let d = match &x.kind {
                _ if matches!(x.ty, Type::Slice(_, View::Const)) => d.help("give it a writable slice (`[]T`) where it comes from"),
                H::Local(id) if !c.locals[*id].param => d.help(format!("declare `{what}` with `var`")),
                _ => d,
            };
            c.diags.push(d);
        };
        // `sort` orders by `Ord` (its `T: Ord`), said here in the method's
        // words rather than lib/slice.kl's.
        if lf == "sort" && !elem.contains_error() && crate::check::ops::orderable_total(&elem, &self.g.defs()).is_err() {
            let shown = self.show(&elem).to_string();
            self.diags.push(
                Diag::error(name.span, format!("`{m}` orders the elements by `Ord`, and `{shown}` isn't `Ord`"))
                    .help("give `sort_by` a comparison (`|a, b| a.key.cmp(&b.key)`), or `sort_by_key` a key that is `Ord`"),
            );
            return fail(self);
        }
        let recv = if m == "retain" {
            // `*[dyn]T`: the `[dyn]` itself, writable.
            match access {
                Access::Write => hir::Expr { kind: H::AddrOf(Box::new(x)), ty: Type::Ptr(Box::new(Type::Dyn(Box::new(elem.clone()))), View::Mut), span: bspan },
                Access::Read(_) => {
                    read_only(self, format!("read-only ({shown})"));
                    return fail(self);
                }
                Access::Temp => {
                    self.diags.push(Diag::error(bspan, format!("`retain` changes the `[dyn]` it is called on, and this {shown} is a temporary value")).help("put it in a `var` first"));
                    return fail(self);
                }
            }
        } else {
            // `[]T`, writable: the slice itself, or all of what lends it.
            match (&x.ty, access) {
                (Type::Slice(_, View::Const), _) => {
                    read_only(self, format!("a read-only slice ({shown})"));
                    return fail(self);
                }
                (Type::Slice(_, View::Mut), _) => x,
                (_, Access::Read(_)) => {
                    read_only(self, format!("read-only ({shown})"));
                    return fail(self);
                }
                (t, Access::Temp) if t.is_growable() => {
                    self.diags.push(Diag::error(bspan, format!("`{m}` on a temporary {shown} would sort a value nobody sees again")).help("put it in a `var` first"));
                    return fail(self);
                }
                _ => hir::Expr { kind: H::Slice(Box::new(x), None, None, false), ty: Type::Slice(Box::new(elem.clone()), View::Mut), span: bspan },
            }
        };
        let sig = &self.g.funcs[fid];
        let (params, ret, gens, names) = (sig.params.clone(), sig.ret.clone(), sig.generics.clone(), sig.param_names.clone());
        let mut known: Vec<Option<Type>> = vec![None; gens.len()];
        known[0] = Some(elem.clone());
        let what = format!("`{m}`");
        // (`T = str` here: JD36's exemption, `settle`.)
        let saved = std::mem::replace(&mut self.slice_str, (elem == Type::Str).then_some(gens[0]));
        let r = self.generic_args(fid, &params[1..], &ret, args, known, expected, &what, Some((m, &names[1..])), span);
        self.slice_str = saved;
        let Some((targs, rest)) = r else { return Ok(err_expr(span)) };
        let ret = self.subst_all(&ret, &gens, &targs);
        self.call_edges(fid, &targs, span);
        crate::ide::inst(name.span, &gens, &targs);
        let mut vals = vec![recv];
        vals.extend(rest);
        Ok(hir::Expr { kind: H::Call(fid, targs, vals), ty: ret, span })
    }
}
