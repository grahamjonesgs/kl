"""The oracle's `sigs` form (SH2a1, SH2a2): `klc dump-hir --sigs` against
`klk dump-hir --sigs`, item by item.

klk takes the trait step since SH2a2, and leaves nothing pending since
SH6s-3 (its `pending WHY LABEL` lines, and the excuses they gave here, are
gone: such a line now differs from klc's). The comparison is per item, keyed
by name (decided by Claude, for Graham to review):

- a declared struct or enum (`span` not `-`), a function (`fnsig`, its
  `fnregions`), a global (`globalsig`), a type parameter (`param`, keyed by
  its canonical name), a device and a register: the same line on both sides,
  less the leading id;
- the instances (struct or enum lines with `span -`) and the `impl` lines:
  the same, in klc's order, ids and all;
- the methods, the name tables (`struct-id` ... `impl-params`), `main`,
  `layouts_ready`, `expansion_edges`, `broken`: the same;
- the traits, the `impl`s' tables (`trait-table`, `trait-multi`,
  `assumption`, `value`, `proj`, `lang`, `trait-id`, `impl-id`,
  `where_spans`, `proj_stops`, `asserted`, ...): the same;
- the diagnostics (the SH2a1 built review's MAJOR 1) exactly, in klc's
  order and count, the rendered text too;
- `bound-refs`: each parameter's traits with their written bounds, spans
  and all (the SH2a2 review's NIT 4), as any other line;
- the LT2u marks, `j_lazy` and the promoted entries over klk's types, in
  klc's order; `f8` and the layouts exactly;
- not compared: `table` (klc's raw `{:?}` of its tables, by number), and
  check's (`admitted`, `own_list`, `linux_lib`).
"""
import re

QS = r'"(?:[^"\\]|\\.)*"'
FNSIG = re.compile(r'^fnsig \d+ (' + QS + r') (.*)$')
FNREG = re.compile(r'^fnregions \d+ (' + QS + r') (.*)$')
GLOBAL = re.compile(r'^globalsig \d+ (' + QS + r') (.*)$')
METHOD = re.compile(r'^method (.*) (' + QS + r') (\S+)$')
FUNCID = re.compile(r'^func-id (' + QS + r') (\d+)$')
TYPE = re.compile(r'^(struct|enum) (.*?) name (' + QS + r') (.*) span (\S+)$')
MARKS = re.compile(r'^marks lt2u structs (\[.*?\]) enums (\[.*?\]) j_lazy (\[.*?\]) promoted (\[.*?\])$')
LAYOUT = re.compile(r'^layout (.*?) (?:generic|size \d+ .*)$')
SKIP = ('table', 'admitted', 'own_list', 'linux_lib')


def unq(s):
    return s[1:-1]


def parse(text):
    """(the sigs lines, the diagnostics lines, the modules)."""
    lines = text.decode(errors='replace').split('\n')
    body, diags, mods = [], [], []
    part = 0
    for l in lines:
        if l == 'diagnostics':
            part = 1
            continue
        if l.startswith('phases '):
            break
        if part == 1:
            if l:
                diags.append(l)
            continue
        if l.startswith('module '):
            m = re.match(r'^module ' + QS + r' (\d+) (lib|own)$', l)
            if m:
                mods.append((int(m.group(1)), m.group(2) == 'lib'))
            continue
        if l.startswith('file ') or l == 'sigs' or not l:
            continue
        body.append(l)
    return body, diags, mods


