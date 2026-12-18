#!/usr/bin/env python3
"""The golden dumps of klc's checker unit tests' programs (SELF_HOSTING_PLAN §75, SH6i): what
the checker concluded of each program the tests give klc's front end, stored so that a compiler
can be judged without klc's Rust tests (judgement in place of their assertions: SH6's design §7
decision 4).

  klk/tools/unitgold.py import --capture DIR         the programs, from a `cargo test` run
                                                      with KLC_TEST_CAPTURE=DIR (SH6a0)
  klk/tools/unitgold.py [check] [--compiler K] [--update KEY... | --update-all [--force]] [--match TEXT]
                                                      judge K against tests/expect/unit-*.txt

The programs are in one file, tests/unit/programs.txt, each as `== FILE<TAB>TEST<TAB>OPTIONS<TAB>
BYTES`, a newline, then its text (BYTES bytes) and a newline: FILE is MODULE/TEST.N.kl (MODULE: the
Rust test module's path, `lt2u_tests`, `drops.tests`; TEST: the test; N: the test's Nth program,
by digest), OPTIONS the target, the MMIO model and --lib. (Not .kl files of the repository: some
have syntax errors on purpose, and the walks over the repository's .kl files, fmt's property
test among them, would take them.) Each run writes them into a scratch directory (`--tmp`).
Each program's record (tests/expect/unit-MODULE.txt, in expect.py's form: `== unit FILE`, then
field lines) holds

    status N         `build --emit-ll -o /dev/null OPTIONS FILE`'s exit status
    err| TEXT        its diagnostics, line by line (this checkout's path {repo})
    dump D N SHA     where it builds: the hook D dump (klc `dump-hir --raw --at D`,
                     klk `build --dump-at D`, fixedpoint.sh's cut): its lines and digest
    hir| TEXT        the dump's records of the program's own code (its functions, structs
                     and enums, and the instances made of them) and of what the checker
                     admitted and recorded (`admitted`, `own_instances`, `marks`, `f8`,
                     `index_calls`, `lost_at`, `proj_stops`, `own_wheres`, `reached`,
                     `last_call_id`)

K is klc, or klk's `klc` (with `klc-tools` beside it: KLK_LIB is this tree's lib/, and the
word `klk` in what it writes on stderr is read as `klc`). Exit 0 when every record matches, 1
on a difference (each shown), 2 when the harness fails. `--update KEY...` (`unit FILE` or FILE)
stores what K gives for those programs, `--update-all` for the changes (new records
only: a changed one, or past --max-changes, is refused unless --force), each difference printed first (SELF_HOSTING_PLAN §81.7).
"""
import argparse
import concurrent.futures as cf
import difflib
import hashlib
import os
import re
import resource
import shutil
import subprocess
import sys
import tempfile

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


from klpaths import default_klc  # noqa: E402 (one copy, §81.7)
import gold  # noqa: E402
PROGRAMS = os.path.join(REPO, 'tests/unit/programs.txt')
EXPECT = os.path.join(REPO, 'tests/expect')

# The in-crate tests whose programs aren't the checker's (by the test thread's module path):
# the language server's, the doc tools' and fmt's feed tests/lsp/sessions, tests/doc/md and
# tests/fmt (sh6.py's import); `-` is off a test thread (the property tests' files and their
# mutants). Every other module's are the checker unit tests' (src/*_tests.rs, drops.rs's,
# mono.rs's generics_tests.rs, check.rs's closures_tests.rs and viewparams_tests.rs, jlib.rs's).
NOT_CHECKER = ('lsp', 'doc', 'fmt', 'markdown', '-')

# The dump's records kept whole (`hir|`): what the checker admitted and recorded.
SUMMARY = ('admitted ', 'own_instances ', 'marks ', 'f8 ', 'index_calls ', 'lost_at ', 'proj_stops ', 'own_wheres ', 'reached ', 'last_call_id ')

TIMEOUT = 300


def limits():
    soft, hard = resource.getrlimit(resource.RLIMIT_AS)
    want = 4 << 30 if hard == resource.RLIM_INFINITY else min(4 << 30, hard)
    resource.setrlimit(resource.RLIMIT_AS, (want, hard))


# ---- import ----------------------------------------------------------------------------------

