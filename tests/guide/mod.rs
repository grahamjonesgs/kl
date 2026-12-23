//! The user guide's examples (docs/guide/*.md) as test programs.
//!
//! `extract` reads every chapter, turns each tested code block into a file
//! of the kind tests/run holds (the program, then `// out:`, `// error:`
//! and the other expectation lines of tests/suite.rs's header), and the
//! suite runs those files like any other test, so the guide can't drift
//! from the compiler.
//!
//! # The info-string grammar
//!
//! A fenced block's info string is its language, then words:
//!
//! ```text
//! kl [WORD | KEY=VALUE]...        a Kl program (a VALUE with spaces is "quoted")
//! text LABEL                      the expected result of the kl block above it
//! c file=NAME.c                   a C file of the next kl program (C interop)
//! text file=NAME                  a data file of the next kl program (milestone S)
//! ```
//!
//! A `kl` block is a complete program, built for x86_64 at -O0 and -O2 and
//! run (hardware against the mock), and built for klausscpu-linux when the
//! board's clang is there. Words and keys:
//!
//! ```text
//! fail             the program must not compile; the `error` block lists
//!                  substrings (one per line) of klc's diagnostics
//! fragment         not a complete program: not tested
//! hw               documentation only: the program uses hardware
//! targets=A,B      x86, linux, baremetal (default x86,linux; baremetal
//!                  runs the klausscc emulator when it is there)
//! mock="A=V,..."   the mock's registers (KL_MMIO_MOCK)
//! switches=V       the switches, on the mock and the emulator
//! flags="..."      extra klc options (--leak-check, --target T, ...)
//! exit=N           the exit status (default 0)
//! max-instructions=N   the emulator's limit
//! uart-in="..."    bytes typed into the UART (`\r` is Enter; escapes as
//!                  in tests/suite.rs's `// uart-in:`)
//! args="..."       the program's arguments (tests/suite.rs's `// args:`;
//!                  `{dir}` is the directory of the program and its files)
//! env="K=V"        an environment variable for the program
//! c-main=NAME.c    the program is a library for C (milestone Q2): the
//!                  `c file=NAME.c` block before it is the C program
//!                  linked with it (tests/suite.rs's `// c-main:`)
//! module=NAME      not a program: module NAME (NAME.kl) of the next
//!                  program in the chapter, which is then tested as a
//!                  directory of files (main.kl and its modules)
//! test=NAME.kl     not a program but tests (milestone P): run with `klc
//!                  test NAME.kl` (as NAME.kl, beside its modules); the
//!                  `output` block is what klc test prints, `exit=` its
//!                  status
//! ```
//!
//! A `c file=NAME.c` block is a C file of the next `kl` program in the
//! chapter, which is then a directory (main.kl, its modules and C files)
//! built with the C files (`klc build main.kl NAME.c`; tests/suite.rs's
//! `// c:` lines). A `c` block without `file=` isn't tested. A `text
//! file=NAME` block is a file of the next program's directory likewise,
//! for it to read (`args="{dir}/NAME"`).
//!
//! The `text` blocks after a `kl` block (prose between them is fine, another
//! kind of code block is not) say what must happen; a `kl` block without
//! any must print nothing:
//!
//! ```text
//! text output      stdout, exactly (on bare metal the UART)
//! text error       substrings of the diagnostics, one per line (fail)
//! text stderr      substrings of stderr, one per line
//! text warning     substrings of klc's warnings, one per line
//! text input       standard input, one line per line (milestone S)
//! text uart        bare metal's UART output, when it isn't the stdout
//! text io          klausscc's board-I/O log (after crt0's lines)
//! text mmio        the mock's access log, exactly
//! ```
//!
//! Any other `text` block, and blocks in other languages, aren't tested.
//! A misspelt word, or a `text` result with no `kl` block before it, is an
//! error, so a typo can't silently turn a test off.

use std::path::{Path, PathBuf};

pub struct Extracted {
    /// Generated test programs.
    pub files: Vec<PathBuf>,
    /// `kl fragment` blocks, not tested.
    pub fragments: usize,
}

struct Block {
    info: String,
    line: usize,
    body: Vec<String>,
}

