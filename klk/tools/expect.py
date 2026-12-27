#!/usr/bin/env python3
"""The stored expected results of the repository's corpus (SELF_HOSTING_PLAN §70,
SH6s-1): what a user sees of a Kl compiler, recorded once (with the Rust klc, while it was the
reference, then with klk since h2: §85) and checked against a klc with nothing else needed.

  klk/tools/expect.py [--compiler K] [--only F,...] [--match TEXT] [--against K0]
                      [--update KEY... | --update-all [--force]] ...

K is the compiler judged (default $KLC, else build/klc: bootstrap/build.sh's, with `klc-tools`
beside it). KLK_LIB is set to this tree's lib/. What K writes is stored as it is (until P9 the
word `klk` was read as `klc`, the records being the Rust klc's; klk says `klc` itself since).

What is stored, under tests/expect/ (one text file per family and directory, records
sorted by key; tests/expect/README says how to read them):

  build     `build FILE --emit-ll -o -` at each target: the status, the whole of the
            diagnostics, and the IR's FNV-1a digest. tests/run, tests/hw and examples
            as tests/suite.rs's ir_unchanged builds them (their digests are
            tests/ir.sums', which --update rewrites as `KL_BLESS_IR=1 cargo test --manifest-path tests/Cargo.toml`
            does); tests/fail as suite.rs's fail_test; the guide's programs, tests/lsp,
            tests/debug (-g too), tests/shim, klk/tools/stage-edge, README.md's
            programs; `--checked` and `-g` IR of tests/run at x86_64-linux
  run       tests/run, tests/hw, examples and the guide's programs built for
            x86_64-linux at -O0 and run as suite.rs's run_test runs them (the mock,
            arguments, environment, standard input, C files and C mains): the
            program's own `// out:`, `// exit:`, `// mmio:`, `// merged:` and
            `// stderr:` lines are checked as the suite checks them, and the whole of
            stderr and the status are stored; tests/checked/paths.kl, every case
  test      `test` transcripts: tests/klctest (suite.rs's klc_test_cli and each file
            plain and --checked), the `// klc-test:` files, lib/'s own tests and
            tests/libtests
  fmt       `fmt --stdin` on tests/fmt (the output stored), on every other .kl file
            and Kl fence of the guide (`same`: formatted already), and suite.rs's
            fmt_cli scenarios (output and the files left)
  doc       `doc` trees (each file's digest) of --lib, the sample, examples, tests/run
            and tests/lsp, the fragments of tests/fail, the usage errors; `doc
            --markdown` on tests/doc/md (digests); tests/doc/parts's pages read (`doc_read`)
  doctest   `test --doc` transcripts (sh6.py's doctest cases), the directory left
            unchanged
  cli       the command line: usage, unknown commands and options, the environment
            (sh6.py's cli matrix for build, run, test and the top level)
  driver    the commands `build` runs (clang, ld.lld, llvm-ar) at each target and
            -O, -g, --checked, --lib, -l, C files: logging stand-ins, no toolchain
            (§81.7: the IR doesn't depend on -O, so nothing else sees it reach clang)

klc lint's (§86), only with --only (gates.sh's `lint` and `lintrun` gates):
  lint      `klc lint FILE` on tests/lint (each file's `// lint:` marks must be what is
            reported, its `// lint-args:` given) and on tests/run, tests/hw, examples,
            tests/libtests and the guide's programs: the status and the whole of stderr;
            the command's usage errors, --list and each --explain; --names, klc's registry
            of lint names, whose stored lines tests/lint/registry.txt must begin (append-only,
            §90); and no klk/*.kl line starting with a lint attribute (the seed can't read one)
  lintfix   tests/lint: `klc lint --fix` on a copy, the fixes (and those not applied) and the
            edited text (a diff); the copy must check and be formatted (a CR LF file: with
            its line endings made LF, and no lone CR), and a second --fix change nothing; a
            file with a `// lint-run` line is also run (x86_64-linux, plain and --checked)
            before and after the fix, which must give the same; `// lint-env: NAME=VALUE`
            sets --fix's environment; `// lint-crlf` gives the copy CR LF line endings first
  lintrun   every program of the run family copied, `klc lint --fix -W all` on the copy,
            then run as `run` runs it: its record must be the stored `run` record (this
            record holds only the fixes applied)

Times (`0.12 s`), temporary paths and this checkout's path are masked; the few
outputs that vary from run to run are masked or left out by name below.

A program's `// klc-env: NAME=VALUE` lines set the compiler's environment (a hidden switch of
klc's: `KLC_OPEN_FIELDS=1`, SELF_HOSTING_PLAN §161) in the build and run families, as in
tests/suite.rs; the build family also has a record of its x86_64-linux build without them, `...
without klc-env`, and where both builds succeed their IR must be the same. A tests/lint file's
lines are set for its lint and lintfix records. The lint, lintrun and doc records of the other
programs are without them, and each has a second record with them, `KEY with klc-env` (PF2, §155).

The caller's KLC_*, KLK_*, KL_* and KLAUSSCPU_* variables are cleared (the toolchain's
locations kept, but not for `cli`). A program that fails its own lines (doesn't compile,
or compiles where it must not, included) is a failure, and its record is never stored; only
the known timing tests (TIMING) are run once more first.

Exit 0 when everything matches, 1 on a difference (each printed with the stored and
the new record), 2 when the harness itself fails. `--against K0` reruns each differing
job with K0 (a previous build) and K in full, the IR and long outputs written out, and
prints the two as a diff. `--update KEY...` stores what the compiler gives for those
records, `--update-all` for the run's changes (new records only:
a changed one, or past --max-changes, is refused unless --force); both print every change first (gold.py; SELF_HOSTING_PLAN §81.7).
"""
import argparse
import collections
import concurrent.futures as cf
import ctypes
import difflib
import hashlib
import html
import json
import os
import re
import resource
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gold  # noqa: E402

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


from klpaths import HOST_TARGET, ON_MAC, default_klc, limit_memory, pair_problem  # noqa: E402 (one copy, §81.7)
EXPECT = os.path.join(REPO, 'tests/expect')
IR_SUMS = os.path.join(REPO, 'tests/ir.sums')
IR_SUMS_HEAD = "# FNV-1a hashes of klc's IR without --checked (tests/suite.rs ir_unchanged)"
TARGETS = ['x86_64-linux', 'klausscpu-linux', 'klausscpu-none']
TMAP = {'x86': 'x86_64-linux', 'linux': 'klausscpu-linux', 'baremetal': 'klausscpu-none'}
FAMILIES = ['build', 'run', 'test', 'fmt', 'doc', 'doctest', 'cli', 'driver']
# klc lint's (§86): run with --only, and in gates.sh's `lint` and `lintrun` gates.
LINT_FAMILIES = ['lint', 'lintfix', 'lintrun']

# What a command may write (bytes): past this it is killed by SIGXFSZ. Of an output at
# most OUT_READ bytes are read back, then its size and digest (sh6.py's limits).
OUT_MAX = 512 << 20
OUT_READ = 16 << 20
# A text output longer than this is stored as its size and digest.
INLINE_MAX = 16 << 10
# In full mode (--against) a digested output is written out whole up to this size.
FULL_MAX = 8 << 20
COMPILE_TIMEOUT = 300
# suite.rs's RUN_TIMEOUT.
RUN_TIMEOUT = 60
# The run records that may be retried once when they fail their own lines (§81.7, the h2prep
# review's MINOR-2): programs whose output order depends on timers due at the same moment. No
# other program is retried.
TIMING = {'run tests/run/every_several.kl'}

# ---- outputs that vary from run to run --------------------------------------------------

# Their leak counts vary (timer or signal handlers allocate as they run: sh6.py's
# LEAK_VARY); the count left outstanding is kept.
LEAK_VARY = {'tests/run/autodrop_handlers.kl', 'tests/run/checked_every.kl'}
# The MMIO trace's values that vary (sh6.py's TRACE_MASKS): a heap address, the
# process' and thread's ids.
TRACE_MASKS = {
    'tests/run/cpu_user.kl': [(rb'(dcbz +cpu @)0x[0-9a-f]+', rb'\1ADDR')],
    'tests/run/cpu_syscall.kl': [(rb'(syscall get[pt]id @0x[0-9a-f]+ -> )0x[0-9a-f]+', rb'\1ID')],
}


def mask_times(b):
    """`0.12 s` and /tmp paths (test and doctest transcripts: sh6.py's mask_times)."""
    return re.sub(rb'/tmp/[^\s:]*', b'/tmp/X', re.sub(rb'\d+\.\d+ ?s\b', b'T s', b))


def mask_allocs(b):
    return re.sub(rb'\(\d+ allocated, \d+ freed\)', b'(N allocated, N freed)', b)


# ---- running ------------------------------------------------------------------------------

def limits():
    # A soft address space limit of 4 GB (stages.py's), and the output limit.
    limit_memory()
    resource.setrlimit(resource.RLIMIT_FSIZE, (OUT_MAX, OUT_MAX))


def read_out(f, most):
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


# The caller's environment is not the records' (the h2prep review's MINOR-4): every KLC_*,
# KLK_*, KL_* and KLAUSSCPU_* variable is cleared before a job runs, but the toolchain's
# locations, which only say where clang and the KlaussCPU kit are (the documented way to find
# them when the siblings aren't beside the checkout). No `cli` job gets even those: it sets
# what it tests itself.
TOOLCHAIN_VARS = ('KLAUSSCPU_LLVM_BIN', 'KLC_KLAUSSCPU_RUNTIME', 'KLC_KLAUSSCC', 'KLC_CLANG', 'KLC_KLAUSSCPU_CLANG')


def clean_env(toolchain=True):
    e = {k: v for k, v in os.environ.items() if not k.startswith(('KLC_', 'KLK_', 'KL_', 'KLAUSSCPU_'))}
    if toolchain:
        e.update({k: os.environ[k] for k in TOOLCHAIN_VARS if k in os.environ})
    return e


class Ctx:
    """The compiler judged and the run's settings."""

    def __init__(self, a, host=None):
        self.compiler = a.compiler
        self.tmp = a.tmp
        self.env = clean_env()
        self.cli_env = clean_env(toolchain=False)
        self.env['KLK_LIB'] = self.cli_env['KLK_LIB'] = os.path.join(REPO, 'lib')
        # (On a Mac: the families that run no program, as the PC does them.)
        if host:
            self.env['KLC_HOST'] = self.cli_env['KLC_HOST'] = host
        self.baremetal = baremetal_available()


# The families whose jobs run programs, or tests, built for this machine: on a Mac for
# arm64-macos. The others say what klc does with a file or a command line, the same on every
# machine: on a Mac they run with KLC_HOST=x86_64-linux.
HOST_FAMILIES = {'run', 'test', 'doctest', 'lintfix', 'lintrun'}
# On a Mac: the records whose answer is that machine's, in place of the common ones.
MAC_SHARD = 'arm64-macos'


_MAC_SKIP = {}


def skipped_here(p, e):
    """On a Mac: why it leaves this program out, as tests/suite.rs does (tests/macos-skip.txt, and
    `--mmio linux`, Linux's driver); None: it doesn't."""
    if not ON_MAC:
        return None
    if '--mmio linux' in ' '.join(e.flags):
        return "--mmio linux is Linux's driver"
    return mac_skip(rel(p))


def mac_skip(p):
    if not _MAC_SKIP:
        for ln in open(os.path.join(REPO, 'tests/macos-skip.txt'), encoding='utf-8'):
            if not ln.startswith('#') and '\t' in ln:
                name, why = ln.rstrip('\n').split('\t')
                _MAC_SKIP['tests/' + name] = f'{name} {why}'
    return _MAC_SKIP.get(p)


# A job's answer that says only what this Mac lacks (a job's own words, so nothing else is hidden).
MAC_LACKS = [
    (r'err\| klc: can\'t run \{repo\}/\.\./klausscpu-runtime/linux/rustc/klausscpu-clang: No such file', 'no KlaussCPU toolchain'),
    (r'err\| klc: \{repo\}/\.\./klausscpu-llvm/build/bin/\S+ is missing \(', 'no KlaussCPU toolchain'),
    (r'err\| klc: \S+ is missing \(bare metal needs ', 'no KlaussCPU toolchain'),
    (r'err\| (clang: )?warning: overriding the module target triple with arm64-apple-macosx', 'they build for x86_64-linux with the host clang, here Apple\'s'),
    (r'HARNESS OSError: \[Errno 92\] Illegal byte sequence: ', 'file names that aren\'t UTF-8, which APFS refuses'),
]


def mac_lacks(j, r):
    """On a Mac: why job `j`'s answer `r` can't be judged there; None: it is."""
    for ln in r.lines:
        for pat, why in MAC_LACKS:
            if re.match(pat, ln):
                return why
    # (The compile-only families: `build tests/fail/x/main.kl`, `doc ... --fragment`. A program that
    # only its run excludes gives the same answers there.)
    f = j.key.split(' ')
    return mac_skip(f[1]) if len(f) > 1 and f[1].startswith('tests/fail/') else None


def ctx_for(ctx, family):
    return ctx.pretend if ON_MAC and family not in HOST_FAMILIES else ctx


def run(cmd, cwd, inp=None, env=None, timeout=COMPILE_TIMEOUT, read=OUT_READ, merged=False):
    """(status, stdout, stderr), through files; status is 'timeout' when it took too
    long (its process group killed), -N for a signal. `inp` None: /dev/null.
    `merged`: stderr into stdout's file."""
    with tempfile.TemporaryFile() as fo, tempfile.TemporaryFile() as fe:
        p = subprocess.Popen(cmd, cwd=cwd, stdin=subprocess.DEVNULL if inp is None else subprocess.PIPE, stdout=fo,
                             stderr=fo if merged else fe, env=env, preexec_fn=limits, start_new_session=True)
        try:
            p.communicate(inp, timeout=timeout)
            st = p.returncode
        except subprocess.TimeoutExpired:
            st = 'timeout'
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            p.wait()
        return st, read_out(fo, read), read_out(fe, read)


def kl(ctx, args, cwd, **kw):
    """The compiler judged, run with ARGS in CWD."""
    return run([ctx.compiler] + args, cwd, env=kw.pop('env', ctx.env), **kw)


# ---- FNV-1a, as tests/ir.sums ---------------------------------------------------------------

_FNV = None
FNV_C = r'''
#include <stdint.h>
#include <stddef.h>
uint64_t fnv1a(const unsigned char *b, size_t n) {
    uint64_t h = 0xcbf29ce484222325ULL;
    for (size_t i = 0; i < n; i++) { h ^= b[i]; h *= 0x100000001b3ULL; }
    return h;
}
'''


def fnv_setup(tmp):
    """A small C helper through ctypes (Python takes ~1 s per 10 MB); Python's loop if
    no C compiler is there."""
    global _FNV
    so = os.path.join(tmp, 'fnv1a.so')
    c = os.path.join(tmp, 'fnv1a.c')
    open(c, 'w').write(FNV_C)
    for cc in (os.environ.get('KLC_CLANG', 'clang'), 'cc'):
        try:
            if subprocess.run([cc, '-O2', '-shared', '-fPIC', '-o', so, c], capture_output=True).returncode == 0:
                lib = ctypes.CDLL(so)
                lib.fnv1a.restype = ctypes.c_uint64
                lib.fnv1a.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
                _FNV = lambda b: lib.fnv1a(b, len(b))
                return
        except OSError:
            pass
    _FNV = None


def fnv1a(b):
    if _FNV:
        return f'{_FNV(b):016x}'
    h = 0xcbf29ce484222325
    for c in b:
        h = ((h ^ c) * 0x100000001b3) & 0xffffffffffffffff
    return f'{h:016x}'


def sha(b):
    return hashlib.sha256(b).hexdigest()[:16]


# ---- records ------------------------------------------------------------------------------------

def text(tag, b, inline=True):
    """An output as lines `TAG| line`; `TAG\\ no newline at end` after a last line without
    one; past INLINE_MAX (or not `inline`) one line `TAG# N bytes sha256 D`. Control
    characters but tab are written \\xNN."""
    if not b:
        return []
    if (not inline or len(b) > INLINE_MAX) and not (gold.full() and len(b) <= FULL_MAX):
        return [f'{tag}# {len(b)} bytes sha256 {sha(b)}']
    s = b.decode('utf-8', 'backslashreplace')
    s = re.sub(r'[\x00-\x08\x0b-\x1f\x7f]', lambda m: f'\\x{ord(m.group(0)):02x}', s)
    lines = s.split('\n')
    end = lines[-1] == ''
    if end:
        lines.pop()
    out = [f'{tag}| {ln}' if ln else f'{tag}|' for ln in lines]
    if not end:
        out.append(f'{tag}\\ no newline at end')
    return out


