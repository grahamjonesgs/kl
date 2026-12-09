//! klc: the Kl compiler.
//!
//! Pipeline: lexer -> parser (ast) -> names + check (hir) -> lower (LLVM IR
//! text) -> clang, linked with the C runtime (runtime/klrt.c).

mod ast;
mod attrs;
mod borrow;
mod cabi;
mod cdata;
mod cheader;
mod check;
mod debuginfo;
mod device;
mod diag;
mod doc;
mod doc_builtins;
mod doc_html;
mod driver;
mod drops;
mod dump;
mod dump_hir;
mod dynobj;
#[cfg(test)]
mod dynobj_tests;
mod fmt;
mod gtraits;
mod gen_board;
mod hir;
mod hoist;
mod ide;
mod jlib;
mod json;
mod lsp;
mod lt2u;
mod markdown;
mod modules;
mod lexer;
mod loans;
mod lower;
mod mono;
mod names;
mod own;
mod parser;
mod target;
mod testrun;
mod types;
#[cfg(test)]
mod viewstructs_tests;
#[cfg(test)]
mod lts_tests;
#[cfg(test)]
mod lt2_tests;
#[cfg(test)]
mod lt2u_tests;
#[cfg(test)]
mod lt2x_tests;
#[cfg(test)]
mod lt2w_tests;
#[cfg(test)]
mod lt3b_tests;
#[cfg(test)]
mod lifetimes_tests;
#[cfg(test)]
mod lt1x_tests;
#[cfg(test)]
mod lt1p_tests;
#[cfg(test)]
mod lt1b2_tests;
#[cfg(test)]
mod ltsfu_tests;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

use driver::BuildOptions;
use target::{Mmio, Target};

