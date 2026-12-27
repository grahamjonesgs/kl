//! The Rust klc's unit tests of `klc fmt` (fmt_tests.rs, at the git tag seed-1), moved here at h2:
//! each test is a job `fmt unit: NAME` that runs the klc under test (`$KLC`) instead of calling
//! fmt.rs. `format(src)` is `klc fmt --stdin`; a syntax error is its status 1 and "has syntax
//! errors" (an internal error says "internal error"); the CR LF output and the range hunks are
//! the language server's (`textDocument/formatting`, `rangeFormatting`); the unified diffs are
//! `klc fmt --diff`'s. What a test asked of an internal that the binary doesn't show is gone, and
//! said so where it was.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use super::{Job, KLC};

/// The JSON reader of tests/lsp (a copy of the Rust klc's json.rs).
#[allow(dead_code, unused_imports)]
#[path = "lsp/json.rs"]
mod json;
use json::Json;

/// `klc fmt ARGS` in `dir` with `input` on stdin: (status, stdout, stderr).
fn klc_fmt(args: &[&str], input: &str, dir: Option<&Path>) -> (Option<i32>, String, String) {
    let mut c = Command::new(KLC);
    c.arg("fmt").args(args);
    if let Some(d) = dir {
        c.current_dir(d);
    }
    let o = crate::output_with_input(&mut c, Some(input.as_bytes().to_vec()), std::time::Duration::from_secs(120)).unwrap_or_else(|e| panic!("klc fmt {args:?}: {e}"));
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// How `klc fmt --stdin` took `src`.
#[derive(Debug)]
enum Fmt {
    Ok(String),
    /// Refused for its syntax errors (status 1, "has syntax errors"): the messages.
    Syntax(#[allow(dead_code)] String),
    /// Anything else: an internal error, a crash, another status.
    Other(String),
}

/// Does stderr have an internal error's message (klfmt.kl's `klc fmt: internal error`, diag.kl's `error:
/// internal error in klc`, or any other line with the words)? Not a source line a syntax error quotes
/// (`5 | TEXT`): the repository's text has the words too, and a mutated one is refused with them.
fn internal_error(err: &str) -> bool {
    let quoted = |l: &str| l.trim_start().split_once(" |").is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    err.lines().any(|l| l.contains("internal error") && !quoted(l))
}

fn format(src: &str) -> Fmt {
    let (code, out, err) = klc_fmt(&["--stdin"], src, None);
    match code {
        Some(0) if err.is_empty() => Fmt::Ok(out),
        Some(1) if out.is_empty() && err.contains("has syntax errors; it is left as it is") && !internal_error(&err) => Fmt::Syntax(err),
        _ => Fmt::Other(format!("status {code:?}\n--- stdout\n{out}--- stderr\n{err}")),
    }
}

/// Format, and check the result is formatted already (idempotence).
fn f(src: &str) -> String {
    let out = match format(src) {
        Fmt::Ok(o) => o,
        e => panic!("formatting failed: {e:?}\n--- input\n{src}"),
    };
    let again = match format(&out) {
        Fmt::Ok(o) => o,
        e => panic!("formatting the output failed: {e:?}\n--- output\n{out}"),
    };
    assert_eq!(again, out, "not idempotent\n--- input\n{src}");
    out
}

/// `src` formats as `want`.
fn is(src: &str, want: &str) {
    let got = f(src);
    assert_eq!(got, want, "\n--- input\n{src}--- got\n{got}--- want\n{want}");
}

/// `src` is formatted already.
fn kept(src: &str) {
    is(src, src);
}

fn comments_everywhere(_: &Path) {
    kept("fn main() { // after the brace\n    let a = 1; // trailing\n    // before the brace\n}\n");
    kept("fn main() {\n    if true {\n        // only a comment\n    }\n    if true { /* inline, empty */ }\n    if true {\n    } else // between else and its brace\n    {\n        print(1);\n    }\n}\n");
    is(
        "fn main() {\n    let a = 1 /* one */ + /*two*/2;\n    foo( /* nothing */ );\n    let b = [ /* first */ 1, 2 /* last */ ];\n}\n",
        "fn main() {\n    let a = 1 /* one */ + /*two*/ 2;\n    foo(/* nothing */);\n    let b = [/* first */ 1, 2 /* last */];\n}\n",
    );
    // A comment before `}` is indented as the block's lines; comments
    // keep their text, trailing white space included (`// out:` lines).
    is("fn main() {\n  x();\n      // end\n}\n// out: 1 2 \n", "fn main() {\n    x();\n    // end\n}\n// out: 1 2 \n");
    // Doc comments and nested block comments, kept as written.
    kept("/// The answer.\n/* outer /* nested */ still */\nfn answer() -> i64 { 42 }\n");
    // A multi-line block comment: only its first line moves.
    is("fn main() {\n        /* one\n   two */\n    x();\n}\n", "fn main() {\n    /* one\n   two */\n    x();\n}\n");
    // Comments only.
    is("\n\n// a\n\n\n\n// b\n\n", "// a\n\n// b\n");
}

fn generics_and_shifts(_: &Path) {
    kept("fn f(x: Option<Option<i64>>) -> Result<Option<i64>, str> {\n    let y = 1 >> 2;\n    Ok(None)\n}\n");
    is("fn f(x:Option < Option <i64> >)->Option<i64>{ None }\n", "fn f(x: Option<Option<i64> >) -> Option<i64> { None }\n");
    is("fn main() { let a = x>>1; let b = x<<1; var c = 1; c>>=1; c<<=2; }\n", "fn main() { let a = x >> 1; let b = x << 1; var c = 1; c >>= 1; c <<= 2; }\n");
}

fn comparisons_and_type_arguments(_: &Path) {
    is("fn main() { if a<b&&c>d { } let n = x as i8<0; let o: Option<i64> = None; }\n", "fn main() { if a < b && c > d {} let n = x as i8 < 0; let o: Option<i64> = None; }\n");
    is("fn f() -> Result<(),str>{Ok(())}\n", "fn f() -> Result<(), str> { Ok(()) }\n");
}

/// Milestone U: every form of plan §23.2.
fn user_generics(_: &Path) {
    kept("fn sort<T: Ord + Copy>(xs: []T) {}\nfn pair<A, B>(a: A, b: B) -> (A, B) { (a, b) }\nstruct Pair<A, B> { a: A, b: B }\nstruct Idx<T> { i: i64 }\n");
    kept("enum Either<L, R> { Left(L), Right(R) }\nenum Slot<T>: u8 { Empty, Full(T) }\nimpl<T> Stack<T> {}\nimpl<T: Ord> Stack<T> {}\n");
    kept("impl<A, B> Pair<A, B> {\n    fn map_a<C>(self: Self, f: fn(A) -> C) -> Pair<C, B> { Pair { a: f(self.a), b: self.b } }\n}\n");
    kept("fn main() { let a = max.<i64>(1, 2); let f = max.<i64>; let b = util.max.<i64>(a, 1); var s = Stack.<i64>.new(); let t = Tree.<i64>.Leaf; let u = s.map_a.<String>(f); }\n");
    kept("fn f(s: m.Stack<geo.Point>, p: *raw Stack<i64>) -> Option<Stack<Option<i64>>> { let n = x as i8 < 0; let q = r as *raw Stack<i64>; None }\n");
    is(
        "fn max < T : PartialOrd+Copy , U > ( a : T ) -> T { a }\nimpl < T : Ord > Stack < T > { fn f ( self ) { } }\n",
        "fn max<T: PartialOrd + Copy, U>(a: T) -> T { a }\nimpl<T: Ord> Stack<T> { fn f(self) {} }\n",
    );
    is("enum Slot < T > : u8 { Empty , Full ( T ) }\nfn main() { max . < i64 > ( 1 , 2 ) ; Stack . < u8 > . new ( ) ; }\n", "enum Slot<T>: u8 { Empty, Full(T) }\nfn main() { max.<i64>(1, 2); Stack.<u8>.new(); }\n");
}

/// M1 (the review of U): a list in `<...>` that spans lines is indented as
/// a `(...)` list is.
/// Milestone W's forms (plan §25.2): traits with supertraits, required
/// and provided methods, trait `impl`s for user, built-in and generic
/// types, `#[derive(...)]` and qualified bounds.
fn traits(_: &Path) {
    kept("pub trait Shape: Display + m.Named {\n    fn area(self) -> i64;\n    fn scale(var self, k: i64);\n    fn unit() -> Self;\n    fn fold<A: Copy>(self, a: A) -> A;\n    fn describe(self) -> String {\n        format(self.area())\n    }\n}\ntrait Marker {}\n");
    kept("impl Shape for Square {\n    fn area(self) -> i64 { self.side * self.side }\n}\nimpl<T: Shape> Shape for Stack<T> {}\nimpl<T> Shape for [dyn]T {}\nimpl shapes.Shape for Point {}\nimpl Eq for Money {}\n");
    kept("#[derive(PartialOrd, Ord)]\nstruct Version { major: u32, minor: u32 }\n#[derive(PartialOrd, Ord)]\nenum Level: u8 { Low, Mid, High }\nfn f<T: m.Shape + Ord>(x: T) {}\n");
    is("trait Shape:Display+Clone{fn area(self)->i64 ;}\nimpl<T:Shape>Shape for Stack<T>{}\n#[derive( PartialOrd,Ord )]\nenum E{A}\n", "trait Shape: Display + Clone { fn area(self) -> i64; }\nimpl<T: Shape> Shape for Stack<T> {}\n#[derive(PartialOrd, Ord)]\nenum E { A }\n");
}

fn user_generics_multiline(_: &Path) {
    kept("fn g<\n    T: Ord + Copy,\n    U,\n    V,\n>(a: T, b: U, c: V) -> T {\n    a\n}\nstruct Pair<\n    A,\n    B,\n> {\n    a: A,\n    b: B,\n}\n");
    kept("fn main() {\n    let p: Pair<\n        i64,\n        bool,\n    > = Pair { a: g.<\n        i64,\n        u8,\n        bool,\n    >(1, 2, true), b: true };\n}\n");
    kept("fn main() {\n    let p: Option<Pair<\n        i64,\n        bool,\n    >> = None;\n}\n");
    is("fn f<T, // c\nU: Copy>(a: T) {}\n", "fn f<T, // c\n    U: Copy>(a: T) {}\n");
}

fn unary_and_binary(_: &Path) {
    is(
        "fn main() { let a = - 1; let b = a-1; let c = a - -1; let d = -(a); let e = !b; let f = a*-b; }\n",
        "fn main() { let a = -1; let b = a - 1; let c = a - -1; let d = -(a); let e = !b; let f = a * -b; }\n",
    );
    is("fn main() { let p = & x; let q = * p*2; *p = a&b; let s = & &x; let t = **pp; }\n", "fn main() { let p = &x; let q = *p * 2; *p = a & b; let s = & &x; let t = **pp; }\n");
    is("fn main() { if ! a || - b > 0 { } }\n", "fn main() { if !a || -b > 0 {} }\n");
    // Patterns and enum values.
    is("enum E { A = - 1, B = 2 }\nfn main() { match x { - 1 => 0, _ => 1 } }\n", "enum E { A = -1, B = 2 }\nfn main() { match x { -1 => 0, _ => 1 } }\n");
}

fn pointer_and_slice_types(_: &Path) {
    is(
        "fn f(a: * const u8, b: [ ] const u8, c: [ dyn ] i64, d: [ 4 ] i64, e: * raw [4]u8, g: box T, h: [N * 2]u8) -> fn(i64)->i64 { g }\n",
        "fn f(a: *const u8, b: []const u8, c: [dyn]i64, d: [4]i64, e: *raw [4]u8, g: box T, h: [N * 2]u8) -> fn(i64) -> i64 { g }\n",
    );
    kept("extern fn exit(code: i32) -> !;\nfn f() -> () {}\n");
    kept("fn main() { let p = alloc([]i64, 4); let q = x as *raw u8; let r = alloc(Option<i64>); }\n");
}

fn ranges(_: &Path) {
    is("fn main() { for i in 0 .. n { } for j in 0..=n - 1 { } let s = a[1 ..]; let t = a[..2]; let u = a[ .. ]; }\n", "fn main() { for i in 0..n {} for j in 0..=n - 1 {} let s = a[1..]; let t = a[..2]; let u = a[..]; }\n");
}

fn labels_chars_and_strings(_: &Path) {
    is(
        "fn main() {\n    'outer : loop { break 'outer ; }\n    let c = 'a'; let n = '\\n'; let q = '\\'';\n    let s = \"{ // not a comment } /* nor this */\";\n}\n",
        "fn main() {\n    'outer: loop { break 'outer; }\n    let c = 'a'; let n = '\\n'; let q = '\\'';\n    let s = \"{ // not a comment } /* nor this */\";\n}\n",
    );
    // A string's lines are its value: kept, white space and all.
    kept("fn main() {\n    let s = \"one  \n  two\t\n\";\n    print(s);\n}\n");
    kept("fn main() { for c in 'a'..'z' { print(c); } }\n");
}

fn struct_literals_and_blocks(_: &Path) {
    is(
        "struct P{x:i64,y:i64}\nfn main() { let p = P{x:1,y:2}; let e = Empty{}; if p.x>0 {p.y} else {0}; let v = { 3 }; }\n",
        "struct P { x: i64, y: i64 }\nfn main() { let p = P { x: 1, y: 2 }; let e = Empty {}; if p.x > 0 { p.y } else { 0 }; let v = { 3 }; }\n",
    );
    is("fn main() { while 1 { } loop { } }\n", "fn main() { while 1 {} loop {} }\n");
    // Indexing a block's value.
    kept("fn main() { let w = { v }[{ v = b; 0 }..]; let u = &{ v }[0]; }\n");
    is("use m.{ a , b };\nuse n.{c};\n", "use m.{a, b};\nuse n.{c};\n");
}

fn match_arms(_: &Path) {
    is(
        "fn main() {\n    match x {\n        1=>print(\"one\"),\n        2 => { print(\"two\") }\n        Shape.Circle(r) if r>1 => {\n        print(r)\n        }\n        _ =>\n        print(0),\n    }\n}\n",
        "fn main() {\n    match x {\n        1 => print(\"one\"),\n        2 => { print(\"two\") }\n        Shape.Circle(r) if r > 1 => {\n            print(r)\n        }\n        _ =>\n            print(0),\n    }\n}\n",
    );
}

fn multi_line_calls_and_arrays(_: &Path) {
    is(
        "fn main() {\n    print(a,\n          b);\n    let v = [\n        1, 2,\n        3,\n    ];\n    foo(bar(\n    x,\n    ),\n    );\n}\n",
        "fn main() {\n    print(a,\n        b);\n    let v = [\n        1, 2,\n        3,\n    ];\n    foo(bar(\n        x,\n    ),\n    );\n}\n",
    );
    is("fn f(a: i64,\nb: i64)\n-> i64\n{\na + b\n}\n", "fn f(a: i64,\n    b: i64)\n    -> i64 {\n    a + b\n}\n");
}

fn continuation_lines(_: &Path) {
    // A statement's later lines are one level in; a construct's braces
    // stay with its first line.
    is(
        "fn main() {\nlet x = a +\nb +\nc;\nwhile a &&\nb {\nx();\n}\nlet p =\nPoint {\nx: 1,\n};\nlet y = foo()\n.bar();\n}\n",
        "fn main() {\n    let x = a +\n        b +\n        c;\n    while a &&\n        b {\n        x();\n    }\n    let p =\n        Point {\n            x: 1,\n        };\n    let y = foo()\n        .bar();\n}\n",
    );
}

fn devices(_: &Path) {
    is(
        "device Dev at 0xF009_0000 {\nreg data   : R u8 @ 0x00 consuming;   // aligned\nreg status: R u2 @ 0x08 {empty:bit 0,full:bits 2..1}\n  reg kick   : W   @ 0x18 trigger;\ninterrupt tick=0 ack Dev.status=2;\n}\n",
        "device Dev at 0xF009_0000 {\n    reg data   : R u8 @ 0x00 consuming;   // aligned\n    reg status : R u2 @ 0x08 { empty: bit 0, full: bits 2..1 }\n    reg kick   : W   @ 0x18 trigger;\n    interrupt tick = 0 ack Dev.status = 2;\n}\n",
    );
    kept("device D at 0x10 {\n    reg ctl : RW u16 @ 0x00 linux { speed: bits 1..0 as Speed }\n}\n");
}

fn items(_: &Path) {
    is(
        "impl Point{\nfn new(x:i64)->Point{Point{x:x}}\npub fn len(self)->i64{self.x}\nfn bump(var self){self.x+=1;}\n}\n",
        "impl Point {\n    fn new(x: i64) -> Point { Point { x: x } }\n    pub fn len(self) -> i64 { self.x }\n    fn bump(var self) { self.x += 1; }\n}\n",
    );
    is("test fn t(){assert_eq(1,1);}\nextern fn strlen(s:*const u8)->u64;\nexport fn tick(n:i64)->i64{n}\nunsafe fn raw(){}\n", "test fn t() { assert_eq(1, 1); }\nextern fn strlen(s: *const u8) -> u64;\nexport fn tick(n: i64) -> i64 { n }\nunsafe fn raw() {}\n");
    kept("shared var COUNT: i64 = 0;\nevery 10 ms {\n    COUNT += 1;\n}\ninterrupt Timer.tick {\n    critical { x(); }\n}\n");
    kept("fn main() {\n    let Some(v) = f() else { return; };\n    if let Ok(x) = g() { print(x); }\n    while let Some(y) = h()? { print(y); }\n    defer free(p);\n    let r = wait change Board.switches within 5 ms else { 0 };\n}\n");
}

fn attributes_are_kept(_: &Path) {
    // Milestone H: attributes parse (the checker judges them), so the
    // formatter formats around them; a `#` alone is still refused.
    kept("#[test]\nfn main() {}\n");
    assert!(matches!(format("# fn main() {}\n"), Fmt::Syntax(_)));
}

fn line_ends_tabs_and_ends_of_files(_: &Path) {
    // CR LF becomes LF, but inside a string literal (its value).
    is("fn main() {\r\n\tprint(\"a\r\nb\"); // c\r\n}\r\n", "fn main() {\n    print(\"a\r\nb\"); // c\n}\n");
    is("fn main() {\r\n}", "fn main() {\n}\n");
    // Tabs: indentation becomes spaces; inside a string they stay.
    is("fn main() {\n\tif x {\n\t\tprint(\"\t\");\n\t}\n}\n", "fn main() {\n    if x {\n        print(\"\t\");\n    }\n}\n");
    // No newline at the end; blank lines at the start and the end.
    is("fn main() {}", "fn main() {}\n");
    is("\n\n\nfn main() {}\n\n\n\n", "fn main() {}\n");
    // Empty, or only white space: empty.
    is("", "");
    is(" \n\t\n\r\n", "");
    // Trailing white space goes.
    is("fn main() {   \n    x();\t\n}  \n", "fn main() {\n    x();\n}\n");
}

fn blank_lines(_: &Path) {
    is(
        "fn a() {\n\n    x();\n\n\n    y();\n\n}\n\n\n\nfn b() {}\n",
        "fn a() {\n    x();\n\n    y();\n}\n\nfn b() {}\n",
    );
    // After a line ending with `{` and a comment: still the block's start.
    is("fn a() { // c\n\n    x();\n}\n", "fn a() { // c\n    x();\n}\n");
}

fn braces_join_their_line(_: &Path) {
    is("fn main()\n{\n    if x\n    {\n        y();\n    }\n    else\n    {\n    }\n}\n", "fn main() {\n    if x {\n        y();\n    }\n    else {\n    }\n}\n");
    // Not after a comment, `;`, `,`, `}` or an opening bracket.
    kept("fn main() {\n    x();\n    {\n        y();\n    }\n    foo(\n        { 1 },\n        { 2 },\n    );\n}\n");
    kept("fn main() // c\n{\n}\n");
}

fn trailing_comments_keep_their_alignment(_: &Path) {
    // Aligned comments keep their column, moved with the indentation.
    is(
        "fn main() {\n  let a = 1;      // one\n  let bb=2;       // two\n  x();  // one space more than needed\n}\n",
        "fn main() {\n    let a = 1;      // one\n    let bb = 2;     // two\n    x();  // one space more than needed\n}\n",
    );
    // One space stays one; no room: one.
    is("fn main() { let a=1; // one\n let averyverylongname = 2;  // c\n}\n", "fn main() { let a = 1; // one\n    let averyverylongname = 2;  // c\n}\n");
}

/// (Through `klc fmt --check bad.kl`, so that the messages name the file as fmt.rs's `format(bad,
/// "bad.kl")` did.)
fn syntax_errors_are_refused(out_dir: &Path) {
    let dir = out_dir.join("fmt-unit-syntax");
    std::fs::create_dir_all(&dir).unwrap();
    for bad in ["fn main() {\n", "fn main() { let x = ; }\n", "fn main() { \"open }\n", "fn main() { /* open }\n", "fn main() { let c = 'ab'; }\n", "fn main() } {\n"] {
        std::fs::write(dir.join("bad.kl"), bad).unwrap();
        let (code, out, err) = klc_fmt(&["--check", "bad.kl"], "", Some(&dir));
        assert!(code == Some(1) && out.is_empty() && err.contains("klc fmt: bad.kl has syntax errors; it is left as it is") && !internal_error(&err), "{bad:?} gave {code:?}\n{out}{err}");
        let m = &err[err.find('\n').unwrap() + 1..];
        assert!(m.contains("bad.kl:"), "{m}");
        assert_eq!(std::fs::read_to_string(dir.join("bad.kl")).unwrap(), bad, "the file was changed");
    }
}

// (the_check_catches_changed_tokens: dropped. It called fmt.rs's `check` and `same_tokens`, the
// formatter's own guard comparing an input's tokens with its output's, on outputs the formatter
// never makes; the binary has no way to give it two texts. That formatting keeps the tokens is
// `sh6.py props`'s property and frozen.py fmtmut's stored answers.)

/// A unified diff (`--- a`, `+++ b`, `@@ -l,n +l,n @@`, ` `/`-`/`+` lines, `\ No newline`)
/// applied to `old`.
fn apply_diff(old: &str, diff: &str) -> Result<String, String> {
    let old_lines: Vec<&str> = old.split_inclusive('\n').collect();
    let mut out = String::new();
    let mut at = 0;
    let mut lines = diff.split_inclusive('\n').peekable();
    let (Some(a), Some(b)) = (lines.next(), lines.next()) else { return if diff.is_empty() { Ok(old.to_string()) } else { Err("no header".into()) } };
    if !a.starts_with("--- ") || !b.starts_with("+++ ") {
        return Err(format!("a bad header: {a}{b}"));
    }
    while let Some(h) = lines.next() {
        let nums = h.strip_prefix("@@ -").and_then(|r| r.strip_suffix(" @@\n")).ok_or_else(|| format!("not a hunk header: {h}"))?;
        let (o, _) = nums.split_once(" +").ok_or("a bad hunk header")?;
        let (start, count) = match o.split_once(',') {
            Some((s, c)) => (s.parse::<usize>().map_err(|e| e.to_string())?, c.parse::<usize>().map_err(|e| e.to_string())?),
            None => (o.parse::<usize>().map_err(|e| e.to_string())?, 1),
        };
        let first = if count == 0 { start } else { start - 1 };
        if first < at || first > old_lines.len() {
            return Err(format!("hunk {h} out of order"));
        }
        out.extend(old_lines[at..first].iter().copied());
        at = first;
        let mut last = "";
        while let Some(l) = lines.peek().copied() {
            if l.starts_with("@@") {
                break;
            }
            lines.next();
            let (tag, text) = l.split_at(1);
            let before = last;
            last = tag;
            let last = before;
            match tag {
                " " => {
                    if old_lines.get(at) != Some(&text) {
                        return Err(format!("context {text:?} isn't line {} of the input", at + 1));
                    }
                    out.push_str(text);
                    at += 1;
                }
                "-" => {
                    if old_lines.get(at).map(|x| x.trim_end_matches('\n')) != Some(text.trim_end_matches('\n')) {
                        return Err(format!("removed {text:?} isn't line {} of the input", at + 1));
                    }
                    at += 1;
                }
                "+" => out.push_str(text),
                // The line before has no newline: an added one loses it.
                "\\" => {
                    if last == "+" && out.ends_with('\n') {
                        out.pop();
                    }
                }
                _ => return Err(format!("a bad diff line {l:?}")),
            }
        }
    }
    out.extend(old_lines[at..].iter().copied());
    Ok(out)
}

/// fmt.rs's `unified_diff` and `hunks`, through `klc fmt --diff` (which prints `unified_diff` of a
/// file and its formatted text). The original's inputs ("a\nb\nc\nd\n") aren't Kl: here Kl
/// files whose formatting makes the same kinds of change.
fn diffs(out_dir: &Path) {
    let dir = out_dir.join("fmt-unit-diffs");
    std::fs::create_dir_all(&dir).unwrap();
    let diff = |name: &str, text: &str| -> (Option<i32>, String) {
        std::fs::write(dir.join(name), text).unwrap();
        let (code, out, err) = klc_fmt(&["--diff", name], "", Some(&dir));
        assert!(err.is_empty(), "{name}: {err}");
        (code, out)
    };
    // The same: no diff.
    let a = "fn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n";
    assert_eq!(diff("x", a), (Some(0), String::new()));
    // A line changed (and, here, made two): one hunk with its context.
    let b = "fn a() {}\n#[derive(Ord)] struct B { }\nfn c() {}\nfn d() {}\n";
    assert_eq!(diff("x", b), (Some(1), "--- x\n+++ x (formatted)\n@@ -1,4 +1,5 @@\n fn a() {}\n-#[derive(Ord)] struct B { }\n+#[derive(Ord)]\n+struct B {}\n fn c() {}\n fn d() {}\n".to_string()));
    // No newline at the end.
    assert_eq!(diff("x", "fn a() {}"), (Some(1), "--- x\n+++ x (formatted)\n@@ -1 +1 @@\n-fn a() {}\n\\ No newline at end of file\n+fn a() {}\n".to_string()));
    // Far apart: two hunks.
    let long: String = (0..20).map(|i| format!("fn f{i}() {{}}\n")).collect();
    let changed = long.replace("fn f2() {}\n", "fn  f2() {}\n").replace("fn f17() {}\n", "fn f17( ) {}\n");
    let (code, d) = diff("x", &changed);
    assert_eq!((code, d.matches("@@ -").count()), (Some(1), 2), "{d}");
    // Any edit script turns a into b: here the diff of random inputs, applied to them, gives
    // what `--stdin` makes of them.
    let pick = ["fn a() {}\n", "fn  a() {}\n", "fn b() {}\n", "fn b( ) {}\n"];
    let mut rng = Rng(7);
    for i in 0..200 {
        let a: String = (0..rng.below(12)).map(|_| pick[rng.below(4)]).collect();
        let (code, d) = diff("x", &a);
        let want = f(&a);
        assert_eq!(code, Some(if want == a { 0 } else { 1 }), "round {i}: --diff's status\n{a}");
        let got = apply_diff(&a, &d).unwrap_or_else(|e| panic!("round {i}: {e}\n--- input\n{a}--- diff\n{d}"));
        assert_eq!(got, want, "round {i}\n--- input\n{a}--- diff\n{d}");
    }
}

// ---- the repository --------------------------------------------------

fn repo() -> PathBuf {
    crate::repo().to_path_buf()
}

/// A directory's .kl files, recursively, sorted; not hidden directories, cache directories or
/// symbolic links (fmt.rs's `walk`).
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if dir.join("CACHEDIR.TAG").exists() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() || name.starts_with('.') {
            continue;
        }
        if ft.is_dir() {
            walk(&e.path(), out);
        } else if ft.is_file() && name.ends_with(".kl") {
            out.push(e.path());
        }
    }
}

