#!/usr/bin/env python3
"""SH5's oracle (SELF_HOSTING_PLAN.md; SH5's design §2 and its Revision 1):
klc's `--sh5` dumps, cached once per klc commit, and the forms that judge
klk's port of the ownership, borrowing and lifetime passes against them.
stages.py's `own`, `views` and `verdict` subcommands are this file's.

    sh5.py snapshot
        The probe corpus (§2.3): every file of ~/.cache/kl-sh5-tmp/own-probes.lst
        (paths under ~/.cache), one copy per digest (sha256, 16 hex digits),
        in ~/.cache/kl-sh5-corpus/probes/DIGEST/NAME (a probe whose `use`
        names a module beside it gets that directory's .kl files and module
        directories too); probes.lst there maps each digest to its first
        path, and klk/tools/sh5-corpus.lst (committed) lists the digests.
    sh5.py cache --klc K [--jobs N] [--every N] [--only repo|probes] [--guide DIR]
        klc's side (R6), computed once: for each job (cmp.py's programs at
        their targets, as stages.py's corpus, the guide's, klk/main.kl; the
        probes at x86_64-linux), `klc dump-hir --raw --at B --sh5` and, where
        hook C (D) is reached, at C (D), compressed (zstd) into
        ~/.cache/kl-sh5-corpus/klc-COMMIT/ by the job's key (its input's
        digest and options), with index.tsv (each job's hooks, errors,
        seconds, sizes, and klc's hook times, KLC_SH5_TIMES). With --twice
        each dump is made twice and must be byte-identical (determinism).
        K's commit is `klc --version`'s or --commit's.
    sh5.py nosh5 --old K --new K [--every N] [--probes N]
        The raw dumps without --sh5 byte-identical between two klcs (the
        dumps unchanged), and the new klc's with --sh5 equal to its own
        without once the section is taken out.
    sh5.py sites [--cache DIR]
        Writes klk/tools/sh5-sites.txt from the cache: each klc site
        (klc's function and the message's head, NIT 4) of a diagnostic in
        an SH5 pass, with its group (§2.4); existing lines are kept, new
        ones get the heuristic's group, marked `new`.
    sh5.py reindex --cache DIR --old-repo PATH
        A cache made before SH5a0's review fixes made checkout-free (its
        repo jobs' paths become identities, `rel_of`), and `complete`
        checked.
    sh5.py selftest
        `pass_of` and `item_ok` on made-up cases.
    sh5.py own|views|verdict --klk K [--cache DIR] [--every N] [--probes N] [--jobs N]
        The forms (§2.2, R1-R3): see `own_form`, `views_form`,
        `verdict_form`. Each judges this checkout's whole corpus
        (`form_jobs`: every job from the cache or dumped fresh, none
        dropped), prints its classes' counts, and exits 1 on a harness
        failure, 4 on UNSOUND (its own code, §2.5).

The files: klk/tools/sh5-corpus.lst (the probes' digests), sh5-sites.txt
(klc's sites and their groups), sh5-known.txt (R1's accepted text-differ
and extra), sh5-exempt.txt (the jobs klc fails on), sh5-floors.txt (R3's
floors), sh5-ratchet.txt (the jobs both refuse, the diagnostics klk's
front end leaves pending, the corpus's job counts: checked on every run). The dump's diagnostics are compared without klc's fixes (the
`fixes` of a diagnostic, its quick fixes for the language server, aren't
dumped: SH5a0's built review, NIT 2).
"""

import argparse
import collections
import concurrent.futures as cf
import difflib
import hashlib
import os
import re
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import stages  # noqa: E402

REPO = stages.REPO
HOME = os.path.expanduser('~')
CORPUS = os.path.join(HOME, '.cache/kl-sh5-corpus')
PROBE_LIST = os.path.join(HOME, '.cache/kl-sh5-tmp/own-probes.lst')
DIGESTS = os.path.join(REPO, 'klk/tools/sh5-corpus.lst')
SITES = os.path.join(REPO, 'klk/tools/sh5-sites.txt')
X86 = ['--target', 'x86_64-linux']

# The passes after hook A (klc's `pass` lines), each with the SH5 group
# that ports it or, outside SH5, whose it is.
PASSES = {
    'callonly': 'j', 'impls_keep': 'j', 'obligations': 'j', 'viewparams': 'va',
    # (`mixed_in` and `recursive_views`, V-a's and LT2u's rules, are ported
    # at SH5a2: the Revision 1 check's change 1, R3's move; their runs on
    # mono's instances wait for SH5h's mono form, lt2u, since `klk check`
    # stops at B: SH5a2's deviation, plan §44.)
    'mixed': 'base', 'mixed_inst': 'lt2u',
    'linux': 'sh2d', 'expansion': 'sh2d', 'contexts': 'sh2d',
    'recursive_views': 'base', 'recursive_views_inst': 'lt2u',
    'debug': 'debug',
    'r9_walk': 'lt2', 'f8walk': 'lt1p',
    'own': 'site', 'borrow': 'site', 'held_value_gates': 'site', 'view_items': 'vb', 'hidden_names': 'base',
    # (`backstop` and `unaccounted`, mono's LT2 passes, are ported with
    # LT2u's at SH5h-1, §47 decision 1: lt2u, not lt2.)
    'backstop': 'lt2u', 'unaccounted': 'lt2u', 'check_instances': 'lt2u',
    'mono': 'sh3', 'late': 'sh3',
}
# SH5's passes (the rest are SH2's, SH3's or SH4b's).
SH5_PASSES = {p for p, g in PASSES.items() if g not in ('sh2d', 'debug', 'sh3')}
# The groups (§2.4) and the step that ports each (§4, R3's moves): a
# pending group must be among the function's tags; `a1` is the graph,
# every function's until SH5a1.
GROUPS = {'a1': 'SH5a1', 'base': 'SH5a2', 'j': 'SH5b', 'th': 'SH5b', 'va': 'SH5b', 'cc': 'SH5b', 'e': 'SH5b',
          'vb': 'SH5c', 'lt1': 'SH5d', 'lt1x': 'SH5d', 'lt2': 'SH5e', 'lt1p': 'SH5f', 'lt2x': 'SH5g', 'lt2w': 'SH5g', 'lt2u': 'SH5h'}
STEPS = ['SH5a0', 'SH5a1', 'SH5a2', 'SH5b', 'SH5c', 'SH5d', 'SH5e', 'SH5f', 'SH5g', 'SH5h']
# The steps built (the ratchet, §2.4: at a step's exit, a pending of its
# group or an earlier one fails). (SH5e, plan §54: lt2, R9's closures and
# walk; its mono half went to SH5h-1, §47 decision 1. SH5h-2, plan §55:
# lt2u, the instance check's flow passes and `klk check` to hook D; every
# SH5 group is built, so any `sh5-` pend fails.)
BUILT = 'SH5h'
# Steps built out of order, beside BUILT (SH5g beside SH5d, plan §50,
# decision 1; SH5f-2, plan §51; merged into sh5d, plan §53): their groups
# are built too. (Empty since SH5h-2: BUILT covers them.)
ALSO_BUILT = set()


def step_built(step):
    """Is `step` built (the ratchet): up to BUILT, or in ALSO_BUILT?"""
    return STEPS.index(step) <= STEPS.index(BUILT) or step in ALSO_BUILT

# Event kinds and their groups (§2.4's tags).
EV_TAGS = {'ElemAssign': ('th',), 'Apart': ('th',), 'Elems': ('th',), 'Captures': ('va',),
           # (SH5c, plan §48.2 decision 2: a split view parameter's
           # `ParamHeld` (its placeholders and records, `split_loans`) is
           # LT1b-2's; the event line doesn't tell a split one.)
           'ParamHeld': ('vb', 'lt1'),
           # (SH5b-2, plan §46.2 decision 1: `Part`, `Made` and `Valid` are
           # milestone TH's events, borrow.rs's docs, and V-b's `origin`
           # reads them too; a `Part` with a `narrow` is LT1b-2's, below.)
           'Part': ('th', 'vb'), 'Made': ('th', 'vb'), 'Valid': ('th', 'vb'),
           'Records': ('vb', 'lt1'), 'HeldWrite': ('vb',), 'ParamPart': ('lt1',), 'Merge': ('lt1x',), 'Flow': ('lt1p',),
           # (`Static` is LT1's, LD31: a view given to a `'static` position;
           # §2.4 named it LT2x's.)
           'Static': ('lt1',), 'Confine': ('lt2x',)}


def zstd_write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    r = subprocess.run(['zstd', '-q', '-3', '-c'], input=data, capture_output=True, check=True)
    tmp = path + '.tmp'
    with open(tmp, 'wb') as f:
        f.write(r.stdout)
    os.replace(tmp, path)
    return len(r.stdout)


def zstd_read(path):
    return subprocess.run(['zstd', '-q', '-d', '-c', path], capture_output=True, check=True).stdout


def sha16(b):
    return hashlib.sha256(b).hexdigest()[:16]


# ---- the probe corpus -------------------------------------------------------------

def local_modules(path, text):
    d = os.path.dirname(path)
    for m in re.finditer(r'^\s*(?:pub\s+)?use\s+([a-z_][a-z0-9_]*)\s*;', text, re.M):
        n = m.group(1)
        if os.path.exists(os.path.join(d, n + '.kl')) or os.path.isdir(os.path.join(d, n)):
            return True
    return False


def snapshot(a):
    paths = [ln.strip() for ln in open(PROBE_LIST) if ln.strip()]
    base = os.path.join(HOME, '.cache')
    out = os.path.join(CORPUS, 'probes')
    os.makedirs(out, exist_ok=True)
    first = {}
    with_mods = 0
    for rel in paths:
        p = os.path.join(base, rel)
        b = open(p, 'rb').read()
        d = sha16(b)
        if d in first:
            continue
        first[d] = rel
        dst = os.path.join(out, d)
        if os.path.isdir(dst):
            continue
        os.makedirs(dst + '.tmp', exist_ok=True)
        if local_modules(p, b.decode('utf-8', 'replace')):
            with_mods += 1
            src = os.path.dirname(p)
            for e in os.listdir(src):
                q = os.path.join(src, e)
                if e.endswith('.kl') and os.path.isfile(q):
                    shutil.copyfile(q, os.path.join(dst + '.tmp', e))
                elif os.path.isdir(q) and any(x.endswith('.kl') for x in os.listdir(q)):
                    shutil.copytree(q, os.path.join(dst + '.tmp', e))
        shutil.copyfile(p, os.path.join(dst + '.tmp', os.path.basename(p)))
        os.replace(dst + '.tmp', dst)
    with open(os.path.join(CORPUS, 'probes.lst'), 'w') as f:
        for d in sorted(first):
            f.write(f'{d} {first[d]}\n')
    with open(DIGESTS, 'w') as f:
        f.write('# SH5\'s probe corpus (SH5a0; SH5 design §2.3, R6): the sha256 (16 hex digits) of each distinct\n')
        f.write('# probe; the files are in ~/.cache/kl-sh5-corpus/probes/DIGEST/ (sh5.py snapshot).\n')
        for d in sorted(first):
            f.write(d + '\n')
    print(f'probes: {len(paths)} listed, {len(first)} distinct, {with_mods} with modules beside them')


def probe_jobs(n_every=1):
    out = []
    ds = [ln.strip() for ln in open(DIGESTS) if ln.strip() and not ln.startswith('#')]
    names = {}
    for ln in open(os.path.join(CORPUS, 'probes.lst')):
        d, rel = ln.split(' ', 1)
        names[d] = os.path.basename(rel.strip())
    for i, d in enumerate(ds):
        if i % n_every:
            continue
        p = os.path.join(CORPUS, 'probes', d, names[d])
        out.append(('p-' + d, p, X86))
    return out


# A repo job's identity (SH5a0's built review, BLOCKER 1): its path relative
# to the checkout (`tests/run/x.kl`), or `guide/NAME` for a program the
# guide's chapters give (extracted afresh, stages.py `guide`), so that a
# cache serves every checkout of the same files.
GUIDE = 'guide/'


def rel_of(path):
    if path.startswith(REPO + os.sep):
        return os.path.relpath(path, REPO)
    return GUIDE + os.path.basename(path)


def repo_key(path, opts, rel=None):
    h = hashlib.sha256()
    h.update(((rel or rel_of(path)) + '\0' + ' '.join(opts) + '\0').encode())
    d = os.path.dirname(path)
    if os.path.basename(path) == 'main.kl' and d != os.path.join(REPO, 'klk'):
        files = sorted(os.path.join(r, f) for r, _, fs in os.walk(d) for f in fs if f.endswith('.kl'))
    elif d == os.path.join(REPO, 'klk'):
        files = sorted(os.path.join(d, f) for f in os.listdir(d) if f.endswith('.kl'))
    else:
        files = [path]
    for f in files:
        h.update(os.path.relpath(f, d).encode() + b'\0' + open(f, 'rb').read())
    return 'r-' + h.hexdigest()[:16]


def repo_jobs(n_every=1, guide_dir=None):
    """The repo's jobs (stages.py's corpus, and the guide's programs
    extracted into `guide_dir`), as (key, path, opts)."""
    jobs = stages.corpus(REPO)
    if guide_dir:
        jobs += stages.guide(REPO, guide_dir)
    out = []
    for i, (p, opts) in enumerate(jobs):
        if i % n_every:
            continue
        out.append((repo_key(p, opts), p, opts))
    return out


# ---- klc's side ---------------------------------------------------------------------

def klc_commit(klc):
    r = subprocess.run([klc, '--version'], capture_output=True, text=True)
    m = re.search(r'\b([0-9a-f]{7,40})\b', r.stdout + r.stderr)
    return m.group(1)[:7] if m else None


def run_dump(klc, path, opts, at, sh5=True, times=False):
    env = dict(os.environ)
    if times:
        env['KLC_SH5_TIMES'] = '1'
    cmd = [klc, 'dump-hir', '--raw', '--at', at] + (['--sh5'] if sh5 else []) + opts + [os.path.basename(path)]
    t0 = time.time()
    r = subprocess.run(cmd, cwd=os.path.dirname(path), capture_output=True, timeout=600, preexec_fn=stages.limit, env=env)
    return r.returncode, r.stdout, r.stderr, time.time() - t0


PHASES = re.compile(rb'^phases B (\S+) C (\S+) D (\S+)$', re.M)
COUNT = re.compile(rb'^diagnostics (\d+) errors (\d+)$', re.M)


def cache_dir(a):
    return a.cache if getattr(a, 'cache', None) else latest_cache()


# A cache is complete when it holds every probe job and every repo job of
# the checkout it was made from (`complete`, written by `cache`); the forms
# refuse any other (SH5a0's built review, BLOCKER 1: a partial or `--every`
# cache must not become the default, nor be judged from).
COMPLETE = 'complete'


def latest_cache():
    ds = sorted((os.path.getmtime(os.path.join(CORPUS, d)), d) for d in os.listdir(CORPUS) if d.startswith('klc-') and os.path.exists(os.path.join(CORPUS, d, COMPLETE)))
    if not ds:
        sys.exit('sh5.py: no complete cache in ~/.cache/kl-sh5-corpus (sh5.py cache --klc K)')
    return os.path.join(CORPUS, ds[-1][1])


def dump_path(cdir, key, at):
    return os.path.join(cdir, 'dumps', key[2:4], f'{key}.{at}.zst')


