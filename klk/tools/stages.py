#!/usr/bin/env python3
"""The corpus's programs at their targets (`corpus`, `jobs_of`, `guide`, `probe_jobs`), shared by
the tools (lspgold.py, sh6.py, sh6_compl.py), and SH6i's self-check gate (SELF_HOSTING_PLAN §75):

    stages.py selfcheck --klk K [--every N] [--probes N] [--guide DIR] [--jobs N] [FILE...]
        `klc --self-check` (the compiler's debug checks, run by klc-tools beside K: build K with
        bootstrap/build.sh or build-tools.sh) is clean on the corpus (each program at its targets,
        `build --emit-ll -o -`; a `--test` job `test` with a stand-in clang at x86_64-linux), the
        guide's programs with --guide and every Nth of SH5's probes with --probes: no
        `self-check:` line, and the output (status, stdout, stderr) byte-identical to K's without
        the flag. It counts the jobs in which each check met its case (KLK_SELFCHECK_TRACE).
        SELFCHECK_KNOWN: programs known to fail a check (each must still fail so). Exit 1 on a
        failure.
    stages.py fixedpoint-selftest --klk K [--klc K0]
        fixedpoint.sh fails what it must (SH4-2's built review): with K perturbed (wrappers)
        each gate of `--quick --dumps` must fail, a non-empty --out is refused, and the real K
        holds, given or built by K0 (default build/klc).

(The stage harness's other forms, which compared klk with the Rust klc a pass at a time (sweep,
roundtrip, lower, drops, mono, build, test, dumps, fail, chunks, f8r9, ir, ownmut, and SH5's own,
views and verdict, in sh5.py), went with the Rust klc at h2: SELF_HOSTING_PLAN §85. History has them.)
"""
import argparse, collections, concurrent.futures as cf, glob, os, re, resource, subprocess, sys, time

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from klpaths import default_klc, pair_problem  # noqa: E402

TMAP = {'x86': 'x86_64-linux', 'linux': 'klausscpu-linux', 'baremetal': 'klausscpu-none'}
DIRS = ['tests/run', 'tests/hw', 'examples', 'tests/fail', 'tests/debug', 'tests/klctest', 'tests/checked', 'tests/doc', 'tests/doc/sample', 'tests/lsp', 'tests/shim',
        # (SH3's own: what the rest doesn't have, SH3a1's built review.)
        'klk/tools/stage-edge']


def limit():
    # (klk's stack isn't set here: klk runs on a thread with klc's stack,
    # KF9, as it raised its own soft limit to min(hard, 128 MB) before, the
    # SH4 design's S1, so the stages run it on the 8 MB a shell gives,
    # chain16384 and deep16384 included.)
    # (The soft limit only, at most the hard one: under the machine's
    # `ulimit -v 4000000` a hard limit above it can't be set.)
    soft, hard = resource.getrlimit(resource.RLIMIT_AS)
    want = 4 << 30 if hard == resource.RLIM_INFINITY else min(4 << 30, hard)
    resource.setrlimit(resource.RLIMIT_AS, (want, hard))


def corpus(root):
    """(path, [klc options]) for each program and target."""
    out = []
    for d in DIRS:
        p = os.path.join(root, d)
        if not os.path.isdir(p):
            continue
        for e in sorted(os.listdir(p)):
            q = os.path.join(p, e)
            if os.path.isdir(q):
                if os.path.exists(os.path.join(q, 'main.kl')):
                    out += jobs_of(os.path.join(q, 'main.kl'), d)
            elif e.endswith('.kl'):
                out += jobs_of(q, d)
    for e in sorted(os.listdir(os.path.join(root, 'lib'))):
        if e.endswith('.kl'):
            out.append((os.path.join(root, 'lib', e), ['--test', '--target', 'x86_64-linux']))
    out.append((os.path.join(root, 'klk/main.kl'), ['--target', 'x86_64-linux']))
    out.append((os.path.join(root, 'klk/main.kl'), ['--target', 'klausscpu-linux']))
    return out


def jobs_of(p, d):
    txt = open(p, errors='replace').read()
    m = re.search(r'^// targets:(.*)$', txt, re.M)
    tg = m.group(1).split() if m else ['x86', 'linux', 'baremetal']
    fl = []
    for mm in re.finditer(r'^// flags:(.*)$', txt, re.M):
        fl += mm.group(1).split()
    keep = []
    it = iter(fl)
    for f in it:
        if f in ('--mmio',):
            keep += [f, next(it, '')]
        elif f == '--lib':
            keep.append(f)
    if '// c-main:' in txt:
        keep.append('--lib')
    if d == 'tests/klctest':
        keep.append('--test')
    if d == 'tests/fail':
        tg = ['x86']
    # (A `// flags: --target T` line: that target alone, as cmp.py builds it.)
    if '--target' in fl:
        k = fl.index('--target')
        return [(p, ['--target', fl[k + 1]] + keep)] if k + 1 < len(fl) else []
    return [(p, ['--target', TMAP[t]] + keep) for t in tg if t in TMAP]


