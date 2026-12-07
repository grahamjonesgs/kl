//! Trait objects in monomorphization (milestone Y, plan §36.6.2–§36.6.4,
//! §36.9): the vtables a program's coercions make, one per (concrete type,
//! dyn type), and their slots filled lazily (YD9): a slot holds its
//! function only once a call through that dyn type reaches it. A new
//! coercion fills the slots already called; a new call fills its slot in
//! every vtable of its dyn type; both until nothing changes. The
//! structures are ordered (the IR is the same on every run).

use super::*;
use crate::hir::{SlotFn, Vtable};
use crate::types::{Dispatch, DynTrait, Type};

/// What mono.rs keeps of the trait objects while it walks.
#[derive(Default)]
pub(super) struct DynState {
    /// (concrete type, dyn type) -> index in `Program::vtables`.
    index: HashMap<(Type, DynTrait), usize>,
    /// The slots called, per dyn type, in the order first called.
    called: Vec<(DynTrait, Vec<usize>)>,
}

impl Mono {
    /// The trait object nodes of a concrete body (after its trait calls
    /// are resolved): a coercion makes its vtable; a call through one
    /// fills its slot; `box e` and a coercion to a `box dyn` are checked
    /// for invariant 3, always (YD30, YD45).
    pub(super) fn dyn_nodes(&mut self, prog: &mut Program, e: &Expr, at: By, diags: &mut Diags) {
        match &e.kind {
            // (A `box S` of LT-S's rule 1 holds views: milestone LT-S; a
            // `box dyn` never does, below.)
            H::BoxNew(x) if crate::types::lts_elem(&x.ty, &prog.defs()) => {}
            // (Milestone LT2x, X9, LD566: a box made for a coercion the
            // checker recorded, a view closure's.)
            H::BoxNew(_) if prog.admitted.boxed_views.contains(&(e.span.lo, e.span.hi)) => {}
            H::BoxNew(x) => self.no_view_boxed(prog, &x.ty, at, e.span, diags),
            H::Unsize(x) => {
                let (Type::DynPtr(dt, v), Type::Ptr(s, _)) = (&e.ty, &x.ty) else {
                    diags.push(Diag::error(e.span, "klc bug: a trait object made from something other than a pointer"));
                    return;
                };
                let boxed_view = *v == crate::types::View::Own && prog.admitted.boxed_views.contains(&(x.span.lo, x.span.hi));
                if *v == crate::types::View::Own && !boxed_view {
                    self.no_view_boxed(prog, s, at, e.span, diags);
                }
                let id = self.vtable(prog, s, dt, at, e.span, diags);
                // (Milestone LT2x, LD598: a view type behind a box gets its
                // by-value slots, `call_once` and `self: Self` methods.)
                if boxed_view && !prog.vtables[id].boxed {
                    prog.vtables[id].boxed = true;
                    let called: Vec<usize> = self.dyn_state.called.iter().find(|(x, _)| x == &**dt).map(|(_, v)| v.clone()).unwrap_or_default();
                    for k in called {
                        self.fill(prog, id, k, at, e.span, diags);
                    }
                }
            }
            H::DynCall(_, slot, args, _) => {
                let Some(Type::DynPtr(dt, _)) = args.first().map(|r| &r.ty) else {
                    diags.push(Diag::error(e.span, "klc bug: a call through something other than a trait object"));
                    return;
                };
                self.call_slot(prog, dt, *slot, at, e.span, diags);
            }
            _ => {}
        }
    }

    /// Invariant 3: what a box holds is never view-like (a static `str`
    /// aside), at every instance, an error in every build.
    fn no_view_boxed(&mut self, prog: &Program, t: &Type, at: By, span: Span, diags: &mut Diags) {
        let d = prog.defs();
        if *t != Type::Str && crate::types::view_like(t, &d) {
            // (In an instance of a program's template given a plain view,
            // milestone LT2u: G2e's refusal, not a klc bug.)
            if let By::Func(f) = at
                && prog.admitted.any()
                && prog.funcs[f].inst.as_ref().is_some_and(|(g, ts)| !prog.funcs[*g].name.starts_with('$') && ts.iter().any(|a| crate::check::plainargs::is_pva(a, &d)))
            {
                diags.push(Diag::error(span, format!("a `box` can't keep {}: it is or holds a view (plan §38.37, dyn_.rs's gate)", crate::names::a_code(&crate::types::type_name(t, d, Form::Shown).to_string()))));
                return;
            }
            diags.push(Diag::error(span, format!("klc bug: a `box` holds a view: {}", crate::types::type_name(t, d, Form::Shown))));
        }
    }

