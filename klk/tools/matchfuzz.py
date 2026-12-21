#!/usr/bin/env python3
"""matchfuzz.py: random `match`es, two compilers' `klc check` compared (KF19, SELF_HOSTING_PLAN §98).

    klk/tools/matchfuzz.py --klc KLC --base KLC [--seeds 1,2,...] [--count N]
                           [--big | --huge [--wide]] [--keep DIR] [--timeout SECONDS]

Writes random programs of `match`es and runs `KLC check` and `BASE check` on each; the exit
status, stdout and stderr must be the same byte for byte. Prints, per seed, the programs run,
how many differ and how many reached "too complex"; exits 1 if any differ. A differing program
is kept (in --keep DIR, else in a temporary directory that is then left in place); the others
are removed. Seeds run in parallel, one process each. Not part of the gates.

The default form (the KF19 review's fuzz.py): programs of 6 functions with 1 to 3 `match`es each,
of 1 to 25 arms (60 with --big), over i64, u8, i8, bool, str, a 4-variant enum, `T { X(u8),
Y(bool), Z }`, `Option<u8|E|T|(u8, bool)>`, `(u8, bool)`, `(bool, Option<bool>)` and a struct
(with `..`); literals (pools heavy on the u8/i8/i64 boundaries), one-value, inclusive, exclusive
and open ranges, alternatives at the head and nested, `_`, bindings, guards, `match`es inside
arm bodies, and about 1% wrongly typed patterns. --huge (the review's bigfuzz.py): one `match` of
200, 500 or 1,500 random arms; --wide draws i64 literals from 2,500 values and strings from
3,000. The generators are the review's: the same seed gives the same programs.

What it is for is comparing a change to cover.kl or check_patterns.kl's `check_coverage` with the build
before it, with klk built (`klc build --target x86_64-linux klk/main.kl -o K`) from trees whose
klk/cover.kl differs as follows:
- as is: the diagnostics;
- `COVERAGE_LIMIT` set to 13 or 150 (both sides): where "too complex" is reached;
- step traces (both sides): `use os;` after `use ovf;`, and first in `Cov.start`
  `os.eprint(format("STEPS ", self.steps, "\\n"));`, so each `match`'s tick count is printed;
- `IX_MIN` set low (3, 11) on the new side: the indexed path (`Top`) in small `match`es, and its
  start part way through one (§98.9).
"""
import argparse
import concurrent.futures
import os
import random
import subprocess
import sys
import tempfile

PRELUDE = """enum E { A, B, C, D }
enum T { X(u8), Y(bool), Z }
struct P { a: u8, b: bool }
"""

TYPES = ["i64", "u8", "i8", "bool", "str", "E", "T", "Option<u8>", "Option<E>",
         "(u8, bool)", "P", "Option<(u8, bool)>", "(bool, Option<bool>)", "Option<T>"]

U8_POOL = [0, 1, 2, 3, 4, 5, 9, 10, 100, 126, 127, 128, 129, 200, 253, 254, 255]
I8_POOL = [-128, -127, -126, -5, -2, -1, 0, 1, 2, 5, 100, 126, 127]
I64_POOL = [0, 1, 2, 3, 5, 7, 10, -1, -2, 100, 9223372036854775807, -9223372036854775808,
            4611686018427387904]

# --wide (set by `huge`): strings from a pool of 3,000.
WIDE = False


def lit_int(t, r):
    if t == "u8":
        v = r.choice(U8_POOL) if r.random() < 0.85 else r.randint(0, 255)
        if v == 255 and r.random() < 0.3:
            return "u8.MAX", v
        return str(v), v
    if t == "i8":
        v = r.choice(I8_POOL) if r.random() < 0.85 else r.randint(-128, 127)
        if v == -128 and r.random() < 0.3:
            return "i8.MIN", v
        if v == 127 and r.random() < 0.3:
            return "i8.MAX", v
        return str(v), v
    v = r.choice(I64_POOL)
    if v == -9223372036854775808:
        return "i64.MIN", v
    if v == 9223372036854775807:
        return ("i64.MAX" if r.random() < 0.5 else str(v)), v
    return str(v), v


def bounds(t):
    return {"u8": (0, 255), "i8": (-128, 127), "i64": (-(1 << 63), (1 << 63) - 1)}[t]


