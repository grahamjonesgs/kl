//! Attributes (milestone H): `#[repr(packed)]`, `#[repr(align(N))]` and
//! `#[repr(C)]` on a struct; `#[link_section = ".name"]` and `#[align(N)]`
//! on a top-level variable; `#[intrinsic]` on a function of klc's own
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
    pub packed: bool,
    pub align: Option<u128>,
}

/// What a top-level variable's attributes say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalAttrs {
    pub section: Option<String>,
    pub align: Option<u128>,
}

fn unknown(a: &Attr, on: &str, known: &[&str], diags: &mut Diags) {
    diags.push(
        Diag::error(a.name.span, format!("unknown attribute `{}` on {on}", a.name.name))
            .note(None, format!("{on} takes {}", known.join(", ")))
            .did_you_mean(&a.name.name, a.name.span, known.iter().map(|k| k.trim_start_matches("#[").split(['(', ' ', ']']).next().unwrap_or(k))),
    );
}

/// `N` of `align(N)`: a power of two from 1 to MAX_ALIGN.
fn align_arg(name: &str, args: &[AttrArg], span: Span, diags: &mut Diags) -> Option<u128> {
    match args {
        [AttrArg::Int(n, at)] => {
            if !n.is_power_of_two() || *n > MAX_ALIGN {
                diags.push(
                    Diag::error(*at, format!("`{name}({n})`: an alignment must be a power of two from 1 to {MAX_ALIGN}"))
                        .note(None, "for example `align(8)`, `align(32)` (a cache line) or `align(512)` (an SD sector)"),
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
/// packed)]`, `#[repr(align(N))]`, `#[repr(C, align(N))]`.
pub fn struct_repr(attrs: &[Attr], diags: &mut Diags) -> Repr {
    let mut r = Repr::default();
    let mut seen_repr: Option<Span> = None;
    let mut packed_at: Option<Span> = None;
    let mut align_at: Option<Span> = None;
    for a in attrs {
        if a.name.name != "repr" {
            unknown(a, "a struct", &["#[repr(C)]", "#[repr(packed)]", "#[repr(align(N))]"], diags);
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
        for arg in args {
            match arg {
                // Every Kl struct has C's layout already (milestone F).
                AttrArg::Word(w) if w.name == "C" => {}
                AttrArg::Word(w) if w.name == "packed" => {
                    packed_at = Some(w.span);
                    r.packed = true;
                }
                AttrArg::Call(w, inner, span) if w.name == "packed" => {
                    if !matches!(inner.as_slice(), [AttrArg::Int(1, _)]) {
                        diags.push(
                            Diag::error(*span, "only `packed` (alignment 1) is supported, not `packed(N)`")
                                .help("write `#[repr(packed)]`, and `#[align(N)]` on a variable that must be N-aligned"),
                        );
                    }
                    packed_at = Some(w.span);
                    r.packed = true;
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

/// A top-level variable's attributes: `#[link_section = ".name"]` and
/// `#[align(N)]`.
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
                match (&a.value, &a.args) {
                    (Some((text, at)), None) => {
                        let ok = !text.is_empty() && text.iter().all(|&c| c.is_ascii_graphic() && c != b'"' && c != b'\\' && c != b',');
                        if ok {
                            g.section = Some(String::from_utf8_lossy(text).into_owned());
                        } else {
                            diags.push(
                                Diag::error(*at, "a section's name must be printable ASCII without spaces, quotes, backslashes or commas")
                                    .note(None, "for example `#[link_section = \".dma\"]`"),
                            );
                        }
                    }
                    _ => diags.error(a.span, "`link_section` takes the section's name: `#[link_section = \".dma\"]`"),
                }
            }
            "align" => {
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
                diags.push(
                    Diag::error(a.span, "`#[repr(...)]` goes on a struct, not on a variable")
                        .help("to align a variable, write `#[align(N)]`"),
                );
            }
            _ => unknown(a, "a top-level variable", &["#[link_section = \"NAME\"]", "#[align(N)]"], diags),
        }
    }
    g
}

/// A function's attributes: only `#[intrinsic]`, in klc's own libraries
/// (`library`). True for an intrinsic.
pub fn fn_attrs(attrs: &[Attr], library: bool, diags: &mut Diags) -> bool {
    let mut intrinsic = false;
    for a in attrs {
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
/// packed)]`, `#[link_section = ".dma"]`): for `klc doc`.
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
    let mut s = format!("#[{}", a.name.name);
    if let Some(xs) = &a.args {
        s.push_str(&format!("({})", args(xs)));
    }
    if let Some((v, _)) = &a.value {
        s.push_str(&format!(" = \"{}\"", String::from_utf8_lossy(v)));
    }
    s.push(']');
    s
}
