#!/bin/sh
# board-stage3.sh: the board's half of klk/tools/board-run.sh (SELF_HOSTING_PLAN
# §37, the SH4 design's §1.7 steps 3-5). POSIX sh (busybox ash), run on the
# board in the pack's root, which holds klk-kc (klk built by klk for
# klausscpu-linux), klk/*.kl, lib/, runtime/klrt.c, stack/*.kl, digests.txt
# (`TARGET SHA256` of the PC's stage-2 IR) and pc-stack.txt (stackmin.sh's
# table on the PC).
#
#   board-stage3.sh stage3 TARGET   klk-kc builds klk/main.kl to IR for
#                                   TARGET (`ulimit -S -s 8192`, as the
#                                   design's step 3); one line: the digest
#                                   against the PC's, the wall time, the
#                                   peak RSS (GNU time's), the CPU time
#                                   (user + system), its major faults, and
#                                   swap, sampled every 2 s: klk-kc's own
#                                   swapped memory at most (`klk_swap_kb`,
#                                   VmSwap), and the system's swap in use
#                                   at the start and at most
#                                   (`sys_swap_kb`: SwapTotal - SwapFree,
#                                   which counts the swap cache too, pages
#                                   read back that still have a copy in
#                                   swap: SELF_HOSTING_PLAN §59); and
#                                   klk-kc's threads at most
#                                   (`klk_threads`: 1 on the main stack,
#                                   2 on klc's thread; §61.8)
#   board-stage3.sh stack FILE...   the stack table's rows: each FILE at the
#                                   default (8 MB soft, the hard limit as it
#                                   is: klk raises its own soft one), at
#                                   1.15 x the PC's least stack (must pass)
#                                   and at 0.85 x (may fail), soft and hard
#
# KLK_SPILL=1 adds `--spill-dir spill` (SH4-4's, where klk-kc has it: on
# the board's /data, not the tmpfs /tmp). KLK_LIMIT (seconds, default
# 3600) ends a run that takes longer (no `timeout` on the board). A
# stage-3 IR that matches is deleted; one that differs is kept for the PC
# to fetch. Each run is logged to progress.log first (time, input, limit).
set -u
cd "$(dirname "$0")" || exit 2
LIMIT=${KLK_LIMIT:-3600}

swap_used() {
    awk '/^SwapTotal:/ { t = $2 } /^SwapFree:/ { f = $2 } END { print t - f }' /proc/meminfo
}

# limited CMD...: CMD with a watchdog that kills it after LIMIT seconds;
# its exit status (137 when killed). The watchdog's own `sleep` is killed
# with it and holds none of the session's output: an orphaned `sleep`
# holding stdout kept the ssh session open until it ended (the first board
# runs: each chunk of the stack table took ~15 minutes, not ~4).
limited() {
    "$@" &
    p=$!
    (
        exec >/dev/null 2>&1 </dev/null
        sleep "$LIMIT" &
        s=$!
        trap 'kill "$s"; exit 0' TERM
        wait "$s" && kill -9 "$p"
    ) &
    w=$!
    wait "$p"
    r=$?
    kill "$w" 2>/dev/null
    wait "$w" 2>/dev/null
    return $r
}

