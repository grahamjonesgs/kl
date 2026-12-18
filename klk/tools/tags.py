#!/usr/bin/env python3
"""R2 of SH2's design (Revision 1): the later-step features each item holds, from klc.

klk ports klc's checker in steps (SELF_HOSTING_PLAN §4, the design's R7 table). Until a
step is built klk says "pending REASON" for what it can't do yet; this script says, from
klc's own dumps, which reasons each item may give. The harness fails when klk leaves an
item pending for a reason its tags don't hold (or a later step's).

Steps, in order: a1 (names, types), a2 (traits), const (a value names asks the checker
for), b1 (bodies' core), b2 (patterns, Option/Result, f64, ranges, tuples, globals),
c (generic calls, trait methods, user operators and conversions), d (closures,
iterators, collect, sorts), SH4b (dyn, the machine, handlers).

Two forms:
- sigs: each `klc dump-hir --sigs` item (keyed as the harness keys them: `struct NAME`,
  `fnsig KEY`, `param DESC`, ...), tagged a2 (a trait, `impl`, bound, `where`, a trait's or
  trait impl's parameter or method, a projection), const (its declaration writes an array
  length that isn't a literal: klc's `dump-ast --merged`), or `inst` (a struct or enum
  instance, a tuple or an `Option`/`Result`: made as a side effect, by whichever item
  needed it first).
- fns: each function of hook A (`klc dump-hir --digest-builtin`), tagged by what its
  S-expressions hold (the first matching patterns below; heuristics, recorded so that a
  wrong tag shows as a harness failure, never as a silent pass).

  klk/tools/tags.py [--forms sigs,fns] [--only REGEX] [--show N] [--klc KLC] [FILE...]

With no FILE, every program of the corpus (oracle.py's `program_files` and the guide's
blocks). Prints, per step, the share of items expected to be pending when it is built.
"""
import argparse, concurrent.futures as cf, os, re, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import oracle  # noqa: E402

REPO = oracle.REPO


def default_klc():
    """The compiler by default: the Rust klc while there is one, else bootstrap/build.sh's
    build/klc (after h2, SELF_HOSTING_PLAN §81)."""
    k = os.path.join(REPO, 'target/release/klc')
    return k if os.path.exists(k) else os.path.join(REPO, 'build/klc')
STEPS = ['a1', 'a2', 'const', 'b1', 'b2', 'c', 'd', 'SH4b']


def later_or_equal(step):
    return set(STEPS[STEPS.index(step):])


# ---- sigs -------------------------------------------------------------------------

TRAIT_KINDS = ('trait', 'impl', 'trait-table', 'trait-multi', 'assumption', 'value', 'proj-count', 'proj', 'lang', 'trait-id', 'impl-id', 'bound-refs')
DYN = re.compile(r'(?:\*(?:mut|const|own|raw) |erased )dyn ')
TRAIT_OWNER = re.compile(r'@\((?:trait |trait impl |trait param |projection of )')


def ast_items(text):
    """Each item of klc's merged tree: (kind, name) -> its text."""
    out = {}
    for line in text.split('\n'):
        m = re.match(r'^item (\w+)\(\w+ \{ name: Ident \{ name: "((?:[^"\\]|\\.)*)"', line)
        if m:
            out[(m.group(1), m.group(2))] = line
    return out


NONLIT_LEN = re.compile(r'Array\(Expr \{ kind: (?!Int\()')


def sigs_items(text):
    """klc's `--sigs` output as (key, line, kind) in order, up to the diagnostics.
    Ids are replaced by what they name (the harness's keys)."""
    lines = text.split('\n')
    body = []
    for l in lines[2:]:
        if l == 'diagnostics':
            break
        body.append(l)
    structs = [l for l in body if l.startswith('struct ')]
    fn_keys = {}
    for l in body:
        m = re.match(r'^fnsig (\d+) ("(?:[^"\\]|\\.)*")', l)
        if m:
            fn_keys[m.group(1)] = m.group(2)
    out = []
    trait_block = False
    for l in body:
        if l.startswith('  '):
            # A trait's method, associated type or constant.
            out.append(('trait-part ' + l.strip(), l, 'trait'))
            continue
        word = l.split(' ', 1)[0]
        if word in ('struct', 'enum'):
            name = l[len(word) + 1:l.index(' name "')]
            out.append((f'{word} {name}', l, word))
        elif word == 'fnsig':
            m = re.match(r'^fnsig \d+ (.*)$', l)
            k = re.match(r'^("(?:[^"\\]|\\.)*")', m.group(1)).group(1)
            out.append((f'fnsig {k}', f'fnsig {m.group(1)}', 'fnsig'))
        elif word == 'fnregions':
            m = re.match(r'^fnregions \d+ (.*)$', l)
            k = re.match(r'^("(?:[^"\\]|\\.)*")', m.group(1)).group(1)
            out.append((f'fnregions {k}', f'fnregions {m.group(1)}', 'fnregions'))
        elif word == 'globalsig':
            m = re.match(r'^globalsig \d+ (.*)$', l)
            k = re.match(r'^("(?:[^"\\]|\\.)*")', m.group(1)).group(1)
            out.append((f'globalsig {k}', f'globalsig {m.group(1)}', 'globalsig'))
        elif word == 'param':
            m = re.match(r'^param \d+ (.*?) written ', l)
            out.append((f'param {m.group(1)}', re.sub(r'^param \d+ ', 'param ', l), 'param'))
        elif word in ('device', 'reg', 'method'):
            out.append((l if word == 'method' else ' '.join(l.split(' ')[:2]), l, word))
        elif word == 'func-id':
            m = re.match(r'^func-id ("(?:[^"\\]|\\.)*") (\d+)$', l)
            line = f'func-id {m.group(1)} {fn_keys.get(m.group(2), "#" + m.group(2))}'
            out.append((line, line, 'table-id'))
        elif word in ('struct-id', 'enum-id', 'device-id', 'global-id'):
            m = re.match(r'^\S+ ("(?:[^"\\]|\\.)*") (\d+)$', l)
            out.append((f'{word} {m.group(1)}', l, 'table-id'))
        elif word in TRAIT_KINDS or word == 'impl-params':
            out.append((l, l, 'trait'))
        elif word == 'table':
            out.append((' '.join(l.split(' ')[:3]), l, 'table'))
        else:
            out.append((word, l, 'misc'))
    return out


