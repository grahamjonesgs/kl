#!/usr/bin/env python3
"""klc's frozen answers on generated and outside inputs (SELF_HOSTING_PLAN §81, h2's preparation):
the answers the comparison forms took from the Rust klc that neither expect.py (the repository's
corpus), unitgold.py (the checker unit tests' programs) nor lspgold.py (the language server)
store. Recorded once with the Rust klc, while it was the reference, and checked against a klc,
so that since h2 (§85) these forms' inputs are judged with klk alone.

  klk/tools/frozen.py [--compiler K] [--only F,...] [--match TEXT]...
                      [--every N] [--update KEY... | --update-all [--force]] [--against K0]
                      [--no-probes] [--ensure-corpus] [--twice] [--jobs N] [--list] [--tmp DIR]

The families (tests/expect/frozen-FAMILY.txt; one line a job: `KEY<TAB>FIELD<TAB>...`, sorted):

  probes   SH5's probe corpus (tests/frozen/sh5-corpus.tar.xz, unpacked into ~/.cache/kl-sh5-corpus;
           the digests are klk/tools/sh5-corpus.lst): `build --emit-ll -o -` at
           x86_64-linux (stages.py's probe_jobs): `s` the status, `e` stderr's digest, `i` the IR's
           (FNV-1a). The corpus is checked against tests/expect/frozen-probes.source (its tree's
           digest) and, where it is missing, unpacked from the repository's archive named there (its
           sha256 checked on every run: a different archive FAILS); a missing or different corpus FAILS, unless --no-probes (a warning)
  ownmut   SH5m's seeded ownership mutants of tests/run (ownmut.py gen at its pinned seed; the
           judge's jobs: the program's x86_64-linux, every 8th also at klausscpu-linux): the
           same fields; also `check`, whose status and stderr must be the stored build's (the
           rule of ownmut.py's judge, gone at h2)
  fmtmut   sh6.py fmt-mut's kind of mutant (sh6.py `mutate`, one to three times), one of each
           .kl file of the repository under 60,000 bytes, seeded by its path (klk's own sources,
           klk/*.kl and klk/tools/*.kl, from their frozen copies, tests/fmtmut/klk-sources.txt,
           so that the records don't move with every compiler commit): `fmt --stdin`'s
           `s`, `o` stdout's digest, `e` stderr's; where it formats, the output formatted
           again must be itself (the property, not stored)
  mdmut    `doc --markdown` (hidden) on lib/'s doc comments and one mutant of each (sh6.py md's
           inputs but the repository's prose .md files, which change with every plan edit, and
           tests/doc/md, which expect.py's doc family stores), and frozen copies of two of the
           guide's chapters (tests/mdmut: emphasis, links, lists, tables) whole and three
           mutants of each: `s`, `o`, `e`
  genboard `gen-board` on frozen copies of ../klaussCPU/MMIO_MAP.md and lib/board.overrides
           (tests/genboard/), an empty map, empty overrides, sh6.py gen-board's 200 seeded
           mutants of the two, and the usage errors: `s`, `o`, `e`

Digests are sha256's first 12 hex digits of the output with this checkout's path `{repo}` and
the run's directory `{tmp}` masked, and the word `klk` read as `klc` (`named`). A difference
prints the stored and the new line and the new stderr's and output's first lines; with
`--against K0` (a previous build) the job run again with K0 and K in full (the stderr, the
output, the IR themselves) as one diff. Exit 0 when everything matches, 1 on a
difference, 2 when the harness fails. `--update KEY...` (KEY or `FAMILY KEY`) stores what the
compiler gives for those records, `--update-all` for the run's changes (new records
only: a changed one, or past --max-changes, is refused unless --force), each change printed first (SELF_HOSTING_PLAN §81.7).
"""
import argparse
import concurrent.futures as cf
import hashlib
import os
import random
import re
import shutil
import sys
import tarfile
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import expect  # noqa: E402
import gold  # noqa: E402
import sh6  # noqa: E402

REPO = expect.REPO


