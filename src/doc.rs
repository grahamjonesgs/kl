//! `klc doc` (milestone G): reference pages from doc comments, and `klc
//! test --doc`, which compiles and runs their examples.
//!
//! - `klc doc FILE.kl [-o DIR] [--private]` documents a program or module
//!   and every module it uses (klc's libraries included): an index page,
//!   a page per module, a page of the built-ins and a page of each
//!   module's source, in DIR (default `kldoc`).
//! - `klc doc --lib [-o DIR] [--private]` documents klc's built-in
//!   libraries and the built-ins.
//! - `--fragment OUT.html` writes one HTML fragment instead (the guide's
//!   appendix: tools/build-guide-html.py), with links within it and, with
//!   `--source-url URL`, source links to URL + PATH + `#LLINE`.
//!
//! What is documented: a module's `pub` items (all with `--private`, but
//! never `test fn`s or handlers): functions, structs with their fields,
//! enums with their variants, constants (`let`) and variables (`var`), and
//! a type's methods and associated functions under it. Devices are
//! global, so always documented, as tables of registers (lib/board.kl's
//! page is the board's register map).
//!
//! Doc comments: the `///` lines just above an item (a field, a variant, a
//! register, a device), and a module's introduction, the `//!` lines at the
//! top of its file (before its first item). They are Markdown
//! (markdown.rs). The program is parsed and its modules found (modules.rs),
//! but not type-checked: signatures are shown as written.
//!
//! Doc tests: a fenced code block with no language or `kl` is a Kl example.
//! `klc test --doc FILE.kl` (or `--lib`) builds each and runs it: it passes
//! if it exits with status 0 (so `assert_eq` in an example checks it). An
//! example with `fn main` is a whole program; any other is the body of a
//! `fn main` (the `use` lines at its top stay outside it), and a module's
//! example gets `use MODULE;` if it doesn't say it. ```` ```kl no_run ````
//! is built but not run, ```` ```kl fragment ```` (or `ignore`) neither;
//! ```` ```text ```` and other languages are not Kl.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::ast::{self, Item as AstItem, TypeExpr, TypeExprKind, ViewKw};
use crate::diag::{Diags, Source, Span};
use crate::doc_builtins;
use crate::markdown;
use crate::modules::{Files, Modules};

/// A doc comment: its Markdown, and the source line (1-based) of each of
/// its lines.
#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub text: String,
    pub lines: Vec<usize>,
}

impl Doc {
    fn push(&mut self, line: &str, at: usize) {
        if !self.lines.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(line);
        self.lines.push(at);
    }
}

/// Where a link goes: a module's page (by index in `Set::pages`) or the
/// built-ins page, and an anchor there.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub page: Option<usize>,
    pub anchor: String,
}

/// A piece of a signature: its text, its colour class (markdown::tokens's
/// classes, "" for none) and where it links.
#[derive(Clone, Debug)]
pub struct Piece {
    pub text: String,
    pub class: &'static str,
    pub link: Option<Link>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Const,
    Var,
    Struct,
    /// A union (milestone Q2).
    Union,
    Enum,
    Fn,
    Method,
    /// A trait (milestone W).
    Trait,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Const => "constant",
            Kind::Var => "variable",
            Kind::Struct => "struct",
            Kind::Union => "union",
            Kind::Enum => "enum",
            Kind::Fn => "function",
            Kind::Method => "method",
            Kind::Trait => "trait",
        }
    }
}

/// A field, a variant.
#[derive(Clone, Debug)]
pub struct Member {
    pub name: String,
    pub id: String,
    pub sig: Vec<Piece>,
    pub doc: Doc,
    pub line: usize,
    /// The page whose source holds it, if not its item's (an `impl` in
    /// another module, milestone W's review).
    pub at: Option<usize>,
}

/// A documented item.
#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    /// Its name for doc tests and the search: `text.trim`,
    /// `text.Split.next`.
    pub full: String,
    pub id: String,
    pub sig: Vec<Piece>,
    pub doc: Doc,
    pub line: usize,
    pub public: bool,
    /// Fields or variants.
    pub members: Vec<Member>,
    /// A type's methods and associated functions.
    pub methods: Vec<Item>,
    /// `unsafe`, `C function`, `exported to C`, `associated function`.
    pub badges: Vec<&'static str>,
    /// A type's trait implementations: its `impl`s, in any module, and its
    /// derives (milestone W's review, T12).
    pub impls: Vec<Member>,
    /// A type's "Automatic" traits (milestone X): the prelude's it has
    /// without an `impl`, as linked pieces (`automatic`); none for others.
    pub auto: Vec<Piece>,
}