def a2_heads(merged_text):
    """The types an `impl Drop` or `impl Iterator` is for: whether they own,
    or iterate, is a trait step's answer."""
    out = set()
    for m in re.finditer(r'^item Impl\(ImplDecl \{ id: \d+, generics: .*?, trait_: BoundRef \{ name: Ident \{ name: "(?:[^"]*\.)?(?:Drop|Iterator)", .*?\}, head: TypeExpr \{ kind: (?:Name\("((?:[^"\\]|\\.)*)"\)|Generic\(Ident \{ name: "((?:[^"\\]|\\.)*)")', merged_text, re.M):
        out.add(m.group(1) or m.group(2))
    return out


def sigs_tags(sigs_text, merged_text):
    items = ast_items(merged_text)
    heads = a2_heads(merged_text)
    heads_re = re.compile(r'[SET]\[(?:' + '|'.join(re.escape(h) for h in heads) + r')[\]<]') if heads else None
    tagged = []
    for key, line, kind in sigs_items(sigs_text):
        tags = set()
        if kind == 'trait':
            tags.add('a2')
        elif kind in ('struct', 'enum'):
            if ' inst - ' not in line or ' generic - ' not in line or ' tuple true ' in line:
                tags.add('inst')
            if TRAIT_OWNER.search(line):
                tags.add('a2')
            name = key.split(' ', 1)[1]
            src = items.get(('Struct' if kind == 'struct' else 'Enum', name))
            if src and NONLIT_LEN.search(src):
                tags.add('const')
        elif kind in ('fnsig', 'fnregions'):
            if TRAIT_OWNER.search(line) or (kind == 'fnsig' and ' trait_fn - ' not in line):
                tags.add('a2')
            if kind == 'fnsig' and (re.search(r' wheres \[[^\]]', line) or re.search(r' local_bounds \[[^\]]', line) or re.search(r' local_assumptions \[[^\]]', line)):
                tags.add('a2')
            k = key.split(' ', 1)[1]
            if k.startswith('"impl#'):
                tags.add('a2')
            name = k[1:-1]
            src = items.get(('Fn', name))
            if src and NONLIT_LEN.search(src):
                tags.add('const')
            # (A type parameter's bounds, not a lifetime's: `'b: 'a`.)
            if src and re.search(r'GenericParam \{ name: Ident \{ name: "(?:[^"\\]|\\.)*", span: Span \{ lo: \d+, hi: \d+ \} \}, bounds: \[[^\]]|wheres: \[[^\]]', src):
                tags.add('a2')
        elif kind == 'globalsig':
            name = key.split(' ', 1)[1][1:-1]
            src = items.get(('Global', name))
            if src and NONLIT_LEN.search(src):
                tags.add('const')
            if TRAIT_OWNER.search(line):
                tags.add('a2')
        elif kind == 'param':
            if TRAIT_OWNER.search(line) or not re.search(r' bounds Bounds\(\[\]\) ', line) or not re.search(r' written \[\] ', line):
                tags.add('a2')
        elif kind == 'method':
            if TRAIT_OWNER.search(line):
                tags.add('a2')
        elif kind == 'table':
            tags.add('table')
        elif kind == 'misc':
            word = key
            if TRAIT_OWNER.search(line) or (word in ('where_spans', 'proj_stops') and not line.endswith(' []')) or (word == 'asserted' and not line.startswith('asserted [] ')):
                tags.add('a2')
        # (A trait object is SH4b's; a qualified path names a trait, and a
        # type an `impl Drop` or `impl Iterator` is for asks a trait step
        # whether it owns: a2's.)
        if kind in ('struct', 'enum', 'fnsig', 'fnregions', 'globalsig', 'param', 'method'):
            if DYN.search(line):
                tags.add('SH4b')
            if heads_re and heads_re.search(line):
                tags.add('a2')
            if kind in ('struct', 'enum', 'fnsig', 'globalsig'):
                name = key.split(' ', 1)[1]
                if kind in ('fnsig', 'globalsig'):
                    name = name[1:-1]
                src = items.get(({'struct': 'Struct', 'enum': 'Enum', 'fnsig': 'Fn', 'globalsig': 'Global'}[kind], name))
                if src and re.search(r'kind: Object\(', no_bodies(src)):
                    tags.add('SH4b')
                if src and re.search(r'kind: Qualified\(', src):
                    tags.add('a2')
        tagged.append((key, line, tags))
    return tagged


def no_bodies(src):
    """An item's merged-tree line less what isn't its signature (the SH2a2
    review's MINOR 4 and its fix check's F2): every function body (`body:
    Block { ... }`) and closure body (`body: Expr { ... }`), and a global's
    initializer (from `, init: ` on: a global's signature is its declared
    type)."""
    if src.startswith('item Global('):
        i = src.find(', init: ')
        if i >= 0:
            src = src[:i]
    out, i = [], 0
    while True:
        js = [j for j in (src.find('body: Block {', i), src.find('body: Expr {', i)) if j >= 0]
        if not js:
            out.append(src[i:])
            return ''.join(out)
        j = min(js)
        out.append(src[i:j])
        k, depth, q = src.index('{', j), 0, False
        while k < len(src):
            ch = src[k]
            if q:
                if ch == '\\':
                    k += 1
                elif ch == '"':
                    q = False
            elif ch == '"':
                q = True
            elif ch == '{':
                depth += 1
            elif ch == '}':
                depth -= 1
                if depth == 0:
                    k += 1
                    break
            k += 1
        i = k


# ---- fns --------------------------------------------------------------------------

