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

# The SH2a1 built review's fixes. MINOR 1: the sigs form's message sites
# of names.rs, names/regions.rs and attrs.rs (a `// sigs-flags:` first line
# gives klc and klk dump-hir's flags), and its probes: m2_around (mutant
# M2), sub1 (MAJOR 1's per-item diagnostics), ltb (a lifetime's bound isn't
# a type's, MINOR 3), huge (MINOR 4, a recorded difference).
SIGS = {
    'sig_attrs.kl': '#[bogus]\nstruct A1 { x: i64 }\n#[unsafe(repr(C))]\nstruct A2 { x: i64 }\n#[repr(align(x))]\nstruct A3 { x: i64 }\n#[repr]\nstruct A4 { x: i64 }\n#[repr(C) = 1]\nstruct A5 { x: i64 }\n#[repr(align)]\nstruct A6 { x: i64 }\n#[repr(C, C)]\nstruct A7 { x: i64 }\n#[align(8)]\n#[align(8)]\nvar v1: i64 = 0;\n#[unsafe(link_section)]\nvar v2: i64 = 0;\n#[align = 8]\nvar v3: i64 = 0;\n#[align]\nvar v4: i64 = 0;\n#[weird]\nvar v5: i64 = 0;\n#[derive]\nstruct D1 { x: i64 }\n#[derive(Clone) = 1]\nstruct D2 { x: i64 }\n#[derive(Clone, Clone)]\nstruct D3 { x: i64 }\n#[derive(3)]\nstruct D4 { x: i64 }\n#[allow]\nstruct L1 { x: i64 }\n#[allow(all_zero_drop) = 1]\nstruct L2 { x: i64 }\n#[allow(all_zero_dro)]\nstruct L3 { x: i64 }\n#[allow(3)]\nstruct L4 { x: i64 }\nfn main() {}\n#[align = "8"]\nvar v6: i64 = 0;\n#[unsafe(align(8))]\nvar v7: i64 = 0;\n',
    'huge.kl': 'struct Big { a: [1152921504606846976][1152921504606846976][1152921504606846976]u8 }\nstruct Mid { a: [1152921504606846976][1152921504606846976]u8 }\nstruct Fits { a: [1099511627776]u8 }\nfn main() { }\n',
    'rv3_ltb.kl': 'fn pick<\'a, \'b: \'a>(x: str<\'a>, y: str<\'b>) -> str<\'a> { x }\nfn main() { print(pick("a", "b"), "\\n"); }\n',
    'rv3_m2_around.kl': "struct L<'a> { s: str, n: i64 }\nimpl L {\n    fn pick(x: str, y: str) -> str { x }\n}\nfn main() { }\n",
    'sig_c_global_never.kl': 'extern var nothing: !;\nstruct P<T> { x: [size_of(T)]u8 }\nfn main() {}\n',
    'sig_device_struct.kl': 'device Dev at 0xF009_0000 {\n    reg ctl : RW u16 @ 0x00;\n}\nstruct Dev { x: i64 }\nfn main() {}\n',
    'sig_device_lib_type.kl': 'use iter;\ndevice Peekable at 0xF009_0000 {\n    reg ctl : RW u16 @ 0x00;\n}\nfn main() {}\n',
    'sig_intrinsic.kl': '#[intrinsic]\nfn i1() -> i64 { 1 }\n#[intrinsic]\nfn i2<T>(x: T);\n#[foo]\nfn i3() {}\nfn main() {}\n',
    'sig_items.kl': "union U<'a> { a: *'a u8 }\nstruct S2<'a, 'b> { x: i64 }\nenum E2<'a, 'b> { A }\nenum E1<'a> { A }\nenum Big { A([1099511627777]u8), B }\nstruct K { x: i64 }\nimpl K { let A: i64 = 1; let A: i64 = 2; }\n\nfn main() {}\n",
    'sig_c_library_main.kl': '// sigs-flags: --lib\nfn main() {}\n',
    'sig_os_bare_metal.kl': '// sigs-flags: --target klausscpu-none\nuse os;\nuse process;\nfn main() {}\n',
    'sig_owner_views.kl': 'struct Q3 { v: [dyn]*u8 }\nstruct Q4 { v: Option<[dyn]*u8> }\nenum Q5 { A([dyn]*u8) }\nfn b1(x: *Option<[dyn]*u8>) {}\nfn b4(x: ()) {}\nfn main() {}\n',
    'sig_use_device.kl': 'use board;\ndevice Rgb at 0xF009_0000 {\n    reg ctl : RW u16 @ 0x00;\n}\nfn main() {}\n',
    'sig_device_use.kl': 'device Rgb at 0xF009_0000 {\n    reg ctl : RW u16 @ 0x00;\n}\nuse board;\nfn main() {}\n',
    'sig_types.kl': "use cmp;\nstruct W<T> { x: T }\nstruct H<T> { a: T, s: String }\nfn a1(x: cmp) {}\nfn a2(x: f32) {}\nfn a3(x: Option) {}\nfn a4(x: Range) {}\nfn a5(x: box []const u8) {}\nfn a6(x: Range<i64, i64>) {}\nfn a7(x: Range<bool>) {}\nfn a8(x: Option<i64, i64>) {}\nfn a9<T>(x: T<i64>) {}\nfn a10(x: i64<u8>) {}\nfn a11(x: W<!>) {}\nfn a12(x: Option<!>) {}\nfn a13(x: Option<H<str>>) {}\nfn a14(x: *raw dyn Clone) {}\nfn a15(x: W<()>) {}\nvar g1: Option<[dyn]str> = None;\nvar g2: () = ();\nfn main() {}\nstruct VV<'a> { s: *'a str }\nfn a16(x: *[dyn]str) {}\nfn a17(x: Option<*Formatter>) {}\nfn a18(x: *raw VV) {}\nstruct Z1 { u: () }\nfn a19(x: [3]!) {}\n",
    'sig_assoc_two_lts.kl': "struct T2<'a, 'b> { s: *'a str, t: *'b str }\ntrait It { type Item; fn get(self) -> i64; }\nimpl<'a, 'b> It for T2<'a, 'b> { type Item = *str; fn get(self) -> i64 { 0 } }\nstruct T3<'a, 'b> { s: *'a str, t: *'b str }\nimpl<'a, 'b> It for T3<'a, 'b> { type Item = Option<*u8>; fn get(self) -> i64 { 0 } }\nfn main() {}\n",
    'sig_lifetimes.kl': "struct V<'a> { s: str }\nstruct T2<'a, 'b> { s: *'a str, t: *'b str }\ntrait Tr { fn f(self) -> i64; }\nimpl<'a: 'static> V<'a> { fn g(self) {} }\nimpl<'a: 'static> Tr for V<'a> { fn f(self) -> i64 { 0 } }\nimpl<'a> T2<'a, 'a> { fn h(self) {} }\nimpl Tr for V<'static> { fn f(self) -> i64 { 1 } }\nimpl V<'b> { fn k(self) {} }\nimpl<'a, 'c> V<'a> { fn m(self) {} }\nstruct T3<'_, 'b> { s: *'b str }\nstruct T4<'a, 'b> { s: *'c str }\nstruct T5<'a> { s: *'c str }\nfn p(x: T2<'static>) {}\nfn q(x: *'a 'b u8) {}\nfn r(x: str<'a, 'b>) {}\nfn s(x: V<'a, 'b>) {}\nimpl<'a> V<'a> { fn n<'a>(self) {} }\nfn u<'a: 'z>(x: *'a u8) {}\nfn main() {}\nstruct Z<'a> { t: T2<'a> }\nstruct Y { s: *'q str }\n",
    'rv3_sub1.kl': 'trait Show { fn show(self) -> i64; }\nstruct P { x: i64 }\nimpl Show for P { fn show(self) -> i64 { self.x } }\nfn pick(a: str, b: str) -> str { a }\nfn main() { }\n',
    # (Mutant M5: a view as a type argument, refused in an item that isn't
    # pending; before, only a probe on the reviewer's machine caught it.)
    'sig_view_type_arg.kl': 'struct W<T> { x: T }\nfn f(w: W<*i64>) -> i64 { 0 }\nfn g(w: Option<W<[]u8>>) {}\nfn main() {}\n',
    # (The SH2a1 fix check: MINOR 5's probes, a diagnostic of a non-pending
    # item with a note in a pending one (n4) or in a struct with a derive
    # (d1-d4); NIT 7's, a constant's error reached through a pending `const`
    # item (c1, c2); NIT 8's, a packed struct's bitfields.)
    'fx_n4_var_fn.kl': 'fn f<T: Clone>(x: T) { }\nvar f: i64 = 0;\nfn main() { }\n',
    'fx_d1_derive_marked.kl': "#[derive(Clone)]\nstruct H<'a> { n: i64 }\nfn main() { }\n",
    'fx_d2_derive_bits.kl': '#[derive(Clone)]\nstruct B { a: u32 bits 40, b: u8 }\nfn main() { }\n',
    'fx_d3_derive_view.kl': '#[derive(Clone, Debug)]\nstruct V { s: [dyn]*u8, n: i64 }\nfn main() { }\n',
    'fx_d4_derive_nomain.kl': '#[derive(Clone)]\nstruct H { n: i64 }\n',
    'fx_c1_const_len.kl': 'let N: i64 = 1 / 0;\nfn f<T: Clone>(x: T) -> [N]u8 { [0; N] }\nfn main() { }\n',
    'fx_c2_const_len_plain.kl': 'let N: i64 = 1 / 0;\nstruct S { a: [N]u8 }\nfn main() { }\n',
    'sig_packed_bits.kl': '#[repr(packed)]\nstruct PB { a: u8, b: u32 bits 3, c: u32 bits 20, d: u16 }\n#[repr(packed(2))]\nstruct PB2 { a: u8, b: u64 bits 33, c: u8 }\nfn main() {}\n',
    # (SH2a2's site coverage: names/traits.rs's collection steps, which
    # no corpus program reached; sig_traits_decls found klk's `type_span`
    # missing the traits.)
    'sig_traits_decls.kl': 'trait i64 { fn f(self); }\ntrait Tw { fn f(self); }\ntrait Tw { fn g(self); }\ntrait Tp<Self> { fn f(self); }\ntrait Sa { fn a(self); }\ntrait Sb: Sa + Sa { fn b(self); }\ntrait Cy1: Cy2 { fn c(self); }\ntrait Cy2: Cy1 { fn d(self); }\ntrait Two { fn m(self); fn m(self) -> i64; }\ntrait Kc { let m: i64; fn m(self); }\nfn main() {}\n',
    'sig_traits_impls.kl': 'trait T { fn a(self) -> i64; fn b(self) -> i64; fn c(self) -> i64; }\nstruct S { x: i64 }\nimpl T for S {\n    fn a(self) -> i64 { 1 }\n    fn a(self) -> i64 { 2 }\n    extern fn b(self) -> i64;\n    unsafe fn c(self) -> i64 { 3 }\n}\nimpl Drop for i64 { fn drop(var self) {} }\nfn main() {}\n',
    'sig_traits_bounds.kl': 'trait It { type Item; fn get(self) -> i64; }\ntrait P<A> { fn p(self) -> i64; }\ntrait Q { fn q(self) -> i64; }\nfn f1<T: Q(i64)>(x: T) {}\nfn f2<T: Q<i64>>(x: T) {}\nfn f3<T: P<i64, u8>>(x: T) {}\nfn f4<T: It<Item = i64, Item = u8>>(x: T) {}\nfn f5<T: Fn(())>(x: T) {}\nfn f6<T: It>(x: <T as It>.Nope) {}\nfn f7<T>(x: <T as It>.Item) {}\nfn f8<T: It>(x: T) where i64: Q {}\nstruct S { x: i64 }\nimpl Q for S { fn q(self) -> i64 { 0 } }\nimpl S { fn m(self) where i64: Q {} }\nfn main() {}\n',
    'sig_traits_more.kl': 'trait It { type Item; fn get(self) -> i64; }\ntrait Q { fn q(self) -> i64; }\nstruct S { x: i64 }\nimpl It for S { fn get(self) -> i64 { 0 } }\nfn f(x: S.Item) {}\nstruct R { x: i64 }\nimpl Q for R { fn q(self) -> i64 where u8: Q { 0 } }\nstruct D { x: i64 }\nimpl Drop for *D { fn drop(var self) {} }\nimpl Drop for [2]D { fn drop(var self) {} }\nimpl Drop for (D, i64) { fn drop(var self) {} }\nfn main() {}\n',
}
FILES.update(SIGS)
# MAJOR 2: layouts aren't compared yet (SELF_HOSTING_PLAN §11): these
# programs print sizes, alignments and offsets, for SH2b2's hook A (klc's
# folded constants) or SH3a0's dump to compare.
LAYOUT = {
    'layout_records.kl': '// Layouts (the SH2a1 built review\'s MAJOR 2): records, alignment and padding.\nstruct A { a: u8, b: u64, c: u16 }\nstruct B { a: u64, b: u8 }\nstruct C { a: u8, b: u16, c: u8, d: u32, e: u8 }\nstruct D { a: bool, b: f64, c: i32 }\nstruct E { }\nstruct F { x: E, y: u8 }\nstruct G { a: [3]u8, b: u16 }\nstruct H { a: [5]u16, b: [0]u64, c: u8 }\nstruct N1 { a: A, b: u8 }\nstruct N2 { a: u8, b: N1, c: [2]B }\nstruct P { s: str, n: i64, t: u8 }\nstruct Q { p: *raw u8, b: u8 }\nstruct R { v: [dyn]u32, b: bool }\nstruct T3 { t: (u8, u64, u16), u: (bool, bool) }\nfn main() {\n    print(size_of(A), " ", align_of(A), " ", offset_of(A, a), " ", offset_of(A, b), " ", offset_of(A, c), "\\n");\n    print(size_of(B), " ", align_of(B), " ", offset_of(B, b), "\\n");\n    print(size_of(C), " ", align_of(C), " ", offset_of(C, b), " ", offset_of(C, c), " ", offset_of(C, d), " ", offset_of(C, e), "\\n");\n    print(size_of(D), " ", align_of(D), " ", offset_of(D, b), " ", offset_of(D, c), "\\n");\n    print(size_of(E), " ", align_of(E), " ", size_of(F), " ", align_of(F), " ", offset_of(F, y), "\\n");\n    print(size_of(G), " ", align_of(G), " ", offset_of(G, b), "\\n");\n    print(size_of(H), " ", align_of(H), " ", offset_of(H, b), " ", offset_of(H, c), "\\n");\n    print(size_of(N1), " ", align_of(N1), " ", offset_of(N1, b), "\\n");\n    print(size_of(N2), " ", align_of(N2), " ", offset_of(N2, b), " ", offset_of(N2, c), "\\n");\n    print(size_of(P), " ", align_of(P), " ", offset_of(P, n), " ", offset_of(P, t), "\\n");\n    print(size_of(Q), " ", align_of(Q), " ", size_of(R), " ", align_of(R), " ", offset_of(R, b), "\\n");\n    print(size_of(T3), " ", align_of(T3), " ", offset_of(T3, u), " ", size_of((u8, u64)), " ", align_of((u16, u8)), "\\n");\n    print(size_of([7]A), " ", size_of([3][5]u16), " ", align_of([2]B), "\\n");\n}\n',
    'layout_enums.kl': '// Layouts (the SH2a1 built review\'s MAJOR 2): enums, Option and Result.\nenum Small { A, B, C }\nenum Tagged: u16 { A = 1, B = 300 }\nenum Wide: i64 { Lo = -5, Hi = 9 }\nenum Pay { None, One(u8), Two(u64, u8), Three(u16, [3]u8) }\nenum Nest { A(Pay), B(u8) }\nstruct S { a: u8, b: u32 }\nenum Holds { X(S), Y([2]S), Z }\nfn main() {\n    print(size_of(Small), " ", align_of(Small), " ", size_of(Tagged), " ", align_of(Tagged), " ", size_of(Wide), "\\n");\n    print(size_of(Pay), " ", align_of(Pay), " ", size_of(Nest), " ", align_of(Nest), "\\n");\n    print(size_of(Holds), " ", align_of(Holds), "\\n");\n    print(size_of(Option<u8>), " ", size_of(Option<u64>), " ", align_of(Option<u64>), " ", size_of(Option<S>), " ", size_of(Option<*const u8>), "\\n");\n    print(size_of(Option<Option<u16>>), " ", size_of(Result<u8, u64>), " ", align_of(Result<u8, u64>), " ", size_of(Result<S, Pay>), "\\n");\n    print(size_of([4]Pay), " ", size_of(Option<[3]u16>), " ", size_of((Pay, u8)), "\\n");\n}\n',
    'layout_repr.kl': '// Layouts (the SH2a1 built review\'s MAJOR 2): packed, align(N), unions,\n// bitfields, generic instances.\n#[repr(packed)]\nstruct Pk { a: u8, b: u64, c: u16 }\n#[repr(packed(2))]\nstruct Pk2 { a: u8, b: u64, c: u8 }\n#[repr(align(16))]\nstruct Al { a: u8 }\n#[repr(align(64))]\nstruct Al64 { a: u32, b: u8 }\nstruct InAl { c: u8, x: Al, d: u8 }\nunion U { a: u8, b: u64, c: [3]u16 }\nunion U2 { a: [5]u8, b: u32 }\nstruct HasU { t: u8, u: U, v: U2 }\nstruct Bits { a: u32 bits 3, b: u32 bits 5, c: u32 bits 30, d: u8 }\nstruct Bits2 { a: u8 bits 1, _: u8 bits 0, b: u8 bits 7, c: u16 bits 9 }\nstruct Pair<T> { a: u8, b: T }\nstruct Wrap<T> { x: [3]T, y: Pair<T> }\nfn main() {\n    print(size_of(Pk), " ", align_of(Pk), " ", offset_of(Pk, b), " ", offset_of(Pk, c), "\\n");\n    print(size_of(Pk2), " ", align_of(Pk2), " ", offset_of(Pk2, b), " ", offset_of(Pk2, c), "\\n");\n    print(size_of(Al), " ", align_of(Al), " ", size_of(Al64), " ", align_of(Al64), "\\n");\n    print(size_of(InAl), " ", align_of(InAl), " ", offset_of(InAl, x), " ", offset_of(InAl, d), "\\n");\n    print(size_of(U), " ", align_of(U), " ", size_of(U2), " ", align_of(U2), "\\n");\n    print(size_of(HasU), " ", align_of(HasU), " ", offset_of(HasU, u), " ", offset_of(HasU, v), "\\n");\n    print(size_of(Bits), " ", align_of(Bits), " ", offset_of(Bits, d), " ", size_of(Bits2), " ", align_of(Bits2), "\\n");\n    print(size_of(Pair<u64>), " ", offset_of(Pair<u64>, b), " ", size_of(Pair<u16>), " ", align_of(Pair<Al>), "\\n");\n    print(size_of(Wrap<u32>), " ", offset_of(Wrap<u32>, y), " ", size_of(Wrap<Pk>), " ", align_of(Wrap<Al64>), "\\n");\n    print(size_of(Option<Al>), " ", align_of(Option<Al>), " ", size_of([2]Al64), "\\n");\n}\n',
    'layout_large.kl': '// Layouts (the SH2a1 built review\'s MAJOR 2): sizes near the limit (1 TiB).\nstruct Big { a: [1099511627776]u8 }\nstruct Big2 { a: [137438953472]u64 }\nstruct Arr { a: [1024][1024][1024]u8, b: u8 }\nenum E { A([1048576]u64), B(u8) }\nfn main() {\n    print(size_of(Big), " ", size_of(Big2), " ", size_of(Arr), " ", offset_of(Arr, b), " ", align_of(Arr), "\\n");\n    print(size_of(E), " ", align_of(E), "\\n");\n}\n',
    'layout_unions.kl': '// Layouts (the SH2a1 fix check\'s NIT 8): a packed struct holding a union;\n// a bitfield in a union.\nunion UB { a: u32 bits 5, b: u16, c: u8 }\nunion UW { a: u64 bits 40, b: [3]u8 }\n#[repr(packed)]\nstruct PU { t: u8, u: UB, v: u64 }\n#[repr(packed(2))]\nstruct PU2 { t: u8, u: UW, v: u8 }\nstruct HB { t: u8, u: UB, w: UW }\nfn main() {\n    print(size_of(UB), " ", align_of(UB), " ", size_of(UW), " ", align_of(UW), "\\n");\n    print(size_of(PU), " ", align_of(PU), " ", offset_of(PU, u), " ", offset_of(PU, v), "\\n");\n    print(size_of(PU2), " ", align_of(PU2), " ", offset_of(PU2, u), " ", offset_of(PU2, v), "\\n");\n    print(size_of(HB), " ", align_of(HB), " ", offset_of(HB, u), " ", offset_of(HB, w), "\\n");\n}\n',
}
FILES.update(LAYOUT)