stage3() {
    t=$1
    sp=
    if [ -n "${KLK_SPILL:-}" ]; then
        rm -rf spill
        mkdir -p spill
        sp="--spill-dir $PWD/spill"
    fi
    s0=$(swap_used)
    rm -f "s3-$t.done" "s3-$t.ll"
    echo "$s0" > "s3-$t.swap"
    echo 0 > "s3-$t.kswap"
    echo 0 > "s3-$t.threads"
    # (klk-kc's own VmSwap: its pid found by name once it runs. And its
    # threads, at most: 1 on the main-stack path, 2 on klc's thread path;
    # SELF_HOSTING_PLAN §61.8.)
    (peak=$s0; kp=; kpeak=0
     while [ ! -e "s3-$t.done" ]; do
        u=$(swap_used); [ "$u" -gt "$peak" ] && peak=$u && echo "$peak" > "s3-$t.swap"
        if [ -z "$kp" ]; then
            for d in /proc/[0-9]*; do
                [ "$(cat "$d/comm" 2>/dev/null)" = klk-kc ] && kp=${d#/proc/} && break
            done
        fi
        if [ -n "$kp" ]; then
            k=$(awk '/^VmSwap:/ { print $2 }' "/proc/$kp/status" 2>/dev/null)
            [ -n "$k" ] && [ "$k" -gt "$kpeak" ] && kpeak=$k && echo "$kpeak" > "s3-$t.kswap"
            n=$(awk '/^Threads:/ { print $2 }' "/proc/$kp/status" 2>/dev/null)
            [ -n "$n" ] && [ "$n" -gt "$(cat "s3-$t.threads")" ] && echo "$n" > "s3-$t.threads"
        fi
        sleep 2
     done) &
    sampler=$!
    # shellcheck disable=SC2086
    echo "$(date +%T) stage3 $t" >> progress.log
    limited sh -c 'ulimit -S -s 8192; exec /usr/bin/time -v ./klk-kc build --pinned --libdir lib --target "$1" --emit-ll -o "s3-$1.ll" '"$sp"' klk/main.kl' x "$t" > "s3-$t.out" 2> "s3-$t.err"
    r=$?
    touch "s3-$t.done"
    wait "$sampler" 2>/dev/null
    rm -rf spill
    el=$(sed -n 's/.*Elapsed (wall clock) time (h:mm:ss or m:ss): //p' "s3-$t.err")
    rss=$(sed -n 's/.*Maximum resident set size (kbytes): //p' "s3-$t.err")
    ut=$(sed -n 's/.*User time (seconds): //p' "s3-$t.err")
    st=$(sed -n 's/.*System time (seconds): //p' "s3-$t.err")
    mf=$(sed -n 's/.*Major (requiring I\/O) page faults: //p' "s3-$t.err")
    want=$(sed -n "s/^$t //p" digests.txt)
    d=-
    [ -f "s3-$t.ll" ] && d=$(sha256sum "s3-$t.ll" | cut -d' ' -f1)
    if [ "$r" = 0 ] && [ "$d" = "$want" ]; then v=identical; rm -f "s3-$t.ll"; else v=DIFFERS; fi
    echo "stage3 $t: $v (exit $r, digest $d) wall $el cpu_s user $ut sys $st majflt $mf maxrss_kb $rss klk_swap_kb $(cat "s3-$t.kswap") klk_threads $(cat "s3-$t.threads") sys_swap_kb start $s0 peak $(cat "s3-$t.swap")"
    if [ "$v" != identical ]; then
        tail -5 "s3-$t.err" | sed 's/^/    /'
    fi
    rm -f "s3-$t.done" "s3-$t.swap" "s3-$t.kswap" "s3-$t.out"
}

# one LIMIT FILE: klk-kc's exit status (128+N: died of signal N) with the
# soft and hard stack limit LIMIT KB, or LIMIT `default` (8 MB soft).
one() {
    limited sh -c 'ulimit -c 0; if [ "$1" = default ]; then ulimit -S -s 8192; else ulimit -s "$1"; fi || exit 99
        exec ./klk-kc build --keep-going --emit-ll -o /dev/null --target x86_64-linux --libdir lib "$2" >/dev/null 2>&1' x "$1" "$2"
}

stack() {
    printf '%-22s %10s %10s %16s %16s %16s\n' input 'PC (KB)' '1.15x' default 'at 1.15x' 'at 0.85x'
    for f in "$@"; do
        n=$(basename "$f")
        pc=$(awk -v n="$n" '$1 == n { print $2 }' pc-stack.txt)
        case $pc in ''|*[!0-9]*) echo "$n: no PC row"; continue ;; esac
        hi=$((pc * 115 / 100))
        lo=$((pc * 85 / 100))
        row=
        for l in default "$hi" "$lo"; do
            a=$(date +%s)
            echo "$(date +%T) $n $l" >> progress.log
            one "$l" "$f" 2>/dev/null
            r=$?
            b=$(date +%s)
            if [ "$r" -ge 124 ]; then row="$row $(printf '%16s' "DIED:$r:$((b - a))s")"; else row="$row $(printf '%16s' "ok:$r:$((b - a))s")"; fi
        done
        printf '%-22s %10s %10s%s\n' "$n" "$pc" "$hi" "$row"
    done
}

case ${1:-} in
    stage3) shift; for t in "$@"; do stage3 "$t"; done ;;
    stack) shift; stack "$@" ;;
    *) echo "usage: board-stage3.sh stage3 TARGET... | stack FILE..." >&2; exit 2 ;;
esac
