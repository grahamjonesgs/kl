//! Tests of `klc doc` (doc.rs, doc_html.rs, markdown.rs): Markdown's edge
//! cases and escaping, the colouring, examples as programs, and klc's own
//! libraries: every pub item documented, every example checks.

use super::*;
use crate::markdown::{code_blocks, highlight, highlight_lines, inline, summary, to_html};

fn md(s: &str) -> String {
    to_html(s, &|_| None, 3)
}

#[test]
fn html_in_doc_comments_is_text() {
    let h = md("<script>alert(\"x\")</script> & <b>bold</b> a < b");
    assert!(!h.contains("<script>") && !h.contains("<b>"), "{h}");
    assert!(h.contains("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt; &amp; &lt;b&gt;bold&lt;/b&gt; a &lt; b"), "{h}");
    // In code spans, fences and headings too.
    let h = md("`<script>` and\n\n```kl\nlet s = \"</script>\";\n```\n\n# <img src=x onerror=alert(1)>\n\n- <i>x</i>");
    assert!(!h.contains("<script") && !h.contains("<img") && !h.contains("<i>"), "{h}");
    assert!(h.contains("<code>&lt;script&gt;</code>"), "{h}");
}

#[test]
fn links_only_to_safe_urls() {
    assert_eq!(inline("[a](https://x.org/a_b)", &|_| None), "<a href=\"https://x.org/a_b\">a</a>");
    assert_eq!(inline("<https://x.org/>", &|_| None), "<a href=\"https://x.org/\">https://x.org/</a>");
    for bad in ["[a](javascript:alert(1))", "[a](JavaScript:x)", "[a](data:text/html,x)", "[a](file.html)", "<javascript:alert(1)>", "[a](https://x.org/\"onclick=\"y)"] {
        let h = inline(bad, &|_| None);
        assert!(!h.contains("<a "), "{bad} gave {h}");
    }
}

#[test]
fn code_spans() {
    let f = |s: &str| inline(s, &|_| None);
    assert_eq!(f("`a`"), "<code>a</code>");
    assert_eq!(f("``a`b``"), "<code>a`b</code>");
    assert_eq!(f("`` `x` ``"), "<code>`x`</code>");
    assert_eq!(f("`a\nb`"), "<code>a b</code>");
    // No closing run: the backticks are text.
    assert_eq!(f("an `unclosed one"), "an `unclosed one");
    assert_eq!(f("``a`"), "``a`");
    // Nothing inside a code span is Markdown or HTML.
    assert_eq!(f("`*a* <b> &`"), "<code>*a* &lt;b&gt; &amp;</code>");
    // A span naming an item links.
    let h = inline("see `trim` and `nope`", &|t| (t == "trim").then(|| "text.html#fn.trim".to_string()));
    assert_eq!(h, "see <a href=\"text.html#fn.trim\"><code>trim</code></a> and <code>nope</code>");
}

#[test]
fn emphasis_and_escapes() {
    let f = |s: &str| inline(s, &|_| None);
    assert_eq!(f("*a* and **b**"), "<em>a</em> and <strong>b</strong>");
    // Not emphasis: operators, words with underscores, a lone star.
    assert_eq!(f("a * b * c"), "a * b * c");
    assert_eq!(f("2*3*4"), "2*3*4");
    assert_eq!(f("read_line and next_word"), "read_line and next_word");
    assert_eq!(f("*p is"), "*p is");
    assert_eq!(f("\\*not\\* \\`x\\`"), "*not* `x`");
    // Multi-byte text near the delimiters.
    assert_eq!(f("é*é*é `é` **ü**"), "é*é*é <code>é</code> <strong>ü</strong>");
}

#[test]
fn blocks() {
    assert_eq!(md("one\ntwo\n\nthree"), "<p>one\ntwo</p>\n<p>three</p>\n");
    assert_eq!(md("- a\n- b\n  more\n- c"), "<ul>\n<li>a</li>\n<li>b\nmore</li>\n<li>c</li>\n</ul>\n");
    assert_eq!(md("1. a\n2. b"), "<ol>\n<li>a</li>\n<li>b</li>\n</ol>\n");
    assert_eq!(md("3) a\n4) b"), "<ol start=\"3\">\n<li>a</li>\n<li>b</li>\n</ol>\n");
    assert_eq!(md("- a\n  - nested\n- b"), "<ul>\n<li>a<ul>\n<li>nested</li>\n</ul>\n</li>\n<li>b</li>\n</ul>\n");
    // A loose list: paragraphs.
    assert_eq!(md("- a\n\n- b"), "<ul>\n<li><p>a</p>\n</li>\n<li><p>b</p>\n</li>\n</ul>\n");
    // A list interrupts a paragraph; an ordered one only from 1; a number
    // in a wrapped line is text.
    assert_eq!(md("Text:\n- a"), "<p>Text:</p>\n<ul>\n<li>a</li>\n</ul>\n");
    assert_eq!(md("from 0 to n\n- 1, each"), "<p>from 0 to n</p>\n<ul>\n<li>1, each</li>\n</ul>\n");
    assert_eq!(md("in\n2. not a list"), "<p>in\n2. not a list</p>\n");
    assert_eq!(md("# Errors\n\ntext"), "<h3>Errors</h3>\n<p>text</p>\n");
    assert_eq!(md("> quoted\n> more"), "<blockquote>\n<p>quoted\nmore</p>\n</blockquote>\n");
    assert_eq!(md("a\n\n---\n\nb"), "<p>a</p>\n<hr>\n<p>b</p>\n");
}

#[test]
fn code_blocks_and_their_languages() {
    let doc = "Text.\n\n```kl\nlet a = 1;\n```\n\n```\nlet b = 2;\n```\n\n```text\nout\n```\n\n~~~kl no_run\nx\n~~~\n\n    indented\n\n- item\n\n  ```kl fragment\n  in a list\n  ```";
    let bs = code_blocks(doc);
    let got: Vec<(&str, &str, usize, bool)> = bs.iter().map(|b| (b.info.as_str(), b.text.as_str(), b.line, b.is_kl())).collect();
    assert_eq!(
        got,
        vec![
            ("kl", "let a = 1;\n", 3, true),
            ("", "let b = 2;\n", 7, true),
            ("text", "out\n", 11, false),
            ("kl no_run", "x\n", 15, true),
            ("kl fragment", "in a list\n", 23, true),
        ]
    );
    assert!(bs[3].has("no_run") && bs[4].has("fragment") && !bs[0].has("no_run"));
    let h = md(doc);
    assert!(h.contains("<pre class=\"code kl\"><code><span class=\"tok-kw\">let</span> a = <span class=\"tok-num\">1</span>;</code></pre>"), "{h}");
    assert!(h.contains("<pre class=\"code plain\"><code>out</code></pre>"), "{h}");
    assert!(h.contains("<pre class=\"code plain\"><code>indented</code></pre>"), "{h}");
    // A fence that isn't closed runs to the end; a longer fence holds a
    // shorter one.
    assert_eq!(code_blocks("```kl\nopen").len(), 1);
    assert_eq!(code_blocks("````\n```\ninner\n```\n````")[0].text, "```\ninner\n```\n");
}