def guide(root, out):
    """The guide's ```kl blocks with a `fn main` (or marked `fail`) as
    programs in `out` (cmp.py's extract.py), with their flags and
    targets."""
    os.makedirs(out, exist_ok=True)
    for md in sorted(glob.glob(os.path.join(root, 'docs/guide/*.md'))):
        lines = open(md).read().split('\n')
        name = os.path.basename(md)[:-3]
        i = 0
        while i < len(lines):
            if lines[i].startswith('```kl'):
                info = lines[i][5:].strip()
                start = j = i + 1
                while j < len(lines) and lines[j] != '```':
                    j += 1
                body = '\n'.join(lines[start:j]) + '\n'
                if 'fn main' in body or 'fail' in info:
                    fl = re.search(r'flags="([^"]*)"', info)
                    hdr = f'// flags: {fl.group(1)}\n' if fl else ''
                    tg = re.search(r'targets=(\S+)', info)
                    if tg:
                        hdr += f'// targets: {tg.group(1).replace(",", " ")}\n'
                    open(os.path.join(out, f'{name}_{start}.kl'), 'w').write(hdr + body)
                i = j
            i += 1
    return [q for e in sorted(os.listdir(out)) for q in jobs_of(os.path.join(out, e), 'guide')]


# SH5's probe corpus (outside the repository: ~/.cache/kl-sh5-corpus, checked or unpacked from
# tests/frozen/sh5-corpus.tar.xz by frozen.py --ensure-corpus): the probes in
# klk/tools/sh5-corpus.lst's order, as (KEY, path, options).
PROBE_CORPUS = os.path.join(os.path.expanduser('~'), '.cache/kl-sh5-corpus')
PROBE_DIGESTS = os.path.join(REPO, 'klk/tools/sh5-corpus.lst')


def probe_jobs(n_every=1):
    out = []
    ds = [ln.strip() for ln in open(PROBE_DIGESTS) if ln.strip() and not ln.startswith('#')]
    names = {}
    for ln in open(os.path.join(PROBE_CORPUS, 'probes.lst')):
        d, rel = ln.split(' ', 1)
        names[d] = os.path.basename(rel.strip())
    for i, d in enumerate(ds):
        if i % n_every:
            continue
        p = os.path.join(PROBE_CORPUS, 'probes', d, names[d])
        out.append(('p-' + d, p, ['--target', 'x86_64-linux']))
    return out


# Programs on which a self-check is known to fail, by path, each with the message it gives (the
# Rust klc's debug build failed alike on those it had: SELF_HOSTING_PLAN §75.5). A known program
# must still fail with the message given (else it is reported, so that a fixed one leaves the
# list). Empty.
SELFCHECK_KNOWN = {}

# The traced checks (selfcheck.kl's `ran` names): the gate lists each with its count, 0 included.
SELFCHECK_TRACED = ['assert_recorded', 'assert_own_recorded.formed', 'assert_own_recorded.calls', 'elision_agrees',
                    'assert_routed', 'lower.unit', 'mono.shapes', 'mono.recheck', 'recheck_drops', 'holder_coverage',
                    'event_order', 'check_families', 'f2_step3', 'ld155']

