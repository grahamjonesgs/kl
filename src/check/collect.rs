//! Milestone E's `collect` and `unzip` in the checker (plan §35.3):
//! `collect`'s "can't tell what it builds" message, and `unzip`, a
//! built-in method of iterators found after every trait's method that
//! calls lib/iter.kl's `unzip_of` (a provided method's `where Self:
//! Iterator<Item = (A, B)>` would bind all of `Iterator`, IB33).

use super::*;

impl FnChecker<'_> {
    /// `it.unzip()` on an iterator of pairs: `$iter.unzip_of(it)`, a
    /// `([dyn]A, [dyn]B)`; else `b` back.
    pub(super) fn unzip_call(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> Result<hir::Expr, hir::Expr> {
        let l = self.g.traits.lang.clone();
        let (Some(fid), Some(it)) = (l.unzip_of, l.iterator) else { return Err(b) };
        if name.name != "unzip" || b.ty.contains_error() || b.ty.is_flexible() || !self.has_trait(&b.ty, it, true) {
            return Err(b);
        }
        let _ = bspan;
        crate::ide::use_(name.span, crate::ide::Def::Builtin("unzip"));
        if !args.is_empty() {
            self.diags.push(Diag::error(span, format!("`unzip` takes no arguments, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" })));
            for a in args {
                self.expr(a, None);
            }
            return Ok(err_expr(span));
        }
        let d = self.g.defs();
        let item = crate::gtraits::project(&b.ty, &crate::types::TraitInst::bare(it), 0, d).unwrap_or(Type::Error);
        if item.contains_error() {
            return Ok(err_expr(span));
        }
        let pair = match &item {
            Type::Struct(id) if d.structs[*id].tuple && d.structs[*id].fields.len() == 2 => Some((d.structs[*id].fields[0].1.clone(), d.structs[*id].fields[1].1.clone())),
            _ => None,
        };
        let Some((a, bt)) = pair else {
            let shown = self.show(&item).to_string();
            let d = match &item {
                Type::Param(q) if self.g.params[*q].proj.is_some() => {
                    let on = self.show(&b.ty).to_string();
                    Diag::error(name.span, format!("`{shown}` isn't known to be a pair, which `unzip` needs")).help(format!("bind it: `{on}: Iterator<Item = (A, B)>`"))
                }
                _ => Diag::error(name.span, format!("`unzip` needs an iterator of pairs, and this one gives {}", crate::names::a_code(&shown))).note(None, "it splits each `(a, b)` into two `[dyn]`s"),
            };
            self.diags.push(d);
            return Ok(err_expr(span));
        };
        let gens = self.g.funcs[fid].generics.clone();
        let targs = vec![a, bt, b.ty.clone()];
        // (`unzip_of` is in LT2's audited set: its id first.)
        let ok = self.targs_ok_at(fid, &gens, &targs, span);
        let cid = self.take_call();
        if !ok {
            return Ok(err_expr(span));
        }
        let ret = self.subst_all(&self.g.funcs[fid].ret.clone(), &gens, &targs);
        if !self.admitted_result_ok(cid, &ret, "`unzip`", span) {
            return Ok(err_expr(span));
        }
        self.call_edges(fid, &targs, span);
        Ok(hir::Expr { kind: H::Call(fid, targs, vec![b], cid), ty: ret, span })
    }

    /// `it.collect()` where nothing says what it builds (plan §35.3.2):
    /// refused, never guessed (ED2), with the type written out (Kl has no
    /// `_`) and, for a `let` without a type, the fix that gives it one.
    pub(super) fn collect_untyped(&mut self, st: &Type, name: &ast::Ident, span: Span) {
        let d = self.g.defs();
        let item = self.g.traits.lang.iterator.and_then(|it| crate::gtraits::project(st, &crate::types::TraitInst::bare(it), 0, d));
        let want = match item {
            Some(i) if !i.contains_error() && !i.is_flexible() => format!("[dyn]{}", self.show(&i)),
            _ => "[dyn]T".to_string(),
        };
        let mut diag = Diag::error(span, "can't tell what `collect` builds here: nothing says which collection")
            .note(None, "`collect` builds the type expected of it (`[dyn]T`, `String`, `Option<..>`, a type of yours), and Kl doesn't guess one")
            .help(format!("give the result a type (`let v: {want} = ...`) or write `.collect.<{want}>()`"));
        if let Some((at, init)) = self.let_untyped
            && init == span
        {
            let at = Span { lo: at.hi, hi: at.hi };
            diag = diag.fix(format!("give it the type `{want}`"), vec![(at, format!(": {want}"))]);
        }
        let _ = name;
        self.diags.push(diag);
    }

    /// `it.collect()` into `b`, `it` of type `st`: is `b` one that can be
    /// built from `it`'s values? If not, reported (plan §35.3.3: "`X` isn't
    /// `FromIterator<A>`", with what to collect into instead).
    pub(super) fn collect_target_ok(&mut self, st: &Type, b: &Type, bspan: Span, name: &ast::Ident, span: Span) -> bool {
        let l = self.g.traits.lang.clone();
        let (Some(fi), Some(it)) = (l.from_iterator, l.iterator) else { return true };
        let d = self.g.defs();
        if crate::types::has_param(b, &d) {
            return true;
        }
        let Some(item) = crate::gtraits::project(st, &crate::types::TraitInst::bare(it), 0, d) else { return true };
        if item.contains_error() || item.is_flexible() || crate::types::has_param(&item, &d) {
            return true;
        }
        let inst = crate::types::TraitInst { trait_: fi, args: vec![item.clone()], bindings: Vec::new() };
        if crate::gtraits::satisfies_inst(b, &inst, &d, self.g.os_module().is_some()).is_ok() {
            return true;
        }
        let bs = self.show(b).to_string();
        let is = self.show(&item).to_string();
        let mut diag = Diag::error(span, format!("`{bs}` isn't `FromIterator<{is}>`, so `collect` can't build it from these values")).note(None, format!("the iterator gives {}", crate::names::a_code(&is)));
        let _ = name;
        // A range written with literal ends gives `i64`s (W's rule: a
        // receiver is typed first, plan §35.15, ED28).
        let literal_range = self.g.text_of(bspan).is_some_and(|t| {
            let t = t.trim();
            // `(a..b)` whole, its start a literal.
            let mut depth = 0;
            let closes_at_end = t.char_indices().all(|(i, c)| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                depth > 0 || i == t.len() - 1
            });
            t.starts_with('(') && closes_at_end && t.contains("..") && t[1..].chars().next().is_some_and(|c| c.is_ascii_digit() || c == '-')
        });
        let inner = |t: &Type| -> Option<(crate::types::Builtin, Vec<Type>)> {
            match t {
                Type::Tagged(id) => d.enums[*id].generic.clone(),
                _ => None,
            }
        };
        diag = match b {
            Type::Dyn(e) if item.is_int() && e.is_int() && literal_range => {
                let es = self.show(e).to_string();
                diag.help(format!("the range's values are `i64`: give its start the type, `(0 as {es})..`, or convert them, `.map(|x| x as {es})`"))
            }
            Type::Dyn(e) => {
                let es = self.show(e).to_string();
                diag.help(format!("collect into a `[dyn]{is}`, or make the values `{es}`s first with `.map(..)`"))
            }
            Type::Slice(_, View::Own) => diag.note(None, "a `box []T` isn't collected into in Kl (Rust's `Box<[T]>` is)").help(format!("collect into a `[dyn]{is}`")),
            Type::String => diag.note(None, "a `String` is collected from `String`s").help("make them `String`s first: `.map(|x| format(x))`"),
            _ => match (inner(b), inner(&item)) {
                (Some((crate::types::Builtin::Result, ba)), Some((crate::types::Builtin::Result, ia))) if ba[1] != ia[1] => {
                    let (be, ie) = (self.show(&ba[1]).to_string(), self.show(&ia[1]).to_string());
                    let ok = self.show(&ba[0]).to_string();
                    diag.note(None, format!("the values' errors are `{ie}`, and a `Result` collected keeps the first as it is, so its error type is `{ie}`, not `{be}`")).help(format!("collect into `Result<{ok}, {ie}>` (`.collect.<Result<{ok}, {ie}>>()`), then convert its error"))
                }
                (Some((_, ba)), _) if ba[0] == Type::Unit => diag.note(None, "`()` isn't a collection in Kl: it can't be a type argument of the rule").help("run it in a `for` loop, with `?` on each value"),
                (Some((bb, _)), Some((ib, _))) if bb == ib => diag,
                (Some((crate::types::Builtin::Option, _)), _) => diag.note(None, "an `Option` is collected from `Option`s: `Some` of the values, or `None` at the first `None`"),
                (Some((crate::types::Builtin::Result, _)), _) => diag.note(None, "a `Result` is collected from `Result`s: `Ok` of the values, or the first `Err`"),
                _ if self.hidden_prelude_note(fi, span).is_some() => diag.help(format!("collect into a `[dyn]{is}`")),
                _ => diag.help(format!("implement `FromIterator<{is}> for {bs}`, or collect into a `[dyn]{is}`")),
            },
        };
        if let Some(n) = self.hidden_prelude_note(fi, span) {
            diag = diag.note(None, n);
        }
        self.diags.push(diag);
        false
    }

    /// `rev`, `next_back`, ... on an iterator that isn't
    /// `DoubleEndedIterator` (plan §35.5.5): why, and what to do.
    pub(super) fn not_double_ended(&mut self, b: hir::Expr, name: &ast::Ident, args: &[ast::Expr], span: Span) -> Result<hir::Expr, hir::Expr> {
        let l = self.g.traits.lang.clone();
        let (Some(it), Some(de)) = (l.iterator, l.double_ended) else { return Err(b) };
        let m = name.name.as_str();
        if !crate::jlib::E_DEI_METHODS.contains(&m) || b.ty.contains_error() || b.ty.is_flexible() || !self.has_trait(&b.ty, it, true) || self.has_trait(&b.ty, de, true) {
            return Err(b);
        }
        if self.hidden_prelude_note(de, name.span).is_some() {
            return Err(b);
        }
        let shown = crate::jlib::shown_j(&self.show(&b.ty).to_string());
        let mut d = Diag::error(name.span, format!("`{shown}` has no method `{m}`: it isn't `DoubleEndedIterator`"));
        let adapter = match &b.ty {
            Type::Struct(id) => {
                let n = crate::jlib::shown_j(&self.g.structs[self.g.structs[*id].inst.as_ref().map_or(*id, |(t, _)| *t)].name);
                ["Enumerate", "Zip", "Take", "Skip", "StepBy", "TakeWhile", "SkipWhile", "MapWhile", "Scan", "FlatMap"].into_iter().find(|a| n == format!("iter.{a}") || n == format!("$iter.{a}"))
            }
            _ => None,
        };
        d = match adapter {
            Some("Enumerate" | "Zip" | "Take" | "Skip" | "StepBy") => d.note(None, "`enumerate`, `zip`, `take`, `skip` and `step_by` go backwards in Rust only when they know their length (`ExactSizeIterator`), which Kl doesn't have yet"),
            Some("FlatMap") => d.note(None, "`flat_map` doesn't go backwards in Kl yet"),
            Some(_) => d.note(None, "`take_while`, `skip_while`, `map_while` and `scan` only go forwards (as in Rust)"),
            None if matches!(&b.ty, Type::Struct(id) if !self.g.mods.list[self.g.mods.at(self.g.struct_spans.get(*id).map_or(0, |s| s.lo))].builtin) => {
                d.help(format!("give it one: `impl DoubleEndedIterator for {shown} {{ fn next_back(var self) -> Option<..> {{ ... }} }}`"))
            }
            None => d,
        };
        if adapter.is_some() {
            d = d.help("collect it first (`let v: [dyn]T = ...collect();`), then `v.into_iter().rev()`");
        }
        self.diags.push(d);
        for a in args {
            self.expr(a, None);
        }
        Ok(err_expr(span))
    }

    /// What builds `it.collect()`'s target `b` (`it` of type `st`), for the
    /// hover (plan §35.9): an `impl` (klc's or the program's), or klc's
    /// rule for an `Option` or a `Result`.
    pub(super) fn collect_builder(&self, st: &Type, b: &Type) -> String {
        let d = self.g.defs();
        let item = self.g.traits.lang.iterator.and_then(|it| crate::gtraits::project(st, &crate::types::TraitInst::bare(it), 0, d));
        let bs = self.show(b).to_string();
        if let (Some(item), Type::Tagged(id)) = (&item, b)
            && let Some((k, _)) = &d.enums[*id].generic
            && crate::gtraits::from_iter_rule(b, Some(item), &d).is_some()
        {
            let is = self.show(item).to_string();
            return match k {
                crate::types::Builtin::Option => format!("built by klc's rule: `{bs}` from `{is}`s, stopping at the first `None`"),
                crate::types::Builtin::Result => format!("built by klc's rule: `{bs}` from `{is}`s, stopping at the first `Err`"),
            };
        }
        if let (Some(fi), Some(item)) = (self.g.traits.lang.from_iterator, &item) {
            let inst = crate::types::TraitInst { trait_: fi, args: vec![item.clone()], bindings: Vec::new() };
            if let Some((i, _)) = crate::gtraits::impl_for_inst(b, &inst, &d) {
                let im = &self.g.traits.impls[i];
                let whose = if self.g.mods.list[self.g.mods.at(im.span.lo)].builtin { "klc's " } else { "" };
                return format!("built by {whose}`impl {} for {}`", self.g.inst_text(&im.inst(), &im.ty), self.show(&im.ty));
            }
        }
        format!("builds a `{bs}`")
    }
}
