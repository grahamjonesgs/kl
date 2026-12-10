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
}
