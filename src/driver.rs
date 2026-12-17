//! The driver: runs the phases, then clang to build an executable.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::diag::{Diags, Source};
use crate::target::{Mmio, Target};
use crate::modules::Files;
use crate::{check, lower, names};

/// The runtime's source, built into klc so it works from any directory.
pub const KLRT_C: &str = include_str!("../runtime/klrt.c");

/// The libraries `use NAME;` can name, built into klc like the runtime
/// (modules.rs; a file NAME.kl next to the program's comes first).
/// lib/board.kl is generated from klaussCPU's MMIO_MAP.md (`klc gen-board`);
/// the others are written by hand.
const LIBRARIES: &[(&str, &str)] = &[
    ("board", include_str!("../lib/board.kl")),
    ("display", include_str!("../lib/display.kl")),
    ("uart", include_str!("../lib/uart.kl")),
    ("fmt", include_str!("../lib/fmt.kl")),
    ("text", include_str!("../lib/text.kl")),
    ("random", include_str!("../lib/random.kl")),
    ("c", include_str!("../lib/c.kl")),
    ("os", include_str!("../lib/os.kl")),
    ("cpu", include_str!("../lib/cpu.kl")),
    ("atomic", include_str!("../lib/atomic.kl")),
    // SH0: added before `iter`, since CMP_KL and the others below are indexed from the end.
    ("hash", include_str!("../lib/hash.kl")),
    ("collections", include_str!("../lib/collections.kl")),
    ("process", include_str!("../lib/process.kl")),
    ("ascii", include_str!("../lib/ascii.kl")),
    // SH6a: `fs` and `child`, before `iter` for the same reason.
    ("fs", include_str!("../lib/fs.kl")),
    ("child", include_str!("../lib/child.kl")),
    ("iter", include_str!("../lib/iter.kl")),
    ("fixed", include_str!("../lib/fixed.kl")),
    ("ops", include_str!("../lib/ops.kl")),
    ("num", include_str!("../lib/num.kl")),
    ("cmp", include_str!("../lib/cmp.kl")),
];

/// The prelude (milestone W): the traits every file sees, loaded with every
/// program under an internal identity (modules.rs), never `use`d.
pub const PRELUDE_KL: &str = include_str!("../lib/prelude.kl");
/// lib/cmp.kl, which the prelude uses (and `use cmp;` names).
pub const CMP_KL: &str = LIBRARIES[LIBRARIES.len() - 1].1;
/// lib/ops.kl and lib/num.kl (milestone I), loaded with every program.
pub const OPS_KL: &str = LIBRARIES[LIBRARIES.len() - 3].1;
pub const NUM_KL: &str = LIBRARIES[LIBRARIES.len() - 2].1;
/// lib/iter.kl (milestone I-b), loaded with every program.
pub const ITER_KL: &str = LIBRARIES[LIBRARIES.len() - 5].1;

/// lib/slice.kl (milestone J, plan §30.6.4): the sorts' and `retain`'s
/// helpers, loaded (as `$slice`) only for a program that names them.
pub const SLICE_KL: &str = include_str!("../lib/slice.kl");

/// The built-in libraries' names.
pub const LIBRARY_NAMES: [&str; LIBRARIES.len()] = {
    let mut out = [""; LIBRARIES.len()];
    let mut i = 0;
    while i < LIBRARIES.len() {
        out[i] = LIBRARIES[i].0;
        i += 1;
    }
    out
};

/// A file's text, from the disk: None if there is no such file, else the
/// text or why it can't be read.
pub fn read_file(p: &Path) -> Option<Result<String, String>> {
    match std::fs::read(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => Some(Err(e.to_string())),
        Ok(bytes) => Some(String::from_utf8(bytes).map_err(|e| format!("it isn't UTF-8 text (a bad byte at offset {})", e.utf8_error().valid_up_to()))),
    }
}

