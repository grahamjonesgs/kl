"""Edge files for the oracle harness (oracle.py): inputs the corpus doesn't
reach. `write_all(dest)` writes them and returns their paths. Programs of
several modules go in directories `mod_NAME/` with a `main.kl` (the harness
runs the loader form on those)."""
import os


def nest(kind, n):
    """A program with one construct nested `n` deep (each `nested` site of
    parser.rs; patterns, counted since KF1)."""
    if kind == 'paren':
        e = '(' * n + '1' + ')' * n
        return f'fn main() {{ let x = {e}; }}\n'
    if kind == 'block':
        return 'fn main() { let x = ' + '{ ' * n + '1' + ' }' * n + '; }\n'
    if kind == 'type':
        return 'fn main() { let x: ' + 'Option<' * n + 'i64' + '>' * n + ' = None; }\n'
    if kind == 'unary':
        return 'fn main() { let x = ' + '- ' * n + '1; }\n'
    if kind == 'not':
        return 'fn main() { let x = ' + '!' * n + 'true; }\n'
    if kind == 'deref':
        return 'fn main() { let x = ' + '*' * n + 'p; }\n'
    if kind == 'elseif':
        return 'fn main() { let a = true; if a { 1; }' + ' else if a { 1; }' * n + ' }\n'
    if kind == 'closure':
        return 'fn main() { let f = ' + '|x| ' * n + 'x; }\n'
    if kind == 'qualified':
        return 'fn main() { let x = ' + '<' * n + 'T' + ' as Tr>.A' * n + '; }\n'
    if kind == 'qualtype':
        return 'fn f(x: ' + '<' * n + 'T' + ' as Tr>.A' * n + ') {}\n'
    if kind == 'index':
        return 'fn main() { let x = a' + '[a' * n + ']' * n + '; }\n'
    if kind == 'array':
        return 'fn main() { let x = ' + '[' * n + '1' + ']' * n + '; }\n'
    if kind == 'fntype':
        return 'fn f(x: ' + 'fn(' * n + 'i64' + ')' * n + ') {}\n'
    if kind == 'ptrtype':
        return 'fn f(x: ' + '*' * n + 'i64) {}\n'
    if kind == 'pattern':
        return 'fn main() { match v { ' + '(' * n + 'x' + ',)' * n + ' => 1, _ => 2 } }\n'
    if kind == 'closurepat':
        return 'fn main() { let f = |' + '(' * n + 'x' + ',)' * n + '| 1; }\n'
    if kind == 'struct':
        return 'fn main() { let x = ' + 'S { a: ' * n + '1' + ' }' * n + '; }\n'
    if kind == 'call':
        return 'fn main() { let x = ' + 'f(' * n + '1' + ')' * n + '; }\n'
    raise ValueError(kind)


KINDS = ['paren', 'block', 'type', 'unary', 'not', 'deref', 'elseif', 'closure', 'qualified', 'qualtype',
         'index', 'array', 'fntype', 'ptrtype', 'closurepat', 'struct', 'call']

