"""What the stored-answer tools (expect.py, lspgold.py, frozen.py, unitgold.py) share for their
updates and their differences (SELF_HOSTING_PLAN §81.7, the h2prep review's MAJOR-2 and MINOR-6).

Updating. A stored answer changes only by an update its reviewer reads:
  --update KEY...   store what the compiler gives for these records only (exact keys; the run
                    is narrowed to them); every change is printed first, as a check prints it
  --update-all      store the run's new records (narrow it with --only and --match); refused
                    when a stored record would change or go, or more than --max-changes
                    (default MAX_CHANGES) are new, unless --force: a blanket update can't bless
                    a regression unread (a changed record is named, or forced)
A change is a record that differs, a new record, or (a whole run) a stale one removed.

Reviewing. `--against K0` (a previous build: its klc, e.g. main's or the merge base's
build/klc): each job that differs is run again with K0 and with K in *full* mode, where the
records keep the text they otherwise digest (the IR, the formatted output, the server's
messages, the files' contents), and the two are printed as one unified diff: the change itself,
not its digest. The job runs in full mode where `full()` is true in its thread.
"""
import argparse
import concurrent.futures as cf
import difflib
import os
import threading

MAX_CHANGES = 50
# The lines of an --against diff shown (0: all).
AGAINST_LINES = 400

_T = threading.local()


def full():
    """Whether the job running in this thread keeps its digested text (--against)."""
    return getattr(_T, 'full', False)


def set_full(on):
    _T.full = on


def add_args(ap):
    g = ap.add_argument_group('updating and reviewing (SELF_HOSTING_PLAN §81.7)')
    g.add_argument('--update', nargs='+', metavar='KEY', default=None,
                   help='store what the compiler gives for these records (exact keys; the run is narrowed to them); each change is printed')
    g.add_argument('--update-all', action='store_true',
                   help='store the run\'s new records, each printed; refused when a stored record would change, or past --max-changes, unless --force')
    g.add_argument('--force', action='store_true', help='--update-all of changed records too, and past --max-changes')
    g.add_argument('--max-changes', type=int, default=MAX_CHANGES, help=f'--update-all\'s limit (default {MAX_CHANGES})')
    g.add_argument('--against', metavar='K0', default=None,
                   help='a previous build\'s klc: each differing job is run again with K0 and K in full (no digests) and the outputs diffed')
    g.add_argument('--against-lines', type=int, default=AGAINST_LINES, help=f'lines of each --against diff shown (0: all; default {AGAINST_LINES})')


def check_args(a, tool):
    """Normalises the update options (a.updating, a.update_keys); an error message or None."""
    if a.update is not None and a.update_all:
        return f'{tool}: --update KEY... or --update-all, not both'
    if a.force and not a.update_all:
        return f'{tool}: --force goes with --update-all'
    a.updating = a.update is not None or a.update_all
    a.update_keys = list(dict.fromkeys(a.update or []))
    if a.against:
        a.against = os.path.abspath(a.against)
        if not os.access(a.against, os.X_OK):
            return f'{tool}: --against: no compiler at {a.against}'
    return None


def other(a, compiler):
    """A copy of the arguments judging COMPILER."""
    b = argparse.Namespace(**vars(a))
    b.compiler = compiler
    return b


def wanted(a, *keys):
    """Whether a job (by any of its names) is in the run: under --update KEY..., the named ones."""
    return not a.update_keys or any(k in a.update_keys for k in keys)


def decide(a, tool, changed, names=None, existing=None, never=()):
    """`_decide`'s, without the keys NEVER, whatever the arguments: a program that fails its own
    lines, or a job the harness itself failed (a full disk), has no record worth storing
    (SELF_HOSTING_PLAN §171)."""
    accepted, refused = _decide(a, tool, changed, names, existing)
    for k in accepted:
        if k in never:
            print(f'{tool}: {k}: REFUSED, not stored: it fails its own lines, or the harness failed (OWN or HARNESS, below)')
            refused = True
    return [k for k in accepted if k not in never], refused


