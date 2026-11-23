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
}

impl Diag {
    pub fn error(span: Span, msg: impl Into<String>) -> Diag {
        Diag { span, warning: false, msg: msg.into(), notes: Vec::new(), helps: Vec::new() }
    }

    pub fn warning(span: Span, msg: impl Into<String>) -> Diag {
        Diag { span, warning: true, msg: msg.into(), notes: Vec::new(), helps: Vec::new() }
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
    pub fn push(&mut self, d: Diag) {
        self.list.push(d);
    }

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
