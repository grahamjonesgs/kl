#!/usr/bin/env python3
"""SH6's tools harness (SELF_HOSTING_PLAN.md §61; SH6's design §2, Revision 1), after h2 (§85):
the forms that judge a klc alone, and the generators and drivers the stored-answer tools
(lspgold.py, frozen.py, sh6_compl.py) import. The forms that compared klk's tools with the Rust
klc's, byte for byte (roles, fmt, fmt-mut, md, doc, doctest, test, buildg, gen-board, cli, ide,
fixes, lsp, lsp-live, columns, fault, batch, stress, import, nochange), went with the
Rust klc: their answers are stored (expect.py, lspgold.py, frozen.py; §81).

Every form takes `--klc K` (the klc judged, default build/klc, with klc-tools beside it from
this tree's sources: its BUILD-INFO, unless --any-build), `--every N` (every Nth job), `--jobs N`
and `--keep DIR` (the failing outputs). A form prints one line per failure and a summary, sorted,
without timings (they go to stderr), so a form run twice prints the same. Exit 0 when nothing
fails, 1 on a failure or a harness failure.

  sh6.py props      properties of the tools: rename keeps the IR (three kinds of name), fmt
                    idempotent and keeps the tokens, no crash at every position or on broken
                    text, doc on every program, the language server's kept analyses answer
                    as fresh ones do (`cache`, KLK_LSP_CACHECHECK=1: §89) (`--parts`)
  sh6.py onoff      recording on against off (invariant 15): `dump-ide` against `dump-ide --off`
                    and `check --record` against `check`, the diagnostics byte-identical
  sh6.py applyfix   every quick fix the server offers on the repo's files
                    (klk's own left out) applied and the file checked again:
                    no new syntax error, no new "isn't declared" or "unknown
                    name" (`scope`), no new error at all after a fix of a
                    warning or a lint (`error`), the diagnostic fixed gone;
                    known exceptions in applyfix-known.txt, a reason each
                    (KF16, KF16b, L2)
  sh6.py sites      rewrites klk/tools/sh6-sites.txt from klk's sources (each fix and record
                    site's key, KIND/MODULE:FUNCTION#K, and its place: run it after edits
                    that move klk's lines); fails on a key at two places or not at its place;
                    with --count, klk's own reach by site: --klc run over the corpus and the
                    sessions; unreached sites fail unless allowed in sh6-unreached.txt
  sh6.py sessions   the session generator: logs into --sessions (default
                    ~/.cache/kl-sh6-corpus/sessions)
"""
import argparse
import bisect
import concurrent.futures as cf
import hashlib
import itertools
import json
import os
import platform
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


from klpaths import ON_MAC, as_on_the_pc, children_of, cmdline_of, default_klc, pair_problem  # noqa: E402 (one copy, §81.7)
HOME = os.path.expanduser('~')
SH6 = os.path.join(HOME, '.cache/kl-sh6-corpus')
SH5_CORPUS = os.path.join(HOME, '.cache/kl-sh5-corpus')
SH5_DIGESTS = os.path.join(REPO, 'klk/tools/sh5-corpus.lst')
SITES = os.path.join(REPO, 'klk/tools/sh6-sites.txt')
# The sites `sites --count` may leave unreached, each with its reason.
UNREACHED = os.path.join(REPO, 'klk/tools/sh6-unreached.txt')
# SH6's targeted programs (review M4): each reaches sites the corpus doesn't.
SH6_PROGRAMS = os.path.join(REPO, 'tests/lsp/sites')
TARGETS = ['x86_64-linux', 'klausscpu-linux', 'klausscpu-none']
# The seeded mutants' counts (pinned: a change is seen).
MUT_SEED, MUT_COUNT = 6, 3000
BOARD_MUT_COUNT = 200
# The generated sessions' files are smaller than this (bytes).
SESSION_MAX = 40000


# ---- running -----------------------------------------------------------------------

# The language server's watchdog in every server these harnesses run (C2, SELF_HOSTING_PLAN §107):
# KLK_LSP_WATCHDOG, '0' (off: a loaded machine mustn't stop a worker the stored answers expect to
# finish), or None (unset: the server's default, the adaptive budget; lspgold.py --watchdog
# default). The watchdog's own fixtures set HANG_BUDGET (`hang_env`).
WATCHDOG = '0'
HANG_BUDGET = '2'


KLC_ENV = re.compile(r'^\s*// klc-env: *([A-Za-z_][A-Za-z0-9_]*)=(.*?)\s*$', re.M)


def klc_env(text):
    """klc's own environment that a program's text asks for with its `// klc-env: NAME=VALUE`
    lines (a hidden switch: `KLC_OPEN_FIELDS=1`, SELF_HOSTING_PLAN §161), as expect.py and
    tests/suite.rs read them."""
    return dict(KLC_ENV.findall(text)) if '// klc-env:' in text else {}


def file_env(p):
    """`klc_env` of file P."""
    return klc_env(open(p, encoding='utf-8', errors='replace').read())


def session_env(logf):
    """`klc_env` of the documents a session log (its bytes, or its path) opens, together."""
    data = logf if isinstance(logf, bytes) else open(logf, 'rb').read()
    out = {}
    if b'// klc-env:' not in data:
        return out
    for t, b in read_log(data):
        if t == '>' and b'textDocument/didOpen' in b:
            try:
                out.update(klc_env(json.loads(b)['params']['textDocument']['text']))
            except (ValueError, KeyError, TypeError):
                pass
    return out


def env_of(extra=None, tmp=None):
    e = dict(os.environ)
    for k in ('KLC_LSP_LOG', 'KLC_LSP_FAULT', 'KLK_LSP_FAULT', 'KLC_TEST_CAPTURE', 'KLK_LSP_CACHECHECK', 'KLK_LSP_WATCHDOG'):
        e.pop(k, None)
    if WATCHDOG is not None:
        e['KLK_LSP_WATCHDOG'] = WATCHDOG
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


# ---- roles, fixes, ide, on/off ---------------------------------------------------------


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


def diag_section(out):
    i = out.find(b'\ndiagnostics\n')
    return out[i + 1:] if i >= 0 else out


def form_onoff(a):
    """Recording on against off (invariant 15, the ide recorder only records): `dump-ide` against
    `dump-ide --off` (the server's mode, every library region loaded), everything but the index
    byte-identical; and `check --record --diag-keys` (the recorder without the sites kept) against
    `check --diag-keys`: every diagnostic with its pass's `key` line, the rendered diagnostics and
    the exit status. One klc against itself."""
    rep = Report('onoff', a)

    def one(job):
        p, opts = job
        cwd, base = os.path.dirname(p), os.path.basename(p)
        rep.n += 1
        # (The index runs to 27 MB on klk's modules: read whole, for the diagnostics after it.)
        on = run([a.klc, 'dump-ide'] + opts + [base], cwd, read=OUT_MAX)
        off = run([a.klc, 'dump-ide', '--off'] + opts + [base], cwd)
        on = (on[0], diag_section(on[1]), on[2])
        off = (off[0], diag_section(off[1]), off[2])
        if on != off:
            rep.differ(f'{p} {" ".join(opts)}', first_difference(on, off), on, off)
        on = run([a.klc, 'check', '--record', '--diag-keys'] + opts + [base], cwd)
        off = run([a.klc, 'check', '--diag-keys'] + opts + [base], cwd)
        if on != off:
            rep.differ(f'{p} {" ".join(opts)} check --record', first_difference(on, off), on, off)
    pool(a, ide_jobs(a), one)
    return rep.done()


# ---- fmt -------------------------------------------------------------------------------


def fmt_stdin(k, text, tmp):
    return run([k, 'fmt', '--stdin'], tmp, text)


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


# ---- test, buildg, gen-board ---------------------------------------------------------------


# ---- cli ---------------------------------------------------------------------------------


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


