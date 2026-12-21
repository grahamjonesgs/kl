#!/usr/bin/env python3
"""The refactor gate (SELF_HOSTING_PLAN §87, the post-h2 design's step P0): a refactor of klk must
change no stored answer, except those whose input is a klk source it edited.

  klk/tools/refactor_check.py [--base REV] [--klc K] [--quick] [--only G,G...] [--skip G,G...]
                              [--log DIR | --from-log DIR] [--allow-partial] [--no-lock]
                              [--comments-only] [--no-gates]
                              [--speed --base-klc K0 [--base-tree DIR] [--runs N]]
  klk/tools/refactor_check.py --tree        (the tree under test, as gates.sh's summary records it)

Three checks, each optional but the first:

1. **The gates, classified** (unless --no-gates). klk/tools/gates.sh runs with K (default
   build/klc; `--quick`, `--only`, `--skip` passed on; `--log DIR` keeps its logs) under the
   corpus lock, which this tool takes (`flock -o ~/.cache/kl-oracle-full.lock`) unless one of its
   callers holds it already (/proc/locks; `--no-lock` runs without it); or `--from-log DIR` reads
   a finished run's logs. Then (SELF_HOSTING_PLAN §87.6, the A1 review's MAJOR 1 and 2):
   - **The summary** (DIR/summary.txt, which gates.sh removes at its start and writes as it
     exits) must be this run's and this tree's: gates.sh's exit status the summary's `exit`
     (when this tool ran it; the summary newer than the run), 0 or 1, and in step with its
     gates; its head, worktree digest and sources those of the tree under test
     (klk/tools/treeid.py: the edits made since a `--from-log` run fail it); and a whole run:
     every gate PASS or FAIL, no flags (`--quick`, `--only`, `--skip`, `--no-probes`,
     `--allow-skips`), no warning. `--allow-partial` accepts a partial run, reported loudly:
     its PASS is not the gate's verdict.
   - **Every record** the stored-answer gates (expect, lint, lintrun, unitgold, lspgold, frozen;
     lint and lintrun are expect.py runs, read as expect's, SELF_HOSTING_PLAN §94) report as
     differing, new or stale is classified against REV (default: the merge base with main).
     Allowed, and nothing else: an edited file's frozen `fmtmut` record (DIFF of an edited file,
     NEW of an added one, STALE of a deleted one), and a `fmt-repo` record as a formatted file's
     would change (NEW `same` of an added file, STALE of a deleted one; a guide fence's NEW
     `same` or STALE in an edited Markdown file). A fmt-repo DIFF is never allowed: the record
     is `same` while the file is `klc fmt`-clean, so a DIFF means it no longer is.
   - **Each tool's final count line** must account for its records (`differ` and `stale` equal
     the records listed), and its other counts (unstable, property, harness failures, expect's
     own-line failures) must be 0: an allowed difference can't hide another failure in the same
     gate. A tool that printed no count line, or failed with a status other than 1, fails it.
   - Every other gate must pass.
2. **--comments-only** (the comment rewrites, P1): every .kl file that differs from REV has the
   same tokens as REV's (klc `dump-ast --tokens`: comments and doc comments are not tokens, and
   the spans are dropped). An added or deleted .kl file fails it. A changed file that isn't Kl
   is listed under REVIEW: a reviewer must read it. A lib/ file whose doc comments changed is
   flagged USER-VISIBLE: lib/'s doc comments are hover and completion documentation, so the
   tokens being equal doesn't make the change invisible (lspgold's records show it, and the
   gates refuse it).
3. **--speed --base-klc K0** (P5, P6, P8 and R7, the design's 0.1): K against K0, the step's
   base build (klk/tools/build-tools.sh in a checkout of REV):
   - `klc check klk/main.kl` (each its own tree's), the median of N (default 5) runs,
     interleaved: within 5%; its peak memory shown;
   - U and the worker's peak from tests/lsp/bench/bench.py (K0 on --base-tree's documents):
     within 10%;
   - the self-build, `klc build --target x86_64-linux klk/main.kl` of each tree: the median of
     3, within 10%.
   The base tree is --base-tree, else REV's klk/, lib/, runtime/ and tests/lsp/ unpacked
   (`git archive`). Timing is noisy: run it on a quiet machine (the bench refuses above load 2,
   its --max-load).

Exit 0 when every check run passes, 1 when one fails, 2 when the tool can't run. Run it under the
machine's heavy-job scope (klk/tools/README.md); the corpus lock is taken here.
klk/tools/refactor_check_test.py is its test (the A1 review's repros among its cases).
"""
import argparse
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from klpaths import REPO, default_klc  # noqa: E402
import treeid  # noqa: E402


