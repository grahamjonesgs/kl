#!/usr/bin/env python3
"""SH5m: seeded ownership mutants of tests/run (SELF_HOSTING_PLAN §58; SH5's
design §2.3): klc gives each mutant its verdict, and `klk check` and `klk
build` must give the same.

    ownmut.py gen [--seed S] [--out DIR] [--per N]
        Write the mutants of tests/run's single-file programs into DIR
        (default ~/.cache/kl-sh5m-tmp/mut-SEED): DIR/KIND/NAME.kl and
        DIR/manifest.tsv (id, kind, subkind, program, line, digest). Each
        mutant is its program with one textual change (below); at most N
        (default 4) per program and kind, chosen by a random.Random seeded
        with (S, program, kind), round-robin over the kind's subkinds, and
        one per distinct text. The same seed
        writes the same bytes.
    ownmut.py judge --klc K --klk K [--dir DIR] [--jobs N] [--linux-every M] [--every N] [--out F]
        Each mutant at x86_64-linux (its program's targets: x86_64-linux if
        it has it, else its one target) and every Mth (default 8) also at
        klausscpu-linux where the program has it:
          1. `klc build --emit-ll`. Where klc refuses, its `dump-hir --raw
             --at D --sh5` gives the first error's pass (sh5.py's `pass_of`):
             a front-end pass's (`check`: parse, names, types; or SH2/SH3's)
             discards the mutant (counted by reason); an SH5 pass's keeps it.
             klc exiting other than 0/1 is a finding (a klc bug).
          2. `klk check` and `klk build --emit-ll`: each must give klc's exit
             and klc's stderr byte for byte, and klk build klc's IR byte for
             byte where klc builds.
        Prints the table and writes the results (F, default DIR/results.tsv).
    ownmut.py gate --klc K --klk K [--jobs N]
        gen at the pinned seed (SEED) into a fresh directory, judge, and
        check: the mutant count is COUNT's, the kept count at least
        KEPT_FLOOR, and the differences are exactly ownmut_baseline.txt's
        (empty). Exit 0 iff all hold; 4 on an UNSOUND difference.
    ownmut.py run --dir DIR [--klc K] [--jobs N]
        klc's verdict checked at run time: each mutant klc accepted (judge's
        results) at x86_64-linux, from a program without `unsafe`, built
        `--checked` and run (stdin empty, 10 s). A memory error the checked
        runtime catches (use after free, double free, a dead frame) where
        the unmutated program runs clean is a klc bug suspect.
    ownmut.py failtests --dir DIR [--cap N] [--extra MID]... [--write]
        Pick the refused-for-ownership mutants for tests/fail (one per kind
        and first error's site and message head, round-robin by kind up to
        the cap) and, with --write,
        write them as tests/fail/sh5m_*.kl with klc's errors.

The kinds (`KINDS`; each mutation is on source text, with Kl's tokens and
blocks, and must still parse):
  ref_mut       a `&` made writable: `*const T` -> `*T`, `[]const T` -> `[]T`
                in a parameter, `self` -> `var self`, `let x` -> `var x`
                where `&x` is taken
  use_after     a use moved after a `free`/`drop`/move of its variable (a
                statement that uses X moved after `free(X)`, `drop(X)`,
                `let y = X;` or a call given X); X moved after a `defer`
                that uses it
  view_block    a view kept past its owner's block: `let v = E;` (or `v =
                E;`), E a view (`&x`, a slice, a closure, an iterator) of an
                `x` declared earlier in the block, becomes `let v = { the
                declaration .. ; E };`
  store_view    a view stored into a global or a field: a non-static str (a
                parameter's or a String's) assigned to a `str` global, pushed
                to a `[dyn]str` global, or put in a struct's `str` field
  two_writable  a second writable argument: one `&a` argument of a call
                made `&b`, another's; `a.m(&b)` made `a.m(&a)`
  self_loop     a `var self` call inside a loop over `self` (or a loop over
                a local): `self.m();` (a `var self` method), `self.f.clear();`
                or `x.clear();` first in the loop's body
  ret_local     a view of a local returned (a function returning a str, a
                slice or a pointer)
  move_loop     a move inside a loop: `let sh5m_m = x;` or `drop(x);` in a
                loop body, x declared before the loop
  rw_shared     a writable view while another view is live:
                `sh5m_touch(&x);` after `let v = E;`, E a view of x
  free_twice    `free(x);`/`drop(x);` doubled, or done before in an `if`
  reorder       two neighbouring statements swapped, or one doubled
  capture       `move` added to a closure or taken from one; `.clone()`
                dropped; `.iter()` made `.into_iter()`
"""

import argparse
import collections
import concurrent.futures as cf
import hashlib
import os
import random
import re
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import stages  # noqa: E402
import sh5  # noqa: E402

REPO = stages.REPO


def default_klc():
    """The compiler by default: the Rust klc while there is one, else bootstrap/build.sh's
    build/klc (after h2, SELF_HOSTING_PLAN §81)."""
    k = os.path.join(REPO, 'target/release/klc')
    return k if os.path.exists(k) else os.path.join(REPO, 'build/klc')
HOME = os.path.expanduser('~')
TMP = os.path.join(HOME, '.cache/kl-sh5m-tmp')
SEED = 5058
PER = 4
# The gate's pins (`gate`, SELF_HOSTING_PLAN §58): the mutants SEED makes
# (a change to the mutator or to tests/run changes it: check, then re-pin),
# and the floor of those kept at x86_64-linux (klc refuses them for
# ownership or accepts them), from the first full run.
COUNT = 9418
KEPT_FLOOR = 8861
BASELINE = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'ownmut_baseline.txt')

KINDS = ['ref_mut', 'use_after', 'view_block', 'store_view', 'two_writable', 'self_loop', 'ret_local', 'move_loop',
         'rw_shared', 'free_twice', 'reorder', 'capture']

# ---- tokens ---------------------------------------------------------------

TOKRE = re.compile(r'''
 (?P<ws>\s+)
|(?P<com>//[^\n]*|/\*.*?\*/)
|(?P<str>b?"(?:\\.|[^"\\])*")
|(?P<chr>b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)|[^'\\\n])')
|(?P<life>'[A-Za-z_][A-Za-z0-9_]*)
|(?P<num>0x[0-9a-fA-F_]+|0b[01_]+|0o[0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?(?:[iuf]\d+)?)
|(?P<id>[A-Za-z_][A-Za-z0-9_]*)
|(?P<op>\.\.=|\.\.|->|=>|::|==|!=|<=|>=|&&|\|\||\+=|-=|\*=|/=|%=|&=|\|=|\^=|[-+*/%=<>!&|^~.,;:?@\#$(){}\[\]])
''', re.X | re.S)

KEYWORDS = {'fn', 'let', 'var', 'if', 'else', 'while', 'for', 'in', 'loop', 'match', 'return', 'break', 'continue', 'struct',
            'enum', 'impl', 'trait', 'use', 'pub', 'unsafe', 'defer', 'move', 'as', 'true', 'false', 'null', 'self', 'Self',
            'const', 'type', 'extern', 'export', 'where', 'dyn', 'box', 'test', 'mod', 'shared', 'critical', 'wait'}
EXPR_BEFORE = {'=', '==', '!=', '&&', '||', '<', '<=', '>=', '+', '-', '*', '/', '%', '(', ',', '!', '&', '..', '..=', 'in'}
BLOCK_HEADS = {'if', 'while', 'for', 'loop', 'match', 'unsafe', '{', 'critical'}


class Tok:
    __slots__ = ('k', 't', 's', 'e', 'i')

    def __init__(self, k, t, s, e, i):
        self.k, self.t, self.s, self.e, self.i = k, t, s, e, i

    def __repr__(self):
        return f'{self.t!r}@{self.s}'


def tokenize(src):
    out = []
    pos = 0
    n = len(src)
    while pos < n:
        m = TOKRE.match(src, pos)
        if not m:
            return None
        k = m.lastgroup
        if k not in ('ws', 'com'):
            out.append(Tok(k, m.group(), m.start(), m.end(), len(out)))
        pos = m.end()
    return out


