#!/bin/bash
# fixedpoint.sh: SH4's fixed point (SELF_HOSTING_PLAN, the SH4 design's
# §1.2 and Revision 1): klk built by klc, then by itself, on its own source.
#
#   klk/tools/fixedpoint.sh [--quick] [--klc KLC] [--klk KLK1] [--out DIR]
#                           [--keep] [--checked] [--O0] [--test] [--dumps]
#                           [--all]
#
# Stages, all from the repository root with the relative path klk/main.kl
# (the IR's source_filename), `--target` always given, `ulimit -v 8000000`
# and the default stack (never raised here: klk raises its own, S1):
#   0  klc build --emit-ll --target T klk/main.kl           klc-T.ll
#   1  klc build --target HOST klk/main.kl                  klk1
#   2  klk1 build --pinned ... klk/main.kl          klk2, s2-T.ll
#   3  klk2 the same                                        klk3, s3-T.ll
# for T in x86_64-linux, klausscpu-linux and arm64-macos; HOST is this machine's target
# (x86_64-linux, or arm64-macos on a Mac: bootstrap/host.sh). The comparisons, byte for byte:
#   1. s2-T.ll == klc-T.ll (both T): klk is klc on its own source
#   2. klk2 == klk1: the same IR and the same clang give the same executable (on a Mac but for
#      the linker's ad hoc signature, which names the file)
#   3. s3-T.ll == s2-T.ll and klk3 == klk2: the fixed point proper
# --quick: comparison 1 only (no klk2, no stage 3). The standing gate of
# every later klk step is `--quick --dumps` (Revision 1, MINOR 2; SH4-2's
# built review, MINOR 3: a checker divergence can leave klk/main.kl's IR
# alone and still change other programs', and only the dumps see it).
# --klk KLK1 takes an executable built by klc for stage 1 instead of
# building one (a gate that has built klk already).
# Variants (--all: every one):
#   --checked  stage 1 by `klc build --checked --leak-check`: its s2 must be
#              klc-T.ll, with no check failure and 0 allocations outstanding
#   --O0       stage 1 by `klc build -O0`: its s2 must be klc-T.ll
#   --test     `klk2 test klk/main.kl` prints what `klc test
#              klk/main.kl` prints (klk1 with --quick)
#   --dumps    klk1's `--dump-at B|C|D` of klk/main.kl against klc's
#              (E4: where comparison 1 would differ), x86_64-linux: byte
#              for byte but for a dump's tail, held out (the builder's
#              `inputs` lines and the diagnostics trailer; the Rust klc's
#              `dump-hir --raw` printed them)
# klk1's klc-tools (P4, SELF_HOSTING_PLAN §100: a klc hands its dumps,
# `dump-ast` and `--dump-at`, to the klc-tools beside it): with --dumps,
# klk/tools.kl built by klc as klk1 is (`klc-tools1`), so that the dumps
# are klk1's pair's; without, klc's own klc-tools (a link), which refuses
# klk1 unless both embed the same library. With --klk KLK1, the klc-tools
# beside KLK1 if there is one.
# First `klk/tools/libpin.py --check` (design §1.4: klk/libtext.kl is the
# library's). Then `--klc` must embed the tree's library (the design
# review's NIT 6): `dump-ast --modules --digest-builtin klk/main.kl` by klc
# and by klk1 must succeed and be equal; a stale klc fails there, before
# stage 2 (not before stage 1: klk1, built from the tree, is the first
# program known to embed the tree's library; with --klk it comes before
# anything else is built). Since P4 both dumps are klc-tools', and a
# klc-tools refuses a klc built with another library (`KLC_TOOLS_VERSION`,
# tools.kl `same_version`). With --dumps, klk1's klc-tools is built from the
# tree too, so the comparison is klc's library against the tree's; without,
# klk1's klc-tools is klc's (a link), the two dumps are one binary's and
# equal by construction, and the refusals are the check: klc-tools refuses
# klk1 unless its library is the tree's, and klc unless it is klc's. A
# missing or stale klc-tools (pre-P4, another library) fails here too (the
# P4 review's NIT 2).
# Each stage prints its time and peak RSS (/usr/bin/time); a stage that
# exits non-zero fails the run, with its stderr's last lines.
# The peak ratchet (SHM1's review, MINOR 1), every run: stage 2's peak RSS
# at each target must be at most klk/tools/peak-ceiling.txt's (KiB), and
# stage 2 runs with KLK_PHASES=1 so that klk's `exprs:` line shows the
# checker gave expressions back (ast.kl `Exprs.release`): "chunks gone 0"
# (a parser recording bodies out of order turns releasing off) fails. (On a Mac the peak is shown
# only: macOS counts the pages klk gave back until it needs them.) Exit 0 iff
# every stage asked for ran and every comparison holds.
# --out DIR must be new or empty (no output of an earlier run is ever
# compared); the default is a new directory under ~/.cache (disk, not the
# tmpfs /tmp). The outputs (~350 MB for --quick, over 1 GB for --all) are
# deleted at the end, pass or fail, unless --keep (design §1.8).
# Memory: `ulimit -v 8000000`; with --checked `ulimit -v 24000000`: the
# checked klk never reuses memory (the leak check keeps every block), and
# after SH5's ports it needs ~45 M allocations, ~5 GB resident and more than
# 7.5 GB of address space on klk/main.kl (SELF_HOSTING_PLAN §57.7).
# KLC defaults to build/klc (bootstrap/build.sh's; since h2 the only klc, SELF_HOSTING_PLAN §85):
# stage 0 and stage 1 are its own and --dumps takes its `build --dump-at`, so the comparisons
# are klk against itself built by itself (until h2 KLC was the Rust klc, and stage 0 and its
# `dump-hir --raw --at` were the reference). The self-test, that a perturbed klk fails each
# gate: `stages.py fixedpoint-selftest`.
set -u
cd "$(dirname "$0")/../.." || exit 2
REPO=$PWD
. bootstrap/host.sh || exit 2
[ -n "$HOST" ] || { echo "fixedpoint: this machine ($(uname -sm)) is no host of klc's" >&2; exit 2; }
CACHE=${XDG_CACHE_HOME:-$HOME/.cache}
KLC=$REPO/build/klc
KLK1=
OUT=
KEEP=0
QUICK=0
CHECKED=0
O0=0
TEST=0
DUMPS=0
while [ $# -gt 0 ]; do
    case "$1" in
        --quick) QUICK=1 ;;
        --klc) KLC=$(realpath "$2"); shift ;;
        --klk) KLK1=$(realpath "$2"); shift ;;
        --out) OUT=$2; shift ;;
        --keep) KEEP=1 ;;
        --checked) CHECKED=1 ;;
        --O0) O0=1 ;;
        --test) TEST=1 ;;
        --dumps) DUMPS=1 ;;
        --all) CHECKED=1; O0=1; TEST=1; DUMPS=1 ;;
        *) echo "usage: fixedpoint.sh [--quick] [--klc KLC] [--klk KLK1] [--out DIR] [--keep] [--checked] [--O0] [--test] [--dumps] [--all]" >&2; exit 2 ;;
    esac
    shift
