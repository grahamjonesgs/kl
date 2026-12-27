#!/usr/bin/env python3
"""The language server's stored answers (SELF_HOSTING_PLAN §81, h2's preparation): what a Kl
compiler's `klc lsp` answers to a fixed, deterministic set of sessions, recorded once (with the
Rust klc, while it is the reference) and checked against any compiler, so that after h2 the
server is judged without klc. In tests/expect/lsp-*.txt, expect.py's form (`== KEY`, then field
lines; records sorted by key).

  klk/tools/lspgold.py [--compiler K] [--only F,...] [--match TEXT]...
                       [--every N] [--update KEY... | --update-all [--force]] [--against K0]
                       [--twice] [--jobs N] [--list] [--tmp DIR]
                       [--explain [--allow CLASS,...] [--accept-base SESSION=REASON]... [--moved FILE]]
                       [--nocache [--nocache-all]] [--respec SESSION=REASON]...
                       [--watchdog SECONDS|default]

`--respec 'SESSION=REASON'` (SELF_HOSTING_PLAN §89.6; SESSION as the key's, `fault fixture two`):
a step that legitimately changes the number of analyses a session makes (R2, and C3's lazy
restore) changes its spec list, whose `analysis:N` specs are numbered. Alone, --respec recomputes
the named sessions' lists with this build, stores them in lsp-specs.txt, and writes the keys to
give --update (the old and the new specs). With --explain (and --against K0), nothing is stored:
those sessions are judged by kind of death point (each kind the reference list exercised must
still be), the renumbering reported rather than listed as LOST. `--nocache` runs every
multi-document record and a rotating tenth of the single-document ones (--nocache-all: all).

The families (each its shard, tests/expect/lsp-FAMILY.txt):

  sessions  tests/lsp/sessions/*.log through `lsp --replay` (sh6.py lsp's replay): every
            message the server sends, whole (`<| ` lines), stderr, the library copies' tree
  gen       the generated session of every corpus program (sh6.py's generator `gen_program`,
            seeded by the program's path, not its index: a new file adds one record and moves no
            other), through `--replay`: digests
  compl     sh6_compl.py's sets (targeted, unicode, big, split, odd names) in its stable mode
            (programs and seeds by path), through `--replay`: digests
  columns   sh6.py columns' sessions (every column of a fixed sample, and the scenarios), through
            `--replay`: digests
  live      every tenth generated session (by path) and every committed one through a live
            `klc lsp` in lockstep (sh6.py lsp-live's driver: each message, then sync requests):
            digests
  fault     sh6.py fault's sessions (twelve generated sessions, by path, and the supervisor's
            fixtures) live in lockstep, with no fault (`| base`) and under each fault spec
            (`| SPEC`; KLC_LSP_FAULT for klc, KLK_LSP_FAULT for klk): digests. A spec of klk's
            own (`answered:`, `published:`, `restore:`, `notify:`) is `same-as base`: klk's
            transcript with its fault, its panic report taken out, must be the base's (klc
            ignores it: skipped); but two `notify:` deaths of one message (`notify:M:N,
            notify:M:N+1`, sh6.py `notify_lost`: C1's lost paths, §102) store klk's own digest,
            and so does a spec with a `hang:` part (C2's watchdog, §107: `hang:N` hangs the
            worker in its Nth analysis, `hang:METHOD[:N]` in a request or notification; run with
            the watchdog at sh6.py HANG_BUDGET s, sh6.py `hang_env`), and so do sh6.py
            OWN_RECORDS' (a session's spec whose transcript is no longer the base's, R4b §123:
            `fixture lazy`'s restore death). And `fault watchdog
            sigstop` (sh6.py `sigstop_session`): a worker stopped with SIGSTOP while it waits,
            then a hover, which must be answered within HANG_BUDGET + 2 s (`in-time 1`)
  batch     sh6.py batch's sessions (the generated sessions whose path hashes to one in
            BATCH_EVERY, seven today, and the fixtures) in multi-message groups (sh6.py
            `regroup`), and the committed cancel sessions (tests/lsp/sessions/cancel_*.log) in
            their logged batches (the groups between `p` events), with no fault (`| base`) and
            under each of the session's specs: klk's live server given each group at once. The
            records were klc's `--replay` of the groups (the reference: klc's live batching is
            its reader thread's race), except those stored with klk since: R1's (§87.3: four
            generated sessions whose `$/cancelRequest` shares its request's group, and the
            fixture `cancel`) and the cancel sessions' (§87.6), and the fixtures `lost` and
            `lost_r3`'s (C1, §102). A spec of klk's own is `same-as base` (but `notify_lost`'s, as above); a klc fault with klk-only parts stores klc's panic count, and klk
            must report one more for each klk-only part that fires
  stress    sh6.py stress: a 5 MB didOpen during a large publish, the client closing after 100,
            300,000 and all bytes: the status and the bytes read. And RN's (SELF_HOSTING_PLAN
            §132): `unread answers` (300 outlines sent unread for 6 s: all answered in order, the
            supervisor under 40 MB meanwhile, the worker seen blocked in its write),
            `worker killed analysis|request|idle|fast` (the worker killed from outside by this
            harness: what the client and the log are told; `fast`, killed as each new one starts,
            ends at the kills' own limit) and `rename cancelled` (a running rename's cancel stops
            the worker); and the RN review's (§132.7) `rename cancelled in analysis|late
            notification|late request` (`cancel_job`: a cancel in an analysis the rename makes, and
            a cancel's kill placed after the worker has gone on, by the fault spec `cancel-late`),
            and int15's `rename cancelled news` (§136: R5's news told to the next worker too)
  multidoc  sh6.py's multidoc sessions (R2, SELF_HOSTING_PLAN §89): several open documents that
            share modules, through the live server, each group one batch: every corpus program
            under tests/ with modules beside it, its modules and it opened and closed in two orders
            with edits between (`corpus REL modules-first`, `program-first`), and stand-ins of
            klk's shape in the job's own directory (`fixture NAME`: two programs sharing a module,
            the one that sorts first opened later; a module of one program; an unsaved new file
            and `use` completion; the disk changed between batches): digests. Stored with the
            server's cache; `--nocache` must give the same. A session with fault specs (sh6.py
            MD_FAULTS: C3's disk changes around a lazy restore, §112.6) runs also in lockstep
            (`NAME lockstep`), and under each spec in both forms (`NAME | SPEC`, `NAME lockstep |
            SPEC`): its record holds stderr's panics; `--nocache` leaves out those whose spec
            counts analyses, as the fault family's

A program's `// klc-env: NAME=VALUE` lines (a hidden switch of klc's: `KLC_OPEN_FIELDS=1`,
SELF_HOSTING_PLAN §155, §161) set the server's environment: a committed session whose documents have
them runs with them (sessions, live), and also without (`sessions F without klc-env`); a gen, live
gen or multidoc session of such a program runs without them, and also with them (`KEY with
klc-env`). The fault, batch, compl and columns families don't read them.

The fault and batch sessions' spec lists are tests/expect/lsp-specs.txt (one entry a session).

A digest record holds `status S`, `msgs N SHA` (the messages and the digest of all), `blk I H H
...` (16 messages per digest, 8 digests a line: a difference shows which block), `err| ...`
(stderr, panics as `<panic>`, when short; else `err N SHA`), `listing-bad I: WHY` when the
directory listing of an import completion (left out of the digest: `no_modules`) is not one
module item per .kl file by stem, sorted, or not every .kl file beside the document and open
there, less the document (§81.7, the re-check's MINOR-R1), `tree N SHA` (the library copies
in the server's XDG_CACHE_HOME: path, mode, digest), and `rest`/`odd` when there are bytes after
the last message or headers that aren't `Content-Length: N`. Paths are masked: this checkout
`$REPO` (tests/lsp/sessions `$SESSIONS`), the server's cache `$XDG`, the job's directory
`$JOB`, the run's `$TMP`. `serverInfo.version` is `V` (sh6.py's norm_version).

A difference prints the stored and the new record (a unified diff, long lines marked where they
first differ); for a digest record, also the new messages of the first block that differs (each
cut at 400 characters); with `--against K0` (a previous build) the job run again with K0 and K in
full, every message, as one diff. `NEW`: no record stored; `STALE` (a whole run): a record no job
makes. Exit 0 when everything matches, 1 on a difference, 2 when the harness fails. `--update
KEY...` stores what the compiler gives for those records, `--update-all` for the run's changes
(new records only: a changed one, or past --max-changes, is refused unless --force), each change
printed first (SELF_HOSTING_PLAN §81.7); a session with no spec list gets one computed with the compiler, as sh6.py fault does.
`--twice`: every job twice, reporting the records that differ between the runs.

`--nocache` (R2's reference, §89; gates.sh's lspnocache): the server with KLK_LSP_NOCACHE=1, which
drops every analysis at every change as the server did before R2 (and publishes as R3 does, §92),
judged against the stored records (made with the cache): every one must match but the fault and
batch records whose spec counts analyses (`analysis:`, `restore:`, `crash:`: the cache makes fewer
analyses, so their deaths fall elsewhere), which are left out. Nothing is stored, and no record is stale.

`--watchdog` (C2, §107): every server runs with KLK_LSP_WATCHDOG=0 (the watchdog off, sh6.py
WATCHDOG), so that a loaded machine can't stop a worker a record expects to finish; `--watchdog
default` leaves it unset (the server's adaptive default), `--watchdog N` sets N s. The `hang:`
records and the SIGSTOP fixture set their own budget.

`--explain` (SELF_HOSTING_PLAN §87, the post-h2 design's 1.4, for a step that changes the
server's behaviour): after the run, the records that differ, counted by class: new, changed,
explained (below) or stale; the family; a fault or batch record's death points (its spec's kinds
joined by `+`: request, write, analysis, probe, answered, published, restore, crash; `base` for
the session's base record); the number of documents the session opens. `--allow CLASS,...`
(`FAMILY` or `FAMILY:KIND`; a spec is in a kind's class when one of its death points is that
kind) names the classes the step may change: a changed or stale record outside them exits 3 (new
records are listed, not judged). Then, for each fault or batch session with a changed record
(§87.6):
- **Its base record** must be unchanged, unless `--accept-base 'SESSION=REASON'` names the
  session (with `--against K0`, the step's base build): an explained change of the server's
  answers, as R1's four batch sessions (§87.3). Then every changed record of the session must
  show the base's change, or a part of it, and nothing else: the lines its full output gained
  from K0 to K among the base record's, and the lines it lost among the same messages (an answer
  by its id: the old answer may differ under the fault), each answer substituted as in the base
  (a part: a fault can keep a changed answer from being made, R4b §123). Positions are dropped.
  An id the base changed that a record leaves out must not hold K0's base answer in K's output
  (K back at K0's answer, not a fault keeping the answer from being made). Such records are
  `explained`, and outside --allow's judgement. One that shows anything else (a death that moved
  to another message, a recovery that changed, a fault that no longer fires) exits 3, and so does
  an --accept-base whose session's base didn't change. In a session also --respec'd (its deaths
  moved by design) such a record passes only when `--moved FILE` names it (its key, one a line:
  each one read, R4b's review m2; R4b's are klk/tools/r4b-moved.txt); a listed key that isn't
  such a record exits 3 too, so the list stays the run's exact judgement. Every unlisted one is
  printed, so the list is made from a first run and read.
- **Its death points' coverage**: its spec list is recomputed and the count of specs of each
  kind printed. With `--against K0`, recomputed with K0 and with K, by the same method (stored /
  K0 / K): a spec K0's list has and K's hasn't exits 3. Without it, stored against K's, and a
  kind exercised before but no more exits 3, which is a weak check, as printed: the request,
  write, answered and published specs come from the session's messages alone and can't drop
  while the session is the same; analysis and probe specs drop only if the session's analyses or
  probes collapse; a spec that still fires, but in another message, isn't seen (the base-change
  check above sees it, with --against). A batch session's recomputed list has none of the
  probe-owner specs, `probe:N,write:...` and `probe:N,answered:...`, whose owners came from the
  Rust klc's log, so fewer of those than stored is expected there.
Then the procedure: `--update KEY...` of the changed records only, the family run `--twice`, the
reviewer reading the `--against K0` diffs.

K is the compiler judged (default $KLC, else build/klc; klc-tools beside it): KLK_LIB is this
tree's lib/, and the faults are KLK_LSP_FAULT's. Imports sh6.py and sh6_compl.py (the generators
and the drivers). The records were stored with the Rust klc and checked with klk (§81); since h2
they are updated with klk (`--update KEY...`, §81.7).
"""
import argparse
import concurrent.futures as cf
import difflib
import hashlib
import json
import os
import re
import select
import shutil
import signal
import urllib.parse
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gold  # noqa: E402
import sh6  # noqa: E402
import sh6_compl  # noqa: E402
import stages  # noqa: E402

REPO = sh6.REPO


from klpaths import ON_MAC, as_on_the_pc, children_of, cmdline_of, default_klc, pair_problem  # noqa: E402 (one copy, §81.7)
EXPECT = os.path.join(REPO, 'tests/expect')
FAMILIES = ['sessions', 'gen', 'compl', 'columns', 'live', 'fault', 'batch', 'stress', 'multidoc']
BLOCK = 16
PER_LINE = 8
# The fault form's generated sessions: one in FAULT_EVERY by path digest (about ten; a threshold, not
# the first N, so that a new test file doesn't move the others; SELF_HOSTING_PLAN §81).
FAULT_EVERY = 300
# The batch form's generated sessions: one in BATCH_EVERY, the same way (about eleven).
BATCH_EVERY = 300
# The live family: one generated session in LIVE_EVERY (by path digest).
LIVE_EVERY = 10
ERR_INLINE = (12, 2048)


def h(b, n=16):
    return hashlib.sha256(b).hexdigest()[:n]


