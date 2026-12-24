#!/usr/bin/env python3
"""The flag day's conversion (PF3, SELF_HOSTING_PLAN §161): `pub` on each struct field that another
module names, found by the compiler. Goes with PF3 (its last commit removes this directory).

  klk/tools/pf3/convert.py [--klc K] [--only klk|programs] [--dry] [--jobs N]
  klk/tools/pf3/convert.py --guide [--klc K]     what the guide's programs still need (by hand)
  klk/tools/pf3/convert.py --env                 the tests' `// klc-env: KLC_PRIVATE_FIELDS=1` lines
                                                 made `//` (no position moves), in the session
                                                 logs' texts too

K (default build/klc) checks each program with private fields on (KLC_PRIVATE_FIELDS=1, which a klc
that has them on anyway ignores). Each "the field `f` of `m.S` is private" has a note at f's
declaration, and that is where `pub ` goes; a refused literal names its fields only, which are looked
up in m's file and its parts. Again, until a round adds nothing: an error hides later ones. Run it
again on a converted tree and it adds nothing, so it can follow a merge.

klk: main.kl and tools.kl. Programs: each .kl file of PROGRAMS, at three targets, but the tests of
private fields themselves (SKIP, WANTED: what they refuse is what they test). A program that is refused
for its library's private fields can't be helped here: listed, for the patch beside this.
Exit status: 0; 3 if all that is left are library fields that programs name (listed); 1 for anything
else, a field with no declaration found or a crash.
"""
import argparse
import concurrent.futures as cf
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
from klpaths import REPO  # noqa: E402
from unusedpub import STRUCT, body_end, strip  # noqa: E402

TARGETS = ('x86_64-linux', 'klausscpu-linux', 'klausscpu-none')
PROGRAMS = ('tests', 'examples', 'klk/tools/compl-progs', 'klk/tools/stage-edge', 'klk/tools/fail-probes')
# Not programs, or frozen; and the tests whose errors are the private fields'.
SKIP = re.compile(r'^tests/(expect|frozen|fmtmut|mdmut|genboard|guide|target|fmt)/|'
                  r'^tests/(run|fail|lsp|doc|debug|lint)/(private|folders_pubfields|folders_fields)[^/]*/')
# A program that wants these errors, or fields open.
WANTED = re.compile(r"^// error: .*(the field `.*is private to module|can't be built here)|^// klc-env: KLC_OPEN_FIELDS=1", re.M)
FIELD = re.compile(r'error: the field `(\w+)` of `([\w.]+)\.(\w+)` is private to module')
NOTE = re.compile(r'^(.+?):(\d+):(\d+): note: `(\w+)` is declared here, without `pub`$')
LITERAL = re.compile(r"error: `([\w.]+)\.(\w+)` can't be built here: its fields? (.*?) (?:is|are) private")
PART = re.compile(r'^\s*part of ([\w]+);', re.M)


def check(klc, root, target):
    """What `klc check` refuses for privacy: the declarations' places, and the fields named only."""
    env = dict(os.environ, KLC_PRIVATE_FIELDS='1')
    env.pop('KLC_OPEN_FIELDS', None)
    r = subprocess.run([klc, 'check', '--target', target, root], cwd=REPO, env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=600)
    places, named, lib = set(), set(), set()
    field = None
    for ln in r.stderr.decode('utf-8', 'replace').split('\n'):
        if m := FIELD.search(ln):
            field = m.groups()
        elif (m := NOTE.match(ln)) and field:
            p = os.path.normpath(m[1])
            if os.path.isfile(os.path.join(REPO, p)) and not p.startswith('lib/'):
                places.add((p, int(m[2]), int(m[3]), m[4]))
            else:
                lib.add('.'.join((field[1], field[2], field[0])))
            field = None
        elif m := LITERAL.search(ln):
            for f in re.findall(r'`(\w+)`', m[3]):
                named.add((m[1], m[2], f))
    return places, named, lib


def files_of(root, module):
    """The files of a program's module: `geo.shapes`, `super.util` from the root's folder."""
    parts = module.split('.')
    d = os.path.dirname(root)
    while parts and parts[0] == 'super' and len(parts) > 1:
        d, parts = os.path.dirname(d), parts[1:]
    d = os.path.join(d, *parts[:-1])
    first = os.path.join(d, parts[-1] + '.kl')
    if not os.path.isfile(os.path.join(REPO, first)):
        return []
    out = [first]
    for f in sorted(os.listdir(os.path.join(REPO, d))):
        if f.endswith('.kl'):
            m = PART.search(open(os.path.join(REPO, d, f), encoding='utf-8', errors='replace').read())
            if m and m[1] == parts[-1]:
                out.append(os.path.join(d, f))
    return out


def place_of(root, module, struct, field):
    """Where the program's `module.struct` declares `field`, or None (the library's)."""
    for p in files_of(root, module):
        t = strip(open(os.path.join(REPO, p), encoding='utf-8').read())
        for m in STRUCT.finditer(t):
            if m[1] != struct:
                continue
            f = re.compile(r'(?<=[\s{,])(pub\s+)?(' + re.escape(field) + r')\s*:').search(t, m.end() - 1, body_end(t, m.end() - 1))
            if f:
                line = t.count('\n', 0, f.start(2)) + 1
                return p, line, f.start(2) - (t.rfind('\n', 0, f.start(2)) + 1) + 1, field
    return None


