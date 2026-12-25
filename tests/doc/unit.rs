//! The Rust klc's unit tests of `klc doc` (doc_tests.rs at the git tag seed-1: doc.rs, doc_html.rs, markdown.rs),
//! moved here at h2: each test is a job `doc unit: NAME` that runs the klc under test
//! (`$KLC`) instead of calling klc's functions.
//!
//! - `to_html`, `inline` and `summary` are the hidden `klc doc --markdown FILE`'s three parts
//!   (SH6a0's md form: `to_html` with headings from `<h2>`, where the tests' `md` asked for `<h3>`,
//!   and every code span that is a name linked to `#NAME`, where the tests' resolver linked none);
//! - `highlight` is a `kl` fence's `<pre class="code kl">`, `highlight_lines` the lines of a source
//!   page (`klc doc FILE -o DIR`), `tokens`' classes the fence's `tok-` spans;
//! - `example_program` is what `klc test --doc` prints as "the example as compiled" when an
//!   example fails, which every example does with no clang on `PATH`;
//! - a `CodeBlock`'s info words are what `klc test --doc` does with the fence (run, built only,
//!   left out, a warning) and the class of its `<pre>`;
//! - `site_of` is `klc doc main.kl -o DIR` on files written to a directory, every link of the
//!   pages checked by tests/doc's `check_links`.
//!
//! What a test asked of an internal that the binary doesn't show is gone, and said so where it was.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::fmtunit::{Lsp, caught, q};
use crate::{Job, KLC};

