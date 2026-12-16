//! Tests of `klc fmt` (fmt.rs): tricky inputs, every .kl file and guide
//! fence of the repository (idempotent, tokens kept), and mutated inputs
//! (never a panic, never other tokens, idempotent).

use super::*;

/// Format, and check the result is formatted already (idempotence).
fn f(src: &str) -> String {
    let out = format(src, "t.kl").unwrap_or_else(|e| panic!("formatting failed: {}\n--- input\n{src}", e.message()));
    let again = format(&out, "t.kl").unwrap_or_else(|e| panic!("formatting the output failed: {}\n--- output\n{out}", e.message()));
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

#[test]
fn comments_everywhere() {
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

#[test]
fn generics_and_shifts() {
    kept("fn f(x: Option<Option<i64>>) -> Result<Option<i64>, str> {\n    let y = 1 >> 2;\n    Ok(None)\n}\n");
    is("fn f(x:Option < Option <i64> >)->Option<i64>{ None }\n", "fn f(x: Option<Option<i64> >) -> Option<i64> { None }\n");
    is("fn main() { let a = x>>1; let b = x<<1; var c = 1; c>>=1; c<<=2; }\n", "fn main() { let a = x >> 1; let b = x << 1; var c = 1; c >>= 1; c <<= 2; }\n");
}

#[test]
fn comparisons_and_type_arguments() {
    is("fn main() { if a<b&&c>d { } let n = x as i8<0; let o: Option<i64> = None; }\n", "fn main() { if a < b && c > d {} let n = x as i8 < 0; let o: Option<i64> = None; }\n");
    is("fn f() -> Result<(),str>{Ok(())}\n", "fn f() -> Result<(), str> { Ok(()) }\n");
}

/// Milestone U: every form of plan §23.2.
#[test]
fn user_generics() {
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
#[test]
fn traits() {
    kept("pub trait Shape: Display + m.Named {\n    fn area(self) -> i64;\n    fn scale(var self, k: i64);\n    fn unit() -> Self;\n    fn fold<A: Copy>(self, a: A) -> A;\n    fn describe(self) -> String {\n        format(self.area())\n    }\n}\ntrait Marker {}\n");
    kept("impl Shape for Square {\n    fn area(self) -> i64 { self.side * self.side }\n}\nimpl<T: Shape> Shape for Stack<T> {}\nimpl<T> Shape for [dyn]T {}\nimpl shapes.Shape for Point {}\nimpl Eq for Money {}\n");
    kept("#[derive(PartialOrd, Ord)]\nstruct Version { major: u32, minor: u32 }\n#[derive(PartialOrd, Ord)]\nenum Level: u8 { Low, Mid, High }\nfn f<T: m.Shape + Ord>(x: T) {}\n");
    is("trait Shape:Display+Clone{fn area(self)->i64 ;}\nimpl<T:Shape>Shape for Stack<T>{}\n#[derive( PartialOrd,Ord )]\nenum E{A}\n", "trait Shape: Display + Clone { fn area(self) -> i64; }\nimpl<T: Shape> Shape for Stack<T> {}\n#[derive(PartialOrd, Ord)]\nenum E { A }\n");
}

#[test]
fn user_generics_multiline() {
    kept("fn g<\n    T: Ord + Copy,\n    U,\n    V,\n>(a: T, b: U, c: V) -> T {\n    a\n}\nstruct Pair<\n    A,\n    B,\n> {\n    a: A,\n    b: B,\n}\n");
    kept("fn main() {\n    let p: Pair<\n        i64,\n        bool,\n    > = Pair { a: g.<\n        i64,\n        u8,\n        bool,\n    >(1, 2, true), b: true };\n}\n");
    kept("fn main() {\n    let p: Option<Pair<\n        i64,\n        bool,\n    >> = None;\n}\n");
    is("fn f<T, // c\nU: Copy>(a: T) {}\n", "fn f<T, // c\n    U: Copy>(a: T) {}\n");
}

#[test]
fn unary_and_binary() {
    is(
        "fn main() { let a = - 1; let b = a-1; let c = a - -1; let d = -(a); let e = !b; let f = a*-b; }\n",
        "fn main() { let a = -1; let b = a - 1; let c = a - -1; let d = -(a); let e = !b; let f = a * -b; }\n",
    );
    is("fn main() { let p = & x; let q = * p*2; *p = a&b; let s = & &x; let t = **pp; }\n", "fn main() { let p = &x; let q = *p * 2; *p = a & b; let s = & &x; let t = **pp; }\n");
    is("fn main() { if ! a || - b > 0 { } }\n", "fn main() { if !a || -b > 0 {} }\n");
    // Patterns and enum values.
    is("enum E { A = - 1, B = 2 }\nfn main() { match x { - 1 => 0, _ => 1 } }\n", "enum E { A = -1, B = 2 }\nfn main() { match x { -1 => 0, _ => 1 } }\n");
}

#[test]
fn pointer_and_slice_types() {
    is(
        "fn f(a: * const u8, b: [ ] const u8, c: [ dyn ] i64, d: [ 4 ] i64, e: * raw [4]u8, g: box T, h: [N * 2]u8) -> fn(i64)->i64 { g }\n",
        "fn f(a: *const u8, b: []const u8, c: [dyn]i64, d: [4]i64, e: *raw [4]u8, g: box T, h: [N * 2]u8) -> fn(i64) -> i64 { g }\n",
    );
    kept("extern fn exit(code: i32) -> !;\nfn f() -> () {}\n");
    kept("fn main() { let p = alloc([]i64, 4); let q = x as *raw u8; let r = alloc(Option<i64>); }\n");
}

#[test]
fn ranges() {
    is("fn main() { for i in 0 .. n { } for j in 0..=n - 1 { } let s = a[1 ..]; let t = a[..2]; let u = a[ .. ]; }\n", "fn main() { for i in 0..n {} for j in 0..=n - 1 {} let s = a[1..]; let t = a[..2]; let u = a[..]; }\n");
}

#[test]
fn labels_chars_and_strings() {
    is(
        "fn main() {\n    'outer : loop { break 'outer ; }\n    let c = 'a'; let n = '\\n'; let q = '\\'';\n    let s = \"{ // not a comment } /* nor this */\";\n}\n",
        "fn main() {\n    'outer: loop { break 'outer; }\n    let c = 'a'; let n = '\\n'; let q = '\\'';\n    let s = \"{ // not a comment } /* nor this */\";\n}\n",
    );
    // A string's lines are its value: kept, white space and all.
    kept("fn main() {\n    let s = \"one  \n  two\t\n\";\n    print(s);\n}\n");
    kept("fn main() { for c in 'a'..'z' { print(c); } }\n");
}

#[test]
fn struct_literals_and_blocks() {
    is(
        "struct P{x:i64,y:i64}\nfn main() { let p = P{x:1,y:2}; let e = Empty{}; if p.x>0 {p.y} else {0}; let v = { 3 }; }\n",
        "struct P { x: i64, y: i64 }\nfn main() { let p = P { x: 1, y: 2 }; let e = Empty {}; if p.x > 0 { p.y } else { 0 }; let v = { 3 }; }\n",
    );
    is("fn main() { while 1 { } loop { } }\n", "fn main() { while 1 {} loop {} }\n");
    // Indexing a block's value.
    kept("fn main() { let w = { v }[{ v = b; 0 }..]; let u = &{ v }[0]; }\n");
    is("use m.{ a , b };\nuse n.{c};\n", "use m.{a, b};\nuse n.{c};\n");
}

#[test]
fn match_arms() {
    is(
        "fn main() {\n    match x {\n        1=>print(\"one\"),\n        2 => { print(\"two\") }\n        Shape.Circle(r) if r>1 => {\n        print(r)\n        }\n        _ =>\n        print(0),\n    }\n}\n",
        "fn main() {\n    match x {\n        1 => print(\"one\"),\n        2 => { print(\"two\") }\n        Shape.Circle(r) if r > 1 => {\n            print(r)\n        }\n        _ =>\n            print(0),\n    }\n}\n",
    );
}

#[test]
fn multi_line_calls_and_arrays() {
    is(
        "fn main() {\n    print(a,\n          b);\n    let v = [\n        1, 2,\n        3,\n    ];\n    foo(bar(\n    x,\n    ),\n    );\n}\n",
        "fn main() {\n    print(a,\n        b);\n    let v = [\n        1, 2,\n        3,\n    ];\n    foo(bar(\n        x,\n    ),\n    );\n}\n",
    );
    is("fn f(a: i64,\nb: i64)\n-> i64\n{\na + b\n}\n", "fn f(a: i64,\n    b: i64)\n    -> i64 {\n    a + b\n}\n");
}

#[test]
fn continuation_lines() {
    // A statement's later lines are one level in; a construct's braces
    // stay with its first line.
    is(
        "fn main() {\nlet x = a +\nb +\nc;\nwhile a &&\nb {\nx();\n}\nlet p =\nPoint {\nx: 1,\n};\nlet y = foo()\n.bar();\n}\n",
        "fn main() {\n    let x = a +\n        b +\n        c;\n    while a &&\n        b {\n        x();\n    }\n    let p =\n        Point {\n            x: 1,\n        };\n    let y = foo()\n        .bar();\n}\n",
    );
}

#[test]
fn devices() {
    is(
        "device Dev at 0xF009_0000 {\nreg data   : R u8 @ 0x00 consuming;   // aligned\nreg status: R u2 @ 0x08 {empty:bit 0,full:bits 2..1}\n  reg kick   : W   @ 0x18 trigger;\ninterrupt tick=0 ack Dev.status=2;\n}\n",
        "device Dev at 0xF009_0000 {\n    reg data   : R u8 @ 0x00 consuming;   // aligned\n    reg status : R u2 @ 0x08 { empty: bit 0, full: bits 2..1 }\n    reg kick   : W   @ 0x18 trigger;\n    interrupt tick = 0 ack Dev.status = 2;\n}\n",
    );
    kept("device D at 0x10 {\n    reg ctl : RW u16 @ 0x00 linux { speed: bits 1..0 as Speed }\n}\n");
}

#[test]
fn items() {
    is(
        "impl Point{\nfn new(x:i64)->Point{Point{x:x}}\npub fn len(self)->i64{self.x}\nfn bump(var self){self.x+=1;}\n}\n",
        "impl Point {\n    fn new(x: i64) -> Point { Point { x: x } }\n    pub fn len(self) -> i64 { self.x }\n    fn bump(var self) { self.x += 1; }\n}\n",
    );
    is("test fn t(){assert_eq(1,1);}\nextern fn strlen(s:*const u8)->u64;\nexport fn tick(n:i64)->i64{n}\nunsafe fn raw(){}\n", "test fn t() { assert_eq(1, 1); }\nextern fn strlen(s: *const u8) -> u64;\nexport fn tick(n: i64) -> i64 { n }\nunsafe fn raw() {}\n");
    kept("shared var COUNT: i64 = 0;\nevery 10 ms {\n    COUNT += 1;\n}\ninterrupt Timer.tick {\n    critical { x(); }\n}\n");
    kept("fn main() {\n    let Some(v) = f() else { return; };\n    if let Ok(x) = g() { print(x); }\n    while let Some(y) = h()? { print(y); }\n    defer free(p);\n    let r = wait change Board.switches within 5 ms else { 0 };\n}\n");
}

#[test]
fn attributes_are_kept() {
    // Milestone H: attributes parse (the checker judges them), so the
    // formatter formats around them; a `#` alone is still refused.
    kept("#[test]\nfn main() {}\n");
    assert!(matches!(format("# fn main() {}\n", "t.kl"), Err(Error::Syntax(_))));
}

#[test]
fn line_ends_tabs_and_ends_of_files() {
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

#[test]
fn blank_lines() {
    is(
        "fn a() {\n\n    x();\n\n\n    y();\n\n}\n\n\n\nfn b() {}\n",
        "fn a() {\n    x();\n\n    y();\n}\n\nfn b() {}\n",
    );
    // After a line ending with `{` and a comment: still the block's start.
    is("fn a() { // c\n\n    x();\n}\n", "fn a() { // c\n    x();\n}\n");
}

#[test]
fn braces_join_their_line() {
    is("fn main()\n{\n    if x\n    {\n        y();\n    }\n    else\n    {\n    }\n}\n", "fn main() {\n    if x {\n        y();\n    }\n    else {\n    }\n}\n");
    // Not after a comment, `;`, `,`, `}` or an opening bracket.
    kept("fn main() {\n    x();\n    {\n        y();\n    }\n    foo(\n        { 1 },\n        { 2 },\n    );\n}\n");
    kept("fn main() // c\n{\n}\n");
}

#[test]
fn trailing_comments_keep_their_alignment() {
    // Aligned comments keep their column, moved with the indentation.
    is(
        "fn main() {\n  let a = 1;      // one\n  let bb=2;       // two\n  x();  // one space more than needed\n}\n",
        "fn main() {\n    let a = 1;      // one\n    let bb = 2;     // two\n    x();  // one space more than needed\n}\n",
    );
    // One space stays one; no room: one.
    is("fn main() { let a=1; // one\n let averyverylongname = 2;  // c\n}\n", "fn main() { let a = 1; // one\n    let averyverylongname = 2;  // c\n}\n");
}

#[test]
fn syntax_errors_are_refused() {
    for bad in ["fn main() {\n", "fn main() { let x = ; }\n", "fn main() { \"open }\n", "fn main() { /* open }\n", "fn main() { let c = 'ab'; }\n", "fn main() } {\n"] {
        match format(bad, "bad.kl") {
            Err(Error::Syntax(m)) => assert!(m.contains("bad.kl:"), "{m}"),
            other => panic!("{bad:?} gave {other:?}"),
        }
    }
}

#[test]
fn the_check_catches_changed_tokens() {
    assert!(check("fn main() { let a = 1; }\n", "fn main() { let a = 1; }\n").is_ok());
    assert!(matches!(check("fn main() { let a = 1; }\n", "fn main() { let a = 2; }\n"), Err(Error::Internal(_))));
    assert!(matches!(check("fn main() { a >> b }\n", "fn main() { a > > b }\n"), Err(Error::Internal(_))));
    assert!(matches!(check("fn main() {} // c\n", "fn main() {} // d\n"), Err(Error::Internal(_))));
    assert!(matches!(check("fn main() {} // c\n", "fn main() {}\n"), Err(Error::Internal(_))));
    assert!(matches!(check("let a = 0x10;\n", "let a = 16;\n"), Err(Error::Internal(_))));
    assert!(same_tokens("fn  main( ) {}", "fn main() {}\n"));
}

#[test]
fn diffs() {
    let (a, b) = ("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n");
    assert_eq!(hunks(&lines_of(a), &lines_of(b)), vec![(1, 1, 1, 1), (4, 0, 4, 1)]);
    assert_eq!(unified_diff(a, a, "x"), "");
    assert_eq!(unified_diff(a, b, "x"), "--- x\n+++ x (formatted)\n@@ -1,4 +1,5 @@\n a\n-b\n+B\n c\n d\n+e\n");
    assert_eq!(unified_diff("a", "a\n", "x"), "--- x\n+++ x (formatted)\n@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+a\n");
    // Far apart: two hunks.
    let long: String = (0..20).map(|i| format!("{i}\n")).collect();
    let changed = long.replace("2\n", "two\n").replace("17\n", "seventeen\n");
    let d = unified_diff(&long, &changed, "x");
    assert_eq!(d.matches("@@ -").count(), 2, "{d}");
    // Any edit script turns a into b.
    let mut rng = Rng(7);
    for _ in 0..200 {
        let a: Vec<String> = (0..rng.below(12)).map(|_| format!("{}\n", rng.below(4))).collect();
        let b: Vec<String> = (0..rng.below(12)).map(|_| format!("{}\n", rng.below(4))).collect();
        let (av, bv): (Vec<&str>, Vec<&str>) = (a.iter().map(|s| s.as_str()).collect(), b.iter().map(|s| s.as_str()).collect());
        let mut out: Vec<&str> = Vec::new();
        let mut at = 0;
        for (ai, na, bj, nb) in hunks(&av, &bv) {
            out.extend(&av[at..ai]);
            out.extend(&bv[bj..bj + nb]);
            at = ai + na;
        }
        out.extend(&av[at..]);
        assert_eq!(out, bv);
    }
}

// ---- the repository --------------------------------------------------

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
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
                if let Some(info) = l.strip_prefix("```") {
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

/// The property over the repository: formatting is idempotent and keeps
/// the tokens and comments; only files with syntax errors (tests/fail, tests/fmt, tests/lsp/sites,
/// `fail` fences) are refused.
#[test]
fn repository_formats_idempotently() {
    // On klc's own stack, as `klc fmt` runs (main.rs `STACK`): it formats
    // every tests/ file, and tests/run/lt2u_fr3_g*'s types nested 300 deep
    // are too deep for a test thread's 2 MB in a debug build.
    if let Err(e) = crate::on_klc_stack(repository_formats_idempotently_on_klc_stack) {
        std::panic::resume_unwind(e);
    }
}

fn repository_formats_idempotently_on_klc_stack() {
    // (tests/fail has a file that isn't UTF-8, which klc fmt refuses.)
    let mut inputs: Vec<(String, String)> = kl_files().into_iter().filter_map(|p| Some((p.display().to_string(), std::fs::read_to_string(&p).ok()?))).collect();
    assert!(inputs.len() > 400, "only {} files", inputs.len());
    inputs.extend(guide_fences());
    let mut refused = 0;
    for (name, text) in &inputs {
        match format(text, name) {
            Ok(out) => {
                assert_eq!(elems(text).unwrap(), elems(&out).unwrap(), "{name}: tokens changed");
                let again = format(&out, name).unwrap();
                assert_eq!(again, out, "{name}: not idempotent");
            }
            Err(Error::Syntax(_)) => {
                // (tests/fmt: the fmt tests' own inputs, broken ones too;
                // tests/lsp/sites: SH6's site programs, errors on purpose.)
                assert!(["tests/fail/", "docs/guide/", "tests/fmt/", "tests/lsp/sites/"].iter().any(|d| name.contains(d)), "{name} has syntax errors");
                refused += usize::from(name.contains("tests/fail/") || name.contains("docs/guide/"));
            }
            Err(Error::Internal(m)) => panic!("{name}: {m}"),
        }
    }
    assert!(refused < 60, "{refused} refused");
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

/// Mutated repository files never make the formatter panic or change
/// tokens; whatever formats is formatted again unchanged. KL_FMT_FUZZ sets
/// the number of mutants (4000), KL_FMT_FUZZ_SEED the generator's seed.
#[test]
fn fuzz_mutations() {
    // On klc's own stack, as `klc fmt` runs (main.rs `STACK`): it formats
    // every tests/ file, and tests/run/lt2u_fr3_g*'s types nested 300 deep
    // are too deep for a test thread's 2 MB in a debug build.
    if let Err(e) = crate::on_klc_stack(fuzz_mutations_on_klc_stack) {
        std::panic::resume_unwind(e);
    }
}

fn fuzz_mutations_on_klc_stack() {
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
        let r = std::panic::catch_unwind(|| format(&s, "fuzz.kl"));
        match r {
            Err(_) => panic!("round {i}: the formatter panicked on\n{s}"),
            Ok(Err(Error::Internal(m))) => panic!("round {i}: {m}\n--- input\n{s}"),
            Ok(Err(Error::Syntax(_))) => {}
            Ok(Ok(out)) => {
                formatted += 1;
                let again = format(&out, "fuzz.kl").unwrap_or_else(|e| panic!("round {i}: the output doesn't format: {}\n{out}", e.message()));
                assert_eq!(again, out, "round {i}: not idempotent\n--- input\n{s}");
            }
        }
    }
    assert!(formatted * 4 > rounds, "only {formatted} of {rounds} mutants formatted");
}

/// Inputs the fuzzer (and the review) found, kept as regressions.
#[test]
fn fuzz_regressions() {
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
#[test]
fn long_lines_are_linear() {
    let mut line = String::from("fn main() { let a = [");
    for i in 0..30000 {
        line.push_str(&format!("{} /* {i} */,", i % 100));
    }
    line.push_str("]; print(a[0]); } // the end\n");
    assert!(line.len() > 200_000);
    let t = std::time::Instant::now();
    let out = format(&line, "long.kl").unwrap();
    let took = t.elapsed();
    assert!(out.starts_with("fn main() { let a = [0 /* 0 */, 1 /* 1 */,"));
    assert!(took.as_secs_f64() < 10.0, "200 KB in one line took {took:?}");
}

#[test]
fn lone_cr_is_refused() {
    for (src, at) in [("fn main() {\r    print(1);\r}\r", "t.kl:1:12"), ("fn main() {} // a\rb\n", "t.kl:1:18"), ("fn main() {}\r\n\r", "t.kl:2:1")] {
        match format(src, "t.kl") {
            Err(Error::Syntax(m)) => assert!(m.contains(&format!("{at}: error: a lone CR line ending")), "{m}"),
            other => panic!("{src:?} gave {other:?}"),
        }
    }
    // Inside a string literal a CR is the string's: kept.
    is("fn main() { print(\"a\rb\"); }\n", "fn main() { print(\"a\rb\"); }\n");
    is("fn main() {\r\n}\r\n", "fn main() {\n}\n");
}

#[test]
fn crlf_output_for_the_language_server() {
    let ok = "fn main() {\r\n    let x = 1; // one\r\n    /* a\r\n       b */\r\n    print(\"s\nt\");\r\n}\r\n";
    assert!(uses_crlf(ok) && !uses_crlf("a\nb\r\n") && !uses_crlf("no line"));
    assert_eq!(format_with(ok, "t.kl", true).unwrap(), ok);
    assert_eq!(format_with("fn main()\r\n{\r\nlet x=1;\r\n\r\n\r\n}\r\n", "t.kl", true).unwrap(), "fn main() {\r\n    let x = 1;\r\n}\r\n");
    // The string's LF stays an LF.
    assert_eq!(format_with("fn main() {\r\nprint(\"s\nt\");\r\n}", "t.kl", true).unwrap(), "fn main() {\r\n    print(\"s\nt\");\r\n}\r\n");
}

/// The alignment rule needs two spaces before the comment in the input:
/// with one, the comment keeps one, however the code before it shrinks.
#[test]
fn one_space_before_a_comment_is_not_alignment() {
    is("fn main() { a  =  1; // c\n}\n", "fn main() { a = 1; // c\n}\n");
}

#[test]
fn range_hunks_take_the_range_lines() {
    let a = "fn main() {\nlet x=1;\n    print(1);\nlet y=2;\n    print(2);\nlet z=3;\n}\n";
    let b = format(a, "t.kl").unwrap();
    let (la, lb) = (lines_of(a), lines_of(&b));
    let starts = |h: Vec<(usize, usize, usize, usize)>| h.iter().map(|x| x.0).collect::<Vec<_>>();
    // Lines 1 to the start of line 3: line 1 only (and not line 3).
    assert_eq!(starts(range_hunks(&la, &lb, 1, 3, true).unwrap()), vec![1]);
    // Up to a character of line 3: lines 1 and 3.
    assert_eq!(starts(range_hunks(&la, &lb, 1, 3, false).unwrap()), vec![1, 3]);
    // A range of one line ending at character 0 of that line keeps it.
    assert_eq!(starts(range_hunks(&la, &lb, 5, 5, true).unwrap()), vec![5]);
    // Hunks that alone would change the tokens are refused.
    let (x, y) = (lines_of("p\nq\nr\ns\nt\n"), lines_of("q\nq\nr\ns\np\n"));
    assert!(range_hunks(&x, &y, 0, 0, false).is_none());
}

#[test]
fn the_temporary_file_is_exclusive_and_removed_on_an_error() {
    use std::os::unix::fs::symlink;
    let dir = repo().join(format!("target/klc-fmt-unit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("target.kl/inside")).unwrap();
    std::fs::write(dir.join("plain.kl"), "x").unwrap();
    let meta = std::fs::metadata(dir.join("plain.kl")).unwrap();
    let temps = || -> Vec<String> { std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.contains("klc-fmt")).collect() };
    // The rename fails (a directory is there): no temporary file is left.
    assert!(write_atomically(&dir.join("target.kl"), "y", &meta).is_err());
    assert!(temps().is_empty(), "{:?}", temps());
    // A symbolic link planted where the temporary file goes isn't followed.
    std::fs::write(dir.join("victim"), "safe").unwrap();
    let tmp = dir.join(format!(".plain.kl.klc-fmt-{}.tmp", std::process::id()));
    symlink(dir.join("victim"), &tmp).unwrap();
    assert!(write_atomically(&dir.join("plain.kl"), "y", &meta).is_err());
    assert_eq!(std::fs::read_to_string(dir.join("victim")).unwrap(), "safe");
    assert_eq!(std::fs::read_to_string(dir.join("plain.kl")).unwrap(), "x");
    std::fs::remove_file(&tmp).unwrap();
    // Otherwise it works.
    write_atomically(&dir.join("plain.kl"), "y", &meta).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("plain.kl")).unwrap(), "y");
    assert!(temps().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_syntax() {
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

#[test]
fn pattern_syntax_q2() {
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

#[test]
fn range_values_q2() {
    // Milestone Q2: range values, `..` and `..=` tight, as rustfmt writes
    // them; their types written as `Option<T>` is.
    is(
        "fn f(r : Range< i64 >) -> RangeInclusive <u8>{\n    0 ..= 9\n}\nfn main() {\n    let r = 0 .. 10;\n    let q=( a+1 )..=( b-1 );\n    let s: [2]Range<u8> = [ 1..2 , 3 .. 4 ];\n    for i in r .rev( ).step_by( 2 ) {}\n    print(r.contains( 3 ), q.len());\n}\n",
        "fn f(r: Range<i64>) -> RangeInclusive<u8> {\n    0..=9\n}\nfn main() {\n    let r = 0..10;\n    let q = (a + 1)..=(b - 1);\n    let s: [2]Range<u8> = [1..2, 3..4];\n    for i in r.rev().step_by(2) {}\n    print(r.contains(3), q.len());\n}\n",
    );
    kept("struct S {\n    at: Range<u64>,\n}\n\nlet R: Range<i64> = -5..5;\n\nfn main() {\n    var r = S { at: 0..n * 2 };\n    r.at.end = 3;\n    let big = i64.MIN..=i64.MAX;\n    let e = r.at == (0..3);\n}\n");
}

#[test]
fn float_literals() {
    // Milestone N: a float literal is one token, written as it was.
    is("fn main() {\n    let x=1.5e-3*2.0 ;\n    let y = - 0.5;\n    let t = p.0.1;\n}\n", "fn main() {\n    let x = 1.5e-3 * 2.0;\n    let y = -0.5;\n    let t = p.0.1;\n}\n");
    // A tuple field of an integer literal keeps its space: `0.0` would be
    // a float (found by fuzz_mutations).
    is("fn main() {\n    let x = f(0  .0, t.0.1);\n}\n", "fn main() {\n    let x = f(0 .0, t.0.1);\n}\n");
    kept("fn main() {\n    let a = 1_000.25E+10;\n    let b = 2.5.round() + f64.PI + 1e5;\n    for i in 0..2 {}\n}\n");
}

#[test]
fn hardware_syntax() {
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

#[test]
fn c_interop_q2() {
    // Milestone Q2: `...` of a variadic `extern fn`.
    is("extern fn printf(fmt: *const u8,...) -> i32;\nextern fn f(n: i32 , ... );\n", "extern fn printf(fmt: *const u8, ...) -> i32;\nextern fn f(n: i32, ...);\n");
    kept("extern fn printf(\n    fmt: *const u8,\n    ...\n) -> i32;\n");
    // C globals.
    is("extern  let  limit :i32 ;\npub extern var   counter: [ 4 ]i64;\n", "extern let limit: i32;\npub extern var counter: [4]i64;\n");
}

#[test]
fn unions_bitfields_q2() {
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
#[test]
fn traits_review_d_derive_line() {
    is("#[derive(PartialOrd)] struct P { x: i64 }\n", "#[derive(PartialOrd)]\nstruct P { x: i64 }\n");
    is("#[derive(PartialOrd, Ord)] pub enum E { A, B }\n", "#[derive(PartialOrd, Ord)]\npub enum E { A, B }\n");
    is("#[derive(PartialOrd, Ord, )]\nstruct A { x: i64 }\n", "#[derive(PartialOrd, Ord,)]\nstruct A { x: i64 }\n");
    is("#[repr(C)] #[derive(PartialOrd)] struct Q { x: i64 }\n", "#[repr(C)] #[derive(PartialOrd)]\nstruct Q { x: i64 }\n");
    kept("#[derive(Ord)] // the order of its fields\nstruct V { a: i64 }\n");
    kept("#[repr(C)] struct S { x: i64 }\n");
}

/// Milestone I's forms (plan §28.2): generic traits and their defaults,
/// associated types and constants, bindings, projections, the qualified
/// form (`<<` split), `where` in rustfmt's layout.
#[test]
fn generic_traits() {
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
#[test]
fn closures() {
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
#[test]
fn trait_objects() {
    kept("struct H { s: box dyn Shape, f: box dyn Fn(i64) -> bool, g: Option<box dyn FnMut()>, v: [dyn]box dyn shapes.Shape }\nfn f(x: *dyn Shape, y: *const dyn Iterator<Item = i64>, z: *dyn Sink<i64>) -> box dyn Fn() -> box dyn Fn() -> i64 { g }\n");
    kept("fn main() {\n    let b = box 5;\n    let c = box (1 + 2);\n    let d = (box x).m();\n    let e = box |x| x + 1;\n    let f = box move || n;\n    let g = box x as box dyn Shape;\n    let h = -box 3;\n    let p = box Point { x: 1 };\n    let q = (box |x: i64| x + 1) as box dyn Fn(i64) -> i64;\n}\n");
    is("fn f(x:*dyn  Shape)->box  dyn Fn( i64 )->bool { box  |x|x>0 }\n", "fn f(x: *dyn Shape) -> box dyn Fn(i64) -> bool { box |x| x > 0 }\n");
    is("fn main() { let a = box(1+2); let b = box[1,2]; }\n", "fn main() { let a = box (1 + 2); let b = box [1, 2]; }\n");
    // `dyn` as a name keeps its spacing.
    kept("struct dyn { x: i64 }\nfn f(d: *dyn) -> dyn where T: Copy { let dyn = 4; var v: [dyn]dyn = []; dyn { x: dyn } }\n");
}

/// The view mark (milestone V-b, plan §37.14): `<'a>` first in a struct's
/// or enum's generics, kept with its comments.
#[test]
fn view_marks() {
    kept("struct Lexer<'a> {\n    src: str,\n}\n");
    kept("struct Window<'a, T> {\n    data: []const T, // the window\n    at: i64,\n}\n");
    kept("enum Tok<'a> {\n    Word(str),\n    Num(i64),\n}\n");
    is("struct Lexer< 'a , T >{ src:str }\n", "struct Lexer<'a, T> { src: str }\n");
    is("struct L<'a /* the mark */> { s: str }\n", "struct L<'a /* the mark */> { s: str }\n");
}

#[test]
fn lifetimes() {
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