#[test]
fn colouring() {
    assert_eq!(
        highlight("fn f(x: u8) -> Option<i64> { print(\"<a>\", 'c', 0x1F); } // done"),
        "<span class=\"tok-kw\">fn</span> <span class=\"tok-fn\">f</span>(x: <span class=\"tok-type\">u8</span>) -&gt; <span class=\"tok-type\">Option</span>&lt;<span class=\"tok-type\">i64</span>&gt; { <span class=\"tok-fn\">print</span>(<span class=\"tok-str\">&quot;&lt;a&gt;&quot;</span>, <span class=\"tok-str\">&#39;c&#39;</span>, <span class=\"tok-num\">0x1F</span>); } <span class=\"tok-com\">// done</span>"
    );
    // A label, not a character; a register's attributes.
    assert!(highlight("break 'outer;").contains("<span class=\"tok-attr\">&#39;outer</span>"));
    assert!(highlight("reg ctl : RW u8 @ 0x00 linux;").contains("<span class=\"tok-attr\">linux</span>"));
    // Lines: a block comment and a string over lines are closed and opened.
    let ls = highlight_lines("/* a\nb */ x\n\"s\nt\"\n");
    assert_eq!(ls.len(), 4);
    assert_eq!(ls[0], "<span class=\"tok-com\">/* a</span>");
    assert_eq!(ls[1], "<span class=\"tok-com\">b */</span> x");
    // Whatever the input, no panic and every byte kept (as text).
    let samples = ["'", "'\\", "\"\\", "/*", "é'é'", "'\\x4", "0x", "a'b'c", "\u{1F600}x'", "//é\n'é"];
    for s in samples {
        let joined: String = markdown::tokens(s).into_iter().map(|(_, t)| t).collect();
        assert_eq!(joined, s);
    }
}

#[test]
fn summaries() {
    assert_eq!(summary("The first sentence here. The second."), "The first sentence here.");
    assert_eq!(summary("`text.trim` it. More."), "text.trim it.");
    assert_eq!(summary("e.g. a short one"), "e.g. a short one");
    assert_eq!(summary("```kl\ncode\n```\n\nAfter."), "After.");
    assert!(summary(&"word ".repeat(100)).ends_with(" ..."));
}

#[test]
fn examples_as_programs() {
    assert_eq!(example_program("fn main() {\n}\n", Some("m")), "fn main() {\n}\n");
    assert_eq!(example_program("let a = m.f();\n", Some("m")), "use m;\nfn main() {\nlet a = m.f();\n}\n");
    assert_eq!(example_program("use os;\n\nlet a = 1;\n", Some("m")), "use m;\nuse os;\nfn main() {\n\nlet a = 1;\n}\n");
    assert_eq!(example_program("use m.{f};\nf();\n", Some("m")), "use m.{f};\nfn main() {\nf();\n}\n");
    assert_eq!(example_program("print(1);\n", None), "fn main() {\nprint(1);\n}\n");
    // `fn mainly` isn't main.
    assert!(example_program("fn mainly() {}\nmainly();\n", None).contains("fn main() {"));
}

/// The review's m1 and m2: an example's items are hoisted out of the
/// `fn main` made for it; `fn main` in a comment or a string isn't one.
#[test]
fn examples_with_items() {
    assert_eq!(example_program("fn helper() -> i64 { 2 }\nassert_eq(helper(), 2);\n", None), "fn helper() -> i64 { 2 }\nfn main() {\nassert_eq(helper(), 2);\n}\n");
    assert_eq!(
        example_program("struct P { x: i64 }\nlet p = P { x: 1 };\nassert_eq(p.x, 1);\n", Some("m")),
        "use m;\nstruct P { x: i64 }\nfn main() {\nlet p = P { x: 1 };\nassert_eq(p.x, 1);\n}\n"
    );
    // Several lines; impl, enum, extern fn, pub let; use anywhere at column 0.
    let got = example_program("use c;\nenum E {\n    A,\n}\nimpl E {\n    fn one(self) -> i64 { 1 }\n}\nextern fn labs(x: i64) -> i64;\npub let K: i64 = 3;\nlet e = E.A;\nif true {\n    print(e.one());\n}\n", None);
    assert_eq!(got, "use c;\nenum E {\n    A,\n}\nimpl E {\n    fn one(self) -> i64 { 1 }\n}\nextern fn labs(x: i64) -> i64;\npub let K: i64 = 3;\nfn main() {\nlet e = E.A;\nif true {\n    print(e.one());\n}\n}\n");
    // Plain `let`, `var` and `unsafe { }` at column 0 are statements; an
    // indented `fn` is in a block.
    let got = example_program("var s: String = [];\nunsafe { f(); }\n", None);
    assert_eq!(got, "fn main() {\nvar s: String = [];\nunsafe { f(); }\n}\n");
    // Not main: in a comment, a string, `fn main_loop`.
    for code in ["/*\nfn main() is what we wrap in\n*/\nprint(1);\n", "// fn main() {}\nprint(1);\n", "print(\"fn main() {\");\n"] {
        assert!(example_program(code, None).contains("fn main() {\n"), "{code}");
        assert_ne!(example_program(code, None), code, "{code}");
    }
    let whole = "fn main() {\n    print(1);\n}\n";
    assert_eq!(example_program(whole, Some("m")), whole);
    assert_eq!(example_program("pub fn main ( ) {}\n", None), "pub fn main ( ) {}\n");
}

/// The review's m3: rustdoc's info strings, and warnings.
#[test]
fn info_strings() {
    let b = |info: &str| markdown::CodeBlock { info: info.into(), text: String::new(), line: 0 };
    for (info, kl, no_run, ignore) in [("no_run", true, true, false), ("kl,no_run", true, true, false), ("kl, ignore", true, false, true), ("ignore", true, false, true), ("fragment", true, false, false), ("text", false, false, false), ("", true, false, false)] {
        let c = b(info);
        assert_eq!((c.is_kl(), c.has("no_run"), c.has("ignore")), (kl, no_run, ignore), "{info}");
    }
    assert!(b("norun").suspicious().is_some());
    assert!(b("kl-no_run").suspicious().is_some());
    assert!(b("should_panic").suspicious().is_some());
    assert!(b("kl norun").suspicious().is_some());
    for ok in ["kl", "kl no_run", "no_run", "text", "c", "sh", ""] {
        assert!(b(ok).suspicious().is_none(), "{ok}");
    }
}

/// The review's m4: deep nesting is text past MAX_NESTING (no stack
/// overflow), and lines of openers without closers take linear time.
#[test]
fn deep_and_long_input() {
    let start = std::time::Instant::now();
    for doc in [">".repeat(20000) + " x", "- ".repeat(20000) + "x", "*a ".repeat(100_000), "**a ".repeat(100_000), "[a ".repeat(100_000), "<a ".repeat(100_000), "` ``".repeat(50_000), "*a *b* ".repeat(50_000)] {
        let h = md(&doc);
        assert!(!h.is_empty());
    }
    // Nested emphasis stops at the limit, its markers kept as text.
    let nested = "*a ".repeat(100) + "b" + &"*".repeat(100);
    let h = inline(&nested, &|_| None);
    assert!(h.matches("<em>").count() <= markdown::MAX_NESTING, "{}", h.matches("<em>").count());
    assert!(start.elapsed().as_secs() < 20, "took {:?}", start.elapsed());
}

