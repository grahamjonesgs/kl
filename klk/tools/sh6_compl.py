#!/usr/bin/env python3
"""SH6f3's completion sessions (SELF_HOSTING_PLAN.md section 72.5; SH6f3's review, kept as a gate).
Writes OUT/gen/*.log (and OUT/files/odd/, a directory with a non-UTF-8 file name) for
lspgold.py (its `compl` family; until h2 `sh6.py lsp --sessions OUT`). Self-contained: no form of sh6.py.

  targeted: klk/tools/compl-progs/d3a..d3d (generic traits, associated types, projections, library
            modules, closures) with snippets typed at their `//@` lines and at top level, in strings
            and comments, as LF, CRLF, no final newline, and with the modules open; positions on CRLF
            lines, mid-surrogate and past the end;
  unicode:  corpus programs with astral characters before the cursor, CRLF, or no final newline,
            completion after each `.`, at the end and after text typed at the end;
  big:      the same for corpus files of 20,000 bytes and over (compgen skips them): fewer;
  split:    valid documents with a closure's head split onto its own line (the closure probe runs on
            a text that differs from the document, which went through mono);
  odd:      `use ` beside a file named with the bytes ff fe (klc's lossy names), and other odd names.

usage: sh6_compl.py OUT [--every N] [--seed S]   (default every 10)"""
import argparse
import hashlib
import os
import random
import re
import shutil
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import sh6  # noqa: E402
import stages  # noqa: E402

REPO = sh6.REPO
PROGS = os.path.join(HERE, 'compl-progs')
C = 'textDocument/completion'

INNER_A = ['s.', 'u.', 'q.', 'p.', 'd.', 'dn.', 'up.', 'pr.', 'sh.', 'cl.', 'it.', 'ch.', 'o.', 'st.',
           's.de', 'p.na', 'q.items[0].', 's.items.', 'pr.a.', 'pr.b.', '(*dn).', '(&p).', '(p + p).',
           'Stack.', 'Plain.', 'Shape.', 'Named.', 'Loud.', 'Vol.', 'Big.', 'Up.', 'Pair.',
           '<Plain as Named>.', '<i64 as Named>.', '<Plain as Vol>.', '<Stack<i64> as Big>.', 'Shape.Line(1).',
           'takes(|z| z.', 'up.map(|z| z.', 'up.filter(|z| z.', 'let k = |w: Plain| w.', 'up.map(|z| { let y = z; y.',
           'up.map(|z| p.', 'up.map(|z| s.', 'up.map(|z| cl.', 'up.map(|z| it.', 'up.map(|z| ', 'takes(|z| ',
           'o.unwrap().', 'o.map(|v| v.', 'd.shout().', 'u.top().', 'q.top().', 's.total().', 'u.total().',
           'let z = "abc.', '// p.', '/* s. */', 'let c = \'.', 'match sh { Shape.', 'if let Shape.',
           'let w: Stack<', 'let w: Pair<i64, ', 'let w: box dyn ', 'let w: *const dyn Named', 'self.', 'Self.']
INNER_B = ['a.', 'c.', 'w.', 'wc.', 'm.', 'd.', 'shapes.', 'shapes.Mode.', 'shapes.Sq.', 'Sq.', 'Circle.',
           'Area.', 'Tag.', 'shapes.Area.', 'shapes.Tag.', 'Wrap.', '<Sq as Tag>.', '<Circle as shapes.Tag>.',
           'w.v.', 'w.get().', 'wc.v.', 'wc.get().', 'm == ', 'all(|q| q.', 'let f = |x: Sq| x.',
           'let f = |x: Wrap<Circle>| x.', 'shapes.Wrap { v: a }.', 'let z = "a.', '// a.']
