#!/usr/bin/env python3
"""The refactor gate (SELF_HOSTING_PLAN §87, the post-h2 design's step P0): a refactor of klk must
change no stored answer, except those whose input is a klk source it edited.

  klk/tools/refactor_check.py [--base REV] [--klc K] [--quick] [--only G,G...] [--skip G,G...]
                              [--log DIR | --from-log DIR] [--comments-only] [--no-gates]
                              [--speed --base-klc K0 [--base-tree DIR] [--runs N]]

Three checks, each optional but the first:

1. **The gates, classified** (unless --no-gates). klk/tools/gates.sh runs with K (default
   build/klc; `--quick`, `--only`, `--skip` passed on; `--log DIR` keeps its logs), or
   `--from-log DIR` reads a finished run's logs (gates.sh writes DIR/summary.txt). Every record
   the stored-answer gates (expect, unitgold, lspgold, frozen) report as differing, new or stale
   is classified. Allowed: a `fmt-repo` record (`fmt PATH`) or a frozen `fmtmut` record of a file
   that differs between REV (default: the merge base with main) and the working tree, and nothing
   else. Every other gate must pass, and a stored-answer gate that failed with no difference to
   classify (a harness failure, an unstable record) fails the check.
2. **--comments-only** (the comment rewrites, P1): every .kl file that differs from REV has the
   same tokens as REV's (klc `dump-ast --tokens`: comments and doc comments are not tokens, and
   the spans are dropped). An added or deleted .kl file fails it. Other files are listed.
3. **--speed --base-klc K0** (P5, P6, P8 and R7, the design's 0.1): K against K0, the step's
   base build (klk/tools/build-tools.sh in a checkout of REV):
   - `klc check klk/main.kl` (each its own tree's), the median of N (default 5) runs,
     interleaved: within 5%; its peak memory shown;
   - U and the worker's peak from tests/lsp/bench/bench.py (K0 on --base-tree's documents):
     within 10%;
   - the self-build, `klc build --target x86_64-linux klk/main.kl` of each tree: the median of
     3, within 10%.
   The base tree is --base-tree, else REV's klk/, lib/, runtime/ and tests/lsp/ unpacked
   (`git archive`). Timing is noisy: run it on a quiet machine (the bench refuses above
   nproc/2 load).

Exit 0 when every check run passes, 1 when one fails, 2 when the tool can't run. Run the gates
under the machine's locks (klk/tools/README.md).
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

STORED = ['expect', 'unitgold', 'lspgold', 'frozen']
BENCH = os.path.join(REPO, 'tests/lsp/bench/bench.py')


def say(*a):
    print(*a, flush=True)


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

# The lines the stored-answer tools print for a record that differs, is new or is stale:
# (tool, regex) -> the groups (key, shard-or-family).
PATTERNS = {
    'expect': [re.compile(r'^(DIFF|NEW|STALE) (.+?) \(([^()]+)\)(?::.*)?$')],
    'lspgold': [re.compile(r'^(DIFF|NEW|STALE) (.+?) \((lsp-[a-z]+)\)(?:.*)?$')],
    'frozen': [re.compile(r'^(DIFF|NEW) ([a-z]+) (.+?): (?:stored|`check`|.*no expectation)'),
               re.compile(r'^(STALE) (.+?): stored, but no job')],
    'unitgold': [re.compile(r'^(DIFF) unit (\S+)'), re.compile(r'^(STALE) (\S+): ')],
}


def records(tool, log):
    """[(what, shard, key, line)] of a stored-answer gate's log."""
    out = []
    for ln in log.splitlines():
        for rx in PATTERNS[tool]:
            m = rx.match(ln)
            if not m:
                continue
            g = m.groups()
            if tool == 'frozen':
                if g[0] == 'STALE':
                    fam, key = (g[1].split(' ', 1) + [''])[:2] if ' ' in g[1] else ('?', g[1])
                    out.append((g[0], 'frozen-' + fam, key, ln))
                else:
                    out.append((g[0], 'frozen-' + g[1], g[2], ln))
            elif tool == 'unitgold':
                out.append((g[0], 'unit', g[1], ln))
            else:
                out.append((g[0], g[2], g[1], ln))
            break
    return out


