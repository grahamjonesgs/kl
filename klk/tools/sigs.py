"""The oracle's `sigs` form (SH2a1): `klc dump-hir --sigs` against `klk
dump-hir --sigs`, item by item.

klk's SH2a1 takes no trait step (design R1): whatever a trait step would
decide is pending (`pending a2 LABEL`, or `pending const LABEL` for a
non-literal array length), and so its numbering of the instances, the
functions and the parameters differs from klc's. So the comparison is per
item, keyed by name, not of the whole output (decided by Claude, for Graham
to review):

- a declared struct or enum (`span` not `-`), a function (`fnsig`, its
  `fnregions`), a global (`globalsig`), a type parameter (`param`, keyed by
  its canonical name), a device and a register: the same line on both sides,
  less the leading id; an item klk lists as pending is not compared;
- klc's trait items (`trait_fn decl ...`, and the parameters of traits and
  trait impls) aren't klk's: klc's are not compared;
- an instance (a struct or enum line with `span -`): klk's must be among
  klc's (a trait step makes more of them);
- the methods, the name tables (`struct-id` ... `impl-params`), `main`,
  `layouts_ready`, `expansion_edges`: the same, less the entries of pending
  or trait functions; `broken` too, less the trait impls' methods;
- the diagnostics: the same, unless the program has a pending item of its
  own (not of klc's libraries: `pending WHY own LABEL`), when klk's must be
  among klc's (a trait step's refusal may leave a later step quiet);
- klc's trait tables (`trait`, `impl`, `assoc`, `table`, ...) are not
  compared.
"""
import re

QS = r'"(?:[^"\\]|\\.)*"'
FNSIG = re.compile(r'^fnsig \d+ (' + QS + r') (.*)$')
FNREG = re.compile(r'^fnregions \d+ (' + QS + r') (.*)$')
GLOBAL = re.compile(r'^globalsig \d+ (' + QS + r') (.*)$')
METHOD = re.compile(r'^method (.*) (' + QS + r') (\S+)$')
FUNCID = re.compile(r'^func-id (' + QS + r') (\d+)$')
TYPE = re.compile(r'^(struct|enum) (.*?) name (' + QS + r') (.*) span (\S+)$')
SKIP = ('trait', 'trait-id', 'trait-table', 'impl', 'impl-id', 'assoc', 'table', 'bound-refs', 'proj', 'proj-count', 'proj_stops', 'admitted', 'asserted', 'own_list', 'pending_mixed', 'marks', 'where_spans', 'lang', 'linux_lib', 'f8', 'trait-multi', 'assumption', 'value')


def unq(s):
    return s[1:-1]


def parse(text):
    """(the sigs lines, the diagnostics lines, the pending labels)."""
    lines = text.decode(errors='replace').split('\n')
    body, diags, pend, mods = [], [], [], []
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
        if l.startswith('pending '):
            _, why, whose, label = l.split(' ', 3)
            pend.append((why, label, whose == 'own'))
        elif l.startswith('file ') or l == 'sigs' or not l:
            continue
        else:
            body.append(l)
    return body, diags, pend, mods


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
        skipping = False
        for l in body:
            if l.startswith(' '):
                if not skipping:
                    self.rest.append(l)
                continue
            kind = l.split(' ', 1)[0]
            skipping = kind in SKIP
            m = TYPE.match(l)
            if m and kind in ('struct', 'enum'):
                if m.group(5) == '-':
                    self.insts.add(l)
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
            elif kind == 'broken':
                self.broken = [unq(x) for x in re.findall(QS, l)]
            elif kind == 'expansion_edges':
                self.edges = re.findall(QS, l)
            elif kind == 'layouts_ready':
                # (`headers_ready` is set by a trait step, SH2a2's.)
                self.rest.append(re.sub(r' headers_ready \S+', '', l))
            else:
                self.rest.append(l)


def trait_fn(rest):
    """klc's `trait_fn` field of a fnsig line: `-`, `decl ...` or `impl ...`."""
    m = re.search(r' trait_fn (.*?) wheres ', rest)
    return m.group(1) if m else '-'


