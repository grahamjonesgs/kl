//! The program's implementations in the lowering's helpers (milestone W,
//! plan §25.11): each helper asks, for the one type it handles, whether
//! the program implements the operation's trait for it
//! (`Program::impl_fns`, made by mono.rs), and calls that function where
//! it does; else it does what it always did. And the comparison helper
//! (`@kl.cmp.N`): -1, 0, 1, or 2 for "unordered", of derived orders and of
//! the built-in `partial_cmp`/`cmp`.

use super::*;
use crate::types::TraitId;

impl Module<'_> {
    /// The symbol of the function the program's implementation of trait
    /// `t`'s method `m` for type `ty` is, if it has one (a written `impl`).
    pub(super) fn user_fn(&self, t: TraitId, m: &str, ty: &Type) -> Option<String> {
        if self.prog.impl_fns.is_empty() {
            return None;
        }
        let mi = self.prog.traits.defs.get(t.0)?.methods.iter().position(|x| x.name == m)?;
        let f = *self.prog.impl_fns.get(&(t, mi, ty.clone()))?;
        Some(format!("@{}", func_sym(&self.prog.funcs[f])))
    }

    /// Does `==` on a `t` run the program's `eq` anywhere (plan §25.4,
    /// `has_user_eq`)? Then no shortcut skips comparing.
    pub(super) fn has_user_eq(&self, t: &Type) -> bool {
        if self.prog.impl_fns.is_empty() {
            return false;
        }
        fn go(m: &Module, t: &Type, seen: &mut Vec<Type>) -> bool {
            if seen.contains(t) {
                return false;
            }
            seen.push(t.clone());
            if m.user_fn(TraitId::PartialEq, "eq", t).is_some() {
                return true;
            }
            match t {
                Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, _) => go(m, e, seen),
                Type::Struct(id) => m.prog.structs[*id].fields.iter().any(|(_, f)| go(m, f, seen)),
                Type::Tagged(id) => m.prog.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| go(m, f, seen))),
                _ => false,
            }
        }
        go(self, t, &mut Vec::new())
    }

    /// The comparison function of type `t` (`i32 (ptr a, ptr b[, ptr
    /// loc])`: -1, 0, 1, or 2 when the values are unordered; with `total`,
    /// `Ord`'s order, never 2), generated later.
    pub(super) fn cmp_fn(&mut self, t: &Type, total: bool) -> String {
        let key = if total { format!("Cmp({:?}, total)", t.erase_const()) } else { format!("Cmp({:?})", t.erase_const()) };
        if let Some(n) = self.eq_fns.get(&key) {
            return n.clone();
        }
        let name = format!("@kl.cmp.{}", self.eq_fns.len());
        self.eq_fns.insert(key, name.clone());
        self.eq_todo.push((EqKind::Cmp(t.clone(), total), name.clone()));
        name
    }

    /// An i32, -1, 0, 1 or 2 (unordered), as the values of type `t` at
    /// `pa` and `pb` compare: by `PartialOrd`'s `partial_cmp`, or, with
    /// `total`, by `Ord`'s `cmp` (-1, 0 or 1), which a derived `cmp` uses
    /// for each part, as Rust's derive does (milestone W's review, core
    /// M-3).
    pub(super) fn gen_order(&mut self, g: &mut Gen, t: &Type, pa: &str, pb: &str, loc: &str, total: bool) -> String {
        let lp = if self.checked { format!(", ptr {loc}") } else { String::new() };
        // The program's own `cmp`: its `cmp.Ordering`, -1, 0 or 1.
        if total && let Some(f) = self.user_fn(TraitId::Ord, "cmp", t) {
            let mi = self.prog.traits.defs[TraitId::Ord.0].methods.iter().position(|m| m.name == "cmp").unwrap();
            let fid = self.prog.impl_fns[&(TraitId::Ord, mi, t.clone())];
            let rll = self.llty(&self.prog.funcs[fid].ret.clone());
            let o = g.val(format!("call {rll} {f}(ptr {pa}, ptr {pb})"));
            return g.val(format!("sext {rll} {o} to i32"));
        }
        // The program's own `partial_cmp`: its `Option<cmp.Ordering>` (a
        // derived `Ord` doesn't use it: its parts' `cmp`s decide).
        if !total && let Some(f) = self.user_fn(TraitId::PartialOrd, "partial_cmp", t) {
            let mi = self.prog.traits.defs[TraitId::PartialOrd.0].methods.iter().position(|m| m.name == "partial_cmp").unwrap();
            let fid = self.prog.impl_fns[&(TraitId::PartialOrd, mi, t.clone())];
            let ret = self.prog.funcs[fid].ret.clone();
            let rll = self.llty(&ret);
            let r = g.val(format!("alloca {rll}"));
            g.emit(format!("call void {f}(ptr {r}, ptr {pa}, ptr {pb})"));
            let Type::Tagged(oid) = ret else { unreachable!("partial_cmp returns an Option") };
            let tag = g.val(format!("load i8, ptr {r}"));
            let pi = self.payload_idx(oid);
            let pp = g.val(format!("getelementptr inbounds {rll}, ptr {r}, i32 0, i32 {pi}"));
            let o = g.val(format!("load i8, ptr {pp}"));
            let o = g.val(format!("sext i8 {o} to i32"));
            let none = g.val("icmp eq i8 {TAG}, 0".replace("{TAG}", &tag));
            return g.val(format!("select i1 {none}, i32 2, i32 {o}"));
        }
        let three = |g: &mut Gen, lt: String, gt: String| {
            let one = g.val(format!("select i1 {gt}, i32 1, i32 0"));
            g.val(format!("select i1 {lt}, i32 -1, i32 {one}"))
        };
        match t {
            Type::Int(_) | Type::Bool | Type::Enum(_) => {
                let ll = self.llty(t);
                let signed = match t {
                    Type::Int(i) => i.signed(),
                    Type::Enum(id) => self.prog.enums[*id].tag.signed(),
                    _ => false,
                };
                let a = g.val(format!("load {ll}, ptr {pa}"));
                let b = g.val(format!("load {ll}, ptr {pb}"));
                let lt = g.val(format!("icmp {} {ll} {a}, {b}", if signed { "slt" } else { "ult" }));
                let gt = g.val(format!("icmp {} {ll} {a}, {b}", if signed { "sgt" } else { "ugt" }));
                three(g, lt, gt)
            }
            Type::F64 => {
                let a = g.val(format!("load double, ptr {pa}"));
                let b = g.val(format!("load double, ptr {pb}"));
                let lt = g.val(format!("fcmp olt double {a}, {b}"));
                let gt = g.val(format!("fcmp ogt double {a}, {b}"));
                let c = three(g, lt, gt);
                let uno = g.val(format!("fcmp uno double {a}, {b}"));
                g.val(format!("select i1 {uno}, i32 2, i32 {c}"))
            }
            Type::Struct(_) | Type::Tagged(_) => {
                let f = self.cmp_fn(t, total);
                g.val(format!("call i32 {f}(ptr {pa}, ptr {pb}{lp})"))
            }
            Type::Array(e, n) => {
                let f = self.eq_fn(EqKind::Ord((**e).clone()));
                g.val(format!("call i32 {f}(ptr {pa}, i64 {n}, ptr {pb}, i64 {n}{lp})"))
            }
            _ => {
                let hty = if t.is_growable() { DYN_TY } else { "{ ptr, i64 }" };
                let hdr = |p: &str, g: &mut Gen| {
                    let dp = g.val(format!("getelementptr inbounds {hty}, ptr {p}, i32 0, i32 0"));
                    let d = g.val(format!("load ptr, ptr {dp}"));
                    let lp = g.val(format!("getelementptr inbounds {hty}, ptr {p}, i32 0, i32 1"));
                    let l = g.val(format!("load i64, ptr {lp}"));
                    (d, l)
                };
                let (da, la) = hdr(pa, g);
                let (db, lb) = hdr(pb, g);
                let f = self.eq_fn(EqKind::Ord(t.elem().expect("an ordered sequence")));
                g.val(format!("call i32 {f}(ptr {da}, i64 {la}, ptr {db}, i64 {lb}{lp})"))
            }
        }
    }

    /// Generate the comparison function `name` of a derived order on `t`
    /// (plan §25.4): a struct's fields in order, the first pair that isn't
    /// equal deciding (unordered included); a tagged enum's variants by
    /// discriminant, then the payload's values.
    pub(super) fn cmp_helper(&mut self, t: &Type, total: bool, name: &str) {
        let mut g = Gen { body: String::new(), tmp: 0 };
        let lp = if self.checked { ", ptr %loc" } else { "" };
        let header = format!("define internal i32 {name}(ptr %a, ptr %b{lp}) #0 {{\nentry:\n");
        match t {
            Type::Struct(id) => {
                let st = self.llty(t);
                let fields: Vec<Type> = self.prog.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect();
                for (i, ft) in fields.iter().enumerate() {
                    let fi = self.field_idx_of(t, i);
                    let pa = g.val(format!("getelementptr inbounds {st}, ptr %a, i32 0, i32 {fi}"));
                    let pb = g.val(format!("getelementptr inbounds {st}, ptr %b, i32 0, i32 {fi}"));
                    let c = self.gen_order(&mut g, ft, &pa, &pb, "%loc", total);
                    let same = g.val(format!("icmp eq i32 {c}, 0"));
                    let (next, diff) = (g.label("field"), g.label("diff"));
                    g.emit(format!("br i1 {same}, label %{next}, label %{diff}"));
                    g.start(&diff);
                    g.emit(format!("ret i32 {c}"));
                    g.start(&next);
                }
                g.emit("ret i32 0");
            }
            Type::Tagged(id) => {
                let ell = self.llty(t);
                let bits = self.prog.enums[*id].tag.bits();
                let signed = self.prog.enums[*id].tag.signed();
                let tpa = g.val(format!("getelementptr inbounds {ell}, ptr %a, i32 0, i32 0"));
                let ta = g.val(format!("load i{bits}, ptr {tpa}"));
                let tpb = g.val(format!("getelementptr inbounds {ell}, ptr %b, i32 0, i32 0"));
                let tb = g.val(format!("load i{bits}, ptr {tpb}"));
                let lt = g.val(format!("icmp {} i{bits} {ta}, {tb}", if signed { "slt" } else { "ult" }));
                let gt = g.val(format!("icmp {} i{bits} {ta}, {tb}", if signed { "sgt" } else { "ugt" }));
                let one = g.val(format!("select i1 {gt}, i32 1, i32 0"));
                let c = g.val(format!("select i1 {lt}, i32 -1, i32 {one}"));
                let same = g.val(format!("icmp eq i32 {c}, 0"));
                g.emit(format!("br i1 {same}, label %tag.same, label %tag.diff"));
                g.start("tag.diff");
                g.emit(format!("ret i32 {c}"));
                g.start("tag.same");
                let pi = self.payload_idx(*id);
                let pa = g.val(format!("getelementptr inbounds {ell}, ptr %a, i32 0, i32 {pi}"));
                let pb = g.val(format!("getelementptr inbounds {ell}, ptr %b, i32 0, i32 {pi}"));
                let variants: Vec<(u64, Vec<Type>)> = self.prog.enums[*id].variants.iter().map(|v| (v.value as i64 as u64, v.fields.clone())).filter(|(_, f)| !f.is_empty()).collect();
                let cases: Vec<String> = (0..variants.len()).map(|k| format!("i{bits} {}, label %variant.{k}", const_int(bits, variants[k].0))).collect();
                g.emit(format!("switch i{bits} {ta}, label %equal [ {} ]", cases.join(" ")));
                for (k, (_, fields)) in variants.iter().enumerate() {
                    g.start(&format!("variant.{k}"));
                    let vty = self.payload_ty_of(fields);
                    for (i, ft) in fields.iter().enumerate() {
                        let fi = self.payload_field_idx(fields, i);
                        let fa = g.val(format!("getelementptr inbounds {vty}, ptr {pa}, i32 0, i32 {fi}"));
                        let fb = g.val(format!("getelementptr inbounds {vty}, ptr {pb}, i32 0, i32 {fi}"));
                        let c = self.gen_order(&mut g, ft, &fa, &fb, "%loc", total);
                        let same = g.val(format!("icmp eq i32 {c}, 0"));
                        let (next, diff) = (g.label("value"), g.label("diff"));
                        g.emit(format!("br i1 {same}, label %{next}, label %{diff}"));
                        g.start(&diff);
                        g.emit(format!("ret i32 {c}"));
                        g.start(&next);
                    }
                    g.emit("br label %equal");
                }
                g.start("equal");
                g.emit("ret i32 0");
            }
            _ => unreachable!("no comparison function for {t:?}"),
        }
        let (sp, body) = self.helper_dbg("cmp", t, g.body);
        let header = header.replacen(" #0 {", &format!(" #0{sp} {{"), 1);
        let _ = write!(self.helpers, "{header}{body}}}\n\n");
    }

    /// With -g, the debug information of a helper for type `t`
    /// (milestone W's review, T20): an artificial subprogram `what<T>`
    /// (`drop<Holder>`, `cmp<Version>`), so that `bt` through it names it,
    /// and a location (line 0) on each of its calls, which LLVM wants in a
    /// function with one. The define's ` !dbg !N` and the body. Without
    /// -g, nothing.
    fn helper_dbg(&mut self, what: &str, t: &Type, body: String) -> (String, String) {
        let (prog, src) = (self.prog, self.src);
        let Some(di) = self.di.as_mut() else { return (String::new(), body) };
        let shown = format!("{what}<{}>", crate::types::type_name(t, prog.defs(), crate::types::Form::Symbol));
        let sp = di.helper(src, &shown);
        let loc = di.loc(0, 0, sp);
        let body = body.lines().map(|l| if l.trim_start().starts_with("call ") || l.contains(" = call ") { format!("{l}, !dbg !{loc}\n") } else { format!("{l}\n") }).collect();
        (format!(" !dbg !{sp}"), body)
    }
}