# The fault specs (lsp_log.rs): analysis deaths (the Nth document
# analysis), request deaths before the handler, deaths while the answer is
# written (`write:`, a large one: completion, semantic tokens), two on one
# input. Each must fire in every session it runs on (the reference's
# transcript differs from the session's without a fault), or the job is a
# harness failure.
FAULTS = ['analysis:1', 'analysis:2', 'analysis:1,analysis:2', 'request:textDocument/hover', 'request:textDocument/completion',
          'request:textDocument/documentSymbol', 'request:textDocument/references:2', 'write:textDocument/semanticTokens/full',
          'write:textDocument/completion:2', 'request:textDocument/rename', 'analysis:3,request:textDocument/hover:2']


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
    # R1 (SELF_HOSTING_PLAN §87): requests cancelled later in their batch (given as these groups,
    # as `batch` is: lspgold.py's batch form doesn't regroup it), a cancel of a request answered
    # in an earlier batch, ids compared as JSON values (the string "N" doesn't name the request N).
    st[0] = 0
    K = u('k.kl')
    k_text = 'fn twice(x: i64) -> i64 {\n    x * 2\n}\n\nfn main() {\n    let a = twice(3);\n    print(a);\n    let b = nope_k;\n}\n'
    cn = lambda i: fx_note('$/cancelRequest', {'id': i})  # noqa: E731
    hov = R('textDocument/hover', {**fx_td(K), 'position': {'line': 5, 'character': 9}})
    com = R('textDocument/completion', {**fx_td(K), 'position': {'line': 6, 'character': 10}})
    sym = R('textDocument/documentSymbol', fx_td(K))
    g = [[R('initialize', {'capabilities': {}})], [fx_note('initialized', {}), fx_open(K, k_text)],
         [fx_change(K, 2, {'range': fx_rng(7, 12, 7, 18), 'text': 'twice'}), hov, com, sym, cn(hov['id']), cn(com['id'])],
         [cn(sym['id'])]]
    hov2 = R('textDocument/hover', {**fx_td(K), 'position': {'line': 5, 'character': 13}})
    dfn = {'jsonrpc': '2.0', 'id': 'd1', 'method': 'textDocument/definition', 'params': {**fx_td(K), 'position': {'line': 5, 'character': 13}}}
    g += [[fx_change(K, 3, {'range': fx_rng(7, 17, 7, 17), 'text': '(a)'}), dfn, hov2, cn('d1'), cn(str(hov2['id']))],
          [R('textDocument/hover', {**fx_td(K), 'position': {'line': 6, 'character': 10}}), cn(99)],
          [R('shutdown', None)], [fx_note('exit', None)]]
    out['cancel'] = g
    # A document the checker really crashes on (CRASH_MARK), edited many times (each edit
    # analyses it again: klc fails each analysis and goes on), with a program and its module
    # (the module CRASH_MOD's), requests on all of them, the mark taken out and put back, a
    # close and reopen. (R4b, SELF_HOSTING_PLAN §123: the module has no error of its own until
    # its edit to `worse`, so that the program's error in its own file makes the module fall back
    # to its own analysis, decision 9 (b), which publish makes as q.kl is opened, and dies in;
    # with an error of its own the program's analysis answers it and CRASH_MOD's death point is
    # never reached. A request that is the first to make the module's own analysis, and dies in
    # it, is `crash_req`'s, below.)
    st[0] = 0
    X, P, Q = u('x.kl'), u('prog.kl'), u('q.kl')
    x_text = '// ' + CRASH_MARK + '\nfn main() {\n    let v = nope_x;\n}\n'
    q_text = '// ' + CRASH_MOD + '\npub fn three() -> i64 {\n    3 + 10000\n}\n'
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
    # A request the first to make a module's own analysis, and dying in it (R4b's review, m3,
    # SELF_HOSTING_PLAN §123.8): qr.kl (CRASH_MOD's) is a module of two open programs, pr.kl
    # (its program: it sorts first) and pr2.kl. Both clean: qr.kl's requests are answered from
    # pr.kl's analysis, viewed (a completion's probe too: the probe specs' failed probe under a
    # view, the review's m4). pr.kl given an unknown name: its analysis stops early and shows
    # nothing of qr.kl, but pr2.kl's shows qr.kl whole, so publish doesn't make qr.kl's own
    # analysis (9 (b)'s fallback skipped); the hover after it is the first to make it (lsp_server
    # `viewed`), and CRASH_MOD's death is there. Then pr.kl fixed: qr.kl viewed again.
    st[0] = 0
    PR, PR2, QR = u('pr.kl'), u('pr2.kl'), u('qr.kl')
    qr_text = '// ' + CRASH_MOD + '\npub struct Q {\n    pub n: i64,\n}\n\npub fn three(q: Q) -> i64 {\n    q.n + 3\n}\n'
    pr_text = 'use qr;\n\nfn main() {\n    print(qr.three(qr.Q { n: 1 }));\n}\n'
    pr2_text = 'use qr;\n\nfn main() {\n    print(qr.three(qr.Q { n: 2 }) + 1);\n}\n'
    pr_bad = pr_text.replace('}));\n}\n', '}));\n    let w = nope_p;\n}\n')
    open(os.path.join(p, 'qr.kl'), 'w').write(qr_text)
    hq = lambda: R('textDocument/hover', {**fx_td(QR), 'position': {'line': 5, 'character': 8}})  # noqa: E731
    g = [[R('initialize', {'capabilities': {}})], [fx_note('initialized', {})],
         [fx_open(PR, pr_text)], [fx_open(PR2, pr2_text)], [fx_open(QR, qr_text)],
         [R('textDocument/completion', {**fx_td(QR), 'position': {'line': 6, 'character': 6}})], [hq()],
         [fx_change(PR, 2, {'text': pr_bad})], [hq()], [R('textDocument/documentSymbol', fx_td(QR))],
         [fx_change(PR, 3, {'text': pr_text})], [hq()],
         [R('shutdown', None)], [fx_note('exit', None)]]
    out['crash_req'] = g
    # C1 (SELF_HOSTING_PLAN §102): the Fable probe p10's sequence, a worker killed as it starts a
    # large didChange (`notify:`), and a didOpen and a didClose to kill in too. After one death the
    # message is given again (the base's transcript: documentSymbol shows added_in_v2); after two
    # it is dropped (the lost paths). The ranged change keeps a lost edit lost; the whole text
    # (version 4) ends it; E is closed and reopened, as a lost didOpen's message asks.
    # The C1 review's MAJOR-1: D's texts want formatting (`( )`), and the formatting and rename
    # after the p10 change are made from the text the server holds: after a lost edit, none (no
    # edit of a lost document).
    st[0] = 0
    D, E = u('lost.kl'), u('lost_e.kl')
    pad = '// pad pad pad pad pad pad pad pad pad pad pad pad pad pad pad pad\n' * 3000
    v2 = 'fn added_in_v2( ) {}\nfn main() {}\n' + pad
    e_text = 'fn main() {\n    let e = nope_e;\n}\n'
    fmt_opts = {'options': {'tabSize': 4, 'insertSpaces': True}}
    ms = [R('initialize', {'capabilities': {}}), fx_note('initialized', {}), fx_open(D, 'fn main( ) {}\n'),
          R('textDocument/documentSymbol', fx_td(D)),
          fx_change(D, 2, {'text': v2}), R('textDocument/documentSymbol', fx_td(D)),
          R('textDocument/formatting', {**fx_td(D), **fmt_opts}),
          R('textDocument/rename', {**fx_td(D), 'position': {'line': 0, 'character': 4}, 'newName': 'renamed_v2'}),
          fx_open(E, e_text), R('textDocument/documentSymbol', fx_td(E)),
          R('textDocument/hover', {**fx_td(E), 'position': {'line': 1, 'character': 8}}),
          fx_change(D, 3, {'range': fx_rng(0, 0, 0, 0), 'text': 'fn ranged() {}\n'}), R('textDocument/documentSymbol', fx_td(D)),
          fx_note('textDocument/didClose', fx_td(E)), R('textDocument/documentSymbol', fx_td(E)),
          fx_open(E, e_text, 2), R('textDocument/documentSymbol', fx_td(E)),
          fx_change(D, 4, {'text': 'fn added_in_v4() {}\nfn main() {}\n'}), R('textDocument/documentSymbol', fx_td(D)),
          fx_note('textDocument/didClose', fx_td(D)), R('textDocument/documentSymbol', fx_td(D)),
          R('textDocument/documentSymbol', fx_td(E)), R('shutdown', None), fx_note('exit', None)]
    out['lost'] = [[m] for m in ms]
    # C1's review fix-up: R3's lost module and lost program, and a lost didOpen ended by the next
    # whole-text change (MINOR-1). LM is a module of LP, open with unsaved text; each is lost in
    # turn (FIXTURE_FAULTS). The renames from LP edit LM (before and after LM's v2); the
    # formatting and code actions ask about the lost one.
    st[0] = 0
    LP, LM = u('lostp.kl'), u('lostm.kl')
    lm_disk = 'pub fn twice(x: i64) -> i64 {\n    x * 2\n}\n'
    lm_open = 'pub fn twice(x: i64) -> i64 {\n    x * bad_open\n}\n'
    lm_v2 = 'pub fn twice(x: i64) -> i64 {\n    x * 2\n}\npub fn extra( ) -> i64 { nope_v2 }\n'
    lp_text = 'use lostm;\n\nfn main() {\n    let a = lostm.twice(3);\n    print(a);\n}\n'
    lp_v2 = lp_text + '\nfn more( ) { let z = nope_main; }\n'
    open(os.path.join(p, 'lostm.kl'), 'w').write(lm_disk)
    open(os.path.join(p, 'lostp.kl'), 'w').write(lp_text)
    hover_p = {**fx_td(LP), 'position': {'line': 3, 'character': 18}}
    rename_p = {**fx_td(LP), 'position': {'line': 3, 'character': 18}, 'newName': 'double'}
    ms = [R('initialize', {'capabilities': {}}), fx_note('initialized', {}), fx_open(LP, lp_text), fx_open(LM, lm_open),
          R('textDocument/documentSymbol', fx_td(LM)), R('textDocument/rename', rename_p),
          fx_change(LM, 2, {'text': lm_v2}), R('textDocument/documentSymbol', fx_td(LM)),
          R('textDocument/hover', hover_p), R('textDocument/formatting', {**fx_td(LM), **fmt_opts}),
          R('textDocument/codeAction', {**fx_td(LM), 'range': fx_rng(0, 0, 4, 0), 'context': {'diagnostics': []}}),
          R('textDocument/rename', rename_p),
          fx_change(LP, 2, {'text': lp_v2}), R('textDocument/documentSymbol', fx_td(LP)),
          R('textDocument/formatting', {**fx_td(LP), **fmt_opts}),
          fx_change(LM, 3, {'range': fx_rng(0, 0, 0, 0), 'text': '// x\n'}),
          fx_change(LM, 4, {'text': lm_disk}), R('textDocument/documentSymbol', fx_td(LM)), R('textDocument/hover', hover_p),
          fx_change(LP, 3, {'text': lp_text}), R('textDocument/documentSymbol', fx_td(LP)),
          R('shutdown', None), fx_note('exit', None)]
    out['lost_r3'] = [[m] for m in ms]
    # C2 (SELF_HOSTING_PLAN §107): the watchdog. A program H, a program HP and its module HM (R3:
    # HM's own analysis is made for the requests about it). FIXTURE_FAULTS' `hang:` specs stop
    # H's analysis (it is failed at that text, through the later changes of other documents,
    # until H's own change), HM's in a request (the request given again), a request and a
    # didChange; each run with the watchdog at HANG_BUDGET seconds.
    # (Its files in a directory of its own, TMP/fx/h: a rename's probes in the other fixtures read
    # every .kl file beside their documents, so files added to TMP/fx/p would renumber them.)
    st[0] = 0
    hd = os.path.join(tmp, 'fx', 'h')
    os.makedirs(hd, exist_ok=True)
    H, HP, HM = ('file://' + os.path.join(hd, x) for x in ('hang.kl', 'hangp.kl', 'hangm.kl'))
    h_text = 'fn helper(x: i64) -> i64 {\n    x + 1\n}\n\nfn main() {\n    let h = nope_h;\n    print(helper(2));\n}\n'
    hm_text = 'pub fn twice(x: i64) -> i64 {\n    x * 2\n}\n'
    hp_text = 'use hangm;\n\nfn main() {\n    print(hangm.twice(3));\n    let p = nope_p;\n}\n'
    open(os.path.join(hd, 'hangm.kl'), 'w').write(hm_text)
    open(os.path.join(hd, 'hangp.kl'), 'w').write(hp_text)
    hover_h = {**fx_td(H), 'position': {'line': 6, 'character': 11}}
    ms = [R('initialize', {'capabilities': {}}), fx_note('initialized', {}), fx_open(H, h_text),
          R('textDocument/documentSymbol', fx_td(H)), R('textDocument/hover', hover_h),
          fx_open(HP, hp_text), fx_open(HM, hm_text),
          R('textDocument/documentSymbol', fx_td(HM)), R('textDocument/hover', {**fx_td(HM), 'position': {'line': 0, 'character': 8}}),
          fx_change(HP, 2, {'range': fx_rng(4, 12, 4, 18), 'text': 'zzz_p'}), R('textDocument/documentSymbol', fx_td(H)),
          fx_change(H, 2, {'range': fx_rng(5, 12, 5, 18), 'text': 'helper(1)'}), R('textDocument/documentSymbol', fx_td(H)),
          R('textDocument/hover', hover_h), fx_note('textDocument/didClose', fx_td(HM)),
          R('shutdown', None), fx_note('exit', None)]
    out['hang'] = [[m] for m in ms]
    # C3 (SELF_HOSTING_PLAN §112): the lazy restore. Programs ZP (using the modules ZM1 and ZM2,
    # ZM2 using ZD, on the disk only) and ZU, then ZQ (using ZM2). Three hovers the deaths
    # (FIXTURE_FAULTS' `request:textDocument/hover:N`): after the first only programs were
    # analysed, so the restore makes nothing, and ZM1's open makes both programs' analyses in its
    # publish (restored ones, made at their first use: `restore:` deaths there); after the second
    # the modules' own analyses are given back too (ZP's made in the restore, by their
    # `program_of`), and ZM1's documentSymbol makes its own (a restored one, in a request), and its
    # edit drops ZM2's (which read ZM1's text); after the third ZM2's analysis is one made with ZP
    # as its program, which ZP's edit (ZM2 no longer used) left unchecked: the restore's
    # `program_of` chooses ZQ, so it is made in the restore. (Its files in TMP/fx/z, as the hang
    # fixture's in TMP/fx/h.)
    st[0] = 0
    zd = os.path.join(tmp, 'fx', 'z')
    os.makedirs(zd, exist_ok=True)
    ZP, ZU, ZQ, ZM1, ZM2 = ('file://' + os.path.join(zd, x) for x in ('zp.kl', 'zu.kl', 'zq.kl', 'zm1.kl', 'zm2.kl'))
    zp_text = 'use zm1;\nuse zm2;\n\nfn main() {\n    print(zm1.f(1) + zm2.g(2));\n}\n'
    zp_v2 = 'use zm1;\n\nfn main() {\n    print(zm1.f(1));\n}\n'
    zu_text = 'fn main() {\n    let u = nope_u;\n}\n'
    zq_text = 'use zm2;\n\nfn main() {\n    print(zm2.g(3));\n}\n'
    zm1_text = 'pub fn f(x: i64) -> i64 {\n    x + 1\n}\n'
    zm1_v2 = 'pub fn f(x: i64) -> i64 {\n    x + nope_m1\n}\n'
    zm2_text = 'use zd;\n\npub fn g(x: i64) -> i64 {\n    zd.h(x) * 2\n}\n'
    for n, t in (('zp.kl', zp_text), ('zu.kl', zu_text), ('zq.kl', zq_text), ('zm1.kl', zm1_text), ('zm2.kl', zm2_text),
                 ('zd.kl', 'pub fn h(x: i64) -> i64 {\n    x\n}\n')):
        open(os.path.join(zd, n), 'w').write(t)
    hover_zp = {**fx_td(ZP), 'position': {'line': 4, 'character': 15}}
    ms = [R('initialize', {'capabilities': {}}), fx_note('initialized', {}), fx_open(ZP, zp_text), fx_open(ZU, zu_text),
          R('textDocument/hover', hover_zp),
          fx_open(ZM1, zm1_text), fx_open(ZM2, zm2_text),
          R('textDocument/documentSymbol', fx_td(ZM2)), R('textDocument/documentSymbol', fx_td(ZM1)),
          R('textDocument/hover', hover_zp),
          R('textDocument/documentSymbol', fx_td(ZM1)),
          fx_change(ZM1, 2, {'text': zm1_v2}), R('textDocument/documentSymbol', fx_td(ZM2)),
          fx_open(ZQ, zq_text), fx_change(ZP, 2, {'text': zp_v2}),
          R('textDocument/hover', hover_zp),
          R('textDocument/documentSymbol', fx_td(ZM2)), R('textDocument/hover', {**fx_td(ZM2), 'position': {'line': 3, 'character': 7}}),
          R('textDocument/documentSymbol', fx_td(ZU)),
          R('shutdown', None), fx_note('exit', None)]
    out['lazy'] = [[m] for m in ms]
    return out


def workers_of(pid):
    """The language server workers (`klc-tools lsp --worker`) under process `pid` (`klc lsp` runs
    `klc-tools lsp`, the supervisor, which runs them)."""
    out, todo = [], [pid]
    while todo:
        for c in children_of(todo.pop()):
            todo.append(c)
            if ' --worker' in (cmdline_of(c) or ''):
                out.append(c)
    return out


def task_files(pid, name):
    """Each thread's /proc/PID/task/TID/NAME, read (a thread gone or unreadable: left out)."""
    out = []
    try:
        tids = os.listdir(f'/proc/{pid}/task')
    except OSError:
        return out
    for t in tids:
        try:
            with open(f'/proc/{pid}/task/{t}/{name}') as f:
                out.append(f.read())
        except OSError:
            pass
    return out


# `read`'s syscall number, as /proc/PID/task/TID/syscall gives it, by `platform.machine()`: x86_64's
# own table, and asm-generic's (aarch64, riscv64, loongarch64, the board's klausscpu). Elsewhere
# `worker_waits` raises (the R5 review's n3), so the fixture fails saying why, never drifts.
READ_SYSCALL = {'x86_64': '0', 'aarch64': '63', 'riscv64': '63', 'loongarch64': '63', 'klausscpu': '63'}


def worker_waits(pid):
    """Is the worker `pid` waiting for a batch: one of its threads blocked reading its input (fd
    0)? The worker reads fd 0 only after saying `B` (lsp.kl `worker`: a batch is written whole,
    with its end), so then it has no batch, and a SIGSTOP lands between batches (§130). Reading
    `syscall` needs ptrace access to the worker (the test's grandchild: Yama's scope 1 allows it;
    scope 2 or 3 make the wait fail, loudly, as `<the worker never waited for a batch>`)."""
    if ON_MAC:
        # (Nothing tells what a thread waits in without a debugger's permission: 0.5 s after the
        # last answer the worker has asked for its next batch.)
        time.sleep(0.5)
        return True
    nr = READ_SYSCALL.get(platform.machine())
    if nr is None:
        raise RuntimeError(f'sh6.py worker_waits: read\'s syscall number on {platform.machine()} is unknown (READ_SYSCALL)')
    for x in task_files(pid, 'syscall'):
        f = x.split()
        # (The syscall's number, then its first argument: the descriptor.)
        if len(f) >= 2 and f[0] == nr and f[1] == '0x0':
            return True
    return False


def all_stopped(pid):
    """Has every thread of process `pid` stopped (state `T`)?"""
    if ON_MAC:
        return subprocess.run(['ps', '-o', 'state=', '-p', str(pid)], capture_output=True, text=True).stdout.startswith('T')
    sts = [x[x.rindex(')') + 2] for x in task_files(pid, 'stat') if ')' in x]
    return bool(sts) and all(c == 'T' for c in sts)


def wait_for(cond, secs):
    end = time.time() + secs
    while time.time() < end:
        if cond():
            return True
        time.sleep(0.002)
    return cond()