fn klc(args: &[&str], dir: Option<&Path>, env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(KLC);
    c.args(args);
    if let Some(d) = dir {
        c.current_dir(d);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    crate::output_with_input(&mut c, None, std::time::Duration::from_secs(600)).unwrap_or_else(|e| panic!("klc {args:?}: {e}"))
}

/// An environment where klc finds no clang. (On a Mac klc runs /usr/bin/clang when `PATH` has none,
/// so there it is told it is on the PC.)
const NO_CLANG: [(&str, &str); if cfg!(target_os = "macos") { 2 } else { 1 }] = {
    #[cfg(target_os = "macos")]
    {
        [("PATH", "/nonexistent"), ("KLC_HOST", "x86_64-linux")]
    }
    #[cfg(not(target_os = "macos"))]
    {
        [("PATH", "/nonexistent")]
    }
};

fn text(o: &[u8]) -> String {
    String::from_utf8_lossy(o).into_owned()
}

/// A new directory for one test's files.
fn fresh(out_dir: &Path, what: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = out_dir.join(format!("doc-unit-{what}-{}", N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The parts of `klc doc --markdown`: the HTML, the summary, each line inline.
struct Md {
    html: String,
    summary: String,
    inline: Vec<String>,
}

fn markdown(out_dir: &Path, doc: &str) -> Md {
    let d = fresh(out_dir, "md");
    let f = d.join("doc.md");
    std::fs::write(&f, doc).unwrap();
    let o = klc(&["doc", "--markdown", f.to_str().unwrap()], None, &[]);
    let out = text(&o.stdout);
    assert!(o.status.success(), "klc doc --markdown: {:?}\n{}", o.status.code(), text(&o.stderr));
    let _ = std::fs::remove_dir_all(&d);
    let rest = out.strip_prefix("html\n").unwrap_or_else(|| panic!("no html part:\n{out}"));
    let s = rest.find("\nsummary\n").unwrap_or_else(|| panic!("no summary part:\n{out}"));
    let html = rest[..s].to_string();
    let rest = &rest[s + "\nsummary\n".len()..];
    let i = rest.find("\ninline\n").unwrap_or_else(|| panic!("no inline part:\n{out}"));
    let summary = rest[..i].to_string();
    let inline = rest[i + "\ninline\n".len()..].lines().map(str::to_string).collect();
    Md { html, summary, inline }
}

/// markdown.rs's `to_html(s, ..)`.
fn md(out_dir: &Path, s: &str) -> String {
    markdown(out_dir, s).html
}

/// markdown.rs's `inline(s, ..)` of a one-line `s`.
fn inline(out_dir: &Path, s: &str) -> String {
    assert!(!s.contains('\n'));
    let m = markdown(out_dir, s);
    assert_eq!(m.inline.len(), 1, "{s:?}: {:?}", m.inline);
    m.inline[0].clone()
}

/// markdown.rs's `highlight(src)`: a `kl` fence's code.
fn highlight(out_dir: &Path, src: &str) -> String {
    let h = md(out_dir, &format!("```kl\n{src}\n```"));
    let body = h.strip_prefix("<pre class=\"code kl\"><code>").and_then(|r| r.strip_suffix("</code></pre>\n")).unwrap_or_else(|| panic!("not one Kl fence: {h}"));
    body.to_string()
}

/// markdown.rs's `tokens(src)`: how many times `word` is a keyword (`tok-kw`) in a fence of `src`.
fn keyword_count(out_dir: &Path, src: &str, word: &str) -> usize {
    highlight(out_dir, src).matches(&format!("<span class=\"tok-kw\">{word}</span>")).count()
}

/// The `<pre>`s of a page: (class, text without tags, unescaped).
fn pres(html: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find("<pre class=\"") {
        let r = &rest[i + "<pre class=\"".len()..];
        let class = r[..r.find('"').unwrap()].to_string();
        let end = r.find("</pre>").unwrap();
        out.push((class, unescape(&plain(&r[r.find('>').unwrap() + 1..end]))));
        rest = &r[end..];
    }
    out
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

/// `&quot;` and `&#39;` too.
fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&#39;", "'")
}

fn html_in_doc_comments_is_text(o: &Path) {
    let h = md(o, "<script>alert(\"x\")</script> & <b>bold</b> a < b");
    assert!(!h.contains("<script>") && !h.contains("<b>"), "{h}");
    assert!(h.contains("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt; &amp; &lt;b&gt;bold&lt;/b&gt; a &lt; b"), "{h}");
    // In code spans, fences and headings too.
    let h = md(o, "`<script>` and\n\n```kl\nlet s = \"</script>\";\n```\n\n# <img src=x onerror=alert(1)>\n\n- <i>x</i>");
    assert!(!h.contains("<script") && !h.contains("<img") && !h.contains("<i>"), "{h}");
    assert!(h.contains("<code>&lt;script&gt;</code>"), "{h}");
}

fn links_only_to_safe_urls(o: &Path) {
    assert_eq!(inline(o, "[a](https://x.org/a_b)"), "<a href=\"https://x.org/a_b\">a</a>");
    assert_eq!(inline(o, "<https://x.org/>"), "<a href=\"https://x.org/\">https://x.org/</a>");
    for bad in ["[a](javascript:alert(1))", "[a](JavaScript:x)", "[a](data:text/html,x)", "[a](file.html)", "<javascript:alert(1)>", "[a](https://x.org/\"onclick=\"y)"] {
        let h = inline(o, bad);
        assert!(!h.contains("<a "), "{bad} gave {h}");
    }
}

/// (`--markdown` links a code span that is a name to `#NAME`: `a` is linked here, where the
/// original's resolver knew no names; a span over two lines is the paragraph's.)
fn code_spans(o: &Path) {
    let f = |s: &str| inline(o, s);
    assert_eq!(f("`a`"), "<a href=\"#a\"><code>a</code></a>");
    assert_eq!(f("``a`b``"), "<code>a`b</code>");
    assert_eq!(f("`` `x` ``"), "<code>`x`</code>");
    assert_eq!(md(o, "`a\nb`"), "<p><code>a b</code></p>\n");
    // No closing run: the backticks are text.
    assert_eq!(f("an `unclosed one"), "an `unclosed one");
    assert_eq!(f("``a`"), "``a`");
    // Nothing inside a code span is Markdown or HTML.
    assert_eq!(f("`*a* <b> &`"), "<code>*a* &lt;b&gt; &amp;</code>");
    // A span naming an item links (here every name is an item: the original's resolver knew
    // `trim` and not `nope`; that a span naming nothing stays code is `doc unit:
    // library_names`').
    assert_eq!(f("see `trim` and `nope`"), "see <a href=\"#trim\"><code>trim</code></a> and <a href=\"#nope\"><code>nope</code></a>");
}

fn emphasis_and_escapes(o: &Path) {
    let f = |s: &str| inline(o, s);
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

/// (Headings from `<h2>`: the original's `md` asked for `<h3>`.)
fn blocks(o: &Path) {
    let md = |s: &str| md(o, s);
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
    assert_eq!(md("# Errors\n\ntext"), "<h2>Errors</h2>\n<p>text</p>\n");
    assert_eq!(md("> quoted\n> more"), "<blockquote>\n<p>quoted\nmore</p>\n</blockquote>\n");
    assert_eq!(md("a\n\n---\n\nb"), "<p>a</p>\n<hr>\n<p>b</p>\n");
}

/// markdown.rs's `code_blocks`: each fence's info and text are its `<pre>`'s class (`code kl`
/// for Kl: `is_kl`) and code. (Its `line` and `has(word)` are dropped here: `klc test --doc`
/// shows them, the line in an example's name and the words in what it does with the example,
/// which `doc unit: info_strings` checks.)
fn code_blocks_and_their_languages(o: &Path) {
    let doc = "Text.\n\n```kl\nlet a = 1;\n```\n\n```\nlet b = 2;\n```\n\n```text\nout\n```\n\n~~~kl no_run\nx\n~~~\n\n    indented\n\n- item\n\n  ```kl fragment\n  in a list\n  ```";
    let h = md(o, doc);
    let got = pres(&h);
    let want: Vec<(String, String)> = [("code kl", "let a = 1;"), ("code kl", "let b = 2;"), ("code plain", "out"), ("code kl", "x"), ("code plain", "indented"), ("code kl", "in a list")].iter().map(|(c, t)| (c.to_string(), t.to_string())).collect();
    assert_eq!(got, want, "{h}");
    assert!(h.contains("<pre class=\"code kl\"><code><span class=\"tok-kw\">let</span> a = <span class=\"tok-num\">1</span>;</code></pre>"), "{h}");
    assert!(h.contains("<pre class=\"code plain\"><code>out</code></pre>"), "{h}");
    assert!(h.contains("<pre class=\"code plain\"><code>indented</code></pre>"), "{h}");
    // A fence that isn't closed runs to the end; a longer fence holds a
    // shorter one.
    assert_eq!(pres(&md(o, "```kl\nopen")).len(), 1);
    assert_eq!(pres(&md(o, "````\n```\ninner\n```\n````"))[0].1, "```\ninner\n```");
}

/// The lines of a source page (`NAME.kl.html`): each line's HTML.
fn source_lines(page: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut n = 1;
    loop {
        let start = format!("<span class=\"line\" id=\"L{n}\"><a class=\"ln\" href=\"#L{n}\">{n}</a>");
        let Some(i) = page.find(&start) else { break };
        let r = &page[i + start.len()..];
        let e = r.find('\n').unwrap_or(r.len());
        let line = r[..e].strip_suffix("</span>").unwrap_or_else(|| panic!("line {n}: {}", &r[..e]));
        // (The last line's `</code></pre>` follows it.)
        let line = line.strip_suffix("</span></code></pre>").map_or(line, |l| l);
        out.push(line.to_string());
        n += 1;
    }
    out
}

fn colouring(o: &Path) {
    assert_eq!(
        highlight(o, "fn f(x: u8) -> Option<i64> { print(\"<a>\", 'c', 0x1F); } // done"),
        "<span class=\"tok-kw\">fn</span> <span class=\"tok-fn\">f</span>(x: <span class=\"tok-type\">u8</span>) -&gt; <span class=\"tok-type\">Option</span>&lt;<span class=\"tok-type\">i64</span>&gt; { <span class=\"tok-fn\">print</span>(<span class=\"tok-str\">&quot;&lt;a&gt;&quot;</span>, <span class=\"tok-str\">&#39;c&#39;</span>, <span class=\"tok-num\">0x1F</span>); } <span class=\"tok-com\">// done</span>"
    );
    // A label, not a character; a register's attributes.
    assert!(highlight(o, "break 'outer;").contains("<span class=\"tok-attr\">&#39;outer</span>"));
    assert!(highlight(o, "reg ctl : RW u8 @ 0x00 linux;").contains("<span class=\"tok-attr\">linux</span>"));
    // Lines (`highlight_lines`, a source page's): a block comment and a string over lines are
    // closed and opened. (The original's "/* a\nb */ x\n\"s\nt\"\n", in a program klc doc reads.)
    let d = fresh(o, "colouring");
    std::fs::write(d.join("main.kl"), "/* a\nb */ fn main() {\n    let s = \"s\nt\";\n}\n").unwrap();
    let r = klc(&["doc", "main.kl", "-o", "out"], Some(&d), &[]);
    assert!(r.status.success(), "{}", text(&r.stderr));
    let ls = source_lines(&std::fs::read_to_string(d.join("out/main.kl.html")).unwrap());
    assert_eq!(ls.len(), 5, "{ls:?}");
    assert_eq!(ls[0], "<span class=\"tok-com\">/* a</span>");
    assert!(ls[1].starts_with("<span class=\"tok-com\">b */</span> <span class=\"tok-kw\">fn</span>"), "{}", ls[1]);
    assert!(ls[2].ends_with("<span class=\"tok-str\">&quot;s</span>") && ls[3].starts_with("<span class=\"tok-str\">t&quot;</span>"), "{ls:?}");
    // Whatever the input, no panic and every byte kept (as text).
    let samples = ["'", "'\\", "\"\\", "/*", "é'é'", "'\\x4", "0x", "a'b'c", "\u{1F600}x'", "//é\n'é"];
    for s in samples {
        let joined = unescape(&plain(&highlight(o, s)));
        assert_eq!(joined, s);
    }
}

fn summaries(o: &Path) {
    let summary = |s: &str| markdown(o, s).summary;
    assert_eq!(summary("The first sentence here. The second."), "The first sentence here.");
    assert_eq!(summary("`text.trim` it. More."), "text.trim it.");
    assert_eq!(summary("e.g. a short one"), "e.g. a short one");
    assert_eq!(summary("```kl\ncode\n```\n\nAfter."), "After.");
    assert!(summary(&"word ".repeat(100)).ends_with(" ..."));
}

/// doc.rs's `example_program(code, module)` of each example: `module` is `Some("m")` for the
/// examples of a module m.kl and None for a program's (a file with `fn main`). With no clang on
/// `PATH` every example fails, and `klc test --doc` prints each as compiled.
fn example_programs(out_dir: &Path, codes: &[&str], module: Option<&str>) -> Vec<String> {
    let d = fresh(out_dir, "examples");
    let name = module.unwrap_or("p");
    let mut src = format!("//! The examples.\n");
    for c in codes {
        src.push_str("//!\n//! ```kl\n");
        for l in c.lines() {
            src.push_str(&format!("//! {l}\n").replace("//! \n", "//!\n"));
        }
        src.push_str("//! ```\n");
    }
    src.push_str("\n/// F.\npub fn f() -> i64 {\n    1\n}\n");
    if module.is_none() {
        src.push_str("\nfn main() {}\n");
    }
    let file = format!("{name}.kl");
    std::fs::write(d.join(&file), &src).unwrap();
    let r = klc(&["test", "--doc", &file], Some(&d), &NO_CLANG);
    let out = text(&r.stdout);
    let mut programs = Vec::new();
    let mut cur: Option<String> = None;
    for l in out.lines() {
        if l == "      --- the example as compiled" {
            cur = Some(String::new());
        } else if let (Some(p), Some(body)) = (cur.as_mut(), l.strip_prefix("      ")) {
            // `NNN TEXT`, the number right-aligned in three columns.
            assert!(body.len() >= 4 && body[..3].trim().parse::<usize>().is_ok(), "{l:?}\n{out}");
            p.push_str(body.get(4..).unwrap_or(""));
            p.push('\n');
        } else if let Some(p) = cur.take() {
            programs.push(p);
        }
    }
    if let Some(p) = cur {
        programs.push(p);
    }
    assert_eq!(programs.len(), codes.len(), "the examples as compiled:\n{out}{}", text(&r.stderr));
    programs
}

fn examples_as_programs(o: &Path) {
    let m = example_programs(o, &["fn main() {\n}\n", "let a = m.f();\n", "use os;\n\nlet a = 1;\n", "use m.{f};\nf();\n"], Some("m"));
    assert_eq!(m[0], "fn main() {\n}\n");
    assert_eq!(m[1], "use m;\nfn main() {\nlet a = m.f();\n}\n");
    assert_eq!(m[2], "use m;\nuse os;\nfn main() {\n\nlet a = 1;\n}\n");
    assert_eq!(m[3], "use m.{f};\nfn main() {\nf();\n}\n");
    let p = example_programs(o, &["print(1);\n", "fn mainly() {}\nmainly();\n"], None);
    assert_eq!(p[0], "fn main() {\nprint(1);\n}\n");
    // `fn mainly` isn't main.
    assert!(p[1].contains("fn main() {"));
}

/// The review's m1 and m2: an example's items are hoisted out of the
/// `fn main` made for it; `fn main` in a comment or a string isn't one.
fn examples_with_items(o: &Path) {
    let not_main = ["/*\nfn main() is what we wrap in\n*/\nprint(1);\n", "// fn main() {}\nprint(1);\n", "print(\"fn main() {\");\n"];
    let whole = "fn main() {\n    print(1);\n}\n";
    let mut codes = vec![
        "fn helper() -> i64 { 2 }\nassert_eq(helper(), 2);\n",
        "use c;\nenum E {\n    A,\n}\nimpl E {\n    fn one(self) -> i64 { 1 }\n}\nextern fn labs(x: i64) -> i64;\npub let K: i64 = 3;\nlet e = E.A;\nif true {\n    print(e.one());\n}\n",
        "var s: String = [];\nunsafe { f(); }\n",
        "pub fn main ( ) {}\n",
    ];
    codes.extend(not_main);
    let p = example_programs(o, &codes, None);
    assert_eq!(p[0], "fn helper() -> i64 { 2 }\nfn main() {\nassert_eq(helper(), 2);\n}\n");
    // Several lines; impl, enum, extern fn, pub let; use anywhere at column 0.
    assert_eq!(p[1], "use c;\nenum E {\n    A,\n}\nimpl E {\n    fn one(self) -> i64 { 1 }\n}\nextern fn labs(x: i64) -> i64;\npub let K: i64 = 3;\nfn main() {\nlet e = E.A;\nif true {\n    print(e.one());\n}\n}\n");
    // Plain `let`, `var` and `unsafe { }` at column 0 are statements; an
    // indented `fn` is in a block.
    assert_eq!(p[2], "fn main() {\nvar s: String = [];\nunsafe { f(); }\n}\n");
    assert_eq!(p[3], "pub fn main ( ) {}\n");
    // Not main: in a comment, a string, `fn main_loop`.
    for (code, got) in not_main.iter().zip(&p[4..]) {
        assert!(got.contains("fn main() {\n"), "{code}");
        assert_ne!(got, code, "{code}");
    }
    let m = example_programs(o, &["struct P { x: i64 }\nlet p = P { x: 1 };\nassert_eq(p.x, 1);\n", whole], Some("m"));
    assert_eq!(m[0], "use m;\nstruct P { x: i64 }\nfn main() {\nlet p = P { x: 1 };\nassert_eq(p.x, 1);\n}\n");
    assert_eq!(m[1], whole);
}

/// The review's m3: rustdoc's info strings, and warnings. A `CodeBlock`'s `is_kl()` is its
/// `<pre>`'s class; `has("no_run")` is `klc test --doc` building the example without running it;
/// `has("ignore")` (and not Kl, and `fragment`) leaving it out; `suspicious()` a warning.
fn info_strings(o: &Path) {
    // (info, kl, no_run, ignore)
    let cases = [("no_run", true, true, false), ("kl,no_run", true, true, false), ("kl, ignore", true, false, true), ("ignore", true, false, true), ("fragment", true, false, false), ("text", false, false, false), ("", true, false, false)];
    let suspicious = ["norun", "kl-no_run", "should_panic", "kl norun"];
    let fine = ["kl", "kl no_run", "no_run", "text", "c", "sh", ""];
    let mut infos: Vec<&str> = cases.iter().map(|c| c.0).collect();
    infos.extend(suspicious);
    infos.extend(fine);
    // The fences' classes.
    let doc: String = infos.iter().map(|i| format!("```{i}\nassert_eq(1, 1);\n```\n\n")).collect();
    let classes: Vec<String> = pres(&md(o, &doc)).into_iter().map(|p| p.0).collect();
    assert_eq!(classes.len(), infos.len());
    // A module of them, a fence at line 3 + 4k.
    let d = fresh(o, "info");
    let mut src = String::from("//! Fences.\n");
    for i in &infos {
        src.push_str(&format!("//!\n//! ```{i}\n//! assert_eq(1, 1);\n//! ```\n"));
    }
    src.push_str("\n/// F.\npub fn f() {}\n");
    std::fs::write(d.join("info.kl"), &src).unwrap();
    let r = klc(&["test", "--doc", "info.kl"], Some(&d), &[]);
    let (out, err) = (text(&r.stdout), text(&r.stderr));
    assert!(r.status.success(), "{out}{err}");
    let at = |k: usize| format!("info.kl:{}", 3 + 4 * k);
    let listed = |k: usize| out.lines().find(|l| l.starts_with("ok    ") && l.contains(&format!("({})", at(k))));
    let warned = |k: usize| err.lines().any(|l| l.starts_with(&format!("warning: {}: ", at(k))));
    for (k, (info, kl, no_run, ignore)) in cases.iter().enumerate() {
        assert_eq!(classes[k] == "code kl", *kl, "{info}: {}", classes[k]);
        let l = listed(k);
        assert_eq!(l.is_some_and(|l| l.ends_with(" (built, not run)")), *no_run, "{info}: {l:?}");
        if *ignore || !*kl {
            assert!(l.is_none(), "{info}: {l:?}");
        } else if *info != "fragment" {
            assert!(l.is_some(), "{info} wasn't tested:\n{out}");
        }
    }
    for k in cases.len()..cases.len() + suspicious.len() {
        assert!(warned(k), "{}: no warning\n{err}", infos[k]);
    }
    for k in cases.len() + suspicious.len()..infos.len() {
        assert!(!warned(k), "{}: a warning\n{err}", infos[k]);
    }
    for k in 0..cases.len() {
        assert!(!warned(k), "{}: a warning\n{err}", infos[k]);
    }
}

/// The review's m4: deep nesting is text past MAX_NESTING (no stack
/// overflow), and lines of openers without closers take linear time.
fn deep_and_long_input(o: &Path) {
    let start = std::time::Instant::now();
    for doc in [">".repeat(20000) + " x", "- ".repeat(20000) + "x", "*a ".repeat(100_000), "**a ".repeat(100_000), "[a ".repeat(100_000), "<a ".repeat(100_000), "` ``".repeat(50_000), "*a *b* ".repeat(50_000)] {
        let h = md(o, &doc);
        assert!(!h.is_empty());
    }
    // Nested emphasis stops at the limit (markdown.rs's MAX_NESTING, 64), its markers kept as
    // text.
    let nested = "*a ".repeat(100) + "b" + &"*".repeat(100);
    let h = inline(o, &nested);
    assert!(h.matches("<em>").count() <= 64, "{}", h.matches("<em>").count());
    assert!(start.elapsed().as_secs() < 20, "took {:?}", start.elapsed());
}

/// A link's text has no link in it (no `<a>` inside `<a>`).
fn no_nested_links(o: &Path) {
    let h = inline(o, "[see `trim` and <https://a.org/>](https://b.org/)");
    assert_eq!(h, "<a href=\"https://b.org/\">see <code>trim</code> and &lt;https://a.org/&gt;</a>");
}

/// A constant's value (doc.rs's `init_pieces`, the value its page shows): cut before a comment,
/// a long string keeps its quote. (Each value in a program's `pub let`; the last one ends with
/// `1` where the original's ended with `+`.)
fn constant_values(o: &Path) {
    let long = format!("\"{}\"", "x".repeat(100));
    let many = "1 + ".repeat(40) + "1";
    let values = ["1 // one\n    + 2", "1 +\n    2", "0x40 // trailing\n    ", &long, &many];
    let d = fresh(o, "consts");
    let mut src = String::new();
    for (k, v) in values.iter().enumerate() {
        let ty = if v.starts_with('"') { "str" } else { "i64" };
        src.push_str(&format!("/// C{k}.\npub let C{k}: {ty} = {v};\n\n"));
    }
    src.push_str("fn main() {}\n");
    std::fs::write(d.join("main.kl"), &src).unwrap();
    let r = klc(&["doc", "main.kl", "-o", "out"], Some(&d), &[]);
    assert!(r.status.success(), "{}", text(&r.stderr));
    let main = std::fs::read_to_string(d.join("out/main.html")).unwrap();
    let t = |k: usize| -> String {
        let sec = section(&main, &format!("const.C{k}"));
        let sig = &sec[sec.find("<pre class=\"sig\">").unwrap()..];
        let sig = unescape(&plain(&sig[..sig.find("</pre>").unwrap()]));
        let v = &sig[sig.find(" = ").unwrap_or_else(|| panic!("{sig}")) + 3..];
        v.strip_suffix(';').unwrap_or_else(|| panic!("{sig}")).to_string()
    };
    assert_eq!(t(0), "1 ...");
    assert_eq!(t(1), "1 + 2");
    assert_eq!(t(2), "0x40");
    assert!(t(3).ends_with("x...\"") && t(3).chars().count() < 70, "{}", t(3));
    assert!(t(4).ends_with(" ..."), "{}", t(4));
}

/// `.trigger()` and the other built-ins' names resolve; code spans in a
/// library's docs don't reach another library it doesn't use. (doc.rs's `Set::resolve`, as the
/// pages link: a program's doc comment naming built-ins, a module that doesn't use `text` and
/// one that does naming `text.trim`, and lib/text.kl's own `trim`s on its page. The original's
/// `Split.next` from text's docs is dropped: text's docs don't name it, and the binary resolves
/// only the names a doc comment holds.)
fn library_names(o: &Path) {
    let d = fresh(o, "names");
    std::fs::write(d.join("main.kl"), "use os;\nuse a;\nuse b;\n\n/// Uses `.trigger()`, `trigger`, `.len`, `os.eprint`, `Option.unwrap` and `print`.\npub fn f() {}\n\nfn main() {\n    a.g();\n    b.h();\n}\n").unwrap();
    std::fs::write(d.join("a.kl"), "//! A module without `use text;`: `text.trim` isn't its.\n\n/// G.\npub fn g() {}\n").unwrap();
    std::fs::write(d.join("b.kl"), "//! A module with `use text;`: `text.trim` is.\n\nuse text;\n\n/// H.\npub fn h() {\n    print(text.trim(\" x \"));\n}\n").unwrap();
    let r = klc(&["doc", "main.kl", "-o", "out"], Some(&d), &[]);
    assert!(r.status.success(), "{}", text(&r.stderr));
    let read = |f: &str| std::fs::read_to_string(d.join("out").join(f)).unwrap().split("<script>").next().unwrap().to_string();
    let main = read("main.html");
    let f = section(&main, "fn.f");
    for n in [".trigger()", "trigger", ".len", "os.eprint", "Option.unwrap", "print"] {
        assert!(f.contains(&format!("\"><code>{n}</code></a>")), "{n}: {f}");
    }
    let (a, b) = (read("a.html"), read("b.html"));
    assert!(a.contains("<code>text.trim</code>") && !a.contains("\"><code>text.trim</code></a>"), "a doesn't use text: {a}");
    assert!(b.contains("<a href=\"text.html#fn.trim\"><code>text.trim</code></a>"), "{b}");
    let t = read("text.html");
    assert!(t.contains("<a href=\"#fn.trim\"><code>trim</code></a>"), "text's own `trim`");
}

/// klc's libraries, documented: every page of `klc doc --lib` (but the board's, whose devices'
/// tables document it) has its introduction, and no item or method says "No documentation".
fn every_library_item_is_documented(o: &Path) {
    let d = fresh(o, "lib");
    let r = klc(&["doc", "--lib", "-o", "out"], Some(&d), &[]);
    assert!(r.status.success(), "{}", text(&r.stderr));
    let mut missing = Vec::new();
    let mut pages = 0;
    for e in std::fs::read_dir(d.join("out")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let Some(m) = name.strip_suffix(".kl.html") else { continue };
        let html = std::fs::read_to_string(d.join("out").join(format!("{m}.html"))).unwrap();
        let html = html.split("<script>").next().unwrap();
        pages += 1;
        if m == "board" {
            assert!(html.contains("id=\"device."), "board: no devices");
            continue;
        }
        if !html.contains("<div class=\"doc intro\">") {
            missing.push(format!("{m}: no `//!` introduction"));
        }
        let mut rest = html;
        while let Some(i) = rest.find("<section class=\"item\" id=\"") {
            let s = &rest[i..];
            let end = s.find("</section>").unwrap_or(s.len());
            if s[..end].contains("<div class=\"doc nodoc\">") {
                let id = &s["<section class=\"item\" id=\"".len()..];
                missing.push(format!("{m}: {}", &id[..id.find('"').unwrap()]));
            }
            rest = &s[end..];
        }
    }
    assert!(pages > 10, "only {pages} library pages");
    assert!(missing.is_empty(), "undocumented:\n{}", missing.join("\n"));
}

/// Every Kl example of the libraries' doc comments and the built-ins (their private items' too)
/// parses and checks: `klc test --doc --lib` with no clang on `PATH`, so that every example that
/// checks fails only for want of clang. (doc::doc_tests runs them too, all passing.)
fn every_library_example_checks(o: &Path) {
    let r = klc(&["test", "--doc", "--lib"], Some(o), &NO_CLANG);
    let (out, err) = (text(&r.stdout), text(&r.stderr));
    assert!(err.trim().is_empty(), "warnings:\n{err}");
    let mut tests = 0;
    let mut bad = Vec::new();
    let lines: Vec<&str> = out.lines().collect();
    for (k, l) in lines.iter().enumerate() {
        if l.starts_with("ok    ") {
            bad.push(format!("{l}: ran without clang"));
        }
        if l.starts_with("FAIL  ") {
            tests += 1;
            let why = lines.get(k + 1).copied().unwrap_or("");
            if !l.ends_with(" (does not compile)") || !why.starts_with("      klc: can't run clang") {
                let end = lines[k + 1..].iter().position(|x| x.starts_with("FAIL  ") || x.starts_with("ok    ")).map_or(lines.len(), |e| k + 1 + e);
                bad.push(lines[k..end].join("\n"));
            }
        }
    }
    assert!(tests >= 10, "only {tests} examples:\n{out}");
    assert!(bad.is_empty(), "examples that don't check:\n{}", bad.join("\n"));
}

// (library_links_resolve: dropped, the same as the suite's `klc doc: klc's libraries, the
// built-ins and the board's registers` (doc::library_pages), which checks every link of every page
// of `klc doc --lib` (tests/doc's `check_links`: every file and anchor there, every id once).)

/// The language server's built-ins all come from klc doc's table (one table, after milestone L
/// merged): every name it asks for is described. (doc_builtins.rs's `lsp(name)`, which the
/// server's hover on a built-in shows: its signature as a Kl block, then its description; where
/// the hover shows something else (on `alloc(i64)` the call's type) or nothing (`Option` and
/// `Result` in a type), the completion item's documentation, which is the same table's signature
/// and first paragraph.)
fn language_server_builtins_from_the_table(_: &Path) {
    // (names.rs's BUILTIN_FUNCS, then the original's other names.)
    let src = "use os;\n\ndevice D at 0x10 {\n    reg kick : W @ 0x00 trigger;\n}\n\nstruct P {\n    x: i64,\n}\n\nfn opt(o: Option<i64>, r: Result<i64, str>) {\n    print(o.is_some(), o.is_none(), r.is_ok(), r.is_err());\n    print(o.unwrap(), r.unwrap(), r.unwrap_err(), o.expect(\"o\"), r.expect(\"r\"), o.unwrap_or(0), r.unwrap_or(0));\n}\n\nfn main() {\n    var v: [dyn]i64 = [];\n    append(&v, 1);\n    print(v.len, v.cap);\n    os.eprint(\"e\");\n    let b = alloc(i64);\n    free(b);\n    var a = 1;\n    var c = 2;\n    swap(&a, &c);\n    let t = take(&a);\n    let s = format(\"x\");\n    let s2 = clone(&s);\n    assert(true);\n    assert_eq(1, 1);\n    assert_ne(1, 2);\n    print(size_of(P), align_of(P), offset_of(P, x), t, s2);\n    D.kick.trigger();\n    let o: Option<i64> = Some(1);\n    let n: Option<i64> = None;\n    let r: Result<i64, str> = Ok(1);\n    let e: Result<i64, str> = Err(\"e\");\n    opt(o, r);\n    opt(n, e);\n    panic(\"p\");\n}\n";
    let mut names: Vec<&str> = ["print", "alloc", "free", "append", "panic", "take", "swap", "clone", "format", "assert", "assert_eq", "assert_ne", "size_of", "align_of", "offset_of"].to_vec();
    names.extend(["eprint", "len", "cap", "trigger", "Option", "Result", "Some", "None", "Ok", "Err"]);
    names.extend(["is_some", "is_none", "is_ok", "is_err", "unwrap", "unwrap_err", "expect", "unwrap_or"]);
    let mut s = Lsp::start();
    let uri = "file:///tmp/kl-doc-unit/builtins.kl";
    s.open(uri, 1, src);
    // Completion in an empty statement: every built-in, with its documentation.
    let curi = "file:///tmp/kl-doc-unit/complete.kl";
    s.open(curi, 1, "fn main() {\n    \n}\n");
    let items = s.request("textDocument/completion", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":1,"character":4}}}}"#, q(curi)));
    let items = if items.arr().is_empty() { items.get("items").clone() } else { items };
    let completion = |n: &str| -> String { items.arr().iter().find(|i| i.get("label").str() == Some(n)).and_then(|i| i.get("documentation").str().map(str::to_string)).unwrap_or_default() };
    let mut problems = Vec::new();
    for n in names {
        // A use of the name that isn't part of a longer word: after a `.` if there is one (the
        // methods, `.trigger()` and not the register's attribute), else the first.
        let uses: Vec<usize> = src
            .match_indices(n)
            .map(|(i, _)| i)
            .filter(|&i| {
                let before = src[..i].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                let after = src[i + n.len()..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                before && after
            })
            .collect();
        let at = uses.iter().copied().find(|&i| src[..i].ends_with('.')).or(uses.first().copied()).unwrap_or_else(|| panic!("no `{n}` in the program"));
        let line = src[..at].matches('\n').count();
        let col = at - src[..at].rfind('\n').map_or(0, |k| k + 1);
        let h = s.request("textDocument/hover", &format!(r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{line},"character":{col}}}}}"#, q(uri)));
        let v = h.get("contents").get("value").str().unwrap_or("").to_string();
        // "```kl\nSIG\n```\n\nDOC" (a call's hover may have the instance's signature first).
        let ok = v.split("```kl\n").skip(1).any(|b| b.split_once("\n```").is_some_and(|(sig, doc)| !sig.trim().is_empty() && !doc.trim().is_empty()));
        // (The completion item's: "SIG\n\nPARAGRAPH".)
        let c = completion(n);
        let in_completion = c.split_once("\n\n").is_some_and(|(sig, doc)| !sig.trim().is_empty() && !doc.trim().is_empty());
        if !ok && !in_completion {
            problems.push(format!("no description of `{n}` (line {line}, character {col}): {v:?}; completion: {c:?}"));
        }
        if n == "unwrap" && !(v.contains("On an `Option`") && v.contains("On a `Result`")) {
            problems.push(format!("unwrap: {v}"));
        }
    }
    s.finish();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The pages klc doc makes of a program: `files` are (name, text), the first the program's file;
/// every link reaches a page and an anchor of it. (Milestone W's review; `klc doc main.kl -o
/// DIR`.)
fn site_of(out_dir: &Path, files: &[(&str, &str)], private: bool) -> Vec<(String, String)> {
    let d = fresh(out_dir, "site");
    for (n, t) in files {
        std::fs::write(d.join(n), t).unwrap();
    }
    let mut args = vec!["doc", files[0].0, "-o", "out"];
    if private {
        args.push("--private");
    }
    let r = klc(&args, Some(&d), &[]);
    assert!(r.status.success(), "klc doc: {:?}\n{}", r.status.code(), text(&r.stderr));
    if let Err(e) = crate::doc::check_links(&d.join("out")) {
        panic!("{e}");
    }
    let mut site: Vec<(String, String)> = std::fs::read_dir(d.join("out")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "html")).map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap())).collect();
    site.sort();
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
fn traits_review_d_trait_implementations(o: &Path) {
    let site = site_of(o, &[("main.kl", TRAITS_MAIN), ("geo.kl", TRAITS_GEO)], false);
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
    let one = site_of(o, &[("main.kl", "/// P.\npub struct P { x: i64 }\nfn main() {}\n")], false);
    assert!(!page(&one, "main.html").contains("Trait implementations"));
}

/// The built-ins page shows each of the prelude's traits as lib/prelude.kl
/// declares it, with what an `impl` writes (milestone W's review, T12),
/// and the guide's chapters are the right ones (T13, D3). (doc_builtins.rs's `prelude_trait`
/// is the page's entries: a trait's `bound.T` anchor and its declaration's methods; its
/// GROUPS' introduction of the bounds is the page's text.)
fn traits_review_d_prelude_traits(o: &Path) {
    let site = site_of(o, &[("main.kl", "fn main() {}\n")], false);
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
    let prelude = std::fs::read_to_string(crate::repo().join("lib/prelude.kl")).unwrap();
    for l in prelude.lines() {
        if let Some(r) = l.strip_prefix("pub trait ") {
            let name: String = r.chars().take_while(|c| c.is_alphanumeric()).collect();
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
    // (Shown: the methods of each trait's declaration on the page, "The trait (lib/prelude.kl)".)
    let shown: usize = ["Clone", "Copy", "PartialEq", "Eq", "PartialOrd", "Ord", "Debug", "Display", "Drop", "From", "Into", "TryFrom", "TryInto", "Iterator", "FnOnce", "FnMut", "Fn", "FromIterator", "DoubleEndedIterator"].iter().map(|t| plain(section(b, &format!("bound.{t}"))).lines().filter(|l| l.starts_with("    fn ")).count()).sum();
    assert_eq!(methods, shown);
    // The search finds a method.
    let idx = &site.iter().find(|(n, _)| n == "builtins.html").unwrap().1;
    assert!(idx.contains("\"PartialOrd.partial_cmp\""), "no search entry");
    // The chapters (T13, D3).
    assert!(b.contains("The guide&#39;s chapters 10 and 11.</p>"), "the bounds' introduction");
    assert!(b.contains("The guide's reference chapter (21)"));
    let guide = crate::repo().join("docs/guide");
    for f in ["10-generics.md", "11-traits.md", "21-reference.md"] {
        assert!(guide.join(f).exists(), "{f}");
    }
}

/// A doc comment's `drop`, `Drop` and `Formatter` link to the prelude's
/// on the built-ins page only where they name them: a program's own items
/// of those names win (milestone W's review, R8).
fn traits_review_d_own_names_win(o: &Path) {
    let own = "//! Mentions `drop` and `Formatter`.\n\n/// My own drop; see `Formatter`.\npub fn drop(x: i64) -> i64 {\n    x\n}\n\n/// My own formatter: `drop` it.\npub struct Formatter {\n    w: i64,\n}\n\nfn main() {\n    print(drop(1), \"\\n\");\n}\n";
    let site = site_of(o, &[("main.kl", own)], false);
    let main = page(&site, "main.html");
    assert!(main.contains("<a href=\"#fn.drop\"><code>drop</code></a>") && main.contains("<a href=\"#struct.Formatter\"><code>Formatter</code></a>"), "{main}");
    assert!(!main.contains("builtins.html#fn.drop") && !main.contains("builtins.html#type.Formatter"), "{main}");
    let plain_prog = "/// Frees with `drop`; see `Drop` and `Formatter`.\npub fn helper() -> i64 {\n    1\n}\n\nfn main() {}\n";
    let site = site_of(o, &[("main.kl", plain_prog)], false);
    let main = page(&site, "main.html");
    for l in ["builtins.html#fn.drop", "builtins.html#bound.Drop", "builtins.html#type.Formatter"] {
        assert!(main.contains(l), "{l}: {main}");
    }
}

/// klc doc's (and the guide's) colouring: `trait` is a keyword before a
/// trait's name, not in a variable's `for trait in xs` or `trait as u8`
/// (milestone W's review, T22).
fn traits_review_d_trait_word(o: &Path) {
    let kw = |src: &str| keyword_count(o, src, "trait");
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
fn gtraits_where_and_type_words(o: &Path) {
    let kw = |src: &str, word: &str| keyword_count(o, src, word);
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
/// doesn't. (The table from the page's `bound.From` entry; the checker's rule from `klc build
/// --emit-ll` of a program with a `TO.from(x)` for every pair, its errors' lines the pairs it
/// refuses.)
fn gtraits_conversions_table(o: &Path) {
    let site = site_of(o, &[("main.kl", "fn main() {}\n")], false);
    let entry = plain(section(page(&site, "builtins.html"), "bound.From"));
    let names = ["u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64", "f64", "bool"];
    let mut table: Vec<(String, Vec<String>)> = Vec::new();
    for line in entry.lines().filter(|l| l.starts_with("| ")) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if !names.contains(&cells[0]) {
            continue;
        }
        let into: Vec<String> = cells[1].split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        table.push((cells[0].to_string(), into));
    }
    assert_eq!(table.len(), names.len(), "a row for each number type and bool: {entry}");
    let d = fresh(o, "conversions");
    let mut src = String::new();
    let mut pairs = Vec::new();
    for from in names {
        for to in names.iter().filter(|t| **t != from) {
            pairs.push((from, *to));
            src.push_str(&format!("fn c{}(x: {from}) -> {to} {{ {to}.from(x) }}\n", pairs.len()));
        }
    }
    src.push_str("fn main() {}\n");
    std::fs::write(d.join("conv.kl"), &src).unwrap();
    let r = klc(&["build", "--emit-ll", "-o", "conv.ll", "conv.kl"], Some(&d), &[]);
    let err = text(&r.stderr);
    let refused: std::collections::HashSet<usize> = err.lines().filter_map(|l| l.strip_prefix("conv.kl:")).filter(|l| l.contains(": error: ")).filter_map(|l| l.split(':').next()?.parse().ok()).collect();
    assert!(!err.contains("internal error") && !err.contains("panicked"), "{err}");
    let mut bad = Vec::new();
    for (k, (from, to)) in pairs.iter().enumerate() {
        let listed = table.iter().find(|(f, _)| f == from).unwrap().1.iter().any(|t| t == to);
        if refused.contains(&(k + 1)) == listed {
            bad.push(format!("{from} into {to}: the table says {listed}"));
        }
    }
    assert!(bad.is_empty(), "{}\n--- klc build\n{err}", bad.join("\n"));
}

/// Each struct's and enum's "Automatic": the prelude's traits it has
/// without an `impl` or a derive, as the checker's `satisfies` says
/// (milestone X; plan §25.13): `Copy` only where structural, no `Clone`
/// or `Copy` with a `Drop`, no `Eq` with an f64, none of what an `impl`
/// or a derive gives (listed under "Trait implementations"), a generic
/// type's for type arguments that have them; each linked to the
/// built-ins page.
fn automatic_traits(o: &Path) {
    let prog = "use geo;\n\n/// A point.\npub struct P { x: i64, y: i64 }\n\n/// Owns.\npub struct S { s: String }\n\n/// Floats.\npub struct F { f: f64 }\n\n/// Drops.\npub struct D { s: String }\n\nimpl Drop for D {\n    fn drop(var self) {}\n}\n\n/// Its own equality.\npub struct E { x: i64 }\n\nimpl PartialEq for E {\n    fn eq(self, o: *const E) -> bool { true }\n}\n\n/// Generic.\npub struct W<T> { t: T }\n\n/// Ordered.\n#[derive(PartialOrd, Ord)]\npub enum L { Low, High }\n\n/// Tagged.\npub enum Tg { A(i64), B(String) }\n\nfn main() {}\n";
    let geo = "/// A module's.\npub struct Q { x: i64 }\n";
    let site = site_of(o, &[("main.kl", prog), ("geo.kl", geo)], false);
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
fn automatic_traits_refused_type(o: &Path) {
    let prog = "/// Grows.\npub enum Ex<T> { Nil, More(T, box Ex<Option<T>>) }\n\n/// Grows too.\npub struct W<T> { a: [dyn]W<[2]T> }\n\n/// Fine.\npub struct P<T> { t: T }\n\nfn main() {}\n";
    let site = site_of(o, &[("main.kl", prog)], false);
    let main = page(&site, "main.html");
    assert!(!plain(section(main, "enum.Ex")).contains("Automatic"), "{}", plain(section(main, "enum.Ex")));
    assert!(!plain(section(main, "struct.W")).contains("Automatic"), "{}", plain(section(main, "struct.W")));
    assert!(plain(section(main, "struct.P")).contains("Automatic"));
}

/// A generic trait's page (milestone I, plan §28.10): its parameters with
/// their defaults, its associated types and constants, its `impl`s with
/// their arguments; klc's `fixed` library has a page.
fn gtraits_pages(o: &Path) {
    let src = "/// Combining.\npub trait Combine<Rhs = Self> {\n    /// The result.\n    type Output;\n    /// How many.\n    let N: i64 = 2;\n    fn combine(self: Self, r: Rhs) -> Self.Output;\n}\n\n/// A value.\npub struct Fx { bits: i32 }\n\nimpl Combine<i32> for Fx {\n    type Output = Fx;\n    fn combine(self: Self, r: i32) -> Fx {\n        Fx { bits: self.bits * r }\n    }\n}\n\nfn main() {}\n";
    let site = site_of(o, &[("main.kl", src)], false);
    let main = page(&site, "main.html");
    let t = plain(section(main, "trait.Combine"));
    assert!(t.contains("pub trait Combine<Rhs = Self>"), "{t}");
    assert!(t.contains("type Output;") && t.contains("let N: i64 = 2;") && t.contains("The result."), "{t}");
    assert!(t.contains("impl Combine<i32> for Fx"), "{t}");
    let site = site_of(o, &[("main.kl", "use fixed;\nfn main() {\n    print(fixed.Fixed.ONE);\n}\n")], false);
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
    let site = site_of(o, &[("main.kl", prog)], false);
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
    let site = site_of(o, &[("main.kl", "fn main() {}\n")], false);
    assert!(!site.iter().any(|(n, _)| n == "ops.html" || n == "num.html"), "a page for an unused library");
    // An inherent `impl`'s `where` above its method, a trait method's
    // `where` laid out (the verification's MINOR 3, NIT 16).
    let prog = "/// Tr.\npub trait Tr<T> {\n    /// m\n    fn m<U>(self, u: U) -> T where U: Copy + Display;\n}\n/// S.\npub struct S<T> { v: T }\nimpl<T> S<T> where T: Copy {\n    /// get\n    pub fn get(self) -> T { self.v }\n}\nfn main() {}\n";
    let site = site_of(o, &[("main.kl", prog)], false);
    let main = page(&site, "main.html");
    let g = plain(section(main, "method.S.get"));
    assert!(g.contains("impl<T> S<T>\nwhere\n    T: Copy,\npub fn get(self) -> T"), "{g}");
    let t = plain(section(main, "trait.Tr"));
    assert!(t.contains("fn m<U>(self, u: U) -> T\nwhere\n    U: Copy + Display;"), "{t}");
}

/// Milestone J (plan §30.9): a function's `Fn` bounds as written (Rust's
/// sugar), its call-only and result-only parameters marked, a parameter
/// it keeps not; the prelude's `Fn` traits on the built-ins page.
fn closures_parameters_and_traits(o: &Path) {
    let prog = "/// Calls `f` for each index.\npub fn each<F: FnMut(i64)>(n: i64, f: F) {\n    var f = f;\n    for i in 0..n {\n        f(i);\n    }\n}\n\npub struct Holder<F> {\n    f: F,\n}\n\n/// Keeps its closure.\npub fn keep<F: Fn(i64) -> i64>(f: F) -> Holder<F> {\n    Holder { f: f }\n}\n\n/// Logs around `f`.\npub fn logged<R, F: FnOnce() -> R>(f: F) -> R {\n    f()\n}\n\nfn main() {\n    each(2, |i| print(i));\n}\n";
    let site = site_of(o, &[("main.kl", prog)], false);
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
    let site = site_of(o, &[("main.kl", tr)], false);
    let v = plain(section(page(&site, "main.html"), "trait.Visit"));
    assert!(v.contains("F: only called; it may be a closure that holds views"), "{v}");
}

/// Milestone J-b's library in klc doc (plan §30.9): `Iterator`'s methods
/// that take a function on the prelude's page (whatever the program
/// names: klc doc loads the whole library), lib/iter.kl's adapters on
/// its page, and the built-ins page's `Option`, `Result`, sorting and
/// `fetch_update` entries.
fn closures_library_pages(o: &Path) {
    let site = site_of(o, &[("main.kl", "fn main() {}\n")], false);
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
fn lifetimes_as_written(o: &Path) {
    let prog = "/// A lexer.\npub struct Lexer<'a> { src: str, pos: i64 }\n\nimpl<'a> Lexer<'a> {\n    /// New.\n    pub fn new(src: str<'a>) -> Lexer<'a> { Lexer { src: src, pos: 0 } }\n}\n\nimpl Lexer {\n    /// Rest.\n    pub fn rest(self) -> str<'a> { self.src[self.pos..] }\n}\n\n/// Longest.\npub fn longest<'a, 'b: 'a, T: 'a + Copy>(x: str<'a>, y: str<'b>, p: *'a const i64, q: []'a const T, l: *const Lexer<'_>) -> str<'a> { x }\n\n/// Keeps.\npub fn keep(s: str<'static>, b: box dyn Show + 'static) {}\n\n/// Shows.\npub trait Show {\n    fn show(self) -> i64;\n}\n\nfn main() {}\n";
    let site = site_of(o, &[("main.kl", prog)], false);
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
    let site2 = site_of(o, &[("main.kl", "/// Ordered.\npub fn ord<'b, T: Copy + 'b>(x: *'b const T) -> *'b const T { x }\n\nfn main() {}\n")], false);
    let ord = flat(plain(section(page(&site2, "main.html"), "fn.ord")));
    assert!(ord.contains("pub fn ord<'b, T: Copy + 'b>(x: *'b const T) -> *'b const T"), "{ord}");
    let k = flat(plain(section(m, "fn.keep")));
    assert!(k.contains("pub fn keep(s: str<'static>, b: box dyn Show + 'static)"), "{k}");
}

/// LT2's built-in methods are linked by their call form only (LD412): a
/// bare `iter` is usually a field, as lib/iter.kl's adapters' are.
fn lt2_builtin_links_call_form(o: &Path) {
    let site = site_of(o, &[("main.kl", "/// Uses `iter()` and `bytes()`; its field `iter` is a name.\npub struct S { pub iter: i64 }\nfn main() {}\n")], false);
    let main = page(&site, "main.html");
    let s = section(main, "struct.S");
    assert!(s.contains("href=\"builtins.html#fn.iter\"") && s.contains("href=\"builtins.html#fn.bytes\""), "{s}");
    assert_eq!(s.matches("builtins.html#fn.iter\"").count(), 1, "{s}");
    // The field is on the page, and the one-line struct's comment is given once, not again under it.
    assert!(s.contains("id=\"field.S.iter\"") && plain(s).matches("is a name").count() == 1, "{s}");
}

/// Milestone LT1b-2c (plan §38.30.17): a declaration of two lifetimes
/// shows both, its fields with theirs, and its `impl`'s methods theirs.
fn two_lifetimes_as_written(o: &Path) {
    let prog = "/// Two views.\npub struct Two<'a, 'b> { pub x: str<'a>, pub y: str<'b> }\n\n/// Tokens.\npub enum Tok<'a, 'b> { A(str<'a>), B(str<'b>) }\n\nimpl<'a, 'b> Two<'a, 'b> {\n    /// The y.\n    pub fn gy(self) -> str<'b> { self.y }\n}\n\nfn main() {}\n";
    let site = site_of(o, &[("main.kl", prog)], false);
    let m = page(&site, "main.html");
    let flat = |s: String| s.replace("&#39;", "'").split_whitespace().collect::<Vec<_>>().join(" ");
    let t = flat(plain(section(m, "struct.Two")));
    assert!(t.contains("pub struct Two<'a, 'b> {") && t.contains("pub x: str<'a>") && t.contains("pub y: str<'b>"), "{t}");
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
fn lt3b_iter_types_as_written_and_linked(o: &Path) {
    let prog = "use iter;\n\n/// Counts.\npub fn count_big(it: iter.Iter<i64>) -> i64 {\n    var n = 0;\n    for x in it {\n        if *x > 3 { n += 1; }\n    }\n    n\n}\n\n/// Bytes.\npub fn spaces(s: str) -> iter.Bytes { s.bytes() }\n\nfn main() {}\n";
    let site = site_of(o, &[("main.kl", prog)], false);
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
/// lengths, and no rewritten comment opens a region or a fence. (The files in lib/, which
/// klc embedded: `driver::library("iter")`, `PRELUDE_KL`.)
fn lt3b_library_lines_kept(_: &Path) {
    let iter = std::fs::read_to_string(crate::repo().join("lib/iter.kl")).expect("lib/iter.kl");
    let prelude = std::fs::read_to_string(crate::repo().join("lib/prelude.kl")).expect("lib/prelude.kl");
    assert_eq!(iter.lines().count(), 781);
    assert_eq!(prelude.lines().count(), 660);
    assert!(iter.lines().take(8).all(|l| l.starts_with("//!") && !l.contains("```") && !l.starts_with("//#")));
    assert!(iter.lines().nth(9).is_some_and(|l| l == "//! ```kl"));
}

/// Milestone LT1+, T4: a setter's page says it has a store effect; a
/// plain function's doesn't.
fn store_effect_line(o: &Path) {
    let prog = "pub struct S<'a> {\n    f: str,\n}\n\nimpl S {\n    /// Keeps `t`.\n    pub fn set(var self, t: str<'a>) {\n        self.f = t;\n    }\n\n    pub fn get(self) -> str {\n        self.f\n    }\n}\n\nfn main() {\n    let a = format(\"a\");\n    var s = S { f: a[..] };\n    s.set(a[..]);\n    print(s.get());\n}\n";
    let site = site_of(o, &[("main.kl", prog)], false);
    let m = page(&site, "main.html");
    let set = plain(section(m, "method.S.set"));
    assert!(set.contains("Stores") && set.contains("it stores views into what its writable parameters point to"), "{set}");
    assert!(!set.contains("Closure parameters"), "{set}");
    let get = plain(section(m, "method.S.get"));
    assert!(!get.contains("Stores"), "{get}");
}

/// The tests, a job each: `doc unit: NAME`, NAME the test's in the Rust klc's doc_tests.rs.
pub fn jobs(out_dir: &Path) -> Vec<Job> {
    let tests: &[(&str, fn(&Path))] = &[
        ("html_in_doc_comments_is_text", html_in_doc_comments_is_text),
        ("links_only_to_safe_urls", links_only_to_safe_urls),
        ("code_spans", code_spans),
        ("emphasis_and_escapes", emphasis_and_escapes),
        ("blocks", blocks),
        ("code_blocks_and_their_languages", code_blocks_and_their_languages),
        ("colouring", colouring),
        ("summaries", summaries),
        ("examples_as_programs", examples_as_programs),
        ("examples_with_items", examples_with_items),
        ("info_strings", info_strings),
        ("deep_and_long_input", deep_and_long_input),
        ("no_nested_links", no_nested_links),
        ("constant_values", constant_values),
        ("library_names", library_names),
        ("every_library_item_is_documented", every_library_item_is_documented),
        ("every_library_example_checks", every_library_example_checks),
        ("language_server_builtins_from_the_table", language_server_builtins_from_the_table),
        ("traits_review_d_trait_implementations", traits_review_d_trait_implementations),
        ("traits_review_d_prelude_traits", traits_review_d_prelude_traits),
        ("traits_review_d_own_names_win", traits_review_d_own_names_win),
        ("traits_review_d_trait_word", traits_review_d_trait_word),
        ("gtraits_where_and_type_words", gtraits_where_and_type_words),
        ("gtraits_conversions_table", gtraits_conversions_table),
        ("automatic_traits", automatic_traits),
        ("automatic_traits_refused_type", automatic_traits_refused_type),
        ("gtraits_pages", gtraits_pages),
        ("closures_parameters_and_traits", closures_parameters_and_traits),
        ("closures_library_pages", closures_library_pages),
        ("lifetimes_as_written", lifetimes_as_written),
        ("lt2_builtin_links_call_form", lt2_builtin_links_call_form),
        ("two_lifetimes_as_written", two_lifetimes_as_written),
        ("lt3b_iter_types_as_written_and_linked", lt3b_iter_types_as_written_and_linked),
        ("lt3b_library_lines_kept", lt3b_library_lines_kept),
        ("store_effect_line", store_effect_line),
    ];
    tests
        .iter()
        .map(|&(name, t)| {
            let d = out_dir.to_path_buf();
            (format!("doc unit: {name}"), Box::new(move || caught(|| t(&d))) as Box<dyn Fn() -> Result<(), String> + Send + Sync>)
        })
        .collect()
}