TOP_A = ['fn g<T: Named + Vol>(t: T) { t.', 'fn g<T: Named + Vol>(t: T) { T.', 'fn g<T: Loud>(t: *const T) { t.',
         'fn g<T: Big>(t: T) where T: Named { t.', 'impl Plain { fn z(self) { self.', 'impl Plain { fn z(self) { Self.',
         'trait Zq: Named { fn z(self) { self.', 'trait Zq: Named { fn z(self) { Self.', 'impl<T> Stack<T> { fn z(self) { self.',
         'impl<T: Copy> Stack<T> { fn z(self) { self.top().', 'impl Named for Up { fn ', 'impl Named for Up {\n    ',
         'impl Loud for Shape {\n    ', 'impl Vol for Shape {\n    ', 'impl Iterator for Plain {\n    ',
         'impl Display for Up {\n    fn ', 'impl ', 'impl Named for ', 'impl<T> Named for Pair<T, ', 'fn g<T: ',
         'fn g<T: Named + ', 'fn g<T>(x: T) where T: ', 'struct Q<T: ', '#[derive(', '#[derive(Clone, ', '#[', '#[allow(',
         'use ', 'use cmp.', 'use cmp.{', 'use ops.{', 'trait Zz: ', 'trait Zz: Named + ', 'fn g(x: box dyn ',
         'fn g(x: *const dyn Named + ', 'fn g() -> <Plain as ', '/// doc. ', '// x.', '"str.']
TOP_B = ['use shapes.', 'use shapes.{', 'use shapes.{Area, ', 'use sha', 'impl shapes.', 'impl Area for ',
         'impl shapes.Area for Circle2 {\n    ', 'impl Tag for Wrap<Circle> {\n    ', 'impl<T: Area> Tag for Wrap<T> {\n    ',
         'fn g<T: shapes.', 'fn g<T: Area + ', 'fn g<T: Area + Tag>(t: T) { t.', 'fn g<T: Area + Tag>(t: T) { T.',
         'fn g(t: box dyn shapes.', 'impl Circle { fn z(self) { Self.', 'struct Circle2 { r: i64 }\nimpl Area for Circle2 {\n    fn ']

INNER_C = ['p.', 'w.', 'wi.', 'tu.', 'tu.1.', 'ar.', 'ar[0].', 'o.', 'r.', 'dy.', 'cl.', 'up.', 'm.', 'Plain.',
           'Wrap.', 'Conv.', 'Keyed.', '<Plain as Conv<i64>>.', '<Plain as Conv<bool>>.', '<Plain as Keyed>.',
           '<Wrap<Plain> as Keyed>.', 'p.conv().', 'p.key().', 'w.key().', 'up.map(|q| q.', 'up.map(|q| q.key().',
           'm.map(|k| k.', 'dy.map(|q| q.', 'r.map(|q| q.', 'o.map(|q| q.', 'let z: Plain = 3.into(); z.', 'Plain.from(1).',
           'w.v.', 'wi.v.', '(*dy).', 'm.next().unwrap().']
INNER_C1 = ['x.', 'x.unwrap().', 'x.unwrap().key().', 'it.', 'I.', 'I.Item.', 'it.map(|e| e.', 'it.map(|e| e.key().',
            'let y = |e: I.Item| e.', 'Self.']
INNER_C2 = ['t.', 'T.', 'f.', 'g.', 'f(t).', 'g(1).', 'T.Key.', 't.key().', 'let h = |k: T.Key| k.', 'each(1, |e| t.']
TOP_C = ['impl Conv<', 'impl Conv<str> for ', 'impl<T: Keyed> Conv<i64> for Wrap<T> {\n    ', 'impl Keyed for Up {\n    ',
         'impl Keyed for Up {\n    fn ', 'fn g<T: Conv<', 'fn g<T: Keyed<Key = ', 'fn g<T: Keyed>(t: T) where T.Key: ',
         'fn g<I: Iterator<Item = ', 'fn g<T: Keyed>(t: T) { t.key().', 'fn g(d: box dyn Iterator<Item = Plain>) { d.',
         'impl Wrap<Plain> { }\nfn z() { Wrap.']

INNER_D = ['w.', 'wi.', 'w.v.', 'Wrap.', 'w.m().', 'wi.n().', 'up.map(|z| ', 'Keyed.', 'Deep.']
D1 = ['k.', 'kk.', 'self.', 'self.v.', 'T.', 'T.Key.', 'Self.', 'let q = |z: T| z.', 'each(1, |e| k.']
D2 = ['k.', 'c.', 'c(k).', 'self.', 'T.', 'Self.', 'let q = |z: T| z.', 'let q = |z: T| { z.']
D3 = ['d.', 'it.', 'x.', 'x.unwrap().', 'D.', 'D.In.', 'D.In.Item.', 'let y: D.In.Item = x.unwrap(); y.', 'it.map(|e| e.']
D4 = ['s.', 't.', 'T.', 'T.Output.', 'let u: T.Output = s; u.', 'let f = |q: T.Output| q.']
TOP_D = ['impl<T: Copy> Wrap<T> where T: ', 'impl<T: Keyed> Keyed for Wrap<T> {\n    ', 'impl Deep for Plain {\n    ',
         'impl Deep for Plain {\n    type In = ', 'fn g<D: Deep>(d: D) where D.In: ', 'fn g<D: Deep>(d: D) where D.In.Item: Keyed { d.inner().next().unwrap().']

