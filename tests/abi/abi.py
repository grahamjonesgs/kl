#!/usr/bin/env python3
"""The C ABI test (SELF_HOSTING_PLAN §150): every shape of value crossing between Kl and C, both
ways, checked at run time against the target's C compiler.

  tests/abi/abi.py [--klc K] [--target T] [--seed N] [--random N] [--checked] [-O N]
  tests/abi/abi.py --ll DIR ...    writes DIR/abi.kl, DIR/abi.c and DIR/abi.ll instead: a target
                                   klc can't link for here is finished elsewhere, `clang abi.ll
                                   abi.c klrt.c -DKL_MMIO_MOCK && ./a.out`

It makes a Kl program and a C file with the same types and, for each signature, four pieces:

  c_N   a C function, called by Kl: it checks every scalar of every argument, writes over its
        arguments (they are its own: Kl's must not change), and gives a result Kl checks
  k_N   the same as a Kl `export fn`, called by C

The values are fixed by the seed and different everywhere, narrow integers mostly negative or with
their top bit set, so a wrong register, slot, half or extension shows. A check that fails prints
the signature, the side and the scalar.

The signatures:
  - each shape of `shapes()` alone, there and back: scalars, C-like enums, structs of 1 to 24
    bytes, one to five f64s (AArch64's HFAs) in every nesting, f64s mixed with others, unions,
    bitfields, arrays with no elements;
  - each shape after 0 to 9 integers, after 0 to 9 f64s, and with narrow integers after it (the
    registers run out before, at and in the middle of it; Apple packs stack arguments);
  - each shape returned while the arguments fill the registers (a result through memory takes a
    pointer);
  - random signatures (--random N, 400);
  - variadic C functions, called by Kl with every promoted type after each kind of named parameter.

It exits 0 if every check holds. tests/suite.rs runs it (`-- abi`) for the machine it runs on."""
import argparse, os, random, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
LIMIT = 600  # seconds for the compiler, and for the program: one that hangs fails the test


class Scalar:
    def __init__(self, kl, c, bits, signed):
        self.kl, self.c, self.bits, self.signed = kl, c, bits, signed

    def cdecl(self, name):
        return f'{self.c} {name}'

    def value(self, r, bits=None):
        b = bits or self.bits
        if self.kl == 'f64':
            return r.randrange(-4000, 4000) / 8 + 0.0625
        if self.kl == 'bool':
            return r.randrange(2)
        if self.kl == 'Lev':
            return r.choice([-3, 0, 100])
        if self.kl == 'Wide':
            return r.choice([1, 60000])
        lo, hi = (-(1 << (b - 1)), (1 << (b - 1)) - 1) if self.signed else (0, (1 << b) - 1)
        k = r.randrange(4)
        if k == 0:
            return lo if self.signed else hi
        if k == 1:
            return -1 if self.signed else (1 << (b - 1)) | r.randrange(1 << (b - 1)) if b > 1 else 1
        return r.randint(lo, hi)

    def kl_lit(self, v):
        if self.kl == 'f64':
            return repr(v)
        if self.kl == 'bool':
            return 'true' if v else 'false'
        if self.kl == 'Lev':
            return {-3: 'Lev.Low', 0: 'Lev.Mid', 100: 'Lev.High'}[v]
        if self.kl == 'Wide':
            return {1: 'Wide.One', 60000: 'Wide.Many'}[v]
        return str(v)

    def c_lit(self, v):
        if self.kl == 'f64':
            return repr(v)
        if self.bits == 64 and self.signed:
            return f'(int64_t)0x{v & (1 << 64) - 1:x}ull'
        if self.bits == 64:
            return f'{v}ull'
        return f'({self.c})({v}ll)'

    def leaves(self, v, kl, c):
        yield kl, c, self, v


class Array:
    def __init__(self, t, n):
        self.t, self.n, self.kl = t, n, f'[{n}]{t.kl}'

    def cdecl(self, name):
        return self.t.cdecl(f'{name}[{self.n}]')

    def value(self, r):
        return [self.t.value(r) for _ in range(self.n)]

    def kl_lit(self, v):
        return '[' + ', '.join(self.t.kl_lit(x) for x in v) + ']'

    def c_lit(self, v):
        return '{' + ', '.join(self.t.c_lit(x) for x in v) + '}'

    def leaves(self, v, kl, c):
        for i, x in enumerate(v):
            yield from self.t.leaves(x, f'{kl}[{i}]', f'{c}[{i}]')


