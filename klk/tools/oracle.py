#!/usr/bin/env python3
"""The oracle harness of klk's front end (self-hosting SH1).

Runs klc's hidden `klc dump-ast` and `klk dump-ast` on the same inputs and
compares their output and exit status byte for byte:

- forms: `tokens` (--tokens), `ast` (one file), `modules` (--modules
  --digest-builtin, the loader);
- the corpus: every .kl under tests/, lib/ and examples/; every ```kl block
  of docs/guide; the review probes (~/.cache/kl-*review*/probes); the Kl
  sources in klc's unit tests (string literals in src/); generated edge files;
  and a mutation corpus (deletions, truncations and swaps of tokens of a
  seeded sample of files), regenerated from a fixed seed on every run;
- the loader form runs on the programs cmp.py builds, and on a slice of them
  under KLC_NO_I_LIBS=1 and KLC_NO_J_LIBS=1;
- a coverage report: every message site of src/lexer.rs and src/parser.rs
  that no run made klc emit, less those klk/tools/unreachable.txt lists with
  a reason.

Exit 0 iff no input differs (and, with --coverage-exit, every site is reached
or listed).
"""
import argparse, concurrent.futures as cf, glob, os, random, re, resource, subprocess, sys, time

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SEED = 20261208


def limit(stack_mb):
    def f():
        resource.setrlimit(resource.RLIMIT_AS, (8 << 30, 8 << 30))
        if stack_mb:
            resource.setrlimit(resource.RLIMIT_STACK, (stack_mb << 20, stack_mb << 20))
    return f


def run(cmd, env, stack_mb=0, timeout=60):
    t = time.time()
    try:
        p = subprocess.run(cmd, cwd=REPO, env=env, capture_output=True, timeout=timeout, preexec_fn=limit(stack_mb))
        return p.returncode, p.stdout, p.stderr, time.time() - t
    except subprocess.TimeoutExpired:
        return 'timeout', b'', b'', time.time() - t


def rel(p):
    a = os.path.abspath(p)
    return os.path.relpath(a, REPO) if a.startswith(REPO + os.sep) else a


# ---- the corpus ----------------------------------------------------------------

def repo_files():
    out = []
    for pat in ['tests/**/*.kl', 'lib/*.kl', 'examples/**/*.kl']:
        out += glob.glob(os.path.join(REPO, pat), recursive=True)
    return sorted(set(rel(p) for p in out))


def guide_blocks(dest):
    """Every ```kl block of the guide, as cmp's extract.py writes them (its
    `// flags:` and `// targets:` lines), not only those with `fn main`."""
    os.makedirs(dest, exist_ok=True)
    out = []
    for md in sorted(glob.glob(os.path.join(REPO, 'docs/guide/*.md'))):
        lines = open(md).read().split('\n')
        name = os.path.basename(md)[:-3]
        i = 0
        while i < len(lines):
            if lines[i].startswith('```kl'):
                info = lines[i][5:].strip()
                start = i + 1
                j = start
                while j < len(lines) and lines[j] != '```':
                    j += 1
                body = '\n'.join(lines[start:j]) + '\n'
                fl = re.search(r'flags="([^"]*)"', info)
                hdr = f'// flags: {fl.group(1)}\n' if fl else ''
                tg = re.search(r'targets=(\S+)', info)
                if tg:
                    hdr += f'// targets: {tg.group(1).replace(",", " ")}\n'
                suffix = '_fail' if 'fail' in info.split() else ''
                p = os.path.join(dest, f'{name}_{start}{suffix}.kl')
                open(p, 'w').write(hdr + body)
                out.append(p)
                i = j
            i += 1
    return out


def rust_string(s):
    """A Rust string literal's text (normal: escapes and line continuations)."""
    out = []
    i = 0
    while i < len(s):
        c = s[i]
        if c == '\\' and i + 1 < len(s):
            n = s[i + 1]
            if n == '\n':
                i += 2
                while i < len(s) and s[i] in ' \t\n\r':
                    i += 1
                continue
            m = {'n': '\n', 't': '\t', 'r': '\r', '0': '\0', '\\': '\\', '"': '"', "'": "'"}
            if n in m:
                out.append(m[n])
                i += 2
                continue
            if n == 'x':
                out.append(chr(int(s[i + 2:i + 4], 16)))
                i += 4
                continue
            if n == 'u':
                j = s.index('}', i)
                out.append(chr(int(s[i + 3:j], 16)))
                i = j + 1
                continue
        out.append(c)
        i += 1
    return ''.join(out)


