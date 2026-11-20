#!/bin/sh
# tests/board.sh [OUTDIR]
#
# Build every tests/run/*.kl program for klausscpu-linux (static) into OUTDIR
# (default target/kl-board), at -O2 (NAME) and -O0 (NAME-O0), with:
#   MANIFEST        one line per program: NAME EXPECTED-EXIT-STATUS
#   NAME.out        the expected stdout
#   NAME.stderr     substrings the program's stderr must contain (if any)
#   check.sh        runs them all and compares; POSIX sh, works with busybox
#
# Then on the board (it doesn't run anything on the board itself):
#   scp -r OUTDIR root@board:/data/kl-board
#   ssh root@board 'sh /data/kl-board/check.sh'      # or: check.sh NAME...
#
# The expected results come from the same comment lines that cargo test
# reads (// out:, // exit:, // stderr:; see tests/suite.rs).
#
# KL_BOARD_TARGET=x86_64-linux builds the same directory for the PC, which
# tests check.sh itself.
set -eu
TARGET=${KL_BOARD_TARGET:-klausscpu-linux}

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${1:-$ROOT/target/kl-board}
case $OUT in /*) ;; *) OUT=$(pwd)/$OUT ;; esac

cargo build -q --manifest-path "$ROOT/Cargo.toml"
KLC=$ROOT/target/debug/klc

rm -rf "$OUT"
mkdir -p "$OUT"
REV=$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)
{
	echo "# Kl board tests: kl $REV, $TARGET, built $(date '+%Y-%m-%d %H:%M')"
	echo "# NAME EXPECTED-EXIT (stdout in NAME.out, stderr substrings in NAME.stderr)"
} > "$OUT/MANIFEST"

# Build from tests/ so panic messages name run/NAME.kl, as under cargo test.
cd "$ROOT/tests"
n=0
for src in run/*.kl; do
	name=$(basename "$src" .kl)
	exit_status=$(sed -n 's|^[[:space:]]*// exit:[[:space:]]*||p' "$src" | tail -n 1)
	flags=$(sed -n 's|^[[:space:]]*// flags:||p' "$src" | tr '\n' ' ')
	for variant in "$name:-O2" "$name-O0:-O0"; do
		bin=${variant%%:*}
		opt=${variant#*:}
		# shellcheck disable=SC2086 # the flags are split on purpose
		"$KLC" build "$src" --target "$TARGET" "$opt" -o "$OUT/$bin" $flags
		sed -n 's|^[[:space:]]*// out: \{0,1\}||p' "$src" > "$OUT/$bin.out"
		sed -n 's|^[[:space:]]*// stderr:[[:space:]]*||p' "$src" > "$OUT/$bin.stderr"
		[ -s "$OUT/$bin.stderr" ] || rm "$OUT/$bin.stderr"
		echo "$bin ${exit_status:-0}" >> "$OUT/MANIFEST"
		n=$((n + 1))
	done
done

cat > "$OUT/check.sh" <<'EOF'
#!/bin/sh
# Run the Kl test programs in this directory and compare with MANIFEST.
# Usage: sh check.sh [NAME...]   (default: all)
cd "$(dirname "$0")" || exit 1
T=${TMPDIR:-/tmp}/kl-check.$$
pass=0
fail=0
failed=
while read -r name want; do
	case $name in '#'* | '') continue ;; esac
	if [ $# -gt 0 ]; then
		case " $* " in *" $name "*) ;; *) continue ;; esac
	fi
	./"$name" > "$T.out" 2> "$T.err"
	got=$?
	why=
	cmp -s "$T.out" "$name.out" || why="$why stdout"
	[ "$got" = "$want" ] || why="$why exit($got, want $want)"
	if [ -f "$name.stderr" ]; then
		while IFS= read -r pat; do
			grep -qF -- "$pat" "$T.err" || why="$why stderr"
		done < "$name.stderr"
	fi
	if [ -z "$why" ]; then
		pass=$((pass + 1))
		echo "ok    $name"
	else
		fail=$((fail + 1))
		failed="$failed $name"
		echo "FAIL  $name:$why"
		case $why in *stdout*)
			echo "  --- expected stdout"; sed 's/^/  /' "$name.out"
			echo "  --- got"; sed 's/^/  /' "$T.out" ;;
		esac
		[ -s "$T.err" ] && { echo "  --- stderr"; sed 's/^/  /' "$T.err"; }
	fi
done < MANIFEST
rm -f "$T.out" "$T.err"
echo
echo "$pass passed, $fail failed"
[ -n "$failed" ] && echo "failed:$failed"
[ "$fail" -eq 0 ]
EOF
chmod +x "$OUT/check.sh"
echo "built $n programs for $TARGET in $OUT"
echo "on the board: sh <dir>/check.sh"
