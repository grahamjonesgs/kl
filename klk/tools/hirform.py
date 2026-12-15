"""The oracle's `hir` form (SH2b1 on): hook A of `klc dump-hir --digest-builtin`
against klk's, function by function.

- Each function klk checks (not `pending`) must print klc's block exactly
  (a built-in module's as the same digest).
- A function klk leaves pending must be one whose klc tags (tags.py
  `fn_tags`; a built-in module's from a full dump, by its digest) hold a
  feature of that step or a later one (R2), and the step must be a later
  one than the step being built (`BUILT`).
- The diagnostics pushed while a function was checked (`items`, R3) are
  compared for each function klk checks, in order, every field.
- Each top-level variable klk checks must print klc's `global` line, and
  its item's diagnostics are compared (SH2b2); one klk leaves pending is
  gated by its line's tags, as a function is.
- Hook A's `handler` lines are compared, every one (SH4b5), and each
  handler's item diagnostics (`handler ...`, `pass c_library handlers`)
  unless klk's item says its body is pending (`... pending`).
- Associated constants, the other item passes and the tables are SH2d's:
  not compared yet.
"""
import re
import threading

import tags

# The step being built: klk may leave pending only later steps' reasons.
BUILT = 'c'
QS = r'"(?:[^"\\]|\\.)*"'
FN = re.compile(r'^fn (\d+) (' + QS + r')(.*)$')

_digest_tags = {}
_digest_base = {}
_lock = threading.Lock()


CLOSURE_ID = re.compile(r'^fn \d+ ')


def parse(text):
    """{id: (key, text, pending step or None)}, the diagnostics (one entry
    per `diag` with its notes and helps), the items [(label, from, to)]."""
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
                rest = m.group(3)
                pend = rest[len(' pending '):] if rest.startswith(' pending ') else None
                cur = [m.group(2), [l], pend]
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
    return {k: (v[0], '\n'.join(v[1]), v[2]) for k, v in fns.items()}, diags, items


GL = re.compile(r'^global (\d+) (.*)$')
# The item-level passes klk makes (their diagnostics compared as items).
PASSES = ['pass missing_methods', 'pass impl_method_wheres', 'pass impl_rules']
GL_C = re.compile(r'\bT\[(?!(?:Option|Result)<)[^\]\[<(]*<')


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


def fnv(b):
    h = 0xcbf29ce484222325
    for x in b:
        h ^= x
        h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return h


def learn_digests(full_text):
    """A full (no digest) klc dump: each function's digest -> its tags."""
    if isinstance(full_text, bytes):
        full_text = full_text.decode(errors='replace')
    traits = set(re.findall(r'^trait \d+ ("(?:[^"\\]|\\.)*")', full_text, re.M))
    tg = all_tags(full_text)
    tb = all_tags(full_text, source=False)
    for k, t in tags.fn_blocks(full_text):
        if t == 'handler':
            continue
        d = f'{fnv((t + chr(10)).encode()):016x}'
        with _lock:
            _digest_tags[d] = tg.get(k, set())
            _digest_base[d] = tb.get(k, set())


def all_tags(text, source=True):
    """Each function's tags (`fn_tags`, and its diagnostics' sites; and,
    with `source`, its source's: `tags.source_tags`)."""
    traits = set(re.findall(r'^trait \d+ ("(?:[^"\\]|\\.)*")', text, re.M))
    tg = dict(tags.fn_tags(text, {x[1:-1] for x in traits}))
    for q, t in (tags.source_tags(text).items() if source else []):
        if q in tg:
            tg[q] = tg[q] | t
    for key, t in tags.fn_site_tags(text).items():
        q = '"' + key.replace('\\', '\\\\').replace('"', '\\"') + '"'
        if q in tg:
            tg[q] = tg[q] | t
    return tg


def digests_needed(klc_out, klk_out):
    """The digests of klc's built-in functions klk leaves pending whose tags
    aren't known yet."""
    c, _, _ = parse(klc_out)
    k, _, _ = parse(klk_out)
    out = []
    for i, (key, text, pend) in k.items():
        if pend is None or i not in c:
            continue
        m = re.search(r' digest ([0-9a-f]{16})$', c[i][1].split('\n', 1)[0])
        if m and m.group(1) not in _digest_tags:
            out.append(m.group(1))
    return out