def form_import(a):
    """The checker unit tests' programs of a capture: each test's distinct programs (its
    thread's `front` inputs), single-file ones checked as programs (not the language server's
    modules nor `klc test`'s test programs: none of the checker tests' are)."""
    src = os.path.join(a.capture, 'front')
    if not os.path.isdir(src):
        sys.exit(f'unitgold.py: no {src} (cargo test with KLC_TEST_CAPTURE={a.capture})')
    rows, skipped = [], {}
    # (A test that checks the repository's own files, as some loop over tests/run: those
    # programs are the corpus', which the corpus gates judge.)
    repo = set()
    for d in ('tests', 'examples', 'lib', 'klk'):
        for r, _, fs in os.walk(os.path.join(REPO, d)):
            for f in fs:
                if f.endswith('.kl'):
                    repo.add(hashlib.sha256(open(os.path.join(r, f), 'rb').read()).digest())
    for t in sorted(os.listdir(src)):
        mod, test = t.rsplit('.', 1) if '.' in t else (t, t)
        if mod.split('.', 1)[0] in NOT_CHECKER:
            skipped[mod] = skipped.get(mod, 0) + 1
            continue
        metas = {}
        for ln in open(os.path.join(src, t, 'index.tsv')):
            d, meta = ln.rstrip('\n').split('\t', 1)
            metas[d] = meta.split('\t')
        n = 0
        for d in sorted(metas):
            path, target, mmio, module_ok, test_, c_library, files = metas[d]
            if module_ok != 'module_ok=false' or test_ != 'test=false' or files != 'files=':
                skipped['not a plain program'] = skipped.get('not a plain program', 0) + 1
                continue
            if hashlib.sha256(open(os.path.join(src, t, d + '.kl'), 'rb').read()).digest() in repo:
                skipped['a repository file'] = skipped.get('a repository file', 0) + 1
                continue
            n += 1
            rel = f'{mod}/{test}.{n}.kl'
            opts = ['--target', target, '--mmio', mmio.lower()]
            if c_library == 'c_library=true':
                opts.append('--lib')
            rows.append((rel, t, ' '.join(opts), open(os.path.join(src, t, d + '.kl'), 'rb').read()))
    os.makedirs(os.path.dirname(PROGRAMS), exist_ok=True)
    with open(PROGRAMS, 'wb') as f:
        f.write(b"# The checker unit tests' programs (klk/tools/unitgold.py import; SELF_HOSTING_PLAN \xc2\xa775):\n"
                b'# `== FILE<TAB>TEST<TAB>OPTIONS<TAB>BYTES`, then the text (BYTES bytes) and a newline.\n')
        for rel, t, opts, text in rows:
            f.write(f'== {rel}\t{t}\t{opts}\t{len(text)}\n'.encode() + text + b'\n')
    print(f'import: {len(rows)} programs of {len(set(r[1] for r in rows))} tests;', ', '.join(f'{k} {v}' for k, v in sorted(skipped.items())) or 'none skipped')
    return 0


# ---- judging -------------------------------------------------------------------------------

def programs():
    """[(FILE, TEST, OPTIONS, text)] of tests/unit/programs.txt."""
    b = open(PROGRAMS, 'rb').read()
    out, i = [], 0
    while i < len(b):
        j = b.index(b'\n', i)
        ln = b[i:j].decode()
        i = j + 1
        if ln.startswith('#') or not ln:
            continue
        if not ln.startswith('== '):
            sys.exit(f'unitgold.py: {PROGRAMS}: `{ln[:60]}` where a program\'s header should be')
        rel, test, opts, n = ln[3:].split('\t')
        out.append((rel, test, opts.split(), b[i:i + int(n)]))
        i += int(n) + 1
    return out


def jobs(a):
    """The programs, written under the scratch directory: [(FILE, TEST, OPTIONS)]."""
    out = []
    for rel, test, opts, text in programs():
        f = os.path.join(a.work, rel)
        os.makedirs(os.path.dirname(f), exist_ok=True)
        open(f, 'wb').write(text)
        out.append((rel, test, opts))
    return out


def cut(text):
    """fixedpoint.sh's cut (stages.py `dump_cut`): klc's tail from `diagnostics`, and
    borrow.rs's `inputs F` lines."""
    ls = text.split('\n')
    if 'diagnostics' in ls:
        ls = ls[:ls.index('diagnostics')]
    # (`at-hook diagnostics N` too: klk's `--dump-at D` counts the front end's diagnostics and
    # the pipeline's, not the warnings of the passes between (drops.tests/escapes.1.kl: klc 2,
    # klk 0; SELF_HOSTING_PLAN §75). The diagnostics themselves are the record's `err|`.)
    return [ln for ln in ls if ln and not ln.startswith(('inputs F', 'at-hook diagnostics '))]