def status(st):
    return f'status {st}'


class Result:
    def __init__(self, lines=None, skip=None):
        self.lines = lines or []
        self.skip = skip     # why the job wasn't run here (not compared)
        self.sums = {}       # tests/ir.sums key -> digest (None: no IR at that key)
        self.problems = []   # the program's own expectations, where they fail


# ---- the test files' expectation lines (tests/suite.rs's parse_expect) ------------------------------

def unescape(s):
    b = s.encode()
    out = bytearray()
    i = 0
    while i < len(b):
        if b[i] == 0x5c and i + 1 < len(b):
            c = b[i + 1]
            if c == ord('b'):
                out.append(8)
            elif c == ord('r'):
                out.append(13)
            elif c == ord('n'):
                out.append(10)
            elif c == 0x5c:
                out.append(0x5c)
            elif c == ord('x') and i + 3 < len(b) and re.fullmatch(rb'[0-9a-fA-F]{2}', b[i + 2:i + 4]):
                out.append(int(b[i + 2:i + 4], 16))
                i += 4
                continue
            else:
                out.append(b[i])
                i += 1
                continue
            i += 2
            continue
        out.append(b[i])
        i += 1
    return bytes(out)


def words(s):
    out, cur, quoted, any_ = [], '', False, False
    for c in s:
        if c == '"':
            quoted = not quoted
            any_ = True
        elif c.isspace() and not quoted:
            if any_:
                out.append(cur)
                cur, any_ = '', False
        else:
            cur += c
            any_ = True
    if any_:
        out.append(cur)
    return out


class Expect:
    def __init__(self, src):
        self.stdout, self.exit, self.stderr, self.errors, self.flags = '', 0, [], [], []
        self.no_errors, self.warnings = [], []
        self.mmio, self.mock, self.switches, self.uart, self.uart_in = [], [], None, None, b''
        self.targets, self.c_files, self.c_main, self.args, self.env = None, [], None, [], []
        self.stdin, self.merged, self.klc_test = None, [], None
        self.klc_env = {}    # `// klc-env:`: the compiler's own environment

        def value(line, key):
            if line.startswith(key):
                r = line[len(key):]
                return r[1:] if r.startswith(' ') else r
            return None
        for line in src.split('\n'):
            line = line.lstrip()
            if line.startswith('// out:'):
                r = line[len('// out:'):]
                self.stdout += (r[1:] if r.startswith(' ') else r) + '\n'
            elif (r := value(line, '// uart-in:')) is not None:
                self.uart_in += unescape(r)
            elif (r := value(line, '// uart:')) is not None:
                self.uart = (self.uart or '') + unescape(r).decode('utf-8', 'replace') + '\n'
            elif (r := value(line, '// mmio:')) is not None:
                self.mmio.append(r)
            elif (r := value(line, '// io:')) is not None:
                pass
            elif (r := value(line, '// mock:')) is not None:
                self.mock.append(r.strip())
            elif (r := value(line, '// switches:')) is not None:
                self.switches = r.strip()
            elif (r := value(line, '// warning:')) is not None:
                self.warnings.append(r.strip())
            elif (r := value(line, '// max-instructions:')) is not None:
                pass
            elif (r := value(line, '// targets:')) is not None:
                self.targets = r.split()
            elif line.startswith('// exit:'):
                self.exit = int(line[len('// exit:'):].strip())
            elif line.startswith('// stderr:'):
                self.stderr.append(line[len('// stderr:'):].strip())
            elif (r := value(line, '// c-main:')) is not None:
                self.c_main = r.strip()
            elif (r := value(line, '// c:')) is not None:
                self.c_files.append(r.strip())
            elif line.startswith('// flags:'):
                self.flags += line[len('// flags:'):].split()
            elif line.startswith('// error:'):
                self.errors.append(line[len('// error:'):].strip())
            elif line.startswith('// no-error:'):
                self.no_errors.append(line[len('// no-error:'):].strip())
            elif (r := value(line, '// klc-test:')) is not None:
                self.klc_test = r.strip()
            elif line.startswith('// merged:'):
                r = line[len('// merged:'):]
                self.merged.append(r[1:] if r.startswith(' ') else r)
            elif (r := value(line, '// args:')) is not None:
                self.args += words(r)
            elif (r := value(line, '// klc-env:')) is not None:
                k, v = r.strip().split('=', 1)
                self.klc_env[k] = v
            elif (r := value(line, '// env:')) is not None:
                k, v = r.strip().split('=', 1)
                self.env.append((k, v))
            elif (r := value(line, '// stdin:')) is not None:
                self.stdin = (self.stdin or b'') + unescape(r) + b'\n'
            elif (r := value(line, '// stdin-raw:')) is not None:
                self.stdin = (self.stdin or b'') + unescape(r)
            elif (r := value(line, '// stdin-repeat:')) is not None:
                n, t = r.split(' ', 1)
                self.stdin = (self.stdin or b'') + (unescape(t) + b'\n') * int(n)

    def on(self, t):
        return t in (self.targets or ['x86', 'linux', 'baremetal'])


def expect_of(path):
    return Expect(open(path, encoding='utf-8', errors='replace').read())


def klc_env(ctx, e):
    """The compiler's environment for a program with `// klc-env:` lines."""
    return dict(ctx.env, **e.klc_env) if e.klc_env else ctx.env


# ---- the corpus ---------------------------------------------------------------------------------

def kl_files(d):
    """suite.rs's kl_files: the .kl files of D and each directory's main.kl, in the
    order of Rust's sorted paths (by component)."""
    out = []
    for e in os.listdir(d):
        p = os.path.join(d, e)
        if os.path.isdir(p):
            if os.path.exists(os.path.join(p, 'main.kl')):
                out.append(os.path.join(p, 'main.kl'))
        elif e.endswith('.kl'):
            out.append(p)
    return sorted(out, key=lambda p: p.split(os.sep))


def rel(p):
    return os.path.relpath(p, REPO)


def guide_blocks(text):
    v, cur = [], None
    for i, ln in enumerate(text.split('\n')):
        if cur is not None:
            if ln == '```':
                v.append(cur)
                cur = None
            else:
                cur[2].append(ln)
        elif ln.startswith('```') and '`' not in ln.lstrip('`'):
            # (CommonMark, as klk's markdown.kl `fence_open`: a backtick fence's info has no
            # backtick, so 13-modules.md's "```` ```kl,no_run ````" line opens nothing.)
            cur = (ln[3:].strip(), i + 1, [])
    return v


GUIDE_LABELS = {'output': 'out', 'error': 'error', 'stderr': 'stderr', 'warning': 'warning', 'uart': 'uart', 'io': 'io', 'mmio': 'mmio', 'input': 'stdin'}


def guide_extract(out_dir):
    """tests/guide/mod.rs's extract: the guide's tested blocks as programs in OUT_DIR
    (guide-CHAPTER-LN.kl, or a directory with main.kl for a program with modules, C
    files or data files). Returns their paths."""
    if os.path.lexists(out_dir):
        shutil.rmtree(out_dir)
    os.makedirs(out_dir)
    files = []
    gdir = os.path.join(REPO, 'docs/guide')
    for md in sorted(f for f in os.listdir(gdir) if f.endswith('.md')):
        stem = md[:-3]
        bs = guide_blocks(open(os.path.join(gdir, md), encoding='utf-8').read())
        # (A file's text ends without a newline after its last line: `lines()`.)
        i = 0
        modules, c_files, data_files = [], [], []

        def is_result(b):
            w = words(b[0])
            return len(w) > 1 and w[0] == 'text' and w[1] in GUIDE_LABELS
        while i < len(bs):
            b = bs[i]
            i += 1
            w = words(b[0])
            body = '\n'.join(b[2]) + '\n'
            if is_result(b):
                continue
            if w and w[0] == 'c':
                f = next((x[5:] for x in w if x.startswith('file=')), None)
                if f:
                    c_files.append((f, body))
                continue
            if w and w[0] == 'text':
                f = next((x[5:] for x in w if x.startswith('file=')), None)
                if f:
                    data_files.append((f, body))
                continue
            if not w or w[0] != 'kl':
                continue
            results = []
            while i < len(bs) and is_result(bs[i]):
                results.append(bs[i])
                i += 1
            m = next((x[7:] for x in w if x.startswith('module=')), None)
            if m:
                modules.append((m, body))
                continue
            src = guide_program(b, results, w[1:])
            if src is None:
                continue
            if modules or c_files or data_files:
                d = os.path.join(out_dir, f'guide-{stem}-L{b[1]}')
                os.makedirs(d)
                for name, t in modules:
                    # (`module=geo/shapes`: a module in a folder.)
                    os.makedirs(os.path.dirname(os.path.join(d, name)), exist_ok=True)
                    open(os.path.join(d, name + '.kl'), 'w').write(t)
                for name, t in c_files:
                    open(os.path.join(d, name), 'w').write(t)
                    if f'// c-main: {name}\n' not in src:
                        src += f'// c: {name}\n'
                for name, t in data_files:
                    open(os.path.join(d, name), 'w').write(t)
                modules, c_files, data_files = [], [], []
                f = os.path.join(d, 'main.kl')
            else:
                f = os.path.join(out_dir, f'guide-{stem}-L{b[1]}.kl')
            open(f, 'w').write(src)
            files.append(f)
    return sorted(files, key=lambda p: p.split(os.sep))


def guide_program(b, results, attrs):
    fragment = False
    targets = 'x86 linux'
    tail = []
    for a in attrs:
        if '=' not in a:
            # (`fail` needs nothing here: its `// error:` lines make it one.)
            if a == 'fragment':
                fragment = True
            continue
        k, v = a.split('=', 1)
        if k == 'targets':
            targets = ' '.join(v.split(','))
        elif k in ('mock', 'switches', 'flags', 'exit', 'max-instructions', 'uart-in', 'args', 'env', 'c-main'):
            tail.append(f'// {k}: {v}')
        elif k == 'test':
            tail.append(f'// klc-test: {v}')
    if fragment:
        return None
    for r in results:
        prefix = GUIDE_LABELS[words(r[0])[1]]
        for ln in r[2]:
            tail.append(f'// {prefix}: {ln}')
    src = '\n'.join(b[2]) + '\n' + f'// targets: {targets}\n'
    for ln in tail:
        src += ln + '\n'
    return src


def readme_programs(out_dir):
    """suite.rs's readme_programs: README.md's blocks with a `fn main`."""
    os.makedirs(out_dir, exist_ok=True)
    blocks, cur, start = [], None, 0
    for i, ln in enumerate(open(os.path.join(REPO, 'README.md'), encoding='utf-8').read().split('\n')):
        if ln.startswith('```'):
            if cur is not None:
                blocks.append((start, '\n'.join(cur)))
                cur = None
            else:
                cur, start = [], i + 2
        elif cur is not None:
            cur.append(ln)
    out = []
    for line, src in blocks:
        first = src.split('\n')[0]
        if 'fn main' not in src or (first.startswith('// ') and '// ' in first[3:]):
            continue
        p = os.path.join(out_dir, f'readme_{line}.kl')
        open(p, 'w').write(src + '\n')
        target = 'klausscpu-none' if '\ninterrupt ' in src else 'x86_64-linux'
        out.append((p, target))
    return out


def sibling(p):
    return os.path.join(os.path.dirname(REPO), p)


def baremetal_available():
    llvm = os.environ.get('KLAUSSCPU_LLVM_BIN', sibling('klausscpu-llvm/build/bin'))
    rt = os.environ.get('KLC_KLAUSSCPU_RUNTIME', sibling('klausscpu-runtime'))
    cc = os.environ.get('KLC_KLAUSSCC', sibling('klausscc/target/release/klausscc'))
    return os.path.exists(cc) and os.path.exists(os.path.join(llvm, 'clang')) and os.path.exists(os.path.join(rt, 'picolibc-install/lib/libc.a'))


# ---- jobs -----------------------------------------------------------------------------------------

class Job:
    """One record: its family, shard (the file it is stored in), key, and the function
    that runs it (ctx, job directory) -> Result. `sums`: the tests/ir.sums keys it may
    give, in the file's order."""

    def __init__(self, family, shard, key, fn, sums=()):
        self.family, self.shard, self.key, self.fn, self.sums = family, shard, key, fn, list(sums)


def subs_of(ctx, b, extra=()):
    """This checkout's path and the job's directories masked."""
    for path, name in list(extra) + [(REPO, '{repo}'), (ctx.tmp, '{tmp}')]:
        b = b.replace(path.encode(), name.encode())
    return b


def ir_record(ctx, r, sums_key=None, extra=()):
    """A build's record: status, diagnostics, and the IR's digest (in tests/ir.sums
    when SUMS_KEY is given: not in the record then)."""
    st, out, err = r
    res = Result([status(st)] + text('err', subs_of(ctx, err, extra)))
    if st == 0 and out and gold.full():
        # (--against: the IR itself.)
        res.lines += text('ir', subs_of(ctx, out, extra))
    elif st == 0 and out:
        h = fnv1a(subs_of(ctx, out, extra))
        if sums_key:
            res.sums[sums_key] = h
        else:
            res.lines.append(f'ir {h}')
    elif sums_key:
        res.sums[sums_key] = None
    return res


def refusal_problems(e, r):
    """Where the build R of a program that must not compile isn't what its own lines say (suite.rs's
    fail_test)."""
    st, _, err = r
    err = err.decode('utf-8', 'replace')
    out = [] if e.errors else ['it has no `// error:` line']
    if st != 1:
        out.append(f'it must not compile (status 1), and klc gives status {st}')
    out += [f'the diagnostics lack `{s}` (its `// error:` line)' for s in e.errors if s not in err]
    return out + [f'the diagnostics have `{s}` (its `// no-error:` line)' for s in e.no_errors if s in err]


def build_problems(r):
    """Where the build R of a program that must compile fails."""
    return [] if r[0] == 0 else [f'it must compile, and klc gives status {r[0]}']


def must_build(e, t):
    """Whether a program of tests/run, tests/hw or examples must compile at target T: it is built at
    every one, and need compile only at its own. A `// klc-test:` file has no `main`: `klc test`
    runs it, and `build` refuses it."""
    return not e.klc_test and any(TMAP[x] == t and e.on(x) for x in TMAP)


def both_envs(e):
    """[(the key's ending, klc's own environment)] of a program's records without its `// klc-env:`
    lines and, if it has some, with them."""
    return [('', {})] + ([(' with klc-env', e.klc_env)] if e.klc_env else [])


def without_env_job(shard, r, args, e):
    """The record of R's build ARGS without its `// klc-env:` lines; its IR, where both builds
    succeed, must be that with them."""
    def fn(ctx, jd):
        plain = kl(ctx, args, REPO, read=OUT_MAX)
        res = ir_record(ctx, plain)
        given = kl(ctx, args, REPO, env=klc_env(ctx, e), read=OUT_MAX)
        if plain[0] == 0 and given[0] == 0 and plain[1] != given[1]:
            res.problems.append('the IR differs with and without its `// klc-env:` lines')
        return res
    return Job('build', shard, f'build {r} without klc-env', fn)