pub struct BuildOptions {
    pub input: PathBuf,
    /// Where to write the executable (or the IR with `emit_ll`).
    pub output: PathBuf,
    pub target: Target,
    /// How registers are reached (`--mmio`); the target's default if None.
    pub mmio: Option<Mmio>,
    /// Write LLVM IR instead of building an executable.
    pub emit_ll: bool,
    /// clang's optimisation level, 0 to 3.
    pub opt: u8,
    /// Build the runtime with the leak checker (KL_LEAK_CHECK).
    pub leak_check: bool,
    /// A checked build (`--checked`): the generated code checks every
    /// access through a pointer or view, and the runtime's allocator
    /// keeps freed blocks (KL_CHECKED; implies the leak check).
    pub checked: bool,
    /// Debug information (`-g`): DWARF for lldb and gdb.
    pub debug: bool,
    /// C files to compile and link with the program (milestone F).
    pub c_files: Vec<PathBuf>,
    /// Libraries to link (`-l NAME`).
    pub libs: Vec<String>,
    /// The test program of `klc test` (milestone P): the `test fn`s are
    /// built, and run by the index the runtime is given; no `main` needed.
    pub test: bool,
    /// The program's text, when it isn't `input`'s on the disk (`klc test
    /// --doc`'s examples, milestone G); `input` still names it, and its
    /// directory is where its modules are found.
    pub text: Option<String>,
    /// `klc build --lib` (milestone Q2): a static library (`libNAME.a`) for
    /// a C program to link, with no `main`, and a C header of its `export
    /// fn`s beside it.
    pub lib: bool,
}

/// The result of compiling to IR: the IR, and the rendered warnings.
pub struct Compiled {
    pub ll: String,
    pub warnings: String,
    /// The `test fn`s (milestone P), in the order of their indexes in the
    /// test program.
    pub tests: Vec<TestInfo>,
    /// A library's C header (`klc build --lib`, milestone Q2): its `export
    /// fn`s' prototypes; empty for a program.
    pub header: String,
    /// The program loads the library `process`, `fs` or `child`: the runtime needs
    /// `-DKL_PROCESS`.
    pub process: bool,
}

/// A `test fn` of the program (milestone P).
#[derive(Clone, Debug)]
pub struct TestInfo {
    /// `name`, or `module.name`.
    pub name: String,
    /// Where it is declared: `FILE:LINE:COL` of its name.
    pub loc: String,
    /// Its index in the test program (the runtime's `kl_test_index`).
    pub index: usize,
}

/// Compile a Kl file to LLVM IR text. On errors, returns the rendered
/// diagnostics (warnings included).
/// With `debug`, the IR has debug information (`-g`).
pub fn compile_to_ll(input: &Path, text: Option<&str>, target: Target, mmio: Mmio, checked: bool, debug: bool, test: bool, lib: bool) -> Result<Compiled, String> {
    let text = match text {
        Some(t) => t.to_string(),
        None => std::fs::read_to_string(input).map_err(|e| format!("klc: can't read {}: {e}", input.display()))?,
    };
    // The debugger finds the source as this directory and the path given.
    let dir = if debug { Some(std::env::current_dir().map_or_else(|_| ".".to_string(), |d| d.display().to_string())) } else { None };
    compile_text_for(input.display().to_string(), text, target, mmio, checked, dir.as_deref(), test, lib, &Files { library: &library, read: &read_file, context: &[] })
}

/// The text of a library built into klc (`use NAME;`).
pub fn library(name: &str) -> Option<String> {
    LIBRARIES.iter().find(|(n, _)| *n == name).map(|(_, t)| t.to_string())
}

/// Compile source text; `files` gives the text of the modules it uses.
/// `debug` is the directory for debug information (`-g`), if wanted.
/// With `test`, the test program (milestone P); without tests it isn't
/// lowered (the IR is empty).
pub fn compile_text(path: String, text: String, target: Target, mmio: Mmio, checked: bool, debug: Option<&str>, test: bool, files: &Files) -> Result<Compiled, String> {
    compile_text_for(path, text, target, mmio, checked, debug, test, false, files)
}

/// `compile_text`; with `lib`, a library for C (`klc build --lib`,
/// milestone Q2).
#[allow(clippy::too_many_arguments)]
fn compile_text_for(path: String, text: String, target: Target, mmio: Mmio, checked: bool, debug: Option<&str>, test: bool, lib: bool, files: &Files) -> Result<Compiled, String> {
    let Front { src, diags, prog, .. } = front_end_opts(path, text, target, mmio, files, false, test, lib);
    match prog {
        Some(p) if !diags.has_errors() => {
            let tests: Vec<TestInfo> = p
                .tests
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.library)
                .map(|(index, t)| {
                    let (f, line, col) = src.locate(t.span.lo);
                    TestInfo { name: t.name.clone(), loc: format!("{}:{line}:{col}", f.path), index }
                })
                .collect();
            let ll = if test && tests.is_empty() { String::new() } else { lower::lower(&p, &src, target, mmio, checked, debug, test)? };
            let header = if lib { crate::cheader::header(&p, &src.files[0].path) } else { String::new() };
            Ok(Compiled { ll, warnings: diags.render_all(&src), tests, header, process: p.process })
        }
        _ => Err(diags.render_all(&src)),
    }
}

