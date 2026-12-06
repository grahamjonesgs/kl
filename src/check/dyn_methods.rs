//! The growable vector's methods (milestone E, plan §35.4): built-in
//! methods of `[dyn]T`, Rust's `Vec` names, found after every trait's
//! method (§35.6, ED9), as J-b's `retain` is.
//!
//! - `v.push(x)` is `append(&v, x)` (ED11); `v.reserve(n)` is `append`'s
//!   growth call (`H::Reserve`, ED27). Neither needs a library.
//! - `pop`, `remove`, `swap_remove`, `truncate`, `clear`, `extend` and
//!   `extend_from_slice` call lib/slice.kl's helpers (`$slice`, its `//#
//!   collect` region) with `&v`; `insert` is `append` and then
//!   `$slice.rotate_in`.
//! - The index of `insert`, `remove` and `swap_remove` is checked here, at
//!   the call, after the receiver and the arguments (Rust's order and
//!   messages, its `#[track_caller]` location: the method's name).
//! - The receiver must be writable (a `var`, a field or element of one,
//!   what a `*[dyn]T` views); a temporary is refused (ED12).
//! - `[dyn]str` (ED13): `push`, `insert`, `truncate`, `clear` and
//!   `reserve` work (JD36: the helpers only swap and drop); the others
//!   give an element out by value, which a `str` can't be in klc's
//!   library, and are refused.

use super::*;

const I64: Type = Type::Int(IntTy::I64);

