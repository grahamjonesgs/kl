//! Trait objects in the lowering (milestone Y, plan §36.6): `box e`, a
//! fat pointer made from a thin one (`H::Unsize`), a call through a
//! vtable (`H::DynCall`), the vtable constants and the shims behind their
//! slots.

use super::*;
use crate::hir::SlotFn;

impl Module<'_> {
    /// The vtable of concrete type `s` for dyn type `dt`: its global's
    /// name, emitted (with its shims) once used.
    pub(super) fn vtable_ref(&mut self, s: &Type, dt: &crate::types::DynTrait) -> String {
        let Some(id) = self.prog.vtables.iter().position(|v| v.concrete == *s && v.dt == *dt) else {
            unreachable!("klc bug: no vtable for {} as {}", crate::types::type_name(s, self.prog.defs(), crate::types::Form::Shown), crate::types::type_name(&Type::Erased(Box::new(dt.clone())), self.prog.defs(), crate::types::Form::Shown));
        };
        let name = format!("@{}", self.prog.vtables[id].sym.0);
        if !self.vt_used.contains(&id) {
            self.vt_used.push(id);
            self.vt_todo.push(id);
        }
        name
    }

    /// The constant of vtable `id` (plan §36.6.2): drop, size, align, then
    /// a pointer per slot (null where no call reaches it).
    pub(super) fn vtable_def(&mut self, id: usize) {
        let vt = self.prog.vtables[id].clone();
        let d = self.prog.defs();
        let s = &vt.concrete;
        let (size, align) = crate::types::size_align(s, &d);
        let drop = if crate::types::owns(s, &d) { self.drop_fn(s) } else { "null".to_string() };
        let mut words = vec![format!("ptr {drop}"), format!("i64 {size}"), format!("i64 {align}")];
        for (k, slot) in vt.slots.iter().enumerate() {
            let f = match slot {
                None => "null".to_string(),
                Some(SlotFn::Direct(f)) => format!("@{}", func_sym(&self.prog.funcs[*f])),
                Some(sf) => self.shim(&vt, k, *sf),
            };
            words.push(format!("ptr {f}"));
        }
        let tys: Vec<&str> = words.iter().map(|w| w.split(' ').next().unwrap()).collect();
        let dbg = match self.di.as_mut() {
            Some(di) => {
                let names: Vec<String> = crate::dynobj::slots(&vt.dt, &d).iter().map(|s| self.prog.traits.defs[s.inst.trait_.0].methods[s.mi].name.clone()).collect();
                let sym = vt.sym.0.trim_matches('"').to_string();
                let shown = format!("vtable {} for {}", crate::types::type_name(&Type::Erased(Box::new(vt.dt.clone())), d, crate::types::Form::Shown), crate::types::type_name(s, d, crate::types::Form::Shown));
                format!(", !dbg !{}", di.vtable_var(self.prog, &sym, &shown, &names, s))
            }
            None => String::new(),
        };
        let _ = writeln!(self.globals, "@{} = internal constant {{ {} }} {{ {} }}, align 8{dbg}", vt.sym.0, tys.join(", "), words.join(", "));
    }

    /// The shim in slot `k` of vtable `vt` (plan §36.6.4), generated: its
    /// name, `.{dyn}` after its target's (or the vtable's, `.{dyn}.K`).
    fn shim(&mut self, vt: &crate::hir::Vtable, k: usize, sf: SlotFn) -> String {
        let d = self.prog.defs();
        let s = vt.concrete.clone();
        let slot = crate::dynobj::slots(&vt.dt, &d).into_iter().nth(k).unwrap();
        let target = match sf {
            SlotFn::ByValue(f) | SlotFn::CopyThen(f) | SlotFn::NoRecv(f, _) | SlotFn::OnceRef(f) => Some(f),
            _ => None,
        };
        let base = target.map(|f| func_sym(&self.prog.funcs[f]));
        let tag = match sf {
            SlotFn::ByValue(_) => "",
            SlotFn::CopyThen(_) => ".copy",
            SlotFn::NoRecv(_, false) => ".norecv",
            SlotFn::NoRecv(_, true) => ".once",
            SlotFn::OnceRef(_) => ".once",
            _ => "",
        };
        let name = match &base {
            Some(b) => format!("@\"{}.{{dyn}}{tag}\"", b.trim_matches('"')),
            None => format!("@\"{}.{{dyn}}.{k}\"", vt.sym.0.trim_matches('"')),
        };
        if self.shims_done.contains(&name) {
            return name;
        }
        self.shims_done.push(name.clone());
        // The parameters after the receiver, and the result, as the
        // method's at the dyn type (the same for every type, invariant 4);
        // an `Fn` trait's arguments spread.
        let sig = &self.prog.funcs[slot.decl];
        let map = crate::dynobj::slot_map(&vt.dt, &slot.inst, &d);
        let is_fn = self.prog.traits.lang.fn_kind(slot.inst.trait_).is_some();
        let rest: Vec<Type> = if is_fn {
            slot.inst.args.first().and_then(|a| crate::types::fn_args(a, &d)).unwrap_or_default()
        } else {
            sig.params[1..].iter().map(|&p| crate::types::subst(&sig.locals[p].ty, &map, d)).collect()
        };
        let ret = if is_fn {
            let once = self.prog.traits.lang.fn_once.unwrap();
            crate::dynobj::binding(&vt.dt, &crate::types::TraitInst { trait_: once, args: slot.inst.args.clone(), bindings: Vec::new() }, 0, &d).unwrap_or(Type::Unit)
        } else {
            crate::types::subst(&sig.ret, &map, d)
        };
        let (ssize, salign) = crate::types::size_align(&s, &d);
        let loc = self.loc(target.map_or(Span::default(), |f| self.prog.funcs[f].span));
        let mut g = Gen { body: String::new(), tmp: 0 };
        let mut params = Vec::new();
        let mut ops = Vec::new();
        if ret.is_aggregate() {
            params.push("ptr %ret".to_string());
            ops.push("ptr %ret".to_string());
        }
        params.push("ptr %data".to_string());
        let mut rest_ops = Vec::new();
        for (i, t) in rest.iter().enumerate() {
            if t.is_aggregate() {
                params.push(format!("ptr %a{i}"));
                rest_ops.push(format!("ptr %a{i}"));
            } else {
                let ll = self.llty(t);
                params.push(format!("{ll} %a{i}"));
                rest_ops.push(format!("{ll} %a{i}"));
            }
        }
        let free = |m: &mut Self, g: &mut Gen, p: &str| {
            if m.checked {
                g.emit(format!("call void @kl_free_at(ptr {p}, ptr {loc})"));
            } else {
                g.emit(format!("call void @kl_free(ptr {p})"));
            }
        };
        let sl = self.llty(&s);
        // The value copied out of the block.
        let copy_out = |g: &mut Gen| {
            let v = g.val(format!("alloca {sl}, align {}", salign.max(1)));
            g.emit(format!("call void @llvm.memcpy.p0.p0.i64(ptr {v}, ptr %data, i64 {ssize}, i1 false)"));
            v
        };
        let by_val = |g: &mut Gen, v: &str, s: &Type, sl: &str| if s.is_aggregate() { format!("ptr {v}") } else { format!("{sl} {}", g.val(format!("load {sl}, ptr {v}"))) };
        let ret_ll = if ret.is_aggregate() || matches!(ret, Type::Unit | Type::Never) { "void".to_string() } else { self.llty(&ret) };
        // The callee and its operands (after `ops`'s sret).
        let (callee, mut call_ops, after): (String, Vec<String>, Option<String>) = match sf {
            SlotFn::ByValue(f) => {
                let v = copy_out(&mut g);
                free(self, &mut g, "%data");
                let x = by_val(&mut g, &v, &s, &sl);
                let _ = f;
                (format!("@{}", base.clone().unwrap()), vec![x], None)
            }
            SlotFn::CopyThen(_) => {
                let v = copy_out(&mut g);
                let x = by_val(&mut g, &v, &s, &sl);
                (format!("@{}", base.clone().unwrap()), vec![x], None)
            }
            SlotFn::NoRecv(_, once) => {
                if once {
                    free(self, &mut g, "%data");
                }
                (format!("@{}", base.clone().unwrap()), Vec::new(), None)
            }
            SlotFn::OnceRef(_) => {
                let v = copy_out(&mut g);
                free(self, &mut g, "%data");
                let after = crate::types::owns(&s, &d).then(|| format!("call void {}(ptr {v}, ptr {loc})", self.drop_fn(&s)));
                (format!("@{}", base.clone().unwrap()), vec![format!("ptr {v}")], after)
            }
            SlotFn::FnPtr | SlotFn::FnPtrOnce => {
                let f = g.val("load ptr, ptr %data");
                if sf == SlotFn::FnPtrOnce {
                    free(self, &mut g, "%data");
                }
                let isnull = g.val(format!("icmp eq ptr {f}, null"));
                g.emit(format!("br i1 {isnull}, label %null, label %ok"));
                g.start("null");
                g.emit(format!("call void @kl_panic_call_null(ptr {loc})"));
                g.emit("unreachable");
                g.start("ok");
                (f, Vec::new(), None)
            }
            SlotFn::Forward(j) | SlotFn::ForwardOnce(j) => {
                let ip = g.val("getelementptr inbounds { ptr, ptr }, ptr %data, i32 0, i32 0");
                let idata = g.val(format!("load ptr, ptr {ip}"));
                let vp = g.val("getelementptr inbounds { ptr, ptr }, ptr %data, i32 0, i32 1");
                let ivt = g.val(format!("load ptr, ptr {vp}"));
                if matches!(sf, SlotFn::ForwardOnce(_)) {
                    free(self, &mut g, "%data");
                }
                let isnull = g.val(format!("icmp eq ptr {ivt}, null"));
                g.emit(format!("br i1 {isnull}, label %null, label %ok"));
                g.start("null");
                g.emit(format!("call void @kl_panic_null(ptr {loc})"));
                g.emit("unreachable");
                g.start("ok");
                let fp = g.val(format!("getelementptr inbounds ptr, ptr {ivt}, i64 {}", 3 + j));
                let f = g.val(format!("load ptr, ptr {fp}"));
                (f, vec![format!("ptr {idata}")], None)
            }
            SlotFn::Direct(_) => unreachable!("a direct slot has no shim"),
        };
        call_ops.extend(rest_ops);
        let mut all = ops;
        all.extend(call_ops);
        if ret_ll == "void" {
            g.emit(format!("call void {callee}({})", all.join(", ")));
            if let Some(a) = after {
                g.emit(a);
            }
            g.emit("ret void");
        } else {
            let r = g.val(format!("call {ret_ll} {callee}({})", all.join(", ")));
            if let Some(a) = after {
                g.emit(a);
            }
            g.emit(format!("ret {ret_ll} {r}"));
        }
        let _ = write!(self.helpers, "define internal {ret_ll} {name}({}) #0 {{\nentry:\n{}}}\n\n", params.join(", "), g.body);
        name
    }

    /// The drop of a `box dyn Tr` at `%p` (plan §36.6.6): nothing when its
    /// vtable word is null; else the drop slot on the data when it isn't
    /// null, then the block freed.
    pub(super) fn dyn_drop(&mut self, g: &mut Gen) {
        let vp = g.val("getelementptr inbounds { ptr, ptr }, ptr %p, i32 0, i32 1");
        let vt = g.val(format!("load ptr, ptr {vp}"));
        let null = g.val(format!("icmp eq ptr {vt}, null"));
        g.emit(format!("br i1 {null}, label %done, label %some"));
        g.start("some");
        let dp = g.val("getelementptr inbounds { ptr, ptr }, ptr %p, i32 0, i32 0");
        let data = g.val(format!("load ptr, ptr {dp}"));
        let f = g.val(format!("load ptr, ptr {vt}"));
        let nodrop = g.val(format!("icmp eq ptr {f}, null"));
        g.emit(format!("br i1 {nodrop}, label %free, label %drop"));
        g.start("drop");
        g.emit(format!("call void {f}(ptr {data}, ptr %loc)"));
        g.emit("br label %free");
        g.start("free");
        if self.checked {
            g.emit(format!("call void @kl_free_at(ptr {data}, ptr %loc)"));
        } else {
            g.emit(format!("call void @kl_free(ptr {data})"));
        }
        g.emit("br label %done");
        g.start("done");
    }
}

