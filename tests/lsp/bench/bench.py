#!/usr/bin/env python3
"""The language server's benchmark (SELF_HOSTING_PLAN §87, the post-h2 design's step R0): how long
`klc-tools lsp` takes to settle after what an editor sends, on klk's own sources, in units of U.

  tests/lsp/bench/bench.py [--klc K] [--only S,S...] [--runs N] [--json OUT] [--check TARGETS
                           [--phase P]] [--max-load L | --force-load] [--docs TREE] [--base-klc K0]

U is one analysis of klk/main.kl: the median of 3 times from opening klk/main.kl alone (a new
server each time) to its first publish, measured in the same run, so that each scenario's time in
U holds across machine loads. (U is open-to-first-publish; the post-h2 design's U, 3.2 to 3.4 s,
was a keystroke on main.kl alone. The ratios reproduce the design's all the same: SELF_HOSTING_PLAN
§87.1.) U is measured again at the end and the drift reported (flagged above 5%: the run's ratios
are uncertain by about that much); the ratios use the first. Each scenario runs N times (default
5) and reports its median and maximum, in seconds and in U, the worker's peak memory (VmHWM, the
largest of its workers) and the 1-minute load when it started; the notes count the publishes'
analyses the server abandoned as stale (R5, SELF_HOSTING_PLAN §130; KLK_LSP_STATS, over the
scenario's runs and the opening).

"Settle" is the time from the scenario's clock start (the first message of the keystroke and the
requests that follow it; a burst's last keystroke; a restore's kill) to the last message the
server sends before 1 s of quiet, once every request has its answer (a result or an error) and
the edited document is published at its new version. "The five" are klk/main.kl, check.kl, types.kl, parser.kl and
lower.kl, opened in that order (main.kl is the program, the others its modules).

Since P8c (SELF_HOSTING_PLAN §121) check.kl is the module's root part, 3,292 lines, not the 30,661
lines it was (the checker is in 12 files, the largest check_exprs.kl at 3,939 lines). The check
scenarios (five-one-check, five-editor-check, five-burst, five-burst-vscode, five-check-error,
five-check-borrow) so type into a 3-4k-line file rather than a 30k one: their per-document parts
(symbols, semantic tokens) are smaller, and their times do not compare with the records before
P8c (§87, §89, §112). targets.txt's bounds were set on the big file.

The scenarios:
  small              tests/lsp/sample.kl alone: a keystroke (a comment line added at the end)
  five-one-main      the five open: a keystroke in main.kl (a comment line at the end)
  five-one-check     the five open: a keystroke in check.kl
  five-editor-check  the five open: a keystroke in check.kl and what VS Code sends after it
                     (documentSymbol, semanticTokens/full, codeAction at the cursor)
  five-burst         the five open: five keystrokes in check.kl typing a word in a comment at the
                     top of a function's body (the text stays valid, so each analysis is a whole
                     one), each with a completion there and that completion's cancel, all sent at
                     once (the post-h2 design's p5c)
  five-burst-vscode  the same five keystrokes as VS Code sends them while typing, 0.1 s apart:
                     each completion cancelled by the next keystroke, the last one answered
  five-hover         the five open: a hover in main.kl alone in its batch (no edit), timed to its
                     answer: the per-batch cost of R2's check_disk (the review's MINOR 2: a
                     request-only batch, which the keystroke scenarios don't see; at least 15 hovers
                     a run, the medians in ms: 0.7 ms on lspA1, 6.6 to 7.8 ms on R2)
  five-main-error    the five open, main.kl given an error (an unknown name, in a function added
                     at its end: the program's analysis stops in the front end, so R3's fallback,
                     SELF_HOSTING_PLAN §92.8, analyses the four modules on their own) and settled:
                     a keystroke in main.kl with the error kept. The keystroke that adds the error
                     (the first, its median) is in the notes.
  five-check-error   the same in check.kl, a module (the 9 (b) review's MAJOR 2, SELF_HOSTING_PLAN
                     §92.10): check.kl given the unknown name, then a keystroke in check.kl with it
                     kept. The program's analysis stops in the front end on an error in a module,
                     which every module's own analysis loads too, so the fallback doesn't run: the
                     keystroke is main.kl's analysis alone, stopped early (0.51 s on K0, 1.90 s
                     when the fallback ran).
  five-check-borrow  the same with a borrow error in check.kl (a view in use across an
                     assignment): the program's analysis stops after the borrow check (2.0 s on
                     K0, 8.8 to 9.0 s when the fallback ran).
  five-unrelated     the five open and x.kl, a standalone document opened in the editor and never
                     saved (no file on the disk): a keystroke in check.kl, then 0.3 s later one in
                     x.kl, which no analysis of the five reads (the R5b review's M1, SELF_HOSTING_PLAN
                     §134.8: news that matches nothing; before its fix each of the ownership
                     stages' thousands of cancel asks judged it again, +2.7 s; `abandoned` must
                     stay 0)
  five-open          a new server: opening the five, until all five are published
  tools-one          klk/tools.kl alone: a keystroke (two-programs' reference)
  two-programs       main.kl, tools.kl, lsp_server.kl and super.kl open (two programs sharing
                     most of klk): a keystroke in lsp_server.kl
  r4a-main           (not run by default; SELF_HOSTING_PLAN §120, R4a) main.kl and check.kl open
                     (a new server each run), settled; then requests about check.kl, each alone,
                     timed to its answer: a hover first (`first`: before R4b it made check.kl's
                     own analysis; since R4b, §123, the program's analysis answers), then hover,
                     definition, references, prepareRename, completion, signatureHelp,
                     documentSymbol, semanticTokens/full, codeAction (the whole text) and a rename
                     of a local. The times are every request's but the first; the note gives each
                     kind's median. (R4a's prototype answered from the program only under
                     KLK_LSP_R4A=1; R4b has no switch: compare with `--klc` a base build.)
  r4a-tools          the same with tools.kl and lsp_server.kl (its program: lsp_server.kl isn't
                     main.kl's module)
  restore            the five open, each one's documentSymbol asked (as VS Code does at an open:
                     the worker then holds the five documents' analyses, the four modules' own
                     too), then the worker killed (SIGKILL, by its PID): a hover in main.kl, timed
                     from the kill to its answer. Before C3 (SELF_HOSTING_PLAN §112) the restore
                     made every analysis the dead worker had again; since, only main.kl's, for the
                     hover (lazy restore). (Before C3 the scenario asked no documentSymbol: after
                     R3 the worker then held main.kl's analysis alone, so it no longer measured a
                     restore of several.)

Repeatability. The 1-minute load average is recorded at the start, before each scenario and at
the end; above --max-load (default 2, the A1 review's MINOR 4: nproc/2 let a run at load 5 to 7.5
through, 5 to 18% slower) at the start the run is refused (exit 2) unless --force-load. Even at
load 2 or less one scenario moved 11% between two runs (§87.5): quote runs started on an idle
machine, under the corpus lock. Run it under the machine's heavy-job scope
(~/.cache/kl-heavy.sh on the development machine) with a `timeout`: a whole run takes about 25
minutes at today's speed. `--check TARGETS` compares each scenario's median with its limit in
TARGETS (tests/lsp/bench/targets.txt, the section `--phase P`, default `today`) with a 25%
margin, and each `peak` target (the worker's peak, in MB or in times U's, main.kl alone) with a
5% margin: exit 1 if one is over. Timing is noisy, so the bench is not a merge gate; each language
server step's write-up quotes it.

The server is K's klc-tools (default build/klc's, beside it), in a fresh XDG_CACHE_HOME; the
documents are this tree's klk/*.kl and tests/lsp/sample.kl (`--docs TREE`: another checkout's,
as refactor_check.py --speed gives a base build its own). `--only=` (no scenario) measures U
alone. Only this process's own servers are ever killed, by PID.

`--base-klc K0` (R7, SELF_HOSTING_PLAN §118: a cheaper analysis is judged against the build before
it, not in U): U is measured with K0's klc-tools too, on the same documents, alternating with K's
(each the median of 3), and reported as `U-base`. A target names them as scenarios: `U 0.8 x
U-base` (K's U at most 0.8 times K0's; U itself is this alternating median then, and the scenarios'
ratios use it), judged with a 5% margin (BASE_MARGIN: the pair is measured together), not 25%.
"""
import argparse
import json
import os
import re
import select
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, '..', '..', '..'))
DOCS = REPO
KLK = os.path.join(DOCS, 'klk')
FIVE = ['main.kl', 'check.kl', 'types.kl', 'parser.kl', 'lower.kl']
TWO = ['main.kl', 'tools.kl', 'lsp_server.kl', 'super.kl']
SCENARIOS = ['small', 'five-one-main', 'five-one-check', 'five-editor-check', 'five-burst', 'five-burst-vscode',
             'five-hover', 'five-main-error', 'five-check-error', 'five-check-borrow', 'five-unrelated', 'five-open', 'tools-one',
             'two-programs', 'restore']