def build_jobs(ctx):
    jobs = []
    # tests/run, tests/hw, examples: ir_unchanged's builds, at each target.
    for d, shard in (('tests/run', 'build-run'), ('tests/hw', 'build-hw'), ('examples', 'build-examples')):
        for p in kl_files(os.path.join(REPO, d)):
            r = rel(p)
            e = expect_of(p)
            flags = [f for f in e.flags if f != '--leak-check']
            if e.c_main:
                flags.append('--lib')
            checked = '--checked' in flags
            if e.klc_env:
                jobs.append(without_env_job(shard, r, ['build', r, '--target', 'x86_64-linux', '--emit-ll', '-o', '-'] + flags, e))
            for t in TARGETS:
                key = f'{t} {r}'

                def fn(ctx, jd, r=r, t=t, flags=flags, key=key, checked=checked, e=e):
                    b = kl(ctx, ['build', r, '--target', t, '--emit-ll', '-o', '-'] + flags, REPO, env=klc_env(ctx, e), read=OUT_MAX)
                    res = ir_record(ctx, b, None if checked else key)
                    if must_build(e, t):
                        res.problems += build_problems(b)
                    return res
                jobs.append(Job('build', shard, f'build {r} {t}', fn, [] if checked else [key]))
            if d != 'tests/hw' and not checked:
                # The checked build's IR and -g's, at x86_64-linux (sh6.py's buildg); h2's
                # preparation (SELF_HOSTING_PLAN §81) the rest of buildg's: -g at the other two
                # targets, --checked at klausscpu-linux (not a C library's), -g --checked at
                # x86_64-linux.
                more = [('x86_64-linux', ['--checked']), ('x86_64-linux', ['-g']), ('klausscpu-linux', ['-g']), ('klausscpu-none', ['-g'])]
                if '--lib' not in flags:
                    more += [('klausscpu-linux', ['--checked']), ('x86_64-linux', ['-g', '--checked'])]
                for t, extra in more:
                    def fn(ctx, jd, r=r, flags=flags, extra=extra, t=t, e=e):
                        b = kl(ctx, ['build', r, '--target', t, '--emit-ll', '-o', '-'] + flags + extra, REPO, env=klc_env(ctx, e), read=OUT_MAX)
                        res = ir_record(ctx, b)
                        if must_build(e, t):
                            res.problems += build_problems(b)
                        return res
                    jobs.append(Job('build', shard, f'build {r} {t} {" ".join(extra)}', fn))
    # tests/fail: fail_test's builds.
    for p in kl_files(os.path.join(REPO, 'tests/fail')):
        r = rel(p)
        e = expect_of(p)
        args = ['build', r, '--emit-ll', '-o', '-'] + ([] if '--target' in e.flags else ['--target', 'x86_64-linux']) + e.flags

        def fn(ctx, jd, args=args, e=e):
            b = kl(ctx, args, REPO, env=klc_env(ctx, e), read=OUT_MAX)
            res = ir_record(ctx, b)
            res.problems += refusal_problems(e, b)
            return res
        jobs.append(Job('build', 'build-fail', f'build {r}', fn))
        if e.klc_env:
            jobs.append(without_env_job('build-fail', r, args, e))
    # The rest of the repository's programs, at their targets (stages.py's jobs_of):
    # tests/lsp (and its sites), tests/debug (and -g), tests/shim, stage-edge.
    others = []
    for d in ('tests/lsp', 'tests/lsp/sites', 'tests/debug', 'tests/shim', 'klk/tools/stage-edge'):
        if os.path.isdir(os.path.join(REPO, d)):
            others += kl_files(os.path.join(REPO, d))
    for p in others:
        r = rel(p)
        e = expect_of(p)
        keep, it = [], iter(e.flags)
        for f in it:
            if f == '--mmio':
                keep += [f, next(it, '')]
            elif f == '--lib':
                keep.append(f)
        if e.c_main:
            keep.append('--lib')
        if '--target' in e.flags:
            k = e.flags.index('--target')
            tgs = [e.flags[k + 1]] if k + 1 < len(e.flags) else []
        else:
            tgs = [TMAP[t] for t in (e.targets or ['x86', 'linux', 'baremetal']) if t in TMAP]
        if r.startswith('tests/lsp/sites/'):
            tgs = ['x86_64-linux']
        variants = [[]] + ([['-g']] if r.startswith('tests/debug/') else [])
        for t in tgs:
            for v in variants:
                def fn(ctx, jd, r=r, t=t, keep=keep, v=v):
                    b = kl(ctx, ['build', r, '--target', t, '--emit-ll', '-o', '-'] + keep + v, REPO, read=OUT_MAX)
                    res = ir_record(ctx, b)
                    # (tests/lsp's are unfinished programs, for the editor; some of stage-edge's are to be refused.)
                    if r.startswith(('tests/debug/', 'tests/shim/')):
                        res.problems += build_problems(b)
                    return res
                jobs.append(Job('build', 'build-other', f'build {r} {t}' + (f' {v[0]}' if v else ''), fn))
    # README.md's programs.
    for p, t in readme_programs(os.path.join(ctx.tmp, 'readme')):
        name = os.path.basename(p)

        def fn(ctx, jd, name=name, t=t):
            b = kl(ctx, ['build', name, '--target', t, '--emit-ll', '-o', '-'], os.path.join(ctx.tmp, 'readme'), read=OUT_MAX)
            res = ir_record(ctx, b)
            res.problems += build_problems(b)
            return res
        jobs.append(Job('build', 'build-other', f'build README.md/{name} {t}', fn))
    # The guide's programs, at their targets (and a `fail` one at x86_64-linux).
    for p in guide_files(ctx):
        g = os.path.relpath(p, os.path.join(ctx.tmp, 'guide'))
        e = expect_of(p)
        if e.klc_test:
            continue
        flags = [f for f in e.flags if f != '--leak-check'] + (['--lib'] if e.c_main else [])
        tgs = ['x86_64-linux'] if e.errors else [TMAP[t] for t in (e.targets or ['x86', 'linux', 'baremetal']) if t in TMAP]
        if '--target' in flags:
            tgs = [None]
        for t in tgs:
            def fn(ctx, jd, g=g, t=t, flags=flags, e=e):
                b = kl(ctx, ['build', g] + (['--target', t] if t else []) + ['--emit-ll', '-o', '-'] + flags, os.path.join(ctx.tmp, 'guide'), read=OUT_MAX)
                res = ir_record(ctx, b)
                res.problems += refusal_problems(e, b) if e.errors else build_problems(b)
                return res
            jobs.append(Job('build', 'build-guide', f'build guide/{g}' + (f' {t}' if t else ''), fn))
        # (h2's preparation, SELF_HOSTING_PLAN §81: sh6.py buildg's -g at the program's
        # targets, --checked at the hosted ones.)
        if e.errors or not tgs or None in tgs:
            continue
        more = [(t, ['-g']) for t in tgs] + [(t, ['--checked']) for t in tgs if t != 'klausscpu-none' and '--lib' not in flags]
        for t, extra in more:
            def fn(ctx, jd, g=g, t=t, flags=flags, extra=extra):
                b = kl(ctx, ['build', g, '--target', t, '--emit-ll', '-o', '-'] + flags + extra, os.path.join(ctx.tmp, 'guide'), read=OUT_MAX)
                res = ir_record(ctx, b)
                res.problems += build_problems(b)
                return res
            jobs.append(Job('build', 'build-guide', f'build guide/{g} {t} {extra[0]}', fn))
    # `test`'s IR with -g and --checked at x86_64-linux (sh6.py buildg's `test_ir`; h2's
    # preparation): tests/klctest's programs and lib/'s tests, the IR `test` gives clang caught
    # by a stand-in clang that keeps it and fails.
    tprogs = [p for p in kl_files(os.path.join(REPO, 'tests/klctest'))] + [os.path.join(REPO, 'lib', f) for f in sorted(os.listdir(os.path.join(REPO, 'lib'))) if f.endswith('.kl')]
    for p in tprogs:
        r = rel(p)
        for extra in (['-g'], ['--checked']):
            def fn(ctx, jd, p=p, extra=extra):
                return test_ir_record(ctx, jd, p, extra)
            jobs.append(Job('build', 'build-other', f'build {r} test x86_64-linux {extra[0]}', fn))
    return jobs


_CATCH = threading.Lock()


def test_ir_record(ctx, jd, p, extra):
    """`test P --target x86_64-linux EXTRA`'s status, stderr and the IR it gives clang (a
    stand-in clang, KLC_CLANG, keeps the prog.ll it is given and fails: sh6.py's test_ir)."""
    catcher = os.path.join(ctx.tmp, 'catch-clang.sh')
    with _CATCH:
        if not os.path.exists(catcher):
            with open(catcher + '.new', 'w') as f:
                f.write('#!/bin/sh\nfor x in "$@"; do case "$x" in */prog.ll) cp "$x" "$KLK_CATCH_LL";; esac; done\nexit 1\n')
            os.chmod(catcher + '.new', 0o755)
            os.replace(catcher + '.new', catcher)
    out = os.path.join(jd, 'caught.ll')
    env = dict(ctx.env, KLC_CLANG=catcher, KLK_CATCH_LL=out)
    st, _, err = kl(ctx, ['test', os.path.basename(p), '--target', 'x86_64-linux'] + extra, os.path.dirname(p), env=env)
    res = Result([status(st)] + text('err', mask_times(subs_of(ctx, err))))
    if os.path.exists(out):
        ir = subs_of(ctx, open(out, "rb").read())
        res.lines += text('ir', ir) if gold.full() else [f'ir {fnv1a(ir)}']
    return res


_GUIDE = {}
_GUIDE_LOCK = threading.Lock()


def guide_files(ctx):
    with _GUIDE_LOCK:
        if 'files' not in _GUIDE:
            _GUIDE['files'] = guide_extract(os.path.join(ctx.tmp, 'guide'))
        return _GUIDE['files']


# ---- run ------------------------------------------------------------------------------------------

def scratch(s, d, prog_dir):
    return s.replace('{scratch}', d).replace('{dir}', prog_dir)


def stdin_of(p, e):
    f = os.path.splitext(p)[0] + '.stdin'
    if os.path.exists(f):
        return open(f, 'rb').read()
    return e.stdin


def run_program(ctx, jd, p, cwd, name):
    """suite.rs's run_test for this machine (HOST_TARGET), -O0, an ordinary build."""
    e = expect_of(p)
    pdir = os.path.dirname(p)
    # (Named as the suite names it: tests/run/os_args.kl looks for its name in args[0].)
    stem = os.path.basename(pdir) if os.path.basename(p) == 'main.kl' else os.path.basename(p)[:-3]
    exe = os.path.join(jd, stem + '-O0')
    args = ['build', name, '--target', HOST_TARGET, '-O0', '-o', exe] + e.flags + [os.path.join(pdir, c) for c in e.c_files]
    if e.c_main:
        libdir = os.path.join(jd, 'lib')
        os.makedirs(libdir, exist_ok=True)
        lib = os.path.join(libdir, 'libkl.a')
        a2 = list(args)
        a2[a2.index('-o') + 1] = lib
        b = kl(ctx, a2 + ['--lib'], cwd, env=klc_env(ctx, e))
        if b[0] == 0:
            clang = ctx.env.get('KLC_CLANG', 'clang')
            c = run([clang, '-Wall', '-Werror', '-I', libdir, os.path.join(pdir, e.c_main), lib, '-lm', '-o', exe], jd, env=ctx.env)
            if c[0] != 0:
                res = Result([f'link {c[0]}'] + text('err', c[2]))
                res.problems.append(f'its C main must compile and link, and clang gives status {c[0]}')
                return res
    else:
        b = kl(ctx, args, cwd, env=klc_env(ctx, e))
    extra = [(jd, '{job}')]
    if b[0] != 0:
        res = Result(['build ' + str(b[0])] + text('err', subs_of(ctx, b[2], extra)))
        res.problems += build_problems(b)
        return res
    log = os.path.join(jd, 'mmio.log')
    mock = list(e.mock)
    if e.switches:
        mock.append(f'0xf0040008={e.switches}')
    if e.uart_in:
        mock.append('uart=' + e.uart_in.hex())
    sd = os.path.join(jd, 'scratch')

    def go(merged):
        if os.path.lexists(sd):
            shutil.rmtree(sd)
        os.makedirs(sd)
        env = dict(ctx.env)
        env['KL_MMIO_MOCK'] = ','.join(mock)
        if not merged:
            env['KL_MMIO_LOG'] = log
        for k, v in e.env:
            env[k] = scratch(v, sd, pdir)
        return run([exe] + [scratch(x, sd, pdir) for x in e.args], REPO, stdin_of(p, e), env=env, timeout=RUN_TIMEOUT, merged=merged)
    st, out, err = go(False)
    res = Result()
    rr = rel(p) if p.startswith(REPO + os.sep) else name
    mask = lambda b: subs_of(ctx, b, [(sd, '{scratch}')] + extra)
    err_m = mask(err)
    if rr in LEAK_VARY:
        err_m = mask_allocs(err_m)
    for pat, rep in TRACE_MASKS.get(rr, []):
        err_m = re.sub(pat, rep, err_m)
    code = st if isinstance(st, int) and st >= 0 else (128 - st if isinstance(st, int) else st)
    res.lines = [f'exit {code}'] + text('err', err_m)
    # The program's own lines, checked as the suite checks them.
    sout = out.decode('utf-8', 'replace')
    want = e.stdout
    if e.uart is not None and not e.stdout:
        sout, want = sout.replace('\r\n', '\n'), e.uart
    if sout != want:
        res.problems.append('stdout differs from its `// out:` lines\n' + udiff(want, sout))
    # (klc's trap: SIGILL on x86_64, SIGTRAP on arm64.)
    want_exit = 133 if ON_MAC and e.exit == 132 else e.exit
    if code != want_exit:
        res.problems.append(f'exit status {code}, its `// exit:` says {e.exit}')
    warned = b[2].decode('utf-8', 'replace')
    for s in e.warnings:
        if s not in warned:
            res.problems.append(f'klc\'s warnings lack `{s}` (its `// warning:` line)')
    if warned and not e.warnings:
        res.problems.append('klc warns, and it has no `// warning:` line\n' + warned)
    serr = err.decode('utf-8', 'replace')
    for s in e.stderr:
        if s not in serr:
            res.problems.append(f'stderr lacks `{s}` (its `// stderr:` line)')
    if e.mmio:
        got = open(log, errors='replace').read() if os.path.exists(log) else ''
        if got != ''.join(m + '\n' for m in e.mmio):
            res.problems.append('the mock\'s MMIO log differs from its `// mmio:` lines\n' + udiff(''.join(m + '\n' for m in e.mmio), got))
    if e.merged:
        st2, out2, _ = go(True)
        got = ''.join(ln + '\n' for ln in out2.decode('utf-8', 'replace').split('\n')[:-1] if not ln.startswith('leak check:'))
        if out2 and not out2.endswith(b'\n'):
            got += out2.decode('utf-8', 'replace').split('\n')[-1]
        want2 = ''.join(m + '\n' for m in e.merged)
        if got != want2:
            res.problems.append('stdout and stderr in one file differ from its `// merged:` lines\n' + udiff(want2, got))
        code2 = st2 if isinstance(st2, int) and st2 >= 0 else (128 - st2 if isinstance(st2, int) else st2)
        if code2 != want_exit:
            res.problems.append(f'run again (merged): exit status {code2}, expected {e.exit}')
    return res


def run_jobs(ctx):
    jobs = []
    progs = []
    for d, shard in (('tests/run', 'run-run'), ('tests/hw', 'run-hw'), ('examples', 'run-examples')):
        for p in kl_files(os.path.join(REPO, d)):
            progs.append((p, REPO, rel(p), shard))
    for p in guide_files(ctx):
        g = os.path.relpath(p, os.path.join(ctx.tmp, 'guide'))
        progs.append((p, os.path.join(ctx.tmp, 'guide'), g, 'run-guide'))
    for p, cwd, name, shard in progs:
        e = expect_of(p)
        if e.klc_test or e.errors or not e.on('x86'):
            continue
        key = f'run {name}' if cwd == REPO else f'run guide/{name}'

        def fn(ctx, jd, p=p, cwd=cwd, name=name, e=e):
            why = skipped_here(p, e)
            return Result([], skip=why) if why else run_program(ctx, jd, p, cwd, name)
        jobs.append(Job('run', shard, key, fn))
    jobs.append(Job('run', 'run-checked', 'run tests/checked/paths.kl', checked_paths))
    return jobs


def checked_paths(ctx, jd):
    """suite.rs's checked_paths for this machine, -O0: every case's status and outputs."""
    root = os.path.join(REPO, 'tests')
    src = open(os.path.join(root, 'checked/paths.kl')).read()
    exe = os.path.join(jd, 'paths')
    b = kl(ctx, ['build', 'checked/paths.kl', '--target', HOST_TARGET, '--checked', '-O0', '-o', exe], root)
    res = Result([f'build {b[0]}'] + text('err', subs_of(ctx, b[2])))
    if b[0] != 0:
        return res
    cases = [ln[len('// case '):].split(': ', 1)[0] for ln in src.split('\n') if ln.startswith('// case ') and ': ' in ln]
    for n in cases:
        env = dict(ctx.env)
        env['KL_MMIO_LOG'] = os.path.join(jd, 'paths.mmio')
        env['KL_MMIO_MOCK'] = f'0xf0040008={n}'
        st, out, err = run([exe], jd, env=env, timeout=RUN_TIMEOUT)
        res.lines += [f'case {n} {status(st)}'] + text(f'case {n} out', out) + text(f'case {n} err', subs_of(ctx, err))
    return res


def udiff(a, b, n=40):
    d = gold.intraline(list(difflib.unified_diff(a.split('\n'), b.split('\n'), 'expected', 'got', lineterm='', n=1)))
    if len(d) > n:
        d = d[:n] + [f'... ({len(d) - n} more lines)']
    return '\n'.join(d)


# ---- test -----------------------------------------------------------------------------------------