def selfcheck(a):
    """SH6i: `klk --self-check` against `klk` on each job (see the usage)."""
    tools = os.path.join(os.path.dirname(a.klk), 'klc-tools')
    if not os.access(tools, os.X_OK):
        sys.exit(f'stages.py selfcheck: no klc-tools beside {a.klk} (klk/tools/build-tools.sh --out DIR)')
    why = pair_problem(a.klk)  # (the P4 review's MINOR 1, SELF_HOSTING_PLAN §101)
    if why:
        print(f'stages.py selfcheck: {why}', file=sys.stderr)
        sys.exit(2)
    jobs = [j for f in a.files for j in jobs_of(os.path.abspath(f), os.path.relpath(os.path.dirname(os.path.abspath(f)), REPO))] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    jobs = jobs[::a.every]
    if a.probes and not a.files:
        jobs += [(pp, po) for _, pp, po in probe_jobs(a.probes)]
    tmp = os.path.join(os.environ.get('TMPDIR', '/tmp'), f'stages-selfcheck-{os.getpid()}')
    os.makedirs(tmp, exist_ok=True)
    catcher = os.path.join(tmp, 'no-clang.sh')
    with open(catcher, 'w') as c:
        c.write('#!/bin/sh\nexit 1\n')
    os.chmod(catcher, 0o755)
    lib = os.path.join(REPO, 'lib')
    env = dict(os.environ, KLC_CLANG=catcher, KLK_LIB=lib, KLK_SELFCHECK_TRACE='1')
    ran = collections.Counter()

    def run(cmd, cwd):
        try:
            r = subprocess.run(cmd, cwd=cwd, capture_output=True, timeout=900, preexec_fn=limit, env=env)
            return r.returncode, r.stdout, r.stderr
        except subprocess.TimeoutExpired:
            return 'timeout', b'', b''

    def one(k):
        p, o = jobs[k]
        cwd, base = os.path.dirname(p), os.path.basename(p)
        if '--test' in o:
            if '--target' in o and o[o.index('--target') + 1] != 'x86_64-linux':
                return k, 'skipped', None
            args = ['test', '--pinned', '--libdir', lib] + [x for x in o if x != '--test'] + [base]
        else:
            args = ['build', '--pinned', '--libdir', lib, '--emit-ll', '-o', '-'] + o + [base]
        plain = run([a.klk] + args, cwd)
        sc = run([a.klk, '--self-check'] + args, cwd)
        # (KLK_SELFCHECK_TRACE: each check that met its case says so once, `self-check ran NAME`.)
        said = re.findall(rb'^self-check ran (\S+)\n', sc[2], re.M)
        sc = (sc[0], sc[1], re.sub(rb'^self-check ran \S+\n', b'', sc[2], flags=re.M))
        ran.update(x.decode() for x in said)
        known = SELFCHECK_KNOWN.get(os.path.relpath(p, REPO))
        if known:
            if known[0].encode() in sc[2]:
                return k, 'known', None
            return k, 'known but not failing', [known[0], sc[2][-300:].decode(errors='replace')]
        if b'self-check:' in sc[2]:
            return k, 'self-check failed', [ln for ln in sc[2].decode(errors='replace').split('\n') if 'self-check:' in ln][:3]
        if sc[0] == 'timeout' or plain[0] == 'timeout':
            return k, 'timeout', None
        if sc != plain:
            return k, 'differ', [f'status {plain[0]} / {sc[0]}, stdout {len(plain[1])} / {len(sc[1])} bytes', sc[2][-300:].decode(errors='replace')]
        return k, 'clean', None

    t0 = time.time()
    counts = collections.Counter()
    bad = []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for k, what, why in ex.map(one, range(len(jobs))):
            counts[what] += 1
            if what not in ('clean', 'skipped', 'known'):
                bad.append((jobs[k], what, why))
    for (p, o), what, why in sorted(bad, key=lambda x: x[0][0]):
        print(f'{what.upper()}: {os.path.relpath(p, REPO)} {" ".join(o)}: {why}')
    print('selfcheck: the checks that met their case (jobs): ' + ', '.join(f'{w} {ran.get(w, 0)}' for w in sorted(set(SELFCHECK_TRACED) | set(ran))))
    print(f'selfcheck: {len(jobs)} jobs, ' + ', '.join(f'{n} {w}' for w, n in sorted(counts.items())) + f' ({time.time() - t0:.0f} s)')
    return 1 if bad else 0