/// Every .kl file of the repository (not target/).
fn kl_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for d in ["examples", "lib", "tests", "docs", "editors"] {
        walk(&repo().join(d), &mut out);
    }
    out
}

/// A Markdown text's fenced blocks: (line of the opening fence, its info
/// words, the text inside, each line with its newline).
fn fences(text: &str) -> Vec<(usize, Vec<&str>, String)> {
    let mut out = Vec::new();
    let mut cur: Option<(usize, Vec<&str>, String)> = None;
    for (i, l) in text.lines().enumerate() {
        match cur.as_mut() {
            Some(_) if l == "```" => out.push(cur.take().unwrap()),
            Some((_, _, body)) => {
                body.push_str(l);
                body.push('\n');
            }
            None => {
                // (CommonMark: a backtick fence's info has no backtick, as tests/guide/mod.rs `blocks`.)
                if let Some(info) = l.strip_prefix("```").filter(|_| !l.trim_start_matches('`').contains('`')) {
                    cur = Some((i + 1, info.split_whitespace().collect(), String::new()));
                }
            }
        }
    }
    out
}

/// The guide's `kl` fences (not `fragment`s): (where, text).
fn guide_fences() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut mds: Vec<PathBuf> = std::fs::read_dir(repo().join("docs/guide")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "md")).collect();
    mds.sort();
    for md in mds {
        let text = std::fs::read_to_string(&md).unwrap();
        for (at, info, body) in fences(&text) {
            if info.first().is_some_and(|w| *w == "kl") && !info.contains(&"fragment") {
                out.push((format!("{}:{at}", md.display()), body));
            }
        }
    }
    out
}

