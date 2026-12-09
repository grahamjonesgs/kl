//! The lexer: source text to tokens.
//!
//! Hand-written. On a bad character or a malformed literal it reports an
//! error and keeps going, so one typo doesn't hide later problems.

use crate::diag::{Diags, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    Ident(String),
    /// An integer literal. The value is kept wider than any Kl type so the
    /// checker can report "out of range for u8" instead of a silent wrap.
    Int(u128),
    /// A float literal (milestone N): `1.5`, `1e-3`, `2.5E10`, with `_`
    /// separators; the f64's bits (correctly rounded, so the token is Eq).
    Float(u64),
    /// A character literal such as `'A'`: one byte.
    Char(u8),
    /// A string literal, escapes already processed.
    Str(Vec<u8>),
    /// A loop label such as `'outer` (the name without the quote).
    Label(String),

    // Keywords.
    Fn,
    Let,
    Var,
    If,
    Else,
    While,
    Loop,
    For,
    In,
    Break,
    Continue,
    Return,
    Struct,
    As,
    True,
    False,
    Defer,
    Null,
    Const,
    Enum,
    Match,
    Box,
    Unsafe,

    // Punctuation.
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Colon,
    Dot,
    DotDot,
    /// `..=`, an inclusive range.
    DotDotEq,
    /// `...`, the variadic part of an `extern fn`'s parameters (milestone
    /// Q2: `extern fn printf(fmt: *const u8, ...) -> i32;`).
    DotDotDot,
    Arrow,
    /// `=>`, between a match arm's pattern and its body.
    FatArrow,
    /// `@`, before a register's offset in a `device` block.
    At,
    /// `#`, of an attribute `#[repr(packed)]` (milestone H).
    Hash,
    /// `?` (milestone O).
    Question,
    Eq,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Amp,
    Pipe,
    Caret,
    Bang,
    AndAnd,
    OrOr,
    Shl,
    Shr,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,

    /// A character that can't start a token. The lexer has reported it;
    /// the parser stops at it without another message.
    Error,
    Eof,
}

impl Tok {
    /// How the token is shown in "expected X, found Y" messages.
    pub fn describe(&self) -> String {
        match self {
            Tok::Ident(s) => format!("identifier `{s}`"),
            Tok::Int(_) => "integer literal".into(),
            Tok::Float(_) => "float literal".into(),
            Tok::Char(_) => "character literal".into(),
            Tok::Str(_) => "string literal".into(),
            Tok::Label(l) => format!("label `'{l}`"),
            Tok::Eof => "end of file".into(),
            Tok::Error => "an invalid character".into(),
            t => format!("`{}`", t.text()),
        }
    }

