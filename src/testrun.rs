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

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};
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
    /// Arguments for each test's process (Linux), as given.
    pub args: Vec<std::ffi::OsString>,
}

/// The line the test program writes when a test returned (runtime/klrt.c
/// `kl_test_passed`): only a test that reaches its end passes (milestone
/// P's review, M2).
const PASSED: &str = "\u{1}klc test: passed\n";

/// How the runtime's panic starts in the test program (`panic_head` in test
/// mode): not text the test printed (the review's n2).
const PANIC: &str = "\u{1}panic at ";

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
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
    // (`klc test ... | head`: the report ends quietly when the reader goes,
    // exit status 1, as when the disk is full: `crate::out`, KF12. SIGPIPE's
    // default ended klc before, leaving its temporary directory.)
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
    let leaks = opts.build.leak_check || opts.build.checked;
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
    // (Each line written as it is made; a failed write ends the report.)
    let stopped = || ExitCode::from(1);
    if tests.is_empty() {
        if !crate::out(&format!("no tests: {} has no `test fn`\n", opts.build.input.display())) {
            return stopped();
        }
    } else if chosen.is_empty() {
        // Asked for tests that aren't there: a typo shouldn't pass.
        let how = if opts.exact { "is" } else { "contains" };
        let _ = crate::out(&format!("no test matches: no test's name {how} `{}` (of {})\n", opts.filter.as_deref().unwrap_or(""), tests.len())) && crate::out("0 passed, 0 failed\n");
        return ExitCode::from(1);
    }
    let (mut passed, mut failed) = (0, 0);
    for (k, t) in chosen {
        let r = if bare { run_emulated(&exe, k, t, &dir.0, opts.timeout, leaks) } else { run_native(&exe, k, t, &opts.args, opts.timeout, leaks) };
        let mut lines = Vec::new();
        match r {
            Outcome::Pass => {
                passed += 1;
                lines.push(format!("ok    {}", t.name));
            }
            Outcome::Fail { loc, msg, output } => {
                failed += 1;
                let first = msg.first().map_or("", String::as_str);
                lines.push(format!("FAIL  {} ({loc}: {first})", t.name));
                for l in msg.iter().skip(1) {
                    lines.push(format!("      {l}"));
                }
                if !output.trim().is_empty() {
                    lines.push("      --- output".to_string());
                    for l in output.lines() {
                        lines.push(format!("      {l}"));
                    }
                }
            }
        }
        for l in lines {
            if !crate::out(&format!("{l}\n")) {
                return stopped();
            }
        }
    }
    if !crate::out(&format!("{passed} passed, {failed} failed\n")) {
        return stopped();
    }
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

/// A pipe read on a thread of its own, chunk by chunk into a buffer, so
/// that what came before a kill is kept.
fn drain(mut r: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, std::thread::JoinHandle<()>) {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let b = buf.clone();
    let h = std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            match r.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => b.lock().unwrap().extend_from_slice(&chunk[..n]),
            }
        }
    });
    (buf, h)
}

/// Run a test's process in a process group of its own, killed with
/// everything the test started (a background child) when the test ends or
/// its time runs out (milestone P's review, m5). What it printed until
/// then, and its status (None after the time limit).
pub(crate) fn run_limited(cmd: &mut Command, limit: f64) -> Result<(Vec<u8>, Vec<u8>, Option<std::process::ExitStatus>), String> {
    // (Before the process starts: a limit past a `Duration`'s panicked after
    // it had, leaving it running, KF11. The command line refuses one.)
    let limit = Duration::try_from_secs_f64(limit.max(0.001)).unwrap_or(Duration::MAX);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    let mut child = cmd.spawn().map_err(|e| format!("can't run {}: {e}", cmd.get_program().to_string_lossy()))?;
    let pid = child.id() as i32;
    let (ob, oh) = drain(child.stdout.take().unwrap());
    let (eb, eh) = drain(child.stderr.take().unwrap());
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() >= limit => break None,
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => {
                unsafe { kill(-pid, 9) };
                return Err(e.to_string());
            }
        }
    };
    // The group: the test (after a timeout) and what it left running, which
    // would otherwise hold the pipes open and outlive klc.
    unsafe { kill(-pid, 9) };
    let _ = child.wait();
    let until = Instant::now() + Duration::from_millis(500);
    while !(oh.is_finished() && eh.is_finished()) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    let o = ob.lock().unwrap().clone();
    let e = eb.lock().unwrap().clone();
    Ok((o, e, status))
}