SPAN = re.compile(r' span (\d+)-(\d+) ')


def own_records(ls):
    """The records of the program's own code (file 0: `file 0 base 0 len N`) and the
    summary records."""
    m = next((re.match(r'^file 0 base 0 len (\d+) ', ln) for ln in ls if ln.startswith('file 0 ')), None)
    size = int(m.group(1)) if m else 0
    out, keep = [], False
    for ln in ls:
        if not ln.startswith(' '):
            keep = False
            if ln.startswith(('fn ', 'struct ', 'enum ')):
                s = SPAN.search(ln)
                keep = bool(s) and int(s.group(1)) < size
            elif ln.startswith(SUMMARY):
                out.append(ln)
                continue
        if keep:
            out.append(ln)
    return out


def text_lines(b, a):
    t = b.decode(errors='replace').replace(a.work, '{work}').replace(REPO, '{repo}')
    if a.kind == 'klk':
        # (NIT 7: only the program-name prefix, not `klk` quoted from a program.)
        t = re.sub(r'^klk:', 'klc:', t, flags=re.M)
    ls = t.split('\n')
    if ls and ls[-1] == '':
        ls.pop()
    return ls


def record(a, rel, opts):
    path = os.path.join(a.work, rel)
    cwd, base = os.path.dirname(path), os.path.basename(path)
    # (Not the caller's KLC_*, KLK_* and KL_* variables: §81.7.)
    env = {k: v for k, v in os.environ.items() if not k.startswith(('KLC_', 'KLK_', 'KL_'))}
    if a.kind == 'klk':
        env['KLK_LIB'] = os.path.join(REPO, 'lib')
    pin = ['--pinned', '--libdir', os.path.join(REPO, 'lib')] if a.kind == 'klk' else []
    try:
        r = subprocess.run([a.compiler, 'build'] + pin + ['--emit-ll', '-o', os.devnull] + opts + [base], cwd=cwd, capture_output=True, timeout=TIMEOUT, preexec_fn=limits, env=env)
    except subprocess.TimeoutExpired:
        return ['status timeout']
    rec = [f'status {r.returncode}'] + ['err| ' + ln for ln in text_lines(r.stderr, a)]
    if r.returncode != 0:
        return rec
    dopts = [o for o in opts if o != '--lib'] + (['--lib'] if '--lib' in opts else [])
    if a.kind == 'klk':
        cmd = [a.compiler, 'build', '--pinned', '--libdir', os.path.join(REPO, 'lib'), '--dump-at', 'D', '-o', '-'] + dopts + [base]
    else:
        cmd = [a.compiler, 'dump-hir', '--raw', '--at', 'D'] + dopts + [base]
    try:
        d = subprocess.run(cmd, cwd=cwd, capture_output=True, timeout=TIMEOUT, preexec_fn=limits, env=env)
    except subprocess.TimeoutExpired:
        return rec + ['dump timeout']
    if d.returncode != 0:
        return rec + [f'dump status {d.returncode}'] + ['dump-err| ' + ln for ln in text_lines(d.stderr, a)[-5:]]
    ls = cut(d.stdout.decode(errors='replace'))
    digest = hashlib.sha256('\n'.join(ls).encode()).hexdigest()[:16]
    return rec + [f'dump D {len(ls)} {digest}'] + ['hir| ' + ln for ln in own_records(ls)]


def shard_of(rel):
    return os.path.join(EXPECT, 'unit-' + rel.split('/', 1)[0] + '.txt')


def read_shard(p):
    out, cur = {}, None
    if not os.path.exists(p):
        return out
    for ln in open(p, encoding='utf-8').read().split('\n'):
        if ln.startswith('== '):
            cur = ln[3:]
            out[cur] = []
        elif ln and cur is not None and not ln.startswith('#'):
            out[cur].append(ln)
    return out


HEAD = '''# Expected results ({shard}): klk/tools/unitgold.py writes this file (--update) and checks it;
# SELF_HOSTING_PLAN.md §75 says what each record holds (the checker unit tests' programs,
# tests/unit/programs.txt).
'''


