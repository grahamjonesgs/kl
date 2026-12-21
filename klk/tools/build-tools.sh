#!/bin/bash
# build-tools.sh: klk's `klc` and `klc-tools` built from this tree, side by side
# (SELF_HOSTING_PLAN §66.4, the SH6b review's m8.1), so that every SH6 gate runs a
# known pair: klk's `klc` runs `klc-tools` from its own directory.
#
#   klk/tools/build-tools.sh --out DIR [--klc KLC] [--target T] [--fast]
#
# Builds, from the repository root (relative paths, as fixedpoint.sh), with
# `ulimit -v 8000000`:
#   KLC build --target T klk/main.kl  -o DIR/klc
#   KLC build --target T klk/tools.kl -o DIR/klc-tools
# KLC defaults to build/klc (bootstrap/build.sh's), T to x86_64-linux. Then writes
# DIR/BUILD-INFO: the commit, whether the tree was clean, KLC's sha256, and
# the sources' digest (`sources_digest` below: every klk/*.kl, lib/*.kl and
# runtime/klrt.c, by name and contents), which sh6.py checks against the tree
# before it judges `--klc DIR/klc` (a stale klc-tools is refused). Exit 0 iff
# both built.
#
# --fast (the developer build, SELF_HOSTING_PLAN §96): both built at `-O0`, about 7 s for klc
# against about 56 s at the default -O2 (`-O1` is slower to build than -O2). The pair runs several
# times slower (`klc check klk/main.kl` about 7 s against about 2 s), so it is for edit-and-test
# only: small programs, tests/run, `expect.py --match`. BUILD-INFO says `build fast`, and
# gates.sh and fixedpoint.sh refuse such a klc: never use it for the gates or the fixed point.
set -u
cd "$(dirname "$0")/../.." || exit 2
REPO=$PWD
KLC=$REPO/build/klc
OUT=
TARGET=x86_64-linux
OPT=()
while [ $# -gt 0 ]; do
    case "$1" in
        --out) mkdir -p "$2" && OUT=$(realpath "$2") || exit 2; shift ;;
        --klc) KLC=$(realpath "$2"); shift ;;
        --target) TARGET=$2; shift ;;
        --fast) OPT=(-O0); shift; continue ;;
        *) echo "usage: klk/tools/build-tools.sh --out DIR [--klc KLC] [--target T] [--fast]" >&2; exit 2 ;;
    esac
    shift
done
[ -n "$OUT" ] || { echo "build-tools.sh: --out DIR is needed" >&2; exit 2; }
# The digest sh6.py, tests/suite.rs and the editor recompute (bootstrap/sources_digest.py).
sources_digest() {
    python3 bootstrap/sources_digest.py .
}
before=$(sources_digest)
rm -f "$OUT/klc" "$OUT/klc-tools" "$OUT/BUILD-INFO"
ok=1
for pair in "main.kl klc" "tools.kl klc-tools"; do
    set -- $pair
    start=$(date +%s)
    if ! (ulimit -v 8000000; "$KLC" build --target "$TARGET" ${OPT[@]+"${OPT[@]}"} "klk/$1" -o "$OUT/$2"); then
        echo "build-tools.sh: $KLC build klk/$1 failed" >&2
        ok=0
    else
        echo "built $OUT/$2 ($(( $(date +%s) - start )) s)" >&2
    fi
done
after=$(sources_digest)
if [ "$before" != "$after" ]; then
    echo "build-tools.sh: the sources changed while building; build again" >&2
    rm -f "$OUT/klc" "$OUT/klc-tools"
    exit 1
fi
[ $ok = 1 ] || exit 1
{
    echo "commit $(git rev-parse HEAD)"
    if [ -z "$(git status --porcelain -- klk lib runtime)" ]; then echo "tree clean"; else echo "tree dirty"; fi
    echo "klc $(sha256sum < "$KLC" | cut -c1-16) $KLC"
    echo "target $TARGET"
    # (A -O0 pair: gates.sh and fixedpoint.sh refuse it.)
    [ ${#OPT[@]} = 0 ] || echo "build fast"
    echo "sources $after"
} > "$OUT/BUILD-INFO"
cat "$OUT/BUILD-INFO"
