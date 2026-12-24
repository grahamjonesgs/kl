#!/usr/bin/env python3
"""Lists klk's `pub` items that no other module uses (SELF_HOSTING_PLAN §139, FX2).

`dead_code` (klc lint) looks only at private functions; in a program an unused `pub` item is dead
too. This reads klk/*.kl as text: each top-level `pub fn|struct|enum|let|var|trait NAME` of module
M, each `pub fn NAME` in an inherent `impl` (a method), and each `pub NAME: T` in a struct or
union (a field: PF2, §155; klk has none before the flag day, PF3), and looks for its users with comments
and string contents left out:

- another module: `M.NAME`, or NAME in a `use M.{...}` (a top-level item); `.NAME` or `T.NAME` (a
  method, by name alone: any method of that name anywhere counts); `.NAME`, or `NAME:`, `NAME,`,
  `NAME }` or `NAME ..` (a literal's or a pattern's; a parameter's or a variable's too), for a field, by name
  alone likewise;
- its own module: NAME as a word anywhere but at its definition (`.NAME` or `Self.NAME` for a
  method).

The users searched are klk/*.kl and lib/*.kl (klk/tools.kl and klk/main.kl are modules like the
others). Each item gets a verdict:

    unused   no user at all: delete it
    local    only its own module uses it: drop `pub` (a field nothing but its declaration names is
             `unused`; one only built, never read, is `local` or `used`)
    shown    a struct or enum only its own module names, but a pub item of the module shows it
             (a pub function's signature, a pub type's fields or variants, a pub global's type):
             it stays pub, since the compiler refuses a private type there
    tool-    (before `unused` or `local`) a tool script, a test or a document names it as
             `M.NAME`, `M:NAME` (a site key; a method's too) or `.NAME` (after any receiver; klk/tools/*, klk/ARCHITECTURE.md,
             tests/, bootstrap/, docs/): look before changing

A module's parts (`part of M;`) are the module: a use from a part is its own module's.

Text, not the compiler's index: a name that collides with another word is counted as used, so the
error is always on the side of keeping an item. The compiler then judges what was changed (a
`pub` dropped from an item another module needs is an error; a function left unused is
`dead_code`).

usage: klk/tools/unusedpub.py [--skip FILE.kl,...] [--all]
  --skip  files not to report on (their items are still searched as users); the generated
          libtext.kl, unicode.kl and debugesc.kl are always skipped
  --all   print the items other modules use too, and the shown ones

Output: a line per item, `VERDICT KIND MODULE.[TYPE.]NAME FILE:LINE [named in ...]`, then the
counts on stderr.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from klpaths import REPO  # noqa: E402

GENERATED = {'libtext.kl', 'unicode.kl', 'debugesc.kl'}
FROZEN = {'klk-sources.txt'}  # tests/fmtmut's frozen copy of klk (frozen.py)
CHAR = re.compile(r"'(\\[^'\n]{1,10}|[^'\\\n])'")


def strip(text):
    """`text` with each comment and the contents of each string and char literal blanked (the
    lines and columns kept)."""
    out = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c == '/' and text.startswith('//', i):
            j = text.find('\n', i)
            j = n if j < 0 else j
            out.append(' ' * (j - i))
            i = j
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == '\\' else 1
            body = text[i + 1:j]
            out.append('"' + re.sub(r'[^\n]', ' ', body) + '"')
            i = j + 1
        elif c == "'" and CHAR.match(text, i):
            m = CHAR.match(text, i)
            out.append("'" + ' ' * (len(m.group(0)) - 2) + "'")
            i = m.end()
        else:
            out.append(c)
            i += 1
    return ''.join(out)


ITEM = re.compile(r'^pub (fn|struct|enum|let|var|trait) ([A-Za-z_][A-Za-z0-9_]*)', re.M)
IMPL = re.compile(r'^impl(?:<[^>]*>)? ([^{]*)\{', re.M)
STRUCT = re.compile(r'^(?:pub )?(?:struct|union) ([A-Za-z_][A-Za-z0-9_]*)[^{;]*\{', re.M)
FIELD = re.compile(r'(?<=[\s{,])pub ([A-Za-z_][A-Za-z0-9_]*)\s*:')
FIELD_USE = re.compile(r'(?:\.([A-Za-z_][A-Za-z0-9_]*)|(?<![.\w])([A-Za-z_][A-Za-z0-9_]*)(?=\s*(?::|,|\}|\.\.)))')
METHOD = re.compile(r'^\s+pub fn ([A-Za-z_][A-Za-z0-9_]*)', re.M)
USE = re.compile(r'^\s*use ([a-z_][a-z0-9_]*)\.\{([^}]*)\}', re.M)


def items(text):
    """(kind, name, impl type or None, offset) of each `pub` item of a stripped module text."""
    found = [(k, nm, None, m.start()) for m in ITEM.finditer(text) for k, nm in [m.groups()]]
    for m in IMPL.finditer(text):
        head = m.group(1).strip()
        if ' for ' in head:
            continue  # a trait's methods: the trait decides who calls them
        ty = re.match(r'[A-Za-z_][A-Za-z0-9_]*', head).group(0)
        # the impl's body: to the `}` at column 0
        end = text.find('\n}', m.end())
        end = len(text) if end < 0 else end
        for mm in METHOD.finditer(text, m.end(), end):
            found.append(('method', mm.group(1), ty, mm.start(1)))
    for m in STRUCT.finditer(text):
        for f in FIELD.finditer(text, m.end() - 1, body_end(text, m.end() - 1)):
            found.append(('field', f.group(1), m.group(1), f.start(1)))
    return found


def body_end(text, at):
    """The offset after the `}` of the `{` at `at` in a stripped module text."""
    depth = 0
    for i in range(at, len(text)):
        if text[i] == '{':
            depth += 1
        elif text[i] == '}':
            depth -= 1
            if depth == 0:
                return i + 1
    return len(text)


def shows(kind, text, at):
    """What the pub item at `at` of a stripped module text shows other modules: a function's
    signature line, a global's line, a struct's or enum's body."""
    line_end = text.find('\n', at)
    line_end = len(text) if line_end < 0 else line_end
    if kind in ('struct', 'enum'):
        end = text.find('\n}', at)
        return text[at:len(text) if end < 0 else end]
    return text[at:line_end]


