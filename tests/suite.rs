//! The Kl test suite (`cargo test`).
//!
//! - `tests/run/*.kl` are built for x86_64-linux at -O0 and -O2 and run.
//!   Expectations are comment lines, by convention at the end of the file:
//!
//!   ```text
//!   // out: TEXT     one line of expected stdout (`// out:` alone is an
//!                    empty line); stdout must match exactly
//!   // exit: N       expected exit status (default 0)
//!   // stderr: TEXT  a substring that stderr must contain
//!   // flags: ARGS   extra klc options (e.g. --leak-check)
//!   ```
//! - `tests/fail/*.kl` must fail to compile; each `// error: TEXT` line is a
//!   substring the diagnostics must contain.
//! - When the KlaussCPU clang is available, every run test is also built
//!   (not run) for klausscpu-linux. tests/board.sh runs them on the board.
//!
//! `cargo test -- NAME` runs only the tests whose file name contains NAME.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;

const KLC: &str = env!("CARGO_BIN_EXE_klc");

struct Expect {
    stdout: String,
    exit: i32,
    stderr: Vec<String>,
    errors: Vec<String>,
    flags: Vec<String>,
}

fn parse_expect(src: &str) -> Expect {
    let mut e = Expect { stdout: String::new(), exit: 0, stderr: Vec::new(), errors: Vec::new(), flags: Vec::new() };
    for line in src.lines() {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix("// out:") {
            e.stdout.push_str(rest.strip_prefix(' ').unwrap_or(rest));
            e.stdout.push('\n');
        } else if let Some(rest) = line.strip_prefix("// exit:") {
            e.exit = rest.trim().parse().expect("bad `// exit:` line");
        } else if let Some(rest) = line.strip_prefix("// stderr:") {
            e.stderr.push(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("// flags:") {
            e.flags.extend(rest.split_whitespace().map(String::from));
        } else if let Some(rest) = line.strip_prefix("// error:") {
            e.errors.push(rest.trim().to_string());
        }
    }
    e
}

fn kl_files(dir: &Path, filter: &Option<String>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|d| d.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "kl"))
        .filter(|p| filter.as_ref().is_none_or(|f| p.file_name().unwrap().to_string_lossy().contains(f.as_str())))
        .collect();
    v.sort();
    v
}

fn klc(args: &[&str]) -> Output {
    Command::new(KLC).args(args).output().expect("can't run klc")
}

fn show(o: &[u8]) -> String {
    String::from_utf8_lossy(o).into_owned()
}

