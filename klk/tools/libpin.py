#!/usr/bin/env python3
"""klk's library pin (SH3e2; OPEN_ITEMS §1h item 18): writes klk/libpin.kl,
the FNV-1a digest of each library file klk reads at run time (klc embeds
them with include_str; Kl has none), so that `klk build --pinned` refuses to
read any other files: SH4's stage 2 and stage 3 then read the library stage
1 was built with.

  libpin.py          write klk/libpin.kl from lib/ and runtime/klrt.c
  libpin.py --check  exit 1 if klk/libpin.kl isn't current
"""
import os, sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# modules.kl's LIBRARY_NAMES, the prelude and lib/slice.kl (check_lib's list); SH6a's `fs` and
# `child` are pinned too (klk learns them with the tools, SH6b).
NAMES = ["board", "display", "uart", "fmt", "text", "random", "c", "os", "cpu", "atomic", "hash",
         "collections", "process", "ascii", "fs", "child", "iter", "fixed", "ops", "num", "cmp", "prelude", "slice"]


def fnv(b):
    h = 0xcbf29ce484222325
    for x in b:
        h = ((h ^ x) * 0x100000001b3) & 0xffffffffffffffff
    return h


def text():
    rows = [(n + ".kl", open(os.path.join(REPO, "lib", n + ".kl"), "rb").read()) for n in NAMES]
    rt = open(os.path.join(REPO, "runtime", "klrt.c"), "rb").read()
    o = ["//! klk's library pin (SH3e2): made by klk/tools/libpin.py; don't edit.",
         "//! `klk build --pinned` (or KLK_PINNED=1) reads only these files: each",
         "//! library file's FNV-1a digest and size, and runtime/klrt.c's.",
         "",
         f"pub let FILES: [{len(rows)}]str = [{', '.join(repr(n).replace(chr(39), chr(34)) for n, _ in rows)}];",
         f"pub let DIGESTS: [{len(rows)}]u64 = [{', '.join(f'0x{fnv(b):016x}' for _, b in rows)}];",
         f"pub let SIZES: [{len(rows)}]i64 = [{', '.join(str(len(b)) for _, b in rows)}];",
         f"pub let KLRT_DIGEST: u64 = 0x{fnv(rt):016x};",
         f"pub let KLRT_SIZE: i64 = {len(rt)};",
         ""]
    return "\n".join(o)


def main():
    p = os.path.join(REPO, "klk", "libpin.kl")
    t = text()
    if "--check" in sys.argv[1:]:
        cur = open(p).read() if os.path.exists(p) else ""
        if cur != t:
            print("klk/libpin.kl isn't current: run klk/tools/libpin.py (the library or runtime/klrt.c changed)")
            sys.exit(1)
        print("klk/libpin.kl is current")
        return
    open(p, "w").write(t)
    print(f"wrote {p}")


main()