/// What the phases before lowering make of a program.
pub struct Front {
    /// The program's file, then the modules it uses (in the order of
    /// `module.mods.list`).
    pub src: Source,
    pub diags: Diags,
    /// The syntax tree, the modules' items included.
    pub module: crate::ast::Module,
    /// The checked program; None after an error.
    pub prog: Option<crate::hir::Program>,
}

/// Lex, parse, resolve and check (types, ownership and borrows): the
/// program's file and every module it uses. With `module_ok` (the
/// language server, on a document that may be a module), a file without
/// `fn main` is checked as a module rather than rejected.
pub fn front_end(path: String, text: String, target: Target, mmio: Mmio, files: &Files, module_ok: bool) -> Front {
    front_end_for(path, text, target, mmio, files, module_ok, false)
}

/// `front_end`, for the test program of `klc test` when `test` (no `main`
/// needed; milestone P).
pub fn front_end_for(path: String, text: String, target: Target, mmio: Mmio, files: &Files, module_ok: bool, test: bool) -> Front {
    front_end_opts(path, text, target, mmio, files, module_ok, test, false)
}

/// `front_end_for`; with `c_library`, a library for C (`klc build --lib`,
/// milestone Q2): no `main`.
#[allow(clippy::too_many_arguments)]
pub fn front_end_opts(path: String, text: String, target: Target, mmio: Mmio, files: &Files, module_ok: bool, test: bool, c_library: bool) -> Front {
    // (The in-crate tests' inputs, KLC_TEST_CAPTURE: self-hosting SH6a0.)
    #[cfg(test)]
    crate::capture::input("front", "kl", &text, &format!("{path}\t{}\t{:?}\tmodule_ok={module_ok}\ttest={test}\tc_library={c_library}\tfiles={}", target.name(), mmio, files.context.join(",")));
    let mut src = Source::new(path, text);
    let mut diags = Diags::default();
    let module = crate::modules::load(files, &mut src, &mut diags);
    // Lexer and parser errors don't stop name resolution and checking: the
    // parser recovers, so later errors are still worth reporting. Only the
    // items that parsed are checked.
    let library = module_ok && !module.items.iter().any(|i| matches!(i, crate::ast::Item::Fn(f) if f.name.name == "main"));
    let opts = check::CheckOptions { linux_mmio: mmio == Mmio::Linux, baremetal: target == Target::KlausscpuNone, user_mode: target == Target::KlausscpuLinux, library, test, c_library };
    let mut globals = names::collect(&module, opts, &mut diags);
    globals.texts = src.files.iter().map(|f| (f.base, f.text.clone())).collect();
    let prog = check::check(&module, globals, opts, &mut diags);
    move_notes(&module, &mut diags);
    Front { src, diags, module, prog }
}

/// The note for `move |` in a file that names a value `move` (milestone
/// J, plan §30.3): the first error in such a statement says why it isn't a
/// closure.
fn move_notes(module: &crate::ast::Module, diags: &mut Diags) {
    for (region, decl) in &module.move_names {
        if let Some(d) = diags.list.iter_mut().find(|d| !d.warning && d.span.lo >= region.lo && d.span.lo <= region.hi) {
            d.notes.push((Some(*decl), "`move` is an ordinary name in this file, because it is declared (or brought in) here, so `move |` isn't a closure: rename it to write `move` closures".into()));
        }
    }
}

/// The clang that builds hosted programs for `target`:
/// - for the machine klc runs on (x86_64 on the PC, klausscpu-linux on the
///   board, whose /opt/llvm clang targets its own Linux by default):
///   `clang` from PATH, or `KLC_CLANG`;
/// - for the board's Linux from the PC: klausscpu-runtime's
///   `linux/rustc/klausscpu-clang` wrapper (it adds the target and the
///   board's sysroot), or `KLC_KLAUSSCPU_CLANG`.
fn clang_for(target: Target) -> Result<PathBuf, String> {
    let host = crate::target::host();
    if target == host {
        return Ok(std::env::var_os("KLC_CLANG").map_or_else(|| PathBuf::from("clang"), PathBuf::from));
    }
    match target {
        Target::KlausscpuLinux => Ok(std::env::var_os("KLC_KLAUSSCPU_CLANG").map_or_else(|| runtime_dir().join("linux/rustc/klausscpu-clang"), PathBuf::from)),
        _ => Err("klc: this klc runs on the board, which has no x86_64 toolchain: build for `--target klausscpu-linux` (the default) or `klausscpu-none`".into()),
    }
}

