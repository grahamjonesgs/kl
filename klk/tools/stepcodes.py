#!/usr/bin/env python3
"""Count plan step-code references in klk's source, by family and by file.

    klk/tools/stepcodes.py [--top N] [--files N] [--codes MIN] [--family NAME] [--all]

klk's comments cite step codes (`LD587`, `KF19`, `LT2x`, `R4b`, `SH5h`, `P8c`, ...) that point
into SELF_HOSTING_PLAN.md, KL_LANGUAGE_PLAN.md and OPEN_ITEMS_HISTORY.md.
klk/GLOSSARY.md says what each family means;
this script produces the counts that file quotes, so they can be refreshed.

What is scanned: klk/*.kl and lib/*.kl (the text after `//`, which covers `//!` and `///`),
klk/tools/* (the whole file, any type), and, with --all, nothing more. Counts are references,
not distinct codes; the per-code table lists the distinct ones.

Families are by regular expression (the FAMILIES table). Two families are told apart by file:
the language server's phase codes `R1`..`R7` (files lsp*, super, pipeline) against the checker's
rule labels `R1`..`R9` (every other file). Rule labels are only counted where they are named
rules (F1..F8, X1..X9, G1..G7, W1..W4, R9); the many one-off review labels (`M1` for a
review's major finding 1, `N2` a nit) are local to one plan section and are not counted.
"""
import argparse
import collections
import os
import re
import sys

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))

# (name, regex, short description). Each token the regex matches is one reference.
FAMILIES = [
    ("LD", r"\bLD\d+\b", "language decisions of the LT (lifetimes) design, KL_LANGUAGE_PLAN §38"),
    ("LANGDEC", r"\b(?:JD|YD|VA|VB|AD|ED|ID|IB|WD|CD)\d+\b",
     "language decisions of earlier milestones (J, Y, V-a, V-b, A, E, I, W)"),
    ("KF", r"\bKF\d+[a-z]?\b", "klk fixes: bugs found while building and reviewing klk"),
    ("LT", r"\bLT(?:-S|\d+[a-z]*\+?(?:-\d[a-z]?)?)(?![\w])", "named lifetimes, steps LT-S, LT1..LT3"),
    ("SH", r"\bSHM?\d+[a-z]?\d?(?:-\d)?(?![\w])", "self-hosting steps SH0..SH6 and the memory steps SHM"),
    ("MILESTONE", r"\b(?:TH|CC|OP|LH|V-[ab]\d?|J-b|Q2)\b|\bmilestone [A-Z]\b",
     "language milestones: tuple holes, call mode, closures, adapters, Q2, ..."),
    ("PHASE_R", None, "post-h2 phase A, language server speed: R1..R7, R4a, R4b"),
    ("PHASE_C", r"\bC[1-3]\b", "post-h2 phase A, crash recovery: C1 lost edit, C2 watchdog, C3 lazy restore"),
    ("PHASE_P", r"\bP[0-9][a-e]?\b", "post-h2 phase B and C: P1 comments .. P9 names"),
    ("PHASE_D", r"\bD[1-3]\b", "post-h2 phase B and D: D1 fast build, D2 build id, D3 UTF-8"),
    ("LINT", r"\bL[1-8][a-c]?\b", "klc lint design: L1a rules .. L8 library linted"),
    ("RULE", None, "the loans' and checker's named rules: F1..F8, G1..G7, R1..R9, W1..W4, X1..X9"),
    ("SECTION", r"§\s?\d+(?:\.\d+)*", "section references (of SELF_HOSTING_PLAN unless a name precedes)"),
]
RULE_RE = re.compile(r"\b(?:F[1-8]|X[1-9]|G[1-7][a-z]?|W[1-4]|R[1-9]H?)\b")
PHASE_R_RE = re.compile(r"\bR[1-7][ab]?\b")
LSP_FILE = re.compile(r"^(lsp|super|pipeline)")


def source_files():
    out = []
    for d, kind in (("klk", ".kl"), ("lib", ".kl")):
        base = os.path.join(ROOT, d)
        for n in sorted(os.listdir(base)):
            if n.endswith(kind):
                out.append((os.path.join(d, n), True))
    tools = os.path.join(ROOT, "klk", "tools")
    for n in sorted(os.listdir(tools)):
        p = os.path.join(tools, n)
        if os.path.isfile(p) and n != "stepcodes.py" and not n.endswith((".txt", ".lst", ".rs")):
            out.append((os.path.join("klk", "tools", n), False))
    return out


def text_of(path, comments_only):
    with open(os.path.join(ROOT, path), encoding="utf-8", errors="replace") as f:
        lines = f.read().split("\n")
    if not comments_only:
        return "\n".join(lines)
    out = []
    for ln in lines:
        i = ln.find("//")
        if i >= 0:
            out.append(ln[i:])
    return "\n".join(out)


def scan():
    """Returns {family: Counter(code)}, {family: Counter(file)}."""
    codes = {f[0]: collections.Counter() for f in FAMILIES}
    files = {f[0]: collections.Counter() for f in FAMILIES}
    for path, comments_only in source_files():
        text = text_of(path, comments_only)
        stem = os.path.basename(path)
        for name, rx, _ in FAMILIES:
            if name == "PHASE_R":
                found = PHASE_R_RE.findall(text)
                found = [c for c in found if c[2:] in ("a", "b") or LSP_FILE.match(stem)]
            elif name == "RULE":
                found = RULE_RE.findall(text)
                if LSP_FILE.match(stem):
                    found = [c for c in found if not PHASE_R_RE.fullmatch(c) or c == "R9"]
                found = [c for c in found if not (PHASE_R_RE.fullmatch(c) and c[2:] in ("a", "b"))]
            else:
                found = [m if isinstance(m, str) else m for m in re.findall(rx, text)]
                found = [re.sub(r"\s+", " ", c) for c in found]
            for c in found:
                codes[name][c] += 1
                files[name][path] += 1
    return codes, files


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--top", type=int, default=0, help="show the N most-cited codes of each family")
    ap.add_argument("--files", type=int, default=0, help="show the N files citing each family most")
    ap.add_argument("--codes", type=int, default=0, help="list every code cited at least MIN times")
    ap.add_argument("--family", help="restrict --top/--files/--codes to one family")
    a = ap.parse_args()
    codes, files = scan()
    print(f"{'family':10} {'refs':>6} {'distinct':>8} {'files':>6}  what")
    total = 0
    for name, _, desc in FAMILIES:
        n = sum(codes[name].values())
        total += n
        print(f"{name:10} {n:6d} {len(codes[name]):8d} {len(files[name]):6d}  {desc}")
    print(f"{'total':10} {total:6d}")
    for name, _, _ in FAMILIES:
        if a.family and a.family != name:
            continue
        if a.top:
            print(f"\n{name}: top codes")
            for c, n in codes[name].most_common(a.top):
                print(f"  {c:12} {n}")
        if a.codes:
            print(f"\n{name}: codes cited {a.codes} or more times")
            for c, n in codes[name].most_common():
                if n >= a.codes:
                    print(f"  {c:12} {n}")
        if a.files:
            print(f"\n{name}: files citing it most")
            for p, n in files[name].most_common(a.files):
                print(f"  {p:40} {n}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