def cache_one(klc, cdir, job, twice):
    key, path, opts = job
    rec = {'key': key, 'path': ident(key, path), 'opts': ' '.join(opts)}
    tB = None
    out = {}
    for at in 'BCD':
        if at != 'B':
            # (Hook C reached: its count isn't `-`; D likewise.)
            m = PHASES.search(out['B'])
            if not m or m.group(2 if at == 'C' else 3) == b'-':
                break
        rc, so, se, t = run_dump(klc, path, opts, at, times=(at == 'B'))
        bad = [ln for ln in se.decode('utf-8', 'replace').split('\n') if ln and not ln.startswith('sh5-time ')]
        if rc not in (0, 1) or bad:
            rec['fail'] = f'{at} exit {rc} {bad[:3]}'
            return rec
        if twice:
            rc2, so2, _, _ = run_dump(klc, path, opts, at)
            if rc2 != rc or so2 != so:
                rec['fail'] = f'{at} not deterministic'
                return rec
        out[at] = so
        rec['size' + at] = len(so)
        rec['z' + at] = zstd_write(dump_path(cdir, key, at), so)
        if at == 'B':
            tB = t
            rec['times'] = ' '.join(ln.split(' ', 1)[1].replace(' ', '=') for ln in se.decode().split('\n') if ln.startswith('sh5-time '))
    m = PHASES.search(out['B'])
    c = COUNT.search(out['B'])
    rec['phases'] = ','.join(x.decode() for x in m.groups()) if m else '?'
    rec['errors'] = c.group(2).decode() if c else '?'
    rec['secs'] = f'{tB:.2f}'
    rec['dumps'] = ''.join(out)
    return rec


def ident(key, path):
    """What the index stores for a job's path: a repo job's identity
    (`rel_of`), a probe's path under the corpus (`probes/D/NAME`)."""
    return rel_of(path) if key.startswith('r-') else os.path.relpath(path, CORPUS)


FIELDS = ['key', 'path', 'opts', 'dumps', 'phases', 'errors', 'secs', 'times', 'sizeB', 'zB', 'sizeC', 'zC', 'sizeD', 'zD', 'fail']


def read_index(cdir):
    out = {}
    for ln in open(os.path.join(cdir, 'index.tsv')):
        if ln.startswith('#'):
            continue
        v = ln.rstrip('\n').split('\t')
        out[v[0]] = dict(zip(FIELDS, v))
    return out


def cache(a):
    commit = a.commit or klc_commit(a.klc)
    if not commit:
        sys.exit('sh5.py cache: klc --version gives no commit: give --commit')
    cdir = os.path.join(CORPUS, f'klc-{commit}')
    os.makedirs(cdir, exist_ok=True)
    klc = os.path.join(cdir, 'klc')
    if not os.path.exists(klc):
        shutil.copyfile(a.klc, klc)
        os.chmod(klc, 0o755)
    guide = a.guide or os.path.join(CORPUS, 'tmp', f'guide-{os.getpid()}')
    if not a.guide:
        shutil.rmtree(guide, ignore_errors=True)
    jobs = []
    if a.only in (None, 'repo'):
        jobs += repo_jobs(a.every, guide)
    if a.only in (None, 'probes'):
        jobs += probe_jobs(a.every)
    idx = os.path.join(cdir, 'index.tsv')
    done = read_index(cdir) if os.path.exists(idx) else {}
    todo = [j for j in jobs if j[0] not in done]
    print(f'cache {cdir}: {len(jobs)} jobs, {len(todo)} to run', flush=True)
    t0 = time.time()
    fails = 0
    with open(idx, 'a') as f, cf.ThreadPoolExecutor(a.jobs) as ex:
        if not done:
            f.write('#' + '\t'.join(FIELDS) + '\n')
        for n, rec in enumerate(ex.map(lambda j: cache_one(klc, cdir, j, a.twice), todo)):
            if 'fail' in rec:
                fails += 1
                print('FAIL', rec['path'], rec['opts'], rec['fail'], flush=True)
            f.write('\t'.join(str(rec.get(k, '')) for k in FIELDS) + '\n')
            if n % 1000 == 999:
                f.flush()
                print(f'  {n + 1} done, {time.time() - t0:.0f} s', flush=True)
    print(f'cache: {len(todo)} run in {time.time() - t0:.0f} s, {fails} failed')
    # Complete: every job of this checkout's corpus is in the index (run, or
    # klc failed on it).
    mark_complete(cdir, guide)
    if not a.guide:
        shutil.rmtree(guide, ignore_errors=True)
    summary(cdir)
    return 1 if fails else 0


def mark_complete(cdir, guide):
    """`complete` written, or removed, by whether the index holds every
    probe job and every repo job of this checkout (a repo job by its
    identity and options: one changed since is dumped fresh by the forms)."""
    ix = read_index(cdir)
    ids = {(r['path'], r['opts']) for k, r in ix.items() if k.startswith('r-')}
    lack = [k for k, p, o in probe_jobs(1) if k not in ix]
    lack += [rel_of(p) for k, p, o in repo_jobs(1, guide) if (rel_of(p), ' '.join(o)) not in ids]
    mark = os.path.join(cdir, COMPLETE)
    if lack:
        print(f'cache: {len(lack)} jobs of the corpus not in it (e.g. {lack[:3]}): not complete')
        if os.path.exists(mark):
            os.remove(mark)
    else:
        open(mark, 'w').write(f'{len(ix)} jobs\n')
        print(f'cache: complete ({len(ix)} jobs)')


def reindex(a):
    """A cache made before SH5a0's review fixes: its index's paths made
    identities (`ident`), the guide's jobs rekeyed (their key named the
    path relative to the checkout), and `complete` checked."""
    cdir = a.cache
    ix = read_index(cdir)
    old = os.path.abspath(a.old_repo)
    gdir = os.path.join(CORPUS, 'guide')
    rows = []
    moved = 0
    for k, r in ix.items():
        p = r['path']
        if k.startswith('p-'):
            if os.path.isabs(p):
                r['path'] = os.path.relpath(p, CORPUS)
        elif os.path.isabs(p):
            if p.startswith(old + os.sep):
                r['path'] = os.path.relpath(p, old)
            elif p.startswith(gdir + os.sep):
                rel = GUIDE + os.path.basename(p)
                nk = repo_key(p, r['opts'].split(), rel)
                for at in 'BCD':
                    src = dump_path(cdir, k, at)
                    if os.path.exists(src):
                        os.makedirs(os.path.dirname(dump_path(cdir, nk, at)), exist_ok=True)
                        os.replace(src, dump_path(cdir, nk, at))
                r['key'] = nk
                r['path'] = rel
                moved += 1
            else:
                sys.exit(f'reindex: {p} is in neither {old} nor {gdir}')
        rows.append(r)
    tmp = os.path.join(cdir, 'index.tsv.new')
    with open(tmp, 'w') as f:
        f.write('#' + '\t'.join(FIELDS) + '\n')
        for r in rows:
            f.write('\t'.join(str(r.get(x, '')) for x in FIELDS) + '\n')
    os.replace(tmp, os.path.join(cdir, 'index.tsv'))
    print(f'reindex: {len(rows)} rows, {moved} guide jobs rekeyed')
    guide = os.path.join(CORPUS, 'tmp', f'guide-{os.getpid()}')
    shutil.rmtree(guide, ignore_errors=True)
    mark_complete(cdir, guide)
    shutil.rmtree(guide, ignore_errors=True)


def summary(cdir):
    ix = read_index(cdir)
    n = len(ix)
    tot = collections.Counter()
    hooks = collections.Counter()
    for r in ix.values():
        for k in ('sizeB', 'zB', 'sizeC', 'zC', 'sizeD', 'zD'):
            tot[k] += int(r.get(k) or 0)
        tot['secs'] += float(r.get('secs') or 0)
        hooks[r.get('dumps', '')] += 1
        if r.get('fail'):
            tot['fail'] += 1
    raw = tot['sizeB'] + tot['sizeC'] + tot['sizeD']
    z = tot['zB'] + tot['zC'] + tot['zD']
    print(f'cache {os.path.basename(cdir)}: {n} jobs ({", ".join(f"{k or "none"} {v}" for k, v in sorted(hooks.items()))}), '
          f'{raw / 1e9:.2f} GB raw, {z / 1e9:.2f} GB compressed, klc B-dump time {tot["secs"]:.0f} s in all, {tot["fail"]} failed')


# ---- the --sh5 section ---------------------------------------------------------------

class Sh5:
    """A raw dump's `sh5` section and diagnostics, parsed."""

    def __init__(self, text):
        if isinstance(text, bytes):
            text = text.decode('utf-8', 'replace')
        lines = text.split('\n')
        self.lines = lines
        self.at_a = None
        self.recs_a = []
        self.recs_b = {}
        self.passes = []
        self.cfgs = []        # (number, F, label, same)
        self.cfg_text = {}    # number -> body lines
        self.cfg_fn = {}      # number -> F
        self.fn_diags = []    # (F, [diag entries])
        self.own_diags = []
        self.classes = []
        self.final = []
        self.inst_regions = []
        self.at_d = []
        self.sites = {}
        self.diags = []       # (lo, hi, kind, msg, [extra lines])
        self.pending = []
        self.pending_front = []
        self.has = False
        self.reached = None
        i = 0
        n = len(lines)
        self.regions_fns = set()
        self.fn_items = set()
        # (Each function's extent, name to body's end, by id: SH5f2's
        # final flowing set is compared by it.)
        self.fn_extent = {}
        self.lt2x_now = False
        while i < n and lines[i] != 'sh5':
            ln = lines[i]
            if ln.startswith('hook ') and ln.endswith(' not reached'):
                self.reached = False
            elif ln.startswith('admitted ') and ' lt2x_now true' in ln:
                self.lt2x_now = True
            elif ln.startswith('fn ') and ' span ' in ln and ' end ' in ln:
                m = re.search(r' span (\d+)-\d+ end \d+-(\d+) ', ln)
                if m:
                    self.fn_items.add((int(m.group(1)), int(m.group(2))))
                    self.fn_extent[int(ln.split(' ', 2)[1])] = f'{m.group(1)}-{m.group(2)}'
            elif ln.startswith('  regions ') and i > 0 and lines[i - 1].startswith('fn '):
                self.regions_fns.add(int(lines[i - 1].split(' ', 2)[1]))
            i += 1
        if i < n:
            self.has = True
            i += 1
        while i < n and self.has:
            ln = lines[i]
            i += 1
            if ln == 'end-sh5':
                break
            w = ln.split(' ', 1)[0]
            if w == 'sh5-a':
                v = ln.rsplit(' ', 1)[1]
                self.at_a = None if v == '-' else int(v)
            elif w in ('obligation', 'view-obligation'):
                self.recs_a.append(ln)
            elif w in ('verdicts', 'view_verdicts', 'lt_leaves', 't_outlives'):
                k = ' '.join(ln.split(' ')[:2]) if w == 'verdicts' else w
                self.recs_b[k] = ln
            elif w == 'pass':
                _, lab, fr, to = ln.split(' ')
                self.passes.append((lab, int(fr), None if to == '-' else int(to)))
            elif w == 'pending':
                self.pending.append(ln)
            elif w in ('pending-item', 'pending-pass'):
                self.pending_front.append(ln)
            elif w == 'cfg':
                m = re.match(r'cfg #(\d+) F(\d+) at (\S+) .*?( same)?$', ln)
                k, f = int(m.group(1)), int(m.group(2))
                self.cfgs.append((k, f, m.group(3), bool(m.group(4)), ln))
                if not m.group(4):
                    body = []
                    while i < n and lines[i] != 'end-cfg':
                        body.append(lines[i])
                        i += 1
                    i += 1
                    self.cfg_text[k] = body
                    self.cfg_fn[k] = f
            elif w in ('fn-diags', 'own-diags'):
                f = int(ln.split(' ')[1][1:])
                ds = []
                while i < n and lines[i].startswith('  '):
                    ds.append(lines[i])
                    i += 1
                (self.fn_diags if w == 'fn-diags' else self.own_diags).append((f, entries(ds, '  ')))
            elif w == 'classes':
                self.classes.append(ln)
            elif w == 'final':
                self.final.append(ln)
            elif w == 'inst-regions':
                self.inst_regions.append(ln)
            elif w in ('inst-region', 'own_instances'):
                self.at_d.append(ln)
            elif w == 'site':
                _, k, s = ln.split(' ', 2)
                self.sites[int(k)] = s
            else:
                raise ValueError(f'sh5 section: unknown line {ln!r}')
        while i < n and lines[i] != 'diagnostics':
            i += 1
        i += 1
        ds = []
        while i < n and lines[i] != 'rendered':
            ds.append(lines[i])
            i += 1
        self.diags = entries(ds, '')
        self.rendered = []
        i += 1
        while i < n and not lines[i].startswith('phases ') and not lines[i].startswith('marks '):
            self.rendered.append(lines[i])
            i += 1
        if self.reached is None:
            # (No section and no `hook`: klc couldn't read the input, so
            # it never reached a hook.)
            self.reached = self.has

    def pass_of(self, k):
        """Diagnostic k's pass: before hook A `check`; else its innermost
        range's (the latest-starting one holding it); None: in no range."""
        if self.at_a is None or k < self.at_a:
            return 'check'
        best = None
        for lab, fr, to in self.passes:
            if fr <= k and (to is None or k < to):
                if best is None or fr > best[1] or (fr == best[1] and to is not None and (best[2] is None or to < best[2])):
                    best = (lab, fr, to)
        return best[0] if best else None


def entries(lines, ind):
    """`diag LO HI KIND MSG` lines with their notes, helps and site (the
    lines indented under each), as (lo, hi, kind, msg, rest, site)."""
    out = []
    for ln in lines:
        if ln.startswith(ind + 'diag '):
            _, lo, hi, kind, msg = (ln[len(ind):].split(' ', 4) + [''])[:5]
            out.append([int(lo), int(hi), kind, msg, [], None])
        elif out and ln.startswith(ind + '  site '):
            out[-1][5] = ln[len(ind) + 7:]
        elif out:
            out[-1][4].append(ln[len(ind):])
    return [tuple(x[:4]) + (tuple(x[4]), x[5]) for x in out]


# ---- the site table (§2.4, NIT 4) -----------------------------------------------------

# The groups' marks in klc's comments (attrib.py's, the design's sizing),
# the latest step first: a site whose function or neighbourhood names one
# is that group's.
MARKS = [('lt2u', r'LT2u|\bG[1-4]\b|LD6[0-4]\d'), ('lt2w', r'LT2w|LD6[5-9]\d'), ('lt2x', r'LT2x|LD5[5-9]\d|\bX[1-9]\b'),
         ('lt1p', r'LT1\+|LT1p|\bF8\b|\bF[1-9]\b|LD5[0-4]\d|LD7\d\d'), ('lt2', r'R9H|\bR9\b|LT2\b|LD2[0-4]\d'),
         ('lt1x', r'LT1x|xpart|LD1[5-9]\d'), ('lt1', r'LT1b-2|LD2[5-9]\d|OWNFIX|LT1\b|LT-S|\bLD\d\d\b|LD1[0-4]\d|lifetime'),
         ('vb', r'V-b|VBH|\bVB\d|Vbf'), ('va', r'V-a|\bVA\d'), ('th', r'\bTH\b|§31'), ('j', r'milestone J|\bJD\d|J-b|§30'),
         ('cc', r'\bCC\b'), ('e', r'milestone E|\bED\d')]


