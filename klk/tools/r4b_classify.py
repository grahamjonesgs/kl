#!/usr/bin/env python3
"""R4b's classification of lspgold's changed records (SELF_HOSTING_PLAN §123): each record's
messages under K0 (a base build) and K, as `lspgold.py --against K0 --raw-out FILE` writes them,
paired and classified as r4a_parity.py classifies a module's answers, plus R4b's own classes.

    r4b_classify.py FILE [--examples N] [--key-list OUT]

Each pair of differing messages (by position; a record whose message counts differ pairs the
answers by id) gets a class:
  range       a documentSymbol answer differing in its symbols' `range`s alone (decision 7)
  range+view  that, and names qualified otherwise (`shapes.Rect`)
  same/order/view/richer/poorer/location/other/error
              r4a_parity.py's classes of an answer (`view`: a module's items named as the program
              names them; `richer`: places in the program's file added; `order`: the same places,
              the document's first)
  notify      a notification (published diagnostics, a log message) differs: not R4b's to change
  lines       the record's other lines differ (status, stderr, the library copies' tree)
A record's class is the sorted set of its pairs' classes, joined by `+`. Prints the records'
counts by family and class, then up to N examples of each class (the key and the first pair).
--key-list writes `CLASS KEY` lines (for `lspgold.py --update KEY...` by class).
"""
import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import r4a_parity  # noqa: E402

KL = re.compile(r'file://[^"\s]*?/([A-Za-z_][A-Za-z0-9_]*)\.kl')


def messages(lines):
    msgs, rest = [], []
    for ln in lines:
        if ln.startswith('<| '):
            try:
                msgs.append(json.loads(ln[3:]))
            except ValueError:
                msgs.append(ln[3:])
        else:
            rest.append(ln)
    return msgs, rest


def is_outline(r):
    return isinstance(r, list) and len(r) > 0 and all(isinstance(x, dict) and 'selectionRange' in x for x in r)


def pair_class(x, y, mods):
    if x == y:
        return 'same'
    if isinstance(x, dict) and isinstance(y, dict):
        if 'id' in x and 'id' in y and ('result' in x or 'error' in x):
            kind = 'documentSymbol' if is_outline(x.get('result')) or is_outline(y.get('result')) else ''
            return r4a_parity.classify(x, y, mods, kind)
        if 'method' in x or 'method' in y:
            return 'notify'
    return 'other'


def classify_record(k0, k):
    m0, r0 = messages(k0)
    m1, r1 = messages(k)
    mods = sorted(set(KL.findall(json.dumps(m0) + json.dumps(m1))))
    out = []
    if r0 != r1:
        out.append(('lines', None, None))
    if len(m0) == len(m1):
        pairs = list(zip(m0, m1))
    else:
        by_id = {}
        for x in m1:
            if isinstance(x, dict) and 'id' in x and 'method' not in x:
                by_id[json.dumps(x['id'])] = x
        pairs = []
        for x in m0:
            if isinstance(x, dict) and 'id' in x and 'method' not in x:
                pairs.append((x, by_id.get(json.dumps(x['id']))))
        out.append(('count', None, None))
    for x, y in pairs:
        c = pair_class(x, y, mods)
        if c != 'same':
            out.append((c, x, y))
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('raw')
    ap.add_argument('--examples', type=int, default=3)
    ap.add_argument('--key-list', default=None)
    a = ap.parse_args()
    raw = json.load(open(a.raw))
    counts = {}
    examples = {}
    keys = []
    for key in sorted(raw):
        k0, k = raw[key]
        found = classify_record(k0, k)
        cls = '+'.join(sorted(set(c for c, _, _ in found))) or 'same'
        fam = key.split(' ', 1)[0]
        counts.setdefault(fam, {}).setdefault(cls, 0)
        counts[fam][cls] += 1
        keys.append((cls, key))
        for c, x, y in found:
            ex = examples.setdefault(c, [])
            if len(ex) < a.examples and (not ex or ex[-1][0] != key):
                ex.append((key, x, y))
    for fam in sorted(counts):
        for cls in sorted(counts[fam]):
            print(f'{fam:10} {counts[fam][cls]:6}  {cls}')
    for c in sorted(examples):
        print(f'\n== {c}')
        for key, x, y in examples[c]:
            print(f'  {key}')
            if x is not None:
                print('    K0 ' + json.dumps(x)[:600])
                print('    K  ' + json.dumps(y)[:600])
    if a.key_list:
        with open(a.key_list, 'w') as f:
            for cls, key in keys:
                f.write(f'{cls}\t{key}\n')


if __name__ == '__main__':
    main()
