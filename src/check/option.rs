//! `Option` and `Result` in the checker (milestone O): the variants written
//! bare (`Some(x)`, `None`, `Ok(x)`, `Err(e)`) with their type from the
//! context, their patterns, their methods, `?`, `if let`, `while let`,
//! let-else, and `wait change ... within T ms` without `else`.
//!
//! Each instantiation is an ordinary tagged union (types.rs
//! `Enums::intern`), and everything here becomes the typed tree's existing
//! forms: `Variant`, `Match`, `Loop`, `Break`, `Return`, `Panic`, `Let`. So
//! the ownership and borrow checks (own.rs, borrow.rs, loans.rs) and the
//! lowering see a `match`, with its moves and views, and nothing new:
//!
//! - `e?` is `match e { Some(v) => v, None => return None }` (`Ok(v) => v,
//!   Err(x) => return Err(x)`), so the deferred statements run on the early
//!   return as for any `return`;
//! - `if let P = e { A } else { B }` is `match e { P => A, _ => B }`;
//! - `while let P = e { A }` is `loop { match e { P => A, _ => break } }`;
//! - `let P = e else { B };` binds each name of P with a `let` whose value
//!   is `match e { P => name, _ => B }` (B must diverge);
//! - `o.unwrap()` is `match o { Some(v) => v, _ => panic(...) }`, and the
//!   other methods likewise, so a method taking the value (`unwrap`,
//!   `expect`, `unwrap_or`, `unwrap_err`) moves its payload out of a place
//!   the function owns, exactly as a `match` does.

use super::*;
use crate::names::builtin_variant;
use crate::types::{Builtin, EnumId, BUILTIN_VARIANTS};

