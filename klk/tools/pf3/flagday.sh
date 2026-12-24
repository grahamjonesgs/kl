#!/bin/bash
# The flag day (PF3, SELF_HOSTING_PLAN §161) on this tree: private fields by default. Needs seed 3
# committed, or in place (bootstrap/reseed.sh), a build/klc of this tree and a clean checkout.
#   klk/tools/pf3/flagday.sh [--klc K]
# 1 convert.py: `pub` on the fields other modules name; klk's IR must not change.  -> a commit
# 2 pf3.patch: the default, lib/, the guide, the tests edited by hand; convert.py --env; the
#   generated files.                                                               -> a commit
# Then bootstrap/build.sh, and the records (§161). Stops at the first thing that isn't right.
set -eu
cd "$(dirname "$0")/../../.."
K=$PWD/build/klc
[ "${1:-}" = --klc ] && K=$(realpath "$2")
P=klk/tools/pf3
die() { echo "flagday: $*" >&2; exit 1; }
# (An uncommitted seed is all right, but not staged: it would go into a commit here.)
git diff --cached --quiet || die "something is staged: commit it or unstage it first"
[ -z "$(git status --porcelain -- . ':!bootstrap')" ] || die "commit or drop the changes first"
grep -q '^seed 3$' bootstrap/SEED || die "no seed 3 in bootstrap/SEED"
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
ir() { for r in main tools; do for t in x86_64-linux klausscpu-linux; do "$K" build --emit-ll --target $t klk/$r.kl -o "$W/$1-$r-$t.ll"; done; done; }
# (Nothing to commit: a rerun, after a conflict in step 2 was dropped.)
commit() { git diff --cached --quiet && { echo "nothing new to commit: $1"; return; }; git commit -qm "$1

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
Claude-Session: https://claude.ai/code/session_014M2VjcrRezSnCianRBAWrB"; }
echo "== 1: the conversion"
ir a
rc=0; python3 $P/convert.py --klc "$K" > "$W/convert.log" || rc=$?
cat "$W/convert.log"
[ $rc = 0 ] || [ $rc = 3 ] || die "the conversion failed ($rc); drop its changes"   # (3: the library's fields: the patch's)
ir b
for f in "$W"/a-*.ll; do cmp "$f" "${f/\/a-//b-}"; done
echo "klk's IR: unchanged ($(ls "$W"/a-*.ll | wc -l) files)"
"$K" fmt --check klk/*.kl
python3 klk/tools/unusedpub.py --all > "$W/unused" 2> "$W/unused.err" || { cat "$W/unused.err" >&2; die "unusedpub.py failed"; }
grep -qP '^used\tfield\t' "$W/unused" || die "unusedpub.py saw no field in use"
if grep -P '\tfield\t' "$W/unused" | grep -v '^used'; then die "a pub field nothing else uses"; fi
git add -u klk tests examples; commit "PF3: \`pub\` on the fields other modules name (convert.py)"
echo "== 2: the patch"
git apply -3 --index $P/pf3.patch
python3 $P/convert.py --env
python3 klk/tools/libpin.py
"$K" fmt --check klk/*.kl
python3 $P/convert.py --guide --klc "$K"
git add -u klk lib tests docs README.md; commit "PF3: fields are private unless \`pub\`; KLC_OPEN_FIELDS for the frozen programs"
echo "== done: now bootstrap/build.sh, then sh6.py sites and the records (§161.3)"
