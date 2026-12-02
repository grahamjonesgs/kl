//! Milestone J's library (plan §30.6, §30.7): the names of what it adds
//! to types main already has, and the regions of lib/prelude.kl and
//! lib/iter.kl (and the file lib/slice.kl) that hold it, loaded only for a
//! program whose files name one of them (JD14).
//!
//! The regions are marked by comment lines, `//# closures` and `//# end`,
//! so the files are ordinary Kl to `klc fmt`, `klc doc` and the language
//! server. A region left out is blanked: each of its bytes but the line
//! ends becomes a space, so every byte offset (and line) of the file stays
//! as it is. Correctness doesn't depend on the scan: a program that names
//! none of these can't call them, and `for` and the built-in rules never
//! do. `KLC_NO_J_LIBS=1` (hidden) blanks them regardless, for measuring
//! their cost (plan §30.7).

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
    out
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

pub fn iter_method(m: &str) -> bool {
    ITER_METHODS.contains(&m)
}

/// Every name whose token loads J's library code (plan §30.7): the 21
/// methods, the 9 adapters' types, the sorts and `retain`.
pub fn scan_name(s: &str) -> bool {
    ITER_METHODS.contains(&s) || ADAPTERS.iter().any(|(_, t)| *t == s) || SLICE_METHODS.contains(&s)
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

/// Is J's library code left out regardless (`KLC_NO_J_LIBS=1`)?
pub fn off() -> bool {
    std::env::var_os("KLC_NO_J_LIBS").is_some()
}

/// The region's markers.
const START: &str = "//# closures";
const END: &str = "//# end";

/// `text` with its J regions blanked (spaces, the line ends kept).
pub fn blank(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(START) {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let end = after.find(END).map_or(after.len(), |j| j + END.len());
        for c in after[..end].chars() {
            if c == '\n' {
                out.push('\n');
            } else {
                for _ in 0..c.len_utf8() {
                    out.push(' ');
                }
            }
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// The positions of the regions loaded whole among `files` (lib/slice.kl
/// whole), the built-in libraries' among `infos`.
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
        while let Some(i) = f.text[at..].find(START) {
            let lo = at + i;
            let hi = f.text[lo..].find(END).map_or(f.text.len(), |j| lo + j + END.len());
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

/// Is J's library loaded whatever the program names (`with_all`)?
pub fn all() -> bool {
    ALL.with(std::cell::Cell::get)
}

/// Does a file's token list name one of J's names (an identifier token)?
pub fn tokens_name(toks: &[crate::lexer::Token]) -> bool {
    toks.iter().any(|t| matches!(&t.tok, crate::lexer::Tok::Ident(s) if scan_name(s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_keeps_offsets() {
        let t = "a\n//# closures\nfn map() {}\n//# end\nb\n";
        let b = blank(t);
        assert_eq!(b.len(), t.len());
        assert_eq!(b.lines().count(), t.lines().count());
        assert!(!b.contains("map"));
        assert!(b.starts_with("a\n") && b.ends_with("\nb\n"));
    }

    #[test]
    fn scan_finds_names() {
        let names = |t: &str| {
            let mut d = crate::diag::Diags::default();
            tokens_name(&crate::lexer::lex(t, 0, &mut d))
        };
        assert!(names("fn main() { (0..3).map(|x| x); }"));
        assert!(names("let m: iter.Map<A, B, C> = x;"));
        assert!(names("xs.sort_by_key(k)"));
        assert!(!names("fn main() { let mapping = 3; print(mapping); }"));
        // Words in comments and strings aren't names.
        assert!(!names("// all of them, any map\nfn main() { print(\"find\"); }"));
        assert!(!names("fn main() { for i in 0..3 { print(i); } }"));
    }

    /// Every name of the scan list is one the regions define, and back
    /// (plan §30.11's unit test of the regions).
    #[test]
    fn regions_define_the_scan_list() {
        let prelude = crate::driver::PRELUDE_KL;
        let iter = crate::driver::ITER_KL;
        let region = |t: &str| -> String {
            let i = t.find(START).expect("a region");
            let j = t[i..].find(END).expect("its end") + i;
            t[i..j].to_string()
        };
        let p = region(prelude);
        let it = region(iter);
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
        let outside = |t: &str| blank(t);
        for m in ITER_METHODS {
            assert!(!outside(prelude).contains(&format!("fn {m}<")) && !outside(prelude).contains(&format!("fn {m}(")));
        }
    }

    /// Plan §30.13 invariant 14: a program the scan would blank the
    /// regions for gives the same IR (plain and `-g`) with them loaded:
    /// every single-file program of tests/run that names none of J's
    /// names, on x86-64.
    #[test]
    fn regions_change_no_ir() {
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
            if tokens_name(&crate::lexer::lex(&text, 0, &mut d)) {
                continue;
            }
            let path = format!("tests/run/{}", p.file_name().unwrap().to_string_lossy());
            for debug in [None, Some("/x")] {
                let ll = |all: bool| {
                    let go = || crate::driver::compile_text(path.clone(), text.clone(), Target::X86_64Linux, Mmio::Mock, false, debug, false, &files).map(|c| c.ll);
                    if all { with_all(go) } else { go() }
                };
                let (a, b) = (ll(false), ll(true));
                assert!(a == b, "{path} (-g: {}): the IR differs with J's regions loaded", debug.is_some());
            }
            n += 1;
        }
        assert!(n > 100, "only {n} programs");
    }
}
