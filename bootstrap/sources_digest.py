#!/usr/bin/env python3
"""bootstrap/sources_digest.py [REPO]: the digest of the sources klc and klc-tools are built from,
every klk/*.kl, lib/*.kl and runtime/klrt.c, by name and contents: BUILD-INFO's `sources` line.

Written by bootstrap/build.sh and klk/tools/build-tools.sh into BUILD-INFO, and checked against the
tree by sh6.py (`known_build`), tests/suite.rs (`KLC=` a klc with a BUILD-INFO beside it) and the
VS Code extension (src/util.js `staleBuild`, a note in its log). The last two compute it
themselves: keep the three in step (SELF_HOSTING_PLAN §76.7)."""
import hashlib
import os
import sys


def digest(repo):
    h = hashlib.sha256()
    names = sorted([os.path.join('klk', f) for f in os.listdir(os.path.join(repo, 'klk')) if f.endswith('.kl')]
                   + [os.path.join('lib', f) for f in os.listdir(os.path.join(repo, 'lib')) if f.endswith('.kl')]) + ['runtime/klrt.c']
    for n in names:
        b = open(os.path.join(repo, n), 'rb').read()
        h.update(b'%s %d\n' % (n.encode(), len(b)))
        h.update(b)
    return h.hexdigest()[:32]


if __name__ == '__main__':
    print(digest(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')))