FILES = {
    # MINOR 6 of the design review: the angle-token splits.
    'angle_splits.kl': (
        'fn main() {\n'
        '    let x: Option<Option<i64>>= None;\n'
        '    var y: Option<i64>= None;\n'
        '    var z: Option<Option<i64>>>= 3;\n'
        '    let w = <<T as Tr>.X as Tr>.Y;\n'
        '    let v: [dyn]Option<Option<Option<u8>>> = [];\n'
        '    a >>= b;\n'
        '}\n'
        'fn g(x: Pair<Option<i64>, Option<Option<u8>>>) -> Option<Option<i64>>{ x }\n'
    ),
    # The `Self` scan of an unclosed `impl` reaches the end of the file.
    'impl_unclosed_self.kl': (
        'struct P { x: i64 }\n'
        'impl P {\n'
        '    fn f() -> Self { Self { x: 1 } }\n'
        '    fn g(self) -> i64 { self.Self }\n'
        'fn h() -> Self { Self }\n'
        'struct Q { s: Self }\n'
    ),
    'impl_self_dot.kl': (
        'struct P { x: i64 }\n'
        'impl P { fn f(self) -> Self { let a = x.Self; Self { x: 1 } } }\n'
        'trait T { fn m(self) -> Self; }\n'
        'impl T for P { fn m(self) -> Self { Self { x: 2 } } }\n'
        'impl T for i64 { fn m(self) -> Self { Self } }\n'
        'fn after() -> Self { Self }\n'
    ),
    # Lexer: escapes shown as Latin-1, positions inside a character.
    'lex_escapes.kl': 'fn main() {\n    let a = "\\é";\n    let b = \'\\é\';\n    let c = \'é\';\n    let d = "\\x4";\n    let e = \'\\x4g\';\n    let f = "\\q\\0\\t\\r\\n\\\\\\"\\\'\\x41";\n}\n',
    'lex_numbers.kl': (
        'fn main() {\n'
        '    let a = 0x1ffffffffffffffffffg;\n'
        '    let b = 18446744073709551615;\n'
        '    let c = 18446744073709551616;\n'
        '    let d = 340282366920938463463374607431768211456;\n'
        '    let e = 0x;\n'
        '    let f = 0b102;\n'
        '    let g = 0o78;\n'
        '    let h = 1e400;\n'
        '    let i = 1.5e;\n'
        '    let j = 1_000.25;\n'
        '    let k = 2.5E-1_0;\n'
        '    let l = 1e_5;\n'
        '    let m = t.0.1;\n'
        '    let n = 1..2;\n'
        '    let o = 1.max(2);\n'
        '    let p = 1.5f;\n'
        '    let q = 0.1e-400;\n'
        '    let r = 0xFFFF_ffff;\n'
        '    let s = 1___2;\n'
        '    let t = 1.0e+5;\n'
        '    let u = 5..=6;\n'
        '}\n'
    ),
    'lex_chars.kl': "fn main() {\n    let a = '';\n    let b = 'ab';\n    let c = 'a\n    let d = '\\n';\n    let e = 'x;\n    let f = '\\'';\n    let g = 'ab\n}\n",
    'lex_unexpected.kl': 'fn main() {\n    let a = $ ~ ` é 😀 \x01;\n    let b = 1;\n}\n',
    'lex_tab_error.kl': 'fn main() {\n\tlet x = ;\n\t\tlet y = "a\tb" $;\n}\n',
    'lex_crlf_error.kl': 'fn main() {\r\n    let x = ;\r\n    let y = 1\r\n}\r\n',
    'lex_lone_cr.kl': 'fn main() {\r    let x = 1; $\r}\r',
    'lex_comment_open.kl': 'fn main() { /* a /* nested */ still open\n',
    'lex_comment_nested.kl': 'fn main() { /* a /* b */ c */ let x = 1; /**/ /***/ }\n// end',
    'lex_string_open.kl': 'fn main() {\n    let s = "never closed;\n}\n',
    'lex_escape_eof.kl': 'fn main() { let s = "abc\\',
    'lex_char_eof.kl': "fn main() { let c = '",
    'lex_labels.kl': "fn main() { 'outer: loop { break 'outer; } let a = 'b'; let c = '_x; let d = '9'; 'é }\n",
    'lex_all_tokens.kl': (
        'fn let var if else while loop for in break continue return struct as true false defer null const enum match box unsafe\n'
        '( ) { } [ ] , ; : . .. ..= ... -> => @ # ? = == != < <= > >= + - * / % & | ^ ! && || << >> += -= *= /= %= &= |= ^= <<= >>=\n'
        'x _y z9 \'a 1 2.0 \'c\' "s"\n'
    ),
    # A number right after a leading `.` (the lexer's tuple-index rule at
    # position 1).
    'lex_leading_dot.kl': '.0.1\n',
    'empty.kl': '',
    'spaces.kl': '  \n\t\n\x0c\r\n',
    'only_comment.kl': '// nothing\n',
    'two_deep.kl': None,  # filled below
}