class Struct:
    """fields: (name, type) or (name, type, bits); a name `_` is an unnamed bitfield."""

    def __init__(self, name, fields, union=False):
        self.kl, self.union = name, union
        self.fields = [f if len(f) == 3 else (*f, None) for f in fields]

    def cdecl(self, name):
        return f'{self.kl} {name}'

    def named(self):
        return [f for f in self.fields if f[0] != '_']

    def one(self, r, f):
        return f[1].value(r, f[2]) if f[2] else f[1].value(r)

    def value(self, r):
        fs = self.named()
        if self.union:
            # The largest member, so that every byte is known.
            k = r.choice([k for k, f in enumerate(fs) if size(f[1]) == max(size(g[1]) for g in fs)])
            return k, self.one(r, fs[k])
        return [self.one(r, f) for f in fs]

    def parts(self, v):
        fs = self.named()
        return [(fs[v[0]], v[1])] if self.union else list(zip(fs, v))

    def kl_lit(self, v):
        return f'{self.kl} {{ ' + ', '.join(f'{f[0]}: {f[1].kl_lit(x)}' for f, x in self.parts(v)) + ' }'

    def c_lit(self, v):
        # (An array of no elements has no initialiser.)
        return '{' + ', '.join(f'.{f[0]} = {f[1].c_lit(x)}' for f, x in self.parts(v) if size(f[1])) + '}'

    def leaves(self, v, kl, c):
        for f, x in self.parts(v):
            yield from f[1].leaves(x, f'{kl}.{f[0]}', f'{c}.{f[0]}')

    def kl_def(self):
        w = 'union' if self.union else 'struct'
        fs = ', '.join(f'{n}: {t.kl}' + ('' if b is None else f' bits {b}') for n, t, b in self.fields)
        return f'{w} {self.kl} {{ {fs} }}'

    def c_def(self):
        w = 'union' if self.union else 'struct'
        fs = ' '.join(t.cdecl('' if n == '_' else n).strip() + ('' if b is None else f' : {b}') + ';' for n, t, b in self.fields)
        return f'typedef {w} {{ {fs} }} {self.kl};'


def size(t):
    """Bytes of the scalars in `t` (padding left out): only to compare a union's members."""
    if isinstance(t, Scalar):
        return t.bits // 8 or 1
    if isinstance(t, Array):
        return t.n * size(t.t)
    return (max if t.union else sum)([size(f[1]) for f in t.fields] or [0])


I8, U8 = Scalar('i8', 'int8_t', 8, True), Scalar('u8', 'uint8_t', 8, False)
I16, U16 = Scalar('i16', 'int16_t', 16, True), Scalar('u16', 'uint16_t', 16, False)
I32, U32 = Scalar('i32', 'int32_t', 32, True), Scalar('u32', 'uint32_t', 32, False)
I64, U64 = Scalar('i64', 'int64_t', 64, True), Scalar('u64', 'uint64_t', 64, False)
F64, BOOL = Scalar('f64', 'double', 64, True), Scalar('bool', 'bool', 8, False)
LEV, WIDE = Scalar('Lev', 'int8_t', 8, True), Scalar('Wide', 'uint16_t', 16, False)
SCALARS = [I8, U8, I16, U16, I32, U32, I64, U64, F64, BOOL, LEV, WIDE]
NARROW = [I8, U8, I16, U16, I32, U32, BOOL, LEV, WIDE]


