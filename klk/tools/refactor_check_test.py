#!/usr/bin/env python3
"""The tests of klk/tools/refactor_check.py (SELF_HOSTING_PLAN §87.6): the A1 review's repros of
MAJOR 1 (a stale or partial summary passed) and MAJOR 2 (an allowed difference hid another failure
in the same gate), MINOR 2 (fmt-repo DIFFs), and the rest of the summary and count checks.

  python3 klk/tools/refactor_check_test.py [-v]

Light: no corpus, no compiler run. One case runs the real gates.sh with a klc that has no
klc-tools beside it, so gates.sh exits 2 at once (before any gate: it never needs the corpus lock).
"""
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import refactor_check as rc  # noqa: E402
import lspgold  # noqa: E402
import treeid  # noqa: E402

TOOL = os.path.join(HERE, 'refactor_check.py')

# The count lines of a clean run (gates.sh's tools print them last).
CLEAN = {
    'expect': 'expect.py: 25511 jobs checked; 0 differ, 0 fail their own lines, 0 stale, 0 unstable, 0 harness failures; 0 stored; 1 s; the shards 6.2 MB',
    'lint': 'expect.py: 1709 jobs checked; 0 differ, 0 fail their own lines, 0 stale, 0 unstable, 0 harness failures; 0 stored; 1 s; the shards 0.9 MB',
    'lintrun': 'expect.py: 2211 jobs checked; 0 differ, 0 fail their own lines, 0 stale, 0 unstable, 0 harness failures; 0 stored; 1 s; the shards 0.5 MB',
    'unitgold': 'unitgold: 777 programs (453 checked clean, 324 refused), 0 differ, 0 stored (/x/klc)',
    'lspgold': 'lspgold.py: 5028 jobs checked; 0 differ, 0 stale, 0 unstable, 0 harness failures; 0 stored; 1 s; the shards 2.62 MB',
    'frozen': 'frozen.py: 52363 jobs checked; 0 differ, 0 stale, 0 unstable, 0 property failures, 0 harness failures; 0 stored; 1 s; the shards 2.68 MB',
}

# The review's MAJOR 2 repro (p0/mask/frozen.log): an allowed fmtmut DIFF and a property failure.
MASK_FROZEN = """DIFF fmtmut klk/lsp.kl: stored 0 aaaa, now 0 bbbb
  the new stderr and output's first lines:
PROPERTY selfdiag tests/run/x.kl: fmt of fmt is not fmt (the property)
frozen.py: 52363 jobs checked; 1 differ, 0 stale, 0 unstable, 1 property failures, 0 harness failures; 0 stored; 1 s
"""


def summary(tree, results=None, flags='none', exit_='0', extra=(), version='2', drop=()):
    """A gates.sh summary.txt's text (gates-summary 2) for TREE; RESULTS {gate: line} override PASS."""
    out = [f'gates-summary {version}', 'klc /x/build/klc']
    out += [f'{k} {tree[k]}' for k in treeid.FIELDS if k not in drop]
    out.append(f'flags {flags}')
    for g in rc.GATES:
        ln = (results or {}).get(g, f'PASS  {g} (1 s)')
        if ln:
            out.append(ln)
    out += list(extra)
    if exit_ is not None:
        out.append(f'exit {exit_}')
    return '\n'.join(out) + '\n'


class Dir:
    """A log directory: a summary and the stored-answer gates' logs."""

    def __init__(self, test, text, logs=None):
        self.d = tempfile.mkdtemp(prefix='kl-rc-test-')
        test.addCleanup(shutil.rmtree, self.d, True)
        with open(os.path.join(self.d, 'summary.txt'), 'w') as f:
            f.write(text)
        for g, body in dict(CLEAN, **(logs or {})).items():
            with open(os.path.join(self.d, g + '.log'), 'w') as f:
                f.write(body + ('\n' if not body.endswith('\n') else ''))


def run_tool(*args):
    p = subprocess.run([sys.executable, TOOL, *args], capture_output=True, text=True, timeout=300)
    return p.returncode, p.stdout + p.stderr


