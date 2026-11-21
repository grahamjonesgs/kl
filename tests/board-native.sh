#!/bin/sh
# tests/board-native.sh [OUTDIR]
#
# klc on the board (K6): build klc for the board's Linux
# (tools/build-board-klc.sh) and a directory OUTDIR (default
# target/kl-native) with a tarball of it, OUTDIR.tar.gz, holding:
#   klc                        the compiler, built for KlaussCPU
#   klc-baremetal-kit.tar.gz   the bare-metal kit (if it could be made)
#   NAME.kl                    test programs from tests/run and tests/hw
#   MANIFEST                   NAME EXPECTED-EXIT [klc flags...] per program
#   NAME.out, NAME.stderr      the expected stdout, stderr substrings
#   check.sh                   compiles each program with the board's klc
#                              (which runs /opt/llvm's clang), runs it and
#                              compares; then klc's own checks: `klc run`,
#                              --emit-ll, a compile error, the x86_64 and
#                              bare-metal errors, and a bare-metal build
#                              with the kit
#
# It doesn't touch the board. Then, from the PC:
#   scp target/kl-native.tar.gz root@board:/data/
#   ssh root@board 'cd /data && tar xzf kl-native.tar.gz && sh kl-native/check.sh'
# (a login shell has /opt/llvm/bin on PATH; check.sh adds it if not).
# The hw-* program uses /dev/klausscpu-mmio, so run check.sh as root.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${1:-$ROOT/target/kl-native}
case $OUT in /*) ;; *) OUT=$(pwd)/$OUT ;; esac

rm -rf "$OUT" "$OUT.tar.gz"
mkdir -p "$OUT"
"$ROOT/tools/build-board-klc.sh" "$OUT"
REV=$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)
{
	echo "# klc on the board: kl $REV, built $(date '+%Y-%m-%d %H:%M')"
	echo "# NAME EXPECTED-EXIT [klc flags]"
} > "$OUT/MANIFEST"

cd "$ROOT/tests"
for src in run/hello.kl run/structs.kl run/enums.kl run/tagged_unions.kl \
	run/string_builder.kl run/dyn_sort.kl run/match_review.kl run/heap.kl \
	run/oob_panic.kl run/every_print.kl hw/wait_change_board.kl; do
	case $src in
	hw/*) name=hw-$(basename "$src" .kl) ;;
	*) name=$(basename "$src" .kl) ;;
	esac
	cp "$src" "$OUT/$name.kl"
	exit_status=$(sed -n 's|^[[:space:]]*// exit:[[:space:]]*||p' "$src" | tail -n 1)
	flags=$(sed -n 's|^[[:space:]]*// flags:||p' "$src" | tr '\n' ' ')
	sed -n 's|^[[:space:]]*// out: \{0,1\}||p' "$src" > "$OUT/$name.out"
	# Panic messages name the file as klc was given it: NAME.kl here.
	sed -n 's|^[[:space:]]*// stderr:[[:space:]]*||p' "$src" | sed "s|$(basename "$src")|$name.kl|" > "$OUT/$name.stderr"
	[ -s "$OUT/$name.stderr" ] || rm "$OUT/$name.stderr"
	echo "$name ${exit_status:-0} $flags" >> "$OUT/MANIFEST"
done
# Something that doesn't compile, for the diagnostics.
printf 'fn main() {\n    let x: i32 = 1;\n    let y: i64 = x;\n}\n' > "$OUT/bad.kl"

