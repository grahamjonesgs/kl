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
MARKS = re.compile(r'^marks lt2u structs (\[.*?\]) enums (\[.*?\]) j_lazy (\[.*?\]) promoted (\[.*?\])$')
SKIP = ('trait', 'trait-id', 'trait-table', 'impl', 'impl-id', 'assoc', 'table', 'bound-refs', 'proj', 'proj-count', 'proj_stops', 'admitted', 'asserted', 'own_list', 'pending_mixed', 'where_spans', 'lang', 'linux_lib', 'trait-multi', 'assumption', 'value')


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
        self.f8 = None
        self.marks = None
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


def compare(klc_out, klk_out, merged=b''):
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
    # R1's a1 answers (the SH2a1 built review's MINOR 2): the LT2u marks
    # and `j_lazy`/`promoted` over the types klk has (klc's trait steps make
    # more instances), in klc's order; the F8 flag exactly unless an item
    # of the program's own is pending (then klk's `true` must be klc's).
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
    own_pend = any(o for _, _, o in pend)
    if c.f8 != k.f8 and not (own_pend and c.f8 and not k.f8):
        out.append(f'f8:\n    klc: {c.f8}\n    klk: {k.f8}')
    out += diag_verdict(d1, d2, pend, merged)[0]
    return out


ITEM = re.compile(r'^item (\w+)\(\w+ \{ (?:id: (\d+), )?(?:name: Ident \{ name: (' + QS + '))?')
NO_MAIN = 'the program has no `main` function'


def extents(merged, labels):
    """The extents of klk's pending items in klc's merged tree (`dump-ast
    --merged`): (lo, hi) of every span in the item's line."""
    out = []
    if not labels:
        return out
    for line in merged.decode(errors='replace').split('\n'):
        m = ITEM.match(line)
        if not m:
            continue
        kind, iid, name = m.group(1), m.group(2), m.group(3)
        name = unq(name) if name else None
        lab = {'Struct': f'struct {name}', 'Enum': f'enum {name}', 'Fn': f'fnsig {name}', 'Impl': f'impl {iid}', 'Trait': f'trait {name}', 'Global': f'globalsig {name}'}.get(kind)
        if lab not in labels and not (kind in ('Struct', 'Enum') and f'derive {name}' in labels):
            continue
        nums = [int(x) for x in re.findall(r'(?:lo|hi): (\d+)', line)]
        if nums:
            out.append((min(nums), max(nums)))
    return out


def diag_verdict(d1, d2, pend, merged):
    """The diagnostics' comparison (the design's R3, the SH2a1 built
    review's MAJOR 1): a diagnostic of klc's that klk lacks is excused only
    when it lies in an item klk lists as pending (its extent in klc's merged
    tree), or is "no `main`", which klk holds back while an item of the
    program's own is pending; every other one is compared in klc's order,
    count included. (differences, diagnostics compared, excused.)"""
    labels = {l for _, l, _ in pend}
    own_pending = any(o for _, _, o in pend)
    ext = extents(merged, labels)

    def excusable(g):
        f = g[0].split(' ')
        lo, hi = int(f[1]), int(f[2])
        if lo == 0 and hi == 0 and NO_MAIN in g[0]:
            return own_pending
        # (Its span, or a note's: an array length's constant is reported
        # where the constant is, with a note in the pending item.)
        spans = [(lo, hi)] + [(int(m.group(1)), int(m.group(2))) for m in (re.match(r'^  note (\d+) (\d+) ', l) for l in g[1:]) if m]
        return any(a <= x and y <= b + 1 for x, y in spans for a, b in ext)

    r1 = d1[:d1.index('rendered')] if 'rendered' in d1 else d1
    r2 = d2[:d2.index('rendered')] if 'rendered' in d2 else d2
    g1, g2 = groups(r1), groups(r2)
    left = list(g2)
    keep1, excused = [], 0
    for g in g1:
        if g[0].startswith('diag ') and excusable(g):
            if g in left:
                left.remove(g)
            else:
                excused += 1
            continue
        keep1.append(g)
    # (klk's own diagnostics of a pending item that klc has too are taken
    # out above; any other klk diagnostic is compared.)
    keep2 = [g for g in g2 if not (g[0].startswith('diag ') and excusable(g) and g in g1)]
    n = sum(1 for g in keep1 if g[0].startswith('diag '))
    if not excused and keep1 == g1 and keep2 == g2:
        # (Nothing excused: the rendered text is compared too.)
        return ([f'diagnostics:\n    klc: {x}\n    klk: {y}' for x, y in diff_lists(d1, d2)], n, 0)
    return ([f'diagnostics:\n    klc: {x}\n    klk: {y}' for x, y in diff_lists(['\n'.join(g) for g in keep1], ['\n'.join(g) for g in keep2])], n, excused)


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


def in_lib(mods, rest):
    """Whether a fnsig line's function is in one of klc's libraries."""
    m = re.search(r' span (\d+)-', rest)
    if not m:
        return False
    pos = int(m.group(1))
    base = [lib for b, lib in sorted(mods) if b <= pos]
    return bool(base) and base[-1]


def stats(klc_out, klk_out, merged=b''):
    """How much a comparison compared."""
    b1, d1, _, _ = parse(klc_out)
    b2, d2, pend, mods = parse(klk_out)
    k = Side(b2)
    pf = {l[6:]: own for _, l, own in pend if l.startswith('fnsig ')}
    pt = [l for _, l, _ in pend if l.startswith(('struct ', 'enum '))]
    _, n, excused = diag_verdict(d1, d2, pend, merged)
    return {
        'fn': sum(1 for f in k.fns if f not in pf),
        'fn_pend': len(pf),
        'fn_pend_own': sum(1 for o in pf.values() if o),
        'fn_own': sum(1 for f, rest in k.fns.items() if f not in pf and not in_lib(mods, rest)) + sum(1 for o in pf.values() if o),
        'ty': len(k.types) - len(pt),
        'ty_pend': len(pt),
        'diag': n,
        'excused': excused,
        'no_main_held': 1 if any(NO_MAIN in l for l in d1) and not any(NO_MAIN in l for l in d2) else 0,
        'excused_progs': 1 if excused else 0,
        'progs': 1,
        'diag_progs': 1 if n else 0,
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
    impls = set(re.findall(r'^impl-id (\d+) \d+$', klc_out.decode(errors='replace'), re.M))
    mt = merged.decode(errors='replace')
    out = []
    for why, label, _ in pend:
        kind, _, name = label.partition(' ')
        if kind == 'trait':
            if why != 'a2' or name not in traits:
                out.append(f'pending {why} {label}: klc has no such trait')
            continue
        if kind == 'impl':
            # (An `impl` of a trait is a trait step's: one klc has.)
            if why != 'a2' or name not in impls:
                out.append(f'pending {why} {label}: klc has no such impl (or it isn\'t a2)')
            continue
        if kind == 'derive':
            # (A struct's or enum's derives are a trait step's.)
            src = re.search(r'^item (?:Struct|Enum)\(\w+ \{ name: Ident \{ name: "' + re.escape(name) + r'".*$', mt, re.M)
            if why != 'a2' or not src or not re.search(r'Attr \{ name: Ident \{ name: "derive"', src.group(0)):
                out.append(f'pending {why} {label}: klc\'s item has no derive')
            continue
        key = f'{kind} "{name}"' if kind in ('fnsig', 'globalsig') else label
        t = tagged.get(key)
        if t is None:
            out.append(f'pending {why} {label}: klc has no such item')
        elif why not in t:
            out.append(f'pending {why} {label}: its tags are {sorted(t) or "none"}')
    return out