def fn_map(src_dir):
    """Each klc source file's functions: [(first line, name)], from `fn`
    lines (nested ones included: the innermost holds a line)."""
    out = {}
    for r, _, fs in os.walk(src_dir):
        for f in fs:
            if not f.endswith('.rs'):
                continue
            p = os.path.join(r, f)
            rel = os.path.relpath(p, os.path.dirname(src_dir))
            starts = []
            for i, ln in enumerate(open(p, errors='replace').read().split('\n'), 1):
                m = re.match(r'\s*(?:pub(?:\([a-z]+\))?\s+)?fn\s+([A-Za-z0-9_]+)', ln)
                if m:
                    starts.append((i, m.group(1)))
            out[rel] = starts
    return out


def site_fn(fmap, site):
    """`src/borrow.rs:1234` -> `borrow.rs:check_one_in`."""
    f, _, line = site.rpartition(':')
    starts = fmap.get(f)
    if not starts or not line.isdigit():
        return f + ':?'
    name = '?'
    for i, n in starts:
        if i > int(line):
            break
        name = n
    return os.path.basename(f) + ':' + name


def site_key(fmap, site, msg):
    """A diagnostic's key in the site table: (klc's function, the message's
    head). borrow.rs's `confine_diag` makes the builder's error
    (`confine_at`, LT2x's dynamic holder: "it holds strs that aren't
    static", group a1) and the loans' (`it holds` a loan's text, loans.rs);
    the builder's is keyed by `confine_at` (the SH5a1 built review's MAJOR
    1: the builder's sites are a1)."""
    fn = site_fn(fmap, site)
    if fn == 'borrow.rs:confine_diag' and msg.endswith(": it holds strs that aren't static"):
        fn = 'borrow.rs:confine_at'
    return fn, head(msg)


def head(msg):
    """A message's head: its text with each `...` (a name, a type) made `_`
    and each number N, the first 8 words."""
    m = re.sub(r'`[^`]*`', '_', msg)
    m = re.sub(r'\d+', 'N', m)
    return ' '.join(m.split()[:8])


def read_sites():
    out = {}
    if not os.path.exists(SITES):
        return out
    for ln in open(SITES):
        if ln.startswith('#') or not ln.strip():
            continue
        g, fn, hd = ln.rstrip('\n').split('\t')[:3]
        out[(fn, hd)] = g
    return out


def heuristic(src_root, site, pass_group):
    if pass_group != 'site':
        return pass_group
    f, _, line = site.rpartition(':')
    p = os.path.join(src_root, f)
    if not os.path.exists(p) or not line.isdigit():
        return 'base'
    lines = open(p, errors='replace').read().split('\n')
    k = int(line) - 1
    near = '\n'.join(lines[max(0, k - 12):k + 4])
    for g, rx in MARKS:
        if re.search(rx, near):
            return g
    # (The enclosing function's text and doc.)
    s = k
    while s > 0 and not re.match(r'\s*(?:pub(?:\([a-z]+\))?\s+)?fn\s', lines[s]):
        s -= 1
    while s > 0 and lines[s - 1].strip().startswith('///'):
        s -= 1
    body = '\n'.join(lines[s:k + 1])
    for g, rx in MARKS:
        if re.search(rx, body):
            return g
    return 'base'


def sh5_diag_sites(sec):
    """(pass, site, msg, kind) of every diagnostic after hook A."""
    out = []
    for k, d in enumerate(sec.diags):
        p = sec.pass_of(k)
        out.append((p, sec.sites.get(k), d[3], d[2], k))
    return out


class Light:
    """What `sites` reads of a dump: the count at A, the pass ranges, the
    sites and the diagnostics (a scan, not `Sh5`'s whole parse)."""

    def __init__(self, text):
        self.at_a = None
        self.passes = []
        self.sites = {}
        self.diags = []
        for ln in text.decode('utf-8', 'replace').split('\n'):
            if ln.startswith('site '):
                _, k, st = ln.split(' ', 2)
                self.sites[int(k)] = st
            elif ln.startswith('pass '):
                _, lab, fr, to = ln.split(' ')
                self.passes.append((lab, int(fr), None if to == '-' else int(to)))
            elif ln.startswith('sh5-a '):
                v = ln.rsplit(' ', 1)[1]
                self.at_a = None if v == '-' else int(v)
            elif ln.startswith('diag '):
                _, lo, hi, kind, msg = (ln.split(' ', 4) + [''])[:5]
                self.diags.append((int(lo), int(hi), kind, msg))

    pass_of = Sh5.pass_of


def sites_of_job(args):
    cdir, key, src_root = args
    sec = Light(zstd_read(dump_path(cdir, key, 'B')))
    out = []
    for k, d in enumerate(sec.diags):
        p = sec.pass_of(k)
        if p in SH5_PASSES and sec.sites.get(k):
            out.append((p, sec.sites[k], d[3]))
    return out


def sites(a):
    cdir = cache_dir(a)
    ix = read_index(cdir)
    src_root = a.klc_src or REPO
    fmap = fn_map(os.path.join(src_root, 'src'))
    table = read_sites()
    seen = collections.Counter()
    new = {}
    keys = [k for k, r in ix.items() if not r.get('fail') and 'B' in r.get('dumps', '')]
    with cf.ProcessPoolExecutor(a.jobs) as ex:
        for out in ex.map(sites_of_job, [(cdir, k, src_root) for k in keys], chunksize=64):
            for p, site, msg in out:
                hk = site_key(fmap, site, msg)
                seen[hk] += 1
                if hk not in table and hk not in new:
                    new[hk] = heuristic(src_root, site, PASSES[p])
    with open(SITES, 'w') as f:
        f.write('# SH5\'s site table (SH5a0; SH5 design §2.4, NIT 4): GROUP, klc\'s function (file:fn), the message\'s head\n')
        f.write('# (`...` made `_`, numbers N, 8 words); the occurrences in the corpus. Made by `sh5.py sites`: a new line\'s\n')
        f.write('# group is the heuristic\'s (the pass, else the comments near the site and its function\'s), marked\n')
        f.write('# `new` until a step\'s built review checks it. A klc site of an SH5 pass in no line fails the harness.\n')
        for hk in sorted(set(table) | set(new), key=lambda x: (x[0], x[1])):
            g = table.get(hk) or new[hk]
            mark = '\tnew' if hk in new else ''
            f.write(f'{g}\t{hk[0]}\t{hk[1]}\t{seen[hk]}{mark}\n')
    print(f'sites: {len(table)} kept, {len(new)} new, {sum(seen.values())} diagnostics of SH5 passes')


# ---- the forms -------------------------------------------------------------------------

def klk_run(cmd, cwd, timeout=600):
    t0 = time.time()
    try:
        r = subprocess.run(cmd, cwd=cwd, capture_output=True, timeout=timeout, preexec_fn=stages.limit)
        return r.returncode, r.stdout.decode('utf-8', 'replace'), r.stderr.decode('utf-8', 'replace'), time.time() - t0
    except subprocess.TimeoutExpired:
        return 'timeout', '', '', time.time() - t0


EXEMPT = os.path.join(REPO, 'klk/tools/sh5-exempt.txt')


def read_exempt():
    """klk/tools/sh5-exempt.txt: the jobs klc fails on (exit 101 and the
    like), each `ID<TAB>why` (ID: a probe's key, or a repo job's identity
    and options); a form skips them, counted, and a full run fails on one
    no longer failing."""
    out = {}
    if os.path.exists(EXEMPT):
        for ln in open(EXEMPT):
            if ln.strip() and not ln.startswith('#'):
                jid, why = ln.rstrip('\n').split('\t', 1)
                out[jid] = why
    return out


CACHE_OF = ['']


def form_jobs(a, ix, tmp, t):
    """The jobs a form judges (SH5a0's built review, BLOCKER 1): this
    checkout's corpus, every job accounted for. A probe must be in the
    cache and match its digest; a repo job is taken from the cache when
    its files are those the cache was made from, else dumped fresh at B
    with the cache's klc, or `--klc` where it differs (changed since, as
    klk/main.kl at every klk change, or new). A job klc failed on is a
    failure unless exempt.
    Every count is printed; any job not judged fails the run."""
    exp = []
    allj = collections.Counter()
    # (SH5_KEYS=FILE, for development: only the jobs whose cache keys the
    # file lists, one per line; never a gate.)
    only = None
    if os.environ.get('SH5_KEYS'):
        only = {ln.strip() for ln in open(os.environ['SH5_KEYS']) if ln.strip()}
        t.note(f'SH5_KEYS: only {len(only)} keys (not a gate)')
        print(f'SH5_KEYS: {len(only)} jobs (a sample, not a gate)', flush=True)
    for i, (k, p, o) in enumerate(repo_jobs(1, os.path.join(tmp, 'guide'))):
        allj[rel_of(p).split('/')[0]] += 1
        if i % a.every == 0 and (only is None or k in only):
            exp.append((k, p, o))
    for i, (k, p, o) in enumerate(probe_jobs(1)):
        allj['probes'] += 1
        if i % (a.every * a.probes) == 0 and (only is None or k in only):
            exp.append((k, p, o))
    ids = {(r['path'], r['opts']) for k, r in ix.items() if k.startswith('r-')}
    newer = False
    if getattr(a, 'klc', None):
        ks, cs = sha16(open(a.klc, 'rb').read()), sha16(open(os.path.join(CACHE_OF[0], 'klc'), 'rb').read())
        newer = ks != cs
        t.note(f'--klc {os.path.abspath(a.klc)} (sha256 {ks}): ' + (f'differs from the cache\'s klc ({cs}); the jobs the cache\'s klc failed on, and those it doesn\'t hold, are dumped with it' if newer else 'the cache\'s klc'))
    jobs = []
    once = set()
    for k, p, o in exp:
        # (stages.py's corpus lists tests/doc/sample/main.kl twice, its
        # directory and the directory's program: judged once.)
        if k in once:
            t.add('jobs listed twice in the corpus (judged once)')
            continue
        once.add(k)
        opts = ' '.join(o)
        jid = k if k.startswith('p-') else f'{rel_of(p)} {opts}'
        job = {'key': k, 'path': p, 'opts': opts, 'id': jid}
        r = ix.get(k)
        if r is not None and r.get('fail') and newer:
            # (A job the cache's klc failed on, dumped again with the
            # checkout's: a klc fix since the cache needs no new cache.)
            job['src'] = 'fresh'
            job['why'] = 'the cache\'s klc failed; dumped with --klc'
            job['klc'] = os.path.abspath(a.klc)
            t.note(f'dumped with --klc (the cache\'s klc failed): {jid}')
        elif r is not None and r.get('fail'):
            job['klc_fail'] = r['fail']
        elif k.startswith('p-'):
            if r is None:
                t.failed(f'{p}: the probe is not in the cache')
                continue
            if not os.path.exists(p) or sha16(open(p, 'rb').read()) != k[2:]:
                t.failed(f'{p}: the probe differs from its digest')
                continue
            job['src'] = 'cache'
        elif r is not None:
            job['src'] = 'cache'
        else:
            job['src'] = 'fresh'
            job['why'] = 'changed since the cache' if (rel_of(p), opts) in ids else 'not in the cache'
            if newer:
                # (A job the cache doesn't hold is the checkout's to judge:
                # dumped with its klc, which may have fixed a klc bug the
                # cache's has, as KF7's test of klc's random class.)
                job['klc'] = os.path.abspath(a.klc)
                job['why'] += '; dumped with --klc'
        jobs.append(job)
    t.add('jobs expected (this checkout\'s corpus)', len(exp))
    jobs_shortfall(t, allj, getattr(a, 'write_floors', False))
    if a.every == 1 and a.probes == 1:
        t.add('cache entries not in the corpus (ignored)', len(set(ix) - {e[0] for e in exp}))
    return jobs


def jobs_shortfall(t, allj, writing):
    """The whole corpus's jobs, by group, against sh5-ratchet.txt's: a
    shortfall fails every form, samples too (a checkout short of tests/,
    a truncated sh5-corpus.lst: SH5a0's fix check)."""
    t.groups = dict(allj)
    if writing:
        return
    rat = read_ratchet()
    if rat is None or not rat['jobs']:
        t.failed('sh5-ratchet.txt: no job counts (sh5.py verdict --write-floors)')
        return
    for g, n in sorted(rat['jobs'].items()):
        if allj.get(g, 0) < n:
            t.failed(f'the corpus is short: {g} has {allj.get(g, 0)} jobs, sh5-ratchet.txt {n}')
    more = sum(allj.values()) - sum(rat['jobs'].values())
    if more > 0:
        t.add('jobs more than sh5-ratchet.txt lists (new tests)', more)


def job_raw(cdir, job):
    """A job's B dump: the cache's, or made now with the cache's klc. None
    when klc fails (the reason in `job['klc_fail']`)."""
    if job.get('klc_fail'):
        return None
    if job['src'] == 'cache':
        return zstd_read(dump_path(cdir, job['key'], 'B'))
    rc, so, se, t = run_dump(job.get('klc') or os.path.join(cdir, 'klc'), job['path'], job['opts'].split(), 'B')
    bad = [ln for ln in se.decode('utf-8', 'replace').split('\n') if ln]
    if rc not in (0, 1) or bad:
        job['klc_fail'] = f'B exit {rc} {bad[:3]}'
        return None
    return so


def tags_of(sec, fmap, table):
    """Each function's tags (§2.4) from klc's `--sh5` dump at B: every
    function with a graph has `a1` and `base`; its graphs' event kinds,
    a clamped borrow (lt2w), xpart (lt1x) and flowing (lt1p) membership,
    and its diagnostics' sites' groups."""
    tags = collections.defaultdict(set)
    for k, body in sec.cfg_text.items():
        f = sec.cfg_fn[k]
        tags[f] |= {'a1', 'base'}
        for ln in body:
            if ln.startswith('ev '):
                kind = ln.split(' ', 2)[1]
                if kind in EV_TAGS:
                    tags[f].update(EV_TAGS[kind])
                if kind == 'Part' and ' narrow Some(' in ln:
                    tags[f].add('lt1')
                if kind == 'Borrow' and ln.endswith('clamp true'):
                    tags[f].add('lt2w')
    for ln in sec.final:
        m = re.match(r'final xpart \[(.*?)\] flowing \[(.*)\]', ln)
        if m:
            for x in re.findall(r'\(F(\d+) ', m.group(1)):
                tags[int(x)].add('lt1x')
            for x in re.findall(r'\d+', m.group(2)):
                tags[int(x)].add('lt1p')
    for lst in (sec.fn_diags, sec.own_diags):
        for f, ds in lst:
            tags[f] |= {'a1', 'base'}
            for d in ds:
                if d[5]:
                    g = table.get(site_key(fmap, d[5], d[3]))
                    if g:
                        tags[f].add(g)
    # (After the functions are known. A function with regions, a signature's lifetimes, LT1's: SH5a2's
    # borrow check pends a return from one, `returned`'s regions.)
    for f in sec.regions_fns:
        if f in tags:
            tags[f].add('lt1')
    # (LT2x's gate, `lt2x_now`: own.rs's run reads `active_basic`, LT2x's
    # walk, in each function; SH5a2's own pends lt2x where it could matter.)
    if sec.lt2x_now:
        for f in tags:
            tags[f].add('lt2x')
    return tags