def TREE():
    """The tree under test (treeid.tree_id of this checkout)."""
    return treeid.tree_id(REPO)

STORED = ['expect', 'lint', 'lintrun', 'unitgold', 'lspgold', 'frozen']
BENCH = os.path.join(REPO, 'tests/lsp/bench/bench.py')


def say(*a):
    print(*a, flush=True)


def read(path):
    with open(path, encoding='utf-8', errors='replace') as f:
        return f.read()


def git(*args):
    return subprocess.run(['git', '-C', REPO, *args], capture_output=True, text=True, check=True).stdout


def changed_files(base):
    """{path: status} of the files that differ between BASE and the working tree (A, M, D)."""
    out = {}
    for ln in git('diff', '--name-status', '--no-renames', base).splitlines():
        st, path = ln.split('\t', 1)
        out[path] = st[0]
    for path in git('ls-files', '--others', '--exclude-standard').splitlines():
        out[path] = 'A'
    return out


# ---- 1. the gates, classified ----------------------------------------------------------------

# gates.sh's gates (a summary must list each PASS or FAIL: a partial run is no verdict).
GATES = ['build-info', 'corpus', 'expect', 'lint', 'lintrepo', 'lintrun', 'unitgold', 'unittests', 'lspgold', 'lspnocache', 'frozen', 'selfcheck',
         'props', 'applyfix', 'fixedpoint', 'suite']
LOCK = os.path.expanduser('~/.cache/kl-oracle-full.lock')

# The lines the stored-answer tools print for a record that differs, is new or is stale:
# (tool, regex) -> the groups (key, shard-or-family).
PATTERNS = {
    'expect': [re.compile(r'^(DIFF|NEW|STALE) (.+?) \(([^()]+)\)(?::.*)?$')],
    'lspgold': [re.compile(r'^(DIFF|NEW|STALE) (.+?) \((lsp-[a-z]+)\)(?:.*)?$')],
    'frozen': [re.compile(r'^DIFF ([a-z]+) (.+?): `check` gives'),
               re.compile(r'^(DIFF|NEW) ([a-z]+) (.+?): (?:stored|.*no expectation)'),
               re.compile(r'^(STALE) (.+?): stored, but no job')],
    'unitgold': [re.compile(r'^(DIFF) unit (\S+)'), re.compile(r'^(STALE) (\S+): ')],
}

# Each tool's final count line (its last line but the skips): the counts by name. A gate's records
# must account for its `differ` and `stale`, and every other count must be 0 (the review's MAJOR 2:
# an allowed difference must not hide a property, unstable or harness failure in the same gate).
COUNTS = {
    'expect': (re.compile(r'^expect\.py: (\d+) jobs checked; (\d+) differ, (\d+) fail their own lines, (\d+) stale, '
                          r'(\d+) unstable, (\d+) harness failures;'),
               ['jobs', 'differ', 'own', 'stale', 'unstable', 'harness']),
    'lspgold': (re.compile(r'^lspgold\.py: (\d+) jobs checked; (\d+) differ, (\d+) stale, (\d+) unstable, (\d+) harness failures;'),
                ['jobs', 'differ', 'stale', 'unstable', 'harness']),
    'frozen': (re.compile(r'^frozen\.py: (\d+) jobs checked; (\d+) differ, (\d+) stale, (\d+) unstable, '
                          r'(\d+) property failures, (\d+) harness failures;'),
               ['jobs', 'differ', 'stale', 'unstable', 'property', 'harness']),
    'unitgold': (re.compile(r'^unitgold: (\d+) programs \([^)]*\), (\d+) differ, (\d+) stored'),
                 ['jobs', 'differ', 'stored']),
}
# gates.sh's lint and lintrun gates are expect.py runs (`--only lint,lintfix`, `--only lintrun`):
# their records and count line are expect's (SELF_HOSTING_PLAN §94: lint1b's gates, lspA2's tool).
for _g in ('lint', 'lintrun'):
    PATTERNS[_g] = PATTERNS['expect']
    COUNTS[_g] = COUNTS['expect']
# The counts that must be 0 (what they are, for the report).
ZERO = {'own': 'fail their own lines', 'unstable': 'unstable', 'property': 'property failures', 'harness': 'harness failures'}


