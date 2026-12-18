#!/usr/bin/env python3
"""SH6's forms (SELF_HOSTING_PLAN.md §61; SH6's design §2, Revision 1): klc's
tools against the tools klk will have (`klc-tools`, through klk's `klc`).
In SH6a0 every form runs klc against klc: `--new` defaults to `--klc`.

Every form takes `--klc K` (the reference, default target/release/klc) and
`--new K` (the program judged, default K), `--every N` (every Nth job),
`--jobs N`, `--keep DIR` (the differing outputs) and `--twice` (the new side
run twice: its outputs must be byte-identical, run-twice determinism). A
form prints one line per difference and a summary, sorted, without timings
(they go to stderr), so a form run twice prints the same. Exit 0 when
nothing differs, 1 on a difference or a harness failure.

  sh6.py roles      `dump-ast --roles` on every .kl file (repo, guide, probes 1/N)
  sh6.py fmt        `fmt --stdin` on every .kl file and tests/fmt (stdout, stderr,
                    status; the new side's output formatted again is itself),
                    and suite.rs's fmt_cli scenarios and `--check`/`--diff`/in
                    place on copies of the repo's directories (output and the
                    files left: contents, modes, links)
  sh6.py fmt-mut    the seeded mutants (MUT_COUNT, pinned), non-ASCII ones too
  sh6.py md         `doc --markdown` (hidden) on tests/doc/md, the repo's .md
                    files, lib/'s doc comments and their seeded mutants
  sh6.py doc        `doc --lib`, `doc FILE`, `--private`, `--fragment
                    --source-url`, the usage errors: tree, stdout, stderr, status
  sh6.py doctest    `test --doc FILE` and `test --doc --lib`: transcripts, status
  sh6.py test       tests/klctest (`klc test`, timeouts, background.kl, bare
                    metal) and `klc run` on tests/run: transcripts, status
  sh6.py buildg     `build --emit-ll -g` at three targets, `--checked` at two:
                    IR; then lldb on tests/debug (addresses masked)
  sh6.py gen-board  MMIO_MAP.md and lib/board.overrides, seeded mutants of both,
                    missing files: output and errors
  sh6.py cli        a generated matrix: each command x each option x missing or
                    bad values x wrong targets, and the environment (KLC_HOST,
                    KLC_CLANG, ...): stdout, stderr, status, files made
  sh6.py ide        `dump-ide` (programs; `--module` for the module files)
  sh6.py fixes      `dump-hir --fixes` and `dump-ast --fixes`
  sh6.py onoff      recording on against off: for klc `dump-ide`'s diagnostics
                    against `dump-ide --off`'s (for klk, `check --record`
                    against `check`, `--kind klk`), probes 1/N (all: --probes 1)
  sh6.py lsp        `lsp --replay` over the sessions (generated, recorded):
                    every byte, `serverInfo.version` normalised
  sh6.py lsp-live   the sessions 1 in 10 through the real `klc lsp`, in lockstep
  sh6.py columns    hover, definition, references and implementation at every column of a fixed sample and the scenarios (--replay; --mask as lsp)
  sh6.py fault      lockstep sessions with KLC_LSP_FAULT (KLK_LSP_FAULT on the
                    new side with `--kind klk`): analysis death, request death,
                    death while writing, two deaths on one input; each session's
                    late and two-death specs (spread over its analyses and
                    requests); the supervisor's fixtures (mature, two, poison2,
                    nluri, batch, crash: `crash:MARK`, a real checker crash)
  sh6.py batch      the fault form's sessions in multi-message batches written
                    at once, live, judged against klc's `--replay` of the same
                    batches (no fault, and each session's specs)
  sh6.py stress     a 5 MB didOpen while a large publish is under way; the client
                    closing mid-stream: no hang, the same statuses
  sh6.py props      properties, not klc: rename keeps the IR (three kinds of
                    name), fmt idempotent and keeps the tokens, no crash at
                    every position or on broken text, doc on every program
  sh6.py applyfix   every quick fix the server offers on the repo's files
                    (klk's own left out) applied and the file checked again:
                    no new syntax error, no new "isn't declared" or "unknown
                    name", the diagnostic fixed gone; known exceptions in
                    applyfix-known.txt, a reason each (KF16, KF16b)
  sh6.py sites      writes klk/tools/sh6-sites.txt (the static map); with
                    --count, the sites klc (the reference) reached over the
                    corpus (dump-ide, --fixes): klk's reach is shown there only
                    where the ide and fixes forms find its output equal; with
                    --count --kind klk also klk's own reach, by place (each key
                    literal tagged with its klk/F.kl:LINE in a build of this
                    tree's klk by --klc; unreached places fail unless allowed
                    in sh6-unreached.txt)
  sh6.py sessions   the session generator: logs into --out (default
                    ~/.cache/kl-sh6-corpus/sessions)
  sh6.py import     the in-crate tests' data (a `cargo test` run with
                    KLC_TEST_CAPTURE and KLC_LSP_LOG): tests/fmt, tests/doc/md,
                    tests/lsp/sessions
  sh6.py nochange   klc's existing dumps unchanged against --old K, and the new
                    flags' sections the only difference
"""
import argparse
import concurrent.futures as cf
import hashlib
import json
import os
import random
import resource
import re
import select
import shutil
import signal
import subprocess
import sys
import threading
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import stages  # noqa: E402

REPO = stages.REPO


from klpaths import default_klc  # noqa: E402 (one copy, §81.7)
HOME = os.path.expanduser('~')
SH6 = os.path.join(HOME, '.cache/kl-sh6-corpus')
SH5_CORPUS = os.path.join(HOME, '.cache/kl-sh5-corpus')
SH5_DIGESTS = os.path.join(REPO, 'klk/tools/sh5-corpus.lst')
SITES = os.path.join(REPO, 'klk/tools/sh6-sites.txt')
# The sites `sites --count` may leave unreached, each with its reason.
UNREACHED = os.path.join(REPO, 'klk/tools/sh6-unreached.txt')
# SH6's targeted programs (review M4): each reaches sites the corpus doesn't.
SH6_PROGRAMS = os.path.join(REPO, 'tests/lsp/sites')
MMIO_MAP = os.path.join(os.path.dirname(REPO), 'klaussCPU/MMIO_MAP.md')
TARGETS = ['x86_64-linux', 'klausscpu-linux', 'klausscpu-none']
# The seeded mutants' counts (pinned: a change is seen).
MUT_SEED, MUT_COUNT = 6, 3000
MD_MUT_COUNT = 600
BOARD_MUT_COUNT = 200
# The generated sessions' files are smaller than this (bytes).
SESSION_MAX = 40000


# ---- running -----------------------------------------------------------------------

def env_of(extra=None, tmp=None):
    e = dict(os.environ)
    for k in ('KLC_LSP_LOG', 'KLC_LSP_FAULT', 'KLK_LSP_FAULT', 'KLC_TEST_CAPTURE'):
        e.pop(k, None)
    if tmp:
        e['XDG_CACHE_HOME'] = os.path.join(tmp, 'xdg')
    e.update(extra or {})
    return e


# What a command run here may write to a file (bytes; its outputs are files
# too): a program printing without end is killed by SIGXFSZ (status -25) at
# this size. Of an output, at most OUT_READ bytes are read back, then a line
# with its size and digest (the whole compared, its head kept). On
# 2026-12-16 the test form's outputs were captured through pipes, and one
# without end filled the machine's memory (22 GB in the harness).
OUT_MAX = 512 << 20
OUT_READ = 16 << 20
OUT_DIR = os.path.expanduser('~/.cache/kl-sh6-tmp/out')


def limit_out():
    stages.limit()
    resource.setrlimit(resource.RLIMIT_FSIZE, (OUT_MAX, OUT_MAX))


def read_out(f, most=OUT_READ):
    f.seek(0)
    head = f.read(most)
    if len(head) < most:
        return head
    h = hashlib.sha256(head)
    n = len(head)
    while True:
        b = f.read(1 << 20)
        if not b:
            break
        h.update(b)
        n += len(b)
    return head + f'\n[output of {n} bytes, sha256 {h.hexdigest()[:16]}]\n'.encode()


def run(cmd, cwd=None, inp=None, env=None, timeout=300, read=OUT_READ, merged=False, sink=None):
    """(status, stdout, stderr); status 'timeout' when it took too long (its
    process group killed). The outputs go through files (OUT_MAX, OUT_READ).
    `merged`: stderr goes into stdout's file (as `2>&1`, a terminal or a CI
    log), so the order of the two is judged; stderr is then empty. `sink`
    (KF12): standard output that can't be written, 'full' (/dev/full,
    ENOSPC) or 'closed' (a pipe whose reader has gone, EPIPE; SIGPIPE's
    default restored, as a shell's pipeline has it); stdout is then empty.
    'err-full' and 'err-closed' (the KF10 review): standard error so; stderr
    is then empty."""
    os.makedirs(OUT_DIR, exist_ok=True)
    with tempfile.TemporaryFile(dir=OUT_DIR) as fo, tempfile.TemporaryFile(dir=OUT_DIR) as fe:
        out, err, w = fo, fo if merged else fe, None
        if sink in ('full', 'err-full'):
            w = os.open('/dev/full', os.O_WRONLY)
        elif sink in ('closed', 'err-closed'):
            r, w = os.pipe()
            os.close(r)
        if w is not None:
            if sink.startswith('err-'):
                err = w
            else:
                out = w
        p = subprocess.Popen(cmd, cwd=cwd, stdin=subprocess.PIPE, stdout=out, stderr=err, env=env or env_of(), preexec_fn=limit_out, start_new_session=True)
        if w is not None:
            os.close(w)
        try:
            p.communicate(inp if inp is not None else b'', timeout=timeout)
            st = p.returncode
        except subprocess.TimeoutExpired:
            st = 'timeout'
            # (The child is alive, so its group is still ours.)
            os.killpg(p.pid, signal.SIGKILL)
            p.wait()
        if st == -signal.SIGXFSZ or os.fstat(fo.fileno()).st_size >= OUT_MAX or os.fstat(fe.fileno()).st_size >= OUT_MAX:
            sys.stderr.write(f'sh6.py: output over {OUT_MAX} bytes: {" ".join(map(str, cmd))[:200]} (in {cwd})\n')
        return st, read_out(fo, read), read_out(fe, read)


def digest(b):
    return hashlib.sha256(b).hexdigest()[:16]


class Report:
    """A form's counts and differences, printed sorted."""

    def __init__(self, name, a):
        self.name, self.a = name, a
        self.n = 0
        self.diffs = []
        self.harness = []
        self.notes = {}
        self.t0 = time.time()

    def count(self, what, k=1):
        self.notes[what] = self.notes.get(what, 0) + k

    def differ(self, what, detail, ref=None, new=None):
        self.diffs.append(f'DIFF {self.name} {what}: {detail}')
        if self.a.keep and ref is not None:
            d = os.path.join(self.a.keep, self.name, digest(what.encode()))
            os.makedirs(d, exist_ok=True)
            open(os.path.join(d, 'what'), 'w').write(what + '\n')
            open(os.path.join(d, 'ref'), 'wb').write(ref if isinstance(ref, bytes) else repr(ref).encode())
            open(os.path.join(d, 'new'), 'wb').write(new if isinstance(new, bytes) else repr(new).encode())

    def failed(self, what, detail):
        """The harness failed on a job (its reference didn't run as the
        harness meant: a replay that can't read its log, a timeout, no
        output where some is due): the job judged nothing, and that fails
        the form (a failure on both sides isn't agreement)."""
        self.harness.append(f'HARNESS {self.name} {what}: {detail}')

    def done(self):
        for d in sorted(self.diffs) + sorted(self.harness):
            print(d)
        extra = ''.join(f', {k} {v}' for k, v in sorted(self.notes.items()))
        print(f'{self.name}: {self.n} jobs, {len(self.diffs)} differ, {len(self.harness)} harness failures{extra}', flush=True)
        print(f'{self.name}: {time.time() - self.t0:.0f} s', file=sys.stderr)
        return 1 if self.diffs or self.harness else 0


def timed_out(r):
    """The default harness failure: the reference timed out."""
    return 'the reference timed out' if isinstance(r, tuple) and r and r[0] == 'timeout' else None


def both(a, rep, what, fn, bad=timed_out):
    """Run `fn(klc)` for the reference and the new side (twice with
    --twice) and compare the results. `bad(result)`: why the reference's
    result is a harness failure, or None."""
    rep.n += 1
    r = fn(a.klc)
    why = bad(r) if bad else None
    if why:
        rep.failed(what, why)
    n = fn(a.new)
    if r != n:
        rep.differ(what, first_difference(r, n), r, n)
    elif a.twice:
        n2 = fn(a.new)
        if n2 != n:
            rep.differ(what, 'the new side twice: ' + first_difference(n, n2), n, n2)
    return r, n


def named(a, k, r):
    """Under `--kind klk`, the new side's result with its diagnostics'
    program name `klk` read as `klc` (stderr's words `klk`: `klk: `, `klk
    build: `, `give klk the C files`): klk is named klc at the switch (SH6h,
    the design's m1), and until then the name is all that may differ. The
    IR (stdout) is compared as it is. SH6c."""
    if a.kind != 'klk' or k != a.new or k == a.klc or not isinstance(r, tuple) or len(r) < 3 or not isinstance(r[2], bytes):
        return r
    return r[:2] + (re.sub(rb'\bklk\b', b'klc', r[2]),) + r[3:]


def first_difference(r, n):
    if isinstance(r, tuple) and isinstance(n, tuple) and len(r) == len(n):
        for i, (x, y) in enumerate(zip(r, n)):
            if x != y:
                return f'part {i}: ' + first_difference(x, y)
    if isinstance(r, bytes) and isinstance(n, bytes):
        rl, nl = r.split(b'\n'), n.split(b'\n')
        for i, (x, y) in enumerate(zip(rl, nl)):
            if x != y:
                return f'line {i + 1}: {x[:120]!r} | {y[:120]!r}'
        return f'lengths {len(rl)} {len(nl)} lines'
    return f'{str(r)[:120]} | {str(n)[:120]}'


def pool(a, items, fn):
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        return list(ex.map(fn, items))


def tmpdir(a, name):
    d = os.path.join(a.tmp, name)
    os.makedirs(d, exist_ok=True)
    return d


def fresh(d):
    if os.path.lexists(d):
        shutil.rmtree(d)
    os.makedirs(d)


# ---- the corpus ----------------------------------------------------------------------

def prog_jobs(a, every=None):
    """(path, klc options) of the repo's programs at their targets, the
    guide's, and every Nth probe (--probes N) at x86_64-linux."""
    jobs = stages.corpus(REPO) + stages.guide(REPO, tmpdir(a, 'guide')) + sh6_programs()
    every = every or a.every
    out = [j for i, j in enumerate(jobs) if i % every == 0]
    if a.probes:
        out += [(p, ['--target', 'x86_64-linux']) for p in probes(a.probes)]
    return out


def sh6_programs():
    """tests/lsp/sites: SH6's own programs (not in stages.py's corpus, so
    SH5's gates don't move), at x86_64-linux."""
    if not os.path.isdir(SH6_PROGRAMS):
        return []
    return [(os.path.join(SH6_PROGRAMS, f), ['--target', 'x86_64-linux']) for f in sorted(os.listdir(SH6_PROGRAMS)) if f.endswith('.kl')]


def probes(n):
    if not os.path.exists(SH5_DIGESTS):
        return []
    ds = [ln.strip() for ln in open(SH5_DIGESTS) if ln.strip() and not ln.startswith('#')]
    names = {}
    for ln in open(os.path.join(SH5_CORPUS, 'probes.lst')):
        d, rel = ln.split(' ', 1)
        names[d] = os.path.basename(rel.strip())
    return [os.path.join(SH5_CORPUS, 'probes', d, names[d]) for i, d in enumerate(ds) if i % n == 0]


def kl_files(a, every=None):
    """Every .kl file: the repo's (modules too), the guide's, and the probes
    (--probes N)."""
    out = []
    for r, ds, fs in os.walk(REPO):
        ds[:] = sorted(d for d in ds if d not in ('target', '.git', 'node_modules'))
        out += [os.path.join(r, f) for f in sorted(fs) if f.endswith('.kl')]
    g = tmpdir(a, 'guide')
    stages.guide(REPO, g)
    out += [os.path.join(g, f) for f in sorted(os.listdir(g))]
    every = every or a.every
    out = [p for i, p in enumerate(out) if i % every == 0]
    if a.probes:
        out += probes(a.probes)
    return out


def has_main(text):
    return re.search(r'^\s*(pub\s+)?fn\s+main\s*\(', text, re.M) is not None


def module_files(a):
    """The .kl files without `fn main`: lib/'s and the programs' modules
    (the server checks them as modules: library mode)."""
    return [p for p in kl_files(a) if not has_main(open(p, errors='replace').read())]


def side(p, cmd):
    """Run in the file's directory, by its base name (as cmp.py does)."""
    return os.path.dirname(p), cmd + [os.path.basename(p)]


# ---- roles, fixes, ide, on/off ---------------------------------------------------------

def form_roles(a):
    rep = Report('roles', a)

    def one(p):
        cwd, _ = side(p, [])
        both(a, rep, p, lambda k: run([k, 'dump-ast', '--roles', os.path.basename(p)], cwd))
    pool(a, kl_files(a), one)
    return rep.done()


def form_fixes(a):
    rep = Report('fixes', a)

    def one(job):
        p, opts = job
        cwd = os.path.dirname(p)
        what = f'{p} {" ".join(opts)}'
        def side(k):
            # (klk, SH6e: `check --fixes`, the full check's diagnostics and
            # fixes; klc's dump-hir cut to those sections.)
            if klk_side(a, k):
                return mapped(a, rep, what, k, run([k, 'check', '--fixes'] + opts + [os.path.basename(p)], cwd, read=OUT_MAX))
            r = mapped(a, rep, what, k, run([k, 'dump-hir', '--fixes'] + opts + [os.path.basename(p)], cwd, read=OUT_MAX))
            return (r[0], fix_sections(r[1])) + tuple(r[2:]) if a.kind == 'klk' else r
        r, _ = both(a, rep, what, side)
        sec = r[1].split(b'\nfixes\n', 1)[-1] if r[1] else b''
        rep.count('fixes', sec.count(b'\nfix ') + sec.startswith(b'fix '))
    pool(a, prog_jobs(a), one)

    def ast(p):
        both(a, rep, f'ast {p}', lambda k: mapped(a, rep, f'ast {p}', k, run([k, 'dump-ast', '--fixes', os.path.basename(p)], os.path.dirname(p))))
    pool(a, kl_files(a), ast)
    return rep.done()


def ide_jobs(a):
    """(path, dump-ide options): the programs at their hosted targets (as
    the server: x86_64-linux and klausscpu-linux; bare metal too), and the
    module files with --module."""
    out = []
    for p, opts in prog_jobs(a):
        if '--test' in opts or '--lib' in opts:
            continue
        t = opts[opts.index('--target') + 1] if '--target' in opts else 'x86_64-linux'
        out.append((p, ['--target', t]))
    out += [(p, ['--module']) for p in module_files(a)]
    return out


def form_ide(a):
    rep = Report('ide', a)

    def one(job):
        p, opts = job
        what = f'{p} {" ".join(opts)}'
        r, _ = both(a, rep, what, lambda k: mapped(a, rep, what, k, run([k, 'dump-ide'] + opts + [os.path.basename(p)], os.path.dirname(p), read=OUT_MAX)))
        if r[1].startswith(b'file ') and b'\npanic\n' in r[1]:
            rep.count('klc panics')
    pool(a, ide_jobs(a), one)
    return rep.done()


def diag_section(out):
    i = out.find(b'\ndiagnostics\n')
    return out[i + 1:] if i >= 0 else out


def form_onoff(a):
    """Recording on against off: everything but the index byte-identical."""
    rep = Report('onoff', a)

    def one(job):
        p, opts = job
        cwd, base = os.path.dirname(p), os.path.basename(p)
        rep.n += 1
        # (The server's mode, either side: `dump-ide` against `dump-ide --off`,
        # every library region loaded (`jlib.ALL`). The index runs to 27 MB on
        # klk's modules: read whole, for the diagnostics after it.)
        on = run([a.new, 'dump-ide'] + opts + [base], cwd, read=OUT_MAX)
        off = run([a.new, 'dump-ide', '--off'] + opts + [base], cwd)
        on = (on[0], diag_section(on[1]), on[2])
        off = (off[0], diag_section(off[1]), off[2])
        if on != off:
            rep.differ(f'{p} {" ".join(opts)}', first_difference(on, off), on, off)
        if a.kind == 'klk':
            # (And klk's `check --record`, the recorder without the sites
            # kept, against `check`: the keys line and every pass's
            # diagnostics.)
            on = run([a.new, 'check', '--record', '--diag-keys'] + opts + [base], cwd)
            off = run([a.new, 'check', '--diag-keys'] + opts + [base], cwd)
            if on != off:
                rep.differ(f'{p} {" ".join(opts)} check --record', first_difference(on, off), on, off)
    pool(a, ide_jobs(a), one)
    return rep.done()


# ---- fmt -------------------------------------------------------------------------------

def fmt_inputs(a):
    out = kl_files(a)
    d = os.path.join(REPO, 'tests/fmt')
    if os.path.isdir(d):
        out += [os.path.join(d, f) for f in sorted(os.listdir(d)) if f.endswith('.kl')]
    return out


def fmt_stdin(k, text, tmp):
    return run([k, 'fmt', '--stdin'], tmp, text)


def form_fmt(a):
    rep = Report('fmt', a)
    tmp = tmpdir(a, 'fmt')

    def one(p):
        text = open(p, 'rb').read()
        _, n = both(a, rep, p, lambda k: fmt_stdin(k, text, tmp))
        if n[0] == 0:
            again = fmt_stdin(a.new, n[1], tmp)
            if again != (0, n[1], b''):
                rep.differ(f'{p} idempotence', first_difference((0, n[1], b''), again))
    pool(a, fmt_inputs(a), one)
    # Each scenario and tree twice: stdout and stderr apart, then merged (the
    # order of the two, as a terminal or `2>&1` shows it: SH6b's review, M1).
    for name, build, cmds in fmt_scenarios():
        for i, (args, inp) in enumerate(cmds):
            for merged in (False, True):
                m = ' merged' if merged else ''
                both(a, rep, f'scenario {name} {i} {args}{m}', lambda k: scenario(k, tmp, build, ['fmt'] + args, inp, merged=merged))
    # KF12: standard output that can't be written (exit 1, nothing said; klc panicked).
    for name, build, cmds in fmt_scenarios():
        if name == 'mixed':
            for args in (['--check', 'd'], ['--diff', 'd'], ['--help'], ['--stdin']):
                for sink in ('full', 'closed'):
                    both(a, rep, f'stdout {sink} {args}', lambda k: scenario(k, tmp, build, ['fmt'] + args, MESSY.encode(), sink=sink))
    for d in ['tests/run', 'tests/fail', 'examples', 'lib', 'klk']:
        for args in (['--check', '.'], ['--diff', '.'], ['.']):
            def build(root, d=d):
                shutil.copytree(os.path.join(REPO, d), root, symlinks=True, dirs_exist_ok=True)
            for merged in (False, True):
                m = ' merged' if merged else ''
                both(a, rep, f'tree {d} {args}{m}', lambda k: scenario(k, tmp, build, ['fmt'] + args, None, merged=merged))
    return rep.done()


def scenario(k, tmp, build, args, inp, env=None, timeout=300, merged=False, sink=None):
    """Build a tree at TMP/s, run `k ARGS` in it: (status, stdout, stderr,
    the tree left). Each side runs at the same path, one after the other
    (paths in messages are the same). `merged`, `sink`: as `run`'s."""
    root = os.path.join(tmp, 's')
    if os.path.lexists(root):
        for r, ds, fs in os.walk(root):
            for x in ds + fs:
                try:
                    os.chmod(os.path.join(r, x), 0o755, follow_symlinks=False)
                except (OSError, NotImplementedError):
                    pass
        shutil.rmtree(root)
    os.makedirs(root)
    build(root)
    r = run([k] + args, root, inp, env=env, timeout=timeout, merged=merged, sink=sink)
    return r + (tree(root),)


def tree(root):
    """The files under root: path, kind, mode (all its bits: setuid, setgid
    and sticky too), links, contents' digest."""
    out = []
    for r, ds, fs in os.walk(root):
        ds.sort()
        for x in sorted(ds + fs):
            p = os.path.join(r, x)
            rel = os.path.relpath(p, root)
            st = os.lstat(p)
            if os.path.islink(p):
                out.append(f'{rel} link {os.readlink(p)}')
            elif os.path.isdir(p):
                out.append(f'{rel} dir {st.st_mode & 0o7777:o}')
            else:
                out.append(f'{rel} file {st.st_mode & 0o7777:o} n{st.st_nlink} {digest(open(p, "rb").read())}')
    return '\n'.join(out)


MESSY = 'fn main()\n{\nlet x=1;\n    print(x);\n}\n'
TIDY = 'fn main() {\n    let x = 1;\n    print(x);\n}\n'