class Tally:
    def __init__(self, name):
        self.name = name
        self.c = collections.Counter()
        self.fail = []
        self.unsound = []
        self.examples = collections.defaultdict(list)
        self.notes = []
        self.groups = {}

    def note(self, msg):
        self.notes.append(msg)

    def add(self, what, n=1, ex=None):
        self.c[what] += n
        if ex is not None and len(self.examples[what]) < 5:
            self.examples[what].append(ex)

    def failed(self, msg):
        self.fail.append(msg)

    def report(self):
        print(f'== {self.name}')
        if self.unsound:
            print(f'UNSOUND {len(self.unsound)}')
            for u in self.unsound[:40]:
                print('  ', u)
        for k in sorted(self.c):
            print(f'  {k}: {self.c[k]}')
            for e in self.examples.get(k, []):
                print(f'      e.g. {e}')
        for n in self.notes:
            print('  ', n)
        if self.fail:
            print(f'harness failures: {len(self.fail)}')
            for f in self.fail[:40]:
                print('  ', f)
            if os.environ.get('SH5_FAILS'):
                # (Every failure, for a run with many: SH5a2.)
                with open(os.environ['SH5_FAILS'], 'w') as fo:
                    fo.write('\n'.join(self.fail) + '\n')
        return 4 if self.unsound else (1 if self.fail else 0)


def check_ranges(t, sec, where):
    """Every diagnostic after hook A in a pass range (R1)."""
    for k in range(len(sec.diags)):
        if sec.pass_of(k) is None:
            t.failed(f'{where}: diagnostic {k} {sec.diags[k][3][:80]!r} in no pass range')


def check_sites(t, sec, fmap, table, where):
    for p, site, msg, kind, k in sh5_diag_sites(sec):
        if p in SH5_PASSES:
            if site is None:
                t.failed(f'{where}: diagnostic {k} has no site')
            elif site_key(fmap, site, msg) not in table:
                t.failed(f'{where}: site {site_fn(fmap, site)} {head(msg)!r} in no group (sh5-sites.txt)')


def pending_ok(t, g, where):
    if g not in GROUPS:
        t.failed(f'{where}: pending group {g} unknown')
        return False
    if step_built(GROUPS[g]):
        t.failed(f'{where}: pending {g}, whose step {GROUPS[g]} is built (the ratchet)')
        return False
    return True


# The reasons `stage own --only cfg` may pend a run for, by group (§2.4):
# a `held_classes` run that reads a class the dump doesn't give (its value
# between two runs) waits for `classify` (SH5c).
CFG_PENDS = {'interim-classes': 'vb'}

SITE_LINE = re.compile(r'^\s+site \S+$')


def split_why(why):
    """A run's pend, `G` or (R2, a class klk doesn't know) `G by F<root>`:
    (G, the root or None)."""
    m = re.match(r'(\S+) by F(\d+)$', why)
    if m:
        return m.group(1), int(m.group(2))
    return why, None


def class_entries(ln):
    """A `classes [..]` line's entries: F -> its text."""
    return {int(f): x for f, x in re.findall(r'\(F(\d+) ([^)]*)\)', ln)}


def klk_classes(text):
    """klk's `classes` and `classes-klk` lines (SH5c, `--given runs`), each
    (entries, {F: (G, root)} pending)."""
    out = {'classes': [], 'classes-klk': []}
    last = None
    for ln in text.split('\n'):
        w = ln.split(' ', 1)[0]
        if w in out:
            last = (class_entries(ln), {})
            out[w].append(last)
        elif w == 'class-pending' and last is not None:
            m = re.match(r'class-pending F(\d+) (\S+)(?: by F(\d+))?$', ln)
            last[1][int(m.group(1))] = (m.group(2), int(m.group(3)) if m.group(3) else int(m.group(1)))
    return out


def check_classes(res, sec, so, tags, path, rp=None):
    """klk's classes (SH5c) against klc's `classes` lines: the replay's
    (`classes`, klc's runs in klc's order, klk's `classify`) and klk's own
    worklist's (`classes-klk`, the same greatest fixpoint), each entry
    equal or pending (R2: its group, the root's step not built and among
    the root's tags). Where klk's runs pend before its first (`rp`, own.rs's
    run pending, SH5d), klc's are pending."""
    mine = klk_classes(so)
    for w in ('classes', 'classes-klk'):
        if not mine[w] and rp is not None and rp[0] == 0:
            g = rp_group(res, rp, tags, path, w)
            for ln in sec.classes:
                res['runs'][f'{w} pending {g}'] += len(class_entries(ln))
            continue
        if len(mine[w]) != len(sec.classes):
            res['fail'].append(f'klk printed {len(mine[w])} {w} lines, klc {len(sec.classes)}')
            continue
        for ln, (ent, pd) in zip(sec.classes, mine[w]):
            want = class_entries(ln)
            if set(ent) | set(pd) != set(want) or set(ent) & set(pd):
                res['fail'].append(f'{w}: candidates klc {sorted(want)}, klk {sorted(ent)} pending {sorted(pd)}')
                continue
            for f, x in want.items():
                if f in pd:
                    g, root = pd[f]
                    g = g[4:] if g.startswith('sh5-') else g
                    if pending_ok(Proxy(res), g, f'{path} {w} F{f}') and g not in tags.get(root, set()):
                        res['fail'].append(f'{w} F{f} pending {g} by F{root}, not among its tags {sorted(tags.get(root, set()))}')
                    res['runs'][f'{w} pending {g}'] += 1
                elif ent[f] == x:
                    res['runs'][f'{w} equal'] += 1
                else:
                    res['runs'][f'{w} differ'] += 1
                    if len(res['fail']) < 3:
                        res['fail'].append(f'{w} F{f}: klc {x}, klk {ent[f]}')


def runs_pending(text):
    """klk's own runs' end (SH5d, `stage own` without `--given runs`): its
    `runs-pending G by F<root>` line ((the number of runs before it, G,
    root) or None) and its `final xpart [..]` list (or None)."""
    n, rp, fin = 0, None, None
    for ln in text.split('\n'):
        if ln.startswith('cfg F'):
            n += 1
        elif ln.startswith('runs-pending ') and rp is None:
            m = re.match(r'runs-pending (\S+) by F(\d+)$', ln)
            rp = (n, m.group(1), int(m.group(2)))
        elif ln.startswith('final xpart '):
            fin = ln[len('final xpart '):]
    return rp, fin


def rp_group(res, rp, tags, path, what):
    """`runs-pending`'s group, checked as a pend (R2: its step not built,
    and among the root's tags)."""
    g = rp[1][4:] if rp[1].startswith('sh5-') else rp[1]
    g = CFG_PENDS.get(g, g)
    if pending_ok(Proxy(res), g, f'{path} {what} runs-pending') and g not in tags.get(rp[2], set()):
        res['fail'].append(f'{what}: runs pending {g} by F{rp[2]}, not among its tags {sorted(tags.get(rp[2], set()))}')
    return g


def check_final(res, sec, fin, rp):
    """klk's xpart set (SH5d, its own pass 1's and R2's) against klc's
    `final xpart [..]`, where klk knows it."""
    theirs = None
    for ln in sec.final:
        m = re.match(r'final xpart (\[.*?\]) flowing ', ln)
        if m:
            theirs = m.group(1)
    if fin is None:
        if theirs is not None and rp is None:
            res['fail'].append(f'klc\'s final xpart {theirs}, klk printed none')
        return
    # (`unknown [F..]`: functions whose cross klk doesn't know, which
    # nothing names: klc's set may have them or not.)
    m = re.match(r'(\[.*?\])(?: unknown \[(.*)\])?$', fin)
    fin, unk = m.group(1), set(re.findall(r'F(\d+)', m.group(2) or ''))
    if theirs is not None and unk:
        theirs = '[' + ' '.join(x for x in re.findall(r'\(F\d+ [^)]*\)', theirs) if re.match(r'\(F(\d+)', x).group(1) not in unk) + ']'
    if theirs is None:
        res['fail'].append(f'klk\'s final xpart {fin}, klc printed none')
    elif theirs == fin:
        res['runs']['final xpart equal'] += 1
    else:
        res['runs']['final xpart differ'] += 1
        res['fail'].append(f'final xpart: klc {theirs}, klk {fin}')


def klk_cfg_runs(text):
    """klk's `stage own --only cfg` output: (F, label, body lines or None,
    why pending)."""
    out = []
    lines = text.split('\n')
    i = 0
    while i < len(lines):
        ln = lines[i]
        i += 1
        if not ln.startswith('cfg '):
            continue
        m = re.match(r'cfg F(\d+) at (\S+)(?: pending (.*))?$', ln)
        if m.group(3) is not None:
            out.append((int(m.group(1)), m.group(2), None, m.group(3)))
            continue
        body = []
        while i < len(lines) and lines[i] != 'end-cfg':
            body.append(lines[i])
            i += 1
        i += 1
        out.append((int(m.group(1)), m.group(2), body, None))
    return out


def own_cfg_one(a, raw, r, fmap, table, tmp):
    """The own form's graphs (SH5a1, `--only cfg`): klk's `stage own --given
    classes,runs --only cfg` on klc's B dump, every graph klc built between
    hooks B and C against klc's, line for line (its `site` lines left out,
    a `same` graph the one it repeats)."""
    key, path = r['key'], r['path']
    res = {'key': key, 'path': path, 'opts': r['opts'], 'fns': {}, 'fail': [], 'unsound': [], 'runs': collections.Counter()}
    sec = Sh5(raw)
    if not sec.reached:
        res['skip'] = 'B not reached'
        return res
    tags = tags_of(sec, fmap, table)
    dp = os.path.join(tmp, key + '.B')
    with open(dp, 'wb') as f:
        f.write(raw)
    rc, so, se, t = klk_run([a.klk, 'stage', 'own', '--only', 'cfg', '--from-dump', dp, '--src-dir', os.path.dirname(path), '--libdir', os.path.join(REPO, 'lib')], os.path.dirname(path))
    os.remove(dp)
    res['rc'] = rc
    res['secs'] = t
    if rc != 0:
        res['fail'].append(f'klk stage own --only cfg exit {rc}: {se.strip()[-300:]}')
        return res
    ir = [ln for ln in so.split('\n') if ln.startswith('inst-regions ')]
    if ir == sec.inst_regions:
        res['runs']['inst-regions equal'] += len(ir)
    else:
        res['fail'].append(f'inst-regions differ: klc {sec.inst_regions[:2]}, klk {ir[:2]}')
    rp, fin = runs_pending(so)
    check_classes(res, sec, so, tags, path, rp)
    check_final(res, sec, fin, rp)
    mine = klk_cfg_runs(so)
    if rp is not None:
        # (klk's runs end at `runs-pending`: klc's from there pend, R2.)
        if len(mine) != rp[0] or len(sec.cfgs) < rp[0]:
            res['fail'].append(f'klk printed {len(mine)} graphs before runs-pending at {rp[0]}, klc built {len(sec.cfgs)}')
            return res
        g = rp_group(res, rp, tags, path, 'graphs')
        res['runs']['pending ' + g] += len(sec.cfgs) - rp[0]
    elif len(mine) != len(sec.cfgs):
        res['fail'].append(f'klk printed {len(mine)} graphs, klc built {len(sec.cfgs)}')
        return res
    for n, ((k, f, lab, _same, _ln), (g, lab2, body, why)) in enumerate(zip(sec.cfgs, mine)):
        if (f, lab) != (g, lab2):
            res['fail'].append(f'graph {n}: klc F{f} at {lab}, klk F{g} at {lab2}')
            return res
        if body is None:
            # (A run klk can't build yet: its group's step, not built (the
            # ratchet), and among the function's tags.)
            g0, root = split_why(why)
            root = f if root is None else root
            g = CFG_PENDS.get(g0, g0[4:] if g0.startswith('sh5-') else g0)
            if g not in GROUPS:
                res['fail'].append(f'F{f} at {lab}: klk pends {why!r}, no group')
            elif pending_ok(Proxy(res), g, f'{path} F{f} at {lab}') and g not in tags.get(root, set()):
                res['fail'].append(f'F{f} at {lab} pending {why} ({g}), not among F{root}\'s tags {sorted(tags.get(root, set()))}')
            res['runs']['pending ' + g] += 1
            continue
        want = [x for x in sec.cfg_text[k] if not SITE_LINE.match(x)]
        if want == body:
            res['runs']['equal'] += 1
            continue
        res['runs']['differ'] += 1
        if len(res['fail']) < 3:
            d = list(difflib.unified_diff(want, body, 'klc', 'klk', n=1, lineterm=''))[2:14]
            res['fail'].append(f'F{f} at {lab} (graph {n}) differs:\n      ' + '\n      '.join(d))
    return res


def klk_own_diags(text):
    """klk's `stage own --given classes,runs`: own-diags per function (F ->
    lines, or ('pending', G)) and its runs ([F, label, why pending or None,
    fn-diags lines or None])."""
    lines = text.split('\n')
    own, runs = {}, []
    i = 0
    while i < len(lines):
        ln = lines[i]
        m = re.match(r'own-diags F(\d+) (pending (\S+)|\d+)$', ln)
        if m:
            if m.group(3):
                own[int(m.group(1))] = ('pending', m.group(3))
                i += 1
                continue
            j = i + 1
            while j < len(lines) and lines[j].startswith('  '):
                j += 1
            own[int(m.group(1))] = lines[i:j]
            i = j
            continue
        m = re.match(r'cfg F(\d+) at (\S+)( pending (.*))?$', ln)
        if m:
            runs.append([int(m.group(1)), m.group(2), m.group(4), None])
        elif (ln.startswith('fn-diags F') or ln.startswith('pre-diags F') or ln.startswith('nocls-diags F')) and runs:
            j = i + 1
            while j < len(lines) and lines[j].startswith('  '):
                j += 1
            if ln.startswith('nocls-diags'):
                runs[-1].append(lines[i:j])
            else:
                runs[-1][3] = lines[i:j]
            i = j
            continue
        i += 1
    return own, runs


def klc_diag_blocks(raw):
    """klc's own-diags (F -> lines) and its runs' fn-diags (in run order),
    their `site` lines left out."""
    lines = raw.split('\n')
    own, runs = {}, []
    i, on = 0, False
    while i < len(lines):
        ln = lines[i]
        if ln == 'sh5':
            on = True
        elif ln == 'end-sh5':
            break
        elif on and ln.startswith('cfg #'):
            m = re.match(r'cfg #\d+ F(\d+) at (\S+)', ln)
            runs.append([int(m.group(1)), m.group(2), None])
        elif on and (ln.startswith('fn-diags F') or ln.startswith('own-diags F')):
            j = i + 1
            body = [ln]
            while j < len(lines) and lines[j].startswith('  '):
                if not SITE_LINE.match(lines[j]):
                    body.append(lines[j])
                j += 1
            if ln.startswith('own-diags'):
                own[int(ln.split(' ')[1][1:])] = body
            elif runs:
                runs[-1][2] = body
            i = j
            continue
        i += 1
    return own, runs


_EARLY = {}


def early_ranges(src_root):
    """borrow.rs's lines whose diagnostics come before the loans' in a
    function's list (check_one_in): `Builder`'s and `Moves`' impls and
    `drop_warning` (the builder's). `confine_diag` is the builder's and the
    loans' both: counted late."""
    if src_root in _EARLY:
        return _EARLY[src_root]
    lines = open(os.path.join(src_root, 'src/borrow.rs')).read().split('\n')
    out = []
    for k, ln in enumerate(lines):
        if ln.startswith("impl<'a> Builder<'a> {") or ln.startswith("impl<'a> Moves<'a> {") or ln.startswith('fn drop_warning('):
            j = k + 1
            while j < len(lines) and lines[j] != '}':
                j += 1
            out.append((k + 1, j + 1))
    _EARLY[src_root] = out
    return out


