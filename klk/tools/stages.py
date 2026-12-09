#!/usr/bin/env python3
"""The stage harness of SH3 (SELF_HOSTING_PLAN.md, SH3's design §3 and its
Revision 1): klc's raw dumps (`klc dump-hir --raw --at B|C|D`, SH3a0) and the
LLVM IR comparison that judges klk's mono, drop half and lowering.

    stages.py sweep [--klc K] [--every N] [--twice] [--out DIR] [--guide DIR] [FILE...]
        Run the raw dump at B, C and D on the corpus (cmp.py's programs, each
        target its `// targets:` line names; tests/klctest and lib/*.kl with
        --test; klk/main.kl), or on FILEs: every run must exit 0 (the hook
        reached) or 1 (not reached), with nothing on stderr; --guide DIR adds
        the guide's programs (extracted into DIR, as cmp.py's extract.py); a
        `// flags: --target T` line gives the target; with --twice
        each is run again and must print the same bytes (HashMap order,
        run-twice determinism). --out keeps the dumps. The oracles are the
        release klc's (a debug klc fills debug-only records:
        `admitted.exempt`).
    stages.py roundtrip [--klc K] [--klk K] [--every N] [--seeds S,S] [--keep DIR] [--guide DIR] [FILE...]
        SH3a1's exit: each raw dump at B, C and D (as `sweep` makes them,
        hook reached or not) read by klk and printed back
        (`klk dump-hir --raw --from-dump X`) must be byte-equal to X, and so
        must the same with `--scramble S` for each seed (default 1,2: the
        arenas and interners in a seeded order, R4). klk reads the source
        files (`Program.texts`) from the program's directory, where klc
        dumped, and lib/, checked by their digests. --keep DIR keeps the
        dumps that differ, with klk's output beside them.
    stages.py lowershare [--klc K] [--every N] [FILE...]
        SH3d1's pending share, expected from klc's D dumps (Revision 1,
        R7): each reached function with a body, tagged by the features of
        a later step it has (`fn_tags`): SH4b's (dyn, a register, an
        atomic, wait, critical, an intrinsic call, a handler) and d2's (a
        print of anything but integers, bool and str; a call of a C
        function). Prints the shares: functions d1 must lower, and those it
        may leave pending, by tag.
    stages.py lower --klk K [--klc K] [--every N] [--seeds S,S] [--keep DIR] [--guide DIR] [FILE...]
        SH3d's oracle: for each program and target whose hook D is reached,
        `klk stage lower --from-dump D` against `klc build --emit-ll`, by
        R3's rules (`ir`): klk's type definitions each equal klc's, its
        globals, functions, declarations and attribute groups
        sub-multisets of klc's. klk names each function it leaves out
        (`pending F<id> REASON` on stderr); a REASON must be one of the
        function's tags in klc's D dump (`fn_tags`), else the program
        fails. With nothing pending, every function of klc's but the
        helpers (`@kl.what.N`, d2's) must be in klk's IR. Unscrambled and
        with each seed (default 1,2), the IR must be the same. A test
        program's (`--test`) IR is klc's `klc test` caught by a stand-in
        clang (KLC_CLANG), on x86_64-linux; elsewhere, or without a
        `test fn`, klk's IR is only run and checked across the seeds.
        Counts: functions equal, pending (by reason) and differing.
    stages.py f8r9 [--klc K] FILE...
        At hook B: the functions that are F8 (`f8_fn`) and those with R9
        parameters (the builder's `inputs` lines), per file and in all
        (Revision 1 check, MINOR R1-c).
    stages.py ir A.ll B.ll [--identity]
        Compare klc's IR (A) with klk's (B) by R3's rules: within a body
        `@.str.N`, `@.strv.N` and `@.loc.N` resolve to their initializers,
        and the other numbered names `@kl.WHAT.N` are masked to `@kl.WHAT.#`
        (not `@kl.sink.N`, stdout against stderr: the check's NIT a); then
        B's type definitions must each equal A's of that name, and B's
        globals, functions (helpers included) and declarations must be
        sub-multisets of A's; the header (`target triple`, `target
        datalayout`, `source_filename`) must be equal and B's attribute
        groups a sub-multiset of A's (comments and metadata aren't compared:
        `-g` is SH3f's). (A helper klc registers while it makes another
        helper's body is numbered where d1, which makes no bodies, can't
        number it: the mask makes that harmless, the check's NIT b.)
        A blind spot inherent to R3's mask: a body calling another helper of
        the same kind (`@kl.drop.1` for `@kl.drop.2`) passes; d2's byte
        identity catches it, so d1's exit, which uses this mode, doesn't.
        --identity: byte identity (what holds where nothing is pending).
"""
import argparse, collections, concurrent.futures as cf, glob, os, re, resource, subprocess, sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TMAP = {'x86': 'x86_64-linux', 'linux': 'klausscpu-linux', 'baremetal': 'klausscpu-none'}
DIRS = ['tests/run', 'tests/hw', 'examples', 'tests/fail', 'tests/debug', 'tests/klctest', 'tests/checked', 'tests/doc', 'tests/doc/sample', 'tests/lsp', 'tests/shim',
        # (SH3's own: what the rest doesn't have, SH3a1's built review.)
        'klk/tools/stage-edge']