def transcript(ctx, r, extra=(), cli=False):
    st, out, err = r
    f = lambda b: mask_times(subs_of(ctx, b, extra))
    out, err = f(out), f(err)
    if cli:
        # The compiler's usage (its `--help`), where an error message repeats it whole
        # on stderr, is `{usage}`: `cli --help` (and `help`, `-h`) hold it on stdout.
        u = usage(ctx)
        if u:
            err = err.replace(u, b'{usage}\n')
    return Result([status(st)] + text('out', out) + text('err', err))


_USAGE = {}
# (`--help` is the usage, then the section for klc's own build and tests, pipeline.kl
# `HELP_MORE`, P9, which a usage error doesn't repeat.)
_HELP_MORE = b"\n\n  For klc's own build and tests:\n"


def usage(ctx):
    with _GUIDE_LOCK:
        if ctx.compiler not in _USAGE:
            st, out, _ = kl(ctx, ['--help'], ctx.tmp)
            m = out.find(_HELP_MORE)
            if m >= 0:
                out = out[:m + 1]
            _USAGE[ctx.compiler] = out if st == 0 and len(out) > 200 else None
        return _USAGE[ctx.compiler]


def copy_files(src_dir, dst):
    """SRC_DIR's files (not its directories) into DST. Copies take the umask's mode,
    not the checkout's (a clone's modes are its umask's)."""
    os.makedirs(dst, exist_ok=True)
    for f in sorted(os.listdir(src_dir)):
        if os.path.isfile(os.path.join(src_dir, f)):
            shutil.copyfile(os.path.join(src_dir, f), os.path.join(dst, f))


def copy_tree(src, dst):
    """SRC's tree into DST, the modes the umask's (copy_files)."""
    os.makedirs(dst, exist_ok=True)
    for f in sorted(os.listdir(src)):
        s_, d_ = os.path.join(src, f), os.path.join(dst, f)
        if os.path.isdir(s_):
            copy_tree(s_, d_)
        elif os.path.isfile(s_):
            shutil.copyfile(s_, d_)


def test_jobs(ctx):
    jobs = []
    kt = os.path.join(REPO, 'tests/klctest')

    def add(sub, args, shard='test'):
        cwd = os.path.join(kt, sub) if sub != '.' else kt
        rp = rel(os.path.join(cwd, args[0]))

        def fn(ctx, jd, cwd=cwd, args=args, shard=shard):
            if shard == 'test-baremetal' and not ctx.baremetal:
                return Result(skip='no klausscc or bare-metal kit')
            # (A refusal names the machine: the PC, on a Mac too.)
            c = ctx.pretend if ON_MAC and 'klausscpu-linux' in args else ctx
            return transcript(c, kl(c, ['test'] + args, cwd, timeout=600))
        jobs.append(Job('test', shard, f'test {rp} ' + ' '.join(args[1:]), fn))
    # suite.rs's klc_test_cli.
    for args in (['main.kl'], ['main.kl', '-O0', '-g', '--checked'], ['main.kl', '--filter', 'area'], ['main.kl', '--filter', 'nope'],
                 ['main.kl', '--filter', 'doubles', '--exact'], ['main.kl', '--filter', 'double', '--exact']):
        add('modules', args)
    # Modules in folders (SELF_HOSTING_PLAN §149): the program's, and a program of tests in a folder.
    for args in (['main.kl', '--filter', 'geo.shapes.'], ['tests/t.kl'], ['geo/shapes.kl']):
        add('folders', args)
    for args in (['failing.kl', '--timeout', '0.5', '--', 'one', 'two words'], ['failing.kl', '--filter', 'sees_'], ['checked.kl', '--checked'],
                 ['checked.kl', '--filter', 'leaks'], ['select.kl'], ['exits.kl'], ['background.kl', '--timeout', '1'], ['none.kl'], ['broken.kl'],
                 ['failing.kl', '--target', 'klausscpu-linux']):
        add('.', args)
    # Each file plain, --checked and --leak-check (sh6.py's test form).
    for e in sorted(os.listdir(kt)):
        p = os.path.join(kt, e)
        if os.path.isdir(p):
            if os.path.exists(os.path.join(p, 'main.kl')):
                for extra in (['--timeout', '3'], ['--checked', '--timeout', '3'], ['--leak-check', '--timeout', '3']):
                    add(e, ['main.kl'] + extra)
        elif e.endswith('.kl') and e not in ('baremetal.kl',):
            for extra in (['--timeout', '3'], ['--checked', '--timeout', '3'], ['--leak-check', '--timeout', '3']):
                add('.', [e] + extra)
    # Bare metal, on the emulator (skipped where klausscc or the bare-metal kit isn't).
    for args in (['baremetal.kl', '--target', 'klausscpu-none', '--timeout', '1'], ['baremetal.kl', '--target', 'klausscpu-none', '--checked', '--filter', 'adds'],
                 ['select.kl', '--target', 'klausscpu-none']):
        add('.', args, 'test-baremetal')
    add('bmexit', ['exits.kl', 'exit3.c', '--target', 'klausscpu-none'], 'test-baremetal')
    # The `// klc-test:` files (tests/run's, the guide's `test=`): copied as NAME.kl
    # (beside a directory's modules) and run there (suite.rs's klc_test_file).
    files = [(p, rel(p)) for p in kl_files(os.path.join(REPO, 'tests/run'))]
    files += [(p, 'guide/' + os.path.relpath(p, os.path.join(ctx.tmp, 'guide'))) for p in guide_files(ctx)]
    for p, name in files:
        e = expect_of(p)
        if not e.klc_test:
            continue

        def fn(ctx, jd, p=p, e=e):
            d = os.path.join(jd, 'd')
            if os.path.basename(p) == 'main.kl':
                copy_tree(os.path.dirname(p), d)
                os.remove(os.path.join(d, 'main.kl'))
            os.makedirs(d, exist_ok=True)
            shutil.copyfile(p, os.path.join(d, e.klc_test))
            r = kl(ctx, ['test', e.klc_test] + e.flags, d, timeout=600)
            res = transcript(ctx, r, [(d, '{job}')])
            if r[1].decode('utf-8', 'replace') != e.stdout:
                res.problems.append('klc test\'s output differs from its `// out:` lines\n' + udiff(e.stdout, r[1].decode('utf-8', 'replace')))
            if r[0] != e.exit:
                res.problems.append(f'klc test\'s status {r[0]}, its `// exit:` says {e.exit}')
            return res
        jobs.append(Job('test', 'test', f'test {name}', fn))
    # lib/'s own tests: a copy in a directory of its own (plain, --checked), and in place.
    lib = os.path.join(REPO, 'lib')
    for p in kl_files(lib):
        if '\ntest fn ' not in open(p).read():
            continue
        b = os.path.basename(p)
        for extra in ([], ['--checked']):
            def fn(ctx, jd, p=p, b=b, extra=extra):
                d = os.path.join(jd, 'd')
                os.makedirs(d, exist_ok=True)
                shutil.copyfile(p, os.path.join(d, b))
                return transcript(ctx, kl(ctx, ['test', b] + extra, d, timeout=600), [(d, '{job}')])
            jobs.append(Job('test', 'test', f'test {rel(p)} (a copy) ' + ' '.join(extra), fn))

        def fn(ctx, jd, p=p):
            return transcript(ctx, kl(ctx, ['test', rel(p)], REPO, timeout=600))
        jobs.append(Job('test', 'test', f'test {rel(p)}', fn))
    for p in kl_files(os.path.join(REPO, 'tests/libtests')):
        for extra in ([], ['--checked']):
            def fn(ctx, jd, p=p, extra=extra):
                return transcript(ctx, kl(ctx, ['test', rel(p)] + extra, REPO, timeout=600))
            jobs.append(Job('test', 'test', f'test {rel(p)} ' + ' '.join(extra), fn))
    for j in jobs:
        j.key = j.key.rstrip()
    return jobs


# ---- fmt ------------------------------------------------------------------------------------------

def repo_kl_files():
    out = []
    for r, ds, fs in os.walk(REPO):
        ds[:] = sorted(d for d in ds if d not in ('target', '.git', 'node_modules'))
        out += [os.path.join(r, f) for f in sorted(fs) if f.endswith('.kl')]
    return out


def guide_fences():
    """The guide's Kl fences (suite.rs's fmt_repository): (where, text, fail)."""
    out = []
    gdir = os.path.join(REPO, 'docs/guide')
    for md in sorted(f for f in os.listdir(gdir) if f.endswith('.md')):
        lines = open(os.path.join(gdir, md), encoding='utf-8').read().split('\n')
        if lines and lines[-1] == '':
            lines.pop()
        i = 0
        while i < len(lines):
            if not lines[i].startswith('```') or '`' in lines[i].lstrip('`'):
                i += 1
                continue
            info = lines[i][3:]
            start = j = i + 1
            while j < len(lines) and lines[j] != '```':
                j += 1
            w = info.split()
            if w and w[0] == 'kl' and 'fragment' not in w:
                out.append((f'docs/guide/{md}:{start}', ''.join(ln + '\n' for ln in lines[start:j]).encode(), 'fail' in w))
            i = j + 1
    return out


def fmt_jobs(ctx):
    jobs = []
    for p in repo_kl_files():
        r = rel(p)
        own = r.startswith('tests/fmt/')

        def fn(ctx, jd, p=p, own=own):
            t = open(p, 'rb').read()
            res = kl(ctx, ['fmt', '--stdin'], jd, inp=t)
            if not own and res == (0, t, b''):
                return Result(['same'])
            return transcript(ctx, res)
        jobs.append(Job('fmt', 'fmt-tests' if own else 'fmt-repo', f'fmt {r}', fn))
    for where, t, fail in guide_fences():
        def fn(ctx, jd, t=t):
            res = kl(ctx, ['fmt', '--stdin'], jd, inp=t)
            return Result(['same']) if res == (0, t, b'') else transcript(ctx, res)
        jobs.append(Job('fmt', 'fmt-repo', f'fmt {where}', fn))
    for name, build, cmds in fmt_scenarios():
        for i, (args, inp) in enumerate(cmds):
            for merged in (False, True):
                def fn(ctx, jd, build=build, args=args, inp=inp, merged=merged):
                    return scenario(ctx, jd, build, ['fmt'] + args, inp, merged=merged)
                jobs.append(Job('fmt', 'fmt-cli', f'fmt {name} {i:02} {" ".join(args)}' + (' (merged)' if merged else ''), fn))
    jobs.append(Job('fmt', 'fmt-cli', 'fmt safety hardlink', fmt_safety_hardlink))
    return jobs


def fmt_safety_hardlink(ctx, jd):
    """`klc fmt` on a file with a second name (the KF21 review's M1): under a 16 KB file-size
    limit (SIGXFSZ ignored: a full disk's failed write as EFBIG) the in-place rewrite cut both
    names short and said nothing; now the file is refused, both names as they were."""
    d = os.path.join(jd, 'src')
    os.makedirs(d)
    orig = (MESSY + ''.join(f'// {i:03}: a line of a comment that makes the file larger than the limit\n' for i in range(300))).encode()
    f = os.path.join(d, 'p.kl')
    with open(f, 'wb') as o:
        o.write(orig)
    os.link(f, os.path.join(d, 'h.kl'))

    def pre():
        limits()
        resource.setrlimit(resource.RLIMIT_FSIZE, (LINT_SAFETY_LIMIT, LINT_SAFETY_LIMIT))
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    p = subprocess.run([ctx.compiler, 'fmt', 'p.kl'], cwd=d, env=ctx.env, stdin=subprocess.DEVNULL,
                       capture_output=True, preexec_fn=pre, timeout=COMPILE_TIMEOUT)
    res = Result([status(p.returncode)] + text('out', subs_of(ctx, p.stdout, [(d, '{src}')])) + text('err', subs_of(ctx, p.stderr, [(d, '{src}')])))
    after = open(f, 'rb').read()
    res.lines.append('after: the file ' + ('as it was' if after == orig else 'CHANGED'))
    if after != orig:
        res.problems.append('a file with other hard links was changed')
    h = os.path.join(d, 'h.kl')
    same = os.path.exists(h) and os.path.samefile(f, h)
    res.lines.append('h.kl: ' + ('the same file' if same else 'NOT the same file') + f', {os.stat(f).st_nlink} names')
    if not same:
        res.problems.append('h.kl is no longer a name of p.kl')
    left = sorted(x for x in os.listdir(d) if x not in ('p.kl', 'h.kl'))
    res.lines.append('beside it: ' + (', '.join(left) if left else 'nothing'))
    if left:
        res.problems.append('klc fmt left files beside it: ' + ', '.join(left))
    return res


def scenario(ctx, jd, build, args, inp, env=None, merged=False, timeout=COMPILE_TIMEOUT, cli=False):
    """Build a tree at JD/s and run the compiler with ARGS in it: the transcript and
    the tree left."""
    root = os.path.join(jd, 's')
    os.makedirs(root)
    build(root)
    r = run([ctx.compiler] + args, root, inp, env=env or ctx.env, timeout=timeout, merged=merged)
    res = transcript(ctx, r, [(root, '{dir}')], cli=cli)
    res.lines += [f'tree| {ln}' for ln in tree(root, lambda t: subs_of(ctx, t.encode(), [(root, '{dir}')]).decode())]
    # (Its modes back, so the directory can be removed.)
    for r_, ds, fs in os.walk(root):
        for x in ds + fs:
            try:
                os.chmod(os.path.join(r_, x), 0o755, follow_symlinks=False)
            except (OSError, NotImplementedError):
                pass
    return res


def tree(root, mask=lambda t: t):
    """sh6.py's tree: path, kind, mode, links (their targets through MASK), the
    contents' digest. An executable or archive (ELF, ar) is `binary`, not its digest:
    its bytes are clang's and the linker's, and a -g one holds its directory."""
    out = []
    for r, ds, fs in os.walk(root):
        ds.sort()
        for x in sorted(ds + fs):
            p = os.path.join(r, x)
            rp = os.path.relpath(p, root)
            st = os.lstat(p)
            if os.path.islink(p):
                out.append(f'{rp} link {mask(os.readlink(p))}')
            elif os.path.isdir(p):
                out.append(f'{rp} dir {st.st_mode & 0o7777:o}')
            else:
                b = open(p, 'rb').read()
                d = 'binary' if b.startswith(b'\x7fELF') or b.startswith(b'!<arch>\n') else sha(b)
                out.append(f'{rp} file {st.st_mode & 0o7777:o} n{st.st_nlink} {d}')
                if gold.full() and d != 'binary':
                    # (--against: the contents, not their digest.)
                    out += text(f'  {rp}', mask(b.decode('utf-8', 'surrogateescape')).encode('utf-8', 'surrogateescape'))
    return [ln.encode('utf-8', 'surrogateescape').decode('utf-8', 'backslashreplace') for ln in out]


MESSY = 'fn main()\n{\nlet x=1;\n    print(x);\n}\n'
TIDY = 'fn main() {\n    let x = 1;\n    print(x);\n}\n'


def fmt_scenarios():
    """suite.rs's fmt_cli, as sh6.py has it: (name, build, [(args, stdin)])."""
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

    def mixed_tree(root):
        os.makedirs(os.path.join(root, 'd'))
        for f, t in [('a.kl', MESSY), ('b.kl', 'fn main() { let = ; }\n'), ('c.kl', 'fn f(){let y=2;}\n'), ('e.kl', TIDY)]:
            open(os.path.join(root, 'd', f), 'w').write(t)
        open(os.path.join(root.encode(), b'd/\xffn.kl'), 'w').write(MESSY)
        open(os.path.join(root.encode(), b'd/\xc3x\xe2\x82bad.kl'), 'w').write('fn main() { let = ; }\n')
    mixed = [(['--check', 'd'], None), (['--diff', 'd'], None), (['d'], None), (['--check', 'd/a.kl', 'missing.kl', 'd/c.kl'], None)]
    return [('fmt_cli', cli_tree, cmds), ('mixed', mixed_tree, mixed)]


# ---- doc and doctest -----------------------------------------------------------------------------------

def doc_programs():
    """sh6.py's doc_programs: the sample, examples, tests/run and tests/lsp programs."""
    out = [os.path.join(REPO, 'tests/doc/sample/main.kl')]
    for d in ('examples', 'tests/run', 'tests/lsp'):
        for p in kl_files(os.path.join(REPO, d)):
            if p not in out:
                out.append(p)
    return out