def stable(rel, salt=''):
    return int(hashlib.sha256((rel + salt).encode()).hexdigest()[:8], 16)


class Result:
    def __init__(self, lines, msgs=None, skip=None):
        self.lines = lines
        self.msgs = msgs or []
        self.skip = skip


class Ctx:
    def __init__(self, a):
        self.a = a
        self.k = a.compiler
        self.tmp = a.tmp
        self.var = 'KLK_LSP_FAULT'
        self.lock = threading.Lock()
        self._fx = None
        self.specs = read_shard('lsp-specs')
        self.new_specs = []
        self.sessions_seen = set()

    def mask(self, b, jd, xdg=None):
        if xdg:
            b = b.replace(xdg.encode(), b'$XDG')
        b = b.replace(sh6.SESSIONS_DIR.encode(), b'$SESSIONS')
        b = b.replace(jd.encode(), b'$JOB').replace(self.tmp.encode(), b'$TMP')
        return b.replace(REPO.encode(), b'$REPO')

    def fixtures(self):
        """sh6.py's supervisor fixtures, written once into TMP/fx (their URIs, `$TMP`)."""
        with self.lock:
            if self._fx is None:
                self._fx = sh6.lsp_fixtures(self.tmp)
            return self._fx


def text_lines(tag, b):
    s = b.decode('utf-8', 'replace')
    ls = s.split('\n')
    if ls and ls[-1] == '':
        ls.pop()
    return [tag + ln for ln in ls]


def err_lines(err):
    ls = text_lines('err| ', err)
    if len(ls) <= ERR_INLINE[0] and len(err) <= ERR_INLINE[1]:
        return ls
    return [f'err {len(ls)} {h(err)}']


LIB_DETAIL = "klc's library ("
NAME = re.compile(r'[A-Za-z_][A-Za-z0-9_]*')
# (The lexer's words only: `every`, `queue` and the like are names, and `use every;` is right.)
KEYWORDS = {'super', *re.findall(r'^        "(\w+)" => Tok', open(os.path.join(os.path.dirname(__file__), '..', 'lexer.kl')).read(), re.M)}


def no_modules(m, wants=None):
    """A reply to completion at a `use` (klk's `module_names`: every item a module, `module (F.kl)`
    or `klc's library (...)`, a folder, `folder (D)`, or `super`) without its `module (F.kl)` and
    folder items and `super` (MF2): they list the program's
    directory, so every file added to tests/run or tests/fail would change the record of each
    generated session there that completes at an import (the merge of 238e108 changed 2,600).
    Only such a reply: name completion's module items, the program's own imports, depend on its
    `use`s alone and are kept (§81.7, the h2prep review's MINOR-1). What is left out is checked
    instead (`listing_problem`); the committed sessions keep it (lsp-sessions, whole)."""
    # (By the libraries, which such a reply always has: when the files, the folders or `super` are
    # missing, that is to be found below.)
    if LIB_DETAIL.encode() not in m:
        return m, None
    try:
        o = json.loads(m)
    except ValueError:
        return m, None
    r = o.get('result') if isinstance(o, dict) else None
    items = r.get('items') if isinstance(r, dict) else r
    if not isinstance(items, list) or not items:
        return m, None
    if not all(isinstance(x, dict) and (x.get('kind') == 9 and str(x.get('detail', '')).startswith(('module (', LIB_DETAIL)) or is_folder(x) or is_super(x)) for x in items):
        return m, None
    # (After `use geo.`: a folder's modules, without the libraries; whole.)
    if not any(str(x.get('detail', '')).startswith(LIB_DETAIL) for x in items):
        return m, None
    folders = [x for x in items if is_folder(x)]
    listing = [x for x in items if str(x.get('detail', '')).startswith('module (')]
    keep = [x for x in items if str(x.get('detail', '')).startswith(LIB_DETAIL)]
    if isinstance(r, dict):
        r['items'] = keep
    else:
        o['result'] = keep
    why = listing_problem(listing)
    if not why and wants and json.dumps(o.get('id')) in wants:
        why = listing_incomplete(listing, *wants[json.dumps(o.get('id'))])
        why = why or folders_problem(folders, wants[json.dumps(o.get('id'))][0])
        why = why or super_problem(sum(is_super(x) for x in items), wants[json.dumps(o.get('id'))][0])
    return json.dumps(o, ensure_ascii=False, separators=(',', ':')).encode(), why


def is_folder(x):
    return x.get('kind') == 19 and str(x.get('detail', '')).startswith('folder (')


def is_super(x):
    return x.get('kind') == 14 and x.get('label') == 'super'


def holds_kl(q, deep):
    """Has the directory `q` a `.kl` file, or one of those in it, `deep` levels down at most (klk's)?"""
    try:
        es = list(os.scandir(q))
    except OSError:
        return False
    if any(e.name.endswith('.kl') and len(e.name) > 3 and e.name[0] != '.' for e in es):
        return True
    return deep > 1 and any(e.is_dir(follow_symlinks=False) and plain_name(e.name) and holds_kl(e.path, deep - 1) for e in es)


def plain_name(n):
    return NAME.fullmatch(n) and n not in KEYWORDS


def folders_problem(folders, doc):
    """What is wrong with an import completion's folders: each `D` with detail `folder (D)`, sorted
    and once each, and those directories beside the document that have a `.kl` file at most two
    levels below them and a name a `use` can have. None when nothing is."""
    got = [str(x.get('label', '')) for x in folders]
    for x in folders:
        if x.get('detail') != f'folder ({x.get("label")})':
            return f'the folder {x.get("label")!r} has detail {x.get("detail")!r}'
    try:
        want = sorted(e.name for e in os.scandir(os.path.dirname(doc)) if e.is_dir() and plain_name(e.name) and holds_kl(e.path, 3))
    except OSError:
        return None
    return None if got == want else f'the folders are {got!r}, not {want!r}'


def super_problem(n, doc):
    """What is wrong with an import completion's `super` items, `n` of them: one where the folder
    above the document's has a `.kl` file or another folder with one. None when nothing is."""
    d = os.path.dirname(doc)
    above = os.path.dirname(d)
    if not d or above == d:
        want = 0
    else:
        try:
            es = list(os.scandir(above))
        except OSError:
            return None
        want = int(holds_kl(above, 1) or any(e.is_dir(follow_symlinks=False) and e.name != os.path.basename(d) and plain_name(e.name) and holds_kl(e.path, 2) for e in es))
    return None if n == want else f'`super` is there {n} times, not {want}'


def listing_problem(listing):
    """What is wrong with the directory listing an import completion gave (klk's `module_names`,
    klc's): each item `STEM` with detail `module (STEM.kl)`, by stem (bytes) and once each. None
    when nothing is."""
    stems = []
    for x in listing:
        lab, det = str(x.get('label', '')), str(x.get('detail', ''))
        if det != f'module ({lab}.kl)':
            return f'the item {lab!r} has detail {det!r}, not {"module (" + lab + ".kl)"!r}'
        stems.append(lab.encode('utf-8', 'surrogatepass'))
    for i in range(1, len(stems)):
        if stems[i - 1] >= stems[i]:
            return f'not sorted and once each: {stems[i - 1].decode("utf-8", "replace")!r} before {stems[i].decode("utf-8", "replace")!r}'
    return None


def uri_path(u):
    return urllib.parse.unquote(u[7:]) if isinstance(u, str) and u.startswith('file://') else None


def client_of(src, jd):
    """The client's messages of a job, in order (dicts): from a session log or groups, the
    placeholders made this run's paths."""
    subs = sh6.placeholders(os.path.join(jd, 'xdg'))
    raw = []
    if isinstance(src, str):
        try:
            raw = [b for t, b in sh6.read_log(open(src, 'rb').read()) if t == '>']
        except (OSError, ValueError):
            return []
    elif src:
        raw = [json.dumps(m).encode() for g in src for m in g if isinstance(m, dict)]
    out = []
    for b in raw:
        try:
            out.append(json.loads(sh6.to_paths(b, subs)))
        except ValueError:
            pass
    return out


def listing_wants(client):
    """{the id (JSON): (the document's path, the open documents' paths)} of each completion
    request, the open documents as they were when it was sent."""
    opened, out = {}, {}
    for m in client:
        if not isinstance(m, dict):
            continue
        p = m.get('params') if isinstance(m.get('params'), dict) else {}
        td = p.get('textDocument') if isinstance(p.get('textDocument'), dict) else {}
        path = uri_path(td.get('uri'))
        if not path:
            continue
        meth = m.get('method')
        if meth == 'textDocument/didOpen':
            opened[path] = 1
        elif meth == 'textDocument/didClose':
            opened.pop(path, None)
        elif meth == 'textDocument/completion' and 'id' in m:
            out[json.dumps(m['id'])] = (path, tuple(opened))
    return out


def listing_incomplete(listing, doc, opened):
    """The listing against the files it lists (the review's MINOR-R1): the .kl files of the
    document's directory, and the open documents there, less the document itself, by stem.
    None when they agree."""
    d = os.path.dirname(doc)
    try:
        names = os.listdir(d) if d else []
    except OSError:
        return None
    me = os.path.normpath(doc)
    nd = os.path.normpath(d)

    def same(q):
        # (The document under another name: a symlink to it, as the servers' same_file.)
        try:
            return os.path.normpath(q) == me or os.path.samefile(q, doc)
        except OSError:
            return False
    want = set()
    for q in [os.path.join(d, n) for n in names] + [o for o in opened if os.path.normpath(os.path.dirname(os.path.normpath(o))) == nd]:
        q = os.path.normpath(q)
        f = os.path.basename(q)
        if not f.endswith('.kl') or len(f) < 4 or same(q):
            continue
        want.add(f[:-3].encode('utf-8', 'surrogateescape').decode('utf-8', 'replace'))
    got = {str(x.get('label', '')) for x in listing}
    if got == want:
        return None
    miss, extra = sorted(want - got), sorted(got - want)
    return (f'not the .kl files beside the document: {len(miss)} missing {miss[:4]!r}, '
            f'{len(extra)} not there {extra[:4]!r}')


def digest_record(status, msgs, err, tree, rest=b'', odd=(), client=None):
    wants = listing_wants(client) if client else None
    got = [no_modules(m, wants) for m in msgs]
    msgs = [m for m, _ in got]
    bad = [f'listing-bad {i}: {p}' for i, (_, p) in enumerate(got) if p]
    if gold.full():
        # (--against: the messages themselves.)
        out = [f'status {status}'] + ['<| ' + m.decode('utf-8', 'replace') for m in msgs] + bad
        out += text_lines('rest| ', rest) if rest else []
        out += [f'odd| {i} {hd!r}' for i, hd in odd]
        out += text_lines('err| ', err)
        out += ['tree| ' + t for t in tree.split('\n') if t]
        return out
    allm = b'\n'.join(msgs)
    out = [f'status {status}', f'msgs {len(msgs)} {h(allm)}']
    blocks = [h(b'\n'.join(msgs[i:i + BLOCK]), 12) for i in range(0, len(msgs), BLOCK)]
    for i in range(0, len(blocks), PER_LINE):
        out.append(f'blk {i} ' + ' '.join(blocks[i:i + PER_LINE]))
    out += bad
    if rest:
        out.append(f'rest {len(rest)} {h(rest)}')
    if odd:
        out.append(f'odd {len(odd)} {h(repr(odd).encode())}')
    out += err_lines(err)
    tl = tree.split('\n') if tree else []
    out.append(f'tree {len(tl)} {h(tree.encode())}')
    return out


def replay_job(ctx, jd, logf, full=False, own=None):
    """A session log (with `$` placeholders or this checkout's paths) through `lsp --replay`; `own`:
    the server's environment by the `// klc-env:` lines."""
    xdg = os.path.join(jd, 'xdg')
    sh6.fresh(xdg)
    lf = sh6.instantiate(logf, jd, xdg)
    st, out, err = sh6.run([ctx.k, 'lsp', '--replay', lf], jd, env=sh6.env_of(dict(own or {}, XDG_CACHE_HOME=xdg)), timeout=1800, read=sh6.OUT_MAX)
    odd = []
    msgs, rest = sh6.split_frames(out, odd)
    msgs = [ctx.mask(sh6.norm_version(m), jd, xdg) for m in msgs]
    err = ctx.mask(sh6.norm_stderr(err), jd, xdg)
    tree = sh6.tree(xdg)
    rest = ctx.mask(rest, jd, xdg)
    if full:
        lines = [f'status {st}'] + ['<| ' + m.decode('utf-8', 'replace') for m in msgs]
        lines += text_lines('rest| ', rest) if rest else []
        lines += [f'odd| {i} {hd!r}' for i, hd in odd]
        lines += text_lines('err| ', err)
        lines += ['tree| ' + t for t in tree.split('\n') if t]
        return Result(lines, msgs)
    return Result(digest_record(st, msgs, err, tree, rest, odd, client_of(logf, jd)), msgs)


def write_log(jd, name, data):
    f = os.path.join(jd, 'session-' + h(name.encode()) + '.log')
    open(f, 'wb').write(data)
    return f


# ---- the session sets -----------------------------------------------------------------------

# The whole compiler's programs: their sessions analyse all of klk, and klc's replay of the
# generated klk/main.kl session sits at the harness's 4 GiB address-space cap (SH6s-3 found it
# over the cap once edits moved its probe positions, klc 3.75 GB, klk 3.5 GB): a stored answer
# must not depend on a session at the memory cliff, so these are left out (SELF_HOSTING_PLAN §81).
WHOLE_COMPILER = ('klk/main.kl', 'klk/tools.kl')


def gen_programs():
    """sh6.py sessions' programs (the corpus and tests/lsp/sites, under SESSION_MAX; not the
    probes, which are outside the repository, nor WHOLE_COMPILER): (relative path, path)."""
    progs = sorted({p for p, _ in stages.corpus(REPO) + sh6.sh6_programs() if os.path.getsize(p) < sh6.SESSION_MAX})
    return [(os.path.relpath(p, REPO), p) for p in progs if os.path.relpath(p, REPO) not in WHOLE_COMPILER]


