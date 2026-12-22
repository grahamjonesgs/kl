#!/usr/bin/env python3
"""R4a's parity harness (SELF_HOSTING_PLAN §120): the language server's answers about a module of
an open program, today's way (the module's own analysis) against the program's (the program's
analysis seen as the module: klk's prototype under `KLK_LSP_R4A=1`, lsp_server.kl `viewed`).

    r4a_parity.py --klc build/klc --out DIR [--klc-today K0/klc] [--jobs N] [--only SUBSTR] [--no-broken]
                  [--program P --module U... [--every N]]

For each multi-module program (the corpus's, as lspgold's multidoc family finds them, but every
module beside the program that it reaches, not three; and the multidoc stand-ins, MD_FILES), and
each of its modules U, one session: the program opened, then U, then requests about U:
  - hover, definition, implementation, references and prepareRename at every token;
  - completion at the end of every word and after every `.` and `::`-less `use ` (at most
    COMPL_MAX a module, evenly spread: each makes a probe, an analysis), signatureHelp after every
    `(` and `,` (at most SIG_MAX), rename of words (at most RENAME_MAX);
  - documentSymbol, semanticTokens/full, codeAction over the whole text (any, quickfix, refactor).
The same requests about the program's own file follow (a control: they must not move). Each
session is replayed (`klc lsp --replay`) twice, without and with `KLK_LSP_R4A=1`, and the answers
are compared by request id (with --klc-today, today's way is that build's answers, without the
variable: R4b's check of a build where the program's analysis answers by default; since R4b,
SELF_HOSTING_PLAN §123, the variable is gone and --klc-today is the only form). The broken variant (decision 9 (b)'s case) gives the program's file an
unknown name first, so its analysis stops early and the module falls back to its own analysis.

Writes DIR/results.json (every request: kind, module, class, both answers when they differ) and
prints the counts by class and kind. The classes:
  same        byte for byte
  order       the same items in another order
  view        the same but for how names are qualified (a module's items named `m.x` or `x`)
  richer      today's answer empty (null, [], no items), the program's not, or a superset
  poorer      the program's empty where today's isn't, or a subset
  location    both non-empty, and the places (URIs and ranges) differ otherwise
  other       both non-empty, differing otherwise (looked at by hand)
  error       an error reply on one side only, or a different error, or no reply
"""
import argparse
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sh6  # noqa: E402
import lspgold  # noqa: E402

REPO = sh6.REPO
COMPL_MAX = 40
SIG_MAX = 25
RENAME_MAX = 10
# Every Nth token for the requests at every token (--every; 1 for the corpus).
EVERY = 1
BROKEN = '\nfn r4a_extra() -> i64 {\n    r4a_nope\n}\n'
POS_EVERY = ['textDocument/hover', 'textDocument/definition', 'textDocument/implementation', 'textDocument/references', 'textDocument/prepareRename']


def beside(p):
    """The modules beside program `p` that it reaches through `use`s (transitively), sorted."""
    d = os.path.dirname(p)
    seen, todo = set(), [p]
    while todo:
        f = todo.pop()
        try:
            t = open(f, encoding='utf-8').read()
        except (OSError, UnicodeDecodeError):
            continue
        names = re.findall(r'^\s*(?:pub\s+)?use\s+([A-Za-z_]\w*)', t, re.M)
        names += re.findall(r'^\s*(?:pub\s+)?part\s+([A-Za-z_]\w*)\s*;', t, re.M)
        for u in names:
            q = os.path.join(d, u + '.kl')
            if os.path.isfile(q) and q != p and q not in seen and utf8(q):
                seen.add(q)
                todo.append(q)
    return sorted(seen)


def utf8(p):
    """Is file `p` UTF-8 (a test of invalid UTF-8 is not a module to ask about)?"""
    try:
        open(p, encoding='utf-8').read()
        return True
    except (OSError, UnicodeDecodeError):
        return False


def corpus():
    """[(name, program path, [module paths])]: the corpus's multi-module programs."""
    out = []
    for rel, p, _ in sh6.md_programs(lspgold.gen_programs()):
        mods = beside(p)
        if mods:
            out.append((rel, p, mods))
    return out