/// klc runs on the board (natively, on KlaussCPU's Linux) rather than the
/// PC, where klausscpu-runtime and klausscpu-llvm are checked out next to
/// this repository.
fn on_board() -> bool {
    crate::target::host() == Target::KlausscpuLinux
}

/// The klausscpu-runtime checkout (for bare metal): `KLC_KLAUSSCPU_RUNTIME`,
/// else next to this repository. On the board there is no default (it
/// has no checkout): None.
pub fn runtime_dir_opt() -> Option<PathBuf> {
    match std::env::var_os("KLC_KLAUSSCPU_RUNTIME") {
        Some(d) => Some(PathBuf::from(d)),
        None if on_board() => None,
        None => Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../klausscpu-runtime")),
    }
}

fn runtime_dir() -> PathBuf {
    runtime_dir_opt().unwrap_or_default()
}

/// The KlaussCPU LLVM's bin directory (for bare metal): `KLAUSSCPU_LLVM_BIN`
/// (as klausscpu-runtime's Makefiles use it), else klausscpu-llvm/build/bin
/// next to this repository; on the board, the directory of the `clang` on
/// PATH (/opt/llvm/bin, which has ld.lld too).
pub fn llvm_bin() -> PathBuf {
    if let Some(d) = std::env::var_os("KLAUSSCPU_LLVM_BIN") {
        return PathBuf::from(d);
    }
    if on_board() {
        // The board's clang: KLC_CLANG's directory, or the one on PATH.
        if let Some(dir) = std::env::var_os("KLC_CLANG").and_then(|c| PathBuf::from(c).parent().map(Path::to_path_buf)).filter(|d| !d.as_os_str().is_empty()) {
            return dir;
        }
        let on_path = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).find(|d| is_executable(&d.join("clang"))));
        return on_path.unwrap_or_else(|| PathBuf::from("/opt/llvm/bin"));
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../klausscpu-llvm/build/bin")
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// `p` made absolute against the current directory, for the commands
/// that run in another one (the bare-metal build runs in its temporary
/// directory).
fn absolute(p: PathBuf) -> PathBuf {
    if p.is_absolute() {
        return p;
    }
    std::env::current_dir().map_or(p.clone(), |d| d.join(p))
}

