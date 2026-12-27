#!/bin/bash
# klk/tools/gates.sh: the merge gates since h2 (SELF_HOSTING_PLAN §81, §85; SH6's design §6.2),
# run with the Kl klc alone: build/klc and build/klc-tools (bootstrap/build.sh's). The Rust klc's
# answers are the stored ones (tests/expect), updated with klc since (`--update KEY...`).
#
#   klk/tools/gates.sh [--klc K] [--only G,G...] [--skip G,G...] [--quick] [--log DIR]
#                      [--no-probes] [--allow-skips]
#
# The gates, in this order (each its log in DIR, default a new TMPDIR/kl-gates.XXXXXX):
#   build-info  K's BUILD-INFO `sources` are this tree's (bootstrap/sources_digest.py): a stale
#               klc fails here, before anything is judged, and so does a fast developer build
#               (BUILD-INFO `build fast`: build-tools.sh --fast, -O0); K and its klc-tools are
#               the binaries BUILD-INFO records (`klc`, `klc-tools`: sha256), and both carry
#               the sources' digest as their build ID (klk/buildid.kl, D2); and `klc` loads no
#               tool module nor dump printer (`K dump-ast --modules klk/main.kl`, ARCHITECTURE
#               invariant 13) (P4's review, MINOR 1 and 2; SELF_HOSTING_PLAN §101)
#   corpus      SH5's probe corpus is the one tests/expect/frozen-probes.source describes
#               (frozen.py --ensure-corpus: checked, or unpacked from its archive): a missing or
#               different corpus FAILS (§81.7), unless --no-probes, which leaves the probes out of
#               frozen, selfcheck and props and says so in the summary
#   expect      klk/tools/expect.py --compiler K: the corpus's stored results (§70, §81)
#   lint        expect.py --only lint,lintfix: `klc lint` on tests/lint (the `// lint:` marks
#               checked) and the corpus, the usage; tests/lint's fixes on copies (checked,
#               formatted, a fixed point) (§86)
#   lintrepo    klk/tools/lint-repo.sh --klc K: the repository is lint-clean, `klc lint -D warnings`
#               over klk (klk/.kllint), examples, tests/libtests and the guide's programs
#               (docs/guide/.kllint), and the embedded library (`--lib` at klausscpu-linux and
#               klausscpu-none, KLK_LIB=lib: L8, §122), and no lint attribute in klk (§111;
#               lint-design.md 5.3)
#   lintrun     expect.py --only lintrun: every run program with `klc lint --fix -W all`
#               applied must still give its stored `run` record (§86; lint-design.md 5.2)
#   unitgold    klk/tools/unitgold.py --compiler K: the checker unit tests' golden dumps (§75)
#   unittests   K test klk/main.kl and K test klk/tools.kl: klk's own `test fn`s (§81; the Fable
#               review found no gate ran them)
#   lspgold     klk/tools/lspgold.py --compiler K: the language server's stored answers (§81)
#   lspnocache  klk/tools/lspgold.py --compiler K --nocache: the same records with the server's
#               analysis cache off (KLK_LSP_NOCACHE=1, R2's reference, §89), but the fault and
#               batch records whose spec counts analyses: the cache changes no answer
#   frozen      klk/tools/frozen.py --compiler K: klc's answers on the probes, SH5m's mutants,
#               fmt's, Markdown's and gen-board's mutants (§81; the probes from the repository's
#               tests/frozen/sh5-corpus.tar.xz, unpacked into ~/.cache/kl-sh5-corpus)
#   selfcheck   stages.py selfcheck --klk K --guide DIR (--probes 10 where the corpus is): klc's
#               debug checks, ported (§75)
#   props       sh6.py sessions, then sh6.py props --klc K (§75.4); then sh6.py onoff on every 10th
#               program: the server's recorder changes no diagnostic (invariant 15; §171)
#   applyfix    sh6.py applyfix --klc K: every quick fix the server offers on the
#               repository's files applied and the file checked again (KF16, §83.2; the known
#               exceptions in applyfix-known.txt)
#   fixedpoint  klk/tools/fixedpoint.sh --klc K --dumps (stage 1 built by K; --quick with --quick)
#   suite       KLC=K cargo test --release --manifest-path tests/Cargo.toml: tests/suite.rs and
#               tests/kf10.rs, as a package of their own that builds no compiler (§81). The
#               categories it skips (klausscpu builds, bare-metal runs, debug information: the
#               toolchain checkouts beside this one, or KLAUSSCPU_LLVM_BIN, KLC_KLAUSSCPU_RUNTIME,
#               KLC_KLAUSSCC, are missing) are counted, and any FAILS the gate unless --allow-skips
#               (§81.7: after h2 the suite is the only judge of them)
# --quick: expect, lint, lintrun, lspgold, lspnocache and frozen every 10th job, props every 4th, fixedpoint --quick.
# Environment: GATES_CARGO (default `cargo`): the cargo command, e.g. a slot wrapper
# (`~/.cache/kl-cargo-slot.sh cargo`); CARGO_TARGET_DIR defaults to <repo>/target.
# Whole-corpus gates take long (on 24 cores, a busy machine: expect 3-5 min, unittests 2, lspgold
# 4-9, frozen 13-51 with the probes, selfcheck 3, props 11, fixedpoint 3, the suite 11: about an hour
# to 1.5); run it under the machine's heavy-job and corpus locks: gates.sh takes neither itself, so the
# caller must (`flock -o ~/.cache/kl-oracle-full.lock`, klk/tools/README.md; refactor_check.py takes
# the corpus lock when it runs gates.sh). Exit 0 iff every gate run passed; the summary lists each.
#
# On a Mac every gate runs too: the stored answers are the PC's, but for tests/expect/arm64-macos.txt
# and what tests/macos-skip.txt leaves out; the programs run are built for the Mac (§157).
#
# DIR/summary.txt (klk/tools/refactor_check.py --from-log DIR reads it; SELF_HOSTING_PLAN §87.6):
# removed at the start, then written as the run ends, however it ends (an EXIT trap): `gates-summary
# 2`; `klc K`; the tree judged, taken at the start (klk/tools/treeid.py: `head`, `dirty`,
# `worktree`, `sources`); `flags` (--quick, --only, --skip, --no-probes, --allow-skips, or `none`);
# a `PASS`/`FAIL` line for each gate run and `SKIP  NAME (why)` for each not run; the warnings;
# `exit N`, gates.sh's exit status. A summary without its `exit` line is of a run that was killed.
set -u
cd "$(dirname "$0")/../.." || exit 2
REPO=$PWD
. bootstrap/host.sh || exit 2
K=$REPO/build/klc
ONLY=
SKIP=
QUICK=0
LOG=
NO_PROBES=0
ALLOW_SKIPS=0
while [ $# -gt 0 ]; do
    case "$1" in
        --klc) K=$(realpath "$2"); shift ;;
        --only) ONLY=",$2,"; shift ;;
        --skip) SKIP=",$2,"; shift ;;
        --quick) QUICK=1 ;;
        --log) mkdir -p "$2" && LOG=$(realpath "$2") || exit 2; shift ;;
        --no-probes) NO_PROBES=1 ;;
        --allow-skips) ALLOW_SKIPS=1 ;;
        *) echo "usage: gates.sh [--klc K] [--only G,G...] [--skip G,G...] [--quick] [--log DIR] [--no-probes] [--allow-skips]" >&2; exit 2 ;;
    esac
    shift
