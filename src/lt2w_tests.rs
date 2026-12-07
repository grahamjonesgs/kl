//! Unit tests of milestone LT2w-a (plan §38.38): writable plain views
//! through klc's audited adapters. `W_SET` against klc's library as loaded
//! (each row a function, its W parameters iterator parameters but LD670's
//! item), the audit codes read from the bodies, W1's source rule with
//! LD670's item and LD671's trait objects, W2's elements, W3's owners,
//! W4's read-only R9, the backstop's tier and LD660's helps.

use crate::check::plainargs as pa;
use crate::driver::{front_end, Front};
use crate::hir::{ExprKind as H, Program, Stmt};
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

/// The errors' rendered texts (messages, notes and helps).
fn rendered(text: &str) -> String {
    let f = compile(text);
    f.diags.render_all(&f.src)
}

fn accepted(text: &str) {
    let r = rendered(text);
    assert!(!r.contains("error"), "expected no error, got\n{r}\n{text}");
}

fn refused(text: &str, part: &str) {
    let r = rendered(text);
    assert!(r.contains(part), "expected an error with {part:?}, got\n{r}\n{text}");
}

/// A program that loads every region of klc's library, `iter_mut()` too.
const ALL: &str = "fn main() {
    var v: [dyn]i64 = (0..3).map(|x| x).collect();
    let n = v.iter().count();
    for x in v.iter_mut() { *x += n; }
    print(v[0], \"\\n\");
}
";

const V: &str = "var v: [dyn]i64 = [];\n    v.push(3); v.push(4); v.push(7);\n";

fn main_of(body: &str) -> String {
    format!("fn main() {{\n    {V}    {body}\n}}\n")
}

/// The template functions of `p` by their set identity.
fn by_identity(p: &Program) -> Vec<(usize, String)> {
    let d = p.defs();
    (0..p.funcs.len())
        .filter(|&i| p.funcs[i].inst.is_none() && !p.funcs[i].name.contains("{closure#"))
        .filter_map(|i| pa::identity(&p.funcs[i].name, &d).map(|id| (i, id)))
        .collect()
}

/// Each `W_SET` row names one function of klc's library; each W parameter
/// is an iterator parameter (`Self` of `Iterator` or `DoubleEndedIterator`,
/// or a parameter bounded by one), but LD670's `Peekable::next`'s `T`.
#[test]
fn w_set_rows() {
    let p = ok(ALL);
    let found = by_identity(&p);
    let lang = &p.traits.lang;
    let iters = [lang.iterator, lang.double_ended];
    for (k, ps, _) in pa::W_SET {
        let fs: Vec<usize> = found.iter().filter(|(_, id)| id == k).map(|(i, _)| *i).collect();
        assert_eq!(fs.len(), 1, "{k}: {} functions", fs.len());
        let f = &p.funcs[fs[0]];
        for q in *ps {
            let Some(&pid) = f.tparams.iter().find(|&&t| p.params[t].name == *q) else { panic!("{k} has no parameter {q}") };
            let pd = &p.params[pid];
            let iterator = matches!(pd.of, crate::types::ParamOf::Trait(t) if iters.contains(&Some(t))) || pd.insts.iter().any(|ti| iters.contains(&Some(ti.trait_)));
            let item = (*k, *q) == ("$prelude.Iterator for $iter.Peekable::next", "T");
            assert!(iterator || item, "{k}'s {q} is no iterator parameter");
            assert!(!(iterator && item), "{k}'s {q}");
        }
    }
}

