//! `klc fmt` (milestone Z): Kl's formatter, gofmt's way.
//!
//! The formatter works on tokens, never on the syntax tree: it re-emits the
//! lexer's tokens, each spelt exactly as written, with canonical spaces
//! between them and canonical indentation, keeping the author's line breaks
//! and every comment. The parser is run only to refuse files with syntax
//! errors and to say what a few tokens are (parser::Role: a prefix `-`, the
//! `<` of type arguments, ...), which spelling alone can't.
//!
//! What it changes (KL_LANGUAGE_PLAN.md §17, the guide's chapter 19):
//! - indentation: 4 spaces per level (`Layout::indents`): a line inside an
//!   open bracket is one level in from the bracket's line, and a
//!   statement's continuation lines one more;
//! - spaces between two tokens on a line (`tok_space`);
//! - blank lines: at most one in a row, none at the start or end of a
//!   block (after a line ending with an opening bracket, before a line
//!   starting with a closing one), none at the start or end of the file;
//! - a `{` that starts a line goes to the end of the line before
//!   (`Layout::join_braces`), unless that line ends with a comment, `;`,
//!   `,`, `{`, `}`, `(` or `[`;
//! - white space ending a line goes (but inside a comment or a string
//!   literal), CR LF becomes LF (but inside a string literal, whose bytes
//!   are its value), and the file ends with exactly one newline.
//!
//! What it keeps: every line break between tokens (but the two above), the
//! text of every token, comments where they are (a trailing comment's
//! column when the author aligned it, `Layout::spaces`), and the text of
//! strings and comments, byte for byte (but a comment's CR LF).
//!
//! The safety net (`check`): the output is lexed again, and its tokens
//! (kind and text) and comments (CR LF as LF) must be the input's, in
//! order; if not, nothing is written and the caller gets `Error::Internal`.
//! Formatting is idempotent. The tests (fmt_tests.rs) check both over every
//! .kl file in the repository and over mutated inputs.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::diag::{Diags, Source};
use crate::lexer::{self, Tok};
use crate::parser::{self, Role};

/// Spaces per indentation level.
const INDENT: usize = 4;
/// Columns a tab advances to (a multiple of), when columns are measured.
const TAB: usize = 4;

#[derive(Debug)]
pub enum Error {
    /// The text doesn't lex or parse: the diagnostics, rendered. Nothing is
    /// formatted.
    Syntax(String),
    /// The formatter's output failed its own check (a bug in klc): what
    /// differed. Nothing is formatted.
    Internal(String),
}

impl Error {
    pub fn message(&self) -> &str {
        match self {
            Error::Syntax(m) | Error::Internal(m) => m,
        }
    }
}

/// Format a Kl file's text. `path` names it in diagnostics.
pub fn format(src: &str, path: &str) -> Result<String, Error> {
    let mut diags = Diags::default();
    let toks = lexer::lex(src, 0, &mut diags);
    if !diags.has_errors() {
        let (_, roles) = parser::parse_with_roles(toks.clone(), &mut diags);
        if !diags.has_errors() {
            let out = Layout::new(src, &toks, &roles)?.emit();
            check(src, &out)?;
            return Ok(out);
        }
    }
    let src = Source::new(path.to_string(), src.to_string());
    Err(Error::Syntax(diags.render_all(&src)))
}

// ---- pieces: tokens and comments --------------------------------------

/// A token or a comment of the input, in order.
struct Piece {
    /// The token, or None for a comment.
    tok: Option<Tok>,
    role: Role,
    /// A line comment (`//`), which ends its line.
    line_comment: bool,
    /// What is written: a token's text as it is, a comment's with CR LF
    /// as LF (`comment_text`).
    text: String,
    /// Line breaks between the piece before and this one in the input.
    breaks: usize,
    /// The input's columns where it starts and ends (tabs to multiples of
    /// TAB), each on its own line.
    col: usize,
    end_col: usize,
    /// The indentation of the input line it starts on, when that line
    /// starts outside any token or comment.
    line_indent: Option<usize>,
    /// Moved to the line before by `join_braces`: its column says nothing.
    joined: bool,
}