/// A link's text has no link in it (no `<a>` inside `<a>`).
#[test]
fn no_nested_links() {
    let h = inline("[see `trim` and <https://a.org/>](https://b.org/)", &|_| Some("x.html#fn.trim".into()));
    assert_eq!(h, "<a href=\"https://b.org/\">see <code>trim</code> and &lt;https://a.org/&gt;</a>");
}

/// A constant's value: cut before a comment, a long string keeps its quote.
#[test]
fn constant_values() {
    let t = |s: &str| init_pieces(s).iter().map(|p| p.text.clone()).collect::<String>();
    assert_eq!(t("1 // one\n    + 2"), "1 ...");
    assert_eq!(t("1 +\n    2"), "1 + 2");
    assert_eq!(t("0x40 // trailing"), "0x40");
    let long = format!("\"{}\"", "x".repeat(100));
    assert!(t(&long).ends_with("x...\"") && t(&long).chars().count() < 70, "{}", t(&long));
    assert!(t(&"1 + ".repeat(40)).ends_with(" ..."));
}

/// `.trigger()` and the other built-ins' names resolve; code spans in a
/// library's docs don't reach another library it doesn't use.
#[test]
fn library_names() {
    let set = libs();
    for n in [".trigger()", "trigger", ".len", "os.eprint", "Option.unwrap", "print"] {
        assert!(set.resolve(None, n).is_some(), "{n}");
    }
    let fmt = set.pages.iter().find(|p| p.name == "fmt").unwrap().m;
    let text = set.pages.iter().find(|p| p.name == "text").unwrap().m;
    assert!(set.resolve(Some(fmt), "text.trim").is_none(), "fmt doesn't use text");
    assert!(set.resolve(Some(text), "text.trim").is_some());
    assert!(set.resolve(Some(text), "Split.next").is_some());
    assert!(set.resolve(Some(text), "trim").is_some());
}

/// klc's libraries, documented.
fn libs() -> Set {
    collect(&Options { input: None, lib: true, private: false }).unwrap()
}

#[test]
fn every_library_item_is_documented() {
    let set = libs();
    let mut missing = Vec::new();
    for p in &set.pages {
        if p.name == "board" {
            // Generated from the map: its devices' tables document it.
            assert!(!p.devices.is_empty());
            continue;
        }
        if p.intro.text.trim().is_empty() {
            missing.push(format!("{}: no `//!` introduction", p.path));
        }
        for it in &p.items {
            if it.doc.text.trim().is_empty() {
                missing.push(format!("{}:{}: {}", p.path, it.line, it.full));
            }
            for m in &it.methods {
                if m.doc.text.trim().is_empty() {
                    missing.push(format!("{}:{}: {}", p.path, m.line, m.full));
                }
            }
        }
    }
    assert!(missing.is_empty(), "undocumented:\n{}", missing.join("\n"));
}

/// Every Kl example of the libraries' doc comments and the built-ins
/// parses and checks (`klc test --doc --lib`, in the suite, also runs
/// them).
#[test]
fn every_library_example_checks() {
    let set = collect(&Options { input: None, lib: true, private: true }).unwrap();
    let (tests, warnings) = doc_tests(&set, &|_| true, true);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(tests.len() >= 10, "only {} examples", tests.len());
    let none = |_: &Path| None;
    let files = Files { library: &crate::driver::library, read: &none, context: &[] };
    let mut bad = Vec::new();
    for t in &tests {
        let f = crate::driver::front_end("doctest.kl".into(), t.program.clone(), crate::target::Target::X86_64Linux, crate::target::Mmio::Mock, &files, false);
        if f.diags.has_errors() {
            bad.push(format!("{}:\n{}\n{}", t.name, t.program, f.diags.render_all(&f.src)));
        }
    }
    assert!(bad.is_empty(), "examples that don't check:\n{}", bad.join("\n"));
}

/// Every code span of the libraries' docs that names an item links to an
/// anchor the site has, and every signature's link too.
#[test]
fn library_links_resolve() {
    let set = libs();
    let files = crate::doc_html::site(&set);
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    for (name, html) in &files {
        for href in hrefs(html) {
            if href.starts_with("https://") || href.starts_with("http://") || href.starts_with("data:") {
                continue;
            }
            let (file, anchor) = href.split_once('#').map_or((href.as_str(), ""), |(f, a)| (f, a));
            let target = if file.is_empty() { name.as_str() } else { file };
            assert!(names.contains(&target), "{name}: a link to a missing file: {href}");
            if !anchor.is_empty() {
                let page = &files.iter().find(|(n, _)| n == target).unwrap().1;
                assert!(page.contains(&format!("id=\"{anchor}\"")), "{name}: a link to a missing anchor: {href}");
            }
        }
    }
}

/// The `href` values of a page (HTML-unescaped `&amp;` only).
fn hrefs(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    // Not the search script's own code.
    let html = html.split("<script>").next().unwrap_or(html);
    let mut rest = html;
    while let Some(k) = rest.find("href=\"") {
        let r = &rest[k + 6..];
        let e = r.find('"').unwrap();
        out.push(r[..e].replace("&amp;", "&"));
        rest = &r[e..];
    }
    out
}

/// The language server's built-ins all come from klc doc's table (one
/// table, after milestone L merged): every name it asks for is described.
#[test]
fn language_server_builtins_from_the_table() {
    let mut names: Vec<&str> = crate::names::BUILTIN_FUNCS.to_vec();
    names.extend(["eprint", "len", "cap", "trigger", "Option", "Result", "Some", "None", "Ok", "Err"]);
    names.extend(["is_some", "is_none", "is_ok", "is_err", "unwrap", "unwrap_err", "expect", "unwrap_or"]);
    for n in names {
        let (sig, doc) = crate::doc_builtins::lsp(n).unwrap_or_else(|| panic!("no description of `{n}`"));
        assert!(!sig.is_empty() && !doc.trim().is_empty(), "{n}");
    }
    let (_, doc) = crate::doc_builtins::lsp("unwrap").unwrap();
    assert!(doc.contains("On an `Option`") && doc.contains("On a `Result`"), "{doc}");
}

/// The pages klc doc makes of a program held in memory: `files` are
/// (name, text), the first the program's file. (Milestone W's review.)
fn site_of(files: &[(&str, &str)], private: bool) -> Vec<(String, String)> {
    let owned: Vec<(String, String)> = files.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect();
    let read = move |p: &Path| {
        let name = p.file_name()?.to_str()?;
        owned.iter().find(|(n, _)| n == name).map(|(_, t)| Ok(t.clone()))
    };
    let fs = Files { library: &crate::driver::library, read: &read, context: &[] };
    let mut src = Source::new(files[0].0.to_string(), files[0].1.to_string());
    let mut diags = Diags::default();
    let module = crate::modules::load(&fs, &mut src, &mut diags);
    assert!(!diags.has_errors(), "{}", diags.render_all(&src));
    let set = build(module, &src, &Options { input: Some(PathBuf::from(files[0].0)), lib: false, private });
    let site = crate::doc_html::site(&set);
    // Every link reaches a page and an anchor of it.
    let names: Vec<&str> = site.iter().map(|(n, _)| n.as_str()).collect();
    for (name, html) in &site {
        for href in hrefs(html) {
            let (file, anchor) = href.split_once('#').unwrap_or((href.as_str(), ""));
            let target = if file.is_empty() { name.as_str() } else { file };
            assert!(names.contains(&target), "{name}: a link to a missing file: {href}");
            if !anchor.is_empty() {
                let page = &site.iter().find(|(n, _)| n == target).unwrap().1;
                assert!(page.contains(&format!("id=\"{anchor}\"")), "{name}: a link to a missing anchor: {href}");
            }
        }
    }
    site
}

