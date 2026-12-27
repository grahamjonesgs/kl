# Kl: open items, history

This is OPEN_ITEMS.md as it stood on 2026-12-23 (main 6acf13a3), verbatim, under its own headings
and in its own order: what was chosen, what was done, and the text of the items then open. What is
still open is in [OPEN_ITEMS.md](OPEN_ITEMS.md); only entries closed since are added, at the end. Elsewhere in the
repository (the plans' older text, comments, tests), a reference to OPEN_ITEMS by section number or
heading ("OPEN_ITEMS §1h item 24", "OPEN_ITEMS KF19") means this file. Below, "open", "pending"
and "for Graham" say how things stood when the entry was written.

---

# Kl: open items

Everything not yet done in Kl: the language, its libraries, its tooling, and
checks still to run. The plan and the history of what is done are in
KL_LANGUAGE_PLAN.md; the user's view of the current limits is the guide's
chapter 18, "Known limitations". Update this file as items start and finish.

Status words: **chosen** (agreed, not started), **in progress**, **done**
(with the commit), **open** (not chosen yet), **won't do**.

**Since h2 (SELF_HOSTING_PLAN §85) klk is the only klc**: the Rust klc (src/*.rs) was retired. The
git tag seed-1 names f921a91, the commit seed 1 was built from (its src/ is the Rust klc); the
Rust klc's last state is h2's parent on main, 2a5f6ba. The merge gate is `klk/tools/gates.sh` with build/klc
(klk/tools/README.md), in place of the comparisons with the Rust klc (cmp.py, the oracle, sh5.py,
stages.py's and sh6.py's two-compiler forms) and of `cargo test` of the Rust package that the
records below name. Items that were open in the Rust klc alone are closed by its retirement; the
`src/*.rs` paths below are the Rust klc's, at the tag.

## 1. Chosen: the next milestones (Graham, 2026-11-23)

Graham chose items 1–4 of the 2026-11-23 review of gaps: "Let's do all of
1,2,3 and 4. Big project but will really improve the language and support."
They are split into six milestones, in this order because of what each
needs from the ones before:

| # | Milestone | Needs | Status |
|---|---|---|---|
| F | C interop: `extern fn`, `export fn`, C strings, C files in the build | – | **done** 2026-11-23 (d8b4db6, 7eaede8, 633f0ae, 5716d5d, 6853dc8; review fixes 99bd9cf and F6; plan §12); merged d02e97a. Board: Linux 274/274 normal and checked, the board's klc 24/24, /usr/bin/klc updated |
| R | Methods: `impl` blocks, `p.len()` | – | **done** 2026-11-23 (e85e03e, 0822455, c56960d, 6f60a18, 1b4a5db, 1448344, 3977926; review fixes R8 714a829, R9; plan §13); merged f98de77. Board: Linux 294/294 normal and checked, the board's klc 26/26, /usr/bin/klc updated |
| O | `Option` and `Result`, the `?` operator | R (their methods) | **done** 2026-11-23 (a3f2dea, e944bff, 5887e99, 78443b4, 4e33326, 942505d; review fixes O8 60a809d, O9; plan §14); merged 24c3747. Board: Linux 316/316 normal and checked, the board's klc 30/30, /usr/bin/klc updated |
| S | The `os` module: arguments, exit status, stdin, files, environment | F, O | **done** 2026-11-23 (a159efa, afe9d1a, fe461bd, 42d2e18, fd14e42; review fixes S7 2ccbfdc, S8 62c64e4, S9; plan §15); merged 5600ba1. Board: Linux 366/366 normal and checked, the board's klc 39/39, /usr/bin/klc updated |
| P | Printing any value, `format`, `assert`, `assert_eq`, `klc test` | R, O | **done** 2026-11-23 (0e994cd, f3e3094, 4dc4736, 7cb7fa6, 3a4de42, 1336552; review fixes P7 a9af68a, P8 fd4a62e, P9 b644d3f; plan §16); merged b644d3f. Board: Linux 416/416 normal and checked, the board's klc 48/48, /usr/bin/klc updated |
| Z | `klc fmt`, and formatting in VS Code | all the syntax above | **done** 2026-11-24 (850f78a, b00fab5, 778830b, Z-reformat 9ed2e22, a79373b, 9010846; plan §17); merged 0b72832. Board: Linux 416/416 normal and checked, the board's klc 52/52 (with `fmt`), /usr/bin/klc updated |
| L | Tooling after Z: language-server rename, signature help, quick fixes | T, Z | **done** 2026-11-24 on branch lsp-tools (91985bb, f800885, 6dc283a, 07a4371, b538109, 9dd1fe4, c2b26e7; review fixes L7 d132cab, L8 b6bf96c, L9 a483282, L10 be80d1b, L11 f4fdc71; plan §18); merged f4fdc71. Board: Linux 416/416 normal and checked, the board's klc 52/52, /usr/bin/klc updated |
| G | Then `klc doc` | L | **done** 2026-11-24 (G1–G12, plan §19); merged 23b51b2. Board: Linux 416/416 normal and checked, the board's klc 55/55, /usr/bin/klc updated |

Graham (2026-11-23, before an unattended night): if a review finding needs
a design choice, decide it, pick the safest reasonable option, and record it
here as "decided by Claude, for Graham to review". (Graham approved all
of the overnight decisions on 2026-11-24.) Stop only for the board's
flash, other repositories, or a board failure that can't be explained.
After Z, go on to tooling: language-server rename, signature help and quick
fixes, then `klc doc`, by the same route. Stop after those.

Graham (2026-11-23): go through all six without waiting for him, board
tests and merges included, with a short report after each merge; stop only
for a failure or a review finding that needs his call.

Each milestone follows the usual route: an Opus agent builds it, an
independent Opus reviewer attacks it, the findings are fixed with
regression tests, then `cargo test`, the board (Linux normal and checked,
bare metal), the guide's chapters, the editors' grammars and the language
server.

The designs below are proposals, refined as each milestone is built. Graham
settled the three syntax questions on 2026-11-23 (marked **Decided**).

### F: C interop

Why: the C runtime, picolibc, libc on the board's Linux and any C Graham has
written can't be called from Kl today, so every missing library function
needs Kl code or a compiler change.

- `extern fn strlen(s: *const u8) -> u64;` declares a C function; calls to
  it are `unsafe` (the compiler can't check what C does with pointers).
- `export fn kl_tick(n: i64) -> i64 { ... }` gives a Kl function a plain C
  symbol, so C can call it.
- C types: Kl's integer types, `bool`, `*T` and `*const T` map directly;
  structs passed to C get C layout (Kl's layout already is LLVM's natural
  layout; the milestone makes that a guarantee and tests it against clang).
- C strings: `str` isn't NUL-terminated, so the library gets `c.string(s)`
  (an owned, terminated copy) and `c.str(p)` (a view of a C string).
- The build: `klc build main.kl helpers.c` compiles and links C files with
  the target's clang; `-l NAME` links a library.
- Not in F: varargs (`printf`), callbacks with C calling conventions beyond
  plain `fn` values, C unions, bitfields.

**Done** (2026-11-23, KL_LANGUAGE_PLAN.md §12, the guide's chapter 13):
F1 d8b4db6 and 7eaede8 (the language, the C ABI of x86_64 and KlaussCPU, C files and
`-l`, lib/c.kl with `c.string`, `c.ptr`, `c.str`, `c.malloc`, `c.free`,
raw pointer slices `p[a..b]` and casts, the checked-build rule), F2
633f0ae (lldb across C, the language server, editors, `kl.buildArgs`), F3
5716d5d (the docs). An independent review's fixes: F5 99bd9cf (`unsafe fn`,
and `c.str` made one, with the safe `c.str_in`; handlers through C; four
smaller) and F6 (docs). `cargo test` 2649/2649, debug and release. Still to do: the board run (tests/board.sh and
tests/board-native.sh include the C programs).

### R: methods

Why: every Rust-like language has them; today it's `point_len(p)`.

```
impl Point {
    fn new(x: i32, y: i32) -> Point { Point { x: x, y: y } }   // Point.new(1, 2)
    fn len(self) -> i32 { abs(self.x) + abs(self.y) }        // p.len()
    fn move_by(var self, dx: i32) { self.x += dx; }          // p.move_by(3)
}
```

- **Decided** (Graham, 2026-11-23): the receiver syntax. `self` is a read-only view
  (`*const Self`), `var self` a writable one (`*Self`), `self: Self` takes
  the value (a move for owners). Calls borrow automatically: `p.move_by(3)`
  takes `&p`, and needs `p` to be a `var`.
- Methods on structs and enums of the program and its modules; `impl` in the
  same module as the type. No methods on built-in types (`str`, `[dyn]T`)
  in R.
- `pub` on a method exports it; `Self` names the type inside `impl`.
- The language server: completion after `p.` lists fields and methods;
  hover and go-to-definition work on method calls.
- No traits, no generics: one `impl` per type, no interfaces.

**Done** (2026-11-23, KL_LANGUAGE_PLAN.md §13, the guide's chapter 8): R1
e85e03e (the language: `impl`, receivers, method calls, `Self`, symbols,
debug names, the language server), R2 0822455 (tests; a pub method can't
show a private type), R3 c56960d (editors), R4 6f60a18 (methods on
`random.Rng` and `text.Split`; only the methods a program uses are
lowered), R5 1b4a5db (docs: the guide's chapter 8, later chapters
renumbered), R6 1448344 (the plan, this file, tests/board-native.sh), R7
3977926 (`self` can name no local). An independent review's fixes, R8 714a829 (and R9, docs):
`var self` only on places (a register field's write was lost), the
temporary receiver named so in messages, raw `self: Self` receivers as
`*r`, `self`/`Self` reserved everywhere, `*box T` receivers, owning
`if`/`match` receivers refused, the language server on `self` and
`Self.`, five regression tests for mutants, `Rng.seed` and `Split.new`;
the possible clash of shown names documented. Several
`impl` blocks per type are allowed (the brief for R said so; "one `impl`
per type" above meant one set of methods, no interfaces). `cargo test`
2824/2824, debug and release; editors/vscode-test 71/71. Still to do: the
board run (tests/board.sh and tests/board-native.sh include the method
programs), the merge.

### O: `Option` and `Result`

Why: the guide twice works around their absence (`-1` for "none yet", and
`wait`'s `else` branch); errors are ad hoc enums.

- **Decided** (Graham, 2026-11-23): the spelling, as Rust. Built-in generic enums
  `Option<T>` (`Some(x)`, `None`) and `Result<T, E>` (`Ok(x)`, `Err(e)`),
  with the variant names usable bare. Built in like `[dyn]T`: no
  user-defined generics.
- `?` returns early: on `None` from a function returning `Option`, on
  `Err(e)` from one returning `Result<_, E>` (the same `E`).
- `let Some(x) = f() else { return; };` (let-else), and `match` as today.
- Methods (from R): `is_some`, `is_none`, `unwrap` (panics with a message),
  `unwrap_or`, `is_ok`, `is_err`.
- Ownership: an `Option` of an owner is an owner; `match` and `?` move out
  of it.
- Uses in the libraries (**Decided**, Graham 2026-11-23: replace the old
  forms, no second API): `text.parse_int` returns `Result<i64, ParseError>`;
  `uart.try_getc` returns `Option<u8>`; `wait change ... within T ms`
  without `else` could give an `Option` (to decide in O).

**Done** (2026-11-23, KL_LANGUAGE_PLAN.md §14, the guide's new chapter 9):
O1 a3f2dea (the language: the types, the bare variants typed by their
context, `?`, `if let`, `while let`, let-else, the methods, an `Option` of
a view as a view in the borrow checker, C refusing them, the language
server), O2 e944bff (the libraries: `text.parse_int` gives `Result<i64,
text.ParseError>`, `find`/`find_char` `Option<i64>`, the split
`Option<str>`, `uart.try_getc` `Option<u8>`; their users; six IR sums
re-blessed), O3 5887e99 (tests on every target, lldb and the language
server; fixes they found: `clone` of an `Option` of a view, a str through
a function value's `Option<str>` parameter, the server's enum table, a
`None` global, `wait change`'s `else` in a let-else), O4 78443b4 (editors),
O5 4e33326 (docs: the new chapter 9, chapters 10 to 17 renumbered), O6
942505d (a fail test). **Decided**
(Graham, in the brief): `wait change ... within T ms` without `else`
gives an `Option`. `cargo test` 3044/3044 after the review fixes, debug and release; editors/vscode-test 71/71. An
independent review (2026-11-23) found no blocker or major issue; its
minor findings and nits are fixed in O8 (60a809d) with regression tests, and
examples/reaction.kl's best time is an `Option` (plan §14, "Review").
Still to do: the board run (tests/board.sh and
tests/board-native.sh include the new programs), the merge.

### S: the `os` module (Linux targets)

Why: under Linux a Kl program has no arguments, no exit status, no stdin
and no files, only `print`.

- `os.args() -> []const str` (static strings), `os.exit(code)`,
  `os.getenv(name) -> Option<str>`.
- stdin: `os.read_line(&line) -> bool` (false at end of input); stderr:
  `os.eprint(...)`.
- Files: `os.open(path) -> Result<File, os.Error>`, `os.create(path)`,
  `f.read(buf) -> Result<u64, os.Error>`, `f.write(bytes)`,
  `f.read_line(&line)`, `f.close()`; `os.read_file(path) -> Result<String,
  os.Error>` for the simple case. `os.Error` carries errno and prints its
  message.
- Written in Kl over libc through F's `extern fn`. Bare metal: `use os;` is
  an error naming the target (`uart` is the bare-metal I/O).
- **A unit type** (Graham, after O's review, 2026-11-23): `Result<(), E>`
  can't be written yet (Kl has no `()` type syntax), and `f.close()` and
  `f.write(bytes)` want it; S adds a unit type so they can return
  `Result<(), os.Error>`.

**Done** (2026-11-23, KL_LANGUAGE_PLAN.md §15, the guide's new chapter
11): S1 a159efa (the unit type `()`, the same as a function's "nothing",
never stored or passed; `Ok(())`; `-> !` for functions that never
return, C's `noreturn` too), S2 afe9d1a (lib/os.kl over libc with a few
`kl_os_` runtime functions; `use os;` refused on bare metal; `os.eprint`
a built-in of the module; os.File an owner that `close` takes, `clone`
refused, open files in `--leak-check`; `fn main() -> Result<(), E>`; str
as `[]const u8` and `b as str`; `klc run FILE -- ARGS`), S3 fe461bd (tests;
the suite's `// args:`, `// env:`, `// stdin:`, `// merged:`), S4
42d2e18 (tests/board.sh and board-native.sh with arguments, environment,
stdin and scratch directories; the language server; VS Code 0.2.9), S5 fd14e42
(docs: the guide's chapter 11, chapters 12 to 18 renumbered). `cargo
test` 3337/3337, debug and release; editors/vscode-test 71/71. An
independent review's fixes (plan §15, "Review"): S7 2ccbfdc (blocker:
`bytes as str` kept no loan), S8 62c64e4 (the empty os.File is a closed
one; NUL in paths; `os.exit`'s range; a trap after an extern `-> !`;
eight smaller; tests for the surviving mutants), S9 (docs). Still to
do: the board run (tests/board.sh and board-native.sh have
the new programs; check.sh runs them with their arguments and input),
the merge.

### P: printing, `assert`, `klc test`

- `print` takes any value: structs as `Point { x: 1, y: 2 }`, arrays and
  slices as `[1, 2, 3]`, enums as `Some(3)` or `Outcome.TooSoon`.
  **Decided** (Graham, 2026-11-23): strings are quoted inside composites,
  as Rust's `{:?}` does (`Person { name: "Ann" }`, `["a", "b c"]`); a
  top-level string prints as it is. `format(...)` takes the same arguments and
  returns a String. No format strings: `fmt` keeps widths and bases.
- `assert(cond)` and `assert_eq(a, b)` panic with the source line and, for
  `assert_eq`, both values.
- **Decided** (Graham, 2026-11-23): the test syntax. `test fn parse_negative() { ... }`
  in any module. `klc test FILE.kl` builds a test program and runs each test
  in its own process (x86 and the board's Linux) or emulator run (bare
  metal), and prints `ok`/`FAIL` per test with a summary and exit status.
  `--filter NAME` runs some.
- VS Code: "Kl: Run tests", with failures in the Problems view.

**Done** (2026-11-23, KL_LANGUAGE_PLAN.md §16, the guide's new chapter 12
"Testing your code"; branch `print`): P1 0e994cd (the language and klc:
printing any value through a function generated per type, writing to a
sink that never allocates or to a String; `format`; `append` of any value;
`assert`, `assert_eq`, `assert_ne`; `unwrap`/`expect` print the error;
main prints any error; `test fn`; `klc test`), P2 f3e3094 (tests; the
libraries' own tests), P3 4dc4736 (the language server, `--exact`, the
grammars, VS Code 0.3.0 "Kl: Run tests" with "Run test" code lenses and
the `$kl-test` problem matcher), P4 7cb7fa6 (tests/board-native.sh runs
`klc test` on the board), P5 3a4de42 (docs: chapter 12, chapters 12 to 18
renumbered 13 to 19, chapters 1 and 5 on printing, the reference, README),
P6 (the plan, this file). `cargo test` 3601/3601, debug and release,
editors/vscode-test 81/81. The IR of the seven programs that use `unwrap`,
`expect` or `unwrap_err` on a `Result` changed (re-blessed after checking);
every other earlier program's is unchanged. Still to do: an independent
review, the board run (tests/board.sh and the new kl-native.tar.gz's
check.sh), the merge.

**Review** (2026-11-23, plan §16 "Review"): an independent Opus agent
found a blocker (raw and view types shared a printing function: safe code
could print freed memory), three majors (`assert_eq` read its left side
after the right; a test that exited early, or any bare-metal test that
halted, passed; leaks never failed a test) and minors; fixed in P7 (a9af68a) with
regression tests (docs P8); `cargo test` 3740/3740 after them, debug
and release, editors/vscode-test 81/81. Decided by Claude (the coordinator's calls),
approved by Graham on 2026-11-24:
- A test passes only if it reaches its end: the test program writes a
  marker line after it returns, which `klc test` requires (an early
  `os.exit(0)` fails: "the test exited before finishing").
- With `--leak-check` or `--checked`, a test that leaks fails, with the
  leak report's line as its message.
- An `os.Error` prints as its message (top of a `print`, `format`,
  `expect`/`unwrap` panics, main's error, a test's `Err`), and inside
  another value as `os.Error("No such file or directory")`.
- A `--filter` that matches no test exits with 1; `klc test`'s tests run
  in process groups that are killed when each ends.

Decided by Claude, approved by Graham on 2026-11-24 (the reasons are in plan §16,
"Decisions the brief left open"):
- A type prints without its module (`Point { ... }`, not `geo.Point`).
- Today's C-like enum format is the name alone (`TooSoon`, not
  `Outcome.TooSoon`) and stays so inside values (`Err(NotFound)`); a
  tagged union's variant prints as written (`Outcome.Reaction(250)`,
  `Outcome.TooSoon`); `Option`/`Result` bare (`Some(3)`).
- Views and boxes print their target (`null` when null); a raw pointer its
  address (`0x1f00`), a raw slice `0x1f00 (len 3)`; a function value its
  type (`<fn(i64) -> i64>`), not refused. An empty struct is `Empty {}`.
- `append` to a String takes any value, as `print` does.
- `assert(c, msg)` takes a str or String and prints it alone; `assert_eq`
  quotes strings in its values.
- `klc test` builds for the machine it runs on by default (not
  klausscpu-linux on the PC, where it couldn't run them); a test is chosen
  by `KLC_TEST` (Linux) or a line on the UART (bare metal); tests run one
  at a time, 10 s each by default (`--timeout`); `--exact` added for the
  code lens.
- Tests in klc's own libraries run only with `klc test lib/NAME.kl`, not
  in every program that uses the library.
- VS Code's "Run tests" with the board's Linux as the target runs the
  tests on the PC, with a note (not over ssh).
- `unwrap`/`expect` print the other value only when binding it moves
  nothing it can't; main frees an owner error (a struct holding one isn't
  freed).

### Z: `klc fmt`

- **Decided** (Graham, 2026-11-23): gofmt style. It fixes indentation,
  spacing, blank lines and brace placement, keeps the author's line breaks,
  and never rewraps long lines.
- `klc fmt FILE...` rewrites files in one canonical style (4-space indent,
  the guide's style); `--check` lists files that would change (for CI).
  Comments are kept where they are.
- The language server answers `textDocument/formatting`, so VS Code's
  "Format Document" and format-on-save work.
- `cargo test` checks that every example, test program and library file is
  already formatted, and that formatting twice changes nothing.
- **Decided** (Graham, 2026-11-23): when Z lands, every existing `.kl` file
  (examples, libraries, tests, guide examples) is reformatted in one
  mechanical commit; expectations whose line numbers move are re-blessed
  after checking.

**Done** (2026-11-24, KL_LANGUAGE_PLAN.md §17, the guide's chapter 19):
Z1 850f78a (src/fmt.rs: the token-based formatter with its check that the
output has the input's tokens and comments, the parser's token roles,
`klc fmt FILE|DIR`, `--check`, `--diff`, `--stdin`; src/fmt_tests.rs: the
tricky inputs, every .kl file and guide fence idempotent, a fuzzer), Z2
b00fab5 (the language server's formatting and range formatting; VS Code
0.4.0: Format Document, Format Selection, format on save), Z3 778830b
(tests of the command line), Z-reformat 9ed2e22 (10 files and one guide
fence; every program's IR byte-identical, so tests/ir.sums and every
expectation unchanged), Z4 a79373b (`cargo test` checks that every .kl
file and guide fence is formatted), Z5 9010846 (docs,
tests/board-native.sh). `cargo test` 3742/3742 plus 25 unit tests, debug
and release; editors/vscode-test 85/85. An independent review (2026-11-24) found no blocker, no change of meaning
and no failure of idempotence or token identity; its one major (a
symbolic link replaced by a file), minors and nits are fixed in Z7
onwards with regression tests (Z7 5178b17, Z8; plan §17, "Review"): `cargo
test` 3743/3743 plus 31 unit tests, debug and release; editors/vscode-test
85/85. Still to do: the
board run (tests/board-native.sh has `klc fmt --check` and a `--stdin`
round trip), the merge.

Decided by Claude, approved by Graham on 2026-11-24 (plan §17 says why):
- trailing comments keep their column when aligned (two or more spaces
  before them), else one space; a register declaration's aligned columns
  likewise, and its colon spaced (`reg data : R u8`);
- comments are kept byte for byte, trailing white space included (the
  suite's `// out:` lines), so trailing white space goes only outside
  comments and strings; CR LF becomes LF but inside string literals;
- a file with syntax errors is refused whole (errors shown, file
  untouched; the language server gives no edits);
- continuation lines are one level in (gofmt), not aligned under a
  bracket; a multi-line header's body is one level in from its first line;
- `{}` when empty, `use m.{a, b}` tight, ranges tight (`0..n`);
- `--diff` writes nothing; directories skip hidden and cache directories
  (CACHEDIR.TAG) and symbolic links;
- range formatting gives the changed runs of lines touching the range,
  only if they alone keep the tokens;
- the guide's `kl fragment` fences aren't formatted or checked;
- after the review (the coordinator's decisions): a symbolic link is
  formatted through (its target rewritten, the link kept); a file with
  other hard links is rewritten in place (not atomic); a read-only file is
  refused; the language server keeps a CR LF document's line endings; a
  file with a lone CR line ending is refused; nesting deeper than 512
  levels (expressions, blocks, types, prefix operators, `else if`s) is a
  parse error, so `else if` chains of more than about 500 arms, which
  compiled before, are refused.

### L: language server: rename, signature help, quick fixes

The first of the tooling after Z (Graham, 2026-11-23: "language-server
rename, signature help and quick fixes, then `klc doc`, by the same
route").

**Done** (2026-11-24, KL_LANGUAGE_PLAN.md §18, the guide's chapter 19):
L1 91985bb (fixes carried by the diagnostics; "did you mean" in the
checker), L2 f800885 (src/lsp_rename.rs, src/lsp_sig.rs, src/lsp_fix.rs;
src/lsp_tests.rs: the rename property test, the quick fixes applied and
checked again, the fuzzers), L3 6dc283a (tests/lsp), L4 07a4371 (VS Code
0.5.0: F2, signature help, the light bulb), L5 b538109 (signature help in
grouped arguments, the devices' refusals), L5b 9dd1fe4, L6 c2b26e7
(docs). An independent review (2026-11-24) found no blocker; its two
majors (a module's users reached through other modules; names in code
the checker skipped), minors and nits are fixed in L7 d132cab ("did you
mean"), L8 b6bf96c (quick fixes), L9 a483282 (rename), L10 be80d1b (VS
Code 0.5.1) and L11 (docs), each with a regression test (plan §18
"Review"). After them: `cargo test` 3743/3743 and 61 unit tests (31
before L), debug and release; editors/vscode-test 94/94 (85 before L); the
rename property test over every program (`KL_RENAME_ALL=1`): 5192 names in
241 programs to the same IR, 5207 to longer names, 684 to names the
program has (4436 refused); tests/ir.sums unchanged; target/kl-native.tar.gz
rebuilt. Still to do: the board run (tests/board-native.sh; the board's
klc has the server too), the merge.

Decided by Claude, approved by Graham on 2026-11-24 (plan §18 says why):
- `extern fn` and `export fn` are refused, not renamed with a warning (the
  name is the C symbol);
- devices, registers and their fields are refused, the program's own
  `device` declarations too, not only lib/board.kl's;
- a program with a syntax error in any of its files is refused; type
  errors aren't (the program is checked again with the edits: no new
  error, and every name must mean what it did, else refused);
- clashes are strict: a new name already visible as a local, parameter,
  item, built-in function, device or used module where the renamed name
  is declared or used refuses, even when nothing would change meaning; a
  method can't take a field's or variant's name of its type, nor the
  reverse;
- a module's item is renamed in every program that uses its file: open
  documents with `fn main`, and the files with `fn main` in the module's
  directory that `use` it; not elsewhere;
- "did you mean" was added to the checker's messages (a help line, with
  its quick fix) for unknown names, types, fields, methods, variants,
  registers and module items; names of one or two letters get only a
  difference of case;
- the quick fixes (12 kinds): `unsafe { }` around a call, `let` to `var`,
  `Option.`/`Result.` left out, `shared` added or removed, an unneeded
  `unsafe`, `unsafe` before `extern`, `export` before `fn main` removed,
  "did you mean", `use m;`, `m.x` for a module's item, `pub` in another
  module's file. Not `&`/`.0`, `var self`, `()`: not mechanical;
- an unneeded `unsafe` block loses only its word (`{ ... }` stays);
- signature help shows a method's receiver in the label but not as a
  parameter when it is called on a value, as `self: *T` when called as
  `T.f(...)`;
- after the review (the coordinator's decisions, plan §18 "Review"): a
  module's item is renamed in every program and module of its directory
  that loads it (all analysed, no textual prefilter); a file there that
  mentions the module but can't be analysed or doesn't parse refuses, and
  so does a directory of more than 400 `.kl` files; a textual safety net
  refuses a rename when the old or new name appears in code the checker
  skipped after an error, naming the place and the error; no `pub` fix
  for an item showing a private type (rather than making the type `pub`
  too); `unsafe { }` in parentheses before a postfix; rename answers
  `documentChanges` with versions, and VS Code drops the whole edit if an
  open document changed.

## 1b. Chosen next (Graham, 2026-11-24)

Graham, after the review of what is left: "lets do 1 and then 2 now while we
wait for the board. And then 3 as this is just software". Same route as F–G
(an Opus build, an independent Opus review, fixes, the board, the merge).

| # | Milestone | Status |
|---|---|---|
| Q | Quick wins: tuples, nested patterns, `as` to enums and bool, ranges with a step and `.rev()`, labels on blocks, orderings on strings, several `every` handlers under Linux, the extension noticing debug klc builds, the debugger's MMIO note in the guide | **done** 2026-11-24 on branch `quick` (Q1 cc50550, Q2 f7e6223, Q3 1e10741, Q4 edf0bcd, Q5 b3916bd, Q6 the commit hashes; plan §20). `cargo test` 3960/3960 and 81 unit tests, debug and release; editors/vscode-test 108/108. **Reviewed** (an Opus review of the language and one of the dispatcher, 2026-11-24): one MAJOR (klc panicked on a `match` on a struct, tuple or string with only `_` and names) and six MINOR findings plus nits, all fixed (e947ffd, ff7e91f, bc187b9, 5f2a93c, 8d6da81, 6f5bab5, c04392b, 4505c32, 7b8433f, 91c853a, 50b2438; plan §20 "The review's fixes"): `cargo test` 4017/4017 and 81 unit tests, debug and release; editors/vscode-test 108/108; tests/ir.sums only added to, but for the 20 programs using `os` (sleep_ms now sleeps to a deadline); target/kl-native.tar.gz rebuilt. Merged 081a9fa. Board: Linux 448/448 normal and checked, the board's klc 65/65, /usr/bin/klc updated |
| H | Hardware: memory layout (`sizeof`, alignment, packed structs, placement), atomics, intrinsics (special registers, cache ops, LR/SC), a mock with device behaviour | **done** 2026-11-24 on branch `hw` (H1 add8d28, H2 5b32898, H3 e84d440, H4 af94b84, H5 fc0f385, H6 the docs; plan §21). Reviewed 2026-11-24 (~/.cache/kl-hw-review), every finding fixed on `hw` (ef62d78..; plan §21 "The review's fixes": `#[unsafe(link_section)]` with the toolchain's sections refused, over-aligned `[dyn]` elements refused on every path, the mock's timer/UART/WAIT closer to klausscc, atomic.c with C files, wrapping cache ranges). `cargo test` 4283/4283 and 82 unit tests, debug and release (4175 before the fixes, 4017 and 81 before H); editors/vscode-test 108/108; tests/ir.sums: every recorded hash unchanged but cpu_mock's two (its program changed), 52 lines added; target/kl-native.tar.gz rebuilt from the clean tree. Merged b7b47b3. Board: Linux 470/470 normal and checked, the board's klc 76/76, bare metal 9/10 (reaction needs a person), /usr/bin/klc updated. Graham (2026-11-24): intrinsics only, no inline assembly |
| N | Floating point `f64` (software float on KlaussCPU) | **done** 2026-11-24 on branch `float`, from `hw` (N1 f75a1ed, N2 d018120, N3 388b972, N4 e182fb6, N5 ea28d65; plan §22). Run on the board before the review: 472/472 on its Linux, normal and checked, and with the board's klc (one stale check.sh count, fixed in 0e50715). Reviewed 2026-11-24 (three reviews); the fixes: M1 c5dfbae (`==` on f64 sequences with a NaN, MAJOR), N1 1ad5ba0 (extern fn of a libm name), N2 ec47707 (export fn of the f64 runtime's names), N3 c607273 (display.float rounds as fmt.fixed), N4 694f44b (variadic C functions refused), N5 c864a96 + 89b7844 (tests killing the eleven surviving mutants), nits 232d65e, b0d2c30, b44139e, 56c58e9; hw's review merged (cdb569f). `cargo test` 4483/4483 and 83 unit tests, debug and release; editors/vscode-test 108/108; tests/ir.sums: every hash recorded before N unchanged, N's own changed where §22 says; target/kl-native.tar.gz rebuilt. Merged 65d4712. Board: Linux 498/498 normal and checked, the board's klc 81/81, bare metal 10/11 normal and checked (sensor_maths included; reaction needs a person), /usr/bin/klc updated. Graham (2026-11-24): `f64` only, no `f32` |

Q's decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**; plan §20 has the reasons): `(a,)` allowed; tuples are anonymous
structs in the struct table; no `()` in a tuple; a view-holding tuple is
never stored, can't be pointed into, and its str is never static (a
function with no view parameter can't return one holding a str);
`(*T, x)` doesn't convert to `(*const T, x)`; DWARF elements `_0`, `_1`;
struct, tuple, string and nested `|` patterns added, no range patterns,
`@` or `..` outside struct patterns; exhaustiveness by usefulness with
integers and strings as infinite domains (a `u8` listed in full still
needs `_`), one witness per top-level variant in messages; `let PATTERN =
e;` must be irrefutable, `let _` unchanged; owner bindings at depth move or
become views by `match`'s existing rule; a nested match on a zeroed inner
tag panics; `E.from_int(n)` as the name, built in for every C-like enum (a
method of that name is an error); a step of 0 or below panics at the loop's
start, any integer type; ranges only in `for`; unlabelled `break` skips
labelled blocks; orderings bytewise-unsigned, then length, also on integer
slices and arrays, not on structs or enums; several `every` share one timer
at the gcd through a dispatcher, in declaration order; the extension's tie
goes to release.

H's decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**; plan §21 has the reasons): `size_of(T)`, `align_of(T)` and
`offset_of(T, field)` as built-ins taking a type (as `alloc(T)`), typed as
a literal; Rust's `#[...]` attributes (`#[repr(C)]` a no-op,
`#[repr(packed)]`, `#[repr(align(N))]` up to 65536, no `packed(N)`;
`#[align(N)]` and `#[unsafe(link_section)]` on variables); views of misaligned
packed fields refused on every target (§8.3 traps); packed structs hold
plain data only; no fixed-address variables (the runtime's linker script
gives all of DDR away; `ADDR as *raw T` instead); the heap refuses types
aligned beyond 8; packed and aligned structs cross to C through pointers
only; `p as u64` and `u64 as *raw T`; atomics as methods on `shared`
integers and through pointers, SeqCst only, integers only, lowered to
LLVM's atomics (musl's LR/SC `__sync_*` under Linux, klausscpu-runtime's
atomic.c with interrupts off on bare metal, linked when used); no raw
LR/SC intrinsics; intrinsics as `#[intrinsic]` functions of lib/cpu.kl
named after the ISA, `mtsr` and `dcbz` `unsafe`, under Linux only MFSR of
STATUS/TP/CYCLE, `cycle`, `fence` and `dcbz`; the cache operations a
runtime function following the kernel's cacheflush.c; the mock's time,
timer, UART (TX to stdout, `uart=HEX` RX FIFO) and cache models, with a
register `KL_MMIO_MOCK` names staying plain.

N's decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**; plan §22 has the reasons): constants as `f64.PI`,
`f64.INFINITY`, ... (`std::f64::consts` flattened into `f64.`), and the
integer types' `u8.MAX`, `i64.MIN` alike; an integer literal is never an
f64 (an error with a fix, as Rust); no literal suffixes, no `1.`; `match`
on an f64 refused altogether (float literal patterns a parse error);
`min`/`max` deterministic on ±0 (the signed zero for `min`); `powi` as
compiler-rt's algorithm on every target; `asin`, `acos`, `atan`,
`is_infinite`, `is_sign_*`, `copysign`, `to_degrees`, `to_radians` added;
`print` Rust's `{}` at the top and `{:?}` inside values; `fmt.fixed` /
`fmt.print_fixed` for `{:.N}`; `text.parse_float` with `text.ParseError`;
klc's own integer-only text code in klrt.c (Go's decimal method, Rust's tie
rule) rather than the C library's printf/strtod; libraries' f64 functions
and f64 generic types emitted only when used (every earlier IR unchanged);
bare metal links the toolchain's compiler-rt archive (the kit carries a
copy); the cost measured on the emulator, tools/float_cost.kl for the board.

## 1c. Chosen next (Graham, 2026-11-24, evening)

Graham, after the list of what could come next: "start on you recomended
list". That is user generics and then traits, with a second batch of quick
wins (pure software) alongside. User generics reverse §2 of the plan's
"Built-in containers only" (2026-11-20). Graham chose **Rust-style bounds**:
a generic body is checked once, against its parameters' bounds, and
compiled by monomorphization. Same route as Q–N.

Graham's answers before an unattended stretch (2026-11-24): build U and Q2
in parallel, then W, without waiting for him, and stop after W; U's design
goes in plan §23 first and gets an independent Opus review before the
build; merge and push each milestone after its review and the board, and
update /usr/bin/klc, the guide page and the extension; Q2 also takes the C
interop extras of §2 (varargs, C unions and bitfields, `extern let`, a Kl
library without `main`). Open design choices: decided by Claude, marked
"for Graham to review" (all approved 2026-11-25, §1d).

| # | Milestone | Status |
|---|---|---|
| U | User generics: generic functions, structs, enums and `impl` blocks, monomorphized; built-in bounds (W turns them into traits); plan §23 | **in progress**: the design written (U0, plan §23), reviewed (2 blocker, 6 major, 12 minor, 8 nit findings) and revised (plan §23.16); the build on branch `generics`: **U1** (declarations: the syntax, `klc fmt`, types, templates and instances, names, the refusals; plan §23.17) built (897c1de); quick2 (Q2) merged in (672e0e3); **U2** (binding modes in the typed tree, the reachability walk in mono.rs, check/ops.rs's shared predicates, `==` through a nested raw slice needing `unsafe`) built (8e635f5); **U3** (the checker: generic bodies against their bounds with quick fixes, inference, calls, methods, variants and literals of instances, the expansive-cycle test, the drop warning) built (35d7937); **U4** (monomorphization in mono.rs, instance symbols and debug names, the debug-build recheck, the run tests on every target, lldb) built (c109ae4); **U5** (the language server, klc doc and its "Bounds" group, the cost: instances cost what code written by hand does) built (8dc9858); **U6** (Vim and VS Code grammars, the guide's and klc doc's highlighters, the extension 0.6.0) built (7f5873b); main (Q2) merged (630f32c); **U7** (the guide: chapters 6, 8, 9, 13, 18, 19, and a new chapter 10 "Generics", the later chapters renumbered; README) built (c2b9958); reviewed (two reviews of the build: 1 blocker, 3 major, 15 minor, 15 nit) and fixed (plan §23.17, "The review's fixes"): **U8** (blocker: a view a generic call returns is a loan again, the template's view sources everywhere, `Program::sources_of`; the debug recheck also rechecks the callers of instances) 6d2dd53, **U9** (generic functions in top-level variables' values; every value over 1 TiB refused at the instance) 0ddf6c3, **U10** (an instance can't cross to C) d391eba, **U11** (nested types compile in linear time) 0aee0a1, **U12** (the drop warning after `take` and at `free` of a box; messages) 8663335, **U13** (guide) 63bb941, **U14** (ir.sums: only added to) 1c629dc, **U15** (`klc fmt` of multi-line `<...>`) 4e05541, **U16** (the language server: hover, completion, signature help, the `+` completion regression) e58c7a7, **U17** (editors, guide wording) bc4943d, **U18** (`workspace/symbol`) 744434c, **U19** (docs), **U20** (the verification's V1 to V3: the take-then-assign idiom on an element, "union" in the C message, a panic-safe layout memo; plan §23.17); decided by Claude, approved by Graham on 2026-11-25 (§1d): the recheck takes the template's view sources (invariant 9), an instance in a C signature is refused (not mangled), `free` of a `box T` warns but not of an array of `T`s, nested-type compile time fixed by memoisation (the backstop stays 32), `workspace/symbol` implemented, tools N8 (`>=` after a type's `>` in `klc fmt`) declined. Merged e6d20f3. Board (62f231f): Linux 582/582 normal and checked, the board's klc 86/86, bare metal 10/11 (reaction needs a person), /usr/bin/klc updated |
| W | Traits: `trait`, `impl Trait for T`, user bounds replacing U's built-in ones (the same names and the same types having them, plan §23.13), ordering on structs and enums (Rust's `derive`; equality on them stays automatic, as Kl's `==` has always been, so U's programs keep working), a `Drop`-like deep drop | **built** 2026-11-25 on branch `traits` (from `generics`; `generics` merged d3b6032, main with U merged d55e389), reviewed and the review's findings fixed (W7 to W34): designed (W0 4a317eb, 1cecbbd; plan §25), reviewed (0 blocker, 5 major, 21 minor, 13 nit) and revised (plan §25.19); built in the design's steps (plan §25.20): **W1** 3559d44 (declarations, the prelude under `$prelude`/`$cmp`, coherence, derives recorded), **W2a** 02ea039 (traits and calls, view targets, `drop` resolved like any name), **W2b, W2c** bb517bc (the predicates' stop at user `impl`s, ordering, the `impl` and derive rules, operations running user code as calls, `Formatter`), **W3a** ed8ca3f (monomorphization of trait calls, `Trait<Type>.m` names, DWARF, lldb), **W3b** e1490fe (the helpers calling `impl`s, the comparison helper), **W3c** 4c963ff (the drop helper with the zero test, the formatter sink, the nested panic, `drop` per instance in handlers), **W4** 4d44d4e (the language server: go to implementation, completion, outline; klc doc; the cost), **W5** 81643a2 (editors, extension 0.7.0), **W6** (docs; the guide's chapter 11 "Traits", later chapters renumbered, c62bb80, c17cd7f; board-native; private traits in `pub` interfaces 9b0b853; references 529e0f0; the zero test's padding fix c8c4a74); `cargo test` 5498/5498 and 101 unit tests, debug and release; vscode-test 59 + 13 + 49 (extension 0.7.0). tests/ir.sums: every hash recorded before W unchanged, only added to. **Review of the built milestone** (core: 2 blocker, 4 major, 6 minor, 6 nit; tools: 4 major, 22 minor, 19 nit; plan §25.20 "The review's fixes"), fixed in W7 to W34: a `Drop` impl's bounds refused (E0367) and mono never instantiating an impl whose bounds fail (W7, BLOCKER B-1); nested `Drop`s always run (W7); a `Formatter` usable only through `*Formatter` (W13, BLOCKER B-2); a type with a `Drop` `Clone` only by its own `impl Clone` (W8, Graham's ruling); the zero test per element (W9); one handler rule for `drop` (W10); operations as D11 edges (W11); a derived `cmp` calling each field's `cmp` (W14, Graham's ruling); `append` honouring a C-like enum's `Display` (W15); `print` of a view or box with `Display` (W16, Graham's ruling) and U's nested-panic output (W16, R2); `clone(x)`, `x.clone()`, `Clone.clone` agreeing on `Copy` instances (W17, Graham's ruling); no internal names in messages, D23's help only for the prelude's `drop` (W18); `Type.m` on a bare generic type, a view of a box as receiver, U's impl-bound error (W19); the language server: trait-method rename across `impl`s, `==`/`<`/`print` to the user's `impl`, hover, completion, outline, workspace symbols, quick-fix and signature-help fixes, a per-content library directory (W20); VS Code's implementation provider (W21, Graham's ruling); chapter 21 and the extension README saying exactly what exists (W22); a missing module's imported names reported as in U (W23, R1, Graham's ruling); klc doc's per-type trait implementations, other modules' `impl`s and the prelude traits' methods (W24); T19, R6 (U's diagnostics back), R7/R8 decided, grammars, `klc fmt` of derive, `-g` names for the helpers (W25 to W30); docs (W31, W32); the fuzz test on klc's stack (W33); ir.sums re-blessed, W's own traits_derive, traits_panic, traits_panic_fmt, traits_prelude, traits_tour changed (W34). Declined (decided by Claude, approved by Graham on 2026-11-25 (§1d)): T21 (pre-existing; its fix changes every program's `-g` IR), T23's trailing comma, core NIT 4 (`assert_ne` keeps calling `ne`). Decided by Claude in the fixes, approved by Graham on 2026-11-25 (§1d): a refused bounded `impl Drop` kept for the rest of the check; `#[derive(Clone)]` refused on a `Drop` type; a `Drop` that frees nothing isn't heap use in a handler; `let g = f;` of a `*Formatter` allowed; a second, total comparison helper per type; R2 by runtime enter/leave calls; no warning for `impl Clone` on a `Copy` type (non-generic ones were already refused); klc doc without an "Automatic" section; T19's new text for traits only; prelude names keep their colour (R7) and doc-comment links (R8). Counts after the fixes: `cargo test` 5659/5659 and 106 unit tests, debug and release; vscode-test 62 + 13 + 53; main's 339 programs give the same `-g` IR and `klc fmt` output, main's 243 tests/fail programs the diagnostics §25.20 lists. Board before the fixes (09ca6d2): Linux 610/610 normal and checked, the board's klc 89/89, bare metal 10/11 (reaction needs a person); kits rebuilt after the fixes, to be run. Decided by Claude in the build, approved by Graham on 2026-11-25 (§1d) (plan §25.20 B1 to B11): an `impl` for a box is `impl<T> Tr for box T` (§25.8's example corrected), every trait call is a call of the trait's declaration resolved only by mono.rs, symbols with the trait's module in front, one comparison helper per type (-1/0/1/2), `drop` in handlers checked per instance after monomorphization, inherent methods through a box before a trait's on the box, no trait methods on views, held values read-only, klc's own lib/cmp.kl is `$cmp`, W2b and W2c in one commit. Not done or in part (plan §25.20, after the fixes): klc doc's "Automatic" section, the `drop(x);` quick fix, the `traits_names` run test (all three done in milestone X: X3, X4, X5). The design's decisions (decided by Claude, approved by Graham on 2026-11-25 (§1d); plan §25.18 has the reasons; the governing rule: no program written for U or earlier changes in behaviour, accepted diagnostics or IR): static dispatch only, no `dyn` (enums or generic code instead); the prelude is Kl source (lib/prelude.kl and lib/cmp.kl, loaded with every program, last, under internal identities no file can name, IR-neutral), U's eight bounds as Rust's traits plus `Drop`, their built-in implementations U's predicates, every walk of which stops at a user `impl` or derive; prelude names lowest priority as in Rust (a program's own `Drop`, `Formatter`, `drop`, `cmp`, `cmp.kl` or `prelude.kl` hides them; U's eight stay reserved; libraries added from W on yield to a program's own module); `cmp.Ordering` with `cmp.max`/`cmp.min`; `Debug`/`Display` as `fn fmt(self, f: *Formatter)` with a built-in opaque `Formatter` (`f.write`, `f.write_debug`, no `fmt::Result`), printing `impl`s bounded only by printing traits; equality, `Clone`, `Debug`, `Display` automatic and replaceable by a user `impl` (used inside other types' operations too, C-like enums included); `Copy` structural; ordering opt-in by `#[derive(PartialOrd, Ord)]` (Rust's rules, structural bounds) or an `impl`; `bool` ordered; deep drop as a built-in `drop(x)` (resolved like any name) running a user `Drop`, never on an all-zero value, never automatic, `free` still shallow, a `Drop` making its type move-only; the orphan rule with modules for crates, one `impl` per (trait, head), no blanket or per-instance `impl`s, built-in methods not shadowable by user traits; lookup inherent (built-in included), fields, then seen traits; `impl` signatures exactly the trait's; view sources from the trait's signature, a parameter reaching its traits' view-returning methods' targets; operations that may run user code are calls for the global-owner rule with every value held (in generic code only when the program has such an `impl`) and, worst case, for handlers (`drop` per instance); `impl#N` keys, `Trait<Type>.m` names; a new guide chapter 11 "Traits". Merged 7b0c32a. Board (4320d59): Linux 636/636 normal and checked, the board's klc 89/89, bare metal 10/11 (reaction needs a person), /usr/bin/klc updated. Open NITs from the verification (plan §25 status): a trait method on a bare generic type as a fn value (`S.m`; `Trait.m` and a call `S.m(&s)` work), `Option<*Formatter>` accepted as a parameter type (both fixed in milestone X: X1, X2; and the "not done" list above: X3, X4, X5) |
| Q2 | Quick wins 2: range patterns, `x @ p`, `..` in tuple and variant patterns, range values; the TLB instructions and SYSCALL as intrinsics, `packed(N)`, heap allocation aligned beyond 8, weaker atomic orderings and atomics on `bool`; a one-shot timer for `every` under Linux; `{:e}` and more `f64` constants; C interop extras (varargs, C unions and bitfields, `extern let`, a Kl library without `main`); plan §24 | **built** 2026-11-25 on branch `quick2` (every item of the brief; reviewed, the findings fixed; to be run on the board and merged), alongside U, in parts: Q2-1 b497e14 (range patterns, `x @ p`, `..` in tuple and variant patterns; the tests and the guide), Q2-2 0f41e50 (README, plan §24, this row), Q2-3 495ddfc (range values: `Range<T>`, `RangeInclusive<T>`; the tools, tests and the guide), Q2-4 795ea03 (README, plan §24, this row); `cargo test` 4584/4584 and 85 unit tests, debug and release; vscode-test 108/108 (extension 0.5.5). Hardware items: Q2-5 2853a1f (the TLB instructions and `cpu.syscall`), Q2-6 2a38e1b (`#[repr(packed(N))]`), Q2-7 29c2fcd (the heap for types aligned beyond 8), Q2-8 9e0784f (weaker orderings, lib/atomic.kl, atomics on bool), Q2-9 8902d18 (README, plan §24, this row); `cargo test` 4702/4702 and 85 unit tests, debug and release. `every` and floating point: Q2-10 c5c6db5 (a one-shot timer for the next due `every` under Linux), Q2-11 4a1efb1 (`fmt.sci`, `fmt.sci_fixed`: Rust's `{:e}`, `{:.Ne}`), Q2-12 c48c9e9 (all of Rust's f64 constants), Q2-13 491b529 (README, plan §24, this row); `cargo test` 4744/4744 and 86 unit tests, debug and release; tests/ir.sums changed only for the programs with several `every` under Linux (every_several, every_fast_tick). C interop extras: Q2-14 91947be (calling C variadic functions, `extern fn printf(fmt: *const u8, ...)`), Q2-15 996c2de (C globals, `extern let`/`extern var`), Q2-16 3573c0e (`klc build --lib`: a static library and C header for a C program), Q2-17 5a5b74b (README, plan §24, this row); `cargo test` 4818/4818 and 88 unit tests, debug and release; vscode-test 108/108 (extension 0.5.6); tests/ir.sums only added to. C unions and bitfields (item 12): Q2-18 0ae5040 (`union U { ... }`, `name: T bits N`: layout, checking, code, C by value and pointer, the `--lib` header, DWARF, the tools and grammars, the guide), Q2-19 8139a26 (README, plan §24, this row); `cargo test` 4866/4866 and 89 unit tests, debug and release; vscode-test 108/108 (extension 0.5.7); tests/ir.sums: only c_library's two hashes changed (deliberately: its program gained a union and a bitfield struct), the rest only added to. Q2-20: the final counts (on the clean tree after Q2-19): `cargo test` 4866/4866 and 89 unit tests, debug and release; editors/vscode-test 108/108; the board kits built (not run): tests/board.sh 540 programs normal and checked, tests/board-baremetal.sh 11 demos normal and checked, target/kl-native.tar.gz rebuilt (KLC_BOARD_RUSTC; check.sh's counts derived). **Reviewed** (2026-11-25, two independent reviews, ~/.cache/kl-quick2-review: the language items 2 MINOR and 5 NIT, the hardware and C interop items 1 MAJOR, 5 MINOR and 6 NIT; plan §24 "The review's fixes"): the MAJOR (`use cpu;` with `use atomic;` didn't compile: intrinsics were taken as C symbols) and every MINOR and NIT fixed, each with a regression test, n6 recorded: Q2-21 1bc74c1 (intrinsics aren't C symbols; the suite compiles README's programs), Q2-22 fca1928 (the `--lib` header: `const` on the right level, `pack(16)` above 16, C++, never over the user's `X.h`), Q2-23 5d98a08 (`wait until` reads C globals volatile), Q2-24 5402f72 (the mock's TLB registers keep the CPU's bits), Q2-25 11ed95a (`RangeInclusive`'s `start()`/`end()` values, not places), Q2-26 2cda088 (`x @ p`'s whole view read-only in the guard; copies leave x writable), Q2-27 8767714 (`every_stop` blocks SIGALRM first; range-bound, range-struct and smaller diagnostics), Q2-28 ae40340 (literal expressions through `...` are `int`; the `as u32` help; union and bitfield wording; doc examples' `targets=`), Q2-29 (docs); `cargo test` 4937/4937 and 90 unit tests, debug and release; editors/vscode-test 108/108; tests/ir.sums: only Q2's own hw/cpu_tlb, run/range_patterns and run/range_overlap changed (deliberately), the new programs added; the board kits rebuilt from the clean tree. **Decided by Claude, approved by Graham on 2026-11-25 (§1d)** (plan §24 has the reasons): range patterns as Rust's (`a..=b`, `a..b`, `a..`, `..=b`, `..b`; literals and `T.MIN`/`T.MAX` as bounds; no f64 or string ranges); integers finite for exhaustiveness, as in rustc (a full cover by literals and ranges needs no `_`, a `_` after one is never reached; missing values shown as `i64.MIN..=-1`), the overlapping-endpoints warning at the top of a match; a match with a range takes the nested lowering; `x @ p` as Rust 1.56 (by move, p may bind copy parts but no owner part), through a writable view with names inside all read-only views; `..` once per tuple or variant pattern. Range values (the coordinator decided the types, copying, Rust's fields and methods, `len()` as a u64 panicking at 2^64, `rev`/`step_by` for `for` only, Debug printing, not across C): no half-open values (`a..`, `..b`, `..`: three more types for what slicing already spells); no further adapters (`sum`, `count`, `min`, `max`, `nth` are each `len()`, an end or a loop; the rest need closures or iterator values); `contains(x)` takes a T by value; a program's own type named `Range` takes the name (Rust's ranges aren't in its prelude); `..` Rust's loosest operator, not chainable; methods (not `for`) through a pointer. Hardware (the coordinator decided the intrinsics' names and `unsafe`, the TLB bare metal only, `packed(N)` as Rust/C, `posix_memalign`-or-klrt.c, lib/atomic.kl's `Ordering` as an optional constant last argument with Rust's invalid combinations refused, AtomicBool's operations): all four TLB instructions `unsafe` (one rule); `cpu.syscall(n, a0, ..., a5) -> i64` with all six arguments (no variadics), the raw negative errno, Kl's stdout flushed first; no `syscall` on bare metal (no kernel, no vector: the CPU would park); on the PC the mock does `read`/`write`/`getpid`/`gettid` as the PC's own and ENOSYS for the rest (the numbers differ from x86-64's; nothing unlisted reaches the PC's kernel); `packed(N)` up to 65536, plain data only, misaligned fields byte-wise; the heap by `posix_memalign` (free, leak count and checked table unchanged; growth copies); `fence`/`compiler_fence` added, a `Relaxed` fence an error, failure stronger than success allowed; `fetch_nand` on integers too, no `fetch_not`; the guide says plainly that on one in-order core the orderings only restrain the compiler. `every` and floating point (the coordinator decided absolute deadlines without drift, declaration order for handlers due together, and the gcd warning's removal): a POSIX timer (`timer_create`, `TIMER_ABSTIME` on CLOCK_MONOTONIC, SIGALRM as before) driven by a dispatcher in the runtime (the IR only tables; the bodies, called by pointer, need no debug subprogram); missed runs lost, not made up (no burst after a stall; as one `every` and bare metal); a late wake-up runs the due handlers by deadline (ties in declaration order), as a timely one and bare metal would; one `every` keeps its periodic `setitimer` (already drift-free; IR unchanged); bare metal unchanged (TIMER_PERIOD's write restarts the count: re-arming would drift); `fmt.sci`/`fmt.sci_fixed` (and `print_` forms) named for scientific notation, not `exp` (eˣ), two functions rather than a sentinel; no `{:E}` or `+` flag; Rust's stable constants only, the integer ones u32/i32 as Rust's, one reference entry each. C interop extras (the coordinator decided Rust's `...`, C's promotions, the untyped literal as `int`, `export fn` with `...` refused, every C-global use `unsafe` and `extern let` read-only, the static archive and the constructor): `null` through `...` is a `*raw u8`; C-like enums and structs refused through `...` (a cast or a pointer says what C reads); a view through `...` borrowed for the call; `print` and `printf` share C's stdout (the guide says to `fflush` only while `every` runs under Linux); `pub extern let/var` allowed, one C global declarable in several modules with one C type; pointers in C globals `*raw T` only; LLVM `external global` (not `constant`) and plain loads; no `shared` C globals, the handler analysis skips them; `errno` refused with a hint; no DWARF of Kl's for a C global (as clang; lldb reads C's); a library's `fn main`, `every` and `interrupt` are errors, `os.args()` empty, a panic exits 101, bare metal refused (crt0 runs no constructors), one Kl library per C program; a C header `NAME.h` generated beside `libNAME.a` (a pointer to `u8` is `char *`, packed and aligned structs with their attributes, a module's struct `m_Name`). C unions and bitfields (the coordinator decided Rust's contextual `union`, reading `unsafe` and writing safe, one field per literal, no `==`, plain-data fields, `name: T bits N` with `_: T bits N`/`_: T bits 0`, a literal that doesn't fit an error, anonymous unions as named fields, by value only if cabi.rs classifies them right against clang): union fields plain data without function values (no C type; constants written as bytes), `bool` and C-like enum fields allowed as Rust does (reading is `unsafe`); `&u.f` `unsafe` (a view is Rust's reference); `u.f.x = v` and `u.f += 1` `unsafe` (only a store to exactly the field is safe, as rustc); a union literal zeroes the other bytes; no struct patterns of a union; printed `U { .. }`; the borrow checker takes a union as one place; `packed`/`align(N)` unions allowed (through pointers to C); unions and bitfield structs by value to C on all three targets (tested against clang); a too-wide run-time value cut to the bitfield's bits in every build, as C and Kl's `as` (no checked-build panic); bitfields of integers and bool, not enums; only the bytes holding a bitfield are read and written; no bitfields in packed structs (C's packed rules differ); bitfields in unions allowed; no patterns naming a bitfield. The review's fixes: `klc build --lib` refuses to write its header over a file klc didn't write (the user's `X.h` beside `X.kl` and `X.c`; `-o DIR/libX.a` puts it elsewhere); the header is for C++ too (`KL_NORETURN` is `[[noreturn]]` there, C++ keywords get a `_` as C's, as cbindgen does, so a C program sees a field `new` as `new_`); a `wait until`'s condition reads C globals volatile (only there: elsewhere plain loads, as Rust's extern statics; an error would refuse the one unambiguous case); a program's own `atomic.kl` module is now ambiguous with the new library, as klc's rule for every library has it (kept, recorded as Q2's compatibility break: rename the file). Merged 6add01a. Board: Linux 552/552 normal and checked, the board's klc 83/83, bare metal 10/11 (reaction needs a person), /usr/bin/klc updated |

U's design decisions (plan §23.15 has the reasons; **decided by Claude,
approved by Graham on 2026-11-25 (§1d)**; those after the review follow the supervisor's
rulings): the eight bounds `Copy`, `Clone`, `PartialEq`, `Eq`,
`PartialOrd`, `Ord`, `Debug`, `Display`, each required for its operation
on a `T`, and which types have each decided by check.rs's own predicates
(one shared predicate per operation, no hand-written table); the eight
names reserved now; explicit type arguments written `f.<i64>(...)`; no
`where` clauses and no bounds on a struct's or enum's parameters (which
may be unused, `Idx<T>`); type arguments are storable types: never views,
`()`, `!` or over-aligned types (until Q2's aligned heap); a `T` without
`Copy` moves like an owner and has no fields, methods, `free`, `match` or
`as`, and dropping one unmoved is a warning, not an error (leaks stay a
run-time check; deep drop is W's); `Self` in a generic `impl` resolved,
not substituted; inference from the arguments, then the expected type,
then the arguments needing context, `!` giving nothing; monomorphization
of the typed tree after the ownership checks, in one reachability walk
with lowering, binding modes explicit in the typed tree (lowering never
decides from how two types relate), and a differential recheck of every
instance in debug builds; `Option`, `Result` and Q2's ranges stay
built-in generics (no `for` over a `Range<T>` of a parameter); the
expansive-cycle test against polymorphic recursion; no generic code in
klc's libraries in U; an `impl` covers all of a generic type; no layout
attributes, bitfields or unions on generic types; instance names from one
function, without spaces in symbols, never parsed back; the language
server and klc doc show templates only; `size_of(T)`'s range and the
1 TiB size the only errors at an instance; `==` on a raw slice nested by
value needs `unsafe` (an existing hole closed); `as T<` parsed as type
arguments unless `T` is a built-in type without parameters; a new guide
chapter 10, renumbered last, after Q2. Taken while building (plan §23.17):
the expansive-cycle test runs on the generic types' fields before any
instance gets its fields (D31); the storable rule for type arguments is
one function in names.rs, for written and inferred ones (D32); three
binding modes, `Value`, `Address` and `View`, rather than two (D33); D15
(over-aligned type arguments refused) dropped with Q2's aligned heap; the
drop warning takes a local matched by value as given up in every arm
(D34); the debug-build recheck checks each instance's tree (own, borrow
and a validator) rather than re-checking the template's syntax, which
would refuse correct programs where a `T` is bound by address (D35).

## 1d. Graham's answers after W (2026-11-25)

Graham: "fix the open items, ask me for design decisions now". His answers:

- **Every decision marked "decided by Claude, for Graham to review" in U
  (plan §23.15, §23.17), Q2 (plan §24) and W (plan §25.18–§25.20):
  accepted**, as they stand, except the ones below.
- **Q2's n6 reversed**: the built-in library `atomic` yields to a program's
  own module `atomic.kl`, as libraries added from W on do (WD24). Built in X
  (X6 9a85f67).
- **W's T21 accepted for a fix**: a breakpoint on a function's name stops
  after its parameters are stored (clang's way: no location on the
  parameter stores). It changes the `-g` IR of every program with
  parameters; non-`-g` IR stays the same. Built in X (X7 4571857).
- **Kept**: `assert_ne` calls the type's `ne` (core NIT 4); `klc fmt` never
  changes tokens (U's tools N8, W's T23 trailing comma).
- **Automatic drop at scope end (RAII)**: Graham wants it planned as a
  later milestone (§2), reversing W's "never automatic" (WD7) for then.
- **Graham, 2026-11-26**: every decision X marked "decided by Claude, for
  Graham to review" (plan §26.2, XD1–XD13) **approved** as it stands.
- **`dyn Trait`** and **generic traits, associated types and constants,
  `where`**: recorded as candidate milestones (§2). Nothing built now.

| # | Milestone | Status |
|---|---|---|
| X | The open items after W: a trait method as a function value on a bare generic type (`S.m`); `*Formatter` refused inside other types (`Option<*Formatter>`); klc doc's "Automatic" section; the `drop(x);` quick fix for D23's warning; the `traits_names` run test; `atomic` yielding to a program's `atomic.kl` (n6, Graham); breakpoints after the parameter stores (T21, Graham) | **done** 2026-11-25 on branch `fixes` (from main 62e6b4b; plan §26), every item of the brief: **X1** f08d4fb (`S.m` as a function value, `Self` from the expected function type; a trait's function of an enum as a value and on a generic enum; "can't infer `T` for `S.m`" without one), **X2** 0d7ef64 (a type holding a `*Formatter` refused where written, a function returning one too), **X3** a550888 (klc doc's "Automatic": the prelude's traits a type has without an `impl`, from `satisfies`), **X4** ba38f0f (the drop warning's `drop(x);` quick fixes), **X5** 114dc00 (tests/run/traits_names and the symbols' unit test), **X6** 9a85f67 (`atomic` yields to a program's `atomic.kl`; an ordering then refused, saying why; older libraries still ambiguous), **X7** 4571857 (T21: the parameter stores carry no location, so `b name` stops after them; tests/debug/entry on the PC and the emulator), **X8** ac0fb1f (tests/lsp/fixes_x), **X9** d4c749a (docs: the guide's chapters 10, 11, 12, 20, 21, README, plan §26), **X10** (the counts). `cargo test` 5698/5698 and 110 unit tests, debug and release; vscode-test 62 + 13 + 53 (extension unchanged, 0.7.0); board kits built from the clean tree (not run): tests/board.sh 642 programs normal and checked, tests/board-baremetal.sh 11 normal and checked, target/kl-native.tar.gz. Governing rule (main's klc against X's, 1947 builds of main's programs on the three targets): IR without `-g` 0 differences; `-g` IR differs in 1044 builds, only by the parameter stores' dropped `!dbg` (accepted, T21); tests/ir.sums (non-`-g` only) unchanged, only added to; main's 277 tests/fail programs give the same diagnostics but traits_review_b_formatter (one error now at the type, 25:16). **Decided by Claude, approved by Graham on 2026-11-26** (plan §26.2 has the reasons): XD1 enums get X1's forms too, a bare `S.m` as an argument of a generic function still refused (as every generic function value there); XD2 a function's `*Formatter` result refused too, a function type's `*Formatter` parameter kept (**reversed by the review**: the governing rule allows only types holding a `*Formatter` to be newly refused); XD3 "Automatic" from the checker's own declarations (klc doc runs names::collect), a generic type's from its instance at `i64` ("for type arguments that have them"), on every type, the libraries' too; XD4 `drop(x);` only where it compiles as written (no fix in a body with a value, before `return v`, for an inner block's local, an overwritten place or a `?`); XD5 the symbols checked by a unit test on the IR; XD6 with a program's own `atomic.kl`, the atomic operations stay `SeqCst` and an ordering is an error; XD7 everything before the body loses its location (a checked build's stack save and copies too). **Reviewed** (2026-11-25, ~/.cache/kl-fixes-review/review.md: 0 blocker, 0 major, 6 minor, 4 nit; plan §26.1 "The review's fixes"), every finding fixed with a regression test, the supervisor's rulings followed: **X11** 78cca19 (MINOR 1-3: the `drop(x);` quick fix from the typed tree and the moves: in braces with a `match` arm's body, only where the local surely holds a value, `v` doesn't read it, its name isn't shadowed, no `defer` reads it; `quick_fix_drop_warning_applied` applies every offered fix over the review's programs and the drop warning's tests), **X12** ae94227 (MINOR 4: generic enums as structs with the type arguments written, the prelude's automatic and derived traits on bare generic names, an instance without the trait says why; NIT 7: type arguments on a type without parameters or of the wrong number refused with the inherent path's words; NIT 10: "an `S`", the mismatch for an expected function type that doesn't fit, `E.drop`'s `Drop` words), **X13** 5ed1cf6 (MINOR 6: XD2 reversed, a function and a function type may return a `*Formatter` again, as on main; MINOR 5: `[]raw *Formatter` refused; NIT 9: doc comments back on their items), **X14** 1f932c0 (NIT 8: a program whose file is atomic.kl gets main's diagnostics), **X15** (docs: the guide's chapters 11, 20, 21, README, plan §26). Comparison rerun: IR without `-g` 0 differences in 1947 builds, tests/fail as before (only traits_review_b_formatter); tests/ir.sums only added to. Counts: `cargo test` 5721/5721 and 112 unit tests, debug and release (5698 and 110 before the fixes); vscode-test 62 + 13 unit, 53 end to end, all passing. Board kits: not rebuilt yet after the fixes (the supervisor's board run was using X10's). **Decided by Claude in the fixes, approved by Graham on 2026-11-26** (plan §26.2): XD2 reversed (above); XD8 a `match` arm's body wrapped in braces rather than no fix, "surely holds" as a second dataflow in the drop warning's own pass, an inner block's local gets the fix before a `return` inside its block, none where a `defer` reads it; XD9 on a bare generic name an `impl`'s traits first, the prelude's automatic ones only when none has the name (W's programs keep their own trait's `eq`), "has it automatically" from the instance at `i64`; XD10 type arguments on a type without parameters refused in every form, including `P.<i64>.size(&p)` and `Level.<i64>.size(&l)`, which main accepted with them ignored (the one change beyond the governing rule's exceptions; none of main's programs writes one); XD11 an expected type that `S.m`'s function type doesn't fit reported as the mismatch (also `let e: i64 = E.m;`). **Verified** (~/.cache/kl-fixes-review/verify.md: the ten findings fixed, main against X identical; four new, 2 minor and 2 nit, plan §26.1 "The verification's findings"), all fixed with regression tests: **X16** 7a3e19c (N1: the `drop(x);` fix asks the loans whether a move of the local conflicts with a view still in use, through marker events in the borrow graph and loans.rs `allowed_moves`; N2: no fix before `z = v` where a local or parameter named `drop` hides the prelude's), **X17** c809e9f (N3: `Self.clone` in `impl<T> S<T>` says "`T` isn't `Clone`" with U's fix adding the bound; an instance's reason in words), **X18** 9fe8abc (N4: klc doc gives no "Automatic" for a type klc refuses at its declaration), **X19** (docs). Comparison rerun: IR without `-g` 0 differences in 1947 builds, tests/fail as before. Counts: `cargo test` 5722/5722 and 114 unit tests, debug and release; vscode-test 62 + 13 + 53, all passing. Board (891741f): Linux 646/646 normal and checked, the board's klc 89/89, bare metal 10/11 (reaction needs a person), /usr/bin/klc updated. X20: NIT R1 (a doc comment). Open: NIT R2 (klc doc's "Automatic" for a type holding a refused type, in programs klc build refuses). Decided by Claude, approved by Graham on 2026-11-26: XD12 the loans asked through a marker event (not `reads_local` extended through view sources), a marker made more than once allowing the fix only if every copy does; XD13 no "Automatic" section at all for a refused type. Merged 47933bd |

## 1e. Chosen next: automatic drop (Graham, 2026-11-25, evening)

Graham, after the explanation of how RAII would work in Kl: "Build and
implement overnight now". Milestone **A** (automatic drop at scope end),
same route as U and W: the design first (plan §27), an independent Opus
design review, the build, two reviews of the build, fixes, verification,
the board, then merge. His answers before the unattended stretch:

- **Always on** for every program (no opt-in attribute).
- **`free` stays shallow**; `drop(x)` stays the deep early release.
- **Temporaries dropped at the end of their statement** (Rust's rule).
- **The raw-pointer risk** (`unsafe` code or C keeping a raw pointer into a
  local owner past its scope): a **warning** where a drop follows such an
  escape, with a `forget(x)` quick fix; every program in the repository
  checked and fixed.
- **The governing rule**: every program whose owners are all moved (freed,
  dropped, returned, stored) on every path keeps its IR hash; any other
  IR change must be an inserted drop fixing a leak, listed per program.
  Behaviour (output, exit status) of leak-free programs unchanged (as
  reworded after the core verification, decided by Claude, approved by Graham
  on 2026-11-26: of programs leak-free on main *whose values with a user `Drop`
  are all moved or dropped explicitly*; a `Drop` value main never dropped
  now runs its `drop`, RAII's point; none in the repository; plan §27,
  §27.19).
- **The guide teaches RAII**: chapter 6 presents automatic drop first,
  with `free`/`drop`/`defer` as early release; other examples lose
  needless `free`s where that makes them clearer; the test programs keep
  theirs.
- **Decisions overnight**: decided by Claude (the safest option, Rust's
  where it has one), marked "for Graham to review", and continue (all approved by Graham
  on 2026-11-26).
- **Graham, 2026-11-26**: every decision A marked "decided by Claude, for
  Graham to review" (plan §27.16, §27.17, §27.19, §27.20: AD1–AD59, M1,
  M1-b, the refusals listed in the guide's "Programs from before automatic
  drop") **approved** as it stands.
- **Merge and push** after the reviews and the board; update /usr/bin/klc,
  the guide page and the extension. Then stop.

| # | Milestone | Status |
|---|---|---|
| A | Automatic drop at scope end (RAII): owners dropped deep at the end of their scope on every exit, in reverse declaration order; a move cancels the drop; assignment drops the old value; temporaries at the end of the statement; partial moves drop the rest; `forget(x)`; views can't outlive the drop; user `Drop` runs automatically; plan §27 | **done** 2026-11-26, merged 1f670af; the board (d922b91's kits): Linux 692/692 normal and checked, the board's klc 91/91, bare metal 10/11 (reaction needs a person), board-check --boot 17 PASS, /usr/bin/klc updated; every_print failed once on 8d9ce5c's kits and passed 30/30 rerun (a timing race in the test, flaky). Built on branch `autodrop` (A1 d178414 `forget`, E0509, `let _`, exit ids; A2 c9eb874 drop events, the analysis, the loans, lifetime extension; A3 281421f the plans written into the tree, D23's warnings gone; A4–A6 3f01a61 the code, the escape warning, the tools; A7 the guide, README, plan §27.18; A8 the check and the kits). **The core review of A as built** (2026-11-26, ~/.cache/kl-autodrop-review/built/core.md: 1 blocker, 4 major, 1 minor, 1 nit) **fixed**, with the tools review's D2 and MINOR 8 (plan §27.19): A8 1cb0c8e B1 (deferred statements and drops interleaved at a `return` and the body's end in the graph), A9 cfa0375 M1 (a store through a raw pointer drops nothing), A10 114ca33 M2 and MINOR 8 (the list loop only where it keeps the order, through field structs), A11 af7179e M4 (a local's value in flight dropped at an early exit), A12 cc4188c N1 and T1 (live flags through a whole binding and `swap`; Rust 2024's `if let` rescope, reverted in A17), A13 0534d3c D2 (a raw slice takes an owner temporary), A14 6a1a9e6 M3 (owners lent out of an `if`/`match`/block live as the construct's value; extension through branches), A15 6e0c03e the docs; A16 2a7e634 the merge of `autodrop-tools` (the tools review's fixes, plan §27.20); A17 T1 declined (the rescope reverted: an `if let`'s scrutinee's temporaries live to its statement's end, so programs main accepts aren't refused); the 3,270-build comparison on the merged head: none refused, IR changed from A's in 2 programs only (unsafe_list and the guide's ch 6 L869, by M1). Decided by Claude, approved by Graham on 2026-11-26: AD51 raw stores are `ptr::write`, AD52 the loop only where the order holds, AD53 lent owners kept in hidden locals, AD54 locals in flight, AD55 T1 declined (Rust 2024 drops an `if let`'s scrutinee's temporaries before its `else`, which refuses programs main accepts; Kl keeps the statement's end); after the verification (A18, A19; plan §27.19's "The verification's findings"): NB1 (a block's local read in place after its drop) fixed, M3-r (a field of a temporary lent out of a branch) and NM1 fixed, AD58 a warning at a writable view of owning memory made from a raw pointer (M1-b), AD59 the governing rule's behaviour half for programs whose `Drop` values main moved or dropped; the tools verification's N1, N2 and MINOR 5 leftovers fixed; after the second verification (A21): NG1 (NB1's hidden local at a scalar instance of generic code gave invalid IR) and NN1 (no AD58 warning at a view cast back to raw) fixed; after the third (A23): N3 (a false checked live-zero report for a hidden temporary a branch didn't fill) fixed, AD56 `swap` exchanges live flags, AD57 raw slices take owner temporaries. After the fixes and the merge: `cargo test` 6012/6012 and 131 unit tests, debug and release; editors/vscode-test 62 + 13 + 53. Before them: `cargo test` 5841/5841 and 129 unit tests, debug and release; editors/vscode-test 53/53 (extension 0.8.0). The governing-rule check (plan §27.18, its counts as the tools review corrected them): of main's 654 programs, 565 identical IR and diagnostics (490 that build, 71 that both refuse, 4 of the 5 `--lib` programs), none refused, 7 with new warnings only, 82 whose IR changes only by inserted drops (74 listed with their reasons: 26 through os.File's `read_line`/`read_rest` only, leaks fixed, error paths, values empty at run time, drops after a panic; and main's versions of the 8 programs A gives `forget`); 16 programs main can't build (A's versions of those 8, 8 new tests). Outputs and exit statuses unchanged and no leak report higher in §27.18's behaviour check (the checked-only programs aside), for the sources as A changed them: main's own methods_receiver_forms (leak-free on main) aborts under A with a double free, the case §27.6 names, which A's version fixes with `forget(b)` and the escape warning flags. New decisions while building, decided by Claude, approved by Graham on 2026-11-26 (plan §27.16): AD40 a `let` pattern's `_` parts dropped at the block's end, AD41 one error per loan (none of the eight predicted tests/fail changes), AD42 drops after the returned view's use in the graph, AD43 the escape warning follows views by their form, AD44 `alloc` non-zero for the all-zero warning, AD45 the checked report's scope, AD46 lists through `Option<box T>` and enum payloads, AD47 `drop` and `forget` highlighted, AD48 `#[allow(...)]` on enums, AD49 a binding of an empty part holds nothing, AD50 a `Drop` type's literal is never empty. Before that: the design written on branch `autodrop` (from main edd4826; plan §27, A0), for the independent design review; nothing built. Its numbers come from a scan of every program with an instrumented copy of klc (not committed): of the 558 programs that compile, 487 keep their IR (464 with every owner moved on every path, 23 more through the refinements: a `match` arm's variant, known-empty values, null tests), 71 get drops (19 leak today; about 48 leak-free ones change IR by drops on untested error paths, of values empty at run time, or after a panic, each to be listed, AD3); no accepted program is refused by the drop as a use; one real double free under A (run/methods_receiver_forms, fixed with `forget`). **Decided by Claude, approved by Graham on 2026-11-26** (plan §27.16 has the reasons): AD1 the empty value as the drop flag (written back only at moves reaching a dynamic drop), AD2 elaboration per exit, AD3 the governing rule read as "inserted drops only", AD4 assignment stores then drops the old value, AD5 Rust 2024's temporary scopes, AD6 narrow lifetime extension, AD7 `let _ = e` binds nothing, AD8 E0509 (no moving out of a `Drop` type), AD9 a raw pointer from an owner temporary takes its ownership, AD10 the escape warning's rule, AD11 `forget`, AD12 no warning for a shallow `free`, AD13 no `Drop` for `os.File` yet, AD14 globals never dropped, AD15 one error per mistake, AD16 freeing drops refused in handlers, AD17 hover only, AD18 drop locations, AD19 D23's warnings go, AD20 partly moved boxes, AD21 where the decision is made, AD22 `KLC_DUMP_DROPS`, AD23 parameters last, AD24 temporaries in reverse, AD25 no drops after a panic, AD26 extension 0.8.0, AD27 `forget` fixes in the repository, AD28 leak demos through `forget`, AD29 per-arm variant knowledge. **Design review** (2026-11-26, ~/.cache/kl-autodrop-review/design-review.md: 2 blocker, 2 major, 8 minor, 6 nit; plan §27.17): every finding answered in **A0b**, the scan rerun with the review's rules (still 0 programs refused, none moving out of a `Drop` type, none freeing in handler code; 487 identical, 71 with drops). New, decided by Claude, approved by Graham on 2026-11-26: AD30 a warning at a literal that can make a live all-zero value of a `Drop` type (`#[allow(all_zero_drop)]`; 7 test programs), AD31 a checked-build report of a live all-zero value at its automatic drop (W's rule kept; Rust's live flags left for later), AD32 a drop that may run a `Drop` is a call (B1), AD33 temporary receivers are temporaries (M2), AD34 owners in flight dropped at an early exit, AD35 a guard is a temporary scope and creation dominates every drop (B2), AD36 `raw_sources_of`, AD37 lists dropped in a loop, AD38 checked panics name what was being dropped, AD39 lldb steps over the drop helpers. **AD3 kept and flagged as a departure from the letter of the governing rule, for Graham** (approved 2026-11-26) |

## 1f. Chosen next: generic traits (Graham, 2026-11-30)

Graham, after the explanation of what generic traits give (operators,
conversions and `for` on user types, at no run-time cost): "draft it as
the next milestone and start work". Milestone **I** (generic traits,
associated types and constants, `where`; plan §28), same route as U, W and
A: the design first, an independent Opus design review, the build, the
reviews of the build, fixes, verification, the board, then the merge.

The scope, decided by Claude when drafting, for Graham to review (he can
change it before the build starts):

- **The language**: generic traits (`trait From<T>`, several `impl
  From<T> for S` with different `T`), default type parameters (Rust's
  `Add<Rhs = Self>`), associated types (`type Item;`, `Self.Item`,
  `T.Item`, bounds `Iterator<Item = u8>`), associated constants (`const
  ZERO: Self;`), `where` clauses, and the qualified form for ambiguity
  (Rust's `<T as Trait>::f`, in Kl's spelling).
- **The library** built on them: the operator traits (`Add`, `Sub`,
  `Mul`, `Div`, `Rem`, `Neg`, `Not`, the bit and shift operators, the
  `...Assign` forms, `Index`/`IndexMut`), so `+`, `[]`, `+=` work on user
  types; the conversions (`From`/`Into`, `TryFrom`/`TryInto`); `Iterator`
  (with `for x in v` over a user type, and closure-free adapters and
  consumers the design chooses); `lib/fixed.kl`, a Q16.16 `Fixed` type
  with operators and conversions, and an example comparing it with f64 on
  the emulator.
- **Unchanged**: every operator, conversion and `for` on built-in types
  lowers exactly as before.
- **Not in I**: `dyn Trait`, closures and the adapters that need them
  (`map`, `filter`), a growable `Vec`, `sort<T: Ord>`, `Default`, `Hash`.
- **The governing rule** (as W's and A's): no program that compiles today
  is refused or changes behaviour, and every tests/ir.sums hash stays
  unchanged; any exception is listed per program with its reason.
- **Decisions while building**: decided by Claude (the safest option,
  Rust's where it has one), marked "decided by Claude, for Graham to
  review", and continue.
- **Merge and push** after the reviews and the board tests, without
  waiting for Graham (Graham, 2026-11-30: "go ahead and merge without me
  after the board tests"); update /usr/bin/klc, the guide page and the
  extension.
- **I-b straight after I-a merges** (Graham, 2026-11-30: "do I-b straight
  after I-a merges, you will be unattended for a while"): the same route,
  merged after its board tests.
- **Unattended** (Graham, 2026-11-30): flashing the FPGA and pushing to
  any of the repositories on this machine, if needed, without asking.
- **Approved** (Graham, 2026-12-01: "approve all", on the supervisor's
  summary with its recommendations): every decision marked "decided by
  Claude, for Graham to review" in milestone I: ID1–ID49, IB1–IB53,
  IF1–IF26, IT1–IT18, IB-T1–IB-T12; the departure IF14/IF15 (views a call
  returns, and `swap` with one, borrow the whole source, as Rust's);
  invariant 1's kinds (i)–(iv) for I-a-syntax programs; the budget's
  limits (128 instances of a function on a chain, 400,000 cost units,
  fatal) and the associated-type depths (16, 4 where they branch); I's
  libraries loaded with every program (+0.75 s on the board, 1.4%); the
  verification loops stopped after I-a's fifth and I-b's third rounds.
  Recorded as later work, not started: closing main's two-phase loan hole
  (§2) as a small milestone of its own, before klc ever emits `noalias`
  (**done** 2026-12-01 as LH, plan §29; merged eb643e0. Board: Linux
  798/798 normal and checked, the board's klc 97/97, bare metal 11/12,
  board-check 19 PASS, /usr/bin/klc updated);
  loading lib/iter.kl only when a program iterates; a way to raise the
  budget's limits; borrowing iterators and `IntoIterator` (with views in
  structs), blanket `impl`s and `DoubleEndedIterator` (with `dyn Trait`
  and closures).

| # | Milestone | Status |
|---|---|---|
| I | Generic traits, associated types and constants, `where`; the operator, conversion and iterator traits; `lib/fixed.kl`; plan §28 | **done** 2026-12-01 (I-a and I-b merged). **I-a merged** 2026-11-30 (from `gtraits-tools` f976f5d, plan §28.18 "I-a, the end"): board Linux 754/754 normal and checked, the board's klc 95/95, bare metal 11/12 (reaction needs a person), board-check --boot 19 PASS; libraries' cost on the board +0.1 s of a 46.8 s hello build (0.3%); merged c37e466 and pushed; /usr/bin/klc on the board updated (fixed_basic runs there); extension 0.9.1 installed; guide page version 27. **I-b built** (iteration, steps I7–I8, branch `iter` from `gtraits-tools` f976f5d; plan §28.21): I7 0ea6aaf (the prelude's `Iterator`, lib/iter.kl's adapters, `Peekable`, `IntoIter`/`BoxIter`, `iter.Sum`/`iter.Product` and `Fixed`'s; ranges and the number types built in; `for` over iterators, views and boxes of them; `into_iter()`; iterators never `Copy`; `step_by` outside a `for`; hover on a `for`'s `in`, `Item = ` completion, the hidden-prelude messages), I8 (the guide's chapter 12 "Operators, conversions and iterators" and chapters 3, 6, 10, 21, 22, README, extension 0.10.0, board-native's run list); `cargo test` 6682 passed, 0 failed, and 148 unit tests (release) and the same (debug), vscode-test 79 + 13 + 53; the governing-rule check against I-a: 1032 programs, 6249 builds, 0 newly refused, IR differing only for programs using lib/fixed.kl by one type declaration (IB24), diagnostics differing for 12 refused programs (the libraries' list, range_value_errors); a generated corpus of 396 programs (3564 builds): 0 newly refused, 0 IR differences. Decided by Claude in the build, for Graham to review: IB13–IB29 (plan §28.21; IB13 a trait method's `where` on `Self.Item` is its own, a design gap; IB14 the number types' `sum` through a Kl loop so A drops the iterator; IB15 an `f64` sum from -0.0, as Rust's). **Core review of I-b** (2026-11-30, ~/.cache/kl-iter-review/core.md: 0 BLOCKER, 3 MAJOR, 2 MINOR, 4 NIT): **fixed** in Ib-f1–Ib-f5 (ac683bc a method's own `where` bounds in force for every pass, so I-a's programs with `where Self.A: Copy` compile again; 383311f an `impl`'s method can't require more than its trait's, Rust's E0276, and `where Self.Item: Ord` in an override; 1062587 klc's implementations of I's traits as function values; 0499642 `for x in &b`, deep chains reported once, internal names in messages, a range's O(1) `nth`; Ib-f5 the plan, §28.21 "The core review's fixes"). Decided by Claude, for Graham to review: IB30–IB37 (IB31 refuses a stricter `where` also in a program's own trait: an exception to the governing rule, I-a accepting and then mishandling such programs; IB33 a `where` on an `impl`'s own parameter stays the `impl`'s). `cargo test` 6728 passed, 0 failed, and 150 unit tests (release) and the same (debug); the comparison against I-a and the corpus unchanged but for the review's programs. **Verification of the core fixes** (2026-11-30, ~/.cache/kl-iter-review/core-verify.md: 0 BLOCKER, 5 MAJOR, 1 NIT): **fixed** in Ib-f6–Ib-f8 on `iter` (fast-forwarded to iter-tools 15e29b8): a method's own `where` gives its projections' associated types (I-a programs with `where Self.A: It` compile and run again), the E0276 test follows supertraits and doesn't prove an override from its own assumption, a `where` on a type holding a shared parameter is its method's own; IB13 and IB31 kept as Rust's, their I-a-syntax changes listed in invariant 1 (decided by Claude, for Graham to review: IB38–IB42). Against main before I (0060a90): 0 refused, 0 IR differences. `cargo test` 6776 passed, 0 failed, and 153 unit tests (release) and the same (debug). **Second verification** (2026-12-01, ~/.cache/kl-iter-review/core-verify2.md: 0 BLOCKER, 4 MAJOR, 1 MINOR, 1 NIT): **fixed** in Ib-f9–Ib-f10 (a `where` may name the projection an earlier predicate gives, also an inherent `impl`'s; E0276 decided with the trait method's predicates assumed, so `impl`s count; recursive associated types 16 levels deep and an error past them, never a lowering panic; notes for a method's own assumptions); decided by Claude, for Graham to review: IB43–IB48. `cargo test` 6811 passed, 0 failed, and 153 unit tests (release) and the same (debug). **Third verification** (2026-12-01, ~/.cache/kl-iter-review/core-verify3.md: 0 BLOCKER, 3 MAJOR, 3 MINOR, 2 NIT): **fixed** in Ib-f11–Ib-f12 (a `where` chain's copies in linear time; E0276 through the trait's bindings; a too-deep projection an error only in what the build lowers, invariant 1 (iv); an inherent `impl`'s `where` first and a `where`'s predicates in any order; a leaf associated type doesn't branch, and the error names the limit and the program's trait; notes and spans); decided by Claude, for Graham to review: IB49–IB53. `cargo test` 6859 passed, 0 failed, and 155 unit tests (release) and the same (debug). **Tools review of I-b** fixed in Ibt1–Ibt11 (plan §28.22; decided by Claude, for Graham to review: IB-T1–IB-T12). **I-b, the end** (plan §28.22 "I-b, the end"): final tree `iter` 1e6a45d; board Linux 794/794 normal and checked, the board's klc 97/97, bare metal 11/12 (reaction needs a person), board-check --boot 19 PASS; libraries' cost on the board +0.75 s of a 51.1 s hello build (1.4%, under ID48's 2%). Merged 2484769 and pushed (`cargo test` release 6859/6859 and 155 unit tests on the merge); /usr/bin/klc on the board updated (gtraits_iter runs); extension 0.10.0 installed; guide page version 28. **I-a built** on branch `gtraits` (plan §28.18): I1 be1b3e5 (declarations), I2+I3 7bab7e8 (checking, monomorphization, B1, operators, M2), I4 c775e4c (conversions), I5 7170ab4 (lib/fixed.kl, fixed_vs_f64, the measurement), I6 (tools, docs: the guide's new chapter 12, chapters renumbered 13–22, extension 0.9.0); `cargo test` 6318/6318 and 134 unit tests (release), vscode-test 62 + 13 + 53; the governing-rule check: 949 of main's programs, 5,763 builds, 0 IR differences, 0 newly refused, diagnostics differing for 16 refused programs (invariant 1's kinds, listed in §28.18); to be reviewed, then the board (kits built), then I-b. Decided by Claude in the build, for Graham to review: IB1–IB12 (§28.18). **Core review** (2026-11-30, ~/.cache/kl-gtraits-review/built/core.md: 1 BLOCKER, 0 MAJOR, 4 MINOR, 5 NIT): **fixed** on `gtraits` in Ia-f1–Ia-f8 (a9845b0 the expansive-cycle test weighs B1's undecided edges by depth and known heads, so the review's rec7.kl gets main's errors at once, and an instance budget of 1000 per function / 20,000 in all; 5d093ab nested index writes; 82b315b `index_mut`'s view in use in `c[i] op= v`; ae54596 `x.into()` under `where U: From<T>`; 1028062 associated constants dividing by zero refused at compile time; 169e237 NITs 1, 3, 5; 7e8a985 `Fixed` prints a tie to even (NIT 4, 10 IR hashes of fixed programs change); Ia-f8 docs; plan §28.19), NIT 2 left to the tools review's agent. `cargo test` release 6371/6371 and 134 unit tests, debug 6371 and 134 likewise; vscode-test 62 + 13 + 53; the governing-rule check rerun: 5,694 of 5,763 builds identical, 0 IR differences, 0 newly refused, diagnostics differing for 15 refused programs. Decided by Claude, for Graham to review: IF1–IF8 (§28.19: the weighted test, the budget's numbers, MINOR 2 refused as Rust does, `Into` by rule only under a `From<T>` bound, constants checked not folded, ties to even, trait constants not array lengths, NIT 1's help in invariant 1). Found: main's own two-phase hole through `&*call()` (§2). **Verification of those fixes** (2026-11-30, core-verify.md: 0 BLOCKER, 2 MAJOR, 4 MINOR, 2 NIT): **fixed** in Ia-f9–Ia-f14 (c48cf07 the expansive-cycle test follows bounded type skeletons, so adapter compositions of any written depth are accepted with Rust's output, and the budget counts only recursion through a cycle that may grow, 256 instances and 200,000 expressions per recursion, so no program main accepts is ever counted (acyc10 compiled again); 2038514 `x.into()` modelled as `U.from(x)`; b96dcc0 places rooted at `index_mut`'s result; b5b0ebe `where W<X>: T` for traits without parameters; 3febd5b the NITs; plan §28.19 "The verification's findings"). `cargo test` release 6418 passed, 0 failed, and 134 unit tests; debug the same; the governing-rule check unchanged (5,694 of 5,763 identical, 0 IR differences, 0 newly refused). Decided by Claude, for Graham to review: IF9–IF12. **Second verification** (2026-11-30, core-verify2.md: 2 BLOCKER, 3 MAJOR, 3 MINOR, 2 NIT): **fixed** in Ia-f15–Ia-f20, following the supervisor's rulings (15b8d43 the expansive-cycle test is main's over the decided edges, and a global recursion budget, 128 calls deep and 400,000 expressions, fatal, catches growth through calls on type parameters and associated types: the skeleton test is gone; 4f2fb6a a view a call returns is an opaque loan of its source, a use after free main also accepted, and `swap` refuses two views one of which a call made, a double free; 2bac977 boxes in user-indexed elements; e847c43, e395319 the NITs; plan §28.19 "The second verification's findings"). `cargo test` release 6467 passed, 0 failed, and 134 unit tests; debug the same; the governing-rule check unchanged (0 IR differences, 0 newly refused). Decided by Claude, for Graham to review: IF13–IF16 (IF14 refuses main programs that hold a field of a call's returned view across a write: a soundness exception, none in the repository). **Third verification** (2026-11-30, core-verify3.md: 0 BLOCKER, 1 MAJOR, 3 MINOR, 1 NIT; IF14/IF15 found sound and matching rustc on 1,362 generated programs): **fixed** in Ia-f21–Ia-f25 (a5ab444 the budget's depth per function, as rustc, and its cost cap worded as a size limit, the type-size backstop fatal in counted recursion; 73e23ab automatic drops get `drop(x)`'s edges, on main too: a 6-line program hung klc; d6f0631 `append` through `index_mut`; the IF14/IF15 exception reworded honestly: it refuses sound main programs too, accepted by main only by a field-index accident, as rustc refuses them; plan §28.19 "The third verification's findings"). `cargo test` release 6492 passed, 0 failed, and 134 unit tests; debug the same. Decided by Claude, for Graham to review: IF17–IF19, and IF14/IF15 as reworded (a departure from the governing rule beyond unsound programs). **Fourth verification** (2026-11-30, core-verify4.md: 0 BLOCKER, 2 MAJOR, 1 MINOR, 1 NIT): **fixed** in Ia-f26–Ia-f29 (d2bccb0 the budget's per-function counts in O(1) through a persistent map, a fixed cost per instance, cost counted only for repeats; febef89 the automatic drops' edges from the drop plans, judged after them, so a `Drop` that forgets or moves a bigger value compiles as on main; c0b3c39 `append`'s single error; plan §28.19 "The fourth verification's findings"). The claim "no main program is counted" is weakened (IF21): a main program whose recursion is closed by an automatic drop of a parameter's value is counted where a chain repeats a function round it, and none is known to meet the limits. A generated corpus of 600 `Drop`/move/`forget` programs: main accepts 369, I all with main's IR. `cargo test` release 6516 passed, 0 failed, and 134 unit tests; debug the same. Decided by Claude, for Graham to review: IF20–IF22. **Fifth verification** (2026-11-30, core-verify5.md: 0 BLOCKER, 2 MAJOR, 3 MINOR, 1 NIT): **fixed or recorded** in Ia-f30–Ia-f35 (ca024c0 automatic drops refuse nothing statically, only marking cycles the budget counts: gap1, u1, u3, g16 and the 19 generated programs compile as on main; 138671e the budget's unit named, 8 per instance; 2f4817a projection parameters looked up in O(1), long_16000_0 0.66 s from 28 s; the uncounted first pass and the fatal depth backstop recorded; plan §28.19 "The fifth verification's findings"). Corpora: 300 (verification) + 600 (mine) generated `Drop` programs, every main-accepted one with main's IR. `cargo test` release 6562 passed, 0 failed, and 134 unit tests; debug the same. Decided by Claude, for Graham to review: IF23–IF26. Not done or in part: the language server's projection hover, completion, rename and signature help, the new quick fixes but `impl Into`→`From` and `const`→`let`; klc doc's rule-(c) listings; XD6's error for naming `ops` under a program's own ops.kl; the literal rule through a generic function's bounds. Before that: the design written (I0, plan §28; branch `gtraits`, worktree ~/Documents/src/kl-gtraits), for the independent design review. In short: Rust's forms in Kl's spelling (`trait From<T>`, `Add<Rhs = Self>`, `type Item;`, `Self.Item`/`T.Item`, `Iterator<Item = u8>`, `<T as Trait>.f`, `where`); projections on parameters as hidden "projection parameters"; overlap by unification of the trait's arguments; operators through lib/ops.kl only where main refuses today (built-in operands keep main's code); `From`/`Into`/`TryFrom`/`TryInto` in the prelude with `Into`/`TryInto` as built-in rules (no blanket `impl`s); `?` converting with `From` only where the error types differ; `Iterator` in the prelude, adapters and `Sum`/`Product` in lib/iter.kl, `for` over any iterator, ranges as built-in iterators; items are values (no views: Kl's views can't be stored in a struct); lib/fixed.kl (Q16.16) with examples/fixed_vs_f64.kl and tests/hw/fixed_cycles.kl. **Decided by Claude, for Graham to review** (plan §28.16 has the reasons): ID1 Rust's spelling with `.`; ID2 associated constants written `let NAME: T` (Kl's constant), not `const`; ID3 inherent associated constants too (`Fixed.ONE`); ID4 associated types without defaults or parameters, storable; ID5 projection parameters; ID6 `where` on functions and `impl`s only, on parameters and projections; ID7 no bounds on a trait's parameters; ID8 an `impl`'s parameters still exactly `Self`'s; ID9 no projections in struct fields; ID10 overlap by unification, bounds ignored; ID11 `impl` selection by arguments, expected type, then the one candidate (Rust's), integer literals take the one integer candidate; ID12 no user blanket `impl`s, `Into`/`TryInto`/`From<T> for T` built-in rules; ID13 a built-in implementation of I's traits found last in method lookup (no existing call becomes ambiguous); ID14 prelude/`ops`/`iter`/`num` placement, loaded with every program, yielding to a program's own modules; ID15 `PartialEq`/`PartialOrd` stay without parameters; ID16 built-in operator implementations exactly main's operators, no built-in `Index`, no `Add` for String; ID17 `+=` needs `AddAssign` (no fallback); ID18 user operators evaluate as method calls; ID19 `IndexMut` only where written; ID20 `?` with `From`; ID21 Rust's lossless `From` list, `TryFrom` between all integers with `num.TryFromIntError`; ID22 the adapters and consumers, `i64` counts; ID23 `for` over iterators and writable views of them, no `IntoIterator`; ID24 ranges as iterators, main's `for` adapters kept, `rev()` only in `for`, an exhausted `RangeInclusive` is `1..=0`; ID25 `Trait<Self,Args>.m` symbols; ID26 associated constants inlined per instance, never array lengths; ID27 projection cycles and depth errors at declarations; ID28 a new guide chapter 12; ID29 `Fixed`'s arithmetic and printing; ID30 the measurement's committed test prints booleans; ID31 the orphan rule's third case (a `Self` from elsewhere, the first struct-or-enum argument local); **ID32 build it in two parts, I-a (language, operators, conversions, `Fixed`) and I-b (iteration)**; ID33 the missing-items fix leaves types and constants without values; ID34 supertraits with arguments; ID35 defaults in bounds, inferred in calls; ID36 operators need no `use ops;`. **Design review** (2026-11-30, ~/.cache/kl-gtraits-review/design-review.md: 1 blocker, 3 major, 14 minor, 6 nit): every finding answered in **I0b** (plan §28.17), all fixed, three partly (m2: a receiver literal stays `i64`; m4: no way yet to name a library a program's module hides; M2: per-instance handler checks for I's traits only), following the supervisor's rulings. Revised, decided by Claude, for Graham to review: ID6 `where` on any type holding a parameter; ID9 adapters buffer items through an item parameter (`Peekable<I, T>`); ID11 bindings feed inference, Rust's `i32` literal fallback; ID13 rule-made implementations and `into_iter` rank last too, hover names the trait; ID21 `TryFrom<T> for T`; ID22 `peekable`; ID23 `for` over a `box` of an iterator; ID31 Rust's orphan rule (any local argument; Kl's modules are acyclic). New: ID37 the expansive-cycle test's per-method trait edges, cycles needing an "every `impl`" edge left to the backstop (main's refused p6b.kl accepted, listed); ID38 iterators are never `Copy`, ranges stay `Copy`; ID39 `into_iter()` on `[dyn]T` and `box []T`; ID40 I's traits followed per instance in handlers; ID41 a number first operand always gives main's hint; ID42 the new prelude names hideable, a program's own `ops.kl`/`iter.kl`/`num.kl` hiding the library as X6; ID43 trait constants may have built-in names, variants win; ID44 constants can't call code, cycles refused, paths through associated types; ID45 repeated bounds merge; ID46 lifetime extension through a user index; ID47 `Sum`/`Product` built in for the number types; ID48 the front-end cost measured on the board with a 2% threshold; ID49 `index_mut` for writes to any place rooted at an index. |

## 1g. Chosen next: the bigger Rust features (Graham, 2026-12-01)

Graham (2026-12-01): "go ahead and fix the loan hole, and then move on to
the bigger rust features", asking first whether closures need work. The
supervisor's answer and order (decided by Claude, for Graham to review;
Graham may reorder):

- **The loan hole** (§2, plan §29): branch `loanhole`, merged first.
- **J: closures** (plan §30): closures that capture by copy or move, the
  `Fn`/`FnMut`/`FnOnce` traits over milestone I's generic traits, and
  what they unlock: `map`, `filter`, `fold`, `any`/`all`, `find`, ... on
  iterators, `Option`/`Result` combinators, `sort_by`. A (automatic drop)
  answered the old question of who frees a closure's environment (§2,
  "Capturing closures"). **J0** (branch `closures`): the design, plan §30,
  for the independent design review; decisions JD1–JD24 decided by
  Claude, for Graham to review: value closures and second-class view
  closures (the brief's (b), on Kl's tuple-of-views rules), call-only
  parameters inferred, the capture rule (copy a `Copy` `let`, view a
  `var`), `move` contextual by a token scan, J's methods found last, J's
  library loaded only when named, a split into J-a (the language) and
  J-b (the library); `impl Trait` in return position recommended as a
  short milestone after J (JD21). **J0b**: the design review's answers
  (plan §30.16: 1 BLOCKER, 7 MAJOR, 5 MINOR, 4 NIT, all answered):
  captured views read-only in every body, view closures passed by value,
  no two-phase captures (JD9 withdrawn), result-only parameters for `()`
  results, forwarding through call-only parameters, rule 2 over every
  mention, `move` never offered to a closure writing a `var`, 16-byte
  copies, `str` sorts; JD25–JD37. For Graham (JD32): the lazy-adapter
  limit stays in J; recommended next after J-b, adapter instances that
  hold a view closure second-class (V's first step), rather than all of V
  before J-b. **J0c**: the design verification's answers (plan
  §30.16; 0 BLOCKER, 1 MAJOR, 4 MINOR, 3 NIT): a closure's type holds only
  the parameters its captures and signature use, calls through a view
  pass the view, J's instance kinds in U's D19 recheck, result-only for
  trait methods, view closures callable without `var`; JD38–JD43. Both
  reviewers favour (b) after J-b, designed as V's first step with V's
  model sketched up front and view-holding fields read-only after
  construction as a checked rule. **J-a built** (branch `closures`, plan
  §30.17): J1 6d93f60 (the syntax), J2 ec23f86 (types and calls), J3
  e6e017d (ownership: view closures, call-only and result-only
  parameters), J4 (the tools and docs: hover, signature help, definition,
  quick fixes, klc doc's closure parameters, DWARF captures and
  kl_lldb.py, the grammars, VS Code 0.11.0, the guide's chapters 4, 6, 7,
  10, 11, 21, 22, README). New decisions JD44–JD53, decided by Claude, for
  Graham to review (plan §30.17). The corpus: 532 programs against rustc,
  no output difference. **J-a's reviews** (core: 3 BLOCKER, 3 MINOR, 2
  NIT; tools: 5 MINOR, 5 NIT; plan §30.18): main (eb643e0, LH) merged
  into `closures` (cd55ad8); every finding fixed in Ja-f1–Ja-f7 (the
  blockers: loans and static `str`s through a view closure's captures in
  its body, and closures sharing one body across instances when they name
  a type parameter only through a call's type arguments). New decisions
  JD54–JD55, decided by Claude, for Graham to review. **The
  verification** (0 BLOCKER, 1 MAJOR, 2 MINOR, 2 NIT): fixed in
  Ja-f9–Ja-f11 (a view closure's captures apart in its body; every value
  use of a captured writable view a write; the `let`/`var` quick fixes
  compile where offered); JD56. **The second verification** (1 BLOCKER,
  2 MINOR, 1 NIT): the BLOCKER a use after free Ja-f9 brought, a view
  closure holding two copies of one view as apart captures; plan §30.18's
  claim that the closure checked its captures against each other was
  false, and is corrected there. Fixed in Ja-f13 (a view closure's
  captures checked apart where it is made, as a call's view arguments;
  the verification's a1–a15 and 21 aliasing-form probes refused, each
  refused by rustc) and Ja-f14 (an inner `Fn` closure reading a captured
  writable view leaves the outer `Fn`; a writable view taken out of a
  captured tuple is a write; `let n = n;` not offered after a writable
  slice); JD57–JD58. Main's tuple hole (§2) is recorded, not fixed. **The
  third verification** (0 BLOCKER, 0 MAJOR, 2 MINOR, 2 NIT; Ja-f13 held
  against ~70 probes): fixed in Ja-f16 (a captured `Fn` closure called or
  copied is a read; capture errors name both captures and their uses, and
  aren't reported twice); JD57's cost (`self` or `p` captured beside a
  view taken from it, refused where Rust accepts) kept by the
  coordinator's ruling, recorded in plan §30.18 and the guide's Known
  limitations with a workaround in the help: later work with V
  (per-field captures). **The fourth verification** (narrow, 0 BLOCKER,
  0 MAJOR, 1 MINOR): a copy of `F: FnMut() + Copy` counted as a read;
  fixed in Ja-f18 (checker only; a copy of a type parameter bounded
  `FnMut`/`FnOnce` is a write, as JD42 has it; Rust's acceptance of the
  template alone recorded as the cost). **Merged** c9d5e12 (2026-12-01)
  after the board tests (kits from e8d030f; Ja-f18 is checker-only, no
  tests/ir.sums line changed): Linux 846/846 normal and checked, the
  board's klc 97/97, bare metal 11/12 normal and checked (reaction needs
  the button), board-check 19 PASS; /usr/bin/klc is Ja-f18's. Next: J-b
  (J5–J7, the library). **J-b built** (branch `closures-lib`, plan §30.19): `Iterator`'s
  21 methods that take a function and lib/iter.kl's 9 adapters (found
  after every trait's method), `Option`'s and `Result`'s 22 combinators,
  lib/slice.kl's stable in-place sort (`sort`, `sort_by`, `sort_by_key`,
  the `unstable` names, `str` elements) and `retain`, `fetch_update`;
  J's Kl code loaded only for a program naming it; the lazy adapters'
  view-closure limit (JD32's (b) next) with §30.6.6's helps. New
  decisions JD59–JD66, decided by Claude, for Graham to review.
  The governing-rule check (main's klc against J-b's over 1181 programs,
  7191 builds): 0 newly refused, 0 IR differences, 0 output differences
  (677 run), diagnostics different only for 4 of main's tests/fail
  programs, in invariant 1's kinds; tests/ir.sums only added to (25
  lines). The corpus (1162 programs against rustc): no output difference,
  every other difference of a listed kind. **J-b's reviews** (core: 0
  BLOCKER, 0 MAJOR, 3 MINOR, 6 NIT; tools: 0, 0, 3, 5; plan §30.20):
  every finding fixed in Jb-f1–Jb-f15 (main's missing-bound message for a
  program's own `map` restored; `skip_while` and `flat_map` after a `None`
  as Rust's; combinators on `Option<()>`/`Result<(), E>`; `map_or`'s
  literal default; the guide's `str`-returning closure advice; signature
  help; messages, navigation, docs); release and debug 7391 passed, the
  governing-rule comparison and the corpus as before. J's library costs 4–5 ms of
  front end on the PC when a program names it (1.2–1.5% of hello's build,
  the tools review's quiet figures),
  nothing otherwise; board-native reports the board's. The checks' counts
  in plan §30.19.
  **J-b merged 2026-12-02** (a083858), after merging main with CC and OP
  (356985e): cargo test release and debug 174 + 7448, 0 failed; against
  main's klc with CC and OP, 1188 programs, 0 newly refused, 0 IR
  differences, the same 4 tests/fail diagnostics of invariant 1's kinds;
  the corpus unchanged. Board (kits from 356985e): Linux 876/876 normal
  and checked, native 101/101, bare metal 11/12 x2 (reaction,
  interactive), board-check --boot 19 PASS. On the board J's library costs
  1.6 s, +3.1% of hello_j's build when loaded (the PC: 1.2–1.5%).
- **Fix CC** (§2, "A closure called on a copy at a generic instance";
  plan §33; branch `closurecall`; approved by Graham 2026-12-02, "its own
  small fix now"): a closure is called in the receiver mode it was made
  with, so a template's closure with state or owners holding a view
  closure at an instance keeps its state and frees nothing it holds.
  **Merged 2026-12-02** (a95a988), after its review (0 BLOCKER, 0 MAJOR,
  1 MINOR, 3 NIT, all fixed in CC5/CC6). Board (kits from ee2343c): Linux
  854/854 normal and checked, native 97/97, bare metal 11/12 x2
  (reaction, interactive), board-check --boot 19 PASS. tests/ir.sums: 12
  lines added for the 4 new run programs, none changed.
- **Fix OP** (§2, "Operators and indexing skip the view checks"; plan
  §34; branch `opcheck`; a small soundness fix on main like CC): an
  operator, `+=`, `[]` and `?`'s `From` are checked as the method calls
  they stand for, so a tuple, `Option` or `Result` holding a view is refused as
  their type argument, as `t.add(..)` refuses it. Commits OP1 01944bc,
  OP2 832ca55, OP3 d16df13, OP4 99e03c4; the independent review (0
  BLOCKER, 0 MAJOR, 1 MINOR, 4 NIT, nothing unsound) fixed in OP5 67ae8db
  (a written `[]` names `index_mut`, an operand's help, more forms tested)
  and OP6 ceb07af (docs: `Result` too); OP7 (status). Against main: the repository's
  and the guide's 1181 programs 0 newly refused, 0 IR or diagnostics
  differences; a corpus of 45 forms, OP's verdict on each implicit form
  is main's on its explicit form, 0 output differences from rustc; cargo
  test debug 167 + 7230, release the same; board kits built, not
  run (for the supervisor), rebuilt from ceb07af after the review's
  fixes, whose checks are the same (cargo test 167 + 7230 each, cmp 0
  differences). OP-D1 accepted by Graham (2026-12-02): an implicit call is
  refused exactly where its explicit form is; the 15 sound corpus forms
  wait for V-a.
  **Merged 2026-12-02** (after CC). Board (kits from ceb07af): Linux
  848/848 normal and checked, native 97/97, bare metal 11/12 x2
  (reaction, interactive), board-check --boot 19 PASS.
- **V: views in structs**, checked without lifetime annotations:
  borrowing iterators (`xs.iter()`), `IntoIterator`, closures that capture
  by reference.
- **Y: `dyn Trait`** (vtables): stored closures (`box dyn Fn`), callback
  tables. Chosen by Graham 2026-12-03, after E (V-b, borrowing iterators
  and views in structs, saved for later). Branch `dyntrait`. **Y0**: the
  design, plan §36, for the independent design review; nothing built.
  Trait objects behind a pointer only, `box dyn Tr` (an owner), `*dyn Tr`
  and `*const dyn Tr` (views), each `{ data, vtable }`, a new type kind
  `DynPtr` in klc; `box e`, a new prefix expression putting a value on the
  heap (needed for closures, whose type `alloc` can't name); the unsizing
  coercion at main's expected-type sites and by `as`, never inferring a
  type parameter; nothing behind a trait object holds a view (only value
  closures, no V-a view instance), so `box dyn` is a plain owner and
  `*dyn` a plain view; object safety as Rust's with `where Self: Sized`
  implied on each method that can't be dispatched (generic, a `where`,
  no receiver, `Self` beyond the receiver), refused at the call, so
  `Iterator` is `dyn Iterator<Item = T>`; by-value methods dispatched
  through a `box dyn`, consuming it (state machines, `FnOnce`); Rust's
  vtable layout with slots filled only for methods the program calls
  through that dyn type; `box dyn Iterator` and `box dyn Fn..` implement
  their traits (Rust's `Box` impls), so boxed adapter chains can be
  returned and boxed closures given to generic code; calls through a
  null trait object panic; drops through the vtable; `free` refused;
  `==` by data address; print through a `Display`/`Debug` supertrait or
  `<dyn Tr>`; handlers checked against every slot function of the dyn
  type; no C, no upcasting, no downcasting, no `impl` for `dyn`. One
  milestone in four steps (Y1 syntax, Y2 trait objects, Y3 closures,
  iterators and handlers, Y4 tools, docs and the board), with a board
  demo of a switch callback table and a corpus of about 1,500 programs
  with Rust twins. 54 probes, most with Rust twins (§36.13): Y refuses where
  rustc accepts only views inside trait objects and upcasting (the
  costs, §36.17). Decisions YD1–YD29, decided by Claude, for Graham to
  review (plan §36.18). **Y0b**: the design review's answers (plan
  §36.19: 1 BLOCKER, 2 MAJOR, 6 MINOR, 9 NIT, all answered). `box e`
  refuses every view-like type, V-a's view instances included (main's `&`
  rule exempts them, so `box` of an adapter whose closure views a `var`
  would have been an owner holding a view: a dangling `box dyn
  Iterator`), the `box dyn` coercion checks it again, and mono checks it
  always (YD30); a slot is the method's function value, so klc's built-in
  implementations (ranges, operators, a trait object's own `Fn`) have
  slots (YD31); `box e` waits for its context in U's inference, so
  `Holder { item: box Sq {..} }` and `pick(box Sq {..}, box Rect {..})`
  coerce (YD32); **for Graham**: a `*dyn FnMut` may view a view closure or
  view instance, carrying VA32's loans, so Rust's `&mut dyn FnMut`
  callback idiom works (YD33; the soundness argument in §36.19; the
  alternative is Y0's refusal); the concrete type in DWARF, not parsed
  from symbols (YD34); an explicit audit of klc's default arms over
  `Type` (YD35); supertrait slots per trait instance (YD36); object
  safety from trait headers, cycles refused (YD37). **For Graham** (YD38):
  interrupt-driven callback tables stay impossible in Y (a handler can't
  share boxes with `main` or allocate, and calls through a global table
  are refused); a later top-level constant table of `*const dyn` of
  static values would give them. **Y0c**: the verification's answers
  (plan §36.20: 0 BLOCKER, 1 MAJOR, 3 MINOR, 8 NIT; YD33 found sound given
  the MAJOR's fix, no eighth route for YD30). A `*dyn`'s view target is
  its erased concrete type, so tuples, `Option`s and closures holding one
  stay views and a `*dyn` result has its sources (YD39); `box e` before
  literals and `&e` waiting when a trait object is expected (YD40; `run(&c,
  5)` with `T` inside the dyn type's arguments a listed cost); `box e`
  coerces to a sibling's trait object in `if`/`match`/arrays (YD41); `as`
  checks its operand against a trait object target (YD42); lldb through
  the vtable symbol's DWARF variable and a `[0]S` member (YD43); J's and
  V-a's walks and every walk over the typed tree audited for the new
  nodes (YD44); invariant 3 at `box` sites (YD45); vtable names through
  `unique_symbols` (YD46). **Y0d**: the second verification's answers
  (plan §36.21: 0 BLOCKER, 1 MAJOR, 3 MINOR, 2 NIT). A `*dyn` is a plain
  view to V-a's `closure_held`, so it is never admitted as a type argument
  (the default arm made it closure-held: a read of freed memory through
  `set(&w, Wrap { x: &b as *const dyn Shape })`), with every V-a and J
  type predicate's answer listed (YD47); the erased target reached only
  from types that could implement the trait (YD48); YD40's `&e` clause
  withdrawn (`pick(&s, &r)` into a `*const dyn` is U's view refusal, a
  cost); the walks' audit redone per function (YD49); a dyn type's
  arguments as main's generic-trait arguments (YD50). Y's build follows
  E's. **Y built** (branch `dyntrait`, plan §36.22–§36.24; Y1 79ca115 ...
  Y4, WIP commits): `box e`; `box dyn Tr`, `*dyn Tr`, `*const dyn Tr` as
  `Type::DynPtr`; object safety at each dyn type; the coercion at every
  expected-type site and `as`; calls through vtables (`H::DynCall`), the
  lazy-slot worklist and shims in mono.rs; drops, printing, `==` through
  the vtable; `dyn Fn` values called, `box dyn Iterator` an iterator,
  `*dyn FnMut`/`*dyn Iterator` of view closures and adapters (YD33);
  handlers walked through every slot function; DWARF and kl_lldb.py
  showing the value behind a trait object; the language server, klc doc,
  Vim/VS Code 0.13.0; the guide; the board demo (examples/dyn_switches.kl,
  a callback table of switch handlers, and its mock twin). New decisions
  YD51–YD66, decided by Claude, for Graham to review (plan §36.23; YD33
  and YD38 still flagged). The governing-rule check (main's klc against
  Y's over 1483 programs, 9078 builds): 0 newly refused, 0 IR
  differences, 0 output differences but V-a's known noise, diagnostics
  different only for 3 programs main refuses (tests/fail/traits_syntax.kl
  and chapter 11's example, as designed, and tests/fail/vareview_esc_e02.kl,
  whose `box m` was main's syntax error and is now Y's refusal of a box
  holding a view instance); tests/ir.sums only added to. The corpus (945
  programs against rustc): 895 run by both with the same output (and the
  same under `--checked --leak-check`, no leak), 50 refused by both (uses
  after a move, moves out of an element), none by one only. Cost:
  a call through a trait object is +20 cycles at -O0 on klausscc and
  +30.5 at -O2 (4.6 times an inlined direct call; the same as a direct
  call where LLVM sees the object); 30 types behind one
  4-method trait cost +4.8 KB of `.text` on x86-64, +7.4 KB on bare metal
  against an enum and a `match`. Left for the reviews: plan §36.24's
  list. **Main merged** into `dyntrait` (2ca551f, E's 881c9c0; Y's
  extension version 0.13.0, Y's call test renamed dyn_obj_methods).
  **Built reviews** (2026-12-03, ~/.cache/kl-y-built-review: core 0
  BLOCKER, 3 MAJOR, 1 MINOR, 2 NIT; tools 0 BLOCKER, 1 MAJOR, 3 MINOR, 6
  NIT): **fixed** in Yf-1–Yf-16 (plan §36.25): nested trait objects'
  `fmt` slots (a call of null) and an empty slot a compile-time error;
  handlers walk printed trait objects' slots; no panic on a `var` global
  of a `box dyn Fn` called in an initial value; YD18 built (call-only
  `*dyn Fn..`) and a `*dyn Fn` is `FnMut`, not `Fn` (found by the new
  corpus); tuple names; messages, the language server, klc doc, the
  -O2 cost with real dispatch (+30.5 cycles a call), the emulator's
  debugger job. Not done: the `var` quick fix through a `let` box.
  Decided by Claude, for Graham to review: YD67–YD70. Against main's
  klc after E: 1546 programs, 10359 builds, 0 newly refused, 0 IR
  differences, the same 3 diagnostics differences; corpora unchanged
  (945 + 75) and the reviews' shapes (140 programs: none accepted by Kl
  only, 4 refused by Kl only for YD13's upcasting; 35 handler programs
  refused exactly when they use the heap). `cargo test` release and
  debug 195 + 9541 passed, 0 failed; vscode-test 145. Kits built from
  c35a990. **Verification of the fixes** (2026-12-04,
  ~/.cache/kl-y-built-review/verify.md): 0 BLOCKER, 0 MAJOR, 0 MINOR, 4
  NIT; every review finding fixed but tools MINOR 1's quick fix (as
  decided) and two partly: klc doc's trait-object line still leaves out a
  supertrait's associated types (`dyn IndexMut<Idx>`, a user `trait Src:
  Iterator`; src/doc.rs); YD70 covers `null` given the refused type but
  not `Some(null)` inside it; Yf-6's help names `FnMut()` whatever the
  closure's signature (src/check/dyn_.rs); and main's own: a method on a
  moved `box dyn` says "`w[..]` is borrowed here" for `*w` (borrow.rs
  `place_text`). Its rerun of the comparison (1031 programs, 6924 builds):
  0 newly refused, 0 IR differences. Its 27-program `Fn`-trait matrix
  agrees with rustc; `F: FnMut + Copy` given a `*dyn FnMut` is accepted
  (rustc refuses) as main accepts it for a view closure (J's). Board (kits
  from c35a990; b320dcd only adds docs): Linux 1186/1186 normal and
  checked, native 101/101, bare metal 11/12 x2 (reaction, interactive),
  board-check --boot 19 PASS. **Y merged 2026-12-04** (e84591d). Main's
  cargo test release 195 + 9541, 0 failed; tests/ir.sums: the bless only
  reorders 61 lines (none removed or added). **The verification's four NITs fixed** (YN1–YN4, branch `ynits`, plan
  §36.26; diagnostics and `klc doc` only, no IR change): klc doc's
  trait-object line names the supertraits' associated types (`dyn
  IndexMut<Idx, Output = ..>`, `dyn Src<Item = ..>`); `null` inside a value
  given a refused type (`Some(null)`, a tuple) adds no error; the boxed
  closure's help names its own `Fn`/`FnMut` signature; a moved `box dyn`
  is `*w`, not `w[..]` (the cause was borrow.rs's path text of a `Deref`,
  not `place_text`). Decided by Claude, for Graham to review: YN2 reaches
  every expression checked with an error type expected (an unknown type
  name too). **YN merged 2026-12-04** (02c5ca2): against main 30ad7b4,
  1579 programs, 9546 builds, 0 newly refused, 0 IR differences,
  diagnostics only in the four NITs' 6 programs; main's cargo test release
  195 + 9544, 0 failed; no board run (no IR change). YD1–YD70 accepted by
  Graham 2026-12-04.
- Then the smaller items: `DoubleEndedIterator`, user blanket `impl`s, a
  growable `Vec` and `collect`, lazy loading of lib/iter.kl.

**Graham's answers (2026-12-01, night, before an unattended run):**
first a small milestone like LH closing the tuple-of-views use after free
(§2, "A tuple of aliasing views": TH, branch `tuplehole`), then J-b;
JD32: (b), adapter instances holding a view closure second-class, as its
own milestone right after J-b and V's first step; JD44–JD58 accepted for
now; after J-b and (b), keep going down this list (V, Y, the smaller
items) by the same route, merging each after the board tests.

- **TH: the tuple-of-views hole** (plan §31, branch `tuplehole`):
  **built** (TH1 ddc2c47, the rule, the checks and tests; TH2 2a368e0,
  docs; TH3 ccbb084, the checks' numbers; TH4 9c492b1). A tuple's views are apart: two of one
  place, one writable, are refused where the tuple is made, or where an
  element is given one. **The review's fixes** TH-f1–TH-f4 (plan §31.1):
  the BLOCKER (a use after free through a call's tuple result) and the
  newly refused programs that don't alias, closed. Against main b03e437,
  after the fixes: the repository and the guide (1139 programs, 6909
  builds) 0 newly refused, 0 IR or diagnostics differences; a generated
  corpus of 980 programs with Rust twins (the review's shapes added): 124
  newly refused, every one refused by rustc, 0 newly accepted, 0 newly
  refused that rustc accepts, every accepted one clean under `--checked`
  with its twin's output; the review's 67 probes: 16 newly refused, each
  refused by rustc. Decided by Claude, for Graham to review: THD1–THD6
  (plan §31). **The verification's fixes** TH-f6–TH-f7 (plan §31.2: 0
  BLOCKER, 2 MAJOR, 2 MINOR, 2 NIT): a join names a value by the values
  the paths carried, so names given elements stay parts past an `if` or
  round a loop that reassigns the tuple; an element assignment that may
  leave the tuple holding two views of one place is an error only where
  the tuple is used while it does, so element-wise swaps are accepted.
  After them: the repository and the guide still 0 newly refused, 0 IR or
  diagnostics differences; a corpus of 1290 programs: 175 newly refused,
  each refused by rustc, 0 newly refused that rustc accepts; the
  verification's 98 probes: 23 newly refused, each refused by rustc.
  Still refused (as rustc refuses them): an element of a call's tuple
  result beside one of its argument, an element of a tuple's earlier value
  beside one of its new value, the element not given the view used
  between a swap's assignments. **The second verification's fixes**
  TH-f9–TH-f10 (plan §31.3: 1 BLOCKER, 2 MAJOR, 2 MINOR, 1 NIT): TH-f6's
  names never settled in short loops with a branch, and the budget's
  fallback refused whole functions; the precision part is now a
  must-apart relation (pairs of view holders known not to conflict,
  joined by intersection, monotone: no names, no budget). Swaps of any
  elements, rotations, nested tuples, names swapped on one path accepted.
  Against main: the repository and the guide 0 newly refused, 0 IR or
  diagnostics differences; a corpus of 1356 programs: 171 newly refused,
  each refused by rustc, 0 newly refused that rustc accepts (of the shapes
  it generates); 334 random and
  stress programs: main's verdicts; compile time about 1.5× main on the
  biggest. One form main and rustc accept stays refused, names picked by
  two separate `if`s on one condition (`let x = if c { t.1 } else { t.0 };
  let y = if c { t.0 } else { t.1 };`, jb01): accepting it needs
  path-sensitive analysis; one `if` picking both is accepted (**accepted
  by Graham** as a documented exception).
  **The third verification's fixes** TH-f12–TH-f13 (plan §31.4: 1
  BLOCKER, 1 MAJOR, 1 MINOR, 1 NIT): a tuple deeper than 8 or wider than
  64 views was checked by the views listed above its cut only, a use after
  free; the cut path now covers all below it. An element of a tuple built
  from another view beside an element of the tuple it took from is now
  accepted (each element's own loans). Rerun: the repository and the
  guide 0 newly refused, 0 differences; the corpus as before; 5504 random
  programs with a run-time alias oracle (that generator's shapes): none TH
  accepts aliases. One random program main and rustc accept stays
  refused, two names given views in a loop that alias for a moment inside
  it, then put in a tuple after it (main refuses the same pair given to a
  call; g2262, plan §31.4): **accepted by Graham** (2026-12-02) as a
  documented exception beside jb01. TH's compile time on huge generated
  functions (about 2.3× main's on big203) **accepted by Graham** too, to
  be optimised later (§2, "TH's compile time"). **The fourth
  verification's fixes** TH-f15–TH-f19 (plan §31.5: 1 BLOCKER, 1 MAJOR, 1
  MINOR, 1 NIT): an element assignment recorded one element's own loans
  under a tuple whose others' were never recorded, and the check split
  the tuple by that one element, a use after free; the elements' loans
  now come in complete families (an element assignment splits what holds
  the element, the others taking all their tuple held), checked against
  the type, asserted in debug builds. A function reading each element of
  a wide tuple parameter took m·n² facts (64 views 20 s and 3.2 GB): dead
  temporaries' facts now go after each event and an element taken out is
  derived from the tuple itself (64 views 0.01 s, 256 views 0.1 s). Found
  in the rerun: an error of TH's and one of main's at one place hid each
  other, so a program main refuses was accepted (since TH1); one of such
  a pair is told now (TH-f16, TH-f18). **The fifth verification**
  (plan §31.6: 0 BLOCKER, 0 MAJOR, 1 MINOR, 1 NIT) found the families,
  the pruning and the filter sound; main's own errors could hide each
  other the same way (§2, fixed in TH-f20); m live copies of a wide tuple
  still cost about m²·n² (§2, "TH's compile time"). Rerun: the repository and the guide 0
  newly refused, 0 differences; the corpus as before; the third
  verification's 5504 random programs and the fourth's 3001 with their
  run-time alias oracles (their generators' shapes): none TH accepts
  aliases. **Merged 2026-12-03** (after CC, OP and J-b). Board (kits from
  c1f3bd8; 1fa5233 differs in the error filter only, 0 IR differences):
  Linux 858/858 normal and checked, native 97/97, bare metal 11/12 x2
  (reaction, interactive), board-check --boot 19 PASS. Graham accepted
  jb01 and g2262 as documented exceptions, and TH's compile time
  (optimise later, §2). **For Graham (decided by the supervisor while he
  was away):** TH-f20's fix of main's mutually hidden errors also refuses
  mc1 (~/.cache/kl-th-review/verify5/x/), which main accepted only
  through that bug; main's own rule for a view of a top-level owner
  across a call refuses its sibling forms (mc0, mc2, mc3, mc6), though
  rustc would accept a twin with a local `Vec`.

- **V-a: adapters that hold a view closure** (JD32 (b); plan §32; branch
  `viewadapters`). **Va0**: the design, for the independent design review;
  nothing built, the build (Va1–Va4) after J-b merges. An instance of a
  generic struct or enum whose fields hold a view closure is a view
  (`iter.Map<.., {closure}, ..>`, a user's `Button<{closure}>`), second-class
  as a tuple; V's whole model sketched up front (§32.2) and V-b sketched on
  it (§32.13). The rules: a type parameter "admits views", inferred from
  every mention as call-only is (VA1); only views held inside closures pass
  through type arguments (VA2: closures are opaque); no assignment, `take`
  or `swap` through a view reaches a view-holding place, in every body
  (VA4, the checked rule J0c asked for); a result that is a view through its
  type arguments borrows all such arguments (VA5, IF14's); `&` of a view
  instance carries its loans (VA6); items never views (VA7); a view instance
  may own and its drop doesn't use its views (VA8); the mixed rule kept
  through carried parameters (VA9). Decisions VA1–VA18, decided by Claude,
  for Graham to review; costs in §32.19 (stored adapters, setters and swaps
  through a view, results borrowing all inputs, mixed closures, view items,
  plain views in generic code). TH's §31 assumed as drafted (VA12).
  **Va0b**: the design review's answers (plan §32.21: 2 BLOCKER, 2 MAJOR, 8
  MINOR, 5 NIT, all answered). Every trait method's `Self` judged, `impl`s
  for `Option`/`Result`/tuples included (VA21); J-a's call of a template
  closure by copy at a view instance (state lost, use after free, on main)
  is a J-a bug fixed on main separately, and V-a relies on its property, a
  closure called in the receiver mode it was made with (VA20); results
  borrow the arguments sharing a type parameter with them, view arguments'
  inherited loans included (VA5 revised); writes through a view of a
  closure-held value allowed by the one-evaluation property (VA19: p15,
  p30, p34, p36 accepted; the checked write rule moves to V-b and to any
  milestone making closure types nameable; for Graham, as it answers J0c's
  condition by its purpose); the mixed rule in templates (VA24), closure
  signatures mentioning a parameter not carriers (VA23), `impl`
  conjunctions only through type parameters and by bounds (VA22), tools
  on request (VA25); TH followed as committed. VA19–VA25 new, VA4, VA5,
  VA10–VA12, VA14, VA16–VA18 revised.
  **Va0c**: the verification's answers (plan §32.22: 2 BLOCKER, 1 MAJOR, 2
  MINOR, 4 NIT, all answered). VA19 was broken by a value holding fewer
  closures than its type (`Slot { o: None }`, then a write through a view
  or `swap`: a use after free); Graham chose loans by type (VA26, decided
  by Graham): in a function with a view instance type, a value carries the
  loans of every closure type its type holds, whatever it holds now
  (borrow.rs `TV(C)` per closure expression); no cost against main. A
  generic trait's own parameters judged like `Self`, inherited provided
  methods and result sharing read through the `impl` header (VA27); the
  mixed rule per carrying container, owning carriers counted (VA28, VA24
  revised); a result takes a view argument's held loans, not its place loan
  (VA5). VA26–VA28 new; VA5, VA9, VA19, VA21, VA24, VA25 revised.
  **Va0d**: the third verification's answers (plan §32.23: 0 BLOCKER, 1
  MAJOR, 3 MINOR, 5 NIT; VA26 found sound). VA28 restated on the
  instance's type arguments, at every call and type formation with a
  closure-held type argument, with sets through trait methods reached by a
  type parameter as the union over their `impl`s and a debug `mixed`
  backstop on `types::subst` (a phantom or receiver-fixed owner made a
  mixed `Result`); `TV(C)` keyed by template type in instances (D19 on
  recursive instances); VA24's owners count admitting parameters as
  non-owners (`Some(Button { .. })`, `Some((a, b))` accepted); rule 1'
  counts a parameter's own bounds; built-in `From`/`Into` share; passages
  on results agree with VA5.
  **Va0e**: the fourth verification's answers (plan §32.24: 0 BLOCKER, 2
  MAJOR, 2 MINOR, 3 NIT). VA28 exempts members whose parameter is call-only
  (J's "both" closures, jkind2, which main accepts; the false premise
  "main has no closure-held type argument" corrected, every rule rechecked
  against it); every implicit trait call (operators, `[]`, `for`, `?`,
  `print`) counts as a method call, and V-a's build relies on milestone OP
  (main's operators skip the type-argument checks: a use after free on
  main, plan §34 on `opcheck`); VA28's trigger mentions phantom closure
  types and takes struct types' sets; a template-made closure meeting the
  template's parameter is judged by `owns` (main's literal rule);
  projections own unless `Copy`; defaulted trait arguments filled; the
  backstop covers closures.
  **Va0f**: the fifth verification's answers (plan §32.25: 0 BLOCKER, 1
  MAJOR, 1 MINOR, 2 NIT). In a template, VA28 judges every type argument
  by U's `owns`, the template-made closure-held type included
  (`wrap(Pair { a: c, b: b })` refused); J's by-value closures excluded as
  containers, before the template rule (jfree, tmplj must still compile);
  sets name parameters outside projections.
  **Va0g**: main c1b9d2e (CC, OP, J-b, TH) merged into `viewadapters`;
  plan §32 rechecked against it (§32.26): §32.8.4, VA11, VA12 restated on
  TH's must-apart relation (view-instance fields as holders, `Elems`,
  `Made`, `Part`, `ElemAssign` with the taint, `Valid`); CC and OP marked
  merged (`fn_call`'s made mode; V-a's obligations extend `targs_ok`);
  the library verdicts hold on J-b as merged (`MapWhile`'s and `Scan`'s
  `B` added to those that don't admit).
  **Built** (Va1 ea9cd94, the verdicts; Va2 2c1d367 and Va2b d191cc3,
  view instances in D, the switch, the tools and tests; Va3, docs; plan
  §32.27–§32.29). CC's probes run as their twins on the merged tree. The
  probes of the five rounds (142) as §32.15 predicts but the forms of
  §32.29 (m1, v5, gt3v accepted: Kl's block locals, VA34; the mixed rule's
  probes refused at the instance, VA29). A corpus of 930 programs with
  Rust twins: 675 both accept with the same output, 202 both refuse, 53
  refused by V-a alone (all the mixed rule, §32.19), 0 accepted by V-a
  alone, 0 output differences, every accepted one clean under `--checked
  --leak-check`; 0 programs main accepts refused, 534 it refused accepted;
  its first run found two bugs, fixed in Va2 (an owning view instance in a
  struct literal dropped at the statement's end: a use after free; a
  closure beside an adapter lending its read-only captures writably). The
  governing rule against main c1b9d2e (1239 programs, 8469 builds): 0
  newly refused, 0 IR or output differences, diagnostics different only
  in J-b's adapter-limit programs (7, listed in §32.29); no tests/ir.sums
  hash changed. **Decided by Claude, for Graham to review** (§32.28):
  VA29 (VA28's sets replaced by the mixed rule checked on every concrete
  and instance type: exact), VA30 (D19 leaves V-a's instances out of its
  loan recheck), VA31 (calls through a view instance write per loan),
  VA32 (`&m` holds `m`'s loans directly), VA33 (verdicts per trait, struct
  `impl`s folded into structs), VA34 (m1/v5/gt3v accepted as Kl's block
  locals allow), VA35 (an implicit call on a known `Option`/`Result`/tuple
  judges that head's `impl`s), VA36 (messages), VA37 (the tools compute
  every verdict in a program with closures). Not built: §32.11's loan
  note "held by `m` (an `iter.Filter`)" (D's notes as J's).
  **The built reviews' fixes** Va-f1–Va-f13 (plan §32.30: core 2 BLOCKER,
  2 MAJOR, 2 NIT; tools 1 MAJOR, 3 MINOR, 2 NIT; all answered): owning
  view instances in `match`/`if let`/`let` patterns (double frees), in
  field assignments (use after free), as parts of temporaries (a klc
  panic) and through a view (a double free) handled as owners; `take` of
  one refused; VA35 by the call's trait arguments; the mixed rule's J
  exclusion at any depth and in every program; messages, hover and `klc
  doc` (VA38 narrows §32.12); the reviews' 193 probes as tests. Corpus
  1050 (the four forms added): 0 accepted by V-a alone, 0 output
  differences, 0 checked failures; the governing rule (1259 programs):
  0 newly refused, 0 IR differences. cargo test release and debug 178 +
  8822, 0 failed.
  **The verification's fixes** Va-f14–Va-f16 (plan §32.31: 0 BLOCKER, 1
  MAJOR, 2 NIT): `match`/`if let`/`while let` on an owning part of an
  owning temporary view instance (a klc panic) fixed; `take` of an
  `Option` in a template accepted (it leaves `None`); `klc doc`'s search
  entry. cargo test release and debug 178 + 8921, 0 failed; 0 IR
  differences against Va-f12 in every earlier program.
  **V-a merged 2026-12-03** (0819710), after the build's core and tools
  reviews (core 2 BLOCKER, 2 MAJOR: owning view instances in patterns,
  field assignment, parts of temporaries, `take`; tools 1 MAJOR: the mixed
  rule depended on unrelated code) and a verification (1 MAJOR, a klc
  panic), all fixed in Va-f1–Va-f16. cargo test release and debug 178 +
  8921, 0 failed; against main c1b9d2e, 1259 programs, 0 newly refused, 0
  IR differences; tests/ir.sums: 343 lines added, none changed. Board
  (kits from e9fb0e0, every program's IR equal under feb2a39's klc): Linux
  1098/1098 normal and checked, native 101/101, bare metal 11/12 x2
  (reaction, interactive), board-check --boot 19 PASS. **For Graham:**
  the build's decisions VA29–VA38 (plan §32.28), made while he was away;
  tests/board.sh's check.sh now removes each program's scratch (the
  checked kit of 1100 programs filled the board's 60 MB /tmp).

- **E: collect, a growable vector, and rev()** (Graham, 2026-12-03: "a
  growable Vec and collect, and .rev()" now, then Y `dyn Trait`; V-b,
  borrowing iterators, saved for later; plan §35; branch `collect`).
  **E0**: the design, for the independent design review; nothing built.
  `collect` through Rust's `FromIterator` (in the prelude, hideable):
  targets `[dyn]T`, `String` (of `String`s), a program's own, and
  `Option<C>`/`Result<C, E>` by two built-in rules (Kl's `impl`s can't say
  Rust's), with Rust's short-circuit through a closure viewing a local in
  `map_while` (a V-a view instance); the target from the expected type or
  `.<B>`, never a default; `partition`, `unzip` (into `[dyn]`s), `extend`.
  `[dyn]T` is the vector (no `Vec<T>`), with `push` (`append`'s HIR),
  `pop`, `insert`, `remove`, `swap_remove`, `truncate`, `clear`, `extend`,
  `extend_from_slice`, Rust's panics. `DoubleEndedIterator` in the prelude
  (`next_back`; `rev`, `rfind`, `rfold`, `nth_back` on it, not on
  `Iterator`: IB33), implemented by the ranges (built in), `into_iter()`'s
  iterators, `Rev`, `Map`, `Filter`, `FilterMap`, `Inspect`, `Chain`,
  `Peekable`; no `ExactSizeIterator`/`size_hint` (so no `rev()` after
  `enumerate`/`zip`/`take`/`skip`/`step_by`, no `rposition`, no capacity
  hint). `.rev()` at a `for`'s top on a range stays main's loop. E's
  methods found last (J's rule); no layout of main's changes; E's code in
  `//# collect` regions loaded only for E's names (`push` and a reversed
  range loop load nothing). Every piece of its library code was run first
  on main as user code (~/.cache/kl-e-tmp/p/proto.kl); 49 probes with
  main's and rustc's verdicts (plan §35.11). Decisions ED1–ED24, decided
  by Claude, for Graham to review (plan §35.16); what E refuses that rustc
  accepts in §35.15. Found in passing on main: `take` of a `[dyn]str`
  element is refused with a closure's message (§2).
  **E0b**: the design review's answers (plan §35.18: 0 BLOCKER, 1 MAJOR, 6
  MINOR, 6 NIT, all answered). The MAJOR: the Option/Result rules' library
  functions made a view instance in klc's template, so a program's own
  `from_iter` keeping its iterator refused every program loading E
  (errors in lib/iter.kl) and V-a's model ran for all of them; now the
  obligation is recorded at each use of a rule and `collect` is judged at
  its call (ED25), so only the `collect`s reaching such a `from_iter` are
  refused, at the program's call; the model's cost (+1.5–1.9 ms of a
  14.6 ms front end) is paid only by `Option`/`Result` collects of a
  program's own collection. Also: `reserve` added (ED27); `from_iter` a
  scan name; the scan reads only the program's files (ED29: on main,
  lib/os.kl, lib/board.kl and lib/text.kl load J's regions for every
  program using them); `Chain` from the back keeps J's layout (**ED26,
  for Graham**: Rust drops `b` at its first `None`; matching it changes 12
  tests/ir.sums lines of four programs main compiles); literal ranges not
  typed by `collect`'s target (ED28). V-a's "keeps it" note can blame an
  unrelated `impl` (main; fixed in E's build, §2). Decisions ED25–ED29,
  decided by Claude, for Graham to review.
  **E0c**: Graham's answer to ED26 (2026-12-03): "match Rust". `Chain`
  becomes `{ a, b, a_live, b_live }` and fuses each side at its first
  `None` as Rust's (plan §35.19, ED30, decided by Graham); the IR of
  tests/run/gtraits_iter, gtraits_compose_iter, viewadapters_nested,
  viewadapters_library (12 tests/ir.sums lines) and chapter 12's one
  `chain` example changes, their output doesn't: the governing rule's
  documented exception. Drop timing stays Kl's (an exhausted side is
  dropped with the chain): V-a can't hold an iterator with a view in an
  `Option` (probes ch2.kl, ch3.kl).
  **E1–E4** (built; plan §35.21–§35.24): everything of §35 as designed,
  the design verification's 3 MINOR and 2 NIT answered (§35.23: the rules'
  templates out of V-a's fixpoint, their obligation recorded at every use
  of a rule including associated types' values, generic code keeping the
  conjunction (ED35, a cost in §35.15), the stale text, the `Chain` IR
  compared by whole functions), and the design review's m1 (V-a's note)
  and m4 (the scan reads only the program's files) fixed. New decisions
  ED31–ED42, decided by Claude, for Graham to review (§35.22), notably
  ED31 (`it.collect()?` accepted when the items' error type is the
  function's: rustc refuses), ED32 (handlers get main's heap messages
  for E's methods, pointing into klc's library), ED33 (on a global
  `[dyn]T` only `push` and `reserve`: D's global rule, as `retain`'s),
  ED35. The governing rule holds (§35.24): 0 newly refused, IR changed
  only in the four `Chain` programs and chapter 12's example (nothing
  else in them), diagnostics changed only in five tests/fail programs
  main refuses (their `rev()`/`partition`/`collect` lines) and the m1
  note. The board kits are built for the supervisor (not run).
  **E merged 2026-12-03** (9f34963), after its built reviews (core 0
  BLOCKER, 1 MAJOR; tools 0, 0) and a verification (2 MAJOR: impls picked
  by source order, also main's V-a bug, fixed; Ef-2's receiver order,
  reverted to Rust's), all fixed in Ef-1–Ef-10. cargo test release and
  debug 182 + 9276, 0 failed; against main 3b027e5: 1480 programs, 0 newly
  refused, IR only ED26's Chain (Graham's exception). tests/ir.sums: ED26's
  12 lines changed, the rest only added. Board (kits from 838e6e9): Linux
  1150/1150 normal and checked, native 101/101, bare metal 11/12 x2
  (reaction, interactive), board-check --boot 19 PASS; the final Linux kits
  (fee9cc6, whose IR differs only in E's own insert/remove tests): 1152/1152
  normal and checked. For Graham: ED1–ED42 (ED26 his).

- **V-b: views in structs** (the rest of V, plan §32.13's sketch; Graham,
  2026-12-04: "start all parts of the next steps"; plan §37; branch
  `viewstructs`). **Vb0**: the design, for the independent design review;
  nothing built. **Recommended as two milestones** (VB1): **V-b1, view
  structs** in concrete code, and **V-b2, borrowing iterators** (plain
  views through generic code). A struct or enum is a *view struct* by a
  declared view field (`[]const T`, `*T`, `Option<str>`, ...) or by a
  store of a non-static `str` in a `str` field, which main refuses; every
  other struct keeps main's static-`str` meaning, so `[dyn]Person` and
  the like are unchanged (VB2, VB3). A view of a view struct carries the
  struct's held loans (`Root::Held`, `held_of`, VB4); a result that views
  only what the struct holds (inferred from the body) carries only those,
  so `let a = lx.next(); let b = lx.next();` works as Rust's `'a` (VB5);
  rule 3 is checked: through a view, a view field takes only a static
  value or one made from what the same view holds at that field
  (`self.src = self.src[n..]`), read-only parts excepted (VB6); `&lx` and
  `var self` methods, owning view structs, `impl Drop` as a use (VB9),
  closures capturing a `var` view struct by view (VB11), `*dyn` (VB12),
  `for x in &v` giving element views, built in (VB17). V-b2: two plain
  verdicts, read-only and writable, each V-a's rules plus the template
  passing D with its parameters' values as views (borrow.rs's plain mode,
  VB14); associated types may be views when the `impl` returns them only
  from what it holds (VB15), so `I.Item` may be a view; `iter()`,
  `iter_mut()`, `bytes()`, `copied()`, `cloned()`, `Sum`/`Product` over
  view items (VB16), in a `//# views` region (VB18); no `IntoIterator`
  (VB17), no `chars()`. 65 probes with Rust twins (plan §37.16): V-b
  refuses where rustc accepts only stored view structs, setters through
  a view, two view inputs, the mixed rule, `collect` of view items,
  `iter_mut().peekable()`, two `iter_mut()` items together, `max` of view
  items (§37.20); none accepted by V-b alone. Decisions VB1–VB24, decided
  by Claude, for Graham to review (plan §37.21).
  **Vb0b**: the design review's answers (plan §37.23: 3 BLOCKER, 7
  MAJOR, 8 MINOR, 3 NIT, all answered). By Graham's ruling a view struct
  is **marked on its declaration**, Rust's `struct Lexer<'a> { .. }`, the
  `'a` written there only (VB25; an unmarked struct keeps main's meaning
  and refusals, with a help naming the mark, VB26; a static `str` beside
  the views is a field of an unmarked struct, VB27); VB2's inference and
  VB3 withdrawn. BLOCKER 1: a held result is a copy of the held loans only
  when the callee returns them as they are, otherwise a view made through
  them (VB28), and a view field takes through a view only a copy at that
  place or a deeper view of a deeply read-only part (VB29). BLOCKER 2:
  V-b1 never forms a `*str` to a str that isn't static; V-b2 must not at
  instances (VB34). BLOCKER 3: a drop is a use of the views when its drop
  glue reaches any `impl Drop` (VB33). The governing rule: the write rule
  is keyed on views of view structs (VB29: main's `*str` writes keep
  own.rs's rule), and `copied`/`cloned` are klc rules found last (VB31).
  Read-only is deep (VB32); `for x in &v` lends writably only if the body
  writes through `x` (VB30). The split stands; V-b2's sections are to be
  revised in their own round before Vb4 (BLOCKER 2's and MAJOR 4's
  rules). 82 probes with Rust twins (q32–q48 new). New decisions VB25–VB37,
  decided by Claude, for Graham to review (VB25's mark itself Graham's).
  **Vb0c**: V-b1's verification's answers (plan §37.24: 3 BLOCKER, 2
  MAJOR, 3 MINOR, 1 NIT, all answered), by Graham's ruling "converge by
  simplifying" (soundness first, no new relaxations). The write rule's
  third case is dropped: through a view of a view struct a view field
  takes only a static value or a copy of the same field (VB45). `held_of`
  is one rule (a view read out of a value holds that value's whole loan
  set) and fails closed (VB38, VB39). Read-only is deep through view
  structs, Rust's rule (VB40; Vb0b's `deep_writes` withdrawn, V-a's
  instances keep main's `const`). Calls lend through `held_of` (VB41);
  parts are composed at calls (VB42); no `*dyn` of a view struct in V-b1
  (VB43); the kinds walk gets `for x in e`'s arm (VB44). New costs:
  cross-field stores of held views (the lexer's peek, q49; q12b), trait
  objects of view structs (q19), copies of `x` in `for x in &v`, coarse
  `held_of`. 95 probes with Rust twins. New decisions VB38–VB45, decided
  by Claude, for Graham to review.
  **Vb0d**: V-b1's second verification's answers (plan §37.25: 2 BLOCKER,
  2 MAJOR, 3 MINOR, 3 NIT, all answered; the verifier judges V-b1 worth
  building with these fixed). A view parameter's own variable holds its
  held loan (VB46); `held_of` is a snapshot (VB47); the held results'
  fixpoint value is (class, part) (VB48); read-only is by place through a
  view struct, and a view struct holding a writable view can't be copied
  out of a read-only view (VB49, Rust's E0507; a `Lexer` of `str`s still
  copies); `&` of a view-holding `Option` only as `take`'s argument
  (VB50); VB39 for every use, scopes, costs (VB51). The peek (q49, q12b)
  is the first cost to win back, a follow-up step after V-b1 is built
  with its own adversarial check (the copy-peek is the way out until
  then). 107 probes with Rust twins. New decisions VB46–VB51, decided by
  Claude, for Graham to review.
  **Vb0e**: V-b1's third verification's answers (plan §37.26: 1 BLOCKER, 4
  MAJOR, 2 MINOR, 2 NIT, all answered; the verifier finds nothing BLOCKER
  or MAJOR left after them). A drop that runs code lends the value's
  loans as a `var self` call (VB56); `held_of` is one hidden variable per
  view local, joined by dataflow (VB53); `&` of a view-holding `Option`
  only as `take`'s argument through a view of a view struct, the result
  carrying the place's loans (VB55); the copy refusal by type at any
  depth (VB54); `H_p` writable only when the struct holds a writable
  view, and belonging to `p`'s value, not its places (VB52: the parser's
  shapes accepted again, u3_calc must accept); a whole read copies
  `held_of` (VB57). 122 probes with Rust twins. New decisions VB52–VB57,
  decided by Claude, for Graham to review.
  **Vb0f** (the last design round): V-b1's fourth verification's answers
  (plan §37.27: 0 BLOCKER, 1 MAJOR, 5 MINOR, 2 NIT, all answered; the
  verifier judges V-b1 ready to build). A copy into a hidden held
  variable whose `held_of` has no rule takes the view's own loans (a sound
  superset), and a `loop`'s `break`s are a join (VB58); `H_p`'s
  writability by VB49's retyping (VB59); drop rules scoped to view
  structs, so main's m/d1 is unchanged (VB60), and a drop through a view
  lends `held_of` at every `Ev::Drop` site (VB61); place resolution
  through the place loan for every view of a view struct (VB62). New
  cost: tokens given to `var self` methods of a struct holding a writable
  view (own the output); per-part `H_p` is the second cost to win back,
  after Vb1f-peek. The build's steps Vb1–Vb3 are final (plan §37.17.1).
  132 probes with Rust twins (u4b_ini_owned must accept). New decisions
  VB58–VB62, decided by Claude, for Graham to review.
  **Vb1–Vb3, V-b1 built** (branch `viewstructs`, main 24ef121 merged
  first; plan §37.28, §37.29): the mark (`struct Lexer<'a>`, VB25), held
  loans and held results, the checked write rule, read-only deep through a
  view struct, drops, `swap` and `take`, `for x in &v` (`ForEachRef`),
  closures capturing a `var` view struct by view, view items on a view
  struct's own `impl`, no `*dyn` of one; hover, quick fixes, `klc doc`'s
  badge, the extension 0.14.0, the guide's chapters 5, 6, 8, 12 and 21.
  Every probe as §37.16 predicts (q78's Kl program prints less than its
  twin; eight probes' incidental errors fixed in their test copies). The
  governing rule: 0 newly refused, 0 IR differences, diagnostics changed
  only by VB26's help line in 12 refused programs; the V-b1 corpus (1000
  programs with Rust twins): V-b accepts alone 0, refuses alone 199, all
  in §37.20's kinds; V-a's and E's corpora identical. New decisions
  VB63–VB74, decided by Claude, for Graham to review (VB63: a view item
  only on a view struct's own `impl`, VB37's static table left to V-b2;
  VB64: no marked union; VB65: `for` over a view binds one name; VB66–VB74
  the build's readings of §37). Next: the reviews, a verification, the
  board (kits built, not run), Vb1f-peek, V-b2's design round.
  **Vbf-1..Vbf-12, the built reviews' fixes, round 1** (plan §37.30; the
  tools review 2 BLOCKER, 3 MINOR, 4 NIT; the core review 1 BLOCKER, 1
  MAJOR, 3 MINOR, 3 NIT): an owning view struct given by value consumed
  once (Vbf-1), its drop using its views only where it drops (Vbf-1b); a
  view struct's trait `impl` method resolved to the `impl`'s function for
  the loans, with a fail-closed rule (Vbf-2); a whole assignment of a
  view-struct local writes its place (Vbf-7); `swap` through place loans
  (Vbf-8); the fixpoint by a worklist, once a compile (Vbf-3, Vbf-11);
  `type Item = Token` (Vbf-9); no raw pointer to a view struct (Vbf-10);
  texts, fixes and hovers (Vbf-4, -5, -6, -12; core NIT 3 is main's text,
  kept). After the fixes: the probes as predicted (q78 as before); the
  must-still-compile set equal; cmp.py over main's tree 0 newly refused, 0
  IR differences, diagnostics changed only by VB26's help line in the same
  12 refused programs; the V-b1 corpus (1200 programs, with "by value",
  "return by value" and "trait item" operations): both accept 499 (same
  output, `--checked --leak-check` clean), both refuse 449, V-b refuses
  alone 234 (all §37.20's kinds), V-b accepts alone 18, all a struct that
  owns nothing used after it was given by value: Kl copies it (§37.6; a
  copy shares its loans), Rust's isn't `Copy` (E0382).
  **Round 3** (the fixes' verification: 0 BLOCKER, 0 MAJOR, 4 MINOR, 3
  NIT; plan §37.30): no `*raw L` type at all (Vbf-13), `for x in e`
  reborrows `e` (Vbf-14), a generic trait `impl` method resolved to its
  template (Vbf-15), `print`/`==` read an owning view struct (Vbf-16), NITs
  (Vbf-17). The checks after it: as round 1's (0 newly refused, 0 IR
  differences, the same 12 help lines; the corpus's numbers unchanged).
  **Vbf-18** (a BLOCKER after round 3): `swap` of a part of a local is
  TH's element assignment (apart from the local's other parts); the
  checks as above.
  **Vbf-19, Vbf-20** (a BLOCKER, a MINOR): `swap(&h, &k)` of whole
  locals exchanges their values with their TH records exactly (a copy
  into a local that is also its source kept stale records: a use after
  free); a part takes the other side's part; two parts of one local get
  the union of its loans (sp4, which rustc accepts, stays refused:
  conservative). The corpus: V-b accepts alone 43 (25 whole-local
  `swap`s rustc refuses by its one lifetime, run clean `--checked`);
  VB75, exact exchange or rustc's union, waits for Graham. Plan §37.30.
  **Vbf-21** (a BLOCKER): a part read out of a local kept the local's
  `Vid`; past a join that dropped its `origin`, VB45 took a store of
  another part for a store-back (use after free). A part's `Vid` no
  longer stands in for an origin (`State::partial`); VB45 fails closed.
  **Vbf-22** (three BLOCKERs in VB45's store-back): V-b's own value
  identities (`State::vbid`: a part, a literal, a closure, a call's
  result are values of their own, `Ev::Fresh`), the forget form's
  origin inexact, no origin outliving the value it names (loops). Option
  B (a syntactic store-back) measured and not taken: it refuses q40 and
  two tests/run programs (a callee's held copy). fg2 an accepted cost
  beside sp4. Plan §37.30.
  **Vbf-23** (a BLOCKER): VB45 took a value from somewhere within the
  part (an inexact origin) for a store-back, so the part's views could
  be rearranged under the holder's value. Now an exact origin only at
  the part itself, any other only for a value of one view from within
  that view's own place. Plan §37.30.
  Follow-up (accepted costs, plan §37.30): a tuple or variant literal
  of a field's own reslices written in the store is refused (s6, s7c,
  s7d; rustc accepts), as is a two-view literal bound by `let` and then
  stored (s4; write it in the store). Later fix: split tuple literals
  written in the store element by element, as view-struct literals are,
  and give each variant its own leaf.
  **V-b1 merged** 2026-12-05 (main fast-forwarded to viewstructs
  4c13fa7; tests/ir.sums blessed, additions only: 150 lines). The
  final checks on bf36118 (Vbf-23; 4c13fa7 is docs only): `cargo test`
  release and debug 202 unit + 10251 suite, 0 failed; vscode-test 82 + 13
  + 53; cmp.py over main's tree (1598 programs, 10647 builds): 0 newly
  refused, 0 IR differences, diagnostics only VB26's help line in 12
  refused programs; the corpus (1200) as after Vbf-19. Vbf-23's
  verification: 0 BLOCKER, 0 MAJOR. The board (4c13fa7's kits): Linux
  1286/1286 normal and checked, the board's klc 101/101, bare metal 11/12
  ×2 (reaction needs a person), board-check --boot 19 PASS.

- **LT: named lifetimes** (plan §38; Graham, 2026-12-04, leaning to
  "Rust-style named lifetimes in function signatures and structs, with
  Rust's elision rules, so most code writes none"; branch `lifetimes`,
  from `viewstructs` 38b3139, to be rebased on main after V-b1's merge).
  **LT0**: the design, for the independent design review; nothing built.
  A lifetime is a name for a set of loans (Polonius's origins): bodies
  stay inferred by borrow.rs's dataflow, signatures label the placeholder
  loans (`Root::Param`, V-b1's `Root::Held` per lifetime), and an
  outlives relation drives three checks: returns, the store rule (S1
  outlives, S2 writable views apart; replaces VB45) and, at calls, the
  **store effect** (a setter's argument flows into the holder: Rust's
  invariance on loans). Syntax `*'a T`, `*'a const T`, `[]'a T`,
  `str<'a>`, `box dyn Tr + 'a`, `struct Two<'a, 'b>`, `fn f<'a, T: 'a>`,
  `impl<'a> L<'a>` or `impl L` (the declaration's names in scope); labels
  and lifetimes separate. Kl's elision E1–E9: Rust's three rules, counted
  by §9.5's reach filter, with main's and V-b1's meanings kept (a `str`
  in storage is `'static`, no input gives `'static`, V-b1's held results
  as "held elision", struct fields take the struct's one lifetime, YD3 as
  `box dyn`'s declaration default). Lifetimes live in side tables, never
  in `Type`, so mono and codegen can't change; the governing rule is
  proved from the design (§38.4.5). Three milestones: **LT1** (signatures,
  declarations, elision, the checker in concrete code), **LT2** (views in
  owners, `[dyn]`, boxes and trait objects with the mixed rule lifted;
  read-only plain views through generic code with an inferred `T:
  'static`; `iter()`/`iter_mut()`/`bytes()`), **LT3** (tools, a
  "Lifetimes" chapter). Measured: of the V-b1 corpus's 199 programs
  rustc accepts and V-b1 refuses, LT accepts all 199 (165 with no
  lifetime written, 34 setters with one), B1 (V-b2 as planned) none by
  its design (40 sketched), B2 (LT1 alone) 34; the 118 both refuse for a
  reason LT lifts are LT's soundness checks (~/.cache/kl-lt-tmp/corpus).
  The peek and q12b with nothing written (B1 needs Vb1f-peek);
  `xs.iter().map(..).sum()` with nothing written; 21 of §37.20's 31
  costs (B2 15, B1 0). 76 probes with Rust twins (~/.cache/kl-lt-tmp/
  probes), LT's verdict differing from rustc's only in Kl's kept
  meanings (5) and costs (3: a view made through a held view, closures
  returning views, a view of a global as `'static`). Found while
  designing: an iterator whose `next` returns a child of a writable held
  view would be read after free by a template holding two items, so
  only read-only plain views pass through generic code in LT2 (LD14;
  V-b2's plain mode tier W stays a later step). Estimate +5,900/−930
  lines (LT1 ≈ V-b1, LT2 ≈ V-a, LT3 a tools step); V-b1's held-loan code
  stays (as the one-lifetime case and E6). **Recommended** over B1 and
  B2; Vb1f-peek and V-b2 not to be built. Decisions LD1–LD30, decided
  by Claude, for Graham to review (plan §38.11); least-certain parts in
  §38.12 (LD16's generic argument first).
  **LT0b**: the design review's answers (plan §38.14).
  - The review: 6 BLOCKER, 4 MAJOR, 3 MINOR, 2 NIT, all answered by
    rules in §38's text. Its probes are rerun in
    ~/.cache/kl-lt-tmp/probes/review; LT0b agrees with rustc on all 22
    of them that have a twin, and keeps every main and V-b1 verdict.
  - The BLOCKERs' rules:
    - `'static` positions are checked at every call kind and literal,
      and own.rs reads a `str` as static by the position it comes from
      (LD31, LD32, LD25 revised);
    - results and store effects are routed by one outlives closure:
      declared, implied, equal and `T: 'x` (LD33);
    - a flow reaches the roots through place loans and every held set
      that snapshotted them, and fails closed otherwise (LD34);
    - `impl` methods take their trait's Regions, and E6 applies to
      inherent methods only (LD35);
    - a function value needs its `fn` type to cover it (LD36);
    - `holds_writable` looks inside owners, and a non-`'static` object
      counts as writable (LD37).
  - The MAJORs: E2's candidates are all input lifetimes, so V-b1's `m1`
    is kept (LD38); E3 wins in a marked struct's `[dyn]str` field
    (LD39); LT builds on V-b1 with Vbf-1 to Vbf-12, and a call with no
    body routes children (LD40).
  - The estimate redone: about +9,300 / −870 lines, 4.4 times V-b1 (LT0
    said +5,900).
  - The steps are now five (LD41), each with its size and reach:
    - **LT-S**: views stored in owners and trait objects in bodies, no
      new syntax; ≈ +1,750, wins 165 of the 199;
    - **LT1**: named lifetimes without flows; ≈ +3,240, wins none of the
      199 but 9 of §37.20's costs, the peek among them;
    - **LT1+**: the flows; ≈ +1,700, wins the 34 setters;
    - **LT2**: read-only generic code and `iter()`; ≈ +1,410;
    - **LT3**: the tools; ≈ +1,200.
  - Recommended: LT-S first, then LT1, and LT1+ only after LT1 is
    measured.
  - New decisions LD31–LD44, decided by Claude, for Graham to review.
  **LT0c**: the second verification's answers (plan §38.15).
  - The verification: 5 BLOCKER, 3 MAJOR, 3 MINOR, 2 NIT, all answered
    by rules in §38. It confirmed LT0b's closures of g1/g2, a5/a5e,
    n1/i1, m1, h1/h2 and l1/l2.
  - **LT-S is now confined by type** (§38.5.11, LD45/LD46):
    - it stores only views its types show (`view_like` through owners);
      `[dyn]str`/`[N]str` stay static and `box dyn` stays `'static`,
      bodies included;
    - so main's own gates (U, §9.5, rule 2, view parameters) are its
      boundary;
    - it has no flow: loans enter an owner only by element assignment
      on a local, and through views only VB45's stores happen.

    A 34-program boundary corpus with Rust twins agrees with rustc on
    29 and has 5 listed costs (~/.cache/kl-lt-tmp/corpus/boundary).
    Size ≈ +1,920 / −250.
  - The other rules:
    - a `str` reaching a `'static` sink passes own.rs and borrow.rs's
      roots (LD47);
    - LT1's S1 copies only the target's own placeholder, so setters wait
      for LT1+ (LD48);
    - a value-based type-argument test for `box dyn`/`[dyn]str` in LT2
      (LD49);
    - trait `impl` headers constrain no lifetime (LD50);
    - bounds are a routing channel (LD51);
    - concrete trait-impl calls keep V-b1-after-fixes' held class
      (LD52);
    - flows are linked on loans (LD53);
    - E2 counts parameters (LD54);
    - the steps' dependencies (LD55);
    - ED13's methods on view-holding `[dyn]`s (LD56).
  - Total ≈ +10,300 / −840 (4.9 times V-b1).
  - The V-b1 corpus was regenerated by Vbf (1,200 programs): LT accepts
    all 234 V-b1 refusals (LT-S 195, LT1+ 39); lt-progs regenerated.
  - Judgement: LT-S is ready to build as its own milestone. The first
    commit is the audit of V-b1's held/owner sites; a narrow
    verification of §38.5.11 first would be cheap insurance.
  - New decisions LD45–LD56, decided by Claude, for Graham to review.
  **LT0d**: the third verification's answers (plan §38.16; it found 3
  BLOCKER, 1 MAJOR, 4 MINOR and 1 NIT, all in LT-S). The fixes:
  - a `*dyn` of a view struct holds the place loan and the struct's
    loans in its own set, so dyn results are children of all of them
    (LD57; VB43 is the fallback);
  - element stores are checked apart against the whole root local
    (LD58);
  - `swap` of locals exchanges both sets, while `swap` through views and
    `take` are refused in LT-S (LD59, rule 3b);
  - a complete audit list of type predicates with their LT-S arms,
    which becomes the build's first commit (LD60);
  - `alloc` of view-like types is refused (LD61);
  - owners never hold view closures or V-a instances (LD62);
  - by-value iteration of owners is refused (rule 8).

  The boundary corpus has 57 programs: 48 agree with rustc, 0 are
  accepted where rustc refuses, and 9 are listed costs. LT-S is
  ≈ +2,350; the total ≈ +10,700. Judgement: LT-S is ready to build
  after a narrow recheck of §38.5.11. The audit list and the tests can
  start first.
  **LT0e**: the LT-S recheck's answers (plan §38.17: 4 BLOCKER, 2
  MINOR, 3 NIT).
  - Rule 7 (`*dyn`) is for view structs and enums only, with U applied
    to a coercion's `impl` arguments (LD63).
  - Rule 3b checks a part swap apart against the root local's other
    parts. V-b1's own `h1` hole has gone to V-b1 as Vbf-18.
  - A new `holds_held` (true for every rule 1 owner) keys LT-S's six
    sites, while V-b1's `holds_view_struct` keeps its meaning (LD65).
  - Rule 3 is stated over places reached through owners (LD64).
  - dyn_methods.rs gets its own row (LD66).
  - New invariant 30: every view of a rule 4 target carries its held
    set.

  The boundary corpus has 69 programs: 59 agree with rustc, none is
  accepted where rustc refuses, and 10 are listed costs. LT-S ≈ +2,520.
  Recommended: recheck rules 3, 3b and 7 and the audit table before
  building the checker rules; the predicates, `holds_held` and the tests
  can start now.
  **LT0f**: the fifth round's answers (plan §38.18: 2 BLOCKER, 2
  MAJOR, 2 MINOR, 3 NIT).
  - New rule 3c is one table of how every LT-S store and exchange
    updates loans.rs's per-path records (LD67, LD68):
    - swaps of two whole locals, or of two tuple-like parts of one
      local, exchange the records exactly (the V-b1 forms are Vbf-19
      for `sw6` and Vbf-20 for `sp1`);
    - a store inside a leaf unions the record; only a whole-leaf store
      replaces it.
  - Rule 3 checks a store apart against everything the leaf held
    (LD69).
  - LD63's check is `targs_ok` with its tiers, on each selected `impl`
    (LD70), so `dy3` keeps compiling.
  - The raw-pointer gates key on `holds_held` (LD71).

  The boundary corpus has 79 programs: 69 agree with rustc, none is
  accepted where rustc refuses, and 10 are listed costs. LT-S ≈ +2,710.
  Judgement: LT-S is ready to build, with rule 3c's unit tests first.
  **LT0g**: the sixth round's answers (plan §38.19: 2 BLOCKER, 3 MINOR,
  3 NIT), taking the simplest sound option for swaps.
  - Swaps (LD72):
    - exact exchange of records only for two whole locals and for two
      sibling parts with no owner on either path;
    - every other same-local swap uses V-b1's forget form (union at both
      sides and every holder between, facts dropped);
    - every swap fires its local's taint.
  - Leaf stores are checked unconditionally, refused where made (LD73).
  - `holds_held` excludes `[dyn]str`, `[N]str` and `box dyn` (LD74; main's
    `gr1` kept).
  - The "matches V-b1" claim is corrected: LT-S replaces V-b1's
    forget-only Vbf-19/20 in the two exact cases.

  The cost: `fg2`, a non-sibling swap inside a callee, then a tuple of
  the parts. The boundary corpus has 88 programs: 77 agree with rustc,
  none is accepted where rustc refuses, and 11 are listed costs. LT-S
  ≈ +2,740. Judgement: ready to build, with rule 3c's unit tests first.
  **LT0h**: the seventh round's answers (plan §38.20: 1 BLOCKER, 1
  MAJOR, 3 NIT).
  - LT-S adopts V-b1's committed swap code exactly (kl-vb f9fb776:
    `swap_views`, `forget_facts`), extended to owner paths (LD75):
    - two places of one local forget all its records, with a fresh
      `Vid`, which closes `og3` and `sf1`;
    - two whole locals copy each other exactly;
    - a part with another local is TH's `ElemAssign` (in-leaf for
      owners).
  - Rule 3c names all six per-path records.
  - The "today" column is now V-b1 after its fixes (klc-vbfix).

  The boundary corpus has 93 programs: 80 agree with rustc, none is
  accepted where rustc refuses but the Kl-only `og3b`, 12 are costs (with
  `sp4`), and none is accepted by V-b1 after its fixes and refused by
  LT-S. LT-S ≈ +2,700. Judgement: ready to build.
  **LT0i**: the eighth round's answers (plan §38.21: 1 BLOCKER from
  V-b1, 1 MAJOR, 3 NIT).
  - A part's `Copy` takes a fresh `Vid`, and VB45 fails closed without
    an exact `origin` (LD76, citing V-b1's Vbf-21; closes `vj1`, `vj2`).
  - The in-leaf flag takes the leaf row's fact rule (LD77; closes
    `lf1`).
  - LD75 names the owner-aware place walk as its third change; the gate
    keeps `|| held`; an in-leaf `Part` is `exact: false`.

  The boundary corpus has 97 programs: 84 agree with rustc, none is
  accepted where rustc refuses but the Kl-only `og3b`, and 12 are
  costs. LT-S ≈ +2,740. Ready to build once Vbf-21 lands in V-b1.
  **Graham, 2026-12-04** ("Go with all your recommendations"): LD1–LD87
  approved, LT-S's costs included (LD78, LD80, LD81, the closure
  capturing a `var` owner); LT-S merges into main once its fix
  verification is clean; LT1 next, LT1+ decided after LT1 is built and
  measured; LD28 (V-b2 and Vb1f-peek superseded by LT); the syntax kept
  (LD3, LD14, LD17, LD18).
  **LT-S built** (2026-12-04, branch `lifetimes`, tag `LTS-start`,
  commits LTS1–LTS5; plan §38.23; NOT merged into main: Graham's ruling).
  Views stored in owners, confined by type, as §38.5.11 says: `[dyn]S`,
  `[2]S`, `box S`, `[dyn]*const T`, an owning view struct in an `Option`
  or tuple, `*dyn` of a view struct; no syntax, no named lifetimes.
  - Decisions of the build (decided by Claude, for Graham to review),
    LD78–LD87: a store through a view of an owner takes only static values
    (LD78, fail closed; VB45 isn't judged below a leaf); the mixed rule
    lifted exactly for aggregates holding an owning view value (LD79);
    `[x; n]` of a writable view refused (LD80); by-value `for` over any
    sequence of view-holding elements refused (LD81); raw places carry no
    loans (LD82, lib/slice.kl's `swap_at` under `insert`); `.len` reads an
    owner (LD83); a view struct holding itself through `box` (LD84);
    appends write through place loans (LD85); a slice of view structs is
    one holder (LD86); owner literals are values of their own (LD87).
  - Checks (plan §38.23): cmp.py against main 0 newly refused / 0 IR
    differences, against V-b1 (bf36118) the same; cargo test release and
    debug 206 + 10,786 passed each, vscode-test 53; boundary corpus 101/101
    as expected (0 accepted where rustc refuses but the Kl-only og3b, w4);
    lt-progs 195 accepted with rustc's output, 165 refused; V-b1 corpus
    nothing newly accepted that rustc refuses; compile time as V-b1's.
    Board kits built (52b1d66), for the supervisor to run.
  - Built reviews' fixes LTSf-1..5 (round 1: LD88–LD91) and LTSf-6..9
    (round 2: LD92 VB49 through read-only views of owners, LD93 whole
    assignment of an owner writes its place; LD90's cost recorded): plan
    §38.24. Round 2's verification clean for soundness. Accepted costs,
    with follow-ups:
    - writes through an element's views in `for x in &ws` / `for x in a`
      (`x.w.push(1)`) are refused; use `ws[i].w.push(..)`. Follow-up:
      count them in `H::ForEachRef`'s kinds walk;
    - an `Option` element read through a read-only owner (`match b[0]`,
      `b[0].is_some()`, `b: *const [dyn]Option<W>`) is refused, as V-b1's
      `match b.o` through `*const H`;
    - follow-up (NIT): LD88's help for a dereferenced sequence should say
      `(*b).len` / `(*b)[i]`, and its error writes `&p` for `for x in p`.
  **LT-S merged** 2026-12-05 (`lifetimes` 665944b into main, merge commit
  ec4a014; Graham's approval of 2026-12-04 night, its fix verification
  clean). Board on 665944b's kits: Linux 1378/1378 twice, bare metal 11/12
  twice (`reaction` needs a button press, as always), board-check 19 PASS;
  the native kit first failed 4 bare-metal builds with "No space left on
  device" (the supervisor's leftover klc copies in the board's 60 MB
  /tmp), rerun after the reboot: 101/101. The merged tree's sources are
  665944b's exactly; tests/ir.sums re-blessed on the merge: 2105 lines,
  every line of both sides kept, none changed or removed.
  **LT1 built, its first cut** (2026-12-05, branch `lt1`, tag
  `LT1-start`, commits LT1a, LT1b, LT1c; plan §38.26). Named lifetimes in
  the signatures of functions and inherent methods (`fn longest<'a>(x:
  str<'a>, y: str<'a>) -> str<'a>`, named results, `'static`, `impl<'a>
  Lexer<'a>`, E5), one lifetime per struct or enum; hover shows them, the
  guide has a Lifetimes section (chapter 6) and the grammar (chapter 21).
  Not built: LT1b-2 (two lifetimes per declaration), LT1x, LT1+, LT2,
  LT3; each refused "not yet".
  - Decisions of the build (decided by Claude, for Graham to review),
    LD130–LD139: a written non-`'static` lifetime on a `str` in storage
    "not yet" (LD130); no written lifetime in a trait's methods, E5 for
    inherent methods only (LD131); fields take only their declaration's
    lifetime, globals, `where`, bounds, `fn` types, `+ 'a` "not yet"
    (LD132); named held results judged by `held_classes` (LD133); LD31
    accepts copies of a `'static` placeholder only (LD134); LD36 is "no
    written `'static` in a function value" (LD135); `Self` under a
    written header is elided (LD136); LD32 for `str<'static>` parameters
    only (LD137); regions computed again after the traits' view targets
    (LD138); the one-input error's help (LD139).
  - Checks (plan §38.26): cmp.py against LT-S (klc-ltsf2) 0 newly
    refused, 0 IR differences (q48 newly accepted, rustc too); the
    review probes keep LT-S's verdicts; lt-progs, boundary and V-b1
    corpora no verdict changed; the LT1 corpus (200 + 532 programs with
    Rust twins) 0 refused that rustc accepts, 0 accepted that rustc
    refuses but Kl-only judgements the elided forms already make.
  - **LT1's built reviews** (core: 1 BLOCKER, 2 NIT; tools: 1 MAJOR, 3
    MINOR, 7 NIT) and **the fixes LT1f-1..4** (plan §38.27): a declared
    `'a: 'static` laundered a view (use after free) and is now "not yet",
    every `'static` test reading the outlives closure (LD140); projection
    results under a trait bound routed by their lifetimes; `klc doc`
    shows lifetimes; LD139's help is code; the NITs. cmp.py against LT-S
    and against main 0 newly refused, 0 IR differences; corpora
    unchanged.
  - LT1f-5 (the fix verification's 2 MINORs: j8's "name the lifetime",
    a trait method's `box dyn + 'static`). Main 128c315 (V-b1, LT-S)
    merged into lt1 (26b34e0); cmp.py against main 128c315's klc and
    against klc-main 0 newly refused, 0 IR differences; cargo test release
    and debug 214 + 11,030 each; ir.sums +36, none changed; board kits
    built at de051ff for the supervisor to run (plan §38.27).
  **LT1 merged** 2026-12-05 (main fast-forwarded to `lt1` 9dbf12d, code
  de051ff; Graham's night ruling: merge if clean). Board on de051ff's
  kits: Linux 1402/1402 plain and checked, native 101/101, bare metal
  11/12 twice (`reaction` needs a button press, as always), board-check
  19 PASS. Final verification 0 BLOCKER / 0 MAJOR; cmp.py against main
  128c315 and pre-V-b1 main: 0 newly refused, 0 IR differences.

**Graham's decisions of 2026-12-02 (day):** CC as its own fix; VA26 "loans
by type" (his choice, after VA19 was broken); OP-D1 accepted (an implicit
trait call is refused exactly where its explicit form is; the sound forms
wait for V-a). Every other decision of TH (THD1–THD6), CC (CC-D1–CC-D4),
OP (OP-D2, OP-D3), J-b (JD59–JD66) and V-a's design (VA1–VA28, with
§32.19's list of refusals rustc accepts) accepted.

**Graham's decisions of 2026-12-04:** every pending decision accepted:
V-a's VA29–VA38 (§32.28), TH's mc1 (TH-f20, the newly refused program),
E's ED1–ED42 (ED26 his own), Y's YD1–YD70 (including the flagged YD33,
`*dyn` of view closures, and YD38, no interrupt-driven callback tables).
Next, at his word ("start all parts of the next steps"): the board's
klc, the extension and the guide page brought up to main; Y's
verification NITs fixed; milestone V-b (the rest of V, plan §32's
sketch) started with its design. Done the same day: the board's /usr/bin/klc is
main 30ad7b4's (cross-built; a `box dyn` and `collect` program builds
and runs on the board), extension 0.13.0 installed, guide page v30.

Each by milestone I's route: the design, an independent design review,
the build, core and tools reviews with verification, the board, the merge
(merging without Graham after the board tests, as in §1f).

**Graham's decisions of 2026-12-04 (night)** ("Go with all your
recommendations"): V-b1's VB1–VB75 accepted, VB75 as the exact exchange
(Kl accepts 25 whole-local `swap` programs rustc refuses, all sound); V-b1's
costs sp4, fg2, s4, s6, s7c, s7d accepted; LT's LD1–LD87 (plan §38.11,
§38.23) and YN2 accepted; LT-S to be merged once its fix verification is
clean (its costs LD78, LD80, LD81 and a closure capturing a `var` owner
accepted); then LT1 (named lifetimes in concrete code), LT1+ decided
after LT1 is built and measured; V-b2 and Vb1f-peek superseded by LT
(LD28); LT's syntax kept (LD3, LD14, LD17, LD18). For the night, while he
is away: LT1 may be merged without him if clean (final verification 0
BLOCKER and 0 MAJOR, the governing rule, the board); if LT1's fourth
fix round's verification still finds a BLOCKER, LT1 stops at a clean
commit with its open holes recorded here.

**Graham's decisions of 2026-12-05:** after LT1, in order: LT1x (cross-part
stores and the merge: the peek, q12b, w06), then LT2 (read-only views
through generic code), with LT3's tools after each; LT1+ NOT in scope
(held until real code needs the setters). Same merge rules for LT1x, LT2
and LT3 as for LT1 (merge and push without him if clean; stop after a
fourth fix round that still finds a BLOCKER). Until 20:00 as many agents
in parallel as useful, after that 2–3 at a time. Extra streams approved:
LT2's design at once, LT3a (LT1's tools), LT-S's follow-ups, LT1b-2 (two
lifetimes per declaration). Plan sections and decision ranges: LT1x §38.28
LD150–LD199; LT2 §38.29 LD200–LD249 and LD400–LD449; LT1b-2 §38.30
LD250–LD299; LT-S follow-ups §38.31 LD300–LD319; LT3a §38.32 LD320–LD349;
OWNFIX §38.33 LD350–LD369 (a use after free in main found by LT2's design
review, fixed fail-closed under the 2026-12-04 ruling for such holes).
**LT3a, LT1's tools and guide (2026-12-05, branch `lt3a`, plan §38.32,
LD320–LD329):** the language server knows each `'name` as a label or a
lifetime bound by its declaration (a function's, an `impl`'s, a struct's
with the `impl`s naming it): hover (a function's signature with every
lifetime, the elided ones named; a lifetime's binder and bounds), go to
definition, references and rename of lifetimes (and of labels' definition
and references), semantic tokens (lifetime, label), the quick fix "name
the lifetime the result lives for"; `klc doc` shows `T: 'a` and an
`impl<'a>` header above its methods; `klc fmt` tests for every position;
the TextMate and Vim grammars tell labels from lifetimes; extension
0.15.0; the guide's chapter 6 Lifetimes section, chapters 5, 8, 11, 21,
22 and the README brought up to LT1. Tools only: cmp.py 0 differences.
Left for LT3 after LT1x, LT1b-2, LT1+ and LT2: §38.32's list. Its review
(0 BLOCKER, 3 MAJOR, 5 MINOR, 5 NIT) fixed in LT3a2 (§38.32.1, LD330–LD334:
the hover keeps `where`, shows a trait's methods and non-view results as
written, another module's functions by their types; the guide's `'static`
view structs and `where` clauses corrected; "name the lifetime" offers
`*const Lexer<'a>` first); cmp.py against main a984fb6 0 differences, both
suites and vscode-test pass, board kits built (not run). Main 9806873
(OWNFIX, LT-S follow-ups, LT2, LT1x) merged in (ea79197; §38.32's record),
the tools checked on the peek and `iter()`, LT3a3's two hover NITs; cmp.py
against 9806873 0 differences (13,692 builds), both suites 264 + 12,043.

**LT1x designed** (2026-12-05, branch `lt1x`, plan §38.28; nothing built;
revised in LT1x0b after its review, §38.28.13, and in LT1x0c after the
verification, §38.28.14: ready to build). LT1x covers cross-part
stores and the merge. It wins the lexer's peek, q12b and `w06` with
nothing written.
- **Cross-part stores.** `held_write` accepts a store that Vbf-23 refuses
  when all of these hold: the via is a parameter's own held value (or a
  copy of it); the value comes from the same held value, with loans in
  its held set; the target is a view struct or enum holding no writable
  view; the path is non-empty; and the function is plain (not a closure,
  a trait's method or provided body, or an `export fn`).
- **The `xpart` summary.** It is reachability over direct calls.
- **The merge.** After a call of an xpart function, the caller forgets
  the per-path records of the variables that the call's lent closure
  reaches, and only those.
- **What reaches an xpart function.** Only direct calls: function values,
  closures and trait methods (provided bodies included) that would reach
  one are refused "not yet".
- **Answers.** The verification's m1–m3 are refused, and
  a6/a7/a8/a10/a11 keep LT1's verdicts.
- **The governing rule** holds by construction: nothing sets the summary
  in a program LT1 compiles.
- **Probes.** 61 with Rust twins: none accepted that rustc refuses, and
  14 costs (LT1x0c added c14, a whole store through `self`). No corpus
  program becomes xpart.
- **Size.** ≈ +420 src and +170 unit tests, in three steps (LT1x-a, LT1x-b,
  LT1x-c).
- **Decisions** LD150–LD163 (14), decided by Claude, for Graham to
  review.

**LT1x built** (2026-12-05, branch `lt1x`, plan §38.28.15: LT1x1 81de3f1
the summary, the merge and the gates; LT1x2 3b5e8f1 R1 and its notes;
LT1x3 8b39171 the hover and the guide). Not merged, not run on the board.
- **Wins.** The peek, q12b, w06 and the other W probes, as tests/run
  `lifetimes_xpart_*` (q12b and q49 moved from tests/fail); swap2 loses
  its `r.a` error.
- **The governing rule** (cmp.py): LT1 26b34e0 against LT1x over LT1's
  tree, 12,435 builds, 0 newly refused, 0 IR differences; diagnostics
  differ only in 31 tests/fail programs (28 gain R6's note, swap2 loses
  `r.a`, q12b and q49 accepted). LT1x-a alone: all identical.
- **Corpora.** The existing ones (2,203 programs) and the LT1/LT review
  probes: no verdict changes. LT1x's own corpus
  (~/.cache/kl-lt1x-tmp/corpus, 388 programs with Rust twins): nothing
  accepted that rustc refuses but LT1's Kl-only g01 kind (32 `touch`
  controls, all accepted by LT1 too); the merge refuses 32 attacks and
  costs 0 programs rustc accepts (measured against a klc with the merge
  off).
- **Decisions** LD164–LD166 (LD164: R1 (b) checks that the origin's path
  stays in the target's own parts, since c11's value isn't LD108-fresh as
  the design assumed; fail closed), for Graham to review.
- Main (e76c487, LT1) merged into `lt1x` (18448b6): cmp.py against it
  as against LT1; `cargo test` 227 + 11,350 release and debug; ir.sums
  +75 lines, none changed.
- **Fix round 1** (plan §38.28.16, LT1x8 onwards, LD167–LD170): the built
  reviews' B1 (a function value of an xpart function in a global's
  initializer or an associated constant wasn't refused: a use after free;
  now refused wherever the program holds an expression) and B0 (main's
  LD36 gate had the same hole; the same walk closes it, a hole fix that
  newly refuses only such programs: none in main's tree or the guide);
  R6's (d) note first; messages and hover name what a function does
  (stores, or calls the function that stores); the local-lexer cost
  class listed (§38.28.11); stronger unit tests; the debug aids deleted.
  Main a984fb6 (OWNFIX) merged (bf6dd1b). cmp.py against a984fb6 and
  against LT1: 0 newly refused, 0 IR differences, the same 31 tests/fail
  programs' diagnostics. `cargo test` 228 + 11,425 release and debug;
  vscode-test 85 + 13 + 53; board kits rebuilt at 6f7bd2c (not run).
**LT2 designed** (2026-12-05, branch `lt2`, plan §38.29, LD200–LD219;
not built). Read-only plain views through generic code and the borrowing
iterators: `str`, `*const T`, read-only view structs and rule 1 owners
as type arguments; `xs.iter()` with `map`/`filter`/`sum`/`collect` into
`[dyn]*const T`, `bytes()`, `copied()`, `cloned()`, `Sum<*const N>`;
`iter_mut()` in concrete code only. Templates aren't checked again; the
boundary is: R1 read-only only, R2 `'static` sinks (`box dyn`, raw
pointers, written `T: 'static`) on the instances after mono, R3 nothing
hidden in a result type (a str at a storage context only static in,
static out), R4 no store effect (LT1+'s), R5 results as children of the
arguments' held sets through bounds (VA5's copy was a use after free:
s15, s16), R6 V-a's VA8, R7 own.rs never reads a plain view argument's
str as static (s07–s09), R9 `filter`'s `*const *const T` closure
parameter a held view. Probes ~/.cache/kl-lt2-tmp/probes: 22 wins, 25
soundness refusals, 12 costs, 6 governing, each with its Rust twin; no
existing corpus has generic code (boundary: 1 win). ≈ +2,350 in three
steps LT2a, LT2b, LT2c. Moved out: type-invisible holders (`box dyn +
'a`, non-static `[dyn]str`, LD25/LD49) to LT2x, writable views (V-b2's
tier W) to LT2w. Least certain: R9 and R7's own.rs audit.
  **Revised in LT2-0c** (plan §38.29.12, LD220–LD237) after two design
  reviews (core: 9 BLOCKER, 1 MINOR; rest: 4 BLOCKER, 1 MAJOR, 3 MINOR,
  2 NIT) and the coordinator's ruling. The scope is narrowed: plain
  views are admitted only into an audited set of klc's library templates
  (`iter`/`bytes`/`copied`/`cloned`, the adapters, the consumers,
  `collect`/`partition`/`unzip`, `Sum`/`Product`). Each admission is
  recorded, and every rule keys on the record. Program templates and
  generic types keep U's refusal, "not yet" (LT2u).
  - **The scope removes** core B1–B8's program-template cases, rest B2
    and B8.
  - **Answered by rules:** core03 (R3′ on the normalized result), B9 and
    rest B3 (R9 in place only), rest B1 (the record, and a backstop after
    mono), MAJOR 1 (`Fn`-bounded parameters aren't a store channel).
  - **rest B4** (m01, a `vs_self` trait `str` read as static) is main's
    hole, fixed on `ownfix` (§38.33). LT2 assumes that fix.
  - **Probes:** 70 (17 wins, 28 soundness, 19 costs, 6 governing).
  - **Size:** ≈ +1,890.
  - **Least certain:** the record's completeness, the audit, R9's
    in-place walk.

  **Revised in LT2-0d** (plan §38.29.13, LD238–LD249) after the
  verifications (core: 1 BLOCKER, 1 MAJOR; rest: 1 MAJOR, 5 MINOR):
  - **Pre-typed closures** (core V1): R9 now requires a closure literal
    at the set's positions that hand a view of an item to a closure; a
    closure variable, fn item or function value is "not yet".
  - **`collect` into `Option`/`Result`** (core V2, rest MAJOR 1): R3′
    now walks every admitted call's whole normalized result.
  - **`iter()`, coercions, ownfix** (core V3, V4): `iter()` applies the
    slice check itself; a `dyn` coercion is not an admission; LT2b
    merges after ownfix.
  - **The record** (rest's g08, NIT 1): made only after every exemption,
    and keyed by a call id.
  - **R9 addresses** (rest MINOR 1): `&*x` is refused.
  - **`IntoIter` and the flag** (rest MINOR 2): `IntoIter` beside a set
    iterator is "not yet"; the admitted flag is set on every reach.
  - **The binding privilege** (rest MINOR 3): klc's library files.
  - **`max`/`min`** (rest MINOR 4): they join the set.
  - **`copied()` over view structs** (rest MINOR 5): argued both ways.

  Probes: 84 (19 wins, 33 soundness, 25 costs, 7 governing). Size
  ≈ +2,060.
  **LT2-0e** (plan §38.29.14, LD400–LD401): the final verification (0
  BLOCKER, 0 MAJOR, 0 MINOR, 3 NIT) judged LT2 ready to build. Its NITs
  are fixed:
  - R3′ stops at closure captures;
  - `collect_result`'s `E` sentence is corrected;
  - call ids are listed on every call the checker builds, with a debug
    assertion;
  - `Ord.max`/`clamp` on view structs are admissions (`!=` already
    compiles today).

  It also lists what the build reviews must attack: call ids, R9's
  literal check and in-place walk, the held placeholder for non-struct
  targets, and ownfix before LT2b. Probes: 87. Next: LT2a.

**LT2 built** (2026-12-05, branch `lt2`, plan §38.29.15, LD402–LD412):
LT2a1 (call ids on `H::Call`/`H::DynCall`, the admission record, the
audited set of 100 templates, the backstop after mono, admissions off),
LT2b1 (admissions on; R5's children, R7, R9 literal only and in place with
a held placeholder), LT2c1–c3 (lib/iter.kl's `//# views` region: `iter()`,
`iter_mut()`, `bytes()`, `copied()`, `cloned()`, `Sum`/`Product` over
`*const N`; the probes as tests; the guide), main e76c487 (LT1) merged.
The governing rule: cmp.py against main's klc and LT1's, 11,493 builds
each, all identical. The 87 probes as designed (21 W with rustc's output,
7 G, 34 S and 25 C refused); LT2's corpus of 216 with Rust twins: 0
accepted that rustc refuses, 16 costs (LT2u, LT2x); the other corpora
unchanged. cargo test release and debug 225 (1 ignored) + 11,393 passed
with one `klc doc` check failing, fixed in LT2c5; vscode-test 85 + 13 +
53; ir.sums +81. Board kits built at 614343e, not run. ownfix isn't in
main: LT2b's merge waits for it (LD242). **Fix round 1** (LT2d1,
bac3fc9; plan §38.29.15.1, LD413–LD415): the built reviews' BLOCKER (a
program's generic `impl` for `iter.Iter<T>` got plain views judged by
nothing; a use after free in release) closed by two nets: the `impl`'s
parameters judged at every `vs_self` call, and such an `impl` refused at
its declaration; an override admits only by its own identity; a trait
object coercion of an adapter over `iter()` refused as LD241 says; LSP
completion of the five built-ins; 30 more tests/fail. Main a984fb6
(OWNFIX) merged in (6500f98); m01's test runs. cmp.py against
a984fb6's klc: 11,604 builds identical; cargo test 229 + 11,488 (the one
failure, `klc fmt` on seven new tests, fixed); vscode-test 85 + 13 + 53;
corpora unchanged; kits rebuilt. Next: round 1's verification, then the
merge (ownfix, LT2b's prerequisite, is in).
**LT-S's follow-ups built** (2026-12-05, branch `ltsfu` from `lt1`
26b34e0, commits LTSfu1..; plan §38.31; not merged). The three items
above: (1) writes through an element's held views in `for x in &ws` /
`for x in a` (`x.w.push(1)`) are accepted. The cause was not the kinds
walk, which already counts them, but the loop's own view, which reborrowed
the owner's held loans: it is now made through the sequence's place loans
only (LD300); every `iter_mut` twin accepted, the use-after-free attempts
(growing the sequence, children of the held view across passes, `break`,
`continue`, nested loops, closures, swaps, view enums, parameters,
read-only owners) refused. Kl-only: a write through another copy of an
element's held view while the loop reads (LD301, main's index-form
judgement). (2) A `match`/`if let`/`while let`/`is_some` on an element or
field reached through a read-only view copies into read-only bindings
(LD302): `match b[0] { Some(W { w }) => .. }` and `b[0].is_some()`
accepted (V-b1's `match b.o` forms too); binding a whole `W` by name stays
refused (rustc's `&W` binding mode, left as a cost, with a help). (3)
LD88's error quotes the loop as written and its help says `(*b).len`;
main's loop note likewise (LD303). Checks (plan §38.31.5):
- cmp.py against main 128c315 and against LT1: 0 newly refused, 0 IR
  differences, and no diagnostics change outside the new tests (against
  main, only LT1's own 21);
- cargo test release and debug, 222 + 11,138 each;
- lt-progs, the boundary corpus and the V-b1 corpus unchanged;
- the review probes change only verify2's r05, r07, r07b, r08 and r08b,
  now accepted, as rustc accepts them.
  **LTSfu5** (the independent review: 0 BLOCKER, 1 MAJOR, 1 MINOR, 2 NIT;
  plan §38.31.6). MAJOR 1 was **a hole in main 128c315, fixed here**
  (LD304). An owner of writable views bound through a read-only view
  (`[]const *[dyn]i64`) wrote through its elements, a use after free
  under `--checked`. A `[]const` of writable views is now read-only
  through its elements, and `view_writes` counts it. LD301 was widened to
  writes through any copy (j02), the fail tests were made to reach their
  hazards, and LD88's help binds the loop's own name. Checks (§38.31.7):
  against main 0 newly refused and 0 IR differences; against LT1, newly
  refused only the hole's 5 new fail tests; cargo test release and debug
  223 + 11,154 each; corpora unchanged.
  **LTSfu7** (the verification of LTSfu5/6: 0 BLOCKER, 2 MAJOR; plan
  §38.31.8).
  - MAJOR 2, a regression: LTSfu5's `view_writes` arm refused sound
    programs main accepts (q01, q06). It is dropped.
  - MAJOR 1, the rest of main's hole: LD304 now covers `[N]` and `box` of
    writable views read through a read-only view (`ro_type`, and `*e`).
    u01–u03 and u05–u07 were uses after free in main 128c315.
  - Merged main e76c487 (LT1) after it.
  - Final checks with OLD = main e76c487:
    - cmp.py over main's tree: 0 newly refused, 0 IR differences, 0
      diagnostics differences;
    - cmp.py over this tree: newly refused only the hole's 11 new fail
      tests;
    - corpora unchanged;
    - cargo test 224 + 11,182 release and debug;
    - tests/ir.sums +6;
    - board kits built at 1c23589.
  **LTSfu9** (the re-verification: 0 BLOCKER, 2 MAJOR; plan §38.31.9–10).
  - MAJOR 1, a regression: `&` through a read-only view is again a
    `*const` of the declared type (LD305).
  - MAJOR 2, the view-struct half of main's hole: `[N]` of view structs
    keeps VB54 (LD306), and an owning scrutinee's view-struct part isn't
    bound whole through a read-only view (LD307). x01, x02 and x10 were
    uses after free in main e76c487 and a984fb6.
  - Merged main a984fb6 (OWNFIX).
  - Checks with OLD = main a984fb6:
    - cmp.py over main's tree: 0 newly refused, 0 IR differences, 0
      diagnostics differences;
    - cmp.py over this tree: newly refused only the 21 hole tests;
    - corpora unchanged;
    - cargo test 226 + 11,268 release and debug;
    - tests/ir.sums +3;
    - board kits rebuilt (§38.31.10).

**OWNFIX** (2026-12-05, branch `ownfix` from main 128c315, plan §38.33,
LD350–LD353): LT2's design review found (BLOCKER 4) a use after free on
main and LT1: own.rs judged a view struct's own trait `impl`'s call by the
trait's declaration (`-> Self.Out`, no source), so its `str` result was
static and could be stored in a global, field, element or `[dyn]str`.
The class, probed by route (~/.cache/kl-ownfix-tmp/probes, 71 probes, with
Rust twins; 36 more by the independent review): only that `H::Call` arm
(view structs' and view enums' `impl`s), every route found fixed (own.rs
now takes the `impl`'s own function, as borrow.rs did since Vbf-2; fail
closed where a declaration can't vouch). cmp.py against main 128c315: 0
newly refused, 0 IR or diagnostics differences; the three corpora
unchanged. Cost (LD353): such a result is never static, as main's
inherent `w.get()`, so every storage of it is refused, local or not,
whatever the struct holds; sound Kl-only refusals (rustc accepts e.g. the
local array and `W<'static>` twins). Review: 0 BLOCKER, 0 MAJOR, 2 MINOR,
2 NIT, all fixed in OWNFIX3. For Graham to
review: LD350–LD353; merge before LT2 builds on it.

**OWNFIX merged 2026-12-05** (main fast-forwarded to 7c27f2d, which merged
main e76c487 into OWNFIX3 6d4abfb). Merged head: cargo test release and
debug 214 unit + 11,095 suite, 0 failed; tests/ir.sums 2,152 lines (OWNFIX
+12, none changed); cmp.py against a klc of e76c487 over its tree and the
guide (1,956 programs, 12,435 builds): 0 newly refused, 0 IR or diagnostics
differences (11 run-output noise rows: paths.kl, link failures in both).
Board (kits from 7c27f2d): Linux 1,410/1,412 plain and checked (the two
manual programs), native 101/101, bare metal 11/12 plain and checked (the
known `reaction` switch demo), board-check 19 PASS. Left: LD352 (the
raw-pointer escape warning doesn't follow view structs) is a follow-up;
LT2 must merge this main before its LT2b merges (LD242).

**LT-S follow-ups merged 2026-12-05** (main fast-forwarded to ltsfu 0974736,
plan §38.31, LD300–LD307). Three fix rounds; the final verification
(~/.cache/kl-ltsfu-review/verify3.md) 0 BLOCKER, 0 MAJOR, 0 MINOR, 1 NIT
(LD307's "a `In`" for "an": open, cosmetic). It closes main's second hole
(LD304, LD306, LD307: writable views reached through a read-only view, by a
binding, a `[N]`/`box` element or a view struct's copy or match part); the
21 newly refused tests/fail programs are each justified in §38.31.8/§38.31.9
(main's `--checked` use after free or write through a read-only view; rustc
E0596/E0507/E0508). cmp.py against a klc of a984fb6 over its tree and guide:
0 newly refused, 0 IR or diagnostics differences. Suites 226 + 11,268
release and debug. Board (full run, kits from 8a6643c): Linux 1,432/1,434
plain and checked, native 101/101, bare metal 11/12 ×2 (`reaction`),
board-check 19 PASS.

**Graham's decision of 2026-12-05 evening (board runs):** a Kl stream's
merge needs a DELTA board run only (~/.cache/kl-board-delta.sh: the
programs the stream adds or changes against main, Linux plain and checked;
the native kit's delta plus a six-program smoke set when src/ or lib/
changed; no bare metal or board-check, whose programs' IR cmp.py proves
unchanged). A full run (kl-board-final.sh + board-check) on main after each
batch of merges. Also: keep parallel agents to about two (his subscription).

**LT2 merged 2026-12-06** (main fast-forwarded to lt2 616adca, which merged
main a42f6c0 into LT2d5 b6dd838; plan §38.29, LD200–LD249, LD400–LD415).
Built reviews (~/.cache/kl-lt2-review/built/): 1 BLOCKER (a program's own
generic `impl` on `iter.Iter<T>` got plain views judged by nothing: a use
after free in release), closed in LT2d by two nets (LD413); verification
(built/verify1.md) 0 BLOCKER, 0 MAJOR, 1 MINOR, 1 NIT, both open as
follow-ups: LD415's refusal of a trait-object coercion reuses U's message
(says "a type parameter …", and its second help can't apply there; give it
its own text, check/dyn_.rs); the help for an adapter type suggests
`*iter.Iter<i64>`, which the program can't write for `Copied`. Merged
tree: cmp.py against a klc of a42f6c0 over its tree and guide (2,044
programs, 12,789 builds) all identical; cargo test 241 + 11,662 release and
debug; tests/ir.sums the union (+81 lines). Board (delta, kits from
b6dd838): Linux 54/54 plain and checked (LT2's 27 new programs), native
7/7 (smoke). Open: g02's debug-recheck false "klc bug" (§2); LT2u (a
program's own templates with plain views) is "not yet".

**LT1x merged 2026-12-06** (main merges lt1x 850f8f2: LT1x8–12's fix round,
then main 616adca with LT2 merged in, and LT1x13, the call id's fourth
field in R2's and R3's `H::Call` patterns; plan §38.28, LD150–LD170). It
wins the lexer's peek, q12b and q49 (w06's shapes) with nothing written.
Built reviews (~/.cache/kl-lt1x-review/built/): B1 (an xpart function
stored in a global or constant escaped R3: use after free) and B0 (main's
hole: LD36's `'static` gate had the same blind spot), both closed by
`held_exprs` (LD167, LD168; B0 newly refuses nothing in main's tree or
guide); verification (built/verify1.md) 0 BLOCKER, 0 MAJOR, 1 MINOR, 1 NIT,
open: `xpart_what` stops after 9 witnesses and can name the wrong
function in a long chain (borrow.rs:263; follow to `None`); a closure named
`{closure@…}` in the global-value error. The LT1x × LT2 interaction check
(~/.cache/kl-batch-tmp/interact/report.md) 0 BLOCKER, 0 MAJOR, 1 MINOR, 2
NIT: the MINOR is LT1x's local-peek cost made common by LT2 (a `map` closure
calling a function that peeks a lexer of its own is refused; fix by
leaving callees whose parameters hold no writable view out of the
caller-visible xpart set, or list g01 as a cost); the NITs are tests for
swaps of library-iterator parts and an R6 note for stores of LT2 results;
it also found an LT2-only message naming the wrong loan (d04c, d09c). Merged
tree: cmp.py against a klc of 616adca over its tree and guide (2,161
programs, 13,308 builds): 0 newly refused, 0 IR differences, diagnostics
in the 31 tests/fail programs §38.28.6 allows (q12b, q49, swap2, 28 notes);
cargo test 255 + 11,992 release and debug. Board (delta, kits from
6f7bd2c): Linux 50/50 plain and checked (LT1x's 25 new programs), native
7/7 (smoke). Next: LT1b-2's build (design final, §38.30).

**LT3a merged 2026-12-06** (main fast-forwards to lt3a 3f53d1a: LT3a1–3
plus the merge of main 9806873, ea79197; plan §38.32, LD320–LD334). The
tools for LT1's lifetimes: src/lsp_lifetimes.rs, the hover's signature
with lifetimes, rename of lifetimes, `klc doc`, the guide's Lifetimes
section. Reviews: 3 MAJORs fixed (LD330–LD334); after the merge, LT3a3
fixed two hover NITs (comments copied from `where`, and an elided lifetime
the signature doesn't show), and added a hover test on LT1x's peek and
LT2's `iter()`. Merged tree: cmp.py against klc-lt1xm (main 9806873) over
its tree and guide (2,235 programs, 13,692 builds): 0 newly refused, 0 IR
differences, 0 diagnostics differences; cargo test 264 + 12,043 release
and debug; vscode-test 95 + 13 + 58. Open: the quick-fix order when a
body returns a view of the struct itself; `let mut lt2` in lsp.rs warns
`unused_mut` (LT2's code).
**Board: the full run that ends this batch** (OWNFIX, LT-S follow-ups,
LT2, LT1x, LT3a; Graham's 2026-12-05 rule), kits built from 3f53d1a =
this main: Linux 1,536/1,538 plain and checked (the 2 manual programs),
native 101/101, bare metal 11/12 plain and checked (the known `reaction`
DIFF), board-check --boot 19 PASS, 0 FAIL. Next: LT1b-2 (2a/2b built and
reviewed, 0 BLOCKER, 0 MAJOR; fix round 1 and LT1b-2c on LT3a's tools).

**LT1b-2 designed** (2026-12-05, branch `lt1b2`, plan §38.30; nothing
built). LT1b-2 covers two lifetimes per declaration (`struct Two<'a, 'b>`,
enums too). It wins u05/`w04`, q95 (tokens beside a writable `'o`),
constructors and two-lifetime values read apart.
- **Declarations.** A declaration's fields split into single-lifetime
  leaves. A part with both lifetimes in one place (`*'p Lexer<'a>`,
  `w21`), a third lifetime and a declaration bound are "not yet".
- **The callee.** Per-lifetime placeholders `Root::Held(p, k)` with
  disjoint roots and per-lifetime writable flags, seeded into TH's
  records.
- **Reading per lifetime.** `Ev::Narrow` intersects a part read's or a
  call's set with the union of the records at its lifetime's leaves. It
  applies to temporaries only, never to a holder.
- **Calls.** They route per lifetime, and a two-lifetime result gets
  records per lifetime (`Ev::Records`). `Ev::Ret` and LD31 are per
  lifetime at split positions, and LT1's whole set (LD113) is kept
  elsewhere.
- **Stores.** `held_write` stays Vbf-23's.
- **Elision.** Rust's answers: "name it" for `fn x_of(t: *const Two) ->
  str`, and the receiver's own lifetime for E5.
- **With LT1x.** Its R1 (c) is per lifetime (u11 refused), with one
  `Vid`. Its merge forgets LT1b-2's records too.
- **The governing rule** holds because every rule is keyed on a
  two-lifetime declaration, which main and LT1 refuse.
- **Probes.** 74 (75 with LT1b2-0c's w19) with Rust twins (~/.cache/kl-lt1b2-tmp/probes; LT1b-2's
  verdicts are predicted, the others measured). One Kl-only acceptance
  is listed (k01: records follow a part assignment; NLL and Polonius
  both refuse it, corrected in LT1b2-8). There are 14 refusals that rustc accepts: 8
  costs, 5 syntax limits and e06.
- **Size and decisions.** ≈ +900 src and +210 unit tests in three steps
  after LT1x, with 25 decisions (LD250–LD274).
- **LT1b2-0b: the design review's answers** (review1: 1 BLOCKER, 1
  MAJOR, 4 MINOR, 5 NIT; plan §38.30.13).
  - With LT1x, a cross-part store into a two-lifetime target must lie at
    or below one single-lifetime leaf. A destination spanning both
    lifetimes is "not yet" (LD267). LT1b-2 makes LT1x's LD155 a release
    refusal and restates LD157.
  - LT1b-2a refuses every cross-part store into a two-lifetime target
    (LD268).
  - Narrowing is done by the `Part` that defines a variable, never after
    it, and reads TH's redirected source (LD269).
  - LT1x's merge re-seeds split parameters' entries (LD270), and a call's
    arguments are narrowed at the call (LD271), so LT1x's peek inside
    q95's parser is accepted.
  - The new costs: a constructor's writable flag (LD272) and
    `Two<'a, 'a>` stores (LD274).
  - Instances with view type arguments are kept whole (LD273).
- **LT1b2-0c: the verification's NITs** (verify1: 0 BLOCKER, 0 MAJOR,
  0 MINOR, 4 NIT; plan §38.30.14). LT1b-2 is ready to build after LT1x.
  - LD270 re-seeds only what LT1x's precise merge forgot.
  - LD268's clause is LT1x's R1 (g).
  - (c′) and the narrowing are keyed on a split root declaration, decided
    from the instance type on both sides; `O<'a> { t: Two<'a, 'a> }` is
    a win with LT1x (w19).
  - The merged column of s26, s27 and s29 now reaches the attack.
  - There are 75 probes.
- **LT1b-2 built** (2026-12-06, branch `lt1b2`, plan §38.30.15; after
  merging main 9806873): LT1b2-1 (LT1b-2a, the names), LT1b2-2 (LT1b-2b,
  the checker, with LT1x's (c′), (g) and re-seeding), LT1b2-3 (ir.sums),
  LT1b2-4 (messages), LT1b2-5/6 (a doubled error, an unused lifetime
  refused). LT1b-2c (`klc doc`'s two-lifetime declarations, the hover,
  the guide's Lifetimes section) waits for LT3a's merge.
  - Every probe gives §38.30.6's "with LT1x" verdict; tests/run and
    tests/fail `lifetimes_two_*` (24 + 48). LT1x's c07 is accepted.
  - The governing rule: cmp.py against main's klc, 0 newly refused, 0 IR
    differences, diagnostics only in the three programs refused for a
    second lifetime; the four older corpora identical.
  - LT1b-2's corpus (212 with Rust twins): 0 refused that rustc accepts;
    6 accepted that rustc refuses, k01's class (part swaps, LD279).
  - Decisions LD275–LD281, for Graham to review: a split enum's literal
    records its other variants empty, split-ness by type with LT1's
    labels where the signature gives none, the narrowing sites, no
    narrowing of the held-class part (it accepted what rustc refuses),
    the swaps Kl-only, nested declarations' lifetimes in fields, an
    unused declared lifetime refused (rustc's E0392, as V-b1's mark).
  - Size ≈ +975 src net (estimate ≈ +900), +445 unit tests.
  - cargo test release 269 + 12,303 passed, debug 269 + 12,303; five board
    kits built from d24813e (not run).
- **LT1b-2 fix round 1** (LT1b2-8, plan §38.30.16; the built reviews:
  core 0/0/0/3, rest 0/0/6/9): a split result from one split view
  argument made per lifetime (MINOR 1, LD282); trait methods of a
  two-lifetime receiver routed whole (MINOR 2, LD283); the quadratic
  declaration walk gone (MINOR 3); count errors once (MINOR 5); stronger
  tests (MINOR 6); LD279 restated as the class, with the Polonius claim
  corrected (MINOR 4); every NIT (LD284–LD286). cmp: 0 newly refused, 0
  IR differences; the four older corpora identical; release 272 + 12,371,
  debug 272 + 12,371. 38 decisions (LD250–LD286, LD280b).
- **LT1b-2c built** (LT1b2-10, plan §38.30.17; after merging main a5d82a5,
  LT3a): the hover writes a two-lifetime declaration's lifetimes (a split
  parameter's by index, an elided pair named), its line notes a split
  parameter, `impl Two` names both lifetimes in the language server;
  `klc doc` shows `struct Two<'a, 'b>`; the guide's Lifetimes section
  "Two lifetimes" (tested examples; trait methods whole; the Kl-only
  records and their asymmetry; the not-yets). Verify1 of fix round 1
  (0/0/1/3) folded in (LT1b2-11): LD282's early branch only for split
  arguments (LD289), a declared `'_` refused (LD290), the Kl-only enum
  flip and callee-locals tests, one error for two candidates (LD291).
  cmp against main a5d82a5: 0 newly refused, 0 IR differences; corpora
  identical; release and debug 284 + 12,453; vscode-test 95 + 13 + 58;
  kits from 2e442ff. 43 decisions (LD250–LD291, LD280b).
- **Verify2** (0/0/2/4), LT1b2-13, tools and guide only: the hover on a
  two-lifetime declaration's name shows both lifetimes and its fields as
  written; the guide's view-result and swap sentences corrected; the
  "one of two" hover by the declaration's count; LD288 corrected, an
  unsplit pair named; lsp tests for LD287's references and rename.

**LT1b-2 merged 2026-12-06** (main fast-forwards to lt1b2 539621d; plan
§38.30, LD250–LD291 + LD280b, all decided by Claude for Graham to review).
Two lifetimes per struct or enum declaration (`struct Two<'a, 'b>`), each
part read at its own lifetime, with the tools (hover, rename, `klc doc`)
and the guide's "Two lifetimes" section. Reviews
(~/.cache/kl-lt1b2-review/built/): core 0/0/0/3 (126 hand probes and 4,000
generated programs, nothing unsound), rest 0/0/6/9, verify1 0/0/1/3,
verify2 0/0/2/4 (the checker sound; tools and guide fixed in LT1b2-13).
Kl-only (rustc refuses, every one runs clean under `--checked
--leak-check`): LD279's class, where a caller's own records follow its
part assignments (part swaps, `t = sw(t)`, enum flips, a callee's own
locals); one-lifetime structs and tuples are refused in the same code.
Merged tree: cmp.py against main a5d82a5's klc over its tree and guide
(2,251 programs, 13,836 builds): 0 newly refused, 0 IR differences,
diagnostics only in the four programs refused for a second lifetime;
cargo test 285 + 12,453 release and debug; vscode-test 95 + 13 + 58.
Board (delta, kits from 2e442ff; LT1b2-13 changed only the language
server and the guide): Linux 64/64 plain and checked (its 32 new
programs), native 7/7 (smoke). Open: the "name the lifetime" help on a
two-candidate method of `impl<'a, 'b>` suggests `fn g<'a>`, which shadows
the impl's `'a` (main's LD139 text); `Split::decl` kept unused; the
arena parser form `*'b [dyn]Node<'a>` not yet (§38.30.11). Next: LT3
tools for LT1x and LT2 (not designed); LT1+ held (Graham 2026-12-05).

**LT3b-0: LT3b designed** (2026-12-06, branch `lt3b` from main b0f1516,
plan §38.34, LD450–LD476; nothing built). LT2's tools and the batch's text
follow-ups; nothing newly accepted or refused, no IR change.
- **Inventory** (`klc lsp` driven over stdio on LT2's programs,
  ~/.cache/kl-lt3b-tmp/lspdrive.py): hover, completion, references and
  rename work; missing or wrong: an adapter's hover "a view: it holds "
  with nothing after it, the built-ins' hover without the instance
  (`iter.Iter<T>`, not `<i64>`), `$iter.Iter` in hovers and in `klc doc`
  of a program, a type's arguments not shown, the stale "can't hold a
  view" lines (prelude `map`, the view closure's hover), R9's parameters
  unexplained, go to definition of the five built-ins, no quick fix on
  R3′'s `[dyn]str` or on `w.len` through two views, the built-ins page
  unlinked to the iterator types; and R9's message's fixed `|w| keep(*w)`.
- **Tools (LT3b-a):** the above (H1–H7, QF1 "collect `String`s", QF2
  `(*w).len`, `klc doc` links and names, library comments rewritten
  within their lines since lib lines are in the IR).
- **Messages (LT3b-b):** LD415's own text; LT2u's help with the program's
  iterator type (and the declaration net's for `IterMut`); a note and a
  "two lifetimes" help for conflicts through a part of a one-lifetime view
  struct (the "wrong loan" of d04c/d09c is V-b1's, main 128c315's);
  `xpart_what` to the chain's end; "this closure"; "an `In`"; LD139's help
  with a lifetime the `impl` doesn't declare; R9's text; R6's note for
  stores of LT2 results; g02's recheck-only fix if it is one (else left in
  §2); the interaction's swap tests. Exactly 15 tests/fail programs'
  diagnostics change (7 error lines, 8 helps or notes, §38.34.5).
- **Left:** g01 (LT1x's R3 cost made common by LT2), c04–c06 as costs,
  completion details with `Self.Item`, `into_iter()`'s definition.
- **Size** ≈ +500 src (+330 tools, +170 messages), ≈ +380 tests, 24 new
  test programs. Least certain: M3's provenance walk (no note when it
  can't tell), g02 not reproduced here, M9's marks of R5's children.
- **LT3b-0b** (plan §38.34.11; the design review: 0 BLOCKER, 2 MAJOR, 6
  MINOR, 7 NIT, ~/.cache/kl-lt3b-review/review1.md). QF1 and QF2 are
  offered only when the edited program checks with no new error
  (rename's re-analysis, shared). M1's and M2's helps suggest only
  signatures Kl takes: the sequence (`fn f(xs: []const Rest)`), and `fn
  f(it: *iter.Iter<i64>)` only for a storable element; each form compiled
  in a probe. M9's note only for a child of what the holder holds, its
  marks a side set of sites. Hovers mark types a program can't write yet,
  and show library declarations as their file writes them.
  `doc_builtins`'s `Iterator` text corrected; M6's notes too; M10 (LD476):
  "has no method" without `$iter.` (rev_fail). M3 counts a named struct
  variable only (s16, g08 unchanged) and its help names two lifetimes. The
  changed tests/fail programs: 20 (8 error lines, 12 helps or notes).
- **LT3b built** (2026-12-06, plan §38.34.12, LD477–LD479; LT3b-1 347a2a0
  tools, LT3b-2 c30f176 messages, LT3b-3 767920f tests, LT3b-4 9180931 the
  suites' findings, LT3b-5 docs; the design
  verification's MINOR and 7 NITs folded in). The tools: the built-ins'
  instance in hover and signature help, a type's arguments, library
  declarations as written, adapters' held iterators and the "can't write it
  yet" line, R9's parameter line, go to definition of the five, the quick
  fixes "collect `String`s" and `(*w).len` offered only when the edited
  program checks, `klc doc`'s written names and links. The messages: M1–M10
  as designed (M9's marks also take klc's lib/iter.kl results, LD477), and
  G: the debug recheck runs g02 (`2 a`), release unchanged.
  - cmp.py, OLD = klc-main-b0f over b0f1516's tree and guide (2,334
    programs, 14,289 builds): LT3b-1 all identical; LT3b-2 0 newly refused,
    0 IR differences, diagnostics in exactly the 22 listed programs (66
    builds).
  - cargo test release 302 + 12,548 passed, debug 302 + 12,548 passed (on
    LT3b-4); vscode-test 95 + 13 + 61;
    tests/ir.sums +21 lines (7 new tests/run programs), none changed.
  - Board kits from 9180931 (not run): target/kl-board and
    target/kl-board-checked (1,616 MANIFEST lines each), target/kl-native.tar.gz.
  - Size ≈ +753 src (estimate ≈ +555: the shared help rule and M3's two
    sides), tests +393 lines and 25 programs. Open: none new; the readable
    private `s` (§2) stays.
  - **LT3b-6** (a06cdb6; plan §38.34.13; the built review: 0 BLOCKER, 0
    MAJOR, 2 MINOR, 12 NIT): a program's own view-struct iterator behind
    `*dyn Iterator` keeps main's text (MINOR 1, tests/fail
    lt3b_m1_own_iter_dyn); LT2u's help at klc's own generic code offers
    only collecting (MINOR 2: c01, c15, h01); NITs 1–6, 8–10, 12 fixed, 7
    and 11 recorded. cmp.py: 0 newly refused, 0 IR differences, the same 22
    programs; cargo test release and debug 304 + 12,549; vscode-test 95 +
    13 + 61; ir.sums unchanged since LT3b-3. No new kits (the delta board
    runs da7b8a1's; LT3b-6 changes messages of refused programs and the
    language server only).

**LT3b merged 2026-12-06** (main fast-forwards to lt3b 8713c93; plan
§38.34, LD450–LD479, decided by Claude for Graham to review). LT2's tools
(hover of instance types and library declarations as written, go to
definition of `iter()`/`bytes()`/`copied()`/`cloned()`/`iter_mut()`, the
quick fixes "collect `String`s" and `(*w).f`, offered only when the edited
program checks with no new error, `klc doc` without `$iter`) and the LT
batch's message follow-ups (LD415's own text, LT2u's helps naming only
signatures Kl takes, `xpart_what` to the chain's end, "this closure", the
articles, LD139's fresh lifetime, R9's text, the R6 note, the one-lifetime
struct note with a two-lifetime help); g02's debug-only false "klc bug"
fixed in the debug recheck only. Reviews (~/.cache/kl-lt3b-review/): the
design 0/2/6/7, answered (LT3b-0b) and verified 0/0/1/7; built 0/0/2/12,
answered in LT3b-6; LT3b-8 (supervisor's read of LT3b-6): dyn_.rs's LD415
branch never returns an error expression without a message. Merged tree
= 8713c93: cmp.py against main b0f1516's klc over its tree and guide
(2,334 programs, 14,289 builds): 0 newly refused, 0 IR differences,
diagnostics only in the 22 programs §38.34.5 lists; cargo test 304 +
12,549 release and debug (a06cdb6; LT3b-8's one line: its unit, lt3b_ and
lt2_f_ tests and cmp again); vscode-test 95 + 13 + 61. Board (delta, kits
from 9180931): Linux 14/14 plain and checked (its 7 new programs), native
7/7 (smoke). Open: NIT 7 (an access through a named copy of a part gets
only the loan-side note), `klc doc --lib`'s impl anchors from byte
offsets; later work as §38.34 lists (g01, c04–c06's costs, LT2u/LT2x/LT2w,
LT1+). Next: the full board run on main (LT1b-2 and LT3b had deltas).

**The full board run on main 6626328** (2026-12-06; kits from kl-lt3b
8713c93, the same code): Linux 1614/1616 plain and checked (the 2 manual
programs), native 101/101, bare metal 11/12 plain and checked (reaction
needs a person), board-check --boot 19 PASS 0 FAIL
(linux-ws/board-check/20261206-165414). /usr/bin/klc on the board updated
to main 6626328's (tests/run/lifetimes_two_w03_method prints `x`).

**Approved** (Graham, 2026-12-06: "Accept all decisions"): every decision
marked "decided by Claude, for Graham to review" in LT1x, LT2, LT1b-2,
the LT-S follow-ups, LT3a, OWNFIX and LT3b, 187 in all: LD150–LD170,
LD200–LD249, LD250–LD291 and LD280b, LD300–LD307, LD320–LD334,
LD350–LD353, LD400–LD415, LD450–LD479 (plan §38.11 has the record). The
planned LT work is done; LT1+ stays held, and the later work §38.34 lists
(g01, c04–c06's costs, LT2u/LT2x/LT2w) is not started.

**Chosen next (Graham, 2026-12-06: "Let's get them all done";
unattended):** LT1+, LT2u, LT2x and LT2w, each through design, review,
build, reviews, verification, board and merge, as before. Graham's
answers:
- **Two streams** at about two agents: LT1+ then LT2u (LT2u's store
  effects need LT1+'s machinery); LT2x then LT2w.
- **Kl-only acceptances allowed where proven memory-safe**, each
  recorded as a decision for Graham to review (as LD279, LD301).
- **Shelve and go on** if a design comes out at more than about twice
  its estimate, or after 4 fix rounds that still find a BLOCKER: record
  the state, leave the branch unmerged, start the next step.
- **Syntax: Rust's where it exists**; where Rust has none, the smallest
  addition, or inference with no syntax, each recorded for review.
Plan sections and decisions: LT1+ §38.35 LD500–LD549; LT2x §38.36
LD550–LD599; LT2u §38.37 LD600–LD649; LT2w §38.38 LD650–LD699.

**LT1+ designed** (LT1p-0, 2026-12-06, branch `lt1p`; plan §38.35,
LD500–LD531, decided by Claude for Graham to review; not reviewed yet).
The flows, in four steps: **LT1p-a** store effects (F1: a store into what
a parameter points to may take any parameter's views whose lifetime
outlives the place's; F2: one `Ev::Flow` joins the stored loans into
every variable that may read the place, snapshots included, and forgets
their records; F3: a function flows when a store or a callee's flow
reaches its own parameter, a fixpoint over passes, no syntax; F4: its
callers route it by its signature, as Rust's invariance; F5: a flow into
the caller's parameter is the caller's, checked by S1; F6: no function
value, trait method or closure flows into a parameter); **LT1p-b** stores,
pushes, swaps and `take` through views of owners (LD78, LD59 lifted);
**LT1p-c** `&` of places holding `str`s or read-only views (`&x` of a
`str` local, VB7, VB50/55, tuples and `Option`s), their types in
signatures (`*str<'a>`), V-b1's hidden held sets widened per program,
own.rs failing closed on reads through them; **LT1p-d** tools (hover of a
function's store effect, the quick fix `t: str<'a>`, `klc doc`, a
provenance note) and the guide's "Setters" and "Pointers to views".
- **Corpus** (~/.cache/kl-lt1p-tmp): the V-b1 corpus's 68 setters (39
  accepted as rustc does, 29 refused as rustc does, by the flow's union)
  and 62 probes (25 wins, 22 soundness, 8 costs, 7 governing); no new
  Kl-only program (g03's class is main's, LD528). c11, c10, c01, u11's
  safe form, the swaps and `&lx.src` are won; c08, c09, c12–c14, R5's
  children and writable views behind views stay refused.
- **Governing rule:** F1 runs only where Vbf-23 and LT1x's R1 refuse, the
  `&` forms and signatures are main's refusals, `held_view` and own.rs's
  marks need them; LT1x's merge is unchanged for xpart callees. About 35
  tests/fail programs change (9 move to tests/run; §38.35.3.2).
- **Size** ≈ +1,860 src and +400 unit tests (≈ +2,260), 1.33 times the
  plan's ≈ +1,700; range 1.1× to 1.65×.
- **Least certain:** the widened held sets over ~50 borrow.rs sites; the
  depth claim for flows through held views (w18, c10, c11); `Ev::Flow`'s
  set `U`; F3's passes with mono; own.rs's read shapes.
- **Left for LT2u:** R4 (`put<T>`), LD43's copy, `Peekable.peek`/`next_if`;
  writable views behind views wait for LT2w; trait methods that flow, a
  later step.
- **LT1p-0b** (the design review, ~/.cache/kl-lt1p-review/review1.md: 2
  BLOCKER, 3 MAJOR, 5 MINOR, 2 NIT; answered in §38.35.11, LD532–LD540, the
  section rewritten to ~480 lines). F8 views stay on the direct-call path
  (BLOCKER 1, LD532); F6's gates after F3's fixpoint (BLOCKER 2, LD533);
  w18 and lifetimes_xpart_c10 stay refused, as rustc's faithful twin
  (MAJOR 1, LD534); F1 adds no notes, 35 tests/fail programs change,
  computed from main's outputs (MAJOR 2, LD535); k01 Kl-only with apartness
  at each holder (MAJOR 3, LD536); raw-pointer setters already refused
  (MINOR 5, LD537). Corpus 142 (63 accepted as rustc, 63 refused as rustc,
  8 costs, 7 governing, 1 Kl-only). Size ≈ +2,010 src, +430 unit (≈ +2,440,
  1.44×). A verification runs before the build.
- **LT1p-0c** (the verification, ~/.cache/kl-lt1p-review/verify1.md: review
  1 closed; 1 BLOCKER, 3 MINOR; §38.35.12, LD541–LD543, LD511 and LD536
  revised). No static-storage place takes a flow (a static view at a
  writable F8 position refused, F8 swaps need F8 on both sides, own.rs's
  `swap` arm; BLOCKER A, LD542); a store through an F8 view isn't storage to
  own.rs (LD543); lts_append_via_copy_none Kl-only by its own class (m27,
  LD541); lts_fu_uaf_store_child added (36 tests/fail programs); LD536's
  step 3 a debug check. Corpus 146; size ≈ +2,075 src, +440 unit (1.48×).
- **LT1p-0d** (round 2: BLOCKER B): only F8 views mix in a local, a join or
  a writable F8 result (LD544); V14 by induction. Corpus 150.
- **LT1p-0e** (round 3: BLOCKER C): writable F8 positions only at the top of
  a parameter or result, a signature check (LD545).
- **LT1+ built in part** (LT1p-1 cc18dcb, LT1p-2; plan §38.35.15, LD546–LD549):
  F1–F7 (setters, local flows, owner stores and view-struct swaps through
  views, `take` of locals), F10's texts, T1's hover, the guide's "Setters".
  **Not built: LT1p-c** (F8 `&` of view-holding places, F9, LD532,
  LD542–LD545) and T3, T4, T6 (LD548): main's refusals stand there. cmp.py
  (OLD klc-main-6626, maintree main): 0 newly refused, 0 IR differences,
  diagnostics in 27 tests/fail programs (§38.35.15's list). Corpora: the 68
  setters 39/29 as rustc; 1,748 corpus programs, 41 newly accepted, all
  rustc-accepted but b_append_via_copy_none (LD541's class). Kl-only:
  k01 (LD536), lts_append_via_copy_none (LD541), s05 (LD546), s23 (LD547).
  Compile time: instruction counts on big201–203 equal to main's (−0.02%).
  cargo test release and debug 336 + 12,839 passed (on 20727b7); vscode-test
  95 + 13 + 61; tests/ir.sums +72 lines, none changed. Kits from 20727b7
  (not run): target/kl-board and target/kl-board-checked (1,664 MANIFEST
  lines each), target/kl-native.tar.gz.
- **LT1+ fix round 1** (LT1p-4 0312b3b: the built review's BLOCKER 1, a
  sub-view's store read against the parameter's own leaves, and MAJOR 2,
  `take` leaving null views; LT1p-5–LT1p-8: the MINORs and NITs, LD726–
  LD729, p30/p31 as costs). **Full checks on 60985a6** (kits on 39037e0;
  LT1p-8 changes only tests/ir.sums): cmp.py (OLD klc-main-6626) 0 newly
  refused, 0 IR differences, diagnostics in the same 27 programs;
  cargo test release and debug 341 + 12,864 passed each; vscode-test 95 +
  13 + 61; tests/ir.sums +75 lines against main, none changed; corpora as
  before (68 setters 39/29 as rustc; 1,748 programs, 41 newly accepted, only
  b_append_via_copy_none rustc-refused, LD541); compile time big201–203
  +0.03%, −0.01%, −0.04%; kits target/kl-board and target/kl-board-checked
  (1,666 MANIFEST lines each), target/kl-native.tar.gz.
- **LT1+ fix round 2** (the final verification, ~/.cache/kl-lt1p-final/
  verify.md: 1 BLOCKER, 3 MINOR, 4 NIT): LT1p-10, a split parameter's leaf
  records re-seeded with what flows stored (BLOCKER 1, m01: a use after
  free); LT1p-11, the MINORs and NITs (plan §38.35.18). main 951e844 (LT2x)
  merged into lt1p (b88abca) before them. Fix round 3: LT1p-13 reverts
  NIT 5's exemption (a move across a split parameter's leaves left its
  function unmarked: n10_eq, n13, a use after free); c17, d05 are costs
  (LD730). **Full checks on e412d59** (ir.sums f9c530d): cmp.py against
  951e844 0 newly refused, 0 IR differences, the same 27 programs; cargo
  test release and debug 350 + 13,650; vscode-test 95 + 13 + 61; ir.sums
  +81 against 951e844, none changed; the LT2x probes (375) as 951e844;
  corpora as before; compile time equal (±0.02%); kits target/kl-board,
  target/kl-board-checked (1,790 lines each), target/kl-native.tar.gz.

**The process sped up (Graham, 2026-12-06: "Let's do 1, 2, 3 and 4. We
can see if there is a budget issue in 24 hours of working"):**
1. Each stream's next step is designed while the current one builds
   (LT2u from LT1+'s design, LT2w from LT2x's): up to four agents.
2. A design gets one review; a verification of the answers only after a
   BLOCKER or a non-mechanical answer. The built reviews and their
   verification are unchanged.
3. The designer answers its review and builds its own design; the
   reviewers stay independent.
4. Short design write-ups (rules, invariants, corpus, governing list,
   sizes, steps, decisions in a line or two).
Agent spend to be reviewed with Graham after 24 hours (2026-12-07
evening). Branches: lt2u from lt1p 576aa18, lt2w from lt2x d9d2516.
Fix rounds sped up too (Graham, 2026-12-06: "Can we speed up the fix
rounds?"; the supervisor's four changes): fast checks inside a round
(the findings' probes, the area's tests, release suite) and the full
checks once before the final verification; a round verified by the
finding's own reviewer, resumed; a round's verification on the
BLOCKER/MAJOR fixes' diff; the builder carries on meanwhile. The final
verification before a merge stays a fresh agent, and the merge rule (0
BLOCKER, 0 MAJOR, the governing rule, the board) is unchanged.

**LT2x-0/0b, the design** (branch `lt2x` from main 835d094; plan §38.36,
LD550–LD588, decided by Claude for Graham to review).
- **What it adds:** type-invisible holders, each confined to its function
  by one value-keyed gate, `Ev::Confine`, with an opt-in allow-list
  (W1–W11):
  - `box dyn Tr` with a body's inferred bound or a top-level `+ 'a`;
  - non-static `[dyn]str`/`[N]str` locals (LD25);
  - `collect` into `[dyn]str`.

  Of 35 type-keyed gates, 13 change and 22 sit behind the confinement.
  borrow.rs changes only in active functions, so the governing rule holds
  by construction.
- **The review** (~/.cache/kl-lt2x-review/review1.md: 2 BLOCKER, 2 MAJOR,
  6 MINOR, 2 NIT) is answered in LT2x-0b (§38.36.12):
  - views into a holder now confine at the place borrow, with check.rs's
    "`*str` is static" as gate 35;
  - activity is computed per HIR function after closure conversion, with
    T3 on the typed tree;
  - captured locals are `'static` destinations;
  - r04 and r04b are listed Kl-only (a per-point value test, LD567).
- **The verification** (~/.cache/kl-lt2x-review/verify1.md: 0/0/4/2) is
  answered in LT2x-0c (§38.36.13, LD584–LD588): temporary holders, the two
  audited library bodies, X4's exact destinations, raw strs fail closed
  (r04b refused, so 1 Kl-only).
- **The corpus** (~/.cache/kl-lt2x-tmp/probes, 110 programs): 28
  accepted, 42 refused by both, 27 costs, 1 Kl-only, 12 governing pins.
- **The supervisor's size ruling** (2026-12-06, under Graham's 2× rule;
  d9d2516): build, without LD575's cuts. The plan's +490 counted the
  checker only (LT0c's +340 and LD49's +150). Like for like, LT2x-0's
  checker was +915, 1.9×. The tools are LT3's share, and the unit tests
  weren't in the +490.
- **The ruling after the review (2026-12-06): still build, without cuts.** The
  size after the review's fixes is ≈ +1,490 in all (3.0×). The checker is
  +1,065 against the plan's +490: 2.2× like for like, up from 1.9×. The
  growth is the review's soundness fixes, not new scope. A verification
  of the answers runs before LT2x-1.
- **Built** (LT2x-1 – LT2x-4 on `lt2x`; plan §38.36.14, LD589–LD597):
  - the checker is one commit (LT2x-1, own.rs and borrow.rs depend on each
    other), then X7's debug coverage walk (LT2x-2), the tests (LT2x-3) and
    the docs (LT2x-4);
  - corpus: 110/110 as expected (A 29, S 40, M 2, C 26, K 1: r04, G 12);
  - cmp.py over main's tree and guide (2,360 programs, 14,409 builds):
    0 newly refused, 0 IR differences, diagnostics only in the 13
    main-refused programs §38.36.14 lists (8 now accepted, moved to
    tests/run);
  - corpora: V-b1 1,200 and lt-progs 360 unchanged; boundary
    `b_boxdyn_local_none`, LT2's probes c03/c06/c16 and its corpus
    p0128/p0129 won, rustc agreeing; nothing newly accepted that rustc
    refuses;
  - compile time: big201–203 +0.01% instructions (wall time within the
    machine's noise);
  - vscode-test 95 + 13 + 61.
  - cargo test: release 313 unit + 13,167 suite passed, 9 failed: the 9
    builds of lt2x_a21, only for an unlisted all-zero-drop warning. The
    `// warning:` line was added; the debug run after it passed, 313 +
    13,176;
    tests/ir.sums +150 lines, none changed;
  - kits from the final code: target/kl-board, target/kl-board-checked
    (1,714 programs each), target/kl-native.tar.gz. The board isn't run.
- **The built review and its fix rounds** (~/.cache/kl-lt2x-built-review/
  review1.md: 1 BLOCKER, 3 MAJOR, 3 MINOR, 2 NIT; plan §38.36.15–17):
  - round 1 (LT2x-5, LT2x-6) closed B1, M2 and M3;
  - round 2 (LT2x-7, LT2x-8) made M4 systemic: in an active function a
    view with no tracked source carries a loan of its own (the
    invariant, LD587 restated);
  - round 3 (LT2x-9, LT2x-10) closed M4's last route (a pattern through
    a raw deref) and audited every empty-set origin;
  - its check: 0 BLOCKER, 0 MAJOR; the audit's missing rows are
    LT2x-11 (comments and docs only). MINORs 5–7 and NITs 8–9 (answered
    in round 1) go to the final verification.
- **The full checks at ece334f** (LT2x-9's code; plan §38.36.17):
  - cmp.py: 0 newly refused, 0 IR differences, the same 13 programs;
  - cargo test: release and debug each 313 unit + 13,299 suite passed,
    0 failed;
  - kits: target/kl-board and target/kl-board-checked (1,734 programs
    each), target/kl-native.tar.gz. The board isn't run;
  - the corpora (rerun with LT2x-11's klc) as at 3a24602; ir.sums +180
    lines, none changed; vscode-test and compile time from 3a24602 (LT2x-9
    changes only active functions, which those programs don't have).
- **LT2x merged 2026-12-07 ~06:45** (main fast-forwarded to lt2x 5d9c0ec,
  then this record):
  - the final verification (a fresh agent; ~/.cache/kl-lt2x-final/
    verify.md): 0 BLOCKER, 0 MAJOR, 2 MINOR, 4 NIT, verdict merge. Its own
    cmp.py: 0 newly refused, 0 IR differences, the same 13 programs; the
    253 review probes identical on release and debug; about 110 new
    attacks found no hole; vscode-test 95 + 13 + 61 on the final code;
  - the delta board run (5d9c0ec against fe4920a, 60 programs): Linux
    120/120 plain and 120/120 checked, native 7/7;
  - **left as follow-ups (LT2x-f, decided by Claude, for Graham to
    review):** MINOR 1, `collect` into a `[dyn]str` of static strs can't
    leave its function (rustc accepts, probe c11): list it as a cost and
    correct the message, which says the strs aren't static; MINOR 2, the
    commonest refusals (push to a global or field, `Some`, a capture,
    `defer`, a tuple) still get the generic "used here in a way klc can't
    follow yet", where LD568 promises a clause per use; NITs: guide ch. 6
    (a str holder stays refused after `clear()`), ch. 11 and 21 ("called
    through": a `self: Self` call through a box holding a loan is
    refused), LD567 admits a class, not one program (d06 is another).
    None is a soundness or governing-rule matter.
  - Kl-only: LD567's r04 class (r04b refused by LD587).
- **LT1+ merged 2026-12-07 (as built: LT1p-a, -b, -d)** (main fast-forwarded
  to lt1p 48614a3, then this record):
  - the final verification (a fresh agent; ~/.cache/kl-lt1p-final/
    verify.md) took three rounds:
    - round 1: 1 BLOCKER, 0 MAJOR, 3 MINOR, 4 NIT;
    - round 2: BLOCKER 1 closed, a new B1 found (NIT 5's fix, a use after
      free);
    - round 3: B1 closed by reverting NIT 5's exemption; 0 BLOCKER, 0 MAJOR,
      0 MINOR, 0 NIT; verdict merge. Its one carried NIT, the ir.sums lines
      for b11 and m04, is f9c530d.
  - the builder's full checks on e412d59 (§38.35.18);
  - the delta board run (48614a3 against 951e844): 27 programs, Linux 54/54 plain and 54/54 checked, native 7/7;
  - **Kl-only acceptances, for Graham to review** (allowed if proven safe,
    Graham 12-06): LD541 (the lts_append_via_copy_none class), LD546 (s05,
    a block-local array) and LD547 (s23, a holder keeps a loan of itself).
    The verifications checked each proof.
  - **costs, where rustc accepts and Kl refuses:** LD726 (p81, p85), LD730
    (c17, d05, n08, n12: the move across a split parameter's leaves), and
    p30/p31 carried from main.
  - **not in this merge:** LT1p-c (F8, `&` of view-holding places, F9,
    LD532, LD542–LD545, and tools T2/T3/T4/T6; LD548). It is built on
    branch lt1pc and gets its own review, final verification and board run.
    Main's refusals stand there; both verifications checked that its
    absence fails closed.
- **LT1p-c, the checks after the merges** (lt1pc e73a70e, with lt1p
  48614a3 and main 43646eb merged; plan §38.35.16): cmp.py (OLD
  klc-main-43646eb) 0 newly refused, 0 IR differences, diagnostics in 41
  programs (32 T6's note only, 7 F8's texts, 2 newly accepted as rustc:
  viewstructs_ref_field, viewstructs_take_field); 404 probes release =
  debug, 31 intended differences from lt1p; the LT2x probes 375, h01 and
  h03 message only; corpora as LT1+ (41, LD541's one); vscode-test 95 +
  13 + 61; ir.sums +30, none changed; kits 1,810 lines each. Compile time
  +2.7% at 16 codegen units, equal at 1 (+0.01%): partitioning, accepted
  (supervisor, 2026-12-07). Kl-only: none. Costs: LD721–LD724. Full cargo
  test runs queued behind R9H's.
- **LT1p-c's built review, round 1** (~/.cache/kl-lt1pc-built-review/
  review1.md on e6c33f8: 2 BLOCKER, 2 MAJOR, 4 MINOR, 3 NIT; plan
  §38.35.19, LD731–LD737). LT1p-c7: the F8 walk fails closed (`&*q` of
  an F8 view is one, B1); `swap(&a, &b)` of F8 forms moves loans (B2);
  `Defs::f8` per function (M3: a dead F8 function changes nothing
  elsewhere, tests/run lt1pc_br_m3_dead_f8_fn); F8 facts keyed by the
  template (M4, g02 on debug). LT1p-c8: T6 notes every flow; pins for
  LD721–LD724 and F8 results; a written `*str` in a body takes no F8 view
  (LD735, l01: K stays 0); the guide's claims; a read-only hover; storage
  texts. Costs listed (LD737): `swap(q, r)`/`take(q)` through F8 views,
  a `break` value, an identity F8 result.
- **Fix round 1 check** (review1.md: the 11 findings closed; new BLOCKER
  12, an F8 view out of a function value's call as storage). LT1p-c10: a
  function with an F8 position can't be a function value (LD738, a cost
  like F6's).
- **Fix round 2 check** (BLOCKER 12 closed; new MAJORs 13, the `dyn`
  assertion on valid programs, and 14, an unwritten `-> *const str` read
  as an F8 result). LT1p-c11: an F8 result is its pointee's written
  lifetimes (LD739); a non-F8 call result views static storage in an
  F8-on function; the assertion's premise holds and it stays.
- **Fix round 3 check** (MAJORs 13 and 14 closed; new MINOR 15, LD739's
  argument). LT1p-c12: LD739's four refusals in the plan, and a comment
  at each site and at `call_shared`'s empty held set (comments and docs
  only).
- **Full checks on 04d96a6** (LT1p-c11 with main 7a39768 merged): the
  release suite failed `klc fmt` on two LT1p-c7 tests (`{ }`), and the
  debug suite's `fuzz_every_position` overflowed its test thread's 2 MB on
  gtraits_adapter_chain20 (23 nested `expr_inner` frames; LT1+'s F8
  `&` arm made each 1.2 KB larger than main's). LT1p-c13: both files
  formatted (IR unchanged); the arm moved out of line (`is_f8_addr`,
  `f8_addr_of`): the frame is 0xf958 against main's 0xf7c8 and the
  test passes. The 2 MB margin is thin on main too.
- **R9H: R9's in-place move hole, a fix of a main hole** (branch r9hole
  from main 43646eb; plan §38.39, LD740–LD743):
  - **the hole** (LT2w's built review, FR-1): R9's "a read in place gives
    a copy" skipped the move check, so an admitted closure could move an
    owner out of the item it views: `v.iter().find(|x| { let s = **x; .. })`
    over `[dyn]String` is a use after free (n06), over `[dyn][dyn]i64` a
    double free (n03), and an item with a `Drop` drops twice (d18). The
    concrete twin and every by-value closure were already refused;
  - **the fix** (borrow.rs, +~50 lines): such a read, taken as a value, of
    a type that moves is refused with main's text for a move out of a view,
    naming the parameter (help: a part in place, or `clone(P)`);
  - **newly refused:** probes only, none in main's tests or guide (cmp.py:
    0 newly refused there, 0 IR or diagnostics changes). Most were unsound
    on main (`--checked`/valgrind: use after free, double free, a `Drop`
    twice), `max_by`/`min_by` among them (the review's MINOR 1). One class
    was sound by accident (LD742): forms whose concrete twins main refuses
    and which rustc refuses with E0507 (a moved value no drop reaches,
    `**x;` or `forget(**x)`; an unbounded `T` used only with Copy types;
    an item that owns nothing). All are pinned as tests/fail/r9h_*;
  - **the cost:** none. rustc refuses every newly refused form (E0507);
  - **the review** (~/.cache/kl-r9h-review/review.md): 0 BLOCKER, 0 MAJOR,
    2 MINOR, 2 NIT, mergeable; the MINORs and NIT 2 are R9H-3 (tests and
    docs);
  - **follow-up R9H-f (after the merge, NIT 1):** the help's `clone(P)`
    doesn't compile for a type with a `Drop` or an unbounded `T`: leave
    `clone` out for a `Drop` type, and for a type parameter say "bound
    `T: Clone` and copy it, or `T: Copy`".
- **R9H merged 2026-12-07** (main fast-forwarded to r9hole ad96d0f, then this record):
  - **the review and final verification:** one fresh Opus reviewer, whose verdict served as the final verification because the fix is small (a supervisor decision, for Graham to review). It reported 0 BLOCKER and 0 MAJOR. Its own cmp.py run found 0 newly refused, 0 IR differences and 0 diagnostics changes in main's tree and guide. 61 further probes were all refused, and rustc refuses each one with E0507;
  - **the suites at ad96d0f** (the head differs from f6b45fe by tests, docs and one comment): release and debug each passed 350 unit tests and 13,700 suite tests, including the 39 tests/fail/r9h_* programs;
  - **the delta board** (ad96d0f against 43646eb): 1 program, Linux 2/2 plain and 2/2 checked, native 7/7;
  - **LT2w's built review found the hole (FR-1);** LT2w-a pins n02, its `iter_mut` twin, once it merges main.


**LT2u designed** (LT2u-0, 2026-12-06, branch `lt2u` from lt1p 576aa18;
plan §38.37, LD600–LD627, decided by Claude for Graham to review; not
reviewed yet). A program's own templates, generic types, generic `impl`s
and function values take read-only plain views (and klc's templates
outside LT2's audited set).
- **The core answer:** each plain-view instance is checked as concrete
  code. The template is still checked once, as on main. Then each
  instance takes:
  - G2a: its types must be ones concrete code may form;
  - G2b: check.rs's view gates, replayed by an exhaustive walk;
  - G2c, G2d: own.rs and borrow.rs.

  Callers route by the instance's signature, made once before mono: the
  template's, with one lifetime label per class of type parameters
  linked by bounds (G3; `T: 'a` and `T: 'static` now read, Rust's
  spelling). They are never rechecked.
- **Other rules:** generic instances holding a plain view are view
  structs (G4). A call flows by signature into every writable
  destination (G5: R4 becomes LT1+'s F4). Function values are LD36 on
  the instance (G6). A bare-`T` result is a copy (LD43).
- **Corpus** (~/.cache/kl-lt2u-tmp/probes): 91 programs with Rust twins.
  - 25 wins, among them LT2's seven former wins and `put<T>`;
  - 38 soundness, all refused, the review's B1–B9 included;
  - 16 costs;
  - 12 governing.

  There is no new Kl-only program; one class is expected (LD622).
- **Costs:**
  - E3′'s non-static `[dyn]str` (LT2x);
  - `&x` of a `T` local holding a `str`, and `peek` (no F8 form by
    substitution, LD612);
  - closures capturing a plain-view value in a template;
  - views as trait arguments;
  - writable views (LT2w).

  Closures returning views are a later step (LD615).
- **Governing:** every rule keys on a new admission record made only
  where main reports U's refusal. About 45 tests/fail programs change
  (12 move to tests/run).
- **Size** ≈ +2,250 src and +450 unit tests (≈ +2,700), range +2,000 to
  +3,600; there was no estimate. Four steps: LT2u-a (functions), LT2u-b
  (types), LT2u-c (flows, after LT1+), LT2u-d (tools).
- **Least certain:** the walk's gates; drops in instances; the marking
  of mono-time formations; labels with LT1b-2's splits.
- **Seven dependencies on LT1+'s answers** (LT1p-0b: its review's
  BLOCKERs 1 and 2 and MINOR 2) are named in §38.37.8.
- **LT2u-0b** (the review's answers, §38.37.10; LT1+'s settled design
  merged in, §38.37.8 redone):
  - G8: every call inside an instance is routed by its callee's G3
    signature, as LT2's admitted call, or as a concrete callee; else
    refused;
  - G6 on every function value in an instance;
  - G2b: a per-site table of ~35 view gates (`box` of a `str`, a closure
    returning a view);
  - no F8 form or position by substitution;
  - G1's sites listed (implicit calls, LD415, `insert` kept);
  - LD413 kept (LT2w-a relies on it);
  - LD614: copies for flat classes, children otherwise.

  Corpus: 114 programs (LT2u 26 W, 48 S, 18 C, 12 G; LT2u-e 5 W, 4 S,
  1 C). Size ≈ +3,740 (+3,200 to +4,400), plus **LT2u-e (LT2w-u,
  writable views through a program's templates)** ≈ +750, a separate
  last step that can be shelved alone. Decisions LD628–LD647.
- **LT2u-0c** (the verification's answers, §38.37.12):
  - R9 is replayed on set calls' closures inside instances (v01, LD648);
  - G8 routes each inner call by its callee: PVA-free callees as main,
    `dyn` by the trait, closures by their body's instance (LD649);
  - a flat class's set results are copies (v02);
  - LT2u-e replays W3/W4, and E2 is `'Tᵢ: 'T` only.

  116 programs. Size ≈ +3,870, LT2u-e ≈ +810.
- **LT2u-0d** (round 2, §38.37.13): G8 runs LT2's whole check-time
  admission at set calls inside instances, R9's literal-closure gate
  included. v03 and v05 are refused; forwarding a closure to `filter` is
  a cost. Every LT2 rule it relies on is listed as replayed whole. 119
  programs; ≈ +3,950.
- **LT2u-0e** (round 3, the last design round, §38.37.14): the class of
  "a typing-time decision made with `T` opaque" is closed by G2e. Every
  view of a plain view formed in an instance must come from a listed
  origin (a parameter, a call's result, an element of E3′ storage or a
  held target, a copy, an R9 parameter, or `&` of a held target), or it
  is refused. Each typing-time decision is listed as a row (D1–D16).
  v06 and three more shapes are refused. 125 programs; ≈ +4,160, LT2u-e
  ≈ +830.

**LT2u built** (2026-12-07, branch `lt2u`, on lt1p's LT1+; plan
§38.37.16; tag LT2u-start). LT2u-1 is the per-site table; LT2u-2 to LT2u-5
are LT2u-a to LT2u-d, each governing-equal by cmp.py against lt1p's klc.
- **Won:** a program's generic functions, structs, enums and `impl`s
  given read-only plain views (`id(s[0..2])`, `Pair<str>`, `put<T>` of a
  view struct, function values). Each instance is checked as concrete
  code; callers route by its signature, with class labels and `T: 'a`.
- **Probes:** of 125 (my corpus with the reviewers'), all as designed but
  three costs reclassified (u_w03, u_w07: main's template check; u_w09:
  LD43's copy not built) and LT2u-e's (not built).
- **As built:** results are children only; there are no two-lifetime
  marked instances; klc's other templates keep the backstop; R9 inside
  instances is refused.
- **≈ +1,390 src, +210 unit tests**, 0.38× the estimate.
- **Not built:** T3; LT2u-e, which waits for LT2w-a.

**LT2w-0, the design** (branch `lt2w` from lt2x d9d2516; plan §38.38,
LD650–LD668, decided by Claude for Graham to review; nothing built).
Writable views through generic code, in two steps:
- **LT2w-a**: `iter_mut()` through klc's adapters. A writable plain view
  is admitted into the audited set only when its writable views are
  `iter_mut()`'s `IterMut`, reached through klc's instances (W1). It is
  admitted only at the set's iterator parameters (`W_SET`, W5's audit),
  never into an owner of a result (W3), and read-only through R9
  closures (W4). `iter_mut()` also takes view-struct elements (W2,
  LT2's c18).
- **LT2w-b**, after LT1+ merges: `&` of places holding a writable view
  (A6), by V-b1's rules through `**X` ≅ `*W`.
- **Why no unseen write invalidates a child of a writable loan.** The
  audited `next`s write only their own fields. Closures write only their
  own item and keep no view. A program's `next` that writes through its
  held loan (§38.5.8's hazard) is refused by W1. An audit replaces V-b2's
  plain mode (LD651).
- **The scope.** It is klc's set plus A6. A program's templates
  (`id(&mut n)`) wait for LT2u's mechanism, as LT2w-u (LD650).
- **The corpus** (~/.cache/kl-lt2w-tmp/probes, 76 with Rust twins): 28
  accepted (LT2w-a), 6 accepted (LT2w-b), 20 refused by both, 16 costs,
  6 governing, 0 Kl-only.
- **The size**: ≈ +875 in all (checker +540, tools +15, unit tests +320)
  against the plan's +1,500: 0.6×.
- **LT2w-0b, the review's answers** (~/.cache/kl-lt2w-review/review1.md:
  0 BLOCKER, 3 MAJOR, 8 MINOR, 5 NIT; plan §38.38.11, LD669–LD673, and
  LD653, LD656, LD661, LD665, LD666, LD668 amended):
  - `W_SET` is a table, with the `I` rows of `from_iter`, `Sum` and
    `unzip_of`. r09 is a win, and a program's own `Sum` is a cost.
  - a23 moves to C (main's R9). The m04 spelling is used everywhere.
  - A6 refuses copying a writable view out (LD669, K = 0).
  - `Peekable`'s `T` is W1's one item exception (LD670).
  - A W argument holding a trait object is refused (LD671, replacing
    LD666's fallback). Note 3 is LT2w-u's.
  - W4's walk is defined exactly, with patterns (LD673).
  - A6 views are F8 views under LD532, and `e` is a local view struct
    (LD672).
  - **The corpus**: 92 programs. A 29, B 6, S 23, B-S 6, C 22, G 6, K 0.
  - **The size**: ≈ +1,075 (up to +1,285 with LT2w-b's F8 range). That
    is 0.7–0.9× for the narrowed scope; LT2w-u adds +400–1,500.
  - **More than mechanical**: LD669 and LD671.

**LT2w-a built** (branch `lt2w`, main 951e844 merged in; plan §38.38.12
and §38.38.13; LD674–LD677, decided by Claude for Graham to review).
`iter_mut()` goes through klc's audited adapters and consumers (`W_SET`
with audit codes, W1–W5, LD670, LD671, LD673), and over view-struct
elements (W2).
- **New in the build:** R5's children of a writable admission are
  writable only through writable loans (LD675). That won c18 (the other
  `zip` side read), a25 and 69 build-corpus costs.
- **Checks:**
  - cmp.py: 0 newly refused, 0 IR differences, diagnostics only in
    lt2_c02 and lt2_c18;
  - cargo test: 321 + 13,748 passed, release and debug;
  - ir.sums: +111, none changed;
  - vscode-test: 95 + 13 + 61;
  - the corpora: K = 0;
  - the build corpus (300): 180 same, 108 both refuse, 12 costs (LT2u),
    0 K;
  - compile time ≤ +0.03%;
  - kits built, not run.
- **Waiting:** LT2w-b (A6) waits for LT1+ and LT1p-c in main.

- **LT2w-a merged 2026-12-07** (main fast-forwarded to lt2w 11cf03f, then this record; it supersedes the LT2w paragraph above that names main 951e844):
  - **the final verification** (a fresh Opus verifier, ~/.cache/kl-lt2w-final/verify.md): 0 BLOCKER, 0 MAJOR, 4 MINOR, 2 NIT; verdict merge. Its own cmp.py run against main 7a39768 found 0 newly refused and 0 IR differences, with diagnostics changed only in lt2_c02 and lt2_c18. K = 0. 190 new probes plus the review's 147 on both builds: valgrind clean, release and debug agree;
  - **the full checks at 11cf03f:** release and debug each passed 362 unit tests and 14,395 suite tests; vscode-test 95 + 13 + 61; tests/ir.sums +174 lines, none changed or removed; compile time +0.02% to +0.04% instructions; the kits (from a02ec66, which differs only in the plan and test code) exit 0;
  - **the delta board** (11cf03f against 7a39768): 58 programs, Linux 116/116 plain and 116/116 checked, native 7/7;
  - **R9H:** n02 is pinned (tests/fail lt2w_fr2_n02), W4's note agrees with R9H, and no writable route around R9H was found (170 R9H programs rewritten to `iter_mut()`, plus 20 hand-written routes and the verifier's 42 forms);
  - **follow-ups, LT2w-a-f** (all fail closed):
    - MINOR 1, a cost to list or lift: both sides of a writable `zip` item can't go to one call (`for p in v.iter_mut().zip(w.iter()) { g(p.0, p.1); }`, "this call gets two views of `v[..]`"); R5 gives each tuple part every argument's loans. rustc accepts it. Probes c14, c21, c25–c29, s03b, s11c;
    - MINOR 2, a cost to list: a setter on a view-struct `iter_mut()` item (`r.set(u[..])`) makes later reads of `rs` fail, while `r.s = u[..]` is accepted. Probes s07b, s07e, s07h, s07j;
    - MINOR 3: a program's template calling `xs.iter_mut().map(..)` at trait-object elements gets a "klc bug: ... isn't in LT2's audited set" text; it should be "not yet", with the cost listed. Probes w03, w28. **Fixed in KF3** (KF3-3);
    - MINOR 4: this record replaces the stale paragraph; plan §38.38.16 should record the final full checks;
    - NIT 1: W4's text for tuple items suggests `(**p).len`, which doesn't type-check for a tuple. **Fixed in KF3** (KF3-4);
    - NIT 2: iter_for.rs's note and guide chapter 12's row omit read-only view elements (`[dyn]*const i64`) and generic view structs, which stay refused.
  - **LT2w-b (A6)** stays refused with main's texts. Its design, LT2w-b0 (LD681–LD692), is drafted and goes to one design review next.
- **VBH: V-b1's lend hole, a fix of a main hole** (branch vbhole from main cf95ba5; plan §38.40, LD750–LD755):
  - **the hole** (the LT2w-b0 design review, findings 1 and 2): an owner used as a view of what it holds (`let w: *W = b`, `b: box W`) got no held set, and the fallback gave it the loan of `*b`. So writes through `(*w).r` invalidated no child of what `b` holds: a use after free reaching a local or a join (l08 prints garbage; `--checked`: "use after free"). The forms were `let`, assignment, `if`/`match`, loops, `box box W`, tuples, `defer`, a view struct's box field, and a `[dyn]box W` element; calls already failed closed;
  - **the fix** (borrow.rs, +30 lines): the lend of an owner place takes the owner's held loans as `&*b` does (`owner_view_held`), or fails closed (`HeldUnknown`); a temporary owner keeps main's path (LD751);
  - **governing rule:** cmp.py against cf95ba5 (2,725 programs, 16,410 builds) found 0 newly refused, 0 IR differences and 0 diagnostics changes;
  - **newly refused (probes only):** a read of the viewed target between making the owner and lending it (p37, p41; rustc E0502). It is sound, but the checker can't tell it from p40, its unsound twin (LD752);
  - **newly accepted (probes only):** a lend given to a call with no conflicting child (l02, `grow(b)`; rustc accepts), because the held set is now exact (LD753, for Graham to review);
  - **tests:** tests/fail/vbh_* (30), tests/run/vbh_* (14), with the F8 ones;
  - **after merging main 15b0368 (LT1p-c, F8):** a clean merge; the audit's verdicts hold on both builds. F8 × VBH: reassigning the text a lent `box W` views (f05) is a use after free on main 15b0368, refused; a shorter `str` stored through the lend is refused; `bump(&(*w).s)` through the lend is newly accepted, as main accepts it through `&*b` (LD754, for Graham to review); cmp.py against 15b0368: 2,821 programs, 16,956 builds, 0 newly refused, 0 IR differences, 0 diagnostics changes.
  - **after merging main 77557c8 (LT2u):** a clean merge; every probe's verdict unchanged. LT2u × VBH: a `box` of a generic view struct is refused before any lend, on both; a `str`-holding struct as a template's `T` lent and reaching the caller is refused on both; in an instance, the lend `let w: *T = *b` now has `&**b`'s text (both refuse); cmp.py against 77557c8: 2,959 programs, 17,628 builds, 0 newly refused, 0 IR differences, 0 diagnostics changes.
  - **review 1** (1 BLOCKER, 0 MAJOR, 2 MINOR, 1 NIT), fixed in VBH-7:
    - BLOCKER 1: a temporary box lent inside a struct literal, a tuple or `Some` given to a call lost the held set (t13–t15, use after free on main and VBH). The temporary's lend now holds its value's loans (LD751 revised);
    - hoisted owners (`if`/`match`/block) take the lend arm: main use-after-frees h06, h08, t04b, t07 and L07 are closed. t04 is newly refused (LD755, rustc refuses); h03 and p52 are newly accepted (LD753);
    - f10 and f22 are pinned; HeldUnknown's advice for a box is fixed (defensive);
    - cmp.py against 77557c8: 2,959 programs, 17,628 builds, 0 newly refused, 0 IR differences, 0 diagnostics changes.

- **LT1p-c merged 2026-12-07** (main fast-forwarded to lt1pc a701419, then this record):
  - **the final verification** (a fresh Opus verifier, ~/.cache/kl-lt1pc-final/verify.md, at 04d96a6): 0 BLOCKER, 0 MAJOR, 3 MINOR, 2 NIT; verdict merge. Its own cmp.py run against main 7a39768 found 0 newly refused and 0 IR differences, with diagnostics exactly in the 41 listed programs. 97 new probes; every earlier BLOCKER and MAJOR (B1, B2, M3, M4, B12, M13, M14) stays closed;
  - **after the verification:** LT1p-c13 (89a55df) fixed the full checks' two failures (`klc fmt` on two tests; the debug `fuzz_every_position` stack overflow, by moving the F8 `&` arm out of `expr_inner`, no behaviour change; read by the supervisor), then e2aafbf (an OPEN_ITEMS §4 note on the 2 MB test-stack margin) and a701419 (main cf95ba5, LT2w-a, merged; two trivial conflicts);
  - **the checks at a701419:** 929 probes identical to 89a55df on both builds; LT2w's tests 57/57 run and 58/58 fail; cmp.py against cf95ba5: 0 newly refused, 0 IR differences, diagnostics in 42 programs (the 41 plus lt2w_s14, which gains T6's flow note); 16 F8 × `iter_mut()` probes, every unsound form refused; release 372 unit + 14,908 suite tests passed; debug the same except one 20 s wall-clock test (gtraits, 20.6 s under load), which passes alone; vscode-test 95 + 13 + 61; kits from a701419 exit 0; tests/ir.sums additions only; compile time +2.6% to +2.9% (ruled codegen-unit partitioning, equal at 1 CGU);
  - **the delta board** (a701419 against cf95ba5): 41 programs, Linux 82/82 plain and 82/82 checked, native 7/7;
  - **follow-ups, LT1p-c-f** (all fail closed):
    - MINOR 1: in f8walk.rs `storage()`, a `Never` arm (`panic`, `return`, `unwrap`'s `None`) counts as "not storage", so a join with a diverging arm in an F8 function gets two false LD544 errors (y04–y07; rustc accepts). Fix: a `Never`-typed expression is storage; pin y05 and y06 in tests/run;
    - MINOR 2: an F8 result must use one lifetime for the view and its pointee (`*'a str<'a>`); projections like `fn srcp<'a, 'b>(lx: *'b L<'a>) -> *'b str<'a>` are refused (rustc accepts). State it in LD737 and guide chapters 6 and 21;
    - MINOR 3: pin LD737's costs (`swap(q, r)`, `take(q)`, the identity result) and the read-only hover (`F8_HOVER_RO`);
    - NIT 1: `take(&x)` of a `str` or tuple local gets a false "holds a closure" text (rustc accepts s07): list it or give it its own text;
    - NIT 2: §38.35.16's "Kl-only acceptances: none" should name main's slot-rule class (z02, a01e: an inner block's local read after the block; sound by plan §9.8, rustc E0597);
    - the debug `expr_inner` frame against the 2 MB test-thread stack (OPEN_ITEMS §4).

- **LT2u merged 2026-12-07/08** (main fast-forwarded to lt2u dbb3d55, then this record):
  - **the built review** (~/.cache/kl-lt2u-built-review/review1.md) and its fix rounds: MAJOR 2 (a stack overflow on recursive generic types: LT2u-13's `recursive_views` refusal and the `lts_elem` cut), LT2u-14 (a use after free the builder found itself: a concrete struct literal of a marked type), BLOCKER 3 (a depth limit that failed open: LT2u-16, then LT2u-18 made every walk exact, with no cap), MINOR 9 (the cap refusing main programs: removed by LT2u-18);
  - **the fresh final verification** (~/.cache/kl-lt2u-final/verify.md) found BLOCKER 1: a store through a view nested in a tuple, `Option` or `Result` parameter escaped its caller (`inst_regions` put the class in `held`, `flow_call` read `own`). The step had then had four fix rounds; **Graham decided a last round, with the verifier checking the fix diff** (no further fresh verification). LT2u-21 gives a nested class the shape concrete code gets (`own`), so F1 refuses the store in the instance and the caller routes it. Cost: f17 (rustc accepts) is refused, as main refuses its concrete twin;
  - **the fix check** (the merge gate, the same verifier): 0 BLOCKER, 0 MAJOR, 0 MINOR, 1 NIT; verdict merge. Its own cmp.py run against main 15b0368: 0 newly refused, 0 IR differences, diagnostics in 69 programs, all refused by main and listed in §38.37.16. 545 probes on both builds, 62 accepted ones clean under `--checked` and valgrind;
  - **the full checks at dbb3d55:** release 406 unit + 15,470 suite tests passed; debug the same at d1d6a8d (LT2u-23, test code only: the tests that format or rename every tests/ file now run on klc's stack, as the 300-deep pins overflowed a 2 MB test thread); the corpus against 15b0368: 96 newly accepted, 0 newly refused (g03_dyn300 a load timeout, accepted alone); the three kits and vscode-test pass;
  - **the delta board** (dbb3d55 against 15b0368): 41 programs, Linux 82/82 plain and 82/82 checked, native 7/7;
  - **follow-ups, LT2u-f:** NIT (the fix check): LT2u-21's note says concrete code's region shape; concrete code also needs the target to be a view struct, an LT-S owner or an F8 pointee (unreachable: main refuses those shapes first, x05–x07). The costs in §38.37.16 and guide chapter 10 (MINOR 8, LT2u-20, `recursive_views`, f17's nested store) are candidates to lift later;
  - **LT2u-e** (LT2w-u, writable views through a program's templates) is **shelved** (Graham 2026-12-07): LT2u-20 refuses `iter_mut()` over view-holding elements in a template given a plain view, failing closed.

- **VBH merged 2026-12-08** (main fast-forwarded to vbhole 5adf7d4, then this record): the fix of main's V-b1 lend hole (§38.40, LD750–LD755), found by the LT2w-b0 design review:
  - **the fix review, also its final verification** (~/.cache/kl-vbh-review/review.md): BLOCKER 1, a temporary box lent implicitly inside a struct literal, tuple or `Some(..)` given to a call reached the callee without its held set (LD751's first argument was wrong; a use after free on main too). Fix round 1 (VBH-7) gives a temporary owner's lend the temporary's value as its held set. MINOR 2 (hidden locals of `if`/`match`/block owners take the new arm; more of main's use-after-frees closed) and MINOR 3 (tests) fixed in the same round;
  - **the fix check** (the merge gate, the same reviewer): 0 BLOCKER, 0 MAJOR, 0 MINOR, 1 NIT; verdict merge. cmp.py against main 77557c8: 2,959 programs, 17,628 builds, 0 newly refused, 0 IR differences, 0 diagnostics changes;
  - **newly refused probes** (none in main's tree): p37, p41 (LD752) and t04 (LD755), sound reads the checker can't tell from a use after free; rustc refuses all three. **Newly accepted probes:** l02, f12, p52, h03, n12 (LD753) and f01, f10, f15, f22 (LD754), each clean under `--checked`, rustc-agreed or matching main's explicit `&*b` twin;
  - **the full checks at 07bc1b2** (5adf7d4 adds docs only): release and debug 406 unit and 15,654 suite tests passed; the three kits exit 0;
  - **the delta board** (5adf7d4 against 77557c8): 14 programs, Linux 12/12 plain and 12/12 checked, native 7/7;
  - **follow-ups, VBH-f:** NIT 5 (fix check): n02 (`f(W2 { w: mkp(x.r).0 }, x.r)`) reaches the new arm's `HeldUnknown`, which the comment and §38.40 call unreachable; it fails closed with the right advice, but the debug build adds "(a klc bug in this debug build …)". Correct the comment and record and pin n02. `owner_view_held` lacks the `&*b` path's `narrow` (less precise, not less safe). LD750–LD755 are decided by Claude, for Graham to review.

- **The LT1+/LT2u/LT2x/LT2w batch closed 2026-12-08** (Graham 2026-12-06, unattended; main 5714a9e):
  - **merged:** LT2x (951e844), LT1+ (43646eb), R9H (7a39768, a main hole), LT2w-a (cf95ba5), LT1p-c (15b0368), LT2u (77557c8), VBH (5714a9e, a main hole). Each passed its final verification with 0 BLOCKER and 0 MAJOR, the governing rule (cmp.py against the main before it) and a delta board run;
  - **the full board run** on kits from main's code (vbhole 5adf7d4): Linux 2,098/2,100 plain and 2,098/2,100 checked (2 manual), native 101/101, bare metal 11/12 plain and checked (`reaction`, which needs the buttons), board-check --boot 19 PASS, 0 FAIL. The board's /usr/bin/klc is now main 5714a9e's;
  - **deferred:** LT2w-b (A6), Graham 2026-12-07, as not needed for self-hosting. Its redesign LT2w-b0 and its design review (2 BLOCKER, 5 MAJOR, 7 MINOR, 2 NIT, open) are kept as they stood in docs/design/ (plan §38.41);
  - **shelved:** LT2u-e (LT2w-u, writable views through a program's templates); LT2u-20 refuses it, failing closed;
  - **follow-ups:** LT1p-c-f, LT2w-a-f, LT2u-f, R9H-f, LT2x-f, VBH-f (above), and the debug build's test-thread stack margin (several suite tests now run on klc's own 64 MB stack);
  - **decisions for Graham to review:** the LD numbers of the batch's steps (LT2x, LT1+, R9H, LT2w-a, LT1p-c, LT2u and VBH, LD500–LD755 as recorded in §38.35–§38.40, except the deferred LD681–LD692), each marked "decided by Claude";
  - **next:** self-hosting (SELF_HOSTING_PLAN.md), from SH0.

## 1h. Self-hosting: Kl limits found (SH0, 2026-12-08)

Each limit found while building the library klk needs (lib/hash.kl, collections.kl, process.kl,
ascii.kl), with the code that hit it and what the library does instead. None blocked the work, so klc
is changed only for the new modules themselves (the library list, `YIELDING`, the `kl_os_` extern
rule and the bare-metal refusal for `process`).

1. **A `str` can't be a table's key.** Three recorded rules each stop `HashMap<str, V>`:
   `[dyn]T` at `T = str` holds only static strs (E3', so `fn put(var self, k: K)` at `K = str` is
   refused: "can't store this str in a [dyn]str array"); `[dyn]` of a generic instance that holds
   views (`[dyn]Slot<K, V>` at `K = str`) isn't followed (LT2u's built-review MINOR 2); and no trait
   can be implemented for a view (LD606: `impl Hash for str`, `impl Borrowed<str> for String`).
   (tests/fail/hashmap_str_key.kl.) Workaround: `collections.StrMap<V>` and `StrSet` copy each key
   into a String on its first insert and look up by `str`; `StrSet.intern` numbers names so a
   compiler keeps `i64` ids instead of `str` slices.
2. **A view struct can't be a key either, in klc's library.** `HashMap<Name, V>` with
   `struct Name<'a> { s: str }` works in a program's own module, but a library's generics are
   checked as klc's own, which refuse a type argument that holds a view ("`Name` holds a view, and a
   type parameter stands for a type that can be stored", LD617's backstop). The design review had
   found it accepted only in a sibling module, and even there `remove`, `clear`, `keys()` and a
   `[dyn]` of such tables are refused ($slice's `swap_remove` and `truncate` would get a plain view,
   LD617; LT2u's MINOR 2). (tests/fail/hashmap_view_key.kl.) Workaround: `StrMap`; or copy
   lib/collections.kl beside the program.
3. **No borrowed lookup (Rust's `Borrow`).** `HashMap<String, V>.get(&String)` is the only form: a
   generic `get_str` needs a trait over `str` (item 1) and an inherent `impl<V> Map<String, V>` is
   refused ("an `impl` of a generic type is written for all of it"). Workaround: `StrMap`.
4. **A user iterator can't yield a pair of pointers.** `type Item = (*const K, *const V)` is
   refused ("an associated type's value is stored, as a type argument is"). Workaround: the tables keep
   dense arrays and give `keys()`, `values()` and `values_mut()` as slices that pair up by index.
5. **`where K: Copy` on one method binds the whole `impl`** (`fn key_at(self, i: i64) -> K where K:
   Copy` inside `impl<K: Eq, V>` makes `new` need `K: Copy` too: `HashMap<String, V>` was refused). The
   note pointed at the `impl`'s parameter list (fixed at KF1: it points at the `where`). Workaround: `key_at` in a second `impl<K: ... + Copy,
   V>` block.
6. **`()` isn't a type argument.** `HashMap<K, ()>` is refused. Workaround: `collections.Unit`, an
   empty struct.
7. **A literal's address can't be taken**: `m.get(&3)` is refused ("cannot take the address of a
   temporary value"); `let k = 3; m.get(&k)`.
8. **No static call on an explicit generic instance** (`HashMap<K, V>.hash_of(k)` doesn't parse).
   Workaround: a free generic function (`hash.hash_key`).
9. **A field and a method can't share a name** (`keys`): the fields are `ks` and `vs`.
10. **`for x in xs` over owners or view holders by value is refused**: `.iter()` or an index loop.
11. **A library can't call the library code behind `v.swap_remove(i)` and `v.clear()`** unless the
    *program's* own files name them (milestone E's scan, ED29): a table whose body used them failed
    to compile in a program that didn't. Nor can a library's `test fn`: they are checked in every
    program that uses the library. Workaround: collections.kl does both with `set_len` (a `[dyn]T` is
    its data pointer, length and capacity), as lib/slice.kl does, and its tests avoid `iter_mut` and
    `swap_remove`.
12. **klc emits every function, struct and extern declaration of every module a program loads**, used
    or not (only methods, generics and closures are pruned). So nothing can be added to `os` or
    `text` without changing the IR of every program that uses them (the design review's BLOCKER 1);
    the new libraries are modules of their own, and `process` is the one place that calls the
    runtime's `kl_os_` helpers beside `os`.

13. **The fields of a `pub` struct are all visible** (guide ch. 13), so a library type can't keep an
    invariant its `unsafe` code needs: `process.Command` once held an argument count that the C helper
    trusted, and safe code could set it (the built review's MAJOR 1). The runtime now takes every
    count from a buffer's length. A library's own file can't hide a field.
14. **SH0-f:** every later free function, struct or extern added to `hash`, `collections`, `process` or
    `ascii` changes the IR of the programs that use them (item 12); see SELF_HOSTING_PLAN §8.
15. **A library's own tests can't live in the library's file** if they need helper structs or functions:
    they go in tests/libtests/ (the suite runs them).

Found at SH1 (klk's front end, 2026-12-08); none blocked it, and klc wasn't changed:

16. **A one-lifetime view struct is one view to a call** (a cost, not a limit): in `struct Lexer<'a> {
    src: str, diags: *Diags, syms: *StrSet }`, `self.syms.intern(self.src[a..b])` is refused ("this
    call gets two views of `self.{src, diags, syms}`"), even through a local copy of the slice; rustc
    accepts (the fields are apart). Guide ch. 6: such a struct is read whole. Two lifetimes split it:
    `struct Lexer<'a, 'b> { src: str<'a>, ..., diags: *'b Diags, syms: *'b StrSet }` with `impl<'a,
    'b> Lexer<'a, 'b>` compiles (the review's probe r16a); at most two lifetimes per struct. klk's
    lexer and parser instead own the diagnostics and the symbol table while they run (moved in and
    out with `take`; klk/lexer.kl `Lexer`, klk/parser.kl `parse`).
17. **No `[dyn]` literal with elements** (`vec![..]`): `var v: [dyn]i64 = [3, 1, 0]` is refused.
    Workarounds: `append(&v, a, b, c)`, or a fixed array and `v.extend_from_slice(a[..])`.
    (SH3b met it again for a `[dyn]fn` field: klk/drops.kl's `Outlined` table is a `[38]fn` and a
    `[14]fn` instead, whose length the dispatch knows anyway.)
18. **No `include_str`**: klk reads klc's library texts at run time from a directory (`--lib`,
    `KLK_LIB`, else `lib`; klk/main.kl). SH4 (klk builds itself and its programs) needs one of
    `include_str` or a pinned library path (SELF_HOSTING_PLAN §4 SH4). **Pinned at SH3e2**
    (Graham 12-12: the pin now, `include_str` later): klk/libpin.kl holds the digest of each library
    file and of klrt.c, and `klk build --pinned` reads no others (SELF_HOSTING_PLAN §27, E7, E8).
19. **No 128-bit integers**: klc's `u128`/`i128` literal values are a two-word `Wide` (klk/wide.kl);
    harmless, as the parser does no 128-bit arithmetic beyond negation.
20. **A module's name can't name a local, a parameter or a function** of a file that uses it (`use
    syms;` with a parameter `syms`; `use modules;` with a function `modules`). A deliberate rule, with
    its own message and note ("`syms.x` must mean one thing"), so a cost, not a limit (the built
    review's NIT 4). klk's module is `symtab`, its dump function `loaded` (klk/symtab.kl).
21. **Fixed at KF1** (the depth guard; "Fixed during self-hosting (KF1)" below). **`main` runs on the default 8 MB stack**, and Kl can't ask for more (klc runs its phases on a
    64 MB thread). klc's patterns have no depth limit (every other nesting is bounded by MAX_NESTING,
    512, which needs at most ~3 MB). Measured by bisection (the built review, x86-64): klk takes
    ~2,800 pattern levels on 8 MB and ~22,700 on 64 MB; klc ~32,700. Past its limit klk dies with a
    **bare SIGSEGV** and no message (klc: "has overflowed its stack", SIGABRT). The oracle runs klk
    with a 64 MB stack limit (`--stack`, default 64); its edge files include 2,700 and 20,000 levels
    (equal) and 25,000 (a recorded known difference, which the harness checks still differs). An
    option, for Graham (it newly refuses programs, so it is a governing-rule exception): give
    `pattern` klc's `nested` guard in both parser.rs and parser.kl; then 512 levels fit main's 8 MB
    and klk and klc agree up to the shared limit. SH4 needs it or a measured stack on the board
    (SELF_HOSTING_PLAN §4 SH4). (klk/parser.kl `pattern`.)
    **SH4-3 (2026-12-14, SELF_HOSTING_PLAN §30):** klk now raises its own soft `RLIMIT_STACK` to
    min(hard, 128 MB) at start, in-process (klk/stacklimit.kl, two `extern fn`s), and gives the old
    limit back before clang and the tests run. That is the workaround for this item; Kl itself still can't
    size `main`'s stack or a thread's. Past 128 MB klk still dies with a bare SIGSEGV, but nothing klc
    accepts gets there (§30's table).
    **KF9 (2026-12-16, SELF_HOSTING_PLAN §63):** that workaround stopped at the hard limit: under a hard
    8 MB limit klk died of SIGSEGV past ~5,650 `+` terms, which klc takes (the Fable review's C1). klk
    now runs on a thread with klc's stack, as klc does (stacklimit.kl `run`, through `pthread_create`
    with an `export fn`'s address read from its function value), and the parser's height limit follows
    that stack by klc's formula, so klk takes and refuses chains exactly where klc does under any stack
    or address space limit. Kl still has no way to size a stack or pass a function to C.

Found at SH2's design (klk's checker, 2026-12-08; probes ~/.cache/kl-sh2-tmp/probes/, the review's
~/.cache/kl-sh2-review/probes/); none blocks, and Graham (2026-12-09) chose no language work for them now:

22. **klc emits no `llvm.lifetime` markers**, so a function's frame holds every local and temporary of
    every arm at once: a 150-arm `match` had a 24 KB frame and recursed 345 levels on 8 MB (each arm
    outlined into a method: 37,381). Markers on single-block temporaries gave the same function a
    136-byte frame (the review's measurement), but they change every program's IR (a governing-rule
    exception, sensible only before SH3). klk's recursive dispatchers only dispatch: each arm is a method.
23. **No `checked_*` integer methods and no `i128`/`u128`** (Kl's integers wrap, so klc's `wrapping_*`
    are plain operators): klc's ~30 `checked_*` calls and its i128 ranges go through klk's ovf.kl.
24. **`|` alternatives can't bind names** (`Slice(e, _) | Ptr(e, _) => ...`; klc has ~217 such arms):
    duplicated arms or a helper.
25. **No let-chains**: `if let Some(x) = o && x > 2` parses as `let Some(x) = (o && x > 2)` (klc has ~123):
    nested `if`s.
Also used, not new: no `Rc`/`RefCell` (§2 of SELF_HOSTING_PLAN: klk's checker is one owner with ids) and
no ordered map (the SH0 list below).

Found at SH2a1 (klk's names and types, 2026-12-09); none blocked it, and klc wasn't changed:

26. **Modules can't use each other in a cycle.** klc's names.rs, names/regions.rs and hir.rs refer to
    one another; in klk `FnRegions` (with `Leaf` and the labels' constants) is in hir.kl, regions.kl
    uses names.kl, and `collect`'s driver is a module of its own (collect.kl) that uses both.
27. **A closure can't borrow what the call it's passed to borrows writably too** (with a `*const`
    parameter the same shape compiles): device.rs's `collect` takes a
    resolver that resolves a field's `as E` type through `Globals`, which klk can't lend twice. klk runs
    device.kl's `collect` once with a resolver that only records the types asked for, resolves them,
    then runs it again with one that answers (keeping each answer's diagnostics for its turn, so they
    come in klc's order). (klk/names.kl `collect_devices`.)
28. **`[]` isn't a slice argument:** `f([])` where `f` takes `[]const i64` is refused; klk passes
    `e[..]` of a `let e: [dyn]i64 = [];`.
29. **A local can't have a used module's name** (`names`, `ast`): regions.kl's locals are `lnames`.
30. **`unwrap()` can't move an owner out of an indexed `Option`** (`self.funcs[i].method.unwrap().name`):
    a `match` that clones the field. (Rust's `as_ref()`; the same family as item 10.)
31. **A `str` from a method of `self` keeps all of `self` lent** (item 16's cost for one-lifetime
    receivers): a name read with `self.text(sym)` is copied (`format(...)`) before `self` is written.
    *Corrected (the SH2b1 built review's NIT 2, the SH3d1 review's MINOR 4):* this is Rust's elision
    too, and Kl has Rust's answer: a method returning text that doesn't live in `self` says so,
    `-> str<'static>` (~/.cache/kl-sh3d1-review/probes/p_static.kl builds and runs), and then `self`
    isn't kept lent. Only a `str` that really is `self`'s needs the copy.

Found at SH2a2 (klk's trait step, 2026-12-09); none blocked it, and klc wasn't changed:

32. **`Option` has no `take` or `as_ref` method, and a pattern can't bind `var`** (`Some(var hs)`
    doesn't parse): `o.take()` is refused ("`Option<i64>` has no method `take`", whose note lists
    the 16 methods, `map` among them). An owner is moved out of an `Option` field with the built-in
    `take(&self.f)`, which leaves `None`; a field's vector is then updated by take, push and put
    back (klk's `rule_hits` in types.kl, since SH2a2-fix). (The same family as items 10 and 30;
    corrected by the SH2a2 built review's MINOR 5.) SH3c met its kin: no `as_mut` either, so
    klk/mono.kl's `set_sym` replaces a function's `Option<FnSym>` whole.
33. **A slice has no `clone`** (`to_vec`): a `[]T` seen through a view is copied into a `[dyn]T`
    element by element, by a loop or `xs.iter().map(|x| *x).collect()` (`where_pred`'s
    `shared_ps` in traits.kl).

Found at SH2b1 (klk's checker core, 2026-12-09); none blocked it, and klc wasn't changed:

34. **An or-pattern can't bind names** (`A(x) | B(x) => ...`): each alternative is its own arm, with
    the body repeated (check.kl's `type_has_dyn`, `receiver`; the builder expanded them with a
    script).
35. **A call that takes `var self` can't take an argument read from `self`** ("this call gets two
    views of `*self`"), as in Rust (E0502, E0499). *Reworded (the SH2b1 built review's NIT 2):*
    two causes, neither new. `self.diags.push(Diag.error(.., self.show(t)))` is refused only because
    klk's `show` takes `var self` (it caches), and rustc refuses that too: no interior mutability
    (no `RefCell`, "also used, not new" after item 25; with `show(self)` it compiles). A `str` a method of `self` returns
    (`sig_pend`'s step name) is item 31's, answered by `-> str<'static>` when the text isn't
    `self`'s. klk binds such values to a local first.
36. **An `Option` can't be matched through a view** (`match &o` is refused: "can't match on a value
    of type `*const Option<String>`"). *Reworded (the SH2b1 built review's NIT 2):* matching an
    `Option` by value twice moves it twice, which rustc refuses as well; Kl's own gap is that the
    second match can't look through `&o`, as Rust's can. klk's first match binds `var` defaults
    and `if let` reads the rest.
37. **No `\u{...}` escape in a string literal, and `String.new()` isn't seen in a file that doesn't
    name its trait**: U+FFFD is written as its UTF-8 bytes, an empty `String` as `[]`.

Found at SH3d1 (klk's lowering core, 2026-12-09; the built review's MINOR 4); none blocked it, and
klc wasn't changed:

38. **No `noinline` (nor any control of inlining)**: LLVM inlines a function called once into its
    caller, so outlining an arm into a method (item 22's remedy) doesn't shrink a frame when the
    method has one call site: its locals come back into the frame every level of a recursion holds.
    Workaround: call the method through a function value (a struct field of `fn` type), which LLVM
    can't see through: klk/lower.kl's `Outlined` (`self.o`) for the recursions of long method
    chains and of `match`es nested in arm bodies, with a `match`'s state on the heap (`Fl.ms`).
    What keeps the method out of line is that its address is taken (it then has a use besides its
    one call), so a direct call does as well while the `fn` value exists (SH2c2a-fix-1 measured it:
    check.kl's `CkOutlined`, whose entries removed grow `call`, `expr`, `infer`, `field`, `unary`).
    SH4b1 (SELF_HOSTING_PLAN §28 B4) used it again for the machine's lowering (`intrinsic`,
    `intrinsic_emit`, `atomic_emit`, `reg_emit`, `reg_wait`). A direct call of a small `intrinsic`
    still grew `ex_call` from 248 to 440 B, because LLVM inlined it and its argument loop came with it.
    Through `Outlined`, `ex_call` is 280 B: the 32 B left are the `Val` temporary of the call's result.
39. **`v.extend(view)` is refused** for a `[dyn]T` and a view's elements ("a type parameter stands
    for a type that can be stored", the LT2u rule): a loop of `push` (klk/lower.kl's `push_all`).
40. **`null` is a keyword**, so it can't name a local (lower.rs's `let null = ...`): renamed.
    (`types` and `wide` as locals are item 29's.)
44. **`str` has no `starts_with` (or `ends_with`) method**, as Rust's has (SH3b, 2026-12-10). The
    answer is already in the library: lib/text.kl's free functions `text.starts_with(s, p)` and
    `text.ends_with(s, p)`, which klk/drops.kl uses. Not a gap, only Rust's spelling missing.
45. **`&opt` can't be a match's scrutinee** (SH2c2a, 2026-12-11; corrected by the SH2c2a built
    review's MINOR 5): `if let Some(h) = &opt` is refused ("can't match on a value of type
    *Option<...>"), where Rust's match ergonomics bind `h` as a reference. Matching through a view
    works and moves nothing: `let p = &opt; if let Some(h) = *p { ... }` (in a loop too), or a
    parameter `hp: *const Option<T>` read as `*hp` (check.kl's `hint_literal`, `hint_fill`). Only a
    spelling cost, not a gap; SH2c2a's `HintIn` workaround is gone (SH2c2a-fix-1).
46. **A struct's methods can only be defined in its own module** (SH2d, 2026-12-12): `impl a.S`
    in module `b` is refused ("methods of `a.S` can only be defined in module `a`"). Rust allows
    `impl` blocks in any module of the crate. klc's checker is split across 29 files of
    `impl FnChecker` blocks; klk's can't be, so SH2d's closures, iterator loops, sorts and
    sequence methods (about 2,500 lines) went into check.kl, now about 19,300 lines. Neither free
    functions taking `*Ck` nor an extension trait (`impl b.Ext for a.S`, which klc accepts) in
    another module would help: check.kl's dispatch would have to `use` that module, which `use`s
    check.kl, and Kl refuses a cycle of modules ("`use a;` makes a cycle of modules"). Only
    function values set up outside check.kl (as `CkOutlined`'s) would reach code in another
    module (the SH2d1 review's NIT 2). Also met: an array
    literal isn't a `[dyn]T` (`let v: [dyn]i64 = [x];` is refused, "expected [dyn]i64, found
    [1]i64"), so klk pushes instead.

Found at SH2b2 (klk's patterns, constants and globals, 2026-12-10; the built review's MINOR 3);
none blocked it, and klc wasn't changed:

41. **No mutual module imports:** names.kl must evaluate a constant array length while it collects,
    and the evaluator is check.kl's, which imports names.kl. Workaround: names.kl holds a function
    value (`len_hook: Option<fn(*Names, i64, *Diags) -> Option<u64>>`) that check.kl sets; the
    hook builds a whole checker and leaves its HIR, globals and constants for the next `new_ck` in a
    module-level `var PRE: [dyn]Pre` (check.kl), global mutable state where Rust would pass the
    state or have the modules import each other.
42. **A top-level `var` that owns memory can't be viewed across a call:** `PRE` is moved out with
    `take(&PRE)`, used, and assigned back (`PRE = pre`).
43. **A `[dyn]T` a call returns can't be iterated in place** (`for x in self.elems(a).iter()` is
    refused: the temporary is viewed past its statement); Rust keeps such a temporary alive to the
    statement's end. klk binds it to a local first. (A method taking `var self` that `self`'s
    other methods call, such as klk's `key_sym`, makes its callers `var self`: item 35's.)
47. **`Command` sets no environment variable, has no time limit and makes no process group**
    (lib/process.kl: `new`, `arg`, `args`, `status`, `output`), and **a `String` has no `push`**
    of a byte (diag.kl's `push_byte`). **Closed by SH6a (2026-12-16):** lib/child.kl (spawn with
    any streams and extra descriptors piped, an environment, a process group; `poll`, `try_wait`,
    `kill`, `set_nonblocking`, `read_exact`) and lib/fs.kl; klk/testrun.kl runs each test as klc's
    runner does, with no coreutils `env`/`timeout` (SELF_HOSTING_PLAN §62).
48. **A function can't return a `[dyn]str` of views of its argument** (`fn lines(s: str) ->
    [dyn]str` is refused: "`[dyn]str` (`'static`) holds strs that aren't static"); Rust's
    `Vec<&'a str>`. klk/testrun.kl copies the lines into `[dyn]String`.
49. **An aggregate result through a function value costs the caller's frame** (SH4b4,
    2026-12-14): a call through a `fn` value (CkOutlined, item 38's remedy) that returns an
    `Option<i64>` or a tuple keeps a stack slot for the result in the caller, and LLVM's
    allocation around it grew the caller more than the slot: `type_path_call` 1,512 → 1,784 B
    with one `-> Option<i64>` hook at its start, `stmt_inner` 1,784 → 1,976 B with
    `-> (hir.Stmt, bool)` and `-> Option<(hir.Stmt, bool)>` entries. klk's machine entries
    return a plain `i64` instead: -1 for "not this case" (expression ids are never negative) and
    `-1 - x` for "x, and it diverges" (`wait_until`), which brought both back to +0 and +32 B. Rust
    returns such small values in registers.

**Left for SH1 and SH3** (the design review's MINOR 5): `Command.current_dir` (clang's temp
directory, driver.rs's bare-metal build), an ordered map (klc uses `BTreeMap` 28 times; the tables
here are insertion-ordered, with `keys()` slices a caller can sort), `shift_remove`, `HashSet`
operations (union, intersection) and `HashMap` `retain`/`drain`, stdin for `Command`.

- **SH0 merged 2026-12-08** (main fast-forwarded to sh0 e9e3d12, then this record): the library self-hosting needs (SELF_HOSTING_PLAN §4 SH0), under the lighter process Graham set for SH0–SH4 (design, one review, build, one built review, cmp.py as the merge gate):
  - **new modules:** lib/hash.kl (`Hash`, `Hasher`), lib/collections.kl (`HashMap`, `HashSet`, `StrMap`, `StrSet` with `intern`; insertion-ordered dense arrays and an open-addressed index), lib/process.kl (`Command`, `ExitStatus`, `Output`, temp files and directories, `is_file`, `is_dir`, `canonicalize`; Linux only, refused on bare metal) and lib/ascii.kl; the process helpers in runtime/klrt.c under `-DKL_PROCESS`, compiled only for a program that loads `process`. Nothing was added to `os` or `text` (limit 12);
  - **the design review** (~/.cache/kl-sh0-review/review.md): 1 BLOCKER (additions to `os`/`text` change every user's IR: the new code went in new modules), 1 MAJOR (view-struct keys and `key_at`: `key_at` in its own `K: Copy` impl, `StrMap` for `str` keys), 6 MINOR, 3 NIT; verdict build with the changes;
  - **the built review** (~/.cache/kl-sh0-built-review/review.md): 0 BLOCKER, 1 MAJOR (safe code could set `Command`'s argument count, which the C helper trusted: the runtime now counts the strings in the buffer; tests/run/os_command_bad_fields.kl), 7 MINOR, 3 NIT. Fix round 1 (SH0-7 to SH0-9) fixed the MAJOR, MINORs 1, 2, 4–7 and NITs 1 and 3; MINOR 3 (a program's own `hash.kl` with `use collections;`) is documented as refused. The fix check found MINOR 8: `-DKL_PROCESS` came from matching `@kl_os_spawn` in the IR text, so a program with its own C or `export fn kl_os_spawn` and no `process` failed to link (main runs both). Fix round 2 (SH0-10) takes the define from whether `process` is loaded; tests/run/os_spawn_extern_own, os_spawn_export_own and os_spawn_in_string pin it. I checked the SH0-10 diff myself, as the lighter process allows;
  - **cmp.py against main beb41e6** (at e9e3d12): 0 newly refused, 0 IR differences; diagnostics differ in 12 programs, only in the library-list note; 3,003 programs, 17,844 builds; run output "differs" in 11 programs, all noise: 10 fail to link with both compilers (guide chapter 16's C examples without their C, tests/lsp/escape_fixes.kl; the texts differ in a temporary file's name), and tests/checked/paths.kl prints a number that varies from run to run;
  - **the full checks at e9e3d12:** release and debug 406 unit and 15,799 suite tests passed; the three kits exit 0;
  - **the delta board** (e9e3d12 against beb41e6): 13 programs, Linux 26/26 plain and 26/26 checked, native 7/7 (the round-1 head 1b54340 was clean too: 20/20, 20/20, 7/7);
  - **Kl limits found:** OPEN_ITEMS §1h, 15 items; none blocked SH0. `HashMap<str, V>` is impossible on main (E3′, LT2u's MINOR 2, LD606), so klk uses `StrMap`/`StrSet` and interned `i64` ids;
  - **follow-ups, SH0-f:** every later free function, struct or extern added to `hash`, `collections`, `process` or `ascii` changes its users' IR (§1h item 12, SELF_HOSTING_PLAN §8), to be decided at SH1; NIT 2's optional plan §8 note on run-output artefacts; the items left for SH1 and SH3 in §1h (`Command.current_dir`, an ordered map, `shift_remove`, set operations, `retain`/`drain`, stdin for `Command`).

- **SH1 merged 2026-12-08** (main fast-forwarded to sh1 37bf4e3, then this record): klk's front end (SELF_HOSTING_PLAN §4 SH1, §9 "SH1 as built"), under the lighter process (design, one review, build, one built review with its fix check, the oracle as the merge gate):
  - **klc:** a hidden `klc dump-ast [--tokens | --modules [--digest-builtin]]` (src/dump.rs: Rust's `{:?}` of tokens, AST and loader state, diagnostics in push order with every span, a digest of each file after blanking), and `modules::load` split into `load_files` + `merge` (behaviour-preserving). klc's sources are unchanged after SH1-1;
  - **klk/:** the lexer, parser, AST (plain-data nodes in arenas addressed by `i64` ids, interned symbols) and module loader up to `merge` (which goes to SH2), 10,263 lines of Kl in 12 files, no `unsafe`; built by klc in about 3 s; the oracle harness klk/tools/oracle.sh (`--coverage-exit` is the exit test);
  - **the design review** (~/.cache/kl-sh1-review/review.md): 0 BLOCKER, 1 MAJOR (73 of 159 parser message sites reached by no corpus file: a seeded mutation corpus and a message-site coverage report added), 7 MINOR, 6 NIT; build with the changes;
  - **the built review** (~/.cache/kl-sh1-built-review/review.md): 0 BLOCKER, 1 MAJOR (4 of 12 behaviour-changing klk mutations passed the gate: loader-form unit inputs, insertion and keyword mutants and the reviewer's probes added; all 12 now fail it), 3 MINOR (the site list missed texts passed through helpers; limit 21's numbers; a missing library directory was silent), 6 NIT (incl. `dstr` escaping as Rust's `{:?}`). Fix round 1 (SH1-8 to SH1-11); **the fix check:** 0 BLOCKER, 0 MAJOR, 0 MINOR, 2 NIT; verdict mergeable;
  - **the harness at 37bf4e3:** 34,810 comparisons (7,362 files, 153 edge files, 70 loader unit inputs, 14,281 seeded mutants, 3,050 programs), all equal except the one recorded difference (nest_pattern_25000.kl, limit 21); message sites: lexer 15/15, parser 186 reached and 18 listed unreachable with reasons, loader 8/8. klk built with `--checked --leak-check` is clean on the corpus;
  - **cmp.py against main 57c3c08** (at SH1-1): 3,026 programs, 17,982 builds, 0 newly refused, 0 IR differences, 0 diagnostics changes (the reviewer's own sample of 861 programs agrees); run output: the same 11 noise programs as SH0;
  - **the full checks at 583f318:** release and debug 406 unit and 15,800 suite tests passed; ir.sums unchanged; the three kits exit 0;
  - **the delta board** (583f318 against 57c3c08): 0 changed programs; native smoke 7/7;
  - **Kl limits:** OPEN_ITEMS §1h items 16–21 (16 a cost with a two-lifetime alternative; 20 a deliberate rule). Limit 21: klk handles about 2,800 nested pattern levels on Kl's 8 MB stack (about 22,700 on 64 MB; klc about 32,700) and dies with a bare SIGSEGV past them; the harness runs klk on 64 MB;
  - **for Graham:** a pattern depth guard (klc's `nested` limit of 512 applied to patterns, about one line in each compiler) would make limit 21 a clean error, but newly refuses patterns over 512 deep: a governing-rule exception, left for Graham before SH4;
  - **follow-ups, SH1-f:** NIT R1 (the known-difference exception matches the file name in any directory and excuses any kind of difference), NIT R2 (`use m` twice is caught by one hand-written edge file only); SH4 needs `include_str` or a pinned library path (limit 18) and the guard or a board-measured stack (limit 21); a change to lexer.rs, parser.rs, `load_files` or jlib.rs runs oracle.sh before it merges, or records the klk follow-up.
- **SH2a0 built 2026-12-09** (branch `sh2`; SELF_HOSTING_PLAN §4 SH2's scope note, §10 "SH2a0 as built"; design ~/.cache/kl-sh2-tmp/sh2-design.md, Revision 1): klc's oracles for klk's checker, hidden, landed alone (SELF_HOSTING_PLAN §6 decision 9): `Diag::site` (`#[track_caller]`), `klc dump-ast --merged` and `--sites`, `klc dump-hir [--sigs] [--digest-builtin]` (hooks A and B, per-item diagnostics, phase counts); and klk's `merge` (klk/merge.kl) with `klk dump-ast --merged`:
  - **cmp.py against main d2b4fe1:** 3,026 programs, 17,982 builds, 0 newly refused, 0 IR differences, 0 diagnostics changes; the language server's diagnostics and quick fixes unchanged on 238 tests/fail programs;
  - **the oracle:** tokens, ast, modules and merged all equal (40,331 comparisons; the recorded pattern-depth difference); merge's 15 message sites reached; the pending-tag script (design R2) lands with SH2a1; awaiting its built review.
- **SH2a1 built 2026-12-09** (branch `sh2`, on 998f276 (SH2a0-fix-3; main's merge commit cd0097a isn't in it, and the merge is clean); SELF_HOSTING_PLAN §11 "SH2a1 as built"): names' collection without the traits in klk (types, hir, ovf, attrs, cdata, cabi, device, names, regions, collect, dumphir; `klk dump-hir --sigs`), no klc change:
  - **decided by Claude, for Graham to review, with their costs:** (a) the oracle's `sigs` form compares item by item (klk/tools/sigs.py): instances one way (klk's among klc's) and no ids but the declared structs' and enums', so SH2a1 doesn't check klc's instance or function numbering (SH2a2's whole `--sigs` and SH2d's id tables do); (b) klk leaves pending, besides traits, `impl`s and derives, whatever a trait step answers: bounds and `where`s (their functions, or every method of a bounded `impl`), trait objects, projections and qualified paths, and whether a type with an `impl Drop` or `impl Iterator` owns; the cost as built: 13,749 of the programs' own 31,785 functions uncompared (43%; R2's tags allow 14,320), 6,789 of them only for a bound; (c) a pending function's later checks and the "no `main`" error wait with it: as built, 34 "no `main`" errors held back;
  - **Kl limits:** §1h items 26–31;
  - **the oracle as built:** 48,584 comparisons, all equal but the recorded pattern-depth difference (now in `sigs` too): tokens 7,540, ast 21,821, modules 5,502, merged 5,502, sigs 8,219 (the programs, the review probes, the edge files, every 8th mutant, the KLC_NO_I_LIBS/KLC_NO_J_LIBS slice); in `sigs`, 112,114 functions and 114,229 declared types compared, 3,335 diagnostics compared exactly over 5,578 inputs (1,803 with a diagnostic), 2,640 inputs as a subset (504 of klc's diagnostics excused); R2's tag check passes on every pending item; message sites as at SH2a0;
  - **the built review** (~/.cache/kl-sh2a1-built-review/review.md): 0 BLOCKER, 2 MAJOR, 4 MINOR, 6 NIT, mergeable after the fixes. **SH2a1-fix** (§11 "SH2a1-fix"): diagnostics compared per item (a klc diagnostic excused only inside a pending item's extent, or the held-back "no `main`"); the LT2u marks and F8 compared; `impl` labels and the bounds tag tightened; site coverage of names.rs, names/regions.rs and attrs.rs reported and gated, with edge files and listed reasons;
  - **layouts gated since SH2b1-5** (MAJOR 2; the sigs form compares klk's `layout` lines with `klc dump-hir --sigs --layouts`, 486,801 compared, 0 differ, and M3 fails the gate in 174 inputs; SELF_HOSTING_PLAN §11). Before that: klc's `--sigs` prints no sizes, alignments or offsets, so klk's layouts are checked only through what they refuse, and the review's mutant M3 (a record's alignment from its last field) passes; a layout corpus is in klk/tools/edge.py (`LAYOUT`) for SH2b2's hook A (klc's folded constants) or SH3a0's dump, whichever lands first;
  - **klk's known difference** (MINOR 4): klc's `size_align` wraps an array's size in u128 (`[2^60][2^60][2^60]u8` is 0 bytes, a soundness hole recorded for Graham), klk saturates and says "too large": huge.kl is in edge.KNOWN until klc is fixed;
  - **the oracle after the fixes** (`--coverage-exit`, exit 0): 48,745 comparisons, all equal but the recorded differences; in `sigs` 4,091 diagnostics compared exactly in 2,176 of 8,255 inputs, 513 excused in pending items (35 the held-back "no `main`"); 13,761 of the programs' own 31,883 functions pending; the sites of names.rs, names/regions.rs and attrs.rs all reached or listed; the review's mutants M1, M2, M4, M5, M6 and the sub1 case fail the gate, M3 waits for the layout path.
- **SH2a2 built 2026-12-09** (branch `sh2`, on SH2a1-fix 13fe991; SELF_HOSTING_PLAN §12 "SH2a2 as built"): names' trait steps and gtraits in klk (traits.kl; types.kl, names.kl, regions.kl, collect.kl), no klc change:
  - **left pending:** trait objects (`pending SH4b`) and non-literal array lengths (`pending const`); 361 of the programs' own 32,015 functions (351 SH4b, 10 `const`), 56 declared types (21 SH4b, 35 `const`), 212 globals (183 SH4b, 29 `const`), 3 traits and 1 `impl`;
  - **decided by Claude, for Graham to review:** names/traits.rs's check-side steps (`missing_methods`, `into_fixes`, `impl_rules`, `impl_method_wheres`, `own_wheres`, `local_param_copies`, `proj_stop_texts`, `normalized`) are SH2b2's (design §1 row 2, R7's "rows 1–2"; SH2b2's exit names the first three, SELF_HOSTING_PLAN §4 SH2), the rule-use obligations SH5's records; dyntrait.rs's `dispatch` is ported;
  - **Kl limits:** §1h items 32–33;
  - **the oracle** (`--coverage-exit`, exit 0, after SH2a2-fix-6): 48,939 comparisons, all equal but the recorded differences; `sigs` 8,304 inputs, 859,538 functions compared (361 of the programs' own 32,015 pending), 6,189 diagnostics compared exactly in 2,528 inputs, 62 excused inside pending items in 28 inputs; names/traits.rs 67 sites reached, 12 listed;
  - **the built review** (~/.cache/kl-sh2a2-review/review.md): 0 BLOCKER, 2 MAJOR (derived `impl`s, all key 0, were compared one per program; gtraits' and ops' built-in answers barely gated: mutants a6–a8, a18, a19), 5 MINOR, 6 NIT; fixes SH2a2-fix-1..6 (§12 "SH2a2-fix"); **the fix check:** 0 BLOCKER, 0 MAJOR, 2 MINOR (F1: NIT 4's deferral reason was false, now done, `bound-refs` compared whole; F2: a global's initializer closure could still tag it SH4b), 1 NIT (this row), mergeable; NIT 6 (klc takes an associated type's bound's default `Rhs = Self` as the trait's `Self`, a wrong refusal) goes to KF1, and traits.kl follows it when KF1 merges.
- **SH2b1 built 2026-12-09** (branch `sh2`, from main 8f5a13d, main ba6bfcb and 49c9607 merged in; SELF_HOSTING_PLAN §13 "SH2b1 as built"): FnChecker's core and C calls in klk (check.kl, uses.kl, dumphir.kl's hook-A printer; `klk dump-hir`), no klc change:
  - **left pending** (`fn ID "KEY" pending STEP`, the tag check requiring that step's tag): b2, c, d and SH4b constructs, the steps chosen where R7 doesn't say (decided by Claude, for Graham to review); klk's own source: 454 of its 1,854 functions checked and equal, 1,400 pending (b2 1,229, c 97, d 74);
  - **the tag check's loosening** (`source_tags`, for what klc's HIR shows only as `{error}`; decided by Claude, for Graham to review): 133 of the corpus's 362,525 pending functions pass by their source's tags alone (SH4b 27, b2 33, c 29, d 44), 4 in klk's own source;
  - **R7 corrected:** dyn_methods.rs is milestone E's `[dyn]T` methods, used by klk, so SH2's, not SH4b's (§4's scope note and SH4b);
  - **SH3a1's asks:** `types.K_*` pub, `RegAccess` as `(lo, width)`, call ids from 1 (0 none); hirio.kl fixed in the merge of 49c9607; a closure's type printed by its key, as klc's dump (found by the SH3a1 review; no gate could see it before d's step);
  - **Kl limits:** §1h items 34–37;
  - **the oracle** (`--coverage-exit`, all forms now including `hir`): 57,283 comparisons, then the ast and hir rerun clean; hir 408,178 functions compared, 1 differs (huge3.kl, KNOWN), 0 pending wrongly, 1,118 diagnostics exact; layouts gated in sigs (607,119 compared; mutant M3 fails it);
  - **after the merge:** `stages.py roundtrip --every 2` 7,323 dumps equal three ways; the SH3a1 fix check's cross-check (MINOR 6) 4,288 equal, 0 differ, xsigs the review's same 4 klc-name differences;
  - **held:** the KF1 follow-ups (empty KNOWN, "the bound is here", NIT 6), until KF1 is merged into sh2.

- **SH2a0 merged 2026-12-09** (main fast-forwarded to sh2 998f276, then this record): klc's oracles for klk's checker, and klk's merge (SELF_HOSTING_PLAN §4 SH2, §10 "SH2a0 as built"), under the lighter process:
  - **klc (hidden, no behaviour change):** `Diag::site` via `#[track_caller]` (in no `==`, hash, sort, dedup, render or language-server output); `klc dump-ast --merged [--digest-builtin] [--sites]`; `klc dump-hir [--sigs] [--digest-builtin] [--target] [--mmio] [--lib] [--test]` (src/dump_hir.rs) at hook A (before `callonly::analyse`) and hook B (before `hoist_lends`): types by structure, tables in id order, R1's answers (LT2u marks, `j_lazy`/promoted `order_key`, regions in full with `sources`/`all_static`/`any_obj`, `Admitted` in full, at B `lt2x`, `f8_fns`, `f8_fn`), phase counts, a diagnostics range for every item kind, sites. The hooks are inert unless dumping;
  - **klk/:** merge.kl (modules.rs's `merge`, `use m.{a}`, clashes, `check_ref`, the Rewriter), `suggest` in diag.kl; `klk dump-ast --merged`; the harness's `merged` form and merge site coverage (15/15) from klc's `--sites`;
  - **the built review** (~/.cache/kl-sh2a0-built-review/review.md): 0 BLOCKER, 1 MAJOR (dump-hir left out the type effects and answers R1 moves into SH2), 1 MINOR (per-item ranges missed `let`/extern globals, handlers and item-level passes), 9 NIT (incl. a surviving merge.kl mutant, killed by edge files mod_pub12/13). Fixes SH2a0-fix-1..3 (4dfdc38, b6bd620, 998f276); **the fix check:** 0/0/0, 2 optional NITs (A: the marks are read through accessors, not destructured; B: hook B repeats `Admitted::lt2x`'s formula); verdict mergeable;
  - **cmp.py against main d2b4fe1** (at 998f276): 3,026 programs, 17,982 builds, 0 newly refused, 0 IR differences, 0 diagnostics changes (the reviewer's own samples of 605 programs, twice, agree); run output: the same 11 noise programs; klc speed unchanged; language-server replies identical on 238 tests/fail programs;
  - **the full checks at 998f276:** release and debug 406 unit and 15,801 suite tests passed; ir.sums unchanged; kits exit 0;
  - **the harness:** 40,365 comparisons (tokens, ast, modules, merged), all equal except nest_pattern_25000 (limit 21); dump-hir deterministic over 370 programs × 5 runs;
  - **the delta board** (2c12ab3 and again at the fix head): 0 changed programs; native smoke 7/7;
  - **follow-ups, SH2a0-f:** NITs A and B; klk reads runtime/klrt.c from disk for `cabi.reserved` (klc embeds it; SH4 with limit 18); klk's diagnostics keep no quick fixes (the dump doesn't print them).

- **SH2a1 merged 2026-12-09** (main merged sh2a1-fix 13fe991, then this record): klk's types, HIR, names, regions a1 and collect, with `klk dump-hir --sigs` (SELF_HOSTING_PLAN §4 SH2, §11 "SH2a1 as built" and "SH2a1-fix"), under the lighter process. klk/ and records only: klc, lib, runtime and tests unchanged, so cmp, the suites and the board are not in play;
  - **klk/:** tags.py (R2), types.kl (types.rs less LlLayouts), hir.kl (hir.rs whole: arenas, interned PlanId, both walkers, FnRegions and the regions-reading Program methods, `shown_msg`, `Program.regs`), ovf.kl, attrs.kl, cdata.kl, cabi.kl (checker half), device.kl, names.kl, regions.kl, collect.kl, dumphir.kl; the harness's `sigs` form (sigs.py) with R2's tag check, per-item diagnostic excusal, marks and F8 compared, site coverage for names.rs, names/regions.rs and attrs.rs;
  - **the built review** (~/.cache/kl-sh2a1-built-review/review.md): 0 BLOCKER, 2 MAJOR (subset diagnostics could hide a missed SH2a1 diagnostic: excusal is now per pending item; layouts are not gated: recorded, a LAYOUT edge corpus added, SH3a0's `--layouts` or SH2b2's hook A will gate them), 4 MINOR, 6 NIT; fixes SH2a1-fix-1..3; **the fix check:** 0 BLOCKER, 0 MAJOR, 1 MINOR (5: a note or a derive extent inside a pending item can excuse a diagnostic of a non-pending item; hides nothing on the corpus), 4 NIT; verdict mergeable. Mutants M1, M2, M4–M8 and sub1 fail the gate; M3 (alignment) waits for the layout path;
  - **the harness at 13fe991:** 48,750 comparisons, all equal except the KNOWN entries (nest_pattern_25000; huge, huge2, huge3, which KF1 turns into equal comparisons); 13,761 of 31,886 own functions pending (SH2a2 brings it to 360);
  - **decisions for Graham** (§11): per-item comparison keyed by name, ids ignored; pending widened to bounds, `where`s, trait objects, projections, qualified paths and Drop/Iterator questions until the trait step; a pending function's own checks wait with it;
  - **follow-ups, SH2a1-f:** MINOR 5 and NITs 7–10 of the fix check (to the SH2 builder with SH2a2); kill M3 when layouts are gated (done in SH2b1-5).

- **SH2a2 merged 2026-12-09** (main fast-forwarded to sh2 7959e56, then this record): klk's trait step (traits.kl, gtraits and ops in types.kl, Names' trait methods; SELF_HOSTING_PLAN §12 "SH2a2 as built"), under the lighter process. klk/ and records only: klc, lib, runtime and tests unchanged;
  - **the built review** (~/.cache/kl-sh2a2-review/review.md): 0 BLOCKER, 2 MAJOR (only the last derived impl per program was compared; the gtraits/ops answers were barely reached: edge files sig_answers_* now ask 42 built-in bounds of 35 kinds of type), 5 MINOR, 6 NIT (NIT 6, a klc wrong refusal of an associated type's `ops.Add` bound, went to KF1); fixes SH2a2-fix-1..6; **the fix check:** 0 BLOCKER, 0 MAJOR, 2 MINOR (F1 bound-refs compared in full; F2 a global's tag reads only its type), 1 NIT, all fixed in fix-6, checked by me; verdict mergeable. All 27 review mutants that aren't equivalent fail the gate on the repo's corpus alone, except M3 (layouts, waiting for SH3a0's `--layouts`);
  - **the harness at 7959e56:** 48,939 comparisons, all equal except KNOWN (nest_pattern_25000, huge*; KF1 clears them); sigs: 859,538 functions and 116,898 types compared; 361 own functions and 56 types pending (SH4b and `const`); 6,189 diagnostics compared, 62 excused inside pending items; with nothing pending, impls and instances are compared line by line in klc's order;
  - **decision for Graham** (§12): where something is pending, klk's instances need only be among klc's;
  - **follow-ups:** the `layout` lines when sh3 merges; KF1's follow-ups in klk (empty KNOWN, "the bound is here", NIT 6).

- **SH3a0 merged 2026-12-09** (main merged sh3 b974813, then this record): klc's raw dumps for SH3 (SELF_HOSTING_PLAN §20 "SH3a0 as built"; SH3's plan sections number from 20), under the lighter process:
  - **klc (hidden, no behaviour change):** `klc dump-hir --raw --at B|C|D` prints the whole Program (tables, marks, interning, layouts, every function in full with its drop plans, Program fields, maps sorted; SH5's records named as left out) at hook B, hook C (after `drops::apply`) and hook D (what `lower::lower` is given), with the diagnostics count at each hook; a hidden recorder in borrow.rs's `Builder::build` prints each function's inputs (gate, active, dynamic, dyn_exprs, nonstatic, r9, f8_fn); `klc dump-hir --layouts` prints klc's own layouts (size, align, offsets, bits, payloads) for every struct and enum and, at B, the instances; `Structs::tables`/`Enums::tables` and `Admitted::lt2x_now` (the SH2a0 fix check's NITs A and B). klk/tools/stages.py: sweep, f8r9, ir (R3 rules, header compared);
  - **R1-c:** klk has 0 `f8_fn` functions and 0 R9 functions on every configuration, so neither F8 nor R9 moves forward from SH5;
  - **the built review** (~/.cache/kl-sh3a0-review/review.md): 0 BLOCKER, 0 MAJOR, 1 MINOR (no diagnostics count at hooks C and D), 5 NIT; all fixed in SH3a0-fix b974813, which I checked (the hooks stay inert unless dumping); verdict mergeable;
  - **cmp.py against main cd0097a** (at b974813): 3,026 programs, 17,982 builds, 0 newly refused, 0 IR differences, 0 diagnostics changes (the reviewer's own sample agrees); klc speed unchanged;
  - **the full checks at b974813:** release and debug 406 unit and 15,801 suite tests passed (debug on the third run: the known slow test, see KF1's record); kits build; raw dumps deterministic over 18,033 dumps run twice, debug klc without panics;
  - **the delta board** (b974813 against 8f5a13d): 0 changed programs; native smoke 7/7;
  - **follow-ups:** SH2 gates klk's layouts with `--layouts` (kills the SH2a1 review's mutant M3; done in SH2b1-5); SH3's mono port needs KF1's `parts_too_large`.

- **SH3a1 merged 2026-12-09** (main fast-forwarded to sh3 12ca141, then this record): klk/hirio.kl, the reader and printer of klc's raw dumps (SELF_HOSTING_PLAN §21 "SH3a1 as built"), `klk dump-hir --raw --from-dump X [--scramble SEED] [--src-dir D] [--libdir D]`, the `klk stage drops|mono|lower` skeleton, `stages.py roundtrip`, klk/tools/stage-edge/. klk/ and records only: klc, lib, runtime and tests unchanged;
  - **the built review** (~/.cache/kl-sh3a1-review/review.md): 0 BLOCKER, 0 MAJOR, 6 MINOR, 5 NIT. The reviewer printed hirio's reading of klc's B dumps with SH2's own printer: equal to klc's dumps on 4,285 program×targets. Fixes 3514f58, 8f794ef, 12ca141: Program.texts loaded and checked by length and fnv; every interned unit, map, set and klk-only arena placed in seeded order (an unsorted-printer mutant now fails under seeds 1 and 2); one method per payload kind (11,250-term expressions read on 8 MB); stage-edge inputs; **the fix check:** 0 BLOCKER, 0 MAJOR, 1 MINOR (`Type.Erased` can be stored, via `TraitDef.view_targets`: the plan's claim corrected later, a probe added), 1 NIT; verdict approve;
  - **round trip:** 18,042 dumps (6,014 program×targets, guide included) at B, C and D, byte-equal unscrambled and under seeds 1 and 2, source files read and checked;
  - **deferred to SH2b1's merge:** MINOR 1 (hirio's RegAccess use follows sh2's `(lo, width)`: lo = klc's .0, width = .1), MINOR 6 (the dumphir cross-check as a gate; run once at that merge and recorded here), NITs 1, 2, 4 (types.K_*, lt2x_now into hir.kl, one printer or two);
  - **follow-ups, SH3a1-f:** the `Type.Erased` probe in stage-edge and §21's text; the plans digest under seeds (diagnostic only).

### For a later klc fix stream: found by the self-hosting work

Graham's rule (2026-12-09): a klc crash or blow-up goes to a klc fix stream, not to klk.
(Since h2 the klc is klk: an item below that only the Rust klc had is closed; one klk shares is
klk's.)

- *(Fixed in KF2, main 22c80ac: "Fixed during self-hosting (KF2)" below.)* klc's stack overflows
  on deep left spines and unguarded nestings (deep30000.kl, cm12000.kl, m12000.kl: the SH2b1 built
  review's MINOR 6, the SH3d1 review's MINOR 3). The oracle's KNOWN keeps only cm12000.kl's and
  cm8000.kl's ast form: klk's `dump-ast` printer recurses once per call of a method chain and
  overflows its 64 MB stack; klk parses and checks them (the hir form is equal).
- *(Fixed in KF3, branch kf3: "Fixed during self-hosting (KF3)" below.)* **klc's check is exponential in a generic instance nested in a signature** (found at SH2b1's
  follow-ups, porting KF2-1's memo): `struct W<T> { a: T, b: T }` and `fn f(x: W<W<...<*const
  i64>...>>)` nested n deep: `klc dump-hir --sigs` takes 0.01 s, but the full check (hook A) 0.04 s
  at n = 16, 0.14 s at 18, 0.56 s at 20 and 11.2 s at 24 (x2 per level; release klc 22c80ac).
  perf: types.rs `view_writes` (with its VW stack's `Type` comparisons), the same double walk
  KF2-1 removed from `view_targets`; the same memo would fix it. klk prints the same HIR in
  0.01 s (its types are interned ids, compared in O(1); klk/types.kl's `view_writes` has the same
  shape, so it takes the memo with klc's). Probe ~/.cache/kl-sh2-tmp/probes/klc_slow_w2_24.kl. Not fixed; for Graham (a KF3,
  perhaps). The oracle's edge file vt_nested_w18.kl stays at 18 levels.
- **A generic `unsafe fn` given type arguments as a value gets klc's catch-all message** (the SH2c2a
  built review's NIT 1): `u.<i64>` of `unsafe fn u<T>(..)` makes check/generic.rs's
  `type_args_value` return an error expression with the comment "called, not a value (reported
  there)", but nothing reports it, so the function ends with "klc can't work out a type here, in
  `take_value`: an associated type nested deeper than klc follows them". The non-generic `let f =
  v;` gets the right one ("`v` is an `unsafe fn`: it can only be called ..."). The fix is klc's: report
  it there as `assoc_value` does. klk copies klc (probe ~/.cache/kl-sh2c2a-review/probes/
  sh2c2a_unsafe_value.kl, equal). Not fixed; for a KF stream.
- **A closure's "can't infer the type of `x`" is lost after an earlier function's error** (the
  SH2d1 built review's NIT 1): closures.rs `closure` leaves a parameter's type `{error}` without
  a message when there is "an error in the statement already", testing the program's diagnostic
  count against `stmt_errs`, but `stmt_errs` is reset to 0 per function, not set to the count at
  the function's start; in a function's tail (`fn tail() -> i64 { (|x| x)(1) }`) the message is
  given alone but not when an earlier function has an error. The program is refused either way.
  klk copies it (equal); probe ~/.cache/kl-sh2d1-review/probes/sh2d1_tail_quirk.kl. Fix:
  `stmt_errs` set to the count at the function's start. Not fixed; for a KF stream.
- **klc panics in loans.rs on a view struct stored through a `*raw *const L`** (found by SH5a0's
  corpus cache, 2026-12-14): kl-vb-built-review/verify2/p/r/r5.kl (`struct L<'a> { src: str, .. }`,
  `*G = &lx` in `unsafe` with `G: *raw *const L`, then `(**G).src` read in `main`) makes klc
  (main 4051083 and sh5a0) panic at src/loans.rs:679, "index out of bounds: the len is 0 but the
  index is 0", in `Loans::run`'s LT1+ T6 rewrite (`self.loans[l]` for a found error's loan;
  `check_one_in` → `Loans::run`). The VB built review's verify2 saw this probe refused ("klc can't
  tell what this `L` holds"), so the panic came later. Probe
  ~/.cache/kl-sh5-corpus/probes/4a0704bab1337737/r5.kl. **Fixed by KF5** (main 132c2a1; below).
- **klc's "give them" help names `Self` among a trait method's type arguments after a nested
  method call** (found by SH5a0's verdict form; sh5a0-fix): traits.rs sets `method_own` for the
  call's `generic_args` and clears it after, but the arguments are checked inside, so a method
  call in an argument (`(0..3).map(|x| (0..x).rev().collect())`) clears it for the outer call:
  generic.rs `settle` then lists `<Self, B, F>` and three `TYPE`s for `Iterator.map`, where the
  call takes `.<B, F>` (as it says without the nested call). Fix: save and restore `method_own`
  around the nested call (a stack). klk keeps the right text; klk/tools/sh5-known.txt lists the
  difference. Probe ~/.cache/kl-sh5-corpus/probes/f1ff5bc792254d0b/z50.kl. **Fixed by KF10**
  (SELF_HOSTING_PLAN §69, branch `kf10`): `generic_args` and `infer` take `method_own` as they
  take `admit_next`, so only the call's own `settle` sees it (which also fixes a plain generic
  call nested in a trait method's arguments, whose help lost its first parameters: `gb` "took
  `<>`"); klk passes it as a parameter and said this already. sh5-known.txt is empty;
  tests/fail/kf10_z50_give_them.kl.
- **A struct holding itself, reached through an enum's tuple payload, overflowed the stack in both
  compilers** (found by KF9's random struct graphs, 2026-12-16): `enum E3 { V1((S3, *E3)) }` and
  `struct S3 { f0: S3 }` made klc's names collection (`no_view_in` → types.rs `owning_view_value` →
  `owns`) recurse on S3 for ever before the containment check cuts it (`owns`' memo is filled only
  after its walk), and klk segfaulted alike. **Fixed by KF9b** (SELF_HOSTING_PLAN §63.7): `owns`
  marks the struct or enum it is working out and counts one met again as owning nothing, in both;
  tests/fail/kf9b_owns_cycle_tuple.kl, kf9b_owns_cycle_array.kl.
- **`x.into()` refused under a function's own `where C: From<T>`** (the KF13 review's MAJOR 1):
  klc's `bound_args` index never lowered its count of assumptions when a function's own were
  taken away, so a later function's were never read. **Fixed by KF14** (SELF_HOSTING_PLAN §78) in
  both compilers; tests/run/kf14_*.kl, tests/fail/kf14_into_assumption_out_of_scope.kl.
- **KF candidate: a method's `where` on its `impl`'s own parameter is the whole `impl`'s** (found by
  the KF13 review, older than KF13, the same in klc and klk; SELF_HOSTING_PLAN §78.4).
  `impl<T> S<T> { fn a(self) -> i64 { 1 } fn m<U>(self, u: U) -> T where T: From<U> { u.into() } }`:
  names/traits.rs `where_pred` puts a `where` on a shared plain parameter on the parameter itself
  (`bound_param`, `written_insts`), as an `impl`'s own bound, where only one on a shared
  *projection* or on a type holding a shared parameter is kept the method's (`local_bounds`,
  `local_assumptions`, milestone I-b). Both sides show: a call of the sibling `a` with `T = C` is
  refused ("`C` isn't `From<U>`, which `S.a` needs of `T`"; Rust accepts it), and a sibling's body
  may use the bound (`fn a(self) -> T where T: Copy`, then `fn b(self) -> T { let y = self.x; let
  z = self.x; y }` is accepted; Rust refuses `b`). Probes ~/.cache/kl-kf14/probes/
  x1_sibling_bound_leak.kl, x2_sibling_body.kl. Not small: the fix makes such a `where` local
  (in force in the method's body, asked at its own calls only) through the I-b machinery, whose
  parameter copies (`local_param_copies`) are made for projections, not for the `impl`'s
  parameters themselves, and it refuses sibling bodies that lean on the bound today. For a KF
  stream, in both compilers.
- **Fixed (SH6s-3's review fix-ups, SELF_HOSTING_PLAN §79.6): klk missed klc's cast error
  inside a struct field's array length** (found by SH6s-3, §79.3; a klk difference, not klc's):
  `let K: i64 = 2; struct S { a: [([0u8; K + 1] as [K + 1]u8).len]u8 }` got klc's "cannot cast
  [3]i64 to [3]u8" and "invalid digit for a base 10 literal" (2 errors), klk's second only.
  names.kl's `array_len` met the cast's type in a length its `len_hook` checker didn't give. This
  entry said the difference was "the same before and after SH6s-3"; that held for this exact
  shape only. Before SH6s-3 klk pended `Const` there whenever the error didn't stop it first (exit
  3: `let A: [K + 1]u8 = ..; struct S { a: [(A as [K + 1]u8).len]u8 }`); after, the length was
  silently `{error}`, so `klk check` accepted such programs and `klk build` ended in the
  lowering's internal error (the review's n7, a1). The review's BLOCKER 1, path A, was the same
  cause. Fixed: `len_hook`'s checker works such a length out itself (check.kl `give_lens`), as
  klc nests a FnChecker; klk now gives klc's errors (tests/fail/sh6s3_len_const_cast.kl).

### Fixed during self-hosting (KF1)

klc bugs found by the self-hosting work, fixed in klc on branch `kf1` (Graham, 2026-12-09: "Fix very
large nested array type error and any other errors in KLc that you find in this work"), each with a
regression test. Programs a fix newly refuses are the ones it is meant to (listed in the KF1 report).

- **An array's size wrapped past 2^128** (SH2a1's built review, MINOR 4): types.rs `size_align`
  multiplied the element size (saturated at 2^100) by the length in `u128` without saturating, so
  `[2^60][2^60][2^60]u8` had size 0 and was accepted (as a struct field, `alloc`, `size_of`, an enum
  payload, a tuple, a generic instance or a parameter); safe code writing into one segfaulted, and a
  debug klc panicked. It saturates now, and every such type is "too large" (1 TiB, `MAX_SIZE`), as
  `[2^60][2^60]u8` already was. tests/fail/size_wrap.kl. klk's types.kl (branch sh2) already
  saturates (`wide.mul_cap`): its recorded difference on probes/huge.kl goes.
- **Patterns had no depth limit** (§1h item 21; SH1's design review MINOR 4, its built review
  MINOR 2): every other nesting stops at 512 levels (parser.rs `nested`), but a pattern ~33,000 deep
  overflowed klc's 64 MB stack (SIGABRT), and klk died with a bare SIGSEGV at ~2,800 levels on 8 MB.
  `pattern` is now one `nested` level in parser.rs and klk/parser.kl alike (the closure parameter's
  own `nested` goes, so a closure counts as before): a pattern past the shared 512 is "nested too
  deeply". It newly refuses patterns that, with the expressions around them, nest more than 512 deep.
  tests/fail/nest_pattern_deep.kl, and three pattern cases and a 500-deep pattern in the suite's
  `deep_nesting`. The oracle's known difference nest_pattern_25000 (edge.KNOWN) is now an equal
  comparison.
- **A non-ASCII character after `\` was lexed by its first byte** (SH1's design review, MINOR 6):
  lexer.rs `escape` printed that byte as Latin-1 (`"\é"`: "unknown escape `\Ã`") and left the
  position inside the character, so `'\é'` also got "a character literal holds one byte" and an
  unterminated `'\é` "unexpected character `?`" (a 1-byte span). The escape is now the whole
  character: "unknown escape `\é`" alone. klk/lexer.kl follows (its `latin1` helper goes).
  tests/fail/lexer_escape_utf8.kl.
- **`==`'s byte count overflowed too** (KF1's built review, MINOR 1): lower.rs `memcmp_size` multiplied an
  array's element bytes by its length unchecked, so `==` on `[]H` or `*a == *b` with H =
  `[2^60][2^60][2^60]u8` behind a pointer panicked a debug klc (release wrapped, for values that can't
  exist). The product is checked and kept within 1 TiB, else the arrays compare element by element.
  tests/run/size_eq_huge.kl (moved to tests/fail by the next fix, which refuses such types).
- **A type over 1 TiB behind a pointer reached clang** (KF1's built review, MINOR 2): only values were
  checked against `MAX_SIZE`, so `*Option<H>` printed a payload size past LLVM's range ("expected number
  in address space"; newly so after the size-wrap fix, which made H 2^100 bytes instead of 0), and with
  `-g` any pointee of 2^61 bytes or more failed in debug info ("value for 'size' too large", on main
  too). One rule now, check.rs `parts_too_large`, after the instances: every type klc lays out (in a
  declaration, a global, a signature, a local or an expression, of its own types and every instance),
  with what it points at or holds, is at most 1 TiB, else "type T is too large" (what klc never lowers, an associated type's value
  nothing uses or a closure a generic instance never calls, isn't looked at). Chosen over clamping the
  two printers because it covers every path that lays a type out, present and future, with klc's own
  message. It newly refuses programs that name a type over 1 TiB only behind a pointer, a slice, a
  `[dyn]`, a function type or a `[0]` array (cmp: none in main's tree). tests/fail/size_behind_ptr.kl
  (with `-g`). klk: SH3 (mono's port) adds the same pass.
- **A large `[v; n]` global ran klc out of memory** (found by KF1's built review; on main too): lower.rs
  wrote the constant as `n` separate strings, then joined them, about 5x the IR text, so `var G:
  [2^28]i64 = [1; 2^28]` needed 9.8 GB and aborted under a 4 GB limit. It is written in one string now,
  the same IR text: `[1; 2^24]` of `u8` 1.1 GB → 210 MB, `[1; 2^28]` of `i64` 9.8 GB → 3.7 GB (12.2 s →
  4.4 s). Suite job "globals: a large [v; n] global is built in little memory". **The rest is open, and
  inherent:** a very large initialised global needs memory about the size of its IR text (2^28 `i64`s
  are ~2 GB of text, and the object file has 2 GiB of data whatever the IR says). If it is ever needed,
  a compact form: above a threshold, a scalar repeat as a packed struct of power-of-2 vector splats,
  `<{ <2^a x T> splat (T v), ... }>` (exact layout, no padding), which changes those programs' IR.
- **The lexer was quadratic on unknown escapes** (KF1's built review, NIT 1): the escape fix, and the two
  older sites for an unexpected character and a non-ASCII character literal, decoded the rest of the
  file to read one character. lexer.rs `char_at` reads at most 4 bytes (20,000 `\q` in 2.5 MB: 1.57 s →
  main's 0.04 s). klk's `char_at` already read one character. Suite job "lexer: many unknown escapes".
- **"Nested too deeply" names patterns** (KF1's built review, NIT 2), in klc and klk: "more than 512
  levels of expressions, blocks, types, patterns or `else if`s".
- **"the bound is here" pointed at the wrong place** (§1h item 5's note; KF1's built review, MINOR 3):
  at the parameter's declaration (`K: Eq`, `<T>`) even when the unmet bound was written elsewhere, in a
  `where` or later in the `<...>`. names.rs `Globals::bound_spans` keeps each written bound's span, by
  (parameter, trait): the bound in the `<...>` (`Copy` of `T: Eq + Copy`) or in a `where`
  (`Copy` of a method's `where K: Copy` that binds its `impl`; the bound, not the whole predicate,
  since KF1-18); the note points there (generic.rs
  `bound_at`), else at the declaration as before. tests/fail/bound_note_span.kl; the note in
  traits_review_b_impl_bound.kl moves from `T: Shape` to `Shape`. klk: names.kl and traits.kl record the
  same spans (`bound_spans`, KF1-19, after main's SH2 merged into kf1); the note itself comes with the
  checker's port.
- **An associated type's bound took a default `Self` for the trait's `Self`** (SH2a2's built review,
  NIT 6; on main too): `trait Tr { type U: ops.Add; }` with `type U = i64` was refused ("isn't
  `ops.Add<S>`"), and `u + u` on a `T.U` couldn't be written; rustc accepts the twin. A trait's default
  `Self` (`Rhs` of `ops.Add`) in an associated type's bound is now the associated type, as in Rust; a
  `Self` written in the bound (`type U: ops.Add<Self>`) is still the trait's `Self`. names/traits.rs:
  `resolve_bound_for`, a placeholder parameter `Self.U` (the projection, kept only when a bound uses
  it), replaced by the projection parameter (`make_projs`) and by the `impl`'s value (`assoc_self`).
  It newly accepts such programs, and (KF1's fix check, MINOR A) newly refuses one class, as rustc
  does: generic code that used a projection's defaulted operator trait with the owner type on the right
  (`fn f<T: Tr + Copy>(u: T.U, t: T) -> T.U.Output { u + t }` with `type U: ops.Add` printed 7 on main;
  now "mismatched types for `+`: T.U and T"; none in main's tree).
  tests/run/assoc_bound_default_self.kl, tests/fail/ the same name and assoc_bound_default_owner.kl.
  klk follows (KF1-19): names.kl `resolve_bound_for`, `assoc_self`, `make_projs`; traits.kl's
  placeholder and impl check; the sigs dumps of the NIT 6 programs and the fix check's s* probes are
  equal in klc and klk (the dump shows the placeholder in the bound).
- **Known, not changed** (KF1's built review, NIT 3): a too-deep tuple pattern in a `match` arm gives a
  follow-on "expected a pattern", as `sync_arm` stops at the first depth-0 comma among the remaining
  closers. main does the same for a too-deep tuple expression in an arm; klc and klk agree.
- **The debug suite's `fail/lt2w_fr1_g07_deep_ro_filters.kl` was killed at its 30 s limit** (KF1): a
  debug klc took 17.5 s at load 2, 26 s at load 11 and over 30 s at load 28. Not load alone: klc's time
  doubles per `.filter` of the chain, and the test is 18 deep, mono's limit (§2, "klc's time is
  exponential in a `.filter` chain's depth"). tests/suite.rs gives a debug klc 90 s for a tests/fail
  program (release keeps 30 s).
- **Surveyed, not changed** (~/.cache/kl-kf-tmp/survey.md): §1h's other items are deliberate rules or
  missing features: an optional let-chain help (item 25). SH0's built review MINOR 3 (a program's own
  `hash.kl` with `collections`) fails closed only where names clash: README now says so.

- **KF1 merged 2026-12-09** (main merged kf1 26d58d1; details under §1h "Fixed during self-hosting (KF1)"): klc bugs found by the self-hosting work, fixed under Graham's decision of 2026-12-09 ("fix … any other errors in KLc that you find in this work. That is more important than the rule about all old programs must compile"):
  - **fixes:** size_align's u128 wrap (huge types now hit the 1 TiB "too large" rule); `parts_too_large`, every type klc lays out at most 1 TiB, also behind pointers; memcmp_size's debug overflow; patterns count in the nesting limit (limit 21 fixed, klk follows); unknown non-ASCII escapes; "the bound is here" points at the unmet bound; an associated type's `ops.Add` bound takes the associated type as `Rhs` (as Rust); the lexer linear on bad escapes; large `[v; n]` globals in a fraction of the memory with identical IR; the nesting message names patterns; debug-built suite fail tests get 90 s;
  - **the built review and fix check** (~/.cache/kl-kf1-review/review.md): round 1 0 BLOCKER, 0 MAJOR, 3 MINOR, 4 NIT; fix check 0, 0, 2 MINOR, 3 NIT, all fixed; verdict mergeable; I checked KF1-15..19;
  - **cmp.py against main** (cmp4): main's tree 0 newly refused, 0 IR differences, 20 diagnostics changed (only the bound note's column and caret); the newly refused and newly accepted programs are all the fixes' own tests and probes; the classes newly refused are listed in the KF1 section;
  - **the full checks at 26d58d1:** release and debug 406 unit and 15,822 suite tests passed; ir.sums unchanged; kits exit 0; oracle.sh --coverage-exit 0 with KNOWN empty; after the merge, hirio's round trip on a tenth of the corpus 1,470 dumps equal;
  - **the delta board** (26d58d1 against ba6bfcb): assoc_bound_default_self 2/2 plain, 2/2 checked; native 7/7;
  - **open:** the `.filter` chain's exponential compile time (§2), a candidate KF2; SH3c's mono port mirrors `parts_too_large`.

- **SH3d1 merged 2026-12-10** (main merged sh3 7f2a182; SELF_HOSTING_PLAN §22): klk's lowering core, klk/lower.kl (lower.rs's core, float.rs, cdata.rs's constants), `klk stage lower --from-dump`, the R3 IR oracle `stages.py lower`/`ir` with one shared `check_ir`:
  - **the built review and fix check** (~/.cache/kl-sh3d1-review/review.md): round 1 0 BLOCKER, 1 MAJOR (the gate checked only klk ⊆ klc), 4 MINOR, 3 NIT; fix check: all fixed, open MINOR A (a missing global nothing refers to passes the gate; fix before SH3d2 relies on it) and a NIT (a method chain of 8,000 still overflows klk's stack; §22 says 6,000); verdict mergeable;
  - **the gate at 7f2a182** (reviewer's full rerun, unscrambled and seeds 1, 2): 4,166 program×targets compared, 0 differ, 1,008 byte-identical (required where nothing is pending), helper numbers klc's own in 4,139 and one to one in 27; 143,060 functions lowered, 2,563 pending (d2-ffi and SH4b reasons, each one of the function's tags); all 15 review mutants fail; klk lowering its own dump: 0 differences;
  - **after the merge, with main's klc (KF1)**: `lower --every 5 --seeds 1,2` 678 compared, 0 differ; hirio's round trip `--every 10` 1,470 dumps equal; the one klc failure is tests/fail/lib_baremetal.kl, refused as it should be;
  - **a klk bug the stricter gate found**: print helpers keyed by type, not print.rs's `print_key` (fixed);
  - **open:** MINOR A and the chain bound (SH3d2's first commit); klc's nesting guard missing `match` bodies and postfix chains is in KF2.

- **SH2b1 merged 2026-12-10** (main merged sh2b1-fix 927ed79: c02b862, main 1bdd93a merged in, the fixes; SELF_HOSTING_PLAN §13): klk's checker core and calls, the oracle's `hir` form (klk's hook-A HIR for every function it checks, compared whole with klc's), pending per construct across b2, c, d and SH4b with each pending function's step checked against klc's tags:
  - **the built review and fix check** (~/.cache/kl-sh2b1-review/review.md): round 1 0 BLOCKER, 2 MAJOR (sites of b1's own refusals tagged as later steps; a plain enum's associated function pended c), 6 MINOR, 4 NIT; fix check: all fixed, 19 of 20 mutants fail (Q, a `[dyn]str` refusal pended c, fails only on a probe: an edge file is SH2b2's), verdict approve;
  - **the gate at 927ed79** (reviewer's run, all forms, --coverage-exit): 57,724 comparisons; hir 417,557 functions compared, 0 differ, 467,141 of 467,499 pending with their own step's tag; klk's own source 614 functions checked, 1,634 pending, 0 on source tags alone;
  - **after the merge, with main's klc** (sigs and hir, no mutants): sigs 6,703 inputs equal; hir 6,696 of 6,703 equal, 330,368 functions compared, 0 differ — the 7 are klc timing out under load on the SH3d1 review's deep probes (~/.cache/kl-sh3d1-review/probes, m/nm 5,000–8,000), the transient the fix check saw; `stages.py lower --every 5 --seeds 1,2` 678 compared, 0 differ; round trip `--every 10` 1,470 equal;
  - **decided by Claude, for Graham:** "has no method" stays c (klc builds it from trait information); R6's frame budget relaxed to "512 levels on 8 MB", which leans on KF2 for flat chains;
  - **open:** the edge file for mutant Q; cm8000 ast (klk's stack) a KNOWN entry; the deep probes need a longer klc timeout in the hir form; SH2b2 resumes on sh2 (~/.cache/kl-sh2-tmp/sh2b2-notes.md).

### Fixed during self-hosting (KF2)

klc crashes and blow-ups found by the self-hosting work, fixed on branch `kf2` under Graham's
decision of 2026-12-09 (as KF1), each with a regression test.

- **An iterator adapter chain's compile time doubled per adapter** (§2 below; KF1's fix check):
  types.rs `view_targets_in`, for a generic instance, asks `view_like` of each type argument (which
  walks that argument's view targets) and then walks its fields, which hold the same argument, so
  `Filter<Filter<...>, F>` was walked 2^depth times. `view_targets` now keeps each type's answer for
  the rest of its outermost call (VT_MEMO), only where no view struct is on VT_STACK (the answer is
  then the type's own), dropped when that call returns. The same answers (cmp: 0 IR, 0 diagnostics
  changes). 17 filters 1.1 s → 0.04 s (debug 12.5 s → 0.2 s), 10 `enumerate().map(..)`s 18 s →
  0.05 s, 12 of them 290 s → 0.05 s. Suite job "types: deep iterator adapter chains compile
  quickly" (one program of 17 filters, 10 enumerate/map, 10 filter/map, 8 zip/map: main 40 s,
  KF2 0.1 s, 0.5 s debug; limit 20 s). klk: klk/types.kl `view_targets_in`/`view_inst_any` has the
  same double walk (for the SH builders: the same memo).
- **A block-like `match` arm body wasn't a nesting level** (the SH3d1 review's MINOR 3): parser.rs
  `match_arm` parsed it outside `nested`, so `match`es in arm bodies had no depth limit, and 12,000
  overflowed klc's stack (SIGABRT). A bare `match` as an arm's body is one `nested` level now, as
  `expr` is; more than 512 is "nested too deeply". The other block-like bodies (`{`, `if`, `loop`,
  ...) keep their block's level only, as on main (KF2's review, MAJOR 1: counting every block-like
  body halved their depth, `=> {` 509 → 254, `=> loop { break` 170 → 127; fixed in KF2-fix). The
  depth each shape takes is main's (`=> {`, `=> if`, `{ match`, `=> { let ..; match` 509; `=> loop
  { break` 170), except `=> match`, which crashed at ~12,000 and now stops at 510: it newly refuses
  `match`es nested directly in arm bodies 511 deep and more (the review's m512.kl). klk/parser.kl
  follows. tests/fail/nest_match_arm_deep.kl, tests/run/nest_match_arm_500.kl,
  nest_match_arm_blocks_509.kl, nest_match_arm_ifs_509.kl, nest_match_arm_loops_170.kl, the suite's
  deep_nesting ("match arms", "match arm blocks").
- **Long chains overflowed klc's stack** (deep6000.kl's shape: ~11,500 `+`s; the SH3d1 review's
  12,000-long method chain): a chain doesn't nest, so `nested` didn't bound it, and every pass after
  the parser recurses down it (the checker first: 5.9-7.4 KB a level in release, 81 KB in a debug
  build). Real code has long chains, so they aren't nesting levels: the parser counts each
  expression's height (parser.rs `chain_start`/`chain_link`/`chain_join`/`chain_end`, `nested`: each
  link of a chain, a binary operator, a cast, a call, field, index, `?` or type arguments, one level,
  a method call one with its field; each `nested` level one), and past MAX_HEIGHT, 16,384: "this
  expression is too long: more than 16384 levels of operators, calls, fields, indexes and casts, with
  what is nested in them" (help "split it up with `let`s (the limit depends on the stack klc has:
  16384 with its full stack, less under an address space limit)"). klc's stack (main.rs) is sized for
  it: 256 MB in release (16,384 method calls under 505 levels of the costliest nesting need 122 MB), 2
  GB in a debug build (1.35 GB), address space only. Every command (build plain/-g/--checked, the
  three targets, fmt, dump-ast, dump-hir, doc, test, the language server's requests) compiles chains
  of 16,384 in both builds and refuses 16,385-100,000 cleanly. The limit counts a chain's links and
  what is nested below its last link; up to MAX_NESTING levels may be nested above that (KF2's
  review, NIT 1: the stack takes it). klk/parser.kl follows (the same heights, message and positions;
  `enter`/`leave`). The suite's deep_nesting (9 chain kinds at 100,000; `+`, method calls and a `+`
  chain in a method call's arguments at 16,384 compile and run), tests/lsp.
  - **Less stack, a lower limit** (KF2-fix 3, KF2's review MINOR 2): under an address space limit
    (`ulimit -v`, RLIMIT_AS) klc asks for a quarter of what is left beyond 64 MB (glibc's heap for
    the thread), at most STACK, and at least 16 MB (96 MB in debug) if 64 MB of heap is left besides,
    else stays on the main thread (8 MB); if a thread can't be had (the board without swap), half as
    much, and so on. (A debug klc under a limit below ~224 MB is on its main thread, where 512 levels
    of nesting overflow (as on main's main-thread fallback): the release build is the one to use there.) The parser's
    limit is in proportion to the stack beyond a reserve for the nesting (8 MB release, 80 MB debug):
    3,699 with 64 MB, 528 with 16 MB, at least 64 (`main.rs` `height_for`, `parser::set_height`). So
    hello world builds under every limit main's did and more (KF2-3's 256 MB out of 280-300 MB
    aborted it), a debug klc under `ulimit -v 4000000` keeps 3 GB of heap, and a long chain is
    refused, not a crash, with less stack (KF2-3's 64 MB fallback overflowed at 12,000). The suite
    checks hello world and the 16,384 `+`s under `ulimit -v` 250000, 300000 and 1000000; the unit
    tests take their thread the same way (NIT 2).
  - **Newly refused, deliberately** (KF2's review, MINOR 3), besides the chains main crashed on:
    casts chained 16,385 deep and more (main built 16,385 and 20,000 and crashed at 30,000); `klc
    fmt` and `dump-ast` on chains over 16,384 (main's handled 30,000 and 100,000 `+`s and 30,000
    method calls, as only the passes after the parser recurse); any chain over the lower limit when
    klc has less stack (above). KF2-2's `=> match` nested 511 deep and more (above).
- **Found, not changed** (pre-existing on main, not crashes of the stack; for Graham):
  - a field chain through views (`a.s.s...s.v`, `s: *const S`) is quadratic in the loans
    (`Loans::step_inner`): 8,000 fields 3.9 s / 908 MB, 16,383 about 3.6 GB (TH's family, above);
  - so is a chain of `str` comparisons, two read-only views each (KF2's review, MINOR 4): `s == s &&
    s == s && ...`, 8,191 comparisons (height 16,382, inside the limit) peak at 5.6 GB in 13 s, main
    and kf2 alike, and abort under `ulimit -v 4000000`; 1,000 107 MB, 2,000 361 MB, 4,000 1.37 GB
    (4,000 of integers 50 MB);
  - each diagnostic prints its whole source line: 16,385 errors on one 98 KB line make 1.6 GB of
    output, and dump-hir aborts allocating it under a 4 GB limit (clipping long lines would change
    diagnostics, and klk's diag.kl);
  - wide lists are quadratic: a `match` of 100,000 arms 218 s, an or-pattern of 100,000 241 s, a
    struct of 100,000 fields 15 s, a tuple of 20,000 elements 2 GB (100,000 aborts allocating 4 GB);
  - mono's 1,024-character limit on a type argument counts the closures' names, which hold the
    file's: the same `zip` chain compiles or not by the file's name. **Done by KF17**
    (SELF_HOSTING_PLAN §88.2, Graham's decision 4 (b)): each closure counts as `{closure}`.
- **klk follows, for the SH builders:** klk's dump.kl `expr` takes ~4.6 KB a level, so on the
  oracle's 64 MB stack klk prints 12,000 levels, not 16,384 (on Kl's 8 MB, under 2,000); the
  checker's passes will need the same depth. On branch sh2, edge.KNOWN's m12000.kl entries become
  equal comparisons (both refuse), deep30000.kl's both refuse (equal), and cm12000.kl's "hir" is no
  longer a klc crash (klc accepts it; klk's stack is the difference).
- **Checks** (kf2 baf4017 against main 1bdd93a):
  - **cmp**: 3061 programs, 18,237 builds. On main's tree, 0 newly refused, 0 IR differences and 0
    diagnostics changes. The differences are all in the new tests and the review probes. KF2-2 newly
    refuses nest_match_arm_deep.kl, e_match511.kl, m512.kl and m2500.kl. cm12000, tall_add and
    tall_call crashed on main and now compile. deep30000, long_add and m12000 crashed on main and
    now give a clean error. Run outputs differ in the same 11 programs as KF1's cmp (paths.kl prints
    addresses; 10 C-linking fragments).
  - **suites**: release and debug, 15,835 passed, 0 failed; ir.sums unchanged.
  - **oracle** (`--coverage-exit`): 48,994 comparisons, 1 differs: `ast` of cm12000.kl, where klk
    overflows its 64 MB stack (main's klk does too; 128 MB takes it). This is edge.KNOWN's entry
    on sh2. Three message sites aren't reached (parser's interrupt name, regions.rs:649 and
    traits.rs:2527). The two new test files moved the seeded mutant sample, and KF1's mutants
    reach all three with kf2's klc.
  - **kits** (built, not run; no board): board.sh 2128 programs, plain and --checked; bare-metal 12
    demos, plain and --checked; board-native.sh. All built with exit status 0.
- **Checks after KF2's review** (KF2-fix 1-3, kf2 8c697d5 against main 1bdd93a; the review: 0
  BLOCKER, 1 MAJOR, 4 MINOR, 2 NIT, all addressed):
  - **depth table** (the review's depth.py, `build --emit-ll`): `=> match` 510 (main crashed at
    ~12,000); `=> {`, `=> if`, `{ match`, `=> { let ..; match` 509 and `=> loop { break` 170, main's.
  - **cmp**: 3075 programs, 18,363 builds. On main's tree, 0 newly refused, 0 IR differences, 0
    diagnostics changes. Newly refused, all extra probes or KF2's tests, each deliberate: the bare
    `=> match` nested 511 deep and more (nest_match_arm_deep.kl, arm_511, e_match511, m512, m2500:
    KF2-2) and casts chained 16,385 and 20,000 deep (KF2-3). Diagnostics differ besides: and_16385,
    and_20000, bits_16385, mc_16385, deep30000, long_add, m12000 crashed on main and are refused
    cleanly; cm12000, tall_add, tall_call and try_16385 crashed on main and compile. The review's
    armblk_255/509 and arm_510 are identical to main's. Run output: the same 11 as before.
  - **ulimit -v** (40,000 to 4,000,000 KB and none; hello world, 16,384 `+`s and method calls, fmt and
    dump-hir of them, 16,385 calls, 100,000 `+`s and parens, 505 `match`es in arm blocks, the
    review's p4 x_parens and x_fors): no stack overflow in release at any limit, hello world builds
    at every limit, and a chain over the stack's limit is refused ("more than 2446 levels" at
    250,000, 3253 at 300,000, 14,543 at 1,000,000, 64 on the main thread); the review's heavier
    probes run out of heap (an abort, as on main) at 40,000 and 160,000. In debug no stack overflow
    from 230,000 up, though at 230,000 even small programs run out of heap; below about 224 MB a
    debug klc runs on the main thread, where deep nesting overflows (above). The main-thread path
    assumes 8 MB; under a smaller `ulimit -s` it overflows sooner (4 MB: 509 arm blocks; 2 MB: 510
    parens). Scaling the 512-level nesting limit to the stack, as the height is, would close both
    (the fix check's NITs 1 and 2; not done).
  - **suites**: release and debug, 15,868 passed, 0 failed; ir.sums unchanged.
  - **kits**: board.sh 2134 programs, plain and --checked; bare-metal 12, plain and --checked;
    board-native.sh: all exit status 0.
  - **oracle** (`--coverage-exit`): 49,069 comparisons, 2 differ, both `ast` of SH3d1 review probes
    where klk overflows its 64 MB stack on a long method chain (cm12000 and the new cm8000; main's
    klk too; 128 MB takes them). Four message sites aren't reached, all for the mutant sample, which
    the new tests moved (KF1's mutants reach each with kf2's klc: the parser's interrupt name and
    `extern fn` without a body, regions.rs:649, traits.rs:2527). klk's dump-ast equals klc's on 56
    probes (the review's p3, the arm-depth shapes, the new tests), the new help included.

- **KF2 merged 2026-12-10** (main merged kf2 725c3df; the section above): klc crashes and blow-ups found by the self-hosting work, under Graham's decision of 2026-12-09:
  - **the built review and fix check** (~/.cache/kl-kf2-review/review.md): round 1 0 BLOCKER, 1 MAJOR (KF2-2 halved the limit for block-bodied arms), 4 MINOR, 2 NIT; fix check 0, 0, 0, 3 NIT (recorded above), verdict mergeable;
  - **the delta board** (725c3df against 1bdd93a): 4 changed programs, 8/8 plain, 8/8 checked; native 7/7;
  - **after the merge** (klk from 863ebc3, klc-kf2-8c697d5): oracle all forms with mutants, 57,713 comparisons: tokens, modules, merged, sigs all equal; ast 1 differs (cm8000, klk's 64 MB stack, as cm12000); hir 417,883 functions compared, 0 differ, 3 inputs differ, none from KF2: a review probe whose klc dump timed out under load, a mutant where klk misses "a range bound must be an integer" (SH2's), and closures_capture.kl under KLC_NO_I_LIBS (a nested closure klk doesn't list; klc's dump is identical with main's klc and klk's is unchanged from 74b01a3: SH2's); 4 message sites unreached (the mutant sample moved; KF1's mutants reach them); KNOWN deep30000 and m12000 are now equal (stale entries, SH2's to drop); `stages.py lower --every 5 --seeds 1,2` 682 compared, 0 differ; round trip `--every 10` 1,476 equal;
  - **for the SH builders:** klk/tools/stage-edge/match6000.kl and nmatch6000.kl nest a bare `=> match` 6,000 deep, which klc now refuses (KF2-2), so `klc fmt --check klk` reports them (SH3's: a 509-deep version and a refusal case); klk's types.kl `view_targets` needs KF2-1's memo; klk's dump.kl and parser need a bigger stack or less per level for 16,384-long chains; edge.KNOWN: add ast cm8000, drop the stale entries.

- **SH3d2 merged 2026-12-10** (main fast-forwarded to sh3d2-fix 5e1a481: SH3d1-follow 35f838d/005b6f9, SH3d2 4365cd5/14ff4b1, the fix 5e1a481; SELF_HOSTING_PLAN §22–§23): klk's lowering completed apart from SH4b — helper bodies (eq, ord, cmp, clone, drop, list drop, dyn_drop, print) in klc's order, cabi for x86_64 and KlaussCPU, `extern fn` declarations, `c_call` (with `-> !`), `export fn` wrappers, `--lib` init; d2-ffi gone; only printing a trait object stays pending (sh4b-dyn):
  - **SH3d1's follow-ups** (the SH3d1 fix check's MINOR A, KF2's limits): every klc global klk doesn't write is used only by what klk lacks; stage-edge at klc's limits (match510, nmatch509, nmatch_blocks509, chain16384 and deep16384 on a 64 MB stack, and three refusal cases); the chain bound recorded in §22;
  - **the built review and fix check** (~/.cache/kl-sh3d2-review/review.md): round 1 0 BLOCKER, 0 MAJOR, 3 MINOR (the gate trusted `pending helper` lines; three behaviours no corpus program exercised; a §23 note), 2 NIT, no wrong IR; C interop byte-identical on the reviewer's ABI probes on all three targets and `--lib`; fix check: nothing open, verdict mergeable;
  - **the gate at 5e1a481**: full `stages.py lower` (corpus, guide, stage-edge; unscrambled and seeds 1, 2) 4,202 compared, 0 differ, 3,675 byte-identical (the rest have SH4b work pending); klk lowering its own dump byte-identical on x86_64-linux and klausscpu-linux (0.32 s, 137 MB); review mutants all fail on the gate's own inputs; a `--checked --leak-check` klk: 0 leaks, the same IR.

- **SH2b2 merged 2026-12-10** (main merged sh2b2-fix 67d1f8b: 33be1e2 = SH2b1-follow-1/2 and SH2b2-1..9, then SH2b2-fix-1; SELF_HOSTING_PLAN §14): klk's checker for patterns, `match`/`if let`/`while let`/let-else, exhaustiveness (cover.kl, coverage.rs's port with witnesses and the step limit), tuples, labelled blocks, ranges, Try, Option/Result, variants, f64, consts and globals with dependency order, non-literal array lengths, unions, `as E`/from_int, C varargs, for patterns, range loops, intrinsics' constants, and the check-side passes missing_methods, impl_method_wheres, impl_rules; the oracle's hirform BUILT = 'b2' (any b2 pend fails):
  - **the built review** (~/.cache/kl-sh2b2-review/review.md): 0 BLOCKER, 1 MAJOR (tags.py's c rule for `Call`/`FuncRef` ran past the call, so mutant Q, every `?` pended c, passed in 631 of 653), 3 MINOR, 3 NIT; verdict approve after MAJOR 1; the fix is the reviewer's strict pattern, checked by the supervisor (Q now fails widely, gate green);
  - **the gate at 67d1f8b** (builder's full run, --coverage-exit): 57,915 comparisons, every form equal but KNOWN cm8000/cm12000 ast; hir 517,510 functions the same, 0 differ, 0 pending wrongly, pending SH4b 1,523, c 319,812, d 50,859, none b2;
  - **after the merge** (main's klc): klk builds, 21 tests, fmt clean; sigs and hir (no mutants) 6,746 inputs equal, 410,812 functions the same, 0 pending wrongly; `stages.py lower --every 5 --seeds 1,2` 685 compared, 0 differ;
  - **decided by Claude, for Graham** (§14): pending globals gated by line tags, sites and declaration source; a function may pend the step of a pending global it uses; "associated constant isn't a constant here" → c; atomic calls → SH4b only on `shared` receivers; Pend.Const left as b2 (fails loudly); coverage speed and frame sizes deferred to SH4's speed work.

- **SH3b merged 2026-12-10** (main merged sh3b-fix 6487339: SH3b 3a368c1 and its fix; SELF_HOSTING_PLAN §24): klk's drops pass, hook B → C — klk/hoist.kl (hoist.rs), klk/holders.kl (own.rs's holder_info and StaticStrs), klk/drops.kl (borrow.rs's Builder drop half, drops.rs's analyse/decide/apply/number_exits, AD35), `klk stage drops --from-dump B`, the gate `stages.py drops` (C compared whole, pending functions' plans too, only their holder fields masked; sh5-f8/sh5-r9/sh5-own checked per function against B):
  - **the built review and fix check** (~/.cache/kl-sh3b-review/review.md): round 1 0 BLOCKER, 0 MAJOR, 3 MINOR (pending plans not compared, sh5-own per program; thin coverage of five behaviours; records), 3 NIT; fix check: nothing open, verdict mergeable; 16 of 18 review mutants fail (2 equivalent), plus `ownall`; the tempwb rule shown unreachable (instrumented klk, 7,284 jobs);
  - **the gate**: full run 5,242 programs reach B, 0 differ, all 481 pending functions' plans equal klc's; klk's own source byte-identical at C, nothing pending (so nothing in klk is F8 or R9);
  - **after the merge** (with SH2b2, main's klc): klk builds, 21 tests, fmt clean; `stages.py drops --every 5 --seeds 1,2` 868 ok, 0 differ; `lower --every 5` 690 compared, 0 differ; hir (no mutants) 6,746 inputs equal, 0 pending wrongly;
  - **decided by Claude, for Graham** (§24): the pending reason `sh5-own` (functions using an Own admission's call regions, which the dump omits; 179 of 349,883 builder runs).

- **SH3c merged 2026-12-10** (main fast-forwarded to sh3c-fix 660120b: SH3c 984f142, main d7a5bd8 merged in, the fixes; SELF_HOSTING_PLAN §25): klk's monomorphisation, hook C → D (klk/mono.kl; `klk stage mono --from-dump C`; the gate `stages.py mono`), with KF1's parts_too_large mirrored and `const_panic` ported:
  - **a klc change (hidden dump only):** the raw dumps at B, C and D get a `static_edges [(from, to, growing), ...]` line (src/dump_hir.rs, one call in src/check.rs; recorded only while a raw dump is made), so klk computes klc's `may_grow` with the automatic drops' edges (auto_drop_edges, may_grow_of, Tarjan's components in klc's numbering); the first build's pending reason `sh3e-auto-edges` and its instance cap are gone (the review's MAJOR 1: it ran out of memory on a large Drop body); cmp.py against d7a5bd8: 2,655 programs, 14,640 builds, 0 newly refused, 0 IR, 0 diagnostics; release suites passed; debug suite 406 unit and 9,867 suite checks passed (host only); hirio's round trip 7,488 dumps equal;
  - **the built review and fix check** (~/.cache/kl-sh3c-review/review.md): round 1 0 BLOCKER, 1 MAJOR, 2 MINOR, 3 NIT; fix check: open MINOR F1 (in dyn programs, `dyn_made` starts from every pending function, so it excuses too much: mutant pendhelper2 passes; klk's output is right) and NIT F1, both for the next SH3 round; verdict mergeable;
  - **the gate at 660120b**: full mono run 6,124 program×targets, 4,383 reach C, differ 0 (three seeds); gtraits_drop_recursion 0.6 s and klc's budget error (was 5.2 s, 1 GB); drops and lower samples differ 0; klk on itself byte-identical at D; checked klk leak-free.

- **SH2c1 merged 2026-12-10** (main fast-forwarded to sh2c1-fix 9a6392d: main c6675fa merged into sh2 at fa3f6a1, SH2c-1..3 440b1fe/d3e39b7/5c4923d, SH2c1-fix-1..3; SELF_HOSTING_PLAN §15): klk's checker for generic calls (check/generic.rs's port: unify, infer, settle, targs_ok, bounds with klc's messages, notes and help; explicit type arguments, `T.<A>.f`, `Self.f`; generic functions as values; associated calls; methods on generic instances) and trait method calls (check/traits.rs's candidates, trait_method_call, trait_call_on, J's fn-argument check, receivers; path_call's dispatch order; Formatter calls; generic struct literals, variants and patterns); SH2c is split, the rest (operator traits, conversions, associated constants, qualified paths, generic traits, the ambiguity and missing-bound messages, R1's admissions, own `where`) is SH2c2's; klc unchanged:
  - **the built review** (~/.cache/kl-sh2c1-review/review.md): 0 BLOCKER, 2 MAJOR (`bound_text_later` pended every unmet bound c because the prelude has an own `where`, so the ported bound messages were never compared; `check_bounds` stopped at the first parameter), 3 MINOR (written generic variants pended; BUILT still b2 so needless c pends pass; the Fn-bound d tag too broad), 2 NIT; 21 mutants, 3 survivors explained; fix check: the MAJOR 1 fix compared `local_bounds`' parameter ids as types (FC1, a sibling method's projection bound lost klc's note: DIFF on the reviewer's probe); fixed by the supervisor in 9a6392d with that probe as an edge file; MINOR 2 deferred: SH2c2's review sets BUILT = 'c' first;
  - **the gate at 9a6392d** (= main's tree; klc-main-c6675fa, --coverage-exit, all forms): 58,005 comparisons, every form equal but KNOWN cm8000/cm12000 ast; hir 755,950 functions the same, 0 differ, 0 pending wrongly, pending SH4b 1,422, c 46,697 (319,812 at SH2b2), d 87,723; no message site missing; klk 78,291 lines, 21 tests, fmt clean;
  - **decided by Claude, for Graham** (§15): the split; `pending` keeps the earliest step given; the c and d pends listed in §15; the tags.py d tag for a call through an `Fn`-family bound (only with `{error}` in klc's HIR and the bound parameter called); a generic function used as a value checks its signature's pending step first.

- **Graham's approvals, 2026-12-12:** "Approve all and go with your suggestions." Approved: every decision marked "decided by Claude, for Graham to review" in SELF_HOSTING_PLAN up to and including §16 (SH2c2a): the step splits (SH2c1/c2a/c2b), R7 (`[dyn]T`'s built-in methods stay in SH2), `sh5-own`, the oracle's pending and gating rules (§11–§16: source tags, globals, earliest step, the `Fn`-bound d tag), R6's relaxed frame budget with frame sizes left to SH4; KF2's nesting limit (16,384, scaled to the stack under a limit) and stack sizing; the language batch's LD500–LD755 (§38.35–§38.40, LD681–LD692 still deferred), including VBH's newly refused t04, p37, p41. **SH4's library question (§1h item 18):** klk's library path is pinned for the fixed point now; `include_str` later.

- **SH3e1 merged 2026-12-12** (main merged sh3e1-fix c2eb17e at 40f01cb: main 67f17d8 into sh3, the SH3c fix check's F1 1d0cf7c, SH3e-1..4, the review's fixes; SELF_HOSTING_PLAN §26): `klk build --emit-ll` joins the pipeline (klk/pipeline.kl: front end → checker → bridge A→B → drops → mono → lower), refusing (exit 3, `klk build: pending STAGE REASON (N)`, no IR) whatever isn't ported; `stages.py build` compares its IR with klc's on every program × target; klc unchanged:
  - **the built review and fix check** (~/.cache/kl-sh3e1-review/review.md): 0 BLOCKER, 1 MAJOR (the bridge never filled `Program.admitted`: fixed fail-closed as `bridge sh5-admitted`, proven by a mutant checker admitting views: 0 of 678 admitted jobs build; the function-value and global legs proven at SH2c2b's review), 5 MINOR (dyn_made's vtable roots; the gate's refusal floor/ceiling; two bridge paths' probes; `interrupt` handlers under Linux now refused `check SH4b`; SH4's exit now needs `klk build klk/main.kl` == klc's IR), 6 NIT; no wrong IR anywhere; fix check mergeable;
  - **the gates**: the builder's full `stages.py build`: 2,119 program×targets byte-identical end to end, 0 differ; the fix check's sample 210 identical, 0 differ, stage-edge 0 differ; after the merge (oracle sigs+hir, --coverage-exit): sigs 8,595 equal; hir 759,855 functions the same, 0 differ; the only differences are 4 review probes written on 12-12 for SH2c2a/SH2c2b's later code (5 functions pending wrongly at main's klk: sh2c2a_targs, _tpath, _typath, sh2c2b_ops), not this merge's;
  - **decided by Claude, for Graham** (§26): E1 generic pending library functions stand in as bodiless placeholders (refused if reached); E2 `klk build` accepts a superset of klc until SH2d/SH5 (IR compared where klc builds); E3 a 20,000-instance cap in klk build until SH2d's edges; E4 no B-dump gate yet; the checker records `admitted` at SH2c2.

- **SH3e2 merged 2026-12-12** (main merged sh3e2-fix dd3d0e3 at 8ff86a5, then stage-edge sh3e2_opt_lm_joined; SELF_HOSTING_PLAN §27): `klk build` makes executables, `--lib` archives and C headers (build.kl, cheader.kl) for x86_64-linux, klausscpu-linux and klausscpu-none, byte-identical to klc's; associated constants' values checked and bridged; SH4's library pin (klk/libpin.kl, klk/tools/libpin.py, `--pinned`; Graham 12-12: pin now, include_str later); `test_wrapper` and `klk test` (E9: coreutils env/timeout); hook B texts and a partial B gate (`stages.py build --bparts`); the F8 address-of flag (sh3e1-fix ec0afe3: a second fail-open closed); `Ck.exempt_calls`; klc unchanged:
  - **the built review and fix check** (~/.cache/kl-sh3e2-review/review.md): 0 BLOCKER, 0 MAJOR, 4 MINOR (E9's timeout reading only with uutils' timeout; three of klc's usage errors missing, `--mmio X` built a mock executable; the gates didn't exercise build options; the sh5-admitted scan skipped associated constants' values), 8 NIT; no wrong IR or executable; fix check mergeable (all four fixed; the `-lNAME` residual's probe added to stage-edge);
  - **the gates**: full sweeps at 6ece423: oracle 58,125 comparisons, 3 differ (SH2c2a review probes, main's); build --exe 2,132 IR and 2,033 executables identical, 0 differ; test gate 34 the same; at the head: 1-in-8 630 jobs 201 IR / 194 exe identical, 0 differ, 0 B parts differ; fix check: stage-edge 67/61, 1-in-13 158/151, test gate 40 the same, all 0 differ; the merged klk/ tree = dd3d0e3's plus one probe; BUILD_FLOOR loosened by 30 until the next full run;
  - **decided by Claude, for Graham** (§27): E5–E9 (build options; `--checked`/`-g` refused until SH3f; the pin's form and the gates' check that it's current; klk test through coreutils `env`/`timeout`, §1h item 47); E7's correction: SH4's fixed-point script checks klc's embedded library digests against libpin.kl first.

### Fixed during self-hosting (KF3)

klc bugs found by the self-hosting work, fixed on branch `kf3` (from main e5502f2) under Graham's
decision of 2026-12-09, each with a regression test.

- **KF3-1: a generic instance nested in a signature doubled the check per level** (§1h above; SH2b1's
  follow-ups): `struct W<T> { a: T, b: T }`, `fn f(x: W<W<...<*const i64>...>>)`: 24 levels 11.2 s,
  three fields 8 s at 16. Each walk visits an instance's fields, which hold the same argument; KF2-1's
  memo didn't apply, as LT2u marks such instances view structs (G4), so the outer ones are on
  `view_targets`' stack. Fixed, the same answers:
  - types.rs `view_writes` keeps each exact answer (true, or false with no cycle cut below its own
    stack depth) for the rest of the outermost call; the outermost answer is reachability, unchanged;
  - types.rs `view_targets` also keeps an answer whose walk met no cut, with the view structs it
    entered (numbered, a bitset), reused wherever none of them is on the stack (the walk then goes
    exactly as before); the cut test is a bit, not a comparison per stack entry;
  - the same doubling in a use after a move's note: types.rs `owns_heap`, `drop_part` and
    `iterator_part` walk each type that holds none once (W 26 deep of `String` 1.7 s, x2 per level);
  - lt2u.rs `mark` asks whether an instance is marked before walking its arguments' views;
  - (KF3-1b) the memos skip a type whose answer asks nothing further (not a struct, an enum or an
    owner), so the bookkeeping costs nothing: klk builds in 0.4% fewer instructions than with main's
    klc (KF3-1 alone cost 1.6% more).

  24 levels 0.01 s; a tuple field (`WT<T> { a: (T, T) }`) 30 deep 0.06 s, 300 deep of a zero-sized
  leaf 11 s on an idle machine (cubic: each outermost call walks its type once; the parser's 512 levels bound it); the
  other shapes (W, three fields, an enum, by value, in an `Option`, a local, a return) 300 deep
  under 0.5 s. Suite job "types: generic instances
  nested deep in signatures compile quickly" (built and run: 0.13 s release, 0.8 s debug, limit 20 s;
  main times out), with three uses after moves 30 deep. **klk:** klk/types.kl `view_writes` has the
  same shape (2^depth through a view instance's fields) and needs the `view_writes` memo when its
  callers (uses.kl's closures, pending d) are reached; its `view_targets` needs the entered-set rule
  once klk ports LT2u's G4 marks (until then no view struct is on its stack on these types, and
  KF2-1's memo holds); `owns_heap`/`drop_part`/`iterator_part` the same `none` set where ported.
  klk's dump-hir of the probes takes 0.01 s today (W 22, W3 16, a closure capture 20: pending d).
- **KF3-2: a generic `unsafe fn` given its type arguments as a value got klc's catch-all** (the
  SH2c2a review's NIT 1): `let f = u.<i64>;` of `unsafe fn u<T>` gave "klc can't work out a type
  here ... an associated type nested deeper than klc follows them" (or, beside other errors, nothing):
  `type_args_value` returned an error with "reported there", which nothing reported. It now gives
  the `unsafe fn` message (check.rs `only_called`, shared with the plain `let f = v;`), at the
  `u.<i64>` expression. tests/fail/unsafe_fn_generic_value.kl. **klk** (klk/check.kl
  `type_args_value`, branch sh2): in the `self.g.funcs[id].unsafe_ || self.g.funcs[id].is_extern()`
  branch, push the message the value path pushes (the `unsafe fn` one, else the `extern fn` one,
  with `n2` = the name as written in `inner`, at `span`) before `return self.err(span)`; factoring
  the value path's three messages into one function as klc's `only_called` does keeps them equal.
- **KF3-3: "klc bug" reached a program through its own template** (LT2w-a-f MINOR 3, probes w03,
  w28): `fn cnt<T>(xs: []T) -> i64 { xs.iter_mut().map(|x| 1).count() }` given `[dyn]box dyn Show`
  (or a struct holding a `box dyn`). The template's check admits `IterMut<T>` (`w_elem_ok` of a
  parameter); at the instance mono's backstop fails W1 (LD671), and LD658 took that for a klc bug.
  mono.rs `backstop` now gives, when the chain that made the instance passes through an instance of
  a program's template, "not yet: `...` (klc's library) would get a writable view (`Self = ...`) from
  a template of yours" with W1's note (LD671's for a trait object), "a template's own `iter_mut()` is
  judged for each type it is given", and the help "loop over `iter_mut()` with `for` in the template,
  or write it for the concrete type" (accepted, w29); a read-only one gets LT2u's LD617 text. Still
  refused, as on main; the cost is LD671's (amended: `iter_mut()` over trait objects through an
  adapter), here inside a program's template too. "klc bug" stays for a chain through klc's code
  only. tests/fail/lt2w_template_itermut_dyn.kl, lt2w_template_itermut_dyn_struct.kl,
  tests/run/lt2w_template_itermut_dyn_for.kl. klk: not ported yet (no change).
- **KF3-4: W4's text for a tuple item** (LT2w-a-f NIT 1): the note named "the writable view `*p`"
  and the help `(**p).len`, `(**p)[0]`, which don't type-check for `zip`'s or `enumerate`'s tuple.
  The note now names the part ("the tuple `*p` holds the writable view `(*p).1`, ...") and the help a
  read that is accepted (`let a = *(*p).1;` for a `Copy` target, `(*(*p).0).len` otherwise); the
  head is main's (tests/fail/lt2w_s22 pins it). tests/fail/lt2w_w4_tuple_item.kl. klk: not ported.
- **Checks** (kf3 767b8d8 against main e5502f2, klc-main-c6675fa; klc ~/.cache/kl-kf3-tmp/klc-kf3-767b8d8):
  - **cmp**: 3,084 programs, 18,426 builds. On main's tree 0 newly refused, 0 IR differences;
    diagnostics differ only in tests/fail/lt2w_s22_r9_destructure.kl (KF3-4: W4's note and help for
    its `enumerate` item; the head it pins is main's). The rest are KF3's tests and the probes: the
    unsafe-fn value (KF3-2: sh2c2a_unsafe_value, a second probe), w03/w28 (KF3-3), two tuple items
    (KF3-4). The 30 nesting probes (14-24 levels, every shape above) and klc_slow_w2_24 are identical.
    Run output: the usual 11 (paths.kl's addresses, escape_fixes and 9 C-linking guide programs).
  - **suites**: release 406 unit and 15,884 suite tests passed; debug 15,883 passed and two timing
    tests failed under the machine's load (`lsp::tests::did_you_mean_is_linear`, 23 s of a 20 s
    limit; `every_fast_tick.kl -O2 -g`), both passing when rerun (6.8 s; 8/8); ir.sums gains 3 lines.
  - **kits** (built, no board): board.sh 2,136 programs plain and --checked, bare-metal 12 plain and
    --checked, board-native.sh: all exit 0.
  - **oracle**: a run on KF3's tests, lt2w_s22, the nesting and `lt2w_fr1_w*` inputs (no mutants):
    158 comparisons, every form equal; klk builds, 21 tests, fmt clean. The full `--coverage-exit`
    run (58,224 comparisons, 14,254 mutants) exits 1: every form equal except hir, 8,588 of 8,598
    equal, 0 functions differ, and 10 "pending c/d/SH4b, but its tags are ..." gaps. These are
    SH2c2's review probes (sh2c2a_targs, _tpath, _typath, sh2c2b_ops: SH2c2 isn't on main) and 6
    mutants of `let`/global initializers. None is KF3's: on all of them klc's dump is main's
    (c6675fa), with each site mapped to its check.rs function. The line numbers move with KF3-2's
    `only_called`, but every site stays in the same function. klk, tags.py and hirform.py are
    main's. Left for the SH2 stream (tags for an erroneous global's initializer; SH2c2's probes).
- **KF3's review** (~/.cache/kl-kf3-review/review.md: 0 BLOCKER, 1 MAJOR, 3 MINOR, 3 NIT; the memos
  sound, the oracle's 10 gaps main's), fixed on branch `kf3-fix`:
  - **MAJOR 1 and MINOR 1 (KF3-fix-1):** `view_targets` still doubled per level when a cut fell
    inside the walk: `W<W<...<List>...>>` with `struct List<'a> { s: str, next: Option<box List> }`
    (`-> str`, 22 levels 8 s), `W<'a, T> { a: T, b: T, l: [0]List }` over a zero-sized leaf (22
    levels 11.9 s), and a cycle of view structs that each hold the next twice (`S1 { a: S2, b: S2
    }` ... `S18 { p: *const i64, next: Option<box S1> }`, 1.45 s on main, 2.15 s on KF3, x2 per
    struct). `view_targets` now keeps each answer with the view structs its walk entered and those
    it cut below its depth, reused wherever none of the first and all of the second are on the
    stack. `view_writes`, asked within its walk only to be OR'ed, keeps a per-call `seen` set
    instead of KF3-1's memo (reachability, as `holds_writable`). All of these take 0.02 s at 22, and
    the cycle at 20. The suite job gains W over `List`, `WL` over `[0]*const i64` and a cycle of 30,
    on which KF3's klc times out. **klk:** `view_writes` takes the `seen` set; `view_targets`, once
    G4 is ported, takes the entered and cut sets.
  - **MINOR 2 (KF3-fix-2):** KF3-4's help suggested `(*(*p).1).len` for a part viewing a struct,
    which has no `len`. `.len` is now suggested only for `str`, `String`, `[dyn]T` and arrays. A
    struct gets a field, a `Copy` one first (`let a = (*(*p).1).n;`), and anything else gets no
    example. Covered by tests/fail/lt2w_w4_tuple_item.kl's struct case.
  - **MINOR 3 (main's, open, for a later KF):** a type's generic function as a value with type
    arguments, `S.mk.<i64>` for `impl S { fn mk<T>(x: T) -> T }`, is refused with two contradictory
    errors: "type arguments `.<...>` follow a generic function, a generic type or a method", then
    "can't infer `T` for `S.mk` ... give them: `.<TYPE>`". Rust takes `S::mk::<i64>`.
    `type_args_value` (generic.rs) resolves only a plain name (`A::Name`), not a type's function.
    Probes ~/.cache/kl-kf3-review/probes/k2_unsafe_generic_method.kl and the review's text.
  - **NITs, recorded:**
    1. For `v.iter_mut().zip(w.iter_mut())` with `*(*p).1 = 5`, KF3-4 names the first writable part
       (`(*p).0`), not the one written. Naming the part at the span would be better.
    2. `WT<T> { a: (T, T) }` over a zero-sized leaf is cubic: 41 s at 500 levels (load 5), 15 s
       at 300 (load 10), 8.7 s at 300 idle. It is bounded by the parser's 512 levels.
    3. For a type's or module's generic `unsafe fn`, KF3-2's help names the function as a value
       (`S.mk`, `m.u`) that the program can't write; cosmetic.
  - **Checks** (kf3-fix e12def8, klc ~/.cache/kl-kf3-tmp/klc-kf3fix-e12def8). cmp against
    klc-main-c6675fa covered 3,106 programs and 18,624 builds, the review's probes and slow cases
    included: 0 newly refused, 0 IR differences. The diagnostics differ only in KF3's targets: the
    earlier list plus the review's k2_unsafe_generic_infer, k3_* and k4_* probes. The k1 probes,
    g4_20 and ch_18 are identical, and lt2w_s22 is unchanged from KF3. Against KF3's klc, 107
    nesting, cmpx and review inputs are identical. The release suite passed: 406 unit tests and
    15,884 suite tests (ir.sums unchanged).
- **Surveyed, not fixed** (§1h and §2, for "klc bug" texts, crashes and exponential time): nothing
  else small. Left, as KF2 listed them: mono's 1,024-character type-argument limit counts closures'
  names, which hold the file's (the same program compiles or not by its file's name: a fix changes
  the limit's meaning, so for Graham; **done by KF17**, §88.2); the quadratic field chains through views, `str` comparison
  chains and wide lists; whole-line diagnostics. §2's tuple-of-aliasing-views hole needs Graham's
  ruling (it refuses programs main accepts).

- **KF3 merged 2026-12-12** (main merged kf3-fix 5ec000c: KF3-1..4, KF3-1b and the review's fixes c8f6107, e12def8; ~/.cache/kl-kf3-review/review.md: round 1 0 BLOCKER, 1 MAJOR (view_targets still exponential with a self-recursive view leaf), 3 MINOR, 3 NIT; fix check mergeable (the two-set reuse rule sound, `seen` exact; the slow cases 8–12 s → 0.02 s; cmp sample 1,171 files 0 newly refused, 0 IR). Builder's cmp against klc-main-c6675fa: 3,106 programs, 18,624 builds, 0 newly refused, 0 IR differences, diagnostics only the fixes' texts; release suite 406 unit + 15,884 suite tests. **klk must mirror KF3-2** (klk/check.kl `type_args_value`'s unsafe/extern message, the SH2 stream): until then the oracle differs on tests/fail/unsafe_fn_generic_value.kl and probe sh2c2a_unsafe_value(2). klc copy: ~/.cache/kl-batch-tmp/klc-main-4051083. **Delta board** (5ec000c against e5502f2; kits rebuilt at 5ec000c): Linux 2/2 plain and 2/2 checked, native 7/7 (delta + smoke).

- **SH2c2a and SH2c2b merged 2026-12-12** (main merged sh2c2b-fix c8f71e1 at 700261a, check.kl's one conflict (Ck's fields from both sides) resolved by the supervisor, SH3e2's §1h items renumbered 45→47 and 46→48; then main 02aa1f8 (KF3); SELF_HOSTING_PLAN §16–§17): klk's checker for written type arguments, trait and type path calls, generic traits' candidates, R1's admissions as reached, inherent constants, user operators, a function's own `where`, trait functions as values, qualified paths, `ambiguous`, `?`'s `From`, the missing/unmet bound messages, `method_names`, `private_in_public`; frames back down (`expr` 2,792 → 184 B); the oracle's **pending ratchet** (klk/tools/pend_baseline.txt, readable keys; a new c pend or more d fails the gate):
  - **the built reviews and fix checks**: SH2c2a (~/.cache/kl-sh2c2a-review/review.md) 0 BLOCKER, 1 MAJOR (frames: 15,000-term `+` and 12,000-link `as` chains segfaulted), 6 MINOR, 3 NIT; SH2c2b (~/.cache/kl-sh2c2b-review/review.md, also SH2c2a's fix check) 0 BLOCKER, 1 MAJOR (BUILT='b2' let ported work turn into c pends unseen: the ratchet), 3 MINOR, 2 NIT; fix check approve (rewrites made reviewable; the guide mutant's global fixed); the SH3e1 caveat run: sh5-admitted's function-value and global legs each needed, 0 of 678 admitted jobs build;
  - **the gates**: sh2c2b-fix c8f71e1's full oracle exit 0: every form equal but the KNOWN chain/cm AST-printer entries; hir 810,735 functions the same, 0 differ, 0 pending wrongly; pending SH4b 1,441, c 221, d 90,914; the merge with SH3e1/e2 (700261a): the same, exit 0; `stages.py build --bparts --every 8` 219 IR identical, 0 differ, 0 B parts differ, sh5-admitted now refusing 15;
  - **after KF3 (main's klc ~/.cache/kl-batch-tmp/klc-main-4051083):** klk doesn't yet mirror KF3-2's message, so tests/fail/unsafe_fn_generic_value.kl and the probes sh2c2a_unsafe_value(2) differ until the SH2 stream ports it;
  - **decided by Claude, for Graham** (§16–§17): the c2a/c2b/c2c split; CkOutlined kept (measured); tags.py's inline IntoIter/Iter/IterMut literals as d's; call_edges/trait_edges not made before SH4; index_calls records SH5's; private_in_public ported though not yet compared; the ratchet's scope (the repo's inputs, not the machine's probes and mutants).

- **SH4b1 and SH4b2 merged 2026-12-14** (main merged sh4b-fix 09d868b at fba7b64: sh4b 6705a29..99e7568 and the review's fixes 1a3c825, 130e391, 09d868b; SELF_HOSTING_PLAN §28, §29 and "sh4b-fix"): klk lowers the machine (klk/machine.kl: handler bodies with the ack store, every dispatch bare-metal and hosted, trampolines with @llvm.used, start_handlers; lower.kl's register, MMIO, wait, atomic, critical and intrinsic arms, @main with handlers) and trait objects (klk/dynobj.kl; mono.kl's dyn_nodes, vtables, fn_slot, dyn_forward, closures through a dyn, name_dyn_enums; lower.kl's unsize, dyn_call, vtable_def, shims, print_dyn); no `pending` left in mono or the lowering:
  - **the built review and fix check** (~/.cache/kl-sh4b12-review/review.md): 0 BLOCKER, 1 MAJOR (the bridge's stand-ins for pending functions are FnAbi.Intrinsic, and SH4b1 lowered them as cpu intrinsics under `--keep-going`: exit 70, or a stand-in named `wait`/`delay` emitted as that instruction; no IR is written there, so no gate saw it; found by the builder): fixed with the bridge's stand-in set checked before any routing, and a new gate `stages.py keepgoing`; 3 MINOR (bare-metal and dyn mutants killed only by the review's probes: now stage-edge sh4b_*; the dyn-chain stack, answered by SH4-3 on sh4), 1 NIT; fix check approve (one MINOR, the probe's paths pending each other, fixed in 09d868b); 19 of 20 mutants killed, the survivor equivalent;
  - **the gates** (klc-main-4051083): full `stages.py lower` 4,283 compared, all byte-identical, 0 pending (was 928 functions, 126 mains, 143 shims, 12 helpers); full `stages.py mono` D equal 4,306, 0 differ, `sh4b-dyn` gone (the review's own rerun too); after the fix, lower on tests/hw, the dyn and machine programs and stage-edge 1,839/1,839 identical; `build --exe --bparts --every 16` 107 IR and 104 executables identical, klk failed 0; keepgoing 4 runs, 0 wrong; the checker is untouched (check.kl unchanged), so the hir oracle is main's; tests/hw still mostly refused at the checker (SH4b4/5);
  - **decided by Claude, for Graham** (§28/§29): B1 bare-metal mmio is direct, from the target (klc's dump header prints "mock" for Direct); B2 a `-> !` intrinsic is called as a function (none exist); B3 a pending handler excuses its body symbol in stages.py lower; B4 the frames (ex_call 248 → 280 B; the new nodes' entry frames 160–552 B; dyn_call 1,816 B per nested argument level); stages.py mono counts mono_dyn's box refusal as mono's when it has no note; stages.py lower/mono on explicit files use each file's own targets.

- **SH2c2c merged 2026-12-14** (main fast-forwarded to sh2c2c 5c86de0: SH2c2c-1..-24, the merges of main d1669b5 and 474d7fe; SELF_HOSTING_PLAN §18): klk's checker has no c pends left (hirform BUILT='c'): the 77 tallied c sites, R1's admissions recorded (`admitted`, the "would record" flag `collect_would_oblige`), the W tier on an admitted call's result (W1 depth, W3 `writable_in_owner`), `<T as Tr>.C.f`'s synthetic callee, KF3-2's `only_called` message mirrored:
  - **the built review** (~/.cache/kl-sh2c2c-review/review.md): 0 BLOCKER, 0 MAJOR, 5 MINOR, 3 NIT; approve. Pending honesty: the 23 functions moved c → d all land at existing d sites; `admitted` at hook B 175/175 programs equal to klc, no admission klc lacks; 13 probes equal; 10 of 17 mutants killed, the survivors behind d paths (SH2d's) or fail-closed. MINORs 1, 3, 4 and the merge preview (§7) go to SH2d's merge; MINOR 2 (compare `admitted` as a gate form) to SH5a0; MINOR 5 (`shown_j`) to SH2d2;
  - **the gates** (5c86de0, klc-main-4051083): full oracle 58,706 comparisons, all forms equal but edge.KNOWN's printer entries and the t89 mutant (main's, left to SH4b); hir 816,407 functions the same, 0 differ, 0 pending wrongly; pending SH4b 1,511, **c 0**, d 92,716; 4,236 diagnostics 0 differ; ratchet c 0, d 11,471; `build --exe --bparts --every 16` 111 IR and 108 executables identical, klk failed 0; keepgoing 0 wrong; klk on itself: check d 460, reached d 223;
  - **decided by Claude, for Graham** (§18): collect.rs's verdicts on views pend d (SH2d's); t89 left to SH4b; the MINOR schedules above.

- **SH2d merged 2026-12-14** (main fast-forwarded to sh2d 7839424: SH2d1, SH2d2, SH2d1-fix-1..3, the merges of main d1669b5 and b415c6d with the SH2c2c review's §7 and MINORs 1, 3, 4, 5, `move_notes`, the pend baseline; SELF_HOSTING_PLAN §19–§19.3): klk's checker for closures (captures, modes, kinds, result inference, calls through Fn bounds), iterator for-loops, into_iter/iter/iter_mut/bytes, sorts and retain, the Option/Result combinators, collect/partition/unzip, rev/next_back, copied/cloned, fetch_update. **klk/main.kl now pends nothing in the checker** (only `bridge sh5-obligations`, which SH4-0 takes up):
  - **the built reviews and fix checks**: SH2d1 (~/.cache/kl-sh2d1-review/review.md: 1 MAJOR, hidden closures, fixed by comparing own closures and narrowing the numbering rule); SH2d2 + SH2d1's fix check (~/.cache/kl-sh2d2-review/review.md): 0 BLOCKER, 0 MAJOR, 2 MINOR, 2 NIT, approve; the merge's changes gated by the mutants the reviews left (A, C, M08, M12 all now die in the hir form at BUILT='c');
  - **the gates** (7839424's tree, klc-main-4051083, BUILT='c'): full oracle 58,931 comparisons, every form equal but edge.KNOWN's printer entries and 2 mutants of the t89 family (SH4b globals, main's); hir 913,753 functions the same, 0 differ, 0 pending wrongly; pending SH4b 1,744, d 382 (was 92,716 on main); ratchet rewritten (962 lines removed); `build --exe --bparts --every 16` 123 IR and 119 executables identical, klk failed 0; keepgoing 0 wrong;
  - **decided by Claude, for Graham** (§17, §19): the SH2d split; SH2d3 (design rows 6 and 8, tables in id order) owed before SH5; collect/partition/unzip with views via the trait-method path; the D_METHODS fall-through; fetch_update's place_copy; `shown_j` used by `admitted_result_ok`; `admitting` skips closure-held type arguments (klc admits plain views only), so library-closure programs refuse `sh5-obligations` instead of `sh5-admitted`.

- **SH4-0, SH4-1, SH4-2, SH4-3, SH4b4 and SH4b5 merged 2026-12-14: klk reaches the fixed point on the PC** (main fast-forwarded to merge-sh40: sh4-0 01b2b33 = sh2d df3d6e8 + sh4b4 d026cf1 (SH4-1 `--trust`, SH4-3 klk's own stack, SH4b4 the machine in bodies, SH4b5 handlers and the program's checks) + SH4-0/SH4-2; SELF_HOSTING_PLAN §30–§33). `klk/tools/fixedpoint.sh --all` holds: klk's IR for klk/main.kl is byte-identical to klc's at x86_64-linux and klausscpu-linux; klk2 (built by klk1) == klk1 (built by klc); s3 == s2 and klk3 == klk2; the checked stage 1 (0 of ~13.9M allocations outstanding), -O0, `klk2 test` == `klc test`, and the B/C/D dumps (holding out `static_edges`, SH2d3's, and klc's borrow tail) identical. klk on itself: ~1.3–2 s, 215–222 MB (klc 3 s, 435 MB). `fixedpoint.sh --quick --dumps` is now a standing gate for every klk step:
  - **the built reviews and fix checks**: SH4-1/3 + SH4b4/5 (~/.cache/kl-sh4b45-review/review.md): 0 BLOCKER, 1 MAJOR (no standing gate compared klk's refusals with klc's: `stages.py fail` on sh4b4-fix, merging next), 4 MINOR, 3 NIT; no fail-open found (1,012 handler mutations, the whole corpus at three targets); SH4-0/SH4-2 (~/.cache/kl-sh40-review/review.md): 0 BLOCKER, 0 MAJOR, 5 MINOR (fixedpoint.sh could pass a failed stage: fixed, with `stages.py fixedpoint-selftest`; the standing gate gains `--dumps`; a corpus dump sample `stages.py dumps`; memory), 6 NIT; fix check approve. The dumps found three real klk bugs, fixed: `Enums.j_ctx` not set in J's library regions (reaches IR on other programs: a 10-line probe, 45 corpus jobs), the bridge not filling `own_wheres`, R9's `closure_structs` not made `closures` (R9 closure bodies built instead of refused `sh5-r9`);
  - **the gates**: full oracle on the merge (BUILT='c'): every form equal but the 2 t89-family mutants and one SH4b3 review probe (dyn, fixed on sh4b3); hir 917,367 functions the same, 0 differ, 0 pending wrongly; pending SH4b 1,130, d 385; baseline rewritten; fixedpoint.sh --all holds (fp4/fp5); bparts 1-in-16 190 IR / 185 executables identical; stages.py dumps sample 894 same, 20 differ, all known and owned;
  - **decided by Claude, for Graham**: **(c) under `--trust` the bridge no longer refuses `sh5-obligations`** (klc reads obligations and call-only/view verdicts only for diagnostics; the review confirmed: 870 newly built corpus jobs byte-identical IR); `sh5-admitted` and `sh5-f8` stay; `--dumps` a hard gate with two owned hold-outs; T1–T5 (§30), M1–M5 (§31), H1–H5 (§32); **S3: the memory trigger fired (215–222 MB against 130 MB), so option A (memory work before the board) is under way as SH4-4, streaming the IR first.**

- **SH4b3 and sh4b4-fix merged 2026-12-14** (main fast-forwarded to integ-sh4 ea6cfab: sh4b4-fix 73363a1 and sh4b3 97ad76b merged onto the fixed point, with gate fixes acee118; SELF_HOSTING_PLAN §32.2, §34 (SH4b3, was §30), §35): `dyn` in names and klk's checker (klk/dynobj.kl, `resolve_dyn`, check.kl's DynOutlined block, the dyn closure sites); the standing refusal gate `stages.py fail` (exit, stderr byte-equal, ratchet klk/tools/fail_baseline.txt with reasons and stderr digests; a full sweep fails on unseen entries); H1 structural, H5 transitive; one place-sorted diagnostic list:
  - **the reviews and fix checks**: SH4b3 (~/.cache/kl-sh4b3-review/review.md): 0 BLOCKER, 1 MAJOR (`dyn_traits_in` stopped silently at depth 64 where klc has no cap: a fail-open; now iterative, uncapped), 1 MINOR (an expansive cycle through a dyn coercion builds where base pended: SH2d3's trait_edges), 4 NIT; 21 of 22 mutants killed; fix check approve. sh4b4-fix (the SH4-1/3 + SH4b4/5 review's MAJOR, the missing refusal gate): fix check approve; two gate gaps closed (stderr digests; unseen entries fail a full sweep);
  - **the gates on the integration** (klc-main-4051083): full oracle exit 0, 59,064 comparisons, 0 differ; hir 919,986 functions the same, 0 differ, 0 pending wrongly, 138 pending (all d; **SH4b 0**); pend baseline −45 dyn lines; `fixedpoint.sh --all` holds (comparisons 1–3, checked, -O0, test, dumps); bparts 1-in-16 206 IR / 201 executables identical, klk failed 0; `stages.py fail` 4,468 jobs, 0 new; keepgoing 0 wrong;
  - **decided by Claude, for Graham** (§34, §35): the fail baseline rewritten 3,248 → 2,765 entries; SH4b3's share: 55 tests/fail dyn files move pends → builds (each refused by klc only in SH5's checks: borrow/loans/own, lt2u, f8walk, as the SH4b3 review traced), 4 to other stderr (3 reach mono's "klc bug: a `box` holds a view" because SH5's obligations aren't checked: SH5b), 49 now equal to klc; a stand-in probe that now builds passes keepgoing only with klc's exact IR; stale `klk-stderr` pins removed; supertrait order (unobservable); `Dest.ty` encoding.

- **SH4b6 merged 2026-12-14: SH4b closed** (main fast-forwarded to sh4b6 7e22ffa; SELF_HOSTING_PLAN §36 "SH4b6"): SH4b's dead refusal paths removed (lower.kl `hpend`, mono.kl's `sh4b-dyn` pend, `stage mono`'s pending lines); the lowering's remaining refusal is `lower stand-in` (reached functions the checker left pending d/b2); stages.py `lower`/`mono` fail on any pending line and need klc's IR byte for byte; `--bparts` compares `reg`, `handler`, `vtable`; the t89-family mutants are edge files; BUILD_FLOOR 4,009 identical / 288 refused:
  - **the gate**: the full `stages.py build --exe --bparts` (6,208 jobs): IR 4,009 identical, executables 3,903, **0 differ**, B parts 0 differ; refused 285 (sh5-f8 129, sh5-own 96, sh5-r9 45, d 15); SH4b reasons all 0; `lower` 4,311 identical (164,619 functions, 0 pending); `mono` 4,458 ok, 0 differ; `fail` 0 new; fixedpoint `--quick --dumps` holds; keepgoing 0 wrong;
  - **the review** (~/.cache/kl-sh4b6-review/review.md): approve, 0 BLOCKER, 0 MAJOR, 1 MINOR (787 "klc refuses, klk builds" are SH5's but for 15 jobs of mono's limits, SH2d3's: valid programs past klc's limits, no `--trust` risk), 2 NIT; 32 sampled jobs traced to borrow.rs/loans.rs; 14 stand-in probes reached only through dyn, vtables, handlers, Drop, Display, globals: all refused, none built silently.

### Fixed during self-hosting (KF4)

A klc bug found by the self-hosting work (SH4-4: klk cross-built for the board, SELF_HOSTING_PLAN
§1.7 step 1), fixed on branch `kf4` (from main 8368c7a) under Graham's rule, with a regression
test.

- **KF4: a program with over ~1 MiB of code didn't link for klausscpu-linux.** `klc build --target
  klausscpu-linux klk/main.kl` failed in ld.lld: "InputSection too large for range extension
  thunk". A short call (R_KLAUSSCPU_CALL18, simm18 words) reaches ±512 KiB; lld reaches further
  through a thunk, which it places only between input sections (lld/ELF/Relocations.cpp
  `getISDThunkSec`), never inside one. A Kl program is one module, compiled without
  `-ffunction-sections`, so its code is one `.text`: klk's is about 5 MB with some 53,000 short calls, and a
  call more than 512 KiB from both ends of it has nowhere for its thunk. The largest program built
  before (tests/board.sh's kits) had 742 KB of `.text` with musl's; clang, rustc and the Linux
  userland compile with function sections already. driver.rs now compiles klausscpu-linux programs
  with `-ffunction-sections` (bare metal has had it from the start); the IR is the same, the
  executables differ (each function its own section, laid out in the same order: about 200 bytes
  more `.text`, everything after it moved). klk/build.kl `hosted` mirrors it. **Decided by Claude,
  for Graham to review:** `--lib` for klausscpu-linux (an archive for C) isn't changed; a library
  that large would need the same, from klc or from the C program's link.
  Suite job "klausscpu-linux: a module of over 1 MiB of code links" (generated: `far`, 40,000
  prints, `mid` calling `far`, 40,000 prints; built at -O0, 1.4 MB, not run): main's klc fails
  on the same program generated by hand, KF4's links it.
- **Checks** (kf4 against main 8368c7a, klc-main-4051083; klc ~/.cache/kl-kf4-tmp/klc-kf4, built from 8a00e3b):
  - **cmp**: 3,049 programs, 18,099 builds (main's tree and the generated program): all
    identical (IR and diagnostics), 0 newly refused; run output: the usual 11 (paths.kl's
    addresses, escape_fixes and 9 C-linking guide programs). The flag acts after the IR.
  - **klausscpu-linux executables** (every 6th of tests/run, -O2, main's klc against KF4's): 139
    of 139 differ, `.text` 192–224 bytes longer, everything after it
    moved. So every board executable changes: a full Linux board run (plain and checked kits) is
    owed, scheduled with SH4-5.
  - **the full Linux board run** (2026-12-14, after the merge, main a79a8d0; kits from tests/board.sh
    at a79a8d0, its debug klc, whose executables match klc-kf4's byte for byte on a sample): plain
    2,140/2,140 and checked 2,140/2,140 passed, 0 failed (4 programs `// board: manual`, built and
    not run: ex-display_demo, ex-dyn_switches, ex-reaction, ex-switch_watch). The last full run
    (vbhole 5adf7d4) was 2,098/2,100 with 2 manual. Native and bare metal not run: KF4's flag is
    Linux only, and their kits are unchanged.
  - **klk for the board**: `klc build --target klausscpu-linux klk/main.kl` links (6.2 MB, 1,448
    thunks); klk1 (built by KF4's klc from kf4's tree) builds the same executable byte for byte.
  - **klk** (stages.py build --exe, whole corpus, KF4's klc and klk1): byte-identical IR 3,016,
    differ 0, B parts differ 0, refused 498, failed 0; executables identical 2,944, differ 0.
    fixedpoint.sh `--quick --dumps` with KF4's klc: holds.
  - **suite** (release, through the cargo slot): 406 unit and 15,898 suite tests passed, among them
    the new job (on the board's toolchain; skipped without it or with `KL_SKIP_KLAUSSCPU`).

- **SH4-4 merged 2026-12-14: klk's memory** (main fast-forwarded to sh4-4 e5e7d67; SELF_HOSTING_PLAN §37): klk's peak on klk/main.kl 216 → ~104 MiB at both targets (klc 436 MB), IR byte-identical, the same speed. The peak had been the IR held twice, not the front end (Revision 1's premise no longer held once SH2's bodies were checked). The IR is streamed through an unlinked spill file (klk/spill.kl: `--spill-dir`, else beside a regular `-o`, else `$TMPDIR`, else the current directory; `mkostemps`, unlinked at once, read back with `pread`); the AST is freed after the handler rules, before the bridge; `ExprKind.For`'s data is its own array (expressions 104 → 64 bytes); the B/C/D dumps stream; every write to standard output is checked (a failed or broken-pipe write exits non-zero):
  - **the review and two fix checks** (~/.cache/kl-sh44-review/review.md): 0 BLOCKER, 1 MAJOR (the board's `-o -` spill landed in tmpfs /tmp, RAM: `--spill-dir`), 2 MINOR (a fixed spill name: concurrent builds corrupted the output; a killed klk left its spill), 2 NIT, all fixed; second check: no reader of the freed AST (2,758 files × every mode), no `for` aliasing; MINOR 3 (a failed write to stdout exited 0: on the board a short write into `| sha256sum` would only show as a wrong hash) fixed; NIT 4 recorded (`--keep-going` with mono's cap exits 70, not 3; fails closed);
  - **the gates**: full oracle exit 0 (919,986 functions the same); `fixedpoint.sh --all` holds (s2/s3 102–104 MiB); bparts 1-in-16 206/201 identical; `fail` 0 new; lower 221 identical; keepgoing 0 wrong; spilltest.sh 18 checks; with KF4's klc after the merge;
  - **decided by Claude, for Graham** (§37): option A's next lever (dropping each body's AST) can't free anything in klk's flat AST, so the `for` split instead; NIT 3 (write-then-rename) not done, klc has the same race.

- **SH2d3 merged 2026-12-14: klk's static edges** (main merged sh2d3 e8d9ae6; SELF_HOSTING_PLAN §38): klk/expand.kl ports klc's `params_of`, `call_edges` (with into/try_into's from/try_from edges), `expansion`, `trait_edges`, `operation_edges`, `parts_edges`; all 19 of klc's edge-recording sites; `operation_edges` and `expansion` in pipeline as in check.rs; the bridge fills `index_calls`, `proj_stops`, `lost_at`; `name_dyn_enums` at hook B; E3's mono cap only under `--keep-going` past a refusal. `static_edges` is klc's full set (3,534 on klk/main.kl), fixedpoint's `--dumps` holds nothing out, DUMP_KNOWN is empty; the 17 tests/fail recursion/budget programs get klc's errors (gtraits_budget_cost used to run klk out of memory); the SH4b3 review's MINOR 1 (an expansive cycle through a dyn coercion) fixed. klc: `dump-hir --raw` prints each edge's `undecided` flag (hidden; cmp 18,114 builds, IR and diagnostics 0 differ):
  - **the review** (~/.cache/kl-sh2d3-review/review.md): approve, 0 BLOCKER, 0 MAJOR, 3 MINOR (all gate gaps: 5 of 17 mutants survived every gate, one looping where klc refuses in 0.9 s; `stages.py dumps` exited 0 on differences; the oracle can't see the edges), 3 NIT; 60 probes, every site, exit and stderr byte-identical; no input where klk loops where klc stops (klk 3× faster on klc's own stress case). All fixed: 29 probes in klk/tools/fail-probes/sh2d3r_*, `stages.py dumps` strict (DUMP_KNOWN_AT per program and hook), the `undecided` flag; all 17 mutants now fail a repo gate;
  - **the gates**: klc's release suite; full oracle exit 0 (926,625 functions the same, 0 differ); strict dumps B 1,967 / C 1,151 / D 1,091 the same (+2 known, mono's); `fail` 4,558 jobs, 0 wrong; fixedpoint `--quick --dumps` holds; bparts 208/205; keepgoing 0 wrong; klk's peak 104–105 MiB;
  - **decided by Claude, for Graham** (§38): edges by free functions behind thin wrappers; a pending function keeps the edges it recorded (a subset of klc's: klk can only report a cycle klc also reports); E3's cap kept only under `--keep-going` (`cap-partial-edges`); two hook-D differences (mono's, also on main) listed. **Main's klc is now ~/.cache/kl-sh2d3fix-tmp/klc-sh2d3-56a5acc** (KF4 + the hidden flag): dump gates need it.

- **SH4-5 merged 2026-12-14: the fixed point holds on the board** (main merged sh4-5 360008e; SELF_HOSTING_PLAN §40, renumbered from §38 at the merge): klk built by klk for klausscpu-linux (klk-kc, 6,360,964 bytes, byte-identical to klc's) ran on the KlaussCPU board's Linux and made klk/main.kl's IR with **the same digests as the PC's stage 2 at both targets** (klausscpu-linux b521731b…74ee, x86_64-linux 5c28090d…c321): 10 min 41 s / 10 min 42 s on the board, peak RSS 84.7 MiB, swap 12 → 51–56 MiB (the PC: 1.45–2.42 s, 103 MiB; before SH4-4: identical, 10 min 05 s, 89.9 MiB capped by RAM, ~127 MiB more swap). Within the design's targets (< 30 min, ≤ 100 MB). The stack table on the board (21 inputs): every input passes at the default and at 1.15 × the PC's least stack and dies at 0.85 ×: the board's least stack is within ±15% of the PC's. New klk/tools/board-run.sh (PC side: digests, pack, both board locks per session, `--spill-dir` on /data) and board-stage3.sh (board side: GNU time, swap samples, a watchdog). **Decided by Claude, for Graham**: packing in board-run.sh rather than fixedpoint.sh `--board-pack`; board-run.sh waits up to 3 h per lock (BOARD_LOCK_WAIT). Not done: `klk-kc test` on the board (optional, needs the board's clang), linking on the board.

### Fixed during self-hosting (KF5)

A klc bug found by the self-hosting work (the SH5a0 review's probe
~/.cache/kl-vb-built-review/verify2/p/r/r5.kl, bisected by the reviewer to the LT1+ merge 43646eb),
fixed on branch `kf5` (from main 72d4d4e) under Graham's rule, with a regression test. Not
unsound (klc exited 101 and built nothing), but SH5 ports this code.

- **KF5: klc panicked in `Loans::run` (src/loans.rs 679) on a view struct read through a global's
  raw pointer.** `(**G).src`, `G: *raw *const L`, has no held loans, so loans.rs refuses the use
  (`HeldUnknown`: "klc can't tell what this `L` holds here"). An error carries the loan it is
  about; this one, and the store and flow refusals that find no loan of their own (`held_write`'s
  two and `flow`'s: `unwrap_or(0)`), carried loan 0. In a function with no loan at all, LT1+'s T6
  rewrite (where an error's loan went by a flow) indexed the empty `loans`: index out of bounds,
  exit 101; 951e844 and earlier printed the refusal. A sibling, found by the probes and older than
  LT1+: two such errors in one function (`(**G).src` read twice, or written then read) compared
  their loans' places in `hides`' `mutual` (`site_span`, line 3663): the same panic at 951e844 too.
  With loans, loan 0 was a real, unrelated loan, which `hides` and T6 could mix in. **The fix:**
  `NO_LOAN` (`LoanId::MAX`), the loan of an error about none; `hides` compares loans (`same`,
  `mutual`, `calls`, `dropped`) only when they are real, and T6 returns such an error as it is.
  r5.kl's refusal is 951e844's byte for byte, at the same place; the two-error programs print both
  refusals. tests/fail/held_unknown_no_loan.kl (r5.kl's `one` and the twin `two`; main's klc
  panics on it).
- **Checks** (kf5 against main 72d4d4e, klc-sh2d3-56a5acc; klc ~/.cache/kl-kf5-tmp/klc-kf5, built
  from c513344): the probes (r5.kl and five variations, ~/.cache/kl-kf5-tmp/p): main's klc panics
  on four (679 twice, 3663 twice), KF5's refuses all four, 951e844's on two of them; the other two
  are the same with all three. The release suite, cmp.py over main's tree and
  `fixedpoint.sh --quick --dumps` with KF5's klc:
  - **suite** (release, through the cargo slot): 406 unit and 15,926 suite tests passed, 0 failed.
  - **cmp.py** (klc-sh2d3-56a5acc against KF5's klc): 3,054 programs, 18,117 builds; the only
    difference is tests/fail/held_unknown_no_loan.kl's diagnostics (101 panic → 1 refusal); IR 0
    differ; run output the usual 11.
  - **fixedpoint.sh `--quick --dumps`** with KF5's klc: holds (s2 identical at both targets, dumps
    B, C and D identical).

### Fixed during self-hosting (KF6)

A klc bug found by the SH5b-1 review (its MINOR 1, ~/.cache/kl-sh5b1-review/probes/d3_two_inherent.kl),
fixed on branch `sh5b1` (with SH5b-1) under Graham's rule, with a regression test. Not unsound: the
verdict is the same, only the text of a note changed.

- **KF6: the V-a note "keeps it: an `impl` for it: ..." varied between runs.** viewparams.rs
  `Model::new` kept the inherent `impl`s (by their parameters) in a std `HashMap` and pushed them
  to `owner_impls` in its `RandomState` order, so when an owner has several inherent `impl`s that
  each keep a parameter, the note named any of them: 3 different notes in 12 runs on
  d3_two_inherent.kl. **The fix:** a `Vec` records the keys in first-seen order (over the
  functions) and `owner_impls` is filled from it; the fixpoint doesn't depend on the order, so no
  verdict changes. klk's port (SH5b-1's Decision 3) already used this order.
  tests/fail/viewparams_inherent_order.kl: three inherent `impl`s of `W<T>`, each keeping its
  parameter (`box`, `size_of`, `[dyn]`); the diagnostic names the first.
- **Checks** (KF6's klc ~/.cache/kl-sh5b1-tmp/klc-kf6, from 01eef7e, against main's
  klc-sh2d3-56a5acc):
  - **suite** (release, through the cargo slot): 406 unit and 15,929 suite tests passed, 0 failed.
  - **cmp.py**: 3,057 programs, 18,126 builds, 18,125 identical; the one difference is the new test's
    diagnostic; IR 0 differ; 0 newly refused; run output the usual 11.
  - **klk** (SELF_HOSTING_PLAN §39): `stages.py fail` 0 new, 0 wrong; `build --every 16 --bparts
    --exe` 0 differ; `fixedpoint.sh --quick --dumps` with KF6's klc holds; keepgoing 0 wrong.

- **SH5b-1 merged 2026-12-14: klk's call-only and view-parameter checks** (main merged sh5b1 d5fa9e0; SELF_HOSTING_PLAN §39): klk/callonly.kl (`analyse`, `impls_keep`, `check_obligations`, `closure_helps`) and klk/viewparams.kl (the Model, rules 1'/2', the judges, the greatest fixpoint, `met`/`why`, `check_views`, `mixed_in`, `rule_instance_why`), ~3,950 lines; check.kl records J's and V-a's obligations; mono's mixed rule and `rule_instance_why`; the bridge's `sh5-obligations` refusal removed; `pending check sh5b-skipped` when any function pends. 48 tests/fail programs now get klc's errors (fail baseline 2,714 → 2,570):
  - **the review** (~/.cache/kl-sh5b1-review/review.md): approve, 0 BLOCKER, 1 MAJOR (3 of 20 mutants accepted programs klc refuses and passed every gate: the reviewer's p43–p45 are now tests/fail/viewparams_*), 2 MINOR (klc's HashMap order: KF6; the deepest recursion on a 6,000-long method chain 8.4 → 10.9 MB, fine at the default), 5 NIT; the port one for one with klc's, 67 of 70 probes byte-identical (3 expected pends);
  - **the gates**: full oracle exit 0 (926,625 functions the same, 0 pending wrongly); `stages.py build --every 1`: 3,247 IR identical, 0 differ, **0 false refusals**; `fail` 4,570 jobs, 0 wrong; fixedpoint `--quick --dumps` holds; bparts 206/203; keepgoing 0 wrong; klc's release suite (KF6) 406 + 15,929;
  - **decided by Claude, for Graham** (§39): skip these passes when any function pends (the program exits 3); `stmt_lo` not recorded; `owner_impls` in first-seen order (klc too since KF6); `closure_helps`' `all_written` flag; the size (3,950 lines, past the ~2,500 report point).

- **d1fix merged 2026-12-15: closures in array lengths** (main fast-forwarded to d1fix b0efc34): klc's `array_len` checks each length with a fresh FnChecker, so a closure inside an array length becomes a function `.{closure#0}`; klk pended any closure with an empty key, never made it, and every later function id shifted (found by the SH5b-1 review's probes d1_arraylen/d1_generic_arraylen, the only full-oracle differences on main). check.kl now makes an array length's closures (`in_len`, `array_len_ck`), carries signature-length closures from names through `Pre`, and keys a pending function's array-length closures as klc does. hirform.py pairs same-named closures in id order (**decided by Claude, for Graham**). 10 `d1fix_*` edge files. Gates: full oracle `--coverage-exit` exit 0 (59,913 comparisons, 0 differ; hir 940,288 functions the same; ratchet c 0, d 71); `fail` 0 wrong; fixedpoint `--quick --dumps` holds; keepgoing 0 wrong; frames unchanged.

- **SH5a0 merged 2026-12-15: the SH5 harness** (main merged sh5a0-fix 02b13e0; SELF_HOSTING_PLAN §41): klc's hidden `--sh5` section of the raw dumps (no IR or diagnostics change: cmp 18,105 builds 0 differ; klc's suite); klk/tools/sh5.py's `own`, `views` and `verdict` forms over a 36,914-probe corpus plus the repo (43,130 jobs; shared cache ~/.cache/kl-sh5-corpus/, newest complete picked); `klk check` (never exits 0 until SH5h); KNOWN, the R3 floors and **klk/tools/sh5-ratchet.txt** (every refused-by-both job and every excused front-end diagnostic listed, checked on every run, samples included; job counts per directory); `pending-item`/`pending-pass` lines checked against real items and klc's tags; the klk misses it found (closures in top-level `var`s and handlers; contexts through handler closures; two message texts):
  - **the built review and two fix checks** (~/.cache/kl-sh5a0-review/review.md): 1 BLOCKER (the forms dropped jobs silently from any other checkout: all 6,205 repo jobs vanished, exit 0), 2 MAJOR (the own form had no ratchet; any pending line excused every missing error), 6 MINOR, 4 NIT; first fix check: 3 new MINORs (klk could pend its way out of refusing on samples; a short checkout passed; `item_ok` too loose; unbacked pass pends); second: G1 (`sh5b-skipped` excused unlisted errors). All fixed; every mutant of the three rounds caught (accept, drop, pendown2/3, dropctx/2, sh5bkeep/2, ownsilent, BUILT moves, short checkout, cut corpus);
  - **the gates**: the verdict form over the whole corpus from a `git archive` copy: 43,130 judged, **UNSOUND 0**, 9,207 equal, refused by both 4,484 (all listed), front-end pending 0; full oracle exit 0 (59,933 comparisons, 0 differ); `fail` 0 wrong; fixedpoint `--quick --dumps` holds;
  - **decided by Claude, for Graham** (§41: decisions 1–18): see DECISIONS_FOR_GRAHAM.md.

- **SH5a1 merged 2026-12-15: klk's borrow graph** (main fast-forwarded to sh5a1 6a4ca9d; SELF_HOSTING_PLAN §43): klk/graph.kl ports borrow.rs's `Builder` whole (38 event kinds, the builder's errors and helpers), cfgdump.kl, ownstage.kl (`klk stage own --given classes,runs --only cfg`), instreg.kl (`fill_call_regions`, `inst_regions`), holders.kl's `through_f8`/`r9_root`, hirio's `sh5` records, the bridge's `lt_leaves`; drops.kl on graph.kl and cfg.kl retired; `BUILT = 'SH5a1'`. A function whose graph carries a Builder error pends `sh5-graph-error` (exit 3) until SH5a2 prints klc's ordered list:
  - **the review and fix check** (~/.cache/kl-sh5a1-review/review.md): 0 BLOCKER, 1 MAJOR (the Builder's errors were ported, then thrown away: `klk build --trust` built 99 tests/fail programs klc refuses in the Builder; now refused, sites `a1`, M09/M14 caught by `fail`), 3 MINOR, 3 NIT; fix check approve. The graph port faithful; the printer covers every `Cfg` field; size from verbosity, not duplication (klk +7,700 net lines);
  - **the gates** (after merging main b03c18e): `own --only cfg` over the whole corpus **2,527,032 graphs equal, 0 differ** (15 pend interim-classes, SH5c's); verdict UNSOUND 0, refused by both 4,484 all listed; drops 4,472 ok, 0 differ; full oracle 0 differ; `fail` 0 wrong; fixedpoint `--quick --dumps` holds;
  - **decided by Claude, for Graham** (§43.3, §43.6): classes at a run (first class before its first run, the final after its last, pend between); refusing by pend for Builder errors until SH5a2; the `confine_at` site key.

- **SH5f1 merged 2026-12-15: F8 and R9 walks, recursive views** (main fast-forwarded to sh5f1 52e897b; SELF_HOSTING_PLAN §42): klk/f8walk.kl (F8's walk, filling the records the graph reads), r9walk.kl (R9's walk), recviews.kl (`recursive_views`) run in `klk check` and `klk build`; the bridge's `sh5-f8` refusal and the early `sh5-r9` pend are gone; `KLK_BUILD_PASSES` in sh5.py (a `builds` job klc refuses in a ported pass is WRONG, never a baseline entry) plus the **a1 site rule** (a klc error in pass `borrow` at a site of group `a1` makes a klk build WRONG; the a1 mutant: 159/159 jobs WRONG):
  - **the review** (~/.cache/kl-sh5f1-review/review.md): approved; three new tests (sh5f1_f8_swap_never, sh5f1_f8_return, sh5f1_r9_str_holders);
  - **the gates** (after merging main 7d0cbc0): views over the whole corpus equal (f8, f8_fn, closures, lt_leaves, t_outlives, r9_walk, f8walk 38,603 jobs; recursive_views 43,086); verdict UNSOUND 0, refused by both 4,496 (12 more, now refused by klk's recursive_views as by klc); full oracle 59,982 comparisons 0 differ; `fail` 0 wrong (baseline 2,561 → 2,396); drops 0 differ; fixedpoint `--quick --dumps` holds;
  - **decided by Claude, for Graham** (§42, §42.6): `KLK_BUILD_PENDS` (`f8_fn`) removed at the merge, since SH5a1's graph handles F8: F8 programs are judged like any other (graph errors pend; loans' errors are SH5a2's, waived by `--trust` until then: 60 `builds` entries); sh5-r9 removed early; the drops pend every `f8_fns` function (superseded at the merge).

- **SH5a2 merged 2026-12-15: loans' base, Moves, own.rs's run** (main fast-forwarded to sh5a2 cec6f3a; SELF_HOSTING_PLAN §44): klk/moves.kl (`Moves`, `overwrites`, `escape_warnings`), klk/loans.kl (State, the join, liveness, the fixpoint, `step_inner`'s base arms with LH and KF5's NO_LOAN, `conflicts`, `report`, `drop_report`, `next_use`, `across_call`, `returned`, `hides` and the cycle rule), holders.kl's own.rs `run`, `check_with`'s pass 1 and dedup, `held_value_gates` (`+ 'a`/`'static`), `hidden_names`; `klk check` and `klk build` give klc's ordered list (builder, moves, loans, escape, overwrites) and refuse on it (`sh5-graph-error` only in `klk stage drops`); graphs pend whole on the first later group among their events; R9/F8 walk errors skip only borrow, as check.rs; `BUILT = 'SH5a2'`, KLK_BUILD_PASSES + `base` on borrow, `builds_covered` per diagnostic:
  - **the review and fix check** (~/.cache/kl-sh5a2-review/review.md): 0 BLOCKER, 1 MAJOR (`own_where_note` on the whole type, not the parameter), 5 MINOR (buildscheck.py proved nothing; memory; the verdict form unchecked order and whole-pass group, which then found a `run_checked` bug; corpus gaps incl. an unsound mutant M24; `held_text`), 8 NIT; fix check approve, every mutant dies;
  - **the gates** (after merging main d175d8a): whole corpus own-diags 2,515,151, fn-diags 2,079,248, pre-diags 401,887, nocls-diags 124,808 equal, 0 failures; verdict UNSOUND 0, refused by both 4,496 → **6,646**; views 0 failures; full oracle exit 0; fail 0 wrong (baseline 2,396 → 1,825); build sample byte-identical; fixedpoint holds;
  - **decided by Claude, for Graham** (§44.3: decisions 1–7): own.rs's 8 heads regrouped to base by condition; `mixed_inst`/`recursive_views_inst` pend lt2u; R9 closure structs; KLK_BUILD_PASSES exception per diagnostic; NIT 8 (build excused by check's whole-pass pends; backstopped by the own form) open;
  - klk/main.kl's peak 120.3 / 121.0 MiB (source growth; SHM1 in flight).

- **SHM1 merged 2026-12-15: klk's memory on its own source** (main fast-forwarded to shm1 0b34ed4; SELF_HOSTING_PLAN §45): klk's peak compiling klk/main.kl **~121 → ~100 MiB** at both targets, outputs byte-identical, no time cost. The AST's expressions in 4 MiB chunks, each function body released once checked, a chunk's pages given back with `madvise` (whole pages strictly inside, so never the allocator's or another object's); a released body read panics; the rest of the AST dropped in `front` (every command; later passes read the HIR or marks taken before the drop); the globals' IR to the spill file:
  - **the review** (~/.cache/kl-shm1-review/review.md): approve, 0 BLOCKER, 0 MAJOR, 2 MINOR (only klk/main.kl ever dropped a chunk; document the AST drop), 3 NIT; 928 padded-probe runs and 3,256 runs of a 16-expression-chunk klk identical; madvise rounding safe on glibc and the board's musl (64 KiB pages, MADV_DONTNEED 4);
  - **new standing gates:** `stages.py chunks` (hidden `KLK_EXPR_SHIFT`, every form the same at 16-expression chunks); fixedpoint.sh's **peak ratchet** (stage 2 ≤ klk/tools/peak-ceiling.txt, 110 MiB, and chunks must be given back);
  - **the gates:** full oracle 0 differ; fixedpoint `--quick --dumps` and `--checked` hold (leak check 0); build sample identical; fail 0 wrong; own/verdict samples UNSOUND 0;
  - **not done:** the board stage-3 run (the agent's board command was refused by the permission check; waits for Graham);
  - **decided by Claude, for Graham** (§45.5): no checker code may read a checked function's AST body; the `madvise` C call; glibc's mmap threshold left alone (13 MB on the PC; `mallopt` absent on musl); further levers not taken (other arenas ~9 MiB, HIR `Expr` 80 → 64 bytes ~6 MiB, source text 6.3 MiB).

- **SH5b-2 merged 2026-12-15: loans' TH half; SH5b closed** (main fast-forwarded to sh5b2 728df54; SELF_HOSTING_PLAN §46): klk/loans.kl +2,313 (State's facts, `eloans`, `taint`, `inh` with their join and the cut to live variables; `th_dead`, `th_direct`; every `parts_step` arm; `fire`; `apart_elems`, `apart_captures`, `apart_elem_assign`, `leaf_store`); the last J/V-a records in klk's `--sh5` section; a V-a bug fixed (viewparams/callonly read a type's parameters as generic.rs's `params_of`, not through a dyn's trait arguments); `BUILT = 'SH5b'`; th/j/va in KLK_BUILD_GROUPS:
  - **the review** (~/.cache/kl-sh5b2-review/review.md): approve, 0 BLOCKER, 0 MAJOR, 1 MINOR (three TH arms no gate reaches yet — Made's common facts, an inexact Part's sub-holder facts, LD77's in-leaf rule — all inside vb/lt1-pending functions: tests owed by SH5c), 3 NIT; two independent line-by-line reads found no difference; 23 mutants, 17 killed; klk check faster than klc on TH stress probes;
  - **the gates** (after merging main 3f3077a): whole corpus no pending th/j/va/cc/e; fn-diags 2,372,784 and own-diags 2,515,315 equal, 0 differ, UNSOUND 0; refused by both 6,646 → **9,709**; views all records equal; fail baseline 1,825 → 1,333; full oracle exit 0; fixedpoint with the peak ratchet holds (102.6 / 104.8 MiB);
  - **decided by Claude, for Graham** (§46.2): Made/Valid/Part without a narrow are TH's events (Part with a narrow pends lt1); LT-S's `leaf_store` here; ParamPart stays lt1; the verdict form doesn't judge text in a pass klk pends whole on lt1x/lt1p (only LT1+'s notes differ, checked on the whole corpus); `stmt` masked in the new records.

- **SH5h-1 merged 2026-12-15: mono's instance checks** (main fast-forwarded to sh5h1 5ffd1eb; SELF_HOSTING_PLAN §47): klk/instcheck.kl (`Shapes`, `set_call`, LD636, G4's marks, plainargs' `identity`; own.rs then borrow's ported passes on the instances, pending per group as `run_checked`), klk/mono.kl (`reach`, `admitted_instances`, `lt2u_admitted`, `backstop`, `unaccounted`, `check_instances` with inst_regions/own_instances/lt2_reached, klc's order and `has_errors` guards; `mixed_inst` after them); the C/D dumps' `inst_regions` and `own_instances` (the 9 + 2 dump differences of §45.4 gone); two bugs the masked mono form hid (`klk stage mono` read no J/V-a verdicts; `texts_lib` empty); stages.py's `mono` form unmasked (a missing lt2u.rs refusal beside a pend is UNSOUND; pends excused per pended function; the `routes` check pins `unaccounted` with a doctored dump); SH5e's mono half moved here (SH5e = R9's closures only):
  - **the review** (~/.cache/kl-sh5h1-review/review.md): port faithful line by line; 1 MAJOR (the mono form let klk drop a Shapes/set_call/LD636 refusal whenever anything pended: mutant R03 passed), 5 MINOR, 4 NIT; all fixed; 7 probes into tests/fail;
  - **the gates** (after merging main 662c841): mono form whole corpus 42,023 jobs **0 differ, UNSOUND 0**; verdict exit 0, refused by both 9,710; fail 0 wrong (baseline 1,333 → 1,210); dumps B/C/D 0 differ; full oracle exit 0; fixedpoint holds (105.1 / 106.5 MiB);
  - **decided by Claude, for Graham** (§47.4): SH5e's mono half here; the instances' borrow check pends program-wide on any HeldWrite/Flow graph or F8 program (sound, over-pends: klc's final xpart lives only in a B dump); `klk check` still stops at hook B (mono in check is SH5h proper).

- **SH5c, KF7, SH5d, SH5g, SH5f-2 merged together (2026-12-15, main a8e01f3; SELF_HOSTING_PLAN §48,
  §49, §50, §51, §53).** klk now ports V-b's held classes (SH5c), LT1/LT1x's regions, split values,
  cross/xpart and pass 2 with the instance driver (SH5d), LT2x/LT2w (SH5g) and LT1+'s flow passes
  (SH5f-2); nothing pends at the loans or in the builder anywhere in the corpus. KF7 (klc): a returned
  view's held class is judged against its source parameter's entry (`ret_class`), fixing klc's
  HashMap-order nondeterminism (d3a/d3b refused in 5 of 12 runs before). Reviews: SH5c, SH5g,
  SH5f-2, SH5d, and the integration (~/.cache/kl-{sh5c,sh5g,sh5f2,sh5d,sh5int}-review); every MAJOR
  fixed (the trust paths now run the flow and xpart checks on the known set; the reviews' probes are
  tests). Gates on the merged head: whole-corpus own, graph and views forms 0 differ; verdict 0
  UNSOUND, refused by both 20,214 -> 25,007; mono 0 differ (27 instances pend lt1p, decision §53.2);
  fail baseline 1,210 -> 4; oracle clean; fixed point holds, peak ~109 MiB. Left for SH5: SH5e
  (r9_walk, lt2), SH5h (lt2u, `--trust` removed, instance flow passes, final verification). A
  second klc nondeterminism (held_classes' `callees` HashMap: dump order only) is a KF candidate
  (§48.4).

- **SH5e merged (2026-12-15, main f03ede1; SELF_HOSTING_PLAN §54).** R9 (closures numbering, `r9_args`,
  `r9_walk`, R9H) turned out to be ported already by SH2c2, SH4-2, SH5a1 and SH5f1; SH5e re-checked
  r9walk.kl against plainargs.rs line by line, made r9_walk pend on `front` (not printed after a
  front-end refusal, as f8walk), set the ratchet's BUILT to SH5e (lt2 closed), and added two
  tests/fail probes for arms the corpus missed. Gates: every whole-corpus form 0 differ / 0 UNSOUND;
  refused by both 25,009; views' 4,483 r9_walk pends gone; 13 of 16 mutants killed (E02 unreachable,
  E11/E16 equivalent). Reviewed by the coordinator (11 Kl lines). Left: SH5h.

- **SH5h-2 merged (2026-12-16, main e773303; SELF_HOSTING_PLAN §55).** Nothing pends anywhere: the
  instance check runs klc's flow passes on instances (`check_funcs`); `klk check` runs past hook B to
  hook D (drops' plans, mono seeded with xpart and flowing, the handlers' rules where klc's check.rs
  640-655 runs them); exit codes 0/1/3/2; klk tells klc's library texts as klc's `in_library` does
  (`lib_texts`; klc question §55.6, in KF8). Review: 0 BLOCKER, 1 MAJOR (handlers' rules after mono:
  a different diagnostic set), 2 MINOR, 1 NIT, all fixed, 5 tests. Gates: verdict 0 UNSOUND, refused
  by both 25,356 = every klc refusal, nothing pending; mono 0 differ; fail 0 wrong; oracle clean;
  `klk check klk/main.kl` exit 0 at both targets (verdict accept). Left: SH5h-3 (`--trust`/E2 removed,
  the fresh final verification).

- **KF8 + KF8b merged with klk following (2026-12-16, main 8f5a945; SELF_HOSTING_PLAN §56, §56.1,
  §56.2).** KF8 (klc): borrow.rs `held_classes`' `callees` is a BTreeMap, so `--sh5`'s classes reruns
  have one order (fx2.kl varied 10:10 in 20 runs); klk's order already matched. A compiler-driven scan
  of all 124 HashMap/HashSet iterations in src/ found one other output-order site (lsp.rs
  `publish_dirty`, now sorted). KF8b (klc): `in_library` reads a per-text flag from the module
  (`builtin || own_library`) instead of comparing texts with the embedded library, so a blanked
  library still counts and the `collect` mono error stays at the program's call (only corpus probe d3
  moves). klk follows: `lib_texts` as klc's `texts_lib`; hirio's `load_texts` tells library files by
  path and text (`dump_lib`). Gates: release suite 0 failures; cmp.py 0 newly refused, IR 0 differ;
  fail 0 wrong; own/verdict samples clean. The sh5 cache's d3 dumps are stale until the cache is
  rebuilt (SH5h-3's fresh cache does).

- **SH5h-3 merged: SH5 COMPLETE (2026-12-16, main 64d694e; SELF_HOSTING_PLAN §57).** Trust mode is
  gone: `--trust` is an error (exit 2); `klk build` refuses (exit 3) on any pend exactly as `klk check`
  judges. Part 1 review: 0 BLOCKER, 0 MAJOR, 3 MINOR (harness: build/dumps tolerated klk refusals,
  mono form's deleted helper, the mutant judge), all fixed before the verification. **The fresh final
  verification** (fresh klc cache klc-main-7dbe4b3, 43,215 jobs incl. 36,914 probes): own, graph,
  views, verdict, drops, mono all 0 differ / 0 UNSOUND / nothing pending; refused by both 25,356;
  klc's suite through klk: 6,304 builds, IR identical 4,324, 0 differ, klk refuses nothing klc builds
  and builds nothing klc refuses, executables identical; dumps 0 differ; site review 233/233 checked;
  oracle clean; frames and stack table pass; `klk check klk/main.kl` accept at both targets; fixed
  point holds, and the checked fixed point holds under `ulimit -v 24000000` (§57.7: 45.5 M
  allocations, leak check 0). The board run with full checking holds (§58.9: 23 min 18 s per target).

- **SH5m merged (2026-12-16, main ad14ee0; SELF_HOSTING_PLAN §58).** The design's seeded ownership
  mutants of tests/run (§2.3): klk/tools/ownmut.py, 12 kinds (the design's six plus ret_local,
  move_loop, rw_shared, free_twice, reorder, capture), deterministic. Gate `stages.py ownmut` (seed
  5058, 9,418 mutants, 8,861 kept, 3,173 refused with 54 distinct first errors): klk check and klk
  build equal klc on every job (exit, stderr byte for byte, IR) at x86_64-linux and a klausscpu-linux
  sample; seeds 7 and 11 (21,048 more) also 0 differences; baseline empty. No klc bug: 5,431 accepted
  mutants run `--checked` with no use after free or double free. Five `check_use` sites reached for
  the first time; 50 tests/fail/sh5m_*.kl.

- **SHM3 merged (2026-12-16; SELF_HOSTING_PLAN §59).** Board self-compile speed, quick wins only (Graham: the board self-compile is a one-off proof; normal work cross-compiles). Finding: the board's stage 3 is CPU-bound (user ~92% of wall; drops ~52%, lower ~27%); the old "swap peak" counted the system's swap cache. Changes, all byte-identical: `Bd` caches `lt2x_now` and a sticky `any_vs`; hir walks share scratch stacks; in-place `s_add_all` (precondition: both sorted, documented) at 28 union sites; `Bd.lv` in-place pool reads at 33 loans sites; lower.kl prescan reads each spill run once (falls back to the read-back if a run doesn't end in `\n`); board-stage3.sh reports klk-kc's own swap/CPU/major faults; opt-in `board-run.sh --oldmalloc`. Board stage 3: 23m04s → 21m18s (default) / 20m20s (`--oldmalloc`) per target; digests identical. Opus review: 0 blocker / 0 major, 1 minor + 4 nits, fixed in 5303dd2 except the untested `same_heads` fallback (recorded). Closed; no further board speed work planned.

- **KF9 built (2026-12-16, branch kf9; SELF_HOSTING_PLAN §63).** The Fable review's C1–C3 and
  usage finding. C1: klk runs on a thread with klc's stack and height limit (no SIGSEGV under a hard
  8 MB stack; 16,384 terms as klc). C2: containment by components and one layout per struct in each
  size/layout loop, in both compilers (4,000 nested structs 13 s → 0.03 s). C3: a match's coverage
  check without quadratic copies, in both, and klk's cover without needless expands and sorts (8,000
  arms 6.3 s → 0.21 s in klk, 2.6 s → 0.14 s in klc). klk's usage lists its commands. Output
  unchanged. KF9b: a stack overflow both compilers had (`owns` on a struct holding itself, before
  the containment cut) fixed in both, and a klk-only division by zero in wide.kl's `mul_add` (a
  size past 2^64 times a small count), both found by the random graphs.
  KF9d: C2's pass-long layout memo was cleared slot by slot at every outermost layout (+9%
  instructions on klk's self-compile, most of §63.7's board +7%); now under main's klk
  (SELF_HOSTING_PLAN §63.8; KF9c, the main stack, was reverted after review: §63.9). After the
  review (§63.9): KF9e, a struct's instance that holds itself (`W<u8>` of `struct W<T> { w: W<T> }`)
  overflowed both compilers' `too_large`, in main too; now cut. KF9f, `owns`' busy marks a flag per
  id; KF9g, klk's lowering keeps the layout memo (6,000 nested enums 14.6 s → 0.06 s).

- **KF9 merged (2026-12-16; SELF_HOSTING_PLAN §63).** The Fable standalone review's defects, fixed in both compilers where shared: klk on klc's 256 MB thread (no SIGSEGV under a hard 8 MB stack; the main-stack shortcut KF9c was reverted after review), linear struct containment (iterative Tarjan, recompute after a cut) with a layout memo per pass, match coverage without quadratic copies, klk's usage text; KF9b `owns` cycle guard (now a flag per id, KF9f) and wide.kl's divide by zero; KF9d/g layout memo cleared lazily and kept through lowering (klk's self-compile 34.67 G -> 33.33 G instructions); KF9e struct instances cut in containment (a self-holding instance used to overflow every compiler). Board fixed point holds. Opus review: 3 majors, fixed. Deliberate output change: programs whose struct instance holds itself are refused instead of crashing.

- **SH6a0 merged (2026-12-17; SELF_HOSTING_PLAN §61).** SH6's oracle and harness: klc's hidden outputs (`--fixes`, `dump-ast --roles`, `dump-ide`, the LSP session log/replay/fault injection incl. `write:` faults, `KLC_TEST_CAPTURE`, `doc --markdown`), klk/tools/sh6.py (~19 forms, session generator, sites map keyed `KIND/FILE:FUNCTION#K`, `sites --count` as a gate), imported tests/lsp/sessions, tests/fmt, tests/doc/md. Every form klc-vs-klc 0 differ; a failure on both sides is a harness failure, not agreement. Opus review 1 blocker (46 corrupt imported sessions) + 6 majors, all fixed; every reviewer fake now caught (§61.5). The 10:12 OOM of 2026-12-16 was the `test` form capturing two UART-polling programs' endless output: outputs are now capped files.
- **KF10 candidate (found by SH6a0's fix-up):** klc's find-references misses uses that rename does rename: a struct named in a view type with lifetime arguments (`*Two<'a, 'b>`) and uses through a program's own module (11 renames in 10 programs, listed as `RENAME_REFS_KNOWN` in sh6.py). Fix in klc, and in klk's server when SH6f/g port it. **Fixed by KF10** (SELF_HOSTING_PLAN §69): references narrows each use to the name's token as rename's `occurrences` does, and adds a struct's `impl` headers (an `impl<'a> L<'a>` header, which the index doesn't record, was a twelfth); `RENAME_REFS_KNOWN` is empty and the props form's rename check passes klc against klc. klk's server has no references yet: SH6f2 ports the fixed one.

- **SH6a merged (2026-12-17; SELF_HOSTING_PLAN §62).** New library modules `fs` (read_dir, lstat, rename, chmod, fchown, readlink, exe_path, `io_text` with Rust's "… (os error N)") and `child` (Command with piped fds, env, process group; spawn, poll, try_wait, kill, read_exact), klrt.c helpers, both compilers' library lists (libc names in `PROCESS_LIBC`, as SH0), klk's testrun.kl off coreutils onto `child`. Opus review: 1 major (env changes not last-wins), fixed with the minors; `Child.wait/try_wait/kill` take `var self` as Rust's `&mut self`. Gates: no existing program's IR changes; fixed point holds on the merged tree. **Pending:** the fs/child library tests natively on the board (awaits Graham's OK).

- **SH6d merged (2026-12-17; SELF_HOSTING_PLAN §64).** klc's doc tools in Kl (~7,900 lines): markdown.kl, docb.kl (generated), doc.kl, dochtml.kl, doctest.kl, docmain.kl, docfs.kl, run by `klc-tools`. md/doc/doctest forms 0 differ over the corpus (doc 4,958 jobs incl. every tests/fail program; doctest 21 jobs covering every outcome, each job in its own directory with the tree compared). Opus review: 1 blocker (`test --doc` wrote and deleted `doctest_K.kl` beside the source) and 3 majors, all fixed: examples are now built in memory through klk's own pipeline as klc does (klc-tools contains klk's back end), closure notes only for programs the whole check accepts, klc-tools on the big stack. Pending: `test --doc --checked` (refuses until SH6c merges).
- **KF11 candidate (SH6d fix-up):** klc's `run_limited` starts a doc example before converting `--timeout`, so `klc test --doc --timeout 1e305` panics and leaves the example running (an orphan spun at 100% CPU for 1.5 h on 12-17). **Fixed by KF10** (SELF_HOSTING_PLAN §69): the command line takes a time a `Duration` holds (under 2^64 s) for `test` and `test --doc`, refusing more with its usage error, and `run_limited` converts before the spawn (past a `Duration`: no limit). klk's testrun.kl (under 1e300) and doctest.kl (any finite) take klc's bound.

- **SH6b merged (2026-12-17; SELF_HOSTING_PLAN §66).** klc's formatter in Kl (klk/klfmt.kl, a faithful port of fmt.rs), the parser's roles (`parse_with_roles`; plain `parse` unchanged), klk/unicode.kl (generated; identical to Rust on all 1,112,064 scalar values, `klk/tools/unicode_check.sh`), and klk's dispatch of fmt/doc/lsp/gen-board/`test --doc` to `klc-tools` as a child (parent-death signal, signals re-raised). `klk/tools/build-tools.sh` builds the pair with a BUILD-INFO that sh6.py checks. fmt/fmt-mut/roles/props(fmt) 0 differ. Opus review: 1 major (output order) and 8 minors, fixed. Ratio 1.5 Kl lines per Rust line (design assumed 2.1).
- **KF12 candidates (SH6b fix-up):** klc panics (exit 101) when writing to stdout fails in `fmt --check`/`--diff`/`--help` (EPIPE, ENOSPC), and on a non-UTF-8 argument (`std::env::args`). klk exits 1 quietly / handles it. **Fixed by KF10** (SELF_HOSTING_PLAN §69): in both compilers a failed write of a command's output to stdout ends it with exit status 1, saying nothing (usage, fmt, `build -o -`, `test`, `test --doc`, doc, gen-board, `doc --markdown`); klc reads `args_os`, files as given and the rest with U+FFFD, and klk shows arguments as klc does. Left (§69.4): the hidden dumps (`dump-ast`, `dump-hir`, `dump-ide`) still panic in klc on a failed write (klk exits 1: quietly, or saying so for `--dump-at`), and klc reads their and `lsp`'s arguments with U+FFFD where klk reads them as given.

- **SH6c merged (2026-12-17; SELF_HOSTING_PLAN §65).** klk's `-g` (debuginfo.kl; `!dbg` attached when a function's text is finished), `--checked`, `klk run`, `KLC_HOST`, klc's command line and usage verbatim, and genboard.kl in klc-tools (~3,050 Kl lines). buildg 11,456 / cli 237 / test 1,148 jobs 0 differ, stages build (no flag, --checked, -g) 0 differ; also SH6b's and SH6d's forms 0 differ on the merged tree. Opus review: 1 major (`test --checked` didn't turn on the leak check), fixed, with a gate case that catches it. `test --doc --checked` now works (SH6d's pending item). Left out of buildg: `--checked` at klausscpu-none and with `--lib` (compared once by the review, 0 differ).

- **SH6a's library tests on the board (2026-12-17, Graham's OK):** tests/libtests/fs_tests.kl and child_tests.kl turned into programs (mk_board_prog.py) and run natively under the board's Linux: fs 11 of 11 pass; child 17 of 18 pass, 1 skipped (`environment_as_getenv_sees_it` needs `printenv`, which the board's busybox lacks). Two test-only changes were needed for the board, not library bugs: `want` compares only the "(os error N)" part (musl words strerror differently: "No child process" vs glibc's "No child processes"), and `poll_waits_for_events` sleeps 1 s (busybox `sleep` takes whole seconds). **Done (branch `libport`, 2026-12-17):** both library tests are portable now and pass unchanged on the PC (klc, klc --checked, klk) and on the board (fs 11 of 11, child 18 of 18, nothing skipped): the "No child process(es)" errors are checked with `want_either` (glibc's or musl's wording), `poll_waits_for_events` sleeps 1 s, and the environment test asks `sh -c 'echo "${KLV-unset}"'` instead of `printenv` (unset and empty still differ).

- **SH6e merged (2026-12-17; SELF_HOSTING_PLAN §67).** klc's IDE recording in klk's checker: ide.kl, dumpide.kl, 151 hook sites (hover, references, definitions, held results, borrow build notes), all 125 quick-fix sites, `Files.context`, a scanner filling klk's column of the site map, and `pipeline.ide_begin`/`ide_end` for repeated analyses in one process (the server must call them). ide 43,712 / fixes 83,993 jobs: 1 differ each (z50, klc's quirk, fixed on kf10); onoff 0; klk reaches 285 of 291 places (6 allowed). Full `stages.py build` 0 differ. Recording costs 42 MB (was 104) when only the server records. Opus review: 0 blocker, 0 major, 6 minors, all fixed.
- **Memory ceiling nearly reached (SH6e, 2026-12-17):** the fixed point peaks at 118,588 / 119,580 KiB against the 120,832 KiB ceiling (~1.2 MB, ~1,100 lines of klk/main.kl). The board self-compile is a one-off proof (Graham, 12-16), so the plan is to raise the ceiling when a step crosses it rather than spend work on memory; moving dumpide.kl into klc-tools is the alternative.

- **SH6c on the board (2026-12-17):** klk built for klausscpu-linux, running natively on the board: `build --emit-ll` with `--checked` and with `-g` gives byte-identical IR to the PC klk and klc on 6 tests/run programs (for `-g`, after normalising DIFile's `directory:`, the cwd); `klk run` and `run --checked` give identical stdout, stderr and exit (panic 101 included) on all 12 runs, 49–59 s each on the board (build + clang link + run; clang found at /opt/llvm/bin); `klk test --checked tests/klctest/checked.kl` matches klc (the leak failure reported). Report ~/.cache/kl-board6c/report.md.

- **SH6f1 merged (2026-12-17; SELF_HOSTING_PLAN §68).** The language server's foundation in Kl: json.kl, the server loop (framing, batching, document store with UTF-16 edits, diagnostics, formatting, documentSymbol), super.kl (the supervisor: `klc lsp` runs `klc-tools lsp --worker`, relays, keeps a compacted log, restarts a dead worker, serves a crashing document as failed as klc's `catch_unwind` does), analysis on SH6e's recording front end (`ide_begin`/`ide_end`, `Files.context`). lsp 6,772 / lsp-live 678 / fault 520 / batch 297 (judged against `klc lsp --replay`) / stress 3: 0 differ, with unported methods masked (`--mask`). Opus review: 2 majors (several poisoned analyses; recovery paths ungated), fixed with late/two-death/crash fault specs and the batch form. klk's checker gained klc's `item_names` memo (8,000 unknown names: 42 s → 0.3 s).
- **Fixed-point headroom ~0.9 MB (SH6f1 merge):** peaks 119,724 / 119,924 KiB against 120,832. Raise the ceiling when crossed (board self-compile is a one-off proof).

### KF10, SH6f2, SH6f3, varcall merged (2026-12-17, main c282e09)

- **KF10** (SELF_HOSTING_PLAN §69): klc bugs found while self-hosting (z50 help, references
  matching rename, `--timeout`, stdout/stderr failures, arguments), fixed in klc and mirrored in klk.
- **SH6f2** (§71): hover, definition, implementation, references, workspace/symbol and semantic
  tokens in Kl; `sh6.py columns`.
- **SH6f3** (§72): completion in Kl; `klk/tools/sh6_compl.py`.
- **varcall** (§73): klk's checker now checks the type of a called global `var` first, as klc does.
- Validated on the merged tree: every sh6.py form 0 differ (only SH6g's four methods masked),
  fixed point 118,824 / 119,480 KiB under the 120,832 ceiling, `cargo test --release` clean.
- **Open:** `sites --count --kind klk` has two unreached klk places in `pipeline.analyze_text`
  (`ide.held_results/check.rs:check#1`, `ide.dropped/drops.rs:hover_texts#1`), from SH6f1;
  being settled with SH6g's gates.

### SH6g, SH6i, SH6s-1 merged (2026-12-18, int3)

- **SH6g** (SELF_HOSTING_PLAN §74, §74.6): rename, prepareRename, signature help and quick fixes in
  Kl; probe deaths told to the supervisor; KF11 (open documents in URI order, both compilers; klk's
  `same_file` compares path components). The server now matches klc with nothing masked.
- **SH6i** (§75, §75.7): `klc --self-check` (klc's debug-only checks, in klc-tools), goldens of the
  checker unit tests (tests/expect/unit-*), props as a standing gate; KF12 (`r9_read`'s audit
  bookkeeping, debug-only, both compilers).
- **SH6s-1** (§70): the corpus's expected results in tests/expect, checked without klc.
- Validated together: every form 0 differ unmasked, expect 19,835 0 differ under klk, selfcheck
  clean, unitgold 0 differ, fixed point 119,740 / 120,348 KiB, cargo test clean.
- **Open, small:** klk/lsp_base.kl line 372 has a stray blank line from KF11, so `klc fmt` changes
  the file (its fmt-repo record stores that); remove it with the next batch and regenerate the record.

### SH6h (h1), KF13 and libport merged (2026-12-18, int4)

- **SH6h** (SELF_HOSTING_PLAN §76, §76.7): h1 of the switch. `bootstrap/build.sh` builds the Kl
  `klc` and `klc-tools` into build/ from seed 1 (bootstrap/klc-seed.bc.xz, 12.2 MB) and checks the
  fixed point; `--verify-seed` checks the seed against itself and the Rust klc (through llvm-dis, so
  toolchain updates don't break it). The library is embedded (klk/libtext.kl); the checkout is found
  from the executable; tests/suite.rs takes `KLC`; the VS Code extension (0.16.1) uses build/klc.
- **KF13** (§77): klk's checker and type walks at klc's complexity (176 s → 0.95 s, >600 s → 1.3 s).
  Its review found a klc bug KF13 copies (valid `into()` refused after an earlier function's local
  assumptions): **KF14**, in progress.
- **libport:** tests/libtests/child_tests.kl portable to musl and busybox (29/29 on the board).
- Validated: bootstrap fixed point + `--verify-seed`; `KLC=build/klc` suite 16,148 passed (2 timing
  flakes under load, pass alone); every sh6.py form 0 differ; expect 0 differ under klk; selfcheck,
  unitgold clean; fixed point 120,728 / 120,784 KiB (ceiling 131,072); VS Code harness 178/178.
- **Next:** Graham's short trial of build/klc in VS Code (§60.2), then h2 (retire the Rust klc).

### KF14 merged (2026-12-18; SELF_HOSTING_PLAN §78)

- Valid `x.into()` calls are no longer refused after an earlier function's local assumptions, in klc
  and klk (KF13's copied klc bug); five new tests (tests/run/kf14_*, tests/fail/kf14_*).
- Review (~/.cache/kl-kf14-review/review.md): 0 BLOCKER, 0 MAJOR. Open from it:
  - **klc slowness (MINOR 1):** klc's `local_param_copies` rebuilds its `children` map for each
    method with its own bounds: perf/mixA_inplace.kl (8,000 functions + 2,000 default methods with
    `where Self.A: From<U>`) takes klc 32 s, klk ~2 s. Older than KF14. **Fixed by KF15** (§82.1)
    in both: klc 47 → 1.3 s, klk 2.3 → 0.8 s.
  - **A stale "doesn't convert" message** can still appear through an in-place bound's copies when a
    sibling follows `fn conv(..) where Self.A: From<Self.B>` (probes b4/b4r); verdicts unchanged.
    **KF15 (§82.2): not fixed**, the fix accepts fewer programs; a decision for Graham (below).
    **Fixed by KF17** (§88.1; Graham's decision 2 (a)): both orders refused, with the right message.
  - **The sibling bound leak (§78.4) also goes through `Self` in trait default methods** (probes x3,
    x4, a9, b9 in the review dir): a method's `where Self: Tr` is used by siblings' bodies and
    demanded of their callers. A language-visible fix; decision for Graham after the switch.

## SH6s-3 merged (2026-12-18)

The pending machinery is gone from klk (net about -2,266 lines in klk, -1,758 in the harness). The bridge's impossible-state guards and names' `array_len` now stop with "internal error in klk" (exit 70); `KLK_BRIDGE_FAULT` exercises them. The review found two live `Pend.Const` paths outside the corpus (lengths read through constants' types; computed lengths in qualified paths' trait arguments); both now follow klc (`len_hook` re-entrant, `resolve_bound_ck`), with klc's order of diagnostics and index records. Re-check: 74 old + 33 new probes equal to klc; merge. Plan §79.

Open from this step:
- The generated lsp session for klk/main.kl needs more than 10 GB in klc (klk under 4 GiB); the stored answers leave the whole-compiler sessions out.
- A generated session (probe a8a0e2cbf5b0fce6, f08_mixed_elem_sibling.kl) overflows the stack in both servers, klc and klk alike; predates this step. **Fixed by KF15** (§82.3): an infinite recursion in `lts_elem` on a view struct holding an owner of views of itself (`struct R<'a> { s: [dyn]*const R }`; `klc build` overflowed too), in both.
- The SH5 cache's klc (7dbe4b3) is stale: `stages.py verdict` reports 75 harness failures on "no module" text; refresh with `sh5.py cache`.
- `Done.func` stays an `Option` though every entry is `Some` (27 readers). **Done in P9** (SELF_HOSTING_PLAN §125): a plain `Func`.

### KF15 (2026-12-18; SELF_HOSTING_PLAN §82)

- Fixed in klc and klk: `local_param_copies`' owner map kept as the parameters grow (KF14 review's
  MINOR 1; mixA_inplace klc 47 → 1.3 s, klk 2.3 → 0.8 s, output unchanged); `lts_elem` asked again
  of itself (a view struct holding an owner of views of itself) ends instead of overflowing the
  stack (SH6s-3's open session; tests/run/kf15_view_struct_owns_views_of_itself.kl, an lsp test and
  its session, a perf test in-crate and in the suite).
- Review (~/.cache/kl-kf15-review/review.md): 0 BLOCKER, 1 MAJOR, 1 MINOR, 1 NIT; fixed up (§82.6):
  - **MAJOR 1 (older than KF15), fixed in both:** an owner's element in a field was checked while
    the fields were still being resolved, so `[dyn]*const S` with `S` declared later (or the
    struct itself, or a mutual pair) was taken as a rule 1 owner even when `S` holds a view
    instance, and its views' loans went untracked: use after free, accepted depending on
    declaration order. The elements accepted then are asked again once every field is known and
    refused as in the other order (six tests/fail kf15_owner_elem_*). It refuses programs the
    compilers accepted, but only unsound ones of this shape; nothing in the corpus.
  - **MINOR 2:** the stale `view_targets` memo entries remain, reached only in refused programs
    now; comments qualified.
  - **NIT 3:** §82.3 corrected; m8 is tests/run/kf15_view_struct_between_owner.kl.
- **Decision for Graham: the stale "doesn't convert" message (b4/b4r) has a cause whose fix
  refuses a program both compilers accept** (§82.2). A method's own `where Self.A: From<Self.B>`
  reaches the `x.into()` index through the body's parameter copies, so a *later* sibling's
  `b.into()` on `Self.B` finds `Into`: with a written `impl<T> From<T> for S<T>`, a sibling
  `fn other(self, b: Self.B) -> S<Self.B> { b.into() }` is accepted after `conv` and refused
  before it (and a plain `fn f<T>(b: T) -> S<T> { b.into() }` is refused). The one-line fix (the
  index skips copies) makes both orders refused, as Kl's rule says; Rust accepts both. Probes
  ~/.cache/kl-kf15-tmp/probes/v2_generic_impl.kl, v2r_generic_impl.kl. Not fixed: the language is
  frozen. Options: make the fix (refuses the first order; nothing in the corpus relies on it, to
  be checked then), or leave it until the sibling-leak KF candidate (§78.4) reworks methods' own
  `where`s. **Decided and done:** Graham chose the fix (post-h2 decision 2 (a)); KF17, §88.1.

## KF15 merged (2026-12-18)

Fixed in klc and klk (plan §82):
- `local_param_copies` kept its projection-children map up to date instead of rebuilding it per method: perf/mixA_inplace.kl 46.6 s → 1.3 s in klc, 2.3 → 0.8 s in klk.
- An infinite recursion in `lts_elem` (a view struct owning views of itself) that crashed both compilers and both language servers.
- Review MAJOR (older than KF15): an owner of views of a struct declared later was accepted, a use after free under `run --checked` (probes y7, x4, m4 in ~/.cache/kl-kf15-review). Owner elements are now rechecked after every struct's fields are known; the verdict no longer depends on declaration order. 10 unsound probes refused; re-check: merge, no over-refusal.

Open from KF15:
- **Decision for Graham:** the stale "doesn't convert" message via in-place bound copies (§82.2). The one-line fix refuses a program both compilers accept today only by method order (~/.cache/kl-kf15-tmp/probes/v2_generic_impl.kl); recommended: handle with the sibling bound leak after the switch. **Done by KF17** (§88.1, decision 2 (a)).
- `holds_view_instance` doesn't look inside a non-generic enum's variants: an owner of `*const F` with `F`'s payload `W<*const i64>` is accepted in either order (re-check probe r3). The dangling probe r3b is still refused, so nothing unsound found; whether LD62 should cover enum payloads is for a later look. **Done by KF18** (§88.3, decision 3 (a)): it does; refused in either order.

## KF16 merged (2026-12-18)

Fixed in klc and klk (plan §83): "delete the lifetime" (dangling `+`, `<>` or comma), "write `'static` for `'a`" (drops the parameter, rewrites its uses), "add the bound" (one shared `bound_edit`; also the trait-`Self` bound before supertraits and `fn f<T + B>`), "copy into a `let` first" (before the closure's statement), and klk's stale doctest.kl unit test. New `sh6.py applyfix`: applies every offered quick fix and rechecks (24 failures on main → 0 of 479; four listed exceptions). Review (~/.cache/kl-kf16-review/review.md): approve, 0 BLOCKER, 0 MAJOR.

KF16b (plan §84) fixed the trailing comma, `bound_edit`'s text scan, applyfix's scope check (and CRLF, usage), and the block-tail `let`; still open from it: the quick fix "remove the mark" on `struct H<'a> { b: box dyn Show + 'a }` leaves `'a` undeclared (known in applyfix-known.txt: the field's `+ 'a` isn't in the AST), and NIT 1 (`item_cut` drops comments inside the cut).

Open from the review (KF16b, minor): (done in KF16b, below as it was)
- `item_cut`'s comma rule leaves `<>` for a trailing comma: `M<'b,>` → `M<>`, `fn s<'a: 'static,>` → `fn s<>`, and "delete it" on `<'static,>`.
- `bound_edit` finds the trait header's end by scanning raw text: a comment before `{` gets the bound inside the comment; `trait C1<T: Copy> {` gets `> + PartialOrd {`. Record the header end in the AST.
- `applyfix` misses a fix that swaps one error for another; flag new "isn't declared" / "unknown name" errors (37 fixes would trip a blanket rule). That rule finds an older broken fix: "remove the mark" on `struct H<'a> { b: box dyn Show + 'a }` leaves `'a` undeclared (tests/fail/lt2x_c08_marked_field.kl).
- "copy into a `let` first" with the closure as a block's tail puts the `let` outside the variable's scope (older than KF16).
- NITs: `item_cut` deletes comments inside the cut; `applyfix` listed twice in sh6.py's usage; applyfix reads CRLF files as LF; `static_for` sits between `of_fn`'s doc comment and `of_fn`.

## h2prep merged (2026-12-19)

Every answer of klc's that a gate compares is stored (tests/expect: lsp-*, frozen-*, driver, the -g/--checked/test builds; tests/frozen/sh5-corpus.tar.xz holds the probe corpus), and `klk/tools/gates.sh` runs every gate with build/klc alone. Updates are safe: `--update KEY...` or `--update-all` (new records only unless `--force`), every change printed, `--against K0` for readable diffs. Review: two rounds, 17 + 6 mutants all caught; last whole gates.sh run at 37dd3da with target/release/klc hidden: all 12 gates pass. Plan §81 (§81.7 the fix-ups). h2 itself is built on branch `h2`, to merge after Graham's VS Code trial.

Open:
- ~/.cache/kl-sh5-corpus/probes.orig-2026-12-18 and probes.lst.orig-2026-12-18 (the pre-archive originals; identical digests) and ~/Documents/src/kl-corpus can be deleted.
- Only expect's `fmt-repo` notices an added or removed klk module (predates h2prep).

## KF17 and KF18 (2026-12-19; SELF_HOSTING_PLAN §88)

Branch `kf17` from h2 (5c3a712); Graham's post-h2 decisions 2, 3 and 4. Each changes which
programs are accepted, so the batch needs a **delta board run** (done: clean, 2026-12-19).
- **KF17, N2:** `index_bound_args` skips a body's own parameter copies: the stale "doesn't
  convert" message is gone, and the sibling `b.into()` accepted only after a method with `where
  Self.A: From<Self.B>` is refused in both orders (§88.1).
- **KF17, N4:** mono's 1,024-character type-argument limit counts each closure as `{closure}`,
  so it no longer depends on the file's name (§88.2). tests/fail/lt2w_fr1_g07_deep_ro_filters.kl
  is accepted now and moved to tests/run.
- **KF18, N3:** `holds_view_instance` walks a non-generic enum's variants: an owner of views of an
  enum holding a view instance is refused, as for a struct (§88.3).
- Open: Rust's blanket `Into` for every `From` (N2's option (b)) is not Kl's; a later feature if
  wanted.
- Open (review MINOR 1): `x.into()` on a type parameter is still allowed by a bound anywhere, not
  only the function's own: another method's own type parameter `fn conv<U: From<Self.B>>(..)`
  (or `where U: From<Self.B>`, or an inherent `impl<T> H<T>` with `fn conv<U: From<T>>`) lets a
  sibling's `b.into()` through, in both orders, in klc and klk (probes z1, z1r, z2, z4 in
  ~/.cache/kl-kf17-review/n2). Sound (the target's `From` is still checked) and accepted by
  Rust; next to the sibling bound leak (§78.4) and N2's option (b), which would settle both.
- Open (review MINOR 2): LD62 is enforced only for pointer, `box` and array-of-pointer elements
  (structs and enums alike). By-value `[dyn]F`/`[dyn]S` with a `W<*const i64>` payload, generic
  `[dyn]T` (`one<T>(t: T) -> [dyn]T` with `T = *const F`) and slices (`hvi_go` has no
  `Type.Slice` arm; `held_closures_go` has one) are not reached. No unsafe route found: every
  dangling attempt was refused by the owner check or the loans. Follow-up: a `Type.Slice` arm
  in `hvi_go`.
- Open (review NIT 1): `hvi_go`'s variant walk is not memoized per type; loans-by-type calls it
  for every expression. 3,000-variant view enum, 3,000 expressions (`--emit-ll`): 3.8 s before,
  8.0 s now; 6,000 x 6,000: 14.6 s, 32.3 s; 100 variants, 6,000 expressions: 0.80 s, 1.10 s.
  The base is already quadratic through `held_closures_go`'s identical walk; klk's own build time
  is unchanged. A per-type cache would fix both (~/.cache/kl-kf17-review/perf*.kl).
- Open (review NIT 4): the `TryInto` message names the wrong argument: "needs `Self.B:
  TryInto<Result<Self.A, i64>>`" where the argument should be `Self.A` (older; the `Into` form
  is right). Covered by tests/fail/kf17_tryinto_generic_after_where.kl as it is today.

## KF20 (2026-12-19; SELF_HOSTING_PLAN §93)

Branch `kf20` from `kf17` (27853e5); found by the L4 lint review (BLOCKER 1's "klc bug too").
- **KF20, done:** `format` (and klc's own panics) evaluate every argument before formatting any,
  and graph.kl let each argument go when evaluated, so `format(s, " ", grow(&s))` and
  `format(G, " ", set_g())` were accepted and formatted freed memory. Each argument that is a
  view or a place owning memory is now held as a read-only view until the formatting, when a
  later argument may write (graph.kl `format_args`), and the loan checker refuses as for a user
  function's view argument. `print`, `os.eprint` and `f.write` print as they evaluate and are
  unchanged. No corpus, probe or guide program changed verdict; klk had five instances (hoisted
  `show`s). Changes which programs are accepted, so it needs a **delta board run** (done: 6/6 plain and checked, 2026-12-21).
- **KF20 review fix-ups, done (§93.7):** the first version held only a place or a view, so a value
  that is a place without being one was let go: a block's, `if`'s, `match`'s or `unsafe`'s tail
  (`format({ s }, " ", grow(&s))`, `format({ G }, " ", set_g())`), in `format`, in `user_op`
  (WD15/M4, `format(W { .. }, " ", { G })`) and in comparisons (`{ s } == growr(&s)`, older than
  KF20); graph.kl `read_holding` holds each tail place in its branch. And a trait object's code
  wasn't seen as the program's (types.kl `runs_user_go`, older): printing a `box dyn Display` or
  `*const dyn Display` runs its `fmt` (`format(d, " ", G)`), dropping a `box dyn` its value's
  `Drop` (`format(G, " ", { drop(d); 1 })`); both now count as user code. So the holes §93.1
  names are closed for every form the review and the sweep tried. One change of meaning:
  `append(&s, b)` of a `box dyn Display` now reads `b` (as for a struct with a user `Display`)
  instead of moving it. Corpus: one probe newly refused (`print(b, " ", Some(b))`, the open item
  below), two diagnostics gain the duplicate error structs already get. Needs the **delta board
  run (pending)** with KF20's.
- **KF20 delta board run, done (2026-12-21, main 4c044713, klc built by bootstrap/build.sh):** `dyn_print`, `kf20_format_tails_kept`, `kf20_format_views_kept` (-O2 and -O0) pass on the board, Linux plain 6/6 and checked 6/6, 0 failed; the tests/fail/kf20_* are refusals (no board run).
- Open (not a hole): a printing that may run user code holds every value across the whole
  printing (WD15/M4), so `print(W { .. }, " ", G)`, now `print(d, " ", G)` with a `box dyn
  Display` too, and `format(G, " ", d)` are refused though their order makes them safe at run
  time (`print` formats each value before the next is evaluated; `format` formats `G` before `d`
  runs). Holding each value only across the `fmt`s that run before it is formatted (and its own) would
  accept them.
- **Closed by the merge with `lint4` (int6, SELF_HOSTING_PLAN §95):** the lint's
  `redundant_format` fix on an outer `format` (the L4 review's BLOCKER 1) was refused by
  `fixed_ok` rather than miscompiled, but still offered. L4's fix-up gives the lint its own
  condition (lint_rules.kl `calm`/`copied_value`, §91.7): into a `format` only when the later
  outer arguments are calm or the inner ones copied; otherwise a warning without a fix.
  Left (a wart, not a hole; found at int6): `calm` counts a `box dyn Display` local as calm, so
  `format(format(G), " ", d)` (G a global `String`) is offered the fix, which KF20 refuses (the
  open item above: `d`'s `fmt` may run user code), and `fixed_ok` leaves it unapplied ("1 fix not
  applied"). `calm` could refuse a later argument whose printing runs user code.
- The KF20 re-review (~/.cache/kl-kf20-review2/review.md: approved, no BLOCKER or MAJOR) left
  three NITs, open:
  - **NIT 1, the refusal names the wrong impl:** with `trait Both: Display + Debug`,
    `format(e, " ", G)` (`e: box dyn Both`, at the top) is refused "… across this call to the
    `impl Debug` behind the `box dyn Both` that `format` may run", but at the top `Display` is
    what runs (`dyn_fmt_slot`). Sound; only the named impl is wrong: types.kl `runs_user_go`
    returns the first of `[DEBUG, DISPLAY]` the dyn implies; prefer `DISPLAY` when `!inside`
    (~/.cache/kl-kf20-review2/p/z01.kl).
  - **NIT 2, §93.7's wording:** it said "the comparisons can't take a trait object", but `==` on
    two `box dyn` is accepted and compares identity (p/z03.kl prints `true true`); no user code
    runs. Corrected in §93.7 (int6).
  - **NIT 3 (MINOR at most), sh6.py `RENAME_IR_KNOWN`:** it skips that rename's IR comparison
    entirely, so a later change breaking the rename another way would be caught only by the
    references check. The cause is general (two structs sharing a field name, both with a derived
    `Debug`, one interned string constant): renumbering the `@.str.N` constants in order of first
    use and merging identical ones before comparing a `same`/`longer` rename would make the list
    unnecessary.

## Phase B1: P3 and D1 (2026-12-20; SELF_HOSTING_PLAN §96)

Branch `phB1` from main 190aca65; the post-h2 plan's P3 and D1.
- **P3:** the retired comparison forms deleted with what only they used: `klc stage
  drops|mono|lower|own`, `dump-hir --raw --from-dump` and `--scramble` (hirio.kl's reader,
  `sh5_records`, `digest`), cfgdump.kl, ownstage.kl's replay (`cfg_runs*`) and the entry points only
  it called, drops.kl `run`, mono.kl `run`/`run_seeded` and its `sh5` record, instcheck.kl
  `seed_of`, lower.kl `lower`, `--diag-keys`' harness lines (its diagnostics and `key` lines kept).
  klk/*.kl: 6,392 lines deleted, 129 added; klc 8,219,592 → 7,951,192 bytes; klk's IR 92.8 → 89.9
  MB; the peak ceiling lowered to 127 MiB. Kept: `build --dump-at` with its `--sh5` section
  (unitgold's hook D and `sh5|`), the other dumps (P4 moves them to klc-tools), stage-edge/.
- **D1:** `klk/tools/build-tools.sh --out DIR --fast`: the pair at -O0 (klc 7 s, klc-tools 8 s),
  BUILD-INFO `build fast`, refused by gates.sh and fixedpoint.sh; edit-and-test only.

Open:
- `spill.none()` has no caller since lower.kl's `lower` went; it selects `lower_ir`'s unspilled
  IR (`Ir.funcs`), which no build uses now. Delete both together, as a lowering change (§96.1).
- instcheck's unseeded path (`Seed.given` false, `Inner.unseeded`) has no caller since `stage
  mono` went; kept as a guard `--self-check` checks (§96.1).
- graph.kl's header and the doc comment of `Bd`'s fields still name cfgdump.kl and `klk stage
  own`: left for P1 (graph.kl was another branch's while P3 was built).
- `klc check klk/main.kl`'s peak rose 1.6 MiB with P3 (116 to 118 MB) although klk shrank: it
  follows the input (the P3 klc on the base tree peaks at the base's figure), most likely an
  arena's doubling step landing differently. Not gated; worth a look if the checker's peak is
  ever ratcheted (§96.3).
- frames.py's comment on `klk stage drops`' least stack (12-15) is history; stackmin.sh measures
  with `build`.
- The invariant that no stage depends on arena or interner order (hir.kl, hirio.kl, types.kl) has
  no check now: hirio's `--scramble` round trip, which read a dump back with its arenas and
  interners in a seeded order, went with the reader (P3 review, NIT-2). A check would need a
  seeded permutation inside klc itself (a hidden flag that shuffles the interners' first ids,
  say), compared by the fixed point or unitgold's dumps.

## KF19 and D3 (2026-12-21; SELF_HOSTING_PLAN §98)

Branch `kf19` from main (2693e13); phase D of the post-h2 plan (N15, N13; decision 7).
- **KF19, done:** a `match` of many arms was quadratic in its arms (the Fable review's #10:
  60,000 literal arms, 14.6 s there, 10.7 s here): each pattern's check scanned every arm above
  it (cover.kl `or_head` and `specialize`), and a `match` without `_` specialized every row once
  per piece of the integer type. cover.kl's `Top` keeps the arms above indexed by their head
  (`_`, each constructor, wide ranges), and `useful_top`, `missing_top`, `spec_top` do the first
  level of `useful`, `missing`, `spec` through it, step for step (the same ticks, sub-problems
  and `tried` keys). The 60,000-arm case: 0.21 s; diagnostics byte-identical (the corpus, the
  probes, 7,200 random programs, also at a step limit of 40). It changes no program's IR or
  verdict, so its delta board run is empty by construction (the supervisor's to confirm).
  klk/tools/matchbench.py times 11 shapes; tests/fail/match_many_arms.kl is the suite's form.
  The index is built only once a `match` has 256 rows (cover.kl `IX_MIN`): below that it cost
  more than the scans it saves (the review's MINOR-1; §98.9). klk/tools/matchfuzz.py is the
  random-program differential.
- **D3, done:** a program's file that isn't UTF-8 says `FILE:LINE:COL: invalid UTF-8 (byte
  0xNN)` (the first bad byte; COL in characters) in place of the Rust library's "stream did not
  contain valid UTF-8", for `klc build`, `run`, `test` and `check`; the other readers of
  `paths.read_to_string` (lint, doc's Markdown, gen-board, the dumps) give the same text after
  their "can't read FILE: ". Five new cli records.
- Open (KF19): **still quadratic,** where the work is below the first level or needs every range
  end: a `match` of tuples or of a variant's values (`(i, b)`, `Some(i)`: the sub-problem of
  every matching row is built per arm; 10,000 arms about 2 s, 30,000 about 20 s, as before),
  and of wide ranges (`10 * i..=10 * i + 5`: `split_rows` reads every range end above; 10,000
  arms 0.81 s, before 1.44; 30,000 8.1 s, before 14.0). An index per sub-problem kept as
  the rows grow (the first column of `specialize(rows, c)` grows with `rows`), and range ends in
  an ordered set, would take them too. matchbench.py's `tuple`, `option`, `ranges` cases (capped
  at 10,000 arms by default).
- Open (D3): a *module's* file that isn't UTF-8 still says ``can't read `X`: it isn't UTF-8 text
  (a bad byte at offset N)`` at its `use` (klc's own wording, tests/fail/modules_unreadable), and
  the language server's rename (lsp_rename.kl) and `klc fmt` ("standard input isn't UTF-8 text")
  keep theirs; `utf8_error` could give them the position too. `klc doc prog.kl`'s read of the
  program's own file (doc.kl `read_input`, through `paths.read_module`) keeps it as well: `klc:
  can't read X: it isn't UTF-8 text (a bad byte at offset N)` (the KF19 review's NIT-3).
- **Done (FX3, SELF_HOSTING_PLAN §143):** the lexer judges UTF-8 as D3 does (diag.kl
  `utf8_len_at`, which paths.kl `valid_up_to` now uses too). Each byte that starts no character,
  or lead byte without all its continuation bytes, is one error token with the continuation
  bytes after it, `invalid UTF-8 (byte 0xHH)` (D3's form since FX4, §145; FX3 wrote
  ``(byte `\xHH`)``); before, a lead byte took as many bytes as it
  claimed (`\xffbcd` was one token). Only the language server meets this, for a file it reads
  from disk (D3 and `klc fmt` refuse such text). json.kl `quote` writes each byte of invalid
  UTF-8 as `\ufffd`, so the server's JSON stays UTF-8. Bytes inside a string literal or a
  comment still pass through unreported.
  Three policies remain for the same bad bytes, on purpose (FX4, §145.4): the lexer one error per
  run, json.kl `quote` one `\ufffd` per byte, textfmt.kl `lossy` one U+FFFD per maximal invalid
  subpart (Rust's `from_utf8_lossy`; it keeps its own copy of the table for that grouping).
  textfmt.kl `dstr` judges by `utf8_len_at` since FX4.

## Phase B2: P2, P5, P7 (2026-12-21; SELF_HOSTING_PLAN §99)

Branch `phB2` from int7 9c8c1cb1; the post-h2 plan's P2, P5 and P7.
- **P2:** the 303 ide and fix site keys rewritten by a script into klk's terms,
  `KIND/MODULE:FUNCTION#K`, one key per place; `sh6.py sites` reads klk only (fails on a key at
  two places or not at its place), `--count` runs the klc itself; invariant 15 rewritten. No
  stored answer holds a key; `dump-ide` and `--fixes` differ from the base only by the key map
  (16,960 jobs).
- **P5:** one `fold_const`, in constfold.kl, a provided method of the trait `ConstEnv` that `Ck`
  and `Mono` implement (static dispatch). `klc check klk/main.kl` 1.85 s → 1.83 s (median of 5).
- **P7:** `trim`, `trim_start`, `trim_end`, `ws_at`, `ws_before` in trimtext.kl (a leaf);
  markdown.kl and lib's ascii leave `klc`; invariant 33 deleted (number kept).

Open:
- Four sites stay unreached by the corpus and are allowed in sh6-unreached.txt (phB2 review, fixed up):
  - attrs `fn_attrs#2` and `block_attrs#1` are reachable but untested. The reviewer's probe reaches
    both (new records, so not in a refactor; a test would need its answers stored):
    ```
    #[alow(unused)]
    fn f() {}
    struct P { x: i64 }
    #[alow(unused)]
    impl P {
        #[alow(unused)]
        fn g(self) -> i64 { self.x }
    }
    fn main() { f(); }
    ```
  - check `inherent_const#3` can never print: `inherent_const#1`'s `unuse` (same span, same
    `Def.Global`) takes its record back.
  - **klk slip found during self-hosting:** check `type_base#3` is dead code, already so at the
    base (`expr_inner#3`): in the `ast.ExprKind.TypeArgs(_, _)` arm, `self.trait_name_expr(base)`
    always returns None (it needs a `Name`). Was the inner name meant? Behaviour left unchanged.
- `const_panic` (mono.kl) and `assoc_panic` (check.kl) are near twins over `fold_const` (mono's
  also gives the divisor's place); they could join constfold.kl as provided methods.
- The design's "klc's module count 64 to 63" for P7: klk's modules in `klc` are 65 after P5 and
  P7 (constfold in, markdown out, trimtext in); lib's ascii also left (§99.3).

## Phase B3: P4 (2026-12-21; SELF_HOSTING_PLAN §100)

Branch `phB3` from int7 9e655a8f; the post-h2 plan's P4.
- **P4, done:** `dump-ast`, `dump-hir`, `dump-ide`, `check --fixes` and `build --dump-at` with its
  `--sh5` section run in klc-tools (dumpcmd.kl), forwarded by `klc` (main.kl `is_tool`, by
  pipeline.kl `is_dump`, the one rule both programs use), so no caller changed. pipeline.kl prints
  a dump only through five hooks None in `klc` (`DUMP_RAW`, `SH5_A`, `SH5_B`, `SH5_SECTION`,
  `CHECK_DUMP`). dump.kl split: textfmt.kl (`lossy`, `dstr`, `escaped`, `diagnostics`, which
  `klc` uses, and `fnv`, `hex16`, which only the tools and dumps call; corrected in §101) stays in
  `klc`, the printers don't. klc's klk modules 65 → 62; klc 7,984,984 →
  7,414,288 bytes; stage 2's peak about 118.6 → 111.5 MB (the input shrank); the peak ceiling 127
  → 121 MiB. Every dump form on the corpus is byte-identical to the base's (68,706 jobs);
  unitgold 0 differ. fixedpoint.sh builds klk1's klc-tools with `--dumps` (about 75 s more).

Open:
- modules.kl keeps its own copy of `fnv` (it predates textfmt.kl: dump.kl used modules.kl, so
  modules.kl couldn't use dump.kl). textfmt.kl uses only diag and debugesc, so modules.kl could
  call `textfmt.fnv` now; not done (not P4's, and a change to the loader).
- main.kl still `use`s nine modules it never names (graph, types, hir, ovf, attrs, cdata, cabi,
  device, regions; all in `klc` through pipeline.kl anyway): left as they were.
- `klc --self-check dump-ast` and `dump-hir` now run (with the checks installed) where they ended
  in `klc-tools: not built yet`; no record or tool uses them.

## Phase B4: D2 and P4 follow-ups (2026-12-21; SELF_HOSTING_PLAN §101)

Branch `phB4` from int7 149fe823.
- **D2, done:** the hidden `klc build --build-id TEXT` gives the program the module `buildid`
  (`ID`; klk/buildid.kl's is ""). bootstrap/build.sh (c2 and klc-tools), build-tools.sh and
  build-board-klc.sh pass the sources' digest; `klc` passes `VERSION ID` in `KLC_TOOLS_VERSION`,
  and klc-tools refuses a non-empty ID that isn't its own. A pair with one half rebuilt from
  edited sources is refused on every forwarded command (exit 2); a klc without an ID is checked by
  its library, as before.
- **P4 review follow-ups, done:** klpaths.py `pair_problem` (unitgold.py, oracle.py, tags.py,
  sh6.py check the pair: klc-tools beside, BUILD-INFO's sha256s, the tree's sources where the tool
  judges the tree); gates.sh's build-info gate checks the sha256s, the build ID and invariant 13
  (`klc dump-ast --modules klk/main.kl` names no tool module or printer); the `fnv`/`hex16` claims
  corrected; fixedpoint.sh's library-check text; `SH5_A` checked; `--help-klk`.

Open:
- A `klc` rebuilt by hand without `--build-id` beside a scripted klc-tools is checked by klc-tools
  only by the library digest; the BUILD-INFO checks (gates and every Python harness that judges a
  klc: `pair_problem`, §101.4) catch it, a direct use doesn't. Refusing an empty ID against a non-empty one would break fixedpoint.sh's klk1, which runs
  beside KLC's klc-tools without `--dumps`.
- `fnv` and `hex16` stay in textfmt.kl, which `klc` loads, though only the tools call them (their
  callers include dump.kl and lsp_base.kl); about 20 lines.
- build-tools.sh needs a KLC that knows `--build-id` (D2 or later): a pre-D2 build/klc can't build
  a D2 tree's pair with it (bootstrap/build.sh can).

## Phase A: C1, the lost edit (2026-12-21; SELF_HOSTING_PLAN §102)

Branch `lspC1` from int7 a49ee039; the post-h2 plan's C1 (design §2.1).
- **Done:** a worker death in a notification (no analysis under way) gives it again once; a
  second death drops it. A dropped didChange leaves its document `lost` (its analysis the failed
  one, "klc lsp lost an edit of this file ...", published alone and without a version, until a
  whole-text didChange); a dropped didOpen leaves it `lost_open` (requests about it answered
  -32803 until its didOpen); each told once by `window/showMessage`. A dropped didClose is applied
  to the log instead of the design's ghost and synthetic didClose (§102.3). New fault
  `notify:METHOD[:N]`; new fixture `lost` (the Fable probe p10's sequence) in the fault and batch
  families.

Open:
- The design's `notify:METHOD[:N[,N]]` is written `notify:M:N,notify:M:N+1` (specs are
  comma-separated everywhere).
- A notification other than didOpen, didChange and didClose dropped after two deaths is lost
  silently, as before C1 (a `workspace/didChangeConfiguration` among them: the target would stay
  the old one). The design names only the three document notifications.
- A lost document's text in the worker is stale, so the other documents' analyses that read it
  (a program using it as a module) check that stale text until it is resynchronised; their
  diagnostics are shown as they are. Only the lost document itself says so.
- With incremental sync (a client ignoring `"change": 1`), a lost edit is resynchronised only by a
  whole-text didChange or a close and reopen, which such a client may never send; the message
  says what to do.
- A real death right after a didClose's empty publish was relayed relays it twice (the design's
  note; harmless, untested).

C1's review fix-ups (§102.6, review ~/.cache/kl-lspC1-review/review.md):
- **Done:** MAJOR-1 (no edit from a lost document's text: formatting and rangeFormatting answer
  `[]`, rename and prepareRename refuse with the lost text naming the file, code actions answer
  none for a lost document and drop any fix editing a lost or lost_open one); MINOR-1 (a whole-text
  didChange of a lost_open document opens it, so "edit it once more" is the one remedy; the messages
  say so); NIT-4 (comment); NIT-1 in its simple form (a drop healed by the batch's next message is
  neither listed nor told). Fixture `lost` extended (formatting, rename; a second loss, a close
  while lost, a restore death with a redelivery pending), new fixture `lost_r3` (R3's lost module
  and lost program, the lost didOpen ended by a whole-text change).

Open:
- A lost document's `version` still follows ranged changes (the review's optional point): a
  restored worker replays the log before it learns `lost`, so it would differ from a worker that
  never died; moot while every use of the version of a lost document is refused or left out (the
  publish, rename's documentChanges). Keep it so if a new use of the version appears.
- NIT-1 remainder: a dropped didOpen followed at once by a whole-text didChange of it is still
  told (that change heals only through `lost_open`); a dropped edit healed by a message later in
  the batch than the next is told too. A deferred warning (after the batch, for documents still
  lost) would cover both.
- NIT-3 (a lost didOpen of a document already open: its old diagnostics stay, its later close
  publishes nothing, and the others aren't marked dirty): not addressed; only a client that sends
  didOpen twice without a didClose reaches it, and the Kl extension doesn't.
- `prepareRename` refuses for a lost document and a name declared in one; a name whose rename would
  edit another lost document (a program using a module in which it is used, say) is refused only
  by the rename itself.
- `lost_r3`'s code action answers `[]` in base too (no fix is offered for an unknown name), so it
  guards only the lost document's early return; no record shows a fix dropped for editing another
  lost document.
- Review fix-ups (107.6) left: the hang records' 2 s budget (sh6.py `HANG_BUDGET`) is tight on a
  machine in a swap storm (3-5 s would cost little); nothing guards `lsp_base.analyze` being given
  `failed` for `failed || quiet` (a count check of `analysis:N` in a quiet analysis, or an assertion
  in the worker, would); `wd_client` is read from a dispatched `initialize` only (`restore_batch`
  doesn't parse it again, which is right: the worker restarts keep the supervisor's value).
- The budget is at most 86,400 s (a larger value from the variable or the client is that); a client
  `watchdogSeconds` overrides "off on the board".
- `stress close after 67108864 bytes` was UNSTABLE once in the fix-up's all-families `--twice`
  (5.86 MB read, then 12.9 MB: the publishes before stdin's end race the batching) and stable in
  three stress `--twice` runs after; watch for it in the gates.
- Still covered by hand only: the incremental-sync client (the review's (c)), a lost
  `workspace/didChangeConfiguration`, and NIT-2's server exit at the sixth death (tD.py).

## L3: the compiler's facts and four rules (2026-12-21; SELF_HOSTING_PLAN §104)

Branch `lint3` from int7 fbdbaea4; the lint design's L3. Done: `ide.wrote`/`wrote_call` and the
import records (recording only, `check --record` against `check` the same), `unused_import`,
`unused_param` (allow), `needless_var`, `needless_var_self`; the corrected oracle's numbers
reproduced where klk still has the code (§104.2).

Open:
- ~~klk itself has the hits (162 imports, 58 `var`s, 120 `var self`s of which 26 stay for `pub`,
  23 parameters at -W): each rule's `--fix` on a copy checks clean, but nothing applied them to
  klk.~~ Done in L5 (§111) for the imports and `var`s; the `var self`s are L6's (klk/.kllint).
- `needless_var` counts a `var self` method called on a local as a write even when the method
  needn't take `var self` (only `needless_var_self` takes the fixed point); after that rule's
  fixes a second `--fix` round can find more.
- `needless_var_self` misses two kinds tests/run shows (§104.2): a method whose closure
  captures `self` but only reads through it (closures_capture_workarounds `j3`, `j4`, `j7`: a
  capture counts as a writable use), and a `*T` field of `self` used as a `var self` receiver
  (lifetimes_xpart_g04 `m2`'s `self.sv.touch()`: lint_rules.kl's walk counts the field read as a
  bare writable use; it should give a call edge, as `self` as a first argument does).
- A writable view held in a struct field, a closure capture or a call's result (not a `let` or
  pattern binding) still counts as a write when made: a few `var`s and `var self`s may be missed
  (never reported wrongly).
- ~~`unused_import` decides "loads a module that adds" per program; a module shared by two roots
  (klk's main.kl and tools.kl) is judged in each and reported if either reports it.~~ Fixed
  (§104.9, the review's M1): a whole `use` goes only if every root given that loads its file
  reports it, and a program's whole-`use` removals are judged together. Still open: a run
  judges only the roots it is given (`--explain` says so); a module shared with a program not
  named on the command line can lose that program's `test fn`s.
- Removing an unused `use` of a module still loaded another way can change the load order, and
  with it the order `klc test` runs and prints the tests (the L3 review's m1; its t/ord: `use
  xx; use yy;` with `yy` using `xx`, the lint reports `use xx;`, and the tests go from `xx`'s
  first to `yy`'s first). Pass and fail are the same unless tests share global state; a
  program's run can't change (top-level initialisers are constants). Not exempted: noted in
  `--explain` and §104.9. If it matters, exempt a `use` whose removal changes the relative order
  of modules holding `test fn`s.
- Multi-root `klc lint` analyses every root after the first once more first (§104.9): klk's
  main.kl + tools.kl lint takes ~7.7 s against ~5.2 s. Skipped when the command line turns
  `unused_import` off.

## Phase A: C2, the watchdog (2026-12-21; SELF_HOSTING_PLAN §107)

Branch `lspC2` from int8 3d478fe9; the post-h2 plan's C2 (design §2.2, decision 6 (b)).
- **Done:** super.kl stops a worker that makes no progress for a step's budget (SIGKILL by PID):
  `KLK_LSP_WATCHDOG`, else `initializationOptions.watchdogSeconds` (VS Code `kl.watchdogSeconds`),
  else max(60 s, 10 x the document's last good analysis), off on a KlaussCPU host. A stopped
  analysis is failed at that text and target ("klc's checker took more than N s on this file and
  was stopped") with no new attempt until the text changes (the restore's `slow` list); a stopped
  request is answered -32803 ("klc lsp stopped `METHOD` after N s"). New faults `hang:N`,
  `hang:METHOD[:N]`; new fixture `hang` (fault and batch) and the SIGSTOP fixture (`fault watchdog
  sigstop`); every harness server runs with `KLK_LSP_WATCHDOG=0` (lspgold `--watchdog`).

Open:
- **N12 is not done:** the board test is build.kl `host()`, which calls every non-x86_64 machine
  klausscpu-linux, so an AArch64 Linux or a Mac gets the watchdog off by default (the safe side).
  N12's exact host detection fixes both.
- A stopped probe (completion, signature help, rename's analyses) is failed as a dead probe is, with
  klc's "checker failed" text, and has no `slow` entry: a request whose probe hangs costs one stop
  each time it is asked.
- A stopped notification takes C1's path: given again once, then dropped, its message saying
  "after an internal error".
- A stop in a restore's replay, in a publish's own work or between messages counts toward the hard
  limit (5 in a minute), as a death there does, and toward the stop limit (review fix-up, 107.6):
  more than 5 stops in a row, with no batch done between, end the server (at most 5 budgets).
- The adaptive budget's base is the document's last good analysis, kept per URI for the session; a
  document never analysed gets the 60 s floor. A real tenfold slowdown (a huge paste) is stopped, as
  the design accepts; the next different text tries again.
- The `slow` entry is keyed by text and target, not by a module's program or context: a module whose
  analysis was stopped under one program stays failed under another until its text changes.
- The restore-path stop (`R`) is checked by hand only (~/.cache/kl-lspC2-tmp/rpath.py: a SIGSTOP of
  the new worker during its restore's analysis); no fault spec reaches it. So are the policy cases
  (policy.py: the client option, the variable over it, the 60 s floor, 10 x a 16 s analysis = 162 s,
  `KLC_HOST=klausscpu-linux` and `watchdogSeconds: 0` off).
- `stress close after 67108864 bytes` was UNSTABLE again in C2's all-families `--twice` (5.86 MB
  read, then 12.9 MB, as in C1's fix-up): the same race, untouched by C2; watch for it in the gates.

## P8b: module parts (2026-12-21; SELF_HOSTING_PLAN §110)

Branch `p8b` from int9 1cda8576; Graham's decision 5 (a), the post-h2 design's §3.2 and N5.
- **Done:** `part NAME;` in a module's file lists its parts, in order; each part's file
  (`NAME.kl` beside it) starts `part of MODULE;`. The parts share the module's namespace, its
  private items, its `use`s and its types' methods. The loader reads only the paths the listing
  names, right after the module's file, so each module's files are one run of the position space.
  A part has no `use`s and no parts, can't be `use`d, and given as the program's file (or open in
  the editor) stands for its module. The language server, doc, `test --doc`, fmt, lint, the
  dumps, debug info and rename treat parts as files of their module. klk's own source uses no
  part (seed 1 can't parse one): RS reseeded (seed 2, below), then P8c splits check.kl.

Open:
- `use` completion lists every .kl file beside the document, parts included (it doesn't read
  them); naming a part there gives the "is a part of module" error.
- Go to definition on `part NAME;` (or `part of NAME;`) goes nowhere: the index records no
  module or file names, as for `use NAME;`.
- Rename's safety net counts the `part NAME;` lines as syntax, not a part's own `part of NAME;`:
  renaming an item to or from a name that only a `part of` line holds is refused as "in code klc
  didn't check" (needs an item named like a module).
- The fallback of R3 (decision 9 (b)) treats an open part of a module as the module: when the
  program's analysis hides the module, the part's own analysis (its module rooted at itself)
  gives the phases after the program's, on the part's text only.
- A part listed by a module that fails to load (a missing or refused owner of the program's
  file) is checked as a module of its own after the error, so further errors may follow from
  names it can't see.
- `klc build part.kl` builds the module the part belongs to (the executable is named after the
  part's file, as for any file given); a part never builds alone.
- From the review (§110.5), left as they are:
  - `sync_item` stops at a whole `part X;` line, so a broken file whose recovery used to swallow
    such a line now also reports its part ("no file `x.kl`"; NIT 2, probe p12). The text has a
    part line, so this is arguably right; §110.1's "a broken one gets the same diagnostics" holds
    for texts without one.
  - A part named like a built-in library (`part fmt;`) makes `use fmt;` ambiguous anywhere in that
    directory, with the existing "rename `fmt.kl` (a module is named after its file)" help (NIT
    7, probe p3b): the "file beside" rule, consistent; the guide could say so.
  - Not stored as tests (checked by hand in the review): `-g`'s DIFile and line per part
    (shapes.ll: `total` at shapes_area.kl:19, `name_of` at shapes_show.kl:14; an IR record is
    a digest), and a disk change to a closed part seen by R2's `check_disk` at the next batch
    (needs a session that writes a file between messages, which the replayed logs can't).

## L5: lint-clean (2026-12-21; SELF_HOSTING_PLAN §111)

Branch `lint5` from int9 785ca226. Done: klk/.kllint, `klc lint --fix` over klk (261 fixes),
klk's dead code and unread `let`s by hand, examples, tests/libtests and the guide clean,
docs/guide/.kllint, klk/tools/lint-repo.sh as gates.sh's `lintrepo` gate, the guide's
"Lints" (chapter 22) and `klc lint` in chapter 21, ARCHITECTURE §7 and invariant 39.

Open:
- **lib/ is neither fixed nor gated** (§111.2): **done in L8** (§122): `klc lint --lib`, lib's
  six hits fixed (os.kl's three by `let _ =`, a records route: §122.3), lint-repo.sh lints the
  library at klausscpu-linux and klausscpu-none.
- **tests/hw outside lint-repo.sh** (the design listed it): klc's warning tests live there
  since L7. Its real hits (unused `i` x2 and `t`, `var lv`, `var v`, random_hardware's `use
  board;`, irq_ack's `critical`) are left: editing a tests/hw program calls for a board run of
  it (the delta board rule), and a `--config` that allowed them would gate little (L8 looked,
  §122.4).
- **No tests/run/.kllint** (the design's, for the editor's noise): `klc lint` would read it and
  every tests/run `lint` record would change. For L2. L2 (§129) decided against it: tests/run's
  `lint` records are the false-positive regression set, and the four lints the design would
  allow there would drop out of it; in the editor, tests/run's programs show their lints.
- **L6** (§116, merged in int10, §119): `needless_var_self` (118) and `question_mark` (148) done
  and off klk/.kllint's `allow`. `single_match` (259) stays allowed: `klc lint --fix` has no fix
  for it (the editor offers it); L2's applyfix, or a step of its own, can do it. Off by default
  and untouched: `unused_param` 21, `needless_range_loop` 314.
- **`unused_import` for a trait used only through its methods** (tests/run/parts_shapes, P8b's
  test: `use shapes.{Named, total};` beside `use shapes;`): klc warns that `Named` is unused,
  and `--fix` removes it. Not L6's: int9's ba040c59 stored the program's `lint` and `lintrun`
  records with the warning (§113.2), so no record differs. Whether the warning is right (the
  plain `use` already brings the trait's methods in, L3's `saw_trait`) is L3's question; the
  test stays as written.
- **`?` lowers with one more tag check than `let ... else`** (the L6 review's N2): `let x = e?;`
  on an `Option` lowers as a two-arm match whose fallback arm is `kl_panic_tag` + `unreachable`;
  the let-else form went straight to the `None` path. L6's 144 rewrites added 94 such arms to
  klk/main.kl's IR and 144 to tools.kl's (klc 4 KiB larger, +0.01% instructions checking klk:
  noise). A possible codegen improvement: `?` on a two-variant enum (Option, Result) could drop
  the fallback arm, as let-else does. Changes the IR (ir.sums, build records) of every program
  that uses `?`.
- **Guide line-count compensation.** L5's guide fixes kept each chapter's line count, so no
  guide program's key moved: three shortened programs (chapters 5, 12, 14) each gained a
  sentence of prose after them. Keys by fence line make any line added before a program
  re-key all its records (21-reference's L1534 became L1546 here); keying guide programs by
  chapter and ordinal would end that.

## L8: the library linted (2026-12-21; SELF_HOSTING_PLAN §122)

Branch `lint8` from main f8e092a2. Done: `klc lint --lib` (one made-up program per library),
lib/ lint-clean (os.kl's three `unused_result`s by `let _ =`, random.kl's tests, child.kl's
`kill(self)`), lint-repo.sh's `--lib` runs.

Open:
- **`let _ = e;` of a value that owns nothing lowers through a slot** (an alloca and a copy the
  statement `e;` doesn't make; the checker turns an owner's into `e;` already). Lowering it as
  `e;` is sound (no drop either way; guide 21: `let _ = e` binds nothing), and L8 built it
  (lower.kl, a walk of the functions that have such a local), but took it back: it didn't
  spare a record here, since os.kl:191's `let _ =` moves the panic location of
  `stdin_ahead[..]` (column 18 to 26) in every program that uses `os`, and it moved the IR of
  the 7 corpus programs with such a `let _` (dyn_iter, print_os_error, closures_atomic,
  dyn_shadow_where; tests/hw closures_irq_lib, mock_devices, mock_uart_timing: register reads
  kept). A codegen step of its own if wanted (§122.2).
- **A per-site allowance.** `.kllint` allows a lint for a whole program; a lint attribute on
  the function's own line (`#[allow(unused_result)] pub fn read_all() ...`, which klfmt keeps)
  is the only way to allow one site without moving lines, and it moves the `-g` IR (the
  function's location column). Neither was needed here.
- **klc's own warnings in library code reach users** (the L8 review's n7; before L8). The L7
  lints that are klc's own warnings (`unused_unsafe`, ...) are reported wherever the checker
  meets them, library text included: `klc build`, `klc check` and `klc lint FILE` of any
  program that loads the library show one in lib/ (the review planted `unsafe { 5 }` in
  uart.kl: it showed for `use uart;` programs, examples/uart_hello.kl and two guide-18
  programs). Guide 22's "linted with its own modules" holds for the rule lints only. Moot while
  lint-repo.sh's `--lib` run keeps lib/ free of them; a filter (no klc warning in a library
  file outside `--lib`) would be the fix if one ever has to stay.

## Phase A: C3, lazy restore (2026-12-21; SELF_HOSTING_PLAN §112)

Branch `lspC3` from int9 f78bafc7; the post-h2 plan's C3.
- **Done:** a good analysis' `a` line carries its reads, program and context (lsp_server.kl
  `carried`), kept by the supervisor per document and given in the restore (`r`). The new worker
  gives an analysis back without making it when its reads find the same now and (a module's)
  `program_of` chooses the same program and context (`restore_analyses`, `Doc.restored`); it is made
  at its first use, told `R` (`restore:N`), and a death or stop there is an analysis death
  (super.kl `open_r`). `changed` and `check_disk` judge it by its reads as a made analysis. New
  fixture `lazy` (fault and batch, 2 bases and 64 records); the bench's `restore` scenario now holds
  the five's analyses (documentSymbol of each first); targets.txt `[C3]`.
- **Review fix-ups (§112.6):** a given-back analysis' first use re-reads its carried reads and marks
  every document dirty when one changed inside the batch (MAJOR-1); a first use whose module's
  program or context changed since the restore is told `A` (MINOR-2); the carry is tied to its text
  and target digest and `carried_of` is strict (NIT-2, NIT-3). New records: the multidoc fixtures
  `c3-disk-after` and `c3-disk-before` with fault specs (lspgold.py's multidoc family runs sh6.py
  `MD_FAULTS` in both forms; 16 records) and two `lazy` specs (`hover:2,analysis:6`,
  `notify:textDocument/didChange,restore:1`); the review's two mutants now fail.

Open:
- A module's analysis is given back only after `program_of` is asked in the restore, which makes
  its candidate programs' analyses there (112.3 item 1). With several programs open and a restore
  whose next use is a program-free request this is more than needed; giving the program check to
  the first use would need `check_disk` and `changed` to know the eager restore's context.
- The carried reads ride on the `a` line: about 100 bytes a read, 7.3 to 8.0 KB (71 to 76 reads)
  for klk's main.kl, check.kl and lsp_server.kl (the review's measurement, NIT-5; the first count,
  "main.kl's about 11 KB", was wrong); the supervisor keeps the last per open document. No concern:
  it reads 64 KB chunks, and the restore control is one framed message.
- An on-demand restored analysis stopped by the watchdog (`R` outside the restore) is checked by
  hand only (probe/rpath3.py); no fault spec reaches it (`hang:N` counts `A` analyses).
- A disk change between the dead worker's last read and the restore is seen by the restore (the
  analysis is made there, fresh), but, as before C3, nothing marks the documents dirty for it: the
  publish keeps the dead worker's diagnostics until the next change (pre-existing; C3 keeps the
  eager restore's behaviour). The same change *after* the restore, inside the batch of a given-back
  analysis' first use (the review's MAJOR-1), is fixed (§112.6): the first use marks every document
  dirty.
- MAJOR-1's case has no record: it needs a disk change between a batch's `check_disk` and the first
  use's read, inside one batch, which only timing gives (the review's midbatch.py: a ~1 s analysis
  of a 20,000-function program first, f.kl rewritten 0.5 s in). A fixture changes the disk between
  batches only, and `check_disk` sees that at the next batch's start. A deterministic one would need
  a test hook in the worker (a pause before the first use, or a disk write at it); not added.
  midbatch.py is the regression check, run by hand (§112.6).
- lost's `notify:textDocument/didChange,restore:1` (C1's "a death in the restore with the
  redelivery pending") no longer dies in the restore: D is given back and the redelivered change
  drops it (its record, `same-as base`, holds). The C1 review's path is now the `lazy` fixture's
  `notify:textDocument/didChange,restore:1` (the review's MINOR-3: the restore after ZM1's
  didChange death dies in ZP's analysis); its `restore:` specs cover deaths in the restore and in
  restored analyses made at first use (request, publish).
- Two `lazy` batch specs never fire their `restore:` part (`request:textDocument/hover,restore:1`
  and `,restore:2`: in the batch form the hover shares its batch with the opens; the review's
  NIT-1): records that add nothing, kept (112.4 says so).
- **P8b (module parts), at the integration** (the review's NIT-4; P8b landed separately): part files
  must be read through modules.kl's `READ_HOOK`, so that they are in an analysis' `reads` and so in
  the carry; and the restore's `program_of` check must identify a part document's module the way
  the carry recorded it. To check when lspC3 and p8b meet.
- Pre-existing, the same in K0 (asides of the review, not C3's):
  - in a directory whose name has a 0xFF byte, a hover on `d.h` in m2.kl answers `i64` over the
    whole expression instead of `fn d.h`: something in klk's module path handling isn't 8-bit
    clean (the review's oddpath.py);
  - a symlinked module replaced by an identical copy (another file, the same text) keeps a stale
    "same file" diagnostic: an analysis' reads record what was found, not the file's canonical
    identity (R2's blind spot; the review's disk2.py J). C3's first use sees such an identity
    change where the eager restore's analysis, made at the restore, didn't.
- `stress close after 67108864 bytes` was UNSTABLE again in C3's all-families `--twice` (5.86 MB,
  then 12.9 MB): the known race, untouched by C3.

## RS: seed 2 (2026-12-21; SELF_HOSTING_PLAN §117)

Branch `rs` from main af3c746c. Done: seed 2 (bootstrap/klc-seed.bc.xz, 11,117,620 bytes),
klk's own IR at fb513d09 (af3c746c's klk/, lib/ and runtime/: module parts, P8b), made with
`bootstrap/reseed.sh --with build/klc`; its source commit fb513d09 tagged `seed-2` (locally; pushed
with the merge: `git push origin seed-2`). bootstrap/ holds the newest seed only: seed 1 is in
git at fb513d09 (and behind it), where `--verify-seed` reads it. `bootstrap/build.sh
--verify-seed` checks the chain in one command (seed 1 from the Rust klc at the tag seed-1, seed 2
from seed 1's chain at fb513d09, seed 2 from itself; a later seed's source commit must hold this
SEED's earlier entries) and ends with a summary. From here klk/*.kl may use parts (P8c).

Open:
- **The tags.** `seed-2` exists in the rs worktree's repository only until the supervisor
  pushes it with the merge; a clone without it gets `--verify-seed`'s "no tag" note.
- **Lint attributes in klk stay out** (ARCHITECTURE §7): seed 2 reads them, but refuses a lint
  named after it ("unknown lint"), so the rule and klk/.kllint's `attributes no` stand. The
  guide's chapter 22 still says the seed "can't read them" (true of seed 1, and of any lint newer
  than the seed); left so no chapter 22 key moves.
- **Shallow clones** can't run `--verify-seed` (an older seed and seed 1's Rust sources are in
  history only): it stops at once with `git fetch --unshallow --tags` (the review's m2);
  `bootstrap/build.sh` itself needs only the tree.
- **The review's fix-ups** (SELF_HOSTING_PLAN §117.5, 3fae0b2b): the summary per check (M1),
  Ctrl-C and SIGTERM stop the run and its steps (m1), the history checked first (m2), each seed's
  klrt.c.xz tied to runtime/klrt.c at its source commit (m3), and the NITs. Left: a missing tag is
  a note, not a failure; a killed run of an older build.sh (no `pid` file) leaves worktrees that
  the next run only names.

## P8c: check.kl in parts (2026-12-21; SELF_HOSTING_PLAN §121)

Branch `p8c` from int11 f8e092a2. Done: module `check` is check.kl and eleven parts
(check_exprs, check_ops, check_places, check_calls, check_methods, check_closures, check_iter,
check_patterns, check_traits, check_infer, check_machine; klk/ARCHITECTURE.md §2.3's table),
moved whole by a script (~/.cache/kl-p8c-tmp/split.py, plan.py), with 11 `impl Ck` blocks split
at a section header. Proofs: the lines moved once each, the tokens the same but for the added
ones, klk's IR (main.kl and tools.kl, both targets) the same under klk/tools/irnorm.py's
normalising diff, the fixed point. sh6.py's site check takes a part's file for its module.

Open:
- **No `check_fixes` or `check_consts` part**, though the design's table had them: the quick
  fixes sit with their errors (no section of their own, §114), and the constants' sections
  (740 lines) stay in check.kl with the items.
- Free helpers used across parts stay in the part of the section they sat in
  (`builtin_range_struct`, `mutable_view`, ...). P8a (§137) moved the generic list and text ones
  (`i64_in`, `copy_spans`, `trim_both`, and ten more) to listtext.kl and LT2's rows and tests to
  plainargs.kl.
- `unmet_value` (never called, §114) moved with its section to check_traits; still a deletion
  candidate.

## Phase A: R7, a cheaper analysis (2026-12-21; SELF_HOSTING_PLAN §118)

Branch `lspR7` from int10 4bdb5f5f; the post-h2 plan's R7.
- **Done:** R7a, `KLK_PHASES=1` marks the server's analysis (`lsp.*` in pipeline.kl
  `analyze_text_m`); R7c, the drops' hover texts find a line by a binary search in a per-analysis
  newline table (drops.kl `HoverLines`, `hover_texts_all`) instead of counting from the file's
  start: 0.71 s to 0.04 s of klk/main.kl's analysis (2.69 to 2.12 s), the texts byte for byte the
  same. bench.py `--base-klc K0` (`U-base`), targets.txt `[R7]` (`U 0.8 x U-base` and C3's), the
  design's after-R4-and-R7 column renamed `[R4]`.
- **Not done:** R7b (lazy held and drop texts): after R7c they cost 40 ms (2%), and keeping the
  post-ownership program for them costs about 39 MB per held analysis (mono consumes it, so a
  copy). Reopen only if the drop texts grow costly again.

Open:
- The server's ownership stage is 1.33 to 1.46 s for klk/main.kl against the build path's 1.13 s:
  the same borrow check, slower in a heap that holds the recorded index (perf: mostly malloc and
  free). Making the index smaller, or recording it after the borrow check, would be its own step;
  malloc tunables gave 2 to 4%, within the noise.
- The incremental borrow check stays deferred (the design: whole-program sets and function order
  are part of the result).

## P9: scaffolding and names (2026-12-22; SELF_HOSTING_PLAN §125)

Branch `p9` from main d0b2cdb0. Done: `Done.func` a plain `Func` (its `None` paths gone);
`trust_gone` worded for today; lt2x.kl renamed boxviews.kl; `--help-klk` merged into `--help`
(`HELP_MORE`, after the usage; a usage error shows the usage alone); "klc", not "klk", in what
the compiler writes (decision 7), and expect.py and unitgold.py store klc's text as it is (no
`klk`-to-`klc` reading; frozen.py keeps it for its digests).

- **The renames deferred to after R4b: done in P9b** (SELF_HOSTING_PLAN §133): r9walk.kl is
  inplaceparams.kl, f8walk.kl addrviews.kl, jlib.kl libregions.kl (and its unit tests
  `libregions.tests`, tests/expect/unit-libregions.tests.txt). klk/tools/rename_p9b.py applies
  them to any tree (a branch merged after P9b: take its side, run the script again).

Open:
- pipeline.kl's pass labels `"r9_walk"` and `"f8walk"` (`check --diag-keys`' `key` lines,
  `--sh5`'s `pass` lines) are output, not module names: renaming them is a separate, reviewed
  change. Two corpus programs' comments name f8walk (tests/run/sh5f1_f8_return.kl,
  tests/fail/sh5f1_f8_swap_never.kl): their text is their records', so they were left.
- The language server's `Klk-Control`/`Klk-Mark` headers and the `KLK_*` variables keep klk's
  name (protocol and environment, not user text). lsp_log.kl's imitation of a Rust panic names
  klk/lsp_log.kl, a file.
- drops.kl's "klc bug: ... (drops.rs AD35)" still names a file of the retired Rust klc.

## Phase A: R4b, module answers from the program (2026-12-22; SELF_HOSTING_PLAN §123)

Branch `lspR4b` from d0869336 (R4a + R7 on main bcd614f3); the post-h2 plan's R4b, after decisions
9 (a), 9 (b) and 9 (c).
- **Done:** a request about a module of an open program is answered from the program's analysis
  through a document view (lsp_base.kl `View`: the module's file index, base and lines; no
  padding); every module-0 site of klk/tools/r4a-sites.txt; the outline, labels and declarations
  per module; the outline's full range (decision 7) and no module prefix in it; the document's own
  places first; E1 (a local's rename checks its own file); R4a's `KLK_LSP_R4A` switch removed.
  Parity against K0 falls under 9, 9 (b), 9 (c) and decision 7; lspgold stored by key (4,661); the
  bench's five-editor-check 2.0 to 1.0 U, five-burst-vscode 2.8 to 1.8 U, the first request about
  a module 2 s to 0.02 s.

Open:
- ~~five-burst stays at 2 U against [R4]'s 1.3 U (as before R4b): the first keystroke's analysis is
  under way when the burst's last arrives. An analysis abandoned for a newer text, or a short wait
  before starting one, would meet it (R5/R6's ground).~~ Closed by R5 (§130): a publish's analysis
  is abandoned when an edit of a file it reads is waiting; five-burst 2.03 to 1.02 U,
  five-burst-vscode 1.81 to 1.04 U. R6 (debounce) not built: nothing left to gain (§130.3).
- documentSymbol lexes the module per request (26 ms in check.kl, 16 before): keep the tokens
  with the captured tree if it matters.
- sh6.py OWN_RECORDS has one entry (`fixture lazy`'s restore death, which now poisons ZU): the
  C3 path it was written for (a death in ZP's analysis made through a module's own analysis) is
  no longer reachable there.
- **R4b's review fix-ups (§123.8):** done: completion offers only the methods of the traits the
  code sees (M1: a module answered from its program no longer gets the program's private traits'
  methods, and `x.not()`/`x.neg()` are no longer offered without `use ops;`: 3,501 records); RENAME_IR_KNOWN
  by document (m1); lspgold `--moved` (the respecced sessions' unexplained records, each read and
  listed: klk/tools/r4b-moved.txt, 60, m2); the fault fixture `crash_req` (m3);
  a failed probe under a view gives a failed analysis of the module, no second probe (m4);
  `checked_view` (n2), `same_change`'s reversion check (n3). Open: the gtraits_iter_types IR
  naming (section 2, n4).

## 2. Open: the language

- **klc's IR names a library type's argument by the program's module names** (found by R4b's
  module renames, its review's n4; SELF_HOSTING_PLAN §123.8): in tests/run/gtraits_iter_types,
  whose own iter.kl has an `Enumerate` as lib/iter.kl does, the LLVM type of the library's
  `Take` of the library's `Enumerate` is `%"struct.$iter.Take<$iter.Enumerate<Range<i64>>>"`;
  rename the program's iter.kl `Enumerate` and it becomes `$iter.Take<iter.Enumerate<..>>`, though
  the library's types are the same (the inner struct stays `%"struct.$iter.Enumerate<..>"`). A type
  argument is shown as the library's bare `iter.` unless a program module's item clashes with it,
  so IR names depend on the program's own names. Harmless (the program is the same), but it is why
  sh6.py's RENAME_IR_KNOWN has the gtraits_iter_types entry. For a klc naming fix: always the
  `$iter.` form in IR type names (then drop the entry).
- **klc's borrowing iterators' private field is readable** (found by
  LT3b's design review, NIT 2, ~/.cache/kl-lt3b-review/tools/s1.kl): a
  program can read `it.s` of an `iter.Iter<T>` and `"ab".bytes().s` (it
  compiles and prints `1ab`), and completion after `v.iter().` offers `s`.
  Kl has no private fields for klc's library types; making `s` unreadable
  would refuse programs main accepts, so LT3b leaves it (and the
  completion, which shows what a program may write). For a later step with
  library field privacy.
- **D19's debug recheck reports a false "klc bug" on `into_iter().collect()`
  of strs** (main; found by LT2's build, its probe g02; the LT2 rest
  review's M6): `let c: [dyn]str = ws.into_iter().collect();` of a static
  `[dyn]str` is accepted by every release klc, and a debug klc reports
  "klc bug: an instance ... fails a check its generic code passed: can't
  store this str in a [dyn]str array" at lib/prelude.kl's `from_iter`
  (`append(&v, x)`): the recheck reads `IntoIter<str>.next`'s
  `Option<str>` payload as non-static. Debug builds only; LT1's and LT1x's
  debug klcs say the same. **Fixed** in LT3b (plan §38.34.12, G, LD472):
  the recheck reads klc's owning iterators' strs as static, release
  unchanged; g02 is tests/run/lt3b_g02_into_iter_strs.
- **V-a's "keeps it" note can name an unrelated `impl`** (found by
  milestone E's design review, m1; plan §35.17): **fixed** in milestone
  E's build (`conj_why`: the failing conjunction's members only;
  tests/fail/viewparams_why_fail).
- **The scan of J's names reads klc's libraries** (found by milestone E's
  design review, m4; plan §35.17): **fixed** in milestone E's build (the
  scan reads only the program's files, ED29; `use os;`, `use board;`,
  `use text;` programs no longer load J's regions).
- **V-a judged a type with several `impl`s of a generic trait by the
  first** (main; found by milestone E's verification, MAJOR 1, c1.kl): a
  keeping `impl Eat<i64> for Bag` after a harmless `impl Eat<i32> for Bag`
  was accepted with a view instance. **Fixed** in milestone E's build
  (Ef-8: `override_params`, every `impl` whose trait arguments fit;
  tests/fail/viewparams_impls_fail).
- **Handlers name klc's library for E's methods** (milestone E, ED32): a
  `collect`, `partition`, `unzip` or `extend` in an interrupt or `every`
  handler is refused at the `append` inside lib/prelude.kl, lib/iter.kl or
  lib/slice.kl, the note naming the library function reached; naming the
  program's call needs the handler analysis's call facts to keep their
  spans.
- **`take` of a `str` says "it holds a closure"** (found by milestone E's
  design, plan §35.17; probe ~/.cache/kl-e-tmp/p/p5.kl): `take(&v[i])` on
  a `[dyn]str` element is rightly refused (a `str` has no zero value), but
  with V-a's message for a closure holding a view ("`take` can't empty
  this `str`: it holds a closure that holds a view"). The words should
  say a `str` is a view.
- **Floating point** (`f64`): **done** in milestone N (§1b): software
  float through compiler-rt on KlaussCPU. `{:e}` and `{:.Ne}` formatting
  (`fmt.sci`, `fmt.sci_fixed`) and all of Rust's f64 constants: **done** in
  milestone Q2 (Q2-11, Q2-12). Left: `f32` (Graham: not wanted), `{:E}`,
  Rust's unstable constants (PHI, EGAMMA, SQRT_3, ...), a faster shortest
  printer (Ryu) if printing floats turns out to matter.
- **User-defined generics and traits**: **done**: generics in milestone U,
  traits in milestone W (§1c; plan §25: `trait`, `impl Trait for T`, the
  prelude's traits, `#[derive(PartialOrd, Ord)]`, `drop`/`Drop`,
  `Formatter`, lib/cmp). Left (plan §25.12): iteration over user types
  (`Iterator` needs associated types), operators and conversions as traits
  (`Add`, `Index`, `From`: generic traits, associated types), `Default`,
  `Hash`, ordering of sequences, tuples and `Option`s of non-integers, a
  `sort<T: Ord>` (**done** in J-b: `xs.sort()`, plan §30.19) and a growable `Vec`-like library type, a closing `Drop`
  for `os.File`, `dyn Trait`, blanket and per-instance `impl`s, generic
  traits, associated types and constants, `where`, `<T as Trait>::f`,
  `unsafe trait`; the handler rules' exact instances (WD16's worst case).
  Graham (2026-11-25, §1d): three later milestones recorded from these.
  **Automatic drop at scope end (RAII)**: **built** in milestone A (§1e, plan §27; to be reviewed). Chosen as milestone A (§1e): a value with a `Drop`
  or owned memory dropped when its owner goes out of scope, unless moved;
  it reverses WD7's "never automatic" and touches every program with
  owners, the leak check and handlers, so it needs a design of its own and
  a compatibility story for existing programs (explicit `free` and
  `drop`). **Generic traits, associated types and constants, `where`**:
  **chosen** as milestone I (§1f). **`dyn Trait`**,
  candidate (vtables, fat pointers, views and ownership of trait objects).
- **A loan hole in main's two-phase arguments** (found by milestone I's
  core review fixes, plan §28.19): `add_to(&*get_mut(&vn, 0), peek(&vn))`
  compiles: the reborrow `&*` of a call's writable result is reserved as a
  call's argument, and the reservation covers the call's own loan, so
  `peek` reads `vn` while `get_mut`'s view of it is in use (Rust refuses
  it). Not a memory error today (klc emits no `noalias`). Fixing it
  refuses programs main accepts: **approved** by Graham (2026-12-01, §1f)
  as a small milestone of its own, before klc emits `noalias`; I's `c[i] op= v`
  through `index_mut` is already refused (Ia-f3). **Fixed** in LH1 7dd4b58 (branch
  `loanhole`, plan §29): a reservation covers the new loan only, so an
  argument made through a writable view in use (a call's result, a view
  variable, a parameter's derived view) keeps that view in use until the
  call; plain places keep two-phase. Main's programs: 0 newly refused, 0 IR
  differences; 74 of 400 generated programs newly refused, each refused by
  rustc. The `index_mut` case still behaves as Ia-f3 made it
  (fail/gtraits_index_assign_loans.kl, which now also has the hand-written
  `&*get_mut` form). Decided by Claude, for Graham to review: LH1–LH3.
  **Adversarial review** (2026-12-01, ~/.cache/kl-loanhole-review/review.md:
  0 BLOCKER, 1 MAJOR, 1 MINOR, 3 NIT): **fixed** in LH3 baa2e61–LH4 (plan §29
  "The review's fixes": the same-view exemption needs every view the
  argument was made through, over all the reading view may hold, so a view
  joined from a view and its reborrow is refused and cursors' same-view
  reads compile again; `c[i]`'s calls marked; the guide's example and
  wording). Against main: 0 newly refused, 0 IR differences in the
  repository and the guide; 74 of 400 and 60 of 250 (cursor) generated
  programs newly refused, each refused by rustc. **Verification**
  (2026-12-01, verify.md: 0 BLOCKER, 1 MAJOR): a reader that is the
  source on one path and the argument's view on another
  (`peek(if d { v } else { r })`) passed LH3's union of loans; **fixed** in
  LH5 (plan §29 "The verification's findings": the same view decided by
  value, on every path). Against main: still 0 newly refused and 0 IR
  differences in the repository and the guide; 74 of 400 and 74 of 320
  (cursor, with either-readers) generated programs newly refused. **Merged**
  eb643e0 (2026-12-01) after the board tests.
- **A tuple of views counts as one view** (found by the loan hole's
  second verification, ~/.cache/kl-loanhole-review/verify2.md): `let t =
  (get_mut(a, 0), a); add_to(&*t.0, peek(t.1));` compiles, a writable
  view and its source read through one tuple (rustc: E0502). Older than
  LH: main also accepts `let x = peek(t.1); add_to(t.0, x);`, because a
  tuple holding views is one view to the borrow checker (plan §9). Not a
  memory error today (no `noalias`). To close before klc emits `noalias`,
  with views in structs (milestone V), where a tuple's fields get loans of
  their own. **The aliasing half closed by TH** (plan §31, THD5): `let t =
  (get_mut(a, 0), a)` is refused where the tuple is made, so after
  construction a tuple's elements are apart and the copy out of one and
  the write through another touch places apart. **What stays is
  precision, V's** (refused where rustc accepts, no hole): a copy out of
  one element of a tuple holding views keeps every element's places in
  use (`t = (&p.x, &q.x); let u = t.0; q.x = 5; print(*u)`), and a call's
  arguments or a closure's captures taken from one tuple's elements are
  two views of one place (`two(t.0, t.1)`; TH's "parts" (THD2) could
  extend to `Ev::Args`/`Ev::Captures`, but that accepts programs main
  refuses: left for V, with per-field loans).
- **A tuple of aliasing views is a use after free on main** (a soundness
  hole, found by J-a's second verification, ~/.cache/kl-closures-review/
  built/verify2.md, note; p/a9c.kl). Older than J, and worse than the entry
  above says: a tuple literal's view elements are never checked against
  each other, and a tuple's views share one loan, so a copy taken out of
  it doesn't conflict with a write through another element:
  ```kl
  fn bad(t: (str, *String)) { let u = t.0; *t.1 = format("replacement text that is long enough"); print(u, "\n"); }
  fn go(n: *String) { let s: str = *n; bad((s, n)); }
  fn main() { var name = format("original text, heap allocated, long"); go(&name); free(name); }
  ```
  Main eb643e0 compiles it; under `--checked` it panics "use after free",
  and the plain build prints freed bytes (rustc refuses the twin, E0502).
  Through a closure capturing that tuple it is the same hole (p/a9t.kl;
  J's Ja-f13 doesn't close it: the tuple is one capture). Suggested fix:
  check a view tuple literal's elements apart where it is made, as a
  call's view arguments are (`Ev::Args`) and, since Ja-f13, a view
  closure's captures (`Ev::Captures`, branch `closures`): two elements
  viewing one place, one writably, refused. It refuses programs main
  accepts (`(p, p)` with `p` writable, `(s, n)` above), so the governing
  rule needs Graham: **for Graham: a small milestone like LH.** Not fixed
  in J (decided by the coordinator: the governing rule stands). **Chosen** by Graham as milestone TH (2026-12-01, night, §1g).
  **Fixed** in TH (branch `tuplehole`, plan §31): a tuple's views are
  apart, as a call's view arguments are: two elements of a tuple literal
  that view one place, one of them writable (by its type), are refused
  where the tuple is made (`Ev::Elems`), and so is a view given to an
  element of a tuple that holds a view of the same place (`t.0 = s`,
  `Ev::ElemAssign`). Elements taken out of one tuple and put together
  again stay apart (`(t.1, t.0)`, `let (x, y) = t; (y, x)`, `((x, 1),
  y)`). Every construction that puts several views into one value is
  listed in plan §31 with its decision (arrays, structs, user enums and
  type parameters can't hold views; `Some((..))`, nested tuples, returns,
  function values, closures capturing a tuple and view closures as
  elements are tuple literals, checked). a9c, a9t and 20 probe forms newly
  refused, each refused by rustc; decided by Claude, for Graham to review:
  THD1–THD6. **The review** (~/.cache/kl-th-review/review.md: 1 BLOCKER,
  3 MAJOR, 3 MINOR, 2 NIT; plan §31.1) found a use after free TH1 still
  accepted, through a call's tuple result (`bad2((sw(t).0, t.1))`), and
  programs newly refused that don't alias; **fixed** in TH-f1–TH-f4: the
  parts are a dataflow in loans.rs (a tuple's value and where each
  variable's views lie in it), per-loan writability, read-only parts.
- **TH's compile time** (plan §31.4, §31.5): TH's must-apart facts and
  elements' loans cost about 2× main's borrow-check time on huge
  generated functions (big203: 22.7 s → 45.8 s; a 120-operation random
  function up to 2.8×), and a tuple literal of n views n²/2 facts (512
  views 0.5 s); the repository's programs compile as on main. **Accepted
  by Graham** (2026-12-02), to be optimised later: facts stored per value
  rather than per holder pair, the validity facts implicit (a tuple
  value's own elements are apart by its type), the fixpoint's states
  shared between blocks. Also (the fifth verification's MINOR 1, plan
  §31.6): m copies of one n-view tuple all live at once cost about
  m²·n²/2 facts, each copy deriving facts with every other copy's
  holders: 64 views × 16 copies 1.4 s / 120 MB, × 32 6.8 s / 422 MB, × 64
  35.6 s / 1.64 GB (main 0.01 s / 11 MB); the same copies each dead after
  its use 0.56 s / 13 MB. Left as is (contrived; Graham accepted TH's
  compile cost): the fix is to answer facts between copies of one value
  from the value's own, by its `Vid`, rather than storing them.
- **klc's time is exponential in a `.filter` chain's depth** (found by KF1's fix check, on main too;
  ~/.cache/kl-kf1-review/slow/): each `.filter(...)` of a chain doubles the time, the
  `Filter<Filter<...>, closure>` types apparently walked without sharing. Debug klc at load ~11: 12
  filters 1.2 s, 14 3.0 s, 16 6.7 s, 17 12.5 s, 18 26.1 s; release klc 16 1.2 s, 17 1.8 s, 18 3.7 s
  (main's 1.2, 1.75, 2.9 s). Mono's nesting limit of 18 bounds it, and
  fail/lt2w_fr1_g07_deep_ro_filters.kl is exactly 18 deep: the debug suite gives tests/fail 90 s
  (KF1), not 30. **Fixed in KF2** (KF2-1, "Fixed during self-hosting (KF2)" in §1h): `view_targets`
  keeps its answers for its outermost call; 18 filters 0.2 s in debug.
- **Errors that hid each other** (main's, found by milestone TH's fifth
  verification; plan §31.6): `Loans::run` drops an error that another
  hides (`same`, `here` by priority, `mutual` by order), and three errors
  at one call could hide each other in a cycle, so main told none and
  accepted a use after free (`pick(&LOG[0])` growing `LOG` while a copy
  of the last time round's view is in use; rustc refuses the twin,
  E0499). **Fixed in TH** (TH-f20): an error that no told error hides,
  directly or through others, is told, the most telling first;
  tests/fail/hide_cycle.kl. Main's other diagnostics unchanged.
- **A closure called on a copy at a generic instance** (a soundness
  hole on main, found by V-a's design review, ~/.cache/kl-va-review/
  design-review.md, BLOCKER 2): a `move` closure made in a generic body
  with state of its own and a capture of `f: F` became a view at the
  instance whose `F` is a view closure, and a call through an
  `Fn`-family bound (`apply3<G: FnMut>`, `*G`) ran its body on a copy:
  its state was lost (`301` where rustc prints `303`), a copy's `append`
  freed the `[dyn]` array the closure still held (`--checked`: use after
  free), and an `FnOnce` call of it was never dropped (a leak). Approved
  by Graham (2026-12-02) as its own small fix. **Fixed** (fix CC, branch
  `closurecall`, plan §33): a closure is called in the receiver mode its
  body was made with (its template's), at every instance; also the
  `FnOnce` call's `drop` of a closure owning a `Drop` type, klc's internal
  error on main, and two instances of a closure made over another
  template's closure sharing one LLVM type name (clang refused the IR).
  Decided by Claude, for Graham to review: CC-D1–CC-D3.
- **Operators and indexing skip the view checks** (a soundness hole on
  main, found by V-a's third verification, ~/.cache/kl-va-review/
  verify3.md, MAJOR 2): `t + L { .. }` on `t = (|| k, 1)` through `impl<A:
  Fn() -> i64, B> Add<L> for (A, B)` compiled though `t.add(L { .. })` is
  refused (U: no view is a type argument): an `impl` boxing `self` kept the
  view closure past its block (main printed 999 from freed memory;
  `--checked`: use after free), one making a zeroed `A` called a null
  closure; the same for `+=`, `t[i]`, `t[i] = v`, `&t[i]`, `Option`s, `Result`s,
  plain views, and `?` converting an error into a view-holding tuple.
  **Fixed** (fix OP, branch `opcheck`, plan §34): every implicit trait
  call's type arguments go through the explicit calls' check
  (`targs_ok`), with a note naming the call. Decided by Claude, for Graham
  to review: OP-D2, OP-D3; OP-D1 (refused exactly where the method call
  is, also where the body would be sound and rustc accepts the twin,
  p5/p8) accepted by Graham, 2026-12-02.
- **A view struct's trait result through an associated type was read as
  static** (a use after free on main 128c315 and LT1; found by LT2's design
  review, ~/.cache/kl-lt2-review/rest.md, BLOCKER 4, `m01`): `impl First
  for W { type Out = str; fn first(self) -> str { self.s } }` on a view
  struct `W`, then `let x = w.first(); keep.push(x);` into a global
  `[dyn]str`: own.rs judged the call by the trait's declaration (`->
  Self.Out`, no source), so the `str` counted as static; main printed freed
  memory, `--checked` panicked, rustc E0597. Seventeen tested routes of
  the class (a global, a field, an element, an enum value, `var self`,
  through `*const W`, a template's body, a parameter, a method's own type
  parameter, an overriding provided method; and, from the independent
  review, a view enum's `impl`, an LT-S owner's element, an owning view
  struct by value, an `impl` written `-> Self.Out`), each accepted. **Fixed** (fix
  OWNFIX, branch `ownfix`, plan §38.33): own.rs takes the `impl`'s own
  function, as borrow.rs already did (Vbf-2, LD350), and fails closed where
  a declaration can't vouch (LD351). Cost (LD353, sound programs now
  refused, Kl-only): the result is judged as main judges the inherent
  `w.get()`, never static, so every storage of it is refused, local or
  not (a local array, struct, enum or `[dyn]str`), whatever the struct
  holds (also `W { s: "lit" }`, whose `W<'static>` twin rustc accepts). Left (LD352):
  the raw-pointer escape warning doesn't follow view structs (warning
  only). Decided by Claude, for Graham to review: LD350–LD353.
- **Capturing closures**: an open question since the plan (§8): who frees
  the environment under manual memory? Probably won't do; a function value
  plus a context pointer covers hardware code.
- Tuples, nested patterns, `as` to enums and bool, ranges with a step,
  labels on blocks, orderings on strings: **done** in milestone Q (§1b).
  Range patterns, `x @ p`, `..` in tuple and variant patterns: **done** in
  milestone Q2 (§1c, Q2-1 b497e14); range values, `Range<T>` and
  `RangeInclusive<T>`, with `contains`, `is_empty`, `len` and `for` over
  them with `.rev()`/`.step_by(k)`: **done** in milestone Q2 (Q2-3). Order
  on structs and enums (Rust's `derive`): **done** in milestone W. Iterator
  values, `for` over a type of yours and the adapters and consumers that
  take no function (`zip`, `enumerate`, `take`, `skip`, `chain`,
  `step_by`, `peekable`, `sum`, `count`, `max`, ...), ranges as iterators,
  `into_iter()` of `[dyn]T` and `box []T`: **done** in milestone I-b (plan
  §28.21). Left: the adapters that take a function (`map`, `filter`,
  `fold`: closures, below); iterators over borrowed data (`xs.iter()`,
  `IntoIterator` for views of collections: structs holding views, plan
  §28.15), `collect`, the growable vector's methods and `rev()` as an adapter
  (`DoubleEndedIterator`): **built** in milestone E (plan §35); left:
  `ExactSizeIterator`/`size_hint` (so `rev()` after `enumerate`, `zip`,
  `take`, `skip`, `step_by`; `rposition`), `flat_map` from the back,
  `drain`, `cycle`, `fuse`; a struct's field named like an
  `Iterator` method (`count`) hides the method on that type (W's order:
  fields first; Rust's method syntax finds the method), plan §28.21 IB17.
- **Modules**: directories of modules (`use a.b`), `pub use` re-exports,
  glob imports, private fields; separate compilation (today every module is
  compiled every time).
- **Ownership rules that are coarse** (chapter 18): one array's elements are
  one place, a view of a global owner can't be held across a call, `for`
  can't bind owning elements, a returned view borrows all of its argument.
  Storing views needs lifetimes, which Kl chose not to have.
- **Leaks at compile time**: they stay a run-time check (`--leak-check`) by
  decision (milestone D).
- **Self-hosting** (klc written in Kl): not started.
- **C interop beyond F**: varargs (`printf`), C globals (`extern let`/`extern
  var`), a Kl library without `main` for a C program (`klc build
  --lib`), C unions and bitfields (`union U { ... }`, `name: T bits N`):
  **done** in milestone Q2 (Q2-14 91947be, Q2-15 996c2de, Q2-16 3573c0e,
  Q2-18). Left: C calling Kl through function values, thread-local C
  variables (`errno`), structs through `...`, a variadic Kl function, a Kl
  library on bare metal, anonymous unions and structs (named fields
  instead), bitfields in packed structs or of enum types.
  (`noreturn` C functions: `-> !`, milestone S.)

## 3. Open: systems and hardware

- **ld.lld's "InputSection too large for range extension thunk" message prints a garbage offset**
  (for Graham, the toolchain; cosmetic): klausscpu-llvm lld/ELF/Relocations.cpp builds it with
  `isec->getObjMsg(src - (os->addr << isec->outSecOff))`, a shift where an addition was meant
  (`src - (os->addr + isec->outSecOff)`), so it named `.text+0xfff15f000016a168` for klk (KF4).
  The error itself is right. (Whether upstream LLVM has the same line isn't checked.)

- **Intrinsics**: **done** in milestone H (`use cpu;`: system registers,
  the cycle counter, WAIT, DELAY, fences, the cache operations, DCBZ).
  Inline assembly in the language: **won't do** (Graham, 2026-11-24:
  intrinsics only). The TLB instructions (TLBWI, TLBR, TLBP, TLBINV) and
  SYSCALL: **done** in milestone Q2 (Q2-5). Left: LR/SC as raw intrinsics
  (the atomics cover them).
- **Atomics**: **done** in milestone H (methods on `shared` integers and
  through pointers, SeqCst); weaker orderings (lib/atomic.kl) and atomics
  on `bool`: **done** in milestone Q2 (Q2-8). Left: atomicity against DMA
  (the hardware has none).
- **Memory layout**: **done** in milestone H (`size_of`, `align_of`,
  `offset_of`, packed and aligned structs, `#[align(N)]`,
  `#[unsafe(link_section)]`). Left: a variable at a fixed address (needs the
  runtime's linker script to leave memory free), packed or aligned structs
  by value across C. `packed(N)` and heap allocation aligned beyond 8:
  **done** in milestone Q2 (Q2-6, Q2-7).
- **Interrupt handlers under Linux**: only `every` (several since
  milestone Q). A one-shot timer for the next due handler instead of a tick
  at the gcd of the periods: **done** in milestone Q2 (Q2-10; the gcd
  warning is gone). Left: bare metal still ticks at the gcd (its timer has
  only a period register, whose write restarts the count).
- **The mock**: device behaviour **done** in milestone H (time, the timer
  and its pending bit, the UART's TX and RX FIFO and status, the cache
  controller, a system-register file). Left: the blitter, SD, Ethernet,
  crypto and TRNG, and interrupt dispatch on the PC (no handlers run
  there).
- **SVD import**: generating device descriptions from a device file instead
  of MMIO_MAP.md.

## 4. Open: tooling

- **`klc lint`, left for its later steps** (the lint design, ~/.cache/kl-posth2-tmp/lint-design.md;
  SELF_HOSTING_PLAN §86 and §90; found by the L1b review, 2026-12-19):
  - **L7's list** (L7 done, §97; what is left of it):
    - ~~**`all_zero_drop` follows the levels only part of the way.**~~ Done in L7 (§97): an
      `#[allow]` around the literal silences it in `klc` as on the type, and `klc lint` gives it
      every level (`#[deny(all_zero_drop)]` and `-D warnings` make it an error there).
    - **A handler or a `test fn` takes no lint attributes** (found in L7, §97; the L7 review's
      NIT 2): `useless_critical` is reported only in an `interrupt` or `every` handler's body,
      and `wait_without_timeout` also there, and a handler takes no attributes, so in `klc
      build` nothing can allow them there; likewise no klc warning inside a `test fn` can be
      allowed in `klc build` or `klc test`. `klc lint` can (`-A NAME`, a `.kllint`). The
      design's 2.3 lists the places lint attributes go, and handlers and `test fn`s are not
      among them (an attribute there is refused, and since L7 it silences nothing either:
      §97.6): letting them go before `interrupt`, `every` and `test fn` (parser.kl
      `at_attr_target`, attrs.kl, klfmt) is a small language change for Graham to decide,
      both at once.
    - **Left from the L7 review's NIT 4** (for L5 and L2):
      - `klc lint` on a program with errors renders klc's own diagnostics as `klc check` does
        (`report` → `render_all`): a named warning there ignores `-A` and `.kllint` and has no
        `= note: lint` line. Since the run exits 1 for the errors anyway, it matters only for
        what the user reads. L2 (SELF_HOSTING_PLAN §129) kept it so in the editor too: a program
        with an error shows klc's warnings as `klc check` does (with their names as codes).
      - The guide's reference (21-reference.md, about line 1033, and its warnings table) still
        presents `#[allow(all_zero_drop)]` on a type as the only allowance: it should name the
        thirteen and the item scopes (L5's documentation).
      - ~~The editor's `#[allow(` completion (lsp_complete_traits.kl, about line 238) offers only
        `all_zero_drop` (L2's, as below).~~ Done in L2 (§129): `#[allow(`, `#[warn(` and
        `#[deny(` offer every lint and group.
    - **The registry's format and its guard.** expect.py's `lint-cli --names` check is only as
      strong as tests/lint/registry.txt, which the same change can edit: removing a name from
      lintnames.kl and from registry.txt together passes. Check registry.txt against the merge
      base's copy (`git show main:tests/lint/registry.txt` must be a prefix of it), or pin its
      line count elsewhere. The check also calls a change of a name's group or default level
      "not append-only": L7 (which gives klc's warnings their groups and levels) and the design's
      "retired" marker need a format that allows a change of group, level or status.
  - **The props gate's rename sample** (sh6.py `props`) takes every 4th program by index, so
    any new corpus file reshuffles about 38% of it (L1b's tests/run/lint_attributes.kl swapped
    269 of 715 programs, and the count fell from 20,061 to 19,971 with no coverage lost). A
    sample keyed on each program's digest would keep the counts comparable between runs.
  - ~~The language server's completion after `#[allow(` still offers only `all_zero_drop`
    (lsp_complete_traits.kl; L2's).~~ Done in L2 (§129).
  - **The L1a review's NITs** (~/.cache/kl-lint1a-review/review.md, "New findings"; recorded at
    the int5 merge, SELF_HOSTING_PLAN §94):
    - **R1: a line comment between `let _ =` and the call is still a false positive.** `let _ =
      // on purpose` with `rd(1);` on the next line is reported as `unused_result`: the walk-back
      skips block comments but not a `//` line. Its `--fix` is refused ("1 fix not applied"; the
      edit would give `let _ = let _ = ...`), so nothing breaks. Fix: after skipping white space,
      if the previous line holds `//` outside a string, skip back over that comment.
    - **R2: `unused_variable`'s `_name` check (`taken`) is broad.** A closure's own unrelated
      `_q` refuses `q`'s fix, and any global or function named `_k` anywhere in the program
      refuses every `k`'s fix. Safe false refusals, with a correct help.
    - **R3: `FIX_BY_FIX = 8`.** One bad fix among more than 8 of one lint in a file refuses them
      all ("10 fixes not applied (unused_variable 10)", 9 of them good). Reported, so safe.
      Bisecting the lint's fixes would keep the good ones at about log2(n) extra analyses.
    - **R4: "remove it" is offered for a struct pattern's field binding.** `let S { _f, f } = s;`
      gets "remove it, or rename it ...", but removing `f` from a struct pattern without `..`
      doesn't compile. Help text only.
    - **R5: `has_effect` doesn't count a raw-pointer dereference.** It can fault, so the "remove
      it" help could hide a crash. Rare in user code.
  - **`#[allow()]` on a type: accepted before L1b, refused since** (the L1b review's write-up
    NIT; recorded at the int5 merge, §94). klc before L1b (lint1a's, and presumably seed 1)
    built `#[allow()] struct S` and `#[allow()] enum E` (an empty lint list on a type) with no
    message; L1b refuses every empty `#[allow()]`, `#[warn()]` and `#[deny()]` (attrs.kl
    `lint_attrs`, tests/fail/lint_attributes_empty.kl). It is the one form L1b turns from
    accepted to refused. Nothing in the repository or the probe corpus uses it, and klk has none,
    so the seed's acceptance doesn't matter; a note for the language's change log.

- **V-a's tools, the wider listing** (plan §32.28 VA38): `klc doc`'s
  "View parameters" for structs', enums', `impl`s' and traits' parameters
  and on the library's pages (`Iterator`, lib/iter.kl), and a hover on a
  generic call showing what its result borrows (§32.12's first design).
  Built: a function's own parameters, in a program with a closure.
- Language server: **rename**, **signature help**, **quick fixes**: done
  in milestone L (§1 L, plan §18). Left: renaming a module (its file),
  devices and registers; quick fixes that aren't mechanical.
- **`klc doc`**: reference pages from `///` comments, for the libraries
  first. **Done** 2026-11-24 on branch `klcdoc` (milestone G, plan §19;
  G1–G5): `klc doc FILE|--lib`, `klc test --doc`, the libraries' doc
  comments, the guide's appendix D and chapter 10's section. Merged 23b51b2;
  board: Linux 416/416 normal and checked, the board's klc 55/55. **Decided by Claude, approved by Graham on 2026-11-24** (plan
  §19 has the reasons): `//!` for a module's introduction; pages not
  type-checked; `klc test --doc` separate from `klc test`; an unlabelled
  fence is Kl; the guide's section in chapter 10, not 19 (milestone L edits
  19); after L merged (G10), the language server's built-ins come from
  klc doc's table (src/doc_builtins.rs, G11): one table for both.
  An independent review's fixes (G7 onwards, plan §19 "Review"; decided by
  Claude, approved by Graham on 2026-11-24): a module's code spans no longer link to
  the program's items (major); examples' items hoisted (a plain `let`/`var`
  at column 0 stays a statement), `fn main` found as tokens, rustdoc's
  info strings and warnings, nesting capped at 64 and linear closer
  searches, the guide's build failing loudly, and the nits.
- The VS Code extension restarting only on a rebuilt release klc: **done**
  in milestone Q (0.5.3: the newer of the checkout's release and debug klc,
  both watched).
- **Won't do (the Rust klc retired at h2):** **The debug build's `expr_inner` frame against the test thread's 2 MB**
  (found by LT1p-c's full checks, 2026-12-07): `lsp::tests::
  fuzz_every_position` runs the checker on a test thread's 2 MB stack,
  not klc's `STACK`. On tests/run/gtraits_adapter_chain20 it nests 23
  `FnChecker::expr_inner` frames: at 0xfc58 bytes each (LT1p-c11, 64,600)
  the debug build overflowed (1.99 MB over the innermost 101 frames);
  main 7a39768's is 0xf7c8 (63,432) and lt1pc's after LT1p-c13 0xf958
  (63,832), both passing with little to spare. Any code added to
  `expr_inner` can break it again, on main too. Fix: run the test on a
  thread with klc's `STACK`, as `fuzz_broken_text` does (W33), or shrink
  `expr_inner`'s frame (arms out of line, as LT1p-c13's `f8_addr_of`).

- **R2 review follow-ups (phase A2, 2026-12-19; SELF_HOSTING_PLAN §89.6; review ~/.cache/kl-lspA2-review/review.md):**
  - **Symlink retargeting (MINOR 1):** a module's identity is `process.canonicalize(path)`
    (modules.kl `identity`) and lsp_base.kl `canonical` (behind `same_file`) remembers realpaths for
    the life of the process. Neither is in an analysis' `reads`: a symlink retargeted to a file with
    the same text keeps the stale identity (`use al`, `al.kl` a link to `m.kl`, then to a copy: the
    kept analysis still treats `al` as `m`). The same as before R2 and as `KLK_LSP_NOCACHE=1`: not a
    regression, and stated as an exception in lsp_server.kl's header invariant. Closing it: store
    `canonicalize(path)` in `ReadRec`, compare it in `check_disk` and `reads_hold`, and make the
    memo not outlive a batch. Reproduction: `python3 -B ~/.cache/kl-lspA2-review/scen.py symlink_file_retarget`.
  - **A fault form of the two-programs fixture (MINOR 4):** no fault or batch spec targets R2's new
    paths: a death in the analysis `analysed`'s recheck makes (`program_of` choosing a program again
    while a kept module is used), or a death after a `check_disk` drop. A fault form of the
    multi-document two-programs session, with quartile `analysis:N` specs, would cover them, and R3
    and C3 too. (`two`'s three hand-written lockstep specs, `analysis:4,analysis:5`,
    `analysis:4,analysis:6` and `analysis:2,analysis:3,analysis:4`, no longer fire in the lockstep
    form and are named by `specs_of`'s warning; batch fixture two still has them.)
  - **NIT 1, the bench's two-programs number:** the digest build measured 11.04 s (4.30 U) against
    9.86 s (3.50 U) for the texts-kept build at the same analysis count (3 on R2, 4 on lspA1; main.kl
    is kept because it uses neither lsp_server.kl nor super.kl). Probably noise: re-run
    `bench.py --only two-programs` on an idle machine, and say in §89.4 why the gain exists.
  - **NIT 2, `read_open` reads a missing or unreadable file twice:** it returns None and the loader
    reads it again, so a file created between the two reads is recorded Missing but used as Text
    (healed at the next batch unless it is deleted again first). Closed by letting the hook return a
    `paths.Read`, so the loader never re-reads.
  - **NIT 3, the cache check and failed analyses:** under `KLK_LSP_CACHECHECK=1` the fresh pass makes
    analyses the server would not (with a KLK_LIB library file edited on disk it reaches
    `check_lib`'s `os.exit(2)` a request early and the worker dies: `checked_request`'s comment should
    say so; props edits no lib/); and a failed analysis records no `reads`, so a disk fix of the file
    that made it fail is retried only at the next document change (as before R2). Keeping a failed
    attempt's reads would make it exact.
  - **NIT 4, wording:** `Found`'s "about 2^-128" should say the two hashes are non-cryptographic
    and that single-region edits of equal length cannot collide; §89.1's "klk's modules are about
    6 MB" against the design's 2 MB (the code says 6.7 MB, correct).
  - **A cheaper `check_disk` (MINOR 2):** about 6 ms a batch with klk open (a hover batch: 0.7 ms on
    lspA1, 6.6 to 7.8 ms on R2), growing with the workspace. Size from `fs.Meta` alone is not enough
    (no mtime or inode in the library); or skip it when the previous one is under, say, 100 ms old.
    The bench's `hover-only` scenario (§89.6) tracks it for R3 to R7.

- **R3 follow-ups (phase A3, 2026-12-19; SELF_HOSTING_PLAN §92):**
  - **The cache check under faults:** `KLK_LSP_CACHECHECK=1` on the fault and batch records (lspgold
    given a klc that sets it) differs on 415 of 904 records (413 on lspA2): the kept answer comes
    from a failed or poisoned analysis or probe while the fresh pass ignores faults and poison, and a
    `published:N` death loses the publish the check holds captured. Skipping the comparison for a
    request or publish that read a failed analysis or probe, and emitting the captured publish before
    the `published:` fault, would make it a gate over the fault families too (§92.6).
  - **A fault form of the two-programs fixture** (the R2 review's MINOR 4) would also cover R3's
    path: a death in the program analysis `program_of` makes for a skipped module during `publish`.
  - **Decision 9 (b)'s fallback (§92.8, §92.10) costs memory and one cold keystroke** once the
    program's file has had an error: with the five open, the keystroke that first breaks main.kl
    analyses the four modules on their own (12.5 s, about 4.4 U), and the worker keeps them, about
    470 MB against 165 MB, **after main.kl is fixed too**, until a module or what it reads changes
    (they don't read main.kl; later breaks reuse them, 0.5 s). Dropping them gives back only about
    20 MB of RSS (glibc keeps the freed heap), so in practice the worker stays near 470 to 490 MB
    for the rest of the session (R3 clean 210 MB, lspA2 545 MB). Since §92.10 the fallback runs only
    when the program's pre-mono errors are all in its own file, so a module's own error (the
    common case while typing in it) costs nothing extra. R4 (module answers from the program) and
    R7's peak targets should be measured over a session that breaks main.kl. Options: the runtime
    calling `malloc_trim` after dropping analyses (untested), or the checker change that removes
    the fallback: carry on into the ownership and borrow checks for the modules whose own earlier
    phases are clean, so the program's analysis itself shows their errors.
  - **The fallback names the module's items bare** (§92.10): its diagnostics come from the
    module's own analysis, so a message reads "box Cell" / "W<...>" while the program's file is
    broken and "box m1.Cell" / "m1.W<...>" once it is fixed (never two copies: the phase cut and
    the other analyses' check keep them apart). A module analysis naming its root from the
    program would remove the flip.
  - **The fallback misses context-dependent errors** (the 9 (b) review's MINOR 2, §92.10; recorded,
    not fixed): `hides` assumes a module with an error of its own in the program's analysis has
    its own analysis stop at that phase too. Not so for an error that depends on the program's
    file: a module's variable used by main.kl's `every` handler and by the main program "must be
    `shared`" (contexts.kl, a front-end error in the module's text), which the module's own
    analysis (no handler) doesn't report. While that error stands, the module's later errors (a
    borrow error) stay hidden: R2 showed both, K0 and R3 the shared-var error alone (sc7.py
    `shared`; `klc check` of the module agrees with R3). Not a regression from K0, rare, and the
    module isn't shown clean. Since §92.10 `falls_back` also skips such a program (its error is
    in a module), so the class stays out of the fallback anyway.

## 5. Checks still to run

- **JTAG debugging: tried on 2026-11-23**, with the CPU session's debug
  bitstream (debug_66d1d3a.bit, loaded over JTAG only, then QSPI restored).
  A `-g` bare-metal Kl program loaded with `klausscc --gdbserver --board -s`:
  a breakpoint on a line, locals (a slice, a tagged union, a `[dyn]`), the
  backtrace, `next`, a write watchpoint, continue: all as on the emulator.
  The CPU session explained both oddities:
  - The write watchpoint halts a few instructions late on the board (at
    the next call's target, not right after the store). That is the debug
    module's documented, imprecise stop: "the next instruction boundary
    after the access", CPU_ARCHITECTURE §15. Stores now post through the
    store queue, so it is one instruction later than in October. The new
    value is always in memory at the halt. Making it precise is a pipeline
    change, Graham's call; he asked for it. The CPU session's precise
    watchpoints (klaussCPU dbgwprec 50876c3, debug_50876c3.bit) were tested
    the same day: write, read, and `next` across a watched store all stop
    where the emulator does. The board's lldb transcripts are identical to
    the emulator's.
  - On 2026-11-24 the CPU session put the debug release in QSPI
    (debug_release_fd9008b, DEBUG_EN=1, precise watchpoints, release-grade
    timing). The same three lldb sessions, run on the flash-boot image after
    `openFPGALoader -r` (no bitstream load), match the emulator line for
    line. Debugging bare-metal Kl over JTAG now needs no special bitstream.
  - Reading MMIO through the debugger is off by design in klausscc (some
    reads have side effects); `process plugin packet monitor mmio on`
    allows it. The guide's debugging chapter says so (milestone Q).
  - From VS Code with Graham on 2026-11-24 (`"board": true`, the flash
    image after `openFPGALoader -r`, klausscc built with `--features board`
    as `kl.klaussccPath`): the breakpoint at line 44, the variables, step over
    (`total` = 50) and a watchpoint on `counter` (it stops at line 47). All
    work.
- **The VS Code features, checked in VS Code itself with Graham on
  2026-11-24** (extension 0.5.1, a two-file practice program): the
  extension and `.kl` file icons; format on save and Format Document; the
  three quick fixes (`let` to `var`, wrap in `unsafe { }`, "did you mean");
  signature help while typing; hover; F2 rename across two files, and the
  refusal for an `extern fn`; Run test code lenses and Kl: Run tests with
  the failure in the Problems view; the language server restarting on a
  rebuilt klc. All work.
- **The bare-metal `reaction` on the board, with Graham, 2026-11-24:**
  loaded over the UART with switch 0 up, it printed "switch 0 is up: flip
  it down to start" and waited. Graham played three rounds: too slow, too
  soon (the message again, since the switch was still up), 385 ms; "best:
  385 ms", then a clean halt. Done.

## 6. Housekeeping

- The symlinks in ~/.cache (klausscc, klausscpu-llvm, klausscpu-runtime,
  klaussCPU) were removed on 2026-11-24, after the tooling milestones, as
  agreed. A future worktree in ~/.cache needs them again (klc finds the
  toolchain and runtime next to its checkout): `ln -s ~/Documents/src/NAME
  ~/.cache/NAME`, or put worktrees next to the checkouts.

- **SHM3 NIT 4, the untested `same_heads` fallback (lower.kl, 2026-12-16):**
  `Lw.module`'s read-back of the spill file, taken when the type heads
  changed after the prescan (or, since the SHM3 minor fixes, when a spilled
  run does not end in a line end), has never run in any gate; it is the
  pre-SHM3 code, unchanged. A forced run (an environment switch that makes
  `same_heads` false, in a gates.sh run or a fixedpoint.sh variant; `stages.py build`
  went at h2) would keep it honest.

## int13: the C2 watchdog fixture under load (2026-12-22)

- **`fault watchdog sigstop` flakes under load** (§126). Under heavy parallel load the SIGSTOP fixture's stop is sometimes attributed to the request in flight (hover, `kl/sync`, `exit`) instead of "(a batch)", and the hover gets -32803. Seen in the lspnocache gate at int13 (1 of 1,089); reproduced on main's klc too (1 of 144 with 16 parallel replays), never alone (10 of 10 clean). ~~The fixture or its record should not depend on timing: e.g. stop the worker only once it is known to be between requests, or judge the record by class.~~ Fixed in R5's branch (§130.5): the cause was the worker's second thread (klk's), which a SIGSTOP stops only after the main thread takes it; sh6.py now stops the worker once one of its threads waits in `read(0, ...)` and sends the hover once every thread is stopped. The old fixture 107 of 480 differ at load 26, the fixed one 0 of 480 at load 29.

## P6: one pipeline driver (2026-12-22, SELF_HOSTING_PLAN §128)

Left from the P6 review's nits (the review fixed n2, n4, n5 and n6):

- **n1:** `Plan.ide` ("one analysis's module state") and `CheckMode.ide` ("`dump-ide`") mean different
  things in `check_file`; a name such as `Plan.ide_state` would read without the comment.
- **n3:** `Plan.header` is always `Plan.c_lib`; derive it, so that no plan can ask for a header for
  a program that is not a library.
- ~~**n7:** `drive`, `Plan`, `Driven`, `Begun` and the `STOP_*`/`TYS_*`/`PHASES_*` constants are `pub`
  with no caller outside pipeline.kl; make them private unless R5's merge or a later step needs them.~~
  Done in FX2 (SELF_HOSTING_PLAN §139).
- **The suite's 30 s limit** for `klausscpu-linux: a module of over 1 MiB of code links` is tight
  for a loaded machine (§128.3).

## FX1: the Fable compiler minors (2026-12-22, SELF_HOSTING_PLAN §135)

Done: the third Fable review's m5 (long local names in IR), m6 (`G.push(f(x))`), m7 (a lone CR
the compiler's error too) and m8's four compiler items (a byte order mark skipped, echoed lines
capped and their control characters escaped, a failed write to standard output said, an unknown
host machine refused). Left:

- ~~**The language server's watchdog default** (super.kl, `s.wd_board`) calls `build.host()`, which
  now stops klc on a machine that is neither x86_64 nor klausscpu: there `klc lsp` would end at
  its start with the message. `build.host_known() == Ok("klausscpu-linux")` is the one-line fix;
  left for after the language server branches (lspR5b, lspRN) merge, since super.kl is theirs.~~
  Done in FX4 (SELF_HOSTING_PLAN §145): super.kl `on_board(build.host_known())`, an unknown
  machine not the board (watchdog on), `test fn watchdog_default_hosts`.
- **Writes to standard output that are still unchecked:** `klc lint`'s report, usage and
  `--explain` (lint.kl's `print`s: lint2's and kf21's area), and the hidden test hooks `check
  --diag-keys` and `--sh5`'s section (pipeline.kl). They exit 0 on a full disk. `spill.put`
  (which now says why) is the helper to use.
- **Echoed lines:** only ASCII control characters are escaped; C1 controls and Unicode's
  bidirectional controls (U+202A..U+202E, U+2066..U+2069) are echoed as they are, and the cap
  counts characters, not terminal columns (a wide character is two). A cut window doesn't avoid
  cutting inside a grapheme cluster.
- **A method of a user type on a top-level owner** (`LOG.add(f(x))`, `var self`) is still
  refused, as `LOG.add(1)` is: the callee is given a view of the variable for its whole call, the
  rule m6's fix doesn't touch (the guide's "A `[dyn]` that is a top-level variable" says so).
- **The number of errors isn't capped** (old behaviour; the FX1 review's n6): each unexpected
  character is its own error, so a 20 KB line of NUL bytes gives 20,000 "unexpected character"
  errors (12 MB of output; about 400 MB before FX1's echo cap). Coalescing a run of unexpected
  characters into one error, or capping the errors reported, would bound it.

## KF21: lint --fix safety and lint edges (2026-12-22, SELF_HOSTING_PLAN §131)

Left from the KF21 review (its fix-ups, §131.6, did the rest):

- **Chained `let_and_return` is always refused** (the review's n5; it predates KF21, K0 does the
  same). In `let x = c - 1; let y = x; y` the fix of `y` leaves `let x = ..; x`, a new
  `let_and_return` at the same tail span; `dropped` counts it as the old one still there and
  refuses the fix ("1 fix not applied" on every run). Since §131.6 `bisect`'s budget keeps it cheap
  (200 such fixes: 0.4 s, was 7 s), but it is still never fixed. Judging a fixed diagnostic by
  where its edits moved it (as `needless_var_self` is, `still_at`), or by its local, would fix it.
- **Hard-linked files** are refused by `klc fmt` and `lint --fix` (§131.6, M1): a way to rewrite
  one that keeps every name and can't be left cut short would need a copy and a restore, and still
  can't survive a SIGKILL; not planned.
- **The last-moment window**: an edit saved between `write_back`'s final read and its rename is
  lost (`lint --fix`; `klc fmt` doesn't compare at all). Closing it needs locking (not planned).

## L2 review fix-ups (2026-12-22, SELF_HOSTING_PLAN §129.9)

- **The checker's fixes that reveal the next error.** sh6.py applyfix's `error` check (any new
  error) is applied only to fixes of warnings and lints; for every fix it found 36 fixes of the
  checker's errors that lead to another error (~/.cache/kl-lint2-tmp/work/af-anyerror-flood.log),
  which guide 22 allows ("each fix only gets past its own problem"). A few may be worth a better
  fix: `write \`move\`` then a move out of `self` (tests/fail/vareview_core_op35.kl, op35b, gx2,
  gx3), "add the bound `B: Copy`" where the call gives a `String` (sh5m_move_loop_drop_closures_
  infer.kl), "remove the bounds" where a method needs them (traits_review_a_drop_bounds.kl,
  vareview_esc_d02.kl), and lib/iter.kl's "add the bound" on `Cloned`/`Copied`.
- **N6, the fallback's levels**: a module's own analysis (the fallback) levels klc's own warnings
  by the module's nearest `.kllint` and attributes, where the program (which has an error) would
  show them unleveled (decision 2). Arguably better; left.
- **N9's second half**: every module's own analysis runs the lint rules, whose results only the
  fallback's leveling of klc's warnings uses (decision 5 drops them). A cost, not a fault.
- pipeline.kl's `LINT_HOOK` doc still names only `klc lint` as its installer (§129.8).

## P8a leftovers (2026-12-22; SELF_HOSTING_PLAN §137.4)

- **`i128_*` arithmetic into ovf.kl.** `vararg`'s 128-bit constant arithmetic (`vararg_const`,
  `i128_*`, `mul64`, `shl128`, `sar128`; check_calls.kl, about 130 lines) belongs beside the
  compiler's other `i128` values in ovf.kl; only check_calls uses it.
- **Helpers held by lsp and loans files.** `owner_of`, `shown_j`, `postfix_operand` and the method
  tables lsp_complete.kl reads (`check.X`) could leave `check` once the language-server and FX1
  branches (lsp_complete.kl, lsp_rename.kl, loans.kl, ownstage.kl) have merged. The back end
  still needs `check.Done` (viewparams.kl, callonly.kl) and `check.Ck` (contexts.kl) afterwards.
- **De-duplicate the text helpers, target listtext.kl.** `starts_with` is also in diag.kl (same
  body; listtext already uses diag); `ends_with` is byte-identical to callonly.kl's; `contains`
  is `pub` in listtext, diag and callonly; `trim_start` is ASCII-only in listtext.kl but Unicode
  White_Space in trimtext.kl and unicode.kl, under the same name. Risk: importing `trim_start`
  by name from the wrong module silently changes behaviour, so rename or merge with care and
  check each caller's intent.

## R5: abandoning stale analyses (2026-12-22; on P6, §134)

Branch `lspR5` from main c228472c (§130), rebased onto P6 as `lspR5b` (§134). Done: the
supervisor's news of a didChange that waits for the next batch; a publish's analysis abandoned
before it starts or at a cancel point in `stages` (`Plan.cancel`, `STOP_ABANDONED`: after the front
end, after the walks, after each function of the ownership stages, after them) when an edit of a
file it reads is waiting; klk's own faults `stale:N[:K[:J]]` and `stale_start:N` and a record for
each cancel point (`fault news | stale:3`, `| stale_start:3`, `fault news borrow | stale:3:2`,
`stale:3:3`, `stale:3:4`, `fault news unseen | stale:2`) and for stops in pass 1 and pass 2
(`fault news loops | stale:3:3:215`, `stale:3:3:287`, `fault news loops_own | stale:3:3:215`,
§134.8: J counts point 3's asks, so a change in the library's function count moves the stop; the
record's stats line shows it, and J is chosen again); the bench counts the abandons and sends news
that matches nothing (`five-unrelated`). Each news entry is judged once (§134.8, the R5b review's
M1). All [R4] targets met; the review's gap scenarios at 1.0 U from the walks on; R6 not built
(§134.4).

Open:
- **No cancel point inside the front end.** News landing in it waits for its end (cancel point 1):
  about 0.1 U measured with keystrokes 0.3 s apart, at most the front end's share of an analysis
  (about 0.35 U on klk/main.kl). The lever, if that ever matters, is a cancel point between the
  checker's functions behind `Plan.cancel`, not a debounce (§134.4).
- Only didChange is news: a didOpen with a text other than the disk's, or a didClose of a read
  file with unsaved edits, doesn't abandon (today's behaviour, a full analysis wasted).
- `--replay` has no supervisor, so no news: only the faults abandon there.
- One stale analysis holds back the whole publish, also documents that don't read the edited
  file (by design: they are published with the next batch's, from analyses kept meanwhile).

## FX2: unused pub items, test switches (2026-12-23, SELF_HOSTING_PLAN §139)

Done: klk/tools/unusedpub.py; 20 unused items removed, 340 made private (with the P6 review's n7
above); `klc --help-env` and ARCHITECTURE section 8's table of the environment variables and test
switches.

Open:
- ~~**The pub items in the files int16 edits** (§139.4): 85 items no other module uses, to delete
  (1) or make private (84) once int16 is merged (91 after the merge, §139.7; 77 after int17,
  §144.1; the list by file is §139.4's).~~ Done in FX4 (SELF_HOSTING_PLAN §145): 74 made private,
  2 removed (`spill.none`, `lsp_base.diagnostic`); `build.host_known` stays `pub` (super.kl uses
  it since FX4). `unusedpub.py` now lists nothing.
- **unusedpub.py is not a gate.** A `pub` item that loses its last outside user shows only when
  someone runs it; a lint (`dead_code` over pub items, for programs only) would be the lasting fix.
- **FX2 review leftovers** (§139.6; none blocks):
  - n4: `KLC_HOST=bogus klc --help-env` is refused (main.kl checks KLC_HOST before the help
    branches), so the page that documents KLC_HOST can't be read with a bad value. Mention it, or
    move the two help branches above the check.
  - n5: unusedpub.py's `strip()` knows no block comments (Kl's nest, lexer.kl) and its `CHAR`
    misses `'\''`; harmless today (no block comment in klk code, no odd-quote line), but a `"` in a
    block comment would hide uses. Say so in the docstring's limits.
  - n6: unusedpub.py's `shows()` reads one line of a function or global, and only a `pub trait`'s
    header: a type shown in a wrapped signature or a trait method's signature would read `local`.
    Exact today (no wrapped `pub fn`, one pub trait, constfold.kl `ConstEnv`); the compiler catches
    the rest.
  - ~~n7 (older than FX2): klk/tools/r4a_parity.py runs sessions without and with `KLK_LSP_R4A=1`,
    but no klk/*.kl reads `KLK_LSP_R4A` any more, so its two runs are the same.~~ Done in FX4
    (§145): the variable is gone from it, and `--klc-today` (a base build) is required.

## FX4: the last clean-ups (2026-12-23, SELF_HOSTING_PLAN §145)

Done: FX2's deferred unused `pub` items (74 made private, 2 removed; `unusedpub.py` lists none);
FX1's watchdog default on an unknown machine; LINTREG's review nits N1 to N8 (`test fn
registry_constants` for N5); FX2's review n7 (r4a_parity.py's dead `KLK_LSP_R4A`); the FX3
review's m1 (textfmt.kl `dstr` on `utf8_len_at`; the three policies recorded) and n1 to n5.

Open:
- **Retiring or renaming a lint** (LINTREG review N2): the registry's `Lint` row has no field for
  a retired lint or an alias, though invariant 38 promises both; ARCHITECTURE section 10 ("Adding
  a lint") says to design the column with the first one.
- FX2's n4 to n6 (unusedpub.py's limits, `--help-env` under a bad `KLC_HOST`) stay open above.

## Dropped by the lifetime freeze (2026-12-23)

Graham, 2026-12-23: the lifetime work is frozen (SELF_HOSTING_PLAN §154). These entries of
OPEN_ITEMS.md only extended lifetimes or views and were dropped, not done. Their text as it was:

- **open: lifetime forms Kl refuses as "not yet".** A third lifetime on one struct; a lifetime
  bound on a declaration; a written lifetime in a trait's method; globals, `where`, bounds and `fn`
  types with lifetimes; `+ 'a`; the arena parser's `*'b [dyn]Node<'a>`. Why: each milestone took
  the forms it needed. (Some of the refusals' notes still say "one lifetime per struct".) KLP §38 (§38.30.11 for the arena form); History:
  the LT1 to LT3 entries in section 1.
- **deferred: LT2w-b (A6)**, `&` of places holding a writable view. Graham, 2026-12-07: not needed
  for self-hosting. Its design (LT2w-b0, LD681 to LD692) has an open design review and is not in
  force. History: §1g; KLP §38; docs/design/.
- **parked: LT2u-e (LT2w-u)**, writable views through a program's templates (`iter_mut()` over
  view-holding elements stays refused), and **T3**, not built. History: §1g.
- **open: costs of the view rules** (programs Rust accepts and Kl refuses): a view struct's trait
  result is never static (LD353); a tuple holding views counts as one view for copies out and for
  two arguments or captures taken from it; a one-lifetime view struct is one view to a call; a
  `str` from a method of `self` keeps `self` lent unless the method says `-> str<'static>`; one
  array's elements are one place; a view of a global owner can't be held across a call; a returned
  view borrows all of its argument; `for` can't bind owning elements. History: §2, §1h items 16
  and 31.
- From "Kl's limits found by self-hosting", item 48: no `[dyn]str` of views of an argument.
- From "what the editor tools don't do": V-a's wider listing ("View parameters" for types and
  traits).

Of "costs of the view rules", the three limits of the borrow check itself (array elements one place,
a global owner's view across a call, `for` over owning elements) stay in OPEN_ITEMS.md.

## Checks done since the split

The entry of OPEN_ITEMS.md, "Checks still to run", as it was:

- **A full board run of the `klc` of today's main**: running 2026-12-23 on main 6acf13a3 (approved
  by Graham; logs in ~/.cache/kl-fullboard-1223), result to be recorded. None is recorded after
  the post-h2 steps before it (PLAN §128).

Done: the run on main 6acf13a3 finished on 2026-12-23 at 15:25 and passed. The
fixed point holds on the board at both targets (45 min for the step; digests klausscpu-linux
3f3d4681, x86_64-linux 63484cec); Linux 2,206 of 2,206 programs plain and 2,206 of 2,206 checked;
the board's own klc (native kit) 101 passed, 0 failed; bare metal 11 of 12, plain and checked
(`reaction` needs a person at the switches, as always); `board-check --boot` 19 PASS, 0 FAIL.
Installed on the board the same day: /usr/bin/klc and klc-tools of 6acf13a3; the Rust-built klc is
kept as /usr/bin/klc-rust-20261208. Log: ~/.cache/kl-fullboard-1223/full.log.

## Closed 2026-12-27 (PLAN §171)

The entries taken out of OPEN_ITEMS.md: the notes that said one lifetime per struct; the two errors for
`S.mk.<i64>`; `take` of a `str`; no cap on the errors shown; a module's file that isn't UTF-8 (rename's
half stays open); the `TryInto` refusal's argument; the `?` message that called itself a klc bug (done
already in KF3-3); the tests flaky under load; `sh6.py onoff`, which no gate ran; `unmet_value`, dead code.
