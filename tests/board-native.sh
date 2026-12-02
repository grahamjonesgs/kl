#!/bin/sh
# tests/board-native.sh [OUTDIR]
#
# klc on the board (K6): build klc for the board's Linux
# (tools/build-board-klc.sh) and a directory OUTDIR (default
# target/kl-native) with a tarball of it, OUTDIR.tar.gz, holding:
#   klc                        the compiler, built for KlaussCPU
#   klc-baremetal-kit.tar.gz   the bare-metal kit (if it could be made)
#   NAME.kl                    test programs from tests/run and tests/hw
#   NAME-FILE.c                the C files of those that call C (F)
#   MANIFEST                   NAME EXPECTED-EXIT [klc flags...] per program
#   NAME.out, NAME.stderr      the expected stdout, stderr substrings
#   NAME.args, .env, .stdin    its arguments, environment and standard
#                              input, as in tests/board.sh (milestone S)
#   check.sh                   compiles each program with the board's klc
#                              (which runs /opt/llvm's clang), runs it and
#                              compares; then klc's own checks: `klc run`
#                              (also with a C file, and with arguments and
#                              standard input), --emit-ll, a compile
#                              error, the x86_64 and bare-metal errors,
#                              bare-metal builds with the kit (also with a
#                              C file and -l m, with atomic operations,
#                              milestone H, and with f64, milestone N),
#                              `klc test` (milestone
#                              P) on klctest/ and libtest/text.kl, and
#                              `klc fmt` (milestone Z): --check of the
#                              programs here (formatted) and of fmt/messy.kl
#                              (not), a --stdin round trip, and in place;
#                              `klc doc` (milestone G) of the libraries and
#                              of libtest/text.kl, and its `klc test --doc`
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
OUT=${OUT%/}

# OUTDIR is replaced: only if it is new, or made by this script before.
if [ -e "$OUT" ] && [ ! -f "$OUT/.kl-native" ]; then
	echo "board-native: $OUT exists and wasn't made by this script; give a new directory" >&2
	exit 1
fi
rm -rf "$OUT" "$OUT.tar.gz"
mkdir -p "$OUT"
: > "$OUT/.kl-native"
"$ROOT/tools/build-board-klc.sh" "$OUT"
REV=$(git -C "$ROOT" describe --always --dirty 2>/dev/null || echo unknown)
{
	echo "# klc on the board: kl $REV, built $(date '+%Y-%m-%d %H:%M')"
	echo "# NAME EXPECTED-EXIT [klc flags]"
} > "$OUT/MANIFEST"

