#!/usr/bin/env python3
"""matchbench.py: KF19's timing of `match`es with many arms (SELF_HOSTING_PLAN §98).

    klk/tools/matchbench.py [--klc KLC] [--base KLC] [--sizes 100,1000,10000,60000]
                            [--cases NAME,...] [--keep DIR] [--limit SECONDS]

Writes one program per case and size (a `match` of N arms of that shape; the cases below),
runs `KLC check` on each (default build/klc) and prints its time. With --base, runs that
compiler too and compares the two outputs (stdout, stderr and exit status) byte for byte:
the coverage checker's diagnostics (unreachable arms, non-exhaustive matches, overlapping
ranges, "too complex") must not change. Exits 1 if any output differs or a run hits --limit
(default 60 s per run). The 60,000-arm `lit` case is the Fable review's (#10): 10.9 s on the
PC before KF19. Not part of the suite (tests/fail/match_many_arms.kl is its small form).
The size is the number of arms, but for `ors` the number of patterns (size/3 arms of three
alternatives each): its rows say `ors(pats)`. A run that hits --limit shows the limit and
"(limit)", for KLC and for --base alike.
"""
import argparse
import os
import subprocess
import sys
import tempfile
import time


def lit(n, wild=True, dup=0):
    """`i => i + 1` for i in 0..n, every `dup`-th arm repeating an earlier value."""
    out = ['fn f(x: i64) -> i64 {', '    match x {']
    for i in range(n):
        v = i // 2 if dup and i % dup == dup - 1 else i
        out.append(f'        {v} => {i + 1},')
    if wild:
        out.append('        _ => 0,')
    out += ['    }', '}', 'fn main() { print(f(3), "\\n"); }', '']
    return '\n'.join(out)


def ors(n):
    """`3k | 3k+1 | 3k+2`, some alternatives repeating earlier ones."""
    out = ['fn f(x: i64) -> i64 {', '    match x {']
    for k in range(n):
        a = 3 * k
        c = a + 2 if k % 7 else a - 1
        out.append(f'        {a} | {a + 1} | {c} => {k},')
    out += ['        _ => 0,', '    }', '}', 'fn main() { print(f(3), "\\n"); }', '']
    return '\n'.join(out)


def u8full(n):
    """A u8 match: every value as a literal (n of them, wrapping), then `_`."""
    out = ['fn f(x: u8) -> i64 {', '    match x {']
    for i in range(n):
        out.append(f'        {i % 256} => {i},')
    out += ['        _ => 0,', '    }', '}', 'fn main() { print(f(3), "\\n"); }', '']
    return '\n'.join(out)


def strs(n):
    out = ['fn f(x: str) -> i64 {', '    match x {']
    for i in range(n):
        v = i // 3 if i % 11 == 10 else i
        out.append(f'        "s{v}" => {i},')
    out += ['        _ => 0,', '    }', '}', 'fn main() { print(f("s3"), "\\n"); }', '']
    return '\n'.join(out)


def ranges(n):
    """`10i..=10i+5`, every 5th sharing an end with the one before (a warning), some inside
    an earlier one (unreachable), and literals inside them."""
    out = ['fn f(x: i64) -> i64 {', '    match x {']
    for i in range(n):
        lo = 10 * i
        if i % 5 == 4:
            out.append(f'        {lo - 5}..={lo + 5} => {i},')
        elif i % 9 == 8:
            out.append(f'        {lo - 9}..={lo - 7} => {i},')
        elif i % 4 == 3:
            out.append(f'        {lo - 8} => {i},')
        else:
            out.append(f'        {lo}..={lo + 5} => {i},')
    out += ['    }', '}', 'fn main() { print(f(3), "\\n"); }', '']
    return '\n'.join(out)


def guards(n):
    """Literals, every 3rd guarded, with a guarded binding in the middle."""
    out = ['fn f(x: i64, g: bool) -> i64 {', '    match x {']
    for i in range(n):
        if i == n // 2:
            out.append(f'        y if y > {i} => {i},')
        g = ' if g' if i % 3 == 0 else ''
        out.append(f'        {i}{g} => {i},')
    out += ['        _ => 0,', '    }', '}', 'fn main() { print(f(3, true), "\\n"); }', '']
    return '\n'.join(out)