# Files that reach parser messages no other input reaches (the coverage
# report's list, SH1).
REACH = {
    'reach_where_empty.kl': 'fn f() where { }\nstruct S<T> where {}\nfn main() {}\n',
    'reach_attr_str.kl': '#[unsafe(link_section = 5)]\nfn main() {}\n',
    'reach_attr_unsafe_close.kl': '#[unsafe(link_section = ".x"]\nfn main() {}\n',
    'reach_attr_unsafe_paren.kl': '#[unsafe link_section = ".x"]\nfn main() {}\n',
    'reach_bindings_order.kl': 'trait T<A> { type B; }\nfn f<X: T<B = i64, i64>>() {}\nfn main() {}\n',
    'reach_box_lt.kl': "fn f(x: box 'a i64) {}\nfn main() {}\n",
    'reach_dev_ack_dot.kl': 'device D at 0x100 { reg a: RW u32 @ 0; interrupt t = 0 ack D a = 1; }\nfn main() {}\n',
    'reach_dev_ack_eq.kl': 'device D at 0x100 { reg a: RW u32 @ 0; interrupt t = 0 ack D.a 1; }\nfn main() {}\n',
    'reach_dev_at.kl': 'device D at 0x100 { reg a: RW u32 0; }\nfn main() {}\n',
    'reach_dev_bits.kl': 'device D at 0x100 { reg a: RW u32 @ 0 { f: bite 3 } }\nfn main() {}\n',
    'reach_dev_body.kl': 'device D at 0x100 { fn x }\nfn main() {}\n',
    'reach_dev_colon.kl': 'device D at 0x100 { reg a: RW u32 @ 0 { f bit 3 } }\nfn main() {}\n',
    'reach_dev_dotdot.kl': 'device D at 0x100 { reg a: RW u32 @ 0 { f: bits 3 0 } }\nfn main() {}\n',
    'reach_dev_mode.kl': 'device D at 0x100 { reg a: X u32 @ 0; }\nfn main() {}\n',
    'reach_fn_lt.kl': "fn f<T: 'a>(x: T) {}\nfn main() {}\n",
    'reach_impl_assoc_bound.kl': 'trait T { type A; }\nstruct S {}\nimpl T for S { type A: Copy; }\nfn main() {}\n',
    'reach_impl_assoc_twice.kl': 'trait T { type A; let N: i64; }\nstruct S {}\nimpl T for S { type A = i64; type A = i64; let N: i64 = 1; let N: i64 = 2; }\nfn main() {}\n',
    'reach_impl_assoc_type.kl': 'trait T { type A; }\nstruct S {}\nimpl T for S { type A; }\nfn main() {}\n',
    'reach_impl_for.kl': 'trait Tr<X> {}\nstruct S {}\nimpl Tr<i64>> for S {}\nfn main() {}\n',
    'reach_impl_type.kl': 'struct S {}\nimpl S { type A = i64; }\nfn main() {}\n',
    'reach_let_else_semi.kl': 'fn main() { let Some(x) = f() else { return; } let y = 1; }\n',
    'reach_lt_bound.kl': "trait T { type A: 'a; }\nfn main() {}\n",
    'reach_lt_order.kl': "struct S<'a, T> { x: T }\nimpl<'a, T> S<T, 'a> {}\nfn f(x: S<i64, 'a>) {}\nfn main() {}\n",
    'reach_offset_of.kl': 'struct S { a: i64 }\nfn main() { let x = offset_of(S a); }\n',
    'reach_qual_name.kl': 'trait T { type A; }\nfn f<X: T>() { let y: <X as T>.5 = 1; }\nfn main() {}\n',
    'reach_static_lt.kl': "fn f<'static>() {}\nfn g<'_>() {}\nfn main() {}\n",
    'reach_trait_const.kl': 'trait T { let N: i64; }\nstruct S {}\nimpl T for S { let N: i64; }\nimpl S { let M: i64; }\nfn main() {}\n',
    'reach_trait_default.kl': 'trait T<A = i64, B> {}\nfn main() {}\n',
    'reach_trait_pub.kl': 'trait T { pub fn f(self); }\nfn main() {}\n',
    'reach_trait_twice.kl': 'trait T { type A; type A; let N: i64; let N: i64; }\nfn main() {}\n',
    'reach_variant_value.kl': 'enum E { A = x, B }\nfn main() {}\n',
}
FILES.update(REACH)
# The built review's probes (MAJOR 1, MINOR 1): recovery and loader cases
# the mutants missed, and the texts passed through `ident`, `int_lit` and
# `bound_ref`.
REVIEW2 = {
    'rv2_sync_method_pub_unsafe.kl': 'struct S {}\nimpl S {\n    fn a(self) -> i64 { 1 } 5 6\n    pub unsafe fn b(self) {}\n    fn c(self) {}\n}\nfn main() {}\n',
    'rv2_looprev.kl': 'fn main() { for i in (0..5).rev().foo() { } }\n',
    'rv2_reach_assoc_impl.kl': 'trait T { type A; }\nstruct S {}\nimpl T for S { type 5 = i64; type = i64; }\nfn main() {}\n',
    'rv2_reach_assoc_name.kl': 'trait T { type 5; fn f(self); }\nfn main() {}\n',
    'rv2_reach_bitwidth.kl': 'struct S { a: u32 bits x, b: u8 }\nfn main() {}\n',
    'rv2_reach_bound_trait.kl': 'fn f<T: 5>() {}\nfn g<T: A + 5>() {}\nfn main() {}\n',
    'rv2_reach_closure_param.kl': 'fn main() { let f = |5| 1; let g = |a, 5| 2; let h = 3; }\n',
    'rv2_reach_const_name.kl': 'trait T { let 5: i64; fn f(self); }\nstruct S {}\nimpl S { let : i64 = 1; }\nfn main() {}\n',
    'rv2_reach_dev_ackdev.kl': 'device D at 0x100 { reg a: RW u32 @ 0; interrupt t = 0 ack 5.a = 1; }\nfn main() {}\n',
    'rv2_reach_dev_ackreg.kl': 'device D at 0x100 { reg a: RW u32 @ 0; interrupt t = 0 ack D.5 = 1; }\nfn main() {}\n',
    'rv2_reach_dev_ackval.kl': 'device D at 0x100 { reg a: RW u32 @ 0; interrupt t = 0 ack D.a = x; }\nfn main() {}\n',
    'rv2_reach_dev_bit.kl': 'device D at 0x100 { reg a: RW u32 @ 0 { f: bit x } }\nfn main() {}\n',
    'rv2_reach_dev_bits.kl': 'device D at 0x100 { reg a: RW u32 @ 0 { f: bits 3..x } }\nfn main() {}\n',
    'rv2_reach_dev_offset.kl': 'device D at 0x100 { reg a: RW u32 @ x; }\nfn main() {}\n',
    'rv2_reach_dev_regname.kl': 'device D at 0x100 { reg 5: RW u32 @ 0; }\nfn main() {}\n',
    'rv2_reach_dev_src.kl': 'device D at 0x100 { reg a: RW u32 @ 0; interrupt t = x; }\nfn main() {}\n',
    'rv2_reach_dyn_trait.kl': 'fn f(x: box dyn 5) {}\nfn g(x: *dyn ) {}\nfn main() {}\n',
    'rv2_reach_every_period.kl': 'every x ms { }\nfn main() {}\n',
    'rv2_reach_every_period2.kl': 'every 5 x { }\nfn main() {}\n',
    'rv2_reach_impl_trait_name.kl': 'struct S {}\nimpl<T> 5 for S {}\nimpl 6 for S {}\nfn main() {}\n',
    'rv2_reach_incl_range.kl': 'fn main() { let r = a[1..=]; let s = 1..=; let t = 2; }\n',
    'rv2_reach_interrupt_dev.kl': 'interrupt 5.x { }\ninterrupt D.5 { }\nfn main() {}\n',
    'rv2_reach_offset_field.kl': 'struct S { a: i64 }\nfn main() { let x = offset_of(S, "a"); let y = 1; }\n',
    'rv2_reach_recv_self.kl': 'struct S {}\nimpl S { fn f(var 5) {} fn g(self) {} }\nfn main() {}\n',
    'rv2_reach_recv_self2.kl': 'struct S {}\nimpl S { fn f(var) {} }\nfn main() {}\n',
    'rv2_reach_supertrait.kl': 'trait T: 5 { fn f(self); }\nfn main() {}\n',
    'rv2_reach_supertrait2.kl': 'trait T: A + { fn f(self); }\nfn main() {}\n',
    'rv2_reach_trait_name.kl': 'trait 5 { }\nfn main() {}\n',
    'rv2_reach_use_name.kl': 'use m.{a, 5};\nfn main() {}\n',
    'rv2_reach_use_name2.kl': 'use m.{a,\n',
    'rv2_reach_where_trait.kl': 'fn f<T>() where T: 5 {}\nfn main() {}\n',
    # `use m.{f};` then `use m;`: the use-twice count (loader form).
    'mod_usetwice/main.kl': 'use m.{f};\nuse m;\nfn main() { m.f(); f(); }\n',
    'mod_usetwice/m.kl': 'pub fn f() {}\n',
    # Names Rust's `{:?}` escapes (U+00A0, U+0301, a quote, a backslash, a
    # tab), in a root file's name and in a module directory's (NIT 5).
    'esc_nb\u00a0sp.kl': 'fn main() {}\n',
    'esc_cmb\u0301.kl': 'fn main() {}\n',
    'esc_q"b\\s\tt.kl': 'fn main() {}\n',
    'mod_esc_w\u00e9\u0301\u00a0"q\\x/main.kl': 'use m;\nfn main() { m.f(); }\n',
    'mod_esc_w\u00e9\u0301\u00a0"q\\x/m.kl': 'pub fn f() {}\n',
    # A module that is a directory, and one that can't be read (write_all).
    'mod_dirmod/main.kl': 'use m;\nfn main() {}\n',
    'mod_permmod/main.kl': 'use m;\nfn main() {}\n',
    'mod_permmod/m.kl': 'pub fn f() {}\n',
    # SH2a0's `merge`: a name brought in that is a device's.
    'mod_devclash/main.kl': 'use m.{Led};\ndevice Led at 0x100 { reg a: RW u32 @ 0; }\nfn main() {}\n',
    'mod_devclash/m.kl': 'pub fn Led() {}\n',
    # SH2a0's built review, NIT 3: `check_ref` lists a module's `pub` items
    # when it has at most 12 (12 listed, 13 not).
    'mod_pub12/main.kl': 'use m.{nope};\nfn main() {}\n',
    'mod_pub12/m.kl': ''.join(f'pub fn f{i}() {{}}\n' for i in range(12)),
    'mod_pub13/main.kl': 'use m.{nope};\nfn main() {}\n',
    'mod_pub13/m.kl': ''.join(f'pub fn f{i}() {{}}\n' for i in range(13)),
    # Two parser sites the seeded mutants alone reached, until KF1's new
    # tests/ files reshuffled them: `<T as Tr>` with no `.Name`, and a
    # qualified path's trait that isn't a name.
    'kf1_reach_qual_dot.kl': 'fn f(x: <i64 as Tr>) {}\nfn main() {}\n',
    'kf1_reach_qual_trait.kl': 'fn f(x: <i64 as 5>.A) {}\nfn main() {}\n',
    # And, after KF1's second round of tests/ files, an `extern` variable's
    # declaration without its `;`.
    'kf1_reach_extern_semi.kl': 'extern let x: i64\nfn main() {}\n',
}
FILES.update(REVIEW2)