class Side:
    def __init__(self, body):
        self.types = {}
        self.insts = set()
        self.fns = {}
        self.fn_ids = {}
        self.regions = {}
        self.globals = {}
        self.params = {}
        self.methods = []
        self.func_ids = {}
        self.tables = []
        self.devices = []
        self.rest = []
        self.edges = []
        self.broken = []
        self.f8 = None
        self.marks = None
        # (`--layouts`' lines, SH3a0: klc's own sizes, alignments and
        # offsets; in order, and by type.)
        self.layout_list = []
        self.layouts = {}
        # (A trait's block, by name, and an `impl`'s line, by key.)
        self.traits = {}
        self.impls = {}
        # (In klc's order.)
        self.impl_list = []
        self.inst_list = []
        skipping = False
        block = None
        for l in body:
            if l.startswith(' '):
                if block is not None:
                    block.append(l)
                elif not skipping:
                    self.rest.append(l)
                continue
            kind = l.split(' ', 1)[0]
            skipping = kind in SKIP
            block = None
            if kind == 'trait':
                m = re.match(r'^trait \d+ (' + QS + ')', l)
                if m:
                    block = [l]
                    self.traits[unq(m.group(1))] = block
                    continue
            if kind == 'impl':
                m = re.search(r' key (\d+) ', l)
                if m:
                    # (A derived `impl` has key 0: keyed by its trait and
                    # type instead, the SH2a2 review's MAJOR 1.)
                    d = re.match(r'^impl \d+ (.*?) head ', l) if ' derived true ' in l else None
                    self.impls[('derived ' + d.group(1)) if d else m.group(1)] = l
                    self.impl_list.append(l)
                    continue
            m = TYPE.match(l)
            if m and kind in ('struct', 'enum'):
                if m.group(5) == '-':
                    self.insts.add(l)
                    self.inst_list.append(l)
                else:
                    self.types[(kind, unq(m.group(3)))] = l
                continue
            m = FNSIG.match(l)
            if m:
                k = unq(m.group(1))
                self.fn_ids[l.split(' ')[1]] = k
                self.fns[k] = m.group(2)
                continue
            m = FNREG.match(l)
            if m:
                self.regions[unq(m.group(1))] = m.group(2)
                continue
            m = GLOBAL.match(l)
            if m:
                self.globals[unq(m.group(1))] = m.group(2)
                continue
            if kind == 'param':
                head, _, tail = l.partition(' written ')
                self.params[head.split(' ', 2)[2]] = ' written ' + tail
                continue
            m = METHOD.match(l)
            if m:
                self.methods.append((m.group(1), m.group(2), m.group(3)))
                continue
            m = FUNCID.match(l)
            if m:
                self.func_ids[unq(m.group(1))] = m.group(2)
                continue
            if kind in ('device', 'reg'):
                self.devices.append(l)
            elif kind in ('struct-id', 'enum-id', 'device-id', 'global-id', 'impl-params'):
                self.tables.append(l)
            elif kind in SKIP:
                continue
            elif kind == 'layout':
                m = LAYOUT.match(l)
                self.layout_list.append(l)
                if m:
                    self.layouts[m.group(1)] = l
            elif kind == 'f8':
                self.f8 = l.split(' ')[1] == 'true'
            elif kind == 'marks':
                m = MARKS.match(l)
                if m:
                    self.marks = [re.findall(QS, m.group(i)) for i in range(1, 5)]
            elif kind == 'broken':
                self.broken = [unq(x) for x in re.findall(QS, l)]
            elif kind == 'expansion_edges':
                self.edges = re.findall(QS, l)
            else:
                self.rest.append(l)