# R4a's scenarios (SELF_HOSTING_PLAN §120): accepted by --only, not run by default.
EXTRA = ['r4a-main', 'r4a-tools']
# How long one wait for the server may take before the run is abandoned (s).
WAIT = 1800
QUIET = 1.0
# VS Code's keystrokes in five-burst-vscode (s apart).
TYPING = 0.1
MARGIN = 1.25
# The worker's peak is steadier than a time: its targets' margin.
PEAK_MARGIN = 1.05
# A time against U-base (`--base-klc`): the two are measured alternating in one run, so this
# margin, not MARGIN.
BASE_MARGIN = 1.05
# The 1-minute load above which a run is refused (--max-load), and U's drift that is flagged.
MAX_LOAD = 2.0
DRIFT = 0.05


def say(*a):
    print(*a, flush=True)


def uri(path):
    return 'file://' + path


# ---- the client --------------------------------------------------------------------------------

class Server:
    """One `klc-tools lsp` (the supervisor) and the client's side of its pipes."""

    def __init__(self, tools, xdg):
        e = dict(os.environ)
        e['XDG_CACHE_HOME'] = xdg
        for v in ('KLC_LSP_LOG', 'KLK_LSP_FAULT', 'KLC_LSP_FAULT'):
            e.pop(v, None)
        # (C2 review, NIT-5: the watchdog is off, whatever the caller's environment says.)
        e['KLK_LSP_WATCHDOG'] = '0'
        # (R5, SELF_HOSTING_PLAN §130: the server says each publish's analysis it abandons on
        # stderr; `stop` counts them, `abandoned`. A server before R5 says nothing.)
        e['KLK_LSP_STATS'] = '1'
        self.err = tempfile.TemporaryFile()
        self.abandoned = 0
        self.p = subprocess.Popen([tools, 'lsp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=self.err, env=e)
        self.buf = b''
        self.id = 0
        self.peak = 0
        self.init()

    def send(self, obj):
        body = json.dumps(obj, ensure_ascii=False).encode('utf-8', 'surrogatepass')
        self.p.stdin.write(b'Content-Length: %d\r\n\r\n' % len(body) + body)
        self.p.stdin.flush()

    def read(self, timeout):
        """The next message, None after `timeout` s with none, 'EOF' at the server's end."""
        end = time.time() + timeout
        while True:
            h = self.buf.find(b'\r\n\r\n')
            if h >= 0:
                n = int(self.buf[:h].split(b':')[1])
                if len(self.buf) >= h + 4 + n:
                    body = self.buf[h + 4:h + 4 + n]
                    self.buf = self.buf[h + 4 + n:]
                    return json.loads(body)
            left = end - time.time()
            if left <= 0:
                return None
            r, _, _ = select.select([self.p.stdout], [], [], left)
            if not r:
                return None
            d = os.read(self.p.stdout.fileno(), 1 << 16)
            if not d:
                return 'EOF'
            self.buf += d

    def note(self, method, params):
        self.send({'jsonrpc': '2.0', 'method': method, 'params': params})

    def request(self, method, params):
        self.id += 1
        self.send({'jsonrpc': '2.0', 'id': self.id, 'method': method, 'params': params})
        return self.id

    def init(self):
        i = self.request('initialize', {'capabilities': {}})
        while True:
            m = self.read(WAIT)
            if m is None or m == 'EOF':
                raise SystemExit('bench: the server gave no answer to initialize')
            if m.get('id') == i:
                break
        self.note('initialized', {})

    def open(self, path, text):
        self.note('textDocument/didOpen', {'textDocument': {'uri': uri(path), 'languageId': 'kl', 'version': 1, 'text': text}})

    def change(self, path, text, v):
        self.note('textDocument/didChange', {'textDocument': {'uri': uri(path), 'version': v}, 'contentChanges': [{'text': text}]})

    def workers(self):
        """The supervisor's children (its workers), by /proc."""
        out = []
        try:
            for t in os.listdir(f'/proc/{self.p.pid}/task'):
                with open(f'/proc/{self.p.pid}/task/{t}/children') as f:
                    out += [int(x) for x in f.read().split()]
        except OSError:
            pass
        return out

    def sample_peak(self):
        for w in self.workers():
            try:
                with open(f'/proc/{w}/status') as f:
                    for ln in f:
                        if ln.startswith('VmHWM:'):
                            self.peak = max(self.peak, int(ln.split()[1]) // 1024)
            except OSError:
                pass

    def settle(self, answers, want=None, pubs=0, t0=None):
        """Reads until `answers` answers have come and (`want` = (path, version)) that document
        is published at that version (else `pubs` publishes), then until QUIET s pass with
        nothing: the time of the last message since t0, the caller's clock start (default now;
        None if the server ended or hung)."""
        t0 = t0 if t0 is not None else time.time()
        got_a = got_p = 0
        done_v = want is None
        last = 0.0
        while True:
            ready = got_a >= answers and (done_v if want else got_p >= pubs)
            m = self.read(QUIET if ready else WAIT)
            if m is None and ready:
                return last
            if m is None or m == 'EOF':
                return None
            last = time.time() - t0
            if m.get('method') == 'textDocument/publishDiagnostics':
                got_p += 1
                pr = m['params']
                if want and pr['uri'] == uri(want[0]) and pr.get('version') == want[1]:
                    done_v = True
            elif 'id' in m and 'method' not in m:
                got_a += 1

    def stop(self):
        self.sample_peak()
        for w in self.workers():
            try:
                os.kill(w, signal.SIGKILL)
            except OSError:
                pass
        try:
            self.p.kill()
        except OSError:
            pass
        self.p.wait()
        self.err.seek(0)
        self.abandoned = self.err.read().count(b"klc lsp: abandoned a publish's analysis")
        self.err.close()


# ---- the scenarios -----------------------------------------------------------------------------

def text_of(name):
    p = name if os.path.isabs(name) else os.path.join(KLK, name)
    with open(p, encoding='utf-8') as f:
        return p, f.read()


def opened(tools, xdg, names):
    """A new server with `names` open, settled: (server, open time, {name: (path, text)})."""
    s = Server(tools, xdg)
    docs = {}
    t0 = time.time()
    for n in names:
        p, t = text_of(n)
        docs[n] = (p, t)
        s.open(p, t)
    t = s.settle(0, pubs=len(names), t0=t0)
    if t is None:
        s.stop()
        raise SystemExit(f'bench: the server ended or hung opening {names}')
    return s, t, docs


def comment_edit(text, v):
    return text + f'\n// bench edit {v}\n'


def body_line(text):
    """The offset just after the first line `fn NAME(...) ... {` at the start of a line: where
    five-burst types (in a function's body, at its top)."""
    at = 0
    for ln in text.splitlines(keepends=True):
        s = ln.rstrip('\n')
        if (s.startswith('fn ') or s.startswith('pub fn ')) and s.endswith('{'):
            return at + len(ln)
        at += len(ln)
    return len(text)


def lsp_pos(text, off):
    pre = text[:off]
    line = pre.count('\n')
    col = len(pre.rsplit('\n', 1)[-1].encode('utf-16-le')) // 2
    return {'line': line, 'character': col}


def keystrokes(s, doc, runs, extra=None, v0=2):
    """`runs` keystrokes (a comment line added at the end, each its own version, from `v0`), each
    settled before the next: their times. `extra(s, path, text)` sends the requests that follow a
    keystroke and returns how many."""
    path, text = doc
    out = []
    for r in range(runs):
        v = v0 + r
        new = comment_edit(text, v)
        t0 = time.time()
        s.change(path, new, v)
        n = extra(s, path, new) if extra else 0
        t = s.settle(n, want=(path, v), t0=t0)
        if t is None:
            raise SystemExit(f'bench: the server ended or hung after a keystroke in {path}')
        out.append(t)
        s.sample_peak()
    return out


def editor_requests(s, path, text):
    end = lsp_pos(text, len(text) - 1)
    td = {'textDocument': {'uri': uri(path)}}
    s.request('textDocument/documentSymbol', td)
    s.request('textDocument/semanticTokens/full', td)
    s.request('textDocument/codeAction', {**td, 'range': {'start': end, 'end': end}, 'context': {'diagnostics': []}})
    return 3


def burst(s, doc, runs, vscode):
    """`runs` bursts of five keystrokes typing a word in a comment at the top of a function's body,
    each with a completion at the word's end: cancelled at once (p5c) or by the next keystroke
    (VS Code). (A bare name there would be a parse error, which stops each analysis early.)"""
    path, text = doc
    at = body_line(text)
    out = []
    v = 1
    for r in range(runs):
        typed = ''
        pending = None
        t0 = None
        for i in range(5):
            if vscode and i > 0:
                time.sleep(TYPING)
            typed += 'zqx'[i % 3]
            line = '    // ' + typed + '\n'
            new = text[:at] + line + text[at:]
            v += 1
            if pending is not None:
                s.note('$/cancelRequest', {'id': pending})
                pending = None
            if t0 is None:
                t0 = time.time()
            s.change(path, new, v)
            rid = s.request('textDocument/completion', {'textDocument': {'uri': uri(path)}, 'position': lsp_pos(new, at + 7 + len(typed))})
            if vscode:
                pending = rid
            else:
                s.note('$/cancelRequest', {'id': rid})
        # (Measured from the last keystroke, as the others: what the user waits for after typing.)
        t0_last = time.time()
        t = s.settle(5, want=(path, v), t0=t0_last)
        if t is None:
            raise SystemExit(f'bench: the server ended or hung in a burst in {path}')
        out.append(t)
        s.sample_peak()
        # The burst's text taken back out, settled (not timed), so each run starts alike.
        v += 1
        s.change(path, text, v)
        if s.settle(0, want=(path, v)) is None:
            raise SystemExit('bench: the server ended or hung after a burst')
    return out


# five-unrelated's standalone document (never saved: no file on the disk) and the gap (s) between
# the keystroke in check.kl and the one in it.
UNRELATED = 'fn main() {\n    print(1, "\\n");\n}\n'
UNRELATED_GAP = 0.3


def unrelated(s, doc, runs, xdg):
    """`runs` keystrokes in check.kl, each followed UNRELATED_GAP s later by a keystroke in x.kl,
    a standalone document never saved, which check.kl's program doesn't read: timed from check.kl's
    keystroke, each settled before the next (the R5b review's M1)."""
    xp = os.path.join(xdg, 'unrelated-never-saved', 'x.kl')
    s.open(xp, UNRELATED)
    if s.settle(0, want=(xp, 1)) is None:
        raise SystemExit('bench: five-unrelated: the server ended or hung opening x.kl')
    path, text = doc
    out = []
    for r in range(runs):
        v = 2 + r
        t0 = time.time()
        s.change(path, comment_edit(text, v), v)
        time.sleep(UNRELATED_GAP)
        s.change(xp, UNRELATED + f'// x {v}\n', v)
        t = s.settle(0, want=(path, v), t0=t0)
        if t is None:
            raise SystemExit('bench: five-unrelated: the server ended or hung after a keystroke')
        out.append(t)
        s.sample_peak()
    return out


# five-main-error's error in main.kl: an unknown name, so its analysis stops in the front end.
MAIN_ERROR = '\nfn bench_error() -> i64 {\n    bench_nope\n}\n'


# five-check-borrow's error in check.kl: a borrow error, so the program's analysis stops after the
# borrow check.
BORROW_ERROR = ('\nstruct BenchB {\n    v: [dyn]i64,\n}\n\nfn bench_hold() -> i64 {\n    var b = BenchB { v: [] };\n'
                '    let r = &b.v;\n    b.v = [];\n    r.len\n}\n')


def main_error(s, doc, runs, error=MAIN_ERROR):
    """five-main-error (and five-check-error, five-check-borrow, in check.kl): `runs` times, the
    document given `error` (timed: the breaking keystroke) and then a keystroke with it kept
    (timed: the scenario's), and the error taken back out (settled, not timed), so each run starts
    alike: (the kept-error keystrokes' times, the breaking ones')."""
    path, text = doc
    bad = text + error
    out, breaks = [], []
    v = 1
    for r in range(runs):
        v += 1
        t0 = time.time()
        s.change(path, bad, v)
        t = s.settle(0, want=(path, v), t0=t0)
        if t is None:
            raise SystemExit('bench: the server ended or hung adding the error')
        breaks.append(t)
        s.sample_peak()
        out += keystrokes(s, (path, bad), 1, v0=v + 1)
        v += 2
        s.change(path, text, v)
        if s.settle(0, want=(path, v)) is None:
            raise SystemExit('bench: the server ended or hung taking the error out')
    return out, breaks


def restore(s, docs, runs):
    """`runs` times: the worker killed, then a hover in main.kl timed to its answer. First each of
    the five's documentSymbol (VS Code asks it at an open), so that the worker holds the analyses of
    all five (C3: the restore makes none of them again until one is needed)."""
    path, text = docs['main.kl']
    for n in FIVE:
        s.request('textDocument/documentSymbol', {'textDocument': {'uri': uri(docs[n][0])}})
    if s.settle(len(FIVE)) is None:
        raise SystemExit('bench: restore: the server ended or hung answering the documentSymbols')
    out = []
    last_kill = 0.0
    for r in range(runs):
        # (At most 5 deaths in 60 s end the server: the kills are 13 s apart at least.)
        gap = time.time() - last_kill
        if gap < 13:
            time.sleep(13 - gap)
        s.sample_peak()
        ws = s.workers()
        if len(ws) != 1:
            raise SystemExit(f'bench: restore: the server has {len(ws)} workers, not 1')
        # (Timed from the kill: the supervisor starts its restore when it sees the death, so the
        # 0.3 s before the hover is sent is part of what the user waits for.)
        os.kill(ws[0], signal.SIGKILL)
        last_kill = t0 = time.time()
        time.sleep(0.3)
        s.request('textDocument/hover', {'textDocument': {'uri': uri(path)}, 'position': lsp_pos(text, body_line(text))})
        t = s.settle(1, t0=t0)
        if t is None:
            raise SystemExit('bench: restore: the server ended or hung')
        out.append(t)
    s.sample_peak()
    return out


def hovers(s, docs, runs):
    """At least 15 times: a hover in main.kl, sent alone and timed to its answer, with nothing else
    in the batch (no edit): what a batch that only asks costs."""
    path, text = docs['main.kl']
    pos = lsp_pos(text, text.index('fn main') + 3)
    out = []
    for _ in range(max(runs, 15)):
        t0 = time.time()
        s.request('textDocument/hover', {'textDocument': {'uri': uri(path)}, 'position': pos})
        t = s.settle(1, t0=t0)
        if t is None:
            raise SystemExit('bench: five-hover: the server ended or hung')
        out.append(t)
    s.sample_peak()
    return out


def r4a_requests(tools, xdg, runs, prog, mod):
    """R4a: `runs` new servers with `prog` and `mod` open, each asked about `mod` (the scenario's
    text above): (times but the first requests', worker peak MB, note)."""
    times, firsts, peak, kinds = [], [], 0, {}
    for _ in range(runs):
        s, _, docs = opened(tools, xdg, [prog, mod])
        try:
            path, text = docs[mod]
            td = {'textDocument': {'uri': uri(path)}}
            fn = re.search(r'^pub fn (\w+)', text, re.M)
            name = lsp_pos(text, fn.start(1))
            body = body_line(text)
            call = re.compile(r'\b[a-z_]\w*\(').search(text, body)
            local = re.search(r'^\s+let (?:var )?([a-z_]\w*) =', text, re.M)
            word = re.compile(r'[a-z_]\w*').search(text, body)
            whole = {'start': {'line': 0, 'character': 0}, 'end': lsp_pos(text, len(text))}
            reqs = [('hover', 'textDocument/hover', {**td, 'position': name}),
                    ('definition', 'textDocument/definition', {**td, 'position': name}),
                    ('references', 'textDocument/references', {**td, 'position': name, 'context': {'includeDeclaration': True}}),
                    ('prepareRename', 'textDocument/prepareRename', {**td, 'position': name}),
                    ('completion', 'textDocument/completion', {**td, 'position': lsp_pos(text, word.end())}),
                    ('signatureHelp', 'textDocument/signatureHelp', {**td, 'position': lsp_pos(text, call.end())}),
                    ('documentSymbol', 'textDocument/documentSymbol', td),
                    ('semanticTokens', 'textDocument/semanticTokens/full', td),
                    ('codeAction', 'textDocument/codeAction', {**td, 'range': whole, 'context': {'diagnostics': []}}),
                    ('rename', 'textDocument/rename', {**td, 'position': lsp_pos(text, local.start(1)), 'newName': local.group(1) + '_r4'})]
            for i, (kind, method, params) in enumerate([reqs[0]] + reqs):
                t0 = time.time()
                s.request(method, params)
                t = s.settle(1, t0=t0)
                if t is None:
                    raise SystemExit(f'bench: {mod}: the server ended or hung at {kind}')
                s.sample_peak()
                if i == 0:
                    firsts.append(t)
                else:
                    times.append(t)
                    kinds.setdefault(kind, []).append(t)
        finally:
            s.stop()
        peak = max(peak, s.peak)
    note = f'first {statistics.median(firsts):.2f} s; ' + ', '.join(f'{k} {statistics.median(v) * 1000:.0f} ms' for k, v in kinds.items())
    return times, peak, note


def run_scenario(name, tools, xdg, runs):
    """(times, worker peak MB, notes)."""
    if name in EXTRA:
        return r4a_requests(tools, xdg, runs, 'main.kl' if name == 'r4a-main' else 'tools.kl', 'check.kl' if name == 'r4a-main' else 'lsp_server.kl')
    sample = os.path.join(DOCS, 'tests/lsp/sample.kl')
    if name == 'five-open':
        times, peak = [], 0
        gone = 0
        for _ in range(runs):
            s, t, _ = opened(tools, xdg, FIVE)
            s.stop()
            times.append(t)
            peak = max(peak, s.peak)
            gone += s.abandoned
        return times, peak, f'{gone} analyses abandoned'
    names = {'small': [sample], 'tools-one': ['tools.kl'], 'two-programs': TWO}.get(name, FIVE)
    s, t_open, docs = opened(tools, xdg, names)
    try:
        if name == 'small':
            times = keystrokes(s, docs[sample], runs)
        elif name == 'tools-one':
            times = keystrokes(s, docs['tools.kl'], runs)
        elif name == 'two-programs':
            times = keystrokes(s, docs['lsp_server.kl'], runs)
        elif name == 'five-one-main':
            times = keystrokes(s, docs['main.kl'], runs)
        elif name == 'five-one-check':
            times = keystrokes(s, docs['check.kl'], runs)
        elif name == 'five-editor-check':
            times = keystrokes(s, docs['check.kl'], runs, editor_requests)
        elif name == 'five-burst':
            times = burst(s, docs['check.kl'], runs, False)
        elif name == 'five-burst-vscode':
            times = burst(s, docs['check.kl'], runs, True)
        elif name == 'five-hover':
            times = hovers(s, docs, runs)
        elif name == 'five-unrelated':
            times = unrelated(s, docs['check.kl'], runs, xdg)
        elif name in ('five-main-error', 'five-check-error', 'five-check-borrow'):
            doc = docs['main.kl'] if name == 'five-main-error' else docs['check.kl']
            times, breaks = main_error(s, doc, runs, BORROW_ERROR if name == 'five-check-borrow' else MAIN_ERROR)
            t_open = f'{t_open:.2f} s; adding the error {statistics.median(breaks):.2f} s median, ' + ' '.join(f'{b:.2f}' for b in breaks)
        elif name == 'restore':
            times = restore(s, docs, runs)
        else:
            raise SystemExit(f'bench: no scenario {name}')
    finally:
        s.stop()
    gone = f'; {s.abandoned} analyses abandoned'
    return times, s.peak, (f'opened in {t_open:.2f} s' if isinstance(t_open, float) else f'opened in {t_open}') + gone


def calibrate(tools, xdg):
    """U: the median of 3 times to klk/main.kl's first publish, opened alone in a new server."""
    ts, peak = [], 0
    for _ in range(3):
        s, t, _ = opened(tools, xdg, ['main.kl'])
        s.stop()
        ts.append(t)
        peak = max(peak, s.peak)
    return statistics.median(ts), ts, peak


def calibrate_pair(tools, base, xdg, xdg_base):
    """`calibrate` of K's tools and K0's (`--base-klc`), alternating, 3 each: (K's U, times, peak,
    K0's U, times, peak)."""
    ts, tb, peak, pb = [], [], 0, 0
    for _ in range(3):
        for (tl, x, out) in ((tools, xdg, ts), (base, xdg_base, tb)):
            s, t, _ = opened(tl, x, ['main.kl'])
            s.stop()
            out.append(t)
            if tl == tools:
                peak = max(peak, s.peak)
            else:
                pb = max(pb, s.peak)
    return statistics.median(ts), ts, peak, statistics.median(tb), tb, pb


# ---- targets -----------------------------------------------------------------------------------

def read_targets(path, phase):
    """{(scenario, 'time' or 'peak'): (limit, unit, ref)} of section `[phase]`: `SCENARIO LIMIT`
    where LIMIT is `N U` (in U), `N s` (seconds) or `N x SCENARIO` (times that scenario's median);
    or `SCENARIO peak N MB` or `SCENARIO peak N x main` (the worker's peak, in MB or in times the
    peak of main.kl alone, U's)."""
    out, cur = {}, None
    with open(path, encoding='utf-8') as fh:
        text = fh.read()
    for ln in text.splitlines():
        ln = ln.split('#', 1)[0].strip()
        if not ln:
            continue
        if ln.startswith('[') and ln.endswith(']'):
            cur = ln[1:-1]
            continue
        if cur != phase:
            continue
        f = ln.split()
        if len(f) == 3 and f[2] in ('U', 's'):
            out[(f[0], 'time')] = (float(f[1]), f[2], None)
        elif len(f) == 4 and f[2] == 'x':
            out[(f[0], 'time')] = (float(f[1]), 'x', f[3])
        elif len(f) == 4 and f[1] == 'peak' and f[3] == 'MB':
            out[(f[0], 'peak')] = (float(f[2]), 'MB', None)
        elif len(f) == 5 and f[1] == 'peak' and f[3] == 'x' and f[4] == 'main':
            out[(f[0], 'peak')] = (float(f[2]), 'x', 'main')
        else:
            raise SystemExit(f'bench: {path}: a target line I can\'t read: {ln!r}')
    if not out:
        raise SystemExit(f'bench: {path}: no section [{phase}]')
    return out


def check(results, u, upeak, targets):
    bad = 0
    say(f'\ntargets (a {MARGIN:.2f} margin for times, {BASE_MARGIN:.2f} against U-base, {PEAK_MARGIN:.2f} for peaks):')
    for (name, what), (lim, unit, ref) in targets.items():
        if name not in results:
            continue
        if what == 'peak':
            pk = results[name]['peak_mb']
            if unit == 'MB':
                got, shown = pk, f'peak {pk} MB'
            else:
                got, shown = pk / upeak, f'peak {pk / upeak:.2f} x main'
            ok = got <= lim * PEAK_MARGIN
            bad += not ok
            say(f'  {name:<18} {shown:>16}  limit {lim:g} {unit if unit == "MB" else "x main"}  {"ok" if ok else "OVER"}')
            continue
        med = results[name]['median']
        if unit == 'U':
            got, limit, shown = med / u, lim, f'{med / u:.2f} U'
        elif unit == 's':
            got, limit, shown = med, lim, f'{med:.3f} s'
        else:
            if ref not in results:
                say(f'  {name:<18} (needs {ref}: not measured)  FAIL')
                bad += 1
                continue
            got, limit, shown = med / results[ref]['median'], lim, f'{med / results[ref]["median"]:.2f} x {ref}'
        ok = got <= limit * (BASE_MARGIN if ref == 'U-base' else MARGIN)
        bad += not ok
        say(f'  {name:<18} {shown:>16}  limit {lim:g} {unit if unit != "x" else "x " + ref}  {"ok" if ok else "OVER"}')
    return bad


# ---- main --------------------------------------------------------------------------------------

def load1():
    with open('/proc/loadavg') as f:
        return float(f.read().split()[0])


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--klc', default=os.environ.get('KLC', os.path.join(REPO, 'build/klc')))
    ap.add_argument('--only', default=','.join(SCENARIOS))
    ap.add_argument('--runs', type=int, default=5)
    ap.add_argument('--json', default=None, help='write the results here')
    ap.add_argument('--check', default=None, metavar='TARGETS')
    ap.add_argument('--phase', default='today')
    ap.add_argument('--max-load', type=float, default=MAX_LOAD, help=f'refuse to start above this 1-minute load (default {MAX_LOAD:g})')
    ap.add_argument('--force-load', action='store_true', help='run even above --max-load')
    ap.add_argument('--docs', default=REPO, metavar='TREE', help='the checkout whose klk/ and tests/lsp/sample.kl are opened')
    ap.add_argument('--base-klc', default=None, metavar='K0', help="U measured with K0's klc-tools too, alternating (`U-base`)")
    a = ap.parse_args()
    global DOCS, KLK
    DOCS = os.path.abspath(a.docs)
    KLK = os.path.join(DOCS, 'klk')
    tools = os.path.join(os.path.dirname(os.path.abspath(a.klc)), 'klc-tools')
    if not os.access(tools, os.X_OK):
        say(f'bench: no klc-tools at {tools}')
        return 2
    base = None
    if a.base_klc:
        base = os.path.join(os.path.dirname(os.path.abspath(a.base_klc)), 'klc-tools')
        if not os.access(base, os.X_OK):
            say(f'bench: no klc-tools at {base} (--base-klc)')
            return 2
    only = [x for x in a.only.split(',') if x]
    for x in only:
        if x not in SCENARIOS + EXTRA:
            say(f'bench: no scenario {x} ({", ".join(SCENARIOS + EXTRA)})')
            return 2
    targets = read_targets(a.check, a.phase) if a.check else None
    if targets and not base and any(t[2] == 'U-base' for t in targets.values()):
        say(f'bench: section [{a.phase}] of {a.check} judges against U-base: give --base-klc (the build before it)')
        return 2
    l0 = load1()
    cpus = os.cpu_count() or 1
    if l0 > a.max_load and not a.force_load:
        say(f'bench: the load is {l0:.1f}, above --max-load {a.max_load:g}: refused (wait for an idle machine; --force-load runs anyway)')
        return 2
    info = ''
    bi = os.path.join(os.path.dirname(tools), 'BUILD-INFO')
    if os.path.exists(bi):
        info = ' '.join(ln.strip() for ln in open(bi) if ln.startswith(('commit', 'sources')))
    say(f'bench: {tools} ({info}); load {l0:.1f} on {cpus} cpus; {a.runs} runs')
    xdg = tempfile.mkdtemp(prefix='kl-lspbench-')
    xdg_base = tempfile.mkdtemp(prefix='kl-lspbench-base-')
    try:
        results = {}
        if base:
            u, us, upeak, ub, ubs, ubpeak = calibrate_pair(tools, base, xdg, xdg_base)
            bi0 = os.path.join(os.path.dirname(base), 'BUILD-INFO')
            binfo = ' '.join(ln.strip() for ln in open(bi0) if ln.startswith(('commit', 'sources'))) if os.path.exists(bi0) else ''
            say(f'U-base = {ub:.2f} s ({base} ({binfo}), alternating with this build: {", ".join(f"{x:.2f}" for x in ubs)}; worker peak {ubpeak} MB)')
            results['U-base'] = {'median': ub, 'max': max(ubs), 'times': ubs, 'peak_mb': ubpeak, 'note': 'K0', 'load': l0}
        else:
            u, us, upeak = calibrate(tools, xdg)
        say(f'U = {u:.2f} s (main.kl alone, open to publish: {", ".join(f"{x:.2f}" for x in us)}; worker peak {upeak} MB)'
            + (f': {u / ub:.2f} x U-base' if base else ''))
        results['U'] = {'median': u, 'max': max(us), 'times': us, 'peak_mb': upeak, 'note': '', 'load': l0}
        say(f'\n{"scenario":<18} {"median":>8} {"max":>8} {"med U":>7} {"max U":>7} {"peak MB":>8}  runs')
        for name in only:
            ls = load1()
            times, peak, note = run_scenario(name, tools, xdg, a.runs)
            med, mx = statistics.median(times), max(times)
            note = f'load {ls:.1f}' + (f'; {note}' if note else '')
            results[name] = {'median': med, 'max': mx, 'times': times, 'peak_mb': peak, 'note': note, 'load': ls}
            say(f'{name:<18} {med:8.3f} {mx:8.3f} {med / u:7.2f} {mx / u:7.2f} {peak:8d}  '
                f'{" ".join(f"{t:.2f}" for t in times)}  ({note})')
        u_end, us_end, _ = calibrate(tools, xdg) if only else (u, us, upeak)
        drift = u_end / u - 1
        say(f'\nU = {u_end:.2f} s at the end ({", ".join(f"{x:.2f}" for x in us_end)}): {drift * 100:+.1f}% from the start'
            + (f'  DRIFT over {DRIFT * 100:.0f}%: the ratios are uncertain by about that much' if abs(drift) > DRIFT else ''))
        l1 = load1()
        say(f'load {l0:.1f} at the start, {l1:.1f} at the end')
        if a.json:
            with open(a.json, 'w') as f:
                json.dump({'tools': tools, 'build': info, 'load': [l0, l1], 'runs': a.runs, 'U': u, 'U_times': us,
                           'U_peak_mb': upeak, 'U_end': u_end, 'U_end_times': us_end, 'U_drift': drift, 'results': results}, f, indent=1)
        if targets:
            return 1 if check(results, u, upeak, targets) else 0
        return 0
    finally:
        shutil.rmtree(xdg, ignore_errors=True)
        shutil.rmtree(xdg_base, ignore_errors=True)


if __name__ == '__main__':
    sys.exit(main())
