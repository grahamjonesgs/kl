//! Markdown for doc comments, and Kl's syntax colouring in HTML
//! (milestone G, `klc doc`).
//!
//! A small subset of CommonMark, enough for doc comments, written for
//! safety first: every character of the input is escaped, so no HTML in a
//! doc comment (a `<script>`, an `onclick`) reaches the page as markup.
//!
//! Blocks: paragraphs; fenced code blocks (```` ``` ```` or `~~~`, three or
//! more; the info string's first word is the language, Kl for none or
//! `kl`); indented code blocks (four spaces), shown as plain text; ATX
//! headings (`#` to `######`); bullet lists (`-`, `*`, `+`) and ordered
//! lists (`1.` or `1)`), nested by indentation; block quotes (`>`); thematic
//! breaks (`---`). Inline: code spans (a run of N backticks ends at the next
//! run of exactly N), backslash escapes, `**strong**`, `*emphasis*`,
//! `[text](https://...)` links and `<https://...>` autolinks (http, https
//! and mailto only: other URLs are shown as text). Not supported: raw HTML
//! (escaped), setext headings, tables, reference links, hard line breaks.
//!
//! A code span whose text names an item (`trim`, `text.Split.next`,
//! `Option`) links to it when the caller's resolver knows it.

use std::fmt::Write as _;

/// HTML-escape text (for element content and attribute values).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A block of a Markdown document.
#[derive(Debug)]
enum Block {
    Para(String),
    Heading(usize, String),
    /// A code block: its info string (empty for an indented one), its
    /// text, the line of its first line of code (0-based, in the document),
    /// and whether it was fenced.
    Code { info: String, text: String, line: usize, fenced: bool },
    List { start: Option<u64>, items: Vec<Vec<Block>>, tight: bool },
    Quote(Vec<Block>),
    Rule,
}

/// A fenced code block of a document, for doc tests.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeBlock {
    /// The info string (` ```kl no_run ` gives `kl no_run`).
    pub info: String,
    pub text: String,
    /// The line of its first line of code, 0-based, in the document.
    pub line: usize,
}

/// The words of an info string after the language that klc test --doc
/// knows (rustdoc's style too: `no_run` alone, `kl,no_run`).
pub const FLAGS: &[&str] = &["no_run", "ignore", "fragment"];

impl CodeBlock {
    /// The info string's words: split at white space and commas, but a
    /// `targets=A,B` word (the review of Q2, n5) whole.
    fn words(&self) -> Vec<&str> {
        let mut out = Vec::new();
        for w in self.info.split_whitespace() {
            if w.starts_with("targets=") {
                out.push(w);
            } else {
                out.extend(w.split(',').filter(|w| !w.is_empty()));
            }
        }
        out
    }

    /// The machines a Kl example is for (`targets=x86,baremetal`: `x86`,
    /// `linux`, `baremetal`, as the guide's blocks say), if it says.
    pub fn targets(&self) -> Option<Vec<String>> {
        let w = self.words().into_iter().find(|w| w.starts_with("targets="))?;
        Some(w["targets=".len()..].split(',').filter(|t| !t.is_empty()).map(str::to_string).collect())
    }

    /// The language: the info string's first word ("" for none, or when
    /// the first word is a flag: ```` ```no_run ```` is Kl).
    pub fn lang(&self) -> &str {
        match self.words().first() {
            Some(w) if !FLAGS.contains(w) => self.info.split(|c: char| c.is_whitespace() || c == ',').find(|w| !w.is_empty()).unwrap_or(""),
            _ => "",
        }
    }

    /// Is it Kl code (no language, `kl`, or only flags)?
    pub fn is_kl(&self) -> bool {
        matches!(self.lang(), "" | "kl")
    }

    /// Does its info string have the flag `w`?
    pub fn has(&self, w: &str) -> bool {
        self.words().contains(&w)
    }

    /// Why this fence may not be tested as meant: a language that looks
    /// like a flag (`norun`, `should_panic`, `kl-no_run`), or a Kl fence
    /// with a word klc test --doc doesn't know.
    pub fn suspicious(&self) -> Option<String> {
        let words = self.words();
        if self.is_kl() {
            let unknown: Vec<&str> = words.iter().copied().filter(|w| *w != "kl" && !FLAGS.contains(w) && !w.starts_with("targets=")).collect();
            return (!unknown.is_empty()).then(|| format!("unknown word `{}` in the fence's info string `{}`: klc test --doc knows {}", unknown[0], self.info, FLAGS.join(", ")));
        }
        let l = self.lang().to_ascii_lowercase();
        let flaggy = l.starts_with("kl") || ["run", "ignore", "fragment", "panic", "fail", "test"].iter().any(|f| l.contains(f));
        flaggy.then(|| format!("the fence ```{} isn't Kl, so it isn't tested (write ```kl no_run, ```kl ignore or ```text)", self.info))
    }
}

