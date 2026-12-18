#!/usr/bin/env python3
"""The language server's stored answers (SELF_HOSTING_PLAN §81, h2's preparation): what a Kl
compiler's `klc lsp` answers to a fixed, deterministic set of sessions, recorded once (with the
Rust klc, while it is the reference) and checked against any compiler, so that after h2 the
server is judged without klc. In tests/expect/lsp-*.txt, expect.py's form (`== KEY`, then field
lines; records sorted by key).

  klk/tools/lspgold.py [--compiler K] [--kind auto|klc|klk] [--only F,...] [--match TEXT]...
                       [--every N] [--update] [--twice] [--jobs N] [--list] [--tmp DIR]

The families (each its shard, tests/expect/lsp-FAMILY.txt):

  sessions  tests/lsp/sessions/*.log through `lsp --replay` (sh6.py lsp's replay): every
            message the server sends, whole (`<| ` lines), stderr, the library copies' tree
  gen       the generated session of every corpus program (sh6.py's generator `gen_program`,
            seeded by the program's path, not its index: a new file adds one record and moves no
            other), through `--replay`: digests
  compl     sh6_compl.py's sets (targeted, unicode, big, split, odd names) in its stable mode
            (programs and seeds by path), through `--replay`: digests
  columns   sh6.py columns' sessions (every column of a fixed sample, and the scenarios), through
            `--replay`: digests
  live      every tenth generated session (by path) and every committed one through a live
            `klc lsp` in lockstep (sh6.py lsp-live's driver: each message, then sync requests):
            digests
  fault     sh6.py fault's sessions (twelve generated sessions, by path, and the supervisor's
            fixtures) live in lockstep, with no fault (`| base`) and under each fault spec
            (`| SPEC`; KLC_LSP_FAULT for klc, KLK_LSP_FAULT for klk): digests. A spec of klk's
            own (`answered:`, `published:`, `restore:`) is `same-as base`: klk's transcript with
            its fault, its panic report taken out, must be the base's (klc ignores it: skipped)
  batch     sh6.py batch's sessions (eight generated sessions, by path, and the fixtures) in
            multi-message groups (sh6.py `regroup`), with no fault (`| base`) and under each of
            the session's specs: klc's `--replay` of the groups (the reference: klc's live
            batching is its reader thread's race), klk's live server given each group at once.
            A spec of klk's own is `same-as base`; a klc fault with klk-only parts stores klc's
            panic count, and klk must report one more for each klk-only part that fires
  stress    sh6.py stress: a 5 MB didOpen during a large publish, the client closing after 100,
            300,000 and all bytes: the status and the bytes read

A digest record holds `status S`, `msgs N SHA` (the messages and the digest of all), `blk I H H
...` (16 messages per digest, 8 digests a line: a difference shows which block), `err| ...`
(stderr, panics as `<panic>`, when short; else `err N SHA`), `tree N SHA` (the library copies
in the server's XDG_CACHE_HOME: path, mode, digest), and `rest`/`odd` when there are bytes after
the last message or headers that aren't `Content-Length: N`. Paths are masked: this checkout
`$REPO` (tests/lsp/sessions `$SESSIONS`), the server's cache `$XDG`, the job's directory
`$JOB`, the run's `$TMP`. `serverInfo.version` is `V` (sh6.py's norm_version).

A difference prints the stored and the new record (a unified diff); for a digest record, also
the new messages of the first block that differs (each cut at 400 characters), which is what a
reviewer judges. `NEW`: no record stored; `STALE` (a whole run): a record no job makes. Exit 0
when everything matches, 1 on a difference, 2 when the harness fails. `--update` stores what
the compiler gives (a fault session's spec list is kept from its stored records; a new
session's is computed with the compiler, as sh6.py fault does). `--twice`: every job twice,
reporting the records that differ between the runs.

K is the compiler judged (default $KLC, else target/release/klc, else build/klc). `--kind klk` (found by
itself from `klc-tools` beside K) sets KLK_LIB to this tree's lib/ and uses KLK_LSP_FAULT.
Imports sh6.py and sh6_compl.py (the generators and the drivers), which stay after h2 for the
props gate.
"""
import argparse
import concurrent.futures as cf
import difflib
import hashlib
import json
import os
import re
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import sh6  # noqa: E402
import sh6_compl  # noqa: E402
import stages  # noqa: E402

REPO = sh6.REPO