def limit():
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


def dump(klc, path, opts, at):
    r = subprocess.run([klc, 'dump-hir', '--raw', '--at', at] + opts + [os.path.basename(path)], cwd=os.path.dirname(path), capture_output=True, timeout=300, preexec_fn=limit)
    return r.returncode, r.stdout, r.stderr


def sweep(a):
    jobs = [(os.path.abspath(f), ['--target', 'x86_64-linux']) for f in a.files] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    jobs = jobs[::a.every]
    work = [(p, o, at) for p, o in jobs for at in 'BCD']

    def one(j):
        p, o, at = j
        r = dump(a.klc, p, o, at)
        r2 = dump(a.klc, p, o, at) if a.twice else None
        if a.out and r[0] == 0:
            name = os.path.relpath(p, REPO).replace('/', '_') + '_' + '_'.join(x.replace('-', '') for x in o) + '.' + at
            open(os.path.join(a.out, name), 'wb').write(r[1])
        return j, r, r2

    bad, reached, varies, size = [], collections.Counter(), [], 0
    active = f8 = r9 = 0
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for (p, o, at), r, r2 in ex.map(one, work):
            rc, out, err = r
            if rc not in (0, 1) or err:
                bad.append((p, o, at, rc, err[:300]))
            if rc == 0:
                reached[at] += 1
                size += len(out)
            if r2 is not None and r2[:2] != r[:2]:
                varies.append((p, o, at))
            if at == 'B' and rc == 0:
                for l in out.decode(errors='replace').split('\n'):
                    if l.startswith('inputs '):
                        active += ' active true ' in l
                        f8 += l.endswith(' f8_fn true')
                        r9 += ' r9 [] ' not in l
    print(f'{len(jobs)} programs x targets, {len(work)} dumps; reached B {reached["B"]} C {reached["C"]} D {reached["D"]}; {size >> 20} MB')
    print(f'builder inputs at B: {active} active, {f8} f8_fn, {r9} with R9 parameters (function builds summed over programs)')
    print(f'bad exits or stderr: {len(bad)}')
    for b in bad[:40]:
        print('  ', *b)
    if a.twice:
        print(f'differ between runs: {len(varies)}')
        for v in varies[:40]:
            print('  ', *v)
    return 1 if bad or varies else 0


