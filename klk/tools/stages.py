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
    stages.py lower --klk K [--klc K] [--every N] [--seeds S,S] [--keep DIR] [--guide DIR] [FILE...]
        SH3d's oracle: for each program and target whose hook D is reached,
        `klk stage lower --from-dump D` against `klc build --emit-ll`, by
        R3's rules (`check_ir`, strict, below), byte for byte: any
        `pending` line klk prints on stderr fails (nothing pends in the
        lowering since SH4b2). Unscrambled and with each seed (default
        1,2), the IR must be the same. A test program's (`--test`) IR is
        klc's `klc test` caught by a stand-in clang (KLC_CLANG), on
        x86_64-linux; elsewhere (bare metal, klausscpu-linux) or without a
        `test fn`, klk's IR is only run and checked across the seeds; a
        file with a `test fn` whose IR isn't caught on x86_64-linux fails.
        Counts: functions lowered, helper numbers compared unmasked or
        mapped, differing.
    stages.py drops --klk K [--klc K] [--every N] [--seeds S,S] [--keep DIR] [--guide DIR] [FILE...]
        SH3b's oracle: for each program and target whose hook B is reached,
        `klk stage drops --from-dump B` (hoist_lends, number_exits, the
        builder, the analysis and apply) against klc's raw dump at C,
        compared whole, unscrambled and with each seed (default 1,2: the
        same bytes each time). klk prints on stderr each function's builder
        inputs (B's `inputs` lines: R1's judgements, which must equal klc's)
        and `pending F<id> sh5-graph-error` for a function whose graph has
        a builder's error (klk build refuses), which must be only where klc
        stops before C; any other `pending` line fails (the rest went in
        SH5a1 and SH6s-3). Where klc stops between B and C on errors of its
        own (own.rs's or borrow.rs's, SH5), only klk's run and its inputs
        lines are checked; where B had errors, klk's dump (hook C not
        reached) must equal klc's.
    stages.py mono --klk K [--klc K] [--every N] [--seeds S,S] [--keep DIR] [--guide DIR] [--probes N] [FILE...]
        SH3c's oracle: for each program and target whose hook C is reached,
        `klk stage mono --from-dump C` (instances, `reached`, symbols, the
        post-mono checks) against klc's raw dump at D, whole, unscrambled
        and with each seed (the same bytes each time). klk prints on stderr
        the diagnostics pushed after C (`diag ...` lines), which must equal
        klc's from C's count to D's, and any `pending` line fails (klk is
        given klc's `final xpart` with `--xpart`, so it runs the instance
        check). Where klc stops on a later step's error, klk's diagnostics
        must equal klc's mono ones. Since SH5h-1 nothing is masked
        (SELF_HOSTING_PLAN §47.3): klc's `--sh5` dumps give each
        diagnostic's pass, and each pass's range must be klc's; a klc error
        klk lacks is UNSOUND (exit 4). --probes N
        adds every Nth of SH5's probe corpus.
    stages.py fail --klk K [--klc K] [--jobs N] [--baseline F] [--write-baseline] [FILE...]
        The refusal gate (the SH4b4/5 built review's MAJOR 1): tests/fail,
        each file at its own targets (its `// targets:` line, default all
        three; a `// flags: --target T` line that one), and the review
        probes in klk/tools/fail-probes, `klc build --emit-ll` against
        `klk build --emit-ll`. klk's exit must equal klc's; where
        both exit 0 or 1, klk's stderr must be klc's byte for byte (the
        messages and warnings, in klc's order). Since SH5h-3 (no `--trust`,
        nothing pends) klc refusing where klk builds is UNSOUND and a klk
        exit 3 (none since SH6s-3) is WRONG: neither can be a
        baseline entry. The differences
        known today are the ratchet's (klk/tools/fail_baseline.txt, each
        with its reason): `stderr@D` (both exit alike, other bytes; D klk's
        stderr's digest, so a changed stderr is new) and `exit:C/K` (any
        other pair: klc builds and klk exits 1, klk exits 2, 70 or 101); a
        job of a kind the file doesn't list for it fails the gate, and so
        does a timeout. Entries no longer seen fail a full
        sweep (remove them) and are only reported with FILEs
        (--write-baseline rewrites the file, keeping the reasons of the
        entries kept; a new entry's reason is klc's first error).
        A `// klk-stderr: TEXT` line in a file: klk's stderr must hold TEXT
        (where the exit can't tell).
    stages.py ownmut --klk K [--klc K] [--jobs N] [--linux-every M]
        SH5m's gate (SELF_HOSTING_PLAN §58; ownmut.py `gate`): the seeded
        ownership mutants of tests/run (ownmut.py's SEED), each at
        x86_64-linux and every Mth also at klausscpu-linux. klc's verdict
        is the truth; `klk check` and `klk build --emit-ll` must give its
        exit, its stderr byte for byte and, where it builds, its IR. The
        mutant count must be ownmut.py's COUNT, the kept ones at least
        KEPT_FLOOR, and the differences exactly ownmut_baseline.txt's
        (empty). Exit 4 on a new UNSOUND difference.
    stages.py chunks --klk K [--klc K] [--shift N] [--every N]
        SHM1's stress gate (its review, MINOR 1; SELF_HOSTING_PLAN §45.7).
        At klk's real chunk size (2^16 expressions, ast.kl `Exprs`) no
        corpus program gives a chunk of the AST back; only klk/main.kl does.
        With KLK_EXPR_SHIFT=N (default 4: chunks of 16 expressions) nearly
        every chunk of every program goes as soon as its bodies are
        checked, and every expression outside the bodies is read from the
        kept ones. First klk must report chunks gone on a corpus program at
        N (its KLK_PHASES `exprs:` line); then each of the forms `build
        --exe --bparts --every E` (default 16), `fail`, `test` and
        `dumps --at B|C|D` runs twice, as it is and with
        KLK_EXPR_SHIFT=N, and must print the same, byte for byte, with the
        same exit. Exit 0 iff all of that holds.
    stages.py f8r9 [--klc K] FILE...
        At hook B: the functions that are F8 (`f8_fn`) and those with R9
        parameters (the builder's `inputs` lines), per file and in all
        (Revision 1 check, MINOR R1-c).
    stages.py ir A.ll B.ll [--identity]
        Compare klc's IR (A) with klk's (B) by R3's rules (`check_ir`):
        within a body `@.str.N`, `@.strv.N` and `@.loc.N` resolve to their
        initializers; B's type definitions must each equal A's of that name,
        B's globals, functions and declarations be sub-multisets of A's and
        in A's order (each list a subsequence of A's), its attribute groups
        a sub-multiset of A's, the header (`target triple`, `target
        datalayout`, `source_filename`) equal; every type, symbol and
        attribute group B uses must be defined or declared in B (a symbol:
        or defined in A). The helpers' numbers (`@kl.what.N`, not
        `@kl.sink.N`) must map one to one, B's to A's, over all B's
        functions and globals. `lower`'s strict form (nothing pends since
        SH4b2; the pending lines' rules went in SH6s-3) also wants the map
        to be the identity, every symbol A defines in B, and B to be A byte
        for byte. Comments and metadata aren't compared (`-g` is SH3f's).
        --identity: byte identity only.
    stages.py own|views|verdict --klk K [--cache DIR] [--every N] [--probes N] [--jobs N]
        SH5's forms (SH5a0; SH5's design §2.2 and Revision 1), in sh5.py:
        klk's `stage own`, `build --dump-at B --sh5` and `check --diag-keys`
        on the corpus and the probes against klc's cached `--sh5` dumps
        (sh5.py cache), each diagnostic matched by R1's keys, R3's skip
        tests checked; exit 4 on an
        UNSOUND, 1 on a harness failure.
    stages.py selfcheck --klk K [--every N] [--probes N] [--guide DIR] [--jobs N] [FILE...]
        SH6i's gate (SELF_HOSTING_PLAN §75): `klk --self-check` (klc's
        debug-only checks, run by klc-tools beside K: build K with
        build-tools.sh) is clean on the corpus (each program at its targets,
        `build --emit-ll -o -`; a `--test` job `test` with a stand-in clang
        at x86_64-linux), the guide's programs with --guide and every Nth of
        SH5's probes with --probes: no `self-check:` line, and the output
        (status, stdout, stderr) byte-identical to K's without the flag.
        It counts the jobs in which each check met its case
        (KLK_SELFCHECK_TRACE). SELFCHECK_KNOWN: programs klc's debug build
        fails too (each must still fail so). Exit 1 on a failure.
    stages.py sh6-FORM [--klc K] [--new K] [--kind klc|klk] [--every N] [--probes N] [--twice] ...
        SH6's forms (SH6a0; SH6's design §2.2), in sh6.py (`sh6.py --help`):
        roles, fmt, fmt-mut, md, doc, doctest, test, buildg, gen-board, cli,
        ide, fixes, onoff, lsp, lsp-live, fault, stress, props; and sites,
        sessions, import, nochange. Each compares the new side (default:
        klc itself, SH6a0) with klc's tools, byte for byte.
"""
import argparse, collections, concurrent.futures as cf, glob, hashlib, os, re, resource, subprocess, sys, time

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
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


# Programs klc must refuse at the edge of a stage-edge file (a file klc
# refuses can't be in klk/, whose `klc fmt --check` would report it):
# the depth past klc's limit of each nesting shape there (KF2: a bare
# `match` as an arm's body is a level, 510 deep is the most; with
# `Some(_)` patterns 509; a block arm body 509).
def edge_refused():
    def nest(c, head, tail, n):
        return 'fn main() {\n    let c' + c + ';\n    let x: i64 = ' + head * n + '7' + tail * n + ';\n    print(x, "\\n");\n}\n'
    opt = ': Option<i64> = Some(1)'
    return {
        'match511.kl': nest(' = 1', 'match c { 1 => ', ', _ => 0 }', 511),
        'nmatch510.kl': nest(opt, 'match c { Some(_) => ', ', None => 0 }', 510),
        'nmatch_blocks510.kl': nest(opt, 'match c { Some(_) => { ', ' } None => 0 }', 510),
    }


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


def lower(a):
    # (Files at their targets, as `build`'s: a bare-metal-only probe too.)
    jobs = [j for f in a.files for j in jobs_of(os.path.abspath(f), os.path.relpath(os.path.dirname(os.path.abspath(f)), REPO))] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    jobs = jobs[::a.every]
    seeds = [None] + [int(x) for x in a.seeds.split(',') if x]
    tmp = a.keep or os.path.join(os.environ.get('TMPDIR', '/tmp'), f'stages-lower-{os.getpid()}')
    os.makedirs(tmp, exist_ok=True)
    must_refuse = set()
    if not a.files:
        for name, text in edge_refused().items():
            q = os.path.join(tmp, 'refused-' + name)
            open(q, 'w').write(text)
            must_refuse.add(q)
            jobs.append((q, ['--target', 'x86_64-linux']))
    catcher = os.path.join(tmp, 'catch-clang.sh')
    with open(catcher, 'w') as c:
        c.write('#!/bin/sh\nfor x in "$@"; do case "$x" in */prog.ll) cp "$x" "$KLK_CATCH_LL";; esac; done\nexit 1\n')
    os.chmod(catcher, 0o755)

    def one(k):
        p, o = jobs[k]
        rc, dd, err = dump(a.klc, p, o, 'D')
        if p in must_refuse:
            if not a.keep:
                os.unlink(p)
            if rc != 0 and b'error this is nested too deeply' in dd:
                return k, 'refused', None
            return k, 'klc build failed', b'klc took a program past its nesting limit (edge_refused)'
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
            x86 = o[o.index('--target') + 1] == 'x86_64-linux'
            if x86:
                env = dict(os.environ, KLC_CLANG=catcher, KLK_CATCH_LL=out)
                subprocess.run([a.klc, 'test', os.path.basename(p), '--target', 'x86_64-linux'], cwd=os.path.dirname(p),
                               capture_output=True, timeout=300, preexec_fn=limit, env=env)
            if not os.path.exists(out) and x86 and re.search(rb'^test .* library false$', dd, re.M):
                return k, 'klc build failed', b'klc test has tests but wrote no prog.ll'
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
                # (Nothing pends in the lowering from klc's dump since
                # SH4b2: a `pending` line on stderr fails, and the IR must
                # be klc's byte for byte.)
                pl = [ln for ln in q.stderr.decode(errors='replace').split('\n') if ln.startswith('pending')]
                errs = [f'klk pended {len(pl)} (first: {pl[0][:200]}): nothing pends in the lowering'] if pl else []
                errs2, facts = check_ir(ref, q.stdout.decode(errors='replace'), strict=True)
                errs += errs2
                nf = len(split_ir(q.stdout.decode(errors='replace'))[2])
                res = (nf, errs, facts)
                if errs and a.keep:
                    open(f + '.ll', 'wb').write(q.stdout)
                    open(f + '.klc.ll', 'w').write(ref)
                    open(f + '.err', 'wb').write(q.stderr)
            elif q.stdout != first:
                return k, 'seed differs', s
        if not (res[2] and a.keep):
            os.unlink(f)
        return k, 'ok', res

    tally, nf, ident, maps, bad = collections.Counter(), 0, 0, collections.Counter(), []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for k, what, x in ex.map(one, range(len(jobs))):
            if what != 'ok':
                tally[what] += 1
                if what not in ('not reached', 'test (no klc IR)', 'refused'):
                    bad.append((jobs[k], what, x))
                continue
            n, errs, facts = x
            tally['compared'] += 1
            nf += n
            ident += facts['identical']
            maps[facts['helper_map']] += 1
            if errs:
                tally['differ'] += 1
                bad.append((jobs[k], 'differs', errs[:6]))
    print(f'{len(jobs)} programs x targets: compared {tally["compared"]} (not reached {tally["not reached"]}); '
          f'byte-identical {ident}; differ {tally["differ"]}; klk failed {tally["klk failed"]}, timed out '
          f'{tally["klk timed out"]}, seed differs {tally["seed differs"]}, klc build failed {tally["klc build failed"]}; '
          f'test programs (klk only) {tally["test (no klc IR)"]}; past klc\'s nesting limit, refused {tally["refused"]} of {len(must_refuse)}')
    print(f'functions klk lowered: {nf}')
    print(f'helper numbers: the same as klc\'s in {maps["identity"]}, mapped one to one in {maps["mapped"]}')
    for (p, o), what, x in bad[:a.max_show]:
        print('  ', os.path.relpath(p, REPO), ' '.join(o), what)
        if isinstance(x, list):
            for e in x:
                print('      ', e[:300])
        else:
            print('      ', str(x)[:300])
    if not a.keep:
        os.unlink(catcher)
        try:
            os.rmdir(tmp)
        except OSError:
            pass
    return 1 if bad else 0


# klk build's known failures, with the reason (listed, not hidden). (Empty
# since SH4-3: chain16384.kl, which needed more than 64 MB of klk's stack,
# builds on the 128 MB klk gives itself.)
BUILD_KNOWN = {}


# The last accepted full run's floor (`stages.py build --guide DIR`, the
# whole corpus, every job): fewer byte-identical fails the gate (SH3e1's
# built review, MINOR 2). Raise `identical` with each accepted full run.
# (Its `refused` count went with SH6s-3: a klk refusal where klc builds,
# exit 3 or not, is `klk failed`, which fails the form.)
BUILD_FLOOR = {
    # SH4b6's full run (194b74c's klk, 2026-12-14: 6,208 jobs, every SH4b
    # refusal gone; §36): 4,009 byte-identical, 285 refused (sh5-f8 129,
    # sh5-own 96, sh5-r9 45, check d 9, check global-d 6). Plus the 3 jobs
    # of stage-edge/sh4b6_kg_standin_d.kl, added after that run's corpus
    # was read: a keepgoing probe that pended d by design then (it builds
    # now: SH5h-3's review, NIT 3).
    # SH5f1's full run (2026-12-14: 6,214 jobs; §42): the 45 jobs `sh5-r9`
    # refused are byte-identical; `sh5-f8` moved from the bridge to the
    # drops (129): 4,057 byte-identical, 243 refused.
    # SH5h-3 (§57): nothing pends in klk build, and a refusal where klc
    # builds is WRONG (each one fails the form, not only the floor): 0.
    # (The two stand-in probes, sh4b_kg_standin.kl and
    # sh4b6_kg_standin_d.kl, build since SH4b3/SH4b6 checked the stand-ins'
    # rules: IR byte-identical to klc's.)
    'identical': 4057,
}

def pin_refuses(klk):
    """`klk build --pinned` refuses a library file and a klrt.c with one
    byte changed (exit 2), and takes the unchanged copy (SH3e2's review,
    MINOR 3)."""
    import shutil, tempfile
    d = tempfile.mkdtemp(prefix='stages-pin-')
    try:
        shutil.copytree(os.path.join(REPO, 'lib'), os.path.join(d, 'lib'))
        os.makedirs(os.path.join(d, 'runtime'))
        shutil.copy(os.path.join(REPO, 'runtime/klrt.c'), os.path.join(d, 'runtime/klrt.c'))
        prog = os.path.join(d, 'p.kl')
        open(prog, 'w').write('fn main() {\n    print(1, "\\n");\n}\n')

        def rc():
            return subprocess.run([klk, 'build', '--pinned', '--libdir', os.path.join(d, 'lib'), '--emit-ll', '-o', '/dev/null', prog],
                                  capture_output=True, timeout=300, preexec_fn=limit).returncode
        ok = rc() == 0
        for f in ('lib/iter.kl', 'lib/slice.kl', 'runtime/klrt.c'):
            q = os.path.join(d, f)
            orig = open(q, 'rb').read()
            open(q, 'ab').write(b' ')
            ok = rc() == 2 and ok
            open(q, 'wb').write(orig)
        print(f'pin: {"refuses a changed library file and klrt.c" if ok else "NOT REFUSED (or the unchanged copy refused)"}')
        return ok
    finally:
        shutil.rmtree(d)


def trust_gone(klk):
    """`--trust` is gone (SH5h-3, SELF_HOSTING_PLAN §57): `klk build` in
    every form and `klk test` refuse it (exit 2, the one line, nothing
    written), and build and test without it (a `--trust` after `klk test`'s
    `--` is the tests' argument, not klk's)."""
    import shutil, tempfile
    d = tempfile.mkdtemp(prefix='stages-trust-')
    try:
        prog = os.path.join(d, 'p.kl')
        open(prog, 'w').write('fn main() {\n    print(1, "\\n");\n}\n\ntest fn t() {\n    assert(true);\n}\n')
        lib = ['--libdir', os.path.join(REPO, 'lib')]
        forms = [['build', '--emit-ll', '-o', '-'], ['build', '--keep-going', '--emit-ll', '-o', '-'], ['build', '--dump-at', 'B', '-o', '-'],
                 ['build', '--lib', '-o', os.path.join(d, 'libp.a')], ['build', '-o', os.path.join(d, 'p')],
                 ['build', '--target', 'klausscpu-none', '-o', os.path.join(d, 'p')], ['test']]
        ok = True
        for f in forms:
            r = subprocess.run([klk, f[0], '--trust'] + lib + [prog] + f[1:], cwd=d, capture_output=True, timeout=300, preexec_fn=limit)
            line = f'klc {f[0]}: --trust is gone (SH5h-3): klc checks ownership, borrowing and lifetimes always; drop the flag\n'
            if r.returncode != 2 or r.stderr.decode(errors='replace') != line or r.stdout or sorted(os.listdir(d)) != ['p.kl']:
                print(f'trust: `klk {f[0]} --trust {" ".join(f[1:])}`: exit {r.returncode}, {r.stderr[-200:]!r}')
                ok = False
        for f in (['build', '--emit-ll', '-o', '-'], ['test', '--target', 'x86_64-linux', '--', '--trust']):
            r = subprocess.run([klk, f[0]] + lib + [prog] + f[1:], cwd=d, capture_output=True, timeout=300, preexec_fn=limit)
            if r.returncode != 0 or not r.stdout:
                print(f'trust: `klk {" ".join(f)}`: exit {r.returncode}, {r.stderr[-200:]!r}')
                ok = False
        print(f'trust: {"every build form and test refuse --trust (gone), and build without it" if ok else "NOT AS SH5h-3 SAYS"}')
        return ok
    finally:
        shutil.rmtree(d)


def stack_given_back(klk):
    """The tests see the soft stack limit klk was given, as under `klc
    test`: here 8 MB. (klk runs on a thread of its own, KF9, and leaves the
    limit alone; on the main thread, where no thread can be had, it raises
    its soft limit to 128 MB, SH4-3, and gives it back before the tests.)"""
    import shutil, tempfile
    d = tempfile.mkdtemp(prefix='stages-stack-')
    try:
        prog = os.path.join(d, 'p.kl')
        open(prog, 'w').write('struct Rlimit {\n    cur: u64,\n    max: u64,\n}\n\nextern fn getrlimit(res: i32, r: *Rlimit) -> i32;\n\n'
                              'fn main() {}\n\ntest fn soft_stack_is_8_mb() {\n    var r = Rlimit { cur: 0, max: 0 };\n'
                              '    assert(unsafe { getrlimit(3, &r) } == 0);\n    assert(r.cur == 8 << 20);\n}\n')

        def f():
            limit()
            resource.setrlimit(resource.RLIMIT_STACK, (8 << 20, resource.getrlimit(resource.RLIMIT_STACK)[1]))
        r = subprocess.run([klk, 'test', '--libdir', os.path.join(REPO, 'lib'), '--target', 'x86_64-linux', prog], cwd=d,
                           capture_output=True, timeout=300, preexec_fn=f)
        ok = r.returncode == 0
        print(f'stack: {"the tests get the 8 MB klk was given" if ok else "NOT GIVEN BACK: " + r.stdout.decode(errors="replace")[-300:]}')
        return ok
    finally:
        shutil.rmtree(d)


def kf9_limits(klk, klc):
    """KF9 (SELF_HOSTING_PLAN §63): inputs that crashed klk or took it
    seconds, each built by both compilers (`build --emit-ll`, x86_64-linux):
    the same exit, stderr and IR, no signal, within a time bound.
    - C1: klk runs on a thread with klc's stack (stacklimit.kl), so a hard
      8 MB stack limit doesn't bound it: a 16,384-term `+` chain builds and
      16,385 is refused, as klc does (klk died of SIGSEGV past ~5,650);
      under a 150 MB address space limit both take a 21.5 MB thread (a
      quarter of what is left past 64 MB), whose height limit is 891 (klc's
      `height_for`); under a 200,000 KB data limit klc's 256 MB thread
      can't be mapped and both halve to 128 MB, 7,927 levels: 10,000 terms
      are refused alike (KF9's review: on the main stack, KF9c, klk built
      them). And 100,000 nested generic structs (`S{i} { x: G<S{i-1}> }`),
      whose layouts recurse that deep: built alike on klc's stack (KF9c's
      128 MB main stack overflowed).
    - C2: 6,000 structs each holding the one before (names' containment
      search was cubic and the size checks and the IR's layouts quadratic:
      4,000 took 13 s in klk), and a ring of 6,000 (one cycle, reported
      once); 6,000 enums each holding the one before (the lowering laid the
      chain out again at each enum: 14.6 s in klk, now 0.06 s).
    - C3: a `match` of 12,000 literal arms, and one of 3,000 tuples of a
      literal and an alternative, some guarded, with a repeat at the end
      (the rows above each pattern were copied for it, and each literal
      gathered and sorted every row's ends: 4,000 arms took 1.45 s in klk,
      0.6 s in klc, 8,000 took 6 s; 12,000 now 0.4 s).
    - 4: `klk --help` lists klk's commands (it listed only the dumps)."""
    import shutil, tempfile
    d = tempfile.mkdtemp(prefix='stages-kf9-')
    try:
        def chain(n):
            return 'fn main() {\n    let x = ' + '1 + ' * n + '1;\n    print(x, "\\n");\n}\n'
        n = 6000
        structs = 'struct S0 {\n    x: i64,\n}\n' + ''.join(f'struct S{i} {{\n    x: S{i - 1},\n}}\n' for i in range(1, n + 1))
        ring = ''.join(f'struct R{i} {{\n    x: R{(i + 1) % n},\n}}\n' for i in range(n))
        arms = 'fn f(x: i64) -> i64 {\n    match x {\n' + ''.join(f'        {i} => {i + 1},\n' for i in range(2 * n)) + '        _ => 0,\n    }\n}\nfn main() {\n    print(f(5), "\\n");\n}\n'
        tuples = ('fn f(x: i64, b: u8) -> i64 {\n    match (x, b) {\n'
                  + ''.join(f'        ({i}, 1 | 2){" if x > 2" if i % 7 == 0 else ""} => {i},\n' for i in range(n // 2))
                  + '        (5, 2) => 0,\n        _ => 0,\n    }\n}\nfn main() {\n    print(f(5, 1), "\\n");\n}\n')
        enums = 'enum E0 {\n    A(i64),\n    B,\n}\n' + ''.join(f'enum E{i} {{\n    A(E{i - 1}),\n    B(u8),\n}}\n' for i in range(1, n)) + f'fn main() {{\n    print(size_of(E{n - 1}), "\\n");\n}}\n'
        g = 100000
        generic = ('struct G<T> {\n    t: T,\n    b: u8,\n}\nstruct S0 {\n    y: i64,\n}\n' + ''.join(f'struct S{i} {{\n    x: G<S{i - 1}>,\n}}\n' for i in range(1, g))
                   + f'fn main() {{\n    print(size_of(S{g - 1}), "\\n");\n}}\n')
        # (space 'free': no address space limit, where the hard one allows,
        # as the review found them; the stages' 4 GB would hide a klk that
        # chose its stack by it, as KF9c did.)
        cases = [  # (name, text, hard stack KB, address space bytes, data KB, exit, seconds)
            ('chain16384', chain(16384), 8192, None, None, 0, 20),
            ('chain16385', chain(16385), 8192, None, None, 1, 20),
            ('chain891', chain(891), 8192, 150 << 20, None, 0, 20),
            ('chain892', chain(892), 8192, 150 << 20, None, 1, 20),
            ('data10000', chain(10000), None, 'free', 200000, 1, 20),
            ('generic', generic, None, 'free', None, 0, 30),
            ('structs', structs + f'fn main() {{\n    print(size_of(S{n}), "\\n");\n}}\n', None, None, None, 0, 2),
            ('ring', ring + 'fn main() {}\n', None, None, None, 1, 2),
            ('enums', enums, None, None, None, 0, 2),
            ('arms', arms, None, None, None, 0, 2),
            ('tuples', tuples, None, None, None, 1, 2),
        ]
        ok = True
        for name, text, stack, space, data, want, bound in cases:
            prog = os.path.join(d, name + '.kl')
            open(prog, 'w').write(text)
            outs = []
            for who, exe in (('klk', klk), ('klc', klc)):
                def f(stack=stack, space=space, data=data):
                    limit()
                    if data:
                        resource.setrlimit(resource.RLIMIT_DATA, (data << 10, data << 10))
                    if stack:
                        resource.setrlimit(resource.RLIMIT_STACK, (stack << 10, stack << 10))
                    if space == 'free':
                        hard = resource.getrlimit(resource.RLIMIT_AS)[1]
                        resource.setrlimit(resource.RLIMIT_AS, (hard, hard))
                    elif space:
                        resource.setrlimit(resource.RLIMIT_AS, (space, resource.getrlimit(resource.RLIMIT_AS)[1]))
                ll = os.path.join(d, f'{name}.{who}.ll')
                cmd = [exe, 'build'] + (['--pinned', '--libdir', os.path.join(REPO, 'lib')] if who == 'klk' else []) + ['--emit-ll', '--target', 'x86_64-linux', '-o', ll, prog]
                t0 = time.monotonic()
                r = subprocess.run(cmd, cwd=REPO, capture_output=True, timeout=300, preexec_fn=f)
                secs = time.monotonic() - t0
                ir = open(ll, 'rb').read() if r.returncode == 0 and os.path.exists(ll) else b''
                outs.append((r.returncode, r.stderr.replace(b'klk', b'klc'), ir))
                if who == 'klk' and (r.returncode != want or secs > bound):
                    print(f'kf9: klk {name}: exit {r.returncode} (want {want}), {secs:.2f} s (at most {bound}): {r.stderr[-300:]!r}')
                    ok = False
            if outs[0] != outs[1]:
                print(f'kf9: {name}: klk and klc differ: exits {outs[0][0]} / {outs[1][0]}, stderr {"same" if outs[0][1] == outs[1][1] else "differs"}, IR {"same" if outs[0][2] == outs[1][2] else "differs"}')
                ok = False
        # The usage (KF9 4: it listed only the dumps): `klk --help` on stdout,
        # exit 0, with each command; an unknown command a usage error.
        h = subprocess.run([klk, '--help'], cwd=REPO, capture_output=True, timeout=60)
        # (Named klc since SH6h: klk is the klc users run.)
        cmds = [l.split('klc ', 1)[1].split()[0] for l in h.stdout.decode().splitlines() if l.startswith(('usage: klc ', '       klc '))]
        # (klc's usage since SH6c: build, run, test, ...; klk's own commands
        # are `klk --help-klk`'s.)
        if h.returncode != 0 or cmds[:3] != ['build', 'run', 'test']:
            print(f'kf9: klk --help: exit {h.returncode}, commands {cmds}')
            ok = False
        u = subprocess.run([klk, 'nosuch'], cwd=REPO, capture_output=True, timeout=60)
        if u.returncode != 2 or not u.stderr.startswith(b'klc: unknown command `nosuch`\nusage: klc build '):
            print(f'kf9: klk nosuch: exit {u.returncode}, {u.stderr[:80]!r}')
            ok = False
        print(f'kf9: {"deep chains, nested structs and long matches as klc, in time; the usage" if ok else "NOT AS KF9 SAYS"}')
        return ok
    finally:
        shutil.rmtree(d)


def build(a):
    """`klk build --emit-ll` (SH3's pipeline join, SELF_HOSTING_PLAN §26)
    against `klc build --emit-ll` on each program and target: where both
    give IR it must be byte-identical; klk must not fail (any other exit,
    3 included: nothing pends since SH5h-3) where klc builds. A `--test`
    program at x86_64-linux: `klc test`'s and `klk test`'s IR, caught by a
    stand-in clang (SH6c's review fix-up); at the other targets it is
    skipped."""
    # klk build runs --pinned (SH4's library pin): klk/libpin.kl must be
    # the library's.
    if subprocess.run([sys.executable, os.path.join(REPO, 'klk/tools/libpin.py'), '--check']).returncode != 0:
        sys.exit(2)
    if not pin_refuses(a.klk) or not trust_gone(a.klk) or not kf9_limits(a.klk, a.klc):
        sys.exit(2)
    # (Files given: each as the corpus takes it, its targets and flags.)
    jobs = [j for f in a.files for j in jobs_of(os.path.abspath(f), os.path.relpath(os.path.dirname(os.path.abspath(f)), REPO))] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    tgt = lambda o: o[o.index('--target') + 1] if '--target' in o else 'klausscpu-linux'
    if a.flag:
        # (SH6c: `-g` at every target; `--checked` at the hosted ones, not
        # with --lib, as sh6.py's buildg form takes them.)
        jobs = [(p, o + [a.flag]) for p, o in jobs
                if a.flag == '-g' or (tgt(o) in ('x86_64-linux', 'klausscpu-linux') and '--lib' not in o)]
    jobs = jobs[::a.every]
    tmp = a.keep or os.path.join(os.environ.get('TMPDIR', '/tmp'), f'stages-build-{os.getpid()}')
    os.makedirs(tmp, exist_ok=True)
    catcher = os.path.join(tmp, 'catch-clang.sh')
    with open(catcher, 'w') as c:
        c.write('#!/bin/sh\nfor x in "$@"; do case "$x" in */prog.ll) cp "$x" "$KLK_CATCH_LL";; esac; done\nexit 1\n')
    os.chmod(catcher, 0o755)

    def test_ir(k, p, o):
        """A `--test` job at x86_64-linux: `klc test` and `klk test` (no
        --emit-ll), each one's prog.ll caught by a stand-in clang
        (KLC_CLANG), compared (the SH6c review's MINOR 2: with --flag, the
        test build's -g and --checked)."""
        cwd, base = os.path.dirname(p), os.path.basename(p)
        o2 = [x for x in o if x != '--test']
        irs = []
        for who, cmd in (('klc', [a.klc, 'test', base] + o2), ('klk', [a.klk, 'test', '--pinned', '--libdir', os.path.join(REPO, 'lib')] + o2 + [base])):
            f = os.path.join(tmp, f'{k}.{who}.test.ll')
            if os.path.exists(f):
                os.unlink(f)
            try:
                r = subprocess.run(cmd, cwd=cwd, capture_output=True, timeout=600, preexec_fn=limit, env=dict(os.environ, KLC_CLANG=catcher, KLK_CATCH_LL=f))
            except subprocess.TimeoutExpired:
                return k, f'{who} timed out', None
            irs.append((r.returncode, open(f, 'rb').read() if os.path.exists(f) else None, r.stderr))
            if os.path.exists(f) and not a.keep:
                os.unlink(f)
        (rc, x, re_), (qc, y, qe) = irs
        if x is None and y is None:
            if rc == qc and re_.replace(b'klk', b'klc') == qe.replace(b'klk', b'klc'):
                return k, 'test: no IR on both sides, same exit', None
            return k, 'differ', [f'test: no IR; exits klc {rc}, klk {qc}', qe[-300:]]
        if x == y:
            return k, 'identical', None
        if x is None or y is None:
            return k, 'differ', [f'test IR: klc {"none" if x is None else len(x)}, klk {"none" if y is None else len(y)}', qe[-300:]]
        errs, _ = check_ir(x.decode(errors='replace'), y.decode(errors='replace'))
        return k, 'differ', ['test IR'] + errs[:6]

    def one(k):
        p, o = jobs[k]
        if '--test' in o:
            if tgt(o) == 'x86_64-linux':
                return test_ir(k, p, o)
            return k, 'not klk build\'s (--test, --lib)', None
        cwd = os.path.dirname(p)
        try:
            r = subprocess.run([a.klc, 'build', os.path.basename(p), '--emit-ll', '-o', '-'] + o, cwd=cwd,
                               capture_output=True, timeout=300, preexec_fn=limit)
        except subprocess.TimeoutExpired:
            return k, 'klc timed out', None
        try:
            q = subprocess.run([a.klk, 'build', '--pinned', '--libdir', os.path.join(REPO, 'lib'), '--emit-ll', '-o', '-'] + o
                               + [os.path.basename(p)], cwd=cwd, capture_output=True, timeout=600, preexec_fn=limit)
        except subprocess.TimeoutExpired:
            return k, 'klk timed out', None
        if r.returncode != 0:
            if q.returncode == 0:
                # (UNSOUND since SH5h-3: klk build runs every check klc
                # runs, and nothing excuses a program it builds.)
                return k, 'klc refuses, klk builds', q.stderr[-400:]
            return k, 'both refuse', None
        if q.returncode != 0:
            if os.path.relpath(p, REPO) in BUILD_KNOWN:
                return k, 'known', BUILD_KNOWN[os.path.relpath(p, REPO)]
            return k, 'klk failed', f'exit {q.returncode}: ' + q.stderr[-400:].decode(errors='replace')
        if q.stdout == r.stdout:
            if a.bparts:
                d = bparts(p, o, cwd)
                if d:
                    return k, 'B parts differ', d
            if a.exe:
                return k, *exe(p, o, k)
            return k, 'identical', None
        if a.keep:
            b = os.path.join(tmp, f'{k}_' + os.path.basename(p))
            open(b + '.klc.ll', 'wb').write(r.stdout)
            open(b + '.klk.ll', 'wb').write(q.stdout)
        errs, _ = check_ir(r.stdout.decode(errors='replace'), q.stdout.decode(errors='replace'))
        return k, 'differ', errs[:6]

    def bparts(p, o, cwd):
        """E4's partial B gate (SH3e1's built review): the parts of hook B's
        dump that the bridge makes and that pending library functions don't
        shift (`main`, `lazy`, `drop_hidden`, the texts, `f8`, `t_outlives`,
        the type spans, `admitted`, the tests, `marks`, `own_wheres`; since
        SH2d3 the expansion test's `static_edges` and `may_grow`,
        `index_calls`, `proj_stops` and `lost_at`): the lines klc's and
        klk's dumps hold that start with these words. (`last_call_id` waits
        for nothing to pend.)"""
        r = subprocess.run([a.klc, 'dump-hir', '--raw', '--at', 'B', os.path.basename(p)] + o, cwd=cwd, capture_output=True, timeout=300, preexec_fn=limit)
        q = subprocess.run([a.klk, 'build', '--pinned', '--libdir', os.path.join(REPO, 'lib'), '--dump-at', 'B', '-o', '-'] + o + [os.path.basename(p)],
                           cwd=cwd, capture_output=True, timeout=600, preexec_fn=limit)
        if r.returncode != 0 or q.returncode != 0:
            return [f'B dump: klc {r.returncode}, klk {q.returncode}', q.stderr.decode(errors='replace')[-300:]]
        # (`marks`, the enums' `j_lazy`/`promoted` and LT2u's view marks, and
        # `own_wheres`: SH4-2, where fixedpoint.sh's dumps found klk's
        # checker without check.rs's `j_ctx` and the bridge without names'
        # `own_wheres`.)
        # (The expansion edges, `may_grow` and the three checker records:
        # SH2d3. `reg`, `handler` and `vtable`: the devices' registers, the
        # handlers and the trait objects' tables, SH4b6, once nothing of
        # SH4b's pends.)
        words = ('main', 'lazy', 'drop_hidden', 'text', 'f8', 't_outlives', 'type_spans', 'admitted', 'tests', 'test', 'marks', 'own_wheres',
                 'static_edges', 'may_grow', 'index_calls', 'proj_stops', 'lost_at', 'reg', 'handler', 'vtable')
        pick = lambda t: [l for l in t.decode(errors='replace').split('\n') if l.split(' ', 1)[0] in words]
        x, y = pick(r.stdout), pick(q.stdout)
        if x == y:
            return None
        return [f'B parts: klc {len(x)} lines, klk {len(y)}'] + [f'klc: {u[:200]}  klk: {v[:200]}' for u, v in zip(x, y) if u != v][:4]

    def exe(p, o, k):
        """Both compilers' executables (`klc build` and `klk build` with the
        program's `// c:` files and `// flags:` --leak-check), byte for
        byte."""
        txt = open(p, errors='replace').read()
        extra = [m.group(1).strip() for m in re.finditer(r'^// c:(.*)$', txt, re.M)]
        fl = [f for m in re.finditer(r'^// flags:(.*)$', txt, re.M) for f in m.group(1).split()]
        if '--checked' in fl:
            return 'identical (IR; --checked not built)', None
        # (`--leak-check`, `-O0`..`-O3` and `-lNAME`/`-l NAME`: SH3e2's
        # review, MINOR 3.)
        it = iter(fl)
        for f in it:
            if f == '--leak-check' or re.fullmatch(r'-O[0-3]', f) or (f.startswith('-l') and len(f) > 2):
                extra.append(f)
            elif f == '-l':
                extra += [f, next(it, '')]
        cwd = os.path.dirname(p)
        x1, x2 = os.path.join(tmp, f'{k}.klc'), os.path.join(tmp, f'{k}.klk')
        lib = '--lib' in o
        if lib:
            # `--lib`: the archive and its header, NAME.h beside libNAME.a.
            for d in (x1, x2):
                os.makedirs(d, exist_ok=True)
            x1, x2 = os.path.join(x1, 'libt.a'), os.path.join(x2, 'libt.a')
        try:
            r = subprocess.run([a.klc, 'build', os.path.basename(p), '-o', x1] + o + extra, cwd=cwd, capture_output=True, timeout=600, preexec_fn=limit)
            q = subprocess.run([a.klk, 'build', '--pinned', '--libdir', os.path.join(REPO, 'lib'), '-o', x2] + o + extra + [os.path.basename(p)],
                               cwd=cwd, capture_output=True, timeout=600, preexec_fn=limit)
            if r.returncode != 0:
                # (A program whose IR links nothing it calls: clang fails
                # for both, as it does for tests/lsp's escape_fixes.)
                if q.returncode != 0:
                    return 'identical (IR; both builds fail)', None
                return 'identical (IR; klc build failed)', r.stderr[-300:]
            if q.returncode != 0:
                return 'exe: klk failed', q.stderr[-400:]
            if open(x1, 'rb').read() == open(x2, 'rb').read():
                if lib and open(x1[:-6] + 't.h', 'rb').read() != open(x2[:-6] + 't.h', 'rb').read():
                    return 'exe: differ', 'the headers differ'
                return 'identical', None
            return 'exe: differ', None
        finally:
            for x in (x1, x2) + ((x1[:-6] + 't.h', x2[:-6] + 't.h') if lib else ()):
                if os.path.exists(x) and not a.keep:
                    os.unlink(x)
            if lib and not a.keep:
                for x in (x1, x2):
                    if os.path.isdir(os.path.dirname(x)):
                        os.rmdir(os.path.dirname(x))

    tally, bad = collections.Counter(), []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        outs = open(os.environ['KL_BUILD_OUTCOMES'], 'w') if os.environ.get('KL_BUILD_OUTCOMES') else None
        for k, what, x in ex.map(one, range(len(jobs))):
            tally[what] += 1
            if outs:
                # (Each job's outcome, for comparing two runs: SH5f.)
                outs.write(f'{os.path.relpath(jobs[k][0], REPO)} {" ".join(jobs[k][1])}\t{what}\n')
            if what in ('klk failed', 'differ', 'klk timed out', 'exe: klk failed', 'exe: differ', 'identical (IR; klc build failed)', 'B parts differ',
                          'klc refuses, klk builds'):
                bad.append((jobs[k], what, x))
            elif what == 'known':
                print('  known:', os.path.relpath(jobs[k][0], REPO), x)
    ident = tally["identical"] + tally["exe: differ"] + tally["exe: klk failed"] + tally["identical (IR; klc build failed)"] + tally["identical (IR; --checked not built)"] + tally["identical (IR; both builds fail)"] + tally["B parts differ"]
    print(f'{len(jobs)} programs x targets: byte-identical IR {ident}, differ {tally["differ"]}, '
          f'B parts differ {tally["B parts differ"]}, klk failed {tally["klk failed"]} (known {tally["known"]}), klk timed out {tally["klk timed out"]}; '
          f'klc refuses: both {tally["both refuse"]}, klk builds {tally["klc refuses, klk builds"]} (UNSOUND); '
          f'not klk build\'s {tally["not klk build's (--test, --lib)"]}, test without IR on both sides {tally["test: no IR on both sides, same exit"]}, klc timed out {tally["klc timed out"]}')
    if a.exe:
        print(f'  executables (--exe): byte-identical {tally["identical"]}, differ {tally["exe: differ"]}, klk failed '
              f'{tally["exe: klk failed"]}, klc failed {tally["identical (IR; klc build failed)"]}, both fail {tally["identical (IR; both builds fail)"]}; IR only (--checked) '
              f'{tally["identical (IR; --checked not built)"]}')
    for (p, o), what, x in bad[:a.max_show]:
        print('  ', os.path.relpath(p, REPO), ' '.join(o), what)
        if isinstance(x, list):
            for e in x:
                print('      ', str(e)[:300])
        else:
            print('      ', str(x)[:300])
    floor_bad = False
    if not a.files and a.every == 1 and a.guide:
        if ident < BUILD_FLOOR['identical']:
            floor_bad = True
            print(f'  BELOW THE FLOOR: byte-identical {ident} (at least {BUILD_FLOOR["identical"]}): BUILD_FLOOR')
        else:
            print(f'  floor: byte-identical {ident} >= {BUILD_FLOOR["identical"]}')
    if not a.keep:
        os.unlink(catcher)
        try:
            os.rmdir(tmp)
        except OSError:
            pass
    return 1 if bad or floor_bad else 0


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


# ---- the drop half (SH3b) ------------------------------------------------------

DROPS_PENDING = re.compile(r'^pending F(\d+) (\S+)$')
INPUTS = re.compile(r'^inputs F(\d+) gate (\w+) active (\w+) dynamic (\[.*?\]) dyn_exprs (\[.*?\]) nonstatic (\[.*?\]) r9 (\[.*?\]) f8_fn (\w+)$')


def drops(a):
    jobs = [(os.path.abspath(f), ['--target', 'x86_64-linux']) for f in a.files] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    jobs = jobs[::a.every]
    seeds = [None] + [int(x) for x in a.seeds.split(',') if x]
    tmp = a.keep or os.path.join(os.environ.get('TMPDIR', '/tmp'), f'stages-drops-{os.getpid()}')
    os.makedirs(tmp, exist_ok=True)

    def one(k):
        p, o = jobs[k]
        facts = collections.Counter()
        rc, bd, err = dump(a.klc, p, o, 'B')
        if rc != 0:
            return k, 'not reached', facts, []
        rcc, cd, _ = dump(a.klc, p, o, 'C')
        bt = bd.decode(errors='replace')
        ref_in = {int(m.group(1)): m.groups()[1:] for m in map(INPUTS.match, bt.split('\n')) if m}
        f = os.path.join(tmp, f'{k}.B')
        open(f, 'wb').write(bd)
        errs, outs = [], set()
        for s in seeds:
            cmd = [a.klk, 'stage', 'drops', '--from-dump', f, '--src-dir', os.path.dirname(p),
                   '--libdir', os.path.join(REPO, 'lib')] + ([] if s is None else ['--scramble', str(s)])
            try:
                r = subprocess.run(cmd, capture_output=True, timeout=300, preexec_fn=limit)
            except subprocess.TimeoutExpired:
                errs.append(f'seed {s}: klk timed out')
                break
            et = r.stderr.decode(errors='replace')
            if r.returncode != 0:
                errs.append(f'seed {s}: klk exit {r.returncode}: {et[-300:]}')
                break
            outs.add(r.stdout)
            pend, mine_in = {}, {}
            for ln in et.split('\n'):
                if not ln:
                    continue
                m = DROPS_PENDING.match(ln)
                if m:
                    pend[int(m.group(1))] = m.group(2)
                    if m.group(2) != 'sh5-graph-error':
                        # (Nothing else pends in the drops since SH5a1; the
                        # rest of the machinery went in SH6s-3.)
                        errs.append(f'F{m.group(1)} pending {m.group(2)}: only sh5-graph-error may be')
                    continue
                m = INPUTS.match(ln)
                if m:
                    mine_in[int(m.group(1))] = m.groups()[1:]
                    continue
                errs.append(f'seed {s}: stray stderr line {ln[:200]}')
            if s is None:
                # The builder's inputs (B's tail), per function: R1's
                # judgements.
                if rcc != 0 and not ref_in and mine_in:
                    # (own.rs's errors, SH5's: klc's builder never ran.)
                    facts['own.rs errors (no builder run at klc)'] += 1
                    mine_in = {}
                    pend = {}
                if set(mine_in) != set(ref_in):
                    errs.append(f'inputs lines for {sorted(set(mine_in) ^ set(ref_in))[:10]}')
                for fid in sorted(set(mine_in) & set(ref_in)):
                    if ref_in[fid] != mine_in[fid]:
                        errs.append(f'F{fid} inputs: klc {" ".join(ref_in[fid])} klk {" ".join(mine_in[fid])}')
                    else:
                        facts['inputs equal'] += 1
                for fid, why in pend.items():
                    if why == 'sh5-graph-error':
                        # (The SH5a1 built review's MAJOR 1: klk's graph
                        # has a builder's error, so klc's must too, and klc
                        # stops before hook C.)
                        if rcc == 0:
                            errs.append(f'F{fid} pending sh5-graph-error, but klc reaches C (its graph has no error)')
                        facts['pending ' + why] += 1
                if rcc != 0:
                    if b'\nhook C not reached\n' not in cd or not re.search(rb'^diagnostics \d+ errors [1-9]', cd, re.M):
                        errs.append(f'klc exit {rcc} at C without "hook C not reached" and errors')
                    if b'\nhook C not reached\n' in r.stdout:
                        # (Errors at B: klk stops there too.)
                        if r.stdout == cd:
                            facts['C not reached, equal'] += 1
                        else:
                            errs.append('C (not reached) differs: ' + str(first_diff(cd, r.stdout)))
                    else:
                        facts['C not reached: errors of own.rs or borrow.rs (SH5)'] += 1
                    continue
                if r.stdout == cd:
                    facts['dump equal'] += 1
                else:
                    errs.append('C differs: ' + str(first_diff(cd, r.stdout)))
        if len(outs) > 1:
            errs.append('the seeds print different dumps')
        if errs and a.keep:
            open(f + '.C', 'wb').write(cd)
        else:
            os.unlink(f)
        return k, ('differs' if errs else 'ok'), facts, errs

    tally, facts, bad = collections.Counter(), collections.Counter(), []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for k, what, fa, errs in ex.map(one, range(len(jobs))):
            tally[what] += 1
            facts.update(fa)
            if errs:
                bad.append((jobs[k], errs))
    if not a.keep:
        try:
            os.rmdir(tmp)
        except OSError:
            pass
    print(f'{len(jobs)} programs x targets, seeds {seeds}: ok {tally["ok"]}, differ {tally["differs"]}, B not reached {tally["not reached"]}')
    print('  ' + ', '.join(f'{k} {v}' for k, v in sorted(facts.items())))
    n = 0
    for (p, o), errs in bad:
        print('  ', os.path.relpath(p, REPO), ' '.join(o), f'({len(errs)})')
        for e in errs[:4]:
            print('      ', e[:400])
        n += 1
        if n >= a.max_show:
            break
    return 1 if bad else 0


# ---- SH3c: mono, hook C to hook D --------------------------------------------

# The messages SH3c's mono reports (the SH3 design's SH3D10 and Revision 1:
# the budget, the nesting depth, too large, the associated constants'
# (`const_panic` too, since SH3c-fix), the klc bugs, "can't work out a
# type", the zero warnings). Any other error klc pushes after hook C is a
# later step's refusal (SH5's LT2u, backstop, `unaccounted`,
# `recursive_views`, `mixed_in`, the view-adapter `collect`; SH4b's
# handlers and `box` checks).
SH3C_MSG = re.compile(r'would make an instance of|would make too many instances|is too large|out of range for|is defined through itself|has no value|^klc bug|can\'t work out a type|can be all zero while it is live|^the constant .* (divides by zero|index out of bounds)')


def mono_msg(x):
    """Is diagnostic entry `x` one mono pushes (SH3c's, and since SH4b2
    mono_dyn.rs `no_view_boxed`'s `a `box` can't keep`, which has no note;
    lt2u.rs's of the same words, an admitted instance's, notes where the
    instance is made: SH5's)?"""
    msg = entry_msg(x)[1]
    if SH3C_MSG.search(msg):
        return True
    return msg.startswith("a `box` can't keep") and 'is made here' not in x


def diag_entries(lines):
    """`diag` lines with their `  note`/`  help` lines, one string each."""
    out = []
    for ln in lines:
        if ln.startswith('diag '):
            out.append(ln)
        elif ln.startswith('  ') and out:
            out[-1] += '\n' + ln
    return out


def dump_diags(text):
    """A raw dump's diagnostics (its `diagnostics` section, in order)."""
    ls = text.split('\n')
    try:
        i = ls.index('diagnostics')
        j = ls.index('rendered', i)
    except ValueError:
        return []
    return diag_entries(ls[i + 1:j])


def entry_msg(e):
    m = re.match(r'diag \d+ \d+ (error|warning) (.*)', e.split('\n')[0])
    return (m.group(1), m.group(2)) if m else ('?', e)


# mono.rs's passes after `instantiate` that `klk stage mono` runs (SH5h-1,
# SELF_HOSTING_PLAN §47), in klc's order; klk prints each one's range of
# its list (`mono-pass NAME FROM TO`), as klc's `--sh5` dump does.
MONO_PASSES = ['recursive_views_inst', 'backstop', 'unaccounted', 'check_instances', 'mixed_inst']
MONO_RANGE = re.compile(r'^mono-pass (\S+) (\d+) (\d+)$')


# `unaccounted`'s refusal, which no program reaches (the backstop's default
# behind J, V-a, J-b, LT-S, LT2 and LT2u's routes, plan §38.37.16): pinned
# on a doctored C dump, tests/run/lt2_g09_any_ref_closure.kl's with J's
# verdicts emptied, so that no route takes `any`'s closure (the SH5h-1 built
# review's MINOR 3). klc's text (mono.rs `unaccounted`), as klk prints it.
ROUTES_PROG = 'tests/run/lt2_g09_any_ref_closure.kl'
ROUTES_WANT = '''diag 382 403 error not yet: `Iterator<iter.IntoIter<i64>>.any<*const:{closure@lt2_g09_any_ref_closure.kl:8:13}>` would get a plain view (`F = *const {closure@lt2_g09_any_ref_closure.kl:8:13}`) by a route klc doesn't check
  note - - an instance given a plain view must be checked as concrete code, or be in klc's audited set (plan §38.37.16)
  note 382 403 `iter.IntoIter<i64>.any<*const {closure@lt2_g09_any_ref_closure.kl:8:13}>` is made here, in `main`
mono-pass recursive_views_inst 0 0
mono-pass backstop 0 0
mono-pass unaccounted 0 1
mono-pass check_instances 1 1
mono-pass mixed_inst 1 1
'''


def routes_refuse(a, tmp):
    """Does `klk stage mono` refuse in `unaccounted`, with klc's text, where
    no route accounts for a plain view (ROUTES_PROG's C dump without J's
    verdicts)? Prints and returns False if not."""
    import sh5
    p = os.path.join(REPO, ROUTES_PROG)
    rc, cd, err, _ = sh5.run_dump(a.klc, p, ['--target', 'x86_64-linux'], 'C')
    if rc != 0:
        print(f'routes: klc dumps {ROUTES_PROG} at C with exit {rc}: {err[-200:]}')
        return False
    doc = re.sub(rb'^verdicts (call_only|result_only) \[.*\]$', rb'verdicts \1 []', cd, flags=re.M)
    if doc == cd:
        print(f'routes: {ROUTES_PROG}\'s C dump has no J verdicts to empty')
        return False
    f = os.path.join(tmp, 'routes.C')
    open(f, 'wb').write(doc)
    r = subprocess.run([a.klk, 'stage', 'mono', '--from-dump', f, '--src-dir', os.path.dirname(p), '--libdir', os.path.join(REPO, 'lib')],
                       capture_output=True, timeout=300, preexec_fn=limit)
    got = r.stderr.decode(errors='replace')
    if r.returncode != 0 or got != ROUTES_WANT:
        print(f'routes: klk stage mono on {ROUTES_PROG} without J\'s verdicts (exit {r.returncode}) doesn\'t refuse in unaccounted as klc would: ' + str(first_diff(ROUTES_WANT.encode(), got.encode())))
        return False
    print('routes: klk refuses an instance no route accounts for in unaccounted, as klc')
    return True


# Programs on which a self-check fails in klc's debug build too (target/debug/klc reports the
# same), by path: klc's latent bugs that the port finds faithfully, owned in
# SELF_HOSTING_PLAN §75.5. A known program must still fail with the message given (else it is
# reported, so that a fixed one leaves the list).
SELFCHECK_KNOWN = {}

# The traced checks (selfcheck.kl's `ran` names): the gate lists each with its count, 0 included.
SELFCHECK_TRACED = ['assert_recorded', 'assert_own_recorded.formed', 'assert_own_recorded.calls', 'elision_agrees',
                    'assert_routed', 'lower.unit', 'mono.shapes', 'mono.recheck', 'recheck_drops', 'holder_coverage',
                    'event_order', 'check_families', 'f2_step3', 'ld155']


def selfcheck(a):
    """SH6i: `klk --self-check` against `klk` on each job (see the usage)."""
    import sh5
    tools = os.path.join(os.path.dirname(a.klk), 'klc-tools')
    if not os.access(tools, os.X_OK):
        sys.exit(f'stages.py selfcheck: no klc-tools beside {a.klk} (klk/tools/build-tools.sh --out DIR)')
    jobs = [j for f in a.files for j in jobs_of(os.path.abspath(f), os.path.relpath(os.path.dirname(os.path.abspath(f)), REPO))] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    jobs = jobs[::a.every]
    if a.probes and not a.files:
        jobs += [(pp, po) for _, pp, po in sh5.probe_jobs(a.probes)]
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


def mono(a):
    import sh5
    # (Files at their targets, as `build`'s: a bare-metal-only probe too.)
    jobs = [j for f in a.files for j in jobs_of(os.path.abspath(f), os.path.relpath(os.path.dirname(os.path.abspath(f)), REPO))] if a.files else corpus(REPO)
    if a.guide and not a.files:
        jobs += guide(REPO, a.guide)
    jobs = jobs[::a.every]
    # (SH5h-1: the probe corpus too, every Nth, without the seeds.)
    probes = set()
    if a.probes and not a.files:
        for _, pp, po in sh5.probe_jobs(a.probes):
            probes.add(len(jobs))
            jobs.append((pp, po))
    seeds = [None] + [int(x) for x in a.seeds.split(',') if x]
    tmp = a.keep or os.path.join(os.environ.get('TMPDIR', '/tmp'), f'stages-mono-{os.getpid()}')
    os.makedirs(tmp, exist_ok=True)
    if not routes_refuse(a, tmp):
        return 2

    def one(k):
        p, o = jobs[k]
        facts = collections.Counter()
        # (With `--sh5`: the records at B the instance check reads, and
        # klk's D keeps the section in its tail, left out below. SH5h-1.)
        rc, cd, _, _ = sh5.run_dump(a.klc, p, o, 'C')
        if rc != 0:
            return k, 'not reached', facts, []
        # (klc's D dump with `--sh5` for its pass ranges, the section left
        # out of the comparison: SH5h-1.)
        rd, dd, _, _ = sh5.run_dump(a.klc, p, o, 'D')
        sec = sh5.Sh5(dd)
        dd = sh5.strip_sh5(dd)
        ct, dt = cd.decode(errors='replace'), dd.decode(errors='replace')
        f = os.path.join(tmp, f'{k}.C')
        open(f, 'wb').write(cd)
        # (SH5d: the instance check's seed, the whole program's xpart and
        # flowing sets, klc's `final xpart` line at B: klk build seeds it
        # with its own, which the own form compares.)
        xpart = []
        _, bd_, _, _ = sh5.run_dump(a.klc, p, o, 'B')
        fx = re.findall(rb'^final xpart (.*)$', bd_, re.M)
        if fx:
            xpart = ['--xpart', fx[0].decode(errors='replace')]
        errs, outs, errouts, unsound = [], set(), set(), []
        for s in (seeds if k not in probes else [None]):
            cmd = [a.klk, 'stage', 'mono', '--from-dump', f, '--src-dir', os.path.dirname(p),
                   '--libdir', os.path.join(REPO, 'lib')] + xpart + ([] if s is None else ['--scramble', str(s)])
            try:
                r = subprocess.run(cmd, capture_output=True, timeout=300, preexec_fn=limit)
            except subprocess.TimeoutExpired:
                errs.append(f'seed {s}: klk timed out')
                break
            et = r.stderr.decode(errors='replace')
            if r.returncode != 0:
                errs.append(f'seed {s}: klk exit {r.returncode}: {et[-300:]}')
                break
            outs.add(r.stdout)
            # (A checked klk's leak line counts allocations, which differ
            # by seed.)
            errouts.add(re.sub(rb'^leak check: 0 allocations outstanding .*$', b'leak check', r.stderr, flags=re.M))
            if s is not None:
                continue
            dl, kr = [], {}
            for ln in et.split('\n'):
                if not ln:
                    continue
                if MONO_RANGE.match(ln):
                    m = MONO_RANGE.match(ln)
                    kr[m.group(1)] = (int(m.group(2)), int(m.group(3)))
                elif ln.startswith('pending'):
                    # (Nothing pends since SH6s-3; `pending-pass
                    # check_instances` is the instance check not run, which
                    # only a run without `--xpart` gives.)
                    errs.append(f'{ln[:200]}: nothing pends in mono')
                elif ln.startswith('leak check: 0 allocations outstanding'):
                    facts['leak check clean'] += 1
                elif ln.startswith('diag ') or ln.startswith('  '):
                    dl.append(ln)
                else:
                    errs.append(f'stray stderr line {ln[:200]}')
            mine = diag_entries(dl)
            # klc's diagnostics after hook C (to hook D, or to the end),
            # each with its pass (its `--sh5` ranges): mono.rs's, `mono` and
            # the LT2 and LT2u passes, and those of `late` that mono.kl runs
            # too, are klk's to give (SH5h-1: nothing is masked).
            n_c = int(re.search(r'^at-hook diagnostics (\d+)$', ct, re.M).group(1))
            allk = dump_diags(dt)
            m = re.search(r'^at-hook diagnostics (\d+)$', dt, re.M) if rd == 0 else None
            ref = allk[n_c:int(m.group(1))] if m else allk[n_c:]
            labs = [sec.pass_of(n_c + i) for i in range(len(ref))]
            for i, lb in enumerate(labs):
                if lb not in ['mono', 'late'] + MONO_PASSES:
                    errs.append(f'klc diagnostic {n_c + i} in pass {lb}, not mono\'s')
            later = [x for x, lb in zip(ref, labs) if lb == 'late' and entry_msg(x)[0] == 'error' and not mono_msg(x)]
            if len(kr) != len(MONO_PASSES):
                errs.append(f'klk prints {len(kr)} of mono\'s {len(MONO_PASSES)} pass ranges')
            # klc's ranges, as klk's indexes (from hook C): klk's must be
            # the same. (The review's NIT 2.)
            cr = {lab: (fr - n_c, (to if to is not None else n_c + len(ref)) - n_c) for lab, fr, to in sec.passes if lab in MONO_PASSES}
            for name in MONO_PASSES:
                if name not in kr or name not in cr:
                    continue
                if kr[name] != cr[name]:
                    errs.append(f'pass {name}: klc\'s range {cr[name]}, klk\'s {kr[name]}')
            if later:
                # (A later step's refusal: klk's own messages are the
                # SH3c ones klc pushed before it, and nothing more is
                # compared: klc stopped.)
                want = [x for x in ref if x not in later]
                # (What klc runs after the instances, and so never reaches
                # here: KF1's sizes, the lost types, the zero warnings.)
                mine = [x for x in mine if not re.match(r'(type .* is too large|klc can\'t work out a type|this .* can be all zero)', entry_msg(x)[1])]
                if mine != want:
                    errs.append(f'diagnostics (later refusal): klc {want[:2]} klk {mine[:2]}')
                facts['refused by a later step'] += 1
                continue
            if mine != ref:
                lack = [x for x in ref if entry_msg(x)[0] == 'error' and x not in mine]
                if lack:
                    unsound.append(f'klc\'s error {lack[0][:160]!r} is missing in klk\'s')
                errs.append(f'diagnostics: klc {ref[:2]} klk {mine[:2]}')
            elif ref:
                facts['diagnostics equal (some)'] += 1
                for lb in sorted(set(labs)):
                    facts[f'diagnostics equal, in {lb}'] += 1
            mt = sh5.strip_sh5(r.stdout).decode(errors='replace')
            if re.search(r'^own_instances \[\d', dt, re.M):
                facts['own_instances compared (LT2u)'] += 1
            if dt == mt:
                facts['D equal' if rd == 0 else 'D not reached, equal'] += 1
            else:
                errs.append('D differs: ' + str(first_diff(dt.encode(), mt.encode())))
        if len(outs) > 1 or len(errouts) > 1:
            errs.append('the seeds print different dumps')
        if errs and a.keep:
            open(f[:-2] + '.D', 'wb').write(dd)
        else:
            os.unlink(f)
        return k, ('differs' if errs or unsound else 'ok'), facts, errs + ['UNSOUND ' + u for u in unsound]

    tally, facts, bad, n_unsound = collections.Counter(), collections.Counter(), [], 0
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for k, what, fa, errs in ex.map(one, range(len(jobs))):
            tally[what] += 1
            facts.update(fa)
            n_unsound += sum(1 for e in errs if e.startswith('UNSOUND '))
            if errs:
                bad.append((jobs[k], errs))
    if not a.keep:
        try:
            os.rmdir(tmp)
        except OSError:
            pass
    print(f'{len(jobs)} programs x targets ({len(probes)} probes, without seeds), seeds {seeds}: ok {tally["ok"]}, differ {tally["differs"]}, C not reached {tally["not reached"]}, UNSOUND {n_unsound}')
    print('  ' + ', '.join(f'{k} {v}' for k, v in sorted(facts.items())))
    n = 0
    for (p, o), errs in bad:
        print('  ', os.path.relpath(p, REPO), ' '.join(o), f'({len(errs)})')
        for e in errs[:4]:
            print('      ', e[:400])
        n += 1
        if n >= a.max_show:
            break
    return 4 if n_unsound else (1 if bad else 0)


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


NAME = re.compile(r'([%@])("(?:[^"\\]|\\.)*"|[-a-zA-Z$._][-a-zA-Z$._0-9]*)')
CSTR = re.compile(r'c"[^"]*"')
DEF_SYM = re.compile(r'^define [^@]*(@(?:"(?:[^"\\]|\\.)*"|[-a-zA-Z$._][-a-zA-Z$._0-9]*))\(')
DECL_SYM = re.compile(r'^declare [^@]*(@(?:"(?:[^"\\]|\\.)*"|[-a-zA-Z$._][-a-zA-Z$._0-9]*))\(')
GLOB_SYM = re.compile(r'^(@(?:"(?:[^"\\]|\\.)*"|[-a-zA-Z$._][-a-zA-Z$._0-9]*)) =')
NUM_TOK = re.compile(r'@kl\.(?!sink\b)([a-z_]+)\.(\d+)\b')


def subseq(xs, ys):
    """Is xs a subsequence of ys?"""
    it = iter(ys)
    return all(any(x == y for y in it) for x in xs)


def check_ir(ref, mine, strict=False):
    """klk's IR (`mine`) against klc's (`ref`), as `ir`'s docstring says;
    `strict` (`lower`'s: nothing pends since SH4b2) adds byte identity, the
    helpers' numbers as klc's, and every klc define in klk's IR too. Gives
    (errors, facts)."""
    errs = []
    TA, GA, FA, DA, OA = split_ir(ref)
    TB, GB, FB, DB, OB = split_ir(mine)
    resa, resb = resolver(GA), resolver(GB)
    mask = lambda t: NUMBERED.sub(r'@\1.#', t)
    helper_a = [bool(HELPER_DEF.match(mask(x))) for x in FA]
    facts = {'identical': ref == mine, 'helper_map': 'identity'}
    # Byte identity, strict.
    if strict and ref != mine:
        a, b = ref.split('\n'), mine.split('\n')
        k = next((i for i in range(min(len(a), len(b))) if a[i] != b[i]), min(len(a), len(b)))
        errs.append(f'not byte-identical: line {k + 1}: klc {a[k][:150] if k < len(a) else "<end>"!r} klk {b[k][:150] if k < len(b) else "<end>"!r}')
    # Types: each of klk's equal to klc's, and in klc's order.
    for t, v in TB.items():
        if t not in TA:
            errs.append(f'type {t} not in klc\'s IR')
        elif TA[t] != v:
            errs.append(f'type {t}: klc {TA[t]} klk {v}')
    if not subseq(list(TB), list(TA)):
        errs.append('type definitions not in klc\'s order')
    head = lambda o: [x for x in o if x.startswith(('target ', 'source_filename'))]
    if head(OA) != head(OB):
        errs.append(f'header: klc {head(OA)} klk {head(OB)}')
    attrs = lambda o: collections.Counter(x for x in o if x.startswith('attributes '))
    for x in attrs(OB) - attrs(OA):
        errs.append(f'attribute group not in klc\'s IR: {x}')
    # Functions and globals (constants resolved): klk's, helper numbers
    # masked, a sub-multiset of klc's and in its order.
    ma = [mask(resa(x)) for x in FA]
    mb = [mask(resb(x)) for x in FB]
    for x in collections.Counter(mb) - collections.Counter(ma):
        errs.append(f'function not in klc\'s IR: {x[:300]}')
    if not subseq(mb, ma):
        errs.append('functions not in klc\'s order')
    ga = [mask(resa(x)) for x in GA if not CONST.match(x)]
    gb = [mask(resb(x)) for x in GB if not CONST.match(x)]
    for x in collections.Counter(gb) - collections.Counter(ga):
        errs.append(f'global not in klc\'s IR: {x[:300]}')
    if not subseq(gb, ga):
        errs.append('globals not in klc\'s order')
    for x in collections.Counter(DB) - collections.Counter(DA):
        errs.append(f'declaration not in klc\'s IR: {x[:300]}')
    if not subseq(DB, DA):
        errs.append('declarations not in klc\'s order')
    # The helpers' numbers: klk's map to klc's one to one, over each of
    # klk's functions and globals and its counterpart (the same text,
    # masked).
    by_mask = collections.defaultdict(list)
    for x, m in zip(FA, ma):
        by_mask[m].append(resa(x))
    for x, m in zip([g for g in GA if not CONST.match(g)], ga):
        by_mask[m].append(resa(x))
    fwd, back, bad_map = {}, {}, set()
    for x in [resb(f) for f in FB] + [resb(g) for g in GB if not CONST.match(g)]:
        cands = by_mask.get(mask(x))
        if not cands:
            continue
        # (The same masked text: the same helpers' kinds in the same order.
        # Of several candidates, one that agrees with the map so far.)
        tb = NUM_TOK.findall(x)
        best = None
        for c in cands:
            pairs = list(zip(tb, NUM_TOK.findall(c)))
            if all(fwd.get(u, v) == v and back.get(v, u) == u for u, v in pairs):
                best = pairs
                break
            if best is None:
                best = pairs
        for u, v in best or []:
            if fwd.get(u, v) != v or back.get(v, u) != u:
                bad_map.add(f'@kl.{u[0]}.{u[1]}')
            fwd.setdefault(u, v)
            back.setdefault(v, u)
    for h in sorted(bad_map):
        errs.append(f'helper {h} stands for two of klc\'s (or two of klk\'s for one): a wrong helper')
    if any(u != v for u, v in fwd.items()):
        facts['helper_map'] = 'mapped'
        if strict:
            u, v = next((u, v) for u, v in fwd.items() if u != v)
            errs.append(f'helper numbers differ: klk @kl.{u[0]}.{u[1]} is klc\'s @kl.{v[0]}.{v[1]}')
    # Referential completeness: what klk's IR uses, it defines or declares.
    defined = set()
    for f in FB:
        m = DEF_SYM.match(f)
        if m:
            defined.add(m.group(1))
    for d in DB:
        m = DECL_SYM.match(d)
        if m:
            defined.add(m.group(1))
    for g in GB:
        m = GLOB_SYM.match(g)
        if m:
            defined.add(m.group(1))
    # (Names scanned left to right: a quoted name's text, `{closure@f.kl}`,
    # is part of it; strings `c"..."` aside.)
    body = CSTR.sub('c""', '\n'.join(FB + GB))
    names = NAME.findall(body)
    used = set('@' + n for k, n in names if k == '@')
    if not strict:
        # (What klc defines may be what klk left out.)
        defined |= set(DEF_SYM.match(f).group(1) for f in FA if DEF_SYM.match(f))
    for u in sorted(used - defined):
        errs.append(f'klk uses {u} but doesn\'t define or declare it')
    for u in sorted(set('%' + n for k, n in names if k == '%') & (set(TA) - set(TB))):
        errs.append(f'klk uses type {u} but doesn\'t define it')
    adefs = set(re.findall(r'^attributes (#\d+)', mine, re.M))
    for u in sorted(set(re.findall(r'\) (#\d+)', '\n'.join(FB + DB))) - adefs):
        errs.append(f'klk uses attribute group {u} but doesn\'t define it')
    # Globals' completeness (the SH3d1 fix check's MINOR A): a global of
    # klc's that klk lacks is used, and only by functions and globals klk
    # lacks too. One nothing uses is a root (`@llvm.global_ctors`,
    # `@llvm.used`), which klk must write.
    def to_b(sym):
        return NUM_TOK.sub(lambda m: '@kl.%s.%s' % back.get((m.group(1), m.group(2)), (m.group(1), m.group(2))), sym)

    def to_b_strict(sym):
        # (A helper number klk's IR never maps stands for none of klk's.)
        return NUM_TOK.sub(lambda m: '@kl.%s.%s' % back[(m.group(1), m.group(2))] if (m.group(1), m.group(2)) in back else '@kl.?', sym)
    have_b = set(m.group(1) for m in map(DEF_SYM.match, FB) if m) | set(m.group(1) for m in map(GLOB_SYM.match, GB) if m)
    users = []
    for x in FA + [g for g in GA if not CONST.match(g)]:
        m = DEF_SYM.match(x) or GLOB_SYM.match(x)
        own = m.group(1) if m else None
        users.append((own, set('@' + n for k, n in NAME.findall(CSTR.sub('c""', x)) if k == '@') - {own}))
    for g in GA:
        if CONST.match(g):
            continue
        sm = GLOB_SYM.match(g).group(1)
        if to_b(sm) in have_b:
            continue
        by = [own for own, u in users if sm in u]
        if not by:
            errs.append(f'klc\'s global {sm} is a root (nothing uses it), and klk doesn\'t write it')
            continue
        kept = [own for own in by if own is None or to_b(own) in have_b]
        if kept:
            errs.append(f'klc\'s global {sm} is missing, but klk has {kept[0]}, which uses it')
    if not strict:
        return errs, facts
    # Every klc define klk lacks: a helper used only by what klk lacks too.
    for f, h in zip(FA, helper_a):
        sm = DEF_SYM.match(f).group(1)
        if h:
            if to_b_strict(sm) in have_b:
                continue
            kept = [own for own, u in users if sm in u and (own is None or to_b_strict(own) in have_b)]
            if kept:
                errs.append(f'klc\'s helper {sm} is missing, but klk has {kept[0]}, which uses it')
            continue
        if sm not in defined:
            errs.append(f'klc defines {sm}, klk doesn\'t')
    return errs, facts


def ir(a):
    ta, tb = open(a.a).read(), open(a.b).read()
    if a.identity:
        same = ta == tb
        print('identical' if same else 'differ')
        return 0 if same else 1
    errs, facts = check_ir(ta, tb)
    print(f'{len(errs)} differences; helper numbers {facts["helper_map"]}')
    for e in errs[:50]:
        print('  ', e)
    return 1 if errs else 0


def test(a):
    """`klk test` against `klc test` (SH3e2): each program with a `test fn`
    (the corpus and lib/), on x86_64-linux and, where its `// targets:`
    allow, klausscpu-none on the emulator: the same lines and exit status
    (klk's exit 3, a pend before SH5h-3, differs like any other exit).
    Both run with `--timeout` (short, so that spinning tests end fast)."""
    if subprocess.run([sys.executable, os.path.join(REPO, 'klk/tools/libpin.py'), '--check']).returncode != 0:
        sys.exit(2)
    if not trust_gone(a.klk) or not stack_given_back(a.klk):
        sys.exit(2)
    files = [os.path.abspath(f) for f in a.files]
    if not files:
        for d in DIRS + ['tests/libtests', 'lib']:
            for root, _, names in os.walk(os.path.join(REPO, d)):
                if d == 'lib' and root != os.path.join(REPO, 'lib'):
                    continue
                for n in sorted(names):
                    q = os.path.join(root, n)
                    if n.endswith('.kl') and re.search(r'^\s*(pub )?test fn', open(q, errors='replace').read(), re.M):
                        files.append(q)
        files = sorted(set(files))
    jobs = []
    for p in files:
        txt = open(p, errors='replace').read()
        m = re.search(r'^// targets:(.*)$', txt, re.M)
        tg = m.group(1).split() if m else ['x86', 'linux', 'baremetal']
        fl = [f for mm in re.finditer(r'^// flags:(.*)$', txt, re.M) for f in mm.group(1).split() if f == '--leak-check']
        extra = [mm.group(1).strip() for mm in re.finditer(r'^// c:(.*)$', txt, re.M)]
        if 'x86' in tg:
            jobs.append((p, ['--target', 'x86_64-linux'] + fl + extra))
        if 'baremetal' in tg and not a.no_bare:
            jobs.append((p, ['--target', 'klausscpu-none'] + fl + extra))

    def one(job):
        p, o = job
        cwd, f = os.path.dirname(p), os.path.basename(p)
        t = ['--timeout', str(a.timeout)]
        r = subprocess.run([a.klc, 'test', f] + o + t, cwd=cwd, capture_output=True, timeout=900, preexec_fn=limit)
        q = subprocess.run([a.klk, 'test', '--pinned', '--libdir', os.path.join(REPO, 'lib'), f] + o + t, cwd=cwd, capture_output=True, timeout=900,
                           preexec_fn=limit)
        if r.returncode == q.returncode and r.stdout == q.stdout:
            return 'same', None
        return 'differ', (f'klc {r.returncode}:\n' + r.stdout.decode(errors='replace')[-1500:] + r.stderr.decode(errors='replace')[-500:]
                          + f'\nklk {q.returncode}:\n' + q.stdout.decode(errors='replace')[-1500:] + q.stderr.decode(errors='replace')[-500:])

    tally, bad = collections.Counter(), []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for job, (what, info) in zip(jobs, ex.map(one, jobs)):
            tally[what] += 1
            if what == 'differ':
                bad.append((job, info))
    print(f'{len(jobs)} test programs x targets: the same {tally["same"]}, differ {tally["differ"]}')
    for (p, o), info in bad[:a.max_show]:
        print(f'   {os.path.relpath(p, REPO)} {" ".join(o)}\n' + '\n'.join('       ' + l for l in info.splitlines()))
    return 1 if bad else 0


# The corpus dump sample's known differences (SH4-2's built review, MINOR
# 4; plan §33): a record klk's `--dump-at` prints otherwise than klc's
# `dump-hir --raw --at`, by its line's first word, with its owner. None
# reaches the IR (every such program's IR is identical); each is a
# budget, borrow or diagnostic record.
# (Empty since SH2d3: `may_grow`, `index_calls`, `proj_stops` and
# `lost_at` are the bridge's now.)
DUMP_KNOWN = {}

# Known differences of one program at one hook, by record (the line's
# first word), with the owner: mono's call ids and own instances, which
# main's klk shares (plan §38). A program's other records stay gated.
MONO_IDS = "mono's call id for a user iterator's `next` in a `for`: main's klk too (plan §38)"
DUMP_KNOWN_AT = {
    ('D', 'tests/run/lt2_c14_user_sum.kl'): {k: MONO_IDS for k in ('', 'admitted', 'last_call_id', 'own_instances')},
    ('D', 'klk/tools/stage-edge/sh3e2_assoc_fnref_view.kl'): {'own_instances': "mono's own instances: main's klk too (plan §38)"},
}


def dump_cut(t, klc):
    """fixedpoint.sh's cut: klc's tail (from `diagnostics`) and borrow.rs's
    `inputs F` lines held out."""
    ls = t.split('\n')
    if klc and 'diagnostics' in ls:
        ls = ls[:ls.index('diagnostics')]
    return [l for l in ls if l and not l.startswith('inputs F')]


def dumps(a):
    """A corpus sample of fixedpoint.sh's `--dumps` (SH4-2's built review,
    MINOR 4): klk's `build --dump-at AT` against klc's `dump-hir --raw --at
    AT` at x86_64-linux, with fixedpoint's cut, on each program both dump
    and klc reports no error by the hook.
    The differing records are counted by their first word, against
    DUMP_KNOWN (every program) and DUMP_KNOWN_AT (one program at one hook);
    a record in neither is NEW (a divergence to classify and own, as SH4-2
    did j_ctx's). Exit 1 on a NEW record or a timeout, else 0 (SH2d3's
    built review, MINOR 2: it exited 0 on a difference)."""
    jobs = [j for f in a.files for j in jobs_of(os.path.abspath(f), os.path.relpath(os.path.dirname(os.path.abspath(f)), REPO))] if a.files else corpus(REPO)
    jobs = [(p, o) for p, o in jobs if 'x86_64-linux' in o and '--test' not in o]
    seen, js = set(), []
    for p, o in jobs:
        if p not in seen:
            seen.add(p)
            js.append((p, o))
    js = js[::a.every]

    def one(job):
        p, o = job
        cwd = os.path.dirname(p)
        try:
            r = subprocess.run([a.klc, 'dump-hir', '--raw', '--at', a.at, os.path.basename(p)] + o, cwd=cwd, capture_output=True, timeout=300, preexec_fn=limit)
            q = subprocess.run([a.klk, 'build', '--pinned', '--libdir', os.path.join(REPO, 'lib'), '--dump-at', a.at, '-o', '-'] + o + [os.path.basename(p)],
                               cwd=cwd, capture_output=True, timeout=300, preexec_fn=limit)
        except subprocess.TimeoutExpired:
            return 'timed out', None
        if r.returncode != 0:
            return 'not both', None
        # (klc's errors by the hook: a program klc refuses, which the fail
        # form judges; this form compares the dumps of programs klc takes.)
        if not re.search(rb'^at-hook diagnostics 0$', r.stdout, re.M):
            return 'klc refuses', None
        if q.returncode != 0:
            # (klc dumps with no error by the hook, so klk must too: any
            # klk exit but 0 here is WRONG; it was 'not both dumped' before
            # SH5h-3, the review's MINOR 2.)
            return 'klk refuses where klc dumps', q.stderr.decode(errors='replace')[-300:]
        x, y = dump_cut(r.stdout.decode(errors='replace'), True), dump_cut(q.stdout.decode(errors='replace'), False)
        if x == y:
            return 'same', None
        xs, ys = collections.Counter(x), collections.Counter(y)
        return 'differ', sorted(set(l.split(' ', 1)[0] for l in list((xs - ys).elements()) + list((ys - xs).elements())))

    tally, kinds, new, known_hit, wrong = collections.Counter(), collections.Counter(), [], [], []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for (p, o), (what, ks) in zip(js, ex.map(one, js)):
            tally[what] += 1
            rel = os.path.relpath(p, REPO)
            if what == 'klk refuses where klc dumps':
                wrong.append((rel, ks))
                continue
            for k in ks or []:
                kinds[k] += 1
                if k in DUMP_KNOWN_AT.get((a.at, rel), {}):
                    known_hit.append((rel, k))
                elif k not in DUMP_KNOWN:
                    new.append((rel, k))
    print(f'{len(js)} programs at x86_64-linux, dumps at {a.at}: the same {tally["same"]}, differ {tally["differ"]}, '
          f'klc refuses by the hook {tally["klc refuses"]}, klc exits non-zero {tally["not both"]}, klk refuses where klc dumps {tally["klk refuses where klc dumps"]} (WRONG), '
          f'timed out {tally["timed out"]}')
    for k, v in kinds.most_common():
        print(f'  {k}: {v} programs, ' + (f'known: {DUMP_KNOWN[k]}' if k in DUMP_KNOWN else 'see below'))
    for rel, k in known_hit:
        print(f'  known at {rel}: {k!r}: {DUMP_KNOWN_AT[(a.at, rel)][k]}')
    for p, k in new[:a.max_show]:
        print(f'   NEW {k}: {p}')
    for p, e in wrong[:a.max_show]:
        print(f'   WRONG (klk refuses where klc dumps): {p}: {e!r}')
    bad = len(new) + tally['timed out'] + len(wrong)
    print(f'dumps at {a.at}: ' + (f'FAIL ({len(new)} new records, {len(wrong)} klk refusals where klc dumps, {tally["timed out"]} timed out)' if bad else 'pass'))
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
            'badklk': head + 'for a in "$@"; do [ "$a" = --dump-at ] && { echo "error: internal error in klk: bridge fake (please report this)" >&2; exit 70; }; done\n'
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


# ---- the refusal gate (`fail`) ------------------------------------------------

FAIL_PROBES = 'klk/tools/fail-probes'
FAIL_BASELINE = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'fail_baseline.txt')


def fail_jobs(files):
    """tests/fail and the review probes (or FILEs), each at its own
    targets: unlike `corpus`, which builds tests/fail at x86 only."""
    if files:
        return [j for f in files for j in jobs_of(os.path.abspath(f), 'own')]
    out = []
    for d in ('tests/fail', FAIL_PROBES):
        root = os.path.join(REPO, d)
        for e in sorted(os.listdir(root)):
            q = os.path.join(root, e)
            if os.path.isdir(q):
                if os.path.exists(os.path.join(q, 'main.kl')):
                    out += jobs_of(os.path.join(q, 'main.kl'), 'own')
            elif e.endswith('.kl'):
                out += jobs_of(q, 'own')
    return out


def fail_key(p, o):
    return os.path.relpath(p, REPO) + '|' + ' '.join(o)


def read_fail_baseline(path):
    """{key: (kind, reason)} from `KIND KEY  # REASON` lines."""
    out = {}
    if not os.path.exists(path):
        return out
    for ln in open(path):
        ln = ln.rstrip('\n')
        if not ln or ln.startswith('#'):
            continue
        body, _, why = ln.partition('  # ')
        kind, _, key = body.partition(' ')
        out[key] = (kind, why)
    return out


def first_error(err):
    for ln in err.split('\n'):
        m = re.match(r'^\S+:\d+:\d+: (error|warning): (.*)$', ln)
        if m:
            return m.group(2)[:120]
    return err.strip().split('\n')[0][:120] if err.strip() else ''


def fail(a):
    if subprocess.run([sys.executable, os.path.join(REPO, 'klk/tools/libpin.py'), '--check']).returncode != 0:
        sys.exit(2)
    if not pin_refuses(a.klk) or not trust_gone(a.klk):
        sys.exit(2)
    jobs = fail_jobs(a.files)

    def one(j):
        p, o = j
        cwd = os.path.dirname(p)
        try:
            r = subprocess.run([a.klc, 'build', os.path.basename(p), '--emit-ll', '-o', '/dev/null'] + o, cwd=cwd,
                               capture_output=True, timeout=300, preexec_fn=limit)
        except subprocess.TimeoutExpired:
            return j, 'bad', 'klc timed out', ''
        try:
            q = subprocess.run([a.klk, 'build', '--pinned', '--libdir', os.path.join(REPO, 'lib'), '--emit-ll', '-o', '/dev/null'] + o
                               + [os.path.basename(p)], cwd=cwd, capture_output=True, timeout=600, preexec_fn=limit)
        except subprocess.TimeoutExpired:
            return j, 'bad', 'klk timed out', ''
        ce, ke = r.stderr.decode(errors='replace'), q.stderr.decode(errors='replace')
        c, k = r.returncode, q.returncode
        # (`// klk-stderr: TEXT`: what klk must print, where its exit
        # alone can't tell.)
        for want in re.findall(r'^// klk-stderr: (.*)$', open(p, errors='replace').read(), re.M):
            if want not in ke:
                return j, 'bad', f'klk\'s stderr has no "{want}"', ke
        # (SH5h-3: `klk build` runs every check klc runs, so klc refusing
        # where klk builds is UNSOUND, and a klk exit 3 (a pend until
        # SH5h-3; klk build has no exit 3 since SH6s-3) is WRONG; neither
        # is ever a baseline entry.)
        if k == 3:
            return j, 'bad', f'klk exit 3 (klk build never exits 3 since SH6s-3); klc exit {c}', ke
        if c == 1 and k == 0:
            return j, 'bad', f'UNSOUND: klc refuses, klk builds: {first_error(ce)}', ke
        if c != k or c not in (0, 1):
            return j, f'exit:{c}/{k}', ke.strip().split('\n')[-1][:200] if ke.strip() else '', first_error(ce)
        if r.stderr != q.stderr:
            diff = [ln for ln in difflib_lines(ce, ke)][:12]
            # (klk's stderr's digest: an entry whose stderr changes, its
            # exits the same, is new.)
            return j, 'stderr@' + hashlib.sha256(q.stderr).hexdigest()[:12], '\n'.join(diff), stderr_why(ce, ke)
        return j, 'same', '', ''

    base = read_fail_baseline(a.baseline)
    tally = collections.Counter()
    seen = {}
    bad = []
    new = []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for (p, o), kind, info, why in ex.map(one, jobs):
            key = fail_key(p, o)
            tally[kind.split('@')[0]] += 1
            if kind == 'bad':
                bad.append((key, info))
            elif kind != 'same':
                seen[key] = (kind, why)
                if base.get(key, ('',))[0] != kind:
                    new.append((key, kind, info, why))
    keys = set(fail_key(*j) for j in jobs)
    gone = sorted(k for k, (kind, _) in base.items() if seen.get(k, ('',))[0] != kind and k in keys)
    other = sum(v for kk, v in tally.items() if kk.startswith('exit:'))
    print(f'{len(jobs)} jobs (tests/fail and {FAIL_PROBES}, each at its targets): the same {tally["same"]}; '
          f'stderr differs {tally["stderr"]}, other exits {other}; wrong {len(bad)} (UNSOUND or klk exit 3 among them since SH5h-3)')
    print(f'  against the baseline ({len(base)} entries): {len(new)} new, {len(gone)} no longer seen')
    for key, info in bad[:a.max_show]:
        print(f'   WRONG {key}: ' + info.split('\n')[0][:200])
        for ln in info.split('\n')[1:8]:
            print('       ' + ln[:200])
    for key, kind, info, why in new[:a.max_show]:
        print(f'   NEW {kind} {key}  # {why}')
        for ln in info.split('\n')[:12] if kind.startswith('stderr') else []:
            print('       ' + ln[:200])
    for key in gone[:a.max_show]:
        print(f'   no longer {base[key][0]}: {key}')
    # (A full sweep fails on them, so the file never lists what is fixed;
    # a sweep of FILEs only reports them.)
    stale = bool(gone) and not a.files and not a.write_baseline
    if stale:
        print(f'  {len(gone)} entries are no longer seen: remove them (`stages.py fail --write-baseline`, then check the diff)')
    if a.write_baseline:
        keep = {k: (kind, base[k][1] if k in base and base[k][0].split('@')[0] == kind.split('@')[0] and base[k][1] else why) for k, (kind, why) in seen.items()}
        with open(a.baseline, 'w') as fh:
            fh.write(FAIL_BASELINE_HEAD)
            for k in sorted(keep, key=lambda k: (keep[k][0], k)):
                fh.write(f'{keep[k][0]} {k}  # {keep[k][1]}\n')
        print(f'  baseline written: {a.baseline}: {len(keep)} entries')
        return 1 if bad else 0
    return 1 if bad or new or stale else 0


def stderr_why(ce, ke):
    """A short reason for two stderrs that differ: the diagnostics klc
    has and klk lacks (or the other way), else the first line that
    differs."""
    head = re.compile(r'^\S+:\d+:\d+: (error|warning): ')
    a = [ln for ln in ce.split('\n') if head.match(ln)]
    b = [ln for ln in ke.split('\n') if head.match(ln)]
    lack = [ln for ln in a if ln not in b]
    more = [ln for ln in b if ln not in a]
    if lack and not more:
        return f'klk lacks {len(lack)} of klc\'s: ' + head.sub(r'\1: ', lack[0])[:110]
    if more and not lack:
        return f'klk has {len(more)} more: ' + head.sub(r'\1: ', more[0])[:110]
    if lack:
        return f'klk lacks {len(lack)}, has {len(more)} others: ' + head.sub(r'\1: ', lack[0])[:100]
    if a != b:
        return 'the same diagnostics in another order'
    for x, y in zip(ce.split('\n'), ke.split('\n')):
        if x != y:
            return 'a line differs: ' + x.strip()[:110]
    return 'the lengths differ'


def difflib_lines(x, y):
    import difflib
    return [ln.rstrip('\n') for ln in difflib.unified_diff(x.splitlines(), y.splitlines(), 'klc', 'klk', n=0, lineterm='')][2:]


FAIL_BASELINE_HEAD = """\
# The refusal gate's ratchet (klk/tools/stages.py fail; the SH4b4/5 built
# review's MAJOR 1): `KIND PATH|OPTIONS  # REASON`, the jobs where klk
# differs from klc today. KIND: `stderr@D` (both exit alike, other bytes;
# D the first 12 hex digits of the SHA-256 of klk's stderr) or `exit:C/K`
# (any other pair of exits but those below). klc refusing where klk builds
# (UNSOUND) and a klk exit 3 (WRONG) can't be entries since SH5h-3 (the old
# kinds `builds` and `pends`). A job of a kind not listed here for
# it fails the gate, and so, in a full sweep, does an entry not seen. Rewritten by
# `stages.py fail --write-baseline` (the reasons of kept entries kept).
"""


# A program whose closures, handler and `every` blocks are read after their
# functions are checked: at KLK_EXPR_SHIFT=4 its chunks go (SHM1's review:
# its 80k-expression sandwich caught a dropped `kept`).
CHUNKS_PROBE = 'tests/run/closures_every.kl'


def chunks(a):
    """SHM1's stress gate (see the module doc): the forms at the real chunk
    size and at 2^shift must print the same."""
    env = dict(os.environ, KLK_PHASES='1', KLK_EXPR_SHIFT=str(a.shift))
    r = subprocess.run([a.klk, 'build', '--pinned', '--emit-ll', '--target', 'x86_64-linux', CHUNKS_PROBE, '-o', '/dev/null'],
                       cwd=REPO, capture_output=True, text=True, timeout=300, preexec_fn=limit, env=env)
    note = next((ln for ln in r.stderr.splitlines() if ln.startswith('exprs: ')), '')
    m = re.search(r'; chunks gone (\d+) of ', note)
    print(f'{CHUNKS_PROBE} at KLK_EXPR_SHIFT={a.shift}: exit {r.returncode}, {note or "no exprs: line"}', flush=True)
    if r.returncode != 0 or not m or int(m.group(1)) == 0 or f'in chunks of {1 << a.shift};' not in note:
        print('chunks: FAILS (klk gives back no chunk at this shift: is KLK_EXPR_SHIFT read?)')
        return 1
    forms = [['build', '--exe', '--bparts', '--every', str(a.every)], ['fail'], ['test']] + [['dumps', '--at', x] for x in 'BCD']
    bad = 0
    for f in forms:
        outs = []
        for shift in (None, a.shift):
            e = {k: v for k, v in os.environ.items() if k not in ('KLK_EXPR_SHIFT', 'KLK_PHASES')}
            if shift is not None:
                e['KLK_EXPR_SHIFT'] = str(shift)
            r = subprocess.run([sys.executable, os.path.abspath(__file__)] + f + ['--klc', a.klc, '--klk', a.klk],
                               cwd=REPO, capture_output=True, text=True, env=e)
            outs.append((r.returncode, r.stdout))
        (x0, o0), (x1, o1) = outs
        last = o0.rstrip().splitlines()[-1] if o0.strip() else ''
        if x0 == x1 and o0 == o1:
            print(f'{" ".join(f)}: the same at both sizes (exit {x0}): {last[:160]}', flush=True)
        else:
            bad += 1
            print(f'{" ".join(f)}: DIFFERS (exit {x0} / {x1} at KLK_EXPR_SHIFT={a.shift})', flush=True)
            for ln in difflib_lines(o0, o1)[:40]:
                print('    ' + ln)
    print('chunks: holds' if bad == 0 else f'chunks: FAILS ({bad} forms differ)')
    return 1 if bad else 0


def ownmut(a):
    """SH5m's gate (ownmut.py's `gate`): the seeded ownership mutants of
    tests/run, klc's verdict against `klk check` and `klk build`."""
    if subprocess.run([sys.executable, os.path.join(REPO, 'klk/tools/libpin.py'), '--check']).returncode != 0:
        sys.exit(2)
    import ownmut as om
    return om.gate(a)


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
    s = sub.add_parser('drops')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--seeds', default='1,2')
    s.add_argument('--keep', metavar='DIR')
    s.add_argument('--max-show', type=int, default=40)
    s.add_argument('--guide', metavar='DIR', help="also the guide's programs, extracted into DIR")
    s.add_argument('files', nargs='*')
    s = sub.add_parser('mono')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--seeds', default='1,2')
    s.add_argument('--keep', metavar='DIR')
    s.add_argument('--max-show', type=int, default=40)
    s.add_argument('--guide', metavar='DIR', help="also the guide's programs, extracted into DIR")
    s.add_argument('--probes', type=int, default=0, metavar='N', help="also every Nth of SH5's probe corpus (sh5.py snapshot), without the seeds")
    s.add_argument('files', nargs='*')
    s = sub.add_parser('build')
    s.add_argument('--exe', action='store_true', help="also the executables, byte for byte, where the IR is identical")
    s.add_argument('--bparts', action='store_true', help="also hook B's bridge-made parts (E4's partial B gate), where the IR is identical")
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--keep', metavar='DIR')
    s.add_argument('--max-show', type=int, default=40)
    s.add_argument('--guide', metavar='DIR', help="also the guide's programs, extracted into DIR")
    s.add_argument('--flag', choices=['-g', '--checked'], help="each build with this flag too (SH6c; --checked at the hosted targets, not --lib)")
    s.add_argument('files', nargs='*')
    s = sub.add_parser('test')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--timeout', type=float, default=2)
    s.add_argument('--no-bare', action='store_true')
    s.add_argument('--max-show', type=int, default=40)
    s.add_argument('files', nargs='*')
    s = sub.add_parser('dumps')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--at', default='B', choices=['B', 'C', 'D'])
    s.add_argument('--every', type=int, default=8)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--max-show', type=int, default=40)
    s.add_argument('files', nargs='*')
    s = sub.add_parser('fixedpoint-selftest')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s = sub.add_parser('chunks')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--shift', type=int, default=4)
    s.add_argument('--every', type=int, default=16)
    s = sub.add_parser('fail')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--jobs', type=int, default=8)
    s.add_argument('--baseline', default=FAIL_BASELINE)
    s.add_argument('--write-baseline', action='store_true')
    s.add_argument('--max-show', type=int, default=40)
    s.add_argument('files', nargs='*')
    s = sub.add_parser('f8r9')
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--opts')
    s.add_argument('files', nargs='+')
    s = sub.add_parser('ir')
    s.add_argument('a')
    s.add_argument('b')
    s.add_argument('--identity', action='store_true')
    s = sub.add_parser('selfcheck', help="SH6i: `klk --self-check` clean and output-identical on the corpus")
    s.add_argument('--klk', required=True)
    s.add_argument('--every', type=int, default=1)
    s.add_argument('--probes', type=int, default=0, metavar='N', help="also every Nth of SH5's probe corpus")
    s.add_argument('--guide', metavar='DIR', help="also the guide's programs, extracted into DIR")
    s.add_argument('--jobs', type=int, default=12)
    s.add_argument('files', nargs='*')
    s = sub.add_parser('ownmut', help="SH5m's seeded ownership mutants of tests/run (ownmut.py gate)")
    s.add_argument('--klc', default=os.path.join(REPO, 'target/release/klc'))
    s.add_argument('--klk', required=True)
    s.add_argument('--jobs', type=int, default=12)
    s.add_argument('--linux-every', type=int, default=8)
    import sh5
    sh5.add_parsers(sub)
    import sh6
    sh6.add_parsers(sub)
    a = ap.parse_args()
    if a.cmd.startswith('sh6-'):
        sys.exit(sh6.run_form(a))
    if a.cmd in ('own', 'views', 'verdict'):
        a.klk = os.path.abspath(a.klk)
        sys.exit({'own': sh5.own_form, 'views': sh5.views_form, 'verdict': sh5.verdict_form}[a.cmd](a))
    if getattr(a, 'klc', None):
        a.klc = os.path.abspath(a.klc)
    if getattr(a, 'klk', None):
        a.klk = os.path.abspath(a.klk)
    if getattr(a, 'keep', None):
        a.keep = os.path.abspath(a.keep)
    if getattr(a, 'out', None):
        os.makedirs(a.out, exist_ok=True)
    sys.exit({'sweep': sweep, 'roundtrip': roundtrip, 'lower': lower, 'drops': drops, 'mono': mono, 'f8r9': f8r9, 'ir': ir, 'build': build, 'test': test,
              'dumps': dumps, 'fixedpoint-selftest': fixedpoint_selftest, 'fail': fail, 'chunks': chunks, 'ownmut': ownmut, 'selfcheck': selfcheck}[a.cmd](a))


if __name__ == '__main__':
    main()
