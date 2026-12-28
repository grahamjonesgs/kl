//! Debug information (`klc build -g`):
//! - the IR of every program verifies with `-g` (klausscpu-llvm's `opt`),
//!   on every target;
//! - `llvm-dwarfdump --verify` accepts what `-g` builds (also run on every
//!   x86 program's `-g` build by the suite's run tests: `dwarf_ok`);
//! - lldb (klausscpu-llvm's) debugs tests/debug/locals.kl: a breakpoint by
//!   file:line, stepping by line, and the locals of several types, built
//!   for this PC and, on the klausscc emulator's gdbserver, bare metal;
//!   and tests/debug/ffi, a program that calls C and is called back;
//!   and tests/debug/methods, methods by name (`b Counter.bump`);
//!   and tests/debug/option, `Option` and `Result` values (`Some(3)`);
//!   and tests/debug/generics, instances by name (`b max<i64>`);
//!   and tests/debug/entry, a breakpoint on a function's name stopping
//!   after its parameters are stored (milestone X), on the PC and bare
//!   metal.
//!
//! The tools come from klausscpu-llvm's build/bin (KLAUSSCPU_LLVM_BIN); the
//! tests are skipped (with a note) when it isn't there.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{KLC, klausscc, output_within, parse_expect, show, sibling};

/// klausscpu-llvm's build/bin.
pub fn llvm_bin() -> PathBuf {
    std::env::var_os("KLAUSSCPU_LLVM_BIN").map_or_else(|| sibling("klausscpu-llvm/build/bin"), PathBuf::from)
}

/// opt, llvm-dwarfdump and lldb are all there.
pub fn available() -> bool {
    let b = llvm_bin();
    ["opt", "llvm-dwarfdump", "lldb"].iter().all(|t| b.join(t).exists())
}

