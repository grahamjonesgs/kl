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
//!   digest; then the regions and the diagnostics.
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

const USAGE: &str = "usage: klc dump-ast [--tokens | --modules [--digest-builtin]] FILE";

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
fn escaped(s: &str) -> String {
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

/// The diagnostics: the list as pushed, then rendered.
fn diagnostics(out: &mut String, diags: &Diags, src: &Source) {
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
    let mut file = None;
    for a in args {
        match a.as_str() {
            "--tokens" => tokens = true,
            "--modules" => mods = true,
            "--digest-builtin" => digest = true,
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
    if (tokens && mods) || (digest && !mods) {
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
    diagnostics(&mut out, &diags, &src);
    print!("{out}");
    ExitCode::SUCCESS
}