def fixtures(root):
    """The multidoc stand-ins (sh6.MD_FILES: main.kl and tools.kl share most of their modules),
    written under `root`."""
    d = os.path.join(root, 'md')
    os.makedirs(d, exist_ok=True)
    for n, t in sh6.MD_FILES.items():
        open(os.path.join(d, n), 'w').write(t)
    out = []
    for prog in ('main.kl', 'tools.kl'):
        p = os.path.join(d, prog)
        out.append(('fixture md ' + prog, p, beside(p)))
    # Decision 9 (b)'s shapes (sh6.py md_fallback_sessions, SELF_HOSTING_PLAN §92.8, §92.10): m1.kl
    # clean up to its borrow error, m2.kl using it, main.kl clean or with each earlier-phase
    # error; a module's own ownership error (FB_CELL) with the program clean or not; a generic
    # module's instance error made by the program (FB_FILL).
    shapes = [('fb clean', {'main.kl': sh6.FB_MAIN, 'm1.kl': sh6.FB_BORROW, 'm2.kl': sh6.FB_M2})]
    for what, t in sh6.FB_ERRORS:
        shapes.append(('fb ' + what, {'main.kl': t, 'm1.kl': sh6.FB_BORROW, 'm2.kl': sh6.FB_M2}))
    shapes.append(('fb cell', {'main.kl': sh6.FB_CMAIN, 'm1.kl': sh6.FB_CELL, 'cx.kl': sh6.FB_CX}))
    shapes.append(('fb cell broken', {'main.kl': sh6.FB_CBROKEN, 'm1.kl': sh6.FB_CELL}))
    shapes.append(('fb fill', {'main.kl': sh6.FB_AMAIN, 'aa.kl': sh6.FB_FILL}))
    shapes.append(('fb raw', {'main.kl': sh6.FB_CMAIN.replace('m1.twice();', 'm1.hold();'), 'm1.kl': sh6.FB_RAW}))
    for name, files in shapes:
        fd = os.path.join(root, re.sub(r'\W+', '_', name))
        os.makedirs(fd, exist_ok=True)
        for n, t in files.items():
            open(os.path.join(fd, n), 'w').write(t)
        p = os.path.join(fd, 'main.kl')
        out.append(('fixture ' + name, p, beside(p) + [os.path.join(fd, n) for n in files if n != 'main.kl' and os.path.join(fd, n) not in beside(p)]))
    return out


class Session:
    def __init__(self):
        self.ev = []
        self.id = 0
        self.meta = {}

    def msg(self, method, params, request=True):
        m = {'jsonrpc': '2.0', 'method': method, 'params': params}
        if request:
            self.id += 1
            m['id'] = self.id
        self.ev.append(('>', m))
        self.ev.append(('p',))
        return self.id

    def req(self, kind, who, method, params, where=None):
        i = self.msg(method, params)
        self.meta[i] = {'kind': kind, 'who': who, 'where': where}


def words(text):
    return [(o, t) for o, t in sh6.tokens(text) if re.match(r'[A-Za-z_]\w*$', t)]


def spread(xs, n):
    if len(xs) <= n:
        return xs
    step = len(xs) / n
    return [xs[int(i * step)] for i in range(n)]


