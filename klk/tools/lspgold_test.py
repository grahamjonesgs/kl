#!/usr/bin/env python3
"""Tests of lspgold.py's and sh6.py's R2 review follow-ups (SELF_HOSTING_PLAN §89.6): the rotating
sample, --respec's argument check, and the warning for a dropped fixture spec.

  python3 klk/tools/lspgold_test.py
"""
import contextlib
import io
import json
import os
import shutil
import sys
import tempfile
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


class Listing(unittest.TestCase):
    """What is left out of an import completion's digest is checked against the disk."""

    def setUp(self):
        self.t = tempfile.TemporaryDirectory()
        self.addCleanup(self.t.cleanup)
        for f in ('p/main.kl', 'p/util.kl', 'p/geo/a.kl', 'p/match/a.kl', 'p/docs/x.txt', 'q/deep/b.kl'):
            f = os.path.join(self.t.name, f)
            os.makedirs(os.path.dirname(f), exist_ok=True)
            open(f, 'w').close()
        self.doc = os.path.join(self.t.name, 'p/main.kl')

    def why(self, *extra, beside=None):
        if beside is None:
            beside = [{'label': 'util', 'kind': 9, 'detail': 'module (util.kl)'}]
        items = [*beside, *extra, {'label': 'os', 'kind': 9, 'detail': "klc's library (lib/os.kl)"}]
        m = json.dumps({'jsonrpc': '2.0', 'id': 1, 'result': items}, separators=(',', ':')).encode()
        got, why = lspgold.no_modules(m, {'1': (self.doc, (self.doc,))})
        self.assertEqual([x['label'] for x in json.loads(got)['result']], ['os'])
        return why

    def test_folders_and_super(self):
        def folder(n):
            return {'label': n, 'kind': 19, 'detail': f'folder ({n})'}
        up = {'label': 'super', 'kind': 14, 'detail': 'the folder above'}
        self.assertIsNone(self.why(folder('geo'), up))
        self.assertIn('the folders are', self.why(up))
        self.assertIn('the folders are', self.why(folder('geo'), folder('match'), up))
        self.assertIn('`super`', self.why(folder('geo')))
        # (No file beside the document.)
        os.remove(os.path.join(self.t.name, 'p/util.kl'))
        self.assertIsNone(self.why(folder('geo'), up, beside=[]))
        # (Nothing but the libraries.)
        self.assertIn('the folders are', self.why(beside=[]))
        shutil.rmtree(os.path.join(self.t.name, 'p/geo'))
        shutil.rmtree(os.path.join(self.t.name, 'p/match'))
        self.assertIn('`super`', self.why(beside=[]))


class Dropped(unittest.TestCase):
    def test_a_dropped_fixture_spec_is_named(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            keep = lspgold.keep_fixture_specs('fixture two', ['analysis:2', 'analysis:4,analysis:5', 'request:x:1'], 3)
        self.assertEqual(keep, ['analysis:2', 'request:x:1'])
        self.assertIn('`analysis:4,analysis:5` is DROPPED', err.getvalue())
        self.assertEqual(err.getvalue().count('DROPPED'), 1)


class SameChange(unittest.TestCase):
    """`same_change` (R4b, SELF_HOSTING_PLAN §123): a part of the base's change passes, a record
    that goes back to K0's base answer for one of the base's ids doesn't (R4b's review, n3)."""
    A1, B1 = '<| {"id": 1, "result": "old1"}', '<| {"id": 1, "result": "new1"}'
    A2, B2 = '<| {"id": 2, "result": "old2"}', '<| {"id": 2, "result": "new2"}'
    BASE = (['x', A1, A2, 'y'], ['x', B1, B2, 'y'])

    def want(self):
        return lspgold.change_of(self.BASE)

    def test_the_whole_change(self):
        self.assertTrue(lspgold.same_change((['x', self.A1, self.A2, 'y', 'z'], ['x', self.B1, self.B2, 'y', 'z']), self.want(), self.BASE))

    def test_a_part_when_the_answer_isnt_made(self):
        dead = '<| {"id": 2, "error": "died"}'
        self.assertTrue(lspgold.same_change((['x', self.A1, dead, 'y'], ['x', self.B1, dead, 'y']), self.want(), self.BASE))

    def test_not_a_part_that_goes_back_to_k0(self):
        rec = (['x', self.A1, self.A2, 'y'], ['x', self.B1, self.A2, 'y'])
        self.assertFalse(lspgold.same_change(rec, self.want(), self.BASE))
        # (Without the base's outputs, as before the review.)
        self.assertTrue(lspgold.same_change(rec, self.want()))

    def test_not_another_change(self):
        self.assertFalse(lspgold.same_change((['x', self.A1, self.A2, 'y'], ['x', self.B1, self.B2, 'w']), self.want(), self.BASE))


class Moved(unittest.TestCase):
    def test_reads_keys_and_skips_comments(self):
        import tempfile
        with tempfile.NamedTemporaryFile('w', suffix='.txt', delete=False) as f:
            f.write('# why\n\nfault fixture lazy | analysis:3\n  batch fixture crash | probe:1  \n')
        a = type('A', (), {'moved': f.name})()
        try:
            self.assertEqual(lspgold.moved_list(a), {'fault fixture lazy | analysis:3', 'batch fixture crash | probe:1'})
        finally:
            os.unlink(f.name)


if __name__ == '__main__':
    unittest.main()