/// A scratch directory, removed when dropped. It is new (never one that
/// exists already, which another user of a shared /tmp could have made
/// and filled with symlinks or files of their own) and private (0700), so
/// nobody else can change what klc writes there before clang reads it.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> std::io::Result<TempDir> {
        use std::os::unix::fs::DirBuilderExt;
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = absolute(std::env::temp_dir());
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        for k in 0..100u32 {
            let n = N.fetch_add(1, Ordering::Relaxed);
            let salt = nanos.wrapping_mul(2654435761).wrapping_add(k.wrapping_mul(40503)) % 1_000_000;
            let dir = base.join(format!("klc-{}-{n}-{salt:06}", std::process::id()));
            match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => return Ok(TempDir(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, format!("no free name for a directory in {}", base.display())))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn build(opts: &BuildOptions) -> Result<(), String> {
    build_program(opts).map(|_| ())
}

/// `build`, giving the program's `test fn`s (milestone P). A test program
/// (`opts.test`) without tests isn't built.
pub fn build_program(opts: &BuildOptions) -> Result<Vec<TestInfo>, String> {
    let mmio = opts.mmio.unwrap_or(opts.target.default_mmio());
    if opts.lib && opts.target == Target::KlausscpuNone {
        return Err(LIB_BAREMETAL.into());
    }
    let Compiled { ll, warnings, tests, header, process } = compile_to_ll(&opts.input, opts.text.as_deref(), opts.target, mmio, opts.checked, opts.debug, opts.test, opts.lib)?;
    eprint!("{warnings}");
    if opts.test && tests.is_empty() {
        return Ok(tests);
    }
    if opts.emit_ll {
        if opts.output == Path::new("-") {
            // (A failed write: an empty message, so `klc build` exits with
            // status 1 saying nothing, KF12.)
            return if crate::out(&ll) { Ok(tests) } else { Err(String::new()) };
        }
        return std::fs::write(&opts.output, ll).map_err(|e| format!("klc: can't write {}: {e}", opts.output.display())).map(|()| tests);
    }
    for c in &opts.c_files {
        if !c.is_file() {
            return Err(format!("klc: can't find the C file {}", c.display()));
        }
    }
    if opts.lib {
        header_replaceable(&header_path(&opts.output))?;
    }
    // Check the toolchain before writing anything.
    let clang = if opts.target == Target::KlausscpuNone { None } else { Some(clang_for(opts.target)?) };
    let tmp = TempDir::new().map_err(|e| format!("klc: can't create a temporary directory: {e}"))?;
    let ll_path = tmp.0.join("prog.ll");
    let rt_path = tmp.0.join("klrt.c");
    std::fs::write(&ll_path, &ll).map_err(|e| format!("klc: {e}"))?;
    std::fs::write(&rt_path, KLRT_C).map_err(|e| format!("klc: {e}"))?;
    if opts.target == Target::KlausscpuNone {
        return build_baremetal(opts, &tmp.0, &ll_path, &rt_path).map(|()| tests);
    }

    let clang = clang.unwrap();
    if opts.lib {
        return build_library(opts, &clang, &tmp.0, &ll_path, &rt_path, mmio, &header, process).map(|()| tests);
    }
    // The program's C files, each compiled on its own (the runtime's -D
    // options below aren't theirs), at the program's level, with -g too.
    let mut objects = Vec::new();
    for (k, c) in opts.c_files.iter().enumerate() {
        let o = tmp.0.join(c_object(k, c));
        let mut cmd = Command::new(&clang);
        cmd.arg(format!("-O{}", opts.opt)).arg("-c").arg(c).arg("-o").arg(&o);
        if opts.debug {
            cmd.arg("-g");
        }
        run_clang(&mut cmd, &clang)?;
        objects.push(o);
    }
    let mut cmd = Command::new(&clang);
    cmd.arg(format!("-O{}", opts.opt))
        // Some host clangs warn about their GCC installation; not ours to fix.
        .arg("-Wno-unknown-warning-option")
        .arg("-Wno-gcc-install-dir-libstdcxx")
        .arg(&ll_path)
        .arg(&rt_path)
        .args(&objects)
        .arg("-o")
        .arg(&opts.output);
    cmd.args(runtime_defines(opts, mmio, process));
    if opts.target == Target::KlausscpuLinux {
        // Static, as when K1 started: the executable runs on any of the
        // board's images (the board's clang links static ones too).
        cmd.arg("-static");
        // A section per function (KF4): a short call (R_KLAUSSCPU_CALL18)
        // reaches ±512 KiB, and lld reaches further through a thunk it
        // can place only between input sections, never inside one, so a
        // module's one .text over ~1 MiB (klk's is 5 MB) failed to link
        // ("InputSection too large for range extension thunk"). The IR is
        // the same; bare metal has had the flag from the start.
        cmd.arg("-ffunction-sections");
    }
    for l in &opts.libs {
        cmd.arg(format!("-l{l}"));
    }
    // Milestone N: f64's methods call the C library's libm (sin, pow, ...),
    // a library of its own under glibc (musl's is in libc).
    if ll.contains("double") && !opts.libs.iter().any(|l| l == "m") {
        cmd.arg("-lm");
    }
    run_clang(&mut cmd, &clang).map(|()| tests)
}

/// The `-D` options runtime/klrt.c is compiled with for a hosted build.
/// The runtime's process helpers (klrt.c's KL_PROCESS part) are compiled only
/// for a program that loads lib/process.kl, fs.kl or child.kl (`Program::process`).

fn runtime_defines(opts: &BuildOptions, mmio: Mmio, process: bool) -> Vec<&'static str> {
    let mut v = Vec::new();
    if process {
        v.push("-DKL_PROCESS");
    }
    if opts.leak_check || opts.checked {
        v.push("-DKL_LEAK_CHECK");
    }
    if opts.checked {
        v.push("-DKL_CHECKED");
    }
    v.push(match mmio {
        Mmio::Linux => "-DKL_MMIO_LINUX",
        _ => "-DKL_MMIO_MOCK",
    });
    v
}

/// Why `klc build --lib` refuses bare metal (milestone Q2).
const LIB_BAREMETAL: &str = "klc: a library for C (--lib) is for x86_64-linux and klausscpu-linux, not bare metal (klausscpu-none)
  a bare-metal C program starts in klausscpu-runtime's crt0, which runs no constructors (Kl's runtime couldn't set itself up) and halts
  when main returns (no leak report); a bare-metal Kl program calls C instead: build it with `fn main` and give klc the C files";

