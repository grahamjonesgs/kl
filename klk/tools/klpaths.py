"""The checkout and the default compiler, shared by klk/tools' Python tools (SELF_HOSTING_PLAN
§81.7: one copy of `default_klc()`, not nine)."""
import os

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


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