def param_owner_skipped(p, pend_fns, trait_fns):
    if 'projection of' in p:
        return True
    m = re.search(r'@\((.*)\)$', p)
    owner = m.group(1) if m else ''
    if owner.startswith(('trait ', 'projection of')):
        return True
    if owner.startswith('fn '):
        k = owner[3:]
        return k in pend_fns or k in trait_fns
    return False


def compare(klc_out, klk_out):
    """The differences, as lines (empty: the same)."""
    b1, d1, _, _ = parse(klc_out)
    b2, d2, pend, mods = parse(klk_out)
    c, k = Side(b1), Side(b2)
    out = []
    pend_fns = {l[6:] for _, l, _ in pend if l.startswith('fnsig ')}
    pend_types = {tuple(l.split(' ', 1)) for _, l, _ in pend if l.startswith(('struct ', 'enum '))}
    pend_globals = {l[10:] for _, l, _ in pend if l.startswith('globalsig ')}
    trait_fns = {key for key, rest in c.fns.items() if trait_fn(rest).startswith('decl')}
    # Declared types.
    for key in sorted(set(c.types) | set(k.types)):
        if key in pend_types:
            continue
        x, y = c.types.get(key), k.types.get(key)
        if x != y:
            out.append(f'{key[0]} {key[1]}:\n    klc: {x}\n    klk: {y}')
    for l in sorted(k.insts - c.insts):
        # (A pending function's parameters may make instances klc's
        # trait step never asks for.)
        if any(f'@(fn {f})' in l for f in pend_fns):
            continue
        out.append(f'instance only klk has: {l}')
    # Functions.
    for key in sorted(set(c.fns) | set(k.fns)):
        if key in pend_fns:
            continue
        x, y = c.fns.get(key), k.fns.get(key)
        if y is None and key in trait_fns:
            continue
        if x != y:
            out.append(f'fnsig {key}:\n    klc: {x}\n    klk: {y}')
            continue
        x, y = c.regions.get(key), k.regions.get(key)
        if x != y:
            out.append(f'fnregions {key}:\n    klc: {x}\n    klk: {y}')
    for key in sorted(set(c.globals) | set(k.globals)):
        if key in pend_globals:
            continue
        x, y = c.globals.get(key), k.globals.get(key)
        if x != y:
            out.append(f'globalsig {key}:\n    klc: {x}\n    klk: {y}')
    for key in sorted(set(c.params) | set(k.params)):
        if param_owner_skipped(key, pend_fns, trait_fns):
            continue
        x, y = c.params.get(key), k.params.get(key)
        # (A bound is a trait step's: SH2a2's.)
        if x is not None and not x.startswith(' written [] bounds Bounds([]) '):
            continue
        if x != y:
            out.append(f'param {key}:\n    klc: {x}\n    klk: {y}')
    skip_fns = pend_fns | trait_fns

    def methods(s):
        return sorted(f'method {o} {n} {f}' for o, n, f in s.methods if f not in skip_fns)

    for x, y in diff_lists(methods(c), methods(k)):
        out.append(f'method:\n    klc: {x}\n    klk: {y}')

    def fids(s):
        return sorted(f'func-id {n} {s.fn_ids.get(i, "#" + i)}' for n, i in s.func_ids.items() if n not in skip_fns)

    for x, y in diff_lists(fids(c), fids(k)):
        out.append(f'func-id:\n    klc: {x}\n    klk: {y}')
    if any(why == 'const' for why, _, _ in pend):
        # (What a constant's value decides is `const`'s.)
        for side in (c, k):
            side.rest = [re.sub(r' early_consts .*', '', l) if l.startswith('layouts_ready ') else l for l in side.rest]
    for name, xs, ys in (('table', c.tables, k.tables), ('device', c.devices, k.devices), ('line', c.rest, k.rest)):
        for x, y in diff_lists(xs, ys):
            out.append(f'{name}:\n    klc: {x}\n    klk: {y}')

    def edges(s):
        # (A trait impl's or trait's edges are a trait step's.)
        return [e for e in s.edges if '(trait ' not in e and 'projection of' not in e and not any(f'@(fn {f})' in e for f in skip_fns)]

    for x, y in diff_lists([b for b in c.broken if b not in skip_fns], [b for b in k.broken if b not in skip_fns]):
        out.append(f'broken:\n    klc: {x}\n    klk: {y}')
    for x, y in diff_lists(edges(c), edges(k)):
        out.append(f'expansion_edges:\n    klc: {x}\n    klk: {y}')
    own_pending = any(own for _, _, own in pend)

    def in_lib(pos):
        base = [lib for b, lib in sorted(mods) if b <= pos]
        return bool(base) and base[-1]

    # (A diagnostic of klc's libraries is of a pending library item: under
    # KLC_NO_I_LIBS=1, say.)
    lib_diag = any(in_lib(int(l.split(' ')[1])) for l in d1 if l.startswith('diag ') and l.split(' ')[1].isdigit())
    own_pending = own_pending or lib_diag
    if own_pending:
        # (The rendered text isn't compared: its diagnostics are.)
        d1 = d1[:d1.index('rendered')] if 'rendered' in d1 else d1
        d2 = d2[:d2.index('rendered')] if 'rendered' in d2 else d2
        for g in groups(d2):
            if g not in groups(d1):
                out.append('diagnostic only klk has:\n    ' + '\n    '.join(g))
    else:
        for x, y in diff_lists(d1, d2):
            out.append(f'diagnostics:\n    klc: {x}\n    klk: {y}')
    return out


