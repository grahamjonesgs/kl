//! Source files, spans and diagnostics.
//!
//! Every phase reports problems as [`Diag`]s carrying a byte [`Span`] into the
//! one source file. Rendering turns the span into `file:line:col`, followed by
//! the source line and a caret under the problem, like rustc and clang do.

use std::fmt::Write as _;

/// A half-open byte range `lo..hi` in the source file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub lo: u32,
    pub hi: u32,
}

impl Span {
    pub fn new(lo: usize, hi: usize) -> Span {
        Span { lo: lo as u32, hi: hi as u32 }
    }

    /// The smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span { lo: self.lo.min(other.lo), hi: self.hi.max(other.hi) }
    }
}

/// One source file with a line table for position lookups.
pub struct File {
    /// The path as given on the command line (or `lib/NAME.kl` for a
    /// library built into klc); it appears in diagnostics and in panic
    /// messages of the compiled program.
    pub path: String,
    pub text: String,
    /// Where the file starts in the position space shared by all files.
    pub base: usize,
    /// Byte offset (within the file) of the start of each line.
    line_starts: Vec<usize>,
}

/// The source files of one compilation: the program, then the libraries it
/// `use`s. Spans are positions in one space covering every file, so a span
/// alone says which file it is in.
pub struct Source {
    pub files: Vec<File>,
}

impl Source {
    pub fn new(path: String, text: String) -> Source {
        let mut s = Source { files: Vec::new() };
        s.add(path, text);
        s
    }

    /// Add a file; returns its base position (for the lexer).
    pub fn add(&mut self, path: String, text: String) -> usize {
        // One position of gap after each file, so an end-of-file span is
        // never the next file's first byte.
        let base = self.files.last().map_or(0, |f| f.base + f.text.len() + 1);
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        self.files.push(File { path, text, base, line_starts });
        base
    }

    /// The program's own file (the first).
    pub fn main_path(&self) -> &str {
        &self.files[0].path
    }

    /// The file holding position `pos`.
    pub fn file(&self, pos: u32) -> &File {
        let pos = pos as usize;
        self.files.iter().rev().find(|f| f.base <= pos).unwrap_or(&self.files[0])
    }

    /// The file, 1-based line and column (counted in characters) of a
    /// position.
    pub fn locate(&self, pos: u32) -> (&File, usize, usize) {
        let f = self.file(pos);
        let (line, col) = f.line_col(pos as usize - f.base);
        (f, line, col)
    }
}

impl File {
    /// 1-based line and column of a byte offset in this file.
    fn line_col(&self, pos: usize) -> (usize, usize) {
        let mut pos = pos.min(self.text.len());
        // A span end can fall inside a multi-byte character.
        while !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
        let line = match self.line_starts.binary_search(&pos) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.line_starts[line];
        let col = self.text[start..pos].chars().count() + 1;
        (line + 1, col)
    }

    /// The text of a 1-based line, without its newline.
    pub fn line_text(&self, line: usize) -> &str {
        let start = self.line_starts[line - 1];
        let end = self
            .line_starts
            .get(line)
            .map(|&e| e - 1)
            .unwrap_or(self.text.len());
        self.text[start..end].trim_end_matches('\r')
    }
}

#[derive(Clone, Debug)]
/// An error or a warning. Warnings are shown but don't stop compilation.
pub struct Diag {
    pub span: Span,
    pub warning: bool,
    pub msg: String,
    /// Secondary messages, each optionally pointing somewhere else.
    pub notes: Vec<(Option<Span>, String)>,
    /// Suggestions (`= help: ...`), after the notes.
    pub helps: Vec<String>,
    /// Fixes the language server offers as quick fixes (milestone L):
    /// each a title and text edits, none shown by `render`.
    pub fixes: Vec<Fix>,
    /// Where klc made it (`#[track_caller]` on the constructors and the
    /// message helpers): `klc dump-hir`'s classification of diagnostics by
    /// pass (self-hosting SH2). Never rendered. (A helper with
    /// `#[track_caller]` that panics on a klc bug, an `unwrap`, reports its
    /// caller's line in the panic message: only an internal error's text.)
    pub site: &'static std::panic::Location<'static>,
}

/// A mechanical fix of a diagnostic: replace each span (in the position
/// space of all files) by its text. An empty span inserts.
#[derive(Clone, Debug)]
pub struct Fix {
    pub title: String,
    pub edits: Vec<(Span, String)>,
    /// Where klc made it (`#[track_caller]` on `fix` and `did_you_mean`,
    /// self-hosting SH6a0): `--fixes`' and `klc dump-ide`'s site. Never
    /// shown to users.
    pub site: &'static std::panic::Location<'static>,
}

impl Diag {
    #[track_caller]
    pub fn error(span: Span, msg: impl Into<String>) -> Diag {
        Diag { span, warning: false, msg: msg.into(), notes: Vec::new(), helps: Vec::new(), fixes: Vec::new(), site: std::panic::Location::caller() }
    }