def compare(klc_out, klk_out, stats=None):
    """The differences, as lines (empty: the same)."""
    c, d1, it1 = parse(klc_out)
    k, d2, it2 = parse(klk_out)
    out = []
    # (Decided by Claude, for Graham to review.) Closure bodies come after
    # every function, numbered as klc checks them; one whose closure klc
    # refuses isn't made. Until d, klk lists each closure of the source
    # `pending d`, so closures are matched by name, and a klk closure
    # pending d that klc didn't make is left out.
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
                elif k[j][2] != 'd':
                    k2[j if j not in c else max(list(c) + list(k)) + 1 + j] = k[j]
        k = k2
    full = klc_out.decode(errors='replace') if isinstance(klc_out, bytes) else klc_out
    traits = set(re.findall(r'^trait \d+ ("(?:[^"\\]|\\.)*")', full, re.M))
    tg = all_tags(full)
    tb = all_tags(full, source=False)
    checked = set()
    st = stats if stats is not None else {}
    # (A closure klc made in a function klk leaves pending: klk numbers
    # every closure of the source, klc only those it makes (one whose
    # parameter's type it can't infer isn't), so the names of the rest
    # needn't agree: left out. tests/run/closures_capture.kl under
    # KLC_NO_I_LIBS, the merge of main 22c80ac's follow-ups.)
    kpend = {x[0] for x in k.values() if x[2] is not None}
    # (A function that uses a top-level variable klk leaves pending is
    # pending that variable's step: the variable's own line is gated
    # below. tests/fail/lt3b_m5_closure_global.kl, SH2b2.)
    gpend_k = {i: v[len('pending '):] for i, v in globals_of(klk_out).items() if v.startswith('pending ')}
    def in_pending(name):
        root = name.split('.{closure#', 1)[0] + '"'
        return root in kpend
    for i in sorted(set(c) | set(k)):
        x, y = c.get(i), k.get(i)
        if y is None and x is not None and '{closure#' in x[0] and in_pending(x[0]):
            continue
        if x is None or y is None:
            out.append(f'fn {i}:\n    klc: {x and x[1][:300]}\n    klk: {y and y[1][:300]}')
            continue
        if x[0] != y[0]:
            out.append(f'fn {i}: klc names it {x[0]}, klk {y[0]}')
            continue
        head = x[1].split('\n', 1)[0]
        dm = re.search(r' digest ([0-9a-f]{16})$', head)
        if y[2] is not None:
            why = y[2]
            t = _digest_tags.get(dm.group(1)) if dm else tg.get(x[0])
            if t is not None and gpend_k:
                t = set(t) | {gpend_k[int(g)] for g in re.findall(r'@\d+-\d+ G(\d+)\)', x[1]) if int(g) in gpend_k}
            st['pend'] = st.get('pend', 0) + 1
            st['pend ' + why] = st.get('pend ' + why, 0) + 1
            n0 = len(out)
            if why not in tags.STEPS or tags.STEPS.index(why) <= tags.STEPS.index(BUILT):
                out.append(f'fn {i} {x[0]}: pending {why}, not a later step than {BUILT}')
            elif t is None:
                out.append(f'fn {i} {x[0]}: pending {why}, and klc\'s tags are unknown')
            elif not any(s in tags.later_or_equal(why) for s in t):
                out.append(f'fn {i} {x[0]}: pending {why}, but its tags are {sorted(t) or "none"}')
            else:
                # (A measurement: a pending function that only its source's
                # tags allow, `source_tags`' loosening.)
                b = _digest_base.get(dm.group(1)) if dm else tb.get(x[0])
                # (The SH2b1 built review's MINOR 5: how many carry their
                # own step's tag among klc's HIR or site tags, not only a
                # later one, so a drift towards loose passes shows.)
                if why in (b or set()):
                    st['exact'] = st.get('exact', 0) + 1
                if not any(s in tags.later_or_equal(why) for s in (b or set())):
                    st['src only'] = st.get('src only', 0) + 1
                    st['src only ' + why] = st.get('src only ' + why, 0) + 1
            if len(out) > n0:
                st['bad pend'] = st.get('bad pend', 0) + 1
            continue
        st['fn'] = st.get('fn', 0) + 1
        if dm:
            st['digest'] = st.get('digest', 0) + 1
        xt, yt = x[1], y[1]
        if '{closure#' in x[0] and not dm:
            # (A program's own closure, matched by name: its id, in the
            # header alone, isn't compared, so a closure klc refused
            # before making it doesn't shift the rest. The SH2d1 built
            # review's MINOR 1; decided by Claude, for Graham to review.
            # A built-in one's digest covers its id: klk leaves those
            # after an unsure id pending d.)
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
    # The top-level variables (SH2b2): each global klk checks must print
    # klc's line, and its item's diagnostics are compared; one klk leaves
    # pending is gated as a function is, by its line's tags.
    g1, g2 = globals_of(full), globals_of(klk_out)
    gsite = tags.fn_site_tags(full, 'let|global|extern')
    labels = []
    for i in sorted(set(g1) | set(g2)):
        a, b = g1.get(i), g2.get(i)
        if a is None or b is None:
            out.append(f'global {i}:\n    klc: {a and a[:300]}\n    klk: {b and b[:300]}')
            continue
        if b.startswith('pending '):
            why = b[len('pending '):]
            st['gpend'] = st.get('gpend', 0) + 1
            st['gpend ' + why] = st.get('gpend ' + why, 0) + 1
            t = {s_ for s_, rx in tags.FN_RULES if rx.search(a)}
            # (A generic enum's instance, not Option's or Result's: the
            # value's inference is generic.rs's, c's. A function's line
            # has its source's tags too; a global's has only this.)
            if GL_C.search(a):
                t.add('c')
            # (Its item's diagnostics' sites, as a function's: klc's line of
            # a variable whose value it refused shows nothing.)
            m = re.match(QS, a)
            if m:
                name = m.group(0)[1:-1].replace('\\"', '"').replace('\\\\', '\\')
                t |= gsite.get(name, set())
            e = re.search(r' @(\d+)-(\d+) section ', a)
            ie = re.search(r' init \(\w+ :(?:(?! @\d+-\d+ ).)*? @\d+-(\d+)', a)
            if e and m:
                t |= tags.global_source_tags(full, name, int(e.group(1)), int(e.group(2)), int(ie.group(1)) if ie else 0)
            if why not in tags.STEPS or tags.STEPS.index(why) <= tags.STEPS.index(BUILT):
                out.append(f'global {i}: pending {why}, not a later step than {BUILT}')
            elif not any(s_ in tags.later_or_equal(why) for s_ in t):
                out.append(f'global {i}: pending {why}, but its tags are {sorted(t) or "none"}:\n    klc: {a[:300]}')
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
    # diagnostics, but for a body klk left pending.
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
        if lab.startswith('handler ') and not lab.endswith(' pending') or lab == 'pass c_library handlers':
            if lab + ' pending' in i2:
                st['handler pend'] = st.get('handler pend', 0) + 1
            else:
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
