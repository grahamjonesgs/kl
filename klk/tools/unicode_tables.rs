// Generates klk/unicode.kl from Rust's own char tables (SH6's design §3.3, m3): the
// predicates and the lowercase mapping klc's tools use, so klc-tools answers as klc does.
//   rustc -O klk/tools/unicode_tables.rs -o /tmp/u && /tmp/u > klk/unicode.kl
// Rerun it when the toolchain that builds klc changes (its Unicode version decides).
use std::fmt::Write;

fn chars() -> impl Iterator<Item = char> {
    (0u32..=0x10FFFF).filter_map(char::from_u32)
}

/// The code points where `f` holds, as inclusive ranges (surrogates bridged when both sides hold).
fn ranges(f: impl Fn(char) -> bool) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for c in chars() {
        if !f(c) {
            continue;
        }
        let cp = c as u32;
        match out.last_mut() {
            Some((_, hi)) if *hi + 1 == cp || (*hi == 0xD7FF && cp == 0xE000) => *hi = cp,
            _ => out.push((cp, cp)),
        }
    }
    out
}

fn table(out: &mut String, name: &str, doc: &str, rs: &[(u32, u32)]) {
    writeln!(out, "/// {doc}: ranges `lo, hi` (inclusive), in order.").unwrap();
    writeln!(out, "let {name}: [{}]u32 = [", rs.len() * 2).unwrap();
    let flat: Vec<String> = rs.iter().flat_map(|(a, b)| [format!("{a:#x}"), format!("{b:#x}")]).collect();
    for row in flat.chunks(12) {
        writeln!(out, "    {},", row.join(", ")).unwrap();
    }
    writeln!(out, "];\n").unwrap();
}

/// Is `c` cased and is it case-ignorable, as `str::to_lowercase`'s final-sigma rule sees it
/// (Rust doesn't expose either property, so they are read off its behaviour: a char both cased
/// and case-ignorable acts as case-ignorable in both places the rule looks).
fn sigma_props(c: char) -> (bool, bool) {
    let after = format!("A\u{3a3}{c}").to_lowercase();
    let before = format!("A{c}\u{3a3}").to_lowercase();
    let cased = after.contains('\u{3c3}');
    let ign = before.ends_with('\u{3c2}') && !cased;
    (cased, ign)
}

/// `s` as a Kl string literal: non-ASCII bytes, quotes and backslashes as `\xNN`.
fn kl_str(s: &str) -> String {
    let mut o = String::from("\"");
    for b in s.bytes() {
        if b >= 0x80 || b == b'"' || b == b'\\' || b < 0x20 {
            write!(o, "\\x{b:02x}").unwrap();
        } else {
            o.push(b as char);
        }
    }
    o.push('"');
    o
}

