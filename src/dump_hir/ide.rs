//! `klc dump-ide` (hidden, self-hosting SH6a0): the oracle of klk's
//! recorder and fixes (SH6's design §2.1).
//!
//! `klc dump-ide [--target T] [--module] [--off] FILE` runs the front end as
//! the language server analyses a document (lsp.rs `analyze`: J's library
//! loaded, `front_end(.., module_ok)`; `--module` checks a file without
//! `fn main` as a module, as the server does), with ide.rs recording, and
//! prints:
//! - `index`: the whole `Index`, every struct destructured (R5): the tables
//!   by id (dump-hir's raw printer: types by id), then each list in recorded
//!   order (`held` by its function's span: klc's order there is a hash
//!   map's), each record with the site klc made it at (`@FILE:LINE`), then
//!   the calls that set or edit records (`call KIND ARGS uses U locals L
//!   @SITE`), in call order;
//! - the diagnostics as `klc dump-ast` prints them, their `sites`, and
//!   their `fixes` (`dump::fixes`, each fix with its site).
//!
//! `--off` leaves recording off and prints the diagnostics only: the
//! on/off form compares them with the recording run's (a report may
//! compute, but may change nothing but the index). Where klc panics, as the
//! server answers ("klc's checker failed"), the dump is `panic` and no
//! index. Exit status 0 when the dump is printed, 1 when the file can't be
//! read, 2 on a usage error.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use super::{Canon, sp};
use crate::dump::escaped;
use crate::ide::{Index, Site};
use crate::target::Target;
use crate::{driver, modules};

const USAGE: &str = "usage: klc dump-ide [--target TARGET] [--module] [--off] FILE";

fn at(s: Option<&Site>) -> String {
    s.map_or("@-".to_string(), |s| format!("@{}:{}", s.file(), s.line()))
}

fn span(s: crate::diag::Span) -> String {
    format!("{} {}", s.lo, s.hi)
}

