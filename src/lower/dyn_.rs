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
        let _ = writeln!(self.globals, "@{} = internal constant {{ {} }} {{ {} }}, align 8", vt.sym.0, tys.join(", "), words.join(", "));
    }

    /// The shim in slot `k` of vtable `vt` (plan §36.6.4), generated: its
    /// name, `.{dyn}` after its target's.
    fn shim(&mut self, vt: &crate::hir::Vtable, k: usize, sf: SlotFn) -> String {
        let d = self.prog.defs();
        let s = vt.concrete.clone();
        let slot = crate::dynobj::slots(&vt.dt, &d).into_iter().nth(k).unwrap();
        let (target, by_value) = match sf {
            SlotFn::ByValue(f) => (f, true),
            SlotFn::CopyThen(f) => (f, true),
            SlotFn::NoRecv(f, _) => (f, false),
            _ => unreachable!("a function value's slot (milestone Y's step Y3)"),
        };
        let tf = &self.prog.funcs[target];
        let base = func_sym(tf);
        let name = format!("@\"{}.{{dyn}}\"", base.trim_matches('"'));
        if self.shims_done.contains(&name) {
            return name;
        }
        self.shims_done.push(name.clone());
        // The parameters after the receiver, and the result, as the
        // method's at the dyn type (the same for every type, invariant 4).
        let sig = &self.prog.funcs[slot.decl];
        let map = crate::dynobj::slot_map(&vt.dt, &slot.inst, &d);
        let rest: Vec<Type> = sig.params[1..].iter().map(|&p| crate::types::subst(&sig.locals[p].ty, &map, d)).collect();
        let ret = crate::types::subst(&sig.ret, &map, d);
        let (ssize, salign) = crate::types::size_align(&s, &d);
        let loc = self.loc(tf.span);
        let mut g = Gen { body: String::new(), tmp: 0 };
        let mut params = Vec::new();
        let mut ops = Vec::new();
        if ret.is_aggregate() {
            params.push("ptr %ret".to_string());
            ops.push("ptr %ret".to_string());
        }
        params.push("ptr %data".to_string());
        let sl = self.llty(&s);
        if by_value {
            // The value copied out of the block, the block freed (only
            // `ByValue`: a view closure's is not on the heap).
            let v = g.val(format!("alloca {sl}, align {}", salign.max(1)));
            g.emit(format!("call void @llvm.memcpy.p0.p0.i64(ptr {v}, ptr %data, i64 {ssize}, i1 false)"));
            if matches!(sf, SlotFn::ByValue(_)) {
                if self.checked {
                    g.emit(format!("call void @kl_free_at(ptr %data, ptr {loc})"));
                } else {
                    g.emit("call void @kl_free(ptr %data)");
                }
            }
            if s.is_aggregate() {
                ops.push(format!("ptr {v}"));
            } else {
                let x = g.val(format!("load {sl}, ptr {v}"));
                ops.push(format!("{sl} {x}"));
            }
        }
        for (i, t) in rest.iter().enumerate() {
            if t.is_aggregate() {
                params.push(format!("ptr %a{i}"));
                ops.push(format!("ptr %a{i}"));
            } else {
                let ll = self.llty(t);
                params.push(format!("{ll} %a{i}"));
                ops.push(format!("{ll} %a{i}"));
            }
        }
        let ret_ll = if ret.is_aggregate() || matches!(ret, Type::Unit | Type::Never) { "void".to_string() } else { self.llty(&ret) };
        if ret_ll == "void" {
            g.emit(format!("call void @{base}({})", ops.join(", ")));
            g.emit("ret void");
        } else {
            let r = g.val(format!("call {ret_ll} @{base}({})", ops.join(", ")));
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
        // Every vtable of the dyn type has the slot filled (a view-like
        // type's by-value slots aside, YD45): checked always.
        let d = self.m.prog.defs();
        let kind = crate::dynobj::slots(dt, &d).get(slot).map(|s| s.kind);
        for vt in self.m.prog.vtables.iter().filter(|v| v.dt == **dt) {
            let exempt = kind == Some(crate::types::Dispatch::Value) && crate::types::view_like(&vt.concrete, &d) && vt.concrete != Type::Str;
            if vt.slots.get(slot).is_none_or(|s| s.is_none()) && !exempt {
                unreachable!("klc bug: slot {slot} of `{}` is empty for {}", vt.sym.1, crate::types::type_name(&vt.concrete, d, crate::types::Form::Shown));
            }
        }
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