def records(tool, log):
    """[(what, shard, key, line, body)] of a stored-answer gate's log; `body` the lines printed
    under the record's line (expect's diff of a new record: is it `same`?). frozen's `DIFF ...:
    `check` gives` lines (`check` and the build disagree) are `CHECK` records: never allowed."""
    out = []
    for ln in log.splitlines():
        for i, rx in enumerate(PATTERNS[tool]):
            m = rx.match(ln)
            if not m:
                continue
            g = m.groups()
            if tool == 'frozen':
                if i == 0:
                    out.append(('CHECK', 'frozen-' + g[0], g[1], ln, []))
                elif g[0] == 'STALE':
                    fam, key = g[1].split(' ', 1) if ' ' in g[1] else ('?', g[1])
                    out.append((g[0], 'frozen-' + fam, key, ln, []))
                else:
                    out.append((g[0], 'frozen-' + g[1], g[2], ln, []))
            elif tool == 'unitgold':
                out.append((g[0], 'unit', g[1], ln, []))
            else:
                out.append((g[0], g[2], g[1], ln, []))
            break
        else:
            if out:
                out[-1][4].append(ln)
    return out


def counts(tool, log):
    """The tool's last count line's counts ({name: int}), None if it printed none (it didn't finish)."""
    rx, names = COUNTS[tool]
    got = None
    for ln in log.splitlines():
        m = rx.match(ln)
        if m:
            got = dict(zip(names, map(int, m.groups())))
    return got


def new_is_same(body):
    """Is expect's new record (the diff under its NEW line) the single line `same`?"""
    plus = [x for x in body if x.startswith('+') and not x.startswith('+++')]
    minus = [x for x in body if x.startswith('-') and not x.startswith('---')]
    return plus == ['+same'] and minus in ([], ['-'])


def allowed(what, shard, key, body, changed):
    """(allowed?, why) of a record: a refactor may change only the fmt records of the files it
    edits, and only as a formatted file's would (the review's MINOR 2):
    - fmt-repo (`fmt PATH`, or `fmt PATH:LINE` for a guide's fence): a record is `same` while the
      file is `klc fmt`-clean, so a DIFF means the file is no longer formatted (or no longer
      parses): never allowed. NEW only as `same`, for an added file (or a fence of an edited
      Markdown file: its fences move); STALE only for a deleted file (or a moved fence).
    - frozen fmtmut (`PATH`: a mutant of the file, whose digest follows the file): DIFF for an
      edited file, NEW for an added one, STALE for a deleted one.
    `changed` is {path: A, M or D} against the base."""
    if shard == 'fmt-repo' and key.startswith('fmt '):
        path, _, line = key[4:].partition(':')
        st = changed.get(path)
        if st is None:
            return False, 'not a file this step edits'
        fence = bool(line)
        if what == 'DIFF':
            return False, 'a fmt-repo DIFF: the file is no longer `klc fmt`-clean (or no longer parses)'
        if what == 'NEW':
            if not new_is_same(body):
                return False, 'a new fmt-repo record that isn\'t `same`: the file is not `klc fmt`-clean'
            return (True, '') if st == 'A' or (fence and st == 'M') else (False, f'a new fmt record of a file {"edited" if st == "M" else "deleted"}, not added')
        if what == 'STALE':
            return (True, '') if st == 'D' or (fence and st == 'M') else (False, 'a stale fmt record of a file not deleted')
        return False, what
    if shard == 'frozen-fmtmut':
        st = changed.get(key)
        want = {'DIFF': 'M', 'NEW': 'A', 'STALE': 'D'}.get(what)
        if st is not None and st == want:
            return True, ''
        return False, 'not a file this step edits' if st is None else f'a fmtmut {what} of a file {st}'
    return False, 'a record a refactor may not change'


def parse_summary(sp):
    """gates.sh's summary.txt: {'version', 'klc', 'head', 'dirty', 'worktree', 'sources', 'flags',
    'exit', 'results': {gate: PASS|FAIL|SKIP}, 'skips': {gate: why}, 'warnings': [...], 'fails': {gate: line}}."""
    out = {'results': {}, 'skips': {}, 'warnings': [], 'fails': {}}
    with open(sp, encoding='utf-8', errors='replace') as f:
        text = f.read()
    for ln in text.splitlines():
        m = re.match(r'^(PASS|FAIL|SKIP)\s+(\S+)\s*(.*)$', ln)
        if m:
            out['results'][m.group(2)] = m.group(1)
            if m.group(1) == 'SKIP':
                out['skips'][m.group(2)] = m.group(3).strip('()')
            if m.group(1) == 'FAIL':
                out['fails'][m.group(2)] = m.group(3)
            continue
        if ln.startswith('WARNING'):
            out['warnings'].append(ln)
            continue
        k, _, v = ln.partition(' ')
        if k == 'gates-summary':
            out['version'] = v
        elif k in ('klc', 'head', 'dirty', 'worktree', 'sources', 'flags', 'exit', 'tree'):
            out[k] = v
    return out