# The SH2a2 review's MAJOR 2: gtraits' and ops' built-in answers (Copy,
# Clone, the comparisons, Debug/Display, Hash, the iteration traits, the
# conversions, Index, every operator trait), each against each kind of type,
# through an associated type's bound (`type U: B;`, `impl T for A { type U
# = X; }`), where `--sigs` asks them. Mutants a6, a7, a8, a18 and a19 fail
# on these.
ANSWER_TYPES = ['i64', 'u8', 'i32', 'u64', 'bool', 'f64', 'str', 'String', '()', '*const P', '*raw P', '*P',
         'box P', 'box D', '[3]i64', '[3]D', '[dyn]i64', '[dyn]D', '[]i64', 'box []i64', '(i64, bool)', '(i64, D)',
         'Option<i64>', 'Option<D>', 'Result<i64, bool>', 'P', 'D', 'W', 'E', 'Q', 'fn(i64) -> i64', 'Range<i64>',
         'iter.IntoIter<i64>', 'G<i64>', 'G<D>']
ANSWER_GROUPS = {
    'derivable': ['Copy', 'Clone', 'PartialEq', 'Eq', 'PartialOrd', 'Ord', 'Debug', 'Display', 'hash.Hash'],
    'iteration': ['Iterator', 'DoubleEndedIterator', 'FromIterator<i64>', 'FromIterator<Option<i64>>', 'iter.Sum', 'iter.Product', 'Fn(i64) -> i64', 'FnMut(i64) -> i64'],
    'convert': ['From<i64>', 'From<u8>', 'Into<i64>', 'Into<f64>', 'TryFrom<i64>', 'TryInto<u8>', 'Index<i64>', 'IndexMut<i64>'],
    'arith': ['ops.Add<i64>', 'ops.Add<f64>', 'ops.Add<bool>', 'ops.Sub<u8>', 'ops.Mul<i64>', 'ops.Div<f64>', 'ops.Rem<i64>', 'ops.Neg', 'ops.Not'],
    'bits': ['ops.BitAnd<bool>', 'ops.BitOr<i64>', 'ops.BitXor<u8>', 'ops.Shl<i64>', 'ops.Shr<u8>', 'ops.AddAssign<i64>', 'ops.ShlAssign<u8>', 'ops.BitXorAssign<bool>'],
}
ANSWER_HEAD = 'use ops;\nuse iter;\nuse hash;\nstruct P { n: i64 }\nstruct D { n: i64 }\nimpl Drop for D {\n    fn drop(var self) {}\n}\nunion W { a: i64, b: f64 }\nenum E { A, B }\n#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]\nstruct Q { n: i64 }\nstruct G<T> { x: T }\n'


def answers(group, bounds):
    s = [f"// The built-in trait answers (the SH2a2 review's MAJOR 2), {group}: each bound\n// against each kind of type, through an associated type's bound.\n" + ANSWER_HEAD]
    k = 0
    for bi, b in enumerate(bounds):
        s.append(f'trait T{bi} {{ type U: {b}; }}\n')
        for t in ANSWER_TYPES:
            k += 1
            s.append(f'struct A{k} {{ k: i64 }}\nimpl T{bi} for A{k} {{ type U = {t}; }}\n')
    s.append('fn main() {}\n')
    return ''.join(s)


FILES.update({f'sig_answers_{g}.kl': answers(g, bs) for g, bs in ANSWER_GROUPS.items()})
# The SH2a2 review's probes: u1, u2 (a projection deeper than klc makes,
# MINOR 2), u6 (a `dyn` only in a body, MINOR 4), u7, u8b, u10, u11 (the
# built-in answers, MAJOR 2), u12 (a derived generic `impl`, MAJOR 1).
REVIEW4 = {
    'rv4_u1_deep_proj_sig.kl': 'trait Nest {\n    type N: Nest;\n    fn v(self: Self) -> i64;\n}\n\nfn deep<T: Nest>(t: T, u: T.N.N.N.N.N.N.N.N.N.N.N.N.N.N.N.N.N.N) -> i64 {\n    t.v()\n}\n\nfn main() {\n}\n',
    'rv4_u2_branch_proj_sig.kl': 'trait Tree {\n    type L: Tree;\n    type R: Tree;\n}\n\nfn deep<T: Tree>(u: T.L.R.L.R.L) -> i64 {\n    0\n}\n\nfn main() {\n}\n',
    'rv4_u6_dyn_body_only.kl': 'trait Show { fn show(self) -> i64; }\nstruct S { n: i64 }\nimpl Show for S { fn show(self) -> i64 { self.n } }\nfn f(x: i64) -> i64 {\n    let b: box dyn Show = box S { n: x };\n    b.show()\n}\nfn main() { print(f(3), "\\n"); }\n',
    'rv4_u7_drop_not_copy.kl': 'struct D { n: i64 }\nimpl Drop for D {\n    fn drop(var self) {}\n}\ntrait Tr {\n    type U: Copy;\n    fn get(self) -> i64;\n}\nstruct S { k: i64 }\nimpl Tr for S {\n    type U = D;\n    fn get(self) -> i64 { self.k }\n}\nfn main() {}\n',
    'rv4_u8b_bool_not_add_bool.kl': 'use ops;\ntrait Tr {\n    type U: ops.Add<bool>;\n    fn get(self) -> i64;\n}\nstruct S { k: i64 }\nimpl Tr for S {\n    type U = bool;\n    fn get(self) -> i64 { self.k }\n}\nfn main() {}\n',
    'rv4_u10_builtin_answers.kl': "// Each built-in trait answer of gtraits/ops reached through an associated type's bound.\nstruct D { n: i64 }\nimpl Drop for D {\n    fn drop(var self) {}\n}\nstruct P { n: i64 }\ntrait TCopy { type U: Copy; }\ntrait TClone { type U: Clone; }\ntrait TEq { type U: PartialEq; }\ntrait TOrd { type U: Ord; }\ntrait TPOrd { type U: PartialOrd; }\ntrait TDebug { type U: Debug; }\ntrait TDisplay { type U: Display; }\nstruct A1 { k: i64 }\nstruct A2 { k: i64 }\nstruct A3 { k: i64 }\nstruct A4 { k: i64 }\nstruct A5 { k: i64 }\nstruct A6 { k: i64 }\nstruct A7 { k: i64 }\nstruct A8 { k: i64 }\nstruct A9 { k: i64 }\nstruct A10 { k: i64 }\nstruct A11 { k: i64 }\nstruct A12 { k: i64 }\nimpl TCopy for A1 { type U = D; }\nimpl TCopy for A2 { type U = String; }\nimpl TClone for A3 { type U = P; }\nimpl TEq for A4 { type U = P; }\nimpl TEq for A5 { type U = bool; }\nimpl TOrd for A6 { type U = bool; }\nimpl TOrd for A7 { type U = f64; }\nimpl TPOrd for A8 { type U = str; }\nimpl TDebug for A9 { type U = P; }\nimpl TDisplay for A10 { type U = P; }\nimpl TDisplay for A11 { type U = i64; }\nimpl TCopy for A12 { type U = *const P; }\nfn main() {}\n",
    'rv4_u11_eq_union.kl': 'union W { a: i64, b: f64 }\ntrait TEq { type U: PartialEq; }\ntrait TDbg { type U: Debug; }\nstruct A1 { k: i64 }\nstruct A2 { k: i64 }\nimpl TEq for A1 { type U = W; }\nimpl TDbg for A2 { type U = W; }\nfn main() {}\n',
    'rv4_u12_derive_generic.kl': '#[derive(PartialEq, PartialOrd)]\nstruct Pair<T> { a: T, b: T }\n#[derive(PartialEq, PartialOrd, Eq, Ord)]\nenum Tag { A, B }\nfn main() {}\n',
    # (The fix check's F2: a `dyn` only in a global's initializer closure.)
    'rv4_g1_dyn_global_init.kl': 'trait Show { fn show(self) -> i64; }\nstruct S { n: i64 }\nimpl Show for S { fn show(self) -> i64 { self.n } }\nlet G: fn(i64) -> i64 = |x| {\n    let b: box dyn Show = box S { n: x };\n    b.show()\n};\nfn main() { print(G(2), "\\n"); }\n',
}
FILES.update(REVIEW4)

