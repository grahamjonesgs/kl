//! Unit tests of milestone LT3b's messages (plan §38.34.4, §38.34.11):
//! each changed text in full (tests/fail match lines of the output only),
//! the helps' suggested signatures compiled, and the notes absent where
//! the design says none.

use crate::driver::{front_end, Front};
use crate::modules::Files;
use crate::target::{Mmio, Target};

fn compile(text: &str) -> Front {
    let none = |_: &std::path::Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    front_end("t.kl".into(), text.to_string(), Target::X86_64Linux, Mmio::Mock, &files, false)
}

/// The rendered diagnostics (errors, notes, helps).
fn out(text: &str) -> String {
    let f = compile(text);
    f.diags.render_all(&f.src)
}

/// The program compiles with no error.
fn ok(text: &str) {
    let f = compile(text);
    assert!(!f.diags.has_errors(), "{}\n{}", text, f.diags.render_all(&f.src));
}

fn has(text: &str, wants: &[&str]) {
    let o = out(text);
    for w in wants {
        assert!(o.contains(w), "no `{w}` in\n{o}");
    }
}

fn lacks(text: &str, nots: &[&str]) {
    let o = out(text);
    for w in nots {
        assert!(!o.contains(w), "`{w}` in\n{o}");
    }
}

const WORDS: &str = "struct Rest<'a> { s: str, n: i64 }\n";

/// M1 (LD462): a trait object of a borrowing iterator has its own text,
/// not U's; its help names only signatures Kl takes (each compiled).
#[test]
fn m1_trait_object_text() {
    let x01 = "fn main() {\n    var v: [dyn]i64 = []; v.push(3); v.push(4);\n    var c = v.iter().copied();\n    let d: *dyn Iterator<Item = i64> = &c;\n    print(d.next().unwrap(), \"\\n\");\n}\n";
    has(x01, &[
        "error: not yet: a trait object of `iter.Copied<iter.Iter<i64>, i64>`: it holds klc's borrowing iterator `iter.Iter<i64>`",
        "a call through a trait object runs an `impl` klc can't follow for the views it carries",
        "help: call its methods directly (`c.next()`, `let t: i64 = c.sum();`), or write the function for the sequence (`fn f(xs: []const i64)`, with `xs.iter()` inside) and apply the adapters inside, or collect the values and pass an owning iterator (`f(xs.into_iter())`)",
    ]);
    lacks(x01, &["a type parameter stands for"]);
    let bytes = "fn total(it: *dyn Iterator<Item = i64>) -> i64 { var s = 0; while let Some(x) = it.next() { s += x; } s }\nfn main() {\n    let t = format(\"abc\");\n    var m = t.bytes().map(|b| b as i64);\n    print(total(&m), \"\\n\");\n}\n";
    has(bytes, &["not yet: a trait object of `iter.Map<iter.Bytes, {closure@t.kl:4:27}, i64>`: it holds klc's borrowing iterator `iter.Bytes`", "or write the function for the sequence (`fn f(s: str)`, with `s.bytes()` inside) and apply the adapters inside"]);
    lacks(bytes, &["collect the values"]);
}

/// M2 (LD463): LT2u's help names the program's own iterator, the sequence
/// always, `*B` only for a storable element; the declaration net's help
/// names the `impl`'s struct.
#[test]
fn m2_lt2u_helps() {
    let i64s = "fn count_all<I: Iterator>(it: I) -> i64 { var n = 0; for x in it { n += 1; } n }\nfn main() {\n    var v: [dyn]i64 = []; v.push(1);\n    print(count_all(v.iter()), \"\\n\");\n}\n";
    has(i64s, &["help: write the function for the concrete type (`fn f(it: *iter.Iter<i64>)`) or for the sequence (`fn f(xs: []const i64)`, with `xs.iter()` inside), or collect the values and pass an owning iterator (`f(xs.into_iter())`)"]);
    let rest = format!("{WORDS}fn count_all<I: Iterator>(it: I) -> i64 {{ var n = 0; for x in it {{ n += 1; }} n }}\nfn main() {{\n    let t = format(\"x\");\n    var rs: [dyn]Rest = []; rs.push(Rest {{ s: t[..], n: 1 }});\n    print(count_all(rs.iter()), \"\\n\");\n}}\n");
    has(&rest, &["help: write the function for the sequence (`fn f(xs: []const Rest)`, with `xs.iter()` inside)"]);
    lacks(&rest, &["*iter.Iter<Rest>", "collect the values", "[dyn]i64"]);
    let adapter = "fn total<I: Iterator<Item = i64>>(it: I) -> i64 { var s = 0; for x in it { s += x; } s }\nfn main() {\n    var v: [dyn]i64 = []; v.push(3);\n    print(total(v.iter().copied()), \"\\n\");\n}\n";
    has(adapter, &["help: write the function for the sequence (`fn f(xs: []const i64)`, with `xs.iter()` inside) and apply the adapters inside, or collect the values"]);
    let zip = "fn count_all<I: Iterator>(it: I) -> i64 { var n = 0; for x in it { n += 1; } n }\nfn main() {\n    var v: [dyn]i64 = []; v.push(1);\n    var ws: [dyn]str = []; ws.push(\"a\");\n    print(count_all(v.iter().zip(ws.iter())), \"\\n\");\n}\n";
    has(zip, &["write the function for the sequences (`fn f(xs: []const i64)`, with `xs.iter()` inside; `fn f(xs: []const str)`, with `xs.iter()` inside) and apply the adapters inside"]);
    let net = "use iter;\ntrait Two { fn two(var self) -> i64; }\nimpl<T> Two for iter.IterMut<T> { fn two(var self) -> i64 { 2 } }\nfn main() {}\n";
    has(net, &["(`fn take_two(it: *iter.IterMut<i64>)`)"]);
}

