//! `klc dump-ast` (hidden, self-hosting SH1): the oracle klk's front end is
//! compared with. A canonical text of what the lexer, the parser and the
//! module loader make of a file:
//!
//! - `klc dump-ast --tokens FILE`: each token (`{:?}`), then the
//!   diagnostics;
//! - `klc dump-ast FILE`: the file's syntax tree, one top-level node per line
//!   (`{:?}`, which every ast.rs type derives, so nothing is left out), then
//!   the diagnostics;
//! - `klc dump-ast --modules [--digest-builtin] FILE`: the module loader
//!   (`modules::load_files`, before `merge`): each module's `ModInfo`, a
//!   digest of its text (after blanking) and its tree; with
//!   `--digest-builtin` a built-in module's tree lines are replaced by their
//!   digest; then the regions and the diagnostics;
//! - `klc dump-ast --merged [--digest-builtin] FILE` (SH2): `modules::load`,
//!   `merge` included: the merged tree (names are keys; with
//!   `--digest-builtin` the items of built-in modules are one digest), then
//!   `Modules` (each `ModInfo` with its `imports` as sorted `import` lines,
//!   the keys, the items and the devices sorted), the regions and the
//!   diagnostics.
//!
//! `--sites` (SH2) adds a `sites` section after the rendered diagnostics:
//! where klc made each one (`Diag::site`), for klk's harness, which compares
//! the output without it.
//!
//! Self-hosting SH6a0 (hidden, as the rest):
//! - `klc dump-ast --roles FILE`: each token (`{:?}`) with the role the
//!   parser gave it (`parser::Role`, what `klc fmt` spaces by), then the
//!   diagnostics;
//! - `--fixes` (here, in `klc dump-hir` and `klc dump-ide`) adds a `fixes`
//!   section at the end: each fix of each diagnostic (`Diag::fixes`, which
//!   the language server's quick fixes are), with its edits and where klc
//!   made it (`Fix::site`).
//!
//! The diagnostics are printed twice: as the list holds them (in the order
//! they were pushed, with every span, `fixes` left out), then as klc renders
//! them. Exit status 0 when the dump is printed (errors or not), 1 when the
//! file can't be read.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use crate::ast;
use crate::diag::{Diags, Source};
use crate::{driver, lexer, modules, parser};

const USAGE: &str = "usage: klc dump-ast [--tokens | --roles | --modules [--digest-builtin] | --merged [--digest-builtin]] [--sites] [--fixes] FILE";

