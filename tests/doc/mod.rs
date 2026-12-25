//! `klc doc` and `klc test --doc` (milestone G): the pages of a sample
//! program (tests/doc/sample) have the items, anchors and links expected;
//! every link of every page resolves; a doc comment's HTML is text; klc doc
//! never crashes on the repository's programs; the examples of the sample
//! and of klc's libraries pass.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::KLC;

fn klc(args: &[&str]) -> Output {
    Command::new(KLC).args(args).output().expect("can't run klc")
}

fn text(o: &[u8]) -> String {
    String::from_utf8_lossy(o).into_owned()
}

fn sample() -> PathBuf {
    crate::repo().join("tests/doc/sample/main.kl")
}

/// The `href`s and `id`s of a page, outside its script.
fn hrefs_ids(html: &str) -> (Vec<String>, Vec<String>) {
    let html = html.split("<script>").next().unwrap_or(html);
    let attr = |name: &str| {
        let mut out = Vec::new();
        let pat = format!(" {name}=\"");
        let mut rest = html;
        while let Some(k) = rest.find(&pat) {
            let r = &rest[k + pat.len()..];
            let e = r.find('"').unwrap_or(r.len());
            out.push(r[..e].replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'"));
            rest = &r[e..];
        }
        out
    };
    (attr("href"), attr("id"))
}

/// Every link of every page in `dir` reaches a file there, and its anchor
/// an `id` of that file. External links must be http(s).
pub fn check_links(dir: &Path) -> Result<usize, String> {
    let mut pages: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "html") {
            let html = std::fs::read_to_string(&p).unwrap();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let (h, ids) = hrefs_ids(&html);
            let mut seen = std::collections::HashSet::new();
            for id in &ids {
                if !seen.insert(id) {
                    return Err(format!("{name}: the id `{id}` appears twice"));
                }
            }
            pages.insert(name, (h, ids));
        }
    }
    let mut problems = Vec::new();
    let mut n = 0;
    for (name, (hrefs, _)) in &pages {
        for h in hrefs {
            n += 1;
            if h.starts_with("https://") || h.starts_with("http://") {
                continue;
            }
            let (file, anchor) = h.split_once('#').unwrap_or((h.as_str(), ""));
            let target = if file.is_empty() { name.as_str() } else { file };
            match pages.get(target) {
                None => problems.push(format!("{name}: `{h}`: no file {target}")),
                Some((_, ids)) if !anchor.is_empty() && !ids.iter().any(|i| i == anchor) => problems.push(format!("{name}: `{h}`: no id `{anchor}` in {target}")),
                _ => {}
            }
        }
    }
    if pages.is_empty() {
        problems.push(format!("no pages in {}", dir.display()));
    }
    if problems.is_empty() { Ok(n) } else { Err(problems.join("\n")) }
}

