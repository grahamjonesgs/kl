"""The checkout and the default compiler, shared by klk/tools' Python tools (SELF_HOSTING_PLAN
§81.7: one copy of `default_klc()`, not nine)."""
import os
import resource
import subprocess
import sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


# The target of a program for the machine the tools run on: x86_64 Linux, or a Mac
# (SELF_HOSTING_PLAN §157).
ON_MAC = sys.platform == 'darwin'
HOST_TARGET = 'arm64-macos' if ON_MAC else 'x86_64-linux'


def limit_memory(want=4 << 30):
    """In a child, before its program: at most WANT bytes of address space, or the hard limit where
    that is less. (macOS has no such limit: nothing.)"""
    if ON_MAC:
        return
    soft, hard = resource.getrlimit(resource.RLIMIT_AS)
    resource.setrlimit(resource.RLIMIT_AS, (want if hard == resource.RLIM_INFINITY else min(want, hard), hard))


def as_on_the_pc():
    """On a Mac: the compilers run from here on take the machine for the PC (KLC_HOST), for a tool
    whose stored answers build and run no program for it."""
    if ON_MAC:
        os.environ['KLC_HOST'] = 'x86_64-linux'


def children_of(pid):
    """A process's children (each thread's), by /proc, or on a Mac pgrep."""
    out = []
    if ON_MAC:
        return [int(x) for x in subprocess.run(['pgrep', '-P', str(pid)], capture_output=True, text=True).stdout.split()]
    try:
        for t in os.listdir(f'/proc/{pid}/task'):
            with open(f'/proc/{pid}/task/{t}/children') as f:
                out += [int(x) for x in f.read().split()]
    except OSError:
        pass
    return out


def cmdline_of(pid):
    """A process's command line, its words separated by spaces, or None when it is gone."""
    if ON_MAC:
        return subprocess.run(['ps', '-ww', '-o', 'command=', '-p', str(pid)], capture_output=True, text=True).stdout.rstrip('\n') or None
    try:
        with open(f'/proc/{pid}/cmdline', 'rb') as f:
            return f.read().replace(b'\0', b' ').decode('utf-8', 'replace')
    except OSError:
        return None


def default_klc():
    """The compiler by default: bootstrap/build.sh's build/klc (since h2 the only klc,
    SELF_HOSTING_PLAN §85)."""
    return os.path.join(REPO, 'build/klc')


def build_info(d):
    """DIR/BUILD-INFO (bootstrap/build.sh's or klk/tools/build-tools.sh's) as {key: rest of the
    line}, or None if there is none."""
    p = os.path.join(d, 'BUILD-INFO')
    if not os.path.exists(p):
        return None
    return dict(ln.split(' ', 1) for ln in open(p).read().splitlines() if ' ' in ln)


def sources_of(tree):
    """bootstrap/sources_digest.py's digest of `tree` (BUILD-INFO's `sources`)."""
    import importlib.util
    spec = importlib.util.spec_from_file_location('sources_digest', os.path.join(tree, 'bootstrap', 'sources_digest.py'))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m.digest(tree)


def pair_problem(klc, tree=None):
    """None if `klc` has its `klc-tools` beside it and the pair is the one its BUILD-INFO records;
    else why not (the P4 review's MINOR 1: since P4 every dump is klc-tools', so a tool that judges
    a klc's dumps judges the klc-tools beside it).
    - klc-tools must be there.
    - If there is a BUILD-INFO: its `klc` and `klc-tools` sha256s (the first 16 digits) must be
      the binaries' (one rebuilt or copied in by hand since fails).
    - With `tree` (a checkout): the BUILD-INFO must be there, with its `klc` and `klc-tools` lines, and its `sources` that tree's
      (bootstrap/sources_digest.py): the pair was built from these sources (sh6.py `known_build`).
    klc-tools itself refuses a klc from other sources when both carry a build ID (D2,
    SELF_HOSTING_PLAN §101); this also catches a half built by hand, without one."""
    import hashlib
    d = os.path.dirname(os.path.abspath(klc))
    tools = os.path.join(d, 'klc-tools')
    if not os.path.exists(tools):
        return f'no klc-tools beside {klc} (bootstrap/build.sh, or klk/tools/build-tools.sh --out {d})'
    info = build_info(d)
    if info is None:
        if tree is not None:
            return f'{d} has no BUILD-INFO: build the pair with bootstrap/build.sh or klk/tools/build-tools.sh --out {d}'
        return None
    for name, path in (('klc', os.path.abspath(klc)), ('klc-tools', tools)):
        if tree is not None and name not in info:
            return f'{d}/BUILD-INFO has no `{name}` line: build the pair again (bootstrap/build.sh or klk/tools/build-tools.sh)'
        want = (info.get(name) or '').split(' ')[0]
        # (A build-tools.sh BUILD-INFO from before D2 records the builder's sha256 and path as
        # `klc`: not this binary's, so not compared.)
        if len(want) != 16 or ' ' in (info.get(name) or ''):
            continue
        got = hashlib.sha256(open(path, 'rb').read()).hexdigest()[:16]
        if got != want:
            return f'{path} isn\'t the one {d}/BUILD-INFO records (sha256 {got}, BUILD-INFO {want}): it was rebuilt or replaced since; build the pair again (bootstrap/build.sh or klk/tools/build-tools.sh)'
    if tree is not None:
        now = sources_of(tree)
        if info.get('sources') != now:
            return f'{d}\'s pair was built from other sources ({d}/BUILD-INFO `sources` {info.get("sources")}, the tree\'s {now}): rebuild it (bootstrap/build.sh or klk/tools/build-tools.sh)'
    return None