from klpaths import as_on_the_pc, default_klc  # noqa: E402 (one copy, §81.7)
EXPECT = expect.EXPECT
FAMILIES = ['probes', 'ownmut', 'fmtmut', 'mdmut', 'genboard']
GENBOARD = os.path.join(REPO, 'tests/genboard')
SH5_CORPUS = os.path.expanduser('~/.cache/kl-sh5-corpus')
# Where the probe corpus comes from (§81.7, the h2prep review's MAJOR-1): its archive's path and
# sha256, and the digest of the unpacked tree.
CORPUS_SOURCE = os.path.join(EXPECT, 'frozen-probes.source')
# klk's own sources (klk/*.kl, klk/tools/*.kl), frozen for fmtmut (§81.7, MAJOR-2).
FMT_FROZEN = os.path.join(REPO, 'tests/fmtmut/klk-sources.txt')
# Prose with emphasis, links and lists for mdmut (§81.7, NIT-1): frozen copies of two of the
# guide's chapters (docs/guide at 58ed6697).
MD_FROZEN = os.path.join(REPO, 'tests/mdmut')


def sha12(b):
    return expect.sha(b)[:12]


class Ctx(expect.Ctx):
    """expect.py's, with fields open: the frozen programs are older than `pub` on a field (PF3,
    SELF_HOSTING_PLAN §161) and are kept as they were."""

    def __init__(self, *args, **kw):
        super().__init__(*args, **kw)
        self.env = dict(self.env, KLC_OPEN_FIELDS='1')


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


def dig(tag, b, ir=False):
    """A field: TAG and the output's digest (sha256's first 12 hex digits; the IR's FNV-1a), `-`
    for none; in full mode (--against) the output itself, as lines."""
    if gold.full():
        return expect.text(tag, b) or [f'{tag} -']
    if not b:
        return [f'{tag} -']
    return [f'{tag} {expect.fnv1a(b) if ir else sha12(b)}']


_QUOTED = re.compile(rb'^ *[0-9]* *\|')


def named(b):
    """The word `klk` read as `klc` (not a path's `klk/`, nor in a diagnostic's quoted source
    lines `NNN | ...`), as the digests were stored. klc has said `klc` itself since P9, so this
    now touches only a program's own text that a message echoes (the frozen copies of klk's
    sources hold `"klk ..."` strings); expect.py stores what klc writes as it is."""
    return b''.join(ln if _QUOTED.match(ln) else re.sub(rb'(?<![/\w.-])klk(?![/\w-])', b'klc', ln)
                    for ln in b.splitlines(keepends=True))


def masked(ctx, b, jd=None):
    if jd:
        b = b.replace(jd.encode(), b'{tmp}')
    return named(expect.subs_of(ctx, b))


def build_res(ctx, path, opts, jd, check=True):
    """`build F --emit-ll -o - OPTS` in F's directory: s, e, i."""
    st, out, err = expect.kl(ctx, ['build', os.path.basename(path), '--emit-ll', '-o', '-'] + opts, os.path.dirname(path), read=expect.OUT_MAX)
    err = masked(ctx, err, jd)
    fields = [f's {st}'] + dig('e', err) + dig('i', masked(ctx, out, jd) if st == 0 else b'', ir=True)
    also = None
    if check:
        # (ownmut.py judge's rule: `check` gives the build's status and stderr.)
        cst, _, cerr = expect.kl(ctx, ['check', os.path.basename(path)] + opts, os.path.dirname(path))
        cerr = masked(ctx, cerr, jd)
        also = [f's {cst}', f'e {sha12(cerr) if cerr else "-"}']
    return Res(fields, err, also)


# ---- probes ----------------------------------------------------------------------------------

def corpus_source():
    out = {}
    for ln in open(CORPUS_SOURCE, encoding='utf-8'):
        if ln.strip() and not ln.startswith('#'):
            k, v = ln.split(None, 1)
            out[k] = v.strip()
    return out


def corpus_tree(root):
    """The digest of an unpacked corpus: each file's path (from ROOT) and sha256, sorted, of
    probes.lst and the probes/ tree. (count, digest)."""
    h = hashlib.sha256()
    n = 0
    paths = ['probes.lst'] if os.path.isfile(os.path.join(root, 'probes.lst')) else []
    for r, ds, fs in os.walk(os.path.join(root, 'probes')):
        ds.sort()
        paths += [os.path.relpath(os.path.join(r, f), root) for f in sorted(fs)]
    for p in sorted(paths):
        h.update(p.encode('utf-8', 'surrogateescape') + b'\0' + hashlib.sha256(open(os.path.join(root, p), 'rb').read()).digest())
        n += 1
    return n, h.hexdigest()