def check_summary(sp, tree, rc=None, allow_partial=False):
    """(ok, partial, report lines, summary) of gates.sh's summary SP against the tree under test
    (treeid.tree_id) and, when refactor_check ran gates.sh, its exit status RC (the review's
    MAJOR 1). Refused: no summary; a summary of before §87.6 (no `gates-summary 2`); a run that
    never ended (no `exit`) or whose status isn't the one gates.sh returned; another tree (its
    head, worktree digest or sources); a partial run (flags, a gate not run, a warning) unless
    ALLOW_PARTIAL, which reports it loudly."""
    lines = []
    if not os.path.exists(sp):
        return False, False, [f'FAIL  no {sp}: gates.sh never wrote its summary (it didn\'t run, or this is not its log directory)'], None
    s = parse_summary(sp)
    ok, partial = True, False
    if s.get('version') != '2':
        return False, False, [f'FAIL  {sp}: not a gates-summary 2 (a summary from before SELF_HOSTING_PLAN §87.6 records no tree, flags or status)'], s
    if 'exit' not in s:
        ok = False
        lines.append('FAIL  the summary has no `exit` line: the run was killed before it ended')
    elif rc is not None and str(rc) != s['exit']:
        ok = False
        lines.append(f'FAIL  gates.sh exited {rc}, but the summary says `exit {s["exit"]}`: not this run\'s summary')
    elif s['exit'] not in ('0', '1'):
        ok = False
        lines.append(f'FAIL  gates.sh exited {s["exit"]}: it could not run (see its output)')
    fails = [g for g, r in s['results'].items() if r == 'FAIL']
    if s.get('exit') in ('0', '1') and (s['exit'] == '0') != (not fails):
        ok = False
        lines.append(f'FAIL  the summary\'s `exit {s["exit"]}` and its gates ({len(fails)} failed) disagree')
    for k in ('head', 'worktree', 'sources'):
        if s.get(k) != tree[k]:
            ok = False
            lines.append(f'FAIL  another tree: the summary\'s {k} is {s.get(k, "(none)")}, the tree under test\'s {tree[k]}')
    if s.get('dirty') != tree['dirty']:
        ok = False
        lines.append(f'FAIL  the summary\'s tree was {"dirty" if s.get("dirty") == "1" else "clean"}, the tree under test is {"dirty" if tree["dirty"] == "1" else "clean"}')
    why = []
    if s.get('flags', 'none') != 'none':
        why.append(f'flags {s.get("flags")}')
    missing = [g for g in GATES if g not in s['results']]
    skipped = [f'{g} ({s["skips"][g]})' for g in GATES if s['results'].get(g) == 'SKIP']
    if missing:
        why.append('gates missing: ' + ', '.join(missing))
    if skipped:
        why.append('gates not run: ' + ', '.join(skipped))
    why += s['warnings']
    if why:
        partial = True
        if allow_partial:
            lines.append('PARTIAL  --allow-partial: a partial run is NOT the gate\'s verdict:')
        else:
            ok = False
            lines.append('FAIL  a partial run (give gates.sh no --quick, --only, --skip, --no-probes or --allow-skips):')
        lines += [f'        {x}' for x in why]
    if ok:
        lines.insert(0, f'pass  the summary: this tree ({tree["head"][:12]}{", dirty " + tree["worktree"][:12] if tree["dirty"] == "1" else ", clean"}; '
                        f'sources {tree["sources"][:12]}), exit {s.get("exit")}')
    return ok, partial, lines, s


def lock_held_by_caller(path):
    """The PIDs of this process and its ancestors that hold the lock on PATH, so that our own flock
    would wait for them forever (§87.7):
    - an flock on it in /proc/locks (`flock -o PATH cmd` leaves the holder one of our ancestors);
    - an open fd, inherited or not, that points at the lock file's inode (/proc/PID/fd): the idiom
      `( flock 9; refactor_check ... ) 9>PATH` holds it through the subshell's fd 9, while the
      PID /proc/locks names is that of the `flock 9` that has already exited."""
    try:
        st = os.stat(path)
    except OSError:
        return []
    want = f'{os.major(st.st_dev):02x}:{os.minor(st.st_dev):02x}:{st.st_ino}'
    holders = set()
    try:
        with open('/proc/locks') as fh:
            proc_locks = fh.read().splitlines()
        for ln in proc_locks:
            f = ln.split()
            if len(f) >= 6 and f[1] == 'FLOCK' and '->' not in f and f[5] == want:
                holders.add(int(f[4]))
    except OSError:
        pass
    out, p = [], os.getpid()
    while p > 1:
        if p in holders or has_fd_on(p, st):
            out.append(p)
        try:
            with open(f'/proc/{p}/stat') as fh:
                p = int(fh.read().rsplit(')', 1)[1].split()[1])
        except (OSError, ValueError, IndexError):
            break
    return out