fn blocks(text: &str) -> Vec<Block> {
    let mut v = Vec::new();
    let mut cur: Option<Block> = None;
    for (i, l) in text.lines().enumerate() {
        if let Some(b) = cur.as_mut() {
            if l == "```" {
                v.push(cur.take().unwrap());
            } else {
                b.body.push(l.to_string());
            }
        } else if let Some(info) = l.strip_prefix("```").filter(|_| !l.trim_start_matches('`').contains('`')) {
            // (CommonMark, as klk's markdown.kl `fence_open` and expect.py's `guide_blocks`: a
            // backtick fence's info has no backtick, so 13-modules.md's "```` ```kl,no_run ````"
            // line opens nothing.)
            cur = Some(Block { info: info.trim().to_string(), line: i + 1, body: Vec::new() });
        }
    }
    v
}

/// Split an info string into words, keeping "quoted values" whole.
fn words(info: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in info.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

const LABELS: [&str; 8] = ["output", "error", "stderr", "warning", "uart", "io", "mmio", "input"];

fn is_result(b: &Block) -> bool {
    let w = words(&b.info);
    w.first().is_some_and(|x| x == "text") && w.get(1).is_some_and(|l| LABELS.contains(&l.as_str()))
}

pub fn extract(guide_dir: &Path, out_dir: &Path) -> Result<Extracted, String> {
    let _ = std::fs::remove_dir_all(out_dir);
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let mut mds: Vec<PathBuf> = std::fs::read_dir(guide_dir)
        .map_err(|e| format!("{}: {e}", guide_dir.display()))?
        .map(|d| d.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    mds.sort();
    let mut ex = Extracted { files: Vec::new(), fragments: 0 };
    let mut problems = Vec::new();
    for md in mds {
        let name = md.file_name().unwrap().to_string_lossy().into_owned();
        let stem = name.trim_end_matches(".md");
        let text = std::fs::read_to_string(&md).unwrap();
        let bs = blocks(&text);
        let mut i = 0;
        // `module=NAME` blocks waiting for their program: name, body, at.
        let mut modules: Vec<(String, String, String)> = Vec::new();
        // `c file=NAME.c` blocks waiting for their program: the same.
        let mut c_files: Vec<(String, String, String)> = Vec::new();
        // `text file=NAME` blocks waiting for their program: the same.
        let mut data_files: Vec<(String, String, String)> = Vec::new();
        while i < bs.len() {
            let b = &bs[i];
            i += 1;
            let w = words(&b.info);
            let at = format!("{name}:{}", b.line);
            if is_result(b) {
                problems.push(format!("{at}: a `{}` block must follow a `kl` block", b.info));
                continue;
            }
            if w.first().is_some_and(|x| x == "c") {
                if let Some(f) = w.iter().find_map(|x| x.strip_prefix("file=")) {
                    if w.len() != 2 || !f.ends_with(".c") || f.contains('/') {
                        problems.push(format!("{at}: a C file is ```` ```c file=NAME.c ```` and nothing more"));
                    } else {
                        c_files.push((f.to_string(), b.body.join("\n") + "\n", at.clone()));
                    }
                }
                continue;
            }
            // A data file of the next program (milestone S).
            if w.first().is_some_and(|x| x == "text")
                && let Some(f) = w.iter().find_map(|x| x.strip_prefix("file="))
            {
                if w.len() != 2 || f.contains('/') || f.ends_with(".kl") || f.ends_with(".c") {
                    problems.push(format!("{at}: a data file is ```` ```text file=NAME ```` and nothing more"));
                } else {
                    data_files.push((f.to_string(), b.body.join("\n") + "\n", at.clone()));
                }
                continue;
            }
            if w.first().is_none_or(|x| x != "kl") {
                continue;
            }
            // The results that follow.
            let mut results: Vec<&Block> = Vec::new();
            while i < bs.len() && is_result(&bs[i]) {
                results.push(&bs[i]);
                i += 1;
            }
            if let Some(m) = w.iter().find_map(|x| x.strip_prefix("module=")) {
                if w.len() != 2 || !results.is_empty() {
                    problems.push(format!("{at}: a `kl module=NAME` block takes no other words and no results"));
                } else {
                    modules.push((m.to_string(), b.body.join("\n") + "\n", at.clone()));
                }
                continue;
            }
            match program(b, &results, &w[1..]) {
                Ok(Some(mut src)) if !modules.is_empty() || !c_files.is_empty() || !data_files.is_empty() => {
                    let dir = out_dir.join(format!("guide-{stem}-L{}", b.line));
                    std::fs::create_dir_all(&dir).unwrap();
                    for (name, body, _) in modules.drain(..) {
                        // (`module=geo/shapes`: a module in a folder.)
                        let f = dir.join(format!("{name}.kl"));
                        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                        std::fs::write(f, body).unwrap();
                    }
                    for (name, body, _) in c_files.drain(..) {
                        std::fs::write(dir.join(&name), body).unwrap();
                        // The C program of a library (`c-main=`) isn't
                        // one of its C files.
                        if !src.contains(&format!("// c-main: {name}\n")) {
                            src.push_str(&format!("// c: {name}\n"));
                        }
                    }
                    for (name, body, _) in data_files.drain(..) {
                        std::fs::write(dir.join(&name), body).unwrap();
                    }
                    let f = dir.join("main.kl");
                    std::fs::write(&f, src).unwrap();
                    ex.files.push(f);
                }
                Ok(Some(src)) => {
                    let f = out_dir.join(format!("guide-{stem}-L{}.kl", b.line));
                    std::fs::write(&f, src).unwrap();
                    ex.files.push(f);
                }
                Ok(None) => ex.fragments += 1,
                Err(e) => problems.push(format!("{at}: {e}")),
            }
        }
        for (name, _, at) in modules {
            problems.push(format!("{at}: module `{name}` has no program after it"));
        }
        for (name, _, at) in c_files {
            problems.push(format!("{at}: the C file `{name}` has no program after it"));
        }
        for (name, _, at) in data_files {
            problems.push(format!("{at}: the file `{name}` has no program after it"));
        }
    }
    if problems.is_empty() { Ok(ex) } else { Err(problems.join("\n")) }
}

/// The test program for one block, or None for a fragment.
fn program(b: &Block, results: &[&Block], attrs: &[String]) -> Result<Option<String>, String> {
    let mut fail = false;
    let mut fragment = false;
    let mut targets = "x86 linux".to_string();
    let mut tail: Vec<String> = Vec::new();
    for a in attrs {
        match a.split_once('=') {
            None => match a.as_str() {
                "fail" => fail = true,
                "fragment" => fragment = true,
                "hw" => {}
                _ => return Err(format!("unknown word `{a}` in the info string")),
            },
            Some((k, v)) => match k {
                "targets" => {
                    let t: Vec<&str> = v.split(',').collect();
                    if let Some(bad) = t.iter().find(|x| !["x86", "linux", "baremetal"].contains(x)) {
                        return Err(format!("unknown target `{bad}`"));
                    }
                    targets = t.join(" ");
                }
                "mock" => tail.push(format!("// mock: {v}")),
                "switches" => tail.push(format!("// switches: {v}")),
                "flags" => tail.push(format!("// flags: {v}")),
                "exit" => tail.push(format!("// exit: {v}")),
                "max-instructions" => tail.push(format!("// max-instructions: {v}")),
                "uart-in" => tail.push(format!("// uart-in: {v}")),
                "args" => tail.push(format!("// args: {v}")),
                "env" => tail.push(format!("// env: {v}")),
                "c-main" => tail.push(format!("// c-main: {v}")),
                "test" => {
                    if !v.ends_with(".kl") || v.contains('/') {
                        return Err("`test=` names the file of tests, `test=NAME.kl`".into());
                    }
                    tail.push(format!("// klc-test: {v}"));
                }
                _ => return Err(format!("unknown key `{k}` in the info string")),
            },
        }
    }
    if fragment {
        if !results.is_empty() || fail {
            return Err("a fragment isn't tested, so it takes no results".into());
        }
        return Ok(None);
    }
    for r in results {
        let label = &words(&r.info)[1];
        let prefix = match label.as_str() {
            "output" => "out",
            "error" => "error",
            "stderr" => "stderr",
            "warning" => "warning",
            "uart" => "uart",
            "io" => "io",
            "input" => "stdin",
            _ => "mmio",
        };
        for l in &r.body {
            tail.push(format!("// {prefix}: {l}"));
        }
    }
    if fail && !results.iter().any(|r| words(&r.info)[1] == "error") {
        return Err("a `fail` program needs a `text error` block".into());
    }
    if !fail && results.iter().any(|r| words(&r.info)[1] == "error") {
        return Err("a `text error` block belongs to a `fail` program".into());
    }
    let mut src = b.body.join("\n");
    src.push('\n');
    src.push_str(&format!("// targets: {targets}\n"));
    for l in tail {
        src.push_str(&l);
        src.push('\n');
    }
    Ok(Some(src))
}