/// Build and run one program at one optimisation level.
fn run_test(path: &Path, out_dir: &Path, opt: &str) -> Result<(), String> {
    let src = std::fs::read_to_string(path).unwrap();
    let exp = parse_expect(&src);
    let stem = path.file_stem().unwrap().to_string_lossy();
    let exe = out_dir.join(format!("{stem}{opt}"));
    let mut args = vec!["build", path.to_str().unwrap(), "--target", "x86_64-linux", opt, "-o", exe.to_str().unwrap()];
    args.extend(exp.flags.iter().map(String::as_str));
    let b = klc(&args);
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let r = Command::new(&exe).output().map_err(|e| format!("can't run: {e}"))?;
    let mut problems = Vec::new();
    let out = show(&r.stdout);
    if out != exp.stdout {
        problems.push(format!("stdout differs\n--- expected\n{}--- got\n{}---", exp.stdout, out));
    }
    if r.status.code() != Some(exp.exit) {
        problems.push(format!("exit status {:?}, expected {}", r.status.code(), exp.exit));
    }
    let err = show(&r.stderr);
    for s in &exp.stderr {
        if !err.contains(s.as_str()) {
            problems.push(format!("stderr lacks `{s}`; stderr was:\n{err}"));
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// A program that must be rejected with the expected messages.
fn fail_test(path: &Path, out_dir: &Path) -> Result<(), String> {
    let src = std::fs::read_to_string(path).unwrap();
    let exp = parse_expect(&src);
    if exp.errors.is_empty() {
        return Err("no `// error:` line in the test".into());
    }
    let ll = out_dir.join(format!("{}.ll", path.file_stem().unwrap().to_string_lossy()));
    let b = klc(&["build", path.to_str().unwrap(), "--target", "x86_64-linux", "--emit-ll", "-o", ll.to_str().unwrap()]);
    if b.status.code() != Some(1) {
        return Err(format!("expected a compile error (status 1), got {:?}", b.status.code()));
    }
    let err = show(&b.stderr);
    let missing: Vec<_> = exp.errors.iter().filter(|s| !err.contains(s.as_str())).collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("diagnostics lack {missing:?}; they were:\n{err}"))
    }
}

/// Build (don't run) a program for the board.
fn board_build(path: &Path, out_dir: &Path) -> Result<(), String> {
    let exe = out_dir.join(format!("{}.klausscpu", path.file_stem().unwrap().to_string_lossy()));
    let exp = parse_expect(&std::fs::read_to_string(path).unwrap());
    let mut args = vec!["build", path.to_str().unwrap(), "--target", "klausscpu-linux", "-o", exe.to_str().unwrap()];
    args.extend(exp.flags.iter().map(String::as_str));
    let b = klc(&args);
    if b.status.success() { Ok(()) } else { Err(format!("klausscpu build failed:\n{}", show(&b.stderr))) }
}

fn klausscpu_clang_available() -> bool {
    let p = std::env::var_os("KLC_KLAUSSCPU_CLANG").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../klausscpu-runtime/linux/rustc/klausscpu-clang"),
        PathBuf::from,
    );
    p.exists()
}

type Job = (String, Box<dyn Fn() -> Result<(), String> + Send + Sync>);

fn main() {
    // Ignore libtest-style flags; a bare word filters by file name.
    let filter = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let out_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests");
    std::fs::create_dir_all(&out_dir).unwrap();

    let board = klausscpu_clang_available() && std::env::var_os("KL_SKIP_KLAUSSCPU").is_none();
    let mut jobs: Vec<Job> = Vec::new();
    for p in kl_files(&root.join("run"), &filter) {
        let name = format!("run/{}", p.file_name().unwrap().to_string_lossy());
        for opt in ["-O0", "-O2"] {
            let (p, d) = (p.clone(), out_dir.clone());
            jobs.push((format!("{name} {opt}"), Box::new(move || run_test(&p, &d, opt))));
        }
        if board {
            let (p, d) = (p.clone(), out_dir.clone());
            jobs.push((format!("{name} klausscpu build"), Box::new(move || board_build(&p, &d))));
        }
    }
    for p in kl_files(&root.join("fail"), &filter) {
        let name = format!("fail/{}", p.file_name().unwrap().to_string_lossy());
        let d = out_dir.clone();
        jobs.push((name, Box::new(move || fail_test(&p, &d))));
    }

    // Run the jobs on a few threads.
    let next = Mutex::new(0usize);
    let results = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = {
                        let mut n = next.lock().unwrap();
                        let i = *n;
                        *n += 1;
                        i
                    };
                    let Some((name, job)) = jobs.get(i) else { break };
                    let r = job();
                    results.lock().unwrap().push((name.clone(), r));
                }
            });
        }
    });

    let mut results = results.into_inner().unwrap();
    results.sort_by(|a, b| a.0.cmp(&b.0));
    let mut failed = 0;
    for (name, r) in &results {
        match r {
            Ok(()) => println!("ok    {name}"),
            Err(msg) => {
                failed += 1;
                println!("FAIL  {name}\n{}", msg.lines().map(|l| format!("      {l}\n")).collect::<String>());
            }
        }
    }
    if !board {
        println!("note: klausscpu builds skipped (no KlaussCPU clang, or KL_SKIP_KLAUSSCPU set)");
    }
    println!("\n{} passed, {} failed", results.len() - failed, failed);
    if failed > 0 {
        std::process::exit(1);
    }
}