impl Piece {
    fn is(&self, t: &Tok) -> bool {
        self.tok.as_ref() == Some(t)
    }

    fn is_open(&self) -> bool {
        matches!(self.tok, Some(Tok::LParen | Tok::LBracket | Tok::LBrace))
    }

    fn is_close(&self) -> bool {
        matches!(self.tok, Some(Tok::RParen | Tok::RBracket | Tok::RBrace))
    }
}

/// The column after `text` written from column `col`.
fn advance(col: usize, text: &str) -> usize {
    let mut c = col;
    for ch in text.chars() {
        match ch {
            '\n' => c = 0,
            '\t' => c = (c / TAB + 1) * TAB,
            _ => c += 1,
        }
    }
    c
}

/// The column of byte `off` of `src`.
fn column(src: &str, off: usize) -> usize {
    let start = src[..off].rfind('\n').map_or(0, |i| i + 1);
    advance(0, &src[start..off])
}

/// A comment's text as compared and written: as it is, but with CR LF as
/// LF (and no CR ending a line comment). Its trailing white space stays:
/// it can matter (the test suite's `// out:` lines).
fn comment_text(c: &str) -> String {
    c.replace("\r\n", "\n").trim_end_matches('\r').to_string()
}

/// Where the block comment starting at `p` (at `/*`) ends: after its `*/`,
/// nested comments included (the lexer's rule), or at the end of `b`.
fn block_comment_end(b: &[u8], mut p: usize) -> usize {
    p += 2;
    let mut depth = 1;
    while depth > 0 && p < b.len() {
        if b[p] == b'*' && b.get(p + 1) == Some(&b'/') {
            depth -= 1;
            p += 2;
        } else if b[p] == b'/' && b.get(p + 1) == Some(&b'*') {
            depth += 1;
            p += 2;
        } else {
            p += 1;
        }
    }
    p.min(b.len())
}

/// The comments in a gap between tokens (white space and comments only, as
/// the lexer left it): (start, end, line breaks before it), and the line
/// breaks after the last one, and the offsets of the gap's line breaks.
fn gap_comments(src: &str, lo: usize, hi: usize, breaks: &mut Vec<usize>) -> (Vec<(usize, usize, usize)>, usize) {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut nl = 0;
    let mut p = lo;
    while p < hi {
        if b[p] == b'\n' {
            nl += 1;
            breaks.push(p);
            p += 1;
        } else if b[p] == b'/' && b.get(p + 1) == Some(&b'/') {
            let e = src[p..hi].find('\n').map_or(hi, |i| p + i);
            out.push((p, e, nl));
            nl = 0;
            p = e;
        } else if b[p] == b'/' && b.get(p + 1) == Some(&b'*') {
            let e = block_comment_end(b, p).min(hi);
            out.push((p, e, nl));
            nl = 0;
            p = e;
        } else {
            p += 1;
        }
    }
    (out, nl)
}

/// One token or comment of a text, for `check`: a token's kind and text, or
/// a comment's text.
#[derive(PartialEq, Debug)]
enum Elem {
    Tok(Tok, String),
    Comment(String),
}

/// The tokens and comments of `text`, in order; Err if it doesn't lex.
fn elems(text: &str) -> Result<Vec<Elem>, String> {
    let mut diags = Diags::default();
    let toks = lexer::lex(text, 0, &mut diags);
    if diags.has_errors() {
        let src = Source::new("<formatted>".into(), text.to_string());
        return Err(diags.render_all(&src));
    }
    let mut out = Vec::new();
    let mut pos = 0;
    let mut breaks = Vec::new();
    for t in &toks {
        let (lo, hi) = (t.span.lo as usize, t.span.hi as usize);
        for (a, b, _) in gap_comments(text, pos, lo, &mut breaks).0 {
            out.push(Elem::Comment(comment_text(&text[a..b])));
        }
        if t.tok == Tok::Eof {
            break;
        }
        out.push(Elem::Tok(t.tok.clone(), text[lo..hi].to_string()));
        pos = hi;
    }
    Ok(out)
}