done
[ -n "$LOG" ] || LOG=$(mktemp -d "${TMPDIR:-/tmp}/kl-gates.XXXXXX") || exit 2
# (A Mac has no KlaussCPU toolchain or emulator: the suite's categories that need them are left out,
# and counted, as with --allow-skips. SELF_HOSTING_PLAN §157 says what each gate judges there.)
on_mac && ALLOW_SKIPS=1
want() {
    { [ -z "$ONLY" ] || [[ $ONLY == *",$1,"* ]]; } && [[ $SKIP != *",$1,"* ]]
}

# The language server's gates rename in folders with no `.git` under DIR/work and TMPDIR. klc then looks
# for users of the module in the folders above, and refuses once it has read 50,000 of them
# (lsp_rename.kl `FAR_DIRS`): answers differ for a reason that isn't the compiler's. So no such place.
crowded() {
    local d n
    d=$(realpath "$1") || return 1
    while [ "$d" != / ] && [ "$d" != "$(realpath "$HOME")" ] && [ ! -e "$d/.git" ]; do
        n=$(find "$d" -mindepth 1 -name '.*' -prune -o -type d -print 2>/dev/null | head -n 40000 | wc -l)
        if [ "$n" -ge 40000 ]; then
            echo "gates: $2 ($1) is below $d, which has 40,000 folders or more and no .git: klc's rename refuses there, so lspgold, lspnocache, props and the suite would fail. Give another place (--log DIR, TMPDIR)" >&2
            return 0
        fi
        d=$(dirname "$d")
    done
    return 1
}
if want lspgold || want lspnocache || want props || want suite; then
    if crowded "$LOG" "the log directory" || crowded "${TMPDIR:-/tmp}" TMPDIR; then
        exit 2
    fi