def write_shard(p, recs):
    os.makedirs(EXPECT, exist_ok=True)
    with open(p, 'w', encoding='utf-8') as f:
        f.write(HEAD.format(shard=os.path.basename(p)[:-4]))
        for k in sorted(recs):
            f.write(f'\n== {k}\n')
            for ln in recs[k]:
                f.write(ln + '\n')


def form_check(a):
    a.compiler = os.path.abspath(a.compiler)
    if not os.access(a.compiler, os.X_OK):
        print(f'unitgold.py: no compiler at {a.compiler}', file=sys.stderr)
        return 2
    if a.kind == 'auto':
        a.kind = 'klk' if os.path.exists(os.path.join(os.path.dirname(a.compiler), 'klc-tools')) else 'klc'
    own_tmp = a.tmp is None
    a.work = os.path.realpath(a.tmp or tempfile.mkdtemp(prefix='kl-unitgold-'))
    js = [j for j in jobs(a) if (not a.match or any(m in j[0] for m in a.match)) and gold.wanted(a, 'unit ' + j[0], j[0])]
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        got = dict(zip([j[0] for j in js], ex.map(lambda j: record(a, j[0], j[2]), js)))
    full = not a.match and not a.update_keys
    stored = {}
    for p in sorted(set(os.path.join(EXPECT, f) for f in os.listdir(EXPECT) if f.startswith('unit-') and f.endswith('.txt')) | {shard_of(r) for r in got}):
        stored[p] = read_shard(p)
    changes = {}  # key -> (shard, lines or None: stale)
    for rel in sorted(got):
        p = shard_of(rel)
        want = stored[p].get('unit ' + rel)
        if want == got[rel]:
            continue
        changes['unit ' + rel] = (p, got[rel])
        print(f'DIFF unit {rel}' + (' (no stored record)' if want is None else ''))
        diff = gold.intraline(list(difflib.unified_diff(want or [], got[rel], 'stored', a.compiler, lineterm='', n=1)))
        for ln in diff[:a.diff_lines] if a.diff_lines else diff:
            print('  ' + ln)
    names = set('unit ' + rel for rel in got)
    for p, recs in stored.items():
        for k in recs:
            if k not in names and (full or k in a.update_keys):
                changes[k] = (p, None)
                print(f'STALE {os.path.relpath(p, REPO)}: `{k}` has no program')
    accepted, refused = gold.decide(a, 'unitgold.py', list(changes), {k: [k[len('unit '):]] for k in changes},
                                    existing={k for recs in stored.values() for k in recs})
    touched = set()
    for k in accepted:
        p, lines = changes[k]
        if lines is None:
            del stored[p][k]
        else:
            stored[p][k] = lines
        touched.add(p)
    for p in sorted(touched):
        if stored[p]:
            write_shard(p, stored[p])
        else:
            os.remove(p)
    if own_tmp:
        shutil.rmtree(a.work, ignore_errors=True)
    bad = len(changes) - len(accepted)
    clean = sum(1 for r in got.values() if r[0] == 'status 0')
    print(f'unitgold: {len(got)} programs ({clean} checked clean, {len(got) - clean} refused), {len(changes)} differ, '
          f'{len(accepted)} stored{" (an update REFUSED)" if refused else ""} ({a.kind} {a.compiler})')
    return 1 if bad else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest='cmd')
    s = sub.add_parser('import', help="the programs of a cargo test run's capture")
    s.add_argument('--capture', required=True)
    for s in (ap, sub.add_parser('check', help='judge a compiler (the default)')):
        s.add_argument('--compiler', default=os.environ.get('KLC', default_klc()))
        s.add_argument('--kind', choices=['auto', 'klc', 'klk'], default='auto')
        s.add_argument('--match', action='append', default=[])
        s.add_argument('--jobs', type=int, default=os.cpu_count() or 4)
        s.add_argument('--diff-lines', type=int, default=40)
        s.add_argument('--tmp', default=None, help='the scratch directory the programs are written to (default a new one, removed after)')
        gold.add_args(s)
    a = ap.parse_args()
    if a.cmd == 'import':
        return form_import(a)
    err = gold.check_args(a, 'unitgold.py')
    if err or a.against:
        print(err or 'unitgold.py: no --against (its records are text already)', file=sys.stderr)
        return 2
    return form_check(a)


if __name__ == '__main__':
    sys.exit(main())
