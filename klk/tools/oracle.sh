#!/bin/bash
# The oracle of klk's front end (self-hosting SH1; `merge`, SH2a0): builds klk from this tree with
# a klc ($KLC, default build/klc), then compares the new klk's `dump-ast` with that klc's on the
# whole corpus (oracle.py; its options pass through, e.g. --forms tokens): a front-end change
# against the build before it.
#   klk/tools/oracle.sh [--out DIR] [oracle.py options...]
set -e
repo=$(cd "$(dirname "$0")/../.." && pwd)
out=${ORACLE_OUT:-$HOME/.cache/kl-sh2-tmp/oracle}
mkdir -p "$out"
klc=${KLC:-$repo/build/klc}
[ -x "$klc" ] || { echo "oracle.sh: no klc at $klc (bootstrap/build.sh)" >&2; exit 1; }
klk=$out/klk
echo "klk: $(cat "$repo"/klk/*.kl | wc -l) lines of Kl in $(ls "$repo"/klk/*.kl | wc -l) files"
start=$(date +%s.%N)
(ulimit -v 8000000; timeout 900 "$klc" build "$repo/klk/main.kl" --target x86_64-linux -o "$klk")
end=$(date +%s.%N)
echo "klc builds klk in $(echo "$end - $start" | bc) s"
# (klk's dumps are its klc-tools', beside it: P4, SELF_HOSTING_PLAN §100.)
(ulimit -v 8000000; timeout 900 "$klc" build "$repo/klk/tools.kl" --target x86_64-linux -o "$out/klc-tools")
(ulimit -v 8000000; timeout 900 "$klc" test "$repo/klk/main.kl" --target x86_64-linux | tail -1)
"$klc" fmt --check "$repo"/klk/*.kl >/dev/null || echo "klk/ isn't formatted (klc fmt --check klk/*.kl)"
python3 "$repo/klk/tools/oracle.py" --klc "$klc" --klk "$klk" --out "$out" "$@"
