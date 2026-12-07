//! Milestone J's library (plan §30.6, §30.7) and milestone E's (plan
//! §35.8): the names of what they add to types main already has, and the
//! regions of lib/prelude.kl, lib/iter.kl and lib/slice.kl that hold them,
//! loaded only for a program whose own files name one of them (JD14,
//! ED15, ED29).
//!
//! The regions are marked by comment lines, `//# closures` (J's) or `//#
//! collect` (E's) and `//# end`, so the files are ordinary Kl to `klc
//! fmt`, `klc doc` and the language server. A region left out is blanked:
//! each of its bytes but the line ends becomes a space, so every byte
//! offset (and line) of the file stays as it is. E's code uses J's, so E's
//! names load both. Correctness doesn't depend on the scan: a program that
//! names none of these can't call them, and `for`, `append` and the
//! built-in rules never do. `KLC_NO_J_LIBS=1` (hidden) blanks them all
//! regardless, for measuring their cost (plan §30.7).

/// `Iterator`'s methods that take a function (plan §30.6.2): the 9 lazy
/// adapters, then the 12 consumers. They are found after every method main
/// finds (§30.6.1).
pub const ITER_METHODS: [&str; 21] = [
    "map", "filter", "filter_map", "take_while", "skip_while", "map_while", "inspect", "flat_map", "scan", "for_each", "fold", "reduce", "any", "all", "find", "find_map", "position", "max_by_key", "min_by_key", "max_by", "min_by",
];

/// The lazy adapters among them (they keep their function), with the type
/// each makes (lib/iter.kl).
pub const ADAPTERS: [(&str, &str); 9] = [
    ("map", "Map"),
    ("filter", "Filter"),
    ("filter_map", "FilterMap"),
    ("take_while", "TakeWhile"),
    ("skip_while", "SkipWhile"),
    ("map_while", "MapWhile"),
    ("inspect", "Inspect"),
    ("flat_map", "FlatMap"),
    ("scan", "Scan"),
];

/// `Iterator`'s methods of J that take `var self` (they stop early and
/// leave the rest): on a temporary iterator, the temporary is a hidden
/// `var` (Rust's `&mut self` of a temporary).
pub const VAR_SELF: [&str; 5] = ["any", "all", "find", "find_map", "position"];

/// The writable sequences' methods of lib/slice.kl (plan §30.6.4).
pub const SLICE_METHODS: [&str; 7] = ["sort", "sort_by", "sort_by_key", "sort_unstable", "sort_unstable_by", "sort_unstable_by_key", "retain"];

/// Milestone E's methods of `Iterator` (plan §35.3): found after every
/// method main finds, as J's are (§35.6). `unzip` is a built-in method of
/// iterators (check/collect.rs), the others the prelude's.
pub const E_ITER_METHODS: [&str; 3] = ["collect", "partition", "unzip"];

/// `DoubleEndedIterator`'s methods (plan §35.5), found last too.
pub const E_DEI_METHODS: [&str; 5] = ["next_back", "rev", "nth_back", "rfind", "rfold"];

/// `DoubleEndedIterator`'s methods that take `var self`: on a temporary,
/// the temporary is a hidden `var`, as `VAR_SELF`'s.
pub const E_VAR_SELF: [&str; 2] = ["nth_back", "rfind"];

/// The growable vector's methods (plan §35.4): built-in methods of
/// `[dyn]T`, found after every trait's method (check/dyn_methods.rs).
pub const DYN_METHODS: [&str; 10] = ["push", "pop", "insert", "remove", "swap_remove", "truncate", "clear", "extend", "extend_from_slice", "reserve"];

/// Every name whose token loads E's library code (plan §35.8): the names a
/// program can call or name in E's regions. `push` and `reserve` need no
/// library, and a `rev` of main's `for`-loop form on a range written in
/// place (`for i in (0..n).rev() {`) isn't counted (`tokens_names`).
pub const E_SCAN: [&str; 20] = [
    "collect", "partition", "unzip", "from_iter", "FromIterator", "next_back", "rev", "nth_back", "rfind", "rfold", "DoubleEndedIterator", "Rev", "pop", "insert", "remove", "swap_remove", "truncate", "clear", "extend", "extend_from_slice",
];