def late_site(site, src_root):
    """Is a diagnostic at `site` (`src/borrow.rs:1234`) after the moves' in
    its function's list (the loans', escape_warnings', overwrites')?"""
    if not site:
        return False
    f, _, line = site.rpartition(':')
    if not f.endswith('borrow.rs'):
        return f.endswith('loans.rs')
    return not any(lo <= int(line) <= hi for lo, hi in early_ranges(src_root))


def own_one(a, raw, r, fmap, table, tmp):
    """The own form on one job (SH5a2): klk's `stage own` (SH5d: its own
    runs, `held_classes`' replayed in klc's order, which since KF8 is
    klk's worklist's own, ascending) on klc's B dump, each function's own-diags and each run's
    fn-diags against klc's, line for line (`site` lines left out). A
    function or run klk pends: its group's step not built (the ratchet) and
    among the function's tags; klc's errors where klk neither pends nor
    gives them: UNSOUND."""
    if getattr(a, 'only', None) == 'cfg':
        return own_cfg_one(a, raw, r, fmap, table, tmp)
    key, path = r['key'], r['path']
    res = {'key': key, 'path': path, 'opts': r['opts'], 'fns': {}, 'fail': [], 'unsound': [], 'runs': collections.Counter()}
    sec = Sh5(raw)
    if not sec.reached:
        res['skip'] = 'B not reached'
        return res
    tags = tags_of(sec, fmap, table)
    dp = os.path.join(tmp, key + '.B')
    with open(dp, 'wb') as f:
        f.write(raw)
    rc, so, se, t = klk_run([a.klk, 'stage', 'own', '--from-dump', dp, '--src-dir', os.path.dirname(path), '--libdir', os.path.join(REPO, 'lib')], os.path.dirname(path))
    os.remove(dp)
    res['rc'] = rc
    res['secs'] = t
    if rc != 0:
        res['fail'].append(f'klk stage own exit {rc}: {se.strip()[-300:]}')
        return res
    text = raw.decode('utf-8', 'replace') if isinstance(raw, bytes) else raw
    k_own, k_runs = klk_own_diags(so)
    c_own, c_runs = klc_diag_blocks(text)
    # (klc's entries with their sites, by run: a `classes` run has none.)
    full_runs, j = [], 0
    for c in c_runs:
        if c[2] is not None and j < len(sec.fn_diags):
            full_runs.append(sec.fn_diags[j][1])
            j += 1
        else:
            full_runs.append(None)
    src_root = a.klc_src or REPO

    def errs(lines):
        return any(re.match(r'  diag \d+ \d+ error ', x) for x in lines or [])

    def pend(f, g, what):
        g, root = split_why(g)
        root = f if root is None else root
        g = CFG_PENDS.get(g, g)
        if g.startswith('sh5-'):
            g = g[4:]
        if pending_ok(Proxy(res), g, f'{path} F{f} {what}') and g not in tags.get(root, set()):
            res['fail'].append(f'F{f} {what} pending {g} (by F{root}), not among its tags {sorted(tags.get(root, set()))}')
        return g

    rp, fin = runs_pending(so)
    check_classes(res, sec, so, tags, path, rp)
    check_final(res, sec, fin, rp)

    for f in sorted(set(c_own) | set(k_own)):
        x, y = c_own.get(f), k_own.get(f)
        if isinstance(y, tuple):
            res['runs']['own-diags pending ' + pend(f, y[1], 'own-diags')] += 1
        elif x == y:
            res['runs']['own-diags equal'] += 1
        else:
            res['runs']['own-diags differ'] += 1
            if errs(x) and not errs(y):
                res['unsound'].append(f'{path} F{f}: own-diags klc {(x or [None])[:2]}, klk {(y or [None])[:2]}')
            elif len(res['fail']) < 3:
                res['fail'].append(f'F{f} own-diags differ:\n      klc ' + '\n          '.join(x or ['(none)']) + '\n      klk ' + '\n          '.join(y or ['(none)']))
    if rp is not None:
        # (klk's runs end at `runs-pending`: klc's from there pend, R2.)
        if len(k_runs) != rp[0] or len(c_runs) < rp[0]:
            res['fail'].append(f'klk ran {len(k_runs)} graphs before runs-pending at {rp[0]}, klc {len(c_runs)}')
            return res
        g = rp_group(res, rp, tags, path, 'runs')
        res['runs']['fn-diags pending ' + g] += len(c_runs) - rp[0]
        c_runs = c_runs[:rp[0]]
    elif len(c_runs) != len(k_runs):
        res['fail'].append(f'klk ran {len(k_runs)} graphs, klc {len(c_runs)}')
        return res
    def prefix(n, f, lab, x, y, what):
        """klk's `what` (the builder's errors and the moves') the start of
        klc's list `x`, and the rest of it the loans' and after."""
        mine, theirs = y[1:], (x or [])[1:]
        cut = len(mine)
        ndiag = sum(1 for z in mine if z.startswith('  diag '))
        if theirs[:cut] != mine or full_runs[n] is None:
            res['runs'][what + ' differ'] += 1
            res['fail'].append(f'F{f} at {lab} (run {n}) {what} not the start of klc\'s:\n      klc ' + '\n          '.join(theirs or ['(none)']) + '\n      klk ' + '\n          '.join(mine or ['(none)']))
            return
        bad = [d for d in full_runs[n][ndiag:] if not late_site(d[5], src_root)]
        if bad:
            res['runs'][what + ' missing'] += 1
            res['fail'].append(f'F{f} at {lab} (run {n}): klc {bad[0][2]} {bad[0][3]!r} (site {bad[0][5]}) is no loan\'s, but klk\'s {what} lack it')
        else:
            res['runs'][what + ' equal'] += 1

    for n, ((f, lab, x), kr) in enumerate(zip(c_runs, k_runs)):
        g, lab2, why, y = kr[:4]
        if (f, lab) != (g, lab2):
            res['fail'].append(f'run {n}: klc F{f} at {lab}, klk F{g} at {lab2}')
            return res
        if len(kr) > 4 and x is not None:
            prefix(n, f, lab, x, kr[4], 'nocls-diags')
        if why is not None:
            res['runs']['fn-diags pending ' + pend(f, why, f'at {lab}')] += 1
            if y is not None and x is not None:
                # (Pending at the loans: klk's `pre-diags`, the builder's
                # errors and the moves', which klk build and check refuse
                # on.)
                prefix(n, f, lab, x, y, 'pre-diags')
            continue
        if x == y:
            res['runs']['fn-diags equal'] += 1
            continue
        res['runs']['fn-diags differ'] += 1
        if errs(x) and not errs(y):
            res['unsound'].append(f'{path} F{f} at {lab} (run {n}): klc errs, klk doesn\'t: {x[:2]}')
        elif len(res['fail']) < 3:
            res['fail'].append(f'F{f} at {lab} (run {n}) fn-diags differ:\n      klc ' + '\n          '.join(x or ['(none)']) + '\n      klk ' + '\n          '.join(y or ['(none)']))
    return res


def run_form(a, name, one):
    """The jobs (`form_jobs`) through `one`, each result yielded with the
    tally; a job klc fails on is counted here (exempt) or failed."""
    cdir = cache_dir(a)
    if not os.path.exists(os.path.join(cdir, COMPLETE)):
        sys.exit(f'sh5.py {name}: {cdir} is not a complete cache (sh5.py cache; reindex)')
    ix = read_index(cdir)
    CACHE_OF[:] = [cdir]
    fmap = fn_map(os.path.join(a.klc_src or REPO, 'src'))
    table = read_sites()
    tmp = os.path.join(CORPUS, 'tmp', f'{name}-{os.getpid()}')
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp, exist_ok=True)
    t = Tally('')
    jobs = form_jobs(a, ix, tmp, t)
    t.name = f'{name} form: {len(jobs)} jobs, cache {os.path.basename(cdir)}, klk {a.klk}, checkout {REPO}'
    exempt = read_exempt()
    seen = set()
    t0 = time.time()

    def go(job):
        raw = job_raw(cdir, job)
        if raw is None:
            return {'klc_fail': job['klc_fail'], 'id': job['id'], 'path': job['path'], 'opts': job['opts']}
        res = one(a, raw, job, fmap, table, tmp)
        res['src'] = job['src'] if job['src'] == 'cache' else 'fresh (' + job['why'] + ')'
        return res

    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for n, res in enumerate(ex.map(go, jobs)):
            if 'klc_fail' in res:
                if res['id'] in exempt:
                    seen.add(res['id'])
                    t.add('jobs klc fails on (exempt: sh5-exempt.txt)')
                else:
                    t.failed(f'{res["path"]} {res["opts"]}: klc fails ({res["klc_fail"][:160]}), not in sh5-exempt.txt')
            else:
                t.add('jobs judged, B dump ' + ('from the cache' if res['src'] == 'cache' else res['src']))
                yield t, res
            if n % 2000 == 1999:
                print(f'  {n + 1} jobs, {time.time() - t0:.0f} s', flush=True)
    if a.every == 1 and a.probes == 1 and not os.environ.get('SH5_KEYS'):
        for jid in sorted(set(exempt) - seen):
            t.failed(f'sh5-exempt.txt: {jid} no longer fails (remove it)')
    shutil.rmtree(tmp, ignore_errors=True)
    t.add('seconds', int(time.time() - t0))


def own_form(a):
    t = None
    for t, res in run_form(a, 'own', own_one):
        where = f'{res["path"]} {res["opts"]}'
        if 'skip' in res:
            t.add('programs not reaching B (klc)')
            continue
        t.add('programs')
        for f in res['fail']:
            t.failed(f'{where}: {f}')
        t.unsound += [u + ' ' + res['opts'] for u in res['unsound']]
        for f, c in res['fns'].items():
            t.add('functions ' + c)
        for c, n in res.get('runs', {}).items():
            t.add(('' if c.startswith('own-diags') or c.startswith('fn-diags') else 'graphs ') + c, n, ex=where if 'differ' in c else None)
    return t.report()


def views_one(a, raw, r, fmap, table, tmp):
    key, path = r['key'], r['path']
    opts = r['opts'].split()
    res = {'key': key, 'path': path, 'opts': r['opts'], 'c': collections.Counter(), 'fail': []}
    sec = Sh5(raw)
    if '--test' in opts:
        res['skip'] = '--test (klk build has none)'
        return res
    if not sec.has:
        # (klc's dump has no section: it couldn't read the input.)
        res['skip'] = 'no klc section (input unread)'
        return res
    dp = os.path.join(tmp, key + '.klk.B')
    cmd = [a.klk, 'build', '--trust', '--pinned', '--libdir', os.path.join(REPO, 'lib'), '--dump-at', 'B', '--sh5', '-o', dp] + opts + [os.path.basename(path)]
    rc, so, se, t = klk_run(cmd, os.path.dirname(path))
    res['rc'] = rc
    # (SH5f: the records f8walk and R9's closures make, in klk's B dump
    # where klk reached B, against klc's: the `f8 ...` and `f8_fn` lines,
    # and the admitted line's `closures` and `closure_structs`.)
    mine_recs = None
    if os.path.exists(dp):
        with open(dp, 'rb') as f:
            mine_recs = b_records(f.read())
        os.remove(dp)
    if rc == 'timeout' or rc not in (0, 1, 3):
        res['fail'].append(f'klk build exit {rc}: {se.strip()[-300:]}')
        return res
    mine = Sh5(so)
    if not mine.has and rc == 1 and '--lib' in opts and 'klausscpu-none' in opts:
        # (klk build refuses a bare-metal --lib before its front end, where
        # klc's driver does too, after the dumps' hooks.)
        res['skip'] = 'refused before the front end (bare-metal --lib)'
        return res
    if not mine.has:
        res['fail'].append('klk printed no sh5 section')
        return res
    c = res['c']
    if mine_recs is None:
        c['records: klk refuses before B'] += 1
    else:
        theirs = b_records(raw)
        if not theirs:
            # (klc refused before B, in a pass klk doesn't run yet: SH5's.)
            c['records: klc refuses before B (klk reaches it)'] += 1
        for k in (sorted(set(mine_recs) | set(theirs)) if theirs else []):
            if mine_recs.get(k) == theirs.get(k):
                c[f'records {k} equal'] += 1
            else:
                res['fail'].append(f'records {k}: klc {theirs.get(k, "-")[:160]!r}, klk {mine_recs.get(k, "-")[:160]!r}')
    items, passes = front_pends(mine.pending_front)
    fronts = bool(items or passes)
    # (A difference is a failure, unless klk's front end left something
    # pending that holds it: SH5a0's built review, MINOR 2.)
    listed = r['id'] in FRONT_JOBS()
    if mine.at_a == sec.at_a:
        c['sh5-a count equal'] += 1
    elif items and listed:
        c['sh5-a count differs (klk pends items)'] += 1
        res.setdefault('notes', []).append(f'sh5-a count: klc {sec.at_a}, klk {mine.at_a}, klk pends {sorted({w for _, _, w in items})}: {path} {r["opts"]}')
    else:
        res['fail'].append(f'the count at A: klc {sec.at_a}, klk {mine.at_a}')
    pend = {}
    for ln in mine.pending:
        w = ln.split(' ')
        if w[1] == 'pass':
            pend['pass ' + w[2]] = w[3][4:] if w[3].startswith('sh5-') else w[3]
        else:
            pend[w[1]] = w[2][4:] if w[2].startswith('sh5-') else w[2]
    for k, g in pend.items():
        if g == 'front':
            # (SH5a2: `mixed`, base's and built, pends on the front end
            # where a function pends and `checked_parts` doesn't run.)
            if not fronts:
                res['fail'].append(f'klk pends {k} on its front end, which left nothing pending')
            c[f'pending {k} front'] += 1
            continue
        want = VIEW_PENDS.get(k)
        if want is None:
            res['fail'].append(f'klk pends {k}, which klk\'s section at B doesn\'t have')
        elif g != want and g != 'a1':
            res['fail'].append(f'klk pends {k} on {g}, which is {want}\'s')
        pending_ok(Proxy(res), g, f'{path}: {k}')
        c[f'pending {k} {g}'] += 1
    # The graph's records at B (SH5a1): klk's line equal to klc's, unless
    # klk pends it or klc didn't reach B.
    for k in ('lt_leaves', 't_outlives'):
        if k in pend:
            continue
        mk, kc = mine.recs_b.get(k), sec.recs_b.get(k)
        if kc is None:
            c[f'record {k}: klc has none (B not reached)'] += 1
        elif mk == kc:
            c[f'record {k} equal'] += 1
        else:
            res['fail'].append(f'record {k}: klc {kc[:120]!r}, klk {(mk or "none")[:120]!r}')
    # The obligations at A and the verdicts at B (SH5b-2): klk's lines
    # klc's, unless klk pends them (on its front end) or klc didn't reach
    # the hook. (`stmt`: klk doesn't keep klc's `stmt_lo`, which places a
    # quick fix only, SH5b-1's decision 2.)
    if 'records-a' not in pend:
        if sec.at_a is None:
            c['records-a: klc has none (A not reached)'] += 1
        else:
            ka = [re.sub(r' stmt (None|Some\(\d+\))', ' stmt -', x) for x in sec.recs_a]
            if ka == mine.recs_a:
                c['records-a equal'] += 1
            else:
                k = next((i for i in range(min(len(ka), len(mine.recs_a))) if ka[i] != mine.recs_a[i]), min(len(ka), len(mine.recs_a)))
                res['fail'].append(f'records-a: {len(ka)} klc, {len(mine.recs_a)} klk; the first that differs ({k}): klc {(ka[k] if k < len(ka) else "-")[:160]!r}, klk {(mine.recs_a[k] if k < len(mine.recs_a) else "-")[:160]!r}')
    for k, pk in (('verdicts call_only', 'verdicts'), ('verdicts result_only', 'verdicts'), ('view_verdicts', 'view_verdicts')):
        if pk in pend:
            continue
        mk, kc = mine.recs_b.get(k), sec.recs_b.get(k)
        if kc is None:
            c[f'record {k}: klc has none (B not reached)'] += 1
        elif mk == kc:
            c[f'record {k} equal'] += 1
        else:
            res['fail'].append(f'record {k}: klc {kc[:160]!r}, klk {(mk or "none")[:160]!r}')
    # The A -> B passes: each klc range klk's too (its count of
    # diagnostics), or pending.
    mr = {lab: (fr, to) for lab, fr, to in mine.passes}
    for lab, fr, to in sec.passes:
        if lab not in VIEW_PASSES:
            continue
        if lab not in mr:
            if 'pass ' + lab not in pend:
                res['fail'].append(f'klc\'s pass {lab}: klk neither runs nor pends it')
            continue
        n1 = (to - fr) if to is not None else None
        n2 = mr[lab][1] - mr[lab][0]
        if n1 == n2:
            c[f'pass {lab} equal'] += 1
        elif listed and (lab in passes or (lab == 'expansion' and items)):
            c[f'pass {lab} differs (klk pends)'] += 1
            res.setdefault('notes', []).append(f'pass {lab}: klc {n1}, klk {n2}, klk pends: {path} {r["opts"]}')
        else:
            res['fail'].append(f'pass {lab}: klc {n1} diagnostics, klk {n2}')
    if fronts:
        c['programs where klk\'s front end pends'] += 1
    return res


