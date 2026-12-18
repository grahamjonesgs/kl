#!/bin/bash
# unicode_check.sh: klk/unicode.kl against Rust on every Unicode scalar value
# (SH6b's review, m8.2: the exhaustive check behind SELF_HOSTING_PLAN §66.1's
# "identical on all 1,112,064 scalar values"). Rerun it whenever
# unicode_tables.rs is rerun (the toolchain that builds klc changed).
#
#   klk/tools/unicode_check.sh [--klc KLC] [--out DIR] [--keep]
#
# Builds klk/tools/unicode_check.rs with `rustc -O` (the reference) and the Kl
# program below with KLC (default target/release/klc) beside a copy of
# klk/unicode.kl; each prints, for each scalar value: is_whitespace,
# is_control, is_alphanumeric, the char's lowercase, `to_lowercase` of seven
# strings putting it next to a capital sigma (AΣc, AcΣ, cΣ, AΣcA, AccΣ, Σc,
# cAΣc: the final-sigma rule), and trim, trim_start, trim_end. The two outputs
# (~132 MB each) must be byte-identical. OUT (default a new directory under
# ~/.cache) is deleted at the end unless --keep. Exit 0 iff identical.
set -u
cd "$(dirname "$0")/../.." || exit 2
REPO=$PWD
KLC=$REPO/target/release/klc
[ -x "$KLC" ] || KLC=$REPO/build/klc   # (after h2: the Kl klc, SELF_HOSTING_PLAN §81)
OUT=
KEEP=0
while [ $# -gt 0 ]; do
    case "$1" in
        --klc) KLC=$(realpath "$2"); shift ;;
        --out) mkdir -p "$2" && OUT=$(realpath "$2") || exit 2; shift ;;
        --keep) KEEP=1 ;;
        *) echo "usage: klk/tools/unicode_check.sh [--klc KLC] [--out DIR] [--keep]" >&2; exit 2 ;;
    esac
    shift
done
[ -n "$OUT" ] || OUT=$(mktemp -d "$HOME/.cache/kl-unicode-check.XXXXXX") || exit 2
cp klk/unicode.kl "$OUT/unicode.kl" || exit 2
cat > "$OUT/chk.kl" <<'EOF'
use os;
use unicode;

fn bit(out: *String, x: bool) {
    append(out, if x { "1" } else { "0" });
}

fn main() {
    var o: String = [];
    var cp: u32 = 0;
    while cp <= 0x10FFFF {
        if cp >= 0xD800 && cp <= 0xDFFF {
            cp += 1;
            continue;
        }
        var c: String = [];
        unicode.push_char(&c, cp);
        let cs = c[..];
        append(&o, cp, " ");
        bit(&o, unicode.is_whitespace(cp));
        bit(&o, unicode.is_control(cp));
        bit(&o, unicode.is_alphanumeric(cp));
        append(&o, " ");
        unicode.push_lower(&o, cp);
        append(&o, "|");
        let ctx = [format("A\xce\xa3", cs), format("A", cs, "\xce\xa3"), format(cs, "\xce\xa3"), format("A\xce\xa3", cs, "A"), format("A", cs, cs, "\xce\xa3"), format("\xce\xa3", cs), format(cs, "A\xce\xa3", cs)];
        for i in 0..ctx.len {
            append(&o, unicode.to_lowercase(ctx[i][..]), "|");
        }
        let t = format(" ", cs, "x", cs, " ");
        let t2 = format(cs, cs);
        append(&o, unicode.trim(t[..]), "|", unicode.trim_start(t[..]), "|", unicode.trim_end(t[..]), "|", unicode.trim(t2[..]), "\n");
        cp += 1;
    }
    let _ = os.write_file("chk.out", o[..]);
}
EOF
rc=1
if ! rustc -O --edition 2021 klk/tools/unicode_check.rs -o "$OUT/ref"; then
    echo "unicode_check.sh: rustc failed" >&2
elif ! (cd "$OUT" && "$KLC" build --target x86_64-linux chk.kl -o chk); then
    echo "unicode_check.sh: $KLC build failed" >&2
elif ! "$OUT/ref" > "$OUT/ref.out" || ! (cd "$OUT" && ./chk); then
    echo "unicode_check.sh: a check program failed" >&2
elif cmp "$OUT/ref.out" "$OUT/chk.out"; then
    echo "unicode_check.sh: identical on all 1,112,064 scalar values ($(stat -c %s "$OUT/ref.out") bytes each; $(rustc --version))"
    rc=0
else
    echo "unicode_check.sh: klk/unicode.kl DIFFERS from Rust (outputs in $OUT)" >&2
    KEEP=1
fi
[ $KEEP = 1 ] || rm -rf "$OUT"
exit $rc