def requests(s, who, uri, text, full):
    """The requests about one document (`full`: every kind; else the cheap ones)."""
    td = {'uri': uri}
    toks = sh6.tokens(text)
    for o, t in toks[::EVERY]:
        for m in POS_EVERY if full else POS_EVERY[:2]:
            p = {'textDocument': td, 'position': sh6.pos(text, o)}
            if m.endswith('references'):
                p['context'] = {'includeDeclaration': True}
            s.req(m.split('/')[-1], who, m, p, [o, t])
    if not full:
        return
    compl = []
    for i, (o, t) in enumerate(toks):
        if re.match(r'[A-Za-z_]\w*$', t):
            compl.append((o + len(t), t))
        elif t == '.':
            compl.append((o + 1, t))
    for o, t in spread(compl, COMPL_MAX):
        s.req('completion', who, 'textDocument/completion', {'textDocument': td, 'position': sh6.pos(text, o)}, [o, t])
    sig = [(o + 1, t) for o, t in toks if t in ('(', ',')]
    for o, t in spread(sig, SIG_MAX):
        s.req('signatureHelp', who, 'textDocument/signatureHelp', {'textDocument': td, 'position': sh6.pos(text, o)}, [o, t])
    for o, t in spread([w for w in words(text) if w[1] not in sh6.KEYWORDS], RENAME_MAX):
        s.req('rename', who, 'textDocument/rename', {'textDocument': td, 'position': sh6.pos(text, o), 'newName': t + '_r4'}, [o, t])
    s.req('documentSymbol', who, 'textDocument/documentSymbol', {'textDocument': td})
    s.req('semanticTokens', who, 'textDocument/semanticTokens/full', {'textDocument': td})
    whole = {'start': {'line': 0, 'character': 0}, 'end': sh6.pos(text, len(text))}
    for only in (None, ['quickfix'], ['refactor']):
        ctx = {'diagnostics': []}
        if only:
            ctx['only'] = only
        s.req('codeAction', who, 'textDocument/codeAction', {'textDocument': td, 'range': whole, 'context': ctx})
    # (A code action at each word, a tenth of them: the refactors offered at a place.)
    for o, t in spread(words(text), 12):
        s.req('codeAction@', who, 'textDocument/codeAction', {'textDocument': td, 'range': {'start': sh6.pos(text, o), 'end': sh6.pos(text, o + len(t))}, 'context': {'diagnostics': []}}, [o, t])


def session(prog, mod, broken):
    """The session of module `mod` of program `prog` (paths)."""
    s = Session()
    s.msg('initialize', {'processId': None, 'rootUri': None, 'capabilities': {}})
    s.msg('initialized', {}, False)
    ptext = open(prog, encoding='utf-8').read()
    if broken:
        ptext += BROKEN
    mtext = open(mod, encoding='utf-8').read()
    puri, muri = sh6.uri_of(prog), sh6.uri_of(mod)
    s.msg('textDocument/didOpen', {'textDocument': {'uri': puri, 'languageId': 'kl', 'version': 1, 'text': ptext}}, False)
    s.msg('textDocument/didOpen', {'textDocument': {'uri': muri, 'languageId': 'kl', 'version': 1, 'text': mtext}}, False)
    requests(s, 'module', muri, mtext, not broken)
    requests(s, 'program', puri, ptext, False)
    s.msg('shutdown', None)
    s.msg('exit', None, False)
    return s


def replay(klc, logf, env, tmp):
    t0 = os.times()
    r = subprocess.run(['/usr/bin/time', '-f', '%M', klc, 'lsp', '--replay', logf], capture_output=True, env=env, cwd=tmp, timeout=3600)
    t1 = os.times()
    msgs, _ = sh6.split_frames(r.stdout)
    out = {}
    for m in msgs:
        try:
            j = json.loads(m)
        except ValueError:
            continue
        if 'id' in j and ('result' in j or 'error' in j):
            out[j['id']] = j
    err = r.stderr.decode('utf-8', 'replace')
    peak = err.strip().splitlines()[-1] if err.strip() else ''
    return out, r.returncode, err, (t1.children_user + t1.children_system) - (t0.children_user + t0.children_system), peak


def empty(r):
    if r is None:
        return True
    if isinstance(r, list):
        return len(r) == 0
    if isinstance(r, dict):
        if 'items' in r:
            return len(r['items']) == 0
        if 'changes' in r:
            return len(r['changes']) == 0
        if 'documentChanges' in r:
            return len(r['documentChanges']) == 0
        if 'signatures' in r:
            return len(r['signatures']) == 0
        if 'data' in r:
            return len(r['data']) == 0
    return False


def unqualify(x, mods):
    """`x` (JSON) with each string's `m.` qualifiers taken out, for the modules `mods`, as
    text."""
    rx = re.compile(r'\b(?:' + '|'.join(re.escape(m) for m in mods) + r')\.(?=[A-Za-z_])') if mods else None

    def walk(v):
        if isinstance(v, str):
            return rx.sub('', v) if rx else v
        if isinstance(v, list):
            return [walk(y) for y in v]
        if isinstance(v, dict):
            return {k: walk(y) for k, y in v.items()}
        return v
    return json.dumps(walk(x), sort_keys=True)


def hover_text(r, mods):
    if isinstance(r, dict) and isinstance(r.get('contents'), dict):
        return json.loads(unqualify(r['contents'].get('value', ''), mods))
    return None