class Major1Summary(unittest.TestCase):
    """The summary must be this run's, this tree's and a whole run's (the review's MAJOR 1)."""

    @classmethod
    def setUpClass(cls):
        cls.tree = treeid.tree_id(rc.REPO)

    def from_log(self, text, *extra, logs=None):
        d = Dir(self, text, logs)
        return run_tool('--base', 'HEAD', '--from-log', d.d, *extra)

    def test_whole_run_of_this_tree_passes(self):
        code, out = self.from_log(summary(self.tree))
        self.assertEqual(code, 0, out)
        self.assertIn('refactor_check: PASS', out)

    def test_repro_stale_summary_and_gates_that_could_not_run(self):
        # The review: a stale summary in the log directory, and gates.sh exiting 2 at once (a klc
        # without klc-tools beside it): refactor_check printed PASS.
        d = Dir(self, summary(self.tree))
        fk = tempfile.mkdtemp(prefix='kl-rc-test-klc-')
        self.addCleanup(shutil.rmtree, fk, True)
        with open(os.path.join(fk, 'klc'), 'w') as f:
            f.write('#!/bin/sh\nexit 0\n')
        os.chmod(os.path.join(fk, 'klc'), 0o755)
        code, out = run_tool('--base', 'HEAD', '--klc', os.path.join(fk, 'klc'), '--log', d.d, '--no-lock')
        self.assertEqual(code, 1, out)
        self.assertIn('refactor_check: FAIL', out)
        self.assertIn('gates.sh exited 2', out)
        s = rc.parse_summary(os.path.join(d.d, 'summary.txt'))
        self.assertEqual(s.get('exit'), '2', 'gates.sh replaced the stale summary with its own')

    def test_repro_partial_old_summary(self):
        # The review's second repro: `PASS build-info` alone, as `--only build-info` left it.
        code, out = self.from_log('klc /x/klc\nPASS  build-info (0 s)\n')
        self.assertEqual(code, 1, out)
        self.assertIn('not a gates-summary 2', out)

    def test_partial_runs_fail(self):
        only = {g: f'SKIP  {g} (--only/--skip)' for g in rc.GATES if g != 'build-info'}
        for text, why in [
                (summary(self.tree, only, flags='--only build-info'), 'flags --only build-info'),
                (summary(self.tree, flags='--quick'), 'flags --quick'),
                (summary(self.tree, flags='--no-probes', extra=['WARNING: --no-probes: SH5\'s probes were NOT checked']), 'WARNING'),
                (summary(self.tree, {'suite': ''}), 'gates missing: suite'),
                (summary(self.tree, {'props': 'SKIP  props (not reached)'}), 'gates not run: props')]:
            with self.subTest(why=why):
                code, out = self.from_log(text)
                self.assertEqual(code, 1, out)
                self.assertIn('a partial run', out)
                self.assertIn(why, out)

    def test_allow_partial_is_loud(self):
        code, out = self.from_log(summary(self.tree, flags='--quick'), '--allow-partial')
        self.assertEqual(code, 0, out)
        self.assertIn('PARTIAL', out)
        self.assertNotIn('refactor_check: PASS\n', out)

    def test_another_tree_fails(self):
        for k, v in [('head', '0' * 40), ('worktree', 'f' * 32), ('sources', 'e' * 32)]:
            with self.subTest(field=k):
                t = dict(self.tree, **{k: v})
                code, out = self.from_log(summary(t))
                self.assertEqual(code, 1, out)
                self.assertIn(f'another tree: the summary\'s {k}', out)

    def test_killed_run_fails(self):
        code, out = self.from_log(summary(self.tree, exit_=None))
        self.assertEqual(code, 1, out)
        self.assertIn('no `exit` line', out)

    def test_status_and_gates_disagree(self):
        code, out = self.from_log(summary(self.tree, exit_='1'))
        self.assertEqual(code, 1, out)
        self.assertIn('disagree', out)

    def test_no_summary(self):
        d = tempfile.mkdtemp(prefix='kl-rc-test-')
        self.addCleanup(shutil.rmtree, d, True)
        code, out = run_tool('--base', 'HEAD', '--from-log', d)
        self.assertEqual(code, 1, out)
        self.assertIn('never wrote its summary', out)

    def test_status_of_this_run(self):
        sp = os.path.join(Dir(self, summary(self.tree)).d, 'summary.txt')
        ok, _, lines, _ = rc.check_summary(sp, self.tree, rc=1)
        self.assertFalse(ok, lines)
        ok, _, lines, _ = rc.check_summary(sp, self.tree, rc=0)
        self.assertTrue(ok, lines)