/// Leading spaces of a line (a tab counts as up to the next multiple of 4).
fn indent_of(l: &str) -> usize {
    let mut n = 0;
    for c in l.chars() {
        match c {
            ' ' => n += 1,
            '\t' => n += 4 - n % 4,
            _ => break,
        }
    }
    n
}

/// `l` without `n` columns of leading white space (or all it has).
fn strip_indent(l: &str, n: usize) -> &str {
    let mut col = 0;
    for (i, c) in l.char_indices() {
        if col >= n {
            return &l[i..];
        }
        match c {
            ' ' => col += 1,
            '\t' => col += 4 - col % 4,
            _ => return &l[i..],
        }
    }
    ""
}

fn blank(l: &str) -> bool {
    l.trim().is_empty()
}

/// A fence's opening: its character, length and info string, if `l` opens
/// one (at most three spaces in).
fn fence_open(l: &str) -> Option<(char, usize, usize, String)> {
    let ind = indent_of(l);
    if ind > 3 {
        return None;
    }
    let t = l.trim_start();
    let c = t.chars().next()?;
    if c != '`' && c != '~' {
        return None;
    }
    let n = t.chars().take_while(|&x| x == c).count();
    if n < 3 {
        return None;
    }
    let info = t[n..].trim().to_string();
    if c == '`' && info.contains('`') {
        return None;
    }
    Some((c, n, ind, info))
}

fn fence_close(l: &str, c: char, n: usize) -> bool {
    if indent_of(l) > 3 {
        return false;
    }
    let t = l.trim();
    t.chars().count() >= n && t.chars().all(|x| x == c)
}