/// The property over the repository: formatting is idempotent; only files with syntax errors
/// (tests/fail, tests/fmt, tests/lsp/sites, tests/lsp/rnfix/broken, `fail` fences) are refused, fewer than 82 of
/// tests/fail and the guide (two of them MF1's: folders_syntax, folders_private; three HQ1's and HQ2's: queue_init,
/// queue_no_length, queue_within_syntax; two TK1's: wait_time_syntax, wait_time_us; one DT1's: ready_rule_order; one DT3's: device_type;
/// two HT's: mock_time_joined, mock_time_sum; two TK2's: task_errors, task_result). (The suite's `klc fmt: every .kl file and guide fence is formatted`
/// checks that every other file and fence is formatted already, which is idempotence for them;
/// here every file `klc fmt --check` lists, tests/fmt's and tests/lsp/sites', is formatted twice
/// through `--stdin`. The tokens kept, which the original checked with fmt.rs's `elems`, are
/// `sh6.py props`'s property: the binary has no lexer to ask.)
fn repository_formats_idempotently(_: &Path) {
    let files = kl_files();
    // (tests/fail has a file that isn't UTF-8, which klc fmt refuses.)
    let readable = files.iter().filter(|p| std::fs::read_to_string(p).is_ok()).count();
    assert!(readable > 400, "only {readable} files");
    let rel: Vec<String> = files.iter().map(|p| p.strip_prefix(repo()).unwrap().display().to_string()).collect();
    let (code, out, err) = klc_fmt(&["--check", "examples", "lib", "tests", "docs", "editors"], "", Some(&repo()));
    // (1: tests/fail's files with syntax errors, and tests/fmt's inputs.)
    assert!(code == Some(1) && !internal_error(&err) && !err.contains("panicked"), "{code:?}\n{err}");
    let mut refused = 0;
    for l in err.lines().filter(|l| l.starts_with("klc fmt: ")) {
        let Some(name) = l.strip_prefix("klc fmt: ").and_then(|r| r.strip_suffix(" has syntax errors; it is left as it is")) else {
            assert!(l.contains("tests/fail/") && l.contains(": invalid UTF-8 (byte 0x"), "{l}");
            continue;
        };
        assert!(["tests/fail/", "docs/guide/", "tests/fmt/", "tests/lsp/sites/", "tests/lsp/rnfix/broken/"].iter().any(|d| name.contains(d)), "{name} has syntax errors");
        refused += usize::from(name.contains("tests/fail/") || name.contains("docs/guide/"));
    }
    // The files it would change: formatted, then formatted again unchanged.
    for name in out.lines() {
        assert!(rel.iter().any(|r| r == name), "--check listed {name}, not a file of the walk");
        let text = std::fs::read_to_string(repo().join(name)).unwrap();
        match format(&text) {
            Fmt::Ok(once) => match format(&once) {
                Fmt::Ok(again) => assert_eq!(again, once, "{name}: not idempotent"),
                e => panic!("{name}: the output doesn't format: {e:?}"),
            },
            e => panic!("{name}: --check listed it, --stdin gave {e:?}"),
        }
    }
    for (name, text) in guide_fences() {
        match format(&text) {
            Fmt::Ok(once) => assert_eq!(f(&once), once, "{name}: not idempotent"),
            Fmt::Syntax(_) => refused += 1,
            Fmt::Other(m) => panic!("{name}: {m}"),
        }
    }
    assert!(refused < 82, "{refused} refused");
}

