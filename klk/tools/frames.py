#!/usr/bin/env python3
"""klk's stack frames (the SH2b1 built review's MINOR 4): each function's
`sub $N, %rsp` from `objdump -d` of an x86-64 klk, largest first, and those
on the recursive checking path (`Ck.expr` and what it recurses through),
J's and V-a's walks, and the graph's path (graph.kl's builder).

usage: frames.py KLK [--top N]"""
import argparse
import re
import subprocess

# The functions an expression's recursion passes through, one frame each
# per level (`Ck.expr` dispatches to these).
# (`qualified_expr` (with `qualified_call`, inlined), `assoc_call` and `try_expr` since
# SH2d3's built review, NIT 1: `A.f(A.f(...))`, `<T as Tr>.f(...)` and
# `x???` recurse through them. `op_call` runs after its operands are
# checked, so it isn't on the path.)
PATH = ['Ck.expr', 'Ck.expr_kind', 'Ck.binary', 'Ck.unary', 'Ck.call', 'Ck.path_call', 'Ck.addr_of', 'Ck.name',
        'Ck.field_access', 'Ck.index', 'Ck.block', 'Ck.if_expr', 'Ck.match_expr', 'Ck.stmt',
        'Ck.qualified_expr', 'Ck.assoc_call', 'Ck.try_expr']

# J's and V-a's walks over a checked body (callonly.kl, viewparams.kl;
# SH5b-1's built review, MINOR 2): one `w_expr` and one `w_special` frame
# per level of a call, `if` or `match` (`w_call` per level of a call, when
# it isn't inlined).
WALKS = ['callonly::w_expr', 'callonly::w_special', 'callonly::w_call',
         'viewparams::w_expr', 'viewparams::w_special', 'viewparams::w_call']

# borrow.rs's builder (graph.kl, SH5a1; its built review's MINOR 3): an
# expression's recursion passes through `Bd.expr`, the arm `expr_kind`'s
# table dispatches to (`ek_*`, one per kind: `ek_calls` for a call), and per
# kind `Bd.call_shared` (a call's arguments), `Bd.place_value`,
# `Bd.match_expr` (with `bind`), `Bd.mov_from`, `Bd.block_of` and `Bd.stmt`.
# (`call_shared_rest` runs after the arguments' graphs, off the path.)
# Measured (the review: `klk stage drops`' least stack on 500 nested
# levels, klc's nesting guard is 512): a nested call `g(g(...))` costs
# 2.9-3.0 KB a level more than main 132c2a1's klk (cfg.kl's builder):
# 2,046-2,078 KB at 500 levels against 575 KB; a nested `match` 1.3 KB
# more (767 against 447 KB at 250), a nested tuple 0.6 KB, a nested `if`
# or block ~0. Nothing is near a limit (2.9 KB x 512 = 1.5 MB).
GRAPH = ['Bd.expr', 'Bd.expr_kind', 'ek_', 'Bd.call_shared', 'Bd.place_value', 'Bd.match_expr', 'Bd.bind',
         'Bd.mov_from', 'Bd.block_of', 'Bd.stmt']


def frames(klk):
    out = subprocess.run(['objdump', '-d', '--no-show-raw-insn', klk], capture_output=True, text=True, check=True).stdout
    fn = None
    seen = {}
    for line in out.split('\n'):
        m = re.match(r'^[0-9a-f]+ <(.*)>:$', line)
        if m:
            fn = m.group(1)
            continue
        m = re.search(r'sub\s+\$0x([0-9a-f]+),%rsp', line)
        if m and fn and fn not in seen:
            seen[fn] = int(m.group(1), 16)
    return seen


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('klk')
    ap.add_argument('--top', type=int, default=15)
    a = ap.parse_args()
    seen = frames(a.klk)
    print(f'{len(seen)} functions with a frame; the largest:')
    for f, v in sorted(seen.items(), key=lambda x: -x[1])[:a.top]:
        print(f'  {v:7} {f}')
    print('the recursive checking path:')
    for p in PATH:
        for f, v in sorted(seen.items()):
            if f.endswith('check::' + p):
                print(f'  {v:7} {f}')
    print("J's and V-a's walks:")
    for p in WALKS:
        for f, v in sorted(seen.items()):
            if f.endswith('.' + p):
                print(f'  {v:7} {f}')
    print("the graph's recursive path (graph.kl):")
    for p in GRAPH:
        for f, v in sorted(seen.items()):
            # (`ek_` is a prefix: each kind's arm.)
            if f.endswith('graph::' + p) or (p.endswith('_') and '.graph::' + p in f):
                print(f'  {v:7} {f}')


if __name__ == '__main__':
    main()