fn heading(l: &str) -> Option<(usize, String)> {
    if indent_of(l) > 3 {
        return None;
    }
    let t = l.trim_start();
    let n = t.chars().take_while(|&c| c == '#').count();
    if n == 0 || n > 6 {
        return None;
    }
    let rest = &t[n..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    // A closing run of #s goes.
    let mut text = rest.trim();
    let stripped = text.trim_end_matches('#');
    if stripped.is_empty() || stripped.ends_with(' ') {
        text = stripped.trim_end();
    }
    Some((n, text.to_string()))
}

fn rule(l: &str) -> bool {
    if indent_of(l) > 3 {
        return false;
    }
    let t: String = l.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(c) = t.chars().next() else { return false };
    matches!(c, '-' | '*' | '_') && t.len() >= 3 && t.chars().all(|x| x == c)
}

/// A list item's marker: (bullet char or ordered delimiter, the start
/// number for an ordered one, the item's content column, the content).
fn list_marker(l: &str) -> Option<(char, Option<u64>, usize, &str)> {
    let ind = indent_of(l);
    if ind > 3 {
        return None;
    }
    let t = strip_indent(l, ind);
    let (kind, num, mlen) = match t.chars().next()? {
        c @ ('-' | '*' | '+') => (c, None, 1),
        c if c.is_ascii_digit() => {
            let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 9 {
                return None;
            }
            let d = t[digits..].chars().next()?;
            if d != '.' && d != ')' {
                return None;
            }
            (d, t[..digits].parse::<u64>().ok(), digits + 1)
        }
        _ => return None,
    };
    let after = &t[mlen..];
    if after.is_empty() {
        return Some((kind, num, ind + mlen + 1, ""));
    }
    if !after.starts_with(' ') && !after.starts_with('\t') {
        return None;
    }
    let sp = indent_of(after);
    // Five or more spaces: the content is indented code; take one.
    let sp = if sp > 4 { 1 } else { sp };
    Some((kind, num, ind + mlen + sp, strip_indent(after, sp)))
}

/// Can line `l` start a block that interrupts a paragraph?
fn interrupts(l: &str) -> bool {
    if fence_open(l).is_some() || heading(l).is_some() || rule(l) {
        return true;
    }
    if indent_of(l) <= 3 && l.trim_start().starts_with('>') {
        return true;
    }
    match list_marker(l) {
        // An ordered list interrupts only from 1, and no empty item does.
        Some((_, n, _, rest)) => !rest.trim().is_empty() && n.is_none_or(|n| n == 1),
        None => false,
    }
}

/// Parse lines (`base`: the first's line in the document) into blocks.
fn parse(lines: &[&str], base: usize) -> Vec<Block> {
    parse_at(lines, base, 0)
}

/// `parse` at nesting `depth`: from MAX_NESTING on, quotes and lists are
/// paragraphs' text.
fn parse_at(lines: &[&str], base: usize, depth: usize) -> Vec<Block> {
    let deep = depth >= MAX_NESTING;
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if blank(l) {
            i += 1;
            continue;
        }
        if let Some((c, n, ind, info)) = fence_open(l) {
            let mut text = String::new();
            let mut j = i + 1;
            while j < lines.len() && !fence_close(lines[j], c, n) {
                text.push_str(strip_indent(lines[j], ind));
                text.push('\n');
                j += 1;
            }
            out.push(Block::Code { info, text, line: base + i + 1, fenced: true });
            i = j + 1;
            continue;
        }
        if indent_of(l) >= 4 {
            let mut j = i;
            let mut last = i;
            while j < lines.len() && (blank(lines[j]) || indent_of(lines[j]) >= 4) {
                if !blank(lines[j]) {
                    last = j;
                }
                j += 1;
            }
            let mut text = String::new();
            for x in &lines[i..=last] {
                text.push_str(strip_indent(x, 4));
                text.push('\n');
            }
            out.push(Block::Code { info: String::new(), text, line: base + i, fenced: false });
            i = last + 1;
            continue;
        }
        if let Some((n, t)) = heading(l) {
            out.push(Block::Heading(n, t));
            i += 1;
            continue;
        }
        if rule(l) {
            out.push(Block::Rule);
            i += 1;
            continue;
        }
        if !deep && l.trim_start().starts_with('>') {
            let mut inner = Vec::new();
            let mut j = i;
            while j < lines.len() && !blank(lines[j]) {
                let t = lines[j].trim_start();
                match t.strip_prefix('>') {
                    Some(r) => inner.push(r.strip_prefix(' ').unwrap_or(r)),
                    // A lazy continuation of the quote's paragraph.
                    None if !interrupts(lines[j]) => inner.push(lines[j]),
                    None => break,
                }
                j += 1;
            }
            out.push(Block::Quote(parse_at(&inner, base + i, depth + 1)));
            i = j;
            continue;
        }
        if let Some((kind, start, _, _)) = list_marker(l).filter(|_| !deep) {
            let (block, next) = parse_list(lines, i, kind, start, base, depth);
            out.push(block);
            i = next;
            continue;
        }
        // A paragraph.
        let mut j = i + 1;
        while j < lines.len() && !blank(lines[j]) && !interrupts(lines[j]) {
            j += 1;
        }
        let text: Vec<&str> = lines[i..j].iter().map(|x| x.trim()).collect();
        out.push(Block::Para(text.join("\n")));
        i = j;
    }
    out
}

/// A list starting at line `i`; the block and the line after it.
fn parse_list(lines: &[&str], mut i: usize, kind: char, start: Option<u64>, base: usize, depth: usize) -> (Block, usize) {
    let mut items = Vec::new();
    let mut tight = true;
    let ordered = start.is_some();
    loop {
        let Some((k, n, col, first)) = list_marker(lines[i]) else { break };
        if k != kind || n.is_some() != ordered {
            break;
        }
        let mut item: Vec<&str> = vec![first];
        let item_line = i;
        let mut j = i + 1;
        let mut blank_run = 0;
        while j < lines.len() {
            let l = lines[j];
            if blank(l) {
                blank_run += 1;
                item.push("");
                j += 1;
                continue;
            }
            if indent_of(l) >= col {
                if blank_run > 0 && item.len() > 1 {
                    tight = false;
                }
                blank_run = 0;
                item.push(strip_indent(l, col));
                j += 1;
                continue;
            }
            // A lazy continuation of the item's paragraph (not the next
            // item, which any list marker here starts).
            if blank_run == 0 && !interrupts(l) && list_marker(l).is_none() {
                item.push(l.trim_start());
                j += 1;
                continue;
            }
            break;
        }
        // Trailing blank lines belong between items.
        while item.len() > 1 && item.last().is_some_and(|x| x.is_empty()) {
            item.pop();
        }
        items.push(parse_at(&item, base + item_line, depth + 1));
        i = j;
        if i >= lines.len() {
            break;
        }
        if blank_run > 0 {
            // Another item after a blank line makes the list loose.
            match list_marker(lines[i]) {
                Some((k, n, _, _)) if k == kind && n.is_some() == ordered => tight = false,
                _ => break,
            }
        }
    }
    (Block::List { start, items, tight }, i)
}