def has_fd_on(pid, st):
    """Does process PID have an open fd on the file whose os.stat is ST?"""
    try:
        fds = os.listdir(f'/proc/{pid}/fd')
    except OSError:
        return False
    for fd in fds:
        try:
            x = os.stat(f'/proc/{pid}/fd/{fd}')
        except OSError:
            continue
        if (x.st_dev, x.st_ino) == (st.st_dev, st.st_ino):
            return True
    return False


def run_locked(cmd, lock, period=60):
    """cmd's exit status, run under `flock -o LOCK`; while another run holds the lock, a message
    every PERIOD seconds (§87.7) instead of a silent wait. (flock's -E gives a timeout its own
    status, 200, so that it isn't taken for the command's.)"""
    t0 = time.time()
    while True:
        rc = subprocess.run(['flock', '-w', str(period), '-E', '200', '-o', lock] + cmd).returncode
        if rc != 200:
            return rc
        say(f'refactor_check: still waiting for the corpus lock {lock} ({int(time.time() - t0)} s: another whole-corpus run holds it)')


def run_gates(a):
    """gates.sh run under the corpus lock (taken here unless a caller holds it, or --no-lock):
    (log dir, gates.sh's exit status, the time it started)."""
    log = a.log or tempfile.mkdtemp(prefix='kl-refactor-', dir=os.path.expanduser('~/.cache'))
    os.makedirs(log, exist_ok=True)
    cmd = [os.path.join(HERE, 'gates.sh'), '--klc', a.klc, '--log', log]
    if a.quick:
        cmd.append('--quick')
    if a.only:
        cmd += ['--only', a.only]
    if a.skip:
        cmd += ['--skip', a.skip]
    # (An old summary never stands for this run, even if gates.sh doesn't start.)
    try:
        os.remove(os.path.join(log, 'summary.txt'))
    except FileNotFoundError:
        pass
    if a.no_lock:
        say(f'refactor_check: WARNING: --no-lock: gates.sh runs WITHOUT the corpus lock {LOCK}')
    else:
        held = lock_held_by_caller(LOCK)
        if held:
            say(f'refactor_check: the corpus lock {LOCK} is held by our caller (PID {held[0]})')
        else:
            say(f'refactor_check: taking the corpus lock {LOCK} (it waits while another whole-corpus run holds it)')
            say(f'refactor_check: {" ".join(cmd)}')
            t0 = time.time()
            return log, run_locked(cmd, LOCK), t0
    say(f'refactor_check: {" ".join(cmd)}')
    t0 = time.time()
    rc = subprocess.run(cmd).returncode
    return log, rc, t0


def classify(log_dir, changed):
    """Each stored-answer gate's records, reconciled with its count line, and the other gates'
    results: (ok, report lines). CHANGED is {path: A, M or D}."""
    sp = os.path.join(log_dir, 'summary.txt')
    s = parse_summary(sp) if os.path.exists(sp) else None
    if not s or not s['results']:
        return False, [f'FAIL  {sp}: no gate results']
    lines, ok = [], True
    for gate in GATES:
        res = s['results'].get(gate)
        if res in (None, 'SKIP'):
            continue
        if gate not in STORED:
            if res != 'PASS':
                ok = False
                lines.append(f'FAIL  {gate}: a gate other than a stored answer\'s failed ({s["fails"].get(gate, "")})')
            else:
                lines.append(f'pass  {gate}')
            continue
        lp = os.path.join(log_dir, gate + '.log')
        if not os.path.exists(lp):
            ok = False
            lines.append(f'FAIL  {gate}: no {lp}')
            continue
        text = read(lp)
        g_ok, g_lines = judge_gate(gate, res, s['fails'].get(gate, ''), text, changed)
        ok &= g_ok
        lines += g_lines
    return ok, lines