def roundtrip(a):
    jobs = [(os.path.abspath(f), ['--target', 'x86_64-linux']) for f in a.files] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    jobs = jobs[::a.every]
    work = [(p, o, at) for p, o in jobs for at in 'BCD']
    seeds = [None] + [int(x) for x in a.seeds.split(',') if x]
    tmp = a.keep or os.path.join(os.environ.get('TMPDIR', '/tmp'), f'stages-rt-{os.getpid()}')
    os.makedirs(tmp, exist_ok=True)

    def one(k):
        p, o, at = work[k]
        rc, out, err = dump(a.klc, p, o, at)
        if rc not in (0, 1) or err:
            return k, 'klc', rc, err[:200], b''
        f = os.path.join(tmp, f'{k}.{at}')
        open(f, 'wb').write(out)
        for s in seeds:
            cmd = [a.klk, 'dump-hir', '--raw', '--from-dump', f, '--src-dir', os.path.dirname(p), '--libdir', os.path.join(REPO, 'lib')] + ([] if s is None else ['--scramble', str(s)])
            try:
                r = subprocess.run(cmd, capture_output=True, timeout=300, preexec_fn=limit)
            except subprocess.TimeoutExpired:
                return k, 'timeout', s, b'', b''
            if r.returncode != 0 or r.stdout != out:
                if a.keep:
                    open(f + '.klk', 'wb').write(r.stdout + r.stderr)
                else:
                    os.unlink(f)
                return k, 'differs', s, r.stderr[:300], first_diff(out, r.stdout)
        os.unlink(f)
        return k, 'ok', rc, b'', b''

    tally, bad, size = collections.Counter(), [], 0
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for k, what, x, err, diff in ex.map(one, range(len(work))):
            tally[what] += 1
            if what == 'ok':
                tally['reached' if x == 0 else 'not reached'] += 1
            else:
                bad.append((work[k], what, x, err, diff))
    if not a.keep:
        try:
            os.rmdir(tmp)
        except OSError:
            pass
    print(f'{len(jobs)} programs x targets, {len(work)} dumps, seeds {seeds}: equal {tally["ok"]} '
          f'(hook reached {tally["reached"]}, not {tally["not reached"]}); differ {tally["differs"]}, '
          f'klc failed {tally["klc"]}, klk timed out {tally["timeout"]}')
    for (p, o, at), what, x, err, diff in bad[:40]:
        print('  ', os.path.relpath(p, REPO), ' '.join(o), at, what, x, err.decode(errors='replace').strip(), diff)
    return 1 if bad else 0


def first_diff(a, b):
    """The first line where `b` differs from `a`, both shortened."""
    la, lb = a.split(b'\n'), b.split(b'\n')
    for i in range(max(len(la), len(lb))):
        x = la[i] if i < len(la) else b'<none>'
        y = lb[i] if i < len(lb) else b'<none>'
        if x != y:
            j = next((k for k in range(min(len(x), len(y))) if x[k] != y[k]), min(len(x), len(y)))
            return f'line {i + 1} col {j + 1}: {x[max(0, j - 40):j + 60]!r} / {y[max(0, j - 40):j + 60]!r}'
    return ''


FN_LINE = re.compile(r'^fn (\d+) "((?:[^"\\]|\\.)*)" .* abi (\w+)')
SH4B_KINDS = {'DynCall': 'dyn', 'Unsize': 'dyn', 'RegRead': 'reg', 'RegWrite': 'reg', 'RegCompound': 'reg',
              'RegWait': 'wait', 'WaitShared': 'wait', 'WaitPoll': 'wait', 'Atomic': 'atomic',
              'IrqDisable': 'critical', 'IrqRestore': 'critical'}
SCALAR = re.compile(r'^(i8|i16|i32|i64|u8|u16|u32|u64|isize|usize|bool|str)$')


def nodes(text):
    """The expression nodes of a dump's text: (kind, type text, position of
    the node's `(`), with each node's end; strings and the type texts
    skipped."""
    out, stack, i, n = [], [], 0, len(text)
    while i < n:
        ch = text[i]
        if ch == '"':
            i += 1
            while i < n and text[i] != '"':
                i += 2 if text[i] == '\\' else 1
            i += 1
            continue
        if ch == '(':
            m = re.match(r'\(([A-Z][A-Za-z]*) :', text[i:i + 40])
            if m:
                j = text.find(' @', i + m.end())
                node = [m.group(1), text[i + m.end():j], i, None, []]
                if stack:
                    stack[-1][4].append(node)
                out.append(node)
                stack.append(node)
                i = j
                continue
            stack.append(None)
        elif ch == ')':
            if stack:
                x = stack.pop()
                if x is not None:
                    x[3] = i
        i += 1
    return out