/// Every code block of a document, fenced or indented, in order (nested
/// in lists and quotes too).
pub fn code_blocks(md: &str) -> Vec<CodeBlock> {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = Vec::new();
    fn walk(bs: &[Block], out: &mut Vec<CodeBlock>) {
        for b in bs {
            match b {
                Block::Code { info, text, line, fenced: true } => out.push(CodeBlock { info: info.clone(), text: text.clone(), line: *line }),
                Block::List { items, .. } => items.iter().for_each(|i| walk(i, out)),
                Block::Quote(q) => walk(q, out),
                _ => {}
            }
        }
    }
    walk(&parse(&lines, 0), &mut out);
    out
}

/// What a code span's text links to (an href), if anything.
pub type Resolver<'a> = &'a dyn Fn(&str) -> Option<String>;

/// A document as HTML. Headings start at `<h{h1}>` (`#` is h1, `##` one
/// below...), at most h6.
pub fn to_html(md: &str, link: Resolver, h1: usize) -> String {
    #[cfg(test)]
    crate::capture::input("md", "md", md, "to_html");
    let lines: Vec<&str> = md.lines().collect();
    let mut out = String::new();
    render(&parse(&lines, 0), link, h1, &mut out, false);
    out
}

fn render(bs: &[Block], link: Resolver, h1: usize, out: &mut String, tight: bool) {
    for b in bs {
        match b {
            Block::Para(t) if tight => out.push_str(&inline(t, link)),
            Block::Para(t) => {
                let _ = write!(out, "<p>{}</p>\n", inline(t, link));
            }
            Block::Heading(n, t) => {
                let h = (n + h1 - 1).min(6);
                let _ = write!(out, "<h{h}>{}</h{h}>\n", inline(t, link));
            }
            Block::Code { info, text, fenced, .. } => {
                let cb = CodeBlock { info: info.clone(), text: text.clone(), line: 0 };
                if *fenced && cb.is_kl() {
                    let _ = write!(out, "<pre class=\"code kl\"><code>{}</code></pre>\n", highlight(text.trim_end_matches('\n')));
                } else {
                    let _ = write!(out, "<pre class=\"code plain\"><code>{}</code></pre>\n", escape(text.trim_end_matches('\n')));
                }
            }
            Block::List { start, items, tight } => {
                match start {
                    Some(1) => out.push_str("<ol>\n"),
                    Some(n) => {
                        let _ = write!(out, "<ol start=\"{n}\">\n");
                    }
                    None => out.push_str("<ul>\n"),
                }
                for it in items {
                    out.push_str("<li>");
                    render(it, link, h1, out, *tight);
                    out.push_str("</li>\n");
                }
                out.push_str(if start.is_some() { "</ol>\n" } else { "</ul>\n" });
            }
            Block::Quote(q) => {
                out.push_str("<blockquote>\n");
                render(q, link, h1, out, false);
                out.push_str("</blockquote>\n");
            }
            Block::Rule => out.push_str("<hr>\n"),
        }
    }
}

/// Is `url` one a link may have (http, https or mailto; never
/// `javascript:` or another scheme)?
fn safe_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    (u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>' || c == '"')
}

/// The end of a run of `c` starting at byte `i` of `s`.
fn run_end(s: &[u8], i: usize, c: u8) -> usize {
    let mut j = i;
    while j < s.len() && s[j] == c {
        j += 1;
    }
    j
}

/// How deep blocks (quotes, lists) and inline spans (emphasis, links) may
/// nest; deeper, the rest is text (the review's m4: 20 000 nested quotes
/// overflowed the stack).
pub const MAX_NESTING: usize = 64;

/// Searches for closing delimiters, remembered so that a line of openers
/// without closers (`*a *a *a ...`) costs linear time, not quadratic.
#[derive(Default)]
struct Closers {
    /// Per backtick run length: the last search's start and result.
    code: std::collections::HashMap<usize, (usize, Option<usize>)>,
    /// Per emphasis delimiter (`*`, `**`): a start from which none closes.
    no_close: [Option<usize>; 2],
    /// The next `]`, `)` and `>` at or after the last search's start.
    next: [(usize, Option<usize>); 3],
}