def tuple_(n):
    """`(i, b)` tuples: nested columns."""
    out = ['fn f(x: (i64, bool)) -> i64 {', '    match x {']
    for i in range(n):
        b = ['true', 'false', '_'][i % 3]
        out.append(f'        ({i // 2}, {b}) => {i},')
    out += ['        (_, true) => 0,', '    }', '}', 'fn main() { print(f((3, true)), "\\n"); }', '']
    return '\n'.join(out)


def option(n):
    """`Some(i)` under an enum: the literals one level down."""
    out = ['fn f(x: Option<i64>) -> i64 {', '    match x {']
    for i in range(n):
        v = i - 1 if i % 13 == 12 else i
        out.append(f'        Some({v}) => {i},')
    out += ['        None => 0,', '    }', '}', 'fn main() { print(f(Some(3)), "\\n"); }', '']
    return '\n'.join(out)


def enum_(n):
    """An enum of n variants matched one by one, two left out, one twice."""
    vs = [f'V{i}' for i in range(n)]
    out = ['enum E { ' + ', '.join(vs) + ' }', 'fn f(x: E) -> i64 {', '    match x {']
    for i in range(n):
        if i in (1, n - 1):
            continue
        out.append(f'        E.V{i} => {i},')
    out.append('        E.V0 => 0,')
    out += ['    }', '}', 'fn main() { print(f(E.V0), "\\n"); }', '']
    return '\n'.join(out)


CASES = {
    'lit': lambda n: lit(n),
    'lit_ne': lambda n: lit(n, wild=False),
    'lit_dup': lambda n: lit(n, dup=10),
    'ors': lambda n: ors(n // 3),
    'u8full': u8full,
    'strs': strs,
    'ranges': ranges,
    'guards': guards,
    'tuple': tuple_,
    'option': option,
    'enum': enum_,
}

# The sizes each case runs at by default, up to (the shapes that stay quadratic after KF19:
# OPEN_ITEMS; nested columns, true ranges).
MAX = {'ranges': 10000, 'tuple': 10000, 'option': 10000, 'enum': 10000}


def run(klc, path, limit):
    t = time.monotonic()
    try:
        p = subprocess.run([klc, 'check', path], capture_output=True, timeout=limit)
    except subprocess.TimeoutExpired:
        return None, limit
    return (p.returncode, p.stdout, p.stderr), time.monotonic() - t


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    here = os.path.dirname(os.path.abspath(__file__))
    ap.add_argument('--klc', default=os.path.join(here, '..', '..', 'build', 'klc'))
    ap.add_argument('--base')
    ap.add_argument('--sizes', default='100,1000,10000,60000')
    ap.add_argument('--cases', default=','.join(CASES))
    ap.add_argument('--keep')
    ap.add_argument('--limit', type=float, default=60.0)
    ap.add_argument('--all-sizes', action='store_true', help='ignore the per-case size caps')
    a = ap.parse_args()
    sizes = [int(s) for s in a.sizes.split(',')]
    d = a.keep or tempfile.mkdtemp(prefix='matchbench-')
    os.makedirs(d, exist_ok=True)
    bad = 0
    hdr = f'{"case":10} {"arms":>6} {"klc s":>8}' + (f' {"base s":>8}  same' if a.base else '')
    print(hdr)
    for c in a.cases.split(','):
        for n in sizes:
            if not a.all_sizes and n > MAX.get(c, n):
                continue
            path = os.path.join(d, f'{c}{n}.kl')
            with open(path, 'w') as f:
                f.write(CASES[c](n))
            r, t = run(a.klc, path, a.limit)
            label = 'ors(pats)' if c == 'ors' else c
            line = f'{label:10} {n:6} {t:8.2f}'
            if r is None:
                line += ' (limit)'
                bad += 1
            if a.base:
                rb, tb = run(a.base, path, a.limit)
                same = r is not None and rb is not None and r == rb
                line += f' {tb:8.2f}' + (' (limit)' if rb is None else '') + f'  {"yes" if same else "NO"}'
                if not same:
                    bad += 1
            print(line, flush=True)
    if not a.keep:
        for f in os.listdir(d):
            os.unlink(os.path.join(d, f))
        os.rmdir(d)
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
