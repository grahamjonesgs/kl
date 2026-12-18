#!/bin/bash
# klk/tools/gates.sh: the gates that stand after h2 (SELF_HOSTING_PLAN §81; SH6's design §6.2),
# run with the Kl klc alone: build/klc and build/klc-tools (bootstrap/build.sh's), no Rust klc,
# no cargo build of src/. klc's answers are the stored ones.
#
#   klk/tools/gates.sh [--klc K] [--only G,G...] [--skip G,G...] [--quick] [--log DIR]
#
# The gates, in this order (each its log in DIR, default a new ~/.cache/kl-gates.XXXXXX):
#   build-info  K's BUILD-INFO `sources` are this tree's (bootstrap/sources_digest.py): a stale
#               klc fails here, before anything is judged
#   expect      klk/tools/expect.py --compiler K: the corpus's stored results (§70, §81)
#   unitgold    klk/tools/unitgold.py --compiler K: the checker unit tests' golden dumps (§75)
#   unittests   K test klk/main.kl and K test klk/tools.kl: klk's own `test fn`s (§81; the Fable
#               review found no gate ran them)
#   lspgold     klk/tools/lspgold.py --compiler K: the language server's stored answers (§81)
#   frozen      klk/tools/frozen.py --compiler K: klc's answers on the probes, SH5m's mutants,
#               fmt's, Markdown's and gen-board's mutants (§81; the probes where
#               ~/.cache/kl-sh5-corpus is)
#   selfcheck   stages.py selfcheck --klk K --guide DIR (--probes 10 where the corpus is): klc's
#               debug checks, ported (§75)
#   props       sh6.py sessions, then sh6.py props --klc /nonexistent --new K --kind klk (§75.4)
#   fixedpoint  klk/tools/fixedpoint.sh --klc K --dumps (stage 1 built by K; --quick with --quick)
#   suite       KLC=K cargo test --release --manifest-path tests/Cargo.toml: tests/suite.rs and
#               tests/kf10.rs, as a package of their own that builds no compiler (§81)
# --quick: expect, lspgold and frozen every 10th job, props every 4th, fixedpoint --quick.
# Environment: GATES_CARGO (default `cargo`): the cargo command, e.g. a slot wrapper
# (`~/.cache/kl-cargo-slot.sh cargo`); CARGO_TARGET_DIR defaults to <repo>/target.
# Whole-corpus gates take long (on 24 cores, a busy machine: expect 3-5 min, unittests 2, lspgold
# 4-9, frozen 13-51 with the probes, selfcheck 3, props 11, fixedpoint 3, the suite 11: about an hour
# to 1.5); run it under the machine's heavy-job and corpus locks. Exit 0 iff every gate run passed; the summary lists each.
set -u
cd "$(dirname "$0")/../.." || exit 2
REPO=$PWD
K=$REPO/build/klc
ONLY=
SKIP=
QUICK=0
LOG=
while [ $# -gt 0 ]; do
    case "$1" in
        --klc) K=$(realpath "$2"); shift ;;
        --only) ONLY=",$2,"; shift ;;
        --skip) SKIP=",$2,"; shift ;;
        --quick) QUICK=1 ;;
        --log) mkdir -p "$2" && LOG=$(realpath "$2") || exit 2; shift ;;
        *) echo "usage: gates.sh [--klc K] [--only G,G...] [--skip G,G...] [--quick] [--log DIR]" >&2; exit 2 ;;
    esac
    shift
done
[ -n "$LOG" ] || LOG=$(mktemp -d "$HOME/.cache/kl-gates.XXXXXX") || exit 2
if [ ! -x "$K" ] || [ ! -x "$(dirname "$K")/klc-tools" ]; then
    echo "gates: no klc and klc-tools at $(dirname "$K") (bootstrap/build.sh)" >&2
    exit 2