impl Closers {
    /// Where the code span opened by a run of `n` backticks ending at
    /// `from` closes: the start of the next run of exactly `n` backticks.
    fn code(&mut self, s: &[u8], from: usize, n: usize) -> Option<usize> {
        if let Some(&(f, r)) = self.code.get(&n)
            && from >= f
            && r.is_none_or(|c| c >= from)
        {
            return r;
        }
        let mut j = from;
        let mut r = None;
        while j < s.len() {
            if s[j] == b'`' {
                let e = run_end(s, j, b'`');
                if e - j == n {
                    r = Some(j);
                    break;
                }
                j = e;
            } else {
                j += 1;
            }
        }
        self.code.insert(n, (from, r));
        r
    }

    /// The next byte `c` (one of `]`, `)`, `>`) at or after `from`.
    fn next(&mut self, s: &[u8], from: usize, c: u8) -> Option<usize> {
        let k = match c {
            b']' => 0,
            b')' => 1,
            _ => 2,
        };
        let (f, r) = self.next[k];
        if from >= f && r.is_none_or(|p| p >= from) && (f, r) != (0, None) {
            return r;
        }
        let r = s[from.min(s.len())..].iter().position(|&x| x == c).map(|p| from + p);
        self.next[k] = (from, r);
        r
    }

    /// The start of the next unescaped `delim` in `s[from..]` that isn't
    /// inside a code span and is preceded by a non-space.
    fn emphasis(&mut self, s: &str, from: usize, delim: &str) -> Option<usize> {
        let k = delim.len() - 1;
        if self.no_close[k].is_some_and(|f| from >= f) {
            return None;
        }
        let b = s.as_bytes();
        let mut j = from;
        while j < b.len() {
            match b[j] {
                b'\\' => j += 2,
                b'`' => {
                    let e = run_end(b, j, b'`');
                    j = match self.code(b, e, e - j) {
                        Some(c) => run_end(b, c, b'`'),
                        None => e,
                    };
                }
                _ if b[j..].starts_with(delim.as_bytes()) => {
                    let before_ok = j > from && !b[j - 1].is_ascii_whitespace();
                    let after = b.get(j + delim.len()).copied();
                    // `*a*b`: a closing `*` isn't followed by a word character.
                    let after_ok = delim.len() > 1 || after.is_none_or(|a| !a.is_ascii_alphanumeric() && a != b'*');
                    if before_ok && after_ok {
                        return Some(j);
                    }
                    j += delim.len();
                }
                _ => j += 1,
            }
        }
        self.no_close[k] = Some(self.no_close[k].map_or(from, |f| f.min(from)));
        None
    }
}

/// A code span's text: line breaks as spaces, one space stripped from
/// both ends when both have one (and it isn't all spaces).
fn code_text(raw: &str) -> String {
    let t = raw.replace('\n', " ");
    if t.len() >= 2 && t.starts_with(' ') && t.ends_with(' ') && !t.trim().is_empty() {
        t[1..t.len() - 1].to_string()
    } else {
        t
    }
}

/// Inline Markdown as HTML.
pub fn inline(s: &str, link: Resolver) -> String {
    #[cfg(test)]
    crate::capture::input("md", "md", s, "inline");
    inline_at(s, link, 0, true)
}