def fmt_scenarios():
    """suite.rs's fmt_cli, as (name, build, [(args, stdin)])."""
    def cli_tree(root):
        for d in ['sub/deeper', '.hidden', 'cache', 'files/locked']:
            os.makedirs(os.path.join(root, d), exist_ok=True)
        for f in ['a.kl', 'sub/b.kl', 'sub/deeper/c.kl', '.hidden/d.kl', 'cache/e.kl', 'sub/notes.txt', 'files/real.kl', 'files/h1.kl', 'files/ro.kl', 'files/after.kl', '-dash.kl']:
            open(os.path.join(root, f), 'w').write(MESSY)
        open(os.path.join(root, 'cache/CACHEDIR.TAG'), 'w').write('Signature: 8a477f597d28d172789f06886806bc55\n')
        open(os.path.join(root, 'tidy.kl'), 'w').write(TIDY)
        open(os.path.join(root, 'bad.kl'), 'w').write('fn main() {\n  let x = ;\n}\n')
        open(os.path.join(root, 'crlf.kl'), 'wb').write(MESSY.replace('\n', '\r\n').encode())
        open(os.path.join(root, 'lonecr.kl'), 'wb').write(b'fn main() {\r    let x = 1;\n}\n')
        open(os.path.join(root, 'nbsp.kl'), 'w').write('fn main() { let x = 1; }\n')
        os.chmod(os.path.join(root, 'a.kl'), 0o640)
        out = os.path.join(root, 'outside')
        os.makedirs(out)
        open(os.path.join(out, 'x.kl'), 'w').write(MESSY)
        os.symlink(out, os.path.join(root, 'sub/linkdir'))
        os.symlink(os.path.join(out, 'x.kl'), os.path.join(root, 'sub/linked.kl'))
        os.symlink('real.kl', os.path.join(root, 'files/link.kl'))
        os.link(os.path.join(root, 'files/h1.kl'), os.path.join(root, 'files/h2.kl'))
        os.chmod(os.path.join(root, 'files/ro.kl'), 0o444)
        open(os.path.join(root, 'files/locked/l.kl'), 'w').write(MESSY)
        os.chmod(os.path.join(root, 'files/locked'), 0o555)
    cmds = [
        (['--stdin'], MESSY.encode()), (['--stdin'], b'fn main() {'), (['--stdin'], b''), (['--stdin'], b'\xff\xfe'),
        (['--stdin'], MESSY.replace('\n', '\r\n').encode()), (['--stdin'], b'fn main() {\r}\n'),
        (['--check', '.'], None), (['--check', 'tidy.kl'], None), (['--diff', 'a.kl', 'tidy.kl'], None), (['--diff', 'crlf.kl'], None),
        (['--check', '--diff', 'a.kl'], None), (['.'], None), (['sub/notes.txt'], None), ([], None), (['--frob', 'a.kl'], None),
        (['--stdin', 'a.kl'], None), (['missing.kl'], None), (['files/link.kl'], None), (['files/h1.kl'], None), (['files/ro.kl'], None),
        (['files/missing.kl', 'files/after.kl'], None), (['/dev/zero'], None), (['--', '-dash.kl'], None), (['-dash.kl'], None),
        (['files/locked/l.kl'], None), (['files'], None), (['lonecr.kl'], None), (['nbsp.kl'], None), (['bad.kl'], None),
        (['--help'], None), (['-h'], None), (['sub/linkdir'], None), (['sub/linked.kl'], None), (['--check', 'sub'], None),
    ]
    # A file needing formatting, one with syntax errors, another needing
    # formatting, a tidy one: stdout's names and diffs between stderr's
    # message (SH6b's review, M1, judged merged).
    def mixed_tree(root):
        os.makedirs(os.path.join(root, 'd'))
        for f, t in [('a.kl', MESSY), ('b.kl', 'fn main() { let = ; }\n'), ('c.kl', 'fn f(){let y=2;}\n'), ('e.kl', TIDY)]:
            open(os.path.join(root, 'd', f), 'w').write(t)
        # Non-UTF-8 names (shown with U+FFFD, as klc's `display()`: review m3).
        open(os.path.join(root.encode(), b'd/\xffn.kl'), 'w').write(MESSY)
        open(os.path.join(root.encode(), b'd/\xc3x\xe2\x82bad.kl'), 'w').write('fn main() { let = ; }\n')
    # (KF12: arguments that aren't UTF-8, a path given and an option: klc panicked.)
    mixed = [(['--check', 'd'], None), (['--diff', 'd'], None), (['d'], None), (['--check', 'd/a.kl', 'missing.kl', 'd/c.kl'], None),
             (['--diff', 'd/\udcffn.kl'], None), (['d/\udcffn.kl'], None), (['--check', 'd/m\udcff.kl'], None), (['--fr\udcff', 'd'], None)]
    # (Each command on a fresh tree: in place changes it.)
    return [('fmt_cli', cli_tree, cmds), ('mixed', mixed_tree, mixed)]


def mutate(rng, text):
    """One seeded mutation of a text (bytes): a deletion, a duplication, a
    swap, an insertion (ASCII, non-ASCII: NBSP, U+2028, é, astral
    characters; CR LF, a lone CR, a tab), or a cut."""
    if not text:
        return b'\xc2\xa0'
    i = rng.randrange(len(text))
    j = min(len(text), i + rng.randrange(1, 40))
    op = rng.randrange(7)
    ins = rng.choice([b' ', b'\n', b'\t', b'{', b'}', b'(', b')', b';', b',', b'<', b'>', b'"', b"'", b'//', b'/*', b'*/', b'\r', b'\r\n',
                      ' '.encode(), ' '.encode(), 'é'.encode(), '\U0001F600'.encode(), '́'.encode(), b'\x00', b'fn', b'let', b'.', b'::', b'#[', b'..='])
    if op == 0:
        return text[:i] + text[j:]
    if op == 1:
        return text[:j] + text[i:j] + text[j:]
    if op == 2:
        k = min(len(text), j + (j - i))
        return text[:i] + text[j:k] + text[i:j] + text[k:]
    if op in (3, 4):
        return text[:i] + ins + text[i:]
    if op == 5:
        return text[:i]
    # Indentation and line breaks moved: a run of spaces doubled or removed.
    return re.sub(rb'\n +', lambda m: m.group(0)[:1] + (m.group(0)[1:] * 2 if rng.random() < .5 else b''), text, count=3)


def mutants(files, count, seed):
    rng = random.Random(seed)
    files = sorted(files)
    out = []
    while len(out) < count:
        p = files[rng.randrange(len(files))]
        t = open(p, 'rb').read()
        m = t
        for _ in range(1 + rng.randrange(3)):
            m = mutate(rng, m)
        out.append((f'{os.path.relpath(p, REPO)}#{len(out)}', m))
    return out


def form_fmt_mut(a):
    rep = Report('fmt-mut', a)
    tmp = tmpdir(a, 'fmt-mut')
    files = [p for p in fmt_inputs(a) if p.startswith(REPO) and os.path.getsize(p) < 60000]
    ms = mutants(files, MUT_COUNT, MUT_SEED)
    if len(ms) != MUT_COUNT:
        rep.differ('count', f'{len(ms)} mutants, not {MUT_COUNT}')

    def one(m):
        name, text = m
        _, n = both(a, rep, name, lambda k: fmt_stdin(k, text, tmp))
        rep.count('formatted' if n[0] == 0 else f'status {n[0]}')
        if n[0] == 0:
            again = fmt_stdin(a.new, n[1], tmp)
            if again != (0, n[1], b''):
                rep.differ(f'{name} idempotence', first_difference((0, n[1], b''), again))
    pool(a, ms, one)
    return rep.done()


# ---- md, doc, doctest -------------------------------------------------------------------

def doc_comments(p):
    """A Kl file's doc comments (`///`, `//!` runs), as Markdown."""
    out, cur = [], []
    for ln in open(p, errors='replace').read().split('\n'):
        m = re.match(r'\s*//[/!] ?(.*)$', ln)
        if m and not ln.strip().startswith('////'):
            cur.append(m.group(1))
        elif cur:
            out.append('\n'.join(cur) + '\n')
            cur = []
    if cur:
        out.append('\n'.join(cur) + '\n')
    return out


def form_md(a):
    rep = Report('md', a)
    tmp = tmpdir(a, 'md')
    ins = []
    d = os.path.join(REPO, 'tests/doc/md')
    if os.path.isdir(d):
        ins += [(os.path.relpath(os.path.join(d, f), REPO), open(os.path.join(d, f), 'rb').read()) for f in sorted(os.listdir(d)) if f.endswith('.md')]
    for r, ds, fs in os.walk(REPO):
        ds[:] = sorted(x for x in ds if x not in ('target', '.git', 'node_modules'))
        ins += [(os.path.relpath(os.path.join(r, f), REPO), open(os.path.join(r, f), 'rb').read()) for f in sorted(fs) if f.endswith('.md')]
    for f in sorted(os.listdir(os.path.join(REPO, 'lib'))):
        if f.endswith('.kl'):
            for i, c in enumerate(doc_comments(os.path.join(REPO, 'lib', f))):
                ins.append((f'lib/{f}#doc{i}', c.encode()))
    base = [x for x in ins if len(x[1]) < 20000]
    rng = random.Random(MUT_SEED)
    for k in range(MD_MUT_COUNT):
        name, t = base[rng.randrange(len(base))]
        ins.append((f'{name}#mut{k}', mutate(rng, t)))
    ins = [x for i, x in enumerate(ins) if i % a.every == 0]

    def one(x):
        name, text = x
        f = os.path.join(tmp, digest(name.encode()) + '.md')
        open(f, 'wb').write(text)
        both(a, rep, name, lambda k: run([k, 'doc', '--markdown', f], tmp))
    pool(a, ins, one)
    return rep.done()


def doc_programs(a):
    out = [os.path.join(REPO, 'tests/doc/sample/main.kl')]
    for d in ['examples', 'tests/run', 'tests/lsp']:
        for p, _ in stages.corpus(REPO):
            if p.startswith(os.path.join(REPO, d) + os.sep) and p not in out:
                out.append(p)
    return [p for i, p in enumerate(out) if i % a.every == 0]


def long_sum(n):
    """A function whose body is an n-term sum (the KF2/KF9 chains: the review's MAJOR 3)."""
    return '/// A long sum.\npub fn f() -> i64 {\n    ' + ' + '.join(['1'] * n) + '\n}\n\nfn main() {}\n'


def form_doc(a):
    rep = Report('doc', a)
    tmp = tmpdir(a, 'doc')
    # docb.kl and dochtml_data.kl are generated from doc_builtins.rs and doc_html.rs: they must be
    # current (the review's MINOR 9).
    rep.n += 1
    g = run([sys.executable, os.path.join(REPO, 'klk/tools/gen_docb.py'), '--check'], REPO)
    if g[0] != 0:
        rep.differ('gen_docb.py --check', f'status {g[0]}: {(g[1] + g[2])[-300:]!r}')

    def copy_of(p):
        def build(root):
            d = os.path.dirname(p)
            if os.path.basename(p) == 'main.kl':
                shutil.copytree(d, os.path.join(root, 'prog'))
            else:
                os.makedirs(os.path.join(root, 'prog'))
                shutil.copy(p, os.path.join(root, 'prog'))
        return build

    def text_of(name, text):
        def build(root):
            os.makedirs(os.path.join(root, 'prog'))
            open(os.path.join(root, 'prog', name), 'w').write(text)
        return build
    cases = [('lib', lambda root: None, ['doc', '--lib', '-o', 'out']),
             ('lib private', lambda root: None, ['doc', '--lib', '--private', '-o', 'out']),
             ('lib fragment', lambda root: None, ['doc', '--lib', '--fragment', '-', '--source-url', 'https://example.org/kl/']),
             ('help', lambda root: None, ['doc', '--help'])]
    # (`--lib` reads no module from the current directory: the review's MINOR 6.)
    cases.append(('lib with a collections.kl here', lambda root: open(os.path.join(root, 'collections.kl'), 'w').write('fn main( {\n'), ['doc', '--lib', '--fragment', '-']))
    for bad in (['doc'], ['doc', '--lib', 'x.kl'], ['doc', '--lib', '-o'], ['doc', '--fragment'], ['doc', '--lib', '--fragment', 'f.html', '-o', 'o'],
                ['doc', '--lib', '--source-url', 'u'], ['doc', '--frob'], ['doc', 'missing.kl'], ['doc', 'a.kl', 'b.kl'],
                # (`create_dir_all`'s errors: the review's MINOR 8.)
                ['doc', '--lib', '-o', '/dev/null/x'], ['doc', '--lib', '-o', 'help/y']):
        cases.append((' '.join(bad), lambda root: open(os.path.join(root, 'help'), 'w').write('a file\n'), bad))
    for p in doc_programs(a):
        base = os.path.basename(p)
        rel = os.path.relpath(p, REPO)
        cases.append((f'{rel}', copy_of(p), ['doc', f'prog/{base}', '-o', 'out']))
        cases.append((f'{rel} private', copy_of(p), ['doc', f'prog/{base}', '--private', '-o', 'out']))
        cases.append((f'{rel} fragment', copy_of(p), ['doc', f'prog/{base}', '--fragment', 'frag.html', '--source-url', 'https://example.org/src/']))
    # Refused programs (the review's MAJOR 2: no closure notes where klc's check refuses), the
    # fragment only: tests/fail, each.
    for p in refused_programs(a):
        base = os.path.basename(p)
        cases.append((f'{os.path.relpath(p, REPO)} fragment', copy_of(p), ['doc', f'prog/{base}', '--fragment', 'frag.html', '--source-url', 'https://example.org/src/']))
    # KF12: standard output that can't be written (exit 1, nothing said; klc panicked), and
    # arguments that aren't UTF-8 (the paths read as given, shown with U+FFFD).
    sample = os.path.join(REPO, 'tests/doc/sample/shapes.kl')
    for sink in ('full', 'closed'):
        for args in (['doc', '--help'], ['doc', 'prog/shapes.kl', '--fragment', '-'], ['doc', 'prog/shapes.kl', '-o', 'out']):
            cases.append((f'stdout {sink} {args}', copy_of(sample), args, sink))
    def sample_renamed(root):
        copy_of(sample)(root)
        shutil.copy(sample, os.path.join(root, 'prog', 'n\udcff.kl'))
    for args in (['doc', '--fr\udcff'], ['doc', 'prog/n\udcff.kl', '-o', 'out'], ['doc', 'prog/n\udcff.kl', '--fragment', '-'], ['doc', 'prog/shapes.kl', '-o', 'o\udcff'],
                 ['doc', 'prog/shapes.kl', '--fragment', 'f\udcff.html'], ['doc', 'prog/shapes.kl', '--fragment', '-', '--source-url', 'https://e.org/\udcff/']):
        cases.append((f'not UTF-8 {ascii(args)}', sample_renamed, args))
    for n in (8000, 16000):
        cases.append((f'long sum {n}', text_of('long.kl', long_sum(n)), ['doc', 'prog/long.kl', '-o', 'out']))
        cases.append((f'long sum {n} fragment', text_of('long.kl', long_sum(n)), ['doc', 'prog/long.kl', '--fragment', '-']))

    def one(x):
        k, (name, build, args, *sink) = x
        t = os.path.join(tmp, str(k))
        os.makedirs(t, exist_ok=True)
        both(a, rep, name, lambda kk: scenario(kk, t, build, args, None, sink=sink[0] if sink else None))
    pool(a, list(enumerate(cases)), one)
    return rep.done()


def refused_programs(a):
    """tests/fail's programs (each file, each directory's main.kl), every Nth."""
    out = []
    d = os.path.join(REPO, 'tests/fail')
    for e in sorted(os.listdir(d)):
        q = os.path.join(d, e)
        if os.path.isdir(q) and os.path.exists(os.path.join(q, 'main.kl')):
            out.append(os.path.join(q, 'main.kl'))
        elif e.endswith('.kl'):
            out.append(q)
    return [p for i, p in enumerate(out) if i % a.every == 0]


OUTCOMES = os.path.join(REPO, 'tests/doc/outcomes')


def form_doctest(a):
    """`test --doc`, each job in a copy of its program's directory (its own, so jobs run in
    parallel), run by each side at the same path: the transcript, the status and the tree left,
    and the tree must be the one made (the review's BLOCKER 1: nothing beside the file is created,
    changed or deleted)."""
    rep = Report('doctest', a)
    tmp = tmpdir(a, 'doctest')
    sample = os.path.join(REPO, 'tests/doc/sample')

    def copy(d, extra=None):
        def build(root):
            for f in sorted(os.listdir(d)):
                if os.path.isfile(os.path.join(d, f)):
                    shutil.copy(os.path.join(d, f), os.path.join(root, f))
            if extra:
                extra(root)
        return build

    def empty(root):
        pass

    def lib_cwd(root):
        open(os.path.join(root, 'collections.kl'), 'w').write('fn main( {\n')
        open(os.path.join(root, 'fs.kl'), 'w').write('pub fn mine() {}\n')

    def stray(root):
        # Files with the names klc gives the examples, and a link with one: left as they are.
        open(os.path.join(root, 'doctest_1.kl'), 'w').write('// a user file\n')
        open(os.path.join(root, 'target.txt'), 'w').write('kept\n')
        os.symlink('target.txt', os.path.join(root, 'doctest_2.kl'))

    def deep(root):
        open(os.path.join(root, 'deep.kl'), 'w').write('/// An example with an 8,000-term sum.\n///\n/// ```\n/// let x: i64 = ' + ' + '.join(['1'] * 8000) + ';\n/// assert(x == 8000);\n/// ```\npub fn f() {}\n\nfn main() {}\n')
    files = [p for p in doc_programs(a) if '```' in open(p, errors='replace').read()]
    jobs = [('lib', empty, ['test', '--doc', '--lib']),
            ('lib with collections.kl and fs.kl here', lib_cwd, ['test', '--doc', '--lib', '--filter', 'collections'])]
    for p in files:
        jobs.append((os.path.relpath(p, REPO), copy(os.path.dirname(p)), ['test', '--doc', os.path.basename(p)]))
    jobs.append(('tests/doc/sample/shapes.kl', copy(sample), ['test', '--doc', 'shapes.kl']))
    # (KF11: a time limit past a `Duration`'s, 2^64 s, is refused; one just under it runs.)
    for extra in (['--filter', 'area'], ['--filter', 'x', '--exact'], ['--timeout', '0'], ['--target', 'x86_64-linux'], ['-g'], ['--checked'],
                  ['--timeout', '1e305'], ['--timeout', '18446744073709551616'], ['--timeout', '18446744073709549568'], ['--timeout', '1e19']):
        jobs.append((f'sample {extra}', copy(sample), ['test', '--doc', 'main.kl'] + extra))
    o = OUTCOMES
    # (`--checked`: each example a checked build, its leak judged (SH6d's pending item, done at
    # the sh6c merge).)
    for extra in ([], ['--leak-check'], ['--checked'], ['--mmio', 'mock'], ['--filter', 'no_compile'], ['--filter', 'warns'], ['--filter', 'sigsys', '--exact'], ['--filter', 'nothing']):
        jobs.append((f'outcomes {extra}', copy(o), ['test', '--doc', 'outcomes.kl'] + extra))
    jobs.append(('outcomes with stray doctest files', copy(o, stray), ['test', '--doc', 'outcomes.kl']))
    jobs.append(('doctest_0.kl itself', copy(o), ['test', '--doc', 'doctest_0.kl']))
    jobs.append(('doctest_0.kl --filter two', copy(o), ['test', '--doc', 'doctest_0.kl', '--filter', 'two']))
    jobs.append(('spins --timeout 0.5', copy(o), ['test', '--doc', 'spins.kl', '--timeout', '0.5']))
    jobs.append(('deep', deep, ['test', '--doc', 'deep.kl']))
    # KF12: standard output that can't be written (exit 1, nothing said; klc panicked), and
    # arguments that aren't UTF-8 (the file read as given, shown with U+FFFD).
    def renamed(root):
        shutil.copy(os.path.join(sample, 'main.kl'), os.path.join(root, 'm\udcff.kl'))
    for sink in ('full', 'closed'):
        for extra in ([], ['--filter', 'nothing']):
            jobs.append((f'sample stdout {sink} {extra}', copy(sample), ['test', '--doc', 'main.kl'] + extra, sink))
    for extra in (['--filter', '\udcff'], ['--fr\udcff'], ['--target', 'x\udcff'], ['--mmio', 'x\udcff']):
        jobs.append((f'sample not UTF-8 {ascii(extra)}', copy(sample), ['test', '--doc', 'main.kl'] + extra))
    jobs.append(('sample not UTF-8 file', copy(sample, renamed), ['test', '--doc', 'm\udcff.kl']))
    jobs = [j for i, j in enumerate(jobs) if i % a.every == 0]

    def one(x):
        k, (name, build, args, *sink) = x
        t = os.path.join(tmp, str(k))
        os.makedirs(t, exist_ok=True)
        made = os.path.join(t, 'made')
        fresh(made)
        build(made)
        want = tree(made)
        r, n = both(a, rep, name, lambda kk: mask_times(scenario(kk, t, build, args, None, timeout=1200, sink=sink[0] if sink else None)))
        for side, x in (('klc', r), ('new', n)):
            if x[3] != want:
                rep.differ(f'{name} ({side})', 'the directory changed: ' + first_difference(want.encode(), x[3].encode()))
    pool(a, list(enumerate(jobs)), one)
    return rep.done()


def mask_times(r):
    """Transcripts with times (`in 0.12 s`) and temporary paths masked."""
    st, out, err = r[:3]
    f = lambda b: re.sub(rb'/tmp/[^\s:]*', b'/tmp/X', re.sub(rb'\d+\.\d+ ?s\b', b'T s', b))
    return (st, f(out), f(err)) + tuple(r[3:])


# ---- test, buildg, gen-board ---------------------------------------------------------------

# Programs whose output differs from run to run (cmp.py's: timing, an
# environment), not compared by `run`.
# (`klc run`'s output varies: cmp.py's two.) Programs with `// uart-in:`
# aren't run: on the host they poll the UART without end (uart_poll and
# uart_shell printed 512 MiB each).
NONDET_RUN = ['tests/run/paths.kl', 'tests/run/escape_fixes.kl']
LEAK_VARY = {'tests/run/autodrop_handlers.kl', 'tests/run/checked_every.kl'}
# The MMIO trace's values that vary, masked by program (review m8): a heap
# address (DCBZ's), the process' and thread's ids.
TRACE_MASKS = {
    'tests/run/cpu_user.kl': [(rb'(dcbz +cpu @)0x[0-9a-f]+', rb'\1ADDR')],
    'tests/run/cpu_syscall.kl': [(rb'(syscall get[pt]id @0x[0-9a-f]+ -> )0x[0-9a-f]+', rb'\1ID')],
}


def mask_trace(rel, r):
    for pat, rep_ in TRACE_MASKS.get(rel, []):
        r = (r[0], re.sub(pat, rep_, r[1]), re.sub(pat, rep_, r[2])) + tuple(r[3:])
    return r


def mask_allocs(r):
    """The leak check's counts masked (a threaded program's vary), its
    outstanding count kept."""
    f = lambda x: re.sub(rb'\(\d+ allocated, \d+ freed\)', b'(N allocated, N freed)', x)
    return (r[0], f(r[1]), f(r[2]))


def run_args(p):
    """`klc run`'s options from the program's `// flags:` (--checked and
    --leak-check: unchecked, a use after free prints what it reads), and
    its `// stdin:` lines; None for a `// uart-in:` program."""
    txt = open(p, encoding='utf-8', errors='replace').read()
    if re.search(r'^// uart-in:', txt, re.M):
        return None
    flags = [f for m in re.findall(r'^// flags:(.*)$', txt, re.M) for f in m.split() if f in ('--checked', '--leak-check')]
    stdin = ''.join(m[1:] + '\n' if m.startswith(' ') else m + '\n' for m in re.findall(r'^// stdin:(.*)$', txt, re.M))
    return flags, stdin.encode()


def form_test(a):
    rep = Report('test', a)
    jobs = []
    kt = os.path.join(REPO, 'tests/klctest')
    for e in sorted(os.listdir(kt)):
        p = os.path.join(kt, e, 'main.kl') if os.path.isdir(os.path.join(kt, e)) else os.path.join(kt, e)
        if not p.endswith('.kl') or not os.path.exists(p):
            continue
        # (Each at this machine's target and at bare metal, on the emulator.)
        for tg in ([], ['--target', 'klausscpu-none']):
            jobs.append((p, ['test'] + tg + ['--timeout', '3']))
            jobs.append((p, ['test', '--filter', 'a', '--timeout', '3'] + tg))
            # (--checked implies --leak-check: a leak fails the test (the
            # SH6c review's MAJOR 1). checked.kl's `leaks` alone: a file
            # whose only fault is a leak.)
            jobs.append((p, ['test', '--checked', '--timeout', '3'] + tg))
            if re.search(r'^test fn leaks\(', open(p).read(), re.M):
                jobs.append((p, ['test', '--checked', '--filter', 'leaks', '--exact', '--timeout', '3'] + tg))
                jobs.append((p, ['test', '--leak-check', '--filter', 'leaks', '--exact', '--timeout', '3'] + tg))
        jobs.append((p, ['test', '--leak-check', '--timeout', '3']))
        jobs.append((p, ['test', '--filter', 'spins', '--exact', '--timeout', '1']))
    runs = [p for p, o in stages.corpus(REPO) if p.startswith(os.path.join(REPO, 'tests/run') + os.sep) and '--target' in o and o[o.index('--target') + 1] == 'x86_64-linux' and '--lib' not in o]
    runs = [p for i, p in enumerate(sorted(set(runs))) if i % a.every == 0 and os.path.relpath(p, REPO) not in NONDET_RUN]
    for p in runs:
        ra = run_args(p)
        if ra is not None:
            jobs.append((p, ['run'] + ra[0], ra[1]))

    def one(j):
        p, args = j[:2]
        inp = j[2] if len(j) > 2 else None
        rel = os.path.relpath(p, REPO)
        # (`named`: klk's `run` and `test` say `klk: clang failed` where
        # klc says `klc: ...`. SH6c's review fix-up.)
        go = lambda k: named(a, k, mask_trace(rel, mask_times(run([k] + args + [os.path.basename(p)], os.path.dirname(p), inp=inp, timeout=600))))
        # The leak check's counts are masked only for the programs whose
        # counts vary (their timer or signal handlers allocate as they run:
        # six runs each of the 161 --leak-check programs, 2026-12-16), or
        # where two runs of the reference differ (review m8).
        if rel in LEAK_VARY or (('--leak-check' in args or '--checked' in args) and go(a.klc) != go(a.klc)):
            rep.count('leak counts masked (they vary)')
            both(a, rep, f'{rel} {" ".join(args)}', lambda k: mask_allocs(go(k)))
        else:
            both(a, rep, f'{rel} {" ".join(args)}', go)
    pool(a, jobs, one)
    return rep.done()