def shapes():
    s = []

    def st(name, *fields, union=False):
        t = Struct(name, fields, union)
        s.append(t)
        return t

    def by(name):
        return next(t for t in s if t.kl == name)

    for n in [*range(1, 10), 11, 12, 13, 15, 16, 17, 24]:
        st(f'B{n}', ('a', Array(U8, n)))
    for n in [1, 2, 3, 4, 5, 8]:
        st(f'H{n}', ('a', Array(I16, n)))
    for n in [1, 2, 3, 4, 5]:
        st(f'W{n}', ('a', Array(I32, n)))
    for n in [1, 2, 3, 4]:
        st(f'X{n}', ('a', Array(I64, n)))
    # f64s: homogeneous up to four.
    st('D1', ('x', F64))
    d2 = st('D2', ('x', F64), ('y', F64))
    st('D3', ('x', F64), ('y', F64), ('z', F64))
    st('D4', ('x', F64), ('y', F64), ('z', F64), ('w', F64))
    st('D5', ('a', Array(F64, 5)))
    st('DA3', ('a', Array(F64, 3)))
    st('DN3', ('p', d2), ('z', F64))
    st('DN4', ('p', Array(d2, 2)))
    st('DN5', ('p', Array(d2, 2)), ('z', F64))
    st('DW', ('p', by('D1')))
    # f64s with others: not homogeneous.
    st('DI', ('x', F64), ('n', I64))
    st('ID', ('n', I64), ('x', F64))
    st('DB', ('x', F64), ('b', I8))
    st('BD', ('b', I8), ('x', F64))
    st('DDI', ('x', F64), ('y', F64), ('n', I32))
    st('DDDB', ('x', F64), ('y', F64), ('z', F64), ('b', BOOL))
    # Mixed integers, with holes.
    st('M4', ('a', I8), ('b', I16))
    st('M8', ('a', U8), ('b', I32))
    st('M12', ('a', I32), ('b', U16), ('c', Array(I8, 6)))
    st('M16', ('a', I8), ('b', I64))
    st('M16b', ('a', I64), ('b', I8))
    m = st('MIn', ('x', I16), ('y', U8))
    st('MNest', ('m', Array(m, 3)), ('b', BOOL))
    st('ME', ('e', LEV), ('w', WIDE), ('b', BOOL))
    st('M24', ('a', I8), ('b', I64), ('c', I16))
    # Unions.
    u = st('UF', ('d', F64), ('i', I64), union=True)
    st('UH2', ('d', F64), ('p', d2), union=True)
    st('UH4', ('d', F64), ('e', Array(F64, 4)), union=True)
    st('UM', ('p', d2), ('i', I32), union=True)
    st('US', ('a', Array(U8, 3)), ('h', I16), union=True)
    st('UBig', ('a', Array(I64, 5)), ('d', F64), union=True)
    st('SU', ('u', u), ('z', F64))
    st('SUH', ('u', by('UH2')), ('z', F64))
    # Arrays of no elements: C's struct isn't homogeneous then.
    st('ZF', ('x', F64), ('z', Array(F64, 0)))
    z = st('ZI', ('z', Array(I32, 0)), ('x', F64), ('y', F64))
    st('ZN', ('a', z), ('y', F64))
    # Bitfields.
    st('F1', ('a', I32, 3), ('b', U32, 7))
    st('F2', ('a', U8, 6), ('b', U8, 4), ('c', U32, 30), ('d', U32, 4), ('e', I16, 9), ('_', U8, 3), ('f', I64, 33))
    st('F3', ('a', U8, 3), ('_', U32, 0), ('b', U8))
    # Unnamed bitfields, no part of the value: with f64s, before one, and alone.
    st('PA', ('x', F64), ('_', U32, 5))
    st('PB', ('x', F64), ('y', F64), ('_', U32, 23))
    st('PC', ('_', U32, 14), ('q', F64), union=True)
    st('PD', ('a', Array(F64, 2)), ('_', U64, 40))
    st('PE', ('_', U64, 40), ('x', F64))
    st('PF', ('_', U64, 40), ('n', I64))
    g = st('PG', ('_', U64, 40))
    st('PH', ('_', U64, 64), ('_', U64, 64), ('_', U64, 64), ('_', U64, 64), ('_', U64, 64))
    st('PI', ('g', g), ('x', F64))
    st('PJ', ('x', F64), ('_', U32, 0))
    return s


class Sig:
    def __init__(self, r, params, ret, varargs=()):
        self.params, self.ret, self.varargs = params, ret, varargs
        self.vals = [p.value(r) for p in params]
        self.other = [p.value(r) for p in params]
        self.rv = ret.value(r) if ret else None
        self.vv = [p.value(r) for p in varargs]


def signatures(r, extra):
    sh = shapes()
    out = [Sig(r, [t], t) for t in SCALARS + sh]
    for t in sh:
        for n in range(1, 10):
            out.append(Sig(r, [I64] * n + [t, I8, I64, I16], r.choice(SCALARS)))
            out.append(Sig(r, [F64] * n + [t, F64, I8, U8], r.choice(SCALARS)))
        out.append(Sig(r, [I64, F64] * 7 + [t, BOOL, t, I32], t))
        out.append(Sig(r, [t] * 6, t))
        out.append(Sig(r, [r.choice(NARROW) for _ in range(14)], t))
    # Narrow integers alone past the registers: Apple's stack packs them.
    for _ in range(30):
        out.append(Sig(r, [r.choice(NARROW) for _ in range(r.randrange(9, 20))], r.choice(NARROW)))
    for _ in range(extra):
        n = r.randrange(0, 13)
        out.append(Sig(r, [r.choice(SCALARS) if r.random() < 0.5 else r.choice(sh) for _ in range(n)], r.choice([None, *SCALARS, *sh])))
    var = [I32, U32, I64, U64, F64, I8, U8, I16, U16, BOOL]
    for lead in [[], [I64] * 8, [F64] * 8, [I64] * 7, *[[t] for t in sh], *[[I64] * 7 + [t] for t in sh[::3]]]:
        out.append(Sig(r, lead + [I32], I64, [r.choice(var) for _ in range(r.randrange(1, 12))]))
    return sh, out