def judge_gate(gate, res, fail_line, text, changed):
    """(ok, lines) of one stored-answer gate: its records classified, and its count line
    reconciled with them."""
    lines = []
    recs = records(gate, text)
    c = counts(gate, text)
    problems = []
    if c is None:
        problems.append(f'no final count line: {gate} did not finish')
    else:
        for k, what in ZERO.items():
            if c.get(k):
                problems.append(f'{c[k]} {what}')
        # (A record's identity as the tool counts it: expect's and lspgold's key, which may have
        # more than one line (expect's IR digest, lspgold's `against` the base); frozen's family and key.)
        keys = {(r[1] if gate == 'frozen' else '', r[2]) for r in recs if r[0] in ('DIFF', 'NEW')}
        stale = [r for r in recs if r[0] == 'STALE']
        if gate == 'unitgold':
            if c['differ'] != len(recs):
                problems.append(f'the count line says {c["differ"]} differ, but {len(recs)} records are listed')
        else:
            if c['differ'] != len(keys):
                problems.append(f'the count line says {c["differ"]} differ, but {len(keys)} records are listed')
            if c['stale'] != len(stale):
                problems.append(f'the count line says {c["stale"]} stale, but {len(stale)} records are listed')
    # (Whatever the count line says: the tools build it from the lists they print, so these lines
    # and the line can't disagree in an honest log.)
    bad_lines = [ln for ln in text.splitlines() if re.match(r'^(PROPERTY|HARNESS|UNSTABLE) ', ln)]
    if bad_lines:
        problems.append(f'{len(bad_lines)} PROPERTY/HARNESS/UNSTABLE lines in the log (the first: {bad_lines[0][:100]})')
    if res == 'PASS' and recs:
        problems.append(f'the summary says PASS, but its log lists {len(recs)} records')
    m = re.match(r'\(exit (\d+)', fail_line or '')
    if res == 'FAIL' and m and m.group(1) != '1':
        problems.append(f'it exited {m.group(1)} (1 is a difference; anything else, a failure of the tool)')
    if res == 'FAIL' and not recs and not problems:
        problems.append('it failed with no difference to classify')
    verdicts = [(r, *allowed(r[0], r[1], r[2], r[4], changed)) if r[0] != 'CHECK' else (r, False, '`check` and the build disagree')
                for r in recs]
    bad = [(r, why) for r, al, why in verdicts if not al]
    good = [r for r, al, _ in verdicts if al]
    if problems or bad:
        lines.append(f'FAIL  {gate}: ' + '; '.join(problems + ([f'{len(bad)} records a refactor may not change'] if bad else []))
                     + (f' ({len(good)} allowed)' if good else ''))
        for r, why in bad[:40]:
            lines.append(f'        {r[0]} [{r[1]}] {r[2]}: {why}')
        if len(bad) > 40:
            lines.append(f'        ... {len(bad) - 40} more')
        return False, lines
    lines.append(f'pass  {gate}' + (f': {len(good)} allowed differences (fmt records of edited files)' if good else '')
                 + (f' ({c["jobs"]} jobs)' if c else ''))
    for r in good:
        lines.append(f'        allowed: {r[0]} [{r[1]}] {r[2]}')
    for ln in text.splitlines():
        if re.match(r'^\S+: \d+ jobs skipped: ', ln):
            lines.append(f'        (note: {ln})')
    return True, lines


# ---- 2. --comments-only -----------------------------------------------------------------------

def tokens(klc, path):
    """klc's tokens of the file at PATH without their spans (klc, else klc-tools: `dump-ast`)."""
    for exe in (klc, os.path.join(os.path.dirname(klc), 'klc-tools')):
        p = subprocess.run([exe, 'dump-ast', '--tokens', path], capture_output=True)
        if p.returncode == 0 or b'unknown command' not in p.stderr:
            break
    if p.returncode != 0:
        raise RuntimeError(f'{exe} dump-ast --tokens {path}: status {p.returncode}: {p.stderr.decode(errors="replace")[:300]}')
    out = []
    for ln in p.stdout.decode('utf-8', 'surrogateescape').splitlines()[1:]:
        out.append(re.sub(r', span: Span \{ lo: \d+, hi: \d+ \}', '', ln))
    return out


def doc_comments(text):
    """The doc comment lines (`///`, `//!`) of a Kl source, stripped: they are not tokens, but lib/'s
    become hover and completion documentation."""
    return [ln.strip() for ln in text.split('\n') if ln.lstrip().startswith(('///', '//!'))]