/// The safety net: `out` must have `src`'s tokens and comments.
fn check(src: &str, out: &str) -> Result<(), Error> {
    let a = elems(src).map_err(Error::Syntax)?;
    let b = elems(out).map_err(|e| Error::Internal(format!("the formatted text doesn't lex:\n{e}")))?;
    if a == b {
        return Ok(());
    }
    let i = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    Err(Error::Internal(format!(
        "the formatted text would change the tokens or comments (item {i}: {:?} became {:?})",
        a.get(i),
        b.get(i)
    )))
}

/// Do the tokens and comments of `a` and `b` agree? (For partial
/// formatting: the language server's range formatting.)
pub fn same_tokens(a: &str, b: &str) -> bool {
    matches!((elems(a), elems(b)), (Ok(x), Ok(y)) if x == y)
}

// ---- layout ----------------------------------------------------------

/// One output line: its pieces, and the blank lines before it in the input.
struct Line {
    items: Vec<usize>,
    blank: usize,
}

struct Layout {
    pieces: Vec<Piece>,
    lines: Vec<Line>,
    /// For each bracket piece, its partner.
    mate: Vec<usize>,
    /// For each piece, its line.
    line_of: Vec<usize>,
    /// Braces written without spaces inside: `use m.{a, b}`.
    tight: Vec<bool>,
    /// Each line's indentation level.
    indent: Vec<usize>,
}

/// Words after which a `{` on a later line belongs to their construct: the
/// `{` is indented from the line of the nearest one (`while a &&\n    b {`
/// has its body one level in from `while`).
fn block_word(t: &Tok) -> bool {
    match t {
        Tok::If | Tok::Else | Tok::While | Tok::For | Tok::Loop | Tok::Match | Tok::Unsafe | Tok::Defer | Tok::Fn | Tok::Struct | Tok::Enum => true,
        Tok::Ident(w) => matches!(w.as_str(), "impl" | "device" | "critical" | "every" | "interrupt"),
        _ => false,
    }
}

impl Layout {
    fn new(src: &str, toks: &[lexer::Token], roles: &[Role]) -> Result<Layout, Error> {
        // The pieces, and the input's line breaks outside them.
        let mut pieces = Vec::new();
        let mut breaks = Vec::new();
        let mut pos = 0;
        for (i, t) in toks.iter().enumerate() {
            let (lo, hi) = (t.span.lo as usize, t.span.hi as usize);
            let (comments, nl) = gap_comments(src, pos, lo, &mut breaks);
            for (a, b, n) in comments {
                pieces.push(Piece {
                    tok: None,
                    role: Role::None,
                    line_comment: src[a..].starts_with("//"),
                    text: comment_text(&src[a..b]),
                    breaks: n,
                    col: 0,
                    end_col: 0,
                    line_indent: None,
                    joined: false,
                });
                set_cols(src, pieces.last_mut().unwrap(), a, b, &breaks);
            }
            if t.tok == Tok::Eof {
                break;
            }
            pieces.push(Piece {
                tok: Some(t.tok.clone()),
                role: roles.get(i).copied().unwrap_or_default(),
                line_comment: false,
                text: src[lo..hi].to_string(),
                breaks: nl,
                col: 0,
                end_col: 0,
                line_indent: None,
                joined: false,
            });
            set_cols(src, pieces.last_mut().unwrap(), lo, hi, &breaks);
            pos = hi;
        }
        // Brackets' partners.
        let mut mate = vec![usize::MAX; pieces.len()];
        let mut stack = Vec::new();
        for (k, p) in pieces.iter().enumerate() {
            if p.is_open() {
                stack.push(k);
            } else if p.is_close() {
                let Some(o) = stack.pop() else {
                    return Err(Error::Internal("unbalanced brackets".into()));
                };
                mate[o] = k;
                mate[k] = o;
            }
        }
        if !stack.is_empty() {
            return Err(Error::Internal("unbalanced brackets".into()));
        }
        let mut tight = vec![false; pieces.len()];
        let mut prev_tok: Option<usize> = None;
        for k in 0..pieces.len() {
            if pieces[k].tok.is_none() {
                continue;
            }
            if pieces[k].is(&Tok::LBrace) && prev_tok.is_some_and(|j| pieces[j].is(&Tok::Dot)) {
                tight[k] = true;
                tight[mate[k]] = true;
            }
            prev_tok = Some(k);
        }

        // Lines.
        let mut lines: Vec<Line> = Vec::new();
        for (k, p) in pieces.iter().enumerate() {
            match lines.last_mut() {
                Some(l) if p.breaks == 0 => l.items.push(k),
                _ => lines.push(Line { items: vec![k], blank: p.breaks.saturating_sub(1) }),
            }
        }
        let mut layout = Layout { pieces, lines, mate, line_of: Vec::new(), tight, indent: Vec::new() };
        layout.join_braces();
        layout.line_of = vec![0; layout.pieces.len()];
        for (li, l) in layout.lines.iter().enumerate() {
            for &k in &l.items {
                layout.line_of[k] = li;
            }
        }
        layout.indents();
        Ok(layout)
    }