/// Every `#` link of a fragment reaches an id in it.
fn check_fragment(html: &str) -> Result<(), String> {
    let (hrefs, ids) = hrefs_ids(html);
    let mut problems = Vec::new();
    for h in &hrefs {
        if h.starts_with("https://") {
            continue;
        }
        match h.strip_prefix('#') {
            Some(a) if ids.iter().any(|i| i == a) => {}
            _ => problems.push(format!("`{h}` doesn't resolve in the fragment")),
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

fn expect(problems: &mut Vec<String>, what: &str, page: &str, needle: &str) {
    if !page.contains(needle) {
        problems.push(format!("{what}: no `{needle}`"));
    }
}

fn refuse(problems: &mut Vec<String>, what: &str, page: &str, needle: &str) {
    if page.contains(needle) {
        problems.push(format!("{what}: `{needle}` shouldn't be there"));
    }
}

/// The sample program's pages: structure, anchors, links, escaping.
pub fn sample_pages(out_dir: &Path) -> Result<(), String> {
    let dir = out_dir.join("doc-sample");
    let _ = std::fs::remove_dir_all(&dir);
    let s = sample();
    let o = klc(&["doc", s.to_str().unwrap(), "-o", dir.to_str().unwrap()]);
    if !o.status.success() {
        return Err(format!("klc doc failed:\n{}{}", text(&o.stdout), text(&o.stderr)));
    }
    let mut p = Vec::new();
    let out = text(&o.stdout);
    expect(&mut p, "stdout", &out, "(3 modules, ");
    for f in ["index.html", "main.html", "shapes.html", "text.html", "builtins.html", "main.kl.html", "shapes.kl.html", "text.kl.html"] {
        if !dir.join(f).exists() {
            p.push(format!("no {f}"));
        }
    }
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
    let (index, main, shapes, text_page, src) = (read("index.html"), read("main.html"), read("shapes.html"), read("text.html"), read("shapes.kl.html"));
    // The index lists the program first, its module, then the library.
    let (a, b, c) = (index.find("href=\"main.html\""), index.find("href=\"shapes.html\""), index.find("href=\"text.html\""));
    if !(a.is_some() && a < b && b < c) {
        p.push("index: the pages aren't listed program, module, library".into());
    }
    expect(&mut p, "index", &index, "Shapes and points, a module of the sample program.");
    // Self-contained: no fetches.
    for (n, page) in [("index", &index), ("shapes", &shapes), ("source", &src)] {
        for bad in ["<link", "src=\"http", "url(http", "@import", "fonts.googleapis"] {
            refuse(&mut p, n, page, bad);
        }
        expect(&mut p, n, page, "data:image/png;base64,");
        expect(&mut p, n, page, "id=\"kldoc-search\"");
        expect(&mut p, n, page, "prefers-color-scheme: dark");
    }
    // The module's items, members and methods, with anchors.
    for id in [
        "const.PI_ISH",
        "var.made",
        "struct.Point",
        "field.Point.x",
        "method.Point.new",
        "method.Point.sum",
        "method.Point.shift",
        "enum.Shape",
        "variant.Shape.Circle",
        "enum.Color",
        "variant.Color.Red",
        "fn.area",
        "fn.pick",
        "fn.origin",
        "device.Gadget",
        "reg.Gadget.ctl",
        "section.functions",
        "section.devices",
    ] {
        expect(&mut p, "shapes", &shapes, &format!("id=\"{id}\""));
    }
    // Not pub: left out, and counted.
    refuse(&mut p, "shapes", &shapes, "secret");
    refuse(&mut p, "shapes", &shapes, "private_helper");
    expect(&mut p, "shapes", &shapes, "2 items that aren't <code>pub</code> left out");
    refuse(&mut p, "main", &main, "id=\"fn.helper\"");
    expect(&mut p, "main", &main, "id=\"fn.total\"");
    // Signatures: coloured, the types linked across pages and to the
    // built-ins, a long one a parameter to a line, generics nested.
    expect(&mut p, "main", &main, "<a href=\"shapes.html#enum.Shape\"><span class=\"tok-dev\">shapes.Shape</span></a>");
    expect(&mut p, "shapes", &shapes, "<span class=\"tok-fn\">pick</span>(\n    first: ");
    expect(&mut p, "shapes", &shapes, "<a href=\"builtins.html#type.Option\"><span class=\"tok-type\">Option</span></a>&lt;<a href=\"builtins.html#type.Option\"><span class=\"tok-type\">Option</span></a>&lt;");
    expect(&mut p, "shapes", &shapes, "<a href=\"text.html#enum.ParseError\"><span class=\"tok-dev\">text.ParseError</span></a>");
    expect(&mut p, "shapes", &shapes, "<span class=\"tok-kw\">var</span> <span class=\"tok-kw\">self</span>");
    // A tuple in a signature (milestone Q), its types linked.
    expect(&mut p, "shapes", &shapes, "-&gt; (<a href=\"#struct.Point\"><span class=\"tok-dev\">Point</span></a>, <a href=\"builtins.html#type.int\"><span class=\"tok-type\">i64</span></a>)");
    // A range in a signature (milestone Q2), linked to the built-ins.
    expect(&mut p, "shapes", &shapes, "-&gt; <a href=\"builtins.html#type.Range\"><span class=\"tok-type\">Range</span></a>&lt;<a href=\"builtins.html#type.int\"><span class=\"tok-type\">i64</span></a>&gt;");
    expect(&mut p, "shapes", &shapes, "<a href=\"#struct.Point\"><span class=\"tok-kw\">Self</span></a>");
    expect(&mut p, "shapes", &shapes, "<span class=\"badge\">associated function</span>");
    // The source links and the source page's lines.
    expect(&mut p, "shapes", &shapes, "href=\"shapes.kl.html#L");
    expect(&mut p, "source", &src, "id=\"L1\"");
    // The doc comments: Markdown, a code span naming an item linked.
    expect(&mut p, "shapes", &shapes, "<li>a bullet list item with <code>code</code></li>");
    expect(&mut p, "shapes", &shapes, "<ol>\n<li>an ordered item</li>\n<li>and a second</li>\n</ol>");
    expect(&mut p, "shapes", &shapes, "<em>emphasis</em> and <strong>strong</strong>");
    expect(&mut p, "shapes", &shapes, "<a href=\"https://example.com/kl\">Kl</a>");
    expect(&mut p, "shapes", &shapes, "<a href=\"#const.PI_ISH\"><code>PI_ISH</code></a>");
    // Escaping: HTML in a doc comment is text; a javascript: link isn't one.
    refuse(&mut p, "shapes", &shapes, "<script>alert");
    expect(&mut p, "shapes", &shapes, "&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;");
    expect(&mut p, "shapes", &shapes, "<code>a &lt; b &amp;&amp; c &gt; d</code>");
    expect(&mut p, "shapes", &shapes, "<code>a`b</code> and <code>`x`</code>. An unclosed `backtick stays.");
    refuse(&mut p, "shapes", &shapes, "href=\"javascript");
    // Code blocks: Kl coloured, text plain.
    expect(&mut p, "shapes", &shapes, "<pre class=\"code kl\"><code><span class=\"tok-kw\">let</span> s = <span class=\"tok-str\">&quot;&lt;b&gt;&amp;amp;&lt;/b&gt;&quot;</span>;");
    expect(&mut p, "shapes", &shapes, "<pre class=\"code plain\"><code>&lt;not kl&gt;</code></pre>");
    // The device's table.
    expect(&mut p, "shapes", &shapes, "<code>Gadget.ctl</code><div class=\"regdoc\"><p>The control register.</p>");
    expect(&mut p, "shapes", &shapes, "<td><code>0xF009_0008</code></td><td><code>R u32</code></td>");
    expect(&mut p, "shapes", &shapes, "<code>mode</code> bits&nbsp;3..1");
    expect(&mut p, "shapes", &shapes, "<td>CTL</td>");
    // A register's note is from its line's first `//` (a URL in it kept).
    expect(&mut p, "shapes", &shapes, "<td>DATA, see https://example.com/a</td>");
    // A constant: a long string cut with its quote kept, a comment in the
    // value not joined into it.
    expect(&mut p, "shapes", &shapes, "for the doc pages to ...&quot;</span>;</code>");
    expect(&mut p, "shapes", &shapes, "<span class=\"tok-num\">1</span> ...;");
    refuse(&mut p, "shapes", &shapes, "// one");
    // `</script>` in a doc comment (in the search index's summaries too)
    // ends no script: the page has its one script.
    for (n, page) in [("shapes", &shapes), ("index", &index)] {
        if page.matches("<script").count() != 1 || page.matches("</script").count() != 1 {
            p.push(format!("{n}: a doc comment's <script> became markup ({} <script, {} </script)", page.matches("<script").count(), page.matches("</script").count()));
        }
    }
    // The source page is escaped: `COUNT < 4 && COUNT > 0`.
    let main_src = read("main.kl.html");
    expect(&mut p, "main source", &main_src, "</span> &lt; <span class=\"tok-num\">4</span> &amp;&amp; <span class=\"tok-dev\">COUNT</span> &gt; <span class=\"tok-num\">0</span>");
    // The library's page is documented too.
    expect(&mut p, "text", &text_page, "id=\"fn.trim\"");
    if let Err(e) = check_links(&dir) {
        p.push(e);
    }

    // --private: the rest, marked.
    let pdir = out_dir.join("doc-sample-private");
    let _ = std::fs::remove_dir_all(&pdir);
    let o = klc(&["doc", "--private", s.to_str().unwrap(), "-o", pdir.to_str().unwrap()]);
    let shapes = std::fs::read_to_string(pdir.join("shapes.html")).unwrap_or_default();
    let main = std::fs::read_to_string(pdir.join("main.html")).unwrap_or_default();
    if !o.status.success() {
        p.push(format!("--private failed: {}", text(&o.stderr)));
    }
    expect(&mut p, "--private shapes", &shapes, "id=\"method.Point.secret\"");
    expect(&mut p, "--private shapes", &shapes, "id=\"fn.private_helper\"");
    expect(&mut p, "--private shapes", &shapes, "<span class=\"badge private\">private</span>");
    expect(&mut p, "--private main", &main, "id=\"fn.helper\"");
    expect(&mut p, "--private main", &main, "id=\"fn.main\"");
    refuse(&mut p, "--private shapes", &shapes, "left out");
    if let Err(e) = check_links(&pdir) {
        p.push(format!("--private: {e}"));
    }

    // The fragment: links within it, source links to the URL.
    let o = klc(&["doc", s.to_str().unwrap(), "--fragment", "-", "--source-url", "https://example.com/kl/"]);
    let frag = text(&o.stdout);
    if !o.status.success() {
        p.push(format!("--fragment failed: {}", text(&o.stderr)));
    }
    expect(&mut p, "fragment", &frag, "<div class=\"kldoc\">");
    expect(&mut p, "fragment", &frag, "id=\"kldoc-shapes-struct.Point\"");
    expect(&mut p, "fragment", &frag, "href=\"#kldoc-shapes-enum.Shape\"");
    // Source links relative to the program's directory (it was given by an
    // absolute path), never with that path in them.
    expect(&mut p, "fragment", &frag, "href=\"https://example.com/kl/shapes.kl#L");
    expect(&mut p, "fragment", &frag, "href=\"https://example.com/kl/main.kl#L");
    expect(&mut p, "fragment", &frag, "href=\"https://example.com/kl/lib/text.kl#L");
    refuse(&mut p, "fragment", &frag, "https://example.com/kl//");
    // Run from elsewhere, `../` in the path: no source link outside.
    let o = Command::new(KLC).args(["doc", "../doc/sample/main.kl", "--fragment", "-", "--source-url", "https://example.com/kl/"]).current_dir(s.parent().unwrap().parent().unwrap()).output().unwrap();
    let rel = text(&o.stdout);
    expect(&mut p, "fragment from ../", &rel, "href=\"https://example.com/kl/shapes.kl#L");
    refuse(&mut p, "fragment from ../", &rel, "example.com/kl/..");
    refuse(&mut p, "fragment", &frag, "<html");
    refuse(&mut p, "fragment", &frag, "<script");
    // A trait object's form names the associated types of its supertraits
    // too (milestone YN, the verification's NIT 1).
    expect(&mut p, "shapes", &shapes, "<code>dyn Src&lt;Item = ..&gt;</code>");
    // A view struct (milestone V-b): its mark and its badge.
    expect(&mut p, "shapes", &shapes, "<span class=\"tok-dev\">Words</span>&lt;<span class=\"tok-kw\">&#39;a</span>&gt; {");
    expect(&mut p, "shapes", &shapes, "<span class=\"badge\">view struct</span>");
    if let Err(e) = check_fragment(&frag) {
        p.push(format!("fragment: {e}"));
    }

    // Errors: usage, a missing file, a syntax error, a missing module.
    for (args, code, msg) in [
        (vec!["doc"], 2, "no input file"),
        (vec!["doc", "--lib", "x.kl"], 2, "give no file"),
        (vec!["doc", "x.kl", "--bogus"], 2, "unknown option `--bogus`"),
        (vec!["doc", "x.kl", "--source-url", "u"], 2, "--source-url goes with --fragment"),
        (vec!["doc", "/nonexistent/x.kl"], 1, "can't read"),
    ] {
        let o = klc(&args);
        if o.status.code() != Some(code) || !text(&o.stderr).contains(msg) {
            p.push(format!("klc {}: wanted status {code} and `{msg}`, got {:?}:\n{}", args.join(" "), o.status.code(), text(&o.stderr)));
        }
    }
    let bad = out_dir.join("doc-bad");
    let _ = std::fs::remove_dir_all(&bad);
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("syntax.kl"), "fn main() {\n    let x = ;\n}\n").unwrap();
    std::fs::write(bad.join("missing.kl"), "use nowhere;\nfn main() {}\n").unwrap();
    for (f, msg) in [("syntax.kl", "syntax.kl:2:"), ("missing.kl", "no module `nowhere`")] {
        let o = klc(&["doc", bad.join(f).to_str().unwrap(), "-o", bad.join("out").to_str().unwrap()]);
        if o.status.code() != Some(1) || !text(&o.stderr).contains(msg) {
            p.push(format!("klc doc {f}: wanted status 1 and `{msg}`, got {:?}:\n{}", o.status.code(), text(&o.stderr)));
        }
    }
    if p.is_empty() { Ok(()) } else { Err(p.join("\n")) }
}

/// A program with folders (MF2): a page per module by its dotted name, its source's page never
/// taking another module's, the index and the sidebar by folder, and code spans linked by the word
/// the file has for a module or by its whole name.
pub fn folders(out_dir: &Path) -> Result<(), String> {
    let mut p = Vec::new();
    let dir = out_dir.join("doc-folders");
    let _ = std::fs::remove_dir_all(&dir);
    for (f, t) in [
        ("main.kl", "//! `shapes.Rect`, `geo.shapes.Rect`, `shapes.Rect.area`, `kk.two`.\nuse geo.shapes;\nuse geo.shapes.kl as kk;\nuse near;\n\nfn main() {\n    print(shapes.Rect { w: kk.two() }.area(), near.N, \"\\n\");\n}\n"),
        ("near.kl", "/// Not `shapes.Rect`: no `use` here.\npub let N: i64 = 1;\n"),
        ("geo/shapes.kl", "//! `shapes.Rect`, `inner.one`, `geo.inner.one`.\nuse inner;\n\n/// A type.\npub struct Rect {\n    pub w: i64,\n}\n\nimpl Rect {\n    pub fn area(self) -> i64 {\n        self.w + inner.one()\n    }\n}\n"),
        ("geo/inner.kl", "pub fn one() -> i64 {\n    1\n}\n"),
        ("geo/shapes/kl.kl", "pub fn two() -> i64 {\n    2\n}\n"),
    ] {
        let to = dir.join(f);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, t).unwrap();
    }
    let out = dir.join("out");
    let o = klc(&["doc", dir.join("main.kl").to_str().unwrap(), "-o", out.to_str().unwrap()]);
    if !o.status.success() {
        return Err(format!("klc doc failed: {}", text(&o.stderr)));
    }
    let read = |f: &str| std::fs::read_to_string(out.join(f)).unwrap_or_default().split("<script>").next().unwrap_or("").to_string();
    let index = read("index.html");
    for want in ["<h2 class=\"folder\"><code>geo/</code></h2>", "<h2 class=\"folder\"><code>geo/shapes/</code></h2>", "<li class=\"navgroup\"><a>geo/</a></li>", "href=\"geo.shapes.html\"><code>geo.shapes</code>"] {
        expect(&mut p, "index", &index, want);
    }
    if index.find("href=\"near.html\"") > index.find("<h2 class=\"folder\">") {
        p.push("near.kl is under a folder".to_string());
    }
    let main = read("main.html");
    for want in [
        "<a href=\"geo.shapes.html#struct.Rect\"><code>shapes.Rect</code></a>",
        "<a href=\"geo.shapes.html#struct.Rect\"><code>geo.shapes.Rect</code></a>",
        "<a href=\"geo.shapes.html#method.Rect.area\"><code>shapes.Rect.area</code></a>",
        "<a href=\"geo.shapes.kl-module.html#fn.two\"><code>kk.two</code></a>",
    ] {
        expect(&mut p, "main", &main, want);
    }
    let shapes = read("geo.shapes.html");
    for want in ["<a href=\"#struct.Rect\"><code>shapes.Rect</code></a>", "<a href=\"geo.inner.html#fn.one\"><code>inner.one</code></a>", "<a href=\"geo.inner.html#fn.one\"><code>geo.inner.one</code></a>"] {
        expect(&mut p, "geo.shapes", &shapes, want);
    }
    refuse(&mut p, "near", &read("near.html"), "geo.shapes.html#struct.Rect");
    expect(&mut p, "the source of geo/shapes.kl", &read("geo.shapes.kl.html"), "id=\"L10\"");
    if let Err(e) = check_links(&out) {
        p.push(e);
    }
    if p.is_empty() { Ok(()) } else { Err(p.join("\n")) }
}

/// A program's items don't capture the code spans of its modules' or
/// klc's libraries' docs (the review's M1: fmt's 14 `width`s linked to a
/// program's `pub let width`); modules named `index` and `builtins` don't
/// replace those pages (M13).
pub fn names(out_dir: &Path) -> Result<(), String> {
    let mut p = Vec::new();
    let dir = out_dir.join("doc-names");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.kl"), "use fmt;\nuse index;\nuse builtins;\n\n/// The screen width.\npub let width: i64 = 80;\n\n/// Where it starts.\npub fn start() -> i64 {\n    0\n}\n\nfn main() {\n    print(index.f(), builtins.g(), width, start(), \"\\n\");\n}\n").unwrap();
    std::fs::write(dir.join("index.kl"), "//! A module named index.\n\n/// F; see `width` and `start`.\npub fn f() -> i64 {\n    1\n}\n\n/// A header, packed (milestone H).\n#[repr(C, packed)]\npub struct Hdr {\n    kind: u8,\n    len: u32,\n}\n\n/// A DMA buffer.\n#[unsafe(link_section = \".kl_dma\")]\n#[align(64)]\npub var BUF: [8]u8 = [0; 8];\n\n/// C's printf (milestone Q2).\npub extern fn printf(fmt: *const u8, ...) -> i32;\n\n/// A counter C keeps (milestone Q2).\npub extern var counter: i32;\n\n/// A C union (milestone Q2).\npub union Word {\n    /// As a number.\n    pub n: u32,\n    pub bytes: [4]u8,\n}\n\n/// C bitfields (milestone Q2).\npub struct Mode {\n    /// On or off.\n    pub on: bool bits 1,\n    _: u8 bits 0,\n    pub speed: u8 bits 3,\n}\n").unwrap();
    std::fs::write(dir.join("builtins.kl"), "//! A module named builtins.\n\n/// G.\npub fn g() -> i64 {\n    2\n}\n").unwrap();
    let out = dir.join("out");
    let o = klc(&["doc", dir.join("main.kl").to_str().unwrap(), "-o", out.to_str().unwrap()]);
    if !o.status.success() {
        return Err(format!("klc doc failed: {}", text(&o.stderr)));
    }
    let read = |f: &str| std::fs::read_to_string(out.join(f)).unwrap_or_default();
    let body = |f: &str| read(f).split("<script>").next().unwrap_or("").to_string();
    for page in ["fmt.html", "index-module.html", "builtins-module.html"] {
        refuse(&mut p, page, &body(page), "main.html#");
    }
    // The program's own docs still link its items.
    expect(&mut p, "main", &body("main.html"), "id=\"const.width\"");
    expect(&mut p, "index.html", &read("index.html"), "<p class=\"eyebrow\">klc doc</p>");
    expect(&mut p, "index.html", &read("index.html"), "href=\"index-module.html\"");
    expect(&mut p, "builtins.html", &read("builtins.html"), "id=\"fn.print\"");
    expect(&mut p, "index-module.html", &read("index-module.html"), "id=\"fn.f\"");
    // An attribute shows in the signature, and the comment above it is the
    // struct's (milestone H).
    expect(&mut p, "index-module.html", &read("index-module.html"), "#[repr(C, packed)]");
    expect(&mut p, "index-module.html", &read("index-module.html"), "A header, packed");
    // A variable's too (the review's T1).
    expect(&mut p, "index-module.html", &read("index-module.html"), "#[align(64)]");
    expect(&mut p, "index-module.html", &read("index-module.html"), "#[unsafe(link_section = &quot;.kl_dma&quot;)]");
    expect(&mut p, "builtins-module.html", &read("builtins-module.html"), "id=\"fn.g\"");
    // A variadic C function's `...` (milestone Q2).
    expect(&mut p, "index-module.html", &read("index-module.html"), "<span class=\"tok-type\">u8</span></a>, ...) -&gt; ");
    // A C global (milestone Q2): `extern var`, its type, no value.
    expect(&mut p, "index-module.html", &read("index-module.html"), "id=\"var.counter\"");
    expect(&mut p, "index-module.html", &read("index-module.html"), "<span class=\"tok-kw\">extern</span> <span class=\"tok-kw\">var</span>");
    expect(&mut p, "index-module.html", &read("index-module.html"), "C global");
    // A union and bitfields (milestone Q2): the word `union`, its own
    // group, fields with their widths.
    expect(&mut p, "index-module.html", &read("index-module.html"), "id=\"struct.Word\"");
    expect(&mut p, "index-module.html", &read("index-module.html"), "<span class=\"tok-kw\">union</span>");
    expect(&mut p, "index-module.html", &read("index-module.html"), "id=\"section.unions\"");
    expect(&mut p, "index-module.html", &read("index-module.html"), "id=\"field.Word.n\"");
    expect(&mut p, "index-module.html", &read("index-module.html"), "<span class=\"tok-kw\">bits</span> 3");
    expect(&mut p, "index-module.html", &read("index-module.html"), "id=\"field.Mode.speed\"");
    if let Err(e) = check_links(&out) {
        p.push(e);
    }
    if p.is_empty() { Ok(()) } else { Err(p.join("\n")) }
}

/// `klc doc --lib`: the libraries' pages, the board's register map, and
/// the guide's fragment; every link resolves.
pub fn library_pages(out_dir: &Path) -> Result<(), String> {
    let dir = out_dir.join("doc-lib");
    let _ = std::fs::remove_dir_all(&dir);
    let o = klc(&["doc", "--lib", "-o", dir.to_str().unwrap()]);
    if !o.status.success() {
        return Err(format!("klc doc --lib failed:\n{}", text(&o.stderr)));
    }
    let mut p = Vec::new();
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
    let index = read("index.html");
    for m in ["atomic", "board", "c", "cpu", "display", "fmt", "os", "random", "text", "uart"] {
        expect(&mut p, "index", &index, &format!("href=\"{m}.html\""));
        let page = read(&format!("{m}.html"));
        expect(&mut p, m, &page, &format!("<code>use {m};</code>"));
        // Every library has an introduction.
        expect(&mut p, m, &page, "<div class=\"doc intro\">");
    }
    let board = read("board.html");
    for d in ["Rgb", "Seg7", "Board", "Uart", "Timer", "Cache", "Trng"] {
        expect(&mut p, "board", &board, &format!("id=\"device.{d}\""));
    }
    expect(&mut p, "board", &board, "<tr id=\"reg.Seg7.raw\">");
    expect(&mut p, "board", &board, "<td><code>0xF003_0020</code></td><td><code>RW u64</code></td>");
    expect(&mut p, "board", &board, "<td>SEG_RAW</td>");
    expect(&mut p, "board", &board, "<code>interrupt Timer.tick</code>");
    expect(&mut p, "board", &board, "<code>Blit.status = 2</code>");
    expect(&mut p, "board", &board, "<th>In the map</th>");
    // The built-ins without a name are searchable by their syntax.
    expect(&mut p, "index", &index, "[\"xs[i]\",\"operation\"");
    expect(&mut p, "board", &board, "MMIO_MAP.md&#39;s section &quot;7-Segment Display&quot;");
    // Milestone H: lib/cpu.kl's intrinsics, documented above their
    // `#[intrinsic]`, and the system registers.
    let cpu = read("cpu.html");
    expect(&mut p, "cpu", &cpu, "id=\"fn.mfsr\"");
    expect(&mut p, "cpu", &cpu, "intrinsic");
    expect(&mut p, "cpu", &cpu, "The core-cycle counter");
    expect(&mut p, "cpu", &cpu, "id=\"enum.Sr\"");
    // Milestone Q2: the TLB's instructions and SYSCALL; lib/atomic.kl's
    // Ordering and fences.
    expect(&mut p, "cpu", &cpu, "id=\"fn.tlbwi\"");
    expect(&mut p, "cpu", &cpu, "id=\"fn.syscall\"");
    let atomic = read("atomic.html");
    expect(&mut p, "atomic", &atomic, "id=\"enum.Ordering\"");
    expect(&mut p, "atomic", &atomic, "id=\"fn.fence\"");
    expect(&mut p, "atomic", &atomic, "id=\"fn.compiler_fence\"");
    // lib/iter.kl's one-line structs (milestone I-b): the struct's comment
    // once, and their private fields not at all (doc unit's
    // lt2_builtin_links_call_form has a one-line struct with a `pub` field).
    let iter = read("iter.html");
    expect(&mut p, "iter", &iter, "id=\"struct.Enumerate\"");
    refuse(&mut p, "iter", &iter, "id=\"field.Enumerate.iter\"");
    let n = iter.matches("<p>The items of <code>iter</code> with their numbers from 0").count();
    if n != 1 {
        p.push(format!("iter: Enumerate's comment {n} times"));
    }
    let builtins = read("builtins.html");
    for id in ["fn.print", "fn.format", "fn.assert_eq", "fn.alloc", "fn.free", "fn.append", "type.Option", "method.Option.unwrap", "method.Result.unwrap_err", "op.slice", "type.String", "type.dyn", "fn.size_of", "fn.offset_of", "fn.atomics"] {
        expect(&mut p, "builtins", &builtins, &format!("id=\"{id}\""));
    }
    match check_links(&dir) {
        Ok(n) if n < 500 => p.push(format!("only {n} links")),
        Ok(_) => {}
        Err(e) => p.push(e),
    }
    let o = klc(&["doc", "--lib", "--fragment", "-", "--source-url", "https://github.com/grahamjonesgs/kl/blob/main/"]);
    let frag = text(&o.stdout);
    expect(&mut p, "fragment", &frag, "href=\"https://github.com/grahamjonesgs/kl/blob/main/lib/text.kl#L");
    expect(&mut p, "fragment", &frag, "<code>dyn IndexMut&lt;Idx, Output = ..&gt;</code>");
    if let Err(e) = check_fragment(&frag) {
        p.push(format!("the --lib fragment: {e}"));
    }
    if p.is_empty() { Ok(()) } else { Err(p.join("\n")) }
}

/// klc doc on every program of the repository: no crash; a program that
/// compiles is documented, with every link resolving.
pub fn every_program(out_dir: &Path, files: &[PathBuf]) -> Result<(), String> {
    let dir = out_dir.join("doc-every");
    let mut p = Vec::new();
    for f in files {
        let _ = std::fs::remove_dir_all(&dir);
        let o = klc(&["doc", "--private", f.to_str().unwrap(), "-o", dir.to_str().unwrap()]);
        let err = text(&o.stderr);
        // A program that mustn't compile (tests/fail, a guide's `kl fail`
        // fence) may be refused, with its errors.
        let fail_test = f.components().any(|c| c.as_os_str() == "fail") || std::fs::read_to_string(f).is_ok_and(|t| t.contains("// error:"));
        match o.status.code() {
            Some(0) => {
                if let Err(e) = check_links(&dir) {
                    p.push(format!("{}: {e}", f.display()));
                }
            }
            Some(1) if fail_test && !err.contains("panicked") => {}
            c => p.push(format!("{}: klc doc ended with {c:?}:\n{err}", f.display())),
        }
    }
    if p.is_empty() { Ok(()) } else { Err(p.join("\n")) }
}

/// `klc test --doc`: the sample's examples pass, one failing and one that
/// doesn't compile are reported, and the libraries' examples pass.
pub fn doc_tests(out_dir: &Path) -> Result<(), String> {
    let mut p = Vec::new();
    let s = sample();
    let o = klc(&["test", "--doc", s.to_str().unwrap()]);
    let out = text(&o.stdout);
    if !o.status.success() {
        p.push(format!("klc test --doc of the sample failed:\n{out}{}", text(&o.stderr)));
    }
    for l in ["ok    total (", "main.kl:14)\n", "ok    shapes.origin (", "shapes.kl:74)\n", "shapes.kl:81) (built, not run)\n", "3 passed, 0 failed\n"] {
        expect(&mut p, "sample", &out, l);
    }
    // --filter picks examples by name.
    let o = klc(&["test", "--doc", s.to_str().unwrap(), "--filter", "origin"]);
    expect(&mut p, "--filter", &text(&o.stdout), "2 passed, 0 failed");

    let dir = out_dir.join("doc-tests");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("m.kl"),
        "//! A module with three examples.\n//!\n//! ```kl\n//! assert_eq(m.two(), 2);\n//! ```\n//!\n//! ```kl ignore\n//! not Kl at all\n//! ```\n//!\n//! ```ignore\n//! nor this\n//! ```\n//!\n//! ```norun\n//! nor this, with a warning\n//! ```\n\n/// Two, wrongly checked:\n///\n/// ```kl\n/// assert_eq(m.two(), 3);\n/// ```\n///\n/// One that doesn't compile:\n///\n/// ```kl\n/// let x: bool = m.two();\n/// ```\npub fn two() -> i64 {\n    2\n}\n",
    )
    .unwrap();
    let o = klc(&["test", "--doc", dir.join("m.kl").to_str().unwrap()]);
    let out = text(&o.stdout);
    if o.status.code() != Some(1) {
        p.push(format!("a failing example: status {:?}, wanted 1", o.status.code()));
    }
    for l in ["ok    m (", "m.kl:3)", "FAIL  m.two (", "m.kl:21) (panic at ", "assertion failed: left == right", "FAIL  m.two (", "m.kl:27) (does not compile)", "--- the example as compiled", "1 passed, 2 failed"] {
        expect(&mut p, "a failing example", &out, l);
    }
    expect(&mut p, "a failing example's warning", &text(&o.stderr), "m.kl:15: the fence ```norun isn't Kl, so it isn't tested");
    // A time limit and a leak (with --leak-check) are failures, as in
    // `klc test`.
    std::fs::write(dir.join("t.kl"), "/// Never ends:\n///\n/// ```kl\n/// loop {}\n/// ```\n///\n/// Leaks:\n///\n/// ```kl\n/// let b = alloc(i64);\n/// print(*b);\n/// forget(b);\n/// ```\npub fn t() {}\n").unwrap();
    let o = klc(&["test", "--doc", dir.join("t.kl").to_str().unwrap(), "--timeout", "1", "--leak-check"]);
    let out = text(&o.stdout);
    for l in ["FAIL  t.t (", "t.kl:3) (timed out after 1 s)", "t.kl:9) (leak check: ", "0 passed, 2 failed"] {
        expect(&mut p, "a timeout and a leak", &out, l);
    }
    let o = klc(&["test", "--doc", dir.join("t.kl").to_str().unwrap(), "--filter", "t.kl:9"]);
    expect(&mut p, "a leak without --leak-check", &text(&o.stdout), "1 passed, 0 failed");
    // `targets=` (the review of Q2, n5): an example for other machines is
    // skipped here, with no warning about the word.
    std::fs::write(dir.join("tg.kl"), "/// For bare metal only:\n///\n/// ```kl targets=baremetal\n/// let x: bool = 1;\n/// ```\n///\n/// For the PC and bare metal:\n///\n/// ```kl targets=x86,baremetal\n/// assert_eq(1 + 1, 2);\n/// ```\npub fn tg() {}\n").unwrap();
    let o = klc(&["test", "--doc", dir.join("tg.kl").to_str().unwrap()]);
    let out = text(&o.stdout);
    for l in ["skip  tg.tg (", "tg.kl:3) (for baremetal, not x86)", "ok    tg.tg (", "1 passed, 0 failed, 1 skipped"] {
        expect(&mut p, "targets=", &out, l);
    }
    if o.status.code() != Some(0) || text(&o.stderr).contains("unknown word") {
        p.push(format!("targets=: status {:?}, stderr {}", o.status.code(), text(&o.stderr)));
    }
    // Generic code (milestone U): its page shows templates as written,
    // bounds linked, never an instance; its examples run.
    std::fs::write(
        dir.join("g.kl"),
        "/// A stack of values.\npub struct Stack<T> {\n    pub items: [dyn]T,\n}\n\nimpl<T> Stack<T> {\n    /// An empty stack.\n    pub fn new() -> Self {\n        Stack { items: [] }\n    }\n}\n\nimpl<T: Copy> Stack<T> {\n    /// The bottom value.\n    pub fn first(self) -> T {\n        self.items[0]\n    }\n}\n\n/// The larger of two values:\n///\n/// ```kl\n/// assert_eq(g.max(3, 4), 4);\n/// var s: g.Stack<u8> = g.Stack.new();\n/// append(&s.items, 7);\n/// assert_eq(s.first(), 7);\n/// free(s.items);\n/// ```\npub fn max<T: PartialOrd + Copy>(a: T, b: T) -> T {\n    if b > a { b } else { a }\n}\n\n/// Used with an instance, which the page doesn't list.\npub fn top() -> u8 {\n    var s: Stack<u8> = Stack.new();\n    append(&s.items, 1);\n    let x = s.first();\n    free(s.items);\n    x\n}\n",
    )
    .unwrap();
    let o = klc(&["test", "--doc", dir.join("g.kl").to_str().unwrap()]);
    expect(&mut p, "a generic module's example", &text(&o.stdout), "1 passed, 0 failed");
    let gdir = dir.join("g-pages");
    let o = klc(&["doc", dir.join("g.kl").to_str().unwrap(), "-o", gdir.to_str().unwrap()]);
    if !o.status.success() {
        p.push(format!("klc doc of a generic module failed:\n{}", text(&o.stderr)));
    }
    let page = std::fs::read_to_string(gdir.join("g.html")).unwrap_or_default();
    let words: String = {
        let mut out = String::new();
        let mut tag = false;
        for c in page.chars() {
            match c {
                '<' if !tag => tag = true,
                '>' if tag => tag = false,
                c if !tag => out.push(c),
                _ => {}
            }
        }
        out.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
    };
    for l in ["struct Stack<T>", "fn max<T: PartialOrd + Copy>(a: T, b: T) -> T", "impl<T: Copy> Stack<T>", "fn first(self) -> T"] {
        expect(&mut p, "a generic module's page", &words, l);
    }
    expect(&mut p, "a generic module's page links its bounds", &page, "builtins.html#bound.Copy");
    let index = page.split("KLDOC_INDEX").nth(1).unwrap_or("");
    refuse(&mut p, "a generic module's search index lists no instance", index, "Stack&lt;");
    refuse(&mut p, "a generic module's search index lists no instance", index, "Stack<");
    let o = klc(&["test", "--doc", "--lib"]);
    let out = text(&o.stdout);
    if !o.status.success() || !out.contains(" passed, 0 failed") {
        p.push(format!("klc test --doc --lib:\n{out}{}", text(&o.stderr)));
    }
    for (args, msg) in [(vec!["test", "--doc"], "no input file"), (vec!["test", "--lib", "x.kl"], "--lib goes with --doc"), (vec!["test", "--doc", "--lib", "x.kl"], "takes no file")] {
        let o = klc(&args);
        if o.status.code() != Some(2) || !text(&o.stderr).contains(msg) {
            p.push(format!("klc {}: wanted status 2 and `{msg}`, got {:?}: {}", args.join(" "), o.status.code(), text(&o.stderr)));
        }
    }
    if p.is_empty() { Ok(()) } else { Err(p.join("\n")) }
}
