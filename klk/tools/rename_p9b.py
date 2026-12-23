#!/usr/bin/env python3
"""P9b's module renames (SELF_HOSTING_PLAN §133), applied to any tree of the kl repository:

    r9walk.kl -> inplaceparams.kl   (R9: an admitted closure's view-of-a-view parameters, read
                                     only in place)
    f8walk.kl -> addrviews.kl       (F8: views made by `&` of a view-holding place, and where
                                     they may go)
    jlib.kl   -> libregions.kl      (the library regions the loader keeps or blanks)

  klk/tools/rename_p9b.py [--check] [ROOT]

ROOT is the repository (default: this script's). The step is mechanical and re-runnable: a tree
already renamed is left as it is, so an integration can merge a branch that still names the old
modules (taking the branch's side of a conflict) and run this again. It
- moves klk/r9walk.kl, klk/f8walk.kl and klk/jlib.kl (`git mv` in a git tree; refuses when both
  the old and the new file exist: merge them by hand first);
- in klk/*.kl, klk/ARCHITECTURE.md, klk/tools/README.md and tests/unitmisc.rs renames the
  module names as words: `use` lines, qualified names (`jlib.ALL`, `f8walk.walk`), file names and
  comments. Left as they are: the retired Rust klc's files (`jlib.rs`, `f8walk.rs`, `jlib::`, and
  "klc's jlib", the Rust klc's, in the language server's lists), and the `--sh5` dump's pass
  labels (`"r9_walk"`, `"f8walk"`: output, OPEN_ITEMS_HISTORY P9), so `f8walk` stays on a line that
  names the `r9_walk` pass and not the r9walk module;
- moves jlib's checker unit tests: tests/expect/unit-jlib.tests.txt becomes
  unit-libregions.tests.txt and tests/unit/programs.txt's `jlib.tests` names (the `== ` lines
  only, not the programs) become `libregions.tests`, the records re-keyed, their content kept;
- re-keys fmt-repo's records (`fmt klk/OLD.kl`), content kept, in expect.py's order.

The plans (SELF_HOSTING_PLAN, OPEN_ITEMS*, KL_LANGUAGE_PLAN), docs/design, the frozen archive
(tests/fmtmut, frozen-*.txt: the Rust-era sources' names) and the corpus programs' comments
(tests/run, tests/fail: their text is their records') are history or data and are not touched.

--check: change nothing; list what would change and exit 1 if anything would (0: renamed).
"""
import os
import re
import subprocess
import sys

MODULES = [('r9walk', 'inplaceparams'), ('f8walk', 'addrviews'), ('jlib', 'libregions')]

# A module name as a word, not the Rust klc's file or path (`jlib.rs`, `f8walk.rs`, `jlib::`).
WORD = {old: re.compile(r'(?<![A-Za-z0-9_])' + old + r'(?![A-Za-z0-9_]|\.rs\b|::)') for old, _ in MODULES}
# Left as they are: the pass labels in strings, and "klc's jlib" (the Rust klc's, lsp_nav.kl).
KEEP_TEXT = [re.compile(r'"(pass )?f8walk\b'), re.compile(r"klc's jlib\b")]


def rename_line(ln):
    for old, new in MODULES:
        if old not in ln:
            continue
        # A line naming the `r9_walk` pass (and not the r9walk module) names the f8walk pass too.
        if old == 'f8walk' and 'r9_walk' in ln and 'r9walk' not in ln:
            continue
        kept = [m.span() for k in KEEP_TEXT for m in k.finditer(ln)]
        ln = WORD[old].sub(lambda m: m.group(0) if any(a <= m.start() < b for a, b in kept) else new, ln)
    return ln


def text_files(root):
    out = [os.path.join(root, 'klk', f) for f in sorted(os.listdir(os.path.join(root, 'klk'))) if f.endswith('.kl')]
    out += [os.path.join(root, p) for p in ('klk/ARCHITECTURE.md', 'klk/tools/README.md', 'tests/unitmisc.rs')]
    return [p for p in out if os.path.exists(p)]