cd "$ROOT/tests"
for src in run/hello.kl run/structs.kl run/enums.kl run/tagged_unions.kl \
	run/string_builder.kl run/dyn_sort.kl run/match_review.kl run/heap.kl \
	run/oob_panic.kl run/every_print.kl run/methods.kl run/methods_owners.kl hw/wait_change_board.kl \
	run/option.kl run/result.kl run/option_owners.kl run/option_unwrap_none.kl \
	run/ffi_abi/main.kl run/ffi_memory/main.kl run/ffi_layout/main.kl \
	run/unit.kl run/os_args.kl run/os_stdin.kl run/os_files.kl run/os_exit.kl \
	run/main_result_errno.kl run/main_result_string.kl run/bytes_str.kl \
	run/print_values.kl run/print_format.kl run/print_handler.kl run/assert_eq_fail.kl \
	run/unwrap_err_value.kl run/main_result_struct.kl \
	run/tuples.kl run/nested_patterns.kl run/as_enum.kl run/ranges_step.kl \
	run/labeled_blocks.kl run/string_order.kl run/every_several.kl \
	run/match_catchall.kl run/as_enum_range.kl run/every_fast_tick.kl \
	run/layout.kl run/ffi_repr/main.kl run/atomic_every.kl run/cpu_user.kl \
	run/link_section.kl run/dyn_align8.kl run/atomic_minmax.kl run/packed_agg.kl \
	run/ffi_atomic/main.kl run/address_expr.kl \
	run/float_basics.kl run/float_methods.kl run/float_text.kl run/ffi_float/main.kl \
	run/ffi_varargs/main.kl \
	run/generics_basic.kl run/generics_structs.kl run/generics_many.kl \
	run/traits_basic.kl run/traits_derive.kl run/traits_many.kl \
	run/autodrop_basic.kl run/autodrop_temps.kl \
	run/gtraits_basic.kl run/gtraits_ops.kl run/gtraits_convert.kl run/fixed_basic.kl \
	run/gtraits_iter.kl run/gtraits_iter_sum.kl \
	run/closures_basic.kl run/closures_iter.kl run/closures_sort.kl run/closures_option.kl; do
	case $src in
	hw/*) name=hw-$(basename "$src" .kl) ;;
	*/main.kl) name=$(basename "$(dirname "$src")") ;;
	*) name=$(basename "$src" .kl) ;;
	esac
	cp "$src" "$OUT/$name.kl"
	exit_status=$(sed -n 's|^[[:space:]]*// exit:[[:space:]]*||p' "$src" | tail -n 1)
	flags=$(sed -n 's|^[[:space:]]*// flags:||p' "$src" | tr '\n' ' ')
	# C files (`// c: FILE.c`), copied as NAME-FILE.c, built with the
	# board's clang by the board's klc (milestone F).
	for c in $(sed -n 's|^[[:space:]]*// c:[[:space:]]*||p' "$src"); do
		cp "$(dirname "$src")/$c" "$OUT/$name-$c"
		flags="$flags $name-$c"
	done
	sed -n 's|^[[:space:]]*// out: \{0,1\}||p' "$src" > "$OUT/$name.out"
	# Panic messages name the file as klc was given it: NAME.kl here.
	sed -n 's|^[[:space:]]*// stderr:[[:space:]]*||p' "$src" | sed 's/[[:space:]]*$//' |
		sed "s|$(basename "$src" .kl)\\.kl|$name.kl|" > "$OUT/$name.stderr"
	[ -s "$OUT/$name.stderr" ] || rm "$OUT/$name.stderr"
	# Arguments, environment, standard input (milestone S).
	python3 "$ROOT/tests/board-io.py" "$src" "$OUT/$name"
	rm -f "$OUT/$name.merged"
	echo "$name ${exit_status:-0} $flags" >> "$OUT/MANIFEST"
done
# Milestone J's library's cost (plan §30.7): hello naming one of its
# methods (a local `map`), so the library regions and lib/slice.kl load.
printf 'fn main() {\n    let map = 1;\n    print("Hello, ", map, "\\n");\n}\n' > "$OUT/hello_j.kl"
# `klc run FILE.kl -- ARGS` and standard input (milestone S).
printf 'use os;\n\nfn main() {\n    for a in os.args()[1..] {\n        print("[", a, "]");\n    }\n    var line: String = [];\n    while os.read_line(&line) {\n        print(" ", line);\n    }\n    free(line);\n    print("\\n");\n}\n' > "$OUT/run_args.kl"
# A library for C (milestone Q2): tests/run/c_library, built by the board's
# klc with --lib and linked into its C program by the board's clang.
mkdir -p "$OUT/clib"
cp run/c_library/main.kl run/c_library/shapes.kl run/c_library/app.c "$OUT/clib/"
sed -n 's|^[[:space:]]*// out: \{0,1\}||p' run/c_library/main.kl > "$OUT/clib/expected"
# `klc test` (milestone P): tests/klctest's samples (a program with a
# module, and every way a test fails), and a library's own tests, each in a
# directory of its own (lib/text.kl beside the programs would be their
# module `text`).
mkdir -p "$OUT/klctest/modules" "$OUT/libtest"
cp klctest/modules/main.kl klctest/modules/shapes.kl "$OUT/klctest/modules/"
cp klctest/failing.kl "$OUT/klctest/"
cp ../lib/text.kl "$OUT/libtest/"
# What `klc test` and `klc test --doc` print for it: its `test fn`s and its
# doc examples, counted here (a count written into check.sh went stale when
# milestone N added a test).
tests=$(grep -c '^test fn ' ../lib/text.kl || true)
examples=$(grep -cE '^[[:space:]]*//[/!][[:space:]]*```kl[[:space:]]*$' ../lib/text.kl || true)
if [ "${tests:-0}" -eq 0 ] || [ "${examples:-0}" -eq 0 ]; then
	echo "board-native: no tests or doc examples found in lib/text.kl" >&2
	exit 1