# klc's passes between hooks A and B (the views form), and what klk's
# section may pend at B, with the group (§2.4) each is.
VIEW_PASSES = ['callonly', 'impls_keep', 'viewparams', 'obligations', 'mixed', 'linux', 'expansion', 'recursive_views', 'contexts', 'r9_walk', 'f8walk']
VIEW_PENDS = {'records-a': 'j', 'verdicts': 'j', 'view_verdicts': 'va', 'lt_leaves': 'a1', 't_outlives': 'a1'}
VIEW_PENDS.update({'pass ' + p: PASSES[p] for p in VIEW_PASSES if PASSES[p] not in ('sh2d',)})


def b_records(raw):
    """A B dump's SH5f records: the `f8` and `f8_fn` lines, and the
    `admitted` line's closures (R9's)."""
    out = {}
    text = raw.decode('utf-8', 'replace') if isinstance(raw, bytes) else raw
    for ln in text.split('\n'):
        if ln.startswith('f8 ') and ' f8_locals ' in ln:
            out['f8'] = ln
        elif ln.startswith('f8_fn '):
            out['f8_fn'] = ln
        elif ln.startswith('admitted calls '):
            m = re.search(r' (closures \[.*?\] closure_structs \[.*?\]) exempt ', ln)
            out['closures'] = m.group(1) if m else ln
    return out


_front_jobs = []


def FRONT_JOBS():
    """The jobs sh5-ratchet.txt lists front-end pends for: only there may
    klk's pends explain a difference in the views form (F3)."""
    if not _front_jobs:
        rat = read_ratchet()
        _front_jobs.append({e[0] for e in rat['front']} if rat else set())
    return _front_jobs[0]


def views_form(a):
    t = None
    for t, res in run_form(a, 'views', views_one):
        where = f'{res["path"]} {res["opts"]}'
        if 'skip' in res:
            t.add('skipped: ' + res['skip'])
            continue
        t.add('programs')
        for f in res['fail']:
            t.failed(f'{where}: {f}')
        for k, v in res['c'].items():
            t.add(k, v)
        for n in res.get('notes', []):
            t.note(n)
    t.notes.sort()
    return t.report()


# The passes `klk check` runs (pipeline.kl `front`): the rest pend.
KLK_CHECK_PASSES = {'check', 'callonly', 'impls_keep', 'viewparams', 'obligations', 'mixed', 'linux', 'expansion', 'recursive_views', 'contexts',
                    'r9_walk', 'f8walk', 'own', 'borrow', 'held_value_gates', 'hidden_names'}
# mono's passes and `late` (to hook D), which `klk check` runs since SH5h-2
# (plan §55): where something before hook C pends they pend whole on it;
# where the instance check pends, it, `mixed_inst` and `late` do.
MONO_CHECK_PASSES = {'mono', 'recursive_views_inst', 'backstop', 'unaccounted', 'check_instances', 'mixed_inst', 'late'}
KLK_CHECK_PASSES |= MONO_CHECK_PASSES
# check.rs's passes between hooks B and C that `klk check` runs since
# SH5a2 (ownstage.kl `run_checked`). A function klk can't check yet is a
# `pending-item` on its group; a pass may pend whole on a group (its
# graphs' records aren't klk's yet, or a pending function may make klc's
# later passes run: `run_checked`'s doc), or on `front` where klk's front
# end left something pending (its callers' graphs call a stand-in).
SH5A2_PASSES = {'own', 'borrow', 'held_value_gates', 'hidden_names'}
# The passes after the bridge `klk check` runs, or pends whole (on `front`
# or an SH5 group): R9's and F8's walks since SH5a2's merge of SH5f1, and
# SH5a2's.
CHECK_WHOLE_PASSES = SH5A2_PASSES | {'r9_walk', 'f8walk'} | MONO_CHECK_PASSES
# check.rs's parts between hooks A and B that klk runs since SH5b-1
# (pipeline.kl `checked_parts`), except where a function pends: then klk
# pends them on their groups (`pending check sh5b-skipped`).
SH5B_PASSES = {'callonly', 'impls_keep', 'viewparams', 'obligations', 'mixed'}

# The passes up to hook B that `klk build` runs (pipeline.kl's `front()`,
# `checked_parts` and the walks after the bridge), each with the step that
# ported it: a klc refusal in one of them is one `klk build` must give too,
# so `stages.py fail` calls a job where klk builds it WRONG, never a
# baseline entry (SH5's design §2.5.3, the UNSOUND rule; the SH5f1 built
# review's MINOR 1). Each step that ports a pass adds it here.
KLK_BUILD_PASSES = {
    'check': 'SH2',
    'linux': 'SH4b5', 'expansion': 'SH2d3', 'contexts': 'SH4b5',
    'callonly': 'SH5b-1', 'impls_keep': 'SH5b-1', 'viewparams': 'SH5b-1', 'obligations': 'SH5b-1', 'mixed': 'SH5b-1',
    'recursive_views': 'SH5f1', 'r9_walk': 'SH5f1', 'f8walk': 'SH5f1',
    # (SH5a2's: a klc error in them is excused only where `klk check` pends
    # that diagnostic, stages.py `builds_covered`.)
    'own': 'SH5a2', 'held_value_gates': 'SH5a2', 'hidden_names': 'SH5a2',
    # (Mono's, SH5h-1: klk build runs them whole; `check_instances` as
    # SH5a2's are, its own.rs and borrow.rs parts pending per group.)
    'recursive_views_inst': 'SH5h-1', 'backstop': 'SH5h-1', 'unaccounted': 'SH5h-1', 'mixed_inst': 'SH5h-1',
    'check_instances': 'SH5h-1',
    # (SH5h-2: mono's own refusals and those after it to hook D, SH3c's and
    # SH4b's, which klk build runs whole.)
    'mono': 'SH3c', 'late': 'SH3c',
}
# KLK_BUILD_PASSES whose klc errors are excused where `klk check` pends
# that diagnostic (stages.py `builds_covered`): SH5a2's, and the instance
# check (SH5h-1), which `klk check` pends whole until SH5h.
BUILD_PER_DIAG = SH5A2_PASSES | {'check_instances'}

# The site groups (sh5-sites.txt) of a pass klk ports in part, by group:
# a klc error in pass `borrow` whose site is one of them is one `klk
# build` must refuse too (`sh5-graph-error`, the builder's errors: SH5a1,
# §43.6), though the pass's other sites (the moves', the loans') are
# SH5a2's. Each step that ports a group of sites adds it here.
# (`base`, SH5a2's sites of the moves and the loans, and SH5b-2's of the
# loans, th, j and va, plan §46: excused only where `klk check` pends that
# diagnostic, KLK_BUILD_PER_DIAG.)
# (`lt2`, SH5e: R9's sites are r9_walk's, a pass `klk build` runs whole
# since SH5f1, and R9H's are a1's; the entry holds a later lt2 site in
# `borrow` to the same rule, plan §54.)
KLK_BUILD_GROUPS = {'a1': 'SH5a1', 'base': 'SH5a2', 'th': 'SH5b', 'j': 'SH5b', 'va': 'SH5b', 'vb': 'SH5c', 'lt1': 'SH5d', 'lt1x': 'SH5d',
                    'lt2': 'SH5e', 'lt2x': 'SH5g', 'lt2w': 'SH5g', 'lt1p': 'SH5f', 'lt2u': 'SH5h'}
# The steps whose groups `builds_covered` judges per diagnostic: their
# sites are the loans', which klk leaves to a later step in a pending
# function (the builder's, a1's, never pend).
KLK_BUILD_PER_DIAG = {'SH5a2', 'SH5b', 'SH5c', 'SH5d', 'SH5g', 'SH5f'}
KLK_BUILD_GROUP_PASSES = {'borrow'}

_site_tables = []


def ported_refusals(klc, path, opts, src_root=None):
    """Why `klk build` must refuse the job klc refuses: klc's errors in a
    pass `klk build` runs (KLK_BUILD_PASSES), or at a site of a group it
    ports (KLK_BUILD_GROUPS: `src_root`'s klc sources map the sites, the
    worktree's by default), from a fresh `--sh5` B dump of the job (not
    the cache's, which may be an older klc's): [(pass or group, message)];
    None if klc gives no dump."""
    rc, out, _, _ = run_dump(klc, path, opts, 'B')
    if rc not in (0, 1) or b'\nsh5\n' not in out:
        return None
    sec = Light(out)
    res = []
    for k, d in enumerate(sec.diags):
        if d[2] != 'error':
            continue
        p = sec.pass_of(k)
        if p in KLK_BUILD_PASSES:
            res.append((p, d[3]))
        elif p in KLK_BUILD_GROUP_PASSES and k in sec.sites:
            if not _site_tables:
                _site_tables.append((fn_map(os.path.join(src_root or REPO, 'src')), read_sites()))
            fmap, table = _site_tables[0]
            g = table.get(site_key(fmap, sec.sites[k], d[3]))
            if g in KLK_BUILD_GROUPS:
                res.append((g, d[3]))
    return res


def skip_test(sec, raw, which):
    """R3: where klk's skip test holds, klc's records for the pass are empty,
    its range has no diagnostics, and klc's own data for the predicate
    agrees (SH5a0's built review, MINOR 3: the `f8` line for f8walk, every
    builder's `inputs .. gate` for lt2x, the call-only, result-only and
    view verdicts for callonly). The problems found."""
    if isinstance(raw, bytes):
        raw = raw.decode('utf-8', 'replace')
    bad = []
    ranges = {'callonly': ['callonly', 'impls_keep', 'viewparams', 'obligations'], 'r9_walk': ['r9_walk'], 'f8walk': ['f8walk'], 'lt2x': []}[which]
    for k in range(len(sec.diags)):
        if sec.pass_of(k) in ranges:
            bad.append(f'diagnostic {k} in {sec.pass_of(k)}')
    if which == 'callonly':
        if sec.recs_a:
            bad.append(f'{len(sec.recs_a)} obligations at A')
        for k in ('verdicts call_only', 'verdicts result_only'):
            if ' ok)' in sec.recs_b.get(k, ''):
                bad.append(f'{k}: {sec.recs_b[k][:60]}')
        vv = sec.recs_b.get('view_verdicts')
        if vv is not None and vv != 'view_verdicts none':
            bad.append(vv[:60])
    if which == 'f8walk' and re.search(r'^f8 true ', raw, re.M):
        bad.append('klc: f8 true')
    if which == 'lt2x':
        m = re.search(r'^inputs F\d+ gate true.*$', raw, re.M)
        if m:
            bad.append(m.group(0)[:60])
        for body in sec.cfg_text.values():
            for ln in body:
                if ln.startswith('ev Confine ') or (ln.startswith('ev Borrow ') and ln.endswith('clamp true')):
                    bad.append(ln[:80])
                    break
    return bad


def sources(raw, path):
    """The program's files from the dump's `file K base B len L "NAME"`
    lines: (base, text) each (a library's from this checkout's lib/)."""
    out = []
    for m in re.finditer(r'^file \d+ base (\d+) len (\d+) fnv \S+ "(.*)"$', raw, re.M):
        name = m.group(3)
        p = os.path.join(REPO, name) if name.startswith('lib/') else os.path.join(os.path.dirname(path), name)
        try:
            # (Bytes: spans are byte offsets.)
            text = open(p, 'rb').read()
        except OSError:
            text = None
        out.append((int(m.group(1)), int(m.group(2)), text))
    return out


# The steps klk's checker pends an item on (check.kl's `pending`: b2's
# constant evaluation, SH2d's closures); a `pending-item` or a front-end
# `pending-pass` with any other is a failure (SH5a0's fix check, F1, F2).
KLK_STEPS = {'b2', 'd'}
FN_HEAD = re.compile(r'^\s*(?:pub\s+)?(?:unsafe\s+)?(?:extern\s+(?:"[^"]*"\s+)?)?(?:export\s+)?(?:test\s+)?fn\s+$')
GLOBAL_HEAD = re.compile(r'^\s*(?:pub\s+)?(?:var|let)\s+$')
CONST_HEAD = re.compile(r'^\s*(?:pub\s+)?const\s+$')
CHAR = re.compile(rb"'(?:\\.[^']*|[^\\'])'")


def skip_lex(text, i):
    """Past a string, char literal or comment at `i` (bytes), else None."""
    c = text[i:i + 1]
    if text.startswith(b'//', i):
        e = text.find(b'\n', i)
        return len(text) if e < 0 else e
    if text.startswith(b'/*', i):
        d, k = 0, i
        while k < len(text):
            if text.startswith(b'/*', k):
                d, k = d + 1, k + 2
            elif text.startswith(b'*/', k):
                d, k = d - 1, k + 2
                if d == 0:
                    return k
            else:
                k += 1
        return len(text)
    if c == b'"':
        k = i + 1
        while k < len(text) and text[k:k + 1] != b'"':
            k += 2 if text[k:k + 1] == b'\\' else 1
        return k + 1
    if c == b"'":
        m = CHAR.match(text, i)
        return m.end() if m else None
    return None


def scan(text, a, b):
    """Brackets from `a` to `b`: (depth at b, never negative, the first
    `{` at depth 0 and its match's end, a `;` at depth 0)."""
    d, k, ok, semi, body, body_end = 0, a, True, False, None, None
    while k < b:
        e = skip_lex(text, k)
        if e is not None:
            k = e
            continue
        c = text[k:k + 1]
        if c in (b'(', b'[', b'{'):
            if c == b'{' and d == 0 and body is None:
                body = k
            d += 1
        elif c in (b')', b']', b'}'):
            d -= 1
            if d < 0:
                ok = False
            if c == b'}' and d == 0 and body is not None and body_end is None:
                body_end = k + 1
        elif c == b';' and d == 0:
            semi = True
        k += 1
    return d, ok, semi, body_end