/// Inline Markdown at nesting `depth`; `links`: false inside a link's
/// text (no link inside a link: code spans aren't linked, `[a](u)` and
/// `<u>` are text).
fn inline_at(s: &str, link: Resolver, depth: usize, links: bool) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    // The start of the text not yet written (escaped when it is).
    let mut lit = 0;
    let flush = |out: &mut String, from: usize, to: usize| out.push_str(&escape(&s[from..to]));
    let deep = depth >= MAX_NESTING;
    let mut cl = Closers::default();
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() && b[i + 1].is_ascii_punctuation() => {
                flush(&mut out, lit, i);
                out.push_str(&escape(&s[i + 1..i + 2]));
                i += 2;
                lit = i;
            }
            b'`' => {
                let e = run_end(b, i, b'`');
                match cl.code(b, e, e - i) {
                    Some(c) => {
                        flush(&mut out, lit, i);
                        let text = code_text(&s[e..c]);
                        match link(&text).filter(|_| links) {
                            Some(href) => {
                                let _ = write!(out, "<a href=\"{}\"><code>{}</code></a>", escape(&href), escape(&text));
                            }
                            None => {
                                let _ = write!(out, "<code>{}</code>", escape(&text));
                            }
                        }
                        i = run_end(b, c, b'`');
                        lit = i;
                    }
                    // No closing run: the backticks are text.
                    None => i = e,
                }
            }
            b'*' if !deep && s[i..].starts_with("**") && b.get(i + 2).is_some_and(|c| !c.is_ascii_whitespace()) => match cl.emphasis(s, i + 2, "**") {
                Some(c) => {
                    flush(&mut out, lit, i);
                    let _ = write!(out, "<strong>{}</strong>", inline_at(&s[i + 2..c], link, depth + 1, links));
                    i = c + 2;
                    lit = i;
                }
                None => i += 2,
            },
            b'*' if !deep && b.get(i + 1).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'`') && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) => {
                match cl.emphasis(s, i + 1, "*") {
                    Some(c) => {
                        flush(&mut out, lit, i);
                        let _ = write!(out, "<em>{}</em>", inline_at(&s[i + 1..c], link, depth + 1, links));
                        i = c + 1;
                        lit = i;
                    }
                    None => i += 1,
                }
            }
            b'[' if !deep && links => {
                // [text](url), the text without brackets of its own.
                let close = cl.next(b, i + 1, b']');
                let target = close.filter(|&c| b.get(c + 1) == Some(&b'(')).and_then(|c| cl.next(b, c + 2, b')').map(|p| (c, p)));
                match target {
                    Some((c, p)) if !s[i + 1..c].contains('[') && safe_url(&s[c + 2..p]) => {
                        flush(&mut out, lit, i);
                        let _ = write!(out, "<a href=\"{}\">{}</a>", escape(&s[c + 2..p]), inline_at(&s[i + 1..c], link, depth + 1, false));
                        i = p + 1;
                        lit = i;
                    }
                    _ => i += 1,
                }
            }
            b'<' if links => match cl.next(b, i + 1, b'>') {
                Some(c) if safe_url(&s[i + 1..c]) => {
                    flush(&mut out, lit, i);
                    let u = escape(&s[i + 1..c]);
                    let _ = write!(out, "<a href=\"{u}\">{u}</a>");
                    i = c + 1;
                    lit = i;
                }
                _ => i += 1,
            },
            _ => i += 1,
        }
    }
    flush(&mut out, lit, b.len());
    out
}

/// A document's summary: its first paragraph's first sentence, as plain
/// text (code spans without their backticks), at most about 160
/// characters.
pub fn summary(md: &str) -> String {
    #[cfg(test)]
    crate::capture::input("md", "md", md, "summary");
    let lines: Vec<&str> = md.lines().collect();
    let first = parse(&lines, 0).into_iter().find_map(|b| match b {
        Block::Para(t) => Some(t),
        _ => None,
    });
    let Some(t) = first else { return String::new() };
    let t = t.replace('\n', " ");
    let mut plain = String::new();
    let mut in_code = false;
    for (k, c) in t.char_indices() {
        match c {
            '`' => in_code = !in_code,
            '*' if !in_code => {}
            '\\' if !in_code && t[k + 1..].starts_with(|x: char| x.is_ascii_punctuation()) => {}
            c => {
                plain.push(c);
                // A sentence ends at ". " outside code.
                if !in_code && c == ' ' && plain.ends_with(". ") && !abbreviation(&plain[..plain.len() - 2]) {
                    plain.pop();
                    break;
                }
            }
        }
    }
    let plain = plain.trim().to_string();
    if plain.chars().count() > 160 {
        let cut: String = plain.chars().take(157).collect();
        let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a).to_string();
        return cut + " ...";
    }
    plain
}

/// Does `s` end with an abbreviation (`e.g`, a single letter), so that
/// the period after it doesn't end a sentence?
fn abbreviation(s: &str) -> bool {
    let w = s.rsplit(' ').next().unwrap_or("");
    w.chars().count() <= 1 || matches!(w.to_ascii_lowercase().as_str(), "e.g" | "i.e" | "etc" | "vs" | "cf")
}

// ---- Kl's colouring -------------------------------------------------------

