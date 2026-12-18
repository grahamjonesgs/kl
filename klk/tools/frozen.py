#!/usr/bin/env python3
"""klc's frozen answers on generated and outside inputs (SELF_HOSTING_PLAN §81, h2's preparation):
the answers the comparison forms took from the Rust klc that neither expect.py (the repository's
corpus), unitgold.py (the checker unit tests' programs) nor lspgold.py (the language server)
store. Recorded once with klc, while it is the reference, and checked against any compiler, so
that after h2 these forms' inputs are judged with klk alone.

  klk/tools/frozen.py [--compiler K] [--kind auto|klc|klk] [--only F,...] [--match TEXT]...
                      [--every N] [--update] [--twice] [--jobs N] [--list] [--tmp DIR]

The families (tests/expect/frozen-FAMILY.txt; one line a job: `KEY<TAB>FIELD<TAB>...`, sorted):

  probes   SH5's probe corpus (~/.cache/kl-sh5-corpus; the digests are klk/tools/sh5-corpus.lst,
           the probes themselves are outside the repository): `build --emit-ll -o -` at
           x86_64-linux (sh5.py's probe jobs): `s` the status, `e` stderr's digest, `i` the IR's
           (FNV-1a). Skipped, and said so, where the corpus isn't there
  ownmut   SH5m's seeded ownership mutants of tests/run (ownmut.py gen at its pinned seed; the
           judge's jobs: the program's x86_64-linux, every 8th also at klausscpu-linux): the
           same fields. Under `--kind klk` also `klk check`, whose status and stderr must be the
           stored build's (ownmut.py judge's rule)
  fmtmut   sh6.py fmt-mut's kind of mutant (sh6.py `mutate`, one to three times), one of each
           .kl file of the repository under 60,000 bytes, seeded by its path: `fmt --stdin`'s
           `s`, `o` stdout's digest, `e` stderr's; where it formats, the output formatted
           again must be itself (the property, not stored)
  mdmut    `doc --markdown` (hidden) on lib/'s doc comments and one mutant of each (sh6.py md's
           inputs but the repository's prose .md files, which change with every plan edit, and
           tests/doc/md, which expect.py's doc family stores): `s`, `o`, `e`
  genboard `gen-board` on frozen copies of ../klaussCPU/MMIO_MAP.md and lib/board.overrides
           (tests/genboard/), an empty map, empty overrides, sh6.py gen-board's 200 seeded
           mutants of the two, and the usage errors: `s`, `o`, `e`

Digests are sha256's first 12 hex digits of the output with this checkout's path `{repo}` and
the run's directory `{tmp}` masked, and klk's name read as klc's (`--kind klk`, expect.py's
`named`). A difference prints the stored and the new line and the new stderr's first lines
(what a reviewer judges). Exit 0 when everything matches, 1 on a difference, 2 when the harness
fails. `--update` stores what the compiler gives.
"""
import argparse
import concurrent.futures as cf
import hashlib
import os
import random
import re
import shutil
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import expect  # noqa: E402
import sh6  # noqa: E402

REPO = expect.REPO


def default_klc():
    """The compiler by default: the Rust klc while there is one, else bootstrap/build.sh's
    build/klc (after h2, SELF_HOSTING_PLAN §81)."""
    k = os.path.join(REPO, 'target/release/klc')
    return k if os.path.exists(k) else os.path.join(REPO, 'build/klc')
EXPECT = expect.EXPECT
FAMILIES = ['probes', 'ownmut', 'fmtmut', 'mdmut', 'genboard']
GENBOARD = os.path.join(REPO, 'tests/genboard')
SH5_CORPUS = os.path.expanduser('~/.cache/kl-sh5-corpus')


def sha12(b):
    return expect.sha(b)[:12]


class Ctx(expect.Ctx):
    pass


class Job:
    def __init__(self, family, key, fn):
        self.family, self.key, self.fn = family, key, fn


class Res:
    def __init__(self, fields, show=b'', also=None, skip=None, problem=None):
        self.fields = fields
        self.show = show
        self.also = also
        self.skip = skip
        self.problem = problem


