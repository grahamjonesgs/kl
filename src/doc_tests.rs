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
    assert_eq!(example_program("use os;\n\nlet a = 1;\n", Some("m")), "use m;\nuse os;\n\nfn main() {\nlet a = 1;\n}\n");
    assert_eq!(example_program("use m.{f};\nf();\n", Some("m")), "use m.{f};\nfn main() {\nf();\n}\n");
    assert_eq!(example_program("print(1);\n", None), "fn main() {\nprint(1);\n}\n");
    // `fn mainly` isn't main.
    assert!(example_program("fn mainly() {}\nmainly();\n", None).contains("fn main() {"));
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
    let tests = doc_tests(&set, &|_| true, true);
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