/// Milestone LT2's library (plan §38.29.4): the borrowing iterators'
/// built-in methods, whose `. NAME (` loads lib/iter.kl's `//# views`
/// region (and E's and J's: its `impl`s use E's `DoubleEndedIterator`).
pub const V_METHODS: [&str; 5] = ["iter", "iter_mut", "bytes", "copied", "cloned"];

/// The views region's types, which load it when named after `iter .`.
pub const V_TYPES: [&str; 5] = ["Iter", "IterMut", "Bytes", "Copied", "Cloned"];

/// Is `m` one of J's `Iterator` methods?
/// The index of the argument (after the receiver) that is the function,
/// of one of `Iterator`'s methods that take one.
pub fn fn_arg(m: &str) -> Option<usize> {
    match m {
        "fold" | "scan" => Some(1),
        m if ITER_METHODS.contains(&m) => Some(0),
        _ => None,
    }
}

/// The closure's shape a method takes, for helps: `|x| ...`.
pub fn closure_shape(m: &str) -> &'static str {
    match m {
        "fold" | "scan" => "|acc, x| ...",
        "reduce" | "max_by" | "min_by" => "|a, b| ...",
        _ => "|x| ...",
    }
}

/// A message's text with J's library's internal names as they are
/// written: `$slice.sort_by` as `slice.sort_by`, `$iter.Map` as `iter.Map`
/// (the J-b core review's NIT 1). Only J's: every other message stays
/// main's.
pub fn shown_j(s: &str) -> String {
    let mut out = s.replace("$slice.", "slice.");
    for (_, t) in ADAPTERS {
        out = out.replace(&format!("$iter.{t}"), &format!("iter.{t}"));
    }
    // (A private helper by the method that calls it: the built core
    // review's NIT 3.)
    out.replace("$iter.Rev", "iter.Rev").replace("slice.rotate_in", "insert").replace("iter.unzip_of", "unzip")
}

/// The lib/slice.kl function a sort or `retain` calls (check/sorts.rs).
pub fn slice_fn(m: &str) -> Option<&'static str> {
    Some(match m {
        "sort" | "sort_unstable" => "sort",
        "sort_by" | "sort_unstable_by" => "sort_by",
        "sort_by_key" | "sort_unstable_by_key" => "sort_by_key",
        "retain" => "retain",
        _ => return None,
    })
}

/// The lib/slice.kl function a vector method calls (milestone E), for the
/// checker and the editor's go to definition (`push` and `reserve` call
/// none; `unzip`'s lib/iter.kl `unzip_of` is lsp.rs's own case).
pub fn dyn_fn(m: &str) -> Option<&'static str> {
    Some(match m {
        "pop" => "pop",
        "remove" => "remove",
        "swap_remove" => "swap_remove",
        "truncate" | "clear" => "truncate",
        "insert" => "rotate_in",
        "extend" => "extend",
        "extend_from_slice" => "extend_from_slice",
        _ => return None,
    })
}

pub fn iter_method(m: &str) -> bool {
    ITER_METHODS.contains(&m)
}

/// Every name whose token loads J's library code (plan §30.7): the 21
/// methods, the 9 adapters' types, the sorts and `retain`.
pub fn scan_name(s: &str) -> bool {
    ITER_METHODS.contains(&s) || ADAPTERS.iter().any(|(_, t)| *t == s) || SLICE_METHODS.contains(&s)
}

/// Is `s` one of E's scan names (plan §35.8)?
pub fn e_scan_name(s: &str) -> bool {
    E_SCAN.contains(&s)
}

/// Is `m` one of E's methods found last on a type of trait `t` (`Iterator`'s
/// `collect` and `partition`, `DoubleEndedIterator`'s five)?
pub fn e_method(g: &crate::types::LangTraits, t: crate::types::TraitId, m: &str) -> bool {
    (g.iterator == Some(t) && E_ITER_METHODS.contains(&m)) || (g.double_ended == Some(t) && E_DEI_METHODS.contains(&m))
}

/// The adapter function `f` is (the prelude's `Iterator.map`, ...), as
/// its method's name and the type it makes; None for any other function.
pub fn adapter_fn(g: &crate::names::Globals, f: usize) -> Option<(&'static str, &'static str)> {
    let Some(crate::names::TraitFn::Decl(t, mi)) = g.funcs.get(f)?.trait_fn.clone() else { return None };
    if g.traits.lang.iterator != Some(t) {
        return None;
    }
    let m = &g.traits.defs[t.0].methods.get(mi)?.name;
    ADAPTERS.iter().find(|(a, _)| a == m).copied()
}

