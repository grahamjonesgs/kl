//! The driver: runs the phases, then clang to build an executable.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::diag::{Diags, Source};
use crate::target::{Mmio, Target};
use crate::{check, lexer, lower, names, parser};

/// The runtime's source, built into klc so it works from any directory.
const KLRT_C: &str = include_str!("../runtime/klrt.c");

/// The libraries `use NAME;` can name, built into klc like the runtime.
/// lib/board.kl is generated from klaussCPU's MMIO_MAP.md (`klc gen-board`).
const LIBRARIES: &[(&str, &str)] = &[("board", include_str!("../lib/board.kl"))];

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
}

/// The result of compiling to IR: the IR, and the rendered warnings.
pub struct Compiled {
    pub ll: String,
    pub warnings: String,
}

/// Compile a Kl file to LLVM IR text. On errors, returns the rendered
/// diagnostics (warnings included).
pub fn compile_to_ll(input: &Path, target: Target, mmio: Mmio) -> Result<Compiled, String> {
    let text = std::fs::read_to_string(input).map_err(|e| format!("klc: can't read {}: {e}", input.display()))?;
    compile_text(input.display().to_string(), text, target, mmio, &|n| {
        LIBRARIES.iter().find(|(name, _)| *name == n).map(|(_, t)| t.to_string())
    })
}

