//! Unit tests of trait objects (milestone Y, plan §36.14): the
//! object-safety table and the slot order, `satisfies` for trait object
//! pointers (§36.8.3's table), the vtables' lazy slots, the IR made twice,
//! and the type invariants (YD39, YD47) over every type the run tests make.

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};
use crate::types::{Dispatch, Type, View};

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false)
}

fn ok(text: &str) -> crate::hir::Program {
    let f = compile(text);
    match f.prog {
        Some(p) => p,
        None => panic!("{}", f.diags.render_all(&f.src)),
    }
}

fn errors(text: &str) -> String {
    let f = compile(text);
    assert!(f.prog.is_none(), "expected errors");
    f.diags.render_all(&f.src)
}

fn trait_id(p: &crate::hir::Program, name: &str) -> crate::types::TraitId {
    crate::types::TraitId(p.traits.defs.iter().position(|t| crate::modules::shown_key(&t.name) == name).unwrap())
}

/// Each method's dispatch (§36.5.2) and the slots of a dyn type:
/// supertraits first, a diamond's trait once, declaration order.
#[test]
fn slots_and_dispatch() {
    let p = ok("trait A { fn a(self) -> i64; fn g<T>(self, t: T); fn new() -> Self; fn same(self, o: *const Self) -> bool; fn v(self: Self) -> i64; fn w(var self); }\ntrait B: A { fn b(self); }\ntrait C: A { fn c(self); }\ntrait D: B + C { fn d(self); }\nfn f(x: *const dyn D) {}\nfn main() {}\n");
    let d = p.defs();
    let a = trait_id(&p, "A");
    let ks: Vec<Dispatch> = p.traits.defs[a.0].methods.iter().map(|m| m.dispatch).collect();
    assert_eq!(ks, vec![Dispatch::Ref, Dispatch::Generic, Dispatch::NoRecv, Dispatch::SelfIn, Dispatch::Value, Dispatch::Mut]);
    let fid = p.funcs.iter().position(|f| f.name == "f").unwrap();
    let Type::DynPtr(dt, View::Const) = &p.funcs[fid].locals[0].ty else { panic!() };
    let names: Vec<String> = crate::dynobj::slots(dt, &d).iter().map(|s| p.traits.defs[s.inst.trait_.0].methods[s.mi].name.clone()).collect();
    assert_eq!(names, vec!["a", "v", "w", "b", "c", "d"]);
}

/// §36.5.1's rules, one each.
#[test]
fn object_safety_rules() {
    assert!(errors("trait T { let N: i64; }\nfn f(x: *const dyn T) {}\nfn main() {}\n").contains("can't be a `dyn` type: it has the constant `N`"));
    assert!(errors("fn f(x: *const dyn Clone) {}\nfn main() {}\n").contains("`Clone` can't be a `dyn` type"));
    assert!(errors("trait C<R = Self> { fn c(self, r: R); }\nfn f(x: *const dyn C) {}\nfn main() {}\n").contains("write the argument `R`"));
    assert!(errors("fn f(x: *const dyn Iterator) {}\nfn main() {}\n").contains("`Iterator` needs `Item` here"));
    // A marker trait can be `dyn`.
    ok("trait M {}\nstruct S {}\nimpl M for S {}\nfn main() { let b: box dyn M = box S {}; }\n");
}

/// `satisfies` for trait object pointers (§36.8.3's table): `box dyn F` and
/// `*dyn F` have what `F` implies; `*const dyn Fn` all three; `box dyn
/// Iterator` is an `Iterator`; a `box dyn Shape` isn't a `Shape`.
#[test]
fn fn_rows() {
    let p = ok("trait Shape { fn a(self) -> i64; }\nfn f(a: box dyn Fn(i64), b: box dyn FnMut(i64), c: box dyn FnOnce(i64), d: *dyn FnMut(i64), e: *const dyn Fn(i64), g: box dyn Iterator<Item = i64>, h: box dyn Shape) {}\nfn main() {}\n");
    let d = p.defs();
    let l = &p.traits.lang;
    let fid = p.funcs.iter().position(|f| f.name == "f").unwrap();
    let ty = |i: usize| p.funcs[fid].locals[i].ty.clone();
    let args = crate::types::fn_args_type(&[crate::types::I64], &d);
    let has = |t: &Type, k: crate::types::FnKind| crate::gtraits::fn_holds(t, k, Some(&args), &d);
    use crate::types::FnKind::*;
    assert!(has(&ty(0), Fn) && has(&ty(0), Mut) && has(&ty(0), Once));
    assert!(!has(&ty(1), Fn) && has(&ty(1), Mut) && has(&ty(1), Once));
    assert!(!has(&ty(2), Mut) && has(&ty(2), Once));
    assert!(!has(&ty(3), Fn) && has(&ty(3), Mut));
    assert!(has(&ty(4), Fn) && has(&ty(4), Mut));
    let it = crate::types::TraitInst::bare(l.iterator.unwrap());
    assert!(crate::gtraits::satisfies_inst(&ty(5), &it, &d, false).is_ok());
    let shape = trait_id(&p, "Shape");
    assert!(crate::check::ops::satisfies(&ty(6), shape, &d, false).is_err());
}