def add(places, dry):
    """`pub ` at each place that has none; how many."""
    n = 0
    by = {}
    for p, line, col, f in places:
        by.setdefault(p, set()).add((line, col, f))
    for p, at in sorted(by.items()):
        full = os.path.join(REPO, p)
        lines = open(full, encoding='utf-8', newline='').read().split('\n')
        for line, col, f in sorted(at, reverse=True):
            # (The column counts bytes.)
            b = lines[line - 1].encode()
            if not re.match(re.escape(f).encode() + rb'\s*:', b[col - 1:]):
                sys.exit(f'{p}:{line}:{col}: no field `{f}` there: {b.decode()!r}')
            if b[:col - 1].endswith(b'pub '):
                continue
            lines[line - 1] = (b[:col - 1] + b'pub ' + b[col - 1:]).decode()
            n += 1
        if not dry:
            open(full, 'w', encoding='utf-8', newline='').write('\n'.join(lines))
    return n


def programs():
    out = []
    for top in PROGRAMS:
        for d, ds, fs in os.walk(os.path.join(REPO, top)):
            ds.sort()
            for f in sorted(fs):
                p = os.path.relpath(os.path.join(d, f), REPO)
                if f.endswith('.kl') and not SKIP.search(p) and not WANTED.search(open(os.path.join(d, f), encoding='utf-8', errors='replace').read()):
                    out.append(p)
    return out


def rounds(klc, jobs, a, label):
    """Checks JOBS (root, target) and adds until nothing is added; the library's fields named."""
    left, total, files = jobs, 0, set()
    for r in range(1, 20):
        places, lib, again, lost = set(), {}, set(), set()
        with cf.ThreadPoolExecutor(a.jobs) as ex:
            for (root, t), (pl, named, l) in zip(left, ex.map(lambda j: check(klc, *j), left)):
                for module, struct, f in named:
                    at = place_of(root, module, struct, f)
                    if at:
                        pl.add(at)
                    elif os.path.isfile(os.path.join(REPO, 'lib', module + '.kl')):
                        l.add(f'{module}.{struct}.{f}')
                    else:
                        lost.add((root, f'{module}.{struct}.{f}'))
                if pl:
                    again.add((root, t))
                places |= pl
                for x in l:
                    lib.setdefault(x, set()).add(root)
        n = add(places, a.dry)
        total += n
        files |= {p for p, *_ in places}
        print(f'{label}: round {r}: {len(left)} checks, {n} fields', flush=True)
        for root, x in sorted(lost):
            print(f'  {root}: `{x}`: no declaration found')
        ALL_LIB.update({k: ALL_LIB.get(k, set()) | v for k, v in lib.items()})
        if not n or a.dry:
            break
        left = sorted(again)
    print(f'{label}: {total} fields in {len(files)} files')
    return len(lost)


ALL_LIB = {}
ENV_LINE = '// klc-env: KLC_PRIVATE_FIELDS=1'


def blank_env():
    import sh6
    n = 0
    for d, _, fs in os.walk(os.path.join(REPO, 'tests')):
        for f in fs:
            p = os.path.join(d, f)
            if not f.endswith(('.kl', '.log')) or '/target/' in p:
                continue
            b = open(p, 'rb').read()
            if ENV_LINE.encode() not in b:
                continue
            if f.endswith('.kl'):
                new = b.replace(ENV_LINE.encode(), b'//')
            else:
                new = sh6.log_bytes([(t, x.replace(ENV_LINE.encode(), b'//')) if x is not None else (t,) for t, x in sh6.read_log(b)])
            open(p, 'wb').write(new)
            n += 1
            print('  ' + os.path.relpath(p, REPO))
    print(f'env: {n} files')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--klc', default=os.path.join(REPO, 'build/klc'))
    ap.add_argument('--only', choices=('klk', 'programs'))
    ap.add_argument('--guide', action='store_true')
    ap.add_argument('--env', action='store_true')
    ap.add_argument('--dry', action='store_true')
    ap.add_argument('--jobs', type=int, default=8)
    a = ap.parse_args()
    if a.env:
        blank_env()
        return 0
    klc = os.path.abspath(a.klc)
    if a.guide:
        import tempfile
        import expect
        bad = 0
        with tempfile.TemporaryDirectory() as d:
            for p in expect.guide_extract(os.path.join(d, 'guide')):
                if WANTED.search(open(p, encoding='utf-8').read()):
                    continue
                pl, named, lib = check(klc, p, 'x86_64-linux')
                need = sorted({f for *_, f in pl} | {f'{s}.{f}' for _, s, f in named} | lib)
                if need or lib:
                    bad += 1
                    print(os.path.relpath(p, d), *need)
        return 1 if bad else 0
    lost = 0
    if a.only != 'programs':
        lost += rounds(klc, [('klk/main.kl', t) for t in TARGETS[:2]] + [('klk/tools.kl', TARGETS[0])], argparse.Namespace(**{**vars(a), 'jobs': 3}), 'klk')
    if a.only != 'klk':
        lost += rounds(klc, [(p, t) for p in programs() for t in TARGETS], a, 'programs')
    for x, who in sorted(ALL_LIB.items()):
        print(f'library: {x}: {" ".join(sorted(who)[:6])}{" ..." if len(who) > 6 else ""}')
    return 1 if lost else 3 if ALL_LIB else 0


if __name__ == '__main__':
    sys.exit(main())