    /// A line starting with `{` joins the line before, if that ends with a
    /// token that can't end a statement or an element.
    fn join_braces(&mut self) {
        let lines = std::mem::take(&mut self.lines);
        for l in lines {
            let first = &self.pieces[l.items[0]];
            if first.is(&Tok::LBrace)
                && let Some(prev) = self.lines.last_mut()
            {
                let last = &self.pieces[*prev.items.last().unwrap()];
                if last.tok.is_some() && !matches!(last.tok, Some(Tok::Semi | Tok::Comma | Tok::LBrace | Tok::RBrace | Tok::LParen | Tok::LBracket)) {
                    self.pieces[l.items[0]].joined = true;
                    prev.items.extend(l.items);
                    continue;
                }
            }
            self.lines.push(l);
        }
    }

    /// Each line's indentation level. Each open bracket remembers a level:
    /// a `(` or `[` its line's, a `{` the line of the nearest word of its
    /// construct (`block_word`) in the same statement, else its own line's.
    /// A line inside it is one level deeper, a line starting with its
    /// partner at that level. Directly in braces (or at the top), a line
    /// continuing a statement (the last line with tokens didn't end with
    /// `;`, `,`, `{` or `}`) is one level deeper still, unless it starts
    /// with `{`.
    fn indents(&mut self) {
        // (piece, level, is a brace)
        let mut open: Vec<(usize, usize, bool)> = Vec::new();
        let mut last_tok: Option<Tok> = None;
        self.indent = vec![0; self.lines.len()];
        for li in 0..self.lines.len() {
            let first = &self.pieces[self.lines[li].items[0]];
            let level = if first.is_close() {
                open.last().map_or(0, |o| o.1)
            } else {
                let base = open.last().map_or(0, |o| o.1 + 1);
                let in_braces = open.last().is_none_or(|o| o.2);
                let cont = in_braces
                    && !first.is(&Tok::LBrace)
                    && last_tok.as_ref().is_some_and(|t| !matches!(t, Tok::Semi | Tok::Comma | Tok::LBrace | Tok::RBrace));
                base + cont as usize
            };
            self.indent[li] = level;
            for idx in 0..self.lines[li].items.len() {
                let k = self.lines[li].items[idx];
                let Some(t) = self.pieces[k].tok.clone() else { continue };
                match t {
                    Tok::LParen | Tok::LBracket => open.push((k, level, false)),
                    Tok::LBrace => {
                        let l = self.brace_level(k);
                        open.push((k, l, true));
                    }
                    Tok::RParen | Tok::RBracket | Tok::RBrace => {
                        open.pop();
                    }
                    _ => {}
                }
                last_tok = Some(t);
            }
        }
    }

    /// The level a `{` remembers (see `indents`).
    fn brace_level(&self, k: usize) -> usize {
        let mut j = k;
        while j > 0 {
            j -= 1;
            let Some(t) = &self.pieces[j].tok else { continue };
            match t {
                Tok::RParen | Tok::RBracket => j = self.mate[j],
                Tok::RBrace | Tok::LParen | Tok::LBracket | Tok::LBrace | Tok::Semi | Tok::Comma | Tok::FatArrow => break,
                t if block_word(t) => return self.indent[self.line_of[j]],
                _ => {}
            }
        }
        self.indent[self.line_of[k]]
    }