def doc_structs(frag):
    """The text of a fragment's module `shapes`, the tags out, blank lines dropped: what
    `klc doc` says of each struct's and union's fields."""
    t = open(frag, encoding='utf-8').read()
    t = t[t.index('id="kldoc-shapes-top">') + len('id="kldoc-shapes-top">'):]
    t = t.split('<section class="module"', 1)[0]
    return ['doc| ' + ln.rstrip() for ln in html.unescape(re.sub(r'<[^>]*>', '', t)).split('\n') if ln.strip()]


def doc_read(out):
    """Readable lines of the site in OUT (P8b's review, M1: a digest can't be read): each page's
    title, a source page's first line, and the search index's entries but the built-ins'."""
    lines = []
    for f in sorted(os.listdir(out)):
        if not f.endswith('.html'):
            continue
        h = open(os.path.join(out, f), encoding='utf-8').read()
        t = re.search(r'<title>(.*?)</title>', h)
        ln = f'read| {f}: {html.unescape(t.group(1)) if t else "(no title)"}'
        if f.endswith('.kl.html'):
            m = re.search(r'<span class="line" id="L1"><a class="ln" href="#L1">1</a>(.*?)(<span class="line" id="L2"|</code></pre>)', h, re.S)
            first = html.unescape(re.sub(r'<[^>]*>', '', m.group(1))).rstrip('\n') if m else '(no line 1)'
            ln += f': line 1 `{first}`'
        lines.append(ln)
    m = re.search(r'var KLDOC_INDEX = (\[.*?\]);\n', open(os.path.join(out, 'index.html'), encoding='utf-8').read(), re.S)
    for e in json.loads(m.group(1)) if m else []:
        if e[2] != 'built-ins':
            lines.append('read| index ' + json.dumps(e, ensure_ascii=False))
    return lines


def long_sum(n):
    return '/// A long sum.\npub fn f() -> i64 {\n    ' + ' + '.join(['1'] * n) + '\n}\n\nfn main() {}\n'


def doc_jobs(ctx):
    jobs = []

    def copy_of(p):
        def build(root):
            d = os.path.dirname(p)
            if os.path.basename(p) == 'main.kl':
                copy_tree(d, os.path.join(root, 'prog'))
            else:
                os.makedirs(os.path.join(root, 'prog'))
                shutil.copyfile(p, os.path.join(root, 'prog', os.path.basename(p)))
        return build

    def text_of(name, t):
        def build(root):
            os.makedirs(os.path.join(root, 'prog'))
            open(os.path.join(root, 'prog', name), 'w').write(t)
        return build

    def help_file(root):
        open(os.path.join(root, 'help'), 'w').write('a file\n')
    none = lambda root: None
    cases = [('doc', 'doc --lib', none, ['doc', '--lib', '-o', 'out']),
             ('doc', 'doc --lib --private', none, ['doc', '--lib', '--private', '-o', 'out']),
             ('doc', 'doc --lib --fragment', none, ['doc', '--lib', '--fragment', '-', '--source-url', 'https://example.org/kl/']),
             ('doc', 'doc --help', none, ['doc', '--help']),
             ('doc', 'doc --lib with a collections.kl here', lambda root: open(os.path.join(root, 'collections.kl'), 'w').write('fn main( {\n'), ['doc', '--lib', '--fragment', '-'])]
    for bad in (['doc'], ['doc', '--lib', 'x.kl'], ['doc', '--lib', '-o'], ['doc', '--fragment'], ['doc', '--lib', '--fragment', 'f.html', '-o', 'o'],
                ['doc', '--lib', '--source-url', 'u'], ['doc', '--frob'], ['doc', 'missing.kl'], ['doc', 'a.kl', 'b.kl'],
                ['doc', '--lib', '-o', '/dev/null/x'], ['doc', '--lib', '-o', 'help/y']):
        cases.append(('doc', ' '.join(bad), help_file, bad))
    envs = {}  # (a key's `// klc-env:` lines, set in its record `with klc-env`)
    for p in doc_programs():
        base = os.path.basename(p)
        r = rel(p)
        for with_, own in both_envs(expect_of(p)):
            mine = [('doc-programs', f'doc {r}{with_}', copy_of(p), ['doc', f'prog/{base}', '-o', 'out']),
                    ('doc-programs', f'doc {r} --private{with_}', copy_of(p), ['doc', f'prog/{base}', '--private', '-o', 'out']),
                    ('doc-programs', f'doc {r} --fragment{with_}', copy_of(p), ['doc', f'prog/{base}', '--fragment', 'frag.html', '--source-url', 'https://example.org/src/'])]
            cases += mine
            envs.update({x[1]: own for x in mine})
    for p in kl_files(os.path.join(REPO, 'tests/fail')):
        cases.append(('doc-fail', f'doc {rel(p)} --fragment', copy_of(p), ['doc', f'prog/{os.path.basename(p)}', '--fragment', 'frag.html', '--source-url', 'https://example.org/src/']))
    for n in (8000, 16000):
        cases.append(('doc', f'doc long sum {n}', text_of('long.kl', long_sum(n)), ['doc', 'prog/long.kl', '-o', 'out']))
        cases.append(('doc', f'doc long sum {n} --fragment', text_of('long.kl', long_sum(n)), ['doc', 'prog/long.kl', '--fragment', '-']))
    # (P8b's review, M1: module `z` after module `m`, which has a part; its pages read.)
    parts = os.path.join(REPO, 'tests/doc/parts/main.kl')
    cases.append(('doc', 'doc tests/doc/parts/main.kl (read)', copy_of(parts), ['doc', 'prog/main.kl', '-o', 'out']))
    # (PF2: the structs' declarations and members, private fields left out and shown.)
    priv = os.path.join(REPO, 'tests/doc/private/main.kl')
    for with_, own in both_envs(expect_of(priv)):
        for opt in ([], ['--private']):
            key = ' '.join(['doc tests/doc/private/main.kl'] + opt) + f'{with_} (structs)'
            cases.append(('doc', key, copy_of(priv), ['doc', 'prog/main.kl', '--fragment', 'frag.html'] + opt))
            envs[key] = own
    for shard, key, build, args in cases:
        def fn(ctx, jd, build=build, args=args, key=key):
            res = scenario(ctx, jd, build, args, None, env=dict(ctx.env, **envs.get(key, {})))
            if key.endswith('(structs)'):
                # (The status and what klc printed; the text in place of the fragment's digest.)
                res.lines = [ln for ln in res.lines if not ln.startswith('tree|')] + doc_structs(os.path.join(jd, 's', 'frag.html'))
            if key.endswith('(read)'):
                out = os.path.join(jd, 's', 'out')
                res.lines += doc_read(out) if os.path.isdir(out) else ['read| no site']
            return res
        jobs.append(Job('doc', shard, key, fn))
    # `doc --markdown` (hidden) on tests/doc/md: digests.
    md = os.path.join(REPO, 'tests/doc/md')
    for f in sorted(os.listdir(md)) if os.path.isdir(md) else []:
        if f.endswith('.md'):
            def fn(ctx, jd, f=f):
                st, out, err = kl(ctx, ['doc', '--markdown', os.path.join(md, f)], jd)
                return Result([status(st)] + text('out', out, inline=False) + text('err', subs_of(ctx, err)))
            jobs.append(Job('doc', 'doc-md', f'doc --markdown tests/doc/md/{f}', fn))
    return jobs


def doctest_jobs(ctx):
    jobs = []
    sample = os.path.join(REPO, 'tests/doc/sample')
    outcomes = os.path.join(REPO, 'tests/doc/outcomes')

    def copy(d, extra=None):
        def build(root):
            copy_files(d, root)
            if extra:
                extra(root)
        return build

    def empty(root):
        pass

    def lib_cwd(root):
        open(os.path.join(root, 'collections.kl'), 'w').write('fn main( {\n')
        open(os.path.join(root, 'fs.kl'), 'w').write('pub fn mine() {}\n')

    def stray(root):
        open(os.path.join(root, 'doctest_1.kl'), 'w').write('// a user file\n')
        open(os.path.join(root, 'target.txt'), 'w').write('kept\n')
        os.symlink('target.txt', os.path.join(root, 'doctest_2.kl'))

    def deep(root):
        open(os.path.join(root, 'deep.kl'), 'w').write('/// An example with an 8,000-term sum.\n///\n/// ```\n/// let x: i64 = ' + ' + '.join(['1'] * 8000) + ';\n/// assert(x == 8000);\n/// ```\npub fn f() {}\n\nfn main() {}\n')
    cases = [('test --doc --lib', empty, ['test', '--doc', '--lib']),
             ('test --doc --lib --filter collections (collections.kl and fs.kl here)', lib_cwd, ['test', '--doc', '--lib', '--filter', 'collections'])]
    for p in doc_programs():
        if '```' in open(p, errors='replace').read():
            cases.append((f'test --doc {rel(p)}', copy(os.path.dirname(p)), ['test', '--doc', os.path.basename(p)]))
    cases.append(('test --doc tests/doc/sample/shapes.kl', copy(sample), ['test', '--doc', 'shapes.kl']))
    for extra in (['--filter', 'area'], ['--filter', 'x', '--exact'], ['--timeout', '0'], ['--target', 'x86_64-linux'], ['-g'], ['--checked']):
        cases.append((f'test --doc tests/doc/sample/main.kl {" ".join(extra)}', copy(sample), ['test', '--doc', 'main.kl'] + extra))
    for extra in ([], ['--leak-check'], ['--checked'], ['--mmio', 'mock'], ['--filter', 'no_compile'], ['--filter', 'warns'], ['--filter', 'sigsys', '--exact'], ['--filter', 'nothing']):
        cases.append((f'test --doc tests/doc/outcomes/outcomes.kl {" ".join(extra)}'.rstrip(), copy(outcomes), ['test', '--doc', 'outcomes.kl'] + extra))
    cases.append(('test --doc tests/doc/outcomes/outcomes.kl (stray doctest files)', copy(outcomes, stray), ['test', '--doc', 'outcomes.kl']))
    cases.append(('test --doc tests/doc/outcomes/doctest_0.kl', copy(outcomes), ['test', '--doc', 'doctest_0.kl']))
    cases.append(('test --doc tests/doc/outcomes/doctest_0.kl --filter two', copy(outcomes), ['test', '--doc', 'doctest_0.kl', '--filter', 'two']))
    cases.append(('test --doc tests/doc/outcomes/spins.kl --timeout 0.5', copy(outcomes), ['test', '--doc', 'spins.kl', '--timeout', '0.5']))
    cases.append(('test --doc deep.kl (an 8,000-term sum)', deep, ['test', '--doc', 'deep.kl']))
    # (P8b's review, M1: a failing example of module `z`, after module `m` with a part, and a part's
    # example named by its file and line; the program and the part given.)
    parts = os.path.join(REPO, 'tests/doc/parts')
    cases.append(('test --doc tests/doc/parts/main.kl', copy(parts), ['test', '--doc', 'main.kl']))
    cases.append(('test --doc tests/doc/parts/mp.kl', copy(parts), ['test', '--doc', 'mp.kl']))
    for key, build, args in cases:
        # (`--target` this machine, whichever it is, under the PC's key.)
        args = [HOST_TARGET if x == 'x86_64-linux' else x for x in args]

        def fn(ctx, jd, build=build, args=args):
            made = os.path.join(jd, 'made')
            os.makedirs(made)
            build(made)
            want = tree(made)
            res = scenario(ctx, jd, build, args, None, timeout=1200)
            got = [ln[len('tree| '):] for ln in res.lines if ln.startswith('tree| ')]
            res.lines = [ln for ln in res.lines if not ln.startswith('tree| ')]
            res.lines.append('dir unchanged' if got == want else 'dir changed')
            return res
        jobs.append(Job('doctest', 'doctest', key, fn))
    return jobs


# ---- cli ------------------------------------------------------------------------------------------

HELLO = 'fn main() {\n    print("hello\\n");\n}\n'
TESTS = 'fn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n\ntest fn adds() {\n    assert_eq(add(1, 2), 3);\n}\n'


def cli_cases():
    """sh6.py's cli matrix, the cases of the compiler's own commands (build, run, test,
    the top level) and of the environment."""
    opts = {
        'build': ['-o', '--target', '--mmio', '--emit-ll', '-g', '-O0', '-O3', '-O9', '--leak-check', '--checked', '--lib', '-l', '-lm', '--frob', '--', 'x.c', 'other.kl'],
        'run': ['-o', '--target', '--mmio', '--emit-ll', '-g', '-O1', '--leak-check', '--checked', '--lib', '-l', '--', '--frob', '--filter'],
        'test': ['--target', '--mmio', '--filter', '--exact', '--timeout', '-g', '-O2', '--leak-check', '--checked', '--lib', '-o', '--emit-ll', '--', '--frob'],
    }
    values = {'-o': [None, 'out', '-'], '--target': [None, 'x86_64-linux', 'klausscpu-linux', 'klausscpu-none', 'arm64-linux', ''], '--mmio': [None, 'linux', 'mock', 'none'],
              '-l': [None, 'm', '-x'], '--filter': [None, 'add'], '--timeout': [None, '0', '-1', 'x', '1.5', 'inf']}
    files = {'build': 'hello.kl', 'run': 'hello.kl', 'test': 'tests.kl'}
    out = []
    for cmd, os_ in opts.items():
        f = files[cmd]
        for with_file in (True, False):
            base = [cmd] + ([f] if with_file else [])
            out.append((' '.join(base), base, {}))
            for o in os_:
                for v in values.get(o, ['']):
                    args = base + [o] + ([] if v is None or (o not in values) else [v])
                    out.append((' '.join(args), args, {}))
        for o1, o2 in [('--emit-ll', '--lib'), ('--checked', '-g'), ('--lib', '--target'), ('--exact', '--filter')]:
            if o1 in os_ and o2 in os_:
                args = base + [o1, o2] + (['klausscpu-none'] if o2 == '--target' else ['add'] if o2 == '--filter' else [])
                out.append((' '.join(args), args, {}))
    for top in ([], ['help'], ['-h'], ['--help'], ['--help-env'], ['frob']):
        out.append((' '.join(top) or '(none)', top, {}))
    # `klc check`'s usage asked for (stdout, exit 0) and as a usage error (stderr, exit 2), and
    # the option kept for scripts that it takes and the one it doesn't (the P9 review's MINORs).
    for args in (['check', '--help'], ['check', '-h'], ['check'], ['check', 'hello.kl', '--pinned'], ['check', 'hello.kl', '--keep-going']):
        out.append((' '.join(args), args, {}))
    for k, vals in [('KLC_HOST', ['x86_64-linux', 'klausscpu-linux', 'arm', '']), ('KLC_CLANG', ['/nonexistent/clang', 'false']), ('KLC_KLAUSSCPU_RUNTIME', ['/nonexistent']), ('KLAUSSCPU_LLVM_BIN', ['/nonexistent'])]:
        for v in vals:
            for args in (['build', 'hello.kl'], ['build', 'hello.kl', '--target', 'klausscpu-none'], ['build', 'hello.kl', '--target', 'klausscpu-linux'], ['run', 'hello.kl'], ['test', 'tests.kl']):
                out.append((f'{k}={v} {" ".join(args)}', args, {k: v}))
    return out


def cli_jobs(ctx):
    jobs = []

    def build(root):
        open(os.path.join(root, 'hello.kl'), 'w').write(HELLO)
        open(os.path.join(root, 'tests.kl'), 'w').write(TESTS)
        open(os.path.join(root, 'other.kl'), 'w').write(HELLO)
        open(os.path.join(root, 'x.c'), 'w').write('int x(void) { return 1; }\n')
    seen = set()
    for name, args, env in cli_cases():
        if name in seen:
            continue
        seen.add(name)

        def fn(ctx, jd, args=args, env=env):
            e = dict(ctx.cli_env)
            e['XDG_CACHE_HOME'] = os.path.join(jd, 'xdg')
            e.update(env)
            return scenario(ctx, jd, build, args, b'', env=e, cli=True)
        jobs.append(Job('cli', 'cli', f'cli {name}', fn))
    # D3 (SELF_HOSTING_PLAN §98): a program's file that isn't UTF-8, `FILE:LINE:COL: invalid
    # UTF-8 (byte 0xNN)` at its first bad byte (columns in characters; a sequence cut short at the
    # end; a surrogate's encoding).

    def bad(root):
        for f, b in UTF8_FILES.items():
            open(os.path.join(root, f), 'wb').write(b)
    for args in UTF8_CASES:
        def fn(ctx, jd, args=args):
            e = dict(ctx.cli_env)
            e['XDG_CACHE_HOME'] = os.path.join(jd, 'xdg')
            return scenario(ctx, jd, bad, args, b'', env=e, cli=True)
        jobs.append(Job('cli', 'cli', f'cli utf8 {" ".join(args)}', fn))
    return jobs