/// The audit codes, from the bodies (plan §38.38.11): every write of a
/// W_SET function is to its own locals or to its receiver's own fields
/// (`self.f`), never through an index or another view; `IterMut::next`
/// (M) writes only `self.s`, never through it (fact 1); a K function calls
/// nothing generic.
#[test]
fn w_audit() {
    let p = ok(ALL);
    let found = by_identity(&p);
    for (k, _, code) in pa::W_SET {
        let Some(&(i, _)) = found.iter().find(|(_, id)| id == k) else { continue };
        let f = &p.funcs[i];
        let recv = f.params.first().copied();
        crate::own::walk_block(&f.body, &mut |e| {
            if *code == 'K'
                && let H::Call(g, ts, _, _) = &e.kind
            {
                assert!(ts.is_empty() || p.funcs[*g].name.contains("{closure#"), "{k} (K) calls {}", p.funcs[*g].name);
            }
        }, &mut |s| {
            let (Stmt::Assign(pl, _, _) | Stmt::CompoundAssign(_, pl, _)) = s else { return };
            // The place: a local, or the receiver's fields through its view.
            let mut x = pl;
            let mut fields = Vec::new();
            loop {
                match &x.kind {
                    H::Field(b, n) => {
                        fields.push(*n);
                        x = b;
                    }
                    H::Deref(b) if matches!(b.kind, H::Local(l) if Some(l) == recv) => {
                        x = b;
                        break;
                    }
                    H::Local(_) => break,
                    _ => panic!("{k}: a write through something other than a local or `self`'s fields"),
                }
            }
            if *code == 'M' {
                assert!(matches!(x.kind, H::Local(l) if Some(l) == recv) && fields.len() == 1, "{k}: M writes only `self.s`");
            }
        });
    }
}