/// The IR of each program built with `-g` for `target` verifies.
pub fn ir_verifies(files: &[PathBuf], target: &str, out_dir: &Path) -> Result<(), String> {
    let mut problems = Vec::new();
    let mut built = 0;
    for f in files {
        let exp = parse_expect(&std::fs::read_to_string(f).unwrap());
        let ll = out_dir.join(format!("{}.{target}.g.ll", super::stem(f)));
        let mut args = vec!["build", f.to_str().unwrap(), "-g", "--target", target, "--emit-ll", "-o", ll.to_str().unwrap()];
        args.extend(exp.flags.iter().map(String::as_str));
        let b = Command::new(KLC).args(&args).output().expect("can't run klc");
        if !b.status.success() {
            continue; // not for this target (an `interrupt` under Linux, say)
        }
        built += 1;
        let o = Command::new(llvm_bin().join("opt")).args(["-passes=verify", "-disable-output"]).arg(&ll).output().map_err(|e| format!("can't run opt: {e}"))?;
        if !o.status.success() {
            problems.push(format!("{}: the -g IR doesn't verify:\n{}", f.display(), show(&o.stderr)));
        }
    }
    if built == 0 {
        problems.push(format!("no program built for {target}"));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// `llvm-dwarfdump --verify` of a file. GNU ld merges a debug string into
/// the tail of a longer one (`x` into `max`), which the verifier reports
/// as an invalid offset into .debug_str (C built with `clang -g` gets the
/// same); with `linked_by_ld` those reports are allowed.
pub fn dwarf_ok(file: &Path, linked_by_ld: bool) -> Result<(), String> {
    let o = Command::new(llvm_bin().join("llvm-dwarfdump")).arg("--verify").arg(file).output().map_err(|e| format!("can't run llvm-dwarfdump: {e}"))?;
    let out = show(&o.stdout) + &show(&o.stderr);
    if o.status.success() {
        return Ok(());
    }
    let tail_merge = |l: &str| l.contains("is neither zero nor immediately following a null character") || l.contains("invalid string offset");
    let other: Vec<&str> = out.lines().filter(|l| l.starts_with("error:") && !tail_merge(l) && !l.contains("Aggregated error counts")).collect();
    if linked_by_ld && other.is_empty() {
        return Ok(());
    }
    Err(format!("llvm-dwarfdump --verify {}:\n{out}", file.display()))
}

/// The DWARF of tests/debug/locals.kl's `-g` builds verifies: the object
/// klc's IR makes and the executables, at -O0 and -O2, for x86_64 and
/// bare metal (linked by ld.lld, so strictly).
pub fn dwarf_verifies(out_dir: &Path, baremetal: bool) -> Result<(), String> {
    let src = crate::repo().join("tests/debug/locals.kl");
    let mut problems = Vec::new();
    for opt in ["-O0", "-O2"] {
        let exe = out_dir.join(format!("locals{opt}.g"));
        let ll = out_dir.join(format!("locals{opt}.g.ll"));
        let obj = out_dir.join(format!("locals{opt}.g.o"));
        let b = Command::new(KLC).args(["build", src.to_str().unwrap(), "-g", opt, "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
        if !b.status.success() {
            return Err(format!("build failed:\n{}", show(&b.stderr)));
        }
        let b = Command::new(KLC).args(["build", src.to_str().unwrap(), "-g", "--target", "x86_64-linux", "--emit-ll", "-o"]).arg(&ll).output().unwrap();
        if !b.status.success() {
            return Err(format!("build failed:\n{}", show(&b.stderr)));
        }
        let clang = std::env::var_os("KLC_CLANG").unwrap_or_else(|| "clang".into());
        let c = Command::new(clang).arg(opt).arg("-c").arg(&ll).arg("-o").arg(&obj).output().map_err(|e| format!("can't run clang: {e}"))?;
        if !c.status.success() {
            return Err(format!("clang -c failed:\n{}", show(&c.stderr)));
        }
        for (f, ld) in [(&obj, false), (&exe, true)] {
            if let Err(e) = dwarf_ok(f, ld) {
                problems.push(e);
            }
        }
        if baremetal {
            let elf = out_dir.join(format!("locals{opt}.g.elf"));
            let b = Command::new(KLC).args(["build", src.to_str().unwrap(), "-g", opt, "--target", "klausscpu-none", "-o"]).arg(&elf).output().unwrap();
            if !b.status.success() {
                return Err(format!("bare-metal build failed:\n{}", show(&b.stderr)));
            }
            if let Err(e) = dwarf_ok(&elf, false) {
                problems.push(e);
            }
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

/// The line of tests/debug/locals.kl ending with `// MARK`.
fn line_of(src: &str, mark: &str) -> usize {
    src.lines().position(|l| l.ends_with(&format!("// {mark}"))).unwrap_or_else(|| panic!("locals.kl has no `// {mark}` line")) + 1
}

/// lldb's commands after the program has started (stopped at the first
/// breakpoint), and the texts its output must contain, in order.
fn session(src: &str) -> (Vec<String>, Vec<String>) {
    let (stop, func, step) = (line_of(src, "stop"), line_of(src, "fn"), line_of(src, "step"));
    let cmds = [
        "frame variable p c flag nums view shape s list name",
        "frame variable --raw view shape s",
        "step",
        "next",
        "next",
        "frame variable xs total x",
        "next",
        "next",
        "frame variable total x",
        "finish",
        "next",
        "frame variable total",
    ];
    let expect = [
        "stop reason = breakpoint 1.1".to_string(),
        format!("locals.kl:{stop}"),
        "(Point) p = {".into(),
        "x = 3".into(),
        "y = -4".into(),
        "(Color) c = Green".into(),
        "(bool) flag = true".into(),
        "(i64[4]) nums = ([0] = 10, [1] = 20, [2] = 30, [3] = 40)".into(),
        "([]const i64) view = len=2 {".into(),
        "[0] = 20".into(),
        "[1] = 30".into(),
        "(Shape) shape = Rect(6, 7)".into(),
        "(String) s = \"hi 3\"".into(),
        "([dyn]i64) list = len=3 cap=4 {".into(),
        "[2] = 3".into(),
        "(str) name = \"kl\"".into(),
        // Without the formatters: the structs klc describes.
        "([]const i64) view = {".into(),
        "len = 2".into(),
        "tag = Rect".into(),
        "Rect = {".into(),
        "_0 = 6".into(),
        "_1 = 7".into(),
        "(String) s = {".into(),
        "len = 4".into(),
        "cap = ".into(),
        // Into `sum`, at its first statement (after the parameter is
        // stored: milestone X, T21), then by line to the loop's body.
        "stop reason = step in".into(),
        "kl.sum(xs=len=2".into(),
        format!("at locals.kl:{}", func + 1),
        format!("locals.kl:{}", func + 2),
        format!("locals.kl:{step}"),
        "([]const i64) xs = len=2".into(),
        "(i64) total = 0".into(),
        "(i64) x = 20".into(),
        // Once round the loop.
        format!("locals.kl:{}", func + 2),
        format!("locals.kl:{step}"),
        "(i64) total = 20".into(),
        "(i64) x = 30".into(),
        "stop reason = step out".into(),
        "(i64) total = 50".into(),
    ];
    (cmds.iter().map(|s| s.to_string()).collect(), expect.to_vec())
}

/// Each expected text, in order, in the output.
fn in_order(out: &str, expect: &[String]) -> Result<(), String> {
    let mut rest = out;
    for e in expect {
        match rest.find(e.as_str()) {
            Some(i) => rest = &rest[i + e.len()..],
            None => return Err(format!("lldb's output lacks `{e}` (after the earlier ones):\n{out}")),
        }
    }
    Ok(())
}

fn formatters() -> PathBuf {
    crate::repo().join("editors/vscode/lldb/kl_lldb.py")
}

fn lldb(script: &[String], out_dir: &Path, name: &str) -> Result<String, String> {
    let file = out_dir.join(format!("{name}.lldb"));
    std::fs::write(&file, script.join("\n") + "\n").unwrap();
    let mut cmd = Command::new(llvm_bin().join("lldb"));
    cmd.arg("-b").arg("-s").arg(&file);
    let o = output_within(&mut cmd, std::time::Duration::from_secs(120))?;
    Ok(show(&o.stdout) + &show(&o.stderr))
}

/// lldb debugs the x86_64 `-g` build of tests/debug/locals.kl.
pub fn lldb_pc(out_dir: &Path) -> Result<(), String> {
    let src_path = crate::repo().join("tests/debug/locals.kl");
    let src = std::fs::read_to_string(&src_path).unwrap();
    let exe = out_dir.join("locals.lldb-pc");
    let b = Command::new(KLC).args(["build", src_path.to_str().unwrap(), "-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let (cmds, expect) = session(&src);
    let mut script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file locals.kl --line {}", line_of(&src, "stop")),
        "run".into(),
    ];
    script.extend(cmds);
    script.push("continue".into());
    let out = lldb(&script, out_dir, "pc")?;
    in_order(&out, &expect)?;
    in_order(&out, &["exited with status = 0".to_string()])
}

/// The emulator's gdbserver: lldb debugs the bare-metal `-g` build.
pub fn lldb_emulator(out_dir: &Path) -> Result<(), String> {
    let src_path = crate::repo().join("tests/debug/locals.kl");
    let src = std::fs::read_to_string(&src_path).unwrap();
    let elf = out_dir.join("locals.lldb-emu.elf");
    let b = Command::new(KLC).args(["build", src_path.to_str().unwrap(), "-g", "--target", "klausscpu-none", "-o"]).arg(&elf).output().unwrap();
    if !b.status.success() {
        return Err(format!("bare-metal build failed:\n{}", show(&b.stderr)));
    }
    let (cmds, expect) = session(&src);
    let mut script = vec![format!("breakpoint set --file locals.kl --line {}", line_of(&src, "stop")), "continue".into()];
    script.extend(cmds);
    let out = on_emulator(&elf, script, out_dir, "emulator")?;
    in_order(&out, &expect)
}

/// lldb's output for `script` run against the klausscc emulator's
/// gdbserver debugging `elf` (the formatters loaded, the target created
/// and connected first; the program killed after).
fn on_emulator(elf: &Path, script: Vec<String>, out_dir: &Path, name: &str) -> Result<String, String> {
    // A free port (another test may take it before klausscc does: rare).
    let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| format!("no free port: {e}"))?.port();
    let mut server = Command::new(klausscc())
        .arg("--input")
        .arg(elf)
        .arg("--gdbserver")
        .arg(port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't run klausscc: {e}"))?;
    // Wait for "klausscc gdbserver: waiting for a debugger on ..." (on
    // stderr; the UART output is on stdout).
    let stdout = server.stdout.take().unwrap();
    let uart = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut BufReader::new(stdout), &mut v);
        show(&v)
    });
    let stderr = server.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut all = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if line.contains("waiting for a debugger") {
                let _ = tx.send(());
            }
            all.push_str(&line);
            all.push('\n');
        }
        all
    });
    let result = (|| {
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "klausscc's gdbserver didn't start".to_string())?;
        let mut all = vec![format!("command script import {}", formatters().display()), format!("target create {}", elf.display()), format!("gdb-remote {port}")];
        all.extend(script);
        all.push("kill".into());
        lldb(&all, out_dir, name)
    })();
    let _ = server.kill();
    let _ = server.wait();
    let log = reader.join().unwrap_or_default();
    let uart = uart.join().unwrap_or_default();
    result.map_err(|e| format!("{e}\n--- klausscc:\n{log}--- UART:\n{uart}"))
}

/// A breakpoint on a function's name stops after its parameters are
/// stored (milestone X, T21: the stores carry no location, as clang's,
/// so LLVM's `prologue_end` follows them): `frame variable` there shows
/// the parameters' values, a method's `*self` included, on the PC (also
/// a checked build) and, on the emulator's gdbserver, bare metal
/// (tests/debug/entry).
pub fn lldb_entry(out_dir: &Path, baremetal: bool) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/entry");
    let stops = vec![
        "b Counter.bump".to_string(),
        "b Counter.eat".into(),
        "b add".into(),
        "b big".into(),
        "b pick<i64>".into(),
        "b Shape<Square>.area".into(),
    ];
    // In the order main reaches them: bump, add, big, pick, eat, area.
    let looks = [
        "frame variable",
        "frame variable *self",
        "continue",
        "frame variable x y",
        "continue",
        "frame variable",
        "continue",
        "frame variable",
        "continue",
        "frame variable self extra",
        "continue",
        "frame variable self",
        "frame variable *self",
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(i64) k = 7",
        "(Counter) *self = (n = 5, step = 3)",
        "stop reason = breakpoint 3.1",
        "(i64) x = 40",
        "(i64) y = 2",
        "stop reason = breakpoint 4.1",
        "(Big) v = (a = 1, b = 2, c = 3, d = 4)",
        "(i32) k = 9",
        "stop reason = breakpoint 5.1",
        "(i64) a = 11",
        "(i64) b = 22",
        "(bool) first = false",
        "stop reason = breakpoint 2.1",
        "(Counter) self = (n = 26, step = 3)",
        "(i64) extra = 100",
        "stop reason = breakpoint 6.1",
        "(*const Square) self = 0x",
        "(Square) *self = (side = 6)",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let looks: Vec<String> = looks.iter().map(|s| s.to_string()).collect();
    if baremetal {
        let elf = out_dir.join("entry.lldb-emu.elf");
        let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "klausscpu-none", "-o"]).arg(&elf).output().unwrap();
        if !b.status.success() {
            return Err(format!("bare-metal build failed:\n{}", show(&b.stderr)));
        }
        let mut script = stops;
        script.push("continue".into());
        script.extend(looks);
        let out = on_emulator(&elf, script, out_dir, "entry-emu")?;
        return in_order(&out, &expect);
    }
    for checked in [false, true] {
        let exe = out_dir.join(if checked { "entry-checked.lldb-pc" } else { "entry.lldb-pc" });
        let mut b = Command::new(KLC);
        b.arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe);
        if checked {
            b.arg("--checked");
        }
        let b = b.output().unwrap();
        if !b.status.success() {
            return Err(format!("build failed:\n{}", show(&b.stderr)));
        }
        let mut script = vec![format!("command script import {}", formatters().display()), format!("target create {}", exe.display())];
        script.extend(stops.iter().cloned());
        script.push("run".into());
        script.extend(looks.iter().cloned());
        script.push("continue".into());
        let out = lldb(&script, out_dir, if checked { "entry-checked" } else { "entry" })?;
        in_order(&out, &expect)?;
        in_order(&out, &["exited with status = 0".to_string()])?;
    }
    Ok(())
}