def int_pat(t, r):
    k = r.random()
    if k < 0.45:
        return lit_int(t, r)[0]
    lo, hi = bounds(t)
    a, av = lit_int(t, r)
    b, bv = lit_int(t, r)
    if av > bv:
        a, av, b, bv = b, bv, a, av
    if k < 0.6:
        return f"{a}..={b}"  # may be one value
    if k < 0.7:
        if av == bv:
            return f"{a}..={a}"
        return f"{a}..{b}"
    if k < 0.8:
        return f"{a}.."
    if k < 0.85:
        if bv == lo:
            return f"{b}..={b}"
        return f"..{b}" if r.random() < 0.5 else f"..={b}"
    return f"{a}..={a}"


def pat(t, r, d, top=False, bind_ok=False):
    """A pattern of type t; d is the depth left."""
    if WIDE and t == "str" and r.random() < 0.9:
        return '"s%d"' % r.randint(0, 3000)
    if r.random() < (0.05 if top else 0.18):
        if bind_ok and r.random() < 0.5:
            return "v"
        return "_"
    if d > 0 and r.random() < 0.18:
        n = r.randint(2, 3)
        return " | ".join(pat(t, r, d - 1) for _ in range(n))
    if t in ("u8", "i8", "i64"):
        return int_pat(t, r)
    if t == "bool":
        return r.choice(["true", "false"])
    if t == "str":
        return r.choice(['"a"', '"b"', '""', '"c"', '"a"'])
    if t == "E":
        return r.choice(["E.A", "E.B", "E.C", "E.D"])
    if t == "T":
        k = r.randint(0, 2)
        if k == 0:
            return f"T.X({pat('u8', r, d - 1)})"
        if k == 1:
            return f"T.Y({pat('bool', r, d - 1)})"
        return "T.Z"
    if t.startswith("Option<"):
        inner = t[7:-1]
        if r.random() < 0.3:
            return "None"
        return f"Some({pat(inner, r, d - 1)})"
    if t == "(u8, bool)":
        return f"({pat('u8', r, d - 1)}, {pat('bool', r, d - 1)})"
    if t == "(bool, Option<bool>)":
        return f"({pat('bool', r, d - 1)}, {pat('Option<bool>', r, d - 1)})"
    if t == "P":
        if r.random() < 0.3:
            return f"P {{ a: {pat('u8', r, d - 1)}, .. }}"
        if r.random() < 0.2:
            return f"P {{ b: {pat('bool', r, d - 1)}, .. }}"
        return f"P {{ a: {pat('u8', r, d - 1)}, b: {pat('bool', r, d - 1)} }}"
    raise Exception(t)


def bad_pat(t, r):
    """A pattern of the wrong type: an error part way through the check."""
    return r.choice(['"zz"', "E.B", "true", "300", "Some(1)", "T.Z"])


PARAM = {t: f"p{i}" for i, t in enumerate(TYPES)}


def match_expr(t, scrut, r, nest, arms_max):
    n = r.randint(1, arms_max)
    lines = [f"match {scrut} {{"]
    for i in range(n):
        p = pat(t, r, 2, top=True, bind_ok=True)
        if r.random() < 0.01:
            p = bad_pat(t, r)
        guard = ""
        if r.random() < 0.15:
            guard = " if c" if p != "v" or r.random() < 0.5 else " if c && v == v"
        body = str(i)
        if nest > 0 and r.random() < 0.12:
            t2 = r.choice(TYPES)
            body = "{ let _ = " + match_expr(t2, PARAM[t2], r, nest - 1, 8) + "; " + str(i) + " }"
        lines.append(f"    {p}{guard} => {body},")
    if r.random() < 0.3:
        lines.append(f"    _ => {n},")
    lines.append("}")
    return "\n".join(lines)


def program(r, nfn, arms_max):
    """The default form: nfn functions of 1 to 3 `match`es."""
    params = ", ".join(f"{PARAM[t]}: {t}" for t in TYPES) + ", c: bool"
    out = [PRELUDE]
    for f in range(nfn):
        t = r.choice(TYPES)
        out.append(f"fn f{f}({params}) -> i64 {{")
        m = r.randint(1, 3)
        for j in range(m):
            tj = t if j == 0 else r.choice(TYPES)
            out.append(f"    let r{j} = " + match_expr(tj, PARAM[tj], r, 1, arms_max).replace("\n", "\n    ") + ";")
        out.append("    " + " + ".join(f"r{j}" for j in range(m)))
        out.append("}")
    out.append("fn zz(c: bool) -> i64 { match c { _ => 0 } }\nfn main() {}")
    return "\n".join(out) + "\n"