def item_ok(srcs, lo, hi, step='d'):
    """Is `lo..hi` exactly one item of the program (klk's `pending-item`),
    pending on one of klk's steps? In one file, and one of: a function
    from its name (after `fn`) to its body's `}`; a top-level `var` or
    `let` (outside every brace), or a `const`, from its name to its value's end, before the `;`;
    an `every` or `interrupt` handler from its keyword to its body's `}`.
    (Else klk could pend any span: SH5a0's fix check, F1.)"""
    if step not in KLK_STEPS:
        return False
    for base, n, text in srcs:
        if base <= lo and hi <= base + n:
            if text is None:
                return False
            if isinstance(text, str):
                text = text.encode()
            a, b = lo - base, hi - base
            if not a < b <= len(text):
                return False
            line0 = text.rfind(b'\n', 0, a) + 1
            before = text[line0:a].decode('utf-8', 'replace')
            d, ok, semi, body_end = scan(text, a, b)
            if FN_HEAD.match(before) or (before.strip() == '' and re.match(rb'(every|interrupt)\b', text[a:])):
                # (The first `{` is the body's: no braces in a signature.)
                return ok and d == 0 and body_end == b
            if GLOBAL_HEAD.match(before) or CONST_HEAD.match(before):
                # (A `var` or `let` at the top level: outside every brace,
                # so never a statement; indented in a fragment.)
                top = GLOBAL_HEAD.match(before) is None or scan(text, 0, a)[0] == 0
                return top and ok and d == 0 and not semi and text[b:].lstrip(b' \t\r\n').startswith(b';')
            return False
    return False


def front_pends(lines):
    """klk's `pending-item LO HI STEP` and `pending-pass PASS STEP` lines (a
    pass pended twice is `?`: a failure where it is read)."""
    items, passes = [], {}
    for ln in lines:
        w = ln.split(' ')
        if w[0] == 'pending-item' and len(w) == 4:
            items.append((int(w[1]), int(w[2]), w[3]))
        elif w[0] == 'pending-pass' and len(w) == 3:
            passes[w[1]] = w[2] if w[1] not in passes else '?'
    return items, passes


def ktext(d):
    """A diagnostic's whole text, its message and the lines under it, as a
    digest (KNOWN's fourth column, SH5a0's built review, MINOR 4)."""
    return hashlib.sha256((d[3] + '\n' + '\n'.join(d[4])).encode()).hexdigest()[:12]


def verdict_one(a, raw, r, fmap, table, tmp):
    key, path = r['key'], r['path']
    opts = r['opts'].split()
    res = {'key': key, 'path': path, 'opts': r['opts'], 'c': collections.Counter(), 'fail': [], 'unsound': []}
    sec = Sh5(raw)
    where = f'{path} {r["opts"]}'
    res['known'] = []
    res['front'] = []
    res['id'] = r['id']
    if raw.startswith(b"error: klc: can't read"):
        # (Not UTF-8: klc refuses to read it; so must klk.)
        rc, so, se, t = klk_run([a.klk, 'check', '--pinned', '--libdir', os.path.join(REPO, 'lib')] + opts + [os.path.basename(path)], os.path.dirname(path))
        res['c']['program unreadable ' + ('(both refuse)' if rc == 1 else 'UNSOUND' if rc == 0 else f'(klk exit {rc})')] += 1
        if rc == 0:
            res['unsound'].append(f'{where}: klk accepts a file klc can\'t read')
        elif rc != 1:
            res['fail'].append(f'klk check exit {rc} on a file klc can\'t read')
        return res
    check_ranges(Proxy(res), sec, where)
    check_sites(Proxy(res), sec, fmap, table, where)
    # (klc's driver refuses a bare-metal --lib after the dumps' hooks.)
    klc_refuses = any(d[2] == 'error' for d in sec.diags) or ('--lib' in opts and 'klausscpu-none' in opts)
    cmd = [a.klk, 'check', '--diag-keys', '--pinned', '--libdir', os.path.join(REPO, 'lib')] + opts + [os.path.basename(path)]
    rc, so, se, t = klk_run(cmd, os.path.dirname(path))
    res['rc'] = rc
    c = res['c']
    if rc not in (0, 1, 3):
        res['fail'].append(f'klk check exit {rc}: {se.strip()[-300:]}')
        return res
    lines = so.split('\n')
    skips = {}
    keys = {}
    for ln in lines:
        w = ln.split(' ')
        if w[0] == 'skip':
            skips[w[1]] = w[2]
        elif w[0] == 'key':
            keys[int(w[1])] = w[2]
    items, passes = front_pends(lines)
    srcs = None
    good = []
    for lo, hi, why in items:
        srcs = srcs if srcs is not None else sources(raw.decode('utf-8', 'replace'), path)
        if why.startswith('sh5-'):
            # (SH5a2's items are functions own.rs's run or the borrow check
            # pends: klc's own extent of one, name to body's end, from its
            # dump where klc reached B.)
            if (lo, hi) in sec.fn_items or item_ok(srcs, lo, hi):
                good.append((lo, hi, why))
                pending_ok(Proxy(res), why[4:], f'{path}: item {lo} {hi}')
            else:
                res['fail'].append(f'klk pending-item {lo} {hi} {why} is not one item of the program')
        elif item_ok(srcs, lo, hi, why):
            good.append((lo, hi, why))
        else:
            res['fail'].append(f'klk pending-item {lo} {hi} {why} is not one item of the program pending on a klk step')
    items = good
    for p, why in list(passes.items()):
        if why == '?':
            res['fail'].append(f'klk pends pass {p} twice')
        elif p in SH5B_PASSES:
            if 'pending check sh5b-skipped ' not in so:
                res['fail'].append(f'klk pends pass {p} ({why}), which it runs where no function pends')
                del passes[p]
            elif not items:
                # (klk skips them only where a function pends, which is
                # always a pending item: SH5a0's second fix check, G1.)
                res['fail'].append(f'klk pends pass {p} ({why}) as sh5b-skipped with no pending item')
                del passes[p]
            elif why == 'front' and p == 'mixed':
                # (`mixed`'s group, base, is built: SH5a2's.)
                pass
            elif not why.startswith('sh5-'):
                res['fail'].append(f'klk pends pass {p} on {why}, not an SH5 group')
                del passes[p]
            else:
                pending_ok(Proxy(res), why[4:], f'{path}: pass {p}')
        elif p in KLK_CHECK_PASSES:
            if p in CHECK_WHOLE_PASSES:
                if why == 'front':
                    if not items and 'pending check ' not in so:
                        res['fail'].append(f'klk pends pass {p} on its front end, which left nothing pending')
                elif not why.startswith('sh5-'):
                    res['fail'].append(f'klk pends pass {p} on {why}, not an SH5 group')
                else:
                    pending_ok(Proxy(res), why[4:], f'{path}: pass {p}')
            elif p not in ('linux', 'recursive_views', 'contexts'):
                res['fail'].append(f'klk pends its own pass {p} ({why}): only linux, recursive_views and contexts skip pending items')
            elif not any(w == why for _, _, w in items):
                # (linux, recursive_views and contexts pend when they meet a pending
                # function: one must be there, on the same step. F2.)
                res['fail'].append(f'klk pends pass {p} on {why!r} with no pending item on that step')
                del passes[p]
        elif p not in PASSES:
            res['fail'].append(f'klk pends an unknown pass {p}')
        elif why == 'not-run':
            # (SH5h-2: `klk check` runs mono and `late` too.)
            if PASSES[p] != 'debug':
                res['fail'].append(f'klk pends pass {p} as not-run')
        elif not why.startswith('sh5-'):
            res['fail'].append(f'klk pends pass {p} on {why}, not an SH5 group')
        else:
            pending_ok(Proxy(res), why[4:], f'{path}: pass {p}')
    # A whole pass pended for a pending function's events (`run_checked`'s
    # `later`) names their group, read from klc's own graphs: lt1p where a
    # pass-1 graph holds a Flow (the flow passes) or a HeldWrite (R2); not
    # any unbuilt group (the SH5a2 built review, MINOR 3, mutant M22). (Pends of the whole program, the
    # front end's or F8's, pend `own` too; R9's and own's pend other groups.)
    if 'own' not in passes:
        # (A run `same` as the run before it of that graph, its classes',
        # has that run's body.)
        evs = {}
        num, pass1 = None, False
        held_w = flow = False
        for ln in sec.lines:
            if ln.startswith('cfg #'):
                w = ln.split(' ')
                num, pass1 = w[1], w[4] == 'pass1'
                if ln.endswith(' same'):
                    hw, fl = evs.get(num, (False, False))
                    held_w, flow = held_w or (pass1 and hw), flow or (pass1 and fl)
                    num = None
                else:
                    evs[num] = (False, False)
            elif num is not None and (ln.startswith('ev HeldWrite ') or ln.startswith('ev Flow ')):
                hw, fl = evs[num]
                evs[num] = (hw or ln.startswith('ev HeldWrite '), fl or ln.startswith('ev Flow '))
                if pass1:
                    held_w, flow = held_w or evs[num][0], flow or evs[num][1]
        # (SH5c: V-b judged, a function with a HeldWrite pends only on a
        # later group of its own. SH5d: lt1x built, pass 2 is klk's; a
        # whole pend on lt1p needs a pass-1 graph with a Flow (the flow
        # passes), or one with a HeldWrite (a pending function's unknown
        # cross, R2, whose group lt1p may be).)
        want = {'sh5-lt1p'} if flow or held_w else set()
        for p in ('borrow', 'held_value_gates', 'view_items'):
            if passes.get(p) == 'sh5-lt1p' and passes[p] not in want:
                res['fail'].append(f'klk pends pass {p} on lt1p, but klc\'s graphs give no HeldWrite or Flow')
    # (SH5f2: LT1+'s final flowing set, where klk's borrow check ran whole,
    # against klc's, by the functions' extents.)
    kf = [ln for ln in lines if ln.startswith('final-flowing')]
    if kf:
        cf = [re.match(r'final xpart \[(.*?)\] flowing \[(.*)\]', ln) for ln in sec.final]
        cf = [m for m in cf if m]
        if not cf:
            c['final flowing: klc has none'] += 1
        else:
            # (`?X`: klk doesn't know whether X flows, R2, and nothing reads it.)
            unk = {w[1:] for w in kf[0].split(' ')[1:] if w.startswith('?')}
            theirs_f = sorted({sec.fn_extent.get(int(x), f'F{x}') for x in re.findall(r'\d+', cf[-1].group(2))} - unk)
            ours_f = sorted({w for w in kf[0].split(' ')[1:] if not w.startswith('?')})
            if unk:
                c['final flowing: klk leaves some unknown (R2, unread)'] += 1
            if theirs_f == ours_f:
                c['final flowing equal' + (' (nonempty)' if ours_f else '')] += 1
            else:
                res['fail'].append(f'final flowing: klc {theirs_f}, klk {ours_f}')
    for which, v in skips.items():
        if v == 'true':
            bad = skip_test(sec, raw, which)
            c[f'skip {which} holds'] += 1
            if bad:
                res['fail'].append(f'skip test {which} holds, but klc: {bad[:3]}')
        else:
            c[f'skip {which} {v}'] += 1
    mine = Sh5('sh5\nend-sh5\n' + so[so.find('\ndiagnostics\n') + 1:] if '\ndiagnostics\n' in so else '')
    # R1: match by (pass, function, span, kind), in order (the function is
    # `-` on both sides until SH5a2: MINOR 4, decision 18).
    theirs = collections.defaultdict(list)
    for k, d in enumerate(sec.diags):
        theirs[(sec.pass_of(k), '-', d[0], d[1], d[2])].append(d[:5] + (sec.sites.get(k), k))
    ours = collections.defaultdict(list)
    for k, d in enumerate(mine.diags):
        ours[(keys.get(k, '?'), '-', d[0], d[1], d[2])].append(d[:5] + (None, k))
    matched = []
    for kk in set(theirs) | set(ours):
        t1, t2 = theirs.get(kk, []), ours.get(kk, [])
        dk = ' '.join(str(x) for x in (kk[0],) + kk[2:])
        # (A pass klk pends whole on a group not built: its diagnostics are
        # pass 1's, which klc's later passes (pass 2, the flow passes)
        # replace for the functions they run again; their text or presence
        # isn't judged, R1's classes being for a pass klk ran without
        # pending (SH5b-2, plan §46.2, decision 4).)
        pp = passes.get(kk[0], '')
        whole = pp.startswith('sh5-') and pp[4:] in GROUPS and not step_built(GROUPS[pp[4:]])
        for i in range(max(len(t1), len(t2))):
            if i < len(t1) and i < len(t2):
                matched.append((t2[i][6], t1[i][6]))
                cls = 'equal' if t1[i][3:5] == t2[i][3:5] else 'text-differ'
                if cls != 'equal' and whole:
                    c[f'diag text-differ (pass {kk[0]} pends whole: {pp})'] += 1
                    continue
                c['diag ' + cls] += 1
                if cls != 'equal':
                    res['known'].append((key, cls, dk, ktext(t2[i]), where))
                continue
            if i < len(t2):
                if whole:
                    c[f'diag extra (pass {kk[0]} pends whole: {pp})'] += 1
                    continue
                c['diag extra'] += 1
                res['known'].append((key, 'extra', dk, ktext(t2[i]), where))
                continue
            # A klc diagnostic klk has no match for: pending only where klk
            # says so, for this diagnostic (SH5a0's built review, MAJOR 2).
            p, lo, hi, kind = kk[0], kk[2], kk[3], kk[4]
            msg = t1[i][3][:90]
            if p in KLK_CHECK_PASSES and not (p in SH5B_PASSES and p in passes):
                inside = [w for ilo, ihi, w in items if ilo <= lo and hi <= ihi]
                step = inside[0] if inside else passes.get(p)
                if step is not None:
                    # (Each excuse is listed: SH5a0's fix check, F3.)
                    c[f'diag pending (in a pending item: {step})' if inside else f'diag pending (pass {p} pends: {step})'] += 1
                    res['front'].append((r['id'], f'{p} {lo} {hi} {kind}', step))
                elif kind == 'error':
                    res['unsound'].append(f'{where}: klc error {p} {lo} {hi} {msg!r}: klk neither reports nor pends it')
                    c['diag UNSOUND'] += 1
                else:
                    res['fail'].append(f'klc warning {p} {lo} {hi} {msg!r} missing in klk')
                    c['diag missing-warning'] += 1
                continue
            g = PASSES.get(p, p)
            if g == 'site':
                site = t1[i][5]
                g = table.get(site_key(fmap, site, t1[i][3]), 'no-site') if site else 'no-site'
            kp = passes.get(p)
            if kp is None:
                if kind == 'error':
                    res['unsound'].append(f'{where}: klc error {p} {lo} {hi} {msg!r}: klk doesn\'t pend pass {p}')
                    c['diag UNSOUND'] += 1
                else:
                    res['fail'].append(f'klc warning {p} {lo} {hi} {msg!r}: klk doesn\'t pend pass {p}')
            elif kp == 'not-run':
                c[f'diag pending {g} (klk check stops at B)'] += 1
            elif kp[4:] == g or (kp[4:] == 'base' and PASSES.get(p) == 'site'):
                # (A pass whose diagnostics' groups are their sites': klk
                # runs none of the graph's passes until SH5a2, `base`.)
                c[f'diag pending {g}' + ('' if kp[4:] == g else ' (klk: base)')] += 1
                if p in SH5B_PASSES:
                    # (klk's own passes, skipped: listed in the ratchet as
                    # front-end pends are, G1.)
                    res['front'].append((r['id'], f'{p} {lo} {hi} {kind}', kp))
            else:
                res['fail'].append(f'klc {p} {lo} {hi} {msg!r} is {g}\'s, but klk pends pass {p} on {kp[4:]}')
    # klc's list order: the diagnostics both give, in klk's order, are in
    # klc's (the SH5a2 built review, MINOR 3; the own form compares a
    # function's list, this the program's).
    matched.sort()
    for (o1, t1k), (o2, t2k) in zip(matched, matched[1:]):
        if t2k < t1k:
            res['fail'].append(f'klk\'s diagnostics {o1} and {o2} are in the other order than klc\'s ({t1k}, {t2k})')
            c['diag order differs'] += 1
            break
    if rc == 0:
        c['program ' + ('UNSOUND' if klc_refuses else 'equal-accept')] += 1
        if klc_refuses:
            res['unsound'].append(f'{where}: klk accepts, klc refuses')
    elif rc == 1:
        c['program ' + ('refuse (klc refuses)' if klc_refuses else 'over-refuse')] += 1
    else:
        c['program not-judged' + (' (klc refuses)' if klc_refuses else ' (klc accepts)')] += 1
    res['refused'] = rc == 1 and klc_refuses
    return res