def masked(ctx, b, jd=None):
    if jd:
        b = b.replace(jd.encode(), b'{tmp}')
    return expect.named(ctx, expect.subs_of(ctx, b))


def build_res(ctx, path, opts, jd, check=True):
    """`build F --emit-ll -o - OPTS` in F's directory: s, e, i."""
    st, out, err = expect.kl(ctx, ['build', os.path.basename(path), '--emit-ll', '-o', '-'] + opts, os.path.dirname(path), read=expect.OUT_MAX)
    err = masked(ctx, err, jd)
    ir = expect.fnv1a(masked(ctx, out, jd)) if st == 0 and out else '-'
    fields = [f's {st}', f'e {sha12(err) if err else "-"}', f'i {ir}']
    also = None
    if ctx.kind == 'klk' and check:
        # (ownmut.py judge: `klk check` gives the build's status and stderr.)
        cst, _, cerr = expect.kl(ctx, ['check', os.path.basename(path)] + opts, os.path.dirname(path))
        cerr = masked(ctx, cerr, jd)
        also = [f's {cst}', f'e {sha12(cerr) if cerr else "-"}']
    return Res(fields, err, also)


# ---- probes ----------------------------------------------------------------------------------

def jobs_probes(ctx):
    lst = os.path.join(REPO, 'klk/tools/sh5-corpus.lst')
    names = os.path.join(SH5_CORPUS, 'probes.lst')
    if not os.path.exists(names):
        return [Job('probes', 'probes', lambda c, jd: Res([], skip=f'no probe corpus at {SH5_CORPUS}'))]
    ds = [ln.strip() for ln in open(lst) if ln.strip() and not ln.startswith('#')]
    nm = {}
    for ln in open(names):
        d, r = ln.split(' ', 1)
        nm[d] = os.path.basename(r.strip())
    out = []
    for d in ds:
        p = os.path.join(SH5_CORPUS, 'probes', d, nm[d])

        def fn(c, jd, p=p):
            return build_res(c, p, ['--target', 'x86_64-linux'], jd, check=False)
        out.append(Job('probes', 'p-' + d, fn))
    return out


# ---- ownmut ----------------------------------------------------------------------------------

_OWNMUT = {}
_LOCK = threading.Lock()


def jobs_ownmut(ctx):
    import ownmut
    d = os.path.join(ctx.tmp, 'ownmut')
    with _LOCK:
        if 'jobs' not in _OWNMUT:
            out = sys.stdout
            sys.stdout = open(os.devnull, 'w')
            try:
                ownmut.gen(ownmut.SEED, d, ownmut.PER)
            finally:
                sys.stdout.close()
                sys.stdout = out
            # Every mutant at x86_64-linux and about one in eight also at klausscpu-linux, chosen by
            # its id's digest (ownmut.py's every-8th by position moved when the corpus grew).
            _OWNMUT['jobs'] = [(p, o, m) for p, o, m in ownmut.mutant_jobs(d, 1)[1]
                               if o[1] != 'klausscpu-linux' or int(hashlib.sha256(f'{m} linux'.encode()).hexdigest()[:8], 16) % 8 == 0]
    out = []
    for path, opts, mid in _OWNMUT['jobs']:
        out.append(Job('ownmut', f'{mid} {opts[1]}', lambda c, jd, path=path, opts=opts: build_res(c, path, opts, os.path.dirname(path))))
    return out


# ---- fmtmut ----------------------------------------------------------------------------------

def repo_kl_files():
    out = []
    for r, ds, fs in os.walk(REPO):
        ds[:] = sorted(x for x in ds if x not in ('target', '.git', 'node_modules', 'build'))
        out += [os.path.join(r, f) for f in sorted(fs) if f.endswith('.kl')]
    return out


def seeded(rel, what):
    return random.Random(f'{rel} {what} {sh6.MUT_SEED}')


def fmt_res(ctx, text, jd):
    st, out, err = expect.kl(ctx, ['fmt', '--stdin'], jd, inp=text, read=expect.OUT_MAX)
    err = masked(ctx, err, jd)
    problem = None
    if st == 0:
        st2, out2, err2 = expect.kl(ctx, ['fmt', '--stdin'], jd, inp=out, read=expect.OUT_MAX)
        if (st2, out2, err2) != (0, out, b''):
            problem = f'not idempotent: formatting the output again gives status {st2}, {"the same" if out2 == out else "another"} output'
    return Res([f's {st}', f'o {sha12(out) if out else "-"}', f'e {sha12(err) if err else "-"}'], err + b'\n' + out[:600], problem=problem)