def stable(p, seed):
    """A number of the program's path in the checkout (lspgold.py's stable mode: which programs a
    set takes and their seeds don't move when a file is added; SELF_HOSTING_PLAN §81)."""
    return int(hashlib.sha256((os.path.relpath(p, REPO) + f' {seed}').encode()).hexdigest()[:8], 16)


ASTRAL = ['😀', '𝄞', '\U0001F600\U0001F601', 'é', '中文', '​']


def marker_session(g, uri, text, snips, rng, v, wrap=None, mk='    //@\n'):
    """Snippets typed at the `//@` line (inside main)."""
    at = text.index(mk)
    for sn in snips:
        for pre in ('', rng.choice(ASTRAL_PREFIXES)):
            line = '    ' + pre + sn
            new = text[:at] + line + text[at + len(mk) - 1:]
            if wrap:
                new = wrap(new)
            g.change(uri, new, v)
            v += 1
            cur = new.index(line) + len(line) if line in new else None
            if cur is None:
                continue
            g.at(C, uri, new, cur, batch_end=rng.random() < .5)
            # Mid-word: the cursor one back.
            if sn and sn[-1].isalpha():
                g.at(C, uri, new, cur - 1, batch_end=rng.random() < .5)
    return v


ASTRAL_PREFIXES = ['let e = "😀𝄞"; ', '/* 😀 */ ', 'let e = "中文é"; ', 'let e = "\U0001F600"; let f = "𝄞𝄞"; ']


def top_session(g, uri, text, snips, rng, v):
    starts = [0] + [m.end() for m in re.finditer(r'\n', text)]
    # Top-level line starts: those right after a line that is `}` or empty, or before `fn main`.
    tops = [s for s in starts if text.startswith('fn main', s) or text.startswith('struct', s)
            or text.startswith('trait', s) or text.startswith('impl', s) or s == len(text)]
    for sn in snips:
        s = rng.choice(tops)
        for sep in ('\n', 'zz\n'):
            new = text[:s] + sn + sep + text[s:]
            g.change(uri, new, v)
            v += 1
            g.at(C, uri, new, s + len(sn), batch_end=rng.random() < .5)
    return v


def targeted(out, seed):
    n = 0
    for prog, inner, top in (('d3a', INNER_A, TOP_A), ('d3b', INNER_B, TOP_B), ('d3c', INNER_C, TOP_C), ('d3d', INNER_D, TOP_D)):
        d = os.path.join(PROGS, prog)
        p = os.path.join(d, 'main.kl')
        text = open(p, encoding='utf-8').read()
        for variant in ('lf', 'crlf', 'noeol', 'lib-open'):
            g = sh6.Gen(seed + n)
            rng = g.rng
            uri = sh6.uri_of(p)
            g.init(rng.choice([None, 'klausscpu-linux', 'klausscpu-none']), False)
            mods = sorted(f for f in os.listdir(d) if f != 'main.kl')
            if variant == 'lib-open':
                for m in mods:
                    mp = os.path.join(d, m)
                    g.open(sh6.uri_of(mp), open(mp, encoding='utf-8').read())
            t0 = text
            wrap = None
            if variant == 'crlf':
                def wrap(x):
                    return x.replace('\r\n', '\n').replace('\n', '\r\n')
                t0 = wrap(text)
            g.open(uri, t0)
            v = 2
            v = marker_session(g, uri, text, inner, rng, v, wrap)
            if prog == 'd3d':
                for mk, sn in (('        //@1\n', D1), ('        //@2\n', D2), ('    //@3\n', D3), ('    //@4\n', D4)):
                    v = marker_session(g, uri, text, sn, rng, v, wrap, mk)
            if prog == 'd3c':
                v = marker_session(g, uri, text, INNER_C1, rng, v, wrap, '    //@1\n')
                v = marker_session(g, uri, text, INNER_C2, rng, v, wrap, '    //@2\n')
            v = top_session(g, uri, t0, top, rng, v)
            if variant == 'noeol':
                # The document ends at the cursor (no final newline), and past its end.
                for sn in inner[:20]:
                    at = text.index('    //@')
                    new = text[:at] + '    ' + sn
                    g.change(uri, new, v)
                    v += 1
                    g.at(C, uri, new, len(new))
                    g.msg(C, {'textDocument': {'uri': uri}, 'position': {'line': new.count('\n'), 'character': 999}})
                    g.msg(C, {'textDocument': {'uri': uri}, 'position': {'line': new.count('\n') + 3, 'character': 0}})
                g.change(uri, text.rstrip('\n'), v)
                v += 1
                g.at(C, uri, text.rstrip('\n'), len(text.rstrip('\n')))
            if variant == 'crlf':
                # Raw positions on CRLF lines: at the `\r`, past it, mid-surrogate.
                at = text.index('    //@')
                new = wrap(text[:at] + '    let e = "😀"; p.\n    s.' + text[at + len('    //@'):])
                g.change(uri, new, v)
                v += 1
                ln = new[:new.index('let e = "😀"; p.')].count('\n')
                for ch in (15, 16, 17, 18, 19, 20, 21, 22, 100):
                    g.msg(C, {'textDocument': {'uri': uri}, 'position': {'line': ln, 'character': ch}}, True, rng.random() < .5)
                for ch in (5, 6, 7):
                    g.msg(C, {'textDocument': {'uri': uri}, 'position': {'line': ln + 1, 'character': ch}}, True, rng.random() < .5)
            g.change(uri, t0, v)
            g.end()
            name = f'{n:05d}-review_{prog}_{variant}.log'
            open(os.path.join(out, name), 'wb').write(g.log())
            n += 1
    return n