#[derive(Clone, Debug)]
pub struct RegField {
    pub name: String,
    /// `3` or `7..4`.
    pub bits: String,
    pub ty: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Reg {
    pub name: String,
    pub id: String,
    pub offset: u128,
    /// As declared: `RW u12`, `W u16, R u32`, `W`.
    pub modes: String,
    pub attrs: Vec<String>,
    pub fields: Vec<RegField>,
    /// The comment ending its line (lib/board.kl: the map's name).
    pub note: Option<String>,
    pub doc: Doc,
}

#[derive(Clone, Debug)]
pub struct Irq {
    pub name: String,
    pub id: String,
    pub source: u128,
    /// `Blit.status = 2`.
    pub ack: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Device {
    pub name: String,
    pub id: String,
    pub base: u128,
    pub doc: Doc,
    pub line: usize,
    pub regs: Vec<Reg>,
    pub irqs: Vec<Irq>,
    /// Its `// not generated: ...` lines (lib/board.kl).
    pub skipped: Vec<String>,
}

/// One module's page.
#[derive(Clone, Debug)]
pub struct Page {
    /// Its index in `Modules::list`.
    pub m: usize,
    pub name: String,
    /// The page's file, `text.html`, and its source page's.
    pub file: String,
    pub src_file: String,
    /// Its path as klc shows it: `lib/text.kl`, `shapes.kl`.
    pub path: String,
    pub builtin: bool,
    /// The program's file (it has `fn main`).
    pub program: bool,
    pub intro: Doc,
    pub items: Vec<Item>,
    pub devices: Vec<Device>,
    /// How many items were left out for not being `pub`.
    pub hidden: usize,
    pub text: String,
}

/// Everything documented.
pub struct Set {
    /// The program's directory as klc shows paths (`dir/`), or "" (the
    /// fragment's source links are relative to it).
    pub base_dir: String,
    pub pages: Vec<Page>,
    /// `--lib`: klc's libraries.
    pub lib: bool,
    pub private: bool,
    /// What each name (an item's, a type's member's `TYPE::name`) links to.
    targets: HashMap<String, Link>,
    mods: Modules,
}

const PRIMITIVES: &[&str] = &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f64", "bool", "str", "String"];

fn builtin_link(name: &str) -> Option<Link> {
    doc_builtins::find(name).map(|b| Link { page: None, anchor: b.id.to_string() })
}

/// Lines of a file, without line ends.
fn lines_of(text: &str) -> Vec<&str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect()
}

/// A doc comment line's text, if `l` is one (`///`, not `////`).
fn doc_line(l: &str) -> Option<&str> {
    let t = l.trim_start();
    let d = t.strip_prefix("///")?;
    if d.starts_with('/') {
        return None;
    }
    Some(d.strip_prefix(' ').unwrap_or(d))
}

/// The `///` lines just above line `line` (1-based).
fn doc_above(lines: &[&str], line: usize) -> Doc {
    // Attributes (`#[repr(packed)]`, milestone H) between the comment and
    // the item.
    let mut end = line.saturating_sub(1);
    while end > 0 && lines.get(end - 1).is_some_and(|l| l.trim_start().starts_with("#[")) {
        end -= 1;
    }
    let mut k = end;
    while k > 0 && doc_line(lines[k - 1]).is_some() {
        k -= 1;
    }
    let mut d = Doc::default();
    for (j, l) in lines.iter().enumerate().take(end).skip(k) {
        d.push(doc_line(l).unwrap_or(""), j + 1);
    }
    d
}

/// A member's (a field's, a variant's, a trait's item's) doc comment, on
/// line `ml` of the item on line `item`: none on the item's own line
/// (`pub struct Enumerate<I> { iter: I, n: i64 }`), whose comment is the
/// item's (the tools review of I-b, NIT 2).
fn member_doc(lines: &[&str], ml: usize, item: usize) -> Doc {
    if ml <= item { Doc::default() } else { doc_above(lines, ml) }
}

/// A module's introduction: the `//!` lines of the comments at its top.
fn intro_of(lines: &[&str]) -> Doc {
    let mut d = Doc::default();
    let mut gap = false;
    for (j, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if let Some(r) = t.strip_prefix("//!") {
            if gap && !d.lines.is_empty() {
                d.push("", j + 1);
            }
            gap = false;
            d.push(r.strip_prefix(' ').unwrap_or(r), j + 1);
        } else if t.starts_with("//") || t.is_empty() {
            gap = gap || !t.is_empty();
        } else {
            break;
        }
    }
    d
}

/// Text of a span.
fn span_text(src: &Source, sp: Span) -> &str {
    let f = src.file(sp.lo);
    let lo = (sp.lo as usize).saturating_sub(f.base).min(f.text.len());
    let hi = (sp.hi as usize).saturating_sub(f.base).clamp(lo, f.text.len());
    f.text.get(lo..hi).unwrap_or("")
}

fn line_of(src: &Source, sp: Span) -> usize {
    src.locate(sp.lo).1
}

/// `name` made safe for a file name.
fn file_safe(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    if s.is_empty() { "module".into() } else { s }
}

pub struct Options {
    pub input: Option<PathBuf>,
    pub lib: bool,
    pub private: bool,
}

/// The text of the libraries' program: one that uses each.
fn lib_root() -> String {
    crate::driver::LIBRARY_NAMES.iter().map(|n| format!("use {n};\n")).collect()
}

/// Load and document. On a syntax error or a module that can't be found,
/// the rendered diagnostics.
pub fn collect(opts: &Options) -> Result<Set, String> {
    let (path, text) = if opts.lib {
        ("<klc's libraries>".to_string(), lib_root())
    } else {
        let input = opts.input.as_ref().ok_or("no input file")?;
        let text = match crate::driver::read_file(input) {
            Some(Ok(t)) => t,
            Some(Err(e)) => return Err(format!("klc: can't read {}: {e}", input.display())),
            None => return Err(format!("klc: can't read {}: no such file", input.display())),
        };
        (input.display().to_string(), text)
    };
    let none = |_: &Path| None;
    let files = if opts.lib {
        Files { library: &crate::driver::library, read: &none, context: &[] }
    } else {
        Files { library: &crate::driver::library, read: &crate::driver::read_file, context: &[] }
    };
    let mut src = Source::new(path, text);
    let mut diags = Diags::default();
    // (Milestone J's library whole, whatever the program names: plan
    // §30.7.)
    let module = crate::jlib::with_all(|| crate::modules::load(&files, &mut src, &mut diags));
    if diags.has_errors() {
        return Err(diags.render_all(&src));
    }
    Ok(build(module, &src, opts))
}

/// The pages of a loaded program.
fn build(module: ast::Module, src: &Source, opts: &Options) -> Set {
    let mods = module.mods.clone();
    let has_main = module.items.iter().any(|i| matches!(i, AstItem::Fn(f) if f.name.name == "main" && f.method.is_none()));
    let first = if opts.lib { 1 } else { 0 };
    let mut pages: Vec<Page> = Vec::new();
    let mut used_files: Vec<String> = vec!["index".into(), "builtins".into()];
    for (m, info) in mods.list.iter().enumerate().skip(first) {
        // The prelude (milestone W) has no page of its own (the built-ins
        // page shows it); lib/cmp.kl has one when the program uses it, and
        // so (milestone I; the tools review's T1) have lib/ops.kl and
        // lib/num.kl (`use ops;` in the program or one of its modules,
        // klc's `fixed` among them; `--lib`'s program uses every library).
        let paged = [crate::modules::CMP, "$ops", "$num", "$iter"].contains(&info.name.as_str());
        if crate::modules::internal(&info.name) && !(paged && mods.list.iter().any(|x| x.uses.iter().any(|(_, d, _)| *d == Some(m)) && !crate::modules::internal(&x.name))) {
            continue;
        }
        let info = &crate::modules::ModInfo { name: crate::modules::shown_key(&format!("{}.", info.name)).trim_end_matches('.').to_string(), ..info.clone() };
        let mut base = file_safe(&info.name);
        while used_files.contains(&base) {
            base.push_str("-module");
        }
        used_files.push(base.clone());
        let ftext = src.files.get(m).map_or(String::new(), |f| f.text.clone());
        pages.push(Page {
            m,
            name: info.name.clone(),
            file: format!("{base}.html"),
            src_file: format!("{base}.kl.html"),
            path: info.path.clone(),
            builtin: info.builtin,
            program: m == 0 && has_main,
            intro: intro_of(&lines_of(&ftext)),
            items: Vec::new(),
            devices: Vec::new(),
            hidden: 0,
            text: ftext,
        });
    }
    if opts.lib {
        pages.sort_by(|a, b| a.name.cmp(&b.name));
    }
    let page_of = |m: usize| pages.iter().position(|p| p.m == m);

    // First the names, so that signatures can link to any page.
    let mut targets: HashMap<String, Link> = HashMap::new();
    let shown = |public: bool| public || opts.private;
    for it in &module.items {
        let m = mods.at(item_span(it).lo);
        let Some(p) = page_of(m) else { continue };
        let link = |a: String| Some(Link { page: Some(p), anchor: a });
        match it {
            AstItem::Struct(s) if shown(s.public) => {
                let n = bare(&s.name.name);
                targets.insert(s.name.name.clone(), link(format!("struct.{n}")).unwrap());
                for f in &s.fields {
                    targets.insert(format!("{}::{}", s.name.name, f.name.name), link(format!("field.{n}.{}", f.name.name)).unwrap());
                }
            }
            AstItem::Enum(e) if shown(e.public) => {
                let n = bare(&e.name.name);
                targets.insert(e.name.name.clone(), link(format!("enum.{n}")).unwrap());
                for v in &e.variants {
                    targets.insert(format!("{}::{}", e.name.name, v.name.name), link(format!("variant.{n}.{}", v.name.name)).unwrap());
                }
            }
            AstItem::Fn(f) if f.test.is_none() && f.method.is_none() && shown(f.public) => {
                targets.insert(f.name.name.clone(), link(format!("fn.{}", bare(&f.name.name))).unwrap());
            }
            // A trait (milestone W's review, T12): a bound or an `impl`
            // naming it links to its entry.
            AstItem::Trait(t) if shown(t.public) => {
                targets.insert(t.name.name.clone(), link(format!("trait.{}", bare(&t.name.name))).unwrap());
            }
            // An inherent constant (milestone I, IB2: keyed `Type::NAME`):
            // under its type, with its functions (the tools review's T8).
            AstItem::Global(g) if shown(g.public) && g.owner.is_some() => {}
            AstItem::Global(g) if shown(g.public) => {
                let k = if g.mutable || g.extern_.is_some() { "var" } else { "const" };
                targets.insert(g.name.name.clone(), link(format!("{k}.{}", bare(&g.name.name))).unwrap());
            }
            AstItem::Device(d) => {
                targets.insert(d.name.name.clone(), link(format!("device.{}", d.name.name)).unwrap());
                for r in &d.regs {
                    targets.insert(format!("{}::{}", d.name.name, r.name.name), link(format!("reg.{}.{}", d.name.name, r.name.name)).unwrap());
                }
            }
            _ => {}
        }
    }
    // Methods and inherent constants, under their types (only those of
    // documented types).
    for it in &module.items {
        if let AstItem::Global(g) = it
            && g.owner.is_some()
            && shown(g.public)
            && let Some((ty, name)) = g.name.name.rsplit_once("::")
            && let Some(tl) = targets.get(ty).cloned()
        {
            targets.insert(g.name.name.clone(), Link { page: tl.page, anchor: format!("const.{}.{name}", bare(ty)) });
        }
    }
    for it in &module.items {
        if let AstItem::Fn(f) = it
            && let Some(md) = &f.method
            && f.test.is_none()
            && shown(f.public)
            && let Some((ty, name)) = f.name.name.rsplit_once("::")
            && let Some(tl) = targets.get(ty).cloned()
        {
            targets.insert(f.name.name.clone(), Link { page: tl.page, anchor: format!("method.{}.{name}", md.ty.name) });
        }
    }

    let base_dir = match &opts.input {
        Some(i) if !opts.lib => i.parent().map(|d| d.display().to_string()).filter(|d| !d.is_empty()).map_or(String::new(), |d| format!("{d}/")),
        _ => String::new(),
    };
    let mut set = Set { base_dir, pages, lib: opts.lib, private: opts.private, targets, mods };
    // The program's types as the checker sees them, for their "Automatic"
    // traits (milestone X): only the declarations are resolved, and their
    // errors are left to `klc build`; a type with one in its declaration
    // gets no "Automatic" (the verification's N4: klc refuses the type).
    let mut decl_diags = Diags::default();
    let g = crate::names::collect(&module, crate::check::CheckOptions::default(), &mut decl_diags);
    let errs: Vec<Span> = decl_diags.list.iter().filter(|d| !d.warning).map(|d| d.span).collect();
    // What each function does with its closures (milestone J, plan §30.9):
    // the program checked (only when it has an `Fn` bound; nothing on an
    // error), the call-only and result-only parameters by function key.
    let closure_notes = closure_notes(&module, &g);
    let refused = |lo: u32, hi: u32| errs.iter().any(|e| e.lo >= lo && e.lo < hi);
    // Then the items.
    let mut methods: Vec<(String, Item)> = Vec::new();
    for it in &module.items {
        let m = set.mods.at(item_span(it).lo);
        let Some(p) = set.pages.iter().position(|pg| pg.m == m) else { continue };
        let lines_owned = set.pages[p].text.clone();
        let lines = lines_of(&lines_owned);
        let modname = set.pages[p].name.clone();
        let program = set.pages[p].program;
        let full = |n: &str| if program { n.to_string() } else { format!("{modname}.{n}") };
        match it {
            AstItem::Fn(f) if f.test.is_some() => {}
            // Traits and their `impl`s (milestone W): W4.
            AstItem::Fn(f) if f.method.as_ref().is_some_and(|m| m.trait_.is_some()) => {}
            // A trait (milestone W): its signature, its methods (members:
            // each declaration as written), and its implementations in the
            // program and its modules.
            AstItem::Trait(t) => {
                if !shown(t.public) {
                    set.pages[p].hidden += 1;
                    continue;
                }
                let name = bare(&t.name.name).to_string();
                let line = line_of(src, t.name.span);
                let mut sig = kw_pieces(t.public, &["trait"]);
                sig.push(piece(&name, "dev", None));
                // Its parameters with their defaults (milestone I).
                if !t.params.is_empty() {
                    let ps: Vec<String> = t.params.iter().map(|tp| match &tp.default {
                        Some(d) => format!("{} = {}", tp.name.name, crate::modules::shown_key(&crate::parser::type_text(d))),
                        None => tp.name.name.clone(),
                    }).collect();
                    sig.push(piece(&format!("<{}>", ps.join(", ")), "", None));
                }
                if !t.supers.is_empty() {
                    let ss: Vec<String> = t.supers.iter().map(|x| crate::modules::shown_key(&crate::parser::bound_text(x)).into_owned()).collect();
                    sig.push(piece(&format!(": {}", ss.join(" + ")), "", None));
                }
                let mut members = Vec::new();
                // Its associated types and constants first (milestone I).
                // (Each as written, from `type` or `let` to its `;`.)
                for a in &t.assoc {
                    let ml = line_of(src, a.name.span);
                    let text = crate::modules::shown_key(span_text(src, a.span)).into_owned();
                    members.push(Member { name: a.name.name.clone(), id: format!("type.{name}.{}", a.name.name), sig: init_pieces(&text), doc: member_doc(&lines, ml, line), line: ml, at: None });
                }
                for c in &t.consts {
                    let ml = line_of(src, c.name.span);
                    let text = crate::modules::shown_key(span_text(src, c.span)).into_owned();
                    members.push(Member { name: c.name.name.clone(), id: format!("const.{name}.{}", c.name.name), sig: init_pieces(&text), doc: member_doc(&lines, ml, line), line: ml, at: None });
                }
                for m in &t.methods {
                    let ml = line_of(src, m.span);
                    // The declaration from its line to its body or `;` (it
                    // may go on over lines), its `where` laid out as
                    // rustfmt does (the verification's NIT 16).
                    let text = decl_text(&lines, ml);
                    // (What it does with its closure parameters, as each
                    // `impl` must: milestone J.)
                    let mut doc = member_doc(&lines, ml, line);
                    if let Some(notes) = closure_notes.get(&format!("trait:{}.{}", t.name.name, m.name)) {
                        for (_, n) in notes {
                            doc.text.push_str(&format!("\n\n`{n}`."));
                        }
                    }
                    members.push(Member { name: m.name.clone(), id: format!("method.{name}.{}", m.name), sig: vec![piece(&text, "", None)], doc, line: ml, at: None });
                }
                // Whether it can be `dyn`, and the methods a trait object
                // has (milestone Y, plan §36.11).
                let mut tdoc = doc_above(&lines, line);
                if let Some(&tid) = g.trait_ids.get(&t.name.name) {
                    let d = g.defs();
                    let note = match crate::dynobj::trait_refusal(tid, &d) {
                        Some((why, _)) => format!("Can't be `dyn`: {why}."),
                        None => {
                            // The form with what a dyn type must write (its
                            // arguments, its associated types' bindings) and
                            // the supertraits whose methods it calls too
                            // (the built review's tools NIT 2).
                            let td = &g.traits.defs[tid.0];
                            let mut args: Vec<String> = td.params.iter().map(|&p| g.params[p].name.clone()).collect();
                            // (The associated types a dyn type must bind: its own
                            // and its supertraits', as `check_dyn` asks: the
                            // verification's NIT 1.)
                            let bare = crate::types::DynTrait { inst: crate::types::TraitInst { trait_: tid, args: td.params.iter().map(|&p| crate::types::Type::Param(p)).collect(), bindings: Vec::new() }, supers: Vec::new() };
                            let mut bound: Vec<String> = Vec::new();
                            for (_, n) in crate::dynobj::unbound(&bare, &d) {
                                if !bound.contains(&n) {
                                    bound.push(n);
                                }
                            }
                            args.extend(bound.iter().map(|n| format!("{n} = ..")));
                            let form = if args.is_empty() { format!("dyn {name}") } else { format!("dyn {name}<{}>", args.join(", ")) };
                            let ms: Vec<String> = td.methods.iter().filter(|m| m.dispatch.slot()).map(|m| format!("`{}`", m.name)).collect();
                            let supers: Vec<String> = crate::dynobj::all_traits(tid, &d).into_iter().skip(1).filter(|s| g.traits.defs.get(s.0).is_some_and(|sd| sd.methods.iter().any(|m| m.dispatch.slot()))).map(|s| format!("`{}`'s", g.traits.name(s))).collect();
                            let and = if supers.is_empty() { String::new() } else { format!(" (and {})", supers.join(", ")) };
                            if ms.is_empty() { format!("Trait objects: `{form}`, with no method of its own to call{and}.") } else { format!("Trait objects: `{form}`, with {}{and}.", ms.join(", ")) }
                        }
                    };
                    if !tdoc.text.is_empty() {
                        tdoc.push("", line);
                    }
                    tdoc.push(&note, line);
                }
                // (Its implementations, in every module, come below.)
                set.pages[p].items.push(Item {
                    kind: Kind::Trait,
                    full: full(&name),
                    id: format!("trait.{name}"),
                    sig,
                    doc: tdoc,
                    line,
                    public: t.public,
                    members,
                    methods: Vec::new(),
                    badges: Vec::new(),
                    impls: Vec::new(),
                    auto: Vec::new(),
                    name,
                });
            }
            AstItem::Impl(_) => {}
            AstItem::Fn(f) if f.method.is_some() => {
                // Its type's targets hold it if it is shown (pub, or
                // --private) and its type is documented.
                if !set.targets.contains_key(&f.name.name) {
                    if !f.public {
                        set.pages[p].hidden += 1;
                    }
                    continue;
                }
                let (ty, name) = f.name.name.rsplit_once("::").unwrap();
                let tyname = &f.method.as_ref().unwrap().ty.name;
                let line = line_of(src, f.name.span);
                let mut badges = Vec::new();
                if f.method.as_ref().unwrap().recv.is_none() {
                    badges.push("associated function");
                }
                if f.unsafe_.is_some() {
                    badges.push("unsafe");
                }
                // A method of a generic `impl` with bounds (milestone U):
                // the block's header above its signature.
                let md = f.method.as_ref().unwrap();
                let mut sig = Vec::new();
                // (Milestone I: or a `where` clause, the verification's
                // MINOR 3.)
                // (Milestone LT3a: or its own lifetimes, `impl<'a> Lexer<'a>`,
                // which its signature names.)
                if md.generics.iter().any(|g| !g.bounds.is_empty()) || !md.wheres.is_empty() || !md.lifetimes.is_empty() {
                    sig.push(piece("impl", "kw", None));
                    sig.extend(set.lifetime_generics_pieces(src, &md.lifetimes, &md.generics));
                    let arg_lts = module.impls.iter().find(|h| h.ty.span == md.ty.span).map(|h| h.arg_lts.iter().map(|l| format!("'{}", l.name)).collect::<Vec<_>>()).unwrap_or_default();
                    let args: Vec<String> = arg_lts.into_iter().chain(md.args.iter().map(|a| a.name.clone())).collect();
                    let args = if args.is_empty() { String::new() } else { format!("<{}>", args.join(", ")) };
                    sig.push(piece(&format!(" {tyname}{args}"), "", None));
                    sig.extend(set.where_pieces(src, &md.wheres));
                    sig.push(piece("\n", "", None));
                }
                sig.extend(set.fn_sig(src, f, name, Some(ty)));
                let id = format!("method.{tyname}.{name}");
                let item = Item {
                    kind: Kind::Method,
                    name: name.to_string(),
                    full: full(&format!("{tyname}.{name}")),
                    members: param_members(&closure_notes, &f.name.name, &id, line),
                    id,
                    sig,
                    doc: doc_above(&lines, line),
                    line,
                    public: f.public,
                    methods: Vec::new(),
                    badges,
                    impls: Vec::new(),
                    auto: Vec::new(),
                };
                methods.push((ty.to_string(), item));
            }
            AstItem::Fn(f) => {
                if !shown(f.public) {
                    set.pages[p].hidden += 1;
                    continue;
                }
                let name = bare(&f.name.name).to_string();
                let line = line_of(src, f.name.span);
                let mut badges = Vec::new();
                match f.abi {
                    ast::FnAbi::Extern(_) => badges.push("C function"),
                    ast::FnAbi::Export(_) => badges.push("exported to C"),
                    ast::FnAbi::Intrinsic => badges.push("intrinsic"),
                    ast::FnAbi::Kl => {}
                }
                if f.unsafe_.is_some() {
                    badges.push("unsafe");
                }
                let item = Item {
                    kind: Kind::Fn,
                    full: full(&name),
                    id: format!("fn.{name}"),
                    sig: set.fn_sig(src, f, &name, None),
                    doc: doc_above(&lines, line),
                    line,
                    public: f.public,
                    members: param_members(&closure_notes, &f.name.name, &format!("fn.{name}"), line),
                    methods: Vec::new(),
                    badges,
                    impls: Vec::new(),
                    auto: Vec::new(),
                    name,
                };
                set.pages[p].items.push(item);
            }
            AstItem::Struct(s) => {
                if !shown(s.public) {
                    set.pages[p].hidden += 1;
                    continue;
                }
                let name = bare(&s.name.name).to_string();
                let line = line_of(src, s.name.span);
                // Milestone H: `#[repr(packed)]` and the like, as written.
                let mut sig: Vec<Piece> = s.attrs.iter().map(|a| piece(&format!("{}\n", crate::attrs::shown(a)), "kw", None)).collect();
                sig.extend(kw_pieces(s.public, &[if s.union.is_some() { "union" } else { "struct" }]));
                sig.push(piece(&name, "dev", None));
                sig.extend(set.marked_generics_pieces(&s.views, &s.lifetimes, &s.generics));
                let mut members = Vec::new();
                if s.fields.is_empty() {
                    sig.push(piece(" {}", "", None));
                } else {
                    sig.push(piece(" {\n", "", None));
                }
                for f in &s.fields {
                    let mut ms = vec![piece(&f.name.name, "", None), piece(": ", "", None)];
                    set.ty_pieces(src, &f.ty, None, &mut ms);
                    // A bitfield's width (milestone Q2); an unnamed one is
                    // in the signature only.
                    if let Some((n, _)) = f.bits {
                        ms.push(piece(" ", "", None));
                        ms.push(piece("bits", "kw", None));
                        ms.push(piece(&format!(" {n}"), "", None));
                    }
                    sig.push(piece("    ", "", None));
                    sig.extend(ms.iter().cloned());
                    sig.push(piece(",\n", "", None));
                    if f.bits.is_some() && f.name.name == "_" {
                        continue;
                    }
                    let fl = line_of(src, f.name.span);
                    members.push(Member { name: f.name.name.clone(), id: format!("field.{name}.{}", f.name.name), sig: ms, doc: member_doc(&lines, fl, line), line: fl, at: None });
                }
                if !s.fields.is_empty() {
                    sig.push(piece("}", "", None));
                }
                let hi = s.fields.iter().map(|f| f.ty.span.hi).max().unwrap_or(s.name.span.hi);
                let auto = if refused(s.name.span.lo, hi) { Vec::new() } else { automatic(&g, &s.name.name) };
                let item = Item {
                    kind: if s.union.is_some() { Kind::Union } else { Kind::Struct },
                    full: full(&name),
                    id: format!("struct.{name}"),
                    sig,
                    doc: doc_above(&lines, line),
                    line,
                    public: s.public,
                    members,
                    methods: Vec::new(),
                    // (Milestone V-b: marked `<'a>`, VB25.)
                    badges: if s.views.is_some() { vec!["view struct"] } else { Vec::new() },
                    impls: Vec::new(),
                    auto,
                    name,
                };
                set.pages[p].items.push(item);
            }
            AstItem::Enum(e) => {
                if !shown(e.public) {
                    set.pages[p].hidden += 1;
                    continue;
                }
                let name = bare(&e.name.name).to_string();
                let line = line_of(src, e.name.span);
                // `#[derive(...)]` as written, as a struct's attributes are
                // (milestone W's review, T15).
                let mut sig: Vec<Piece> = e.attrs.iter().map(|a| piece(&format!("{}\n", crate::attrs::shown(a)), "kw", None)).collect();
                sig.extend(kw_pieces(e.public, &["enum"]));
                sig.push(piece(&name, "dev", None));
                sig.extend(set.marked_generics_pieces(&e.views, &e.lifetimes, &e.generics));
                if let Some(t) = &e.tag {
                    sig.push(piece(": ", "", None));
                    set.ty_pieces(src, t, None, &mut sig);
                }
                sig.push(piece(if e.variants.is_empty() { " {}" } else { " {\n" }, "", None));
                let mut members = Vec::new();
                for v in &e.variants {
                    let mut ms = vec![piece(&v.name.name, "const", None)];
                    if let Some(fs) = &v.fields {
                        ms.push(piece("(", "", None));
                        for (k, t) in fs.iter().enumerate() {
                            if k > 0 {
                                ms.push(piece(", ", "", None));
                            }
                            set.ty_pieces(src, t, None, &mut ms);
                        }
                        ms.push(piece(")", "", None));
                    }
                    if let Some((_, sp)) = &v.value {
                        ms.push(piece(" = ", "", None));
                        ms.push(piece(span_text(src, *sp), "num", None));
                    }
                    sig.push(piece("    ", "", None));
                    sig.extend(ms.iter().cloned());
                    sig.push(piece(",\n", "", None));
                    let vl = line_of(src, v.name.span);
                    members.push(Member { name: v.name.name.clone(), id: format!("variant.{name}.{}", v.name.name), sig: ms, doc: member_doc(&lines, vl, line), line: vl, at: None });
                }
                if !e.variants.is_empty() {
                    sig.push(piece("}", "", None));
                }
                let hi = e.variants.iter().flat_map(|v| v.fields.iter().flatten().map(|t| t.span.hi).chain([v.name.span.hi])).max().unwrap_or(e.name.span.hi);
                let auto = if refused(e.name.span.lo, hi) { Vec::new() } else { automatic(&g, &e.name.name) };
                let item = Item {
                    kind: Kind::Enum,
                    full: full(&name),
                    id: format!("enum.{name}"),
                    sig,
                    doc: doc_above(&lines, line),
                    line,
                    public: e.public,
                    members,
                    methods: Vec::new(),
                    // (Milestone V-b: marked `<'a>`, VB25.)
                    badges: if e.views.is_some() { vec!["view enum"] } else { Vec::new() },
                    impls: Vec::new(),
                    auto,
                    name,
                };
                set.pages[p].items.push(item);
            }
            // An inherent constant (milestone I): with its type's
            // functions, `pub let ONE: Fixed = ...;`.
            AstItem::Global(g) if g.owner.is_some() => {
                if !set.targets.contains_key(&g.name.name) {
                    if !g.public {
                        set.pages[p].hidden += 1;
                    }
                    continue;
                }
                let (ty, name) = g.name.name.rsplit_once("::").unwrap();
                let tyname = bare(ty).to_string();
                let line = line_of(src, g.name.span);
                let mut sig = kw_pieces(g.public, &["let"]);
                sig.push(piece(name, "", None));
                if let Some(t) = &g.ty {
                    sig.push(piece(": ", "", None));
                    set.ty_pieces(src, t, Some(ty), &mut sig);
                }
                sig.push(piece(" = ", "", None));
                sig.extend(init_pieces(span_text(src, g.init.span)));
                sig.push(piece(";", "", None));
                let item = Item {
                    kind: Kind::Const,
                    name: name.to_string(),
                    full: full(&format!("{tyname}.{name}")),
                    id: format!("const.{tyname}.{name}"),
                    sig,
                    doc: doc_above(&lines, line),
                    line,
                    public: g.public,
                    members: Vec::new(),
                    methods: Vec::new(),
                    badges: vec!["inherent constant"],
                    impls: Vec::new(),
                    auto: Vec::new(),
                };
                methods.push((ty.to_string(), item));
            }
            AstItem::Global(g) => {
                if !shown(g.public) {
                    set.pages[p].hidden += 1;
                    continue;
                }
                let name = bare(&g.name.name).to_string();
                let line = line_of(src, g.name.span);
                let words: &[&str] = match (g.mutable, g.shared.is_some(), g.extern_.is_some()) {
                    // A C global (milestone Q2).
                    (false, _, true) => &["extern", "let"],
                    (true, _, true) => &["extern", "var"],
                    (false, _, false) => &["let"],
                    (true, false, false) => &["var"],
                    (true, true, false) => &["shared", "var"],
                };
                // Milestone H (review): `#[align(N)]` and the section, as
                // written, as a struct's attributes are.
                let mut sig: Vec<Piece> = g.attrs.iter().map(|a| piece(&format!("{}\n", crate::attrs::shown(a)), "kw", None)).collect();
                sig.extend(kw_pieces(g.public, words));
                sig.push(piece(&name, "", None));
                if let Some(t) = &g.ty {
                    sig.push(piece(": ", "", None));
                    set.ty_pieces(src, t, None, &mut sig);
                }
                if g.extern_.is_none() {
                    sig.push(piece(" = ", "", None));
                    sig.extend(init_pieces(span_text(src, g.init.span)));
                }
                sig.push(piece(";", "", None));
                let var = g.mutable || g.extern_.is_some();
                let item = Item {
                    kind: if var { Kind::Var } else { Kind::Const },
                    full: full(&name),
                    id: format!("{}.{name}", if var { "var" } else { "const" }),
                    sig,
                    doc: doc_above(&lines, line),
                    line,
                    public: g.public,
                    members: Vec::new(),
                    methods: Vec::new(),
                    badges: if g.extern_.is_some() { vec!["C global"] } else { Vec::new() },
                    impls: Vec::new(),
                    auto: Vec::new(),
                    name,
                };
                set.pages[p].items.push(item);
            }
            AstItem::Device(d) => {
                let dev = device_doc(src, d, &lines);
                set.pages[p].devices.push(dev);
            }
            AstItem::Interrupt(_) | AstItem::Every(_) => {}
        }
    }
    // Trait implementations (milestone W's review, T12): each `impl`, of
    // the program and its modules, on its trait's entry and on its type's
    // (an `impl` of the prelude's trait on its type's only); each derive on
    // its type's.
    for it in &module.items {
        match it {
            AstItem::Impl(i) => {
                let Some(at) = set.pages.iter().position(|pg| pg.m == set.mods.at(i.span.lo)) else { continue };
                let at = Some(at);
                let line = line_of(src, i.span);
                let tl = set.trait_link(&i.trait_.name.name, i.trait_.span.lo);
                let mut sig = vec![piece("impl", "kw", None)];
                sig.extend(set.generics_pieces(&i.generics));
                sig.push(piece(" ", "", None));
                set.bound_pieces(src, &i.trait_, &mut sig);
                sig.push(piece(" ", "", None));
                sig.push(piece("for", "kw", None));
                sig.push(piece(" ", "", None));
                set.ty_pieces(src, &i.head, None, &mut sig);
                let text: String = sig.iter().map(|x| x.text.as_str()).collect();
                sig.extend(set.where_pieces(src, &i.wheres));
                // Its associated values (milestone I): `type Output = V;`,
                // `let MIN: u8 = 0;`.
                if !i.assoc.is_empty() || !i.consts.is_empty() {
                    sig.push(piece(if i.wheres.is_empty() { " {\n" } else { "\n{\n" }, "", None));
                    for (n, t) in &i.assoc {
                        sig.push(piece("    ", "", None));
                        sig.push(piece("type", "kw", None));
                        sig.push(piece(&format!(" {} = ", n.name), "", None));
                        set.ty_pieces(src, t, None, &mut sig);
                        sig.push(piece(";\n", "", None));
                    }
                    for c in &i.consts {
                        sig.push(piece("    ", "", None));
                        sig.extend(init_pieces(span_text(src, c.span)));
                        sig.push(piece("\n", "", None));
                    }
                    sig.push(piece("}", "", None));
                }
                if let Some(tl) = tl.filter(|l| l.page.is_some())
                    && let Some(tr) = set.entry_mut(&tl)
                {
                    let id = format!("impl.{}.{}", tr.name, i.id);
                    tr.members.push(Member { name: text.clone(), id, sig: sig.clone(), doc: Doc::default(), line, at });
                }
                // On the type's entry, whatever the trait (milestone I: an
                // `ops` trait's too), and (the orphan rule's case (c)) on
                // the entry of each documented type among the trait's
                // arguments: `impl ops.Mul<Fixed> for i32` under `Fixed`.
                let mut entries: Vec<Link> = set.type_entry(&i.head).into_iter().collect();
                for a in &i.trait_.args {
                    if let Some(l) = set.type_entry(a)
                        && !entries.contains(&l)
                    {
                        entries.push(l);
                    }
                }
                for ty in entries {
                    if let Some(e) = set.entry_mut(&ty) {
                        let id = format!("trait-impl.{}.{}", e.name, i.id);
                        e.impls.push(Member { name: text.clone(), id, sig: sig.clone(), doc: Doc::default(), line, at });
                    }
                }
            }
            AstItem::Struct(_) | AstItem::Enum(_) => {
                let (name, attrs, on) = match it {
                    AstItem::Struct(x) => (&x.name, &x.attrs, "a struct"),
                    AstItem::Enum(x) => (&x.name, &x.attrs, "an enum"),
                    _ => unreachable!(),
                };
                let Some(l) = set.lookup(&name.name) else { continue };
                let derived = crate::attrs::derives(attrs, on, &mut Diags::default());
                let Some(e) = set.entry_mut(&l) else { continue };
                let ename = e.name.clone();
                let mut list = Vec::new();
                for d in derived {
                    let sig = vec![piece("#[derive(", "kw", None), piece(&d.name, "type", builtin_link(&d.name).filter(|l| l.anchor.starts_with("bound."))), piece(")]", "kw", None)];
                    list.push(Member { name: format!("#[derive({})]", d.name), id: format!("derive.{ename}.{}", d.name), sig, doc: Doc::default(), line: line_of(src, d.span), at: None });
                }
                // The derives first, as written above the type.
                let e = set.entry_mut(&l).unwrap();
                e.impls.splice(0..0, list);
            }
            _ => {}
        }
    }
    // Each anchor once per page (a program with errors may define a name
    // twice; the second gets `-2`).
    for (pi, page) in set.pages.iter_mut().enumerate() {
        let mut seen = std::collections::HashSet::new();
        let mut once = |id: &mut String| {
            let mut k = 2;
            let base = id.clone();
            while !seen.insert(id.clone()) {
                *id = format!("{base}-{k}");
                k += 1;
            }
        };
        for it in &mut page.items {
            once(&mut it.id);
            for m in &mut it.members {
                once(&mut m.id);
            }
            for m in &mut it.impls {
                once(&mut m.id);
            }
        }
        for d in &mut page.devices {
            once(&mut d.id);
            for r in &mut d.regs {
                once(&mut r.id);
            }
            for q in &mut d.irqs {
                once(&mut q.id);
            }
        }
        for (ty, it) in methods.iter_mut() {
            if set.targets.get(ty.as_str()).and_then(|l| l.page) == Some(pi) {
                once(&mut it.id);
            }
        }
    }
    // Each method under its type.
    for (ty, item) in methods {
        let Some(l) = set.targets.get(&ty).cloned() else { continue };
        let Some(p) = l.page else { continue };
        if let Some(t) = set.pages[p].items.iter_mut().find(|i| i.id == l.anchor) {
            t.methods.push(item);
        }
    }
    // A type's inherent constants before its functions (milestone I).
    for page in &mut set.pages {
        for it in &mut page.items {
            it.methods.sort_by_key(|m| m.kind != Kind::Const);
        }
    }
    set
}

/// A trait method's declaration as written from line `ml` (1-based) to its
/// body's `{` or its `;` (kept), white space collapsed, and a `where`
/// clause laid out as rustfmt does: `where` on a line of its own, a
/// predicate to a line.
fn decl_text(lines: &[&str], ml: usize) -> String {
    let mut text = String::new();
    'outer: for l in lines.iter().skip(ml.saturating_sub(1)) {
        let l = l.split("//").next().unwrap_or("");
        for c in l.chars() {
            match c {
                '{' => break 'outer,
                ';' => {
                    text.push(';');
                    break 'outer;
                }
                _ => text.push(c),
            }
        }
        text.push(' ');
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // ` where ` outside brackets.
    let mut depth = 0i32;
    let b = text.as_bytes();
    let mut at = None;
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' if i > 0 && b[i - 1] == b'-' => {}
            b'>' | b')' | b']' => depth -= 1,
            _ => {}
        }
        if depth == 0 && text[i..].starts_with(" where ") {
            at = Some(i);
            break;
        }
    }
    let Some(i) = at else { return text };
    let (head, rest) = (&text[..i], &text[i + 7..]);
    let (preds, semi) = match rest.strip_suffix(';') {
        Some(r) => (r, ";"),
        None => (rest, ""),
    };
    let mut parts: Vec<String> = Vec::new();
    let (mut cur, mut d) = (String::new(), 0i32);
    let mut prev = ' ';
    for c in preds.chars() {
        match c {
            '<' | '(' | '[' => d += 1,
            '>' if prev != '-' => d -= 1,
            ')' | ']' => d -= 1,
            ',' if d == 0 => {
                parts.push(std::mem::take(&mut cur).trim().to_string());
                prev = c;
                continue;
            }
            _ => {}
        }
        cur.push(c);
        prev = c;
    }
    if !cur.trim().is_empty() {
        parts.push(cur.trim().to_string());
    }
    let body: Vec<String> = parts.iter().map(|p| format!("    {p}")).collect();
    format!("{head}\nwhere\n{}{semi}", body.join(",\n"))
}

