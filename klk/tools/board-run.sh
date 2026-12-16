#!/bin/bash
# board-run.sh: SH4's fixed point on the KlaussCPU board (SELF_HOSTING_PLAN
# §37, the SH4 design's §1.7): klk built by klk for klausscpu-linux (stage
# 2, `klk-kc`) builds klk/main.kl on the board's Linux (stage 3) to IR for
# both targets, and the IR's digests must be the PC's stage-2 IR's.
#
#   klk/tools/board-run.sh --klk1 KLK1 [--klk-kc KC] [--out DIR] [--spill]
#                          [--stack] [--pc-stack FILE] [--limit S]
#                          [--targets 'T...'] [--oldmalloc]
#
# On the PC, from the repository root (the paths are relative, as the IR's
# source_filename):
#   1. KLK1 (klk built by klc, x86_64-linux) writes the stage-2 IR at both
#      targets: their sha256 are the expected digests. Unless --klk-kc, it
#      also builds klk-kc (`build --pinned --target
#      klausscpu-linux`; KLC_KLAUSSCPU_CLANG may name a clang wrapper).
#   2. The pack (DIR/pack): klk-kc, klk/*.kl, lib/, runtime/klrt.c,
#      digests.txt, board-stage3.sh, and with --stack the stack inputs
#      (stackmin.sh --gen and stage-edge's match510, nmatch509,
#      nmatch_blocks509, chain6000, deep6000) with the PC's table
#      (--pc-stack FILE, stackmin.sh's output for KLK1; else made here).
# On the board, each phase a short session under both board locks
# (/run/user/UID/klausscpu-board.lock, then ~/.cache/klausscpu-board.lock):
#   3. copy the pack to /data/klk-run (removed first, and at the end);
#   4. stage 3 at klausscpu-linux, then at x86_64-linux (board-stage3.sh
#      stage3: digest, wall time, peak RSS, swap); a differing IR is fetched
#      to DIR and diffed;
#   5. with --stack, the stack table (board-stage3.sh stack);
#   6. remove /data/klk-run.
# --targets limits step 4 to these targets (default both; '' for none).
# --spill passes klk-kc `--spill-dir` (SH4-4's) on /data. --oldmalloc
# links the klk-kc it builds against musl's oldmalloc instead of mallocng
# (SELF_HOSTING_PLAN §59: the board's stage 3 is CPU-bound, and mallocng
# is a large part of it): the board's musl built with oldmalloc,
# klausscpu-runtime's linux-ws/musl-oldmalloc/sysroot (or
# KLAUSSCPU_OLDMALLOC_SYSROOT), given to the klausscpu-clang wrapper as
# KLAUSSCPU_SYSROOT. Only the link changes; the IR is the same. --limit S ends a
# board run after S seconds (default 5400). DIR/board.log has every line the
# board printed. Exit 0 iff both digests match (and, with --stack, every
# row passes at the default and at 1.15x).
#
# The board: BOARD_IP (192.168.68.59), BOARD_SSH_KEY
# (~/.ssh/klausscpu_board_ed25519), the host key pinned in
# ~/.cache/klausscpu-board-known_hosts (tools/validate/board-check.sh of
# klausscpu-runtime). Only /data/klk-run is written; nothing else on the
# board changes.
set -u
cd "$(dirname "$0")/../.." || exit 2
REPO=$PWD
KLK1= KC= OUT= SPILL= STACK= PCSTACK= LIMIT=5400 TARGETS='klausscpu-linux x86_64-linux' OLDM=
while [ $# -gt 0 ]; do
    case $1 in
        --klk1) KLK1=$(realpath "$2"); shift 2 ;;
        --klk-kc) KC=$(realpath "$2"); shift 2 ;;
        --out) OUT=$2; shift 2 ;;
        --spill) SPILL=1; shift ;;
        --stack) STACK=1; shift ;;
        --pc-stack) PCSTACK=$(realpath "$2"); shift 2 ;;
        --limit) LIMIT=$2; shift 2 ;;
        --targets) TARGETS=$2; shift 2 ;;
        --oldmalloc) OLDM=1; shift ;;
        *) echo "usage: board-run.sh --klk1 KLK1 [--klk-kc KC] [--out DIR] [--spill] [--stack] [--pc-stack FILE] [--limit S] [--targets 'T...'] [--oldmalloc]" >&2; exit 2 ;;
    esac
