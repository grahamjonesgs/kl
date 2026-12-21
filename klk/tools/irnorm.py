#!/usr/bin/env python3
"""The normalising IR diff (the post-h2 design's P8c; SELF_HOSTING_PLAN §121): two of klc's
`--emit-ll` outputs compared as a code move should leave them.

  klk/tools/irnorm.py A.ll B.ll [--mask REGEX] [--out DIR]
  klk/tools/irnorm.py IN.ll --norm OUT.txt [--mask REGEX]

Moving functions between files (or within one) changes klc's IR in three ways that are not
changes of the code, and this removes each:
- **function order**: functions are emitted in the order the checker meets them, so the
  definitions are sorted by name;
- **numbered constants and helpers**: `@.str.N`, `@.strv.N` and `@.loc.N` are numbered in order
  of first use, so each is named by its contents (its uses rewritten); the compiler's helpers
  `@kl.drop.N`, `@kl.clone.N`, `@kl.eq.N`, `@kl.ord.N`, `@kl.print.N`, `@kl.hash.N` likewise, by
  their bodies (partition refinement over their calls of each other);
- **places**: a source location (`@.loc`: file, length, line, column) in a file matching REGEX
  becomes `CHECK, ?, ?, ?`, and REGEX's text (with `:LINE:COL` after it) is masked in strings,
  closure names and type names. Locations in other files stay exact. REGEX is matched
  at a path boundary (it may not start in the middle of a word: `check.kl` does not match
  regcheck.kl).
The other top-level lines (types, globals, declarations) are compared as a sorted list.

Limits (the P8c review's NIT 2): the numbered constants are compared as a set (a constant used
more or fewer times, or by another function, shows only through the functions' bodies); and the
helper names are canonicalised only inside `define` bodies, so a global initialiser naming one
(a future vtable of function pointers) is compared raw.

Exit 0 when A and B normalise to the same text, 1 when they differ (the first lines of the diff
are printed; --out DIR keeps both normal forms), 2 on a usage error. A seeded one-token change in
a moved function shows (SELF_HOSTING_PLAN §121)."""
import argparse
import collections
import hashlib
import os
import re
import sys

NUM = re.compile(r'@\.(str|strv|loc)\.(\d+)\b')
HELPER = re.compile(r'@kl\.(drop|clone|eq|ord|print|hash)\.(\d+)\b')


def canon_helpers(funcs):
    """The functions' texts, each numbered helper named by its body."""
    helpers = {k: v for k, v in funcs.items() if HELPER.fullmatch('@' + k)}
    label = {k: '' for k in helpers}
    n = -1
    while True:
        new = {}
        for k, body in helpers.items():
            t = HELPER.sub(lambda m: f'@kl.{m.group(1)}.<{label.get(m.group(0)[1:], "?")}>', body)
            new[k] = hashlib.sha256(t.encode()).hexdigest()[:16]
        count = len(set(new.values()))
        label = new
        if count == n:
            break
        n = count
    return [HELPER.sub(lambda m: f'@kl.{m.group(1)}.<{label.get(m.group(0)[1:], "?")}>', body)
            for body in funcs.values()]


def normalise(src, mask):
    """The normal form of the IR file `src` (text) and a one-line summary."""
    # Anchored to a path boundary (not after a word character), so `check(?:_[a-z]+)?\.kl`
    # matches check.kl and check_calls.kl but not regcheck.kl or selfcheck.kl.
    masked = re.compile(r'(?<!\w)(?:' + mask + r')(?::\d+:\d+)?') if mask else None
    consts = {}
    rest = []
    for ln in open(src).read().split('\n'):
        m = re.match(r'@\.(str|strv|loc)\.(\d+) = (.*)$', ln)
        if m:
            consts[(m.group(1), m.group(2))] = m.group(3)
        else:
            rest.append(ln)
    names = {}

    def name(kind, n):
        k = (kind, n)
        if k in names:
            return names[k]
        rhs = consts[k]
        if kind == 'loc':
            m = re.match(r'(.*\{ ptr )@\.str\.(\d+), i64 (\d+), i64 (\d+), i64 (\d+)( \}.*)$', rhs)
            if not m:
                raise SystemExit(f'irnorm: {src}: a location of an unknown form: {rhs[:200]}')
            if masked and masked.search(consts[('str', m.group(2))]):
                rhs = m.group(1) + 'CHECK, i64 ?, i64 ?, i64 ?' + m.group(6)
            else:
                rhs = NUM.sub(lambda x: name(x.group(1), x.group(2)), rhs)
        else:
            rhs = NUM.sub(lambda x: name(x.group(1), x.group(2)), rhs)
            if masked and masked.search(rhs):
                rhs = re.sub(r'\[\d+ x i8\]', '[? x i8]', masked.sub('MASKED', rhs))
        names[k] = f'@.{kind}<{rhs}>'
        return names[k]

    funcs = {}
    other = []
    cur = None
    for ln in rest:
        ln = NUM.sub(lambda x: name(x.group(1), x.group(2)), ln)
        if masked:
            ln = masked.sub('MASKED', ln)
        if cur is None and ln.startswith('define '):
            m = re.search(r'@("[^"]*"|[^ (]+)\(', ln)
            cur = [m.group(1), [ln]]
        elif cur is not None:
            cur[1].append(ln)
            if ln == '}':
                if cur[0] in funcs:
                    raise SystemExit(f'irnorm: {src}: function {cur[0]} defined twice')
                funcs[cur[0]] = '\n'.join(cur[1])
                cur = None
        elif ln.strip():
            other.append(ln)
    bodies = canon_helpers(funcs)
    consts_out = sorted(set(names.values()))
    text = ''.join(ln + '\n' for ln in sorted(other)) + ''.join('const ' + c + '\n' for c in consts_out) \
        + ''.join(b + '\n' for b in sorted(bodies))
    return text, f'{len(funcs)} functions, {len(other)} other lines, {len(consts_out)} constants'


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('a')
    ap.add_argument('b', nargs='?')
    ap.add_argument('--mask', default='', help='a regular expression of the file names whose places are masked')
    ap.add_argument('--norm', help='write the normal form of A to this file')
    ap.add_argument('--out', help='keep both normal forms in this directory')
    a = ap.parse_args()
    if a.norm:
        t, s = normalise(a.a, a.mask)
        open(a.norm, 'w').write(t)
        print(f'{a.a}: {s}')
        return 0
    if not a.b:
        ap.error('two IR files, or one with --norm')
    ta, sa = normalise(a.a, a.mask)
    tb, sb = normalise(a.b, a.mask)
    if a.out:
        os.makedirs(a.out, exist_ok=True)
        open(os.path.join(a.out, 'a.txt'), 'w').write(ta)
        open(os.path.join(a.out, 'b.txt'), 'w').write(tb)
    print(f'{a.a}: {sa}\n{a.b}: {sb}')
    if ta == tb:
        print(f'irnorm: the same ({len(ta)} bytes normalised)')
        return 0
    print('irnorm: DIFFERENT')
    ca, cb = collections.Counter(ta.split('\n}\n')), collections.Counter(tb.split('\n}\n'))
    for what, xs in (('only in A', ca - cb), ('only in B', cb - ca)):
        print(f'-- {what}: {sum(xs.values())} blocks')
        for x in list(xs)[:3]:
            lines = x.split('\n')
            print('\n'.join(ln[:300] for ln in lines[:12]) + ('\n  ...' if len(lines) > 12 else ''))
    return 1


if __name__ == '__main__':
    sys.exit(main())