UTF8_FILES = {'bad.kl': b'fn main() {\n    let s = "\xc3\xa9\xff";\n}\n', 'cut.kl': b'fn main() {}\n// \xe2\x82',
              'surrogate.kl': b'fn main() {\n}\n/* \xed\xa0\x80 */\n'}
UTF8_CASES = [['build', 'bad.kl'], ['run', 'bad.kl'], ['test', 'bad.kl'], ['build', 'cut.kl'], ['build', 'surrogate.kl']]


# ---- driver ---------------------------------------------------------------------------------------
#
# What the compiler asks of clang, the linker and the archiver (§81.7, the h2prep review's
# MINOR-3): the IR does not depend on -O, so no IR record sees whether `-O2` reaches clang.
# Each job builds a small program with stand-ins for the whole toolchain (KLC_CLANG,
# KLC_KLAUSSCPU_CLANG, KLAUSSCPU_LLVM_BIN's clang, ld.lld and llvm-ar, a bare-metal kit of empty
# files in KLC_KLAUSSCPU_RUNTIME) that log their arguments and make the files asked for, so the
# records need no toolchain and are this compiler's command lines alone: `cmd| TOOL ARGS` in
# order (the kit `{kit}`, the job `{job}`, the compiler's temporary directory `{ktmp}`).
# At klausscpu-none the Rust klc compiles the bare-metal runtime's files in one clang call and
# klk one call a file: those records are klk's (stored with build/klc; klc skips them).

DRIVER_FAKE = r'''#!/bin/sh
{ printf '%s' "${0##*/}"; for x in "$@"; do printf ' %s' "$x"; done; printf '\n'; } >> "$KLK_DRIVER_LOG"
prev=
for x in "$@"; do
    if [ "$prev" = -o ] && [ "$x" != - ]; then : > "$x"; fi
    if [ "$prev" = rcs ]; then : > "$x"; fi
    prev=$x
done
exit 0
'''
DRIVER_KIT_FILES = ['picolibc-install/lib/libc.a', 'picolibc-install/include/.keep', 'klausscpu.ld', 'src/crt0.c', 'src/uart_stubs.c', 'src/syscalls.c',
                    'src/stdio_handles.c', 'src/atomic.c', 'exc.h', 'lib/libclang_rt.builtins.a']
FLOAT = 'fn main() {\n    let x = 1.5;\n    print(x * 2.0, "\\n");\n}\n'
DRIVER_MODES = [[], ['-O0'], ['-O1'], ['-O2'], ['-O3'], ['-g'], ['-g', '-O2'], ['--checked'], ['--checked', '-O3'], ['--leak-check'], ['--lib'],
                ['--lib', '-O2', '-g'], ['-l', 'm'], ['x.c'], ['x.c', '-O2', '-g'], ['float.kl'], ['float.kl', '-O3']]
_DRIVER = threading.Lock()


def driver_kit(ctx):
    kit = os.path.join(ctx.tmp, 'driver-kit')
    with _DRIVER:
        if not os.path.exists(kit):
            os.makedirs(kit + '.new/bin')
            fake = os.path.join(kit + '.new/bin', 'fake')
            open(fake, 'w').write(DRIVER_FAKE)
            os.chmod(fake, 0o755)
            for t in ('clang', 'ld.lld', 'llvm-ar', 'klausscpu-clang'):
                os.symlink('fake', os.path.join(kit + '.new/bin', t))
            for f in DRIVER_KIT_FILES:
                os.makedirs(os.path.dirname(os.path.join(kit + '.new/rt', f)), exist_ok=True)
                open(os.path.join(kit + '.new/rt', f), 'w').close()
            os.rename(kit + '.new', kit)
    return kit


def driver_job(ctx, jd, t, mode):
    kit = driver_kit(ctx)
    w = os.path.join(jd, 'w')
    os.makedirs(os.path.join(jd, 't'))
    os.makedirs(w)
    open(os.path.join(w, 'hello.kl'), 'w').write(HELLO)
    open(os.path.join(w, 'float.kl'), 'w').write(FLOAT)
    open(os.path.join(w, 'x.c'), 'w').write('int x(void) { return 1; }\n')
    open(os.path.join(w, 'lib.kl'), 'w').write('export fn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n')
    log = os.path.join(jd, 'driver.log')
    env = dict(ctx.cli_env, TMPDIR=os.path.join(jd, 't'), KLK_DRIVER_LOG=log, KLC_CLANG=os.path.join(kit, 'bin/clang'),
               KLC_KLAUSSCPU_CLANG=os.path.join(kit, 'bin/klausscpu-clang'), KLAUSSCPU_LLVM_BIN=os.path.join(kit, 'bin'),
               KLC_KLAUSSCPU_RUNTIME=os.path.join(kit, 'rt'), XDG_CACHE_HOME=os.path.join(jd, 'xdg'))
    prog = 'float.kl' if 'float.kl' in mode else 'lib.kl' if '--lib' in mode else 'hello.kl'
    rest = [m for m in mode if m != 'float.kl']
    out = 'libx.a' if '--lib' in rest else 'out'
    st, _, err = run([ctx.compiler, 'build', prog, '--target', t, '-o', out] + rest, w, env=env)

    def mask(b):
        b = b.replace(kit.encode(), b'{kit}').replace(jd.encode(), b'{job}')
        return subs_of(ctx, re.sub(rb'\{job\}/t/klc-[^/\s]*|/tmp/klc-[^/\s]*', b'{ktmp}', b))
    cmds = open(log, 'rb').read() if os.path.exists(log) else b''
    return Result([status(st)] + text('err', mask(err)) + text('cmd', mask(cmds), inline=True))


def driver_jobs(ctx):
    jobs = []
    for t in TARGETS:
        for mode in DRIVER_MODES:
            jobs.append(Job('driver', 'driver', f'driver build {t} {" ".join(mode)}'.rstrip(), lambda ctx, jd, t=t, mode=mode: driver_job(ctx, jd, t, mode)))
    return jobs


# ---- lint, lintfix, lintrun (klc lint, SELF_HOSTING_PLAN §86) ------------------------------------

LINT_MARK = re.compile(r'//\s*lint:\s*([a-z_, ]+?)\s*$')
LINT_ARGS = '// lint-args:'
LINT_HEAD = re.compile(r'^(.*?):(\d+):\d+: (?:warning|error): ')
LINT_NOTE = re.compile(r'^  = note: lint `([a-z_]+)` \(')
LINT_FIXED = re.compile(r'^klc lint: (.*): fixed (\d+) \((.*)\)$')
LINT_NOT_APPLIED = re.compile(r'^klc lint: (.*): (\d+) fix(?:es)? not applied \((.*)\)$')
LINT_ENV = '// lint-env:'
LINT_RUN = '// lint-run'
LINT_CRLF = '// lint-crlf'


def lint_target(e):
    """The target a corpus program is linted at: the run family's, x86_64-linux, if the
    program runs there, else its first."""
    for t in ('x86', 'linux', 'baremetal'):
        if e.on(t):
            return TMAP[t]
    return 'x86_64-linux'


def lint_args(p):
    """A tests/lint file's own `// lint-args:` (its first lines)."""
    out = []
    for ln in open(p, encoding='utf-8').read().split('\n'):
        if ln.startswith(LINT_ARGS):
            out += words(ln[len(LINT_ARGS):])
    return out


def lint_env(ctx, p):
    """ctx.env with a tests/lint file's own `// lint-env: NAME=VALUE...` (e.g. lint.kl's hidden
    KLK_LINT_SPOIL) and `// klc-env:` lines, or None for ctx.env."""
    extra = list(expect_of(p).klc_env.items())
    for ln in open(p, encoding='utf-8').read().split('\n'):
        if ln.startswith(LINT_ENV):
            extra += [w.split('=', 1) for w in words(ln[len(LINT_ENV):]) if '=' in w]
    if not extra:
        return None
    env = dict(ctx.env)
    env.update(extra)
    return env


def lint_runs(p):
    """Does the tests/lint file ask (`// lint-run`) for its program to be run before and after
    --fix?"""
    return any(ln.startswith(LINT_RUN) for ln in open(p, encoding='utf-8').read().split('\n'))


def lint_reported(err, name):
    """The (line, lint) of each lint diagnostic klc lint wrote for the file NAME."""
    out, cur = set(), None
    for ln in err.decode('utf-8', 'replace').split('\n'):
        m = LINT_HEAD.match(ln)
        if m:
            cur = (m.group(1), int(m.group(2)))
            continue
        m = LINT_NOTE.match(ln)
        if m and cur and cur[0] == name:
            out.add((cur[1], m.group(1)))
    return out


def lint_marks(p):
    """The (line, lint) of each `// lint: NAME[, NAME]` mark of P."""
    out = set()
    for i, ln in enumerate(open(p, encoding='utf-8').read().split('\n'), 1):
        m = LINT_MARK.search(ln)
        if m and not ln.lstrip().startswith('//'):
            for n in m.group(1).split(','):
                if n.strip():
                    out.add((i, n.strip()))
    return out


def mark_problems(p, name, err):
    """The checker of 5.1: the marks of a tests/lint file are what klc lint reports."""
    want, got = lint_marks(p), lint_reported(err, name)
    probs = []
    for ln, n in sorted(want - got):
        probs.append(f'{name}:{ln}: marked `// lint: {n}`, not reported')
    for ln, n in sorted(got - want):
        probs.append(f'{name}:{ln}: `{n}` reported, not marked')
    return probs


def lint_files():
    """tests/lint's files (every .kl file under it: each is a root)."""
    out = []
    root = os.path.join(REPO, 'tests/lint')
    for r, ds, fs in os.walk(root):
        ds.sort()
        out += [os.path.join(r, f) for f in sorted(fs) if f.endswith('.kl')]
    return out


def lint_jobs(ctx):
    """`lint`: `klc lint` on tests/lint (its marks checked) and on the corpus, the status and
    the whole of stderr stored; the command's usage, --list and --explain."""
    jobs = []
    for p in lint_files():
        name = rel(p)

        def fn(ctx, jd, p=p, name=name):
            r = kl(ctx, ['lint'] + lint_args(p) + [name], REPO, env=klc_env(ctx, expect_of(p)))
            res = transcript(ctx, r)
            if r[0] in (0, 1):
                res.problems += mark_problems(p, name, r[2])
            return res
        jobs.append(Job('lint', 'lint-lint', f'lint {name}', fn))
    progs = []
    for d, shard in (('tests/run', 'lint-run'), ('tests/hw', 'lint-hw'), ('examples', 'lint-examples'), ('tests/libtests', 'lint-libtests')):
        for p in kl_files(os.path.join(REPO, d)):
            progs.append((p, REPO, rel(p), shard, f'lint {rel(p)}'))
    for p in guide_files(ctx):
        g = os.path.relpath(p, os.path.join(ctx.tmp, 'guide'))
        progs.append((p, os.path.join(ctx.tmp, 'guide'), g, 'lint-guide', f'lint guide/{g}'))
    for p, cwd, name, shard, key in progs:
        e = expect_of(p)
        if e.errors:
            continue

        for with_, own in both_envs(e):
            def fn(ctx, jd, cwd=cwd, name=name, e=e, own=own):
                return transcript(ctx, kl(ctx, ['lint', '--target', lint_target(e), name], cwd, env=dict(ctx.env, **own)))
            jobs.append(Job('lint', shard, key + with_, fn))
    cases = [['--list'], ['--help'], [], ['--frobnicate', 'x.kl'], ['--explain'], ['--explain', 'unused_varable'],
             ['-W', 'warnings', 'x.kl'], ['--target', 'z80', 'x.kl'], ['--mmio', 'none', 'x.kl'], ['no_such_file.kl'],
             ['--lib'], ['-D', 'warnings', '--lib', '--target', 'klausscpu-none'], ['--lib', 'x.kl'], ['--lib', '--fix'],
             ['-D', 'needless_range_loop', '--lib']]
    cases += [['--explain', n] for n in LINT_NAMES]
    for args in cases:
        def fn(ctx, jd, args=args):
            return transcript(ctx, kl(ctx, ['lint'] + args, jd), extra=[(jd, '{job}')])
        jobs.append(Job('lint', 'lint-cli', 'lint-cli ' + ' '.join(args), fn))

    def registry(ctx, jd):
        r = kl(ctx, ['lint', '--names'], jd)
        res = transcript(ctx, r, extra=[(jd, '{job}')])
        res.problems += registry_problems(r[1].decode('utf-8', 'replace'))
        return res
    jobs.append(Job('lint', 'lint-cli', 'lint-cli --names', registry))

    def seed_attrs(ctx, jd):
        # (The seed can't read a lint attribute, so klk's modules carry none: ARCHITECTURE §7,
        # lint design 2.3. Fails in seconds what bootstrap/build.sh would fail in minutes.)
        found = klk_lint_attributes()
        res = Result([f'klk lint attributes: {len(found)}'])
        res.problems += [f'{where}: a lint attribute in klk (klk/.kllint sets klk\'s levels)' for where in found]
        return res
    jobs.append(Job('lint', 'lint-cli', 'lint klk attributes', seed_attrs))
    for case in LINT_SAFETY:
        jobs.append(Job('lint', 'lint-cli', f'lint-cli --fix safety {case}', lambda ctx, jd, case=case: lint_safety(ctx, jd, case)))
    return jobs


# ---- `klc lint --fix` never damages the file (the third review's M1, KF21, SELF_HOSTING_PLAN §131)
#
# Each case runs `klc lint --fix p.kl` on a program with one fix (`while true` to `loop`), padded
# with a comment past 16 KB, under KLK_LINT_PAUSE=1: --fix stops before it writes, and the file
# must still be as it was there (every trial was in memory). Then the case: `interrupt` sends
# SIGINT to the command there; `changed` saves a line to the file meanwhile; `rodir` makes the
# directory read-only, `readonly` the file; `full` runs with a 16 KB file-size limit (SIGXFSZ
# ignored: a full disk's ENOSPC as EFBIG); `link` fixes p.kl, a symbolic link to real/q.kl; `ok`
# lets it write. The KF21 review's: `hardlink` gives p.kl a second name, h.kl, under `full`'s
# limit (its M1: the in-place rewrite cut both names short; now refused, both as they were);
# `module` has p.kl use m.kl, saved meanwhile (its m3: p.kl's fix was judged with m.kl's old text,
# so p.kl isn't written either). The record: the status, stderr, the file's state and what else
# is left beside it (a temporary file would be). The expected state is a problem when it isn't met.
LINT_SAFETY = ['ok', 'interrupt', 'changed', 'rodir', 'readonly', 'full', 'link', 'hardlink', 'module']
LINT_SAFETY_LIMIT = 16384
LINT_SAFETY_TEXT = ('fn main() {\n    var n = 0;\n    while true {\n        n += 1;\n        if n == 3 {\n            break;\n'
                    '        }\n    }\n    print(n, "\\n");\n}\n'
                    + ''.join(f'// {i:03}: a line of a comment that makes the file larger than the limit\n' for i in range(300)))