fn page<'a>(site: &'a [(String, String)], name: &str) -> &'a str {
    let html = &site.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no page {name}")).1;
    html.split("<script>").next().unwrap_or(html)
}

/// The HTML of the item with anchor `id` on a page: its `<section>`.
fn section<'a>(html: &'a str, id: &str) -> &'a str {
    let start = html.find(&format!("<section class=\"item\" id=\"{id}\"")).unwrap_or_else(|| panic!("no item {id}"));
    let rest = &html[start..];
    &rest[..rest.find("</section>").unwrap_or(rest.len())]
}

/// Text without tags (and `&gt;`, `&lt;` and `&amp;` unescaped).
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&gt;", ">").replace("&lt;", "<").replace("&amp;", "&")
}

const TRAITS_MAIN: &str = "use geo;

/// Has an area.
pub trait Shape {
    /// The area.
    fn area(self) -> i64;
    fn twice(self) -> i64 {
        self.area() * 2
    }
}

/// A square.
pub struct Square { side: i64 }

/// A stack.
pub struct Stack<T> { items: [dyn]T }

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
}

impl Shape for i64 {
    fn area(self) -> i64 { *self }
}

impl<T: Shape> Shape for Stack<T> {
    fn area(self) -> i64 { 0 }
}

impl geo.Perim for Square {
    fn perim(self) -> i64 { 4 * self.side }
}

/// A version.
#[derive(PartialOrd, Ord)]
pub struct Version { major: u32, minor: u32 }