/// Compile source text; `library` gives the text of a library `use`d.
pub fn compile_text(
    path: String,
    text: String,
    target: Target,
    mmio: Mmio,
    library: &dyn Fn(&str) -> Option<String>,
) -> Result<Compiled, String> {
    let mut src = Source::new(path, text);
    let mut diags = Diags::default();
    let tokens = lexer::lex(&src.files[0].text, 0, &mut diags);
    let mut module = parser::parse(tokens, &mut diags);
    // `use NAME;`: the library's items join the program's.
    let mut used: Vec<String> = Vec::new();
    for u in std::mem::take(&mut module.uses) {
        if used.contains(&u.name) {
            diags.error(u.span, format!("`use {};` appears twice", u.name));
            continue;
        }
        used.push(u.name.clone());
        let Some(lib) = library(&u.name) else {
            let known: Vec<_> = LIBRARIES.iter().map(|(n, _)| format!("`{n}`")).collect();
            diags.push(
                crate::diag::Diag::error(u.span, format!("unknown library `{}`", u.name))
                    .note(None, format!("klc's libraries are: {}", known.join(", "))),
            );
            continue;
        };
        let base = src.add(format!("lib/{}.kl", u.name), lib);
        let tokens = lexer::lex(&src.files.last().unwrap().text, base, &mut diags);
        let lm = parser::parse(tokens, &mut diags);
        module.items.extend(lm.items);
        module.broken.extend(lm.broken);
        for nested in lm.uses {
            diags.error(nested.span, "a library can't `use` another library");
        }
    }
    // Lexer and parser errors don't stop name resolution and checking: the
    // parser recovers, so later errors are still worth reporting. Only the
    // items that parsed are checked.
    let globals = names::collect(&module, &mut diags);
    let opts = check::CheckOptions { linux_mmio: mmio == Mmio::Linux, baremetal: target == Target::KlausscpuNone };
    let prog = check::check(&module, globals, opts, &mut diags);
    match prog {
        Some(p) if !diags.has_errors() => Ok(Compiled { ll: lower::lower(&p, &src, target, mmio), warnings: diags.render_all(&src) }),
        _ => Err(diags.render_all(&src)),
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
        let on_path = std::env::var_os("PATH")
            .and_then(|p| std::env::split_paths(&p).find(|d| d.join("clang").is_file()));
        return on_path.unwrap_or_else(|| PathBuf::from("/opt/llvm/bin"));
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../klausscpu-llvm/build/bin")
}

/// A scratch directory, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<TempDir> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("klc-{}-{}", std::process::id(), n));
        std::fs::create_dir_all(&dir)?;
        Ok(TempDir(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn build(opts: &BuildOptions) -> Result<(), String> {
    let mmio = opts.mmio.unwrap_or(opts.target.default_mmio());
    let Compiled { ll, warnings } = compile_to_ll(&opts.input, opts.target, mmio)?;
    eprint!("{warnings}");
    if opts.emit_ll {
        if opts.output == Path::new("-") {
            print!("{ll}");
            return Ok(());
        }
        return std::fs::write(&opts.output, ll).map_err(|e| format!("klc: can't write {}: {e}", opts.output.display()));
    }
    // Check the toolchain before writing anything.
    let clang = if opts.target == Target::KlausscpuNone { None } else { Some(clang_for(opts.target)?) };
    let tmp = TempDir::new().map_err(|e| format!("klc: can't create a temporary directory: {e}"))?;
    let ll_path = tmp.0.join("prog.ll");
    let rt_path = tmp.0.join("klrt.c");
    std::fs::write(&ll_path, ll).map_err(|e| format!("klc: {e}"))?;
    std::fs::write(&rt_path, KLRT_C).map_err(|e| format!("klc: {e}"))?;
    if opts.target == Target::KlausscpuNone {
        return build_baremetal(opts, &tmp.0, &ll_path, &rt_path);
    }

    let clang = clang.unwrap();
    let mut cmd = Command::new(&clang);
    cmd.arg(format!("-O{}", opts.opt))
        // Some host clangs warn about their GCC installation; not ours to fix.
        .arg("-Wno-unknown-warning-option")
        .arg("-Wno-gcc-install-dir-libstdcxx")
        .arg(&ll_path)
        .arg(&rt_path)
        .arg("-o")
        .arg(&opts.output);
    if opts.leak_check {
        cmd.arg("-DKL_LEAK_CHECK");
    }
    cmd.arg(match mmio {
        Mmio::Linux => "-DKL_MMIO_LINUX",
        _ => "-DKL_MMIO_MOCK",
    });
    if opts.target == Target::KlausscpuLinux {
        // Static, as when K1 started: the executable runs on any of the
        // board's images (the board's clang links static ones too).
        cmd.arg("-static");
    }
    let status = cmd.status().map_err(|e| {
        let hint = if e.kind() == std::io::ErrorKind::NotFound && on_board() {
            " (klc on the board runs the board's clang, /opt/llvm/bin/clang: put it on PATH, as login shells do, or set KLC_CLANG)"
        } else {
            ""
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
  copy a bare-metal kit to the board (tools/build-board-klc.sh makes klc-baremetal-kit.tar.gz: klausscpu.ld, mmio.h,
  src/crt0.c, uart_stubs.c, syscalls.c, stdio_handles.c and picolibc-install) and set KLC_KLAUSSCPU_RUNTIME to its directory";

/// A bare-metal ELF, linked as klausscpu-runtime's baremetal/Makefile links
/// its programs: crt0 (which halts with main's result in r12), the UART
/// stdio glue and picolibc, at klausscpu.ld's addresses. The runtime's C
/// sources are compiled from that checkout for each build (a fraction of a
/// second); nothing in it is changed.
fn build_baremetal(opts: &BuildOptions, dir: &Path, ll: &Path, klrt: &Path) -> Result<(), String> {
    let Some(rt) = runtime_dir_opt() else {
        return Err(BOARD_BAREMETAL.into());
    };
    let bin = llvm_bin();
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
    if opts.leak_check {
        cmd.arg("-DKL_LEAK_CHECK");
    }
    let glue = ["crt0.c", "uart_stubs.c", "syscalls.c", "stdio_handles.c"];
    for f in glue {
        cmd.arg(rt.join("src").join(f));
    }
    run(&mut cmd)?;
    // The program.
    let mut cmd = Command::new(&clang);
    cflags(&mut cmd);
    cmd.current_dir(dir).arg("-Wno-override-module").arg(format!("-O{}", opts.opt)).arg("-c").arg(ll).arg("-o").arg(dir.join("prog.o"));
    run(&mut cmd)?;
    let mut cmd = Command::new(&lld);
    cmd.current_dir(dir).arg("-T").arg(rt.join("klausscpu.ld")).arg("--gc-sections").arg("-o").arg(
        if opts.output.is_absolute() { opts.output.clone() } else { std::env::current_dir().map_err(|e| format!("klc: {e}"))?.join(&opts.output) },
    );
    for f in glue {
        cmd.arg(Path::new(f).with_extension("o"));
    }
    cmd.arg("klrt.o").arg("prog.o").arg(picolibc.join("lib/libc.a"));
    run(&mut cmd)
}