// ---- fuzzing ---------------------------------------------------------

/// xorshift64*: deterministic, so a failure can be replayed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

/// Bits of text a mutation inserts.
const SNIPPETS: [&str; 30] = [
    " ", "\n", "\n\n\n", "\t", "\r\n", "  ", "{", "}", "(", ")", "[", "]", "//", "/*", "*/", "\"", "'", "-", "<", ">", ">>", "&", "*", ".", "..", ";", ",", "// c\n", "/* c */", "'a'",
];

/// One mutation of `s`.
fn mutate(s: &str, rng: &mut Rng) -> String {
    let b = s.as_bytes();
    let mut at = rng.below(b.len() + 1);
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    match rng.below(6) {
        // Insert a snippet.
        0 | 1 => format!("{}{}{}", &s[..at], SNIPPETS[rng.below(SNIPPETS.len())], &s[at..]),
        // Delete a few bytes.
        2 => {
            let mut end = (at + 1 + rng.below(4)).min(s.len());
            while !s.is_char_boundary(end) {
                end += 1;
            }
            format!("{}{}", &s[..at], &s[end..])
        }
        // Re-space: every run of spaces or tabs, or line breaks, changed.
        3 => {
            let mut out = String::new();
            for c in s.chars() {
                match c {
                    ' ' | '\t' => match rng.below(4) {
                        0 => {}
                        1 => out.push_str("   "),
                        2 => out.push('\t'),
                        _ => out.push(' '),
                    },
                    '\n' if rng.below(5) == 0 => out.push_str("\n\n"),
                    c => out.push(c),
                }
            }
            out
        }
        // Indent every line by a random amount.
        4 => s.lines().map(|l| format!("{}{}\n", " ".repeat(rng.below(9)), l.trim_start())).collect(),
        // Join a line with the next.
        _ => match s[at..].find('\n') {
            Some(i) => format!("{}{}", &s[..at + i], &s[at + i + 1..]),
            None => s.to_string(),
        },
    }
}