class Major2Counts(unittest.TestCase):
    """Each tool's count line must account for its records, its other counts 0 (MAJOR 2)."""

    EDITED = {'klk/lsp.kl': 'M'}

    def judge(self, gate, text, res='FAIL', changed=None, exit_='1'):
        return rc.judge_gate(gate, res, f'(exit {exit_}, 1 s; x)' if res == 'FAIL' else '', text, changed or self.EDITED)

    def test_repro_mask(self):
        # The review's constructed log: frozen FAILed with an allowed fmtmut DIFF and a PROPERTY line.
        ok, lines = self.judge('frozen', MASK_FROZEN)
        self.assertFalse(ok, lines)
        self.assertIn('1 property failures', lines[0])

    def test_repro_mask_end_to_end(self):
        tree = treeid.tree_id(rc.REPO)
        d = Dir(self, summary(tree, {'frozen': 'FAIL  frozen (exit 1, 1 s; x/frozen.log)'}, exit_='1'), {'frozen': MASK_FROZEN})
        ok, lines = rc.classify(d.d, self.EDITED)
        self.assertFalse(ok, lines)

    def test_allowed_alone_passes(self):
        text = MASK_FROZEN.replace('PROPERTY selfdiag tests/run/x.kl: fmt of fmt is not fmt (the property)\n', '').replace(
            '1 property failures', '0 property failures')
        ok, lines = self.judge('frozen', text)
        self.assertTrue(ok, lines)
        self.assertIn('1 allowed', lines[0])

    def test_counts_must_account_for_records(self):
        text = MASK_FROZEN.replace('PROPERTY selfdiag tests/run/x.kl: fmt of fmt is not fmt (the property)\n', '').replace(
            '1 property failures', '0 property failures').replace('1 differ', '2 differ')
        ok, lines = self.judge('frozen', text)
        self.assertFalse(ok, lines)
        self.assertIn('says 2 differ, but 1 records', lines[0])

    def test_unstable_harness_own(self):
        d = 'DIFF fmt klk/lsp.kl (fmt-repo)\n'
        for gate, text, what in [
                ('frozen', MASK_FROZEN.replace('1 property failures', '0 property failures').replace('0 unstable', '1 unstable'), 'unstable'),
                ('lspgold', 'lspgold.py: 9 jobs checked; 0 differ, 0 stale, 0 unstable, 1 harness failures; 0 stored; 1 s', 'harness'),
                ('expect', d + 'expect.py: 9 jobs checked; 1 differ, 1 fail their own lines, 0 stale, 0 unstable, 0 harness failures; 0 stored', 'own lines')]:
            with self.subTest(gate=gate):
                ok, lines = self.judge(gate, text)
                self.assertFalse(ok, lines)
                self.assertIn(what, lines[0])

    def test_forged_count_above_a_property_line(self):
        """NIT 10: a count line forged to 0 property failures, with the PROPERTY line above it."""
        for what in ('PROPERTY', 'HARNESS', 'UNSTABLE'):
            with self.subTest(what=what):
                text = (f'{what} x tests/run/x.kl: boom\n'
                        'frozen.py: 9 jobs checked; 0 differ, 0 stale, 0 unstable, 0 property failures, 0 harness failures; 0 stored; 1 s\n')
                ok, lines = self.judge('frozen', text)
                self.assertFalse(ok, lines)
                self.assertIn(f'{what}', lines[0])

    def test_no_count_line(self):
        ok, lines = self.judge('frozen', 'DIFF fmtmut klk/lsp.kl: stored 0 aaaa, now 0 bbbb\n')
        self.assertFalse(ok, lines)
        self.assertIn('no final count line', lines[0])

    def test_status_other_than_1(self):
        text = MASK_FROZEN.replace('PROPERTY selfdiag tests/run/x.kl: fmt of fmt is not fmt (the property)\n', '').replace(
            '1 property failures', '0 property failures')
        ok, lines = self.judge('frozen', text, exit_='2')
        self.assertFalse(ok, lines)

    def test_pass_with_records_disagrees(self):
        ok, lines = self.judge('frozen', MASK_FROZEN.replace('1 property failures', '0 property failures')
                               .replace('PROPERTY selfdiag tests/run/x.kl: fmt of fmt is not fmt (the property)\n', ''), res='PASS')
        self.assertFalse(ok, lines)

    def test_check_line_is_never_allowed(self):
        text = ('DIFF fmtmut klk/lsp.kl: `check` gives 0 aaaa, the build 1 bbbb\n'
                + CLEAN['frozen'] + '\n')
        ok, lines = self.judge('frozen', text)
        self.assertFalse(ok, lines)
        self.assertIn('`check` and the build disagree', '\n'.join(lines))

    def test_expect_key_with_ir_digest_counts_once(self):
        text = ('DIFF run tests/run/x.kl (run-run)\n-a\n+b\nDIFF run tests/run/x.kl (tests/ir.sums): k: the IR\'s digest 1, recorded 2\n'
                'expect.py: 9 jobs checked; 1 differ, 0 fail their own lines, 0 stale, 0 unstable, 0 harness failures; 0 stored\n')
        ok, lines = self.judge('expect', text)
        self.assertFalse(ok, lines)  # (not allowed: but counted right)
        self.assertNotIn('count line', lines[0])

    def test_lint_gates_are_classified(self):
        """int5 (SELF_HOSTING_PLAN §94): lint1b's lint and lintrun gates are stored-answer gates.
        Before the merge fix refactor_check's GATES didn't name them, so a FAILed lint gate was
        neither classified nor counted, and the refactor gate passed."""
        tree = treeid.tree_id(rc.REPO)
        lint_log = ('DIFF lint tests/lint/while_true.kl (lint-lint)\n-a\n+b\n'
                    'expect.py: 9 jobs checked; 1 differ, 0 fail their own lines, 0 stale, 0 unstable, 0 harness failures; 0 stored\n')
        for gate in ('lint', 'lintrun'):
            with self.subTest(gate=gate):
                d = Dir(self, summary(tree, {gate: f'FAIL  {gate} (exit 1, 1 s; x/{gate}.log)'}, exit_='1'), {gate: lint_log})
                ok, lines = rc.classify(d.d, self.EDITED)
                self.assertFalse(ok, lines)
                self.assertIn(f'FAIL  {gate}: 1 records a refactor may not change', '\n'.join(lines))
        # A summary without them (gates.sh before the fix) is a partial run.
        d = Dir(self, summary(tree, {'lint': '', 'lintrun': ''}))
        ok, partial, lines, _ = rc.check_summary(os.path.join(d.d, 'summary.txt'), tree)
        self.assertFalse(ok, lines)
        self.assertIn('gates missing: lint, lintrun', '\n'.join(lines))