def unit_sources(dest):
    """The Kl programs in klc's unit tests: string literals in src/ that look
    like Kl items (MINOR 7 of the design review)."""
    os.makedirs(dest, exist_ok=True)
    out = []
    seen = set()
    lit = re.compile(r'r(#*)"(.*?)"\1|"((?:[^"\\]|\\.)*)"', re.S)
    item = re.compile(r'(^|\n|\{|;)\s*(pub\s+)?(fn|struct|enum|impl|trait|use|let|var|device)\b')
    for rs in sorted(glob.glob(os.path.join(REPO, 'src/**/*.rs'), recursive=True)):
        text = open(rs).read()
        k = text.find('#[cfg(test)]')
        if not rs.endswith('_tests.rs'):
            if k < 0:
                continue
            text = text[k:]
        for m in lit.finditer(text):
            s = m.group(2) if m.group(2) is not None else rust_string(m.group(3))
            if len(s) < 8 or not item.search(s) or s in seen:
                continue
            seen.add(s)
            p = os.path.join(dest, f'{os.path.basename(rs)[:-3]}_{len(out):05d}.kl')
            open(p, 'w', encoding='utf-8', errors='surrogateescape').write(s)
            out.append(p)
    return out


def review_probes():
    out = []
    for p in glob.glob(os.path.expanduser('~/.cache/kl-*review*/probes/**/*.kl'), recursive=True):
        out.append(p)
    return sorted(out)


def edge_files(dest):
    """Inputs aimed at what the rest of the corpus doesn't reach (klk/tools/edge.py)."""
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    sys.dont_write_bytecode = True
    import edge
    return edge.write_all(dest)


def program_files(guide):
    """The programs cmp.py builds: .kl files, and main.kl of directories."""
    out = []
    for d in ['tests/run', 'tests/hw', 'examples', 'tests/fail', 'tests/debug', 'tests/klctest', 'tests/checked', 'tests/doc', 'tests/doc/sample', 'tests/lsp', 'tests/shim']:
        p = os.path.join(REPO, d)
        if not os.path.isdir(p):
            continue
        for e in sorted(os.listdir(p)):
            q = os.path.join(p, e)
            if os.path.isdir(q):
                if os.path.exists(os.path.join(q, 'main.kl')):
                    out.append(rel(os.path.join(q, 'main.kl')))
            elif e.endswith('.kl'):
                out.append(rel(q))
    return out + guide


TOKRE = re.compile(rb'^tok Token \{ tok: (.*), span: Span \{ lo: (\d+), hi: (\d+) \} \}$')


def mutants(klc, sample, dest, per_file, rng):
    """Deletions of one token, truncations after one, swaps of two neighbours
    (the design review's MAJOR 1), from klc's token spans."""
    os.makedirs(dest, exist_ok=True)
    out = []
    for f in sample:
        code, so, _, _ = run([klc, 'dump-ast', '--tokens', f], os.environ.copy())
        if code != 0:
            continue
        spans = []
        for line in so.split(b'\n'):
            m = TOKRE.match(line)
            if m and m.group(1) != b'Eof':
                spans.append((int(m.group(2)), int(m.group(3))))
        if len(spans) < 2:
            continue
        data = open(os.path.join(REPO, f) if not os.path.isabs(f) else f, 'rb').read()
        base = re.sub(r'[^A-Za-z0-9_]', '_', f)[-60:]
        for k in range(per_file):
            i = rng.randrange(len(spans) - 1)
            kind = k % 3
            (a, b), (c, d) = spans[i], spans[i + 1]
            if kind == 0:
                m = data[:a] + data[b:]
            elif kind == 1:
                m = data[:b]
            else:
                m = data[:a] + data[c:d] + data[b:c] + data[a:b] + data[d:]
            p = os.path.join(dest, f'{base}_{k}_{"dts"[kind]}{i}.kl')
            open(p, 'wb').write(m)
            out.append(p)
    return out


# ---- message coverage ----------------------------------------------------------