impl<'a> FnLower<'a, '_> {
    /// `a < b` (`<=`, `>`, `>=`) on a struct or enum with a derived order or
    /// the program's own (milestone W): its `lt` (...) or the comparison.
    pub(super) fn order_user(&mut self, op: crate::ast::BinOp, l: &'a hir::Expr, r: &'a hir::Expr, span: Span) -> Val {
        use crate::ast::BinOp;
        let (pa, pb) = match self.two_in_memory(l, r) {
            Some(x) => x,
            None => return Val::None,
        };
        let m = match op {
            BinOp::Lt => "lt",
            BinOp::Le => "le",
            BinOp::Gt => "gt",
            _ => "ge",
        };
        if let Some(f) = self.m.user_fn(TraitId::PartialOrd, m, &l.ty) {
            return Val::S(self.val(format!("call i1 {f}(ptr {pa}, ptr {pb})")));
        }
        let loc = if self.m.checked { self.m.loc(span) } else { String::new() };
        let mut g = Gen { body: String::new(), tmp: 0 };
        let c = self.m.gen_order(&mut g, &l.ty, &pa, &pb, &loc, false);
        let c = self.splice(g, c);
        let pred = match op {
            BinOp::Lt => format!("icmp eq i32 {c}, -1"),
            BinOp::Le => format!("icmp sle i32 {c}, 0"),
            BinOp::Gt => format!("icmp eq i32 {c}, 1"),
            _ => format!("icmp ule i32 {c}, 1"),
        };
        Val::S(self.val(pred))
    }

    /// Both operands of a comparison evaluated into memory, the left one
    /// copied first when the right one could change it.
    pub(super) fn two_in_memory(&mut self, l: &'a hir::Expr, r: &'a hir::Expr) -> Option<(String, String)> {
        let a = self.expr(l);
        let a = match a {
            Val::M(src) if !pure(r) => {
                let tmp = self.alloca(&l.ty, "cmp");
                self.copy(&l.ty, &tmp, &src);
                tmp
            }
            Val::M(src) => src,
            v => {
                if self.terminated {
                    return None;
                }
                let tmp = self.alloca(&l.ty, "cmp");
                self.store(&l.ty, v, &tmp);
                tmp
            }
        };
        let b = self.expr(r);
        if self.terminated {
            return None;
        }
        let b = match b {
            Val::M(src) => src,
            v => {
                let tmp = self.alloca(&r.ty, "cmp");
                self.store(&r.ty, v, &tmp);
                tmp
            }
        };
        Some((a, b))
    }

    /// `H::Cmp`: a `cmp.Ordering` (`total`) or an `Option<cmp.Ordering>`
    /// of the two values (plan §25.11's table).
    pub(super) fn cmp_values(&mut self, total: bool, l: &'a hir::Expr, r: &'a hir::Expr, ty: &Type, span: Span) -> Val {
        let Some((pa, pb)) = self.two_in_memory(l, r) else { return Val::None };
        let loc = if self.m.checked { self.m.loc(span) } else { String::new() };
        let mut g = Gen { body: String::new(), tmp: 0 };
        let c = self.m.gen_order(&mut g, &l.ty, &pa, &pb, &loc, total);
        let c = self.splice(g, c);
        let o = self.val(format!("trunc i32 {c} to i8"));
        if total {
            return Val::S(o);
        }
        let Type::Tagged(oid) = ty else { unreachable!("partial_cmp gives an Option") };
        let ll = self.llty(ty);
        let slot = self.alloca(ty, "pcmp");
        let none = self.val(format!("icmp eq i32 {c}, 2"));
        let tag = self.val(format!("select i1 {none}, i8 0, i8 1"));
        self.emit(format!("store i8 {tag}, ptr {slot}"));
        let pi = self.m.payload_idx(*oid);
        let pp = self.val(format!("getelementptr inbounds {ll}, ptr {slot}, i32 0, i32 {pi}"));
        self.emit(format!("store i8 {o}, ptr {pp}"));
        Val::M(slot)
    }

    /// `!=` (or `==`) on a value with the program's own `PartialEq` at the
    /// top (milestone W): its `ne` (or `eq`).
    pub(super) fn equal_user(&mut self, ne: bool, l: &'a hir::Expr, r: &'a hir::Expr) -> Option<Val> {
        let f = self.m.user_fn(TraitId::PartialEq, if ne { "ne" } else { "eq" }, &l.ty)?;
        let Some((pa, pb)) = self.two_in_memory(l, r) else { return Some(Val::None) };
        Some(Val::S(self.val(format!("call i1 {f}(ptr {pa}, ptr {pb})"))))
    }
}