def jobs_fmtmut(ctx):
    out = []
    for p in repo_kl_files():
        if os.path.getsize(p) >= 60000:
            continue
        rel = os.path.relpath(p, REPO)
        rng = seeded(rel, 'fmt')
        m = open(p, 'rb').read()
        for _ in range(1 + rng.randrange(3)):
            m = sh6.mutate(rng, m)
        out.append(Job('fmtmut', rel, lambda c, jd, m=m: fmt_res(c, m, jd)))
    return out


# ---- mdmut -----------------------------------------------------------------------------------

def md_res(ctx, text, jd):
    f = os.path.join(jd, 'in.md')
    open(f, 'wb').write(text)
    st, out, err = expect.kl(ctx, ['doc', '--markdown', f], jd, read=expect.OUT_MAX)
    out, err = masked(ctx, out, jd), masked(ctx, err, jd)
    return Res([f's {st}', f'o {sha12(out) if out else "-"}', f'e {sha12(err) if err else "-"}'], err + b'\n' + out[:600])


def jobs_mdmut(ctx):
    out = []
    for f in sorted(os.listdir(os.path.join(REPO, 'lib'))):
        if not f.endswith('.kl'):
            continue
        for i, c in enumerate(sh6.doc_comments(os.path.join(REPO, 'lib', f))):
            name = f'lib/{f}#doc{i}'
            t = c.encode()
            out.append(Job('mdmut', name, lambda c_, jd, t=t: md_res(c_, t, jd)))
            if len(t) < 20000:
                m = sh6.mutate(seeded(name, 'md'), t)
                out.append(Job('mdmut', name + '#mut', lambda c_, jd, m=m: md_res(c_, m, jd)))
    return out


# ---- genboard --------------------------------------------------------------------------------

def board_cases():
    """sh6.py gen-board's cases, on the frozen inputs."""
    mmio = open(os.path.join(GENBOARD, 'MMIO_MAP.md'), 'rb').read()
    ov = open(os.path.join(GENBOARD, 'board.overrides'), 'rb').read()
    cases = [('real', mmio, ov), ('empty map', b'', ov), ('empty overrides', mmio, b'')]
    rng = random.Random(sh6.MUT_SEED)
    for k in range(sh6.BOARD_MUT_COUNT):
        lines_m, lines_o = mmio.split(b'\n'), ov.split(b'\n')
        which = rng.randrange(3)
        for _ in range(1 + rng.randrange(3)):
            tgt = lines_o if which == 1 else lines_m
            if not tgt:
                break
            i = rng.randrange(len(tgt))
            op = rng.randrange(5)
            if op == 0:
                del tgt[i]
            elif op == 1:
                tgt.insert(i, tgt[i])
            elif op == 2:
                tgt[i] = re.sub(rb'0x[0-9A-Fa-f]+', lambda m: b'0x%X' % rng.randrange(1 << 16), tgt[i])
            elif op == 3:
                tgt[i] = re.sub(rb'\b\d+\b', lambda m: b'%d' % rng.randrange(70), tgt[i], count=1)
            else:
                tgt[i] = sh6.mutate(rng, tgt[i])
        cases.append((f'mut{k:03d}', b'\n'.join(lines_m), b'\n'.join(lines_o)))
    return cases, mmio, ov


def board_res(ctx, jd, m, o, args):
    open(os.path.join(jd, 'MMIO_MAP.md'), 'wb').write(m)
    open(os.path.join(jd, 'board.overrides'), 'wb').write(o)
    st, out, err = expect.kl(ctx, ['gen-board'] + args, jd, read=expect.OUT_MAX)
    out, err = masked(ctx, out, jd), masked(ctx, err, jd)
    return Res([f's {st}', f'o {sha12(out) if out else "-"}', f'e {sha12(err) if err else "-"}'], err + b'\n' + out[:600])