class Minor2Fmt(unittest.TestCase):
    """fmt-repo records: a DIFF is never allowed (MINOR 2)."""

    def verdict(self, what, key, body, changed, shard='fmt-repo'):
        return rc.allowed(what, shard, key, body, changed)[0]

    def test_fmt_repo(self):
        same = ['--- expected', '+++ got', '@@ -1 +1 @@', '-', '+same']
        other = ['--- expected', '+++ got', '@@ -1 +1 @@', '-', '+status 0', '+out| fn f() {}']
        self.assertFalse(self.verdict('DIFF', 'fmt klk/lsp.kl', [], {'klk/lsp.kl': 'M'}))
        self.assertTrue(self.verdict('NEW', 'fmt klk/new.kl', same, {'klk/new.kl': 'A'}))
        self.assertFalse(self.verdict('NEW', 'fmt klk/new.kl', other, {'klk/new.kl': 'A'}))
        self.assertFalse(self.verdict('NEW', 'fmt klk/lsp.kl', same, {'klk/lsp.kl': 'M'}))
        self.assertTrue(self.verdict('STALE', 'fmt klk/old.kl', [], {'klk/old.kl': 'D'}))
        self.assertFalse(self.verdict('STALE', 'fmt klk/lsp.kl', [], {'klk/lsp.kl': 'M'}))
        self.assertFalse(self.verdict('NEW', 'fmt klk/new.kl', same, {}))
        # A guide's fences move when the Markdown file is edited.
        self.assertTrue(self.verdict('NEW', 'fmt docs/guide/a.md:40', same, {'docs/guide/a.md': 'M'}))
        self.assertTrue(self.verdict('STALE', 'fmt docs/guide/a.md:38', [], {'docs/guide/a.md': 'M'}))
        self.assertFalse(self.verdict('DIFF', 'fmt docs/guide/a.md:38', [], {'docs/guide/a.md': 'M'}))

    def test_fmtmut(self):
        self.assertTrue(self.verdict('DIFF', 'klk/lsp.kl', [], {'klk/lsp.kl': 'M'}, 'frozen-fmtmut'))
        self.assertTrue(self.verdict('NEW', 'klk/new.kl', [], {'klk/new.kl': 'A'}, 'frozen-fmtmut'))
        self.assertTrue(self.verdict('STALE', 'klk/old.kl', [], {'klk/old.kl': 'D'}, 'frozen-fmtmut'))
        self.assertFalse(self.verdict('DIFF', 'klk/lsp.kl', [], {}, 'frozen-fmtmut'))
        self.assertFalse(self.verdict('DIFF', 'klk/lsp.kl', [], {'klk/lsp.kl': 'M'}, 'frozen-ownmut'))

    def test_end_to_end_fmt_diff_fails(self):
        text = ('DIFF fmt klk/lsp.kl (fmt-repo)\n--- expected\n+++ got\n@@ -1 +1,2 @@\n-same\n+status 0\n+out| x\n'
                'expect.py: 9 jobs checked; 1 differ, 0 fail their own lines, 0 stale, 0 unstable, 0 harness failures; 0 stored\n')
        ok, lines = rc.judge_gate('expect', 'FAIL', '(exit 1, 1 s; x)', text, {'klk/lsp.kl': 'M'})
        self.assertFalse(ok, lines)
        self.assertIn('no longer `klc fmt`-clean', '\n'.join(lines))


