//! Attributes (milestone H): `#[repr(packed)]` (and `packed(N)`, milestone
//! Q2), `#[repr(align(N))]` and
//! `#[repr(C)]` on a struct; `#[unsafe(link_section = ".name")]` and
//! `#[align(N)]` on a top-level variable; `#[intrinsic]` on a function of klc's own
//! libraries (lib/cpu.kl). Rust's syntax and, where Rust has one, its
//! spelling. The parser keeps them as written (ast::Attr); this checks them
//! and says what they mean.

use crate::ast::{Attr, AttrArg};
use crate::diag::{Diag, Diags, Span};

/// The largest alignment `#[repr(align(N))]` and `#[align(N)]` take: 64 KiB
/// (a page of the board's Linux; Rust allows up to 2^29, but a local of
/// such a type realigns the stack by up to N bytes).
pub const MAX_ALIGN: u128 = 1 << 16;

/// What a struct's `#[repr(...)]` says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Repr {
    /// `packed` (Some(1)) or `packed(N)` (Some(N), milestone Q2).
    pub packed: Option<u128>,
    pub align: Option<u128>,
}

/// What a top-level variable's attributes say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalAttrs {
    pub section: Option<String>,
    pub align: Option<u128>,
}

#[track_caller]
fn unknown(a: &Attr, on: &str, known: &[&str], diags: &mut Diags) {
    diags.push(
        Diag::error(a.name.span, format!("unknown attribute `{}` on {on}", a.name.name))
            .note(None, format!("{on} takes {}", known.join(", ")))
            .did_you_mean(&a.name.name, a.name.span, known.iter().map(|k| k.trim_start_matches("#[").split(['(', ' ', ']']).next().unwrap_or(k))),
    );
}

/// `#[unsafe(...)]` around an attribute that isn't unsafe (Rust: "`align`
/// is not an unsafe attribute"). Only `link_section` is.
#[track_caller]
fn not_unsafe(a: &Attr, diags: &mut Diags) {
    if let Some(at) = a.unsafe_.filter(|_| a.name.name != "link_section") {
        diags.push(
            Diag::error(at, format!("`{}` isn't an unsafe attribute", a.name.name))
                .help(format!("write it without `unsafe(...)`: `#[{}...]`", a.name.name))
                .note(None, "only `link_section` is written `#[unsafe(...)]`"),
        );
    }
}

/// Sections the loader, the C runtime or the linker give a meaning to: a
/// variable put in one would run as code (`.init_array`, `.text`, `.init`),
/// become thread-local (`.tdata`), be made read-only after relocation
/// (`.data.rel.ro`) or break the program's linking (`.got`, `.eh_frame`,
/// `.debug_info`), whatever Kl's checks say. A name ending in `*` is
/// refused with any suffix (`.init_array.100`, `.text.hot`, `.eh_frame_hdr`);
/// another as written or followed by `.` and more (`.init.x`). A name and
/// why.
const RESERVED_SECTIONS: &[(&str, &str)] = &[
    (".init_array*", "the C runtime calls each word in it as a function before `main`"),
    (".fini_array*", "the C runtime calls each word in it as a function after `main`"),
    (".preinit_array*", "the C runtime calls each word in it as a function before `main`"),
    (".ctors*", "the C runtime calls each word in it as a function before `main`"),
    (".dtors*", "the C runtime calls each word in it as a function after `main`"),
    (".init", "it holds code the C runtime runs before `main`"),
    (".fini", "it holds code the C runtime runs after `main`"),
    (".text*", "it holds the program's code, which isn't writable"),
    (".tdata*", "it holds thread-local data, which isn't addressed as an ordinary variable"),
    (".tbss*", "it holds thread-local data, which isn't addressed as an ordinary variable"),
    (".data.rel.ro*", "the loader makes it read-only once the program is relocated"),
    (".got*", "the dynamic linker fills it with addresses"),
    (".plt*", "it holds the code that calls shared libraries"),
    (".eh_frame*", "the unwinder reads it as call-frame information"),
    (".gcc_except_table*", "the unwinder reads it as exception tables"),
    (".dynamic*", "the dynamic linker reads it"),
    (".dynsym*", "the dynamic linker reads it"),
    (".dynstr*", "the dynamic linker reads it"),
    (".hash", "the dynamic linker reads it"),
    (".gnu.hash*", "the dynamic linker reads it"),
    (".gnu.version*", "the dynamic linker reads it"),
    (".rel", "the linker reads it as relocations"),
    (".rela", "the linker reads it as relocations"),
    (".interp*", "it names the program's dynamic linker"),
    (".note*", "the linker and the loader read it as notes"),
    (".debug*", "it holds debugging information, which isn't loaded"),
    (".zdebug*", "it holds debugging information, which isn't loaded"),
    (".stab*", "it holds debugging information, which isn't loaded"),
    (".comment", "it isn't loaded"),
    (".symtab", "it holds the symbol table, which isn't loaded"),
    (".strtab", "it holds the symbol table's names, which aren't loaded"),
    (".shstrtab", "it holds the section names, which aren't loaded"),
];