cat > "$OUT/check.sh" <<'CHECK'
#!/bin/sh
# Compile and run the Kl test programs with the board's own klc.
# Usage: sh check.sh [NAME...]   (default: all, then klc's own checks)
cd "$(dirname "$0")" || exit 1
HERE=$(pwd)
KLC=$HERE/klc
case ":$PATH:" in *:/opt/llvm/bin:*) ;; *) PATH=/opt/llvm/bin:$PATH ;; esac
command -v clang > /dev/null || echo "note: no clang on PATH; klc needs the board's /opt/llvm toolchain"
[ "$(id -u)" = 0 ] || echo "note: not root, so the hw-* program will fail (it needs /dev/klausscpu-mmio)"
T=${TMPDIR:-/tmp}/kl-native.$$
mkdir -p "$T"
pass=0
fail=0
failed=
ok() {
	pass=$((pass + 1))
	echo "ok    $1"
}
bad() {
	fail=$((fail + 1))
	failed="$failed $1"
	echo "FAIL  $1: $2"
}
"$KLC" --help > /dev/null 2>&1 && ok "klc --help" || bad "klc --help" "klc doesn't run"
while read -r name want flags; do
	case $name in '#'* | '') continue ;; esac
	if [ $# -gt 0 ]; then
		case " $* " in *" $name "*) ;; *) continue ;; esac
	fi
	start=$(date +%s)
	# shellcheck disable=SC2086 # the flags are split on purpose
	if ! "$KLC" build "$name.kl" -o "$T/$name" $flags 2> "$T/$name.build"; then
		bad "$name" "klc build failed"
		sed 's/^/  /' "$T/$name.build"
		continue
	fi
	built=$(( $(date +%s) - start ))
	"$T/$name" > "$T/$name.got" 2> "$T/$name.err"
	got=$?
	why=
	cmp -s "$T/$name.got" "$name.out" || why="$why stdout"
	[ "$got" = "$want" ] || why="$why exit($got, want $want)"
	if [ -f "$name.stderr" ]; then
		while IFS= read -r pat; do
			grep -qF -- "$pat" "$T/$name.err" || why="$why stderr"
		done < "$name.stderr"
	fi
	if [ -z "$why" ]; then
		ok "$name (built in ${built} s)"
	else
		bad "$name" "$why"
		case $why in *stdout*)
			echo "  --- expected stdout"; sed 's/^/  /' "$name.out"
			echo "  --- got"; sed 's/^/  /' "$T/$name.got" ;;
		esac
		[ -s "$T/$name.err" ] && { echo "  --- stderr"; sed 's/^/  /' "$T/$name.err"; }
	fi
done < MANIFEST

if [ $# -eq 0 ]; then
	# klc run: builds for this machine (klausscpu-linux) and runs.
	out=$("$KLC" run hello.kl 2>&1)
	[ "$out" = "$(cat hello.out)" ] && ok "klc run" || bad "klc run" "got: $out"
	# The IR, without clang.
	"$KLC" build hello.kl --emit-ll -o - 2>&1 | grep -q 'target triple = "klausscpu-unknown-linux-musl"' &&
		ok "klc --emit-ll" || bad "klc --emit-ll" "no klausscpu triple in the IR"
	# A compile error: status 1, with the position.
	"$KLC" build bad.kl -o "$T/bad" > "$T/bad.err" 2>&1
	st=$?
	[ $st = 1 ] && grep -q 'bad.kl:3:18: error: mismatched types: expected i64, found i32' "$T/bad.err" &&
		ok "klc diagnostics" || { bad "klc diagnostics" "status $st"; sed 's/^/  /' "$T/bad.err"; }
	# No x86_64 toolchain on the board.
	"$KLC" build hello.kl --target x86_64-linux -o "$T/x" > "$T/x86.err" 2>&1
	st=$?
	[ $st = 1 ] && grep -q 'no x86_64 toolchain' "$T/x86.err" &&
		ok "klc x86_64 error" || { bad "klc x86_64 error" "status $st"; sed 's/^/  /' "$T/x86.err"; }
	# Bare metal: an error without the kit, an ELF with it.
	env -u KLC_KLAUSSCPU_RUNTIME "$KLC" build hello.kl --target klausscpu-none -o "$T/h.elf" > "$T/bm.err" 2>&1
	st=$?
	[ $st = 1 ] && grep -q 'KLC_KLAUSSCPU_RUNTIME' "$T/bm.err" &&
		ok "klc bare-metal error" || { bad "klc bare-metal error" "status $st"; sed 's/^/  /' "$T/bm.err"; }
	if [ -f klc-baremetal-kit.tar.gz ]; then
		tar -C "$T" -xzf klc-baremetal-kit.tar.gz
		if KLC_KLAUSSCPU_RUNTIME=$T/klc-baremetal-kit "$KLC" build hello.kl --target klausscpu-none -o "$T/h.elf" > "$T/bm.err" 2>&1 &&
			[ "$(dd if="$T/h.elf" bs=1 skip=1 count=3 2> /dev/null)" = ELF ]; then
			ok "klc bare-metal build (with the kit)"
		else
			bad "klc bare-metal build (with the kit)" "no ELF"
			sed 's/^/  /' "$T/bm.err"
		fi
	fi
fi
rm -rf "$T"
echo
echo "$pass passed, $fail failed"
[ -n "$failed" ] && echo "failed:$failed"
[ "$fail" -eq 0 ]
CHECK
chmod +x "$OUT/check.sh"
tar -C "$(dirname "$OUT")" -czf "$OUT.tar.gz" "$(basename "$OUT")"
echo "made $OUT.tar.gz ($(wc -c < "$OUT.tar.gz") bytes)"
echo "on the board: tar xzf $(basename "$OUT").tar.gz && sh $(basename "$OUT")/check.sh"