fi
echo "$tests passed, 0 failed" > "$OUT/libtest/tests.expected"
echo "$examples passed, 0 failed" > "$OUT/libtest/doc.expected"
printf '%s\n' 'ok    doubles' 'ok    parses' 'ok    shapes.area_of_a_square' 'ok    shapes.area_of_nothing' '4 passed, 0 failed' > "$OUT/klctest/modules.expected"
cat > "$OUT/klctest/failing.expected" <<'EXPECTED'
ok    passes
FAIL  unequal (failing.kl:17:5: assertion failed: left == right)
        left: Some("a")
       right: None
      --- output
      about to compare
FAIL  returns_err (failing.kl:20:9: the test returned Err(NotFound))
FAIL  panics (failing.kl:27:5: gave up)
      --- output
      a message first
FAIL  exits (failing.kl:30:9: the test exited before finishing (status 3))
FAIL  spins (failing.kl:34:9: timed out after 3 s)
ok    sees_arguments
2 passed, 5 failed
EXPECTED
# `klc fmt` (milestone Z): a file that isn't formatted, and what klc fmt
# makes of it.
mkdir -p "$OUT/fmt"
cat > "$OUT/fmt/messy.kl" <<'MESSY'
struct Point{x:i64,y:i64}
fn main()
{
  let p=Point{x:1,y:-2};   // a point
	if p.x>0&&p.y<0 {print(p.x*-p.y,"\n");}


  let v=[1,2,
         3];
  print(v[0..2].len, "\n");
}
MESSY
cat > "$OUT/fmt/messy.expected" <<'TIDY'
struct Point { x: i64, y: i64 }
fn main() {
    let p = Point { x: 1, y: -2 }; // a point
    if p.x > 0 && p.y < 0 { print(p.x * -p.y, "\n"); }

    let v = [1, 2,
        3];
    print(v[0..2].len, "\n");
}
TIDY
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
# A new private directory (busybox has no mktemp): not one another user
# of /tmp made first, since check.sh runs as root.
T=${TMPDIR:-/tmp}/kl-native.$$
mkdir -m 700 "$T" || { echo "check.sh: can't make $T" >&2; exit 1; }
trap 'rm -rf "$T"' EXIT
trap 'exit 130' INT TERM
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
	if [ "$all" -gt 0 ]; then
		case $only in *" $name "*) ;; *) continue ;; esac
	fi
	start=$(date +%s)
	# shellcheck disable=SC2086 # the flags are split on purpose
	if ! "$KLC" build "$name.kl" -o "$T/$name" $flags < /dev/null 2> "$T/$name.build"; then
		bad "$name" "klc build failed"
		sed 's/^/  /' "$T/$name.build"
		continue
	fi
	built=$(( $(date +%s) - start ))
	# Its arguments, environment and standard input (milestone S);
	# `{scratch}` is an empty directory of its own.
	S=$T/scratch-$name
	mkdir -p "$S"
	set -- env
	if [ -f "$name.env" ]; then
		while IFS= read -r a; do
			set -- "$@" "$(subst "$a")"
		done < "$name.env"
	fi
	set -- "$@" "$T/$name"
	if [ -f "$name.args" ]; then
		while IFS= read -r a; do
			set -- "$@" "$(subst "$a")"
		done < "$name.args"
	fi
	input=/dev/null
	[ -f "$name.stdin" ] && input=$name.stdin
	"$@" < "$input" > "$T/$name.got" 2> "$T/$name.err"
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