def default_klc():
    """The compiler by default: the Rust klc while there is one, else bootstrap/build.sh's
    build/klc (after h2, SELF_HOSTING_PLAN §81)."""
    k = os.path.join(REPO, 'target/release/klc')
    return k if os.path.exists(k) else os.path.join(REPO, 'build/klc')
EXPECT = os.path.join(REPO, 'tests/expect')
FAMILIES = ['sessions', 'gen', 'compl', 'columns', 'live', 'fault', 'batch', 'stress']
BLOCK = 16
PER_LINE = 8
# The fault form's generated sessions: one in FAULT_EVERY by path digest (about ten; a threshold, not
# the first N, so that a new test file doesn't move the others; SELF_HOSTING_PLAN §81).
FAULT_EVERY = 300
# The batch form's generated sessions: one in BATCH_EVERY, the same way (about eleven).
BATCH_EVERY = 300
# The live family: one generated session in LIVE_EVERY (by path digest).
LIVE_EVERY = 10
ERR_INLINE = (12, 2048)


def h(b, n=16):
    return hashlib.sha256(b).hexdigest()[:n]


def stable(rel, salt=''):
    return int(hashlib.sha256((rel + salt).encode()).hexdigest()[:8], 16)


class Result:
    def __init__(self, lines, msgs=None, skip=None):
        self.lines = lines
        self.msgs = msgs or []
        self.skip = skip


class Ctx:
    def __init__(self, a):
        self.a = a
        self.k = a.compiler
        self.kind = a.kind
        self.tmp = a.tmp
        self.var = 'KLK_LSP_FAULT' if a.kind == 'klk' else 'KLC_LSP_FAULT'
        self.lock = threading.Lock()
        self._fx = None

    def mask(self, b, jd, xdg=None):
        if xdg:
            b = b.replace(xdg.encode(), b'$XDG')
        b = b.replace(sh6.SESSIONS_DIR.encode(), b'$SESSIONS')
        b = b.replace(jd.encode(), b'$JOB').replace(self.tmp.encode(), b'$TMP')
        return b.replace(REPO.encode(), b'$REPO')

    def fixtures(self):
        """sh6.py's supervisor fixtures, written once into TMP/fx (their URIs, `$TMP`)."""
        with self.lock:
            if self._fx is None:
                self._fx = sh6.lsp_fixtures(self.tmp)
            return self._fx


def text_lines(tag, b):
    s = b.decode('utf-8', 'replace')
    ls = s.split('\n')
    if ls and ls[-1] == '':
        ls.pop()
    return [tag + ln for ln in ls]


def err_lines(err):
    ls = text_lines('err| ', err)
    if len(ls) <= ERR_INLINE[0] and len(err) <= ERR_INLINE[1]:
        return ls
    return [f'err {len(ls)} {h(err)}']


def no_modules(m):
    """A completion reply without its module items (`kind` 9, `module (F.kl)`): they list the
    program's directory, so every file added to tests/run or tests/fail would change the record of
    each generated session there that completes at an import (the merge of 238e108 changed 2,600).
    The committed sessions keep them (lsp-sessions, whole)."""
    if b'"kind":9' not in m or b'module (' not in m:
        return m
    try:
        o = json.loads(m)
    except ValueError:
        return m
    r = o.get('result') if isinstance(o, dict) else None
    items = r.get('items') if isinstance(r, dict) else r
    if not isinstance(items, list):
        return m
    keep = [x for x in items if not (isinstance(x, dict) and x.get('kind') == 9 and str(x.get('detail', '')).startswith('module ('))]
    if len(keep) == len(items):
        return m
    if isinstance(r, dict):
        r['items'] = keep
    else:
        o['result'] = keep
    return json.dumps(o, ensure_ascii=False, separators=(',', ':')).encode()


def digest_record(status, msgs, err, tree, rest=b'', odd=()):
    msgs = [no_modules(m) for m in msgs]
    allm = b'\n'.join(msgs)
    out = [f'status {status}', f'msgs {len(msgs)} {h(allm)}']
    blocks = [h(b'\n'.join(msgs[i:i + BLOCK]), 12) for i in range(0, len(msgs), BLOCK)]
    for i in range(0, len(blocks), PER_LINE):
        out.append(f'blk {i} ' + ' '.join(blocks[i:i + PER_LINE]))
    if rest:
        out.append(f'rest {len(rest)} {h(rest)}')
    if odd:
        out.append(f'odd {len(odd)} {h(repr(odd).encode())}')
    out += err_lines(err)
    tl = tree.split('\n') if tree else []
    out.append(f'tree {len(tl)} {h(tree.encode())}')
    return out