/// The words the guide's page colours (tools/build-guide-html.py's
/// KEYWORDS), by class.
const KW: &[&str] = &[
    "fn", "let", "var", "if", "else", "while", "loop", "for", "in", "break", "continue", "return", "struct", "enum", "match", "defer", "as", "const", "use", "device", "reg",
    "at", "interrupt", "shared", "critical", "every", "wait", "until", "change", "from", "within", "ack", "box", "unsafe", "raw", "pub", "extern", "export", "impl",
    "self", "Self", "test",
];
const CONSTS: &[&str] = &["true", "false", "null", "Some", "None", "Ok", "Err"];
const TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f64", "bool", "str", "String", "dyn", "Option", "Result", // the bounds (milestone U)
    "Copy", "Clone", "PartialEq", "Eq", "PartialOrd", "Ord", "Debug", "Display", "Drop", "Formatter", // milestone I
    "From", "Into", "TryFrom", "TryInto", "Iterator", // milestone J
    "Fn", "FnMut", "FnOnce",
];
const BUILTINS: &[&str] = &["print", "eprint", "alloc", "free", "drop", "forget", "append", "panic", "take", "swap", "clone", "format", "assert", "assert_eq", "assert_ne"];
const ATTRS: &[&str] = &["R", "W", "RW", "consuming", "trigger", "shadowed", "linux", "waitable", "bit", "bits", "ms", "s"];