/// W1 (LD652), LD670 and LD671 on their shapes.
#[test]
fn w1_shapes() {
    let p = ok("use iter;
trait Show { fn show(self) -> i64; }
struct Rest<'a> { s: str, n: i64 }
struct RD<'a> { s: str, d: box dyn Show }
struct S { b: box dyn Show }
struct W<'a> { r: *i64 }
struct P<'a> { it: iter.IterMut<i64> }
fn shapes(a: iter.IterMut<i64>, c: iter.IterMut<S>, e: iter.IterMut<Option<box dyn Show>>, f: iter.IterMut<[dyn]box dyn Show>, g: RD, h: W, i: P, j: *i64, k: (i64, *i64), l: *const i64, m: (i64, *Rest), r: Rest) {}
fn main() {
    let t = format(\"x\");
    var rs: [dyn]Rest = [];
    rs.push(Rest { s: t[..], n: 1 });
    let b = rs.iter_mut();
}
");
    let d = p.defs();
    let f = p.funcs.iter().find(|f| f.name == "shapes").unwrap();
    let t = |n: &str| f.params.iter().map(|&k| &f.locals[k]).find(|l| l.name == n).unwrap().ty.clone();
    let m = p.funcs.iter().find(|f| f.name == "main").unwrap();
    let b = m.locals.iter().find(|l| l.name == "b").unwrap().ty.clone();
    // W1: `IterMut`'s slice, of a view-free or W2 element.
    assert!(pa::w_source(&t("a"), &d) && pa::w_source(&b, &d));
    // LD671's nested shapes (the verification's MINOR B), a program's
    // writable view struct, and an `IterMut` reached through a program's
    // struct (c15): refused.
    for n in ["c", "e", "f", "h", "i"] {
        assert!(!pa::w_source(&t(n), &d), "{n} isn't a W source");
    }
    for n in ["c", "e", "f", "g"] {
        assert!(pa::holds_trait_object(&t(n), &d), "{n} holds a trait object");
    }
    // LD670's items: writable views of accepted elements, in tuples.
    for n in ["j", "k", "l", "m"] {
        assert!(pa::w_item(&t(n), &d), "{n} is an item");
    }
    assert!(!pa::w_item(&t("h"), &d));
    // W2's element; a W2 element holding a trait object isn't one (`RD`).
    assert!(pa::w2_elem(&t("r"), &d));
    assert!(!pa::w2_elem(&t("g"), &d) && !pa::w2_elem(&Type::Str, &d) && !pa::w2_elem(&t("h"), &d));
    // W3: an owner whose element holds a writable view.
    assert!(pa::writable_in_owner(&Type::Dyn(Box::new(t("j"))), &d).is_some());
    assert!(pa::writable_in_owner(&Type::Dyn(Box::new(t("l"))), &d).is_none());
}

/// The corpus's wins through the checker (a01, a02, a20's peekable, a24,
/// a28, a29, a30's m04 spelling): accepted.
#[test]
fn wins() {
    accepted(&main_of("let n = v.iter_mut().map(|x| { *x += 1; *x }).count();\n    print(n, v[0]);"));
    accepted(&main_of("for p in v.iter_mut().enumerate() { *p.1 += p.0; }"));
    accepted(&main_of("for x in v.iter_mut().peekable() { *x += 1; }"));
    accepted(&main_of("let b = v.iter_mut().max_by(|x, y| { let a = **x; let b = **y; a.cmp(&b) }).unwrap();\n    *b = 1;"));
    accepted(&main_of("let a: [dyn]i64 = v.iter_mut().map(|x| { *x += 1; *x }).collect();\n    let s: i64 = v.iter_mut().map(|x| *x).sum();\n    print(a[0], s);"));
    accepted("struct Rest<'a> { s: str, n: i64 }
fn main() {
    let t = format(\"hello\");
    var rs: [dyn]Rest = [];
    rs.push(Rest { s: t[..], n: 1 });
    for r in rs.iter_mut() { r.n += 1; }
    print(rs[0].n, rs[0].s);
}
");
    accepted("fn fill<T: Copy>(xs: []T, z: T) { xs.iter_mut().for_each(|x| *x = z); }\nfn main() {}\n");
}

/// LD675: an admitted call with a writable plain view lends its result
/// writably only through writable loans: the other `zip` side read in the
/// loop (c18), a view struct's strs read after an adapter (a25).
#[test]
fn clamp() {
    accepted(&main_of("let w = [10, 20, 30];\n    for q in v.iter_mut().zip(w.iter()) { *q.0 += w[0] + *q.1; }\n    print(v[0]);"));
    accepted("struct Rest<'a> { s: str, n: i64 }
fn main() {
    let t = format(\"hello\");
    var rs: [dyn]Rest = [];
    rs.push(Rest { s: t[..], n: 1 }); rs.push(Rest { s: t[1..], n: 1 });
    for p in rs.iter_mut().enumerate() { p.1.n = p.0; p.1.s = \"lit\"; }
    print(rs[0].n, rs[1].s);
}
");
    // LD678: a write through the item isn't a write of what it holds read-
    // only (the built review's c09, c12).
    accepted(&main_of("let w = [10, 20, 30];\n    let k: *const i64 = &w[0];\n    for q in v.iter_mut().zip(w.iter()) { *q.0 = *q.1; }\n    print(v[0], *k);"));
    accepted("struct Rest<'a> { s: str, n: i64 }
fn main() {
    let t = format(\"hello\");
    var rs: [dyn]Rest = [];
    rs.push(Rest { s: t[..], n: 1 });
    let k = t[1..];
    for p in rs.iter_mut().enumerate() { p.1.n = p.0 + 5; }
    print(k, rs[0].n);
}
");
    // The writable side stays writable: `v` is still lent while the
    // adapter lives.
    refused(&main_of("let w = [10, 20, 30];\n    let z = v.iter_mut().zip(w.iter());\n    print(v[0]);\n    print(z.count());"), "cannot use `v");
}

/// W1's refusals (s01's Pusher, c15), W3 (c02, c03), W4 (s05, s06, s22),
/// main's R9 (c16), and the caller's D (s02).
#[test]
fn refusals() {
    refused("struct Pusher<'a> { v: *[dyn]i64 }
impl Iterator for Pusher {
    type Item = *i64;
    fn next(var self) -> Option<*i64> { self.v.push(1); let n = self.v.len; Some(&self.v[n - 1]) }
}
fn main() { var v: [dyn]i64 = []; let l = Pusher { v: &v }.take(3).last(); }
", "klc's adapters take writable views only from `iter_mut()`");
    refused(&main_of("let c: [dyn]*i64 = v.iter_mut().collect();"), "not yet: klc's library would put writable views in `[dyn]*i64`");
    refused(&main_of("let pr = v.iter_mut().partition(|x| **x > 3);"), "would put writable views in `[dyn]*i64`");
    refused(&main_of("let n = v.iter_mut().filter(|x| { **x = 0; true }).count();"), "a view of a writable view can only be read here");
    refused(&main_of("let n = v.iter_mut().filter(|x| { let p = *x; *p = 0; true }).count();"), "a view of a writable view can only be read here");
    refused(&main_of("let n = v.iter_mut().enumerate().filter(|p| { let (_, y) = *p; *y = 7; true }).count();"), "a view of a writable view can only be read here");
    refused(&main_of("let n = v.iter_mut().enumerate().filter(|p| match *p { (_, x) => { *x = 0; true } }).count();"), "a view of a writable view can only be read here");
    refused(&main_of("let b = v.iter_mut().max_by(|x, y| (**x).cmp(*y)).unwrap();"), "a view of a view can only be read here");
    refused(&main_of("let m = v.iter_mut().map(|x| { *x += 1; 0 });\n    v.push(1);\n    print(m.count());"), "cannot append to `v`");
    // Reads in place through a writable item stay allowed (W4).
    accepted(&main_of("let n = v.iter_mut().enumerate().filter(|p| (*p).0 > 0 && *(*p).1 > 3).count();\n    print(n);"));
}

/// LD658: the backstop judges the tier; a program's `Sum` given a W chain
/// is "not yet" (c21). With LT2u merged it is LT2u's: LD636's "may store
/// through `it`", then R1's text, which names the real reason (plan
/// §38.37.16, the final verification's MINOR 1).
#[test]
fn backstop_tier() {
    refused("use iter;
struct Cents { c: i64 }
impl iter.Sum for Cents {
    fn sum<I: Iterator<Item = Cents>>(it: I) -> Cents { var t = 0; for x in it { t += x.c; } Cents { c: t } }
}
fn main() { var v: [dyn]i64 = []; v.push(1); let t: Cents = v.iter_mut().map(|x| Cents { c: *x }).sum(); print(t.c); }
", "`iter.IterMut<i64>` holds a writable view: it can't be a type argument yet");
}

/// LD660: U's help where an `iter_mut()` is held: the sequence form, with
/// a view struct's element too, and never "collect the values".
#[test]
fn helps() {
    let one = rendered(&format!("fn count_all<I: Iterator>(it: I) -> i64 {{ it.count() }}\n{}", main_of("print(count_all(v.iter_mut()));")));
    assert!(one.contains("(`fn f(xs: []i64)`, with `xs.iter_mut()` inside)") && !one.contains("collect the values"), "{one}");
    let adapted = rendered(&format!("fn count_all<I: Iterator>(it: I) -> i64 {{ it.count() }}\n{}", main_of("print(count_all(v.iter_mut().map(|x| { *x += 1; 0 })));")));
    assert!(adapted.contains("with `xs.iter_mut()` inside) and apply the adapters inside") && !adapted.contains("collect the values"), "{adapted}");
    let vs = rendered("struct Rest<'a> { s: str, n: i64 }
fn count_all<I: Iterator>(it: I) -> i64 { it.count() }
fn main() { let t = format(\"ab\"); var rs: [dyn]Rest = []; rs.push(Rest { s: t[..], n: 1 }); print(count_all(rs.iter_mut())); }
");
    assert!(vs.contains("(`fn f(xs: []Rest)`, with `xs.iter_mut()` inside)") && !vs.contains("looping over its indexes"), "{vs}");
}

/// The built review's BLOCKER 1: a program's generic code over `T` through
/// klc's adapters, which main compiles, stays accepted (W3 only at a
/// writable admission; `T` counts as view-free).
#[test]
fn governing_generic_t() {
    accepted("fn dup<T: Copy>(xs: []const T) -> [dyn]T { xs.iter().copied().collect() }\nfn main() { let v = [1, 2, 3]; print(dup(v[..]).len); }\n");
    accepted("fn split<T: Copy + Ord>(xs: []const T, k: T) -> ([dyn]T, [dyn]T) { xs.iter().copied().partition(|x| *x < k) }\nfn main() { let v = [1, 5]; print(split(v[..], 3).0.len); }\n");
    accepted("fn gather<T: Copy>(xs: []const T) -> [dyn]T { xs.iter().fold([], |acc, x| { var a = acc; a.push(*x); a }) }\nfn main() { let v = [1]; print(gather(v[..]).len); }\n");
    // A writable admission inside such a template collects its values.
    accepted("fn bump_all<T: Copy>(xs: []T, z: T) -> [dyn]T { xs.iter_mut().map(|x| { *x = z; *x }).collect() }\nfn main() { var v = [1, 2]; print(bump_all(v[..], 7).len); }\n");
}

/// The built review's MAJOR 2: W4 refuses a writable slice of a place
/// reached through a writable item's view (as Rust's `&&mut T`).
#[test]
fn w4_slices() {
    let nested = "var v: [dyn][dyn]i64 = [];\n    v.push([]); v[0].push(7);\n    ";
    for body in [
        "let n = v.iter_mut().filter(|x| { for e in (**x).iter_mut() { *e = 0; } true }).count();",
        "let n = v.iter_mut().filter(|x| { let s = (**x)[..]; s[0] = 5; true }).count();",
        "let n = v.iter_mut().filter(|x| { z(**x); true }).count();",
    ] {
        refused(&format!("fn z(s: []i64) {{ s[0] = 0; }}\nfn main() {{\n    {nested}{body}\n}}\n"), "a view of a writable view can only be read here");
    }
    // Reads through it stay allowed.
    accepted(&format!("fn main() {{\n    {nested}let n = v.iter_mut().filter(|x| (**x).len > 0 && (**x)[0] > 0).count();\n    print(n);\n}}\n"));
}

/// W5's fact 2 and writes made by calls (the built review's MINOR 6):
/// in every W_SET function no item type (a projection, `Self.Item`) is
/// `Copy` or `Clone`, so own.rs's moves keep each item in one place (no
/// `dup`); an item's address (`&x`) is only an `Fn` call's argument (R9's
/// `&x` to a closure), never another call's (a `var self` method, `swap`,
/// `take`) nor a value.
#[test]
fn w_audit_items() {
    use crate::types::TraitId;
    let p = ok(ALL);
    let found = by_identity(&p);
    let fn_call = |g: usize| ["$prelude.Fn::call", "$prelude.FnMut::call_mut", "$prelude.FnOnce::call_once"].contains(&p.funcs[g].name.as_str());
    for (k, _, _) in pa::W_SET {
        let Some(&(i, _)) = found.iter().find(|(_, id)| id == k) else { continue };
        let f = &p.funcs[i];
        let item = |t: &Type| matches!(t, Type::Param(q) if p.params[*q].proj.is_some());
        for q in &f.tparams {
            let pd = &p.params[*q];
            if pd.proj.is_some() {
                assert!(!pd.bounds.has(TraitId::Copy) && !pd.bounds.has(TraitId::Clone), "{k}: an item type is Copy or Clone");
            }
        }
        let mut addrs = Vec::new();
        let mut in_fn_args = Vec::new();
        crate::own::walk_block(&f.body, &mut |e| {
            if let H::AddrOf(x) = &e.kind
                && item(&x.ty)
            {
                addrs.push(e.span);
            }
            if let H::Call(g, _, args, _) = &e.kind {
                for a in args {
                    if fn_call(*g) {
                        // (A closure's arguments, packed as a tuple.)
                        crate::own::walk_expr(a, &mut |x| {
                            if let H::AddrOf(y) = &x.kind
                                && item(&y.ty)
                            {
                                in_fn_args.push(x.span);
                            }
                        }, &mut |_| {});
                    } else if let H::AddrOf(x) = &a.kind
                        && item(&x.ty)
                    {
                        panic!("{k}: an item's address given to {}", p.funcs[*g].name);
                    }
                }
            }
        }, &mut |_| {});
        addrs.sort_by_key(|s| s.lo);
        in_fn_args.sort_by_key(|s| s.lo);
        assert_eq!(addrs, in_fn_args, "{k}: an item's address used other than as a closure's argument");
    }
}

/// The fix round 1 check's FR-4: W4's help suggests reading the item out
/// whole only where it is `Copy`; FR-3's depth text only where an
/// `IterMut` is held.
#[test]
fn w4_help_and_depth_text() {
    let strs = rendered("fn main() {\n    var v: [dyn]String = [];\n    v.push(format(\"a\"));\n    let n = v.iter_mut().filter(|x| { **x = format(\"b\"); true }).count();\n}\n");
    assert!(strs.contains("a view of a writable view can only be read here") && !strs.contains("let a = **x") && strs.contains("(**x).len"), "{strs}");
    let nums = rendered(&main_of("let n = v.iter_mut().filter(|x| { **x = 0; true }).count();"));
    assert!(nums.contains("let a = **x;"), "{nums}");
    // The note matches R9H's rule (main 7a39768): a non-`Copy` item is
    // read in place only, never named as `**x` read whole.
    assert!(strs.contains("copied out itself") && !strs.contains("`Copy` value it views") && !strs.contains("(`**x`"), "{strs}");
    assert!(nums.contains("the `Copy` value it views, whole"), "{nums}");
}