# The SH2b1 built review: MINOR 2, b1's constructs each alone in a file
# (an int-to-bool cast, a loop variable's read-only report, `[]T as str`),
# so a mutant of one fails the gate; MAJOR 2, a non-generic enum's own
# function (`E.f()`, `E.f` as a value) next to a struct's.
SH2B1 = {
    'b1_cast_bool.kl': 'fn f(n: i64) -> bool {\n    n as bool\n}\nfn main() {\n    print(f(3), f(0), "\\n");\n}\n',
    'b1_loop_var_write.kl': 'fn main() {\n    let a = [1, 2, 3];\n    for x in a {\n        x = 2;\n        x += 1;\n    }\n}\n',
    'b1_slice_as_str.kl': 'fn main() {\n    let a: [2]i64 = [1, 2];\n    let s = a[..] as str;\n    let b: [2]u8 = [104, 105];\n    let t = b[..] as str;\n}\n',
    'b1_enum_assoc.kl': ('enum Mode {\n    Fast,\n    Slow,\n}\nimpl Mode {\n    fn default_speed() -> i64 {\n        3\n    }\n}\n'
                         'struct P {\n    x: i64,\n}\nimpl P {\n    fn zero() -> i64 {\n        0\n    }\n}\n'
                         'fn main() {\n    let a = Mode.default_speed();\n    let b = P.zero();\n    let f = Mode.default_speed;\n    print(a + b + f(), "\\n");\n}\n'),
}
FILES.update(SH2B1)

# The follow-ups of main 22c80ac's merge: mutant Q's `[dyn]str` refusals,
# each alone in a function (the SH2b1 review's p/dynstr_alone.kl); and
# four message sites the seeded mutants reached only by chance: the
# interrupt's name and an `extern fn`'s `;` (parser.rs), two lifetimes
# given one (regions.rs), type arguments of a trait that takes none
# (traits.rs).
FOLLOW = {
    'b1_dynstr_alone.kl': ('struct H { x: i64 }\nfn f(ws: [dyn]str) -> i64 {\n    var v = ws;\n    let s = v.pop();\n    1\n}\n'
                           'fn g(hs: [dyn]*const H) -> i64 {\n    var v = hs;\n    v.swap_remove(0);\n    2\n}\n'
                           'fn h(ws: [dyn]str, xs: [dyn]str) -> i64 {\n    var v = ws;\n    v.extend_from_slice(xs[..]);\n    3\n}\n'
                           'fn main() {\n    var ws: [dyn]str = [];\n    ws.push("a");\n    print(f(ws), "\\n");\n}\n'),
    'site_interrupt_name.kl': 'device D at 0x100 { reg a: RW u32 @ 0; interrupt t = 0; }\ninterrupt D.5 { }\nfn main() {}\n',
    'site_extern_semi.kl': 'extern fn f() -> i64 5\nfn main() {}\n',
    'site_extern_body.kl': 'extern fn f() -> i64 { 5 }\nfn main() {}\n',
    'site_two_lifetimes.kl': "struct P<'a, 'b> { x: str<'a>, y: str<'b> }\nfn f(p: P<'static>) -> i64 { 1 }\nfn main() {}\n",
    # (KF2-1's memo, ported to klk's view_targets: an instance nested 18
    # deep in a signature, each level holding its argument twice.)
    'vt_nested_w18.kl': 'struct W<T> { a: T, b: T }\nfn f(x: W<W<W<W<W<W<W<W<W<W<W<W<W<W<W<W<W<W<*const i64>>>>>>>>>>>>>>>>>>) -> i64 { 1 }\nfn main() { print(1, "\\n"); }\n',
    'site_trait_no_targs.kl': 'trait T { fn f(self) -> i64; }\nstruct S { n: i64 }\nimpl T<i64> for S { fn f(self) -> i64 { self.n } }\nfn main() {}\n',
}
FILES.update(FOLLOW)

# SH2b2's full run: two of FOLLOW's sites missed (`D.5` is the "name"
# site, and one lifetime of two a function's parameter's), so reached
# here as meant: `interrupt D t` (no `.`), a lifetime on an `impl` of a
# struct that takes none (regions.rs `header`); and impl_rules' derived
# `Ord` of a type whose own `PartialEq` has no `impl Eq` (names/traits.rs,
# reached in the hook-A form).
SH2B2 = {
    'site_interrupt_dot.kl': 'device D at 0x100 { reg a: RW u32 @ 0; interrupt t = 0; }\ninterrupt D t { }\nfn main() {}\n',
    'site_impl_lifetime.kl': "struct Q { x: i64 }\nimpl<'a> Q<'a> { fn f(self) -> i64 { 1 } }\nfn main() {}\n",
    'site_derive_ord_not_eq.kl': '#[derive(PartialOrd, Ord)]\nstruct S { x: i64 }\nimpl PartialEq for S { fn eq(self, o: *const S) -> bool { self.x == o.x } }\nfn main() {}\n',
}
FILES.update(SH2B2)