def fn_tags(dump):
    """For each reached function with a body in a D dump: the set of the
    later steps' features it has (empty: SH3d1 must lower it)."""
    lines = dump.split('\n')
    abi, blocks, cur, reached, handlers = {}, {}, None, set(), set()
    for ln in lines:
        m = FN_LINE.match(ln)
        if m:
            cur = int(m.group(1))
            abi[cur] = m.group(3)
            blocks[cur] = [ln]
            continue
        if ln.startswith('  ') and cur is not None:
            blocks[cur].append(ln)
            continue
        cur = None
        if ln.startswith('reached '):
            reached = set(int(x) for x in re.findall(r'\d+', ln.split('[', 1)[1]))
        elif ln.startswith('handler '):
            handlers.add(int(re.search(r' func F(\d+)', ln).group(1)))
    out = {}
    for f in sorted(reached):
        if abi.get(f) != 'Kl' and not (abi.get(f) or '').startswith('Export'):
            continue
        text = '\n'.join(blocks[f])
        tags = set()
        if f in handlers:
            tags.add('sh4b-handler')
        if re.search(r'\bdyn R\d', text):
            tags.add('sh4b-dyn')
        for k, ty, at, end, kids in nodes(text):
            if k in SH4B_KINDS:
                tags.add('sh4b-' + SH4B_KINDS[k])
            elif k in ('Call', 'FuncRef'):
                m = re.match(r'\((?:Call|FuncRef) :.*? @\d+-\d+ F(\d+)', text[at:at + 400])
                g = int(m.group(1)) if m else None
                if abi.get(g) == 'Intrinsic':
                    tags.add('sh4b-intrinsic')
                elif (abi.get(g) or '').startswith('Extern'):
                    tags.add('d2-ffi')
            elif k == 'Print':
                if any(not SCALAR.match(kid[1]) for kid in kids):
                    tags.add('d2-print')
        out[f] = tags
    return out


def lowershare(a):
    jobs = [(os.path.abspath(f), ['--target', 'x86_64-linux']) for f in a.files] if a.files else corpus(REPO)
    jobs = jobs[::a.every]

    def one(job):
        p, o = job
        rc, out, err = dump(a.klc, p, o, 'D')
        if rc != 0:
            return None
        return fn_tags(out.decode(errors='replace'))

    total, d1, by, progs, progs_d1 = 0, 0, collections.Counter(), 0, 0
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for r in ex.map(one, jobs):
            if r is None:
                continue
            progs += 1
            if all(not t for t in r.values()):
                progs_d1 += 1
            for f, t in r.items():
                total += 1
                if not t:
                    d1 += 1
                for x in t:
                    by[x] += 1
    print(f'{progs} programs x targets reach D: {progs_d1} with nothing pending; {total} functions: d1 lowers {d1} '
          f'({100 * d1 / max(total, 1):.1f}%), may leave {total - d1} pending')
    for k, v in by.most_common():
        print(f'  {k}: {v}')
    return 0