def huge_program(r, wide):
    """--huge: one `match` of 200, 500 or 1,500 arms."""
    if wide:
        t = r.choice(["i64", "i64", "str", "Option<u8>", "T", "(u8, bool)"])
    else:
        t = r.choice(["u8", "i8", "i64", "str", "Option<u8>", "T", "E", "(u8, bool)", "Option<E>"])
    n = r.choice([200, 500, 1500])
    lines = [PRELUDE, f"fn f(x: {t}, c: bool) -> i64 {{", "    match x {"]
    for i in range(n):
        p = pat(t, r, 2, top=True, bind_ok=False)
        if p == "_" and r.random() < 0.9:
            p = pat(t, r, 1)
            if p == "_":
                continue
        g = " if c" if r.random() < 0.1 else ""
        lines.append(f"        {p}{g} => {i},")
    if r.random() < 0.5:
        lines.append("        _ => 0,")
    lines += ["    }", "}", "fn zz(c: bool) -> i64 { match c { _ => 0 } }", "fn main() {}", ""]
    return "\n".join(lines)


def check(klc, path, timeout):
    try:
        p = subprocess.run([klc, "check", path], capture_output=True, timeout=timeout)
        return p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        return "timeout", b"", b""


def run_seed(seed, a):
    """One seed's programs; returns (seed, count, differ, too_complex, kept paths)."""
    global WIDE
    r = random.Random(seed)
    if a.huge and a.wide:
        WIDE = True
        I64_POOL[:] = [r.randint(-3000, 3000) for _ in range(2500)] + [-9223372036854775808, 9223372036854775807]
        U8_POOL[:] = list(range(256))
    differ, complex_, kept = 0, 0, []
    for i in range(a.count):
        if a.huge:
            src = huge_program(r, a.wide)
        else:
            src = program(r, 6, 60 if a.big else 25)
        path = os.path.join(a.keep, f"m{seed}_{i}.kl")
        with open(path, "w") as fh:
            fh.write(src)
        x = check(a.klc, path, a.timeout)
        y = check(a.base, path, a.timeout)
        if x != y or x[0] == "timeout":
            differ += 1
            kept.append(path)
            continue
        if b"too complex" in x[1] + x[2]:
            complex_ += 1
        os.remove(path)
    return seed, a.count, differ, complex_, kept


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--klc", required=True)
    ap.add_argument("--base", required=True)
    ap.add_argument("--seeds", default="1,2,3,4,5,6,7,8")
    ap.add_argument("--count", type=int, default=100, help="programs per seed")
    ap.add_argument("--big", action="store_true", help="up to 60 arms (default form)")
    ap.add_argument("--huge", action="store_true", help="one match of 200, 500 or 1,500 arms")
    ap.add_argument("--wide", action="store_true", help="with --huge: wide literal pools")
    ap.add_argument("--keep", help="where programs go (differing ones stay)")
    ap.add_argument("--timeout", type=float, default=300.0, help="seconds per run")
    a = ap.parse_args()
    if a.wide and not a.huge:
        ap.error("--wide goes with --huge")
    a.klc = os.path.abspath(a.klc)
    a.base = os.path.abspath(a.base)
    tmp = not a.keep
    a.keep = os.path.abspath(a.keep) if a.keep else tempfile.mkdtemp(prefix="matchfuzz-")
    os.makedirs(a.keep, exist_ok=True)
    seeds = [int(s) for s in a.seeds.split(",")]
    total = 0
    with concurrent.futures.ProcessPoolExecutor(max_workers=len(seeds)) as ex:
        for seed, n, d, c, kept in ex.map(run_seed, seeds, [a] * len(seeds)):
            total += d
            print(f"seed {seed}: {n} programs, {d} differ, {c} too complex", flush=True)
            for k in kept:
                print(f"  DIFF {k}", flush=True)
    if tmp and total == 0 and not os.listdir(a.keep):
        os.rmdir(a.keep)
    sys.exit(1 if total else 0)


if __name__ == "__main__":
    main()
