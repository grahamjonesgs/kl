#!/usr/bin/env python3
"""klc's embedded library (SH6h; SH6's design §6.3; before it SH3e2's pin, OPEN_ITEMS_HISTORY §1h item
18): writes klk/libtext.kl, the text of each library file (lib/*.kl as modules.kl reads them) and of
runtime/klrt.c, with their FNV-1a digests and sizes. Both programs, `klc` (klk/main.kl) and
`klc-tools` (klk/tools.kl), embed it, so a klc is one self-contained file, as the Rust klc is with
`include_str!`: it reads no library from the disk. (`--libdir DIR` and KLK_LIB stay as a hidden
developer check: the directory's texts, and DIR/../runtime/klrt.c, must be these.)

`VERSION` is one digest of them all: `klc` gives it to `klc-tools` (KLC_TOOLS_VERSION), which
refuses to run for a `klc` built with another library.

  libpin.py          write klk/libtext.kl from lib/ and runtime/klrt.c
  libpin.py --check  exit 1 if klk/libtext.kl isn't current, or a lib/*.kl isn't embedded

The files are klk/modules.kl's LIBRARY_NAMES (read from it: the SH6h review's m2), the prelude,
lib/slice.kl, lib/queue.kl and lib/ready.kl, in that order.
"""
import os, re, sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def names():
    """modules.kl's LIBRARY_NAMES, the prelude, lib/slice.kl, lib/queue.kl and lib/ready.kl."""
    src = open(os.path.join(REPO, "klk", "modules.kl")).read()
    m = re.search(r'^pub let LIBRARY_NAMES: \[(\d+)\]str = \[([^\]]*)\];$', src, re.M)
    if not m:
        sys.exit("libpin.py: no `pub let LIBRARY_NAMES: [N]str = [...];` line in klk/modules.kl")
    got = re.findall(r'"([a-z0-9_]+)"', m.group(2))
    if not got or len(got) != int(m.group(1)) or len(got) != len(m.group(2).split(',')):
        sys.exit("libpin.py: can't read klk/modules.kl's LIBRARY_NAMES")
    return got + ["prelude", "slice", "queue", "ready"]


NAMES = names()


def fnv(b):
    h = 0xcbf29ce484222325
    for x in b:
        h = ((h ^ x) * 0x100000001b3) & 0xffffffffffffffff
    return h


def lit(b):
    """A Kl string literal of the bytes `b`, ASCII only (lexer.kl's escapes)."""
    o = ['"']
    for x in b:
        if x == 0x5c:
            o.append('\\\\')
        elif x == 0x22:
            o.append('\\"')
        elif x == 0x0a:
            o.append('\\n')
        elif x == 0x09:
            o.append('\\t')
        elif x == 0x0d:
            o.append('\\r')
        elif 0x20 <= x < 0x7f:
            o.append(chr(x))
        else:
            o.append('\\x%02x' % x)
    o.append('"')
    return ''.join(o)


def const(name):
    return 'T_' + name.upper()


def text():
    rows = [(n, open(os.path.join(REPO, "lib", n + ".kl"), "rb").read()) for n in NAMES]
    rt = open(os.path.join(REPO, "runtime", "klrt.c"), "rb").read()
    ver = fnv(b''.join(b'%s %016x %d\n' % (n.encode(), fnv(b), len(b)) for n, b in rows) + b'klrt.c %016x %d\n' % (fnv(rt), len(rt)))
    o = ["//! The library, embedded: lib/*.kl and runtime/klrt.c as string constants.",
         "//!",
         "//! Stage: support, generated; don't edit. Made by klk/tools/libpin.py from lib/*.kl",
         "//! and runtime/klrt.c. `FILES` names the library files; modules.kl reads the library",
         "//! from here, never from the disk (`--libdir DIR` and KLK_LIB only check a directory",
         "//! against these texts).",
         "",
         f"pub let FILES: [{len(rows)}]str = [{', '.join(lit((n + '.kl').encode()) for n, _ in rows)}];",
         f"pub let DIGESTS: [{len(rows)}]u64 = [{', '.join(f'0x{fnv(b):016x}' for _, b in rows)}];",
         f"pub let SIZES: [{len(rows)}]i64 = [{', '.join(str(len(b)) for _, b in rows)}];",
         f"pub let KLRT_DIGEST: u64 = 0x{fnv(rt):016x};",
         f"pub let KLRT_SIZE: i64 = {len(rt)};",
         "/// One digest of every text here (klc-tools refuses a klc whose differs).",
         f"pub let VERSION: u64 = 0x{ver:016x};",
         "",
         "/// lib/NAME.kl's text (NAME without `.kl`), if NAME is one of the library's files.",
         "pub fn text(name: str) -> Option<str> {"]
    for n, _ in rows:
        o.append(f'    if name == {lit(n.encode())} {{')
        o.append(f'        return Some({const(n)});')
        o.append('    }')
    o.append('    None')
    o.append('}')
    o.append('')
    o.append("/// runtime/klrt.c's text.")
    o.append(f'pub let KLRT: str = {lit(rt)};')
    for n, b in rows:
        o.append('')
        o.append(f'let {const(n)}: str = {lit(b)};')
    o.append('')
    return "\n".join(o)


def main():
    p = os.path.join(REPO, "klk", "libtext.kl")
    t = text()
    if "--check" in sys.argv[1:]:
        extra = sorted(f for f in os.listdir(os.path.join(REPO, "lib")) if f.endswith(".kl") and f[:-3] not in NAMES)
        if extra:
            print("lib/ has files klc doesn't embed (add them to klk/modules.kl's LIBRARY_NAMES, or move them): " + ", ".join(extra))
            sys.exit(1)
        cur = open(p).read() if os.path.exists(p) else ""
        if cur != t:
            print("klk/libtext.kl isn't current: run klk/tools/libpin.py (the library or runtime/klrt.c changed)")
            sys.exit(1)
        print("klk/libtext.kl is current")
        return
    open(p, "w").write(t)
    print(f"wrote {p}")


main()
