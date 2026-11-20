//! The driver: runs the phases, then clang to build an executable.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::diag::{Diags, Source};
use crate::target::Target;
use crate::{check, lexer, lower, names, parser};

/// The runtime's source, built into klc so it works from any directory.
const KLRT_C: &str = include_str!("../runtime/klrt.c");

pub struct BuildOptions {
    pub input: PathBuf,
    /// Where to write the executable (or the IR with `emit_ll`).
    pub output: PathBuf,
    pub target: Target,
    /// Write LLVM IR instead of building an executable.
    pub emit_ll: bool,
    /// clang's optimisation level, 0 to 3.
    pub opt: u8,
    /// Build the runtime with the leak checker (KL_LEAK_CHECK).
    pub leak_check: bool,
}

/// Compile a Kl file to LLVM IR text. On errors, returns the rendered
/// diagnostics.
pub fn compile_to_ll(input: &Path, target: Target) -> Result<String, String> {
    let text = std::fs::read_to_string(input).map_err(|e| format!("klc: can't read {}: {e}", input.display()))?;
    let src = Source::new(input.display().to_string(), text);
    let mut diags = Diags::default();
    let tokens = lexer::lex(&src.text, &mut diags);
    let module = parser::parse(tokens, &mut diags);
    // Lexer and parser errors don't stop name resolution and checking: the
    // parser recovers, so later errors are still worth reporting. Only the
    // items that parsed are checked.
    let globals = names::collect(&module, &mut diags);
    let prog = check::check(&module, globals, &mut diags);
    match prog {
        Some(p) if !diags.has_errors() => Ok(lower::lower(&p, &src, target)),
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
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../klausscpu-runtime/linux/rustc/klausscpu-clang")
        }
    }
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
    let ll = compile_to_ll(&opts.input, opts.target)?;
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
