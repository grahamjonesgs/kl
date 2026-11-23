#!/usr/bin/env python3
"""tests/board-io.py SRC OUT [STDIN_FILE]

For tests/board.sh and tests/board-native.sh (milestone S): writes a
test program's arguments, environment, standard input and merged output
as the files check.sh reads, from the same comment lines tests/suite.rs
reads (// args:, // env:, // stdin:, // stdin-raw:, // stdin-repeat:,
// merged:, and the program's NAME.stdin file), with the same meaning:
  OUT.args    one argument per line
  OUT.env     K=V per line
  OUT.stdin   the bytes of standard input
  OUT.merged  stdout and stderr in one file
Each is written only when the program has any.
"""
import os, re, sys
src, out = sys.argv[1:3]
stdin_file = sys.argv[3] if len(sys.argv) > 3 else src[:-3] + '.stdin'
def unescape(s):
    b, i, r = s.encode(), 0, bytearray()
    while i < len(b):
        if b[i] == 0x5c and i + 1 < len(b):
            c = chr(b[i + 1])
            if c in 'brn\\':
                r.append({'b': 8, 'r': 13, 'n': 10, '\\': 0x5c}[c]); i += 2; continue
            if c == 'x' and re.fullmatch(rb'[0-9a-fA-F]{2}', b[i + 2:i + 4]):
                r.append(int(b[i + 2:i + 4], 16)); i += 4; continue
        r.append(b[i]); i += 1
    return bytes(r)
def words(s):
    out, cur, quoted, any_ = [], '', False, False
    for c in s:
        if c == '"':
            quoted, any_ = not quoted, True
        elif c.isspace() and not quoted:
            if any_:
                out.append(cur); cur, any_ = '', False
        else:
            cur += c; any_ = True
    if any_:
        out.append(cur)
    return out
def value(line, key):
    if not line.startswith(key):
        return None
    rest = line[len(key):]
    return rest[1:] if rest.startswith(' ') else rest
args, env, stdin, merged = [], [], None, []
for line in open(src, encoding='utf-8').read().splitlines():
    line = line.lstrip()
    if (v := value(line, '// args:')) is not None:
        args += words(v)
    elif (v := value(line, '// env:')) is not None:
        env.append(v.strip())
    elif (v := value(line, '// stdin:')) is not None:
        stdin = (stdin or b'') + unescape(v) + b'\n'
    elif (v := value(line, '// stdin-raw:')) is not None:
        stdin = (stdin or b'') + unescape(v)
    elif (v := value(line, '// stdin-repeat:')) is not None:
        n, text = v.split(' ', 1)
        stdin = (stdin or b'') + (unescape(text) + b'\n') * int(n)
    elif (v := value(line, '// merged:')) is not None:
        merged.append(v)
if os.path.exists(stdin_file):
    stdin = open(stdin_file, 'rb').read()
if args:
    open(out + '.args', 'w').write(''.join(a + '\n' for a in args))
if env:
    open(out + '.env', 'w').write(''.join(e + '\n' for e in env))
if stdin is not None:
    open(out + '.stdin', 'wb').write(stdin)
if merged:
    open(out + '.merged', 'w').write(''.join(m + '\n' for m in merged))