done
# (A developer build, `build-tools.sh --fast`, -O0: never the fixed point's klc, SELF_HOSTING_PLAN §96.)
if grep -qx 'build fast' "$(dirname "$KLC")/BUILD-INFO" 2>/dev/null; then
    echo "fixedpoint: $KLC is a fast developer build (its BUILD-INFO says \`build fast\`): build one with bootstrap/build.sh or klk/tools/build-tools.sh without --fast" >&2
    exit 2
fi
if [ -n "$OUT" ]; then
    mkdir -p "$OUT" && OUT=$(realpath "$OUT") || exit 2
fi
MADE=0
if [ -z "$OUT" ]; then
    mkdir -p "$CACHE" && OUT=$(mktemp -d "$CACHE/fixedpoint.XXXXXX") || exit 2
    MADE=1
elif [ -n "$(ls -A "$OUT")" ]; then
    echo "fixedpoint: --out $OUT isn't empty (an earlier run's outputs would be compared): give a new directory" >&2
    exit 2
fi
# The outputs go at the end, pass or fail, unless --keep.
cleanup() {
    if [ $KEEP = 1 ]; then
        echo "fixedpoint: outputs kept in $OUT"
    elif [ $MADE = 1 ]; then
        rm -rf "$OUT"
    else
        find "$OUT" -mindepth 1 -delete
    fi
}
trap cleanup EXIT
if ! python3 klk/tools/libpin.py --check; then
    echo "fixedpoint: FAILS (klk/libtext.kl isn't the library's)"
    exit 1
