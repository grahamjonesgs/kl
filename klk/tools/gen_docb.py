#!/usr/bin/env python3
"""Generates klk/docb.kl's data (SH6d): src/doc_builtins.rs's GROUPS and
BUILTINS, the logo (editors/vscode/images/icon.png, base64 as doc_html.rs's
`base64` makes it) and klk/dochtml_data.kl (doc_html.rs's PAGE, SCRIPT,
BASE_CSS and DOC_CSS). The hand-written part of docb is klk/tools/docb_head.kl,
copied in. `gen_docb.py` writes; `gen_docb.py --check` regenerates and
compares with the committed files."""
import os, re, sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def rd(p):
    return open(os.path.join(REPO, p), encoding='utf-8').read()


class Lex:
    """Rust's string literals, exactly, and the tokens around them."""
    def __init__(self, s):
        self.s, self.i = s, 0

    def skip(self):
        s = self.s
        while self.i < len(s):
            if s[self.i].isspace():
                self.i += 1
            elif s.startswith('//', self.i):
                while self.i < len(s) and s[self.i] != '\n':
                    self.i += 1
            elif s.startswith('/*', self.i):
                self.i = s.index('*/', self.i) + 2
            else:
                break

    def string(self):
        """The string literal at i (after skip), as text."""
        s = self.s
        m = re.compile(r'r(#*)"').match(s, self.i)
        if m:
            end = '"' + m.group(1)
            j = s.index(end, m.end())
            self.i = j + len(end)
            return s[m.end():j]
        assert s[self.i] == '"', s[self.i:self.i + 40]
        self.i += 1
        out = []
        while s[self.i] != '"':
            c = s[self.i]
            if c == '\\':
                d = s[self.i + 1]
                if d == '\n':  # a continuation: the line end and the next line's white space go
                    self.i += 2
                    while s[self.i] in ' \t\n\r':
                        self.i += 1
                    continue
                esc = {'n': '\n', 't': '\t', 'r': '\r', '0': '\0', '\\': '\\', '"': '"', "'": "'"}
                if d in esc:
                    out.append(esc[d])
                    self.i += 2
                    continue
                raise SystemExit(f'unhandled escape \\{d}')
            out.append(c)
            self.i += 1
        self.i += 1
        return ''.join(out)

    def expect(self, t):
        self.skip()
        assert self.s.startswith(t, self.i), (t, self.s[self.i:self.i + 40])
        self.i += len(t)

    def peek(self, t):
        self.skip()
        return self.s.startswith(t, self.i)

    def ident(self):
        self.skip()
        m = re.compile(r'[A-Za-z_][A-Za-z_0-9]*').match(self.s, self.i)
        self.i = m.end()
        return m.group(0)

    def str_(self):
        self.skip()
        return self.string()


def kl(s):
    """A Kl string literal of `s` (UTF-8 bytes; non-ASCII as \\xNN)."""
    o = ['"']
    for b in s.encode('utf-8'):
        c = chr(b)
        if c == '"':
            o.append('\\"')
        elif c == '\\':
            o.append('\\\\')
        elif c == '\n':
            o.append('\\n')
        elif c == '\t':
            o.append('\\t')
        elif c == '\r':
            o.append('\\r')
        elif b < 32 or b >= 127:
            o.append('\\x%02x' % b)
        else:
            o.append(c)
    o.append('"')
    return ''.join(o)


def parse_builtins():
    lx = Lex(rd('src/doc_builtins.rs'))
    lx.i = lx.s.index('pub const GROUPS')
    lx.i = lx.s.index('= &[', lx.i) + 4
    groups = []
    while not lx.peek(']'):
        lx.expect('(')
        t = [lx.str_()]
        for _ in range(2):
            lx.expect(',')
            t.append(lx.str_())
        lx.skip()
        if lx.peek(','):
            lx.expect(',')
        lx.expect(')')
        lx.skip()
        if lx.peek(','):
            lx.expect(',')
        groups.append(t)
    lx.i = lx.s.index('pub const BUILTINS', lx.i)
    lx.i = lx.s.index('= &[', lx.i) + 4
    bs = []
    while not lx.peek(']'):
        assert lx.ident() == 'Builtin'
        lx.expect('{')
        b = {}
        while not lx.peek('}'):
            k = lx.ident()
            lx.expect(':')
            if k == 'names':
                lx.expect('&[')
                ns = []
                while not lx.peek(']'):
                    ns.append(lx.str_())
                    if lx.peek(','):
                        lx.expect(',')
                lx.expect(']')
                b[k] = ns
            else:
                b[k] = lx.str_()
            if lx.peek(','):
                lx.expect(',')
        lx.expect('}')
        if lx.peek(','):
            lx.expect(',')
        assert set(b) == {'group', 'id', 'names', 'sig', 'doc'}, b
        bs.append(b)
    return groups, bs