# Every Nth hosted job of buildg is built with `-g --checked` too (the SH6c
# review's MINOR 2: the pair has code of its own).
GC_EVERY = 16


def form_buildg(a):
    rep = Report('buildg', a)
    jobs = []
    hosted = 0
    for p, opts in prog_jobs(a):
        t = opts[opts.index('--target') + 1] if '--target' in opts else ''
        if '--test' in opts:
            # (`test` has no --emit-ll: its IR is caught by a stand-in
            # clang, at this machine's target alone (`test` refuses
            # klausscpu-linux, and bare metal finds its clang by
            # directory). The SH6c review's MINOR 2.)
            if t == 'x86_64-linux':
                jobs += [(p, opts + ['-g']), (p, opts + ['--checked'])]
            continue
        jobs.append((p, opts + ['-g']))
        if t in ('x86_64-linux', 'klausscpu-linux') and '--lib' not in opts:
            jobs.append((p, opts + ['--checked']))
            if hosted % GC_EVERY == 0:
                jobs.append((p, opts + ['-g', '--checked']))
            hosted += 1
    tmp = tmpdir(a, 'testir')

    def one(j):
        p, opts = j
        if '--test' in opts:
            both(a, rep, f'{p} test {" ".join(opts)}', lambda k: named(a, k, test_ir(k, p, opts, tmp)))
            return
        both(a, rep, f'{p} {" ".join(opts)}', lambda k: named(a, k, run([k, 'build', '--emit-ll', '-o', '-'] + opts + [os.path.basename(p)], os.path.dirname(p))))
    pool(a, jobs, one)
    if shutil.which('lldb'):
        tmp = tmpdir(a, 'lldb')
        dbg = os.path.join(REPO, 'tests/debug')
        for e in sorted(os.listdir(dbg)):
            p = os.path.join(dbg, e, 'main.kl') if os.path.isdir(os.path.join(dbg, e)) else os.path.join(dbg, e)
            if p.endswith('.kl') and os.path.exists(p) and e not in LLDB_SKIP:
                both(a, rep, f'lldb {os.path.relpath(p, REPO)}', lambda k: named(a, k, lldb(k, p, tmp)))
    return rep.done()


def test_ir(k, p, opts, tmp):
    """`k test` of p with opts (less `--test`): (status, the caught IR,
    stderr). `test` has no --emit-ll, so a stand-in clang (KLC_CLANG) keeps
    the prog.ll it is given and fails (stages.py's catcher)."""
    catcher = os.path.join(tmp, 'catch-clang.sh')
    if not os.path.exists(catcher):
        c = catcher + f'.{os.getpid()}.{threading.get_ident()}'
        with open(c, 'w') as f:
            f.write('#!/bin/sh\nfor x in "$@"; do case "$x" in */prog.ll) cp "$x" "$KLK_CATCH_LL";; esac; done\nexit 1\n')
        os.chmod(c, 0o755)
        os.replace(c, catcher)
    fd, out = tempfile.mkstemp(dir=tmp, suffix='.ll')
    os.close(fd)
    try:
        st, _, err = mask_times(run([k, 'test', os.path.basename(p)] + [o for o in opts if o != '--test'], os.path.dirname(p),
                                    env=env_of({'KLC_CLANG': catcher, 'KLK_CATCH_LL': out})))
        return st, open(out, 'rb').read(), err
    finally:
        os.unlink(out)


# (tests/debug/every: timer handlers run while lldb steps main, so where a
# `next` ends varies; its -g IR is compared.)
LLDB_SKIP = {'every'}


def lldb(k, p, tmp):
    exe = os.path.join(tmp, 'prog')
    b = run([k, 'build', '-g', '--target', 'x86_64-linux', '-o', exe, os.path.basename(p)], os.path.dirname(p))
    if b[0] != 0:
        return mask_times(b)
    # (The process' exit lines and "location added to breakpoint" dropped:
    # lldb prints them when it sees the event, at a varying place.)
    # (`kl.main`, one location: `b main` finds the C main too, and lldb
    # numbered the two locations in either order under load. `kill`: else
    # lldb waits a minute at its end.)
    cmds = ['b kl.main', 'run', 'bt 3', 'frame variable', 'next', 'next', 'frame variable', 'bt 3', 'kill']
    # (No symbol server: libc's frames read the same whatever the network
    # does, and a run takes seconds, not minutes.)
    r = run(['lldb', '--batch', '--no-lldbinit', '-O', 'settings set symbols.enable-external-lookup false'] + sum((['-o', c] for c in cmds), []) + [exe], tmp,
            env=env_of({'DEBUGINFOD_URLS': ''}), timeout=300)
    f = lambda x: re.sub(rb'0x[0-9a-f]+', b'0xX', re.sub(rb'[Pp]rocess \d+', b'process P', x))
    # (A variable not yet set shows what the stack held, which varies: the
    # numbers in `frame variable`'s output are masked, the names, types
    # and shapes kept; the -g IR, compared whole above, holds the values'
    # locations.)
    lines = [ln for ln in f(r[1]).split(b'\n') if not re.match(rb'\s*(process P (exited|stopped|launched|resuming)|\d+ locations? added to breakpoint)', ln, re.I)]
    # (Nor the stop reason: a `next` that lands on the breakpoint's line is
    # reported as the step's end or as the breakpoint, either way.)
    lines = [re.sub(rb'stop reason = .*', b'stop reason = R', ln) for ln in lines]
    out, fv = [], False
    for ln in lines:
        if ln.startswith(b'(lldb) '):
            fv = ln.startswith(b'(lldb) frame variable')
        elif fv:
            ln = re.sub(rb'-?\b\d+\b', b'N', ln)
        out.append(ln)
    lines = out
    return (r[0], b'\n'.join(lines), b'')


def form_gen_board(a):
    rep = Report('gen-board', a)
    tmp = tmpdir(a, 'gen-board')
    mmio = open(MMIO_MAP, 'rb').read() if os.path.exists(MMIO_MAP) else b''
    ov = open(os.path.join(REPO, 'lib/board.overrides'), 'rb').read()
    cases = [('real', mmio, ov), ('empty map', b'', ov), ('empty overrides', mmio, b'')]
    rng = random.Random(MUT_SEED)
    for k in range(BOARD_MUT_COUNT):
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
                tgt[i] = mutate(rng, tgt[i])
        cases.append((f'mut{k}', b'\n'.join(lines_m), b'\n'.join(lines_o)))

    def one(c):
        name, m, o = c
        d = os.path.join(tmp, name.replace(' ', '_'))
        os.makedirs(d, exist_ok=True)
        open(os.path.join(d, 'MMIO_MAP.md'), 'wb').write(m)
        open(os.path.join(d, 'board.overrides'), 'wb').write(o)
        both(a, rep, name, lambda k: run([k, 'gen-board', 'MMIO_MAP.md', 'board.overrides'], d))
    pool(a, cases, one)
    for args in ([], ['MMIO_MAP.md'], ['missing.md', 'board.overrides'], ['MMIO_MAP.md', 'missing'], ['MMIO_MAP.md', 'board.overrides', 'extra'], ['--frob']):
        d = os.path.join(tmp, 'real')
        both(a, rep, f'usage {args}', lambda k: run([k, 'gen-board'] + args, d))
    return rep.done()


# ---- cli ---------------------------------------------------------------------------------

HELLO = 'fn main() {\n    print("hello");\n}\n'
TESTS = 'fn add(a: i64, b: i64) -> i64 { a + b }\ntest fn adds() { assert(add(1, 2) == 3); }\ntest fn also() { assert(true); }\n'


# The options whose value klc's option loop takes (main.kl `is_tool` skips it).
DOC_VALUE_OPTS = ['--filter', '--timeout', '-o', '--target', '--mmio', '-l']


def is_doc_test(args):
    """Is it `test --doc` (klc-tools'), as main.kl `is_tool` reads it?"""
    i = 1
    while i < len(args):
        if args[i] == '--':
            return False
        if args[i] == '--doc':
            return True
        if args[i] in DOC_VALUE_OPTS:
            i += 1
        i += 1
    return False


def cli_cases():
    """The generated matrix: (name, args, env)."""
    opts = {
        'build': ['-o', '--target', '--mmio', '--emit-ll', '-g', '-O0', '-O3', '-O9', '--leak-check', '--checked', '--lib', '-l', '-lm', '--frob', '--', 'x.c', 'other.kl'],
        'run': ['-o', '--target', '--mmio', '--emit-ll', '-g', '-O1', '--leak-check', '--checked', '--lib', '-l', '--', '--frob', '--filter'],
        'test': ['--target', '--mmio', '--filter', '--exact', '--timeout', '-g', '-O2', '--leak-check', '--checked', '--lib', '-o', '--emit-ll', '--', '--doc', '--frob'],
        'doc': ['-o', '--private', '--lib', '--fragment', '--source-url', '--frob', '--help'],
        'fmt': ['--check', '--diff', '--stdin', '--frob', '--help', '--'],
        'gen-board': ['--frob'],
    }
    values = {'-o': [None, 'out', '-'], '--target': [None, 'x86_64-linux', 'klausscpu-linux', 'klausscpu-none', 'arm64-linux', ''], '--mmio': [None, 'linux', 'mock', 'none'],
              '-l': [None, 'm', '-x'], '--filter': [None, 'add'], '--timeout': [None, '0', '-1', 'x', '1.5', 'inf', '1e305', '18446744073709551616', '1e19'], '--fragment': [None, '-'], '--source-url': [None, 'https://e.org/']}
    files = {'build': 'hello.kl', 'run': 'hello.kl', 'test': 'tests.kl', 'doc': 'hello.kl', 'fmt': 'hello.kl', 'gen-board': None}
    out = []
    for cmd, os_ in opts.items():
        f = files[cmd]
        for with_file in ([True, False] if f else [False]):
            base = [cmd] + ([f] if with_file else [])
            out.append((' '.join(base), base, {}))
            for o in os_:
                for v in values.get(o, ['']):
                    args = base + [o] + ([] if v is None or (o not in values) else [v])
                    out.append((' '.join(args), args, {}))
        # Pairs of options that refuse each other.
        for o1, o2 in [('--emit-ll', '--lib'), ('--checked', '-g'), ('--lib', '--target'), ('--exact', '--filter')]:
            if o1 in os_ and o2 in os_:
                args = base + [o1, o2] + (['klausscpu-none'] if o2 == '--target' else ['add'] if o2 == '--filter' else [])
                out.append((' '.join(args), args, {}))
    for top in ([], ['help'], ['-h'], ['--help'], ['frob'], ['lsp', '--stdio'], ['dump-ast'], ['dump-hir'], ['dump-ide'], ['dump-ide', '--frob', 'hello.kl'], ['test', '--doc'], ['test', '--doc', '--lib', 'x.kl']):
        out.append((' '.join(top) or '(none)', top, {}))
    # (`--doc` as an option's value: klc's `test`, not `test --doc`; klk's own test then, as
    # main.kl `is_tool` reads it. SH6b's open item, at the sh6b merge into sh6c.)
    for o in DOC_VALUE_OPTS:
        args = ['test', 'tests.kl', o, '--doc']
        out.append((' '.join(args), args, {}))
    for k, vals in [('KLC_HOST', ['x86_64-linux', 'klausscpu-linux', 'arm', '']), ('KLC_CLANG', ['/nonexistent/clang', 'false']), ('KLC_KLAUSSCPU_RUNTIME', ['/nonexistent']), ('KLAUSSCPU_LLVM_BIN', ['/nonexistent'])]:
        for v in vals:
            for args in (['build', 'hello.kl'], ['build', 'hello.kl', '--target', 'klausscpu-none'], ['build', 'hello.kl', '--target', 'klausscpu-linux'], ['run', 'hello.kl'], ['test', 'tests.kl']):
                out.append((f'{k}={v} {" ".join(args)}', args, {k: v}))
    return out


def form_cli(a):
    rep = Report('cli', a)
    tmp = tmpdir(a, 'cli')

    def build(root):
        open(os.path.join(root, 'hello.kl'), 'w').write(HELLO)
        open(os.path.join(root, 'tests.kl'), 'w').write(TESTS)
        open(os.path.join(root, 'other.kl'), 'w').write(HELLO)
        open(os.path.join(root, 'x.c'), 'w').write('int x(void) { return 1; }\n')
    cases = [c for i, c in enumerate(cli_cases()) if i % a.every == 0]
    if a.kind == 'klk':
        # (klk's `klc` and the `klc-tools` beside it (SH6h, the cli form for the tools): every
        # case but the hidden dumps, which are their own forms' and klk's own.)
        cases = [c for c in cases if not (c[1] and c[1][0] in ('dump-ast', 'dump-hir', 'dump-ide'))]
    for name, args, env in cases:
        both(a, rep, name, lambda k: named_all(a, k, mask_times(scenario(k, tmp, build, args, b'', env=env_of(env, tmp), timeout=300))))
    # KF12: arguments that aren't UTF-8 (klc panicked; files read as given, the rest read and
    # shown with U+FFFD), and standard output that can't be written (exit 1, nothing said).
    def build2(root):
        build(root)
        open(os.path.join(root, 'h\udcff.kl'), 'w').write(HELLO)
    for i, (args, sink) in enumerate(kf12_cli_cases()):
        if i % a.every == 0:
            both(a, rep, f'kf12 {ascii(args)} {sink or ""}', lambda k: named_all(a, k, mask_times(scenario(k, tmp, build2, args, b'', env=env_of(None, tmp), timeout=300, sink=sink))))
    return rep.done()


def kf12_cli_cases():
    """KF12's cases of the cli form: (args, sink)."""
    x = 'x86_64-linux'
    out = [(args, None) for args in (
        ['build', 'h\udcff.kl', '--emit-ll', '-o', '-', '--target', x], ['build', 'h\udcff.kl', '--target', x], ['build', 'hello.kl', '--target', x, '-o', 'o\udcff'],
        ['build', 'nope\udcff.kl'], ['build', '--fr\udcff', 'hello.kl'], ['build', 'hello.kl', '--target', 'arm\udcff'], ['build', 'hello.kl', '--mmio', 'x\udcff'],
        ['build', 'hello.kl', '-l\udcff', '--target', x], ['frob\udcff'], ['test', 'tests.kl', '--filter', '\udcff'], ['test', 'tests.kl', '--timeout', '1\udcff'],
        ['test', 'tests.kl', '--', '\udcff'], ['run', 'h\udcff.kl', '--', '\udcff'], ['fmt', '--fr\udcff'], ['doc', '--fr\udcff'], ['gen-board', 'm\udcff', 'o\udcff'],
        # (The KF10 review: a C file and an IR file named with a byte that isn't UTF-8.)
        ['build', 'hello.kl', '--target', x, 'c\udcff.c'], ['build', 'hello.kl', '--target', x, '--emit-ll', '-o', 'no\udcff/x.ll'],
        ['build', 'hello.kl', '--target', x, '--emit-ll', '-o', '.'])]
    for sink in ('full', 'closed'):
        for args in (['--help'], ['help'], ['build', 'hello.kl', '--emit-ll', '-o', '-', '--target', x], ['test', 'tests.kl'], ['test', 'tests.kl', '--filter', 'zzz'],
                     ['run', 'hello.kl'], ['fmt', '--help'], ['doc', '--help']):
            out.append((args, sink))
    # Standard error that can't be written (the KF10 review: klc's `eprintln!` panicked, exit 101):
    # what is said there is lost, the status is the command's usual one.
    for sink in ('err-full', 'err-closed'):
        for args in (['frob\udcff'], ['build', 'nope\udcff.kl'], ['build', '--fr\udcff', 'hello.kl'], ['build', 'hello.kl', '--target', x, '--emit-ll', '-o', '.'],
                     ['test', 'tests.kl', '--timeout', '0'], ['run', 'nope.kl'], ['fmt', '--fr\udcff'], ['doc', '--fr\udcff'], ['gen-board', 'm\udcff', 'o\udcff']):
            out.append((args, sink))
    return out


def named_all(a, k, r):
    """`named` for the cli form: klk's name read as klc's wherever it is
    a word of the output (its usage names it throughout). SH6c."""
    if a.kind != 'klk' or k != a.new or k == a.klc or not isinstance(r, tuple):
        return r
    return tuple(re.sub(rb'\bklk\b', b'klc', x) if isinstance(x, bytes) else x for x in r)


# ---- the language server ------------------------------------------------------------------

def frame(body):
    return b'Content-Length: %d\r\n\r\n' % len(body) + body


def log_bytes(events):
    """A session log (lsp_log.rs's format) of (tag, body) events: '>' or
    '<' a message (a dict or bytes), else the event's line ('p' a batch's
    end, 'target T', 'd', 'eof', 'exit C', '! panic'). The one writer."""
    out = [b'klc-lsp-log 1\n']
    for e in events:
        if e[0] in ('>', '<'):
            b = e[1] if isinstance(e[1], bytes) else json.dumps(e[1], ensure_ascii=False, separators=(',', ':')).encode()
            out.append(e[0].encode() + b' %d\n' % len(b) + b + b'\n')
        else:
            out.append(e[0].encode() + b'\n')
    return b''.join(out)


# The events lsp_log.rs's `read` knows (it refuses any other).
LOG_TAGS = re.compile(r'(p|d|eof|truncated|! panic|exit -?\d+|target \S+|name .*|)$')


def read_log(data):
    """The events of a log: [(tag, body bytes or None)]. As lsp_log.rs's
    `read`, an unknown event, a bad length or a body without its line end
    is refused (ValueError)."""
    ev = []
    nl = data.find(b'\n')
    if nl < 0 or data[:nl] != b'klc-lsp-log 1':
        raise ValueError('not a log')
    i = nl + 1
    while i < len(data):
        nl = data.find(b'\n', i)
        if nl < 0:
            nl = len(data)
        ln = data[i:nl]
        i = nl + 1
        tag, _, rest = ln.partition(b' ')
        if tag in (b'>', b'<'):
            if not rest.isdigit():
                raise ValueError(f'a bad length: {ln[:80]!r}')
            n = int(rest)
            if i + n > len(data) or data[i + n:i + n + 1] not in (b'\n', b''):
                raise ValueError(f'a message runs past its length at byte {i}')
            ev.append((tag.decode(), data[i:i + n]))
            i += n + 1
        else:
            s = ln.decode('utf-8', 'replace')
            if not LOG_TAGS.match(s):
                raise ValueError(f'an unknown event: {s[:80]!r}')
            ev.append((s, None))
    return ev


def split_frames(out, odd=None):
    """The bodies of framed messages, and what follows the last. `odd`, a
    list: each message's header block that isn't klc's own
    (`Content-Length: N`), as (index, header)."""
    msgs, i = [], 0
    while True:
        j = out.find(b'\r\n\r\n', i)
        if j < 0:
            break
        m = re.search(rb'Content-Length: *(\d+)', out[i:j], re.I)
        if not m:
            break
        n = int(m.group(1))
        if odd is not None and out[i:j] != b'Content-Length: %d' % n:
            odd.append((len(msgs), out[i:j]))
        msgs.append(out[j + 4:j + 4 + n])
        i = j + 4 + n
    return msgs, out[i:]


PANIC = re.compile(rb"\n?thread '[^'\n]*'(?: \(\d+\))? panicked at [^\n]*\n(?:[^\n]*\n)*?(?=\n?thread '|note: |$)|note: run with `RUST_BACKTRACE=1`[^\n]*\n")


def norm_stderr(err):
    """A server's stderr, each panic report (its thread, location and
    message: klc's internals, and the blank line Rust's hook writes before
    it) as `<panic>`; the rest as written. (SH6f1's fix-up: the blank line
    went with the report before it, so three panics in one klc process
    read differently from three klk workers' reports.)"""
    return PANIC.sub(lambda m: b'' if m.group(0).startswith(b'note: ') else b'<panic>\n', err)


def norm_version(b):
    return re.sub(rb'("serverInfo":\{"name":"klc","version":")[^"]*(")', rb'\1V\2', b)


# `--mask M,M`: the methods whose answers aren't compared (SH6f1: the
# methods the server's later parts port), each answer `<masked METHOD>` on
# both sides; an answer that is klc's internal error (the fault form's
# -32803) is compared. Empty: every answer is compared.
MASK = set()


def mask_ids(logf):
    """The ids (as JSON) of a log's requests of a masked method."""
    if not MASK:
        return {}
    out = {}
    try:
        ev = read_log(open(logf, 'rb').read())
    except (OSError, ValueError):
        return {}
    for tag, body in ev:
        if tag != '>':
            continue
        try:
            m = json.loads(body)
        except ValueError:
            continue
        if isinstance(m, dict) and m.get('method') in MASK and m.get('id') is not None:
            out[json.dumps(m['id'])] = m['method']
    return out


def masked_tree(t, transcript):
    """Under `--mask`, a library-copy tree's files that the transcript names
    (a masked answer's copies are left out); else the tree."""
    if not MASK:
        return t
    keep = [x for x in t.split('\n') if ' file ' in x and x.split(' ')[0].encode() in transcript]
    return '\n'.join(keep)


def masked(m, ids):
    if not ids:
        return m
    try:
        j = json.loads(m)
    except ValueError:
        return m
    if not isinstance(j, dict) or 'method' in j or json.dumps(j.get('id')) not in ids:
        return m
    if isinstance(j.get('error'), dict) and 'an internal error' in str(j['error'].get('message')):
        return m
    return b'<masked ' + ids[json.dumps(j['id'])].encode() + b'>'


def replay(k, logf, tmp, env=None, read=OUT_READ):
    """(status, the messages sent, the bytes after the last, stderr with
    its panics masked, the header blocks that aren't `Content-Length: N`)."""
    st, out, err = run([k, 'lsp', '--replay', logf], tmp, env=env or env_of(None, tmp), timeout=1800, read=read)
    odd = []
    msgs, rest = split_frames(out, odd)
    ids = mask_ids(logf)
    return st, b'\n'.join(masked(norm_version(m), ids) for m in msgs), rest, norm_stderr(err), odd


def replay_bad(r):
    """A replay that judged nothing: klc can't read the log (2), a timeout,
    no message out."""
    if r[0] in (2, 'timeout'):
        return f'replay status {r[0]}'
    if not r[1]:
        return 'replay sent nothing'
    return None


def session_files(a):
    out = []
    for d in [os.path.join(a.sessions), os.path.join(REPO, 'tests/lsp/sessions')]:
        if os.path.isdir(d):
            for r, _, fs in os.walk(d):
                out += [os.path.join(r, f) for f in sorted(fs) if f.endswith('.log')]
    return sorted(out)


SESSIONS_DIR = os.path.join(REPO, 'tests/lsp/sessions')


def placeholders(xdg):
    """The committed sessions' placeholders and this run's paths: `$SESSIONS`
    (tests/lsp/sessions), `$XDG` (the server's XDG_CACHE_HOME, its library
    copies), `$REPO` (this checkout), in the order they're put back."""
    return [(b'$SESSIONS', SESSIONS_DIR.encode()), (b'$XDG', xdg.encode()), (b'$REPO', REPO.encode())]


def to_paths(b, subs):
    for ph, path in subs:
        b = b.replace(ph, path)
    return b


def to_placeholders(b, subs):
    for ph, path in subs:
        b = b.replace(path, ph)
    return b


def readable(a, rep, files):
    """The sessions a replay can read (and of this checkout); each other a
    harness failure (B1: a log klc can't read judges nothing)."""
    out = []
    for f in files:
        try:
            instantiate(f, tmpdir(a, 'check'))
            out.append(f)
        except (ValueError, OSError) as e:
            rep.n += 1
            rep.failed(os.path.relpath(f, HOME), f'the session can\'t be read: {e}')
    return out


def instantiate(logf, tmp, xdg=None):
    """A committed session with its placeholders made this run's paths
    (`$XDG`: `xdg`, default TMP/xdg, as env_of gives the server), inside
    each message, lengths recomputed; a generated session must be of this
    checkout."""
    data = open(logf, 'rb').read()
    ev = read_log(data)
    gen = [t for t, _ in ev if t.startswith('name repo ')]
    if gen and gen[0] != 'name repo ' + REPO:
        raise ValueError(f'{logf}: a session of another checkout ({gen[0][10:]}): run `sh6.py sessions`')
    if b'$' not in data:
        return logf
    subs = placeholders(xdg or os.path.join(tmp, 'xdg'))
    out = [(t, to_paths(b, subs)) if t == '>' else (t,) for t, b in ev if t != '<']
    f = os.path.join(tmp, 'inst-' + digest((logf + (xdg or '')).encode()) + '.log')
    open(f, 'wb').write(log_bytes(out))
    return f


def form_lsp(a):
    rep = Report('lsp', a)
    tmp = tmpdir(a, 'lsp')
    files = readable(a, rep, [f for i, f in enumerate(session_files(a)) if i % a.every == 0])
    if not files:
        rep.differ('sessions', f'no sessions (run `sh6.py sessions`, or see {a.sessions})')

    def one(f):
        # A fresh library-copy directory for each side, at one path, its
        # tree compared (m1).
        xdg = os.path.join(tmp, 'xdg-' + digest(f.encode()))
        lf = instantiate(f, tmp, xdg)

        def go(k):
            fresh(xdg)
            r = replay(k, lf, tmp, env_of({'XDG_CACHE_HOME': xdg}))
            return r + (masked_tree(tree(xdg), r[1]),)
        r, _ = both(a, rep, os.path.relpath(f, HOME), go, replay_bad)
        shutil.rmtree(xdg, ignore_errors=True)
        if b'<panic>' in r[3]:
            rep.count('klc-panic sessions')
    pool(a, files, one)
    return rep.done()


# A live session's bounds: the bytes the server may send, and the time the
# whole session may take (a server that floods or never answers is a
# DIFF, not the harness' memory: review M2).
LIVE_MAX = 64 << 20
LIVE_DEADLINE = 1800


