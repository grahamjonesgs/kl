//! Compilation targets. The generated IR is identical for all targets apart
//! from the `target datalayout` and `target triple` lines; the IR uses no
//! target-specific attributes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    X86_64Linux,
    KlausscpuLinux,
}

impl Target {
    pub fn from_name(s: &str) -> Option<Target> {
        match s {
            "x86_64-linux" => Some(Target::X86_64Linux),
            "klausscpu-linux" => Some(Target::KlausscpuLinux),
            _ => None,
        }
    }

    /// The LLVM triple, matching what each target's clang uses.
    pub fn triple(self) -> &'static str {
        match self {
            Target::X86_64Linux => "x86_64-pc-linux-gnu",
            Target::KlausscpuLinux => "klausscpu-unknown-linux-musl",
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
            Target::KlausscpuLinux => "e-m:e-p:64:64-i64:64-n32:64",
        }
    }
}

/// The default target (`--target` absent). The plan makes the board the
/// default; tests pass `--target x86_64-linux` explicitly.
pub const DEFAULT: Target = Target::KlausscpuLinux;
