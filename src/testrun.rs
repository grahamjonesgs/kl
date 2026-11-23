//! `klc test FILE.kl` (milestone P): build the test program and run each
//! `test fn` in a process of its own (Linux) or an emulator run of its own
//! (bare metal, klausscc --emulate), with a time limit.
//!
//! Output, one line per test in declaration order, then a summary:
//!
//! ```text
//! ok    parse_negative
//! FAIL  parse_big (t.kl:12:5: assertion failed: left == right)
//!         left: Some(3)
//!        right: None
//! 1 passed, 1 failed
//! ```
//!
//! A failure's parentheses hold where and why: a panic's own location and
//! the first line of its message (the other lines follow, indented, then
//! what the test printed), else the test's declaration and what happened
//! (an exit status, a signal, the time limit). The exit status is 0 only if
//! every test that ran passed.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use crate::driver::{BuildOptions, TestInfo};
use crate::target::Target;

/// The default time limit of one test, in seconds.
pub const DEFAULT_TIMEOUT: f64 = 10.0;

pub struct TestOptions {
    pub build: BuildOptions,
    /// Run only the tests whose name contains this.
    pub filter: Option<String>,
    /// The filter is the whole name (`--exact`).
    pub exact: bool,
    /// Seconds a test may run.
    pub timeout: f64,
    /// Arguments for each test's process (Linux).
    pub args: Vec<String>,
}

/// How one test ended.
enum Outcome {
    Pass,
    /// Where (FILE:LINE:COL), the message's lines, and what the test
    /// printed (besides the panic).
    Fail { loc: String, msg: Vec<String>, output: String },
}

/// The klausscc emulator: `KLC_KLAUSSCC`, else the checkout next to this
/// repository's, else `klausscc` on PATH.
fn klausscc() -> PathBuf {
    if let Some(p) = std::env::var_os("KLC_KLAUSSCC") {
        return PathBuf::from(p);
    }
    let sibling = Path::new(env!("CARGO_MANIFEST_DIR")).join("../klausscc/target/release/klausscc");
    if crate::target::host() == Target::X86_64Linux && sibling.exists() {
        return sibling;
    }
    PathBuf::from("klausscc")
}

pub fn main(mut opts: TestOptions) -> ExitCode {
    let dir = match crate::driver::TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("klc: can't create a temporary directory: {e}");
            return ExitCode::from(1);
        }
    };
    let bare = opts.build.target == Target::KlausscpuNone;
    let exe = dir.0.join(if bare { "tests.elf" } else { "tests" });
    opts.build.output = exe.clone();
    opts.build.test = true;
    let tests = match crate::driver::build_program(&opts.build) {
        Ok(t) => t,
        Err(msg) => {
            eprint!("{msg}");
            if !msg.ends_with('\n') {
                eprintln!();
            }
            return ExitCode::from(1);
        }
    };
    let wanted = |t: &TestInfo| opts.filter.as_ref().is_none_or(|f| if opts.exact { t.name == *f } else { t.name.contains(f.as_str()) });
    let chosen: Vec<(usize, &TestInfo)> = tests.iter().filter(|t| wanted(t)).map(|t| (t.index, t)).collect();
    let out = std::io::stdout();
    if tests.is_empty() {
        println!("no tests: {} has no `test fn`", opts.build.input.display());
    } else if chosen.is_empty() {
        let how = if opts.exact { "is" } else { "contains" };
        println!("no test's name {how} `{}` (of {})", opts.filter.as_deref().unwrap_or(""), tests.len());
    }
    let (mut passed, mut failed) = (0, 0);
    for (k, t) in chosen {
        let r = if bare { run_emulated(&exe, k, t, &dir.0, opts.timeout) } else { run_native(&exe, k, t, &opts.args, opts.timeout) };
        let mut o = out.lock();
        match r {
            Outcome::Pass => {
                passed += 1;
                let _ = writeln!(o, "ok    {}", t.name);
            }
            Outcome::Fail { loc, msg, output } => {
                failed += 1;
                let first = msg.first().map_or("", String::as_str);
                let _ = writeln!(o, "FAIL  {} ({loc}: {first})", t.name);
                for l in msg.iter().skip(1) {
                    let _ = writeln!(o, "      {l}");
                }
                if !output.trim().is_empty() {
                    let _ = writeln!(o, "      --- output");
                    for l in output.lines() {
                        let _ = writeln!(o, "      {l}");
                    }
                }
            }
        }
        let _ = o.flush();
    }
    println!("{passed} passed, {failed} failed");
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

/// What the process printed until it ended or the time ran out, its
/// status (None after the time limit: then it was killed).
fn run_limited(cmd: &mut Command, input: Option<&Path>, limit: f64) -> Result<(Vec<u8>, Vec<u8>, Option<std::process::ExitStatus>), String> {
    match input {
        Some(p) => cmd.stdin(std::fs::File::open(p).map_err(|e| e.to_string())?),
        None => cmd.stdin(Stdio::null()),
    };
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("can't run {}: {e}", cmd.get_program().to_string_lossy()))?;
    // Each pipe read to its end on a thread of its own, sent back whole.
    let reader = |mut r: Box<dyn Read + Send>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = r.read_to_end(&mut b);
            let _ = tx.send(b);
        });
        rx
    };
    let ro = reader(Box::new(child.stdout.take().unwrap()));
    let re = reader(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let limit = Duration::from_secs_f64(limit.max(0.001));
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(e.to_string()),
        }
    };
    // A process the test started that kept the pipes open would keep the
    // readers going: what they have after a moment is the output.
    let o = ro.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    let e = re.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    Ok((o, e, status))
}

