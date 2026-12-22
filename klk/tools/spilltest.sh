#!/bin/bash
# spilltest.sh --klk KLK [--src FILE] [--target T] [--keep]: the spill file's hygiene
# (SELF_HOSTING_PLAN §37, SH4-4's review: MAJOR 1, MINORs 1-2). Run from the repo root.
# KLK is a klc with its klc-tools beside it (its `--dump-at` is klc-tools', P4, §100).
#
# klk build spills the functions' IR to an unlinked file of its own (klk/spill.kl). This checks:
#   1. where it goes: --spill-dir, beside -o FILE, $TMPDIR for -o - and -o /dev/null, else the
#      current directory (seen in /proc/PID/fd while klk runs);
#   2. a user's file named like the old spill (OUT.klk-funcs) is neither overwritten nor removed;
#   3. two builds at once to the same -o both succeed and leave one whole module (x3);
#   4. nothing is left behind after SIGPIPE (-o - | head) or SIGKILL;
#   5. a --spill-dir that can't be used is a clear error;
#   6. standard output that can't be written (/dev/full, a closed pipe) is a non-zero exit (the IR
#      exit 1 as klc's since KF10's KF12: a full device said since FX1, a closed pipe quietly; the
#      dumps saying so).
# Every output is compared with one reference build. Exit 0 if all hold.
set -u
klk="" src=klk/main.kl target=x86_64-linux keep=0
while [ $# -gt 0 ]; do
    case $1 in
        --klk) klk=$2; shift ;;
        --src) src=$2; shift ;;
        --target) target=$2; shift ;;
        --keep) keep=1 ;;
        *) echo "usage: spilltest.sh --klk KLK [--src FILE] [--target T] [--keep]" >&2; exit 2 ;;
    esac
    shift
done
[ -x "$klk" ] || { echo "spilltest.sh: --klk KLK (an executable klk) is needed" >&2; exit 2; }
klk=$(realpath "$klk")
src=$(realpath "$src")
root=$(pwd)
d=$(mktemp -d "${TMPDIR:-/tmp}/spilltest-XXXXXX")
fails=0
ok() { echo "ok:   $*"; }
bad() { echo "FAIL: $*"; fails=$((fails + 1)); }
kb() { "$klk" build --emit-ll --target "$target" --libdir "$root/lib" "$src" "$@"; }
# kb in the background, as klk's own process ($! is klk's PID): ENV... -- ARGS.
kbg() {
    local e=()
    while [ "$1" != -- ]; do e+=("$1"); shift; done
    shift
    exec env "${e[@]}" "$klk" build --emit-ll --target "$target" --libdir "$root/lib" "$src" "$@"
}
# Nothing but what the test made in directory $1 (no .klk-spill-*).
clean() { [ -z "$(find "$1" -name '.klk-spill-*' -print -quit)" ]; }
# The directory of the spill file klk (PID $1) has open, once it has one ("" if it ended first).
spill_of() {
    local p=$1 i f l
    for i in $(seq 1 2000); do
        for f in /proc/$p/fd/*; do
            l=$(readlink "$f" 2>/dev/null) || continue
            case $l in
                */.klk-spill-*) dirname "${l% (deleted)}"; return ;;
            esac
        done
        kill -0 "$p" 2>/dev/null || return
        sleep 0.005
    done
}

kb -o "$d/ref.ll" || { echo "spilltest.sh: the reference build failed" >&2; exit 1; }
ref=$(md5sum < "$d/ref.ll")
same() { [ -f "$1" ] && [ "$(md5sum < "$1")" = "$ref" ]; }

# 1. Where the spill goes.
mkdir -p "$d/s" "$d/o" "$d/t" "$d/w"
kbg -- --spill-dir "$d/s" -o "$d/o/a.ll" & p=$!; w=$(spill_of $p); wait $p; rc=$?
[ $rc = 0 ] && same "$d/o/a.ll" && [ "$w" = "$d/s" ] && ok "--spill-dir: in it ($w)" || bad "--spill-dir: exit $rc, spill in '$w', not $d/s"
kbg -- -o "$d/o/b.ll" & p=$!; w=$(spill_of $p); wait $p; rc=$?
[ $rc = 0 ] && same "$d/o/b.ll" && [ "$w" = "$d/o" ] && ok "-o FILE: beside it ($w)" || bad "-o FILE: exit $rc, spill in '$w', not $d/o"
kbg TMPDIR="$d/t" -- -o - > "$d/stdout.ll" & p=$!; w=$(spill_of $p); wait $p; rc=$?
[ $rc = 0 ] && same "$d/stdout.ll" && [ "$w" = "$d/t" ] && ok "-o -: \$TMPDIR ($w)" || bad "-o -: exit $rc, spill in '$w', not \$TMPDIR $d/t"
kbg TMPDIR="$d/t" -- -o /dev/null & p=$!; w=$(spill_of $p); wait $p; rc=$?
[ $rc = 0 ] && [ "$w" = "$d/t" ] && ok "-o /dev/null: \$TMPDIR ($w)" || bad "-o /dev/null: exit $rc, spill in '$w', not \$TMPDIR $d/t"
(cd "$d/w" && kbg -u TMPDIR -- -o - > "$d/stdout2.ll") & p=$!; w=$(spill_of $p); wait $p; rc=$?
[ $rc = 0 ] && same "$d/stdout2.ll" && [ "$w" = "$d/w" ] && ok "-o -, no \$TMPDIR: the current directory ($w)" || bad "-o -, no \$TMPDIR: exit $rc, spill in '$w', not $d/w"
clean "$d" && ok "no spill left in $d" || bad "a spill left in $d"

