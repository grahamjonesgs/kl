"""The oracle's `sigs` form (SH2a1, SH2a2): `klc dump-hir --sigs` against
`klk dump-hir --sigs`, item by item.

klk takes the trait step since SH2a2. What it still leaves is pending
(`pending SH4b LABEL` for a `dyn` type, whose step is SH4b's, or `pending
const LABEL` for a non-literal array length), and a pending item can change
the numbering of the instances, the functions and the parameters. So the
comparison is per item, keyed by name, not of the whole output (decided by
Claude, for Graham to review):

- a declared struct or enum (`span` not `-`), a function (`fnsig`, its
  `fnregions`), a global (`globalsig`), a type parameter (`param`, keyed by
  its canonical name), a device and a register: the same line on both sides,
  less the leading id; an item klk lists as pending is not compared;
- an instance (a struct or enum line with `span -`): klk's must be among
  klc's (a pending item may leave some unmade);
- the methods, the name tables (`struct-id` ... `impl-params`), `main`,
  `layouts_ready`, `expansion_edges`: the same, less the entries of pending
  functions; `broken` too;
- the traits, the `impl`s and their tables (`trait`, `impl`, `trait-table`,
  `trait-multi`, `assumption`, `value`, `proj`, `lang`, `trait-id`,
  `impl-id`, `where_spans`, `proj_stops`, `asserted`, ...): the same;
- the diagnostics, per item (the SH2a1 built review's MAJOR 1): a klc
  diagnostic klk lacks is excused only when it (or a note of it) lies in a
  pending item's extent in klc's merged tree, or is "no `main`", held back
  while an item of the program's own is pending; the rest exactly, in
  klc's order and count;
- `bound-refs`: each parameter's traits with their written bounds, spans
  and all (the SH2a2 review's NIT 4), as any other line;
- the LT2u marks, `j_lazy` and the promoted entries over klk's types, in
  klc's order; `f8` exactly, or klk's `true` implying klc's while an item of
  the program's own is pending (MINOR 2);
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
        # (`--layouts`' lines, SH3a0: klc's own sizes, alignments and
        # offsets; in order, and by type.)
        self.layout_list = []
        self.layouts = {}
        # (A trait's block, by name, and an `impl`'s line, by key.)
        self.traits = {}
        self.impls = {}
        # (In klc's order, for a program with nothing pending.)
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


def param_owner_skipped(p, pend_fns, pend_traits, pend_impls):
    m = re.search(r'@\((?:projection of [^@]*@\()?(fn|trait|trait param|trait impl) ([^)]*)\)', p)
    if not m:
        return False
    owner = m.group(2)
    return owner in {'fn': pend_fns, 'trait': pend_traits, 'trait param': pend_traits, 'trait impl': pend_impls}[m.group(1)]


def compare(klc_out, klk_out, merged=b''):
    """The differences, as lines (empty: the same)."""
    b1, d1, _, _ = parse(klc_out)
    b2, d2, pend, mods = parse(klk_out)
    c, k = Side(b1), Side(b2)
    out = []
    pend_fns = {l[6:] for _, l, _ in pend if l.startswith('fnsig ')}
    pend_types = {tuple(l.split(' ', 1)) for _, l, _ in pend if l.startswith(('struct ', 'enum '))}
    pend_globals = {l[10:] for _, l, _ in pend if l.startswith('globalsig ')}
    pend_traits = {l[6:] for _, l, _ in pend if l.startswith('trait ')}
    pend_impls = {l[5:] for _, l, _ in pend if l.startswith('impl ')}
    # Declared types.
    for key in sorted(set(c.types) | set(k.types)):
        if key in pend_types:
            continue
        x, y = c.types.get(key), k.types.get(key)
        if x != y:
            out.append(f'{key[0]} {key[1]}:\n    klc: {x}\n    klk: {y}')
    if not pend:
        # (Nothing pending: the instances both ways, in klc's order, so
        # their ids too; the SH2a2 review's MINOR 1.)
        for x, y in diff_lists(c.inst_list, k.inst_list):
            out.append(f'instance:\n    klc: {x}\n    klk: {y}')
    for l in sorted(k.insts - c.insts) if pend else []:
        # (Something pending: klk's must be among klc's. A pending item may
        # leave instances unmade, and a pending function's parameters may
        # make instances klc's trait step never asks for.)
        if any(f'@(fn {f})' in l for f in pend_fns):
            continue
        out.append(f'instance only klk has: {l}')
    # Functions.
    for key in sorted(set(c.fns) | set(k.fns)):
        if key in pend_fns:
            continue
        x, y = c.fns.get(key), k.fns.get(key)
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
        if param_owner_skipped(key, pend_fns, pend_traits, pend_impls):
            continue
        x, y = c.params.get(key), k.params.get(key)
        if x != y:
            out.append(f'param {key}:\n    klc: {x}\n    klk: {y}')
    # The traits and the `impl`s.
    for name in sorted(set(c.traits) | set(k.traits)):
        if name in pend_traits:
            continue
        x, y = c.traits.get(name), k.traits.get(name)
        if x != y:
            for xl, yl in diff_lists(x or [], y or []):
                out.append(f'trait {name}:\n    klc: {xl}\n    klk: {yl}')
    if not pend:
        # (Nothing pending: every `impl` line in klc's order, ids and all.)
        for x, y in diff_lists(c.impl_list, k.impl_list):
            out.append(f'impl:\n    klc: {x}\n    klk: {y}')
    for key in sorted(set(c.impls) | set(k.impls), key=str) if pend else []:
        if key in pend_impls:
            continue
        x, y = c.impls.get(key), k.impls.get(key)
        if x != y:
            out.append(f'impl {key}:\n    klc: {x}\n    klk: {y}')
    skip_fns = pend_fns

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
        return [e for e in s.edges if not any(f'@(fn {f})' in e for f in skip_fns)]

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
    # The layouts (the SH2a1 built review's MAJOR 2): every line in klc's
    # order when nothing is pending; else each of klk's as klc's, but those
    # of a pending type or of an instance a pending function makes.
    if not pend:
        for x, y in diff_lists(c.layout_list, k.layout_list):
            out.append(f'layout:\n    klc: {x}\n    klk: {y}')
    else:
        pend_type_names = {n for _, n in pend_types}
        # (The SH2b1 built review's NIT 1: a layout klc has and klk lacks
        # isn't flagged here, since a pending body's types (a `dyn` call's
        # argument tuple) are klc's alone; only the layouts compared are
        # counted, `stats`' `layout`.)
        for name in sorted(k.layouts):
            if skipped_layout(name, pend_type_names, pend_fns):
                continue
            x, y = c.layouts.get(name), k.layouts[name]
            if x != y:
                out.append(f'layout {name}:\n    klc: {x}\n    klk: {y}')
    own_pend = any(o for _, _, o in pend)
    if c.f8 != k.f8 and not (own_pend and c.f8 and not k.f8):
        out.append(f'f8:\n    klc: {c.f8}\n    klk: {k.f8}')
    out += diag_verdict(d1, d2, pend, merged, sites_of(klc_out))[0]
    return out


def skipped_layout(name, pend_type_names, pend_fns):
    """A layout of a pending type, or of an instance a pending function
    makes: not compared."""
    return name.split('<', 1)[0] in pend_type_names or any(f'@(fn {f})' in name for f in pend_fns)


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
        if lab not in labels and not (kind == 'Global' and '*global' in labels):
            continue
        nums = [int(x) for x in re.findall(r'(?:lo|hi): (\d+)', line)]
        if nums:
            out.append((min(nums), max(nums)))
    return out


# The klc files klk ports (SH2a1, SH2a2): a diagnostic made in one of them
# is klk's to make, so a note in a pending item doesn't excuse it (the
# SH2a1 fix check's MINOR 5).
PORTED = ('src/names.rs', 'src/names/regions.rs', 'src/names/traits.rs', 'src/names/dyntrait.rs', 'src/dynobj.rs', 'src/attrs.rs', 'src/cdata.rs', 'src/device.rs', 'src/types.rs', 'src/cabi.rs', 'src/gtraits.rs', 'src/check/ops.rs')


def sites_of(klc_out):
    """klc's `sites` section: each diagnostic's file, in push order."""
    t = klc_out.decode(errors='replace') if isinstance(klc_out, bytes) else klc_out
    k = t.rfind('\nsites\n')
    if k < 0:
        return None
    return [f for f, _ in re.findall(r'^site \d+ (\S+):(\d+)$', t[k:], re.M)]


def diag_verdict(d1, d2, pend, merged, sites=None):
    """The diagnostics' comparison (the design's R3, the SH2a1 built
    review's MAJOR 1): a diagnostic of klc's that klk lacks is excused only
    when it lies in an item klk lists as pending (its extent in klc's merged
    tree), or is "no `main`", which klk holds back while an item of the
    program's own is pending, or (made outside the files klk ports, by klc's
    `sites`) has a note in a pending item or lies in a top-level `let` while
    a `const` item is pending; every other one is compared in klc's order,
    count included. (differences, diagnostics compared, excused.)"""
    labels = {l for _, l, _ in pend}
    own_pending = any(o for _, _, o in pend)
    ext = extents(merged, labels)
    # (A top-level `let` a pending `const` item's length evaluates.)
    gext = extents(merged, {'*global'}) if any(w == 'const' for w, _, _ in pend) else []

    def excusable(g, site):
        f = g[0].split(' ')
        lo, hi = int(f[1]), int(f[2])
        if lo == 0 and hi == 0 and NO_MAIN in g[0]:
            return own_pending
        inside = lambda spans, ex: any(a <= x and y <= b + 1 for x, y in spans for a, b in ex)
        if inside([(lo, hi)], ext):
            return True
        # (The SH2a1 fix check's MINOR 5 and NIT 7: a diagnostic made where
        # klk doesn't port (check.rs's constants, at an array length's
        # constant) is excused through a note in a pending item, or at a
        # top-level `let` while a `const` item is pending; one made in a
        # file klk ports, or of unknown site, only by its own span.)
        if site is None or site in PORTED:
            return False
        notes = [(int(m.group(1)), int(m.group(2))) for m in (re.match(r'^  note (\d+) (\d+) ', l) for l in g[1:]) if m]
        return inside(notes, ext) or inside([(lo, hi)], gext)

    r1 = d1[:d1.index('rendered')] if 'rendered' in d1 else d1
    r2 = d2[:d2.index('rendered')] if 'rendered' in d2 else d2
    g1, g2 = groups(r1), groups(r2)
    left = list(g2)
    keep1, excused = [], 0
    site = {}
    k = 0
    for i, g in enumerate(g1):
        if g[0].startswith('diag '):
            site[i] = sites[k] if sites is not None and k < len(sites) else None
            k += 1
    ok1 = [g[0].startswith('diag ') and excusable(g, site[i]) for i, g in enumerate(g1)]
    for i, g in enumerate(g1):
        if ok1[i]:
            if g in left:
                left.remove(g)
            else:
                excused += 1
            continue
        keep1.append(g)
    # (klk's own diagnostics of a pending item that klc has too are taken
    # out above; any other klk diagnostic is compared.)
    keep2 = [g for g in g2 if not (g[0].startswith('diag ') and any(ok1[i] for i, x in enumerate(g1) if x == g))]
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
    _, n, excused = diag_verdict(d1, d2, pend, merged, sites_of(klc_out))
    return {
        'fn': sum(1 for f in k.fns if f not in pf),
        'fn_pend': len(pf),
        'fn_pend_own': sum(1 for o in pf.values() if o),
        'fn_own': sum(1 for f, rest in k.fns.items() if f not in pf and not in_lib(mods, rest)) + sum(1 for o in pf.values() if o),
        'ty': len(k.types) - len(pt),
        'ty_pend': len(pt),
        'layout': len(k.layout_list) if not pend else sum(1 for nm in k.layouts if not skipped_layout(nm, {l.split(' ', 1)[1] for l in pt}, set(pf))),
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
    out = []
    mt = merged.decode(errors='replace')
    for why, label, _ in pend:
        kind, _, name = label.partition(' ')
        if kind in ('trait', 'impl'):
            # (A trait or `impl` is pending when it writes a trait object
            # (SH4b's) or a non-literal array length (`const`'s).)
            if kind == 'trait':
                m = re.search(r'^item Trait\(TraitDecl \{ name: Ident \{ name: "' + re.escape(name) + r'".*$', mt, re.M)
            else:
                m = re.search(r'^item Impl\(ImplDecl \{ id: ' + re.escape(name) + r', .*$', mt, re.M)
            src = m.group(0) if m else ''
            ok = {'SH4b': 'kind: Object(' in tags.no_bodies(src), 'const': bool(tags.NONLIT_LEN.search(src))}.get(why, False)
            if not ok:
                out.append(f'pending {why} {label}: klc\'s item holds no such reason')
            continue
        key = f'{kind} "{name}"' if kind in ('fnsig', 'globalsig') else label
        t = tagged.get(key)
        if t is None:
            out.append(f'pending {why} {label}: klc has no such item')
        elif why not in t:
            out.append(f'pending {why} {label}: its tags are {sorted(t) or "none"}')
    return out
