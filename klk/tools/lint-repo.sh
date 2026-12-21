#!/bin/bash
# klk/tools/lint-repo.sh: the repository is lint-clean (the lint design's 5.3, SELF_HOSTING_PLAN
# §111): `klc lint -D warnings` reports nothing over
#   - klk/main.kl and klk/tools.kl, one run (klk/.kllint: L6's style lints allowed, the generated
#     files skipped, `attributes no`);
#   - examples/ and tests/libtests/, each program at its target (expect.py's `lint_target`: the
#     run family's x86_64-linux where it runs, else its first);
#   - the guide's programs (expect.py's extraction, as the `lint` records' `guide/...`), with
#     `--config docs/guide/.kllint` (they are linted in a temporary directory);
# and no klk/*.kl line carries a lint attribute (expect.py's `klk_lint_attributes`): the seed
# that builds klk/main.kl's modules can't read them (ARCHITECTURE §7), so this fails in seconds
# what bootstrap/build.sh would fail minutes in.
# Not here: tests/run, tests/fail and tests/hw (their programs are odd on purpose, klc's warnings
# among them; the `lint` records cover them), and lib/ (no `klc lint --lib` yet: OPEN_ITEMS).
#
#   klk/tools/lint-repo.sh [--klc K] [--tmp DIR] [--jobs N]
#
# K defaults to build/klc; DIR (the guide's programs) to a new directory under ~/.cache, removed
# at the end. Exit 0 iff every run is clean. gates.sh's `lintrepo` gate runs it.
set -u
cd "$(dirname "$0")/../.." || exit 2
REPO=$PWD
K=$REPO/build/klc
TMP=
JOBS=$(nproc)
while [ $# -gt 0 ]; do
    case "$1" in
        --klc) K=$(realpath "$2"); shift ;;
        --tmp) TMP=$2; shift ;;
        --jobs) JOBS=$2; shift ;;
        *) echo "usage: lint-repo.sh [--klc K] [--tmp DIR] [--jobs N]" >&2; exit 2 ;;
    esac
    shift
done
OWN_TMP=0
if [ -z "$TMP" ]; then
    TMP=$(mktemp -d "$HOME/.cache/kl-lint-repo.XXXXXX") || exit 2
    OWN_TMP=1
fi
mkdir -p "$TMP" || exit 2
TMP=$(realpath "$TMP")
FAIL=0

echo "== lint attributes in klk/*.kl"
python3 -c '
import sys
sys.path.insert(0, "klk/tools")
import expect
found = expect.klk_lint_attributes()
for w in found:
    print(f"{w}: a lint attribute in klk (klk/.kllint sets klk'"'"'s levels)")
print(f"{len(found)} found")
sys.exit(1 if found else 0)
' || FAIL=1

echo "== klc lint -D warnings klk/main.kl klk/tools.kl"
"$K" lint -D warnings klk/main.kl klk/tools.kl || FAIL=1

# One line per program: DIR<TAB>TARGET<TAB>FILE<TAB>CONFIG (FILE relative to DIR, CONFIG "" or
# a .kllint), from expect.py's own lists, so this judges what the `lint` records cover.
python3 -c '
import os, sys
sys.path.insert(0, "klk/tools")
import expect
repo, tmp = expect.REPO, sys.argv[1]
progs = []
for d in ("examples", "tests/libtests"):
    progs += [(repo, p, "") for p in expect.kl_files(os.path.join(repo, d))]
gdir = os.path.join(tmp, "guide")
progs += [(gdir, p, os.path.join(repo, "docs/guide/.kllint")) for p in expect.guide_extract(gdir)]
for cwd, p, cfg in progs:
    e = expect.expect_of(p)
    if e.errors:
        continue
    print("\t".join([cwd, expect.lint_target(e), os.path.relpath(p, cwd), cfg]))
' "$TMP" > "$TMP/programs.tsv" || { echo "lint-repo: the program list failed"; exit 2; }

one() {
    local dir=$1 target=$2 file=$3 cfg=$4 out rc
    local args=(lint -D warnings --target "$target")
    [ -n "$cfg" ] && args+=(--config "$cfg")
    out=$(cd "$dir" && "$K" "${args[@]}" "$file" 2>&1)
    rc=$?
    if [ $rc != 0 ] || [ -n "$out" ]; then
        echo "-- $file ($target, exit $rc)"
        echo "$out"
        return 1
    fi
}
export -f one
export K
N=$(wc -l < "$TMP/programs.tsv")
echo "== klc lint -D warnings: $N programs (examples, tests/libtests, the guide's)"
if ! tr '\t\n' '\0\0' < "$TMP/programs.tsv" | xargs -0 -n 4 -P "$JOBS" bash -c 'one "$@"' _; then
    FAIL=1
fi

[ $OWN_TMP = 1 ] && rm -rf "$TMP"
if [ $FAIL = 0 ]; then
    echo "lint-repo: clean"
else
    echo "lint-repo: FAIL"
fi
exit $FAIL
