//! KF10 (SELF_HOSTING_PLAN §69): klc's command line. KF11, a `--timeout`
//! past what a `Duration` holds; KF12, standard output that can't be
//! written and arguments that aren't UTF-8 (each panicked, exit 101).

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The klc under test: `$KLC`, else the checkout's build/klc (bootstrap/build.sh's). A relative
/// `$KLC` is taken from the checkout, as the suite takes it.
fn klc_bin() -> PathBuf {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    match std::env::var("KLC") {
        Ok(k) if !k.is_empty() => repo.join(k),
        _ => repo.join("build/klc"),
    }
}

const MESSY: &str = "fn main()\n{\nlet x=1;\n    print(x, \"\\n\");\n}\n";
const DOC: &str = "/// Adds.\n///\n/// ```\n/// print(1 + 1, \"\\n\");\n/// ```\npub fn add(a: i64, b: i64) -> i64 { a + b }\ntest fn adds() { assert(add(1, 2) == 3); }\nfn main() { print(add(1, 2), \"\\n\"); }\n";

/// Whether this machine is a Mac. Its file system refuses a name that isn't UTF-8, and it has no
/// /dev/full (SELF_HOSTING_PLAN §157).
const MAC: bool = cfg!(target_os = "macos");

/// A sink whose writes fail, and not as a closed pipe's do, with the error's text: a full disk
/// (/dev/full), or on a Mac /dev/null opened for reading.
fn full() -> (Stdio, &'static str) {
    if MAC {
        (Stdio::from(std::fs::File::open("/dev/null").unwrap()), "Bad file descriptor (os error 9)")
    } else {
        (Stdio::from(std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap()), "No space left on device (os error 28)")
    }
}

/// A fresh directory with `t.kl` (DOC), `messy.kl` and, but on a Mac, `h\xff.kl` (MESSY).
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("klc-kf10-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("t.kl"), DOC).unwrap();
    std::fs::write(d.join("messy.kl"), MESSY).unwrap();
    if !MAC {
        std::fs::write(d.join(OsStr::from_bytes(b"h\xff.kl")), MESSY).unwrap();
    }
    d
}

fn klc(d: &Path, args: &[&OsStr], stdout: Stdio) -> Output {
    Command::new(klc_bin()).args(args).current_dir(d).stdin(Stdio::null()).stdout(stdout).stderr(Stdio::piped()).output().unwrap()
}

fn os(args: &[&str]) -> Vec<&'static OsStr> {
    args.iter().map(|a| OsStr::new(Box::leak(a.to_string().into_boxed_str()))).collect()
}