def sigstop_session(k, tmp, env):
    """C2's SIGSTOP fixture (SELF_HOSTING_PLAN §107): a live server with the watchdog at
    HANG_BUDGET s, a document opened and published (lockstep), then its worker stopped (SIGSTOP,
    by its PID: the server's own child) while it waits for a batch (`worker_waits`), and, once
    every thread of it has stopped (`all_stopped`), a hover sent (§130). The
    watchdog must stop the worker (SIGKILL) and a new one answer the hover as the old one would
    have, within the budget and 2 s. Then a documentSymbol, shutdown and exit. (status,
    transcript, stderr, the hover's answer time in s or None, the number of workers seen.)"""
    d = 'file://' + os.path.join(tmp, 'stop.kl')
    text = 'fn helper(x: i64) -> i64 {\n    x + 1\n}\n\nfn main() {\n    let s = nope_s;\n    print(helper(2));\n}\n'
    e = dict(env)
    e['KLK_LSP_WATCHDOG'] = HANG_BUDGET
    s = Live(k, tmp, e)
    out = []
    seconds = None
    workers = 0
    st = [0]

    def step(m):
        out.append(b'== ' + m['method'].encode())
        return s.send(json.dumps(m).encode()) and s.sync(out)
    ok = all(step(m) for m in [fx_req(st, 'initialize', {'capabilities': {}}), fx_note('initialized', {}), fx_open(d, text)])
    if ok:
        ws = workers_of(s.p.pid)
        workers = len(ws)
        if workers == 1:
            # (§130, the int13 flake of §126: klk works on a thread of its own (stacklimit.kl),
            # and a SIGSTOP stops that thread only once the main thread, which waits for it, has
            # taken the signal. A hover sent at once could be read and begun first, under load,
            # and the stop then taken for one in the hover (or in the sync's batch, if the
            # worker hadn't finished it). So the worker is stopped only while it waits for a
            # batch, and the hover sent only once every thread has stopped.)
            if not wait_for(lambda: worker_waits(ws[0]), 30):
                out.append(b'<the worker never waited for a batch>')
            os.kill(ws[0], signal.SIGSTOP)
            if not wait_for(lambda: all_stopped(ws[0]), 30):
                out.append(b'<the worker never stopped>')
            out.append(b'== SIGSTOP')
            hov = fx_req(st, 'textDocument/hover', {**fx_td(d), 'position': {'line': 6, 'character': 11}})
            out.append(b'== textDocument/hover')
            t0 = time.time()
            if s.send(json.dumps(hov).encode()):
                while True:
                    m = s.read(60)
                    if m is None or isinstance(m, str):
                        out.append(f'<{m or "eof"}>'.encode())
                        ok = False
                        break
                    out.append(masked(norm_version(m), s.ids))
                    if json.loads(m).get('id') == hov['id']:
                        seconds = time.time() - t0
                        break
            else:
                ok = False
            ok = ok and s.sync(out)
        else:
            ok = False
    if ok:
        ok = step(fx_req(st, 'textDocument/documentSymbol', fx_td(d))) and step(fx_req(st, 'shutdown', None))
    if ok:
        out.append(b'== exit')
        s.send(json.dumps(fx_note('exit', None)).encode())
    status, err, _ = s.finish(out, True)
    return status, b'\n'.join(out), err, seconds, workers


# R5's fixture (SELF_HOSTING_PLAN §130, §134): klk's own `stale:N[:K]` (abandoned in the analysis,
# at its cancel point K: 1 after the front end, 2 after the walks, 3 in the ownership stages, after
# their first function, 4 after them; `stale:N` is K 1) and `stale_start:N` (before it starts),
# each in a variant of the fixture (`stale_groups`): (variant, spec). In 'plain' and 'borrow' the
# 3rd analysis a publish makes is the program's after the module's edit to v2, whose last analysis
# read the module (`Doc.seen`); in 'unseen' the 2nd is, its first, so only its own lookups
# (lsp_base.kl `reading_from`) find the module's news.
#
# 'loops' (the R5b review's m1, §134.8): `stale:3:3:J` stops the program's analysis at point 3's
# Jth ask, one in the ownership stages' pass 1 and one in pass 2 (the stderr line KLK_LSP_STATS
# gives says which loop and which ask: if the library's functions change, the record shows the
# stop moved and J is chosen again). Its program has an xpart function's callers (pass 2), held
# results, a view struct and drops, and the requests after the abandon ask for the texts the
# ownership stages make (held, dropped, the graphs' notes), then a later publish. pipeline.kl
# `stages` holds a stopped run to its exits (nothing run after the stop, `graph.REC` put back): in
# 'loops' v2's error is a borrow error, so the borrow check and pass 2 run; in 'loops_own' an
# ownership run's error, so pass 1 runs without the borrow check, with `graph.REC` narrowed, and
# there is no pass 2.
STALE_SPECS = [('plain', 'stale:3'), ('plain', 'stale_start:3'), ('borrow', 'stale:3:2'), ('borrow', 'stale:3:3'),
               ('borrow', 'stale:3:4'), ('unseen', 'stale:2'), ('loops', 'stale:3:3:215'),
               ('loops', 'stale:3:3:287'), ('loops_own', 'stale:3:3:215')]
STALE_MARK = 'kl/stale-mark'

# 'loops': the module M, its v2 (a borrow error) and v3, and the program P (the xpart fixture's
# lexer, drops and a view; `use m`).
LOOPS_M1 = 'pub fn twice(x: i64) -> i64 {\n    x * 2\n}\n\npub fn label(n: i64) -> String {\n    let s = format("n=", n);\n    s\n}\n'
LOOPS_M2 = LOOPS_M1 + ('\nstruct Hold {\n    v: [dyn]i64,\n}\n\nfn held() -> i64 {\n    var b = Hold { v: [] };\n    let r = &b.v;\n'
                       '    b.v = [];\n    r.len\n}\n')
LOOPS_M3 = LOOPS_M1 + '// v3\n'
LOOPS_OWN_M2 = LOOPS_M1 + '\nfn keep(v: *[dyn]str, s: str) {\n    v.push(s);\n}\n'
LOOPS_P1 = '''use m;

struct Lexer<'a> {
    src: str,
    pos: i64,
    peeked: Option<str>,
}

impl Lexer {
    fn next_word(var self) -> Option<str> {
        if self.pos >= self.src.len {
            return None;
        }
        let s = self.pos;
        self.pos += 1;
        Some(self.src[s..s + 1])
    }

    fn peek(var self) -> Option<str> {
        if self.peeked.is_none() {
            self.peeked = self.next_word();
        }
        self.peeked
    }
}

fn first(lx: *Lexer) -> str {
    lx.peek().unwrap()
}

fn names() -> i64 {
    var v: [dyn]String = [];
    v.push(format("a"));
    let w = &v;
    w.len
}

fn main() {
    let t = format("ab");
    var lx = Lexer { src: t, pos: 0, peeked: None };
    let l = m.label(m.twice(2));
    print(first(&lx), lx.peek().unwrap(), l, names(), "\\n");
}
'''
# The positions 'loops' asks about after the abandon (line, character): in P the held results
# (`peek`, `first`), the dropped values and the views (`names`, `main`); in M `label`'s.
LOOPS_P_AT = [(19, 8), (26, 4), (27, 8), (33, 8), (34, 8), (39, 8), (40, 8), (41, 8), (10, 8)]
LOOPS_M_AT = [(5, 8), (4, 8)]


def stale_groups(tmp, variant='plain'):
    """R5's fixture's documents and messages: a module M (opened first, so its publish analyses it
    alone) and its program P; M edited to v2 with a request needing no analysis (STALE_MARK,
    answered -32601) in the same group; then M edited to v3 (the error gone); then requests about
    both. Each group one batch. v2 holds the error the abandoned publish would have shown: in
    'plain' an unknown name (the front end's), in 'borrow' a borrow error (the ownership stages':
    every cancel point is reached). In 'unseen' P is opened in v2's group, so its analysis there
    is its first. (groups, the index of the v2 group.)"""
    m_uri = 'file://' + os.path.join(tmp, 'stale', 'm.kl')
    p_uri = 'file://' + os.path.join(tmp, 'stale', 'main.kl')
    m1 = 'pub fn twice(x: i64) -> i64 {\n    x * 2\n}\n'
    if variant in ('loops', 'loops_own'):
        return loops_groups(m_uri, p_uri, LOOPS_M2 if variant == 'loops' else LOOPS_OWN_M2)
    if variant == 'borrow':
        m2 = ('pub fn twice(x: i64) -> i64 {\n    x * 2 + held()\n}\n\nstruct Hold {\n    v: [dyn]i64,\n}\n\n'
              'fn held() -> i64 {\n    var b = Hold { v: [] };\n    let r = &b.v;\n    b.v = [];\n    r.len\n}\n')
    else:
        m2 = 'pub fn twice(x: i64) -> i64 {\n    x * 2 + nope_v2\n}\n'
    m3 = 'pub fn twice(x: i64) -> i64 {\n    // v3\n    x * 2\n}\n'
    p1 = 'use m;\n\nfn main() {\n    print(m.twice(2));\n}\n'
    st = [0]
    # (The requests' ids in the order they are sent: `initialize` first.)
    init = [[fx_req(st, 'initialize', {'capabilities': {}})], [fx_note('initialized', {})]]
    opens = [[fx_open(m_uri, m1)], [fx_open(p_uri, p1)]]
    v2 = [fx_change(m_uri, 2, {'text': m2}), fx_req(st, STALE_MARK, None)]
    if variant == 'unseen':
        opens = [[fx_open(m_uri, m1)]]
        v2 = [fx_open(p_uri, p1)] + v2
    groups = init + opens + [
              v2,
              [fx_change(m_uri, 3, {'text': m3})],
              [fx_req(st, 'textDocument/hover', {**fx_td(p_uri), 'position': {'line': 3, 'character': 14}})],
              [fx_req(st, 'textDocument/hover', {**fx_td(m_uri), 'position': {'line': 2, 'character': 4}})],
              [fx_req(st, 'textDocument/documentSymbol', fx_td(m_uri))], [fx_req(st, 'textDocument/documentSymbol', fx_td(p_uri))],
              [fx_req(st, 'shutdown', None)], [fx_note('exit', None)]]
    return groups, 2 + len(opens)


def loops_groups(m_uri, p_uri, m2):
    """`stale_groups` for 'loops' and 'loops_own' (the R5b review's m1; M's v2 `m2`): as the
    others', with the requests about the texts the ownership stages make, in one batch after
    v3's."""
    st = [0]
    init = [[fx_req(st, 'initialize', {'capabilities': {}})], [fx_note('initialized', {})]]
    opens = [[fx_open(m_uri, LOOPS_M1)], [fx_open(p_uri, LOOPS_P1)]]
    v2 = [fx_change(m_uri, 2, {'text': m2}), fx_req(st, STALE_MARK, None)]
    asks = [fx_req(st, 'textDocument/hover', {**fx_td(p_uri), 'position': {'line': ln, 'character': ch}}) for ln, ch in LOOPS_P_AT]
    asks += [fx_req(st, 'textDocument/hover', {**fx_td(m_uri), 'position': {'line': ln, 'character': ch}}) for ln, ch in LOOPS_M_AT]
    asks += [fx_req(st, 'textDocument/documentSymbol', fx_td(p_uri)), fx_req(st, 'textDocument/documentSymbol', fx_td(m_uri))]
    groups = init + opens + [v2, [fx_change(m_uri, 3, {'text': LOOPS_M3})], asks,
                             [fx_req(st, 'shutdown', None)], [fx_note('exit', None)]]
    return groups, 2 + len(opens)


def stale_session(k, tmp, env, spec, variant='plain'):
    """R5's fixture live (SELF_HOSTING_PLAN §130), each group written at once. With a `stale` spec
    (KLK_LSP_FAULT), the v3 edit is sent as soon as the v2 group's mark is answered: the worker
    is then in that batch's publish, whose analysis (the 3rd) waits for the supervisor's news of
    the v3 edit and is abandoned, so v2 is never published. Without (`spec` ''), every group is
    followed by the syncs (lockstep): the base, which publishes v2. KLK_LSP_STATS=1 says each
    abandon on stderr. (status, transcript, stderr.)"""
    groups, at = stale_groups(tmp, variant)
    os.makedirs(os.path.join(tmp, 'stale'), exist_ok=True)
    e = dict(env)
    e['KLK_LSP_STATS'] = '1'
    if spec:
        e['KLK_LSP_FAULT'] = spec
    s = Live(k, tmp, e)
    s.ids = {}
    out = []
    ok = True
    for gi, g in enumerate(groups):
        for m in g:
            out.append(b'== ' + m['method'].encode())
        bodies = [json.dumps(m, ensure_ascii=False, separators=(',', ':')).encode() for m in g]
        if not write_all(s.p.stdin.fileno(), b''.join(frame(b) for b in bodies), s.deadline):
            out.append(b'<unsent>')
            ok = False
            break
        if any(m.get('method') == 'exit' for m in g):
            break
        if spec and gi == at:
            mark = g[-1]['id']
            while True:
                m = s.read(120)
                if m is None or isinstance(m, str):
                    out.append(f'<{m or "eof"}>'.encode())
                    ok = False
                    break
                out.append(masked(norm_version(m), s.ids))
                if json.loads(m).get('id') == mark:
                    break
            if not ok:
                break
            continue
        if not s.sync(out):
            ok = False
            break
    status, err, _ = s.finish(out, True)
    return status, b'\n'.join(out), err


def stale_replay(k, tmp, env, spec, variant='plain'):
    """R5's fixture through `lsp --replay` (each group one logged batch), with `spec` ('' none):
    alone, `stale:N[:K]` and `stale_start:N` make the Nth publish's analysis stale at once (at
    its cancel point K, or before it starts). (status, the messages, stderr.)"""
    groups, _ = stale_groups(tmp, variant)
    os.makedirs(os.path.join(tmp, 'stale'), exist_ok=True)
    lf = os.path.join(tmp, 'stale-replay.log')
    open(lf, 'wb').write(groups_log(groups, False))
    e = dict(env)
    e['KLK_LSP_STATS'] = '1'
    if spec:
        e['KLK_LSP_FAULT'] = spec
    st, out, err = run([k, 'lsp', '--replay', lf], tmp, env=e, timeout=600, read=OUT_MAX)
    return st, split_frames(out)[0], err


def only_publishes_dropped(base, got):
    """R5's check (§130): `got`, a session's messages with a publish abandoned, is `base`'s (the
    same session publishing everything) with publishDiagnostics notifications taken out and
    nothing else changed, and each document's last publish is the same. (None, or what is
    wrong; the number dropped.)"""
    import difflib
    sm = difflib.SequenceMatcher(a=base, b=got, autojunk=False)
    dropped = 0
    for op, i1, i2, j1, j2 in sm.get_opcodes():
        if op == 'equal':
            continue
        if op != 'delete':
            return f'{op} at message {i1} of the base', dropped
        for m in base[i1:i2]:
            if b'"method":"textDocument/publishDiagnostics"' not in m:
                return f'a message other than a publish dropped at {i1}', dropped
            dropped += 1

    def last(ms):
        out = {}
        for m in ms:
            if b'"method":"textDocument/publishDiagnostics"' in m:
                out[json.loads(m)['params']['uri']] = m
        return out
    if last(base) != last(got):
        return 'a document\'s last publish differs', dropped
    return None, dropped