C_HEAD = '''/* Made by tests/abi/abi.py. */
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

static int64_t wrong, checks;
void bad(int64_t sig, int64_t side, int64_t leaf)
{
	static const char *const what[] = { "Kl calls C: argument", "Kl calls C: result", "Kl calls C: Kl's own value after, argument",
		"C calls Kl: argument", "C calls Kl: result", "C calls Kl: C's own value after, argument" };
	wrong++;
	printf("signature %d, %s scalar %d is wrong\\n", (int)sig, what[side], (int)leaf);
	fflush(stdout);
}
void checked(int64_t n) { checks += n; }
int64_t report(int64_t n)
{
	printf("%d signatures, %d scalars checked, %d wrong\\n", (int)n, (int)checks, (int)wrong);
	return wrong;
}
/* A value the compiler can't see through. */
#define HIDE(x) __asm__ volatile("" : : "r"(&(x)) : "memory")
'''


def generate(seed, extra):
    r = random.Random(seed)
    sh, sigs = signatures(r, extra)
    kl = ['// Made by tests/abi/abi.py.', 'enum Lev: i8 { Low = -3, Mid = 0, High = 100 }', 'enum Wide: u16 { One = 1, Many = 60000 }']
    c = [C_HEAD]
    kl += [t.kl_def() for t in sh]
    c += [t.c_def() for t in sh]
    kl += ['extern fn bad(sig: i64, side: i64, leaf: i64);', 'extern fn checked(n: i64);', 'extern fn report(n: i64) -> i64;', 'extern fn sizes(which: i64) -> u64;']
    c.append('uint64_t sizes(int64_t which) { static const uint64_t s[] = {' + ', '.join(f'sizeof({t.kl}), _Alignof({t.kl})' for t in sh) + '}; return s[which]; }')
    main = []
    for i, t in enumerate(sh):
        main.append(f'    if size_of({t.kl}) != unsafe {{ sizes({2 * i}) }} || align_of({t.kl}) != unsafe {{ sizes({2 * i + 1}) }} {{ print("{t.kl}: another layout\\n"); }}')

    def kl_checks(vals, side, n):
        """`if` statements for each leaf of (type, value, path)s."""
        out, k = [], 0
        for t, v, p in vals:
            for path, _, s, x in t.leaves(v, p, p):
                out.append(f'        if {path} != {s.kl_lit(x)} {{ bad({n}, {side}, {k}); }}')
                k += 1
        return out + [f'        checked({k});']

    def c_checks(vals, side, n):
        out, k = [], 0
        for t, v, p in vals:
            for _, path, s, x in t.leaves(v, p, p):
                out.append(f'\tif ({path} != {s.c_lit(x)}) bad({n}, {side}, {k});')
                k += 1
        return out + [f'\tchecked({k});']

    def c_const(t, v, name):
        return f'\t{t.cdecl(name)} = {t.c_lit(v)}; HIDE({name});'

    for n, s in enumerate(sigs):
        ps = list(enumerate(s.params))
        kp = ', '.join(f'a{i}: {p.kl}' for i, p in ps)
        cp = ', '.join(p.cdecl(f'a{i}') for i, p in ps)
        cr = s.ret.cdecl('').strip() if s.ret else 'void'
        kr = f' -> {s.ret.kl}' if s.ret else ''
        own = [(p, s.vals[i], f'a{i}') for i, p in ps]
        rets = [(s.ret, s.rv, 'r')] if s.ret else []
        # Kl calls C.
        dots = ', ...' if s.varargs else ''
        kl.append(f'extern fn c_{n}({kp}{dots}){kr};')
        c.append(f'{cr} c_{n}({cp or "void"}{dots})\n{{')
        c += c_checks(own, 0, n)
        if s.varargs:
            c.append(f'\tva_list ap; va_start(ap, a{len(s.params) - 1});')
            for i, (t, v) in enumerate(zip(s.varargs, s.vv)):
                ct = 'int' if t.bits < 32 else t.c
                c.append(f'\tif (va_arg(ap, {ct}) != {t.c_lit(v)}) bad({n}, 0, {1000 + i});')
            c.append(f'\tva_end(ap); checked({len(s.varargs)});')
        # (It writes over its own arguments.)
        for i, p in ps:
            if isinstance(p, Struct):
                c.append(f'\ta{i} = ({p.kl}){p.c_lit(s.other[i])}; HIDE(a{i});')
        if s.ret:
            c.append(c_const(s.ret, s.rv, 'r'))
            c.append('\treturn r;')
        c.append('}')
        kl.append(f'fn t_{n}() {{\n    unsafe {{')
        for i, p in ps:
            kl.append(f'        let a{i} = {p.kl_lit(s.vals[i])};' if isinstance(p, Struct) else f'        let a{i}: {p.kl} = {p.kl_lit(s.vals[i])};')
        for i, (t, v) in enumerate(zip(s.varargs, s.vv)):
            kl.append(f'        let v{i}: {t.kl} = {t.kl_lit(v)};')
        args = ', '.join([f'a{i}' for i, _ in ps] + [f'v{i}' for i in range(len(s.varargs))])
        kl.append(f'        {"let r = " if s.ret else ""}c_{n}({args});')
        kl += kl_checks(rets, 1, n) + kl_checks(own, 2, n)
        kl.append('    }\n}')
        main.append(f'    t_{n}();')
        if s.varargs:
            continue
        # C calls Kl.
        kl.append(f'export fn k_{n}({kp}){kr} {{\n    unsafe {{')
        kl += kl_checks(own, 3, n)
        kl.append('    }')
        if s.ret:
            kl.append(f'    {s.ret.kl_lit(s.rv)}')
        kl.append('}')
        c.append(f'{cr} k_{n}({cp or "void"});\nvoid r_{n}(void)\n{{')
        c += [c_const(p, s.vals[i], f'a{i}') for i, p in ps]
        call = f'k_{n}({", ".join(f"a{i}" for i, _ in ps)});'
        c.append(f'\t{s.ret.cdecl("r")} = {call}' if s.ret else f'\t{call}')
        c += c_checks(rets, 4, n) + c_checks(own, 5, n)
        c.append('}')
        kl.append(f'extern fn r_{n}();')
        main.append(f'    unsafe {{ r_{n}(); }}')
    # (In groups: one `main` of thousands of calls is slow to check.)
    groups = [main[i:i + 200] for i in range(0, len(main), 200)]
    for g, lines in enumerate(groups):
        kl.append(f'fn g_{g}() {{\n' + '\n'.join(lines) + '\n}')
    kl.append('fn main() -> i32 {\n' + ''.join(f'    g_{g}();\n' for g in range(len(groups))) + f'    if unsafe {{ report({len(sigs)}) }} == 0 {{ 0 }} else {{ 1 }}\n}}')
    return '\n'.join(kl) + '\n', '\n'.join(c) + '\n'


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--klc', default=os.environ.get('KLC', os.path.join(REPO, 'build', 'klc')))
    ap.add_argument('--target', default=None, help="default: this machine's")
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--random', type=int, default=400)
    ap.add_argument('--checked', action='store_true')
    ap.add_argument('-O', default='2')
    ap.add_argument('--ll', metavar='DIR')
    a = ap.parse_args()
    if a.target is None:
        a.target = 'arm64-macos' if sys.platform == 'darwin' else 'x86_64-linux'
    kl, c = generate(a.seed, a.random)
    opts = ['--target', a.target] + (['--checked'] if a.checked else [])
    with tempfile.TemporaryDirectory(prefix='kl-abi-') as tmp:
        d = a.ll or tmp
        os.makedirs(d, exist_ok=True)
        for name, text in (('abi.kl', kl), ('abi.c', c)):
            with open(os.path.join(d, name), 'w') as f:
                f.write(text)
        if a.ll:
            return subprocess.run([a.klc, 'build', 'abi.kl', *opts, '--emit-ll', '-o', 'abi.ll'], cwd=d).returncode
        p = subprocess.run([a.klc, 'build', 'abi.kl', 'abi.c', *opts, f'-O{a.O}', '-o', 'abi'], cwd=d, timeout=LIMIT)
        if p.returncode:
            return p.returncode
        p = subprocess.run([os.path.join(d, 'abi')], cwd=d, capture_output=True, text=True, errors='replace', timeout=LIMIT)
        out = (p.stdout + p.stderr).splitlines()
        print('\n'.join(out[:60] + ([f'({len(out) - 60} lines more)'] if len(out) > 60 else [])))
        if p.returncode < 0:
            print(f'abi.py: the program was killed by signal {-p.returncode}')
        return 0 if p.returncode == 0 and out and out[-1].endswith(', 0 wrong') else 1


if __name__ == '__main__':
    try:
        sys.exit(main())
    except subprocess.TimeoutExpired as e:
        sys.exit(f'abi.py: {e.cmd[0]} was stopped after {e.timeout} s')