class Prog:
    """A program's tokens, its brackets, functions, blocks and statements."""

    def __init__(self, src):
        self.src = src
        self.toks = tokenize(src)
        if self.toks is None:
            raise ValueError('untokenizable')
        T = self.toks
        self.match = {}
        st = []
        pairs = {')': '(', ']': '[', '}': '{'}
        for t in T:
            if t.t in '([{' and t.k == 'op':
                st.append(t.i)
            elif t.t in ')]}' and t.k == 'op':
                if not st or T[st[-1]].t != pairs[t.t]:
                    raise ValueError('brackets')
                o = st.pop()
                self.match[o] = t.i
                self.match[t.i] = o
        if st:
            raise ValueError('brackets')
        self.fns = []
        self.impls = []
        self.find_items()
        self.blocks = {}   # brace index -> list of statements
        self.bkind = {}    # brace index -> block | arms | struct | body
        self.owner = {}    # a keyword's own brace -> the keyword's token
        for f in self.fns:
            if f['body'] is not None:
                self.classify(f['body'])
        for f in self.fns:
            if f['body'] is not None:
                self.collect(f, f['body'])

    # (Items: `fn`s anywhere, with their signatures; `impl` blocks.)
    def find_items(self):
        T = self.toks
        n = len(T)
        for t in T:
            if t.t == 'impl' and t.k == 'id':
                j = t.i + 1
                while j < n and not (T[j].t == '{' or T[j].t == ';'):
                    j += 1
                if j < n and T[j].t == '{':
                    self.impls.append((t.i, j, self.match[j]))
        for t in T:
            if t.t != 'fn' or t.k != 'id' or t.i + 1 >= n or T[t.i + 1].k != 'id':
                continue
            j = t.i + 2
            if j < n and T[j].t == '<':
                d = 0
                while j < n:
                    if T[j].t == '<':
                        d += 1
                    elif T[j].t == '>':
                        d -= 1
                        if d == 0:
                            break
                    j += 1
                j += 1
            if j >= n or T[j].t != '(':
                continue
            po, pc = j, self.match[j]
            params = self.split_commas(po + 1, pc)
            ps = []
            for a, b in params:
                if a >= b:
                    continue
                w = [T[x].t for x in range(a, b)]
                if w == ['self'] or w == ['var', 'self']:
                    ps.append({'name': 'self', 'var': w[0] == 'var', 'a': a, 'b': b, 'ty': None})
                elif b - a >= 3 and T[a].k == 'id' and T[a + 1].t == ':':
                    ps.append({'name': T[a].t, 'var': False, 'a': a, 'b': b, 'ty': (a + 2, b)})
                elif b - a >= 4 and T[a].t == 'var' and T[a + 1].k == 'id' and T[a + 2].t == ':':
                    ps.append({'name': T[a + 1].t, 'var': True, 'a': a, 'b': b, 'ty': (a + 3, b)})
            k = pc + 1
            ret = None
            if k < n and T[k].t == '->':
                r0 = k + 1
                while k < n and T[k].t not in ('{', ';', 'where'):
                    if T[k].t in '([' and T[k].k == 'op':
                        k = self.match[k]
                    k += 1
                ret = (r0, k)
            while k < n and T[k].t not in ('{', ';'):
                if T[k].t in '([' and T[k].k == 'op':
                    k = self.match[k]
                k += 1
            body = k if k < n and T[k].t == '{' else None
            impl = None
            for (ii, io, ic) in self.impls:
                if io < t.i < ic:
                    impl = (ii, io, ic)
            self.fns.append({'fn': t.i, 'name': T[t.i + 1].t, 'params': ps, 'ret': ret, 'body': body, 'impl': impl})

    def split_commas(self, a, b):
        """Top-level comma-separated ranges in [a, b) (angle brackets too)."""
        T = self.toks
        out = []
        s = a
        ang = 0
        j = a
        while j < b:
            t = T[j].t
            if t in '([{' and T[j].k == 'op':
                j = self.match[j]
            elif t == '<':
                ang += 1
            elif t == '>' and ang > 0:
                ang -= 1
            elif t == ',' and ang == 0:
                out.append((s, j))
                s = j + 1
            j += 1
        out.append((s, b))
        return out

    def classify(self, body):
        """Each `{` inside a body: block, arms (match), struct, or body; and
        for a keyword's own block (`if`, `else`, `while`, `for`, `loop`,
        `match`, `unsafe`), its keyword's token (`owner`)."""
        T = self.toks
        self.bkind[body] = 'body'
        pend = {}   # depth -> [keyword tokens waiting for their `{`]
        depth = 0
        stack = []
        j = body + 1
        end = self.match[body]
        bodies = {f['body'] for f in self.fns}
        while j < end:
            t = T[j]
            if t.k == 'op' and t.t in '([{':
                if t.t == '{':
                    p = T[j - 1]
                    if j in bodies:
                        self.bkind[j] = 'body'
                    elif p.t in ('else', 'loop', 'unsafe', 'critical') and p.k == 'id':
                        self.bkind[j] = 'block'
                        self.owner[j] = j - 1
                    elif pend.get(depth) and (p.t in EXPR_BEFORE or p.t in ('if', 'while', 'match')):
                        # (A block in the condition: `if let P = { .. } {`.)
                        self.bkind[j] = 'block'
                    elif pend.get(depth):
                        kw = pend[depth].pop()
                        self.bkind[j] = 'arms' if T[kw].t == 'match' else 'block'
                        self.owner[j] = kw
                    elif p.k == 'id' and p.t not in KEYWORDS or p.t in ('>', ')', ']') or p.k in ('num', 'str'):
                        self.bkind[j] = 'struct'
                    else:
                        self.bkind[j] = 'block'
                stack.append(depth)
                depth += 1
            elif t.k == 'op' and t.t in ')]}':
                depth = stack.pop() if stack else depth - 1
                pend = {d: v for d, v in pend.items() if d <= depth}
            elif t.k == 'id' and t.t in ('if', 'while', 'for', 'match'):
                if not (t.t == 'for' and j + 1 < end and T[j + 1].t == '<'):
                    pend.setdefault(depth, []).append(j)
            j += 1

    def stmts(self, o):
        """The statements of the block at brace o: dicts with the token
        range [a, b] (b the `;` or the last token), `semi`, `decl` (the
        name a `let`/`var` binds), `mut` (var)."""
        T = self.toks
        c = self.match[o]
        out = []
        j = o + 1
        while j < c:
            a = j
            h = j
            if T[j].k == 'life' and j + 2 < c and T[j + 1].t == ':':
                h = j + 2
            head = T[h].t
            blocklike = head in BLOCK_HEADS
            cur = h
            semi = False
            while j < c:
                t = T[j]
                if t.k == 'op' and t.t == ';':
                    semi = True
                    break
                if t.k == 'op' and t.t in '([{':
                    k = self.match[t.i]
                    if blocklike and t.t == '{' and (self.owner.get(t.i) == cur or t.i == h):
                        if k + 2 < c and T[k + 1].t == 'else':
                            cur = k + 2 if T[k + 2].t == 'if' else k + 1
                            j = k + 1
                            continue
                        if k + 1 < c and T[k + 1].t in ('.', '?'):
                            blocklike = False
                            j = k + 1
                            continue
                        j = k
                        break
                    j = k
                j += 1
            b = min(j, c - 1)
            s = {'a': a, 'b': b, 'semi': semi, 'decl': None, 'mut': False, 'blocklike': head in BLOCK_HEADS}
            if T[a].t in ('let', 'var') and a + 1 <= b:
                if T[a + 1].k == 'id':
                    s['decl'] = T[a + 1].t
                    s['mut'] = T[a].t == 'var'
            out.append(s)
            j = b + 1
        return out

    def collect(self, f, o):
        """Record the statements of every block in f's body (nested fns
        are their own)."""
        T = self.toks
        c = self.match[o]
        self.blocks[o] = (f, self.stmts(o))
        j = o + 1
        while j < c:
            if T[j].t == '{' and T[j].k == 'op':
                k = self.bkind.get(j)
                if k == 'body':
                    j = self.match[j]
                elif k == 'block':
                    self.collect(f, j)
                    j = self.match[j]
            j += 1

    def fn_at(self, i):
        """The innermost function whose body holds token i."""
        best = None
        for f in self.fns:
            o = f['body']
            if o is not None and o < i < self.match[o] and (best is None or o > best['body']):
                best = f
        return best

    # (Helpers on token ranges.)
    def text(self, a, b):
        """Source text of tokens a..b inclusive."""
        return self.src[self.toks[a].s:self.toks[b].e]

    def line(self, i):
        return self.src.count('\n', 0, self.toks[i].s) + 1

    def indent(self, i):
        s = self.src.rfind('\n', 0, self.toks[i].s) + 1
        m = re.match(r'[ \t]*', self.src[s:])
        return m.group()

    def uses(self, a, b, name):
        """Token indexes in [a, b] that name the variable `name` (not a
        field, a path's tail or a struct literal's field name)."""
        T = self.toks
        out = []
        for j in range(a, b + 1):
            if T[j].k == 'id' and T[j].t == name:
                if j > 0 and T[j - 1].t in ('.', '::'):
                    continue
                if j + 1 < len(T) and T[j + 1].t == ':' and j > 0 and T[j - 1].t in ('{', ','):
                    continue
                out.append(j)
        return out

    def ident_path_end(self, j, lim):
        """From an identifier at j: the end of a place `x.f[i].g` (no calls)."""
        T = self.toks
        k = j
        while k + 1 <= lim:
            if T[k + 1].t == '.' and k + 2 <= lim and T[k + 2].k in ('id', 'num') and not (k + 3 <= lim and T[k + 3].t == '('):
                k += 2
            elif T[k + 1].t == '[' and T[k + 1].k == 'op':
                k = self.match[k + 1]
            else:
                break
        return k