/// Seconds as the summary shows them: `10 s`, `0.5 s`.
fn secs(t: f64) -> String {
    if t.fract() == 0.0 { format!("{t:.0} s") } else { format!("{t} s") }
}

/// A panic's report in `text` (`panic at FILE:LINE:COL: MESSAGE`, the
/// message running to the end): its location, its message's lines, and
/// the text before it.
fn find_panic(text: &str) -> Option<(String, Vec<String>, String)> {
    let at = text.match_indices("panic at ").map(|(i, _)| i).filter(|&i| i == 0 || text.as_bytes()[i - 1] == b'\n').last()?;
    let rest = &text[at + "panic at ".len()..];
    // FILE:LINE:COL: (the file name may hold colons; the numbers can't).
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i] != b'\n' {
        if b[i] == b':' {
            let digits = |from: usize| {
                let mut j = from;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                (j > from).then_some(j)
            };
            if let Some(j) = digits(i + 1)
                && b.get(j) == Some(&b':')
                && let Some(k) = digits(j + 1)
                && rest[k..].starts_with(": ")
            {
                let loc = rest[..k].to_string();
                // The leak report a checked build adds after the panic is
                // output, not the message.
                let (report, msg): (Vec<&str>, Vec<&str>) = rest[k + 2..].trim_end_matches('\n').lines().partition(|l| l.starts_with("leak check:"));
                let mut before = text[..at].to_string();
                for l in report {
                    before.push_str(l);
                    before.push('\n');
                }
                return Some((loc, msg.into_iter().map(str::to_string).collect(), before));
            }
        }
        i += 1;
    }
    None
}

/// A test in a process of its own: the test program with KLC_TEST set.
fn run_native(exe: &Path, k: usize, t: &TestInfo, args: &[String], timeout: f64) -> Outcome {
    let mut cmd = Command::new(exe);
    cmd.args(args).env("KLC_TEST", k.to_string());
    let fail = |msg: String, output: String| Outcome::Fail { loc: t.loc.clone(), msg: vec![msg], output };
    let (o, e, status) = match run_limited(&mut cmd, None, timeout) {
        Ok(r) => r,
        Err(m) => return fail(m, String::new()),
    };
    let (o, e) = (String::from_utf8_lossy(&o).into_owned(), String::from_utf8_lossy(&e).into_owned());
    let Some(status) = status else {
        return fail(format!("timed out after {}", secs(timeout)), o + &e);
    };
    if status.success() {
        return Outcome::Pass;
    }
    if let Some((loc, msg, before)) = find_panic(&e) {
        return Outcome::Fail { loc, msg, output: o + &before };
    }
    let why = match status.code() {
        Some(c) => format!("exit status {c}"),
        None => {
            use std::os::unix::process::ExitStatusExt;
            format!("killed by signal {}", status.signal().unwrap_or(0))
        }
    };
    fail(why, o + &e)
}

/// A test in an emulator run of its own: klausscc types its index on the
/// UART.
fn run_emulated(elf: &Path, k: usize, t: &TestInfo, dir: &Path, timeout: f64) -> Outcome {
    let fail = |msg: String, output: String| Outcome::Fail { loc: t.loc.clone(), msg: vec![msg], output };
    let typed = dir.join(format!("test{k}.uart-in"));
    if let Err(e) = std::fs::write(&typed, format!("{k}\r")) {
        return fail(format!("klc: can't write {}: {e}", typed.display()), String::new());
    }
    let mut cmd = Command::new(klausscc());
    // The wall-clock limit ends a test, not the instruction count.
    cmd.arg("-i").arg(elf).arg("--emulate").arg("--uart-in").arg(&typed).args(["--max-instructions", "100000000000000"]);
    let (o, e, status) = match run_limited(&mut cmd, None, timeout) {
        Ok(r) => r,
        Err(m) => return fail(format!("{m} (bare metal runs on the klausscc emulator: set KLC_KLAUSSCC or put it on PATH)"), String::new()),
    };
    let (o, e) = (String::from_utf8_lossy(&o).into_owned(), String::from_utf8_lossy(&e).into_owned());
    let uart = o
        .split_once("--- Captured UART output ---\n")
        .map(|(_, rest)| rest.rsplit_once("--- end UART ---").map_or(rest, |(u, _)| u))
        .unwrap_or("")
        .replace("\r\n", "\n");
    if status.is_none() {
        return fail(format!("timed out after {}", secs(timeout)), uart);
    }
    if let Some((loc, msg, before)) = find_panic(&uart) {
        return Outcome::Fail { loc, msg, output: before };
    }
    if o.contains("stop = Halt") {
        return Outcome::Pass;
    }
    let stop = o.lines().find_map(|l| l.split_once("stop = ").map(|(_, s)| s.trim_end_matches(" ---").to_string()));
    match stop {
        Some(s) => fail(format!("the emulator stopped: {s}"), uart),
        None => fail("the emulator failed".into(), format!("{uart}{o}{e}")),
    }
}