# (A call or function value with type arguments, `name <T>`: the lazy
# part stays inside the call's own head, `(Call :TYPE @a-b name <...`, so
# a later `<arm` or `?`'s match doesn't count; the SH2b2 built review's
# MAJOR 1.)
# (d's `(StructLit :S[$iter.IntoIter<...`: klc builds `xs.into_iter()`,
# `xs.iter()` and `xs.iter_mut()` of klc's owners inline, with no `_of`
# call; klk pends them with the other iterator methods (`D_METHODS`, the
# source's `D_METHOD_CALL`), which a library function's source can't
# show. SH2c2b, decided by Claude, for Graham to review.)
FN_RULES = [
    ('SH4b', re.compile(r'dyn |erased |\((?:Unsize|DynCall|RegRead|RegWrite|RegCompound|RegWait|Atomic|IrqDisable|IrqRestore|WaitShared|WaitPoll) |abi Intrinsic')),
    ('d', re.compile(r'\{closure[ #]|\$prelude\.Fn(?:Mut|Once)?::call(?:_mut|_once)? |\$iter\.\w+_of |\$iter\.Bytes::of |"it\$"|::collect |::sort|\.sort|\(StructLit :S\[\$iter\.(?:IntoIter|Iter|IterMut)<')),
    ('c', re.compile(r' tparams \[(?!\])|\bS\[(?!Range(?:Inclusive)?<)[^\]\[<(]*<|\(AssocConst |\(Call :(?:(?! @\d+-\d+ ).)*? @\d+-\d+ \S+ <[^>]|\(Call :\S+ @\S+ "?impl#|\(FuncRef :(?:(?! @\d+-\d+ ).)*? @\d+-\d+ \S+ <[^>]| Formatter\(')),
    ('b2', re.compile(r'\{:\(\) @0-0\} \((?:Panic|Print) :! |\(Block :\S+ @\S+ \{:\S+ @0-0 \[expr \(\S+ :! |"(?:lo|hi|step)\$" |\((?:Panic|Print) :! @\S+ (?:Panic\(\d+\) )?\(Str :str @\S+ "assertion failed|\(Match |\(Variant |T\[(?:Option|Result)<|f64|\(Float|\(ForRange |Range(?:Inclusive)?<|S\[\(|\(Global |variadic true')),
]


def fn_blocks(text):
    """Hook A's functions: (key, text) in order."""
    a = text.find('\nhook A\n')
    if a < 0:
        return []
    out = []
    cur = None
    for l in text[a + 8:].split('\n'):
        if l.startswith('fn '):
            m = re.match(r'^fn \d+ ("(?:[^"\\]|\\.)*")', l)
            cur = [m.group(1), [l]]
            out.append(cur)
        elif l.startswith('  ') and cur is not None:
            cur[1].append(l)
        else:
            cur = None
            if not l.startswith('fn '):
                if l.startswith(('global ', 'handler ', 'assoc ', 'trait ', 'impl ', 'table ', 'marks ', 'admitted ')):
                    if l.startswith('handler '):
                        m = re.search(r' func ("(?:[^"\\]|\\.)*") ', l)
                        if m:
                            out.append([m.group(1), ['handler']])
    return [(k, '\n'.join(ls)) for k, ls in out]


def fn_tags(text, trait_names):
    blocks = fn_blocks(text)
    handlers = {k for k, t in blocks if t == 'handler'}
    # A call of a C variadic function (`variadic_args`, varargs.rs: b2's).
    variadic = [k[1:-1] for k, t in blocks if t != 'handler' and ' variadic true ' in t.split('\n', 1)[0]]
    vcall = re.compile(r'\(Call :.*? @\d+-\d+ (?:' + '|'.join(re.escape(v) for v in variadic) + r') <') if variadic else None
    res = []
    for k, t in blocks:
        if t == 'handler':
            continue
        if ' digest ' in t.split('\n', 1)[0]:
            continue
        tags = set()
        if k in handlers or re.match(r'^"(every(\.\d+)?|irq\..*)"$', k):
            tags.add('SH4b')
        if '{closure#' in k:
            tags.add('d')
        for step, rx in FN_RULES:
            if rx.search(t):
                tags.add(step)
        if vcall and vcall.search(t):
            tags.add('b2')
        for m in re.finditer(r'\(Call :\S+ @\S+ (\S+?)::', t):
            if m.group(1) in trait_names:
                tags.add('c')
        res.append((k, tags))
    return res


# (Decided by Claude, for Graham to review.) A non-literal array length
# (`[N]i64`, `[0; N]`, `[LIMITS.len]i64`) is folded in klc's HIR, so the
# program's source says where one is: in a function's signature (klk's
# signature is pending `const`, and so is every call of it) or its body
# (a constant the checker folds, b2's).
NAME_LEN_SIG = re.compile(rb'\[(?!\s*(?:\d\w*|dyn)?\s*\])')
NAME_LEN_BODY = re.compile(rb'(?<![\w\])])\[\s*(?!dyn\s*\])[A-Za-z_][\w.]*\s*\](?=[A-Za-z_\[*(])|;\s*[A-Za-z_][\w.]*\s*\]')


# A trait object in a signature klc refused (its types `{error}`): klk's
# signature is pending SH4b (the sigs form gates that), and so its body.
DYN_SIG = re.compile(rb'(?<![\w\[])dyn\s+[A-Za-z_(]')


# `Self` outside an impl's own name (c's: generic and trait `Self`), and
# closures (d's).
# (`extend`'s and `extend_from_slice`'s library helpers: their type
# arguments' refusals come from names.rs (U's rule), with no site tag; the
# SH2b1 built review's MINOR 3.)
C_BODY = re.compile(rb'\bSelf\b|\.\s*extend(?:_from_slice)?\s*\(')
CLOSURE = re.compile(rb'(?:[(,=:\[{]|\breturn|\bmove|\bbox)\s*\|')