/// `klc build --lib` (milestone Q2): a static library, Rust's `staticlib`,
/// for a C program to link: the program's object (its `export fn`s, and a
/// constructor that sets the runtime up), the runtime's, compiled as for a
/// program, and the C files' objects, in one archive (`opts.output`,
/// `libNAME.a`), with the C header of the exports beside it (`NAME.h`).
fn build_library(opts: &BuildOptions, clang: &Path, dir: &Path, ll: &Path, klrt: &Path, mmio: Mmio, header: &str, process: bool) -> Result<(), String> {
    let mut objects = Vec::new();
    let mut cmd = Command::new(clang);
    let prog = dir.join("prog.o");
    cmd.arg(format!("-O{}", opts.opt)).arg("-Wno-override-module").arg("-c").arg(ll).arg("-o").arg(&prog);
    run_clang(&mut cmd, clang)?;
    objects.push(prog);
    let rt = dir.join("klrt.o");
    let mut cmd = Command::new(clang);
    cmd.arg(format!("-O{}", opts.opt)).arg("-c").arg(klrt).arg("-o").arg(&rt).args(runtime_defines(opts, mmio, process));
    if opts.debug {
        cmd.arg("-g");
    }
    run_clang(&mut cmd, clang)?;
    objects.push(rt);
    for (k, c) in opts.c_files.iter().enumerate() {
        let o = dir.join(c_object(k, c));
        let mut cmd = Command::new(clang);
        cmd.arg(format!("-O{}", opts.opt)).arg("-c").arg(c).arg("-o").arg(&o);
        if opts.debug {
            cmd.arg("-g");
        }
        run_clang(&mut cmd, clang)?;
        objects.push(o);
    }
    // `ar` adds to an archive that is there: start afresh.
    match std::fs::remove_file(&opts.output) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("klc: can't replace {}: {e}", opts.output.display())),
        _ => {}
    }
    run(Command::new(archiver()).arg("rcs").arg(&opts.output).args(&objects))?;
    let h = header_path(&opts.output);
    std::fs::write(&h, header).map_err(|e| format!("klc: can't write {}: {e}", h.display()))
}

/// The words in the first line of every header klc writes.
const HEADER_MARK: &str = "(made by klc build --lib)";

/// `klc build --lib` replaces a header only if klc wrote it (its first line
/// says so): a C helper's own `X.h` beside `X.kl` and `X.c` is the user's
/// (the review of Q2, m3).
fn header_replaceable(h: &Path) -> Result<(), String> {
    let Ok(text) = std::fs::read(h) else { return Ok(()) };
    let first = text.split(|&b| b == b'\n').next().unwrap_or(&[]);
    if String::from_utf8_lossy(first).contains(HEADER_MARK) {
        return Ok(());
    }
    Err(format!(
        "klc: {} is there and klc didn't write it, so `klc build --lib` won't replace it with the library's header\n  = help: name the library with -o, and its header follows: `-o libNAME.a` writes NAME.h (or `-o DIR/libNAME.a`), or remove the file",
        h.display()
    ))
}

/// The library `out`'s C header: `NAME.h` beside `libNAME.a` (`out.h`
/// for an archive not named `lib...`).
pub fn header_path(out: &Path) -> PathBuf {
    let stem = out.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let name = stem.strip_prefix("lib").filter(|n| !n.is_empty()).unwrap_or(&stem);
    out.with_file_name(format!("{name}.h"))
}

/// The archiver for `klc build --lib`: `KLC_AR`, else LLVM's `llvm-ar`
/// (klausscpu-llvm's on the PC, the board's own on the board), else `ar`.
fn archiver() -> PathBuf {
    if let Some(a) = std::env::var_os("KLC_AR") {
        return PathBuf::from(a);
    }
    let llvm = llvm_bin().join("llvm-ar");
    if is_executable(&llvm) {
        return llvm;
    }
    PathBuf::from("ar")
}

/// A C file's object in the temporary directory: numbered, so that two
/// files of one name (in two directories) don't meet.
fn c_object(k: usize, c: &Path) -> String {
    let stem = c.file_stem().map_or_else(|| "c".into(), |s| s.to_string_lossy().into_owned());
    format!("c{k}-{stem}.o")
}

