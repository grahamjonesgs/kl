#!/bin/bash
# bootstrap/build.sh: the Kl compiler `klc` and its tools `klc-tools`, built from the committed
# seed, with no Rust (SH6h; SH6's design §6.1, SELF_HOSTING_PLAN §76).
#
#   bootstrap/build.sh [--out DIR] [--keep] [--ir-out DIR] [--jobs N]
#   bootstrap/build.sh --verify-seed [--rust-klc KLC]
#
# The build, from the repository root (relative paths: klk/main.kl is the IR's source_filename),
# under `ulimit -v 8000000`:
#   c0  clang seed.bc + the seed's klrt.c        the seed's compiler (bootstrap/SEED's newest:
#                                                bootstrap/klc-seed.bc.xz's x86_64-linux part)
#   c1  c0 build klk/main.kl                     this tree's compiler, built by the seed's
#   c2  c1 build klk/main.kl, and IR_b:          this tree's compiler, built by itself
#       c1 build --emit-ll at x86_64-linux and klausscpu-linux
#   IR_c: c2 build --emit-ll at both targets
#   the fixed point: IR_b == IR_c at both targets, byte for byte (two compilers built from this
#       tree, one by the seed's compiler and one by itself, give the same IR)
#   klc-tools: c2 build klk/tools.kl
# Then klc (c2) and klc-tools are installed into DIR (default <repo>/build), with BUILD-INFO.
# A klc in <repo>/build finds the checkouts beside the repository (klausscpu-runtime,
# klausscpu-llvm/build/bin, klausscc) by its own path; it embeds its library (klk/libtext.kl).
# --ir-out DIR keeps IR_c (klc-T.ll) there; --keep keeps the work directory (DIR/.work).
#
# --verify-seed (the audit chain, SH6's design §6.1): each seed in bootstrap/SEED, newest first,
# is rebuilt from its source commit and must be its bitcode, byte for byte:
#   - by the previous seed: the commit's own bootstrap/build.sh (which holds the previous seed)
#     gives IR_c, and llvm-as of it must be the seed (at both targets);
#   - the first seed's previous is the Rust klc of its own commit (`previous rust-klc`; h2 tags
#     that source `rust-klc-final` before it removes src/*.rs): `cargo build --release` there
#     (or --rust-klc KLC, a klc built from that commit's src/), whose --emit-ll at both targets,
#     through llvm-as, must be the seed (the diverse check). The seed must also rebuild itself:
#     the seed's own chain (this script's build) at that commit gives the seed again.
# The commit is checked out in a temporary worktree (~/.cache), unless this tree's klk/, lib/,
# runtime/, src/ and Cargo files are the commit's, when this tree is used.
#
# Needs: xz, a host clang (KLC_CLANG, else clang) that reads the x86_64 seed's bitcode (its LLVM
# no older than SEED's `llvm x86_64-linux`), and for --verify-seed llvm-as of both LLVMs (SEED's
# `llvm` lines; KLC_LLVM_AS_X86, KLC_LLVM_AS_KLAUSSCPU) and git. Runs on x86_64 Linux; the board
# takes klc and klc-tools cross-built by this klc (tools/build-board-klc.sh).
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
        --jobs) JOBS=$2; shift ;;
        --verify-seed) VERIFY=1 ;;
        --rust-klc) RUSTKLC=$(realpath "$2"); shift ;;
        *) echo "usage: bootstrap/build.sh [--out DIR] [--keep] [--ir-out DIR] [--jobs N] | --verify-seed [--rust-klc KLC]" >&2; exit 2 ;;
    esac
    shift
done
TARGETS="x86_64-linux klausscpu-linux"
CLANG=${KLC_CLANG:-clang}

die() { echo "bootstrap: $*" >&2; exit 1; }

[ "$(uname -m)" = x86_64 ] || die "builds on x86_64 Linux only; the board takes klc cross-built by this one (tools/build-board-klc.sh)"
command -v xz >/dev/null || die "needs xz"