fi
CARGO=${GATES_CARGO:-cargo}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$REPO/target}
CORPUS=$HOME/.cache/kl-sh5-corpus
PROBES=0
[ -f "$CORPUS/probes.lst" ] && PROBES=10
EVERY=1
[ $QUICK = 1 ] && EVERY=10
# (Nothing here may reach a Rust klc: every tool is given K, and $KLC is K for those that read it.)
export KLC=$K
WORK=$LOG/work
mkdir -p "$WORK"
RESULTS=()
FAIL=0

want() {
    { [ -z "$ONLY" ] || [[ $ONLY == *",$1,"* ]]; } && [[ $SKIP != *",$1,"* ]]
}

# gate NAME CMD...: CMD's output in LOG/NAME.log, its last line shown, its time.
gate() {
    local name=$1
    shift
    want "$name" || return 0
    local t0=$SECONDS
    echo "== $name: $*"
    "$@" > "$LOG/$name.log" 2>&1
    local rc=$?
    local dt=$((SECONDS - t0))
    tail -n 3 "$LOG/$name.log" | sed 's/^/   /'
    if [ $rc = 0 ]; then
        RESULTS+=("PASS  $name (${dt} s)")
    else
        RESULTS+=("FAIL  $name (exit $rc, ${dt} s; $LOG/$name.log)")
        FAIL=1
    fi
}

build_info() {
    local want got
    want=$(python3 -c "import sys; sys.path.insert(0, 'bootstrap'); import sources_digest; print(sources_digest.digest('.'))") || return 2
    got=$(sed -n 's/^sources //p' "$(dirname "$K")/BUILD-INFO" 2>/dev/null)
    echo "the tree's sources $want; $(dirname "$K")/BUILD-INFO's ${got:-none}"
    [ "$want" = "$got" ] || { echo "stale: rebuild with bootstrap/build.sh"; return 1; }
    echo "current"
}

props() {
    local s=$WORK/sessions
    python3 klk/tools/sh6.py sessions --klc /nonexistent --sessions "$s" --probes "$PROBES" --tmp "$WORK/sh6" || return 2
    python3 klk/tools/sh6.py props --klc /nonexistent --new "$K" --kind klk --sessions "$s" --tmp "$WORK/sh6" \
        --every $([ $QUICK = 1 ] && echo 4 || echo 1)
}

selfcheck() {
    local pr=()
    [ $PROBES != 0 ] && pr=(--probes "$PROBES")
    python3 klk/tools/stages.py selfcheck --klk "$K" --guide "$WORK/guide" --jobs "$(nproc)" "${pr[@]}"
}

fixedpoint() {
    local q=()
    [ $QUICK = 1 ] && q=(--quick)
    klk/tools/fixedpoint.sh --klc "$K" --dumps "${q[@]}" --out "$WORK/fixedpoint"
}

unittests() {
    local rc=0 f
    for f in klk/main.kl klk/tools.kl; do
        echo "-- $K test $f"
        "$K" test "$f" || rc=1
    done
    return $rc
}

suite() {
    $CARGO test --release --manifest-path tests/Cargo.toml --no-fail-fast
}

echo "gates: klc $K, logs $LOG$([ $QUICK = 1 ] && echo ', quick')"
gate build-info build_info
if want build-info && [ $FAIL != 0 ]; then
    printf '%s\n' "${RESULTS[@]}"
    echo "gates: FAIL (a stale klc judges nothing)"
    exit 1
fi
gate expect python3 klk/tools/expect.py --compiler "$K" --every $EVERY --tmp "$WORK/expect"
gate unitgold python3 klk/tools/unitgold.py --compiler "$K" --tmp "$WORK/unitgold"
gate unittests unittests
gate lspgold python3 klk/tools/lspgold.py --compiler "$K" --every $EVERY --tmp "$WORK/lspgold"
gate frozen python3 klk/tools/frozen.py --compiler "$K" --every $EVERY --tmp "$WORK/frozen"
gate selfcheck selfcheck
gate props props
gate fixedpoint fixedpoint
gate suite suite
echo
printf '%s\n' "${RESULTS[@]}"
if [ $FAIL = 0 ]; then
    echo "gates: PASS"
    rm -rf "$WORK"
else
    echo "gates: FAIL"
fi
exit $FAIL
