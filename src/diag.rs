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
pub struct Source {
    /// The path as given on the command line; it appears in diagnostics and
    /// in panic messages of the compiled program.
    pub path: String,
    pub text: String,
    /// Byte offset of the start of each line.
    line_starts: Vec<usize>,
}

impl Source {
    pub fn new(path: String, text: String) -> Source {
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Source { path, text, line_starts }
    }

    /// 1-based line and column (column counted in characters) of a byte offset.
    pub fn line_col(&self, pos: u32) -> (usize, usize) {
        let mut pos = (pos as usize).min(self.text.len());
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
/// An error. (Warnings arrive with the hardware checks of K4.)
pub struct Diag {
    pub span: Span,
    pub msg: String,
    /// Secondary messages, each optionally pointing somewhere else.
    pub notes: Vec<(Option<Span>, String)>,
}

impl Diag {
    pub fn error(span: Span, msg: impl Into<String>) -> Diag {
        Diag { span, msg: msg.into(), notes: Vec::new() }
    }

    pub fn note(mut self, span: Option<Span>, msg: impl Into<String>) -> Diag {
        self.notes.push((span, msg.into()));
        self
    }

    /// Render as `file:line:col: error: msg`, the source line and a caret.
    pub fn render(&self, src: &Source) -> String {
        let mut out = String::new();
        render_one(&mut out, src, self.span, "error", &self.msg);
        for (span, note) in &self.notes {
            match span {
                Some(s) => render_one(&mut out, src, *s, "note", note),
                None => {
                    let _ = writeln!(out, "  = note: {note}");
                }
            }
        }
        out
    }
}

fn render_one(out: &mut String, src: &Source, span: Span, kind: &str, msg: &str) {
    let (line, col) = src.line_col(span.lo);
    let _ = writeln!(out, "{}:{}:{}: {}: {}", src.path, line, col, kind, msg);
    let text = src.line_text(line);
    // Underline the whole span when it stays on one line, else just its start.
    let (end_line, end_col) = src.line_col(span.hi.max(span.lo + 1) - 1);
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
    pub fn push(&mut self, d: Diag) {
        self.list.push(d);
    }

    pub fn error(&mut self, span: Span, msg: impl Into<String>) {
        self.push(Diag::error(span, msg));
    }

    pub fn has_errors(&self) -> bool {
        !self.list.is_empty()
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
        let n = self.list.len();
        if n > 0 {
            let _ = writeln!(out, "{} error{} found", n, if n == 1 { "" } else { "s" });
        }
        out
    }
}