# Option and Result, tuples (b2's): in a signature, or written in a body.
B2_SIG = re.compile(rb'\b(?:Option|Result)\s*<|(?:->|:)\s*\([^)]*,')
B2_BODY = re.compile(rb'(?m)\b(?:Some|None|Ok|Err)\b|\bassert(?:_eq|_ne)?\s*\(|\.(?:is_some|is_none|is_ok|is_err|unwrap\w*|expect|ok_or)\s*\('
                     rb'|(?:[=,:\[({;]|^)\s*\((?:[^()]|\([^()]*\))*,|\w\.\d+\b|(?<=[\w)\]])\?|\bfor\b[^{\n]*\.\.')
FN_BOUND_GEN = re.compile(rb'\b(\w+)\s*:\s*(?:\w+\s*\+\s*)*Fn(?:Mut|Once)?\s*\(')


def fn_bound_called(sig, body):
    """Does `body` call a parameter whose type `sig` bounds by `Fn`,
    `FnMut` or `FnOnce` (`f: F` with `F: Fn(..)`, or `f: impl Fn(..)`)?"""
    gens = set(FN_BOUND_GEN.findall(sig))
    ps = set()
    for p, ty in re.findall(rb'[(,]\s*(?:var\s+)?(\w+)\s*:\s*(impl\s+Fn|\w+)', sig):
        if ty.startswith(b'impl') or ty in gens:
            ps.add(p)
    return any(re.search(rb'(?<![\w.])' + re.escape(p) + rb'\s*(?:\(|\.\s*call\s*\()', body) for p in ps)
# `wait`, `critical` (SH4b's).
SH4B_BODY = re.compile(rb'\bwait\s+(?:until|change)\b|\bcritical\s*\{')


# The iterator and closure methods klk leaves to d (check.kl's D_METHODS):
# a refused call of one leaves only `{error}` in klc's HIR.
D_METHOD_CALL = re.compile(rb'\.(?:into_iter|iter|iter_mut|bytes|copied|cloned|sort\w*|retain|unzip|fetch_update|rev|next_back)\s*\(')
# (Decided by Claude, for Graham to review.) Option's and Result's
# combinators (combinators.rs `OPTION_J`, `RESULT_J`) are SH2d's, as the
# design places combinators.rs: klk leaves a call of one pending d, and
# klc's HIR of one called with a function value, not a closure, has no
# closure to tag it (the SH2b1 follow-ups' full run: guide
# 09-option-and-result_199).
COMBINATORS = ['map', 'map_or', 'map_or_else', 'map_err', 'and_then', 'or_else', 'unwrap_or_else', 'ok_or', 'ok_or_else', 'filter',
               'is_some_and', 'is_none_or', 'is_ok_and', 'is_err_and', 'ok', 'err']
D_COMBINATOR = re.compile(rb'\.(?:' + '|'.join(COMBINATORS).encode() + rb')\s*\(')


def combinator_rx(inherent):
    """D_COMBINATOR less the names the program's own types have as
    inherent functions (`Grid.map`: not a combinator; the SH2b2 built
    review's MINOR 1). None when none is left."""
    names = [n for n in COMBINATORS if n not in inherent]
    return re.compile(rb'\.(?:' + '|'.join(names).encode() + rb')\s*\(') if names else None


def inherent_names(text):
    """The names of the program's own types' inherent functions
    (`Shape::area`: hook A's `"Type::f"` keys)."""
    return {k.rsplit('::', 1)[1][:-1] for k, _ in fn_blocks(text) if re.fullmatch(r'"[A-Za-z_]\w*::\w+"', k)}


def atomic_rx_of(src):
    """An atomic operation on a `shared` variable by name (`count.load(..)`,
    check.rs `atomic`: SH4b's), or None for a program without one. (Not any
    `.swap(..)`: a `[dyn]T`'s isn't atomic; the SH2b2 built review's
    MINOR 1.)"""
    names = re.findall(rb'^\s*(?:pub\s+)?shared\s+(?:var|let)\s+(\w+)', src, re.M)
    if not names:
        return None
    return re.compile(rb'(?<![\w.])(?:\w+\s*\.\s*)?(?:' + b'|'.join(re.escape(n) for n in sorted(set(names))) + rb')\s*\.\s*(?:load|store|swap|compare_exchange|fetch_(?:add|sub|and|or|xor|nand|max|min))\s*\(')


def program_files(text):
    """The program's main file's text, and its other modules' (the
    files beside a `main.kl`), from klc's `file` line."""
    m = re.match(r'file (\S+)\n', text)
    if not m:
        return None, []
    try:
        src = open(os.path.join(REPO, m.group(1)), 'rb').read()
    except OSError:
        return None, []
    others = []
    d = os.path.dirname(os.path.join(REPO, m.group(1)))
    if os.path.basename(m.group(1)) == 'main.kl':
        for x in sorted(os.listdir(d)):
            if x.endswith('.kl') and x != 'main.kl':
                try:
                    others.append(open(os.path.join(d, x), 'rb').read())
                except OSError:
                    pass
    return src, others


def global_source_tags(text, name, lo, hi, init_hi=0):
    """A top-level variable's tags from its declaration's source (from its
    name, bytes `lo`..`hi` of the program, to the next `;` or the end of
    its value, `init_hi`), for one klc's line can't show (a value it
    refused is `{error}`; a type naming an unknown trait is `{error}` too):
    SH4b for a `dyn`, d for a closure or a combinator call, c for a trait's
    method called. A variable of another module is found in its file by
    its name, as a function's is (the SH2b2 built review's MINOR 2).
    (Decided by Claude, for Graham to review; SH2b2.)"""
    src, others = program_files(text)
    if src is None:
        return set()
    short = name.rsplit('.', 1)[-1].encode()
    if not (0 <= lo <= hi <= len(src) and src[lo:hi] == short):
        found = None
        for text_ in others:
            for fm in re.finditer(rb'\b(?:let|var)\s+(' + re.escape(short) + rb')\b', text_):
                found = (text_, fm.start(1))
                break
            if found:
                break
        if not found:
            return set()
        shift = found[1] - lo
        src, lo, init_hi = found[0], lo + shift, (init_hi + shift if init_hi else 0)
    end = src.find(b';', lo)
    if end < 0:
        end = len(src)
    # (Or to the end of its value, which may hold `;`s: a block.)
    end = max(end, min(init_hi, len(src)))
    v = src[lo:end]
    inherent = inherent_names(text)
    t = set()
    if re.search(rb'(?<![\w])dyn\s', v):
        t.add('SH4b')
    comb = combinator_rx(inherent)
    if re.search(rb'(?:^|[(,=\s])(?:move\s*)?\|[^|]*\|', v) or (comb and comb.search(v)):
        t.add('d')
    methods = set(re.findall(r'^  method "(\w+)" ', text, re.M)) - inherent
    if any(x.decode() in methods for x in re.findall(rb'\.\s*(\w+)\s*\(', v)):
        t.add('c')
    return t


