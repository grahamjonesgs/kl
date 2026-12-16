#!/bin/bash
# stackmin.sh: klk's stack table (SELF_HOSTING_PLAN §30, the SH4 design's §1.5).
#
#   stackmin.sh KLK FILE...   for each FILE, the least stack (KB, to 64 KB) on
#                             which `KLK build --keep-going --emit-ll`
#                             doesn't die of a signal, by bisection; and one
#                             run at the default: the soft limit 8 MB, the
#                             hard one unlimited (S1: klk raises its own
#                             soft limit to 128 MB, so this must pass)
#   stackmin.sh --gen DIR     writes the table's nesting inputs into DIR
#                             (505 deep, chains of 1,000 to 4,000)
#
# Each bisection run sets the soft and the hard limit (`ulimit -s N`), so
# klk's own raise, to min(hard, 128 MB), stops at N. klk runs in its own
# session (setsid) with no core files (`ulimit -c 0`, coredump_filter 0:
# the SH4 design review's NIT 3). Where core_pattern is a pipe (apport),
# the kernel still runs it whatever RLIMIT_CORE says, so bash may print
# "(core dumped)" when klk dies, but the handler is given `-c 0` and no
# file is written (the SH4b4/5 built review's NIT 6). STACKMIN_TARGET (x86_64-linux) and
# STACKMIN_ARGS add to klk's command line.
# Since KF9 (SELF_HOSTING_PLAN §63) klk runs on a thread of its own with
# klc's stack (stacklimit.kl), which RLIMIT_STACK doesn't bound: the
# bisection then reaches its floor (64 KB) on every input, and the table
# says only that each input passes; the run at the default still checks
# that. (klk's frames are measured by frames.py.)
set -u
if [ "${1:-}" = --gen ]; then
    mkdir -p "$2"
    exec python3 - "$2" <<'EOF'
import sys, os
d, n = sys.argv[1], 505
P = 'print(x, "\\n"); }\n'
out = {
    'binop505': 'fn main() { let a = 1; let x = ' + '(a + ' * n + '1' + ')' * n + '; ' + P,
    'block505': 'fn main() { let x = ' + '{ ' * n + '1' + ' }' * n + '; ' + P,
    'call505': 'fn f(x: i64) -> i64 { x + 1 }\nfn main() { let x = ' + 'f(' * n + '1' + ')' * n + '; ' + P,
    'elseif505': 'fn main() { let a = true; if a { print(1); }' + ' else if a { print(2); }' * n + ' }\n',
    'ifexpr505': 'fn main() { let a = true; let x = ' + 'if a { ' * n + '1' + ' } else { 0 }' * n + '; ' + P,
    'match505': 'fn main() { let a = 1; let x = ' + 'match a { _ => ' * n + '1' + ' }' * n + '; ' + P,
    'not505': 'fn main() { let x = ' + '!' * n + 'true; ' + P,
    'paren505': 'fn main() { let x = ' + '(' * n + '1' + ')' * n + '; ' + P,
    'type505': 'fn main() { let x: ' + 'Option<' * n + 'i64' + '>' * n + ' = None; print(x.is_none(), "\\n"); }\n',
    'unary505': 'fn main() { let x = ' + '- ' * n + '1; ' + P,
}
for k in (1000, 2000, 4000):
    out[f'chain{k}'] = ('struct S { n: i64 }\nimpl S { fn m(self) -> S { S { n: self.n + 1 } } }\n'
                        'fn main() { let s = S { n: 0 }; let t = s' + '.m()' * k + '; print(t.n, "\\n"); }\n')
    out[f'plus{k}'] = 'fn main() { let a = 1; let x = ' + ' + '.join(['a'] * (k + 1)) + '; ' + P
for name, t in out.items():
    open(os.path.join(d, name + '.kl'), 'w').write(t)
EOF
fi
if [ $# -lt 2 ]; then
    echo "usage: stackmin.sh KLK FILE... | stackmin.sh --gen DIR" >&2
    exit 2
fi
klk=$(realpath "$1")
shift
lib=$(realpath "$(dirname "$0")/../../lib")
target=${STACKMIN_TARGET:-x86_64-linux}

# run LIMIT FILE: klk's exit status (124 timed out, 128+N died of signal N)
# with the soft and the hard stack limit LIMIT KB (`ulimit -s`), or with
# LIMIT `default`: the soft limit 8 MB, the hard one left as it is.
run() {
    setsid -w bash -c 'ulimit -c 0; echo 0 > /proc/self/coredump_filter; ulimit -v 8000000
        if [ "$1" = default ]; then ulimit -S -s 8192; else ulimit -s "$1"; fi || exit 99
        exec timeout -k 5 300 "$2" build --keep-going --emit-ll -o /dev/null --target "$3" --libdir "$4" ${5:-} "$6" >/dev/null 2>&1' \
        stackmin "$1" "$klk" "$target" "$lib" "${STACKMIN_ARGS:-}" "$2"
    local r=$?
    if [ $r = 99 ]; then
        echo "stackmin.sh: can't set the stack limit $1" >&2
        kill $$
    fi
    echo $r
}

[ "$(ulimit -H -s)" = unlimited ] || echo "stackmin.sh: the hard stack limit is $(ulimit -H -s) KB, not unlimited" >&2
printf '%-22s %12s %s\n' input 'least (KB)' 'at 8 MB soft, hard unlimited'
for f in "$@"; do
    lo=64
    hi=262144
    r=$(run $hi "$f")
    if [ "$r" -ge 124 ]; then
        least="> 262144 ($r)"
    else
        while [ $((hi - lo)) -gt 64 ]; do
            mid=$(((lo + hi) / 2))
            r=$(run $mid "$f")
            if [ "$r" -ge 124 ]; then lo=$mid; else hi=$mid; fi
        done
        least=$hi
    fi
    d=$(run default "$f")
    if [ "$d" -ge 124 ]; then dd="DIED ($d)"; else dd="passes (exit $d)"; fi
    printf '%-22s %12s %s\n' "$(basename "$f")" "$least" "$dd"
done
