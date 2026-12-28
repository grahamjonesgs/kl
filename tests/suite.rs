//! The Kl test suite (`cargo test --release --manifest-path tests/Cargo.toml`, with `$KLC` the
//! klc under test, default build/klc).
//!
//! - `tests/run/*.kl`, `tests/hw/*.kl` (hardware) and `examples/*.kl` (the
//!   demos) are programs, run on the targets their `// targets:` line
//!   names (default `x86 linux baremetal`):
//!   - `x86`: built for the machine the suite runs on (`host_target`:
//!     x86_64-linux, or arm64-macos on a Mac) at -O0 and -O2 and run, with
//!     the mock MMIO backend (runtime/klrt.c);
//!   - `linux`: built (not run) for klausscpu-linux when the KlaussCPU
//!     clang is available; tests/board.sh runs them on the board;
//!   - `baremetal`: built for klausscpu-none at -O0 and -O2 and run on the
//!     klausscc emulator when it and the bare-metal toolchain are there.
//!
//!   Expectations are comment lines, by convention at the end of the file:
//!
//!   ```text
//!   // out: TEXT     one line of expected stdout (`// out:` alone is an
//!                    empty line); stdout must match exactly. On bare metal
//!                    it is the UART output (with CR LF as LF)
//!   // exit: N       expected exit status (default 0; 128 + N for a
//!                    program killed by signal N; not checked on bare
//!                    metal, where the emulator doesn't report it)
//!   // stderr: TEXT  a substring that stderr must contain (on bare metal:
//!                    the UART output, which must then start with the
//!                    expected stdout)
//!   // klc-env: K=V  an environment variable of klc's own when it builds the
//!                    test (a hidden switch: KLC_OPEN_FIELDS=1)
//!   // flags: ARGS   extra klc options (e.g. --leak-check)
//!   // c: FILE.c     a C file (next to the program) compiled and linked
//!                    with it (`klc build prog.kl FILE.c`); C interop, F
//!   // c-main: FILE.c  the program is a library for C (milestone Q2):
//!                    built with `klc build --lib` (its `// c:` files go in
//!                    the archive), then FILE.c, a C program with `main`
//!                    that includes the library's header (`kl.h`), is linked with
//!                    it by the target's clang (with -lm), and that runs
//!                    (x86) or is built (klausscpu-linux); the IR recorded
//!                    in tests/ir.sums is the library's
//!   // warning: TEXT a substring of klc's warnings when building
//!   // mmio: LINE    one line of the x86 mock's access log; with any, the
//!                    log must match exactly
//!   // mock: A=V     the mock's initial register values; also A@N=V (the
//!                    register reads V after N reads of it, each sample of
//!                    a `wait change` one) and wait=enotty / wait=eperm
//!                    (KLMMIO_WAIT fails so, and the runtime polls)
//!   // switches: V   the switches: the mock's SWITCHES and klausscc's
//!                    --switches
//!   // io: LINE      one line of klausscc's --board-io-log (after crt0's
//!                    start-up LEDS lines); with any, the log must match
//!   // uart: LINE    bare metal's expected UART output, when it isn't
//!                    the `// out:` text (`\xNN`, `\b`, `\r`, `\n` and `\\` are
//!                    escapes, for a terminal's control bytes); without
//!                    `// out:` lines, x86's stdout too (the mock's TX_DATA
//!                    writes there, milestone H)
//!   // uart-in: TEXT bytes typed into the UART (the same escapes; a line's
//!                    end isn't typed: write `\r` for Enter): klausscc's
//!                    --uart-in on bare metal, and on x86 the mock's RX
//!                    FIFO (`uart=` in KL_MMIO_MOCK: RX_DATA pops them,
//!                    STATUS says whether any is left)
//!   // max-instructions: N  klausscc's limit (default 50000000)
//!   // board: manual  tests/board.sh builds it but doesn't run it (it
//!                    needs someone at the board)
//!   // args: A "B C" the program's arguments (x86 and the board's Linux),
//!                    words split at spaces, "double quotes" keep spaces;
//!                    `{scratch}` is an empty directory of the run's own,
//!                    for a program that writes files (milestone S), and
//!                    `{dir}` the program's directory (x86 only: the
//!                    guide's data files)
//!   // env: K=V      an environment variable for the program (`{scratch}`
//!                    as in `// args:`)
//!   // stdin: TEXT   a line of standard input (TEXT and "\n"; the escapes
//!                    of `// uart-in:`); without any, and without
//!                    NAME.stdin, standard input is empty (/dev/null)
//!   // stdin-raw: TEXT  bytes of standard input, without a "\n" after
//!                    them (a last line without its end)
//!   // stdin-repeat: N TEXT  N lines of TEXT (big inputs)
//!   NAME.stdin       a file next to the program: its standard input,
//!                    exactly (instead of the lines above)
//!   // klc-test: NAME.kl  the file is tests, not a program: it is copied
//!                    as NAME.kl (a directory's main.kl, with its modules)
//!                    and run with `klc test NAME.kl` there (x86 only);
//!                    `// out:` is what klc test prints, `// exit:` its
//!                    status, `// flags:` more options (milestone P)
//!   // merged: LINE  one line of what the program writes with stdout and
//!                    stderr both going to one file (it is run again so,
//!                    with a new scratch directory, the same input and
//!                    the same expected exit status): with any, it must
//!                    match exactly (the leak report left out)
//!   ```
//!   Every program also runs as a checked build (`klc --checked`): on x86
//!   at -O0 and -O2 and bare metal at -O2, built for klausscpu-linux, with
//!   the same expectations (only the leak report it implies may be added).
//! - `tests/checked/paths.kl` tries every checked access path on freed
//!   memory, one case per value of the switches (`// case N:` lines).
//! - `tests/ir.sums`: the IR without `--checked` of tests/run, tests/hw and
//!   examples must hash as recorded (`KL_BLESS_IR=1` rewrites it).
//! - `klc test` (milestone P) on the samples in tests/klctest gives the
//!   output and status `klc_test_cli` expects; the libraries' own tests
//!   pass (`klc test lib/NAME.kl`); a program's `test fn`s don't change its
//!   IR.
//! - `klc fmt` (milestone Z): its command line, and every .kl file of the
//!   repository and Kl fence of the guide is formatted already.
//! - `klc doc` and `klc test --doc` (milestone G, tests/doc/mod.rs): the
//!   sample program's pages, the libraries' pages and examples, every link
//!   of every page, and klc doc on every program here (no crash).
//! - `tests/fail/*.kl` must fail to compile; each `// error: TEXT` line is a
//!   substring the diagnostics must contain, each `// no-error: TEXT` one a
//!   substring they mustn't (`// flags:` apply).
//! - lib/board.kl must be what `klc gen-board` makes of ../klaussCPU's
//!   MMIO_MAP.md, and its `linux` registers what the klausscpu-mmio driver
//!   in ../klausscpu-runtime allows (each checked when the file is there),
//!   and its `waitable` ones what the driver's KLMMIO_WAIT takes (once the
//!   driver has KLMMIO_WAITABLE).
//! - the runtime's Linux backend works against tests/shim/klmmio.c, a fake
//!   driver (`wait change`'s KLMMIO_WAIT calls, retries and fallbacks).
//! - the runtime's own functions for errno, the clock, signals and timers do
//!   what lib/ expects of the host (tests/rt/host.c; also run by hand on a Mac).
//! - on a Mac, "x86" runs are for the Mac itself (`HOST_TARGET`), and
//!   tests/macos-skip.txt's are left out (`skip  ...`, SELF_HOSTING_PLAN §157).
//! - Kl and C pass each other every shape of value as this machine's C ABI
//!   says (tests/abi/abi.py; `-- abi`).
//! - klc behaves as on the board with KLC_HOST=klausscpu-linux (K6: no
//!   x86_64, bare metal only with a kit, the board's clang).
//!   tests/board-native.sh tests the real thing on the board.
//!
//! `cargo test -- NAME` runs only the tests whose file name contains NAME;
//! the jobs that aren't one file each (the language server, `lsp`; the
//! debugger, `debug`; `ir.sums`; `klctest`; `klc fmt`; `klc doc`;
//! `checked/paths.kl`)
//! run when NAME is part of that key (`cargo test -- lsp`), and the
//! remaining few only without a NAME. `bridge` runs klc's bridge guards
//! through its hidden `KLK_BRIDGE_FAULT`.
//! On a Mac (SELF_HOSTING_PLAN §157) what needs Linux is left out, each with a `skip` line: the
//! runtime's Linux driver, and limits on klc's address space, which macOS hasn't.
//!
//! KL_SKIP_KLAUSSCPU=1 skips the klausscpu-linux builds, KL_SKIP_BAREMETAL=1
//! the bare-metal runs.

mod debug;
mod doc;
/// The Rust klc's doc_tests.rs, through the binary (h2).
#[path = "doc/unit.rs"]
mod doc_unit;
/// The Rust klc's fmt_tests.rs, through the binary (h2).
mod fmtunit;
mod guide;
mod lsp;
mod unitmisc;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;

/// The klc the suite runs: `$KLC` if set (a relative path is taken from the checkout, the
/// directory the suite runs in), else the checkout's build/klc, which bootstrap/build.sh builds
/// from the seed (SELF_HOSTING_PLAN §81, §85).
const KLC: Klc = Klc;

#[derive(Clone, Copy)]
struct Klc;

/// The target of a program for the machine the suite runs on.
pub const HOST_TARGET: &str = if cfg!(target_os = "macos") { "arm64-macos" } else { "x86_64-linux" };

fn klc_path() -> &'static str {
    static P: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    P.get_or_init(|| match std::env::var("KLC") {
        Ok(k) if !k.is_empty() => std::path::absolute(&k).map(|p| p.to_string_lossy().into_owned()).unwrap_or(k),
        _ => repo().join("build/klc").to_string_lossy().into_owned(),
    })
}

/// The checkout: the parent of the suite's package, tests/Cargo.toml.
fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("tests/Cargo.toml's parent")
}

/// Why `$KLC` is stale, if it is: a klc with a BUILD-INFO beside it (bootstrap/build.sh's,
/// klk/tools/build-tools.sh's) whose `sources` aren't this tree's klk/*.kl, lib/*.kl and
/// runtime/klrt.c. klc embeds its library, so after an edit of lib/ it would test the old
/// one with no message (the SH6h review's m1). The digest is
/// bootstrap/sources_digest.py's: sha256 (by sha256sum) over each file's "NAME SIZE\n" and bytes,
/// names sorted, runtime/klrt.c last, its first 32 hex digits.
fn stale_klc() -> Option<String> {
    let info = Path::new(klc_path()).parent()?.join("BUILD-INFO");
    let text = std::fs::read_to_string(&info).ok()?;
    let built = text.lines().find_map(|l| l.strip_prefix("sources "))?.trim().to_string();
    let repo = crate::repo();
    let mut names = Vec::new();
    for d in ["klk", "lib"] {
        for e in std::fs::read_dir(repo.join(d)).ok()? {
            let n = e.ok()?.file_name().to_string_lossy().into_owned();
            if n.ends_with(".kl") {
                names.push(format!("{d}/{n}"));
            }
        }
    }
    names.sort();
    names.push("runtime/klrt.c".to_string());
    let mut stream = Vec::new();
    for n in &names {
        let b = std::fs::read(repo.join(n)).ok()?;
        stream.extend_from_slice(format!("{n} {}\n", b.len()).as_bytes());
        stream.extend_from_slice(&b);
    }
    use std::io::Write;
    use std::process::Stdio;
    // (An older macOS may have shasum only.)
    let mut sum = if cfg!(target_os = "macos") { Command::new("shasum") } else { Command::new("sha256sum") };
    if cfg!(target_os = "macos") {
        sum.args(["-a", "256"]);
    }
    let mut child = sum.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let writer = std::thread::spawn(move || stdin.write_all(&stream));
    let out = child.wait_with_output().ok()?;
    writer.join().ok()?.ok()?;
    let now: String = String::from_utf8_lossy(&out.stdout).chars().take(32).collect();
    if now == built {
        return None;
    }
    Some(format!(
        "{} was built from other sources than this tree's (its BUILD-INFO's `sources` {built}, the tree's {now}): klk/, lib/ or runtime/klrt.c changed since, and this klc embeds its library, so the suite tests the old one; rebuild it with bootstrap/build.sh",
        klc_path()
    ))
}

impl AsRef<std::ffi::OsStr> for Klc {
    fn as_ref(&self) -> &std::ffi::OsStr {
        klc_path().as_ref()
    }
}

#[derive(Default)]
struct Expect {
    stdout: String,
    exit: i32,
    stderr: Vec<String>,
    errors: Vec<String>,
    /// `// no-error:` substrings the diagnostics of a fail test must not
    /// contain (no cascade).
    no_errors: Vec<String>,
    flags: Vec<String>,
    warnings: Vec<String>,
    mmio: Vec<String>,
    mock: Vec<String>,
    switches: Option<String>,
    io: Vec<String>,
    uart: Option<String>,
    uart_in: Vec<u8>,
    max_instructions: Option<String>,
    targets: Option<Vec<String>>,
    c_files: Vec<String>,
    /// `// c-main:` (milestone Q2): the C program a library is linked into.
    c_main: Option<String>,
    /// `// args:` (milestone S).
    args: Vec<String>,
    /// `// klc-env:` K=V pairs: the compiler's own environment (a hidden switch of klc's).
    klc_env: Vec<(String, String)>,
    /// `// env:` K=V pairs.
    env: Vec<(String, String)>,
    /// `// stdin:`, `// stdin-raw:` and `// stdin-repeat:`; None when there
    /// are none.
    stdin: Option<Vec<u8>>,
    /// `// merged:` lines.
    merged: Vec<String>,
    /// `// klc-test: NAME.kl` (milestone P): not a program but tests, run
    /// with `klc test NAME.kl`; `// out:` is klc test's output.
    klc_test: Option<String>,
}

/// The words of an `// args:` line: split at spaces, except inside
/// "double quotes" (removed).
fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// The bytes of a `// uart:` or `// uart-in:` line: `\xNN`, `\b`, `\r`,
/// `\n` and `\\` are escapes.
fn unescape(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'b' => out.push(8),
                b'r' => out.push(b'\r'),
                b'n' => out.push(b'\n'),
                b'\\' => out.push(b'\\'),
                b'x' if i + 3 < b.len() && s.is_char_boundary(i + 4) && u8::from_str_radix(&s[i + 2..i + 4], 16).is_ok() => {
                    out.push(u8::from_str_radix(&s[i + 2..i + 4], 16).unwrap());
                    i += 4;
                    continue;
                }
                _ => {
                    out.push(b[i]);
                    i += 1;
                    continue;
                }
            }
            i += 2;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// `// key: value` with the one space after the colon removed.
fn value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.strip_prefix(key).map(|r| r.strip_prefix(' ').unwrap_or(r))
}

fn parse_expect(src: &str) -> Expect {
    let mut e = Expect::default();
    for line in src.lines() {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix("// out:") {
            e.stdout.push_str(rest.strip_prefix(' ').unwrap_or(rest));
            e.stdout.push('\n');
        } else if let Some(rest) = value(line, "// uart-in:") {
            e.uart_in.extend(unescape(rest));
        } else if let Some(rest) = value(line, "// uart:") {
            let u = e.uart.get_or_insert_with(String::new);
            u.push_str(&String::from_utf8_lossy(&unescape(rest)));
            u.push('\n');
        } else if let Some(rest) = value(line, "// mmio:") {
            e.mmio.push(rest.to_string());
        } else if let Some(rest) = value(line, "// io:") {
            e.io.push(rest.to_string());
        } else if let Some(rest) = value(line, "// mock:") {
            e.mock.push(rest.trim().to_string());
        } else if let Some(rest) = value(line, "// switches:") {
            e.switches = Some(rest.trim().to_string());
        } else if let Some(rest) = value(line, "// warning:") {
            e.warnings.push(rest.trim().to_string());
        } else if let Some(rest) = value(line, "// max-instructions:") {
            e.max_instructions = Some(rest.trim().to_string());
        } else if let Some(rest) = value(line, "// targets:") {
            e.targets = Some(rest.split_whitespace().map(String::from).collect());
        } else if let Some(rest) = line.strip_prefix("// exit:") {
            e.exit = rest.trim().parse().expect("bad `// exit:` line");
        } else if let Some(rest) = line.strip_prefix("// stderr:") {
            e.stderr.push(rest.trim().to_string());
        } else if let Some(rest) = value(line, "// c-main:") {
            e.c_main = Some(rest.trim().to_string());
        } else if let Some(rest) = value(line, "// c:") {
            e.c_files.push(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("// flags:") {
            e.flags.extend(rest.split_whitespace().map(String::from));
        } else if let Some(rest) = line.strip_prefix("// error:") {
            e.errors.push(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("// no-error:") {
            e.no_errors.push(rest.trim().to_string());
        } else if let Some(rest) = value(line, "// klc-test:") {
            e.klc_test = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("// merged:") {
            e.merged.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        } else if let Some(rest) = value(line, "// args:") {
            e.args.extend(words(rest));
        } else if let Some(rest) = value(line, "// klc-env:") {
            let (k, v) = rest.trim().split_once('=').expect("`// klc-env:` takes K=V");
            e.klc_env.push((k.to_string(), v.to_string()));
        } else if let Some(rest) = value(line, "// env:") {
            let (k, v) = rest.trim().split_once('=').expect("`// env:` takes K=V");
            e.env.push((k.to_string(), v.to_string()));
        } else if let Some(rest) = value(line, "// stdin:") {
            let s = e.stdin.get_or_insert_with(Vec::new);
            s.extend(unescape(rest));
            s.push(b'\n');
        } else if let Some(rest) = value(line, "// stdin-raw:") {
            e.stdin.get_or_insert_with(Vec::new).extend(unescape(rest));
        } else if let Some(rest) = value(line, "// stdin-repeat:") {
            let (n, text) = rest.split_once(' ').expect("`// stdin-repeat:` takes N TEXT");
            let s = e.stdin.get_or_insert_with(Vec::new);
            for _ in 0..n.parse::<usize>().expect("bad `// stdin-repeat:` count") {
                s.extend(unescape(text));
                s.push(b'\n');
            }
        }
    }
    e
}

/// A program's standard input: its NAME.stdin file (main.stdin in a
/// directory of modules), else its `// stdin` lines, else nothing.
fn stdin_of(path: &Path, exp: &Expect) -> Option<Vec<u8>> {
    let file = path.with_extension("stdin");
    match std::fs::read(&file) {
        Ok(bytes) => {
            assert!(exp.stdin.is_none(), "{}: both `// stdin` lines and {}", path.display(), file.display());
            Some(bytes)
        }
        Err(_) => exp.stdin.clone(),
    }
}

/// `{scratch}` in an argument or a variable's value: `dir`; `{dir}`: the
/// directory of the program at `path`.
fn scratch(s: &str, dir: &Path, path: &Path) -> String {
    s.replace("{scratch}", &dir.to_string_lossy()).replace("{dir}", &path.parent().unwrap().to_string_lossy())
}

/// The `// c:` files of the program at `path`, as paths for klc.
fn c_args(path: &Path, exp: &Expect) -> Vec<String> {
    let dir = path.parent().unwrap();
    exp.c_files.iter().map(|c| dir.join(c).to_string_lossy().into_owned()).collect()
}

/// The programs in `dir`: its .kl files, and the main.kl of each
/// directory in it (a program of several modules: main.kl and the modules
/// next to it).
fn kl_files(dir: &Path, filter: &Option<String>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|d| d.unwrap().path())
        .filter_map(|p| if p.is_dir() { Some(p.join("main.kl")).filter(|m| m.exists()) } else { Some(p) })
        .filter(|p| p.extension().is_some_and(|x| x == "kl"))
        .filter(|p| filter.as_ref().is_none_or(|f| file_name(p).contains(f.as_str())))
        .collect();
    v.sort();
    v
}

/// A program's name: its file's, or `DIR/main.kl` for a program of
/// several modules.
fn file_name(p: &Path) -> String {
    let name = p.file_name().unwrap().to_string_lossy().into_owned();
    match p.parent().and_then(|d| d.file_name()) {
        Some(d) if name == "main.kl" => format!("{}/{name}", d.to_string_lossy()),
        _ => name,
    }
}

/// The stem for a program's outputs: its file's, or its directory's for
/// a main.kl.
fn stem(p: &Path) -> String {
    let s = p.file_stem().unwrap().to_string_lossy().into_owned();
    match p.parent().and_then(|d| d.file_name()) {
        Some(d) if s == "main" => d.to_string_lossy().into_owned(),
        _ => s,
    }
}

/// How long a test program may run (a `wait until` that never ends, or
/// interrupts left off, would otherwise hang the suite).
const RUN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// How long klc may take to refuse a tests/fail program: only a guard against a
/// klc that doesn't end. 90 s, as match_too_complex.kl takes 5 to 7 s alone and
/// was killed at 30 s at load 50 (SELF_HOSTING_PLAN §171).
/// (Before h2 it was a debug Rust klc's: KF1's fix check saw one take 26 s for
/// lt2w_fr1_g07_deep_ro_filters.kl (in tests/fail then, tests/run since KF17) at load 11, its time doubling per
/// `.filter` of the chain; KF2 made that 0.2 s, `adapter_chains`.)
const FAIL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

/// How long the build of `big_module_links` may take: clang's code for 80,000 calls and lld's link of
/// it, a few seconds on an idle machine but over 30 s on a loaded one. It only stops a hang: the
/// test is that the program links.
const BIG_LINK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(240);

/// Run a command to completion, as `Command::output`, but kill it after
/// `limit`. Standard input is empty.
fn output_within(cmd: &mut Command, limit: std::time::Duration) -> Result<Output, String> {
    output_with_input(cmd, None, limit)
}

/// `output_within`, with `input` as standard input (None: /dev/null).
fn output_with_input(cmd: &mut Command, input: Option<Vec<u8>>, limit: std::time::Duration) -> Result<Output, String> {
    use std::io::{Read, Write};
    use std::process::Stdio;
    let stdin = if input.is_some() { Stdio::piped() } else { Stdio::null() };
    let mut child = cmd.stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("can't run: {e}"))?;
    // Written from a thread: the program may write a lot before it reads.
    let feed = input.map(|bytes| {
        let mut w = child.stdin.take().unwrap();
        std::thread::spawn(move || {
            let _ = w.write_all(&bytes);
        })
    });
    let drain = |mut p: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = p.read_to_end(&mut v);
            v
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| format!("can't wait: {e}"))? {
            break st;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("killed after {} s (it didn't finish)", limit.as_secs()));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    if let Some(f) = feed {
        let _ = f.join();
    }
    Ok(Output { status, stdout: out.join().unwrap(), stderr: err.join().unwrap() })
}

/// The tests of tests/macos-skip.txt that a Mac leaves out, each with its reason; None elsewhere.
fn skipped_here(name: &str) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let list = std::fs::read_to_string(crate::repo().join("tests/macos-skip.txt")).unwrap();
    list.lines().filter(|l| !l.starts_with('#')).find_map(|l| l.split_once('\t').filter(|(n, _)| *n == name).map(|(_, why)| why.to_string()))
}

/// A program's exit status; killed by a signal: 128 + its number, as a
/// shell says.
fn exit_code(st: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    st.code().or_else(|| st.signal().map(|s| 128 + s))
}

/// Run a command whose stdout and stderr are already set, with `input` as
/// its standard input (None: /dev/null), killing it after `limit`.
fn run_with_input(cmd: &mut Command, input: Option<Vec<u8>>, limit: std::time::Duration) -> Result<std::process::ExitStatus, String> {
    use std::io::Write;
    use std::process::Stdio;
    let stdin = if input.is_some() { Stdio::piped() } else { Stdio::null() };
    let mut child = cmd.stdin(stdin).spawn().map_err(|e| format!("can't run: {e}"))?;
    let feed = input.map(|bytes| {
        let mut w = child.stdin.take().unwrap();
        std::thread::spawn(move || {
            let _ = w.write_all(&bytes);
        })
    });
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| format!("can't wait: {e}"))? {
            break st;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("killed after {} s (it didn't finish)", limit.as_secs()));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    if let Some(f) = feed {
        let _ = f.join();
    }
    Ok(status)
}