/// lldb on the x86_64 `-g` build of tests/debug/modules: a module's
/// function is `geo.norm1` (a breakpoint by that name, and in `bt`), and
/// its types `geo.Point` and `geo.Shape`, which the formatters show as
/// they show the program's own.
pub fn lldb_modules(out_dir: &Path) -> Result<(), String> {
    let src = crate::repo().join("tests/debug/modules/main.kl");
    let exe = out_dir.join("modules.lldb-pc");
    let b = Command::new(KLC).args(["build", src.to_str().unwrap(), "-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "breakpoint set --name geo.norm1".into(),
        "breakpoint set --file geo.kl --line 8".into(),
        "run".into(),
        "continue".into(),
        "bt".into(),
        "frame variable".into(),
        "frame variable *p".into(),
        "up".into(),
        "frame variable p s ps".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        // At the name: the first statement, the parameters stored
        // (milestone X, T21).
        "stop reason = breakpoint 1.1",
        "`geo.norm1(p=0x",
        "s=Rect(6, 7), ps=len=2) at geo.kl:7",
        "stop reason = breakpoint 2.1",
        "`geo.norm1(p=",
        "s=Rect(6, 7), ps=len=2) at geo.kl:",
        "`kl.main at main.kl:11",
        "(*const geo.Point) p = 0x",
        "(geo.Shape) s = Rect(6, 7)",
        "([]const geo.Point) ps = len=2 {",
        "[0] = (x = 3, y = -4)",
        "[1] = (x = 1, y = 2)",
        "(i64) a = 7",
        "(geo.Point) *p = (x = 3, y = -4)",
        "(geo.Point) p = (x = 3, y = -4)",
        "(geo.Shape) s = Rect(6, 7)",
        "(geo.Point[2]) ps = {",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "modules")?;
    in_order(&out, &expect)
}

/// lldb on modules in folders (SELF_HOSTING_PLAN §149): tests/debug/folders' functions, methods and
/// types by their modules' names, `geo.shapes.norm1`, though the program calls the module `sh`.
pub fn lldb_folders(out_dir: &Path) -> Result<(), String> {
    let src = crate::repo().join("tests/debug/folders/main.kl");
    let exe = out_dir.join("folders.lldb-pc");
    let b = Command::new(KLC).args(["build", src.to_str().unwrap(), "-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "breakpoint set --name geo.shapes.norm1".into(),
        "breakpoint set --name geo.shapes.Point.twice".into(),
        "breakpoint set --file shapes.kl --line 9".into(),
        "run".into(),
        "continue".into(),
        "bt".into(),
        "frame variable k".into(),
        "up".into(),
        "frame variable p".into(),
        "continue".into(),
        "bt".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "`geo.shapes.norm1(p=0x",
        "at shapes.kl:7",
        "stop reason = breakpoint 3.1",
        "`geo.shapes.norm1(p=",
        "at shapes.kl:9",
        "`kl.main at main.kl:8",
        "(geo.shapes.Kind) k = Near(3)",
        "(geo.shapes.Point) p = (x = 3, y = -4)",
        "stop reason = breakpoint 2.1",
        "`geo.shapes.Point.twice(self=",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "folders")?;
    in_order(&out, &expect)
}

/// lldb on methods (milestone R): tests/debug/methods has a method of
/// the program's (`Counter.bump`) and of a module's type
/// (`shapes.Rect.area`). Breakpoints by those names (`b Counter.bump`,
/// `breakpoint set --name shapes.Rect.area`) and by line, `bt` showing
/// them so, and `self` and what it points to.
pub fn lldb_methods(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/methods");
    let exe = out_dir.join("methods.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let shapes = std::fs::read_to_string(dir.join("shapes.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "b Counter.bump".into(),
        "breakpoint set --name shapes.Rect.area".into(),
        format!("breakpoint set --file shapes.kl --line {}", line_of(&shapes, "stop")),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "bump")),
        "run".into(),
        "bt".into(),
        "continue".into(),
        "frame variable".into(),
        "frame variable *self".into(),
        "continue".into(),
        "bt".into(),
        "frame variable *self k".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "Breakpoint 1: where = methods.lldb-pc`Counter.bump",
        "Breakpoint 2: where = methods.lldb-pc`shapes.Rect.area",
        "stop reason = breakpoint 2.1",
        "`shapes.Rect.area(self=",
        "at shapes.kl:",
        "`kl.main at main.kl:",
        "stop reason = breakpoint 3.1",
        "(*const shapes.Rect) self = 0x",
        "(i64) a = 12",
        "(shapes.Rect) *self = (w = 3, h = 4)",
        // The name's breakpoint is at the first statement, after the
        // parameters are stored (milestone X, T21): the line's too.
        "stop reason = breakpoint 1.1 4.1",
        "`Counter.bump(self=0x",
        "k=12) at main.kl:12",
        "`kl.main at main.kl:",
        "(Counter) *self = (n = 1)",
        "(i64) k = 12",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "methods")?;
    in_order(&out, &expect)
}