/// Is J's library code left out regardless (`KLC_NO_J_LIBS=1`, or
/// `with_none`)?
pub fn off() -> bool {
    std::env::var_os("KLC_NO_J_LIBS").is_some() || NONE.with(std::cell::Cell::get)
}

/// The regions' markers: J's, E's, LT2's views region, and their end.
const START: &str = "//# closures";
const START_E: &str = "//# collect";
const START_V: &str = "//# views";
const END: &str = "//# end";

/// Which region sets a program loads (plan §35.8, §38.29.4): J's, E's
/// (E's names load J's too), LT2's views region (its names load E's and
/// J's too).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Want {
    pub j: bool,
    pub e: bool,
    pub v: bool,
}

impl Want {
    /// Everything (the language server, `klc doc`).
    pub const ALL: Want = Want { j: true, e: true, v: true };

    /// What a program whose files name `named` loads: J's for J's, E's or
    /// the views region's names, E's for E's or the views region's, the
    /// views region for its; nothing under `KLC_NO_J_LIBS=1`; everything
    /// under `with_all`.
    pub fn of(named: Want) -> Want {
        if off() {
            return Want::default();
        }
        if all() {
            return Want::ALL;
        }
        Want { j: named.j || named.e || named.v, e: named.e || named.v, v: named.v }
    }

    #[cfg(test)]
    pub fn any(self) -> bool {
        self.j || self.e || self.v
    }
}

/// A region's set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    J,
    E,
    V,
}

/// The next region of `text` from byte `at`: its start, its end (after
/// `//# end`) and its set.
fn next_region(text: &str, at: usize) -> Option<(usize, usize, Kind)> {
    let (lo, kind) = [(START, Kind::J), (START_E, Kind::E), (START_V, Kind::V)].iter().filter_map(|(m, k)| text[at..].find(m).map(|i| (at + i, *k))).min_by_key(|(i, _)| *i)?;
    let hi = text[lo..].find(END).map_or(text.len(), |j| lo + j + END.len());
    Some((lo, hi, kind))
}

/// `text` with the regions `keep` doesn't keep blanked (spaces, the line
/// ends kept).
pub fn blank(text: &str, keep: Want) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some((lo, hi, kind)) = next_region(text, at) {
        out.push_str(&text[at..lo]);
        if (kind == Kind::E && keep.e) || (kind == Kind::J && keep.j) || (kind == Kind::V && keep.v) {
            out.push_str(&text[lo..hi]);
        } else {
            for c in text[lo..hi].chars() {
                if c == '\n' {
                    out.push('\n');
                } else {
                    for _ in 0..c.len_utf8() {
                        out.push(' ');
                    }
                }
            }
        }
        at = hi;
    }
    out.push_str(&text[at..]);
    out
}

/// The positions of the regions loaded among `files` (lib/slice.kl's
/// part outside its regions whole, as J loads it), the built-in libraries'
/// among `infos`: what they make is theirs (`Enums::j_ctx`).
pub fn regions(files: &[crate::diag::File], infos: &[crate::modules::ModInfo]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for m in infos.iter().filter(|m| m.builtin) {
        let Some(f) = files.iter().find(|f| f.base == m.base as usize && f.path == m.path) else { continue };
        let base = f.base as u32;
        if m.name == crate::modules::SLICE {
            out.push((base, base + f.text.len() as u32));
            continue;
        }
        let mut at = 0;
        while let Some((lo, hi, _)) = next_region(&f.text, at) {
            out.push((base + lo as u32, base + hi as u32));
            at = hi;
        }
    }
    out
}