def write_all(fd, data, deadline):
    """Write to a non-blocking pipe until `deadline`: False if it couldn't
    (the reader gone, or not reading)."""
    while data:
        left = deadline - time.time()
        if left <= 0:
            return False
        _, w, _ = select.select([], [fd], [], left)
        if not w:
            return False
        try:
            data = data[os.write(fd, data[:1 << 16]):]
        except BlockingIOError:
            continue
        except OSError:
            return False
    return True


class Live:
    """A live `klc lsp`, driven in lockstep. Its process group is killed at
    the end (a supervisor's worker too); stderr goes to a bounded file."""

    def __init__(self, k, tmp, env):
        os.makedirs(OUT_DIR, exist_ok=True)
        # (klk finds lib/ and the runtime through KLK_LIB, as main() sets it: here too, for
        # live_one and live_groups called from outside main(), the SH6g review's NIT 1. klc
        # ignores it.)
        env = dict(os.environ if env is None else env)
        env.setdefault('KLK_LIB', os.path.join(REPO, 'lib'))
        self.err = tempfile.TemporaryFile(dir=OUT_DIR)
        self.p = subprocess.Popen([k, 'lsp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.err, cwd=tmp, env=env,
                                  preexec_fn=limit_out, start_new_session=True)
        self.buf = b''
        self.n = 0
        self.total = 0
        self.msgs = 0
        self.odd = []
        self.deadline = time.time() + LIVE_DEADLINE
        self.ids = {}
        os.set_blocking(self.p.stdin.fileno(), False)

    def kill(self):
        try:
            os.killpg(self.p.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass

    def send(self, body):
        return write_all(self.p.stdin.fileno(), frame(body), self.deadline)

    def read(self, timeout=300):
        """One message's body; None at the end of the output; 'timeout' (this
        read's or the session's), 'overflow' (LIVE_MAX bytes), 'badheader'
        (no Content-Length, or 64 KiB without a header's end)."""
        end = min(time.time() + timeout, self.deadline)
        fd = self.p.stdout.fileno()
        while True:
            j = self.buf.find(b'\r\n\r\n')
            if j >= 0:
                m = re.search(rb'Content-Length: *(\d+)', self.buf[:j], re.I)
                if not m:
                    return 'badheader'
                n = int(m.group(1))
                if j + 4 + n > LIVE_MAX:
                    return 'overflow'
                if len(self.buf) >= j + 4 + n:
                    if self.buf[:j] != b'Content-Length: %d' % n:
                        self.odd.append((self.msgs, self.buf[:j]))
                    self.msgs += 1
                    body = self.buf[j + 4:j + 4 + n]
                    self.buf = self.buf[j + 4 + n:]
                    return body
            elif len(self.buf) > 65536:
                return 'badheader'
            if self.total > LIVE_MAX:
                return 'overflow'
            left = end - time.time()
            if left <= 0:
                return 'timeout'
            r, _, _ = select.select([fd], [], [], left)
            if not r:
                return 'timeout'
            chunk = os.read(fd, 1 << 16)
            if not chunk:
                return None
            self.total += len(chunk)
            self.buf += chunk

    def sync(self, out):
        """Two sync requests (an unknown method: -32601 in both servers):
        everything the server sends before the second's answer, but for the
        first's answer (a batch may take it before or after a publish)."""
        self.n += 1
        ids = [f'kl-sync-{self.n}a', f'kl-sync-{self.n}b']
        for sid in ids:
            if not self.send(json.dumps({'jsonrpc': '2.0', 'id': sid, 'method': 'kl/sync'}).encode()):
                out.append(b'<unsent>')
                return False
            while True:
                m = self.read()
                if m is None or isinstance(m, str):
                    out.append(f'<{m or "eof"}>'.encode())
                    if m:
                        self.kill()
                    return False
                if b'"id":"%s"' % sid.encode() in m:
                    break
                out.append(masked(norm_version(m), self.ids))
        return True

    def finish(self, out, close=True):
        """Read to the end; (status, stderr masked, odd headers)."""
        if close:
            try:
                self.p.stdin.close()
            except OSError:
                pass
        while True:
            m = self.read(120)
            if m is None:
                break
            if isinstance(m, str):
                out.append(f'<{m}>'.encode())
                self.kill()
                break
            out.append(masked(norm_version(m), self.ids))
        try:
            st = self.p.wait(max(1, min(60, self.deadline - time.time())))
        except subprocess.TimeoutExpired:
            self.kill()
            self.p.wait()
            st = 'timeout'
        # (What the group left running: a worker.)
        self.kill()
        self.p.stdout.close()
        err = norm_stderr(read_out(self.err))
        self.err.close()
        return st, err, self.odd


def live(k, logf, tmp, env):
    """A session's messages through a live server in lockstep: the
    transcript (each step's messages), the exit status, whether it ran to
    its end, stderr (panics masked) and the odd headers."""
    ev = read_log(open(logf, 'rb').read())
    s = Live(k, tmp, env)
    s.ids = mask_ids(logf)
    out = []
    ok = True
    for tag, body in ev:
        if tag != '>':
            continue
        out.append(b'== ' + (re.search(rb'"method":"([^"]*)"', body) or re.search(b'()', b'')).group(1))
        if not s.send(body):
            out.append(b'<unsent>')
            ok = False
            break
        if b'"method":"exit"' in body:
            break
        if not s.sync(out):
            ok = False
            break
    st, err, odd = s.finish(out, True)
    return st, b'\n'.join(out), ok, err, odd


def live_bad(r):
    """A live session that judged nothing, or not to its end: a timeout,
    the server's output past LIVE_MAX or unframed, its end before exit."""
    if r[0] == 'timeout':
        return 'the server timed out'
    for m in (b'<timeout>', b'<overflow>', b'<badheader>', b'<eof>', b'<unsent>'):
        if m in r[1]:
            return f'the session ended with {m.decode()}'
    return None


def live_one(k, f, tmp, extra, key):
    """One live session of the committed or generated session `f`, with a
    fresh library-copy directory (TMP/xdg-KEY): live's result, its
    transcript with that directory as `$XDG`, and the directory's tree."""
    xdg = os.path.join(tmp, 'xdg-' + digest(key.encode()))
    lf = instantiate(f, tmp, xdg)
    fresh(xdg)
    e = dict(extra)
    e['XDG_CACHE_HOME'] = xdg
    r = live(k, lf, tmp, env_of(e))
    r = (r[0], r[1].replace(xdg.encode(), b'$XDG')) + r[2:]
    r = r + (masked_tree(tree(xdg), r[1]),)
    shutil.rmtree(xdg, ignore_errors=True)
    return r


def live_xdg(a, rep, what, f, tmp, extra, bad=live_bad, var_new=None):
    """A live session on each side, each with a fresh library-copy
    directory at one path, its tree compared (m1). `var_new`: the
    environment's names for the new side under `--kind klk`."""
    def go(k):
        e = dict(extra)
        if var_new and k == a.new and a.kind == 'klk':
            e = {var_new.get(x, x): v for x, v in e.items()}
        return live_one(k, f, tmp, e, f + what)
    return both(a, rep, what, go, bad)


def form_lsp_live(a):
    rep = Report('lsp-live', a)
    tmp = tmpdir(a, 'lsp-live')
    files = readable(a, rep, [f for i, f in enumerate(session_files(a)) if i % (10 * a.every) == 0])

    def one(f):
        live_xdg(a, rep, os.path.relpath(f, HOME), f, tmp, {})
    pool(a, files, one)
    return rep.done()


# The fault specs (lsp_log.rs): analysis deaths (the Nth document
# analysis), request deaths before the handler, deaths while the answer is
# written (`write:`, a large one: completion, semantic tokens), two on one
# input. Each must fire in every session it runs on (the reference's
# transcript differs from the session's without a fault), or the job is a
# harness failure.
FAULTS = ['analysis:1', 'analysis:2', 'analysis:1,analysis:2', 'request:textDocument/hover', 'request:textDocument/completion',
          'request:textDocument/documentSymbol', 'request:textDocument/references:2', 'write:textDocument/semanticTokens/full',
          'write:textDocument/completion:2', 'request:textDocument/rename', 'analysis:3,request:textDocument/hover:2']


def form_fault(a):
    rep = Report('fault', a)
    tmp = tmpdir(a, 'fault')
    files = [f for f in session_files(a) if '/gen/' in f]
    files = readable(a, rep, [f for i, f in enumerate(files) if i % max(1, len(files) // 12) == 0][:12])
    # (Each session's own late and two-death specs, and the fixtures': the review's MAJOR 2.)
    sessions = fault_sessions(a, rep, tmp, files, True)
    gen = set(os.path.relpath(f, HOME) for f in files)
    src = {os.path.relpath(f, HOME): f for f in files}
    base = dict(zip([x[0] for x in sessions], pool(a, sessions, lambda x: live_one(a.klc, src.get(x[0], x[2]), tmp, {}, x[0] + ' base'))))
    for x in sessions:
        why = live_bad(base[x[0]])
        if why:
            rep.failed(f'{x[0]} without a fault', why)
    jobs = [(x, spec) for x in sessions for spec in list(dict.fromkeys((FAULTS if x[0] in gen else []) + x[3]))]

    def one(j):
        x, spec = j
        what = f'{x[0]} {spec}'
        if klk_only(spec):
            # (klk's own fault: klc's transcript without it is the reference; the new side's
            # report shows that it fired.)
            if a.kind != 'klk':
                return
            rep.n += 1
            r = base[x[0]]
            n = live_one(a.new, src.get(x[0], x[2]), tmp, {'KLK_LSP_FAULT': spec}, what)
            if b'<panic>' not in n[3]:
                rep.failed(what, 'klk\'s own fault never fired (no report in its stderr)')
            n = n[:3] + (n[3].replace(b'<panic>\n', b''),) + n[4:]
            if r != n:
                rep.differ(what, first_difference(r, n), r, n)
            rep.count('klk-only faults')
            return
        r, _ = live_xdg(a, rep, what, src.get(x[0], x[2]), tmp, {'KLC_LSP_FAULT': spec}, var_new={'KLC_LSP_FAULT': 'KLK_LSP_FAULT'})
        # (Fired: klc's panic report. A module's own failed analysis can leave the transcript
        # as it was: its program's analysis gives its diagnostics.)
        if b'<panic>' not in r[3]:
            rep.failed(what, 'the fault never fired (no panic in klc\'s stderr)')
        if r[1] == base[x[0]][1]:
            rep.count('faults the transcript doesn\'t show')
        if b'internal error' in r[1]:
            rep.count('transcripts with an internal error')
    pool(a, jobs, one)
    return rep.done()


def form_batch(a):
    """Multi-message batches (the review's MAJOR 2): each session's messages
    in groups written at once (regroup: one batch each), through the live
    server, judged against klc's `--replay` of the same groups with a
    publish after each (deterministic, unlike klc's live reader thread),
    without a fault and under each of the session's fault specs."""
    rep = Report('batch', a)
    tmp = tmpdir(a, 'batch')
    files = [f for f in session_files(a) if '/gen/' in f]
    files = readable(a, rep, [f for i, f in enumerate(files) if i % max(1, len(files) // 8) == 3][:8])
    sessions = fault_sessions(a, rep, tmp, files, False)

    def side(x, spec, reference):
        name, groups, lf, _ = x
        xdg = os.path.join(tmp, 'xdg-' + digest((name + spec + str(reference)).encode()))
        fresh(xdg)
        e = {'XDG_CACHE_HOME': xdg}
        if spec:
            e['KLK_LSP_FAULT' if (not reference and a.kind == 'klk') else 'KLC_LSP_FAULT'] = spec
        if reference:
            r = replay_groups(a.klc, lf, groups, tmp, env_of(e))
        else:
            r = live_groups(a.new, groups, tmp, env_of(e))
        shutil.rmtree(xdg, ignore_errors=True)
        return (r[0], r[1].replace(xdg.encode(), b'$XDG'), r[2])
    base = dict(zip([x[0] for x in sessions], pool(a, sessions, lambda x: side(x, '', True))))
    jobs = [(x, spec) for x in sessions for spec in [''] + x[3]]

    def one(j):
        x, spec = j
        what = f'{x[0]} [{spec}]'
        own = bool(spec) and klk_only(spec)
        if own and a.kind != 'klk':
            return
        rep.n += 1
        r = base[x[0]] if own else side(x, spec, True)
        if r[0] in (2, 'timeout') or not r[1]:
            rep.failed(what, f'the replay judged nothing (status {r[0]})')
        elif spec and not own and b'<panic>' not in r[2]:
            rep.failed(what, 'the fault never fired (no panic in klc\'s stderr)')
        n = side(x, spec, False)
        if own:
            # (klk's own fault: klc's replay without it is the reference; the report shows that
            # it fired.)
            if b'<panic>' not in n[2]:
                rep.failed(what, 'klk\'s own fault never fired (no report in its stderr)')
            n = n[:2] + (n[2].replace(b'<panic>\n', b''),)
            rep.count('klk-only faults')
        elif spec and any(KLK_ONLY.match(x) for x in spec.split(',')):
            # (A klc fault with klk's own, probe_specs' `probe:N,answered:...`: klc ignores the
            # klk-only part, so klk reports one panic more for each that fires.)
            k = sum(1 for x in spec.split(',') if KLK_ONLY.match(x))
            if n[2].count(b'<panic>') != r[2].count(b'<panic>') + k:
                rep.failed(what, f'klk\'s own faults didn\'t fire as given (panics: klc {r[2].count(b"<panic>")}, klk {n[2].count(b"<panic>")})')
            r = r[:2] + (r[2].replace(b'<panic>\n', b''),)
            n = n[:2] + (n[2].replace(b'<panic>\n', b''),)
            rep.count('mixed faults')
        if r != n:
            rep.differ(what, first_difference(r, n), r, n)
        if b'internal error' in r[1]:
            rep.count('transcripts with an internal error')
    pool(a, jobs, one)
    return rep.done()


# ---- the supervisor's targeted sessions, late and two-death faults, batches (SH6f1's review
# fix-up: the review's MAJOR 2) ------------------------------------------------------------------

def fx_req(st, method, params):
    st[0] += 1
    return {'jsonrpc': '2.0', 'id': st[0], 'method': method, 'params': params}


def fx_note(method, params):
    return {'jsonrpc': '2.0', 'method': method, 'params': params}


def fx_rng(l0, c0, l1, c1):
    return {'start': {'line': l0, 'character': c0}, 'end': {'line': l1, 'character': c1}}


def fx_open(uri, text, version=1):
    return fx_note('textDocument/didOpen', {'textDocument': {'uri': uri, 'languageId': 'kl', 'version': version, 'text': text}})


def fx_change(uri, v, *chs):
    return fx_note('textDocument/didChange', {'textDocument': {'uri': uri, 'version': v}, 'contentChanges': list(chs)})


def fx_td(uri):
    return {'textDocument': {'uri': uri}}


# The mark of klc's and klk's `crash:` fault in the crash fixtures' documents.
CRASH_MARK = 'CRASHME'
CRASH_MOD = 'CRASHMOD'


def lsp_fixtures(tmp):
    """The supervisor's targeted sessions: name -> its groups of messages (a
    group: what is written at once, one batch). The SH6f1 review's drive.py
    sessions (mature, two, poison2, batch, nluri) and the fix-up's crash
    sessions (a document the checker really crashes on: klc's and klk's
    `crash:MARK`). Their files are written in TMP/fx/p."""
    p = os.path.join(tmp, 'fx', 'p')
    os.makedirs(p, exist_ok=True)

    def u(name):
        return 'file://' + os.path.join(p, name)
    m_text = 'pub fn twice(x: i64) -> i64 {\n    x * 2\n}\n\npub let NAME: str = "é\U0001F600x";\n'
    main_text = 'use m;\n\nfn main() {\n    let a = m.twice(3);\n    print(a);\n    let b = unknown_thing;\n}\n'
    crlf_text = 'fn helper( x : i64 ) -> i64 {\r\n    let   s = "\U0001F600\U0001F600";\r\n    x+1\r\n}\r\n'
    open(os.path.join(p, 'm.kl'), 'w').write(m_text)
    open(os.path.join(p, 'main.kl'), 'w').write(main_text)
    out = {}
    st = [0]
    MAIN, M, C = u('main.kl'), u('m.kl'), u('crlf.kl')
    R = lambda m, q: fx_req(st, m, q)  # noqa: E731
    # The review's mature session: many and varied state changes before the later requests.
    ms = [R('initialize', {'capabilities': {}, 'initializationOptions': {'target': 'x86_64-linux'}}),
          fx_note('initialized', {}), fx_open(MAIN, main_text), fx_open(M, m_text), fx_open(C, crlf_text),
          R('textDocument/documentSymbol', fx_td(M)),
          fx_change(M, 2, {'range': fx_rng(4, 23, 4, 23), 'text': 'A'}),
          fx_change(M, 3, {'range': fx_rng(4, 25, 4, 25), 'text': '\U0001F680'}),
          R('textDocument/documentSymbol', fx_td(M)),
          fx_change(MAIN, 2, {'range': fx_rng(5, 400, 5, 900), 'text': ' // tail'}),
          fx_change(MAIN, 3, {'range': fx_rng(99, 0, 120, 3), 'text': '\nfn extra() {}\n'}),
          fx_change(MAIN, 4, {'range': fx_rng(3, 12, 3, 8), 'text': 'q'}),
          fx_change(MAIN, 5, {'range': fx_rng(0, 0, 0, 0), 'text': ''}),
          R('textDocument/formatting', fx_td(MAIN)),
          R('textDocument/hover', {**fx_td(MAIN), 'position': {'line': 3, 'character': 10}}),
          fx_change(C, 2, {'range': fx_rng(0, 40, 0, 40), 'text': 'Z'}, {'range': fx_rng(1, 13, 1, 15), 'text': ''},
                    {'range': fx_rng(2, 0, 3, 0), 'text': '    x + 2\r\n'}),
          R('textDocument/formatting', fx_td(C)),
          R('textDocument/documentSymbol', fx_td(C)),
          fx_change(MAIN, 6, {'text': main_text.replace('unknown_thing', 'other_unknown')}),
          fx_change(MAIN, 7, {'range': fx_rng(5, 12, 5, 25), 'text': 'mistyped_name'}),
          R('textDocument/documentSymbol', fx_td(MAIN)),
          fx_note('textDocument/didClose', fx_td(M)),
          R('textDocument/hover', {**fx_td(MAIN), 'position': {'line': 3, 'character': 14}}),
          fx_open(M, 'pub fn twice(x: i64) -> i64 {\n    x * 3 + zzz\n}\n', 9),
          fx_change(M, 10, {'range': fx_rng(1, 12, 1, 15), 'text': 'yyy'}),
          fx_note('workspace/didChangeConfiguration', {'settings': {'kl': {'target': 'klausscpu-linux'}}}),
          R('textDocument/documentSymbol', fx_td(M)),
          fx_note('textDocument/didSave', fx_td(MAIN)),
          R('textDocument/rangeFormatting', {**fx_td(C), 'range': fx_rng(0, 0, 1, 0)}),
          fx_change(C, 3, {'range': fx_rng(1, 0, 1, 2), 'text': ''}),
          fx_note('workspace/didChangeConfiguration', {'settings': {'target': 'x86_64-linux'}}),
          R('textDocument/documentSymbol', fx_td(MAIN)),
          R('textDocument/hover', {**fx_td(M), 'position': {'line': 0, 'character': 8}}),
          R('textDocument/formatting', fx_td(M)),
          R('shutdown', None), fx_note('exit', None)]
    out['mature'] = [[m] for m in ms]
    # Three programs opened one after another (the review's two.json: two deaths in one
    # publish, the first failed analysis cached).
    st[0] = 0
    A, B, Cc = u('a.kl'), u('b.kl'), u('c.kl')
    ms = [R('initialize', {'capabilities': {}}), fx_open(A, 'fn main() {\n    let x = nope_a;\n}\n'),
          fx_open(B, 'fn main() {\n    let y = nope_b;\n}\n'), fx_open(Cc, 'fn main() {\n    let z = nope_c;\n}\n'),
          R('shutdown', None), fx_note('exit', None)]
    out['two'] = [[m] for m in ms]
    # poison2.json: an analysis death, then a request death with no analysis under way, then a
    # didSave republishing the failed analysis.
    st[0] = 0
    ms = [R('initialize', {'capabilities': {}}), fx_open(A, 'fn main() {\n    let x = nope_a;\n}\n'),
          fx_open(B, 'fn main() {\n    let y = nope_b;\n}\n'), R('textDocument/documentSymbol', fx_td(B)),
          fx_note('textDocument/didSave', fx_td(A)), R('shutdown', None), fx_note('exit', None)]
    out['poison2'] = [[m] for m in ms]
    # nluri.json: a URI with a line end (the control lines' quoting).
    st[0] = 0
    W = u('w.kl') + '\nX'
    ms = [R('initialize', {'capabilities': {}}), fx_open(W, 'fn main() {\n    let q = nope;\n}\n'), fx_open(A, 'fn main() {\n}\n'),
          R('textDocument/documentSymbol', fx_td(A)), R('textDocument/documentSymbol', fx_td(A)), R('shutdown', None), fx_note('exit', None)]
    out['nluri'] = [[m] for m in ms]
    # The review's batch.json: six-message batches.
    st[0] = 0
    g = [[R('initialize', {'capabilities': {}})],
         [fx_note('initialized', {}), fx_open(A, 'fn main() {\n    let x =  nope_a;\n}\nfn g() -> i64 { 1 }\n'), fx_open(B, 'fn main() {\n    let y = nope_b;\n}\n')],
         [fx_change(A, 2, {'range': fx_rng(1, 13, 1, 14), 'text': ''}), R('textDocument/hover', {**fx_td(A), 'position': {'line': 1, 'character': 9}}),
          fx_change(A, 3, {'range': fx_rng(3, 3, 3, 4), 'text': 'h'}), R('textDocument/documentSymbol', fx_td(A)), R('textDocument/formatting', fx_td(A)),
          R('textDocument/documentSymbol', fx_td(B))],
         [fx_change(B, 2, {'text': 'fn main() {\n    let w = other_b;\n}\nfn k() {}\n'}), R('textDocument/documentSymbol', fx_td(B)),
          R('textDocument/hover', {**fx_td(A), 'position': {'line': 0, 'character': 3}}),
          fx_note('textDocument/didClose', fx_td(A)), R('textDocument/documentSymbol', fx_td(A)), R('textDocument/documentSymbol', fx_td(B))],
         [R('shutdown', None)], [fx_note('exit', None)]]
    out['batch'] = g
    # A document the checker really crashes on (CRASH_MARK), edited many times (each edit
    # analyses it again: klc fails each analysis and goes on), with a program and its module
    # (the module CRASH_MOD's), requests on all of them, the mark taken out and put back, a
    # close and reopen.
    st[0] = 0
    X, P, Q = u('x.kl'), u('prog.kl'), u('q.kl')
    x_text = '// ' + CRASH_MARK + '\nfn main() {\n    let v = nope_x;\n}\n'
    q_text = '// ' + CRASH_MOD + '\npub fn three() -> i64 {\n    3 + bad_q\n}\n'
    p_text = 'use q;\n\nfn main() {\n    print(q.three());\n    let w = nope_p;\n}\n'
    open(os.path.join(p, 'q.kl'), 'w').write(q_text)
    g = [[R('initialize', {'capabilities': {}})], [fx_note('initialized', {})],
         [fx_open(X, x_text)], [fx_open(P, p_text)], [fx_open(Q, q_text)],
         [R('textDocument/documentSymbol', fx_td(X))]]
    for i in range(9):
        g.append([fx_change(X, 2 + i, {'range': fx_rng(2, 12, 2, 12), 'text': 'z'})])
    g += [[R('textDocument/documentSymbol', fx_td(X)), R('textDocument/formatting', fx_td(X))],
          [fx_change(P, 2, {'range': fx_rng(4, 12, 4, 16), 'text': 'nada'}), R('textDocument/documentSymbol', fx_td(P))],
          [R('textDocument/hover', {**fx_td(Q), 'position': {'line': 1, 'character': 8}})],
          [fx_change(X, 20, {'range': fx_rng(0, 3, 0, 3 + len(CRASH_MARK)), 'text': 'fine'})],
          [R('textDocument/documentSymbol', fx_td(X))],
          [fx_change(X, 21, {'range': fx_rng(0, 3, 0, 7), 'text': CRASH_MARK})],
          [fx_change(Q, 2, {'range': fx_rng(2, 8, 2, 13), 'text': 'worse'}), R('textDocument/documentSymbol', fx_td(Q)), R('textDocument/documentSymbol', fx_td(X))],
          [fx_note('textDocument/didClose', fx_td(X))], [R('textDocument/documentSymbol', fx_td(P))],
          [fx_open(X, x_text, 30), R('textDocument/documentSymbol', fx_td(X))],
          [fx_note('textDocument/didSave', fx_td(Q))],
          [R('shutdown', None)], [fx_note('exit', None)]]
    out['crash'] = g
    return out


# Each fixture's own fault specs (besides the late ones every session gets): the review's
# reproductions, and the crash sessions.
FIXTURE_FAULTS = {
    'two': ['analysis:4,analysis:5', 'analysis:2,analysis:3', 'analysis:4,analysis:6', 'analysis:2,analysis:3,analysis:4'],
    'poison2': ['analysis:2', 'analysis:2,request:textDocument/documentSymbol'],
    'mature': ['analysis:10,analysis:11', 'request:shutdown', 'request:initialize', 'analysis:3,analysis:30', 'analysis:20,request:textDocument/formatting:3'],
    'nluri': ['request:textDocument/documentSymbol', 'request:textDocument/documentSymbol:2'],
    'batch': ['analysis:4,analysis:5', 'analysis:3,request:textDocument/documentSymbol:2'],
    'crash': ['crash:' + CRASH_MARK, 'crash:' + CRASH_MOD, f'crash:{CRASH_MARK},crash:{CRASH_MOD}', f'crash:{CRASH_MARK},analysis:3',
              f'crash:{CRASH_MARK},analysis:9', f'crash:{CRASH_MARK},request:textDocument/documentSymbol:2',
              f'crash:{CRASH_MARK},write:textDocument/documentSymbol:4', f'crash:{CRASH_MOD},request:textDocument/hover'],
}


def groups_log(groups, lockstep):
    """A log of `groups`' messages for `--replay`: a batch's end after each
    message (`lockstep`, as the lockstep forms' batches) or each group."""
    ev = []
    for g in groups:
        for m in g:
            ev.append(('>', m))
            if lockstep and m.get('method') != 'exit':
                ev.append(('p',))
        if not lockstep and not any(m.get('method') == 'exit' for m in g):
            ev.append(('p',))
    return log_bytes(ev)


def log_groups(logf):
    """A session log's messages, each a group of its own (the lockstep
    forms' batches)."""
    out = []
    for tag, body in read_log(open(logf, 'rb').read()):
        if tag == '>':
            try:
                out.append([json.loads(body)])
            except ValueError:
                return None
    return out


def regroup(groups, most=6, size=4000):
    """The messages of `groups` in groups of at most `most` messages whose
    frames are at most `size` bytes (under PIPE_BUF, so one write gives the
    server the whole group at once), `exit` alone."""
    out, cur, n = [], [], 0
    for m in (m for g in groups for m in g):
        b = len(frame(json.dumps(m, ensure_ascii=False, separators=(',', ':')).encode()))
        if cur and (len(cur) >= most or n + b > size or m.get('method') == 'exit'):
            out.append(cur)
            cur, n = [], 0
        cur.append(m)
        n += b
    if cur:
        out.append(cur)
    return out


def fires(klc, logf, tmp, spec):
    """Does the fault `spec` fire in klc's replay of `logf`?"""
    st, _, err = run([klc, 'lsp', '--replay', logf], tmp, env=env_of({'KLC_LSP_FAULT': spec}, tmp), timeout=600)
    return b'KLC_LSP_FAULT' in err


def analysis_count(klc, logf, tmp):
    """The number of document analyses in klc's replay of `logf` (the
    largest N whose `analysis:N` fires)."""
    hi = 1
    while hi <= 4096 and fires(klc, logf, tmp, f'analysis:{hi}'):
        hi *= 2
    lo = hi // 2
    while hi - lo > 1:
        mid = (lo + hi) // 2
        if fires(klc, logf, tmp, f'analysis:{mid}'):
            lo = mid
        else:
            hi = mid
    return lo


def probe_count(klc, logf, tmp):
    """The number of probes in klc's replay of `logf` (the largest N whose
    `probe:N` fires; SH6g)."""
    hi = 1
    while hi <= 4096 and fires(klc, logf, tmp, f'probe:{hi}'):
        hi *= 2
    lo = hi // 2
    while hi - lo > 1:
        mid = (lo + hi) // 2
        if fires(klc, logf, tmp, f'probe:{mid}'):
            lo = mid
        else:
            hi = mid
    return lo


def probe_owner(klc, logf, tmp, n):
    """The request whose handling makes probe `n` in klc's replay of `logf`:
    (method, its ordinal among that method's requests), as `write:` and
    `answered:` count them, or None. From klc's own log of the replay with
    `probe:n` (the `! panic` after the message it was caught in)."""
    lf = os.path.join(tmp, 'po-' + digest(f'{logf} {n}'.encode()) + '.log')
    try:
        run([klc, 'lsp', '--replay', logf], tmp, env=env_of({'KLC_LSP_FAULT': f'probe:{n}', 'KLC_LSP_LOG': lf}, tmp), timeout=600)
        ev = read_log(open(lf, 'rb').read())
    except (OSError, ValueError):
        return None
    finally:
        try:
            os.unlink(lf)
        except OSError:
            pass
    seen, last = {}, None
    for tag, body in ev:
        if tag == '>':
            try:
                m = json.loads(body)
            except ValueError:
                last = None
                continue
            if isinstance(m, dict) and m.get('id') is not None and isinstance(m.get('method'), str):
                seen[m['method']] = seen.get(m['method'], 0) + 1
                last = (m['method'], seen[m['method']])
            else:
                last = None
        elif tag in ('p', 'd'):
            last = None
        elif tag == '! panic':
            return last
    return None


def probe_specs(count, probes, owner=None):
    """Probe deaths (SH6g): over the session's `probes` probes, two in a
    request's probes in a row (the second after the first is given again
    failed), and one with an analysis death. With `owner` (the batch form:
    n -> probe n's request, `probe_owner`), the SH6g review's MINOR 2: a
    probe death and then a `write:` or an `answered:` death of the same
    request (it isn't given again, and the requests after it in its batch
    get none of its failed probes), and every probe of one request dying."""
    if probes < 1:
        return []
    out = [f'probe:{n}' for n in sorted({1, (probes + 1) // 2, probes})]
    if probes >= 2:
        h = (probes + 1) // 2
        out += [f'probe:{h},probe:{h + 1}' if h < probes else f'probe:{h - 1},probe:{h}']
    if count >= 2:
        out.append(f'analysis:{count // 2},probe:{probes}')
    if owner is None:
        return out
    first = owner(1)
    for n in sorted({1, (probes + 1) // 2}):
        o = first if n == 1 else owner(n)
        if o is not None:
            out += [f'probe:{n},write:{o[0]}:{o[1]}', f'probe:{n},answered:{o[0]}:{o[1]}']
    # (The first probing request's last probe, at most the 16th: its probes are consecutive.)
    if first is not None and probes >= 2:
        lo, hi = 1, 2
        while hi <= min(probes, 16) and owner(hi) == first:
            lo, hi = hi, hi * 2
        hi = min(hi, min(probes, 16) + 1)
        while hi - lo > 1:
            mid = (lo + hi) // 2
            if owner(mid) == first:
                lo = mid
            else:
                hi = mid
        if lo >= 2:
            out.append(','.join(f'probe:{x}' for x in range(1, lo + 1)))
    return out


def late_specs(count, reqs):
    """Faults spread over a session (the review's MAJOR 2): analysis deaths
    over its `count` analyses, two deaths (the first one's failed analysis
    still cached, or the second late), and request and write deaths at the
    last and the middle requests of its two most asked methods (`reqs`:
    method -> count)."""
    out = [f'analysis:{n}' for n in sorted({x for x in (count // 4, count // 2, (3 * count) // 4, count) if x >= 2})]
    if count >= 3:
        h = count // 2
        out += [f'analysis:{h},analysis:{h + 1}', f'analysis:1,analysis:{count}']
    top = [m for m, _ in sorted(reqs.items(), key=lambda x: (-x[1], x[0])) if m not in ('initialize', 'shutdown')][:2]
    for m in top:
        c = reqs[m]
        for n in sorted({c, (c + 1) // 2}):
            if n >= 2:
                out += [f'request:{m}:{n}', f'write:{m}:{n}']
        if count >= 2:
            out.append(f'analysis:{count // 2},request:{m}:{c}')
    return out


# klk's own faults (lsp_log.kl): death points no klc fault reaches, klc's transcript without a
# fault the reference (klc ignores them).
KLK_ONLY = re.compile(r'(answered|published|restore):')


def klk_only(spec):
    return all(KLK_ONLY.match(x) for x in spec.split(','))


def klk_specs(reqs):
    """klk's own death points for a session (`reqs`: method -> count): after
    an answer is written (the last and the middle request of its two most
    asked methods, and shutdown), after a publish's first and second
    notification."""
    out = []
    top = [m for m, _ in sorted(reqs.items(), key=lambda x: (-x[1], x[0])) if m not in ('initialize', 'shutdown')][:2]
    for m in top:
        out += [f'answered:{m}:{n}' for n in sorted({reqs[m], (reqs[m] + 1) // 2})]
    if 'shutdown' in reqs:
        out.append('answered:shutdown')
    return out + ['published:1', 'published:2']


def req_counts(groups):
    out = {}
    for g in groups:
        for m in g:
            if m.get('id') is not None and m.get('method'):
                out[m['method']] = out.get(m['method'], 0) + 1
    return out


def live_groups(k, groups, tmp, env):
    """sh6.live, but each group written at once (one batch), then the syncs:
    the transcript (no `==` lines), the status, stderr (panics masked)."""
    s = Live(k, tmp, env)
    s.ids = {json.dumps(m['id']): m['method'] for g in groups for m in g if m.get('id') is not None and m.get('method') in MASK}
    out = []
    for g in groups:
        bodies = [json.dumps(m, ensure_ascii=False, separators=(',', ':')).encode() for m in g]
        if not write_all(s.p.stdin.fileno(), b''.join(frame(b) for b in bodies), s.deadline):
            out.append(b'<unsent>')
            break
        if any(m.get('method') == 'exit' for m in g):
            break
        if not s.sync(out):
            break
    st, err, _ = s.finish(out, True)
    return st, b'\n'.join(out), err


def replay_groups(klc, logf, groups, tmp, env):
    """klc's replay of the groups as batches (a publish after each): the
    deterministic reference of a live server's batches (klc's own live
    batching is its reader thread's race)."""
    st, out, err = run([klc, 'lsp', '--replay', logf], tmp, env=env, timeout=1800)
    ids = {json.dumps(m['id']): m['method'] for g in groups for m in g if m.get('id') is not None and m.get('method') in MASK}
    msgs, _ = split_frames(out)
    return st, b'\n'.join(masked(norm_version(m), ids) for m in msgs), norm_stderr(err)


def fault_sessions(a, rep, tmp, gen_files, lockstep):
    """The sessions of the fault and batch forms: (name, groups, log for
    klc's replay or None, its fault specs). The generated sessions
    `gen_files` and the fixtures; each with its late specs."""
    out = []
    for f in gen_files:
        groups = log_groups(instantiate(f, tmp))
        if groups is None:
            rep.failed(os.path.relpath(f, HOME), 'the session has a message that isn\'t JSON')
            continue
        out.append((os.path.relpath(f, HOME), groups, []))
    for name, groups in sorted(lsp_fixtures(tmp).items()):
        out.append((name, groups, FIXTURE_FAULTS.get(name, [])))

    def one(x):
        name, groups, extra = x
        if not lockstep:
            groups = groups if name == 'batch' else regroup(groups)
        lf = os.path.join(tmp, 'fx-' + digest((name + str(lockstep)).encode()) + '.log')
        open(lf, 'wb').write(groups_log(groups, lockstep))
        count = analysis_count(a.klc, lf, tmp)
        probes = probe_count(a.klc, lf, tmp)
        # (A fixture's own analysis deaths past the analyses its batches make are left out: the
        # batch form's groups make fewer than the lockstep form's.)
        extra = [x for x in extra if all(int(n) <= count for n in re.findall(r'analysis:(\d+)', x))]
        owner = None if lockstep else (lambda n: probe_owner(a.klc, lf, tmp, n))
        specs = late_specs(count, req_counts(groups)) + probe_specs(count, probes, owner) + extra + klk_specs(req_counts(groups))
        return (name, groups, lf, list(dict.fromkeys(specs)))
    return pool(a, out, one)


def big_program(n_fns, seed):
    """A large program with an error in each function (a large publish)."""
    rng = random.Random(seed)
    out = []
    for i in range(n_fns):
        out.append(f'fn f{i}(x: i64) -> i64 {{\n    let y{i} = x + {rng.randrange(100)};\n    let unused = undefined_{i};\n    y{i}\n}}\n')
    out.append('fn main() {\n    print(f0(1));\n}\n')
    return ''.join(out)


def stress(k, tmp, close_after):
    """A 5 MB didOpen while a large publish is under way, then the client
    reads `close_after` bytes and closes its end (SIGPIPE in the server's
    writes), and its input: the status, and the bytes read."""
    env = env_of(None, tmp)
    # (Bounded: at most LIVE_MAX bytes read, LIVE_DEADLINE for the whole,
    # the server's process group killed at the end: review M2.)
    close_after = min(close_after, LIVE_MAX)
    deadline = time.time() + LIVE_DEADLINE
    p = subprocess.Popen([k, 'lsp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=tmp, env=env,
                         preexec_fn=limit_out, start_new_session=True)
    big = big_program(30000, 1)
    uri = 'file://' + os.path.join(tmp, 'big.kl')
    msgs = [{'jsonrpc': '2.0', 'id': 1, 'method': 'initialize', 'params': {'capabilities': {}}},
            {'jsonrpc': '2.0', 'method': 'initialized', 'params': {}},
            {'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': uri, 'languageId': 'kl', 'version': 1, 'text': big[:len(big) // 2]}}},
            {'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': uri + '2', 'languageId': 'kl', 'version': 1, 'text': big}}},
            {'jsonrpc': '2.0', 'id': 2, 'method': 'textDocument/documentSymbol', 'params': {'textDocument': {'uri': uri}}}]
    import threading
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
    write_all(p.stdin.fileno(), b''.join(frame(json.dumps(m).encode()) for m in msgs), deadline)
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
    return st, digest(bytes(got)), len(got)


def form_stress(a):
    rep = Report('stress', a)
    tmp = tmpdir(a, 'stress')
    for close_after in (100, 300000, LIVE_MAX):
        both(a, rep, f'close after {close_after} bytes', lambda k: stress(k, tmp, close_after))
    return rep.done()


# ---- the session generator ------------------------------------------------------------------

TOKEN = re.compile(r'//[^\n]*|/\*(?:.|\n)*?\*/|"(?:[^"\\\n]|\\.)*"|\'(?:[^\'\\\n]|\\.)\'|[A-Za-z_][A-Za-z0-9_]*|\d[\w.]*|\S')


def tokens(text):
    """(start, text) of each token (comments and strings skipped)."""
    out = []
    for m in TOKEN.finditer(text):
        t = m.group(0)
        if t.startswith('//') or t.startswith('/*') or t.startswith('"'):
            continue
        out.append((m.start(), t))
    return out


def lc(text, off):
    """(line, UTF-16 column) of a character offset."""
    line = text.count('\n', 0, off)
    start = text.rfind('\n', 0, off) + 1
    return line, len(text[start:off].encode('utf-16-le')) // 2


def pos(text, off):
    line, col = lc(text, off)
    return {'line': line, 'character': col}


class Gen:
    """One generated session."""

    def __init__(self, seed):
        self.ev = []
        self.id = 0
        self.rng = random.Random(seed)

    def msg(self, method, params, request=True, batch_end=True):
        m = {'jsonrpc': '2.0', 'method': method, 'params': params}
        if request:
            self.id += 1
            m = {'jsonrpc': '2.0', 'id': self.id, 'method': method, 'params': params}
        self.ev.append(('>', m))
        if batch_end:
            self.ev.append(('p',))

    def init(self, target=None, doc_changes=False):
        p = {'processId': None, 'rootUri': None, 'capabilities': {'workspace': {'workspaceEdit': {'documentChanges': doc_changes}}}}
        if target:
            p['initializationOptions'] = {'target': target}
        self.msg('initialize', p)
        self.msg('initialized', {}, False)

    def open(self, uri, text, version=1):
        self.msg('textDocument/didOpen', {'textDocument': {'uri': uri, 'languageId': 'kl', 'version': version, 'text': text}}, False)

    def change(self, uri, text, version):
        self.msg('textDocument/didChange', {'textDocument': {'uri': uri, 'version': version}, 'contentChanges': [{'text': text}]}, False)

    def ranged(self, uri, text, lo, hi, new, version):
        self.msg('textDocument/didChange', {'textDocument': {'uri': uri, 'version': version}, 'contentChanges': [{'range': {'start': pos(text, lo), 'end': pos(text, hi)}, 'text': new}]}, False)
        return text[:lo] + new + text[hi:]

    def at(self, method, uri, text, off, extra=None, batch_end=True):
        p = {'textDocument': {'uri': uri}, 'position': pos(text, off)}
        p.update(extra or {})
        self.msg(method, p, True, batch_end)

    def end(self, shutdown=True):
        if shutdown:
            self.msg('shutdown', None)
        self.msg('exit', None, False, False)

    def actions(self, uri, text, only=None):
        """A code action over the whole document: every diagnostic's fixes
        (review M1: klc answers only for the diagnostics the range meets)."""
        ctx = {'diagnostics': []}
        if only:
            ctx['only'] = only
        self.msg('textDocument/codeAction', {'textDocument': {'uri': uri}, 'range': {'start': {'line': 0, 'character': 0}, 'end': pos(text, len(text))}, 'context': ctx})

    def log(self):
        # (The checkout's path: a session of another refuses to run, m6.)
        return log_bytes([('name repo ' + REPO,)] + self.ev)


def uri_of(p):
    from urllib.parse import quote
    return 'file://' + quote(p)


POS_METHODS = ['textDocument/hover', 'textDocument/definition', 'textDocument/references', 'textDocument/completion', 'textDocument/signatureHelp',
               'textDocument/implementation', 'textDocument/prepareRename', 'textDocument/documentHighlight']


def gen_program(p, seed, per_file=60):
    """The session of one program: requests at every Nth token, renames to
    three kinds of name, broken text, and the state machine's cases."""
    g = Gen(seed)
    text = open(p, encoding='utf-8', errors='replace').read()
    uri = uri_of(p)
    rng = g.rng
    g.init(rng.choice([None, None, 'klausscpu-linux', 'klausscpu-none']), rng.random() < .5)
    d = os.path.dirname(p)
    mods = sorted(f for f in os.listdir(d) if f.endswith('.kl') and os.path.join(d, f) != p) if os.path.basename(p) == 'main.kl' else []
    # A module opened before its program.
    if mods:
        mp = os.path.join(d, mods[0])
        g.open(uri_of(mp), open(mp, encoding='utf-8', errors='replace').read())
    g.open(uri, text)
    g.actions(uri, text)
    toks = tokens(text)
    step = max(1, len(toks) // per_file)
    words = [t for _, t in toks if re.match(r'[A-Za-z_]\w*$', t)]
    for i in range(0, len(toks), step):
        off, t = toks[i]
        meth = POS_METHODS[(i // step) % len(POS_METHODS)]
        extra = {'context': {'includeDeclaration': (i // step) % 2 == 0}} if meth.endswith('references') else None
        # Several requests in one batch, now and then.
        g.at(meth, uri, text, off + rng.randrange(len(t) + 1), extra, batch_end=rng.random() < .7)
    g.ev.append(('p',))
    # Rename to three kinds of name: as long, longer, and one the program has.
    ids = [(o, t) for o, t in toks if re.match(r'[a-z_]\w*$', t) and t not in ('fn', 'let', 'var', 'if', 'else', 'return', 'struct', 'match', 'for', 'in', 'while', 'use', 'pub', 'impl', 'trait', 'enum', 'true', 'false', 'self', 'mut', 'const', 'loop', 'break', 'continue')]
    for k, (o, t) in enumerate(ids[::max(1, len(ids) // 6)][:6]):
        new = ['q' * len(t), t + '_renamed', rng.choice(words) if words else 'x'][k % 3]
        g.at('textDocument/rename', uri, text, o, {'newName': new})
    # The outline, tokens, formatting, code actions, workspace symbols.
    g.msg('textDocument/documentSymbol', {'textDocument': {'uri': uri}})
    g.msg('textDocument/semanticTokens/full', {'textDocument': {'uri': uri}})
    g.msg('textDocument/formatting', {'textDocument': {'uri': uri}, 'options': {'tabSize': 4, 'insertSpaces': True}})
    lines = text.count('\n')
    a_, b_ = sorted([rng.randrange(lines + 1), rng.randrange(lines + 1)])
    g.msg('textDocument/rangeFormatting', {'textDocument': {'uri': uri}, 'range': {'start': {'line': a_, 'character': 0}, 'end': {'line': b_, 'character': rng.choice([0, 3])}}, 'options': {'tabSize': 4, 'insertSpaces': True}})
    for o, t in toks[::max(1, len(toks) // 4)]:
        g.msg('textDocument/codeAction', {'textDocument': {'uri': uri}, 'range': {'start': pos(text, o), 'end': pos(text, o + len(t))}, 'context': {'diagnostics': []}})
    g.actions(uri, text, ['refactor'])
    g.actions(uri, text, ['quickfix'])
    g.msg('workspace/symbol', {'query': rng.choice(words)[:3] if words else ''})
    g.msg('workspace/symbol', {'query': ''})
    # Broken text, then the text again.
    v = 2
    for _ in range(3):
        broken = mutate(rng, text.encode()).decode('utf-8', 'replace')
        g.change(uri, broken, v)
        v += 1
        g.actions(uri, broken)
        bt = tokens(broken)
        for o, t in bt[::max(1, len(bt) // 5)]:
            g.at(rng.choice(['textDocument/hover', 'textDocument/completion', 'textDocument/signatureHelp', 'textDocument/definition']), uri, broken, o)
    g.change(uri, text, v)
    v += 1
    # Ranged changes over multi-byte and astral text.
    cur = text
    o = rng.randrange(len(cur) + 1)
    cur = g.ranged(uri, cur, o, o, '/* é😀 */', v)
    v += 1
    o2 = cur.find('😀')
    cur = g.ranged(uri, cur, o2, o2 + 1, '🎉x', v)
    v += 1
    g.at('textDocument/hover', uri, cur, o2 + 1)
    # Two changes in one didChange (applied in order), a client's response
    # (ignored), $/cancelRequest and $/setTrace, a change and a close of an
    # unopened document (review m5).
    lo = rng.randrange(len(cur) + 1)
    c1 = {'range': {'start': pos(cur, lo), 'end': pos(cur, lo)}, 'text': 'let '}
    mid = cur[:lo] + 'let ' + cur[lo:]
    lo2 = rng.randrange(len(mid) + 1)
    hi2 = min(len(mid), lo2 + rng.randrange(8))
    c2 = {'range': {'start': pos(mid, lo2), 'end': pos(mid, hi2)}, 'text': ''}
    g.msg('textDocument/didChange', {'textDocument': {'uri': uri, 'version': v}, 'contentChanges': [c1, c2]}, False)
    v += 1
    cur = mid[:lo2] + mid[hi2:]
    g.actions(uri, cur)
    g.ev.append(('>', {'jsonrpc': '2.0', 'id': 'client-1', 'result': None}))
    g.msg('$/cancelRequest', {'id': g.id}, False)
    g.msg('$/setTrace', {'value': 'off'}, False)
    g.msg('textDocument/didChange', {'textDocument': {'uri': 'file:///kl-nowhere/unopened.kl', 'version': 1}, 'contentChanges': [{'text': 'fn main() {}\n'}]}, False)
    g.msg('textDocument/didClose', {'textDocument': {'uri': 'file:///kl-nowhere/unopened.kl'}}, False)
    # Completion right after `.`, `use `, `<T: ` and inside a closure.
    fn_end = cur.rfind('}')
    for ins in ['x.', 'use ', 'fn g<T: ', 'let c = |v: i64| v.']:
        at = cur.rfind('\n', 0, fn_end) + 1 if fn_end > 0 else len(cur)
        new = cur[:at] + ins + '\n' + cur[at:]
        g.change(uri, new, v)
        v += 1
        g.at('textDocument/completion', uri, new, at + len(ins))
    g.change(uri, text, v)
    v += 1
    # didSave; didClose and reopen; a program closed while its module stays
    # open; requests on an unopened URI; an unknown method; a target change.
    g.msg('textDocument/didSave', {'textDocument': {'uri': uri}}, False)
    g.msg('textDocument/didClose', {'textDocument': {'uri': uri}}, False)
    g.at('textDocument/hover', uri, text, 0)
    g.open(uri, text, v)
    g.at('textDocument/hover', 'file:///kl-nowhere/none.kl', '', 0)
    g.msg('kl/unknownMethod', {})
    g.msg('workspace/didChangeConfiguration', {'settings': {'kl': {'target': rng.choice(TARGETS)}}}, False)
    if toks:
        g.at('textDocument/hover', uri, text, toks[len(toks) // 2][0])
    g.msg('workspace/didChangeConfiguration', {'settings': {'target': 'x86_64-linux'}}, False)
    if mods:
        g.msg('textDocument/didClose', {'textDocument': {'uri': uri}}, False)
        mp = os.path.join(d, mods[0])
        g.at('textDocument/hover', uri_of(mp), open(mp, encoding='utf-8', errors='replace').read(), 0)
    # Exit without shutdown, now and then (status 1).
    g.end(rng.random() < .85)
    return g.log()


def form_sessions(a):
    """Write the generated sessions into --out/gen (deterministic)."""
    out = os.path.join(a.sessions, 'gen')
    if os.path.isdir(out):
        shutil.rmtree(out)
    os.makedirs(out)
    # (Not the files over SESSION_MAX bytes: the stress probes, whose one
    # analysis takes up to a minute, would make a session of twenty
    # analyses take a quarter of an hour; the ide and onoff forms take them.)
    progs = sorted({p for p, _ in stages.corpus(REPO) + sh6_programs() if os.path.getsize(p) < SESSION_MAX})
    progs = [p for i, p in enumerate(progs) if i % a.every == 0]
    ps = probes(10) if a.probes is None else (probes(a.probes) if a.probes else [])
    ps = [p for p in ps if os.path.getsize(p) < SESSION_MAX]
    n = 0
    for i, p in enumerate(progs + ps):
        name = os.path.relpath(p, REPO).replace('/', '_') if p.startswith(REPO) else 'probe_' + os.path.basename(os.path.dirname(p))
        open(os.path.join(out, f'{i:05d}-{name}.log'), 'wb').write(gen_program(p, i))
        n += 1
    print(f'sessions: {n} written to {out} ({len(progs)} programs, {len(ps)} probes)')
    return 0


# ---- the in-crate tests' data -----------------------------------------------------------------

# The in-crate lsp tests whose sessions aren't kept: property tests and
# fuzzers over every file (the props form and the generator cover them).
# (Not imported: the property and fuzz tests' thousands of sessions; the
# sessions of tests on unnamed threads (`main`); and two whose files change
# on disk mid-session, which a replay can't give: rename_reaches_every_user_
# of_a_module writes broken.kl between requests, and rename_refuses_a_
# directory_too_big_to_scan's 402 files are gone when it ends.)
LSP_SKIP = re.compile(r'rename_reaches_every_user_of_a_module|rename_refuses_a_directory_too_big_to_scan|rename_keeps_the_program|rename_to_other_names|fuzz_|same_def_maps_each_definition|declarations_are_unique|did_you_mean_is_linear|^main$')


def form_import(a):
    """From a `cargo test` run with KLC_TEST_CAPTURE=C and KLC_LSP_LOG=L/
    (and XDG_CACHE_HOME=X): tests/fmt/, tests/doc/md/ and tests/lsp/sessions/
    (`$REPO` for this checkout's path), each session first replayed by --klc
    and checked against what it sent while recorded."""
    c, l = a.capture, a.logs
    tests = os.path.join(REPO, 'tests')
    n = {}
    for kind, dst, ext in (('fmt', 'fmt', '.kl'), ('md', 'doc/md', '.md')):
        d = os.path.join(tests, dst)
        os.makedirs(d, exist_ok=True)
        src = os.path.join(c, kind)
        for t in sorted(os.listdir(src)) if os.path.isdir(src) else []:
            # (`-`: off a test thread, the property tests' on_klc_stack
            # threads: the repository's files and their mutants, which the
            # fmt and md forms take from the repository itself.)
            if t == '-':
                n[kind + ' skipped'] = len(os.listdir(os.path.join(src, t)))
                continue
            for f in sorted(os.listdir(os.path.join(src, t))):
                if f.endswith(ext):
                    shutil.copy(os.path.join(src, t, f), os.path.join(d, f))
                    n[kind] = n.get(kind, 0) + 1
    sd = SESSIONS_DIR
    os.makedirs(sd, exist_ok=True)
    tmp = tmpdir(a, 'import')
    bad = 0
    # This run's server's library copies, where the recorded sessions
    # name them: `$XDG` (the replay's XDG_CACHE_HOME).
    xdg_rec = os.path.abspath(a.xdg) if a.xdg else os.path.join(HOME, '.cache')
    for f in sorted(os.listdir(l)):
        data = open(os.path.join(l, f), 'rb').read()
        name = re.search(rb'^name (.*)$', data, re.M)
        name = name.group(1).decode() if name else 'live'
        short = name.split('.')[-1]
        if LSP_SKIP.search(short) or b'\ntruncated\n' in data:
            n['lsp skipped'] = n.get('lsp skipped', 0) + 1
            continue
        ev = read_log(data)
        # Scratch directories (target/klc-lsp-unit-PID-NAME) kept beside it,
        # as `$SESSIONS/files/NAME`. The paths are put in placeholders
        # inside each message, its length then recomputed (one writer).
        subs = []
        for m in sorted(set(re.findall(rb'(' + re.escape(REPO.encode()) + rb'/target/klc-lsp-unit-\d+-([A-Za-z0-9_]+))', data))):
            src = os.path.join(REPO, 'target', os.path.basename(m[0].decode()))
            if os.path.isdir(src):
                dst = os.path.join(sd, 'files', m[1].decode())
                if os.path.isdir(dst):
                    shutil.rmtree(dst)
                shutil.copytree(src, dst)
            subs.append((b'$SESSIONS/files/' + m[1], m[0]))
        subs += [(b'$XDG', xdg_rec.encode()), (b'$REPO', REPO.encode())]
        keep = [(t, to_placeholders(b, subs)) if t in ('>', '<') else (t,) for t, b in ev if not t.startswith('name')]
        out = os.path.join(sd, f'{short}.log')
        k = 1
        while os.path.exists(out):
            k += 1
            out = os.path.join(sd, f'{short}.{k}.log')
        # The committed file (no `<`: a replay makes them again).
        open(out, 'wb').write(log_bytes([e for e in keep if e[0] != '<']))
        # Faithfulness, of the committed file: instantiated as the forms do,
        # replayed, and compared with the recording (both in placeholders),
        # the status with the recorded exit.
        xdg = os.path.join(tmp, 'xdg')
        fresh(xdg)
        r = replay(a.klc, instantiate(out, tmp, xdg), tmp, env_of({'XDG_CACHE_HOME': xdg}))
        got = to_placeholders(r[1], placeholders(xdg))
        sent = b'\n'.join(norm_version(e[1]) for e in keep if e[0] == '<')
        ex = [int(t[5:]) for t, _ in ev if t.startswith('exit ')]
        want = ex[-1] if ex else 0
        why = replay_bad(r) if sent else None
        if why or got != sent or r[0] != want:
            bad += 1
            detail = why or (first_difference(sent, got) if got != sent else f'status {r[0]}, recorded {want}')
            print(f'DIFF import {f} -> {os.path.relpath(out, REPO)}: the replay of the committed file differs from the recording: {detail}')
            continue
        n['lsp'] = n.get('lsp', 0) + 1
    print('import:', ', '.join(f'{k} {v}' for k, v in sorted(n.items())), f', replay differs {bad}')
    return 1 if bad else 0


# ---- sites ---------------------------------------------------------------------------------------

RECORD_FNS = ['use_', 'expr', 'local', 'note', 'dropped', 'op', 'inst', 'assoc', 'unuse', 'reuse', 'retype', 'rescope', 'rekind', 'forget',
              'enums', 'top_level', 'verdicts', 'view_verdicts', 'held_results']


def fn_starts(path):
    starts = []
    for i, ln in enumerate(open(path, errors='replace').read().split('\n'), 1):
        m = re.match(r'\s*(?:pub(?:\([a-z]+\))?\s+)?(?:const\s+)?(?:unsafe\s+)?fn\s+([A-Za-z0-9_]+)', ln)
        if m:
            starts.append((i, m.group(1)))
    return starts


def fn_at(starts, line):
    name = '?'
    for i, n in starts:
        if i > line:
            break
        name = n
    return name


# The quick fixes only the language server makes (lsp_fix.rs `offers`,
# lsp_lifetimes.rs, lsp_iter.rs): their file, the text that finds the line
# of their title, and the title's pattern (how a session's code action
# reaches the site).
LSPFIX = [
    ('src/lsp_fix.rs', 'title: format!("add `use {m};`")', r'add `use [^`]*;`'),
    ('src/lsp_fix.rs', 'title: format!("make `{name}` `pub`")', r'make `[^`]*` `pub`'),
    ('src/lsp_lifetimes.rs', 'out.push((format!("{title}, on what the view structs hold")', r'name the lifetime the result lives for \(`[^`]*`\), on what the view structs hold'),
    ('src/lsp_lifetimes.rs', 'out.push((format!("{title}, on the views of the structs too")', r'name the lifetime the result lives for \(`[^`]*`\), on the views of the structs too'),
    ('src/lsp_lifetimes.rs', 'out.push((title, edits(false)))', r'name the lifetime the result lives for \(`[^`]*`\)'),
    ('src/lsp_lifetimes.rs', "the function stores it (a setter)", r"name `[^`]*`'s lifetime `[^`]*`: the function stores it \(a setter\)"),
    ('src/lsp_iter.rs', 'Some(("collect `String`s', r'collect `String`s \(`\.map\(\|s\| format\(s\)\)`\)'),
    ('src/lsp_iter.rs', 'Some((format!("read through both views', r'read through both views: `.*`'),
    ('src/lsp_iter.rs', "Some((format!(\"write `+ '{lt}` on", r"write `\+ '[^`]*` on `[^`]*`'s parameter `[^`]*`"),
    ('src/lsp_iter.rs', 'Some((format!("return `box dyn .. +', r"return `box dyn \.\. \+ '[^`]*`, with `'[^`]*` on the parameter it holds views of"),
]


def static_sites(root=REPO):
    """klc's fix and record sites, outside the tests: (kind, file, line,
    function)."""
    out = []
    src = os.path.join(root, 'src')
    for r, _, fs in os.walk(src):
        for f in sorted(fs):
            if not f.endswith('.rs') or f.endswith('_tests.rs') or f in ('ide.rs', 'capture.rs'):
                continue
            p = os.path.join(r, f)
            rel = os.path.relpath(p, root)
            text = open(p, errors='replace').read()
            cut = text.find('#[cfg(test)]\nmod tests')
            starts = fn_starts(p)
            for i, ln in enumerate(text.split('\n'), 1):
                if cut >= 0 and text.count('\n', 0, cut) < i - 1:
                    break
                s = ln.strip()
                if s.startswith('//'):
                    continue
                for m in re.finditer(r'\.(fix|did_you_mean)\(', ln):
                    if 'fn fix' in ln or 'fn did_you_mean' in ln:
                        continue
                    out.append(('fix' if m.group(1) == 'fix' else 'did_you_mean', rel, i, fn_at(starts, i)))
                for m in re.finditer(r'ide::(%s)\(' % '|'.join(RECORD_FNS), ln):
                    out.append(('ide.' + m.group(1), rel, i, fn_at(starts, i)))
    # (diag.rs's did_you_mean makes its fix at its caller's site:
    # `#[track_caller]`; its own `.fix(` isn't a site.)
    out = [x for x in out if not (x[1] == 'src/diag.rs' and x[0] == 'fix')]
    # The fixes only the server makes (review M1): each title's line.
    for rel, lit, _ in LSPFIX:
        lines = open(os.path.join(root, rel), errors='replace').read().split('\n')
        at = [i for i, ln in enumerate(lines, 1) if lit in ln]
        if len(at) != 1:
            raise SystemExit(f'sh6.py: LSPFIX {rel} {lit!r} is on {len(at)} lines (update LSPFIX)')
        out.append(('lspfix', rel, at[0], fn_at(fn_starts(os.path.join(root, rel)), at[0])))
    # A `#[track_caller]` helper's sites are its callers' (in its file, and
    # for a checker's method in check.rs, in check/: SH6e, generic.rs's
    # `extern_needs_unsafe`), through helpers that call helpers.
    for _ in range(8):
        moved = False
        for rel in sorted({x[1] for x in out}):
            p = os.path.join(root, rel)
            lines = open(p, errors='replace').read().split('\n')
            starts = fn_starts(p)
            tc = {n for i, n in starts if i >= 2 and lines[i - 2].strip() == '#[track_caller]'}
            helpers = {}
            for x in out:
                if x[1] == rel and x[3] in tc:
                    helpers.setdefault(x[3], []).append(x[0])
            if not helpers:
                continue
            moved = True
            out = [x for x in out if not (x[1] == rel and x[3] in helpers)]
            callers = [rel]
            if rel == 'src/check.rs':
                sub = os.path.join(root, 'src', 'check')
                callers += ['src/check/' + f for f in sorted(os.listdir(sub)) if f.endswith('.rs') and not f.endswith('_tests.rs')]
            for h, kinds in sorted(helpers.items()):
                for crel in callers:
                    cp = os.path.join(root, crel)
                    clines = lines if crel == rel else open(cp, errors='replace').read().split('\n')
                    cstarts = starts if crel == rel else fn_starts(cp)
                    for i, ln in enumerate(clines, 1):
                        if ln.strip().startswith('//') or re.search(r'\bfn\s+%s\b' % h, ln):
                            continue
                        for _m in re.finditer(r'(?<![A-Za-z0-9_])%s\(' % h, ln):
                            out += [(k, crel, i, fn_at(cstarts, i)) for k in kinds]
        if not moved:
            break
    return sorted(out, key=lambda x: (x[1], x[2], x[0]))


def site_key(kind, rel, fn, k):
    return f'{kind}\t{os.path.basename(rel) if rel.count("/") == 1 else rel[4:]}:{fn}#{k}'


_MAPS = {}


def site_maps():
    """From sh6-sites.txt: klc's FILE:LINE -> key, klk's site -> key (its
    fourth column, `-` until SH6e and g fill it in). A key is
    KIND/FILE:FUNCTION#K."""
    if not _MAPS:
        klc, klk = {}, {}
        for ln in open(SITES):
            if ln.startswith('#') or not ln.strip():
                continue
            p = ln.rstrip('\n').split('\t')
            key = f'{p[0]}/{p[1]}'
            klc[p[2]] = key
            if len(p) > 3 and p[3] != '-':
                klk[p[3]] = key
        _MAPS['klc'], _MAPS['klk'] = klc, klk
    return _MAPS


_FNS = {}


def fn_of_site(at):
    """src/F:L -> F:FUNCTION (a diagnostic's site, as SH5's maps key it)."""
    rel, _, line = at.rpartition(':')
    if rel not in _FNS:
        p = os.path.join(REPO, rel)
        _FNS[rel] = fn_starts(p) if os.path.exists(p) else []
    return f'{rel}:{fn_at(_FNS[rel], int(line))}'


def map_sites(out, kind):
    """A dump's sites as keys (review M5): each record's `@FILE:LINE` and
    each fix's `fix I J FILE:LINE` through the site map (klc's line column),
    each diagnostic's `site N FILE:LINE` as FILE:FUNCTION. (output, the
    sites with no key): a site with no key is written `?FILE:LINE`.
    klk (`--kind klk`, SH6e) can't name its own lines (Kl has no `line!`),
    so each klk site passes the map's key as a literal and klk prints the
    key itself (`@ide.use_/check.rs:call#1`, `fix I J fix/...`): those are
    checked against the map's keys (`?KEY` if unknown); klk keeps no
    diagnostic sites (`site N -`), so klc's are written `-` too."""
    if kind == 'klk':
        keys = set(site_maps()['klc'].values())
        missing = set()

        def known(k):
            if k.decode() not in keys:
                missing.add(k.decode())
                return b'?' + k
            return k
        out = re.sub(rb'@((?:ide\.[a-z_]+)/\S+#\d+)', lambda mo: b'@' + known(mo.group(1)), out)
        out = re.sub(rb'^(fix \d+ \d+ )((?:fix|did_you_mean)/\S+#\d+)', lambda mo: mo.group(1) + known(mo.group(2)), out, flags=re.M)
        return out, sorted(missing)
    m = site_maps()['klc']
    missing = set()

    def key(at):
        k = m.get(at.decode())
        if k is None:
            missing.add(at.decode())
            return b'?' + at
        return k.encode()
    out = re.sub(rb'@((?:src|klk|lib)/[^\s:]+:\d+)', lambda mo: b'@' + key(mo.group(1)), out)
    out = re.sub(rb'^(fix \d+ \d+ )(\S+:\d+)', lambda mo: mo.group(1) + key(mo.group(2)), out, flags=re.M)
    out = re.sub(rb'^(site \d+ )(src/\S+:\d+)$', lambda mo: mo.group(1) + fn_of_site(mo.group(2).decode()).encode(), out, flags=re.M)
    return out, sorted(missing)


def klk_side(a, k):
    """Is `k` the judged side and klk (`--kind klk`)?"""
    return a.kind == 'klk' and k == a.new and k != a.klc


def no_diag_sites(out):
    """`site N WHERE` as `site N -` (klk keeps no diagnostic sites)."""
    return re.sub(rb'^(site \d+ )\S+$', rb'\1-', out, flags=re.M)


def fix_sections(out):
    """`dump-hir --fixes`' `file` line, diagnostics and fixes, which `klk
    check --fixes` prints (`--kind klk`: the rest is klc's own)."""
    if not out.startswith(b'file '):
        return out
    head = out[:out.index(b'\n') + 1]
    i = out.find(b'\ndiagnostics\n')
    j = out.find(b'\nphases ', i + 1)
    f = out.find(b'\nfixes\n', j + 1)
    if i < 0 or j < 0 or f < 0:
        return out
    return head + out[i + 1:j + 1] + out[f + 1:]


def mapped(a, rep, what, k, r):
    """run()'s result with its sites mapped; a reference site with no key
    is a harness failure (the map is stale: `sh6.py sites`)."""
    out, missing = map_sites(r[1], 'klk' if klk_side(a, k) else 'klc')
    if a.kind == 'klk':
        out = no_diag_sites(out)
    if missing and k == a.klc:
        rep.failed(what, f'sites not in the map: {" ".join(missing[:5])}')
    return (r[0], out) + tuple(r[2:])


KLK_KEY = re.compile(r'"((?:ide\.\w+|fix|did_you_mean|lspfix)/[\w/]+\.rs:\w+#\d+)"')

# The language server's own fixes (lsp_fix.rs, lsp_iter.rs, lsp_lifetimes.rs), which SH6g ports: exempt
# from NO KLK SITE by name, and only while klk has no `lspfix/` key at all (SH6e's review, MINOR 3: once
# SH6g has ported one, every one must have its place).
LSPFIX_EXEMPT = {
    'lspfix\tlsp_fix.rs:offers#1', 'lspfix\tlsp_fix.rs:offers#2',
    'lspfix\tlsp_iter.rs:collect_strings#1', 'lspfix\tlsp_iter.rs:deref_twice#1',
    'lspfix\tlsp_iter.rs:holder_param#1', 'lspfix\tlsp_iter.rs:holder_result#1',
    'lspfix\tlsp_lifetimes.rs:name_it_fixes#1', 'lspfix\tlsp_lifetimes.rs:name_it_fixes#2',
    'lspfix\tlsp_lifetimes.rs:name_it_fixes#3', 'lspfix\tlsp_lifetimes.rs:setter_fixes#1',
}


def kl_code(ln):
    """A line of Kl without its `//` comment (a `//` in a string or after a
    character literal's quote is code)."""
    i, q = 0, False
    while i < len(ln):
        c = ln[i]
        if q:
            if c == '\\':
                i += 1
            elif c == '"':
                q = False
        elif c == '"':
            q = True
        elif c == "'" and ln[i + 1:i + 2] == '\\':
            j = ln.find("'", i + 3)
            i = j if j > 0 else i
        elif c == "'" and ln[i + 2:i + 3] == "'":
            i += 2
        elif ln.startswith('//', i):
            return ln[:i]
        i += 1
    return ln


def klk_places(root=REPO):
    """Each key literal klk's sources pass to a report or a fix, outside
    comments: (key, klk/F.kl, LINE), in file and line order."""
    out = []
    d = os.path.join(root, 'klk')
    for f in sorted(os.listdir(d)):
        if not f.endswith('.kl'):
            continue
        for i, ln in enumerate(open(os.path.join(d, f), errors='replace').read().split('\n'), 1):
            for k in KLK_KEY.findall(kl_code(ln)):
                if (k, f'klk/{f}', i) not in out[-2:]:
                    out.append((k, f'klk/{f}', i))
    return out


def klk_sites(root=REPO):
    """klk's sites (SH6e; plan §61.5's M5): each key literal
    `"KIND/FILE:FUNCTION#K"` klk's sources pass to a report or a fix, by
    key: its places (`klk/F.kl:LINE`, in file and line order). klk prints
    the key itself where klc prints its FILE:LINE."""
    out = {}
    for k, f, i in klk_places(root):
        out.setdefault(k, []).append(f'{f}:{i}')
    return out


def kl_fn_at(path, line, memo={}):
    """The Kl function `line` of `path` is in (the last `fn NAME` at or
    before it, by indentation-blind scan)."""
    if path not in memo:
        memo[path] = [(i, m.group(1)) for i, ln in enumerate(open(path, errors='replace').read().split('\n'), 1)
                      for m in [re.match(r'\s*(?:pub\s+)?fn\s+(\w+)', ln)] if m]
    name = '-'
    for i, n in memo[path]:
        if i > line:
            break
        name = n
    return name


def klk_reach(a, allowed_keys, lsp_hit=frozenset()):
    """`sites --count --kind klk` (SH6e's review, MINOR 3): klk's own reach, by place. This tree's
    klk/*.kl copied with each key literal as `KEY~F.kl:LINE` (outside comments), built by --klc, and
    run over the corpus as the forms run klk: dump-ide on the ide jobs, check --fixes on the programs,
    dump-ast --fixes on every file. A place counts as reached when its record or fix was printed.
    Returns the number of places unreached and not allowed (or allowed but reached)."""
    tmp = tmpdir(a, 'sites-klk')
    src = os.path.join(tmp, 'tree')
    fresh(src)
    os.makedirs(os.path.join(src, 'klk'))
    for d in ('lib', 'runtime'):
        os.symlink(os.path.join(REPO, d), os.path.join(src, d))
    places = klk_places()
    by_file = {}
    for k, f, i in places:
        by_file.setdefault(f, set()).add(i)
    for f in sorted(os.listdir(os.path.join(REPO, 'klk'))):
        p = os.path.join(REPO, 'klk', f)
        if not os.path.isfile(p):
            continue
        rel = f'klk/{f}'
        lines = open(p, errors='replace').read().split('\n')
        for i in by_file.get(rel, ()):
            code = kl_code(lines[i - 1])
            lines[i - 1] = KLK_KEY.sub(lambda m: f'"{m.group(1)}~{f}:{i}"', code) + lines[i - 1][len(code):]
        open(os.path.join(src, 'klk', f), 'w').write('\n'.join(lines))
    k = os.path.join(tmp, 'klk-places')
    r = run([a.klc, 'build', '--target', 'x86_64-linux', 'klk/main.kl', '-o', k], src, timeout=1800)
    if r[0] != 0:
        print('KLK PLACES BUILD FAILED', r[0], r[2][-2000:].decode('utf-8', 'replace'))
        return 1
    pl = re.compile(rb'(?:ide\.\w+|fix|did_you_mean|lspfix)/[\w/]+\.rs:\w+#\d+~(\w+\.kl:\d+)')
    hit = {}

    def go(cmd_of, jobs):
        def one(job):
            p, opts = job
            r = run([k] + cmd_of(opts) + [os.path.basename(p)], os.path.dirname(p), read=OUT_MAX)
            return set(pl.findall(r[1]))
        for xs in pool(a, jobs, one):
            for x in xs:
                hit['klk/' + x.decode()] = hit.get('klk/' + x.decode(), 0) + 1
    go(lambda o: ['dump-ide'] + o, ide_jobs(a))
    go(lambda o: ['check', '--fixes'] + o, prog_jobs(a))
    go(lambda o: ['dump-ast', '--fixes'], [(p, []) for p in kl_files(a)])
    # (The places allowed unreached: every place of a key klc may leave
    # unreached, and sh6-unreached.txt's `place KEY klk/F.kl FUNCTION#N`, the
    # key's Nth place in the function.)
    allowed_places = {}
    if os.path.exists(UNREACHED):
        for ln in open(UNREACHED):
            if ln.startswith('place '):
                what, _, why = ln.rstrip('\n').partition('  ')
                allowed_places[tuple(what.split()[1:4])] = why.strip()
    for key, f, i in places:
        if key in lsp_hit:
            hit[f'{f}:{i}'] = hit.get(f'{f}:{i}', 0) + 1
    bad = 0
    seen = set()
    n_hit = 0
    by_key = {}
    for key, f, i in places:
        by_key.setdefault(key, []).append(f'{f}:{i}')
    nth = {}
    for key, f, i in places:
        at = f'{f}:{i}'
        fn = kl_fn_at(os.path.join(REPO, f), i)
        nth[(key, f, fn)] = nth.get((key, f, fn), 0) + 1
        fn = f'{fn}#{nth[(key, f, fn)]}'
        name = (key, f, fn)
        seen.add(name)
        klc_key = key.replace('/', '\t', 1)
        if at in hit:
            n_hit += 1
            if name in allowed_places:
                print('PLACE ALLOWED BUT REACHED', key, at, fn, '(drop it from sh6-unreached.txt)')
                bad += 1
            continue
        others = [x for x in by_key[key] if x != at and x in hit]
        if klc_key in allowed_keys:
            print('klk place unreached (its key allowed)', key, at, fn)
        elif name in allowed_places:
            print('klk place unreached (allowed)', key, at, fn, f'({allowed_places[name]})')
        elif key.startswith('lspfix/'):
            print('klk place unreached (lspfix)', key, at, fn)
            bad += 1
        else:
            print('KLK PLACE UNREACHED', key, at, fn, 'other places of the key reached: ' + (' '.join(others) or 'none'))
            bad += 1
    for name in sorted(set(allowed_places) - seen):
        print('ALLOWED PLACE NOT IN KLK', ' '.join(name), '(drop it from sh6-unreached.txt)')
        bad += 1
    split = sum(1 for v in by_key.values() if len(v) > 1)
    print(f'klk: {len(places)} places of {len(by_key)} keys ({split} keys with several places), '
          f'{n_hit} reached, {len(places) - n_hit} unreached; {bad} not allowed')
    open(os.path.join(tmp, 'reached.tsv'), 'w').write(''.join(f'{x}\t{v}\n' for x, v in sorted(hit.items())))
    return bad


def frozen_keys():
    """The map's keys and klc FILE:LINE as sh6-sites.txt holds them: the master copy once src/*.rs
    is gone (h2, SELF_HOSTING_PLAN §81: klc's sites are fixed from then on)."""
    out = []
    for ln in open(SITES):
        if ln.startswith('#') or not ln.strip():
            continue
        parts = ln.rstrip('\n').split('\t')
        out.append(('\t'.join(parts[:2]), parts[2]))
    return out


def form_sites(a):
    if os.path.isdir(os.path.join(REPO, 'src')):
        sites = static_sites()
        keyed = []
        seen = {}
        for kind, rel, line, fn in sites:
            base = (kind, rel, fn)
            seen[base] = seen.get(base, 0) + 1
            keyed.append((site_key(kind, rel, fn, seen[base]), f'{rel}:{line}'))
    else:
        # (After h2: the keys are the map's own; only klk's column is rescanned.)
        keyed = frozen_keys()
    old = {}
    if os.path.exists(SITES):
        for ln in open(SITES):
            if ln.startswith('#') or not ln.strip():
                continue
            parts = ln.rstrip('\n').split('\t')
            old['\t'.join(parts[:2])] = parts[3] if len(parts) > 3 else '-'
    # klk's column (SH6e): its places of each key, from its sources.
    ks = klk_sites()
    keys = {k.replace('\t', '/', 1) for k, _ in keyed}
    stale = sorted(k for k in ks if k not in keys)
    for k in stale:
        print('KLK KEY NOT IN THE MAP', k, ' '.join(ks[k]))
    if ks:
        old = {k: ','.join(ks.get(k.replace('\t', '/', 1), ['-'])) for k, _ in keyed}
    if not a.count:
        with open(SITES, 'w') as f:
            f.write("# SH6's site map (SH6a0; SH6's design §2.5): each klc fix site (`.fix(`, `did_you_mean`) and\n"
                    '# record site (an `ide::` report), by KIND, klc FILE:FUNCTION#K (the Kth in the function), klc\n'
                    '# FILE:LINE now, and klk\'s places of the key (klk/F.kl:LINE, comma-separated: klk passes the key\n'
                    '# literal and prints it where klc prints FILE:LINE; `-`: none yet, lspfix until SH6f/g). Made by\n'
                    '# `sh6.py sites` (klk\'s column by scanning klk/*.kl, SH6e); the harness fails on a klc site with\n'
                    '# no line, a line with no klc site, or a klk key not in the map.\n')
            for key, at in keyed:
                f.write(f'{key}\t{at}\t{old.get(key, "-")}\n')
        kinds = {}
        for key, _ in keyed:
            kind = key.split('\t')[0]
            kinds[kind.split('.')[0]] = kinds.get(kind.split('.')[0], 0) + 1
        print(f'sites: {len(keyed)} written to {os.path.relpath(SITES, REPO)} ({", ".join(f"{k} {v}" for k, v in sorted(kinds.items()))}); '
              f'klk has {sum(1 for v in old.values() if v != "-")}')
        return 1 if stale else 0
    # --count (a gate, review M4): the sites the corpus reached, from
    # dump-ide's records and fixes (the new side's), and the quick fixes the
    # sessions' code actions offered (lspfix sites; the fix kinds).
    table = {}
    klk_col = {}
    for ln in open(SITES):
        if ln.startswith('#') or not ln.strip():
            continue
        p = ln.rstrip('\n').split('\t')
        table[p[2]] = '\t'.join(p[:2])
        klk_col['\t'.join(p[:2])] = p[3] if len(p) > 3 else '-'
    reached = {}
    kinds = {}
    tmp = tmpdir(a, 'sites')
    norm = lambda s: re.sub(r'`[^`]*`', '`X`', s)

    def one(job):
        p, opts = job
        r = run([a.klc, 'dump-ide'] + opts + [os.path.basename(p)], os.path.dirname(p), read=OUT_MAX)
        fixes = r[1].split(b'\nfixes\n', 1)[1] if b'\nfixes\n' in r[1] else b''
        return (set(re.findall(rb'@(src/[^\s:]+:\d+)', r[1])) | set(re.findall(rb'^fix \d+ \d+ (src/[^\s:]+:\d+)', r[1], re.M)),
                # (A fix without edits, a help only, is no code action.)
                [norm(x.decode('utf-8', 'replace')) for x, e in re.findall(rb'^fix \d+ \d+ \S+ (.*)\n((?:  edit .*\n)*)', fixes, re.M) if e])
    for s, ks in pool(a, ide_jobs(a), one):
        for x in s:
            reached[x.decode()] = reached.get(x.decode(), 0) + 1
        for x in ks:
            kinds[x] = kinds.get(x, 0) + 1
    # The sessions' code actions (every --every, generated and recorded).
    lsp_titles = {}
    files = [f for i, f in enumerate(session_files(a)) if i % a.every == 0]

    def titles(f, k=a.klc):
        try:
            lf = instantiate(f, tmp)
        except ValueError:
            return []
        ids = set()
        for tg, b in read_log(open(lf, 'rb').read()):
            if tg == '>' and b'"textDocument/codeAction"' in b:
                ids.add(json.dumps(json.loads(b).get('id')))
        r = replay(k, lf, tmp)
        out = []
        for m in r[1].split(b'\n'):
            if not m.startswith(b'{"jsonrpc":"2.0","id":'):
                continue
            j = json.loads(m)
            if json.dumps(j.get('id')) in ids and isinstance(j.get('result'), list):
                out += [x.get('title', '') for x in j['result']]
        return out
    for ts in pool(a, files, titles):
        for x in ts:
            lsp_titles[x] = lsp_titles.get(x, 0) + 1
    for rel, lit, pat in LSPFIX:
        if any(re.fullmatch(pat, x) for x in lsp_titles):
            line = [i for i, ln in enumerate(open(os.path.join(REPO, rel), errors='replace').read().split('\n'), 1) if lit in ln][0]
            reached[f'{rel}:{line}'] = reached.get(f'{rel}:{line}', 0) + 1
    unknown = sorted(x for x in reached if x not in table)
    hit = sorted(k for at, k in table.items() if at in reached)
    miss = sorted(k for at, k in table.items() if at not in reached)
    allowed = {}
    if os.path.exists(UNREACHED):
        for ln in open(UNREACHED):
            if ln.strip() and not ln.startswith('#') and not ln.startswith('place '):
                k, _, why = ln.rstrip('\n').partition('  ')
                allowed[k.replace(' ', '\t', 1)] = why.strip()
    session_kinds = {norm(x) for x in lsp_titles}
    bad = 0
    for k in miss:
        ok = k in allowed
        bad += not ok
        print('UNREACHED' if not ok else 'unreached (allowed)', k.replace('\t', ' '), f'({allowed[k]})' if ok else '')
    for k in sorted(set(allowed) - set(miss)):
        print('ALLOWED BUT REACHED', k.replace('\t', ' '), '(drop it from sh6-unreached.txt)')
        bad += 1
    for x in unknown:
        print('UNMAPPED', x)
    # (Once klk has sites, SH6e: a reached site klk doesn't map.)
    started = any(v != '-' for v in klk_col.values())
    # (lspfix: the language server's own, SH6g's: the ten named in
    # LSPFIX_EXEMPT, while klk has no lspfix key.)
    lsp_started = any(k.startswith('lspfix') and v != '-' for k, v in klk_col.items())
    no_klk = [k for k in hit if started and klk_col.get(k, '-') == '-' and (lsp_started or k not in LSPFIX_EXEMPT)]
    for k in no_klk:
        print('NO KLK SITE', k.replace('\t', ' '))
    no_session = sorted(set(kinds) - session_kinds)
    for x in no_session:
        print('FIX KIND IN NO SESSION', x)
    # (The reach is klc's, the reference's: klk's at the same sites is
    # shown only where the ide and fixes forms find its output equal; with
    # --kind klk, klk's own reach by place follows.)
    print(f'sites (klc, the reference, reached them): {len(table)} in the map, {len(hit)} reached, {len(miss)} unreached ({len(miss) - (bad - len(set(allowed) - set(miss)))} allowed), '
          f'{len(unknown)} reached but not in the map; fix kinds {len(kinds)}, {len(kinds) - len(no_session)} offered by a session; '
          f'{sum(lsp_titles.values())} code actions in {len(files)} sessions')
    open(os.path.join(tmp, 'reached.tsv'), 'w').write(''.join(f'{k}\t{v}\n' for k, v in sorted(reached.items())))
    # (klk's lspfix places, SH6g: reached when klk's server offered a title of the key's kind in
    # the same sessions, as klc's are; the key literal isn't in a code action.)
    lsp_hit = set()
    if a.kind == 'klk':
        klk_titles = set()
        for ts in pool(a, files, lambda f: titles(f, a.new)):
            klk_titles.update(ts)
        for rel, lit, pat in LSPFIX:
            if any(re.fullmatch(pat, x) for x in klk_titles):
                line = [i for i, ln in enumerate(open(os.path.join(REPO, rel), errors='replace').read().split('\n'), 1) if lit in ln][0]
                key = table.get(f'{rel}:{line}')
                if key:
                    lsp_hit.add(key.replace('\t', '/', 1))
    klk_bad = klk_reach(a, set(allowed), lsp_hit) if a.kind == 'klk' else 0
    return 1 if bad or unknown or no_klk or no_session or klk_bad else 0


# ---- props ---------------------------------------------------------------------------------------

def form_props(a):
    """Properties of the new side's tools (kept after klc's retirement)."""
    rep = Report('props', a)
    tmp = tmpdir(a, 'props')
    k = a.new
    # fmt: idempotent, and the tokens kept.
    def fmt_one(p):
        rep.n += 1
        text = open(p, 'rb').read()
        r = fmt_stdin(k, text, tmp)
        if r[0] == 101 or b'panicked' in r[2]:
            rep.differ(f'fmt crash {p}', r[2][-200:])
            return
        if r[0] != 0:
            return
        if fmt_stdin(k, r[1], tmp)[1] != r[1]:
            rep.differ(f'fmt idempotence {p}', '')
        f1 = os.path.join(tmp, digest(p.encode()) + '.a.kl')
        f2 = os.path.join(tmp, digest(p.encode()) + '.b.kl')
        open(f1, 'wb').write(text)
        open(f2, 'wb').write(r[1])
        strip = lambda b: re.sub(rb', span: Span \{ lo: \d+, hi: \d+ \}', b'', b).split(b'\n', 1)[-1]
        # (Read whole: klk/check.kl's tokens are 18 MB.)
        t1 = run([k, 'dump-ast', '--tokens', f1], tmp, read=OUT_MAX)[1]
        t2 = run([k, 'dump-ast', '--tokens', f2], tmp, read=OUT_MAX)[1]
        if strip(t1) != strip(t2):
            rep.differ(f'fmt tokens {p}', first_difference(strip(t1), strip(t2)))
    parts = set(a.parts.split(','))
    if 'fmt' in parts:
        pool(a, [p for p in kl_files(a) if p.startswith(REPO)], fmt_one)
    # doc on every program: no crash.
    def doc_one(p):
        rep.n += 1
        d = os.path.join(tmp, 'doc-' + digest(p.encode()))
        r = run([k, 'doc', os.path.basename(p), '-o', d], os.path.dirname(p))
        if r[0] not in (0, 1) or b'panicked' in r[2]:
            rep.differ(f'doc crash {p}', f'status {r[0]} {r[2][-200:]!r}')
        shutil.rmtree(d, ignore_errors=True)
    if 'doc' in parts:
        pool(a, [p for p, _ in prog_jobs(a)], doc_one)
    # The language server: no crash at the generated sessions' positions or
    # on their broken text (no internal error, no klc-panic diagnostic).
    def lsp_one(f):
        rep.n += 1
        r = replay(k, instantiate(f, tmp), tmp)
        if r[0] not in (0, 1) or b'<panic>' in r[3] or b'an internal error' in r[1]:
            rep.differ(f'lsp crash {os.path.relpath(f, HOME)}', f'status {r[0]}')
            if b'an internal error' in r[1]:
                rep.count('sessions with an internal error')
    if 'lsp' in parts:
        pool(a, readable(a, rep, [f for i, f in enumerate(f for f in session_files(a) if '/gen/' in f) if i % a.every == 0]), lsp_one)
    # Rename keeps the program: each rename's edits applied, the IR the
    # same with the new name read as the old (three kinds of name).
    if 'rename' in parts:
        pool(a, [p for i, (p, o) in enumerate(prog_jobs(a, 4 * a.every)) if '--test' not in o and o[o.index('--target') + 1] == 'x86_64-linux' and p.startswith(REPO)], lambda p: rename_prop(a, rep, k, p, tmp))
    return rep.done()


# ---- applyfix: every quick fix applied and the file checked again (KF16) ----------------

# The fixes allowed to fail the check, each with its reason: lines
# `FILE<TAB>TITLE<TAB>WHY<TAB>reason` (FILE relative to the repository, WHY
# `syntax`, `still` or `scope`); `#` starts a comment.
APPLYFIX_KNOWN = os.path.join(REPO, 'klk/tools/applyfix-known.txt')


def applyfix_known():
    out = {}
    if os.path.exists(APPLYFIX_KNOWN):
        for ln in open(APPLYFIX_KNOWN, encoding='utf-8'):
            ln = ln.rstrip('\n')
            if not ln.strip() or ln.startswith('#'):
                continue
            f = ln.split('\t')
            if len(f) != 4 or f[2] not in ('syntax', 'still', 'scope') or not f[3].strip():
                raise SystemExit(f'sh6.py: {APPLYFIX_KNOWN}: a line is FILE<TAB>TITLE<TAB>syntax|still|scope<TAB>reason: {ln!r}')
            out[(f[0], f[1], f[2])] = f[3]
    return out


class FixSession(Live):
    """A live server for applyfix: messages parsed, requests answered by id."""

    def __init__(self, k, tmp, env):
        super().__init__(k, tmp, env)
        self.next_id = 0

    def note(self, method, params):
        return self.send(json.dumps({'jsonrpc': '2.0', 'method': method, 'params': params}).encode())

    def request(self, method, params):
        """(the answer, the messages before it); None when the server
        didn't answer (its end, a timeout)."""
        self.next_id += 1
        rid = f'kf16-{self.next_id}'
        if not self.send(json.dumps({'jsonrpc': '2.0', 'id': rid, 'method': method, 'params': params}).encode()):
            return None
        before = []
        while True:
            m = self.read()
            if m is None or isinstance(m, str):
                return None
            j = json.loads(m)
            if j.get('id') == rid and 'method' not in j:
                return j, before
            before.append(j)

    def settle(self):
        """The messages the server sends before it answers a request after
        the last change (an unknown method: -32601 in both servers)."""
        out = []
        # (Two: a batch may take the first before or after a publish, as
        # Live.sync.)
        for _ in range(2):
            r = self.request('kl/sync', None)
            if r is None:
                return None
            out += r[1]
        return out


def published(msgs, uri):
    """The last diagnostics published for `uri` among `msgs` (None: none)."""
    out = None
    for m in msgs or []:
        if m.get('method') == 'textDocument/publishDiagnostics' and m['params']['uri'] == uri:
            out = m['params']['diagnostics']
    return out


def diag_key(d):
    return (d.get('severity'), d['message'].split('\n')[0])


def parse_errors(k, text, name, tmp):
    """The parser's errors in `text` (`dump-ast` of it as `name`): their
    messages, a list; None if it timed out."""
    d = os.path.join(tmp, 'parse-' + digest(f'{threading.get_ident()} {name}'.encode()))
    fresh(d)
    open(os.path.join(d, name), 'w', encoding='utf-8', newline='').write(text)
    r = run([k, 'dump-ast', name], d, read=OUT_MAX)
    shutil.rmtree(d, ignore_errors=True)
    if r[0] == 'timeout':
        return None
    out = []
    for ln in r[1].split(b'\n'):
        f = ln.split(b' ', 4)
        if len(f) == 5 and f[0] == b'diag' and f[3] == b'error':
            out.append(f[4].decode('utf-8', 'replace'))
    return out


def applyfix_files(a):
    """The repository's .kl files but klk's own (the compiler's modules:
    large, slow to check, and without diagnostics) and lib/prelude.kl (opened
    as a file, its traits clash with the prelude's own, so its fixes name
    the other `PartialOrd`), the guide's, and the probes (--probes)."""
    if a.files:
        return [os.path.abspath(p) for p in a.files]
    klk = os.path.join(REPO, 'klk') + os.sep
    prelude = os.path.join(REPO, 'lib', 'prelude.kl')
    return [p for p in kl_files(a) if not p.startswith(klk) and p != prelude]


def form_applyfix(a):
    """Every quick fix the language server offers, applied and the file
    checked again (the Fable review's 3.3, KF16). A fix fails when its
    edit leaves a syntax error the file didn't have (an error of the
    parser's, by `dump-ast`, that it didn't give before), or the diagnostic
    it fixes is still there (as many with its message as before). The
    known ones, each with its reason, are in applyfix-known.txt; one not
    met fails a full run. Only `--new` runs (klk alone: `--klc build/klc
    --kind klk`)."""
    from urllib.parse import unquote
    rep = Report('applyfix', a)
    tmp = tmpdir(a, 'applyfix')
    k = a.new
    known = applyfix_known()
    met = set()
    lock = threading.Lock()
    files = applyfix_files(a)
    shards = [files[i::a.jobs] for i in range(a.jobs)]

    guide_dir = tmpdir(a, 'guide') + os.sep

    def rel(p):
        # (The guide's programs as `guide/NAME`: kl_files writes them in --tmp.)
        if p.startswith(guide_dir):
            return 'guide/' + p[len(guide_dir):]
        return os.path.relpath(p, REPO) if p.startswith(REPO + os.sep) else p

    def judge(p, title, why, detail):
        key = (rel(p), title, why)
        with lock:
            if key in known:
                met.add(key)
                rep.count(f'known {why}')
            else:
                rep.differ(f'{why} {rel(p)} "{title}"', detail)

    def count(what):
        with lock:
            rep.count(what)

    def path_of(u):
        return unquote(u[len('file://'):])

    def one(s, p):
        """False when the session broke (a harness failure, reported)."""
        with lock:
            rep.n += 1
        # (A session serves many files: each has the time a live session has.)
        s.deadline = time.time() + LIVE_DEADLINE
        try:
            text = open(p, encoding='utf-8', newline='').read()
        except UnicodeDecodeError:
            return True
        uri = uri_of(p)
        s.note('textDocument/didOpen', {'textDocument': {'uri': uri, 'languageId': 'kl', 'version': 1, 'text': text}})
        msgs = s.settle()
        if msgs is None:
            rep.failed(rel(p), 'the server ended at the open')
            return False
        d0 = published(msgs, uri) or []
        count('files with diagnostics' if d0 else 'files without')
        v = 1
        if d0:
            end = {'line': text.count('\n') + 1, 'character': 0}
            r = s.request('textDocument/codeAction', {'textDocument': {'uri': uri}, 'range': {'start': {'line': 0, 'character': 0}, 'end': end},
                                                     'context': {'diagnostics': [], 'only': ['quickfix']}})
            if r is None or 'result' not in r[0]:
                rep.failed(rel(p), f'codeAction: {r and r[0]}')
                return False
            before = {}
            for x in d0:
                before[diag_key(x)] = before.get(diag_key(x), 0) + 1
            parsed0 = None
            for act in r[0]['result'] or []:
                title = act.get('title', '')
                ed = act.get('edit') or {}
                ch = ed.get('changes') or {x['textDocument']['uri']: x['edits'] for x in ed.get('documentChanges') or []}
                count('fixes')
                if not ch:
                    count('fixes without an edit')
                    continue
                texts = {}
                for u, edits in ch.items():
                    if u != uri and not os.path.isfile(path_of(u)):
                        judge(p, title, 'syntax', f'an edit of {u}, which is not a file')
                        texts = None
                        break
                    src = text if u == uri else open(path_of(u), encoding='utf-8', newline='').read()
                    spans = sorted((e['range']['start']['line'], e['range']['start']['character'], e['range']['end']['line'], e['range']['end']['character']) for e in edits)
                    if any((x[2], x[3]) > (y[0], y[1]) for x, y in zip(spans, spans[1:])):
                        judge(p, title, 'syntax', f'overlapping edits in {u}')
                        texts = None
                        break
                    texts[u] = apply_edits(src, edits)
                if texts is None:
                    continue
                # A syntax error the file didn't have.
                bad = None
                for u, t in texts.items():
                    up = p if u == uri else path_of(u)
                    if u == uri:
                        if parsed0 is None:
                            parsed0 = parse_errors(k, text, os.path.basename(p), tmp)
                        was = parsed0
                    else:
                        was = parse_errors(k, open(up, encoding='utf-8', newline='').read(), os.path.basename(up), tmp)
                    now = parse_errors(k, t, os.path.basename(up), tmp)
                    if was is None or now is None:
                        bad = ''
                        break
                    left = list(was)
                    for m in now:
                        if m in left:
                            left.remove(m)
                        elif bad is None:
                            bad = f'{os.path.basename(up)}: {m[:160]}'
                if bad == '':
                    rep.failed(f'{rel(p)} "{title}"', 'dump-ast timed out')
                    continue
                if bad is not None:
                    judge(p, title, 'syntax', bad)
                # The diagnostic it fixes, checked again with the edits.
                fixes = [diag_key(x) for x in act.get('diagnostics') or []]
                others = [u for u in texts if u != uri]
                v += 1
                s.note('textDocument/didChange', {'textDocument': {'uri': uri, 'version': v}, 'contentChanges': [{'text': texts.get(uri, text)}]})
                for u in others:
                    s.note('textDocument/didOpen', {'textDocument': {'uri': u, 'languageId': 'kl', 'version': 1, 'text': texts[u]}})
                msgs = s.settle()
                for u in others:
                    s.note('textDocument/didClose', {'textDocument': {'uri': u}})
                v += 1
                s.note('textDocument/didChange', {'textDocument': {'uri': uri, 'version': v}, 'contentChanges': [{'text': text}]})
                if msgs is None or s.settle() is None:
                    rep.failed(f'{rel(p)} "{title}"', 'the server ended')
                    return False
                d1 = published(msgs, uri)
                if d1 is None:
                    rep.failed(f'{rel(p)} "{title}"', 'no diagnostics published after the edit')
                    continue
                after = {}
                for x in d1:
                    after[diag_key(x)] = after.get(diag_key(x), 0) + 1
                for f in fixes:
                    if after.get(f, 0) >= before.get(f, 0):
                        judge(p, title, 'still', f[1][:160])
                        break
                # (A fix that trades its error for a scope error: a name or a
                # lifetime it left undeclared. KF16b.)
                for kk, nn in after.items():
                    if kk[0] == 1 and ("isn't declared" in kk[1] or 'unknown name' in kk[1]) and nn > before.get(kk, 0):
                        judge(p, title, 'scope', kk[1][:160])
                        break
        s.note('textDocument/didClose', {'textDocument': {'uri': uri}})
        return True

    def shard(fs):
        xdg = os.path.join(tmp, 'xdg-' + digest(fs[0].encode()))
        fresh(xdg)
        s = None
        for p in fs:
            if s is None:
                s = FixSession(k, tmp, env_of({'XDG_CACHE_HOME': xdg}))
                if s.request('initialize', {'processId': None, 'rootUri': None, 'capabilities': {}}) is None or not s.note('initialized', {}):
                    rep.failed(rel(p), 'the server did not start')
                    s.kill()
                    s = None
                    continue
            try:
                ok = one(s, p)
            except (OSError, ValueError, KeyError, TypeError) as e:
                ok = False
                rep.failed(rel(p), f'{type(e).__name__}: {e}')
            if not ok:
                s.kill()
                s = None
        if s is not None:
            s.request('shutdown', None)
            s.note('exit', None)
            s.finish([], True)
        shutil.rmtree(xdg, ignore_errors=True)

    with cf.ThreadPoolExecutor(a.jobs) as ex:
        list(ex.map(shard, [x for x in shards if x]))
    stale = sorted(set(known) - met)
    if stale and a.every == 1 and not a.files:
        for x in stale:
            rep.differ(f'known but not met: {x[2]} {x[0]} "{x[1]}"', known[x])
    elif stale:
        rep.count('known not met (not a full run)', len(stale))
    return rep.done()


def apply_edits(text, edits):
    """Apply LSP text edits (UTF-16 positions) to a text."""
    lines_start = [0] + [i + 1 for i, c in enumerate(text) if c == '\n']

    def off(q):
        ln = q['line']
        if ln >= len(lines_start):
            return len(text)
        s = lines_start[ln]
        e = lines_start[ln + 1] - 1 if ln + 1 < len(lines_start) else len(text)
        units = 0
        for i in range(s, e):
            if units >= q['character']:
                return i
            units += len(text[i].encode('utf-16-le')) // 2
        return e
    es = sorted(((off(e['range']['start']), off(e['range']['end']), e['newText']) for e in edits), reverse=True)
    for lo, hi, t in es:
        text = text[:lo] + t + text[hi:]
    return text


# (Not names to rename to: the lexer's keywords and the contextual ones.)
KEYWORDS = set('fn let var if else while loop for in break continue return struct as true false defer null const enum match box unsafe '
               'trait impl use pub self Self dyn where move mod type extern static'.split())
IDENT = rb'A-Za-z0-9_'


def replace_word(b, old, new):
    """lsp_tests' replace_word: `old` where it is a whole word."""
    return re.sub(rb'(?<![' + IDENT + rb'])' + re.escape(old) + rb'(?![' + IDENT + rb'])', lambda m: new, b)


def has_word(b, w):
    return re.search(rb'(?<![' + IDENT + rb'])' + re.escape(w) + rb'(?![' + IDENT + rb'])', b) is not None


def fresh_name(n, words, seed):
    """A name of n characters found as a word in none of `words`
    (deterministic: from `seed`)."""
    for i in range(1000):
        h = digest(f'{seed}/{i}'.encode())
        c = 'q' + ''.join(ch if ch.isalpha() else chr(ord('a') + int(ch)) for ch in h)
        c = (c * (n // len(c) + 1))[:n]
        if c not in KEYWORDS and not any(has_word(w, c.encode()) for w in words):
            return c
    return None


def rename_prop(a, rep, k, p, tmp):
    """lsp_tests' rename property (rename_all) on a sample of the program's
    tokens: to a fresh name as long (the IR with it read back is the
    original's), longer (the same, numbers masked), and to a name in use
    (if made, it compiles). Programs that don't build are skipped."""
    base_ir = build_ir(k, p, None, tmp)
    if base_ir is None:
        rep.count('rename programs skipped (no IR)')
        return
    text = open(p, encoding='utf-8', errors='replace').read()
    srcs = [text]
    if os.path.basename(p) == 'main.kl':
        d = os.path.dirname(p)
        srcs += [open(os.path.join(d, f), encoding='utf-8', errors='replace').read() for f in sorted(os.listdir(d)) if f.endswith('.kl') and f != 'main.kl']
    words = [t.encode() for t in srcs] + [base_ir]
    names = sorted({t for _, t in tokens(text) if re.match(r'[a-z_][a-z0-9_]*$', t) and len(t) > 1 and t not in KEYWORDS})
    g = Gen(1)
    g.init()
    g.open(uri_of(p), text)
    tried = []
    for o, t in tokens(text)[::7][:16]:
        if not re.match(r'[A-Za-z_]\w*$', t) or t in KEYWORDS:
            continue
        others = [n for n in names if n != t]
        for kind, new in (('same', fresh_name(len(t), words, t)), ('longer', fresh_name(len(t) + 3, words, t + '+')), ('existing', others[int(digest(t.encode()), 16) % len(others)] if others else None)):
            if new is None:
                continue
            # (The uses of what is renamed, first: the rename's edits must
            # be exactly they, review m4.)
            g.at('textDocument/references', uri_of(p), text, o, {'context': {'includeDeclaration': True}})
            g.at('textDocument/rename', uri_of(p), text, o, {'newName': new})
            tried.append((kind, t, new, g.id, o > 0 and text[o - 1] == "'"))
    g.end()
    lf = os.path.join(tmp, 'ren-' + digest(p.encode()) + '.log')
    open(lf, 'wb').write(g.log())
    st, out = replay(k, lf, tmp)[:2]
    answers = {}
    for m in out.split(b'\n'):
        try:
            j = json.loads(m)
        except ValueError:
            continue
        if 'id' in j:
            answers[j['id']] = j
    for kind, old, new, rid, mark in tried:
        rep.n += 1
        ans = answers.get(rid)
        if ans is None or 'error' in ans or not ans.get('result'):
            rep.count(f'rename {kind} refused')
            continue
        res = ans['result']
        changes = res.get('changes') or {c['textDocument']['uri']: c['edits'] for c in res.get('documentChanges', [])}
        # (A lifetime's or a label's rename: klc's references doesn't
        # serve them.)
        known = (os.path.relpath(p, REPO), old) in RENAME_REFS_KNOWN
        bad = 'no references' if mark or known else rename_vs_references(changes, answers.get(rid - 1, {}).get('result'), old, new)
        if bad == 'no references':
            rep.count('rename without references')
        elif bad:
            rep.differ(f'rename {kind} {os.path.relpath(p, REPO)} {old}->{new}', bad)
            continue
        texts = {}
        for u, edits in changes.items():
            from urllib.parse import unquote
            path = unquote(u[len('file://'):])
            texts[path] = apply_edits(open(path, encoding='utf-8', errors='replace').read(), edits)
        ir = build_ir(k, p, texts, tmp)
        if ir is None:
            rep.differ(f'rename {kind} {os.path.relpath(p, REPO)} {old}->{new}', "the renamed program doesn't build")
            continue
        if kind == 'existing':
            # (lsp_tests' rule: a rename to a name in use, if made, compiles;
            # its program is another one.)
            rep.count('rename existing kept')
            continue
        back = replace_word(ir, new.encode(), old.encode())
        # (A shorthand field pattern renamed grows, `W { w }` to `W { q: w }`:
        # columns move then, as for a longer name.)
        grows = any(len(e['newText']) != e['range']['end']['character'] - e['range']['start']['character'] or e['range']['start']['line'] != e['range']['end']['line'] for es in changes.values() for e in es)
        if kind == 'longer' or grows:
            back, base = re.sub(rb'\d+', b'N', back), re.sub(rb'\d+', b'N', base_ir)
        else:
            base = base_ir
        if back != base:
            rep.differ(f'rename {kind} {os.path.relpath(p, REPO)} {old}->{new}', first_difference(base, back))
        else:
            rep.count(f'rename {kind} kept')


# Where klc's rename and references disagree (klc's, found by the m4
# check; SELF_HOSTING_PLAN §61.5): (program, name). The property checks
# the rest of their renames.
RENAME_REFS_KNOWN = {
    # (Empty since KF10, SELF_HOSTING_PLAN §69: klc's references now gives the
    # name's own token where a use is written with more, a struct named in a
    # view type with lifetime arguments (`*Two<'a, 'b>`) or a use through a
    # module of the program's own (`atomic.fence`), and an `impl` header with
    # lifetime arguments (`impl<'a> L<'a>`), as rename edits them.)
}


def rename_vs_references(changes, refs, old, new):
    """A rename's edits against `references` at its position (with the
    declaration): each edit that writes the new name is on a reference, and
    each reference that is written as the old name is under an edit (a
    shorthand field's edit may write more; a `Self` is a reference, not
    renamed). None if they agree, else what differs."""
    if not refs:
        return 'no references'
    key = lambda u, r: (u, r['start']['line'], r['start']['character'], r['end']['line'], r['end']['character'])
    rs = {key(x['uri'], x['range']) for x in refs}
    es = [(u, e) for u, edits in changes.items() for e in edits]
    # (An edit in a file that has no reference at all is another program's use of the renamed
    # module's item, which klc's rename edits too (tests/lsp/rename/other.kl, SH6g): not judged here.)
    ref_files = {k[0] for k in rs}
    for u, e in es:
        if e['newText'] == new and u in ref_files and key(u, e['range']) not in rs:
            return f'an edit on no reference: {key(u, e["range"])}'
    texts = {}
    for r in sorted(rs):
        u, sl, sc = r[0], r[1], r[2]
        if u not in texts:
            from urllib.parse import unquote
            try:
                texts[u] = open(unquote(u[len('file://'):]), encoding='utf-8', errors='replace').read().split('\n')
            except OSError:
                texts[u] = []
        ln = texts[u][sl] if sl < len(texts[u]) else ''
        if r[3] != sl or ln.encode('utf-16-le')[2 * sc:2 * r[4]].decode('utf-16-le', 'replace') != old:
            continue
        if not any(eu == u and (e['range']['start']['line'], e['range']['start']['character']) <= (sl, sc) <= (e['range']['end']['line'], e['range']['end']['character']) for eu, e in es):
            return f'a reference not renamed: {r}'
    return None


def build_ir(k, p, texts, tmp):
    """The program's IR, with some of its files' texts replaced."""
    d = os.path.dirname(p)
    work = os.path.join(tmp, 'ren-' + digest((p + repr(sorted((texts or {}).items()))).encode()))
    if os.path.basename(p) == 'main.kl':
        shutil.copytree(d, work, dirs_exist_ok=True)
    else:
        os.makedirs(work, exist_ok=True)
        shutil.copy(p, work)
    for path, t in (texts or {}).items():
        if os.path.dirname(path) == d or path.startswith(d + os.sep):
            open(os.path.join(work, os.path.relpath(path, d)), 'w').write(t)
    r = run([k, 'build', '--emit-ll', '-o', '-', '--target', 'x86_64-linux', os.path.basename(p)], work)
    shutil.rmtree(work, ignore_errors=True)
    return r[1] if r[0] == 0 else None


# ---- nochange ----------------------------------------------------------------------------------

def cut_section(b, head, end=None):
    i = b.find(b'\n' + head + b'\n')
    if i < 0:
        return b
    if end is None:
        return b[:i + 1]
    j = b.find(b'\n' + end, i + 1)
    return b[:i + 1] + (b[j + 1:] if j >= 0 else b'')


def form_nochange(a):
    """klc's existing dumps byte-identical between --old and --new, and the
    new flags' sections the only difference they make."""
    rep = Report('nochange', a)

    def one(job):
        p, opts = job
        cwd, base = os.path.dirname(p), os.path.basename(p)
        hosted = [o for o in opts if o not in ('--test',)]
        cmds = [['dump-ast', base], ['dump-ast', '--tokens', base], ['dump-ast', '--modules', '--digest-builtin', '--sites', base], ['dump-ast', '--merged', '--digest-builtin', base],
                ['dump-hir'] + opts + [base], ['dump-hir', '--sigs'] + hosted + [base]]
        for c in cmds:
            rep.n += 1
            o = run([a.old] + c, cwd)
            n = run([a.new] + c, cwd)
            if o != n:
                rep.differ(f'{p} {" ".join(c)}', first_difference(o, n))
        # With the new flags, less their section: the same (read whole: the
        # section is at the end of dumps up to 32 MB).
        rep.n += 2
        n = run([a.new, 'dump-hir'] + opts + [base], cwd, read=OUT_MAX)
        f = run([a.new, 'dump-hir', '--fixes'] + opts + [base], cwd, read=OUT_MAX)
        if (f[0], cut_section(f[1], b'fixes'), f[2]) != n:
            rep.differ(f'{p} dump-hir --fixes less its section', first_difference(n, f))
        n = run([a.new, 'dump-ast', base], cwd, read=OUT_MAX)
        f = run([a.new, 'dump-ast', '--fixes', base], cwd, read=OUT_MAX)
        if (f[0], cut_section(f[1], b'fixes'), f[2]) != n:
            rep.differ(f'{p} dump-ast --fixes less its section', first_difference(n, f))
    pool(a, prog_jobs(a), one)
    return rep.done()


# ---- columns: every column of a fixed sample (SH6f2's review, MINOR 3) -----------------------------

COLUMN_METHODS = ['textDocument/hover', 'textDocument/definition', 'textDocument/references', 'textDocument/implementation']


def read_exact(p):
    """A file's text as it is: CR LF and a lone CR kept (no text-mode conversion)."""
    return open(p, encoding='utf-8', errors='replace', newline='').read()


def columns_sweep(g, uri, text, step=1, batch=400):
    """Hover, definition, references (`includeDeclaration` on every other
    column) and implementation at every UTF-16 column of every line of
    `text` (lines split at LF alone, a CR is a column), and one past each
    line's end; then the outline and the semantic tokens."""
    n = 0
    for ln, l in enumerate(text.split('\n')):
        w = len(l.encode('utf-16-le')) // 2
        for ch in list(range(0, w + 1, step)) + [w + 1]:
            for m in COLUMN_METHODS:
                p = {'textDocument': {'uri': uri}, 'position': {'line': ln, 'character': ch}}
                if m.endswith('references'):
                    p['context'] = {'includeDeclaration': ch % 2 == 0}
                n += 1
                g.msg(m, p, True, n % batch == 0)
    g.msg('textDocument/documentSymbol', {'textDocument': {'uri': uri}})
    g.msg('textDocument/semanticTokens/full', {'textDocument': {'uri': uri}})


def astral_of(text):
    """The text with astral and non-ASCII characters in comments, before the
    code on odd lines and after it on even ones (the columns after them move)."""
    out = []
    for i, l in enumerate(text.split('\n')):
        out.append('/*😀𝔘é*/ ' + l if i % 2 else l + ' // 😀𝔘é' if l.strip() else l)
    return '\n'.join(out)


def columns_sessions(stable_every=None):
    """[(name, log bytes)]: the fixed sample (each file swept at every column)
    and the scenarios (unsaved modules, edits between analyses, the module
    before its program, a library file open with unsaved text)."""
    T = os.path.join(REPO, 'tests')
    L = os.path.join(T, 'lsp')
    out = []

    def session(name, build, target=None):
        g = Gen(0)
        g.init(target)
        build(g)
        g.end()
        out.append((name, g.log()))

    def rel(p):
        return os.path.relpath(p, REPO).replace('/', '_')

    def single(p, text=None, tag='', step=1):
        text = read_exact(p) if text is None else text
        session(rel(p) + tag, lambda g: (g.open(uri_of(p), text), columns_sweep(g, uri_of(p), text, step)))

    progs = sorted(d for d in os.listdir(L) if os.path.isfile(os.path.join(L, d, 'main.kl')))
    for f in sorted(f for f in os.listdir(L) if f.endswith('.kl')):
        single(os.path.join(L, f))
    for f in sorted(os.listdir(os.path.join(L, 'sites'))):
        single(os.path.join(L, 'sites', f))
    # The programs of tests/lsp both ways round: the program swept with its
    # modules open, and each module swept with the program open.
    for d in progs:
        dd = os.path.join(L, d)
        main = os.path.join(dd, 'main.kl')
        mods = [os.path.join(dd, f) for f in sorted(os.listdir(dd)) if f.endswith('.kl') and f != 'main.kl']
        texts = {p: read_exact(p) for p in [main] + mods}

        def prog_first(g, main=main, mods=mods, texts=texts):
            for m in mods:
                g.open(uri_of(m), texts[m])
            g.open(uri_of(main), texts[main])
            columns_sweep(g, uri_of(main), texts[main])
        session(f'program {d}/main', prog_first)
        for m in mods:
            def mod_first(g, main=main, m=m, texts=texts):
                g.open(uri_of(main), texts[main])
                g.open(uri_of(m), texts[m])
                columns_sweep(g, uri_of(m), texts[m])
            session(f'module {d}/{os.path.basename(m)}', mod_first)
    # Device files, library files opened as documents, a few failing programs.
    for p in ['hw/irq_ack.kl', 'hw/fields.kl', 'hw/wait_change.kl', 'run/traits_shadow_device.kl', 'run/methods_register.kl']:
        if os.path.exists(os.path.join(T, p)):
            single(os.path.join(T, p))
    for f in ['uart.kl', 'text.kl']:
        single(os.path.join(REPO, 'lib', f))
    # Failing programs and ordinary ones: every Nth file (by name) under 6,000 bytes.
    for d, n in (('fail', 8), ('run', 24)):
        fs = sorted(f for f in os.listdir(os.path.join(T, d)) if f.endswith('.kl') and os.path.getsize(os.path.join(T, d, f)) < 6000)
        if stable_every:
            # (lspgold.py: the files by their path's digest, so that a new test file
            # doesn't move the sample; about the same number.)
            fs = [f for f in fs if int(hashlib.sha256(f'tests/{d}/{f} columns'.encode()).hexdigest()[:8], 16) % stable_every[d] == 0]
        else:
            fs = fs[::max(1, len(fs) // n)][:n]
        for f in fs:
            single(os.path.join(T, d, f))
    # CR LF sent exactly (read with newline=''; the repository's own CR LF file
    # and two programs made CR LF), a lone CR, and astral characters.
    crlf = sorted(f for f in os.listdir(os.path.join(T, 'fmt')) if f.endswith('.kl') and b'\r\n' in open(os.path.join(T, 'fmt', f), 'rb').read())
    for f in crlf[:2]:
        single(os.path.join(T, 'fmt', f), tag=' crlf')
    for d, f in [('traits_review_c', 'main.kl'), ('traits_review_c', 'geo.kl')]:
        p = os.path.join(L, d, f)
        single(p, read_exact(p).replace('\r\n', '\n').replace('\n', '\r\n'), ' as CR LF')
    p = os.path.join(L, 'rename/main.kl')
    single(p, read_exact(p).replace('\n', '\r'), ' as lone CR')
    for d in ['rename/main.kl', 'generics_review/main.kl', 'methods/geo.kl']:
        p = os.path.join(L, d)
        single(p, astral_of(read_exact(p)), ' astral')

    # Scenarios (the review's scen.py).
    def u(p):
        return uri_of(p)
    rn = {f: os.path.join(L, 'rename', f) for f in ('main.kl', 'util.kl', 'other.kl')}
    rt = {f: read_exact(p) for f, p in rn.items()}
    above = '// unsaved\n// lines\n\n'

    def s1(g):
        # A module open with unsaved text (lines above everything: every span moves), a CR LF
        # module, the program; the module not open; workspace symbols.
        g.open(u(rn['util.kl']), above + rt['util.kl'])
        columns_sweep(g, u(rn['util.kl']), above + rt['util.kl'])
        crlf_other = rt['other.kl'].replace('\n', '\r\n')
        g.open(u(rn['other.kl']), crlf_other)
        g.open(u(rn['main.kl']), rt['main.kl'])
        columns_sweep(g, u(rn['main.kl']), rt['main.kl'])
        columns_sweep(g, u(rn['other.kl']), crlf_other)
        g.change(u(rn['util.kl']), rt['util.kl'], 2)
        columns_sweep(g, u(rn['util.kl']), rt['util.kl'])
        g.msg('workspace/symbol', {'query': ''})
        g.msg('workspace/symbol', {'query': 'a'})
    session('scenario unsaved module', s1)

    def s2(g):
        # Edits between analyses: the program, a module opened unsaved, the program changed,
        # the module changed back and closed.
        g.open(u(rn['main.kl']), rt['main.kl'])
        columns_sweep(g, u(rn['main.kl']), rt['main.kl'])
        g.open(u(rn['util.kl']), above + rt['util.kl'])
        columns_sweep(g, u(rn['main.kl']), rt['main.kl'])
        m2 = rt['main.kl'].replace('fn main() {', 'fn extra(x: i64) -> i64 {\n    x + 1\n}\n\nfn main() {\n    let e = extra(2);', 1)
        g.change(u(rn['main.kl']), m2, 2)
        columns_sweep(g, u(rn['main.kl']), m2)
        g.change(u(rn['util.kl']), rt['util.kl'], 2)
        g.msg('textDocument/didClose', {'textDocument': {'uri': u(rn['util.kl'])}}, False)
        columns_sweep(g, u(rn['main.kl']), m2)
        columns_sweep(g, u(rn['util.kl']), rt['util.kl'])
    session('scenario edits between analyses', s2)

    def s3(g):
        # The module before its program (`Files.context`): the program opened, then closed.
        g.open(u(rn['util.kl']), rt['util.kl'])
        columns_sweep(g, u(rn['util.kl']), rt['util.kl'])
        g.open(u(rn['main.kl']), rt['main.kl'])
        columns_sweep(g, u(rn['util.kl']), rt['util.kl'])
        g.msg('textDocument/didClose', {'textDocument': {'uri': u(rn['main.kl'])}}, False)
        columns_sweep(g, u(rn['util.kl']), rt['util.kl'])
    session('scenario module before program', s3)

    def s4(g):
        # The program changed to broken text and back; the target changed.
        g.open(u(rn['main.kl']), rt['main.kl'])
        broken = rt['main.kl'][:len(rt['main.kl']) // 2] + '\n    let = ;\n'
        g.change(u(rn['main.kl']), broken, 2)
        columns_sweep(g, u(rn['main.kl']), broken)
        g.change(u(rn['main.kl']), rt['main.kl'], 3)
        columns_sweep(g, u(rn['main.kl']), rt['main.kl'])
        g.msg('workspace/didChangeConfiguration', {'settings': {'kl': {'target': 'klausscpu-none'}}}, False)
        columns_sweep(g, u(rn['main.kl']), rt['main.kl'])
    session('scenario broken and back, target', s4)

    def s6(g):
        # A library file open with unsaved text, a program using it, the file closed, another library file.
        lt = os.path.join(REPO, 'lib/text.kl')
        lit = os.path.join(REPO, 'lib/iter.kl')
        prog = os.path.join(T, 'run/command_dispatch.kl')
        ltx = above + read_exact(lt)
        g.open(u(lt), ltx)
        columns_sweep(g, u(lt), ltx)
        g.open(u(prog), read_exact(prog))
        columns_sweep(g, u(prog), read_exact(prog))
        g.msg('textDocument/didClose', {'textDocument': {'uri': u(lt)}}, False)
        columns_sweep(g, u(prog), read_exact(prog))
        g.open(u(lit), read_exact(lit))
        columns_sweep(g, u(lit), read_exact(lit))
    session('scenario library file with unsaved text', s6)

    def s7(g):
        # A module using a device of another module's unsaved text, without `use` (devices are
        # global), swept before the program is open, while it is, and after it is closed.
        md = os.path.join(L, 'mods')
        lights = os.path.join(md, 'lights.kl')
        main = os.path.join(md, 'main.kl')
        lt = above + read_exact(lights)
        g.open(u(lights), lt)
        columns_sweep(g, u(lights), lt)
        g.open(u(main), read_exact(main))
        columns_sweep(g, u(lights), lt)
        g.msg('textDocument/didClose', {'textDocument': {'uri': u(main)}}, False)
        columns_sweep(g, u(lights), lt)
    session('scenario device in an unsaved module', s7)
    return out


def form_columns(a):
    """Hover, definition, references and implementation at every column of a
    fixed sample (the tests/lsp programs both ways round, device files, library
    files as documents, failing programs, CR LF, a lone CR, astral characters)
    and of the scenarios (unsaved modules, edits between analyses, the module
    before its program, a library file with unsaved text), through `klc lsp
    --replay`; the semantic tokens and the outline too. `--mask`: as `lsp`.
    A harness failure: a reference that answered none of a session's requests."""
    rep = Report('columns', a)
    tmp = tmpdir(a, 'columns')
    sessions = [x for i, x in enumerate(columns_sessions()) if i % a.every == 0]
    ld = tmpdir(a, 'columns-logs')
    files = []
    for name, data in sessions:
        f = os.path.join(ld, digest(name.encode()) + '.log')
        open(f, 'wb').write(data)
        files.append((name, f))
    rep.count('requests', sum(d.count(b'"id":') for _, d in sessions))

    def one(x):
        name, lf = x
        xdg = os.path.join(tmp, 'xdg-' + digest(name.encode()))

        def go(k):
            fresh(xdg)
            # (Read whole: a masked answer cut at OUT_READ would be compared raw.)
            r = replay(k, lf, tmp, env_of({'XDG_CACHE_HOME': xdg}), read=OUT_MAX)
            return r + (masked_tree(tree(xdg), r[1]),)
        r, _ = both(a, rep, name, go, replay_bad)
        shutil.rmtree(xdg, ignore_errors=True)
        # (A non-empty answer to some request: a sweep of nothing but empty answers judges little.)
        if re.search(rb'"result":\[\{|"result":\{"contents"|"result":\{"uri"', r[1]) is None:
            rep.count('sessions without a non-empty answer')
    pool(a, files, one)
    return rep.done()


# ---- the command line ------------------------------------------------------------------------------

FORMS = {'roles': form_roles, 'fmt': form_fmt, 'fmt-mut': form_fmt_mut, 'md': form_md, 'doc': form_doc, 'doctest': form_doctest, 'test': form_test,
         'buildg': form_buildg, 'gen-board': form_gen_board, 'cli': form_cli, 'ide': form_ide, 'fixes': form_fixes, 'onoff': form_onoff,
         'lsp': form_lsp, 'columns': form_columns, 'lsp-live': form_lsp_live, 'fault': form_fault, 'batch': form_batch, 'stress': form_stress, 'props': form_props, 'applyfix': form_applyfix, 'sites': form_sites,
         'sessions': form_sessions, 'import': form_import, 'nochange': form_nochange}


def add_args(s, name):
    s.add_argument('--klc', default=default_klc())
    s.add_argument('--new', help='the program judged (default: --klc)')
    s.add_argument('--kind', choices=['klc', 'klk'], default='klc', help="the new side's hidden interface (klk: `check --record`, KLK_LSP_FAULT)")
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--probes', type=int, default=None, metavar='N', help="also every Nth probe of SH5's corpus")
    s.add_argument('--jobs', type=int, default=12)
    s.add_argument('--twice', action='store_true')
    s.add_argument('--any-build', action='store_true', help="judge a --new whose klc-tools build-tools.sh didn't build from this tree")
    s.add_argument('--keep', metavar='DIR')
    s.add_argument('--tmp', default=os.path.join(HOME, '.cache/kl-sh6-tmp/run'))
    s.add_argument('--sessions', default=os.path.join(SH6, 'sessions'))
    if name in ('lsp', 'columns', 'lsp-live', 'fault', 'batch'):
        s.add_argument('--mask', default='', metavar='M,M', help="the methods whose answers aren't compared (each `<masked M>`; klc's internal-error answers are)")
    if name == 'sites':
        s.add_argument('--count', action='store_true')
    if name == 'import':
        s.add_argument('--capture', required=True)
        s.add_argument('--logs', required=True)
        s.add_argument('--xdg')
    if name == 'nochange':
        s.add_argument('--old', required=True)
    if name == 'applyfix':
        s.add_argument('files', nargs='*', metavar='FILE', help='only these (a partial run: applyfix-known.txt not judged for stale entries)')
    if name == 'props':
        s.add_argument('--parts', default='fmt,doc,lsp,rename', help='the properties judged (SH6b: fmt alone, before doc and the server are ported)')


def add_parsers(sub):
    for name in FORMS:
        add_args(sub.add_parser('sh6-' + name), name)


def sources_digest():
    """The digest of the sources klk and klc-tools are built from: every
    klk/*.kl, lib/*.kl and runtime/klrt.c, by name and contents (BUILD-INFO's
    `sources`, written by bootstrap/build.sh and klk/tools/build-tools.sh):
    bootstrap/sources_digest.py's."""
    sys.path.insert(0, os.path.join(REPO, 'bootstrap'))
    import sources_digest
    return sources_digest.digest(REPO)


def known_build(a):
    """None if `--new` is klc itself, or klk's `klc` with a `klc-tools` beside
    it that klk/tools/build-tools.sh built from this tree's sources (its
    BUILD-INFO); else why not (SH6b's review, m8.1: every gate runs a known
    klc-tools). `--any-build` skips the check."""
    d = os.path.dirname(a.new)
    if a.new == a.klc or a.any_build or not os.path.exists(os.path.join(d, 'klc-tools')):
        return None
    info = os.path.join(d, 'BUILD-INFO')
    if not os.path.exists(info):
        return f'{d}/klc-tools has no BUILD-INFO: build it with klk/tools/build-tools.sh --out {d} (or --any-build)'
    got = dict(l.split(' ', 1) for l in open(info).read().splitlines() if ' ' in l)
    if got.get('sources') != sources_digest():
        return f'{d}/klc-tools was built from other sources ({info}): rebuild with klk/tools/build-tools.sh (or --any-build)'
    sys.stderr.write(f'sh6.py: {d}: ' + '; '.join(open(info).read().splitlines()) + '\n')
    return None


def run_form(a):
    a.klc = os.path.abspath(a.klc)
    a.new = os.path.abspath(a.new or a.klc)
    why = known_build(a)
    if why:
        print(f'HARNESS {a.cmd}: {why}')
        return 1
    if getattr(a, 'old', None):
        a.old = os.path.abspath(a.old)
    if a.keep:
        a.keep = os.path.abspath(a.keep)
    MASK.update(m for m in getattr(a, 'mask', '').split(',') if m)
    if a.probes is None and a.cmd not in ('sessions',):
        a.probes = 0
    os.makedirs(a.tmp, exist_ok=True)
    return FORMS[a.cmd.removeprefix('sh6-')](a)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest='cmd', required=True)
    for name in FORMS:
        add_args(sub.add_parser(name), name)
    a = ap.parse_args()
    # (klk finds lib/ and the runtime through KLK_LIB, `lib` by default; the
    # forms run in temporary directories. SH6c.)
    if getattr(a, 'kind', None) == 'klk':
        os.environ.setdefault('KLK_LIB', os.path.join(REPO, 'lib'))
    sys.exit(run_form(a))


if __name__ == '__main__':
    main()
