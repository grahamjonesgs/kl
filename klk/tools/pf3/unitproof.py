#!/usr/bin/env python3
"""Shows that unitgold's changed `dump D` records come from the library's positions only (PF3, §161.3).

  klk/tools/unitgold.py --compiler K --tmp DIR > LOG      (DIR keeps the programs)
  klk/tools/pf3/unitproof.py DIR K0 K LOG

K0 is the klc from before the flip. Each program LOG calls different is dumped by both, and compared
without what `pub ` in lib/ moves: positions, and the files' table. A program that differs still is
printed (it is refused, its messages changed, or a finding); exit status 1 if there is one.
"""
import concurrent.futures as cf
import os
import re
import subprocess
import sys

POS = re.compile(r'\b\d+-\d+\b|\bkey \d+|\b(?:lo|hi): \d+|impl#\d+')
TABLE = re.compile(r'(?m)^(?:file|text) \d+ .*\n|^drop_hidden .*\n')


def main():
    tmp, k0, k, log = sys.argv[1:5]
    names = [ln.split()[2] for ln in open(log) if ln.startswith('DIFF unit')]

    def same(n):
        out = []
        for c in (k0, k):
            r = subprocess.run([c, 'build', '--dump-at', 'D', '-o', '-', os.path.join(tmp, n)], capture_output=True, text=True, errors='replace')
            out.append((r.returncode, TABLE.sub('', POS.sub('P', r.stdout)), r.stderr))
        # (No dump: refused, or no klc or program there. Nothing is shown.)
        return out[0] == out[1] and out[0][0] == 0 and bool(out[0][1])
    with cf.ThreadPoolExecutor(6) as ex:
        bad = [n for n, ok in zip(names, ex.map(same, names)) if not ok]
    for n in bad:
        print('differs:', n)
    print(f'unitproof: {len(names)} programs, {len(names) - len(bad)} differ in positions only, {len(bad)} in more')
    return bool(bad)


if __name__ == '__main__':
    sys.exit(main())