/// lldb on generic code (milestone U): tests/debug/generics has instances
/// of generic functions and types: a breakpoint by an instance's name
/// (`b max<i64>`, which lldb takes as written), a line of a generic body
/// with a location per instance, `bt` naming instances, and the values of
/// instance types (`Stack<i64>`, `Tree<i64>`, `Stack<geo.Point>`).
pub fn lldb_generics(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/generics");
    let exe = out_dir.join("generics.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "b max<i64>".into(),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "max body")),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "depth leaf")),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "bt".into(),
        "continue".into(),
        "frame variable a b".into(),
        "continue".into(),
        "frame variable *t *s".into(),
        "bt".into(),
        "breakpoint disable 3".into(),
        "continue".into(),
        "frame variable t ps".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "Breakpoint 1: where = generics.lldb-pc`max<i64>",
        "Breakpoint 2: 2 locations.",
        "Breakpoint 3: where = generics.lldb-pc`depth<i64>",
        // The name's breakpoint is at the body's first line, after the
        // parameters are stored (milestone X, T21): the line's too.
        "stop reason = breakpoint 1.1 2.1",
        "`max<i64>(a=3, b=4) at main.kl:",
        "`kl.main at main.kl:",
        "stop reason = breakpoint 2.2",
        "(u8) a = 9",
        "(u8) b = 2",
        "stop reason = breakpoint 3.1",
        "(Tree<i64>) *t = Leaf",
        "(Stack<i64>) *s = {",
        "[0] = 5",
        "`depth<i64>(t=Leaf",
        "`depth<i64>(t=",
        "stop reason = breakpoint 4.1",
        "(Tree<i64>) t = Node(",
        "(Stack<geo.Point>) ps = {",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "generics")?;
    in_order(&out, &expect)
}

/// lldb on trait code (milestone W, plan §25.13): an `impl`'s method by
/// its name `Trait<Type>.m`, a module's type's, a provided body's line hit
/// by two instances, `bt` through a trait call, a value in an `impl`.
pub fn lldb_traits(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/traits");
    let exe = out_dir.join("traits.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "b Shape<Square>.area".into(),
        "b Shape<geo.Point>.area".into(),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "provided body")),
        "run".into(),
        "bt".into(),
        "frame variable *self".into(),
        "continue".into(),
        "continue".into(),
        "bt".into(),
        "continue".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "Breakpoint 1: where = traits.lldb-pc`Shape<Square>.area",
        "Breakpoint 2: where = traits.lldb-pc`Shape<geo.Point>.area",
        "Breakpoint 3: 2 locations.",
        "stop reason = breakpoint 3.1",
        "`Shape<Square>.twice(self=",
        "`total<Square>(x=",
        "`kl.main at main.kl:",
        "(Square) *self = (side = 3)",
        "stop reason = breakpoint 1.1",
        "stop reason = breakpoint 3.2",
        "`Shape<geo.Point>.twice(self=",
        "stop reason = breakpoint 2.1",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "traits")?;
    in_order(&out, &expect)
}

