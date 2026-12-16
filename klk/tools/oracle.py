#!/usr/bin/env python3
"""The oracle harness of klk's front end (self-hosting SH1).

Runs klc's hidden `klc dump-ast` and `klk dump-ast` on the same inputs and
compares their output and exit status byte for byte:

- forms: `tokens` (--tokens), `ast` (one file), `modules` (--modules
  --digest-builtin, the loader), `merged` (--merged --digest-builtin, the
  loader and `merge`, SH2a0), `sigs` (`dump-hir --sigs`, names::collect,
  SH2a1: item by item, klk/tools/sigs.py);
- the corpus: every .kl under tests/, lib/ and examples/; every ```kl block
  of docs/guide; the review probes (~/.cache/kl-*review*/probes); the Kl
  sources in klc's unit tests (string literals in src/); generated edge files;
  and a mutation corpus (deletions, truncations and swaps of tokens of a
  seeded sample of files), regenerated from a fixed seed on every run;
- the loader forms run on the programs cmp.py builds, and on a slice of them
  under KLC_NO_I_LIBS=1 and KLC_NO_J_LIBS=1;
- a coverage report: every message site of src/lexer.rs and src/parser.rs
  that no run made klc emit, less those klk/tools/unreachable.txt lists with
  a reason; and for `merged`, every `Diag::error` of `merge` and what it calls
  in src/modules.rs that no run reached (klc's `--sites`, SH2).

Exit 0 iff no input differs (and, with --coverage-exit, every site is reached
or listed), and the pending ratchet holds (klk/tools/pend_baseline.txt: no
function of a program's own newly pending c, no input with more of its own
functions pending d than at the baseline; `--pend-only` runs klk alone for it,
`--write-pend-baseline` rewrites the baseline).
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


# ---- the pending ratchet ----------------------------------------------------
#
# (The SH2c2b built review's MAJOR 1.) While `hirform.BUILT` is below a step,
# a function klk leaves pending that step passes the gate, so ported work
# turning into a pend went unseen (the review's mutants S and T: every user
# operator, every missing-bound message pending c). The ratchet: klk's own
# functions pending c, by (input, function), and each input's count of its
# own functions pending d, against the baseline; a new c member or a higher d
# count fails the gate. A step that ports lowers the baseline
# (`--write-pend-baseline`) and says so.
# (Decided by Claude, for Graham to review.) The inputs judged are the repo's
# (tests/, lib/, examples/), the edge files, the guide's blocks and the unit
# inputs, at each of a program's targets: the machine's review probes, the
# mutants (resampled whenever a file is added) and the KLC_NO_* slice (also
# resampled) are left out, so the baseline changes only with the repo. d is
# counted per input, not per function: 66,000 functions pend d.

def own_pends(klk_out):
    """[(name, step)]: the programs' own functions (not the library's
    `$`-named ones) klk leaves pending, in hook A."""
    import hirform
    out = []
    for i, (key, text, pend) in sorted(hirform.parse(klk_out)[0].items()):
        if pend is not None and not key.startswith('"$'):
            out.append((key, pend))
    return out


def pend_record(key, klk_out, cset, dcount):
    """Adds one input's own c pends to `cset` and its d count to `dcount`
    (readable keys: `INPUT|TARGET|"NAME"`, `#N` on a repeated name; the
    SH2c2b fix check's MINOR, so a rewrite shows in the diff)."""
    seen = {}
    d = 0
    for name, why in own_pends(klk_out):
        if why == 'c':
            seen[name] = seen.get(name, 0) + 1
            k = f'{key}|{name}' + (f'#{seen[name]}' if seen[name] > 1 else '')
            cset[k] = k
        elif why == 'd':
            d += 1
    if d:
        dcount[key] = (d, key)


def read_pend_baseline(path):
    c, d = set(), {}
    if not os.path.exists(path):
        return None
    for line in open(path):
        line = line.rstrip('\n')
        if not line or line.startswith('#'):
            continue
        if line.startswith('c '):
            c.add(line[2:])
        elif line.startswith('d ') and ' d=' in line:
            k, _, n = line[2:].rpartition(' d=')
            d[k] = int(n)
    return c, d


def pend_lines(cset, dcount):
    return [f'c {k}' for k in sorted(cset)] + [f'd {k} d={dcount[k][0]}' for k in sorted(dcount)]


def write_pend_baseline(path, cset, dcount, head):
    """Writes the baseline; returns the lines it adds and removes."""
    old = []
    if os.path.exists(path):
        old = [l.rstrip('\n') for l in open(path) if l.strip() and not l.startswith('#')]
    new = pend_lines(cset, dcount)
    with open(path, 'w') as fh:
        fh.write('# The pending ratchet\'s baseline (klk/tools/oracle.py, the SH2c2b built\n')
        fh.write('# review\'s MAJOR 1): `c INPUT|TARGET|"NAME"`, a program\'s own function pending c\n')
        fh.write('# (`#N` on a repeated name); `d INPUT|TARGET d=N`, an input\'s count of its own\n')
        fh.write('# functions pending d. INPUT is the repo path, or @/edge/NAME (@/guide, @/unit) for\n')
        fh.write('# the files the oracle writes; TARGET the program\'s target options (empty: its own).\n')
        fh.write(f'# Written by `oracle.py --pend-only --write-pend-baseline` ({head}).\n')
        for l in new:
            fh.write(l + '\n')
    so, sn = set(old), set(new)
    return [l for l in new if l not in so], [l for l in old if l not in sn]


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
    """The Kl programs in klc's unit tests: string literals in src/ (MINOR 7 of
    the design review; the built review's MAJOR 1). Those that look like Kl
    items, and every literal of parser.rs's tests, for the single-file forms;
    jlib.rs's and modules.rs's for the loader form, which runs the code they
    test (as they are when they are items, else inside `fn main() { }`).
    Returns (single-file inputs, loader inputs)."""
    os.makedirs(dest, exist_ok=True)
    single, loader = [], []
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
        base = os.path.basename(rs)[:-3]
        for m in lit.finditer(text):
            s = m.group(2) if m.group(2) is not None else rust_string(m.group(3))
            if len(s) < 8 or s in seen:
                continue
            is_item = bool(item.search(s))
            if not is_item and base not in ('parser', 'jlib', 'modules'):
                continue
            seen.add(s)
            p = os.path.join(dest, f'{base}_{len(seen):05d}.kl')
            open(p, 'w', encoding='utf-8', errors='surrogateescape').write(s)
            single.append(p)
            if base in ('jlib', 'modules'):
                if is_item:
                    loader.append(p)
                else:
                    q = os.path.join(dest, f'{base}_{len(seen):05d}_main.kl')
                    open(q, 'w', encoding='utf-8', errors='surrogateescape').write('fn main() {\n' + s + '\n}\n')
                    loader.append(q)
    return single, loader


def review_probes():
    """The design reviews' probes on this machine (~/.cache/kl-*review*/probes):
    machine state, not the repo's, so the report gives their count and a
    digest of their contents apart."""
    out = []
    for p in glob.glob(os.path.expanduser('~/.cache/kl-*review*/probes/**/*.kl'), recursive=True):
        out.append(p)
    return sorted(out)


def edge_files(dest):
    """Inputs aimed at what the rest of the corpus doesn't reach (klk/tools/edge.py)."""
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    sys.dont_write_bytecode = True
    import edge
    import sigs
    return edge.write_all(dest)


TARGET_NAMES = {'x86': None, 'linux': 'klausscpu-linux', 'baremetal': 'klausscpu-none'}


def prog_flags(f):
    """(The SH2b1 built review's MINOR 1.) A program's own checker
    options, from its `// flags:` line (`--target T`, `--lib`, `--mmio M`),
    and the other targets its `// targets:` line names: [ARGS, ...], the
    first the run at the program's own (or klc's default) target."""
    try:
        text = open(f, 'rb').read().decode('utf-8', 'replace')
    except OSError:
        return [[]]
    base = []
    m = re.search(r'^// flags: (.*)$', text, re.M)
    if m:
        w = m.group(1).split()
        i = 0
        while i < len(w):
            if w[i] in ('--target', '--mmio') and i + 1 < len(w):
                base += w[i:i + 2]
                i += 2
                continue
            if w[i] == '--lib':
                base.append('--lib')
            i += 1
    out = [base]
    m = re.search(r'^// targets: (.*)$', text, re.M)
    if m and '--target' not in base:
        for t in m.group(1).split():
            tt = TARGET_NAMES.get(t)
            if tt:
                out.append(base + ['--target', tt])
    return out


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


INJECT = [b' var ', b' let ', b' pub fn ', b' pub unsafe fn ', b' fn x ', b' #[', b' impl ', b' , ', b' } ', b' [a, b] ', b' (a, b) ', b' { a, b } ', b' every ', b' test fn ', b' match x { ', b' => ', b' else ', b' use m; ']
OPENS = (b'LBracket', b'LParen', b'LBrace')
CLOSES = (b'RBracket', b'RParen', b'RBrace')


def mutants(klc, sample, dest, per_file, rng):
    """From klc's token spans: deletions of one token, truncations after one,
    swaps of two neighbours (the design review's MAJOR 1); and insertions of a
    copied token, a copied bracketed run, or a keyword or punctuation from
    INJECT (the built review's MAJOR 1: they land inside what the parser's
    `sync_*` recovery skips). `per_file` of each family per file."""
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
                spans.append((int(m.group(2)), int(m.group(3)), m.group(1)))
        if len(spans) < 4:
            continue
        data = open(os.path.join(REPO, f) if not os.path.isabs(f) else f, 'rb').read()
        base = re.sub(r'[^A-Za-z0-9_]', '_', f)[-60:]
        for k in range(per_file):
            i = rng.randrange(len(spans) - 1)
            kind = k % 3
            (a, b, _), (c, d, _) = spans[i], spans[i + 1]
            if kind == 0:
                m = data[:a] + data[b:]
            elif kind == 1:
                m = data[:b]
            else:
                m = data[:a] + data[c:d] + data[b:c] + data[a:b] + data[d:]
            p = os.path.join(dest, f'{base}_{k}_{"dts"[kind]}{i}.kl')
            open(p, 'wb').write(m)
            out.append(p)
        opens = [j for j, s in enumerate(spans) if s[2] in OPENS]
        for k in range(per_file):
            i = rng.randrange(len(spans))
            at = spans[i][0]
            kind = k % 3
            if kind == 0:
                a, b, _ = spans[rng.randrange(len(spans))]
                ins = b' ' + data[a:b] + b' '
            elif kind == 1:
                if not opens:
                    continue
                j = rng.choice(opens)
                depth, e = 0, j
                while e < len(spans):
                    t = spans[e][2]
                    depth += t in OPENS
                    depth -= t in CLOSES
                    if depth == 0:
                        break
                    e += 1
                if e >= len(spans) or e - j > 40:
                    continue
                ins = b' ' + data[spans[j][0]:spans[e][1]] + b' '
            else:
                ins = rng.choice(INJECT)
            p = os.path.join(dest, f'{base}_i{k}_{"tbk"[kind]}{i}.kl')
            open(p, 'wb').write(data[:at] + ins + data[at:])
            out.append(p)
    return out


# ---- message coverage ----------------------------------------------------------

def message_sites():
    """The texts of the messages of src/lexer.rs, src/parser.rs and the
    loader's part of src/modules.rs (`load_files`, `visit`, `find`):
    `error_here("what")` is `expected what`, and so are `expect(&Tok::X,
    "what")` and the helpers that end in `error_here(what)` (`ident`,
    `int_lit`, `bound_ref`; their key is `expected what, found`, so that one
    isn't the prefix of another); `where_refused("what")`; `Diag::error`,
    `diags.error`, `self.err`; `error_here(if .. {"a"} else {"b"})` and `let
    msg = if .. {"a"} else {"b"}`. Each by its longest literal part (the parts
    between `{...}`)."""
    S = r'"((?:[^"\\]|\\.)*)"'
    sites = []
    for name in ['parser', 'lexer', 'modules']:
        text = open(os.path.join(REPO, f'src/{name}.rs')).read().split('#[cfg(test)]')[0]
        if name == 'modules':
            text = text[text.index('pub fn load_files'):text.index('fn item_name')]
        for m in re.finditer(r'error_here\(\s*(?:&format!\()?' + S, text):
            sites.append((name, 'expected ' + m.group(1)))
        for m in re.finditer(r'(?:Diag::error|diags\.error|self\.err)\(\s*[^,]+,\s*(?:format!\()?' + S, text):
            sites.append((name, m.group(1)))
        for m in re.finditer(r'self\.err\(\s*[^,]+,\s*[^,]+,\s*(?:format!\()?' + S, text):
            sites.append((name, m.group(1)))
        for m in re.finditer(r'expect\(&Tok::\w+, ' + S, text):
            sites.append((name, 'expected ' + m.group(1)))
        for m in re.finditer(r'self\.(?:ident|int_lit|bound_ref)\(' + S + r'\)', text):
            sites.append((name, 'expected ' + m.group(1) + ', found'))
        for m in re.finditer(r'self\.where_refused\(' + S + r'\)', text):
            sites.append((name, m.group(1) + ' has no `where` clause'))
        for m in re.finditer(r'error_here\(if [^{]*\{\s*' + S + r'\s*\}\s*else\s*\{\s*' + S, text):
            sites += [(name, 'expected ' + m.group(1)), (name, 'expected ' + m.group(2))]
        for m in re.finditer(r'let msg = if [^{]*\{\s*' + S + r'[^}]*\}\s*else\s*\{\s*' + S, text):
            sites += [(name, m.group(1)), (name, m.group(2))]
    out = []
    for name, s in sites:
        s = s.replace('\\\\', '\\').replace('\\"', '"')
        parts = re.split(r'\{[^}]*\}', s)
        k = max(parts, key=len).strip()
        if len(k) >= 6 and (name, k) not in out:
            out.append((name, k))
    return out


def merge_sites():
    """The `Diag::error`s of `merge` and what it calls (from `fn merge` to the
    end of src/modules.rs, or its tests): (line, the message's longest literal part), the
    line `--sites` gives for a diagnostic made there."""
    lines = open(os.path.join(REPO, 'src/modules.rs')).read().split('\n')
    start = next(i for i, l in enumerate(lines) if l.startswith('fn merge('))
    end = next((i for i, l in enumerate(lines) if l.startswith('#[cfg(test)]')), len(lines))
    out = []
    for i in range(start, end):
        m = re.search(r'Diag::error\([^,]+,\s*(?:format!\()?"((?:[^"\\]|\\.)*)"', lines[i])
        if m:
            parts = re.split(r'\{[^}]*\}', m.group(1).replace('\\\\', '\\').replace('\\"', '"'))
            out.append((i + 1, max(parts, key=len).strip()))
        elif 'Diag::error(' in lines[i]:
            out.append((i + 1, lines[i].strip()))
    return out


SIGS_FILES = ('src/names.rs', 'src/names/regions.rs', 'src/attrs.rs', 'src/names/traits.rs')


# The functions of SIGS_FILES that run only in the checker (hook A's `pass`
# items), their sites reached in the hir form.
HOOK_A_FNS = {('src/names/traits.rs', 'missing_methods'), ('src/names/traits.rs', 'impl_rules'), ('src/names/traits.rs', 'impl_method_wheres')}


def sigs_sites():
    """The diagnostic sites of the files the sigs form ports (the SH2a1
    built review's MINOR 1): each `Diag::error(`, `Diag::warning(` or
    `diags.error(` line before the tests, as (file, line, the message's
    longest literal part, whether the line is in a `#[track_caller]`
    function, the function's name). `--sigs`'s `sites` gives a line for each diagnostic: the
    site's, or for a `#[track_caller]` function's its caller's, so those
    are reached by their message instead. A line with no literal part (a
    message made elsewhere) is keyed by its text; one that opens the call
    (`Diag::error(` at its end) by the literal on the next two lines."""
    out = []
    for f in SIGS_FILES:
        lines = open(os.path.join(REPO, f)).read().split('\n')
        end = next((i for i, l in enumerate(lines) if l.startswith('#[cfg(test)]') and i > 100), len(lines))
        tc = pend = False
        fname = ''
        for i in range(end):
            l = lines[i]
            if l.strip() == '#[track_caller]':
                pend = True
            elif re.match(r'\s*(pub(\([a-z]+\))? )?fn \w+', l):
                tc, pend = pend, False
                fname = re.match(r'\s*(?:pub(?:\([a-z]+\))? )?fn (\w+)', l).group(1)
            if not re.search(r'Diag::(error|warning)\(|diags\.error\(', l):
                continue
            text = ' '.join(lines[i:i + 3]) if l.rstrip().endswith('(') else l
            m = re.search(r'"((?:[^"\\]|\\.)*)"', text)
            if m:
                parts = re.split(r'\{[^}]*\}', m.group(1).replace('\\\\', '\\').replace('\\"', '"'))
                k = max(parts, key=len).strip()
            else:
                k = l.strip()
            out.append((f, i + 1, k, tc, fname))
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
    ap.add_argument('--forms', default='tokens,ast,modules,merged,sigs,hir')
    ap.add_argument('--out', default=os.path.expanduser('~/.cache/kl-sh2-tmp/oracle'))
    ap.add_argument('--jobs', type=int, default=8)
    ap.add_argument('--mutants', type=int, default=300, help='files sampled for mutants (0: none)')
    ap.add_argument('--per-file', type=int, default=12)
    ap.add_argument('--stack', type=int, default=64, help="klk's stack limit in MB (0: the default; 64 by default). Since KF9 klk runs on a thread with klc's stack, which this doesn't bound")
    ap.add_argument('--only', help='a regex: only inputs whose path matches')
    ap.add_argument('--coverage-exit', action='store_true')
    ap.add_argument('--max-show', type=int, default=40)
    ap.add_argument('--stop-after', type=int, default=0, help='stop after this many differences (0: never)')
    ap.add_argument('--pend-baseline', default=os.path.join(os.path.dirname(os.path.abspath(__file__)), 'pend_baseline.txt'))
    ap.add_argument('--pend-only', action='store_true', help='the hir form, klk alone: the pending ratchet only')
    ap.add_argument('--write-pend-baseline', metavar='HEAD', help='write --pend-baseline from this run (HEAD: what klk was built from)')
    a = ap.parse_args()
    if a.pend_only:
        a.forms = 'hir'
        a.mutants = 0
    out = a.out
    os.makedirs(out, exist_ok=True)
    rng = random.Random(SEED)
    env = {k: v for k, v in os.environ.items() if k not in ('KLC_NO_I_LIBS', 'KLC_NO_J_LIBS')}
    env['KLK_LIB'] = a.lib
    forms = a.forms.split(',')

    guide = [rel(p) for p in guide_blocks(os.path.join(out, 'guide'))]
    probes = review_probes()
    unit, unit_loader = unit_sources(os.path.join(out, 'unit'))
    files = repo_files() + guide + probes + [rel(p) for p in unit]
    edges = [rel(p) for p in edge_files(os.path.join(out, 'edge'))]
    import edge
    import sigs
    import hirform
    import tags
    known = {(form, name): why for (form, name), why in edge.KNOWN.items()}
    pool = [f for f in repo_files() if f.startswith(('tests/', 'lib/', 'examples/'))]
    sample = sorted(rng.sample(pool, min(a.mutants, len(pool)))) + guide[:a.mutants]
    muts = [rel(p) for p in mutants(a.klc, sample, os.path.join(out, 'mut'), a.per_file, rng)] if a.mutants else []
    progs = program_files(guide)
    slice_ = sorted(set([p for p in progs if p.endswith('/main.kl')] + rng.sample(progs, min(100, len(progs)))))
    progs_set = set(progs)

    jobs = []
    for f in files + edges + muts:
        if 'tokens' in forms and f not in muts:
            jobs.append(('tokens', f, None))
        if 'ast' in forms:
            jobs.append(('ast', f, None))
    for form in ('modules', 'merged'):
        if form not in forms:
            continue
        # Every edge file, the unit-test inputs of jlib.rs and modules.rs,
        # and every 8th mutant, besides the programs.
        loader_muts = muts[::8]
        for f in progs + [e for e in edges if not e.endswith('/m.kl')] + [rel(p) for p in unit_loader] + loader_muts:
            jobs.append((form, f, None))
        for var in ('KLC_NO_I_LIBS', 'KLC_NO_J_LIBS'):
            for f in slice_:
                jobs.append((form, f, var))
    if 'sigs' in forms:
        # The programs, the review probes, the edge files and every 8th
        # mutant; a slice of the programs under KLC_NO_I_LIBS=1 and
        # KLC_NO_J_LIBS=1.
        for f in progs + probes + [e for e in edges if not e.endswith('/m.kl')] + muts[::8]:
            for k, args in enumerate(prog_flags(f) if f in progs_set else [[]]):
                jobs.append(('sigs', f, ('ARGS:' + ' '.join(args)) if args else None))
        for var in ('KLC_NO_I_LIBS', 'KLC_NO_J_LIBS'):
            for f in slice_:
                jobs.append(('sigs', f, var))
    if 'hir' in forms:
        # (SH2b1 on: hook A, function by function; the same inputs as
        # `sigs`.)
        for f in progs + probes + [e for e in edges if not e.endswith('/m.kl')] + muts[::8]:
            for k, args in enumerate(prog_flags(f) if f in progs_set else [[]]):
                jobs.append(('hir', f, ('ARGS:' + ' '.join(args)) if args else None))
        for var in ('KLC_NO_I_LIBS', 'KLC_NO_J_LIBS'):
            for f in slice_:
                jobs.append(('hir', f, var))
    if a.only:
        jobs = [j for j in jobs if re.search(a.only, j[1])]
    import hashlib
    h = hashlib.sha256()
    for p in probes:
        h.update(open(p, 'rb').read())
    print(f'inputs: {len(files)} files ({len(probes)} of them review probes on this machine, digest {h.hexdigest()[:12]}), {len(edges)} edge files, {len(unit_loader)} loader unit inputs, {len(muts)} mutants, {len(progs)} programs; {len(jobs)} comparisons', flush=True)

    def one(j):
        form, f, var = j
        if form == 'hir' and a.pend_only:
            test = ['--test'] if '/klctest/' in f else []
            first = open(f, 'rb').readline()
            if first.startswith(b'// sigs-flags: '):
                test += first[15:].decode().split()
            e = dict(env)
            if var and var.startswith('ARGS:'):
                test += var[5:].split()
            elif var:
                e[var] = '1'
            r2 = run([a.klk, 'dump-hir', '--digest-builtin'] + test + [f], e, a.stack, timeout=600)
            return j, (0, b'', b'', 0.0), r2
        if form == 'hir':
            test = ['--test'] if '/klctest/' in f else []
            first = open(f, 'rb').readline()
            if first.startswith(b'// sigs-flags: '):
                test += first[15:].decode().split()
            e = dict(env)
            if var and var.startswith('ARGS:'):
                test += var[5:].split()
            elif var:
                e[var] = '1'
            # (klc's runs get 10 minutes: a deep review probe under load
            # took more than one, and the digests' full dump then went
            # unread, reported as "klc's tags are unknown". A timeout is
            # reported as a timeout.)
            r1 = run([a.klc, 'dump-hir', '--digest-builtin'] + test + [f], e, timeout=600)
            r2 = run([a.klk, 'dump-hir', '--digest-builtin'] + test + [f], e, a.stack)
            if r2[0] == 'timeout':
                # (Once more, with 10 minutes: the SH2b1 follow-ups' full
                # run timed klk out on m12000.kl, which it checks in 0.02 s
                # alone, while klc's 10-minute deep probes ran beside it.
                # A second timeout is reported as a timeout.)
                r2 = run([a.klk, 'dump-hir', '--digest-builtin'] + test + [f], e, a.stack, timeout=600)
            # (R2's tags of a built-in function klk leaves pending: from a
            # full dump, learnt once per digest.)
            if r1[0] in (0, 1) and r2[0] in (0, 1) and hirform.digests_needed(r1[1], r2[1]):
                full = run([a.klc, 'dump-hir'] + test + [f], e, timeout=600)
                if full[0] == 'timeout':
                    r1 = ('timeout',) + tuple(r1[1:])
                else:
                    hirform.learn_digests(full[1])
            return j, r1, r2
        if form == 'sigs':
            test = ['--test'] if '/klctest/' in f else []
            # (An edge file's own flags: `// sigs-flags: --target T`.)
            first = open(f, 'rb').readline()
            if first.startswith(b'// sigs-flags: '):
                test += first[15:].decode().split()
            e = dict(env)
            if var and var.startswith('ARGS:'):
                test += var[5:].split()
            elif var:
                e[var] = '1'
            # (`--layouts`: klc's own layouts, gated since sh3's SH3a0.)
            r1 = run([a.klc, 'dump-hir', '--sigs', '--layouts'] + test + [f], e)
            r2 = run([a.klk, 'dump-hir', '--sigs', '--layouts'] + test + [f], e, a.stack)
            # (R2's tags: the pending items' reasons, from klc's dumps.)
            # (The merged tree: the pending items' extents, for the
            # diagnostics' excusal.)
            if r1[0] in (0, 1) and r2[0] in (0, 1) and b'\npending ' in r2[1]:
                m = run([a.klc, 'dump-ast', '--merged', f], e)
                r1 = r1 + (sigs.tag_check(r1[1], r2[1], m[1]) if r1[0] == 0 and r2[0] == 0 else [], m[1])
            return j, r1, r2
        flags = {'tokens': ['--tokens'], 'ast': [], 'modules': ['--modules', '--digest-builtin'], 'merged': ['--merged', '--digest-builtin']}[form]
        e = dict(env)
        if var:
            e[var] = '1'
        # (`merged`: klc says where it made each diagnostic, for the
        # coverage; the comparison is of the rest.)
        sites = ['--sites'] if form == 'merged' else []
        r1 = run([a.klc, 'dump-ast'] + flags + sites + [f], e)
        r2 = run([a.klk, 'dump-ast'] + flags + [f], e, a.stack)
        if sites and r1[0] != 'timeout':
            k = r1[1].rfind(b'\nsites\n')
            if k >= 0:
                for m in re.finditer(rb'^site \d+ src/modules\.rs:(\d+)$', r1[1][k:], re.M):
                    site_lines.add(int(m.group(1)))
                r1 = (r1[0], r1[1][:k + 1], r1[2], r1[3])
        return j, r1, r2

    site_lines = set()
    sigs_lines = set()
    sigs_emitted = set()
    sigs_stats = {}
    hir_stats = {}
    diffs = []
    known_seen = {}
    times = {}
    emitted = set()
    msgre = re.compile(rb'^(?:diag \d+ \d+ \w+ |  note \S+ \S+ |  help )(.*)$', re.M)

    def quiet(r):
        """klk's stderr less a `--leak-check` build's report: of no
        allocations, or any after `os.exit(1)` (an unreadable file), which
        skips the drops."""
        lines = [l for l in r[2].split(b'\n') if l]
        return [l for l in lines if not (l.startswith(b'leak check: 0 allocations outstanding') or (r[0] == 1 and l.startswith(b'leak check: ')))]

    def merged(r1):
        return r1[5] if len(r1) > 5 else b''

    def differs(r1, r2, form=None):
        """(The built review's NIT 1: a timeout on either side, a klc status
        other than 0 or 1, or anything on either side's stderr is a
        difference too.)"""
        if r1[0] == 'timeout' or r2[0] == 'timeout' or r1[0] not in (0, 1):
            return True
        if r1[2] or quiet(r2):
            return True
        if form == 'sigs':
            return r1[0] != r2[0] or bool(sigs.compare(r1[1], r2[1], merged(r1))) or len(r1) > 4 and bool(r1[4])
        if form == 'hir':
            return r1[0] != r2[0] or bool(hirform.compare(r1[1], r2[1]))
        return (r1[0], r1[1]) != (r2[0], r2[1])

    stopped = False
    probes_set, muts_set = set(probes), set(muts)
    pend_c, pend_d, pend_skip = {}, {}, [0, 0]

    def pend_key(f, var):
        if f in probes_set or f in muts_set or (var and not var.startswith('ARGS:')):
            return None
        ab = os.path.abspath(f)
        k = '@/' + os.path.relpath(ab, os.path.abspath(out)) if ab.startswith(os.path.abspath(out) + os.sep) else f
        return k + '|' + (var[5:] if var else '')

    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for n, (j, r1, r2) in enumerate(ex.map(one, jobs)):
            form = j[0]
            if form == 'hir':
                pk = pend_key(j[1], j[2])
                if pk is not None:
                    if r2[0] in (0, 1):
                        pend_record(pk, r2[1], pend_c, pend_d)
                        pend_skip[0] += 1
                    else:
                        pend_skip[1] += 1
                if a.pend_only:
                    if (n + 1) % 2000 == 0:
                        print(f'  {n + 1}/{len(jobs)}', flush=True)
                    continue
            t = times.setdefault(form, [0, 0.0, 0.0])
            t[0] += 1
            t[1] += r1[3]
            t[2] += r2[3]
            if form == 'sigs' and r1[0] != 'timeout':
                k = r1[1].rfind(b'\nsites\n')
                if k >= 0:
                    for m in re.finditer(rb'^site \d+ (\S+):(\d+)$', r1[1][k:], re.M):
                        sigs_lines.add((m.group(1).decode(), int(m.group(2))))
                for m in msgre.finditer(r1[1]):
                    sigs_emitted.add(re.sub(rb'\\(.)', lambda x: {b'n': b'\n', b'r': b'\r'}.get(x.group(1), x.group(1)), m.group(1)))
            if form == 'hir' and r1[0] != 'timeout' and r2[0] != 'timeout':
                hirform.compare(r1[1], r2[1], hir_stats)
            if form == 'sigs' and r1[0] == 0 and r2[0] == 0:
                for k_, v_ in sigs.stats(r1[1], r2[1], merged(r1)).items():
                    sigs_stats[k_] = sigs_stats.get(k_, 0) + v_
            for m in msgre.finditer(r1[1]):
                emitted.add(re.sub(rb'\\(.)', lambda x: {b'n': b'\n', b'r': b'\r'}.get(x.group(1), x.group(1)), m.group(1)))
            kk = (form, os.path.basename(j[1]))
            if kk in known and j[2] is None:
                known_seen[kk] = differs(r1, r2, form)
            elif differs(r1, r2, form):
                diffs.append((j, r1, r2))
                if a.stop_after and len(diffs) >= a.stop_after:
                    stopped = True
                    ex.shutdown(wait=False, cancel_futures=True)
                    break
            if (n + 1) % 2000 == 0:
                print(f'  {n + 1}/{len(jobs)}, {len(diffs)} differ', flush=True)

    rep = []
    pend_bad = False
    if 'hir' in forms:
        base = read_pend_baseline(a.pend_baseline)
        dsum = sum(v[0] for v in pend_d.values())
        rep.append(f'pending ratchet: {pend_skip[0]} inputs judged ({pend_skip[1]} not: klk failed or timed out); own functions pending c {len(pend_c)}, pending d {dsum}')
        if a.write_pend_baseline:
            added, removed = write_pend_baseline(a.pend_baseline, pend_c, pend_d, a.write_pend_baseline)
            rep.append(f'  baseline written: {a.pend_baseline}: {len(added)} lines added, {len(removed)} removed')
            for l in removed:
                rep.append(f'  - {l}')
            for l in added:
                rep.append(f'  + {l}')
        elif base is None:
            rep.append(f'  NO BASELINE {a.pend_baseline}')
            pend_bad = True
        else:
            bc, bd = base
            new_c = sorted(v for k, v in pend_c.items() if k not in bc)
            up_d = sorted((v[1], bd.get(k, 0), v[0]) for k, v in pend_d.items() if v[0] > bd.get(k, 0))
            gone = len(bc - set(pend_c))
            rep.append(f'  against the baseline (c {len(bc)}, d {sum(bd.values())}): {len(new_c)} newly pending c, {gone} no longer; {len(up_d)} inputs with more pending d')
            for v in new_c[:a.max_show]:
                rep.append(f'  NEW PENDING c: {v}')
            for k_, b_, n_ in up_d[:a.max_show]:
                rep.append(f'  MORE PENDING d: {k_}: {b_} -> {n_}')
            pend_bad = bool(new_c or up_d)
    if a.pend_only:
        print('\n'.join(rep))
        sys.exit(1 if pend_bad else 0)
    for form, (cnt, t1, t2) in times.items():
        nd = sum(1 for d in diffs if d[0][0] == form)
        rep.append(f'{form}: {cnt} inputs, {cnt - nd} equal, {nd} differ; klc {t1:.1f} s, klk {t2:.1f} s')
    if 'sigs' in times:
        st = sigs_stats
        rep.append(f"sigs items: {st['fn']} functions compared, {st['fn_pend']} pending ({st['fn_pend_own']} of the programs' own {st['fn_own']}); {st['ty']} declared types compared, {st['ty_pend']} pending; {st.get('layout', 0)} layouts compared; {st['diag']} diagnostics compared in {st['diag_progs']} of {st['progs']} inputs, {st['excused']} of klc's excused (in a pending item, or the held-back \"no `main`\", {st['no_main_held']}) in {st['excused_progs']} inputs")
    if 'hir' in times:
        st = hir_stats
        rep.append(f"hir items: {st.get('fn', 0)} functions compared ({st.get('digest', 0)} built-in digests), {st.get('pend', 0)} pending (" + ', '.join(f"{k[5:]} {v}" for k, v in sorted(st.items()) if k.startswith('pend ')) + f"); {st.get('fn same', 0)} the same, {st.get('fn differ', 0)} differ, {st.get('bad pend', 0)} pending wrongly, {st.get('exact', 0)} pending with their own step's tag (klc's HIR or site tags); {st.get('diag', 0)} diagnostics compared, {st.get('diag differ', 0)} functions' differ, {st.get('diag outside', 0)} of klk's outside every function item (not compared); {st.get('handler', 0)} handlers compared, {st.get('handler differ', 0)} inputs' differ, {st.get('handler pend', 0)} handler items pending")
        rep.append(f"hir pending by source tags alone (not gated): {st.get('src only', 0)} (" + ', '.join(f"{k[9:]} {v}" for k, v in sorted(st.items()) if k.startswith('src only ')) + ")")
    if 'hir' in times:
        # (A measurement, not gated: check.rs's message sites outside the
        # functions tags.CHECK_FNS gives a later step, and how many klk
        # reached in a function it checked, its diagnostics equal.)
        lines = open(os.path.join(REPO, 'src/check.rs')).read().split('\n')
        later = {n for ns in tags.CHECK_FNS.values() for n in ns}
        b1 = [i + 1 for i, l in enumerate(lines) if re.search(r'Diag::(?:error|warning)\(|diags\.error\(|self\.error\(', l)
              and tags.check_fn_at(i + 1) not in later]
        got = {int(x.split(':')[1]) for x in hir_stats.get('sites', set()) if x.startswith('src/check.rs:')}
        rep.append(f"hir sites: {len(hir_stats.get('sites', set()))} klc sites reached in checked functions; check.rs: {len(b1)} sites outside later steps' functions, {sum(1 for n in b1 if n in got)} reached")
    for j, r1, r2 in diffs[:a.max_show]:
        form, f, var = j
        rep.append(f'DIFF {form} {f}' + ((f' ({var[5:]})' if var.startswith('ARGS:') else f' ({var}=1)') if var else '') + f': status klc {r1[0]} klk {r2[0]}')
        if form == 'hir' and r1[0] == r2[0] and r1[0] != 'timeout':
            ds = hirform.compare(r1[1], r2[1])
            rep.append('  ' + '\n  '.join(d[:900] for d in ds[:3]) + (f'\n  ... {len(ds) - 3} more' if len(ds) > 3 else ''))
        elif form == 'sigs' and r1[0] == r2[0] and r1[0] != 'timeout':
            ds = sigs.compare(r1[1], r2[1], merged(r1)) + (r1[4] if len(r1) > 4 else [])
            rep.append('  ' + '\n  '.join(d[:600] for d in ds[:3]) + (f'\n  ... {len(ds) - 3} more' if len(ds) > 3 else ''))
        else:
            rep.append('  ' + first_diff(r1[1], r2[1]))
        if r1[2]:
            rep.append('  klc stderr: ' + r1[2][:300].decode(errors='replace'))
        if r2[2]:
            rep.append('  klk stderr: ' + r2[2][:300].decode(errors='replace'))
    if len(diffs) > a.max_show:
        rep.append(f'... and {len(diffs) - a.max_show} more')
    if stopped:
        rep.append(f'stopped after {len(diffs)} differences (--stop-after)')
    stale = [k for k, d in known_seen.items() if not d]
    for k, d in sorted(known_seen.items()):
        rep.append(f'known difference {k[0]} {k[1]}: ' + ('differs, as recorded: ' if d else 'STALE, now equal: ') + known[k])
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
    for name in ('lexer', 'parser', 'modules'):
        ss = [k for n, k in sites if n == name]
        rep.append(f'{name} message sites: {len(ss)}, reached {sum(1 for k in ss if k in blob)}, listed unreachable {sum(1 for k in ss if k not in blob and k in listed)}, missing {sum(1 for k in ss if k not in blob and k not in listed)}')
    for n, k in missing:
        rep.append(f'  NOT REACHED {n}: {k[:120]}')
    if 'merged' in forms:
        ms = merge_sites()
        miss = [(ln, k) for ln, k in ms if ln not in site_lines and k not in listed]
        missing += [('modules', k) for _, k in miss]
        rep.append(f'merge message sites: {len(ms)}, reached {sum(1 for ln, _ in ms if ln in site_lines)}, listed unreachable {sum(1 for ln, k in ms if ln not in site_lines and k in listed)}, missing {len(miss)}')
        for ln, k in miss:
            rep.append(f'  NOT REACHED modules.rs:{ln}: {k[:120]}')
    if 'sigs' in forms:
        ss = sigs_sites()
        sblob = b'\n'.join(sorted(sigs_emitted)).decode(errors='replace')
        # (A site is listed by its message, or by its function, `FILE fn
        # NAME`, for a function `--sigs` never runs.)
        # (names/traits.rs's check-side passes run after collection, not
        # `--sigs`: their sites are reached in the hook-A form, an item
        # whose diagnostics are equal; SH2b2.)
        hsites = hir_stats.get('sites', set())
        for f in SIGS_FILES:
            mine = [(ln, k if f'{f} fn {fn}' not in listed else f'{f} fn {fn}') for g, ln, k, tc, fn in ss if g == f]
            hit = {ln for g, ln, k, tc, fn in ss if g == f and (((f, ln) in sigs_lines if not tc else k in sblob) or ((f, fn) in HOOK_A_FNS and f'{f}:{ln}' in hsites))}
            miss = [(ln, k) for ln, k in mine if ln not in hit and k not in listed]
            missing += [(f, k) for _, k in miss]
            rep.append(f'{f} message sites: {len(mine)}, reached {len(hit)}, listed unreachable {sum(1 for ln, k in mine if ln not in hit and k in listed)}, missing {len(miss)}')
            for ln, k in miss:
                rep.append(f'  NOT REACHED {f}:{ln}: {k[:120]}')
    text = '\n'.join(rep)
    open(os.path.join(out, 'report.txt'), 'w').write(text + '\n')
    with open(os.path.join(out, 'diffs.txt'), 'w') as fh:
        for j, r1, r2 in diffs:
            fh.write(f'{j[0]} {j[1]} {j[2] or ""}\n')
    print(text)
    ok = not diffs and not stale and not pend_bad and (not a.coverage_exit or not missing)
    sys.exit(0 if ok else 1)


if __name__ == '__main__':
    main()
