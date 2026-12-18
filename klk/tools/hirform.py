"""The oracle's `hir` form (SH2b1 on): hook A of `klc dump-hir --digest-builtin`
against klk's, function by function.

- Each function must print klc's block exactly (a built-in module's as the
  same digest).
- The diagnostics pushed while a function was checked (`items`, R3) are
  compared for each function, in order, every field.
- Each top-level variable must print klc's `global` line, and its item's
  diagnostics are compared (SH2b2).
- Hook A's `handler` lines are compared, every one (SH4b5), and each
  handler's item diagnostics (`handler ...`, `pass c_library handlers`).
- Associated constants, the other item passes and the tables are SH2d's:
  not compared yet.

(Until SH6s-3 klk could leave a function, a variable or a handler's body
`pending` on a later step, gated by its klc tags (tags.py); klk prints no
such line since, and one now differs from klc's.)
"""
import re

QS = r'"(?:[^"\\]|\\.)*"'
FN = re.compile(r'^fn (\d+) (' + QS + r')(.*)$')


CLOSURE_ID = re.compile(r'^fn \d+ ')


def parse(text):
    """{id: (key, text)}, the diagnostics (one entry per `diag` with its
    notes and helps), the items [(label, from, to)]."""
    if isinstance(text, bytes):
        text = text.decode(errors='replace')
    lines = text.split('\n')
    fns = {}
    diags = []
    items = []
    part = 0
    cur = None
    for l in lines:
        if part == 0:
            if l == 'hook A':
                part = 1
            continue
        if part == 1 or part == 5:
            if l == 'diagnostics':
                part = 2
                cur = None
                continue
            if l == 'hook B' or part == 5:
                # (Hook B is SH3's: what checking adds after hook A.)
                part = 5
                continue
            m = FN.match(l)
            if m:
                cur = [m.group(2), [l]]
                fns[int(m.group(1))] = cur
            elif l.startswith('  ') and cur is not None:
                cur[1].append(l)
            else:
                cur = None
            continue
        if part == 2:
            if l == 'rendered':
                part = 3
                continue
            if l.startswith('diag '):
                diags.append([l])
            elif l.startswith('  ') and diags:
                diags[-1].append(l)
            continue
        if part == 3:
            if l == 'items':
                part = 4
            continue
        if part == 4:
            if l.startswith('item '):
                parts = l.split(' ')
                items.append((' '.join(parts[1:-2]), int(parts[-2]), int(parts[-1])))
            elif l == 'sites':
                break
    return {k: (v[0], '\n'.join(v[1])) for k, v in fns.items()}, diags, items


GL = re.compile(r'^global (\d+) (.*)$')
# The item-level passes klk makes (their diagnostics compared as items).
PASSES = ['pass missing_methods', 'pass impl_method_wheres', 'pass impl_rules']


def handlers_of(text):
    """Hook A's `handler ...` lines, in order (SH4b5)."""
    if isinstance(text, bytes):
        text = text.decode(errors='replace')
    a = text.find('\nhook A\n')
    if a < 0:
        return []
    e = text.find('\ndiagnostics\n', a)
    return [l for l in text[a + 8:e if e >= 0 else len(text)].split('\n') if l.startswith('handler ')]


def globals_of(text):
    """Hook A's `global N ...` lines: {N: the rest}."""
    if isinstance(text, bytes):
        text = text.decode(errors='replace')
    a = text.find('\nhook A\n')
    if a < 0:
        return {}
    e = text.find('\ndiagnostics\n', a)
    out = {}
    for l in text[a + 8:e if e >= 0 else len(text)].split('\n'):
        m = GL.match(l)
        if m:
            out[int(m.group(1))] = m.group(2)
    return out