def gen_session(p, rel):
    return sh6.gen_program(p, stable(rel))


def compl_sessions(tmp):
    """sh6_compl.py's sets in its stable mode: [(name, log bytes)], written under TMP/compl."""
    out = os.path.join(tmp, 'compl', 'gen')
    os.makedirs(out, exist_ok=True)
    every, seed = 10, 5
    n = sh6_compl.targeted(out, seed)
    n = sh6_compl.unicode_corpus(out, n, every, seed, stable_mode=True)
    n = sh6_compl.unicode_corpus(out, n, every * 4, seed, big=True, stable_mode=True)
    n = sh6_compl.split_sessions(out, n, every // 2, seed, stable_mode=True)
    if not ON_MAC:
        sh6_compl.odd_sessions(out, n, os.path.join(tmp, 'compl', 'files'))
    res = []
    for f in sorted(os.listdir(out)):
        # (The file's number is its place in the run: the name without it is the key.)
        res.append((f[6:-4], open(os.path.join(out, f), 'rb').read()))
    return res


def fault_gen(progs):
    return [x for x in progs if stable(x[0], ' fault') % FAULT_EVERY == 0]


def live_gen(progs):
    return [x for x in progs if stable(x[0], ' live') % LIVE_EVERY == 0]


# ---- the families' jobs ---------------------------------------------------------------------

class Job:
    def __init__(self, family, key, fn, slow=0, src=None):
        self.family, self.key, self.fn, self.slow = family, key, fn, slow
        self.shard = 'lsp-' + family
        # (--explain: the session, as log bytes or groups of messages.)
        self.src = src


def jobs_sessions(ctx):
    out = []
    for f in sorted(x for x in os.listdir(sh6.SESSIONS_DIR) if x.endswith('.log')):
        p = os.path.join(sh6.SESSIONS_DIR, f)
        own = sh6.session_env(p)
        out.append(Job('sessions', 'sessions ' + f, lambda c, jd, p=p, own=own: replay_job(c, jd, p, full=True, own=own), src=lambda p=p: open(p, 'rb').read()))
        if own:
            out.append(Job('sessions', f'sessions {f} without klc-env', lambda c, jd, p=p: replay_job(c, jd, p, full=True), src=lambda p=p: open(p, 'rb').read()))
    return out


def jobs_gen(ctx):
    out = []
    for rel, p in gen_programs():
        own = sh6.file_env(p)
        for with_, env in [('', None)] + ([(' with klc-env', own)] if own else []):
            out.append(Job('gen', 'gen ' + rel + with_, lambda c, jd, p=p, rel=rel, env=env: replay_job(c, jd, write_log(jd, rel, gen_session(p, rel)), own=env),
                           src=lambda p=p, rel=rel: gen_session(p, rel)))
    return out


def jobs_compl(ctx):
    return [Job('compl', 'compl ' + name, lambda c, jd, data=data, name=name: replay_job(c, jd, write_log(jd, name, data)), 1, src=lambda data=data: data)
            for name, data in compl_sessions(ctx.tmp)]


def jobs_columns(ctx):
    return [Job('columns', 'columns ' + name, lambda c, jd, data=data, name=name: replay_job(c, jd, write_log(jd, name, data)), 2, src=lambda data=data: data)
            for name, data in sh6.columns_sessions(stable_every={'fail': 196, 'run': 42})]


def live_result(ctx, jd, r, src=None):
    """sh6.live_one's result as a digest record: the transcript's lines (`== METHOD` before
    each message sent, then what the server sent up to the syncs' answers)."""
    st, tr, ok, err, odd, tree = r
    lines = [ctx.mask(x, jd) for x in tr.split(b'\n')] if tr else []
    rec = digest_record(st, lines, ctx.mask(err, jd), tree, b'', odd, client_of(src, jd))
    rec.insert(1, f'ran-to-end {int(bool(ok))}')
    return Result(rec, lines)


def live_job(ctx, jd, logf, extra):
    return live_result(ctx, jd, sh6.live_one(ctx.k, logf, jd, extra, 'live'), logf)


def jobs_live(ctx):
    out = []
    for rel, p in live_gen(gen_programs()):
        own = sh6.file_env(p)
        for with_, env in [('', {})] + ([(' with klc-env', own)] if own else []):
            out.append(Job('live', 'live gen ' + rel + with_, lambda c, jd, p=p, rel=rel, env=env: live_job(c, jd, write_log(jd, rel, gen_session(p, rel)), env), 1,
                           src=lambda p=p, rel=rel: gen_session(p, rel)))
    for f in sorted(x for x in os.listdir(sh6.SESSIONS_DIR) if x.endswith('.log')):
        p = os.path.join(sh6.SESSIONS_DIR, f)
        out.append(Job('live', 'live sessions ' + f, lambda c, jd, p=p: live_job(c, jd, p, sh6.session_env(p)), src=lambda p=p: open(p, 'rb').read()))
    return out


# -- fault --

def fault_sessions(ctx):
    """[(name, groups, fixture spec list or None)]: the generated sessions (lockstep groups of
    one message each) and the fixtures."""
    out = []
    for rel, p in fault_gen(gen_programs()):
        groups = [[json.loads(b)] for t, b in sh6.read_log(gen_session(p, rel)) if t == '>']
        out.append(('gen ' + rel, groups, None))
    for name, groups in sorted(ctx.fixtures().items()):
        out.append(('fixture ' + name, groups, sh6.FIXTURE_FAULTS.get(name, [])))
    return out


def fires(ctx, logf, tmp, spec):
    st, _, err = sh6.run([ctx.k, 'lsp', '--replay', logf], tmp, env=sh6.env_of({ctx.var: spec}, tmp), timeout=600)
    return ctx.var.encode() in err


def count_of(ctx, logf, tmp, what):
    hi = 1
    while hi <= 4096 and fires(ctx, logf, tmp, f'{what}:{hi}'):
        hi *= 2
    lo = hi // 2
    while hi - lo > 1:
        mid = (lo + hi) // 2
        if fires(ctx, logf, tmp, f'{what}:{mid}'):
            lo = mid
        else:
            hi = mid
    return lo


def keep_fixture_specs(name, extra, count):
    """The hand-written FIXTURE_FAULTS specs that can still fire in a session making COUNT
    analyses; each one dropped (an `analysis:N` past the count) is named on stderr, since it was a
    reproduction of a review's finding (R2's review, MINOR 4)."""
    keep = []
    for x in extra or []:
        if all(int(n) <= count for n in re.findall(r'analysis:(\d+)', x)):
            keep.append(x)
        else:
            print(f'lspgold.py: WARNING: {name}: the hand-written fixture spec `{x}` is DROPPED: the session makes only '
                  f'{count} analyses (a fault form that no longer reaches it; SELF_HOSTING_PLAN §89.3)', file=sys.stderr)
    return keep


def specs_of(ctx, name, groups, extra):
    """sh6.py fault's specs for a session (its `fault_sessions` with lockstep): the fixed
    FAULTS for a generated one, the late, probe and klk specs from the compiler's replay."""
    d = tempfile.mkdtemp(prefix='spec-', dir=ctx.tmp)
    try:
        lf = os.path.join(d, 'groups.log')
        open(lf, 'wb').write(sh6.groups_log(groups, True))
        count = count_of(ctx, lf, d, 'analysis')
        probes = count_of(ctx, lf, d, 'probe')
        extra = keep_fixture_specs(name, extra, count)
        reqs = sh6.req_counts(groups)
        specs = (sh6.FAULTS if name.startswith('gen ') else []) + sh6.late_specs(count, reqs) + sh6.probe_specs(count, probes) + extra + sh6.klk_specs(reqs)
        return list(dict.fromkeys(specs))
    finally:
        shutil.rmtree(d, ignore_errors=True)


def fault_run(ctx, jd, name, groups, spec):
    """A fault session live in lockstep (sh6.live_one), with `spec` under the compiler's
    variable ('' none)."""
    lf = os.path.join(jd, 'groups.log')
    open(lf, 'wb').write(sh6.groups_log(groups, True))
    extra = sh6.hang_env(spec, {ctx.var: spec} if spec else {})
    return sh6.live_one(ctx.k, lf, jd, extra, 'fault')


def fault_job(ctx, jd, name, groups, spec):
    if not spec:
        return live_result(ctx, jd, fault_run(ctx, jd, name, groups, ''), groups)
    if sh6.klk_only(spec) and not sh6.own_record(spec, name):
        r = fault_run(ctx, jd, name, groups, spec)
        fired = b'<panic>' in r[3]
        r = r[:3] + (r[3].replace(b'<panic>\n', b''),) + r[4:]
        res = live_result(ctx, jd, r, groups)
        res.same_as_base = res.lines
        res.lines = ['same-as base'] + ([] if fired else ['not fired'])
        return res
    r = fault_run(ctx, jd, name, groups, spec)
    res = live_result(ctx, jd, r, groups)
    if b'<panic>' not in r[3]:
        res.lines.append('not fired')
    return res


def spec_list(ctx, form, name, compute):
    """A fault or batch session's spec list: stored in tests/expect/lsp-specs.txt (§81.7, the h2prep
    review's NIT-2: not read from the records' keys, so a record taken out of lsp-fault.txt is
    missed, not silently unchecked). A session with none is given one computed with the compiler
    under an update (sh6.py fault's way), written with the records."""
    key = f'{form} {name}'
    if key in ctx.specs:
        return ctx.specs[key]
    if ctx.a.updating and (not ctx.a.match or any(m in f'{key} |' for m in ctx.a.match)) and (
            not ctx.a.update_keys or any(k.startswith(f'{key} | ') for k in ctx.a.update_keys)):
        got = compute()
        with ctx.lock:
            ctx.specs[key] = got
            ctx.new_specs.append(key)
        return got
    return []


def sigstop_job(ctx, jd):
    """C2's SIGSTOP fixture (sh6.py `sigstop_session`, SELF_HOSTING_PLAN §107): a digest record
    of its transcript, with `in-time 1` when the hover was answered within the watchdog's budget
    and 2 s."""
    xdg = os.path.join(jd, 'xdg')
    sh6.fresh(xdg)
    st, tr, err, secs, workers = sh6.sigstop_session(ctx.k, jd, sh6.env_of({'XDG_CACHE_HOME': xdg}))
    msgs = [ctx.mask(x, jd, xdg) for x in tr.split(b'\n')] if tr else []
    rec = digest_record(st, msgs, ctx.mask(err, jd, xdg), '')
    if not gold.full():
        rec = rec[:-1]  # (no tree)
    rec.insert(1, f'in-time {int(secs is not None and secs <= float(sh6.HANG_BUDGET) + 2)}')
    rec.insert(2, f'workers {workers}')
    return Result(rec, msgs)


def stale_job(ctx, jd, spec, variant='plain'):
    """R5's fixture (sh6.py `stale_session`, SELF_HOSTING_PLAN §130, §134), in `variant`
    (sh6.py `stale_groups`): a digest record of the live transcript under `spec` (`stale:N:K`,
    abandoned in the analysis at its cancel point K; `stale_start:N`, before it), in which the
    module's v2 is never published; `abandoned N`, the abandons stderr says
    (KLK_LSP_STATS); and two checks against the base (the same session with nothing abandoned:
    live in lockstep, and `--replay` of its groups), live and through `--replay` under `spec`:
    each must be its base with publishDiagnostics notifications taken out and nothing else
    changed, every document's last publish the same (sh6.py `only_publishes_dropped`), so the
    later publish is right and no request's answer changed."""
    xdg = os.path.join(jd, 'xdg')

    def env():
        sh6.fresh(xdg)
        return sh6.env_of({'XDG_CACHE_HOME': xdg})

    def mask(ms):
        return [ctx.mask(sh6.norm_version(x), jd, xdg) for x in ms]
    bst, btr, _ = sh6.stale_session(ctx.k, jd, env(), '', variant)
    rbst, rbase, _ = sh6.stale_replay(ctx.k, jd, env(), '', variant)
    rst, rgot, _ = sh6.stale_replay(ctx.k, jd, env(), spec, variant)
    st, tr, err = sh6.stale_session(ctx.k, jd, env(), spec, variant)
    msgs = mask(tr.split(b'\n')) if tr else []
    err = ctx.mask(err, jd, xdg)

    def verdict(base, got):
        why, n = sh6.only_publishes_dropped(base, got)
        return why or f'the base but {n} publishes dropped'
    rec = digest_record(st, msgs, err, '')
    if not gold.full():
        rec = rec[:-1]  # (no tree)
    rec.insert(1, f'abandoned {err.count(b"klc lsp: abandoned")}')
    live = verdict(mask(btr.split(b'\n')) if btr else [], msgs)
    rec.insert(2, f'live: {live} (base status {bst})')
    rec.insert(3, f'replay: {verdict(mask(rbase), mask(rgot))} (status {rst}, base status {rbst})')
    return Result(rec, msgs)


def jobs_fault(ctx):
    out = [Job('fault', 'fault watchdog sigstop', sigstop_job, 1)]
    for variant, spec in sh6.STALE_SPECS:
        name = 'fault news' if variant == 'plain' else f'fault news {variant}'
        out.append(Job('fault', f'{name} | {spec}', lambda c, jd, spec=spec, variant=variant: stale_job(c, jd, spec, variant), 1))
    for name, groups, extra in fault_sessions(ctx):
        have = spec_list(ctx, 'fault', name, lambda name=name, groups=groups, extra=extra: specs_of(ctx, name, groups, extra))
        out.append(Job('fault', f'fault {name} | base', lambda c, jd, name=name, groups=groups: fault_job(c, jd, name, groups, ''), 1, src=lambda g=groups: g))
        for spec in have:
            out.append(Job('fault', f'fault {name} | {spec}', lambda c, jd, name=name, groups=groups, spec=spec: fault_job(c, jd, name, groups, spec), 1,
                           src=lambda g=groups: g))
    return out


# -- batch --

# The committed sessions run in the batch form too, in their logged batches (§87.6, the A1
# review's MINOR 1: the live form is lockstep, so only a batch stores the live worker's cancels).
BATCH_LOGS = ['cancel_answered.log', 'cancel_in_batch.log']


def logged_groups(data):
    """A session log's client messages grouped as it logged its batches (each group ends at a `p`
    event, as `--replay` groups them)."""
    groups, cur = [], []
    for t, b in sh6.read_log(data):
        if t == '>':
            cur.append(json.loads(b))
        elif t == 'p' and cur:
            groups.append(cur)
            cur = []
    if cur:
        groups.append(cur)
    return groups


def batch_sessions(ctx):
    """[(name, groups, fixture specs or None)]: sh6.py batch's sessions, regrouped (the
    fixtures `batch` and `cancel` as they are), and BATCH_LOGS in their logged batches."""
    out = []
    for f in BATCH_LOGS:
        with open(os.path.join(sh6.SESSIONS_DIR, f), 'rb') as fh:
            out.append(('session ' + f, logged_groups(fh.read()), None))
    progs = [x for x in gen_programs() if stable(x[0], ' batch') % BATCH_EVERY == 0]
    for rel, p in progs:
        groups = [[json.loads(b)] for t, b in sh6.read_log(gen_session(p, rel)) if t == '>']
        out.append(('gen ' + rel, sh6.regroup(groups), None))
    for name, groups in sorted(ctx.fixtures().items()):
        out.append(('fixture ' + name, groups if name in ('batch', 'cancel') else sh6.regroup(groups), sh6.FIXTURE_FAULTS.get(name, [])))
    return out


def batch_specs(ctx, name, groups, extra):
    """sh6.py batch's specs (`fault_sessions` without lockstep): late, probe and klk specs (the
    probes' owners came from the Rust klc's KLC_LSP_LOG; a new session's specs are computed
    without them)."""
    d = tempfile.mkdtemp(prefix='bspec-', dir=ctx.tmp)
    try:
        lf = os.path.join(d, 'groups.log')
        open(lf, 'wb').write(sh6.groups_log(groups, False))
        count = count_of(ctx, lf, d, 'analysis')
        probes = count_of(ctx, lf, d, 'probe')
        extra = keep_fixture_specs(name, extra, count)
        reqs = sh6.req_counts(groups)
        return list(dict.fromkeys(sh6.late_specs(count, reqs) + sh6.probe_specs(count, probes, None) + extra + sh6.klk_specs(reqs)))
    finally:
        shutil.rmtree(d, ignore_errors=True)


def batch_job(ctx, jd, groups, spec, name=None):
    """The live server, each group written at once (sh6.py `live_groups`); most records were the
    Rust klc's replay of the groups (a publish after each), the family's docstring says which
    were stored with klk."""
    xdg = os.path.join(jd, 'xdg')
    sh6.fresh(xdg)
    e = {'XDG_CACHE_HOME': xdg}
    if spec:
        e[ctx.var] = spec
    e = sh6.hang_env(spec, e)
    lost = bool(spec) and sh6.own_record(spec, name)
    own = bool(spec) and sh6.klk_only(spec) and not lost
    st, tr, err = sh6.live_groups(ctx.k, groups, jd, sh6.env_of(e))
    panics = err.count(b'<panic>')
    fired = panics > 0
    mixed = bool(spec) and not own and not lost and any(sh6.KLK_ONLY.match(x) for x in spec.split(','))
    if own or mixed:
        err = err.replace(b'<panic>\n', b'')
    if mixed:
        # (The Rust klc ignored the klk-only part, and the record is its: klk reports one more
        # panic for each that fires.)
        panics -= sum(1 for x in spec.split(',') if sh6.KLK_ONLY.match(x))
    msgs = [ctx.mask(x, jd, xdg) for x in tr.split(b'\n')] if tr else []
    rec = digest_record(st, msgs, ctx.mask(err, jd, xdg), '', client=client_of(groups, jd))
    if not gold.full():
        rec = rec[:-1]  # (no tree)
    if mixed:
        rec.append(f'panics {panics}')
    res = Result(rec, msgs)
    if own:
        res.same_as_base = rec
        res.lines = ['same-as base'] + ([] if fired else ['not fired'])
    elif spec and not fired:
        res.lines.append('not fired')
    return res


def jobs_batch(ctx):
    out = []
    for name, groups, extra in batch_sessions(ctx):
        have = spec_list(ctx, 'batch', name, lambda name=name, groups=groups, extra=extra: batch_specs(ctx, name, groups, extra))
        for spec in [''] + have:
            out.append(Job('batch', f'batch {name} | {spec or "base"}', lambda c, jd, groups=groups, spec=spec, name=name: batch_job(c, jd, groups, spec, name), 1,
                           src=lambda g=groups: g))
    return out


# -- multidoc --

def multidoc_sessions():
    """[(name, groups)]: sh6.py's multidoc sessions, the corpus's (its programs under tests/ with
    modules beside them) and the stand-ins'."""
    return sh6.md_sessions(gen_programs())


def groups_env(groups):
    """`sh6.klc_env` of the documents the messages open."""
    out = {}
    for m in (m for g in groups for m in g if isinstance(m, dict) and m.get('method') == 'textDocument/didOpen'):
        out.update(sh6.klc_env(m['params']['textDocument']['text']))
    return out


def multidoc_job(ctx, jd, groups, spec='', own=None):
    """A multidoc session (R2, SELF_HOSTING_PLAN §89) through the live server, each group one
    batch (sh6.py `live_groups`; its disk changes made between them), in the job's own directory
    (`$JOB/md`), with the fault spec `spec` if any (sh6.py MD_FAULTS: C3's review, MINOR-1): a
    digest record (stderr's panics in it)."""
    root = os.path.join(jd, 'md')
    os.makedirs(root, exist_ok=True)
    g = sh6.md_resolve(groups, root)
    xdg = os.path.join(jd, 'xdg')
    sh6.fresh(xdg)
    e = dict(own or {}, XDG_CACHE_HOME=xdg)
    if spec:
        e[ctx.var] = spec
    st, tr, err = sh6.live_groups(ctx.k, g, jd, sh6.env_of(e))
    msgs = [ctx.mask(x, jd, xdg) for x in tr.split(b'\n')] if tr else []
    rec = digest_record(st, msgs, ctx.mask(err, jd, xdg), '', client=client_of(g, jd))
    if not gold.full():
        rec = rec[:-1]  # (no tree)
    return Result(rec, msgs)


def jobs_multidoc(ctx):
    """Each session as its groups; one with fault specs (sh6.py MD_FAULTS) also in lockstep
    (`NAME lockstep`), and each spec in both forms (`NAME | SPEC`, `NAME lockstep | SPEC`)."""
    out = []
    for name, groups in multidoc_sessions():
        out.append(Job('multidoc', 'multidoc ' + name, lambda c, jd, groups=groups: multidoc_job(c, jd, groups), 1, src=lambda g=groups: g))
        own = groups_env(groups)
        if own:
            out.append(Job('multidoc', f'multidoc {name} with klc-env', lambda c, jd, groups=groups, own=own: multidoc_job(c, jd, groups, own=own), 1, src=lambda g=groups: g))
        if name not in sh6.MD_FAULTS:
            continue
        lock = sh6.md_lockstep(groups)
        out.append(Job('multidoc', f'multidoc {name} lockstep', lambda c, jd, groups=lock: multidoc_job(c, jd, groups), 1, src=lambda g=lock: g))
        for spec in sh6.MD_FAULTS[name]:
            for form, gs in (('', groups), (' lockstep', lock)):
                out.append(Job('multidoc', f'multidoc {name}{form} | {spec}', lambda c, jd, groups=gs, spec=spec: multidoc_job(c, jd, groups, spec), 1,
                               src=lambda g=gs: g))
    return out


# -- stress --

def stress(k, tmp, close_after):
    """sh6.py's stress with a fixed document URI (the bytes read don't depend on the run's
    directory): the status and the bytes read."""
    env = sh6.env_of(None, tmp)
    close_after = min(close_after, sh6.LIVE_MAX)
    deadline = time.time() + sh6.LIVE_DEADLINE
    p = subprocess.Popen([k, 'lsp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=tmp, env=env,
                         preexec_fn=sh6.limit_out, start_new_session=True)
    big = sh6.big_program(30000, 1)
    uri = 'file:///kl-nowhere/big.kl'
    msgs = [{'jsonrpc': '2.0', 'id': 1, 'method': 'initialize', 'params': {'capabilities': {}}},
            {'jsonrpc': '2.0', 'method': 'initialized', 'params': {}},
            {'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': uri, 'languageId': 'kl', 'version': 1, 'text': big[:len(big) // 2]}}},
            {'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': uri + '2', 'languageId': 'kl', 'version': 1, 'text': big}}},
            {'jsonrpc': '2.0', 'id': 2, 'method': 'textDocument/documentSymbol', 'params': {'textDocument': {'uri': uri}}}]
    got = bytearray()

    def reader():
        fd = p.stdout.fileno()
        while len(got) < close_after:
            r, _, _ = select.select([fd], [], [], max(0, min(600, deadline - time.time())))
            if not r:
                break
            c = os.read(fd, min(1 << 16, close_after - len(got)))
            if not c:
                break
            got.extend(c)
        p.stdout.close()
    t = threading.Thread(target=reader, daemon=True)
    t.start()
    os.set_blocking(p.stdin.fileno(), False)
    sh6.write_all(p.stdin.fileno(), b''.join(sh6.frame(json.dumps(m).encode()) for m in msgs), deadline)
    # (A client that reads everything ends the input once it has the outline and both documents'
    # diagnostics: if it ended it at once, whether the second document is analysed before the end is
    # seen depended on the machine's load, SELF_HOSTING_PLAN §171.)
    while close_after == sh6.LIVE_MAX and t.is_alive() and time.time() < deadline and p.poll() is None:
        if all(x in got for x in [b'"jsonrpc":"2.0","id":2,'] + [b'"method":"textDocument/publishDiagnostics","params":{"uri":"%s"' % u.encode() for u in (uri, uri + '2')]):
            break
        time.sleep(0.05)
    try:
        p.stdin.close()
    except OSError:
        pass
    t.join(max(1, deadline - time.time()))
    try:
        st = p.wait(max(1, deadline - time.time()))
    except subprocess.TimeoutExpired:
        st = 'timeout'
    try:
        os.killpg(p.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass
    if st == 'timeout':
        p.wait()
    return st, sh6.norm_version(bytes(got))


# RN (SELF_HOSTING_PLAN §132): the supervisor's robustness, each a live server driven here.

class LiveServer:
    """A `klc lsp` with readers of its stdout (frames, parsed) and stderr (bytes), for the RN
    fixtures."""

    def __init__(self, k, tmp, extra=None):
        self.p = subprocess.Popen([k, 'lsp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=tmp,
                                  env=sh6.env_of(extra, tmp), preexec_fn=sh6.limit_out, start_new_session=True)
        self.msgs, self.err, self.lock, self.reading = [], bytearray(), threading.Lock(), threading.Event()
        self.reading.set()
        self.nid = 0
        # (int15, SELF_HOSTING_PLAN §136: `close` joins the readers, so that the record has the
        # server's last stderr lines however late the reader runs under load.)
        self.readers = [threading.Thread(target=self._out, daemon=True), threading.Thread(target=self._err, daemon=True)]
        for t in self.readers:
            t.start()

    def _out(self):
        buf = b''
        fd = self.p.stdout.fileno()
        while True:
            self.reading.wait()
            c = os.read(fd, 1 << 16)
            if not c:
                return
            buf += c
            while True:
                i = buf.find(b'\r\n\r\n')
                if i < 0:
                    break
                n = int(re.search(rb'Content-Length: *(\d+)', buf[:i]).group(1))
                if len(buf) < i + 4 + n:
                    break
                with self.lock:
                    self.msgs.append(json.loads(buf[i + 4:i + 4 + n]))
                buf = buf[i + 4 + n:]

    def _err(self):
        while True:
            c = os.read(self.p.stderr.fileno(), 1 << 16)
            if not c:
                return
            with self.lock:
                self.err.extend(c)

    def send(self, *objs):
        try:
            self.p.stdin.write(b''.join(sh6.frame(json.dumps(o).encode()) for o in objs))
            self.p.stdin.flush()
        except OSError:
            pass  # (the server ended: the record says so, `alive 0`)

    def req(self, method, params):
        self.nid += 1
        return {'jsonrpc': '2.0', 'id': self.nid, 'method': method, 'params': params}

    def wait(self, pred, secs=120):
        end = time.time() + secs
        while time.time() < end:
            gone = self.p.poll() is not None
            with self.lock:
                for m in self.msgs:
                    if pred(m):
                        return m
            if gone:
                return None
            time.sleep(0.02)
        return None

    def wait_err(self, text, secs=120):
        end = time.time() + secs
        while time.time() < end:
            with self.lock:
                if text in self.err:
                    return True
            time.sleep(0.02)
        return False

    def procs(self):
        """The server's processes: [(pid, command line)], the supervisor's tree."""
        out, todo = [], [self.p.pid]
        while todo:
            pid = todo.pop()
            cl = cmdline_of(pid)
            if cl is None:
                continue
            out.append((pid, cl))
            todo += children_of(pid)
        return out

    def worker(self):
        return next((pid for pid, cl in self.procs() if '--worker' in cl), None)

    def supervisor(self):
        return next((pid for pid, cl in self.procs() if ' lsp' in cl and '--worker' not in cl and 'klc-tools' in cl), None)

    def close(self):
        try:
            self.p.stdin.close()
        except OSError:
            pass
        try:
            st = self.p.wait(30)
        except subprocess.TimeoutExpired:
            st = 'timeout'
        try:
            os.killpg(self.p.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass
        self.p.wait()
        self.reading.set()
        for t in self.readers:
            t.join(30)
        return st

    def init(self):
        self.send(self.req('initialize', {'capabilities': {}}), {'jsonrpc': '2.0', 'method': 'initialized', 'params': {}})
        self.wait(lambda m: m.get('id') == 1)

    def lsp_lines(self):
        """stderr's `klc lsp:` lines (the supervisor's log), in order."""
        with self.lock:
            return [x for x in self.err.decode('utf-8', 'replace').split('\n') if x.startswith('klc lsp:')]


def vm_hwm(pid):
    """A process's peak resident memory (kB), or None."""
    try:
        for ln in open(f'/proc/{pid}/status'):
            if ln.startswith('VmHWM:'):
                return int(ln.split()[1])
    except OSError:
        pass
    return None


def wchan_write(pid):
    """Is a thread of the process blocked writing to a pipe (its /proc wchan `pipe_write`,
    `anon_pipe_write`)? (klk runs on a thread of its own, KF9.)"""
    try:
        for t in os.listdir(f'/proc/{pid}/task'):
            try:
                if open(f'/proc/{pid}/task/{t}/wchan').read().endswith('pipe_write'):
                    return True
            except OSError:
                pass
    except OSError:
        pass
    return False


RN_DOC_URI = 'file:///kl-nowhere/rn.kl'


def unread_job(c, jd):
    """RN: the client sends 300 outline requests of a document of 1,000 items and reads nothing for
    6 s, then reads: every request is answered, in order, and the supervisor's peak memory stays
    under 40 MB while the client doesn't read (`held 1`; the worker's output isn't read past 4 MiB
    waiting, super.kl `held`). Before RN it buffered every answer: about 75 MB here."""
    text = ''.join(f'/// doc {i}\nfn function_number_{i}(a: i64) -> i64 {{ a + {i} }}\n' for i in range(1000)) + 'fn main() {}\n'
    s = LiveServer(c.k, jd)
    try:
        s.init()
        s.send({'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': RN_DOC_URI, 'languageId': 'kl', 'version': 1, 'text': text}}})
        s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics')
        sup = s.supervisor()
        s.reading.clear()
        time.sleep(0.5)
        ids = []
        for _ in range(300):
            r = s.req('textDocument/documentSymbol', {'textDocument': {'uri': RN_DOC_URI}})
            ids.append(r['id'])
            s.send(r)
        # (The RN review's m3: the check sees the backpressure itself, the worker blocked in its
        # write to the supervisor, which reads no more past OUT_HIGH; waited for, up to 120 s, since
        # a loaded machine is slow to make 4 MiB of answers. A supervisor that buffered without
        # bound would read every answer: the worker would never block, and `blocked 0`.)
        w = s.worker()
        blocked = False
        end = time.time() + 120
        while w and time.time() < end and not blocked:
            blocked = wchan_write(w)
            time.sleep(0.1)
        time.sleep(1)
        peak = vm_hwm(sup) if sup else None
        s.reading.set()
        last = s.wait(lambda m: m.get('id') == ids[-1], 300)
        with s.lock:
            got = [m['id'] for m in s.msgs if m.get('id') in set(ids) and isinstance(m.get('result'), list) and len(m['result']) == 1001]
    finally:
        st = s.close()
    return Result([f'status {st}', f'answers {len(got)} of {len(ids)}, in order {int(got == ids)}', f'worker blocked in its write {int(blocked)}',
                   f'held {int(peak is not None and peak < 40 * 1024)}' + ('' if last else ' (no last answer)')])


def killed_job(c, jd, where):
    """RN: the worker killed from outside (by this harness, as the kernel's out-of-memory killer
    or a person would), and what the client and the log are told (super.kl `outside`):
    - `analysis`: SIGKILL while it analyses the document for its publish (held there by the fault
      `hang:1`): the document's analysis fails at that text, saying so, and a hover after it is
      answered from it;
    - `request`: SIGTERM while it answers a hover (held by `hang:textDocument/hover`): the hover is
      answered -32803 saying so;
    - `idle`: SIGKILL between messages, seven times in a minute, a hover after each: each is
      answered, and the server goes on (before RN, six such deaths ended it as an internal error);
      the client is told once, at the third (the RN review's m1);
    - `fast` (the RN review's m1): SIGKILL of each new worker as soon as it starts, nothing open:
      the server ends at the 31st kill in a minute (`OUTSIDE_LIMIT`), saying so, the client told
      once at the third (before the fix only the 1000-a-minute backstop ended it).
    And `cancel` (super.kl `cancel_running`): a rename held as it starts (`hang:textDocument/rename`),
    then its `$/cancelRequest`: the supervisor stops the worker and answers RequestCancelled, and
    a hover after it is answered (before RN the cancel waited for the rename's end).
    The record holds the client's messages (positions and text as sent) and the log's lines."""
    text = 'fn main() {\n    let x = 1;\n    print(x, "\\n");\n}\n'
    spec = {'analysis': 'hang:1', 'request': 'hang:textDocument/hover:1', 'idle': '', 'fast': '', 'cancel': 'hang:textDocument/rename:1'}[where]
    s = LiveServer(c.k, jd, {'KLK_LSP_FAULT': spec} if spec else None)
    hover = {'textDocument': {'uri': RN_DOC_URI}, 'position': {'line': 2, 'character': 10}}
    out = []
    try:
        s.init()
        if where != 'fast':
            s.send({'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': RN_DOC_URI, 'languageId': 'kl', 'version': 1, 'text': text}}})
        if where == 'analysis':
            ok = s.wait_err(b'KLK_LSP_FAULT: hang 1')
            w = s.worker()
            if ok and w:
                os.kill(w, signal.SIGKILL)
            s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics')
            r = s.req('textDocument/hover', hover)
            s.send(r)
            s.wait(lambda m: m.get('id') == r['id'])
        elif where == 'request':
            s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics')
            r = s.req('textDocument/hover', hover)
            s.send(r)
            ok = s.wait_err(b'KLK_LSP_FAULT: hang')
            w = s.worker()
            if ok and w:
                os.kill(w, signal.SIGTERM)
            s.wait(lambda m: m.get('id') == r['id'])
        elif where == 'cancel':
            s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics')
            r = s.req('textDocument/rename', dict(hover, newName='y'))
            s.send(r)
            if s.wait_err(b'KLK_LSP_FAULT: hang'):
                s.send({'jsonrpc': '2.0', 'method': '$/cancelRequest', 'params': {'id': r['id']}})
            s.wait(lambda m: m.get('id') == r['id'])
            r = s.req('textDocument/hover', hover)
            s.send(r)
            s.wait(lambda m: m.get('id') == r['id'])
        elif where == 'fast':
            # (The RN review's m1: each new worker killed as it starts, with no document open: the
            # server ends at the 31st kill in a minute, its client told once at the 3rd.)
            end, old = time.time() + 120, None
            while time.time() < end and s.p.poll() is None:
                w = s.worker()
                if w and w != old:
                    try:
                        os.kill(w, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    old = w
                time.sleep(0.01)
            try:
                s.p.wait(30)
            except subprocess.TimeoutExpired:
                pass
        else:
            s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics')
            for _ in range(7):
                time.sleep(0.3)
                w = s.worker()
                if w:
                    os.kill(w, signal.SIGKILL)
                r = s.req('textDocument/hover', hover)
                s.send(r)
                s.wait(lambda m: m.get('id') == r['id'])
        with s.lock:
            msgs = list(s.msgs)
        out.append(f'alive {int(s.p.poll() is None)}')
    finally:
        st = s.close()
    lines = [f'status {st}'] + out
    for m in msgs:
        if m.get('id') == 1:
            continue
        lines.append('<| ' + json.dumps(m, separators=(',', ':'), ensure_ascii=False))
    err = s.lsp_lines()
    if where in ('idle', 'fast'):
        # (Where each kill landed is the machine's timing: counted, not listed.)
        killed = sum(1 for x in err if x.startswith('klc lsp: its worker was killed by signal 9 '))
        return Result(lines + [f'killed {killed}'] + ['err| ' + x for x in err if 'was killed by signal' not in x])
    return Result(lines + ['err| ' + x for x in err])


RN_M = 'pub fn f() -> i64 {\n    1\n}\n'
RN_P = 'use m;\n\nfn main() {\n    print(m.f(), "\\n");\n}\n'


def cancel_job(c, jd, where):
    """The RN review's m2 and m3 (SELF_HOSTING_PLAN §132.7): a rename's cancel in the supervisor's
    other branches, each placed by a fault spec, with the module m.kl and its program p.kl open in
    the job's directory:
    - `in analysis`: a didChange of p.kl and the rename of `m.f` from m.kl in one batch, the
      analysis the rename makes of p.kl (for m.kl's view) held (`hang:3`), then the rename's
      cancel: RequestCancelled, the stop told, and the session as it would be with no cancel (an
      outline, a hover and a second rename of m.kl, p.kl's last diagnostics: its new text's);
    - `late notification`: the rename and a didChange of p.kl in one batch; `cancel-late` places
      the cancel's kill after the worker has answered the rename and gone on to the didChange
      (held there, `hang:textDocument/didChange:1`), and the didChange's next delivery dies too
      (`notify:textDocument/didChange:2`). The late kill isn't the didChange's death (m2 (a)): it
      is given again with its tries unchanged, so the second death gives it a third delivery, not
      the lost path (no showMessage), and p.kl's diagnostics are its new text's;
    - `late request`: the same with the didChange and then a hover of p.kl after the rename, the
      kill placed in the analysis the hover makes (`hang:3`; a hang in the hover itself would
      come again, as a request given again is counted once): the worker had gone on to another
      request, which is given again and answered from p.kl's new text;
    - `news` (int15, SELF_HOSTING_PLAN §136): as `in analysis`, with a didOpen of q.kl (a second
      program of m, with an error) before the rename in its batch, and the cancel sent with a
      didChange of q.kl (v2) in one write. q.kl has no analysis yet (not in the
      supervisor's `cached`), so the next worker's publish of the batch given again makes it:
      R5's news of the waiting v2, told to the stopped worker, is told to the next one too
      (super.kl `restore_batch`), so that analysis is abandoned (the abandon on stderr,
      KLK_LSP_STATS) and q.kl's v1 is never published; its diagnostics are v2's. (A document
      with an analysis is made again by the restore itself, which R5 never abandons.)
    The record holds the client's messages (the job's directory `$JOB`), the log's lines and the
    faults that fired, in order (the workers' `KLK_LSP_FAULT:` lines)."""
    mp, pp = os.path.join(jd, 'm.kl'), os.path.join(jd, 'p.kl')
    for path, text in ((mp, RN_M), (pp, RN_P)):
        with open(path, 'w') as f:
            f.write(text)
    mu, pu = 'file://' + mp, 'file://' + pp
    p2 = RN_P.replace('fn main() {', 'fn extra() -> i64 {\n    m.f() + nope\n}\n\nfn main() {')
    qp = os.path.join(jd, 'q.kl')
    q1 = 'use m;\n\nfn main() {\n    print(m.f() + nope, "\\n");\n}\n'
    q2 = q1.replace('+ nope', '+ nope + nada')
    if where == 'news':
        with open(qp, 'w') as f:
            f.write(q1)
    qu = 'file://' + qp
    spec = {'in analysis': 'hang:3', 'news': 'hang:3', 'late notification': 'cancel-late,hang:textDocument/didChange:1,notify:textDocument/didChange:2',
            'late request': 'cancel-late,hang:3'}[where]
    s = LiveServer(c.k, jd, dict({'KLK_LSP_FAULT': spec}, **({'KLK_LSP_STATS': '1'} if where == 'news' else {})))
    out = []
    at_f = {'textDocument': {'uri': mu}, 'position': {'line': 0, 'character': 7}}
    change = {'jsonrpc': '2.0', 'method': 'textDocument/didChange', 'params': {'textDocument': {'uri': pu, 'version': 2}, 'contentChanges': [{'text': p2}]}}
    try:
        s.init()
        s.send({'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': mu, 'languageId': 'kl', 'version': 1, 'text': RN_M}}})
        s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics' and m['params']['uri'] == mu)
        s.send({'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': pu, 'languageId': 'kl', 'version': 1, 'text': RN_P}}})
        s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics' and m['params']['uri'] == pu)
        r = s.req('textDocument/rename', dict(at_f, newName='g'))
        if where == 'in analysis':
            s.send(change, r)
            if s.wait_err(b'KLK_LSP_FAULT: hang 3'):
                s.send({'jsonrpc': '2.0', 'method': '$/cancelRequest', 'params': {'id': r['id']}})
            s.wait(lambda m: m.get('id') == r['id'])
        elif where == 'news':
            s.send(change, {'jsonrpc': '2.0', 'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': qu, 'languageId': 'kl', 'version': 1, 'text': q1}}}, r)
            if s.wait_err(b'KLK_LSP_FAULT: hang 3'):
                qchange = {'jsonrpc': '2.0', 'method': 'textDocument/didChange', 'params': {'textDocument': {'uri': qu, 'version': 2}, 'contentChanges': [{'text': q2}]}}
                s.send({'jsonrpc': '2.0', 'method': '$/cancelRequest', 'params': {'id': r['id']}}, qchange)
            s.wait(lambda m: m.get('id') == r['id'])
            s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics' and m['params']['uri'] == qu and m['params'].get('version') == 2, 30)
        else:
            later = [change] if where == 'late notification' else [change, s.req('textDocument/hover', {'textDocument': {'uri': pu}, 'position': {'line': 7, 'character': 12}})]
            s.send(r, *later)
            s.wait(lambda m: m.get('id') == r['id'])
            if s.wait_err(b'KLK_LSP_FAULT: hang'):
                s.send({'jsonrpc': '2.0', 'method': '$/cancelRequest', 'params': {'id': r['id']}})
            s.wait_err(b'to cancel')
            if where == 'late request':
                s.wait(lambda m: m.get('id') == later[1]['id'])
        # The session after it: as with no cancel.
        for q in () if where == 'news' else (s.req('textDocument/documentSymbol', {'textDocument': {'uri': mu}}), s.req('textDocument/hover', dict(at_f)),
                  s.req('textDocument/rename', dict(at_f, newName='h'))):
            s.send(q)
            s.wait(lambda m, q=q: m.get('id') == q['id'])
        if where != 'news':
            s.wait(lambda m: m.get('method') == 'textDocument/publishDiagnostics' and m['params']['uri'] == pu and m['params'].get('version') == 2, 30)
        with s.lock:
            msgs = list(s.msgs)
        out.append(f'alive {int(s.p.poll() is None)}')
    finally:
        st = s.close()
    lines = [f'status {st}'] + out
    for m in msgs:
        if m.get('id') == 1:
            continue
        lines.append('<| ' + json.dumps(m, separators=(',', ':'), ensure_ascii=False).replace(jd, '$JOB'))
    with s.lock:
        fired = [x for x in s.err.decode('utf-8', 'replace').split('\n') if x.startswith('KLK_LSP_FAULT:')]
    return Result(lines + ['err| ' + x.replace(jd, '$JOB') for x in s.lsp_lines()] + ['fault| ' + x for x in fired])