def lint_safety(ctx, jd, case):
    if case in ('rodir', 'readonly') and os.geteuid() == 0:
        return Result(skip='run as root: a read-only mode doesn\'t stop it')
    d = os.path.join(jd, 'src')
    os.makedirs(d)
    orig = LINT_SAFETY_TEXT.encode()
    if case == 'module':
        orig = b'use m;\n' + orig.replace(b'print(n, "\\n");', b'print(n + m.g(), "\\n");', 1)
        with open(os.path.join(d, 'm.kl'), 'wb') as o:
            o.write(b'pub fn g() -> i64 {\n    7\n}\n')
    fixed = orig.replace(b'while true {', b'loop {', 1)
    saved = b'// saved while klc lint ran\n'
    f = os.path.join(d, 'p.kl')
    real = f
    if case == 'link':
        os.makedirs(os.path.join(d, 'real'))
        real = os.path.join(d, 'real', 'q.kl')
        os.symlink('real/q.kl', f)
    with open(real, 'wb') as o:
        o.write(orig)
    if case == 'hardlink':
        os.link(f, os.path.join(d, 'h.kl'))

    def pre():
        limits()
        if case in ('full', 'hardlink'):
            resource.setrlimit(resource.RLIMIT_FSIZE, (LINT_SAFETY_LIMIT, LINT_SAFETY_LIMIT))
            signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    env = dict(ctx.env or os.environ, KLK_LINT_PAUSE='1')
    p = subprocess.Popen([ctx.compiler, 'lint', '--fix', 'p.kl'], cwd=d, env=env, stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, preexec_fn=pre, start_new_session=True)
    watchdog = threading.Timer(COMPILE_TIMEOUT, lambda: os.killpg(p.pid, signal.SIGKILL))
    watchdog.start()
    res = Result()
    err = b''
    try:
        while True:
            ln = p.stderr.readline()
            err += ln
            if not ln or b'paused before writing' in ln:
                break
        here = open(real, 'rb').read()
        res.lines.append('at the pause: the file ' + ('as it was' if here == orig else 'CHANGED'))
        if here != orig:
            res.problems.append('--fix wrote the file before it was done')
        if case == 'interrupt':
            os.killpg(p.pid, signal.SIGINT)
            out, rest = p.communicate()
        else:
            if case == 'changed':
                with open(real, 'ab') as o:
                    o.write(saved)
            elif case == 'module':
                with open(os.path.join(d, 'm.kl'), 'ab') as o:
                    o.write(saved)
            elif case == 'rodir':
                os.chmod(d, 0o555)
            elif case == 'readonly':
                os.chmod(real, 0o444)
            out, rest = p.communicate(b'\n')
    finally:
        watchdog.cancel()
        os.chmod(d, 0o755)
    err += rest
    res.lines = [status(p.returncode)] + text('out', subs_of(ctx, out, [(d, '{src}')])) + text('err', subs_of(ctx, err, [(d, '{src}')])) + res.lines
    after = open(real, 'rb').read()
    want = {'ok': fixed, 'link': fixed, 'changed': orig + saved}.get(case, orig)
    name = {orig: 'as it was', fixed: 'fixed', orig + saved: 'as it was, with the line saved meanwhile'}.get(after, 'OTHER')
    res.lines.append('after: the file ' + name)
    if after != want:
        res.problems.append(f'the file should be {"fixed" if want == fixed else "as it was"}, and it is {name}')
    if case == 'link' and not os.path.islink(f):
        res.problems.append('p.kl is no longer a symbolic link')
    if case == 'hardlink':
        h = os.path.join(d, 'h.kl')
        same = os.path.exists(h) and os.path.samefile(f, h)
        res.lines.append('h.kl: ' + ('the same file' if same else 'NOT the same file') + f', {os.stat(f).st_nlink} names')
        if not same:
            res.problems.append('h.kl is no longer a name of p.kl')
    left = sorted(x for x in os.listdir(d) if x not in ('p.kl', 'real', 'h.kl', 'm.kl'))
    left += sorted('real/' + x for x in (os.listdir(os.path.join(d, 'real')) if case == 'link' else []) if x != 'q.kl')
    res.lines.append('beside it: ' + (', '.join(left) if left else 'nothing'))
    if left:
        res.problems.append('--fix left files beside it: ' + ', '.join(left))
    return res


LINT_ATTR = re.compile(r'#\[\s*(allow|warn|deny)\s*\(')


def kl_code_lines(text):
    """Each line of the Kl source `text` with its strings, character literals and comments blanked
    out (block comments nest and may span lines, as may strings): what is left is code."""
    out, cur = [], []
    i, n, depth, in_str = 0, len(text), 0, False
    while i < n:
        c = text[i]
        if c == '\n':
            out.append(''.join(cur))
            cur = []
            i += 1
        elif depth > 0:
            if text.startswith('*/', i):
                depth -= 1
                i += 2
            elif text.startswith('/*', i):
                depth += 1
                i += 2
            else:
                i += 1
        elif in_str:
            if c == '\\' and i + 1 < n and text[i + 1] != '\n':
                i += 2
            else:
                in_str = c != '"'
                i += 1
        elif c == '"':
            in_str = True
            cur.append(' ')
            i += 1
        elif text.startswith('//', i):
            while i < n and text[i] != '\n':
                i += 1
        elif text.startswith('/*', i):
            depth = 1
            i += 2
        elif c == "'" and text.startswith('\\', i + 1):
            j = text.find("'", i + 3)
            i = n if j < 0 else j + 1
            cur.append(' ')
        elif c == "'" and i + 2 < n and text[i + 2] == "'":
            i += 3
            cur.append(' ')
        else:
            cur.append(c)
            i += 1
    out.append(''.join(cur))
    return out


def klk_lint_attributes():
    """Each `FILE:LINE` of klk/*.kl with a lint attribute anywhere in its code (not in a comment
    or a string; `#[derive(Clone)] #[allow(x)]` too, the L1b review's NIT 6)."""
    out = []
    d = os.path.join(REPO, 'klk')
    for f in sorted(os.listdir(d)):
        if f.endswith('.kl'):
            for i, ln in enumerate(kl_code_lines(open(os.path.join(d, f), encoding='utf-8').read()), 1):
                if LINT_ATTR.search(ln):
                    out.append(f'klk/{f}:{i}')
    return out


# klc's registry of lint names (klk/lintnames.kl, L1b), as `klc lint --names` prints it.
LINT_REGISTRY = os.path.join(REPO, 'tests/lint/registry.txt')


def registry_problems(out):
    """The registry is append-only (lint design 2.2): tests/lint/registry.txt's lines must be the
    first lines of `klc lint --names`, in order (a name removed, renamed or moved fails), and the
    file must hold them all (a new name is added to it in the same change)."""
    have = [ln for ln in out.split('\n') if ln]
    with open(LINT_REGISTRY, encoding='utf-8') as f:
        stored = [ln for ln in f.read().split('\n') if ln and not ln.startswith('#')]
    probs = []
    if have[:len(stored)] != stored:
        for i, ln in enumerate(stored):
            if i >= len(have) or have[i] != ln:
                probs.append(f'tests/lint/registry.txt: `{ln}` is not the registry\'s line {i + 1} (the registry is append-only)')
                break
    elif len(have) > len(stored):
        probs.append(f'tests/lint/registry.txt lacks the registry\'s new names: {", ".join(have[len(stored):])}')
    return probs


# klc lint's names, each with its `--explain` record: tests/lint/registry.txt's (the registry,
# klk/lintnames.kl, which lint.kl's `test fn registry_files` holds it to; LINTREG, §141).
with open(LINT_REGISTRY, encoding='utf-8') as _f:
    LINT_NAMES = [ln.split()[0] for ln in _f if ln.strip() and not ln.startswith('#')]


def lint_fix_lines(ctx, err, extra=(), pat=LINT_FIXED):
    """klc lint --fix's `fixed` lines (masked); with pat=LINT_NOT_APPLIED its `not applied'."""
    out = []
    for ln in mask_times(subs_of(ctx, err, extra)).decode('utf-8', 'replace').split('\n'):
        if pat.match(ln):
            out.append(ln)
    return out


def lint_run_both(ctx, jd, name, before_dir, after_dir):
    """`// lint-run` (the L1a review's fix-ups): the program run on this machine, plain and
    --checked, as written (BEFORE_DIR) and fixed (AFTER_DIR): the record lines (the fixed
    program's status and output) and the problems (a run that differs)."""
    lines, probs = [], []
    for flags in ([], ['--checked']):
        got = []
        for d in (before_dir, after_dir):
            st, out, err = kl(ctx, ['run', '--target', HOST_TARGET] + flags + [name], d)
            got.append((st, mask_times(subs_of(ctx, out, [(d, '{copy}')])), mask_times(subs_of(ctx, err, [(d, '{copy}')]))))
        tag = 'run' + ('-checked' if flags else '')
        if not flags:
            lines += [f'{tag} status {got[1][0]}'] + text(tag, got[1][1]) + text(tag + '-err', got[1][2])
        if masked_leaks(got[0]) != masked_leaks(got[1]):
            probs.append(f'the fixed program\'s `klc run {" ".join(flags + [name])}` differs from the original\'s\n'
                         + udiff((got[0][1] + got[0][2]).decode('utf-8', 'replace'), (got[1][1] + got[1][2]).decode('utf-8', 'replace')))
        lines.append(f'{tag}: ' + ('the same before and after --fix' if masked_leaks(got[0]) == masked_leaks(got[1]) else 'DIFFERS after --fix'))
    return lines, probs


LEAK_COUNTS = re.compile(rb'(leak check: 0 allocations outstanding) \(\d+ allocated, \d+ freed\)')


def masked_leaks(run):
    """A run (status, stdout, stderr) with --checked's leak-check counts masked when nothing is
    outstanding: a fix may allocate less (`redundant_format` builds no inner `String`, L4), which
    is not a change of behaviour; a leak still differs."""
    return (run[0], LEAK_COUNTS.sub(rb'\1', run[1]), LEAK_COUNTS.sub(rb'\1', run[2]))


def lintfix_jobs(ctx):
    """`lintfix`: for tests/lint, `klc lint --fix` (with the file's `// lint-args:`) on a copy of
    its directory: the fixes applied and the edited text as a diff; then the copy must check,
    be formatted (`fmt --check`), and a second `--fix` must change nothing (the fixed point)."""
    jobs = []
    for p in lint_files():
        name = rel(p)

        def fn(ctx, jd, p=p, name=name):
            src = os.path.join(jd, 'src')
            copy_tree(os.path.join(REPO, 'tests/lint'), os.path.join(src, 'tests/lint'))
            # (`// lint-crlf`: the copy is given CR LF line endings first; the repository's files
            # stay LF, which the suite's `fmt --check` of the repository needs.)
            orig_b = open(p, 'rb').read()
            if any(ln.startswith(LINT_CRLF) for ln in orig_b.decode('utf-8', 'replace').split('\n')):
                orig_b = orig_b.replace(b'\r\n', b'\n').replace(b'\n', b'\r\n')
                open(os.path.join(src, name), 'wb').write(orig_b)
            args = lint_args(p)
            env = lint_env(ctx, p)
            kw = {'env': env} if env else {}
            r = kl(ctx, ['lint', '--fix'] + args + [name], src, **kw)
            fixed = lint_fix_lines(ctx, r[2], [(src, '{copy}')])
            res = Result([status(r[0])] + fixed + lint_fix_lines(ctx, r[2], [(src, '{copy}')], LINT_NOT_APPLIED))
            if lint_runs(p):
                orig = os.path.join(jd, 'orig')
                copy_tree(os.path.join(REPO, 'tests/lint'), os.path.join(orig, 'tests/lint'))
                ls, ps = lint_run_both(ctx, jd, name, orig, src)
                res.lines += ls
                res.problems += ps
            if not fixed:
                return res
            before = orig_b.decode('utf-8').split('\n')
            after = open(os.path.join(src, name), encoding='utf-8', newline='').read().split('\n')
            res.lines += [('diff| ' + d if d else 'diff|').replace('\r', '\\r') for d in difflib.unified_diff(before, after, 'before', 'after', lineterm='', n=0)][2:]
            # (Only the root's file may change: tests/lint's programs are one file each.)
            for q in lint_files():
                if q != p and open(q, 'rb').read() != open(os.path.join(src, rel(q)), 'rb').read():
                    res.problems.append(f'--fix changed {rel(q)} too')
            tgt = args[args.index('--target'):args.index('--target') + 2] if '--target' in args else []
            c = kl(ctx, ['check'] + tgt + [name], src)
            if c[0] != 0:
                res.problems.append('the fixed program does not check:\n' + c[2].decode('utf-8', 'replace')[:2000])
            # (CR LF: fmt writes LF, so a CR LF file is judged with its line endings made LF, and
            # it must have no lone CR, which fmt refuses as a syntax error: the L1a review's MINOR 4.)
            raw = open(os.path.join(src, name), 'rb').read()
            fname = name
            if b'\r\n' in orig_b:
                if re.search(rb'\r(?!\n)', raw):
                    res.problems.append('the fixed CR LF program has a lone CR')
                fname = name[:-3] + '-lf.kl'
                open(os.path.join(src, fname), 'wb').write(raw.replace(b'\r\n', b'\n'))
                res.lines.append('CR LF: checked for a lone CR; fmt --check with LF line endings')
            f = kl(ctx, ['fmt', '--check', fname], src)
            if f[0] != 0:
                res.problems.append('the fixed program is not formatted (fmt --check):\n' + (f[1] + f[2]).decode('utf-8', 'replace')[:2000])
            if fname != name:
                os.remove(os.path.join(src, fname))
            again = kl(ctx, ['lint', '--fix'] + args + [name], src, **kw)
            if lint_fix_lines(ctx, again[2]):
                res.problems.append('a second --fix changed it again (no fixed point): ' + ' '.join(lint_fix_lines(ctx, again[2])))
            return res
        jobs.append(Job('lintfix', 'lintfix-lint', f'lintfix {name}', fn))
    return jobs


_RUN_STORED = {}
LINTRUN_RENAMED = re.compile(r'\(dropping `_(\w+)`\)')
_WORD_U = re.compile(r'(?<!\w)_(\w+)')


def renamed_names(before_dir, after_dir):
    """The names an `unused_variable` fix renamed: each `_x` written more often in the fixed
    copy's .kl files than in the original's (the L1a review's NIT 11: only these are compared
    as the old names)."""
    out = set()
    for r, _, fs in os.walk(after_dir):
        for f in fs:
            if not f.endswith('.kl'):
                continue
            a = os.path.join(r, f)
            b = os.path.join(before_dir, os.path.relpath(a, after_dir))
            if not os.path.isfile(b):
                continue
            old = collections.Counter(_WORD_U.findall(open(b, encoding='utf-8', errors='replace').read()))
            new = collections.Counter(_WORD_U.findall(open(a, encoding='utf-8', errors='replace').read()))
            out |= {w for w in new if new[w] > old[w]}
    return out


def stored_run(shard, key):
    with _GUIDE_LOCK:
        if shard not in _RUN_STORED:
            _RUN_STORED[shard] = read_shard(shard)
            if ON_MAC:
                mac = read_shard(MAC_SHARD)
                _RUN_STORED[shard].update({k: mac[k] for k in _RUN_STORED[shard] if k in mac})
        return _RUN_STORED[shard].get(key)


def lintrun_jobs(ctx):
    """`lintrun` (lint-design.md 5.2): each program of the run family copied, `klc lint --fix
    -W all` on the copy (at x86_64-linux, as it is run), then built and run as the run family
    does: its record must be the stored `run` record. This record holds only the fixes applied
    (`unchanged`: none, and nothing is run)."""
    jobs = []
    progs = []
    for d, shard in (('tests/run', 'run'), ('tests/hw', 'hw'), ('examples', 'examples')):
        for p in kl_files(os.path.join(REPO, d)):
            progs.append((p, REPO, rel(p), shard))
    gdir = os.path.join(ctx.tmp, 'guide')
    for p in guide_files(ctx):
        progs.append((p, gdir, os.path.relpath(p, gdir), 'guide'))
    for p, cwd, name, group in progs:
        e = expect_of(p)
        if e.klc_test or e.errors or not e.on('x86'):
            continue
        run_key = f'run {name}' if cwd == REPO else f'run guide/{name}'
        key = 'lint' + run_key

        def fn(ctx, jd, p=p, cwd=cwd, name=name, group=group, e=e, run_key=run_key, own={}):
            why = skipped_here(p, e)
            if why:
                return Result([], skip=why)
            src = os.path.join(jd, 'src')
            pdir = os.path.dirname(p)
            dst = os.path.join(src, os.path.dirname(name))
            if os.path.basename(p) == 'main.kl':
                copy_tree(pdir, dst)
            else:
                os.makedirs(dst, exist_ok=True)
                stem = os.path.basename(p)[:-3]
                for f in [os.path.basename(p), stem + '.stdin'] + e.c_files + ([e.c_main] if e.c_main else []):
                    if os.path.isfile(os.path.join(pdir, f)):
                        os.makedirs(os.path.dirname(os.path.join(dst, f)), exist_ok=True)
                        shutil.copyfile(os.path.join(pdir, f), os.path.join(dst, f))
            r = kl(ctx, ['lint', '--fix', '-W', 'all', '--target', 'x86_64-linux', name], src, env=dict(ctx.env, **own))
            fixed = lint_fix_lines(ctx, r[2], [(src, '{copy}')])
            if r[0] not in (0, 1):
                return Result([status(r[0])] + text('err', mask_times(subs_of(ctx, r[2], [(src, '{copy}')]))))
            missed = lint_fix_lines(ctx, r[2], [(src, '{copy}')], LINT_NOT_APPLIED)
            if not fixed:
                return Result(['unchanged'] + missed)
            res = Result(fixed + missed)
            jr = os.path.join(jd, 'run')
            os.makedirs(jr)
            got = run_program(ctx, jr, os.path.join(src, name), src, name)
            want = stored_run('run-' + group, run_key)
            # (A binding renamed `_x` is named so in klc checked's drop messages: the one
            # difference a rename may make, compared as the old name and said in the record.)
            ren = renamed_names(pdir, os.path.dirname(os.path.join(src, name))) if any('unused_variable' in f for f in fixed) else set()
            norm = (lambda ls: [LINTRUN_RENAMED.sub(lambda m: f'(dropping `{m.group(1)}`)' if m.group(1) in ren else m.group(0), ln) for ln in ls]) if ren else list
            lines = norm(got.lines)
            renamed = lines != got.lines
            if want is not None:
                want = norm(want)
            err = '\n'.join(ln[5:] for ln in lines if ln.startswith('err| '))
            # (klc's own warnings name the old places and bindings, which a fix moves.)
            own = [x for x in got.problems if not x.startswith("klc's warnings lack `") and not (x.startswith('stderr lacks `') and renamed
                                                    and x[len('stderr lacks `'):x.rindex('` (its')] in err)]
            if want is None:
                res.problems.append(f'no stored record `{run_key}` to compare with')
            elif lines != want:
                res.problems.append(f'the fixed program\'s run differs from the stored `{run_key}`\n' + udiff('\n'.join(want), '\n'.join(lines)))
            res.problems += ['the fixed program: ' + x for x in own]
            ok = lines == want and not own
            res.lines.append(('run as stored' if ok else 'run DIFFERS') + (' (with renamed bindings in drop messages)' if renamed else ''))
            return res
        for with_, own in both_envs(e):
            jobs.append(Job('lintrun', 'lintrun-' + group, key + with_, lambda ctx, jd, fn=fn, own=own: fn(ctx, jd, own=own)))
    return jobs