def compare(klc_out, klk_out):
    """The differences, as lines (empty: the same)."""
    b1, d1, _ = parse(klc_out)
    b2, d2, _ = parse(klk_out)
    c, k = Side(b1), Side(b2)
    out = []
    # Declared types.
    for key in sorted(set(c.types) | set(k.types)):
        x, y = c.types.get(key), k.types.get(key)
        if x != y:
            out.append(f'{key[0]} {key[1]}:\n    klc: {x}\n    klk: {y}')
    # (The instances both ways, in klc's order, so their ids too; the
    # SH2a2 review's MINOR 1.)
    for x, y in diff_lists(c.inst_list, k.inst_list):
        out.append(f'instance:\n    klc: {x}\n    klk: {y}')
    # Functions.
    for key in sorted(set(c.fns) | set(k.fns)):
        x, y = c.fns.get(key), k.fns.get(key)
        if x != y:
            out.append(f'fnsig {key}:\n    klc: {x}\n    klk: {y}')
            continue
        x, y = c.regions.get(key), k.regions.get(key)
        if x != y:
            out.append(f'fnregions {key}:\n    klc: {x}\n    klk: {y}')
    for key in sorted(set(c.globals) | set(k.globals)):
        x, y = c.globals.get(key), k.globals.get(key)
        if x != y:
            out.append(f'globalsig {key}:\n    klc: {x}\n    klk: {y}')
    for key in sorted(set(c.params) | set(k.params)):
        x, y = c.params.get(key), k.params.get(key)
        if x != y:
            out.append(f'param {key}:\n    klc: {x}\n    klk: {y}')
    # The traits and the `impl`s (every `impl` line in klc's order, ids and
    # all).
    for name in sorted(set(c.traits) | set(k.traits)):
        x, y = c.traits.get(name), k.traits.get(name)
        if x != y:
            for xl, yl in diff_lists(x or [], y or []):
                out.append(f'trait {name}:\n    klc: {xl}\n    klk: {yl}')
    for x, y in diff_lists(c.impl_list, k.impl_list):
        out.append(f'impl:\n    klc: {x}\n    klk: {y}')

    def methods(s):
        return sorted(f'method {o} {n} {f}' for o, n, f in s.methods)

    for x, y in diff_lists(methods(c), methods(k)):
        out.append(f'method:\n    klc: {x}\n    klk: {y}')

    def fids(s):
        return sorted(f'func-id {n} {s.fn_ids.get(i, "#" + i)}' for n, i in s.func_ids.items())

    for x, y in diff_lists(fids(c), fids(k)):
        out.append(f'func-id:\n    klc: {x}\n    klk: {y}')
    for name, xs, ys in (('table', c.tables, k.tables), ('device', c.devices, k.devices), ('line', c.rest, k.rest)):
        for x, y in diff_lists(xs, ys):
            out.append(f'{name}:\n    klc: {x}\n    klk: {y}')
    for x, y in diff_lists(c.broken, k.broken):
        out.append(f'broken:\n    klc: {x}\n    klk: {y}')
    for x, y in diff_lists(c.edges, k.edges):
        out.append(f'expansion_edges:\n    klc: {x}\n    klk: {y}')
    # R1's a1 answers (the SH2a1 built review's MINOR 2): the LT2u marks
    # and `j_lazy`/`promoted` over the types klk has (klc's trait steps make
    # more instances), in klc's order; the F8 flag exactly.
    ktypes = {x.split(' name ', 1)[0].split(' ', 1)[1] for x in k.insts} | {l.split(' name ', 1)[0].split(' ', 1)[1] for l in k.types.values()}
    names = ('lt2u structs', 'lt2u enums', 'j_lazy', 'promoted')
    if c.marks is None or k.marks is None:
        if c.marks != k.marks:
            out.append(f'marks:\n    klc: {c.marks}\n    klk: {k.marks}')
    else:
        for i, nm in enumerate(names):
            def name_of(x):
                return unq(x).rsplit(' (', 1)[0] if nm == 'promoted' else unq(x)
            want = [x for x in c.marks[i] if name_of(x) in ktypes]
            if want != k.marks[i]:
                out.append(f'marks {nm}:\n    klc: {want}\n    klk: {k.marks[i]}')
    # The layouts (the SH2a1 built review's MAJOR 2): every line in klc's
    # order.
    for x, y in diff_lists(c.layout_list, k.layout_list):
        out.append(f'layout:\n    klc: {x}\n    klk: {y}')
    if c.f8 != k.f8:
        out.append(f'f8:\n    klc: {c.f8}\n    klk: {k.f8}')
    out += diag_verdict(d1, d2)[0]
    return out


def diag_verdict(d1, d2):
    """The diagnostics' comparison (the design's R3): every one in klc's
    order, count and rendered text included. (Its excuses, a diagnostic in
    an item klk left pending and the held-back "no `main`", went in
    SH6s-3.) (differences, diagnostics compared.)"""
    r1 = d1[:d1.index('rendered')] if 'rendered' in d1 else d1
    n = sum(1 for l in r1 if l.startswith('diag '))
    return ([f'diagnostics:\n    klc: {x}\n    klk: {y}' for x, y in diff_lists(d1, d2)], n)


def diff_lists(xs, ys):
    """The first difference of two lists, if any."""
    for i in range(max(len(xs), len(ys))):
        x = xs[i] if i < len(xs) else None
        y = ys[i] if i < len(ys) else None
        if x != y:
            return [(x, y)]
    return []


def in_lib(mods, rest):
    """Whether a fnsig line's function is in one of klc's libraries."""
    m = re.search(r' span (\d+)-', rest)
    if not m:
        return False
    pos = int(m.group(1))
    base = [lib for b, lib in sorted(mods) if b <= pos]
    return bool(base) and base[-1]


def stats(klc_out, klk_out):
    """How much a comparison compared."""
    b1, d1, _ = parse(klc_out)
    b2, d2, mods = parse(klk_out)
    k = Side(b2)
    _, n = diag_verdict(d1, d2)
    return {
        'fn': len(k.fns),
        'fn_own': sum(1 for f, rest in k.fns.items() if not in_lib(mods, rest)),
        'ty': len(k.types),
        'layout': len(k.layout_list),
        'diag': n,
        'progs': 1,
        'diag_progs': 1 if n else 0,
    }