/// Kl source as (class, text) pieces: the class is "" for plain text, else
/// one of kw, type, num, str, com, fn, attr, dev, const (the guide's
/// `tok-` classes).
pub fn tokens(src: &str) -> Vec<(&'static str, &str)> {
    let b = src.as_bytes();
    let mut out: Vec<(&'static str, &str)> = Vec::new();
    let mut i = 0;
    let mut plain = 0;
    let is_id = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    while i < b.len() {
        let start = i;
        let class: &'static str;
        if b[i..].starts_with(b"//") {
            i = src[i..].find('\n').map_or(b.len(), |k| i + k);
            class = "com";
        } else if b[i..].starts_with(b"/*") {
            let mut depth = 0;
            while i < b.len() {
                if b[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if b[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            class = "com";
        } else if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(b.len());
            class = "str";
        } else if b[i] == b'\'' {
            // A character ('a', '\n', '\x41'), else a label ('outer).
            let rest = &src[i + 1..];
            let ch_len = if rest.starts_with("\\x") && rest.len() >= 4 && rest.as_bytes()[2].is_ascii_hexdigit() && rest.as_bytes()[3].is_ascii_hexdigit() {
                Some(4)
            } else if rest.starts_with('\\') && rest.len() >= 2 {
                rest[1..].chars().next().map(|c| 1 + c.len_utf8())
            } else {
                rest.chars().next().filter(|&c| c != '\'' && c != '\n').map(char::len_utf8)
            };
            match ch_len {
                Some(n) if rest[n..].starts_with('\'') => {
                    i += n + 2;
                    class = "str";
                }
                _ if rest.as_bytes().first().is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_') => {
                    i += 1;
                    while i < b.len() && is_id(b[i]) {
                        i += 1;
                    }
                    class = "attr";
                }
                _ => {
                    i += 1;
                    continue;
                }
            }
        } else if b[i].is_ascii_digit() && (i == 0 || !is_id(b[i - 1])) {
            while i < b.len() && is_id(b[i]) {
                i += 1;
            }
            class = "num";
        } else if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            while i < b.len() && is_id(b[i]) {
                i += 1;
            }
            let w = &src[start..i];
            let mut from = start.saturating_sub(40);
            while !src.is_char_boundary(from) {
                from += 1;
            }
            let before = &src[from..start];
            // trait is a word only before a name, derive only in `#[`
            let word_kw = match w {
                // (Not a variable's `for trait in`, `trait as u8`: the
                // milestone W review's T22.)
                "trait" => {
                    let next = src[i..].trim_start();
                    let name: String = next.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    src[i..].starts_with(|c: char| c.is_ascii_whitespace()) && next.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name != "in" && name != "as"
                }
                "derive" => before.trim_end().ends_with("#["),
                // Milestone I (build-guide-html.py's rules): `where`
                // before a predicate or at a line's end, `type` before an
                // associated type's name.
                "where" => {
                    let rest = &src[i..];
                    let line_end = rest.trim_start_matches([' ', '\t']);
                    let next = rest.trim_start();
                    let name: String = next.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    let after = next[name.len()..].trim_start();
                    // (Or a predicate on a type starting `<T as`, `[4]`,
                    // `*const`: the verification's NIT 17.)
                    let spaced = rest.starts_with(|c: char| c.is_ascii_whitespace());
                    let qualified = next.strip_prefix('<').is_some_and(|q| {
                        let q = q.trim_start();
                        q.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && q.split('>').next().is_some_and(|inner| inner.contains(" as "))
                    });
                    let array = next.strip_prefix('[').is_some_and(|q| q.trim_start_matches(|c: char| c.is_ascii_digit()).starts_with(']'));
                    // (`*T` is written without a space: `where * y` is a
                    // product.)
                    let pointer = next.strip_prefix('*').is_some_and(|q| {
                        let q = q.strip_prefix("const ").or_else(|| q.strip_prefix("raw ")).map_or(q, str::trim_start);
                        q.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    });
                    line_end.is_empty()
                        || line_end.starts_with('\n')
                        || (spaced && next.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name != "as" && name != "in" && after.starts_with([':', '<', '.']))
                        || (spaced && (qualified || array || pointer))
                }
                // Milestone J: `move` before a closure's `|`.
                "move" => src[i..].trim_start().starts_with('|'),
                "type" => {
                    let next = src[i..].trim_start();
                    let name: String = next.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    src[i..].starts_with(|c: char| c.is_ascii_whitespace()) && next.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && next[name.len()..].trim_start().starts_with([':', ';', '='])
                }
                _ => KW.contains(&w),
            };
            class = if word_kw {
                "kw"
            } else if TYPES.contains(&w) || is_int_type(w) {
                "type"
            } else if CONSTS.contains(&w) {
                "const"
            } else if BUILTINS.contains(&w) {
                "fn"
            } else if ATTRS.contains(&w) && (before.contains("reg") || before.contains("device") || before.contains("bit") || before.contains('@') || before.contains(':')) {
                "attr"
            } else if w.as_bytes()[0].is_ascii_uppercase() {
                "dev"
            } else if b.get(i) == Some(&b'(') {
                "fn"
            } else {
                ""
            };
        } else {
            // One character of plain text.
            i += src[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if class.is_empty() {
            continue;
        }
        if plain < start {
            out.push(("", &src[plain..start]));
        }
        out.push((class, &src[start..i]));
        plain = i;
    }
    if plain < b.len() {
        out.push(("", &src[plain..]));
    }
    out
}

/// `u8`, `i64`, ... and the register widths `u1`..`u64`.
fn is_int_type(w: &str) -> bool {
    let b = w.as_bytes();
    b.len() >= 2 && (b[0] == b'u' || b[0] == b'i') && w[1..].bytes().all(|c| c.is_ascii_digit())
}

/// Kl source as HTML with `tok-` spans (escaped).
pub fn highlight(src: &str) -> String {
    let mut out = String::new();
    for (class, t) in tokens(src) {
        if class.is_empty() {
            out.push_str(&escape(t));
        } else {
            let _ = write!(out, "<span class=\"tok-{class}\">{}</span>", escape(t));
        }
    }
    out
}

/// Kl source as HTML, one string per line (a span that runs over lines,
/// a block comment or a string, is closed at each line's end and opened
/// again on the next).
pub fn highlight_lines(src: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for (class, t) in tokens(src) {
        for (k, part) in t.split('\n').enumerate() {
            if k > 0 {
                lines.push(String::new());
            }
            if part.is_empty() {
                continue;
            }
            let l = lines.last_mut().unwrap();
            if class.is_empty() {
                l.push_str(&escape(part));
            } else {
                let _ = write!(l, "<span class=\"tok-{class}\">{}</span>", escape(part));
            }
        }
    }
    if src.ends_with('\n') {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod highlight_tests {
    use super::tokens;

    #[test]
    fn traits_colour_as_keywords_and_types() {
        let t = tokens("#[derive(Ord)]\ntrait Shape: Display { }\nimpl Shape for i64 {}\nlet trait = 1;");
        assert!(t.contains(&("kw", "derive")));
        assert!(t.contains(&("type", "Ord")));
        assert!(t.contains(&("kw", "trait")));
        assert!(t.contains(&("kw", "for")));
        assert!(t.contains(&("type", "Display")));
        // `trait` not before a name is plain
        assert_eq!(t.iter().filter(|(c, w)| *c == "kw" && *w == "trait").count(), 1);
    }
}