def jobs_genboard(ctx):
    if not os.path.exists(os.path.join(GENBOARD, 'MMIO_MAP.md')):
        return [Job('genboard', 'genboard', lambda c, jd: Res([], skip='no tests/genboard/MMIO_MAP.md'))]
    cases, mmio, ov = board_cases()
    out = [Job('genboard', name, lambda c, jd, m=m, o=o: board_res(c, jd, m, o, ['MMIO_MAP.md', 'board.overrides'])) for name, m, o in cases]
    for args in ([], ['MMIO_MAP.md'], ['missing.md', 'board.overrides'], ['MMIO_MAP.md', 'missing'], ['MMIO_MAP.md', 'board.overrides', 'extra'], ['--frob']):
        out.append(Job('genboard', 'usage ' + ' '.join(args), lambda c, jd, args=args: board_res(c, jd, mmio, ov, args)))
    return out


JOBS = {'probes': jobs_probes, 'ownmut': jobs_ownmut, 'fmtmut': jobs_fmtmut, 'mdmut': jobs_mdmut, 'genboard': jobs_genboard}


# ---- the stored lines ------------------------------------------------------------------------

def shard_path(fam):
    return os.path.join(EXPECT, f'frozen-{fam}.txt')


def read_shard(fam):
    out = {}
    p = shard_path(fam)
    if os.path.exists(p):
        for ln in open(p, encoding='utf-8').read().split('\n'):
            if ln and not ln.startswith('#'):
                k, *f = ln.split('\t')
                out[k] = f
    return out


HEAD = '''# klc's frozen answers ({fam}): klk/tools/frozen.py writes this file (--update) and checks it;
# its docstring and SELF_HOSTING_PLAN.md §81 say what the fields are. KEY<TAB>FIELD...
'''