/// lldb on `Option` and `Result` (milestone O): tests/debug/option/main.kl
/// has some of each; kl_lldb.py's tagged-union formatter shows them as
/// their variant and value (`Some(3)`, `None`, `Ok(42)`, `Err(Bad)`,
/// `Some("hi")`), each instantiation under its own type name.
pub fn lldb_option(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/option");
    let exe = out_dir.join("option.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable a b r e os w f u v".into(),
        "frame variable --raw b".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(Option<i64>) a = Some(3)",
        "_0 = 3",
        "(Option<i64>) b = None",
        "(Result<i64, text.ParseError>) r = Ok(42)",
        "(Result<i64, text.ParseError>) e = Err(Bad)",
        "(Option<String>) os = Some(\"hi\")",
        "(Option<str>) w = Some(\"word\")",
        "(Option<i64>) f = Some(2)",
        "(Result<(), str>) u = Ok(())",
        "(Result<(), str>) v = Err(\"no\")",
        "(Option<i64>) b = {",
        "tag = None",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "option")?;
    in_order(&out, &expect)
}

/// lldb on several `every` handlers (milestone Q's review):
/// tests/debug/every/main.kl at -O2; a breakpoint in the second is hit, in
/// its body (`every.2`, the symbol `kl_every_body.2`), which the runtime's
/// `every_dispatch` calls (milestone Q2; before, the bodies were inlined
/// into klc's dispatcher, `kl_every_body`).
pub fn lldb_every(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/every");
    let exe = out_dir.join("every.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "-O2", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let line = line_of(&main, "stop");
    let script = vec![
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {line}"),
        "run".into(),
        "bt 2".into(),
        "breakpoint disable 1".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.".to_string(),
        format!("main.kl:{line}"),
        format!("every.2 at main.kl:{line}"),
        "every_dispatch".to_string(),
        "done".to_string(),
        "exited with status = 0".to_string(),
    ]
    .to_vec();
    let out = lldb(&script, out_dir, "every")?;
    in_order(&out, &expect)
}

/// The same program in bare metal, on the emulator's gdbserver: a breakpoint in `main` and one in a
/// handler are hit. (A handler is kept by `@llvm.used`, which made the ELF's OS/ABI GNU: lldb took it for a
/// Linux program and dropped it on connecting, so that no breakpoint in it stopped: build.kl `baremetal`.)
pub fn lldb_every_emulator(out_dir: &Path) -> Result<(), String> {
    let src_path = crate::repo().join("tests/debug/every/main.kl");
    let src = std::fs::read_to_string(&src_path).unwrap();
    let elf = out_dir.join("every.lldb-emu.elf");
    let b = Command::new(KLC).arg("build").arg(&src_path).args(["-g", "--target", "klausscpu-none", "-o"]).arg(&elf).output().unwrap();
    if !b.status.success() {
        return Err(format!("bare-metal build failed:\n{}", show(&b.stderr)));
    }
    let in_main = src.lines().position(|l| l.contains("wait until c")).unwrap() + 1;
    let in_handler = line_of(&src, "stop");
    let script = vec![
        format!("breakpoint set --file main.kl --line {in_main}"),
        format!("breakpoint set --file main.kl --line {in_handler}"),
        "continue".into(),
        "continue".into(),
        "bt 1".into(),
    ];
    let expect = [
        "stop reason = breakpoint 1.".to_string(),
        format!("main.kl:{in_main}"),
        "stop reason = breakpoint 2.".to_string(),
        format!("every.2 at main.kl:{in_handler}"),
    ];
    let out = on_emulator(&elf, script, out_dir, "every-emulator")?;
    in_order(&out, &expect)?;
    let abi = std::fs::read(&elf).map_err(|e| e.to_string())?[7];
    if abi == 0 { Ok(()) } else { Err(format!("the ELF's OS/ABI is {abi}, not 0")) }
}

/// lldb on tuples (milestone Q): tests/debug/tuple/main.kl; kl_lldb.py's
/// tuple formatter shows `(3, 4)`, `(7,)`, `("hi", true)`, and the
/// elements are `_0`, `_1`.
pub fn lldb_tuple(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/tuple");
    let exe = out_dir.join("tuple.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable p n w o".into(),
        "frame variable p._1".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "((i64, i64)) p = (3, 4)",
        "((i64,)) n = (7,)",
        "((str, bool)) w = (\"hi\", true)",
        "(Option<(i64, i64)>) o = Some((1, 2))",
        "(i64) p._1 = 4",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "tuple")?;
    in_order(&out, &expect)
}

/// lldb on view structs (milestone V-b1, plan §37.14):
/// tests/debug/viewstructs/main.kl; a `Lexer` is a struct, its `str` field
/// shown as any str, a view of it as a pointer.
pub fn lldb_viewstructs(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/viewstructs");
    let exe = out_dir.join("viewstructs.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable lx".into(),
        "frame variable lx.src".into(),
        "frame variable *r".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(Lexer) lx = (src = \"let x\", pos = 2)",
        "(str) lx.src = \"let x\"",
        "(Lexer) *r = (src = \"let x\", pos = 2)",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "viewstructs")?;
    in_order(&out, &expect)
}

/// lldb on `x @ p` bindings (milestone Q2): tests/debug/patterns/main.kl;
/// the name of the whole and the names inside it are locals of the arm.
pub fn lldb_patterns(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/patterns");
    let exe = out_dir.join("patterns.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable whole a b".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = ["stop reason = breakpoint 1.1", "(Option<(i64, i64)>) whole = Some((3, 40))", "(i64) a = 3", "(i64) b = 40", "exited with status = 0"].iter().map(|s| s.to_string()).collect();
    let out = lldb(&script, out_dir, "patterns")?;
    in_order(&out, &expect)
}

/// lldb on range values (milestone Q2): tests/debug/range/main.kl; a range
/// is a struct named as written (`Range<i64>`), its fields `start` and
/// `end`, shown by kl_lldb.py's summary as Kl prints it.
pub fn lldb_range(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/range");
    let exe = out_dir.join("range.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable r q s o".into(),
        "frame variable r.end q.start".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(Range<i64>) r = 0..10",
        "(RangeInclusive<u8>) q = 1..=255",
        "(Span) s = {",
        "at = 3..4",
        "(Option<RangeInclusive<i64>>) o = Some(-5..=5)",
        "(i64) r.end = 10",
        "(u8) q.start = 1",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "range")?;
    in_order(&out, &expect)
}

/// lldb on `#[repr(packed(N))]` structs (milestone Q2):
/// tests/debug/packed/main.kl; each field read at its packed offset.
pub fn lldb_packed(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/packed");
    let exe = out_dir.join("packed.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable q.tag q.big q.p.a q.p.b q.p.c".into(),
        "expression -- sizeof(q)".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(u8) q.tag = 7",
        "(u64) q.big = 1234605616436508552",
        "(u8) q.p.a = 1",
        "(u32) q.p.b = 70000",
        "(u64) q.p.c = 9000000000",
        "= 28",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "packed")?;
    in_order(&out, &expect)
}

/// lldb on C unions and bitfields (milestone Q2): tests/debug/unions/main.kl;
/// a union's fields all read the same bytes, a bitfield its own bits.
pub fn lldb_unions(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/unions");
    let exe = out_dir.join("unions.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable n.f n.i fl.ready fl.mode fl.level fl.count fl.tail".into(),
        "frame variable p.kind p.body.i p.flags.level".into(),
        "expression -- sizeof(n) + sizeof(fl) * 100".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(f64) n.f = 2.5",
        "(i64) n.i = 4612811918334230528",
        "(bool:1) fl.ready = true",
        "(u8:3) fl.mode = 5",
        "(i8:4) fl.level = -3",
        "(u32:20) fl.count = 1000",
        "(u16) fl.tail = 9",
        "(u8) p.kind = 2",
        "(i64) p.body.i = 77",
        "(i8:4) p.flags.level = -3",
        "= 808",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "unions")?;
    in_order(&out, &expect)
}

/// lldb on f64 (milestone N): tests/debug/float/main.kl; f64 is a typedef
/// of `double`, and kl_lldb.py's summary writes it as Kl does inside a
/// value (`2.0`, `1e300`).
pub fn lldb_float(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/float");
    let exe = out_dir.join("float.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable x r xs o".into(),
        "expression x * 2".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(f64) x = 1.5",
        "(Reading) r = (volts = -0.25, count = 3)",
        "(f64[3]) xs = ([0] = 0.5, [1] = 2.0, [2] = 1e300)",
        "(Option<f64>) o = Some(6.25)",
        "(f64) $0 = 3.0",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "float")?;
    in_order(&out, &expect)
}

/// lldb across C and Kl (milestone F): tests/debug/ffi/main.kl calls C,
/// which calls back an `export fn`. A breakpoint by file:line in it,
/// `bt` through the C wrapper and the C function to Kl's main, the C
/// frame's locals, a C global Kl declares (`target variable`, from C's
/// debug information; milestone Q2), and `step` from Kl into C.
pub fn lldb_ffi(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/ffi");
    let exe = out_dir.join("ffi.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).arg(dir.join("drive.c")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let src = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let (step, drive) = (line_of(&src, "step"), line_of(&src, "drive"));
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {step}"),
        "run".into(),
        "continue".into(),
        "bt".into(),
        "frame variable p i".into(),
        "target variable calls".into(),
        "up".into(),
        "up".into(),
        "frame variable i total".into(),
        "breakpoint delete 1".into(),
        format!("breakpoint set --file main.kl --line {drive}"),
        "kill".into(),
        "run".into(),
        "step".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1".to_string(),
        format!("kl_step(p=(a = 0, b = 0), i=0) at main.kl:{step}"),
        format!("kl_step(p=(a = 1, b = 10), i=1) at main.kl:{step}"),
        // bt: the Kl function, its C wrapper, C, Kl's main.
        format!("`kl.kl_step(p=(a = 1, b = 10), i=1) at main.kl:{step}"),
        format!("`kl_step at main.kl:{}", step - 1),
        "`c_drive(n=3) at drive.c:12".into(),
        format!("`kl.main at main.kl:{drive}"),
        "(Pair) p = (a = 1, b = 10)".into(),
        "(i64) i = 1".into(),
        "(int64_t) calls = 1".into(),
        "(int64_t) i = 1".into(),
        "(int64_t) total = 0".into(),
        "stop reason = breakpoint 2.1".into(),
        "stop reason = step in".into(),
        "`c_drive(n=3) at drive.c:9".into(),
        "55".into(),
        "exited with status = 0".into(),
    ]
    .to_vec();
    let out = lldb(&script, out_dir, "ffi")?;
    in_order(&out, &expect)
}

/// lldb through klc's helpers (milestone W's review, T20):
/// Milestone A (plan §27.8, AD18, AD39): `next` stops on a closing brace
/// that drops a local, and `step` there steps over klc's drop helper
/// (kl_lldb.py's step-avoid) into the program's `Drop`, which `bt` shows
/// called from the helper at that brace.
pub fn lldb_autodrop(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/autodrop");
    let exe = out_dir.join("autodrop.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let close = line_of(&main, "the block ends");
    let after = line_of(&main, "after the block");
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "last in the block")),
        "run".into(),
        "next".into(),
        "frame info".into(),
        "step".into(),
        "bt".into(),
        "next".into(),
        "next".into(),
        "next".into(),
        "frame info".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1".to_string(),
        format!("main.kl:{close}"),
        "stop reason = step in".to_string(),
        "`Drop<Tok>.drop(self=".to_string(),
        "`drop<Tok> at main.kl".to_string(),
        format!("`kl.main at main.kl:{close}"),
        format!("main.kl:{after}"),
        "exited with status = 0".to_string(),
    ]
    .to_vec();
    let out = lldb(&script, out_dir, "autodrop")?;
    in_order(&out, &expect)
}

/// tests/debug/traits_review_d/main.kl's `drop(x)` runs `Drop<Holder>.drop`
/// from the drop function, and `<` on a derived order a field's own
/// `partial_cmp` from the comparison function; `bt` names each helper for
/// its type.
pub fn lldb_traits_review_d(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/traits_review_d");
    let exe = out_dir.join("traits_review_d.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "in partial_cmp")),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "in drop")),
        "run".into(),
        "bt".into(),
        "continue".into(),
        "bt".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "`PartialOrd<Minor>.partial_cmp(self=",
        "`cmp<Version> at main.kl",
        "`kl.main at main.kl:",
        "stop reason = breakpoint 2.1",
        "`Drop<Holder>.drop(self=",
        "`drop<Holder> at main.kl",
        "`kl.main at main.kl:",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "traits_review_d")?;
    in_order(&out, &expect)
}

/// lldb on generic traits' code (milestone I, plan §28.10;
/// tests/debug/gtraits): a user operator by its name
/// (`ops.Add<V2<i64>,V2<i64>>.add`, `Self` and the trait's arguments), `bt`
/// through it, a provided body of a generic trait hit by two instances
/// (`Scale<i64,i64>.tag`, `Scale<i64,bool>.tag`), and kl_lldb.py's
/// `fixed.Fixed` summary.
pub fn lldb_gtraits(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/gtraits");
    let exe = out_dir.join("gtraits.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "b ops.Add<V2<i64>,V2<i64>>.add".into(),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "provided body")),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "bt".into(),
        "continue".into(),
        "frame variable f v".into(),
        "continue".into(),
        "continue".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "Breakpoint 1: where = gtraits.lldb-pc`ops.Add<V2<i64>,V2<i64>>.add",
        "Breakpoint 2: 2 locations.",
        "stop reason = breakpoint 1.1",
        "`ops.Add<V2<i64>,V2<i64>>.add(self=(x = 1, y = 2), o=(x = 10, y = 20))",
        "`kl.main at main.kl:",
        "stop reason = breakpoint 3.1",
        "(fixed.Fixed) f = 1.5 (bits 98304)",
        "(V2<i64>) v = (x = 11, y = 22)",
        "`Scale<i64,i64>.tag(",
        "`Scale<i64,bool>.tag(",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "gtraits")?;
    in_order(&out, &expect)
}

/// lldb on iteration (milestone I-b, plan §28.10; tests/debug/iter):
/// `step` from a `for`'s line into the `next` it calls
/// (`Iterator<Fib>.next`), `bt` from there back to `main`, a breakpoint
/// in a provided body (`Iterator.count`, by a regular expression) hit by
/// three instances (`Iterator<Fib>.count`, `Iterator<Range<i64>>.count`,
/// `Iterator<iter.Enumerate<Fib>>.count`), and an adapter's value
/// (`iter.Enumerate<Fib>`).
pub fn lldb_iter(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/iter");
    let exe = out_dir.join("iter.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "the loop")),
        "run".into(),
        "step".into(),
        "bt".into(),
        "breakpoint delete 1".into(),
        "breakpoint set --func-regex \"^Iterator<.*>\\.count$\"".into(),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "continue".into(),
        "continue".into(),
        "continue".into(),
        "frame variable e".into(),
        "continue".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "stop reason = step in",
        "`Iterator<Fib>.next(self=",
        "`kl.main at main.kl:",
        "Breakpoint 2: 3 locations.",
        "`Iterator<Fib>.count(self=(a = 0, b = 1, limit = 9)) at prelude.kl:",
        "`Iterator<Range<i64>>.count(self=0..4) at prelude.kl:",
        "(iter.Enumerate<Fib>) e = {",
        "iter = (a = 0, b = 1, limit = 9)",
        "n = 0",
        "`Iterator<iter.Enumerate<Fib>>.count(",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "iter")?;
    in_order(&out, &expect)
}

/// Milestone E (plan §35.9): lldb on E's values: an `iter.Rev` local with
/// its fields, and a `[dyn]String` after `pop` (one shorter, the popped
/// element in the `Option` given out).
pub fn lldb_collect(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/collect");
    let exe = out_dir.join("collect.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop")),
        "run".into(),
        "frame variable r w last".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(iter.Rev<iter.IntoIter<i64>>) r = {",
        "iter = {",
        "v = len=3 cap=4 {",
        "[2] = 3",
        "i = 0",
        "([dyn]String) w = len=1 cap=4 {",
        "[0] = \"a\"",
        "(Option<String>) last = Some(\"b\")",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "collect")?;
    in_order(&out, &expect)
}