def _decide(a, tool, changed, names, existing):
    """The records an update stores, of CHANGED (their keys, in order): (accepted, refused).
    NAMES: key -> the other names a record answers to (frozen.py's `FAMILY KEY`). EXISTING: the
    keys stored before the run. Prints why a named key stores nothing, and a refusal.
    `--update-all` without `--force` stores new records only (at most --max-changes): a change
    to a stored record, or its removal, is a change of behaviour, named (--update KEY...) or
    forced (§81.7, the re-check's NIT-R1)."""
    if not a.updating:
        return [], False
    if a.update_keys:
        alias = {}
        for k in changed:
            for n in [k] + list((names or {}).get(k, ())):
                alias[n] = k
        acc = []
        for n in a.update_keys:
            if n in alias:
                acc.append(alias[n])
            else:
                print(f'{tool}: --update {n}: no change to store (the record matches, or no job has this key)')
        return list(dict.fromkeys(acc)), False
    old = [k for k in changed if existing is None or k in existing]
    if old and not a.force:
        print(f'{tool}: --update-all REFUSED: {len(old)} stored records would change or go ({len(changed) - len(old)} new), '
              f'e.g. {old[0]!r}. --update-all stores only new records; read the differences above, then name the records '
              f'(--update KEY...) or add --force. Nothing was stored.')
        return [], True
    if len(changed) > a.max_changes and not a.force:
        print(f'{tool}: --update-all REFUSED: {len(changed)} records would change, more than --max-changes {a.max_changes}. '
              f'Read the differences above, then name the records (--update KEY...), narrow the run (--only, --match), '
              f'or add --force. Nothing was stored.')
        return [], True
    return list(changed), False


def against(a, tool, items, run_full, k0, k, raw=None):
    """`--against K0`: ITEMS [(label, job)], run_full(compiler, job, tag) -> [lines] (in full
    mode). Each job is run with K0 and with K (in parallel); returns {label: diff text}. RAW, a
    dict, is given {label: (K0's lines, K's lines)} (lspgold.py --explain compares them)."""
    def one(item):
        label, job = item
        out = []
        for c, tag in ((k0, 'k0'), (k, 'k')):
            set_full(True)
            try:
                out.append(run_full(c, job, tag))
            except Exception as e:  # noqa: BLE001 (shown, not raised)
                out.append([f'HARNESS {type(e).__name__}: {e}'])
            finally:
                set_full(False)
        if raw is not None:
            raw[label] = (out[0], out[1])
        d = intraline(list(difflib.unified_diff(out[0], out[1], f'K0 {k0}', f'K {k}', lineterm='', n=3)))
        if not d:
            return label, '  (--against: K0 and K give the same full output: the stored record is not K0\'s)'
        n = a.against_lines
        if n and len(d) > n:
            d = d[:n] + [f'... ({len(d) - n} more lines)']
        return label, '  --against, the full outputs:\n' + '\n'.join('  ' + x for x in d)
    if not items:
        return {}
    print(f'{tool}: --against {k0}: running {len(items)} differing jobs again with K0 and K in full', flush=True)
    with cf.ThreadPoolExecutor(max(1, min(a.jobs, len(items)))) as ex:
        return dict(ex.map(one, items))


def intraline(d, width=160):
    """A unified diff's lines with, after each pair of long changed lines (`-` then `+`), where
    they first differ (the stored and the new text around it): a long JSON message's change is
    otherwise past the end of what is shown."""
    out = []
    for i, ln in enumerate(d):
        out.append(ln)
        if (ln.startswith('+') and not ln.startswith('+++') and i > 0 and d[i - 1].startswith('-') and not d[i - 1].startswith('---')
                and max(len(ln), len(d[i - 1])) > width):
            a, b = d[i - 1][1:], ln[1:]
            k = 0
            while k < min(len(a), len(b)) and a[k] == b[k]:
                k += 1
            lo = max(0, k - 60)
            out.append(f'  ^ the two differ from column {k}: stored ...{a[lo:k + 100]}...')
            out.append(f'  ^                         now ...{b[lo:k + 100]}...')
    return out