/// Is `name` one of RESERVED_SECTIONS? Its pattern (without `*`) and why.
pub fn reserved_section(name: &str) -> Option<(&'static str, &'static str)> {
    RESERVED_SECTIONS.iter().find_map(|&(p, why)| match p.strip_suffix('*') {
        Some(stem) => name.starts_with(stem).then_some((stem, why)),
        None => (name == p || name.strip_prefix(p).is_some_and(|r| r.starts_with('.'))).then_some((p, why)),
    })
}

/// Does LLVM make a section of this name NOBITS (zero-filled at load, so
/// it can't hold a non-zero initial value)? `.bss`, `.sbss`, `.lbss` and
/// their suffixed forms, as LLVM's getELFKindForNamedSection.
pub fn nobits_section(name: &str) -> bool {
    [".bss", ".sbss", ".lbss"].iter().any(|p| name == *p || name.strip_prefix(p).is_some_and(|r| r.starts_with('.')))
}

/// `N` of `align(N)`: a power of two from 1 to MAX_ALIGN.
fn align_arg(name: &str, args: &[AttrArg], span: Span, diags: &mut Diags) -> Option<u128> {
    match args {
        [AttrArg::Int(n, at)] => {
            // A literal too large for 64 bits was reported by the lexer
            // (and reads 0): one message is enough.
            if *n == 0 && diags.list.iter().any(|d| !d.warning && d.span == *at) {
                return None;
            }
            if !n.is_power_of_two() || *n > MAX_ALIGN {
                diags.push(
                    Diag::error(*at, format!("`{name}({n})`: an alignment must be a power of two from 1 to {MAX_ALIGN}"))
                        .note(
                            None,
                            if name == "packed" {
                                "for example `packed(2)` or `packed(4)` (C's `#pragma pack(N)`)"
                            } else {
                                "for example `align(8)`, `align(32)` (a cache line) or `align(512)` (an SD sector)"
                            },
                        ),
                );
                return None;
            }
            Some(*n)
        }
        _ => {
            diags.error(span, format!("`{name}` takes one integer, the alignment in bytes: `{name}(16)`"));
            None
        }
    }
}