impl<'a> FnLower<'a, '_> {
    /// `box e` (plan §36.6.6): `e` evaluated, then the block allocated, the
    /// value stored in it; the block's address.
    pub(super) fn box_new(&mut self, x: &'a hir::Expr, ty: &Type, span: Span) -> Val {
        let v = self.expr(x);
        if self.terminated {
            return Val::None;
        }
        let p = self.alloc(None, ty, span).s();
        self.store(&x.ty, v, &p);
        Val::S(p)
    }

    /// A trait object from a thin pointer: `{ data, @vtable }`.
    pub(super) fn unsize(&mut self, x: &'a hir::Expr, ty: &Type) -> Val {
        let p = self.expr(x).s();
        if self.terminated {
            return Val::None;
        }
        let (Type::DynPtr(dt, _), Type::Ptr(s, _)) = (ty, &x.ty) else { unreachable!("an unsizing of a thin pointer") };
        let vt = self.m.vtable_ref(s, dt);
        let tmp = self.alloca(ty, "dyn");
        let dp = self.val(format!("getelementptr inbounds {{ ptr, ptr }}, ptr {tmp}, i32 0, i32 0"));
        self.emit(format!("store ptr {p}, ptr {dp}"));
        let vp = self.val(format!("getelementptr inbounds {{ ptr, ptr }}, ptr {tmp}, i32 0, i32 1"));
        self.emit(format!("store ptr {vt}, ptr {vp}"));
        Val::M(tmp)
    }

    /// A call through a trait object's vtable (plan §36.6.5): the
    /// receiver's two words, a panic for a null one, the slot loaded and
    /// called with the data's address as the receiver.
    pub(super) fn dyn_call(&mut self, slot: usize, args: &'a [hir::Expr], ret: &Type, span: Span) -> Val {
        let Type::DynPtr(dt, _) = &args[0].ty else { unreachable!("a call through a trait object") };
        self.m.slot_filled(dt, slot);
        let r = self.expr(&args[0]).m();
        let mut ops = Vec::new();
        let result = if ret.is_aggregate() {
            let r = self.alloca(ret, "ret");
            ops.push(format!("ptr {r}"));
            Some(r)
        } else {
            None
        };
        let dp = self.val(format!("getelementptr inbounds {{ ptr, ptr }}, ptr {r}, i32 0, i32 0"));
        let data = self.val(format!("load ptr, ptr {dp}"));
        let vp = self.val(format!("getelementptr inbounds {{ ptr, ptr }}, ptr {r}, i32 0, i32 1"));
        let vt = self.val(format!("load ptr, ptr {vp}"));
        ops.push(format!("ptr {data}"));
        for a in &args[1..] {
            let v = self.expr(a);
            if a.ty.is_aggregate() {
                let tmp = self.alloca(&a.ty, "arg");
                self.store(&a.ty, v, &tmp);
                ops.push(format!("ptr {tmp}"));
            } else {
                let ll = self.llty(&a.ty);
                ops.push(format!("{ll} {}", v.s()));
            }
        }
        if self.terminated {
            return Val::None;
        }
        self.null_check(&vt, span);
        if self.m.checked {
            let sp = self.val(format!("getelementptr inbounds ptr, ptr {vt}, i64 1"));
            let size = self.val(format!("load i64, ptr {sp}"));
            self.check(&data, &size, span);
        }
        let fp = self.val(format!("getelementptr inbounds ptr, ptr {vt}, i64 {}", 3 + slot));
        let f = self.val(format!("load ptr, ptr {fp}"));
        let ops = ops.join(", ");
        match result {
            Some(r) => {
                self.emit(format!("call void {f}({ops})"));
                Val::M(r)
            }
            None if matches!(ret, Type::Unit | Type::Never) => {
                self.emit(format!("call void {f}({ops})"));
                if *ret == Type::Never {
                    self.terminate("unreachable");
                }
                Val::None
            }
            None => {
                let ll = self.llty(ret);
                Val::S(self.val(format!("call {ll} {f}({ops})")))
            }
        }
    }
}

impl Module<'_> {
    /// Every vtable of dyn type `dt` has slot `slot` filled (a view-like
    /// type's by-value slots aside, YD45), checked always where a call or
    /// a print loads it (plan §36.6.3): an empty one is klc's error, never
    /// a call of null at run time.
    pub(super) fn slot_filled(&mut self, dt: &crate::types::DynTrait, slot: usize) {
        let d = self.prog.defs();
        let kind = crate::dynobj::slots(dt, &d).get(slot).map(|s| s.kind);
        for vt in self.prog.vtables.iter().filter(|v| v.dt == *dt) {
            let exempt = kind == Some(crate::types::Dispatch::Value) && crate::types::view_like(&vt.concrete, &d) && vt.concrete != Type::Str && !vt.boxed;
            if vt.slots.get(slot).is_none_or(|s| s.is_none()) && !exempt {
                self.bugs.push(format!("slot {slot} of `{}` is empty for `{}`", vt.sym.1, crate::types::type_name(&vt.concrete, d, crate::types::Form::Shown)));
            }
        }
    }
}