fi

GATES=(build-info corpus expect lint lintrepo lintrun unitgold unittests lspgold lspnocache frozen selfcheck props applyfix fixedpoint suite)
RESULTS=()
NOTES=()
FLAGS=()
[ $QUICK = 1 ] && FLAGS+=(--quick)
[ -n "$ONLY" ] && ONLY1=${ONLY#,} && FLAGS+=("--only ${ONLY1%,}")
[ -n "$SKIP" ] && SKIP1=${SKIP#,} && FLAGS+=("--skip ${SKIP1%,}")
[ $NO_PROBES = 1 ] && FLAGS+=(--no-probes)
[ $ALLOW_SKIPS = 1 ] && FLAGS+=(--allow-skips)
# (The summary: an old one never outlives this run; the tree is taken now, before any gate.)
rm -f "$LOG/summary.txt"
TREE=$(python3 klk/tools/treeid.py "$REPO" 2>&1) || TREE="tree unknown: $TREE"
DONE=" "
finish() {
    local rc=$? g why
    {
        echo "gates-summary 2"
        echo "klc $K"
        echo "$TREE"
        echo "flags ${FLAGS[*]:-none}"
        [ ${#RESULTS[@]} -gt 0 ] && printf '%s\n' "${RESULTS[@]}"
        for g in "${GATES[@]}"; do
            [[ $DONE == *" $g "* ]] && continue
            if ! want "$g"; then why="--only/--skip"
            elif [ "$g" = corpus ] && [ $NO_PROBES = 1 ]; then why="--no-probes"
            elif [ "$g" = corpus ]; then why="no gate that reads the probes"
            else why="not reached"
            fi
            echo "SKIP  $g ($why)"
        done
        [ ${#NOTES[@]} -gt 0 ] && printf '%s\n' "${NOTES[@]}"
        echo "exit $rc"
    } > "$LOG/summary.txt"
}
trap finish EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
if [ ! -x "$K" ] || [ ! -x "$(dirname "$K")/klc-tools" ]; then
    echo "gates: no klc and klc-tools at $(dirname "$K") (bootstrap/build.sh)" >&2
    exit 2
fi
CARGO=${GATES_CARGO:-cargo}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$REPO/target}
PROBES=0
EVERY=1
[ $QUICK = 1 ] && EVERY=10
# (Every tool is given K, and $KLC is K for those that read it.)
export KLC=$K
WORK=$LOG/work
mkdir -p "$WORK"
FAIL=0
FROZEN_ARGS=()

# gate NAME CMD...: CMD's output in LOG/NAME.log, its last line shown, its time.
gate() {
    local name=$1
    shift
    want "$name" || return 0
    DONE+="$name "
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

# klc's klk modules (invariant 13's count: update it deliberately when a compiler module is added or removed).
KLC_MODULES=66

build_info() {
    local want got
    want=$(python3 -c "import sys; sys.path.insert(0, 'bootstrap'); import sources_digest; print(sources_digest.digest('.'))") || return 2
    got=$(sed -n 's/^sources //p' "$(dirname "$K")/BUILD-INFO" 2>/dev/null)
    echo "the tree's sources $want; $(dirname "$K")/BUILD-INFO's ${got:-none}"
    [ "$want" = "$got" ] || { echo "stale: rebuild with bootstrap/build.sh"; return 1; }
    # (build-tools.sh --fast's -O0 pair is for edit-and-test only, SELF_HOSTING_PLAN §96.)
    if grep -qx 'build fast' "$(dirname "$K")/BUILD-INFO"; then
        echo "a fast developer build (BUILD-INFO: build fast, -O0): the gates need bootstrap/build.sh's klc or build-tools.sh's without --fast"
        return 1
    fi
    # (The pair is the one BUILD-INFO records: neither half rebuilt or copied in since.)
    local d b sha rec
    d=$(dirname "$K")
    local f
    for b in klc klc-tools; do
        # (The `klc` record is for K itself, which may be named otherwise: the review's MINOR 2.)
        if [ "$b" = klc ]; then f=$K; else f=$d/$b; fi
        rec=$(sed -n "s/^$b \([0-9a-f]\{16\}\)\$/\1/p" "$d/BUILD-INFO")
        sha=$(sha256 < "$f" | cut -c1-16)
        if [ "$rec" != "$sha" ]; then
            echo "$f isn't the one BUILD-INFO records for $b (sha256 $sha, BUILD-INFO ${rec:-none}): rebuild the pair with bootstrap/build.sh"
            return 1
        fi
        # (Its build ID, D2: klc-tools refuses a klc whose ID isn't its own.)
        if ! LC_ALL=C grep -aqF "$want" "$f"; then
            echo "$f doesn't carry the sources' digest as its build ID (klk/buildid.kl): built without --build-id"
            return 1
        fi
    done
    echo "klc and klc-tools: the binaries BUILD-INFO records (sha256), each with the build ID $want"
    # (Invariant 13: no tool module and no dump printer in klc's modules.)
    local bad
    "$K" dump-ast --modules klk/main.kl > "$WORK/modules.txt" || { echo "$K dump-ast --modules klk/main.kl fails"; return 1; }
    bad=$(grep -oE 'path: "klk/(dump|dumphir|dumpide|dumpcmd|hirio|klfmt|lsp|lsp_[a-z_]+|super|lint|lint_[a-z_]+|selfcheck|doc[a-z_]*|markdown|genboard|unicode|json)\.kl"' "$WORK/modules.txt" | sort -u | tr '\n' ' ')
    if [ -n "$bad" ]; then
        echo "klc loads tool modules or dump printers (ARCHITECTURE invariant 13): $bad"
        return 1
    fi
    # (The count is recorded, so a new compiler module is a deliberate one-line change here, and a
    # tools-only module with an off-pattern name can't slip in unseen: the review's NIT 1.)
    local n
    n=$(grep -c '^module .* path: "klk/' "$WORK/modules.txt")
    if [ "$n" -eq 0 ]; then
        echo "klc's module list has no klk module (dump-ast --modules changed its format?): the invariant 13 check judged nothing"
        return 1
    fi
    if [ "$n" -ne "$KLC_MODULES" ]; then
        echo "klc loads $n klk modules, not the $KLC_MODULES recorded (KLC_MODULES in gates.sh): if the change is deliberate and none is a tool module (invariant 13), update KLC_MODULES; else a tool module crept in"
        return 1
    fi
    echo "klc's klk modules: $n, no tool module or dump printer (invariant 13)"
    echo "current"
}

props() {
    local s=$WORK/sessions
    python3 klk/tools/sh6.py sessions --sessions "$s" --probes "$PROBES" --tmp "$WORK/sh6" || return 2
    local rc=0
    python3 klk/tools/sh6.py props --klc "$K" --sessions "$s" --tmp "$WORK/sh6" \
        --every $([ $QUICK = 1 ] && echo 4 || echo 1) || rc=1
    python3 klk/tools/sh6.py onoff --klc "$K" --tmp "$WORK/sh6" --every $([ $QUICK = 1 ] && echo 100 || echo 10) || rc=1
    return $rc
}

selfcheck() {
    local pr=()
    [ $PROBES != 0 ] && pr=(--probes "$PROBES")
    python3 klk/tools/stages.py selfcheck --klk "$K" --guide "$WORK/guide" --jobs "$(cpus)" ${pr[@]+"${pr[@]}"}
}

applyfix() {
    python3 klk/tools/sh6.py applyfix --klc "$K" --tmp "$WORK/applyfix" --jobs 12
}

fixedpoint() {
    local q=()
    [ $QUICK = 1 ] && q=(--quick)
    klk/tools/fixedpoint.sh --klc "$K" --dumps ${q[@]+"${q[@]}"} --out "$WORK/fixedpoint"
}

unittests() {
    local rc=0 f
    for f in klk/main.kl klk/tools.kl; do
        echo "-- $K test $f"
        "$K" test "$f" || rc=1
    done
    echo "-- klk/tools/expect_test.py"
    python3 klk/tools/expect_test.py || rc=1
    return $rc
}

corpus() {
    python3 klk/tools/frozen.py --ensure-corpus
}

suite() {
    local raw=$WORK/suite.out rc n
    # (The cargo command alone without the caller's descriptors beyond 0-2: the suite's process
    # tests count the descriptors a child is given, with one to spare. Only here, so a lock the
    # caller holds through an inherited descriptor is kept for the other gates: the re-check's NIT-R2.)
    (
        # (/dev/fd: this subshell's own, on Linux and on a Mac.)
        for fd in /dev/fd/*; do
            fd=${fd##*/}
            [ "$fd" -gt 2 ] 2>/dev/null && eval "exec $fd>&-" 2>/dev/null
        done
        exec $CARGO test --release --manifest-path tests/Cargo.toml --no-fail-fast > "$raw" 2>&1
    )
    rc=$?
    cat "$raw"
    n=$(grep -c '^note: .* skipped (' "$raw")
    echo
    echo "suite: $n categories skipped$([ "$n" != 0 ] && echo ':'; true)"
    grep '^note: .* skipped (' "$raw" | sed 's/^note: /  /'
    grep '^skip  ' "$raw" | sed 's/^skip  /  (not a category: /; s/$/)/'
    if [ "$n" != 0 ]; then
        if [ $ALLOW_SKIPS = 1 ]; then
            echo "$n categories skipped (--allow-skips)" > "$WORK/suite.skips"
        else
            echo "suite: FAIL: $n categories skipped (the toolchain checkouts beside this one, or their variables, are missing; --allow-skips accepts it)"
            return 1
        fi
    fi
    return $rc
}

echo "gates: klc $K, logs $LOG$([ $QUICK = 1 ] && echo ', quick')"
gate build-info build_info
if want build-info && [ $FAIL != 0 ]; then
    printf '%s\n' "${RESULTS[@]}"
    echo "gates: FAIL (a stale or fast klc judges nothing)"
    exit 1
fi
if [ $NO_PROBES = 1 ]; then
    FROZEN_ARGS=(--no-probes)
    NOTES+=("WARNING: --no-probes: SH5's probes were NOT checked (frozen's 36,914 records, selfcheck's and props' samples)")
elif want frozen || want selfcheck || want props || want corpus; then
    gate corpus corpus
    if grep -q 'is the stored one' "$LOG/corpus.log" 2>/dev/null; then
        PROBES=10
    fi
fi
gate expect python3 klk/tools/expect.py --compiler "$K" --every $EVERY --tmp "$WORK/expect"
gate lint python3 klk/tools/expect.py --compiler "$K" --only lint,lintfix --every $EVERY --tmp "$WORK/lint"
gate lintrepo klk/tools/lint-repo.sh --klc "$K" --tmp "$WORK/lintrepo"
gate lintrun python3 klk/tools/expect.py --compiler "$K" --only lintrun --every $EVERY --tmp "$WORK/lintrun"
gate unitgold python3 klk/tools/unitgold.py --compiler "$K" --tmp "$WORK/unitgold"
gate unittests unittests
gate lspgold python3 klk/tools/lspgold.py --compiler "$K" --every $EVERY --tmp "$WORK/lspgold"
gate lspnocache python3 klk/tools/lspgold.py --compiler "$K" --nocache --every $EVERY --tmp "$WORK/lspnocache"
gate frozen python3 klk/tools/frozen.py --compiler "$K" --every $EVERY --tmp "$WORK/frozen" ${FROZEN_ARGS[@]+"${FROZEN_ARGS[@]}"}
gate selfcheck selfcheck
gate props props
gate applyfix applyfix
gate fixedpoint fixedpoint
gate suite suite
[ -f "$WORK/suite.skips" ] && NOTES+=("WARNING: the suite: $(cat "$WORK/suite.skips")")
echo
printf '%s\n' "${RESULTS[@]}"
[ ${#NOTES[@]} -gt 0 ] && printf '%s\n' "${NOTES[@]}"
# (The summary, DIR/summary.txt, is written by `finish` as gates.sh exits.)
if [ $FAIL = 0 ]; then
    echo "gates: PASS"
    rm -rf "$WORK"
else
    echo "gates: FAIL"
fi
exit $FAIL