    /// The vtable of concrete type `s` for dyn type `dt`: made when new,
    /// with the slots already called through `dt` filled.
    pub(super) fn vtable(&mut self, prog: &mut Program, s: &Type, dt: &DynTrait, at: By, span: Span, diags: &mut Diags) -> usize {
        let key = (s.clone(), dt.clone());
        if let Some(&i) = self.dyn_state.index.get(&key) {
            return i;
        }
        let d = prog.defs();
        let n = crate::dynobj::slots(dt, &d).len();
        let sym = vtable_names(prog, s, dt);
        let id = prog.vtables.len();
        prog.vtables.push(Vtable { concrete: s.clone(), dt: dt.clone(), slots: vec![None; n], sym, boxed: false });
        self.dyn_state.index.insert(key, id);
        // The drop slot: the `Drop`s dropping an `s` runs.
        self.drop_impls(prog, s, span, at, diags);
        let called: Vec<usize> = self.dyn_state.called.iter().find(|(x, _)| x == dt).map(|(_, v)| v.clone()).unwrap_or_default();
        for k in called {
            self.fill(prog, id, k, at, span, diags);
        }
        id
    }

    /// A call through dyn type `dt`'s slot `k`: filled in every vtable of
    /// `dt` (those made later fill it when made).
    pub(super) fn call_slot(&mut self, prog: &mut Program, dt: &DynTrait, k: usize, at: By, span: Span, diags: &mut Diags) {
        match self.dyn_state.called.iter_mut().find(|(x, _)| x == dt) {
            Some((_, v)) if v.contains(&k) => return,
            Some((_, v)) => v.push(k),
            None => self.dyn_state.called.push((dt.clone(), vec![k])),
        }
        let ids: Vec<usize> = (0..prog.vtables.len()).filter(|&i| prog.vtables[i].dt == *dt).collect();
        for id in ids {
            self.fill(prog, id, k, at, span, diags);
        }
    }

    /// Fill slot `k` of vtable `id` (plan §36.6.4, YD31): the method's
    /// function at `Self` = the concrete type, as a function value of the
    /// trait's method would be.
    fn fill(&mut self, prog: &mut Program, id: usize, k: usize, at: By, span: Span, diags: &mut Diags) {
        if prog.vtables[id].slots[k].is_some() {
            return;
        }
        let d = prog.defs();
        let s = prog.vtables[id].concrete.clone();
        let dt = prog.vtables[id].dt.clone();
        let Some(slot) = crate::dynobj::slots(&dt, &d).into_iter().nth(k) else { return };
        // A view-like type is never behind a box, and a view never calls a
        // by-value slot: it stays null (YD45).
        if slot.kind == Dispatch::Value && s != Type::Str && crate::types::view_like(&s, &d) && !prog.vtables[id].boxed {
            return;
        }
        let t = slot.inst.trait_;
        // The `Fn` traits (milestone J's closures and function values):
        // the slot calls with the arguments spread (plan §36.6.4).
        if prog.traits.lang.fn_kind(t).is_some() {
            let sf = self.fn_slot(prog, &s, &dt, slot.kind == Dispatch::Value, at, span, diags);
            prog.vtables[id].slots[k] = sf;
            return;
        }
        let mut targs = vec![s.clone()];
        targs.extend(slot.inst.args.iter().cloned());
        let f = match traits::resolve_method(prog, t, slot.mi, &targs) {
            traits::Resolved::Func(f, args) if args.is_empty() => Some(f),
            traits::Resolved::Func(f, args) => self.instance(prog, f, args, at, span, diags),
            traits::Resolved::Builtin => {
                let name = prog.traits.defs[t.0].methods[slot.mi].name.clone();
                Some(self.builtin_fn(prog, slot.decl, t, &name, targs))
            }
        };
        let Some(f) = f else { return };
        prog.vtables[id].slots[k] = Some(if slot.kind == Dispatch::Value { SlotFn::ByValue(f) } else { SlotFn::Direct(f) });
    }
}