done
[ -n "$KLK1" ] || { echo "board-run.sh: --klk1 is needed" >&2; exit 2; }
SYSR=
if [ -n "$OLDM" ]; then
    [ -z "$KC" ] || { echo "board-run.sh: --oldmalloc builds klk-kc: not with --klk-kc" >&2; exit 2; }
    SYSR=${KLAUSSCPU_OLDMALLOC_SYSROOT:-$REPO/../klausscpu-runtime/linux-ws/musl-oldmalloc/sysroot}
    [ -f "$SYSR/lib/libc.a" ] || { echo "board-run.sh: no oldmalloc sysroot at $SYSR (KLAUSSCPU_OLDMALLOC_SYSROOT)" >&2; exit 2; }
    SYSR=$(realpath "$SYSR")
fi
[ -n "$OUT" ] || OUT=$(mktemp -d "$HOME/.cache/board-run.XXXXXX")
mkdir -p "$OUT"
OUT=$(realpath "$OUT")
LOG=$OUT/board.log
: > "$LOG"
P=$OUT/pack
[ -e "$P" ] && { echo "board-run.sh: $P exists" >&2; exit 2; }
mkdir -p "$P/klk" "$P/runtime" "$P/stack"
D=/data/klk-run

IP=${BOARD_IP:-192.168.68.59}
KEY=${BOARD_SSH_KEY:-$HOME/.ssh/klausscpu_board_ed25519}
SSH=(ssh -i "$KEY" -o UserKnownHostsFile="$HOME/.cache/klausscpu-board-known_hosts" -o StrictHostKeyChecking=yes
     -o BatchMode=yes -o ConnectTimeout=20 -o ServerAliveInterval=30 "root@$IP")
L1=/run/user/$(id -u)/klausscpu-board.lock L2=$HOME/.cache/klausscpu-board.lock
# (BOARD_LOCK_WAIT: how long to wait for each lock, default 3 hours:
# other sessions' board runs can be long.)
WAIT=${BOARD_LOCK_WAIT:-10800}

# board CMD: CMD on the board, under both locks (waits up to WAIT seconds
# for each), its output to the log and stdout.
board() {
    flock -w "$WAIT" "$L1" flock -w "$WAIT" "$L2" "${SSH[@]}" "$1" 2>&1 | tee -a "$LOG"
    return "${PIPESTATUS[0]}"
}

# 1. The PC's stage 2.
for t in klausscpu-linux x86_64-linux; do
    (ulimit -v 8000000; "$KLK1" build --pinned --libdir lib --target "$t" --emit-ll -o "$OUT/s2-$t.ll" klk/main.kl) || { echo "board-run.sh: stage 2 at $t failed" >&2; exit 1; }
    echo "$t $(sha256sum "$OUT/s2-$t.ll" | cut -d' ' -f1)" >> "$P/digests.txt"
done
if [ -z "$KC" ]; then
    KC=$OUT/klk-kc
    (ulimit -v 8000000; [ -n "$SYSR" ] && export KLAUSSCPU_SYSROOT=$SYSR; "$KLK1" build --pinned --target klausscpu-linux klk/main.kl -o "$KC") || { echo "board-run.sh: klk-kc failed to build" >&2; exit 1; }