def source_tags(text):
    """The program's functions' tags from their source, for what klc's
    HIR shows only as `{error}` when refused: b2 for a non-literal array
    length in their signature or body (and their callers), `Option`,
    `Result`, a tuple, a variant or a top-level variable; SH4b for a `dyn`
    in their signature, `impl` or body; d for a D_METHODS call or a
    closure; c for `Self`, a trait's method, an inherent constant or a
    type with a user index. (Decided by Claude, for
    Graham to review.)"""
    m = re.match(r'file (\S+)\n', text)
    if not m:
        return {}
    try:
        src = open(os.path.join(REPO, m.group(1)), 'rb').read()
    except OSError:
        return {}
    blocks = [(k, t) for k, t in fn_blocks(text) if t != 'handler']
    # A program of several files (`DIR/main.kl`): its modules are beside it.
    d = os.path.dirname(os.path.join(REPO, m.group(1)))
    others = []
    if os.path.basename(m.group(1)) == 'main.kl':
        for x in sorted(os.listdir(d)):
            if x.endswith('.kl') and x != 'main.kl':
                try:
                    others.append(open(os.path.join(d, x), 'rb').read())
                except OSError:
                    pass
    main_src = src
    src = b'\n'.join([src] + others)
    # The program's enums (their variants, `E.V`) and top-level variables.
    names = re.findall(rb'^(?:pub\s+)?(?:extern\s+)?(?:shared\s+)?(?:let|var|enum)\s+([A-Za-z_]\w*)', src, re.M)
    b2_alts = [rb'(?<![\w.])(?:' + b'|'.join(re.escape(n) for n in names) + rb')\b'] if names else []
    # A library enum's variants (`cpu.Sr.CYCLE`, klc's `table enum`), b2's:
    # klc's HIR hides one under a call it refuses (`intrinsic_ok`, b1's,
    # checks the arguments' values).
    for en, vs in re.findall(r'^table enum \d+ EnumDef \{ name: "(?:[\w$]+\.)+(\w+)", .*?variants: \[(.*)$', text, re.M):
        vn = re.findall(r'VariantDef \{ name: "(\w+)"', vs)
        if vn:
            b2_alts.append(rb'\b' + re.escape(en.encode()) + rb'\s*\.\s*(?:' + b'|'.join(re.escape(v.encode()) for v in vn) + rb')\b')
    b2_names = re.compile(b'|'.join(b2_alts)) if b2_alts else None
    # c's: the methods of traits (`x.m()` found through a trait), the
    # inherent constants (`T.N`, globals `T::N`), the program's types
    # with a user index (`impl Index`).
    # (Not a name the program's own types have as an inherent function,
    # `Shape::area`: such a call is b1's, the SH2b1 built review's MAJOR 2.)
    inherent = {k.rsplit('::', 1)[1][:-1] for k, _ in blocks if re.fullmatch(r'"[A-Za-z_]\w*::\w+"', k)}
    alts = [rb'\.\s*' + re.escape(m.encode()) + rb'\s*\(' for m in set(re.findall(r'^  method "(\w+)" ', text, re.M)) - inherent]
    alts += [rb'\b' + re.escape(a.encode()) + rb'\s*\.\s*' + re.escape(b.encode()) + rb'\b'
             for a, b in re.findall(r'^global \d+ "(?:[\w$]+\.)*(\w+)::(\w+)"', text, re.M)]
    alts += [rb'\b' + re.escape(t) + rb'\b' for t in re.findall(rb'^impl(?:\s*<[^>]*>)?\s+(?:[\w.]*\.)?(?:Index|IndexMut)\b[^\n]*?\bfor\s+(\w+)', src, re.M)]
    # Generic enums' variants (`E.V(..)`, `E.<T>.V`: `infer`, c's).
    alts += [rb'(?<![\w.])' + re.escape(n) + rb'\s*\.' for n in re.findall(rb'^(?:pub\s+)?enum\s+(\w+)\s*<', src, re.M)]
    # Generic structs' literals (`W { .. }`) and generic functions' calls.
    alts += [rb'(?<![\w.])' + re.escape(n) + rb'\s*(?:\.\s*<[^{;]*)?\{' for n in re.findall(rb'^(?:pub\s+)?struct\s+(\w+)\s*<', src, re.M)]
    gen_fns = {k[1:-1] for k, t in blocks if re.search(r' tparams \[(?!\])', t.split('\n', 1)[0]) and re.fullmatch(r'"\w+"', k)}
    alts += [rb'(?<![\w.])' + re.escape(n.encode()) + rb'\s*(?:\.\s*<|\()' for n in gen_fns]
    # The operators of the ops traits the program implements.
    for tr in set(re.findall(rb'^impl\b[^\n{]*?\b(?:ops\.)?(Add|Sub|Mul|Div|Rem|BitAnd|BitOr|BitXor|Shl|Shr|Neg|Not)(?:Assign)?\b', src, re.M)):
        sym = {b'Add': b'+', b'Sub': b'-', b'Mul': b'*', b'Div': b'/', b'Rem': b'%', b'BitAnd': b'&', b'BitOr': b'|', b'BitXor': b'^',
               b'Shl': b'<<', b'Shr': b'>>', b'Neg': b'-', b'Not': b'!'}[tr]
        alts.append(re.escape(sym))
    # `==` and `!=` with a user `PartialEq`, the order with a user
    # `PartialOrd`/`Ord` (W's user_ops: c's).
    if re.search(rb'^impl\b[^\n{]*?\bPartialEq\b', src, re.M):
        alts.append(rb'==|!=')
    if re.search(rb'^impl\b[^\n{]*?\b(?:PartialOrd|Ord)\b', src, re.M):
        alts.append(rb' (?:<=|>=|<|>) ')
    # `?` converting an error with a user `From` (option.rs `try_expr`'s
    # implicit call: c's).
    if re.search(rb'^impl\b[^\n{]*?\bFrom\s*<', src, re.M):
        alts.append(rb'[\w)\]]\?')
    c_names = re.compile(b'|'.join(alts)) if alts else None
    # A struct's field of a `dyn` type: the struct is pending SH4b in klk
    # (klc's `{error}` when the trait is unknown), and so is a use of it.
    dyn_fields = set()
    for body in re.findall(rb'^(?:pub\s+)?struct\s+\w+[^{;\n]*\{([^}]*)\}', src, re.M):
        dyn_fields |= set(re.findall(rb'(\w+)\s*:\s*[^,;]*?(?<![\w\[])dyn\s', body))
    dyn_field_rx = re.compile(rb'\.\s*(?:' + b'|'.join(re.escape(f) for f in sorted(dyn_fields)) + rb')\b') if dyn_fields else None
    # An atomic operation (`x.load(..)`, check.rs `atomic`: SH4b's) in a
    # program with `shared` variables: klc's HIR shows `{error}` when it
    # refuses one's arguments. (Decided by Claude, for Graham to review;
    # SH2b2's full run.)
    atomic_rx = atomic_rx_of(src)
    comb_rx = combinator_rx(inherent)
    sig_fns = set()
    dyn_fns = set()
    bodies = {}
    out = {}
    for k, t in blocks:
        h = re.search(r' span (\d+)-(\d+) end (\d+)-(\d+) ', t.split('\n', 1)[0])
        if not h:
            continue
        a, b, c = int(h.group(1)), int(h.group(2)), int(h.group(4))
        name = k[1:-1].rsplit('.', 1)[-1].rsplit('::', 1)[-1]
        src = main_src
        shift = 0
        if c > len(src) or src[a:b].decode(errors='replace') != name:
            # Another module's function: its file is beside the program's,
            # and the function's text is found by its name and length.
            found = None
            for text_ in others:
                for fm in re.finditer(rb'\bfn\s+(' + re.escape(name.encode()) + rb')\b', text_):
                    p_ = fm.start(1)
                    if text_[p_ + (c - a) - 1:p_ + (c - a)] == b'}':
                        found = (text_, p_)
                        break
                if found:
                    break
            if not found:
                continue
            src, shift = found[0], found[1] - a
            a, b, c = a + shift, b + shift, c + shift
        brace = src.find(b'{', b, c)
        if brace < 0:
            continue
        if NAME_LEN_SIG.search(src[b:brace]):
            sig_fns.add(k[1:-1])
            out[k] = {'b2'}
        elif NAME_LEN_BODY.search(src[brace:c]):
            out[k] = {'b2'}
        if B2_SIG.search(src[b:brace]) or B2_BODY.search(src[brace:c]) or (b2_names and b2_names.search(src[brace:c])):
            out[k] = out.get(k, set()) | {'b2'}
        if C_BODY.search(src[brace:c]) or (c_names and c_names.search(src[a:c])):
            out[k] = out.get(k, set()) | {'c'}
        if CLOSURE.search(src[brace:c]):
            out[k] = out.get(k, set()) | {'d'}
        if D_METHOD_CALL.search(src[brace:c]) or (comb_rx and comb_rx.search(src[brace:c])):
            out[k] = out.get(k, set()) | {'d'}
        # (A function that calls a parameter through its `Fn`-family bound,
        # closures.rs's, d's, where klc's HIR is `{error}`: klc's refusal of
        # what holds the call leaves no closure tag. Decided by Claude, for
        # Graham to review; its one user is tests/fail/closures_result.kl's
        # `cell`. The SH2c1 built review's MINOR 3 narrowed it from any
        # signature with an `Fn` bound.)
        if '{error}' in t and fn_bound_called(src[b:brace], src[brace:c]):
            out[k] = out.get(k, set()) | {'d'}
        # (An `impl`'s methods: `impl#N` is the `impl`'s offset, and its
        # header is part of their signatures.)
        im = re.match(r'"impl#(\d+)::', k)
        ih = b''
        if im and 0 <= int(im.group(1)) + shift < len(src):
            o = int(im.group(1)) + shift
            e = src.find(b'{', o)
            ih = src[o:e] if e > 0 else b''
        if DYN_SIG.search(src[b:brace]):
            dyn_fns.add(k[1:-1])
        if DYN_SIG.search(src[b:c]) or DYN_SIG.search(ih) or SH4B_BODY.search(src[brace:c]) or (dyn_field_rx and dyn_field_rx.search(src[brace:c])) or (atomic_rx and atomic_rx.search(src[brace:c])):
            out[k] = out.get(k, set()) | {'SH4b'}
        bodies[k] = src[brace:c]
    # A call of a function whose signature is pending SH4b is pending too.
    plain = [f for f in dyn_fns if re.fullmatch(r'\w+', f)]
    if plain:
        rx = re.compile(rb'(?<![\w.])(?:' + b'|'.join(re.escape(f.encode()) for f in plain) + rb')\s*\(')
        for k, body in bodies.items():
            if rx.search(body):
                out[k] = out.get(k, set()) | {'SH4b'}
    if sig_fns:
        call = re.compile(r'\((?:Call|FuncRef) :.*? @\d+-\d+ (' + '|'.join(re.escape(f) for f in sig_fns) + r') <')
        for k, t in blocks:
            if call.search(t):
                out[k] = out.get(k, set()) | {'b2'}
    return out