fn main() {
    let mut out = String::new();
    out.push_str(
        "//! Unicode for the language server: Rust's `char::is_whitespace`, `is_control` and
//! `is_alphanumeric`, `str::trim` and its kin, and `str::to_lowercase` (with its
//! final-sigma rule), on UTF-8 text: a `str` is bytes, and a char is its code point
//! as a `u32`.
//!
//! Stage: support for the language server only (lsp.kl, lsp_*.kl, super.kl; tools.kl's
//! tests); neither the compiler nor the formatter uses it. The text given is valid UTF-8
//! (klc's are Rust `str`s).
//!
//! Generated, don't edit: by klk/tools/unicode_tables.rs from the char tables of rustc
//! 1.99.1, the toolchain that builds klc (rerun it when that changes,
//! `rustc -O klk/tools/unicode_tables.rs -o /tmp/u && /tmp/u > klk/unicode.kl`).

",
    );
    let ws = ranges(char::is_whitespace);
    let alnum = ranges(char::is_alphanumeric);
    let cased = ranges(|c| sigma_props(c).0);
    let ign = ranges(|c| sigma_props(c).1);
    table(&mut out, "WHITESPACE", "`char::is_whitespace` (White_Space)", &ws);
    table(&mut out, "ALPHANUMERIC", "`char::is_alphanumeric` (Alphabetic, or Nd, Nl, No)", &alnum);
    table(&mut out, "CASED", "Cased, as `str::to_lowercase`'s final sigma sees it", &cased);
    table(&mut out, "CASE_IGNORABLE", "Case_Ignorable (and not cased), as the final sigma sees it", &ign);
    // The lowercase mapping: runs `lo, hi, step, delta` (each `lo + k * step` up to `hi` maps to
    // itself plus `delta`), for the chars whose `to_lowercase` is one other char; the chars it maps
    // to more than one are listed apart.
    let mut runs: Vec<(u32, u32, u32, i64)> = Vec::new();
    let mut multi: Vec<(u32, Vec<u32>)> = Vec::new();
    for c in chars() {
        let l: Vec<char> = c.to_lowercase().collect();
        if l.len() > 1 {
            multi.push((c as u32, l.iter().map(|&x| x as u32).collect()));
            continue;
        }
        if l[0] == c {
            continue;
        }
        let (cp, d) = (c as u32, l[0] as i64 - c as i64);
        match runs.last_mut() {
            Some((lo, hi, step, delta)) if *delta == d && (*hi == *lo && cp - *hi <= 2 || cp - *hi == *step) => {
                if *hi == *lo {
                    *step = cp - *hi;
                }
                *hi = cp;
                let _ = lo;
            }
            _ => runs.push((cp, cp, 1, d)),
        }
    }
    writeln!(out, "/// `char::to_lowercase` where it is one other char: runs `lo, hi, step, delta` (each").unwrap();
    writeln!(out, "/// `lo + k * step` up to `hi` maps to itself plus `delta`), in order.").unwrap();
    writeln!(out, "let LOWER: [{}]i64 = [", runs.len() * 4).unwrap();
    for row in runs.chunks(3) {
        let r: Vec<String> = row.iter().map(|(a, b, s, d)| format!("{a:#x}, {b:#x}, {s}, {d}")).collect();
        writeln!(out, "    {},", r.join(", ")).unwrap();
    }
    writeln!(out, "];\n").unwrap();
    assert!(multi.len() == 1 && multi[0].0 == 0x130 && multi[0].1 == vec![0x69, 0x307], "{:?}", multi);
    out.push_str(
        r#"/// Is `cp` in the sorted inclusive ranges `t` (`lo, hi` pairs)?
fn in_ranges(t: []const u32, cp: u32) -> bool {
    var lo = 0;
    var hi = t.len / 2;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if t[2 * mid + 1] < cp {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo < t.len / 2 && t[2 * lo] <= cp
}

/// How many bytes the UTF-8 sequence starting with `b` has (1 for a byte that can't start one).
pub fn seq_len(b: u8) -> i64 {
    if b < 0xc0 {
        1
    } else if b < 0xe0 {
        2
    } else if b < 0xf0 {
        3
    } else {
        4
    }
}

/// The char starting at byte `i` of `s`.
pub fn char_at(s: str, i: i64) -> u32 {
    let b = s[i] as u32;
    let n = seq_len(s[i]);
    if n == 1 || i + n > s.len {
        return b;
    }
    var cp = if n == 2 { b & 0x1f } else if n == 3 { b & 0x0f } else { b & 0x07 };
    for k in 1..n {
        cp = (cp << 6) | ((s[i + k] as u32) & 0x3f);
    }
    cp
}

/// The start of the char that ends at byte `i` of `s` (its bytes are `[result, i)`).
pub fn char_before(s: str, i: i64) -> i64 {
    var j = i - 1;
    while j > 0 && s[j] >= 0x80 && s[j] < 0xc0 {
        j -= 1;
    }
    j
}

/// Appends `cp` as UTF-8.
pub fn push_char(out: *String, cp: u32) {
    var b: [4]u8 = [0; 4];
    var n = 0;
    if cp < 0x80 {
        b[0] = cp as u8;
        n = 1;
    } else if cp < 0x800 {
        b[0] = (0xc0 | (cp >> 6)) as u8;
        b[1] = (0x80 | (cp & 0x3f)) as u8;
        n = 2;
    } else if cp < 0x10000 {
        b[0] = (0xe0 | (cp >> 12)) as u8;
        b[1] = (0x80 | ((cp >> 6) & 0x3f)) as u8;
        b[2] = (0x80 | (cp & 0x3f)) as u8;
        n = 3;
    } else {
        b[0] = (0xf0 | (cp >> 18)) as u8;
        b[1] = (0x80 | ((cp >> 12) & 0x3f)) as u8;
        b[2] = (0x80 | ((cp >> 6) & 0x3f)) as u8;
        b[3] = (0x80 | (cp & 0x3f)) as u8;
        n = 4;
    }
    append(out, b[0..n] as str);
}

/// `char::is_whitespace`.
pub fn is_whitespace(cp: u32) -> bool {
    if cp < 0x80 {
        return cp == 0x20 || (cp >= 9 && cp <= 13);
    }
    in_ranges(WHITESPACE[..], cp)
}

/// `char::is_control` (Cc).
pub fn is_control(cp: u32) -> bool {
    cp < 0x20 || (cp >= 0x7f && cp < 0xa0)
}

/// `char::is_alphanumeric`.
pub fn is_alphanumeric(cp: u32) -> bool {
    if cp < 0x80 {
        return (cp >= 0x30 && cp <= 0x39) || (cp >= 0x41 && cp <= 0x5a) || (cp >= 0x61 && cp <= 0x7a);
    }
    in_ranges(ALPHANUMERIC[..], cp)
}

/// The length of the whitespace char starting at byte `i` of `s`, or 0 (none, or the end).
pub fn ws_at(s: str, i: i64) -> i64 {
    if i >= s.len {
        return 0;
    }
    if s[i] < 0x80 {
        return if is_whitespace(s[i] as u32) { 1 } else { 0 };
    }
    if is_whitespace(char_at(s, i)) { seq_len(s[i]) } else { 0 }
}

/// `str::trim_start`.
pub fn trim_start(s: str) -> str {
    var i = 0;
    loop {
        let n = ws_at(s, i);
        if n == 0 {
            break;
        }
        i += n;
    }
    s[i..]
}

/// `str::trim_end`.
pub fn trim_end(s: str) -> str {
    var e = s.len;
    while e > 0 {
        let j = char_before(s, e);
        if !is_whitespace(char_at(s, j)) {
            break;
        }
        e = j;
    }
    s[..e]
}

/// `str::trim`.
pub fn trim(s: str) -> str {
    trim_end(trim_start(s))
}

/// Appends `char::to_lowercase(cp)`.
pub fn push_lower(out: *String, cp: u32) {
    if cp < 0x80 {
        if cp >= 0x41 && cp <= 0x5a {
            push_char(out, cp + 32);
        } else {
            push_char(out, cp);
        }
        return;
    }
    if cp == 0x130 {
        push_char(out, 0x69);
        push_char(out, 0x307);
        return;
    }
    let c = cp as i64;
    var lo = 0;
    var hi = LOWER.len / 4;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if LOWER[4 * mid + 1] < c {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo < LOWER.len / 4 && LOWER[4 * lo] <= c && (c - LOWER[4 * lo]) % LOWER[4 * lo + 2] == 0 {
        push_char(out, (c + LOWER[4 * lo + 3]) as u32);
    } else {
        push_char(out, cp);
    }
}

/// Is the char at byte `i` of `s` the start of a cased char, after the case-ignorable ones
/// (`str::to_lowercase`'s `case_ignorable_then_cased`), going forwards from `i`?
fn cased_after(s: str, i0: i64) -> bool {
    var i = i0;
    while i < s.len {
        let cp = char_at(s, i);
        if !in_ranges(CASE_IGNORABLE[..], cp) {
            return in_ranges(CASED[..], cp);
        }
        i += seq_len(s[i]);
    }
    false
}

/// The same going backwards from the char ending at byte `e`.
fn cased_before(s: str, e0: i64) -> bool {
    var e = e0;
    while e > 0 {
        let j = char_before(s, e);
        let cp = char_at(s, j);
        if !in_ranges(CASE_IGNORABLE[..], cp) {
            return in_ranges(CASED[..], cp);
        }
        e = j;
    }
    false
}

/// `str::to_lowercase`: each char's `to_lowercase`, but a capital sigma that ends a word (cased
/// before it, not after) is the final sigma.
pub fn to_lowercase(s: str) -> String {
    var out: String = [];
    var i = 0;
    while i < s.len {
        let n = seq_len(s[i]);
        if s[i] < 0x80 {
            push_lower(&out, s[i] as u32);
        } else {
            let cp = char_at(s, i);
            if cp == 0x3a3 {
                let fin = cased_before(s, i) && !cased_after(s, i + n);
                push_char(&out, if fin { 0x3c2 } else { 0x3c3 });
            } else {
                push_lower(&out, cp);
            }
        }
        i += n;
    }
    out
}

"#,
    );
    // Tests: Rust's answers on a sample of chars and texts.
    out.push_str("test fn rust_agrees() {\n");
    let sample: Vec<u32> = vec![0x20, 0x9, 0x85, 0xa0, 0x1680, 0x2000, 0x2028, 0x202f, 0x3000, 0xfeff, 0x41, 0xe9, 0x301, 0x3a3, 0x130, 0x1e9e, 0x2160, 0x10400, 0x1f600, 0x7f, 0x9f, 0x660, 0xbd];
    for cp in sample {
        let c = char::from_u32(cp).unwrap();
        writeln!(out, "    assert_eq(is_whitespace({cp:#x}), {});", c.is_whitespace()).unwrap();
        writeln!(out, "    assert_eq(is_control({cp:#x}), {});", c.is_control()).unwrap();
        writeln!(out, "    assert_eq(is_alphanumeric({cp:#x}), {});", c.is_alphanumeric()).unwrap();
    }
    for t in ["ΣΑΣ", "ὈΔΥΣΣΕΎΣ", "AΣ.", "A'Σ", "Σ", "İSTANBUL", "ǅ", "ẞ Straße", "ⅫⅪ", "𐐀𐐁", "ÀÉÎ ŒÆ"] {
        writeln!(out, "    assert_eq(to_lowercase({}), {});", kl_str(t), kl_str(&t.to_lowercase())).unwrap();
    }
    for t in ["  a b \u{a0}", "\u{2028}x\u{3000}", "\u{85}", "é\u{301} "] {
        writeln!(out, "    assert_eq(trim({}), {});", kl_str(t), kl_str(t.trim())).unwrap();
        writeln!(out, "    assert_eq(trim_start({}), {});", kl_str(t), kl_str(t.trim_start())).unwrap();
        writeln!(out, "    assert_eq(trim_end({}), {});", kl_str(t), kl_str(t.trim_end())).unwrap();
    }
    out.push_str("}\n");
    print!("{out}");
}