fi
if [ $CHECKED = 1 ]; then limit_memory 24000000; else limit_memory 8000000; fi
TARGETS=$(ir_targets .)
FAIL=0
echo "fixedpoint: klc $KLC, out $OUT"

# run LABEL CMD...: CMD with its time and peak RSS, stdout and stderr kept
# in OUT/LABEL.out and .err; prints one line; returns CMD's status.
run() {
    local label=$1
    shift
    timed "$OUT/$label.time" 1800 "$@" > "$OUT/$label.out" 2> "$OUT/$label.err"
    local rc=$?
    local t m
    read -r t m < <(tail -n 1 "$OUT/$label.time")
    printf '  %-28s exit %d, %6.2f s, %4d MB\n' "$label" "$rc" "$t" $((m / 1024))
    if [ $rc != 0 ]; then
        tail -n 3 "$OUT/$label.err" | cut -c1-200 | sed 's/^/    /'
    fi
    return $rc
}

# same NAME A B: byte-equal files, or a FAIL line.
same() {
    if cmp -s "$2" "$3"; then
        echo "  $1: identical"
    else
        echo "  $1: DIFFER ($2 $3; $(cmp "$2" "$3" 2>&1 | head -n 1))"
        FAIL=1
    fi
}

# same_exe NAME A B: byte-equal executables. On a Mac without their signatures and their LC_UUID
# (16 bytes Apple's linker makes from more than the output's text: two links of the same inputs, in
# two temporary directories, differ there and nowhere else).
same_exe() {
    if on_mac; then
        local f
        for f in "$2" "$3"; do
            cp "$f" "$f.unsigned" && codesign --remove-signature "$f.unsigned" || { echo "  $1: codesign fails on $f"; FAIL=1; return; }
            python3 - "$f.unsigned" <<'E' || { echo "  $1: $f isn't a 64-bit Mach-O file with one UUID"; FAIL=1; return; }
import struct, sys
b = bytearray(open(sys.argv[1], 'rb').read())
magic, _, _, _, ncmds = struct.unpack_from('<5I', b)
at, n = 32, 0
for _ in range(ncmds if magic == 0xfeedfacf else 0):
    cmd, size = struct.unpack_from('<2I', b, at)
    if cmd == 0x1b:
        b[at + 8:at + 24] = bytes(16)
        n += 1
    at += size
open(sys.argv[1], 'wb').write(b)
sys.exit(n != 1)
E
        done
        set -- "$1" "$2.unsigned" "$3.unsigned"
    fi
    same "$@"
}

# ir_by LABEL KLK: KLK's IR of klk/main.kl at each target, LABEL-T.ll
# (with KLK_PHASES=1: its lines go to stderr, LABEL-T.err).
ir_by() {
    local t
    for t in $TARGETS; do
        run "$1-$t" env KLK_PHASES=1 "$2" build --pinned --emit-ll --target "$t" klk/main.kl -o "$OUT/$1-$t.ll" || FAIL=1
    done
}