def allowed(shard, key, edited):
    """A difference a refactor may make: fmt-repo's or fmtmut's record of an edited file."""
    if shard == 'fmt-repo' and key.startswith('fmt '):
        return key[4:].split(':', 1)[0] in edited
    if shard == 'frozen-fmtmut':
        return key in edited
    return False


def run_gates(a):
    log = a.log or tempfile.mkdtemp(prefix='kl-refactor-', dir=os.path.expanduser('~/.cache'))
    cmd = [os.path.join(HERE, 'gates.sh'), '--klc', a.klc, '--log', log]
    if a.quick:
        cmd.append('--quick')
    if a.only:
        cmd += ['--only', a.only]
    if a.skip:
        cmd += ['--skip', a.skip]
    say(f'refactor_check: {" ".join(cmd)}')
    subprocess.run(cmd)
    return log


def classify(log_dir, edited):
    """The gates' summary and each stored-answer gate's differences: (ok, report lines)."""
    sp = os.path.join(log_dir, 'summary.txt')
    if not os.path.exists(sp):
        return False, [f'no {sp}: not a gates.sh log directory (or a run from before §87)']
    lines, ok = [], True
    results = {}
    for ln in open(sp, encoding='utf-8'):
        m = re.match(r'^(PASS|FAIL)\s+(\S+)', ln)
        if m:
            results[m.group(2)] = m.group(1)
    if not results:
        return False, [f'{sp}: no gate results']
    for gate, res in results.items():
        if gate not in STORED:
            if res != 'PASS':
                ok = False
                lines.append(f'FAIL  {gate}: a gate other than a stored answer\'s failed')
            else:
                lines.append(f'pass  {gate}')
            continue
        lp = os.path.join(log_dir, gate + '.log')
        recs = records(gate, open(lp, encoding='utf-8', errors='replace').read()) if os.path.exists(lp) else []
        bad = [r for r in recs if not allowed(r[1], r[2], edited)]
        good = [r for r in recs if allowed(r[1], r[2], edited)]
        if res == 'FAIL' and not recs:
            ok = False
            lines.append(f'FAIL  {gate}: failed with no difference to classify (a harness failure or an unstable record: {lp})')
            continue
        if bad:
            ok = False
            lines.append(f'FAIL  {gate}: {len(bad)} records a refactor may not change' + (f' ({len(good)} allowed)' if good else ''))
            for r in bad[:40]:
                lines.append(f'        {r[0]} [{r[1]}] {r[2]}')
            if len(bad) > 40:
                lines.append(f'        ... {len(bad) - 40} more')
        else:
            lines.append(f'pass  {gate}' + (f': {len(good)} allowed differences (fmt records of edited files)' if good else ''))
            for r in good:
                lines.append(f'        allowed: {r[0]} [{r[1]}] {r[2]}')
    return ok, lines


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


def comments_only(a, changed):
    ok, lines = True, []
    tmp = tempfile.mkdtemp(prefix='kl-refactor-tok-')
    try:
        for path, st in sorted(changed.items()):
            if not path.endswith('.kl'):
                lines.append(f'        (not Kl, not checked: {st} {path})')
                continue
            if st != 'M':
                ok = False
                lines.append(f'FAIL  {path}: {"added" if st == "A" else "deleted"} (a comment rewrite adds and deletes no file)')
                continue
            old = os.path.join(tmp, 'base.kl')
            with open(old, 'wb') as f:
                f.write(subprocess.run(['git', '-C', REPO, 'show', f'{a.base}:{path}'], capture_output=True, check=True).stdout)
            t0, t1 = tokens(a.klc, old), tokens(a.klc, os.path.join(REPO, path))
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
    j = json.load(open(out))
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
    a = ap.parse_args()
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
    if not a.no_gates:
        log = a.from_log or run_gates(a)
        g_ok, g = classify(log, set(changed))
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
    say(f'refactor_check: {"PASS" if ok else "FAIL"}')
    return 0 if ok else 1


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (RuntimeError, subprocess.CalledProcessError) as e:
        say(f'refactor_check: {e}')
        sys.exit(2)