impl FnChecker<'_> {
    /// How users write variant `vi` of enum `eid`: `Some`, or `E.V`.
    pub(super) fn variant_shown(&self, eid: usize, vi: usize) -> String {
        let def = &self.g.enums[eid];
        match def.generic {
            Some(_) => def.variants[vi].name.clone(),
            None => format!("{}.{}", def.name, def.variants[vi].name),
        }
    }

    /// The built-in generic enum `t` is an instantiation of, and its id.
    pub(super) fn builtin_of(&self, t: &Type) -> Option<(Builtin, EnumId)> {
        match t {
            Type::Tagged(id) => self.g.enums[*id].generic.as_ref().map(|(b, _)| (*b, *id)),
            _ => None,
        }
    }

    /// `Option` or `Result`, or a pointer to one (a method's receiver).
    pub(super) fn builtin_receiver(&self, t: &Type) -> Option<(Builtin, EnumId)> {
        match t {
            Type::Ptr(inner, _) => self.builtin_of(inner),
            t => self.builtin_of(t),
        }
    }

    /// `Some(x)`, `None`, `Ok(x)` or `Err(e)` (`args` None when written
    /// without parentheses). The type comes from the context (`expected`);
    /// without one, `Some(x)` is an `Option` of x's type, and the others are
    /// an error (nothing tells the other type).
    pub(super) fn bare_variant(&mut self, n: &str, name_span: Span, args: Option<&[ast::Expr]>, expected: Option<&Type>, span: Span) -> hir::Expr {
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        let &(vname, b, vi) = BUILTIN_VARIANTS.iter().find(|(v, _, _)| *v == n).expect("a built-in variant");
        crate::ide::use_(name_span, crate::ide::Def::Builtin(vname));
        let check_all = |c: &mut Self| {
            for a in args.unwrap_or(&[]) {
                c.expr(a, None);
            }
        };
        let holds = vname != "None";
        match args {
            Some(_) if !holds => {
                self.diags.push(Diag::error(span, "`None` holds no value; write it without `()`"));
                check_all(self);
                return err_expr(span);
            }
            None if holds => {
                self.diags.push(Diag::error(span, format!("`{n}` holds a value: write `{n}(x)`")));
                return err_expr(span);
            }
            Some(a) if a.len() != 1 => {
                self.diags.push(Diag::error(span, format!("`{n}` holds one value, but {} were given", a.len())));
                check_all(self);
                return err_expr(span);
            }
            _ => {}
        }
        let mut want = expected.and_then(|t| self.builtin_of(t)).filter(|(eb, _)| *eb == b).map(|(_, id)| id);
        // A closure whose result type is being worked out (milestone J,
        // plan §30.4.5): what its `?`s and `return`s said so far fills
        // the holes (`Ok(v * 2)` after a `?` on a `Result<_, E>`). (Only
        // the first pass; the second checks against the type found.)
        if want.is_none()
            && expected.is_none()
            && let Some(p) = self.ret_infer().cloned()
        {
            match p {
                super::closures::Partial::Full(t) => want = self.builtin_of(&t).filter(|(eb, _)| *eb == b).map(|(_, id)| id),
                super::closures::Partial::Result(e) if vname == "Ok" => {
                    let x = self.expr(&args.unwrap()[0], None);
                    if x.ty.is_flexible() {
                        return if x.ty == Type::Never { x } else { err_expr(span) };
                    }
                    let t = self.g.generic(Builtin::Result, vec![x.ty.clone(), e], span, self.diags);
                    let Type::Tagged(id) = t else { return err_expr(span) };
                    return mk(H::Variant(id, 0, vec![x]), t);
                }
                // A `?` said the other one.
                super::closures::Partial::Option | super::closures::Partial::Result(_) if (b == Builtin::Result) == matches!(p, super::closures::Partial::Option) => {
                    let said = if b == Builtin::Result { "an `Option` (a `?` on one)" } else { "a `Result` (a `?` on one)" };
                    *self.ret_infer().unwrap() = super::closures::Partial::Bad(said.into(), format!("`{n}`, {}", if b == Builtin::Result { "a `Result`" } else { "an `Option`" }));
                    check_all(self);
                    return err_expr(span);
                }
                _ => {}
            }
        }
        let Some(id) = want else {
            // `Some(x)` without a context: an Option of x's type.
            if vname == "Some" {
                let x = self.expr(&args.unwrap()[0], None);
                match &x.ty {
                    Type::Never => return x,
                    Type::Error => return err_expr(span),
                    _ => {}
                }
                let t = self.g.generic(Builtin::Option, vec![x.ty.clone()], span, self.diags);
                let Type::Tagged(id) = t else { return err_expr(span) };
                return mk(H::Variant(id, 1, vec![x]), t);
            }
            check_all(self);
            // The expected type is wrong already (reported).
            if expected.is_some_and(|t| t.contains_error()) {
                return err_expr(span);
            }
            if let Some(t) = expected.filter(|t| !t.is_flexible()) {
                let msg = format!("mismatched types: expected {}, found `{n}`, a variant of `{}`", self.show(t), b.name());
                self.diags.push(Diag::error(span, msg));
                return err_expr(span);
            }
            let (what, example) = match b {
                Builtin::Option => (format!("which `Option` type `{n}` is here"), "`let x: Option<i64> = None;`".to_string()),
                Builtin::Result => (format!("which `Result` type `{n}(...)` is here: it needs both the value's type and the error's"), format!("`let r: Result<i64, text.ParseError> = {n}(...);`")),
            };
            self.diags.push(
                Diag::error(span, format!("can't tell {what}"))
                    .note(None, "`None`, `Ok(x)` and `Err(e)` take their type from where they are used: a variable's declared type, a parameter, the function's result, or the other branch of an `if` or `match`")
                    .help(format!("give the variable a type: {example}")),
            );
            return err_expr(span);
        };
        let fields = self.g.enums[id].variants[vi].fields.clone();
        let vals = match args {
            Some(a) => vec![self.expr_into(&a[0], &fields[0], &Dest::Other)],
            None => Vec::new(),
        };
        mk(H::Variant(id, vi, vals), Type::Tagged(id))
    }

    /// The pattern `Some(x)`, `None`, `Ok(v)` or `Err(e)` against a value of
    /// type `sty`.
    pub(super) fn builtin_pattern(&mut self, variant: &ast::Ident, fields: &Option<Vec<ast::Pattern>>, sty: &Type, pspan: Span, multi: bool, seen: &mut Vec<String>) -> hir::Pat {
        let b = builtin_variant(&variant.name).expect("a built-in variant");
        let Some(eid) = self.builtin_of(sty).filter(|(sb, _)| *sb == b).map(|(_, id)| id) else {
            let msg = format!("mismatched types: the value is {}, but this pattern is a variant of `{}`", self.show(sty), b.name());
            let mut d = Diag::error(pspan, msg);
            if let Some(e) = sty.enum_id()
                && self.g.enums[e].generic.is_none()
                && self.g.enums[e].variants.iter().any(|v| v.name == variant.name)
            {
                let ename = self.g.enums[e].name.clone();
                d = d.help(format!("a variant of `{ename}` is written `{ename}.{}`", variant.name));
            } else if let Type::Ptr(t, _) = sty
                && self.builtin_of(t).is_some()
            {
                d = d.note(None, "dereference the pointer: `match *p { ... }`");
            }
            self.diags.push(d);
            self.patterns_as_error(fields.iter().flatten(), multi, seen);
            return hir::Pat::Wild;
        };
        let vi = self.g.enums[eid].variants.iter().position(|v| v.name == variant.name).expect("the variant");
        crate::ide::use_(variant.span, crate::ide::Def::Variant(eid, vi));
        self.variant_pattern(eid, vi, fields, pspan, multi, seen)
    }

    /// What a `match`-like form needs of the value it matches (`s`): how
    /// owner values are bound (None: they move out; else as views of this
    /// kind), and whether it can be matched at all (reported if not).
    /// Is `t` (its head) a struct or enum declared in one of the
    /// program's modules, not klc's (the orphan rule's types an `impl` of
    /// klc's trait may be written for or with, milestone I)?
    fn programs_type(&self, t: &Type) -> bool {
        let g = &self.g;
        let m = match crate::types::head_of(t, &g.defs()) {
            Some(crate::types::Head::Struct(s)) => g.struct_spans.get(s).map(|sp| g.mods.at(sp.lo)),
            Some(crate::types::Head::Enum(e)) => g.enum_spans.get(e).map(|sp| g.mods.at(sp.lo)),
            _ => None,
        };
        m.is_some_and(|m| g.mods.list.get(m).is_some_and(|md| !md.builtin))
    }

    /// Could the program write `impl From<se> for re` (milestone I, the
    /// orphan rule; the verification's MINOR 2)? `re` a struct or enum of
    /// the program's that isn't generic, or `se` one (an instance too) and
    /// `re` a number type, `bool` or String: never an instance of a
    /// generic type (`Option<P>`, `W<i64>`) as `Self`.
    fn from_writable(&self, se: &Type, re: &Type) -> bool {
        let d = self.g.defs();
        let plain = |t: &Type| match t {
            Type::Struct(id) => d.structs.get(*id).is_some_and(|s| s.params.is_empty() && s.inst.is_none() && s.generic.is_none() && !s.tuple),
            Type::Enum(id) | Type::Tagged(id) => d.enums.get(*id).is_some_and(|e| e.params.is_empty() && e.inst.is_none() && e.generic.is_none()),
            _ => false,
        };
        (self.programs_type(re) && plain(re)) || (self.programs_type(se) && (re.is_int() || matches!(re, Type::Bool | Type::F64 | Type::String)))
    }

    /// (And whether `s` is a place reached through a read-only view, whose
    /// bindings take the read-only type: VB49's `ro_pat`, as `match`'s,
    /// LTSfu's LD302.)
    #[track_caller]
    fn scrutinee(&mut self, s: &hir::Expr, span: Span) -> (Option<View>, bool, bool) {
        let bind_view = if self.movable(s) { None } else { Some(if matches!(self.place_access(s), Access::Write) { View::Mut } else { View::Const }) };
        let sty = &s.ty;
        let matchable = matchable_type(sty);
        if !matchable {
            let msg = format!("can't match on a value of type {} ({MATCHABLE})", self.show(sty));
            let d = Diag::error(span, msg);
            let d = match sty {
                Type::Ptr(t, _) if t.enum_id().is_some() => d.note(None, "dereference the pointer: `match *p { ... }`"),
                _ => d,
            };
            self.diags.push(d);
        }
        (bind_view, matchable, super::ro_through_vs(s, &self.g.defs()))
    }

    /// Check a pattern of `if let`, `while let` or let-else (`what`) in the
    /// current scope: it must be able to fail.
    #[track_caller]
    fn refutable_pattern(&mut self, p: &ast::Pattern, sty: &Type, matchable: bool, bind_view: Option<View>, ro: bool, what: &str) -> hir::Pat {
        let before = self.diags.list.len();
        self.bind_view = bind_view;
        self.ro_pat = ro;
        let pat = self.pattern(p, sty, matchable, false);
        self.ro_pat = false;
        self.bind_view = None;
        // (Since milestone Q, at any depth: `(a, b)` matches every pair.)
        let total = matches!(p.kind, ast::PatKind::Wild | ast::PatKind::Bind(_))
            || (matchable && !sty.is_flexible() && self.diags.list.len() == before && self.covers_all(&pat, sty));
        if total {
            let help = if what == "let-else" { "write a plain `let`" } else { "use `let` to bind the value, or a `match`" };
            self.diags.push(
                Diag::error(p.span, format!("this pattern matches every value, so `{what}` has nothing to test"))
                    .note(None, "a pattern can fail only where it tests something: a variant (`Some(x)`, `None`, `Ok(v)`, `Err(e)`, `E.V(...)`), a literal or a range not covering its type, at any depth; names, `_`, a range of all of a type's values (`0..=255` of a u8), and tuples and structs of them match every value")
                    .help(help),
            );
        }
        pat
    }

    /// `if let PATTERN = x { then } else els`: `match x { PATTERN => then,
    /// _ => els }`, typed as an `if`.
    pub(super) fn if_let(&mut self, pat: &ast::Pattern, x: &ast::Expr, then: &ast::Block, els: Option<&ast::Expr>, expected: Option<&Type>, span: Span) -> hir::Expr {
        let mk = |kind, ty| hir::Expr { kind, ty, span };
        let s = self.expr(x, None);
        let (bind_view, matchable, ro) = self.scrutinee(&s, x.span);
        // `if let Some(v) = o { None } else { Some(1) }`: the else branch
        // gives the type.
        let then_rank = if then.stmts.is_empty() { then.tail.as_deref().map_or(0, context_rank) } else { 0 };
        let early_else = match els {
            Some(e) if expected.is_none() && context_rank(e) < then_rank => Some(self.expr(e, None)),
            _ => None,
        };
        self.scopes.push(HashMap::new());
        let mark = crate::ide::mark();
        let p = self.refutable_pattern(pat, &s.ty, matchable, bind_view, ro, "if let");
        let want = match &early_else {
            Some(e) if !e.ty.is_flexible() => Some(e.ty.clone()),
            _ => expected.cloned(),
        };
        let mut t = self.block(then, want.as_ref());
        crate::ide::rescope(mark, pat.span.to(then.span), "if let");
        self.scopes.pop();
        if let Some(w) = expected
            && lendable(&t.ty, w)
        {
            t = self.lend_block(t, w, &Dest::Other);
        }
        let then_x = |t: hir::Block| {
            let ty = t.ty.clone();
            hir::Expr { kind: H::Block(t), ty, span: then.span }
        };
        let arms = |t: hir::Expr, e: hir::Expr| vec![hir::Arm { pats: vec![p.clone()], guard: None, body: t, drops: Vec::new(), rest: hir::Plan::None }, hir::Arm { pats: vec![hir::Pat::Wild], guard: None, body: e, drops: Vec::new(), rest: hir::Plan::None }];
        let Some(els) = els else {
            if !matches!(t.ty, Type::Unit | Type::Never | Type::Error) {
                let at = then.tail.as_ref().map_or(then.span, |t| t.span);
                let msg = format!("`if let` without `else` can't produce a value (found {})", self.show(&t.ty));
                self.error(at, msg);
            }
            let unit = hir::Expr { kind: H::Block(hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() }), ty: Type::Unit, span };
            let ty = if matches!(t.ty, Type::Never | Type::Unit) { Type::Unit } else { Type::Error };
            return mk(H::Match(Box::new(s), arms(then_x(t), unit)), ty);
        };
        let mut e = match early_else {
            Some(e) => e,
            None => {
                let w = if t.ty.is_flexible() { expected.cloned() } else { Some(t.ty.clone()) };
                self.expr(els, w.as_ref())
            }
        };
        if lendable(&e.ty, &t.ty) {
            let w = t.ty.clone();
            e = self.lend(e, &w, &Dest::Other);
        } else if lendable(&t.ty, &e.ty) {
            let w = e.ty.clone();
            t = self.lend_block(t, &w, &Dest::Other);
        }
        let ty = if t.ty == Type::Never {
            e.ty.clone()
        } else if e.ty == Type::Never {
            t.ty.clone()
        } else if let Some(j) = join(&e.ty, &t.ty) {
            j
        } else if self.compatible(&e.ty, &t.ty) {
            if t.ty == Type::Error { e.ty.clone() } else { t.ty.clone() }
        } else {
            let msg = format!("`if let` and `else` have different types: {} and {}", self.show(&t.ty), self.show(&e.ty));
            self.error(els.span, msg);
            Type::Error
        };
        mk(H::Match(Box::new(s), arms(then_x(t), e)), ty)
    }

    /// `['label:] while let PATTERN = x { body }`: `loop { match x {
    /// PATTERN => body, _ => break } }`. The value is matched again on each
    /// pass, inside the loop.
    pub(super) fn while_let(&mut self, label: &Option<ast::Ident>, pat: &ast::Pattern, x: &ast::Expr, body: &ast::Block, span: Span) -> hir::Expr {
        self.push_loop(label, "while", None);
        let s = self.expr(x, None);
        let (bind_view, matchable, ro) = self.scrutinee(&s, x.span);
        self.scopes.push(HashMap::new());
        let mark = crate::ide::mark();
        let p = self.refutable_pattern(pat, &s.ty, matchable, bind_view, ro, "while let");
        let b = self.unit_block(body);
        crate::ide::rescope(mark, pat.span.to(body.span), "while let");
        self.scopes.pop();
        self.loops.pop();
        let bty = b.ty.clone();
        let arms = vec![
            hir::Arm { pats: vec![p], guard: None, body: hir::Expr { kind: H::Block(b), ty: bty, span: body.span }, drops: Vec::new(), rest: hir::Plan::None },
            hir::Arm { pats: vec![hir::Pat::Wild], guard: None, body: hir::Expr { kind: H::Break(0, None, 0), ty: Type::Never, span }, drops: Vec::new(), rest: hir::Plan::None },
        ];
        let m = hir::Expr { kind: H::Match(Box::new(s), arms), ty: Type::Unit, span };
        let blk = hir::Block { stmts: Vec::new(), tail: Some(Box::new(m)), ty: Type::Unit, end: Default::default(), drops: Vec::new() };
        hir::Expr { kind: H::Loop(blk), ty: Type::Unit, span }
    }

    /// `let PATTERN = init else { els };` (with `var`, its names are
    /// variables), or since milestone Q without `else` when the pattern
    /// matches every value (`let (a, b) = pair;`). Each name is bound by a
    /// `let` of its own, whose value is a `match` taking it out of the value
    /// (the first one runs `els` when the value doesn't match); the
    /// statements after the first are left in `pending_stmts`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn let_else(&mut self, pat: &ast::Pattern, mutable: bool, te: Option<&ast::TypeExpr>, init: &ast::Expr, els: Option<&ast::Block>, span: Span) -> (hir::Stmt, bool) {
        let what = if els.is_some() { "let-else" } else { "let" };
        let s = match te {
            Some(te) => {
                let ty = self.resolve_type(te);
                self.expr_into(init, &ty, &Dest::Other)
            }
            None => self.expr(init, None),
        };
        let (bind_view, matchable, ro) = self.scrutinee(&s, init.span);
        // The `else` block can't see the names, and mustn't finish.
        let els_x = match els {
            Some(els) => {
                let eb = self.block(els, None);
                if !matches!(eb.ty, Type::Never | Type::Error) {
                    let end = Span { lo: els.span.hi.saturating_sub(1), hi: els.span.hi };
                    self.diags.push(
                        Diag::error(end, "the `else` block of a let-else must not finish: the names after it would have no value")
                            .note(None, "end it with `return`, `break`, `continue` or `panic(...)`"),
                    );
                }
                let ety = if eb.ty == Type::Error { Type::Error } else { Type::Never };
                Some(hir::Expr { kind: H::Block(eb), ty: ety, span: els.span })
            }
            None => None,
        };
        let diverges = s.ty == Type::Never;
        // The names, in the order the pattern binds them.
        let names: Vec<ast::Ident> = pat.names();
        // A name bound twice (each name gets a `let` of its own below, so
        // the second would hide the first): `match`'s error.
        for (k, n) in names.iter().enumerate() {
            if names[..k].iter().any(|m| m.name == n.name) {
                self.error(n.span, format!("`{}` is bound twice in this pattern", n.name));
                // The names still exist after it (no second message).
                for (j, m) in names.iter().enumerate() {
                    if !names[..j].iter().any(|x| x.name == m.name) {
                        self.declare(&m.name, Type::Error, mutable, m.span);
                    }
                }
                return (hir::Stmt::Expr(err_expr(span)), false);
            }
        }
        // The `_` arm: the `else` block (a let without one has none).
        let other_arm = |e: Option<hir::Expr>| e.map(|e| hir::Arm { pats: vec![hir::Pat::Wild], guard: None, body: e, drops: Vec::new(), rest: hir::Plan::None });
        // No names: `match init { PATTERN => {}, _ => els }`.
        if names.is_empty() {
            self.scopes.push(HashMap::new());
            let p = self.let_pattern(pat, &s.ty, matchable, bind_view, ro, what);
            self.scopes.pop();
            let unit = hir::Expr { kind: H::Block(hir::Block { stmts: Vec::new(), tail: None, ty: Type::Unit, end: Default::default(), drops: Vec::new() }), ty: Type::Unit, span };
            let mut arms = vec![hir::Arm { pats: vec![p], guard: None, body: unit, drops: Vec::new(), rest: hir::Plan::None }];
            arms.extend(other_arm(els_x));
            return (hir::Stmt::Expr(hir::Expr { kind: H::Match(Box::new(s), arms), ty: Type::Unit, span }), diverges);
        }
        // Several names: the value is matched once per name, so it must be
        // a place that reading again gives again (a local, or fields and
        // constant indexes of one), or it is kept in a hidden local first.
        let (first, scrut): (Option<hir::Stmt>, hir::Expr) = if names.len() == 1 || pure_place(&s) {
            (None, s)
        } else if !self.movable(&s) {
            self.diags.push(
                Diag::error(init.span, format!("a {what} with several names matches its value once per name, and this place can't be read again unchanged (it isn't a variable, or it has an index that runs code)"))
                    .help("put the value in a variable first, `let v = ...;`, or bind fewer names"),
            );
            return (hir::Stmt::Expr(err_expr(span)), false);
        } else {
            let ty = s.ty.clone();
            let id = self.declare_hidden(if els.is_some() { "let-else$" } else { "let$" }, ty.clone(), false, init.span);
            let sp = s.span;
            (Some(hir::Stmt::Let(id, s)), hir::Expr { kind: H::Local(id), ty, span: sp })
        };
        let mut stmts: Vec<hir::Stmt> = first.into_iter().collect();
        let mut els_x = Some(els_x);
        for (k, name) in names.iter().enumerate() {
            // The pattern with only this name bound (the others `_`).
            let only = only_name(pat, name);
            self.scopes.push(HashMap::new());
            let before = self.diags.list.len();
            let inner_mark = crate::ide::mark();
            // Report a bad pattern once (for the first name).
            let p = self.let_pattern(&only, &scrut.ty, matchable, bind_view, ro, if k == 0 { what } else { "" });
            if k > 0 {
                self.diags.list.truncate(before);
            }
            let inner = self.lookup(&name.name);
            self.scopes.pop();
            crate::ide::forget(inner_mark);
            let ty = inner.map_or(Type::Error, |id| self.locals[id].ty.clone());
            let value = match inner {
                Some(id) => hir::Expr { kind: H::Local(id), ty: ty.clone(), span: name.span },
                None => err_expr(name.span),
            };
            // Matched already (by the first `let`): the other arm is never
            // taken.
            let other = match els_x.take() {
                Some(e) => e,
                None if els.is_some() => {
                    let msg = hir::Expr { kind: H::Str(b"let-else: the value changed".to_vec()), ty: Type::Str, span };
                    Some(hir::Expr { kind: H::Panic(Box::new(msg)), ty: Type::Never, span })
                }
                None => None,
            };
            let mut arms = vec![hir::Arm { pats: vec![p], guard: None, body: value, drops: Vec::new(), rest: hir::Plan::None }];
            arms.extend(other_arm(other));
            let m = hir::Expr { kind: H::Match(Box::new(scrut.clone()), arms), ty: ty.clone(), span };
            let outer_mark = crate::ide::mark();
            let id = self.declare(&name.name, ty, mutable, name.span);
            crate::ide::rekind(outer_mark, match (els.is_some(), mutable) {
                (true, true) => "var-else",
                (true, false) => "let-else",
                (false, true) => "var",
                (false, false) => "let",
            });
            stmts.push(hir::Stmt::Let(id, m));
        }
        let first = stmts.remove(0);
        self.pending_stmts.extend(stmts);
        (first, diverges)
    }

    /// The pattern of a let-else (`what` "let-else"), which must be able to
    /// fail, or of a `let` without `else` ("let"), which must match every
    /// value; "" checks neither (the same pattern was checked already).
    fn let_pattern(&mut self, p: &ast::Pattern, sty: &Type, matchable: bool, bind_view: Option<View>, ro: bool, what: &str) -> hir::Pat {
        match what {
            "let-else" => self.refutable_pattern(p, sty, matchable, bind_view, ro, what),
            _ => {
                self.bind_view = bind_view;
                self.ro_pat = ro;
                let pat = self.pattern(p, sty, matchable, false);
                self.ro_pat = false;
                self.bind_view = None;
                if what == "let" && matchable && !sty.is_flexible() {
                    self.irrefutable_let(&pat, sty, p.span);
                }
                pat
            }
        }
    }

    /// `x?`: the value in `Some` or `Ok`; on `None` or `Err(e)` the
    /// function returns it at once (its deferred statements run).
    pub(super) fn try_expr(&mut self, x: &ast::Expr, expected: Option<&Type>, span: Span) -> hir::Expr {
        // A closure whose result type is being worked out (milestone J,
        // plan §30.4.5): the operand says an `Option` or a `Result` with
        // its error (`?` converts nothing then); the value is its payload.
        if self.ret_infer().is_some() {
            let s = self.expr(x, None);
            let mut p = std::mem::replace(self.ret_infer().unwrap(), super::closures::Partial::Unknown);
            self.combine_try(&mut p, &s.ty);
            *self.ret_infer().unwrap() = p;
            let t = match self.builtin_of(&s.ty) {
                Some((_, sid)) => {
                    let good = usize::from(self.builtin_of(&s.ty).unwrap().0 == Builtin::Option);
                    self.g.enums[sid].variants[good].fields[0].clone()
                }
                None => Type::Error,
            };
            return hir::Expr { kind: H::Block(hir::Block::new(Vec::new(), None, Type::Unit)), ty: t, span };
        }
        let ret = self.ret.clone();
        let fb = self.builtin_of(&ret);
        // The value's expected type, from the expression's.
        let hint = match (fb, expected) {
            (Some((b, rid)), Some(t)) if !t.is_flexible() && !t.contains_error() => {
                let args = match b {
                    Builtin::Option => vec![t.clone()],
                    Builtin::Result => vec![t.clone(), self.g.enums[rid].variants[1].fields[0].clone()],
                };
                let defs = self.g.defs();
                let mixed = args.iter().any(|a| crate::types::owns(a, &defs)) && args.iter().any(|a| crate::types::view_like(a, &defs));
                (!mixed && t != &Type::Unit).then(|| Type::Tagged(self.g.enums.intern(b, args, &self.g.structs, &self.g.params)))
            }
            _ => None,
        };
        let s = self.expr(x, hint.as_ref());
        if s.ty.is_flexible() {
            return s;
        }
        if self.in_defer {
            self.error(span, "`?` can't be used in a deferred statement: it may return from the function");
        }
        self.no_jump_from_guard(None, "?", span);
        let what = match &self.fn_name {
            Some(f) => format!("`{f}`"),
            None => self.handler.clone().unwrap_or_else(|| "this code".to_string()),
        };
        let Some((sb, sid)) = self.builtin_of(&s.ty) else {
            let msg = format!("`?` takes an `Option` or a `Result`, not {}", self.show(&s.ty));
            self.diags.push(Diag::error(span, msg));
            return err_expr(span);
        };
        let Some((rb, rid)) = fb else {
            let d = Diag::error(span, format!("`?` returns early from {what}, which doesn't return an `Option` or a `Result` (it returns {})", self.show(&ret)))
                .note(None, format!("`?` on {} returns `{}` from the function when it has no value", self.show(&s.ty), if sb == Builtin::Option { "None" } else { "Err(e)" }));
            let d = match sb {
                Builtin::Option => d.help("use `match`, `if let`, a let-else, or `.unwrap()` here; or make the function return an `Option`"),
                Builtin::Result => d.help("use `match`, `if let`, a let-else, or `.unwrap()` here; or make the function return a `Result`"),
            };
            self.diags.push(d);
            return err_expr(span);
        };
        if sb != rb {
            let msg = format!("`?` on {} needs a function returning {}, but {what} returns {}", self.show(&s.ty), if sb == Builtin::Option { "an `Option`" } else { "a `Result`" }, self.show(&ret));
            let help = match sb {
                Builtin::Option => "turn the `None` into an error: `let Some(v) = x else { return Err(...); };`",
                Builtin::Result => "turn the error into `None`: `let Ok(v) = x else { return None; };`",
            };
            self.diags.push(Diag::error(span, msg).note(None, "Kl doesn't convert between `Option` and `Result`").help(help));
            return err_expr(span);
        }
        // A `Result`'s error goes back unchanged when it is the same type;
        // else (milestone I, plan §28.6, ID20) converted with `From`.
        let mut convert: Option<usize> = None;
        if sb == Builtin::Result {
            let se = self.g.enums[sid].variants[1].fields[0].clone();
            let re = self.g.enums[rid].variants[1].fields[0].clone();
            if se != re && !se.contains_error() && !re.contains_error() {
                let os = self.g.os_module().is_some();
                let from = self.g.traits.lang.from.filter(|&f| crate::gtraits::satisfies_inst(&re, &crate::types::TraitInst { trait_: f, args: vec![se.clone()], bindings: Vec::new() }, &self.g.defs(), os).is_ok());
                match from {
                    Some(f) => {
                        convert = Some(self.g.traits.defs[f.0].methods[0].func);
                        // The editor's `?` names the `from` it calls (the
                        // tools review's T5).
                        let q = Span { lo: span.hi.saturating_sub(1), hi: span.hi };
                        crate::ide::use_(q, crate::ide::Def::Func(self.resolved_fn_args(f, 0, &re, std::slice::from_ref(&se))));
                    }
                    None => {
                        let msg = format!("`?` can't return this error: it is {}, but {what} returns {}, whose error is {}", self.show(&se), self.show(&ret), self.show(&re));
                        // The `From` help only where the program could
                        // write that `impl` (the orphan rule: one of the
                        // two is a struct or enum of the program's), and
                        // not into a view (IB11).
                        let header = format!("From<{}> for {}", self.show(&se), self.show(&re));
                        // (The verification's MINOR 2: only an `impl` Kl
                        // accepts; with a type parameter, the bound.)
                        let d = self.g.defs();
                        let generic = crate::types::has_param(&se, &d) || crate::types::has_param(&re, &d);
                        let conv = if self.g.traits.lang.from.is_none() || crate::types::view_like(&re, &d) {
                            String::new()
                        } else if generic {
                            format!(", or require it: `where {}: From<{}>`", self.show(&re), self.show(&se))
                        } else if self.from_writable(&se, &re) {
                            format!(", or implement `{header}`")
                        } else {
                            String::new()
                        };
                        let note = if self.g.traits.lang.from.is_none() {
                            "`?` returns the error as it is: Kl doesn't convert one error type to another".to_string()
                        } else {
                            format!("`?` converts an error only with `From`, and there is no `{header}`")
                        };
                        self.diags.push(Diag::error(span, msg).note(None, note).help(format!("match the error and return an `Err` of {}: `let v = match x {{ Ok(v) => v, Err(e) => return Err(...) }};`{conv}", self.show(&re))));
                        return err_expr(span);
                    }
                }
            }
        }
        let (bind_view, _, _) = self.scrutinee(&s, x.span);
        if bind_view.is_some() && crate::types::owns(&s.ty, &self.g.defs()) {
            self.diags.push(
                Diag::error(span, format!("`?` takes the value out of {}, which owns memory and is reached through a view, an index or a global", self.show(&s.ty)))
                    .help("take it out first: `take(&...)?` moves it out and leaves `None` (or `Ok` of an empty value) behind"),
            );
            return err_expr(span);
        }
        let (good, bad) = match sb {
            Builtin::Option => (1, 0),
            Builtin::Result => (0, 1),
        };
        let t = self.g.enums[sid].variants[good].fields[0].clone();
        let v = self.declare_hidden("value$", t.clone(), false, span);
        let value = hir::Expr { kind: H::Local(v), ty: t.clone(), span };
        let (bad_pat, back) = match sb {
            Builtin::Option => (hir::Pat::Variant(bad, Vec::new()), Vec::new()),
            Builtin::Result => {
                let et = self.g.enums[sid].variants[1].fields[0].clone();
                let e = self.declare_hidden("error$", et.clone(), false, span);
                let ev = hir::Expr { kind: H::Local(e), ty: et.clone(), span };
                // `F.from(e)` (milestone I).
                let back = match convert {
                    Some(fid) => {
                        let re = self.g.enums[rid].variants[1].fields[0].clone();
                        let targs = vec![re.clone(), et];
                        // (As `F.from(e)` checks them: fix OP, plan §34.)
                        if !self.implicit_call_ok(fid, &targs, "?", span) {
                            return err_expr(span);
                        }
                        self.call_edges(fid, &targs, span);
                        if let Some(f) = self.g.traits.lang.from {
                            self.trait_edges(f, Some(0), &re, span);
                        }
                        hir::Expr { kind: H::Call(fid, targs, vec![ev], self.take_call()), ty: re, span }
                    }
                    None => ev,
                };
                (hir::Pat::Variant(bad, vec![hir::Pat::Bind(e, hir::BindMode::Value)]), vec![back])
            }
        };
        let back = hir::Expr { kind: H::Variant(rid, bad, back), ty: ret, span };
        let early = hir::Expr { kind: H::Return(Some(Box::new(back)), 0), ty: Type::Never, span };
        let arms = vec![hir::Arm { pats: vec![hir::Pat::Variant(good, vec![hir::Pat::Bind(v, hir::BindMode::Value)])], guard: None, body: value, drops: Vec::new(), rest: hir::Plan::None }, hir::Arm { pats: vec![bad_pat], guard: None, body: early, drops: Vec::new(), rest: hir::Plan::None }];
        hir::Expr { kind: H::Match(Box::new(s), arms), ty: t, span }
    }

    /// `r.name(args)`, `r` an `Option` or `Result` (or a pointer to one):
    /// its built-in methods. `is_some`, `is_none`, `is_ok` and `is_err` take
    /// `self` (they read the tag); `unwrap`, `expect`, `unwrap_or` and
    /// `unwrap_err` take `self: Self` (the value moves out).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn builtin_method(&mut self, r: hir::Expr, rspan: Span, lit: bool, name: &ast::Ident, args: &[ast::Expr], expected: Option<&Type>, span: Span) -> hir::Expr {
        let (b, eid) = self.builtin_receiver(&r.ty).expect("an Option or a Result");
        let tname = self.show(&Type::Tagged(eid));
        let m = name.name.as_str();
        let methods: &[&str] = match b {
            Builtin::Option => &["is_some", "is_none", "unwrap", "expect", "unwrap_or"],
            Builtin::Result => &["is_ok", "is_err", "unwrap", "unwrap_err", "expect", "unwrap_or"],
        };
        let check_all = |c: &mut Self| {
            for a in args {
                c.expr(a, None);
            }
        };
        // Milestone J's combinators (plan §30.6.3), after every trait's
        // method (check.rs tried those).
        if !methods.contains(&m) && super::combinators::is_combinator(b, m) {
            let Some(recv) = self.builtin_value(r, rspan, name, &tname, b, eid) else {
                check_all(self);
                return err_expr(span);
            };
            return self.combinator(b, eid, recv, lit, name, args, expected, span);
        }
        if !methods.contains(&m) {
            let all: Vec<&str> = match b {
                Builtin::Option => methods.iter().chain(super::combinators::OPTION_J.iter()).copied().collect(),
                Builtin::Result => methods.iter().chain(super::combinators::RESULT_J.iter()).copied().collect(),
            };
            let d = Diag::error(name.span, format!("`{tname}` has no method `{m}`")).note(None, format!("its methods are: {}", all.join(", ")));
            self.diags.push(d);
            check_all(self);
            return err_expr(span);
        }
        crate::ide::use_(name.span, crate::ide::Def::Builtin(methods.iter().find(|x| **x == m).unwrap()));
        let want_args = usize::from(matches!(m, "expect" | "unwrap_or"));
        if args.len() != want_args {
            let what = match m {
                "expect" => "one argument, the message",
                "unwrap_or" => "one argument, the default value",
                _ => "no arguments",
            };
            self.diags.push(Diag::error(span, format!("`{m}` takes {what}, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" })));
            check_all(self);
            return err_expr(span);
        }
        // The receiver's value: through a pointer, what it points to.
        let recv = match &r.ty {
            Type::Ptr(_, View::Raw) if !self.raw_needs_unsafe(rspan, "call a method through a raw pointer") => return err_expr(span),
            Type::Ptr(t, _) => {
                let t = (**t).clone();
                hir::Expr { kind: H::Deref(Box::new(r)), ty: t, span: rspan }
            }
            _ => r,
        };
        let mk_bool = |v| hir::Expr { kind: H::Bool(v), ty: Type::Bool, span };
        let pat = |vi: usize, n: usize| hir::Pat::Variant(vi, vec![hir::Pat::Wild; n]);
        let nfields = |c: &Self, vi: usize| c.g.enums[eid].variants[vi].fields.len();
        // `is_*`: `match r { V(_) => true, _ => false }`.
        let tested = match m {
            "is_some" => Some(1),
            "is_none" => Some(0),
            "is_ok" => Some(0),
            "is_err" => Some(1),
            _ => None,
        };
        if let Some(vi) = tested {
            let arms = vec![
                hir::Arm { pats: vec![pat(vi, nfields(self, vi))], guard: None, body: mk_bool(true), drops: Vec::new(), rest: hir::Plan::None },
                hir::Arm { pats: vec![hir::Pat::Wild], guard: None, body: mk_bool(false), drops: Vec::new(), rest: hir::Plan::None },
            ];
            return hir::Expr { kind: H::Match(Box::new(recv), arms), ty: Type::Bool, span };
        }
        // The rest take the value: `match r { V(v) => v, _ => ... }`.
        let good = match (b, m) {
            (Builtin::Option, _) => 1,
            (Builtin::Result, "unwrap_err") => 1,
            (Builtin::Result, _) => 0,
        };
        let t = self.g.enums[eid].variants[good].fields[0].clone();
        if !self.movable(&recv) && crate::types::owns(&t, &self.g.defs()) {
            let place = if matches!(recv.kind, H::Deref(_)) { "reached through a view" } else { "reached through a view, an index or a global" };
            self.diags.push(
                Diag::error(name.span, format!("`{m}` takes the value out of {tname}, which owns memory and is {place}"))
                    .note(None, format!("`{m}` takes its receiver by value (`self: Self`), so it moves what the `{}` holds", if b == Builtin::Option { "Option" } else { "Result" }))
                    .help(format!("take it out first, `take(&...).{m}(...)`, which leaves `None` behind; or `match` it to look at the value")),
            );
            check_all(self);
            return err_expr(span);
        }
        // A `Result`'s other value is printed in the panic (milestone P),
        // when binding it moves nothing that can't move.
        let other = 1 - good;
        let other_ty = self.g.enums[eid].variants[other].fields.first().cloned();
        let print_other = b == Builtin::Result
            && m != "unwrap_or"
            && other_ty.as_ref().is_some_and(|ot| self.movable(&recv) || !crate::types::owns(ot, &self.g.defs()));
        // It prints the error (milestone P): a type parameter there needs
        // `Debug` (milestone U).
        if print_other
            && let Some(ot) = &other_ty
            && let Err(w @ super::ops::Why::Bound(..)) = super::ops::printable_inside(ot, &self.g.defs())
        {
            let what = format!("`{m}` of {}, which prints the {} it holds when it panics,", crate::names::a_type(&format!("`{tname}`")), if good == 0 { "error" } else { "value" });
            self.require(&w, &what, name.span);
            check_all(self);
            return err_expr(span);
        }
        let mut other_pat = hir::Pat::Wild;
        let otherwise = match m {
            "unwrap_or" => self.expr_into(&args[0], &t, &Dest::Arg { func: Some(format!("{tname}.unwrap_or")), param: Some("default".into()), callee: None }),
            _ if print_other => {
                let msg = match m {
                    "expect" => self.expr_into(&args[0], &Type::Str, &Dest::Other),
                    "unwrap" => hir::Expr { kind: H::Str(b"called `unwrap` on an `Err` value".to_vec()), ty: Type::Str, span: name.span },
                    _ => hir::Expr { kind: H::Str(b"called `unwrap_err` on an `Ok` value".to_vec()), ty: Type::Str, span: name.span },
                };
                let ot = other_ty.clone().unwrap();
                let id = self.declare_hidden("failed$", ot.clone(), false, span);
                other_pat = hir::Pat::Variant(other, vec![hir::Pat::Bind(id, hir::BindMode::Value)]);
                let sep = hir::Expr { kind: H::Str(b": ".to_vec()), ty: Type::Str, span: name.span };
                let val = hir::Expr { kind: H::Local(id), ty: ot, span: name.span };
                hir::Expr { kind: H::Print(vec![msg, sep, val], hir::PrintTo::Panic(0b100)), ty: Type::Never, span: name.span }
            }
            _ => {
                let msg = match m {
                    "expect" => self.expr_into(&args[0], &Type::Str, &Dest::Other),
                    _ => {
                        let text = match (b, m) {
                            (Builtin::Option, _) => "called `unwrap` on `None`",
                            (Builtin::Result, "unwrap") => "called `unwrap` on an `Err` value",
                            _ => "called `unwrap_err` on an `Ok` value",
                        };
                        hir::Expr { kind: H::Str(text.as_bytes().to_vec()), ty: Type::Str, span: name.span }
                    }
                };
                hir::Expr { kind: H::Panic(Box::new(msg)), ty: Type::Never, span: name.span }
            }
        };
        let v = self.declare_hidden("value$", t.clone(), false, span);
        let value = hir::Expr { kind: H::Local(v), ty: t.clone(), span };
        let arms = vec![
            hir::Arm { pats: vec![hir::Pat::Variant(good, vec![hir::Pat::Bind(v, hir::BindMode::Value)])], guard: None, body: value, drops: Vec::new(), rest: hir::Plan::None },
            hir::Arm { pats: vec![other_pat], guard: None, body: otherwise, drops: Vec::new(), rest: hir::Plan::None },
        ];
        hir::Expr { kind: H::Match(Box::new(recv), arms), ty: t, span }
    }

    /// A combinator's receiver (milestone J, plan §30.6.3): its value,
    /// through a pointer what it points to, which the method takes (moves);
    /// None after an error (reported) for one that owns memory and can't
    /// move from where it is.
    #[allow(clippy::too_many_arguments)]
    fn builtin_value(&mut self, r: hir::Expr, rspan: Span, name: &ast::Ident, tname: &str, b: Builtin, eid: EnumId) -> Option<hir::Expr> {
        let m = name.name.as_str();
        let recv = match &r.ty {
            Type::Ptr(_, View::Raw) if !self.raw_needs_unsafe(rspan, "call a method through a raw pointer") => return None,
            Type::Ptr(t, _) => {
                let t = (**t).clone();
                hir::Expr { kind: H::Deref(Box::new(r)), ty: t, span: rspan }
            }
            _ => r,
        };
        if !self.movable(&recv) && crate::types::owns(&Type::Tagged(eid), &self.g.defs()) {
            let place = if matches!(recv.kind, H::Deref(_)) { "reached through a view" } else { "reached through a view, an index or a global" };
            self.diags.push(
                Diag::error(name.span, format!("`{m}` takes {tname}, which owns memory and is {place}"))
                    .note(None, format!("`{m}` takes its receiver by value (`self: Self`), so it moves the `{}`", if b == Builtin::Option { "Option" } else { "Result" }))
                    .help(format!("take it out first, `take(&...).{m}(...)`, which leaves `None` behind; or `match` it to look at the value")),
            );
            return None;
        }
        Some(recv)
    }

    /// `r.name` without a call, `r` an `Option` or `Result`: its methods
    /// must be called, and it has no fields.
    pub(super) fn builtin_field(&mut self, r: &hir::Expr, field: &ast::Ident, span: Span) -> hir::Expr {
        let (b, eid) = self.builtin_receiver(&r.ty).expect("an Option or a Result");
        let tname = self.show(&Type::Tagged(eid));
        let methods: &[&str] = match b {
            Builtin::Option => &["is_some", "is_none", "unwrap", "expect", "unwrap_or"],
            Builtin::Result => &["is_ok", "is_err", "unwrap", "unwrap_err", "expect", "unwrap_or"],
        };
        let d = if methods.contains(&field.name.as_str()) {
            Diag::error(field.span, format!("`{}` is a method of `{tname}`, so it must be called: `.{}(...)`", field.name, field.name))
                .note(None, "the built-in methods of `Option` and `Result` aren't function values")
        } else {
            Diag::error(field.span, format!("`{tname}` has no field `{}`", field.name)).note(None, "match it to get at its value: `match x { Some(v) => ..., None => ... }`")
        };
        self.diags.push(d);
        err_expr(span)
    }

    /// `wait change REG [from OLD] within T ms` without `else`: `Some(new
    /// value)`, or `None` when the time is up. As `{ var timeout = false;
    /// let v = wait change ... else { timeout = true; ZERO }; if timeout {
    /// None } else { Some(v) } }`.
    pub(super) fn wait_option(&mut self, acc: hir::RegAccess, old: Option<hir::Expr>, t: hir::Expr, scale: u64, span: Span) -> hir::Expr {
        let ty = acc.ty.clone();
        let opt = self.g.generic(Builtin::Option, vec![ty.clone()], span, self.diags);
        let Type::Tagged(oid) = opt else { return err_expr(span) };
        let to = self.declare_hidden("timeout$", Type::Bool, true, span);
        let v = self.declare_hidden("wait$", ty.clone(), false, span);
        let local = |id: LocalId, ty: Type| hir::Expr { kind: H::Local(id), ty, span };
        let bool_x = |b: bool| hir::Expr { kind: H::Bool(b), ty: Type::Bool, span };
        // A value of the register's type for the `else` block (never used).
        let zero = match &ty {
            Type::Bool => bool_x(false),
            Type::Enum(id) => hir::Expr { kind: H::Variant(*id, 0, Vec::new()), ty: ty.clone(), span },
            _ => hir::Expr { kind: H::Int(0), ty: ty.clone(), span },
        };
        let els = hir::Block { stmts: vec![hir::Stmt::Assign(local(to, Type::Bool), bool_x(true), hir::Plan::None)], tail: Some(Box::new(zero)), ty: ty.clone(), end: Default::default(), drops: Vec::new() };
        let wait = hir::Expr { kind: H::RegWait(Box::new(hir::RegWait { acc, old, within: Some((t, scale, els)) })), ty: ty.clone(), span };
        let none = hir::Block { stmts: Vec::new(), tail: Some(Box::new(hir::Expr { kind: H::Variant(oid, 0, Vec::new()), ty: opt.clone(), span })), ty: opt.clone(), end: Default::default(), drops: Vec::new() };
        let some = hir::Expr { kind: H::Variant(oid, 1, vec![local(v, ty)]), ty: opt.clone(), span };
        let some = hir::Expr { kind: H::Block(hir::Block { stmts: Vec::new(), tail: Some(Box::new(some)), ty: opt.clone(), end: Default::default(), drops: Vec::new() }), ty: opt.clone(), span };
        let pick = hir::Expr { kind: H::If(Box::new(local(to, Type::Bool)), none, Some(Box::new(some))), ty: opt.clone(), span };
        let blk = hir::Block { stmts: vec![hir::Stmt::Let(to, bool_x(false)), hir::Stmt::Let(v, wait)], tail: Some(Box::new(pick)), ty: opt.clone(), end: Default::default(), drops: Vec::new() };
        let mut x = hir::Expr { kind: H::Block(blk), ty: opt, span };
        if operands_diverge(&x) {
            x.ty = Type::Never;
        }
        x
    }
}

