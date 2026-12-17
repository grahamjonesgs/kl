#!/bin/sh
# tests/board-baremetal.sh [OUTDIR]
#
# Build the demos (examples/*.kl whose `// targets:` line includes
# baremetal, the default) as bare-metal ELFs (klausscpu-none, -O2) into
# OUTDIR (default target/kl-board-baremetal), with:
#   MANIFEST     one line per demo: NAME, and what it does on the board
#   NAME.elf     the program
#   NAME.uart    the UART output it should print (CR LF line ends)
#
# Loading one takes Linux down (it replaces the running program), so they
# are few and quick: each ends within about five seconds. On the PC, with
# the board on USB (this script doesn't touch the board):
#   klausscc -i OUTDIR/NAME.elf -s -m        # load over the UART and watch it
# then compare what it prints with NAME.uart, and look at the board.
#
# cargo test runs the same programs on the klausscc emulator.
#
# KL_CHECKED=1 builds them with klc --checked instead (default OUTDIR
# target/kl-board-baremetal-checked): each should print the same, and
# then, if it ends, a `leak check:` line (--checked implies --leak-check).
set -eu
CHECKED=
SUFFIX=
if [ -n "${KL_CHECKED:-}" ]; then
	CHECKED=--checked
	SUFFIX=-checked
fi
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${1:-$ROOT/target/kl-board-baremetal$SUFFIX}
case $OUT in /*) ;; *) OUT=$(pwd)/$OUT ;; esac

# The klc: KLC if set; else the Kl klc, build/klc, when bootstrap/build.sh has made it; else the
# Rust klc (cargo build, target/debug/klc).
if [ -n "${KLC:-}" ]; then
	[ -x "$KLC" ] || { echo "$(basename "$0"): no klc at KLC=$KLC" >&2; exit 1; }
	KLC=$(realpath "$KLC")
elif [ -x "$ROOT/build/klc" ]; then
	KLC=$ROOT/build/klc
else
	cargo build -q --manifest-path "$ROOT/Cargo.toml"
	KLC=$ROOT/target/debug/klc
fi
echo "$(basename "$0"): klc is $KLC" >&2

rm -rf "$OUT"
mkdir -p "$OUT"
REV=$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)
{
	echo "# Kl bare-metal demos: kl $REV, klausscpu-none -O2${CHECKED:+ $CHECKED}, built $(date '+%Y-%m-%d %H:%M')"
	echo "# Load each with: klausscc -i NAME.elf -s -m ; expected UART output in NAME.uart"
	[ -z "$CHECKED" ] || echo "# Checked builds: a demo that ends also prints a final \`leak check:\` line"
} > "$OUT/MANIFEST"

cd "$ROOT"
n=0
for src in examples/*.kl; do
	targets=$(sed -n 's|^[[:space:]]*// targets:||p' "$src" | tail -n 1)
	case " ${targets:- baremetal } " in *" baremetal "*) ;; *) continue ;; esac
	name=$(basename "$src" .kl)
	"$KLC" build "$src" --target klausscpu-none -O2 -o "$OUT/$name.elf" $CHECKED
	# The UART output: the `// uart:` lines, else the `// out:` lines.
	if grep -q '^[[:space:]]*// uart:' "$src"; then
		sed -n 's|^[[:space:]]*// uart: \{0,1\}||p' "$src"
	else
		sed -n 's|^[[:space:]]*// out: \{0,1\}||p' "$src"
	fi | sed 's/$/\r/' > "$OUT/$name.uart"
	# The first comment paragraph says what the demo does.
	what=$(sed -n '1,/^$/s|^// \{0,1\}||p' "$src" | tr '\n' ' ' | sed 's/  */ /g; s/ $//')
	echo "$name: $what" >> "$OUT/MANIFEST"
	n=$((n + 1))
done
echo "built $n bare-metal demos${CHECKED:+ ($CHECKED)} in $OUT"
echo "load each with: klausscc -i $OUT/NAME.elf -s -m"