def fixedpoint_selftest(a):
    """fixedpoint.sh fails what it must (SH4-2's built review, MINOR 1 and
    NIT 2): with klk perturbed (wrappers around KLK) each gate of `--quick
    --dumps` must fail: one extra IR line (comparison 1), one changed
    `marks` line at the dumps (not held out), and a klk that exits 3 at
    `--dump-at` (a failing stage); a non-empty `--out` is refused (exit
    2); and the real klk holds, given or built by klc (stage 1), leaving its
    `--out` empty."""
    import shutil, tempfile
    fp = os.path.join(REPO, 'klk/tools/fixedpoint.sh')
    d = tempfile.mkdtemp(prefix='fixedpoint-selftest-', dir=os.path.expanduser('~/.cache'))
    try:
        head = '#!/bin/bash\n'
        fakes = {
            'irklk': head + 'out=; prev=; emit=0\nfor a in "$@"; do [ "$prev" = -o ] && out=$a; [ "$a" = --emit-ll ] && emit=1; prev=$a; done\n'
                     f'{a.klk} "$@"; rc=$?\n[ $emit = 1 ] && [ -n "$out" ] && [ "$out" != - ] && echo "; extra" >> "$out"\nexit $rc\n',
            'marksklk': head + 'out=; prev=; dump=0\nfor a in "$@"; do [ "$prev" = -o ] && out=$a; [ "$a" = --dump-at ] && dump=1; prev=$a; done\n'
                        f'{a.klk} "$@"; rc=$?\n[ $dump = 1 ] && [ -n "$out" ] && [ "$out" != - ] && sed -i "0,/^marks /s/^marks /marks  /" "$out"\nexit $rc\n',
            'badklk': head + 'for a in "$@"; do [ "$a" = --dump-at ] && { echo "error: internal error in klc: bridge fake (please report this)" >&2; exit 70; }; done\n'
                      f'exec {a.klk} "$@"\n',
        }
        for n, t in fakes.items():
            open(os.path.join(d, n), 'w').write(t)
            os.chmod(os.path.join(d, n), 0o755)
        full = os.path.join(d, 'full')
        os.makedirs(full)
        open(os.path.join(full, 'old'), 'w').write('x')
        cases = [
            ('the real klk holds', a.klk, ['--quick', '--dumps'], 0, ['fixedpoint: holds', "library: klc's is the tree's", 's2-x86_64-linux.ll: identical',
                                                                       's2-klausscpu-linux.ll: identical', "dump B (held out: klc's tail): identical"]),
            ('an extra IR line fails comparison 1', os.path.join(d, 'irklk'), ['--quick'], 1, ['fixedpoint: FAILS', 's2-x86_64-linux.ll: DIFFER', 's2-klausscpu-linux.ll: DIFFER']),
            ('a changed marks line fails the dumps', os.path.join(d, 'marksklk'), ['--quick', '--dumps'], 1,
             ['fixedpoint: FAILS', 's2-x86_64-linux.ll: identical', "dump B (held out: klc's tail): DIFFER"]),
            ('a klk failing at --dump-at fails', os.path.join(d, 'badklk'), ['--quick', '--dumps'], 1, ['fixedpoint: FAILS', 'dump-klk-B', 'exit 70']),
            ('a non-empty --out is refused', a.klk, ['--quick'], 2, ['isn\'t empty']),
            # (Stage 1 built here, klc's klk1: the path every gate without
            # --klk takes.)
            ('klc\'s klk1 holds', None, ['--quick'], 0, ['fixedpoint: holds', "library: klc's is the tree's", 'stage 1: klk1 (klc\'s)']),
        ]

        def one(k):
            name, klk, args, want, lines = cases[k]
            out = full if k == 4 else os.path.join(d, f'out{k}')
            r = subprocess.run(['bash', fp, '--klc', a.klc] + (['--klk', klk] if klk else []) + ['--out', out] + args, capture_output=True, timeout=3600)
            txt = r.stdout.decode(errors='replace') + r.stderr.decode(errors='replace')
            ok = r.returncode == want and all(l in txt for l in lines)
            if want == 0 and os.listdir(out):
                ok = False
                txt += f'\n(--out not emptied: {sorted(os.listdir(out))[:5]})'
            return name, ok, r.returncode, txt

        bad = 0
        with cf.ThreadPoolExecutor(len(cases)) as ex:
            for name, ok, rc, txt in ex.map(one, range(len(cases))):
                print(f'fixedpoint self-test: {name}: {"yes" if ok else "NO"} (exit {rc})')
                if not ok:
                    bad += 1
                    print('\n'.join('    ' + l for l in txt.splitlines()[-25:]))
        print(f'fixedpoint self-test: {len(cases)} cases, {bad} wrong')
        return 1 if bad else 0
    finally:
        shutil.rmtree(d)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest='cmd', required=True)
    s = sub.add_parser('selfcheck', help="SH6i: `klc --self-check` clean and output-identical on the corpus")
    s.add_argument('--klk', required=True, help='the klc judged (klc-tools beside it)')
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--probes', type=int, default=0, metavar='N', help="also every Nth of SH5's probe corpus")
    s.add_argument('--guide', metavar='DIR', help="also the guide's programs, extracted into DIR")
    s.add_argument('--jobs', type=int, default=12)
    s.add_argument('files', nargs='*')
    s = sub.add_parser('fixedpoint-selftest', help='fixedpoint.sh fails what it must (perturbed klks)')
    s.add_argument('--klc', default=default_klc(), help='the klc that builds stage 1 (default build/klc)')
    s.add_argument('--klk', required=True, help='a klk built from this tree (the real one), e.g. build/klc')
    a = ap.parse_args()
    a.klk = os.path.abspath(a.klk)
    if a.cmd == 'fixedpoint-selftest':
        a.klc = os.path.abspath(a.klc)
        sys.exit(fixedpoint_selftest(a))
    sys.exit(selfcheck(a))


if __name__ == '__main__':
    main()