/// The prelude's traits the struct or enum `key` has without an `impl` or
/// a derive (milestone X; plan §25.13's "Automatic"): equality, `Clone`,
/// `Debug`, `Display`, `Copy` where structural (an order only by a derive
/// or an `impl`, under "Trait implementations"), as the checker's own
/// `satisfies` decides, so the list can't drift from it. A generic type's
/// are those of its instance at `i64`, which has every one: what it has
/// for type arguments that have them. Linked pieces, or none.
fn automatic(g: &crate::names::Globals, key: &str) -> Vec<Piece> {
    use crate::types::{TraitId, Type};
    let d = g.defs();
    let i64_ = || Type::Int(crate::types::IntTy::I64);
    let (ty, generic) = if let Some(&id) = g.struct_ids.get(key) {
        let n = g.structs[id].params.len();
        let inst = if n == 0 { id } else { crate::types::struct_instance(id, vec![i64_(); n], g.defs()) };
        (Type::Struct(inst), n > 0)
    } else if let Some(&id) = g.enum_ids.get(key) {
        let n = g.enums[id].params.len();
        let inst = if n == 0 { id } else { crate::types::enum_instance(id, vec![i64_(); n], g.defs()) };
        (g.enums[id].ty(inst), n > 0)
    } else {
        return Vec::new();
    };
    let os = g.os_module().is_some();
    let has: Vec<TraitId> = TraitId::ALL
        .into_iter()
        .filter(|&t| crate::types::user_impl_of(&ty, t, &d).is_none() && crate::check::ops::satisfies(&ty, t, &d, os).is_ok())
        .collect();
    let mut out = Vec::new();
    for (k, t) in has.iter().enumerate() {
        if k > 0 {
            out.push(piece(", ", "", None));
        }
        let name = g.trait_name(*t);
        out.push(piece(&name, "type", builtin_link(&name).filter(|l| l.anchor.starts_with("bound."))));
    }
    if generic && !out.is_empty() {
        out.push(piece(" (for type arguments that have them)", "", None));
    }
    out
}