def lower(a):
    jobs = [(os.path.abspath(f), ['--target', 'x86_64-linux']) for f in a.files] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    jobs = jobs[::a.every]
    seeds = [None] + [int(x) for x in a.seeds.split(',') if x]
    tmp = a.keep or os.path.join(os.environ.get('TMPDIR', '/tmp'), f'stages-lower-{os.getpid()}')
    os.makedirs(tmp, exist_ok=True)
    catcher = os.path.join(tmp, 'catch-clang.sh')
    with open(catcher, 'w') as c:
        c.write('#!/bin/sh\nfor x in "$@"; do case "$x" in */prog.ll) cp "$x" "$KLK_CATCH_LL";; esac; done\nexit 1\n')
    os.chmod(catcher, 0o755)

    def one(k):
        p, o = jobs[k]
        rc, dd, err = dump(a.klc, p, o, 'D')
        if rc != 0:
            return k, 'not reached', None
        if '--test' in o:
            # `klc build` takes no --test and `klc test` no --emit-ll: klc's
            # test IR is caught from `klc test` by a stand-in clang that
            # keeps its prog.ll (KLC_CLANG). `klc test` builds for this
            # machine (bare metal finds its clang by directory, and
            # klausscpu-linux is refused) and nothing without a `test fn`:
            # there klk's IR is only run, unscrambled and scrambled.
            out = os.path.join(tmp, f'{k}.test.ll')
            if o[o.index('--target') + 1] == 'x86_64-linux':
                env = dict(os.environ, KLC_CLANG=catcher, KLK_CATCH_LL=out)
                subprocess.run([a.klc, 'test', os.path.basename(p), '--target', 'x86_64-linux'], cwd=os.path.dirname(p),
                               capture_output=True, timeout=300, preexec_fn=limit, env=env)
            if not os.path.exists(out):
                f = os.path.join(tmp, f'{k}.D')
                open(f, 'wb').write(dd)
                outs = set()
                for s in seeds:
                    cmd = [a.klk, 'stage', 'lower', '--from-dump', f, '--src-dir', os.path.dirname(p),
                           '--libdir', os.path.join(REPO, 'lib')] + ([] if s is None else ['--scramble', str(s)])
                    q = subprocess.run(cmd, capture_output=True, timeout=300, preexec_fn=limit)
                    if q.returncode != 0:
                        return k, 'klk failed', (s, q.stderr[-300:])
                    outs.add(q.stdout)
                os.unlink(f)
                return k, 'test (no klc IR)' if len(outs) == 1 else 'seed differs', None
            r = subprocess.CompletedProcess([], 0, open(out, 'rb').read(), b'')
            os.unlink(out)
        else:
            r = subprocess.run([a.klc, 'build', os.path.basename(p), '--emit-ll', '-o', '-'] + o, cwd=os.path.dirname(p),
                               capture_output=True, timeout=300, preexec_fn=limit)
        if r.returncode != 0:
            return k, 'klc build failed', r.stderr[:200]
        ref = r.stdout.decode(errors='replace')
        f = os.path.join(tmp, f'{k}.D')
        open(f, 'wb').write(dd)
        tags = fn_tags(dd.decode(errors='replace'))
        first = None
        res = None
        for s in seeds:
            cmd = [a.klk, 'stage', 'lower', '--from-dump', f, '--src-dir', os.path.dirname(p),
                   '--libdir', os.path.join(REPO, 'lib')] + ([] if s is None else ['--scramble', str(s)])
            try:
                q = subprocess.run(cmd, capture_output=True, timeout=300, preexec_fn=limit)
            except subprocess.TimeoutExpired:
                return k, 'klk timed out', s
            if q.returncode != 0:
                if a.keep:
                    open(f + '.err', 'wb').write(q.stderr)
                return k, 'klk failed', (s, q.stderr[-300:])
            if first is None:
                first = q.stdout
                pend = collections.Counter()
                bad = []
                for ln in q.stderr.decode(errors='replace').split('\n'):
                    m = re.match(r'pending F(\d+) (\S+)', ln)
                    if m:
                        fid, why = int(m.group(1)), m.group(2)
                        pend[why] += 1
                        if why not in tags.get(fid, set()):
                            bad.append(f'F{fid} pending {why}, tags {sorted(tags.get(fid, set()))}')
                A, B = norm(ref), norm(q.stdout.decode(errors='replace'))
                errs = []
                for t, v in B[0].items():
                    if t not in A[0]:
                        errs.append(f'type {t} not in klc\'s IR')
                    elif A[0][t] != v:
                        errs.append(f'type {t}: klc {A[0][t]} klk {v}')
                if A[4] != B[4]:
                    errs.append(f'header: klc {A[4]} klk {B[4]}')
                for what, ia in (('global', 1), ('function', 2), ('declaration', 3), ('attribute group', 5)):
                    extra = B[ia] - A[ia]
                    for x in extra:
                        errs.append(f'{what} not in klc\'s IR: {x[:300]}')
                if not pend and not any(l.startswith('pending ') for l in q.stderr.decode(errors='replace').split('\n')):
                    # Nothing pending: every function but the helpers
                    # (`@kl.eq.N`, ..., whose bodies are SH3d2's) is there.
                    want = collections.Counter({k: v for k, v in A[2].items() if not HELPER_DEF.match(k)})
                    for x in want - B[2]:
                        errs.append(f'function missing in klk\'s IR: {x[:300]}')
                nf = sum(B[2].values())
                ident = q.stdout.decode(errors='replace') == ref
                res = (nf, pend, bad, errs, ident)
                if (bad or errs) and a.keep:
                    open(f + '.ll', 'wb').write(q.stdout)
                    open(f + '.klc.ll', 'w').write(ref)
            elif q.stdout != first:
                return k, 'seed differs', s
        if not ((res[2] or res[3]) and a.keep):
            os.unlink(f)
        return k, 'ok', res

    tally, pend, nf, ident, bad = collections.Counter(), collections.Counter(), 0, 0, []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for k, what, x in ex.map(one, range(len(jobs))):
            if what != 'ok':
                tally[what] += 1
                if what not in ('not reached', 'test (no klc IR)'):
                    bad.append((jobs[k], what, x))
                continue
            n, pd, unj, errs, idn = x
            tally['compared'] += 1
            nf += n
            pend += pd
            ident += idn
            if unj or errs:
                tally['differ'] += 1
                bad.append((jobs[k], 'differs', (unj + errs)[:6]))
    print(f'{len(jobs)} programs x targets: compared {tally["compared"]} (not reached {tally["not reached"]}); '
          f'byte-identical {ident}; differ {tally["differ"]}; klk failed {tally["klk failed"]}, timed out '
          f'{tally["klk timed out"]}, seed differs {tally["seed differs"]}, klc build failed {tally["klc build failed"]}; '
          f'test programs (klk only) {tally["test (no klc IR)"]}')
    print(f'functions klk lowered: {nf}; pending: {sum(pend.values())} ' + ' '.join(f'{k}:{v}' for k, v in pend.most_common()))
    for (p, o), what, x in bad[:a.max_show]:
        print('  ', os.path.relpath(p, REPO), ' '.join(o), what)
        if isinstance(x, list):
            for e in x:
                print('      ', e[:300])
        else:
            print('      ', str(x)[:300])
    if not a.keep:
        try:
            os.rmdir(tmp)
        except OSError:
            pass
    return 1 if bad else 0