# Each fixture's own fault specs (besides the late ones every session gets): the review's
# reproductions, and the crash sessions.
FIXTURE_FAULTS = {
    'two': ['analysis:4,analysis:5', 'analysis:2,analysis:3', 'analysis:4,analysis:6', 'analysis:2,analysis:3,analysis:4'],
    'poison2': ['analysis:2', 'analysis:2,request:textDocument/documentSymbol'],
    'mature': ['analysis:10,analysis:11', 'request:shutdown', 'request:initialize', 'analysis:3,analysis:30', 'analysis:20,request:textDocument/formatting:3'],
    'nluri': ['request:textDocument/documentSymbol', 'request:textDocument/documentSymbol:2'],
    'batch': ['analysis:4,analysis:5', 'analysis:3,request:textDocument/documentSymbol:2'],
    # (A death in a cancelled request: the supervisor answers it -32803; in its answer's write.)
    'cancel': ['request:textDocument/hover', 'write:textDocument/hover', 'request:textDocument/completion', 'analysis:2,request:textDocument/hover:2'],
    'crash': ['crash:' + CRASH_MARK, 'crash:' + CRASH_MOD, f'crash:{CRASH_MARK},crash:{CRASH_MOD}', f'crash:{CRASH_MARK},analysis:3',
              f'crash:{CRASH_MARK},analysis:9', f'crash:{CRASH_MARK},request:textDocument/documentSymbol:2',
              f'crash:{CRASH_MARK},write:textDocument/documentSymbol:4', f'crash:{CRASH_MOD},request:textDocument/hover'],
    # (m3: CRASH_MOD's death in the second hover's request, the first to make q.kl's own analysis.)
    'crash_req': ['crash:' + CRASH_MOD],
    # C1: one death in each kind of document notification (the base's transcript), and two (the
    # lost edit, the lost didOpen, the didClose applied without the worker; D's and E's).
    'lost': ['notify:textDocument/didChange', 'notify:textDocument/didChange,notify:textDocument/didChange:2',
             'notify:textDocument/didChange:3', 'notify:textDocument/didOpen:2',
             'notify:textDocument/didOpen:2,notify:textDocument/didOpen:3', 'notify:textDocument/didClose',
             'notify:textDocument/didClose,notify:textDocument/didClose:2', 'notify:textDocument/didClose:2',
             'notify:textDocument/didClose:2,notify:textDocument/didClose:3',
             # (The C1 review's uncovered paths: a second loss of a lost document (D's ranged
             # change); a close of a lost document (v4 lost, then D closed); a death in the restore
             # with the redelivery pending, once and with the second death.)
             'notify:textDocument/didChange,notify:textDocument/didChange:2,notify:textDocument/didChange:3,notify:textDocument/didChange:4',
             'notify:textDocument/didChange:3,notify:textDocument/didChange:4',
             'notify:textDocument/didChange,restore:1', 'notify:textDocument/didChange,restore:1,notify:textDocument/didChange:2'],
    # C1's review fix-up: LM's edit lost (R3: a module of an open program), LP's (the program), LM's
    # didOpen lost (ended by its v2, MINOR-1), and one death in LP's change (the base's).
    'lost_r3': ['notify:textDocument/didChange,notify:textDocument/didChange:2',
                'notify:textDocument/didChange:2,notify:textDocument/didChange:3', 'notify:textDocument/didChange:2',
                'notify:textDocument/didOpen:2,notify:textDocument/didOpen:3'],
    # C2 (§107), each run with the watchdog at HANG_BUDGET s: H's first analysis stopped (failed at
    # that text through HP's open and change, retried at its own change); HM's own analysis in a
    # request (given again); with H's 6th analysis (lockstep: H at the same text, failed at once,
    # so the hang can't fire), 7th or 8th (H's second text, stopped too, in the batch and the
    # lockstep forms); a death and a restore death after the stop (the restores keep it); a
    # request stopped; a didChange stopped once (given again: the base's) and twice (lost); a
    # didOpen stopped once.
    'hang': ['hang:1', 'hang:3', 'hang:1,hang:6', 'hang:1,hang:7', 'hang:1,hang:8', 'hang:1,analysis:3', 'hang:1,restore:1',
             'hang:textDocument/hover', 'hang:textDocument/didChange', 'hang:textDocument/didChange,hang:textDocument/didChange:2',
             'hang:textDocument/didOpen:2'],
    # C3 (§112): a death in each of the three hovers, and with it a death in a restored analysis
    # (counted from the hover's death): after the first, ZP's and ZU's made at their first use in
    # ZM1's open's publish (lockstep; in the batch form the hover shares its batch with the opens,
    # and the restore gives nothing back: the restore deaths don't fire); after the second, ZP's
    # in the restore (ZM1's `program_of`), ZM1's in its documentSymbol, ZU's in the publish after
    # ZM1's edit; after the third, ZM2's in the restore (its program changed: made there) and ZU's
    # at its first use (its documentSymbol; the batch form's publish). The C3 review's fix-ups
    # (§112.6): `hover:2,analysis:6` counts across ZM1's edit (the 6th `A` is ZM2's analysis, made
    # because the edit dropped its restored one: MINOR-1, `changed`); `notify:...didChange,
    # restore:1` dies in ZM1's didChange, and the restore after it dies in ZP's analysis (made
    # through ZM1's `program_of`) with the redelivered didChange pending (MINOR-3: the C1 review's
    # path, super.kl's `restoring` branch).
    'lazy': ['request:textDocument/hover', 'request:textDocument/hover,restore:1', 'request:textDocument/hover,restore:2',
             'request:textDocument/hover:2', 'request:textDocument/hover:2,restore:1', 'request:textDocument/hover:2,restore:2',
             'request:textDocument/hover:2,restore:3', 'request:textDocument/hover:3', 'request:textDocument/hover:3,restore:3',
             'request:textDocument/hover:3,restore:4', 'request:textDocument/hover:2,analysis:6', 'notify:textDocument/didChange,restore:1'],
}


# ---- multidoc: several open documents that share modules (R2, SELF_HOSTING_PLAN §89) ---------

# A multidoc session's own directory, made the job's when it runs (`md_resolve`).
MD_ROOT = '@MDROOT@'
# A client message that is the harness's, not the server's (`live_groups`): a file of the
# session's directory written (`text`) or removed (`text` None) between two batches.
MD_DISK = 'kl/disk'

# The stand-ins of klk's shape: two programs sharing most of their modules (as klk/main.kl and
# klk/tools.kl do), main.kl sorting first; check.kl is main.kl's alone, fmtx.kl tools.kl's.
MD_FILES = {
    'lexer.kl': 'pub struct Tok {\n    pub kind: i64,\n    pub len: i64,\n}\n\npub fn lex(s: str) -> [dyn]Tok {\n    var out: [dyn]Tok = [];\n'
                '    for i in 0..s.len {\n        out.push(Tok { kind: s[i] as i64, len: 1 });\n    }\n    out\n}\n',
    'types.kl': 'use lexer;\n\npub fn count(s: str) -> i64 {\n    let toks = lexer.lex(s);\n    toks.len\n}\n',
    'check.kl': 'use types;\n\npub fn check(s: str) -> bool {\n    types.count(s) > 0\n}\n',
    'fmtx.kl': 'use lexer;\n\npub fn width(s: str) -> i64 {\n    let toks = lexer.lex(s);\n    var w = 0;\n    for t in toks.iter() {\n'
               '        w += t.len;\n    }\n    w\n}\n',
    'main.kl': 'use lexer;\nuse types;\nuse check;\n\nfn main() {\n    let n = types.count("abc");\n    print(n);\n    if check.check("x") {\n'
               '        print(lexer.lex("yz").len);\n    }\n    let e = main_nope;\n}\n',
    'tools.kl': 'use types;\nuse fmtx;\n\nfn main() {\n    print(types.count("tools"));\n    print(fmtx.width("ab"));\n    let e = tools_nope;\n}\n',
}


class MdSession:
    """A multidoc session being made: its groups (each one batch), the texts of its open
    documents."""

    def __init__(self, uri_of_name):
        self.groups = []
        self.n = 0
        self.uri = uri_of_name
        self.texts = {}
        self.version = {}

    def req(self, method, params):
        self.n += 1
        return {'jsonrpc': '2.0', 'id': self.n, 'method': method, 'params': params}

    def init(self):
        self.groups += [[self.req('initialize', {'capabilities': {}})], [fx_note('initialized', {})]]

    def open(self, name, text):
        self.texts[name] = text
        self.version[name] = 1
        return fx_open(self.uri(name), text)

    def change(self, name, text):
        self.texts[name] = text
        self.version[name] += 1
        return fx_change(self.uri(name), self.version[name], {'text': text})

    def close(self, name):
        self.texts.pop(name, None)
        return fx_note('textDocument/didClose', fx_td(self.uri(name)))

    def at(self, method, name, off, extra=None):
        p = {**fx_td(self.uri(name)), 'position': pos(self.texts[name], off)}
        p.update(extra or {})
        return self.req(method, p)

    def hover(self, name):
        """A hover on the document's first function's name (else its start)."""
        t = self.texts[name]
        m = re.search(r'\bfn\s+([A-Za-z_]\w*)', t)
        return self.at('textDocument/hover', name, m.start(1) if m else 0)

    def use_at(self, name):
        """A hover on the first module a `use` names (its program's view of the module)."""
        t = self.texts[name]
        m = re.search(r'^use\s+([A-Za-z_]\w*)', t, re.M)
        return self.at('textDocument/hover', name, m.start(1) if m else 0)

    def hovers(self):
        return [self.hover(n) for n in sorted(self.texts)]

    def program_view(self, name):
        """A rename of the document's first function and its references: their answers reach
        the module's program's files (`program_of`'s choice made visible)."""
        t = self.texts[name]
        m = re.search(r'\bfn\s+([A-Za-z_]\w*)', t)
        off = m.start(1) if m else 0
        return [self.at('textDocument/rename', name, off, {'newName': 'md_renamed'}),
                self.at('textDocument/references', name, off, {'context': {'includeDeclaration': True}})]

    def symbols(self, name):
        return self.req('textDocument/documentSymbol', fx_td(self.uri(name)))

    def disk(self, name, text):
        return {MD_DISK: MD_ROOT + '/' + name, 'text': text}

    def end(self):
        self.groups += [[self.req('shutdown', None)], [fx_note('exit', None)]]
        return self.groups


MD_ERROR = '\npub fn md_extra() -> i64 {\n    md_nope\n}\n'


def md_programs(progs):
    """Of `progs` ([(relative path, path)]), the programs under tests/ with modules beside them
    (a `use` of a file next to the program): [(relative path, path, [module names, at most
    three])]."""
    out = []
    for rel, p in progs:
        if not rel.startswith('tests/'):
            continue
        try:
            t = open(p, 'rb').read().decode('utf-8')
        except (OSError, UnicodeDecodeError):
            continue
        if not has_main(t):
            continue
        d = os.path.dirname(p)
        mods = sorted({u for u in re.findall(r'^\s*(?:pub\s+)?use\s+([A-Za-z_]\w*)', t, re.M) if os.path.isfile(os.path.join(d, u + '.kl'))})
        if mods:
            out.append((rel, p, mods[:3]))
    return out


def md_sessions(progs):
    """[(name, groups)]: the multidoc sessions of `progs`' programs with modules, and the
    stand-ins'."""
    out = []
    for rel, p, mods in md_programs(progs):
        out += md_corpus_sessions(rel, p, mods)
    return out + md_fixture_sessions()


def md_corpus_sessions(rel, p, mods):
    """A corpus program and its modules beside it (`mods`, at most three), opened and closed in
    two orders, with edits of a module and of the program between: [(name, groups)]. Each
    session opens the files by their own paths (read-only: the disk isn't changed)."""
    d = os.path.dirname(p)
    texts = {}
    for name in [os.path.basename(p)] + [m + '.kl' for m in mods]:
        try:
            texts[name] = open(os.path.join(d, name), 'rb').read().decode('utf-8')
        except (OSError, UnicodeDecodeError):
            return []
    prog = os.path.basename(p)
    names = [m + '.kl' for m in mods]

    def uri(n):
        return uri_of(os.path.join(d, n))
    out = []
    # A: the modules first, then the program; a module edited (an error added), the program
    # edited; the program closed (its modules are then programs of none), reopened, and the
    # modules closed one by one.
    s = MdSession(uri)
    s.init()
    for n in names:
        s.groups += [[s.open(n, texts[n])], [s.hover(n), s.symbols(n)]]
    s.groups += [[s.open(prog, texts[prog])], s.hovers() + s.program_view(names[0])]
    s.groups += [[s.change(names[0], texts[names[0]] + MD_ERROR)], [s.hover(prog), s.hover(names[0]), s.use_at(prog)]]
    s.groups += [[s.change(prog, texts[prog] + '\n// md\n')], s.hovers()]
    s.groups += [[s.close(prog)], s.hovers() + [s.symbols(names[0])] + s.program_view(names[0])]
    s.groups += [[s.open(prog, texts[prog])], s.hovers()]
    for n in names:
        s.groups += [[s.close(n)], s.hovers()]
    out.append(('corpus ' + rel + ' modules-first', s.end()))
    # B: the program first, then its modules; the program edited to drop its first `use` (its
    # module is then a program of none) and to take it back; the modules closed in reverse, then
    # the program.
    s = MdSession(uri)
    s.init()
    s.groups += [[s.open(prog, texts[prog])], [s.hover(prog), s.use_at(prog)]]
    for n in names:
        s.groups += [[s.open(n, texts[n])], s.hovers()]
    cut = re.sub(r'^use\s+' + re.escape(mods[0]) + r'\s*;', '// (cut)', texts[prog], count=1, flags=re.M)
    s.groups += [[s.change(prog, cut)], s.hovers() + s.program_view(names[0])]
    s.groups += [[s.change(prog, texts[prog])], s.hovers()]
    s.groups += [[s.change(names[-1], texts[names[-1]] + MD_ERROR), s.hover(prog)], s.hovers()]
    for n in reversed(names):
        s.groups += [[s.close(n)], s.hovers()]
    s.groups += [[s.close(prog)]]
    out.append(('corpus ' + rel + ' program-first', s.end()))
    return out


