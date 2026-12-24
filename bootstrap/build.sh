#!/bin/bash
# bootstrap/build.sh: the Kl compiler `klc` and its tools `klc-tools`, built from the committed
# seed, with no Rust (SH6h; SH6's design §6.1, SELF_HOSTING_PLAN §76).
#
#   bootstrap/build.sh [--out DIR] [--keep] [--ir-out DIR] [--jobs N]
#   bootstrap/build.sh --verify-seed [--rust-klc KLC]
#
# It runs on x86_64 Linux and on a Mac (arm64); --verify-seed on x86_64 Linux only. HOST below is
# the machine's own target, x86_64-linux or arm64-macos (bootstrap/host.sh).
#
# The build, from the repository root (relative paths: klk/main.kl is the IR's source_filename),
# under `ulimit -v 8000000` (macOS has no such limit):
#   c0  clang seed.bc + the seed's klrt.c        the seed's compiler (bootstrap/SEED's newest:
#                                                bootstrap/klc-seed.bc.xz's HOST part)
#   c1  c0 build klk/main.kl                     this tree's compiler, built by the seed's
#   c2  c1 build klk/main.kl, and IR_b:          this tree's compiler, built by itself
#       c1 build --emit-ll at x86_64-linux, klausscpu-linux and arm64-macos (TARGETS, on either
#       machine: the IR doesn't depend on where klc runs, so BUILD-INFO's `ir` lines are the same
#       on the PC and on a Mac)
#   IR_c: c2 build --emit-ll at each target
#   the fixed point: IR_b == IR_c at each target, byte for byte (two compilers built from this
#       tree, one by the seed's compiler and one by itself, give the same IR)
#   klc-tools: c2 build klk/tools.kl
# c2 and klc-tools are built with `--build-id` the sources' digest (bootstrap/sources_digest.py:
# klk/buildid.kl's `ID`, which klc gives klc-tools, and klc-tools refuses a klc with another: D2,
# SELF_HOSTING_PLAN §101); c1 (the seed's build) and the IR (IR_b, IR_c) without it, so the fixed
# point and the seeds are as before (a tree without klk/buildid.kl, before D2: no `--build-id`).
# Then klc (c2) and klc-tools are installed into DIR (default <repo>/build), with BUILD-INFO.
# A klc in <repo>/build finds the checkouts beside the repository (klausscpu-runtime,
# klausscpu-llvm/build/bin, klausscc) by its own path; it embeds its library (klk/libtext.kl).
# --ir-out DIR keeps IR_c (klc-T.ll) there; --keep keeps the work directory (DIR/.work); --jobs N
# runs at most N of the steps at once (default 3, the most there are; each takes up to ~0.8 GB).
#
# --verify-seed (the audit chain, SH6's design §6.1; two seeds since RS, SELF_HOSTING_PLAN §117),
# one command from this tree back to the Rust klc, in checks that each end `holds` or `FAILS` in
# the summary at the end:
#   - the newest seed rebuilds itself: its own chain (this script's build, this bootstrap/) at its
#     source commit gives the seed again (a Mac's own way in, the seed's arm64-macos part, is
#     checked here too: it is klc's IR like the others, and needs no Mac to be rebuilt);
#   - each seed in bootstrap/SEED, newest first, is rebuilt from its source commit and must be the
#     seed's module, at each target it has a part for. How depends on SEED's `previous`:
#       - a later seed (`previous seed N-1`) by the previous seed: the commit's own
#         bootstrap/build.sh (which holds the previous seed) gives IR_c, which must be the seed;
#         and the commit's bootstrap/SEED must be this SEED's entries before it (SEED only grows);
#       - the first seed (`previous rust-klc`) by the Rust klc of its own commit, which the git tag
#         `seed-1` names (h2 removed the Rust klc from the tree; the tag keeps its commit
#         reachable): `cargo build --release` in a temporary worktree of the tag (or --rust-klc KLC,
#         a klc already built in a checkout of the tag: `git worktree add DIR seed-1`, then
#         `cargo build --release` in DIR and `--rust-klc DIR/target/release/klc`; a Kl klc is
#         refused: one with klc-tools or BUILD-INFO beside it, or without rustc's library in it),
#         whose --emit-ll at the seed's targets must be the seed (the diverse check);
#   - each seed in SEED has a part for every target its source commit's klc makes its seed for;
#   - in each seed's check, the seed's runtime (its klrt.c.xz) must be runtime/klrt.c at its source
#     commit, and its tag `seed-N`, where this clone has it, the commit bootstrap/SEED gives
#     (without the tag the commit is used, and a note says so: `git fetch --tags`).
# bootstrap/ holds the newest seed only (klc-seed.bc.xz, klrt.c.xz; reseed.sh replaces them): an
# older seed's archive is read from git as the next seed's source commit holds it (`git show
# COMMIT:bootstrap/klc-seed.bc.xz`), so --verify-seed needs the history: it refuses a shallow
# clone, and a missing commit or archive, before any chain work (`git fetch --unshallow --tags`).
# "Is the seed" is decided through one LLVM per target (SELF_HOSTING_PLAN §76.7, the SH6h
# review's M1): its llvm-dis of the committed bitcode and its llvm-as then llvm-dis of the rebuilt
# IR must be the same text but for the `; ModuleID` line. Bitcode bytes carry the exact llvm-as
# build (its identification block, its writer), which a toolchain update changes; any LLVM that
# reads the seed's bitcode verifies it. Whether the bitcode is also the seed's byte for byte is
# printed, for information only (it is when the llvm-as is SEED's `llvm-as-T`).
# The self check and the first seed's check run in a temporary worktree of the commit (under
# ~/.cache), or in this tree when its klk/, lib/, runtime/, src/ and Cargo files are the commit's;
# a later seed's check always runs in a worktree (it needs that commit's bootstrap/).
# Ctrl-C (SIGINT), SIGTERM or SIGHUP stops the run: the steps it started are killed (each long one
# runs in a process group of its own) and its worktrees removed. A run killed outright (SIGKILL,
# an OOM kill) leaves its worktrees registered: the next run removes those whose run is gone
# (~/.cache/kl-verify-seed.*/pid), and `git worktree list` shows any left, which `git worktree
# remove --force` removes.
#
# Needs: xz (or python3's lzma), python3 (libpin.py's check, the sources' digest), /usr/bin/time, a
# host clang (KLC_CLANG, else clang) that reads the seed's bitcode for HOST (its LLVM no older than
# SEED's `llvm-HOST`; on a Mac the clang of Apple's command-line tools, tested with version 21); for --verify-seed git, cargo (seed 1's Rust klc, built at the tag seed-1;
# not with --rust-klc) and, per target, an LLVM's llvm-as and llvm-dis (the
# same directory) that read that target's seed: x86_64-linux's and arm64-macos's beside the host clang, or
# KLC_LLVM_AS_X86 (an llvm-as; llvm-dis beside it); klausscpu-linux's in
# $KLAUSSCPU_LLVM_BIN (default ../klausscpu-llvm/build/bin), or KLC_LLVM_AS_KLAUSSCPU. The board
# takes klc and klc-tools cross-built by this klc (tools/build-board-klc.sh).
# Space: klc and clang write their temporary files (a program's IR, ~85 MB for klc, and its
# objects) in $TMPDIR; the build sets TMPDIR to DIR/.work/tmp when it is unset, and --verify-seed
# to its own directory, so a small /tmp isn't used unless TMPDIR names it. The build needs about
# 1 GB in DIR (DIR/.work, removed at the end); --verify-seed about 3 GB under ~/.cache
# (XDG_CACHE_HOME): its worktrees, two chains' work directories and cargo's target/.
set -u
cd "$(dirname "$0")/.." || exit 2
REPO=$PWD
OUT=$REPO/build
KEEP=0
IROUT=
VERIFY=0
RUSTKLC=
JOBS=3
while [ $# -gt 0 ]; do
    case "$1" in
        --out) mkdir -p "$2" && OUT=$(realpath "$2") || exit 2; shift ;;
        --keep) KEEP=1 ;;
        --ir-out) mkdir -p "$2" && IROUT=$(realpath "$2") || exit 2; shift ;;
        --jobs) JOBS=$2; shift; case "$JOBS" in ''|*[!0-9]*|0) echo "bootstrap: --jobs takes a number above 0" >&2; exit 2 ;; esac ;;
        --verify-seed) VERIFY=1 ;;
        --rust-klc) RUSTKLC=$(realpath "$2"); shift ;;
        *) echo "usage: bootstrap/build.sh [--out DIR] [--keep] [--ir-out DIR] [--jobs N] | --verify-seed [--rust-klc KLC]" >&2; exit 2 ;;
    esac
    shift
