//! Compilation targets. The generated IR is identical for all targets apart
//! from the `target datalayout` and `target triple` lines, how device
//! registers are reached (Mmio), and calls to and from C (src/cabi.rs: the
//! only target-specific attributes).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    X86_64Linux,
    KlausscpuLinux,
    /// Bare metal: klausscpu-runtime's crt0, picolibc and the UART.
    KlausscpuNone,
}

/// How a program reaches device registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mmio {
    /// A volatile 64-bit load or store at the register's address (bare
    /// metal).
    Direct,
    /// A call into the runtime, which asks /dev/klausscpu-mmio (Linux on
    /// the board). Only the registers the driver whitelists can be used.
    Linux,
    /// A call into the runtime's mock: a register file in memory and a log
    /// of every access (tests on x86_64).
    Mock,
}

impl Mmio {
    pub fn from_name(s: &str) -> Option<Mmio> {
        match s {
            "linux" => Some(Mmio::Linux),
            "mock" => Some(Mmio::Mock),
            _ => None,
        }
    }
}

impl Target {
    pub fn from_name(s: &str) -> Option<Target> {
        match s {
            "x86_64-linux" => Some(Target::X86_64Linux),
            "klausscpu-linux" => Some(Target::KlausscpuLinux),
            "klausscpu-none" => Some(Target::KlausscpuNone),
            _ => None,
        }
    }

    /// The name `--target` takes.
    pub fn name(self) -> &'static str {
        match self {
            Target::X86_64Linux => "x86_64-linux",
            Target::KlausscpuLinux => "klausscpu-linux",
            Target::KlausscpuNone => "klausscpu-none",
        }
    }

    /// The LLVM triple, matching what each target's clang uses.
    pub fn triple(self) -> &'static str {
        match self {
            Target::X86_64Linux => "x86_64-pc-linux-gnu",
            Target::KlausscpuLinux => "klausscpu-unknown-linux-musl",
            Target::KlausscpuNone => "klausscpu-unknown-unknown-elf",
        }
    }

    /// The LLVM data layout, copied from each target's clang
    /// (`clang -S -emit-llvm` on a C file). KlaussCPU: little endian, ELF
    /// mangling, 64-bit pointers, 64-bit aligned i64, native widths 32 and
    /// 64 (LP64).
    pub fn datalayout(self) -> &'static str {
        match self {
            Target::X86_64Linux => {
                "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128"
            }
            Target::KlausscpuLinux | Target::KlausscpuNone => "e-m:e-p:64:64-i64:64-n32:64",
        }
    }

    /// The default way to reach registers: directly on bare metal, through
    /// the driver on the board's Linux, the mock on the PC.
    pub fn default_mmio(self) -> Mmio {
        match self {
            Target::X86_64Linux => Mmio::Mock,
            Target::KlausscpuLinux => Mmio::Linux,
            Target::KlausscpuNone => Mmio::Direct,
        }
    }
}

/// KlaussCPU's interrupt controller (MMIO_MAP.md "Timers / interrupts"):
/// klc's start-up code installs handlers and starts `every`'s timer here,
/// whether or not the program `use`s board.
pub const INT_MASK: u64 = 0xF00F_0000;
/// INT_VEC0; source n's vector is at `INT_VEC0 + 8 * n`.
pub const INT_VEC0: u64 = 0xF00F_0010;
pub const TIMER_PERIOD: u64 = 0xF00F_0030;
/// TIMER_PERIOD counts cycles of the 100 MHz clock.
pub const CYCLES_PER_MS: u64 = 100_000;

/// The default target (`--target` absent). The plan makes the board the
/// default; tests pass `--target x86_64-linux` explicitly. It is the same
/// when klc runs on the board, where it is also the host.
pub const DEFAULT: Target = Target::KlausscpuLinux;

/// The machine klc runs on: the board's Linux when klc was built for
/// KlaussCPU (tools/build-board-klc.sh), else the PC. `KLC_HOST`
/// (`x86_64-linux` or `klausscpu-linux`) pretends otherwise, so that the
/// board's behaviour can be tested on the PC.
pub fn host() -> Target {
    if let Some(t) = std::env::var("KLC_HOST").ok().and_then(|h| Target::from_name(&h)).filter(|t| *t != Target::KlausscpuNone) {
        return t;
    }
    if std::env::consts::ARCH == "klausscpu" { Target::KlausscpuLinux } else { Target::X86_64Linux }
}
