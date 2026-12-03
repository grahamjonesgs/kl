//! Unit tests of generics (milestone U, plan §23.11): the shared
//! predicates against the operations they stand for, type names in both
//! forms, instances interned once, and the instances' order.

use crate::check::ops;
use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};
use crate::types::{type_name, Bound, Form, Type};

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false)
}

/// The declarations the probes use.
const DECLS: &str = "use os;\nstruct Point { x: i64, y: i64 }\nstruct Named { s: String }\nstruct Raw { r: []raw u8 }\nunion U { a: u32, b: f64 }\nenum E { A, B }\nenum Tag { N(i64), S(String) }\nstruct File2 { f: os.File }\n";

/// The types probed (storable ones: a type argument is never a view).
const TYPES: &[&str] = &[
    "i64", "u8", "f64", "bool", "String", "[2]u8", "[2]f64", "[dyn]i64", "box i64", "box []u8", "Point", "Named", "Raw", "U", "E", "Tag", "Option<i64>", "Option<f64>",
    "Result<i64, String>", "(i64, String)", "(f64,)", "os.File", "File2", "*raw u8", "[]raw u8", "fn(i64) -> i64",
];

/// The type `ty` stands for, in a program with `DECLS`.
fn probe_type(ty: &str) -> (Front, Type) {
    let f = compile(&format!("{DECLS}fn probe(x: *const {ty}) {{}}\nfn main() {{}}\n"));
    let prog = f.prog.as_ref().unwrap_or_else(|| panic!("{ty}: {}", f.diags.render_all(&f.src)));
    let p = prog.funcs.iter().find(|g| g.name == "probe").unwrap();
    let Type::Ptr(t, _) = p.locals[p.params[0]].ty.clone() else { unreachable!() };
    (f, *t)
}

/// Does the operation compile on a `ty` (outside `unsafe`)?
fn compiles(body: &str, ty: &str) -> bool {
    let f = compile(&format!("{DECLS}fn op(a: *const {ty}, b: *const {ty}) {{ {body}; }}\nfn main() {{}}\n"));
    !f.diags.has_errors()
}