/// Every signature M1's and M2's helps suggest compiles (the design
/// review's MAJOR 2, ~/.cache/kl-lt3b-tmp/sig/s1.kl).
#[test]
fn m2_suggested_signatures_compile() {
    ok(&format!("use iter;\n{WORDS}struct Tok<'a> {{ text: str, n: i64 }}
fn fi(it: *iter.Iter<i64>) -> i64 {{ var s = 0; for x in it {{ s += *x; }} s }}
fn fb(it: *iter.Bytes) -> i64 {{ var n = 0; for b in it {{ if b == ' ' {{ n += 1; }} }} n }}
fn gi(xs: []const i64) -> i64 {{ xs.iter().copied().sum() }}
fn gs(xs: []const str) -> i64 {{ xs.iter().filter(|w| (*w).len > 1).count() }}
fn gr(xs: []const Rest) -> i64 {{ let k: i64 = xs.iter().map(|r| r.n).sum(); k }}
fn gt(xs: []const Tok) -> i64 {{ xs.iter().filter(|t| (*t).n > 0).count() }}
fn gm(xs: []i64) {{ for x in xs.iter_mut() {{ *x += 1; }} }}
fn gb(s: str) -> i64 {{ s.bytes().filter(|b| *b == ' ').count() }}
fn main() {{
    var v: [dyn]i64 = []; v.push(3);
    gm(v[..]);
    var it = v.iter();
    let t = format(\"a b\"); var bs = t.bytes();
    var ws: [dyn]str = []; ws.push(\"ab\");
    var rs: [dyn]Rest = []; rs.push(Rest {{ s: t[..], n: 2 }});
    var ts: [dyn]Tok = []; ts.push(Tok {{ text: t[..], n: 1 }});
    print(fi(&it), fb(&bs), gi(v[..]), gs(ws[..]), gr(rs[..]), gt(ts[..]), gb(t[..]), \"\\n\");
}}
"));
}

/// M4 (LD466), M5 (LD467): the chain to its end; a closure is "this
/// closure".
#[test]
fn m4_m5_xpart_texts() {
    let mut chain = String::from("struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }\nfn w0(s: *S) { s.r1 = s.r2; }\n");
    for k in 1..=12 {
        chain.push_str(&format!("fn w{k}(s: *S) {{ w{}(s); }}\n", k - 1));
    }
    chain.push_str("var G: fn(*S) = w12;\nfn main() {}\n");
    has(&chain, &["`w12` can't be a global's or a constant's value: it calls `w0`, which stores into one of its parameter's parts from another"]);
    let clo = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }\nfn permf(s: *S) { s.r1 = s.r2; }\nvar G: fn(*S) = |x: *S| permf(x);\nfn main() {}\n";
    has(clo, &["error: this closure can't be a global's or a constant's value: it calls `permf`"]);
    lacks(clo, &["`{closure@"]);
}

/// M6 (LD468): "an `In`", head and note; "an `H`" in :4646's note.
#[test]
fn m6_articles() {
    let fu9 = "struct In<'a> { w: *[dyn]i64 }\nstruct W<'a> { i: In, k: [dyn]i64 }\nfn h(b: *const W) { match *b { W { i, k } => i.w.push(1) } }\nfn main() {}\n";
    has(fu9, &["it binds an `In` whole, which holds a writable view", "note: an `In` copied out would let"]);
    lacks(fu9, &["a `In`"]);
    let q66 = "struct H<'a> { v: *[dyn]i64 }\nimpl H { fn grow(self) { let c = *self; c.v.push(9); } }\nfn main() {}\n";
    has(q66, &["note: an `H` copied out would let"]);
}

/// M7 (LD469): LD139's help declares a lifetime the `impl` doesn't; its
/// prefix (which LT3a's quick fix keys on) kept.
#[test]
fn m7_fresh_lifetime() {
    let two = "struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\nimpl<'a, 'b> Two<'a, 'b> { fn g(o: *const Two, p: *const Two) -> Two { *o } }\nfn main() { }\n";
    has(two, &["help: or name the lifetime the result lives for, on the result and on the parameters it may view: `fn g<'c>(o: *'c const Two<'c, 'c>, p: *'c const Two<'c, 'c>) -> Two<'c, 'c>`"]);
    let one = "struct L<'a> { x: str }\nimpl<'a> L<'a> { fn g(o: *const L, p: *const L) -> L { *o } }\nfn main() { }\n";
    has(one, &["`fn g<'b>(o: *'b const L<'b>, p: *'b const L<'b>) -> L<'b>`"]);
    let free = "fn g(a: *const i64, b: *const i64) -> *const i64 { a }\nfn main() { }\n";
    has(free, &["`fn g<'a>(a: *'a const i64, b: *'a const i64) -> *'a const i64`"]);
}

/// M8 (LD470): R9's text names what was given.
#[test]
fn m8_r9_text() {
    let p = "struct Words<'a> { src: str, pos: i64 }\nimpl Iterator for Words {\n    type Item = str;\n    fn next(var self) -> Option<str> { if self.pos >= self.src.len { return None; } self.pos = self.src.len; Some(self.src[..]) }\n}\nfn keep(w: *const str) -> bool { true }\nfn main() {\n    let t = format(\"ab\");\n    let p = |w: *const str| true;\n    let n = Words { src: t[..], pos: 0 }.filter(p).count();\n    let m = Words { src: t[..], pos: 0 }.filter(keep).count();\n    print(n + m, \"\\n\");\n}\n";
    has(p, &["not yet: give `filter` a closure written here, not `p`", "not yet: give `filter` a closure written here, not `keep`", "help: write the closure at the call, reading the item in place there"]);
    lacks(p, &["keep(*w)"]);
}

/// M10 (LD476): "has no method" names klc's library types as written.
#[test]
fn m10_library_names() {
    let p = "fn main() {\n    var w: [dyn]i64 = [];\n    w.push(1);\n    let j = w.into_iter().rposition(|x| x == 1);\n}\n";
    has(p, &["struct `iter.IntoIter<i64>` has no method `rposition`"]);
    lacks(p, &["$iter"]);
}

/// M9 (LD471): R6's note for a store of a value klc's library made from
/// what the holder holds; none for one made from another parameter's (the
/// design review's m9: fail closed).
#[test]
fn m9_r6_note() {
    let c01 = "use iter;\nstruct Lx<'a> { src: str, b: iter.Bytes }\nimpl Lx { fn reset(var self) { self.b = self.src.bytes(); } }\nfn main() { let t = format(\"ab\"); var l = Lx { src: t[..], b: t.bytes() }; l.reset(); print(l.b.count(), \"\\n\"); }\n";
    has(c01, &["is made by `bytes` from what `self` holds: klc's library's iterators and their items are new views of their arguments (plan §38.29, R5)"]);
    let m9 = "use iter;\nstruct Lx<'a> { s: *const [dyn]i64, it: iter.Iter<i64> }\nimpl Lx {\n    fn reset(var self, other: *const [dyn]i64) { self.it = other.iter(); }\n}\nfn main() {\n    var v: [dyn]i64 = []; v.push(1);\n    var w: [dyn]i64 = []; w.push(2);\n    var l = Lx { s: &v, it: v.iter() };\n    l.reset(&w);\n    print(l.it.count(), \"\\n\");\n}\n";
    has(m9, &["can't store this view in `self.it`"]);
    lacks(m9, &["klc's library's iterators and their items"]);
}

/// M3 (LD465): a conflict through a part of a one-lifetime view struct
/// holding views of two places has its note and the two-lifetime help;
/// none through a tuple's element (s16).
#[test]
fn m3_struct_parts() {
    let l7 = "struct O<'a> { r: *const [dyn]i64, w: *[dyn]i64 }\nfn main() {\n    var v1: [dyn]i64 = []; v1.push(1);\n    var v2: [dyn]i64 = []; v2.push(2);\n    var o = O { r: &v1, w: &v2 };\n    let p: *const i64 = &o.r[0];\n    o.w.push(3);\n    print(*p, \"\\n\");\n}\n";
    has(l7, &[
        "cannot append to `v1` while a read-only view of `v1[..]` is in use",
        "`v1` is one of the places this view may view: it is read from a part of `o`, and an `O` keeps the views of all its parts in one lifetime",
        "help: give `O` two lifetimes, `w`'s apart from the others' (`struct O<'a, 'b>`, `w` written with `'b` and every other view field with `'a`), so its views are followed apart",
    ]);
    let l4 = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }\nfn noop(s: *S) { }\nstruct O<'a> { s: S, w: *[dyn]i64 }\nfn main() {\n    var v1: [dyn]i64 = []; v1.push(1);\n    var v2: [dyn]i64 = []; v2.push(2); v2.push(3);\n    var o = O { s: S { r1: &v1, r2: &v1 }, w: &v2 };\n    let p: *i64 = &o.w[0];\n    noop(&o.s);\n    *p += 1;\n    print(v2[0], \"\\n\");\n}\n";
    has(l4, &["the view taken here may view `v1`: it is made through a part of `o`, and an `O` keeps the views of all its parts in one lifetime"]);
    let s16 = "struct S<'a> { r1: *const [dyn]i64, r2: *const [dyn]i64 }\nimpl S { fn perm(var self) { self.r1 = self.r2; } }\nfn main() {\n    var v1: [dyn]i64 = []; v1.push(1);\n    var v2: [dyn]i64 = []; v2.push(2);\n    let w: *[dyn]i64 = &v2;\n    var t = (S { r1: &v1, r2: w }, 0);\n    t.0.perm();\n    let r: *const i64 = &t.0.r1[0];\n    w.push(5);\n    print(*r, \"\\n\");\n}\n";
    lacks(s16, &["keeps the views of all its parts in one lifetime", "two lifetimes"]);
}

/// The built review's MINORs (LT3b-6): a program's own view-struct
/// iterator behind `*dyn Iterator` keeps main's text (MINOR 1); LT2u's
/// help at klc's own generic code offers only collecting (MINOR 2); a
/// `zip` of two equal sequences names both (NIT 4).
#[test]
fn review_minors() {
    let own = "struct Words<'a> { src: str, pos: i64 }\nimpl Iterator for Words {\n    type Item = i64;\n    fn next(var self) -> Option<i64> { if self.pos >= self.src.len { return None; } self.pos += 1; Some(self.pos) }\n}\nfn total(it: *dyn Iterator<Item = i64>) -> i64 { var s = 0; while let Some(x) = it.next() { s += x; } s }\nfn main() {\n    let t = format(\"abc\");\n    var m = Words { src: t[..], pos: 0 }.map(|x| x * 2);\n    print(total(&m), \"\\n\");\n}\n";
    has(own, &["error: `Words` holds a view, and a type parameter stands for a type that can be stored"]);
    lacks(own, &["klc's borrowing iterator"]);
    let peek = "fn main() {\n    var v: [dyn]i64 = [];\n    v.push(3);\n    var pk = v.iter().peekable();\n    let a = **pk.peek().unwrap();\n    print(a, \"\\n\");\n}\n";
    has(peek, &["help: collect the values and pass an owning iterator (`xs.into_iter()`)"]);
    lacks(peek, &["write the function"]);
    ok("fn main() {\n    var v: [dyn]i64 = [];\n    v.push(3);\n    var u: [dyn]i64 = [];\n    u.push(4);\n    var pk = v.into_iter().peekable();\n    let a = *pk.peek().unwrap();\n    var w: [dyn]i64 = [];\n    w.extend(u.into_iter());\n    print(a, w.len, \"\\n\");\n}\n");
    let zip = "fn count_all<I: Iterator>(it: I) -> i64 { var n = 0; for x in it { n += 1; } n }\nfn main() {\n    var v: [dyn]i64 = []; v.push(1);\n    var w: [dyn]i64 = []; w.push(2);\n    print(count_all(v.iter().zip(w.iter())), \"\\n\");\n}\n";
    has(zip, &["write the function for the sequences (`fn f(xs: []const i64)`, with `xs.iter()` inside; `fn f(xs: []const i64)`, with `xs.iter()` inside)"]);
}