def apply_edits(src, edits):
    for s, e, r in sorted(edits, key=lambda x: (x[0], x[1]), reverse=True):
        src = src[:s] + r + src[e:]
    return src


# ---- the mutations ----------------------------------------------------------
# Each returns candidates: (subkind, token index of the site, edits, extra),
# extra a text appended to the program (a helper) or ''.

TOUCH = '\nfn sh5m_touch<T>(p: *T) {}\n'
TOUCH_S = '\nfn sh5m_touch_s<T>(p: []T) {}\n'
G_STR = '\nvar SH5M_G: str = "";\n'
G_DYN = '\nvar SH5M_W: [dyn]str = [];\n'


def trait_impl(P, impl):
    """`impl Trait for T`: its methods' signatures are the trait's."""
    ii, io, _ = impl
    return any(P.toks[q].t == 'for' for q in range(ii + 1, io))


def m_ref_mut(P):
    T = P.toks
    out = []
    for f in P.fns:
        for p in f['params']:
            if p['name'] == 'self':
                if not p['var'] and f['body'] is not None and f['impl'] is not None and not trait_impl(P, f['impl']):
                    out.append(('self_var', p['a'], [(T[p['a']].s, T[p['a']].s, 'var ')], ''))
                continue
            a, b = p['ty']
            for j in range(a, b - 1):
                if T[j].t == '*' and T[j + 1].t == 'const':
                    out.append(('param_const', j, [(T[j + 1].s, T[j + 1].e + 1 if P.src[T[j + 1].e:T[j + 1].e + 1] == ' ' else T[j + 1].e, '')], ''))
                    break
                if T[j].t == ']' and T[j + 1].t == 'const' and T[j - 1].t == '[':
                    out.append(('slice_const', j, [(T[j + 1].s, T[j + 1].e + 1 if P.src[T[j + 1].e:T[j + 1].e + 1] == ' ' else T[j + 1].e, '')], ''))
                    break
    for o, (f, ss) in P.blocks.items():
        for i, s in enumerate(ss):
            if s['decl'] and not s['mut']:
                name = s['decl']
                later = [x for x in ss[i + 1:]]
                hit = False
                for x in later:
                    for u in P.uses(x['a'], x['b'], name):
                        if u > 0 and T[u - 1].t == '&':
                            hit = True
                if hit:
                    out.append(('let_var', s['a'], [(T[s['a']].s, T[s['a']].e, 'var')], ''))
    return out


def stmt_uses(P, s, name):
    return P.uses(s['a'], s['b'], name)


def moved_stmt(P, ss, j, i):
    """Edits that move statement j to just after statement i (j < i)."""
    T = P.toks
    sj, si = ss[j], ss[i]
    if not sj['semi'] and not sj['blocklike'] or not si['semi'] and not si['blocklike']:
        return None
    a, b = T[sj['a']].s, T[sj['b']].e
    text = P.src[a:b]
    # (Take the line's indentation and newline with it where it is alone
    # on its line.)
    ls = P.src.rfind('\n', 0, a) + 1
    le = P.src.find('\n', b)
    le = len(P.src) if le < 0 else le
    if P.src[ls:a].strip() == '' and P.src[b:le].strip() == '':
        cut = (ls, le + 1)
    else:
        cut = (a, b)
    ins = T[si['b']].e
    return [(cut[0], cut[1], ''), (ins, ins, '\n' + P.indent(si['a']) + text)]


def m_use_after(P):
    T = P.toks
    out = []
    for o, (f, ss) in P.blocks.items():
        for i, s in enumerate(ss):
            a, b = s['a'], s['b']
            targets = []
            # defer ..X..;  (then X moved: the deferred statement uses it)
            if T[a].t == 'defer' and s['semi']:
                for j in range(a + 1, b):
                    if T[j].k == 'id' and T[j].t not in KEYWORDS and T[j].t[0].islower() and j in P.uses(j, j, T[j].t) \
                            and T[j + 1].t not in ('(', '.'):
                        pos = T[b].e
                        out.append(('defer', a, [(pos, pos, f'\n{P.indent(a)}let sh5m_d = {T[j].t};')], ''))
                        break
                continue
            # free(X); drop(X);
            if b - a >= 4 and T[a].t in ('free', 'drop') and T[a + 1].t == '(' and T[a + 2].k == 'id' and T[a + 3].t == ')':
                targets.append((T[a].t, T[a + 2].t))
            # let Y = X;
            elif s['decl'] and b - a == 4 and T[a + 2].t == '=' and T[a + 3].k == 'id' and T[a + 3].t not in KEYWORDS:
                targets.append(('move_let', T[a + 3].t))
            else:
                # a call given X: f(.., X, ..)
                for j in range(a + 1, b):
                    if T[j].k == 'id' and T[j].t not in KEYWORDS and T[j - 1].t in ('(', ',') and T[j + 1].t in (')', ',') and T[j].t[0].islower():
                        targets.append(('move_arg', T[j].t))
            for sub, x in targets[:2]:
                for jj in range(i - 1, -1, -1):
                    sj = ss[jj]
                    if sj['decl'] == x:
                        break
                    us = stmt_uses(P, sj, x)
                    if not us:
                        continue
                    # (Not a plain assignment to X.)
                    if T[sj['a']].t == x and sj['a'] + 1 <= sj['b'] and T[sj['a'] + 1].t == '=':
                        continue
                    if sj['decl']:
                        # (The moved statement's own name must not be used
                        # between it and the move.)
                        if any(stmt_uses(P, ss[q], sj['decl']) for q in range(jj + 1, i + 1)):
                            continue
                    ed = moved_stmt(P, ss, jj, i)
                    if ed:
                        out.append((sub, sj['a'], ed, ''))
                    break
    return out


def view_form(P, a, b, x):
    """Is E (tokens a..b) a view of x, and of what form?"""
    T = P.toks
    us = P.uses(a, b, x)
    if not us:
        return None
    if T[a].t == '&' or T[a].t == '&&':
        return 'ref'
    if T[a].t in ('|', '||', 'move'):
        return 'closure'
    for u in us:
        k = P.ident_path_end(u, b)
        if k + 1 <= b and T[k + 1].t == '.' and k + 2 <= b and T[k + 2].t in ('iter', 'chars', 'bytes', 'lines', 'split', 'map', 'filter', 'iter_mut', 'windows', 'chunks'):
            return 'iter'
        if T[k].t == ']' and any(T[q].t in ('..', '..=') for q in range(P.match[k], k)):
            return 'slice'
    return 'other'


def m_view_block(P):
    T = P.toks
    out = []
    for o, (f, ss) in P.blocks.items():
        for i, s in enumerate(ss):
            a, b = s['a'], s['b']
            if not s['semi']:
                continue
            # let V [: T] = E;   or   V = E;
            eq = None
            if s['decl']:
                ang = 0
                for q in range(a + 2, b):
                    if T[q].t == '<':
                        ang += 1
                    elif T[q].t == '>':
                        ang -= 1
                    elif T[q].t == '=' and ang == 0:
                        eq = q
                        break
                    if T[q].t in '([{' and T[q].k == 'op':
                        break
            elif T[a].k == 'id' and a + 1 < b and T[a + 1].t == '=':
                eq = a + 1
            if eq is None or eq + 1 > b - 1:
                continue
            ea, eb = eq + 1, b - 1
            for d in range(i - 1, -1, -1):
                sd = ss[d]
                if not sd['decl'] or not sd['semi']:
                    continue
                form = view_form(P, ea, eb, sd['decl'])
                if not form:
                    continue
                inner = ss[d:i]
                # (Names bound between d and i, used after i: the block
                # would hide them.)
                names = {x['decl'] for x in inner if x['decl']}
                if any(stmt_uses(P, ss[q], nm) for q in range(i + 1, len(ss)) for nm in names):
                    break
                if s['decl'] and s['decl'] in names:
                    break
                ind = P.indent(s['a'])
                body = P.src[T[inner[0]['a']].s:T[inner[-1]['b']].e]
                etext = P.text(ea, eb)
                if T[ea].t in ('{', 'if', 'match', 'unsafe', 'loop', 'while', 'for'):
                    etext = f'({etext})'
                if s['decl']:
                    head = P.src[T[a].s:T[eq].e]
                    new = f'{head} {{\n{ind}    {body}\n{ind}    {etext}\n{ind}}};'
                    sub = form
                else:
                    new = f'{{\n{ind}    {body}\n{ind}    {P.text(a, b - 1)};\n{ind}}}'
                    sub = 'assign_' + form
                ed = [(T[inner[0]['a']].s, T[b].e, new)]
                out.append((sub, s['a'], ed, ''))
                break
    return out