done
# (Before `die`: its functions and HOST are used by all that follows.)
. bootstrap/host.sh || exit 2
TARGETS=$(ir_targets .)
CLANG=${KLC_CLANG:-clang}

die() { echo "bootstrap: $*" >&2; exit 1; }

[ -n "$HOST" ] || die "builds on x86_64 Linux and on a Mac (arm64) only, and this is $(uname -sm); the board takes klc cross-built by the PC's (tools/build-board-klc.sh)"
command -v python3 >/dev/null || die "needs python3"
command -v xz >/dev/null || python3 -c 'import lzma' 2>/dev/null || die "needs xz, or a python3 with lzma"
command -v "$CLANG" >/dev/null || die "needs clang$(on_mac && echo ": \`xcode-select --install\` installs Apple's")"
[ -x /usr/bin/time ] || die "needs /usr/bin/time (each step's time and peak memory)"

# seed_field N KEY: the value of KEY in SEED's entry N (the rest of the line).
seed_field() {
    awk -v n="$1" -v k="$2" '$1 == "seed" { cur = $2 } cur == n && $1 == k { $1 = ""; sub(/^ /, ""); print; exit }' "$REPO/bootstrap/SEED"
}
# The newest entry's number.
seed_last() {
    awk '$1 == "seed" { n = $2 } END { print n }' "$REPO/bootstrap/SEED"
}
# seed_entries N: a SEED's entries (from stdin) before seed N (every entry when N is 0), without
# the header or blank lines.
seed_entries() {
    awk -v n="$1" '$1 == "seed" { cur = $2 } cur != "" && (n == 0 || cur < n) && NF'
}

# seed_targets N: the targets seed N has a part for, as SEED says (arm64-macos since the first seed
# made from a source that knows it; --verify-seed checks that none is missing).
seed_targets() {
    awk -v n="$1" '$1 == "seed" { cur = $2 } cur == n && sub(/^part-/, "", $1) { print $1 }' "$REPO/bootstrap/SEED"
}

# unpack_part N T DIR OUT: seed N's bitcode at target T from DIR's archive (SEED's `archive`) into
# OUT, checked against SEED's sha256s (the archive's and the part's).
unpack_part() {
    local a p sha
    a=$(seed_field "$1" archive)
    p=$(seed_field "$1" "part-$2")
    set -- "$1" "$2" "$3" "$4" $a $p
    # ($5 archive, $6 its sha256; $7 offset, $8 size, $9 sha256)
    [ -f "$3/$5" ] || { echo "bootstrap: no $3/$5" >&2; return 1; }
    sha=$(sha256 < "$3/$5")
    [ "$sha" = "$6" ] || { echo "bootstrap: $3/$5 isn't seed $1's (sha256 $sha, SEED says $6)" >&2; return 1; }
    # (head closes the pipe at its size; what the unpacker says of that isn't an error of the seed's.)
    unxz_cat "$3/$5" 2> /dev/null | tail -c "+$(( $7 + 1 ))" 2> /dev/null | head -c "$8" > "$4"
    sha=$(sha256 < "$4")
    [ "$sha" = "$9" ] || { echo "bootstrap: seed $1's $2 part isn't SEED's (sha256 $sha, SEED says $9)" >&2; return 1; }
}

# run LABEL CMD...: CMD with its time and peak RSS, stdout and stderr in W/LABEL.out and .err.
run() {
    local label=$1
    shift
    timed "$W/$label.time" 3600 "$@" > "$W/$label.out" 2> "$W/$label.err"
    local rc=$?
    local t m
    read -r t m < <(tail -n 1 "$W/$label.time")
    printf '  %-26s exit %d, %7.2f s, %5d MB\n' "$label" "$rc" "$t" $((m / 1024))
    if [ $rc != 0 ]; then
        tail -n 5 "$W/$label.err" | cut -c1-300 | sed 's/^/    /'
    fi
    return $rc
}

# bg CMD...: CMD in the background, once fewer than JOBS of bg's are running (it waits for the
# oldest first). wait_all: wait for every bg; 1 if any failed. (By PID: `jobs -p` forgets a job
# whose end bash has reported, so a loop over it can miss one that failed: the SH6h review's n1.)
PIDS=()
BAD=0
bg() {
    if [ ${#PIDS[@]} -ge "$JOBS" ]; then
        wait "${PIDS[0]}" || BAD=1
        # (bash 3.2, a Mac's: an empty array's "${PIDS[@]}" is an unbound variable.)
        unset 'PIDS[0]'
        PIDS=(${PIDS[@]+"${PIDS[@]}"})
    fi
    "$@" &
    PIDS+=($!)
}
wait_all() {
    local p bad
    for p in ${PIDS[@]+"${PIDS[@]}"}; do
        wait "$p" || BAD=1
    done
    PIDS=()
    bad=$BAD
    BAD=0
    return $bad
}

# The chain: W must be set. Leaves W/c2, W/klc-tools, W/c-T.ll (IR_c). 0 iff the fixed point holds.
chain() {
    local n f t sha want
    n=$(seed_last)
    [ -n "$n" ] || die "bootstrap/SEED has no seed"
    echo "bootstrap: seed $n (source $(seed_field "$n" commit | cut -c1-12)), in $W"
    # The seed's bitcode (HOST's part of the archive) and runtime, checked against SEED.
    if ! seed_targets "$n" | grep -qx "$HOST"; then
        die "seed $n has no $HOST part (bootstrap/SEED): it was made before klc had that target, or its part-$HOST line is missing, so this checkout can't be built from it on this machine. Take a checkout with a newer seed, or make one on the PC: bootstrap/reseed.sh"
    fi
    unpack_part "$n" "$HOST" "$REPO/bootstrap" "$W/seed.bc" || exit 1
    f=$(seed_field "$n" klrt)
    set -- $f
    unxz_cat "$REPO/bootstrap/$1" > "$W/seed-klrt.c" || die "can't unpack bootstrap/$1"
    sha=$(sha256 < "$W/seed-klrt.c")
    [ "$sha" = "$2" ] || die "bootstrap/$1 isn't SEED's (sha256 $sha, SEED says $2)"
    (
        limit_memory 8000000
        echo "c0: the seed's compiler (clang)"
        # (klc's own link of a hosted program that uses lib/process.kl and f64: build.kl `hosted`,
        # MACOS_TARGET.)
        on_mac && AS=(-target arm64-apple-macosx14) || AS=()
        run c0 "$CLANG" ${AS[@]+"${AS[@]}"} -O2 -Wno-unknown-warning-option -Wno-gcc-install-dir-libstdcxx -Wno-override-module \
            "$W/seed.bc" "$W/seed-klrt.c" -o "$W/c0" -DKL_PROCESS -DKL_MMIO_MOCK -lm || {
            echo "    (the seed's bitcode is LLVM $(seed_field "$n" "llvm-$HOST")'s: a clang older than that may not read it, with \"Invalid record\" or \"Unknown attribute\"."
            echo "    This one is $("$CLANG" --version 2> /dev/null | head -n 1).$(on_mac && echo " On a Mac it was tested with Apple clang 21, Xcode 27's: update the command-line tools."))"
            exit 1
        }
        echo "c1: this tree's compiler, by the seed's"
        run c1 "$W/c0" build --target "$HOST" klk/main.kl -o "$W/c1" || exit 1
        echo "c2 and IR_b: by c1"
        bg run c2 "$W/c1" build --target "$HOST" ${BID[@]+"${BID[@]}"} klk/main.kl -o "$W/c2"
        for t in $TARGETS; do
            bg run "b-$t" "$W/c1" build --emit-ll --target "$t" klk/main.kl -o "$W/b-$t.ll"
        done
        wait_all || exit 1
        echo "IR_c and klc-tools: by c2"
        for t in $TARGETS; do
            bg run "c-$t" "$W/c2" build --emit-ll --target "$t" klk/main.kl -o "$W/c-$t.ll"
        done
        bg run klc-tools "$W/c2" build --target "$HOST" ${BID[@]+"${BID[@]}"} klk/tools.kl -o "$W/klc-tools"
        wait_all || exit 1
    ) || return 1
    local bad=0
    echo "the fixed point: IR_b == IR_c"
    for t in $TARGETS; do
        if cmp -s "$W/b-$t.ll" "$W/c-$t.ll"; then
            echo "  $t: identical ($(($(wc -c < "$W/c-$t.ll"))) bytes)"
        else
            echo "  $t: DIFFER ($(cmp "$W/b-$t.ll" "$W/c-$t.ll" 2>&1 | head -n 1))"
            bad=1
        fi
    done
    return $bad
}

# llvm_as T: the llvm-as for target T's seed (SEED's LLVM: the host clang's for x86_64-linux and
# arm64-macos, klausscpu-llvm's for klausscpu-linux); llvm_dis T: the llvm-dis beside it.
llvm_as() {
    if [ "$1" != klausscpu-linux ]; then
        if [ -n "${KLC_LLVM_AS_X86:-}" ]; then echo "$KLC_LLVM_AS_X86"; return; fi
        local d
        d=$(dirname "$(readlink -f "$(command -v "$CLANG")")")
        echo "$d/llvm-as"
    else
        if [ -n "${KLC_LLVM_AS_KLAUSSCPU:-}" ]; then echo "$KLC_LLVM_AS_KLAUSSCPU"; return; fi
        echo "${KLAUSSCPU_LLVM_BIN:-$REPO/../klausscpu-llvm/build/bin}/llvm-as"
    fi
}
llvm_dis() {
    echo "$(dirname "$(llvm_as "$1")")/llvm-dis"
}

# llvm_ver TOOL: TOOL's LLVM, from its --version (the version and build lines, without the host
# CPU), and the revision it embeds if any (klausscpu-llvm's builds have one).
llvm_ver() {
    local v r
    v=$("$1" --version 2>/dev/null | sed -n 's/^ *//; /LLVM version/p; /[Bb]uild/p' | tr '\n' ';' | sed 's/;$//; s/;/; /g; s/\.;/;/g; s/\.$//')
    r=$(grep -aoE '[0-9]+\.[0-9]+\.[0-9]+(git)? [0-9a-f]{40}' "$1" 2>/dev/null | head -n 1)
    [ -n "$r" ] && v="$v; revision ${r##* }"
    echo "$v"
}

if [ $VERIFY = 0 ]; then
    mkdir -p "$OUT" || exit 2
    W=$OUT/.work
    rm -rf "$W"
    mkdir -p "$W" || exit 2
    # (On every exit, an early one in `chain` too: the SH6h review's n4.)
    trap '[ $KEEP = 1 ] || rm -rf "$W"' EXIT
    # (klc's and clang's temporary files: in TMPDIR if it is set, else in the work directory, not a
    # /tmp that may be small: the RS review's n8.)
    if [ -z "${TMPDIR:-}" ]; then
        mkdir -p "$W/tmp" && export TMPDIR=$W/tmp || exit 2
    fi
    if ! python3 klk/tools/libpin.py --check > /dev/null; then
        die "klk/libtext.kl isn't the library's: run klk/tools/libpin.py (lib/ or runtime/klrt.c changed)"
    fi
    # The sources' digest (bootstrap/sources_digest.py, as klk/tools/build-tools.sh records it;
    # sh6.py, tests/suite.rs and the editor check it against the tree), before and after.
    digest() { python3 bootstrap/sources_digest.py .; }
    before=$(digest)
    [ -n "$before" ] || die "bootstrap/sources_digest.py fails"
    # (A tree before D2, such as a seed's commit that --verify-seed rebuilds with this script, has
    # no klk/buildid.kl, and its c1 no `--build-id`.)
    BID=()
    [ -f klk/buildid.kl ] && BID=(--build-id "$before")
    if chain; then
        [ "$(digest)" = "$before" ] || die "the sources changed while building; build again"
        rm -f "$OUT/klc.new" "$OUT/klc-tools.new"
        cp "$W/c2" "$OUT/klc.new" && cp "$W/klc-tools" "$OUT/klc-tools.new" \
            && mv "$OUT/klc.new" "$OUT/klc" && mv "$OUT/klc-tools.new" "$OUT/klc-tools" || die "can't install into $OUT"
        if [ -n "$IROUT" ]; then
            for t in $TARGETS; do cp "$W/c-$t.ll" "$IROUT/klc-$t.ll"; done
        fi
        {
            echo "commit $(git rev-parse HEAD 2>/dev/null || echo unknown)"
            if [ -z "$(git status --porcelain -- klk lib runtime 2>/dev/null)" ]; then echo "tree clean"; else echo "tree dirty"; fi
            echo "seed $(seed_last) $(seed_field "$(seed_last)" commit)"
            echo "klc $(sha256 < "$OUT/klc" | cut -c1-16)"
            echo "klc-tools $(sha256 < "$OUT/klc-tools" | cut -c1-16)"
            for t in $TARGETS; do echo "ir $t $(sha256 < "$W/c-$t.ll" | cut -c1-16)"; done
            echo "target $HOST"
            echo "sources $before"
        } > "$OUT/BUILD-INFO"
        echo "bootstrap: built $OUT/klc and $OUT/klc-tools; the fixed point holds"
        exit 0
    fi
    echo "bootstrap: FAILS"
    exit 1
fi

# ---- --verify-seed -----------------------------------------------------------------------------

[ "$HOST" = x86_64-linux ] || die "--verify-seed runs on x86_64 Linux: it needs each target's llvm-as and llvm-dis, and seed 1's Rust klc, which knows no Mac. It checks a seed's arm64-macos part there too"
command -v git >/dev/null || die "--verify-seed needs git"
command -v setsid >/dev/null || die "--verify-seed needs setsid (util-linux)"
CACHE=${XDG_CACHE_HOME:-$HOME/.cache}

# prune_stale: a killed run's worktrees (SIGKILL, an OOM kill: its EXIT trap never ran): those of
# this repository in a kl-verify-seed.* directory whose run (the directory's `pid`) is gone and in
# which no process works. One without a `pid` (an older build.sh's run) is only named. (The RS
# review's n7.)
prune_stale() {
    local w run real pid p busy
    git -C "$REPO" worktree prune
    while read -r w; do
        case "$w" in */kl-verify-seed.*/wt.*) ;; *) continue ;; esac
        [ -d "$w" ] || continue
        run=${w%/wt.*}
        pid=$(cat "$run/pid" 2>/dev/null)
        if [ -z "$pid" ]; then
            echo "bootstrap: a worktree of another run (an older build.sh's?): $w (if no run uses it: git worktree remove --force $w)" >&2
            continue
        fi
        if kill -0 "$pid" 2>/dev/null && tr '\0' ' ' < "/proc/$pid/cmdline" 2>/dev/null | grep -q 'build\.sh'; then
            continue
        fi
        real=$(realpath "$run")
        busy=
        for p in /proc/[0-9]*; do
            case "$(readlink "$p/cwd" 2>/dev/null)" in "$real"|"$real"/*) busy=${p#/proc/}; break ;; esac
        done
        if [ -n "$busy" ]; then
            echo "bootstrap: a killed run's worktree $w is in use (process $busy): left" >&2
            continue
        fi
        echo "bootstrap: removing a killed run's worktree $w"
        git -C "$REPO" worktree remove --force "$w" > /dev/null 2>&1
        rm -rf "$run"
    done < <(git -C "$REPO" worktree list --porcelain | sed -n 's/^worktree //p')
    git -C "$REPO" worktree prune
}
prune_stale

V=$(mktemp -d "$CACHE/kl-verify-seed.XXXXXX") || exit 2
echo $$ > "$V/pid"
# CHILD: the long step running now (spawn's process group), which cleanup_v stops first.
CHILD=
cleanup_v() {
    local w
    if [ -n "$CHILD" ]; then
        kill -TERM -- -"$CHILD" 2>/dev/null
        wait "$CHILD" 2>/dev/null
    fi
    for w in "$V"/wt.*; do
        [ -d "$w" ] && git -C "$REPO" worktree remove --force "$w" > /dev/null 2>&1
    done
    rm -rf "$V"
    git -C "$REPO" worktree prune
}
trap cleanup_v EXIT
# A signal ends the run, through the EXIT trap. (Without these, a chain stopped by Ctrl-C read as a
# failed one and the run went on to the next check: the RS review's m1.)
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
# spawn CMD...: CMD in a process group (and session) of its own, waited for: on a signal the wait
# ends at once, and cleanup_v kills that group, every process of the step and no other. (A
# terminal's Ctrl-C reaches this script only: the step is outside its process group.)
spawn() {
    local rc
    setsid "$@" &
    CHILD=$!
    wait "$CHILD"
    rc=$?
    CHILD=
    return $rc
}
# (klc's and clang's temporary files, in the chains and the Rust klc's runs: in TMPDIR if it is
# set, else here, not in a /tmp that may be small: the RS review's n8.)
if [ -z "${TMPDIR:-}" ]; then
    mkdir -p "$V/tmp" && export TMPDIR=$V/tmp || exit 2
fi

# worktree COMMIT: a new worktree at COMMIT (its path; git's error on stderr if it fails). (Called
# in $(...), a subshell: the directory's name, not a variable, is what tells cleanup_v about it.)
worktree() {
    local w
    w=$(mktemp -d "$V/wt.XXXXXX") || return 1
    if ! git -C "$REPO" worktree add --detach "$w" "$1" > /dev/null 2> "$w.err"; then
        sed 's/^/  git: /' "$w.err" >&2
        return 1
    fi
    echo "$w"
}

# tree_of COMMIT: the commit's sources for a check: this tree if its klk/, lib/, runtime/, src/
# and Cargo files are the commit's, else a new worktree.
tree_of() {
    if git -C "$REPO" diff --quiet "$1" -- klk lib runtime src Cargo.toml Cargo.lock 2>/dev/null \
        && [ -z "$(git -C "$REPO" status --porcelain -- klk lib runtime src Cargo.toml Cargo.lock)" ]; then
        echo "$REPO"
        return
    fi
    worktree "$1"
}

# seed_file N NAME D: the path of seed N's bootstrap file NAME (its archive or klrt.c.xz): this
# tree's for the newest entry, else D/old/NAME, read from git as the next seed's source commit
# holds it.
seed_file() {
    local c
    if [ "$1" = "$(seed_last)" ]; then
        echo "$REPO/bootstrap/$2"
        return
    fi
    c=$(seed_field $(( $1 + 1 )) commit)
    mkdir -p "$3/old"
    git -C "$REPO" show "$c:bootstrap/$2" > "$3/old/$2" || return 1
    echo "$3/old/$2"
}

# seed_bc N T D: entry N's bitcode at target T into D/seed-T.bc (seed_file's archive).
seed_bc() {
    local a f
    a=$(seed_field "$1" archive)
    f=$(seed_file "$1" "${a%% *}" "$3") || return 1
    unpack_part "$1" "$2" "$(dirname "$f")" "$3/seed-$2.bc"
}

# seed_klrt N COMMIT D: is seed N's runtime (seed_file's klrt.c.xz, SEED's `klrt`) SEED's and
# runtime/klrt.c at its source commit COMMIT? (klrt.c is linked into c0, so a runtime that isn't
# the commit's is a way into every compiler the seed builds that the IR comparisons don't see:
# the RS review's m3.)
seed_klrt() {
    local k f sha
    k=$(seed_field "$1" klrt)
    set -- "$1" "$2" "$3" $k
    # ($4 the file, $5 klrt.c's sha256, $6 its size)
    f=$(seed_file "$1" "$4" "$3") || { echo "  can't read seed $1's $4"; return 1; }
    unxz_cat "$f" > "$3/klrt.c" || { echo "  can't unpack seed $1's $4"; return 1; }
    sha=$(sha256 < "$3/klrt.c")
    if [ "$sha" != "$5" ]; then
        echo "  seed $1's $4 isn't SEED's (sha256 $sha, SEED says $5)"
        return 1
    fi
    if git -C "$REPO" show "$2:runtime/klrt.c" | cmp -s - "$3/klrt.c"; then
        echo "  its runtime ($4) is runtime/klrt.c at ${2:0:12}"
    else
        echo "  its runtime ($4) ISN'T runtime/klrt.c at ${2:0:12}"
        return 1
    fi
}

# fail: the check running fails (CF, which each check sets to 0 at its start), and so the run
# (FAIL). verdict WHAT: the check's line in the summary. (A flag per check: the RS review's M1.)
FAIL=0
CF=0
SUMMARY=()
fail() {
    CF=1
    FAIL=1
}
verdict() {
    if [ "$CF" = 0 ]; then SUMMARY+=("  holds  $1"); else SUMMARY+=("  FAILS  $1"); fi
}

# same_as_seed D WHAT N: is D/ir/klc-T.ll seed N's D/seed-T.bc, at each target seed N has? Through one LLVM
# (the target's llvm_as and llvm_dis): llvm-dis of the seed's bitcode against llvm-as then llvm-dis
# of the IR, the same text but for the first line (`; ModuleID = '<the file>'`). The bitcode's
# bytes are compared too, for information only: they are the seed's only with the llvm-as build
# that made it (SEED's `llvm-as-T`), which this may not be (the SH6h review's M1).
same_as_seed() {
    local t as dis have want note
    for t in $(seed_targets "$3"); do
        as=$(llvm_as "$t")
        dis=$(llvm_dis "$t")
        if ! "$dis" "$1/seed-$t.bc" -o "$1/seed-$t.dis"; then
            echo "  $t: $dis can't read seed $3's bitcode (an LLVM older than the seed's?)"
            fail
            continue
        fi
        if ! "$as" "$1/ir/klc-$t.ll" -o "$1/got-$t.bc" || ! "$dis" "$1/got-$t.bc" -o "$1/got-$t.dis"; then
            echo "  $t: llvm-as or llvm-dis fails on $2's IR"
            fail
            continue
        fi
        have=$(llvm_ver "$as")
        want=$(seed_field "$3" "llvm-as-$t")
        if [ "$have" != "$want" ]; then
            note="its bitcode's bytes not compared: this llvm-as isn't the seed's"
        elif cmp -s "$1/got-$t.bc" "$1/seed-$t.bc"; then
            note="and its bitcode is the seed's byte for byte"
        else
            note="its bitcode's bytes differ from the seed's with the seed's llvm-as, for information"
        fi
        if cmp -s <(sed '1{/^; ModuleID = /d}' "$1/seed-$t.dis") <(sed '1{/^; ModuleID = /d}' "$1/got-$t.dis"); then
            echo "  $t: $2's IR is the seed ($note)"
        else
            echo "  $t: $2's IR ISN'T the seed: llvm-dis shows another module ($(cmp <(sed '1{/^; ModuleID = /d}' "$1/seed-$t.dis") <(sed '1{/^; ModuleID = /d}' "$1/got-$t.dis") 2>&1 | head -n 1 | sed 's|/dev/fd/[0-9]*|-|g'))"
            fail
        fi
        rm -f "$1/seed-$t.dis" "$1/got-$t.dis" "$1/got-$t.bc"
    done
}

# chain_at TREE D: TREE's bootstrap/build.sh (spawned), its IR_c into D/ir.
chain_at() {
    mkdir -p "$2/ir"
    spawn sh -c 'cd "$1" && exec bash bootstrap/build.sh --out "$2/out" --ir-out "$2/ir"' sh "$1" "$2" > "$2/chain.log" 2>&1
    local rc=$?
    sed 's/^/  | /' "$2/chain.log"
    return $rc
}

newest=$(seed_last)
[ -n "$newest" ] || die "bootstrap/SEED has no seed"

# The tools, before any of the chain's minutes (the SH6h review's n9). (The newest seed has every
# target an older one has.)
echo "the LLVMs that decide (llvm-dis of the seed against llvm-as and llvm-dis of the IR):"
for t in $(seed_targets "$newest"); do
    for x in "$(llvm_as "$t")" "$(llvm_dis "$t")"; do
        [ -x "$x" ] || die "--verify-seed needs $x (for $t: see Needs in bootstrap/build.sh)"
    done
    echo "  $t: $(llvm_as "$t"): $(llvm_ver "$(llvm_as "$t")")"
    echo "  $(printf '%*s' ${#t} '')  seed $newest's llvm-as: $(seed_field "$newest" "llvm-as-$t")"
done
# not_rust K: why K isn't a Rust klc (nothing when it is one). A Kl klc built from the tag's klk
# would give seed 1's IR too, and the diverse check would hold with no diverse compiler in it (the
# h2 review's m1); both answer --version alike. So: no bootstrap/build.sh output beside it (klc-tools,
# BUILD-INFO), and rustc's standard library in it (the panic locations' `/rustc/HASH/library/`
# paths, which stripping keeps; a Kl klc has none).
not_rust() {
    local d
    d=$(dirname "$1")
    if [ -e "$d/klc-tools" ] || [ -e "$d/BUILD-INFO" ]; then
        echo "$d has klc-tools or BUILD-INFO: $1 is bootstrap/build.sh's Kl klc"
    elif ! LC_ALL=C grep -aq -e '/rustc/[0-9a-f]\{40\}/library/' -e 'rust_begin_unwind' "$1"; then
        echo "$1 has no Rust standard library in it: not a klc built by cargo"
    fi
}
if [ -n "$RUSTKLC" ]; then
    [ -x "$RUSTKLC" ] || die "--rust-klc: no klc at $RUSTKLC"
    why=$(not_rust "$RUSTKLC")
    [ -z "$why" ] || die "--rust-klc: $why. Give the Rust klc built at the tag seed-1 (see SELF_HOSTING_PLAN §85.1), or leave out --rust-klc to build it"
else
    command -v cargo > /dev/null || die "--verify-seed needs cargo to build seed 1's Rust klc at the tag seed-1, or --rust-klc KLC"
fi

# The history the checks read, before any chain work (the RS review's m2): each seed's source
# commit, and an older seed's archive and klrt.c.xz at the next seed's source commit. (A missing
# tag isn't an error: the check uses SEED's commit and says so.)
if [ "$(git -C "$REPO" rev-parse --is-shallow-repository 2>/dev/null)" = true ]; then
    die "--verify-seed needs the history (an older seed's archive and seed 1's Rust sources are in git only), and this clone is shallow: git fetch --unshallow --tags, then run it again"
fi
# need OBJECT WHAT: OBJECT is in this clone, or the run stops with git's error.
need() {
    local e
    e=$(git -C "$REPO" cat-file -e "$1" 2>&1) \
        || die "--verify-seed needs $2, which this clone hasn't (git: ${e:-no such object}): git fetch --unshallow --tags, or a full clone"
}
n=$newest
while [ "$n" -ge 1 ]; do
    c=$(seed_field "$n" commit)
    [ -n "$c" ] || die "bootstrap/SEED's seed $n has no commit"
    need "$c^{commit}" "seed $n's source commit $c"
    # (A part SEED doesn't name is compared with nothing below: MAC3's review, m2.)
    mkdir -p "$V/at-$n/klk"
    git -C "$REPO" show "$c:klk/targets.kl" > "$V/at-$n/klk/targets.kl" 2> /dev/null
    want=$(ir_targets "$V/at-$n" | tr ' ' '\n' | sort)
    have=$(seed_targets "$n" | sort)
    [ "$have" = "$want" ] || die "--verify-seed: bootstrap/SEED's seed $n has parts for$(printf ' %s' $have), and its source commit ${c:0:12} makes them for$(printf ' %s' $want)"
    if [ "$n" != "$newest" ]; then
        nc=$(seed_field $((n + 1)) commit)
        for f in "$(seed_field "$n" archive)" "$(seed_field "$n" klrt)"; do
            need "$nc:bootstrap/${f%% *}" "seed $n's ${f%% *}, at seed $((n + 1))'s source commit $nc"
        done
    fi
    n=$((n - 1))
done
echo "the history: each seed's source commit, and each older seed's files at the next one's"

# tag_of N COMMIT: is the tag seed-N, if this clone has it, SEED's commit for seed N?
tag_of() {
    local c
    c=$(git -C "$REPO" rev-parse -q --verify "refs/tags/seed-$1^{commit}" 2>/dev/null)
    if [ -z "$c" ]; then
        echo "  (no tag seed-$1 in this clone: the commit is used; \`git fetch --tags\` gets it)"
    elif [ "$c" = "$2" ]; then
        echo "  the tag seed-$1 is this commit"
    else
        echo "  the tag seed-$1 is $c, not SEED's commit $2"
        fail
    fi
}

# seed_files N COMMIT D: seed N's bitcode at its targets into D (seed_bc) and its runtime checked
# (seed_klrt); 1 if any of them isn't SEED's or its commit's. (Then the check fails and its
# chain or Rust klc isn't run: nothing it gives could make the check hold, and a comparison with a
# file that isn't there said only "llvm-dis can't read": the RS review's n1.)
seed_files() {
    local t ok=0
    for t in $(seed_targets "$1"); do seed_bc "$1" "$t" "$3" || { ok=1; break; }; done
    seed_klrt "$1" "$2" "$3" || ok=1
    if [ $ok != 0 ]; then
        echo "  seed $1's files aren't SEED's or its commit's (above): not rebuilt"
        fail
    fi
    return $ok
}

# 1. The newest seed rebuilds itself: this tree's bootstrap/ (the seed) at the seed's source
#    commit gives the seed again, at each target it has (c2's IR).
commit=$(seed_field "$newest" commit)
echo "seed $newest (source $commit): it rebuilds itself"
CF=0
D=$V/self
mkdir -p "$D"
if seed_files "$newest" "$commit" "$D"; then
    T=$(tree_of "$commit") || die "can't check out $commit"
    if [ "$T" != "$REPO" ]; then
        rm -rf "$T/bootstrap"
        cp -r "$REPO/bootstrap" "$T/bootstrap"
    fi
    if chain_at "$T" "$D"; then
        same_as_seed "$D" "the seed's chain" "$newest"
    else
        echo "  the chain FAILS"
        fail
    fi
fi
verdict "seed $newest rebuilds itself (its chain at ${commit:0:12})"
rm -rf "$D"

# 2. The audit chain: each seed from its previous one, back to the Rust klc.
n=$newest
while [ "$n" -ge 1 ]; do
    commit=$(seed_field "$n" commit)
    prev=$(seed_field "$n" previous)
    echo "seed $n (source $commit) from its previous: $prev"
    CF=0
    D=$V/seed-$n
    mkdir -p "$D/ir"
    # (SEED's `previous`: the first seed's is the Rust klc, a later one's the seed before it. The
    # check goes by N; a `previous` that says otherwise fails it: the RS review's n2.)
    if [ "$n" = 1 ]; then
        [ "${prev%% *}" = rust-klc ] || { echo "  SEED's previous for seed 1 is \"$prev\", not rust-klc"; fail; }
    else
        [ "$prev" = "seed $((n - 1))" ] || { echo "  SEED's previous for seed $n is \"$prev\", not \"seed $((n - 1))\""; fail; }
    fi
    tag_of "$n" "$commit"
    if [ "$n" = 1 ]; then
        # The first seed: the Rust klc of its own commit (the diverse check).
        if seed_files "$n" "$commit" "$D"; then
            T=$(tree_of "$commit") || die "can't check out $commit"
            K=$RUSTKLC
            if [ -z "$K" ]; then
                echo "  the Rust klc: cargo build --release in $T (the tag seed-1's tree)"
                spawn sh -c 'cd "$1" && exec cargo build --release -q' sh "$T" || die "cargo build --release failed in $T"
                K=$T/target/release/klc
            fi
            why=$(not_rust "$K")
            [ -z "$why" ] || die "the Rust klc: $why"
            for t in $(seed_targets "$n"); do
                spawn sh -c 'cd "$1" && ulimit -v 8000000 && exec "$2" build --emit-ll --target "$3" klk/main.kl -o "$4"' \
                    sh "$T" "$K" "$t" "$D/ir/klc-$t.ll" || { echo "  the Rust klc fails at $t"; fail; }
            done
            same_as_seed "$D" "the Rust klc $K" "$n"
        fi
        verdict "seed $n from the Rust klc of ${commit:0:12} (the diverse check)"
        rm -rf "$D"
        break
    fi
    # (The commit's own bootstrap/ holds the previous seed: its SEED must be this SEED's entries
    # before seed N, so the record only grows and the chain checks the seeds this SEED names.)
    if cmp -s <(seed_entries "$n" < "$REPO/bootstrap/SEED") <(git -C "$REPO" show "$commit:bootstrap/SEED" | seed_entries 0); then
        echo "  its bootstrap/SEED is this SEED's entries before seed $n"
    else
        echo "  its bootstrap/SEED ISN'T this SEED's entries before seed $n"
        fail
    fi
    if seed_files "$n" "$commit" "$D"; then
        T=$(worktree "$commit") || die "can't check out $commit"
        if chain_at "$T" "$D"; then
            same_as_seed "$D" "seed $((n - 1))'s chain" "$n"
        else
            echo "  the chain FAILS"
            fail
        fi
    fi
    verdict "seed $n from seed $((n - 1)) (seed $((n - 1))'s chain at ${commit:0:12})"
    rm -rf "$D"
    n=$((n - 1))
done
echo "the checks:"
printf '%s\n' "${SUMMARY[@]}"
if [ $FAIL = 0 ]; then
    echo "bootstrap --verify-seed: holds (every seed back to the Rust klc)"
else
    echo "bootstrap --verify-seed: FAILS"
fi
exit $FAIL