# The SH2b2 built review's probes (NIT: kept as edge files): its nine probes,
# among them sh2b2_rem_neg1 (`MIN % -1` folded; mutant M) and the witness
# probes sh2b2_cov_enums and sh2b2_let_forms (the only inputs killing mutant
# B, a witness chosen past the first missing constructor); and MINOR 2's
# global of another module (its source tags read from its own file).
SH2B2_REVIEW = {
    'sh2b2_const_order.kl': '// SH2b2 review probe: constants used before they are declared, whose\n// errors are reported while another constant is evaluated; a cycle\n// through an array length; a `var` and a C global in a constant.\nextern let errno_like: i32;\nlet A: i64 = B + C[1];\nlet B: i64 = 10 / Z;\nlet Z: i64 = 0;\nlet C: [L]i64 = [1, 2, 3];\nlet L: i64 = 3;\nvar V: i64 = A;\nlet W: i64 = V;\nlet X: i32 = errno_like;\nlet Y: [Q]u8 = [0; 2];\nlet Q: i64 = R;\nlet R: i64 = Q;\nlet S: u8 = 256;\nlet T: i8 = -129;\nfn main() {\n    print(A, B, C[0], V, W, X, S, T);\n}\n',
    'sh2b2_cov_enums.kl': '// SH2b2 review probe: nested and wide enums, guards, `@`, nested\n// alternatives, structs and tuples; coverage messages compared.\nenum Wide { A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, B0, B1, B2, B3, B4, B5, B6, B7, B8, B9 }\nenum Tree { Leaf(i64), Node(Inner, bool), Empty }\nenum Inner { X(u8), Y(bool, bool), Z }\nstruct P { x: i64, y: bool, t: Inner }\n\nfn w(v: Wide) -> i64 {\n    match v {\n        Wide.A0 | Wide.A1 => 0,\n        Wide.B9 => 1,\n        Wide.A1 => 2,\n    }\n}\nfn w2(v: Wide) -> i64 {\n    match v {\n        Wide.A0 => 0,\n        Wide.A2 => 0,\n        _ => 1,\n        Wide.A3 => 2,\n    }\n}\nfn t1(v: Tree) -> i64 {\n    match v {\n        Tree.Leaf(0..=5) => 0,\n        Tree.Node(Inner.Y(true, _), true) => 1,\n        Tree.Node(Inner.X(n), b) if b => n as i64,\n        Tree.Node(Inner.Z, _) => 2,\n        Tree.Empty => 3,\n    }\n}\nfn t2(v: Tree) -> i64 {\n    match v {\n        Tree.Leaf(_) => 0,\n        Tree.Node(Inner.Y(true | false, true), _) => 1,\n        Tree.Node(Inner.Y(_, false), false | true) => 2,\n        Tree.Node(Inner.X(0 | 1 | 0), _) => 3,\n        Tree.Node(Inner.X(2..=255 | 1), _) => 4,\n        Tree.Node(Inner.Z | Inner.Z, _) => 5,\n        Tree.Empty | Tree.Leaf(3) => 6,\n    }\n}\nfn s1(p: P) -> i64 {\n    match p {\n        P { x: 0, y: true, .. } => 0,\n        P { y: false, t: Inner.Z, .. } => 1,\n        whole @ P { t: Inner.X(k @ (1 | 2)), .. } => whole.x + k as i64,\n    }\n}\nfn tup(a: bool, b: bool, c: Option<bool>) -> i64 {\n    match (a, b, c) {\n        (true, true, Some(true)) => 0,\n        (false, _, None) => 1,\n        (_, false, Some(_)) => 2,\n        (true, _, None) => 3,\n    }\n}\nfn opt(o: Option<Option<bool>>) -> i64 {\n    match o {\n        Some(Some(true)) => 0,\n        None => 1,\n    }\n}\nfn res(r: Result<Option<u8>, bool>) -> i64 {\n    match r {\n        Ok(Some(0..=200)) => 0,\n        Ok(None) => 1,\n        Err(true) => 2,\n        Ok(Some(201..=255)) => 3,\n    }\n}\nfn boo(a: bool) -> i64 {\n    match a {\n        true if a => 0,\n    }\n}\nfn boo2(a: bool, b: bool) -> i64 {\n    match (a, b) {\n        (true, true) => 0,\n        (false, false) => 1,\n    }\n}\nfn strs(s: str) -> i64 {\n    match s {\n        "a" => 0,\n        "b" | "a" => 1,\n        "\\u{301}x\\n" => 2,\n    }\n}\nfn unit(u: ()) -> i64 {\n    match u {\n        () => 0,\n        _ => 1,\n    }\n}\nfn main() {\n    print(w(Wide.A0), w2(Wide.A0), t1(Tree.Empty), t2(Tree.Empty), s1(P { x: 1, y: true, t: Inner.Z }));\n    print(tup(true, true, None), opt(None), res(Ok(None)), boo(true), boo2(true, true), strs("a"), unit(()));\n}\n',
    'sh2b2_cov_ranges.kl': '// SH2b2 review probe: integer ranges with gaps, overlaps, endpoint\n// warnings, MIN/MAX, every integer width; coverage messages compared.\nfn a(x: u8) -> i64 {\n    match x {\n        0..=9 => 0,\n        10..20 => 1,\n        30..=255 => 2,\n    }\n}\nfn b(x: i8) -> i64 {\n    match x {\n        -128..=-1 => 0,\n        1..=126 => 1,\n    }\n}\nfn c(x: i64) -> i64 {\n    match x {\n        0..=10 => 0,\n        10..=20 => 1,\n        5 => 2,\n        20..=30 => 3,\n        -5..=0 => 4,\n        _ => 5,\n    }\n}\nfn d(x: u64) -> i64 {\n    match x {\n        0 => 0,\n        18446744073709551615 => 1,\n        2..=100 => 2,\n    }\n}\nfn e(x: i16) -> i64 {\n    match x {\n        i16.MIN..=0 => 0,\n        1..=i16.MAX => 1,\n        7 => 2,\n    }\n}\nfn f(x: u32) -> i64 {\n    match x {\n        1 | 3 | 5 | 7 => 0,\n        9..=4294967294 => 1,\n    }\n}\nfn g(x: i32) -> i64 {\n    match x {\n        0..=100 => 0,\n        50..=60 => 1,\n        -1 | 101 => 2,\n        i32.MIN..=-2 => 3,\n        102.. => 4,\n        3 | 200 => 5,\n    }\n}\nfn h(x: u16) -> i64 {\n    match x {\n        0..=10 | 20..=30 => 0,\n        5..=25 => 1,\n        31..=65535 => 2,\n    }\n}\nfn main() {\n    print(a(1), b(1), c(1), d(1), e(1), f(1), g(1), h(1));\n}\n',
    'sh2b2_f64_opt.kl': '// SH2b2 review probe: f64 constants, methods and errors; Option/Result\n// methods without closures; `?` on Option and Result, and its errors.\nfn fl(x: f64, p: *const f64) -> f64 {\n    let a = f64.MAX + f64.EPSILON - f64.MIN_POSITIVE;\n    let b = x.sqrt().abs().floor() + p.ceil() + x.powi(3) + x.min(a).max(1.0).clamp(0.0, 2.0);\n    let c = f64.from_bits(x.to_bits() ^ 1);\n    let n = f64.NAN;\n    let i = f64.INFINITY;\n    if n != n && i > a && x.is_nan() == false {\n        return b;\n    }\n    let bad1 = x.sqroot();\n    let bad2 = f64.PIE;\n    let bad3 = x.powi(1.0);\n    let bad4 = x.min(1.0, 2.0);\n    let bad5 = f64.sqrt;\n    let bad6 = f64.from_bits(1, 2);\n    let bad7 = x.fetch_add(1.0);\n    let bad8 = x % 2.0 + (x as i64) as f64 + 3 as f64;\n    let bad9 = x & 1.0;\n    a + c + b\n}\nfn op(o: Option<i64>, r: Result<i64, bool>) -> i64 {\n    let a = o.unwrap_or(3) + o.unwrap() + r.unwrap_or(4);\n    let b = o.is_some() && r.is_ok() || o.is_none() && r.is_err();\n    let c = r.ok();\n    let d = o.ok_or(false);\n    let e = o.expect("x") + r.expect("y");\n    let f = r.unwrap_err();\n    let g = o.or(Some(1)).xor(None).and(Some(2));\n    let h = o.nope();\n    let i = r.unwrap_or_default();\n    a + e\n}\nfn q1(o: Option<i64>) -> Option<i64> {\n    let x = o?;\n    Some(x + 1)\n}\nfn q2(r: Result<i64, bool>) -> Result<i64, bool> {\n    let x = r?;\n    Ok(x)\n}\nfn q3(o: Option<i64>) -> Result<i64, bool> {\n    let x = o?;\n    Ok(x)\n}\nfn q4(r: Result<i64, u8>) -> Result<i64, bool> {\n    let x = r?;\n    Ok(x)\n}\nfn q5(r: Result<i64, bool>) -> i64 {\n    let x = r?;\n    x\n}\nfn q6(x: i64) -> Option<i64> {\n    let y = x?;\n    Some(y)\n}\nfn main() {\n    let v = 1.5;\n    print(fl(2.0, &v), op(None, Ok(1)), q1(None).is_none(), q2(Ok(1)).is_ok(), q5(Ok(1)), q6(1).is_some());\n}\n',
    'sh2b2_guards.kl': '// SH2b2 review probe: guards (bindings read-only, jumps out of a guard),\n// let-else bodies that do and don\'t diverge, `@` with alternatives,\n// patterns\' type errors.\nenum E { A(i64), B(bool), C }\nstruct S { v: i64, w: bool }\n\nfn g1(e: E, n: i64) -> i64 {\n    var t = 0;\n    for i in 0..n {\n        match e {\n            E.A(x) if x > i => t += x,\n            E.A(x) if { x += 1; x > 0 } => t += 1,\n            E.B(b) if b && { break; } => t += 2,\n            E.B(_) if { return 3; } => t += 3,\n            E.C if t > 0 => continue,\n            _ => {}\n        }\n    }\n    t\n}\nfn g2(e: E) -> i64 {\n    let E.A(x) = e else { loop {} };\n    let E.A(y) = e else { match e { E.B(_) => return 1, _ => panic("p") } };\n    let E.A(z) = e else { if x > 0 { return 2; } else { panic("q"); } };\n    let E.A(w) = e else { if x > 0 { return 2; } };\n    let E.A(u) = e else { while true { return 3; } };\n    x + y + z + w + u\n}\nfn g3(e: E) -> i64 {\n    match e {\n        a @ (E.A(_) | E.C) => 1,\n        b @ E.B(c @ true) => 2,\n        d @ E.A(1 | 2) => 3,\n        E.B(e @ false | e @ true) => 4,\n        _ => 0,\n    }\n}\nfn g4(s: S) -> i64 {\n    match s {\n        S { v: 1, w: 3 } => 0,\n        S { v: true, .. } => 1,\n        S { q: 1, .. } => 2,\n        S { v, v, .. } => 3,\n        _ => 5,\n    }\n}\nfn g6(e: E) -> i64 {\n    match e {\n        E.A(1, 2) => 0,\n        E.B => 1,\n        E.D => 2,\n        E.C(1) => 3,\n        C => 5,\n    }\n}\nfn g5(t: (i64, bool, u8)) -> i64 {\n    match t {\n        (1, ..) => 0,\n        (.., 3) => 1,\n        (_, true, _, _) => 2,\n        (a, .., b, c) => 3,\n        (2, .., true, ..) => 4,\n        (x, y) => 5,\n        _ => 6,\n    }\n}\nfn main() {\n    print(g1(E.C, 2), g2(E.C), g3(E.C), g4(S { v: 1, w: true }), g6(E.C), g5((1, true, 2)));\n}\n',
    'sh2b2_let_forms.kl': '// SH2b2 review probe: let, let-else, if let, while let, `for` patterns:\n// binding types, divergence of `else`, refutable lets, through views.\nenum Sh { C(i64), R(i64, u8), E }\nstruct Pair { a: i64, b: Sh }\n\nfn le1(s: Sh) -> i64 {\n    let Sh.R(w, h) = s else { return 0; };\n    w * h as i64\n}\nfn le2(s: Sh) -> i64 {\n    let Sh.C(r) = s else { 5 };\n    r\n}\nfn le3(s: Sh) -> i64 {\n    let Sh.C(r) = s else { if r > 0 { return 1; } else { return 2; } };\n    r\n}\nfn le4(s: Sh) -> i64 {\n    loop {\n        let Sh.C(r) = s else { break; };\n        return r;\n    }\n    let Sh.C(q) = s else { panic("x") };\n    q\n}\nfn le5(p: *const Pair) -> i64 {\n    let Pair { a, b: Sh.R(_, h) } = *p else { return -1; };\n    a + h as i64\n}\nfn irr(s: Sh) -> i64 {\n    let Sh.C(r) = s;\n    r\n}\nfn irr2(p: Pair) -> i64 {\n    let Pair { a, b } = p;\n    let (x, y, z) = (a, true, 3u8);\n    let (m, (n, o)) = (1, (false, Sh.E));\n    let k @ 0..=9 = x;\n    a + x + z as i64 + m + k\n}\nfn il(o: Option<(i64, bool)>) -> i64 {\n    if let Some((n, true)) = o {\n        n\n    } else if let Some((_, false)) | None = o {\n        0\n    } else {\n        1\n    }\n}\nfn wl(xs: *const [dyn]Option<i64>) -> i64 {\n    var i = 0;\n    var t = 0;\n    while let Some(v) = xs[i] {\n        t += v;\n        i += 1;\n        if i >= xs.len { break; }\n    }\n    while let Some(_) | None = xs[0] {\n        break;\n    }\n    t\n}\nfn fp(xs: [3](i64, bool)) -> i64 {\n    var t = 0;\n    for (n, b) in xs {\n        if b { t += n; }\n    }\n    for (n, true) in xs {\n        t += n;\n    }\n    t\n}\nfn main() {\n    var xs: [dyn]Option<i64> = [];\n    xs.push(Some(1));\n    let p = Pair { a: 1, b: Sh.E };\n    print(le1(Sh.E), le2(Sh.E), le3(Sh.E), le4(Sh.E), le5(&p), irr(Sh.E), il(None), wl(&xs), fp([(1, true); 3]));\n}\n',
    'sh2b2_misc.kl': '// SH2b2 review probe: tuples, labelled blocks, range values and loops,\n// `as E` and `from_int`, unions, asserts, varargs, top-level variables.\nenum Color { Red = 1, Green = 5, Blue = 300 }\nenum Dir { N, S }\nunion Num { i: i64, f: f64, b: [8]u8 }\nextern fn printf(f: *const u8, ...) -> i32;\nvar COUNT: i64 = 3;\nlet TABLE: [4]u16 = [1, 2, 3, 65535];\nlet PT: (i64, bool) = (4, true);\nlet NO: Option<i64> = None;\nlet C0: Color = Color.Green;\nlet U: Num = Num { i: 7 };\nvar BAD: Dir = Dir.S;\nlet SHIFT: i64 = 1 << TABLE[1];\n\nfn tup(t: (i64, (bool, u8))) -> i64 {\n    let (a, (b, c)) = t;\n    let x = t.1.1 as i64 + t.0;\n    let y = t.2;\n    let z: (i64, bool) = (1, 2);\n    if b { a + x + c as i64 } else { 0 }\n}\nfn lab(n: i64) -> i64 {\n    let v = \'blk: {\n        if n > 3 { break \'blk 1; }\n        if n > 1 { break \'blk true; }\n        2\n    };\n    \'out: for i in 0..n {\n        for j in (0..=i).rev() {\n            if j == 2 { continue \'out; }\n            if j == 5 { break \'nope; }\n        }\n    }\n    v\n}\nfn rng(n: i64) -> i64 {\n    let r = 0..n;\n    let q = 1..=n;\n    var t = r.start + r.end + q.start() + q.end() + r.len() as i64;\n    for i in (0..20).step_by(3) { t += i; }\n    for i in 0..n { t += i; }\n    for i in \'a\'..=\'z\' { t += i as i64; }\n    let bad = 3..true;\n    if r.contains(&2) && !q.is_empty() { t } else { 0 }\n}\nfn en(n: i64, k: u8) -> i64 {\n    let c = n as Color;\n    let d = Color.from_int(k);\n    let e = Color.from_int(70000);\n    let f = 2.5 as Color;\n    let g = n as Dir;\n    match d {\n        Some(Color.Red) => 1,\n        _ => c as i64,\n    }\n}\nfn un(x: f64) -> i64 {\n    let n = Num { f: x };\n    let m = Num { i: 1, f: 2.0 };\n    let a = unsafe { n.i };\n    let b = n.i;\n    let w = Num { q: 3 };\n    a\n}\nfn asr(a: i64, b: i64) {\n    assert(a == b);\n    assert(a);\n    assert_eq(a, b);\n    assert_eq(a, true);\n    assert_ne(a, b, "msg");\n    assert(a > 0, "positive ", a);\n}\nfn va() {\n    unsafe {\n        printf("%d %f %s\\n", 3, 2.5, "x");\n        printf("%d\\n", 1 << 40, 18446744073709551615, -9223372036854775808);\n        printf("%d\\n", Color.Red, true, (1, 2));\n    }\n}\nfn glob() -> i64 {\n    COUNT += 1;\n    BAD = Dir.N;\n    TABLE[0] as i64 + PT.0 + COUNT + SHIFT + NO.unwrap_or(0)\n}\nfn main() {\n    print(tup((1, (true, 2))), lab(3), rng(4), en(1, 1), un(1.0), glob());\n    asr(1, 1);\n    va();\n}\n',
    'sh2b2_rem_neg1.kl': 'let A: i64 = 7 % -1;\nlet B: i64 = -9 % -1;\nlet C: i32 = 5 % -1;\nlet D: [A + 2]i64 = [0, 0];\nfn main() {\n    print(A, B, C, D[1], "\\n");\n}\n',
    'sh2b2_srctag.kl': 'struct Grid { n: i64 }\nimpl Grid {\n    fn map(self, k: i64) -> i64 { self.n * k }\n    fn filter(self) -> bool { self.n > 0 }\n}\nshared var TICKS: u32 = 0;\nfn area(g: Grid, o: Option<i64>) -> i64 {\n    match o {\n        Some(0..=9) => g.map(2),\n        _ => if g.filter() { 1 } else { 0 },\n    }\n}\nfn swapper(xs: *[dyn]i64) {\n    xs.swap(0, 1);\n}\nfn main() {\n    var v: [dyn]i64 = [];\n    v.push(1);\n    v.push(2);\n    swapper(&v);\n    print(area(Grid { n: 1 }, None), v[0]);\n}\n',
    'mod_sh2b2_mf/main.kl': 'use other;\nfn main() {\n    print(other.K, other.F(2));\n}\n',
    'mod_sh2b2_mf/other.kl': 'pub let K: i64 = 3;\npub let F: fn(i64) -> i64 = |x| x + 1;\npub let G: i64 = 5.max(3);\n',
}
FILES.update(SH2B2_REVIEW)
SH2C1_REVIEW = {
    'sh2c1_bounds_each.kl': '// SH2c1-fix (the built review\'s MAJOR 2): a call whose type arguments\n// miss two parameters\' bounds gets both errors; bound messages with their\n// notes, not pended for another function\'s own `where` (MAJOR 1).\nstruct Cell<T> {\n    v: T,\n}\n\nfn both<A: Copy, B: Ord>(a: A, b: B) -> i64 {\n    0\n}\n\nfn copy_of<T: Copy>(x: T) -> T {\n    x\n}\n\nfn ord_of<T: Ord>(x: T) -> T {\n    x\n}\n\nfn pass_on<U>(u: U) -> U {\n    copy_of(u)\n}\n\nfn pass_ord<U: Copy>(u: U) -> U {\n    ord_of(u)\n}\n\nimpl<T> Cell<T> {\n    fn get(self) -> i64 {\n        both(self.v, self.v)\n    }\n}\n\nfn floats(x: f64) -> i64 {\n    both(1, x)\n}\n\nfn main() {\n    print(both(1, 2), floats(1.5), "\\n");\n}\n',
    'sh2c1_variants_written.kl': "// SH2c1-fix (the built review's MINOR 1): a generic enum's variants\n// written with type arguments or through a generic `impl`'s `Self`.\nenum Tree<T> {\n    Leaf,\n    Node(T),\n}\n\nfn a() -> Tree<i64> {\n    Tree.<i64>.Node(1)\n}\n\nfn b() -> Tree<i64> {\n    Tree.<i64>.Leaf\n}\n\nfn bad() -> Tree<i64> {\n    Tree.<i64, u8>.Node(1)\n}\n\nfn c() -> Tree<u8> {\n    let x: Tree<u8> = Tree.Node(1);\n    x\n}\n\nimpl<T> Tree<T> {\n    fn leaf() -> Tree<T> {\n        Self.Leaf\n    }\n\n    fn node(v: T) -> Tree<T> {\n        Self.Node(v)\n    }\n\n    fn twin(v: T) -> Self {\n        Tree.<T>.Node(v)\n    }\n}\n\nfn main() {\n    let _ = a();\n    let _ = b();\n    let _ = c();\n}\n",
    'sh2c1_ownwhere_proj.kl': "// SH2c1-fix (the fix check's FC1): local_bounds hold parameter ids, so a\n// sibling method's bound error on a projection keeps klc's own-`where` note.\n// SH2c1 fix check: a sibling method passes `I.A` to a function that needs\n// `Copy`, which only another method's own `where I.A: Copy` gives (klc's\n// bound error with its own-`where` note: SH2c2's text, pended c).\n\ntrait Src {\n    type A;\n    fn get(self: Self) -> Self.A;\n}\n\nfn need_copy<X: Copy>(x: X) -> X {\n    x\n}\n\nstruct W<I> {\n    i: I,\n}\n\nimpl<I: Src> W<I> {\n    fn m(self: Self) -> I.A\n    where\n        I.A: Copy,\n    {\n        need_copy(self.i.get())\n    }\n\n    fn n(self: Self) -> I.A {\n        need_copy(self.i.get())\n    }\n}\n\nfn main() {}\n",
}
FILES.update(SH2C1_REVIEW)
# The SH2c2a built review's probes (its MINOR 6: most of SH2c2a's messages
# and rules died only on them): the trait and type paths, written type
# arguments, generic traits' candidates and messages, `into`, `where`
# assumptions, `f64.from_bits`, a generic `unsafe fn` as a value.
SH2C2A_REVIEW = {
    'sh2c2a_assume.kl': "// SH2c2a review: a generic trait's candidates from a `where` assumption on a\n// type holding a parameter (`W<T>: Conv<u8>`): the one candidate gives `b`'s type.\n\ntrait Conv<T> {\n    fn back(self) -> T;\n}\n\nstruct W<T> { v: T }\n\nfn f<T>(w: W<T>) -> i64 where W<T>: Conv<u8> {\n    let b = w.back();\n    b as i64\n}\n\nfn main() {}\n",
    'sh2c2a_from_bits.kl': '// SH2c2a review: `f64.from_bits(b)` is f64\'s own function even where a trait\n// the file sees gives `f64` a `from_bits` too; `i64.from_bits` is the trait\'s.\n\ntrait Bits {\n    fn from_bits(b: u64) -> Self;\n}\n\nimpl Bits for f64 {\n    fn from_bits(b: u64) -> f64 {\n        1.5\n    }\n}\n\nimpl Bits for i64 {\n    fn from_bits(b: u64) -> i64 {\n        b as i64\n    }\n}\n\nfn own() -> f64 {\n    f64.from_bits(4607182418800017408)\n}\n\nfn traits() -> i64 {\n    i64.from_bits(3)\n}\n\nfn main() {\n    print(own(), traits(), "\\n");\n}\n',
    'sh2c2a_gtraits.kl': '// SH2c2a review: generic traits\' candidates: the integer-literal rule, the\n// one candidate that fits, both "can\'t tell which impl" messages, and\n// `x.into()` with nothing to say what it converts to.\n\ntrait Conv<T> {\n    fn conv(x: T) -> Self;\n    fn back(self) -> T;\n}\n\nstruct Fx { bits: i32 }\n\nimpl Conv<i16> for Fx {\n    fn conv(x: i16) -> Fx {\n        Fx { bits: x as i32 }\n    }\n    fn back(self) -> i16 {\n        self.bits as i16\n    }\n}\n\nimpl Conv<u8> for Fx {\n    fn conv(x: u8) -> Fx {\n        Fx { bits: x as i32 }\n    }\n    fn back(self) -> u8 {\n        self.bits as u8\n    }\n}\n\nstruct Gx { bits: i64 }\n\nimpl Conv<i32> for Gx {\n    fn conv(x: i32) -> Gx {\n        Gx { bits: x as i64 }\n    }\n    fn back(self) -> i32 {\n        self.bits as i32\n    }\n}\n\nimpl Conv<u64> for Gx {\n    fn conv(x: u64) -> Gx {\n        Gx { bits: x as i64 }\n    }\n    fn back(self) -> u64 {\n        self.bits as u64\n    }\n}\n\nimpl Conv<bool> for Gx {\n    fn conv(x: bool) -> Gx {\n        Gx { bits: 1 }\n    }\n    fn back(self) -> bool {\n        true\n    }\n}\n\nstruct Hx { v: f64 }\n\nimpl Conv<f64> for Hx {\n    fn conv(x: f64) -> Hx {\n        Hx { v: x }\n    }\n    fn back(self) -> f64 {\n        self.v\n    }\n}\n\nimpl Conv<String> for Hx {\n    fn conv(x: String) -> Hx {\n        Hx { v: 0.0 }\n    }\n    fn back(self) -> String {\n        format("h")\n    }\n}\n\nstruct One { n: i64 }\n\nimpl Conv<u16> for One {\n    fn conv(x: u16) -> One {\n        One { n: x as i64 }\n    }\n    fn back(self) -> u16 {\n        self.n as u16\n    }\n}\n\nfn lit_two_ints() {\n    let a = Fx.conv(300);\n}\n\nfn lit_with_i32() -> i64 {\n    let a = Gx.conv(300);\n    a.bits\n}\n\nfn lit_one_int() -> i64 {\n    let a = One.conv(7);\n    a.n\n}\n\nfn lit_float() -> f64 {\n    let a = Hx.conv(1.5);\n    a.v\n}\n\nfn typed_arg() -> i32 {\n    let x: u8 = 4;\n    let a = Fx.conv(x);\n    a.bits\n}\n\nfn typed_arg_none() {\n    let x: u32 = 4;\n    let a = Fx.conv(x);\n}\n\nfn back_ambiguous() {\n    let f = Fx { bits: 3 };\n    let b = f.back();\n}\n\nfn back_typed() -> u8 {\n    let f = Fx { bits: 3 };\n    let b: u8 = f.back();\n    b\n}\n\nfn back_one() -> u16 {\n    let o = One { n: 3 };\n    o.back()\n}\n\nfn path_lazy() -> i32 {\n    let a: Fx = Conv.conv(5);\n    a.bits\n}\n\nfn path_lazy_typed() -> i32 {\n    let x: i16 = 5;\n    let a: Fx = Conv.conv(x);\n    a.bits\n}\n\nfn path_lazy_two() {\n    let a: Gx = Conv.conv(true);\n}\n\nfn path_lazy_bad() {\n    let a: Fx = Conv.conv(true);\n}\n\nfn hex_lit() {\n    let a = Fx.conv(0x10);\n}\n\nfn exp_lit() {\n    let a = Fx.conv(1e3);\n}\n\nfn param_bounds<T: Conv<u8> + Conv<i16>>(t: T) {\n    let b = t.back();\n}\n\nfn param_bound_one<T: Conv<u8>>(t: T) -> u8 {\n    t.back()\n}\n\nfn param_lit<T: Conv<u8> + Conv<u16>>() {\n    let a = T.conv(4);\n}\n\nfn into_none() {\n    let b: i64 = 5;\n    let c = b.into();\n}\n\nfn try_into_none() {\n    let b: i64 = 5;\n    let c = b.try_into();\n}\n\nfn into_param<T, U: From<T>>(t: T) {\n    let u = t.into();\n}\n\nfn into_typed() -> i64 {\n    let b: i32 = 5;\n    let c: i64 = b.into();\n    c\n}\n\nfn into_flex() {\n    let b: i32 = 5;\n    let c = b.into();\n    let d = 1;\n}\n\nfn from_two() -> u64 {\n    let x: u64 = u64.from(3);\n    x\n}\n\nfn main() {\n    print(lit_with_i32(), lit_one_int(), "\\n");\n}\n',
    'sh2c2a_gtraits2.kl': '// SH2c2a review: generic traits on built-in types (`i64.conv(..)`, `Self`),\n// the literal rule\'s numeric filter and fall-back, `i32` preferred, and the\n// can\'t-tell messages\' word choices.\n\ntrait Conv<T> {\n    fn conv(x: T) -> Self;\n    fn back(self) -> T;\n}\n\nimpl Conv<i16> for i64 {\n    fn conv(x: i16) -> i64 {\n        x as i64\n    }\n    fn back(self) -> i16 {\n        *self as i16\n    }\n}\n\nimpl Conv<u8> for i64 {\n    fn conv(x: u8) -> i64 {\n        x as i64\n    }\n    fn back(self) -> u8 {\n        *self as u8\n    }\n}\n\nimpl Conv<u32> for i64 {\n    fn conv(x: u32) -> i64 {\n        x as i64\n    }\n    fn back(self) -> u32 {\n        *self as u32\n    }\n}\n\nimpl Conv<i32> for bool {\n    fn conv(x: i32) -> bool {\n        x != 0\n    }\n    fn back(self) -> i32 {\n        1\n    }\n}\n\nimpl Conv<u8> for bool {\n    fn conv(x: u8) -> bool {\n        x != 0\n    }\n    fn back(self) -> u8 {\n        1\n    }\n}\n\nimpl Conv<f64> for String {\n    fn conv(x: f64) -> String {\n        format("f")\n    }\n    fn back(self) -> f64 {\n        1.0\n    }\n}\n\nimpl Conv<bool> for String {\n    fn conv(x: bool) -> String {\n        format("b")\n    }\n    fn back(self) -> bool {\n        true\n    }\n}\n\nimpl Conv<i8> for String {\n    fn conv(x: i8) -> String {\n        format("i")\n    }\n    fn back(self) -> i8 {\n        1\n    }\n}\n\nimpl Conv<f64> for f64 {\n    fn conv(x: f64) -> f64 {\n        x\n    }\n    fn back(self) -> f64 {\n        *self\n    }\n}\n\nimpl Conv<bool> for f64 {\n    fn conv(x: bool) -> f64 {\n        1.0\n    }\n    fn back(self) -> bool {\n        true\n    }\n}\n\nimpl Conv<bool> for u8 {\n    fn conv(x: bool) -> u8 {\n        1\n    }\n    fn back(self) -> bool {\n        true\n    }\n}\n\nimpl Conv<String> for u8 {\n    fn conv(x: String) -> u8 {\n        1\n    }\n    fn back(self) -> String {\n        format("s")\n    }\n}\n\nfn three_ints() {\n    let a = i64.conv(300);\n}\n\nfn three_ints_typed() -> i64 {\n    let x: u32 = 9;\n    i64.conv(x)\n}\n\nfn i32_wins() -> bool {\n    bool.conv(7)\n}\n\nfn float_lit_string() -> i64 {\n    let s = String.conv(1.5);\n    s.len\n}\n\nfn int_lit_string() -> i64 {\n    let s = String.conv(15);\n    s.len\n}\n\nfn float_lit_f64() -> f64 {\n    f64.conv(2.5)\n}\n\nfn int_lit_f64() {\n    let x = f64.conv(2);\n}\n\nfn lit_no_int() {\n    let x = u8.conv(2);\n}\n\nfn back_three() {\n    let n: i64 = 4;\n    let b = n.back();\n}\n\nfn back_typed() -> u32 {\n    let n: i64 = 4;\n    n.back()\n}\n\nfn path_three() {\n    let n: i64 = Conv.conv(4);\n}\n\nfn path_bool() -> bool {\n    Conv.conv(4)\n}\n\nfn path_flex() {\n    let n = Conv.conv(4);\n}\n\nfn self_in_impl() -> i64 {\n    I64Helper.go()\n}\n\nstruct I64Helper { n: i64 }\n\ntrait Go {\n    fn go() -> i64;\n}\n\nimpl Go for I64Helper {\n    fn go() -> i64 {\n        3\n    }\n}\n\ntrait Unit2 {\n    fn unit() -> Self;\n    fn again() -> Self;\n}\n\nimpl Unit2 for i64 {\n    fn unit() -> i64 {\n        Self.again()\n    }\n    fn again() -> i64 {\n        4\n    }\n}\n\ntrait Dflt {\n    fn d() -> Self;\n    fn twice() -> Self;\n}\n\nimpl Dflt for u16 {\n    fn d() -> u16 {\n        4\n    }\n    fn twice() -> u16 {\n        Self.d() * 2\n    }\n}\n\nfn main() {\n    print(three_ints_typed(), i32_wins(), "\\n");\n}\n',
    'sh2c2a_gtraits3.kl': '// SH2c2a review: a two-parameter generic trait: the one candidate that fits\n// the argument known fills the other parameter; two that fit can\'t be told\n// apart; a type parameter\'s bounds as the candidates.\n\ntrait Pair<A, B> {\n    fn mk(a: A) -> Self;\n    fn second(self) -> B;\n}\n\nimpl Pair<i16, u8> for bool {\n    fn mk(a: i16) -> bool {\n        a != 0\n    }\n    fn second(self) -> u8 {\n        1\n    }\n}\n\nimpl Pair<u32, u16> for bool {\n    fn mk(a: u32) -> bool {\n        a != 0\n    }\n    fn second(self) -> u16 {\n        2\n    }\n}\n\nimpl Pair<u32, u64> for bool {\n    fn mk(a: u32) -> bool {\n        a == 0\n    }\n    fn second(self) -> u64 {\n        3\n    }\n}\n\nfn fits_one() -> bool {\n    let x: i16 = 4;\n    bool.mk(x)\n}\n\nfn fits_two() {\n    let x: u32 = 4;\n    let b = bool.mk(x);\n}\n\nfn second_typed() -> u16 {\n    let b = true;\n    b.second()\n}\n\nfn second_open() {\n    let b = true;\n    let s = b.second();\n}\n\nfn of_bound<T: Pair<i16, u8> + Pair<u32, u16>>() -> T {\n    let x: u32 = 9;\n    T.mk(x)\n}\n\nfn of_bound_lit<T: Pair<i16, u8> + Pair<u32, u16>>() {\n    let t = T.mk(9);\n}\n\nfn main() {\n    print(fits_one(), second_typed(), "\\n");\n}\n',
    'sh2c2a_infer.kl': '// SH2c2a review: `infer` learning from function values for `Fn`-bounded\n// parameters (`learn_fn_bound`) and from bounds\' bindings, each in a\n// function of its own; and the refusals where nothing says.\n\nfn double(x: i64) -> i64 {\n    x * 2\n}\n\nfn to_u8(x: i64) -> u8 {\n    x as u8\n}\n\nfn neg(b: bool) -> bool {\n    !b\n}\n\nfn compose<A, B, C, F: Fn(A) -> B, G: Fn(B) -> C>(f: F, g: G, a: A) -> C {\n    g(f(a))\n}\n\nfn apply<A, R, F: Fn(A) -> R>(f: F, a: A) -> R {\n    f(a)\n}\n\nfn ret_of<A, R, F: Fn(A) -> R>(f: F) -> i64 {\n    1\n}\n\nfn mut_apply<A, R, F: FnMut(A) -> R>(f: F, a: A) -> R {\n    var g = f;\n    g(a)\n}\n\nfn once_apply<A, R, F: FnOnce(A) -> R>(f: F, a: A) -> R {\n    f(a)\n}\n\ntrait It {\n    type Item;\n    fn next(var self) -> Option<Self.Item>;\n}\n\nstruct Count { n: u64 }\n\nimpl It for Count {\n    type Item = u64;\n    fn next(var self) -> Option<u64> {\n        if self.n == 0 {\n            return None;\n        }\n        self.n -= 1;\n        Some(self.n)\n    }\n}\n\nstruct Bytes { n: u8 }\n\nimpl It for Bytes {\n    type Item = u8;\n    fn next(var self) -> Option<u8> {\n        None\n    }\n}\n\nfn first<T, I: It<Item = T>>(it: I) -> Option<T> {\n    var i = it;\n    i.next()\n}\n\nfn first_of_two<T, I: It<Item = T>, J: It<Item = T>>(a: I, b: J) -> Option<T> {\n    var i = a;\n    i.next()\n}\n\nfn only_item<T, I: It<Item = T>>() -> i64 {\n    0\n}\n\nfn ok_compose() -> u8 {\n    compose(double, to_u8, 4)\n}\n\nfn ok_apply() -> bool {\n    apply(neg, true)\n}\n\nfn ok_apply_lit() -> i64 {\n    apply(double, 4)\n}\n\nfn ok_ret_of() -> i64 {\n    ret_of(to_u8)\n}\n\nfn ok_mut() -> i64 {\n    mut_apply(double, 3)\n}\n\nfn ok_once() -> u8 {\n    once_apply(to_u8, 3)\n}\n\nfn ok_first() -> u64 {\n    match first(Count { n: 3 }) {\n        Some(x) => x,\n        None => 0,\n    }\n}\n\nfn bad_compose_mismatch() {\n    let x = compose(double, neg, 4);\n}\n\nfn bad_apply_arg() {\n    let x = apply(double, true);\n}\n\nfn bad_first_two() {\n    let x = first_of_two(Count { n: 3 }, Bytes { n: 1 });\n}\n\nfn bad_only_item() {\n    let x = only_item();\n}\n\nfn bad_apply_not_fn() {\n    let x = apply(5, 4);\n}\n\nfn ok_value_compose() -> i64 {\n    let f = double;\n    apply(f, 3)\n}\n\nfn main() {\n    print(ok_compose(), ok_apply(), ok_apply_lit(), ok_ret_of(), ok_mut(), ok_once(), ok_first(), "\\n");\n}\n',
    'sh2c2a_into.kl': '// SH2c2a review: `x.into()` with nothing to say what it converts to, on a type\n// parameter: the help names the type a bound `U: From<T>` gives, else TYPE.\n\nfn f<T: Into<u8>, U: From<T>>(t: T) {\n    let u = t.into();\n}\n\nfn g<T: Into<u8>>(t: T) {\n    let u = t.into();\n}\n\nfn main() {}\n',
    'sh2c2a_litlist.kl': '// SH2c2a review: the literal rule\'s message lists only the candidates a\n// literal could be (all integers, or `f64` for a float literal), all of\n// them when fewer than two are.\n\ntrait Pair<A, B> {\n    fn mk(a: A) -> Self;\n}\n\nimpl Pair<i16, bool> for String {\n    fn mk(a: i16) -> String {\n        format("a")\n    }\n}\n\nimpl Pair<u8, u8> for String {\n    fn mk(a: u8) -> String {\n        format("b")\n    }\n}\n\ntrait Conv<T> {\n    fn conv(x: T) -> Self;\n}\n\nimpl Conv<f64> for u16 {\n    fn conv(x: f64) -> u16 {\n        1\n    }\n}\n\nimpl Conv<i8> for u16 {\n    fn conv(x: i8) -> u16 {\n        2\n    }\n}\n\nimpl Conv<u32> for u16 {\n    fn conv(x: u32) -> u16 {\n        3\n    }\n}\n\nfn one_numeric() {\n    let s = String.mk(5);\n}\n\nfn float_lit() {\n    let x = u16.conv(2e3);\n}\n\nfn float_dot() {\n    let x = u16.conv(2.5);\n}\n\nfn int_lit() {\n    let x = u16.conv(25);\n}\n\nfn main() {}\n',
    'sh2c2a_selfpath.kl': '// SH2c2a review: `Self.m(...)` in a trait\'s default methods and in an\n// `impl` for a built-in type, and `Trait.m` on a trait\'s own `Self`.\n\ntrait Shape {\n    fn area(self) -> i64;\n    fn unit() -> Self;\n    fn twice(self) -> i64 {\n        Self.area(self) * 2\n    }\n    fn unit_area() -> i64 {\n        let u = Self.unit();\n        Shape.area(&u)\n    }\n    fn missing() -> i64 {\n        Self.nope()\n    }\n    fn via_trait(self) -> i64 {\n        Shape.area(self) + 1\n    }\n}\n\nstruct Sq { s: i64 }\n\nimpl Shape for Sq {\n    fn area(self) -> i64 {\n        self.s * self.s\n    }\n    fn unit() -> Sq {\n        Sq { s: 1 }\n    }\n}\n\nimpl Shape for u8 {\n    fn area(self) -> i64 {\n        *self as i64\n    }\n    fn unit() -> u8 {\n        Self.MAX\n    }\n}\n\nimpl Shape for bool {\n    fn area(self) -> i64 {\n        1\n    }\n    fn unit() -> bool {\n        let x = Self.nothing();\n        true\n    }\n}\n\nfn main() {\n    let s = Sq { s: 3 };\n    print(s.twice(), s.via_trait(), "\\n");\n}\n',
    'sh2c2a_targs.kl': '// SH2c2a review: type arguments written, `f.<A>(...)`, `x.m.<A>(...)` and\n// `f.<A>` as a value, with their count and kind errors.\n\nfn id<T>(x: T) -> T {\n    x\n}\n\nfn pair<A, B>(a: A, b: B) -> A {\n    a\n}\n\nfn plain(x: i64) -> i64 {\n    x\n}\n\nstruct Box1<T> { v: T }\n\nimpl<T> Box1<T> {\n    fn get(self) -> i64 {\n        1\n    }\n    fn conv<U>(self, u: U) -> U {\n        u\n    }\n}\n\nstruct S { n: i64 }\n\nimpl S {\n    fn own<U>(self, u: U) -> U {\n        u\n    }\n    fn not_generic(self) -> i64 {\n        self.n\n    }\n}\n\ntrait Mk {\n    fn make<U>(self, u: U) -> U;\n}\n\nimpl Mk for i64 {\n    fn make<U>(self, u: U) -> U {\n        u\n    }\n}\n\nfn ok_id() -> i64 {\n    id.<i64>(4)\n}\n\nfn ok_id_u8() -> u8 {\n    id.<u8>(4)\n}\n\nfn ok_pair() -> i64 {\n    pair.<i64, bool>(1, true)\n}\n\nfn ok_method_own() -> u8 {\n    let s = S { n: 1 };\n    s.own.<u8>(3)\n}\n\nfn ok_generic_method_own() -> u16 {\n    let b = Box1 { v: 3 };\n    b.conv.<u16>(3)\n}\n\nfn ok_trait_own() -> u32 {\n    let n: i64 = 5;\n    n.make.<u32>(7)\n}\n\nfn ok_value() -> i64 {\n    let f = id.<i64>;\n    f(3)\n}\n\nfn bad_too_many() {\n    let x = id.<i64, bool>(4);\n}\n\nfn bad_too_few() {\n    let x = pair.<i64>(4, true);\n}\n\nfn bad_not_generic() {\n    let x = plain.<i64>(4);\n}\n\nfn bad_not_function() {\n    let x = nothing.<i64>(4);\n}\n\nfn bad_local() {\n    let g = 4;\n    let x = g.<i64>(4);\n}\n\nfn bad_method_not_generic() {\n    let s = S { n: 1 };\n    let x = s.not_generic.<i64>();\n}\n\nfn bad_method_count() {\n    let s = S { n: 1 };\n    let x = s.own.<i64, i64>(3);\n}\n\nfn bad_trait_own_count() {\n    let n: i64 = 5;\n    let x = n.make.<u32, u8>(7);\n}\n\nfn bad_no_method() {\n    let n: i64 = 5;\n    let x = n.nope.<u32>(7);\n}\n\nfn bad_wrong_arg() {\n    let x = id.<i64>(true);\n}\n\nfn bad_value_count() {\n    let f = id.<i64, i64>;\n}\n\nfn bad_value_type() {\n    let f = S.<i64>;\n}\n\nfn bad_value_other() {\n    let n = 3;\n    let f = n.<i64>;\n}\n\nfn bad_value_trait_method() {\n    let f = Mk.make.<i64>;\n}\n\nfn bad_value_plain() {\n    let f = plain.<i64>;\n}\n\nfn bad_type_arg_unknown() {\n    let x = id.<Nope>(3);\n}\n\nfn bad_method_type_unknown() {\n    let n: i64 = 5;\n    let x = n.make.<Nope>(7);\n}\n\nfn bad_call_other() {\n    let x = (id).<i64>(3);\n}\n\nfn main() {\n    print(ok_id(), ok_pair(), ok_value(), "\\n");\n}\n',
    'sh2c2a_targs2.kl': '// SH2c2a review: a method\'s own type arguments through a view, a box and\n// an enum, on a type\'s name, and a generic function value\'s bounds.\n\nstruct S { n: i64 }\n\nimpl S {\n    fn own<U>(self, u: U) -> U {\n        u\n    }\n    fn mine<U>(var self, u: U) -> U {\n        self.n += 1;\n        u\n    }\n}\n\nenum E { A, B(i64) }\n\nimpl E {\n    fn pick<U>(self, u: U, v: U) -> U {\n        match *self {\n            E.A => u,\n            E.B(_) => v,\n        }\n    }\n}\n\nstruct G<T> { v: T }\n\nimpl<T> G<T> {\n    fn with<U>(self, u: U) -> U {\n        u\n    }\n}\n\nfn big<T: Ord>(a: T, b: T) -> T {\n    if a > b { a } else { b }\n}\n\nfn through_view() -> u8 {\n    let s = S { n: 1 };\n    let p = &s;\n    p.own.<u8>(3)\n}\n\nfn through_box() -> u16 {\n    let b = box S { n: 2 };\n    b.own.<u16>(4)\n}\n\nfn through_var() -> u32 {\n    var s = S { n: 1 };\n    s.mine.<u32>(5)\n}\n\nfn on_enum() -> i8 {\n    let e = E.B(3);\n    e.pick.<i8>(1, 2)\n}\n\nfn on_generic_view() -> u64 {\n    let g = G { v: true };\n    let p = &g;\n    p.with.<u64>(9)\n}\n\nfn on_type_name() {\n    let s = S { n: 1 };\n    let x = S.own.<u8>(&s, 3);\n}\n\nfn bound_ok() -> i64 {\n    big.<i64>(3, 4)\n}\n\nfn bound_bad() {\n    let s = S { n: 1 };\n    let t = S { n: 2 };\n    let x = big.<S>(s, t);\n}\n\nfn bound_value_bad() {\n    let f = big.<S>;\n}\n\nfn bound_value_ok() -> i64 {\n    let f = big.<i64>;\n    f(1, 2)\n}\n\nfn wrong_count_enum() {\n    let e = E.A;\n    let x = e.pick.<i8, u8>(1, 2);\n}\n\nfn arg_mismatch() {\n    let s = S { n: 1 };\n    let x = s.own.<u8>(true);\n}\n\nfn main() {\n    print(through_view(), through_box(), through_var(), on_enum(), on_generic_view(), bound_ok(), bound_value_ok(), "\\n");\n}\n',
    'sh2c2a_tpath.kl': '// SH2c2a review: `Trait.m(...)` and its refusals, each in a function of its own.\n\ntrait Shape {\n    fn area(self) -> i64;\n    fn unit() -> Self;\n    fn scaled(self, k: i64) -> Self;\n}\n\ntrait Empty {}\n\nstruct Square { side: i64 }\n\nimpl Shape for Square {\n    fn area(self) -> i64 {\n        self.side * self.side\n    }\n    fn unit() -> Square {\n        Square { side: 1 }\n    }\n    fn scaled(self, k: i64) -> Square {\n        Square { side: self.side * k }\n    }\n}\n\nstruct Res { n: i64 }\n\nimpl Drop for Res {\n    fn drop(var self) {}\n}\n\nfn ok_method() -> i64 {\n    let s = Square { side: 3 };\n    Shape.area(&s)\n}\n\nfn ok_unit_typed() -> i64 {\n    let u: Square = Shape.unit();\n    u.side\n}\n\nfn ok_scaled() -> i64 {\n    let s = Square { side: 3 };\n    let t = Shape.scaled(&s, 2);\n    t.side\n}\n\nfn bad_no_method() {\n    let s = Square { side: 3 };\n    let n = Shape.perimetr(&s);\n}\n\nfn bad_close_name() {\n    let s = Square { side: 3 };\n    let n = Shape.aera(&s);\n}\n\nfn bad_no_methods_at_all() {\n    let s = Square { side: 3 };\n    Empty.go(&s);\n}\n\nfn bad_unit() {\n    let u = Shape.unit();\n}\n\nfn bad_unit_flexible() {\n    let u = Shape.unit();\n    let v: i64 = 0;\n}\n\nfn bad_drop() {\n    var r = Res { n: 1 };\n    Drop.drop(&r);\n}\n\nfn bad_arg_type() {\n    let n = Shape.area(5);\n}\n\nfn bad_arg_count() {\n    let s = Square { side: 3 };\n    let n = Shape.area(&s, 4);\n}\n\nfn bad_unit_wrong_type() {\n    let u: i64 = Shape.unit();\n}\n\nfn ok_generic<T: Shape>(x: T) -> i64 {\n    Shape.area(&x)\n}\n\nfn ok_generic_unit<T: Shape>() -> T {\n    Shape.unit()\n}\n\nfn ok_clone() -> i64 {\n    let s: i64 = 4;\n    let t = Clone.clone(&s);\n    t\n}\n\nfn ok_ord() -> bool {\n    let a: i64 = 4;\n    let b: i64 = 5;\n    PartialOrd.lt(&a, &b)\n}\n\nfn main() {\n    print(ok_method(), ok_unit_typed(), ok_scaled(), "\\n");\n}\n',
    'sh2c2a_tpath2.kl': '// SH2c2a review: `Fn.call`, bounds\' supertraits through `T.m(...)`, a\n// generic trait\'s method through `Trait.m(...)` with `Self` from an\n// argument, and a view struct\'s own `impl`\'s method.\n\ntrait Conv<T> {\n    fn back(self) -> T;\n}\n\nstruct Fx { bits: i32 }\n\nimpl Conv<i16> for Fx {\n    fn back(self) -> i16 {\n        self.bits as i16\n    }\n}\n\nimpl Conv<u8> for Fx {\n    fn back(self) -> u8 {\n        self.bits as u8\n    }\n}\n\nstruct One { n: i64 }\n\nimpl Conv<u16> for One {\n    fn back(self) -> u16 {\n        self.n as u16\n    }\n}\n\nfn inc(x: i64) -> i64 {\n    x + 1\n}\n\nfn fn_call() {\n    let r = Fn.call(inc, 1);\n}\n\nfn fn_mut_call() {\n    let r = FnMut.call_mut(inc, 1);\n}\n\nfn fn_once_call() {\n    let r = FnOnce.call_once(inc, 1);\n}\n\nfn fn_no_method() {\n    let r = Fn.invoke(inc, 1);\n}\n\nfn sup_eq<T: Ord>(a: T, b: T) -> bool {\n    T.eq(&a, &b)\n}\n\nfn sup_clone<T: Copy>(a: T) -> T {\n    T.clone(&a)\n}\n\nfn sup_cmp<T: Ord>(a: T, b: T) -> bool {\n    T.lt(&a, &b)\n}\n\nfn path_back_one() -> u16 {\n    let o = One { n: 4 };\n    Conv.back(&o)\n}\n\nfn path_back_two() {\n    let f = Fx { bits: 4 };\n    let b = Conv.back(&f);\n}\n\nfn path_back_typed() -> u8 {\n    let f = Fx { bits: 4 };\n    Conv.back(&f)\n}\n\nfn path_partial_eq() -> bool {\n    let a: i64 = 3;\n    PartialEq.eq(&a, &a)\n}\n\nfn path_partial_eq_mixed() {\n    let a: i64 = 3;\n    let b: u8 = 3;\n    let x = PartialEq.eq(&a, &b);\n}\n\nfn path_clone_string() -> i64 {\n    let s = format("abc");\n    let t = Clone.clone(&s);\n    t.len\n}\n\nfn path_from() -> i64 {\n    let x: u8 = 3;\n    let y: i64 = From.from(x);\n    y\n}\n\nfn path_into() -> i64 {\n    let x: u8 = 3;\n    Into.into(x)\n}\n\nfn path_into_flex() {\n    let x: u8 = 3;\n    let y = Into.into(x);\n}\n\ntrait Src {\n    fn get(self) -> i64;\n}\n\nstruct Words<\'a> { src: str, pos: i64 }\n\nimpl Src for Words {\n    fn get(self) -> i64 {\n        self.src.len - self.pos\n    }\n}\n\nfn vs_get() -> i64 {\n    let t = format("hello");\n    let w = Words { src: t[..], pos: 1 };\n    w.get()\n}\n\nfn vs_path() -> i64 {\n    let t = format("hello");\n    let w = Words { src: t[..], pos: 1 };\n    Src.get(&w)\n}\n\nfn main() {\n    print(path_back_one(), path_back_typed(), path_partial_eq(), vs_get(), vs_path(), "\\n");\n}\n',
    'sh2c2a_typath.kl': '// SH2c2a review: `T.m(...)`, `Self.m(...)`, `i64.m(...)` and the built-in\n// types\' names, each in a function of its own.\n\ntrait Unit {\n    fn unit() -> Self;\n    fn twice(self) -> i64;\n}\n\nimpl Unit for i64 {\n    fn unit() -> i64 {\n        1\n    }\n    fn twice(self) -> i64 {\n        *self * 2\n    }\n}\n\nimpl Unit for bool {\n    fn unit() -> bool {\n        true\n    }\n    fn twice(self) -> i64 {\n        2\n    }\n}\n\nimpl Unit for String {\n    fn unit() -> String {\n        format("u")\n    }\n    fn twice(self) -> i64 {\n        self.len * 2\n    }\n}\n\nimpl Unit for f64 {\n    fn unit() -> f64 {\n        1.0\n    }\n    fn twice(self) -> i64 {\n        2\n    }\n}\n\nstruct P { x: i64 }\n\nimpl Unit for P {\n    fn unit() -> P {\n        Self { x: Self.base() }\n    }\n    fn twice(self) -> i64 {\n        self.x * 2\n    }\n}\n\nimpl P {\n    fn base() -> i64 {\n        7\n    }\n    fn via_self() -> P {\n        Self.unit()\n    }\n}\n\nfn of_param<T: Unit>() -> T {\n    T.unit()\n}\n\nfn of_param_twice<T: Unit>(x: T) -> i64 {\n    T.twice(&x)\n}\n\nfn of_int() -> i64 {\n    i64.unit()\n}\n\nfn of_int_twice() -> i64 {\n    let n: i64 = 4;\n    i64.twice(&n)\n}\n\nfn of_bool() -> bool {\n    bool.unit()\n}\n\nfn of_string() -> i64 {\n    let s = String.unit();\n    s.len\n}\n\nfn of_f64() -> f64 {\n    f64.unit()\n}\n\nfn f64_bits() -> f64 {\n    f64.from_bits(0)\n}\n\nfn bad_int_none() {\n    let x = u8.unit();\n}\n\nfn bad_param_none<T: Clone>() {\n    let x = T.unit();\n}\n\nfn bad_param_unbounded<T>() {\n    let x = T.unit();\n}\n\nfn bad_bool_none() {\n    let x = bool.nothing();\n}\n\nfn bad_string_none() {\n    let x = String.nothing(1, 2);\n}\n\nfn bad_f64_none() {\n    let x = f64.nothing();\n}\n\nfn bad_i32_number() {\n    let x = i32.nothing();\n}\n\nfn bad_twice_arg() {\n    let x = i64.twice(5);\n}\n\nfn bad_twice_count() {\n    let n: i64 = 4;\n    let x = i64.twice(&n, &n);\n}\n\nfn bad_drop_on_type() {\n    let n: i64 = 4;\n    i64.drop(&n);\n}\n\nstruct R { n: i64 }\n\nimpl Drop for R {\n    fn drop(var self) {}\n}\n\ntrait Mk {\n    fn mk() -> Self;\n}\n\nimpl Mk for R {\n    fn mk() -> R {\n        R { n: 0 }\n    }\n}\n\nimpl R {\n    fn self_drop(var self) {\n        Self.drop(self);\n    }\n    fn none() {\n        let x = Self.nothing();\n    }\n}\n\nfn i64_max() -> i64 {\n    i64.max\n}\n\nfn main() {\n    let p: P = of_param();\n    print(p.x, of_int(), of_int_twice(), of_string(), "\\n");\n}\n',
    'sh2c2a_unsafe_value.kl': '// SH2c2a review: a generic `unsafe fn` given its type arguments as a value\n// (`type_args_value`: refused as a non-generic one is).\n\nunsafe fn u<T>(x: T) -> T {\n    x\n}\n\nfn take_value() -> i64 {\n    let f = u.<i64>;\n    3\n}\n\nfn main() {}\n',
}
FILES.update(SH2C2A_REVIEW)