def nonstatic_strs(P, f):
    """Names in f that hold or own text that isn't static: str parameters,
    String parameters and locals (`: String` or `= format(`)."""
    T = P.toks
    out = []
    for p in f['params']:
        if p['ty'] and p['name'] != 'self':
            a, b = p['ty']
            tt = ' '.join(T[x].t for x in range(a, b))
            if tt == 'str' or tt.startswith('str <'):
                out.append((p['name'], p['name'], 'param'))
            elif tt == 'String' or tt == '* String' or tt == '* const String':
                out.append((p['name'], p['name'] + '[..]', 'param_string'))
    return out


def string_locals(P, ss):
    T = P.toks
    out = []
    for i, s in enumerate(ss):
        if s['decl']:
            a, b = s['a'], s['b']
            tt = [T[x].t for x in range(a + 2, min(b, a + 6))]
            if tt[:2] == [':', 'String'] or tt[:2] == ['=', 'format']:
                out.append((i, s['decl']))
    return out


def struct_str_fields(P):
    T = P.toks
    out = {}
    for t in T:
        if t.t == 'struct' and t.k == 'id' and t.i + 2 < len(T) and T[t.i + 1].k == 'id' and T[t.i + 2].t == '{':
            o = t.i + 2
            for a, b in P.split_commas(o + 1, P.match[o]):
                if b - a == 3 and T[a].k == 'id' and T[a + 1].t == ':' and T[a + 2].t == 'str':
                    out.setdefault(T[t.i + 1].t, set()).add(T[a].t)
    return out


def m_store_view(P):
    T = P.toks
    out = []
    fields = struct_str_fields(P)
    for o, (f, ss) in P.blocks.items():
        if o != f['body']:
            srcs = []
        else:
            srcs = [(nm, ex, sub, None) for nm, ex, sub in nonstatic_strs(P, f)]
        for i, nm in string_locals(P, ss):
            srcs.append((nm, nm + '[..]', 'string', i))
        for nm, ex, sub, at in srcs:
            if at is None:
                if not ss:
                    continue
                pos = T[ss[0]['a']].s
                ind = P.indent(ss[0]['a'])
                ins = lambda s: [(pos, pos, s + '\n' + ind)]
            else:
                pos = T[ss[at]['b']].e
                ind = P.indent(ss[at]['a'])
                ins = lambda s: [(pos, pos, '\n' + ind + s)]
            out.append(('global_' + sub, ss[at]['a'] if at is not None else o, ins(f'SH5M_G = {ex};'), G_STR))
            out.append(('push_' + sub, ss[at]['a'] if at is not None else o, ins(f'SH5M_W.push({ex});'), G_DYN))
        # (A struct literal's str field given a non-static str.)
        if srcs:
            for j in range(T[o].i + 1, P.match[o]):
                if T[j].t == '{' and P.bkind.get(j) == 'struct' and T[j - 1].t in fields:
                    for a, b in P.split_commas(j + 1, P.match[j]):
                        if b - a >= 3 and T[a].t in fields[T[j - 1].t] and T[a + 1].t == ':':
                            nm, ex, sub, at = srcs[0] if len(srcs) == 1 else srcs[(j + a) % len(srcs)]
                            if at is not None and T[ss[at]['b']].e > T[a].s:
                                continue
                            out.append(('field_' + sub, a, [(T[a + 2].s, T[b - 1].e, ex)], ''))
    return out


def m_two_writable(P):
    T = P.toks
    out = []
    for o in [t.i for t in T if t.t == '(' and t.k == 'op']:
        if o == 0 or not (T[o - 1].k == 'id' and T[o - 1].t not in KEYWORDS):
            continue
        c = P.match[o]
        args = P.split_commas(o + 1, c)
        refs = []
        for a, b in args:
            if b - a >= 2 and T[a].t == '&' and T[a + 1].k == 'id' and P.ident_path_end(a + 1, b - 1) == b - 1:
                refs.append((a, b))
        if len(refs) >= 2:
            (a1, b1), (a2, b2) = refs[0], refs[1]
            t1, t2 = P.text(a1, b1 - 1), P.text(a2, b2 - 1)
            if t1 != t2:
                out.append(('args', o, [(T[a2].s, T[b2 - 1].e, t1)], ''))
                out.append(('args_first', o, [(T[a1].s, T[b1 - 1].e, t2)], ''))
        # a.m(&b) -> a.m(&a)
        if o >= 3 and T[o - 2].t == '.' and T[o - 3].k == 'id' and T[o - 3].t not in KEYWORDS - {'self'}:
            r0 = o - 3
            f = P.fn_at(o)
            if f and not (r0 > 0 and T[r0 - 1].t in ('.', '::')) and (T[r0].t == 'self' or T[r0].t in fn_names(P, f)):
                recv = T[r0].t
                for a, b in refs:
                    if P.text(a + 1, b - 1) != recv:
                        out.append(('recv', o, [(T[a + 1].s, T[b - 1].e, recv)], ''))
                        break
    return out


def var_self_methods(P, f):
    """Calls of the `var self` methods in f's impl whose other parameters
    are all numbers or bools (given 0 or false): `m()`, `m(0, false)`."""
    if f['impl'] is None:
        return []
    T = P.toks
    _, io, ic = f['impl']
    out = []
    for g in P.fns:
        if not (g['impl'] and g['impl'][1] == io and g['params'] and g['params'][0]['name'] == 'self' and g['params'][0]['var']):
            continue
        args = []
        for p in g['params'][1:]:
            ty = [T[q].t for q in range(*p['ty'])]
            if len(ty) == 1 and re.match(r'^(i|u)(8|16|32|64)$', ty[0]):
                args.append('0')
            elif ty == ['bool']:
                args.append('false')
            else:
                args = None
                break
        if args is not None:
            out.append(f'{g["name"]}({", ".join(args)})')
    return out


def m_self_loop(P):
    T = P.toks
    out = []
    all_var_self = sorted({c for g in P.fns if g['impl'] for c in var_self_methods(P, g)})
    out += m_self_loop_synth(P)
    for o, (f, ss) in P.blocks.items():
        for s in ss:
            a = s['a']
            if T[a].t != 'for':
                continue
            k = a + 1
            while k <= s['b'] and T[k].t != 'in':
                k += 1
            if k > s['b']:
                continue
            e0 = k + 1
            body = None
            for q in range(e0, s['b'] + 1):
                if T[q].t == '{' and P.bkind.get(q) == 'block':
                    body = q
                    break
            if body is None or P.match[body] == body + 1:
                continue
            cond = [T[q] for q in range(e0, body)]
            ct = ' '.join(t.t for t in cond)
            first = body + 1
            ind = P.indent(first) if P.line(first) != P.line(body) else P.indent(a) + '    '
            pos = T[body].e
            if cond and cond[0].t in ('self', '&') and 'self' in ct.split()[:2]:
                for m in var_self_methods(P, f):
                    out.append(('method', a, [(pos, pos, f'\n{ind}self.{m};')], ''))
                # self.F / &self.F / self.F.iter()
                fs = [t.t for t in cond]
                if fs[0] == '&':
                    fs = fs[1:]
                if len(fs) >= 3 and fs[0] == 'self' and fs[1] == '.':
                    out.append(('clear_self', a, [(pos, pos, f'\n{ind}self.{fs[2]}.clear();')], ''))
            elif cond and cond[0].k == 'id' and cond[0].t not in KEYWORDS:
                end = P.ident_path_end(cond[0].i, body - 1)
                place = P.text(cond[0].i, end)
                k, ty = fn_names(P, f).get(cond[0].t, (None, None))
                ok = k == 'var' or k == 'param' and ty[:1] == ['*'] and ty[1:2] not in (['const'], ['raw'])
                if '[' not in place and ok:
                    out.append(('clear_local', a, [(pos, pos, f'\n{ind}{place}.clear();')], ''))
                    # (A `var self` method the program calls on this local.)
                    x = cond[0].t
                    for m in all_var_self:
                        if re.search(r'\b' + re.escape(x) + r'\.' + re.escape(m.split('(')[0]) + r'\(', P.src):
                            out.append(('method_local', a, [(pos, pos, f'\n{ind}{x}.{m};')], ''))
    return out