def compare(klc_out, klk_out, stats=None):
    """The differences, as lines (empty: the same)."""
    c, d1, it1 = parse(klc_out)
    k, d2, it2 = parse(klk_out)
    out = []
    # (Decided by Claude, for Graham to review.) Closure bodies come after
    # every function, numbered as klc checks them; one whose closure klc
    # refuses isn't made. So closures are matched by name.
    # (A name isn't unique: an array length's closures are all
    # `.{closure#0}`, klc's `array_len` checking each length with a
    # checker of its own; d1fix. Same-named closures pair in id order.)
    ck, kk = {}, {}
    for i, x in sorted(c.items()):
        if '{closure#' in x[0]:
            ck.setdefault(x[0], []).append(i)
    for i, x in sorted(k.items()):
        if '{closure#' in x[0]:
            kk.setdefault(x[0], []).append(i)
    if ck or kk:
        k2 = {i: x for i, x in k.items() if '{closure#' not in x[0]}
        for name, js in kk.items():
            cs = ck.get(name, [])
            for n, j in enumerate(js):
                if n < len(cs):
                    k2[cs[n]] = k[j]
                else:
                    k2[j if j not in c else max(list(c) + list(k)) + 1 + j] = k[j]
        k = k2
    full = klc_out.decode(errors='replace') if isinstance(klc_out, bytes) else klc_out
    checked = set()
    st = stats if stats is not None else {}
    for i in sorted(set(c) | set(k)):
        x, y = c.get(i), k.get(i)
        if x is None or y is None:
            out.append(f'fn {i}:\n    klc: {x and x[1][:300]}\n    klk: {y and y[1][:300]}')
            continue
        if x[0] != y[0]:
            out.append(f'fn {i}: klc names it {x[0]}, klk {y[0]}')
            continue
        head = x[1].split('\n', 1)[0]
        dm = re.search(r' digest ([0-9a-f]{16})$', head)
        st['fn'] = st.get('fn', 0) + 1
        if dm:
            st['digest'] = st.get('digest', 0) + 1
        xt, yt = x[1], y[1]
        if '{closure#' in x[0] and not dm:
            # (A program's own closure, matched by name: its id, in the
            # header alone, isn't compared, so a closure klc refused
            # before making it doesn't shift the rest. The SH2d1 built
            # review's MINOR 1; decided by Claude, for Graham to review.
            # A built-in one's digest covers its id.)
            xt = CLOSURE_ID.sub('fn _ ', xt, count=1)
            yt = CLOSURE_ID.sub('fn _ ', yt, count=1)
        if xt != yt:
            xl, yl = xt.split('\n'), yt.split('\n')
            for n in range(max(len(xl), len(yl))):
                a = xl[n] if n < len(xl) else None
                b = yl[n] if n < len(yl) else None
                if a != b:
                    out.append(f'fn {i} {x[0]}, line {n}:\n    klc: {a and a[:500]}\n    klk: {b and b[:500]}')
                    break
            st['fn differ'] = st.get('fn differ', 0) + 1
            continue
        st['fn same'] = st.get('fn same', 0) + 1
        checked.add(x[0])
    # R3: each checked function's diagnostics (and their klc sites, for the
    # coverage report: a site is reached when klk checked its function).
    sites = {int(a): b for a, b in re.findall(r'^site (\d+) (\S+)$', full, re.M)}
    reached = st.setdefault('sites', set()) if stats is not None else set()
    i1 = {lab: (a, b) for lab, a, b in it1}
    i2 = {lab: (a, b) for lab, a, b in it2}
    # (The SH2b1 built review's NIT 4: R3 compares a function item's
    # diagnostics only. klk's diagnostics outside every item are counted,
    # so a misattributed one shows.)
    inside = set()
    for a_, b_ in i2.values():
        inside.update(range(a_, b_))
    st['diag outside'] = st.get('diag outside', 0) + sum(1 for n in range(len(d2)) if n not in inside)
    # The top-level variables (SH2b2): each global must print klc's line,
    # and its item's diagnostics are compared.
    g1, g2 = globals_of(full), globals_of(klk_out)
    labels = []
    for i in sorted(set(g1) | set(g2)):
        a, b = g1.get(i), g2.get(i)
        if a is None or b is None:
            out.append(f'global {i}:\n    klc: {a and a[:300]}\n    klk: {b and b[:300]}')
            continue
        st['global'] = st.get('global', 0) + 1
        if a != b:
            st['global differ'] = st.get('global differ', 0) + 1
            out.append(f'global {i}:\n    klc: {a[:500]}\n    klk: {b[:500]}')
            continue
        m = re.match(QS, a)
        if m:
            name = m.group(0)[1:-1].replace('\\"', '"').replace('\\\\', '\\')
            labels += ['let ' + name, 'global ' + name, 'extern ' + name]
    # (names/traits.rs's check-side passes, SH2b2: compared as items.)
    labels += [p_ for p_ in PASSES if p_ in i1 or p_ in i2]
    # The handlers (SH4b5): klc's lines, every one, and their items'
    # diagnostics.
    h1, h2 = handlers_of(full), handlers_of(klk_out)
    st['handler'] = st.get('handler', 0) + len(h1)
    for n in range(max(len(h1), len(h2))):
        a = h1[n] if n < len(h1) else None
        b = h2[n] if n < len(h2) else None
        if a != b:
            st['handler differ'] = st.get('handler differ', 0) + 1
            out.append(f'handler {n}:\n    klc: {a and a[:300]}\n    klk: {b and b[:300]}')
            break
    for lab in sorted(set(i1) | set(i2)):
        if lab.startswith('handler ') or lab == 'pass c_library handlers':
            labels.append(lab)
    for lab in [('fn ' + key[1:-1].replace('\\"', '"').replace('\\\\', '\\')) for key in sorted(checked)] + labels:
        r1, r2 = i1.get(lab), i2.get(lab)
        xs = d1[r1[0]:r1[1]] if r1 else []
        ys = d2[r2[0]:r2[1]] if r2 else []
        if r1 and xs == ys:
            for n in range(r1[0], r1[1]):
                if n in sites:
                    reached.add(sites[n])
        st['diag'] = st.get('diag', 0) + len(xs)
        if xs != ys:
            st['diag differ'] = st.get('diag differ', 0) + 1
            for n in range(max(len(xs), len(ys))):
                a = xs[n] if n < len(xs) else None
                b = ys[n] if n < len(ys) else None
                if a != b:
                    out.append(f'diagnostics of {lab} (#{n}):\n    klc: {a and chr(10).join(a)[:500]}\n    klk: {b and chr(10).join(b)[:500]}')
                    break
    return out