    fn text(&self) -> &'static str {
        match self {
            Tok::Fn => "fn",
            Tok::Let => "let",
            Tok::Var => "var",
            Tok::If => "if",
            Tok::Else => "else",
            Tok::While => "while",
            Tok::Loop => "loop",
            Tok::For => "for",
            Tok::In => "in",
            Tok::Break => "break",
            Tok::Continue => "continue",
            Tok::Return => "return",
            Tok::Struct => "struct",
            Tok::As => "as",
            Tok::True => "true",
            Tok::False => "false",
            Tok::Defer => "defer",
            Tok::Null => "null",
            Tok::Const => "const",
            Tok::Enum => "enum",
            Tok::Match => "match",
            Tok::Box => "box",
            Tok::Unsafe => "unsafe",
            Tok::LParen => "(",
            Tok::RParen => ")",
            Tok::LBrace => "{",
            Tok::RBrace => "}",
            Tok::LBracket => "[",
            Tok::RBracket => "]",
            Tok::Comma => ",",
            Tok::Semi => ";",
            Tok::Colon => ":",
            Tok::Dot => ".",
            Tok::DotDot => "..",
            Tok::DotDotEq => "..=",
            Tok::DotDotDot => "...",
            Tok::Arrow => "->",
            Tok::FatArrow => "=>",
            Tok::At => "@",
            Tok::Hash => "#",
            Tok::Question => "?",
            Tok::Eq => "=",
            Tok::EqEq => "==",
            Tok::Ne => "!=",
            Tok::Lt => "<",
            Tok::Le => "<=",
            Tok::Gt => ">",
            Tok::Ge => ">=",
            Tok::Plus => "+",
            Tok::Minus => "-",
            Tok::Star => "*",
            Tok::Slash => "/",
            Tok::Percent => "%",
            Tok::Amp => "&",
            Tok::Pipe => "|",
            Tok::Caret => "^",
            Tok::Bang => "!",
            Tok::AndAnd => "&&",
            Tok::OrOr => "||",
            Tok::Shl => "<<",
            Tok::Shr => ">>",
            Tok::PlusEq => "+=",
            Tok::MinusEq => "-=",
            Tok::StarEq => "*=",
            Tok::SlashEq => "/=",
            Tok::PercentEq => "%=",
            Tok::AmpEq => "&=",
            Tok::PipeEq => "|=",
            Tok::CaretEq => "^=",
            Tok::ShlEq => "<<=",
            Tok::ShrEq => ">>=",
            Tok::Ident(_) | Tok::Int(_) | Tok::Float(_) | Tok::Char(_) | Tok::Str(_) | Tok::Label(_) | Tok::Error | Tok::Eof => "",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

fn keyword(s: &str) -> Option<Tok> {
    Some(match s {
        "fn" => Tok::Fn,
        "let" => Tok::Let,
        "var" => Tok::Var,
        "if" => Tok::If,
        "else" => Tok::Else,
        "while" => Tok::While,
        "loop" => Tok::Loop,
        "for" => Tok::For,
        "in" => Tok::In,
        "break" => Tok::Break,
        "continue" => Tok::Continue,
        "return" => Tok::Return,
        "struct" => Tok::Struct,
        "as" => Tok::As,
        "true" => Tok::True,
        "false" => Tok::False,
        "defer" => Tok::Defer,
        "null" => Tok::Null,
        "const" => Tok::Const,
        "enum" => Tok::Enum,
        "match" => Tok::Match,
        "box" => Tok::Box,
        "unsafe" => Tok::Unsafe,
        _ => return None,
    })
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    /// The file's base position (diag::Source), added to every span.
    base: usize,
    diags: &'a mut Diags,
}

/// Tokenize a whole file that starts at position `base` (diag::Source::add).
/// The result always ends with `Tok::Eof`.
pub fn lex(text: &str, base: usize, diags: &mut Diags) -> Vec<Token> {
    let mut lx = Lexer { src: text.as_bytes(), pos: 0, base, diags };
    let mut out = Vec::new();
    loop {
        lx.skip_trivia();
        let start = lx.pos;
        let Some(c) = lx.peek(0) else {
            out.push(Token { tok: Tok::Eof, span: Span::new(base + start, base + start) });
            return out;
        };
        let tok = lx.token(c);
        out.push(Token { tok, span: Span::new(base + start, base + lx.pos) });
    }
}

impl Lexer<'_> {
    fn peek(&self, k: usize) -> Option<u8> {
        self.src.get(self.pos + k).copied()
    }

    /// The character starting at byte `i`, '?' at the end or inside a
    /// character. Reads at most 4 bytes: decoding the rest of the file
    /// each time made many unknown escapes quadratic (KF1's built review,
    /// NIT 1).
    fn char_at(&self, i: usize) -> char {
        let b = &self.src[i.min(self.src.len())..(i + 4).min(self.src.len())];
        let ok = match std::str::from_utf8(b) {
            Ok(t) => t,
            Err(e) => std::str::from_utf8(&b[..e.valid_up_to()]).unwrap_or(""),
        };
        ok.chars().next().unwrap_or('?')
    }

    fn err(&mut self, lo: usize, hi: usize, msg: impl Into<String>) {
        self.diags.error(Span::new(self.base + lo, self.base + hi), msg);
    }

    /// Skip whitespace and comments (`//` and nestable `/* */`).
    fn skip_trivia(&mut self) {
        loop {
            match (self.peek(0), self.peek(1)) {
                (Some(c), _) if c.is_ascii_whitespace() => self.pos += 1,
                (Some(b'/'), Some(b'/')) => {
                    while let Some(c) = self.peek(0) {
                        if c == b'\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                (Some(b'/'), Some(b'*')) => {
                    let start = self.pos;
                    self.pos += 2;
                    let mut depth = 1;
                    while depth > 0 {
                        match (self.peek(0), self.peek(1)) {
                            (None, _) => {
                                self.err(start, start + 2, "unterminated block comment");
                                return;
                            }
                            (Some(b'*'), Some(b'/')) => {
                                depth -= 1;
                                self.pos += 2;
                            }
                            (Some(b'/'), Some(b'*')) => {
                                depth += 1;
                                self.pos += 2;
                            }
                            _ => self.pos += 1,
                        }
                    }
                }
                _ => return,
            }
        }
    }

    /// Lex one token starting with byte `c`. A byte that can't start a token
    /// is reported and becomes `Tok::Error`.
    fn token(&mut self, c: u8) -> Tok {
        let start = self.pos;
        if c.is_ascii_alphabetic() || c == b'_' {
            while matches!(self.peek(0), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
                self.pos += 1;
            }
            let s = std::str::from_utf8(&self.src[start..self.pos]).unwrap();
            return keyword(s).unwrap_or_else(|| Tok::Ident(s.to_string()));
        }
        if c.is_ascii_digit() {
            return self.number();
        }
        if c == b'\'' {
            if let Some(l) = self.label() {
                return l;
            }
            return self.char_lit();
        }
        if c == b'"' {
            return self.str_lit();
        }
        // Punctuation: longest match first.
        let three = [self.peek(0), self.peek(1), self.peek(2)];
        let (tok, len) = match three {
            [Some(b'<'), Some(b'<'), Some(b'=')] => (Tok::ShlEq, 3),
            [Some(b'>'), Some(b'>'), Some(b'=')] => (Tok::ShrEq, 3),
            [Some(b'.'), Some(b'.'), Some(b'=')] => (Tok::DotDotEq, 3),
            [Some(b'.'), Some(b'.'), Some(b'.')] => (Tok::DotDotDot, 3),
            [Some(b'.'), Some(b'.'), _] => (Tok::DotDot, 2),
            [Some(b'-'), Some(b'>'), _] => (Tok::Arrow, 2),
            [Some(b'='), Some(b'='), _] => (Tok::EqEq, 2),
            [Some(b'='), Some(b'>'), _] => (Tok::FatArrow, 2),
            [Some(b'!'), Some(b'='), _] => (Tok::Ne, 2),
            [Some(b'<'), Some(b'='), _] => (Tok::Le, 2),
            [Some(b'>'), Some(b'='), _] => (Tok::Ge, 2),
            [Some(b'<'), Some(b'<'), _] => (Tok::Shl, 2),
            [Some(b'>'), Some(b'>'), _] => (Tok::Shr, 2),
            [Some(b'&'), Some(b'&'), _] => (Tok::AndAnd, 2),
            [Some(b'|'), Some(b'|'), _] => (Tok::OrOr, 2),
            [Some(b'+'), Some(b'='), _] => (Tok::PlusEq, 2),
            [Some(b'-'), Some(b'='), _] => (Tok::MinusEq, 2),
            [Some(b'*'), Some(b'='), _] => (Tok::StarEq, 2),
            [Some(b'/'), Some(b'='), _] => (Tok::SlashEq, 2),
            [Some(b'%'), Some(b'='), _] => (Tok::PercentEq, 2),
            [Some(b'&'), Some(b'='), _] => (Tok::AmpEq, 2),
            [Some(b'|'), Some(b'='), _] => (Tok::PipeEq, 2),
            [Some(b'^'), Some(b'='), _] => (Tok::CaretEq, 2),
            [Some(b'('), ..] => (Tok::LParen, 1),
            [Some(b')'), ..] => (Tok::RParen, 1),
            [Some(b'{'), ..] => (Tok::LBrace, 1),
            [Some(b'}'), ..] => (Tok::RBrace, 1),
            [Some(b'['), ..] => (Tok::LBracket, 1),
            [Some(b']'), ..] => (Tok::RBracket, 1),
            [Some(b','), ..] => (Tok::Comma, 1),
            [Some(b';'), ..] => (Tok::Semi, 1),
            [Some(b':'), ..] => (Tok::Colon, 1),
            [Some(b'.'), ..] => (Tok::Dot, 1),
            [Some(b'='), ..] => (Tok::Eq, 1),
            [Some(b'<'), ..] => (Tok::Lt, 1),
            [Some(b'>'), ..] => (Tok::Gt, 1),
            [Some(b'+'), ..] => (Tok::Plus, 1),
            [Some(b'-'), ..] => (Tok::Minus, 1),
            [Some(b'*'), ..] => (Tok::Star, 1),
            [Some(b'/'), ..] => (Tok::Slash, 1),
            [Some(b'%'), ..] => (Tok::Percent, 1),
            [Some(b'&'), ..] => (Tok::Amp, 1),
            [Some(b'|'), ..] => (Tok::Pipe, 1),
            [Some(b'^'), ..] => (Tok::Caret, 1),
            [Some(b'@'), ..] => (Tok::At, 1),
            [Some(b'#'), ..] => (Tok::Hash, 1),
            [Some(b'?'), ..] => (Tok::Question, 1),
            [Some(b'!'), ..] => (Tok::Bang, 1),
            _ => {
                // Skip a whole UTF-8 character so the message shows it intact.
                let ch = self.char_at(start);
                self.pos += ch.len_utf8();
                self.err(start, self.pos, format!("unexpected character `{ch}`"));
                return Tok::Error;
            }
        };
        self.pos += len;
        tok
    }

    /// Integer literal: decimal, `0x`, `0b` or `0o`, with `_` separators;
    /// or a float literal (milestone N), decimal with a fraction and/or an
    /// exponent (`float`).
    fn number(&mut self) -> Tok {
        let start = self.pos;
        if let Some(end) = self.float_end() {
            return self.float(start, end);
        }
        let radix = match (self.peek(0), self.peek(1)) {
            (Some(b'0'), Some(b'x' | b'X')) => 16,
            (Some(b'0'), Some(b'b' | b'B')) => 2,
            (Some(b'0'), Some(b'o' | b'O')) => 8,
            _ => 10,
        };
        if radix != 10 {
            self.pos += 2;
        }
        let mut value: u128 = 0;
        let mut digits = 0;
        let mut overflow = false;
        let mut bad = None;
        while let Some(c) = self.peek(0) {
            if c == b'_' {
                self.pos += 1;
                continue;
            }
            if !c.is_ascii_alphanumeric() {
                break;
            }
            match (c as char).to_digit(radix) {
                Some(d) => {
                    digits += 1;
                    match value.checked_mul(radix as u128).and_then(|v| v.checked_add(d as u128)) {
                        Some(v) => value = v,
                        None => overflow = true,
                    }
                }
                None => {
                    bad.get_or_insert(self.pos);
                }
            }
            self.pos += 1;
        }
        if let Some(p) = bad {
            self.err(p, p + 1, format!("invalid digit for a base {radix} literal"));
        } else if digits == 0 {
            self.err(start, self.pos, "integer literal has no digits");
        } else if overflow || value > u64::MAX as u128 {
            self.err(start, self.pos, "integer literal is too large (more than 64 bits)");
            // Reported once; 0 keeps the checker from complaining again.
            return Tok::Int(0);
        }
        Tok::Int(value)
    }

    /// Where a float literal starting here ends, if this is one (milestone
    /// N): decimal digits (and `_`), then `.` and a digit, or `e`/`E` with an
    /// optional sign and a digit, or both, as Rust writes them (`1.5`, `1e5`,
    /// `2.5e-3`, `1_000.0`). Not `1.` (a method call or a range may follow),
    /// and not after a lone `.`: `t.0.1` is a tuple's field of a field.
    fn float_end(&self) -> Option<usize> {
        let src = self.src;
        let start = self.pos;
        if start >= 1 && src[start - 1] == b'.' && !(start >= 2 && src[start - 2] == b'.') {
            return None;
        }
        if src[start] == b'0' && matches!(src.get(start + 1), Some(b'x' | b'X' | b'b' | b'B' | b'o' | b'O')) {
            return None;
        }
        let digits = |mut i: usize| {
            while matches!(src.get(i), Some(c) if c.is_ascii_digit() || *c == b'_') {
                i += 1;
            }
            i
        };
        let mut i = digits(start);
        let mut float = false;
        if src.get(i) == Some(&b'.') && matches!(src.get(i + 1), Some(c) if c.is_ascii_digit()) {
            i = digits(i + 1);
            float = true;
        }
        if matches!(src.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(src.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            // `_` may come before the exponent's digits (as in Rust).
            while src.get(j) == Some(&b'_') {
                j += 1;
            }
            if matches!(src.get(j), Some(c) if c.is_ascii_digit()) {
                i = digits(j);
                float = true;
            }
        }
        float.then_some(i)
    }

    /// The float literal at `start..end` (`float_end`), correctly rounded
    /// (Rust's own parsing). Letters or digits right after it are an
    /// error, as in an integer literal.
    fn float(&mut self, start: usize, end: usize) -> Tok {
        self.pos = end;
        let text: String = self.src[start..end].iter().filter(|&&c| c != b'_').map(|&c| c as char).collect();
        if matches!(self.peek(0), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
            let at = self.pos;
            while matches!(self.peek(0), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
                self.pos += 1;
            }
            self.err(at, self.pos, "unexpected characters after a float literal (Kl has no literal suffixes: `2.0` is an f64)");
            return Tok::Float(0);
        }
        let v: f64 = text.parse().unwrap_or(0.0);
        if v.is_infinite() {
            self.err(start, end, "float literal is too large for f64 (its largest is about 1.8e308; `f64.INFINITY` is infinity)");
            return Tok::Float(0);
        }
        Tok::Float(v.to_bits())
    }

    /// One escape sequence after a backslash, for char and string literals.
    fn escape(&mut self) -> u8 {
        let at = self.pos;
        self.pos += 1; // the backslash
        let Some(c) = self.peek(0) else {
            self.err(at, self.pos, "unterminated escape sequence");
            return 0;
        };
        self.pos += 1;
        match c {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'0' => 0,
            b'\\' => b'\\',
            b'\'' => b'\'',
            b'"' => b'"',
            b'x' => {
                let h = |c: Option<u8>| c.and_then(|c| (c as char).to_digit(16));
                match (h(self.peek(0)), h(self.peek(1))) {
                    (Some(a), Some(b)) => {
                        self.pos += 2;
                        (a * 16 + b) as u8
                    }
                    _ => {
                        self.err(at, self.pos, "`\\x` needs two hex digits");
                        0
                    }
                }
            }
            _ => {
                // The whole character: a non-ASCII one's first byte was
                // shown as Latin-1 (`\é` as `\Ã`), and lexing went on inside
                // it (KF1).
                let ch = self.char_at(at + 1);
                self.pos = at + 1 + ch.len_utf8();
                self.err(at, self.pos, format!("unknown escape `\\{ch}`"));
                0
            }
        }
    }

    /// A label: `'` and a name that isn't followed by a closing `'` (as in
    /// Rust, `'a'` is a character and `'a` a label).
    fn label(&mut self) -> Option<Tok> {
        let start = self.pos + 1;
        if !matches!(self.src.get(start), Some(c) if c.is_ascii_alphabetic() || *c == b'_') {
            return None;
        }
        let mut end = start;
        while matches!(self.src.get(end), Some(c) if c.is_ascii_alphanumeric() || *c == b'_') {
            end += 1;
        }
        if self.src.get(end) == Some(&b'\'') {
            return None;
        }
        self.pos = end;
        Some(Tok::Label(std::str::from_utf8(&self.src[start..end]).unwrap().to_string()))
    }

    fn char_lit(&mut self) -> Tok {
        let start = self.pos;
        self.pos += 1;
        let value = match self.peek(0) {
            Some(b'\\') => self.escape(),
            Some(b'\'') => {
                self.pos += 1;
                self.err(start, self.pos, "empty character literal");
                return Tok::Char(0);
            }
            Some(b'\n') | None => {
                self.err(start, self.pos, "unterminated character literal");
                return Tok::Char(0);
            }
            Some(c) => {
                if c >= 0x80 {
                    // Characters are bytes; a multi-byte UTF-8 char doesn't fit.
                    self.pos += self.char_at(self.pos).len_utf8();
                    self.err(start, self.pos, "character literal must be one byte (ASCII)");
                    0
                } else {
                    self.pos += 1;
                    c
                }
            }
        };
        if self.peek(0) == Some(b'\'') {
            self.pos += 1;
            return Tok::Char(value);
        }
        // More than one character: skip to the closing quote on this line,
        // if there is one, so lexing resumes after the literal.
        let rest = &self.src[self.pos..];
        let line_end = rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
        match rest[..line_end].iter().position(|&c| c == b'\'') {
            Some(q) => {
                self.pos += q + 1;
                self.err(start, self.pos, "a character literal holds one byte (use a string for more)");
            }
            None => self.err(start, self.pos, "unterminated character literal"),
        }
        Tok::Char(value)
    }

    fn str_lit(&mut self) -> Tok {
        let start = self.pos;
        self.pos += 1;
        let mut bytes = Vec::new();
        loop {
            match self.peek(0) {
                None => {
                    self.err(start, start + 1, "unterminated string literal");
                    break;
                }
                Some(b'"') => {
                    self.pos += 1;
                    break;
                }
                Some(b'\\') => bytes.push(self.escape()),
                Some(c) => {
                    bytes.push(c);
                    self.pos += 1;
                }
            }
        }
        Tok::Str(bytes)
    }
}
