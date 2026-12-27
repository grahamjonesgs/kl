#!/usr/bin/env python3
"""Tests of expect.py: the record of a program that fails its own lines is reported (OWN) and never
stored, new or not, forced or named (SELF_HOSTING_PLAN §171). Needs no compiler: `kl` is a stand-in.

  python3 klk/tools/expect_test.py
"""
import contextlib
import io
import os
import shutil
import sys
import tempfile
import unittest
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import expect  # noqa: E402

GOOD = (0, b'; ir\n', b'')
REFUSED = (1, b'', b'error: the real message\n')
MUST = 'fn main() {}\n// targets: x86\n// out: 1\n'
MUST_NOT = 'fn main() { x }\n// targets: x86\n// error: the real message\n'


class OwnLines(unittest.TestCase):
    def run_one(self, src, answer, family, *args):
        """expect.py's run of one guide program SRC, klc's every answer ANSWER: (output, stored)."""
        tmp = tempfile.mkdtemp(prefix='kl-expect-test-')
        self.addCleanup(shutil.rmtree, tmp)
        g = os.path.join(tmp, 'guide')
        os.makedirs(g)
        p = os.path.join(g, 'guide-x-L1.kl')
        with open(p, 'w') as f:
            f.write(src)
        stored, out = [], io.StringIO()
        argv = ['expect.py', '--compiler', sys.executable, '--only', family, '--match', 'guide/guide-x', '--tmp', tmp, '--keep-tmp', *args]
        with mock.patch.multiple(expect, guide_files=lambda ctx: [p], kl=lambda *a, **k: answer, pair_problem=lambda c: None,
                                 fnv_setup=lambda t: None, fnv1a=lambda b: 'h', read_shard=lambda s: {},
                                 write_shard=lambda s, recs: stored.extend(recs), write_sums=lambda o, s: None), \
                mock.patch.object(sys, 'argv', argv), contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
            expect.main()
        return out.getvalue(), stored

    def refused(self, src, answer, family='build', key='build guide/guide-x-L1.kl x86_64-linux'):
        for args in (['--update-all'], ['--update-all', '--force'], ['--update', key]):
            out, stored = self.run_one(src, answer, family, *args)
            self.assertIn(f'OWN {key}: ', out)
            self.assertIn('REFUSED', out)
            self.assertEqual(stored, [], args)

    def test_a_program_that_must_compile(self):
        self.refused(MUST, REFUSED)
        self.refused(MUST, REFUSED, 'run', 'run guide/guide-x-L1.kl')

    def test_a_program_that_must_not(self):
        self.refused(MUST_NOT.replace('the real', 'another'), REFUSED)
        self.refused(MUST_NOT, GOOD)
        self.refused(MUST_NOT + '// no-error: real\n', REFUSED)

    def test_right_ones_are_stored(self):
        for src, answer in ((MUST, GOOD), (MUST_NOT, REFUSED)):
            out, stored = self.run_one(src, answer, 'build', '--update-all')
            self.assertNotIn('OWN', out)
            self.assertIn('build guide/guide-x-L1.kl x86_64-linux', stored)


if __name__ == '__main__':
    unittest.main()
