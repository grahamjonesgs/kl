#!/bin/sh
# tools/build-board-klc.sh [OUTDIR]
#
# Cross-build klc to run on the board's Linux (klausscpu-unknown-linux-musl,
# static) into OUTDIR (default target/klc-board), with:
#   klc                          the compiler; copy it to the board's PATH
#                                (/data/bin, say). It needs the board's
#                                clang (/opt/llvm/bin, on PATH in login
#                                shells) and nothing else: the runtime and
#                                libraries (lib/*.kl) are compiled into it.
#   klc-baremetal-kit.tar.gz     what `--target klausscpu-none` needs from
#                                klausscpu-runtime (klausscpu.ld, mmio.h,
#                                exc.h, the start-up code and atomic.c in
#                                src/, and picolibc-install's headers, libc.a
#                                and libm.a), and lib/libclang_rt.builtins.a,
#                                compiler-rt's soft-float routines for f64
#                                (milestone N);
#                                unpack it on the board and point
#                                KLC_KLAUSSCPU_RUNTIME at it. Optional.
#
# Needs the KlaussCPU Rust cross-compiler (a host rustc that knows the
# target klausscpu-unknown-linux-musl and has its std) and klausscpu-runtime's
# clang wrapper as the linker:
#   KLC_BOARD_RUSTC   default ../klausscpu-p5-rust-build/klausscpu-rust/build-cross/
#                     x86_64-unknown-linux-gnu/stage1/bin/rustc
#   KLC_BOARD_LINKER  default ../klausscpu-runtime/linux/rustc/klausscpu-clang
#   KLC_KLAUSSCPU_RUNTIME  the klausscpu-runtime checkout for the kit
#                     (default ../klausscpu-runtime)
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC=$(cd "$ROOT/.." && pwd)
OUT=${1:-$ROOT/target/klc-board}
case $OUT in /*) ;; *) OUT=$(pwd)/$OUT ;; esac
OUT=${OUT%/}
RUSTC_BOARD=${KLC_BOARD_RUSTC:-$SRC/klausscpu-p5-rust-build/klausscpu-rust/build-cross/x86_64-unknown-linux-gnu/stage1/bin/rustc}
LINKER=${KLC_BOARD_LINKER:-$SRC/klausscpu-runtime/linux/rustc/klausscpu-clang}
RT=${KLC_KLAUSSCPU_RUNTIME:-$SRC/klausscpu-runtime}
T=klausscpu-unknown-linux-musl

for f in "$RUSTC_BOARD" "$LINKER"; do
	[ -x "$f" ] || { echo "build-board-klc: $f is missing (see the top of this script)" >&2; exit 1; }
done

# Its own target directory, so the PC's builds (another rustc) stay as they are.
RUSTC=$RUSTC_BOARD CARGO_TARGET_KLAUSSCPU_UNKNOWN_LINUX_MUSL_LINKER=$LINKER \
	cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target $T --target-dir "$ROOT/target/board" --bin klc
mkdir -p "$OUT"
cp "$ROOT/target/board/$T/release/klc" "$OUT/klc"
chmod 755 "$OUT/klc"
rm -f "$OUT/klc-baremetal-kit.tar.gz"
echo "built $OUT/klc ($(wc -c < "$OUT/klc") bytes)"

# The bare-metal kit: the files klc's bare-metal build reads from a
# klausscpu-runtime checkout (src/driver.rs, build_baremetal).
if [ -f "$RT/picolibc-install/lib/libc.a" ]; then
	W=$(mktemp -d)
	trap 'rm -rf "$W"' EXIT
	K=$W/klc-baremetal-kit
	mkdir -p "$K/src" "$K/picolibc-install/lib"
	cp "$RT/klausscpu.ld" "$RT/mmio.h" "$RT/exc.h" "$K/"
	# atomic.c: the __sync_* functions of atomic operations (milestone H).
	for f in crt0.c uart_stubs.c syscalls.c stdio_handles.c atomic.c; do
		cp "$RT/src/$f" "$K/src/"
	done
	cp -r "$RT/picolibc-install/include" "$K/picolibc-install/"
	# libc, and libm for `-l m` (klc links -l NAME from this directory).
	cp "$RT/picolibc-install/lib/libc.a" "$RT/picolibc-install/lib/libm.a" "$K/picolibc-install/lib/"
	# f64 (milestone N): compiler-rt's soft-float routines for bare-metal
	# KlaussCPU, as the PC's toolchain has them (klausscpu-runtime's
	# build-builtins.sh), which the board's own clang may lack.
	LLVM_BIN=${KLAUSSCPU_LLVM_BIN:-$SRC/klausscpu-llvm/build/bin}
	B=$("$LLVM_BIN/clang" --target=klausscpu-unknown-elf -rtlib=compiler-rt -print-libgcc-file-name 2>/dev/null || true)
	if [ -f "$B" ]; then
		mkdir -p "$K/lib"
		cp "$B" "$K/lib/libclang_rt.builtins.a"
	else
		echo "note: no compiler-rt builtins for klausscpu-unknown-elf ($B): the kit can't build f64 programs" >&2
	fi
	chmod -R go-w "$K"
	# Owned by root in the archive: unpacked as root on the board, it
	# mustn't belong to whichever board user has the PC user's uid.
	tar -C "$W" --owner=0 --group=0 --numeric-owner -czf "$OUT/klc-baremetal-kit.tar.gz" klc-baremetal-kit
	echo "built $OUT/klc-baremetal-kit.tar.gz"
else
	echo "note: no $RT/picolibc-install, so no bare-metal kit"
fi