def replay_job(ctx, jd, logf, full=False):
    """A session log (with `$` placeholders or this checkout's paths) through `lsp --replay`."""
    xdg = os.path.join(jd, 'xdg')
    sh6.fresh(xdg)
    lf = sh6.instantiate(logf, jd, xdg)
    st, out, err = sh6.run([ctx.k, 'lsp', '--replay', lf], jd, env=sh6.env_of({'XDG_CACHE_HOME': xdg}), timeout=1800, read=sh6.OUT_MAX)
    odd = []
    msgs, rest = sh6.split_frames(out, odd)
    msgs = [ctx.mask(sh6.norm_version(m), jd, xdg) for m in msgs]
    err = ctx.mask(sh6.norm_stderr(err), jd, xdg)
    tree = sh6.tree(xdg)
    rest = ctx.mask(rest, jd, xdg)
    if full:
        lines = [f'status {st}'] + ['<| ' + m.decode('utf-8', 'replace') for m in msgs]
        lines += text_lines('rest| ', rest) if rest else []
        lines += [f'odd| {i} {hd!r}' for i, hd in odd]
        lines += text_lines('err| ', err)
        lines += ['tree| ' + t for t in tree.split('\n') if t]
        return Result(lines, msgs)
    return Result(digest_record(st, msgs, err, tree, rest, odd), msgs)


def write_log(jd, name, data):
    f = os.path.join(jd, 'session-' + h(name.encode()) + '.log')
    open(f, 'wb').write(data)
    return f


# ---- the session sets -----------------------------------------------------------------------

# The whole compiler's programs: their sessions analyse all of klk, and klc's replay of the
# generated klk/main.kl session sits at the harness's 4 GiB address-space cap (SH6s-3 found it
# over the cap once edits moved its probe positions, klc 3.75 GB, klk 3.5 GB): a stored answer
# must not depend on a session at the memory cliff, so these are left out (SELF_HOSTING_PLAN §81).
WHOLE_COMPILER = ('klk/main.kl', 'klk/tools.kl')


def gen_programs():
    """sh6.py sessions' programs (the corpus and tests/lsp/sites, under SESSION_MAX; not the
    probes, which are outside the repository, nor WHOLE_COMPILER): (relative path, path)."""
    progs = sorted({p for p, _ in stages.corpus(REPO) + sh6.sh6_programs() if os.path.getsize(p) < sh6.SESSION_MAX})
    return [(os.path.relpath(p, REPO), p) for p in progs if os.path.relpath(p, REPO) not in WHOLE_COMPILER]


def gen_session(p, rel):
    return sh6.gen_program(p, stable(rel))