JOBS = {'build': build_jobs, 'run': run_jobs, 'test': test_jobs, 'fmt': fmt_jobs, 'doc': doc_jobs, 'doctest': doctest_jobs, 'cli': cli_jobs, 'driver': driver_jobs,
        'lint': lint_jobs, 'lintfix': lintfix_jobs, 'lintrun': lintrun_jobs}


# ---- the stored records -------------------------------------------------------------------------------

def shard_path(shard):
    return os.path.join(EXPECT, shard + '.txt')


def read_shard(shard):
    """{key: [lines]} of a shard file (none: empty)."""
    out = {}
    p = shard_path(shard)
    if not os.path.exists(p):
        return out
    cur = None
    for ln in open(p, encoding='utf-8').read().split('\n'):
        if ln.startswith('== '):
            cur = ln[3:]
            if cur in out:
                raise SystemExit(f'expect.py: {p}: the key `{cur}` twice')
            out[cur] = []
        elif ln and cur is not None:
            out[cur].append(ln)
    return out


MAC_HEAD = '''# A Mac's own expected results: the records of the other files whose answer there is truly the
# machine's (SELF_HOSTING_PLAN §157). klk/tools/expect.py on a Mac reads them in place of those,
# and its --update writes here only.
'''
SHARD_HEAD = '''# Expected results ({shard}): klk/tools/expect.py writes this file (--update) and checks
# it; SELF_HOSTING_PLAN.md §70 and tests/expect/README say what each record holds.
'''


def write_shard(shard, recs):
    os.makedirs(EXPECT, exist_ok=True)
    with open(shard_path(shard), 'w', encoding='utf-8') as f:
        f.write(MAC_HEAD if shard == MAC_SHARD else SHARD_HEAD.format(shard=shard))
        for k in sorted(recs):
            f.write(f'\n== {k}\n')
            for ln in recs[k]:
                f.write(ln + '\n')


def read_sums():
    out = {}
    if os.path.exists(IR_SUMS):
        for ln in open(IR_SUMS).read().split('\n'):
            if ln and not ln.startswith('#') and ' ' in ln:
                h, k = ln.split(' ', 1)
                out[k] = h
    return out


def write_sums(order, sums):
    with open(IR_SUMS, 'w') as f:
        f.write(IR_SUMS_HEAD + '\n')
        for k in order:
            if sums.get(k):
                f.write(f'{sums[k]} {k}\n')


# ---- main ------------------------------------------------------------------------------------------

_CTXS = {}


def run_full(a, compiler, j, tag):
    """--against: job J run with COMPILER in full mode (gold.full()), its record's lines."""
    with _GUIDE_LOCK:
        if compiler not in _CTXS:
            _CTXS[compiler] = Ctx(gold.other(a, compiler))
            _CTXS[compiler].pretend = Ctx(gold.other(a, compiler), 'x86_64-linux') if ON_MAC else None
        ctx = ctx_for(_CTXS[compiler], j.family)
    jd = tempfile.mkdtemp(prefix=f'against-{tag}-', dir=a.tmp)
    try:
        r = j.fn(ctx, jd)
        return r.lines + [f'ir.sums {k} {v}' for k, v in r.sums.items()] if not r.skip else [f'skipped: {r.skip}']
    finally:
        for r_, ds, fs in os.walk(jd):
            for x in ds:
                try:
                    os.chmod(os.path.join(r_, x), 0o755)
                except OSError:
                    pass
        shutil.rmtree(jd, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--compiler', default=os.environ.get('KLC', default_klc()), help='the compiler judged (default $KLC, else build/klc)')
    ap.add_argument('--only', default=','.join(FAMILIES), help=f'the families run, comma-separated (default {",".join(FAMILIES)}; also {",".join(LINT_FAMILIES)})')
    ap.add_argument('--match', action='append', default=[], help='only the records whose key contains TEXT (more than one: any)')
    ap.add_argument('--every', type=int, default=1, help='every Nth job (a sample)')
    ap.add_argument('--jobs', type=int, default=os.cpu_count() or 4)
    ap.add_argument('--twice', action='store_true', help='run each job twice; report the records that differ between the runs')
    ap.add_argument('--list', action='store_true', help='print the jobs\' keys and shards, run nothing')
    ap.add_argument('--tmp', default=None, help='the working directory (default a new one under $TMPDIR, removed after)')
    ap.add_argument('--keep-tmp', action='store_true')
    ap.add_argument('--diff-lines', type=int, default=60, help='lines of each difference shown (0: all)')
    gold.add_args(ap)
    a = ap.parse_args()
    a.compiler = os.path.abspath(a.compiler)
    if not os.access(a.compiler, os.X_OK):
        print(f'expect.py: no compiler at {a.compiler}', file=sys.stderr)
        return 2
    # (Its klc's dumps, lint, fmt and server are the klc-tools beside it since P4: the pair is
    # checked, the P4 review's MINOR 1, SELF_HOSTING_PLAN §101.)
    why = pair_problem(a.compiler)
    if why:
        print(f'expect.py: {why}', file=sys.stderr)
        return 2
    err = gold.check_args(a, 'expect.py')
    if err:
        print(err, file=sys.stderr)
        return 2
    fams = [f for f in a.only.split(',') if f]
    for f in fams:
        if f not in JOBS:
            print(f'expect.py: no family `{f}` ({", ".join(FAMILIES + LINT_FAMILIES)})', file=sys.stderr)
            return 2
    own_tmp = a.tmp is None
    a.tmp = os.path.realpath(a.tmp or tempfile.mkdtemp(prefix='kl-expect-'))
    os.makedirs(a.tmp, exist_ok=True)
    os.umask(0o022)
    ctx = Ctx(a)
    ctx.pretend = Ctx(a, 'x86_64-linux') if ON_MAC else None
    fnv_setup(a.tmp)
    t0 = time.time()
    all_jobs = []
    for f in fams:
        all_jobs += JOBS[f](ctx)
    keys = {}
    for j in all_jobs:
        if j.key in keys:
            print(f'expect.py: two jobs with the key `{j.key}`', file=sys.stderr)
            return 2
        keys[j.key] = j
    jobs = [j for j in all_jobs if (not a.match or any(m in j.key for m in a.match)) and gold.wanted(a, j.key)]
    jobs = [j for i, j in enumerate(jobs) if i % a.every == 0]
    if a.list:
        for j in jobs:
            print(f'{j.shard}\t{j.key}')
        return 0
    full = not a.match and a.every == 1 and not a.update_keys
    print(f'expect.py: {len(jobs)} jobs ({", ".join(fams)}), {a.compiler}, {a.jobs} at a time', file=sys.stderr)

    done = [0]
    lock = threading.Lock()
    # Long jobs first (the doc tests, the tests), so the end isn't one slow job.
    order = {'doctest': 0, 'test': 1, 'lintrun': 1, 'run': 2, 'doc': 3, 'build': 4, 'lintfix': 4, 'lint': 4, 'fmt': 5, 'cli': 6, 'driver': 7}
    queue = sorted(range(len(jobs)), key=lambda i: order.get(jobs[i].family, 9))

    retried = []

    def one(i):
        j = jobs[i]
        outs = []
        for k in range(2 if a.twice else 1):
            jd = os.path.join(a.tmp, 'j', f'{i}.{k}')
            os.makedirs(jd)
            try:
                r = j.fn(ctx_for(ctx, j.family), jd)
            except Exception as e:  # noqa: BLE001 (a harness failure is reported, not raised)
                r = Result([f'HARNESS {type(e).__name__}: {e}'])
            if not a.keep_tmp:
                for r_, ds, fs in os.walk(jd):
                    for x in ds:
                        try:
                            os.chmod(os.path.join(r_, x), 0o755)
                        except OSError:
                            pass
                shutil.rmtree(jd, ignore_errors=True)
            outs.append(r)
        if outs[0].problems and not a.twice and j.key in TIMING:
            # A known timing test that fails its own lines once is run once more before it is
            # reported: tests/run/every_several.kl's two `every` handlers due at once can lose
            # their order under a full machine (§81.4). Its record must not change. Any other
            # program is not retried (§81.7: a wrong output half the time is a bug).
            jd = os.path.join(a.tmp, 'j', f'{i}.again')
            os.makedirs(jd)
            try:
                r = j.fn(ctx_for(ctx, j.family), jd)
                if r.lines == outs[0].lines and not r.problems:
                    with lock:
                        retried.append(j.key)
                    outs[0] = r
            except Exception:  # noqa: BLE001 (the first run's problems stand)
                pass
            shutil.rmtree(jd, ignore_errors=True)
        with lock:
            done[0] += 1
            if done[0] % 500 == 0:
                print(f'expect.py: {done[0]} of {len(jobs)} ({time.time() - t0:.0f} s)', file=sys.stderr)
        return outs
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        got = dict(zip(queue, ex.map(one, queue)))
    results = [got[i] for i in range(len(jobs))]
    elapsed = time.time() - t0

    # Compare; then, under --update KEY... or --update-all, store the changes accepted.
    shards = {}
    for j in all_jobs:
        shards.setdefault(j.shard, None)
    stored = {s: read_shard(s) for s in shards}
    mac = read_shard(MAC_SHARD)
    sums = read_sums()
    sum_order = [k for j in all_jobs for k in j.sums]
    diffs, problems, unstable, harness = [], [], [], []
    own_failed = set()  # the jobs with problems, or that the harness failed: never stored
    changes = {}  # key -> (shard, lines, sums): the records the compiler gives that differ
    msgs = {}     # key -> its difference as printed
    skipped = {}
    jobs_by_key = {}
    for j, outs in zip(jobs, results):
        r = outs[0]
        if ON_MAC and not r.skip:
            r.skip = mac_lacks(j, r)
        if r.skip:
            skipped[r.skip] = skipped.get(r.skip, 0) + 1
            continue
        if any(ln.startswith('HARNESS ') for ln in r.lines):
            harness.append(f'HARNESS {j.key}: {r.lines[-1]}')
            own_failed.add(j.key)
        if a.twice and outs[1].lines != r.lines:
            unstable.append(f'UNSTABLE {j.key}\n' + udiff('\n'.join(r.lines), '\n'.join(outs[1].lines), a.diff_lines or 10 ** 9))
        for p in r.problems:
            problems.append(f'OWN {j.key}: {p}')
            own_failed.add(j.key)
        old = stored[j.shard].get(j.key)
        if ON_MAC:
            old = mac.get(j.key, old)
        m = []
        if old is None:
            m.append(f'NEW {j.key} ({j.shard}): no expectation stored; the compiler gives\n' + udiff('', '\n'.join(r.lines), a.diff_lines or 10 ** 9))
        elif old != r.lines:
            m.append(f'DIFF {j.key} ({j.shard})\n' + udiff('\n'.join(old), '\n'.join(r.lines), a.diff_lines or 10 ** 9))
        for k, h in r.sums.items():
            if h is None and k in sums:
                m.append(f'DIFF {j.key} (tests/ir.sums): {k} recorded, but no IR now')
            elif h is not None and sums.get(k) != h:
                m.append(f'DIFF {j.key} (tests/ir.sums): {k}: the IR\'s digest {h}, recorded {sums.get(k)}')
        if m:
            changes[j.key] = (j.shard, r.lines, r.sums)
            msgs[j.key] = '\n'.join(m)
            jobs_by_key[j.key] = j
    stale = {}
    for s_, recs in stored.items():
        for k in recs:
            if k not in keys and (full or k in a.update_keys):
                stale[k] = s_
    if full and set(fams) >= set(FAMILIES):
        # (A Mac's own record of a job that is gone. The lint families' are left to a Mac. One with a common
        # record too goes with it, below.)
        stale.update({k: MAC_SHARD for k in mac if k not in keys and k not in stale and not k.startswith('lint')})
    if a.against and changes:
        texts = gold.against(a, 'expect.py', [(k, jobs_by_key[k]) for k in changes], lambda c, j, tag: run_full(a, c, j, tag), a.against, a.compiler)
        for k, t in texts.items():
            msgs[k] += '\n' + t
    unstable_keys = {u.split('\n', 1)[0][len('UNSTABLE '):] for u in unstable}
    changed = [k for k in changes if k not in unstable_keys] + list(stale)
    accepted, refused = gold.decide(a, 'expect.py', changed, existing={k for recs in stored.values() for k in recs}, never=own_failed)
    stored[MAC_SHARD] = mac
    if ON_MAC:
        # (Its answers go in its own file; the IR's digests are the PC's to change.)
        ours = [k for k in accepted if stale.get(k, MAC_SHARD) == MAC_SHARD and not any(sums.get(x) != h for x, h in changes.get(k, (0, 0, {}))[2].items())]
        for k in accepted:
            if k not in ours:
                print(f'expect.py: {k}: not stored: this record is updated on the PC')
        accepted = ours
        changes = {k: (MAC_SHARD, c[1], {}) for k, c in changes.items()}
    mac_too = False
    for k in accepted:
        if k in stale:
            del stored[stale[k]][k]
            if stored[MAC_SHARD].pop(k, None) is not None:
                mac_too = True
            continue
        sh, lines, rs = changes[k]
        stored[sh][k] = lines
        sums.update(rs)
    if accepted:
        for s_ in sorted({changes[k][0] if k in changes else stale[k] for k in accepted}):
            write_shard(s_, stored[s_])
        if mac_too:
            write_shard(MAC_SHARD, stored[MAC_SHARD])
        if any(k in changes and changes[k][2] for k in accepted):
            # (Not on a Mac. In suite.rs's order, so `KL_BLESS_IR=1 cargo test --manifest-path tests/Cargo.toml` writes the same file.)
            write_sums(sum_order, sums)
    done_ = set(accepted)
    for k in changes:
        print(msgs[k] + ('\n  (stored)' if k in done_ else ''))
    for k, s_ in stale.items():
        print(f'STALE {k} ({s_}): stored, but no job has this key' + (' (removed)' if k in done_ else ''))
    for x in problems + unstable + harness:
        print(x)
    left = [k for k in changed if k not in done_]
    n_diff = len(left) + len(problems) + len(unstable) + len(harness)
    size = sum(os.path.getsize(shard_path(s)) for s in shards if os.path.exists(shard_path(s)))
    print(f'expect.py: {len(jobs)} jobs checked; {len(changes)} differ, {len(problems)} fail their own lines, {len(stale)} stale, '
          f'{len(unstable)} unstable, {len(harness)} harness failures; {len(accepted)} stored{" (an update REFUSED)" if refused else ""}; '
          f'{elapsed:.0f} s; the shards {size / 1e6:.1f} MB', flush=True)
    for why, n in sorted(skipped.items()):
        print(f'expect.py: {n} jobs skipped: {why}')
    for k in sorted(retried):
        print(f'expect.py: {k} (a known timing test) failed its own lines once and passed when run again')
    if own_tmp and not a.keep_tmp:
        for r_, ds, fs in os.walk(a.tmp):
            for x in ds:
                try:
                    os.chmod(os.path.join(r_, x), 0o755)
                except OSError:
                    pass
        shutil.rmtree(a.tmp, ignore_errors=True)
    if harness:
        return 2
    return 1 if n_diff else 0


if __name__ == '__main__':
    sys.exit(main())
