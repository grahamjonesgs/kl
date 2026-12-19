#!/usr/bin/env python3
"""klk/tools/treeid.py [REPO]: the tree a gates run judges (SELF_HOSTING_PLAN §87.6), as lines:

  head SHA        the checkout's HEAD
  dirty 0|1       whether a tracked file differs from HEAD or an untracked file (not ignored) exists
  worktree HEX    a digest of those differences (`git diff HEAD --binary`, then each untracked
                  file's name and contents): equal digests and equal HEADs are the same tree
  sources HEX     bootstrap/sources_digest.py's digest (BUILD-INFO's `sources`)

gates.sh writes them into its summary.txt at its start; refactor_check.py computes them again and
refuses a summary of another tree. One function for both, so they can't drift apart.
"""
import hashlib
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def _git(repo, *args):
    return subprocess.run(['git', '-C', repo, *args], capture_output=True, check=True).stdout


def tree_id(repo):
    """{'head', 'dirty', 'worktree', 'sources'} of the checkout REPO (strings)."""
    head = _git(repo, 'rev-parse', 'HEAD').decode().strip()
    diff = _git(repo, 'diff', 'HEAD', '--binary', '--no-ext-diff', '--no-color')
    untracked = [p for p in _git(repo, 'ls-files', '--others', '--exclude-standard', '-z').split(b'\0') if p]
    h = hashlib.sha256()
    h.update(b'diff %d\n' % len(diff))
    h.update(diff)
    for p in sorted(untracked):
        fp = os.path.join(repo, os.fsdecode(p))
        try:
            if os.path.islink(fp):
                b = b'link ' + os.fsencode(os.readlink(fp))
            elif os.path.isfile(fp):
                b = open(fp, 'rb').read()
            else:
                b = b''
        except OSError:
            b = b'<unreadable>'
        h.update(b'untracked %s %d\n' % (p, len(b)))
        h.update(b)
    sys.path.insert(0, os.path.join(repo, 'bootstrap'))
    try:
        import sources_digest
        src = sources_digest.digest(repo)
    finally:
        sys.path.pop(0)
    return {'head': head, 'dirty': '1' if diff or untracked else '0', 'worktree': h.hexdigest()[:32], 'sources': src}


FIELDS = ['head', 'dirty', 'worktree', 'sources']


if __name__ == '__main__':
    repo = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, '..', '..'))
    t = tree_id(repo)
    for k in FIELDS:
        print(f'{k} {t[k]}')