# ratchet: stage 2's peak RSS against klk/tools/peak-ceiling.txt, and the
# checker's release (klk's `exprs:` line) at each target.
ratchet() {
    local ceil t m note gone
    ceil=$(grep -v '^#' klk/tools/peak-ceiling.txt | head -n 1)
    for t in $TARGETS; do
        read -r _ m < <(tail -n 1 "$OUT/s2-$t.time")
        if on_mac; then
            echo "  peak s2-$t: $m KiB (the ceiling $ceil is Linux's)"
        elif [ "$m" -le "$ceil" ]; then
            echo "  peak s2-$t: $m KiB, at most $ceil (peak-ceiling.txt)"
        else
            echo "  peak s2-$t: $m KiB, OVER the ceiling $ceil (klk/tools/peak-ceiling.txt; SELF_HOSTING_PLAN §45.7)"
            FAIL=1
        fi
        note=$(grep -m 1 '^exprs: ' "$OUT/s2-$t.err")
        gone=$(sed -n 's/.*; chunks gone \([0-9]*\) of .*/\1/p' <<< "$note")
        if [ -n "$gone" ] && [ "$gone" -gt 0 ]; then
            echo "  release s2-$t: ${note#exprs: }"
        else
            echo "  release s2-$t: NO chunk given back (${note:-no exprs: line})"
            FAIL=1
        fi
    done
}

# library: (NIT 6) klc's embedded library is the tree's, as klk1 reads it.
library() {
    if ! "$KLC" dump-ast --modules --digest-builtin klk/main.kl > "$OUT/lib-klc.txt" 2>&1 \
        || ! "$OUT/klk1" dump-ast --modules --digest-builtin klk/main.kl > "$OUT/lib-klk.txt" 2>&1 \
        || ! cmp -s "$OUT/lib-klc.txt" "$OUT/lib-klk.txt"; then
        echo "fixedpoint: FAILS: $KLC doesn't embed this tree's library, or the klc-tools beside it or klk1 is missing or stale (dump-ast --modules --digest-builtin differs from klk1's, or fails): rebuild klc and klc-tools from the tree (bootstrap/build.sh)"
        local f
        for f in lib-klc lib-klk; do
            [ -s "$OUT/$f.txt" ] && ! grep -q '^file ' "$OUT/$f.txt" && echo "  $f: $(head -n 1 "$OUT/$f.txt" | cut -c1-300)"
        done
        exit 1
    fi
    rm -f "$OUT/lib-klc.txt" "$OUT/lib-klk.txt"
    echo "  library: klc's is the tree's"
}
# tools1: klk1's klc-tools, $OUT/klc-tools (see the header; P4).
tools1() {
    if [ -n "$KLK1" ] && [ -x "$(dirname "$KLK1")/klc-tools" ]; then
        cp "$(dirname "$KLK1")/klc-tools" "$OUT/klc-tools"
    elif [ $DUMPS = 1 ]; then
        run klc-tools1 "$KLC" build --target "$HOST" klk/tools.kl -o "$OUT/klc-tools"
    else
        ln -s "$(dirname "$KLC")/klc-tools" "$OUT/klc-tools"
    fi
}
if [ -n "$KLK1" ]; then
    cp "$KLK1" "$OUT/klk1"
    echo "klk1 given: $KLK1"
    tools1 || { echo "fixedpoint: FAILS (klc can't build klc-tools)"; exit 1; }
    library || { echo "fixedpoint: FAILS (the library check didn't run)"; exit 1; }
fi

echo "stage 0: klc's IR"
for t in $TARGETS; do
    run "klc-$t" "$KLC" build --emit-ll --target "$t" klk/main.kl -o "$OUT/klc-$t.ll" || { echo "fixedpoint: FAILS (klc fails on klk/main.kl)"; exit 1; }
done

if [ -z "$KLK1" ]; then
    echo "stage 1: klk1 (klc's)"
    run klk1 "$KLC" build --target "$HOST" klk/main.kl -o "$OUT/klk1" || { echo "fixedpoint: FAILS (klc can't build klk)"; exit 1; }
    tools1 || { echo "fixedpoint: FAILS (klc can't build klc-tools)"; exit 1; }
    library || { echo "fixedpoint: FAILS (the library check didn't run)"; exit 1; }
fi

echo "stage 2: klk1 on klk"
ir_by s2 "$OUT/klk1"
echo "comparison 1: s2 == klc"
for t in $TARGETS; do
    same "s2-$t.ll" "$OUT/s2-$t.ll" "$OUT/klc-$t.ll"
done
echo "the peak ratchet"
ratchet