impl Module<'_> {
    /// The function that drops the value of type `t` at its first argument
    /// (milestone W, plan §25.6): `void (ptr p, ptr loc)`, generated later.
    pub(super) fn drop_fn(&mut self, t: &Type) -> String {
        let key = format!("Drop({:?})", t.erase_const());
        if let Some(n) = self.eq_fns.get(&key) {
            return n.clone();
        }
        let name = format!("@kl.drop.{}", self.eq_fns.len());
        self.eq_fns.insert(key, name.clone());
        self.drop_todo.push((t.clone(), name.clone()));
        name
    }

    /// A call freeing heap block `p` in generated code.
    fn gen_free(&mut self, g: &mut Gen, p: &str) {
        if self.checked {
            g.emit(format!("call void @kl_free_at(ptr {p}, ptr %loc)"));
        } else {
            g.emit(format!("call void @kl_free(ptr {p})"));
        }
    }

    /// Generate the drop function `name` of type `t`: its `Drop`'s `drop`
    /// first, unless its bytes are all zero (the state `take` and `alloc`
    /// leave); then each part, depth first, in declaration order; a
    /// String's, `[dyn]`'s or box's memory freed (nothing through a view or
    /// a raw pointer).
    pub(super) fn drop_helper(&mut self, t: &Type, name: &str) {
        let mut g = Gen { body: String::new(), tmp: 0 };
        let d = self.prog.defs();
        let owns = |t: &Type| crate::types::owns(t, &d);
        let user = self.user_fn(crate::types::TraitId::Drop, "drop", t);
        // mono.rs records the `drop` of every type with a `Drop` that a
        // drop reaches (the review's M-2): one missing would be skipped.
        if user.is_none() && crate::types::has_drop(t, &d) {
            unreachable!("klc bug: no `drop` recorded for {}, which has a `Drop`", crate::types::type_name(t, d, crate::types::Form::Shown));
        }
        // A list (milestone A, AD37): one part that is a box of the type
        // itself, dropped in a loop rather than by recursion, so a long
        // list needs no deeper stack than one node.
        if let Some(sp) = self.self_part(t) {
            return self.list_drop_helper(t, name, sp, user);
        }
        if let Some(f) = user {
            // All zero, its values' bytes (padding aside, which `take`
            // and a struct literal needn't write): no `Drop`.
            let z = self.gen_zero(&mut g, t, "%p", false);
            g.emit(format!("br i1 {z}, label %parts, label %user"));
            g.start("user");
            g.emit(format!("call void {f}(ptr %p)"));
            g.emit("br label %parts");
            g.start("parts");
        }
        match t {
            Type::String => {
                let dp = g.val(format!("getelementptr inbounds {DYN_TY}, ptr %p, i32 0, i32 0"));
                let data = g.val(format!("load ptr, ptr {dp}"));
                self.gen_free(&mut g, &data);
            }
            Type::Dyn(e) | Type::Slice(e, crate::types::View::Own) => {
                let hty = if t.is_growable() { DYN_TY } else { "{ ptr, i64 }" };
                let dp = g.val(format!("getelementptr inbounds {hty}, ptr %p, i32 0, i32 0"));
                let data = g.val(format!("load ptr, ptr {dp}"));
                if owns(e) {
                    let ell = self.llty(e);
                    let lp = g.val(format!("getelementptr inbounds {hty}, ptr %p, i32 0, i32 1"));
                    let n = g.val(format!("load i64, ptr {lp}"));
                    let f = self.drop_fn(e);
                    g.emit("br label %pre.loop");
                    g.start("pre.loop");
                    let empty = g.val(format!("icmp eq i64 {n}, 0"));
                    g.emit(format!("br i1 {empty}, label %free, label %loop"));
                    g.start("loop");
                    g.emit("%i = phi i64 [ 0, %pre.loop ], [ %i.next, %loop ]");
                    let ep = g.val(format!("getelementptr inbounds {ell}, ptr {data}, i64 %i"));
                    g.emit(format!("call void {f}(ptr {ep}, ptr %loc)"));
                    g.emit("%i.next = add i64 %i, 1");
                    let end = g.val(format!("icmp eq i64 %i.next, {n}"));
                    g.emit(format!("br i1 {end}, label %free, label %loop"));
                    g.start("free");
                }
                self.gen_free(&mut g, &data);
            }
            // A `box dyn Tr` (milestone Y): through its vtable.
            Type::DynPtr(_, crate::types::View::Own) => self.dyn_drop(&mut g),
            Type::Ptr(e, crate::types::View::Own) => {
                let q = g.val("load ptr, ptr %p");
                let null = g.val(format!("icmp eq ptr {q}, null"));
                g.emit(format!("br i1 {null}, label %done, label %some"));
                g.start("some");
                if owns(e) {
                    let f = self.drop_fn(e);
                    g.emit(format!("call void {f}(ptr {q}, ptr %loc)"));
                }
                self.gen_free(&mut g, &q);
                g.emit("br label %done");
                g.start("done");
            }
            Type::Array(e, n) if owns(e) => {
                let ell = self.llty(e);
                let f = self.drop_fn(e);
                for i in 0..*n {
                    let ep = g.val(format!("getelementptr inbounds {ell}, ptr %p, i64 {i}"));
                    g.emit(format!("call void {f}(ptr {ep}, ptr %loc)"));
                }
            }
            Type::Struct(id) => {
                let st = self.llty(t);
                let fields: Vec<Type> = self.prog.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect();
                for (i, ft) in fields.iter().enumerate().filter(|(_, ft)| owns(ft)) {
                    let fi = self.field_idx_of(t, i);
                    let fp = g.val(format!("getelementptr inbounds {st}, ptr %p, i32 0, i32 {fi}"));
                    let f = self.drop_fn(ft);
                    g.emit(format!("call void {f}(ptr {fp}, ptr %loc)"));
                }
            }
            Type::Tagged(id) => {
                let ell = self.llty(t);
                let bits = self.prog.enums[*id].tag.bits();
                let tp = g.val(format!("getelementptr inbounds {ell}, ptr %p, i32 0, i32 0"));
                let tag = g.val(format!("load i{bits}, ptr {tp}"));
                let pi = self.payload_idx(*id);
                let pp = g.val(format!("getelementptr inbounds {ell}, ptr %p, i32 0, i32 {pi}"));
                let variants: Vec<(u64, Vec<Type>)> = self.prog.enums[*id].variants.iter().map(|v| (v.value as i64 as u64, v.fields.clone())).filter(|(_, f)| f.iter().any(owns)).collect();
                let cases: Vec<String> = (0..variants.len()).map(|k| format!("i{bits} {}, label %variant.{k}", const_int(bits, variants[k].0))).collect();
                g.emit(format!("switch i{bits} {tag}, label %vdone [ {} ]", cases.join(" ")));
                for (k, (_, fields)) in variants.iter().enumerate() {
                    g.start(&format!("variant.{k}"));
                    let vty = self.payload_ty_of(fields);
                    for (i, ft) in fields.iter().enumerate().filter(|(_, ft)| owns(ft)) {
                        let fi = self.payload_field_idx(fields, i);
                        let fp = g.val(format!("getelementptr inbounds {vty}, ptr {pp}, i32 0, i32 {fi}"));
                        let f = self.drop_fn(ft);
                        g.emit(format!("call void {f}(ptr {fp}, ptr %loc)"));
                    }
                    g.emit("br label %vdone");
                }
                g.start("vdone");
            }
            _ => {}
        }
        g.emit("ret void");
        let (sp, body) = self.helper_dbg("drop", t, g.body);
        let _ = write!(self.helpers, "define internal void {name}(ptr %p, ptr %loc) #0{sp} {{\nentry:\n{body}}}\n\n");
    }
}