def file_sha256(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


def ensure_corpus(log=print):
    """The probe corpus in ~/.cache/kl-sh5-corpus, as frozen-probes.source describes it: the
    repository's archive (tests/frozen/sh5-corpus.tar.xz) checked against its sha256, then the
    corpus checked where it is (its tree's digest), else unpacked from the archive. None when it
    is ready, else why not (a gate failure: §81.7)."""
    src = corpus_source()
    want_n, want_tree = int(src['files']), src['tree']
    archive = os.environ.get('KL_SH5_CORPUS_ARCHIVE') or os.path.join(REPO, src['archive'])
    if not os.path.exists(archive):
        return (f'no probe corpus archive at {archive} ({os.path.relpath(CORPUS_SOURCE, REPO)}; '
                f'KL_SH5_CORPUS_ARCHIVE names another copy)')
    if os.path.getsize(archive) != int(src['bytes']):
        return f'the archive {archive} has {os.path.getsize(archive)} bytes, not {src["bytes"]} ({os.path.relpath(CORPUS_SOURCE, REPO)})'
    d = file_sha256(archive)
    if d != src['sha256']:
        return f'the archive {archive} has sha256 {d}, not {src["sha256"]} ({os.path.relpath(CORPUS_SOURCE, REPO)})'
    if os.path.exists(os.path.join(SH5_CORPUS, 'probes.lst')):
        n, d = corpus_tree(SH5_CORPUS)
        if (n, d) != (want_n, want_tree):
            return (f'the probe corpus at {SH5_CORPUS} is not the one the records were made from: {n} files, tree {d[:16]}; '
                    f'{CORPUS_SOURCE} says {want_n} files, tree {want_tree[:16]}. Move {SH5_CORPUS}/probes and probes.lst aside '
                    f'and run again to unpack {archive}')
        return None
    if os.path.exists(os.path.join(SH5_CORPUS, 'probes')):
        return f'{SH5_CORPUS}/probes is there but probes.lst is not (a partial corpus): move it aside and run again to unpack {archive}'
    log(f'frozen.py: unpacking the probe corpus from {archive} into {SH5_CORPUS}')
    parent = os.path.dirname(SH5_CORPUS)
    os.makedirs(parent, exist_ok=True)
    tmp = tempfile.mkdtemp(prefix='kl-sh5-corpus.unpack-', dir=parent)
    try:
        with tarfile.open(archive, 'r:xz') as t:
            # (Python before 3.12, a Mac's 3.9, may not know `filter`; the archive is the repository's own.)
            t.extractall(tmp, **({'filter': 'data'} if hasattr(tarfile, 'data_filter') else {}))
        got = os.path.join(tmp, os.path.basename(SH5_CORPUS))
        n, dg = corpus_tree(got)
        if (n, dg) != (want_n, want_tree):
            return f'the archive {archive} unpacks to {n} files, tree {dg[:16]}, not {want_n} files, tree {want_tree[:16]}'
        os.makedirs(SH5_CORPUS, exist_ok=True)
        os.rename(os.path.join(got, 'probes'), os.path.join(SH5_CORPUS, 'probes'))
        os.rename(os.path.join(got, 'probes.lst'), os.path.join(SH5_CORPUS, 'probes.lst'))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    return None


def jobs_probes(ctx):
    lst = os.path.join(REPO, 'klk/tools/sh5-corpus.lst')
    names = os.path.join(SH5_CORPUS, 'probes.lst')
    if ctx.no_probes:
        return [Job('probes', 'probes', lambda c, jd: Res([], skip='--no-probes'))]
    why = ensure_corpus()
    if why:
        print(f'frozen.py: FAIL: the probes: {why} (--no-probes leaves them out, loudly)', flush=True)
        return [Job('probes', 'probes', lambda c, jd, why=why: Res([f'HARNESS NoCorpus: {why}']))]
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
    return Res([f's {st}'] + dig('o', out) + dig('e', err), err + b'\n' + out[:600], problem=problem)


def frozen_sources():
    """tests/fmtmut/klk-sources.txt: {path: bytes} (tests/unit/programs.txt's form)."""
    out = {}
    b = open(FMT_FROZEN, 'rb').read()
    i = 0
    while i < len(b):
        j = b.index(b'\n', i)
        ln = b[i:j]
        i = j + 1
        if ln.startswith(b'#') or not ln:
            continue
        assert ln.startswith(b'== '), ln
        path, n = ln[3:].decode().rsplit('\t', 1)
        out[path] = b[i:i + int(n)]
        i += int(n) + 1
    return out


def is_klk_source(rel):
    """klk's own sources (the compiler's and the tools' modules), not its test programs."""
    return re.fullmatch(r'klk/[^/]+\.kl|klk/tools/[^/]+\.kl', rel) is not None


def jobs_fmtmut(ctx):
    """One mutant of each .kl file under 60,000 bytes; klk's own sources from their frozen copies
    (§81.7: their records must not change with every compiler commit; a new klk module adds none)."""
    out = []
    srcs = [(os.path.relpath(p, REPO), None) for p in repo_kl_files() if not is_klk_source(os.path.relpath(p, REPO)) and os.path.getsize(p) < 60000]
    srcs += sorted(frozen_sources().items())
    for rel, text in sorted(srcs):
        rng = seeded(rel, 'fmt')
        m = text if text is not None else open(os.path.join(REPO, rel), 'rb').read()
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
    return Res([f's {st}'] + dig('o', out) + dig('e', err), err + b'\n' + out[:600])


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
    # The frozen prose (emphasis, strong, links, lists, code, tables), whole and three mutants of each.
    for f in sorted(os.listdir(MD_FROZEN)):
        if not f.endswith('.md'):
            continue
        name = f'tests/mdmut/{f}'
        t = open(os.path.join(MD_FROZEN, f), 'rb').read()
        out.append(Job('mdmut', name, lambda c_, jd, t=t: md_res(c_, t, jd)))
        for k in range(3):
            m = sh6.mutate(seeded(name, f'md{k}'), t)
            out.append(Job('mdmut', f'{name}#mut{k}', lambda c_, jd, m=m: md_res(c_, m, jd)))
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
    return Res([f's {st}'] + dig('o', out) + dig('e', err), err + b'\n' + out[:600])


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


_CTXS = {}
_CL = threading.Lock()


def run_full(a, compiler, j, tag):
    """--against: job J with COMPILER in full mode (gold.full()): its fields as lines."""
    with _CL:
        if compiler not in _CTXS:
            c = Ctx(gold.other(a, compiler))
            c.no_probes = a.no_probes
            _CTXS[compiler] = c
        ctx = _CTXS[compiler]
    jd = tempfile.mkdtemp(prefix=f'against-{tag}-', dir=a.tmp)
    try:
        r = j.fn(ctx, jd)
        return list(r.fields)
    finally:
        shutil.rmtree(jd, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--compiler', default=os.environ.get('KLC', default_klc()))
    ap.add_argument('--only', default=','.join(FAMILIES))
    ap.add_argument('--match', action='append', default=[])
    ap.add_argument('--every', type=int, default=1)
    ap.add_argument('--jobs', type=int, default=os.cpu_count() or 4)
    ap.add_argument('--twice', action='store_true')
    ap.add_argument('--list', action='store_true')
    ap.add_argument('--tmp', default=None)
    ap.add_argument('--keep-tmp', action='store_true')
    ap.add_argument('--show-lines', type=int, default=12)
    ap.add_argument('--diff-lines', type=int, default=40, help='(--against\'s companions: lines of a NEW record shown)')
    ap.add_argument('--no-probes', action='store_true',
                    help='leave the probes out (loudly): without it a missing or different probe corpus fails the run')
    ap.add_argument('--ensure-corpus', action='store_true', help='only check the probe corpus, unpacking it from its archive where it is missing; exit 0 when it is ready')
    gold.add_args(ap)
    a = ap.parse_args()
    as_on_the_pc()
    if a.ensure_corpus:
        why = ensure_corpus()
        print(f'frozen.py: FAIL: {why}' if why else f'frozen.py: the probe corpus at {SH5_CORPUS} is the stored one')
        return 1 if why else 0
    a.compiler = os.path.abspath(a.compiler)
    if not os.access(a.compiler, os.X_OK):
        print(f'frozen.py: no compiler at {a.compiler}', file=sys.stderr)
        return 2
    err = gold.check_args(a, 'frozen.py')
    if err:
        print(err, file=sys.stderr)
        return 2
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
    ctx.no_probes = a.no_probes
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
    jobs = [j for j in all_jobs if (not a.match or any(m in j.key for m in a.match)) and gold.wanted(a, j.key, f'{j.family} {j.key}')]
    jobs = [j for i, j in enumerate(jobs) if i % a.every == 0]
    if a.list:
        for j in jobs:
            print(f'frozen-{j.family}\t{j.key}')
        return 0
    full = not a.match and a.every == 1 and not a.update_keys
    print(f'frozen.py: {len(jobs)} jobs ({", ".join(fams)}), {a.compiler}, {a.jobs} at a time', file=sys.stderr)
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
    unstable, harness, problems, skipped, also = [], [], [], {}, []
    changes, msgs, job_of = {}, {}, {}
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
        show = '\n'.join('    ' + x for x in r.show.decode('utf-8', 'replace').split('\n')[:a.show_lines] if x)
        ck = f'{j.family} {j.key}'
        if old is None:
            changes[ck] = (j.family, j.key, r.fields)
            msgs[ck] = f'NEW {j.family} {j.key}: {" ".join(r.fields)} (no expectation stored)\n  the new stderr and output\'s first lines:\n{show}'
        elif old != r.fields:
            changes[ck] = (j.family, j.key, r.fields)
            msgs[ck] = f'DIFF {j.family} {j.key}: stored {" ".join(old)}, now {" ".join(r.fields)}\n  the new stderr and output\'s first lines:\n{show}'
        if ck in changes:
            job_of[ck] = j
        if r.also is not None and old is not None and r.also != old[:2]:
            also.append(f'DIFF {j.family} {j.key}: `check` gives {" ".join(r.also)}, the build {" ".join(old[:2])}')
    stale = {}
    for f in fams:
        if any(x.family == f and x.key == f for x in all_jobs):
            continue  # (a skipped family)
        for k in stored[f]:
            if (f, k) not in keys and (full or k in a.update_keys or f'{f} {k}' in a.update_keys):
                stale[f'{f} {k}'] = (f, k)
    if a.against and changes:
        texts = gold.against(a, 'frozen.py', [(k, job_of[k]) for k in changes], lambda c, j, tag: run_full(a, c, j, tag), a.against, a.compiler)
        for k, t in texts.items():
            msgs[k] += '\n' + t
    elif changes:
        msgs[next(iter(changes))] += '\n  (--against K0, a previous build\'s klc, shows each change\'s old and new text)'
    unstable_keys = {u.split(':', 1)[0][len('UNSTABLE '):] for u in unstable}
    changed = [k for k in changes if k not in unstable_keys] + list(stale)
    names = {k: [v[1]] for k, v in list(changes.items()) + list(stale.items())}
    accepted, refused = gold.decide(a, 'frozen.py', changed, names, existing={f'{f} {k}' for f in stored for k in stored[f]})
    touched = set()
    for k in accepted:
        if k in stale:
            f, key = stale[k]
            del stored[f][key]
        else:
            f, key, fields = changes[k]
            stored[f][key] = fields
        touched.add(f)
    for f in sorted(touched):
        write_shard(f, stored[f])
    done_ = set(accepted)
    for k in changes:
        print(msgs[k] + ('\n  (stored)' if k in done_ else ''))
    for k in stale:
        print(f'STALE {k}: stored, but no job has this key' + (' (removed)' if k in done_ else ''))
    for x in also + unstable + problems + harness:
        print(x)
    left = [k for k in changed if k not in done_]
    n_bad = len(left) + len(also) + len(unstable) + len(problems) + len(harness)
    size = sum(os.path.getsize(shard_path(f)) for f in fams if os.path.exists(shard_path(f)))
    print(f'frozen.py: {len(jobs)} jobs checked; {len(changes)} differ, {len(stale)} stale, {len(unstable)} unstable, '
          f'{len(problems)} property failures, {len(harness)} harness failures; {len(accepted)} stored{" (an update REFUSED)" if refused else ""}; '
          f'{elapsed:.0f} s; the shards {size / 1e6:.2f} MB', flush=True)
    for why, n in sorted(skipped.items()):
        print(f'frozen.py: {n} jobs skipped: {why}')
    if a.no_probes and 'probes' in fams:
        print(f'frozen.py: WARNING: --no-probes: the {len(stored.get("probes", {})):,} probe records (the only check of the checker '
              f'outside the repository\'s corpus) were NOT checked')
    if own_tmp and not a.keep_tmp:
        shutil.rmtree(a.tmp, ignore_errors=True)
    if harness:
        return 2
    return 1 if n_bad else 0


if __name__ == '__main__':
    sys.exit(main())
