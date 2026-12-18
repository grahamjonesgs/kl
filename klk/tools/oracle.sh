#!/bin/bash
# The oracle of klk's front end (self-hosting SH1; `merge`, SH2a0): builds klk with the
# checkout's release klc, then compares `klk dump-ast` with `klc dump-ast` on
# the whole corpus (oracle.py; its options pass through, e.g. --forms tokens).
#   klk/tools/oracle.sh [--out DIR] [oracle.py options...]
set -e
repo=$(cd "$(dirname "$0")/../.." && pwd)
out=${ORACLE_OUT:-$HOME/.cache/kl-sh2-tmp/oracle}
mkdir -p "$out"
klc=${KLC:-$repo/target/release/klc}
[ -x "$klc" ] || klc=$repo/build/klc
klk=$out/klk
echo "klk: $(cat "$repo"/klk/*.kl | wc -l) lines of Kl in $(ls "$repo"/klk/*.kl | wc -l) files"
start=$(date +%s.%N)
(ulimit -v 8000000; timeout 900 "$klc" build "$repo/klk/main.kl" --target x86_64-linux -o "$klk")
end=$(date +%s.%N)
echo "klc builds klk in $(echo "$end - $start" | bc) s"
(ulimit -v 8000000; timeout 900 "$klc" test "$repo/klk/main.kl" --target x86_64-linux | tail -1)
"$klc" fmt --check "$repo/klk" >/dev/null || echo "klk/ isn't formatted (klc fmt --check klk)"
python3 "$repo/klk/tools/oracle.py" --klc "$klc" --klk "$klk" --out "$out" "$@"