def jobs_stress(ctx):
    def one(c, jd, n):
        st, got = stress(c.k, jd, n)
        if gold.full():
            return Result([f'status {st}'] + text_lines('read| ', got))
        if n == sh6.LIVE_MAX:
            # (The messages, each once and sorted: how many of them the server takes in one batch
            # decides their order, and whether the first document is published again.)
            return Result([f'status {st}'] + sorted({f'msg {len(m)} {h(m)}' for m in re.split(rb'Content-Length: \d+\r\n\r\n', got) if m}))
        return Result([f'status {st}', f'read {len(got)} {h(got)}'])
    return ([Job('stress', f'stress close after {n} bytes', lambda c, jd, n=n: one(c, jd, n), 3) for n in (100, 300000, sh6.LIVE_MAX)]
            + [Job('stress', 'stress unread answers', unread_job, 3)]
            + [Job('stress', f'stress worker killed {w}', lambda c, jd, w=w: killed_job(c, jd, w), 1) for w in ('analysis', 'request', 'idle', 'fast')]
            + [Job('stress', 'stress rename cancelled', lambda c, jd: killed_job(c, jd, 'cancel'), 1)]
            + [Job('stress', f'stress rename cancelled {w}', lambda c, jd, w=w: cancel_job(c, jd, w), 1) for w in ('in analysis', 'late notification', 'late request', 'news')])