/// Mutated repository files never make the formatter crash or fail inside (an internal error,
/// which is how fmt.rs reports changed tokens); whatever formats is formatted again unchanged.
/// KL_FMT_FUZZ sets the number of mutants (4000), KL_FMT_FUZZ_SEED the generator's seed. (The
/// same mutants as the original's: its generator and files, each through `klc fmt --stdin`.
/// frozen.py fmtmut stores one sh6.py mutant of each file; these are other mutations, more of
/// them, and of the large files too.)
fn fuzz_mutations(_: &Path) {
    let files = kl_files();
    let rounds: usize = std::env::var("KL_FMT_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(4000);
    let seed = std::env::var("KL_FMT_FUZZ_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x9e37_79b9_7f4a_7c15);
    let mut rng = Rng(seed | 1);
    let texts: Vec<String> = files.iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect();
    let mut formatted = 0;
    for i in 0..rounds {
        let mut s = texts[rng.below(texts.len())].clone();
        for _ in 0..1 + rng.below(3) {
            s = mutate(&s, &mut rng);
        }
        match format(&s) {
            Fmt::Other(m) => panic!("round {i}: {m}\n--- input\n{s}"),
            Fmt::Syntax(_) => {}
            Fmt::Ok(out) => {
                formatted += 1;
                let again = match format(&out) {
                    Fmt::Ok(o) => o,
                    e => panic!("round {i}: the output doesn't format: {e:?}\n{out}"),
                };
                assert_eq!(again, out, "round {i}: not idempotent\n--- input\n{s}");
            }
        }
    }
    assert!(formatted * 4 > rounds, "only {formatted} of {rounds} mutants formatted");
}

/// Inputs the fuzzer (and the review) found, kept as regressions.
fn fuzz_regressions(_: &Path) {
    for (src, want) in REGRESSIONS {
        is(src, want);
    }
}

const REGRESSIONS: &[(&str, &str)] = &[
    // A `{` joining a line keeps nothing of its own column.
    ("fn main()\n{        // c\n}\n", "fn main() { // c\n}\n"),
    // `> >` stays two tokens.
    ("fn f(x: Option<Option<i64> >) {}\n", "fn f(x: Option<Option<i64> >) {}\n"),
    // `>=` after type arguments is one token: kept.
    ("fn main() { let x: Option<i64>= None; }\n", "fn main() { let x: Option<i64>= None; }\n"),
    // An aligned comment after `(` with no room: no space (the rule's), so
    // that formatting again gives the same.
    ("fn main() { x=f(  /* c */\n1); }\n", "fn main() { x = f(/* c */\n    1); }\n"),
    ("fn main() { x=f( /* c */\n1); }\n", "fn main() { x = f(/* c */\n    1); }\n"),
    ("fn main() {  x=f(   /* c */\n1); }\n", "fn main() { x = f(  /* c */\n    1); }\n"),
];

// ---- the review's findings (Z7) -----------------------------------------

/// Columns are measured going forward: a long line costs its length, not
/// its length squared (a 1 MB line took 309 s). 200 KB in one line, with
/// comments, must take well under the bound even in a debug build on a
/// loaded machine (about 0.2 s here; quadratic, minutes).
fn long_lines_are_linear(_: &Path) {
    let mut line = String::from("fn main() { let a = [");
    for i in 0..30000 {
        line.push_str(&format!("{} /* {i} */,", i % 100));
    }
    line.push_str("]; print(a[0]); } // the end\n");
    assert!(line.len() > 200_000);
    let t = std::time::Instant::now();
    let out = match format(&line) {
        Fmt::Ok(o) => o,
        e => panic!("{e:?}"),
    };
    let took = t.elapsed();
    assert!(out.starts_with("fn main() { let a = [0 /* 0 */, 1 /* 1 */,"));
    assert!(took.as_secs_f64() < 10.0, "200 KB in one line took {took:?}");
}

/// (Through `klc fmt --check t.kl`, so that the messages name the file as `format(src, "t.kl")`'s
/// did.)
fn lone_cr_is_refused(out_dir: &Path) {
    let dir = out_dir.join("fmt-unit-cr");
    std::fs::create_dir_all(&dir).unwrap();
    for (src, at) in [("fn main() {\r    print(1);\r}\r", "t.kl:1:12"), ("fn main() {} // a\rb\n", "t.kl:1:18"), ("fn main() {}\r\n\r", "t.kl:2:1")] {
        std::fs::write(dir.join("t.kl"), src).unwrap();
        let (code, out, m) = klc_fmt(&["--check", "t.kl"], "", Some(&dir));
        assert!(code == Some(1) && out.is_empty() && m.contains("t.kl has syntax errors") && !m.contains("internal error"), "{src:?} gave {code:?}\n{out}{m}");
        assert!(m.contains(&format!("{at}: error: a lone CR line ending")), "{m}");
    }
    // Inside a string literal a CR is the string's: kept.
    is("fn main() { print(\"a\rb\"); }\n", "fn main() { print(\"a\rb\"); }\n");
    is("fn main() {\r\n}\r\n", "fn main() {\n}\n");
}

/// A language server (`klc lsp`) driven over its stdin and stdout, as tests/lsp's `Session`.
pub struct Lsp {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u32,
}

impl Lsp {
    /// A server, initialized.
    pub fn start() -> Lsp {
        let mut child = Command::new(KLC).arg("lsp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("can't run klc lsp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut s = Lsp { child, stdin, stdout, next: 1 };
        s.request("initialize", r#"{"processId":null,"capabilities":{},"initializationOptions":{"target":"x86_64-linux"}}"#);
        s.notify("initialized", "{}");
        s
    }

    fn send(&mut self, body: &str) {
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn recv(&mut self) -> String {
        let mut len = None;
        loop {
            let mut line = String::new();
            assert!(self.stdout.read_line(&mut line).unwrap() > 0, "klc lsp closed its output");
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(v) = line.strip_prefix("Content-Length:") {
                len = v.trim().parse::<usize>().ok();
            }
        }
        let mut body = vec![0; len.expect("a message without Content-Length")];
        self.stdout.read_exact(&mut body).unwrap();
        String::from_utf8(body).expect("a message that isn't UTF-8")
    }

    pub fn notify(&mut self, method: &str, params: &str) {
        self.send(&format!(r#"{{"jsonrpc":"2.0","method":"{method}","params":{params}}}"#));
    }

    /// A request; its response's `result`.
    pub fn request(&mut self, method: &str, params: &str) -> Json {
        let id = self.next;
        self.next += 1;
        self.send(&format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#));
        loop {
            let m = self.recv();
            let j = Json::parse(&m).unwrap_or_else(|e| panic!("{e}: {m}"));
            if j.get("id").num() == Some(f64::from(id)) {
                assert!(j.get("error").is_null(), "{method}: {m}");
                return j.get("result").clone();
            }
        }
    }

    pub fn open(&mut self, uri: &str, version: u32, text: &str) {
        self.notify("textDocument/didOpen", &format!(r#"{{"textDocument":{{"uri":{},"languageId":"kl","version":{version},"text":{}}}}}"#, q(uri), q(text)));
    }

    pub fn close(&mut self, uri: &str) {
        self.notify("textDocument/didClose", &format!(r#"{{"textDocument":{{"uri":{}}}}}"#, q(uri)));
    }

    /// Shut down and wait for the server to exit.
    pub fn finish(mut self) {
        self.request("shutdown", "null");
        self.notify("exit", "null");
        let st = self.child.wait().unwrap();
        assert_eq!(st.code(), Some(0), "klc lsp ended with {st:?}");
    }
}

impl Drop for Lsp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A JSON string literal.
pub fn q(s: &str) -> String {
    Json::Str(s.to_string()).to_string()
}

/// The (line, character) of an LSP position.
fn position(j: &Json) -> (usize, usize) {
    (j.get("line").num().unwrap() as usize, j.get("character").num().unwrap() as usize)
}

/// `text` with the LSP text edits `edits` made (lines end at LF; the texts are ASCII, so a
/// character is a byte).
fn apply_edits(text: &str, edits: &Json) -> String {
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let off = |(l, c): (usize, usize)| if l < starts.len() { (starts[l] + c).min(text.len()) } else { text.len() };
    let mut es: Vec<(usize, usize, String)> = edits.arr().iter().map(|e| (off(position(e.get("range").get("start"))), off(position(e.get("range").get("end"))), e.get("newText").str().unwrap().to_string())).collect();
    es.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = text.to_string();
    for (a, b, t) in es {
        out.replace_range(a..b, &t);
    }
    out
}

/// `textDocument/formatting` of a document with `text`, its edits made.
fn lsp_formatted(s: &mut Lsp, uri: &str, text: &str) -> (usize, String) {
    s.open(uri, 1, text);
    let edits = s.request("textDocument/formatting", &format!(r#"{{"textDocument":{{"uri":{}}},"options":{{"tabSize":4,"insertSpaces":true}}}}"#, q(uri)));
    s.close(uri);
    (edits.arr().len(), apply_edits(text, &edits))
}

/// fmt.rs's `format_with(src, name, crlf)` and `uses_crlf`: the language server formats a CR LF
/// document (one whose first line ends with CR LF) with CR LF line ends.
fn crlf_output_for_the_language_server(_: &Path) {
    let mut s = Lsp::start();
    let uri = "file:///tmp/kl-fmt-unit/t.kl";
    let ok = "fn main() {\r\n    let x = 1; // one\r\n    /* a\r\n       b */\r\n    print(\"s\nt\");\r\n}\r\n";
    // (uses_crlf: a document whose first line ends with LF, or that has none, is LF.)
    assert_eq!(lsp_formatted(&mut s, uri, "fn main() {\nlet x=1;\r\n}\r\n").1, "fn main() {\n    let x = 1;\n}\n");
    assert_eq!(lsp_formatted(&mut s, uri, "fn main(){}").1, "fn main() {}\n");
    assert_eq!(lsp_formatted(&mut s, uri, ok), (0, ok.to_string()));
    assert_eq!(lsp_formatted(&mut s, uri, "fn main()\r\n{\r\nlet x=1;\r\n\r\n\r\n}\r\n").1, "fn main() {\r\n    let x = 1;\r\n}\r\n");
    // The string's LF stays an LF.
    assert_eq!(lsp_formatted(&mut s, uri, "fn main() {\r\nprint(\"s\nt\");\r\n}").1, "fn main() {\r\n    print(\"s\nt\");\r\n}\r\n");
    s.finish();
}

/// The alignment rule needs two spaces before the comment in the input:
/// with one, the comment keeps one, however the code before it shrinks.
fn one_space_before_a_comment_is_not_alignment(_: &Path) {
    is("fn main() { a  =  1; // c\n}\n", "fn main() { a = 1; // c\n}\n");
}

/// fmt.rs's `range_hunks(old, new, start, end, end_at_line_start)`, through
/// `textDocument/rangeFormatting`: its edits are the hunks it keeps, each starting at its line.
fn range_hunks_take_the_range_lines(_: &Path) {
    let a = "fn main() {\nlet x=1;\n    print(1);\nlet y=2;\n    print(2);\nlet z=3;\n}\n";
    let mut s = Lsp::start();
    let uri = "file:///tmp/kl-fmt-unit/r.kl";
    s.open(uri, 1, a);
    let mut starts = |l0: usize, l1: usize, c1: usize| -> Vec<usize> {
        let r = s.request("textDocument/rangeFormatting", &format!(r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":{l0},"character":0}},"end":{{"line":{l1},"character":{c1}}}}},"options":{{"tabSize":4,"insertSpaces":true}}}}"#, q(uri)));
        r.arr().iter().map(|e| position(e.get("range").get("start")).0).collect()
    };
    // Lines 1 to the start of line 3: line 1 only (and not line 3).
    assert_eq!(starts(1, 3, 0), vec![1]);
    // Up to a character of line 3: lines 1 and 3.
    assert_eq!(starts(1, 3, 1), vec![1, 3]);
    // A range of one line ending at character 0 of that line keeps it.
    assert_eq!(starts(5, 5, 0), vec![5]);
    // (Hunks that alone would change the tokens are refused: dropped. The original gave
    // range_hunks two texts that aren't a text and its formatting; the server only ever compares a
    // document with what fmt makes of it.)
    s.finish();
}

// (the_temporary_file_is_exclusive_and_removed_on_an_error: dropped. It called fmt.rs's
// `write_atomically` on a path that is a directory (the command line walks a directory instead)
// and planted a symbolic link at the temporary file's name, `.NAME.klc-fmt-PID.tmp`, which holds
// the formatting process's id, unknown before it runs. The suite's `klc fmt: the command line`
// checks that no temporary file is left after a run with a file it refuses, a read-only file and
// links.)

fn quick_syntax(_: &Path) {
    // Milestone Q: tuples, tuple and struct patterns, labelled blocks,
    // ranges with adapters, `t.0`.
    is(
        "fn f(t:( i64 ,str ),u:(i64 ,))->(i64,(bool ,str)) {\n    let ( a , b )=t;\n    let Point{x,y:_,..}=p;\n    (u . 0,( true,b ))\n}\n",
        "fn f(t: (i64, str), u: (i64,)) -> (i64, (bool, str)) {\n    let (a, b) = t;\n    let Point { x, y: _, .. } = p;\n    (u.0, (true, b))\n}\n",
    );
    is("fn main() {\n    let v='a:{ break 'a 1; };\n}\n", "fn main() {\n    let v = 'a: { break 'a 1; };\n}\n");
    is("fn main() {\n    for i in ( 0..n ).rev( ).step_by( 2 ) {}\n}\n", "fn main() {\n    for i in (0..n).rev().step_by(2) {}\n}\n");
    kept("fn main() {\n    match o {\n        Some((1, \"a\") | (2, _)) => {}\n        Err(E.A | E.B) => {}\n        Point { x: 0, .. } => {}\n        _ => {}\n    }\n    for (k, v) in pairs {}\n    let t = (1,);\n}\n");
}

fn pattern_syntax_q2(_: &Path) {
    // Milestone Q2: range patterns, `x @ p`, `..` in tuple and variant
    // patterns, spaced as rustfmt spaces them.
    is(
        "fn main() {\n    match n {\n        1 ..= 5|'a' ..='z' => {}\n        i64.MIN .. 0 => {}\n        100 .. => {}\n        x@ Some( _ ) => {}\n        y @ ( 1|2 ) => {}\n        _ => {}\n    }\n}\n",
        "fn main() {\n    match n {\n        1..=5 | 'a'..='z' => {}\n        i64.MIN..0 => {}\n        100.. => {}\n        x @ Some(_) => {}\n        y @ (1 | 2) => {}\n        _ => {}\n    }\n}\n",
    );
    is(
        "fn main() {\n    let ( a ,.. ,z )=t;\n    let (.. , y)=t;\n    match o {\n        Some( .. )=>{}\n        E.V( x , .. )|E.W(.., -1)=>{}\n        0|..= 9|.. -5=>{}\n        n@ 10 ..=u8.MAX=>{}\n    }\n}\n",
        "fn main() {\n    let (a, .., z) = t;\n    let (.., y) = t;\n    match o {\n        Some(..) => {}\n        E.V(x, ..) | E.W(.., -1) => {}\n        0 | ..=9 | ..-5 => {}\n        n @ 10..=u8.MAX => {}\n    }\n}\n",
    );
    kept("fn main() {\n    if let p @ (1, ..) = t {}\n    while let Some(k @ 0..10) = it.next() {}\n    let Some(v @ 1..) = o else { return; };\n    for (i, ..) in pairs {}\n    let (..) = t;\n}\n");
}

fn range_values_q2(_: &Path) {
    // Milestone Q2: range values, `..` and `..=` tight, as rustfmt writes
    // them; their types written as `Option<T>` is.
    is(
        "fn f(r : Range< i64 >) -> RangeInclusive <u8>{\n    0 ..= 9\n}\nfn main() {\n    let r = 0 .. 10;\n    let q=( a+1 )..=( b-1 );\n    let s: [2]Range<u8> = [ 1..2 , 3 .. 4 ];\n    for i in r .rev( ).step_by( 2 ) {}\n    print(r.contains( 3 ), q.len());\n}\n",
        "fn f(r: Range<i64>) -> RangeInclusive<u8> {\n    0..=9\n}\nfn main() {\n    let r = 0..10;\n    let q = (a + 1)..=(b - 1);\n    let s: [2]Range<u8> = [1..2, 3..4];\n    for i in r.rev().step_by(2) {}\n    print(r.contains(3), q.len());\n}\n",
    );
    kept("struct S {\n    at: Range<u64>,\n}\n\nlet R: Range<i64> = -5..5;\n\nfn main() {\n    var r = S { at: 0..n * 2 };\n    r.at.end = 3;\n    let big = i64.MIN..=i64.MAX;\n    let e = r.at == (0..3);\n}\n");
}

fn float_literals(_: &Path) {
    // Milestone N: a float literal is one token, written as it was.
    is("fn main() {\n    let x=1.5e-3*2.0 ;\n    let y = - 0.5;\n    let t = p.0.1;\n}\n", "fn main() {\n    let x = 1.5e-3 * 2.0;\n    let y = -0.5;\n    let t = p.0.1;\n}\n");
    // A tuple field of an integer literal keeps its space: `0.0` would be
    // a float (found by fuzz_mutations).
    is("fn main() {\n    let x = f(0  .0, t.0.1);\n}\n", "fn main() {\n    let x = f(0 .0, t.0.1);\n}\n");
    kept("fn main() {\n    let a = 1_000.25E+10;\n    let b = 2.5.round() + f64.PI + 1e5;\n    for i in 0..2 {}\n}\n");
}

fn hardware_syntax(_: &Path) {
    // Milestone H: attributes, layout queries, address casts.
    is(
        "# [ repr ( C , packed ) ]\nstruct H { a: u8 }\n#[align( 32 )]\n#[ unsafe ( link_section=\".dma\" ) ]\nvar B: [ 4 ]u8 = [0; 4];\n",
        "#[repr(C, packed)]\nstruct H { a: u8 }\n#[align(32)]\n#[unsafe(link_section = \".dma\")]\nvar B: [4]u8 = [0; 4];\n",
    );
    // Milestone H review: the unsafe spelling is kept as written.
    kept("#[unsafe(link_section = \".kl_dma\")]\nvar C: u8 = 0;\n\nunsafe fn f() {}\n");
    is(
        "fn main() {\n    let n = size_of( H ) + align_of(( u8 , u32 )) + offset_of( H , a );\n    let a = &x as u64;\n}\n",
        "fn main() {\n    let n = size_of(H) + align_of((u8, u32)) + offset_of(H, a);\n    let a = &x as u64;\n}\n",
    );
    kept("#[repr(align(16))]\npub struct D {\n    a: u32,\n}\n\n#[intrinsic]\npub fn cycle() -> u64;\n");
    // Milestone Q2: `packed(N)`.
    is("#[ repr ( C, packed ( 4 ) ) ]\nstruct P { a: u8 }\n", "#[repr(C, packed(4))]\nstruct P { a: u8 }\n");
}

fn c_interop_q2(_: &Path) {
    // Milestone Q2: `...` of a variadic `extern fn`.
    is("extern fn printf(fmt: *const u8,...) -> i32;\nextern fn f(n: i32 , ... );\n", "extern fn printf(fmt: *const u8, ...) -> i32;\nextern fn f(n: i32, ...);\n");
    kept("extern fn printf(\n    fmt: *const u8,\n    ...\n) -> i32;\n");
    // C globals.
    is("extern  let  limit :i32 ;\npub extern var   counter: [ 4 ]i64;\n", "extern let limit: i32;\npub extern var counter: [4]i64;\n");
}

fn unions_bitfields_q2(_: &Path) {
    // Milestone Q2: unions (a contextual word) and bitfields.
    is("union  Num{i:i64,f :f64}\npub   union W { n: u32 }\n", "union Num { i: i64, f: f64 }\npub union W { n: u32 }\n");
    kept("#[repr(C)]\nunion Num {\n    i: i64,\n    f: f64,\n}\n");
    is("struct F { a: u8   bits  3, _ :u32 bits 0,b:bool bits 1 }\n", "struct F { a: u8 bits 3, _: u32 bits 0, b: bool bits 1 }\n");
    kept("struct F {\n    a: u8 bits 3, // the mode\n    _: u32 bits 0,\n    level: i16 bits 9,\n}\n");
    // `union` as a name stays one.
    is("fn main() { let union=Num{i:1}; let u = union; }\n", "fn main() { let union = Num { i: 1 }; let u = union; }\n");
}

/// `#[derive(...)]` goes on the line before its struct or enum (plan
/// §25.2; milestone W's review, T23), a `pub` one too; a comment after it
/// stays; U's `#[repr(C)] struct S` on one line stays as it was. A
/// trailing comma is kept, as everywhere (`f(1, 2,)`): the formatter never
/// changes a token.
fn traits_review_d_derive_line(_: &Path) {
    is("#[derive(PartialOrd)] struct P { x: i64 }\n", "#[derive(PartialOrd)]\nstruct P { x: i64 }\n");
    is("#[derive(PartialOrd, Ord)] pub enum E { A, B }\n", "#[derive(PartialOrd, Ord)]\npub enum E { A, B }\n");
    is("#[derive(PartialOrd, Ord, )]\nstruct A { x: i64 }\n", "#[derive(PartialOrd, Ord,)]\nstruct A { x: i64 }\n");
    is("#[repr(C)] #[derive(PartialOrd)] struct Q { x: i64 }\n", "#[repr(C)] #[derive(PartialOrd)]\nstruct Q { x: i64 }\n");
    kept("#[derive(Ord)] // the order of its fields\nstruct V { a: i64 }\n");
    kept("#[repr(C)] struct S { x: i64 }\n");
}

/// The lint attributes before an `impl`, a trait and their methods (L1b, SELF_HOSTING_PLAN §90):
/// kept where they are written, as `#[repr(C)] struct S` is (only `derive` takes a line of its
/// own), and indented with the method.
fn lint_attributes(_: &Path) {
    is(
        "#[allow( dead_code )] impl P{\n#[deny(unused)] pub fn b(self)->i64{ self.x }\n    #[warn(dead_code)]\n        fn a(self) -> i64 { self.x }\n}\n",
        "#[allow(dead_code)] impl P {\n    #[deny(unused)] pub fn b(self) -> i64 { self.x }\n    #[warn(dead_code)]\n    fn a(self) -> i64 { self.x }\n}\n",
    );
    is(
        "#[warn(style)]\npub trait T{\n#[allow(unused_variable)]\nfn t(self)->i64 { let a=1; 0 }\n}\n#[deny(all)] impl T for P {\n  #[allow(all)]   fn t(self) -> i64 {0}\n}\n",
        "#[warn(style)]\npub trait T {\n    #[allow(unused_variable)]\n    fn t(self) -> i64 { let a = 1; 0 }\n}\n#[deny(all)] impl T for P {\n    #[allow(all)] fn t(self) -> i64 { 0 }\n}\n",
    );
    kept("#[allow(x)] #[warn(y)]\nimpl<T> S<T> {\n    #[allow(a, b)]\n    #[deny(c)]\n    unsafe fn u(self) {}\n}\n");
}

/// Milestone I's forms (plan §28.2): generic traits and their defaults,
/// associated types and constants, bindings, projections, the qualified
/// form (`<<` split), `where` in rustfmt's layout.
fn generic_traits(_: &Path) {
    kept("pub trait Add<Rhs = Self> {\n    type Output;\n    fn add(self: Self, rhs: Rhs) -> Self.Output;\n}\ntrait Bounded {\n    let MIN: Self;\n    let BITS: u32 = 32;\n}\n");
    kept("impl From<i16> for Fixed {\n    fn from(x: i16) -> Fixed { Fixed { bits: x as i32 << 16 } }\n}\nimpl Iterator for Fib {\n    type Item = u64;\n    fn next(var self) -> Option<u64> { None }\n}\nimpl Fixed {\n    pub let ONE: Fixed = Fixed { bits: 65536 };\n}\n");
    kept("fn total<I: Iterator<Item = u64>>(it: I) -> u64 { 0 }\nfn sum2<T: ops.Add<T, Output = T> + Copy>(a: T, b: T) -> T { a + b }\nfn f<T: Tr>(x: T) -> Option<<T as Tr>.Item> { None }\nfn g<T: X>() { let y = f.<<T as X>.Y>(); let z = <T as From<u16>>.from(3); }\n");
    kept("fn largest<I>(it: I) -> Option<I.Item>\nwhere\n    I: Iterator,\n    I.Item: Ord,\n{\n    None\n}\nimpl<I> Iterator for Take<I>\nwhere\n    I: Iterator\n{\n    type Item = I.Item;\n}\ntrait X {\n    fn m<T>(self) -> T\n    where\n        T: Copy;\n}\n");
    is("trait Tr<A,B=A>:Copy+ops.Add<Output=Self>{\ntype Item:Copy;\nlet C:i64=3;\n}\nfn g<T:Tr<i64,Item=u8>>(x:T)->T.Item where T:Copy{\nlet y=<T as Tr<i64>>.C;\n}\n", "trait Tr<A, B = A>: Copy + ops.Add<Output = Self> {\n    type Item: Copy;\n    let C: i64 = 3;\n}\nfn g<T: Tr<i64, Item = u8>>(x: T) -> T.Item where T: Copy {\n    let y = <T as Tr<i64>>.C;\n}\n");
    is("fn h<T>(x: T) -> T\n    where\n        T: Copy,\n        {\n    x\n}\n", "fn h<T>(x: T) -> T\nwhere\n    T: Copy,\n{\n    x\n}\n");
    // A clause broken anywhere takes the whole layout (the tools review's
    // T20); one on one line stays.
    is("fn e<T>(x: T) -> T where\n    T: Copy {\n    x\n}\n", "fn e<T>(x: T) -> T\nwhere\n    T: Copy\n{\n    x\n}\n");
    is("impl<T> P<T>\nwhere T: Copy\n{\n    fn get(self) -> T where T: PartialOrd { self.a }\n}\n", "impl<T> P<T>\nwhere\n    T: Copy\n{\n    fn get(self) -> T where T: PartialOrd { self.a }\n}\n");
    is("fn d<T, U>(a: T) -> T\nwhere T: ops.Add<U, Output = T> + Copy, U: Copy {\n    a\n}\n", "fn d<T, U>(a: T) -> T\nwhere\n    T: ops.Add<U, Output = T> + Copy,\n    U: Copy\n{\n    a\n}\n");
    is("trait X {\n    fn m<T>(self) -> T where\n        T: Copy, T: Clone;\n}\n", "trait X {\n    fn m<T>(self) -> T\n    where\n        T: Copy,\n        T: Clone;\n}\n");
    is("fn c<T>(a: T) -> T where // why\n    T: Copy {\n    a\n}\n", "fn c<T>(a: T) -> T\nwhere // why\n    T: Copy\n{\n    a\n}\n");
    kept("fn one<T>(a: T) -> T where T: Copy, T: Clone { a }\n");
    // A comment before a type list's `>` has no space after it.
    is("trait Conv<T, U = Self /* default */ > {}\n", "trait Conv<T, U = Self /* default */> {}\n");
}

/// Milestone J's forms (plan §30.3): closures in rustfmt's layout (no
/// space inside the bars, `, ` between parameters), `move`, a return
/// type's block, `| |` kept as two tokens, the `Fn` sugar in bounds, a
/// closure that is a call's last argument "overflowing".
fn closures(_: &Path) {
    kept("fn main() {\n    let f = |x: i64, y| x + 1;\n    let g = move || { count += 1; count };\n    let h = |(a, b), _| -> i64 { a + b };\n    let k = | | 3;\n    let m = || 3;\n    (0..3).for_each(|i| total += i);\n    let r = foo(|x| -x, &y);\n    break (|x| x);\n}\n");
    kept("fn main() {\n    xs.into_iter().for_each(|x| {\n        total += x;\n        print(x, \"\\n\");\n    });\n}\n");
    kept("fn apply<F: Fn(i64) -> i64>(f: F, v: i64) -> i64 { f(v) }\nfn twice<F: FnMut()>(f: F) { var f = f; f(); f(); }\nfn once<F: FnOnce() -> String + Copy>(f: F) -> String\nwhere\n    F: FnMut(*const i64, *const i64) -> cmp.Ordering,\n{\n    f()\n}\n");
    is("fn apply<F:Fn( i64 , u8 )->i64>(f: F) {}\n", "fn apply<F: Fn(i64, u8) -> i64>(f: F) {}\n");
    is("fn main() { let f = | x : i64 , y | x+1; let g = move||{ 1 }; let h = |( a, b ) , _ |->i64{ a }; }\n", "fn main() { let f = |x: i64, y| x + 1; let g = move || { 1 }; let h = |(a, b), _| -> i64 { a }; }\n");
    is("fn main() { let f = |x|-x; let g = || -1; }\n", "fn main() { let f = |x| -x; let g = || -1; }\n");
    // `move` as an ordinary name keeps its spacing: `move | x` is an `|`.
    kept("fn main() {\n    let move = 3;\n    print(move | x, move || y);\n}\n");
}

/// Milestone Y's forms (plan §36.3, §36.11): `dyn` types as written, `box
/// e` with one space and the parentheses precedence needs.
fn trait_objects(_: &Path) {
    kept("struct H { s: box dyn Shape, f: box dyn Fn(i64) -> bool, g: Option<box dyn FnMut()>, v: [dyn]box dyn shapes.Shape }\nfn f(x: *dyn Shape, y: *const dyn Iterator<Item = i64>, z: *dyn Sink<i64>) -> box dyn Fn() -> box dyn Fn() -> i64 { g }\n");
    kept("fn main() {\n    let b = box 5;\n    let c = box (1 + 2);\n    let d = (box x).m();\n    let e = box |x| x + 1;\n    let f = box move || n;\n    let g = box x as box dyn Shape;\n    let h = -box 3;\n    let p = box Point { x: 1 };\n    let q = (box |x: i64| x + 1) as box dyn Fn(i64) -> i64;\n}\n");
    is("fn f(x:*dyn  Shape)->box  dyn Fn( i64 )->bool { box  |x|x>0 }\n", "fn f(x: *dyn Shape) -> box dyn Fn(i64) -> bool { box |x| x > 0 }\n");
    is("fn main() { let a = box(1+2); let b = box[1,2]; }\n", "fn main() { let a = box (1 + 2); let b = box [1, 2]; }\n");
    // `dyn` as a name keeps its spacing.
    kept("struct dyn { x: i64 }\nfn f(d: *dyn) -> dyn where T: Copy { let dyn = 4; var v: [dyn]dyn = []; dyn { x: dyn } }\n");
}

/// The view mark (milestone V-b, plan §37.14): `<'a>` first in a struct's
/// or enum's generics, kept with its comments.
fn view_marks(_: &Path) {
    kept("struct Lexer<'a> {\n    src: str,\n}\n");
    kept("struct Window<'a, T> {\n    data: []const T, // the window\n    at: i64,\n}\n");
    kept("enum Tok<'a> {\n    Word(str),\n    Num(i64),\n}\n");
    is("struct Lexer< 'a , T >{ src:str }\n", "struct Lexer<'a, T> { src: str }\n");
    is("struct L<'a /* the mark */> { s: str }\n", "struct L<'a /* the mark */> { s: str }\n");
}

fn lifetimes(_: &Path) {
    // Milestone LT1 (plan §38.3.2): no space after `'`, one after a
    // view's lifetime, `str<'a>` tight, `+ 'a` spaced, `<'a, 'b: 'a, T>`.
    kept("struct L<'a> { s: str }\nfn f<'a, 'b: 'a, T: 'a>(x: *'a const i64, y: []'b i64, w: str<'b>, l: *const L<'a>) -> *'a const i64 { x }\n");
    kept("impl<'a> L<'a> {\n    fn get(self) -> str<'a> { self.s }\n}\nfn r(b: box dyn Show + 'static) {}\n");
    is("fn q< 'a,'b:'a ,T >(x: * 'a  const i64, w: str< 'b >) {}\n", "fn q<'a, 'b: 'a, T>(x: *'a const i64, w: str<'b>) {}\n");
    // A loop label beside a lifetime of the same name.
    kept("fn f<'a>(x: str<'a>) -> str<'a> {\n    'a: loop {\n        break 'a;\n    }\n    x\n}\n");
    // LT3a (plan §38.32): every position LT1 parses, written loosely.
    is("struct L< 'a >{ s:str< 'a > }\n", "struct L<'a> { s: str<'a> }\n");
    is("enum Tok<'a>{ W(str<'a>), N(i64) }\n", "enum Tok<'a> { W(str<'a>), N(i64) }\n");
    is("impl< 'a >Show for L< 'a >{ fn show(self) -> i64 { 1 } }\n", "impl<'a> Show for L<'a> { fn show(self) -> i64 { 1 } }\n");
    is("impl<'a>L<'a>{ fn get(self)->str<'a>{ self.s } }\n", "impl<'a> L<'a> { fn get(self) -> str<'a> { self.s } }\n");
    is(
        "fn f< 'a:'b+'c ,'b,'c, T:'a+Ord >(x:*'a const T, y:[] 'b const i64, z:[]'c i64, w:* 'a i64)->Option<str<'a>>{ None }\n",
        "fn f<'a: 'b + 'c, 'b, 'c, T: 'a + Ord>(x: *'a const T, y: []'b const i64, z: []'c i64, w: *'a i64) -> Option<str<'a>> { None }\n",
    );
    is(
        "fn g(l:*const L<'_>, s:str<'_>, b:box dyn Show+'static, p:*'a dyn Show, t:(str<'a>,str<'b>))->i64{ 0 }\n",
        "fn g(l: *const L<'_>, s: str<'_>, b: box dyn Show + 'static, p: *'a dyn Show, t: (str<'a>, str<'b>)) -> i64 { 0 }\n",
    );
    // Labels on loops and blocks, `break`/`continue` with one, a character.
    is(
        "fn h() { 'outer:for i in 0..3 { 'inner : loop { break 'outer; } continue 'outer; } let c='a'; let v = 'b: { break 'b 5; }; }\n",
        "fn h() { 'outer: for i in 0..3 { 'inner: loop { break 'outer; } continue 'outer; } let c = 'a'; let v = 'b: { break 'b 5; }; }\n",
    );
    // A signature over several lines keeps its lifetimes tight.
    kept("fn long<'a, 'b: 'a>(\n    first: *'a const i64,\n    second: []'b const str,\n) -> Option<*'a const i64> {\n    None\n}\n");
}

/// A test that may panic, as a job's result: the panic's message is the error.
pub fn caught(f: impl FnOnce()) -> Result<(), String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic".to_string())
    })
}

/// The tests, a job each: `fmt unit: NAME`, NAME the test's in the Rust klc's fmt_tests.rs.
pub fn jobs(out_dir: &Path) -> Vec<Job> {
    let tests: &[(&str, fn(&Path))] = &[
        ("comments_everywhere", comments_everywhere),
        ("generics_and_shifts", generics_and_shifts),
        ("comparisons_and_type_arguments", comparisons_and_type_arguments),
        ("user_generics", user_generics),
        ("traits", traits),
        ("user_generics_multiline", user_generics_multiline),
        ("unary_and_binary", unary_and_binary),
        ("pointer_and_slice_types", pointer_and_slice_types),
        ("ranges", ranges),
        ("labels_chars_and_strings", labels_chars_and_strings),
        ("struct_literals_and_blocks", struct_literals_and_blocks),
        ("match_arms", match_arms),
        ("multi_line_calls_and_arrays", multi_line_calls_and_arrays),
        ("continuation_lines", continuation_lines),
        ("devices", devices),
        ("items", items),
        ("attributes_are_kept", attributes_are_kept),
        ("line_ends_tabs_and_ends_of_files", line_ends_tabs_and_ends_of_files),
        ("blank_lines", blank_lines),
        ("braces_join_their_line", braces_join_their_line),
        ("trailing_comments_keep_their_alignment", trailing_comments_keep_their_alignment),
        ("syntax_errors_are_refused", syntax_errors_are_refused),
        ("diffs", diffs),
        ("repository_formats_idempotently", repository_formats_idempotently),
        ("fuzz_mutations", fuzz_mutations),
        ("fuzz_regressions", fuzz_regressions),
        ("long_lines_are_linear", long_lines_are_linear),
        ("lone_cr_is_refused", lone_cr_is_refused),
        ("crlf_output_for_the_language_server", crlf_output_for_the_language_server),
        ("one_space_before_a_comment_is_not_alignment", one_space_before_a_comment_is_not_alignment),
        ("range_hunks_take_the_range_lines", range_hunks_take_the_range_lines),
        ("quick_syntax", quick_syntax),
        ("pattern_syntax_q2", pattern_syntax_q2),
        ("range_values_q2", range_values_q2),
        ("float_literals", float_literals),
        ("hardware_syntax", hardware_syntax),
        ("c_interop_q2", c_interop_q2),
        ("unions_bitfields_q2", unions_bitfields_q2),
        ("traits_review_d_derive_line", traits_review_d_derive_line),
        ("lint_attributes", lint_attributes),
        ("generic_traits", generic_traits),
        ("closures", closures),
        ("trait_objects", trait_objects),
        ("view_marks", view_marks),
        ("lifetimes", lifetimes),
    ];
    tests
        .iter()
        .map(|&(name, t)| {
            let d = out_dir.to_path_buf();
            (format!("fmt unit: {name}"), Box::new(move || caught(|| t(&d))) as Box<dyn Fn() -> Result<(), String> + Send + Sync>)
        })
        .collect()
}
