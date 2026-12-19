#!/usr/bin/env python3
"""Tests of lspgold.py's and sh6.py's R2 review follow-ups (SELF_HOSTING_PLAN §89.6): the rotating
sample, --respec's argument check, and the warning for a dropped fixture spec.

  python3 klk/tools/lspgold_test.py
"""
import contextlib
import io
import os
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lspgold  # noqa: E402
import sh6  # noqa: E402


class Sampling(unittest.TestCase):
    def test_a_tenth_and_all_offsets_cover(self):
        items = list(range(1000))
        got = [sh6.sampled(items, 1, off) for off in range(10)]
        self.assertTrue(all(len(g) == 100 for g in got))
        self.assertEqual(sorted(x for g in got for x in g), items)

    def test_deterministic_for_a_tree(self):
        items = [f's{i}' for i in range(57)]
        self.assertEqual(sh6.sampled(items), sh6.sampled(items))
        self.assertEqual(sh6.sampled(items, 1, sh6.sample_offset()), sh6.sampled(items))

    def test_every_thins_further(self):
        items = list(range(1000))
        self.assertEqual(len(sh6.sampled(items, 2, 3)), 50)


class Args(unittest.TestCase):
    class A:
        respec = []

    def test_respec_needs_a_reason_and_a_form(self):
        for bad in ('fault fixture two', 'fault fixture two=', 'two=why'):
            a = self.A()
            a.respec = [bad]
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                lspgold.respecs(a)

    def test_respec_parses(self):
        a = self.A()
        a.respec = ['fault gen tests/x.kl=C3: lazy restore']
        self.assertEqual(lspgold.respecs(a), {'fault gen tests/x.kl': 'C3: lazy restore'})


class Dropped(unittest.TestCase):
    def test_a_dropped_fixture_spec_is_named(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            keep = lspgold.keep_fixture_specs('fixture two', ['analysis:2', 'analysis:4,analysis:5', 'request:x:1'], 3)
        self.assertEqual(keep, ['analysis:2', 'request:x:1'])
        self.assertIn('`analysis:4,analysis:5` is DROPPED', err.getvalue())
        self.assertEqual(err.getvalue().count('DROPPED'), 1)


if __name__ == '__main__':
    unittest.main()