def groups(diags):
    gs, cur = [], None
    for l in diags:
        if l.startswith('diag '):
            cur = [l]
            gs.append(cur)
        elif cur is not None:
            cur.append(l)
        else:
            gs.append([l])
    return [tuple(g) for g in gs]


def diff_lists(xs, ys):
    """The first difference of two lists, if any."""
    for i in range(max(len(xs), len(ys))):
        x = xs[i] if i < len(xs) else None
        y = ys[i] if i < len(ys) else None
        if x != y:
            return [(x, y)]
    return []


def stats(klc_out, klk_out):
    """How much a comparison compared."""
    b1, d1, _, _ = parse(klc_out)
    b2, d2, pend, mods = parse(klk_out)
    k = Side(b2)
    pf = {l[6:]: own for _, l, own in pend if l.startswith('fnsig ')}
    pt = [l for _, l, _ in pend if l.startswith(('struct ', 'enum '))]
    own = any(o for _, _, o in pend)
    return {
        'fn': sum(1 for f in k.fns if f not in pf),
        'fn_pend': len(pf),
        'fn_pend_own': sum(1 for o in pf.values() if o),
        'ty': len(k.types) - len(pt),
        'ty_pend': len(pt),
        'diag': 0 if own else sum(1 for l in d2 if l.startswith('diag ')),
        'subset': 1 if own else 0,
    }


def tag_check(klc_out, klk_out, merged):
    """R2's check: each item klk leaves pending must be one whose tags
    (tags.py, from klc's dumps) hold the reason it gives."""
    import tags
    _, _, pend, _ = parse(klk_out)
    if not pend:
        return []
    tagged = {k: t for k, _, t in tags.sigs_tags(klc_out.decode(errors='replace'), merged.decode(errors='replace'))}
    traits = set(re.findall(r'^trait \d+ "((?:[^"\\]|\\.)*)"', klc_out.decode(errors='replace'), re.M))
    out = []
    for why, label, _ in pend:
        kind, _, name = label.partition(' ')
        if kind == 'trait':
            if why != 'a2' or name not in traits:
                out.append(f'pending {why} {label}: klc has no such trait')
            continue
        if kind == 'impl':
            # (An `impl` of a trait is a trait step's.)
            if why != 'a2':
                out.append(f'pending {why} {label}: an impl is a2')
            continue
        key = f'{kind} "{name}"' if kind in ('fnsig', 'globalsig') else label
        t = tagged.get(key)
        if t is None:
            out.append(f'pending {why} {label}: klc has no such item')
        elif why not in t:
            out.append(f'pending {why} {label}: its tags are {sorted(t) or "none"}')
    return out