def compl_sessions(tmp):
    """sh6_compl.py's sets in its stable mode: [(name, log bytes)], written under TMP/compl."""
    out = os.path.join(tmp, 'compl', 'gen')
    os.makedirs(out, exist_ok=True)
    every, seed = 10, 5
    n = sh6_compl.targeted(out, seed)
    n = sh6_compl.unicode_corpus(out, n, every, seed, stable_mode=True)
    n = sh6_compl.unicode_corpus(out, n, every * 4, seed, big=True, stable_mode=True)
    n = sh6_compl.split_sessions(out, n, every // 2, seed, stable_mode=True)
    sh6_compl.odd_sessions(out, n, os.path.join(tmp, 'compl', 'files'))
    res = []
    for f in sorted(os.listdir(out)):
        # (The file's number is its place in the run: the name without it is the key.)
        res.append((f[6:-4], open(os.path.join(out, f), 'rb').read()))
    return res


def fault_gen(progs):
    return [x for x in progs if stable(x[0], ' fault') % FAULT_EVERY == 0]


def live_gen(progs):
    return [x for x in progs if stable(x[0], ' live') % LIVE_EVERY == 0]


# ---- the families' jobs ---------------------------------------------------------------------

class Job:
    def __init__(self, family, key, fn, slow=0):
        self.family, self.key, self.fn, self.slow = family, key, fn, slow
        self.shard = 'lsp-' + family


def jobs_sessions(ctx):
    out = []
    for f in sorted(x for x in os.listdir(sh6.SESSIONS_DIR) if x.endswith('.log')):
        p = os.path.join(sh6.SESSIONS_DIR, f)
        out.append(Job('sessions', 'sessions ' + f, lambda c, jd, p=p: replay_job(c, jd, p, full=True)))
    return out


def jobs_gen(ctx):
    return [Job('gen', 'gen ' + rel, lambda c, jd, p=p, rel=rel: replay_job(c, jd, write_log(jd, rel, gen_session(p, rel)))) for rel, p in gen_programs()]


def jobs_compl(ctx):
    return [Job('compl', 'compl ' + name, lambda c, jd, data=data, name=name: replay_job(c, jd, write_log(jd, name, data)), 1)
            for name, data in compl_sessions(ctx.tmp)]


def jobs_columns(ctx):
    return [Job('columns', 'columns ' + name, lambda c, jd, data=data, name=name: replay_job(c, jd, write_log(jd, name, data)), 2)
            for name, data in sh6.columns_sessions(stable_every={'fail': 196, 'run': 42})]


def live_result(ctx, jd, r):
    """sh6.live_one's result as a digest record: the transcript's lines (`== METHOD` before
    each message sent, then what the server sent up to the syncs' answers)."""
    st, tr, ok, err, odd, tree = r
    lines = [ctx.mask(x, jd) for x in tr.split(b'\n')] if tr else []
    rec = digest_record(st, lines, ctx.mask(err, jd), tree, b'', odd)
    rec.insert(1, f'ran-to-end {int(bool(ok))}')
    return Result(rec, lines)


def live_job(ctx, jd, logf, extra):
    return live_result(ctx, jd, sh6.live_one(ctx.k, logf, jd, extra, 'live'))


def jobs_live(ctx):
    out = []
    for rel, p in live_gen(gen_programs()):
        out.append(Job('live', 'live gen ' + rel, lambda c, jd, p=p, rel=rel: live_job(c, jd, write_log(jd, rel, gen_session(p, rel)), {}), 1))
    for f in sorted(x for x in os.listdir(sh6.SESSIONS_DIR) if x.endswith('.log')):
        p = os.path.join(sh6.SESSIONS_DIR, f)
        out.append(Job('live', 'live sessions ' + f, lambda c, jd, p=p: live_job(c, jd, p, {})))
    return out


# -- fault --

def fault_sessions(ctx):
    """[(name, groups, fixture spec list or None)]: the generated sessions (lockstep groups of
    one message each) and the fixtures."""
    out = []
    for rel, p in fault_gen(gen_programs()):
        groups = [[json.loads(b)] for t, b in sh6.read_log(gen_session(p, rel)) if t == '>']
        out.append(('gen ' + rel, groups, None))
    for name, groups in sorted(ctx.fixtures().items()):
        out.append(('fixture ' + name, groups, sh6.FIXTURE_FAULTS.get(name, [])))
    return out


def fires(ctx, logf, tmp, spec):
    st, _, err = sh6.run([ctx.k, 'lsp', '--replay', logf], tmp, env=sh6.env_of({ctx.var: spec}, tmp), timeout=600)
    return ctx.var.encode() in err


def count_of(ctx, logf, tmp, what):
    hi = 1
    while hi <= 4096 and fires(ctx, logf, tmp, f'{what}:{hi}'):
        hi *= 2
    lo = hi // 2
    while hi - lo > 1:
        mid = (lo + hi) // 2
        if fires(ctx, logf, tmp, f'{what}:{mid}'):
            lo = mid
        else:
            hi = mid
    return lo


def specs_of(ctx, name, groups, extra):
    """sh6.py fault's specs for a session (its `fault_sessions` with lockstep): the fixed
    FAULTS for a generated one, the late, probe and klk specs from the compiler's replay."""
    d = tempfile.mkdtemp(prefix='spec-', dir=ctx.tmp)
    try:
        lf = os.path.join(d, 'groups.log')
        open(lf, 'wb').write(sh6.groups_log(groups, True))
        count = count_of(ctx, lf, d, 'analysis')
        probes = count_of(ctx, lf, d, 'probe')
        extra = [x for x in (extra or []) if all(int(n) <= count for n in re.findall(r'analysis:(\d+)', x))]
        reqs = sh6.req_counts(groups)
        specs = (sh6.FAULTS if name.startswith('gen ') else []) + sh6.late_specs(count, reqs) + sh6.probe_specs(count, probes) + extra + sh6.klk_specs(reqs)
        return list(dict.fromkeys(specs))
    finally:
        shutil.rmtree(d, ignore_errors=True)


def fault_run(ctx, jd, name, groups, spec):
    """A fault session live in lockstep (sh6.live_one), with `spec` under the compiler's
    variable ('' none)."""
    lf = os.path.join(jd, 'groups.log')
    open(lf, 'wb').write(sh6.groups_log(groups, True))
    extra = {ctx.var: spec} if spec else {}
    return sh6.live_one(ctx.k, lf, jd, extra, 'fault')


def fault_job(ctx, jd, name, groups, spec):
    if not spec:
        return live_result(ctx, jd, fault_run(ctx, jd, name, groups, ''))
    if sh6.klk_only(spec):
        if ctx.kind != 'klk':
            return Result(['same-as base'], skip="a klk-only fault (klc ignores it)")
        r = fault_run(ctx, jd, name, groups, spec)
        fired = b'<panic>' in r[3]
        r = r[:3] + (r[3].replace(b'<panic>\n', b''),) + r[4:]
        res = live_result(ctx, jd, r)
        res.same_as_base = res.lines
        res.lines = ['same-as base'] + ([] if fired else ['not fired'])
        return res
    r = fault_run(ctx, jd, name, groups, spec)
    res = live_result(ctx, jd, r)
    if b'<panic>' not in r[3]:
        res.lines.append('not fired')
    return res


def jobs_fault(ctx):
    stored = read_shard('lsp-fault')
    out = []
    for name, groups, extra in fault_sessions(ctx):
        have = [k.split(' | ', 1)[1] for k in stored if k.startswith(f'fault {name} | ') and not k.endswith(' | base')]
        if not have and ctx.a.update and (not ctx.a.match or any(m in f'fault {name} |' for m in ctx.a.match)):
            have = specs_of(ctx, name, groups, extra)
        out.append(Job('fault', f'fault {name} | base', lambda c, jd, name=name, groups=groups: fault_job(c, jd, name, groups, ''), 1))
        for spec in have:
            out.append(Job('fault', f'fault {name} | {spec}', lambda c, jd, name=name, groups=groups, spec=spec: fault_job(c, jd, name, groups, spec), 1))
    return out


# -- batch --

def batch_sessions(ctx):
    """[(name, groups, fixture specs or None)]: sh6.py batch's sessions, regrouped (the
    fixture `batch` as it is)."""
    out = []
    progs = [x for x in gen_programs() if stable(x[0], ' batch') % BATCH_EVERY == 0]
    for rel, p in progs:
        groups = [[json.loads(b)] for t, b in sh6.read_log(gen_session(p, rel)) if t == '>']
        out.append(('gen ' + rel, sh6.regroup(groups), None))
    for name, groups in sorted(ctx.fixtures().items()):
        out.append(('fixture ' + name, groups if name == 'batch' else sh6.regroup(groups), sh6.FIXTURE_FAULTS.get(name, [])))
    return out


def batch_specs(ctx, name, groups, extra):
    """sh6.py batch's specs (`fault_sessions` without lockstep): late, probe (with the probes'
    owners, klc's KLC_LSP_LOG: computed with klc only) and klk specs."""
    d = tempfile.mkdtemp(prefix='bspec-', dir=ctx.tmp)
    try:
        lf = os.path.join(d, 'groups.log')
        open(lf, 'wb').write(sh6.groups_log(groups, False))
        count = count_of(ctx, lf, d, 'analysis')
        probes = count_of(ctx, lf, d, 'probe')
        extra = [x for x in (extra or []) if all(int(n) <= count for n in re.findall(r'analysis:(\d+)', x))]
        owner = (lambda n: sh6.probe_owner(ctx.k, lf, d, n)) if ctx.kind == 'klc' else None
        reqs = sh6.req_counts(groups)
        return list(dict.fromkeys(sh6.late_specs(count, reqs) + sh6.probe_specs(count, probes, owner) + extra + sh6.klk_specs(reqs)))
    finally:
        shutil.rmtree(d, ignore_errors=True)


def batch_job(ctx, jd, groups, spec):
    """klc: its replay of the groups (a publish after each); klk: its live server, each group
    written at once (sh6.py `live_groups`)."""
    xdg = os.path.join(jd, 'xdg')
    sh6.fresh(xdg)
    e = {'XDG_CACHE_HOME': xdg}
    if spec:
        e[ctx.var] = spec
    own = bool(spec) and sh6.klk_only(spec)
    if own and ctx.kind != 'klk':
        return Result(['same-as base'], skip="a klk-only fault (klc ignores it)")
    if ctx.kind == 'klk':
        st, tr, err = sh6.live_groups(ctx.k, groups, jd, sh6.env_of(e))
    else:
        lf = os.path.join(jd, 'groups.log')
        open(lf, 'wb').write(sh6.groups_log(groups, False))
        st, tr, err = sh6.replay_groups(ctx.k, lf, groups, jd, sh6.env_of(e))
    panics = err.count(b'<panic>')
    fired = panics > 0
    mixed = bool(spec) and not own and any(sh6.KLK_ONLY.match(x) for x in spec.split(','))
    if own or mixed:
        err = err.replace(b'<panic>\n', b'')
    if mixed and ctx.kind == 'klk':
        # (klc ignores the klk-only part: klk reports one more panic for each that fires.)
        panics -= sum(1 for x in spec.split(',') if sh6.KLK_ONLY.match(x))
    msgs = [ctx.mask(x, jd, xdg) for x in tr.split(b'\n')] if tr else []
    rec = digest_record(st, msgs, ctx.mask(err, jd, xdg), '')[:-1]
    if mixed:
        rec.append(f'panics {panics}')
    res = Result(rec, msgs)
    if own:
        res.same_as_base = rec
        res.lines = ['same-as base'] + ([] if fired else ['not fired'])
    elif spec and not fired:
        res.lines.append('not fired')
    return res


def jobs_batch(ctx):
    stored = read_shard('lsp-batch')
    out = []
    for name, groups, extra in batch_sessions(ctx):
        have = [k.split(' | ', 1)[1] for k in stored if k.startswith(f'batch {name} | ') and not k.endswith(' | base')]
        if not have and ctx.a.update and (not ctx.a.match or any(m in f'batch {name} |' for m in ctx.a.match)):
            have = batch_specs(ctx, name, groups, extra)
        for spec in [''] + have:
            out.append(Job('batch', f'batch {name} | {spec or "base"}', lambda c, jd, groups=groups, spec=spec: batch_job(c, jd, groups, spec), 1))
    return out


# -- stress --

def stress(k, tmp, close_after):
    """sh6.py's stress with a fixed document URI (the bytes read don't depend on the run's
    directory): the status and the bytes read."""
    env = sh6.env_of(None, tmp)
    close_after = min(close_after, sh6.LIVE_MAX)
    deadline = time.time() + sh6.LIVE_DEADLINE
    p = subprocess.Popen([k, 'lsp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=tmp, env=env,
                         preexec_fn=sh6.limit_out, start_new_session=True)
    big = sh6.big_program(30000, 1)
    uri = 'file:///kl-nowhere/big.kl'
    msgs = [{'jsonrpc': '2.0', 'id': 1, 'method': 'initialize', 'params': {'capabilities': {}}},
            {'jsonrpc': '2.0', 'method': 'initialized', 'params': {}},
            {'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': uri, 'languageId': 'kl', 'version': 1, 'text': big[:len(big) // 2]}}},
            {'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': uri + '2', 'languageId': 'kl', 'version': 1, 'text': big}}},
            {'jsonrpc': '2.0', 'id': 2, 'method': 'textDocument/documentSymbol', 'params': {'textDocument': {'uri': uri}}}]
    got = bytearray()

    def reader():
        fd = p.stdout.fileno()
        while len(got) < close_after:
            r, _, _ = select.select([fd], [], [], max(0, min(600, deadline - time.time())))
            if not r:
                break
            c = os.read(fd, min(1 << 16, close_after - len(got)))
            if not c:
                break
            got.extend(c)
        p.stdout.close()
    t = threading.Thread(target=reader, daemon=True)
    t.start()
    os.set_blocking(p.stdin.fileno(), False)
    sh6.write_all(p.stdin.fileno(), b''.join(sh6.frame(json.dumps(m).encode()) for m in msgs), deadline)
    try:
        p.stdin.close()
    except OSError:
        pass
    t.join(max(1, deadline - time.time()))
    try:
        st = p.wait(max(1, deadline - time.time()))
    except subprocess.TimeoutExpired:
        st = 'timeout'
    try:
        os.killpg(p.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass
    if st == 'timeout':
        p.wait()
    return st, sh6.norm_version(bytes(got))


def jobs_stress(ctx):
    def one(c, jd, n):
        st, got = stress(c.k, jd, n)
        return Result([f'status {st}', f'read {len(got)} {h(got)}'])
    return [Job('stress', f'stress close after {n} bytes', lambda c, jd, n=n: one(c, jd, n), 3) for n in (100, 300000, sh6.LIVE_MAX)]


JOBS = {'sessions': jobs_sessions, 'gen': jobs_gen, 'compl': jobs_compl, 'columns': jobs_columns, 'live': jobs_live, 'fault': jobs_fault, 'batch': jobs_batch, 'stress': jobs_stress}


# ---- the stored records (expect.py's form) ----------------------------------------------------

def shard_path(shard):
    return os.path.join(EXPECT, shard + '.txt')


def read_shard(shard):
    out, cur = {}, None
    p = shard_path(shard)
    if not os.path.exists(p):
        return out
    for ln in open(p, encoding='utf-8').read().split('\n'):
        if ln.startswith('== '):
            cur = ln[3:]
            if cur in out:
                raise SystemExit(f'lspgold.py: {p}: the key `{cur}` twice')
            out[cur] = []
        elif ln and cur is not None and not ln.startswith('#'):
            out[cur].append(ln)
    return out


HEAD = '''# Expected results ({shard}): klk/tools/lspgold.py writes this file (--update) and checks it;
# its docstring and SELF_HOSTING_PLAN.md §81 say what each record holds.
'''


def write_shard(shard, recs):
    os.makedirs(EXPECT, exist_ok=True)
    with open(shard_path(shard), 'w', encoding='utf-8') as f:
        f.write(HEAD.format(shard=shard))
        for k in sorted(recs):
            f.write(f'\n== {k}\n')
            for ln in recs[k]:
                f.write(ln + '\n')


def udiff(a, b, n):
    d = list(difflib.unified_diff(a, b, 'stored', 'now', lineterm='', n=1))
    return '\n'.join('  ' + x for x in d[:n])


def first_block(old, new_lines, msgs):
    """The new messages of the first digest block that differs (old and new records' blk lines)."""
    ob = [x for ln in old if ln.startswith('blk ') for x in ln.split()[2:]]
    nb = [x for ln in new_lines if ln.startswith('blk ') for x in ln.split()[2:]]
    for i in range(max(len(ob), len(nb))):
        if i >= len(ob) or i >= len(nb) or ob[i] != nb[i]:
            ms = msgs[i * BLOCK:(i + 1) * BLOCK]
            return f'  the messages {i * BLOCK}..{i * BLOCK + len(ms) - 1} now:\n' + '\n'.join('    ' + m.decode('utf-8', 'replace')[:400] for m in ms)
    return ''


# ---- main ---------------------------------------------------------------------------------------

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
    ap.add_argument('--diff-lines', type=int, default=40)
    a = ap.parse_args()
    a.compiler = os.path.abspath(a.compiler)
    if not os.access(a.compiler, os.X_OK):
        print(f'lspgold.py: no compiler at {a.compiler}', file=sys.stderr)
        return 2
    if a.kind == 'auto':
        a.kind = 'klk' if os.path.exists(os.path.join(os.path.dirname(a.compiler), 'klc-tools')) else 'klc'
    if a.kind == 'klk':
        os.environ['KLK_LIB'] = os.path.join(REPO, 'lib')
    fams = [f for f in a.only.split(',') if f]
    for f in fams:
        if f not in JOBS:
            print(f'lspgold.py: no family `{f}` ({", ".join(FAMILIES)})', file=sys.stderr)
            return 2
    own_tmp = a.tmp is None
    a.tmp = os.path.realpath(a.tmp or tempfile.mkdtemp(prefix='kl-lspgold-'))
    os.makedirs(a.tmp, exist_ok=True)
    os.umask(0o022)
    ctx = Ctx(a)
    t0 = time.time()
    all_jobs = []
    for f in fams:
        all_jobs += JOBS[f](ctx)
    keys = {}
    for j in all_jobs:
        if j.key in keys:
            print(f'lspgold.py: two jobs with the key `{j.key}`', file=sys.stderr)
            return 2
        keys[j.key] = j
    jobs = [j for j in all_jobs if not a.match or any(m in j.key for m in a.match)]
    jobs = [j for i, j in enumerate(jobs) if i % a.every == 0]
    if a.list:
        for j in jobs:
            print(f'{j.shard}\t{j.key}')
        return 0
    full = not a.match and a.every == 1
    print(f'lspgold.py: {len(jobs)} jobs ({", ".join(fams)}), {a.compiler} ({a.kind}), {a.jobs} at a time', file=sys.stderr)
    done = [0]
    lock = threading.Lock()
    queue = sorted(range(len(jobs)), key=lambda i: -jobs[i].slow)

    def one(i):
        j = jobs[i]
        outs = []
        for k in range(2 if a.twice else 1):
            jd = os.path.join(a.tmp, 'j', f'{i}.{k}')
            os.makedirs(jd)
            try:
                r = j.fn(ctx, jd)
            except Exception as e:  # noqa: BLE001
                r = Result([f'HARNESS {type(e).__name__}: {e}'])
            if not a.keep_tmp:
                shutil.rmtree(jd, ignore_errors=True)
            outs.append(r)
        with lock:
            done[0] += 1
            if done[0] % 250 == 0:
                print(f'lspgold.py: {done[0]} of {len(jobs)} ({time.time() - t0:.0f} s)', file=sys.stderr)
        return outs
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        got = dict(zip(queue, ex.map(one, queue)))
    elapsed = time.time() - t0
    shards = sorted({j.shard for j in all_jobs} | {'lsp-' + f for f in fams})
    stored = {s: read_shard(s) for s in shards}
    diffs, unstable, harness, skipped = [], [], [], {}
    for i, j in enumerate(jobs):
        outs = got[i]
        r = outs[0]
        if r.skip:
            skipped[r.skip] = skipped.get(r.skip, 0) + 1
            if a.update and j.key not in stored[j.shard]:
                stored[j.shard][j.key] = r.lines
            continue
        if any(ln.startswith('HARNESS ') for ln in r.lines):
            harness.append(f'HARNESS {j.key}: {r.lines[-1]}')
            continue
        if a.twice and outs[1].lines != r.lines:
            unstable.append(f'UNSTABLE {j.key}\n' + udiff(r.lines, outs[1].lines, a.diff_lines or 10 ** 9))
        if 'not fired' in r.lines:
            harness.append(f'HARNESS {j.key}: the fault never fired (no panic report in the server\'s stderr)')
        old = stored[j.shard].get(j.key)
        if a.update:
            stored[j.shard][j.key] = r.lines
            continue
        # (klk's own fault: its transcript, the report taken out, against the base's.)
        base_cmp = getattr(r, 'same_as_base', None)
        if base_cmp is not None:
            bk = j.key.rsplit(' | ', 1)[0] + ' | base'
            want = stored[j.shard].get(bk)
            if old != ['same-as base'] or want is None:
                diffs.append(f'NEW {j.key} ({j.shard}): no expectation stored (run with --update)')
            elif want != base_cmp:
                diffs.append(f'DIFF {j.key} ({j.shard}) against `{bk}`\n' + udiff(want, base_cmp, a.diff_lines or 10 ** 9) + '\n' + first_block(want, base_cmp, r.msgs))
            continue
        if old is None:
            diffs.append(f'NEW {j.key} ({j.shard}): no expectation stored (run with --update)')
        elif old != r.lines:
            diffs.append(f'DIFF {j.key} ({j.shard})\n' + udiff(old, r.lines, a.diff_lines or 10 ** 9) + '\n' + first_block(old, r.lines, r.msgs))
    stale = []
    if full:
        for s, recs in stored.items():
            for k in list(recs):
                if k not in keys:
                    stale.append(f'STALE {k} ({s}): stored, but no job has this key')
                    if a.update:
                        del recs[k]
    if a.update:
        for s in shards:
            if s in {j.shard for j in jobs} or full:
                write_shard(s, stored[s])
    for x in diffs + stale + unstable + harness:
        print(x)
    n_bad = len(diffs) + len(unstable) + len(harness) + (0 if a.update else len(stale))
    size = sum(os.path.getsize(shard_path(s)) for s in shards if os.path.exists(shard_path(s)))
    what = 'stored' if a.update else 'checked'
    print(f'lspgold.py: {len(jobs)} jobs {what}; {len(diffs)} differ, {len(stale)} stale, {len(unstable)} unstable, '
          f'{len(harness)} harness failures; {elapsed:.0f} s; the shards {size / 1e6:.2f} MB', flush=True)
    for why, n in sorted(skipped.items()):
        print(f'lspgold.py: {n} jobs skipped: {why}')
    if own_tmp and not a.keep_tmp:
        shutil.rmtree(a.tmp, ignore_errors=True)
    if harness:
        return 2
    return 1 if n_bad else 0


if __name__ == '__main__':
    sys.exit(main())
