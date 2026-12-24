#!/bin/bash
# bootstrap/reseed.sh: a new seed from this tree's compiler source (SH6h; SH6's design §6.1).
#
#   bootstrap/reseed.sh --with KLC
#
# KLC (build/klc, which bootstrap/build.sh built from this tree; seed 1 was made with the Rust klc
# of its own commit, git tag seed-1, before h2 removed it) writes klk/main.kl's IR at x86_64-linux,
# klausscpu-linux and arm64-macos (`build --emit-ll`, from the repository root). Each is turned into
# bitcode by its LLVM's llvm-as (the host clang's for x86_64-linux and arm64-macos, which the
# build's clang must read, on a Mac Apple's; klausscpu-llvm's for klausscpu-linux, the board's
# clang); the three, x86_64-linux's first, are compressed (xz -9e) together into bootstrap/klc-seed.bc.xz, runtime/klrt.c into
# bootstrap/klrt.c.xz, and an entry is added to bootstrap/SEED: the source commit (HEAD, whose
# klk/, lib/ and runtime/ must be committed), the previous seed (`seed N-1`), the
# LLVMs (each llvm-as's version, its `llvm-as-T` line: build.sh's llvm_ver; the host's package;
# the klausscpu-llvm checkout's commit), the archive's sha256,
# and each part's offset, size and sha256. Commit the result (the seed's source commit is then
# its parent: `--verify-seed` checks it out there), and tag that source commit `seed-N` when it is
# merged, then push the tag, `git push origin seed-N` (a plain `git push` sends no tags), so every
# clone has it (SELF_HOSTING_PLAN §76.7, §85.1: the audit needs it reachable for good).
# The previous seed's files leave the tree (bootstrap/ holds the newest seed only); they stay in
# git at the source commit, whose bootstrap/ still holds them, and `--verify-seed` reads them there
# (seed 2, RS: SELF_HOSTING_PLAN §117). So the source commit must be committed before this runs.
#
# When: the compiler's source wants a language feature the seed's compiler lacks (merge 1 adds
# the feature, merge 2 re-seeds and may use it); or an LLVM stops reading the seed's bitcode
# (re-seed with the old LLVM first). An LLVM upgrade alone needs none.
set -u
cd "$(dirname "$0")/.." || exit 2
REPO=$PWD
. bootstrap/host.sh || exit 2
KLC=
while [ $# -gt 0 ]; do
    case "$1" in
        --with) KLC=$(realpath "$2"); shift ;;
        *) echo "usage: bootstrap/reseed.sh --with KLC" >&2; exit 2 ;;
    esac
    shift
done
die() { echo "reseed: $*" >&2; exit 1; }
[ "$HOST" = x86_64-linux ] || die "runs on x86_64 Linux: it needs an LLVM's llvm-as for each target (a Mac's part is made there too: the IR doesn't depend on where klc runs)"
[ -n "$KLC" ] || die "--with KLC is needed"
[ -z "$(git status --porcelain -- klk lib runtime)" ] || die "klk/, lib/ or runtime/ have changes: commit them first (the seed names its source commit)"
# (The source commit's bootstrap/ is the previous seed's chain, which --verify-seed runs there, and
# its SEED must be this one's entries: bootstrap/ committed too.)
# (After a reseed stopped halfway, its archive written and SEED not, restore bootstrap/ instead: the
# RS review's n6.)
[ -z "$(git status --porcelain -- bootstrap)" ] || die "bootstrap/ has changes: commit them first (--verify-seed runs the source commit's bootstrap/); if they are an interrupted reseed's, restore bootstrap/ instead (git checkout -- bootstrap, and git clean -n bootstrap shows the new files to remove)"
python3 klk/tools/libpin.py --check > /dev/null || die "klk/libtext.kl isn't current (klk/tools/libpin.py)"
CLANG=${KLC_CLANG:-clang}
AS_X86=${KLC_LLVM_AS_X86:-$(dirname "$(readlink -f "$(command -v "$CLANG")")")/llvm-as}
AS_K=${KLC_LLVM_AS_KLAUSSCPU:-${KLAUSSCPU_LLVM_BIN:-$REPO/../klausscpu-llvm/build/bin}/llvm-as}
for a in "$AS_X86" "$AS_K"; do [ -x "$a" ] || die "no llvm-as at $a"; done
W=$(mktemp -d "${XDG_CACHE_HOME:-$HOME/.cache}/kl-reseed.XXXXXX") || exit 2
trap 'rm -rf "$W"' EXIT
SEED=bootstrap/SEED
# (The chain starts at seed 1, made with the Rust klc of its commit, git tag seed-1: there is no
# Rust klc after h2 to make another first seed.)
[ -f "$SEED" ] || die "no $SEED: the chain of seeds starts at seed 1 (git tag seed-1), in git"
last=$(awk '$1 == "seed" { n = $2 } END { print n + 0 }' "$SEED")
n=$((last + 1))
prev="seed $last"
[ "$last" -ge 1 ] || die "$SEED has no seed: the chain starts at seed 1 (git tag seed-1)"
# (Each target's bitcode in one xz stream, x86_64-linux's first: they are nearly the same
# program, so a further one costs little; apart, each would be ~11.7 MB. xz -9 finds a repetition
# up to 64 MiB back: the part before is under half of that.)
declare -A FILE
off=0
: > "$W/seed.bc"
for t in $(ir_targets .); do
    (ulimit -v 8000000; "$KLC" build --emit-ll --target "$t" klk/main.kl -o "$W/$t.ll") || die "$KLC fails at $t"
    as=$AS_X86
    [ $t = klausscpu-linux ] && as=$AS_K
    "$as" "$W/$t.ll" -o "$W/$t.bc" || die "llvm-as fails at $t"
    size=$(wc -c < "$W/$t.bc")
    FILE[$t]="$off $size $(sha256sum < "$W/$t.bc" | cut -d' ' -f1)"
    cat "$W/$t.bc" >> "$W/seed.bc"
    off=$((off + size))
    echo "seed $n: $t: $size bytes of bitcode ($(wc -c < "$W/$t.ll") of IR)"