def write_shard(fam, recs):
    with open(shard_path(fam), 'w', encoding='utf-8') as f:
        f.write(HEAD.format(fam=fam))
        for k in sorted(recs):
            f.write(k + '\t' + '\t'.join(recs[k]) + '\n')


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--compiler', default=os.environ.get('KLC', default_klc()))
    ap.add_argument('--kind', choices=['auto', 'klc', 'klk'], default='auto')
    ap.add_argument('--only', default=','.join(FAMILIES))
    ap.add_argument('--match', action='append', default=[])
    ap.add_argument('--every', type=int, default=1)
    ap.add_argument('--jobs', type=int, default=os.cpu_count() or 4)
    ap.add_argument('--update', action='store_true')
    ap.add_argument('--twice', action='store_true')
    ap.add_argument('--list', action='store_true')
    ap.add_argument('--tmp', default=None)
    ap.add_argument('--keep-tmp', action='store_true')
    ap.add_argument('--show-lines', type=int, default=12)
    a = ap.parse_args()
    a.compiler = os.path.abspath(a.compiler)
    if not os.access(a.compiler, os.X_OK):
        print(f'frozen.py: no compiler at {a.compiler}', file=sys.stderr)
        return 2
    if a.kind == 'auto':
        a.kind = 'klk' if os.path.exists(os.path.join(os.path.dirname(a.compiler), 'klc-tools')) else 'klc'
    fams = [f for f in a.only.split(',') if f]
    for f in fams:
        if f not in JOBS:
            print(f'frozen.py: no family `{f}` ({", ".join(FAMILIES)})', file=sys.stderr)
            return 2
    own_tmp = a.tmp is None
    a.tmp = os.path.realpath(a.tmp or tempfile.mkdtemp(prefix='kl-frozen-'))
    os.makedirs(a.tmp, exist_ok=True)
    os.umask(0o022)
    ctx = Ctx(a)
    expect.fnv_setup(a.tmp)
    t0 = time.time()
    all_jobs = []
    for f in fams:
        all_jobs += JOBS[f](ctx)
    keys = set()
    for j in all_jobs:
        if (j.family, j.key) in keys:
            print(f'frozen.py: two jobs with the key `{j.key}` ({j.family})', file=sys.stderr)
            return 2
        keys.add((j.family, j.key))
    jobs = [j for j in all_jobs if not a.match or any(m in j.key for m in a.match)]
    jobs = [j for i, j in enumerate(jobs) if i % a.every == 0]
    if a.list:
        for j in jobs:
            print(f'frozen-{j.family}\t{j.key}')
        return 0
    full = not a.match and a.every == 1
    print(f'frozen.py: {len(jobs)} jobs ({", ".join(fams)}), {a.compiler} ({a.kind}), {a.jobs} at a time', file=sys.stderr)
    done = [0]
    lock = threading.Lock()

    def one(i):
        j = jobs[i]
        outs = []
        for k in range(2 if a.twice else 1):
            jd = os.path.join(a.tmp, 'j', f'{i}.{k}')
            os.makedirs(jd)
            try:
                r = j.fn(ctx, jd)
            except Exception as e:  # noqa: BLE001
                r = Res([f'HARNESS {type(e).__name__}: {e}'])
            if not a.keep_tmp:
                shutil.rmtree(jd, ignore_errors=True)
            outs.append(r)
        with lock:
            done[0] += 1
            if done[0] % 1000 == 0:
                print(f'frozen.py: {done[0]} of {len(jobs)} ({time.time() - t0:.0f} s)', file=sys.stderr)
        return outs
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        got = list(ex.map(one, range(len(jobs))))
    elapsed = time.time() - t0
    stored = {f: read_shard(f) for f in fams}
    diffs, unstable, harness, problems, skipped = [], [], [], [], {}
    for j, outs in zip(jobs, got):
        r = outs[0]
        if r.skip:
            skipped[r.skip] = skipped.get(r.skip, 0) + 1
            continue
        if any(x.startswith('HARNESS ') for x in r.fields):
            harness.append(f'HARNESS {j.family} {j.key}: {r.fields[-1]}')
            continue
        if a.twice and outs[1].fields != r.fields:
            unstable.append(f'UNSTABLE {j.family} {j.key}: {" ".join(r.fields)} | {" ".join(outs[1].fields)}')
        if r.problem:
            problems.append(f'PROPERTY {j.family} {j.key}: {r.problem}')
        old = stored[j.family].get(j.key)
        if a.update:
            stored[j.family][j.key] = r.fields
            continue
        show = '\n'.join('    ' + x for x in r.show.decode('utf-8', 'replace').split('\n')[:a.show_lines] if x)
        if old is None:
            diffs.append(f'NEW {j.family} {j.key}: {" ".join(r.fields)} (no expectation stored: run with --update)')
        elif old != r.fields:
            diffs.append(f'DIFF {j.family} {j.key}: stored {" ".join(old)}, now {" ".join(r.fields)}\n{show}')
        if r.also is not None and old is not None and r.also != old[:2]:
            diffs.append(f'DIFF {j.family} {j.key}: `check` gives {" ".join(r.also)}, the build {" ".join(old[:2])}')
    stale = []
    if full:
        for f in fams:
            if any(x.family == f and x.key == f for x in all_jobs):
                continue  # (a skipped family)
            for k in list(stored[f]):
                if (f, k) not in keys:
                    stale.append(f'STALE {f} {k}: stored, but no job has this key')
                    if a.update:
                        del stored[f][k]
    if a.update:
        for f in fams:
            if any(j.family == f and j.key != f for j in jobs):
                write_shard(f, stored[f])
    for x in diffs + stale + unstable + problems + harness:
        print(x)
    n_bad = len(diffs) + len(unstable) + len(problems) + len(harness) + (0 if a.update else len(stale))
    size = sum(os.path.getsize(shard_path(f)) for f in fams if os.path.exists(shard_path(f)))
    print(f'frozen.py: {len(jobs)} jobs {"stored" if a.update else "checked"}; {len(diffs)} differ, {len(stale)} stale, {len(unstable)} unstable, '
          f'{len(problems)} property failures, {len(harness)} harness failures; {elapsed:.0f} s; the shards {size / 1e6:.2f} MB', flush=True)
    for why, n in sorted(skipped.items()):
        print(f'frozen.py: {n} jobs skipped: {why}')
    if own_tmp and not a.keep_tmp:
        shutil.rmtree(a.tmp, ignore_errors=True)
    if harness:
        return 2
    return 1 if n_bad else 0


if __name__ == '__main__':
    sys.exit(main())