/// A constant's initial value as signature pieces: its tokens up to the
/// first comment (a comment in it isn't joined into the code), white space
/// as one space, cut at about 60 characters (`...`; a string cut keeps its
/// closing quote: `"abc..."`).
fn init_pieces(text: &str) -> Vec<Piece> {
    let collapse = |t: &str| {
        let mut o = String::new();
        for c in t.chars() {
            if c.is_whitespace() {
                if !o.ends_with(' ') {
                    o.push(' ');
                }
            } else {
                o.push(c);
            }
        }
        o
    };
    let mut out: Vec<Piece> = Vec::new();
    let mut len = 0;
    let mut more = false;
    for (class, t) in markdown::tokens(text) {
        if class == "com" {
            let after = t.as_ptr() as usize - text.as_ptr() as usize + t.len();
            more = !text[after..].trim().is_empty();
            break;
        }
        let t = if class == "str" { t.to_string() } else { collapse(t) };
        let n = t.chars().count();
        if len + n > 60 {
            let room = 60usize.saturating_sub(len);
            if class == "str" && room > 1 {
                let head: String = t.chars().take(room).collect();
                out.push(piece(&format!("{head}...\""), "str", None));
            } else {
                out.push(piece(&format!("{} ...", t.chars().take(room).collect::<String>().trim_end()), class, None));
            }
            break;
        }
        len += n;
        out.push(piece(&t, class, None));
    }
    // No space before the `;` the signature adds.
    while let Some(last) = out.last_mut() {
        let trimmed = last.text.trim_end().to_string();
        if trimmed.is_empty() {
            out.pop();
        } else {
            last.text = trimmed;
            break;
        }
    }
    if more {
        out.push(piece(" ...", "", None));
    }
    out
}

/// A name's last part (`text.Split` gives `Split`).
fn bare(key: &str) -> &str {
    key.rsplit_once('.').map_or(key, |(_, n)| n)
}

fn piece(text: &str, class: &'static str, link: Option<Link>) -> Piece {
    Piece { text: text.to_string(), class, link }
}

