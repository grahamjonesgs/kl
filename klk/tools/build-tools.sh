#!/bin/bash
# build-tools.sh: klk's `klc` and `klc-tools` built from this tree, side by side
# (SELF_HOSTING_PLAN §66.4, the SH6b review's m8.1), so that every SH6 gate runs a
# known pair: klk's `klc` runs `klc-tools` from its own directory.
#
#   klk/tools/build-tools.sh --out DIR [--klc KLC] [--target T]
#
# Builds, from the repository root (relative paths, as fixedpoint.sh), with
# `ulimit -v 8000000`:
#   KLC build --target T klk/main.kl  -o DIR/klc
#   KLC build --target T klk/tools.kl -o DIR/klc-tools
# KLC defaults to target/release/klc, T to x86_64-linux. Then writes
# DIR/BUILD-INFO: the commit, whether the tree was clean, KLC's sha256, and
# the sources' digest (`sources_digest` below: every klk/*.kl, lib/*.kl and
# runtime/klrt.c, by name and contents), which sh6.py checks against the tree
# before it judges `--new DIR/klc` (a stale klc-tools is refused). Exit 0 iff
# both built.
set -u
cd "$(dirname "$0")/../.." || exit 2
REPO=$PWD
KLC=$REPO/target/release/klc
[ -x "$KLC" ] || KLC=$REPO/build/klc   # (after h2: the Kl klc, SELF_HOSTING_PLAN §81)
OUT=
TARGET=x86_64-linux
while [ $# -gt 0 ]; do
    case "$1" in
        --out) mkdir -p "$2" && OUT=$(realpath "$2") || exit 2; shift ;;
        --klc) KLC=$(realpath "$2"); shift ;;
        --target) TARGET=$2; shift ;;
        *) echo "usage: klk/tools/build-tools.sh --out DIR [--klc KLC] [--target T]" >&2; exit 2 ;;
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
    if ! (ulimit -v 8000000; "$KLC" build --target "$TARGET" "klk/$1" -o "$OUT/$2"); then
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
    echo "sources $after"
} > "$OUT/BUILD-INFO"
cat "$OUT/BUILD-INFO"