    /// Spaces between pieces `a` and `b` on one line, by the rules alone.
    fn space(&self, a: usize, b: usize) -> usize {
        let (pa, pb) = (&self.pieces[a], &self.pieces[b]);
        match (&pa.tok, &pb.tok) {
            (Some(ta), Some(tb)) => {
                let n = tok_space(ta, pa.role, self.tight[a], tb, pb.role, self.tight[b]);
                // Never glue two tokens into a different one (`> >`, `& &x`).
                if n == 0 && !joinable(&pa.text, ta, &pb.text, tb) { 1 } else { n }
            }
            (Some(ta), None) => {
                let tight_open = matches!(ta, Tok::LParen | Tok::LBracket) || (*ta == Tok::LBrace && self.tight[a]);
                usize::from(!(tight_open && !pb.line_comment))
            }
            (None, Some(tb)) => {
                let closes = matches!(tb, Tok::RParen | Tok::RBracket | Tok::Comma | Tok::Semi | Tok::Dot | Tok::Question) || (*tb == Tok::RBrace && self.tight[b]);
                usize::from(!closes)
            }
            (None, None) => 1,
        }
    }

    /// Spaces before piece `b` (after `a`) on line `li`, from column `col`:
    /// the rules' count, except where the author aligned: a comment ending
    /// the line, or a register declaration's token, that had two or more
    /// spaces before it keeps its column (moved with the line's change of
    /// indentation), if that leaves two or more spaces. (So the result is
    /// two or more only when it came from the input's alignment, and
    /// formatting again gives the same.)
    fn spaces(&self, a: usize, b: usize, li: usize, col: usize, last: bool) -> usize {
        let n = self.space(a, b);
        let (pa, pb) = (&self.pieces[a], &self.pieces[b]);
        let reg = |r: Role| matches!(r, Role::Reg | Role::RegColon);
        let alignable = (pb.tok.is_none() && last) || (n == 1 && pa.tok.is_some() && pb.tok.is_some() && reg(pa.role) && reg(pb.role));
        if !alignable || pb.breaks > 0 || pb.joined || pb.col < pa.end_col + 2 {
            return n;
        }
        let delta = pb.line_indent.map_or(0, |i| (self.indent[li] * INDENT) as isize - i as isize);
        let gap = pb.col as isize + delta - col as isize;
        if gap >= 2 && gap > n as isize { gap as usize } else { n }
    }

    /// The formatted text.
    fn emit(&self) -> String {
        let mut out = String::new();
        for (li, line) in self.lines.iter().enumerate() {
            let first = &self.pieces[line.items[0]];
            let mut blank = if li == 0 { 0 } else { line.blank.min(1) };
            if first.is_close() {
                blank = 0;
            }
            if li > 0 {
                let prev = &self.lines[li - 1];
                if prev.items.iter().rev().find(|&&k| self.pieces[k].tok.is_some()).is_some_and(|&k| self.pieces[k].is_open()) {
                    blank = 0;
                }
            }
            for _ in 0..blank {
                out.push('\n');
            }
            let ind = self.indent[li] * INDENT;
            out.extend(std::iter::repeat_n(' ', ind));
            let mut col = ind;
            for (idx, &k) in line.items.iter().enumerate() {
                if idx > 0 {
                    let n = self.spaces(line.items[idx - 1], k, li, col, idx + 1 == line.items.len());
                    out.extend(std::iter::repeat_n(' ', n));
                    col += n;
                }
                let text = &self.pieces[k].text;
                out.push_str(text);
                col = advance(col, text);
            }
            out.push('\n');
        }
        out
    }
}

/// Record a piece's input columns.
fn set_cols(src: &str, p: &mut Piece, lo: usize, hi: usize, breaks: &[usize]) {
    p.col = column(src, lo);
    p.end_col = column(src, hi);
    // The indentation of the line it starts on, if that line starts in a gap
    // (`breaks` holds every line break in a gap before `lo`).
    let ls = src[..lo].rfind('\n').map_or(0, |i| i + 1);
    if ls == 0 || breaks.binary_search(&(ls - 1)).is_ok() {
        let first = src.len() - src[ls..].trim_start_matches([' ', '\t', '\r']).len();
        p.line_indent = Some(column(src, first));
    }
}