def message_sites():
    """The texts of src/parser.rs's and src/lexer.rs's messages (the review's
    msgs.py): `error_here("what")` is `expected what`; `expect(&Tok::X,
    "what")` too; `Diag::error`, `diags.error`, `self.err`. Each by its longest
    literal part (the parts between `{...}`)."""
    sites = []
    for name in ['parser', 'lexer']:
        text = open(os.path.join(REPO, f'src/{name}.rs')).read().split('#[cfg(test)]')[0]
        for m in re.finditer(r'error_here\(\s*(?:&format!\()?"((?:[^"\\]|\\.)*)"', text):
            sites.append((name, 'expected ' + m.group(1)))
        for m in re.finditer(r'(?:Diag::error|diags\.error|self\.err)\(\s*[^,]+,\s*(?:format!\()?"((?:[^"\\]|\\.)*)"', text):
            sites.append((name, m.group(1)))
        for m in re.finditer(r'self\.err\(\s*[^,]+,\s*[^,]+,\s*(?:format!\()?"((?:[^"\\]|\\.)*)"', text):
            sites.append((name, m.group(1)))
        for m in re.finditer(r'expect\(&Tok::\w+, "((?:[^"\\]|\\.)*)"', text):
            sites.append((name, 'expected ' + m.group(1)))
    out = []
    for name, s in sites:
        s = s.replace('\\\\', '\\').replace('\\"', '"')
        parts = re.split(r'\{[^}]*\}', s)
        k = max(parts, key=len).strip()
        if len(k) >= 6 and (name, k) not in out:
            out.append((name, k))
    return out


# ---- comparing -----------------------------------------------------------------