# ---- the functions' diagnostics' sites (SH2b1) ---------------------------------------

# (Decided by Claude, for Graham to review.) A refused use of a later
# step's feature leaves no trace in the HIR (an error expression), so a
# function is also tagged by where klc made the diagnostics pushed while it
# was checked (`items`, `sites`): a later step's file, or one of check.rs's
# functions that a later step ports.
SITE_FILES = {
    'src/check/coverage.rs': 'b2', 'src/check/option.rs': 'b2', 'src/check/float.rs': 'b2',
    'src/check/ranges.rs': 'b2', 'src/check/range_values.rs': 'b2', 'src/check/tuples.rs': 'b2',
    'src/check/assert.rs': 'b2', 'src/check/varargs.rs': 'b2', 'src/check/c_globals.rs': 'b2',
    'src/check/generic.rs': 'c', 'src/check/traits.rs': 'c', 'src/check/user_ops.rs': 'c',
    'src/check/convert.rs': 'c', 'src/check/plainargs.rs': 'c', 'src/check/callonly.rs': 'c',
    'src/check/viewparams.rs': 'c',
    'src/check/closures.rs': 'd', 'src/check/combinators.rs': 'd', 'src/check/iter_for.rs': 'd',
    'src/check/collect.rs': 'd', 'src/check/sorts.rs': 'd',
    'src/check/dyn_.rs': 'SH4b', 'src/names/dyntrait.rs': 'SH4b',
}
# (The SH2b1 built review's MAJOR 1.) Files SH2b1 ported in part: b1's
# functions' sites are b1's (no tag); the rest, by function, a later
# step's. dyn_methods.rs is milestone E's `[dyn]T` methods: b1 up to the
# library helpers' calls (from `fid.expect`), c's after. cdata.rs: b1's
# `union_access`, `bit_fits` and `bitfield_no_view`; `union_compare`
# (`==` on a union) b2's.
PART_FILES = {
    'src/check/dyn_methods.rs': ('let fid = fid.expect("a helper");', 'c'),
}
PART_FNS = {
    'src/check/cdata.rs': {'union_compare': 'b2', 'holds_union': 'b2'},
}
_part_lines = {}


