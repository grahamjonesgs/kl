#!/usr/bin/env python3
"""build-guide-html.py [OUT.html]: the user guide (docs/guide/*.md) as one
self-contained web page: a chapter sidebar, Kl syntax colouring, and the test
labels of each example (from its fenced block's info string, the same one
`cargo test` reads; see tests/guide/mod.rs).  Default OUT: target/guide.html.
After the chapters come appendices (EXTRAS): the design plan and the VS Code
extension's README, whose code blocks are shown without test labels; then the
library reference, which `klc doc --lib --fragment` writes (milestone G).
The klc used is $KLC if set, else the repository's target/release/klc, built
first with `cargo build --release` (a failed build stops the script).

Needs Python-Markdown.  Publish the result as a page, or open it in a browser.
"""
import base64
import html
import json
import pathlib
import re
import subprocess
import sys

import markdown

ROOT = pathlib.Path(__file__).resolve().parent.parent
GUIDE = ROOT / "docs" / "guide"
LOGO = ROOT / "editors" / "vscode" / "images" / "icon.png"  # tools/make-logo.py
OUT = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target" / "guide.html"

FENCE = re.compile(r"^(\s*)(`{3,})([^`\n]*)$", re.M)


def chapter_files():
    return sorted(p for p in GUIDE.glob("[0-9][0-9]-*.md"))


# Appendices after the chapters: (letter, file, title in the sidebar).
EXTRAS = [
    ("A", "OPEN_ITEMS.md", "Open items"),
    ("B", "KL_LANGUAGE_PLAN.md", "The design plan"),
    ("C", "editors/vscode/README.md", "The VS Code extension"),
]


def split_info(info):
    """'kl fail hw switches=0x5 flags="-O0 x"' -> ('kl', ['fail','hw'], {'switches':'0x5', ...})"""
    words, keys = [], {}
    for m in re.finditer(r'(\w[\w-]*)="([^"]*)"|(\w[\w-]*)=(\S+)|(\S+)', info):
        if m.group(1):
            keys[m.group(1)] = m.group(2)
        elif m.group(3):
            keys[m.group(3)] = m.group(4)
        else:
            words.append(m.group(5))
    lang = words.pop(0) if words else ""
    return lang, words, keys


def labels(lang, words, keys):
    """Human labels for a block, from the test grammar."""
    out = []
    if lang == "kl":
        if "module" in keys:
            return [("mod", f"module {keys['module']}.kl of the next program")]
        if "fragment" in words:
            out.append(("fragment", "fragment, not compiled"))
        elif "fail" in words:
            out.append(("fail", "does not compile"))
        else:
            out.append(("ok", "compiled and run by the tests"))
        if "hw" in words:
            out.append(("hw", "hardware"))
        t = keys.get("targets")
        if t:
            names = {"x86": "PC", "linux": "board Linux", "baremetal": "bare metal"}
            out.append(("tgt", " · ".join(names.get(x, x) for x in t.split(","))))
        if "uart-in" in keys:
            out.append(("io", "typed: " + keys["uart-in"].replace("\\r", "⏎ ").strip()))
        if "switches" in keys:
            out.append(("io", f"switches = {keys['switches']}"))
        if "exit" in keys:
            out.append(("io", f"exit status {keys['exit']}"))
        if "args" in keys:
            out.append(("io", "arguments: " + keys["args"].replace("{dir}/", "")))
        if "env" in keys:
            out.append(("io", "environment: " + keys["env"]))
    elif lang == "c" and "file" in keys:
        out.append(("mod", f"C file {keys['file']} of the next program"))
    elif lang == "text" and "file" in keys:
        out.append(("mod", f"file {keys['file']} for the next program"))
    elif lang == "text" and words:
        kind = words[0]
        nice = {"output": "output", "error": "compiler error", "stderr": "stderr",
                "warning": "compiler warning", "uart": "UART output", "io": "board I/O log",
                "mmio": "register accesses (mock)", "input": "standard input"}
        out.append(("res-" + kind, nice.get(kind, kind)))
    return out