thread_local! {
    /// Load J's library whatever the program names (the language server
    /// and `klc doc`, plan §30.7).
    static ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with J's library loaded whatever the program names.
pub fn with_all<R>(f: impl FnOnce() -> R) -> R {
    let old = ALL.with(|a| a.replace(true));
    let r = f();
    ALL.with(|a| a.set(old));
    r
}

thread_local! {
    /// Leave every region out (the unit tests' `KLC_NO_J_LIBS=1`).
    static NONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with every region left out, as `KLC_NO_J_LIBS=1` does.
#[cfg(test)]
pub fn with_none<R>(f: impl FnOnce() -> R) -> R {
    let old = NONE.with(|a| a.replace(true));
    let r = f();
    NONE.with(|a| a.set(old));
    r
}

/// Is J's library loaded whatever the program names (`with_all`)?
pub fn all() -> bool {
    ALL.with(std::cell::Cell::get)
}

/// Which of J's and E's names a file's token list names (identifier
/// tokens). A `rev` of main's loop over a range written in place isn't
/// E's (`loop_rev`).
pub fn tokens_names(toks: &[crate::lexer::Token]) -> Want {
    let mut w = Want::default();
    for (i, t) in toks.iter().enumerate() {
        let crate::lexer::Tok::Ident(s) = &t.tok else { continue };
        if !w.j && scan_name(s) {
            w.j = true;
        }
        if !w.e && e_scan_name(s) && !(s == "rev" && loop_rev(toks, i)) {
            w.e = true;
        }
        // LT2's (plan §38.29.4): `. iter (`, ..., and the types after
        // `iter .`.
        if !w.v
            && ((V_METHODS.contains(&s.as_str()) && i > 0 && matches!(toks[i - 1].tok, crate::lexer::Tok::Dot) && matches!(toks.get(i + 1).map(|t| &t.tok), Some(crate::lexer::Tok::LParen)))
                || (V_TYPES.contains(&s.as_str()) && i > 1 && matches!(toks[i - 1].tok, crate::lexer::Tok::Dot) && matches!(&toks[i - 2].tok, crate::lexer::Tok::Ident(m) if m == "iter")))
        {
            w.v = true;
        }
        if w.j && w.e && w.v {
            break;
        }
    }
    w
}

/// Is the `rev` at token `i` main's `for`-loop adapter on a range written
/// in place (plan §35.8): `for PAT in (... .. ...)` followed only by
/// `.rev()` and `.step_by(..)` calls up to the body's `{`, the group's
/// `..` or `..=` at its top level?
fn loop_rev(toks: &[crate::lexer::Token], i: usize) -> bool {
    use crate::lexer::Tok;
    let tok = |k: usize| toks.get(k).map(|t| &t.tok);
    let is_call = |k: usize, name: &str| matches!(tok(k), Some(Tok::Ident(s)) if s == name);
    // Forwards from `rev`: `rev ( )`, then `.rev()` / `.step_by(..)`, then `{`.
    if !(matches!(tok(i + 1), Some(Tok::LParen)) && matches!(tok(i + 2), Some(Tok::RParen))) {
        return false;
    }
    let mut k = i + 3;
    loop {
        match tok(k) {
            Some(Tok::LBrace) => break,
            Some(Tok::Dot) if is_call(k + 1, "rev") && matches!(tok(k + 2), Some(Tok::LParen)) && matches!(tok(k + 3), Some(Tok::RParen)) => k += 4,
            Some(Tok::Dot) if is_call(k + 1, "step_by") && matches!(tok(k + 2), Some(Tok::LParen)) => {
                let Some(close) = matching(toks, k + 2) else { return false };
                k = close + 1;
            }
            _ => return false,
        }
    }
    // Backwards from `rev`: `.`, then `.rev()` / `.step_by(..)` calls, then
    // the group's `)`.
    if i == 0 || !matches!(tok(i - 1), Some(Tok::Dot)) {
        return false;
    }
    let mut k = i - 1; // the `.` before `rev`
    loop {
        // What is before this `.`: a call's `)` or the group's.
        let Some(close) = k.checked_sub(1) else { return false };
        if !matches!(tok(close), Some(Tok::RParen)) {
            return false;
        }
        let Some(open) = matching_back(toks, close) else { return false };
        // `.rev()` or `.step_by(..)` before this `.`?
        let call = open >= 2 && matches!(tok(open - 2), Some(Tok::Dot)) && (is_call(open - 1, "rev") && open + 1 == close || is_call(open - 1, "step_by"));
        if call {
            k = open - 2;
            continue;
        }
        // The group: after `in`, a `..` or `..=` at its top level.
        if open == 0 || !matches!(tok(open - 1), Some(Tok::In)) {
            return false;
        }
        let mut depth = 0i32;
        for t in &toks[open + 1..close] {
            match t.tok {
                Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
                Tok::RParen | Tok::RBracket | Tok::RBrace => depth -= 1,
                Tok::DotDot | Tok::DotDotEq if depth == 0 => return true,
                _ => {}
            }
        }
        return false;
    }
}

/// The index of the `)` matching the `(` at `open`.
fn matching(toks: &[crate::lexer::Token], open: usize) -> Option<usize> {
    use crate::lexer::Tok;
    let mut depth = 0i32;
    for (k, t) in toks.iter().enumerate().skip(open) {
        match t.tok {
            Tok::LParen => depth += 1,
            Tok::RParen => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// The index of the `(` matching the `)` at `close`.
fn matching_back(toks: &[crate::lexer::Token], close: usize) -> Option<usize> {
    use crate::lexer::Tok;
    let mut depth = 0i32;
    for k in (0..=close).rev() {
        match toks[k].tok {
            Tok::RParen => depth += 1,
            Tok::LParen => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_keeps_offsets() {
        let t = "a\n//# closures\nfn map() {}\n//# end\nb\n//# collect\nfn pop() {}\n//# end\nc\n";
        for keep in [Want::default(), Want { j: true, e: false, v: false }, Want::ALL] {
            let b = blank(t, keep);
            assert_eq!(b.len(), t.len());
            assert_eq!(b.lines().count(), t.lines().count());
            assert_eq!(b.contains("map"), keep.j);
            assert_eq!(b.contains("pop"), keep.e);
            assert!(b.starts_with("a\n") && b.ends_with("\nc\n") && b.contains("\nb\n"));
        }
    }

    fn names(t: &str) -> Want {
        let mut d = crate::diag::Diags::default();
        tokens_names(&crate::lexer::lex(t, 0, &mut d))
    }

    #[test]
    fn scan_finds_names() {
        assert!(names("fn main() { (0..3).map(|x| x); }").j);
        assert!(names("let m: iter.Map<A, B, C> = x;").j);
        assert!(names("xs.sort_by_key(k)").j);
        assert!(!names("fn main() { let mapping = 3; print(mapping); }").any());
        // Words in comments and strings aren't names.
        assert!(!names("// all of them, any map, collect\nfn main() { print(\"find pop\"); }").any());
        assert!(!names("fn main() { for i in 0..3 { print(i); } }").any());
        // E's (plan §35.8): its names load J's too (`Want::of`).
        for e in ["let v: [dyn]i64 = it.collect();", "v.pop();", "x.from_iter(y)", "let r: iter.Rev<I> = r;", "impl FromIterator<i64> for Bag {}"] {
            let w = names(e);
            assert!(w.e, "{e}");
            assert!(Want::of(w).j, "{e}");
        }
        // `push` and `reserve` need no library.
        assert!(!names("v.push(1); v.reserve(4);").any());
    }

    /// The `rev` of main's `for`-loop form on a range written in place
    /// isn't E's (plan §35.8), and nothing else is skipped.
    #[test]
    fn loop_rev_pattern() {
        for no in ["for i in (0..n).rev() { }", "for i in (a+(b)..=c).rev().step_by(2) { }", "for i in (0..10).step_by(3).rev() { }", "for (i, j) in (0..n).rev().rev() { }"] {
            assert!(!names(no).e, "{no}");
        }
        for yes in ["let r = (0..5).rev();", "for x in it.rev() { }", "for x in v.into_iter().rev() { }", "for i in r.rev() { }", "for i in (0..5).rev().map(f) { }", "for i in (f(0, 5)).rev() { }", "(0..5).rev()"] {
            assert!(names(yes).e, "{yes}");
        }
    }

    /// The text of every region of one set in `t`.
    fn regions_of(t: &str, e: bool) -> String {
        let mut out = String::new();
        let mut at = 0;
        while let Some((lo, hi, kind)) = next_region(t, at) {
            if kind == if e { Kind::E } else { Kind::J } {
                out.push_str(&t[lo..hi]);
                out.push('\n');
            }
            at = hi;
        }
        out
    }

    /// Every name of the scan lists is one the regions define, and back
    /// (plan §30.11's and §35.12's unit tests of the regions).
    #[test]
    fn regions_define_the_scan_list() {
        let prelude = crate::driver::PRELUDE_KL;
        let iter = crate::driver::ITER_KL;
        let slice = crate::driver::SLICE_KL;
        let p = regions_of(prelude, false);
        let it = regions_of(iter, false);
        for m in ITER_METHODS {
            assert!(p.contains(&format!("    fn {m}<")), "the prelude's region defines `{m}`");
        }
        for (_, t) in ADAPTERS {
            assert!(it.contains(&format!("pub struct {t}<")), "lib/iter.kl's region defines `{t}`");
        }
        let fns = p.matches("\n    fn ").count();
        assert_eq!(fns, ITER_METHODS.len(), "the prelude's region defines only the listed methods");
        assert_eq!(it.matches("pub struct ").count(), ADAPTERS.len());
        // Outside the regions, neither file defines one of them.
        let outside = |t: &str| blank(t, Want::default());
        for m in ITER_METHODS {
            assert!(!outside(prelude).contains(&format!("fn {m}<")) && !outside(prelude).contains(&format!("fn {m}(")));
        }
        // E's: each scan name is defined (or, for a built-in method, its
        // helper is) in E's regions, and nothing E's regions define that a
        // program can name or call is missing from the list.
        let e = regions_of(prelude, true) + &regions_of(iter, true) + &regions_of(slice, true);
        let defined = |n: &str| ["fn ", "trait ", "struct "].iter().any(|k| e.contains(&format!("{k}{n}<")) || e.contains(&format!("{k}{n}(")) || e.contains(&format!("{k}{n} ")) || e.contains(&format!("{k}{n}:")));
        for n in E_SCAN {
            let at = match n {
                "unzip" => "unzip_of",
                "insert" => "rotate_in",
                "clear" => "truncate",
                n => n,
            };
            assert!(defined(at), "E's regions define `{at}` (for `{n}`)");
        }
        for n in E_ITER_METHODS.into_iter().chain(E_DEI_METHODS) {
            assert!(E_SCAN.contains(&n), "`{n}` is a scan name");
        }
        // Their public items and trait methods: scan names (the private
        // helpers aren't reachable from a program).
        let private = ["collect_option", "collect_result", "unzip_of", "set_dyn_len", "set_box_len", "rotate_in", "next"];
        for line in e.lines() {
            let l = line.trim_start();
            for k in ["pub struct ", "pub trait ", "fn "] {
                if let Some(rest) = l.strip_prefix(k) {
                    let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    assert!(e_scan_name(&name) || private.contains(&name.as_str()), "`{name}` of E's regions isn't a scan name");
                }
            }
        }
        // Outside E's regions, none of E's items.
        for t in [prelude, iter, slice] {
            let out = blank(t, Want { j: true, e: false, v: false });
            for n in ["FromIterator", "DoubleEndedIterator", "struct Rev", "fn collect", "fn pop", "fn collect_option"] {
                assert!(!out.contains(n), "`{n}` outside E's regions");
            }
        }
    }

    /// LT2's views region (plan §38.29.4, LD410): it defines each of its
    /// types and the built-ins' functions, nothing outside it does, and
    /// its names load it (and E's and J's).
    #[test]
    fn views_region() {
        let iter = crate::driver::ITER_KL;
        let mut v = String::new();
        let mut at = 0;
        while let Some((lo, hi, kind)) = next_region(iter, at) {
            if kind == Kind::V {
                v.push_str(&iter[lo..hi]);
            }
            at = hi;
        }
        for t in V_TYPES {
            assert!(v.contains(&format!("pub struct {t}<")), "the views region defines `{t}`");
        }
        for f in ["fn iter_of<", "fn iter_mut_of<", "fn of("] {
            assert!(v.contains(f), "the views region defines `{f}`");
        }
        let out = blank(iter, Want { j: true, e: true, v: false });
        for t in V_TYPES {
            assert!(!out.contains(&format!("pub struct {t}<")), "`{t}` outside the views region");
        }
        // (`sum_ref_of` is outside every region, LD233.)
        assert!(out.contains("fn sum_ref_of<") && out.contains("fn product_ref_of<"));
        for (t, yes) in [("fn main() { let n = v.iter().count(); }", true), ("fn main() { let x = s . bytes ( ); }", true), ("use iter;\nfn f(i: iter.Copied<A, B>) {}", true), ("fn main() { let iter = 3; let copied = iter; }", false)] {
            let w = Want::of(names(t));
            assert_eq!(w.v, yes, "{t}");
            assert!(!yes || (w.e && w.j), "{t}: the views region loads E's and J's");
        }
    }

    /// `collect`'s body is `B.from_iter(self)`, judged at each call (plan
    /// §35.7.1, ED25): a change to it must change that judgement too.
    #[test]
    fn collect_body_pinned() {
        let p = regions_of(crate::driver::PRELUDE_KL, true);
        assert!(p.contains("    fn collect<B: FromIterator<Self.Item>>(self: Self) -> B {\n        B.from_iter(self)\n    }\n"));
        // The only view instances klc's library makes itself: the rules'
        // functions' `map_while` (their obligation is at each use of a
        // rule, ED25).
        let lib = [crate::driver::PRELUDE_KL, crate::driver::ITER_KL, crate::driver::SLICE_KL].concat();
        assert_eq!(lib.matches(".map_while(|").count(), 2);
    }

    /// Plan §30.13 invariant 14 and §35.14 invariant 13: a program gives
    /// the same IR (plain and `-g`) with every region loaded as with the
    /// scan's choice: every single-file program of tests/run that names
    /// none of E's names (J's loaded or not as it names them), on x86-64.
    #[test]
    fn regions_change_no_ir() {
        // On klc's own stack, as klc compiles (main.rs `STACK`):
        // tests/run/lt2u_fr3_g*'s types nested 300 deep are too deep for a
        // test thread's 2 MB in a debug build.
        let t = std::thread::Builder::new().stack_size(crate::STACK).spawn(regions_change_no_ir_on_klc_stack).unwrap();
        if let Err(e) = t.join() {
            std::panic::resume_unwind(e);
        }
    }

    fn regions_change_no_ir_on_klc_stack() {
        use crate::target::{Mmio, Target};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |p: &std::path::Path| crate::driver::read_file(p);
        let files = crate::modules::Files { library: &crate::driver::library, read: &read, context: &[] };
        let mut n = 0;
        let mut paths: Vec<_> = std::fs::read_dir(root.join("tests/run")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "kl")).collect();
        paths.sort();
        for p in paths {
            let text = std::fs::read_to_string(&p).unwrap();
            let mut d = crate::diag::Diags::default();
            if tokens_names(&crate::lexer::lex(&text, 0, &mut d)).e {
                continue;
            }
            let path = format!("tests/run/{}", p.file_name().unwrap().to_string_lossy());
            for debug in [None, Some("/x")] {
                let ll = |all: bool| {
                    let go = || crate::driver::compile_text(path.clone(), text.clone(), Target::X86_64Linux, Mmio::Mock, false, debug, false, &files).map(|c| c.ll);
                    if all { with_all(go) } else { go() }
                };
                let (a, b) = (ll(false), ll(true));
                assert!(a == b, "{path} (-g: {}): the IR differs with every region loaded", debug.is_some());
            }
            n += 1;
        }
        assert!(n > 100, "only {n} programs");
    }

    /// klc's own libraries need no region (plan §35.8, ED29): a program
    /// using each, with every region blanked, builds with the IR it has
    /// with them all loaded.
    #[test]
    fn libraries_need_no_region() {
        use crate::target::Target;
        let read = |p: &std::path::Path| crate::driver::read_file(p);
        let files = crate::modules::Files { library: &crate::driver::library, read: &read, context: &[] };
        let mut n = 0;
        for lib in crate::driver::LIBRARY_NAMES {
            for target in [Target::X86_64Linux, Target::KlausscpuNone] {
                let text = format!("use {lib};\nfn main() {{}}\n");
                let go = || crate::driver::compile_text("t.kl".into(), text.clone(), target, target.default_mmio(), false, None, false, &files).map(|c| c.ll);
                let all = with_all(go);
                let none = with_none(go);
                assert!(all.is_ok() == none.is_ok(), "`use {lib};` for {target:?}: builds with every region loaded and not");
                if let (Ok(a), Ok(b)) = (all, none) {
                    assert!(a == b, "`use {lib};` for {target:?}: the IR differs with the regions");
                    n += 1;
                }
            }
        }
        assert!(n > 10, "only {n} builds");
    }
}