def f8r9(a):
    tot_f, tot_r, tot_n = 0, 0, 0
    for f in a.files:
        rc, out, err = dump(a.klc, os.path.abspath(f), a.opts.split() if a.opts else ['--target', 'x86_64-linux'], 'B')
        t = out.decode(errors='replace')
        if rc != 0:
            print(f'{f}: hook B not reached (status {rc}) {err.decode()[:200]}')
            continue
        names = dict(re.findall(r'^fn (\d+) (".*?") params', t, re.M))
        f8 = re.search(r'^f8_fn \[(.*)\]$', t, re.M).group(1)
        f8 = [x.strip() for x in f8.split(',') if x.strip()]
        r9 = sorted({m.group(1) for m in re.finditer(r'^inputs F(\d+) .* r9 \[([^\]]+)\]', t, re.M)}, key=int)
        lt2x = re.search(r'lt2x_now (\w+) str_collect (\w+)', t)
        n = len(names)
        own = [k for k in names if not names[k].startswith('"$')]
        print(f'{f}: {n} functions ({len(own)} of the program, not a library\'s); f8_fn {len(f8)} {[names.get(x) for x in f8][:20]}; R9 {len(r9)} {[names.get(x) for x in r9][:20]}; lt2x {lt2x.group(1)} str_collect {lt2x.group(2)}')
        tot_f += len(f8)
        tot_r += len(r9)
        tot_n += n
    print(f'all: {tot_n} functions, {tot_f} f8_fn, {tot_r} with R9 parameters')
    return 0


# ---- the IR ------------------------------------------------------------------

NUMBERED = re.compile(r'@(kl\.(?!sink\b)[a-z_]+)\.\d+\b')
HELPER_DEF = re.compile(r'define [^@]*@kl\.(?!sink\b)[a-z_]+\.#\(')
CONST = re.compile(r'@\.(str|strv|loc)\.\d+\b')


def split_ir(text):
    """The IR's top-level items: type definitions by name, globals,
    function definitions and declarations (the rest: attributes, metadata,
    the header, kept as `other`)."""
    types, globs, funcs, decls, other = {}, [], [], [], []
    lines = text.split('\n')
    i = 0
    while i < len(lines):
        l = lines[i]
        if l.startswith('define '):
            j = i
            while j < len(lines) and lines[j] != '}':
                j += 1
            funcs.append('\n'.join(lines[i:j + 1]))
            i = j + 1
            continue
        m = re.match(r'^(%["\w.$<>:,\- ]+?|%"[^"]*") = type (.*)$', l)
        if m:
            types[m.group(1)] = m.group(2)
        elif l.startswith('@'):
            globs.append(l)
        elif l.startswith('declare '):
            decls.append(l)
        elif l.strip():
            other.append(l)
        i += 1
    return types, globs, funcs, decls, other