/// `satisfies(t, B)` exactly when the operation `B` stands for compiles on
/// a `t` (plan §23.11; D20: the bounds are the operations' own decisions).
#[test]
fn predicates_are_the_operations() {
    let ops: &[(Bound, &str)] = &[(Bound::PartialEq, "let _ = *a == *b"), (Bound::PartialOrd, "let _ = *a < *b"), (Bound::Clone, "let c = clone(*a)"), (Bound::Display, "print(*a)"), (Bound::Debug, "assert(true)")];
    let mut bad = Vec::new();
    for ty in TYPES {
        let (f, t) = probe_type(ty);
        let prog = f.prog.as_ref().unwrap();
        let d = prog.defs();
        for (b, body) in ops {
            let sat = ops::satisfies(&t, *b, &d, true).is_ok();
            let ok = compiles(body, ty);
            // `clone` makes an owner the operation must free: a leak, not
            // an error; nothing else differs.
            if sat != ok {
                bad.push(format!("{ty}: {} says {sat}, the operation {ok}", b.name()));
            }
        }
        // Copy: a value used twice.
        let copies = ops::satisfies(&t, Bound::Copy, &d, true).is_ok();
        let f2 = compile(&format!("{DECLS}fn op(a: {ty}) {{ let b = a; let c = a; }}\nfn main() {{}}\n"));
        if copies == f2.diags.has_errors() {
            bad.push(format!("{ty}: Copy says {copies}, using it twice {}", !f2.diags.has_errors()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `Eq` and `Ord` are `PartialEq` and `PartialOrd` without f64.
#[test]
fn eq_and_ord_exclude_f64() {
    for (ty, eq, ord) in [("i64", true, true), ("f64", false, false), ("String", true, true), ("[2]f64", false, false), ("Point", true, false), ("Option<f64>", false, false)] {
        let (f, t) = probe_type(ty);
        let d = f.prog.as_ref().unwrap().defs();
        assert_eq!(ops::satisfies(&t, Bound::Eq, &d, true).is_ok(), eq, "{ty} Eq");
        assert_eq!(ops::satisfies(&t, Bound::Ord, &d, true).is_ok(), ord, "{ty} Ord");
    }
}

/// Type names: the symbol form has no spaces and tells types apart
/// (one-to-one on a list of types), the shown form is the messages'.
#[test]
fn type_names_both_forms() {
    let tys = ["*const i64", "*i64", "*raw i64", "box i64", "[]const u8", "[]u8", "[]raw u8", "box []u8", "fn(i64) -> i64", "fn(i64)", "(i64, u8)", "(i64,)", "Option<(i64, u8)>", "Point"];
    let mut seen = Vec::new();
    for ty in tys {
        let f = compile(&format!("{DECLS}fn probe(x: {ty}) {{}}\nfn main() {{}}\n"));
        let prog = f.prog.as_ref().unwrap_or_else(|| panic!("{ty}: {}", f.diags.render_all(&f.src)));
        let p = prog.funcs.iter().find(|g| g.name == "probe").unwrap();
        let t = p.locals[p.params[0]].ty.clone();
        let d = prog.defs();
        assert_eq!(type_name(&t, d, Form::Shown), ty);
        let s = type_name(&t, d, Form::Symbol);
        assert!(!s.contains(' '), "{s}");
        assert!(!seen.contains(&s), "{s} twice");
        seen.push(s);
    }
}

/// An instance is made once per argument list (the same id for
/// `Stack<i64>` written twice), a recursive one refers to itself, and a
/// template with its own parameters is itself.
#[test]
fn instances_interned() {
    let f = compile("struct Stack<T> { items: [dyn]T }\nenum Tree<T> { Leaf, Node(box Tree<T>, T) }\nfn a(s: Stack<i64>, t: Tree<i64>) {}\nfn b(s: Stack<i64>, t: Stack<u8>) {}\nfn main() {}\n");
    let prog = f.prog.as_ref().unwrap_or_else(|| panic!("{}", f.diags.render_all(&f.src)));
    let ty = |name: &str, k: usize| {
        let g = prog.funcs.iter().find(|g| g.name == name).unwrap();
        g.locals[g.params[k]].ty.clone()
    };
    assert_eq!(ty("a", 0), ty("b", 0));
    assert_ne!(ty("b", 0), ty("b", 1));
    let Type::Tagged(tree) = ty("a", 1) else { panic!() };
    let node = &prog.enums[tree].variants[1].fields[0];
    assert_eq!(*node, Type::Ptr(Box::new(Type::Tagged(tree)), crate::types::View::Own));
    let tmpl = prog.structs.iter().position(|s| s.name == "Stack").unwrap();
    assert_eq!(prog.structs[tmpl].inst, None);
    assert_eq!(crate::types::struct_instance(tmpl, vec![Type::Param(prog.structs[tmpl].params[0])], prog.defs()), tmpl);
}

/// Instances are made in the order first reached, with symbols made of
/// their parts, and the IR of a generic program is the same each time.
#[test]
fn instance_order_and_symbols() {
    let text = "fn id<T>(x: T) -> T { x }\nstruct P<T> { v: T }\nimpl<T> P<T> { fn get<U: Copy>(self, u: U) -> U { u } }\nfn main() { let a = id(1); let b = id(true); let c = id(2); let p = P { v: 1 }; print(a, b, c, p.get(1.5), \"\\n\"); }\n";
    let f = compile(text);
    let prog = f.prog.as_ref().unwrap_or_else(|| panic!("{}", f.diags.render_all(&f.src)));
    // (Not klc's libraries' `impl`s: milestone I's num.TryFromIntError.)
    let syms: Vec<&str> = prog.funcs.iter().filter_map(|g| g.sym.as_ref().map(|s| s.0.as_str())).filter(|s| !s.contains("num.")).collect();
    assert_eq!(syms, ["\"kl::id<i64>\"", "\"kl::id<bool>\"", "\"kl::P<i64>.get<f64>\""]);
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    let ll = |_: usize| crate::driver::compile_text("t.kl".into(), text.into(), Target::X86_64Linux, Mmio::Mock, false, None, false, &files).unwrap().ll;
    assert_eq!(ll(0), ll(1));
}

/// The built-ins page's "Bounds" group (doc_builtins.rs) names example
/// types that have each bound and some that don't: each is what the
/// bound's predicate says, so the text can't drift from the code.
#[test]
fn bound_docs_examples() {
    let mut bad = Vec::new();
    for b in Bound::ALL {
        let entry = crate::doc_builtins::BUILTINS.iter().find(|x| x.id == format!("bound.{}", b.name())).unwrap_or_else(|| panic!("no entry for {}", b.name()));
        let line = entry.doc.lines().find(|l| l.starts_with("Examples: ")).expect("an examples line");
        let (has, hasnt) = line.split_once(" have it").unwrap();
        let names = |s: &str| s.split('`').skip(1).step_by(2).map(str::to_string).collect::<Vec<_>>();
        for (ty, want) in names(has).into_iter().map(|t| (t, true)).chain(names(hasnt).into_iter().map(|t| (t, false))) {
            let (f, t) = probe_type(&ty);
            let d = f.prog.as_ref().unwrap().defs();
            if ops::satisfies(&t, b, &d, true).is_ok() != want {
                bad.push(format!("{}: {ty} should {}have it", b.name(), if want { "" } else { "not " }));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// tests/run/traits_names (milestone X, planned in W, plan §25.15): every
/// instance of a trait's method, of a provided body and of a generic
/// function across modules has a symbol of its own, named by the trait's
/// module, the trait and the type as written (`Shape<geo.Point>.area`):
/// three types named `Point`, a second trait's method of the same name,
/// and a generic `impl` made at each.
#[test]
fn traits_names_symbols() {
    let main = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run/traits_names/main.kl");
    let c = crate::driver::compile_to_ll(&main, None, Target::X86_64Linux, Mmio::Mock, false, false, false, false).unwrap_or_else(|e| panic!("{e}"));
    let defined: Vec<&str> = c.ll.lines().filter_map(|l| l.strip_prefix("define ")).filter_map(|l| l.split('"').nth(1)).collect();
    for want in [
        "kl.shapes::Shape<Point>.area",
        "kl.shapes::Shape<geo.Point>.area",
        "kl.shapes::Shape<shapes.Point>.area",
        "kl::Named<geo.Point>.area",
        "kl.shapes::Shape<geo.Wrap<Point>>.area",
        "kl.shapes::Shape<geo.Wrap<geo.Point>>.area",
        "kl.shapes::Shape<geo.Wrap<shapes.Point>>.area",
        "kl.shapes::Shape<Point>.describe",
        "kl.shapes::Shape<geo.Point>.describe",
        "kl.shapes::Shape<shapes.Point>.describe",
        "kl.shapes::Shape<geo.Wrap<geo.Point>>.describe",
        "kl.shapes::twice<geo.Wrap<geo.Point>>",
    ] {
        assert_eq!(defined.iter().filter(|d| **d == want).count(), 1, "{want} in {defined:?}");
    }
}

/// A program whose own file is atomic.kl (milestone X's review, NIT 8)
/// hides no library: an ordering of its own enum gets the words it got
/// before milestone X, not "this program's own module `atomic` hides
/// klc's library".
#[test]
fn root_atomic_ordering() {
    let text = "pub enum Ordering { Relaxed, Acquire, Release, AcqRel, SeqCst }\nshared var count: i64 = 0;\nfn main() {\n    count.fetch_add(1, Ordering.Relaxed);\n}\n";
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    let Err(e) = crate::driver::compile_text("prog/atomic.kl".into(), text.into(), Target::X86_64Linux, Mmio::Mock, false, None, false, &files) else { panic!("atomic.kl compiled") };
    assert!(e.contains("the ordering is an `atomic.Ordering`, not Ordering"), "{e}");
    assert!(!e.contains("hides") && !e.contains("rename"), "{e}");
}

/// Milestone I (plan §28.8, ID25): a generic trait's `impl` methods and
/// provided bodies are named with `Self` and the trait's arguments, each
/// instance once (tests/run/gtraits_modules).
#[test]
fn gtraits_names_symbols() {
    let main = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run/gtraits_modules/main.kl");
    let c = crate::driver::compile_to_ll(&main, None, Target::X86_64Linux, Mmio::Mock, false, false, false, false).unwrap_or_else(|e| panic!("{e}"));
    let defined: Vec<&str> = c.ll.lines().filter_map(|l| l.strip_prefix("define ")).filter_map(|l| l.split('"').nth(1)).collect();
    for want in [
        "kl.conv::Scale<i64,i64>.scale",
        "kl.conv::Scale<geo.Pt,i64>.scale",
        "kl.conv::Scale<geo.Pt,unit.Unit>.scale",
        "kl.conv::Scale<geo.Pt,i64>.tag",
        "kl.conv::Scale<geo.Pt,unit.Unit>.tag",
        "kl::twice<geo.Pt>",
        "kl::twice<i64>",
    ] {
        assert_eq!(defined.iter().filter(|d| **d == want).count(), 1, "{want} in {defined:?}");
    }
}

/// Milestone I-b (plan §28.7.4, §28.12): a built-in type's own methods
/// never share a name with a method of the prelude's traits it has, but
/// for `step_by` on ranges, whose call at the top of a `for` is the
/// loop's adapter and elsewhere `Iterator`'s (the one listed exception),
/// and milestone E's `rev` on ranges, the loop's adapter there and
/// elsewhere `DoubleEndedIterator`'s (the second, plan §35.5.3); so a call
/// the program makes on main means what it meant. (E's regions loaded.)
#[test]
fn builtin_method_names_against_the_prelude() {
    use crate::names::builtin_methods;
    use crate::types::{BuiltinStruct, Head, IntTy};
    let f = compile("fn main() {\n    let v: [dyn]i64 = (0..1).collect();\n}\n");
    let prog = f.prog.as_ref().unwrap();
    let d = prog.defs();
    let de = prog.traits.lang.double_ended.expect("E's `DoubleEndedIterator`");
    let range = |k| Type::Struct(prog.structs.range(k, Type::Int(IntTy::I64)));
    let heads = [
        ("range", Head::Range(BuiltinStruct::Range), range(BuiltinStruct::Range)),
        ("inclusive range", Head::Range(BuiltinStruct::RangeInclusive), range(BuiltinStruct::RangeInclusive)),
        ("f64", Head::F64, Type::F64),
        ("i64", Head::Int(IntTy::I64), Type::Int(IntTy::I64)),
        ("bool", Head::Bool, Type::Bool),
    ];
    let it = prog.traits.lang.iterator.expect("the prelude's `Iterator`");
    for (what, head, ty) in heads {
        let own = builtin_methods(head, &ty, &d);
        for (k, td) in prog.traits.defs.iter().enumerate() {
            // The prelude's traits the type has (those without parameters:
            // the conversions' methods are `from`, `into`, ...).
            let t = crate::types::TraitId(k);
            if !td.name.starts_with(crate::modules::PRELUDE) || td.generic() || crate::gtraits::satisfies_inst(&ty, &crate::types::TraitInst::bare(t), &d, false).is_err() {
                continue;
            }
            for m in &td.methods {
                let shared = own.contains(&m.name.as_str());
                let exception = matches!(head, Head::Range(_)) && ((k == it.0 && m.name == "step_by") || (k == de.0 && m.name == "rev"));
                assert!(!shared || exception, "{what}'s built-in `{}` is also `{}.{}`", m.name, td.name, m.name);
                if exception {
                    assert!(shared, "the exception holds");
                }
            }
        }
    }
}

/// Milestone I-b (plan §28.12): a program using none of the new libraries
/// lowers nothing of them: their items are templates and traits, made
/// only when reached (the IR of every recorded program is unchanged, the
/// suite's tests/ir.sums).
#[test]
fn unused_libraries_lower_nothing() {
    let text = "struct P { x: i64 }\nfn main() {\n    var s = 0;\n    for i in 0..4 {\n        s += i;\n    }\n    let xs = [1, 2];\n    for x in xs {\n        s += x;\n    }\n    print(P { x: s }, \"\\n\");\n}\n";
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    let ll = crate::driver::compile_text("t.kl".into(), text.into(), Target::X86_64Linux, Mmio::Mock, false, None, false, &files).map(|c| c.ll).unwrap();
    for w in ["iter.", "Iterator", "Sum", "ops.", "From<"] {
        assert!(!ll.contains(w), "`{w}` in the IR of a program that uses none of it");
    }
}

/// A chain of adapters too deep to instantiate is reported once, not at
/// every further call of the chain (the core review's NIT 2).
#[test]
fn too_deep_chain_reported_once() {
    // (On klc's own stack, as the compiler runs: a debug build's frames
    // are big.)
    std::thread::Builder::new().stack_size(crate::STACK).spawn(too_deep_chain_on_klc_stack).unwrap().join().unwrap();
}

fn too_deep_chain_on_klc_stack() {
    let chain = ".skip(0)".repeat(40);
    let f = compile(&format!("fn main() {{\n    let n = (0..9){chain}.count();\n    let m = (0..9){chain}.count();\n}}\n"));
    let n = f.diags.list.iter().filter(|d| d.msg.contains("nested too deeply")).count();
    assert_eq!(n, 2, "{}", f.diags.render_all(&f.src));
}

/// A method's own `where` chains (IB43) cost linear time: an inherent
/// `impl` of 50 methods with a four-predicate chain and a trait of 600
/// methods each with a two-predicate chain check in well under a second
/// (the third verification's MAJOR 1: 50 methods took minutes, each copy
/// of the shared projections copying every earlier method's copies).
#[test]
fn own_where_chains_are_linear() {
    let mut a = String::from("trait It { type Item; fn nx(var self) -> Option<Self.Item>; }\nstruct W<I> { i: I }\ntrait Src { type A; fn get(self: Self) -> Self.A; }\nimpl<I: Src> W<I> where I.A: It, I.A.Item: It, I.A.Item.Item: It, I.A.Item.Item.Item: Copy {\n");
    for k in 0..50 {
        a.push_str(&format!("    fn m{k}(self: Self) -> i64 {{ {k} }}\n"));
    }
    a.push_str("}\nfn main() {}\n");
    let mut b = String::from("trait It { type Item; fn nx(var self) -> Option<Self.Item>; }\ntrait Tr {\n    type A;\n    fn get(self: Self) -> Self.A;\n");
    for k in 0..600 {
        b.push_str(&format!("    fn m{k}(self: Self) -> i64 where Self.A: It, Self.A.Item: Copy {{ var it = self.get(); match it.nx() {{ Some(v) => {{ let w = v; let z = v; {k} }} None => 0 }} }}\n"));
    }
    b.push_str("}\nfn main() {}\n");
    // (A debug build of klc is some ten times slower.)
    let limit = if cfg!(debug_assertions) { 20.0 } else { 2.0 };
    for (what, text) in [("50 methods, a four-predicate chain", a), ("600 methods, a two-predicate chain", b)] {
        let t = std::time::Instant::now();
        let f = compile(&text);
        let s = t.elapsed().as_secs_f64();
        assert!(!f.diags.has_errors(), "{what}: {}", f.diags.render_all(&f.src));
        assert!(s < limit, "{what}: {s:.2} s");
    }
}

/// Milestone J (plan §30.7, invariant 9): a closure's body is named after
/// its enclosing function (its instance's) or global, numbered within
/// the function or closure directly around it (tests/run/closures_names).
#[test]
fn closures_names_symbols() {
    let main = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run/closures_names/main.kl");
    let c = crate::driver::compile_to_ll(&main, None, Target::X86_64Linux, Mmio::Mock, false, false, false, false).unwrap_or_else(|e| panic!("{e}"));
    let defined: Vec<&str> = c.ll.lines().filter_map(|l| l.strip_prefix("define ")).filter_map(|l| l.split('"').nth(1)).collect();
    let closures: Vec<&str> = defined.iter().copied().filter(|d| d.contains("{closure#")).collect();
    let want = [
        "kl.TWICE.{closure#0}",
        "kl.util.HALF.{closure#0}",
        "kl::Fib.step.{closure#0}",
        "kl.main.{closure#0}",
        "kl.main.{closure#1}",
        "kl.main.{closure#1}.{closure#0}",
        "kl.main.{closure#1}.{closure#1}",
        "kl.util::largest<i64>.{closure#0}",
        "kl.util::largest<u8>.{closure#0}",
        // Generic in nothing: one body for every instance.
        "kl.util::largest<T>.{closure#1}",
    ];
    for w in want {
        assert_eq!(closures.iter().filter(|d| **d == w).count(), 1, "{w} in {closures:?}");
    }
    assert_eq!(closures.len(), want.len(), "{closures:?}");
}