done
rm -f bootstrap/klc-*.bc.xz
xz -9e -T1 -c "$W/seed.bc" > bootstrap/klc-seed.bc.xz || die "xz fails"
echo "seed $n: bootstrap/klc-seed.bc.xz, $(wc -c < bootstrap/klc-seed.bc.xz) bytes"
xz -9e -T1 -c runtime/klrt.c > bootstrap/klrt.c.xz || die "xz fails"
ver() { "$1" --version | sed -n 's/.*LLVM version \([^ ]*\).*/\1/p' | head -n 1; }
# (bootstrap/build.sh's llvm_ver, which --verify-seed compares with `llvm-as-T`: keep the two the same.)
llvm_ver() {
    local v r
    v=$("$1" --version 2>/dev/null | sed -n 's/^ *//; /LLVM version/p; /[Bb]uild/p' | tr '\n' ';' | sed 's/;$//; s/;/; /g; s/\.;/;/g; s/\.$//')
    r=$(grep -aoE '[0-9]+\.[0-9]+\.[0-9]+(git)? [0-9a-f]{40}' "$1" 2>/dev/null | head -n 1)
    [ -n "$r" ] && v="$v; revision ${r##* }"
    echo "$v"
}
# package T AS: the distribution's package of the llvm-as AS, if it has one (dpkg).
package() {
    local a p
    a=$(readlink -f "$2")
    p=$(dpkg -S "$a" 2>/dev/null | head -n 1 | cut -d: -f1)
    [ -n "$p" ] && echo "package-$1 $p $(dpkg-query -W -f='${Version}' "$p" 2>/dev/null) ($a)"
}
# The klausscpu-llvm checkout's commit (+dirty when its tracked files have changes).
KCOMMIT=$(git -C "$(dirname "$(readlink -f "$AS_K")")" rev-parse HEAD 2>/dev/null || echo unknown)
[ -n "$(git -C "$(dirname "$(readlink -f "$AS_K")")" status --porcelain -uno 2>/dev/null)" ] && KCOMMIT="$KCOMMIT+dirty"
{
    echo
    echo "seed $n"
    echo "commit $(git rev-parse HEAD)"
    echo "previous $prev"
    echo "llvm-x86_64-linux $(ver "$AS_X86")"
    echo "llvm-klausscpu-linux $(ver "$AS_K")"
    echo "llvm-arm64-macos $(ver "$AS_X86")"
    echo "llvm-as-x86_64-linux $(llvm_ver "$AS_X86")"
    echo "llvm-as-klausscpu-linux $(llvm_ver "$AS_K")"
    echo "llvm-as-arm64-macos $(llvm_ver "$AS_X86")"
    package x86_64-linux "$AS_X86"
    package klausscpu-linux "$AS_K"
    echo "klausscpu-llvm $KCOMMIT"
    echo "archive klc-seed.bc.xz $(sha256sum < bootstrap/klc-seed.bc.xz | cut -d' ' -f1)"
    echo "part-x86_64-linux ${FILE[x86_64-linux]}"
    echo "part-klausscpu-linux ${FILE[klausscpu-linux]}"
    echo "part-arm64-macos ${FILE[arm64-macos]}"
    echo "klrt klrt.c.xz $(sha256sum < runtime/klrt.c | cut -d' ' -f1) $(wc -c < runtime/klrt.c)"
} >> "$SEED"
echo "reseed: seed $n written; commit bootstrap/ (and when it is merged: git tag -a seed-$n <its source commit>, git push origin seed-$n)"