DOT = re.compile(r'\.')


def unicode_corpus(out, base, every, seed, big=False, stable_mode=False):
    """Corpus programs, transformed: astral characters in a comment at the end of each line
    before a `.`, CRLF, no final newline; completion after the dots and at the end.
    `stable_mode` (lspgold.py): the programs, seeds and kinds by `stable`, not by index."""
    progs = sorted({p for p, _ in stages.corpus(REPO) + sh6.sh6_programs() if (20000 <= os.path.getsize(p) < 120000 if big else os.path.getsize(p) < 20000)})
    if stable_mode:
        # (Not the whole compiler's programs: lspgold.py's WHOLE_COMPILER.)
        progs = [p for p in progs if stable(p, seed) % every == 0 and os.path.relpath(p, REPO) not in ('klk/main.kl', 'klk/tools.kl')]
    else:
        progs = [p for i, p in enumerate(progs) if (i + seed) % every == 0]
    n = base
    for i, p in enumerate(progs):
        text = open(p, encoding='utf-8', errors='replace').read()
        h = stable(p, seed) // every if stable_mode else i
        g = sh6.Gen(h * 13 + seed)
        rng = g.rng
        uri = sh6.uri_of(p)
        g.init(rng.choice([None, 'klausscpu-linux', 'klausscpu-none']), False)
        kind = ('astral', 'crlf', 'noeol')[h % 3]
        if kind == 'astral':
            # An astral string at the start of each line with a `.` (a comment so it parses).
            lines = text.split('\n')
            t = '\n'.join(('/*' + rng.choice(ASTRAL) + '*/' + ln) if '.' in ln and not ln.lstrip().startswith('//') else ln for ln in lines)
        elif kind == 'crlf':
            t = text.replace('\r\n', '\n').replace('\n', '\r\n')
        else:
            t = text.rstrip('\n')
        g.open(uri, t)
        dots = [m.start() + 1 for m in DOT.finditer(t)]
        for o in dots[::max(1, len(dots) // 40)]:
            g.at(C, uri, t, o, batch_end=rng.random() < .5)
        g.at(C, uri, t, len(t))
        # Typing at the end: an expression after the last line.
        for sn in ['\nfn zz() { let q = 1; q.', '\nimpl ', '\nuse ', '\n#[derive(', '\nfn zz<T: ']:
            new = t + sn
            g.change(uri, new, 2 if stable_mode else 2 + n)
            g.at(C, uri, new, len(new))
        g.end()
        name = f'{n:05d}-uni{kind}{"-big" if big else ""}_' + os.path.relpath(p, REPO).replace('/', '_') + '.log'
        open(os.path.join(out, name), 'wb').write(g.log())
        n += 1
    return n




SPLIT_HEAD = re.compile(r'[(\[,]\s*(move\s+)?\|[^|\n]*\|[ \t]*(?=\S)')


def split_sessions(out, base, every, seed, stable_mode=False):
    """Closure probes on valid documents (SH6f3's review, splitgen.py). `stable_mode`: as
    unicode_corpus's."""
    progs = sorted({p for p, _ in stages.corpus(REPO) + sh6.sh6_programs() if os.path.getsize(p) < 60000})
    n = base
    for i, p in enumerate(progs):
        if stable_mode:
            if stable(p, seed) % every or os.path.relpath(p, REPO) in ('klk/main.kl', 'klk/tools.kl'):
                continue
            i = stable(p, seed) // every
        elif (i + seed) % every:
            continue
        text = open(p, encoding='utf-8', errors='replace').read()
        ms = [m for m in SPLIT_HEAD.finditer(text) if text[m.end()] not in '\n{']
        ms += [m for m in SPLIT_HEAD.finditer(text) if text[m.end()] == '{']
        if not ms:
            continue
        g = sh6.Gen(i + seed)
        uri = sh6.uri_of(p)
        g.init(g.rng.choice([None, 'klausscpu-linux', 'klausscpu-none']), False)
        g.open(uri, text)
        v = 2
        for m in ms[:6]:
            e = m.end()
            new = text[:e].rstrip(' \t') + ' \n' + text[e:]
            cur = len(text[:e].rstrip(' \t')) + 1
            g.change(uri, new, v)
            v += 1
            g.at(C, uri, new, cur, batch_end=g.rng.random() < .5)
            new2 = text[:e].rstrip(' \t') + ' zq\n' + text[e:]
            g.change(uri, new2, v)
            v += 1
            g.at(C, uri, new2, cur + 2, batch_end=g.rng.random() < .5)
        g.change(uri, text, v)
        g.end()
        open(os.path.join(out, f'{n:05d}-split_' + os.path.relpath(p, REPO).replace('/', '_') + '.log'), 'wb').write(g.log())
        n += 1
    return n


def odd_sessions(out, base, files):
    """`use ` in a directory with odd file names: the bytes ff fe (klc shows U+FFFD U+FFFD), a
    name with a line end, a directory called x.kl, a symlink, `%#?+`, an unsaved open document."""
    d = os.path.join(files, 'odd')
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    p = os.path.join(d, 'main.kl')
    open(p, 'w').write('fn main() {}\n')
    dbn = os.fsencode(d)
    for raw in (b'\xff\xfe.kl', b'a\xffb.kl', b'ok\xc3.kl', b'\xed\xa0\x80z.kl', b'\xf0\x9f\x98.kl', 'é.kl'.encode(), b'a\nb.kl', b'%x#y?z+.kl',
                b' .kl', b'..kl', b'x.kl.kl', b'D.KL'):
        open(os.path.join(dbn, raw), 'w').write('pub fn g() {}\n')
    os.mkdir(os.path.join(dbn, b'sub.kl'))
    os.symlink('main.kl', os.path.join(d, 'link.kl'))
    text = open(p).read()
    g = sh6.Gen(1)
    uri = sh6.uri_of(p)
    g.init(None, False)
    g.open(uri, text)
    g.open(sh6.uri_of(os.path.join(d, 'unsaved.kl')), 'pub fn g() {}\n')
    g.open('file://' + d + '/./dot.kl', 'pub fn g() {}\n')
    g.open('file://' + d + '//dbl.kl', 'pub fn g() {}\n')
    for i, sn in enumerate(['use ', 'use o', 'pub use ', 'use ok.', 'use ok.{', 'use x.kl.', 'use a']):
        new = sn + '\n' + text
        g.change(uri, new, i + 2)
        g.at(C, uri, new, len(sn))
    g.end()
    open(os.path.join(out, f'{base:05d}-odd_names.log'), 'wb').write(g.log())
    return base + 1


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('out')
    ap.add_argument('--every', type=int, default=10)
    ap.add_argument('--seed', type=int, default=5)
    a = ap.parse_args()
    out = os.path.join(os.path.abspath(a.out), 'gen')
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    n = targeted(out, a.seed)
    n = unicode_corpus(out, n, a.every, a.seed)
    n = unicode_corpus(out, n, a.every * 4, a.seed, big=True)
    n = split_sessions(out, n, a.every // 2, a.seed)
    n = odd_sessions(out, n, os.path.join(os.path.abspath(a.out), 'files'))
    print(f'{n} sessions in {out}')


if __name__ == '__main__':
    main()