/// A struct's attributes: `#[repr(C)]`, `#[repr(packed)]`, `#[repr(C,
/// packed)]`, `#[repr(packed(N))]`, `#[repr(align(N))]`, `#[repr(C,
/// align(N))]`.
pub fn struct_repr(attrs: &[Attr], diags: &mut Diags) -> Repr {
    let mut r = Repr::default();
    let mut seen_repr: Option<Span> = None;
    let mut packed_at: Option<Span> = None;
    let mut align_at: Option<Span> = None;
    for a in attrs {
        // `#[derive(...)]` (milestone W): `derives`; `#[allow(...)]`
        // (milestone A): `allow_zero`.
        if a.name.name == "derive" || a.name.name == "allow" {
            continue;
        }
        not_unsafe(a, diags);
        if a.name.name != "repr" {
            unknown(a, "a struct", &["#[repr(C)]", "#[repr(packed)]", "#[repr(align(N))]", "#[allow(all_zero_drop)]"], diags);
            continue;
        }
        if let Some(prev) = seen_repr {
            diags.push(Diag::error(a.span, "a struct takes one `#[repr(...)]`").note(Some(prev), "the first is here").help("list them in one: `#[repr(C, packed)]`"));
            continue;
        }
        seen_repr = Some(a.span);
        let Some(args) = &a.args else {
            diags.push(Diag::error(a.span, "`#[repr]` needs what to change: `#[repr(packed)]` or `#[repr(align(N))]`"));
            continue;
        };
        if a.value.is_some() {
            diags.error(a.span, "`#[repr(...)]` takes no `=`");
        }
        let mut words: Vec<(&str, Span)> = Vec::new();
        for arg in args {
            if let AttrArg::Word(w) | AttrArg::Call(w, _, _) = arg {
                if let Some((_, prev)) = words.iter().find(|(k, _)| *k == w.name) {
                    diags.push(Diag::error(w.span, format!("`{}` is given twice in `#[repr(...)]`", w.name)).note(Some(*prev), "the first is here"));
                    continue;
                }
                words.push((&w.name, w.span));
            }
            match arg {
                // Every Kl struct has C's layout already (milestone F).
                AttrArg::Word(w) if w.name == "C" => {}
                AttrArg::Word(w) if w.name == "packed" => {
                    packed_at = Some(w.span);
                    r.packed = Some(1);
                }
                // `packed(N)` (milestone Q2): each field aligned to at most
                // N, the struct too, as Rust's and C's `#pragma pack(N)`.
                AttrArg::Call(w, inner, span) if w.name == "packed" => {
                    packed_at = Some(w.span);
                    r.packed = Some(align_arg("packed", inner, *span, diags).unwrap_or(1));
                }
                AttrArg::Call(w, inner, span) if w.name == "align" => {
                    align_at = Some(w.span);
                    if let Some(n) = align_arg("align", inner, *span, diags) {
                        r.align = Some(r.align.map_or(n, |m: u128| m.max(n)));
                    }
                }
                AttrArg::Word(w) if w.name == "align" => {
                    diags.error(w.span, "`align` takes the alignment in bytes: `#[repr(align(16))]`");
                }
                other => {
                    let (text, at) = match other {
                        AttrArg::Word(w) | AttrArg::Call(w, _, _) => (format!("`{}`", w.name), w.span),
                        AttrArg::Int(n, at) => (n.to_string(), *at),
                    };
                    let d = Diag::error(at, format!("{text} isn't a struct representation klc knows"))
                        .note(None, "a struct takes `C` (its layout is C's already), `packed` and `align(N)`");
                    let d = match other {
                        AttrArg::Word(w) if matches!(w.name.as_str(), "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64") => {
                            d.note(None, "an enum's tag type is written after its name: `enum E: u8 { ... }`")
                        }
                        _ => d,
                    };
                    diags.push(d);
                }
            }
        }
    }
    if let (Some(p), Some(al)) = (packed_at, align_at) {
        diags.push(
            Diag::error(al, "a struct can't be both `packed` and `align(N)`")
                .note(Some(p), "`packed` is here")
                .note(None, "as in Rust: put the packed struct inside an aligned one, or align the variable (`#[align(N)]`)"),
        );
        r.align = None;
    }
    r
}