# seed_field N KEY: the value of KEY in SEED's entry N (the rest of the line).
seed_field() {
    awk -v n="$1" -v k="$2" '$1 == "seed" { cur = $2 } cur == n && $1 == k { $1 = ""; sub(/^ /, ""); print; exit }' "$REPO/bootstrap/SEED"
}
# The newest entry's number.
seed_last() {
    awk '$1 == "seed" { n = $2 } END { print n }' "$REPO/bootstrap/SEED"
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
    sha=$(sha256sum < "$3/$5" | cut -d' ' -f1)
    [ "$sha" = "$6" ] || { echo "bootstrap: $3/$5 isn't seed $1's (sha256 $sha, SEED says $6)" >&2; return 1; }
    xz -dc "$3/$5" | tail -c "+$(( $7 + 1 ))" | head -c "$8" > "$4"
    sha=$(sha256sum < "$4" | cut -d' ' -f1)
    [ "$sha" = "$9" ] || { echo "bootstrap: seed $1's $2 part isn't SEED's (sha256 $sha, SEED says $9)" >&2; return 1; }
}

# run LABEL CMD...: CMD with its time and peak RSS, stdout and stderr in W/LABEL.out and .err.
run() {
    local label=$1
    shift
    /usr/bin/time -f '%e %M' -o "$W/$label.time" timeout --foreground 3600 "$@" > "$W/$label.out" 2> "$W/$label.err"
    local rc=$?
    local t m
    read -r t m < <(tail -n 1 "$W/$label.time")
    printf '  %-26s exit %d, %7.2f s, %5d MB\n' "$label" "$rc" "$t" $((m / 1024))
    if [ $rc != 0 ]; then
        tail -n 5 "$W/$label.err" | cut -c1-300 | sed 's/^/    /'
    fi
    return $rc
}

# wait_all: wait for the background jobs; 1 if any failed.
wait_all() {
    local bad=0 p
    for p in $(jobs -p); do
        wait "$p" || bad=1
    done
    return $bad
}

# The chain: W must be set. Leaves W/c2, W/klc-tools, W/c-T.ll (IR_c). 0 iff the fixed point holds.
chain() {
    local n f t sha want
    n=$(seed_last)
    [ -n "$n" ] || die "bootstrap/SEED has no seed"
    echo "bootstrap: seed $n (source $(seed_field "$n" commit | cut -c1-12)), in $W"
    # The seed's bitcode (x86_64-linux's part of the archive) and runtime, checked against SEED.
    unpack_part "$n" x86_64-linux "$REPO/bootstrap" "$W/seed.bc" || exit 1
    f=$(seed_field "$n" klrt)
    set -- $f
    xz -dc "$REPO/bootstrap/$1" > "$W/seed-klrt.c" || die "can't unpack bootstrap/$1"
    sha=$(sha256sum < "$W/seed-klrt.c" | cut -d' ' -f1)
    [ "$sha" = "$2" ] || die "bootstrap/$1 isn't SEED's (sha256 $sha, SEED says $2)"
    (
        ulimit -v 8000000
        ulimit -c 0
        echo "c0: the seed's compiler (clang)"
        # (klc's own link of a hosted x86_64 program that uses lib/process.kl and f64: build.kl
        # `hosted`.)
        run c0 "$CLANG" -O2 -Wno-unknown-warning-option -Wno-gcc-install-dir-libstdcxx -Wno-override-module \
            "$W/seed.bc" "$W/seed-klrt.c" -o "$W/c0" -DKL_PROCESS -DKL_MMIO_MOCK -lm || exit 1
        echo "c1: this tree's compiler, by the seed's"
        run c1 "$W/c0" build --target x86_64-linux klk/main.kl -o "$W/c1" || exit 1
        echo "c2 and IR_b: by c1"
        run c2 "$W/c1" build --target x86_64-linux klk/main.kl -o "$W/c2" &
        for t in $TARGETS; do
            run "b-$t" "$W/c1" build --emit-ll --target "$t" klk/main.kl -o "$W/b-$t.ll" &
        done
        wait_all || exit 1
        echo "IR_c and klc-tools: by c2"
        for t in $TARGETS; do
            run "c-$t" "$W/c2" build --emit-ll --target "$t" klk/main.kl -o "$W/c-$t.ll" &
        done
        run klc-tools "$W/c2" build --target x86_64-linux klk/tools.kl -o "$W/klc-tools" &
        wait_all || exit 1
    ) || return 1
    local bad=0
    echo "the fixed point: IR_b == IR_c"
    for t in $TARGETS; do
        if cmp -s "$W/b-$t.ll" "$W/c-$t.ll"; then
            echo "  $t: identical ($(wc -c < "$W/c-$t.ll") bytes)"
        else
            echo "  $t: DIFFER ($(cmp "$W/b-$t.ll" "$W/c-$t.ll" 2>&1 | head -n 1))"
            bad=1
        fi
    done
    return $bad
}