def main(argv):
    skip = set(GENERATED)
    show_all = False
    i = 0
    while i < len(argv):
        if argv[i] == '--skip':
            skip |= set(argv[i + 1].split(','))
            i += 2
        elif argv[i] == '--all':
            show_all = True
            i += 1
        else:
            sys.exit(__doc__)
    srcs = {}
    for d in ('klk', 'lib'):
        for f in sorted(os.listdir(os.path.join(REPO, d))):
            if f.endswith('.kl'):
                srcs[os.path.join(d, f)] = strip(open(os.path.join(REPO, d, f), encoding='utf-8').read())
    module = {}  # file -> its module: its own name, or X for a part (`part of X;`)
    parts = {}  # (directory, module) -> its files
    for path, t in srcs.items():
        m = re.match(r'\s*part of ([a-z_][a-z0-9_]*);', t)
        module[path] = m.group(1) if m else os.path.basename(path)[:-3]
        parts.setdefault((path.split('/')[0], module[path]), set()).add(path)
    imported = {}  # (module, name) -> files whose `use M.{..}` names it, or that write M.NAME
    dotted = {}  # name -> files that write `.NAME` (a method's users, by name)
    fielded = {}  # name -> {file: count of FIELD_USE's matches} (a field's users, by name)
    words = {}  # file -> {word: count}
    for path, t in srcs.items():
        for m in USE.finditer(t):
            for nm in re.split(r'\s*,\s*', m.group(2).strip()):
                if nm:
                    imported.setdefault((m.group(1), nm), set()).add(path)
        for m in re.finditer(r'\b([a-z_][a-z0-9_]*)\.([A-Za-z_][A-Za-z0-9_]*)', t):
            imported.setdefault((m.group(1), m.group(2)), set()).add(path)
        for m in re.finditer(r'\.([A-Za-z_][A-Za-z0-9_]*)', t):
            dotted.setdefault(m.group(1), {})
            dotted[m.group(1)][path] = dotted[m.group(1)].get(path, 0) + 1
        for m in FIELD_USE.finditer(t):
            u = fielded.setdefault(m.group(1) or m.group(2), {})
            u[path] = u.get(path, 0) + 1
        w = {}
        for m in re.finditer(r'(?<![.\w])([A-Za-z_][A-Za-z0-9_]*)', t):
            w[m.group(1)] = w.get(m.group(1), 0) + 1
        words[path] = w
    named = {}  # `M.NAME`, `M:NAME` (a site key) or `.NAME` -> the files outside klk/*.kl and lib/*.kl that write it
    for top in ('klk/tools', 'klk/ARCHITECTURE.md', 'tests', 'bootstrap', 'docs'):
        for root, _, files in os.walk(os.path.join(REPO, top)) if not top.endswith('.md') else [(REPO, [], [top])]:
            if '/target' in root or '/expect' in root or '/frozen' in root:
                continue
            for f in files:
                fp = os.path.join(root, f)
                if f in FROZEN or not f.endswith(('.py', '.sh', '.rs', '.txt', '.md', '.kl')) or os.path.getsize(fp) > 4_000_000:
                    continue
                try:
                    t = open(fp, encoding='utf-8').read()
                except UnicodeDecodeError:
                    continue
                # `M.NAME`, `M:NAME`, and every `.NAME` (also after a lowercase receiver: `self.NAME`)
                keys = set(re.findall(r'\b[a-z_][a-z0-9_]*[.:][A-Za-z_][A-Za-z0-9_]*', t))
                keys |= {'.' + w for w in re.findall(r'\.([A-Za-z_][A-Za-z0-9_]*)', t)}
                for wd in keys:
                    named.setdefault(wd, []).append(os.path.relpath(fp, REPO))
    found = []  # [verdict, kind, label, where, note, name, module's files, what it shows, impl type]
    for path in sorted(srcs):
        if not path.startswith('klk/') or os.path.basename(path) in skip:
            continue
        mod = module[path]
        own = srcs[path]
        mine = parts[(path.split('/')[0], mod)]
        for kind, nm, ty, at in items(own):
            where = f'{path}:{own.count(chr(10), 0, at) + 1}'
            if kind == 'method':
                users = dotted.get(nm, {})
                outside = sorted(p for p in users if p not in mine)
                inside = sum(users.get(p, 0) for p in mine)
                label = f'{mod}.{ty}.{nm}'
            elif kind == 'field':
                users = fielded.get(nm, {})
                outside = sorted(p for p in users if p not in mine)
                # (Its declaration is one of them.)
                inside = sum(users.get(p, 0) for p in mine) - 1
                label = f'{mod}.{ty}.{nm}'
            else:
                outside = sorted(imported.get((mod, nm), set()) - mine)
                inside = sum(words[p].get(nm, 0) for p in mine) - 1
                label = f'{mod}.{nm}'
            if outside:
                found.append(['used', kind, label, where, ' '.join(outside[:3]), nm, mine, shows(kind, own, at), ty])
                continue
            verdict = 'local' if inside > 0 else 'unused'
            if kind in ('method', 'field'):  # `.NAME`, or the site key `M:NAME` (named after the enclosing function)
                nf = named.get('.' + nm, []) + named.get(mod + ':' + nm, [])
            else:
                nf = named.get(mod + '.' + nm, []) + named.get(mod + ':' + nm, [])
            nf = sorted(set(nf))
            note = 'named in ' + ' '.join(nf[:4]) + (' ...' if len(nf) > 4 else '') if nf else ''
            found.append([verdict, kind, label, where, note, nm, mine, shows(kind, own, at), ty])
    # A struct or enum a staying pub item shows stays pub: to a fixed point, since a type it
    # shows in turn stays too (and an item that goes private shows nothing, nor does a method of
    # a type that isn't pub).
    types = {(min(r[6]), r[5]): r for r in found if r[1] in ('struct', 'enum')}
    while True:
        public = {}
        for r in found:
            if r[0] in ('used', 'shown'):
                if r[1] in ('method', 'field') and types.get((min(r[6]), r[8]), ['local'])[0] not in ('used', 'shown'):
                    continue
                for p in r[6]:
                    public.setdefault(p, []).append(r[7])
        changed = False
        for r in found:
            if r[0] == 'local' and r[1] in ('struct', 'enum'):
                pat = re.compile(r'\b' + re.escape(r[5]) + r'\b')
                if any(pat.search(t) for p in r[6] for t in public.get(p, [])):
                    r[0] = 'shown'
                    changed = True
        if not changed:
            break
    rows = []
    for r in found:
        if r[0] in ('used', 'shown') and not show_all:
            continue
        rows.append((r[0] if r[0] in ('used', 'shown') or not r[4] else 'tool-' + r[0],) + tuple(r[1:5]))
    for r in rows:
        print('\t'.join(r).rstrip())
    counts = {}
    for r in rows:
        counts[r[0]] = counts.get(r[0], 0) + 1
    print('# ' + ', '.join(f'{k} {v}' for k, v in sorted(counts.items())), file=sys.stderr)


if __name__ == '__main__':
    main(sys.argv[1:])