const USAGE: &str = "\
usage: klc build FILE.kl [FILE.c...] [-l NAME...] [-o OUT] [--target TARGET] [--mmio linux|mock] [--emit-ll] [-g] [-O0|-O1|-O2|-O3] [--leak-check] [--checked] [--lib]
       klc run FILE.kl [FILE.c...] [-l NAME...] [--mmio linux|mock] [-g] [-O0|-O1|-O2|-O3] [--leak-check] [--checked] [-- ARGS...]
       klc test FILE.kl [FILE.c...] [-l NAME...] [--target TARGET] [--mmio linux|mock] [-g] [-O0|-O1|-O2|-O3] [--leak-check] [--checked] [--filter TEXT [--exact]] [--timeout SECONDS] [-- ARGS...]
       klc test --doc (FILE.kl | --lib) [--mmio linux|mock] [--leak-check] [--checked] [--filter TEXT [--exact]] [--timeout SECONDS]
       klc fmt [--check | --diff] PATH...      (or klc fmt --stdin)
       klc doc (FILE.kl | --lib) [-o DIR] [--private]   (`klc doc --help` says more)
       klc gen-board MMIO_MAP.md OVERRIDES     (writes board.kl to stdout)
       klc lsp                                 (a language server on stdin/stdout)

  build      compile FILE.kl to an executable (default name: FILE); with
             --lib, to a static library for a C program (default name:
             libFILE.a, and the C header FILE.h of its `export fn`s beside
             it): no `main`, the runtime set up when the C program starts
  run        build for the machine klc runs on (x86_64-linux on the PC,
             klausscpu-linux on the board) and run the program, with the
             ARGS after `--` as its arguments; exits with its status
  test       build FILE.kl's tests (each `test fn` in it and its modules)
             and run each in a process of its own, or an emulator run of its
             own for klausscpu-none (klausscc --emulate); prints `ok` or
             `FAIL` per test and a summary; exits with 0 only if all pass.
             The target is this machine's (the default) or klausscpu-none.
             --filter TEXT runs the tests whose name contains TEXT (with
             --exact, the test named TEXT); --timeout SECONDS limits each test (default 10); the ARGS after
             `--` are each test's arguments
  test --doc build and run the Kl examples in the doc comments of FILE.kl
             and its modules (--lib: of klc's libraries and built-ins),
             each a program of its own for this machine; prints `ok` or
             `FAIL` per example and a summary
  doc        write reference pages (HTML) from the doc comments of FILE.kl
             and the modules it uses (--lib: klc's libraries), to DIR
             (default kldoc); --private includes items that aren't pub
  fmt        format Kl files in place (a directory: its .kl files) in Kl's
             one style; --check lists the files that would change and
             --diff shows how, both changing nothing (exit status 1 if
             anything would change); --stdin formats standard input to
             standard output. `klc fmt --help` says more
  gen-board  generate lib/board.kl from klaussCPU's MMIO_MAP.md and
             lib/board.overrides
  lsp        serve the Language Server Protocol on stdin and stdout, for
             editors: diagnostics, hover, go to definition, references,
             completion, the outline and formatting (editors/vscode uses it)
  FILE.c     C files to compile (with the target's clang and C library) and
             link with the program: its `extern fn`s can call them, and they
             can call its `export fn`s
  -l NAME    link the library NAME (libNAME), as the C compiler's -l
  -o OUT     output file; with --emit-ll, `-` writes the IR to stdout
  --target   x86_64-linux, klausscpu-linux (the board's Linux, the default)
             or klausscpu-none (bare metal: an ELF for klausscc or the board).
             klc on the board builds for klausscpu-linux with the board's
             clang, and for klausscpu-none with a bare-metal kit
             (KLC_KLAUSSCPU_RUNTIME); it has no x86_64-linux
  --mmio     how a hosted program reaches device registers: linux (the
             klausscpu-mmio driver; the default for klausscpu-linux) or
             mock (an in-memory register file with a log; the default for
             x86_64-linux)
  --emit-ll  write LLVM IR (default name: FILE.ll) instead of an executable
             (C files and libraries are then not used)
  -g         debug information (DWARF) for lldb or gdb; the default
             optimisation level becomes -O0
  -O<n>      clang optimisation level (default: -O2, or -O0 with -g)
  --leak-check  count heap allocations and frees; report what is left at exit
  --checked  a checked build: panic on use after free, double free, freeing
             what isn't a heap block's start, views of a [dyn] array or
             String that grew and moved, and pointers into returned stack
             frames (slower, and freed memory is never reused; implies
             --leak-check)
";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("klc: {msg}\n{USAGE}");
    ExitCode::from(2)
}

/// klc's own stack: the parser, the checker and the constant evaluator
/// recurse (a chain of constants each using the next one is evaluated
/// depth first), so the 8 MB of a main thread would be too little for a
/// long chain. Sized (KF2) for the tallest expression the parser takes
/// (parser::MAX_HEIGHT, with MAX_NESTING levels in it): 16,384 chained
/// method calls need 119 MB in a release build and 1.3 GB in a debug
/// build, whose frames are about 11 times larger. Address space only:
/// what a program doesn't reach isn't used.
const STACK: usize = if cfg!(debug_assertions) { 2048 << 20 } else { 256 << 20 };

/// The stack if STACK can't be had (an address space limit, `ulimit -v`):
/// main's before KF2.
const STACK_SMALL: usize = 64 << 20;

fn main() -> ExitCode {
    for size in [STACK, STACK_SMALL] {
        if let Ok(t) = std::thread::Builder::new().stack_size(size).spawn(klc_main) {
            return t.join().unwrap_or_else(|_| ExitCode::from(101));
        }
    }
    klc_main()
}

fn klc_main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(h) = std::env::var_os("KLC_HOST")
        && !matches!(h.to_str(), Some("x86_64-linux" | "klausscpu-linux"))
    {
        return usage_error(&format!("KLC_HOST is `{}`; it can be x86_64-linux or klausscpu-linux", h.to_string_lossy()));
    }
    let Some(cmd) = args.first() else {
        return usage_error("no command given");
    };
    if cmd == "-h" || cmd == "--help" || cmd == "help" {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if cmd == "gen-board" {
        return gen_board::main(&args[1..]);
    }
    if cmd == "lsp" {
        return lsp::main();
    }
    if cmd == "fmt" {
        return fmt::main(&args[1..]);
    }
    if cmd == "doc" {
        return doc::main(&args[1..]);
    }
    // Hidden (self-hosting SH1): the oracle klk's front end is compared with.
    if cmd == "dump-ast" {
        return dump::main(&args[1..]);
    }
    // Hidden (self-hosting SH2): the oracle of klk's names and checker.
    if cmd == "dump-hir" {
        return dump_hir::main(&args[1..]);
    }
    let (run, test) = match cmd.as_str() {
        "build" => (false, false),
        "run" => (true, false),
        "test" => (false, true),
        _ => return usage_error(&format!("unknown command `{cmd}`")),
    };
    let mut filter = None;
    let mut exact = false;
    // `klc test --doc` (milestone G): the doc comments' examples.
    let mut doc_tests = false;
    let mut lib = false;
    let mut timeout = None;

    let mut input = None;
    let mut output = None;
    let mut target = None;
    let mut emit_ll = false;
    let mut opt = None;
    let mut debug = false;
    let mut leak_check = false;
    let mut checked = false;
    let mut mmio = None;
    let mut c_files = Vec::new();
    let mut libs = Vec::new();
    let mut it = args[1..].iter();
    // `klc run FILE.kl -- ARGS...`: the program's arguments (milestone S).
    let mut prog_args: Vec<String> = Vec::new();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" if run || test => {
                prog_args.extend(it.by_ref().cloned());
                break;
            }
            "--filter" if test => match it.next() {
                Some(f) => filter = Some(f.clone()),
                None => return usage_error("--filter needs the text a test's name contains"),
            },
            "--exact" if test => exact = true,
            "--doc" if test => doc_tests = true,
            "--lib" => lib = true,
            "--timeout" if test => match it.next().map(|t| t.parse::<f64>()) {
                Some(Ok(t)) if t > 0.0 && t.is_finite() => timeout = Some(t),
                _ => return usage_error("--timeout needs a number of seconds (`--timeout 30`)"),
            },
            "-o" => match it.next() {
                Some(o) => output = Some(PathBuf::from(o)),
                None => return usage_error("-o needs a file name"),
            },
            "--target" => match it.next().map(|t| (t, Target::from_name(t))) {
                Some((_, Some(t))) => target = Some(t),
                Some((t, None)) => return usage_error(&format!("unknown target `{t}`")),
                None => return usage_error("--target needs a target name"),
            },
            "--mmio" => match it.next().map(|t| (t, Mmio::from_name(t))) {
                Some((_, Some(m))) => mmio = Some(m),
                Some((m, None)) => return usage_error(&format!("unknown --mmio `{m}` (linux or mock)")),
                None => return usage_error("--mmio needs linux or mock"),
            },
            "-l" => match it.next() {
                Some(l) if !l.is_empty() && !l.starts_with('-') => libs.push(l.clone()),
                _ => return usage_error("-l needs a library name (`-l m` links libm)"),
            },
            s if s.starts_with("-l") && s.len() > 2 => libs.push(s[2..].to_string()),
            "--emit-ll" => emit_ll = true,
            "--leak-check" => leak_check = true,
            "--checked" => checked = true,
            "-g" => debug = true,
            "-O0" | "-O1" | "-O2" | "-O3" => opt = Some(a.as_bytes()[2] - b'0'),
            s if s.starts_with('-') && s != "-" => return usage_error(&format!("unknown option `{s}`")),
            s if s.ends_with(".c") => c_files.push(PathBuf::from(s)),
            s => {
                if input.is_some() {
                    return usage_error("more than one Kl file (a program's modules are found through `use`; C files end in `.c`)");
                }
                input = Some(PathBuf::from(s));
            }
        }
    }
    if lib && run {
        return usage_error("`run` runs a program; a library for C (--lib) has no `main` to run: build it with `klc build --lib` and link it into a C program");
    }
    if lib && test && !doc_tests {
        return usage_error("--lib goes with --doc: `klc test --doc --lib` runs the examples of klc's libraries");
    }
    if doc_tests {
        if lib == input.is_some() {
            return usage_error(if lib { "`klc test --doc --lib` takes no file" } else { "no input file (or --lib)" });
        }
        if target.is_some_and(|t| t != target::host()) || !c_files.is_empty() || !libs.is_empty() || debug || !prog_args.is_empty() || opt.is_some() {
            return usage_error("`klc test --doc` builds each example for this machine; it takes no --target, C files, -l, -g, -O or arguments");
        }
        if exact && filter.is_none() {
            return usage_error("--exact goes with --filter NAME: it runs the example named NAME");
        }
        return doc::test_main(doc::TestOptions { input, lib, filter, exact, timeout: timeout.unwrap_or(testrun::DEFAULT_TIMEOUT), leak_check, checked, mmio });
    }
    let Some(input) = input else {
        return usage_error("no input file");
    };
    let opt = opt.unwrap_or(if debug { 0 } else { 2 });

    if test {
        let host = target::host();
        let target = target.unwrap_or(host);
        if target != host && target != Target::KlausscpuNone {
            return usage_error(&format!(
                "`test` runs the tests, so it builds for this machine ({}) or for bare metal on the emulator (klausscpu-none); for {}, run `klc test` there",
                host.name(),
                target.name()
            ));
        }
        if emit_ll || output.is_some() {
            return usage_error("`test` takes no -o or --emit-ll");
        }
        if mmio.is_some() && target == Target::KlausscpuNone {
            return usage_error("--mmio is for hosted targets; bare metal accesses registers directly");
        }
        if !prog_args.is_empty() && target == Target::KlausscpuNone {
            return usage_error("a bare-metal test has no arguments (the `--` ARGS are for Linux)");
        }
        let build = BuildOptions { input, output: PathBuf::new(), target, mmio, emit_ll: false, opt, leak_check, checked, debug, c_files, libs, test: true, text: None, lib: false };
        if exact && filter.is_none() {
            return usage_error("--exact goes with --filter NAME: it runs the test named NAME");
        }
        return testrun::main(testrun::TestOptions { build, filter, exact, timeout: timeout.unwrap_or(testrun::DEFAULT_TIMEOUT), args: prog_args });
    }

    if run {
        let host = target::host();
        if target.is_some_and(|t| t != host) || emit_ll || output.is_some() {
            return usage_error(&format!("`run` builds for {} (this machine) only and takes no -o, --target or --emit-ll", host.name()));
        }
        return run_program(BuildOptions { input, output: PathBuf::new(), target: host, mmio, emit_ll: false, opt, leak_check, checked, debug, c_files, libs, test: false, text: None, lib: false }, &prog_args);
    }

    let target = target.unwrap_or(target::DEFAULT);
    if mmio.is_some() && target == Target::KlausscpuNone {
        return usage_error("--mmio is for hosted targets; bare metal accesses registers directly");
    }
    let output = output.unwrap_or_else(|| match (lib, emit_ll) {
        // A library for C (milestone Q2): libNAME.a beside FILE.kl.
        (true, false) => input.with_file_name(format!("lib{}.a", input.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()))),
        _ => input.with_extension(if emit_ll { "ll" } else { "" }),
    });
    let opts = BuildOptions { input, output, target, mmio, emit_ll, opt, leak_check, checked, debug, c_files, libs, test: false, text: None, lib };
    match driver::build(&opts) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprint!("{}", with_newline(msg));
            ExitCode::from(1)
        }
    }
}

fn with_newline(mut s: String) -> String {
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// `klc run`: build into a temporary file, run it, pass its status on.
fn run_program(mut opts: BuildOptions, args: &[String]) -> ExitCode {
    // In a private directory of its own (see driver::TempDir), removed after.
    let dir = match driver::TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("klc: can't create a temporary directory: {e}");
            return ExitCode::from(1);
        }
    };
    let exe = dir.0.join("prog");
    opts.output = exe.clone();
    if let Err(msg) = driver::build(&opts) {
        eprint!("{}", with_newline(msg));
        return ExitCode::from(1);
    }
    let status = Command::new(&exe).args(args).status();
    drop(dir);
    match status {
        Ok(s) => match s.code() {
            Some(c) => ExitCode::from(c as u8),
            None => {
                eprintln!("klc: the program was killed ({s})");
                ExitCode::from(128)
            }
        },
        Err(e) => {
            eprintln!("klc: can't run the program: {e}");
            ExitCode::from(1)
        }
    }
}