/// Milestone J (plan §30.7): lldb on closures: `b main.{closure#0}` by the
/// body's name, a closure given to a function that only calls it hit at
/// each call, `bt` from the body into its caller, and `frame variable` in
/// a body showing the captures by their names (a viewed `var` through its
/// view, with the caller's writes) and the receiver's summary.
pub fn lldb_closures(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/closures");
    let exe = out_dir.join("closures.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "breakpoint set -n \"main.{closure#0}\"".into(),
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "in each")),
        "run".into(),
        "frame variable".into(),
        "bt".into(),
        "continue".into(),
        "continue".into(),
        "frame variable total i".into(),
        "up".into(),
        "continue".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "Breakpoint 1: where = ",
        "`main.{closure#0} + ",
        "stop reason = breakpoint 1.1",
        "`main.{closure#0}(self={closure@main.kl:18:15} total=&0 limit=3, x=1) at main.kl:",
        "(i64) x = 1",
        "(i64) total = 0",
        "(i64) limit = 3",
        "`kl.main at main.kl:21:",
        "stop reason = breakpoint 2.1",
        "`main.{closure#1}(self={closure@main.kl:22:13} total=&4, i=0) at main.kl:23",
        "`main.{closure#1}(self={closure@main.kl:22:13} total=&4, i=1)",
        "(i64) total = 4",
        "(i64) i = 1",
        "`each<{closure@main.kl:22:13}>(n=3, f={closure@main.kl:22:13} total=&4) at main.kl:11",
        "`main.{closure#1}(self={closure@main.kl:22:13} total=&5, i=2)",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "closures")?;
    in_order(&out, &expect)
}