impl Display for Version {
    fn fmt(self, f: *Formatter) {
        f.write(self.major, \".\", self.minor);
    }
}

/// A level.
#[derive(PartialOrd, Ord)]
pub enum Level { Low, High }

/// Holds a name.
pub struct Holder { name: String }

impl Drop for Holder {
    fn drop(var self) {}
}

/// The twice of anything with an area.
pub fn total<T: Shape>(x: *const T) -> i64 { x.twice() }

fn main() {}
";

const TRAITS_GEO: &str = "/// Has a perimeter.
pub trait Perim {
    fn perim(self) -> i64;
}

/// A point.
pub struct Point { x: i64, y: i64 }

impl Perim for Point {
    fn perim(self) -> i64 { self.x + self.y }
}
";

/// Each type's "Trait implementations": its `impl`s in every module, of
/// the program's traits and the prelude's, and its derives; a trait's
/// entry lists the `impl`s of every module; a bounded `impl` shows its
/// bounds; an enum's derive shows (milestone W's review, T12, T15).
#[test]
fn traits_review_d_trait_implementations() {
    let site = site_of(&[("main.kl", TRAITS_MAIN), ("geo.kl", TRAITS_GEO)], false);
    let main = page(&site, "main.html");
    let geo = page(&site, "geo.html");
    let square = plain(section(main, "struct.Square"));
    assert!(square.contains("Trait implementations"), "{square}");
    assert!(square.contains("impl Shape for Square") && square.contains("impl geo.Perim for Square"), "{square}");
    // Linked: the trait's entry, here and on geo's page.
    let sq = section(main, "struct.Square");
    assert!(sq.contains("href=\"#trait.Shape\"") && sq.contains("href=\"geo.html#trait.Perim\""), "{sq}");
    let stack = plain(section(main, "struct.Stack"));
    assert!(stack.contains("impl<T: Shape> Shape for Stack<T>"), "{stack}");
    let version = section(main, "struct.Version");
    let vt = plain(version);
    assert!(vt.contains("#[derive(PartialOrd)]") && vt.contains("#[derive(Ord)]") && vt.contains("impl Display for Version"), "{vt}");
    assert!(version.contains("href=\"builtins.html#bound.Display\"") && version.contains("href=\"builtins.html#bound.PartialOrd\""), "{version}");
    // An enum's derive in its signature, and its implementations.
    let level = plain(section(main, "enum.Level"));
    assert!(level.contains("#[derive(PartialOrd, Ord)]\npub enum Level"), "{level}");
    assert!(level.contains("Trait implementations") && level.contains("#[derive(Ord)]"), "{level}");
    let holder = plain(section(main, "struct.Holder"));
    assert!(holder.contains("impl Drop for Holder"), "{holder}");
    // The trait's entry: every `impl` of it, its methods first.
    let shape = plain(section(main, "trait.Shape"));
    let at = |s: &str| shape.find(s).unwrap_or_else(|| panic!("no {s} in {shape}"));
    assert!(at("fn area") < at("impl Shape for Square") && at("impl Shape for Square") < at("impl Shape for i64") && at("impl Shape for i64") < at("impl<T: Shape> Shape for Stack<T>"), "{shape}");
    // A module's trait: the `impl`s of the program too, each with its own
    // source.
    let perim = section(geo, "trait.Perim");
    let pt = plain(perim);
    assert!(pt.contains("impl geo.Perim for Square") && pt.contains("impl Perim for Point"), "{pt}");
    assert!(perim.contains("href=\"main.kl.html#L") && perim.contains("href=\"geo.kl.html#L"), "{perim}");
    assert!(plain(section(geo, "struct.Point")).contains("impl Perim for Point"));
    // A bound naming the program's trait links to it.
    assert!(section(main, "fn.total").contains("href=\"#trait.Shape\""), "{}", section(main, "fn.total"));
    // A type without any has no such section.
    let one = site_of(&[("main.kl", "/// P.\npub struct P { x: i64 }\nfn main() {}\n")], false);
    assert!(!page(&one, "main.html").contains("Trait implementations"));
}

/// The built-ins page shows each of the prelude's traits as lib/prelude.kl
/// declares it, with what an `impl` writes (milestone W's review, T12),
/// and the guide's chapters are the right ones (T13, D3).
#[test]
fn traits_review_d_prelude_traits() {
    let site = site_of(&[("main.kl", "fn main() {}\n")], false);
    let b = page(&site, "builtins.html");
    let ord = plain(section(b, "bound.PartialOrd"));
    assert!(ord.contains("pub trait PartialOrd: PartialEq {\n    fn partial_cmp(self, other: *const Self) -> Option<cmp.Ordering>;\n    fn lt(self, other: *const Self) -> bool { ... }"), "{ord}");
    assert!(ord.contains("impl PartialOrd for T { ... } writes partial_cmp; lt, le, gt and ge are provided"), "{ord}");
    assert!(ord.contains("use cmp;"), "{ord}");
    let total = plain(section(b, "bound.Ord"));
    for m in ["fn cmp(self, other: *const Self) -> cmp.Ordering", "fn max(self: Self, other: Self) -> Self", "fn min(", "fn clamp(self: Self, lo: Self, hi: Self) -> Self", "The larger of the two"] {
        assert!(total.contains(m), "{m}: {total}");
    }
    for (id, m) in [("bound.PartialEq", "fn eq(self, other: *const Self) -> bool;"), ("bound.PartialEq", "fn ne("), ("bound.Clone", "fn clone(self) -> Self;"), ("bound.Display", "fn fmt(self, f: *Formatter);"), ("bound.Debug", "fn fmt(self, f: *Formatter);"), ("bound.Drop", "fn drop(var self);"), ("bound.Copy", "pub trait Copy: Clone {}"), ("bound.Eq", "pub trait Eq: PartialEq {}")] {
        assert!(plain(section(b, id)).contains(m), "{id}: {m}");
    }
    assert!(b.contains("id=\"bound.PartialOrd.partial_cmp\""));
    // Every trait of the prelude and every method of each is shown.
    let prelude = crate::driver::PRELUDE_KL;
    for l in prelude.lines() {
        if let Some(r) = l.strip_prefix("pub trait ") {
            let name: String = r.chars().take_while(|c| c.is_alphanumeric()).collect();
            assert!(crate::doc_builtins::prelude_trait(&name).is_some(), "{name}");
            assert!(b.contains(&format!("id=\"bound.{name}\"")), "{name}");
        }
    }
    // (Methods of its traits: not those of its `impl`s, milestone E's
    // `FromIterator` for `[dyn]T` and `String`.)
    let mut in_impl = false;
    let methods = prelude
        .lines()
        .filter(|l| {
            if l.starts_with("impl") {
                in_impl = true;
            } else if l.starts_with("pub trait") {
                in_impl = false;
            }
            !in_impl && l.starts_with("    fn ")
        })
        .count();
    let shown: usize = ["Clone", "Copy", "PartialEq", "Eq", "PartialOrd", "Ord", "Debug", "Display", "Drop", "From", "Into", "TryFrom", "TryInto", "Iterator", "FnOnce", "FnMut", "Fn", "FromIterator", "DoubleEndedIterator"].iter().map(|t| crate::doc_builtins::prelude_trait(t).unwrap().1.len()).sum();
    assert_eq!(methods, shown);
    // The search finds a method.
    let idx = &site.iter().find(|(n, _)| n == "builtins.html").unwrap().1;
    assert!(idx.contains("\"PartialOrd.partial_cmp\""), "no search entry");
    // The chapters (T13, D3).
    let prelude_intro = crate::doc_builtins::GROUPS.iter().find(|g| g.0 == "bounds").unwrap().2;
    assert!(prelude_intro.ends_with("The guide's chapters 10 and 11."), "{prelude_intro}");
    assert!(b.contains("The guide's reference chapter (21)"));
    let guide = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/guide");
    for f in ["10-generics.md", "11-traits.md", "21-reference.md"] {
        assert!(guide.join(f).exists(), "{f}");
    }
}

/// A doc comment's `drop`, `Drop` and `Formatter` link to the prelude's
/// on the built-ins page only where they name them: a program's own items
/// of those names win (milestone W's review, R8).
#[test]
fn traits_review_d_own_names_win() {
    let own = "//! Mentions `drop` and `Formatter`.\n\n/// My own drop; see `Formatter`.\npub fn drop(x: i64) -> i64 {\n    x\n}\n\n/// My own formatter: `drop` it.\npub struct Formatter {\n    w: i64,\n}\n\nfn main() {\n    print(drop(1), \"\\n\");\n}\n";
    let site = site_of(&[("main.kl", own)], false);
    let main = page(&site, "main.html");
    assert!(main.contains("<a href=\"#fn.drop\"><code>drop</code></a>") && main.contains("<a href=\"#struct.Formatter\"><code>Formatter</code></a>"), "{main}");
    assert!(!main.contains("builtins.html#fn.drop") && !main.contains("builtins.html#type.Formatter"), "{main}");
    let plain_prog = "/// Frees with `drop`; see `Drop` and `Formatter`.\npub fn helper() -> i64 {\n    1\n}\n\nfn main() {}\n";
    let site = site_of(&[("main.kl", plain_prog)], false);
    let main = page(&site, "main.html");
    for l in ["builtins.html#fn.drop", "builtins.html#bound.Drop", "builtins.html#type.Formatter"] {
        assert!(main.contains(l), "{l}: {main}");
    }
}

/// klc doc's (and the guide's) colouring: `trait` is a keyword before a
/// trait's name, not in a variable's `for trait in xs` or `trait as u8`
/// (milestone W's review, T22).
#[test]
fn traits_review_d_trait_word() {
    let kw = |src: &str| crate::markdown::tokens(src).iter().filter(|(c, w)| *c == "kw" && *w == "trait").count();
    assert_eq!(kw("pub trait Shape: Display {}"), 1);
    assert_eq!(kw("trait Named {}"), 1);
    assert_eq!(kw("for trait in 0..3 {}"), 0);
    assert_eq!(kw("let x = trait as u8;"), 0);
    assert_eq!(kw("let trait = 5;"), 0);
    // A name that merely starts like `in`: still a trait.
    assert_eq!(kw("trait Index {}"), 1);
}

/// klc doc's colouring of milestone I's words (the tools review's T19):
/// `where` before a predicate or at a line's end, `type` before an
/// associated type's name; not a variable's.
#[test]
fn gtraits_where_and_type_words() {
    let kw = |src: &str, word: &str| crate::markdown::tokens(src).iter().filter(|(c, w)| *c == "kw" && *w == word).count();
    assert_eq!(kw("fn f<T>(x: T) -> T where T: Copy {", "where"), 1);
    assert_eq!(kw("impl Tr for V where T: Copy {", "where"), 1);
    assert_eq!(kw("fn e<T>(x: T) -> T\nwhere\n    T: Copy,\n{", "where"), 1);
    assert_eq!(kw("where Self.Item: Ord", "where"), 1);
    assert_eq!(kw("where += 1;", "where"), 0);
    assert_eq!(kw("where[0] = 2;", "where"), 0);
    assert_eq!(kw("let where = 1;", "where"), 0);
    assert_eq!(kw("for where in xs {}", "where"), 0);
    assert_eq!(kw("let b = where as u8 < 50;", "where"), 0);
    // A predicate on a type that doesn't start with a name (the
    // verification's NIT 17); not a comparison or a product.
    assert_eq!(kw("fn f<T>(x: T) -> i64 where <T as Tr>.Item: Copy {", "where"), 1);
    assert_eq!(kw("fn h<T>(x: T) -> i64 where [4]T: Copy {", "where"), 1);
    assert_eq!(kw("fn k<T>(x: T) -> i64 where *const T: Copy {", "where"), 1);
    assert_eq!(kw("let b = where < x;", "where"), 0);
    assert_eq!(kw("let b = where * y;", "where"), 0);
    assert_eq!(kw("    type Item;", "type"), 1);
    assert_eq!(kw("    type Output = V;", "type"), 1);
    assert_eq!(kw("let type = 1;", "type"), 0);
    assert_eq!(kw("let x = type + 1;", "type"), 0);
}

/// The built-ins page's table of the built-in conversions (milestone I,
/// plan §28.10; the tools review's T1) is the checker's rule
/// (`gtraits::lossless`), as W's `bound_docs_examples` checks the bounds:
/// a pair listed converts, every other pair of number types and `bool`
/// doesn't.
#[test]
fn gtraits_conversions_table() {
    use crate::types::{IntTy, Type};
    let entry = crate::doc_builtins::BUILTINS.iter().find(|b| b.id == "bound.From").expect("From's entry");
    let ty = |n: &str| match n {
        "f64" => Type::F64,
        "bool" => Type::Bool,
        _ => Type::Int(IntTy::from_name(n).unwrap_or_else(|| panic!("{n}"))),
    };
    let names = ["u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64", "f64", "bool"];
    let mut rows = 0;
    let mut bad = Vec::new();
    for line in entry.doc.lines().filter(|l| l.starts_with("| `")) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        let from = cells[0].trim_matches('`');
        let into: Vec<&str> = cells[1].split(',').map(|x| x.trim().trim_matches('`')).filter(|x| !x.is_empty()).collect();
        rows += 1;
        for to in names.iter().filter(|t| **t != from) {
            if crate::gtraits::lossless(&ty(from), &ty(to)) != into.contains(to) {
                bad.push(format!("{from} into {to}: the table says {}", into.contains(to)));
            }
        }
    }
    assert_eq!(rows, names.len(), "a row for each number type and bool");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each struct's and enum's "Automatic": the prelude's traits it has
/// without an `impl` or a derive, as the checker's `satisfies` says
/// (milestone X; plan §25.13): `Copy` only where structural, no `Clone`
/// or `Copy` with a `Drop`, no `Eq` with an f64, none of what an `impl`
/// or a derive gives (listed under "Trait implementations"), a generic
/// type's for type arguments that have them; each linked to the
/// built-ins page.
#[test]
fn automatic_traits() {
    let prog = "use geo;\n\n/// A point.\npub struct P { x: i64, y: i64 }\n\n/// Owns.\npub struct S { s: String }\n\n/// Floats.\npub struct F { f: f64 }\n\n/// Drops.\npub struct D { s: String }\n\nimpl Drop for D {\n    fn drop(var self) {}\n}\n\n/// Its own equality.\npub struct E { x: i64 }\n\nimpl PartialEq for E {\n    fn eq(self, o: *const E) -> bool { true }\n}\n\n/// Generic.\npub struct W<T> { t: T }\n\n/// Ordered.\n#[derive(PartialOrd, Ord)]\npub enum L { Low, High }\n\n/// Tagged.\npub enum Tg { A(i64), B(String) }\n\nfn main() {}\n";
    let geo = "/// A module's.\npub struct Q { x: i64 }\n";
    let site = site_of(&[("main.kl", prog), ("geo.kl", geo)], false);
    let main = page(&site, "main.html");
    let auto = |id: &str| {
        let s = plain(section(main, id));
        let at = s.find("Automatic").unwrap_or_else(|| panic!("no Automatic in {id}: {s}"));
        s[at + "Automatic".len()..].trim_start().lines().next().unwrap_or("").to_string()
    };
    assert_eq!(auto("struct.P"), "Copy, Clone, PartialEq, Eq, Debug, Display");
    assert_eq!(auto("struct.S"), "Clone, PartialEq, Eq, Debug, Display");
    assert_eq!(auto("struct.F"), "Copy, Clone, PartialEq, Debug, Display");
    assert_eq!(auto("struct.D"), "PartialEq, Eq, Debug, Display");
    assert_eq!(auto("struct.E"), "Copy, Clone, Debug, Display");
    assert_eq!(auto("struct.W"), "Copy, Clone, PartialEq, Eq, Debug, Display (for type arguments that have them)");
    assert_eq!(auto("enum.L"), "Copy, Clone, PartialEq, Eq, Debug, Display");
    assert_eq!(auto("enum.Tg"), "Clone, PartialEq, Eq, Debug, Display");
    // After "Trait implementations", which has the derives and `impl`s.
    let l = plain(section(main, "enum.L"));
    assert!(l.find("Trait implementations").unwrap() < l.find("Automatic").unwrap(), "{l}");
    // Linked to the built-ins page's traits.
    let p = section(main, "struct.P");
    assert!(p.contains("href=\"builtins.html#bound.Copy\"") && p.contains("href=\"builtins.html#bound.Display\""), "{p}");
    // A module's type too.
    assert!(plain(section(page(&site, "geo.html"), "struct.Q")).contains("Automatic"));
}

/// A type klc refuses at its declaration (the review's verification, N4:
/// a type that grows without end) gets no "Automatic" list: its traits
/// would be about a type that doesn't exist. A sound type beside it keeps
/// its list.
#[test]
fn automatic_traits_refused_type() {
    let prog = "/// Grows.\npub enum Ex<T> { Nil, More(T, box Ex<Option<T>>) }\n\n/// Grows too.\npub struct W<T> { a: [dyn]W<[2]T> }\n\n/// Fine.\npub struct P<T> { t: T }\n\nfn main() {}\n";
    let site = site_of(&[("main.kl", prog)], false);
    let main = page(&site, "main.html");
    assert!(!plain(section(main, "enum.Ex")).contains("Automatic"), "{}", plain(section(main, "enum.Ex")));
    assert!(!plain(section(main, "struct.W")).contains("Automatic"), "{}", plain(section(main, "struct.W")));
    assert!(plain(section(main, "struct.P")).contains("Automatic"));
}

/// A generic trait's page (milestone I, plan §28.10): its parameters with
/// their defaults, its associated types and constants, its `impl`s with
/// their arguments; klc's `fixed` library has a page.
#[test]
fn gtraits_pages() {
    let src = "/// Combining.\npub trait Combine<Rhs = Self> {\n    /// The result.\n    type Output;\n    /// How many.\n    let N: i64 = 2;\n    fn combine(self: Self, r: Rhs) -> Self.Output;\n}\n\n/// A value.\npub struct Fx { bits: i32 }\n\nimpl Combine<i32> for Fx {\n    type Output = Fx;\n    fn combine(self: Self, r: i32) -> Fx {\n        Fx { bits: self.bits * r }\n    }\n}\n\nfn main() {}\n";
    let site = site_of(&[("main.kl", src)], false);
    let main = page(&site, "main.html");
    let t = plain(section(main, "trait.Combine"));
    assert!(t.contains("pub trait Combine<Rhs = Self>"), "{t}");
    assert!(t.contains("type Output;") && t.contains("let N: i64 = 2;") && t.contains("The result."), "{t}");
    assert!(t.contains("impl Combine<i32> for Fx"), "{t}");
    let site = site_of(&[("main.kl", "use fixed;\nfn main() {\n    print(fixed.Fixed.ONE);\n}\n")], false);
    assert!(site.iter().any(|(n, _)| n == "fixed.html"), "no page for `fixed`");
    // The tools review's T1 and T8: `Fixed`'s page lists every `impl` (the
    // `ops` ones, the prelude's conversions with their associated values,
    // rule (c)'s `impl ops.Mul<Fixed> for i32`), its inherent constants
    // with its functions (not top-level `Fixed::ONE`); `ops` and `num`
    // have pages, `ops.Add`'s listing `Fixed`'s `impl`.
    let fixed = page(&site, "fixed.html");
    let f = plain(section(fixed, "struct.Fixed"));
    for want in ["impl ops.Add for Fixed", "type Output = Fixed;", "impl ops.Mul<i32> for Fixed", "impl ops.Mul<Fixed> for i32", "impl ops.AddAssign for Fixed", "impl ops.Neg for Fixed", "impl From<i16> for Fixed", "impl TryFrom<i32> for Fixed", "type Error = num.TryFromIntError;", "impl From<Fixed> for f64", "Constants, methods and associated functions"] {
        assert!(f.contains(want), "{want}: {f}");
    }
    assert!(plain(section(fixed, "const.Fixed.ONE")).contains("pub let ONE: Fixed = Fixed { bits: 65536 };"));
    assert!(!plain(fixed).contains("Fixed::"), "an internal key: {}", plain(fixed));
    assert!(fixed.contains("id=\"const.Fixed.ONE\""));
    assert!(site.iter().any(|(n, _)| n == "ops.html") && site.iter().any(|(n, _)| n == "num.html"), "no page for `ops` or `num`");
    assert!(plain(section(page(&site, "ops.html"), "trait.Add")).contains("impl ops.Add for Fixed"));
    // A program's `impl`s of `ops` traits on its type, and a `where`
    // clause in a signature.
    let prog = "use ops;\n/// A pair.\npub struct V { x: i64 }\nimpl ops.Add for V {\n    type Output = V;\n    fn add(self: Self, o: V) -> V { V { x: self.x + o.x } }\n}\nimpl ops.AddAssign for V {\n    fn add_assign(var self, o: V) { self.x = self.x + o.x; }\n}\nimpl V {\n    /// Nothing.\n    pub let ZERO: V = V { x: 0 };\n}\n/// Adds.\npub fn dot<T>(a: T, b: T) -> T\nwhere\n    T: ops.Add<Output = T> + Copy,\n{\n    a + b\n}\nfn main() {}\n";
    let site = site_of(&[("main.kl", prog)], false);
    let main = page(&site, "main.html");
    let v = plain(section(main, "struct.V"));
    for want in ["impl ops.Add for V", "type Output = V;", "impl ops.AddAssign for V"] {
        assert!(v.contains(want), "{want}: {v}");
    }
    let z = plain(section(main, "const.V.ZERO"));
    assert!(z.contains("pub let ZERO: V = V { x: 0 };") && z.contains("Nothing."), "{z}");
    let d = plain(section(main, "fn.dot"));
    assert!(d.contains("pub fn dot<T>(a: T, b: T) -> T\nwhere\n    T: ops.Add<Output = T> + Copy,"), "{d}");
    assert!(site.iter().any(|(n, _)| n == "ops.html"), "`use ops;` gives `ops` a page");
    let site = site_of(&[("main.kl", "fn main() {}\n")], false);
    assert!(!site.iter().any(|(n, _)| n == "ops.html" || n == "num.html"), "a page for an unused library");
    // An inherent `impl`'s `where` above its method, a trait method's
    // `where` laid out (the verification's MINOR 3, NIT 16).
    let prog = "/// Tr.\npub trait Tr<T> {\n    /// m\n    fn m<U>(self, u: U) -> T where U: Copy + Display;\n}\n/// S.\npub struct S<T> { v: T }\nimpl<T> S<T> where T: Copy {\n    /// get\n    pub fn get(self) -> T { self.v }\n}\nfn main() {}\n";
    let site = site_of(&[("main.kl", prog)], false);
    let main = page(&site, "main.html");
    let g = plain(section(main, "method.S.get"));
    assert!(g.contains("impl<T> S<T>\nwhere\n    T: Copy,\npub fn get(self) -> T"), "{g}");
    let t = plain(section(main, "trait.Tr"));
    assert!(t.contains("fn m<U>(self, u: U) -> T\nwhere\n    U: Copy + Display;"), "{t}");
}

/// Milestone J (plan §30.9): a function's `Fn` bounds as written (Rust's
/// sugar), its call-only and result-only parameters marked, a parameter
/// it keeps not; the prelude's `Fn` traits on the built-ins page.
#[test]
fn closures_parameters_and_traits() {
    let prog = "/// Calls `f` for each index.\npub fn each<F: FnMut(i64)>(n: i64, f: F) {\n    var f = f;\n    for i in 0..n {\n        f(i);\n    }\n}\n\npub struct Holder<F> {\n    f: F,\n}\n\n/// Keeps its closure.\npub fn keep<F: Fn(i64) -> i64>(f: F) -> Holder<F> {\n    Holder { f: f }\n}\n\n/// Logs around `f`.\npub fn logged<R, F: FnOnce() -> R>(f: F) -> R {\n    f()\n}\n\nfn main() {\n    each(2, |i| print(i));\n}\n";
    let site = site_of(&[("main.kl", prog)], false);
    let m = page(&site, "main.html");
    let each = plain(section(m, "fn.each"));
    assert!(each.contains("pub fn each<F: FnMut(i64)>(n: i64, f: F)"), "{each}");
    assert!(each.contains("Closure parameters") && each.contains("F: only called; it may be a closure that holds views"), "{each}");
    let keep = plain(section(m, "fn.keep"));
    assert!(keep.contains("pub fn keep<F: Fn(i64) -> i64>(f: F) -> Holder<F>") && !keep.contains("only called"), "{keep}");
    let logged = plain(section(m, "fn.logged"));
    assert!(logged.contains("R: only passed on as a result; it may be `()`") && logged.contains("F: only called"), "{logged}");
    let b = page(&site, "builtins.html");
    for t in ["bound.Fn", "bound.FnMut", "bound.FnOnce"] {
        assert!(b.contains(&format!("id=\"{t}\"")), "{t}");
        // Held by rule: no "`impl Fn for T` writes" (the tools review's NIT 3).
        let sec = plain(section(b, t));
        assert!(!sec.contains("for T {") && sec.contains("by rule"), "{sec}");
    }
    // A trait's method says what it does with its closure (NIT 3).
    let tr = "pub trait Visit {\n    /// Visits.\n    fn visit<F: FnMut(i64)>(self, f: F);\n}\n\nfn main() {}\n";
    let site = site_of(&[("main.kl", tr)], false);
    let v = plain(section(page(&site, "main.html"), "trait.Visit"));
    assert!(v.contains("F: only called; it may be a closure that holds views"), "{v}");
}

/// Milestone J-b's library in klc doc (plan §30.9): `Iterator`'s methods
/// that take a function on the prelude's page (whatever the program
/// names: klc doc loads the whole library), lib/iter.kl's adapters on
/// its page, and the built-ins page's `Option`, `Result`, sorting and
/// `fetch_update` entries.
#[test]
fn closures_library_pages() {
    let site = site_of(&[("main.kl", "fn main() {}\n")], false);
    let b = page(&site, "builtins.html");
    for id in ["method.Option.map", "method.Option.and_then", "method.Option.ok_or", "method.Result.map_err", "method.Result.ok", "fn.sort", "fn.sort_by", "fn.sort_by_key", "fn.retain", "method.atomic.fetch_update"] {
        assert!(b.contains(&format!("id=\"{id}\"")), "{id}");
    }
    assert!(plain(section(b, "fn.sort")).contains("Stable"));
}

/// Milestones LT1 (LT1f-3) and LT3a (plan §38.32): signatures and
/// declarations with their lifetimes as written: a function's with its
/// bounds and a type parameter's `T: 'a`, `*'a`, `[]'a`, `str<'a>`, a view
/// struct's, `'_`, `'static`, a trait object's `+ 'static`; a method of
/// `impl<'a> Lexer<'a>` under its block's header (an `impl` that writes
/// none, under none).
#[test]
fn lifetimes_as_written() {
    let prog = "/// A lexer.\npub struct Lexer<'a> { src: str, pos: i64 }\n\nimpl<'a> Lexer<'a> {\n    /// New.\n    pub fn new(src: str<'a>) -> Lexer<'a> { Lexer { src: src, pos: 0 } }\n}\n\nimpl Lexer {\n    /// Rest.\n    pub fn rest(self) -> str<'a> { self.src[self.pos..] }\n}\n\n/// Longest.\npub fn longest<'a, 'b: 'a, T: 'a + Copy>(x: str<'a>, y: str<'b>, p: *'a const i64, q: []'a const T, l: *const Lexer<'_>) -> str<'a> { x }\n\n/// Keeps.\npub fn keep(s: str<'static>, b: box dyn Show + 'static) {}\n\n/// Shows.\npub trait Show {\n    fn show(self) -> i64;\n}\n\nfn main() {}\n";
    let site = site_of(&[("main.kl", prog)], false);
    let m = page(&site, "main.html");
    let flat = |s: String| s.replace("&#39;", "'").split_whitespace().collect::<Vec<_>>().join(" ");
    let l = flat(plain(section(m, "struct.Lexer")));
    assert!(l.contains("pub struct Lexer<'a> {"), "{l}");
    let new = flat(plain(section(m, "method.Lexer.new")));
    assert!(new.contains("impl<'a> Lexer<'a> pub fn new(src: str<'a>) -> Lexer<'a>"), "{new}");
    let rest = flat(plain(section(m, "method.Lexer.rest")));
    assert!(rest.contains("pub fn rest(self) -> str<'a>") && !rest.contains("impl"), "{rest}");
    let f = flat(plain(section(m, "fn.longest")));
    assert!(f.contains("pub fn longest<'a, 'b: 'a, T: 'a + Copy>(") && f.contains("x: str<'a>,") && f.contains("p: *'a const i64,") && f.contains("q: []'a const T,") && f.contains("l: *const Lexer<'_>,") && f.contains(") -> str<'a>"), "{f}");
    // LT3a2 (n2): a type parameter's bounds in the order written.
    let site2 = site_of(&[("main.kl", "/// Ordered.\npub fn ord<'b, T: Copy + 'b>(x: *'b const T) -> *'b const T { x }\n\nfn main() {}\n")], false);
    let o = flat(plain(section(page(&site2, "main.html"), "fn.ord")));
    assert!(o.contains("pub fn ord<'b, T: Copy + 'b>(x: *'b const T) -> *'b const T"), "{o}");
    let k = flat(plain(section(m, "fn.keep")));
    assert!(k.contains("pub fn keep(s: str<'static>, b: box dyn Show + 'static)"), "{k}");
}

/// LT2's built-in methods are linked by their call form only (LD412): a
/// bare `iter` is usually a field, as lib/iter.kl's adapters' are.
#[test]
fn lt2_builtin_links_call_form() {
    let site = site_of(&[("main.kl", "/// Uses `iter()` and `bytes()`; its field `iter` is a name.\npub struct S { iter: i64 }\nfn main() {}\n")], false);
    let main = page(&site, "main.html");
    let s = section(main, "struct.S");
    assert!(s.contains("href=\"builtins.html#fn.iter\"") && s.contains("href=\"builtins.html#fn.bytes\""), "{s}");
    assert_eq!(s.matches("builtins.html#fn.iter\"").count(), 1, "{s}");
}

/// Milestone LT1b-2c (plan §38.30.17): a declaration of two lifetimes
/// shows both, its fields with theirs, and its `impl`'s methods theirs.
#[test]
fn two_lifetimes_as_written() {
    let prog = "/// Two views.\npub struct Two<'a, 'b> { x: str<'a>, y: str<'b> }\n\n/// Tokens.\npub enum Tok<'a, 'b> { A(str<'a>), B(str<'b>) }\n\nimpl<'a, 'b> Two<'a, 'b> {\n    /// The y.\n    pub fn gy(self) -> str<'b> { self.y }\n}\n\nfn main() {}\n";
    let site = site_of(&[("main.kl", prog)], false);
    let m = page(&site, "main.html");
    let flat = |s: String| s.replace("&#39;", "'").split_whitespace().collect::<Vec<_>>().join(" ");
    let t = flat(plain(section(m, "struct.Two")));
    assert!(t.contains("pub struct Two<'a, 'b> {") && t.contains("x: str<'a>") && t.contains("y: str<'b>"), "{t}");
    let e = flat(plain(section(m, "enum.Tok")));
    assert!(e.contains("pub enum Tok<'a, 'b>"), "{e}");
    let g = flat(plain(section(m, "method.Two.gy")));
    assert!(g.contains("impl<'a, 'b> Two<'a, 'b> pub fn gy(self) -> str<'b>"), "{g}");
}

/// Milestone LT3b (plan §38.34, W13, D1): a program's signature naming a
/// generic library type shows it as written (`iter.Iter<i64>`, never
/// klc's key `$iter.Iter`), and the built-ins page links the borrowing
/// iterators' types to their structs on the `iter` page (every link of
/// the site is checked to reach its anchor by `site_of`).
#[test]
fn lt3b_iter_types_as_written_and_linked() {
    let prog = "use iter;\n\n/// Counts.\npub fn count_big(it: iter.Iter<i64>) -> i64 {\n    var n = 0;\n    for x in it {\n        if *x > 3 { n += 1; }\n    }\n    n\n}\n\n/// Bytes.\npub fn spaces(s: str) -> iter.Bytes { s.bytes() }\n\nfn main() {}\n";
    let site = site_of(&[("main.kl", prog)], false);
    let m = page(&site, "main.html");
    let f = section(m, "fn.count_big");
    assert!(!f.contains("$iter") && plain(f).contains("iter.Iter<i64>"), "{f}");
    let b = page(&site, "builtins.html");
    for n in ["Iter", "IterMut", "Bytes", "Copied", "Cloned"] {
        assert!(b.contains(&format!("<a href=\"iter.html#struct.{n}\">")), "no link to {n}");
    }
}

/// Milestone LT3b (D2): klc's libraries' comments were rewritten within
/// their lines; every line keeps its number (lib lines are in the IR:
/// debug locations and bounds checks' messages), so the files keep their
/// lengths, and no rewritten comment opens a region or a fence.
#[test]
fn lt3b_library_lines_kept() {
    let iter = crate::driver::library("iter").expect("lib/iter.kl");
    let prelude = crate::driver::PRELUDE_KL;
    assert_eq!(iter.lines().count(), 781);
    assert_eq!(prelude.lines().count(), 660);
    assert!(iter.lines().take(8).all(|l| l.starts_with("//!") && !l.contains("```") && !l.starts_with("//#")));
    assert!(iter.lines().nth(9).is_some_and(|l| l == "//! ```kl"));
}

/// Milestone LT1+, T4: a setter's page says it has a store effect; a
/// plain function's doesn't.
#[test]
fn store_effect_line() {
    let prog = "pub struct S<'a> {\n    f: str,\n}\n\nimpl S {\n    /// Keeps `t`.\n    pub fn set(var self, t: str<'a>) {\n        self.f = t;\n    }\n\n    pub fn get(self) -> str {\n        self.f\n    }\n}\n\nfn main() {\n    let a = format(\"a\");\n    var s = S { f: a[..] };\n    s.set(a[..]);\n    print(s.get());\n}\n";
    let site = site_of(&[("main.kl", prog)], false);
    let m = page(&site, "main.html");
    let set = plain(section(m, "method.S.set"));
    assert!(set.contains("Stores") && set.contains("it stores views into what its writable parameters point to"), "{set}");
    assert!(!set.contains("Closure parameters"), "{set}");
    let get = plain(section(m, "method.S.get"));
    assert!(!get.contains("Stores"), "{get}");
}