def comments_only(a, changed):
    """Every changed .kl file's tokens the same as the base's (NIT 5 of the A1 review: a file that
    isn't Kl is listed as needing a reviewer's reading, and a lib/ file whose doc comments changed
    is flagged as user-visible: they are the hover and completion documentation, so lspgold's
    records of them change, and the gates rightly refuse it)."""
    ok, lines = True, []
    review, visible = [], []
    tmp = tempfile.mkdtemp(prefix='kl-refactor-tok-')
    try:
        for path, st in sorted(changed.items()):
            if not path.endswith('.kl'):
                review.append(f'{st} {path}')
                continue
            if st != 'M':
                ok = False
                lines.append(f'FAIL  {path}: {"added" if st == "A" else "deleted"} (a comment rewrite adds and deletes no file)')
                continue
            old = os.path.join(tmp, 'base.kl')
            with open(old, 'wb') as f:
                f.write(subprocess.run(['git', '-C', REPO, 'show', f'{a.base}:{path}'], capture_output=True, check=True).stdout)
            t0, t1 = tokens(a.klc, old), tokens(a.klc, os.path.join(REPO, path))
            if path.startswith('lib/'):
                d0, d1 = doc_comments(read(old)), doc_comments(read(os.path.join(REPO, path)))
                if d0 != d1:
                    visible.append(path)
            if t0 == t1:
                lines.append(f'pass  {path}: {len(t1)} tokens, the same')
            else:
                ok = False
                i = next((i for i in range(min(len(t0), len(t1))) if t0[i] != t1[i]), min(len(t0), len(t1)))
                lines.append(f'FAIL  {path}: the tokens differ ({len(t0)} before, {len(t1)} now), first at token {i}:')
                lines.append(f'        before: {t0[i] if i < len(t0) else "(the end)"}')
                lines.append(f'        now:    {t1[i] if i < len(t1) else "(the end)"}')
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    for path in visible:
        lines.append(f'USER-VISIBLE  {path}: its doc comments changed: they are hover and completion documentation, '
                     f'not only comments (the gates show it in lspgold\'s records, which a refactor may not change)')
    if review:
        lines.append(f'REVIEW  {len(review)} changed files that aren\'t Kl, not checked here: a reviewer must read them')
        lines += [f'        {x}' for x in review]
    return ok, lines


# ---- 3. --speed -------------------------------------------------------------------------------

def timed(cmd, cwd, env=None):
    """(wall seconds, peak RSS MB, status) of CMD."""
    t0 = time.time()
    p = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
    _, status, ru = os.wait4(p.pid, 0)
    p.returncode = os.waitstatus_to_exitcode(status)
    return time.time() - t0, ru.ru_maxrss // 1024, p.returncode


def base_tree(a, tmp):
    if a.base_tree:
        return os.path.abspath(a.base_tree)
    d = os.path.join(tmp, 'base')
    os.makedirs(d)
    arc = subprocess.run(['git', '-C', REPO, 'archive', a.base, 'klk', 'lib', 'runtime', 'tests/lsp'], capture_output=True, check=True).stdout
    subprocess.run(['tar', '-x', '-C', d], input=arc, check=True)
    return d


def bench_u(klc, docs, tmp, tag):
    out = os.path.join(tmp, f'bench-{tag}.json')
    p = subprocess.run([sys.executable, BENCH, '--klc', klc, '--only=', '--docs', docs, '--json', out], capture_output=True, text=True)
    if p.returncode != 0:
        raise RuntimeError(f'bench ({tag}): status {p.returncode}: {p.stdout[-400:]}')
    import json
    j = json.loads(read(out))
    return j['U'], j['U_peak_mb']


def within(name, base, now, limit, unit, lines):
    r = now / base if base else 1.0
    ok = r <= 1 + limit
    lines.append(f'{"pass" if ok else "FAIL"}  {name}: base {base:.3f}{unit}, now {now:.3f}{unit} ({(r - 1) * 100:+.1f}%, at most +{limit * 100:.0f}%)')
    return ok


def speed(a):
    ok, lines = True, []
    tmp = tempfile.mkdtemp(prefix='kl-refactor-speed-')
    try:
        bt = base_tree(a, tmp)
        env = dict(os.environ)
        env.pop('KLK_LIB', None)
        # klc check klk/main.kl, interleaved.
        c0, c1, m0, m1 = [], [], [], []
        for _ in range(a.runs):
            for k, tree, ts, ms in ((a.base_klc, bt, c0, m0), (a.klc, REPO, c1, m1)):
                t, mb, st = timed([k, 'check', 'klk/main.kl'], tree, env)
                if st != 0:
                    raise RuntimeError(f'{k} check klk/main.kl in {tree}: status {st}')
                ts.append(t)
                ms.append(mb)
        ok &= within(f'`klc check klk/main.kl`, median of {a.runs}', statistics.median(c0), statistics.median(c1), 0.05, ' s', lines)
        lines.append(f'        its peak: base {max(m0)} MB, now {max(m1)} MB')
        # U and the worker's peak.
        u0, p0 = bench_u(a.base_klc, bt, tmp, 'base')
        u1, p1 = bench_u(a.klc, REPO, tmp, 'now')
        ok &= within('U (bench)', u0, u1, 0.10, ' s', lines)
        ok &= within('the worker\'s peak (main.kl alone)', p0, p1, 0.10, ' MB', lines)
        # The self-build.
        b0, b1, bm0, bm1 = [], [], [], []
        for _ in range(3):
            for k, tree, ts, ms, tag in ((a.base_klc, bt, b0, bm0, 'base'), (a.klc, REPO, b1, bm1, 'now')):
                t, mb, st = timed([k, 'build', '--target', 'x86_64-linux', 'klk/main.kl', '-o', os.path.join(tmp, 'klc-' + tag)], tree, env)
                if st != 0:
                    raise RuntimeError(f'{k} build klk/main.kl in {tree}: status {st}')
                ts.append(t)
                ms.append(mb)
        ok &= within('the self-build (klc build klk/main.kl), median of 3', statistics.median(b0), statistics.median(b1), 0.10, ' s', lines)
        lines.append(f'        its peak: base {max(bm0)} MB, now {max(bm1)} MB')
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    return ok, lines