fn klc(args: &[&str]) -> Output {
    Command::new(KLC).args(args).output().expect("can't run klc")
}

/// klc with `args` for a program whose `// klc-env:` lines are `exp`'s.
fn klc_for(exp: &Expect, args: &[&str]) -> Output {
    Command::new(KLC).args(args).envs(exp.klc_env.iter().map(|(k, v)| (k, v))).output().expect("can't run klc")
}

fn show(o: &[u8]) -> String {
    String::from_utf8_lossy(o).into_owned()
}

/// How a run test builds its program.
#[derive(Clone, Copy, PartialEq)]
enum Build {
    Plain,
    /// `--checked`, under which every program must behave exactly as
    /// without it (on stderr, only the leak report it implies may be new).
    Checked,
    /// `-g`: the same behaviour, and DWARF that llvm-dwarfdump accepts.
    Debug,
}

/// Build and run one program at one optimisation level.
fn run_test(path: &Path, out_dir: &Path, opt: &str, build: Build) -> Result<(), String> {
    let checked = build == Build::Checked;
    let src = std::fs::read_to_string(path).unwrap();
    let mut exp = parse_expect(&src);
    if cfg!(target_os = "macos") && exp.exit == 132 {
        // klc's trap: SIGILL on x86_64 (ud2), SIGTRAP on arm64 (brk).
        exp.exit = 133;
    }
    let exp = exp;
    let stem = stem(path);
    let chk = match build {
        Build::Plain => "",
        Build::Checked => "-checked",
        Build::Debug => "-g",
    };
    let exe = out_dir.join(format!("{stem}{opt}{chk}"));
    let mut args = vec!["build", path.to_str().unwrap(), "--target", HOST_TARGET, opt, "-o", exe.to_str().unwrap()];
    args.extend(exp.flags.iter().map(String::as_str));
    let cs = c_args(path, &exp);
    args.extend(cs.iter().map(String::as_str));
    if checked {
        args.push("--checked");
    }
    if build == Build::Debug {
        args.push("-g");
    }
    let lib_build;
    let b = match &exp.c_main {
        // A library for C (milestone Q2): the archive, then the C program.
        Some(main_c) => {
            lib_build = link_c_main(path, main_c, &args, &exe, &host_clang(), HOST_TARGET, build == Build::Debug)?;
            &lib_build
        }
        None => {
            lib_build = klc_for(&exp, &args);
            &lib_build
        }
    };
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let mut problems = Vec::new();
    if build == Build::Debug
        && debug::available()
        && let Err(e) = debug::dwarf_ok(&exe, true)
    {
        problems.push(e);
    }
    let warnings = show(&b.stderr);
    for w in &exp.warnings {
        if !warnings.contains(w.as_str()) {
            problems.push(format!("klc's warnings lack `{w}`; they were:\n{warnings}"));
        }
    }
    if exp.warnings.is_empty() && !warnings.is_empty() {
        problems.push(format!("unexpected output from klc:\n{warnings}"));
    }
    let log = out_dir.join(format!("{stem}{opt}{chk}.mmio"));
    let _ = std::fs::remove_file(&log);
    let mut mock = exp.mock.clone();
    if let Some(sw) = &exp.switches {
        mock.push(format!("0xf0040008={sw}"));
    }
    // What is typed: the mock UART's RX FIFO (milestone H).
    if !exp.uart_in.is_empty() {
        mock.push(format!("uart={}", exp.uart_in.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    }
    let mut cmd = Command::new(&exe);
    cmd.env("KL_MMIO_LOG", &log).env("KL_MMIO_MOCK", mock.join(","));
    // Arguments, environment and standard input (milestone S); a fresh
    // scratch directory for each run (they run in parallel).
    let dir = out_dir.join("scratch").join(format!("{stem}{opt}{chk}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    cmd.args(exp.args.iter().map(|a| scratch(a, &dir, path)));
    for (k, v) in &exp.env {
        cmd.env(k, scratch(v, &dir, path));
    }
    let r = output_with_input(&mut cmd, stdin_of(path, &exp), RUN_TIMEOUT)?;
    if !exp.merged.is_empty() {
        // Again, with stdout and stderr in one file (the order the two
        // were written in), as the first run: a new scratch directory,
        // the same input, the same exit status. The leak report is left
        // out, as tests/board.sh's check.sh leaves it out.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = out_dir.join(format!("{stem}{opt}{chk}.merged"));
        let f = std::fs::File::create(&file).unwrap();
        let mut again = Command::new(&exe);
        again.env("KL_MMIO_MOCK", mock.join(",")).args(exp.args.iter().map(|a| scratch(a, &dir, path))).stdout(f.try_clone().unwrap()).stderr(f);
        for (k, v) in &exp.env {
            again.env(k, scratch(v, &dir, path));
        }
        match run_with_input(&mut again, stdin_of(path, &exp), RUN_TIMEOUT) {
            Ok(st) => {
                let got: String = std::fs::read_to_string(&file).unwrap_or_default().lines().filter(|l| !l.starts_with("leak check:")).map(|l| format!("{l}\n")).collect();
                let want: String = exp.merged.iter().map(|l| format!("{l}\n")).collect();
                if got != want {
                    problems.push(format!("stdout and stderr in one file differ\n--- expected\n{want}--- got\n{got}---"));
                }
                if exit_code(&st) != Some(exp.exit) {
                    problems.push(format!("run again (stdout and stderr in one file): exit status {:?}, expected {}", exit_code(&st), exp.exit));
                }
            }
            Err(e) => problems.push(format!("can't run it again: {e}")),
        }
    }
    if !exp.mmio.is_empty() {
        let got = std::fs::read_to_string(&log).unwrap_or_default();
        let want: String = exp.mmio.iter().map(|l| format!("{l}\n")).collect();
        if got != want {
            problems.push(format!("the mock's MMIO log differs\n--- expected\n{want}--- got\n{got}---"));
        }
    }
    // A program whose output is all the UART's (`// uart:` without `//
    // out:`) writes the same on the PC: the mock's TX_DATA goes to stdout
    // (milestone H), CR LF compared as LF as on bare metal.
    let (out, want) = match &exp.uart {
        Some(u) if exp.stdout.is_empty() => (show(&r.stdout).replace("\r\n", "\n"), u.clone()),
        _ => (show(&r.stdout), exp.stdout.clone()),
    };
    if out != want {
        problems.push(format!("stdout differs\n--- expected\n{want}--- got\n{out}---"));
    }
    let code = exit_code(&r.status);
    if code != Some(exp.exit) {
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
    let ll = out_dir.join(format!("{}.ll", stem(path)));
    let mut args = vec!["build", path.to_str().unwrap(), "--emit-ll", "-o", ll.to_str().unwrap()];
    if !exp.flags.iter().any(|f| f == "--target") {
        args.extend(["--target", "x86_64-linux"]);
    }
    args.extend(exp.flags.iter().map(String::as_str));
    // Within a time limit: a refusal is quick, and a klc that doesn't end
    // (the core review of I-a's BLOCKER 1, fail/gtraits_budget) mustn't
    // hang the suite.
    let b = output_within(Command::new(KLC).args(&args).envs(exp.klc_env.iter().map(|(k, v)| (k, v))), FAIL_TIMEOUT)?;
    if b.status.code() != Some(1) {
        return Err(format!("expected a compile error (status 1), got {:?}", b.status.code()));
    }
    let err = show(&b.stderr);
    let missing: Vec<_> = exp.errors.iter().filter(|s| !err.contains(s.as_str())).collect();
    let unwanted: Vec<_> = exp.no_errors.iter().filter(|s| err.contains(s.as_str())).collect();
    if !unwanted.is_empty() {
        return Err(format!("diagnostics have {unwanted:?}, which they mustn't; they were:\n{err}"));
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("diagnostics lack {missing:?}; they were:\n{err}"))
    }
}

/// Build (don't run) a program for the board, checked or not.
fn board_build(path: &Path, out_dir: &Path, checked: bool) -> Result<(), String> {
    let chk = if checked { "-checked" } else { "" };
    let exe = out_dir.join(format!("{}{chk}.klausscpu", stem(path)));
    let exp = parse_expect(&std::fs::read_to_string(path).unwrap());
    let mut args = vec!["build", path.to_str().unwrap(), "--target", "klausscpu-linux", "-o", exe.to_str().unwrap()];
    args.extend(exp.flags.iter().map(String::as_str));
    let cs = c_args(path, &exp);
    args.extend(cs.iter().map(String::as_str));
    if checked {
        args.push("--checked");
    }
    let b = match &exp.c_main {
        Some(main_c) => link_c_main(path, main_c, &args, &exe, &klausscpu_clang(), "klausscpu-linux", false)?,
        None => klc_for(&exp, &args),
    };
    if b.status.success() { Ok(()) } else { Err(format!("klausscpu build failed:\n{}", show(&b.stderr))) }
}

/// The C compiler for this machine: KLC_CLANG, else `clang`.
fn host_clang() -> PathBuf {
    std::env::var_os("KLC_CLANG").map_or_else(|| PathBuf::from("clang"), PathBuf::from)
}

/// klausscpu-runtime's clang wrapper for the board's Linux.
fn klausscpu_clang() -> PathBuf {
    std::env::var_os("KLC_KLAUSSCPU_CLANG").map_or_else(|| sibling("klausscpu-runtime/linux/rustc/klausscpu-clang"), PathBuf::from)
}

/// A `// c-main:` test (milestone Q2): `klc build --lib` with the build's
/// `args` (`-o` replaced by the archive `EXE.a`), then the C program
/// `main_c` (next to the test) compiled and linked with it by `clang`
/// into `exe`, the archive's directory on the include path for its header.
/// Gives the output of the step that failed, or of the link.
#[allow(clippy::too_many_arguments)]
fn link_c_main(path: &Path, main_c: &str, args: &[&str], exe: &Path, clang: &Path, target: &str, debug: bool) -> Result<Output, String> {
    // A directory of its own, so that the header is always `kl.h`.
    let lib_dir = exe.with_file_name(format!("{}.lib", exe.file_name().unwrap().to_string_lossy()));
    std::fs::create_dir_all(&lib_dir).map_err(|e| format!("{}: {e}", lib_dir.display()))?;
    let lib = lib_dir.join("libkl.a");
    let mut a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    if let Some(i) = a.iter().position(|x| x == "-o") {
        a[i + 1] = lib.to_string_lossy().into_owned();
    }
    a.push("--lib".into());
    let refs: Vec<&str> = a.iter().map(String::as_str).collect();
    let b = klc(&refs);
    if !b.status.success() {
        return Ok(b);
    }
    let dir = path.parent().unwrap();
    let mut cmd = Command::new(clang);
    cmd.arg("-Wall").arg("-Werror").arg("-I").arg(lib.parent().unwrap()).arg(dir.join(main_c)).arg(&lib).arg("-lm").arg("-o").arg(exe);
    if debug {
        cmd.arg("-g");
    }
    if target == "klausscpu-linux" {
        cmd.arg("-static");
    }
    let o = cmd.output().map_err(|e| format!("can't run {}: {e}", clang.display()))?;
    if !o.status.success() {
        return Err(format!("linking {main_c} with the library failed:\n{}", show(&o.stderr)));
    }
    // klc's warnings are the build's.
    Ok(Output { status: o.status, stdout: Vec::new(), stderr: b.stderr })
}

fn klausscc() -> PathBuf {
    std::env::var_os("KLC_KLAUSSCC").map_or_else(|| sibling("klausscc/target/release/klausscc"), PathBuf::from)
}

/// A path in a checkout next to this repository.
fn sibling(p: &str) -> PathBuf {
    crate::repo().join("..").join(p)
}

/// klausscc and the bare-metal toolchain (klausscpu-llvm, klausscpu-runtime
/// with picolibc) are all there.
fn baremetal_available() -> bool {
    let llvm = std::env::var_os("KLAUSSCPU_LLVM_BIN").map_or_else(|| sibling("klausscpu-llvm/build/bin"), PathBuf::from);
    let rt = std::env::var_os("KLC_KLAUSSCPU_RUNTIME").map_or_else(|| sibling("klausscpu-runtime"), PathBuf::from);
    klausscc().exists() && llvm.join("clang").exists() && rt.join("picolibc-install/lib/libc.a").exists()
}

/// Build for bare metal at `opt` and run on the klausscc emulator: the UART
/// output and the board-I/O log against the expectations. `checked` adds
/// `--checked` (and allows the leak report it implies at the end).
fn baremetal_test(path: &Path, out_dir: &Path, opt: &str, checked: bool) -> Result<(), String> {
    let exp = parse_expect(&std::fs::read_to_string(path).unwrap());
    let stem = stem(path);
    let chk = if checked { "-checked" } else { "" };
    let elf = out_dir.join(format!("{stem}{opt}{chk}.elf"));
    let mut args = vec!["build", path.to_str().unwrap(), "--target", "klausscpu-none", opt, "-o", elf.to_str().unwrap()];
    args.extend(exp.flags.iter().map(String::as_str));
    let cs = c_args(path, &exp);
    args.extend(cs.iter().map(String::as_str));
    if checked {
        args.push("--checked");
    }
    let b = klc_for(&exp, &args);
    if !b.status.success() {
        return Err(format!("bare-metal build failed:\n{}", show(&b.stderr)));
    }
    let mut problems = Vec::new();
    let warnings = show(&b.stderr);
    for w in &exp.warnings {
        if !warnings.contains(w.as_str()) {
            problems.push(format!("klc's warnings lack `{w}`; they were:\n{warnings}"));
        }
    }
    if exp.warnings.is_empty() && !warnings.is_empty() {
        problems.push(format!("unexpected output from klc:\n{warnings}"));
    }
    let io = out_dir.join(format!("{stem}{opt}{chk}.io"));
    let mut cmd = Command::new(klausscc());
    cmd.arg("-i").arg(&elf).arg("--emulate").arg("--board-io-log").arg(&io);
    // A checked build runs more instructions.
    let limit: u64 = exp.max_instructions.as_deref().unwrap_or("50000000").parse().expect("bad max-instructions");
    cmd.arg("--max-instructions").arg((if checked { limit * 4 } else { limit }).to_string());
    if let Some(sw) = &exp.switches {
        cmd.arg("--switches").arg(sw);
    }
    if !exp.uart_in.is_empty() {
        let typed = out_dir.join(format!("{stem}{opt}{chk}.uart-in"));
        std::fs::write(&typed, &exp.uart_in).unwrap();
        cmd.arg("--uart-in").arg(&typed);
    }
    let r = cmd.output().map_err(|e| format!("can't run klausscc: {e}"))?;
    let out = show(&r.stdout);
    if !r.status.success() || !out.contains("stop = Halt") {
        problems.push(format!("the emulator didn't halt cleanly (status {:?}):\n{out}{}", r.status.code(), show(&r.stderr)));
    }
    if out.contains("TX writes while busy") {
        problems.push(format!("UART bytes were dropped (written while TX_BUSY):\n{out}"));
    }
    let uart = out
        .split_once("--- Captured UART output ---\n")
        .and_then(|(_, rest)| rest.rsplit_once("--- end UART ---"))
        .map(|(u, _)| u.replace("\r\n", "\n"))
        .unwrap_or_default();
    let want = exp.uart.as_ref().unwrap_or(&exp.stdout);
    // The leak report a checked build adds comes last on the UART.
    let uart = if checked && !want.contains("leak check:") && !exp.flags.iter().any(|f| f == "--leak-check" || f == "--checked") {
        uart.lines().filter(|l| !l.starts_with("leak check:")).map(|l| format!("{l}\n")).collect()
    } else {
        uart
    };
    if exp.stderr.is_empty() {
        if uart != *want {
            problems.push(format!("UART output differs\n--- expected\n{want}--- got\n{uart}---"));
        }
    } else {
        if !uart.starts_with(want.as_str()) {
            problems.push(format!("UART output doesn't start with the expected stdout\n--- expected\n{want}--- got\n{uart}---"));
        }
        for s in &exp.stderr {
            if !uart.contains(s.as_str()) {
                problems.push(format!("UART output lacks `{s}`; it was:\n{uart}"));
            }
        }
    }
    if !exp.io.is_empty() {
        let log = std::fs::read_to_string(&io).unwrap_or_default();
        // crt0 shows its progress on the LEDs before main.
        let mut lines: Vec<&str> = log.lines().collect();
        let crt0 = ["LEDS 0x1111", "LEDS 0x2222", "LEDS 0x3333", "LEDS 0x4444", "LEDS 0x0000"];
        if lines.starts_with(&crt0) {
            lines.drain(..crt0.len());
        }
        if lines != exp.io {
            let (w, g) = (exp.io.join("\n"), lines.join("\n"));
            problems.push(format!("the board-I/O log differs\n--- expected\n{w}\n--- got\n{g}\n---"));
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// lib/board.kl is what klc gen-board makes of the current MMIO_MAP.md.
fn board_kl_current() -> Result<(), String> {
    let root = crate::repo();
    let map = sibling("klaussCPU/MMIO_MAP.md");
    let o = Command::new(KLC)
        .arg("gen-board")
        .arg(&map)
        .arg(root.join("lib/board.overrides"))
        .output()
        .map_err(|e| format!("can't run klc: {e}"))?;
    if !o.status.success() {
        return Err(format!("klc gen-board failed:\n{}", show(&o.stderr)));
    }
    let have = std::fs::read_to_string(root.join("lib/board.kl")).unwrap();
    if show(&o.stdout) != have {
        return Err("lib/board.kl is out of date: run `klc gen-board ../klaussCPU/MMIO_MAP.md lib/board.overrides > lib/board.kl`".into());
    }
    Ok(())
}

/// klc gen-board rejects malformed overrides with a message (no panic), and
/// reads `fields` only as a word.
fn gen_board_errors() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests");
    let cases = [
        ("device Rgb \"RGB LED\"\n    fields { a: bit 0 }\n", Some("overrides:2: a register line starts with the register's name")),
        ("device Rgb \"RGB LED\"\n    RGB1 name myfields_x\n", None),
        ("device Rgb \"RGB LED\"\n    RGB9 linux\n", Some("overrides:2: RGB9 isn't in the tables of \"RGB LED\"")),
        ("device Rgb \"RGB LED\"\n    RGB1 fields a: bit 0\n", Some("`fields` takes `{ ... }`")),
        ("device Nope \"No such section\"\n", Some("no section of the map is titled")),
    ];
    for (i, (text, want)) in cases.iter().enumerate() {
        let f = dir.join(format!("gen-board-case{i}.overrides"));
        std::fs::write(&f, text).unwrap();
        let o = Command::new(KLC).arg("gen-board").arg(sibling("klaussCPU/MMIO_MAP.md")).arg(&f).output().unwrap();
        let err = show(&o.stderr);
        match want {
            Some(w) if o.status.code() != Some(1) || !err.contains(w) => {
                return Err(format!("case {i}: expected status 1 and `{w}`, got {:?}:\n{err}", o.status.code()));
            }
            None if !o.status.success() || !show(&o.stdout).contains("reg myfields_x : RW u12") => {
                return Err(format!("case {i}: expected success, got {:?}:\n{err}", o.status.code()));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The registers lib/board.kl marks `linux`, with their access, are the
/// klausscpu-mmio driver's whitelist.
fn board_kl_whitelist() -> Result<(), String> {
    let root = crate::repo();
    let header = std::fs::read_to_string(sibling("klausscpu-runtime/linux/arch/klausscpu/include/uapi/asm/klausscpu-mmio.h")).unwrap();
    let driver = std::fs::read_to_string(sibling("klausscpu-runtime/linux/arch/klausscpu/kernel/klausscpu_mmio.c")).unwrap();
    let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x").trim_end_matches("ULL").replace('_', "").as_str(), 16).ok();
    // KLMMIO_NAME address, from the header's #defines.
    let mut addrs = std::collections::HashMap::new();
    for l in header.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() >= 3 && w[0] == "#define" && w[1].starts_with("KLMMIO_") && let Some(a) = hex(w[2]) {
            addrs.insert(w[1].to_string(), a);
        }
    }
    // { KLMMIO_NAME, KLMMIO_RW } in the driver's table, maybe with
    // `| KLMMIO_WAITABLE`.
    let mut want: Vec<(u64, String)> = Vec::new();
    let mut want_wait: Vec<u64> = Vec::new();
    for l in driver.lines() {
        let t = l.trim();
        if let Some(inner) = t.strip_prefix('{').and_then(|x| x.strip_suffix("},")) {
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            if parts.len() == 2 && let Some(a) = addrs.get(parts[0]) {
                let mut dir = String::new();
                for flag in parts[1].split('|').map(|f| f.trim().trim_start_matches("KLMMIO_")) {
                    match flag {
                        "WAITABLE" => want_wait.push(*a),
                        "RW" => dir.push_str("RW"),
                        "R" | "W" => dir.push_str(flag),
                        other => return Err(format!("unknown flag KLMMIO_{other} in the driver's table")),
                    }
                }
                want.push((*a, dir));
            }
        }
    }
    let driver_waits = driver.contains("KLMMIO_WAITABLE");
    // device NAME at ADDR { reg n : MODES @ OFF ... linux ... }
    let board = std::fs::read_to_string(root.join("lib/board.kl")).unwrap();
    let mut got: Vec<(u64, String)> = Vec::new();
    let mut got_wait: Vec<u64> = Vec::new();
    let mut base = 0;
    for l in board.lines() {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix("device ") {
            base = hex(rest.split_whitespace().nth(2).unwrap()).unwrap();
        } else if let Some(rest) = t.strip_prefix("reg ") {
            let code = rest.split("//").next().unwrap();
            let code = code.split('{').next().unwrap();
            if !code.split_whitespace().any(|w| w == "linux" || w == "linux;") {
                continue;
            }
            let (modes, after) = code.split_once(':').unwrap().1.split_once('@').unwrap();
            let off = hex(after.split_whitespace().next().unwrap().trim_end_matches(';')).unwrap();
            if code.split_whitespace().any(|w| w == "waitable" || w == "waitable;") {
                got_wait.push(base + off);
            }
            let r = modes.split(',').any(|m| m.trim().starts_with('R'));
            let w = modes.split(',').any(|m| m.trim().starts_with("W") || m.trim().starts_with("RW"));
            got.push((base + off, match (r, w) { (true, true) => "RW", (true, false) => "R", _ => "W" }.to_string()));
        }
    }
    want.sort();
    got.sort();
    if want.is_empty() || want != got {
        return Err(format!("the driver allows {want:x?}\nbut lib/board.kl marks `linux` {got:x?}"));
    }
    want_wait.sort();
    got_wait.sort();
    if driver_waits && want_wait != got_wait {
        return Err(format!("the driver can wait for {want_wait:x?}\nbut lib/board.kl marks `waitable` {got_wait:x?}"));
    }
    Ok(())
}

/// klc as it behaves on the board (KLC_HOST=klausscpu-linux pretends): the
/// board's clang for klausscpu-linux, no x86_64, bare metal only with a
/// kit; and it needs nothing from this repository (any directory works).
fn board_host() -> Result<(), String> {
    // Outside this repository, so nothing is found relative to it.
    let dir = std::env::temp_dir().join(format!("kl-board-host-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = board_host_in(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn board_host_in(dir: &Path) -> Result<(), String> {
    let dir = dir.to_path_buf();
    let hello = dir.join("hello.kl");
    std::fs::write(&hello, "fn main() { print(\"hi\\n\"); }\n").unwrap();
    let board = |args: &[&str], env: &[(&str, &str)]| {
        let mut c = Command::new(KLC);
        c.current_dir(&dir).env("KLC_HOST", "klausscpu-linux").env_remove("KLC_KLAUSSCPU_RUNTIME").args(args);
        for (k, v) in env {
            c.env(k, v);
        }
        c.output().expect("can't run klc")
    };
    let expect = |o: &Output, code: i32, text: &str, what: &str| -> Result<(), String> {
        let err = show(&o.stderr);
        if o.status.code() != Some(code) || !err.contains(text) {
            return Err(format!("{what}: expected status {code} and `{text}`, got {:?}:\n{err}", o.status.code()));
        }
        Ok(())
    };
    let o = board(&["build", "hello.kl", "--target", "x86_64-linux", "-o", "x"], &[]);
    expect(&o, 1, "which has no x86_64 toolchain", "x86_64 on the board")?;
    let o = board(&["build", "hello.kl", "--target", "klausscpu-none", "-o", "x.elf"], &[]);
    expect(&o, 1, "which aren't on the board", "bare metal without a kit")?;
    let o = board(&["build", "hello.kl"], &[("KLC_HOST", "klausscpu-none")]);
    expect(&o, 2, "KLC_HOST is `klausscpu-none`", "a bad KLC_HOST")?;
    let o = board(&["run", "hello.kl", "--target", "x86_64-linux"], &[]);
    expect(&o, 2, "`run` builds for klausscpu-linux (this machine) only", "klc run --target x86_64-linux")?;
    let o = board(&["build", "hello.kl", "-o", "x"], &[("KLC_CLANG", "/nonexistent/clang")]);
    expect(&o, 1, "klc on the board runs the board's clang, /opt/llvm/bin/clang", "no clang")?;
    // On a Mac too the default target is the board's Linux: without a KlaussCPU clang klc says so
    // and how to build for the Mac (the user's decision, SELF_HOSTING_PLAN §157).
    let mac = [("KLC_HOST", "arm64-macos"), ("KLC_KLAUSSCPU_CLANG", "/nonexistent/klausscpu-clang")];
    let o = board(&["build", "hello.kl", "-o", "x"], &mac);
    expect(&o, 1, "makes a program for the board's Linux (klausscpu-linux) on every machine, a Mac too", "klc build on a Mac without a KlaussCPU clang")?;
    expect(&o, 1, "for this Mac: `klc build --target arm64-macos`", "klc build on a Mac without a KlaussCPU clang")?;
    // The IR needs no clang; the default target is the board's Linux.
    let o = board(&["build", "hello.kl", "--emit-ll", "-o", "-"], &[("KLC_CLANG", "/nonexistent/clang")]);
    if !o.status.success() || !show(&o.stdout).contains("target triple = \"klausscpu-unknown-linux-musl\"") {
        return Err(format!("--emit-ll on the board failed:\n{}", show(&o.stderr)));
    }
    // The default compiler is `clang` from PATH: a fake one that logs its
    // arguments and makes the output. The runtime comes from klc's own
    // temporary directory, nothing from this repository; the default
    // output name is the input's without `.kl`.
    use std::os::unix::fs::PermissionsExt;
    let fake = dir.join("fakebin");
    std::fs::create_dir_all(&fake).unwrap();
    let log = dir.join("clang.args");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\nwhile [ $# -gt 0 ]; do [ \"$1\" = -o ] && : > \"$2\"; shift; done\n",
        log.display()
    );
    std::fs::write(fake.join("clang"), script).unwrap();
    std::fs::set_permissions(fake.join("clang"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", fake.display(), std::env::var("PATH").unwrap_or_default());
    let mut c = Command::new(KLC);
    c.current_dir(&dir).env("KLC_HOST", "klausscpu-linux").env_remove("KLC_CLANG").env("PATH", &path).args(["build", "hello.kl"]);
    let o = c.output().unwrap();
    let args = std::fs::read_to_string(&log).unwrap_or_default();
    let repo = crate::repo().to_str().unwrap();
    let klrt = args.lines().find(|a| a.ends_with("klrt.c")).unwrap_or("");
    if !o.status.success() || !dir.join("hello").exists() || !klrt.contains("/klc-") || args.contains(repo) || !args.lines().any(|a| a == "-static") {
        return Err(format!("`klc build hello.kl` with clang from PATH: status {:?}, clang's arguments:\n{args}{}", o.status.code(), show(&o.stderr)));
    }
    // A C file and a library (milestone F): the board's clang compiles the
    // file (`-c`, to an object in klc's directory) and links it, and -lm.
    std::fs::write(dir.join("helper.c"), "int helper(void) { return 1; }\n").unwrap();
    let _ = std::fs::remove_file(&log);
    let mut c = Command::new(KLC);
    c.current_dir(&dir).env("KLC_HOST", "klausscpu-linux").env_remove("KLC_CLANG").env("PATH", &path).args(["build", "hello.kl", "helper.c", "-l", "m"]);
    let o = c.output().unwrap();
    let args = std::fs::read_to_string(&log).unwrap_or_default();
    let lines: Vec<&str> = args.lines().collect();
    let obj = lines.iter().position(|a| *a == "helper.c").and_then(|i| lines.get(i + 2)).copied().unwrap_or("");
    if !o.status.success() || !lines.contains(&"-c") || !obj.contains("/klc-") || !obj.ends_with("helper.o") || lines.iter().filter(|a| **a == obj).count() != 2 || !lines.contains(&"-lm") {
        return Err(format!("`klc build hello.kl helper.c -l m` with clang from PATH: status {:?}, clang's arguments:\n{args}{}", o.status.code(), show(&o.stderr)));
    }
    // Bare metal with a kit laid out as tools/build-board-klc.sh makes it,
    // named relative to the current directory, and clang from PATH.
    let rt = sibling("klausscpu-runtime");
    let llvm = sibling("klausscpu-llvm/build/bin");
    if baremetal_available() && std::env::var_os("KL_SKIP_BAREMETAL").is_none() {
        let kit = dir.join("kit");
        std::fs::create_dir_all(kit.join("src")).unwrap();
        std::fs::create_dir_all(kit.join("picolibc-install/lib")).unwrap();
        for f in ["klausscpu.ld", "mmio.h", "src/crt0.c", "src/uart_stubs.c", "src/syscalls.c", "src/stdio_handles.c", "picolibc-install/lib/libc.a", "picolibc-install/lib/libm.a"] {
            std::fs::copy(rt.join(f), kit.join(f)).unwrap();
        }
        let st = Command::new("cp").arg("-r").arg(rt.join("picolibc-install/include")).arg(kit.join("picolibc-install/")).status().unwrap();
        assert!(st.success());
        let path = format!("{}:{}", llvm.display(), std::env::var("PATH").unwrap_or_default());
        let mut c = Command::new(KLC);
        c.current_dir(&dir)
            .env("KLC_HOST", "klausscpu-linux")
            .env_remove("KLC_CLANG")
            .env_remove("KLAUSSCPU_LLVM_BIN")
            .env("KLC_KLAUSSCPU_RUNTIME", "kit")
            .env("PATH", &path)
            .args(["build", "hello.kl", "--target", "klausscpu-none", "-o", "hello.elf"]);
        let o = c.output().unwrap();
        if !o.status.success() {
            return Err(format!("a bare-metal build with the kit failed:\n{}", show(&o.stderr)));
        }
        let r = Command::new(klausscc()).arg("-i").arg(dir.join("hello.elf")).arg("--emulate").output().unwrap();
        if !show(&r.stdout).contains("--- Captured UART output ---\nhi") {
            return Err(format!("the kit-built ELF didn't print `hi`:\n{}", show(&r.stdout)));
        }
        // With a C file (compiled with the kit's picolibc headers) and -lm.
        std::fs::write(dir.join("calls_c.kl"), "extern fn helper() -> i32;\nfn main() { unsafe { print(\"c says \", helper(), \"\\n\"); } }\n").unwrap();
        std::fs::write(dir.join("helper2.c"), "#include <string.h>\nint helper(void) { return (int)strlen(\"four\"); }\n").unwrap();
        let mut c = Command::new(KLC);
        c.current_dir(&dir)
            .env("KLC_HOST", "klausscpu-linux")
            .env_remove("KLC_CLANG")
            .env_remove("KLAUSSCPU_LLVM_BIN")
            .env("KLC_KLAUSSCPU_RUNTIME", "kit")
            .env("PATH", &path)
            .args(["build", "calls_c.kl", "helper2.c", "-l", "m", "--target", "klausscpu-none", "-o", "calls_c.elf"]);
        let o = c.output().unwrap();
        if !o.status.success() {
            return Err(format!("a bare-metal build with the kit and a C file failed:\n{}", show(&o.stderr)));
        }
        let r = Command::new(klausscc()).arg("-i").arg(dir.join("calls_c.elf")).arg("--emulate").output().unwrap();
        if !show(&r.stdout).contains("--- Captured UART output ---\nc says 4") {
            return Err(format!("the kit-built ELF with a C file didn't print `c says 4`:\n{}", show(&r.stdout)));
        }
    }
    // With the cross wrapper standing in for the board's clang.
    let wrapper = sibling("klausscpu-runtime/linux/rustc/klausscpu-clang");
    if wrapper.exists() {
        let o = board(&["build", "hello.kl", "-o", "hello"], &[("KLC_CLANG", wrapper.to_str().unwrap())]);
        let elf = std::fs::read(dir.join("hello")).unwrap_or_default();
        if !o.status.success() || !elf.starts_with(b"\x7fELF") || elf.get(18..20) != Some(&[0x43, 0x4b]) {
            return Err(format!("a klausscpu-linux build on the board failed:\n{}", show(&o.stderr)));
        }
    }
    Ok(())
}

/// klrt.c's functions that meet the host system (tests/rt/host.c, which includes it): errno's
/// numbers, the clock, sleeping, the executable's path, signals, several `every` handlers; plain
/// and checked.
fn runtime_host() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/rt-host");
    let clang = std::env::var_os("KLC_CLANG").unwrap_or_else(|| "clang".into());
    for (name, flags) in [("plain", &[][..]), ("checked", &["-DKL_LEAK_CHECK", "-DKL_CHECKED"][..])] {
        let d = dir.join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("host");
        let o = Command::new(&clang).args(["-O1", "-DKL_MMIO_MOCK", "-DKL_PROCESS"]).args(flags).arg(crate::repo().join("tests/rt/host.c")).arg("-o").arg(&exe).output().map_err(|e| format!("can't run clang: {e}"))?;
        if !o.status.success() {
            return Err(format!("tests/rt/host.c ({name}) didn't build:\n{}", show(&o.stderr)));
        }
        let o = Command::new(&exe).arg(&d).output().map_err(|e| format!("can't run {}: {e}", exe.display()))?;
        if !o.status.success() || show(&o.stdout).lines().last() != Some("host ok") {
            return Err(format!("tests/rt/host.c ({name}): {}\n{}{}", o.status, show(&o.stdout), show(&o.stderr)));
        }
        // The clock of tests that use the mock (§166).
        let exe = d.join("mock");
        let o = Command::new(&clang).args(["-O1", "-DKL_MMIO_MOCK", "-DKL_MOCK_TEST"]).args(flags).arg(crate::repo().join("tests/rt/mock.c")).arg("-o").arg(&exe).arg("-lpthread").output().map_err(|e| format!("can't run clang: {e}"))?;
        if !o.status.success() {
            return Err(format!("tests/rt/mock.c ({name}) didn't build:\n{}", show(&o.stderr)));
        }
        let o = Command::new(&exe).output().map_err(|e| format!("can't run {}: {e}", exe.display()))?;
        if !o.status.success() || show(&o.stdout).lines().last() != Some("mock ok") {
            return Err(format!("tests/rt/mock.c ({name}): {}\n{}{}", o.status, show(&o.stdout), show(&o.stderr)));
        }
    }
    Ok(())
}

/// Every shape of value between Kl and C, both ways, checked at run time (tests/abi/abi.py makes
/// the two programs; SELF_HOSTING_PLAN §150), for this machine's C ABI. (`abi.py --checked`, `-O 0`
/// and `--seed N` are for a change of lower.kl's `c_sig`.)
fn c_abi() -> Result<(), String> {
    // (abi.py stops a compiler or a program that hangs.)
    let o = Command::new("python3").arg(crate::repo().join("tests/abi/abi.py")).args(["--klc", klc_path()]).output().map_err(|e| format!("can't run python3: {e}"))?;
    let out = show(&o.stdout);
    // Its last line: `N signatures, M scalars checked, 0 wrong`; about 2,300 and 126,000.
    let counts: Vec<u64> = out.lines().last().unwrap_or("").split(|c: char| !c.is_ascii_digit()).filter_map(|w| w.parse().ok()).collect();
    if !o.status.success() || !out.contains(" scalars checked, 0 wrong") || counts.len() != 3 || counts[0] < 2000 || counts[1] < 100_000 {
        return Err(format!("status {:?}\n{out}{}", o.status.code(), show(&o.stderr)));
    }
    Ok(())
}

/// The runtime's Linux backend (`--mmio linux`) against tests/shim/klmmio.c,
/// a fake /dev/klausscpu-mmio with a fake clock (LD_PRELOAD): KLMMIO_WAIT
/// in pieces of at most an hour, EINTR retried for the time left, a
/// timeout that ends early, ENOTTY polled from then on (one WAIT call in
/// all), EPERM polled each time, and EINVAL a panic.
fn linux_backend() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/shim");
    std::fs::create_dir_all(&dir).unwrap();
    let root = crate::repo().join("tests/shim");
    let clang = std::env::var_os("KLC_CLANG").unwrap_or_else(|| "clang".into());
    let so = dir.join("klmmio.so");
    let o = Command::new(&clang).args(["-shared", "-fPIC", "-O1", "-o"]).arg(&so).arg(root.join("klmmio.c")).arg("-ldl").output().map_err(|e| format!("can't run clang: {e}"))?;
    if !o.status.success() {
        return Err(format!("the shim didn't build:\n{}", show(&o.stderr)));
    }
    let exe = dir.join("linux_wait");
    let b = klc(&["build", root.join("linux_wait.kl").to_str().unwrap(), "--target", "x86_64-linux", "--mmio", "linux", "-o", exe.to_str().unwrap()]);
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    // mode, exit status, stdout, how many WAIT calls (None: at least 7).
    let cases: [(&str, i32, &str, Option<u64>); 6] = [
        ("normal", 0, "7 8 9 1\n", Some(6)),
        ("eintr", 0, "7 8 9 1\n", None),
        ("early", 0, "7 8 9 1\n", None),
        ("enotty", 0, "7 8 9 1\n", Some(1)),
        ("eperm", 0, "7 8 9 1\n", Some(4)),
        ("einval", 101, "", Some(1)),
    ];
    for (mode, code, out, waits) in cases {
        let mut c = Command::new(&exe);
        c.env("LD_PRELOAD", &so).env("SHIM_MODE", mode).env("SHIM_CHANGE_MS", "8000000");
        let r = output_within(&mut c, std::time::Duration::from_secs(20))?;
        let err = show(&r.stderr);
        let n: Option<u64> = err.split("waits=").nth(1).and_then(|x| x.split_whitespace().next()).and_then(|x| x.parse().ok());
        let waits_ok = match (waits, n) {
            (Some(w), Some(n)) => w == n,
            (None, Some(n)) => n >= 7,
            _ => false,
        };
        if r.status.code() != Some(code) || show(&r.stdout) != out || !waits_ok || (mode == "einval" && !err.contains("can't wait for Board.switches (0xf0040008): /dev/klausscpu-mmio: invalid argument")) {
            return Err(format!("SHIM_MODE={mode}: status {:?}, stdout {:?}, stderr:\n{err}", r.status.code(), show(&r.stdout)));
        }
    }
    Ok(())
}

/// tests/checked/paths.kl: each of its cases (picked by the switches)
/// reads or writes freed memory, or a dead frame, along one of the code
/// generator's paths; each must panic with its `// case N:` message on the
/// line marked `<N>`. On this machine (the mock's switches), and with `bare` on
/// the klausscc emulator.
fn checked_paths(opt: &str, bare: bool) -> Result<(), String> {
    let root = crate::repo().join("tests");
    let src = std::fs::read_to_string(root.join("checked/paths.kl")).unwrap();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/checked");
    std::fs::create_dir_all(&dir).unwrap();
    let target = if bare { "klausscpu-none" } else { HOST_TARGET };
    let exe = dir.join(format!("paths{opt}-{target}"));
    let b = Command::new(KLC)
        .current_dir(&root)
        .args(["build", "checked/paths.kl", "--target", target, "--checked", opt, "-o", exe.to_str().unwrap()])
        .output()
        .expect("can't run klc");
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let mut problems = Vec::new();
    // Its `// warning:` lines: substrings of klc's warnings.
    let warnings = show(&b.stderr);
    for w in src.lines().filter_map(|l| l.strip_prefix("// warning: ")) {
        if !warnings.contains(w) {
            problems.push(format!("the warnings lack {w:?}; they were:\n{warnings}"));
        }
    }
    let cases: Vec<(String, String)> = src
        .lines()
        .filter_map(|l| l.strip_prefix("// case "))
        .filter_map(|l| l.split_once(": "))
        .map(|(n, m)| (n.to_string(), m.to_string()))
        .collect();
    if cases.len() < 20 {
        return Err("tests/checked/paths.kl has too few `// case N:` lines".into());
    }
    for (n, msg) in &cases {
        // The status (bare metal: 101 if the UART says `panic at`), stdout
        // and stderr (bare metal: both are the UART).
        let (status, out, err) = if bare {
            let r = Command::new(klausscc())
                .arg("-i")
                .arg(&exe)
                .args(["--emulate", "--max-instructions", "200000000", "--switches", n])
                .output()
                .map_err(|e| format!("can't run klausscc: {e}"))?;
            let all = show(&r.stdout);
            let uart = all
                .split_once("--- Captured UART output ---\n")
                .and_then(|(_, rest)| rest.rsplit_once("--- end UART ---"))
                .map(|(u, _)| u.replace("\r\n", "\n"))
                .unwrap_or_default();
            let panicked = uart.contains("panic at ");
            // A panic may follow output on the same line (stdout and stderr
            // are both the UART).
            let err = uart.lines().filter_map(|l| l.find("panic at ").map(|i| format!("{}\n", &l[i..]))).collect::<String>();
            let out = uart.lines().filter(|l| !l.contains("panic at ") && !l.starts_with("leak check:")).map(|l| format!("{l}\n")).collect::<String>();
            (Some(if panicked { 101 } else { 0 }), out, err)
        } else {
            let mut cmd = Command::new(&exe);
            cmd.env("KL_MMIO_LOG", dir.join("paths.mmio")).env("KL_MMIO_MOCK", format!("0xf0040008={n}"));
            let r = output_within(&mut cmd, RUN_TIMEOUT)?;
            (r.status.code(), show(&r.stdout), show(&r.stderr))
        };
        if msg == "none" {
            if status != Some(0) || out != "no panic\n" {
                problems.push(format!("case {n}: status {status:?}, stdout {out:?}, stderr:\n{err}"));
            }
            continue;
        }
        let Some(line) = src.lines().position(|l| l.contains(&format!("// <{n}>"))) else {
            problems.push(format!("case {n}: no line is marked <{n}>"));
            continue;
        };
        let want = format!("panic at checked/paths.kl:{}:", line + 1);
        let first = err.lines().next().unwrap_or("");
        if status != Some(101) || !first.starts_with(&want) || !first.ends_with(&format!(": {msg}")) {
            problems.push(format!("case {n}: expected `{want}COL: {msg}` (status 101), got status {status:?}:\n{err}"));
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// `klc dump-ast` (hidden; self-hosting SH1): its three forms run and print
/// their first lines (only the stable ones, so an AST change doesn't break
/// this), and an unreadable file is an error.
fn dump_ast_cli() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/dump-ast");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.kl"), "use os;\nfn main() { let x = 1 }\n").unwrap();
    let t = dir.join("t.kl");
    let t = t.to_str().unwrap();
    let o = klc(&["dump-ast", "--tokens", t]);
    let out = show(&o.stdout);
    if !o.status.success() || !out.starts_with(&format!("file {t}\ntok Token {{ tok: Ident(\"use\")")) || !out.contains("\ndiagnostics\n") {
        return Err(format!("--tokens: {out}"));
    }
    let o = klc(&["dump-ast", t]);
    let out = show(&o.stdout);
    if !o.status.success() || !out.contains("\nitem Fn(FnDecl { name: Ident { name: \"main\"") || !out.contains("\nuse Use { name: Ident { name: \"os\"") || !out.contains("error: expected `;`, found `}`") {
        return Err(format!("plain: {out}"));
    }
    let o = klc(&["dump-ast", "--modules", "--digest-builtin", t]);
    let out = show(&o.stdout);
    if !o.status.success() || !out.contains("\nmodule 0 ModInfo { name: \"t\"") || !out.contains("path: \"lib/os.kl\"") || !out.contains("\ndigest ") || !out.contains("\nregions ") {
        return Err(format!("--modules: {out}"));
    }
    let o = klc(&["dump-ast", dir.join("missing.kl").to_str().unwrap()]);
    if o.status.code() != Some(1) || !show(&o.stdout).starts_with("error: klc: can't read ") {
        return Err(format!("a missing file: {}", show(&o.stdout)));
    }
    Ok(())
}

/// klk's bridge guards (SH6s-3's review, MAJOR 2; SELF_HOSTING_PLAN §79.6): a state only a klk
/// bug makes stops `klc build`, `klc test` and `klc check` with an internal error, exit 70 (which
/// says "internal error in klc" since P9, §125). No program is known to reach one, so the hidden `KLK_BRIDGE_FAULT=REASON` makes the
/// bridge report REASON as a guard would. (The editor: tests/lsp `bridge_fault`.)
fn bridge_fault() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/bridge-fault");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let prog = dir.join("p.kl");
    std::fs::write(&prog, "fn main() {\n    print(1, \"\\n\");\n}\n\ntest fn t() {\n    assert(1 + 1 == 2);\n}\n").unwrap();
    let p = prog.to_str().unwrap();
    let exe = dir.join("p");
    let e = exe.to_str().unwrap();
    // (Without the fault the program builds, checks and passes its test.)
    for args in [vec!["build", p, "--target", HOST_TARGET, "-o", e], vec!["check", p, "--target", HOST_TARGET], vec!["test", p]] {
        let o = Command::new(KLC).args(&args).current_dir(&dir).env_remove("KLK_BRIDGE_FAULT").output().expect("can't run klc");
        if !o.status.success() {
            return Err(format!("{args:?} without the fault: {:?}\n{}", o.status.code(), show(&o.stderr)));
        }
    }
    for (reason, args) in [
        ("error-type", vec!["build", p, "--target", HOST_TARGET, "-o", e]),
        ("unchecked-function", vec!["check", p, "--target", "x86_64-linux"]),
        ("test-missing", vec!["test", p]),
    ] {
        let o = Command::new(KLC).args(&args).current_dir(&dir).env("KLK_BRIDGE_FAULT", reason).output().expect("can't run klc");
        let want = format!("error: internal error in klc: bridge {reason} (please report this)\n");
        if o.status.code() != Some(70) || show(&o.stderr) != want {
            return Err(format!("{args:?} with KLK_BRIDGE_FAULT={reason}: status {:?}, stderr\n{}\nwanted 70 and\n{want}", o.status.code(), show(&o.stderr)));
        }
    }
    Ok(())
}

/// `klc build|run prog.kl FILE.c... -l NAME` (milestone F): the C files
/// are compiled and linked, `-l` links a library (both spellings), and
/// the mistakes are reported: a missing C file, one that doesn't compile,
/// an unknown library, `-l` without a name, two Kl files. `--emit-ll`
/// leaves C files out.
fn c_files_cli() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/c-cli");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let w = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    w("main.kl", "extern fn twice(x: i64) -> i64;\nextern fn labs(x: i64) -> i64;\nfn main() -> i32 { unsafe { print(twice(21), \" \", labs(-5), \"\\n\"); } 3 }\n");
    w("twice.c", "#include <stdint.h>\nint64_t twice(int64_t x) { return 2 * x; }\n");
    w("bad.c", "int broken( { return 0; }\n");
    w("other.kl", "fn main() {}\n");
    let klc = |args: &[&str]| Command::new(KLC).current_dir(&dir).args(args).output().expect("can't run klc");
    let expect = |o: &Output, code: i32, text: &str, what: &str| -> Result<(), String> {
        let all = show(&o.stdout) + &show(&o.stderr);
        if o.status.code() != Some(code) || !all.contains(text) {
            return Err(format!("{what}: expected status {code} and `{text}`, got {:?}:\n{all}", o.status.code()));
        }
        Ok(())
    };
    // `klc run` with a C file and libraries in both spellings, in any order.
    let o = klc(&["run", "main.kl", "-l", "c", "twice.c", "-lc"]);
    expect(&o, 3, "42 5\n", "klc run main.kl twice.c -l c -lc")?;
    let o = klc(&["build", "main.kl", "twice.c", "--target", HOST_TARGET, "-o", "prog"]);
    if !o.status.success() || !dir.join("prog").exists() {
        return Err(format!("klc build main.kl twice.c failed:\n{}", show(&o.stderr)));
    }
    let o = klc(&["build", "main.kl", "--target", HOST_TARGET, "-o", "prog"]);
    expect(&o, 1, "twice", "a C function without its C file (the linker's error)")?;
    let o = klc(&["build", "main.kl", "missing.c", "--target", HOST_TARGET, "-o", "prog"]);
    expect(&o, 1, "klc: can't find the C file missing.c", "a missing C file")?;
    let o = klc(&["build", "main.kl", "twice.c", "bad.c", "--target", HOST_TARGET, "-o", "prog"]);
    expect(&o, 1, "bad.c:1:", "a C file that doesn't compile (clang's message)")?;
    let o = klc(&["build", "main.kl", "twice.c", "-l", "kl_no_such_library", "--target", HOST_TARGET, "-o", "prog"]);
    expect(&o, 1, "kl_no_such_library", "an unknown library")?;
    let o = klc(&["build", "main.kl", "twice.c", "-l"]);
    expect(&o, 2, "-l needs a library name", "-l without a name")?;
    let o = klc(&["build", "main.kl", "other.kl"]);
    expect(&o, 2, "more than one Kl file", "two Kl files")?;
    // The IR doesn't need the C files: they aren't compiled (nor looked for).
    let o = klc(&["build", "main.kl", "missing.c", "-l", "m", "--emit-ll", "-o", "-"]);
    expect(&o, 0, "declare i64 @twice(i64)", "--emit-ll with a C file")?;
    Ok(())
}

/// `klc build --lib X.kl X.c` beside the C helper's own `X.h` (the review
/// of Q2, m3): klc doesn't replace a header it didn't write, and says so
/// before building anything; with `-o` elsewhere it builds, and it
/// replaces its own header on the next build.
fn lib_header_cli() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/lib-header");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let w = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    let users = "#define SENSOR_SCALE 21\nint raw_read(void);\n";
    w("sensor.kl", "extern fn raw_read() -> i32;\nexport fn sensor_value() -> i32 {\n    let v = unsafe { raw_read() };\n    v * 2\n}\n");
    w("sensor.c", "#include \"sensor.h\"\nint raw_read(void) { return SENSOR_SCALE; }\n");
    w("sensor.h", users);
    let klc = |args: &[&str]| Command::new(KLC).current_dir(&dir).args(args).output().expect("can't run klc");
    let o = klc(&["build", "--lib", "sensor.kl", "sensor.c", "--target", HOST_TARGET]);
    let err = show(&o.stderr);
    if o.status.code() != Some(1) || !err.contains("sensor.h is there and klc didn't write it") {
        return Err(format!("expected a refusal to replace sensor.h, got {:?}:\n{err}", o.status.code()));
    }
    if std::fs::read_to_string(dir.join("sensor.h")).unwrap() != users || dir.join("libsensor.a").exists() {
        return Err("the refused build wrote sensor.h or libsensor.a".into());
    }
    for k in 0..2 {
        let o = klc(&["build", "--lib", "sensor.kl", "sensor.c", "--target", HOST_TARGET, "-o", "out/libsensor.a"]);
        let h = std::fs::read_to_string(dir.join("out/sensor.h")).unwrap_or_default();
        if !o.status.success() || !h.contains("int32_t sensor_value(void);") {
            return Err(format!("build {} with -o out/libsensor.a: {:?}\n{}\n{h}", k + 1, o.status.code(), show(&o.stderr)));
        }
    }
    Ok(())
}

/// README.md's programs (its code blocks with a `fn main`) compile: for
/// x86_64-linux, or for klausscpu-none when they have an `interrupt`
/// handler. Blocks showing two files side by side (a first line `// a.kl
/// ... // b.c`) are illustrations, not programs, and are skipped. (The
/// review of Q2 found README's hardware example not compiling.)
fn readme_programs() -> Result<(), String> {
    let root = crate::repo();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/readme");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = std::fs::read_to_string(root.join("README.md")).unwrap();
    let (mut blocks, mut cur, mut start) = (Vec::new(), None::<Vec<&str>>, 0);
    for (i, line) in text.lines().enumerate() {
        if line.starts_with("```") {
            match cur.take() {
                Some(b) => blocks.push((start, b.join("\n"))),
                None => {
                    cur = Some(Vec::new());
                    start = i + 2;
                }
            }
        } else if let Some(b) = cur.as_mut() {
            b.push(line);
        }
    }
    let mut problems = Vec::new();
    let mut n = 0;
    for (line, src) in blocks {
        let first = src.lines().next().unwrap_or("");
        if !src.contains("fn main") || (first.starts_with("// ") && first[3..].contains("// ")) {
            continue;
        }
        n += 1;
        let path = dir.join(format!("readme_{line}.kl"));
        std::fs::write(&path, src.clone() + "\n").unwrap();
        let target = if src.contains("\ninterrupt ") { "klausscpu-none" } else { "x86_64-linux" };
        let o = klc(&["build", path.to_str().unwrap(), "--target", target, "--emit-ll", "-o", "-"]);
        if !o.status.success() {
            problems.push(format!("README.md:{line} ({target}):\n{}", show(&o.stderr)));
        }
    }
    if n < 10 {
        problems.push(format!("only {n} programs found in README.md"));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// Every C library function klc's runtime calls (the undefined symbols of
/// runtime/klrt.c's object, in every configuration klc builds it: hosted
/// with the mock and the Linux driver, checked or not, for x86_64 and
/// KlaussCPU, and bare metal) is a name `export fn` can't take (cabi.rs
/// `RUNTIME_LIBC`; the review of F found `export fn malloc` replacing the
/// runtime's). Needs klausscpu-llvm's llvm-nm.
fn runtime_symbols_reserved() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests/rt-syms");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let klrt = crate::repo().join("runtime/klrt.c");
    let bin = debug::llvm_bin();
    // An object's undefined symbols by their C names. (On a Mac Apple's nm lists them, and each
    // has a `_` before its C name, and some a variant after it: `_realpath$DARWIN_EXTSN`.)
    let undefined = |obj: &Path| -> Result<Vec<String>, String> {
        let mac = cfg!(target_os = "macos");
        let nm = if mac { PathBuf::from("nm") } else { bin.join("llvm-nm") };
        let o = Command::new(&nm).arg(if mac { "-u" } else { "--undefined-only" }).arg(obj).output().map_err(|e| format!("can't run {}: {e}", nm.display()))?;
        Ok(show(&o.stdout).lines().filter_map(|l| l.split_whitespace().last()).map(|s| if mac { s.strip_prefix('_').unwrap_or(s).split('$').next().unwrap() } else { s }.to_string()).collect())
    };
    let rt = sibling("klausscpu-runtime");
    let hosted = [vec!["-DKL_MMIO_MOCK"], vec!["-DKL_MMIO_LINUX"], vec!["-DKL_MMIO_MOCK", "-DKL_LEAK_CHECK", "-DKL_CHECKED"], vec!["-DKL_MMIO_LINUX", "-DKL_LEAK_CHECK", "-DKL_CHECKED"]];
    let mut builds: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for d in &hosted {
        let mut flags: Vec<String> = d.iter().map(|x| x.to_string()).collect();
        builds.push((PathBuf::from("clang"), flags.clone()));
        if rt.join("linux-ws/dyn/sysroot").exists() {
            flags.extend(["--target=klausscpu-unknown-linux-musl".to_string(), format!("--sysroot={}", rt.join("linux-ws/dyn/sysroot").display())]);
            builds.push((bin.join("clang"), flags));
        }
    }
    if rt.join("picolibc-install/include").exists() {
        for extra in [vec![], vec!["-DKL_LEAK_CHECK", "-DKL_CHECKED"]] {
            let mut flags: Vec<String> = ["-target", "klausscpu-unknown-elf", "-nostdlib", "-D__IEEE_LITTLE_ENDIAN", "-D_LDBL_EQ_DBL", "-DKL_BAREMETAL"].iter().map(|x| x.to_string()).collect();
            flags.extend(["-isystem".to_string(), rt.join("picolibc-install/include").display().to_string(), "-I".to_string(), rt.display().to_string()]);
            flags.extend(extra.iter().map(|x| x.to_string()));
            builds.push((bin.join("clang"), flags));
        }
    }
    let mut syms: Vec<String> = Vec::new();
    for (k, (cc, flags)) in builds.iter().enumerate() {
        let obj = dir.join(format!("klrt{k}.o"));
        let o = Command::new(cc).args(flags).arg("-O2").arg("-c").arg(&klrt).arg("-o").arg(&obj).output().map_err(|e| format!("can't run {}: {e}", cc.display()))?;
        if !o.status.success() {
            return Err(format!("{} {flags:?} klrt.c failed:\n{}", cc.display(), show(&o.stderr)));
        }
        for s in undefined(&obj)? {
            if !syms.contains(&s) {
                syms.push(s);
            }
        }
    }
    if syms.len() < 10 {
        return Err(format!("too few undefined symbols in klrt.o: {syms:?}"));
    }
    let prog: String = syms.iter().map(|s| format!("export fn {s}() {{}}\n")).collect::<String>() + "fn main() {}\n";
    let f = dir.join("exports.kl");
    std::fs::write(&f, prog).unwrap();
    let o = klc(&["build", f.to_str().unwrap(), "--emit-ll", "-o", "-", "--target", HOST_TARGET]);
    let err = show(&o.stderr);
    let missed: Vec<&String> = syms.iter().filter(|s| !err.contains(&format!("error: `{s}` is"))).collect();
    if o.status.code() != Some(1) || !missed.is_empty() {
        return Err(format!("export fns of the runtime's C library functions {missed:?} aren't rejected:\n{err}"));
    }
    // SH0: the names klrt.c calls only with -DKL_PROCESS (a program that loads `process`) are
    // refused as exports in such a program (`PROCESS_LIBC`) and accepted in any other.
    {
        let obj = dir.join("klrt-proc.o");
        let o = Command::new("clang").args(["-DKL_MMIO_MOCK", "-DKL_PROCESS", "-O2", "-c"]).arg(&klrt).arg("-o").arg(&obj).output().map_err(|e| format!("can't run clang: {e}"))?;
        if !o.status.success() {
            return Err(format!("klrt.c -DKL_PROCESS failed:\n{}", show(&o.stderr)));
        }
        let extra: Vec<String> = undefined(&obj)?.into_iter().filter(|s| !syms.contains(s)).collect();
        if extra.len() < 10 {
            return Err(format!("too few process symbols: {extra:?}"));
        }
        let body: String = extra.iter().map(|s| format!("export fn {s}() {{}}\n")).collect::<String>() + "fn main() {}\n";
        // SH6a: the same in a program that loads `fs` or `child` (the runtime's helpers are shared).
        for lib in ["process", "fs", "child"] {
            let f = dir.join(format!("exports-{lib}.kl"));
            std::fs::write(&f, format!("use {lib};\n{body}")).unwrap();
            let o = klc(&["build", f.to_str().unwrap(), "--emit-ll", "-o", "-", "--target", HOST_TARGET]);
            let err = show(&o.stderr);
            let missed: Vec<&String> = extra.iter().filter(|s| !err.contains(&format!("error: `{s}` is"))).collect();
            if o.status.code() != Some(1) || !missed.is_empty() {
                return Err(format!("export fns of the process helpers' C names {missed:?} aren't rejected in a program that uses `{lib}`:\n{err}"));
            }
            // The review of SH6a (n4): the message names the module the program uses.
            if !err.contains(&format!("in a program that loads `{lib}`")) || err.contains("in a program that loads `process`") != (lib == "process") {
                return Err(format!("the refusal doesn't name `{lib}`, the module the program uses:\n{err}"));
            }
        }
        let f = dir.join("exports-noproc.kl");
        std::fs::write(&f, &body).unwrap();
        let o = klc(&["build", f.to_str().unwrap(), "--emit-ll", "-o", "-", "--target", HOST_TARGET]);
        if !o.status.success() {
            return Err(format!("the process helpers' C names must be free in a program that doesn't use `process`:\n{}", show(&o.stderr)));
        }
    }
    // The names klrt.c calls on macOS only (its `__APPLE__` parts; `nm -u` of its object there,
    // SELF_HOSTING_PLAN §152.2) are refused as exports at arm64-macos, the second list only in a
    // program that loads the process family, and free at x86_64-linux, with
    // the family too (but for the two names lib/process.kl declares itself).
    {
        let always = ["__error", "__exp10", "__stack_chk_fail", "__stack_chk_guard", "__stderrp", "__stdoutp", "_tlv_bootstrap", "bzero", "getpid", "memset_pattern16", "mmap", "pthread_main_np", "pthread_threadid_np", "read"];
        let process = ["__chkstk_darwin", "_NSGetExecutablePath", "getppid", "kevent", "kqueue", "pthread_create", "pthread_detach", "pthread_sigmask", "realpath"];
        let body: String = always.iter().chain(&process).map(|s| format!("export fn {s}() {{}}\n")).collect::<String>() + "fn main() {}\n";
        let f = dir.join("exports-macos.kl");
        for (lib, target) in [("", "arm64-macos"), ("process", "arm64-macos"), ("fs", "arm64-macos"), ("child", "arm64-macos"), ("", "x86_64-linux"), ("process", "x86_64-linux")] {
            let head = if lib.is_empty() { String::new() } else { format!("use {lib};\n") };
            // (lib/process.kl declares these two `extern`, so no program that uses it can export them.)
            let body = if target == "x86_64-linux" && lib == "process" { body.replace("export fn read() {}\n", "").replace("export fn realpath() {}\n", "") } else { body.clone() };
            std::fs::write(&f, head + &body).unwrap();
            let o = klc(&["build", f.to_str().unwrap(), "--emit-ll", "-o", "-", "--target", target]);
            let err = show(&o.stderr);
            let mac = target == "arm64-macos";
            let wrong: Vec<&&str> = always.iter().filter(|s| err.contains(&format!("error: `{s}` is")) != mac).chain(process.iter().filter(|s| err.contains(&format!("error: `{s}` is")) != (mac && !lib.is_empty()))).collect();
            if o.status.success() == mac || !wrong.is_empty() {
                return Err(format!("export fns of macOS's C names at {target}, `use {lib}`: {wrong:?} not as they should be:\n{err}"));
            }
        }
    }
    // Milestone N's review: the functions klc's f64 code calls (libm's,
    // and compiler-rt's soft float on KlaussCPU), the undefined symbols of
    // f64 programs' objects at -O0 and -O2, can't be exported either.
    let root = crate::repo();
    // (And a program of fills and of 10.0's `powf`, of which Apple's clang makes calls of its own:
    // `memset_pattern16`, `__exp10`.)
    let fills = dir.join("fills.kl");
    let fill = |t: &str, v: &str| format!("fn fill_{t}(a: []{t}) {{ for i in 0..a.len {{ a[i] = {v}; }} }}\nexport fn use_{t}(p: *raw {t}, n: i64) {{ fill_{t}(unsafe {{ p[..n] as []{t} }}); }}\n");
    let text = "struct Pair { a: i64, b: i64 }\n".to_string() + &fill("i16", "291") + &fill("i32", "19088743") + &fill("i64", "81985529216486895") + &fill("f64", "1.5") + &fill("Pair", "Pair { a: 7, b: 9 }")
        + "export fn ten(x: f64) -> f64 { let t: f64 = 10.0; t.powf(x) }\nfn main() {}\n";
    std::fs::write(&fills, text).unwrap();
    let fills = fills.to_str().unwrap();
    // (And one of comparisons and atomic operations: clang makes `bcmp` of `memcmp(..) == 0`, and
    // KlaussCPU's atomic operations are calls of compiler-rt's `__sync_*`.)
    let made = dir.join("made.kl");
    let mut text = "shared var a1: u8 = 0;\nshared var a2: u16 = 0;\nshared var a4: u32 = 0;\nshared var a8: i64 = 0;\nexport fn same(a: *raw u8, b: *raw u8, n: i64) -> bool { unsafe { a[..n] as []u8 == b[..n] as []u8 } }\nfn main() {\n".to_string();
    for v in ["a1", "a2", "a4", "a8"] {
        for op in ["fetch_add", "fetch_sub", "fetch_and", "fetch_or", "fetch_xor", "fetch_nand", "fetch_min", "fetch_max", "swap"] {
            text += &format!("    {v}.{op}(1);\n");
        }
        text += &format!("    match {v}.compare_exchange(1, 2) {{ _ => {{}} }}\n");
    }
    std::fs::write(&made, text + "}\n").unwrap();
    let made = made.to_str().unwrap();
    let mut fsyms: Vec<String> = Vec::new();
    for prog in [fills, made, "tests/run/float_methods.kl", "tests/run/float_exact.kl", "tests/run/float_basics.kl", "examples/sensor_maths.kl"] {
        for (target, cc, triple) in [(HOST_TARGET, PathBuf::from("clang"), if cfg!(target_os = "macos") { "arm64-apple-macosx14" } else { "x86_64-unknown-linux-gnu" }), ("klausscpu-linux", bin.join("clang"), "klausscpu-unknown-linux-musl"), ("klausscpu-none", bin.join("clang"), "klausscpu-unknown-elf")] {
            if target != HOST_TARGET && !cc.exists() {
                continue;
            }
            let ll = dir.join("f.ll");
            let o = Command::new(KLC).current_dir(root).args(["build", prog, "--target", target, "--emit-ll", "-o"]).arg(&ll).output().expect("can't run klc");
            if !o.status.success() {
                return Err(format!("klc build {prog} --target {target}:\n{}", show(&o.stderr)));
            }
            for opt in ["-O0", "-O1", "-O2", "-O3"] {
                let obj = dir.join("f.o");
                let o = Command::new(&cc).arg(format!("--target={triple}")).args([opt, "-c", "-x", "ir"]).arg(&ll).arg("-o").arg(&obj).output().map_err(|e| format!("can't run {}: {e}", cc.display()))?;
                if !o.status.success() {
                    return Err(format!("{} {prog} {target} {opt}:\n{}", cc.display(), show(&o.stderr)));
                }
                for s in undefined(&obj)? {
                    if !s.starts_with("kl_") && !syms.contains(&s) && !fsyms.contains(&s) {
                        fsyms.push(s);
                    }
                }
            }
        }
    }
    // (`floor` is an instruction on arm64.)
    if !fsyms.iter().any(|s| s == "sin") || !(cfg!(target_os = "macos") || fsyms.iter().any(|s| s == "floor")) {
        return Err(format!("the f64 programs' objects don't call libm: {fsyms:?}"));
    }
    if !cfg!(target_os = "macos") && !fsyms.iter().any(|s| s == "bcmp") || bin.join("clang").exists() && fsyms.iter().filter(|s| s.starts_with("__sync_")).count() < 30 {
        return Err(format!("the program of comparisons and atomics doesn't call bcmp and __sync_*: {fsyms:?}"));
    }
    if cfg!(target_os = "macos") && !["memset_pattern16", "__exp10"].iter().all(|n| fsyms.iter().any(|s| s == n)) {
        return Err(format!("the program of fills doesn't call memset_pattern16 and __exp10: {fsyms:?}"));
    }
    let prog: String = fsyms.iter().map(|s| format!("export fn {s}() {{}}\n")).collect::<String>() + "fn main() {}\n";
    std::fs::write(&f, prog).unwrap();
    let o = klc(&["build", f.to_str().unwrap(), "--emit-ll", "-o", "-", "--target", HOST_TARGET]);
    let err = show(&o.stderr);
    let missed: Vec<&String> = fsyms.iter().filter(|s| !err.contains(&format!("error: `{s}` is"))).collect();
    if o.status.code() != Some(1) || !missed.is_empty() {
        return Err(format!("export fns of the functions clang calls for klc's code {missed:?} aren't rejected:\n{err}"));
    }
    Ok(())
}

/// The 64-bit FNV-1a hash of `b` (stable, unlike std's hashers).
fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |h, &c| (h ^ c as u64).wrapping_mul(0x100000001b3))
}

/// The IR of every program in tests/run, tests/hw and examples, for each
/// target, without --checked, must hash to what tests/ir.sums recorded:
/// checked builds may not change ordinary ones. A program missing from
/// the file is only noted. After an intended change of the generated
/// code, `KL_BLESS_IR=1 cargo test --release --manifest-path tests/Cargo.toml -- ir.sums` rewrites the file.
fn ir_unchanged() -> Result<(), String> {
    let root = crate::repo();
    let sums_path = root.join("tests/ir.sums");
    let bless = std::env::var_os("KL_BLESS_IR").is_some();
    let old = std::fs::read_to_string(&sums_path).unwrap_or_default();
    let recorded: std::collections::HashMap<String, String> =
        old.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(' ')).map(|(h, k)| (k.to_string(), h.to_string())).collect();
    let mut files = Vec::new();
    for dir in ["tests/run", "tests/hw", "examples"] {
        files.extend(kl_files(&root.join(dir), &None).into_iter().map(|p| format!("{dir}/{}", file_name(&p))));
    }
    let mut lines = vec!["# FNV-1a hashes of klc's IR without --checked (tests/suite.rs ir_unchanged)".to_string()];
    let mut problems = Vec::new();
    for f in &files {
        let e = parse_expect(&std::fs::read_to_string(root.join(f)).unwrap());
        let mut flags: Vec<String> = e.flags.iter().cloned().filter(|x| x != "--leak-check").collect();
        // A library for C (milestone Q2): its IR.
        if e.c_main.is_some() {
            flags.push("--lib".into());
        }
        if flags.iter().any(|x| x == "--checked") {
            continue; // only ordinary builds are recorded
        }
        for target in ["x86_64-linux", "klausscpu-linux", "klausscpu-none"] {
            let mut args: Vec<&str> = vec!["build", f, "--target", target, "--emit-ll", "-o", "-"];
            args.extend(flags.iter().map(String::as_str));
            let o = Command::new(KLC).current_dir(root).args(&args).envs(e.klc_env.iter().map(|(k, v)| (k, v))).output().expect("can't run klc");
            if !o.status.success() {
                continue; // not for this target (an `interrupt` under Linux, say)
            }
            let ll = show(&o.stdout);
            let key = format!("{target} {f}");
            let checked_only = ["@kl.rt.check", "@llvm.stacksave", "@kl_free_at", "@kl_check_slow"];
            if checked_only.iter().any(|c| ll.contains(c)) {
                problems.push(format!("{key}: the IR has checked-build code without --checked"));
            }
            let h = format!("{:016x}", fnv1a(ll.as_bytes()));
            match recorded.get(&key) {
                Some(r) if *r != h && !bless => problems.push(format!("{key}: the IR changed")),
                _ => {}
            }
            lines.push(format!("{h} {key}"));
        }
    }
    if bless {
        std::fs::write(&sums_path, lines.join("\n") + "\n").map_err(|e| format!("can't write {}: {e}", sums_path.display()))?;
        return Ok(());
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("{}\n(if the change is intended: KL_BLESS_IR=1 cargo test --release --manifest-path tests/Cargo.toml -- ir.sums)", problems.join("\n")))
    }
}

/// `klc test` (milestone P) on the samples in tests/klctest, run there so
/// that the locations it prints are relative: its output and exit status.
fn klc_test_cli(baremetal: bool) -> Result<(), String> {
    let dir = crate::repo().join("tests/klctest");
    let run = |sub: &str, args: &[&str]| -> (String, String, Option<i32>) {
        let o = Command::new(KLC).arg("test").args(args).current_dir(dir.join(sub)).stdin(std::process::Stdio::null()).output().expect("klc runs");
        (show(&o.stdout), show(&o.stderr), o.status.code())
    };
    let problems = std::cell::RefCell::new(Vec::new());
    let expect = |what: &str, got: (String, String, Option<i32>), out: &str, code: i32| {
        if got.0 != out || got.2 != Some(code) {
            problems.borrow_mut().push(format!("{what}: expected status {code} and\n{out}--- got status {:?} and\n{}--- stderr\n{}", got.2, got.0, got.1));
        }
    };
    // A program's tests and its module's; `main` isn't run; the tests of
    // klc's library `text`, which it uses, aren't either.
    let all = "ok    doubles\nok    parses\nok    shapes.area_of_a_square\nok    shapes.area_of_nothing\n4 passed, 0 failed\n";
    expect("modules/main.kl", run("modules", &["main.kl"]), all, 0);
    expect("modules/main.kl -O0 -g --checked", run("modules", &["main.kl", "-O0", "-g", "--checked"]), all, 0);
    expect("--filter", run("modules", &["main.kl", "--filter", "area"]), "ok    shapes.area_of_a_square\nok    shapes.area_of_nothing\n2 passed, 0 failed\n", 0);
    expect("--filter matching nothing", run("modules", &["main.kl", "--filter", "nope"]), "no test matches: no test's name contains `nope` (of 4)\n0 passed, 0 failed\n", 1);
    expect("--filter --exact", run("modules", &["main.kl", "--filter", "doubles", "--exact"]), "ok    doubles\n1 passed, 0 failed\n", 0);
    expect("--filter --exact, a part of a name", run("modules", &["main.kl", "--filter", "double", "--exact"]), "no test matches: no test's name is `double` (of 4)\n0 passed, 0 failed\n", 1);
    // Modules in folders (SELF_HOSTING_PLAN §149): their tests' names, and a program of tests in a
    // folder of its own, using the others by `super.`.
    let square = "geo/shapes.kl:12:5: assertion failed: left == right)\n        left: 9\n       right: 8\n";
    expect("folders/main.kl", run("folders", &["main.kl"]), &format!("ok    whole\nok    geo.shapes.squares\nFAIL  geo.shapes.panics_here ({square}2 passed, 1 failed\n"), 1);
    expect("folders/main.kl --filter", run("folders", &["main.kl", "--filter", "geo.shapes.sq"]), "ok    geo.shapes.squares\n1 passed, 0 failed\n", 0);
    expect(
        "folders/tests/t.kl",
        run("folders", &["tests/t.kl"]),
        &format!("ok    from_below\nok    super.geo.shapes.squares\nFAIL  super.geo.shapes.panics_here ({square}ok    more.more_is_four\n3 passed, 1 failed\n"),
        1,
    );
    // Every way to fail: a panic, `assert_eq`, an `Err`, an exit status,
    // the time limit; and the arguments after `--`.
    let failing = "\
ok    passes
FAIL  unequal (failing.kl:17:5: assertion failed: left == right)
        left: Some(\"a\")
       right: None
      --- output
      about to compare
FAIL  returns_err (failing.kl:20:9: the test returned Err(NotFound))
FAIL  panics (failing.kl:27:5: gave up)
      --- output
      a message first
FAIL  exits (failing.kl:30:9: the test exited before finishing (status 3))
FAIL  spins (failing.kl:34:9: timed out after 0.5 s)
ok    sees_arguments
2 passed, 5 failed
";
    expect("failing.kl", run(".", &["failing.kl", "--timeout", "0.5", "--", "one", "two words"]), failing, 1);
    expect(
        "failing.kl without the arguments",
        run(".", &["failing.kl", "--filter", "sees_"]),
        "FAIL  sees_arguments (failing.kl:43:5: assertion failed: left == right)\n        left: 1\n       right: 3\n0 passed, 1 failed\n",
        1,
    );
    expect(
        "checked.kl --checked",
        run(".", &["checked.kl", "--checked"]),
        "FAIL  use_after_free (checked.kl:8:20: use after free)\n      --- output\n      leak check: 0 allocations outstanding (1 allocated, 1 freed)\nok    fine\nFAIL  leaks (checked.kl:18:9: leak check: 1 allocations outstanding (1 allocated, 0 freed))\n      --- output\n      leak check: 1 allocations outstanding (1 allocated, 0 freed)\n1 passed, 2 failed\n",
        1,
    );
    // Without --leak-check or --checked a leak isn't looked for.
    expect("checked.kl, plain", run(".", &["checked.kl", "--filter", "leaks"]), "ok    leaks\n1 passed, 0 failed\n", 0);
    // Each test is the one its index names; a printed "panic at" is just
    // text (milestone P's review).
    let select = "FAIL  one (select.kl:5:5: one ran)\nFAIL  two (select.kl:9:5: two ran)\nFAIL  three (select.kl:13:5: three ran)\nok    prints_a_fake_panic\n1 passed, 3 failed\n";
    expect("select.kl", run(".", &["select.kl"]), select, 1);
    // A test passes only if it reaches its end (the review's M2).
    expect(
        "exits.kl",
        run(".", &["exits.kl"]),
        "FAIL  exits_with_0 (exits.kl:9:9: the test exited before finishing (status 0))\nFAIL  exits_with_3 (exits.kl:14:9: the test exited before finishing (status 3))\nok    finishes\nFAIL  opens (exits.kl:22:9: the test returned Err(No such file or directory))\n1 passed, 3 failed\n",
        1,
    );
    // Tests on the mock (the library `mock`, §166): its clock, and what stops a test; the same each
    // time; skipped where the registers are real.
    let names = ["handlers_run_on_the_clock", "at_one_moment_in_order", "a_register_and_a_field", "changes_to_come", "a_closure_gives_the_next", "a_closure_owns_its_text", "every_wait_follows_it", "the_serial_line", "too_much_typed", "a_test_without_the_mock"];
    let calls: String = names.iter().map(|n| format!("ok    {n}\n")).collect::<String>() + "10 passed, 0 failed\n";
    for flags in [&["mock_calls.kl"][..], &["mock_calls.kl", "-O0", "-g", "--checked"], &["mock_calls.kl", "-O3"]] {
        expect(&flags.join(" "), run(".", flags), &calls, 0);
    }
    expect(
        "mock_failing.kl",
        run(".", &["mock_failing.kl", "--timeout", "2"]),
        "\
FAIL  sets_the_clock (mock_failing.kl:6:5: `Timer.clock_ms` can't be set: it follows the mock's clock (`mock.run_for`))
FAIL  negative (mock_failing.kl:11:18: a time can't be negative)
FAIL  waits_in_the_closure (mock_failing.kl:16:17: a closure given to `mock.after` can't wait: it plays the world outside the program, and the clock stands still for it)
FAIL  writes_in_the_closure (mock_failing.kl:22:25: a closure given to `mock.after` can't write `Board.leds`: it plays the world outside the program; `mock.set` changes what the program reads)
FAIL  passes_in_critical (mock_failing.kl:28:9: `mock.run_for` can't be called in `critical` or a handler)
FAIL  polls_for_ever (mock_failing.kl:32:9: timed out after 2 s; on the mock, time passes only as the code uses a register or waits)
0 passed, 6 failed
",
        1,
    );
    // KL_MMIO_MOCK's values come first; the access log, only in a file, is the same each time.
    let log = |n: i32| -> String {
        let f = std::env::temp_dir().join(format!("kl-mock-env-{}-{n}.log", std::process::id()));
        let o = Command::new(KLC).args(["test", "mock_env.kl"]).current_dir(&dir).env("KL_MMIO_MOCK", "0xf0040008=7,0xf0040008@2=9,uart=6869").env("KL_MMIO_LOG", &f).output().expect("klc runs");
        expect("mock_env.kl", (show(&o.stdout), show(&o.stderr), o.status.code()), "ok    the_script_first\n1 passed, 0 failed\n", 0);
        let s = std::fs::read_to_string(&f).unwrap_or_default();
        let _ = std::fs::remove_file(&f);
        s
    };
    let first = log(1);
    if first.lines().count() < 10 || first != log(2) {
        problems.borrow_mut().push(format!("mock_env.kl: two runs gave two logs, or none:\n{first}"));
    }
    // A program that never returns, started, paused and watched; and what stops such a test.
    let starts = "ok    a_bounce_is_ignored\nok    a_press_lights_the_led\nok    waits_for_it\nok    reads_what_it_owns\nok    the_echo_ends\nok    waits_outside_critical\n6 passed, 0 failed\n";
    for flags in [&["mock_start.kl"][..], &["mock_start.kl", "-O0", "-g", "--leak-check"], &["mock_start.kl", "--checked"], &["mock_start.kl", "-O3"]] {
        expect(&flags.join(" "), run(".", flags), starts, 0);
    }
    expect(
        "mock_stopped.kl",
        run(".", &["mock_stopped.kl", "--timeout", "60"]),
        "\
ok    runs_on
FAIL  panics_in_the_program (mock_stopped.kl:15:13: one)
FAIL  exits_in_the_program (mock_stopped.kl:46:9: the test exited before finishing (status 0))
FAIL  computes_for_ever (mock_stopped.kl:20:15: the program has computed for 3 s since it was here, without using a register or waiting, so the mock's clock stands still: wait with `wait until`)
FAIL  starts_two (mock_stopped.kl:60:5: this test has started its program already: a test starts one)
FAIL  starts_none (mock_stopped.kl:65:5: nothing is running: start the program with `mock.start(main)`)
FAIL  writes_a_register (mock_stopped.kl:70:5: the test can't write `Board.leds` after `mock.start`: the registers are the program's; `mock.set` changes what it reads)
FAIL  waits_itself (mock_stopped.kl:74:5: the test can't sleep after `mock.start`: the program is paused; let time pass with `mock.run_for` or `mock.run_until`)
FAIL  looks_for_ever (mock_stopped.kl:80:11: the test has read registers 100,000 times since the program was paused, and the clock stands still: wait with `mock.run_until`)
FAIL  calls_itself (mock_stopped.kl:91:17: the program has used up its stack (8 MiB in a test): a function that calls itself without end?)
FAIL  waits_for_the_clock (mock_stopped.kl:99:5: the test can't wait after `mock.start`: the program is paused; let time pass with `mock.run_for` or `mock.run_until`)
1 passed, 10 failed
",
        1,
    );
    for flags in [&["mock_paused.kl"][..], &["mock_paused.kl", "--checked"]] {
        expect(&flags.join(" "), run(".", flags), "ok    stopped_in_drops\nok    a_handler_waits\n2 passed, 0 failed\n", 0);
    }
    let waits = "ok    a_function_with_critical\nok    a_function\nok    a_variable_and_a_register\nok    a_test_that_is_the_program\nok    functions_of_registers\nok    a_trigger\nok    a_device_of_the_tests\nok    a_very_long_time\nok    an_idle_loop\nok    a_while_let\n10 passed, 0 failed\n";
    for flags in [&["mock_waits.kl"][..], &["mock_waits.kl", "--checked"], &["mock_waits.kl", "-O3"]] {
        expect(&flags.join(" "), run(".", flags), waits, 0);
    }
    let checks = "ok    a_check_as_a_value\nok    a_generic_check\nok    a_table_of_checks\nok    a_number_before\nok    a_register_of_one_type\n5 passed, 0 failed\n";
    expect("mock_checks.kl", run(".", &["mock_checks.kl"]), checks, 0);
    let ready = "ok    waits_for_a_time\nok    a_program_waits_for_a_time\nok    waits_until_it_is_ready\nok    gives_up_in_mock_time\nFAIL  the_paused_program_s_time (mock_ready.kl:78:5: the test can't wait after `mock.start`: the program is paused; let time pass with `mock.run_for` or `mock.run_until`)\nFAIL  the_paused_program_s_device (mock_ready.kl:87:18: the test has read registers 100,000 times since the program was paused, and the clock stands still: wait with `mock.run_until`)\n4 passed, 2 failed\n";
    for flags in [&["mock_ready.kl"][..], &["mock_ready.kl", "-O0"]] {
        expect(&flags.join(" "), run(".", flags), ready, 1);
    }
    expect("mock_devices.kl", run(".", &["mock_devices.kl"]), "ok    each_device_its_own\n1 passed, 0 failed\n", 0);
    // Programs with tasks (§168.5).
    let tasks = "ok    each_at_its_time\nok    a_short_press_is_seen\nok    the_line_is_answered\nok    a_queue_with_a_time\nok    a_test_that_is_the_program\nok    a_closure_that_runs_them\nok    paused_on_a_tasks_stack\nok    nothing_but_turns\n8 passed, 0 failed\n";
    for flags in [&["mock_tasks.kl"][..], &["mock_tasks.kl", "-O0", "-g"], &["mock_tasks.kl", "--checked"], &["mock_tasks.kl", "-O3"]] {
        expect(&flags.join(" "), run(".", flags), tasks, 0);
    }
    expect(
        "mock_tasks_stopped.kl",
        run(".", &["mock_tasks_stopped.kl", "--timeout", "60"]),
        "\
FAIL  overflows_in_a_task (mock_tasks_stopped.kl:42:9: the task `falls` overflowed its stack of 256 KB)
FAIL  waits_for_each_other (mock_tasks_stopped.kl:47:9: deadlock: every task is waiting, and nothing can wake one)
        task `never` at mock_tasks_stopped.kl:26:5
FAIL  computes_for_ever (mock_tasks_stopped.kl:31:5: the program has computed for 3 s since it was here, without using a register or waiting, so the mock's clock stands still: wait with `wait until`)
FAIL  waits_itself (mock_tasks_stopped.kl:39:5: the test can't wait after `mock.start`: the program is paused; let time pass with `mock.run_for` or `mock.run_until`)
FAIL  panics_in_a_task (mock_tasks_stopped.kl:70:5: assertion failed: left == right)
        left: 0
       right: 1
      in task `fails`
0 passed, 5 failed
",
        1,
    );
    expect(
        "tasks_stopped.kl",
        run(".", &["tasks_stopped.kl", "--timeout", "60"]),
        "\
FAIL  overflows (tasks_stopped.kl:7:9: the task `falls` overflowed its stack of 256 KB)
      --- output
      before
FAIL  stuck (tasks_stopped.kl:8:9: deadlock: every task is waiting, and nothing can wake one)
        task `never` at tasks_stopped.kl:5:14
0 passed, 2 failed
",
        1,
    );
    // lib/mock.kl's own example (`klc test --doc` builds it, and would run its `main`).
    let lib = std::fs::read_to_string(crate::repo().join("lib/mock.kl")).unwrap();
    let example: String = lib.lines().skip_while(|l| !l.starts_with("//! ```")).skip(1).take_while(|l| !l.starts_with("//! ```")).map(|l| format!("{}\n", l.get(4..).unwrap_or(""))).collect();
    let ed = std::env::temp_dir().join(format!("kl-mock-example-{}", std::process::id()));
    std::fs::create_dir_all(&ed).unwrap();
    std::fs::write(ed.join("example.kl"), example).unwrap();
    let o = Command::new(KLC).args(["test", "example.kl"]).current_dir(&ed).output().expect("klc runs");
    expect("lib/mock.kl's example", (show(&o.stdout), show(&o.stderr), o.status.code()), "ok    the_switch_lights_the_led\n1 passed, 0 failed\n", 0);
    let _ = std::fs::remove_dir_all(&ed);
    let o = run(".", &["mock_not_started.kl"]);
    let warning = o.1.clone();
    if warning.matches("isn't running in this test").count() != 2 || !warning.contains("mock_not_started.kl:14:5: warning: `main` isn't running in this test: nothing is") || !warning.contains("mock_not_started.kl:37:5: warning: ") {
        problems.borrow_mut().push(format!("mock_not_started.kl: two warnings expected, got\n{warning}"));
    }
    expect("mock_not_started.kl", o, "FAIL  no_light (mock_not_started.kl:14:5: nothing is running: start the program with `mock.start(main)`)\nok    meant\nok    started\nok    in_a_helper\nok    calls_main\n4 passed, 1 failed\n", 1);
    // A background child is stopped with its test; output before a timeout
    // is kept; klc doesn't wait for the child (the review's m5).
    let started = std::time::Instant::now();
    expect(
        "background.kl",
        run(".", &["background.kl", "--timeout", "1"]),
        "ok    leaves_a_child\nFAIL  spins_after_a_child (background.kl:17:9: timed out after 1 s)\n      --- output\n      started\n1 passed, 1 failed\n",
        1,
    );
    // (The children sleep for 30 s, so a klc that waits takes longer than that; 12 s seen at load 50.)
    if started.elapsed() > std::time::Duration::from_secs(25) {
        problems.borrow_mut().push(format!("background.kl took {:?}: klc waited for the tests' children", started.elapsed()));
    }
    // A reader that goes away (`klc test ... | head`): klc ends quietly.
    let mut child = Command::new(KLC)
        .args(["test", "select.kl"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("klc runs");
    drop(child.stdout.take());
    let o = child.wait_with_output().expect("klc ends");
    if show(&o.stderr).contains("panicked") {
        problems.borrow_mut().push(format!("klc test with its stdout closed panicked:\n{}", show(&o.stderr)));
    }
    expect("none.kl", run(".", &["none.kl"]), "no tests: none.kl has no `test fn`\n0 passed, 0 failed\n", 0);
    let broken = run(".", &["broken.kl"]);
    if broken.2 != Some(1) || !broken.0.is_empty() || !broken.1.contains("broken.kl:3:5: error: mismatched types for `==`: i64 and str") {
        problems.borrow_mut().push(format!("broken.kl: expected klc's error and status 1, got {:?}:\n{}{}", broken.2, broken.0, broken.1));
    }
    let bad = run(".", &["failing.kl", "--target", "klausscpu-linux"]);
    if bad.2 != Some(2) || !bad.1.contains(&format!("`test` runs the tests, so it builds for this machine ({HOST_TARGET}) or for bare metal")) {
        problems.borrow_mut().push(format!("--target klausscpu-linux on the PC: expected a usage error, got {:?}:\n{}", bad.2, bad.1));
    }
    if baremetal {
        let bm = "\
ok    adds
FAIL  fails (baremetal.kl:11:5: assertion failed: left == right)
        left: [1, 2]
       right: [1, 3]
      --- output
      on the UART
FAIL  spins (baremetal.kl:14:9: timed out after 1 s)
1 passed, 2 failed
";
        expect("baremetal.kl", run(".", &["baremetal.kl", "--target", "klausscpu-none", "--timeout", "1"]), bm, 1);
        expect("baremetal.kl --checked", run(".", &["baremetal.kl", "--target", "klausscpu-none", "--checked", "--filter", "adds"]), "ok    adds\n1 passed, 0 failed\n", 0);
        expect(
            "tasks_stopped.kl on bare metal",
            run(".", &["tasks_stopped.kl", "--target", "klausscpu-none", "--timeout", "60"]),
            "\
FAIL  overflows (tasks_stopped.kl:3:4: the task `falls` overflowed its stack of 64 KB)
      --- output
      before
FAIL  stuck (tasks_stopped.kl:8:9: deadlock: every task is waiting, and nothing can wake one)
        task `never` at tasks_stopped.kl:5:14
0 passed, 2 failed
",
            1,
        );
        let skipped: String = names[..9].iter().map(|n| format!("skip  {n} (it uses the mock: PC and Mac only)\n")).collect();
        expect("mock_calls.kl on bare metal", run(".", &["mock_calls.kl", "--target", "klausscpu-none"]), &format!("{skipped}ok    a_test_without_the_mock\n1 passed, 0 failed, 9 skipped\n"), 0);
        expect("select.kl on bare metal", run(".", &["select.kl", "--target", "klausscpu-none"]), select, 1);
        expect(
            "bmexit/exits.kl on bare metal",
            run("bmexit", &["exits.kl", "exit3.c", "--target", "klausscpu-none"]),
            "FAIL  exits_3 (exits.kl:6:9: the test exited before finishing (the program halted))\nok    returns\n1 passed, 1 failed\n",
            1,
        );
    }
    let problems = problems.into_inner();
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// A program directory's files into `to`, and its folders' (modules in folders), but `main.kl`.
fn copy_modules(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for f in std::fs::read_dir(from).unwrap() {
        let f = f.unwrap().path();
        let t = to.join(f.file_name().unwrap());
        if f.is_dir() {
            copy_modules(&f, &t);
        } else if f.file_name().is_some_and(|n| n != "main.kl") {
            std::fs::copy(&f, t).unwrap();
        }
    }
}

/// A file of tests (`// klc-test: NAME.kl`, the guide's ```` ```kl
/// test=NAME.kl ````): copied as NAME.kl, with its directory's modules,
/// and run with `klc test NAME.kl` there; its output and status checked.
fn klc_test_file(path: &Path, name: &str, out_dir: &Path) -> Result<(), String> {
    let exp = parse_expect(&std::fs::read_to_string(path).unwrap());
    let d = out_dir.join(format!("klc-test-{}-{}", stem(path), path.parent().map(file_name).unwrap_or_default().replace('/', "-")));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    if path.file_name().is_some_and(|f| f == "main.kl") {
        copy_modules(path.parent().unwrap(), &d);
    }
    std::fs::copy(path, d.join(name)).unwrap();
    let o = Command::new(KLC).arg("test").arg(name).args(&exp.flags).current_dir(&d).stdin(std::process::Stdio::null()).output().expect("klc runs");
    let out = show(&o.stdout);
    let mut problems = Vec::new();
    if out != exp.stdout {
        problems.push(format!("klc test's output differs\n--- expected\n{}--- got\n{out}---\n{}", exp.stdout, show(&o.stderr)));
    }
    if o.status.code() != Some(exp.exit) {
        problems.push(format!("klc test's status: expected {}, got {:?}\n{}", exp.exit, o.status.code(), show(&o.stderr)));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// The libraries' own tests (milestone P): `klc test lib/NAME.kl` for each
/// library with tests, run as the program (a copy in a directory of its
/// own, so that its `use` of other libraries finds klc's).
fn library_tests(out_dir: &Path) -> Result<(), String> {
    let lib = crate::repo().join("lib");
    let mut problems = Vec::new();
    let mut ran = 0;
    for p in kl_files(&lib, &None) {
        let text = std::fs::read_to_string(&p).unwrap();
        if !text.contains("\ntest fn ") {
            continue;
        }
        ran += 1;
        let d = out_dir.join(format!("libtest-{}", stem(&p)));
        std::fs::create_dir_all(&d).unwrap();
        let copy = d.join(p.file_name().unwrap());
        std::fs::write(&copy, &text).unwrap();
        // In a directory of its own, and in place in lib/ (beside the other
        // libraries, which are then klc's own: the review's m4).
        for (file, extra) in [(&copy, &[][..]), (&copy, &["--checked"][..]), (&p, &[][..])] {
            let o = Command::new(KLC).arg("test").arg(file).args(extra).stdin(std::process::Stdio::null()).output().expect("klc runs");
            let out = show(&o.stdout);
            if !o.status.success() || out.contains("FAIL") || out.starts_with("no test") {
                problems.push(format!("klc test {} {}: status {:?}\n{out}{}", file.display(), extra.join(" "), o.status.code(), show(&o.stderr)));
            }
        }
    }
    // PF1: the library is one crate, so though fields are private, a library's own file opened as
    // the program (`own_library`) still names the other libraries' private fields: klc says the
    // same as with them open. (lib/prelude.kl isn't one that `use` can name.)
    for p in kl_files(&lib, &None) {
        if stem(&p) == "prelude" {
            continue;
        }
        let [closed, open] = [false, true].map(|open| {
            let mut cmd = Command::new(KLC);
            cmd.arg("check").arg(&p).env_remove("KLC_OPEN_FIELDS").stdin(std::process::Stdio::null());
            if open {
                cmd.env("KLC_OPEN_FIELDS", "1");
            }
            let o = cmd.output().expect("klc runs");
            (o.status.code(), show(&o.stderr))
        });
        if closed != open {
            problems.push(format!("klc check {}: with KLC_OPEN_FIELDS=1 {open:?}, without {closed:?}", p.display()));
        }
    }
    if ran < 4 {
        problems.push(format!("only {ran} libraries have tests (text, fmt, random and display should)"));
    }
    // SH0: tests/libtests/*.kl are the tests of the libraries whose own files must carry no
    // test-only items (klc emits every function and struct of a loaded library into each
    // program that uses it): ordinary programs that `use` the library, run as `klc test`.
    for p in kl_files(&crate::repo().join("tests/libtests"), &None) {
        for extra in [&[][..], &["--checked"][..]] {
            let o = Command::new(KLC).arg("test").arg(&p).args(extra).stdin(std::process::Stdio::null()).output().expect("klc runs");
            let out = show(&o.stdout);
            if !o.status.success() || out.contains("FAIL") || out.starts_with("no test") {
                problems.push(format!("klc test {} {}: status {:?}\n{out}{}", p.display(), extra.join(" "), o.status.code(), show(&o.stderr)));
            }
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// IR text without the type definitions of tagged unions.
fn ir_without_enum_types(ir: &[u8]) -> String {
    String::from_utf8_lossy(ir).lines().filter(|l| !l.starts_with("%\"enum.")).collect::<Vec<_>>().join("\n")
}

/// A program's `test fn`s are checked but not lowered in a normal build:
/// its IR is the IR of the same program without them (milestone P), but
/// for the type of an `Option` or `Result` that only a test uses (every
/// instantiation's type is declared).
fn tests_not_lowered(out_dir: &Path) -> Result<(), String> {
    let prog = "struct P { x: i64 }\nimpl P { fn get(self) -> i64 { self.x } }\nfn double(x: i64) -> i64 { x * 2 }\nfn main() { print(double(2), \"\\n\"); }\n";
    let tests = "test fn doubles() { assert_eq(double(2), 4); print(P { x: 1 }.get(), \"\\n\"); }\ntest fn fails() -> Result<(), str> { Err(\"no\") }\n";
    let mut irs = Vec::new();
    for (k, text) in [prog.to_string(), format!("{prog}{tests}")].iter().enumerate() {
        let d = out_dir.join(format!("not-lowered-{k}"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("prog.kl"), text).unwrap();
        let o = Command::new(KLC).args(["build", "prog.kl", "--target", "x86_64-linux", "--emit-ll", "-o", "-"]).current_dir(&d).output().expect("klc runs");
        if !o.status.success() {
            return Err(format!("build failed:\n{}", show(&o.stderr)));
        }
        irs.push(ir_without_enum_types(&o.stdout));
    }
    if irs[0] != irs[1] { Err("the IR changed when tests were added".into()) } else { Ok(()) }
}

fn klausscpu_clang_available() -> bool {
    let p = std::env::var_os("KLC_KLAUSSCPU_CLANG").map_or_else(
        || crate::repo().join("../klausscpu-runtime/linux/rustc/klausscpu-clang"),
        PathBuf::from,
    );
    p.exists()
}

type Job = (String, Box<dyn Fn() -> Result<(), String> + Send + Sync>);

/// `klc fmt` (milestone Z) on the command line: files and directories
/// rewritten in place (atomically, permissions kept, unchanged files not
/// touched), `--check`, `--diff`, `--stdin`, a file with syntax errors left
/// alone, usage errors; and (the review, Z7) symbolic links (formatted
/// through, never followed by a directory walk), hard links, read-only
/// files, unreadable directories, missing paths, files that aren't
/// regular, `--`.
fn fmt_cli(out_dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let dir = out_dir.join("fmt-cli");
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["sub/deeper", ".hidden", "cache"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let messy = "fn main()\n{\nlet x=1;\n    print(x);\n}\n";
    let tidy = "fn main() {\n    let x = 1;\n    print(x);\n}\n";
    let w = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    let r = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    for f in ["a.kl", "sub/b.kl", "sub/deeper/c.kl", ".hidden/d.kl", "cache/e.kl", "sub/notes.txt"] {
        w(f, messy);
    }
    w("cache/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55\n");
    w("tidy.kl", tidy);
    w("bad.kl", "fn main() {\n  let x = ;\n}\n");
    std::fs::set_permissions(dir.join("a.kl"), std::fs::Permissions::from_mode(0o640)).unwrap();
    // Symbolic links a walk mustn't follow: to a directory and to a file
    // outside it.
    let outside = out_dir.join("fmt-cli-outside");
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("x.kl"), messy).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("sub/linkdir")).unwrap();
    std::os::unix::fs::symlink(outside.join("x.kl"), dir.join("sub/linked.kl")).unwrap();
    let klc = |args: &[&str], input: Option<&str>| -> (i32, String, String) {
        let mut c = Command::new(KLC);
        c.arg("fmt").args(args).current_dir(&dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let mut ch = c.spawn().expect("klc runs");
        {
            use std::io::Write;
            let mut si = ch.stdin.take().unwrap();
            let _ = si.write_all(input.unwrap_or("").as_bytes());
        }
        let o = ch.wait_with_output().unwrap();
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let problems = std::cell::RefCell::new(Vec::new());
    let expect = |what: &str, got: (i32, String, String), code: i32, out: &str, err: &str| {
        if got.0 != code || got.1 != out || !got.2.contains(err) {
            problems.borrow_mut().push(format!("{what}: expected status {code}, stdout\n{out}--- and stderr containing `{err}`; got status {}, stdout\n{}--- stderr\n{}", got.0, got.1, got.2));
        }
    };
    // --stdin.
    expect("--stdin", klc(&["--stdin"], Some(messy)), 0, tidy, "");
    expect("--stdin, a syntax error", klc(&["--stdin"], Some("fn main() {")), 1, "", "<stdin>:1:");
    expect("--stdin, empty", klc(&["--stdin"], Some("")), 0, "", "");
    // --check and --diff change nothing.
    expect("--check", klc(&["--check", "."], None), 1, "./a.kl\n./sub/b.kl\n./sub/deeper/c.kl\n", "bad.kl has syntax errors");
    expect("--check a formatted file", klc(&["--check", "tidy.kl"], None), 0, "", "");
    let diff = "--- a.kl\n+++ a.kl (formatted)\n@@ -1,5 +1,4 @@\n-fn main()\n-{\n-let x=1;\n+fn main() {\n+    let x = 1;\n     print(x);\n }\n";
    expect("--diff", klc(&["--diff", "a.kl", "tidy.kl"], None), 1, diff, "");
    if r("a.kl") != messy {
        problems.borrow_mut().push("--check or --diff changed a file".into());
    }
    // In place: a directory, recursively; not hidden or cache directories;
    // a file with syntax errors left as it is.
    let tidy_mtime = std::fs::metadata(dir.join("tidy.kl")).unwrap().modified().unwrap();
    expect("in place", klc(&["."], None), 1, "", "bad.kl has syntax errors; it is left as it is");
    for (f, want) in [("a.kl", tidy), ("sub/b.kl", tidy), ("sub/deeper/c.kl", tidy), (".hidden/d.kl", messy), ("cache/e.kl", messy), ("sub/notes.txt", messy), ("bad.kl", "fn main() {\n  let x = ;\n}\n")] {
        if r(f) != want {
            problems.borrow_mut().push(format!("in place: {f} is\n{}", r(f)));
        }
    }
    let mode = std::fs::metadata(dir.join("a.kl")).unwrap().permissions().mode() & 0o777;
    if mode != 0o640 {
        problems.borrow_mut().push(format!("in place: a.kl's permissions became {mode:o}"));
    }
    if std::fs::read_to_string(outside.join("x.kl")).unwrap() != messy {
        problems.borrow_mut().push("in place: the walk followed a symbolic link".into());
    }
    if std::fs::metadata(dir.join("tidy.kl")).unwrap().modified().unwrap() != tidy_mtime {
        problems.borrow_mut().push("in place: a formatted file was written".into());
    }
    let left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.contains("klc-fmt")).collect();
    if !left.is_empty() {
        problems.borrow_mut().push(format!("temporary files left: {left:?}"));
    }
    // A file named on the command line is formatted whatever its name.
    expect("a named file", klc(&["sub/notes.txt"], None), 0, "", "");
    if r("sub/notes.txt") != tidy {
        problems.borrow_mut().push("a named file wasn't formatted".into());
    }
    // Usage.
    expect("no files", klc(&[], None), 2, "", "no files given");
    expect("an unknown option", klc(&["--frob", "a.kl"], None), 2, "", "unknown option `--frob`");
    expect("--stdin with files", klc(&["--stdin", "a.kl"], None), 2, "", "--stdin takes no files");
    expect("a missing file", klc(&["missing.kl"], None), 1, "", "missing.kl");

    // File handling (the review, Z7), in files/.
    std::fs::create_dir_all(dir.join("files/locked")).unwrap();
    let is_link = |f: &str| std::fs::symlink_metadata(dir.join(f)).unwrap().file_type().is_symlink();
    // A symbolic link named: its target is formatted, it stays a link.
    w("files/real.kl", messy);
    std::os::unix::fs::symlink("real.kl", dir.join("files/link.kl")).unwrap();
    expect("a symbolic link", klc(&["files/link.kl"], None), 0, "", "");
    if !is_link("files/link.kl") || r("files/real.kl") != tidy {
        problems.borrow_mut().push(format!("a symbolic link: link {}, target
{}", is_link("files/link.kl"), r("files/real.kl")));
    }
    // Hard links: refused (KF21, §131.6), the file unchanged and both names still linked.
    w("files/h1.kl", messy);
    std::fs::hard_link(dir.join("files/h1.kl"), dir.join("files/h2.kl")).unwrap();
    expect("a hard link", klc(&["files/h1.kl"], None), 1, "", "it has 2 names (hard links)");
    {
        use std::os::unix::fs::MetadataExt;
        let n = std::fs::metadata(dir.join("files/h1.kl")).unwrap().nlink();
        if n != 2 || r("files/h1.kl") != messy || r("files/h2.kl") != messy {
            problems.borrow_mut().push(format!("a hard link: {n} links, h1 {}, the other
{}", r("files/h1.kl"), r("files/h2.kl")));
        }
    }
    // A read-only file is refused, unchanged.
    w("files/ro.kl", messy);
    std::fs::set_permissions(dir.join("files/ro.kl"), std::fs::Permissions::from_mode(0o444)).unwrap();
    expect("a read-only file", klc(&["files/ro.kl"], None), 1, "", "can't write files/ro.kl: it is read-only");
    if r("files/ro.kl") != messy {
        problems.borrow_mut().push("a read-only file was changed".into());
    }
    // A missing path is reported, and the others are still formatted.
    w("files/after.kl", messy);
    expect("a missing path first", klc(&["files/missing.kl", "files/after.kl"], None), 1, "", "files/missing.kl");
    if r("files/after.kl") != tidy {
        problems.borrow_mut().push("a missing path stopped the run".into());
    }
    // Not a regular file; `--` before a name that starts with `-`.
    expect("not a regular file", klc(&["/dev/zero"], None), 1, "", "/dev/zero: not a regular file");
    w("-dash.kl", messy);
    expect("--", klc(&["--", "-dash.kl"], None), 0, "", "");
    if r("-dash.kl") != tidy {
        problems.borrow_mut().push("`--` -dash.kl wasn't formatted".into());
    }
    // An unreadable directory in a walk (not as root, who reads it anyway).
    w("files/locked/x.kl", messy);
    std::fs::set_permissions(dir.join("files/locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(dir.join("files/locked")).is_err() {
        expect("an unreadable directory", klc(&["--check", "files/locked"], None), 1, "", "can't read the directory files/locked");
    }
    std::fs::set_permissions(dir.join("files/locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let left: Vec<String> = std::fs::read_dir(dir.join("files")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.contains("klc-fmt")).collect();
    if !left.is_empty() {
        problems.borrow_mut().push(format!("temporary files left in files/: {left:?}"));
    }
    let problems = problems.into_inner();
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// A bidirectional and a C1 control character in what the command line names, or in a file's name,
/// reach the terminal escaped, whichever command prints them (SELF_HOSTING_PLAN §171.6): its own errors,
/// `klc test`'s report, and a program's panic, whose place klc puts into it.
fn hidden_arguments(out_dir: &Path) -> Result<(), String> {
    let odd = "x\u{202e}\u{9b}";
    let dir = out_dir.join("hidden-arguments");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = format!("{odd}.kl");
    let text = "test fn t() {\n    panic(\"no\");\n}\n\nfn main() {\n    panic(\"no\");\n}\n\n/// ```kl\n/// assert(false);\n/// ```\npub fn p() {}\n";
    std::fs::write(dir.join(&file), text).unwrap();
    std::fs::write(dir.join(format!("{odd}2.kl")), "fn f() {}\n").unwrap();
    let (opt, gone, two) = (format!("--{odd}"), format!("{odd}/no.kl"), format!("{odd}2.kl"));
    let cases: Vec<Vec<&str>> = vec![
        vec![odd],
        vec!["build", &opt],
        vec!["build", &gone],
        vec!["build", &file, "--target", odd],
        vec!["build", &file, "--target", "x86_64-linux", "--emit-ll", "-o", &gone],
        vec!["run", &file],
        vec!["test", &file],
        vec!["test", &file, "--filter", odd],
        vec!["test", &two],
        vec!["test", "--doc", &file],
        vec!["test", "--doc", &opt],
        vec!["check", &opt],
        vec!["doc", &opt],
        vec!["doc", &gone],
        vec!["fmt", &opt],
        vec!["fmt", &gone],
        vec!["lint", &opt],
        vec!["lint", "-W", odd, &file],
        vec!["lint", &gone],
        vec!["gen-board", &gone, &gone],
    ];
    let mut problems = Vec::new();
    for args in &cases {
        let o = Command::new(KLC).args(args).current_dir(&dir).output().expect("klc runs");
        let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        if !said.contains("x\\u{202e}\\u{9b}") || said.contains(['\u{202e}', '\u{9b}']) {
            problems.push(format!("klc {args:?}: {}", said.escape_debug()));
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// Nesting deeper than the parser's limit (parser::MAX_NESTING, 512) is a
/// compile error, never a stack overflow, for klc build and klc fmt (and
/// the language server: tests/lsp); 500 levels still compile and run. So
/// is a chain taller than parser::MAX_HEIGHT (16,384: KF2), and a chain of
/// 16,384 compiles and runs; under an address space limit, it compiles or
/// is refused, never a crash.
fn deep_nesting(out_dir: &Path) -> Result<(), String> {
    let dir = out_dir.join("deep-nesting");
    std::fs::create_dir_all(&dir).unwrap();
    let n = 100_000;
    let cases = [
        ("parens", format!("fn main() {{ let a = {}1{}; }}\n", "(".repeat(n), ")".repeat(n))),
        ("blocks", format!("fn main() {{ {}{} }}\n", "{ ".repeat(n), "} ".repeat(n))),
        ("unary", format!("fn main() {{ let a = {}1; }}\n", "-".repeat(n))),
        ("types", format!("fn f(x: {}i64{}) {{}}\nfn main() {{}}\n", "Option<".repeat(n), ">".repeat(n))),
        ("pointers", format!("fn f(x: {}i64) {{}}\nfn main() {{}}\n", "*".repeat(n))),
        ("else if", format!("fn main() {{ let x = 1; if x == 0 {{}} {} }}\n", "else if x == 1 {} ".repeat(n))),
        // Patterns (KF1; they had no limit, and this overflowed klc's stack).
        ("patterns", format!("fn main() {{ let v = 1; match v {{ {}x{} => 1, }}; }}\n", "(".repeat(n), ",)".repeat(n))),
        ("closure patterns", format!("fn main() {{ let f = |{}x{}| 1; }}\n", "(".repeat(n), ")".repeat(n))),
        ("variant patterns", format!("fn main() {{ let v: Option<i64> = None; if let {}x{} = v {{}} }}\n", "Some(".repeat(n), ")".repeat(n))),
        // A `match` in an arm's body (KF2; uncounted, and 12,000 overflowed
        // klc's stack), and one in a block there.
        ("match arms", format!("fn main() {{ let c = 1; let x = {}7{}; }}\n", "match c { 1 => ".repeat(n), ", _ => 0 }".repeat(n))),
        ("match arm blocks", format!("fn main() {{ let c = 1; let x = {}7{}; }}\n", "match c { 1 => { ".repeat(n), " } _ => 0 }".repeat(n))),
    ];
    let mut problems = Vec::new();
    for (what, text) in &cases {
        let f = dir.join(format!("{}.kl", what.replace(' ', "_")));
        std::fs::write(&f, text).unwrap();
        for args in [vec!["build", "--emit-ll", "-o", "-"], vec!["fmt", "--check"]] {
            let o = Command::new(KLC).args(&args).arg(&f).output().expect("klc runs");
            let err = String::from_utf8_lossy(&o.stderr);
            if o.status.code() != Some(1) || !err.contains("this is nested too deeply: more than 512 levels") || err.matches("nested too deeply").count() != 1 {
                problems.push(format!("{what}, klc {}: status {:?}\n{}", args[0], o.status.code(), &err[..err.len().min(2000)]));
            }
        }
    }
    // Chains taller than MAX_HEIGHT (KF2: 12,000 `+`s or method calls
    // overflowed klc's stack): refused, with the chain's own message.
    let chains = [
        ("binary operators", format!("fn main() {{ let a = 1{}; }}\n", " + 1".repeat(n))),
        ("logical operators", format!("fn main() {{ let b = true; let a = b{}; }}\n", " && b".repeat(n))),
        ("method calls", format!("struct S {{}}\nimpl S {{ fn f(self) -> S {{ self }} }}\nfn main() {{ let a = S {{}}{}; }}\n", ".f()".repeat(n))),
        ("fields", format!("fn main() {{ let a = s{}; }}\n", ".f".repeat(n))),
        ("calls", format!("fn main() {{ let a = f{}; }}\n", "()".repeat(n))),
        ("indexes", format!("fn main() {{ let a = s{}; }}\n", "[0]".repeat(n))),
        ("casts", format!("fn main() {{ let a = 1{}; }}\n", " as i64".repeat(n))),
        ("tries", format!("fn main() {{ let a = s{}; }}\n", "?".repeat(n))),
        ("chains in chains", format!("fn main() {{ let a = {}1{}; }}\n", "(".repeat(400), format!("{})", " + 1".repeat(50)).repeat(400))),
    ];
    for (what, text) in &chains {
        let f = dir.join(format!("chain_{}.kl", what.replace(' ', "_")));
        std::fs::write(&f, text).unwrap();
        for args in [vec!["build", "--emit-ll", "-o", "-"], vec!["fmt", "--check"]] {
            let o = Command::new(KLC).args(&args).arg(&f).output().expect("klc runs");
            let err = String::from_utf8_lossy(&o.stderr);
            if o.status.code() != Some(1) || !err.contains("this expression is too long: more than 16384 levels") || err.matches("too long").count() != 1 {
                problems.push(format!("{what}, klc {}: status {:?}\n{}", args[0], o.status.code(), &err[..err.len().min(2000)]));
            }
        }
    }
    // 16,384 levels compile and run: `+`, method calls, and a chain of
    // `+` in the arguments of the innermost of a chain of method calls.
    let tall = [
        ("binary operators", format!("fn main() {{\n    let a: i64 = 1{};\n    print(a, \"\\n\");\n}}\n", " + 1".repeat(16384)), "16385\n"),
        ("method calls", format!("struct S {{ v: i64 }}\nimpl S {{ fn f(self) -> S {{ S {{ v: self.v + 1 }} }} }}\nfn main() {{\n    let s = S {{ v: 0 }};\n    let a = s{};\n    print(a.v, \"\\n\");\n}}\n", ".f()".repeat(16384)), "16384\n"),
        ("both", format!("struct S {{ v: i64 }}\nimpl S {{ fn f(self, d: i64) -> S {{ S {{ v: self.v + d }} }} }}\nfn main() {{\n    let s = S {{ v: 0 }};\n    let a = s.f(1{}){};\n    print(a.v, \"\\n\");\n}}\n", " + 1".repeat(383), ".f(1)".repeat(15999)), "16383\n"),
    ];
    for (what, text, want) in &tall {
        let f = dir.join(format!("tall_{}.kl", what.replace(' ', "_")));
        std::fs::write(&f, text).unwrap();
        let o = Command::new(KLC).args(["run"]).arg(&f).output().expect("klc runs");
        if !o.status.success() || o.stdout != want.as_bytes() {
            problems.push(format!("16,384 levels of {what}: status {:?}, stdout {}\n{}", o.status.code(), show(&o.stdout), show(&o.stderr)));
        }
    }
    // Under an address space limit (`ulimit -v`) klc takes less stack, and
    // the parser's limit follows it (KF2's review, MINOR 2: with 256 MB of
    // stack out of 280-300 MB, hello world aborted, and on the 64 MB
    // fallback a chain of 12,000 overflowed): hello world builds, and the
    // chain of 16,384 `+`s compiles or is refused as too long, never a
    // crash.
    let hello = dir.join("ulimit_hello.kl");
    std::fs::write(&hello, "fn main() {\n    print(\"hello\\n\");\n}\n").unwrap();
    // (macOS has no such limit.)
    let limits: &[&str] = if cfg!(target_os = "macos") { &[] } else { &["250000", "300000", "1000000"] };
    for lim in limits {
        let klc = |f: &Path| Command::new("sh").args(["-c", "ulimit -v $0 && exec \"$@\"", lim, klc_path(), "build", "--emit-ll", "-o", "-"]).arg(f).output().expect("sh runs");
        let o = klc(&hello);
        if !o.status.success() {
            problems.push(format!("hello world under ulimit -v {lim}: status {:?}\n{}", o.status.code(), show(&o.stderr)));
        }
        let o = klc(&dir.join("tall_binary_operators.kl"));
        let err = String::from_utf8_lossy(&o.stderr);
        let refused = o.status.code() == Some(1) && err.contains("this expression is too long: more than ") && err.matches("too long").count() == 1;
        if !o.status.success() && !refused {
            problems.push(format!("16,384 `+`s under ulimit -v {lim}: status {:?}\n{}", o.status.code(), &err[..err.len().min(2000)]));
        }
    }
    let ok = dir.join("deep_ok.kl");
    std::fs::write(&ok, format!("fn main() {{\n    let a = {}1{};\n    print(a, \"\\n\");\n}}\n", "(".repeat(500), " + 1)".repeat(500))).unwrap();
    let o = Command::new(KLC).args(["run"]).arg(&ok).output().expect("klc runs");
    if !o.status.success() || o.stdout != b"501\n" {
        problems.push(format!("500 levels: status {:?}, stdout {}\n{}", o.status.code(), show(&o.stdout), show(&o.stderr)));
    }
    let ok = dir.join("deep_ok_pattern.kl");
    std::fs::write(&ok, format!("fn main() {{\n    let v = 7;\n    let a = match v {{\n        {}x{} => x,\n    }};\n    print(a, \"\\n\");\n}}\n", "(".repeat(500), ")".repeat(500))).unwrap();
    let o = Command::new(KLC).args(["run"]).arg(&ok).output().expect("klc runs");
    if !o.status.success() || o.stdout != b"7\n" {
        problems.push(format!("a pattern 500 levels deep: status {:?}, stdout {}\n{}", o.status.code(), show(&o.stdout), show(&o.stderr)));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// KF1 (the built review): a global's `[v; n]` was written out as `n`
/// separate strings before being joined, about 70 bytes an element, so
/// `[1; 2^24]` of `u8` needed 1.1 GB and `[1; 2^28]` of `i64` aborted klc.
/// It is written in one string now, the same IR text: 2^24 elements in
/// 210 MB, here given 900 MB of address space (it passes at 500 MB; the
/// old way needed 1.1 GB).
fn global_repeat_memory(out_dir: &Path) -> Result<(), String> {
    let f = out_dir.join("global_repeat_memory.kl");
    std::fs::write(&f, "var G: [16777216]u8 = [1; 16777216];\nfn main() { print(G[5], \"\\n\"); }\n").map_err(|e| e.to_string())?;
    let o = output_within(Command::new("sh").args(["-c", if cfg!(target_os = "macos") { "exec \"$0\" build \"$1\" --target x86_64-linux --emit-ll -o /dev/null" } else { "ulimit -v 900000; exec \"$0\" build \"$1\" --target x86_64-linux --emit-ll -o /dev/null" }, klc_path(), f.to_str().unwrap()]), FAIL_TIMEOUT)?;
    if !o.status.success() {
        return Err(format!("status {:?}\n{}", o.status.code(), show(&o.stderr)));
    }
    Ok(())
}

/// KF1 (the built review's NIT 1): an unknown escape, an unexpected
/// character and a non-ASCII character literal each decoded the rest of
/// the file to read one character, so many of them were quadratic (30,000
/// of each in 2 MB: 17 s to lex). Now 0.2 s in release.
fn many_bad_chars(out_dir: &Path) -> Result<(), String> {
    let f = out_dir.join("many_bad_chars.kl");
    let body: String = (0..30_000).map(|i| format!("    let a{i} = \"\\é\";\n    let b{i} = £;\n    let c{i} = 'é';\n")).collect();
    std::fs::write(&f, format!("fn main() {{\n{body}}}\n")).map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    let o = output_within(Command::new(KLC).args(["dump-ast", "--tokens", f.to_str().unwrap()]), FAIL_TIMEOUT)?;
    let t = start.elapsed();
    if !String::from_utf8_lossy(&o.stdout).contains("Error") {
        return Err(format!("no error tokens:\n{}", show(&o.stderr)));
    }
    if t > std::time::Duration::from_secs(10) {
        return Err(format!("it took {t:?}"));
    }
    Ok(())
}

/// Milestone I (plan §28.19, the fifth verification's MINOR 3): checking
/// 8000 generic functions bounded by a trait with an associated type is
/// linear (projection parameters are looked up by a map, and a call's
/// bounds check visits only its own): it was quadratic (2.9 s in release
/// at 8000; a cycle of 16000 took 28 s). Built within 30 s, in a debug
/// build too.
fn many_projections(out_dir: &Path) -> Result<(), String> {
    let mut src = String::from("trait G: Copy { type Up: G; fn up(self: Self) -> Self.Up; }\n#[derive(Copy)]\nstruct E {}\nimpl G for E { type Up = E; fn up(self: Self) -> E { self } }\n");
    for i in 0..8000 {
        src.push_str(&format!("fn f{i}<C: G>(c: C) -> i64 {{ f{}(c.up()) }}\n", (i + 1) % 8000));
    }
    src.push_str("fn main() {}\n");
    let f = out_dir.join("many_projections.kl");
    std::fs::write(&f, src).map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    let o = output_within(Command::new(KLC).args(["build", f.to_str().unwrap(), "--target", "x86_64-linux", "--emit-ll", "-o", "/dev/null"]), FAIL_TIMEOUT)?;
    if !o.status.success() {
        return Err(format!("klc refused it:\n{}", show(&o.stderr)));
    }
    let t = start.elapsed();
    if t > std::time::Duration::from_secs(20) {
        return Err(format!("it took {t:?}"));
    }
    Ok(())
}

/// KF9's inputs (SELF_HOSTING_PLAN §63), moved here from the Rust klc's kf9_tests.rs, which ran them in its
/// process and went with it at h2 (§81, §85): C2, 6,000 structs each holding the one before,
/// declared in order and the other way round, and a ring of 6,000 (one cycle, reported once at
/// its first struct); C3, a `match` of 12,000 literal arms, and one of 2,000 tuples of a literal
/// and an alternative, some guarded, with a repeat at the end (one error: the repeat is never
/// reached). Each was quadratic or worse; both compilers take well under a second (0.1–0.8 s on
/// 2026-12-18). The in-process limit was 2 s; a process and a loaded machine get 20 s, as the
/// suite's other timing tests.
fn kf9_limits(out_dir: &Path) -> Result<(), String> {
    let n = 6000;
    let chain: String = (1..=n).map(|i| format!("struct S{i} {{ x: S{} }}\n", i - 1)).collect();
    let main = format!("fn main() {{ print(size_of(S{n}), \"\\n\"); }}\n");
    let back: String = (1..=n).rev().map(|i| format!("struct S{i} {{ x: S{} }}\n", i - 1)).collect();
    let ring: String = (0..n).map(|i| format!("struct R{i} {{ x: R{} }}\n", (i + 1) % n)).collect();
    let m = 12000;
    let arms: String = (0..m).map(|i| format!("        {i} => {},\n", i + 1)).collect();
    let tuples: String = (0..m / 6).map(|i| format!("        ({i}, 1 | 2){} => {i},\n", if i % 7 == 0 { " if x > 2" } else { "" })).collect();
    let cases: [(&str, String, Option<(&str, usize)>); 5] = [
        ("a chain of structs", format!("struct S0 {{ x: i64 }}\n{chain}{main}"), None),
        ("a chain of structs declared backwards", format!("{back}struct S0 {{ x: i64 }}\n{main}"), None),
        ("a ring of structs", format!("{ring}fn main() {{}}\n"), Some(("struct `R0` contains itself", 1))),
        ("a match of literals", format!("fn f(x: i64) -> i64 {{\n    match x {{\n{arms}        _ => 0,\n    }}\n}}\nfn main() {{ print(f(5), \"\\n\"); }}\n"), None),
        (
            "a match of tuples",
            format!("fn f(x: i64, b: u8) -> i64 {{\n    match (x, b) {{\n{tuples}        (5, 2) => 0,\n        _ => 0,\n    }}\n}}\nfn main() {{ print(f(5, 1), \"\\n\"); }}\n"),
            Some(("this pattern is never reached: the patterns above match every value it does", 1)),
        ),
    ];
    for (k, (what, text, refused)) in cases.into_iter().enumerate() {
        let f = out_dir.join(format!("kf9_{k}.kl"));
        std::fs::write(&f, text).map_err(|e| e.to_string())?;
        let start = std::time::Instant::now();
        let o = output_within(Command::new(KLC).args(["build", f.to_str().unwrap(), "--target", "x86_64-linux", "--emit-ll", "-o", "/dev/null"]), FAIL_TIMEOUT)?;
        let t = start.elapsed();
        let err = show(&o.stderr);
        match refused {
            None if !o.status.success() => return Err(format!("{what}: klc refused it:\n{err}")),
            Some((msg, n)) if o.status.code() != Some(1) || !err.contains(msg) || err.matches("error:").count() != n => {
                return Err(format!("{what}: status {:?}, want one error `{msg}`:\n{err}", o.status.code()));
            }
            _ => {}
        }
        if t > std::time::Duration::from_secs(20) {
            return Err(format!("{what}: it took {t:?}"));
        }
    }
    Ok(())
}

/// The same 8,000 functions, then 2,000 default methods of another trait,
/// each with its own `where Self.A: From<U>` (KF15, the KF14 review's
/// perf/mixA_inplace.kl): `local_param_copies` gathered every parameter's
/// projections by owner again after each such method, methods x
/// parameters (klc 32 s, klk 2.8 s); now kept as the parameters grow, about
/// 1 s in both. Built within 20 s.
fn many_own_wheres(out_dir: &Path) -> Result<(), String> {
    let mut src = String::from("trait G: Copy { type Up: G; fn up(self: Self) -> Self.Up; }\n#[derive(Copy)]\nstruct E {}\nimpl G for E { type Up = E; fn up(self: Self) -> E { self } }\n");
    for i in 0..8000 {
        src.push_str(&format!("fn f{i}<P: G>(c: P) -> i64 {{ f{}(c.up()) }}\n", (i + 1) % 8000));
    }
    src.push_str("struct C { d: i64 }\nimpl From<i64> for C { fn from(x: i64) -> C { C { d: x } } }\ntrait Tr { fn t(self) -> i64; }\nimpl Tr for i64 { fn t(self) -> i64 { *self } }\ntrait K {\n    type A;\n");
    for i in 0..2000 {
        src.push_str(&format!("    fn c{i}<U: Tr>(self, u: U) -> Self.A where Self.A: From<U> {{ u.t(); u.into() }}\n"));
    }
    src.push_str("}\nstruct W {}\nimpl K for W { type A = C; }\nfn main() { let w = W {}; print(w.c1999(8).d, \"\\n\"); }\n");
    let f = out_dir.join("many_own_wheres.kl");
    std::fs::write(&f, src).map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    let o = output_within(Command::new(KLC).args(["build", f.to_str().unwrap(), "--target", "x86_64-linux", "--emit-ll", "-o", "/dev/null"]), FAIL_TIMEOUT)?;
    if !o.status.success() {
        return Err(format!("klc refused it:\n{}", show(&o.stderr)));
    }
    let t = start.elapsed();
    if t > std::time::Duration::from_secs(20) {
        return Err(format!("it took {t:?}"));
    }
    Ok(())
}

/// KF2: iterator adapter chains as deep as mono takes (17 `filter`s; 10
/// `enumerate().map(..)`s, `filter(..).map(..)`s; 8 `zip(..).map(..)`s)
/// compile in well under a second: `types::view_targets` asked `view_like`
/// of an instance's type arguments and then walked its fields, which hold
/// them, so each adapter doubled the time (main: 17 filters 1.1 s, 10
/// `enumerate`s minutes). 20 s is room for a loaded machine and a debug klc.
fn adapter_chains(out_dir: &Path) -> Result<(), String> {
    let chain = |head: &str, step: &str, n: usize| format!("    for x in {head}{} {{ s += 1; }}\n", step.repeat(n));
    let src = format!(
        "fn main() {{\n    var v: [dyn]i64 = []; v.push(1);\n    var w: [dyn]i64 = []; w.push(2);\n    var s = 0;\n{}{}{}{}    print(s, \"\\n\");\n}}\n",
        chain("v.iter()", ".filter(|x| **x > 0)", 17),
        chain("v.iter().map(|y| *y)", ".enumerate().map(|p: (i64, i64)| -> i64 { p.1 })", 10),
        chain("v.iter().map(|y| *y)", ".filter(|x| *x > 0).map(|x: i64| -> i64 { x })", 10),
        chain("v.iter().map(|y| *y)", ".zip(w.iter().map(|y| *y)).map(|p: (i64, i64)| -> i64 { p.0 })", 8),
    );
    let f = out_dir.join("adapter_chains.kl");
    std::fs::write(&f, src).map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    let o = output_within(Command::new(KLC).args(["build", f.to_str().unwrap(), "--target", "x86_64-linux", "--emit-ll", "-o", "/dev/null"]), FAIL_TIMEOUT)?;
    if !o.status.success() {
        return Err(format!("klc refused it:\n{}", show(&o.stderr)));
    }
    let t = start.elapsed();
    if t > std::time::Duration::from_secs(20) {
        return Err(format!("it took {t:?}"));
    }
    Ok(())
}

/// KF4 (found by SH4's klk-for-the-board link): a program whose one module
/// holds over 1 MiB of code, with a short call (R_KLAUSSCPU_CALL18,
/// ±512 KiB) from its middle to a function out of reach, links for
/// klausscpu-linux. lld reaches further through a thunk it can place only
/// between input sections, so klc compiles with -ffunction-sections; with
/// one .text the link failed ("InputSection too large for range extension
/// thunk"). Built at -O0 (the more code, the faster), not run.
fn big_module_links(out_dir: &Path) -> Result<(), String> {
    let pad = |name: &str| {
        let body: String = (0..40000).map(|i| format!("    print(x + {i});\n")).collect();
        format!("fn {name}(x: i64) {{\n{body}}}\n\n")
    };
    let src = format!(
        "use os;\n\nfn far(x: i64) -> i64 {{\n    x + 1\n}}\n\n{}fn mid(x: i64) -> i64 {{\n    far(x)\n}}\n\n{}\
         fn main() {{\n    let n = os.args().len as i64;\n    if n > 5 {{\n        pad1(n);\n        pad2(n);\n    }}\n    print(mid(n), \"\\n\");\n}}\n",
        pad("pad1"),
        pad("pad2"),
    );
    let f = out_dir.join("big_module.kl");
    std::fs::write(&f, src).map_err(|e| e.to_string())?;
    let exe = out_dir.join("big_module");
    let o = output_within(Command::new(KLC).args(["build", f.to_str().unwrap(), "--target", "klausscpu-linux", "-O0", "-o", exe.to_str().unwrap()]), BIG_LINK_TIMEOUT)?;
    let elf = std::fs::read(&exe).unwrap_or_default();
    if !o.status.success() || !elf.starts_with(b"\x7fELF") || elf.get(18..20) != Some(&[0x43, 0x4b]) {
        return Err(format!("the klausscpu-linux build failed:\n{}", show(&o.stderr)));
    }
    if elf.len() < 1 << 20 {
        return Err(format!("the executable is {} bytes: under the 1 MiB the test needs", elf.len()));
    }
    Ok(())
}

/// Generic instances holding views nested deep in signatures (KF3, OPEN_ITEMS_HISTORY
/// §1h, found at SH2b1's follow-ups): `struct W<T> { a: T, b: T }` and
/// `fn f(x: W<W<...<*const i64>...>>)` doubled klc's check per level
/// (types.rs `view_writes`, and `view_targets` with LT2u's view-struct
/// instances on its stack): 24 levels took 11 s, 30 levels hours. Two,
/// three and tuple-held fields, an `Option` field, an enum, by value, by
/// view and in an `Option`, 200 levels of a zero-sized leaf, W over a
/// view struct that holds itself and a cycle of 30 view structs that each
/// hold the next twice (KF3's review), compile in well under a second (debug a few seconds; the limit leaves headroom
/// for a loaded machine) and run.
fn nested_instances(out_dir: &Path) -> Result<(), String> {
    let nest = |w: &str, leaf: &str, n: usize| format!("{}{leaf}{}", format!("{w}<").repeat(n), ">".repeat(n));
    let src = format!(
        "struct W<T> {{ a: T, b: T }}\nstruct W3<T> {{ a: T, b: T, c: T }}\nstruct WT<T> {{ a: (T, T) }}\nstruct WO<T> {{ a: T, b: Option<T> }}\nenum E<T> {{ A(T), B(T) }}\n\
         fn w(x: {w30}) -> {w30} {{ let y = x; y }}\nfn w3(x: *const {w3}) -> i64 {{ 3 }}\nfn wt(x: Option<{wt}>) -> i64 {{ 4 }}\nfn wo(x: {wo}) -> i64 {{ 5 }}\nfn e(x: {e}) -> i64 {{ 6 }}\nfn z(x: {z}) -> i64 {{ 7 }}\n\
         struct List<'a> {{ s: str, next: Option<box List> }}\nstruct WL<'a, T> {{ a: T, b: T, l: [0]List }}\n{chain}\n\
         fn g(x: {g}) -> str {{ \"g\" }}\nfn h(x: {h}) -> str {{ \"h\" }}\nfn c(x: S1) -> i64 {{ 8 }}\n\
         fn main() {{ print(1, \"\\n\"); }}\n",
        w30 = nest("W", "*const i64", 30),
        w3 = nest("W3", "str", 20),
        wt = nest("WT", "*const i64", 30),
        wo = nest("WO", "str", 28),
        e = nest("E", "str", 40),
        z = nest("W", "[0]*const i64", 200),
        // (KF3's review, MAJOR 1: over a view struct that holds itself; and
        // MINOR 1, a cycle of view structs that each hold the next twice.)
        g = nest("W", "List", 30),
        h = nest("WL", "[0]*const i64", 30),
        chain = (1..30).map(|i| format!("struct S{i}<'a> {{ a: S{0}, b: S{0} }}\n", i + 1)).collect::<String>() + "struct S30<'a> { p: *const i64, next: Option<box S1> }",
    );
    let f = out_dir.join("nested_instances.kl");
    std::fs::write(&f, src).map_err(|e| e.to_string())?;
    let exe = out_dir.join("nested_instances");
    let start = std::time::Instant::now();
    let o = output_within(Command::new(KLC).args(["build", f.to_str().unwrap(), "--target", HOST_TARGET, "-o", exe.to_str().unwrap()]), FAIL_TIMEOUT)?;
    if !o.status.success() {
        return Err(format!("klc refused it:\n{}", show(&o.stderr)));
    }
    let t = start.elapsed();
    if t > std::time::Duration::from_secs(20) {
        return Err(format!("it took {t:?}"));
    }
    let o = output_within(&mut Command::new(&exe), FAIL_TIMEOUT)?;
    if show(&o.stdout) != "1\n" {
        return Err(format!("it printed {:?}", show(&o.stdout)));
    }
    let _ = std::fs::remove_file(&exe);
    // (A use after a move of one, whose message asks what it owns, has a
    // `Drop` or is an iterator: `owns_heap`, `drop_part`, `iterator_part`.)
    let src = format!(
        "struct W<T> {{ a: T, b: T }}\nstruct D {{ n: i64 }}\nimpl Drop for D {{ fn drop(var self) {{ }} }}\nstruct It {{ n: i64 }}\n\
         impl Iterator for It {{ type Item = i64; fn next(var self) -> Option<i64> {{ None }} }}\n\
         fn s(x: {s}) {{ let a = x; let b = x; }}\nfn d(x: {d}) {{ let a = x; let b = x; }}\nfn i(x: {i}) {{ let a = x; let b = x; }}\nfn main() {{ }}\n",
        s = nest("W", "String", 30),
        d = nest("W", "D", 30),
        i = nest("W", "It", 30),
    );
    let f = out_dir.join("nested_instances_moved.kl");
    std::fs::write(&f, src).map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    let o = output_within(Command::new(KLC).args(["build", f.to_str().unwrap(), "--target", "x86_64-linux", "--emit-ll", "-o", "/dev/null"]), FAIL_TIMEOUT)?;
    let t = start.elapsed();
    if o.status.success() || show(&o.stderr).matches("is moved here after it was moved").count() != 3 {
        return Err(format!("expected three use-after-move errors:\n{}", show(&o.stderr)));
    }
    if t > std::time::Duration::from_secs(20) {
        return Err(format!("the moved ones took {t:?}"));
    }
    Ok(())
}

/// Tuples of 128 and 256 views (milestone TH, the fourth verification's
/// MAJOR 1): a function reading each element of its tuple parameter, in a
/// loop too, and a literal of them, flat and as a balanced tree, compile in
/// seconds (they took minutes and gigabytes: plan §31.5).
fn wide_tuples(out_dir: &Path) -> Result<(), String> {
    fn ty(depth: u32, w: usize) -> String {
        if depth == 0 { "*i64".into() } else { format!("({})", vec![ty(depth - 1, w); w].join(", ")) }
    }
    fn paths(depth: u32, w: usize) -> Vec<String> {
        if depth == 0 {
            return vec![String::new()];
        }
        (0..w).flat_map(|k| paths(depth - 1, w).into_iter().map(move |p| format!(".{k}{p}"))).collect()
    }
    fn lit(depth: u32, w: usize, next: &mut usize) -> String {
        if depth == 0 {
            *next += 1;
            return format!("&k{}", *next - 1);
        }
        format!("({})", (0..w).map(|_| lit(depth - 1, w, next)).collect::<Vec<_>>().join(", "))
    }
    for (name, depth, w) in [("flat128", 1, 128), ("flat256", 1, 256), ("tree256", 4, 4), ("tree243", 5, 3)] {
        let ps = paths(depth, w);
        let mut src = format!("fn chk(t: {}) {{\n    var s: i64 = 0;\n", ty(depth, w));
        for p in &ps {
            src.push_str(&format!("    s += *t{p};\n"));
        }
        src.push_str("    var i = 0;\n    while i < 2 {\n");
        for p in &ps {
            src.push_str(&format!("        s += *t{p};\n"));
        }
        src.push_str("        i += 1;\n    }\n    print(s, \"\\n\");\n}\nfn main() {\n");
        for k in 0..ps.len() {
            src.push_str(&format!("    var k{k}: i64 = {k};\n"));
        }
        src.push_str(&format!("    let t = {};\n    chk(t);\n}}\n", lit(depth, w, &mut 0)));
        let f = out_dir.join(format!("wide_{name}.kl"));
        std::fs::write(&f, src).map_err(|e| e.to_string())?;
        let start = std::time::Instant::now();
        let o = output_within(Command::new(KLC).args(["build", f.to_str().unwrap(), "--target", "x86_64-linux", "--emit-ll", "-o", "/dev/null"]), FAIL_TIMEOUT)?;
        if !o.status.success() {
            return Err(format!("klc refused {name}:\n{}", show(&o.stderr)));
        }
        let t = start.elapsed();
        if t > std::time::Duration::from_secs(10) {
            return Err(format!("{name} took {t:?}"));
        }
    }
    Ok(())
}

/// Every .kl file in the repository and every Kl fence of the guide (not a
/// `fragment`) is formatted (`klc fmt --check`); only files and fences that
/// must fail to compile may have syntax errors, which klc fmt leaves alone.
/// (Formatting twice changes nothing: `fmt unit: repository_formats_idempotently`
/// checks that over the same files.)
fn fmt_repository() -> Result<(), String> {
    let repo = crate::repo();
    let mut problems = Vec::new();
    let o = Command::new(KLC).args(["fmt", "--check", "examples", "lib", "tests", "docs", "editors"]).current_dir(repo).output().expect("klc runs");
    let err = String::from_utf8_lossy(&o.stderr);
    if !matches!(o.status.code(), Some(0 | 1)) || err.contains("panicked") || err.contains("internal error") {
        problems.push(format!("klc fmt --check ended with {:?}:\n{err}", o.status.code()));
    }
    // (tests/fmt holds the fmt tests' inputs, unformatted and broken on
    // purpose; tests/lsp/sites SH6's site programs, errors on purpose;
    // tests/lsp/rnfix/broken RN's rename fixture with a syntax error on
    // purpose, SELF_HOSTING_PLAN §132.7, §136.)
    let inputs = |l: &str| ["tests/fmt/", "tests/lsp/sites/", "tests/lsp/rnfix/broken/"].iter().any(|d| l.starts_with(d) || l.starts_with(&format!("klc fmt: {d}")));
    let out: String = String::from_utf8_lossy(&o.stdout).lines().filter(|l| !inputs(l)).map(|l| format!("{l}\n")).collect();
    if !out.is_empty() {
        problems.push(format!("not formatted (run `klc fmt` on them):\n{out}"));
    }
    for l in String::from_utf8_lossy(&o.stderr).lines().filter(|l| l.starts_with("klc fmt: ") && !inputs(l)) {
        if !(l.starts_with("klc fmt: tests/fail/") && (l.contains("has syntax errors") || l.contains(": invalid UTF-8 (byte 0x"))) {
            problems.push(format!("unexpected: {l}"));
        }
    }
    // The guide's fences.
    let mut fences = 0;
    for md in std::fs::read_dir(repo.join("docs/guide")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "md")) {
        let text = std::fs::read_to_string(&md).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            // (CommonMark: a backtick fence's info has no backtick, as tests/guide/mod.rs `blocks`.)
            let Some(info) = lines[i].strip_prefix("```").filter(|_| !lines[i].trim_start_matches('`').contains('`')) else {
                i += 1;
                continue;
            };
            let start = i + 1;
            let mut j = start;
            while j < lines.len() && lines[j] != "```" {
                j += 1;
            }
            let words: Vec<&str> = info.split_whitespace().collect();
            if words.first() == Some(&"kl") && !words.contains(&"fragment") {
                fences += 1;
                let body: String = lines[start..j].iter().map(|l| format!("{l}\n")).collect();
                let at = format!("{}:{start}", md.strip_prefix(repo).unwrap_or(&md).display());
                let mut c = Command::new(KLC).args(["fmt", "--stdin"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().expect("klc runs");
                {
                    use std::io::Write;
                    c.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
                }
                let o = c.wait_with_output().unwrap();
                let err = String::from_utf8_lossy(&o.stderr);
                match o.status.code() {
                    Some(0) if o.stdout != body.as_bytes() => {
                        problems.push(format!("{at}: the fence isn't formatted; klc fmt makes it\n{}", String::from_utf8_lossy(&o.stdout)));
                    }
                    Some(0) => {}
                    Some(1) if words.contains(&"fail") && err.contains("has syntax errors") && !err.contains("internal error") => {}
                    code => problems.push(format!("{at}: klc fmt ended with {code:?}:\n{err}")),
                }
            }
            i = j + 1;
        }
    }
    if fences < 150 {
        problems.push(format!("only {fences} Kl fences found in the guide"));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

fn main() {
    // klc on the PC must behave as on the PC: board_host sets KLC_HOST
    // itself. (Nothing else runs yet, so changing the environment is safe.)
    unsafe { std::env::remove_var("KLC_HOST") };
    // The checkout is the working directory (cargo runs the suite in its manifest's directory,
    // tests/), so a relative `$KLC` is taken from the checkout (SELF_HOSTING_PLAN §81).
    std::env::set_current_dir(repo()).expect("the checkout");
    // Ignore libtest-style flags; a bare word filters by file name.
    let filter = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let root = crate::repo().join("tests");
    let out_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kl-tests");
    std::fs::create_dir_all(&out_dir).unwrap();

    let stale = stale_klc();
    if let Some(why) = &stale {
        println!("warning: {why}");
        eprintln!("warning: {why}");
    }
    let board = klausscpu_clang_available() && std::env::var_os("KL_SKIP_KLAUSSCPU").is_none();
    let baremetal = baremetal_available() && std::env::var_os("KL_SKIP_BAREMETAL").is_none();
    let mut jobs: Vec<Job> = Vec::new();
    // The guide's examples (docs/guide) become programs of their own.
    let guide_out = out_dir.join("guide");
    let guide = match guide::extract(&root.join("../docs/guide"), &guide_out) {
        Ok(g) => g,
        Err(e) => {
            println!("FAIL  the guide's code blocks\n{}", e.lines().map(|l| format!("      {l}\n")).collect::<String>());
            std::process::exit(1);
        }
    };
    let programs = [("run", root.join("run")), ("hw", root.join("hw")), ("examples", root.join("../examples")), ("", guide_out.clone())];
    for (dir, path) in programs {
        for p in kl_files(&path, &filter) {
            let name = if dir.is_empty() { file_name(&p) } else { format!("{dir}/{}", file_name(&p)) };
            if let Some(why) = skipped_here(&name) {
                println!("skip  {name}: {why}");
                continue;
            }
            let exp = parse_expect(&std::fs::read_to_string(&p).unwrap());
            if cfg!(target_os = "macos") && exp.flags.join(" ").contains("--mmio linux") {
                println!("skip  {name}: --mmio linux is Linux's klausscpu-mmio driver");
                continue;
            }
            let targets = exp.targets.unwrap_or_else(|| ["x86", "linux", "baremetal"].map(String::from).to_vec());
            let on = |t: &str| targets.iter().any(|x| x == t);
            if let Some(kname) = exp.klc_test.clone() {
                // Tests, run with `klc test` (milestone P).
                let (p, d) = (p.clone(), out_dir.clone());
                jobs.push((format!("{name} klc test"), Box::new(move || klc_test_file(&p, &kname, &d))));
                continue;
            }
            if !exp.errors.is_empty() {
                // A guide program that must not compile.
                let (p, d) = (p.clone(), out_dir.clone());
                jobs.push((name, Box::new(move || fail_test(&p, &d))));
                continue;
            }
            // The bare-metal runs get their own directory: their ELFs share stems.
            let bm_dir = out_dir.join("baremetal");
            std::fs::create_dir_all(&bm_dir).unwrap();
            for opt in ["-O0", "-O2"] {
                if on("x86") {
                    // Every program also as a checked build (klc --checked)
                    // and with debug information (-g).
                    for (build, what) in [(Build::Plain, ""), (Build::Checked, " checked"), (Build::Debug, " -g")] {
                        let (p, d) = (p.clone(), out_dir.clone());
                        jobs.push((format!("{name} {opt}{what}"), Box::new(move || run_test(&p, &d, opt, build))));
                    }
                }
                if on("baremetal") && baremetal {
                    let (p, d) = (p.clone(), bm_dir.clone());
                    jobs.push((format!("{name} {opt} bare metal"), Box::new(move || baremetal_test(&p, &d, opt, false))));
                }
            }
            if on("baremetal") && baremetal {
                let (p, d) = (p.clone(), bm_dir.clone());
                jobs.push((format!("{name} -O2 bare metal checked"), Box::new(move || baremetal_test(&p, &d, "-O2", true))));
            }
            if on("linux") && board {
                for checked in [false, true] {
                    let (p, d) = (p.clone(), out_dir.clone());
                    let what = if checked { " checked" } else { "" };
                    jobs.push((format!("{name} klausscpu build{what}"), Box::new(move || board_build(&p, &d, checked))));
                }
            }
        }
    }
    if filter.as_ref().is_none_or(|f| "checked/paths.kl".contains(f.as_str())) {
        for opt in ["-O0", "-O2"] {
            jobs.push((format!("checked/paths.kl {opt}: every checked access path"), Box::new(move || checked_paths(opt, false))));
        }
        if baremetal {
            jobs.push(("checked/paths.kl -O2 bare metal: every checked access path".into(), Box::new(move || checked_paths("-O2", true))));
        }
    }
    if filter.as_ref().is_none_or(|f| "tail/task_tail_calls.kl".contains(f.as_str())) {
        // Calls that LLVM makes jumps, at -O2 and unchecked only.
        let p = repo().join("tests/tail/task_tail_calls.kl");
        let (q, d) = (p.clone(), out_dir.clone());
        jobs.push(("tail/task_tail_calls.kl -O2".into(), Box::new(move || run_test(&q, &d, "-O2", Build::Plain))));
        if baremetal {
            let d = out_dir.join("baremetal");
            std::fs::create_dir_all(&d).unwrap();
            jobs.push(("tail/task_tail_calls.kl -O2 bare metal".into(), Box::new(move || baremetal_test(&p, &d, "-O2", false))));
        }
    }
    let debug_tools = debug::available();
    if debug_tools && filter.as_ref().is_none_or(|f| "debug".contains(f.as_str())) {
        // Debug information (-g): the IR verifies, the DWARF too, and lldb
        // debugs a program on the PC and on the emulator.
        let mut all = Vec::new();
        for dir in [root.join("run"), root.join("hw"), root.join("../examples"), root.join("debug"), guide_out.clone()] {
            all.extend(kl_files(&dir, &None));
        }
        let all = std::sync::Arc::new(all);
        for target in ["x86_64-linux", "klausscpu-linux", "klausscpu-none"] {
            let (files, d) = (all.clone(), out_dir.join("debug-ir"));
            std::fs::create_dir_all(&d).unwrap();
            jobs.push((format!("debug: every program's -g IR verifies ({target})"), Box::new(move || debug::ir_verifies(&files, target, &d))));
        }
        let d = out_dir.join("debug");
        std::fs::create_dir_all(&d).unwrap();
        let d2 = d.clone();
        jobs.push(("debug: llvm-dwarfdump --verify (-O0, -O2)".into(), Box::new(move || debug::dwarf_verifies(&d2, baremetal))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on the PC (tests/debug/locals.kl)".into(), Box::new(move || debug::lldb_pc(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on a program of modules (tests/debug/modules)".into(), Box::new(move || debug::lldb_modules(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on modules in folders (tests/debug/folders)".into(), Box::new(move || debug::lldb_folders(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on methods (tests/debug/methods)".into(), Box::new(move || debug::lldb_methods(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb at a function's name, its parameters stored (tests/debug/entry)".into(), Box::new(move || debug::lldb_entry(&d2, false))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on Option and Result (tests/debug/option)".into(), Box::new(move || debug::lldb_option(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on generic code (tests/debug/generics)".into(), Box::new(move || debug::lldb_generics(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on trait code (tests/debug/traits)".into(), Box::new(move || debug::lldb_traits(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on generic traits' code (tests/debug/gtraits)".into(), Box::new(move || debug::lldb_gtraits(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on iteration (tests/debug/iter)".into(), Box::new(move || debug::lldb_iter(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on collect, rev and the vector (tests/debug/collect)".into(), Box::new(move || debug::lldb_collect(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on closures (tests/debug/closures)".into(), Box::new(move || debug::lldb_closures(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on trait objects (tests/debug/dyn)".into(), Box::new(move || debug::lldb_dyn(&d2, false))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on a generic function's closures (tests/debug/closures_generic)".into(), Box::new(move || debug::lldb_closures_generic(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on closures given to the library (tests/debug/closures_lib)".into(), Box::new(move || debug::lldb_closures_lib(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb through klc's drop and comparison functions (tests/debug/traits_review_d)".into(), Box::new(move || debug::lldb_traits_review_d(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb at a closing brace that drops (tests/debug/autodrop)".into(), Box::new(move || debug::lldb_autodrop(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on tuples (tests/debug/tuple)".into(), Box::new(move || debug::lldb_tuple(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on view structs (tests/debug/viewstructs)".into(), Box::new(move || debug::lldb_viewstructs(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on `x @ p` bindings (tests/debug/patterns)".into(), Box::new(move || debug::lldb_patterns(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on range values (tests/debug/range)".into(), Box::new(move || debug::lldb_range(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on packed(N) structs (tests/debug/packed)".into(), Box::new(move || debug::lldb_packed(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on C unions and bitfields (tests/debug/unions)".into(), Box::new(move || debug::lldb_unions(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on f64 (tests/debug/float)".into(), Box::new(move || debug::lldb_float(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb on several `every` at -O2 (tests/debug/every)".into(), Box::new(move || debug::lldb_every(&d2))));
        let d2 = d.clone();
        jobs.push(("debug: lldb across C and Kl (tests/debug/ffi)".into(), Box::new(move || debug::lldb_ffi(&d2))));
        if baremetal {
            let d2 = d.clone();
            jobs.push(("debug: lldb at a function's name on the emulator's gdbserver (tests/debug/entry)".into(), Box::new(move || debug::lldb_entry(&d2, true))));
            let d2 = d.clone();
            jobs.push(("debug: lldb on trait objects on the emulator's gdbserver (tests/debug/dyn)".into(), Box::new(move || debug::lldb_dyn(&d2, true))));
            let d2 = d.clone();
            jobs.push(("debug: lldb on a handler, on the emulator's gdbserver (tests/debug/every)".into(), Box::new(move || debug::lldb_every_emulator(&d2))));
            jobs.push(("debug: lldb on the emulator's gdbserver (tests/debug/locals.kl)".into(), Box::new(move || debug::lldb_emulator(&d))));
        }
    }
    if filter.as_ref().is_none_or(|f| "lsp".contains(f.as_str())) {
        jobs.push(("klc lsp: a scripted session (tests/lsp/sample.kl)".into(), Box::new(lsp::session)));
    }
    if filter.as_ref().is_none_or(|f| "lsp folders".contains(f.as_str())) {
        jobs.push(("klc lsp: the input ends while an analysis is pending".into(), Box::new(lsp::input_ends)));
        jobs.push(("klc lsp: rename in a project of folders (no .git)".into(), Box::new(lsp::folders_apart)));
        jobs.push(("klc lsp: rename from folders side by side (no .git)".into(), Box::new(lsp::folders_layouts)));
        jobs.push(("klc lsp: folders: rename in every folder that uses it".into(), Box::new(lsp::folders_users)));
        jobs.push(("klc lsp: folders: how far a rename looks".into(), Box::new(lsp::folders_search)));
        jobs.push(("klc lsp: folders: completion of a use's path, a file added and moved".into(), Box::new(lsp::folders_paths)));
        jobs.push(("klc lsp: folders: a document's names after another's".into(), Box::new(lsp::respelt_alone)));
    }
    if filter.as_ref().is_none_or(|f| "lsp rename files".contains(f.as_str())) {
        jobs.push(("klc lsp: rename a module, a part and an `as` name".into(), Box::new(lsp::rename_mod::files)));
        jobs.push(("klc lsp: rename: a file renamed in the editor's explorer".into(), Box::new(lsp::rename_mod::explorer)));
        jobs.push(("klc lsp: rename: users klc can't read, a link, an example".into(), Box::new(lsp::rename_mod::doubts)));
        jobs.push(("klc lsp: rename devices, registers and fields".into(), Box::new(lsp::rename_mod::devices)));
        jobs.push(("klc lsp: rename device types, `when` rules and a hardware test's registers".into(), Box::new(lsp::rename_mod::device_types)));
        jobs.push(("klc lsp: rename tasks and what they wait for".into(), Box::new(lsp::rename_mod::tasks)));
        jobs.push(("klc lsp: rename a module: what the client can do, links, unsaved files".into(), Box::new(lsp::rename_mod::clients)));
    }
    // The Rust klc's lsp_tests.rs, ported (h2).
    if filter.as_ref().is_none_or(|f| "lsp unit".contains(f.as_str())) {
        jobs.extend(lsp::unit::jobs(&out_dir));
    }
    // (klc's hidden hook, `KLK_BRIDGE_FAULT`.)
    if filter.as_ref().is_none_or(|f| "bridge".contains(f.as_str())) {
        jobs.push(("klk's bridge guards (KLK_BRIDGE_FAULT): build, check, test exit 70".into(), Box::new(bridge_fault)));
        jobs.push(("klk's bridge guards (KLK_BRIDGE_FAULT): the editor goes on".into(), Box::new(lsp::bridge_fault)));
    }
    if filter.as_ref().is_none_or(|f| "ir.sums".contains(f.as_str())) {
        jobs.push(("the IR without --checked is unchanged (tests/ir.sums)".into(), Box::new(ir_unchanged)));
    }
    // The Rust klc's unit tests unitgold.py can't stand for (h2, tests/unitmisc.rs): `-- unit:`.
    jobs.extend(unitmisc::jobs(&out_dir).into_iter().filter(|(n, _)| filter.as_ref().is_none_or(|f| n.contains(f.as_str()))));
    if filter.as_ref().is_none_or(|f| "klctest".contains(f.as_str())) {
        jobs.push(("klc test: the samples in tests/klctest".into(), Box::new(move || klc_test_cli(baremetal))));
        let d = out_dir.clone();
        jobs.push(("klc test: the libraries' own tests (lib/*.kl)".into(), Box::new(move || library_tests(&d))));
        let d = out_dir.clone();
        jobs.push(("klc test: test fns aren't lowered in a normal build".into(), Box::new(move || tests_not_lowered(&d))));
    }
    if filter.as_ref().is_none_or(|f| "tuplehole: wide tuples of views compile quickly".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("tuplehole: wide tuples of views compile quickly".into(), Box::new(move || wide_tuples(&d))));
    }
    if filter.as_ref().is_none_or(|f| "gtraits: many generic functions bounded by an associated type".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("gtraits: many generic functions bounded by an associated type".into(), Box::new(move || many_projections(&d))));
    }
    if filter.as_ref().is_none_or(|f| "gtraits: many default methods with their own where on a projection".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("gtraits: many default methods with their own where on a projection".into(), Box::new(move || many_own_wheres(&d))));
    }
    if filter.as_ref().is_none_or(|f| "types: deep iterator adapter chains compile quickly".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("types: deep iterator adapter chains compile quickly".into(), Box::new(move || adapter_chains(&d))));
    }
    if filter.as_ref().is_none_or(|f| "types: generic instances nested deep in signatures compile quickly".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("types: generic instances nested deep in signatures compile quickly".into(), Box::new(move || nested_instances(&d))));
    }
    if board && filter.as_ref().is_none_or(|f| "klausscpu-linux: a module of over 1 MiB of code links".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("klausscpu-linux: a module of over 1 MiB of code links".into(), Box::new(move || big_module_links(&d))));
    }
    if filter.as_ref().is_none_or(|f| "lexer: many unknown escapes and bad characters lex in linear time".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("lexer: many unknown escapes and bad characters lex in linear time".into(), Box::new(move || many_bad_chars(&d))));
    }
    if filter.as_ref().is_none_or(|f| "kf9: long struct chains and long matches compile quickly".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("kf9: long struct chains and long matches compile quickly".into(), Box::new(move || kf9_limits(&d))));
    }
    if filter.as_ref().is_none_or(|f| "globals: a large [v; n] global is built in little memory".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("globals: a large [v; n] global is built in little memory".into(), Box::new(move || global_repeat_memory(&d))));
    }
    if filter.as_ref().is_none_or(|f| "hidden characters".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("klc: hidden characters in arguments, file names and a panic's place".into(), Box::new(move || hidden_arguments(&d))));
    }
    if filter.as_ref().is_none_or(|f| "klc fmt".contains(f.as_str())) {
        let d = out_dir.clone();
        jobs.push(("klc fmt: the command line".into(), Box::new(move || fmt_cli(&d))));
        let d = out_dir.clone();
        jobs.push(("klc fmt: nesting too deep is an error, not a crash".into(), Box::new(move || deep_nesting(&d))));
        jobs.push(("klc fmt: every .kl file and guide fence is formatted".into(), Box::new(fmt_repository)));
    }
    // The Rust klc's unit tests of fmt and doc (h2): `-- "fmt unit"`, `-- "doc unit"`, or a job's name.
    jobs.extend(fmtunit::jobs(&out_dir).into_iter().chain(doc_unit::jobs(&out_dir)).filter(|j| filter.as_ref().is_none_or(|f| j.0.contains(f.as_str()))));
    if filter.as_ref().is_none_or(|f| "klc doc".contains(f.as_str())) {
        // klc doc and klc test --doc (milestone G).
        let d = out_dir.clone();
        jobs.push(("klc doc: the sample program's pages (tests/doc/sample)".into(), Box::new(move || doc::sample_pages(&d))));
        let d = out_dir.clone();
        jobs.push(("klc doc: klc's libraries, the built-ins and the board's registers".into(), Box::new(move || doc::library_pages(&d))));
        let d = out_dir.clone();
        jobs.push(("klc doc: a program's names stay its own; modules named index and builtins".into(), Box::new(move || doc::names(&d))));
        let d = out_dir.clone();
        jobs.push(("klc doc: a program with folders".into(), Box::new(move || doc::folders(&d))));
        let d = out_dir.clone();
        jobs.push(("klc doc: klc test --doc (the sample, failures, the libraries)".into(), Box::new(move || doc::doc_tests(&d))));
        let mut all = Vec::new();
        for dir in [root.join("run"), root.join("hw"), root.join("../examples"), root.join("fail"), root.join("klctest"), guide_out.clone()] {
            all.extend(kl_files(&dir, &None));
        }
        for (k, chunk) in all.chunks(all.len().div_ceil(4).max(1)).enumerate() {
            let (files, d) = (chunk.to_vec(), out_dir.join(format!("doc-every-{k}")));
            jobs.push((format!("klc doc: every program of tests and examples, part {}", k + 1), Box::new(move || doc::every_program(&d, &files))));
        }
    }
    if filter.as_ref().is_none_or(|f| "klc on the board (KLC_HOST)".contains(f.as_str())) {
        jobs.push(("klc on the board (KLC_HOST)".into(), Box::new(board_host)));
    }
    if filter.is_none() {
        jobs.push(("C files and -l on klc's command line".into(), Box::new(c_files_cli)));
        jobs.push(("klc dump-ast, the oracle of klk's front end (SH1)".into(), Box::new(dump_ast_cli)));
        jobs.push(("README.md's programs compile".into(), Box::new(readme_programs)));
        jobs.push(("klc build --lib doesn't replace a header it didn't write".into(), Box::new(lib_header_cli)));
    }
    if filter.as_ref().is_none_or(|f| "export fn and the runtime's C names".contains(f.as_str())) && (debug::available() || cfg!(target_os = "macos")) {
        jobs.push(("export fn can't take a C library name the runtime or f64 code calls".into(), Box::new(runtime_symbols_reserved)));
    }
    if filter.is_none() {
        if cfg!(target_os = "macos") {
            println!("skip  the Linux runtime against a fake driver (Linux only)");
        } else {
            jobs.push(("the Linux runtime against a fake driver".into(), Box::new(linux_backend)));
        }
        jobs.push(("the runtime and the host system (tests/rt/host.c)".into(), Box::new(runtime_host)));
        if sibling("klaussCPU/MMIO_MAP.md").exists() {
            jobs.push(("lib/board.kl is current".into(), Box::new(board_kl_current)));
            jobs.push(("gen-board errors".into(), Box::new(gen_board_errors)));
        }
        if sibling("klausscpu-runtime/linux/arch/klausscpu/kernel/klausscpu_mmio.c").exists() {
            jobs.push(("lib/board.kl linux = the driver's whitelist".into(), Box::new(board_kl_whitelist)));
        }
    }
    if filter.as_ref().is_none_or(|f| "the C ABI (tests/abi/abi.py)".contains(f.as_str())) {
        jobs.push(("the C ABI against this machine's C compiler (tests/abi/abi.py)".into(), Box::new(c_abi)));
    }
    for p in kl_files(&root.join("fail"), &filter) {
        let name = format!("fail/{}", file_name(&p));
        if let Some(why) = skipped_here(&name) {
            println!("skip  {name}: {why}");
            continue;
        }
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
    if !baremetal {
        println!("note: bare-metal runs skipped (no klausscc or bare-metal toolchain, or KL_SKIP_BAREMETAL set)");
    }
    if !debug_tools {
        println!("note: debug-information tests skipped (no opt, llvm-dwarfdump and lldb in klausscpu-llvm's build/bin or KLAUSSCPU_LLVM_BIN)");
    }
    println!("note: the guide has {} tested programs and {} untested fragments", guide.files.len(), guide.fragments);
    if let Some(why) = &stale {
        println!("warning: {why}");
    }
    println!("\n{} passed, {} failed", results.len() - failed, failed);
    if failed > 0 {
        std::process::exit(1);
    }
}