/// A top-level variable's attributes: `#[unsafe(link_section = ".name")]`
/// and `#[align(N)]`.
pub fn global_attrs(attrs: &[Attr], diags: &mut Diags) -> GlobalAttrs {
    let mut g = GlobalAttrs::default();
    let mut seen: Vec<(&str, Span)> = Vec::new();
    for a in attrs {
        let n = a.name.name.as_str();
        if let Some((_, prev)) = seen.iter().find(|(k, _)| *k == n) {
            diags.push(Diag::error(a.span, format!("`#[{n}]` is given twice")).note(Some(*prev), "the first is here"));
            continue;
        }
        match n {
            "link_section" => {
                seen.push((n, a.span));
                // Unsafe, as in Rust 2024: a section's name can make a
                // variable code or data the loader acts on.
                if a.unsafe_.is_none() {
                    diags.push(
                        Diag::error(a.span, "`link_section` is an unsafe attribute: write `#[unsafe(link_section = \"...\")]`")
                            .note(None, "the section a variable goes in decides what the linker and the loader do with it, which Kl's checks can't see")
                            .help("wrap it in `unsafe(...)`, as Rust 2024 does: `#[unsafe(link_section = \".dma\")]`"),
                    );
                    continue;
                }
                match (&a.value, &a.args) {
                    (Some((text, at)), None) => {
                        let ok = !text.is_empty() && text.iter().all(|&c| c.is_ascii_graphic() && c != b'"' && c != b'\\' && c != b',');
                        let name = String::from_utf8_lossy(text).into_owned();
                        if !ok {
                            diags.push(
                                Diag::error(*at, "a section's name must be printable ASCII without spaces, quotes, backslashes or commas")
                                    .note(None, "for example `#[unsafe(link_section = \".dma\")]`"),
                            );
                        } else if let Some((p, why)) = reserved_section(&name) {
                            diags.push(
                                Diag::error(*at, format!("a variable can't go in the section `{name}`: {why}"))
                                    .note(None, format!("`{p}` and the sections named after it are the toolchain's, even in `unsafe`"))
                                    .help("give the section a name of its own, such as `.kl_dma`"),
                            );
                        } else {
                            g.section = Some(name);
                        }
                    }
                    _ => diags.error(a.span, "`link_section` takes the section's name: `#[unsafe(link_section = \".dma\")]`"),
                }
            }
            "align" => {
                not_unsafe(a, diags);
                seen.push((n, a.span));
                if a.value.is_some() {
                    diags.error(a.span, "`#[align(N)]` takes the alignment in parentheses, not `=`");
                    continue;
                }
                g.align = a.args.as_deref().and_then(|args| align_arg("align", args, a.span, diags));
                if a.args.is_none() {
                    diags.error(a.span, "`#[align]` takes the alignment in bytes: `#[align(32)]`");
                }
            }
            "repr" => {
                not_unsafe(a, diags);
                diags.push(
                    Diag::error(a.span, "`#[repr(...)]` goes on a struct, not on a variable")
                        .help("to align a variable, write `#[align(N)]`"),
                );
            }
            _ => {
                not_unsafe(a, diags);
                unknown(a, "a top-level variable", &["#[unsafe(link_section = \"NAME\")]", "#[align(N)]"], diags)
            }
        }
    }
    g
}

/// A function's attributes: only `#[intrinsic]`, in klc's own libraries
/// (`library`). True for an intrinsic.
pub fn fn_attrs(attrs: &[Attr], library: bool, diags: &mut Diags) -> bool {
    let mut intrinsic = false;
    for a in attrs {
        not_unsafe(a, diags);
        match a.name.name.as_str() {
            "intrinsic" if library => {
                if a.args.is_some() || a.value.is_some() {
                    diags.error(a.span, "`#[intrinsic]` takes no arguments");
                }
                intrinsic = true;
            }
            "intrinsic" => {
                diags.push(
                    Diag::error(a.span, "`#[intrinsic]` is for klc's own libraries: klc builds the function's body itself")
                        .help("the CPU's intrinsics are in `use cpu;`"),
                );
                // Taken as one all the same: no second message about its
                // missing body.
                intrinsic = true;
            }
            "repr" | "link_section" | "align" => diags.push(Diag::error(a.span, format!("`#[{}]` doesn't go on a function", a.name.name)).note(
                None,
                "`#[repr(...)]` goes on a struct, `#[link_section]` and `#[align]` on a top-level variable",
            )),
            _ => {
                let known: &[&str] = if library { &["#[intrinsic]"] } else { &[] };
                if known.is_empty() {
                    diags.push(Diag::error(a.name.span, format!("unknown attribute `{}` on a function", a.name.name)).note(None, "Kl's functions take no attributes"));
                } else {
                    unknown(a, "a function", known, diags);
                }
            }
        }
    }
    intrinsic
}