/// FNV-1a, 64 bits.
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// A message on one line: `\` and line ends escaped.
pub fn escaped(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

/// The lines of one file's syntax tree.
fn tree_lines(m: &ast::Module) -> String {
    let mut out = String::new();
    for it in &m.items {
        let _ = writeln!(out, "item {it:?}");
    }
    for u in &m.uses {
        let _ = writeln!(out, "use {u:?}");
    }
    for b in &m.broken {
        let _ = writeln!(out, "broken {b:?}");
    }
    for h in &m.impls {
        let _ = writeln!(out, "impl {h:?}");
    }
    for mv in &m.move_names {
        let _ = writeln!(out, "move_name {mv:?}");
    }
    out
}

/// `--merged`: the merged tree, then `Modules` (SH2).
fn merged_lines(out: &mut String, m: &ast::Module, digest: bool) {
    // (Whole: a new field is a compile error here until it is printed.)
    let ast::Module { items: m_items, uses, mods, broken, impls, move_names } = m;
    // The items of built-in modules as one digest (they are the same in
    // every program); the program's own modules' items in full.
    let mut lib = String::new();
    for it in m_items {
        let at = item_pos(it);
        if digest && mods.list.get(mods.at(at)).is_some_and(|x| x.builtin) {
            let _ = writeln!(lib, "item {it:?}");
        } else {
            let _ = writeln!(out, "item {it:?}");
        }
    }
    if digest {
        let _ = writeln!(out, "digest {:016x}", fnv(lib.as_bytes()));
    }
    for u in uses {
        let _ = writeln!(out, "use {u:?}");
    }
    for b in broken {
        let _ = writeln!(out, "broken {b:?}");
    }
    for h in impls {
        let _ = writeln!(out, "impl {h:?}");
    }
    for mv in move_names {
        let _ = writeln!(out, "move_name {mv:?}");
    }
    let modules::Modules { list, items, keys, devices, j_regions } = mods;
    for (i, info) in list.iter().enumerate() {
        let mut shown = info.clone();
        shown.imports.clear();
        let _ = writeln!(out, "module {i} {shown:?}");
        let mut im: Vec<(&String, &(String, crate::diag::Span))> = info.imports.iter().collect();
        im.sort_by(|a, b| a.0.cmp(b.0));
        for (n, (k, sp)) in im {
            let _ = writeln!(out, "import {i} {n:?} {k:?} {sp:?}");
        }
    }
    let mut ks: Vec<&String> = keys.iter().collect();
    ks.sort();
    for k in ks {
        let _ = writeln!(out, "key {k:?}");
    }
    let mut its: Vec<(&String, &modules::ItemMeta)> = items.iter().collect();
    its.sort_by(|a, b| a.0.cmp(b.0));
    for (k, it) in its {
        let _ = writeln!(out, "meta {k:?} {it:?}");
    }
    let mut ds: Vec<&String> = devices.iter().collect();
    ds.sort();
    for d in ds {
        let _ = writeln!(out, "device {d:?}");
    }
    let _ = writeln!(out, "regions {j_regions:?}");
}

/// Where an item is (`modules::item_span`'s position): its module.
fn item_pos(it: &ast::Item) -> u32 {
    match it {
        ast::Item::Fn(f) => f.name.span.lo,
        ast::Item::Struct(s) => s.name.span.lo,
        ast::Item::Enum(e) => e.name.span.lo,
        ast::Item::Device(d) => d.name.span.lo,
        ast::Item::Global(g) => g.name.span.lo,
        ast::Item::Interrupt(d) => d.span.lo,
        ast::Item::Every(e) => e.span.lo,
        ast::Item::Trait(t) => t.name.span.lo,
        ast::Item::Impl(i) => i.span.lo,
    }
}

/// The diagnostics: the list as pushed, then rendered; with `sites`, where
/// klc made each (SH2).
pub fn diagnostics_sites(out: &mut String, diags: &Diags, src: &Source, sites: bool) {
    diagnostics(out, diags, src);
    if sites {
        out.push_str("sites\n");
        for (i, d) in diags.list.iter().enumerate() {
            let _ = writeln!(out, "site {i} {}:{}", d.site.file(), d.site.line());
        }
    }
}

/// `--fixes` (SH6a0): each fix of each diagnostic, in the list's order,
/// with its site and edits (spans in the position space of all files).
pub fn fixes(out: &mut String, diags: &Diags) {
    out.push_str("fixes\n");
    for (i, d) in diags.list.iter().enumerate() {
        for (j, f) in d.fixes.iter().enumerate() {
            let crate::diag::Fix { title, edits, site } = f;
            let _ = writeln!(out, "fix {i} {j} {}:{} {}", site.file(), site.line(), escaped(title));
            for (sp, t) in edits {
                let _ = writeln!(out, "  edit {} {} {}", sp.lo, sp.hi, escaped(t));
            }
        }
    }
}

/// The diagnostics: the list as pushed, then rendered.
pub fn diagnostics(out: &mut String, diags: &Diags, src: &Source) {
    out.push_str("diagnostics\n");
    for d in &diags.list {
        let _ = writeln!(out, "diag {} {} {} {}", d.span.lo, d.span.hi, if d.warning { "warning" } else { "error" }, escaped(&d.msg));
        for (s, n) in &d.notes {
            match s {
                Some(s) => {
                    let _ = writeln!(out, "  note {} {} {}", s.lo, s.hi, escaped(n));
                }
                None => {
                    let _ = writeln!(out, "  note - - {}", escaped(n));
                }
            }
        }
        for h in &d.helps {
            let _ = writeln!(out, "  help {}", escaped(h));
        }
    }
    out.push_str("rendered\n");
    out.push_str(&diags.render_all(src));
}

pub fn main(args: &[String]) -> ExitCode {
    let mut tokens = false;
    let mut mods = false;
    let mut digest = false;
    let mut merged = false;
    let mut sites = false;
    let mut roles = false;
    let mut with_fixes = false;
    let mut file = None;
    for a in args {
        match a.as_str() {
            "--tokens" => tokens = true,
            "--roles" => roles = true,
            "--fixes" => with_fixes = true,
            "--modules" => mods = true,
            "--digest-builtin" => digest = true,
            "--merged" => merged = true,
            "--sites" => sites = true,
            s if s.starts_with('-') => {
                eprintln!("klc dump-ast: unknown option `{s}`\n{USAGE}");
                return ExitCode::from(2);
            }
            s => file = Some(s.to_string()),
        }
    }
    let Some(path) = file else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if (tokens as u8 + roles as u8 + mods as u8 + merged as u8) > 1 || (digest && !mods && !merged) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    // As `klc build` reads the program's file (driver::compile_to_ll).
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            println!("error: klc: can't read {}: {e}", Path::new(&path).display());
            return ExitCode::from(1);
        }
    };
    let mut out = String::new();
    let _ = writeln!(out, "file {path}");
    let mut src = Source::new(path.clone(), text);
    let mut diags = Diags::default();
    if tokens {
        let toks = lexer::lex(&src.files[0].text, 0, &mut diags);
        for t in &toks {
            let _ = writeln!(out, "tok {t:?}");
        }
    } else if roles {
        let toks = lexer::lex(&src.files[0].text, 0, &mut diags);
        let (_, roles) = parser::parse_with_roles(toks.clone(), &mut diags);
        for (t, r) in toks.iter().zip(&roles) {
            let _ = writeln!(out, "tok {t:?} {r:?}");
        }
        if roles.len() != toks.len() {
            let _ = writeln!(out, "roles {} tokens {}", roles.len(), toks.len());
        }
    } else if merged {
        let files = modules::Files { library: &driver::library, read: &driver::read_file, context: &[] };
        let m = modules::load(&files, &mut src, &mut diags);
        merged_lines(&mut out, &m, digest);
    } else if !mods {
        let toks = lexer::lex(&src.files[0].text, 0, &mut diags);
        let m = parser::parse(toks, &mut diags);
        out.push_str(&tree_lines(&m));
    } else {
        let files = modules::Files { library: &driver::library, read: &driver::read_file, context: &[] };
        let l = modules::load_files(&files, &mut src, &mut diags);
        for (m, info) in l.infos.iter().enumerate() {
            let _ = writeln!(out, "module {m} {info:?}");
            match src.files.iter().find(|f| f.base == info.base as usize && f.path == info.path) {
                Some(f) => {
                    let _ = writeln!(out, "text {:016x} {}", fnv(f.text.as_bytes()), f.text.len());
                }
                None => out.push_str("text none\n"),
            }
            let lines = tree_lines(&l.parsed[m]);
            if digest && info.builtin {
                let _ = writeln!(out, "digest {:016x}", fnv(lines.as_bytes()));
            } else {
                out.push_str(&lines);
            }
        }
        let _ = writeln!(out, "regions {:?}", l.regions);
    }
    diagnostics_sites(&mut out, &diags, &src, sites);
    if with_fixes {
        fixes(&mut out, &diags);
    }
    print!("{out}");
    ExitCode::SUCCESS
}
