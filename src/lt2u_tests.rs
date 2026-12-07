//! Unit tests of milestone LT2u (plan §38.37): G1's `Own` records, G3's
//! instance regions (classes, labels, `T: 'a`), G2's checks of the
//! instances given a plain view, and the governing gates (no record, no
//! instance check in a program main compiles).

use crate::driver::{front_end, Front};
use crate::hir::{ExprKind as H, Program};
use crate::modules::Files;
use crate::target::{Mmio, Target};
use crate::types::Type;

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false)
}

fn ok(text: &str) -> Program {
    let f = compile(text);
    match f.prog {
        Some(p) => p,
        None => panic!("{}", f.diags.render_all(&f.src)),
    }
}

/// The errors' messages.
fn errors(text: &str) -> Vec<String> {
    compile(text).diags.list.iter().filter(|d| !d.warning).map(|d| d.msg.clone()).collect()
}

fn func(p: &Program, name: &str) -> usize {
    p.funcs.iter().position(|f| f.name == name && f.inst.is_none()).unwrap_or_else(|| panic!("no `{name}`"))
}

/// The instances of template `name`.
fn insts(p: &Program, name: &str) -> Vec<usize> {
    let g = func(p, name);
    (0..p.funcs.len()).filter(|&i| p.funcs[i].inst.as_ref().is_some_and(|(t, _)| *t == g)).collect()
}

const ID: &str = "fn id<T>(x: T) -> T { x }\n";

/// G1: a call of a program's template given a plain view is an `Own`
/// record, its instance checked (G2) and given its regions (G3); a
/// program main compiles has none of the three.
#[test]
fn own_record_and_instance() {
    let p = ok(&format!("{ID}fn main() {{ let s = format(\"hello\"); let t = id(s[0..2]); print(t, \"\\n\"); }}"));
    assert_eq!(p.admitted.own.len(), 1);
    let is = insts(&p, "id");
    assert_eq!(is.len(), 1);
    assert!(p.own_instances.contains(&is[0]));
    let r = p.regions_of(&p.funcs[is[0]]).expect("the instance's regions");
    assert!(r.by_regions);
    assert_eq!(r.sources(), vec![0]);
    // (Governing: the same template given an `i64`.)
    let q = ok(&format!("{ID}fn main() {{ print(id(5), \"\\n\"); }}"));
    assert!(q.admitted.own.is_empty() && q.own_instances.is_empty() && q.inst_regions.is_empty());
}

/// G3: two type parameters are two classes (`first`'s result routes from
/// `a` only); linked by a bound, one class.
#[test]
fn classes_and_routes() {
    let p = ok("fn first<A, B>(a: A, b: B) -> A { a }\nfn main() { let s = format(\"ab\"); let t = format(\"cd\"); let r = first(s[..], t[..]); drop(t); print(r, \"\\n\"); }");
    let is = insts(&p, "first");
    let r = p.regions_of(&p.funcs[is[0]]).unwrap();
    assert_eq!(r.sources(), vec![0]);
    let src = "trait Mk<A> { fn mk(a: A) -> Self; }\nfn build<A, B: Mk<A>>(a: A) -> B { B.mk(a) }\nfn main() {}";
    let p = ok(src);
    let g = func(&p, "build");
    let c = crate::lt2u::classes(&p, g);
    assert_eq!(c[0], c[1], "A and B share a class through `B: Mk<A>`");
}

/// G3, E3′: a bare `str` at the whole target of a slice is `'static`, so
/// `largest`'s result routes from nothing (w10).
#[test]
fn e3_static_position() {
    let p = ok("fn largest<T: PartialOrd + Copy>(xs: []const T) -> T { var m = xs[0]; for x in xs { if x > m { m = x; } } m }\nfn main() { var ws: [dyn]str = []; ws.push(\"a\"); print(largest(ws[..]), \"\\n\"); }");
    let is = insts(&p, "largest");
    let r = p.regions_of(&p.funcs[is[0]]).unwrap();
    assert!(r.sources().is_empty());
}

/// LD604: `T: 'static` is read for a plain view: a non-static `str` is
/// refused (s24), a literal accepted (c07); with an `i64`, as main.
#[test]
fn t_static() {
    let k = "fn keep<T: 'static + Copy>(x: T) -> T { x }\n";
    assert!(!errors(&format!("{k}fn main() {{ let s = format(\"hi\"); let t = keep(s[..]); print(t, \"\\n\"); }}")).is_empty());
    ok(&format!("{k}fn main() {{ print(keep(\"lit\"), \"\\n\"); }}"));
    let p = ok(&format!("{k}fn main() {{ print(keep(5), \"\\n\"); }}"));
    assert!(p.admitted.own.is_empty());
}