# The records whose jobs a Mac hasn't, and why (they aren't stale there).
CLASH = "its files Board.kl and board.kl are one file on APFS (tests/macos-skip.txt)"
NOT_ON_A_MAC = {
    'compl odd_names': "file names that aren't UTF-8, which APFS refuses",
    'gen tests/fail/modules_clash/main.kl': CLASH,
    'multidoc corpus tests/fail/modules_clash/main.kl modules-first': CLASH,
    'multidoc corpus tests/fail/modules_clash/main.kl program-first': CLASH,
    'stress unread answers': "it sees the worker blocked, and the supervisor's peak memory, in Linux's /proc",
}

JOBS = {'sessions': jobs_sessions, 'gen': jobs_gen, 'compl': jobs_compl, 'columns': jobs_columns, 'live': jobs_live, 'fault': jobs_fault, 'batch': jobs_batch, 'stress': jobs_stress, 'multidoc': jobs_multidoc}


# ---- the stored records (expect.py's form) ----------------------------------------------------

def shard_path(shard):
    return os.path.join(EXPECT, shard + '.txt')


def read_shard(shard):
    out, cur = {}, None
    p = shard_path(shard)
    if not os.path.exists(p):
        return out
    for ln in open(p, encoding='utf-8').read().split('\n'):
        if ln.startswith('== '):
            cur = ln[3:]
            if cur in out:
                raise SystemExit(f'lspgold.py: {p}: the key `{cur}` twice')
            out[cur] = []
        elif ln and cur is not None and not ln.startswith('#'):
            out[cur].append(ln)
    return out