KLK2=
if [ $QUICK = 0 ]; then
    run klk2 "$OUT/klk1" build --pinned --target "$HOST" klk/main.kl -o "$OUT/klk2" && KLK2=$OUT/klk2 || FAIL=1
    echo "comparison 2: klk2 == klk1"
    same_exe klk2 "$OUT/klk2" "$OUT/klk1"
    echo "stage 3: klk2 on klk"
    ir_by s3 "$OUT/klk2"
    run klk3 "$OUT/klk2" build --pinned --target "$HOST" klk/main.kl -o "$OUT/klk3" || FAIL=1
    echo "comparison 3: s3 == s2, klk3 == klk2"
    for t in $TARGETS; do
        same "s3-$t.ll" "$OUT/s3-$t.ll" "$OUT/s2-$t.ll"
    done
    same_exe klk3 "$OUT/klk3" "$OUT/klk2"
fi

# variant NAME FLAGS...: stage 1 by `klc build FLAGS`, its s2 against klc's.
variant() {
    local name=$1
    shift
    echo "variant $name: klc build $*"
    run "klk1$name" "$KLC" build "$@" --target "$HOST" klk/main.kl -o "$OUT/klk1$name" || { FAIL=1; return; }
    ir_by "s2$name" "$OUT/klk1$name"
    local t
    for t in $TARGETS; do
        same "s2$name-$t.ll" "$OUT/s2$name-$t.ll" "$OUT/klc-$t.ll"
        if grep -q "check failed\|panic" "$OUT/s2$name-$t.err"; then
            echo "  s2$name-$t: $(grep -m 1 "check failed\|panic" "$OUT/s2$name-$t.err")"
            FAIL=1
        fi
        # (The checked klk1 must print its leak line: a missing one fails.)
        if [ "$name" = c ]; then
            local leak
            leak=$(grep -m 1 '^leak check:' "$OUT/s2$name-$t.err")
            echo "  s2$name-$t: ${leak:-no leak check line}"
            case "$leak" in
                "leak check: 0 allocations outstanding"*) ;;
                *) FAIL=1 ;;
            esac
        fi
    done
}
[ $CHECKED = 1 ] && variant c --checked --leak-check
[ $O0 = 1 ] && variant o -O0

if [ $TEST = 1 ]; then
    # (klk2 if this run built it, else klk1.)
    K=${KLK2:-$OUT/klk1}
    echo "variant test: $(basename "$K") test klk/main.kl against klc test"
    run test-klc "$KLC" test klk/main.kl || FAIL=1
    run test-klk "$K" test --pinned klk/main.kl || FAIL=1
    same "test output" "$OUT/test-klk.out" "$OUT/test-klc.out"
fi

if [ $DUMPS = 1 ]; then
    echo "variant dumps: klk1 --dump-at against klc's (x86_64-linux)"
    for at in B C D; do
        run "dump-klc-$at" "$KLC" build --pinned --dump-at "$at" --target x86_64-linux klk/main.kl -o - || FAIL=1
        run "dump-klk-$at" "$OUT/klk1" build --pinned --dump-at "$at" --target x86_64-linux klk/main.kl -o "$OUT/dump-klk-$at.txt" || FAIL=1
        # (Every line but klc's tail after the program, held out:
        # borrow.rs's builder `inputs` at B (SH5's) and the
        # diagnostics/`phases` trailer, which klk's `--dump-at` doesn't
        # print. `static_edges`, the expansion test's edges, is compared
        # since SH2d3.)
        local_cut() { sed '/^diagnostics$/,$d' "$1" | grep -v '^inputs F'; }
        local_cut "$OUT/dump-klc-$at.out" > "$OUT/dump-klc-$at.cut"
        local_cut "$OUT/dump-klk-$at.txt" > "$OUT/dump-klk-$at.cut"
        same "dump $at (held out: klc's tail)" "$OUT/dump-klk-$at.cut" "$OUT/dump-klc-$at.cut"
    done
fi

if [ $FAIL = 0 ]; then
    echo "fixedpoint: holds"
else
    echo "fixedpoint: FAILS"
fi
exit $FAIL