/// `pub ` and the keywords, each followed by a space.
/// Per function key, its type parameters that only call their closure or
/// only pass their value on as a result (milestone J): (name, text).
fn closure_notes(module: &ast::Module, g0: &crate::names::Globals) -> HashMap<String, Vec<(String, String)>> {
    let mut out: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let l = &g0.traits.lang;
    // (Milestone LT1+, T4: a program's own struct with a lifetime may have
    // setters, whose store effect the page shows; LD525.)
    let lts = module.items.iter().any(|it| matches!(it, ast::Item::Struct(sd) if !sd.lifetimes.is_empty() && !g0.mods.list[g0.mods.at(sd.name.span.lo)].builtin));
    if !lts && !g0.params.iter().any(|p| p.insts.iter().any(|i| l.fn_kind(i.trait_).is_some())) {
        return out;
    }
    let mut diags = Diags::default();
    let g = crate::names::collect(module, crate::check::CheckOptions::default(), &mut diags);
    let keys: Vec<(String, usize)> = g.func_ids.iter().map(|(k, v)| (k.clone(), *v)).collect();
    let names: Vec<String> = g.params.iter().map(|p| p.name.clone()).collect();
    // (V-a's verdicts too, for "View parameters", milestone V-a: only in
    // a program writing a closure or an `Fn` bound, JD53's gate.)
    let views_shown = crate::check::closures_written(&g);
    let lib_fns: std::collections::HashSet<usize> = (0..g.funcs.len()).filter(|&f| g.mods.list[g.mods.at(g.funcs[f].span.lo)].builtin).collect();
    crate::check::force_view_verdicts(views_shown);
    let prog = crate::check::check(module, g, crate::check::CheckOptions::default(), &mut diags);
    crate::check::force_view_verdicts(false);
    let Some(prog) = prog else { return out };
    let v = &prog.verdicts;
    let flowing = crate::borrow::last_flowing();
    // A trait's methods (the tools review's NIT 3: the declaration
    // decides for every `impl`), keyed `trait:Trait.method`.
    let mut keys = keys;
    for (f, sig) in prog_sigs(&prog) {
        keys.push((format!("trait:{sig}"), f));
    }
    for (k, f) in keys {
        let mut notes = Vec::new();
        for ((g, p), r) in v.call_only.iter().filter(|((g, _), r)| *g == f && r.is_none()) {
            let _ = (g, r);
            notes.push((names[*p].clone(), format!("{}: only called; it may be a closure that holds views", names[*p])));
        }
        for ((_, p), _) in v.result_only.iter().filter(|((g, _), r)| *g == f && r.is_none()) {
            notes.push((names[*p].clone(), format!("{}: only passed on as a result; it may be `()`", names[*p])));
        }
        // The parameters that admit views (milestone V-a, plan §32.12): a
        // function's own, `view:` before the name; the program's functions
        // only (a library's page doesn't change with the program
        // documented, nor a trait method's text: the built tools review's
        // MINOR 4).
        let lib = lib_fns.contains(&f);
        if let Some(vv) = &prog.view_verdicts
            && views_shown
            && !k.starts_with("trait:")
            && !lib
        {
            for (p, r) in &vv.admits {
                if r.is_none() && prog.params[*p].of == crate::types::ParamOf::Func(f) {
                    notes.push((format!("view:{}", names[*p]), format!("{}: may be a view: given an iterator or a value holding a closure that holds views, it only moves, calls, views and returns it", names[*p])));
                }
            }
        }
        // (Milestone LT1+, T4: a store effect, which has no syntax.)
        if flowing.contains(&f) && !lib && !k.starts_with("trait:") {
            notes.push(("stores:".to_string(), crate::ide::STORE_EFFECT.to_string()));
        }
        if !notes.is_empty() {
            notes.sort();
            out.insert(k, notes);
        }
    }
    out
}

/// The trait methods' declarations of `prog`: (function, `Trait.method`).
fn prog_sigs(prog: &crate::hir::Program) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for td in &prog.traits.defs {
        for m in &td.methods {
            out.push((m.func, format!("{}.{}", td.name, m.name)));
        }
    }
    out
}

/// A function's call-only and result-only parameters as its members.
fn param_members(notes: &HashMap<String, Vec<(String, String)>>, key: &str, id: &str, line: usize) -> Vec<Member> {
    notes.get(key).map_or_else(Vec::new, |v| {
        v.iter()
            .map(|(n, t)| match n.strip_prefix("view:") {
                _ if n == "stores:" => Member { name: "store effect".to_string(), id: format!("{id}.stores"), sig: vec![piece(t, "", None)], doc: Doc::default(), line, at: None },
                // (Its own search entry's name, apart from J's: the built
                // verification's NIT 2.)
                Some(p) => Member { name: format!("{p} (view)"), id: format!("{id}.view.{p}"), sig: vec![piece(t, "", None)], doc: Doc::default(), line, at: None },
                None => Member { name: n.clone(), id: format!("{id}.{n}"), sig: vec![piece(t, "", None)], doc: Doc::default(), line, at: None },
            })
            .collect()
    })
}

fn kw_pieces(public: bool, words: &[&str]) -> Vec<Piece> {
    let mut out = Vec::new();
    if public {
        out.push(piece("pub", "kw", None));
        out.push(piece(" ", "", None));
    }
    for w in words {
        out.push(piece(w, "kw", None));
        out.push(piece(" ", "", None));
    }
    out
}

fn item_span(it: &AstItem) -> Span {
    match it {
        AstItem::Fn(f) => f.name.span,
        AstItem::Struct(s) => s.name.span,
        AstItem::Enum(e) => e.name.span,
        AstItem::Device(d) => d.name.span,
        AstItem::Global(g) => g.name.span,
        AstItem::Interrupt(d) => d.span,
        AstItem::Every(e) => e.span,
        AstItem::Trait(t) => t.name.span,
        AstItem::Impl(i) => i.span,
    }
}

/// A device's tables.
fn device_doc(src: &Source, d: &ast::DeviceDecl, lines: &[&str]) -> Device {
    let line = line_of(src, d.name.span);
    let mut regs = Vec::new();
    for r in &d.regs {
        let rl = line_of(src, r.name.span);
        let modes: Vec<String> = r
            .modes
            .iter()
            .map(|(m, t, _)| {
                let w = match m {
                    ast::Mode::R => "R",
                    ast::Mode::W => "W",
                    ast::Mode::RW => "RW",
                };
                match t {
                    Some(t) => format!("{w} {}", span_text(src, t.span)),
                    None => w.to_string(),
                }
            })
            .collect();
        let fields = r
            .fields
            .iter()
            .map(|f| RegField {
                name: f.name.name.clone(),
                bits: if f.single { f.lo.to_string() } else { format!("{}..{}", f.hi, f.lo) },
                ty: f.ty.as_ref().map(|t| span_text(src, t.span).to_string()),
            })
            .collect();
        let note = lines.get(rl - 1).and_then(|l| l.find("//").map(|k| l[k + 2..].trim().to_string())).filter(|n| !n.is_empty() && !n.starts_with('/'));
        regs.push(Reg {
            name: r.name.name.clone(),
            id: format!("reg.{}.{}", d.name.name, r.name.name),
            offset: r.offset.0,
            modes: modes.join(", "),
            attrs: r.attrs.iter().map(|a| a.name.clone()).collect(),
            fields,
            note,
            doc: doc_above(lines, rl),
        });
    }
    let irqs = d
        .irqs
        .iter()
        .map(|q| Irq {
            name: q.name.name.clone(),
            id: format!("irq.{}.{}", d.name.name, q.name.name),
            source: q.source.0,
            ack: q.ack.as_ref().map(|(dv, rg, (_, sp))| format!("{}.{} = {}", dv.name, rg.name, span_text(src, *sp))),
        })
        .collect();
    // The `// not generated:` lines in its body.
    let mut skipped = Vec::new();
    for l in lines.iter().skip(line) {
        let t = l.trim();
        if t == "}" || t.starts_with("device ") {
            break;
        }
        if let Some(s) = t.strip_prefix("// not generated:") {
            skipped.push(s.trim().to_string());
        }
    }
    Device { name: d.name.name.clone(), id: format!("device.{}", d.name.name), base: d.base.0, doc: doc_above(lines, line), line, regs, irqs, skipped }
}