def md_fixture_sessions():
    """The stand-ins' sessions (MD_FILES in MD_ROOT, written by each session's first group):
    [(name, groups)]."""
    def uri(n):
        return 'file://' + MD_ROOT + '/' + n
    T = MD_FILES
    out = []

    def start():
        s = MdSession(uri)
        s.groups.append([s.disk(n, T[n]) for n in sorted(T)])
        s.init()
        return s
    # Two programs sharing a module: the module first, then tools.kl (its program), then main.kl,
    # which sorts first and becomes the module's program; a shared module edited; main.kl closed
    # (tools.kl is the program again), then tools.kl (none).
    s = start()
    s.groups += [[s.open('types.kl', T['types.kl'])], [s.hover('types.kl')] + s.program_view('types.kl')]
    s.groups += [[s.open('tools.kl', T['tools.kl'])], s.hovers() + s.program_view('types.kl')]
    s.groups += [[s.open('main.kl', T['main.kl'])], s.hovers() + s.program_view('types.kl')]
    s.groups += [[s.open('lexer.kl', T['lexer.kl'])], s.hovers()]
    s.groups += [[s.change('lexer.kl', T['lexer.kl'] + MD_ERROR)], s.hovers() + [s.use_at('main.kl'), s.use_at('tools.kl')]]
    s.groups += [[s.change('lexer.kl', T['lexer.kl'])], s.hovers()]
    s.groups += [[s.close('main.kl')], s.hovers() + s.program_view('types.kl')]
    s.groups += [[s.change('types.kl', T['types.kl'] + '// x\n')], s.hovers()]
    s.groups += [[s.close('tools.kl')], s.hovers() + s.program_view('types.kl')]
    s.groups += [[s.open('main.kl', T['main.kl']), s.open('tools.kl', T['tools.kl'])], s.hovers()]
    out.append(('fixture two-programs', s.end()))
    # A module of one program (check.kl, main.kl's): main.kl opened after it and tools.kl too;
    # main.kl edited to drop the `use` and take it back; main.kl closed (tools.kl doesn't use it).
    s = start()
    s.groups += [[s.open('check.kl', T['check.kl'])], [s.hover('check.kl'), s.symbols('check.kl')]]
    s.groups += [[s.open('main.kl', T['main.kl']), s.open('tools.kl', T['tools.kl'])], s.hovers()]
    s.groups += [[s.change('main.kl', T['main.kl'].replace('use check;\n', ''))], s.hovers() + s.program_view('check.kl')]
    s.groups += [[s.change('main.kl', T['main.kl'])], s.hovers() + s.program_view('check.kl')]
    s.groups += [[s.close('main.kl')], s.hovers() + [s.symbols('check.kl')] + s.program_view('check.kl')]
    s.groups += [[s.close('tools.kl'), s.hover('check.kl')]]
    out.append(('fixture module-of-one', s.end()))
    # An unsaved new file beside a program: `use ` completion in main.kl before and after it is
    # opened; main.kl then uses it (found in the editor, not on the disk), and it is closed.
    s = start()
    s.groups += [[s.open('main.kl', T['main.kl'])], [s.hover('main.kl')]]
    with_use = 'use \n' + T['main.kl']
    s.groups += [[s.change('main.kl', with_use)], [s.at('textDocument/completion', 'main.kl', 4)]]
    nx = 'pub fn nx() -> i64 {\n    1\n}\n'
    s.groups += [[s.open('next.kl', nx)], [s.at('textDocument/completion', 'main.kl', 4)]]
    s.groups += [[s.change('main.kl', 'use next;\n' + T['main.kl'].replace('print(n);', 'print(n + next.nx());'))], s.hovers()]
    s.groups += [[s.change('next.kl', nx.replace('1', 'nx_nope'))], s.hovers()]
    s.groups += [[s.close('next.kl')], s.hovers()]
    s.groups += [[s.at('textDocument/completion', 'main.kl', 4)]]
    out.append(('fixture unsaved-new-file', s.end()))
    # The disk changed between batches: a module no editor has open (lexer.kl, read by both
    # analyses) given an error, then a batch of requests alone (seen at its start); a module the
    # editor has open changed on the disk (its open text shadows it: nothing); a missing module
    # made, then removed, the second time with an edit of another document in the same batch.
    s = start()
    s.groups += [[s.open('main.kl', T['main.kl'].replace('use check;', 'use check;\nuse extra;')), s.open('types.kl', T['types.kl'])], s.hovers()]
    s.groups += [[s.disk('lexer.kl', T['lexer.kl'] + MD_ERROR)], s.hovers()]
    s.groups += [[s.disk('lexer.kl', T['lexer.kl'])], [s.hover('types.kl')]]
    s.groups += [[s.disk('types.kl', T['types.kl'] + MD_ERROR)], s.hovers()]
    s.groups += [[s.disk('extra.kl', 'pub fn e() -> i64 {\n    2\n}\n')], s.hovers()]
    s.groups += [[s.disk('extra.kl', None)], [s.change('types.kl', T['types.kl'] + '// y\n')] + s.hovers()]
    s.groups += [[s.disk('types.kl', T['types.kl'])], [s.close('types.kl')], s.hovers()]
    out.append(('fixture disk-edit', s.end()))
    return out + md_fallback_sessions() + md_c3_sessions() + md_view_sessions()


# R4b's review, M1 (SELF_HOSTING_PLAN §123.8): completion in a module, answered from its program's
# analysis, offers only the methods of the traits the module sees. main.kl's private trait `Extra`
# has an `impl` for counter.kl's `Counter`, which counter.kl can't call.
VIEW_MAIN = ('use counter;\n\ntrait Extra {\n    fn bonus(self) -> i64;\n}\n\nimpl Extra for counter.Counter {\n'
             '    fn bonus(self) -> i64 {\n        5\n    }\n}\n\nfn main() {\n    let c = counter.Counter { n: 0 };\n'
             '    print(c.bonus(), counter.get(c), "\\n");\n}\n')
VIEW_COUNTER = 'pub struct Counter { pub n: i64 }\n\npub fn get(c: Counter) -> i64 {\n    c.n\n}\n'
# The corpus's two (the review's s5): in traits_names geo.kl `area` is shapes.Shape's (main.kl's
# private `Named` has one too), in gtraits_iter_symbols_own counter.kl `next` and `nth` are the
# prelude's `Iterator`'s (main.kl's own private `Iterator` hides the prelude's there alone).
VIEW_CORPUS = [('traits-names', 'tests/run/traits_names', 'geo.kl', '        self.x * self.y', 'fn area'),
               ('iter-symbols-own', 'tests/run/gtraits_iter_symbols_own', 'counter.kl', '        self.n += 1;', 'fn next')]


def md_view_sessions():
    """R4b's review fix-ups' sessions (M1): a module's completion after `x.` and a hover, with
    its program open, in their own files (written by the first group): [(name, groups)]."""
    def uri(n):
        return 'file://' + MD_ROOT + '/' + n

    def one(files, mod, at, hover_at):
        s = MdSession(uri)
        s.groups.append([s.disk(n, files[n]) for n in sorted(files)])
        s.init()
        s.groups += [[s.open('main.kl', files['main.kl'])], [s.open(mod, files[mod])]]
        s.groups += [[s.at('textDocument/completion', mod, at), s.at('textDocument/hover', mod, hover_at)]]
        return s.end()
    out = [('fixture trait-private', one({'main.kl': VIEW_MAIN, 'counter.kl': VIEW_COUNTER}, 'counter.kl',
                                         VIEW_COUNTER.index('c.n') + 2, VIEW_COUNTER.index('get')))]
    for name, d, mod, needle, fn in VIEW_CORPUS:
        files = {f: open(os.path.join(REPO, d, f), encoding='utf-8').read() for f in sorted(os.listdir(os.path.join(REPO, d))) if f.endswith('.kl')}
        t = files[mod]
        out.append(('fixture ' + name, one(files, mod, t.index(needle) + len('        self.'), t.index(fn) + 3)))
    return out


# C3 (the lazy restore, SELF_HOSTING_PLAN §112; its review's MINOR-1, §112.6): disk changes around
# a restore that gives analyses back unmade. m1.kl and m2.kl are modules of no open program; m2.kl
# uses d.kl, on the disk only. Each session's deaths are MD_FAULTS' specs (a hover's death, the
# restore after it giving m1's and m2's analyses back), run as its groups (each one batch) and in
# lockstep (`md_lockstep`).
C3_FILES = {
    'm1.kl': 'pub fn f(x: i64) -> i64 {\n    x + 1\n}\n',
    'm2.kl': 'use d;\n\npub fn g(x: i64) -> i64 {\n    d.h(x) * 2\n}\n',
    'd.kl': 'pub fn h(x: i64) -> i64 {\n    x\n}\n',
}
C3_BAD_D = 'pub fn h(x: i64) -> i64 {\n    x + bad_d\n}\n'


def md_c3_sessions():
    """C3's disk sessions (c3scen.py's B and C, the C3 review's MINOR-1): [(name, groups)]."""
    def uri(n):
        return 'file://' + MD_ROOT + '/' + n
    st = [0]

    def disk(n, t):
        return {MD_DISK: MD_ROOT + '/' + n, 'text': t}

    def ds(n):
        return fx_req(st, 'textDocument/documentSymbol', fx_td(uri(n)))

    def hv(n, line, ch):
        return fx_req(st, 'textDocument/hover', {**fx_td(uri(n)), 'position': {'line': line, 'character': ch}})

    def start():
        st[0] = 0
        return [[disk(n, C3_FILES[n]) for n in sorted(C3_FILES)], [fx_req(st, 'initialize', {'capabilities': {}}), fx_note('initialized', {})],
                [fx_open(uri('m1.kl'), C3_FILES['m1.kl']), fx_open(uri('m2.kl'), C3_FILES['m2.kl'])], [ds('m1.kl'), ds('m2.kl')]]

    def end():
        return [[fx_req(st, 'shutdown', None)], [fx_note('exit', None)]]
    out = []
    # After the restore, before the first use: d.kl changed on the disk once m1's and m2's analyses
    # were given back; the next batch's `check_disk` must read m2's restored reads (drop it, and
    # publish every document again), and the change back again.
    g = start()
    g += [[hv('m1.kl', 0, 8)], [ds('m1.kl')], [disk('d.kl', C3_BAD_D)], [hv('m1.kl', 0, 8)], [ds('m2.kl')], [disk('d.kl', C3_FILES['d.kl'])],
          [ds('m1.kl')]]
    out.append(('fixture c3-disk-after', g + end()))
    # Before the restore: d.kl changed on the disk, then a death in the next batch's first message
    # (the dead worker's `check_disk` saw the change, its `S` line didn't come): the restore finds
    # m2's carried reads changed and makes its analysis there.
    g = start()
    g += [[disk('d.kl', C3_BAD_D)], [hv('m1.kl', 0, 8), ds('m2.kl')], [disk('d.kl', C3_FILES['d.kl'])], [ds('m2.kl')]]
    out.append(('fixture c3-disk-before', g + end()))
    return out


# The fault specs of the multidoc sessions that have them (lspgold.py's multidoc family: each run
# as the session's groups and in lockstep, `md_lockstep`). `restore:N` counts from the death's
# restore. In c3-disk-after the first `R` is m1's analysis, given back, made at its documentSymbol;
# `restore:2` doesn't fire, since `check_disk` drops m2's given-back analysis before its use (with
# a `check_disk` blind to it, the C3 review's mutant m1, it fires in m2's documentSymbol). In
# c3-disk-before the restore makes m2's analysis (its reads changed): `restore:1` poisons m2.
MD_FAULTS = {
    'fixture c3-disk-after': ['request:textDocument/hover', 'request:textDocument/hover,restore:1', 'request:textDocument/hover,restore:2',
                              'request:textDocument/hover,request:textDocument/documentSymbol:3'],
    'fixture c3-disk-before': ['request:textDocument/hover', 'request:textDocument/hover,restore:1'],
}


def md_lockstep(groups):
    """A multidoc session's groups, each message its own batch (a group of disk changes kept
    whole)."""
    out = []
    for g in groups:
        if g and all(MD_DISK in m for m in g):
            out.append(g)
        else:
            out += [[m] for m in g]
    return out


# R3's fallback (Graham's decision 9 (b), SELF_HOSTING_PLAN §92.8): m1.kl is clean up to the
# ownership check and has a borrow error; m2.kl uses m1; main.kl uses both.
FB_BORROW = ('pub fn mf(x: i64) -> i64 {\n    x + 1\n}\n\npub struct B {\n    v: [dyn]i64,\n}\n\n'
             'pub fn hold() -> i64 {\n    var b = B { v: [] };\n    let r = &b.v;\n    b.v = [];\n    r.len\n}\n')
FB_M2 = 'use m1;\n\npub fn g() -> i64 {\n    m1.mf(2)\n}\n'
FB_MAIN = 'use m1;\nuse m2;\n\nfn main() {\n    print(m1.mf(1) + m2.g());\n}\n'
# main.kl's earlier-phase errors: (a) an unknown name, (b) a type error, (c) a second `fn main`,
# (d) a parse error; and (e) an ownership error (a use after a move), which stops the borrow
# check of every module.
FB_ERRORS = [
    ('unknown name', FB_MAIN.replace('m2.g()', 'm2.g() + fb_nope')),
    ('type error', FB_MAIN.replace('m1.mf(1)', 'm1.mf(true)')),
    ('second fn main', FB_MAIN + '\nfn main() {\n}\n'),
    ('parse error', FB_MAIN.replace('m2.g());', 'm2.g();')),
    ('use after move', FB_MAIN.replace('fn main() {\n', 'fn main() {\n    let a: [dyn]i64 = [];\n    let b = a;\n    print(a.len + b.len);\n')),
]
# MINOR 1's shape (the R3 review): a generic module's instance error, made by main.kl and by
# ab.kl, a module of no open program that sorts before main.kl.
FB_FILL = 'pub fn fill<T>() -> u8 {\n    size_of(T)\n}\n'
FB_AB = 'use aa;\n\npub fn b() -> u8 {\n    aa.fill.<[300]u8>()\n}\n'
FB_AMAIN = 'use aa;\n\nfn main() {\n    print(aa.fill.<[300]u8>(), "\\n");\n}\n'
# The 9 (b) review's shapes (SELF_HOSTING_PLAN §92.10). MAJOR 1: m1.kl's error note names its
# type ("a box m1.Cell" from a program, "a box Cell" from m1.kl's own analysis), so a copy from
# the fallback and one from another analysis wouldn't dedup.
FB_CELL = ('pub struct Cell {\n    v: i64,\n}\n\npub fn eat(c: box Cell) {\n    free(c);\n}\n\n'
           'pub fn twice() {\n    let b = alloc(Cell);\n    eat(b);\n    eat(b);\n}\n')
FB_CMAIN = 'use m1;\n\nfn main() {\n    m1.twice();\n}\n'
FB_CBROKEN = FB_CMAIN.replace('m1.twice();\n', 'm1.twice();\n    print(fb_nope);\n')
FB_CX = 'use m1;\n\npub fn g() {\n    m1.twice();\n}\n'
# A front-end warning naming a module type (check.kl's raw view, "a valid `m1.Node`"), with a
# borrow error after it.
FB_RAW = ('pub struct Node {\n    v: i64,\n    name: String,\n}\n\n'
          'pub fn view(r: *raw Node) {\n    unsafe {\n        let p = r as *Node;\n        p.v = 1;\n    }\n}\n\n'
          'pub struct B {\n    v: [dyn]i64,\n}\n\npub fn hold() -> i64 {\n    var b = B { v: [] };\n'
          '    let r = &b.v;\n    b.v = [];\n    r.len\n}\n')