def m_ret_local(P):
    T = P.toks
    out = []
    for f in P.fns:
        if f['ret'] is None or f['body'] is None:
            continue
        a, b = f['ret']
        rt = [T[q].t for q in range(a, b)]
        o = f['body']
        if P.match[o] == o + 1:
            continue
        first = o + 1
        ind = P.indent(first) if P.line(first) != P.line(o) else '    '
        pos = T[o].e
        if rt == ['str'] or rt[:2] == ['str', '<']:
            new = f'\n{ind}let sh5m_s = format("sh5m"); if sh5m_s.len > 99 {{ return sh5m_s[..]; }}'
            out.append(('str', o, [(pos, pos, new)], ''))
        elif len(rt) >= 3 and rt[0] == '[' and rt[1] == ']' and 'raw' not in rt:
            et = P.text(a + 2 + (1 if rt[2] == 'const' else 0), b - 1)
            new = f'\n{ind}var sh5m_a: [dyn]{et} = []; if sh5m_a.len > 99 {{ return sh5m_a[..]; }}'
            out.append(('slice', o, [(pos, pos, new)], ''))
        elif len(rt) >= 2 and rt[0] == '*' and rt[1] != 'raw':
            et = rt[2:] if rt[1] == 'const' else rt[1:]
            if len(et) == 1 and re.match(r'^(i|u)(8|16|32|64)$|^bool$|^f64$', et[0]):
                init = 'false' if et[0] == 'bool' else '0.0' if et[0] == 'f64' else '0'
                new = f'\n{ind}var sh5m_t: {et[0]} = {init}; if sh5m_t == {init} {{ return &sh5m_t; }}'
                out.append(('ptr', o, [(pos, pos, new)], ''))
            elif len(et) == 1 and et[0][0].isupper():
                # (A local of the parameter's type, where a parameter has it.)
                for p in f['params']:
                    if p['ty'] and p['name'] != 'self':
                        pt = [T[q].t for q in range(*p['ty'])]
                        if pt in (['*'] + et, ['*', 'const'] + et):
                            new = f'\n{ind}let sh5m_c = *{p["name"]}; if 1 > 2 {{ return &sh5m_c; }}'
                            out.append(('ptr_copy', o, [(pos, pos, new)], ''))
                            break
    return out


def loops_in(P, ss):
    T = P.toks
    for i, s in enumerate(ss):
        if T[s['a']].t in ('for', 'while', 'loop'):
            for q in range(s['a'], s['b'] + 1):
                if T[q].t == '{' and P.bkind.get(q) == 'block':
                    yield i, s, q
                    break


def m_move_loop(P):
    T = P.toks
    out = []
    for o, (f, ss) in P.blocks.items():
        decls = [p['name'] for p in f['params'] if p['name'] != 'self'] if o == f['body'] else []
        for i, s, body in loops_in(P, ss):
            names = decls + [x['decl'] for x in ss[:i] if x['decl']]
            c = P.match[body]
            if c == body + 1:
                continue
            for nm in dict.fromkeys(names):
                if not P.uses(body + 1, c - 1, nm):
                    continue
                ind = P.indent(body + 1) if P.line(body + 1) != P.line(body) else P.indent(s['a']) + '    '
                pos = T[c - 1].e
                lastsemi = T[c - 1].t in (';', '}')
                pre = '' if lastsemi else ';'
                out.append(('let', s['a'], [(pos, pos, f'{pre}\n{ind}let sh5m_m = {nm};')], ''))
                out.append(('drop', s['a'], [(pos, pos, f'{pre}\n{ind}drop({nm});')], ''))
    return out


def decl_eq(P, a, b):
    """The `=` of `let x[: T] = E;` (outside the type's `<>`)."""
    T = P.toks
    ang = 0
    for q in range(a + 2, b):
        if T[q].t == '<':
            ang += 1
        elif T[q].t == '>':
            ang -= 1
        elif T[q].t == '=' and ang == 0:
            return q
        elif T[q].t in '([{' and T[q].k == 'op':
            return None
    return None


def fn_names(P, f):
    """f's parameters and locals: name -> ('param', type tokens) or
    ('let'|'var', None) (the last declaration of the name wins)."""
    T = P.toks
    out = {}
    for p in f['params']:
        if p['name'] != 'self':
            out[p['name']] = ('param', [T[q].t for q in range(*p['ty'])])
    for o, (g, ss) in P.blocks.items():
        if g is f:
            for s in ss:
                if s['decl']:
                    out[s['decl']] = ('var' if s['mut'] else 'let', None)
    return out


def m_rw_shared(P):
    T = P.toks
    out = []
    for o, (f, ss) in P.blocks.items():
        names = fn_names(P, f)
        for i, s in enumerate(ss):
            if not s['decl'] or not s['semi']:
                continue
            a, b = s['a'], s['b']
            eq = decl_eq(P, a, b)
            if eq is None:
                continue
            v = s['decl']
            if not any(stmt_uses(P, x, v) for x in ss[i + 1:]):
                continue
            seen = set()
            for u in range(eq + 1, b):
                if T[u].k == 'id' and T[u].t not in KEYWORDS and T[u].t[0].islower() and u in P.uses(u, u, T[u].t):
                    x = T[u].t
                    if x in seen or x not in names:
                        continue
                    seen.add(x)
                    form = view_form(P, eq + 1, b - 1, x)
                    if form not in ('ref', 'slice', 'closure', 'iter'):
                        continue
                    k, ty = names[x]
                    if k == 'let':
                        # (A `let` owner made `var`, so that a writable
                        # view of it can be taken.)
                        d = next((q for q in ss[:i] if q['decl'] == x and not q['mut']), None)
                        if d is not None:
                            pos = T[b].e
                            out.append(('let_' + form, s['a'], [(T[d['a']].s, T[d['a']].e, 'var'),
                                                                 (pos, pos, f'\n{P.indent(a)}sh5m_touch(&{x});')], TOUCH))
                        continue
                    if k == 'var':
                        arg, extra = f'&{x}', TOUCH
                    elif k == 'param' and ty[:1] == ['*'] and ty[1:2] not in (['const'], ['raw']):
                        arg, extra = x, TOUCH
                    elif k == 'param' and ty[:2] == ['[', ']'] and ty[2:3] not in (['const'], ['raw']):
                        arg, extra = x, TOUCH_S
                    else:
                        continue
                    fn = 'sh5m_touch_s' if extra is TOUCH_S else 'sh5m_touch'
                    pos = T[b].e
                    out.append((form, s['a'], [(pos, pos, f'\n{P.indent(a)}{fn}({arg});')], extra))
    return out


def m_free_twice(P):
    T = P.toks
    out = []
    for o, (f, ss) in P.blocks.items():
        for i, s in enumerate(ss):
            a, b = s['a'], s['b']
            if b - a >= 4 and T[a].t in ('free', 'drop') and T[a + 1].t == '(' and T[a + 3].t == ')' and s['semi']:
                st = P.text(a, b)
                ind = P.indent(a)
                out.append(('dup_' + T[a].t, a, [(T[b].e, T[b].e, f'\n{ind}{st}')], ''))
                x = P.text(a + 2, a + 2)
                out.append(('branch_' + T[a].t, a, [(T[a].s, T[a].s, f'if {x} == {x} {{ {st} }}\n{ind}')], ''))
    return out


def impl_type(P, impl):
    """The type an impl is for: the last name before its `{` outside `<>`."""
    T = P.toks
    ii, io, _ = impl
    ang = 0
    name = None
    for q in range(ii + 1, io):
        if T[q].t == '<':
            ang += 1
        elif T[q].t == '>':
            ang -= 1
        elif ang == 0 and T[q].k == 'id' and T[q].t not in KEYWORDS:
            name = T[q].t
    return name


def struct_fields(P):
    """struct name -> [(field, type tokens)]."""
    T = P.toks
    out = {}
    for t in T:
        if t.t == 'struct' and t.k == 'id' and t.i + 2 < len(T) and T[t.i + 1].k == 'id':
            o = t.i + 2
            if T[o].t == '<':
                while o < len(T) and T[o].t != '{' and T[o].t != ';':
                    o += 1
            if o >= len(T) or T[o].t != '{':
                continue
            fs = []
            for a, b in P.split_commas(o + 1, P.match[o]):
                if b - a >= 3 and T[a].k == 'id' and T[a + 1].t == ':':
                    fs.append((T[a].t, [T[q].t for q in range(a + 2, b)]))
            out[T[t.i + 1].t] = fs
    return out