HEAD = '''# Expected results ({shard}): klk/tools/lspgold.py writes this file (--update) and checks it;
# its docstring and SELF_HOSTING_PLAN.md §81 say what each record holds.
'''


SPECS_HEAD = '''# The fault and batch sessions' spec lists (lsp-specs): klk/tools/lspgold.py writes this file (an update
# of a session that has none computes it with the compiler, as sh6.py fault does) and reads it; each
# spec is a record of lsp-fault.txt or lsp-batch.txt (`SESSION | SPEC`), besides `| base`.
'''


def write_shard(shard, recs):
    os.makedirs(EXPECT, exist_ok=True)
    with open(shard_path(shard), 'w', encoding='utf-8') as f:
        f.write(SPECS_HEAD if shard == 'lsp-specs' else HEAD.format(shard=shard))
        for k in sorted(recs):
            f.write(f'\n== {k}\n')
            for ln in recs[k]:
                f.write(ln + '\n')


def udiff(a, b, n):
    d = gold.intraline(list(difflib.unified_diff(a, b, 'stored', 'now', lineterm='', n=1)))
    return '\n'.join('  ' + x for x in d[:n])


def first_block(old, new_lines, msgs):
    """The new messages of the first digest block that differs (old and new records' blk lines)."""
    ob = [x for ln in old if ln.startswith('blk ') for x in ln.split()[2:]]
    nb = [x for ln in new_lines if ln.startswith('blk ') for x in ln.split()[2:]]
    for i in range(max(len(ob), len(nb))):
        if i >= len(ob) or i >= len(nb) or ob[i] != nb[i]:
            ms = msgs[i * BLOCK:(i + 1) * BLOCK]
            return f'  the messages {i * BLOCK}..{i * BLOCK + len(ms) - 1} now:\n' + '\n'.join('    ' + m.decode('utf-8', 'replace')[:400] for m in ms)
    return ''


# ---- --explain (SELF_HOSTING_PLAN §87, the post-h2 design's 1.4) ----------------------------------

# A fault spec's kinds of death point.
DEATHS = ['request', 'write', 'analysis', 'probe', 'answered', 'published', 'restore', 'crash', 'notify', 'hang']


def spec_kinds(spec):
    return sorted({x.split(':', 1)[0] for x in spec.split(',') if x})


def n_docs(job):
    """The number of documents a job's session opens (distinct didOpen URIs), None if unknown."""
    if job is None or job.src is None:
        return None
    x = job.src()
    msgs = []
    if isinstance(x, (bytes, bytearray)):
        for t, b in sh6.read_log(bytes(x)):
            if t == '>':
                try:
                    msgs.append(json.loads(b))
                except ValueError:
                    pass
    else:
        msgs = [m for g in x for m in g if isinstance(m, dict)]
    return len({json.dumps(m.get('params', {}).get('textDocument', {}).get('uri')) for m in msgs
                if isinstance(m, dict) and m.get('method') == 'textDocument/didOpen'})


def class_of(key, shard, job):
    """(family, kind, documents) of a record: the kind is a fault or batch record's spec's death
    points joined by `+` (`base` for its base record), else `-`."""
    fam = shard[4:]
    kind = '-'
    if fam in ('fault', 'batch', 'multidoc') and ' | ' in key:
        spec = key.rsplit(' | ', 1)[1]
        kind = 'base' if spec == 'base' else '+'.join(spec_kinds(spec))
    return fam, kind, n_docs(job)


def allowed_class(fam, kind, allow):
    """Is a changed record of this class in --allow's list (`FAMILY` or `FAMILY:KIND`; a fault or
    batch record's spec is allowed when one of its death points is a listed kind)?"""
    for x in allow:
        f, _, k = x.partition(':')
        if f != fam:
            continue
        if not k or k == kind or (kind not in ('-', 'base') and k in kind.split('+')):
            return True
    return False


def change_of(lines):
    """What a record's full output (K0's lines, K's) changed, positions dropped (a fault's
    transcript holds the base's messages, perhaps elsewhere): (the lines K added, exactly; the
    lines K dropped, an answer by its id alone). An answer is named by its id because the old
    answer to a request the step now answers otherwise may itself differ under a fault (R1: a
    cancelled codeAction's quick fixes, or none in a fault that poisoned the document, both
    become the same -32800)."""
    import collections
    k0, k = lines
    c0, c1 = collections.Counter(k0), collections.Counter(k)
    dropped = collections.Counter()
    for x, n in (c0 - c1).items():
        dropped[answer_ident(x)] += n
    return (c1 - c0), dropped


def answer_ident(x):
    """A line of a transcript, an answer (`<| {"id": N, ...}`) named by its id alone."""
    if x.startswith('<| '):
        try:
            m = json.loads(x[3:])
        except ValueError:
            return x
        if isinstance(m, dict) and 'id' in m and 'method' not in m:
            return f'<| the answer to {json.dumps(m["id"])}'
    return x


def same_change(lines, want, base=None):
    """Does a fault record's change (LINES = K0's, K's) show the base's WANT (change_of), or a part
    of it, in order? Each line K added must be one of the base's added lines, each line K dropped
    one of the base's dropped (an answer by its id), and each answer substituted (dropped and
    added under the same id) as in the base; a part because a fault can keep a changed answer from
    being made at all (R4b, SELF_HOSTING_PLAN §123: a step that changes every outline answer, a
    death before one of them). The only edit allowed is the base's substitution, at the position
    of the answer with that id: with each substituted answer (K0's by its id, K's if it is one of
    the base's added lines) replaced by one token, the two sequences must be equal (a reordering,
    an answer before or after a publish, is not the base's change). With BASE (the base record's
    full outputs, K0's and K's), an id of the base's change that the record left out must not
    hold K0's base answer in K's output: that would be K going back to K0's answer, not a fault
    keeping the answer from being made (R4b's review, n3)."""
    import collections
    got = change_of(lines)
    if got[0] - want[0] or got[1] - want[1]:
        return False
    if base is not None:
        old = {}
        for x in base[0]:
            i = answer_ident(x)
            if i != x and i in want[1]:
                old[i] = x
        k_lines = set(lines[1])
        for i in want[1]:
            if i not in got[1] and i in old and old[i] in k_lines:
                return False
    # (Each id the record dropped, it added again as the base did: one substitution per id.)
    added_ids = collections.Counter(answer_ident(x) for x in got[0].elements())
    if added_ids != got[1]:
        return False
    added, ids = got[0], got[1]
    k0, k = lines

    def norm(seq, only_added):
        out = []
        for x in seq:
            i = answer_ident(x)
            out.append(i if i in ids and (not only_added or x in added) else x)
        return out
    return norm(k0, False) == norm(k, True)


def moved_list(a):
    """--moved FILE: the record keys (one a line; `#` comments) of the respecced sessions whose
    change the base's doesn't explain, each read and accepted (a death that moved by design)."""
    if not a.moved:
        return set()
    out = set()
    for line in open(a.moved, encoding='utf-8'):
        line = line.strip()
        if line and not line.startswith('#'):
            out.add(line)
    return out


def accepted_bases(a):
    """--accept-base SESSION=REASON...: {session: reason}."""
    out = {}
    for x in a.accept_base or []:
        sess, _, why = x.partition('=')
        if not sess.strip() or not why.strip():
            print(f'lspgold.py: --accept-base {x!r}: needs SESSION=REASON, with a non-empty reason (the audit trail)', file=sys.stderr)
            sys.exit(2)
        out[sess.strip()] = why.strip()
    return out


def respecs(a):
    """--respec SESSION=REASON...: {session: reason}."""
    out = {}
    for x in a.respec or []:
        sess, _, why = x.partition('=')
        if not sess.strip() or not why.strip() or ' ' not in sess.strip():
            print(f'lspgold.py: --respec {x!r}: needs `fault NAME=REASON` or `batch NAME=REASON`, with a non-empty reason (the audit trail)', file=sys.stderr)
            sys.exit(2)
        out[sess.strip()] = why.strip()
    return out


def session_src(sess, all_jobs):
    """The messages (groups, or log bytes) of the fault or batch session SESS, from its jobs; None."""
    for j in all_jobs:
        if j.family in ('fault', 'batch') and j.key.startswith(sess + ' | '):
            return j.src()
    return None


def recompute_specs(ctx, sess, groups):
    form, name = sess.split(' ', 1)
    extra = sh6.FIXTURE_FAULTS.get(name[len('fixture '):], []) if name.startswith('fixture ') else None
    return specs_of(ctx, name, groups, extra) if form == 'fault' else batch_specs(ctx, name, groups, extra)


def do_respec(ctx, a, all_jobs):
    """--respec alone (the builder's scratch respec.py of §89.3, kept in the tree): each named
    session's spec list recomputed with this build, stored in lsp-specs.txt; prints, per session,
    what went and what came, and then the keys to give --update (the union of the old and the new
    lists), each `SESSION | SPEC`."""
    sessions = respecs(a)
    specs = read_shard('lsp-specs')
    keys = []
    for sess, why in sessions.items():
        groups = session_src(sess, all_jobs)
        if groups is None or sess not in specs:
            print(f'lspgold.py: --respec {sess}: no such fault or batch session with stored specs', file=sys.stderr)
            return 2
        new = recompute_specs(ctx, sess, groups)
        old = specs[sess]
        print(f'{sess}: {len(old)} -> {len(new)} specs ({why}); gone {len(set(old) - set(new))}, new {len(set(new) - set(old))}')
        for x in sorted(set(old) - set(new)):
            print(f'  gone  {x}')
        for x in sorted(set(new) - set(old)):
            print(f'  new   {x}')
        specs[sess] = new
        keys += [f'{sess} | {x}' for x in sorted(set(old) | set(new))] + [f'{sess} | base']
    write_shard('lsp-specs', specs)
    path = os.path.join(a.tmp, 'respec-keys.txt')
    open(path, 'w').write('\n'.join(dict.fromkeys(keys)) + '\n')
    print(f'lspgold.py: --respec: {len(sessions)} session(s) stored in lsp-specs.txt; the {len(set(keys))} keys for --update, one per line, are in {path}\n'
          f'  (then: mapfile -t K < {path}; lspgold.py --update "${{K[@]}}")')
    return 0


