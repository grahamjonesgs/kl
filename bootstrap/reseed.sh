#!/bin/bash
# bootstrap/reseed.sh: a new seed from this tree's compiler source (SH6h; SH6's design §6.1).
#
#   bootstrap/reseed.sh --with KLC
#
# KLC (the first seed: the Rust klc built from this commit, target/release/klc; later: build/klc,
# which bootstrap/build.sh built from this tree) writes klk/main.kl's IR at x86_64-linux and
# klausscpu-linux (`build --emit-ll`, from the repository root). Each is turned into bitcode by its
# LLVM's llvm-as (the host clang's for x86_64-linux, which the build's clang must read;
# klausscpu-llvm's for klausscpu-linux, the board's clang); the two, x86_64-linux's first, are
# compressed (xz -9e) together into bootstrap/klc-seed.bc.xz, runtime/klrt.c into
# bootstrap/klrt.c.xz, and an entry is added to bootstrap/SEED: the source commit (HEAD, whose
# klk/, lib/ and runtime/ must be committed), the previous seed (`rust-klc` for the first), the
# LLVMs (each llvm-as's version, its `llvm-as-T` line: build.sh's llvm_ver; the host's package;
# the klausscpu-llvm checkout's commit), for the first seed rustc's version, the archive's sha256,
# and each part's offset, size and sha256. Commit the result (the seed's source commit is then
# its parent: `--verify-seed` checks it out there), and tag that source commit `seed-N` when it is
# merged (SELF_HOSTING_PLAN §76.7: the audit needs it reachable for good).
#
# When: the compiler's source wants a language feature the seed's compiler lacks (merge 1 adds
# the feature, merge 2 re-seeds and may use it); or an LLVM stops reading the seed's bitcode
# (re-seed with the old LLVM first). An LLVM upgrade alone needs none.
set -u
cd "$(dirname "$0")/.." || exit 2
REPO=$PWD
KLC=
while [ $# -gt 0 ]; do
    case "$1" in
        --with) KLC=$(realpath "$2"); shift ;;
        *) echo "usage: bootstrap/reseed.sh --with KLC" >&2; exit 2 ;;
    esac
    shift
done
die() { echo "reseed: $*" >&2; exit 1; }
[ -n "$KLC" ] || die "--with KLC is needed"
[ -z "$(git status --porcelain -- klk lib runtime src Cargo.toml Cargo.lock)" ] || die "klk/, lib/, runtime/, src/ or the Cargo files have changes: commit them first (the seed names its source commit)"
python3 klk/tools/libpin.py --check > /dev/null || die "klk/libtext.kl isn't current (klk/tools/libpin.py)"
CLANG=${KLC_CLANG:-clang}
AS_X86=${KLC_LLVM_AS_X86:-$(dirname "$(readlink -f "$(command -v "$CLANG")")")/llvm-as}
AS_K=${KLC_LLVM_AS_KLAUSSCPU:-${KLAUSSCPU_LLVM_BIN:-$REPO/../klausscpu-llvm/build/bin}/llvm-as}
for a in "$AS_X86" "$AS_K"; do [ -x "$a" ] || die "no llvm-as at $a"; done
W=$(mktemp -d "${XDG_CACHE_HOME:-$HOME/.cache}/kl-reseed.XXXXXX") || exit 2
trap 'rm -rf "$W"' EXIT
SEED=bootstrap/SEED
mkdir -p bootstrap
[ -f "$SEED" ] || printf '%s\n' "# bootstrap/SEED: the seeds of bootstrap/build.sh, oldest first (SH6h; SH6's design §6.1)." \
    "# Each: its source commit (tagged seed-N when it is merged), the previous seed (rust-klc: the" \
    "# Rust klc of the same commit), the LLVM (llvm-as) that made each bitcode: its version, and" \
    "# \`llvm-as-T\`, its --version's version and build lines and the revision it embeds" \
    "# (bootstrap/build.sh's llvm_ver), the package of the host's, the klausscpu-llvm checkout's" \
    "# commit, and for the first seed the Rust klc's rustc; the archive (both targets' bitcode, one" \
    "# xz stream) and its sha256, each part's offset, size and sha256 in the unpacked stream, and" \
    "# the runtime's. Written by bootstrap/reseed.sh; checked by bootstrap/build.sh, and by" \
    "# bootstrap/build.sh --verify-seed back to the Rust klc, which compares modules through" \
    "# llvm-dis (any LLVM that reads the seed), not bitcode bytes." > "$SEED"
last=$(awk '$1 == "seed" { n = $2 } END { print n + 0 }' "$SEED")
n=$((last + 1))
prev="seed $last"
[ "$last" = 0 ] && prev="rust-klc (the Rust klc built from this commit's src/; h2 tags the commit seed-1)"
# (Both targets' bitcode in one xz stream, x86_64-linux's first: the two are nearly the same
# program, so the second costs little; apart, each would be ~11.7 MB.)
declare -A FILE
off=0
: > "$W/seed.bc"
for t in x86_64-linux klausscpu-linux; do
    (ulimit -v 8000000; "$KLC" build --emit-ll --target "$t" klk/main.kl -o "$W/$t.ll") || die "$KLC fails at $t"
    as=$AS_K
    [ $t = x86_64-linux ] && as=$AS_X86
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
    echo "llvm-as-x86_64-linux $(llvm_ver "$AS_X86")"
    echo "llvm-as-klausscpu-linux $(llvm_ver "$AS_K")"
    package x86_64-linux "$AS_X86"
    package klausscpu-linux "$AS_K"
    echo "klausscpu-llvm $KCOMMIT"
    [ "$last" = 0 ] && echo "rustc $(rustc --version 2>/dev/null || echo unknown)"
    echo "archive klc-seed.bc.xz $(sha256sum < bootstrap/klc-seed.bc.xz | cut -d' ' -f1)"
    echo "part-x86_64-linux ${FILE[x86_64-linux]}"
    echo "part-klausscpu-linux ${FILE[klausscpu-linux]}"
    echo "klrt klrt.c.xz $(sha256sum < runtime/klrt.c | cut -d' ' -f1) $(wc -c < runtime/klrt.c)"
} >> "$SEED"
echo "reseed: seed $n written; commit bootstrap/"