/// Run a hosted build's clang; an error names it (and, on the board, says
/// where the board's clang is).
fn run_clang(cmd: &mut Command, clang: &Path) -> Result<(), String> {
    let status = cmd.status().map_err(|e| {
        let hint = match (e.kind() == std::io::ErrorKind::NotFound && on_board(), std::env::var_os("KLC_CLANG").is_some()) {
            (true, true) => " (KLC_CLANG names it; klc on the board runs the board's clang, /opt/llvm/bin/clang)",
            (true, false) => " (klc on the board runs the board's clang, /opt/llvm/bin/clang: put it on PATH, as login shells do, or set KLC_CLANG)",
            _ => "",
        };
        format!("klc: can't run {}: {e}{hint}", clang.display())
    })?;
    if !status.success() {
        return Err(format!("klc: {} failed ({status})", clang.display()));
    }
    Ok(())
}

/// Run a command; an error names it.
fn run(cmd: &mut Command) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("klc: can't run {}: {e}", cmd.get_program().to_string_lossy()))?;
    if !status.success() {
        return Err(format!("klc: {} failed ({status})", cmd.get_program().to_string_lossy()));
    }
    Ok(())
}

/// Why klc on the board can't build bare metal without help.
const BOARD_BAREMETAL: &str = "klc: bare metal (--target klausscpu-none) needs klausscpu-runtime's start-up code and picolibc, which aren't on the board
  copy a bare-metal kit to the board (tools/build-board-klc.sh makes klc-baremetal-kit.tar.gz: klausscpu.ld, mmio.h, exc.h,
  src/crt0.c, uart_stubs.c, syscalls.c, stdio_handles.c, atomic.c, picolibc-install and lib/libclang_rt.builtins.a) and set KLC_KLAUSSCPU_RUNTIME to its directory";