def _file_lines(f):
    if f not in _part_lines:
        try:
            _part_lines[f] = open(os.path.join(REPO, f)).read().split('\n')
        except OSError:
            _part_lines[f] = []
    return _part_lines[f]


def _fn_at(f, line):
    name = None
    for n, l in enumerate(_file_lines(f), 1):
        if n > line:
            break
        m = re.match(r'^\s*(?:pub(?:\(\w+\))? )?fn ([a-z_0-9]+)', l)
        if m:
            name = m.group(1)
    return name


# A refusal's operand type in klc's message is built in (`i64`, `str`,
# `[]u8`, `*T`, ...): b1's own refusal, not a user type's operators (c's).
BUILTIN_SHOWN = re.compile(r'^(?:[iu](?:8|16|32|64|128)|isize|usize|bool|str|f64|String|Formatter|\(|\[|\*|!|\{error\})')
# check.rs's functions a later step ports (the rest are b1's).
CHECK_FNS = {
    'b2': ['pattern', 'struct_pattern', 'range_pattern', 'bind_name', 'match_expr', 'let_else', 'variant', 'find_variant',
           'bare_variant', 'enum_name', 'const_global', 'const_value_ok', 'const_deps_first', 'global',
           'int_const', 'array_len', 'length_ok', 'len_in_range', 'fold_const', 'c_global', 'tuple', 'range',
           'if_let', 'while_let', 'try_expr'],
    'c': ['assoc_call', 'method_value', 'trait_call', 'type_args_value', 'qualified_value', 'trait_compound',
          'implicit_call_ok', 'targs_ok'],
    'd': ['closure', 'for_loop_iter'],
    'SH4b': ['wait_change', 'atomic', 'atomic_orders', 'ordering_const', 'reg_write', 'reg_read', 'reg_path',
             'find_reg', 'check_linux', 'trigger', 'write_value', 'warn_consuming', 'critical',
             'handler_body', 'misaligned', 'misaligned_no_view', 'shared_root', 'dyn_block', 'dyn_closure_hint'],
}
_check_map = None


_check_lines = None


def check_line(line):
    """src/check.rs's line `line` (from 1)."""
    global _check_lines
    if _check_lines is None:
        _check_lines = open(os.path.join(REPO, 'src/check.rs')).read().split('\n')
    return _check_lines[line - 1] if 0 < line <= len(_check_lines) else ''


def check_fn_at(line):
    """The check.rs function holding `line` (by `fn NAME` starts)."""
    global _check_map
    if _check_map is None:
        _check_map = []
        for n, l in enumerate(open(os.path.join(REPO, 'src/check.rs')), 1):
            m = re.match(r'^\s*(?:pub(?:\(crate\))? )?fn ([a-z_0-9]+)', l)
            if m:
                _check_map.append((n, m.group(1)))
    name = None
    for n, f in _check_map:
        if n > line:
            break
        name = f
    return name