fi
cp "$KC" "$P/klk-kc"
cp klk/*.kl "$P/klk/"
cp -r lib "$P/lib"
cp runtime/klrt.c "$P/runtime/"
cp klk/tools/board-stage3.sh "$P/"
INPUTS=
if [ -n "$STACK" ]; then
    bash klk/tools/stackmin.sh --gen "$P/stack" >/dev/null
    for f in match510 nmatch509 nmatch_blocks509 chain6000 deep6000; do
        cp "klk/tools/stage-edge/$f.kl" "$P/stack/"
    done
    if [ -z "$PCSTACK" ]; then
        PCSTACK=$OUT/pc-stack.txt
        bash klk/tools/stackmin.sh "$KLK1" "$P"/stack/*.kl > "$PCSTACK"
    fi
    cp "$PCSTACK" "$P/pc-stack.txt"
    INPUTS=$(cd "$P" && ls stack/*.kl | tr '\n' ' ')
fi
echo "pack: $(du -sh "$P" | cut -f1)${SYSR:+; klk-kc linked with oldmalloc ($SYSR)}; digests:" | tee -a "$LOG"
sed 's/^/  /' "$P/digests.txt" | tee -a "$LOG"

# 3. To the board.
tar -C "$P" -czf - . | flock -w "$WAIT" "$L1" flock -w "$WAIT" "$L2" "${SSH[@]}" "rm -rf $D && mkdir -p $D && tar -xzf - -C $D && sync" || { echo "board-run.sh: copying the pack failed" >&2; exit 1; }
cleanup() {
    flock -w "$WAIT" "$L1" flock -w "$WAIT" "$L2" "${SSH[@]}" "cat $D/progress.log 2>/dev/null; rm -rf $D; sync" > "$OUT/progress.log" 2>&1
}
trap cleanup EXIT

# 4. Stage 3, a session per target.
bad=0
for t in $TARGETS; do
    line=$(board "uptime; KLK_LIMIT=$LIMIT ${SPILL:+KLK_SPILL=1 }sh $D/board-stage3.sh stage3 $t" | grep "^stage3 $t:")
    case $line in
        *": identical "*) ;;
        *)
            bad=1
            if flock -w "$WAIT" "$L1" flock -w "$WAIT" "$L2" "${SSH[@]}" "cat $D/s3-$t.ll" > "$OUT/s3-$t.ll" 2>/dev/null && [ -s "$OUT/s3-$t.ll" ]; then
                diff "$OUT/s2-$t.ll" "$OUT/s3-$t.ll" | head -20 | tee -a "$LOG"
            fi
            ;;
    esac
done

# 5. The stack table.
if [ -n "$STACK" ]; then
    # (Four inputs a session, so that the board's other users get it
    # between them.)
    set -- $INPUTS
    : > "$OUT/board-stack.raw"
    while [ $# -gt 0 ]; do
        chunk="$1 ${2:-} ${3:-} ${4:-}"
        shift $(($# < 4 ? $# : 4))
        board "KLK_LIMIT=$LIMIT sh $D/board-stage3.sh stack $chunk" >> "$OUT/board-stack.raw"
    done
    # (One header, then the rows: an input's, or any other line the board
    # printed, which fails the check below.)
    { grep -m1 '^input ' "$OUT/board-stack.raw"; grep -v '^input ' "$OUT/board-stack.raw"; } > "$OUT/board-stack.txt"
    # (A row: input, PC, 1.15x, then default, 1.15x and 0.85x as
    # ok:EXIT:TIME or DIED:EXIT:TIME; the last may die.)
    if awk 'NR > 1 && $1 ~ /\.kl$/ && ($4 ~ /^DIED/ || $5 ~ /^DIED/ || NF < 6) { bad = 1 } NR > 1 && $1 !~ /\.kl$/ { bad = 1 } END { exit !bad }' "$OUT/board-stack.txt"; then
        bad=1
    fi
fi

echo "board-run.sh: $([ $bad = 0 ] && echo holds || echo FAILS) ($LOG)"
exit $bad