/// LT2u-21 (the final verification's BLOCKER 1): a class reached through
/// a view nested in a parameter by value (a tuple's, an `Option`'s) is
/// own, as E1′ gives a concrete signature; held only inside the target of
/// the parameter's top-level view. So F1 refuses a store through it in
/// the instance (f17, as main refuses the concrete `set<'a>`) and the
/// caller routes one (f08's free).
#[test]
fn nested_view_targets_own() {
    let p = ok("struct L<'a> { s: str }\nfn get<T: Copy>(p: (*const T, i64), o: Option<*const T>, q: *const T) -> i64 { p.1 }\nfn main() { let s = format(\"ab\"); let x = L { s: s[..] }; print(get((&x, 1), Some(&x), &x), \"\\n\"); }");
    let is = insts(&p, "get");
    let r = p.regions_of(&p.funcs[is[0]]).unwrap();
    let t = (r.names.len() - 1) as u32;
    assert!(r.own[0].contains(&t) && !r.held[0].contains(&t), "a tuple's view's target: own");
    assert!(r.own[1].contains(&t) && !r.held[1].contains(&t), "an Option's view's target: own");
    assert!(r.held[2].contains(&t) && !r.own[2].contains(&t), "a top-level view's target: held");
    let set = "struct L<'a> { s: str }\nfn set<T>(p: (*T, i64), v: T) { *p.0 = v; }\n";
    let f08 = errors(&format!("{set}fn main() {{ let long = format(\"long\"); var l = L {{ s: long[..] }}; {{ let short = format(\"hello\"); set((&l, 1), L {{ s: short[0..2] }}); }} print(l.s, \"\\n\"); }}"));
    assert!(f08.iter().any(|e| e.contains("is dropped here")), "{f08:?}");
    let f17 = errors(&format!("{set}fn main() {{ let long = format(\"long\"); var l = L {{ s: long[..] }}; let short = format(\"hello\"); set((&l, 1), L {{ s: short[0..2] }}); print(l.s, \"\\n\"); }}"));
    assert!(f17.iter().any(|e| e.contains("can't store `v` in `*p.0`")), "{f17:?}");
}