def sans_offsets(r):
    """A signature help's answer without its parameters' label offsets (a qualified name shifts
    them)."""
    if isinstance(r, dict) and 'signatures' in r:
        r = json.loads(json.dumps(r))
        for sg in r['signatures']:
            for p in sg.get('parameters', []):
                if isinstance(p.get('label'), list):
                    p['label'] = None
    return r


def places(r):
    """The (uri, range) places of an answer, or None if it has none."""
    out = set()

    def walk(x):
        if isinstance(x, dict):
            if 'uri' in x and 'range' in x:
                out.add((x['uri'], json.dumps(x['range'], sort_keys=True)))
            if 'changes' in x and isinstance(x['changes'], dict):
                for u, es in x['changes'].items():
                    for e in es:
                        out.add((u, json.dumps(e.get('range'), sort_keys=True) + e.get('newText', '')))
            for v in x.values():
                walk(v)
        elif isinstance(x, list):
            for v in x:
                walk(v)
    walk(r)
    return out


def items(r):
    if isinstance(r, dict) and 'items' in r:
        return set(json.dumps(i, sort_keys=True) for i in r['items'])
    if isinstance(r, list):
        return set(json.dumps(i, sort_keys=True) for i in r)
    return None


def sans_ranges(r):
    """An outline (documentSymbol's reply) without its symbols' `range`s (R4b's decision 7 gives
    them the item's whole text; `selectionRange` kept)."""
    if isinstance(r, dict):
        return {k: sans_ranges(v) for k, v in r.items() if k != 'range'}
    if isinstance(r, list):
        return [sans_ranges(v) for v in r]
    return r


def classify(a, b, mods, kind=''):
    """`a` today's reply, `b` the program's (whole JSON-RPC messages or None). `kind`: the
    request's (documentSymbol's replies differing in their ranges alone are `range`)."""
    if a == b:
        return 'same'
    if kind == 'documentSymbol' and a is not None and b is not None and 'result' in a and 'result' in b:
        if sans_ranges(a['result']) == sans_ranges(b['result']):
            return 'range'
        if unqualify(sans_ranges(a['result']), mods) == unqualify(sans_ranges(b['result']), mods):
            return 'range+view'
    if a is not None and b is not None and 'error' in a and 'error' in b and unqualify(a['error'], mods) == unqualify(b['error'], mods):
        return 'view'
    if a is None or b is None or 'error' in a or 'error' in b:
        return 'error'
    ra, rb = a['result'], b['result']
    if unqualify(sans_offsets(ra), mods) == unqualify(sans_offsets(rb), mods):
        return 'view'
    # (A hover's text: one a part of the other, after the qualifiers: a note more or less.)
    ta, tb = hover_text(ra, mods), hover_text(rb, mods)
    if ta is not None and tb is not None and ta != tb:
        if tb in ta:
            return 'poorer'
        if ta in tb:
            return 'richer'
    ea, eb = empty(ra), empty(rb)
    if ea and not eb:
        return 'richer'
    if eb and not ea:
        return 'poorer'
    if isinstance(ra, list) and isinstance(rb, list) and sorted(json.dumps(x, sort_keys=True) for x in ra) == sorted(json.dumps(x, sort_keys=True) for x in rb):
        return 'order'
    pa, pb = places(ra), places(rb)
    if pa or pb:
        if pa != pb:
            if pb < pa:
                return 'poorer'
            if pa < pb:
                return 'richer'
            return 'location'
    ia, ib = items(ra), items(rb)
    if ia is not None and ib is not None and ia != ib:
        ua = set(unqualify(json.loads(x), mods) for x in ia)
        ub = set(unqualify(json.loads(x), mods) for x in ib)
        if ua == ub:
            return 'view'
        if ub < ua:
            return 'poorer'
        if ua < ub:
            return 'richer'
    return 'other'