impl Set {
    /// What a code span in module `m`'s doc comments names: an item, a
    /// type's member, a module's item, a built-in.
    pub fn resolve(&self, m: Option<usize>, text: &str) -> Option<Link> {
        let t = text.trim().strip_suffix("()").unwrap_or(text.trim());
        if t.is_empty() || !t.split('.').all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
            return builtin_link(t).or_else(|| builtin_link(text.trim()));
        }
        // A module's docs see its own items, the modules it uses, and klc's
        // built-ins: not the program's items (the review's M1), nor a
        // module it doesn't use. The program's docs (module 0) and the
        // built-ins page (None) see every page.
        let module = m.filter(|&m| m != 0).and_then(|m| self.mods.list.get(m));
        let visible = |q: &str| {
            let Some(info) = module else { return true };
            let first = q.split('.').next().unwrap_or("");
            info.name == first || info.uses.iter().any(|(n, _, _)| n == first)
        };
        if let Some(m) = m {
            let pos = self.mods.list.get(m).map_or(0, |i| i.base);
            // The whole of it, then a type and a member.
            if (!t.contains('.') || visible(t))
                && let Some(l) = self.lookup(&self.mods.key(t, pos))
            {
                return Some(l);
            }
            if let Some((ty, mem)) = t.rsplit_once('.')
                && (!ty.contains('.') || visible(ty))
            {
                let tk = self.mods.key(ty, pos).into_owned();
                if let Some(l) = self.targets.get(&format!("{tk}::{mem}")) {
                    return Some(l.clone());
                }
            }
        }
        if module.is_none() {
            // Another module's item (`text.trim`, `text.Split.next`), from
            // the program's docs or the built-ins page.
            if let Some(l) = self.lookup(t) {
                return Some(l);
            }
            if let Some((ty, mem)) = t.rsplit_once('.')
                && ty.contains('.')
                && let Some(l) = self.targets.get(&format!("{ty}::{mem}"))
            {
                return Some(l.clone());
            }
        }
        // (LT2's built-in methods by their call form only, `iter()`: a
        // bare `iter` is usually a field, as `Enumerate`'s.)
        if crate::jlib::V_METHODS.contains(&t) && !text.trim().ends_with("()") {
            return None;
        }
        builtin_link(t).or_else(|| builtin_link(text.trim()))
    }

    fn lookup(&self, key: &str) -> Option<Link> {
        self.targets.get(key).cloned()
    }

    /// A struct's or enum's generics with its view mark (milestone V-b,
    /// VB25): `<'a>`, `<'a, T>`.
    /// (Milestone LT1b-2: a declaration of two lifetimes shows both,
    /// `struct Two<'a, 'b>`.)
    fn marked_generics_pieces(&self, mark: &Option<ast::Ident>, lts: &[ast::LifetimeParam], list: &[ast::GenericParam]) -> Vec<Piece> {
        let Some(m) = mark else { return self.generics_pieces(list) };
        let mut out = vec![piece("<", "", None), piece(&format!("'{}", m.name), "kw", None)];
        if lts.len() == 2 {
            out.push(piece(", ", "", None));
            out.push(piece(&format!("'{}", lts[1].name.name), "kw", None));
        }
        let rest = self.generics_pieces(list);
        if rest.len() > 2 {
            out.push(piece(", ", "", None));
            out.extend(rest[1..].iter().cloned());
        } else {
            out.push(piece(">", "", None));
        }
        out
    }

    /// A function's generics with its lifetimes first (milestone LT1):
    /// `<'a, 'b: 'a, T: 'a + Ord>` (a type parameter's lifetime bounds read
    /// from the source: the syntax tree doesn't keep them, LD115; LT3a).
    fn lifetime_generics_pieces(&self, src: &Source, lts: &[ast::LifetimeParam], list: &[ast::GenericParam]) -> Vec<Piece> {
        let tlts: Vec<Vec<(u32, String)>> = list.iter().map(|g| type_param_lifetimes(src, g)).collect();
        if lts.is_empty() && tlts.iter().all(|l| l.is_empty()) {
            return self.generics_pieces(list);
        }
        let mut out = vec![piece("<", "", None)];
        for (k, l) in lts.iter().enumerate() {
            if k > 0 {
                out.push(piece(", ", "", None));
            }
            out.push(piece(&format!("'{}", l.name.name), "kw", None));
            for (j, b) in l.bounds.iter().enumerate() {
                out.push(piece(if j == 0 { ": " } else { " + " }, "", None));
                out.push(piece(&format!("'{}", b.name), "kw", None));
            }
        }
        for (k, gp) in list.iter().enumerate() {
            if k > 0 || !lts.is_empty() {
                out.push(piece(", ", "", None));
            }
            out.push(piece(&gp.name.name, "type", None));
            // The lifetimes and the traits in the order written (LT3a2 n2).
            let mut bs: Vec<(u32, Option<&String>, Option<&ast::BoundRef>)> = tlts[k].iter().map(|(at, l)| (*at, Some(l), None)).collect();
            bs.extend(gp.bounds.iter().map(|b| (b.span.lo, None, Some(b))));
            bs.sort_by_key(|x| x.0);
            let mut first = true;
            for (_, l, b) in bs {
                out.push(piece(if std::mem::take(&mut first) { ": " } else { " + " }, "", None));
                if let Some(l) = l {
                    out.push(piece(&format!("'{l}"), "kw", None));
                } else if let Some(b) = b {
                    let link = self.program_trait(&b.name.name, b.span.lo).or_else(|| builtin_link(&b.name.name));
                    out.push(piece(&crate::modules::shown_key(&crate::parser::bound_text(b)), "type", link));
                }
            }
        }
        out.push(piece(">", "", None));
        out
    }

    /// A type parameter list as written, `<T: PartialOrd + Copy, U>`, each
    /// bound linked: to the program's trait (milestone W's review), or to
    /// the built-ins page (milestone U); nothing for none.
    fn generics_pieces(&self, list: &[ast::GenericParam]) -> Vec<Piece> {
        if list.is_empty() {
            return Vec::new();
        }
        let mut out = vec![piece("<", "", None)];
        for (k, gp) in list.iter().enumerate() {
            if k > 0 {
                out.push(piece(", ", "", None));
            }
            out.push(piece(&gp.name.name, "type", None));
            for (j, b) in gp.bounds.iter().enumerate() {
                out.push(piece(if j == 0 { ": " } else { " + " }, "", None));
                let link = self.program_trait(&b.name.name, b.span.lo).or_else(|| builtin_link(&b.name.name));
                out.push(piece(&crate::modules::shown_key(&crate::parser::bound_text(b)), "type", link));
            }
        }
        out.push(piece(">", "", None));
        out
    }

    /// The entry of the documented trait of the program that `name`,
    /// written at `pos`, names (milestone W).
    fn program_trait(&self, name: &str, pos: u32) -> Option<Link> {
        self.lookup(&self.mods.key(name, pos)).filter(|l| l.anchor.starts_with("trait."))
    }

    /// Where the trait `name` written at `pos` is documented: the
    /// program's trait's entry, or the prelude's on the built-ins page.
    fn trait_link(&self, name: &str, pos: u32) -> Option<Link> {
        self.program_trait(name, pos).or_else(|| if name.contains('.') { None } else { builtin_link(name).filter(|l| l.anchor.starts_with("bound.")) })
    }

    /// The documented struct, union or enum that type `t` (written at its
    /// position) has at its head: (page, anchor).
    fn type_entry(&self, t: &TypeExpr) -> Option<Link> {
        let (n, pos) = match &t.kind {
            TypeExprKind::Name(n) => (n.as_str(), t.span.lo),
            TypeExprKind::Generic(id, _) => (id.name.as_str(), id.span.lo),
            _ => return None,
        };
        self.lookup(&self.mods.key(n, pos)).filter(|l| l.anchor.starts_with("struct.") || l.anchor.starts_with("enum."))
    }

    /// The entry `l` names (its page's item with that anchor).
    fn entry_mut(&mut self, l: &Link) -> Option<&mut Item> {
        self.pages.get_mut(l.page?)?.items.iter_mut().find(|i| i.id == l.anchor)
    }

    /// A type as pieces, its names linked. `self_ty`: the key `Self`
    /// stands for.
    fn ty_pieces(&self, src: &Source, t: &TypeExpr, self_ty: Option<&str>, out: &mut Vec<Piece>) {
        match &t.kind {
            TypeExprKind::Name(n) => {
                let written = span_text(src, t.span);
                let shown = if written.is_empty() { n.as_str() } else { written };
                if n == "Self" || shown == "Self" {
                    let link = self_ty.and_then(|k| self.lookup(k)).or_else(|| self.lookup(&self.mods.key(n, t.span.lo)));
                    out.push(piece(shown, "kw", link));
                } else if PRIMITIVES.contains(&n.as_str()) || is_reg_int(n) {
                    out.push(piece(shown, "type", builtin_link(n).or_else(|| builtin_link("u64").filter(|_| is_reg_int(n)))));
                } else {
                    let key = self.mods.key(n, t.span.lo).into_owned();
                    out.push(piece(shown, "dev", self.lookup(&key)));
                }
            }
            TypeExprKind::Array(len, el) => {
                out.push(piece("[", "", None));
                for (class, x) in markdown::tokens(span_text(src, len.span)) {
                    out.push(piece(x, class, None));
                }
                out.push(piece("]", "", None));
                self.ty_pieces(src, el, self_ty, out);
            }
            TypeExprKind::Slice(el, kw) => {
                out.push(piece("[]", "", builtin_link("[]T")));
                lifetime_pieces(t, out);
                view_kw(*kw, out);
                self.ty_pieces(src, el, self_ty, out);
            }
            TypeExprKind::Ptr(el, kw) => {
                out.push(piece("*", "", builtin_link("*T")));
                lifetime_pieces(t, out);
                view_kw(*kw, out);
                self.ty_pieces(src, el, self_ty, out);
            }
            TypeExprKind::Box(el) => {
                out.push(piece("box", "kw", builtin_link("box")));
                out.push(piece(" ", "", None));
                self.ty_pieces(src, el, self_ty, out);
            }
            TypeExprKind::Dyn(el) => {
                out.push(piece("[", "", None));
                out.push(piece("dyn", "type", builtin_link("dyn")));
                out.push(piece("]", "", None));
                self.ty_pieces(src, el, self_ty, out);
            }
            // `<T as Trait>.Name` (milestone I): as written.
            TypeExprKind::Qualified(..) => {
                let written = span_text(src, t.span);
                out.push(piece(if written.is_empty() { "_" } else { written }, "type", None));
            }
            TypeExprKind::Fn(ps, r) => {
                out.push(piece("fn", "kw", builtin_link("fn(A) -> R")));
                out.push(piece("(", "", None));
                for (k, p) in ps.iter().enumerate() {
                    if k > 0 {
                        out.push(piece(", ", "", None));
                    }
                    self.ty_pieces(src, p, self_ty, out);
                }
                out.push(piece(")", "", None));
                if let Some(r) = r {
                    out.push(piece(" -> ", "", None));
                    self.ty_pieces(src, r, self_ty, out);
                }
            }
            TypeExprKind::Tuple(elems) => {
                out.push(piece("(", "", None));
                for (k, a) in elems.iter().enumerate() {
                    if k > 0 {
                        out.push(piece(", ", "", None));
                    }
                    self.ty_pieces(src, a, self_ty, out);
                }
                out.push(piece(if elems.len() == 1 { ",)" } else { ")" }, "", None));
            }
            TypeExprKind::Generic(id, args) => {
                // `Option<T>`, or a generic type of the program's
                // (milestone U).
                let link = builtin_link(&id.name).or_else(|| self.lookup(&self.mods.key(&id.name, id.span.lo)));
                // As written (milestone LT3b, W13): `iter.Iter`, not klc's
                // key `$iter.Iter`.
                let written = span_text(src, id.span);
                let shown = if written.is_empty() { crate::modules::shown_key(&id.name).into_owned() } else { written.to_string() };
                out.push(piece(&shown, "type", link));
                out.push(piece("<", "", None));
                // (Its lifetimes first, milestone LT1.)
                for l in &t.lts {
                    out.push(piece(&format!("'{}", l.name), "kw", None));
                    out.push(piece(", ", "", None));
                }
                for (k, a) in args.iter().enumerate() {
                    if k > 0 {
                        out.push(piece(", ", "", None));
                    }
                    self.ty_pieces(src, a, self_ty, out);
                }
                out.push(piece(">", "", None));
            }
            TypeExprKind::Unit => out.push(piece("()", "", builtin_link("()"))),
            TypeExprKind::Never => out.push(piece("!", "", builtin_link("!"))),
            // `dyn Shape` (milestone Y): the trait, linked.
            TypeExprKind::Object(b) => {
                out.push(piece("dyn", "kw", None));
                out.push(piece(" ", "", None));
                self.bound_pieces(src, b, out);
                for l in &t.lts {
                    out.push(piece(" + ", "", None));
                    out.push(piece(&format!("'{}", l.name), "kw", None));
                }
            }
        }
    }

    /// A function's signature. `self_ty`: a method's type's key.
    fn fn_sig(&self, src: &Source, f: &ast::FnDecl, name: &str, self_ty: Option<&str>) -> Vec<Piece> {
        let mut words: Vec<&str> = Vec::new();
        if f.unsafe_.is_some() {
            words.push("unsafe");
        }
        match f.abi {
            ast::FnAbi::Extern(_) => words.push("extern"),
            ast::FnAbi::Export(_) => words.push("export"),
            ast::FnAbi::Kl | ast::FnAbi::Intrinsic => {}
        }
        words.push("fn");
        let mut head = kw_pieces(f.public, &words);
        head.push(piece(name, "fn", None));
        // Its lifetimes (milestone LT1), type parameters and their bounds
        // (milestone U).
        head.extend(self.lifetime_generics_pieces(src, &f.lifetimes, &f.generics));
        let recv = f.method.as_ref().and_then(|m| m.recv.map(|(r, _)| r));
        let mut params: Vec<Vec<Piece>> = Vec::new();
        for (k, p) in f.params.iter().enumerate() {
            let mut ps = Vec::new();
            if k == 0
                && let Some(r) = recv
            {
                match r {
                    ast::Recv::Ref => ps.push(piece("self", "kw", None)),
                    ast::Recv::Mut => {
                        ps.push(piece("var", "kw", None));
                        ps.push(piece(" ", "", None));
                        ps.push(piece("self", "kw", None));
                    }
                    ast::Recv::Value => {
                        ps.push(piece("self", "kw", None));
                        ps.push(piece(": ", "", None));
                        ps.push(piece("Self", "kw", self_ty.and_then(|t| self.lookup(t))));
                    }
                }
            } else {
                ps.push(piece(&p.name.name, "", None));
                ps.push(piece(": ", "", None));
                self.ty_pieces(src, &p.ty, self_ty, &mut ps);
            }
            params.push(ps);
        }
        if f.variadic.is_some() {
            params.push(vec![piece("...", "", None)]); // milestone Q2
        }
        let mut ret = Vec::new();
        if let Some(r) = &f.ret {
            ret.push(piece(" -> ", "", None));
            self.ty_pieces(src, r, self_ty, &mut ret);
        }
        let len = |v: &[Piece]| v.iter().map(|p| p.text.chars().count()).sum::<usize>();
        let total = len(&head) + 2 + params.iter().map(|p| len(p) + 2).sum::<usize>() + len(&ret);
        let mut out = head;
        if total > 80 && params.len() > 1 {
            // One parameter to a line.
            out.push(piece("(\n", "", None));
            for p in params {
                out.push(piece("    ", "", None));
                out.extend(p);
                out.push(piece(",\n", "", None));
            }
            out.push(piece(")", "", None));
        } else {
            out.push(piece("(", "", None));
            for (k, p) in params.into_iter().enumerate() {
                if k > 0 {
                    out.push(piece(", ", "", None));
                }
                out.extend(p);
            }
            out.push(piece(")", "", None));
        }
        out.extend(ret);
        out.extend(self.where_pieces(src, &f.wheres));
        out
    }

    /// A bound as pieces: the trait's name linked to its entry (the
    /// program's or a library's page, or the built-ins page), then its
    /// arguments and bindings, their types linked (milestone I).
    fn bound_pieces(&self, src: &Source, b: &ast::BoundRef, out: &mut Vec<Piece>) {
        let link = self.trait_link(&b.name.name, b.name.span.lo).or_else(|| builtin_link(&b.name.name));
        out.push(piece(&crate::modules::shown_key(&b.name.name), "type", link));
        // Rust's sugar for the `Fn` traits (milestone J): `FnMut(i64) -> B`.
        if b.paren.is_some() {
            out.push(piece("(", "", None));
            let elems: Vec<&ast::TypeExpr> = match b.args.first().map(|a| &a.kind) {
                Some(ast::TypeExprKind::Tuple(ts)) => ts.iter().collect(),
                Some(ast::TypeExprKind::Unit) | None => Vec::new(),
                Some(_) => b.args.iter().collect(),
            };
            for (i, t) in elems.into_iter().enumerate() {
                if i > 0 {
                    out.push(piece(", ", "", None));
                }
                self.ty_pieces(src, t, None, out);
            }
            out.push(piece(")", "", None));
            if let Some((_, r)) = b.bindings.first()
                && !matches!(r.kind, ast::TypeExprKind::Unit)
            {
                out.push(piece(" -> ", "", None));
                self.ty_pieces(src, r, None, out);
            }
            return;
        }
        if b.args.is_empty() && b.bindings.is_empty() {
            return;
        }
        out.push(piece("<", "", None));
        let mut first = true;
        for a in &b.args {
            if !std::mem::take(&mut first) {
                out.push(piece(", ", "", None));
            }
            self.ty_pieces(src, a, None, out);
        }
        for (n, t) in &b.bindings {
            if !std::mem::take(&mut first) {
                out.push(piece(", ", "", None));
            }
            out.push(piece(&format!("{} = ", n.name), "", None));
            self.ty_pieces(src, t, None, out);
        }
        out.push(piece(">", "", None));
    }

    /// A `where` clause (milestone I) as rustfmt lays it out: `where` on a
    /// line of its own, a predicate to a line; nothing for none.
    fn where_pieces(&self, src: &Source, wheres: &[ast::WherePred]) -> Vec<Piece> {
        if wheres.is_empty() {
            return Vec::new();
        }
        let mut out = vec![piece("\n", "", None), piece("where", "kw", None), piece("\n", "", None)];
        for w in wheres {
            out.push(piece("    ", "", None));
            self.ty_pieces(src, &w.ty, None, &mut out);
            for (j, b) in w.bounds.iter().enumerate() {
                out.push(piece(if j == 0 { ": " } else { " + " }, "", None));
                self.bound_pieces(src, b, &mut out);
            }
            out.push(piece(",\n", "", None));
        }
        // (No line break after the last.)
        if let Some(last) = out.last_mut() {
            last.text = ",".into();
        }
        out
    }
}