/// Milestone J-b (plan §30.7): a closure given to `map` hit at each value
/// `sum` asks for, `bt` from its body through `Map.next` and
/// `Iterator.sum`, its capture by name; a closure given to `sort_by` hit
/// inside lib/slice.kl's sort.
pub fn lldb_closures_lib(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/closures_lib");
    let exe = out_dir.join("closures_lib.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "breakpoint set -n \"main.{closure#0}\"".into(),
        "breakpoint set -n \"main.{closure#1}\"".into(),
        "run".into(),
        "frame variable".into(),
        "bt 4".into(),
        "continue".into(),
        "continue".into(),
        "continue".into(),
        "bt 3".into(),
        "breakpoint delete -f".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "Breakpoint 1: where = ",
        "`main.{closure#0} + ",
        "`main.{closure#0}(self=*const {closure@main.kl:9:33} k=10, x=1) at main.kl:9",
        "(i64) x = 1",
        "(i64) k = 10",
        "`Iterator<iter.Map<Range<i64>,{closure@main.kl:9:33},i64>>.next(self=",
        "`Iterator<iter.Map<Range<i64>,{closure@main.kl:9:33},i64>>.sum<i64>(",
        "`main.{closure#0}(self=*const {closure@main.kl:9:33} k=10, x=2)",
        "`main.{closure#0}(self=*const {closure@main.kl:9:33} k=10, x=3)",
        "stop reason = breakpoint 2.1",
        "`main.{closure#1}(a=",
        "`$slice.less<i64,{closure@main.kl:11:15}>(",
        "`$slice.insertion<i64,{closure@main.kl:11:15}>(",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "closures_lib")?;
    in_order(&out, &expect)
}