def site_step(site, msg=''):
    """A diagnostic's step from where klc made it (`site`) and its message
    (`msg`)."""
    f, _, ln = site.rpartition(':')
    if f in SITE_FILES:
        return SITE_FILES[f]
    if f in PART_FILES and ln.isdigit():
        mark, step = PART_FILES[f]
        lines = _file_lines(f)
        at = next((n for n, l in enumerate(lines, 1) if mark in l), None)
        return step if at is not None and int(ln) > at else None
    if f in PART_FNS and ln.isdigit():
        return PART_FNS[f].get(_fn_at(f, int(ln)))
    if f == 'src/check.rs' and ln.isdigit():
        # A device register's refusals in b1's functions (`recv_not_place`'s
        # "register" case): the register paths are SH4b's. So are views
        # of `shared` and misaligned (packed) places.
        ln_text = check_line(int(ln))
        if 'a device register' in ln_text or 'misaligned_no_view(' in ln_text or 'shared_no_view(' in ln_text:
            return 'SH4b'
        # An operator refused on a type of the program's (or a type
        # parameter): its message comes with user_ops.rs's helps (c's). On
        # a built-in type it is b1's own refusal.
        m = re.search(r"operator `[^`]*` can't be applied to (.*)$|^cannot \w+ a value of type (.*)$", msg)
        if m:
            t = m.group(1) or m.group(2)
            return None if BUILTIN_SHOWN.match(t) else 'c'
        # "has no method": reached when no trait's method was found either,
        # and method lookup through traits is c's. ("has no field" is
        # b1's.)
        if 'has no method' in msg or re.search(r'has no function `\w+` here', msg):
            return 'c'
        # A trait's associated constant in a constant's value (`fold_const`):
        # resolving it is traits.rs's, c's.
        if "a trait's associated constant isn't one here" in msg:
            return 'c'
        fn = check_fn_at(int(ln))
        for step, names in CHECK_FNS.items():
            if fn in names:
                return step
    return None


def fn_site_tags(text, kind='fn'):
    """Each function item's tags from its diagnostics' sites: {KEY: tags}.
    (`kind` 'let|global|extern': the top-level variables' items, SH2b2.)"""
    sites = {int(a): b for a, b in re.findall(r'^site (\d+) (\S+)$', text, re.M)}
    k = text.find('\ndiagnostics\n')
    e = text.find('\nrendered\n', k) if k >= 0 else -1
    msgs = re.findall(r'^diag \S+ \S+ \w+ (.*)$', text[k:e] if k >= 0 else '', re.M)
    out = {}
    for lab, a, b in re.findall(r'^item (?:' + kind + r') (.*) (\d+) (\d+)$', text, re.M):
        t = set()
        for n in range(int(a), int(b)):
            s = site_step(sites.get(n, ''), msgs[n] if n < len(msgs) else '')
            if s:
                t.add(s)
        out[lab] = t
    return out


# ---- the run ------------------------------------------------------------------------

def targets_of(path):
    try:
        head = open(os.path.join(REPO, path), errors='replace').read(400)
    except OSError:
        return None
    m = re.search(r'^// targets: (.*)$', head, re.M)
    return m.group(1).split()[0] if m else None


def one(klc, f, forms):
    t = targets_of(f)
    tgt = ['--target', t] if t else []
    out = {}

    def run(args):
        r = oracle.run([klc] + args + [f], dict(os.environ), timeout=120)
        return r[1].decode('utf-8', 'replace') if r[0] != 'timeout' else ''
    if 'sigs' in forms:
        out['sigs'] = sigs_tags(run(['dump-hir', '--sigs'] + tgt), run(['dump-ast', '--merged']))
    if 'fns' in forms:
        text = run(['dump-hir', '--digest-builtin'] + tgt)
        traits = set(re.findall(r'^trait \d+ ("(?:[^"\\]|\\.)*")', text, re.M))
        out['fns'] = fn_tags(text, {x[1:-1] for x in traits})
    return f, out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--klc', default=default_klc())
    ap.add_argument('--forms', default='sigs,fns')
    ap.add_argument('--only')
    ap.add_argument('--jobs', type=int, default=8)
    ap.add_argument('--show', type=int, default=0, help='print the tags of the first N files')
    ap.add_argument('files', nargs='*')
    a = ap.parse_args()
    forms = a.forms.split(',')
    files = a.files or oracle.program_files([oracle.rel(p) for p in oracle.guide_blocks(os.path.expanduser('~/.cache/kl-sh2-tmp/tags/guide'))])
    if a.only:
        files = [f for f in files if re.search(a.only, f)]
    sig_count = {}
    fn_count = {}
    n_sig = n_fn = n_user = 0
    user_count = {}
    progs_free = 0
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for i, (f, out) in enumerate(ex.map(lambda f: one(a.klc, f, forms), files)):
            if 'sigs' in out:
                user = [(k, l, t) for k, l, t in out['sigs'] if 'table' not in t]
                for k, _, t in user:
                    lib = '$' in k
                    n_sig += 1
                    n_user += not lib
                    for s in t:
                        sig_count[s] = sig_count.get(s, 0) + 1
                        if not lib:
                            user_count[s] = user_count.get(s, 0) + 1
                    if not t and not lib:
                        user_count['none'] = user_count.get('none', 0) + 1
            if 'fns' in out:
                free = True
                for _, t in out['fns']:
                    n_fn += 1
                    # (Pending at a step when it holds a later step's feature.)
                    key = max((STEPS.index(s) for s in t), default=None)
                    fn_count[key] = fn_count.get(key, 0) + 1
                    if t:
                        free = False
                progs_free += free
            if i < a.show:
                print(f'== {f}')
                for k, l, t in out.get('sigs', []):
                    if t:
                        print(f'  sig {",".join(sorted(t))} {k}')
                for k, t in out.get('fns', []):
                    print(f'  fn {",".join(sorted(t)) or "-"} {k}')
    print(f'files {len(files)}')
    if 'sigs' in forms:
        print(f'sigs items {n_sig} (tables apart): ' + ', '.join(f'{s} {c} ({100 * c / max(n_sig, 1):.1f}%)' for s, c in sorted(sig_count.items())))
        print(f'  of them not naming a library item ($): {n_user}: ' + ', '.join(f'{s} {c} ({100 * c / max(n_user, 1):.1f}%)' for s, c in sorted(user_count.items())))
    if 'fns' in forms:
        print(f'functions {n_fn} (built-in modules\' apart: digests)')
        for st in STEPS[3:]:
            # Pending at step st: any feature of a later step.
            later = [STEPS.index(s) for s in STEPS[STEPS.index(st) + 1:]]
            c = sum(v for k, v in fn_count.items() if k is not None and k in later)
            print(f'  expected pending when {st} is built: {c} ({100 * c / max(n_fn, 1):.1f}%)')


if __name__ == '__main__':
    main()