# MINOR 1: mono's own gates. main.kl's instance error (in aa.kl) stops `parts_too_large`, which
# would find m1.kl's type too large.
FB_BIG = ('pub struct W<T> {\n    a: T,\n    b: i64,\n}\n\npub fn f3(p: *W<[1099511627779]u8>) -> i64 {\n    1\n}\n\n'
          'pub fn mf() -> i64 {\n    1\n}\n')
FB_BMAIN = 'use aa;\nuse m1;\n\nfn main() {\n    print(aa.fill.<[300]u8>(), m1.mf(), "\\n");\n}\n'


def md_fallback_sessions():
    """R3's fallback's sessions (SELF_HOSTING_PLAN §92.8), in their own files (written by the
    first group): [(name, groups)]."""
    def uri(n):
        return 'file://' + MD_ROOT + '/' + n

    def start(files):
        s = MdSession(uri)
        s.groups.append([s.disk(n, files[n]) for n in sorted(files)])
        s.init()
        return s
    files = {'main.kl': FB_MAIN, 'm1.kl': FB_BORROW, 'm2.kl': FB_M2}
    out = []
    # main.kl, m1.kl and m2.kl open: each of main.kl's errors, then main.kl fixed; m1.kl's borrow
    # error is shown throughout. Requests after the unknown name (a module's own analysis made for
    # a request is not what publishes it).
    s = start(files)
    s.groups += [[s.open('main.kl', FB_MAIN), s.open('m1.kl', FB_BORROW), s.open('m2.kl', FB_M2)]]
    for i, (_, bad) in enumerate(FB_ERRORS):
        s.groups += [[s.change('main.kl', bad)]]
        if i == 0:
            s.groups += [s.hovers()]
        s.groups += [[s.change('main.kl', FB_MAIN)]]
    # m1.kl edited while main.kl has the error (its own analysis redone), and fixed.
    s.groups += [[s.change('main.kl', FB_ERRORS[0][1])]]
    s.groups += [[s.change('m1.kl', FB_BORROW + '\npub fn more() -> i64 {\n    2\n}\n')]]
    s.groups += [[s.change('m1.kl', FB_BORROW.replace('    b.v = [];\n', ''))]]
    s.groups += [[s.change('main.kl', FB_MAIN)]]
    out.append(('fixture fallback', s.end()))
    # main.kl and m1.kl alone open (m2.kl on the disk; before R3 no sibling showed m1.kl's
    # error either): each of main.kl's errors, then fixed.
    s = start(files)
    s.groups += [[s.open('main.kl', FB_MAIN), s.open('m1.kl', FB_BORROW)]]
    for _, bad in FB_ERRORS:
        s.groups += [[s.change('main.kl', bad)], [s.change('main.kl', FB_MAIN)]]
    s.groups += [[s.close('main.kl')], [s.open('main.kl', FB_ERRORS[1][1])], [s.close('m1.kl')]]
    out.append(('fixture fallback-alone', s.end()))
    # MINOR 1: aa.kl with main.kl, then ab.kl opened (it sorts before main.kl), edited, closed:
    # aa.kl's instance error names its maker in `main` throughout (the program's analysis first).
    s = start({'aa.kl': FB_FILL, 'ab.kl': FB_AB, 'main.kl': FB_AMAIN})
    s.groups += [[s.open('aa.kl', FB_FILL), s.open('main.kl', FB_AMAIN)]]
    s.groups += [[s.open('ab.kl', FB_AB)]]
    s.groups += [[s.change('ab.kl', FB_AB + '// x\n')]]
    s.groups += [[s.change('aa.kl', FB_FILL + '// y\n')]]
    s.groups += [[s.close('ab.kl')]]
    out.append(('fixture program-first', s.end()))
    # MAJOR 1, two programs: a.kl (an unknown name) and main.kl (clean) both use m1.kl. m1.kl's
    # error comes from main.kl's analysis, which shows it all, so no fallback (one copy); with
    # main.kl closed, from the fallback; x.kl (a module of no open program using m1.kl) opened,
    # from x.kl's analysis.
    s = start({'a.kl': FB_CBROKEN, 'm1.kl': FB_CELL, 'main.kl': FB_CMAIN, 'x.kl': FB_CX})
    s.groups += [[s.open('a.kl', FB_CBROKEN), s.open('m1.kl', FB_CELL), s.open('main.kl', FB_CMAIN)]]
    s.groups += [[s.change('a.kl', FB_CMAIN)], [s.change('a.kl', FB_CBROKEN)]]
    s.groups += [[s.close('main.kl')], [s.open('x.kl', FB_CX)], [s.change('a.kl', FB_CMAIN)]]
    out.append(('fixture fallback-two', s.end()))
    # MAJOR 1, one program: m1.kl's warning (from the front end, which main.kl's analysis ran)
    # once, its borrow error from the fallback while main.kl has an unknown name.
    s = start({'main.kl': FB_CMAIN, 'm1.kl': FB_RAW})
    s.groups += [[s.open('main.kl', FB_CMAIN.replace('m1.twice();', 'print(1);')), s.open('m1.kl', FB_RAW)]]
    s.groups += [[s.change('main.kl', FB_CMAIN.replace('m1.twice();', 'print(fb_nope);'))]]
    s.groups += [[s.change('main.kl', FB_CMAIN.replace('m1.twice();', 'print(1);'))]]
    out.append(('fixture fallback-warning', s.end()))
    # MINOR 1 (mono's gates) with aa.kl, m1.kl and main.kl open, then main.kl's instance fixed;
    # then MAJOR 2: m2.kl given a type error (an error in a module: no fallback, m1.kl's borrow
    # error hidden, as before R3) and fixed.
    s = start({'aa.kl': FB_FILL, 'm1.kl': FB_BIG, 'main.kl': FB_BMAIN})
    s.groups += [[s.open('aa.kl', FB_FILL), s.open('m1.kl', FB_BIG), s.open('main.kl', FB_BMAIN)]]
    s.groups += [[s.change('main.kl', FB_BMAIN.replace('[300]', '[3]'))]]
    s.groups += [[s.change('main.kl', FB_MAIN), s.change('m1.kl', FB_BORROW), s.open('m2.kl', FB_M2)]]
    s.groups += [[s.change('m2.kl', FB_M2.replace('m1.mf(2)', 'm1.mf(true)'))], [s.change('m2.kl', FB_M2)]]
    out.append(('fixture fallback-mono', s.end()))
    return out


def md_resolve(groups, root):
    """A multidoc session's groups with MD_ROOT made `root`."""
    return json.loads(json.dumps(groups).replace(MD_ROOT, root))


def md_disk(m):
    """A harness message (MD_DISK): the file written or removed."""
    p = m[MD_DISK] if os.path.isabs(m[MD_DISK]) else None
    if p is None:
        raise ValueError(f'a multidoc disk message with a relative path: {m[MD_DISK]!r}')
    if m.get('text') is None:
        if os.path.exists(p):
            os.unlink(p)
    else:
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, 'w') as f:
            f.write(m['text'])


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
KLK_ONLY = re.compile(r'(answered|published|restore|notify|hang):')


def klk_only(spec):
    return all(KLK_ONLY.match(x) for x in spec.split(','))


def notify_lost(spec):
    """Does `spec` kill a notification twice (`notify:M:N` and `notify:M:N+1`: the supervisor
    gives it again after the first death, so the second kills the same message, which is then
    dropped, C1)? Its transcript is klk's own lost path, stored as it is (not `same-as base`)."""
    got = set()
    for x in spec.split(','):
        m = re.fullmatch(r'notify:(.*?)(?::(\d+))?', x)
        if m:
            got.add((m.group(1), int(m.group(2) or 1)))
    return any((meth, n + 1) in got for meth, n in got)


def hangs(spec):
    """Does `spec` hang the worker (`hang:N`, `hang:METHOD[:N]`: C2, the watchdog, §107)? Its run
    sets the watchdog's budget (`hang_env`), and its transcript (the watchdog's stops, their
    messages) is klk's own, stored as it is (not `same-as base`)."""
    return any(x.startswith('hang:') for x in spec.split(','))


def own_record(spec, session=None):
    """Is a klk-only spec's transcript stored as klk's own digest, not `same-as base`: C1's lost
    paths (`notify_lost`), C2's stops (`hangs`), and OWN_RECORDS (a fault session, `fixture
    lazy`, and its spec)?"""
    return notify_lost(spec) or hangs(spec) or (session, spec) in OWN_RECORDS


# Fault and batch specs of klk's own whose transcript is no longer the base's (stored as klk's own
# digest): (session, spec).
OWN_RECORDS = {
    # The `lazy` fixture's death in the restore with ZM1's didChange pending (C3's MINOR-3,
    # SELF_HOSTING_PLAN §112.6): it died in ZP's analysis, made through ZM1's own analysis's
    # `program_of`, which R4b no longer makes (§123: a module of an open program is answered from
    # the program's analysis). The restore's one analysis is now ZU's, so ZU is poisoned (C3: a
    # death in a restore poisons its document), and its diagnostics say so.
    ('fixture lazy', 'notify:textDocument/didChange,restore:1'),
}


def hang_env(spec, extra):
    """`extra` with the watchdog's budget (HANG_BUDGET s) when `spec` hangs the worker."""
    if spec and hangs(spec):
        extra = dict(extra)
        extra['KLK_LSP_WATCHDOG'] = HANG_BUDGET
    return extra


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
        # (A multidoc session's disk changes, between two batches: the harness's, not sent.)
        if g and all(MD_DISK in m for m in g):
            for m in g:
                md_disk(m)
            continue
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


def big_program(n_fns, seed):
    """A large program with an error in each function (a large publish)."""
    rng = random.Random(seed)
    out = []
    for i in range(n_fns):
        out.append(f'fn f{i}(x: i64) -> i64 {{\n    let y{i} = x + {rng.randrange(100)};\n    let unused = undefined_{i};\n    y{i}\n}}\n')
    out.append('fn main() {\n    print(f0(1));\n}\n')
    return ''.join(out)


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


def leaves_repo(p, text, off):
    """Does the line of `text` (the file `p`'s) go up past the repository by `super.` before `off`?"""
    ups = text[text.rfind('\n', 0, off) + 1:off].count('super')
    return ups > os.path.dirname(os.path.relpath(p, REPO)).count('/') + 1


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
        # (No completion in a `use` path that goes up past the repository: it lists the folders
        # above the checkout, which are the machine's. SELF_HOSTING_PLAN §171.)
        if meth.endswith('completion') and leaves_repo(p, text, off + len(t)):
            meth = 'textDocument/hover'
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


# ---- sites ---------------------------------------------------------------------------------------


# The quick fixes only the language server makes (lsp_fix.kl `offers`, lsp_qfix.kl): their site's
# key, and the title's pattern (how a session's code action reaches the site).
LSPFIX = [
    ('lspfix/lsp_fix:offers#1', 'add `use [^`]*;`'),
    ('lspfix/lsp_fix:offers#2', 'make `[^`]*` `pub`'),
    # (PF2: a struct literal's private fields; one alone has offers#2's title, so only two or more count.)
    ('lspfix/lsp_fix:open_fields#1', 'make `[^`]*`(?:, `[^`]*`)+ `pub`'),
    ('lspfix/lsp_qfix:name_it_fixes#1', 'name the lifetime the result lives for \\(`[^`]*`\\), on what the view structs hold'),
    ('lspfix/lsp_qfix:name_it_fixes#2', 'name the lifetime the result lives for \\(`[^`]*`\\), on the views of the structs too'),
    ('lspfix/lsp_qfix:name_it_fixes#3', 'name the lifetime the result lives for \\(`[^`]*`\\)'),
    ('lspfix/lsp_qfix:setter_fixes#1', "name `[^`]*`'s lifetime `[^`]*`: the function stores it \\(a setter\\)"),
    ('lspfix/lsp_qfix:collect_strings#1', 'collect `String`s \\(`\\.map\\(\\|s\\| format\\(s\\)\\)`\\)'),
    ('lspfix/lsp_qfix:deref_twice#1', 'read through both views: `.*`'),
    ('lspfix/lsp_qfix:holder_param#1', "write `\\+ '[^`]*` on `[^`]*`'s parameter `[^`]*`"),
    ('lspfix/lsp_qfix:holder_result#1', "return `box dyn \\.\\. \\+ '[^`]*`, with `'[^`]*` on the parameter it holds views of"),
    # (L2, SELF_HOSTING_PLAN §129: a lint's "allow on item".)
    ('lspfix/lsp_fix:allow_on_item#1', 'allow `[^`]*` on `.*`'),
]


# A site key (P2, the post-h2 design §3.4): KIND/MODULE:FUNCTION#K, the klk module and the Kl
# function the site is in, and K telling the function's sites of that KIND apart.
KLK_KEY = re.compile(r'"((?:ide\.\w+|fix|did_you_mean|lspfix)/\w+:\w+#\d+)"')
KEY_IN_OUTPUT = re.compile(rb'(?:ide\.\w+|fix|did_you_mean|lspfix)/\w+:\w+#\d+')


KEY_LIKE = re.compile(r'"((?:ide\.\w+|fix|did_you_mean|lspfix)/[^"\s]*)"')