def base64(b):
    T = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    out = []
    for i in range(0, len(b), 3):
        c = b[i:i + 3]
        n = c[0] << 16 | (c[1] if len(c) > 1 else 0) << 8 | (c[2] if len(c) > 2 else 0)
        out.append(chr(T[(n >> 18) & 63]))
        out.append(chr(T[(n >> 12) & 63]))
        out.append(chr(T[(n >> 6) & 63]) if len(c) > 1 else '=')
        out.append(chr(T[n & 63]) if len(c) > 2 else '=')
    return ''.join(out)


def make_docb():
    groups, bs = parse_builtins()
    maxn = max(len(b['names']) for b in bs)
    out = [rd('klk/tools/docb_head.kl').rstrip('\n'), '',
           '// ---- generated by klk/tools/gen_docb.py from src/doc_builtins.rs: don\'t edit below ----', '',
           f'pub let NGROUPS: i64 = {len(groups)};',
           f'pub let NBUILTINS: i64 = {len(bs)};',
           f'pub let MAX_NAMES: i64 = {maxn};', '']
    out.append(f'pub let GROUPS: [{len(groups)}]Group = [')
    for g in groups:
        out.append(f'    Group {{ id: {kl(g[0])}, title: {kl(g[1])}, intro: {kl(g[2])} }},')
    out.append('];')
    out.append('')
    out.append(f'pub let BUILTINS: [{len(bs)}]Builtin = [')
    for b in bs:
        ns = b['names'] + [''] * (maxn - len(b['names']))
        out.append(f'    Builtin {{ group: {kl(b["group"])}, id: {kl(b["id"])}, nnames: {len(b["names"])}, names: [{", ".join(kl(n) for n in ns)}], sig: {kl(b["sig"])}, doc: {kl(b["doc"])} }},')
    out.append('];')
    out.append('')
    logo = open(os.path.join(REPO, 'editors/vscode/images/icon.png'), 'rb').read()
    out.append('/// editors/vscode/images/icon.png, base64 (doc_html.rs\'s `base64` of it).')
    out.append(f'pub let LOGO_B64: str = {kl(base64(logo))};')
    return '\n'.join(out) + '\n'


def make_data():
    lx = Lex(rd('src/doc_html.rs'))
    out = ["//! doc_html.rs's constant texts (PAGE, SCRIPT, BASE_CSS, DOC_CSS) for `klc doc`'s pages, made by",
           "//! klk/tools/gen_docb.py; generated, don't edit. Stage: tools (doc), data. Used by dochtml.kl.", '']
    for name in ('PAGE', 'SCRIPT', 'BASE_CSS', 'DOC_CSS'):
        lx.i = lx.s.index(f'const {name}: &str = ')
        lx.i = lx.s.index('=', lx.i) + 1
        out.append(f'pub let {name}: str = {kl(lx.str_())};')
        out.append('')
    return '\n'.join(out)


def main():
    if not os.path.exists(os.path.join(REPO, 'src/doc_builtins.rs')):
        # (h2, SELF_HOSTING_PLAN §81: with src/*.rs gone the generated files are the master copies.)
        print('gen_docb.py: no src/doc_builtins.rs (src/*.rs is gone since h2): klk/docb.kl (below its '
              'generated line) and klk/dochtml_data.kl are the master copies now; edit them', file=sys.stderr)
        sys.exit(0 if '--check' in sys.argv else 2)
    files = {'klk/docb.kl': make_docb(), 'klk/dochtml_data.kl': make_data()}
    bad = 0
    for p, t in files.items():
        path = os.path.join(REPO, p)
        if '--check' in sys.argv:
            if not os.path.exists(path) or open(path, encoding='utf-8').read() != t:
                print('stale:', p)
                bad = 1
        else:
            open(path, 'w', encoding='utf-8').write(t)
    sys.exit(bad)


main()
