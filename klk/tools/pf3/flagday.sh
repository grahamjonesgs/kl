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
[ -z "$(git status --porcelain -- klk lib tests docs examples README.md)" ] || { echo "flagday: commit or drop the changes first" >&2; exit 1; }
grep -q '^seed 3$' bootstrap/SEED || { echo "flagday: no seed 3 in bootstrap/SEED" >&2; exit 1; }
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
ir() { for r in main tools; do for t in x86_64-linux klausscpu-linux; do "$K" build --emit-ll --target $t klk/$r.kl -o "$W/$1-$r-$t.ll"; done; done; }
commit() { git commit -qm "$1

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
Claude-Session: https://claude.ai/code/session_014M2VjcrRezSnCianRBAWrB"; }
echo "== 1: the conversion"
ir a
python3 $P/convert.py --klc "$K" > "$W/convert.log" || true   # (the library's fields: the patch's)
grep -v '^library: ' "$W/convert.log"
! grep -q 'no declaration found' "$W/convert.log"
ir b
for f in "$W"/a-*.ll; do cmp "$f" "${f/\/a-//b-}"; done
echo "klk's IR: unchanged ($(ls "$W"/a-*.ll | wc -l) files)"
"$K" fmt --check klk/*.kl
if python3 klk/tools/unusedpub.py 2>/dev/null | grep -P '\tfield\t' | grep -v '^used'; then echo "flagday: a pub field nothing else uses" >&2; exit 1; fi
git add -u klk tests examples; commit "PF3: \`pub\` on the fields other modules name (convert.py)"
echo "== 2: the patch"
git apply -3 --index $P/pf3.patch
python3 $P/convert.py --env
python3 klk/tools/libpin.py
"$K" fmt --check klk/*.kl
python3 $P/convert.py --guide --klc "$K"
git add -u klk lib tests docs README.md; commit "PF3: fields are private unless \`pub\`; KLC_OPEN_FIELDS for the frozen programs"
echo "== done: now bootstrap/build.sh, then sh6.py sites and the records (§161.3)"