def explain(ctx, a, changes, stale, stored, job_of, all_jobs, raw):
    """Classifies the run's changed records; checks the fault and batch sessions' base records
    and their death points' coverage (the spec lists recomputed). True when every changed record
    is in --allow's classes (with --allow) or explained by an accepted base change, no base
    changed unless accepted, and no coverage is lost. RAW: --against's full outputs."""
    allow = [x for x in (a.allow or '').split(',') if x]
    accept = accepted_bases(a)
    existing = {k for recs in stored.values() for k in recs}
    ok = True
    # The fault and batch sessions with a changed record: the base unchanged (or its change
    # accepted, and then every changed record of the session shows that change and nothing else).
    sessions = {}
    for k in changes:
        sh = changes[k][0]
        if sh in ('lsp-fault', 'lsp-batch') and k in existing and ' | ' in k:
            sessions.setdefault(k.rsplit(' | ', 1)[0], []).append(k)
    respec = respecs(a)
    for sess in respec:
        if session_src(sess, all_jobs) is None:
            print(f'--explain: --respec {sess}: no such fault or batch session', file=sys.stderr)
            return False
        sessions.setdefault(sess, [])
    explained = set()
    verdicts = []
    moved = moved_list(a)
    moved_used = set()
    for k in moved:
        if k.rsplit(' | ', 1)[0] not in respec:
            print(f'--explain: --moved names `{k}`, whose session is not --respec\'d', file=sys.stderr)
            return False
    for sess in sorted(sessions):
        if not sessions[sess]:
            continue
        bk = f'{sess} | base'
        if bk not in changes:
            continue
        if sess not in accept:
            ok = False
            verdicts.append(f'  {sess}: its BASE record changed (the base transcripts must not; --accept-base names an explained one)')
            continue
        if bk not in raw:
            ok = False
            verdicts.append(f'  {sess}: its BASE record changed (accepted: {accept[sess]}), but --against gave no full output to check it by')
            continue
        want = change_of(raw[bk])
        same, other = [bk], []
        for k in sessions[sess]:
            if k == bk:
                continue
            (same if k in raw and same_change(raw[k], want, raw[bk]) else other).append(k)
        explained.update(same)
        shown = ('dropped ' + ', '.join(x[:100] for x in sorted(want[1])) + '; added ' + ', '.join(x[:100] for x in sorted(want[0])))[:400]
        verdicts.append(f'  {sess}: its BASE record changed, ACCEPTED ({accept[sess]}): the change {shown}')
        verdicts.append(f'      {len(same) - 1} of its {len(sessions[sess]) - 1} changed fault records show the base\'s change and nothing else')
        listed = [k for k in other if k in moved]
        unlisted = [k for k in other if k not in moved]
        if listed:
            # (A respecced session's deaths moved by design: each of its records the base's change
            # doesn't explain was read and named in --moved's list, R4b's review m2.)
            explained.update(listed)
            moved_used.update(listed)
            verdicts.append(f'      {len(listed)} show something else and are named in --moved {a.moved} (read: deaths that moved by design)')
        if unlisted and sess in respec:
            ok = False
            verdicts.append(f'      {len(unlisted)} show something else and are NOT named in --moved (the session is respecced: each such record '
                            f'must be read and listed, one key a line):')
            verdicts += [f'        {k}' for k in unlisted]
        elif unlisted:
            ok = False
            verdicts.append(f'      {len(other)} show something else (a death that moved to another message, a recovery that changed, '
                            f'a fault that no longer fires): NOT explained by the base\'s change:')
            verdicts += [f'        {k}' for k in unlisted[:20]]
    for k in sorted(moved):
        if k not in moved_used:
            ok = False
            verdicts.append(f'  --moved {a.moved} names `{k}`, but it is not a changed record of a respecced session that the base\'s change '
                            f'doesn\'t explain (a stale list: remake it from this run)')
    for sess in accept:
        if sess not in sessions or f'{sess} | base' not in changes:
            ok = False
            verdicts.append(f'  {sess}: --accept-base names it, but its base record did not change')
    rows = {}
    out_of_class = []
    for k in list(changes) + list(stale):
        shard = changes[k][0] if k in changes else stale[k]
        new = k not in existing
        fam, kind, nd = class_of(k, shard, job_of.get(k))
        c = ('new' if new else 'stale' if k in stale else 'explained' if k in explained else 'changed', fam, kind, nd)
        rows.setdefault(c, []).append(k)
        if not new and k not in explained and allow and not allowed_class(fam, kind, allow):
            out_of_class.append(k)
    print(f'\n--explain: {sum(len(v) for v in rows.values())} records differ, by class (what, family, death points, documents):')
    for c in sorted(rows, key=lambda c: (c[0], c[1], c[2], c[3] if c[3] is not None else -1)):
        what, fam, kind, nd = c
        print(f'  {what:<9} {fam:<9} {kind:<28} {"?" if nd is None else nd:>3} docs  {len(rows[c]):>5}  e.g. {rows[c][0]}')
    if allow:
        if out_of_class:
            ok = False
            print(f'--explain: {len(out_of_class)} changed records are OUTSIDE --allow {a.allow}:')
            for k in out_of_class[:30]:
                print(f'    {k}')
        else:
            print(f'--explain: every changed record is in --allow {a.allow} or explained (new records are listed, not judged)')
    elif [k for k in changes if k in existing and k not in explained]:
        print('--explain: (no --allow: the changed records are listed, not judged)')
    if sessions:
        print(f'--explain: {len([x for x in sessions if sessions[x]])} fault or batch sessions with changed records'
              + (f', {len(respec)} respecced' if respec else '') + ':')
    for v in verdicts:
        print(v)
    # The death points' coverage: each session's spec list recomputed.
    k0ctx = None
    if a.against:
        with _CL:
            if a.against not in _CTXS:
                _CTXS[a.against] = Ctx(gold.other(a, a.against))
            k0ctx = _CTXS[a.against]
    if sessions:
        print('--explain: their death points by kind: stored' + (', recomputed with K0 and with K' if k0ctx else ', recomputed with K'))
    for sess in sorted(sessions):
        form, name = sess.split(' ', 1)
        before = ctx.specs.get(sess, [])
        groups = job_of[sessions[sess][0]].src() if sessions[sess] else session_src(sess, all_jobs)

        def recompute(c):
            return recompute_specs(c, sess, groups)
        after = recompute(ctx)
        base_list = recompute(k0ctx) if k0ctx else None
        cb = {d: sum(1 for x in before if d in spec_kinds(x)) for d in DEATHS}
        ca = {d: sum(1 for x in after if d in spec_kinds(x)) for d in DEATHS}
        c0 = {d: sum(1 for x in base_list if d in spec_kinds(x)) for d in DEATHS} if base_list is not None else None
        if sess in respec:
            # A respecced session (§89.6): the build legitimately changed its analyses' number, so
            # a spec by number can be gone or renumbered; what must hold is each kind of death
            # point the reference (K0's list, else the stored one) exercised, still exercised.
            ref = base_list if base_list is not None else before
            cr = c0 if c0 is not None else cb
            lost = [d for d in DEATHS if cr[d] and not ca[d]]
            gone = [x for x in ref if x not in after]
            new = [x for x in after if x not in ref]
            shown = ' '.join(f'{d} {cr[d]}->{ca[d]}' for d in DEATHS if cr[d] or ca[d])
            if lost:
                ok = False
            print(f'  {sess}: RESPEC ({respec[sess]}): {len(ref)} specs {"with K0" if base_list is not None else "stored"} -> {len(after)} with K; '
                  f'{shown}; renumbered or gone {len(gone)}, new {len(new)} (judged by kind, not by spec)'
                  + (f'; LOST KINDS: {", ".join(lost)}' if lost else ''))
            continue
        if c0 is not None:
            # (K0 and K by the same method: a spec K0's list has and K's hasn't is a death point lost.)
            lost = [x for x in base_list if x not in after]
            shown = ' '.join(f'{d} {cb[d]}/{c0[d]}/{ca[d]}' for d in DEATHS if cb[d] or ca[d] or c0[d])
        else:
            lost = [d for d in DEATHS if cb[d] and not ca[d]]
            shown = ' '.join(f'{d} {cb[d]}->{ca[d]}' for d in DEATHS if cb[d] or ca[d])
        if lost:
            ok = False
        print(f'  {sess}: {len(sessions[sess])} changed; specs {len(before)} stored'
              + (f', {len(base_list)} with K0' if base_list is not None else '') + f', {len(after)} with K; {shown}'
              + (f'; LOST: {", ".join(lost[:10])}' if lost else ''))
    if sessions and not k0ctx:
        print('--explain: (without --against K0, this coverage check is weak: the request, write, answered and published\n'
              '  specs are computed from the session\'s messages alone, so they can\'t drop while the session is the same;\n'
              '  analysis and probe specs drop only if the session\'s analyses or probes collapse; and a spec that still\n'
              '  fires but in another message is not seen here. The guard for that is the run\'s own `not fired` check and,\n'
              '  with --against K0, each changed fault record compared with its base\'s change (--accept-base))')
    print(f'--explain: {"PASS" if ok else "FAIL (exit 3)"}')
    return ok