def first_diff(a, b):
    """The first differing line, and 200 bytes around the first difference."""
    la, lb = a.split(b'\n'), b.split(b'\n')
    for i in range(max(len(la), len(lb))):
        x = la[i] if i < len(la) else b'<none>'
        y = lb[i] if i < len(lb) else b'<none>'
        if x != y:
            k = 0
            while k < min(len(x), len(y)) and x[k] == y[k]:
                k += 1
            lo = max(0, k - 100)
            return f'line {i + 1}, byte {k}:\n    klc: {x[lo:k + 100]!r}\n    klk: {y[lo:k + 100]!r}'
    return 'outputs equal (status differs)'


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    ap.add_argument('--klk', required=True)
    ap.add_argument('--lib', default=os.path.join(REPO, 'lib'))
    ap.add_argument('--forms', default='tokens,ast,modules')
    ap.add_argument('--out', default=os.path.expanduser('~/.cache/kl-sh1-tmp/oracle'))
    ap.add_argument('--jobs', type=int, default=8)
    ap.add_argument('--mutants', type=int, default=300, help='files sampled for mutants (0: none)')
    ap.add_argument('--per-file', type=int, default=12)
    ap.add_argument('--stack', type=int, default=64, help="klk's stack limit in MB (0: the default; 64, klc's thread's stack, by default)")
    ap.add_argument('--only', help='a regex: only inputs whose path matches')
    ap.add_argument('--coverage-exit', action='store_true')
    ap.add_argument('--max-show', type=int, default=40)
    a = ap.parse_args()
    out = a.out
    os.makedirs(out, exist_ok=True)
    rng = random.Random(SEED)
    env = {k: v for k, v in os.environ.items() if k not in ('KLC_NO_I_LIBS', 'KLC_NO_J_LIBS')}
    env['KLK_LIB'] = a.lib
    forms = a.forms.split(',')

    guide = [rel(p) for p in guide_blocks(os.path.join(out, 'guide'))]
    files = repo_files() + guide + review_probes() + [rel(p) for p in unit_sources(os.path.join(out, 'unit'))]
    edges = [rel(p) for p in edge_files(os.path.join(out, 'edge'))]
    pool = [f for f in repo_files() if f.startswith(('tests/', 'lib/', 'examples/'))]
    sample = sorted(rng.sample(pool, min(a.mutants, len(pool)))) + guide[:a.mutants]
    muts = [rel(p) for p in mutants(a.klc, sample, os.path.join(out, 'mut'), a.per_file, rng)] if a.mutants else []
    progs = program_files(guide)
    slice_ = sorted(set([p for p in progs if p.endswith('/main.kl')] + rng.sample(progs, min(100, len(progs)))))

    jobs = []
    for f in files + edges + muts:
        if 'tokens' in forms and f not in muts:
            jobs.append(('tokens', f, None))
        if 'ast' in forms:
            jobs.append(('ast', f, None))
    if 'modules' in forms:
        for f in progs + [e for e in edges if '/mod_' in e or e.endswith('/main.kl')]:
            jobs.append(('modules', f, None))
        for var in ('KLC_NO_I_LIBS', 'KLC_NO_J_LIBS'):
            for f in slice_:
                jobs.append(('modules', f, var))
    if a.only:
        jobs = [j for j in jobs if re.search(a.only, j[1])]
    print(f'inputs: {len(files)} files, {len(edges)} edge files, {len(muts)} mutants, {len(progs)} programs; {len(jobs)} comparisons', flush=True)

    def one(j):
        form, f, var = j
        flags = {'tokens': ['--tokens'], 'ast': [], 'modules': ['--modules', '--digest-builtin']}[form]
        e = dict(env)
        if var:
            e[var] = '1'
        r1 = run([a.klc, 'dump-ast'] + flags + [f], e)
        r2 = run([a.klk, 'dump-ast'] + flags + [f], e, a.stack)
        return j, r1, r2

    diffs = []
    times = {}
    emitted = set()
    msgre = re.compile(rb'^(?:diag \d+ \d+ \w+ |  note \S+ \S+ |  help )(.*)$', re.M)
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for n, (j, r1, r2) in enumerate(ex.map(one, jobs)):
            form = j[0]
            t = times.setdefault(form, [0, 0.0, 0.0])
            t[0] += 1
            t[1] += r1[3]
            t[2] += r2[3]
            if True:
                for m in msgre.finditer(r1[1]):
                    emitted.add(re.sub(rb'\\(.)', lambda x: {b'n': b'\n', b'r': b'\r'}.get(x.group(1), x.group(1)), m.group(1)))
            if (r1[0], r1[1]) != (r2[0], r2[1]):
                diffs.append((j, r1, r2))
            if (n + 1) % 2000 == 0:
                print(f'  {n + 1}/{len(jobs)}, {len(diffs)} differ', flush=True)

    rep = []
    for form, (cnt, t1, t2) in times.items():
        nd = sum(1 for d in diffs if d[0][0] == form)
        rep.append(f'{form}: {cnt} inputs, {cnt - nd} equal, {nd} differ; klc {t1:.1f} s, klk {t2:.1f} s')
    for j, r1, r2 in diffs[:a.max_show]:
        form, f, var = j
        rep.append(f'DIFF {form} {f}' + (f' ({var}=1)' if var else '') + f': status klc {r1[0]} klk {r2[0]}')
        rep.append('  ' + first_diff(r1[1], r2[1]))
        if r2[2]:
            rep.append('  klk stderr: ' + r2[2][:300].decode(errors='replace'))
    if len(diffs) > a.max_show:
        rep.append(f'... and {len(diffs) - a.max_show} more')
    # Coverage of the message sites.
    blob = b'\n'.join(sorted(emitted)).decode(errors='replace')
    listed = {}
    ul = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'unreachable.txt')
    if os.path.exists(ul):
        for line in open(ul):
            if line.strip() and not line.startswith('#'):
                k, _, why = line.rstrip('\n').partition('\t')
                listed[k] = why
    sites = message_sites()
    missing = [(n, k) for n, k in sites if k not in blob and k not in listed]
    for name in ('lexer', 'parser'):
        ss = [k for n, k in sites if n == name]
        rep.append(f'{name} message sites: {len(ss)}, reached {sum(1 for k in ss if k in blob)}, listed unreachable {sum(1 for k in ss if k not in blob and k in listed)}, missing {sum(1 for k in ss if k not in blob and k not in listed)}')
    for n, k in missing:
        rep.append(f'  NOT REACHED {n}: {k[:120]}')
    text = '\n'.join(rep)
    open(os.path.join(out, 'report.txt'), 'w').write(text + '\n')
    with open(os.path.join(out, 'diffs.txt'), 'w') as fh:
        for j, r1, r2 in diffs:
            fh.write(f'{j[0]} {j[1]} {j[2] or ""}\n')
    print(text)
    ok = not diffs and (not a.coverage_exit or not missing)
    sys.exit(0 if ok else 1)


if __name__ == '__main__':
    main()