# llvm_as T: the llvm-as for target T's seed (SEED's LLVM: the host clang's for x86_64-linux,
# klausscpu-llvm's for klausscpu-linux).
llvm_as() {
    if [ "$1" = x86_64-linux ]; then
        if [ -n "${KLC_LLVM_AS_X86:-}" ]; then echo "$KLC_LLVM_AS_X86"; return; fi
        local d
        d=$(dirname "$(readlink -f "$(command -v "$CLANG")")")
        echo "$d/llvm-as"
    else
        if [ -n "${KLC_LLVM_AS_KLAUSSCPU:-}" ]; then echo "$KLC_LLVM_AS_KLAUSSCPU"; return; fi
        echo "${KLAUSSCPU_LLVM_BIN:-$REPO/../klausscpu-llvm/build/bin}/llvm-as"
    fi
}

if [ $VERIFY = 0 ]; then
    mkdir -p "$OUT" || exit 2
    W=$OUT/.work
    rm -rf "$W"
    mkdir -p "$W" || exit 2
    if ! python3 klk/tools/libpin.py --check > /dev/null; then
        die "klk/libtext.kl isn't the library's: run klk/tools/libpin.py (lib/ or runtime/klrt.c changed)"
    fi
    # The sources' digest, as klk/tools/build-tools.sh records it (sh6.py's `sources_digest`,
    # which sh6.py checks before it judges OUT/klc), before and after the build.
    digest() { python3 -c 'import sys; sys.path.insert(0, "klk/tools"); import sh6; print(sh6.sources_digest())'; }
    before=$(digest)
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
            echo "klc $(sha256sum < "$OUT/klc" | cut -c1-16)"
            echo "klc-tools $(sha256sum < "$OUT/klc-tools" | cut -c1-16)"
            for t in $TARGETS; do echo "ir $t $(sha256sum < "$W/c-$t.ll" | cut -c1-16)"; done
            echo "target x86_64-linux"
            echo "sources $before"
        } > "$OUT/BUILD-INFO"
        [ $KEEP = 1 ] || rm -rf "$W"
        echo "bootstrap: built $OUT/klc and $OUT/klc-tools; the fixed point holds"
        exit 0
    fi
    [ $KEEP = 1 ] || rm -rf "$W"
    echo "bootstrap: FAILS"
    exit 1
fi

# ---- --verify-seed -----------------------------------------------------------------------------

command -v git >/dev/null || die "--verify-seed needs git"
V=$(mktemp -d "${XDG_CACHE_HOME:-$HOME/.cache}/kl-verify-seed.XXXXXX") || exit 2
cleanup_v() {
    local w
    for w in "$V"/wt.*; do
        [ -d "$w" ] && git -C "$REPO" worktree remove --force "$w" > /dev/null 2>&1
    done
    rm -rf "$V"
    git -C "$REPO" worktree prune
}
trap cleanup_v EXIT