/// G2c and G2d: the instance is checked as concrete code: own.rs refuses a
/// parameter's `str` into a `[dyn]str` (s21's `one<str>`); borrow.rs the
/// caller's free (s02).
#[test]
fn instance_checked() {
    let e = errors("fn one<T>(x: T) -> [dyn]T { var v: [dyn]T = []; v.push(x); v }\nfn main() { let s = format(\"hello\"); let v = one(s[0..2]); print(v[0], \"\\n\"); }");
    // (Since LT2x: `v` is a holder, confined to the instance, X7.)
    assert!(e.iter().any(|m| m.contains("can't store this str") || m.contains("`v` may hold views, and it is returned")), "{e:?}");
    let e = errors(&format!("{ID}fn main() {{ let s = format(\"hello\"); let t = id(s[0..2]); drop(s); print(t, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
}

/// G2e (D1): a binding by view, chosen with `T` opaque, of a part holding a
/// plain view is refused (v06's shape).
#[test]
fn bind_by_view_refused() {
    let e = errors("struct P<T> { peeked: Option<T> }\nfn peek<T>(p: *P<T>) -> Option<*const T> { match p.peeked { Some(v) => Some(v), None => None } }\nfn main() { }");
    assert!(e.is_empty(), "{e:?}");
    let src = "fn pick<T>(o: Option<T>) -> i64 { let q = &o; match *q { Some(v) => 1, None => 0 } }\nfn main() { let s = format(\"ab\"); print(pick(Some(s[..])), \"\\n\"); }";
    let e = errors(src);
    assert!(!e.is_empty(), "a view of an `Option<str>` local");
}

/// G8's arm 2: a call into LT2's set inside an instance is recorded (a
/// fresh call id in `Program::admitted`), so R5 and R7 act on it (a01).
#[test]
fn set_call_recorded() {
    let words = "struct Words<'a> { src: str, pos: i64 }\nimpl Iterator for Words {\n    type Item = str;\n    fn next(var self) -> Option<str> { if self.pos >= self.src.len { None } else { let p = self.pos; self.pos += 1; Some(self.src[p..p + 1]) } }\n}\n";
    let p = ok(&format!("{words}fn count_all<I: Iterator>(it: I) -> i64 {{ it.count() }}\nfn main() {{ let t = format(\"ab\"); print(count_all(Words {{ src: t[..], pos: 0 }}), \"\\n\"); }}"));
    let is = insts(&p, "count_all");
    let mut seen = false;
    crate::own::walk_block(&p.funcs[is[0]].body, &mut |e| {
        if let H::Call(.., c) = &e.kind {
            seen |= p.admitted.call(*c);
        }
    }, &mut |_| {});
    assert!(seen, "the instance's `next` call is recorded");
}

/// G5 (LT2u-c, LD613): a call of a template given a plain view flows by
/// its signature into every writable destination (R4's `put<T>`: w08); a
/// source that dies first is refused (s04), even when the body stores
/// nothing (s05, Rust's invariance).
#[test]
fn flows_by_signature() {
    let l = "struct L<'a> { s: str }\n";
    ok(&format!("{l}fn put<T>(v: *[dyn]T, x: T) {{ v.push(x); }}\nfn main() {{ let s = format(\"ab\"); var all: [dyn]L = []; put(&all, L {{ s: s[..] }}); print(all[0].s, \"\\n\"); }}"));
    let e = errors(&format!("{l}fn put<T>(v: *[dyn]T, x: T) {{ v.push(x); }}\nfn main() {{ var all: [dyn]L = []; {{ let s = format(\"ab\"); put(&all, L {{ s: s[..] }}); }} print(all[0].s, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m.contains("dropped here")), "{e:?}");
    let e = errors(&format!("{l}fn noput<T>(v: *[dyn]T, x: T) -> i64 {{ v.len }}\nfn main() {{ var all: [dyn]L = []; all.push(L {{ s: \"st\" }}); {{ let s = format(\"ab\"); print(noput(&all, L {{ s: s[..] }}), \"\\n\"); }} print(all[0].s, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m.contains("dropped here")), "{e:?}");
}

/// G6 (LT2u-c): a function value of a template given a plain view routes
/// by LD36 (w10, s06); one with a writable destination is refused (u_c08).
#[test]
fn function_values() {
    ok(&format!("{ID}fn main() {{ let f = id.<str>; let s = format(\"hello\"); print(f(s[0..2]), \"\\n\"); }}"));
    let e = errors(&format!("{ID}fn main() {{ let f = id.<str>; let s = format(\"hello\"); let t = f(s[0..2]); drop(s); print(t, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
    let e = errors("struct L<'a> { s: str }\nfn put<T>(v: *[dyn]T, x: T) { v.push(x); }\nfn main() { let f = put.<L>; var a: [dyn]L = []; f(&a, L { s: \"a\" }); }");
    assert!(e.iter().any(|m| m.contains("can't be a function value")), "{e:?}");
    // (The value's instance is checked: G2's `own_instances`.)
    let p = ok(&format!("{ID}fn main() {{ let f = id.<str>; print(f(\"a\"), \"\\n\"); }}"));
    assert_eq!(p.own_instances.len(), 1);
    assert_eq!(p.admitted.own_values.len(), 1);
}

/// G4 (LT2u-b): a program's generic struct or enum instance given a plain
/// view at an admission is a view struct (enum); with an `i64`, it isn't.
#[test]
fn marked_instances() {
    let p = ok("struct Pair<T> { a: T, b: T }\nenum Opt<T> { No, Yes(T) }\nfn main() { let s = format(\"ab\"); let p: Pair<str> = Pair { a: s[..], b: s[..] }; let o = Opt.Yes(s[..]); match o { Opt.Yes(x) => print(x, p.a, \"\\n\"), Opt.No => {} } let q = Pair { a: 1, b: 2 }; print(q.a, \"\\n\"); }");
    let d = p.defs();
    let marked: Vec<String> = (0..p.structs.len()).filter(|&i| p.structs.is_views(i) && p.structs[i].inst.is_some()).map(|i| p.structs[i].name.clone()).collect();
    assert_eq!(marked, vec!["Pair<str>".to_string()]);
    assert!((0..p.enums.len()).any(|i| p.enums.is_views(i) && p.enums[i].inst.is_some()));
    // (`Pair<i64>` isn't marked, nor does it hold anything marked.)
    let q = (0..p.structs.len()).find(|&i| p.structs[i].name == "Pair<i64>").expect("Pair<i64>");
    assert!(!crate::lt2u::holds_marked(&Type::Struct(q), &d));
}

/// G4: a marked instance as a plain struct's field is refused (V-b1's
/// rule); as a view struct's, accepted; a free after it is refused.
#[test]
fn marked_instance_fields() {
    let e = errors("struct Pair<T> { a: T, b: T }\nstruct Foo { p: Pair<str> }\nfn main() { }");
    assert!(e.iter().any(|m| m.contains("can't be a view (Pair<str>)")), "{e:?}");
    let e = errors("struct Pair<T> { a: T, b: T }\nstruct Foo<'a> { p: Pair<str> }\nfn main() { let s = format(\"ab\"); let f = Foo { p: Pair { a: s[..], b: s[..] } }; drop(s); print(f.p.a, \"\\n\"); }");
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
}

/// G4 + VB33: drop glue of a marked instance holding a `Drop` view struct
/// is a use (core.md B6, b07).
#[test]
fn marked_drop_is_use() {
    let e = errors("struct D<'a> { s: str }\nimpl Drop for D { fn drop(var self) { print(self.s, \"\\n\"); } }\nstruct Wrap<T> { v: T }\nfn wrap<T>(x: T) -> Wrap<T> { Wrap { v: x } }\nfn main() { let s = format(\"hello\"); let w = wrap(D { s: s[0..2] }); drop(s); }");
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
}

/// B1 of the built review: an instance of a program's template given a
/// plain view is G2-checked however mono reaches it: drop glue, the
/// lowering's `==`, `print` and `format` (v2o, v2g, v2h, v2q); with an
/// `i64`, nothing is.
#[test]
fn every_route_checked() {
    let w = "struct Wrap<T> { v: T }\n";
    let bodies = [
        "impl<T> Drop for Wrap<T> { fn drop(var self) { let r: *const T = &self.v; } }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; print(w.v, \"\\n\"); }",
        "impl<T> PartialEq for Wrap<T> { fn eq(self, o: *const Wrap<T>) -> bool { let r: *const T = &self.v; true } }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; print(w == w, \"\\n\"); }",
        "impl<T> Display for Wrap<T> { fn fmt(self, f: *Formatter) { let r: *const T = &self.v; } }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; print(w, \"\\n\"); }",
        "impl<T> Display for Wrap<T> { fn fmt(self, f: *Formatter) { let r: *const T = &self.v; } }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; let t = format(w); print(t, \"\\n\"); }",
    ];
    for b in bodies {
        let e = errors(&format!("{w}{b}"));
        assert!(e.iter().any(|m| m.contains("G2e")), "{b}: {e:?}");
        // (Governing: the same at `i64`, no instance checked.)
        let p = ok(&format!("{w}{}", b.replace("let s = format(\"hello\"); ", "").replace("s[0..2]", "5")));
        assert!(p.own_instances.is_empty(), "{b}");
    }
}

/// B1: a program's template a main-shaped program reaches with an owning
/// iterator of `str`s (r_g05: `mk<I: Iterator>` at `I = IntoIter<str>`)
/// isn't LT2u's: no instance checked, nothing refused by the default.
#[test]
fn main_routes_kept() {
    let p = ok("struct Mine<I, T> { it: I, last: T }\nfn mk<I: Iterator>(it: I) -> Mine<I, I.Item> { var it = it; let x = it.next().unwrap(); Mine { it: it, last: x } }\nvar keep: [dyn]str = [];\nfn main() { var v: [dyn]str = []; v.push(\"a\"); let m = mk(v.into_iter()); keep.push(m.last); print(keep[0], \"\\n\"); }");
    assert!(p.own_instances.is_empty() && p.admitted.own.is_empty());
}

/// MAJOR 1: G1's type site covers the literal's own type arguments only: a
/// `dyn` coercion in a field keeps LD415's refusal (k02); a nested literal
/// is accepted, both instances marked (w07).
#[test]
fn literal_site_scope() {
    let e = errors("struct Wrap<T> { v: T }\ntrait Show { fn show(self) -> i64; }\nimpl<T: Display> Show for Wrap<T> { fn show(self) -> i64 { 1 } }\nstruct H<X> { d: X }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: s[0..2] }; let h = H { d: (&w as *const dyn Show).show() }; print(h.d, \"\\n\"); }");
    assert!(e.iter().any(|m| m.contains("`str` is a view")), "{e:?}");
    let p = ok("struct Wrap<T> { v: T }\nfn main() { let s = format(\"hello\"); let w = Wrap { v: Wrap { v: s[0..2] } }; print(w.v.v, \"\\n\"); }");
    let marked: Vec<String> = (0..p.structs.len()).filter(|&i| p.structs.lt2u_marked(i)).map(|i| p.structs[i].name.clone()).collect();
    assert_eq!(marked.len(), 2, "{marked:?}");
}

/// B2: marking an instance marks the instances its fields and payloads
/// hold (`Outer<D>`'s `Wrap<D>`), so one taken out of it is a view struct
/// whose drop is a use (m01, m04).
#[test]
fn field_instances_marked() {
    let pre = "#[allow(all_zero_drop)]\nstruct D<'a> { s: str }\nimpl Drop for D { fn drop(var self) { print(self.s, \"\\n\"); } }\nstruct Wrap<T> { v: T }\n";
    let e = errors(&format!("{pre}struct Outer<T> {{ w: Wrap<T> }}\nfn mk<T>(x: T) -> Outer<T> {{ let w = Wrap {{ v: x }}; Outer {{ w: w }} }}\nfn main() {{ let s = format(\"hello\"); let o = mk(D {{ s: s[0..2] }}); let w = o.w; drop(s); }}"));
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
    let e = errors(&format!("{pre}enum E<T> {{ No, Yes(Wrap<T>) }}\nfn mk<T>(x: T) -> E<T> {{ E.Yes(Wrap {{ v: x }}) }}\nfn main() {{ let s = format(\"hello\"); let o = mk(D {{ s: s[0..2] }}); match o {{ E.Yes(w) => {{ drop(s); }} E.No => {{}} }} }}"));
    assert!(e.iter().any(|m| m.contains("cannot move `s`")), "{e:?}");
    let p = ok(&format!("{pre}struct Outer<T> {{ w: Wrap<T> }}\nfn mk<T>(x: T) -> Outer<T> {{ Outer {{ w: Wrap {{ v: x }} }} }}\nfn main() {{ let s = format(\"hello\"); let o = mk(D {{ s: s[0..2] }}); print(o.w.v.s, \"\\n\"); }}"));
    let marked: Vec<String> = (0..p.structs.len()).filter(|&i| p.structs.lt2u_marked(i)).map(|i| p.structs[i].name.clone()).collect();
    assert!(marked.iter().any(|n| n.starts_with("Wrap<")) && marked.iter().any(|n| n.starts_with("Outer<")), "{marked:?}");
}

/// G2a's `fn` types (MINOR 4 of the built review): a function type taking
/// or returning a plain view, in an instance, is refused (fail closed); at
/// `i64` it isn't.
#[test]
fn fn_types_refused() {
    let src = "fn ap<T>(x: T, f: fn(T) -> i64) -> i64 { f(x) }\nfn len(s: str) -> i64 { s.len }\nfn main() { let s = format(\"hi\"); print(ap(s[..], len), \"\\n\"); }";
    let e = errors(src);
    assert!(e.iter().any(|m| m.contains("a function type in a template given a plain view")), "{e:?}");
    ok("fn ap<T>(x: T, f: fn(T) -> i64) -> i64 { f(x) }\nfn dbl(n: i64) -> i64 { n * 2 }\nfn main() { print(ap(4, dbl), \"\\n\"); }");
}

/// G2b's rows (MINOR 6 of the built review): each gated kind at `T = str`
/// is refused in an instance as in concrete code; `free` of an owner of
/// `str`s and a `*const dyn` of a marked view struct stand, as there.
#[test]
fn g2b_rows() {
    let refused = [
        ("fn grab<T>(v: *[dyn]T) -> T { take(&v[0]) }\nfn main() { var v: [dyn]str = []; append(&v, \"x\"); print(grab(&v), \"\\n\"); }", "`take` can't empty"),
        ("fn mk<T>(x: T) -> i64 { let b = alloc([]T, 3); b.len }\nfn main() { let s = format(\"hi\"); print(mk(s[..]), \"\\n\"); }", "`alloc` can't make"),
        ("fn raw<T>(p: *const T) -> *raw T { p as *raw T }\nfn main() { var v: [dyn]str = []; append(&v, \"x\"); let r = raw(&v[0]); print(1, \"\\n\"); }", "a raw pointer can't"),
        ("fn boxit<T>(x: T) -> i64 { let b = box x; 1 }\nfn main() { let s = format(\"hi\"); print(boxit(s[..]), \"\\n\"); }", "a `box` can't keep"),
        ("struct Rest<'a> { s: str }\ntrait Show { fn show(self) -> i64; }\nimpl Show for Rest { fn show(self) -> i64 { self.s.len } }\nfn keep<T: Show>(x: T) -> box dyn Show { box x }\nfn main() { let t = format(\"abc\"); let b = keep(Rest { s: t[..] }); print(b.show(), \"\\n\"); }", "can't keep"),
    ];
    for (src, want) in refused {
        let e = errors(src);
        assert!(e.iter().any(|m| m.contains(want)), "{src}: {e:?}");
    }
    ok("fn fr<T>(v: [dyn]T) -> i64 { let n = v.len; free(v); n }\nfn main() { var v: [dyn]str = []; append(&v, \"x\"); print(fr(v), \"\\n\"); }");
    ok("struct Wrap<T> { v: T }\ntrait Show { fn show(self) -> i64; }\nimpl<T> Show for Wrap<T> { fn show(self) -> i64 { 1 } }\nfn sh<T>(x: T) -> i64 { let w = Wrap { v: x }; let d: *const dyn Show = &w; d.show() }\nfn main() { let s = format(\"hi\"); print(sh(s[..]), \"\\n\"); }");
}

/// LD636: a program's `Iterator` instance reached only through klc's
/// library (an adapter's `next`) is G2-checked and stores through its lone
/// `var self` only; klc's library calls no other method of a program's
/// with a writable view parameter (`next`, `from_iter`, `clone`), so the
/// refusal arm is reached by no program yet.
#[test]
fn lt2_reached_instances() {
    let p = ok("struct Two<T> { a: T, b: T, i: i64 }\nimpl<T: Copy> Iterator for Two<T> { type Item = T; fn next(var self) -> Option<T> { self.i += 1; if self.i == 1 { Some(self.a) } else if self.i == 2 { Some(self.b) } else { None } } }\nfn main() { let s = format(\"ab\"); let t = Two { a: s[0..1], b: s[1..2], i: 0 }; let n = t.map(|x| x.len).count(); print(n, \"\\n\"); }");
    assert!(!p.own_instances.is_empty());
}

/// Governing gates for written types: a program main compiles marks
/// nothing and checks no instance, a written generic type at `i64`
/// included.
#[test]
fn no_mark_in_main_shapes() {
    let p = ok("struct Pair<T> { a: T, b: T }\nfn first<T: Copy>(p: Pair<T>) -> T { p.a }\nfn main() { let p: Pair<i64> = Pair { a: 1, b: 2 }; let q: [2]Pair<i64> = [p, p]; print(first(q[1]), \"\\n\"); }");
    assert!((0..p.structs.len()).all(|i| !p.structs.lt2u_marked(i)));
    assert!((0..p.enums.len()).all(|i| !p.enums.lt2u_marked(i)));
    assert!(p.own_instances.is_empty() && p.admitted.own.is_empty() && p.admitted.own_values.is_empty());
}

/// MINOR 5 of the built review: `Shapes::node` (src/lt2u.rs) re-reads
/// check.rs's view gates for instances rather than calling them. This
/// tripwire fingerprints the lines of the gate files that test a view
/// (`view_like`, `view_struct`, `lts_owner`, ...): a changed gate there
/// fails here, so whoever changes it revisits `Shapes::node`, `formable`
/// and §38.37.16's table, then records the new fingerprint.
#[test]
fn gate_sites_tripwire() {
    const KEYS: [&str; 9] = ["view_like(", "view_struct(", "lts_owner(", "held_target(", "holds_held(", "view_instance(", "is_view()", "closure_held(", "lts_elem("];
    // (Every file of the checker with a line that tests a view, NIT 3 of
    // the fix round 1 check; the loop below fails on one not listed. And
    // the checker's other gates §38.37.16's table cites, MINOR 3 of the
    // final verification: names.rs's (`type_arg_ok`, the written types'
    // rules `formable` mirrors, the mixed rule), names/traits.rs's (a
    // closure returning a view) and mono_dyn.rs's (invariant 3). own.rs,
    // borrow.rs and loans.rs run on the instances unchanged: no mirror.)
    let files: [(&str, &str, usize, u64); 17] = [
        ("names.rs", include_str!("names.rs"), 34, 0x12ce_c4cf_8722_46af),
        ("names/traits.rs", include_str!("names/traits.rs"), 4, 0x870f_7728_7603_b2e7),
        ("mono_dyn.rs", include_str!("mono_dyn.rs"), 3, 0xcccb_38e6_030b_0d03),
        ("check.rs", include_str!("check.rs"), 32, 0xd3c0_2196_f733_a0a0),
        ("check/callonly.rs", include_str!("check/callonly.rs"), 3, 0x9e38_ce52_093e_6f43),
        ("check/closures.rs", include_str!("check/closures.rs"), 10, 0xc291_f5ff_5e09_71ac),
        ("check/combinators.rs", include_str!("check/combinators.rs"), 1, 0xc7dd_addd_8ae3_aa28),
        ("check/dyn_.rs", include_str!("check/dyn_.rs"), 10, 0x5e83_574b_580f_d707),
        ("check/dyn_methods.rs", include_str!("check/dyn_methods.rs"), 2, 0xebc6_1658_184f_b20a),
        ("check/generic.rs", include_str!("check/generic.rs"), 4, 0x4cd5_6a0e_f786_989e),
        ("check/iter_for.rs", include_str!("check/iter_for.rs"), 2, 0x8651_f072_f001_8955),
        ("check/ops.rs", include_str!("check/ops.rs"), 2, 0x3249_ced5_3f1a_3882),
        ("check/option.rs", include_str!("check/option.rs"), 2, 0x5748_5026_e10f_ac96),
        ("check/plainargs.rs", include_str!("check/plainargs.rs"), 12, 0xfde1_a234_025e_8f44),
        ("check/traits.rs", include_str!("check/traits.rs"), 1, 0xf049_8697_7d20_00bd),
        ("check/f8walk.rs", include_str!("check/f8walk.rs"), 1, 0xaeeb_26c5_e235_b820),
        ("check/viewparams.rs", include_str!("check/viewparams.rs"), 6, 0x26d8_d7ff_c32d_36d7),
    ];
    for (name, text, n, h) in files {
        let lines: Vec<&str> = text.split('\n').filter(|l| KEYS.iter().any(|k| l.contains(k))).map(str::trim).collect();
        let mut x: u64 = 0xcbf2_9ce4_8422_2325;
        for b in lines.join("\n").bytes() {
            x ^= u64::from(b);
            x = x.wrapping_mul(0x0100_0000_01b3);
        }
        assert!(lines.len() == n && x == h, "a view gate in src/{name} changed ({} lines, {x:#x}): revisit src/lt2u.rs's `Shapes::node` and `formable` and plan §38.37.16's table for instances given a plain view, then record the new count and fingerprint here", lines.len());
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/check");
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let name = format!("check/{}", p.file_name().unwrap().to_string_lossy());
        if !name.ends_with(".rs") || name.ends_with("_tests.rs") || files.iter().any(|f| f.0 == name) {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.split('\n').any(|l| KEYS.iter().any(|k| l.contains(k))), "src/{name} tests a view and isn't fingerprinted here: add it (and check its gates against `Shapes::node` and `formable`)");
    }
}

/// MAJOR 2 of the fix round 1 check: a recursive generic type holding
/// views (a list or tree of strs, a generic view struct holding itself)
/// overflowed klc's stack (types.rs: `view_targets_in` → `lts_elem` →
/// `held_closures` → `view_like` → `view_targets`). `lts_elem` now answers
/// an instance first, and the type is refused, fail closed, at its
/// declaration; the same shapes holding no view, and a recursive view
/// struct that isn't generic, are kept.
#[test]
fn recursive_views_refused() {
    let progs = [
        "struct List<T> { v: T, next: Option<box List<T>> }\nfn main() { let s = format(\"hello\"); let l = List { v: s[0..2], next: None }; print(l.v, \"\\n\"); }",
        "struct List<T> { next: Option<box List<T>>, v: T }\nfn len1<T>(x: T) -> i64 { let l = List { next: None, v: x }; 1 }\nfn main() { let s = format(\"hello\"); print(len1(s[0..2]), \"\\n\"); }",
        "struct Tree<T> { v: T, kids: [dyn]Tree<T> }\nfn main() { let s = format(\"hello\"); let t = Tree { v: s[0..2], kids: [] }; print(t.v, \"\\n\"); }",
        "enum L<T> { Nil, Cons(T, box L<T>) }\nfn main() { let s = format(\"hello\"); let l = L.Cons(s[0..2], box L.Nil); match l { L.Cons(x, _) => print(x, \"\\n\"), L.Nil => {} } }",
        "struct A<T> { v: T, b: Option<box B<T>> }\nstruct B<T> { w: T, a: Option<box A<T>> }\nfn main() { let s = format(\"hello\"); let x = A { v: s[0..2], b: None }; print(x.v, \"\\n\"); }",
        "struct L<'a, T> { s: str, v: T, kids: [dyn]L<T> }\nfn main() { let l: L<i64> = L { s: \"a\", v: 1, kids: [] }; print(l.s, \"\\n\"); }",
    ];
    for p in progs {
        let e = errors(p);
        assert!(e.iter().any(|m| m.starts_with("not yet: `") && m.contains("holds itself (in `") && m.contains("recursive generic type")), "{p}\n{e:?}");
    }
    ok("struct List<T> { v: T, next: Option<box List<T>> }\nfn main() { let l = List { v: 1, next: Some(box List { v: 2, next: None }) }; print(l.v, \"\\n\"); }");
    ok("struct L<'a, T> { s: str, v: T, kids: [dyn]L<T> }\nfn main() { print(\"x\\n\"); }");
    ok("struct M<'a> { s: str, next: Option<box M> }\nfn main() { let s = format(\"hello\"); let m = M { s: s[0..2], next: Some(box M { s: s[1..3], next: None }) }; print(m.s, \"\\n\"); }");
}

/// G2a at G1's literal site (found with fix round 1's MAJOR 2): a literal
/// of a type LT2u marks forms its fields there, so `kids: [dyn]W<T>` at
/// `T = str`, formed empty and then pushed to, is refused as an instance's
/// would be; the same type at `i64` is kept.
#[test]
fn literal_site_g2a() {
    let decl = "struct W<T> { v: T }\nstruct H<T> { v: T, kids: [dyn]W<T> }\n";
    let e = errors(&format!("{decl}fn main() {{ let s = format(\"hello\"); var t = H {{ v: s[0..2], kids: [] }}; t.kids.push(W {{ v: s[1..3] }}); print(t.kids[0].v, \"\\n\"); }}"));
    assert!(e.iter().any(|m| m == "an owner's elements can't be views klc doesn't follow (W<str>)"), "{e:?}");
    ok(&format!("{decl}fn main() {{ var t = H {{ v: 1, kids: [] }}; t.kids.push(W {{ v: 2 }}); print(t.kids[0].v, \"\\n\"); }}"));
}

/// BLOCKER 3 of the fix round 2 check and MINOR 9 of round 3's: every
/// walk over a type that LT2u added or relies on is exact for any type, at
/// any depth, with no limit (a walk that can meet a type again walks each
/// type once). Each walk is driven past the old depth 16 and the round 2
/// cap of 256, both ways: an answer that holds a view is found, a type that
/// holds none isn't judged to; and the walks that may meet a type again
/// visit each type once.
mod deep_types {
    use super::*;
    use crate::types::{self, Builtin, Defs, View};

    const PROG: &str = "#[allow(all_zero_drop)]\nstruct D { n: i64 }\nimpl Drop for D { fn drop(var self) { } }\nstruct W<T> { v: T }\nfn main() { let s = format(\"hello\"); let w = W { v: s[0..2] }; print(w.v, \"\\n\"); }";
    /// Past round 2's cap (256).
    const N: usize = 300;

    /// klc checks on a thread with a big stack (main.rs); so do these,
    /// whose types are nested 300 deep.
    fn big(f: impl FnOnce() + Send + 'static) {
        let h = std::thread::Builder::new().stack_size(crate::STACK).spawn(f).unwrap();
        if let Err(e) = h.join() {
            std::panic::resume_unwind(e);
        }
    }

    fn i64t() -> Type {
        Type::Int(types::IntTy::I64)
    }
    fn wty(p: &Program) -> Type {
        let id = p.structs.iter().position(|s| s.name.starts_with("W<") && p.structs.lt2u_marked(p.structs.iter().position(|x| std::ptr::eq(x, s)).unwrap())).expect("W<str>, marked");
        Type::Struct(id)
    }
    fn dty(p: &Program) -> Type {
        Type::Struct(p.structs.iter().position(|s| s.name == "D").unwrap())
    }
    fn nest(t: Type, n: usize, f: &dyn Fn(Type) -> Type) -> Type {
        (0..n).fold(t, |x, _| f(x))
    }
    fn dyns(t: Type, n: usize) -> Type {
        nest(t, n, &|x| Type::Dyn(Box::new(x)))
    }
    fn cptrs(t: Type, n: usize) -> Type {
        nest(t, n, &|x| Type::Ptr(Box::new(x), View::Const))
    }
    fn tuples(p: &Program, t: Type, n: usize) -> Type {
        nest(t, n, &|x| Type::Struct(p.structs.tuple(vec![x, i64t()], &p.enums, &p.params)))
    }
    fn options(p: &Program, t: Type, n: usize) -> Type {
        nest(t, n, &|x| Type::Tagged(p.enums.intern(Builtin::Option, vec![x], &p.structs, &p.params)))
    }
    fn d(p: &Program) -> Defs<'_> {
        p.defs()
    }

    #[test]
    fn formable_deep() { big(|| {
        let p = ok(PROG);
        assert_eq!(crate::lt2u::formable(&dyns(i64t(), N), &d(&p)), None);
        assert_eq!(crate::lt2u::formable(&options(&p, Type::Str, N), &d(&p)), None);
        // (Fix round 2's d17c: 17 levels around a marked `W<str>`; and 300.)
        for n in [17, N] {
            let why = crate::lt2u::formable(&dyns(wty(&p), n), &d(&p));
            assert!(why.as_ref().is_some_and(|w| w.starts_with("an owner's elements can't be views")), "{why:?}");
        }
    });
    }

    #[test]
    fn structural_lt2u_walks_deep() { big(|| {
        let p = ok(PROG);
        assert_eq!(crate::lt2u::holds_unmarked_instance(&dyns(i64t(), N), &d(&p)), None);
        assert!(!crate::lt2u::holds_marked(&dyns(i64t(), N), &d(&p)));
        assert!(crate::lt2u::holds_marked(&dyns(wty(&p), N), &d(&p)));
        crate::lt2u::mark(&dyns(i64t(), N), &d(&p));
        let mut ps = Vec::new();
        crate::lt2u::params_in(&p, &dyns(i64t(), N), &mut ps);
        assert!(ps.is_empty());
        let mut occ = Vec::new();
        crate::lt2u::occurrences(&p, &dyns(i64t(), N), crate::lt2u::Ctx::Own, true, &|_| None, &mut occ);
        assert!(occ.is_empty());
    });
    }

    #[test]
    fn writable_dest_deep() { big(|| {
        let p = ok(PROG);
        assert!(!crate::lt2u::writable_dest(&dyns(i64t(), N), &d(&p)));
        assert!(crate::lt2u::writable_dest(&dyns(Type::Ptr(Box::new(i64t()), View::Mut), N), &d(&p)));
    });
    }

    #[test]
    fn view_walks_deep() { big(|| {
        let p = ok(PROG);
        let mut cs = Vec::new();
        types::held_closures(&cptrs(i64t(), N), &d(&p), &mut cs);
        assert!(cs.is_empty());
        assert!(!types::holds_view_instance(&cptrs(i64t(), N), &d(&p)));
        assert!(types::holds_view_instance(&options(&p, wty(&p), N), &d(&p)));
        let deep = tuples(&p, i64t(), N);
        assert!(!types::holds_held(&deep, &d(&p)));
        assert!(!types::holds_view_struct(&deep, &d(&p)));
        assert!(!types::holds_writable(&deep, &d(&p)));
        assert!(!types::owning_view_value(&tuples(&p, Type::Dyn(Box::new(i64t())), N), &d(&p)));
        assert!(types::holds_view_struct(&tuples(&p, wty(&p), N), &d(&p)));
        assert!(types::holds_held(&tuples(&p, wty(&p), N), &d(&p)));
        assert!(types::holds_writable(&tuples(&p, Type::Ptr(Box::new(i64t()), View::Mut), N), &d(&p)));
        assert!(types::borrowing_iters_all(&dyns(i64t(), N), &d(&p)).is_empty());
    });
    }

    #[test]
    fn drop_walks_have_no_size_limit() { big(|| {
        // (`drop_runs_code` and plainargs' `drop_code` stop only at a type
        // already walked: a `Drop` 80 tuples deep is found, where the old
        // 64-type limit said no.)
        let p = ok(PROG);
        let deep = tuples(&p, dty(&p), 80);
        assert!(types::drop_runs_code(&deep, &d(&p)));
        assert!(crate::check::plainargs::drop_code(&deep, &d(&p)));
    });
    }

    #[test]
    fn plainargs_walks_deep() { big(|| {
        let p = ok(PROG);
        assert!(!crate::check::plainargs::pva_writable(&cptrs(Type::Str, N), &d(&p)));
        assert!(crate::check::plainargs::pva_writable(&cptrs(Type::Ptr(Box::new(i64t()), View::Mut), N), &d(&p)));
        assert_eq!(crate::check::plainargs::hidden_owner(&options(&p, i64t(), N), &d(&p)), None);
        assert!(crate::check::plainargs::hidden_owner(&options(&p, Type::Dyn(Box::new(wty(&p))), N), &d(&p)).is_some());
    });
    }

    /// The walks that may meet a type again walk each type once: a struct
    /// whose two fields are of the struct before it, 30 deep (2^30 leaves,
    /// 31 types), is judged at once by those that enter every field.
    /// (Others ask on the way tests of main's, `view_like` for one, that
    /// walk such a type leaf by leaf, as in main.)
    #[test]
    fn walks_visit_each_type_once() { big(|| {
        let mut src = String::from("struct S0 { a: i64, b: i64 }\n");
        for k in 1..=30 {
            src.push_str(&format!("struct S{k} {{ a: S{j}, b: S{j} }}\n", j = k - 1));
        }
        src.push_str("fn main() { }\n");
        let p = ok(&src);
        let s = Type::Struct(p.structs.iter().position(|x| x.name == "S30").unwrap());
        assert!(!crate::lt2u::writable_dest(&s, &d(&p)));
        assert!(!crate::check::plainargs::pva_writable(&s, &d(&p)));
    });
    }

    /// A program whose `H<str>` holds a `[dyn]` 300 deep around a marked
    /// `W<str>`: refused for its own reason, past round 2's cap.
    #[test]
    fn a_deep_program_is_refused_for_its_reason() { big(|| {
        let ty = format!("{}W<T>", "[dyn]".repeat(N));
        let e = errors(&format!("struct W<T> {{ v: T }}\nstruct H<T> {{ v: T, k: {ty} }}\nfn main() {{ let w0 = W {{ v: \"a\" }}; let s = format(\"hello\"); var t = H {{ v: s[0..2], k: [] }}; print(t.v, w0.v, \"\\n\"); }}"));
        assert!(e.iter().any(|m| m.contains("an owner's elements can't be views klc doesn't follow")), "{e:?}");
        assert!(!e.iter().any(|m| m.contains("nested this deep")), "{e:?}");
    });
    }
}