class Proxy:
    """`Tally`'s `failed` onto a job's result."""

    def __init__(self, res):
        self.res = res

    def failed(self, msg):
        self.res['fail'].append(msg)


def verdict_form(a):
    t = None
    seen = []
    rat = read_ratchet()
    run = {'refused': set(), 'front': set(), 'ids': set()}
    for t, res in run_form(a, 'verdict', verdict_one):
        run['ids'].add(res['id'])
        if res.get('refused'):
            run['refused'].add(res['id'])
        run['front'].update(res.get('front', []))
        where = f'{res["path"]} {res["opts"]}'
        t.add('programs')
        for f in res['fail']:
            t.failed(f'{where}: {f}')
        t.unsound += res['unsound']
        for k, v in res['c'].items():
            t.add(k, v, ex=where if ('differ' in k or 'over' in k or 'extra' in k or 'pending (' in k) else None)
        seen += res.get('known', [])
    full = a.every == 1 and a.probes == 1 and not os.environ.get('SH5_KEYS')
    check_known(t, seen, full)
    floors(t, a, full)
    ratchet(t, a, full, rat, run)
    return t.report()


RATCHET = os.path.join(REPO, 'klk/tools/sh5-ratchet.txt')


def read_ratchet():
    """klk/tools/sh5-ratchet.txt (SH5a0's fix check, F3 and the short
    checkout): `refused JOB` (a job both refuse), `front JOB PASS LO HI
    KIND STEP` (a klc diagnostic klk's front end leaves pending), `jobs
    GROUP N` (the corpus's jobs by top directory, or `probes`)."""
    rat = {'refused': set(), 'front': set(), 'jobs': {}}
    if not os.path.exists(RATCHET):
        return None
    for ln in open(RATCHET):
        if ln.startswith('#') or not ln.strip():
            continue
        w = ln.rstrip('\n').split('\t')
        if w[0] == 'refused':
            rat['refused'].add(w[1])
        elif w[0] == 'front':
            rat['front'].add((w[1], w[2], w[3]))
        elif w[0] == 'jobs':
            rat['jobs'][w[1]] = int(w[2])
    return rat


def ratchet(t, a, full, rat, run):
    """Every run, samples too: a job both refused must still be refused by
    both (klk keeping klc's error; never a new pend), a job newly refused
    by both must be listed, and each diagnostic klk's front end leaves
    pending must be listed. A full run also fails on a listed entry no
    longer seen (so the list shrinks as klk's pends go)."""
    if a.write_floors:
        if not full:
            sys.exit('--write-floors needs a full run')
        with open(RATCHET, 'w') as f:
            f.write('# SH5\'s ratchet (sh5.py verdict --write-floors on a full run; SH5a0\'s fix check, F3):\n'
                    '# refused JOB: klc and klk refuse it; front JOB PASS-LO-HI-KIND STEP: a klc diagnostic klk\'s\n'
                    '# front end leaves pending; jobs GROUP N: the corpus\'s jobs (a shortfall fails every form).\n')
            for g, n in sorted(t.groups.items()):
                f.write(f'jobs\t{g}\t{n}\n')
            for e in sorted(run['front']):
                f.write('front\t' + '\t'.join(e) + '\n')
            for j in sorted(run['refused']):
                f.write(f'refused\t{j}\n')
        return
    if rat is None:
        t.failed('sh5-ratchet.txt: none (sh5.py verdict --write-floors)')
        return
    for j in sorted((rat['refused'] & run['ids']) - run['refused']):
        t.failed(f'ratchet: {j} was refused by both and no longer is (only klk giving klc\'s error keeps it)')
    for j in sorted(run['refused'] - rat['refused']):
        t.failed(f'ratchet: {j} is now refused by both: list it (sh5.py verdict --write-floors)')
    for e in sorted(run['front'] - rat['front']):
        t.failed(f'ratchet: {e[0]}: klc {e[1]} pending in klk\'s front end ({e[2]}), not in sh5-ratchet.txt')
    t.add('ratchet: refused by both, listed and seen', len(rat['refused'] & run['refused']))
    t.add('ratchet: front-end pending, listed and seen', len(rat['front'] & run['front']))
    if full:
        for e in sorted(rat['front'] - run['front']):
            t.failed(f'ratchet: {e[0]}: front-end pending {e[1]} no longer seen (sh5.py verdict --write-floors)')


FLOORS = os.path.join(REPO, 'klk/tools/sh5-floors.txt')
# R3's floors (SH5a0's built review, MAJOR 2): over the whole corpus, the
# programs both refuse and those both accept may not fall, and the klc
# diagnostics klk's front end leaves pending (inside a pending item, or in
# a pass that skips one) may not rise.
FLOOR_KEYS = {'program refuse (klc refuses)': 'min', 'program equal-accept': 'min', 'diag pending (front end)': 'max'}


def floors(t, a, full):
    # (The front end's: SH5a2's own pends, a `sh5-` item or a pass of
    # SH5A2_PASSES, are their groups', not the front end's.)
    front = sum(v for k, v in t.c.items() if (k.startswith('diag pending (in a pending item') and ': sh5-' not in k)
                or (k.startswith('diag pending (pass ') and k.split(' ')[3] not in SH5A2_PASSES))
    t.c['diag pending (front end)'] = front
    if not full:
        return
    got = {k: t.c.get(k, 0) for k in FLOOR_KEYS}
    if a.write_floors:
        with open(FLOORS, 'w') as f:
            f.write('# SH5\'s floors (R3; sh5.py verdict --write-floors on a full run): COUNT<TAB>min|max<TAB>N\n')
            for k, how in FLOOR_KEYS.items():
                f.write(f'{k}\t{how}\t{got[k]}\n')
        return
    if not os.path.exists(FLOORS):
        t.failed('sh5-floors.txt: none (sh5.py verdict --write-floors)')
        return
    for ln in open(FLOORS):
        if ln.startswith('#') or not ln.strip():
            continue
        k, how, n = ln.rstrip('\n').split('\t')
        n = int(n)
        if how == 'min' and got.get(k, 0) < n:
            t.failed(f'floor: {k} {got.get(k, 0)}, below {n} (sh5-floors.txt)')
        if how == 'max' and got.get(k, 0) > n:
            t.failed(f'floor: {k} {got.get(k, 0)}, above {n} (sh5-floors.txt)')


KNOWN = os.path.join(REPO, 'klk/tools/sh5-known.txt')


def check_known(t, seen, full):
    """R1: each text-differ and extra must be listed in KNOWN
    (klk/tools/sh5-known.txt: JOB-KEY, CLASS, PASS LO HI KIND, the digest
    of klk's text (`ktext`, so a listed difference excuses only that text:
    SH5a0's built review, MINOR 4), why), and KNOWN may hold only those
    two classes; an entry not seen fails a full run."""
    known = set()
    if os.path.exists(KNOWN):
        for ln in open(KNOWN):
            if ln.startswith('#') or not ln.strip():
                continue
            v = ln.rstrip('\n').split('\t')
            if len(v) < 5 or v[1] not in ('text-differ', 'extra'):
                t.failed(f'sh5-known.txt: an entry of class {v[1] if len(v) > 1 else "?"!r} (five columns; only text-differ and extra may be listed): {ln.strip()}')
                continue
            known.add(tuple(v[:4]))
    got = set()
    for key, cls, dk, kt, where in seen:
        got.add((key, cls, dk, kt))
        if (key, cls, dk, kt) not in known:
            t.failed(f'{where}: {cls} {dk} (klk text {kt}) not in sh5-known.txt')
    if full:
        for k in sorted(known - got):
            t.failed(f'sh5-known.txt: {k} no longer seen (remove it)')


# ---- the raw dumps unchanged ----------------------------------------------------------

def strip_sh5(b):
    i = b.find(b'\nsh5\n')
    if i < 0:
        return b
    j = b.find(b'\nend-sh5\n', i)
    return b[:i + 1] + b[j + 9:]


def nosh5_one(a, job):
    key, path, opts = job
    out = []
    for at in 'BCD':
        r1 = run_dump(a.old, path, opts, at, sh5=False)
        r2 = run_dump(a.new, path, opts, at, sh5=False)
        if r1[0] != r2[0] or r1[1] != r2[1] or r1[2] != r2[2]:
            out.append(f'{at}: differs without --sh5')
        r3 = run_dump(a.new, path, opts, at, sh5=True)
        if r3[0] != r2[0] or strip_sh5(r3[1]) != r2[1]:
            out.append(f'{at}: --sh5 minus its section differs')
    return path, ' '.join(opts), out


def nosh5(a):
    jobs = repo_jobs(a.every)
    if a.probes:
        jobs += probe_jobs(a.probes)
    bad = 0
    t0 = time.time()
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for path, opts, out in ex.map(lambda j: nosh5_one(a, j), jobs):
            if out:
                bad += 1
                print('DIFF', path, opts, out, flush=True)
    print(f'nosh5: {len(jobs)} jobs x B, C, D, {bad} differ, {time.time() - t0:.0f} s')
    return 1 if bad else 0


def selftest():
    """`Sh5.pass_of` on nested, empty and open ranges, `item_ok` on spans
    (SH5a0's built review, NIT 4)."""
    sec = Sh5('sh5\nsh5-a diagnostics 2\npass outer 2 6\npass empty 3 3\npass inner 3 5\npass late 5 -\nend-sh5\n')
    got = [sec.pass_of(k) for k in range(8)]
    want = ['check', 'check', 'outer', 'inner', 'inner', 'late', 'late', 'late']
    t = 'var G: i64 = 0;\nfn f() {\n    let x = 1;\n    g();\n}\nevery 1 ms {\n    G = "}{";\n}\nfn a() { 1 } fn b() { 2 }\nvar H: i64 = 0;\ntest fn t1() {}\nlet K: fn() = || { f(); };\n'
    srcs = [(0, len(t), t)]
    x = t.index('x =')
    cases = [
        ((4, 14, 'd'), True),                                       # a var to its value's end
        ((t.index('f()'), t.index('}\nevery') + 1, 'd'), True),     # a fn to its body's end
        ((t.index('every'), t.index('}\nfn a') + 1, 'd'), True),    # a handler (a string with braces)
        ((t.index('K:'), t.index('; };') + 3, 'b2'), True),         # a let whose value has braces
        ((4, 14, 'zz'), False),                                     # not a klk step
        ((0, len(t), 'd'), False),
        ((4, t.index('every') + 3, 'd'), False),
        ((x, x + 5, 'd'), False),                                   # a statement-level let
        ((x, t.index('}\nevery') + 1, 'd'), False),                 # ... to its function's end (F1)
        ((t.index('a()'), t.index('2 }') + 3, 'd'), False),         # two fns on one line (F1)
        ((t.index('H:'), t.index('t1() {}') + 7, 'd'), False),      # a var over a test fn (F1)
        ((t.index('f()'), t.index('}\nevery'), 'd'), False),        # a fn short of its end
    ]
    items = [item_ok(srcs, *c) for c, _ in cases]
    ok = got == want and items == [w for _, w in cases]
    print('selftest', 'ok' if ok else f'FAILED: pass_of {got}, item_ok {items}, want {[w for _, w in cases]}')
    return 0 if ok else 1


# ---- the command ----------------------------------------------------------------------

def form_args(s):
    s.add_argument('--klk', required=True, help='the klk binary judged')
    s.add_argument('--cache', help='a complete cache (default: the newest complete one)')
    s.add_argument('--klc', help='the checkout\'s klc (with --sh5), where it differs from the cache\'s: the jobs the cache\'s klc failed on, and the jobs not in the cache (new or changed), are dumped with it')
    s.add_argument('--klc-src', help='the klc source tree whose lines the cache\'s sites are (default: this repo)')
    s.add_argument('--every', type=int, default=1, help='1 job in N (a sample; the exemptions\' and KNOWN\'s "no longer seen" and the floors need 1)')
    s.add_argument('--probes', type=int, default=1, help='1 probe in N more')
    s.add_argument('--jobs', type=int, default=8)


def add_parsers(sub):
    s = sub.add_parser('own', help='klk stage own on klc\'s B dumps: each function pending on a group among its tags (R2), not built (the ratchet)')
    form_args(s)
    s.add_argument('--only', choices=['cfg'], help='cfg: every graph klc built between B and C against klk\'s, given klc\'s classes and runs (SH5a1)')
    s = sub.add_parser('views', help='klk build --dump-at B --sh5 against klc\'s section: the count at A, the A-B passes, the records')
    form_args(s)
    s = sub.add_parser('verdict', help='klk check --diag-keys against klc\'s diagnostics (R1), skip tests (R3), the floors')
    form_args(s)
    s.add_argument('--write-floors', action='store_true', help='write klk/tools/sh5-floors.txt from this full run')


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    sub.add_parser('snapshot')
    s = sub.add_parser('cache')
    s.add_argument('--klc', required=True)
    s.add_argument('--commit')
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--only', choices=['repo', 'probes'])
    s.add_argument('--guide')
    s.add_argument('--twice', action='store_true')
    s = sub.add_parser('summary')
    s.add_argument('--cache')
    s = sub.add_parser('reindex', help='a cache made before the identities: its index rewritten, the guide\'s jobs rekeyed, `complete` checked')
    s.add_argument('--cache', required=True)
    s.add_argument('--old-repo', required=True, help='the checkout the cache was made from')
    sub.add_parser('selftest', help='pass_of and item_ok on made-up cases (NIT 4)')
    s = sub.add_parser('nosh5')
    s.add_argument('--old', required=True)
    s.add_argument('--new', required=True)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--probes', type=int, default=0, help='also 1 probe in N')
    s.add_argument('--jobs', type=int, default=8)
    s = sub.add_parser('sites')
    s.add_argument('--cache')
    s.add_argument('--klc-src')
    s.add_argument('--jobs', type=int, default=8)
    add_parsers(sub)
    a = ap.parse_args()
    if a.cmd == 'snapshot':
        return snapshot(a)
    if a.cmd == 'summary':
        return summary(cache_dir(a))
    if a.cmd == 'reindex':
        return reindex(a)
    if a.cmd == 'selftest':
        return selftest()
    return {'cache': cache, 'nosh5': nosh5, 'sites': sites, 'own': own_form, 'views': views_form, 'verdict': verdict_form}[a.cmd](a)


if __name__ == '__main__':
    sys.exit(main() or 0)