# ---- main ---------------------------------------------------------------------------------------

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--compiler', default=os.environ.get('KLC', default_klc()))
    ap.add_argument('--only', default=','.join(FAMILIES))
    ap.add_argument('--match', action='append', default=[])
    ap.add_argument('--every', type=int, default=1)
    ap.add_argument('--jobs', type=int, default=os.cpu_count() or 4)
    ap.add_argument('--twice', action='store_true')
    ap.add_argument('--list', action='store_true')
    ap.add_argument('--tmp', default=None)
    ap.add_argument('--keep-tmp', action='store_true')
    ap.add_argument('--diff-lines', type=int, default=40)
    ap.add_argument('--explain', action='store_true',
                    help='classify the changed records (family, death points, documents) and check the fault and batch sessions\' coverage (§87)')
    ap.add_argument('--allow', default=None, metavar='CLASS,...',
                    help='with --explain: the classes that may change (FAMILY or FAMILY:KIND, e.g. fault:analysis,batch:restore); exit 3 if another changed')
    ap.add_argument('--moved', default=None, metavar='FILE',
                    help='with --explain, --respec and --accept-base: the respecced sessions\' changed records that the base\'s change '
                         'doesn\'t explain, read and accepted (their deaths moved by design), one key a line; any other such record, '
                         'or a listed key that isn\'t one, exits 3 (R4b\'s list: klk/tools/r4b-moved.txt)')
    ap.add_argument('--nocache', action='store_true',
                    help='R2\'s reference run (§89): the server with KLK_LSP_NOCACHE=1 (every change drops every analysis) against the '
                         'stored records, which the server with its cache made; the fault and batch records whose spec counts analyses '
                         '(NOCACHE_KINDS) are left out. Nothing is stored, and no record is stale')
    ap.add_argument('--nocache-all', action='store_true',
                    help='with --nocache: every single-document record too, not a rotating tenth of them (§89.6)')
    ap.add_argument('--respec', action='append', default=[], metavar='SESSION=REASON',
                    help='recompute a fault or batch session\'s spec list with this build (e.g. `fault fixture two`) because the build '
                         'legitimately changed the analyses the session makes (§89.6): stored in lsp-specs.txt, the keys for --update '
                         'printed; with --explain, nothing stored, and the session is judged by kind of death point')
    ap.add_argument('--accept-base', action='append', default=[], metavar='SESSION=REASON',
                    help='with --explain and --against K0: a fault or batch session (e.g. `batch gen tests/fail/x.kl`) whose base record '
                         'may change, for REASON: its changed records must each show the base\'s change and nothing else')
    ap.add_argument('--raw-out', default=None, metavar='FILE',
                    help='with --against K0: write the changed records\' full outputs, K0\'s and K\'s, to FILE as JSON '
                    '({key: [K0 lines, K lines]}; klk/tools/r4b_classify.py reads it)')
    ap.add_argument('--watchdog', default='0', metavar='SECONDS|default',
                    help='the language server\'s watchdog in every server run (KLK_LSP_WATCHDOG, C2, §107): 0 (the default: off, '
                         'so a loaded machine can\'t stop a worker a record expects to finish), SECONDS, or `default` (unset: the '
                         'server\'s adaptive budget). The `hang:` records and the SIGSTOP fixture set their own budget')
    gold.add_args(ap)
    a = ap.parse_args()
    as_on_the_pc()
    sh6.WATCHDOG = None if a.watchdog == 'default' else a.watchdog
    a.compiler = os.path.abspath(a.compiler)
    if not os.access(a.compiler, os.X_OK):
        print(f'lspgold.py: no compiler at {a.compiler}', file=sys.stderr)
        return 2
    # (Its klc's dumps, lint, fmt and server are the klc-tools beside it since P4: the pair is
    # checked, the P4 review's MINOR 1, SELF_HOSTING_PLAN §101.)
    why = pair_problem(a.compiler)
    if why:
        print(f'lspgold.py: {why}', file=sys.stderr)
        return 2
    err = gold.check_args(a, 'lspgold.py')
    if err:
        print(err, file=sys.stderr)
        return 2
    if a.accept_base and not (a.explain and a.against):
        print('lspgold.py: --accept-base needs --explain and --against K0 (its records are checked against the base\'s change)', file=sys.stderr)
        return 2
    accepted_bases(a)  # (a missing reason is refused here, before any work)
    respecs(a)  # (a missing reason is refused here)
    if a.respec and (a.nocache or a.updating or (a.against and not a.explain)):
        print('lspgold.py: --respec goes alone, or with --explain [--against K0]: no --nocache or --update', file=sys.stderr)
        return 2
    if a.nocache_all and not a.nocache:
        print('lspgold.py: --nocache-all goes with --nocache', file=sys.stderr)
        return 2
    if a.nocache and (a.updating or a.explain or a.against):
        print('lspgold.py: --nocache judges the stored records alone: no --update, --explain or --against', file=sys.stderr)
        return 2
    os.environ['KLK_LIB'] = os.path.join(REPO, 'lib')
    if a.nocache:
        os.environ['KLK_LSP_NOCACHE'] = '1'
    else:
        os.environ.pop('KLK_LSP_NOCACHE', None)
    os.environ.pop('KLK_LSP_CACHECHECK', None)
    fams = [f for f in a.only.split(',') if f]
    for f in fams:
        if f not in JOBS:
            print(f'lspgold.py: no family `{f}` ({", ".join(FAMILIES)})', file=sys.stderr)
            return 2
    own_tmp = a.tmp is None
    a.tmp = os.path.realpath(a.tmp or tempfile.mkdtemp(prefix='kl-lspgold-'))
    os.makedirs(a.tmp, exist_ok=True)
    os.umask(0o022)
    ctx = Ctx(a)
    t0 = time.time()
    all_jobs = []
    for f in fams:
        all_jobs += JOBS[f](ctx)
    if ON_MAC:
        all_jobs = [j for j in all_jobs if j.key not in NOT_ON_A_MAC]
    keys = {}
    for j in all_jobs:
        if j.key in keys:
            print(f'lspgold.py: two jobs with the key `{j.key}`', file=sys.stderr)
            return 2
        keys[j.key] = j
    if a.respec and not a.explain:
        return do_respec(ctx, a, all_jobs)
    jobs = [j for j in all_jobs if (not a.match or any(m in j.key for m in a.match)) and gold.wanted(a, j.key)]
    if a.nocache:
        left_out = [j for j in jobs if counts_analyses(j)]
        jobs = [j for j in jobs if not counts_analyses(j)]
        print(f'lspgold.py: --nocache: KLK_LSP_NOCACHE=1; {len(left_out)} fault and batch records whose spec counts analyses left out', file=sys.stderr)
        if not a.nocache_all:
            jobs = nocache_sample(jobs)
    jobs = [j for i, j in enumerate(jobs) if i % a.every == 0]
    if a.list:
        for j in jobs:
            print(f'{j.shard}\t{j.key}')
        return 0
    full = not a.match and a.every == 1 and not a.update_keys and not a.nocache
    print(f'lspgold.py: {len(jobs)} jobs ({", ".join(fams)}), {a.compiler}, {a.jobs} at a time', file=sys.stderr)
    done = [0]
    lock = threading.Lock()
    queue = sorted(range(len(jobs)), key=lambda i: -jobs[i].slow)

    def one(i):
        j = jobs[i]
        outs = []
        for k in range(2 if a.twice else 1):
            jd = os.path.join(a.tmp, 'j', f'{i}.{k}')
            os.makedirs(jd)
            try:
                r = j.fn(ctx, jd)
            except Exception as e:  # noqa: BLE001
                r = Result([f'HARNESS {type(e).__name__}: {e}'])
            if not a.keep_tmp:
                shutil.rmtree(jd, ignore_errors=True)
            outs.append(r)
        with lock:
            done[0] += 1
            if done[0] % 250 == 0:
                print(f'lspgold.py: {done[0]} of {len(jobs)} ({time.time() - t0:.0f} s)', file=sys.stderr)
        return outs
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        got = dict(zip(queue, ex.map(one, queue)))
    elapsed = time.time() - t0
    shards = sorted({j.shard for j in all_jobs} | {'lsp-' + f for f in fams})
    stored = {s: read_shard(s) for s in shards}
    unstable, harness, skipped = [], [], {}
    never = set()  # (the jobs whose fault never fired: not stored)
    changes, msgs, job_of = {}, {}, {}
    for i, j in enumerate(jobs):
        outs = got[i]
        r = outs[0]
        if r.skip:
            skipped[r.skip] = skipped.get(r.skip, 0) + 1
            if j.key not in stored[j.shard]:
                changes[j.key] = (j.shard, r.lines)
                msgs[j.key] = f'NEW {j.key} ({j.shard}): no expectation stored (`{" ".join(r.lines)}`; not run here: {r.skip})'
            continue
        if any(ln.startswith('HARNESS ') for ln in r.lines):
            harness.append(f'HARNESS {j.key}: {r.lines[-1]}')
            continue
        if a.twice and outs[1].lines != r.lines:
            unstable.append(f'UNSTABLE {j.key}\n' + udiff(r.lines, outs[1].lines, a.diff_lines or 10 ** 9))
        if 'not fired' in r.lines:
            harness.append(f'HARNESS {j.key}: the fault never fired (no panic report in the server\'s stderr)')
            never.add(j.key)
        old = stored[j.shard].get(j.key)
        # (klk's own fault: its transcript, the report taken out, against the base's.)
        base_cmp = getattr(r, 'same_as_base', None)
        if base_cmp is not None:
            bk = j.key.rsplit(' | ', 1)[0] + ' | base'
            want = stored[j.shard].get(bk)
            if old != r.lines:
                changes[j.key] = (j.shard, r.lines)
                msgs[j.key] = f'NEW {j.key} ({j.shard}): no expectation stored' if old is None else f'DIFF {j.key} ({j.shard})\n' + udiff(old, r.lines, a.diff_lines or 10 ** 9)
            if want is not None and want != base_cmp:
                harness_like = f'DIFF {j.key} ({j.shard}) against `{bk}`\n' + udiff(want, base_cmp, a.diff_lines or 10 ** 9) + '\n' + first_block(want, base_cmp, r.msgs)
                if j.key in changes:
                    msgs[j.key] += '\n' + harness_like
                else:
                    changes[j.key] = (j.shard, r.lines)
                    msgs[j.key] = harness_like
                # (Not storable: the base's record is the expectation.)
                changes[j.key] = (j.shard, None)
            if j.key in changes:
                job_of[j.key] = j
            continue
        if old is None:
            changes[j.key] = (j.shard, r.lines)
            msgs[j.key] = f'NEW {j.key} ({j.shard}): no expectation stored; the compiler gives\n' + udiff([], r.lines, a.diff_lines or 10 ** 9) + '\n' + first_block([], r.lines, r.msgs)
        elif old != r.lines:
            changes[j.key] = (j.shard, r.lines)
            msgs[j.key] = f'DIFF {j.key} ({j.shard})\n' + udiff(old, r.lines, a.diff_lines or 10 ** 9) + '\n' + first_block(old, r.lines, r.msgs)
        if j.key in changes:
            job_of[j.key] = j
    stale = {}
    for s_, recs in stored.items():
        for k in recs:
            if ON_MAC and k in NOT_ON_A_MAC and k not in keys:
                print(f'lspgold.py: not on a Mac: {k}: {NOT_ON_A_MAC[k]}')
            elif k not in keys and (full or k in a.update_keys):
                stale[k] = s_
    raw = {}
    if a.against and job_of:
        texts = gold.against(a, 'lspgold.py', [(k, job_of[k]) for k in changes if k in job_of], lambda c, j, tag: run_full(a, c, j, tag), a.against, a.compiler,
                             raw=raw)
        for k, t in texts.items():
            msgs[k] += '\n' + t
        if a.raw_out:
            # (R4b's classification, klk/tools/r4b_classify.py: K0's and K's full outputs.)
            with open(a.raw_out, 'w') as f:
                json.dump(raw, f)
    unstable_keys = {u.split('\n', 1)[0][len('UNSTABLE '):] for u in unstable}
    changed = [k for k in changes if k not in unstable_keys] + list(stale)
    accepted, refused = gold.decide(a, 'lspgold.py', changed, existing={k for recs in stored.values() for k in recs}, never=never)
    touched = set()
    kept_back = []
    for k in accepted:
        if k in stale:
            del stored[stale[k]][k]
            touched.add(stale[k])
            continue
        sh, lines = changes[k]
        if lines is None:
            kept_back.append(k)
            continue
        stored[sh][k] = lines
        touched.add(sh)
    accepted = [k for k in accepted if k not in kept_back]
    for s_ in sorted(touched):
        write_shard(s_, stored[s_])
    if a.updating and (ctx.new_specs or (full and a.update_all)):
        # (The spec lists: new sessions' computed ones; a whole update drops those of sessions gone.)
        if full and a.update_all and not refused:
            live = {j.key.split(' | ', 1)[0] for j in all_jobs if j.family in ('fault', 'batch')}
            for k in [k for k in ctx.specs if k not in live and (k.split(' ', 1)[0] in fams)]:
                print(f'STALE lsp-specs {k}: no such session (removed)')
                del ctx.specs[k]
        for k in ctx.new_specs:
            print(f'SPECS {k}: {len(ctx.specs[k])} specs computed with {a.compiler} (stored in lsp-specs.txt)')
        if not refused:
            write_shard('lsp-specs', ctx.specs)
    done_ = set(accepted)
    for k in changes:
        print(msgs[k] + ('\n  (stored)' if k in done_ else '\n  (the base\'s record is the expectation: not stored)' if k in kept_back else ''))
    for k, s_ in stale.items():
        print(f'STALE {k} ({s_}): stored, but no job has this key' + (' (removed)' if k in done_ else ''))
    for x in unstable + harness:
        print(x)
    left = [k for k in changed if k not in done_]
    n_bad = len(left) + len(unstable) + len(harness)
    size = sum(os.path.getsize(shard_path(s)) for s in shards if os.path.exists(shard_path(s)))
    print(f'lspgold.py: {len(jobs)} jobs checked; {len(changes)} differ, {len(stale)} stale, {len(unstable)} unstable, '
          f'{len(harness)} harness failures; {len(accepted)} stored{" (an update REFUSED)" if refused else ""}; {elapsed:.0f} s; the shards {size / 1e6:.2f} MB', flush=True)
    for why, n in sorted(skipped.items()):
        print(f'lspgold.py: {n} jobs skipped: {why}')
    explained = explain(ctx, a, changes, stale, stored, job_of, all_jobs, raw) if a.explain else True
    if own_tmp and not a.keep_tmp:
        shutil.rmtree(a.tmp, ignore_errors=True)
    if harness:
        return 2
    if not explained:
        return 3
    return 1 if n_bad else 0


# The kinds of fault whose death point is an analysis' number (`analysis:N`, `restore:N`) or
# every analysis of a text (`crash:MARK`): with R2's cache (§89) the server makes fewer analyses,
# so these records are the cached server's, and the --nocache run leaves them out. (R3's lazy
# publish, §92, makes fewer analyses too, but the same with KLK_LSP_NOCACHE=1.)
NOCACHE_KINDS = ('analysis', 'restore', 'crash', 'stale', 'stale_start')


def counts_analyses(j):
    """Is job J a fault or batch record (or a multidoc one with a spec, sh6.py MD_FAULTS) whose
    spec has a part of NOCACHE_KINDS?"""
    if j.family not in ('fault', 'batch') and not (j.family == 'multidoc' and ' | ' in j.key):
        return False
    spec = j.key.rsplit(' | ', 1)[-1]
    # (C2's `hang:N` counts analyses as `analysis:N` does; `hang:METHOD[:N]` doesn't.)
    return any(x.split(':', 1)[0] in NOCACHE_KINDS or re.fullmatch(r'hang:\d+', x) for x in spec.split(','))


def nocache_sample(jobs):
    """R2's review, MINOR 5: with one document the server's cache and its absence coincide, so the
    --nocache run keeps every multi-document record (and any whose documents are unknown) and a
    rotating tenth of the single-document ones, picked by the tree's sources digest
    (sh6.sampled): a given tree always runs the same sample. --nocache-all: every record."""
    docs = {}

    def multi(j):
        k = j.key.rsplit(' | ', 1)[0] if j.family in ('fault', 'batch') else j.key
        if k not in docs:
            docs[k] = n_docs(j)
        return docs[k] is None or docs[k] >= 2
    many = {id(j) for j in jobs if multi(j)}
    single = sorted((j for j in jobs if id(j) not in many), key=lambda j: j.key)
    pick = {id(j) for j in sh6.sampled(single)}
    out = [j for j in jobs if id(j) in many or id(j) in pick]
    print(f'lspgold.py: --nocache: {len(many)} multi-document records, {len(pick)} of {len(single)} single-document ones '
          f'(sample {sh6.sample_offset()} of {sh6.SAMPLE_OF}; --nocache-all runs every one)', file=sys.stderr)
    return out


_CTXS = {}
_CL = threading.Lock()


def run_full(a, compiler, j, tag):
    """--against: job J with COMPILER in full mode (gold.full()): its record's lines (a klk-only
    fault's: the transcript compared with the base's)."""
    with _CL:
        if compiler not in _CTXS:
            _CTXS[compiler] = Ctx(gold.other(a, compiler))
        ctx = _CTXS[compiler]
    jd = tempfile.mkdtemp(prefix=f'against-{tag}-', dir=a.tmp)
    try:
        r = j.fn(ctx, jd)
        return getattr(r, 'same_as_base', None) or r.lines
    finally:
        shutil.rmtree(jd, ignore_errors=True)


if __name__ == '__main__':
    sys.exit(main())
    accepted_bases(a)  # (a missing reason is refused here, before any work)