impl Mono {
    /// The function in an `Fn` trait's slot for concrete type `s` (`once`:
    /// `call_once`, by value): a closure's body (or a shim around it), a
    /// function value's shim, or a forward through a boxed trait object.
    #[allow(clippy::too_many_arguments)]
    fn fn_slot(&mut self, prog: &mut Program, s: &Type, dt: &DynTrait, once: bool, at: By, span: Span, diags: &mut Diags) -> Option<SlotFn> {
        let d = prog.defs();
        if let Some((_, _, _)) = crate::types::closure_sig(s, &d) {
            let Type::Struct(sid) = s else { return None };
            let (c, cargs) = crate::types::closure_of(*sid, &d).unwrap();
            let (body, captures) = (c.body, !c.captures.is_empty());
            let takes = prog.funcs[body].params.first().map(|&p| matches!(prog.funcs[body].locals[p].ty, Type::Ptr(..)));
            let inst = if cargs.is_empty() { body } else { self.instance(prog, body, cargs, at, span, diags)? };
            // The `Drop`s dropping the closure runs (its moved captures).
            self.drop_impls(prog, s, span, at, diags);
            return Some(match (captures, once, takes) {
                (false, o, _) => SlotFn::NoRecv(inst, o),
                (true, false, Some(true)) => SlotFn::Direct(inst),
                (true, false, _) => SlotFn::CopyThen(inst),
                (true, true, Some(true)) => SlotFn::OnceRef(inst),
                (true, true, _) => SlotFn::ByValue(inst),
            });
        }
        match s {
            Type::Fn(..) => Some(if once { SlotFn::FnPtrOnce } else { SlotFn::FnPtr }),
            Type::DynPtr(inner, crate::types::View::Own) => {
                // The inner trait object's slot of the same method.
                let l = &prog.traits.lang;
                let want = |t: crate::types::TraitId| l.fn_kind(t);
                let outer = crate::dynobj::slots(dt, &d);
                let _ = outer;
                let islots = crate::dynobj::slots(inner, &d);
                let name = if once { "call_once" } else { "call_mut" };
                let pick = islots.iter().position(|x| want(x.inst.trait_).is_some() && prog.traits.defs[x.inst.trait_.0].methods[x.mi].name == name).or_else(|| islots.iter().position(|x| want(x.inst.trait_).is_some() && prog.traits.defs[x.inst.trait_.0].methods[x.mi].name == "call"))?;
                let inner = (**inner).clone();
                self.call_slot(prog, &inner, pick, at, span, diags);
                Some(if once { SlotFn::ForwardOnce(pick) } else { SlotFn::Forward(pick) })
            }
            _ => {
                diags.push(Diag::error(span, format!("klc bug: no `Fn` slot for {}", crate::types::type_name(s, d, Form::Shown))));
                None
            }
        }
    }
}

/// A vtable's symbol and debug name (plan §36.6.2, YD27): the trait
/// method instances' (`kl::Shape<Sq>.area`) with `{vtable}` for the
/// method: `"kl::Shape<Sq>.{vtable}"`, `Shape<Sq>.{vtable}`.
pub fn vtable_names(prog: &Program, s: &Type, dt: &DynTrait) -> (String, String) {
    vtable_names_in(prog, s, dt, Form::Symbol)
}

pub fn vtable_names_in(prog: &Program, s: &Type, dt: &DynTrait, form: Form) -> (String, String) {
    let d = prog.defs();
    let t = dt.inst.trait_;
    let key = &prog.traits.defs[t.0].name;
    let (module, local) = match key.split_once('.') {
        Some((m, n)) if !crate::modules::internal(m) || form == Form::Linkage => (Some(m), n),
        Some((_, n)) => (None, n),
        None => (None, key.as_str()),
    };
    let mut ty = crate::types::type_name(s, d, form);
    for a in &dt.inst.args {
        ty.push(',');
        ty.push_str(&crate::types::type_name(a, d, form));
    }
    let shown = format!("{}<{ty}>.{{vtable}}", crate::modules::shown_key(key));
    let sym = match module {
        Some(m) => format!("\"kl.{m}::{local}<{ty}>.{{vtable}}\""),
        None => format!("\"kl::{local}<{ty}>.{{vtable}}\""),
    };
    (sym, shown)
}

/// The functions a vtable's filled slots name (plan §36.6.3): kept by
/// `reached` with the function whose coercion made it.
pub fn slot_funcs(vt: &Vtable) -> Vec<FuncId> {
    vt.slots
        .iter()
        .filter_map(|s| match s {
            Some(SlotFn::Direct(f) | SlotFn::ByValue(f) | SlotFn::CopyThen(f) | SlotFn::NoRecv(f, _) | SlotFn::OnceRef(f)) => Some(*f),
            _ => None,
        })
        .collect()
}