def chapter_html(idx, path, slugs, pre=None, base="docs/guide", tested=True):
    text = path.read_text()
    metas = []

    def fence(m):
        indent, ticks, info = m.group(1), m.group(2), m.group(3).strip()
        if not info:  # a closing fence
            return m.group(0)
        lang, words, keys = split_info(info)
        metas.append((lang, words, keys))
        return f"{indent}{ticks}{lang or 'text'}"

    if tested:
        text = FENCE.sub(fence, text)
    md = markdown.Markdown(extensions=["fenced_code", "tables", "toc", "sane_lists"],
                           extension_configs={"toc": {"permalink": False}})
    body = md.convert(text)
    pre = pre or f"c{idx:02d}"

    # Unique ids per chapter, and links rewritten to them.
    body = re.sub(r' id="([^"]+)"', lambda m: f' id="{pre}-{m.group(1)}"', body)

    def link(m):
        href = m.group(1)
        mm = re.match(r"(\d\d)-[\w-]+\.md(?:#(.*))?$", href)
        if mm:
            tgt = f"c{mm.group(1)}"
            return f'href="#{tgt}-{mm.group(2)}"' if mm.group(2) else f'href="#{tgt}"'
        if href.startswith("#"):
            return f'href="#{pre}-{href[1:]}"'
        if re.match(r"^[\w./-]+$", href) and not href.startswith("http"):
            return f'href="https://github.com/grahamjonesgs/kl/blob/main/{base + "/" if base else ""}{href}"'
        return m.group(0)

    body = re.sub(r'href="([^"]+)"', link, body)

    # Attach the labels to the code blocks, in order.
    it = iter(metas)

    def code(m):
        try:
            lang, words, keys = next(it)
        except StopIteration:
            return m.group(0)
        labs = labels(lang, words, keys)
        cls = "kl" if lang == "kl" else ("res" if lang == "text" and words else "plain")
        kind = ""
        if cls == "res":
            kind = f' data-kind="{html.escape(words[0])}"'
        if lang == "kl" and "fail" in words:
            kind = ' data-kind="fail"'
        tags = "".join(f'<span class="tag t-{k}">{html.escape(v)}</span>' for k, v in labs)
        head = f'<div class="blockhead">{tags}</div>' if tags else ""
        return f'<figure class="code {cls}"{kind}>{head}{m.group(0)}</figure>'

    if tested:
        body = re.sub(r"<pre><code[^>]*>.*?</code></pre>", code, body, flags=re.S)
    else:
        body = re.sub(r'<pre><code( class="language-kl")?[^>]*>.*?</code></pre>',
                      lambda m: f'<figure class="code {"kl" if m.group(1) else "plain"}">{m.group(0)}</figure>',
                      body, flags=re.S)
    title = re.search(r"<h1[^>]*>(.*?)</h1>", body, re.S)
    title_txt = re.sub(r"<[^>]+>", "", title.group(1)) if title else path.stem
    return title_txt, f'<section class="chapter" id="{pre}" aria-label="{html.escape(title_txt)}">{body}</section>'


REPO_URL = "https://github.com/grahamjonesgs/kl/blob/main/"


def klc_path():
    """The klc that writes the library reference: $KLC, else this
    repository's release build (brought up to date), else its debug build."""
    import os
    if os.environ.get("KLC"):
        return os.environ["KLC"]
    if not (ROOT / "src").is_dir():
        # (After h2, SELF_HOSTING_PLAN §81: the Kl klc, bootstrap/build.sh's.)
        p = ROOT / "build" / "klc"
        if not p.exists():
            sys.exit("build-guide-html.py: no build/klc (run bootstrap/build.sh, or set KLC to a klc to use)")
        return str(p)
    # A klc older than the libraries would document old ones: build it, and
    # stop if that fails rather than use a stale one.
    try:
        subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=ROOT, check=True)
    except OSError as e:
        sys.exit(f"build-guide-html.py: can't run cargo to build klc ({e}); set KLC to a klc to use")
    except subprocess.CalledProcessError as e:
        sys.exit(f"build-guide-html.py: `cargo build --release` failed (status {e.returncode}); "
                 "fix the build, or set KLC to a klc to use")
    p = ROOT / "target" / "release" / "klc"
    if not p.exists():
        sys.exit("build-guide-html.py: cargo built no target/release/klc (set KLC to a klc to use)")
    return str(p)