def write_all(dest):
    os.makedirs(dest, exist_ok=True)
    out = []

    def w(name, text, binary=False):
        p = os.path.join(dest, name)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        if os.path.isfile(p):
            os.chmod(p, 0o644)  # mod_permmod/m.kl, from an earlier run
        if binary:
            open(p, 'wb').write(text)
        else:
            open(p, 'w', encoding='utf-8', newline='').write(text)
        out.append(p)

    for k in KINDS:
        for n in (511, 512, 513):
            w(f'nest_{k}_{n}.kl', nest(k, n))
    # Patterns had no depth limit (klk took ~2,800 levels on 8 MB, ~22,700
    # on 64 MB, klc ~32,700: OPEN_ITEMS §1h item 21); since KF1 both count
    # them in `nested` (512), so every one of these is refused alike.
    for n in (512, 2000, 2700, 20000, 25000):
        w(f'nest_pattern_{n}.kl', nest('pattern', n))
    # `too_deep` is reported once per file.
    w('two_deep.kl', 'fn main() {\n    let x = ' + '(' * 600 + '1' + ')' * 600 + ';\n    let y: ' + 'Option<' * 600 + 'i64' + '>' * 600 + ' = None;\n}\n')
    for name, text in FILES.items():
        if text is not None:
            w(name, text)
    # Files that aren't UTF-8: the program's file, and a module.
    w('bad_utf8_root.kl', b'fn main() { let s = "\xff"; }\n', True)
    w('mod_bad_utf8/main.kl', 'use m;\nfn main() { m.f(); }\n')
    w('mod_bad_utf8/m.kl', b'pub fn f() { let s = "\xc3\x28"; }\n', True)
    os.makedirs(os.path.join(dest, 'mod_dirmod/m.kl'), exist_ok=True)
    os.chmod(os.path.join(dest, 'mod_permmod/m.kl'), 0)
    return out


# Inputs on which klk is known to differ from klc: (form, file name) -> why.
# The harness reports them apart, and fails if one stops differing (the
# record would be stale).
KNOWN = {
}