/// The values of a variant pattern with only `name` bound (the others `_`).
/// The pattern with only the name `name` bound (the others `_`).
fn only_name(p: &ast::Pattern, name: &ast::Ident) -> ast::Pattern {
    use ast::PatKind as K;
    let sub = |ps: &Vec<ast::Pattern>| ps.iter().map(|q| only_name(q, name)).collect::<Vec<_>>();
    let kind = match &p.kind {
        K::Bind(id) if id.span != name.span => K::Wild,
        K::Variant { enum_name, variant, fields } => K::Variant { enum_name: enum_name.clone(), variant: variant.clone(), fields: fields.as_ref().map(sub) },
        K::Builtin { variant, fields } => K::Builtin { variant: variant.clone(), fields: fields.as_ref().map(sub) },
        K::Tuple(ps) => K::Tuple(sub(ps)),
        K::Or(ps) => K::Or(sub(ps)),
        K::Struct { name: n, fields, rest } => K::Struct { name: n.clone(), fields: fields.iter().map(|(f, q)| (f.clone(), only_name(q, name))).collect(), rest: *rest },
        k => k.clone(),
    };
    ast::Pattern { kind, span: p.span }
}

/// A place that reading again gives again, with nothing run in between: a
/// local or global, its fields, what a pointer in one points to, and
/// elements at constant or variable indexes.
pub(super) fn pure_place(e: &hir::Expr) -> bool {
    match &e.kind {
        H::Local(_) | H::Global(_) => true,
        H::Field(b, _) | H::Deref(b) => pure_place(b),
        H::Index(b, i) => pure_place(b) && matches!(i.kind, H::Int(_) | H::Local(_)),
        _ => false,
    }
}