/// Spaces between two tokens by the rules (0 or 1).
fn tok_space(a: &Tok, ra: Role, tight_a: bool, b: &Tok, rb: Role, tight_b: bool) -> usize {
    use Tok::*;
    if matches!(b, Comma | Semi) || matches!(a, LParen | LBracket) || matches!(b, RParen | RBracket) {
        return 0;
    }
    if *b == RBrace {
        return usize::from(!(*a == LBrace || tight_b));
    }
    if *a == LBrace {
        return usize::from(!tight_a);
    }
    if matches!(b, Dot | Question) || *a == Dot {
        return 0;
    }
    if *b == Colon {
        return usize::from(rb == Role::RegColon);
    }
    if matches!(a, DotDot | DotDotEq) || matches!(b, DotDot | DotDotEq) {
        return 0;
    }
    if matches!(ra, Role::Unary | Role::TypeStar | Role::TypeClose | Role::AngleOpen) || matches!(rb, Role::AngleOpen | Role::AngleClose) {
        return 0;
    }
    let word = ra == Role::Word;
    if rb == Role::Postfix {
        return 0;
    }
    if *b == LParen {
        // A call, or `fn(...)` (a function type).
        return usize::from(!((matches!(a, Ident(_) | RParen | RBracket | Question | Fn) && !word) || ra == Role::AngleClose));
    }
    if *b == LBracket {
        // Indexing.
        return usize::from(!(matches!(a, Ident(_) | RParen | RBracket | Question | Str(_)) && !word));
    }
    1
}

/// Do `a` and `b` written together lex as these two tokens again?
fn joinable(at: &str, a: &Tok, bt: &str, b: &Tok) -> bool {
    let both = format!("{at}{bt}");
    let mut diags = Diags::default();
    let t = lexer::lex(&both, 0, &mut diags);
    !diags.has_errors() && t.len() == 3 && t[0].tok == *a && t[1].tok == *b && t[0].span.hi as usize == at.len()
}

// ---- diffs -----------------------------------------------------------

/// A text's lines, each with its `\n` (the last may have none).
pub fn lines_of(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Op {
    Same,
    Del,
    Ins,
}

/// The longest difference the minimal diff is searched for; beyond it the
/// middle is one change.
const DIFF_LIMIT: usize = 2000;

/// The edit script from `a` to `b` (Myers's algorithm, after the common
/// start and end).
fn diff_ops(a: &[&str], b: &[&str]) -> Vec<Op> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut ops = vec![Op::Same; pre];
    match myers(ma, mb) {
        Some(m) => ops.extend(m),
        None => {
            ops.extend(std::iter::repeat_n(Op::Del, ma.len()));
            ops.extend(std::iter::repeat_n(Op::Ins, mb.len()));
        }
    }
    ops.extend(std::iter::repeat_n(Op::Same, suf));
    ops
}

fn myers(a: &[&str], b: &[&str]) -> Option<Vec<Op>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m) as usize;
    let off = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    // trace[d] = v[-d..=d] before step d.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'outer: for d in 0..=max as isize {
        if d as usize > DIFF_LIMIT {
            return None;
        }
        trace.push(v[(off - d) as usize..=(off + d) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let mut x = if k == -d || (k != d && v[(off + k - 1) as usize] < v[(off + k + 1) as usize]) {
                v[(off + k + 1) as usize]
            } else {
                v[(off + k - 1) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[(off + k) as usize] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'outer;
            }
            k += 2;
        }
    }
    let dmax = found?;
    // Walk back.
    let mut ops = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..=dmax).rev() {
        let vd = &trace[d as usize];
        let get = |k: isize| vd[(k + d) as usize];
        let k = x - y;
        if d == 0 {
            while x > 0 && y > 0 {
                ops.push(Op::Same);
                x -= 1;
                y -= 1;
            }
            break;
        }
        let prev_k = if k == -d || (k != d && get(k - 1) < get(k + 1)) { k + 1 } else { k - 1 };
        let prev_x = get(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            ops.push(Op::Same);
            x -= 1;
            y -= 1;
        }
        if prev_k == k + 1 {
            ops.push(Op::Ins);
        } else {
            ops.push(Op::Del);
        }
        x = prev_x;
        y = prev_y;
    }
    ops.reverse();
    Some(ops)
}