/// One step on the way from a list's node to the box of the next node
/// (milestone A, AD37): a struct's field, or an enum's variant's value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Field(usize),
    Payload(usize, usize),
}

impl Module<'_> {
    /// The way from a value of type `t` to its one box of a `t` (milestone
    /// A, AD37, the core review's M2 and the tools review's MINOR 8): a
    /// field (`next: box Node`), an enum's value (`Cons(i64, box List)`),
    /// or through fields and values of other structs and enums
    /// (`next: Option<box Node>`, `link: Link` holding the box). Only when
    /// dropping in a loop gives the recursion's order: at every step the
    /// part taken is the last of its struct or variant that owns anything,
    /// so all the rest of each node is dropped before the next node. None
    /// for a tree (another way to a `t`) or when the order would change.
    pub(super) fn self_part(&self, t: &Type) -> Option<Vec<Step>> {
        let d = self.prog.defs();
        if !matches!(t, Type::Tagged(_)) && !matches!(t, Type::Struct(id) if !self.prog.structs[*id].union) {
            return None;
        }
        let mut found: Vec<Vec<Step>> = Vec::new();
        let mut at = Vec::new();
        if !self.list_ways(t, t, &d, &mut at, &mut found) {
            return None;
        }
        match &found[..] {
            [one] => Some(one.clone()),
            _ => None,
        }
    }

    /// The ways from a value of type `x` to a box of a `t` through struct
    /// fields and enum values (each a list of steps from `t`, `at` the way
    /// to `x`), into `found`; false when a value of `x` reaches a `t` some
    /// other way (through an array, a `[dyn]`, another box), or a way
    /// isn't through the last owning part.
    fn list_ways(&self, x: &Type, t: &Type, d: &crate::types::Defs, at: &mut Vec<Step>, found: &mut Vec<Vec<Step>>) -> bool {
        if at.len() > 8 {
            return false;
        }
        let parts: Vec<Vec<(Step, Type)>> = match x {
            Type::Struct(id) if !self.prog.structs[*id].union => vec![self.prog.structs[*id].fields.iter().enumerate().map(|(i, (_, ft))| (Step::Field(i), ft.clone())).collect()],
            Type::Tagged(id) => self.prog.enums[*id].variants.iter().enumerate().map(|(v, vd)| vd.fields.iter().enumerate().map(|(k, ft)| (Step::Payload(v, k), ft.clone())).collect()).collect(),
            _ => return true,
        };
        for group in parts {
            // The last part of the struct (or variant) that owns.
            let last = group.iter().rposition(|(_, ft)| crate::types::owns(ft, d));
            for (j, (step, ft)) in group.iter().enumerate() {
                if !crate::types::owns(ft, d) || !type_reaches(ft, t, d, &mut Vec::new()) {
                    continue;
                }
                if Some(j) != last {
                    return false; // another part comes after the way on
                }
                at.push(*step);
                let ok = match ft {
                    Type::Ptr(e, crate::types::View::Own) if **e == *t => {
                        found.push(at.clone());
                        true
                    }
                    Type::Struct(_) | Type::Tagged(_) => self.list_ways(ft, t, d, at, found),
                    _ => false,
                };
                at.pop();
                if !ok {
                    return false;
                }
            }
        }
        true
    }

    /// `drop_helper` for a list (`self_part`): the value's `Drop` and
    /// other parts, then each next node's, freeing each node after, in a
    /// loop (a cursor in a slot; mem2reg makes it a phi).
    fn list_drop_helper(&mut self, t: &Type, name: &str, sp: Vec<Step>, user: Option<String>) {
        let mut g = Gen { body: String::new(), tmp: 0 };
        g.emit("%cur = alloca ptr");
        g.emit("%nx = alloca ptr");
        self.list_node(&mut g, t, &sp, user.as_deref(), "%p");
        g.emit("br label %list");
        g.start("list");
        g.emit("%q = load ptr, ptr %cur");
        g.emit("%isnull = icmp eq ptr %q, null");
        g.emit("br i1 %isnull, label %done, label %node");
        g.start("node");
        self.list_node(&mut g, t, &sp, user.as_deref(), "%q");
        self.gen_free(&mut g, "%q");
        g.emit("br label %list");
        g.start("done");
        g.emit("ret void");
        let (dsp, body) = self.helper_dbg("drop", t, g.body);
        let _ = write!(self.helpers, "define internal void {name}(ptr %p, ptr %loc) #0{dsp} {{\nentry:\n{body}}}\n\n");
    }

    /// A value's `Drop` at `p` unless it is all zero (as `drop_helper`).
    fn user_drop_at(&mut self, g: &mut Gen, t: &Type, f: &str, p: &str) {
        let z = self.gen_zero(g, t, p, false);
        let (u, parts) = (g.label("user"), g.label("parts"));
        g.emit(format!("br i1 {z}, label %{parts}, label %{u}"));
        g.start(&u);
        g.emit(format!("call void {f}(ptr {p})"));
        g.emit(format!("br label %{parts}"));
        g.start(&parts);
    }

    /// One node of a list at `p`: its `Drop` (unless all zero), its other
    /// parts; the next node's address (null at the end) stored in `%cur`.
    fn list_node(&mut self, g: &mut Gen, t: &Type, sp: &[Step], user: Option<&str>, p: &str) {
        if let Some(f) = user {
            self.user_drop_at(g, t, f, p);
        }
        g.emit("store ptr null, ptr %nx");
        self.list_step(g, t, sp, p, true);
        let n = g.val("load ptr, ptr %nx");
        g.emit(format!("store ptr {n}, ptr %cur"));
    }

    /// The part of the value of type `t` at `p` that the steps `sp` go
    /// through: the parts before it dropped (the way on is the last that
    /// owns), then the next node's address stored in `%nx` (or, through a
    /// struct or enum on the way, its `Drop` and its parts, the same way).
    /// `top`: `t` is the node's own type.
    fn list_step(&mut self, g: &mut Gen, t: &Type, sp: &[Step], p: &str, top: bool) {
        let d = self.prog.defs();
        let ell = self.llty(t);
        // The value at `fp` (of type `ft`) on the way: the next box, or a
        // struct or enum to go through.
        let on = |me: &mut Self, g: &mut Gen, ft: &Type, fp: &str| {
            if sp.len() == 1 {
                let q = g.val(format!("load ptr, ptr {fp}"));
                g.emit(format!("store ptr {q}, ptr %nx"));
                return;
            }
            if let Some(f) = me.user_fn(crate::types::TraitId::Drop, "drop", ft) {
                me.user_drop_at(g, ft, &f, fp);
            }
            me.list_step(g, ft, &sp[1..], fp, false);
        };
        match (t, sp[0]) {
            (Type::Struct(id), Step::Field(i)) => {
                let fields: Vec<Type> = self.prog.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect();
                for (j, ft) in fields.iter().enumerate().filter(|(j, ft)| *j != i && crate::types::owns(ft, &d)) {
                    let fi = self.field_idx_of(t, j);
                    let fp = g.val(format!("getelementptr inbounds {ell}, ptr {p}, i32 0, i32 {fi}"));
                    let f = self.drop_fn(ft);
                    g.emit(format!("call void {f}(ptr {fp}, ptr %loc)"));
                }
                let fi = self.field_idx_of(t, i);
                let fp = g.val(format!("getelementptr inbounds {ell}, ptr {p}, i32 0, i32 {fi}"));
                on(self, g, &fields[i], &fp);
            }
            (Type::Tagged(id), Step::Payload(v, k)) => {
                let id = *id;
                let bits = self.prog.enums[id].tag.bits();
                let variants: Vec<(u64, Vec<Type>)> = self.prog.enums[id].variants.iter().map(|x| (x.value as i64 as u64, x.fields.clone())).collect();
                let tp = g.val(format!("getelementptr inbounds {ell}, ptr {p}, i32 0, i32 0"));
                let tag = g.val(format!("load i{bits}, ptr {tp}"));
                let pi = self.payload_idx(id);
                // An `Option` (a generic enum with one variant holding
                // one value) on the way: a test of its tag.
                let with: Vec<usize> = (0..variants.len()).filter(|&x| !variants[x].1.is_empty()).collect();
                if !top && self.prog.enums[id].generic.is_some() && with == [v] && variants[v].1.len() == 1 {
                    let c = const_int(bits, variants[v].0);
                    let (some, done) = (g.label("some"), g.label("next"));
                    let is = g.val(format!("icmp eq i{bits} {tag}, {c}"));
                    g.emit(format!("br i1 {is}, label %{some}, label %{done}"));
                    g.start(&some);
                    let fields = variants[v].1.clone();
                    let pp = g.val(format!("getelementptr inbounds {ell}, ptr {p}, i32 0, i32 {pi}"));
                    let vty = self.payload_ty_of(&fields);
                    let fq = self.payload_field_idx(&fields, k);
                    let bp = g.val(format!("getelementptr inbounds {vty}, ptr {pp}, i32 0, i32 {fq}"));
                    on(self, g, &fields[k], &bp);
                    g.emit(format!("br label %{done}"));
                    g.start(&done);
                    return;
                }
                let pp = g.val(format!("getelementptr inbounds {ell}, ptr {p}, i32 0, i32 {pi}"));
                let done = g.label("vdone");
                let labels: Vec<String> = variants.iter().map(|_| g.label("variant")).collect();
                let cases: Vec<String> = variants.iter().zip(&labels).map(|((val, _), l)| format!("i{bits} {}, label %{l}", const_int(bits, *val))).collect();
                g.emit(format!("switch i{bits} {tag}, label %{done} [ {} ]", cases.join(" ")));
                for (i, ((_, fields), l)) in variants.iter().zip(&labels).enumerate() {
                    g.start(l);
                    let vty = self.payload_ty_of(fields);
                    for (j, ft) in fields.iter().enumerate() {
                        let fi = self.payload_field_idx(fields, j);
                        if i == v && j == k {
                            let fp = g.val(format!("getelementptr inbounds {vty}, ptr {pp}, i32 0, i32 {fi}"));
                            on(self, g, ft, &fp);
                        } else if crate::types::owns(ft, &d) {
                            let fp = g.val(format!("getelementptr inbounds {vty}, ptr {pp}, i32 0, i32 {fi}"));
                            let f = self.drop_fn(ft);
                            g.emit(format!("call void {f}(ptr {fp}, ptr %loc)"));
                        }
                    }
                    g.emit(format!("br label %{done}"));
                }
                g.start(&done);
            }
            _ => {}
        }
    }
}

