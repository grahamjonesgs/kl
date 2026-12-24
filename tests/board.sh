#!/bin/sh
# tests/board.sh [OUTDIR]
#
# Build the test programs for klausscpu-linux (static) into OUTDIR (default
# target/kl-board), at -O2 (NAME) and -O0 (NAME-O0): every tests/run/*.kl,
# and the hardware tests tests/hw/*.kl (as hw-NAME) and demos
# examples/*.kl (as ex-NAME) whose `// targets:` line includes linux (the
# default); a directory DIR/main.kl there is the program DIR, of modules
# (and of the C files its `// c:` lines name), or with a `// c-main:
# FILE.c` line a library for C (klc build --lib) and the C program FILE.c
# linked with it (milestone Q2). The hardware programs use /dev/klausscpu-mmio, so check.sh must
# run as root. A program with a `// board: manual` line needs someone at
# the board (examples/switch_watch.kl): it is built (at -O2) but not in the
# MANIFEST, and listed in MANUAL to run by hand. Each other one comes with:
#   MANIFEST        one line per program: NAME EXPECTED-EXIT-STATUS
#   NAME.out        the expected stdout
#   NAME.stderr     substrings the program's stderr must contain (if any)
#   NAME.args       its arguments, one per line (`// args:`; milestone S)
#   NAME.env        its environment variables, K=V per line (`// env:`)
#   NAME.stdin      its standard input (`// stdin:` lines or the program's
#                   NAME.stdin file; else it reads /dev/null)
#   NAME.merged     what it writes with stdout and stderr in one file
#                   (`// merged:`), compared after a second run so
#   check.sh        runs them all and compares; POSIX sh, works with busybox
#                   (`{scratch}` in an argument or a variable is an empty
#                   directory of the run's own)
#
# Then on the board (it doesn't run anything on the board itself):
#   scp -r OUTDIR root@board:/data/kl-board
#   ssh root@board 'sh /data/kl-board/check.sh'      # or: check.sh NAME...
#
# The expected results come from the same comment lines that the suite
# reads (// out:, // exit:, // stderr:, // args:, // env:, // stdin...,
# // merged:; see tests/suite.rs). tests/board-io.py (python3, on the PC)
# writes the arguments and standard input as tests/suite.rs reads them.
#
# KL_BOARD_TARGET=x86_64-linux builds the same directory for the PC, which
# tests check.sh itself.
#
# KL_CHECKED=1 makes it a checked variant: every program is built with
# klc --checked (default OUTDIR target/kl-board-checked). The expected
# results are the same: a checked build must behave as an ordinary one
# (it adds a leak report on stderr, which check.sh doesn't mind), and the
# run/checked_* programs panic as they say.
set -eu
TARGET=${KL_BOARD_TARGET:-klausscpu-linux}
CHECKED=
SUFFIX=
if [ -n "${KL_CHECKED:-}" ]; then
	CHECKED=--checked
	SUFFIX=-checked