/// Seconds as the summary shows them: `10 s`, `0.5 s`.
fn secs(t: f64) -> String {
    if t.fract() == 0.0 { format!("{t:.0} s") } else { format!("{t} s") }
}

/// The runtime's panic in `text` (`\x01panic at FILE:LINE:COL: MESSAGE`,
/// the message running to the end): its location, its message's lines,
/// and the text before it.
fn find_panic(text: &str) -> Option<(String, Vec<String>, String)> {
    let at = text.rfind(PANIC)?;
    let rest = &text[at + PANIC.len()..];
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

/// The leak report's line that says something leaked (`--leak-check`,
/// `--checked`: the review's M3), if one does.
fn leaked(text: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("leak check: "))
        .find(|r| !r.starts_with("0 allocations outstanding"))
        .map(|r| format!("leak check: {r}"))
}

/// How a test that didn't panic ended: passed (its end reached, nothing
/// leaked when that is checked), or why not.
fn judge(t: &TestInfo, passed: bool, why_not: String, text: &str, leaks: bool, output: String) -> Outcome {
    let fail = |msg: String| Outcome::Fail { loc: t.loc.clone(), msg: vec![msg], output: output.clone() };
    if !passed {
        return fail(why_not);
    }
    match leaked(text).filter(|_| leaks) {
        Some(l) => fail(l),
        None => Outcome::Pass,
    }
}

/// The marker lines out of what is shown.
fn shown(s: &str) -> String {
    s.replace(PASSED, "").replace('\u{1}', "")
}

/// A test in a process of its own: the test program with KLC_TEST set.
fn run_native(exe: &Path, k: usize, t: &TestInfo, args: &[std::ffi::OsString], timeout: f64, leaks: bool) -> Outcome {
    let mut cmd = Command::new(exe);
    cmd.args(args).env("KLC_TEST", k.to_string());
    let fail = |msg: String, output: String| Outcome::Fail { loc: t.loc.clone(), msg: vec![msg], output };
    let (o, e, status) = match run_limited(&mut cmd, timeout) {
        Ok(r) => r,
        Err(m) => return fail(m, String::new()),
    };
    let (o, e) = (String::from_utf8_lossy(&o).into_owned(), String::from_utf8_lossy(&e).into_owned());
    let Some(status) = status else {
        return fail(format!("timed out after {}", secs(timeout)), shown(&(o + &e)));
    };
    if let Some((loc, msg, before)) = find_panic(&e) {
        return Outcome::Fail { loc, msg, output: shown(&(o + &before)) };
    }
    let passed = e.contains(PASSED) && status.success();
    let why_not = match status.code() {
        Some(c) if e.contains(PASSED) => format!("exit status {c}"),
        Some(c) => format!("the test exited before finishing (status {c})"),
        None => {
            use std::os::unix::process::ExitStatusExt;
            format!("killed by signal {}", status.signal().unwrap_or(0))
        }
    };
    let output = shown(&(o + &e));
    judge(t, passed, why_not, &e, leaks, output)
}

/// A test in an emulator run of its own: klausscc types its index on the
/// UART.
fn run_emulated(elf: &Path, k: usize, t: &TestInfo, dir: &Path, timeout: f64, leaks: bool) -> Outcome {
    let fail = |msg: String, output: String| Outcome::Fail { loc: t.loc.clone(), msg: vec![msg], output };
    let typed = dir.join(format!("test{k}.uart-in"));
    if let Err(e) = std::fs::write(&typed, format!("{k}\r")) {
        return fail(format!("klc: can't write {}: {e}", typed.display()), String::new());
    }
    let mut cmd = Command::new(klausscc());
    // The wall-clock limit ends a test, not the instruction count.
    cmd.arg("-i").arg(elf).arg("--emulate").arg("--uart-in").arg(&typed).args(["--max-instructions", "100000000000000"]);
    let (o, e, status) = match run_limited(&mut cmd, timeout) {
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
        return fail(format!("timed out after {}", secs(timeout)), shown(&uart));
    }
    if let Some((loc, msg, before)) = find_panic(&uart) {
        return Outcome::Fail { loc, msg, output: shown(&before) };
    }
    let halted = o.contains("stop = Halt");
    let stop = o.lines().find_map(|l| l.split_once("stop = ").map(|(_, s)| s.trim_end_matches(" ---").to_string()));
    let Some(stop) = stop else {
        return fail("the emulator failed".into(), format!("{uart}{o}{e}"));
    };
    let why_not = if halted { "the test exited before finishing (the program halted)".to_string() } else { format!("the emulator stopped: {stop}") };
    judge(t, halted && uart.contains(PASSED), why_not, &uart, leaks, shown(&uart))
}