# (The SH2c2b built review's MINOR 2.) Its probes: the mutants E (an
# operator's `i32` `Rhs` candidate), I (a qualified path's constant by
# index) and P (the J-method note on an iterator) died only on them.
SH2C2B_REVIEW = {
    'sh2c2b_admit.kl': '// SH2c2b review: plain views as a program\'s type arguments (LT2u\'s G1,\n// G4, G6: admit_own, the literal sites, admit_value), read-only and\n// writable, beside closures, nested, and through methods.\nstruct W<T> { t: T }\n\nimpl<T: Copy> W<T> {\n    fn get(self) -> T { self.t }\n    fn put(var self, t: T) { self.t = t; }\n}\n\nstruct Two<A, B> { a: A, b: B }\n\nfn id<T>(x: T) -> T { x }\n\nfn first<T: Copy>(xs: []const T) -> T { xs[0] }\n\nfn pair<A, B>(a: A, b: B) -> Two<A, B> { Two { a: a, b: b } }\n\nfn wrap<T>(x: T) -> W<T> { W { t: x } }\n\nfn store<T>(dst: *W<T>, x: T) { dst.t = x; }\n\nfn apply<T, F: Fn(T) -> i64>(x: T, f: F) -> i64 { f(x) }\n\nfn ro_view() -> i64 {\n    let x = 4;\n    let p = id(&x);\n    *p\n}\n\nfn ro_str() -> i64 {\n    let s = id("abc");\n    s.len\n}\n\nfn ro_slice() -> u8 {\n    let a: [3]u8 = [1, 2, 3];\n    let s = id(a[..]);\n    s[1]\n}\n\nfn writable_view() {\n    var x = 4;\n    let p = id(&x);\n}\n\nfn writable_slice() {\n    var a: [3]u8 = [1, 2, 3];\n    let s = id(a[..]);\n}\n\nfn nested_ids() -> i64 {\n    let x = 5;\n    *id(id(&x))\n}\n\nfn option_view() -> i64 {\n    let x = 6;\n    let o = id(Some(&x));\n    match o {\n        Some(p) => *p,\n        None => 0,\n    }\n}\n\nfn tuple_view() -> i64 {\n    let x = 7;\n    let t = id((1, &x));\n    *t.1\n}\n\nfn literal_view() -> i64 {\n    let x = 8;\n    let w = W { t: &x };\n    *w.t\n}\n\nfn literal_writable() {\n    var x = 8;\n    let w = W { t: &x };\n}\n\nfn wrap_view() -> i64 {\n    let x = 9;\n    let w = wrap(&x);\n    *w.get()\n}\n\nfn pair_views() -> i64 {\n    let x = 1;\n    let y = 2;\n    let p = pair(&x, &y);\n    *p.a + *p.b\n}\n\nfn store_view() -> i64 {\n    let x = 3;\n    let y = 4;\n    var w = W { t: &x };\n    store(&w, &y);\n    *w.t\n}\n\nfn method_view() -> i64 {\n    let x = 3;\n    let y = 4;\n    var w = W { t: &x };\n    w.put(&y);\n    *w.get()\n}\n\nfn value_ro() -> i64 {\n    let x = 4;\n    let f = id.<*const i64>;\n    *f(&x)\n}\n\nfn value_store() {\n    let f = store.<*const i64>;\n}\n\nfn beside_closure() {\n    let x = 4;\n    let y = 5;\n    let r = apply(&x, |p: *const i64| *p + y);\n}\n\nfn first_view() -> i64 {\n    let x = 4;\n    let y = 5;\n    let a = [&x, &y];\n    *first(a[..])\n}\n\nfn main() {\n    print(ro_view(), ro_str(), ro_slice(), nested_ids(), option_view(), tuple_view(), literal_view(), wrap_view(), pair_views(), store_view(), method_view(), value_ro(), first_view(), "\\n");\n}\n',
    'sh2c2b_assign_index.kl': '// SH2c2b review: `op=` through the ...Assign traits (and without them),\n// indexing the program\'s types (Index, IndexMut, the wrong index type, a\n// write through Index only), `==` and `<` with the program\'s PartialEq and\n// PartialOrd, and without them.\nuse ops.{Add, AddAssign, SubAssign, Index, IndexMut};\n\n#[derive(Clone, Copy)]\nstruct V { x: i64 }\n\nimpl Add for V {\n    type Output = V;\n    fn add(self: Self, o: V) -> V { V { x: self.x + o.x } }\n}\n\nimpl AddAssign<i64> for V {\n    fn add_assign(var self, k: i64) { self.x += k; }\n}\n\nstruct Grid { cells: [dyn]i64 }\n\nfn grid() -> Grid {\n    var c: [dyn]i64 = [];\n    c.push(1);\n    c.push(2);\n    c.push(3);\n    Grid { cells: c }\n}\n\nimpl Index<i64> for Grid {\n    type Output = i64;\n    fn index(self, i: i64) -> *const i64 { &self.cells[i] }\n}\n\nimpl IndexMut<i64> for Grid {\n    fn index_mut(var self, i: i64) -> *i64 { &self.cells[i] }\n}\n\nstruct RO { v: [4]i64 }\n\nimpl Index<u8> for RO {\n    type Output = i64;\n    fn index(self, i: u8) -> *const i64 { &self.v[i as i64] }\n}\n\nstruct Money { cents: i64 }\n\nimpl PartialEq for Money {\n    fn eq(self, o: *const Money) -> bool { self.cents == o.cents }\n}\n\nstruct Plain { n: i64 }\n\nstruct Holder<T> { t: T }\n\nimpl<T: PartialEq> PartialEq for Holder<T> {\n    fn eq(self, o: *const Holder<T>) -> bool { self.t == o.t }\n}\n\nfn add_assign_int() -> i64 {\n    var v = V { x: 1 };\n    v += 4;\n    v.x\n}\n\nfn add_assign_same() {\n    var v = V { x: 1 };\n    v += V { x: 2 };\n}\n\nfn sub_assign_none() {\n    var v = V { x: 1 };\n    v -= 3;\n}\n\nfn mul_assign_none() {\n    var v = V { x: 1 };\n    v *= v;\n}\n\nfn assign_param<T: Add<Output = T> + Copy>(a: T, b: T) {\n    var c = a;\n    c += b;\n}\n\nfn index_read() -> i64 {\n    let g = grid();\n    g[1]\n}\n\nfn index_write() -> i64 {\n    var g = grid();\n    g[0] = 7;\n    g[0] += 1;\n    g[0]\n}\n\nfn index_wrong_type() {\n    let g = grid();\n    let x = g[true];\n}\n\nfn index_ro_write() {\n    var r = RO { v: [1, 2, 3, 4] };\n    r[1 as u8] = 5;\n}\n\nfn index_ro_read() -> i64 {\n    let r = RO { v: [1, 2, 3, 4] };\n    let i: u8 = 2;\n    r[i]\n}\n\nfn index_none() {\n    let m = Money { cents: 1 };\n    let x = m[0];\n}\n\nfn eq_user() -> bool {\n    let a = Money { cents: 5 };\n    let b = Money { cents: 5 };\n    a == b && !(a != b)\n}\n\nfn eq_none() -> bool {\n    let a = Plain { n: 1 };\n    let b = Plain { n: 1 };\n    a == b\n}\n\nfn lt_none() -> bool {\n    let a = Money { cents: 5 };\n    let b = Money { cents: 6 };\n    a < b\n}\n\nfn eq_impl_bound() -> bool {\n    let a = Holder { t: Plain { n: 1 } };\n    let b = Holder { t: Plain { n: 1 } };\n    a == b\n}\n\nfn eq_impl_ok() -> bool {\n    let a = Holder { t: 3 };\n    let b = Holder { t: 3 };\n    a == b\n}\n\nfn eq_param<T>(a: T, b: T) -> bool {\n    a == b\n}\n\nfn lt_param<T: PartialEq>(a: T, b: T) -> bool {\n    a < b\n}\n\nfn main() {\n    print(add_assign_int(), index_read(), index_write(), index_ro_read(), eq_user(), eq_impl_ok(), "\\n");\n}\n',
    'sh2c2b_hints.kl': '// SH2c2b review: an integer literal as an operator\'s right operand with\n// several `Rhs` candidates (Rust\'s `i32` among them), and as its left one\n// (`literal_lhs`); a qualified path naming a trait\'s second constant.\nuse ops.{Add, Mul};\n\n#[derive(Clone, Copy)]\nstruct V { x: i64 }\n\nimpl Add<i16> for V {\n    type Output = V;\n    fn add(self: Self, o: i16) -> V { V { x: self.x + o as i64 } }\n}\n\nimpl Add<i32> for V {\n    type Output = V;\n    fn add(self: Self, o: i32) -> V { V { x: self.x + o as i64 * 10 } }\n}\n\nimpl Add<u8> for V {\n    type Output = V;\n    fn add(self: Self, o: u8) -> V { V { x: self.x + o as i64 * 100 } }\n}\n\nimpl Mul<V> for i32 {\n    type Output = i64;\n    fn mul(self: Self, o: V) -> i64 { self as i64 * o.x }\n}\n\nimpl Mul<V> for i16 {\n    type Output = i64;\n    fn mul(self: Self, o: V) -> i64 { self as i64 * o.x * 2 }\n}\n\ntrait Limits {\n    let LO: i64;\n    let HI: i64;\n    let MID: i64 = 50;\n}\n\nstruct Pct { p: i64 }\n\nimpl Limits for Pct {\n    let LO: i64 = 0;\n    let HI: i64 = 100;\n}\n\nfn rhs_lit_i32() -> i64 {\n    let v = V { x: 1 };\n    (v + 5).x\n}\n\nfn rhs_lit_typed() -> i64 {\n    let v = V { x: 1 };\n    let k: u8 = 5;\n    (v + k).x\n}\n\nfn lhs_lit() -> i64 {\n    let v = V { x: 3 };\n    2 * v\n}\n\nfn second_const() -> i64 {\n    <Pct as Limits>.HI\n}\n\nfn third_const() -> i64 {\n    <Pct as Limits>.MID\n}\n\nfn param_consts<T: Limits>() -> i64 {\n    T.HI - T.LO + <T as Limits>.HI\n}\n\nfn main() {\n    print(rhs_lit_i32(), rhs_lit_typed(), lhs_lit(), second_const(), third_const(), param_consts.<Pct>(), "\\n");\n}\n',
    'sh2c2b_libview.kl': '// SH2c2b review: klc\'s library templates given plain views: `cmp.max` of two\n// views (outside LT2\'s audited set: U\'s refusal), and `Option`\'s methods.\nuse cmp;\n\nfn lib_max_views() {\n    let a = 3;\n    let b = 4;\n    let m = cmp.max(&a, &b);\n}\n\nfn lib_max_strs() {\n    let m = cmp.max("a", "b");\n}\n\nfn lib_max_ok() -> i64 {\n    cmp.max(3, 4)\n}\n\nfn opt_view() -> i64 {\n    let a = 3;\n    let o = Some(&a);\n    *o.unwrap()\n}\n\nfn main() {\n    print(lib_max_ok(), opt_view(), "\\n");\n}\n',
    'sh2c2b_misc.kl': '// SH2c2b review: `?`\'s From with generic error types, a missing method on\n// an iterator, conversions by the rules (`into`), and a `[dyn]`\'s methods\n// through lib/slice.kl\'s helpers.\nenum Fail { Small(i64), Big }\n\nimpl From<i64> for Fail {\n    fn from(n: i64) -> Fail { Fail.Small(n) }\n}\n\nstruct Count { n: i64 }\n\nimpl Iterator for Count {\n    type Item = i64;\n    fn next(var self) -> Option<i64> {\n        if self.n == 0 { return None; }\n        self.n -= 1;\n        Some(self.n)\n    }\n}\n\nfn q_generic<E>(x: Result<i64, E>) -> Result<i64, Fail> {\n    let v = x?;\n    Ok(v)\n}\n\nfn q_generic_ok<E>(x: Result<i64, E>) -> Result<i64, Fail> where Fail: From<E> {\n    let v = x?;\n    Ok(v)\n}\n\nfn q_widen(x: Result<i64, i32>) -> Result<i64, i64> {\n    let v = x?;\n    Ok(v)\n}\n\nfn iter_missing() {\n    var c = Count { n: 3 };\n    let s = c.summ();\n}\n\nfn iter_missing_j() {\n    var c = Count { n: 3 };\n    let s = c.chunks(2);\n}\n\nfn iter_try_fold() {\n    var c = Count { n: 3 };\n    let s = c.try_fold(0, 1);\n}\n\nfn into_rule() -> i64 {\n    let a: i32 = 4;\n    let b: i64 = a.into();\n    b\n}\n\nfn into_narrow() {\n    let a: i64 = 4;\n    let b: i32 = a.into();\n}\n\nfn into_user() -> i64 {\n    let f: Fail = 3.into();\n    match f {\n        Fail.Small(n) => n,\n        Fail.Big => 0,\n    }\n}\n\nfn dyn_methods() -> i64 {\n    var v: [dyn]i64 = [];\n    v.push(1);\n    v.push(2);\n    v.push(3);\n    v.insert(0, 9);\n    let r = v.remove(1);\n    let s = v.swap_remove(0);\n    v.truncate(1);\n    let a: [2]i64 = [4, 5];\n    v.extend_from_slice(a[..]);\n    let p = v.pop();\n    v.clear();\n    r + s + p.unwrap_or(0)\n}\n\nfn dyn_str() -> i64 {\n    var v: [dyn]str = [];\n    v.push("a");\n    v.insert(0, "b");\n    let r = v.remove(0);\n    r.len\n}\n\nfn dyn_bad() {\n    var v: [dyn]i64 = [];\n    v.insert(true, 3);\n    let x: bool = v.pop();\n}\n\nfn main() {\n    print(into_rule(), into_user(), dyn_methods(), dyn_str(), "\\n");\n}\n',
    'sh2c2b_ops.kl': '// SH2c2b review: operators on the program\'s types (user_ops.rs): a\n// different right-hand type, a missing impl, a literal on the left, unary\n// operators, a type parameter with and without the bound, and the\n// mismatched-types form.\nuse ops.{Add, Sub, Mul, Neg, Not};\n\n#[derive(Clone, Copy)]\nstruct V { x: i64 }\n\n#[derive(Clone, Copy)]\nstruct K { k: i64 }\n\nimpl Add for V {\n    type Output = V;\n    fn add(self: Self, o: V) -> V { V { x: self.x + o.x } }\n}\n\nimpl Add<i64> for V {\n    type Output = V;\n    fn add(self: Self, o: i64) -> V { V { x: self.x + o } }\n}\n\nimpl Mul<K> for V {\n    type Output = i64;\n    fn mul(self: Self, o: K) -> i64 { self.x * o.k }\n}\n\nimpl Neg for V {\n    type Output = V;\n    fn neg(self: Self) -> V { V { x: 0 - self.x } }\n}\n\nfn add_same() -> i64 {\n    let a = V { x: 1 };\n    let b = a + a;\n    b.x\n}\n\nfn add_int() -> i64 {\n    let a = V { x: 1 };\n    (a + 5).x\n}\n\nfn mul_other() -> i64 {\n    let a = V { x: 2 };\n    a * K { k: 3 }\n}\n\nfn sub_missing() {\n    let a = V { x: 1 };\n    let b = a - a;\n}\n\nfn add_wrong_rhs() {\n    let a = V { x: 1 };\n    let b = a + true;\n}\n\nfn lit_left() {\n    let a = V { x: 1 };\n    let b = 5 + a;\n}\n\nfn neg_ok() -> i64 {\n    let a = V { x: 4 };\n    (-a).x\n}\n\nfn not_missing() {\n    let a = V { x: 4 };\n    let b = !a;\n}\n\nfn neg_missing() {\n    let k = K { k: 1 };\n    let b = -k;\n}\n\nfn param_no_bound<T>(a: T, b: T) {\n    let c = a + b;\n}\n\nfn param_some_bound<T: Copy>(a: T, b: T) {\n    let c = a * b;\n}\n\nfn param_bound<T: Add<Output = T> + Copy>(a: T, b: T) -> T {\n    a + b\n}\n\nfn param_neg<T: Copy>(a: T) {\n    let c = -a;\n}\n\nfn param_not<T>(a: T) {\n    let c = !a;\n}\n\nfn param_bound_ok() -> i64 {\n    param_bound(V { x: 1 }, V { x: 2 }).x\n}\n\nfn struct_mix() {\n    let a = V { x: 1 };\n    let k = K { k: 1 };\n    let c = k + a;\n}\n\nfn main() {\n    print(add_same(), add_int(), mul_other(), neg_ok(), param_bound_ok(), "\\n");\n}\n',
    'sh2c2b_paths.kl': '// SH2c2b review: qualified paths (`<T as Trait>.NAME`, `<T as Trait<A>>.f(..)`),\n// a method two traits give a type (`ambiguous`), `?`\'s `From` conversion,\n// a missing method\'s message (`method_names`), inherent and trait constants\n// (through a type, a type parameter and `Self`), and trait functions as values.\ntrait Zero {\n    let ZERO: Self;\n    fn zero() -> Self;\n    fn name(self) -> i64;\n}\n\ntrait Empty {\n    fn zero() -> Self;\n    fn name(self) -> i64;\n}\n\ntrait Conv<T> {\n    fn conv(x: T) -> Self;\n}\n\n#[derive(Clone, Copy)]\nstruct Sq { n: i64 }\n\nimpl Sq {\n    let UNIT: Sq = Sq { n: 1 };\n    let SIDES: i64 = 4;\n    fn area(self) -> i64 { self.n * self.n }\n}\n\nimpl Zero for Sq {\n    let ZERO: Sq = Sq { n: 0 };\n    fn zero() -> Sq { Sq { n: 0 } }\n    fn name(self) -> i64 { 1 }\n}\n\nimpl Empty for Sq {\n    fn zero() -> Sq { Sq { n: 9 } }\n    fn name(self) -> i64 { 2 }\n}\n\nimpl Zero for i64 {\n    let ZERO: i64 = 0;\n    fn zero() -> i64 { 0 }\n    fn name(self) -> i64 { 3 }\n}\n\nimpl Conv<i16> for Sq {\n    fn conv(x: i16) -> Sq { Sq { n: x as i64 } }\n}\n\nimpl Conv<u8> for Sq {\n    fn conv(x: u8) -> Sq { Sq { n: x as i64 * 2 } }\n}\n\nenum Fail { Small(i64), Big }\n\nimpl From<i64> for Fail {\n    fn from(n: i64) -> Fail { Fail.Small(n) }\n}\n\nfn q_const() -> i64 {\n    <Sq as Zero>.ZERO.n\n}\n\nfn q_const_int() -> i64 {\n    <i64 as Zero>.ZERO\n}\n\nfn q_call() -> i64 {\n    <Sq as Empty>.zero().n\n}\n\nfn q_call_generic() -> i64 {\n    let x: u8 = 3;\n    <Sq as Conv<u8>>.conv(x).n\n}\n\nfn q_call_generic_lit() -> i64 {\n    <Sq as Conv<i16>>.conv(5).n\n}\n\nfn q_not_impl() {\n    let s = <bool as Zero>.zero();\n}\n\nfn q_no_such() {\n    let s = <Sq as Zero>.one();\n}\n\nfn q_param<T: Zero>() -> T {\n    <T as Zero>.ZERO\n}\n\nfn ambig_path() {\n    let a = Sq.zero();\n}\n\nfn ambig_method() {\n    let s = Sq { n: 2 };\n    let a = s.name();\n}\n\nfn ambig_value() {\n    let f = Sq.name;\n}\n\nfn try_from(x: Result<i64, i64>) -> Result<i64, Fail> {\n    let v = x?;\n    Ok(v + 1)\n}\n\nfn try_from_none(x: Result<i64, bool>) -> Result<i64, Fail> {\n    let v = x?;\n    Ok(v)\n}\n\nfn no_method() {\n    let s = Sq { n: 2 };\n    let a = s.aera();\n}\n\nfn no_method_far() {\n    let s = Sq { n: 2 };\n    let a = s.xyzzy();\n}\n\nfn inherent() -> i64 {\n    Sq.UNIT.n + Sq.SIDES\n}\n\nfn inherent_missing() {\n    let x = Sq.CORNERS;\n}\n\nfn trait_const_param<T: Zero>() -> T {\n    T.ZERO\n}\n\nfn trait_const_type() -> i64 {\n    i64.ZERO\n}\n\nfn trait_fn_value() -> i64 {\n    let f: fn() -> Sq = <Sq as Zero>.zero;\n    f().n\n}\n\nfn trait_fn_value_param<T: Zero>() -> T {\n    let f = T.zero;\n    f()\n}\n\nfn main() {\n    print(q_const(), q_const_int(), q_call(), q_call_generic(), q_call_generic_lit(), inherent(), trait_const_type(), trait_fn_value(), "\\n");\n}\n',
    'sh2c2b_where.kl': '// SH2c2b review: a function\'s own `where` (on its parameters and on other\n// types), its unmet forms at a call (`where_unmet`), a generic trait\'s bound\n// unmet at a call (`inst_unmet`), a type parameter\'s missing bound at a\n// method call (`require`) and an `impl`\'s unmet bound (`impl_param_arg`).\ntrait Conv<T> {\n    fn conv(self) -> T;\n}\n\ntrait Show {\n    fn show(self) -> i64;\n}\n\nstruct W<T> { t: T }\n\nstruct NoShow { n: i64 }\n\nimpl Conv<i64> for i32 {\n    fn conv(self) -> i64 { *self as i64 }\n}\n\nimpl Show for i64 {\n    fn show(self) -> i64 { *self }\n}\n\nimpl<T: Show> Show for W<T> {\n    fn show(self) -> i64 { self.t.show() + 1 }\n}\n\nfn own_where<T>(x: T) -> i64 where T: Show {\n    x.show()\n}\n\nfn other_where<T>(x: W<T>) -> i64 where W<T>: Show {\n    x.show()\n}\n\nfn conv_bound<T: Conv<i64>>(x: T) -> i64 {\n    x.conv()\n}\n\nfn call_own_where() -> i64 {\n    own_where(5)\n}\n\nfn call_own_where_bad() {\n    let n = NoShow { n: 1 };\n    let r = own_where(n);\n}\n\nfn call_other_where() -> i64 {\n    other_where(W { t: 4 })\n}\n\nfn call_other_where_bad() {\n    let r = other_where(W { t: NoShow { n: 1 } });\n}\n\nfn call_conv_bad() {\n    let x: u8 = 3;\n    let r = conv_bound(x);\n}\n\nfn call_conv_ok() -> i64 {\n    let x: i32 = 3;\n    conv_bound(x)\n}\n\nfn missing_bound<T>(x: T) {\n    let r = x.show();\n}\n\nfn impl_unmet() {\n    let w = W { t: NoShow { n: 2 } };\n    let r = w.show();\n}\n\nfn impl_unmet_nested() {\n    let w = W { t: W { t: NoShow { n: 2 } } };\n    let r = w.show();\n}\n\nfn wrong_where_bound<T: Copy>(x: T) where T: Conv<u8> {\n    let y: u8 = x.conv();\n}\n\nfn main() {\n    print(call_own_where(), call_other_where(), call_conv_ok(), "\\n");\n}\n',
}
FILES.update(SH2C2B_REVIEW)