/// Does a value of type `x` own (through boxes, fields, payloads) a value
/// of type `t`?
fn type_reaches(x: &Type, t: &Type, d: &crate::types::Defs, seen: &mut Vec<Type>) -> bool {
    if x == t {
        return true;
    }
    if seen.contains(x) {
        return false;
    }
    seen.push(x.clone());
    match x {
        Type::Struct(id) => d.structs[*id].fields.iter().any(|(_, f)| type_reaches(f, t, d, seen)),
        Type::Tagged(id) => d.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| type_reaches(f, t, d, seen))),
        Type::Array(e, _) | Type::Dyn(e) | Type::Slice(e, crate::types::View::Own) | Type::Ptr(e, crate::types::View::Own) => type_reaches(e, t, d, seen),
        _ => false,
    }
}

impl<'a> FnLower<'a, '_> {
    /// An automatic drop (milestone A, plan §27.8) of the value of type `t`
    /// at `addr` by `plan`, at `span`: W's drop helper for what is wholly
    /// held, a struct's held fields, a box's target and then its block, an
    /// enum's held payloads after a test of its tag. Only what the type (an
    /// instance's) owns emits code.
    pub(super) fn drop_plan(&mut self, plan: &hir::Plan, t: &Type, addr: &str, span: Span) {
        // (Through `dropping` in a checked build, which names it.)
        if self.terminated || plan.is_none() || !crate::types::owns(t, &self.m.prog.defs()) {
            return;
        }
        let saved = self.dbg.clone();
        self.set_loc(span);
        match plan {
            hir::Plan::None => {}
            hir::Plan::Whole => {
                let f = self.m.drop_fn(t);
                let loc = self.m.loc(span);
                self.emit(format!("call void {f}(ptr {addr}, ptr {loc})"));
            }
            hir::Plan::Parts(ps) => {
                for (k, p) in ps {
                    let ft = match t {
                        Type::Struct(id) => self.m.prog.structs[*id].fields[*k as usize].1.clone(),
                        _ => continue,
                    };
                    let fp = self.field_ptr(t, addr, *k as usize);
                    self.drop_plan(p, &ft, &fp, span);
                }
            }
            hir::Plan::Box(p) => {
                let Type::Ptr(target, _) = t else { return };
                let q = self.val(format!("load ptr, ptr {addr}"));
                let null = self.val(format!("icmp eq ptr {q}, null"));
                let (some, done) = (self.new_label("drop.box"), self.new_label("drop.boxed"));
                self.cond_br(&null, &done, &some);
                self.start(&some);
                let target = (**target).clone();
                self.drop_plan(p, &target, &q, span);
                if self.m.checked {
                    let loc = self.m.loc(span);
                    self.emit(format!("call void @kl_free_at(ptr {q}, ptr {loc})"));
                } else {
                    self.emit(format!("call void @kl_free(ptr {q})"));
                }
                self.br(&done);
                self.start(&done);
            }
            hir::Plan::Variants(vs) => {
                let Type::Tagged(id) = t else { return };
                let id = *id;
                let ell = self.llty(t);
                let bits = self.m.prog.enums[id].tag.bits();
                let tp = self.val(format!("getelementptr inbounds {ell}, ptr {addr}, i32 0, i32 0"));
                let tag = self.val(format!("load i{bits}, ptr {tp}"));
                let pi = self.m.payload_idx(id);
                let pp = self.val(format!("getelementptr inbounds {ell}, ptr {addr}, i32 0, i32 {pi}"));
                let done = self.new_label("drop.vdone");
                let labels: Vec<String> = vs.iter().map(|_| self.new_label("drop.variant")).collect();
                let cases: Vec<String> = vs.iter().zip(&labels).map(|((vi, _), l)| format!("i{bits} {}, label %{l}", self.tag_const(id, *vi as usize))).collect();
                self.terminate(format!("switch i{bits} {tag}, label %{done} [ {} ]", cases.join(" ")));
                for ((vi, ps), l) in vs.iter().zip(&labels) {
                    self.start(l);
                    let fields = self.m.prog.enums[id].variants[*vi as usize].fields.clone();
                    let vty = self.m.payload_ty_of(&fields);
                    for (k, p) in ps {
                        let fi = self.m.payload_field_idx(&fields, *k as usize);
                        let fp = self.val(format!("getelementptr inbounds {vty}, ptr {pp}, i32 0, i32 {fi}"));
                        let ft = fields[*k as usize].clone();
                        self.drop_plan(p, &ft, &fp, span);
                    }
                    self.br(&done);
                }
                self.start(&done);
            }
        }
        self.dbg = saved;
    }

    /// A temporary that owns (milestone A, `H::Temp`): its value, kept in
    /// memory and put on the innermost temporary scope's list.
    pub(super) fn temp_value(&mut self, x: &'a hir::Expr, plans: &'a hir::DropPlans, span: Span) -> Val {
        let v = self.expr(x);
        if self.terminated || !crate::types::owns(&x.ty, &self.m.prog.defs()) {
            return v;
        }
        let addr = match &v {
            // A local's value in flight (milestone A, AD34): a copy, since
            // the local may get a new value before the exit.
            Val::M(a) if super::is_place(x) => {
                let tmp = self.alloca(&x.ty, "moved");
                self.copy(&x.ty, &tmp, &a.clone());
                tmp
            }
            Val::M(a) => a.clone(),
            Val::S(s) => {
                let tmp = self.alloca(&x.ty, "temp");
                let ll = self.llty(&x.ty);
                self.emit(format!("store {ll} {s}, ptr {tmp}"));
                tmp
            }
            Val::None => return v,
        };
        let k = self.frames.iter().rposition(|f| f.temp).unwrap_or(self.frames.len() - 1);
        // A temporary is live where it is dropped (AD31).
        let live = (self.m.checked && crate::types::has_drop(&x.ty, &self.m.prog.defs())).then(|| "true".to_string());
        self.frames[k].items.push(super::LItem::Drop { plans, ty: x.ty.clone(), addr, span, what: "a temporary".to_string(), live });
        v
    }

    /// In a checked build, an automatic drop's code runs with the runtime's
    /// `kl_dropping` naming what it drops, for its panics (milestone A,
    /// AD38): "double free (dropping `b`)".
    pub(super) fn dropping(&mut self, what: &str, f: impl FnOnce(&mut Self)) {
        if !self.m.checked {
            return f(self);
        }
        let start = self.body.len();
        f(self);
        if self.body.len() == start {
            return; // nothing dropped
        }
        let name = self.m.bytes(format!("dropping {what}\0").as_bytes());
        self.body.insert_str(start, &format!("  store ptr {name}, ptr @kl_dropping\n"));
        if !self.terminated {
            self.emit("store ptr null, ptr @kl_dropping");
        }
        self.need_decl("@kl_dropping = external global ptr");
    }

    /// A move out of a place whose later drop is dynamic (milestone A,
    /// `H::MoveOut`): its value (a copy), then the type's zero value
    /// written into the place.
    pub(super) fn move_out(&mut self, x: &'a hir::Expr) -> Val {
        if !crate::types::owns(&x.ty, &self.m.prog.defs()) {
            return self.expr(x);
        }
        let addr = self.place(x);
        if self.terminated {
            return Val::None;
        }
        self.clear_live(x);
        let v = match self.load(&x.ty, addr.clone()) {
            Val::M(src) => {
                let tmp = self.alloca(&x.ty, "moved");
                self.copy(&x.ty, &tmp, &src);
                Val::M(tmp)
            }
            v => v,
        };
        self.store_zero(&x.ty, &addr);
        v
    }

    /// Store the zero value of type `t` at `addr` (the empty value).
    pub(super) fn store_zero(&mut self, t: &Type, addr: &str) {
        let ll = self.llty(t);
        let al = self.align_of_addr(addr);
        let z = match t {
            Type::Ptr(..) | Type::Fn(..) => "null",
            Type::Int(_) | Type::Enum(_) => "0",
            Type::Bool => "false",
            Type::F64 => "0.0",
            _ => "zeroinitializer",
        };
        self.emit(format!("store {ll} {z}, ptr {addr}{al}"));
    }

    /// `drop(x)` of a value that owns memory or has a `Drop` (milestone W):
    /// the value in memory, given to its type's drop function.
    pub(super) fn drop_value(&mut self, x: &'a hir::Expr, span: Span) -> Val {
        let v = self.expr(x);
        if self.terminated {
            return Val::None;
        }
        let addr = match v {
            Val::M(a) => a,
            v => {
                let tmp = self.alloca(&x.ty, "drop");
                self.store(&x.ty, v, &tmp);
                tmp
            }
        };
        let f = self.m.drop_fn(&x.ty);
        let loc = self.m.loc(span);
        self.emit(format!("call void {f}(ptr {addr}, ptr {loc})"));
        Val::None
    }
}

