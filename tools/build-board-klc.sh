#!/bin/sh
# tools/build-board-klc.sh [OUTDIR]
#
# Cross-build klc for the board's Linux (klausscpu-linux: KlaussCPU, musl,
# static) into OUTDIR (default build/board), with (SH6h, SELF_HOSTING_PLAN §76):
#   klc, klc-tools               the compiler and its tools (fmt, doc, lsp,
#                                gen-board, test --doc), the Kl programs,
#                                cross-built by the PC's Kl klc
#                                (`klc build --target klausscpu-linux
#                                klk/main.kl` and `klk/tools.kl`); copy both
#                                into one directory on the board's PATH
#                                (/data/bin, say): klc runs klc-tools from
#                                its own directory. They need the board's
#                                clang (/opt/llvm/bin, on PATH in login
#                                shells) and nothing else: the runtime and
#                                libraries (lib/*.kl) are compiled into them
#                                (klk/libtext.kl), and no path of the PC is.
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
# Needs the PC's Kl klc: KLC (default build/klc, which bootstrap/build.sh
# makes), with klausscpu-runtime's clang wrapper beside the checkout (or
# KLC_KLAUSSCPU_CLANG) for the link.
#   KLC_KLAUSSCPU_RUNTIME  the klausscpu-runtime checkout for the kit
#                     (default ../klausscpu-runtime)
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC=$(cd "$ROOT/.." && pwd)
OUT=${1:-$ROOT/build/board}
case $OUT in /*) ;; *) OUT=$(pwd)/$OUT ;; esac
OUT=${OUT%/}
KLC=${KLC:-$ROOT/build/klc}
RT=${KLC_KLAUSSCPU_RUNTIME:-$SRC/klausscpu-runtime}

[ -x "$KLC" ] || { echo "build-board-klc: no klc at $KLC: run bootstrap/build.sh (or set KLC)" >&2; exit 1; }
KLC=$(realpath "$KLC")  # (it runs from $ROOT: a relative KLC is the caller's)
mkdir -p "$OUT"
rm -f "$OUT/klc" "$OUT/klc-tools" "$OUT/klc-baremetal-kit.tar.gz"
# (From the repository root: the IR's source_filename is the relative path, as the PC's.)
# (Both with the sources' digest as their build ID, klk/buildid.kl: the board's klc-tools refuses
# a klc from other sources, D2, SELF_HOSTING_PLAN §101.)
ID=$(cd "$ROOT" && python3 bootstrap/sources_digest.py .)
for pair in "main.kl klc" "tools.kl klc-tools"; do
	set -- $pair
	(cd "$ROOT" && ulimit -v 8000000 && "$KLC" build --target klausscpu-linux --build-id "$ID" "klk/$1" -o "$OUT/$2")
	chmod 755 "$OUT/$2"
	echo "built $OUT/$2 ($(wc -c < "$OUT/$2") bytes)"
done

# The bare-metal kit: the files klc's bare-metal build reads from a
# klausscpu-runtime checkout (klk/build.kl).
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