/// Milestone J (the tools review's MINOR 3): a generic closure's instances
/// are distinct DWARF types, so the second instance's captures show with
/// its own layout after the first's were seen.
pub fn lldb_closures_generic(out_dir: &Path) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/closures_generic");
    let exe = out_dir.join("closures_generic.lldb-pc");
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", "x86_64-linux", "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let script = vec![
        format!("command script import {}", formatters().display()),
        format!("target create {}", exe.display()),
        "breakpoint set -n \"pick<i64>.{closure#0}\"".into(),
        "breakpoint set -n \"pick<f64>.{closure#0}\"".into(),
        "run".into(),
        "frame variable a b".into(),
        "continue".into(),
        "frame variable a b".into(),
        "continue".into(),
    ];
    let expect: Vec<String> = [
        "`pick<i64>.{closure#0}(self=*const {closure@main.kl:6:18}<i64> first=true a=10 b=20)",
        "(i64) a = 10",
        "(i64) b = 20",
        "`pick<f64>.{closure#0}(self=*const {closure@main.kl:6:18}<f64> first=false a=1.5 b=2.5)",
        "(f64) a = 1.5",
        "(f64) b = 2.5",
        "exited with status = 0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = lldb(&script, out_dir, "closures_generic")?;
    in_order(&out, &expect)
}

/// Milestone Y (plan §36.6.8, YD43): lldb on trait objects: `frame
/// variable` shows the value behind each (a module's type, a generic
/// trait's object, a `fn` value, a generic adapter chain), `null` for a
/// null one, found through the vtable's DWARF variable (no name parsed);
/// a breakpoint in a method reached through a vtable, the caller above.
/// On the PC and, on the emulator's gdbserver, bare metal (the built
/// review's tools NIT 6).
pub fn lldb_dyn(out_dir: &Path, baremetal: bool) -> Result<(), String> {
    let dir = crate::repo().join("tests/debug/dyn");
    let (exe, target) = if baremetal { (out_dir.join("dyn.lldb-emu.elf"), "klausscpu-none") } else { (out_dir.join("dyn.lldb-pc"), "x86_64-linux") };
    let b = Command::new(KLC).arg("build").arg(dir.join("main.kl")).args(["-g", "--target", target, "-o"]).arg(&exe).output().unwrap();
    if !b.status.success() {
        return Err(format!("build failed:\n{}", show(&b.stderr)));
    }
    let main = std::fs::read_to_string(dir.join("main.kl")).unwrap();
    let shapes = std::fs::read_to_string(dir.join("shapes.kl")).unwrap();
    let mut script = vec![
        format!("breakpoint set --file main.kl --line {}", line_of(&main, "stop") + 1),
        format!("breakpoint set --file shapes.kl --line {}", line_of(&shapes, "in area")),
        if baremetal { "continue".into() } else { "run".into() },
        "frame variable b v k f n it".into(),
        "continue".into(),
        "bt 3".into(),
        "breakpoint delete 2".into(),
    ];
    let mut expect: Vec<String> = [
        "stop reason = breakpoint 1.1",
        "(box dyn shapes.Shape) b = shapes.Sq {",
        "side = 3",
        "(*const dyn shapes.Shape) v = shapes.Sq {",
        "side = 2",
        "(*dyn Sink<i64>) k = Acc {",
        "n = 5",
        "(box dyn Fn(i64) -> i64) f = (",
        "kl.dbl at main.kl:",
        "(box dyn shapes.Shape) n = null",
        "(box dyn Iterator<Item = i64>) it = iter.Filter<Range<i64>, {closure@main.kl:",
        "stop reason = breakpoint 2.1",
        "`shapes.Shape<shapes.Sq>.area(self=",
        "`kl.total(s=shapes.Sq) at main.kl:",
        "`kl.main at main.kl:",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if baremetal {
        let out = on_emulator(&exe, script, out_dir, "dyn-emu")?;
        return in_order(&out, &expect);
    }
    script.push("continue".into());
    expect.push("exited with status = 0".into());
    let mut all = vec![format!("command script import {}", formatters().display()), format!("target create {}", exe.display())];
    all.extend(script);
    let out = lldb(&all, out_dir, "dyn")?;
    in_order(&out, &expect)
}
