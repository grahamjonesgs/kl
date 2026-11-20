//! klc: the Kl compiler.
//!
//! Pipeline: lexer -> parser (ast) -> names + check (hir) -> lower (LLVM IR
//! text) -> clang, linked with the C runtime (runtime/klrt.c).

mod ast;
mod check;
mod diag;
mod driver;
mod hir;
mod lexer;
mod lower;
mod names;
mod parser;
mod target;
mod types;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

use driver::BuildOptions;
use target::Target;

const USAGE: &str = "\
usage: klc build FILE.kl [-o OUT] [--target TARGET] [--emit-ll] [-O0|-O1|-O2|-O3] [--leak-check]
       klc run FILE.kl [-O0|-O1|-O2|-O3] [--leak-check]

  build      compile FILE.kl to an executable (default name: FILE)
  run        build for x86_64-linux and run the program; exits with its status
  -o OUT     output file; with --emit-ll, `-` writes the IR to stdout
  --target   x86_64-linux or klausscpu-linux (default: klausscpu-linux)
  --emit-ll  write LLVM IR (default name: FILE.ll) instead of an executable
  -O<n>      clang optimisation level (default: -O2)
  --leak-check  count heap allocations and frees; report what is left at exit
";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("klc: {msg}\n{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        return usage_error("no command given");
    };
    if cmd == "-h" || cmd == "--help" || cmd == "help" {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let run = match cmd.as_str() {
        "build" => false,
        "run" => true,
        _ => return usage_error(&format!("unknown command `{cmd}`")),
    };

    let mut input = None;
    let mut output = None;
    let mut target = None;
    let mut emit_ll = false;
    let mut opt = 2;
    let mut leak_check = false;
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => match it.next() {
                Some(o) => output = Some(PathBuf::from(o)),
                None => return usage_error("-o needs a file name"),
            },
            "--target" => match it.next().map(|t| (t, Target::from_name(t))) {
                Some((_, Some(t))) => target = Some(t),
                Some((t, None)) => return usage_error(&format!("unknown target `{t}`")),
                None => return usage_error("--target needs a target name"),
            },
            "--emit-ll" => emit_ll = true,
            "--leak-check" => leak_check = true,
            "-O0" | "-O1" | "-O2" | "-O3" => opt = a.as_bytes()[2] - b'0',
            s if s.starts_with('-') && s != "-" => return usage_error(&format!("unknown option `{s}`")),
            s => {
                if input.is_some() {
                    return usage_error("more than one input file");
                }
                input = Some(PathBuf::from(s));
            }
        }
    }
    let Some(input) = input else {
        return usage_error("no input file");
    };

    if run {
        if target.is_some_and(|t| t != Target::X86_64Linux) || emit_ll || output.is_some() {
            return usage_error("`run` builds for x86_64-linux only and takes no -o, --target or --emit-ll");
        }
        return run_program(input, opt, leak_check);
    }

    let target = target.unwrap_or(target::DEFAULT);
    let output = output.unwrap_or_else(|| input.with_extension(if emit_ll { "ll" } else { "" }));
    let opts = BuildOptions { input, output, target, emit_ll, opt, leak_check };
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
fn run_program(input: PathBuf, opt: u8, leak_check: bool) -> ExitCode {
    let exe = std::env::temp_dir().join(format!("klc-run-{}", std::process::id()));
    let opts = BuildOptions { input, output: exe.clone(), target: Target::X86_64Linux, emit_ll: false, opt, leak_check };
    if let Err(msg) = driver::build(&opts) {
        eprint!("{}", with_newline(msg));
        return ExitCode::from(1);
    }
    let status = Command::new(&exe).status();
    let _ = std::fs::remove_file(&exe);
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
