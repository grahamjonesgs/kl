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

/// The clang to use for a target. `KLC_CLANG` (x86_64) and
/// `KLC_KLAUSSCPU_CLANG` (KlaussCPU) override the defaults.
fn clang_for(target: Target) -> PathBuf {
    match target {
        Target::X86_64Linux => std::env::var_os("KLC_CLANG").map_or_else(|| PathBuf::from("clang"), PathBuf::from),
        Target::KlausscpuLinux => {
            if let Some(p) = std::env::var_os("KLC_KLAUSSCPU_CLANG") {
                return PathBuf::from(p);
            }
            // The klausscpu-runtime checkout next to this repo provides a
            // wrapper that adds the target and the board's sysroot.
            runtime_dir().join("linux/rustc/klausscpu-clang")
        }
        Target::KlausscpuNone => llvm_bin().join("clang"),
    }
}

/// The klausscpu-runtime checkout: `KLC_KLAUSSCPU_RUNTIME`, else next to
/// this repository.
pub fn runtime_dir() -> PathBuf {
    std::env::var_os("KLC_KLAUSSCPU_RUNTIME")
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../klausscpu-runtime"), PathBuf::from)
}

/// The KlaussCPU LLVM's bin directory: `KLAUSSCPU_LLVM_BIN` (as
/// klausscpu-runtime's Makefiles use it), else klausscpu-llvm/build/bin next
/// to this repository.
pub fn llvm_bin() -> PathBuf {
    std::env::var_os("KLAUSSCPU_LLVM_BIN")
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../klausscpu-llvm/build/bin"), PathBuf::from)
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
    let tmp = TempDir::new().map_err(|e| format!("klc: can't create a temporary directory: {e}"))?;
    let ll_path = tmp.0.join("prog.ll");
    let rt_path = tmp.0.join("klrt.c");
    std::fs::write(&ll_path, ll).map_err(|e| format!("klc: {e}"))?;
    std::fs::write(&rt_path, KLRT_C).map_err(|e| format!("klc: {e}"))?;
    if opts.target == Target::KlausscpuNone {
        return build_baremetal(opts, &tmp.0, &ll_path, &rt_path);
    }

    let clang = clang_for(opts.target);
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
        // The board runs static executables without a dynamic loader setup.
        cmd.arg("-static");
    }
    let status = cmd.status().map_err(|e| format!("klc: can't run {}: {e}", clang.display()))?;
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

/// A bare-metal ELF, linked as klausscpu-runtime's baremetal/Makefile links
/// its programs: crt0 (which halts with main's result in r12), the UART
/// stdio glue and picolibc, at klausscpu.ld's addresses. The runtime's C
/// sources are compiled from that checkout for each build (a fraction of a
/// second); nothing in it is changed.
fn build_baremetal(opts: &BuildOptions, dir: &Path, ll: &Path, klrt: &Path) -> Result<(), String> {
    let rt = runtime_dir();
    let bin = llvm_bin();
    let clang = bin.join("clang");
    let lld = bin.join("ld.lld");
    let picolibc = rt.join("picolibc-install");
    for need in [&clang, &lld, &picolibc.join("lib/libc.a"), &rt.join("klausscpu.ld"), &rt.join("src/crt0.c")] {
        if !need.exists() {
            return Err(format!(
                "klc: {} is missing (bare metal needs klausscpu-llvm's build/bin, or KLAUSSCPU_LLVM_BIN, and a klausscpu-runtime checkout with picolibc-install, or KLC_KLAUSSCPU_RUNTIME)",
                need.display()
            ));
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