/// The lifetimes a type parameter's bounds name as written (`T: 'a + Ord`
/// gives `a`, with its position), read from the source after its name up to the next `,` or
/// `>` at its depth (milestone LT3a).
fn type_param_lifetimes(src: &Source, gp: &ast::GenericParam) -> Vec<(u32, String)> {
    let f = src.file(gp.name.span.lo);
    let from = (gp.name.span.hi as usize).saturating_sub(f.base).min(f.text.len());
    let mut d = crate::diag::Diags::default();
    let toks = crate::lexer::lex(&f.text[from..], 0, &mut d);
    if toks.first().map(|t| &t.tok) != Some(&crate::lexer::Tok::Colon) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut depth = 0i32;
    for t in &toks[1..] {
        use crate::lexer::Tok;
        match &t.tok {
            Tok::Lt | Tok::LParen | Tok::LBracket => depth += 1,
            Tok::Shr if depth <= 1 => break,
            Tok::Shr => depth -= 2,
            Tok::Gt if depth == 0 => break,
            Tok::Gt | Tok::RParen | Tok::RBracket => depth -= 1,
            Tok::Comma if depth == 0 => break,
            Tok::Label(l) if depth == 0 => out.push(((f.base + from) as u32 + t.span.lo, l.clone())),
            Tok::LBrace | Tok::Semi | Tok::Eof => break,
            _ => {}
        }
    }
    out
}

/// A view's lifetime as written, `'a ` after `*` or `[]` (milestone LT1).
fn lifetime_pieces(t: &TypeExpr, out: &mut Vec<Piece>) {
    for l in &t.lts {
        out.push(piece(&format!("'{}", l.name), "kw", None));
        out.push(piece(" ", "", None));
    }
}

fn view_kw(kw: ViewKw, out: &mut Vec<Piece>) {
    match kw {
        ViewKw::Plain => {}
        ViewKw::Const => {
            out.push(piece("const", "kw", None));
            out.push(piece(" ", "", None));
        }
        ViewKw::Raw => {
            out.push(piece("raw", "kw", builtin_link("raw")));
            out.push(piece(" ", "", None));
        }
    }
}

/// A register width, `u1`..`u64` (not an integer type of the language).
fn is_reg_int(n: &str) -> bool {
    let b = n.as_bytes();
    b.len() >= 2 && b[0] == b'u' && n[1..].bytes().all(|c| c.is_ascii_digit()) && !PRIMITIVES.contains(&n)
}

// ---- the command --------------------------------------------------------------