fi

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${1:-$ROOT/target/kl-board$SUFFIX}
case $OUT in /*) ;; *) OUT=$(pwd)/$OUT ;; esac

# The klc: KLC if set, else build/klc (bootstrap/build.sh makes it).
if [ -n "${KLC:-}" ]; then
	[ -x "$KLC" ] || { echo "$(basename "$0"): no klc at KLC=$KLC" >&2; exit 1; }
	KLC=$(realpath "$KLC")
elif [ -x "$ROOT/build/klc" ]; then
	KLC=$ROOT/build/klc
else
	echo "$(basename "$0"): no build/klc: build it with bootstrap/build.sh (or set KLC)" >&2
	exit 1
fi
echo "$(basename "$0"): klc is $KLC" >&2
# The C compiler for the `// c-main:` programs (a library's C program).
if [ "$TARGET" = x86_64-linux ]; then
	CC=${KLC_CLANG:-clang}
	STATIC=
else
	CC=${KLC_KLAUSSCPU_CLANG:-$ROOT/../klausscpu-runtime/linux/rustc/klausscpu-clang}
	STATIC=-static
fi

rm -rf "$OUT"
mkdir -p "$OUT"
REV=$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)
{
	echo "# Kl board tests: kl $REV, $TARGET${CHECKED:+ $CHECKED}, built $(date '+%Y-%m-%d %H:%M')"
	echo "# NAME EXPECTED-EXIT (stdout in NAME.out, stderr substrings in NAME.stderr)"
} > "$OUT/MANIFEST"

# Build from tests/ so panic messages name run/NAME.kl, as under the suite.
cd "$ROOT/tests"
n=0
# A directory with a main.kl is one program of several modules.
for src in run/*.kl run/*/main.kl hw/*.kl hw/*/main.kl ../examples/*.kl ../examples/*/main.kl; do
	[ -f "$src" ] || continue
	targets=$(sed -n 's|^[[:space:]]*// targets:||p' "$src" | tail -n 1)
	case " ${targets:- linux } " in *" linux "*) ;; *) continue ;; esac
	# (`// klc-test: FILE`: tests for `klc test`, no program.)
	grep -q '^[[:space:]]*// klc-test:' "$src" && continue
	case $src in
	*/main.kl) base=$(basename "$(dirname "$src")") ;;
	*) base=$(basename "$src" .kl) ;;
	esac
	case $src in
	hw/*) name=hw-$base ;;
	../examples/*) name=ex-$base ;;
	*) name=$base ;;
	esac
	exit_status=$(sed -n 's|^[[:space:]]*// exit:[[:space:]]*||p' "$src" | tail -n 1)
	flags=$(sed -n 's|^[[:space:]]*// flags:||p' "$src" | tr '\n' ' ')
	# The C files it is linked with (`// c: FILE.c`, next to it).
	for c in $(sed -n 's|^[[:space:]]*// c:[[:space:]]*||p' "$src"); do
		flags="$flags $(dirname "$src")/$c"
	done
	if grep -q '^[[:space:]]*// board:[[:space:]]*manual' "$src"; then
		# shellcheck disable=SC2086 # the flags are split on purpose
		"$KLC" build "$src" --target "$TARGET" -O2 -o "$OUT/$name" $flags $CHECKED
		what=$(sed -n '1,/^$/s|^// \{0,1\}||p' "$src" | tr '\n' ' ' | sed 's/  */ /g; s/ $//')
		echo "$name: $what" >> "$OUT/MANUAL"
		continue
	fi
	# A library for C (`// c-main: FILE.c`, milestone Q2): klc build --lib,
	# then the C program linked with it by the target's clang.
	c_main=$(sed -n 's|^[[:space:]]*// c-main:[[:space:]]*||p' "$src" | tail -n 1)
	for variant in "$name:-O2" "$name-O0:-O0"; do
		bin=${variant%%:*}
		opt=${variant#*:}
		if [ -n "$c_main" ]; then
			mkdir -p "$OUT/$bin.lib"
			# shellcheck disable=SC2086 # the flags are split on purpose
			"$KLC" build "$src" --lib --target "$TARGET" "$opt" -o "$OUT/$bin.lib/libkl.a" $flags $CHECKED
			"$CC" -Wall -Werror -I "$OUT/$bin.lib" "$(dirname "$src")/$c_main" "$OUT/$bin.lib/libkl.a" -lm -o "$OUT/$bin" $STATIC
			rm -rf "$OUT/$bin.lib"
		else
		# shellcheck disable=SC2086 # the flags are split on purpose
		"$KLC" build "$src" --target "$TARGET" "$opt" -o "$OUT/$bin" $flags $CHECKED
		fi
		sed -n 's|^[[:space:]]*// out: \{0,1\}||p' "$src" > "$OUT/$bin.out"
		sed -n 's|^[[:space:]]*// stderr:[[:space:]]*||p' "$src" > "$OUT/$bin.stderr"
		[ -s "$OUT/$bin.stderr" ] || rm "$OUT/$bin.stderr"
		# Arguments, environment, standard input, stdout and stderr in
		# one file (milestone S).
		stdin_file=${src%.kl}.stdin
		if grep -q '^[[:space:]]*// \(args\|env\|stdin\|stdin-raw\|stdin-repeat\|merged\):' "$src" || [ -f "$stdin_file" ]; then
			python3 "$ROOT/tests/board-io.py" "$src" "$OUT/$bin" "$stdin_file"
		fi
		echo "$bin ${exit_status:-0}" >> "$OUT/MANIFEST"
		n=$((n + 1))
	done
done

cat > "$OUT/check.sh" <<'EOF'
#!/bin/sh
# Run the Kl test programs in this directory and compare with MANIFEST.
# Usage: sh check.sh [NAME...]   (default: all)
# The hw-* and ex-* programs use the board's devices through
# /dev/klausscpu-mmio, which needs root.
cd "$(dirname "$0")" || exit 1
[ "$(id -u)" = 0 ] || echo "note: not root, so the hw-* and ex-* programs will fail (they need /dev/klausscpu-mmio)"
T=${TMPDIR:-/tmp}/kl-check.$$
# `{scratch}` in $1 replaced by $S: not with sed, since a TMPDIR may hold
# `&` or `|`.
subst() {
	r=
	t=$1
	while :; do
		case $t in
		*'{scratch}'*)
			r=$r${t%%'{scratch}'*}$S
			t=${t#*'{scratch}'}
			;;
		*) break ;;
		esac
	done
	printf '%s' "$r$t"
}
# The programs to run (default: all); "$@" is then each program's command.
only=" $* "
all=$#
pass=0
fail=0
failed=
while read -r name want; do
	case $name in '#'* | '') continue ;; esac
	if [ "$all" -gt 0 ]; then
		case $only in *" $name "*) ;; *) continue ;; esac
	fi
	# Its command (milestone S): `env` with its variables, the program
	# and its arguments; `{scratch}` is an empty directory of its own.
	S=$T.scratch/$name
	rm -rf "$S"
	mkdir -p "$S"
	set -- env
	if [ -f "$name.env" ]; then
		while IFS= read -r a; do
			set -- "$@" "$(subst "$a")"
		done < "$name.env"
	fi
	set -- "$@" ./"$name"
	if [ -f "$name.args" ]; then
		while IFS= read -r a; do
			set -- "$@" "$(subst "$a")"
		done < "$name.args"
	fi
	input=/dev/null
	[ -f "$name.stdin" ] && input=$name.stdin
	"$@" < "$input" > "$T.out" 2> "$T.err"
	got=$?
	why=
	cmp -s "$T.out" "$name.out" || why="$why stdout"
	[ "$got" = "$want" ] || why="$why exit($got, want $want)"
	if [ -f "$name.stderr" ]; then
		while IFS= read -r pat; do
			grep -qF -- "$pat" "$T.err" || why="$why stderr"
		done < "$name.stderr"
	fi
	if [ -f "$name.merged" ]; then
		# Again, stdout and stderr in one file (a checked build's leak
		# report left out).
		rm -rf "$S"
		mkdir -p "$S"
		"$@" < "$input" > "$T.merged" 2>&1
		grep -v '^leak check:' "$T.merged" > "$T.merged2"
		cmp -s "$T.merged2" "$name.merged" || why="$why merged"
	fi
	# Its scratch directory goes now: the board's /tmp is small (a
	# tmpfs), and a thousand programs' would fill it.
	rm -rf "$S"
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
rm -rf "$T.out" "$T.err" "$T.merged" "$T.merged2" "$T.scratch"
echo
echo "$pass passed, $fail failed"
[ -n "$failed" ] && echo "failed:$failed"
[ "$fail" -eq 0 ]
EOF
chmod +x "$OUT/check.sh"
echo "built $n programs for $TARGET${CHECKED:+ ($CHECKED)} in $OUT"
echo "on the board: sh <dir>/check.sh"
if [ -f "$OUT/MANUAL" ]; then
	echo "to run by hand (see $OUT/MANUAL):"
	sed 's/:.*//; s/^/  /' "$OUT/MANUAL"
fi