def run_one(a, name, prog, mod, broken, tmp):
    s = session(prog, mod, broken)
    key = re.sub(r'[^A-Za-z0-9_.-]+', '_', name + '__' + os.path.basename(mod) + ('__broken' if broken else ''))
    logf = os.path.join(tmp, key + '.log')
    open(logf, 'wb').write(sh6.log_bytes([('name repo ' + REPO,)] + s.ev))
    env = sh6.env_of(None, tmp)
    env.pop('KLK_LSP_R4A', None)
    env['TMPDIR'] = os.environ.get('TMPDIR', '/tmp')
    today = replay(a.klc_today or a.klc, logf, env, tmp)
    env2 = dict(env)
    if not a.klc_today:
        env2['KLK_LSP_R4A'] = '1'
    prog_way = replay(a.klc, logf, env2, tmp)
    mods = [os.path.basename(m)[:-3] for m in beside(prog)]
    rows = []
    for i, meta in sorted(s.meta.items()):
        x, y = today[0].get(i), prog_way[0].get(i)
        c = classify(x, y, mods, meta.get('kind', ''))
        row = dict(meta, id=i, cls=c)
        if c != 'same':
            row['today'] = x
            row['program'] = y
        rows.append(row)
    return {'name': name, 'module': os.path.relpath(mod, REPO) if mod.startswith(REPO) else os.path.basename(mod), 'broken': broken, 'log': logf,
            'status': [today[1], prog_way[1]], 'cpu': [today[3], prog_way[3]], 'peak_kb': [today[4], prog_way[4]],
            'stderr': [today[2][-2000:], prog_way[2][-2000:]], 'rows': rows}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--klc', required=True, help="the program's way: this klc under KLK_LSP_R4A=1 (or as it is, with --klc-today)")
    ap.add_argument('--klc-today', default=None, help="today's way from this klc (a base build; R4b's check), else --klc without the variable")
    ap.add_argument('--out', required=True)
    ap.add_argument('--jobs', type=int, default=8)
    ap.add_argument('--only', default='')
    ap.add_argument('--no-broken', action='store_true')
    ap.add_argument('--program', default=None, help='this program and --module alone (klk\'s own, say), not the corpus')
    ap.add_argument('--module', action='append', default=[])
    ap.add_argument('--every', type=int, default=1, help='every Nth token only (a large module)')
    a = ap.parse_args()
    global EVERY
    EVERY = a.every
    a.klc = os.path.abspath(a.klc)
    a.klc_today = os.path.abspath(a.klc_today) if a.klc_today else None
    os.makedirs(a.out, exist_ok=True)
    tmp = os.path.join(os.path.abspath(a.out), 'work')
    os.makedirs(tmp, exist_ok=True)
    if a.program:
        progs = [('program ' + os.path.relpath(os.path.abspath(a.program), REPO), os.path.abspath(a.program), [os.path.abspath(m) for m in a.module])]
    else:
        progs = corpus() + fixtures(tmp)
    jobs = []
    for name, p, mods in progs:
        if a.only and a.only not in name:
            continue
        for m in mods:
            jobs.append((name, p, m, False))
            if not a.no_broken:
                jobs.append((name, p, m, True))
    print(f'r4a_parity: {len(progs)} programs, {len(jobs)} sessions', file=sys.stderr)
    res = []
    with concurrent.futures.ThreadPoolExecutor(a.jobs) as ex:
        futs = [ex.submit(run_one, a, *j, tmp) for j in jobs]
        for f, j in zip(futs, jobs):
            try:
                res.append(f.result())
            except Exception as e:  # (A harness failure: reported, the rest kept.)
                print(f'r4a_parity: harness failure in {j[0]} {j[2]}: {e!r}', file=sys.stderr)
    res.sort(key=lambda r: (r['name'], r['module'], r['broken']))
    json.dump(res, open(os.path.join(a.out, 'results.json'), 'w'), indent=1)
    # The counts: (variant, who, kind) by class.
    counts = {}
    for r in res:
        for row in r['rows']:
            k = ('broken' if r['broken'] else 'clean', row['who'], row['kind'])
            counts.setdefault(k, {}).setdefault(row['cls'], 0)
            counts[k][row['cls']] += 1
    classes = ['same', 'order', 'view', 'richer', 'poorer', 'location', 'other', 'error', 'range', 'range+view']
    print('variant who kind ' + ' '.join(classes))
    for k in sorted(counts):
        print(' '.join(k), ' '.join(str(counts[k].get(c, 0)) for c in classes))
    bad = [r for r in res if r['status'] != [0, 0]]
    for r in bad:
        print('status', r['status'], r['name'], r['module'], r['broken'])


if __name__ == '__main__':
    main()