def m_self_loop_synth(P):
    """A loop over a `[dyn]` or String field of `self` put first in a
    `var self` method, with a `var self` call (or a `clear` of the field)
    in it."""
    T = P.toks
    out = []
    sf = struct_fields(P)
    for f in P.fns:
        if not f['impl'] or f['body'] is None or not f['params'] or f['params'][0]['name'] != 'self' or not f['params'][0]['var']:
            continue
        ty = impl_type(P, f['impl'])
        fields = [(n, t == ['String']) for n, t in sf.get(ty, []) if t[:3] == ['[', 'dyn', ']'] or t == ['String']]
        if not fields:
            continue
        ms = [m for m in var_self_methods(P, f) if not m.startswith(f['name'] + '(')]
        o = f['body']
        if P.match[o] == o + 1:
            continue
        ind = P.indent(o + 1) if P.line(o + 1) != P.line(o) else '    '
        pos = T[o].e
        for fl, string in fields:
            change = f'append(&self.{fl}, "x");' if string else f'self.{fl}.clear();'
            for m in ms:
                out.append(('synth_method', o, [(pos, pos, f'\n{ind}for sh5m_x in self.{fl}.iter() {{ self.{m}; }}')], ''))
            out.append(('synth_change', o, [(pos, pos, f'\n{ind}for sh5m_x in self.{fl} {{ {change} }}')], ''))
            out.append(('synth_iter', o, [(pos, pos, f'\n{ind}for sh5m_x in self.{fl}.iter() {{ {change} }}')], ''))
    return out


def m_reorder(P):
    """Two neighbouring statements swapped (the second may not use what
    the first declares), or one statement doubled."""
    T = P.toks
    out = []
    for o, (f, ss) in P.blocks.items():
        for i in range(len(ss) - 1):
            s1, s2 = ss[i], ss[i + 1]
            ok = lambda s: s['semi'] or s['blocklike']
            if not (ok(s1) and ok(s2)):
                continue
            if s1['decl'] and stmt_uses(P, s2, s1['decl']):
                pass
            else:
                t1 = P.src[T[s1['a']].s:T[s1['b']].e]
                t2 = P.src[T[s2['a']].s:T[s2['b']].e]
                out.append(('swap', s1['a'], [(T[s1['a']].s, T[s1['b']].e, t2), (T[s2['a']].s, T[s2['b']].e, t1)], ''))
        for i, s in enumerate(ss):
            if s['semi'] and not s['decl'] and T[s['a']].t not in ('return', 'break', 'continue', 'defer'):
                t1 = P.src[T[s['a']].s:T[s['b']].e]
                out.append(('dup', s['a'], [(T[s['b']].e, T[s['b']].e, '\n' + P.indent(s['a']) + t1)], ''))
    return out


def m_capture(P):
    """A closure's capture or an owner's use changed: `move` added to or
    taken from a closure; `.clone()` dropped; `.iter()` made
    `.into_iter()`."""
    T = P.toks
    out = []
    bodies = [(f['body'], P.match[f['body']]) for f in P.fns if f['body'] is not None]
    inside = lambda i: any(a < i < b for a, b in bodies)
    for t in T:
        if not inside(t.i):
            continue
        if t.t == 'move' and t.k == 'id' and t.i + 1 < len(T) and T[t.i + 1].t in ('|', '||'):
            out.append(('unmove', t.i, [(t.s, T[t.i + 1].s, '')], ''))
        elif t.t in ('|', '||') and t.k == 'op' and t.i > 0 and T[t.i - 1].t in ('(', ',', '=', 'return', '{', ';') and T[t.i - 1].t != 'move':
            if t.t == '|':
                # (A closure's parameter list: `|` .. `|` with names in it.)
                k = t.i + 1
                while k < len(T) and T[k].t != '|' and T[k].t not in (';', '{', '}'):
                    k += 1
                if k >= len(T) or T[k].t != '|':
                    continue
            out.append(('move', t.i, [(t.s, t.s, 'move ')], ''))
        elif t.t == 'clone' and t.i > 0 and T[t.i - 1].t == '.' and T[t.i + 1].t == '(' and T[t.i + 2].t == ')':
            out.append(('unclone', t.i, [(T[t.i - 1].s, T[t.i + 2].e, '')], ''))
        elif t.t == 'iter' and t.i > 0 and T[t.i - 1].t == '.' and T[t.i + 1].t == '(' and T[t.i + 2].t == ')':
            out.append(('into_iter', t.i, [(t.s, t.e, 'into_iter')], ''))
    return out


MUTATORS = {'ref_mut': m_ref_mut, 'use_after': m_use_after, 'view_block': m_view_block, 'store_view': m_store_view,
            'two_writable': m_two_writable, 'self_loop': m_self_loop, 'ret_local': m_ret_local, 'move_loop': m_move_loop,
            'rw_shared': m_rw_shared, 'free_twice': m_free_twice, 'reorder': m_reorder, 'capture': m_capture}


# ---- gen ----------------------------------------------------------------

def programs():
    root = os.path.join(REPO, 'tests/run')
    return sorted(os.path.join(root, e) for e in os.listdir(root) if e.endswith('.kl'))


def gen(seed, out, per):
    if os.path.exists(out):
        shutil.rmtree(out)
    os.makedirs(out)
    seen = set()
    rows = []
    stats = collections.Counter()
    for path in programs():
        src = open(path, encoding='utf-8', errors='replace').read()
        name = os.path.basename(path)[:-3]
        try:
            P = Prog(src)
        except Exception as e:  # noqa: BLE001
            stats['program not read: ' + str(e)] += 1
            continue
        seen.add(hashlib.sha256(src.encode()).hexdigest())
        for kind in KINDS:
            try:
                cands = MUTATORS[kind](P)
            except Exception as e:  # noqa: BLE001
                stats[f'mutator {kind} failed: {type(e).__name__}'] += 1
                continue
            # (Distinct texts, in a seeded order: the first `per`.)
            texts = []
            for sub, site, edits, extra in cands:
                t = apply_edits(src, edits)
                if extra and extra.strip() not in t:
                    t = t.rstrip('\n') + '\n' + extra
                texts.append((sub, site, t))
            rng = random.Random(f'{seed}:{name}:{kind}')
            rng.shuffle(texts)
            # (Round-robin over the subkinds, in the order each first
            # comes in the shuffle, so that one common subkind doesn't
            # crowd out the others.)
            bysub = collections.OrderedDict()
            for x in texts:
                bysub.setdefault(x[0], []).append(x)
            texts = []
            while any(bysub.values()):
                for k in bysub:
                    if bysub[k]:
                        texts.append(bysub[k].pop(0))
            n = 0
            for sub, site, t in texts:
                if n >= per:
                    break
                d = hashlib.sha256(t.encode()).hexdigest()
                if d in seen:
                    continue
                seen.add(d)
                n += 1
                mid = f'{kind}.{sub}.{name}.{n}'
                line = P.line(site)
                t = t.rstrip('\n') + f'\n\n// sh5m: {kind} {sub}, tests/run/{name}.kl line {line} (seed {seed})\n'
                os.makedirs(os.path.join(out, kind), exist_ok=True)
                with open(os.path.join(out, kind, mid + '.kl'), 'w') as fh:
                    fh.write(t)
                rows.append((mid, kind, sub, name, str(line), d[:16]))
                stats[f'{kind}'] += 1
    with open(os.path.join(out, 'manifest.tsv'), 'w') as fh:
        for r in rows:
            fh.write('\t'.join(r) + '\n')
    return rows, stats


# ---- judge --------------------------------------------------------------

LIB = os.path.join(REPO, 'lib')


def run(cmd, cwd, timeout=300):
    try:
        r = subprocess.run(cmd, cwd=cwd, capture_output=True, timeout=timeout, preexec_fn=stages.limit)
        return r.returncode, r.stdout, r.stderr
    except subprocess.TimeoutExpired:
        return 'timeout', b'', b''


def front_reason(msg):
    m = msg
    if re.match(r'expected|unexpected|unterminated|unknown token|missing', m):
        return 'parse'
    if re.search(r'unknown|not found|undefined|no (function|method|field|variable|type)|is not defined|already defined|defined twice|redefin|unused', m):
        return 'names'
    return 'types'


def first_err(err):
    for ln in err.split('\n'):
        m = re.match(r'^\S+:(\d+):(\d+): error: (.*)$', ln)
        if m:
            return int(m.group(1)), m.group(3)
    return 0, err.strip().split('\n')[0] if err.strip() else ''