const DOC_USAGE: &str = "\
usage: klc doc FILE.kl [-o DIR] [--private]
       klc doc --lib [-o DIR] [--private]
       klc doc (FILE.kl | --lib) --fragment OUT.html [--source-url URL] [--private]

  Writes reference pages from doc comments: an index, a page per module
  (FILE.kl's and each module it uses, klc's libraries included), the
  built-ins, and each module's source. `///` comments document the item
  below them, `//!` comments at the top of a file its module; both are
  Markdown.

  --lib         document klc's built-in libraries (lib/*.kl) and the built-ins
  -o DIR        the directory for the pages (default: kldoc); klc doc
                writes its files there and leaves others alone
  --private     include items that aren't `pub`
  --fragment F  write one HTML fragment to F (`-`: standard output) for
                embedding in a page (the guide's appendix), not a site
  --source-url URL  with --fragment, link each item to URL + PATH + #LLINE

  `klc test --doc FILE.kl` (or `klc test --doc --lib`) compiles and runs the
  doc comments' Kl examples.
";

/// `klc doc --markdown FILE` (hidden, self-hosting SH6a0; SH6's design
/// §2.2's md form): FILE's Markdown as `klc doc` renders a doc comment
/// (markdown.rs `to_html`, headings from `<h2>`), with a code span that is
/// a name (`[A-Za-z_][A-Za-z0-9_.]*`) linked to `#NAME`, then its
/// `summary`, then each line `inline` (a doc comment's one-line parts:
/// the parameter notes, the index). Exit 1 when FILE can't be read.
fn markdown_main(path: &str) -> ExitCode {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("klc doc: can't read {path}: {e}");
            return ExitCode::from(1);
        }
    };
    let link = |s: &str| -> Option<String> {
        let ok = s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        ok.then(|| format!("#{s}"))
    };
    let mut out = String::from("html\n");
    out.push_str(&crate::markdown::to_html(&text, &link, 2));
    out.push_str("\nsummary\n");
    out.push_str(&crate::markdown::summary(&text));
    out.push_str("\ninline\n");
    for l in text.lines() {
        out.push_str(&crate::markdown::inline(l, &link));
        out.push('\n');
    }
    // (A failed write: status 1, nothing said, KF12.)
    if crate::out(&out) { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

/// `klc doc ARGS` (as given: the files and directories needn't be UTF-8,
/// KF12; the other arguments are read as text).
pub fn main(args: &[std::ffi::OsString]) -> ExitCode {
    let mut opts = Options { input: None, lib: false, private: false };
    let mut out_dir: Option<PathBuf> = None;
    let mut fragment: Option<PathBuf> = None;
    let mut source_url: Option<String> = None;
    let mut it = args.iter();
    let usage = |m: &str| {
        eprintln!("klc doc: {m}\n{DOC_USAGE}");
        ExitCode::from(2)
    };
    while let Some(raw) = it.next() {
        match raw.to_string_lossy().as_ref() {
            // (A failed write to standard output: status 1, nothing said, KF12.)
            "-h" | "--help" => return if crate::out(DOC_USAGE) { ExitCode::SUCCESS } else { ExitCode::from(1) },
            "--lib" => opts.lib = true,
            "--private" => opts.private = true,
            // (Hidden, self-hosting SH6a0: the md form's oracle.)
            "--markdown" => match it.next() {
                Some(f) => return markdown_main(&f.to_string_lossy()),
                None => return usage("--markdown needs a Markdown file"),
            },
            "-o" => match it.next() {
                Some(d) => out_dir = Some(PathBuf::from(d)),
                None => return usage("-o needs a directory"),
            },
            "--fragment" => match it.next() {
                Some(f) => fragment = Some(PathBuf::from(f)),
                None => return usage("--fragment needs a file name (`-`: standard output)"),
            },
            "--source-url" => match it.next() {
                Some(u) => source_url = Some(u.to_string_lossy().into_owned()),
                None => return usage("--source-url needs a URL"),
            },
            s if s.starts_with('-') => return usage(&format!("unknown option `{s}`")),
            _ => {
                if opts.input.is_some() {
                    return usage("more than one Kl file (a program's modules are found through `use`)");
                }
                opts.input = Some(PathBuf::from(raw));
            }
        }
    }
    if opts.lib == opts.input.is_some() {
        return usage(if opts.lib { "--lib documents klc's libraries: give no file with it" } else { "no input file (or --lib)" });
    }
    if fragment.is_some() && out_dir.is_some() {
        return usage("--fragment writes one file: give no -o with it");
    }
    if source_url.is_some() && fragment.is_none() {
        return usage("--source-url goes with --fragment (a site has source pages of its own)");
    }
    let set = match collect(&opts) {
        Ok(s) => s,
        Err(msg) => {
            eprint!("{msg}");
            if !msg.ends_with('\n') {
                eprintln!();
            }
            return ExitCode::from(1);
        }
    };
    if let Some(f) = fragment {
        let html = crate::doc_html::fragment(&set, source_url.as_deref());
        if f.as_os_str() == "-" {
            return if crate::out(&html) { ExitCode::SUCCESS } else { ExitCode::from(1) };
        }
        if let Err(e) = std::fs::write(&f, html) {
            eprintln!("klc doc: can't write {}: {e}", f.display());
            return ExitCode::from(1);
        }
        return ExitCode::SUCCESS;
    }
    let dir = out_dir.unwrap_or_else(|| PathBuf::from("kldoc"));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("klc doc: can't create {}: {e}", dir.display());
        return ExitCode::from(1);
    }
    let files = crate::doc_html::site(&set);
    for (name, html) in &files {
        let p = dir.join(name);
        if let Err(e) = std::fs::write(&p, html) {
            eprintln!("klc doc: can't write {}: {e}", p.display());
            return ExitCode::from(1);
        }
    }
    let items: usize = set.pages.iter().map(|p| p.items.len() + p.items.iter().map(|i| i.methods.len()).sum::<usize>() + p.devices.len()).sum();
    if !crate::out(&format!("klc doc: wrote {} ({} modules, {} items, {} files); open {}\n", dir.display(), set.pages.len(), items, files.len(), dir.join("index.html").display())) {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

// ---- doc tests ----------------------------------------------------------------

/// One Kl example of a doc comment.
#[derive(Clone, Debug)]
pub struct DocTest {
    /// `text.Split.next (lib/text.kl:148)`.
    pub name: String,
    pub program: String,
    /// Build only (`no_run`).
    pub run: bool,
    /// `targets=x86,baremetal`: the machines it is for; on another, it is
    /// skipped (the review of Q2, n5: the TLB's example on the board's
    /// Linux). None: every machine.
    pub targets: Option<Vec<String>>,
}

/// Every doc comment of a page, with its owner's name.
fn page_docs(p: &Page) -> Vec<(String, &Doc)> {
    let mut out = vec![(p.name.clone(), &p.intro)];
    for it in &p.items {
        out.push((it.full.clone(), &it.doc));
        for m in &it.members {
            out.push((format!("{}.{}", it.full, m.name), &m.doc));
        }
        for m in &it.methods {
            out.push((m.full.clone(), &m.doc));
        }
    }
    for d in &p.devices {
        out.push((d.name.clone(), &d.doc));
        for r in &d.regs {
            out.push((format!("{}.{}", d.name, r.name), &r.doc));
        }
    }
    out
}

/// The program an example is: itself if it has `fn main` (a `fn`, `main`
/// and `(` as tokens, so not in a comment or a string), else a `fn main`
/// holding its statements, after its items: those starting at column 0
/// (`use`, `fn`, `struct`, `enum`, `impl`, `device`, `extern fn`, and `let`
/// or `var` after `pub` or `shared`), hoisted in their order. A module's
/// example gets `use MODULE;` first if it doesn't say it.
pub fn example_program(code: &str, module: Option<&str>) -> String {
    use crate::lexer::Tok;
    let mut d = Diags::default();
    let toks = crate::lexer::lex(code, 0, &mut d);
    let is = |k: usize, w: &str| matches!(toks.get(k).map(|t| &t.tok), Some(Tok::Ident(n)) if n == w);
    let has_main = (0..toks.len()).any(|k| matches!(toks[k].tok, Tok::Fn) && is(k + 1, "main") && matches!(toks.get(k + 2).map(|t| &t.tok), Some(Tok::LParen)));
    if has_main {
        return code.to_string();
    }
    let lines: Vec<&str> = code.lines().collect();
    let line_of = |pos: u32| code[..(pos as usize).min(code.len())].matches('\n').count();
    let col0 = |pos: u32| pos == 0 || code.as_bytes().get(pos as usize - 1) == Some(&b'\n');
    let mut hoisted = vec![false; lines.len()];
    let mut depth = 0i32;
    let mut k = 0;
    while k < toks.len() {
        let t = &toks[k];
        if depth == 0 && col0(t.span.lo) {
            // An item's words: its prefixes, then what it is.
            let mut j = k;
            let (mut global, mut ext) = (false, false);
            loop {
                match &toks[j].tok {
                    Tok::Ident(w) if w == "pub" || w == "shared" => global = true,
                    Tok::Ident(w) if w == "extern" => ext = true,
                    Tok::Ident(w) if w == "export" || w == "test" => {}
                    Tok::Unsafe if matches!(toks.get(j + 1).map(|t| &t.tok), Some(Tok::Fn)) => {}
                    _ => break,
                }
                j += 1;
            }
            let item = match &toks[j].tok {
                Tok::Fn => Some(ext),
                Tok::Struct | Tok::Enum => Some(false),
                Tok::Ident(w) if (w == "impl" || w == "device") && j == k => Some(false),
                Tok::Ident(w) if w == "use" && j == k => Some(true),
                Tok::Let | Tok::Var if global => Some(true),
                _ => None,
            };
            if let Some(ends_at_semi) = item {
                // To its `;` (a declaration), or the `}` closing its body.
                let mut d2 = 0i32;
                let mut e = j;
                while e < toks.len() {
                    match toks[e].tok {
                        Tok::LParen | Tok::LBracket | Tok::LBrace => d2 += 1,
                        Tok::RParen | Tok::RBracket => d2 -= 1,
                        Tok::RBrace => {
                            d2 -= 1;
                            if d2 <= 0 && !ends_at_semi {
                                break;
                            }
                        }
                        Tok::Semi if d2 <= 0 => break,
                        Tok::Eof => {
                            e = e.saturating_sub(1);
                            break;
                        }
                        _ => {}
                    }
                    e += 1;
                }
                let e = e.min(toks.len() - 1).max(k);
                let (a, b) = (line_of(t.span.lo), line_of(toks[e].span.hi.saturating_sub(1).max(toks[e].span.lo)));
                for h in hoisted.iter_mut().take((b + 1).min(lines.len())).skip(a) {
                    *h = true;
                }
                k = e + 1;
                continue;
            }
        }
        match t.tok {
            Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
            Tok::RParen | Tok::RBracket | Tok::RBrace => depth -= 1,
            _ => {}
        }
        k += 1;
    }
    let mut out = String::new();
    if let Some(m) = module {
        let uses = lines.iter().zip(&hoisted).any(|(l, h)| {
            let t = l.trim().strip_prefix("use ").unwrap_or("");
            *h && t.strip_prefix(m).is_some_and(|r| r.starts_with(';') || r.starts_with('.'))
        });
        if !uses {
            out.push_str(&format!("use {m};\n"));
        }
    }
    for (l, _) in lines.iter().zip(&hoisted).filter(|(_, h)| **h) {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("fn main() {\n");
    for (l, _) in lines.iter().zip(&hoisted).filter(|(_, h)| !**h) {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

/// The doc tests of the pages `chosen` picks, and of the built-ins if
/// `builtins`; and warnings about fences that look meant as Kl examples
/// but aren't tested (`norun`, `kl norun`).
pub fn doc_tests(set: &Set, chosen: &dyn Fn(&Page) -> bool, builtins: bool) -> (Vec<DocTest>, Vec<String>) {
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for p in set.pages.iter().filter(|p| chosen(p)) {
        let module = if p.program { None } else { Some(p.name.as_str()) };
        for (owner, doc) in page_docs(p) {
            for b in markdown::code_blocks(&doc.text) {
                let fence = b.line.checked_sub(1).and_then(|l| doc.lines.get(l)).copied().unwrap_or(0);
                if let Some(w) = b.suspicious() {
                    warnings.push(format!("{}:{fence}: {w}", p.path));
                }
                if !b.is_kl() || b.has("fragment") || b.has("ignore") {
                    continue;
                }
                out.push(DocTest { name: format!("{owner} ({}:{fence})", p.path), program: example_program(&b.text, module), run: !b.has("no_run"), targets: b.targets() });
            }
        }
    }
    if builtins {
        for b in doc_builtins::BUILTINS {
            for (k, c) in markdown::code_blocks(b.doc).into_iter().enumerate() {
                if let Some(w) = c.suspicious() {
                    warnings.push(format!("built-in {}: {w}", b.id));
                }
                if !c.is_kl() || c.has("fragment") || c.has("ignore") {
                    continue;
                }
                out.push(DocTest { name: format!("built-in {} (example {})", b.id, k + 1), program: example_program(&c.text, None), run: !c.has("no_run"), targets: c.targets() });
            }
        }
        // The prelude's own doc examples (milestone E's `FromIterator` and
        // `DoubleEndedIterator`; the prelude has no page: the E tools
        // review's n3).
        let lines: Vec<&str> = crate::driver::PRELUDE_KL.lines().collect();
        let mut k = 0;
        while k < lines.len() {
            if !lines[k].trim_start().starts_with("///") {
                k += 1;
                continue;
            }
            let start = k;
            let mut doc = String::new();
            while k < lines.len() && lines[k].trim_start().starts_with("///") {
                let d = lines[k].trim_start().trim_start_matches("///");
                doc.push_str(d.strip_prefix(' ').unwrap_or(d));
                doc.push('\n');
                k += 1;
            }
            let owner = lines.get(k).map_or("", |l| l.trim()).split(['{', '<', '(', ':']).next().unwrap_or("").trim().to_string();
            for c in markdown::code_blocks(&doc) {
                if !c.is_kl() || c.has("fragment") || c.has("ignore") {
                    continue;
                }
                out.push(DocTest { name: format!("{owner} (lib/prelude.kl:{})", start + c.line), program: example_program(&c.text, None), run: !c.has("no_run"), targets: c.targets() });
            }
        }
    }
    (out, warnings)
}

pub struct TestOptions {
    pub input: Option<PathBuf>,
    pub lib: bool,
    pub filter: Option<String>,
    pub exact: bool,
    pub timeout: f64,
    pub leak_check: bool,
    pub checked: bool,
    pub mmio: Option<crate::target::Mmio>,
}

/// `klc test --doc`: build each example (and run it, unless `no_run`);
/// `ok` or `FAIL` per example and a summary, as `klc test` prints.
pub fn test_main(opts: TestOptions) -> ExitCode {
    let set = match collect(&Options { input: opts.input.clone(), lib: opts.lib, private: true }) {
        Ok(s) => s,
        Err(msg) => {
            eprint!("{msg}");
            if !msg.ends_with('\n') {
                eprintln!();
            }
            return ExitCode::from(1);
        }
    };
    let dir = match crate::driver::TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("klc: can't create a temporary directory: {e}");
            return ExitCode::from(1);
        }
    };
    // The examples of the file given and its own modules (not klc's
    // libraries'), or of the libraries and the built-ins.
    let (tests, warnings) = doc_tests(&set, &|p: &Page| opts.lib || !p.builtin, opts.lib);
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    // An example is a program next to the file, so that its `use` finds the
    // file's modules; klc's own library files (`klc test --doc
    // lib/text.kl` in klc's checkout) and the libraries are used as klc's
    // built-in libraries, from a directory of their own.
    let own_library = opts.input.as_ref().is_some_and(|i| {
        let stem = i.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        matches!((crate::driver::read_file(i), crate::driver::library(&stem)), (Some(Ok(a)), Some(b)) if a == b)
    });
    let home = match &opts.input {
        Some(i) if !own_library => i.parent().map(Path::to_path_buf).unwrap_or_default(),
        _ => dir.0.clone(),
    };
    let wanted = |t: &DocTest| opts.filter.as_ref().is_none_or(|f| if opts.exact { t.name == *f } else { t.name.contains(f.as_str()) });
    let chosen: Vec<&DocTest> = tests.iter().filter(|t| wanted(t)).collect();
    // Each line written as it is made; a failed write ends the report,
    // exit status 1 and nothing said (KF12: `println!` panicked).
    macro_rules! say {
        ($($t:tt)*) => {
            if !crate::out(&format!("{}\n", format_args!($($t)*))) {
                return ExitCode::from(1);
            }
        };
    }
    let what = opts.input.as_ref().map_or("klc's libraries".to_string(), |i| i.display().to_string());
    if tests.is_empty() {
        say!("no doc tests: the doc comments of {what} have no Kl examples");
        return ExitCode::SUCCESS;
    }
    if chosen.is_empty() {
        let how = if opts.exact { "is" } else { "contains" };
        say!("no doc test matches: no example's name {how} `{}` (of {})", opts.filter.as_deref().unwrap_or(""), tests.len());
        say!("0 passed, 0 failed");
        return ExitCode::from(1);
    }
    let host = crate::target::host();
    let here = if host == crate::target::Target::KlausscpuLinux { "linux" } else { "x86" };
    let (mut passed, mut failed, mut skipped) = (0, 0, 0);
    for (k, t) in chosen.iter().enumerate() {
        if let Some(ts) = t.targets.as_ref().filter(|ts| !ts.iter().any(|x| x == here)) {
            skipped += 1;
            say!("skip  {} (for {}, not {here})", t.name, ts.join(", "));
            continue;
        }
        let exe = dir.0.join(format!("doc{k}"));
        let build = crate::driver::BuildOptions {
            lib: false,
            input: home.join(format!("doctest_{k}.kl")),
            output: exe.clone(),
            target: host,
            mmio: opts.mmio,
            emit_ll: false,
            opt: 0,
            leak_check: opts.leak_check,
            checked: opts.checked,
            debug: false,
            c_files: Vec::new(),
            libs: Vec::new(),
            test: false,
            text: Some(t.program.clone()),
        };
        let result = match crate::driver::build_program(&build) {
            Err(msg) => Err(("does not compile".to_string(), msg)),
            Ok(_) if !t.run => Ok(" (built, not run)"),
            Ok(_) => match crate::testrun::run_limited(&mut Command::new(&exe), opts.timeout) {
                Err(e) => Err((e, String::new())),
                Ok((o, e, status)) => {
                    let (o, e) = (String::from_utf8_lossy(&o).into_owned(), String::from_utf8_lossy(&e).into_owned());
                    let leak = e.lines().find(|l| l.starts_with("leak check: ") && !l.contains(": 0 allocations outstanding")).filter(|_| opts.leak_check || opts.checked);
                    match status {
                        None => Err((format!("timed out after {} s", opts.timeout), o + &e)),
                        Some(s) if !s.success() => {
                            let why = match e.lines().find(|l| l.contains("panic at ")) {
                                Some(p) => p.trim_start_matches('\u{1}').to_string(),
                                None => match s.code() {
                                    Some(c) => format!("exit status {c}"),
                                    None => format!("killed ({s})"),
                                },
                            };
                            Err((why, o + &e))
                        }
                        Some(_) if leak.is_some() => Err((leak.unwrap().to_string(), o + &e)),
                        Some(_) => Ok(""),
                    }
                }
            },
        };
        match result {
            Ok(note) => {
                passed += 1;
                say!("ok    {}{note}", t.name);
            }
            Err((why, output)) => {
                failed += 1;
                say!("FAIL  {} ({why})", t.name);
                if !output.trim().is_empty() {
                    for l in output.lines() {
                        say!("      {l}");
                    }
                }
                say!("      --- the example as compiled");
                for (n, l) in t.program.lines().enumerate() {
                    say!("      {:3} {l}", n + 1);
                }
            }
        }
    }
    if skipped > 0 {
        say!("{passed} passed, {failed} failed, {skipped} skipped");
    } else {
        say!("{passed} passed, {failed} failed");
    }
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

#[cfg(test)]
#[path = "doc_tests.rs"]
mod tests;