def klk_malformed(root=REPO):
    """Each string literal in klk's sources (outside comments) that looks
    like a site key (KIND/...) but isn't KIND/MODULE:FUNCTION#K: an old-style
    `.rs:` key, a key without its #K. (key, klk/F.kl, LINE)."""
    out = []
    d = os.path.join(root, 'klk')
    for f in sorted(os.listdir(d)):
        if not f.endswith('.kl'):
            continue
        for i, ln in enumerate(open(os.path.join(d, f), errors='replace').read().split('\n'), 1):
            for k in KEY_LIKE.findall(kl_code(ln)):
                if not KLK_KEY.fullmatch('"' + k + '"'):
                    out.append((k, f'klk/{f}', i))
    return out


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
    comments: (key, klk/F.kl, LINE), in file and line order (a key twice on
    one line is one place)."""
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


def module_of(path, memo={}):
    """The module of the Kl file at `path`: its stem, or for a module part (its first line
    that isn't a comment or blank is `part of NAME;`, P8b; `//` and `/* */` comments may come
    before it and a comment may follow it on its line) the module NAME it is a part of."""
    if path not in memo:
        name = os.path.basename(path)[:-3]
        text = open(path, errors='replace').read()
        pos = 0
        skip = re.compile(r'(?:\s+|//[^\n]*|/\*.*?\*/)*', re.S)
        pos = skip.match(text, pos).end()
        m = re.compile(r'part\s+of\s+(\w+)\s*;').match(text, pos)
        if m:
            name = m.group(1)
        memo[path] = name
    return memo[path]


def site_problems(places, root=REPO):
    """What is wrong with klk's keys (P2): a key at more than one place, or a
    key whose MODULE:FUNCTION isn't where it is (a part's file stands for its
    module, P8c). Lines to print."""
    out = []
    at = {}
    for k, f, i in places:
        at.setdefault(k, []).append(f'{f}:{i}')
    for k, ps in at.items():
        if len(ps) > 1:
            out.append(f'KEY AT {len(ps)} PLACES {k} {" ".join(ps)} (give each place its own K)')
    for k, f, i in places:
        want = f'{module_of(os.path.join(root, f))}:{kl_fn_at(os.path.join(root, f), i)}'
        have = k.split('/', 1)[1].split('#')[0]
        if have != want:
            out.append(f'KEY NOT AT ITS PLACE {k} {f}:{i} (it is in {want}: the key must be KIND/{want}#K)')
    return out


def klk_reach(a, allowed, lsp_hit=frozenset()):
    """`sites --count` (SH6e's review, MINOR 3): klk's own reach, by site. --klc
    run over the corpus as the forms run it: dump-ide on the ide jobs, check
    --fixes on the programs, dump-ast --fixes on every file. A site counts as
    reached when its record or fix was printed (each key is one place: P2), or
    for an lspfix site, when a session was offered its title. Returns the
    number of sites unreached and not allowed (or allowed but reached)."""
    tmp = tmpdir(a, 'sites-klk')
    places = klk_places()
    hit = {}

    def go(cmd_of, jobs):
        def one(job):
            p, opts = job
            own = file_env(p)
            r = run([a.klc] + cmd_of(opts) + [os.path.basename(p)], os.path.dirname(p), env=env_of(own), read=OUT_MAX)
            return set(KEY_IN_OUTPUT.findall(r[1]))
        for xs in pool(a, jobs, one):
            for x in xs:
                hit[x.decode()] = hit.get(x.decode(), 0) + 1
    go(lambda o: ['dump-ide'] + o, ide_jobs(a))
    go(lambda o: ['check', '--fixes'] + o, prog_jobs(a))
    go(lambda o: ['dump-ast', '--fixes'], [(p, []) for p in kl_files(a)])
    for key in lsp_hit:
        hit[key] = hit.get(key, 0) + 1
    bad = 0
    n_hit = 0
    keys = {k for k, _, _ in places}
    for key, f, i in places:
        name = key.replace('/', '\t', 1)
        if key in hit:
            n_hit += 1
            if name in allowed:
                print('SITE ALLOWED BUT REACHED', key, f'{f}:{i}', '(drop it from sh6-unreached.txt)')
                bad += 1
            continue
        if name in allowed:
            print('site unreached (allowed)', key, f'{f}:{i}', f'({allowed[name]})')
        else:
            print('SITE UNREACHED', key, f'{f}:{i}')
            bad += 1
    for name in sorted(set(allowed) - {k.replace('/', '\t', 1) for k in keys}):
        print('ALLOWED SITE NOT IN KLK', name.replace('\t', ' '), '(drop it from sh6-unreached.txt)')
        bad += 1
    print(f'klk: {len(places)} sites, {n_hit} reached, {len(places) - n_hit} unreached; {bad} not allowed')
    open(os.path.join(tmp, 'reached.tsv'), 'w').write(''.join(f'{x}\t{v}\n' for x, v in sorted(hit.items())))
    return bad


def form_sites(a):
    """klk/tools/sh6-sites.txt, from klk's sources only (P2): each site's key
    and its place; it fails on a key at two places or not at its place. With
    --count, klk's own reach by site (klk_reach)."""
    places = klk_places()
    bad = site_problems(places)
    for k, f, i in klk_malformed():
        bad.append(f'MALFORMED KEY {k} {f}:{i} (a site key is KIND/MODULE:FUNCTION#K)')
    ours = {k for k, _, _ in places}
    for k, _ in LSPFIX:
        if k not in ours:
            bad.append(f'LSPFIX SITE NOT IN KLK {k} (drop it from LSPFIX, or klk lost the site)')
    for x in bad:
        print(x)
    if not a.count:
        with open(SITES, 'w') as f:
            f.write(SITES_HEAD)
            for key, p, i in places:
                f.write(f'{key.replace("/", chr(9), 1)}\t{p}:{i}\n')
        kinds = {}
        for key, _, _ in places:
            kind = key.split('/')[0].split('.')[0]
            kinds[kind] = kinds.get(kind, 0) + 1
        print(f'sites: {len(places)} written to {os.path.relpath(SITES, REPO)} ({", ".join(f"{k} {v}" for k, v in sorted(kinds.items()))})')
        return 1 if bad else 0
    # --count: klk's reach, by site, over the corpus and the sessions' code actions (the lspfix
    # sites). sh6-unreached.txt lists the sites allowed unreached.
    allowed = {}
    if os.path.exists(UNREACHED):
        for ln in open(UNREACHED):
            if ln.strip() and not ln.startswith('#'):
                what, _, why = ln.rstrip('\n').partition('  ')
                allowed[what.replace(' ', '\t', 1)] = why.strip()
    tmp = tmpdir(a, 'sites')
    files = [f for i, f in enumerate(session_files(a)) if i % a.every == 0]

    def titles(f):
        try:
            lf = instantiate(f, tmp)
        except ValueError:
            return []
        ids = set()
        for tg, b in read_log(open(lf, 'rb').read()):
            if tg == '>' and b'"textDocument/codeAction"' in b:
                ids.add(json.dumps(json.loads(b).get('id')))
        r = replay(a.klc, lf, tmp, env=env_of(session_env(lf), tmp))
        out = []
        for m in r[1].split(b'\n'):
            if not m.startswith(b'{"jsonrpc":"2.0","id":'):
                continue
            j = json.loads(m)
            if json.dumps(j.get('id')) in ids and isinstance(j.get('result'), list):
                out += [x.get('title', '') for x in j['result']]
        return out
    klk_titles = set()
    for ts in pool(a, files, titles):
        klk_titles.update(ts)
    # (An lspfix site is reached when klk's server offered a title of its key's kind: the key
    # isn't in a code action.)
    lsp_hit = {key for key, pat in LSPFIX if any(re.fullmatch(pat, x) for x in klk_titles)}
    return 1 if klk_reach(a, allowed, lsp_hit) or bad else 0


SITES_HEAD = ("# klk's site map (SH6a0; P2): each fix site (`.fix(`, `did_you_mean`, a language-server\n"
              '# offer) and record site (an ide.kl report) by KIND and key MODULE:FUNCTION#K (the klk module,\n'
              "# the Kl function the site is in, K telling that function's sites of one KIND apart), and its\n"
              "# place klk/F.kl:LINE. Generated from klk's sources by `sh6.py sites`, which fails on a key at\n"
              '# two places or not at its place (invariant 15).\n')


# ---- props ---------------------------------------------------------------------------------------

def form_props(a):
    """Properties of the klc's tools."""
    rep = Report('props', a)
    tmp = tmpdir(a, 'props')
    k = a.klc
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
        r = replay(k, instantiate(f, tmp), tmp, env=env_of(session_env(f), tmp))
        if r[0] not in (0, 1) or b'<panic>' in r[3] or b'an internal error' in r[1]:
            rep.differ(f'lsp crash {os.path.relpath(f, HOME)}', f'status {r[0]}')
            if b'an internal error' in r[1]:
                rep.count('sessions with an internal error')
    if 'lsp' in parts:
        pool(a, readable(a, rep, [f for i, f in enumerate(f for f in session_files(a) if '/gen/' in f) if i % a.every == 0]), lsp_one)
    # R2's property (SELF_HOSTING_PLAN §89): every request and every publish answered from the
    # analyses the server kept, then again with every analysis dropped (KLK_LSP_CACHECHECK=1, an
    # invalidate-everything server's answer now): the same. On the committed sessions, every
    # tenth generated one (by --every), the supervisor's fixtures and the multidoc sessions, each
    # batch of the last two given at once.
    def cache_one(item):
        kind, name, src = item
        rep.n += 1
        if kind == 'replay':
            r = replay(k, instantiate(src, tmp), tmp, env=env_of(dict(session_env(src), KLK_LSP_CACHECHECK='1'), tmp))
            st, err = r[0], r[3]
        else:
            jd = tempfile.mkdtemp(prefix='cache-', dir=tmp)
            try:
                root = os.path.join(jd, 'md')
                os.makedirs(root)
                st, _, err = live_groups(k, md_resolve(src, root), jd, env_of({'KLK_LSP_CACHECHECK': '1', 'XDG_CACHE_HOME': os.path.join(jd, 'xdg')}))
            finally:
                shutil.rmtree(jd, ignore_errors=True)
        if b'KLK_LSP_CACHECHECK' in err:
            i = err.index(b'KLK_LSP_CACHECHECK')
            rep.differ(f'cache {name}', err[i:i + 600].decode('utf-8', 'replace'))
        elif st not in (0, 1) or b'<panic>' in err:
            rep.differ(f'cache crash {name}', f'status {st}')
    if 'cache' in parts:
        # Every multi-document job each run (two or more didOpens: the committed sessions that
        # have them, the supervisor's fixtures, the multidoc sessions), and a rotating tenth of
        # the single-document ones (the other committed and the generated sessions), chosen by the
        # tree's sources digest (sampled): with one document the server's cache and its absence
        # coincide, so those test only a request that mutates a kept analysis. --cache-all: every job.
        files = [f for f in session_files(a)]
        opens = re.compile(rb'textDocument/didOpen","params":\{"textDocument":\{"uri":"([^"]*)"')
        # (distinct URIs: a generated session opens one document again and again)
        multi = lambda f: len(set(opens.findall(open(f, 'rb').read()))) >= 2  # noqa: E731
        every_all = getattr(a, 'cache_all', False)
        mfiles = [f for f in files if multi(f)]
        mset = set(mfiles)
        sfiles = [f for f in files if f not in mset]
        single = sfiles if every_all else sampled(sfiles, a.every)
        items = [('replay', os.path.relpath(f, HOME), f) for f in sorted(mfiles + single)]
        ok = set(readable(a, rep, [y[2] for y in items]))
        items = [x for x in items if x[2] in ok]
        items += [('live', 'fixture ' + n, g) for n, g in sorted(lsp_fixtures(tmp).items())]
        progs = sorted({(os.path.relpath(p, REPO), p) for p, _ in stages.corpus(REPO) if os.path.getsize(p) < SESSION_MAX})
        items += [('live', 'multidoc ' + n, g) for i, (n, g) in enumerate(md_sessions(progs)) if i % a.every == 0]
        print(f'sh6.py props: cache part: {len(mfiles)} multi-document sessions, {len(single)} of {len(sfiles)} single-document'
              f' (sample {sample_offset()} of {SAMPLE_OF}{", every job" if every_all else ""}), {len(items)} jobs', file=sys.stderr)
        pool(a, items, cache_one)
    # Rename keeps the program: each rename's edits applied, the IR the
    # same with the new name read as the old (three kinds of name).
    if 'rename' in parts:
        pool(a, [p for i, (p, o) in enumerate(prog_jobs(a, 4 * a.every)) if '--test' not in o and o[o.index('--target') + 1] == 'x86_64-linux' and p.startswith(REPO)], lambda p: rename_prop(a, rep, k, p, tmp))
    return rep.done()


# ---- applyfix: every quick fix applied and the file checked again (KF16) ----------------

# The fixes allowed to fail the check, each with its reason: lines
# `FILE<TAB>TITLE<TAB>WHY<TAB>reason` (FILE relative to the repository, WHY
# `syntax`, `still`, `scope` or `error`); `#` starts a comment.
APPLYFIX_KNOWN = os.path.join(REPO, 'klk/tools/applyfix-known.txt')


def applyfix_known():
    out = {}
    if os.path.exists(APPLYFIX_KNOWN):
        for ln in open(APPLYFIX_KNOWN, encoding='utf-8'):
            ln = ln.rstrip('\n')
            if not ln.strip() or ln.startswith('#'):
                continue
            f = ln.split('\t')
            if len(f) != 4 or f[2] not in ('syntax', 'still', 'scope', 'error') or not f[3].strip():
                raise SystemExit(f'sh6.py: {APPLYFIX_KNOWN}: a line is FILE<TAB>TITLE<TAB>syntax|still|scope|error<TAB>reason: {ln!r}')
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


def torn_parts(src, edits):
    """A fix that reads one field of a `shared` struct in a `critical` of its own, in a function
    that reads another part of that variable elsewhere: accepted, but the two reads are of two
    moments (SELF_HOSTING_PLAN §163.1). The variable, or None."""
    for e in edits:
        m = re.match(r'\(?critical \{ ([A-Za-z_]\w*)[^{};=]*\.\w+ \}\)?$', e['newText'])
        # (`rx.last` of module `rx` is all of a variable.)
        if not m or re.search(r'^\s*use\b.*\b' + m[1] + r'\b', src, re.M):
            continue
        lines = src.split('\n')
        lo = hi = e['range']['start']['line']
        while lo > 0 and not re.match(r'(?=\S).*\bfn\b', lines[lo]):
            lo -= 1
        while hi + 1 < len(lines) and lines[hi][:1] != '}' and not re.match(r'(?=\S).*\bfn\b', lines[hi + 1]):
            hi += 1
        body = re.sub(r'//.*', '', '\n'.join(lines[lo:hi + 1]))
        reads = re.findall(r'(?<![\w.])' + m[1] + r'(?:\[[^\]]*\])?\.\w+(?![\w(])(?!\s*[-+*/|&^]?=[^=])', body)
        if len(reads) > 1:
            return m[1]
    return None


def form_applyfix(a):
    """Every quick fix the language server offers, applied and the file
    checked again (the Fable review's 3.3, KF16). A fix fails when its
    edit leaves a syntax error the file didn't have (an error of the
    parser's, by `dump-ast`, that it didn't give before), an error the
    server didn't show before (more with its message than before): `scope`
    for an undeclared or unknown name (KF16b), `error` for any other after
    a fix of a warning or a lint (the L2 review's MAJOR-1; a fix of an error
    may reveal the next one); or the diagnostic it fixes is still there (as
    many with its message as before); or it copies one field of a `shared`
    struct where the function reads another too (`torn`). The
    known ones, each with its reason, are in applyfix-known.txt; one not
    met fails a full run."""
    from urllib.parse import unquote
    rep = Report('applyfix', a)
    tmp = tmpdir(a, 'applyfix')
    k = a.klc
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
                    torn = torn_parts(src, edits)
                    if torn:
                        judge(p, title, 'torn', f'{torn} is read in two places of the function, and the fix copies one')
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
                # lifetime it left undeclared, KF16b. A fix of a warning or a lint
                # (a lint at deny is an error with a `code`), "allow on item" among
                # them, must leave no new error of any kind (`error`: the L2
                # review's MAJOR-1, a lint fix that checks only with other fixes).
                # A fix of the checker's error only gets past its own problem
                # (guide 22): the next error it reveals is no failure; 36 such in
                # the corpus, SELF_HOSTING_PLAN §129.9.)
                strict = any(x.get('severity') != 1 or x.get('code') is not None for x in act.get('diagnostics') or [])
                # (The rules of klk/races.kl run last, on a program with no other error: a fix of
                # one reveals none, so any new error is the fix's own.)
                strict = strict or any(m in f[1] for f in fixes for m in ('can lose an update', "can see the handler's update half done", 'can be seen half done'))
                for kk, nn in after.items():
                    if kk[0] == 1 and nn > before.get(kk, 0):
                        if "isn't declared" in kk[1] or 'unknown name' in kk[1]:
                            judge(p, title, 'scope', kk[1][:160])
                            break
                        if strict:
                            judge(p, title, 'error', kk[1][:160])
                            break
        s.note('textDocument/didClose', {'textDocument': {'uri': uri}})
        return True

    def finish(s):
        s.request('shutdown', None)
        s.note('exit', None)
        s.finish([], True)

    def shard(fs):
        xdg = os.path.join(tmp, 'xdg-' + digest(fs[0].encode()))
        fresh(xdg)
        s = None
        have = {}  # (the server's own environment: a program's `// klc-env:` lines)
        for p in fs:
            own = file_env(p)
            if s is not None and own != have:
                finish(s)
                s = None
            if s is None:
                have = own
                s = FixSession(k, tmp, env_of(dict(own, XDG_CACHE_HOME=xdg)))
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
            finish(s)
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
    units = {}   # a line's UTF-16 offset at each of its characters, made once: a line may be long

    def off(q):
        ln = q['line']
        if ln >= len(lines_start):
            return len(text)
        s = lines_start[ln]
        if ln not in units:
            e = lines_start[ln + 1] - 1 if ln + 1 < len(lines_start) else len(text)
            line = text[s:e]
            units[ln] = range(e - s) if line.isascii() else [0, *itertools.accumulate(1 + (c > '\uffff') for c in line)][:-1]
        # (The first character at or after the position; the line's end past its last.)
        return s + bisect.bisect_left(units[ln], q['character'])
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
    g = Gen(1)
    g.init()
    g.open(uri_of(p), text)
    # (R4b, SELF_HOSTING_PLAN §123: renames from a module of the program too, its first `use`d
    # module beside it opened after the program, so the program's analysis answers them, the
    # rename's own recheck included; their kinds counted as `module ...`.)
    docs = [('', p, text, 16)]
    if os.path.basename(p) == 'main.kl':
        used = sorted(set(re.findall(r'^use\s+([a-z_][a-z0-9_]*)\s*;', text, re.M)))
        mp = next((os.path.join(d, u + '.kl') for u in used if os.path.isfile(os.path.join(d, u + '.kl'))), None)
        if mp is not None:
            mtext = open(mp, encoding='utf-8', errors='replace').read()
            g.open(uri_of(mp), mtext)
            docs.append(('module ', mp, mtext, 8))
    tried = []
    for pre, dp, dtext, most in docs:
        names = sorted({t for _, t in tokens(dtext) if re.match(r'[a-z_][a-z0-9_]*$', t) and len(t) > 1 and t not in KEYWORDS})
        for o, t in tokens(dtext)[::7][:most]:
            if not re.match(r'[A-Za-z_]\w*$', t) or t in KEYWORDS:
                continue
            others = [n for n in names if n != t]
            for kind, new in (('same', fresh_name(len(t), words, t)), ('longer', fresh_name(len(t) + 3, words, t + '+')), ('existing', others[int(digest(t.encode()), 16) % len(others)] if others else None)):
                if new is None:
                    continue
                # (The uses of what is renamed, first: the rename's edits must
                # be exactly they, review m4.)
                g.at('textDocument/references', uri_of(dp), dtext, o, {'context': {'includeDeclaration': True}})
                g.at('textDocument/rename', uri_of(dp), dtext, o, {'newName': new})
                tried.append((pre + kind, t, new, g.id, o > 0 and dtext[o - 1] == "'", dtext, o))
    g.end()
    lf = os.path.join(tmp, 'ren-' + digest(p.encode()) + '.log')
    open(lf, 'wb').write(g.log())
    st, out = replay(k, lf, tmp, env=env_of(file_env(p), tmp))[:2]
    answers = {}
    for m in out.split(b'\n'):
        try:
            j = json.loads(m)
        except ValueError:
            continue
        if 'id' in j:
            answers[j['id']] = j
    for kind, old, new, rid, mark, dtext, o in tried:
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
        # (Nor a module's name, by `as` (§170): on `sh.area` it gives `area`'s. Only the name
        # after `as`, or before a `.` and not after one.)
        by_as = re.search(r'^use [^;]* as %s;' % re.escape(old), dtext, re.M) and (
            re.search(r'\bas\s+$', dtext[:o]) or (dtext[o + len(old):o + len(old) + 1] == '.' and dtext[o - 1:o] != '.'))
        bad = 'no references' if mark or known or by_as else rename_vs_references(changes, answers.get(rid - 1, {}).get('result'), old, new)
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
        if kind.endswith('existing'):
            # (lsp_tests' rule: a rename to a name in use, if made, compiles;
            # its program is another one.)
            rep.count(f'rename {kind} kept')
            continue
        back = replace_word(ir, new.encode(), old.encode())
        # (A local's IR name is cut to lower.kl's LOCAL_NAME_CAP, 256 bytes: read that back too.)
        if len(old) > 256:
            back = replace_word(back, new.encode()[:256], old.encode()[:256])
        # (A shorthand field pattern renamed grows, `W { w }` to `W { q: w }`:
        # columns move then, as for a longer name.)
        grows = any(len(e['newText']) != e['range']['end']['character'] - e['range']['start']['character'] or e['range']['start']['line'] != e['range']['end']['line'] for es in changes.values() for e in es)
        if kind.endswith('longer') or grows:
            back, base = re.sub(rb'\d+', b'N', back), re.sub(rb'\d+', b'N', base_ir)
        else:
            base = base_ir
        if back != base and (os.path.relpath(p, REPO), os.path.relpath(dp, REPO), old) in RENAME_IR_KNOWN:
            rep.count(f'rename {kind} known (IR)')
        elif back != base:
            rep.differ(f'rename {kind} {os.path.relpath(p, REPO)} {old}->{new}', first_difference(base, back))
        else:
            rep.count(f'rename {kind} kept')


# Renames whose IR, read back, differs from the original's though the rename
# is right (program, the document renamed in, name): the property's reading
# back can't tell them. (By document, R4b's review m1: an entry for a module's
# rename doesn't excuse a rename of the same name in the program's file.)
RENAME_IR_KNOWN = {
    # Two structs have a field `b` (`Pk.b`, `Pad.b`), and the derived `Debug`
    # of each prints ", b: ": one string constant, interned once. Renaming one
    # field splits it in two, so the constants after it are numbered anew
    # (found when KF20's review fix-ups moved `--every`'s sample onto it;
    # SELF_HOSTING_PLAN §93.7).
    ('klk/tools/stage-edge/d2_helpers2.kl', 'klk/tools/stage-edge/d2_helpers2.kl', 'b'),
    # The same with a type's name: main.kl's `Point` and geo.kl's both print as
    # "Point { x: ", one constant; geo's `Point` or its field `x` renamed (from
    # geo.kl, R4b's module renames, SELF_HOSTING_PLAN §123) splits it.
    ('tests/run/traits_names/main.kl', 'tests/run/traits_names/geo.kl', 'Point'),
    ('tests/run/traits_names/main.kl', 'tests/run/traits_names/geo.kl', 'x'),
    # The program's own iter.kl has an `Enumerate`, as lib/iter.kl does: the library's types
    # made of it are named `$iter.Enumerate<..>` in LLVM to keep the two apart. Renaming the
    # program's (from iter.kl, R4b) ends the clash, so they are named `iter.Enumerate<..>` (and an
    # `<invalid Option<..>>` constant is made again): right, but not the same IR read back.
    ('tests/run/gtraits_iter_types/main.kl', 'tests/run/gtraits_iter_types/iter.kl', 'Enumerate'),
    # The same with the program's num.kl and lib/'s `num.TryFromIntError` (the rotating sample came
    # to it on PF3's day; the klc before PF3 gives the same difference, SELF_HOSTING_PLAN §161.7).
    ('tests/run/gtraits_num_types/main.kl', 'tests/run/gtraits_num_types/num.kl', 'TryFromIntError'),
    # One constant again, "Enumerate { iter: ", of the program's `Enumerate` and lib/iter.kl's: the
    # program's field renamed splits it (the rotating sample came to it on the getters' branch; main's
    # klc gives the same IR, SELF_HOSTING_PLAN §165.3).
    ('tests/run/gtraits_iter_symbols/main.kl', 'tests/run/gtraits_iter_symbols/iter.kl', 'iter'),
}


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
    """The program's IR, with some of its files' texts replaced: read whole (OUT_MAX), since the
    rename property compares it after replacing the name back. With OUT_READ's head and a digest
    of the rest, a name that occurs past the first 16 MiB (klk/main.kl's IR is 90 MB) made the
    digests differ and a longer name moved the head's cut (SELF_HOSTING_PLAN §96.4)."""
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
    r = run([k, 'build', '--emit-ll', '-o', '-', '--target', 'x86_64-linux', os.path.basename(p)], work, env=env_of(file_env(p)), read=OUT_MAX)
    shutil.rmtree(work, ignore_errors=True)
    return r[1] if r[0] == 0 else None


# ---- nochange ----------------------------------------------------------------------------------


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


# ---- the command line ------------------------------------------------------------------------------

FORMS = {'props': form_props, 'applyfix': form_applyfix, 'onoff': form_onoff, 'sites': form_sites, 'sessions': form_sessions}


def add_args(s, name):
    s.add_argument('--klc', default=default_klc(), help='the klc judged (default build/klc; klc-tools beside it)')
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--probes', type=int, default=None, metavar='N', help="also every Nth probe of SH5's corpus")
    s.add_argument('--jobs', type=int, default=12)
    s.add_argument('--any-build', action='store_true', help="judge a klc whose BUILD-INFO isn't this tree's sources")
    s.add_argument('--keep', metavar='DIR')
    s.add_argument('--tmp', default=os.path.join(HOME, '.cache/kl-sh6-tmp/run'))
    s.add_argument('--sessions', default=os.path.join(SH6, 'sessions'))
    if name == 'sites':
        s.add_argument('--count', action='store_true')
    if name == 'applyfix':
        s.add_argument('files', nargs='*', metavar='FILE', help='only these (a partial run: applyfix-known.txt not judged for stale entries)')
    if name == 'props':
        s.add_argument('--parts', default='fmt,doc,lsp,rename,cache', help='the properties judged')
        s.add_argument('--cache-all', action='store_true', help='part cache: every single-document session too, not a rotating tenth (R2, \u00a789.6)')


def sources_digest():
    """The digest of the sources klk and klc-tools are built from: every
    klk/*.kl, lib/*.kl and runtime/klrt.c, by name and contents (BUILD-INFO's
    `sources`, written by bootstrap/build.sh and klk/tools/build-tools.sh):
    bootstrap/sources_digest.py's."""
    sys.path.insert(0, os.path.join(REPO, 'bootstrap'))
    import sources_digest
    return sources_digest.digest(REPO)


SAMPLE_OF = 10


def sample_offset():
    """Which tenth of the single-document jobs the cache gates run (R2's review, MINOR 5): a
    deterministic function of the tree's sources digest, so a given tree always runs the same
    sample and an edit to the sources moves it (`SELF_HOSTING_PLAN` §89.6)."""
    return int(sources_digest(), 16) % SAMPLE_OF


def sampled(items, every=1, offset=None):
    """The rotating sample of ITEMS (a list in a stable order): every (SAMPLE_OF * EVERY)th, from
    the tree's offset."""
    off = sample_offset() if offset is None else offset
    return [x for i, x in enumerate(items) if i % (SAMPLE_OF * every) == off % (SAMPLE_OF * every)]


def known_build(a):
    """None if the klc judged has a `klc-tools` beside it that bootstrap/build.sh or
    klk/tools/build-tools.sh built from this tree's sources (its BUILD-INFO); else why not (SH6b's
    review, m8.1: every gate runs a known klc-tools). `--any-build` skips the tree part (the pair is still checked)."""
    d = os.path.dirname(a.klc)
    if a.any_build:
        # (Skips the tree part only: the pair is still checked, the P4 review's NIT 3.)
        why = pair_problem(a.klc)
        return f'{why} (or --any-build)' if why else None
    if not os.path.exists(os.path.join(d, 'klc-tools')):
        return f'no klc-tools beside {a.klc} (bootstrap/build.sh, or klk/tools/build-tools.sh --out {d})'
    info = os.path.join(d, 'BUILD-INFO')
    if not os.path.exists(info):
        return f'{d}/klc-tools has no BUILD-INFO: build it with klk/tools/build-tools.sh --out {d} (or --any-build)'
    got = dict(l.split(' ', 1) for l in open(info).read().splitlines() if ' ' in l)
    if got.get('sources') != sources_digest():
        return f'{d}/klc-tools was built from other sources ({info}): rebuild with klk/tools/build-tools.sh (or --any-build)'
    # (And the binaries are the ones BUILD-INFO records: neither half rebuilt by hand since, the
    # P4 review's MINOR 1.)
    why = pair_problem(a.klc, REPO)
    if why:
        return f'{why} (or --any-build)'
    sys.stderr.write(f'sh6.py: {d}: ' + '; '.join(open(info).read().splitlines()) + '\n')
    return None


def run_form(a):
    a.klc = os.path.abspath(a.klc)
    why = known_build(a) if a.cmd != 'sessions' else None
    if why:
        print(f'HARNESS {a.cmd}: {why}')
        return 1
    if a.keep:
        a.keep = os.path.abspath(a.keep)
    if a.probes is None and a.cmd not in ('sessions',):
        a.probes = 0
    os.makedirs(a.tmp, exist_ok=True)
    return FORMS[a.cmd](a)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest='cmd', required=True)
    for name in FORMS:
        add_args(sub.add_parser(name), name)
    a = ap.parse_args()
    as_on_the_pc()
    # (klc finds lib/ and the runtime through KLK_LIB, `lib` by default; the
    # forms run in temporary directories. SH6c.)
    os.environ.setdefault('KLK_LIB', os.path.join(REPO, 'lib'))
    sys.exit(run_form(a))


if __name__ == '__main__':
    main()