/// The changes from `a` to `b` by lines: (first line of `a`, lines of `a`
/// replaced, first line of `b`, lines of `b` put there).
pub fn hunks(a: &[&str], b: &[&str]) -> Vec<(usize, usize, usize, usize)> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let ops = diff_ops(a, b);
    let mut k = 0;
    while k < ops.len() {
        if ops[k] == Op::Same {
            i += 1;
            j += 1;
            k += 1;
            continue;
        }
        let (si, sj) = (i, j);
        while k < ops.len() && ops[k] != Op::Same {
            match ops[k] {
                Op::Del => i += 1,
                _ => j += 1,
            }
            k += 1;
        }
        out.push((si, i - si, sj, j - sj));
    }
    out
}

/// A unified diff (3 lines of context) from `old` to `new`, both named
/// `name`; empty when they are the same.
pub fn unified_diff(old: &str, new: &str, name: &str) -> String {
    let (a, b) = (lines_of(old), lines_of(new));
    let ops = diff_ops(&a, &b);
    if ops.iter().all(|o| *o == Op::Same) {
        return String::new();
    }
    // Each op's line numbers.
    let mut at = Vec::with_capacity(ops.len());
    let (mut i, mut j) = (0, 0);
    for o in &ops {
        at.push((i, j));
        match o {
            Op::Same => {
                i += 1;
                j += 1;
            }
            Op::Del => i += 1,
            Op::Ins => j += 1,
        }
    }
    let mut out = format!("--- {name}\n+++ {name} (formatted)\n");
    let ctx = 3;
    let mut k = 0;
    while k < ops.len() {
        if ops[k] == Op::Same {
            k += 1;
            continue;
        }
        // A hunk from k - ctx to the end of the last change followed by
        // fewer than 2 * ctx unchanged lines.
        let start = k.saturating_sub(ctx);
        let mut end = k;
        loop {
            while end < ops.len() && ops[end] != Op::Same {
                end += 1;
            }
            let same = ops[end..].iter().take_while(|o| **o == Op::Same).count();
            if end + same < ops.len() && same <= 2 * ctx {
                end += same;
                continue;
            }
            end = (end + ctx.min(same)).min(ops.len());
            break;
        }
        let (ai, bj) = at[start];
        let na = ops[start..end].iter().filter(|o| **o != Op::Ins).count();
        let nb = ops[start..end].iter().filter(|o| **o != Op::Del).count();
        let r = |s: usize, n: usize| if n == 0 { format!("{s},0") } else if n == 1 { format!("{}", s + 1) } else { format!("{},{n}", s + 1) };
        out.push_str(&format!("@@ -{} +{} @@\n", r(ai, na), r(bj, nb)));
        for idx in start..end {
            let (x, y) = at[idx];
            let (mark, line) = match ops[idx] {
                Op::Same => (' ', a[x]),
                Op::Del => ('-', a[x]),
                Op::Ins => ('+', b[y]),
            };
            out.push(mark);
            out.push_str(line);
            if !line.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
        k = end;
    }
    out
}

// ---- the command -----------------------------------------------------

pub const USAGE: &str = "\
usage: klc fmt [--check | --diff] PATH...
       klc fmt --stdin

  Formats Kl files in Kl's one style: 4-space indentation, canonical spaces
  and blank lines, the author's line breaks and comments kept. PATH is a
  file, or a directory: its .kl files, recursively (not hidden directories
  or cache directories such as Cargo's target/).
  (no option)  rewrite each file that changes, in place
  --check      change nothing; list the files that would change, and exit
               with 1 if any would
  --diff       change nothing; show what would change as a unified diff,
               and exit with 1 if anything would
  --stdin      format standard input to standard output
  A file with syntax errors is left as it is, with the errors shown, and
  klc fmt exits with 1.
";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("klc fmt: {msg}\n{USAGE}");
    ExitCode::from(2)
}

/// `klc fmt ARGS`.
pub fn main(args: &[String]) -> ExitCode {
    let (mut check, mut diff, mut stdin) = (false, false, false);
    let mut paths = Vec::new();
    for a in args {
        match a.as_str() {
            "--check" => check = true,
            "--diff" => diff = true,
            "--stdin" => stdin = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            s if s.starts_with('-') => return usage_error(&format!("unknown option `{s}`")),
            s => paths.push(PathBuf::from(s)),
        }
    }
    if stdin {
        if check || diff || !paths.is_empty() {
            return usage_error("--stdin takes no files, --check or --diff");
        }
        let mut text = Vec::new();
        if let Err(e) = std::io::Read::read_to_end(&mut std::io::stdin(), &mut text) {
            eprintln!("klc fmt: can't read standard input: {e}");
            return ExitCode::from(1);
        }
        let Ok(text) = String::from_utf8(text) else {
            eprintln!("klc fmt: standard input isn't UTF-8 text");
            return ExitCode::from(1);
        };
        return match format(&text, "<stdin>") {
            Ok(out) => {
                use std::io::Write;
                let mut o = std::io::stdout().lock();
                if o.write_all(out.as_bytes()).and_then(|_| o.flush()).is_err() {
                    return ExitCode::from(1);
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                report(&e, "<stdin>");
                ExitCode::from(1)
            }
        };
    }
    if paths.is_empty() {
        return usage_error("no files given (or --stdin)");
    }
    if check && diff {
        return usage_error("--check and --diff don't go together");
    }
    let mut files = Vec::new();
    for p in &paths {
        match std::fs::metadata(p) {
            Ok(m) if m.is_dir() => walk(p, &mut files),
            Ok(_) => files.push(p.clone()),
            Err(e) => {
                eprintln!("klc fmt: {}: {e}", p.display());
                return ExitCode::from(1);
            }
        }
    }
    let mut failed = false;
    let mut changed = false;
    for f in &files {
        let name = f.display().to_string();
        let text = match std::fs::read(f).map(String::from_utf8) {
            Ok(Ok(t)) => t,
            Ok(Err(_)) => {
                eprintln!("klc fmt: {name}: not UTF-8 text");
                failed = true;
                continue;
            }
            Err(e) => {
                eprintln!("klc fmt: {name}: {e}");
                failed = true;
                continue;
            }
        };
        let out = match format(&text, &name) {
            Ok(o) => o,
            Err(e) => {
                report(&e, &name);
                failed = true;
                continue;
            }
        };
        if out == text {
            continue;
        }
        changed = true;
        if check {
            println!("{name}");
        } else if diff {
            print!("{}", unified_diff(&text, &out, &name));
        } else if let Err(e) = write_atomically(f, &out) {
            eprintln!("klc fmt: {name}: can't write: {e}");
            failed = true;
        }
    }
    if failed || ((check || diff) && changed) { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn report(e: &Error, name: &str) {
    match e {
        Error::Syntax(m) => eprint!("klc fmt: {name} has syntax errors; it is left as it is\n{m}"),
        Error::Internal(m) => eprintln!("klc fmt: internal error: {name} is left as it is, since formatting it went wrong (a bug in klc fmt, please report it): {m}"),
    }
}

/// A directory's .kl files, recursively, sorted; not hidden directories,
/// cache directories (with a CACHEDIR.TAG, as Cargo's target/) or
/// symbolic links.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if dir.join("CACHEDIR.TAG").exists() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        eprintln!("klc fmt: can't read the directory {}", dir.display());
        return;
    };
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() || name.starts_with('.') {
            continue;
        }
        if ft.is_dir() {
            walk(&p, out);
        } else if ft.is_file() && name.ends_with(".kl") {
            out.push(p);
        }
    }
}

/// Write `text` to `path` through a temporary file next to it, renamed
/// over it, with the file's permissions.
fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.klc-fmt-{}.tmp", std::process::id()));
    let r = (|| {
        std::fs::write(&tmp, text)?;
        if let Ok(m) = std::fs::metadata(path) {
            std::fs::set_permissions(&tmp, m.permissions())?;
        }
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

#[cfg(test)]
#[path = "fmt_tests.rs"]
mod tests;