# worktree COMMIT: a new worktree at COMMIT (its path). (Called in $(...), a subshell: the
# directory's name, not a variable, is what tells cleanup_v about it.)
worktree() {
    local w
    w=$(mktemp -d "$V/wt.XXXXXX") || return 1
    git -C "$REPO" worktree add --detach "$w" "$1" > /dev/null 2>&1 || return 1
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

# seed_bc N T DIR: entry N's bitcode at target T into DIR/seed-T.bc: from this tree's archive for
# the newest entry, else from the archive as the next seed's source commit holds it.
seed_bc() {
    local from=$REPO/bootstrap a
    if [ "$1" != "$(seed_last)" ]; then
        a=$(seed_field "$1" archive)
        from=$3/old
        mkdir -p "$from"
        git -C "$REPO" show "$(seed_field $(( $1 + 1 )) commit):bootstrap/${a%% *}" > "$from/${a%% *}" || return 1
    fi
    unpack_part "$1" "$2" "$from" "$3/seed-$2.bc"
}

# same_as_seed D WHAT: llvm-as of D/ir/klc-T.ll at each target against D/seed-T.bc.
same_as_seed() {
    local t
    for t in $TARGETS; do
        if ! "$(llvm_as "$t")" "$1/ir/klc-$t.ll" -o "$1/got-$t.bc"; then
            echo "  $t: llvm-as fails on $2's IR"
            FAIL=1
        elif cmp -s "$1/got-$t.bc" "$1/seed-$t.bc"; then
            echo "  $t: $2's IR is the seed"
        else
            echo "  $t: $2's IR ISN'T the seed"
            FAIL=1
        fi
    done
}

# chain_at TREE D: TREE's bootstrap/build.sh, its IR_c into D/ir.
chain_at() {
    mkdir -p "$2/ir"
    (cd "$1" && bash bootstrap/build.sh --out "$2/out" --ir-out "$2/ir") > "$2/chain.log" 2>&1
    local rc=$?
    sed 's/^/  | /' "$2/chain.log"
    return $rc
}

FAIL=0
newest=$(seed_last)
[ -n "$newest" ] || die "bootstrap/SEED has no seed"

# 1. The newest seed rebuilds itself: this tree's bootstrap/ (the seed) at the seed's source
#    commit gives the seed again, at both targets (c2's x86_64-linux and klausscpu-linux IR).
commit=$(seed_field "$newest" commit)
echo "seed $newest (source $commit): it rebuilds itself"
D=$V/self
mkdir -p "$D"
for t in $TARGETS; do seed_bc "$newest" "$t" "$D" || FAIL=1; done
T=$(tree_of "$commit") || die "can't check out $commit"
if [ "$T" != "$REPO" ]; then
    rm -rf "$T/bootstrap"
    cp -r "$REPO/bootstrap" "$T/bootstrap"
fi
if chain_at "$T" "$D"; then
    same_as_seed "$D" "the seed's chain"
else
    echo "  the chain FAILS"
    FAIL=1
fi
rm -rf "$D"

# 2. The audit chain: each seed from its previous one, back to the Rust klc.
n=$newest
while [ "$n" -ge 1 ]; do
    commit=$(seed_field "$n" commit)
    prev=$(seed_field "$n" previous)
    echo "seed $n (source $commit) from its previous: $prev"
    D=$V/seed-$n
    mkdir -p "$D/ir"
    for t in $TARGETS; do seed_bc "$n" "$t" "$D" || FAIL=1; done
    if [ "${prev%% *}" = rust-klc ]; then
        # The first seed: the Rust klc of its own commit (the diverse check).
        T=$(tree_of "$commit") || die "can't check out $commit"
        K=$RUSTKLC
        if [ -z "$K" ]; then
            echo "  cargo build --release in $T"
            (cd "$T" && cargo build --release -q) || die "cargo build --release failed in $T"
            K=$T/target/release/klc
        fi
        for t in $TARGETS; do
            (cd "$T" && ulimit -v 8000000 && "$K" build --emit-ll --target "$t" klk/main.kl -o "$D/ir/klc-$t.ll") || { echo "  the Rust klc fails at $t"; FAIL=1; }
        done
        same_as_seed "$D" "the Rust klc $K"
        rm -rf "$D"
        break
    fi
    # (The commit's own bootstrap/ holds the previous seed.)
    T=$(worktree "$commit") || die "can't check out $commit"
    if chain_at "$T" "$D"; then
        same_as_seed "$D" "seed $((n - 1))'s chain"
    else
        echo "  the chain FAILS"
        FAIL=1
    fi
    rm -rf "$D"
    n=$((n - 1))
done
if [ $FAIL = 0 ]; then
    echo "bootstrap --verify-seed: holds (every seed back to the Rust klc)"
else
    echo "bootstrap --verify-seed: FAILS"
fi
exit $FAIL