if [ "$all" -eq 0 ]; then
	# As a user would: the default output name, then run it.
	rm -f hello
	if "$KLC" build hello.kl < /dev/null && [ "$(./hello)" = "$(cat hello.out)" ]; then
		ok "klc build hello.kl && ./hello"
	else
		bad "klc build hello.kl && ./hello" "didn't build or print the expected text"
	fi
	rm -f hello
	# klc run: builds for this machine (klausscpu-linux) and runs.
	out=$("$KLC" run hello.kl < /dev/null 2>&1)
	[ "$out" = "$(cat hello.out)" ] && ok "klc run" || bad "klc run" "got: $out"
	# klc run with a C file (milestone F).
	"$KLC" run ffi_layout.kl ffi_layout-layout.c < /dev/null > "$T/run-c.out" 2>&1
	cmp -s "$T/run-c.out" ffi_layout.out && ok "klc run with a C file" ||
		{ bad "klc run with a C file" "output differs"; sed 's/^/  /' "$T/run-c.out"; }
	# klc build --lib, and a C program linking the library (milestone Q2).
	if (cd clib && "$KLC" build --lib main.kl -o libkl.a < /dev/null && clang -Wall -I . app.c libkl.a -lm -static -o app && ./app < /dev/null > "$T/clib.out" 2>&1); then
		cmp -s "$T/clib.out" clib/expected && ok "klc build --lib and a C program" ||
			{ bad "klc build --lib and a C program" "output differs"; sed 's/^/  /' "$T/clib.out"; }
	else
		bad "klc build --lib and a C program" "didn't build or run"
	fi
	# klc run with arguments and standard input (milestone S).
	out=$(printf 'a line\nanother\n' | "$KLC" run run_args.kl -- one "two words" "" 2>&1)
	[ "$out" = "[one][two words][] a line another" ] && ok "klc run with arguments and input" || bad "klc run with arguments and input" "got: $out"
	# klc test (milestone P): a program's tests and its module's; every way
	# to fail (with a 3 s limit for the one that spins) and the arguments
	# after `--`; the text library's own tests.
	out=$(cd klctest/modules && "$KLC" test main.kl < /dev/null 2>&1)
	st=$?
	[ $st = 0 ] && [ "$out" = "$(cat klctest/modules.expected)" ] && ok "klc test" ||
		{ bad "klc test" "status $st"; echo "$out" | sed 's/^/  /'; }
	out=$(cd klctest && "$KLC" test failing.kl --timeout 3 -- one "two words" < /dev/null 2>&1)
	st=$?
	[ $st = 1 ] && [ "$out" = "$(cat klctest/failing.expected)" ] && ok "klc test: failing tests" ||
		{ bad "klc test: failing tests" "status $st"; echo "$out" | sed 's/^/  /'; }
	out=$(cd libtest && "$KLC" test text.kl < /dev/null 2>&1)
	st=$?
	[ $st = 0 ] && echo "$out" | grep -qxF "$(cat libtest/tests.expected)" && ok "klc test text.kl (the library's tests)" ||
		{ bad "klc test text.kl" "status $st"; echo "$out" | sed 's/^/  /'; }
	# klc fmt (milestone Z): the programs here are formatted; messy.kl
	# isn't; --stdin formats it, and its result again gives the same;
	# in place.
	out=$("$KLC" fmt --check ./*.kl klctest libtest 2>&1)
	st=$?
	[ $st = 0 ] && [ -z "$out" ] && ok "klc fmt --check (formatted files)" ||
		{ bad "klc fmt --check (formatted files)" "status $st"; echo "$out" | sed 's/^/  /'; }
	out=$("$KLC" fmt --check fmt/messy.kl 2>&1)
	st=$?
	[ $st = 1 ] && [ "$out" = "fmt/messy.kl" ] && ok "klc fmt --check (a file to format)" ||
		{ bad "klc fmt --check (a file to format)" "status $st"; echo "$out" | sed 's/^/  /'; }
	"$KLC" fmt --stdin < fmt/messy.kl > "$T/fmt1.kl" 2>&1 && "$KLC" fmt --stdin < "$T/fmt1.kl" > "$T/fmt2.kl" 2>&1 &&
		cmp -s "$T/fmt1.kl" fmt/messy.expected && cmp -s "$T/fmt2.kl" fmt/messy.expected &&
		ok "klc fmt --stdin (a round trip)" || { bad "klc fmt --stdin" "output differs"; diff fmt/messy.expected "$T/fmt1.kl" | sed 's/^/  /'; }
	cp fmt/messy.kl "$T/inplace.kl"
	"$KLC" fmt "$T/inplace.kl" > "$T/fmt.err" 2>&1 && cmp -s "$T/inplace.kl" fmt/messy.expected && "$KLC" run "$T/inplace.kl" < /dev/null > "$T/fmt.out" 2>&1 &&
		[ "$(cat "$T/fmt.out")" = "$(printf '2\n2')" ] && ok "klc fmt in place (and the result runs)" ||
		{ bad "klc fmt in place" "differs"; sed 's/^/  /' "$T/fmt.err" "$T/fmt.out"; }
	# klc doc (milestone G): the libraries' pages, a module's pages, and
	# the doc tests of libtest/text.kl (klc's own text library).
	"$KLC" doc --lib -o "$T/libdoc" > "$T/doc.out" 2>&1 && grep -q 'id="device.Seg7"' "$T/libdoc/board.html" &&
		grep -q 'id="fn.trim"' "$T/libdoc/text.html" && grep -q 'id="type.Option"' "$T/libdoc/builtins.html" &&
		ok "klc doc --lib" || { bad "klc doc --lib" "pages missing"; sed 's/^/  /' "$T/doc.out"; }
	"$KLC" doc libtest/text.kl -o "$T/textdoc" > "$T/doc.out" 2>&1 && grep -q 'id="struct.Split"' "$T/textdoc/text.html" &&
		grep -q 'id="L1"' "$T/textdoc/text.kl.html" && ok "klc doc (a module)" || { bad "klc doc (a module)" "pages missing"; sed 's/^/  /' "$T/doc.out"; }
	out=$("$KLC" test --doc libtest/text.kl < /dev/null 2>&1)
	st=$?
	[ $st = 0 ] && echo "$out" | grep -qxF "$(cat libtest/doc.expected)" && ok "klc test --doc text.kl (its examples)" ||
		{ bad "klc test --doc text.kl" "status $st"; echo "$out" | sed 's/^/  /'; }
	# Milestone I's libraries' cost (plan §28.8, ID48; §28.22): the front
	# end alone (`klc build hello.kl --emit-ll`), best of 12, with
	# lib/ops.kl, lib/num.kl, lib/iter.kl (I-b) and the prelude's
	# conversions and `Iterator`, and without them (KLC_NO_I_LIBS=1,
	# hidden: main's front end for a program that doesn't use them); and
	# the whole build once (front end, clang and the link: ID48's 2% is of
	# that); about a minute on the board. The clock is date's nanoseconds
	# where it has them, else /proc/uptime's centiseconds (busybox's date
	# has no %N; the I-a figure was taken so by hand). Reported, not
	# checked; a failing build is reported as such, not timed.
	case $(date +%N) in
	*[!0-9]* | "") clock=uptime ;;
	*) clock=date ;;
	esac
	now_ms() {
		if [ "$clock" = date ]; then
			echo $(($(date +%s%N) / 1000000))
		else
			read -r up _ < /proc/uptime
			# (`12.07`: the centiseconds' leading zero isn't octal's.)
			echo $((${up%.*} * 1000 + (1${up#*.} - 100) * 10))
		fi
	}
	best() {
		n=$1
		shift
		b=""
		i=0
		while [ $i -lt "$n" ]; do
			s=$(now_ms)
			"$@" > /dev/null 2>&1 || { echo "failed"; return; }
			e=$(now_ms)
			t=$((e - s))
			[ -z "$b" ] || [ "$t" -lt "$b" ] && b=$t
			i=$((i + 1))
		done
		echo "$b"
	}
	with=$(best 12 "$KLC" build hello.kl --emit-ll -o "$T/h.ll")
	without=$(export KLC_NO_I_LIBS=1; best 12 "$KLC" build hello.kl --emit-ll -o "$T/h.ll")
	whole=$(best 1 "$KLC" build hello.kl -o "$T/h")
	case "$with $without $whole" in
	*failed*) echo "note  milestone I's libraries: hello: a build failed (--emit-ll ${with} with, ${without} without; klc build ${whole})" ;;
	*)
		pm=$(((with - without) * 1000 / (whole > 0 ? whole : 1)))
		sign=+
		[ "$pm" -lt 0 ] && { sign=-; pm=$((-pm)); }
		echo "note  milestone I's libraries: hello --emit-ll best of 12: ${with} ms with, ${without} ms without (KLC_NO_I_LIBS=1): $((with - without)) ms, ${sign}$((pm / 10)).$((pm % 10))% of the whole klc build (${whole} ms; clock: ${clock})"
		;;
	esac
	# Milestone J's library (plan §30.7, JD14): hello_j.kl names `map`, so
	# klc loads J's regions and lib/slice.kl; without them
	# (KLC_NO_J_LIBS=1, hidden) as hello. Reported, not checked.
	jwith=$(best 12 "$KLC" build hello_j.kl --emit-ll -o "$T/hj.ll")
	jwithout=$(export KLC_NO_J_LIBS=1; best 12 "$KLC" build hello_j.kl --emit-ll -o "$T/hj.ll")
	case "$jwith $jwithout $whole" in
	*failed*) echo "note  milestone J's library: hello_j: a build failed (--emit-ll ${jwith} with, ${jwithout} without)" ;;
	*)
		pm=$(((jwith - jwithout) * 1000 / (whole > 0 ? whole : 1)))
		sign=+
		[ "$pm" -lt 0 ] && { sign=-; pm=$((-pm)); }
		echo "note  milestone J's library: hello_j --emit-ll best of 12: ${jwith} ms with, ${jwithout} ms without (KLC_NO_J_LIBS=1): $((jwith - jwithout)) ms, ${sign}$((pm / 10)).$((pm % 10))% of hello's whole klc build (${whole} ms; clock: ${clock})"
		;;
	esac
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
	[ $st = 1 ] && grep -q "aren't on the board" "$T/bm.err" &&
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
		# With a C file, compiled against the kit's picolibc (milestone F).
		if KLC_KLAUSSCPU_RUNTIME=$T/klc-baremetal-kit "$KLC" build ffi_memory.kl ffi_memory-memory.c -l m --target klausscpu-none -o "$T/c.elf" > "$T/bmc.err" 2>&1 &&
			[ "$(dd if="$T/c.elf" bs=1 skip=1 count=3 2> /dev/null)" = ELF ]; then
			ok "klc bare-metal build with a C file (with the kit)"
		else
			bad "klc bare-metal build with a C file (with the kit)" "no ELF"
			sed 's/^/  /' "$T/bmc.err"
		fi
		# Atomic operations link the kit's atomic.c (milestone H).
		if KLC_KLAUSSCPU_RUNTIME=$T/klc-baremetal-kit "$KLC" build atomic_every.kl --target klausscpu-none -o "$T/a.elf" > "$T/bma.err" 2>&1 &&
			[ "$(dd if="$T/a.elf" bs=1 skip=1 count=3 2> /dev/null)" = ELF ]; then
			ok "klc bare-metal build with atomics (with the kit)"
		else
			bad "klc bare-metal build with atomics (with the kit)" "no ELF"
			sed 's/^/  /' "$T/bma.err"
		fi
		# f64 links the kit's compiler-rt builtins (milestone N), at -O0
		# so that every operation is a call.
		if KLC_KLAUSSCPU_RUNTIME=$T/klc-baremetal-kit "$KLC" build float_basics.kl -O0 --target klausscpu-none -o "$T/f.elf" > "$T/bmf.err" 2>&1 &&
			[ "$(dd if="$T/f.elf" bs=1 skip=1 count=3 2> /dev/null)" = ELF ]; then
			ok "klc bare-metal build with f64 (with the kit)"
		else
			bad "klc bare-metal build with f64 (with the kit)" "no ELF"
			sed 's/^/  /' "$T/bmf.err"
		fi
	else
		echo "skip  klc bare-metal build (no klc-baremetal-kit.tar.gz)"
	fi
fi
echo
echo "$pass passed, $fail failed"
[ -n "$failed" ] && echo "failed:$failed"
[ "$fail" -eq 0 ]
CHECK
chmod +x "$OUT/check.sh"
chmod -R go-w "$OUT"
# Owned by root in the archive: unpacked as root on the board, the files
# mustn't belong to whichever board user has the PC user's uid.
tar -C "$(dirname "$OUT")" --owner=0 --group=0 --numeric-owner -czf "$OUT.tar.gz" "$(basename "$OUT")"
echo "made $OUT.tar.gz ($(wc -c < "$OUT.tar.gz") bytes)"
echo "on the board: tar xzf $(basename "$OUT").tar.gz && sh $(basename "$OUT")/check.sh"