def library_reference(letter):
    """Appendix: klc's libraries and built-ins, from `klc doc --lib`."""
    klc = klc_path()
    cmd = [klc, "doc", "--lib", "--fragment", "-", "--source-url", REPO_URL]
    try:
        frag = subprocess.run(cmd, capture_output=True, text=True, check=True).stdout
    except OSError as e:
        sys.exit(f"build-guide-html.py: can't run {klc} ({e})")
    except subprocess.CalledProcessError as e:
        sys.exit(f"build-guide-html.py: `{' '.join(cmd)}` failed (status {e.returncode}), "
                 f"so the library reference can't be made:\n{e.stderr}")
    note = (f'<p class="appendix-note">Appendix {letter}: written by <code>klc doc --lib</code> from the '
            'doc comments of klc\'s libraries (<code>lib/*.kl</code>) and its table of built-ins; '
            'their examples are run by <code>klc test --doc --lib</code>. <code>klc doc</code> '
            'writes the same as pages with a search box (chapter 13).</p>')
    return (f'<section class="chapter" id="x{letter}" aria-label="Library reference">'
            f'<h1>Library reference</h1>{note}{frag}</section>')


def main():
    chapters = [chapter_html(i, p, None) for i, p in enumerate(chapter_files())]
    rev = subprocess.run(["git", "-C", str(ROOT), "log", "-1", "--format=%h %cs"],
                         capture_output=True, text=True).stdout.strip()
    nav = "".join(
        f'<li><a href="#c{i:02d}"><span class="num">{i:02d}</span>'
        f'<span>{html.escape(re.sub(r"^\d+\.\s*", "", t))}</span></a></li>'
        for i, (t, _) in enumerate(chapters))
    extras = []
    for letter, rel, nav_title in EXTRAS:
        p = ROOT / rel
        parent = pathlib.Path(rel).parent.as_posix()
        _, sec = chapter_html(0, p, None, pre=f"x{letter}", tested=False,
                              base="" if parent == "." else parent)
        note = (f'<p class="appendix-note">Appendix {letter}: <code>{html.escape(rel)}</code> from the kl '
                f'repository, as it stands; its code is not tested by <code>cargo test</code>.</p>')
        extras.append((letter, nav_title, sec.replace(">", ">" + note, 1)))
    extras.append(("D", "Library reference", library_reference("D")))
    nav += '<li class="navsep" aria-hidden="true"></li>' + "".join(
        f'<li><a href="#x{l}"><span class="num">{l}</span><span>{html.escape(t)}</span></a></li>'
        for l, t, _ in extras)
    content = "\n".join(c for _, c in chapters) + "\n" + "\n".join(c for _, _, c in extras)
    logo = "data:image/png;base64," + base64.b64encode(LOGO.read_bytes()).decode()
    page = TEMPLATE.replace("{{LOGO}}", logo).replace("{{NAV}}", nav).replace("{{CONTENT}}", content) \
                   .replace("{{REV}}", html.escape(rev)) \
                   .replace("{{KEYWORDS}}", json.dumps(KEYWORDS))
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(page)
    print(f"{OUT}: {len(chapters)} chapters, {len(extras)} appendices, {len(page) // 1024} KiB")


KEYWORDS = {
    "kw": ["fn", "let", "var", "if", "else", "while", "loop", "for", "in", "break", "continue",
           "return", "struct", "enum", "match", "defer", "as", "const", "use", "device", "reg", "at",
           "interrupt", "shared", "critical", "every", "wait", "until", "change", "from",
           "within", "ack", "box", "unsafe", "raw", "pub", "extern", "export", "impl", "self",
           "Self", "test", "where", "type", "move"],
    "const": ["true", "false", "null", "Some", "None", "Ok", "Err"],
    "type": ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "bool", "str", "String", "dyn",
             "Option", "Result", "Copy", "Clone", "PartialEq", "Eq", "PartialOrd", "Ord", "Debug",
             "Display", "Drop", "Formatter", "From", "Into", "TryFrom", "TryInto", "Iterator",
             "Fn", "FnMut", "FnOnce"],
    "builtin": ["print", "eprint", "alloc", "free", "drop", "forget", "append", "panic", "take", "swap", "clone",
                "format", "assert", "assert_eq", "assert_ne"],
    "attr": ["R", "W", "RW", "consuming", "trigger", "shadowed", "linux", "waitable", "bit",
             "bits", "ms", "s"],
}