def rekey_records(text, rekey):
    """A stored-records file (gold.py's form: a head, then `== KEY` and its lines) with `rekey`
    applied to each key, the records in sorted key order as expect.py and unitgold.py write them."""
    parts = re.split(r'\n(?=== )', text.rstrip('\n'))
    head, recs = parts[0], parts[1:]
    if head.startswith('== '):
        head, recs = None, parts
    out = {}
    for r in recs:
        k, _, rest = r.partition('\n')
        k = '== ' + rekey(k[3:])
        if k in out:
            raise SystemExit(f'rename_p9b.py: the key `{k[3:]}` twice after renaming')
        out[k] = (k + '\n' + rest).rstrip('\n')
    body = '\n\n'.join(out[k] for k in sorted(out, key=lambda k: k[3:]))
    return (head.rstrip('\n') + '\n\n' if head is not None else '') + body + '\n'


def main(argv):
    check = '--check' in argv
    args = [a for a in argv if a != '--check']
    root = os.path.abspath(args[0] if args else os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'))
    git = os.path.isdir(os.path.join(root, '.git')) or os.path.isfile(os.path.join(root, '.git'))
    todo = []

    def move(a, b):
        pa, pb = os.path.join(root, a), os.path.join(root, b)
        if not os.path.exists(pa):
            return
        if os.path.exists(pb):
            raise SystemExit(f'rename_p9b.py: both {a} and {b} exist: merge them by hand, then run this again')
        todo.append(f'move {a} -> {b}')
        if check:
            return
        if git:
            subprocess.run(['git', '-C', root, 'mv', a, b], check=True)
        else:
            os.rename(pa, pb)

    def rewrite(p, f):
        old = open(p, encoding='utf-8').read()
        new = f(old)
        if new != old:
            todo.append(f'edit {os.path.relpath(p, root)}')
            if not check:
                with open(p, 'w', encoding='utf-8') as fh:
                    fh.write(new)

    for old, new in MODULES:
        move(f'klk/{old}.kl', f'klk/{new}.kl')
    move('tests/expect/unit-jlib.tests.txt', 'tests/expect/unit-libregions.tests.txt')

    for p in text_files(root):
        rewrite(p, lambda t: '\n'.join(rename_line(ln) for ln in t.split('\n')))

    progs = os.path.join(root, 'tests/unit/programs.txt')
    if os.path.exists(progs):
        rewrite(progs, lambda t: '\n'.join(re.sub(r'\bjlib\.tests\b', 'libregions.tests', ln) if ln.startswith('== ') else ln
                                           for ln in t.split('\n')))
    unit = os.path.join(root, 'tests/expect/unit-libregions.tests.txt')
    if check and not os.path.exists(unit):
        unit = os.path.join(root, 'tests/expect/unit-jlib.tests.txt')
    if os.path.exists(unit):
        rewrite(unit, lambda t: rekey_records(t.replace('(unit-jlib.tests)', '(unit-libregions.tests)', 1),
                                              lambda k: re.sub(r'^unit jlib\.tests/', 'unit libregions.tests/', k)))
    fmt = os.path.join(root, 'tests/expect/fmt-repo.txt')
    if os.path.exists(fmt):
        names = dict((f'fmt klk/{old}.kl', f'fmt klk/{new}.kl') for old, new in MODULES)
        rewrite(fmt, lambda t: rekey_records(t, lambda k: names.get(k, k)) if any(f'== {k}\n' in t for k in names) else t)

    for ln in todo:
        print(ln)
    if check:
        print('rename_p9b.py: ' + (f'{len(todo)} change(s) to make' if todo else 'renamed'))
        return 1 if todo else 0
    print(f'rename_p9b.py: {len(todo)} change(s)')
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