# 2. A user's file with the old spill's name.
echo mine > "$d/u.ll.klk-funcs"
kb -o "$d/u.ll"; rc=$?
[ $rc = 0 ] && same "$d/u.ll" && [ "$(cat "$d/u.ll.klk-funcs")" = mine ] && ok "u.ll.klk-funcs untouched" || bad "u.ll.klk-funcs: exit $rc, or it changed"

# 3. Two builds at once to the same output (the review saw neither run's output, and an exit 0).
for r in 1 2 3; do
    kb -o "$d/c.ll" 2> "$d/c1.err" & p1=$!
    kb -o "$d/c.ll" 2> "$d/c2.err" & p2=$!
    wait $p1; r1=$?; wait $p2; r2=$?
    [ $r1 = 0 ] && [ $r2 = 0 ] && same "$d/c.ll" && ok "concurrent $r: both exit 0, one whole module" \
        || bad "concurrent $r: exits $r1 $r2, output $(stat -c %s "$d/c.ll" 2>/dev/null) bytes ($(cat "$d/c1.err" "$d/c2.err" | head -2))"
done

# 4. SIGPIPE and SIGKILL leave nothing.
mkdir -p "$d/p" "$d/k"
TMPDIR=$d/p kb -o - | head -c 100 > /dev/null
clean "$d/p" && [ -z "$(ls -A "$d/p")" ] && ok "-o - | head: nothing left in \$TMPDIR" || bad "-o - | head: left $(ls -A "$d/p")"
kbg -- --spill-dir "$d/k" -o "$d/k.ll" & p=$!; w=$(spill_of $p)
if [ -n "$w" ]; then
    kill -9 $p; wait $p 2>/dev/null
    [ -z "$(ls -A "$d/k")" ] && ok "SIGKILL while spilling: nothing left" || bad "SIGKILL: left $(ls -A "$d/k")"
else
    wait $p; bad "SIGKILL: no spill file seen"
fi

# 5. A --spill-dir that can't be used.
kb --spill-dir "$d/none" -o "$d/n.ll" 2> "$d/n.err"; rc=$?
[ $rc = 1 ] && grep -q -- "--spill-dir $d/none" "$d/n.err" && [ ! -e "$d/n.ll" ] && ok "missing --spill-dir: exit 1, $(head -1 "$d/n.err")" || bad "missing --spill-dir: exit $rc, $(head -1 "$d/n.err")"

# 6. Standard output that can't be written fails (the fix check's MINOR 3: it exited 0).
#    A full device, and a closed pipe with SIGPIPE ignored (EPIPE) and not (the signal).
kd() { "$klk" build --dump-at D --target "$target" --libdir "$root/lib" "$src" "$@"; }
kb -o - > /dev/full 2> "$d/f1.err"; rc=$?
[ $rc = 1 ] && grep -q "can't write standard output: No space left" "$d/f1.err" && ok "-o - > /dev/full: exit $rc, $(head -1 "$d/f1.err")" || bad "-o - > /dev/full: exit $rc, $(head -1 "$d/f1.err")"
kd > /dev/full 2> "$d/f2.err"; rc=$?
[ $rc != 0 ] && grep -q "standard output" "$d/f2.err" && ok "--dump-at D > /dev/full: exit $rc" || bad "--dump-at D > /dev/full: exit $rc, $(head -1 "$d/f2.err")"
kb -o - 2> /dev/null | true; rc=${PIPESTATUS[0]}
[ $rc != 0 ] && ok "-o - | true: exit $rc" || bad "-o - | true: exit $rc"
(trap '' PIPE; kb -o - 2> "$d/f3.err" | true; exit ${PIPESTATUS[0]}); rc=$?
[ $rc = 1 ] && [ ! -s "$d/f3.err" ] && ok "-o - | true, SIGPIPE ignored: exit $rc, nothing said" || bad "-o - | true, SIGPIPE ignored: exit $rc, $(head -1 "$d/f3.err")"
(trap '' PIPE; kd 2> "$d/f4.err" | true; exit ${PIPESTATUS[0]}); rc=$?
[ $rc = 1 ] && grep -q "standard output" "$d/f4.err" && ok "--dump-at D | true, SIGPIPE ignored: exit $rc" || bad "--dump-at D | true, SIGPIPE ignored: exit $rc, $(head -1 "$d/f4.err")"

clean "$d" || bad "a spill left in $d"
cd "$root"
if [ $keep = 0 ]; then rm -rf "$d"; else echo "kept $d"; fi
echo "spilltest.sh: $fails failed"
[ $fails = 0 ]