TEMPLATE = r"""<title>Kl Language Guide</title>
<meta name="claude:viewport-fit-sides" content="cover">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600&family=JetBrains+Mono:wght@400;600&family=Space+Grotesk:wght@500;700&display=swap">
<style>
/* Layout: a sticky chapter rail beside a 70-character reading column; the
   board's 7-segment red is the one accent, on a cool, slightly blue grey. */
:root {
  --bg: #f6f7f8; --surface: #ffffff; --fg: #1b2129; --muted: #5d6874; --rule: #dde1e6;
  --accent: #c8321f; --accent-soft: #fbe7e3; --code-bg: #eef1f4; --code-fg: #1b2129;
  --ok: #1f7a4d; --ok-soft: #e2f3ea; --warn: #8a5a00; --warn-soft: #fbf0d9;
  --k-kw: #9a2c8a; --k-type: #1d5fa6; --k-num: #b4430f; --k-str: #2f7a2f; --k-com: #7b8590;
  --k-fn: #12608a; --k-attr: #7a5400; --k-dev: #0f6e6e;
  --f-display: "Space Grotesk", "Segoe UI", system-ui, sans-serif;
  --f-body: "Inter", system-ui, -apple-system, "Segoe UI", sans-serif;
  --f-mono: "JetBrains Mono", ui-monospace, "SFMono-Regular", Menlo, Consolas, monospace;
}
@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) {
  --bg: #13171c; --surface: #191e24; --fg: #e3e7ec; --muted: #9aa4af; --rule: #2a3139;
  --accent: #ff6a52; --accent-soft: #3a201b; --code-bg: #1d232a; --code-fg: #e3e7ec;
  --ok: #5fd09a; --ok-soft: #173327; --warn: #f0c060; --warn-soft: #33290f;
  --k-kw: #e38bd6; --k-type: #7fb4f0; --k-num: #ff9c6b; --k-str: #8fd48f; --k-com: #7d8792;
  --k-fn: #6cc3ef; --k-attr: #e6c26a; --k-dev: #5fd0cf; color-scheme: dark; } }
:root[data-theme="dark"] {
  --bg: #13171c; --surface: #191e24; --fg: #e3e7ec; --muted: #9aa4af; --rule: #2a3139;
  --accent: #ff6a52; --accent-soft: #3a201b; --code-bg: #1d232a; --code-fg: #e3e7ec;
  --ok: #5fd09a; --ok-soft: #173327; --warn: #f0c060; --warn-soft: #33290f;
  --k-kw: #e38bd6; --k-type: #7fb4f0; --k-num: #ff9c6b; --k-str: #8fd48f; --k-com: #7d8792;
  --k-fn: #6cc3ef; --k-attr: #e6c26a; --k-dev: #5fd0cf; color-scheme: dark; }
* { box-sizing: border-box; }
html { scroll-padding-top: 16px; }
body { background: var(--bg); color: var(--fg); font: 16px/1.65 var(--f-body);
  padding-left: max(16px, env(safe-area-inset-left, 0px)); padding-right: max(16px, env(safe-area-inset-right, 0px)); }
.wrap { display: grid; grid-template-columns: 250px minmax(0, 1fr); gap: 48px; max-width: 1120px; margin: 0 auto; padding-block: 32px 96px; }
.rail { position: sticky; top: calc(env(safe-area-inset-top, 0px) + 24px); align-self: start; max-height: calc(100vh - 48px); overflow-y: auto; }
.brand { font: 700 1.5rem/1.1 var(--f-display); letter-spacing: -0.01em; margin: 0 0 4px; display: flex; align-items: center; gap: 8px; }
.brand img { width: 48px; height: 48px; margin-left: -6px; }
.mobilenav summary img { width: 26px; height: 26px; vertical-align: middle; margin: -4px 6px -2px 0; }
.brand b { color: var(--accent); }
.sub { color: var(--muted); font-size: .85rem; margin: 0 0 20px; }
.rail ol { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
.rail a { display: grid; grid-template-columns: 2.2em 1fr; gap: 4px; padding: 6px 8px; border-radius: 6px; color: var(--fg); text-decoration: none; font-size: .9rem; line-height: 1.35; }
.rail a .num { font: 600 .8rem/1.6 var(--f-mono); color: var(--muted); font-variant-numeric: tabular-nums; }
.rail a:hover { background: var(--code-bg); }
.rail a.current { background: var(--accent-soft); }
.rail a.current .num { color: var(--accent); }
.rail .rev { margin-top: 20px; color: var(--muted); font: .75rem/1.5 var(--f-mono); }
main { min-width: 0; max-width: 72ch; }
.chapter { padding-bottom: 40px; margin-bottom: 40px; border-bottom: 1px solid var(--rule); }
.chapter:last-child { border-bottom: 0; }
h1, h2, h3 { font-family: var(--f-display); line-height: 1.2; text-wrap: balance; }
h1 { font-size: 2.1rem; font-weight: 700; letter-spacing: -0.015em; margin: 0 0 18px; padding-top: 8px; }
h2 { font-size: 1.35rem; font-weight: 700; margin: 36px 0 10px; }
h3 { font-size: 1.08rem; font-weight: 600; margin: 26px 0 8px; }
p, ul, ol, table { margin: 0 0 14px; }
li { margin: 3px 0; }
a { color: var(--accent); text-underline-offset: 2px; }
a:focus-visible, .rail a:focus-visible, button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
code { font: .88em/1.5 var(--f-mono); background: var(--code-bg); color: var(--code-fg); padding: .08em .35em; border-radius: 4px; }
figure.code { margin: 16px 0; border: 1px solid var(--rule); border-radius: 8px; background: var(--code-bg); overflow: hidden; min-width: 0; }
figure.code pre { margin: 0; padding: 12px 14px; overflow-x: auto; }
figure.code pre code { background: none; padding: 0; font-size: .86rem; line-height: 1.55; }
.blockhead { display: flex; flex-wrap: wrap; gap: 6px; padding: 7px 10px 0; }
.tag { font: 600 .7rem/1.6 var(--f-mono); text-transform: uppercase; letter-spacing: .04em; padding: 0 7px; border-radius: 999px; background: var(--surface); color: var(--muted); border: 1px solid var(--rule); }
.t-ok { color: var(--ok); background: var(--ok-soft); border-color: transparent; }
.t-fail { color: var(--accent); background: var(--accent-soft); border-color: transparent; }
.t-hw, .t-tgt, .t-io { color: var(--k-dev); }
.t-mod { color: var(--k-dev); }
figure.res { background: var(--surface); border-style: dashed; }
figure.res[data-kind="error"], figure.res[data-kind="warning"] { border-color: var(--accent); }
figure.res[data-kind="error"] .tag, figure.res[data-kind="warning"] .tag { color: var(--accent); }
figure.res[data-kind="output"] .tag, figure.res[data-kind="uart"] .tag { color: var(--ok); }
figure.kl + figure.res { margin-top: -10px; border-top-left-radius: 0; border-top-right-radius: 0; }
table { border-collapse: collapse; display: block; overflow-x: auto; max-width: 100%; font-size: .92rem; }
th, td { border-bottom: 1px solid var(--rule); padding: 6px 12px 6px 0; text-align: left; vertical-align: top; }
th { font-family: var(--f-display); font-weight: 600; }
blockquote { margin: 16px 0; padding: 4px 16px; border-left: 3px solid var(--accent); color: var(--muted); }
.tok-kw { color: var(--k-kw); font-weight: 600; } .tok-type { color: var(--k-type); }
.tok-num { color: var(--k-num); } .tok-str { color: var(--k-str); } .tok-com { color: var(--k-com); font-style: italic; }
.tok-fn { color: var(--k-fn); } .tok-attr { color: var(--k-attr); } .tok-dev { color: var(--k-dev); } .tok-const { color: var(--k-num); }
.navsep { height: 1px; background: var(--rule); margin: 10px 8px; }
.appendix-note { font-size: .85rem; color: var(--muted); border-left: 3px solid var(--rule); padding: 4px 10px; margin: 0 0 18px; }
.mobilenav { display: none; }
@media (max-width: 860px) {
  .wrap { grid-template-columns: minmax(0, 1fr); gap: 0; padding-block: 20px 64px; }
  .rail { display: none; }
  .mobilenav { display: block; margin-bottom: 28px; }
  .mobilenav summary { font: 600 1rem var(--f-display); cursor: pointer; padding: 10px 12px; background: var(--surface); border: 1px solid var(--rule); border-radius: 8px; }
  .mobilenav ol { list-style: none; padding: 8px 0 0; margin: 0; display: grid; gap: 2px; }
  .mobilenav a { display: grid; grid-template-columns: 2.2em 1fr; padding: 6px 8px; color: var(--fg); text-decoration: none; }
  .mobilenav .num { font: 600 .8rem/1.7 var(--f-mono); color: var(--muted); }
  h1 { font-size: 1.7rem; }
}
@media (prefers-reduced-motion: no-preference) { html { scroll-behavior: smooth; } }
</style>
<div class="wrap">
  <aside class="rail" aria-label="Chapters">
    <p class="brand"><img src="{{LOGO}}" alt=""><span>K<b>l</b> guide</span></p>
    <p class="sub">A Rust-like language for the KlaussCPU board</p>
    <ol id="nav">{{NAV}}</ol>
    <p class="rev">from kl {{REV}}<br>every complete example<br>is run by <code>cargo test</code></p>
  </aside>
  <main>
    <details class="mobilenav"><summary><img src="{{LOGO}}" alt="">Kl guide: chapters</summary><ol>{{NAV}}</ol></details>
    {{CONTENT}}
  </main>
</div>
<script>
(function () {
  var K = {{KEYWORDS}};
  var sets = {};
  Object.keys(K).forEach(function (k) { K[k].forEach(function (w) { sets[w] = k; }); });
  // A character is one byte or escape between quotes; `'name` with no
  // closing quote is a loop label.
  var re = /(\/\/[^\n]*|\/\*[\s\S]*?\*\/)|("(?:\\.|[^"\\])*")|('(?:\\x[0-9A-Fa-f]{2}|\\.|[^'\\\n])')|('[A-Za-z_][A-Za-z0-9_]*\b(?!'))|(\b0[xX][0-9a-fA-F_]+\b|\b0[bB][01_]+\b|\b0[oO][0-7_]+\b|\b\d[\d_]*\b)|([A-Za-z_][A-Za-z0-9_]*)/g;
  function esc(s) { return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;"); }
  function hl(src) {
    var out = "", last = 0, m;
    re.lastIndex = 0;
    while ((m = re.exec(src))) {
      out += esc(src.slice(last, m.index));
      var t = m[0], cls = "";
      if (m[1]) cls = "com"; else if (m[2] || m[3]) cls = "str"; else if (m[4]) cls = "attr"; else if (m[5]) cls = "num";
      else {
        var kind = sets[t];
        // trait is a word only before a name, derive only in `#[`
        if (t === "trait") kind = /^\s+[A-Za-z_]/.test(src.slice(re.lastIndex)) ? "kw" : "";
        // milestone I: where after a signature, type at the start of an associated type
        else if (t === "where") kind = /^[ \t]*(\n|$)|^\s+(?!(as|in)\b)[A-Za-z_]\w*\s*[:<.]|^\s+<\s*[A-Za-z_][^>]*\sas\s|^\s+\[\d*\]|^\s+\*((const|raw)\s+)?[A-Za-z_]/.test(src.slice(re.lastIndex)) ? "kw" : "";
        // milestone J: move before a closure's bars
        else if (t === "move") kind = /^\s*\|/.test(src.slice(re.lastIndex)) ? "kw" : "";
        else if (t === "type") kind = /^\s+[A-Za-z_]\w*\s*[:;=]/.test(src.slice(re.lastIndex)) ? "kw" : "";
        else if (t === "derive") kind = /#\[\s*$/.test(src.slice(Math.max(0, m.index - 4), m.index)) ? "kw" : "";
        if (kind === "kw") cls = "kw"; else if (kind === "type" || /^[ui]\d+$/.test(t)) cls = "type";
        else if (kind === "const") cls = "const"; else if (kind === "builtin") cls = "fn";
        else if (kind === "attr" && /\b(reg|device|bit|bits)\b|[@:]/.test(src.slice(Math.max(0, m.index - 40), m.index))) cls = "attr";
        else if (/^[A-Z]/.test(t)) cls = "dev";
        else if (src.charAt(re.lastIndex) === "(") cls = "fn";
      }
      out += cls ? '<span class="tok-' + cls + '">' + esc(t) + "</span>" : esc(t);
      last = re.lastIndex;
    }
    return out + esc(src.slice(last));
  }
  document.querySelectorAll("figure.kl pre code").forEach(function (c) { c.innerHTML = hl(c.textContent); });
  var links = {};
  document.querySelectorAll("#nav a").forEach(function (a) { links[a.getAttribute("href").slice(1)] = a; });
  if ("IntersectionObserver" in window) {
    var io = new IntersectionObserver(function (es) {
      es.forEach(function (e) {
        if (e.isIntersecting) {
          Object.values(links).forEach(function (a) { a.classList.remove("current"); });
          var a = links[e.target.id]; if (a) a.classList.add("current");
        }
      });
    }, { rootMargin: "-10% 0px -80% 0px" });
    document.querySelectorAll("section.chapter").forEach(function (s) { io.observe(s); });
  }
  document.querySelectorAll(".mobilenav a").forEach(function (a) {
    a.addEventListener("click", function () { a.closest("details").open = false; });
  });
})();
</script>
"""

if __name__ == "__main__":
    main()