/// An attribute as written, in the formatter's spacing (`#[repr(C,
/// packed)]`, `#[unsafe(link_section = ".dma")]`): for `klc doc`.
pub fn shown(a: &Attr) -> String {
    fn args(xs: &[AttrArg]) -> String {
        let parts: Vec<String> = xs
            .iter()
            .map(|x| match x {
                AttrArg::Word(w) => w.name.clone(),
                AttrArg::Int(n, _) => n.to_string(),
                AttrArg::Call(w, inner, _) => format!("{}({})", w.name, args(inner)),
            })
            .collect();
        parts.join(", ")
    }
    let mut s = a.name.name.clone();
    if let Some(xs) = &a.args {
        s.push_str(&format!("({})", args(xs)));
    }
    if let Some((v, _)) = &a.value {
        s.push_str(&format!(" = \"{}\"", String::from_utf8_lossy(v)));
    }
    if a.unsafe_.is_some() {
        s = format!("unsafe({s})");
    }
    format!("#[{s}]")
}

/// The traits `#[derive(A, B)]` names on a struct or an enum (milestone W,
/// plan §25.4), in order, once each; the other attributes of an enum
/// (`on`) are reported (a struct's are `struct_repr`'s).
pub fn derives(attrs: &[Attr], on: &str, diags: &mut Diags) -> Vec<crate::ast::Ident> {
    let mut out: Vec<crate::ast::Ident> = Vec::new();
    for a in attrs {
        if a.name.name != "derive" {
            if on == "an enum" && a.name.name != "allow" {
                not_unsafe(a, diags);
                unknown(a, on, &["#[derive(...)]", "#[allow(all_zero_drop)]"], diags);
            }
            continue;
        }
        not_unsafe(a, diags);
        let Some(args) = &a.args else {
            diags.push(Diag::error(a.span, "`#[derive]` needs the traits to derive: `#[derive(PartialOrd, Ord)]`"));
            continue;
        };
        if a.value.is_some() {
            diags.error(a.span, "`#[derive(...)]` takes no `=`");
        }
        for arg in args {
            match arg {
                AttrArg::Word(w) => {
                    if let Some(prev) = out.iter().find(|x| x.name == w.name) {
                        diags.push(Diag::error(w.span, format!("`{}` is derived twice", w.name)).note(Some(prev.span), "the first is here"));
                        continue;
                    }
                    out.push(w.clone());
                }
                AttrArg::Int(_, sp) | AttrArg::Call(_, _, sp) => diags.push(Diag::error(*sp, "`#[derive(...)]` takes the names of traits: `#[derive(PartialOrd, Ord)]`")),
            }
        }
    }
    out
}

/// `#[allow(all_zero_drop)]` on a struct or an enum (milestone A, plan
/// §27.4.1, Rust's spelling of lint control): an all-zero value of the
/// type is meant to be "not live", so the warning at a literal that can
/// make one is silenced. The only lint klc knows.
pub fn allow_zero(attrs: &[Attr], diags: &mut Diags) -> bool {
    let mut on = false;
    for a in attrs.iter().filter(|a| a.name.name == "allow") {
        not_unsafe(a, diags);
        let Some(args) = &a.args else {
            diags.push(Diag::error(a.span, "`#[allow]` needs the lint to allow: `#[allow(all_zero_drop)]`"));
            continue;
        };
        if a.value.is_some() {
            diags.error(a.span, "`#[allow(...)]` takes no `=`");
        }
        for arg in args {
            match arg {
                AttrArg::Word(w) if w.name == "all_zero_drop" => on = true,
                AttrArg::Word(w) => diags.push(
                    Diag::error(w.span, format!("unknown lint `{}`", w.name))
                        .note(None, "klc has one lint to allow: `all_zero_drop` (an all-zero value of a type with a `Drop` is meant to be \"not live\")")
                        .did_you_mean(&w.name, w.span, ["all_zero_drop"].into_iter()),
                ),
                AttrArg::Int(_, sp) | AttrArg::Call(_, _, sp) => diags.push(Diag::error(*sp, "`#[allow(...)]` takes the name of a lint: `#[allow(all_zero_drop)]`")),
            }
        }
    }
    on
}