impl FnChecker<'_> {
    /// `b.name(args)` with `name` one of the vector's methods and `b` a
    /// `[dyn]T` (or a view of one): the call; else `b` back.
    pub(super) fn dyn_method(&mut self, b: hir::Expr, bspan: Span, name: &ast::Ident, args: &[ast::Expr], span: Span) -> Result<hir::Expr, hir::Expr> {
        let m = name.name.as_str();
        if !crate::jlib::DYN_METHODS.contains(&m) {
            return Err(b);
        }
        let x = auto_deref(b.clone());
        let Type::Dyn(elem) = &x.ty else { return Err(b) };
        let elem = (**elem).clone();
        let fid = match crate::jlib::dyn_fn(m) {
            Some(h) => match self.g.func_ids.get(&format!("{}.{h}", crate::modules::SLICE)) {
                Some(&f) => Some(f),
                None => return Err(b),
            },
            None => None,
        };
        let doc: &'static str = crate::jlib::DYN_METHODS.iter().find(|s| **s == m).unwrap();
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
        // How many arguments.
        let want = match m {
            "pop" | "clear" => 0,
            "insert" => 2,
            _ => 1,
        };
        if args.len() != want {
            let d = if m == "push" && args.len() > 1 {
                let v = self.g.text_of(bspan).unwrap_or_else(|| "v".into());
                Diag::error(span, "`push` adds one value").help(format!("`append(&{v}, a, b)` adds several"))
            } else {
                let what = match want {
                    0 => "no arguments".to_string(),
                    1 => "one argument".to_string(),
                    _ => "two arguments, the index and the value".to_string(),
                };
                Diag::error(span, format!("`{m}` takes {what}, but {} {} given", args.len(), if args.len() == 1 { "was" } else { "were" }))
            };
            self.diags.push(d);
            return fail(self);
        }
        // `[dyn]str`: only what moves elements by swaps and drops.
        if elem == Type::Str && matches!(m, "pop" | "remove" | "swap_remove" | "extend_from_slice" | "extend") {
            let v = self.g.text_of(bspan).unwrap_or_else(|| "v".into());
            let help = match m {
                "pop" => format!("read the last one first, then shorten it: `let s = {v}[{v}.len - 1]; {v}.truncate({v}.len - 1);`"),
                "extend_from_slice" => format!("`push` each: `for x in xs {{ {v}.push(x); }}`"),
                // (The built core review's NIT 1: `[dyn]str`'s own
                // `into_iter()` gives `str`s.)
                "extend" => format!("`push` each: `for x in it {{ {v}.push(x); }}`, or `collect` into a new `[dyn]str`"),
                _ => format!("read it first, then remove it in a `[dyn]` of another element type, or rebuild `{v}` with `push`"),
            };
            let what = match m {
                "extend_from_slice" => "can't copy elements into a `[dyn]str`",
                "extend" => "can't move elements into a `[dyn]str`",
                _ => "can't give out an element of a `[dyn]str`",
            };
            self.diags.push(
                Diag::error(name.span, format!("`{m}` {what}"))
                    .note(None, "klc's library moves elements as a type parameter, which a `str` can't be")
                    .help(help),
            );
            return fail(self);
        }
        // A `[dyn]` holding views (milestone LT-S, rule 8, LD56, LD66): what
        // gives an element out of klc's library, or takes elements in
        // through a template, waits for LT2.
        if crate::types::lts_elem(&elem, &self.g.defs()) && matches!(m, "pop" | "remove" | "swap_remove" | "extend_from_slice" | "extend") {
            let es = self.show(&elem).to_string();
            let v = self.g.text_of(bspan).unwrap_or_else(|| "v".into());
            // (An element that owns can't be copied out: read it through a
            // view, done with before the `truncate`; LTSf-5.)
            let owning = crate::types::owns(&elem, &self.g.defs());
            let help = match m {
                "pop" if owning => format!("use the last one through a view first (`let x = &{v}[{v}.len - 1];`), then shorten it: `{v}.truncate({v}.len - 1);`"),
                "pop" => format!("read the last one first, then shorten it: `let x = {v}[{v}.len - 1]; {v}.truncate({v}.len - 1);`"),
                "extend" | "extend_from_slice" if owning => format!("build each new element and `push` it into `{v}`"),
                "extend" => format!("`push` each element into `{v}` where it is made"),
                "extend_from_slice" => {
                    let a = args.first().and_then(|a| self.g.text_of(a.span)).unwrap_or_else(|| "xs".into());
                    format!("`push` each, by index: `for i in 0..{a}.len {{ {v}.push({a}[i]); }}`")
                }
                _ if owning => format!("use it through a view first (`&{v}[i]`), then rebuild `{v}` with `push`, or `truncate` it"),
                _ => format!("read it first (`{v}[i]`), then rebuild `{v}` with `push`, or `truncate` it"),
            };
            self.diags.push(
                Diag::error(name.span, format!("`{m}` can't move elements of a `[dyn]{es}`: they hold views"))
                    .note(None, "klc's library moves elements as a type parameter, which a value holding views can't be yet: klc couldn't follow their views through it")
                    .help(help),
            );
            return fail(self);
        }
        // The receiver: the `[dyn]` itself, writable (`retain`'s rule).
        let place = matches!(x.kind, H::Local(_) | H::Global(_) | H::Field(..) | H::Index(..) | H::Deref(_));
        let access = if place { self.place_access(&x) } else { Access::Temp };
        let shown = self.show(&x.ty).to_string();
        let dt = Type::Dyn(Box::new(elem.clone()));
        let pt = Type::Ptr(Box::new(dt.clone()), View::Mut);
        let recv = match access {
            Access::Write => hir::Expr { kind: H::AddrOf(Box::new(x.clone())), ty: pt.clone(), span: bspan },
            Access::Read(_) => {
                let what = self.g.text_of(bspan).unwrap_or_else(|| "it".into());
                let mut d = Diag::error(bspan, format!("`{m}` changes the `[dyn]`, and `{what}` is read-only ({shown})"));
                if let H::Local(id) = &x.kind
                    && !self.locals[*id].param
                {
                    d = d.help(format!("declare `{what}` with `var`"));
                }
                self.diags.push(d);
                return fail(self);
            }
            Access::Temp => {
                self.diags.push(Diag::error(bspan, format!("`{m}` changes the `[dyn]` it is called on, and this {shown} is a temporary value")).help("put it in a `var` first"));
                return fail(self);
            }
        };
        let ex = |kind, ty: Type, sp: Span| hir::Expr { kind, ty, span: sp };
        match m {
            "push" => {
                let v = self.expr_as(&args[0], &elem);
                if v.ty.contains_error() {
                    return Ok(err_expr(span));
                }
                return Ok(ex(H::Append(Box::new(recv), vec![v]), Type::Unit, span));
            }
            "reserve" => {
                let n = self.expr_into(&args[0], &I64, &Dest::Arg { func: Some(format!("{shown}.reserve")), param: Some("additional".into()), callee: None });
                if n.ty.contains_error() {
                    return Ok(err_expr(span));
                }
                return Ok(ex(H::Reserve(Box::new(recv), Box::new(n)), Type::Unit, span));
            }
            _ => {}
        }
        let fid = fid.expect("a helper");
        let gens = self.g.funcs[fid].generics.clone();
        let call = |c: &mut Self, targs: Vec<Type>, vals: Vec<hir::Expr>| -> hir::Expr {
            let sig = &c.g.funcs[fid];
            let ret = c.subst_all(&sig.ret.clone(), &gens, &targs);
            c.call_edges(fid, &targs, span);
            crate::ide::inst(name.span, &gens, &targs);
            hir::Expr { kind: H::Call(fid, targs, vals, c.take_call()), ty: ret, span }
        };
        // (`T = str` for `truncate` and `rotate_in`: JD36's exemption.)
        let str_ok = |c: &mut Self, targs: &[Type]| -> bool {
            let saved = std::mem::replace(&mut c.slice_str, (elem == Type::Str || crate::types::lts_elem(&elem, &c.g.defs())).then_some(gens[0]));
            let ok = c.targs_ok_at(fid, &gens, targs, span);
            c.slice_str = saved;
            ok
        };
        match m {
            "pop" => {
                let targs = vec![elem.clone()];
                if !self.targs_ok_at(fid, &gens, &targs, span) {
                    return Ok(err_expr(span));
                }
                Ok(call(self, targs, vec![recv]))
            }
            "truncate" | "clear" => {
                let n = if m == "clear" {
                    ex(H::Int(0), I64, span)
                } else {
                    let n = self.expr_into(&args[0], &I64, &Dest::Arg { func: Some(format!("{shown}.truncate")), param: Some("len".into()), callee: None });
                    if n.ty.contains_error() {
                        return Ok(err_expr(span));
                    }
                    n
                };
                let targs = vec![elem.clone()];
                if !str_ok(self, &targs) {
                    return Ok(err_expr(span));
                }
                Ok(call(self, targs, vec![recv, n]))
            }
            "extend" => {
                let it = self.expr(&args[0], None);
                if it.ty.contains_error() || it.ty.is_flexible() {
                    return Ok(err_expr(span));
                }
                // A `[dyn]T` or `box []T` itself: its `into_iter()`.
                if matches!(it.ty, Type::Dyn(_) | Type::Slice(_, View::Own)) {
                    let text = self.g.text_of(args[0].span).unwrap_or_else(|| "xs".into());
                    let at = Span { lo: args[0].span.hi, hi: args[0].span.hi };
                    let shown = self.show(&it.ty).to_string();
                    self.diags.push(
                        Diag::error(args[0].span, format!("`extend` takes an iterator, and this is {}", crate::names::a_code(&shown)))
                            .help(format!("give its elements with `{text}.into_iter()`, or clones of a slice's with `extend_from_slice`"))
                            .fix("add `.into_iter()`", vec![(at, ".into_iter()".to_string())]),
                    );
                    return Ok(err_expr(span));
                }
                let targs = vec![elem.clone(), it.ty.clone()];
                if !self.targs_ok_at(fid, &gens, &targs, span) || !self.check_bounds(fid, &targs, args[0].span) {
                    return Ok(err_expr(span));
                }
                Ok(call(self, targs, vec![recv, it]))
            }
            "extend_from_slice" => {
                let want = Type::Slice(Box::new(elem.clone()), View::Const);
                let xs = self.expr_into(&args[0], &want, &Dest::Arg { func: Some(format!("{shown}.extend_from_slice")), param: Some("other".into()), callee: None });
                if xs.ty.contains_error() {
                    return Ok(err_expr(span));
                }
                let targs = vec![elem.clone()];
                if !self.targs_ok_at(fid, &gens, &targs, span) {
                    return Ok(err_expr(span));
                }
                if crate::check::ops::satisfies(&elem, crate::types::TraitId::Clone, &self.g.defs(), self.g.os_module().is_some()).is_err() {
                    let es = self.show(&elem).to_string();
                    self.diags.push(
                        Diag::error(name.span, format!("`extend_from_slice` appends clones, and `{es}` isn't `Clone`"))
                            .help("move the elements in instead: `v.extend(w.into_iter())`"),
                    );
                    return Ok(err_expr(span));
                }
                Ok(call(self, targs, vec![recv, xs]))
            }
            _ => self.indexed_dyn_method(m, name, recv, &elem, &shown, args, call, str_ok, span),
        }
    }

    /// `insert`, `remove`, `swap_remove`: `{ let p = &v; let i = INDEX;
    /// (let x = VALUE;) let n = p.len; if !(0 <= i && i <(=) n) { panic(..) }
    /// ... }`, the index checked after the arguments, at the call (plan
    /// §35.4, *E0b* n1), with Rust's message.
    #[allow(clippy::too_many_arguments)]
    fn indexed_dyn_method(
        &mut self,
        m: &str,
        name: &ast::Ident,
        recv: hir::Expr,
        elem: &Type,
        shown: &str,
        args: &[ast::Expr],
        call: impl Fn(&mut Self, Vec<Type>, Vec<hir::Expr>) -> hir::Expr,
        str_ok: impl Fn(&mut Self, &[Type]) -> bool,
        span: Span,
    ) -> Result<hir::Expr, hir::Expr> {
        let ex = |kind, ty: Type| hir::Expr { kind, ty, span };
        let pt = recv.ty.clone();
        let dt = Type::Dyn(Box::new(elem.clone()));
        let i = self.expr_into(&args[0], &I64, &Dest::Arg { func: Some(format!("{shown}.{m}")), param: Some("index".into()), callee: None });
        let x = if m == "insert" { Some(self.expr_as(&args[1], elem)) } else { None };
        if i.ty.contains_error() || x.as_ref().is_some_and(|x| x.ty.contains_error()) {
            return Ok(err_expr(span));
        }
        let targs = vec![elem.clone()];
        let ok = if m == "insert" { str_ok(self, &targs) } else { self.targs_ok(&[], &[], span) };
        if !ok {
            return Ok(err_expr(span));
        }
        let pl = self.declare_hidden("vec$", pt.clone(), false, span);
        let il = self.declare_hidden("index$", I64, false, span);
        let nl = self.declare_hidden("len$", I64, false, span);
        // The receiver's view first, Rust's order; D takes it as a call's
        // argument: reserved until the `append` or the library call, so the
        // arguments may read the place but not write it (Rust's two-phase
        // borrow: the built core review's MINOR 1, `v.insert(v.len, x)`;
        // the E verification's MAJOR 2: what the place names is fixed here,
        // before the arguments). borrow.rs knows `vec$`.
        let mut stmts = vec![hir::Stmt::Let(pl, recv), hir::Stmt::Let(il, i)];
        let xl = x.map(|x| {
            // (Declared at the value's own span: its messages point there,
            // the review's NIT 2.)
            let id = self.declare_hidden("insert.value$", elem.clone(), false, args[1].span);
            stmts.push(hir::Stmt::Let(id, x));
            id
        });

        let p = || ex(H::Local(pl), pt.clone());
        let at = |id: LocalId| ex(H::Local(id), I64);
        stmts.push(hir::Stmt::Let(nl, ex(H::Len(Box::new(ex(H::Deref(Box::new(p())), dt.clone()))), I64)));
        let bin = |op: BinOp, a: hir::Expr, b: hir::Expr| ex(H::Binary(op, Box::new(a), Box::new(b)), Type::Bool);
        let below = if m == "insert" { BinOp::Le } else { BinOp::Lt };
        let inside = bin(BinOp::LogAnd, bin(BinOp::Le, ex(H::Int(0), I64), at(il)), bin(below, at(il), at(nl)));
        let msg = |s: &str| hir::Expr { kind: H::Str(s.as_bytes().to_vec()), ty: Type::Str, span: name.span };
        let (what, rel) = match m {
            "insert" => ("insertion index", "<="),
            "remove" => ("removal index", "<"),
            _ => ("swap_remove index", "<"),
        };
        let parts = vec![msg(&format!("{what} (is ")), at(il), msg(&format!(") should be {rel} len (is ")), at(nl), msg(")")];
        let panic = hir::Expr { kind: H::Print(parts, hir::PrintTo::Panic(0)), ty: Type::Never, span: name.span };
        let then = hir::Block { stmts: vec![hir::Stmt::Expr(panic)], tail: None, ty: Type::Never, end: Default::default(), drops: Vec::new() };
        let outside = ex(H::Unary(crate::ast::UnOp::Not, Box::new(inside)), Type::Bool);
        stmts.push(hir::Stmt::Expr(ex(H::If(Box::new(outside), then, None), Type::Unit)));
        let tail = if let Some(xl) = xl {
            stmts.push(hir::Stmt::Expr(ex(H::Append(Box::new(p()), vec![ex(H::Local(xl), elem.clone())]), Type::Unit)));
            let slice = ex(H::Slice(Box::new(ex(H::Deref(Box::new(p())), dt.clone())), None, None, false), Type::Slice(Box::new(elem.clone()), View::Mut));
            call(self, targs, vec![slice, at(il)])
        } else {
            call(self, targs, vec![p(), at(il)])
        };
        let ty = tail.ty.clone();
        Ok(ex(H::Block(hir::Block { stmts, tail: Some(Box::new(tail)), ty: ty.clone(), end: Default::default(), drops: Vec::new() }), ty))
    }
}