def resolver(globs):
    """`@.str.N`, `@.strv.N` and `@.loc.N` to their initializers (their
    references to one another resolved too)."""
    init = {}
    for g in globs:
        m = re.match(r'^(@\.(?:str|strv|loc)\.\d+) = (.*)$', g)
        if m:
            init[m.group(1)] = m.group(2)

    def res(t, depth=0):
        if depth > 4:
            return t
        return CONST.sub(lambda m: '@<' + res(init.get(m.group(0), m.group(0)), depth + 1) + '>' if m.group(0) in init else m.group(0), t)
    return res


def norm(text):
    types, globs, funcs, decls, other = split_ir(text)
    res = resolver(globs)
    mask = lambda t: NUMBERED.sub(r'@\1.#', res(t))
    g = collections.Counter(mask(x) for x in globs if not CONST.match(x))
    f = collections.Counter(mask(x) for x in funcs)
    # The header (the triple, data layout, source file name) and the
    # attribute groups; comments and metadata (`-g`, SH3f's) aside.
    head = [x for x in other if x.startswith(('target ', 'source_filename'))]
    attrs = collections.Counter(x for x in other if x.startswith('attributes '))
    return types, g, f, collections.Counter(decls), head, attrs


def ir(a):
    ta, tb = open(a.a).read(), open(a.b).read()
    if a.identity:
        same = ta == tb
        print('identical' if same else 'differ')
        return 0 if same else 1
    A, B = norm(ta), norm(tb)
    errs = []
    for k, v in B[0].items():
        if k not in A[0]:
            errs.append(f'type {k} not in klc\'s IR')
        elif A[0][k] != v:
            errs.append(f'type {k}: klc {A[0][k]} klk {v}')
    if A[4] != B[4]:
        errs.append(f'header: klc {A[4]} klk {B[4]}')
    for what, ia in (('global', 1), ('function', 2), ('declaration', 3), ('attribute group', 5)):
        extra = B[ia] - A[ia]
        for x in extra:
            errs.append(f'{what} not in klc\'s IR ({extra[x]}x): {x[:400]}')
    missing = sum((A[i] - B[i]).total() for i in (1, 2, 3, 5)) + len(set(A[0]) - set(B[0]))
    print(f'{len(errs)} differences; klc items klk lacks (pending): {missing}')
    for e in errs[:50]:
        print('  ', e)
    return 1 if errs else 0


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    s = sub.add_parser('sweep')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--twice', action='store_true')
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--out')
    s.add_argument('--guide', metavar='DIR', help="also the guide's programs, extracted into DIR")
    s.add_argument('files', nargs='*')
    s = sub.add_parser('roundtrip')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--seeds', default='1,2')
    s.add_argument('--keep', metavar='DIR')
    s.add_argument('--guide', metavar='DIR', help="also the guide's programs, extracted into DIR")
    s.add_argument('files', nargs='*')
    s = sub.add_parser('lowershare')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('files', nargs='*')
    s = sub.add_parser('lower')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--seeds', default='1,2')
    s.add_argument('--keep', metavar='DIR')
    s.add_argument('--max-show', type=int, default=40)
    s.add_argument('--guide', metavar='DIR', help="also the guide's programs, extracted into DIR")
    s.add_argument('files', nargs='*')
    s = sub.add_parser('f8r9')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--opts')
    s.add_argument('files', nargs='+')
    s = sub.add_parser('ir')
    s.add_argument('a')
    s.add_argument('b')
    s.add_argument('--identity', action='store_true')
    a = ap.parse_args()
    if getattr(a, 'klc', None):
        a.klc = os.path.abspath(a.klc)
    if getattr(a, 'klk', None):
        a.klk = os.path.abspath(a.klk)
    if getattr(a, 'keep', None):
        a.keep = os.path.abspath(a.keep)
    if getattr(a, 'out', None):
        os.makedirs(a.out, exist_ok=True)
    sys.exit({'sweep': sweep, 'roundtrip': roundtrip, 'lowershare': lowershare, 'lower': lower, 'f8r9': f8r9, 'ir': ir}[a.cmd](a))


if __name__ == '__main__':
    main()