/// KF11: `--timeout` past 2^64 s (a `Duration`'s most) is refused on the
/// command line (`test --doc` started the example, then panicked, leaving
/// it running); one under it runs.
#[test]
fn kf11_timeout_past_a_duration() {
    let d = dir("kf11");
    for t in ["1e305", "18446744073709551616", "inf"] {
        for cmd in [&["test", "--doc", "t.kl", "--timeout", t][..], &["test", "t.kl", "--timeout", t][..]] {
            let o = klc(&d, &os(cmd), Stdio::piped());
            let err = String::from_utf8_lossy(&o.stderr);
            assert_eq!(o.status.code(), Some(2), "{cmd:?}: {err}");
            assert!(err.contains("--timeout needs a number of seconds"), "{cmd:?}: {err}");
        }
    }
    for t in ["1e19", "18446744073709549568"] {
        let o = klc(&d, &os(&["test", "--doc", "t.kl", "--timeout", t]), Stdio::piped());
        assert_eq!(o.status.code(), Some(0), "{t}: {}", String::from_utf8_lossy(&o.stderr));
        assert!(String::from_utf8_lossy(&o.stdout).contains("1 passed, 0 failed"), "{t}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// KF12: a failed write of klc's output to standard output (a full disk, a
/// closed pipe) ends the command with status 1. FX1 (the third Fable
/// review's m8): a full disk is said (`klc: can't write standard output:
/// ...`); a closed pipe, a reader that stopped early, stays quiet.
#[test]
fn kf12_stdout_failures() {
    let d = dir("kf12-out");
    let cmds: &[&[&str]] = &[
        &["--help"],
        &["fmt", "--check", "messy.kl"],
        &["fmt", "--diff", "messy.kl"],
        &["fmt", "--help"],
        &["doc", "--help"],
        &["doc", "t.kl", "--fragment", "-"],
        &["doc", "t.kl", "-o", "out"],
        &["build", "t.kl", "--emit-ll", "-o", "-", "--target", "x86_64-linux"],
        &["test", "t.kl"],
        &["test", "--doc", "t.kl"],
    ];
    for cmd in cmds {
        for sink in ["full", "closed"] {
            let out = if sink == "full" {
                full().0
            } else {
                let (r, w) = std::io::pipe().unwrap();
                drop(r);
                Stdio::from(w)
            };
            let o = klc(&d, &os(cmd), out);
            let err = String::from_utf8_lossy(&o.stderr);
            assert_eq!(o.status.code(), Some(1), "{cmd:?} {sink}: {err}");
            if sink == "full" {
                assert_eq!(err, format!("klc: can't write standard output: {}\n", full().1), "{cmd:?} {sink}");
            } else {
                assert!(err.is_empty(), "{cmd:?} {sink}: {err}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// KF12: arguments that aren't UTF-8: a file is read by its name as given
/// and shown with U+FFFD; an option, a command or a value is read with
/// U+FFFD (klk does the same).
#[test]
fn kf12_arguments_not_utf8() {
    let d = dir("kf12-args");
    let h = OsStr::from_bytes(b"h\xff.kl");
    // (Files with such names, where there can be any.)
    if !MAC {
        let o = klc(&d, &[OsStr::new("fmt"), OsStr::new("--check"), h], Stdio::piped());
        assert_eq!(o.status.code(), Some(1));
        assert_eq!(String::from_utf8_lossy(&o.stdout), "h\u{FFFD}.kl\n");
        let o = klc(&d, &[OsStr::new("build"), h, OsStr::new("--emit-ll"), OsStr::new("-o"), OsStr::new("-"), OsStr::new("--target"), OsStr::new("x86_64-linux")], Stdio::piped());
        assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
        assert!(String::from_utf8_lossy(&o.stdout).starts_with("; generated by klc from h\u{FFFD}.kl\n"));
        let o = klc(&d, &[OsStr::new("build"), OsStr::new("t.kl"), OsStr::new("--target"), OsStr::new("x86_64-linux"), OsStr::new("-o"), OsStr::from_bytes(b"o\xff")], Stdio::piped());
        assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
        assert!(d.join(OsStr::from_bytes(b"o\xff")).is_file());
    }
    for (args, want) in [
        (vec![OsStr::from_bytes(b"fr\xff")], "klc: unknown command `fr\u{FFFD}`"),
        (vec![OsStr::new("build"), OsStr::from_bytes(b"--x\xff"), OsStr::new("t.kl")], "klc: unknown option `--x\u{FFFD}`"),
        (vec![OsStr::new("fmt"), OsStr::from_bytes(b"--x\xff")], "klc fmt: unknown option `--x\u{FFFD}`"),
        (vec![OsStr::new("doc"), OsStr::from_bytes(b"--x\xff")], "klc doc: unknown option `--x\u{FFFD}`"),
        (vec![OsStr::new("build"), OsStr::from_bytes(b"nope\xff.kl")], "klc: can't read nope\u{FFFD}.kl:"),
    ] {
        let o = klc(&d, &args, Stdio::piped());
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.code() == Some(1) || o.status.code() == Some(2), "{args:?}: {err}");
        assert!(err.starts_with(want), "{args:?}: {err}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// The KF10 review: standard error that can't be written (a full disk, a
/// closed pipe) loses what klc says there, and the command ends with its
/// usual status (`eprintln!` panicked, exit 101; klk's status is the usual).
#[test]
fn kf10_review_stderr_failures() {
    let d = dir("kf10-err");
    let cmds: &[(&[&str], i32)] = &[
        (&["frob"], 2),
        (&["build", "nope.kl"], 1),
        (&["build", "--zz", "t.kl"], 2),
        (&["test", "t.kl", "--timeout", "0"], 2),
        (&["fmt", "--zz"], 2),
        (&["doc", "--zz"], 2),
        (&["doc", "nope.kl"], 1),
        (&["gen-board", "a", "b"], 1),
    ];
    for (cmd, want) in cmds {
        for sink in ["full", "closed"] {
            let err = if sink == "full" {
                full().0
            } else {
                let (r, w) = std::io::pipe().unwrap();
                drop(r);
                Stdio::from(w)
            };
            let o = Command::new(klc_bin()).args(*cmd).current_dir(&d).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(err).output().unwrap();
            assert_eq!(o.status.code(), Some(*want), "{cmd:?} {sink}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}