# ---- main -------------------------------------------------------------------------------------

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--base', default=None, help='the step\'s base revision (default: the merge base with main)')
    ap.add_argument('--klc', default=os.environ.get('KLC', default_klc()))
    ap.add_argument('--quick', action='store_true')
    ap.add_argument('--only', default=None)
    ap.add_argument('--skip', default=None)
    ap.add_argument('--log', default=None, help='keep the gates\' logs here')
    ap.add_argument('--from-log', default=None, metavar='DIR', help='classify a finished gates.sh run\'s logs')
    ap.add_argument('--no-gates', action='store_true')
    ap.add_argument('--comments-only', action='store_true')
    ap.add_argument('--speed', action='store_true')
    ap.add_argument('--base-klc', default=None)
    ap.add_argument('--base-tree', default=None)
    ap.add_argument('--runs', type=int, default=5)
    ap.add_argument('--allow-partial', action='store_true',
                    help='accept a partial gates run (--quick, --only, --skip, --no-probes, a warning): reported loudly, never the gate\'s verdict')
    ap.add_argument('--no-lock', action='store_true',
                    help=f'run gates.sh without taking the corpus lock {LOCK} (only if nothing it runs reads the corpus)')
    ap.add_argument('--tree', action='store_true', help='print the tree under test (treeid.py) and exit')
    a = ap.parse_args()
    if a.tree:
        for k in treeid.FIELDS:
            say(f'{k} {TREE()[k]}')
        return 0
    a.klc = os.path.abspath(a.klc)
    if not os.access(a.klc, os.X_OK):
        say(f'refactor_check: no klc at {a.klc}')
        return 2
    if a.speed and not a.base_klc:
        say('refactor_check: --speed needs --base-klc K0 (the base\'s build)')
        return 2
    if a.base is None:
        try:
            a.base = git('merge-base', 'HEAD', 'main').strip()
        except subprocess.CalledProcessError:
            say('refactor_check: no merge base with main: give --base REV')
            return 2
    changed = changed_files(a.base)
    say(f'refactor_check: base {a.base[:12]}, {len(changed)} files differ from it')
    ok = True
    report = []
    partial = False
    if not a.no_gates:
        if a.from_log:
            log, rc, t0 = a.from_log, None, None
        else:
            log, rc, t0 = run_gates(a)
        sp = os.path.join(log, 'summary.txt')
        s_ok, partial, s_lines, s_sum = check_summary(sp, TREE(), rc, a.allow_partial)
        sk = (s_sum or {}).get('klc')
        if sk and os.path.realpath(sk) != os.path.realpath(a.klc):
            s_lines.append(f'WARNING  the gates judged {sk}, but --klc is {a.klc}: --comments-only and --speed judge --klc')
        if s_ok and t0 is not None and os.path.getmtime(sp) < t0:
            s_ok = False
            s_lines.append(f'FAIL  {sp} is older than this run')
        ok &= s_ok
        report += [f'== gates.sh\'s summary ({sp})'] + s_lines
        if os.path.exists(sp):
            g_ok, g = classify(log, changed)
            ok &= g_ok
            report += [f'== the gates, classified ({log})'] + g
    if a.comments_only:
        c_ok, c = comments_only(a, changed)
        ok &= c_ok
        report += ['== --comments-only: the tokens of each changed .kl file'] + c
    if a.speed:
        a.base_klc = os.path.abspath(a.base_klc)
        s_ok, s = speed(a)
        ok &= s_ok
        report += [f'== --speed: {a.klc} against {a.base_klc}'] + s
    say('\n'.join(report))
    if ok and partial:
        say('refactor_check: PASS of a PARTIAL gates run (--allow-partial): NOT the refactor gate\'s verdict')
    else:
        say(f'refactor_check: {"PASS" if ok else "FAIL"}')
    return 0 if ok else 1


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (RuntimeError, subprocess.CalledProcessError) as e:
        say(f'refactor_check: {e}')
        sys.exit(2)