def judge_one(a, job):
    path, opts, mid = job
    cwd = os.path.dirname(path)
    f = os.path.basename(path)
    res = {'id': mid, 'opts': ' '.join(opts)}
    ll = os.path.join(a.tmp, mid + '.' + opts[1] + '.klc.ll')
    kll = os.path.join(a.tmp, mid + '.' + opts[1] + '.klk.ll')
    c, _, ce = run([a.klc, 'build', f, '--emit-ll', '-o', ll] + opts, cwd)
    res['klc'] = c
    ces = ce.decode(errors='replace')
    if c not in (0, 1):
        res['class'] = 'klc-crash'
        res['info'] = ces.strip()[-300:]
        return res
    if c == 1:
        rc, raw, _ = run([a.klc, 'dump-hir', '--raw', '--at', 'D', '--sh5'] + opts + [f], cwd)
        sec = sh5.Sh5(raw)
        errs = [k for k, d in enumerate(sec.diags) if d[2] == 'error']
        if not errs:
            # (A refusal outside the dumped passes: the driver's.)
            res['class'] = 'discard'
            res['why'] = 'driver: ' + first_err(ces)[1][:80]
            return res
        p = sec.pass_of(errs[0])
        res['pass'] = p
        msg = sec.diags[errs[0]][3]
        if p not in sh5.SH5_PASSES:
            res['class'] = 'discard'
            res['why'] = (front_reason(msg) if p == 'check' else p or '?') + ': ' + sh5.head(msg)
            return res
        res['site'] = sec.sites.get(errs[0], '')
        res['msg'] = msg[:160]
    q, _, qe = run([a.klk, 'check', '--pinned', '--libdir', LIB] + opts + [f], cwd)
    b, _, be = run([a.klk, 'build', '--pinned', '--libdir', LIB, '--emit-ll', '-o', kll] + opts + [f], cwd)
    res['check'], res['build'] = q, b
    diffs = []
    for nm, k, ke in (('check', q, qe), ('build', b, be)):
        if k == 0 and c == 1:
            diffs.append(('UNSOUND', f'klk {nm} accepts; klc: {first_err(ces)[1][:120]}'))
        elif k == 1 and c == 0:
            diffs.append(('REFUSES', f'klk {nm} refuses: {first_err(ke.decode(errors="replace"))[1][:120]}'))
        elif k != c:
            diffs.append(('EXIT', f'klk {nm} exit {k}, klc {c}: {ke.decode(errors="replace").strip()[-160:]}'))
        elif ke != ce:
            diffs.append(('TEXT', f'klk {nm} stderr differs: ' + stages.stderr_why(ces, ke.decode(errors='replace'))[:160]))
    if c == 0 and b == 0:
        x, y = open(ll, 'rb').read(), open(kll, 'rb').read()
        if x != y:
            diffs.append(('IR', 'klk build IR differs'))
    for p_ in (ll, kll):
        if os.path.exists(p_):
            os.remove(p_)
    if diffs:
        order = ['UNSOUND', 'REFUSES', 'EXIT', 'TEXT', 'IR']
        diffs.sort(key=lambda d: order.index(d[0]))
        res['class'] = diffs[0][0]
        res['info'] = '; '.join(d[1] for d in diffs)
    else:
        res['class'] = 'refused-same' if c == 1 else 'accepted-same'
    return res


def mutant_jobs(d, linux_every, every=1):
    rows = [ln.rstrip('\n').split('\t') for ln in open(os.path.join(d, 'manifest.tsv'))]
    rows = rows[::every]
    jobs = []
    n = 0
    for mid, kind, sub, prog, line, dg in rows:
        path = os.path.join(d, kind, mid + '.kl')
        orig = os.path.join(REPO, 'tests/run', prog + '.kl')
        js = stages.jobs_of(orig, 'tests/run')
        x86 = [o for p, o in js if o[1] == 'x86_64-linux']
        lin = [o for p, o in js if o[1] == 'klausscpu-linux']
        main = x86[0] if x86 else (js[0][1] if js else None)
        if main is None:
            continue
        jobs.append((path, main, mid))
        if lin and x86:
            n += 1
            if linux_every and n % linux_every == 0:
                jobs.append((path, lin[0], mid))
    return rows, jobs


def judge(a):
    a.tmp = os.path.join(a.dir, 'll')
    os.makedirs(a.tmp, exist_ok=True)
    rows, jobs = mutant_jobs(a.dir, a.linux_every, getattr(a, 'every', 1))
    meta = {r[0]: r for r in rows}
    t0 = time.time()
    results = []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for r in ex.map(lambda j: judge_one(a, j), jobs):
            results.append(r)
    out = a.out or os.path.join(a.dir, 'results.tsv')
    with open(out, 'w') as fh:
        for r in results:
            m = meta[r['id']]
            fh.write('\t'.join([r['id'], m[1], m[2], r['opts'].split()[1], r['class'], str(r.get('klc')), str(r.get('check', '')),
                                str(r.get('build', '')), r.get('pass') or '', r.get('site', ''), r.get('why', '') or r.get('msg', ''),
                                r.get('info', '')]) + '\n')
    table(results, meta, len(rows), time.time() - t0)
    return results


DIFF = ('UNSOUND', 'REFUSES', 'EXIT', 'TEXT', 'IR', 'klc-crash')


def table(results, meta, nmut, secs):
    by = collections.defaultdict(collections.Counter)
    why = collections.Counter()
    for r in results:
        k = meta[r['id']][1]
        tg = 'x86' if 'x86_64' in r['opts'] else 'linux'
        by[(k, tg)][r['class']] += 1
        if r['class'] == 'discard':
            why[r['why'].split(':')[0]] += 1
    cols = ['refused-same', 'accepted-same', 'discard'] + list(DIFF)
    print(f'{nmut} mutants, {len(results)} jobs, {secs:.0f} s')
    print(f'{"kind":<14} {"tgt":<5} ' + ' '.join(f'{c[:10]:>10}' for c in cols))
    tot = collections.Counter()
    for (k, tg) in sorted(by):
        c = by[(k, tg)]
        tot.update(c)
        print(f'{k:<14} {tg:<5} ' + ' '.join(f'{c[x]:>10}' for x in cols))
    print(f'{"all":<14} {"":<5} ' + ' '.join(f'{tot[x]:>10}' for x in cols))
    print('discarded, by reason: ' + ', '.join(f'{k} {v}' for k, v in why.most_common()))
    for r in results:
        if r['class'] in DIFF:
            print(f'  {r["class"]} {r["id"]} {r["opts"]}: {r.get("info", "")[:300]}')


# ---- gate -----------------------------------------------------------------

def read_baseline():
    out = {}
    if os.path.exists(BASELINE):
        for ln in open(BASELINE):
            ln = ln.rstrip('\n')
            if ln and not ln.startswith('#'):
                body, _, why = ln.partition('  # ')
                cls, _, key = body.partition(' ')
                out[key] = cls
    return out


def gate(a):
    a.dir = os.path.join(TMP, f'gate-{SEED}')
    rows, stats = gen(SEED, a.dir, PER)
    print(f'gen: seed {SEED}, {len(rows)} mutants (' + ', '.join(f'{k} {stats[k]}' for k in KINDS) + ')')
    bad = []
    if len(rows) != COUNT:
        bad.append(f'the mutant count is {len(rows)}, not {COUNT} (the mutator or tests/run changed: check and re-pin COUNT)')
    a.out = None
    results = judge(a)
    kept = sum(1 for r in results if r['class'] != 'discard' and 'x86_64' in r['opts'])
    if kept < KEPT_FLOOR:
        bad.append(f'kept {kept} < floor {KEPT_FLOOR}')
    base = read_baseline()
    seen = {}
    unsound = False
    for r in results:
        if r['class'] in DIFF:
            key = r['id'] + '|' + r['opts']
            seen[key] = r['class']
            if base.get(key) != r['class']:
                bad.append(f'new {r["class"]} {key}')
                unsound |= r['class'] == 'UNSOUND'
    for k, v in base.items():
        if seen.get(k) != v:
            bad.append(f'baseline entry no longer seen: {v} {k}')
    print(f'gate: kept {kept} (floor {KEPT_FLOOR}); differences {len(seen)} (baseline {len(base)})')
    for b in bad:
        print('  FAIL ' + b)
    shutil.rmtree(a.tmp, ignore_errors=True)
    return 4 if unsound else 1 if bad else 0


# ---- failtests --------------------------------------------------------------