    #[track_caller]
    pub fn warning(span: Span, msg: impl Into<String>) -> Diag {
        Diag { span, warning: true, msg: msg.into(), notes: Vec::new(), helps: Vec::new(), fixes: Vec::new(), site: std::panic::Location::caller() }
    }

    pub fn note(mut self, span: Option<Span>, msg: impl Into<String>) -> Diag {
        self.notes.push((span, msg.into()));
        self
    }

    /// A suggestion, shown as `= help: ...`.
    pub fn help(mut self, msg: impl Into<String>) -> Diag {
        self.helps.push(msg.into());
        self
    }

    /// A quick fix for the language server (not rendered).
    #[track_caller]
    pub fn fix(mut self, title: impl Into<String>, edits: Vec<(Span, String)>) -> Diag {
        self.fixes.push(Fix { title: title.into(), edits, site: std::panic::Location::caller() });
        self
    }

    /// `= help: did you mean `x`?` and its fix, when one of `candidates`
    /// is close to `name` (written at `at`).
    #[track_caller]
    pub fn did_you_mean<'a>(self, name: &str, at: Span, candidates: impl IntoIterator<Item = &'a str>) -> Diag {
        match suggest(name, candidates) {
            Some(s) => self.help(format!("did you mean `{s}`?")).fix(format!("change `{name}` to `{s}`"), vec![(at, s)]),
            None => self,
        }
    }

    /// Render as `file:line:col: error: msg`, the source line and a caret.
    pub fn render(&self, src: &Source) -> String {
        let mut out = String::new();
        render_one(&mut out, src, self.span, if self.warning { "warning" } else { "error" }, &self.msg);
        for (span, note) in &self.notes {
            match span {
                Some(s) => render_one(&mut out, src, *s, "note", note),
                None => {
                    let _ = writeln!(out, "  = note: {note}");
                }
            }
        }
        for h in &self.helps {
            let _ = writeln!(out, "  = help: {h}");
        }
        out
    }
}

fn render_one(out: &mut String, src: &Source, span: Span, kind: &str, msg: &str) {
    let (file, line, col) = src.locate(span.lo);
    let _ = writeln!(out, "{}:{}:{}: {}: {}", file.path, line, col, kind, msg);
    let text = file.line_text(line);
    // Underline the whole span when it stays on one line, else just its start.
    let (_, end_line, end_col) = src.locate(span.hi.max(span.lo + 1) - 1);
    let width = if end_line == line && end_col >= col { end_col - col + 1 } else { 1 };
    let gutter = format!("{line}");
    let _ = writeln!(out, "{} | {}", gutter, text.replace('\t', " "));
    let _ = writeln!(
        out,
        "{} | {}{}",
        " ".repeat(gutter.len()),
        " ".repeat(col - 1),
        "^".repeat(width.max(1))
    );
}

/// Collects diagnostics from all phases.
#[derive(Default)]
pub struct Diags {
    pub list: Vec<Diag>,
}

impl Diags {
    pub fn push(&mut self, mut d: Diag) {
        // The prelude's items as users see them (milestone W): `$cmp.x` is
        // `cmp.x`, `$prelude.X` is `X`.
        if d.msg.contains('$') || d.notes.iter().any(|(_, n)| n.contains('$')) || d.helps.iter().any(|h| h.contains('$')) || d.fixes.iter().any(|f| f.title.contains('$') || f.edits.iter().any(|(_, t)| t.contains('$'))) {
            let fix = |s: &mut String| {
                if s.contains("$prelude.") || s.contains("$cmp.") {
                    *s = crate::modules::shown_key(s).into_owned();
                }
            };
            fix(&mut d.msg);
            d.notes.iter_mut().for_each(|(_, n)| fix(n));
            d.helps.iter_mut().for_each(fix);
            for f in &mut d.fixes {
                fix(&mut f.title);
                f.edits.iter_mut().for_each(|(_, t)| fix(t));
            }
        }
        self.list.push(d);
    }

    #[track_caller]
    pub fn error(&mut self, span: Span, msg: impl Into<String>) {
        self.push(Diag::error(span, msg));
    }

    pub fn has_errors(&self) -> bool {
        self.list.iter().any(|d| !d.warning)
    }

    /// All diagnostics in source order (each phase reports in order, but
    /// the lexer runs before the parser, and so on).
    pub fn render_all(&self, src: &Source) -> String {
        let mut out = String::new();
        let mut sorted: Vec<&Diag> = self.list.iter().collect();
        sorted.sort_by_key(|d| d.span.lo);
        for d in sorted {
            out.push_str(&d.render(src));
        }
        let n = self.list.iter().filter(|d| !d.warning).count();
        if n > 0 {
            let _ = writeln!(out, "{} error{} found", n, if n == 1 { "" } else { "s" });
        }
        out
    }
}