impl Module<'_> {
    /// `gen_zero` for the lowering of a function (milestone A, AD31).
    pub(super) fn gen_zero_pub(&mut self, g: &mut Gen, t: &Type, p: &str) -> String {
        self.gen_zero(g, t, p, false)
    }

    /// An i1: are the values of type `t` at `p` all zero bytes, padding
    /// aside (milestone W's zero test before a `Drop`)? A struct field by
    /// field (a packed one's fields as they may lie, misaligned: `under`;
    /// a bitfield by its value), a tagged enum's tag and its first
    /// variant's values, an array of structs or enums element by element
    /// (the review's m-2: their padding aside too); a union and anything
    /// else byte by byte.
    fn gen_zero(&mut self, g: &mut Gen, t: &Type, p: &str, under: bool) -> String {
        let al = if under { ", align 1" } else { "" };
        match t {
            Type::Int(_) | Type::Bool | Type::Enum(_) => {
                let ll = self.llty(t);
                let v = g.val(format!("load {ll}, ptr {p}{al}"));
                g.val(format!("icmp eq {ll} {v}, 0"))
            }
            Type::F64 => {
                let v = g.val(format!("load i64, ptr {p}{al}"));
                g.val(format!("icmp eq i64 {v}, 0"))
            }
            Type::Ptr(..) | Type::Fn(..) => {
                let v = g.val(format!("load ptr, ptr {p}{al}"));
                g.val(format!("icmp eq ptr {v}, null"))
            }
            Type::Struct(id) if !self.prog.structs[*id].union => {
                let st = self.llty(t);
                let fields: Vec<Type> = self.prog.structs[*id].fields.iter().map(|(_, f)| f.clone()).collect();
                let packed = self.prog.structs[*id].packed.is_some();
                let mut acc = "true".to_string();
                for (i, ft) in fields.iter().enumerate() {
                    // A bitfield (milestone Q2): its value.
                    let z = if let Some(a) = self.bit_access(t, i, under) {
                        let v = cdata::bit_read(&a, p, false, &mut |x| g.val(x));
                        let ll = self.llty(ft);
                        g.val(format!("icmp eq {ll} {v}, 0"))
                    } else {
                        let fi = self.field_idx_of(t, i);
                        let fp = g.val(format!("getelementptr inbounds {st}, ptr {p}, i32 0, i32 {fi}"));
                        self.gen_zero(g, ft, &fp, under || packed)
                    };
                    acc = g.val(format!("and i1 {acc}, {z}"));
                }
                acc
            }
            Type::Tagged(id) => {
                let ell = self.llty(t);
                let bits = self.prog.enums[*id].tag.bits();
                let tp = g.val(format!("getelementptr inbounds {ell}, ptr {p}, i32 0, i32 0"));
                let tag = g.val(format!("load i{bits}, ptr {tp}{al}"));
                let mut acc = g.val(format!("icmp eq i{bits} {tag}, 0"));
                if let Some(v) = self.prog.enums[*id].variants.iter().find(|v| v.value == 0).map(|v| v.fields.clone())
                    && !v.is_empty()
                {
                    let pi = self.payload_idx(*id);
                    let pp = g.val(format!("getelementptr inbounds {ell}, ptr {p}, i32 0, i32 {pi}"));
                    let vty = self.payload_ty_of(&v);
                    for (i, ft) in v.iter().enumerate() {
                        let fi = self.payload_field_idx(&v, i);
                        let fp = g.val(format!("getelementptr inbounds {vty}, ptr {pp}, i32 0, i32 {fi}"));
                        let z = self.gen_zero(g, ft, &fp, under);
                        acc = g.val(format!("and i1 {acc}, {z}"));
                    }
                }
                acc
            }
            // An array of structs or enums (the review's m-2): element by
            // element, so that their padding isn't read.
            Type::Array(e, n) if matches!(innermost(e), Type::Struct(_) | Type::Tagged(_)) => {
                let ell = self.llty(e);
                let (from, head, body, latch, done) = (g.label("zeros.from"), g.label("zeros.head"), g.label("zeros.body"), g.label("zeros.latch"), g.label("zeros.done"));
                g.emit(format!("br label %{from}"));
                g.start(&from);
                g.emit(format!("br label %{head}"));
                g.start(&head);
                let i = g.val(format!("phi i64 [ 0, %{from} ], [ %{latch}.next, %{latch} ]"));
                let acc = g.val(format!("phi i1 [ true, %{from} ], [ %{latch}.acc, %{latch} ]"));
                let fin = g.val(format!("icmp eq i64 {i}, {n}"));
                g.emit(format!("br i1 {fin}, label %{done}, label %{body}"));
                g.start(&body);
                let ep = g.val(format!("getelementptr inbounds {ell}, ptr {p}, i64 {i}"));
                let z = self.gen_zero(g, e, &ep, under);
                g.emit(format!("br label %{latch}"));
                g.start(&latch);
                g.emit(format!("%{latch}.acc = and i1 {acc}, {z}"));
                g.emit(format!("%{latch}.next = add i64 {i}, 1"));
                g.emit(format!("br label %{head}"));
                g.start(&done);
                acc
            }
            _ => {
                // Byte by byte (headers, arrays): an OR of every byte.
                let ll = self.llty(t);
                let end = g.val(format!("getelementptr {ll}, ptr null, i64 1"));
                let size = g.val(format!("ptrtoint ptr {end} to i64"));
                let (head, body, done) = (g.label("zero.head"), g.label("zero.body"), g.label("zero.done"));
                let from = g.label("zero.from");
                g.emit(format!("br label %{from}"));
                g.start(&from);
                g.emit(format!("br label %{head}"));
                g.start(&head);
                let i = g.val(format!("phi i64 [ 0, %{from} ], [ %{body}.next, %{body} ]"));
                let acc = g.val(format!("phi i8 [ 0, %{from} ], [ %{body}.acc, %{body} ]"));
                let fin = g.val(format!("icmp eq i64 {i}, {size}"));
                g.emit(format!("br i1 {fin}, label %{done}, label %{body}"));
                g.start(&body);
                let bp = g.val(format!("getelementptr inbounds i8, ptr {p}, i64 {i}"));
                let byte = g.val(format!("load i8, ptr {bp}"));
                g.emit(format!("%{body}.acc = or i8 {acc}, {byte}"));
                g.emit(format!("%{body}.next = add i64 {i}, 1"));
                g.emit(format!("br label %{head}"));
                g.start(&done);
                g.val(format!("icmp eq i8 {acc}, 0"))
            }
        }
    }
}

/// The element type under every array dimension of `t`.
fn innermost(t: &Type) -> &Type {
    match t {
        Type::Array(e, _) => innermost(e),
        t => t,
    }
}