/// Lazy slots (YD9): a slot is filled exactly when a call reaches it, by
/// a call made before or after the coercion.
#[test]
fn lazy_slots() {
    let p = ok("trait T { fn a(self) -> i64; fn b(self) -> i64; fn c(self) -> i64; }\nstruct S {}\nstruct R {}\nimpl T for S { fn a(self) -> i64 { 1 } fn b(self) -> i64 { 2 } fn c(self) -> i64 { 3 } }\nimpl T for R { fn a(self) -> i64 { 4 } fn b(self) -> i64 { 5 } fn c(self) -> i64 { 6 } }\nfn call_b(x: *const dyn T) -> i64 { x.b() }\nfn main() { let s: box dyn T = box S {}; print(s.a(), call_b(s)); let r: box dyn T = box R {}; print(r.a()); }\n");
    assert_eq!(p.vtables.len(), 2);
    for v in &p.vtables {
        let filled: Vec<bool> = v.slots.iter().map(Option::is_some).collect();
        assert_eq!(filled, vec![true, true, false], "{}", v.sym.1);
    }
    // Every filled slot's function is kept by `reached`.
    let reached = crate::mono::reached(&p, false);
    for v in &p.vtables {
        for f in crate::mono::dynobjs::slot_funcs(v) {
            assert!(reached[f]);
        }
    }
}

/// The IR of one program made twice is the same (ordered worklist, NIT 8).
#[test]
fn ir_twice() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |p: &std::path::Path| crate::driver::read_file(p);
    let files = Files { library: &crate::driver::library, read: &read, context: &[] };
    for name in ["dyn_basic.kl", "dyn_methods.kl", "dyn_closures.kl"] {
        let text = std::fs::read_to_string(root.join("tests/run").join(name)).unwrap();
        let ll = || crate::driver::compile_text(format!("tests/run/{name}"), text.clone(), Target::X86_64Linux, Mmio::Mock, false, None, false, &files).map(|c| c.ll);
        assert!(ll() == ll(), "{name}");
    }
}

/// YD39 and YD47 over every type the run tests make: a view has a view
/// target; a type holding a `*dyn` outside a closure isn't closure-held.
#[test]
fn view_invariants() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut paths: Vec<_> = std::fs::read_dir(root.join("tests/run")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "kl") && p.file_name().unwrap().to_string_lossy().starts_with("dyn_")).collect();
    paths.sort();
    let mut n = 0;
    for path in paths {
        let text = std::fs::read_to_string(&path).unwrap();
        let Some(p) = compile(&text).prog else { continue };
        let d = p.defs();
        let mut types: Vec<Type> = Vec::new();
        for f in &p.funcs {
            types.extend(f.locals.iter().map(|l| l.ty.clone()));
        }
        for t in types.iter().filter(|t| !crate::types::has_param(t, &d)) {
            if t.is_view() {
                assert!(!crate::types::view_targets(t, &d).is_empty(), "{t:?}");
            }
            let holds_dyn_view = matches!(t, Type::DynPtr(_, View::Mut | View::Const));
            if holds_dyn_view {
                assert!(!crate::types::closure_held(t, &d));
            }
            n += 1;
        }
    }
    assert!(n > 100, "only {n} types");
}

/// The vtables' and shims' symbols (plan §36.6.2, YD27, the design's
/// dyn_names): `"kl::Shape<Sq>.{vtable}"`, a by-value method's shim
/// `.{dyn}`, internal named constants.
#[test]
fn names_in_the_ir() {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    let text = "trait Shape {\n    fn area(self) -> i64;\n    fn take(self: Self) -> i64;\n}\nstruct Sq {\n    s: i64,\n}\nimpl Shape for Sq {\n    fn area(self) -> i64 {\n        self.s\n    }\n    fn take(self: Self) -> i64 {\n        self.s\n    }\n}\nfn main() {\n    let b: box dyn Shape = box Sq { s: 2 };\n    let f: box dyn Fn(i64) -> i64 = box |x| x + 1;\n    print(b.area(), f(1), b.take(), \"\\n\");\n}\n";
    let ll = crate::driver::compile_text("t.kl".into(), text.into(), Target::X86_64Linux, Mmio::Mock, false, None, false, &files).map(|c| c.ll).unwrap_or_else(|_| panic!("build"));
    assert!(ll.contains("@\"kl::Shape<Sq>.{vtable}\" = internal constant { ptr, i64, i64, ptr, ptr } { ptr null, i64 8, i64 8, ptr @\"kl::Shape<Sq>.area\", ptr @\"kl::Shape<Sq>.take.{dyn}\" }"), "{ll}");
    assert!(ll.contains("define internal i64 @\"kl::Shape<Sq>.take.{dyn}\"(ptr %data)"), "{ll}");
    assert!(ll.contains("@\"kl::Fn<{closure@t.kl:18:41},(i64,)>.{vtable}\""), "{ll}");
}