def failtests(a):
    res = [ln.rstrip('\n').split('\t') for ln in open(os.path.join(a.dir, 'results.tsv'))]
    pick = {}
    for r in res:
        mid, kind, sub, tg, cls = r[:5]
        if cls != 'refused-same' or tg != 'x86_64-linux':
            continue
        site, msg = r[9], r[10]
        prog = os.path.join(REPO, 'tests/run', mid.split('.')[2] + '.kl')
        if re.search(r'^// (flags|targets|c-main|c|lib|mmio):', open(prog).read(), re.M):
            continue
        key = (kind, site, sh5.head(msg))
        if key not in pick or mid < pick[key]:
            pick[key] = mid
    # (Round-robin by kind, up to the cap, so each kind is there.)
    byk = collections.defaultdict(list)
    for key in sorted(pick):
        byk[key[0]].append((key, pick[key]))
    chosen = []
    while len(chosen) < a.cap and any(byk.values()):
        for k in KINDS:
            if byk.get(k) and len(chosen) < a.cap:
                chosen.append(byk[k].pop(0))
    print(f'{len(pick)} distinct (kind, first error\'s site and message); {len(chosen)} chosen')
    for key, mid in chosen:
        print(f'  {mid}: {key[1]} {key[2]}')
    if not a.write:
        return 0
    # (--extra MID: a mutant whose later error reaches a klc site no other
    # test has, SH5m's site coverage.)
    for mid in a.extra:
        chosen.append(((mid.split('.')[0], '', ''), mid))
    klc = a.klc
    used = set()
    for key, mid in chosen:
        kind = key[0]
        src = open(os.path.join(a.dir, kind, mid + '.kl')).read()
        prog = mid.split('.')[2]
        # (The original's expectations go: `// out:` and the like.)
        keep = [ln for ln in src.split('\n') if not re.match(r'^// (out|stderr|exit|args|stdin|stdin-raw|stdin-repeat|env|no-error|merged|rustc|leak)\b', ln)]
        name = 'sh5m_' + re.sub(r'[^A-Za-z0-9_]', '_', f'{kind}_{mid.split(".")[1]}_{prog}')[:70] + '.kl'
        if name in used:
            name = name[:-3] + '_2.kl'
        used.add(name)
        dst = os.path.join(REPO, 'tests/fail', name)
        tail = next((ln for ln in keep if ln.startswith('// sh5m: ')), '// sh5m: ?')[9:]
        head = (f'// SH5m (SELF_HOSTING_PLAN §58), a seeded ownership mutant ({tail}):\n'
                f'// klc refuses it for ownership, and klk must too, with the same errors. The comments\n'
                f'// below are the original program\'s.\n\n')
        text = head + '\n'.join(ln for ln in keep if not ln.startswith('// sh5m: ')).rstrip('\n') + '\n'
        open(dst, 'w').write(text)
        cwd = os.path.dirname(dst)
        subprocess.run([klc, 'fmt', name], cwd=cwd, capture_output=True)
        r = subprocess.run([klc, 'build', name, '--emit-ll', '-o', '/dev/null', '--target', 'x86_64-linux'], cwd=cwd,
                           capture_output=True, preexec_fn=stages.limit)
        errs = [ln for ln in r.stderr.decode().split('\n') if re.match(r'^\S+:\d+:\d+: error: ', ln)]
        if r.returncode != 1 or not errs:
            print(f'  {name}: klc exit {r.returncode}, not written')
            os.remove(dst)
            continue
        text = open(dst).read().rstrip('\n') + '\n\n' + '\n'.join(f'// error: {e}' for e in errs) + '\n'
        open(dst, 'w').write(text)
        f = subprocess.run([klc, 'fmt', '--check', name], cwd=cwd, capture_output=True)
        print(f'  wrote {name} ({len(errs)} errors{"" if f.returncode == 0 and not f.stdout else ", NOT FORMATTED"})')
    return 0


# ---- run: klc's accepts under a checked build ----------------------------

CHECKED_MSG = re.compile(r'use after free|double free|free of memory that was not allocated|free of a pointer into the middle|'
                         r'use of a dead stack frame')


def run_checked(klc, path, opts, exe, cwd):
    """Build path `--checked` and run it (stdin empty, 10 s): (status, the
    checked runtime's message or '')."""
    b = run([klc, 'build', os.path.basename(path), '--checked', '-o', exe] + list(opts), os.path.dirname(path))
    if b[0] != 0:
        return f'build {b[0]}', ''
    try:
        r = subprocess.run([exe], cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True, timeout=10, preexec_fn=stages.limit)
        err = r.stderr.decode(errors='replace')
        m = CHECKED_MSG.search(err)
        line = next((ln for ln in err.split('\n') if CHECKED_MSG.search(ln)), '') if m else ''
        return r.returncode, line[:200]
    except subprocess.TimeoutExpired:
        return 'timeout', ''
    finally:
        if os.path.exists(exe):
            os.remove(exe)


def runs(a):
    """Each mutant klc accepts at x86_64-linux, from a program without
    `unsafe`, built `--checked` and run: a memory error the checked
    runtime catches, where the program itself runs clean, is a klc bug
    suspect (klc accepted an unsound program)."""
    res = [ln.rstrip('\n').split('\t') for ln in open(os.path.join(a.dir, 'results.tsv'))]
    meta = {r[0]: r for r in (ln.rstrip('\n').split('\t') for ln in open(os.path.join(a.dir, 'manifest.tsv')))}
    jobs = []
    for r in res:
        if r[4] != 'accepted-same' or r[3] != 'x86_64-linux':
            continue
        prog = meta[r[0]][3]
        orig = os.path.join(REPO, 'tests/run', prog + '.kl')
        txt = open(orig).read()
        if re.search(r'\bunsafe\b', txt) or re.search(r'^// (c-main|c|lib):', txt, re.M):
            continue
        js = [o for p_, o in stages.jobs_of(orig, 'tests/run') if o[1] == 'x86_64-linux']
        if not js or '--lib' in js[0]:
            continue
        jobs.append((r[0], meta[r[0]][1], prog, os.path.join(a.dir, meta[r[0]][1], r[0] + '.kl'), js[0], orig))
    work = os.path.join(a.dir, 'run')
    os.makedirs(work, exist_ok=True)
    base = {}

    def one(j):
        mid, kind, prog, path, opts, orig = j
        cwd = os.path.join(work, mid)
        os.makedirs(cwd, exist_ok=True)
        st, msg = run_checked(a.klc, path, opts, os.path.join(cwd, 'exe'), cwd)
        shutil.rmtree(cwd, ignore_errors=True)
        return j, st, msg

    def orig_one(prog_orig):
        prog, orig, opts = prog_orig
        cwd = os.path.join(work, '_orig_' + prog)
        os.makedirs(cwd, exist_ok=True)
        st, msg = run_checked(a.klc, orig, opts, os.path.join(cwd, 'exe'), cwd)
        shutil.rmtree(cwd, ignore_errors=True)
        return prog, st, msg

    t0 = time.time()
    tally = collections.Counter()
    sus = []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for prog, st, msg in ex.map(orig_one, sorted({(j[2], j[5], tuple(j[4])) for j in jobs})):
            base[prog] = (st, msg)
        for j, st, msg in ex.map(one, jobs):
            tally[(j[1], 'memory error' if msg else 'timeout' if st == 'timeout' else 'build fails' if str(st).startswith('build') else 'ran')] += 1
            if msg and not base[j[2]][1]:
                sus.append((j[0], msg))
    print(f'{len(jobs)} accepted mutants run --checked ({len(base)} programs), {time.time() - t0:.0f} s')
    for k in sorted(tally):
        print(f'  {k[0]:<14} {k[1]:<14} {tally[k]}')
    print(f'klc bug suspects (a memory error the program itself hasn\'t): {len(sus)}')
    for mid, msg in sus:
        print(f'  {mid}: {msg}')
    return 1 if sus else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest='cmd', required=True)
    s = sub.add_parser('gen')
    s.add_argument('--seed', type=int, default=SEED)
    s.add_argument('--out')
    s.add_argument('--per', type=int, default=PER)
    s = sub.add_parser('judge')
    s.add_argument('--klc', default=default_klc())
    s.add_argument('--klk', required=True)
    s.add_argument('--dir', default=os.path.join(TMP, f'mut-{SEED}'))
    s.add_argument('--jobs', type=int, default=12)
    s.add_argument('--linux-every', type=int, default=8)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--out')
    s = sub.add_parser('gate')
    s.add_argument('--klc', default=default_klc())
    s.add_argument('--klk', required=True)
    s.add_argument('--jobs', type=int, default=12)
    s.add_argument('--linux-every', type=int, default=8)
    s = sub.add_parser('failtests')
    s.add_argument('--dir', default=os.path.join(TMP, f'mut-{SEED}'))
    s.add_argument('--klc', default=default_klc())
    s.add_argument('--cap', type=int, default=48)
    s.add_argument('--extra', action='append', default=[], help='a mutant to add (its id)')
    s.add_argument('--write', action='store_true')
    s = sub.add_parser('run')
    s.add_argument('--dir', default=os.path.join(TMP, f'mut-{SEED}'))
    s.add_argument('--klc', default=default_klc())
    s.add_argument('--jobs', type=int, default=12)
    a = ap.parse_args()
    if a.cmd == 'run':
        if a.jobs > 12:
            sys.exit('at most 12 jobs')
        return runs(a)
    if a.cmd == 'gen':
        out = a.out or os.path.join(TMP, f'mut-{a.seed}')
        rows, stats = gen(a.seed, out, a.per)
        print(f'{len(rows)} mutants in {out}')
        for k, v in sorted(stats.items()):
            print(f'  {k}: {v}')
        sc = collections.Counter((r[1], r[2]) for r in rows)
        for (k, s_), v in sorted(sc.items()):
            print(f'    {k}.{s_}: {v}')
        return 0
    if getattr(a, 'jobs', 0) > 12:
        sys.exit('at most 12 jobs')
    if a.cmd == 'judge':
        judge(a)
        return 0
    if a.cmd == 'gate':
        return gate(a)
    return failtests(a)


if __name__ == '__main__':
    sys.exit(main())