class Lock(unittest.TestCase):
    """refactor_check takes the corpus lock unless a caller holds it (the review's incident)."""

    def test_caller_holding_the_lock(self):
        d = tempfile.mkdtemp(prefix='kl-rc-test-lock-')
        self.addCleanup(shutil.rmtree, d, True)
        lk = os.path.join(d, 'lock')
        open(lk, 'w').close()
        probe = f'import sys; sys.path.insert(0, {HERE!r}); import refactor_check as r; print(len(r.lock_held_by_caller({lk!r})))'
        held = subprocess.run(['flock', '-o', lk, sys.executable, '-c', probe], capture_output=True, text=True, timeout=60).stdout.strip()
        free = subprocess.run([sys.executable, '-c', probe], capture_output=True, text=True, timeout=60).stdout.strip()
        self.assertEqual((held, free), ('1', '0'))


    def test_fd_idiom(self):
        """`( flock 9; tool ) 9>LOCK`: the flock that /proc/locks names has exited; the subshell's fd 9 holds it."""
        d = tempfile.mkdtemp(prefix='kl-rc-test-lock-')
        self.addCleanup(shutil.rmtree, d, True)
        lk = os.path.join(d, 'lock')
        probe = f'import sys; sys.path.insert(0, {HERE!r}); import refactor_check as r; print(len(r.lock_held_by_caller({lk!r})))'
        cmd = f'( flock 9; {sys.executable} -c "{probe}" ) 9>{lk}'
        got = subprocess.run(['bash', '-c', cmd], capture_output=True, text=True, timeout=60).stdout.strip()
        self.assertNotEqual(got, '0')
        self.assertTrue(got.isdigit(), got)

    def test_waiting_prints_periodically(self):
        d = tempfile.mkdtemp(prefix='kl-rc-test-lock-')
        self.addCleanup(shutil.rmtree, d, True)
        lk = os.path.join(d, 'lock')
        holder = subprocess.Popen(['flock', lk, 'sleep', '2.5'])
        try:
            time.sleep(0.5)
            msgs = []
            old = rc.say
            rc.say = msgs.append
            try:
                status = rc.run_locked(['sh', '-c', 'exit 3'], lk, period=0.7)
            finally:
                rc.say = old
        finally:
            holder.wait()
        self.assertEqual(status, 3)
        self.assertGreaterEqual(len(msgs), 2, msgs)
        self.assertIn('still waiting', msgs[0])


class AcceptBase(unittest.TestCase):
    """lspgold --explain --accept-base (the re-check's MINOR 5 and NIT 12)."""
    A = '<| {"id": 114, "result": [1]}'
    C = '<| {"id": 114, "error": {"code": -32800}}'
    P, Q = '|> publish 1', '<| {"method": "publishDiagnostics"}'

    def test_order(self):
        want = lspgold.change_of(([self.A, self.P, self.Q], [self.C, self.P, self.Q]))
        same = ([self.A, self.P, self.Q], [self.C, self.P, self.Q])
        moved = ([self.A, self.P, self.Q], [self.Q, self.C, self.P])
        self.assertTrue(lspgold.same_change(same, want))
        # the old answer a fault changed (here by another body) still sits at the answer's position
        fault = ([self.P, '<| {"id": 114, "result": []}', self.Q], [self.P, self.C, self.Q])
        self.assertTrue(lspgold.same_change(fault, want))
        # the same change counted, the order not the base's: not explained
        self.assertEqual(lspgold.change_of(moved), want)
        self.assertFalse(lspgold.same_change(moved, want))
        self.assertFalse(lspgold.same_change(([self.P, self.A, self.Q], [self.C, self.P, self.Q]), want))

    def test_reason_required(self):
        class A:
            accept_base = ['s=why']
        self.assertEqual(lspgold.accepted_bases(A), {'s': 'why'})
        for bad in ('s', 's=', 's=  ', '=why'):
            A.accept_base = [bad]
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                lspgold.accepted_bases(A)


class Nit5Comments(unittest.TestCase):

    def test_doc_comments(self):
        self.assertEqual(rc.doc_comments('//! m\nfn f() {}\n    /// d\n// plain\n'), ['//! m', '/// d'])


if __name__ == '__main__':
    # (bootstrap/sources_digest.py reads files without closing them: its ResourceWarnings are noise here.)
    unittest.main(warnings='ignore')