/// The whole index, in recorded order, each record with its site.
fn index_lines(o: &mut String, ix: &Index) {
    // (Whole: a new field is a compile error here until it is printed.)
    let Index {
        uses,
        exprs,
        locals,
        structs: _,
        struct_spans,
        enums: _,
        enum_spans,
        devices,
        device_spans,
        regs,
        funcs,
        globals,
        params: _,
        insts,
        traits: _,
        ops,
        drops,
        notes,
        assoc,
        verdicts,
        view_verdicts,
        held,
        sites,
    } = ix;
    let crate::ide::Sites { uses: s_uses, exprs: s_exprs, locals: s_locals, insts: s_insts, ops: s_ops, drops: s_drops, notes: s_notes, assoc: s_assoc, held: s_held, calls } = sites;
    // (`structs`, `enums`, `params` and `traits` through the tables, as
    // dump-hir's raw dumps print them: ids and all.)
    let c = Canon { d: ix.defs(), fns: funcs.iter().map(|f| f.name.clone()).collect(), raw: true };
    o.push_str("index\n");
    super::tables(o, &c.d, (0, 0, 0));
    super::marks(o, &c);
    super::traits(o, &c);
    for (k, s) in struct_spans.iter().enumerate() {
        let _ = writeln!(o, "struct-span {k} {}", sp(*s));
    }
    for (k, s) in enum_spans.iter().enumerate() {
        let _ = writeln!(o, "enum-span {k} {}", sp(*s));
    }
    for (k, d) in devices.iter().enumerate() {
        let _ = writeln!(o, "device {k} {d:?} span {}", device_spans.get(k).map_or("-".into(), |s| sp(*s)));
    }
    if device_spans.len() > devices.len() {
        let _ = writeln!(o, "device-spans {}", device_spans.len());
    }
    for (k, r) in regs.iter().enumerate() {
        let _ = writeln!(o, "reg {k} {r:?}");
    }
    for (k, f) in funcs.iter().enumerate() {
        let crate::ide::Sig { name, params, ret, span: fs, abi, unsafe_, method, test, variadic, generics, impl_generics, trait_fn, recv, wheres, local_bounds, regions } = f;
        let ps: Vec<String> = params.iter().map(|(n, t)| format!("{n}: {}", c.ty(t))).collect();
        let ws: Vec<String> = wheres.iter().map(|(t, i)| format!("{}: {}", c.ty(t), c.inst(i))).collect();
        let lb: Vec<String> = local_bounds.iter().map(|(p, i)| format!("{p:?}: {}", c.inst(i))).collect();
        let _ = writeln!(
            o,
            "func {k} {name:?} ({}) -> {} @{} abi {abi:?} unsafe {unsafe_} method {method:?} test {test} variadic {variadic} generics {generics:?} impl_generics {impl_generics} trait_fn {trait_fn:?} recv {recv:?} wheres [{}] local_bounds [{}] regions {}",
            ps.join(", "),
            c.ty(ret),
            sp(*fs),
            ws.join(", "),
            lb.join(", "),
            regions.as_ref().map_or("-".to_string(), |r| super::regions_text(r)),
        );
    }
    for (k, g) in globals.iter().enumerate() {
        let crate::ide::GlobalInfo { name, ty, mutable, shared, span: gs, attrs, extern_ } = g;
        let _ = writeln!(o, "global {k} {name:?} {} mutable {mutable} shared {shared} @{} attrs {attrs:?} extern {extern_}", ty.as_ref().map_or("-".to_string(), |t| c.ty(t)), sp(*gs));
    }
    for (i, (s, d)) in uses.iter().enumerate() {
        let _ = writeln!(o, "use {} {d:?} {}", span(*s), at(s_uses.get(i)));
    }
    for (i, (s, t)) in exprs.iter().enumerate() {
        let _ = writeln!(o, "expr {} {} {}", span(*s), c.ty(t), at(s_exprs.get(i)));
    }
    for (i, l) in locals.iter().enumerate() {
        let crate::ide::Local { name, ty, decl, kind, scope } = l;
        let _ = writeln!(o, "local {name:?} {} decl {} kind {kind} scope {} {}", c.ty(ty), span(*decl), span(*scope), at(s_locals.get(i)));
    }
    for (i, (s, targs)) in insts.iter().enumerate() {
        let ts: Vec<String> = targs.iter().map(|(p, t)| format!("P{p}={}", c.ty(t))).collect();
        let _ = writeln!(o, "inst {} [{}] {}", span(*s), ts.join(", "), at(s_insts.get(i)));
    }
    for (i, (s, answers)) in ops.iter().enumerate() {
        let _ = writeln!(o, "op {} {answers:?} {}", span(*s), at(s_ops.get(i)));
    }
    for (i, (s, t)) in drops.iter().enumerate() {
        let _ = writeln!(o, "drop {} {} {}", span(*s), at(s_drops.get(i)), escaped(t));
    }
    for (i, (s, t)) in notes.iter().enumerate() {
        let _ = writeln!(o, "note {} {} {}", span(*s), at(s_notes.get(i)), escaped(t));
    }
    for (i, (s, imp, t)) in assoc.iter().enumerate() {
        let _ = writeln!(o, "assoc {} {imp:?} {} {}", span(*s), c.ty(t), at(s_assoc.get(i)));
    }
    for (f, p, call, why) in verdicts {
        let _ = writeln!(o, "verdict F{f} P{p} {} {}", if *call { "call-only" } else { "result-only" }, why.as_ref().map_or("-".to_string(), |w| escaped(w)));
    }
    let mut vv: Vec<(&usize, &Option<String>)> = view_verdicts.iter().collect();
    vv.sort_by_key(|x| *x.0);
    for (p, why) in vv {
        let _ = writeln!(o, "view-verdict P{p} {}", why.as_ref().map_or("-".to_string(), |w| escaped(w)));
    }
    // (By the function's span, stably: `held_results` walks the classes
    // and xpart in their maps' order, which hash iteration decides; a
    // function's lines keep their order, which the hover shows, lsp.rs.)
    let mut hs: Vec<(usize, &(crate::diag::Span, String))> = held.iter().enumerate().collect();
    hs.sort_by_key(|(_, (s, _))| (s.lo, s.hi));
    for (i, (s, t)) in hs {
        let _ = writeln!(o, "held {} {} {}", span(*s), at(s_held.get(i)), escaped(t));
    }
    for (what, args, u, l, s) in calls {
        let _ = writeln!(o, "call {what} {} uses {u} locals {l} {}", escaped(args), at(Some(s)));
    }
    // (The site lists are as long as theirs: a report that pushes without
    // its site would show here.)
    let lens = [
        ("uses", uses.len(), s_uses.len()),
        ("exprs", exprs.len(), s_exprs.len()),
        ("locals", locals.len(), s_locals.len()),
        ("insts", insts.len(), s_insts.len()),
        ("ops", ops.len(), s_ops.len()),
        ("drops", drops.len(), s_drops.len()),
        ("notes", notes.len(), s_notes.len()),
        ("assoc", assoc.len(), s_assoc.len()),
        ("held", held.len(), s_held.len()),
    ];
    for (what, n, m) in lens {
        if n != m {
            let _ = writeln!(o, "sites-mismatch {what} {n} {m}");
        }
    }
    o.push_str("end-index\n");
}

pub fn main(args: &[String]) -> ExitCode {
    let mut target = Target::X86_64Linux;
    let mut module = false;
    let mut off = false;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--target" => match it.next().and_then(|t| Target::from_name(t)) {
                Some(t) => target = t,
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            "--module" => module = true,
            "--off" => off = true,
            s if s.starts_with('-') => {
                eprintln!("klc dump-ide: unknown option `{s}`\n{USAGE}");
                return ExitCode::from(2);
            }
            s => {
                if file.is_some() {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
                file = Some(s.to_string());
            }
        }
    }
    let Some(path) = file else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            println!("error: klc: can't read {}: {e}", Path::new(&path).display());
            return ExitCode::from(1);
        }
    };
    let mut out = String::new();
    let _ = writeln!(out, "file {path}");
    let _ = writeln!(out, "target {} module {module} record {}", target.name(), if off { "off" } else { "on" });
    // As lsp.rs's `analyze`.
    if !off {
        crate::ide::start();
    }
    let files = modules::Files { library: &driver::library, read: &driver::read_file, context: &[] };
    let front = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::jlib::with_all(|| driver::front_end(path.clone(), text, target, target.default_mmio(), &files, module))));
    let index = crate::ide::take();
    match front {
        Ok(f) => {
            if !off {
                index_lines(&mut out, &index);
            }
            crate::dump::diagnostics_sites(&mut out, &f.diags, &f.src, true);
            crate::dump::fixes(&mut out, &f.diags);
            let errors = f.diags.list.iter().filter(|d| !d.warning).count();
            let _ = writeln!(out, "end diagnostics {} errors {errors} checked {}", f.diags.list.len(), f.prog.is_some());
        }
        Err(_) => out.push_str("panic\n"),
    }
    print!("{out}");
    ExitCode::SUCCESS
}