/// The candidate closest to a misspelled `name`, if one is close enough:
/// the edit distance (insertions, deletions, substitutions and swaps of
/// two neighbours) at most 1 for names of 3 or 4 characters, 2 up to 8,
/// else 3, and for names of 1 or 2 only a difference of case. Of equally
/// close candidates, one that differs by a swap of two neighbours (`i46`
/// for `i64`) comes first, then the first given. A candidate equal to
/// `name` is never suggested, and nothing is for a name starting with
/// `kl__` (the language server's placeholder while completing).
///
/// Linear in the candidates: one whose length differs by more than the
/// limit, or whose letters differ by more (a lower bound), is skipped
/// before the distance is computed, and the distance stops at the limit.
pub fn suggest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<String> {
    if name.starts_with("kl__") {
        return None;
    }
    let a: Vec<char> = name.chars().collect();
    let limit = match a.len() {
        0..=2 => 0,
        3..=4 => 1,
        5..=8 => 2,
        _ => 3,
    };
    let counts = letters(&a);
    let mut best: Option<(usize, bool, &str)> = None;
    let mut b: Vec<char> = Vec::new();
    for c in candidates {
        if c == name || c.is_empty() || c.starts_with("kl__") {
            continue;
        }
        b.clear();
        b.extend(c.chars());
        if b.len().abs_diff(a.len()) > limit {
            continue;
        }
        // Only the case differs: as close as can be.
        let d = if c.eq_ignore_ascii_case(name) {
            0
        } else if limit == 0 || bag_distance(&counts, &b) > limit {
            continue;
        } else {
            match distance_within(&a, &b, limit) {
                Some(d) => d,
                None => continue,
            }
        };
        let swap = is_swap(&a, &b);
        if best.is_none_or(|(bd, bs, _)| d < bd || (d == bd && swap && !bs)) {
            best = Some((d, swap, c));
        }
    }
    best.map(|(_, _, c)| c.to_string())
}

/// How often each character occurs (ASCII; others in one bucket).
fn letters(a: &[char]) -> [i32; 129] {
    let mut n = [0i32; 129];
    for &c in a {
        n[(c as usize).min(128)] += 1;
    }
    n
}

/// A lower bound of the edit distance: the larger of how many characters
/// one has that the other hasn't.
fn bag_distance(a: &[i32; 129], b: &[char]) -> usize {
    let mut d = *a;
    for &c in b {
        d[(c as usize).min(128)] -= 1;
    }
    let (plus, minus) = d.iter().fold((0i32, 0i32), |(p, m), &x| if x > 0 { (p + x, m) } else { (p, m - x) });
    plus.max(minus) as usize
}

/// `b` is `a` with two neighbours swapped.
fn is_swap(a: &[char], b: &[char]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    diff.len() == 2 && diff[1] == diff[0] + 1 && a[diff[0]] == b[diff[1]] && a[diff[1]] == b[diff[0]]
}

/// The optimal string alignment distance (Damerau-Levenshtein without
/// repeated edits of a substring) of `a` and `b`, if it is at most
/// `limit`: only the cells within `limit` of the diagonal are computed,
/// and it stops when a row has none within the limit.
fn distance_within(a: &[char], b: &[char], limit: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    let big = limit + 1;
    let w = b.len() + 1;
    let mut d = vec![big; (a.len() + 1) * w];
    for (j, x) in d.iter_mut().take(w.min(big)).enumerate() {
        *x = j;
    }
    for i in 0..=a.len().min(limit) {
        d[i * w] = i;
    }
    for i in 1..=a.len() {
        let lo = i.saturating_sub(limit).max(1);
        let hi = (i + limit).min(b.len());
        let mut row_min = if i <= limit { i } else { big };
        for j in lo..=hi {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[(i - 1) * w + j] + 1).min(d[i * w + j - 1] + 1).min(d[(i - 1) * w + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[(i - 2) * w + j - 2] + 1);
            }
            d[i * w + j] = v.min(big);
            row_min = row_min.min(d[i * w + j]);
        }
        if row_min > limit {
            return None;
        }
    }
    let r = d[a.len() * w + b.len()];
    (r <= limit).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions() {
        assert_eq!(suggest("cuont", ["count", "other"]), Some("count".into()));
        assert_eq!(suggest("i46", ["i16", "i64", "u64"]), Some("i64".into()), "a swap comes first");
        assert_eq!(suggest("xz", ["xy"]), None, "two letters: only case");
        assert_eq!(suggest("XY", ["xy"]), Some("xy".into()));
        assert_eq!(suggest("z", ["d"]), None);
        assert_eq!(suggest("abcd", ["abxy"]), None);
        assert_eq!(suggest("parse_itn", ["parse_int", "parse"]), Some("parse_int".into()));
        assert_eq!(suggest("abcdefghijk", ["abcdefghijkxyzw"]), None, "four inserted: over the limit of 3");
        assert_eq!(suggest("abcdefghijk", ["abcdefghijkxyz"]), Some("abcdefghijkxyz".into()));
        // The band and the early exit agree with the full distance.
        for (x, y, want) in [("kitten", "sittin", Some(2)), ("kitten", "sitting", None), ("ab", "ba", Some(1)), ("abc", "ca", None), ("flaw", "lawn", Some(2))] {
            let (a, b): (Vec<char>, Vec<char>) = (x.chars().collect(), y.chars().collect());
            assert_eq!(distance_within(&a, &b, 2), want, "{x} {y}");
        }
    }
}