def chain(kind, n):
    """A chain `n` links long (the parser's height limit is 16,384): `a + a
    + ...`, `a as i64 as i64 ...`, `s.f().f()...` (the SH2c2a built review's
    MAJOR 1: the checker's frames on 64 MB)."""
    if kind == 'add':
        return 'fn main() {\n    let a: i64 = 1;\n    let x = ' + ' + '.join(['a'] * n) + ';\n    print(x);\n}\n'
    if kind == 'as':
        return 'fn main() {\n    let a: i64 = 1;\n    let x = a' + ' as i64' * (n - 1) + ';\n    print(x);\n}\n'
    if kind == 'call':
        return ('struct S {\n    v: i64,\n}\n\nimpl S {\n    fn f(self) -> S {\n        S { v: self.v + 1 }\n    }\n}\n\n'
                'fn main() {\n    let s = S { v: 0 };\n    let x = s' + '.f()' * (n - 1) + ';\n    print(x.v);\n}\n')
    raise ValueError(kind)


for _k in ('add', 'as', 'call'):
    FILES[f'chain_{_k}_16384.kl'] = chain(_k, 16384)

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
    # (KF1 cleared huge*.kl and nest_pattern_25000.kl; KF2, merged at main
    # 22c80ac, deep30000.kl and m12000.kl, and klc's crashes on them: a
    # bare `=> match` arm is a nesting level, and chains have a height
    # limit, 16,384.) cm12000.kl and cm8000.kl, the SH3d1 review's probes,
    # are method chains under that limit: klc and klk parse and check them
    # alike (the hir form is equal), but klk's `dump-ast` printer recurses
    # once per call of the chain and overflows klk's 64 MB stack (SIGSEGV),
    # where klc's prints them (§1h item 21's family).
    ('ast', 'cm12000.kl'): "klk's AST printer: 64 MB doesn't take a 12,000-long method chain (klk parses and checks it: the hir form is equal), klc's does",
    ('ast', 'cm8000.kl'): "klk's AST printer: 64 MB doesn't take an 8,000-long method chain (klk parses and checks it: the hir form is equal), klc's does",
    # The SH2c2a built review's MAJOR 1 (SH2c2a-fix-1): chains at the
    # parser's height limit, which klk's checker takes on 64 MB (the hir
    # form is equal); klk's printers of the AST forms recurse per link, as
    # for cm12000.kl.
}
for _k, _what in (('add', "16,384-term `+` chain"), ('as', "16,384-long `as` chain"), ('call', "16,384-long method chain")):
    for _form in ('ast', 'modules', 'merged'):
        KNOWN[(_form, f'chain_{_k}_16384.kl')] = (f"klk's AST printer: 64 MB doesn't take a {_what} (klk parses and checks it: "
                                                  "the hir form is equal), klc's does")