/// A bare-metal ELF, linked as klausscpu-runtime's baremetal/Makefile links
/// its programs: crt0 (which halts with main's result in r12), the UART
/// stdio glue and picolibc, at klausscpu.ld's addresses. The runtime's C
/// sources are compiled from that checkout for each build (a fraction of a
/// second); nothing in it is changed.
fn build_baremetal(opts: &BuildOptions, dir: &Path, ll: &Path, klrt: &Path) -> Result<(), String> {
    let Some(rt) = runtime_dir_opt() else {
        return Err(BOARD_BAREMETAL.into());
    };
    // The commands run in `dir`: relative paths would point elsewhere.
    let (rt, bin) = (absolute(rt), absolute(llvm_bin()));
    let clang = bin.join("clang");
    let lld = bin.join("ld.lld");
    let picolibc = rt.join("picolibc-install");
    for need in [&clang, &lld, &picolibc.join("lib/libc.a"), &rt.join("klausscpu.ld"), &rt.join("src/crt0.c")] {
        if !need.exists() {
            let what = if on_board() {
                "bare metal needs clang and ld.lld (the directory of the clang on PATH, or KLAUSSCPU_LLVM_BIN) and the bare-metal kit from tools/build-board-klc.sh in KLC_KLAUSSCPU_RUNTIME"
            } else {
                "bare metal needs klausscpu-llvm's build/bin, or KLAUSSCPU_LLVM_BIN, and a klausscpu-runtime checkout with picolibc-install, or KLC_KLAUSSCPU_RUNTIME"
            };
            return Err(format!("klc: {} is missing ({what})", need.display()));
        }
    }
    // klausscpu-runtime's CFLAGS (baremetal/Makefile).
    let cflags = |cmd: &mut Command| {
        cmd.args(["-target", "klausscpu-unknown-elf", "-nostdlib", "-ffunction-sections", "-fdata-sections", "-fPIC"]);
    };
    // The runtime: klrt and the board glue, at -O2 whatever the program's level.
    let mut cmd = Command::new(&clang);
    cflags(&mut cmd);
    cmd.arg("-isystem").arg(picolibc.join("include")).args(["-D__IEEE_LITTLE_ENDIAN", "-D_LDBL_EQ_DBL"]);
    cmd.current_dir(dir).arg("-O2").arg("-c").arg("-I").arg(&rt).arg("-DKL_BAREMETAL").arg(klrt);
    if opts.leak_check || opts.checked {
        cmd.arg("-DKL_LEAK_CHECK");
    }
    if opts.checked {
        cmd.arg("-DKL_CHECKED");
    }
    let mut glue = vec!["crt0.c", "uart_stubs.c", "syscalls.c", "stdio_handles.c"];
    // Atomic read-modify-writes (milestone H) are calls of `__sync_*`, which
    // klausscpu-runtime's src/atomic.c provides (interrupts off around the
    // plain operation, in supervisor mode). Linked when the IR has one, and
    // with the program's C files (which may use C's atomics, or GCC's
    // `__sync_*`, as klausscpu-runtime's own programs always link it):
    // --gc-sections keeps only the functions used.
    let ir = std::fs::read_to_string(dir.join(ll)).unwrap_or_default();
    let has_atomic_c = rt.join("src/atomic.c").exists() && rt.join("exc.h").exists();
    if ir.contains("atomicrmw ") || ir.contains("cmpxchg ") {
        if !has_atomic_c {
            return Err(format!(
                "klc: the program uses atomic operations, and {} lacks src/atomic.c or exc.h (an older bare-metal kit: make a new one with tools/build-board-klc.sh)",
                rt.display()
            ));
        }
        glue.push("atomic.c");
    } else if !opts.c_files.is_empty() && has_atomic_c {
        // (An older kit without it links C files as before.)
        glue.push("atomic.c");
    }
    for f in &glue {
        cmd.arg(rt.join("src").join(f));
    }
    run(&mut cmd)?;
    // The program's C files, with picolibc's headers, at the program's
    // level (the commands run in `dir`: their paths made absolute).
    let mut objects = Vec::new();
    for (k, c) in opts.c_files.iter().enumerate() {
        let o = c_object(k, c);
        let mut cmd = Command::new(&clang);
        cflags(&mut cmd);
        cmd.arg("-isystem").arg(picolibc.join("include")).args(["-D__IEEE_LITTLE_ENDIAN", "-D_LDBL_EQ_DBL"]);
        cmd.current_dir(dir).arg(format!("-O{}", opts.opt)).arg("-c").arg(absolute(c.clone())).arg("-o").arg(&o);
        if opts.debug {
            cmd.arg("-g");
        }
        run(&mut cmd)?;
        objects.push(o);
    }
    // The program.
    let mut cmd = Command::new(&clang);
    cflags(&mut cmd);
    cmd.current_dir(dir).arg("-Wno-override-module").arg(format!("-O{}", opts.opt)).arg("-c").arg(ll).arg("-o").arg(dir.join("prog.o"));
    run(&mut cmd)?;
    let mut cmd = Command::new(&lld);
    cmd.current_dir(dir).arg("-T").arg(rt.join("klausscpu.ld")).arg("--gc-sections").arg("-o").arg(
        if opts.output.is_absolute() { opts.output.clone() } else { std::env::current_dir().map_err(|e| format!("klc: {e}"))?.join(&opts.output) },
    );
    for f in &glue {
        cmd.arg(Path::new(f).with_extension("o"));
    }
    cmd.arg("klrt.o").arg("prog.o").args(&objects);
    // `-l NAME` from picolibc's libraries (libm.a, ...), before its libc.
    if !opts.libs.is_empty() {
        cmd.arg("-L").arg(picolibc.join("lib"));
        for l in &opts.libs {
            cmd.arg(format!("-l{l}"));
        }
    }
    cmd.arg(picolibc.join("lib/libc.a"));
    // Milestone N: KlaussCPU has no FPU, so f64 arithmetic is calls of
    // compiler-rt's soft-float routines (__adddf3, __muldf3, ...), which
    // picolibc's libm uses too: after libc.a. The kit's copy, else the
    // toolchain's (klausscpu-runtime's build-builtins.sh installs it).
    match baremetal_builtins(&rt, &clang) {
        Some(a) => {
            cmd.arg(a);
        }
        None if ir.contains("double") => {
            return Err(format!(
                "klc: the program uses f64, which needs compiler-rt's soft-float routines for KlaussCPU (libclang_rt.builtins.a), and neither {} nor `{} --target=klausscpu-unknown-elf -print-libgcc-file-name` has them: build them with klausscpu-runtime's build-builtins.sh",
                rt.join("lib/libclang_rt.builtins.a").display(),
                clang.display()
            ));
        }
        None => {}
    }
    run(&mut cmd)
}

/// compiler-rt's builtins for bare-metal KlaussCPU (milestone N): the
/// bare-metal kit's `lib/libclang_rt.builtins.a` (tools/build-board-klc.sh),
/// else where the toolchain's clang looks for them, if there.
fn baremetal_builtins(rt: &Path, clang: &Path) -> Option<PathBuf> {
    let kit = rt.join("lib/libclang_rt.builtins.a");
    if kit.is_file() {
        return Some(kit);
    }
    let out = Command::new(clang).args(["--target=klausscpu-unknown-elf", "-rtlib=compiler-rt", "-print-libgcc-file-name"]).output().ok()?;
    let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    p.is_file().then_some(p)
}
