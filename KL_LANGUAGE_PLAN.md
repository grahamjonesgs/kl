# Kl: a language for programming KlaussCPU's hardware

Kl (working name) is a small compiled language with Rust-like syntax. Its
front end, `klc`, emits LLVM IR text, and the existing KlaussCPU LLVM back
end (klausscpu-llvm, through clang) turns that into code for the board.

Status: plan written 2026-11-20. Done on x86_64 and on the board's Linux:
- K1 (2026-11-20): `cargo test` 93/93, board 50/50.
- K2 (2026-11-21): 145/145, board 82/82.
- K3 (2026-11-21): 183/183, board 104/104.
- K4 (2026-11-21): 345/345 (x86_64 mock and the klausscc emulator). On
  the board's Linux, 114/114, hardware programs included, through
  /dev/klausscpu-mmio. Bare metal on the board: 4/4 demos (UART hello, LEDs
  follow the switches, 7-seg counter, RGB wheel).
- K5 (2026-11-21): 409/409. On the board's Linux, 130/130, the `every`
  programs included (real SIGALRM timers). Bare metal on the board: 7/7
  demos, including real timer-interrupt handlers, irq_blink, and
  irq_register_stress: 12/12 rounds intact over more than 1000 interrupts.

All milestones K1–K5 are done (2026-11-21). After K5 (Graham: "Do the two
not done above"), also done on 2026-11-21:
- **`wait change`** (README "Waiting for a register to change"). Under
  Linux it waits in the kernel, with KLMMIO_WAIT (runtime 5c9f5b0). Tests:
  `cargo test` 444/444; on the board's Linux, 136/136 including the
  wait-change tests. The live switch flip with Graham at the board passed
  on 2026-11-23 (examples/switch_watch.kl with a 60 s window): 12 changes,
  each switch and direction right, timed to the tenth of a second. The
  10 ms sampling also catches contact bounce (up, down, up within one
  tenth); the example reports it as it is.
- **K6: klc runs on the board.** tests/board-native.sh passes 19/19 on the
  board, and `klc build hello.kl && ./hello` as graham takes 13 s. klc is
  installed as /usr/bin/klc on the board's overlay.
- **K6: editor highlighting** for VS Code and Vim (editors/), installed on
  the PC.
- Self-hosting not started.

Then four gaps in the language closed, 2026-11-21 (Graham: "Let's fix
those gaps in the language and the guide now"; README "Equality, constants
and loop control"): `==`/`!=` on strings, arrays, slices, `[dyn]`, structs
and tagged unions (memcmp where the layout allows, generated functions
otherwise); constant array lengths; top-level constants built from other
constants in any order, cycles reported; `break VALUE`, `..=` and labelled
loops. The user guide (chapters 2, 3, 5, 6, 7, 15, 16) and the editors'
grammars follow. `cargo test` 751/751 (debug and release; x86_64 at -O0
and -O2, klausscpu-linux builds, bare metal on klausscc). Reviewed by an
independent Opus agent: no blocker or major findings; six minor and two
nits fixed with regression tests. Since run on the board with every later
milestone (tests/board.sh).

Then (2026-11-22, Graham's brief "two memory-safety features") **read-only
views**, `*const T` and `[]const T` (README "Read-only views"): `let` data
can't be written through any direct path (a copy of a `[dyn]`/String
handle in a `var` still writes the same elements, until ownership rules
make it a move); `*T`/`[]T` convert to the `const`
forms at the top only; `&` of a `let` is a `*const T`; a `let` `[dyn]`
array's elements are read-only; writes, `append` and `free` through a
read-only view are errors that say why and what to change. A type-check
concept only: the IR of the whole corpus is byte-identical. `cargo test`
766/766.

Then **checked builds**, `klc build|run --checked` (README "Checked
builds"): a run-time mode that panics on use after free, double free, a
`free` of non-heap memory or a block's middle, stale views of a `[dyn]` or
String that grew and moved, and pointers into dead stack frames. A
checked allocator in the runtime (a sorted block table; freed blocks
quarantined and poisoned, never reused), a check before every access
through a pointer or view (with an inline fast path and a cache of live
blocks), and the stack pointer read at each function's entry. Works on
all three targets (bare metal on the emulator; interrupts off around
table changes). Without `--checked` the IR is unchanged (tests/ir.sums).
Cost on the PC: 2–7×. `cargo test` runs the whole corpus checked too:
1446/1446 (after the review fixes).
Since run on the board: `KL_CHECKED=1 tests/board.sh` (Linux) and the
checked bare-metal demos, with every later milestone.

Then (2026-11-22, Graham's brief: compile-time memory safety) **milestone
D, ownership and second-class borrows** (§9; README "Ownership and
borrowing"): owners (`box T`, `box []T`, `[dyn]T`, String) move; views
(`*T`, `[]T`, their `const` forms, `str`) borrow and live only in
parameters, locals and temporaries; a function returns a view only of
what its one view parameter views; `unsafe` with raw pointers is the
escape hatch. A program without `unsafe` can't use or free an owner after
it moved or was freed, free twice, keep a view past what it views, or
write through a view while another view of the same place is live. Leaks
stay a run-time matter. Commits D1–D6, then fixes from an adversarial
review and a second one; the examples/ needed no change. `cargo test`
1759/1759, debug and release (it was 1446 before D). Board Linux 232/232
normal and checked; bare metal 8/8 normal and checked.

Then (2026-11-23, Graham's brief: edit, compile and debug Kl in VS Code)
**milestone T, tooling** (§10): debug information (`klc build -g`, T1),
a language server (`klc lsp`, T2), the VS Code extension (T3) and the
guide's chapter 19 (T4). `cargo test` 2188/2188, debug and release (1759
before: each x86 program now also runs as a `-g` build at -O0 and -O2,
plus the debug-information and language-server tests). The extension is
tested on gjs against a stub of the vscode API, and since used in VS Code
itself with Graham (2026-11-23): highlighting, Run on board, and debugging
on the board's Linux (a breakpoint, variables).

Then (2026-11-23, Graham's brief: a module system, then libraries as
modules) **milestone M, modules** (§11; README "Modules (M)", the guide's
chapter 10): one file is one module; `use NAME;` finds NAME.kl next to the
file, else klc's library; `pub` items, `module.name` everywhere a name or
type goes, `use module.{a, b}`; devices stay global; `fn main` and the
handlers only in the program's file; cycles, clashes and private access are
errors with notes. Symbols, debug information and the language server know
modules. lib/display.kl became a module (with `display.bcd`), and four
new libraries are modules: `uart` (bare metal: bytes, `read_line`), `fmt`
(numbers padded to a width), `text` (str helpers, `parse_int`), `random`
(a seeded generator; the TRNG on bare metal). The IR of every program of
one file that doesn't use a library is byte-identical. `cargo test
--release`: 2391 of 2393 pass; the other two compare lib/board.kl with
klaussCPU's MMIO_MAP.md and the runtime's driver, which have the newer
SEG_RAW registers (not this work).

Then (2026-11-23, the first of the six milestones chosen in OPEN_ITEMS.md)
**milestone F, C interop** (§12; README "C interop (F)", the guide's new
chapter 13): `extern fn` declares a C function, called only in `unsafe`;
`export fn` gives a Kl function a C name C can call; integers, `bool`,
C-like enums, pointers and structs of those cross, with C's layout and each
target's C calling convention (matched to clang's, and tested both ways on
x86_64, the emulator and the board's Linux build); what can't cross is an
error that says what to use; `klc build main.kl helpers.c -l m` compiles
and links C with the target's clang and C library (also klc on the board,
and bare metal with picolibc); lib/c.kl has C strings (`c.string`, `c.ptr`,
`c.str`) and C's heap (`c.malloc`, `c.free`); raw pointers gain `p[a..b]`
and `as *raw U` for C's memory; a checked build leaves memory it didn't
allocate unchecked. The ownership checker treats an extern call as a Kl
call. Commits F1–F4 (d8b4db6, 7eaede8, 633f0ae, 5716d5d, 6853dc8); then an
independent review's fixes, F5–F6 (99bd9cf and the docs): `unsafe fn`
(`c.str` is one; `c.str_in` the safe form), handlers through C, and five
smaller ones. `cargo test` 2649/2649, debug and release (2414 before F), and
editors/vscode-test 71/71; the IR of every earlier program unchanged. Not
yet run on the board.

Then (2026-11-23, the second of the chosen milestones) **milestone R,
methods** (§13; README "Methods (R)", the guide's new chapter 8): `impl
T { ... }` gives a struct or enum of the same module associated
functions (`Point.new(1, 2)`) and methods with a receiver, `self` (a
`*const Self`), `var self` (a `*Self`) or `self: Self` (the value). A
method is an ordinary function whose first parameter is its receiver,
and `p.f(args)` passes `&p`, `p` (a view), a box's loan, `*p` or `p`
exactly as the explicit call `T.f(...)` would, so the ownership and
borrow checks see nothing new; a temporary receiver is kept in a hidden
local. `T.f` is a function value; `pub` exports a method; `Self` names the
type; clashes, receivers out of place and calls on read-only data are
errors with notes. Symbols `"kl::T.f"` and `"kl.m::T.f"`; lldb shows and
breaks on `T.f`; the language server completes, hovers, finds
definitions and references of methods. lib/random.kl's `Rng` and
lib/text.kl's `Split` gained methods (added beside the functions); only
the methods a program refers to are lowered, so the IR of every earlier
program is unchanged. Commits R1–R7 (e85e03e, 0822455, c56960d, 6f60a18,
1b4a5db, 1448344, 3977926), then an independent review's fixes, R8 714a829 and R9 (docs). `cargo test` 2824/2824, debug and release (2649 before R),
and editors/vscode-test 71/71. Not yet run on the board.

Then (2026-11-23, the third of the chosen milestones) **milestone O,
`Option` and `Result`** (§14; README "Option and Result (O)", the guide's
new chapter 9): built-in generic enums `Option<T>` and `Result<T, E>`,
their variants written bare and typed by the context; `?` returning early
(no error conversion; `defer`s run); `if let`, `while let` and let-else
with any enum's variant; `is_some`, `is_none`, `is_ok`, `is_err`,
`unwrap`, `expect`, `unwrap_or`, `unwrap_err`; `==`; `wait change ...
within T ms` without `else` gives an `Option`; a `None` global. Each
instantiation is a tagged union in the enum table and every form is
lowered as a `match`, `loop` or `return`, so the ownership and borrow
checks apply unchanged; an `Option` of an owner is an owner, one of a view
a second-class view carrying its loans. The libraries replaced their
sentinels: `text.parse_int` gives `Result<i64, text.ParseError>`,
`find`/`find_char` `Option<i64>`, the split `Option<str>`, `uart.try_getc`
`Option<u8>`. lldb shows `Some(3)`; the language server, editors and
guide follow. Commits O1–O6 (a3f2dea, e944bff, 5887e99, 78443b4, 4e33326, 942505d), then the review's fixes, O8 60a809d and O9 (docs).
`cargo test` 3044/3044, debug and release (2824 before O), and
editors/vscode-test 71/71; the IR of every program not using `text` or `uart`
unchanged. Not yet run on the board.

Then (2026-11-23, the fourth of the chosen milestones) **milestone S,
the `os` module** (§15; README "The os module (S)", the guide's new
chapter 11): `use os;` gives a Linux program its arguments, environment,
exit status (`os.exit`, `-> !`), standard input (`os.read_line`,
`os.read_all`) and error (`os.eprint`, a built-in), files (`os.File`,
an owner that `close` takes; `read_file`, `write_file`, `remove`,
`exists`), `os.Error` and time; bare metal refuses it. It is Kl over libc
through `extern fn`, with a few `kl_os_` runtime functions. `fn main() ->
Result<(), E>` prints `error: ` and the error and exits with 1. The unit
type `()` (`Result<(), E>`, `Ok(())`) and `-> !` (functions that never
return). A str is a `[]const u8`; `b as str`. The suite, tests/board.sh
and board-native.sh give programs arguments, environment, standard input
and scratch files. Commits S1–S5 (a159efa, afe9d1a, fe461bd, 42d2e18,
fd14e42), then an independent review's fixes, S7 2ccbfdc (a blocker:
`bytes as str` kept no loan), S8 62c64e4 and S9 (docs). `cargo test` 3337/3337, debug and release (3044 before S), and
editors/vscode-test 71/71; the IR of every earlier program unchanged.
Not yet run on the board.

Then (2026-11-23, the fifth of the chosen milestones) **milestone P,
printing any value, `format`, `assert` and `klc test`** (§16; README
"Printing any value, assert and tests (P)", the guide's new chapter 12):
`print`, `os.eprint` and `format` take any value (`Point { x: 1, y: 2 }`,
`[1, 2]`, `Shape.Circle(3)`, `Some("a")`, strings quoted inside values)
through a printing function generated per type when used, writing to a
sink that never allocates (handlers may print) or to a String; `append`
to a String takes any value; `assert`, `assert_eq`, `assert_ne`; `unwrap`
and `expect` print the error; `fn main() -> Result<(), E>` prints any E;
`test fn` in any module, checked always and built only by `klc test`,
which runs each test in a process (or emulator run) of its own with a time
limit; the language server, the grammars, VS Code 0.3.0's "Run tests"
with code lenses and the Problems view; the libraries' own tests. Commits
P1–P6 (0e994cd, f3e3094, 4dc4736, 7cb7fa6, 3a4de42, P6). The IR of every
earlier program that doesn't use `unwrap`, `expect` or `unwrap_err` on a
`Result` is unchanged. Not yet run on the board.

Then (2026-11-24, the last of the six chosen milestones) **milestone Z,
`klc fmt`** (§17; README "Formatting (`klc fmt`, Z)", the guide's chapter
19): one layout for Kl, gofmt's way. It works on tokens: the lexer's
tokens are written again with canonical white space (4-space indentation,
continuation lines one level in, spaces by token pair with the parser's
roles for prefix operators and type arguments, at most one blank line, a
`{` on the line of what it opens), keeping the author's line breaks and
every comment (aligned trailing comments keep their column); the result
must lex to the same tokens and comments or nothing is written; a file
with syntax errors is refused. `klc fmt FILE|DIR`, `--check`, `--diff`,
`--stdin`; the language server's formatting and range formatting, so VS
Code (0.4.0) formats documents and on save. One mechanical reformat
(Z-reformat: 10 files and one guide fence; every program's IR
byte-identical), after which `cargo test` checks that every .kl file and
guide fence is formatted. Commits Z1–Z5 (850f78a, b00fab5, 778830b,
9ed2e22, a79373b, 9010846). `cargo test` 3742/3742 and 25 unit tests,
debug and release (3740 before Z); editors/vscode-test 85/85. Not yet
run on the board.

Then (2026-11-24, the first of the tooling milestones Graham chose after
Z) **milestone L, rename, signature help and quick fixes** (§18; README
"The language server", the guide's chapter 19): F2 renames locals,
parameters, functions, methods, types, fields, variants, globals,
constants and labels in every file of the program (a module's item in
every program next to the module that uses it, files not open included),
refusing with a message what isn't the program's (built-ins, `Option` and
`Result`, klc's libraries, devices), `self`, `Self`, `main`, C names,
modules, programs that don't parse, bad names and clashes, and checking
the program again with the edits (no new error, every name meaning what it
did); signature help in calls, also on lines that don't parse; quick fixes
from the checker's diagnostics (12 kinds, among them `unsafe { }` around a
call, `let` to `var`, `use m;`, `pub` in a module, and "did you mean",
now in the checker's messages). VS Code 0.5.1. Commits L1–L6 (91985bb,
f800885, 6dc283a, 07a4371, b538109, 9dd1fe4, c2b26e7); then an independent
review's fixes, L7–L11 (d132cab, b6bf96c, a483282, be80d1b, L11): a
module's users reached through other modules, a safety net for names in
code the checker skipped, quick fixes and "did you mean" that stay right.
`cargo test` 3743/3743 and 61 unit tests, debug and release (3743 and 31
before: the language server's session is one job of the suite);
editors/vscode-test 94/94 (85 before). The IR of every program unchanged.
Not yet run on the board.

Then (2026-11-24, tooling after Z) **milestone G, `klc doc`** (§19;
README "Reference pages (`klc doc`, G)", the guide's chapter 10 and
appendix D): reference pages from `///` and `//!` doc comments (Markdown)
for a program and its modules, klc's libraries (`--lib`, with the
built-ins and lib/board.kl's register map), self-contained, with a search
box; `klc test --doc` runs the doc comments' examples. Commits G1–G6,
then an independent review's fixes (G7–G9), the merge of L (G10) and one
table of built-ins for klc doc and the language server (G11). `cargo
test` 3759/3759 and 80 unit tests, debug and release (3743 and 61 on main
with L); editors/vscode-test 94/94; tests/ir.sums unchanged;
target/kl-native.tar.gz rebuilt. On branch `klcdoc`, not yet merged or
run on the board.

Then (2026-11-24, the first of the milestones Graham chose after G)
**milestone Q, quick wins** (§20; README "Quick wins (Q)"; the guide's
chapters 2, 3, 5, 6, 7, 16 and 19): tuples (`(A, B)`, `t.0`, `let (a, b)`,
anonymous structs in the struct table; an owner if they hold one, a view if
they hold one, never both); nested patterns at any depth (struct, tuple,
string and `|` patterns too) in every form that takes a pattern, with
exhaustiveness and unreachable arms by usefulness; `n as E` (checked),
`E.from_int(n)`, `n as bool`; `(a..b).rev().step_by(k)` in `for`;
labelled blocks with `break` values; `<` on strings and integer
sequences; several `every` handlers on one timer; VS Code 0.5.3 noticing
debug klc builds; the debugger's MMIO note. Commits Q1–Q6 (cc50550, f7e6223, 1e10741, edf0bcd, b3916bd, Q6), reviewed; the review's fixes e947ffd..50b2438 (§20). `cargo test` 4017/4017 and 81 unit tests, debug and release (3759 and 80 before Q); editors/vscode-test 108/108 (94 before); target/kl-native.tar.gz rebuilt. The IR
of every earlier program unchanged (tests/ir.sums: new programs added) but
for the programs using `os`, whose `sleep_ms` the review changed. On
branch `quick`, not yet merged or run on the board.

Then (2026-11-24, the second of the milestones Graham chose after G)
**milestone H, hardware** (§21; README "Hardware (H)"; the guide's
chapters 13, 14, 16 and 18): memory layout (`size_of`, `align_of`,
`offset_of`; Rust's attributes `#[repr(packed)]`, `#[repr(align(N))]`,
`#[align(N)]`, `#[link_section]`; packed fields read and written
byte-wise, pointers to them refused; layouts checked against clang on
every target; `p as u64`), atomic operations on `shared` integers and
through pointers (LLVM's atomics: musl's LR/SC loops under Linux,
klausscpu-runtime's interrupts-off functions on bare metal), the CPU's own
instructions as intrinsics (`use cpu;`: system registers, the cycle
counter, WAIT, DELAY, fences, cache operations, DCBZ; privilege checked at
compile time), and a mock whose time, timer, UART and cache behave as the
board's. Commits H1–H6 (add8d28, 5b32898, e84d440, af94b84, fc0f385, H6).
`cargo test` 4175/4175 and 82 unit tests, debug and release (4017 and 81 before H); editors/vscode-test 108/108; target/kl-native.tar.gz rebuilt.. The IR of every earlier program unchanged (tests/ir.sums: new
programs added). On branch `hw`, not yet reviewed, merged or run on the
board.

Then (2026-11-24, the third of the milestones Graham chose after G)
**milestone N, floating point** (§22; README "Floating point (N)"; the
guide's chapter 2 and chapters 10, 13–16, 18 and 19): `f64` only (Graham:
no `f32`), software floating point on KlaussCPU through compiler-rt's
routines and the C library's libm. Rust's literals, operators with IEEE
semantics, `as` (saturating), methods (`sqrt`, `sin`, `atan2`, ...) and
constants (`f64.PI`, `u8.MAX`); printing as Rust's `{}` and `{:?}`,
`fmt.fixed` as `{:.N}` and `text.parse_float` as `parse::<f64>()`, by klc's
own integer-only code in the runtime, the same text on every target
(checked against Rust); f64 as C's `double`; DWARF and lldb; safe in
handlers; the cost measured (about 60 instructions an add, 1600 a `sin`).
Commits N1–N5 (f75a1ed, d018120, 388b972, e182fb6, ea28d65), then the
review's fixes (§22: M1, N1–N5 and nits, c5dfbae..56c58e9, 0e50715,
89b7844).
`cargo test` 4483/4483 and 83 unit tests, debug and release (with hw's
review); editors/vscode-test 108/108; target/kl-native.tar.gz rebuilt.
The IR of every program before N unchanged (tests/ir.sums; N's own
programs' as §22 says). On branch `float` (from `hw`, its
review fixes merged), reviewed, not yet merged; the board ran N before
the review (472/472).

Open items (everything not done) are tracked in OPEN_ITEMS.md.

K4 uses the kernel driver /dev/klausscpu-mmio (runtime e4998c6) and
klausscc's models of the LEDs, switches, 7-seg and RGB LEDs (d3414ed).

## 1. Goal

Graham's brief (2026-11-20): "something nicer for programming the hardware";
"This rust like syntax is good. Yes we need to handle strings, arrays,
structures. Maybe also first class functions. Target is to run in Linux, with
bare metal as a secondary ability."

So the priorities are:
1. **Hardware access that is pleasant and hard to get wrong.**
   - Devices, registers and bit fields are typed objects generated from
     klaussCPU's MMIO_MAP.md.
   - Access rules (read-only, write-only, consuming reads, shadowed
     registers) are checked by the compiler.
2. **A general-purpose core:** integers, structs, arrays, slices, strings and
   first-class functions, with manual memory management.
3. **Linux programs on the board first**, then bare-metal programs from the
   same source.

Not goals: compiling fast on the board (the compiler runs on the PC first),
a borrow checker (milestone D later added ownership rules the compiler
checks, without lifetime annotations: §9), garbage collection, or C/Rust
compatibility beyond calling libc.

## 2. Decisions (Graham, 2026-11-20)

- **Syntax:** Rust-like.
- **Memory:** manual, with `defer` ("Manual + defer"). Explicit alloc/free,
  `defer free(x)`, bounds-checked slices. No GC, no borrow checker.
- **Hardware access from Linux:** a small kernel driver, "Kernel driver (A)".
  `/dev/mem` was tried first and cannot work on this CPU: a PTE has no
  cache-inhibit bit, and its page-frame field covers RAM only. The attempt
  showed a kernel bug, fixed in runtime b585eb8. A user program asks the
  driver for each register access, a system call of a few µs. If the CPU
  ever gains an uncached PTE bit, the runtime can switch to direct mappings
  with no change to Kl programs.
- **Compiler written in Rust** (`klc`, a cargo crate in this repo).
- **Process:** write this plan, then start.

Later the same evening, before an unattended night:
- **Scope:** go "Through K5", interrupts included.
- **Closures:** "No captures for now". Functions are values that can be
  passed, stored and called, but don't capture locals; context is passed
  explicitly.
- **Generics:** "Built-in containers only". Growable arrays and strings
  (perhaps a map) are built in; no user-defined generics.
  **Reversed 2026-11-24** (OPEN_ITEMS §1c): user generics with Rust-style
  bounds (milestone U, §23), then traits (milestone W). Built in U
  (2026-11-25, branch `generics`).
- **GitHub:** "Yes, private repo": grahamjonesgs/kl.

## 3. The language (target design; the milestones add it in stages)

```
use board;                                  // devices generated from MMIO_MAP.md

struct Point { x: i32, y: i32 }

fn add(a: Point, b: Point) -> Point { Point { x: a.x + b.x, y: a.y + b.y } }

fn sum(xs: []i64) -> i64 {                  // a slice: pointer + length
    var total: i64 = 0;
    for x in xs { total += x; }
    return total;
}

fn apply(f: fn(i64) -> i64, v: i64) -> i64 { f(v) }   // first-class functions

fn main() {
    let p = add(Point { x: 1, y: 2 }, Point { x: 3, y: 4 });
    print("p = ", p.x, ",", p.y, "\n");

    let nums = [1, 2, 3, 4];                // [4]i64
    print("sum = ", sum(nums[..]), "\n");

    let buf = alloc([]u8, 64);              // heap slice
    defer free(buf);

    Board.leds = Board.switches;            // hardware: typed register access
    wait until !Uart.status.tx_busy;
    Uart.tx_data = 'A';
}
```

### Types
- **Integers:** `i8 i16 i32 i64 u8 u16 u32 u64`. Literals take `_`, `0x`
  and `0b`.
- **Other scalars:** `bool`, and `f64`, which is soft float on KlaussCPU via
  compiler-rt (done in milestone N, §22).
- **Strings:** `str` is a read-only byte slice (UTF-8 by convention, not
  enforced). Literals live in rodata.
- **Arrays and slices:** `[N]T` is a fixed array, a value type. `[]T` is a
  slice (pointer + length). Indexing is bounds-checked and panics when out
  of range.
- **Pointers:** `*T`. `&x` takes an address and `*p` dereferences. There is
  no pointer arithmetic outside slices.
- **Structs:** named fields and value semantics. Enums: C-like first, tagged
  unions with `match` later.
- **Functions:** `fn(A, B) -> R` is a function type. Non-capturing functions
  are values from K3 (done). Capturing closures are an open question (§8).

### Statements and expressions
- `let` (immutable), `var` (mutable), `if`/`else` as expressions, `while`,
  `loop`, `for x in slice`, `for i in 0..n`, `break`, `continue`, `return`.
- `defer stmt` runs at scope exit, last in first out.
- `wait until cond;` is a polling loop. `wait change REG from OLD within
  T ms else { ... }` waits for a register or field to change (after K5).
- Operators as in Rust. Integer overflow wraps; no implicit numeric
  conversions; `as` casts.

### Hardware (K4, K5)
A device description, generated for the board's devices (lib/board.kl, K4);
a program may declare its own:
```
device Uart at 0xF001_0000 {
    reg tx_data : W  u8 @ 0x00;
    reg rx_data : R  u8 @ 0x08 consuming;
    reg status  : R  u3 @ 0x10 { tx_busy: bit 0, rx_empty: bit 1, rx_full: bit 2 }
}
```
(As built in K4: `uN` is an N-bit register; `W u16, R u32` gives reads and
writes different formats; `linux` marks the registers the Linux driver
allows; README "Hardware (K4)".)
- **Access modes:** `R`, `W`, `RW`; `consuming` (a read has a side effect);
  `trigger` (any write acts, the value is ignored); `shadowed` (the compiler
  keeps a copy, so a field write sends the whole register; the SD driver's
  "every SDM_CFG write carries the HS fields" rule).
- **Compile-time errors:** writing a read-only register or field, reading a
  write-only one, values too wide for a field, and unknown fields.
- **Warnings:** a consuming register read twice in one expression.
- **Interrupts:** `interrupt Timer.tick { ... }` is a handler, and the
  compiler generates the save/restore and the vector set-up (bare metal
  only). `every N ms { ... }` is periodic work on every target (the timer
  interrupt on bare metal, a timer signal under Linux). `shared var`
  variables are accessed volatile; `critical { }` keeps handlers out. (As
  built in K5: README "Interrupts (K5)".)
- **Lowering:** every register access is a 64-bit load or store at the
  register's address (MMIO_MAP.md: registers are 64-bit doublewords).
  - Bare metal: a `volatile` load or store.
  - Linux: a call into the runtime, which asks the kernel driver.

## 4. The compiler (`klc`, Rust)

```
source.kl ──► lexer ──► parser ──► AST ──► names + types ──► IR lowering ──► prog.ll
prog.ll + klrt (runtime) ──► clang --target=… ──► executable
```
- **Hand-written lexer and recursive-descent parser.** Errors carry file,
  line and column, with a caret under the problem.
- **Checking:** a separate name-resolution and type-checking pass. No type
  inference beyond `let x = expr`.
- **Output:** LLVM IR as text. No LLVM library dependency, so `klc` builds
  in seconds and could later be cross-built to run on the board.
- **Targets** (`--target`):
  - `x86_64-linux` (fast tests on the PC);
  - `klausscpu-linux` (`klausscpu-unknown-linux-musl`, the board's Linux;
    the default);
  - `klausscpu-none` (bare metal, K4).

  The IR is the same apart from the target triple and datalayout.
- **Linking:** `klc` runs clang. It uses the PC's KlaussCPU clang
  (klausscpu-llvm/build) with the board sysroot
  (klausscpu-runtime/linux-ws/dyn/sysroot), or the host `cc` for x86_64.
- **Runtime (`runtime/klrt.c`, then Kl itself where possible):** print,
  alloc/free (malloc), panic (message plus exit 101 on Linux; message plus
  halt on bare metal), and the MMIO backend.

## 5. Hardware access under Linux: the kernel driver (K4)

Done 2026-11-21: runtime e4998c6, `linux/arch/klausscpu/kernel/klausscpu_mmio.c`.
It was written by an Opus agent, reviewed independently, and tested on the
emulator and the board (`linux/userland/tests/mmio`: PASS).

- **The device.** `/dev/klausscpu-mmio` is a misc device. Only root can open
  it: mode 0600 (via mdev.conf), and CAP_SYS_RAWIO is checked at open, as for
  /dev/mem.
- **The interface.** The uapi header `asm/klausscpu-mmio.h` defines `struct
  klmmio_access { __u64 addr; __u64 value; }`. `KLMMIO_READ` is _IOWR and
  needs the fd open for reading; `KLMMIO_WRITE` is _IOW and needs it open for
  writing. The header also has a `KLMMIO_*` macro for each register's
  address.
- **The whitelist, per register.**
  - RGB1/RGB2 (0xF002_0000/08), RW.
  - SEG_LOW/HIGH/ALL (0xF003_0000/08/10), RW; reads give the raw padded
    digits. SEG_BLANK (0xF003_0018), W.
  - LEDS (0xF004_0000), RW. SWITCHES (0xF004_0008), R.
  - TIMER_COUNT, CLOCK_MS, CPU_FEATURES (0xF00F_0038/40/48), R.

  Everything else gives EPERM, and a misaligned address EINVAL. Addresses
  must match in all 64 bits, because the bus decodes only EA[31:0]. The TRNG
  is refused: the kernel's hw_random owns it, so Kl uses getrandom(). There
  is no "unlock".
- **Accesses** are one readq/writeq through the kernel's uncached MMIO
  segment.
- **Interrupts (K5): no free source suits a Linux program.**
  - Linux uses the timer (source 0), Ethernet/SD (source 2, both cascade
    bits) and VGA vsync (source 3).
  - Source 1 (blitter DONE) is free, but the blitter DMAs to any physical
    address, so it can't be handed to user space.
  - The user-visible devices (LEDs, switches, 7-seg, RGB) have no interrupt
    outputs.

  So real interrupt handlers are bare-metal only. As built (K5): under
  Linux an `interrupt` is a compile error that points to `every N ms`,
  which runs its body from SIGALRM (setitimer), with the same meaning as
  on bare metal (it preempts the main program, and doesn't nest). The
  body is limited to async-signal-safe code: no heap, and the runtime's
  print, panics and register accesses use write(2) and the driver's
  ioctl. A real switch interrupt would need an RTL change.
- **Waiting for a change (after K5, 2026-11-21).** The driver gained
  `KLMMIO_WAIT` (`struct klmmio_wait { addr, mask, old, timeout_ms,
  flags, value }`): it returns as soon as `(reg & mask) != (old & mask)`,
  sampling in the kernel about every 10 ms, or gives ETIMEDOUT, or EINTR
  on a signal (never restarted), with the last sample in `value`; only
  registers marked waitable (SWITCHES) are taken. Kl's `wait change REG
  [from OLD] [within T ms else { ... }]` (README "Waiting for a register
  to change") uses it under Linux, retrying after EINTR for the time
  left, and polls on a kernel without it; bare metal polls with CLOCK_MS.
  lib/board.kl marks SWITCHES `waitable` and gives it per-switch fields
  (`sw0`..`sw15`). Reviewed by an independent Opus agent: no blocker or major
  findings; fixed: `from OLD` swallowing a following comparison, a missing
  warning for a wait that can't end in `critical`, lax KL_MMIO_MOCK
  parsing; its fake driver (tests/shim/klmmio.c) now tests the Linux
  backend on the PC. Built for the board; not yet run there (it needs the
  new kernel for the in-kernel wait, and polls without it).

## 6. Milestones

| | Contents | Done when |
|---|---|---|
| **K1 core** | the full pipeline: lexer, parser, checker, IR, clang driver. Integers, bool, functions, `let`/`var`, `if`/`while`/`loop`/`for` over ranges, structs, fixed arrays, slices, `str`, `print` | the K1 test programs give the expected output on x86_64 and on the board's Linux; errors have positions. **x86_64: done 2026-11-20** (README.md lists the language as built; tests/run and tests/fail). **Board: done 2026-11-20**: tests/board.sh's 50 binaries (25 programs at -O2 and -O0) all pass on the board's Linux |
| **K2 memory** | pointers, `alloc`/`free`, `defer`, bounds-checked slices, `panic`, built-in growable arrays and strings (`append`) | tests including a panic test; no leaks in a simple tracker test. **x86_64: done 2026-11-21** (README "Memory"): `*T`, `&`, `null`, `alloc`/`free`, `defer`, `panic`, `[dyn]T` and String (the builder; `append` formats like `print`), `klc --leak-check`. **Board: done 2026-11-21**: tests/board.sh's 82 programs all pass on the board's Linux |
| **K3 functions** | function values and types, C-like enums, tagged unions with `match` | tests; a callback-table demo. **x86_64: done 2026-11-21** (README "Functions and enums (K3)"): `fn(A) -> R` values without captures (null allowed, a null call panics), one `enum` form for C-like enums (`: T` tag type, `= N` values, printed by name) and tagged unions (`Circle(i64)`), `match` with bindings, literals, `\|`, guards and exhaustiveness errors; demos run/callback_table, handler_struct, state_machine, expr_tree, command_dispatch. Reviewed by an independent Opus agent: no major bugs, six minor findings fixed (1597b72). **Board: done 2026-11-21**: tests/board.sh's 104 binaries (52 programs at -O2 and -O0) all pass on the board's Linux |
| **K4 hardware** | `device`/`reg` syntax; a generator from MMIO_MAP.md to `board.kl`; access checking; bare-metal target (crt0, UART print, linked like klausscc programs); Linux target via the kernel driver | on the board: LEDs follow switches, 7-seg counter, under Linux and bare metal; the error table of §3 is caught. **x86_64/emulator: done 2026-11-21** (README "Hardware (K4)"): `device` blocks with `R`/`W`/`RW` registers typed `uN` (or `W u16, R u32`), `consuming`/`trigger`/`shadowed`/`linux`, `bit`/`bits` fields (bool, unsigned, `as Enum`); reads, writes, field read-modify-writes, shadowed writes, `op=`, `.trigger()`, `wait until`; every check of §3 plus the Linux whitelist, and klc's first warning (a consuming register read twice). Reviewed by an independent Opus agent: no blockers or majors; five minor findings (diagnostic cascades, two gaps in the warning, two gen-board overrides-parsing bugs, one a panic) fixed with regression tests. `klc gen-board` makes lib/board.kl (`use board;`) from MMIO_MAP.md and lib/board.overrides: LEDs/switches, 7-seg, RGB, UART, timers/INTC, cache, perf counters, TRNG, blitter, AES, GCM. Targets: klausscpu-none (volatile i64 accesses; klausscpu-runtime's crt0, UART glue and picolibc), klausscpu-linux (/dev/klausscpu-mmio), x86_64 (a mock with an access log). `cargo test` runs every program on the mock, builds it for the board's Linux, and runs it bare metal on klausscc (UART output and the device log); demos in examples/. **Board: done 2026-11-21**: tests/board.sh's 114 programs (hw-* and ex-* included, check.sh as root) all pass on the board's Linux; tests/board-baremetal.sh's 4 demo ELFs, loaded over the UART, print their expected output (the first load while Linux was up was swallowed; the retry worked) |
| **K5 interrupts** | `interrupt` blocks for bare metal; optional Linux IRQ delivery through the driver | bare-metal timer blink; Linux if done. **x86_64/emulator: done 2026-11-21** (README "Interrupts (K5)"): top-level `var`/`let` with constant values; `shared var` (volatile; scalars and arrays of them, no pointers or slices into them); `interrupt Dev.source { }` on bare metal (an error elsewhere, pointing to `every`): an entry in module asm that saves all sixteen registers, `di`, calls the body and returns with `iret`, installed in INT_VECn before main, the program unmasking; sources declared in devices with an optional acknowledge (`interrupt blitter = 1 ack Blit.status = 2;`), lib/board.kl's Timer.tick/blitter/int2/vsync and a Vga device; `every N ms { }` (one per program, 1–42949 ms): TIMER_PERIOD and source 0 on bare metal, setitimer/SIGALRM under Linux; `critical { }` (DI/EI, sigprocmask), restored on every exit; `wait until` on shared variables sleeps (WAIT, sigsuspend) without a lost wakeup; compile errors for heap use in handlers and what they call, for a non-shared `var` used by a handler and the main program, and for waiting on a shared variable with interrupts off. The runtime's output is async-signal-safe (write(2) once `every` runs; the UART directly on bare metal, each byte atomic). Evidence for the entry: examples/irq_register_stress.kl (fourteen live values, a tick every 2003 cycles, results checked against the same work in `critical`), and compilers whose entry omitted one register each: any of r0–r3, r8–r14 fails it. Reviewed by an independent Opus agent: one major finding, a whole-array copy of a `shared` array tearing elements (a volatile memcpy lowered to a byte-copying libcall), now a loop of element-wise volatile accesses; minor ones fixed with regression tests: shadowed-register read-modify-writes racing a handler (now with interrupts off), an acknowledge bypassing the shadow copy, `wait until` deadlocks through calls and in programs without handlers, INT_MASK writes in handlers (now errors), an internal error on a global naming a global, the leak report on a handler panic. (A parser-recovery remark turned out to predate K5.) **Board: done 2026-11-21**: tests/board.sh's 130 programs (the `every` ones included) all pass on the board's Linux; tests/board-baremetal.sh's 7 demos (irq_blink, every_counter and irq_register_stress added) all print their expected output on the board |
| **K6 extras** | `klc` cross-built to run on the board; editor syntax highlighting; maybe self-hosting later | **klc on the board: built 2026-11-21** (README "klc on the board"): tools/build-board-klc.sh cross-builds klc for klausscpu-unknown-linux-musl with the KlaussCPU Rust cross-compiler (static, 1.8 MB); the runtime and libraries are compiled in, so it needs no source tree. On the board it builds klausscpu-linux programs with the board's /opt/llvm clang (`klc build x.kl && ./x`, `klc run`), bare metal with a kit (klc-baremetal-kit.tar.gz: crt0, the UART glue, klausscpu.ld and picolibc, via KLC_KLAUSSCPU_RUNTIME), and gives a clear error for x86_64; `KLC_HOST=klausscpu-linux` tests that behaviour on the PC. Reviewed by an independent Opus agent: two major findings, both fixed: predictable temporary directories that another user of the board's /tmp could pre-create (klc's, and check.sh's, which runs as root), and relative kit paths breaking bare-metal builds; minor ones (OUTDIR deletion, archive ownership, KLC_HOST leaking into tests, test coverage) fixed too. tests/board-native.sh makes the board test (11 programs built and run by the board's klc, plus klc's own checks); not yet run on the board. Editor syntax highlighting: editors/ (another agent). **Self-hosting: not started** |

| **T tooling** | debug information; a language server; a VS Code extension to edit, build, run and debug; the guide's chapter on it | **done 2026-11-23** (§10): T1 `klc build -g` (7b13a1f), T2 `klc lsp` (b91247a), T3 editors/vscode 0.2.0 (e5e57aa), T4 docs. On the PC and the emulator, tested end to end. In real VS Code with Graham on 2026-11-23: highlighting, Run on board and Debug on the board's Linux (a breakpoint, the variables) work, after two fixes found there (install as a .vsix, 2aa7bda; lldb-server's PATH, d6f3f53) |

| **M modules** | files as modules: `use`, `pub`, qualified names, `use m.{a}`; klc's libraries as modules | **done 2026-11-23** (§11): the module system, its tests, debug information and the language server; lib/display.kl converted (`display.bcd` added); new lib/uart.kl, fmt.kl, text.kl, random.kl |

| **F C interop** | `extern fn`, `export fn`, C types and layout, the C ABI, C strings, C files and `-l` in the build | **done 2026-11-23** (§12): F1 the language, the ABI, the build and lib/c.kl (d8b4db6), F2 the tools (633f0ae), F3 docs (5716d5d). On the PC and the emulator; the board's Linux builds made, to be run there |

Rough effort: K1 about 1–2 days; K2 and K3 about 1–2 days each; K4 about
2–3 days including the driver; K5 about 1 day.

## 7. Testing

- **The test suite.** `tests/run/*.kl`, each with an expected-output
  comment block, run by `cargo test`: compile, run, compare.
- **Where tests run:**
  - every test on x86_64 (fast, no board);
  - the same set on the board's Linux (over SSH, with the board protocol)
    before each milestone closes;
  - bare-metal tests on the klausscc emulator, then the board.
- **Negative tests:** programs that must fail to compile, with the expected
  error text (`tests/fail/*.kl`).

## 8. Open questions (decide later)

- **Capturing closures.** Under manual memory management, who frees the
  environment? Options: no captures; captures by explicit allocation
  (`closure(alloc) |x| ...`); or arena-scoped closures.
- **Generics.** User-defined generics are a big feature; K2 uses built-in
  generic containers, as Go and Odin do.
- **Modules:** files as modules with `use`: done (milestone M, §11);
  packages (directories of modules, `use a.b`) later.
- **Name:** "Kl" is a placeholder.
- **Repository:** private GitHub grahamjonesgs/kl (Graham, 2026-11-20).

## 9. Milestone D: ownership and second-class borrows

Graham's decisions (2026-11-22):
- leaks stay a run-time matter (the leak checker); no linear types and no
  automatic free;
- the one-input rule for returning views;
- `unsafe { }` with raw pointers as the escape hatch.

Goal: no use after free, no double free, no dangling view, and no view
invalidated by growth (`append`), all at compile time, with no lifetime
annotations. A program without `unsafe` can't, at compile time: use or
free an owner after it was moved or freed; free something twice; keep a
view alive past the storage it views (a local, a frame, growth through
`append`/`take`/assignment, `free`); write through a view while another
view of the same place is live. Null is still checked at run time, and
`--checked` still checks everything at run time (what matters for
`unsafe` code).

The design below is the one decided on 2026-11-22, as refined while it
was built; each refinement or deviation is marked **(refined)**.

### 9.1 Two kinds of type

**Views** (borrows) point into storage owned by something else: `*T`,
`*const T` (a writable or read-only pointer); `[]T`, `[]const T` (a
slice); `str` (a read-only byte view).

**Owners** hold heap storage, and *move*:
- `box T`, from `alloc(T)`: a nullable owning pointer. It replaces `*T`
  for heap objects.
- `box []T`, from `alloc([]T, n)`: an owned heap slice.
- `[dyn]T` and `String`, as before, except that copying one moves it.
- A struct, enum or array containing an owner is an owning type and moves.
  Types without owners (integers, bools, C-like enums, structs and arrays
  of those, function values, views) copy as before.
- **(refined)** What a box holds is as writable as the place holding the
  box, like a `[dyn]` array's elements: `let b = alloc(T); b.x = 1;` is an
  error (`var b`), as in Rust.

**Raw pointers** are the escape hatch: `*raw T` and `[]raw T` may be
stored anywhere. Making one is safe (`x as *raw T` from any view or owner
of a T, without moving it). Following one, converting it back to a view or
an owner, and `free` of one need `unsafe { }`. `--checked` still checks
them when the program runs.

Syntax **(refined)**: `box` is a keyword; `raw` is a word only after `*`
or `[]` in a type. `box []T` is the owned slice (`box []const T` is an
error: an owned slice can be lent read-only).

### 9.2 Where views may live (the second-class rule)

A view may be a parameter, a local variable (`let`/`var`, a `for` or
`match` binding) or a temporary. It may not be a struct field, an enum
value, an element of an array, `[dyn]` or `box []`, a global, what a
pointer or box points to (no `*[]T`, `**T`, `box *T`), or a function's
result except under the one-input rule (§9.5). A raw pointer's target may
be anything.

`str` in a storage position is a *static* string: a literal, a constant,
or a str read from another storage position. Storing any other str (a view
of a String, a str parameter) in a field, an element, a `[dyn]str` or a
global is an error that suggests a String. `struct Person { name: str }`
keeps working for literals.
- **(refined)** Staticness is worked out per `str` local for the whole
  function (every value it is given must be static; a parameter never is),
  not per program point. A call's str result is static when the function
  has no view parameter, or one `str` parameter given a static str.
- **(refined)** `&` of a `str` local is an error: a `*str` writes into
  storage, and the local may hold a str that isn't static. (`&p.name` of a
  str field is fine.) A str bound by `match` to a String's text (through a
  view) isn't static either.

`fn(...)` types may have view parameters: a function value isn't a view
(no captures).

### 9.3 Moves (owners)

Assignment, `let`, passing by value, returning, struct literal
fields, array literal elements, enum values and `free(x)` move an owner;
the source path is then *moved* until assigned again. Using a moved path
is an error with a note at the move. Moves are tracked per path: a local,
its fields, and what a box owned by the local holds (`p.next` with `p: box
Node`): a partial move; `free(p)` on a partially moved `p` is fine (`free`
is shallow); `p = q` re-initialises all of `p`. No moves out of a place
reached through a view, out of an indexed element (`xs[i]`), or
**(refined)** out of a global: use `take(&place)` (returns the owner and
leaves the zero value: null, `[]`, an empty String) or `swap(&a, &b)`.
Flow-sensitive: a path moved on some paths into a join is maybe moved, and
using it is an error; a loop that moves in one iteration and uses in the
next is an error. `clone(x)` deep-copies an owner through its owning
fields. The leak checker stays: an owner that goes out of scope unmoved
and unfreed is reported at run time. `defer free(x)` uses `x` at block
exit, so moving `x` after it is an error (with a help line).

Refinements:
- **(refined)** No moves out of a global, as out of a borrowed place: a
  function can't follow what other functions moved (`take(&g)`).
- **(refined)** `match` on a place the function owns (a local, its fields,
  what its boxes hold) or on a temporary moves owner values into the
  bindings; on a place reached through a view, an index or a global it
  binds views of them: a box's or `box []`'s contents (`*T`/`[]T`), a
  `[dyn]`'s elements, a String's text (`str`), and a pointer to a struct,
  enum or array that holds owners; `*const` unless the place is writable.
  (The design said "can't be bound"; binding views is what makes trees
  readable through a `*const`.) Binding a whole owning value there is an
  error.
- **(refined)** A `match` arm with a guard may bind owners, but the guard
  can't move them (if it fails, the next arm binds the value again); the
  move happens when the arm is taken.
- **(refined)** `[x; n]` can't repeat an owner, other than `null`/`[]`;
  `null` is also the empty `box []T`.
- **(refined)** `take` and `swap` work on any type (`*T` arguments);
  `clone` of a view is an error (assignment copies it); `clone` of a type
  without owners is a plain copy.
- **(refined)** `free(s.xs)` of an owner held in a `let` struct is a move
  out of it, which is fine (A's rule against it was there because copies
  of the handle were aliases; now they are moves).

### 9.4 Borrows inside a function

Taking a view creates a loan on the place it views (`&place`,
slicing, `&xs[i]`, an implicit borrow); deriving a view from a view
inherits the view's loans. A loan is live from its creation until the
last use of any view carrying it, on any path (liveness over a control
flow graph, as Rust's NLL). While a write loan on path P is live, any
other access to P, a prefix or an extension of it is an error; while a
read loan is live, writes, write loans, moves and frees of P are. Sibling
fields don't conflict; `xs[i]` and `xs[j]` do (one path `xs[_]`). Each
view argument (or implicit borrow) of a call is a loan live for the call:
two that conflict are an error (`append(&s, s)`).

Implicit borrows: `box T` → `*T`/`*const T`; `box []T` and `[dyn]T` →
`[]T`/`[]const T`; String → `str`. They borrow, not move.
**(refined)** They happen wherever a view type is expected (arguments,
`let`/`var` with a view type, assignments to a view, returns, the branches
of an `if`, `match` or block giving such a value), and a writable view
needs a writable owner.

View parameters can't be moved or freed. A view of a global owner can't be
live across a call to a Kl function; views of global arrays and structs
without owners are fine; `shared` variables still can't be borrowed.
`for x in xs` over an owner borrows `xs` for the loop, and its elements
can't be bound by value if they own. **(refined)** A `for` over a fixed
array runs over a copy of it (as it always did), so it borrows nothing. `match` on a local place binds copy
values by copy and moves owner values out (a partial move); on a view
(`match *e`) they are bound as views (§9.3). Interrupt and `every`
handlers: no new rules.

How it is checked **(refined)**: each loan is a path (a local, a global,
a temporary, or what a view parameter points to, then fields, `[_]` for
an array's elements, and what an owner holds) made at a site; a view
made through a view has a loan per loan of that view, and remembers them
as its parents. A forward dataflow gives the loans each view variable may
hold, a backward one the variables' liveness; a loan is live where a live
variable holds it. An access conflicts with a live loan of an overlapping
path unless it goes through that loan or one it was made through (a write
through `p` doesn't conflict with `p`'s own loan, but does with a view
made from `p`). Paths are cut at 8 steps (a view following a list in a
loop), and then cover all below. Accesses: reads (deep; or shallow, of the
owner's own bytes: `.len`, `== null`, which don't touch what it holds),
writes (assignment, `append`, `take`, `swap`), moves and frees, new loans.
- **(refined)** Two-phase borrows, as Rust's: a call's argument loan
  acts as a read-only one until the call, so `append(&xs, xs.len)` and
  `f(&x, x.y)` are fine; when the call happens, a writable argument
  conflicts with any other live view of the same place (`f(&x, &x)`,
  `append(&s, s)`).
- **(refined)** A writable view passed where a read-only one is expected
  is a read-only loan (`let v: []const i64 = xs[..]` doesn't stop reads
  of `xs`).
- **(refined)** A temporary viewed in a loop is a new place each time the
  expression runs: a view of last time's is a conflict. So is a `let`
  (or loop variable, or binding) run again in a loop while a view of its
  previous value is in use.
- **(refined)** A call's view argument is an access to what it views (a
  write when the parameter is writable, the callee may write through it),
  so a view made from a view parameter can't be in use across a call that
  is given that parameter; and two arguments that view the same place,
  one writably, are an error even when they are copies of one view: a
  function takes its view parameters to be apart.
- **(refined)** "A view of a global owner can't be live across a call"
  covers a view of a global's heap memory, and a view of a global (or part
  of one) that holds an owner, also as an argument of that call
  (`fill(&G)` where `G: [dyn]i64`): the callee could reach the global
  directly too.

### 9.5 The one-input rule

A function with exactly one view parameter may return a view: the
result carries that argument's loans (and, for `str`, its staticness). A
function with no view parameters may return `str` only, and it must be
static. Any other function returning a view is an error that suggests an
index, an owned value, or splitting the function. In the body, the
returned view must derive from that parameter or be static.
- **(refined)** The rule applies to `fn(...)` types as well, so a
  function value's result carries its view argument's loans too.
- **(refined)** A view of a global isn't static (only a `str` read from
  storage is): returning `&TABLE[0]` from a function whose view parameter
  is something else is an error, as the design says, even for a `let`
  array (callers would take it for a view of the argument).
- A view returned by value of a parameter (the function's own copy) is a
  view of a local, and an error.

### 9.6 unsafe

`unsafe { ... }` is an expression block in which raw pointers may be
followed, converted to views or owners (`p as *T`, `p as box T`), and
freed. Everything else is checked as usual inside it. The guide shows an
arena (index) version of a linked structure first, then the `unsafe`
version.
- **(refined)** `as` makes a raw pointer of the same type from a view or
  an owner: `p as *raw T` from a `*T`, `*const T` or `box T`, `xs as
  []raw T` from a slice, `box []T` or `[dyn]T`, and `[]raw u8` from a str
  or String; in `unsafe`, the reverse (not to a `[dyn]` or String). A view
  made from a raw pointer has no loans: what it views is up to the code.
- **(refined)** Needing `unsafe`: `*r`, `r.f`, `r[i]`, `r[a..b]`, `for x in
  r`, `==` of raw slices (it reads what they point to), the conversions
  back, and `free(r)`. Not needing it: making one, copying, storing and
  comparing raw pointers, `null`, and a raw slice's `.len`.
- **(refined)** An `unsafe` block that does none of those is a warning.

### 9.7 What stays

Registers, devices, `wait`, interrupts, `every`, `critical`;
value-semantics structs and arrays; `defer`, `--leak-check` and
`--checked`; `*const`/`[]const`; null checks (a `box T` is nullable).

### 9.8 Status

- **D1 (types)**: `box T`, `box []T`, `*raw T`, `[]raw T`; `alloc` gives a
  box and `free` takes an owner (`box`, `box []`, `[dyn]`, String); the
  storage rule; static `str`; implicit borrows. The corpus, examples and
  guide follow: heap nodes are `box` and owned by their parent, view fields
  became indexes (word positions in command_dispatch and word_count, a
  window's start and length in slices), a struct of fixed arrays
  (expr_tree's `Env`). tests/run/checked_free_middle and checked_free_stack
  became compile errors (tests/fail/free_views.kl); their run-time
  versions come back with `unsafe` in D5.
- **D2 (moves)**: src/borrow.rs builds a control flow graph per function
  from the typed tree (blocks of events: moves, reads, writes, views made,
  copied and used; deferred statements at each way out of their block),
  and a forward dataflow of moved paths (may and must) reports uses of
  moved or freed paths, double frees and moves after a `defer` that uses
  the value. `take`, `swap`, `clone` (generated deep-copy functions, so
  only programs that use it get new code). The corpus follows: owners
  passed around are moved or lent, `take` where an owner leaves an element
  or a view's target, `swap` renamed in two programs that defined one.
  tests/checked/paths.kl and run/checked_double_free and
  checked_use_after_free are compile errors now (tests/fail/moves.kl);
  they come back as `unsafe` programs in D5.
- **D3 (borrows)**: src/loans.rs: liveness of view variables, the loans
  they hold, conflicts, two-phase call arguments, views of global owners
  across calls. Messages name the access, the view's place, and point at
  where the view was taken and where it is used later (or at the `for`
  loop that holds it). The corpus follows: an index instead of a view kept
  across reads (dyn_sort's `oldest`, const_views' `largest`), a clone
  instead of appending a String to itself, loops over indexes when the
  body grows the array. run/checked_stale_element, checked_stale_slice
  and checked_stale_str are compile errors now (tests/fail/views.kl);
  they come back as `unsafe` programs in D5.
- **D4 (the one-input rule)**: signatures (names.rs) and `fn` types are
  checked when resolved; the body's returned views (each `return` and the
  body's value, after the deferred statements) must hold only loans made
  through the view parameter's own loan. A call's view result already held
  its argument's loans (D3). No program of the corpus needed a change for
  it beyond D1-D3's; run/checked_dead_frame (a slice of a returned frame)
  is a compile error now (tests/fail/one_input.kl, one_input_body.kl), back
  as `unsafe` in D5.
- **D5 (unsafe)**: the `unsafe` keyword and block, raw conversions with
  `as`, the gates above. The run-time tests of checked builds came back as
  `unsafe` programs: tests/checked/paths.kl (all 29 access paths, each
  reached through a raw pointer), run/checked_use_after_free,
  checked_double_free, checked_stale_slice, checked_stale_str,
  checked_dead_frame, checked_free_middle and checked_free_stack; and
  run/unsafe_list.kl, a doubly linked list with raw `prev` pointers.
- **D6 (the corpus, examples and guide)**: chapter 6 of the guide is now
  "Ownership and borrowing" (06-ownership-and-borrowing.md): pointers, the
  heap and the growable types, then owners and moves, `take`/`swap`/
  `clone`, views and where they may live, what a view keeps from changing
  (the `append` example), the one-input rule, matching owners, an arena
  list and then the `unsafe` one with raw back pointers, and what is left
  to run time; every example is tested, with `kl fail` ones for the main
  errors. Chapters 4, 5 (read-only and moves), 7 (match bindings) and 15
  (types, keywords, built-ins, errors, limitations), the README, the
  editors' grammars (`box`, `unsafe`, `raw` after `*`/`[]`, `take`, `swap`,
  `clone`) and tools/build-guide-html.py's highlighter follow.
- **Review (after D6)**: an independent adversarial review (an Opus
  agent, 2026-11-23) found ten ways for safe code to reach freed memory in
  the first version; all are closed, with tests/fail/review_holes.kl,
  call_views.kl and the loop case in views.kl:
  - a view variable passed on to a call wasn't an access through it, and
    two arguments that were copies of one view weren't compared;
  - a call's view result shared its argument's loan, so a write through
    the argument didn't conflict with it: the result is now a view made
    through the argument (a child loan);
  - an access through a view was exempt from every loan the view *might*
    hold: now only from the loan it goes through, those it was made
    through, and loans held by no live variable but the view itself and
    the views it was made from (a cursor's possible places);
  - `xs[f()]`, `a == f()`: the base, or the left side, is worked out
    first and used after the right side runs, so it is held meanwhile;
  - a `match` guard could change the matched place before the bindings
    moved out of it, or move a part of a binding;
  - a str bound by `match` to a String's text was taken for static;
  - a `let` run again in a loop didn't count as a write of its slot.
- **Known limitations** (false positives): `swap(&xs[i], &xs[j])` (the
  elements of one array are one place; use a temporary); a view of a
  global owner can't be held across *any* Kl call, even one that never
  touches it; `for` can't bind owning elements (loop over indexes);
  matching a local enum by value moves its owners out (match `*(&e)` to
  inspect it); a view returned by a function borrows all of its argument
  (`let a = at(&xs, 0); xs.len` is an error while `a` is in use); a str's
  staticness is worked out per local, not per program point; a view of a
  block's local may be used after the block (memory-safe: the slot lives
  until the function returns, and a new value in a loop is caught).
  Ownership errors are reported once the program type-checks. Checking is
  fast for ordinary code (eighty cursor loops in one function: a few ms);
  a function where one variable gathers the views of forty re-borrowing
  loops takes about 4 s.
- **Known exclusivity gap (memory-safe):** a view parameter may point
  into a global that holds no owner, and the function may then write the
  global while a view of it is live, or the reverse (`fn f(p: *i64) { let
  v = &G[0]; *p = 5; print(*v) }` called as `f(&G[0])`). Nothing can be
  freed or moved that way (the global holds no owner; views of a global
  that does can't cross a call or be passed), so no memory is reached
  after it is gone, but two views of one place are live at once.
  Treating parameter and global places as possibly overlapping would
  reject every function that reads a global while it has a view
  parameter of the same type, so it is left as a documented gap.
- **Second review (2026-11-23)**, of 8fe9973..e168007, closed:
  - a raw pointer became a `*const`/`[]const` view without `unsafe`
    (assignment, argument, `if` join): only a view converts to a
    read-only view now; an `if` or `match` joining an owner with a view
    of what it holds lends the owner (it moved before);
  - a `match` guard lending or moving an owner binding (also from a
    temporary): a guard may read its owner bindings, but can't move them,
    and no view of them may outlive the guard;
  - a view variable read as an operand (`==`'s left side, a call
    argument, `append`'s target and values, a `for` loop's sequence, a
    returned or block value read before deferred statements run) could be
    given a new value by what runs next, ending its loans while the code
    still had the old value: a view variable's value is now taken into a
    temporary wherever it is read, so every such site is covered;
  - a false positive on guards over writable view bindings;
  - an `if`/`match` with an expected view type lends a String or box on
    each branch (`let w: str = if c { s } else { "" }`);
  - the message for a temporary made again in a loop;
  - the one-input rule counts only the view parameters a result could
    view: those whose target type holds the result's target type (through
    fields, elements and what owners hold), so `fn next_word(s: str, at:
    *i64) -> str` is fine. (A `fn` type still counts every view
    parameter.)
  Reproducers: tests/fail/review2_*.kl, tests/run/review2_*.kl,
  tests/run/one_input.kl.
- **Third review (2026-11-23)**, of a1924b6, closed three more holes and
  swept evaluation order:
  - `v[i]`, `v[a..b]`, `&v[i]` with `v` a slice or str *variable*: the
    code reads `v`'s header after the index or bounds run (which may give
    `v` a new value); the checker took `v` before them. It now reads `v`
    after them.
  - A view variable's value taken for an operand counted every loan the
    variable held later as its own (`cut(c, { c = c.next; 0 })`): a loan
    is an operand's own only if the operand held it when it was taken.
  - A `break`, `continue` or `return` out of a `match` guard could carry
    a view of an owner binding out: a guard can't jump out (a loop inside
    the guard is fine).
  - A `match` with an owner arm before a view arm now lends the owner.
  - The one-input rule's body check accepts a loan rooted at a view
    parameter only if it is the counted one.
  - The sweep compared, for every expression and statement kind, the
    order the checker's graph evaluates operands, reads places and runs
    deferred statements in with the order lower.rs emits; the table is at
    the top of src/borrow.rs. The one mismatch was the late header read of
    a slice or str variable indexed or sliced (above), fixed in the
    checker, so no generated code changed. Everything else matches,
    either exactly or because a loan or a hold covers a late read (`for`
    over a `[dyn]`, a String appended, an owner indexed).
  Reproducers: tests/fail/review3_*.kl, tests/run/review3_*.kl.
- **Fourth review (2026-11-23)**, of aef9cf7, fixed at the root:
  - **Evaluation order of indexes and slices**: the lowering now reads the
    header of a slice, str, `[dyn]` or String being indexed or sliced
    *before* an index or bound that runs code (base first, left to right,
    as in Rust), for every base expression (it read it after, so `{ v
    }[{ v = b; 0 }..]` sliced the new value while the checker had a
    special case for a bare variable only, now removed). An index or bound
    that runs no code keeps the old instruction order. The checker's one
    model, base first and held while the index or bounds run, is now what
    the code does. IR changed for one unchanged program, run/diverging.kl
    (an index that is an `if`), on its three targets; a slice bound that
    grows the array it slices (run/growth.kl had one) is now a compile
    error (tests/fail/base_first.kl). The sweep table in src/borrow.rs is
    updated; the rows read later (`for` over a `[dyn]`, a String appended,
    an array's element) are still covered by a loan or a hold.
  - **The cursor exemption**: a loan held only by a view and the
    variables it was made from counts as one of the view's possible
    places only while those variables haven't been given a new value
    since the view was made (tracked on every path, so a loop can't carry
    one pass's loans into the next: `while ... { let d = c.next; cut(c, {
    c = d; 0 }); }` is an error).
  - The rule that a guard can't `break`, `continue` or `return` out of
    the `match` applies to every guard.
  Reproducers: tests/run/base_first_*.kl (now valid programs: they view
  the value from before the bound or index), tests/fail/base_first.kl,
  tests/fail/review4_{ch4,ch5}.kl.
- **Fifth review (2026-11-23)**, of 2873e7b: a block whose value is a
  place (`{ xs }`, `unsafe { xs }`) handed the code that place's storage,
  which the checker took for a moved-out temporary; a later `xs = o`
  changed what a `for` (re-reading a `[dyn]`/String handle each pass) or
  an `append` (reading a String's bytes at the end) read. The lowering
  now copies such a value into a temporary (IR changed only for the three
  reproducer programs that do it, run/base_first_bl1-3). A checked build
  also checks, at each pass of a `for` over a `[dyn]`/String, that the
  element is still within the array's current length (this class of
  mistake now panics there in `unsafe` code: run/checked_each_shrink.kl).
  A second table in src/borrow.rs, "value or storage", lists what each
  kind of value is in the code (a place's storage or a fresh temporary)
  and what the checker takes it for; the block row was the one mismatch.
  Reproducers: tests/run/block_value_{fb2,fb3,fb4,ap1}.kl.
- **Sixth review (2026-11-23)**, of 63f1e6e: the `match` lowering bound
  later arms from a copy of the matched place made before every guard,
  while the checker held the place only through a guard whose own arm
  moved owners; a guard could change the place (a double free), and
  by-address bindings (an aggregate holding owners, matched through a
  view) pointed into the copy (changes lost, or a view of the next pass's
  value: type confusion). The copy is gone: a `match` with a guard holds
  the place from the tag's read until the arm taken has bound its values,
  through every guard, and binds from the place itself; a guard that
  changes what is matched is an error. IR changed for the five programs
  with a guard and a binding on a place: examples/reaction.kl (source
  unchanged), run/command_dispatch.kl and the review2/review3 guard tests.
  Also: `[[null; 3]; 2]` repeats an empty owner nested; a `loop`'s
  `break` value lends an owner where the loop's value is a view.
  Reproducers: tests/run/review5_*.kl, tests/fail/review5_*.kl.

## 10. Milestone T: editing, building and debugging (tooling)

Graham's brief (2026-11-23): the tooling to edit, compile and debug Kl in
VS Code, with no node or npm on the PC (so the extension is plain
JavaScript on the vscode API), connecting to the debug back ends that
already exist: lldb-dap on the PC, `klausscc --gdbserver` for bare metal,
lldb-server on the board's Linux. Four steps, each a commit:

- **T1, debug information** (7b13a1f; README "Debug information";
  src/debuginfo.rs): `klc build -g` and `run -g` emit DWARF metadata: a
  compile unit, a subprogram per function (and an artificial one for the C
  `main`, so `-O2` inlining keeps lines), a location on every instruction
  from its statement or expression, lexical blocks for blocks, `match`
  arms, `for` loops and a shadowing `let`, `#dbg_declare` records for
  locals and parameters (an aggregate parameter through a slot holding
  its pointer), the top-level variables, and types: integers and pointers
  as typedefs named as in Kl, `str`/slices `{ ptr, len }`, `[dyn]`/String
  `{ ptr, len, cap }`, structs, arrays, C-like enums as enumerations,
  tagged unions as `{ tag, payload }` with a union of one struct per
  variant. `-g` makes `-O0` the default; without `-g` the IR is
  byte-identical (tests/ir.sums). `nameTableKind: None`, as clang on
  Linux: LLVM leaves the base types it makes for `DW_OP_convert` out of
  `.debug_names`, which llvm-dwarfdump --verify reports (C too).
  editors/vscode/lldb/kl_lldb.py: lldb formatters. Tests
  (tests/debug/mod.rs): every x86 program also as a `-g` build at -O0 and
  -O2 with llvm-dwarfdump --verify (GNU ld's tail-merged strings allowed:
  C shows them too); every program's `-g` IR verifies for all three
  targets; lldb on the PC and on klausscc's gdbserver: a breakpoint by
  file:line, step in, by line, finish, and locals of eight kinds.
- **T2, `klc lsp`** (b91247a; README "The language server"): LSP over
  stdio with hand-written JSON (src/json.rs; klc still has no
  dependencies). Every change reruns the front end (driver::front_end,
  ownership and borrows included; about 3 ms for 1000 lines, release),
  with the checker reporting uses, expression types and local scopes to a
  thread-local recorder (src/ide.rs), a no-op in ordinary compiles.
  Diagnostics (notes with a place as relatedInformation, others in the
  message), hover (registers: access mode, width, address, attributes,
  fields), definition, references, completion (names in scope, keywords,
  and after `.` fields, len/cap, variants, registers and register fields,
  on text that doesn't parse: the checker is rerun with a placeholder
  name after the dot), document symbols, UTF-16 positions, the target
  from the initialization options or didChangeConfiguration. Test: a
  scripted session over the protocol (tests/lsp/mod.rs).
- **T3, the VS Code extension** (e5e57aa; editors/vscode 0.2.0, written
  by a subagent and reviewed): a hand-written LSP client, settings, a
  status-bar target picker, Build/Run/Run (checked)/Run on board as tasks
  with a `$kl` problem matcher, and a `kl` debug type resolved into
  lldb-dap configurations for the PC (launch), the emulator (klausscc
  --gdbserver, attach), the board's Linux (scp, ssh lldb-server, attach)
  and JTAG (untested). editors/install-vscode.sh installs it (done on the
  PC, replacing the 0.1.0 symlinks). Tested without VS Code by
  editors/vscode-test/run.sh on gjs: syntax, unit tests, and an end-to-end
  run against a stub vscode API with the real klc lsp, klc, klausscc and
  lldb-dap (driven over DAP with the configurations the extension makes:
  a line breakpoint in the .kl file, the locals through the formatters,
  `next`).
- **T4, docs**: the guide's chapter 19 (editing, building and debugging
  in VS Code; Vim), chapters 1 and 17, the README, editors/*/README.md.

Not done or not tried: the extension in VS Code itself (Graham: install,
reload, try the three debug targets); debugging on the board's Linux
(needs lldb-server on the board) and over JTAG (a DEBUG_EN bitstream); no
rename, formatting or signature help in the server (since added: formatting
in milestone Z, §17; rename, signature help and quick fixes in L, §18); Vim keeps
highlighting only (LSP client configurations documented, untested).

## 11. Milestone M: modules

Graham's design (2026-11-23):

- **Files and `use`**: one file is one module, named after the file.
  `use NAME;` finds NAME.kl in the importing file's directory, else the
  built-in library lib/NAME.kl; both is an error naming both paths. A
  module may `use` other modules; cycles are an error that names the
  cycle; each module is compiled once. Still whole-program: `klc build
  main.kl` reads every module it reaches.
- **Visibility and naming**: items are private unless `pub` (fn, struct,
  enum, top-level let/var; Kl has no type aliases). A pub type's fields
  and variants are all visible. A module's own items are visible
  unqualified in it; elsewhere `display.text(...)`, `display.SEG_A`,
  `display.Thing` in type positions, `display.Mode.Fast` in patterns.
  `use display.{text, dec};` also brings names in unqualified; no globs.
  Errors: a private item used from outside (a note at the item, a help to
  add `pub`); an unknown name in a module; a module name that clashes
  with a local, a global, a type or a device; an imported name that
  clashes with a local item.
- **Devices are global**: a device (and its interrupt sources) declared in
  any module is visible everywhere, unqualified, so `use board;` works as
  before and no program changes.
- `fn main`, interrupt handlers and `every` only in the root module.
- Symbols mangled so two modules can each have a `text`; the debugger
  shows `display.text`; the language server completes after `display.`
  and after `use `, goes to definition in a module's file, and reports a
  module's problems on its document or at the `use`.

What was built:

- **M1, the module system** (2e74430): src/modules.rs loads the program's
  file and every module it reaches (through `Files`: the built-in
  libraries, and the disk or the language server's open documents),
  detects cycles on the loading stack and reads each file once, then
  merges all items into one `ast::Module` under their keys: the program's
  own items keep their names (so a one-file program compiles exactly as
  before: ir.sums changed only for the programs edited), a module's are
  `module.name`. It checks `use m.{a}` lists, module-name clashes and the
  root-only items, and rewrites every qualified name (`m.x` in
  expressions, `m.T` in types and literals, `m.E.V` in patterns) to the
  name `m.x` after checking that `x` exists and is `pub`. Unqualified
  names, which locals may shadow, stay with the checker: names.rs and
  check.rs look each up through `Modules::key` (the module's own item,
  else one brought in, else a device; a module can't see the program's
  items). Since the ownership and borrow checks see one program of
  functions, a module's functions are treated exactly as the program's
  own (the two audit tables in borrow.rs are about evaluation order and
  are unaffected). A module's function is `@"kl.module::name"` in the IR,
  quoted, so no module name can collide with `kl.g.`, `kl.rt.` and the
  other internal prefixes; types and globals are `%struct.m.T`,
  `@kl.g.m.X`, which can't collide since the program's names have no dot.
  lib/display.kl became a module (`display.text`, `display.SEG_DP`, ...)
  with a new `display.bcd`, which replaced the hand-written `bcd` of four
  examples and the worked project. The suite takes a directory with a
  main.kl as one program.
- **M2, tests** (5e6909c): tests/run/modules (types, literals, `alloc`,
  casts and patterns across modules, `use m.{a}`, globals, a module used
  through two paths, a device in a module, views and owners across the
  boundary), modules_checked (a checked build's panic in a module),
  modules_every (the root's `every` calling a module); tests/fail/modules_*
  for each error; every target.
- **M3, debug information** (932669a): a module's function has no
  linkage name in its DISubprogram, so lldb shows `geo.norm1` in `bt` and
  takes `breakpoint set --name geo.norm1`; kl_lldb.py's formatters match
  a module's types (`geo.Shape`, `[]const geo.Point`) unchanged; tested
  under lldb (tests/debug/modules).
- **M4, the language server** (15275e5): open documents first, then the
  disk; every analysis redone on any change; completion of a module's pub
  items (signatures and `///` doc comments), of module names after `use `
  and of a module's items in `use m.{`; hover with doc comments;
  definitions in a module's file; a module's problems on its open
  document, else at the `use` with relatedInformation; a file without
  `fn main` checked as a module. The VS Code extension reads `= help:`
  lines; `pub` highlighted in VS Code and vim.
- **M5, docs** (d0bf4e4): the guide's new chapter 10 (modules and
  libraries; the later chapters renumbered 9 to 14, the guide's tests and
  tools/build-guide-html.py cope; a `kl module=NAME` block is a module of
  the next program), chapter 18 (reference), 19 (the language server),
  the README.

Then the libraries as modules (Graham's part 2):

- **lib/uart.kl** (5f84a1c), bare metal: `putc`, `puts` ('\n' as "\r\n"),
  `write_byte`, `getc`, `try_getc` (a tagged union, `uart.Rx.Byte(b)` or
  `Rx.Empty`, rather than a sentinel), `ready`, `read_line(&line)` with
  echo, Backspace/DEL, Ctrl-U, and CR, LF or CR LF as one Enter (a module
  variable remembers the CR). examples/uart_hello.kl and the bare-metal
  chapter use it. The suite gained `// uart-in:` (klausscc's --uart-in on
  bare metal, the mock's RX_DATA on the PC) to type into it.
- **Linux and libraries** (d219e88): a register Linux refuses, inside one
  of klc's libraries, is allowed there; the error is where the program's
  code calls a library function that uses one (directly or through the
  library's other functions), once per function, naming the register
  and the place. So `use uart;` alone compiles under Linux, and a library
  can mix bare-metal functions with portable ones (random's `hardware`).
  (The first version, one error at `use uart;`, couldn't allow that.)
- **lib/fmt.kl** (4e8bde6): hex and binary zero-padded, decimal (i64,
  u64) space-padded, `_fill` forms with any printable fill; each appends
  to a String (`fmt.hex(&s, n, width)`) or prints (`fmt.print_hex(n,
  width)`), allocating nothing. switch_watch (example and test) uses
  `fmt.print_bin`, output unchanged.
- **lib/text.kl** (52b869c): `parse_int` (decimal, 0x hex, signs; a
  tagged union `Parsed.Ok(n) | Empty | Bad(index) | TooBig`), `trim`,
  `trim_start`, `trim_end`, `starts_with`, `ends_with`, `contains`,
  `find_char`, `find` (-1 when absent), and a split that keeps only a
  position (`text.Split`) and takes the str again each step (`next`,
  `next_word`), since a view can't be stored. command_dispatch parses
  with it.
- **lib/random.kl** (8bce622): xorshift64* seeded through SplitMix64's
  finalizer, `seed`, `next`, `below` (rejection, no modulo bias), `range`;
  `hardware` reads the TRNG per MMIO_MAP.md (CPU_FEATURES bit 20 first,
  ENABLE, RESEED after a failed health test, READY polled with a bound,
  then DATA) and `from_hardware` seeds from it; bare metal only, since
  the TRNG's registers aren't `linux`.

Deviations from the brief and choices it left open: a `pub` item can't
show a private type of its module in its interface (a pub function's
parameters and result, a pub struct's fields, a pub enum's values, a pub
global's type), as in Rust (first allowed, then an error after the
review); `board.Seg7` is an error that says devices are written
unqualified; a module's struct, enum or global can't take a device's name
(a function can, as in the program's file); `use m.{a}` alone also uses
module `m`; a module's functions are `@"kl.m::f"` in the IR, quoted, and
have no DWARF linkage name (the program's own keep theirs); `text.Split`
keeps its separator as an i64 (as a u8, the one-input rule would count a
`*Split` as something `next`'s str could view).

## 12. Milestone F: C interop

The brief (OPEN_ITEMS.md §1 F, Graham 2026-11-23): `extern fn` to call C
(in `unsafe`), `export fn` for C to call Kl, C types with a tested layout
guarantee and the targets' C ABIs, clear errors for what can't cross, a
library `c` for C strings, C files and `-l` in the build on every target
(klc on the board too), a rule for checked builds, the ownership checker
kept sound around C calls; the language server, DWARF, editors and the
guide's chapter. Out of scope: varargs, unions, bitfields, C calling Kl
through function values.

What was built:

- **F1, the language, the ABI and the build** (d8b4db6, and 7eaede8):
  - Syntax: `[pub] extern fn name(params) [-> R];` and `[pub] export fn
    name(params) [-> R] { body }`; `extern` and `export` are contextual
    words before `fn` (no program used either as a name, and they stay
    names elsewhere). ast::FnAbi on FnDecl, names::FnSig and hir::Func. An
    extern's body is empty; its parameters are names only (a module's
    name may be one, `in_extern` in check.rs).
  - Checking (names.rs `c_signature`, `c_names`; check.rs): each parameter
    and the result must cross (cabi.rs `problem`, with a help line each);
    a call of an extern needs `unsafe` (and counts as a use of it); an
    extern is no function value; C names: the bare name (`c.strlen` is
    `strlen`); one function per C name in the program, except the same C
    function declared in several modules with the same C types (pointers
    of any kind to one type are one type, `same_c_type`); not `main` for
    an export; not a name klc's IR or runtime uses (`reserved`: `main`,
    `memcmp`, every `kl_` word of runtime/klrt.c, `kl_irq_*`,
    `kl_every_body`). A module's extern may take a built-in function's
    name, called only qualified (`c.free`); `use c.{free}` is an error.
  - Lowering (lower.rs `c_call`, `export_wrapper`, `c_decl_parts`): an
    extern is `declare`d once under its symbol, where the function would
    be, and called with cabi.rs's classification; an export is lowered as
    any Kl function (`@kl.NAME`; Kl calls it so, and a function value of it
    is that) plus `define @NAME` converting C's arguments; with `-g` the
    wrapper has an artificial subprogram, as `main`.
  - The ABI (src/cabi.rs), from klausscpu-llvm's
    clang/lib/CodeGen/Targets/KlaussCPU.cpp and clang's x86_64 lowering,
    each checked with `clang -S -emit-llvm` on a C file of every shape:
    narrow integers `signext`/`zeroext` (bool `zeroext`; KlaussCPU
    sign-extends every i32, x86_64 none); x86_64 structs up to 16 bytes as
    one or two integer parts (`i(8*min(size,8))`, then `i(8*(size-8))`,
    returned as `iN` or `{ i64, iN }`), byval (align max(align, 8)) when
    the integer registers left (6, 5 with sret) can't hold all its parts,
    or when bigger than 16; KlaussCPU structs up to 8 bytes as `iN`, up to
    16 as `[2 x i64]`, bigger ones as a pointer to a caller's copy; sret
    for results that don't fit. Parts go through a 16-byte, 8-aligned
    temporary. Where clang picks a narrower part type (`{ i64, i8 }` for a
    16-byte struct whose last 7 bytes are padding) klc's is the same
    register or stack slot.
  - Raw pointers: `p[a..b]` of a `*raw T` whose T can't itself be sliced
    is a `[]raw T` in `unsafe` (lower.rs `slice_ptr`: 0 <= a <= b as
    signed, b >= 0; a null p panics unless the slice is empty; no loans);
    `p as *raw U` between raw pointer types, safe. Slicing *through* a
    `*raw [N]T` needs `unsafe` now: it didn't (a hole found while adding
    this: `p[..]` read a dead frame in safe code; tests/fail/raw_slices).
  - The ownership checker: an extern call is an `H::Call`, so it is
    checked as a call of a Kl function with that signature (argument
    loans, two-phase, conflicting arguments, the one-input rule for a view
    result, `across_call` for views of global owners, whose message says
    C may call back an export fn); own.rs and borrow.rs skip the empty
    bodies.
  - The build (driver.rs): `FILE.c` arguments and `-l NAME`/`-lNAME`;
    each C file compiled on its own (`-O` level, `-g`; not with the
    runtime's `-D` options) into the private temporary directory as
    `cK-STEM.o`, then linked: hosted with the same clang (host clang;
    klausscpu-clang with the board's sysroot, `-static`; the board's own
    clang under KLC_HOST=klausscpu-linux), bare metal with
    klausscpu-llvm's clang, picolibc's headers and `-L
    picolibc-install/lib -lNAME` before libc.a. `--emit-ll` ignores them;
    a missing C file is klc's error. The bare-metal kit gains libm.a.
  - lib/c.kl: `string(s) -> box []u8` (an existing owner, freed with
    `free`, that lends the `[]const u8` `ptr` takes: no new type), `ptr`,
    `str` (strlen and `p[..n] as str`), `malloc`, `free`.
  - Checked builds: no runtime change was needed. kl_check_slow already
    passes an address in no block of its table and not in the dead stack,
    so C's memory is unchecked ("foreign"), while Kl's blocks reached
    through C are checked and a pointer into a returned C frame panics.
    Kl's `free` of C's memory panics (checked; undefined otherwise).
  - Tests: run/ffi_abi (every struct size 1–24 and shapes, all scalar
    widths both ways, registers running out, sret with stack arguments,
    exports C calls), ffi_layout (C measures Kl's sizeof and offsetof on
    Kl's values and checks them against its own), ffi_memory,
    ffi_checked, ffi_checked_{freed,free_c,frame}, raw_slice_{null,bounds};
    fail/ffi_{types,calls,names,dup_names,borrows,builtin_names},
    raw_slices; tests/suite.rs `// c:` lines, `c_files_cli`, and
    `board_host` with a C file and `-l m` (fake clang) and bare metal with
    the kit; tests/board.sh and board-native.sh build the C files.
- **F2, the tools** (633f0ae): tests/debug/ffi (lldb: a breakpoint in an
  export fn C calls, `bt` through C, `step` into C); klc lsp hover shows
  `extern fn`/`export fn` with the C name (tests/lsp); `extern`/`export`
  highlighted in VS Code and Vim; the extension's `kl.buildArgs` (0.2.6).
- **F3, docs** (5716d5d): the guide's chapter 13 "Calling C" (later chapters
  renumbered 10 to 15, every reference updated; a ```` ```c file=NAME.c ````
  block is a C file of the next program, tests/guide/mod.rs), chapters 1,
  6, 10, 16 (reference: syntax, the C interop section, options, errors,
  limitations), 15; the README; this section; OPEN_ITEMS.md.

Decisions the brief left open, and why:

- **The C ABI in klc, not C shims.** klc could have generated a C file of
  wrappers for clang to compile, getting the ABI for free; instead it
  emits clang's own lowering, so `--emit-ll` stays the whole program, no
  extra C compile runs, and the IR of Kl-to-Kl calls is untouched. The
  risk, a mismatch with clang, is what tests/run/ffi_abi covers on x86_64
  and the emulator (and the board's build), passing every size and shape
  both ways.
- **`c.string` returns `box []u8`**, an existing owner type, rather than a
  new CString type: moves, `free`, `defer free`, the leak checker and the
  borrow rules apply unchanged, and it lends the `[]const u8` that
  `c.ptr` takes, so the checker keeps it alive across the call.
- **Pointers C owns are `*raw T`**; struct fields holding pointers are raw
  (views can't be stored). A `*T` parameter is a view with a Kl call's
  rules; a view result follows the one-input rule (right for `strchr`,
  conservative for others), so the guide recommends `*raw` for C-owned
  results.
- **`*raw T` is opaque to C for any T**; `*T`/`*const T` require T to cross
  (C reads through them).
- **Foreign pointers are unchecked** in checked builds, as above: the
  build can't know C's blocks, and treating them as errors would make
  every C buffer unusable.
- **`p[a..b]` and raw casts** were needed for `c.str` (a str from a
  pointer and a length) and for C's buffers; slicing a raw pointer is the
  smallest form that fits Kl's slices (Zig has the same).
- **C names are never qualified**, so `pub extern fn` in two modules can
  declare one C function; Kl names stay qualified.
- **`kl.buildArgs`** in the VS Code extension (not asked for): without it a
  program with C files can't be built from the editor.

Invariants for a reviewer to check:

1. `c_call` and `export_wrapper` take their IR parameter list from
   `c_decl_parts`, consuming it in order: sret first, then one entry per
   Scalar or Indirect parameter and one per Direct part. A change to one
   of the three must change the others.
2. The x86_64 register count runs over the parameters in order: a scalar
   takes one register while any are left (saturating), a Direct struct
   needs all its parts free or goes byval. Clang turns such a struct into
   one integer when no register is left at all (`getIndirectResult`): the
   same stack slot, so equivalent.
3. A Direct part never reaches past the 16-byte temporary, and only the
   struct's own bytes are copied into it (the rest is undefined, as in
   clang's coercion through memory).
4. An export's Indirect parameter is handed to the Kl function as its own
   copy, which Kl may write: x86_64's byval is the callee's copy, and
   KlaussCPU's caller makes a temporary the callee may change
   (`dead_on_return` in clang's IR).
5. Without `extern`/`export`, the IR is byte-identical (tests/ir.sums,
   only additions).
6. Every symbol klc's IR declares or defines itself is `reserved`, else a
   second `declare` of it breaks the IR; `kl_irq_body_N`, `kl_irq_entry_N`
   and `kl_every_body` come from the handlers, the rest from klrt.c.
7. Two declarations of one C function produce one `declare`; their types
   must agree as C types (`same_c_type`), since every call site uses the
   attributes of its own declaration's types.
8. A raw pointer's slice creates no loan (borrow.rs treats it as a raw
   slice), so it needs `unsafe`; slicing through a raw pointer to an array
   needs it too.
9. An extern call's place in the checker is a Kl call's: if a future
   change special-cases `H::Call` (for example skipping `across_call` for
   calls known not to reach a global), externs must stay "may call any
   export fn".
10. The handler analysis (check.rs `contexts`) can't see through C: a
    handler that calls C, which calls an export fn that allocates, isn't
    caught. Documented (the guide: C may call export fns only within a
    call Kl made); `unsafe` is the promise.

**Review (2026-11-23)**: an independent Opus agent attacked F (fuzzing
about 360 programs on x86_64 and the emulator, and comparing about 5000
signatures with clang's IR: no code-generation bug). Fixed in F5
(99bd9cf), each with a regression test:
- **Blocker**: lib/c.kl's `c.str` was a safe fn running strlen on any
  `*const u8`, so safe code read past any object (`c.str(&t.a[0])` of a
  4-byte array). Graham's decision: the language gains **`unsafe fn`**,
  as in Rust: `[pub] unsafe fn` may be called only from `unsafe` code (a
  block or another `unsafe fn`, check.rs `extern_needs_unsafe`), its body
  is `unsafe` code (`unsafe_depth` 1, no "does nothing" warning), it is no
  function value (calling one needs no `unsafe`), `main` can't be one, and
  it doesn't go with `extern` (already unsafe to call) or `export`.
  `c.str` is a `pub unsafe fn` with its view parameter kept (the one-input
  rule ties the str to what `p` views); `c.str_in(b: []const u8)` is the
  safe, bounded form (to the first NUL within `b`, or all of it).
  `c.ptr`, `c.string`, `c.malloc` and `c.free` do nothing unsafe with a
  caller's pointer (the last two are externs).
- **Major**: the handler and `shared` analysis didn't see C calling back
  into Kl: an `every` handler calling C, which called an export that
  appended to a global `[dyn]`, compiled. check.rs `contexts` now takes
  every extern call to call every `export fn` (the assumption
  `across_call` makes); the notes say "perhaps through C".
- An extern returning a writable view of what a read-only view parameter
  views (`strchr(s: *const u8, ...) -> *u8`) let safe code write into a
  `let` owner: an error now (names.rs `c_signature`); a Kl function's body
  can't do it, and an extern has no body to check.
- In a module declaring `pub extern fn free`, a plain `free(p)` silently
  meant Kl's built-in: an error now (chosen over letting the extern shadow
  the built-in in its module, which would leave that module without Kl's
  `free` and make `free(x)` mean different things in different files).
- `export fn malloc` (or `write`, `memcpy`) replaced the C library's
  function the runtime calls: cabi.rs `RUNTIME_LIBC` lists klrt.c's
  undefined symbols in every configuration klc builds it (and memcpy,
  memmove, memset, which LLVM calls), and tests/suite.rs
  `runtime_symbols_reserved` keeps it current with llvm-nm. Declaring one
  `extern` stays fine.
- Tests: ffi_abi had no x86_64 struct that exactly fills the registers
  left (the reviewer's test is run/ffi_abi_fit); run/ffi_ext makes each
  narrow argument from a wide value with `as`, so a dropped
  signext/zeroext shows even at -O0 (checked by removing them: x86_64 at
  -O0 and -O2 and the emulator all fail).
- Nits: two declarations of one C function agree as their calls do (a raw
  pointer is any pointer, 64-bit integers of either signedness, an enum
  its tag: `cabi::same_c_type`), and a clash with lib/c.kl's private
  strlen is reported at the program's declaration; the guide states that
  an export's `*T` arguments mustn't point into memory a Kl top-level
  owner owns; no "unsafe does nothing" warning around a call of an extern
  that failed to parse.

Invariants added by the review: 11. a call of an `unsafe fn` goes through
`named_call` only (a function value of one is refused), so every call is
in `unsafe` code; 12. `contexts` adds the export edges after building the
facts and before every use of `calls`/`crit_calls`; 13. `RUNTIME_LIBC`
must cover klrt.c's undefined symbols (the suite test fails otherwise).

Known limitations (the guide's chapters 13 and 18): no varargs, unions,
bitfields, C globals or `noreturn`; C calls Kl only by an export's name;
a program always has Kl's `main`; `export fn` must be called on the
program's thread, while it runs; C code is never checked.

## 13. Milestone R: methods

The brief (OPEN_ITEMS.md §1 R, Graham 2026-11-23): `impl` blocks for the
program's and its modules' structs and enums, in the type's module,
several per type; the receivers **(decided)** `self` (`*const Self`), `var
self` (`*Self`) and `self: Self` (the value: a copy, or a move for owners
and structs holding them); calls that borrow automatically, the borrow
checker treating the receiver exactly as the explicit `&p` argument;
associated functions `Type.name(...)` (`m.Type.name(...)` in another
module); `pub`; `Self`; `unsafe fn` methods; `Point.len` as a function
value if it fits, `p.len` without a call an error with a hint; two
functions of one name and a method named like a field are errors; a
defined order for `x.y`; the language server, DWARF and lldb, mangling
consistent with modules, the editors, tests, the libraries where they
read better, the docs. Not in R: methods on built-in types, traits,
generics, operator overloading, `impl` of another module's type.

What was built:

- **R1, the language** (e85e03e):
  - Syntax (parser.rs `impl_decl`, `receiver`): `impl Name { [pub]
    [unsafe] fn ... }`; `impl` is a contextual word (before a name and
    `{`, like `device`), so no program loses a name. Each function becomes
    an `Item::Fn` with `FnDecl::method` (the type as written and the
    receiver). The receiver is parsed into the parameter `self` of type
    `*const T`, `*T` or `T`, so signatures, the one-input rule and the
    lowering need nothing new. `Self` is replaced by the type's name in
    the block's tokens before they are parsed (types, literals, `Self.f`,
    patterns all at once). `self` anywhere but a method's first parameter,
    `let self`, `var self: Self`, receivers written `self: *Self` (with a
    help naming `var self`), `pub impl` and non-functions in an `impl` are
    errors.
  - Keys (modules.rs): a method or associated function is keyed
    `Type::name`, after its type's key (`Point::len`, `geo.Point::len`).
    `::` appears in no other key, so a method can't collide with a
    module's function (`Point.len` of a module named `Point`); it is not a
    module item (not in `Modules::items`), being reached only through its
    type. `names::shown` turns a key into what users see, `Point.len`.
  - Names (names.rs `method_name`, `method_clashes`): the type must be a
    struct or enum of the same module (a built-in type, a device, a
    function, another module's type, also one brought in by `use
    m.{T}`, and unknown names are errors); no `extern`/`export` methods;
    two functions of one name in a type's blocks; a method named like a
    struct's field or an enum's variant (the method then gives up the name,
    so the field or variant still resolves, and its body is still
    checked). `Globals::methods` maps (type, name) to the function; `FnSig`
    gains its key and a `MethodSig` (type, receiver, `pub`).
  - Calls (check.rs `call`, `method_call`, `receiver`, `assoc_call`,
    `method_value`, `field_access`): see "The receiver" and "What `x.y`
    means" below. A method of another module without `pub` is reported
    where it is used (`method_visible`).
  - Symbols (lower.rs `func_symbol`): `"kl::Point.len"` for the program's
    methods (an empty module name: `kl.Point.len` could meet klc's own
    `kl.g.X` for a type named `g`), `"kl.geo::Point.len"` for a module's,
    as the brief suggested. The debug information names them `Point.len`,
    `geo.Point.len`, with no linkage name (as a module's functions), so
    lldb's `bt` shows that and `b Point.len` stops there. The hidden local
    of a temporary receiver, `self$`, gets no debug variable.
  - The language server: `ide::Sig` carries the `MethodSig`; hover shows
    `fn Point.len(self) -> i32` (the receiver as declared) with "method
    of `Point`" and the doc comment; completion after `p.` adds the
    methods `p` may call (a module's private ones left out), after `Point.`
    and `geo.Point.` the associated functions (and an enum's variants);
    names completion leaves methods out; the outline lists `Point.len`;
    definition and references come from the uses the checker records at
    the method's name in each call.
- **R2, tests** (0822455): see "Tests" below; and check.rs
  `private_in_public`: a pub method of a pub type is part of its module's
  interface, so it can't show a private type; a private type's methods
  may be pub (nothing outside can reach a value of it).
- **R3, the editors** (c56960d): `impl` before a type's name, `self`,
  `Self`, and `pub` before `unsafe fn`, in VS Code (0.2.7) and Vim; the
  guide's HTML highlighter.
- **R4, the libraries** (6f60a18): `random.Rng` has `next`, `below` and
  `range`, `text.Split` has `next` and `next_word`: each the module's
  function called on the value (added, not replaced: the functions stay,
  and no user had to change). lower.rs `lowered`: a method or associated
  function is lowered only when a lowered function, or a top-level
  variable's value, refers to it (every non-method function is lowered as
  before). Without it, adding a method to a library changed the IR of
  every program using the library; with it, the IR of every program that
  uses no methods is byte-identical (tests/ir.sums: only additions). The
  new methods are at the ends of the library files, so that the line
  numbers in their panics' messages don't move.
- **R5, docs** (1b4a5db): the guide's chapter 8 "Methods" (later chapters
  renumbered 9 to 16, every reference updated), chapters 10, 16 and 17,
  the README.
- **R6** (1448344): this section, OPEN_ITEMS.md, tests/board-native.sh
  (the two single-file method programs).
- **R7** (3977926): `self` can name no local of any kind (a `for`
  variable, a pattern's name), checked where locals are declared rather
  than in the parser's `let`.
- **Review (2026-11-23)**: an independent Opus agent attacked R. No
  memory-safety hole in receivers; fixed in R8 (714a829; docs R9), each with a regression
  test:
  - **Major**: `Dev.ctl.speed.faster()` (`var self` on a register field)
    compiled and changed a hidden copy: the register was never written,
    while the explicit `Speed.faster(&Dev.ctl.speed)` is refused. Graham's
    decision: `var self` needs a place, exactly as `&` would, so it is
    refused on every temporary (registers, call results, literals), with
    the explicit form's reason and a help (for a register: read it into a
    `var`, call, write it back; else store it in a `var` first). `self`
    and `self: Self` on temporaries stay (fail/methods_temporaries).
  - The hidden local `self$` showed in messages: it is now `self$T.f$`,
    and check.rs `hidden_names` rewrites it in every diagnostic to "the
    temporary receiver of `T.f`" (fail/methods_hidden_names, which also
    checks no `self$` is left).
  - `r.into_items()` with `r: *raw Bag` passed `*` of a view made from
    `r`, a move out of a view, while `Bag.into_items(*r)` compiles: a raw
    receiver for `self: Self` is now `*r` itself (run/methods_receiver_forms).
  - Mutants that no test caught: tests now cover a method used only as a
    function value (run/methods_value_only) or only in a global's value
    (methods_value_in_global), a `var self` call on `(*q)` and on a global
    writing through (methods_deref_receiver), a `self` receiver as a read
    loan beside `&p` (methods_self_read_loan), and a clashing method giving
    up its name (fail/methods_decl with `// no-error:` lines, a new kind of
    expectation in tests/suite.rs: substrings the diagnostics mustn't have).
  - Nits: `self` and `Self` are reserved names (no item, field, variant,
    method or local may take them; names.rs `reserved_names`), so `self.x`
    in an associated function can't read a global `self` (and says the
    function has no receiver); `Self` isn't substituted after a `.`;
    `Self` outside `impl` in an expression or literal gets the type's
    message; the receiver's synthesized type is named at `impl Name`
    rather than at `self`, so the language server's hover on `self` shows
    the parameter and references of the type leave `self` out; completion
    after `Self.` in an `impl` (found in the text, which may not parse
    yet); a `*box T` receiver finds `T`'s methods; an `if`/`match`/block
    receiver that owns memory is refused for view receivers (it moved the
    owner into the hidden local; the explicit `&(...)` is refused).
  - Shown names can collide (not fixed, documented): the program's method
    `Counter.bump` and a function `bump` of a module named `Counter` (used
    by another module) have distinct symbols (`"kl::Counter.bump"`,
    `"kl.Counter::bump"`), so the program is right, but messages and the
    debug information call both `Counter.bump`, and a breakpoint by that
    name stops in both. Making the DWARF names differ would mean showing
    users a name they never write.
  - Also: `random.Rng.seed(n)` and `text.Split.new(sep)`, associated
    functions beside `random.seed` and `text.split` (at the ends of the
    files, as before).

### The receiver

`r.f(args)` with `f` a method of `r`'s type T (or of what `r` points to)
is checked as the call `T.f(R, args)` where R is, by `r`'s type and the
receiver:

| `r` is | `self` | `var self` | `self: Self` |
|---|---|---|---|
| a place of type T (a local, global, field, element, `*p`) | `&r`, read-only | `&r`, which must be writable (else an error naming why it is read-only and both fixes) | `r` (a copy, or a move) |
| a temporary of type T (a call's result, a literal, a register field) | `&tmp`, `tmp` a hidden local given `r` first; refused for an `if`, `match`, block or `loop` value that owns memory (it would move a variable's owner into `tmp`) | refused, as `&r` is: the change would be lost (for a register field, the register never written) | `r` |
| `*T` / `*const T` | `r` (a `*T` as a read-only loan) | `r`, which must be a `*T` | `*r` |
| `box T`, or a view of one (`*box T`: `*r` is the box) | the box lends (`Retype`, as for any argument) | the same, writable only from a writable place | `*r` (a move out of the box for owners) |
| `*raw T` | in `unsafe` only: `r` as a view (no loans) | the same | `*r`, the raw pointer followed (as `T.f(*r)` in `unsafe`) |

The argument is built in HIR exactly as `expr_into` would build the
explicit one (`AddrOf`, `Retype`, `Deref`, a view's type narrowed to the
parameter's), then the other arguments are checked against the rest of
the signature; a temporary makes the call `{ let tmp = r; T.f(&tmp, ...)
}`. The receiver runs first, then the arguments, left to right: what the
explicit call does. A `shared` variable can't be a view receiver (it can't
be pointed to).

### Borrow-checker subtleties

None of borrow.rs, loans.rs and own.rs changed beyond the names in their
messages: they see an `H::Call` whose first argument is the receiver, so
every rule of §9 applies as written, and the two evaluation-order audit
tables at the top of borrow.rs need no new row. Consequences, each tested:

- `p.move_by(p.len())` and `s.push(s.items.len)`: the receiver's loan is
  two-phase, read-only until the call.
- `let r = p.x_ref(); p.move_by(1); use(r)`: the view a method returns
  carries the receiver's loan (one-input rule), so the write conflicts.
- `p.add(&p)` with `var self`: two views of `p`, one writable, in one call.
- `let xs = b.into_items(); b.count()`: `self: Self` moved `b`.
- `v.into_items()` with `v` a view: a move out of a view, refused.
- `G.count()` with `G` a top-level variable owning memory: a view of a
  global owner lent across a call, refused as `Bag.count(&G)` is (a known
  coarseness of §9.8: even a method that never touches `G`).
- A guard `if b.count() > 0` reads its owner binding through a view that
  ends with the call; `if b.into_items()...` is a move in a guard, refused.
- A temporary receiver lives in a hidden local of the enclosing block:
  a view a method returns of it is a view of a block's local (memory-safe,
  §9.8: the slot lives until the function returns, and a new value in a
  loop is a conflict, being a `let` run again). A temporary that owns
  memory is never freed (`make_stack().len()` leaks, as `f(make_string())`
  lending a temporary String does): left to the leak checker.

### What `x.y` means

In this order (the same for `x.y` and `x.y(...)`):

1. `m.y`, `m` a module the file uses: module `m`'s item, rewritten to its
   key by modules.rs before checking. A local, function, type, global or
   device can't have a used module's name (M), so nothing competes; `m.T.f`
   is then rule 3 or 4 on the key `m.T`.
2. `x` a local: a field or method of its value. A local hides the types,
   devices and globals of its name (as before R for enums and devices).
3. `x` an enum (not a local): its variant `y`, else its function `y` (a
   function can't have a variant's name).
4. `x` a struct (not a local): its function `y`; `T.f` without a call is a
   function value, `T.f(args)` a call with every argument written (a
   method's receiver too: `Point.len(&p)`).
5. `x` a device (not a local): its register (`Dev.reg.field`,
   `Dev.reg.trigger()`).
6. `x` a top-level variable: a field or method of its value.
7. Anything else: a field or method of the value of `x` (any expression).

Types, devices, globals and functions share one namespace, so at most one
of 3–6 applies to a name. For a value, a struct's field is found before a
method, but the two can't share a name. In a call, `x.y(...)` is a method
call when `y` is a method of the value's type (through a view or box),
else the call of the function value in the field `y` (as before R). `p.y`
without a call, `y` a method, is an error that says to call it and names
`T.y` as the function value; an associated function called on a value is
an error that says `T.y(...)`.

Decisions the brief left open, and why:

- **A method is a function, its receiver a parameter.** No new HIR node,
  no new lowering, no new rule in the ownership checker: everything §9
  proves about calls holds for method calls because they are calls. The
  cost is that the receiver must be built in the checker the way
  `expr_into` builds an argument, which `receiver` does, case by case.
- **`T.f` is a function value**, of the function's type
  (`fn(*const Point) -> i32` for a `self` method). It fits the existing
  rules (function values of `unsafe fn`s are refused as before), so it
  isn't an error.
- **`T.f(args)` with the receiver written** is allowed: `T.f` is a
  function, so calling it is calling a function value directly.
- **`self` and `Self` are reserved** everywhere: parameters, locals of
  every kind, items, fields, variants and methods (either would read as
  the receiver or the type); `Self` outside `impl` is an error that says what it is.
  Neither is a keyword in the lexer: both stay ordinary identifier tokens,
  as `impl` does, so no existing name broke.
- **`Self` by token substitution** in the `impl` block, before parsing:
  one place, covering every position. A side effect: a local named like
  the type hides it for `Self.f` exactly as for `Point.f`.
- **No `var self: Self`**: parameters are never `var` in Kl; copying into
  a `var` says the same.
- **A method may not share a field's or variant's name**, as the brief
  said for fields; variants added because `E.V` must mean one thing.
- **A pub method of a private type is fine; a pub method of a pub type
  showing a private type isn't**: Rust's rule, and M's for functions.
- **Temporary receivers are allowed for `self`**, for chains and
  `T.new(...).f()`; the alternative (an error asking for a `var`) made the
  brief's `a.b().c()` chains impossible on values. Not for `var self`
  (the review: a change to a temporary is lost), nor for an `if`, `match`
  or block value that owns memory.
- **Raw-pointer receivers in `unsafe`**, as `r.x` is.
- **Unused methods aren't lowered** (R4), to add library methods without
  changing any program's IR. They are still type-, ownership- and
  borrow-checked. Unused plain functions are still lowered (changing that
  would change every IR).
- **Mangling** `"kl::T.f"` for the program's methods rather than
  `kl.T.f`, which a type named `g`, `rt` or `shadow` could make collide
  with klc's own symbols.

Tests: run/methods.kl (associated functions, the three receivers on
places, views, boxes, temporaries and array elements, chains, `Self`, two
`impl` blocks, C-like and tagged enums, methods as values),
methods_owners (lending, moving, a view of the receiver, a list with
recursive methods), methods_borrow_ok (two-phase receivers, sibling
fields, views used then released, raw pointers and an `unsafe fn` method),
methods_modules/ (pub and private methods, `m.T.f`, `use m.{T}`, a
private type's methods), library_methods (the two forms agree); every one
also checked, with `-g`, at -O0 and -O2, on the emulator and built for
the board. fail/methods_syntax, methods_decl, methods_calls,
methods_borrows, methods_private/. tests/debug/methods (lldb: `b
Counter.bump`, `breakpoint set --name shapes.Rect.area`, `bt`, `*self`),
tests/lsp/methods (hover, definition, references, completion, outline).
The guide's chapter 8 (eight tested programs, two of them `kl fail`).

Invariants for a reviewer to attack:

1. `receiver` builds the same HIR (node kinds and types) as `expr_into`
   would for the explicit argument (`&r`, `r`, `*r`, the box's loan) in
   every row of the table above; in particular a writable view is passed
   as `*T` only when `place_access` says the place is writable, and a
   read-only one is typed `*const T` (the borrow checker makes a read loan
   from the type).
2. No path passes a receiver the checker didn't see as the argument: the
   hidden local's `Let` comes before the call in the same block, and is a
   `Stmt::Let`, so the loop and liveness rules treat it as any `let`.
3. A method is always reached through `Globals::methods` by (type, name),
   and the type comes from the receiver's checked type (`owner_of`), never
   from text; a private method is refused at every use (`p.f()`, `T.f`,
   `T.f(...)`, `m.T.f`).
4. Method keys contain `::` and no other key does; `func_symbol` maps them
   to symbols no other function, global or helper can have.
5. `lowered` reaches every function a lowered one calls or names
   (`H::Call`, `H::FuncRef`, also in top-level values): a method missing
   from the IR while something calls it would be an LLVM error, not
   silent; and every non-method function is still lowered.
6. A method's body is checked with `self` as a parameter of the
   receiver's type, so writing through `self` in a `self` method is the
   ordinary read-only-view error (with a help naming `var self`), and a
   `self` method can't call a `var self` one on `self`.
7. The IR of every program without methods is unchanged (tests/ir.sums,
   only additions), libraries included.

8. A `var self` call is made only on a place whose `place_access` is
   `Write`, or a writable view or box: never on a hidden temporary (R8).
9. Every diagnostic that names a hidden local has it rewritten
   (`hidden_names` runs after the ownership and borrow checks).

Known limitations (the guide's chapters 8 and 18): no traits, generics or
operator overloading; no methods on built-in types; no `impl` of another
module's type; no `var self: Self`; a method on a temporary that owns
memory leaks it; a method no code refers to isn't in the program (so a
debugger can't stop in it); a view of a global owner can't be a receiver
across the call, even for a method that doesn't touch the global.

## 14. Milestone O: Option and Result

The brief (OPEN_ITEMS.md §1 O, Graham 2026-11-23; his decisions are not
to be changed): built-in generic enums `Option<T>` (`Some(x)`, `None`)
and `Result<T, E>` (`Ok(x)`, `Err(e)`) with the variants written bare;
`None`, `Ok(x)` and `Err(e)` typed by their context, an error with a help
without one; `?` returning early (the same error type, no conversion;
`defer` runs); let-else, `if let` and `while let` with any single-level
enum pattern; built-in methods following R's receiver rules (`unwrap` and
`expect` panic with the location, saying when it was an `Err`); `==`; an
Option of an owner is an owner, of a view a view (second-class, the
one-input rule); they can't cross to C; the libraries replaced, keeping no
second API (`text.parse_int` gives `Result<i64, text.ParseError>`,
`uart.try_getc` `Option<u8>`, and sentinel functions converted where it
reads better); `wait change ... within T ms` without `else` gives an
`Option` (decided: yes); lldb, the language server, the editors, tests on
every target, the docs. Not in O: user generics, `map`/`and_then`, error
conversion, `Option` in C signatures, printing (P).

What was built:

- **O1, the language** (a3f2dea):
  - Types (types.rs): `EnumDef::generic` marks an instantiation
    (`Builtin::Option`/`Result` and its arguments). The enum table is
    `Enums`, a segmented vector of `OnceCell`s: `Enums::intern(b, args)`
    adds `Option<Point>` through a shared reference (the checker holds
    `&Globals` while it checks bodies, and `let x = Some(p)` may need a
    new instantiation), and an element never moves, so references into
    the table stay valid; no `unsafe` code. Each instantiation is an
    ordinary tagged union: tag u8, variants `None` (0), `Some(T)` (1),
    `Ok(T)` (0), `Err(E)` (1), so zeroed memory (`alloc`, `take`) is
    `None`. Its name is `Option<i64>` (arguments as messages show them,
    `Result<i64, text.ParseError>`), unique per instantiation.
  - Syntax (parser.rs): `Name<A, B>` in types (`>>` split; after `as`,
    only `Option`/`Result` take `<`, so `x as i8 < 0` compares); `e?`
    (`ExprKind::Try`); `if let P = e`, `while let P = e`, `let|var P = e
    else { ... };` (`Stmt::LetElse`); bare patterns `Some(x)`, `None`,
    `Ok(v)`, `Err(e)` (`PatKind::Builtin`); a let-else whose `else` went to
    a `wait change ... within` is an error asking for parentheses.
  - Names (names.rs): `resolve_type` of `Generic` interns it (arity,
    other names with arguments, `Option` without arguments are errors);
    `Globals::generic` refuses a `Result` holding an owner and a view;
    `Option`/`Result` are built-in type names; `Some`, `None`, `Ok`, `Err`
    can name no function, type, global (`reserved_names`) or local
    (check.rs `declare`), but may name a variant, field or method (written
    qualified). The storage rule (`no_view_in`) and the one-input rule
    (`one_input`, types.rs `view_sources`) use `view_like` and
    `view_targets`: an `Option`/`Result` holding a view is a view whose
    targets are its views' targets.
  - The checker (src/check/option.rs, a child module of check.rs): the
    bare variants (`bare_variant`), their patterns (`builtin_pattern`),
    `if let` (`if_let`), `while let` (`while_let`), let-else (`let_else`),
    `?` (`try_expr`), the methods (`builtin_method`, `builtin_field`), and
    `wait_option`. Everything becomes existing typed-tree forms (below).
  - The borrow graph (borrow.rs) and loans.rs: see "Ownership".
  - Lowering: only the IR type name, quoted when it must be
    (`%"enum.Option<i64>"`, lower.rs `enum_ty_name`).
  - C (cabi.rs): an `Option`/`Result` can't cross, with a help for each.
  - The language server: completion of the variants, of `Option` and
    `Result`, and of the methods after `o.`; hover documents them and shows
    `Option<i64>`; instantiations are never offered as names.
- **O2, the libraries** (e944bff): see "The libraries".
- **O3, tests and the fixes they found** (5887e99): below.
- **O4, editors** (78443b4): VS Code 0.2.8 and Vim colour `Option`,
  `Result`, `Some`, `None`, `Ok`, `Err`, `if let`, `while let`, `?`; the
  guide's HTML highlighter.
- **O5, docs** (4e33326; O6 942505d added a fail test): the guide's new chapter 9 "Option and Result" (chapters 9
  to 16 renumbered 10 to 17, every reference updated), chapters 7, 8, 10,
  11, 14, 15 (the worked project's `best` is an `Option`), 16 (reference:
  types, syntax, patterns, a section of its own, panics, errors,
  limitations), 17; the README; this section; OPEN_ITEMS.md.

### How each form is lowered

| Source | Typed tree (check/option.rs) |
|---|---|
| `Some(x)`, `None`, `Ok(x)`, `Err(e)` | `Variant(id, vi, [x])` of the instantiation |
| `e?` | `match e { Some(v) => v, None => return None }`; `Ok(v) => v, Err(x) => return Err(x)` (the function's own `Err`) |
| `if let P = e { A } else { B }` | `match e { P => A, _ => B }` (no `else`: `_ => {}`) |
| `'l: while let P = e { A }` | `'l: loop { match e { P => A, _ => break } }` |
| `let P = e else { B };` with one name `x` (or none) | `let x = match e { P(x') => x', _ => B };` (`match e { P => {}, _ => B }`) |
| ... with several names | the same per name, on `e` itself when it is a place read again unchanged (a local, global, fields, `*p`, constant or variable indexes), else on a hidden local holding it; the later `_` arms panic (never taken) |
| `o.is_some()` (and `is_none`, `is_ok`, `is_err`) | `match o { Some(_) => true, _ => false }` |
| `o.unwrap()`, `expect(m)`, `unwrap_err()` | `match o { Some(v) => v, _ => panic(...) }`, the panic at the method's name |
| `o.unwrap_or(d)` | `match o { Some(v) => v, _ => d }` (d evaluated only for `None`) |
| `wait change R within T ms` | `{ var to = false; let v = wait change R within T ms else { to = true; ZERO }; if to { None } else { Some(v) } }` |

A pointer receiver (`p.unwrap()`, `p: *Option<T>`) is `*p`; a raw one
needs `unsafe`. The hidden locals (`value$`, `error$`, `let-else$`,
`timeout$`, `wait$`) have a `$`, so they get no debug variable.

### Ownership

- **An `Option` or `Result` holding an owner is an owner**: types.rs
  `owns` already follows a tagged union's variants, so it moves, and a
  `match` on a place the function owns moves the payload out (a partial
  move: `o.Some.0`), on a place through a view, an index or a global
  binds a view of it (chapter 6's rule). `unwrap` and the other
  value-taking methods are such a `match`; on a place that isn't movable
  with an owning payload they are an error (they would have to move out
  of a view) rather than give a view, and `?` likewise. `take(&o)` leaves
  `None`. `empty_value` lets `[None; n]` repeat (any variant holding only
  empty values).
- **An `Option` or `Result` holding a view is a view** (`view_like`): it
  is second-class (`no_view_in`: no field, variant value, global, array or
  slice element, box or pointer target; `&o` is refused in check.rs, so
  `take`, `swap` and pointers to one can't exist; `clone(o)` is refused as
  for a view). In borrow.rs a local of such a type is a view variable:
  - a `Variant` with a view-like type makes a temporary holding the loans
    of all its view-typed values (`Copy` of their variables);
  - `match` on a view-like value takes its variable (`view(s)`: a local's
    value is copied into a temporary, as for any view) and binds each view
    (or view-like) name with those loans (`Copy`), and reads the place
    for the other names; a view-like value is a local or a temporary
    (it can be nowhere else), and owns nothing, so nothing moves;
  - calls: a view-like parameter is a view argument (two-phase,
    `Activate`, `Args`, writable when it holds a writable view:
    `view_writes`), and a view-like result is a view made through the one
    source argument (`view_sources` counts view-like parameters);
  - `Ev::Param` of a view-like parameter is a loan of what it views
    (`Root::Param`, its target from `view_targets`); returns are checked by
    loans.rs `returned` as for views;
  - `==`, `read_expr` and returns treat them as views.
- **No `Result` is both**: one holding an owner and a view is refused
  where its type is written (`Globals::generic`); `try_expr`'s hint skips
  such a type. So a view-like type never owns, and an owning one never
  carries loans.
- **Static strs** (own.rs): a str bound out of an `Option`/`Result` is
  never static (the `Option` is a local value, not storage), and a `Variant`
  of one isn't a store; a function value's `Option<str>` parameter counts
  as a view parameter for its str result.

### The libraries (Graham: replace, no second API)

- lib/text.kl: `pub enum ParseError { Empty, Bad, TooBig }` (C-like, so
  `print` shows it; the brief's form: the index `Bad` used to carry is
  gone) replaces `Parsed`; `parse_int` returns `Result<i64, ParseError>`;
  `find` and `find_char` return `Option<i64>` (they returned -1);
  `next` and `next_word` (and the `Split` methods) return `Option<str>`,
  `None` once nothing is left (they returned ""), so `while let Some(f) =
  parts.next(s)` walks the fields; the private `digit` gives an `Option`.
  `contains` is `find(...).is_some()`.
- lib/uart.kl: `try_getc` returns `Option<u8>`; the enum `Rx` is gone.
- Not changed: `random` (as asked), `fmt`, `display`, `c`, `board` have no
  sentinel results (`c.str_in` and `c.malloc` return pointers, null being
  C's own convention).
- Their users: tests/run/text_helpers, command_dispatch, library_methods,
  uart_poll, tests/fail/uart_linux, the guide's chapters 10 and 14, the
  README. tests/ir.sums: the six programs using `text` or `uart` changed
  (all of a library's functions are lowered, so `use uart;` alone changes
  the IR); each was checked: the uart ones differ only in `try_getc`'s type
  and tags and lib/uart.kl's line numbers.

Decisions the brief left open, and why:

- **Instantiations are tagged unions in the enum table**, not new `Type`
  variants: `match`, coverage, `==`, layout, moves, debug information and
  the lldb formatter all work unchanged; the cost is the shared-reference
  table (`Enums`).
- **Desugaring, not new typed-tree nodes**: every form is a `match`,
  `loop`, `return` or `panic`, so the ownership and borrow checks and the
  two evaluation-order tables at the top of borrow.rs need no new row: a
  `?` is a `match` with a `return` arm, and its `defer`s run as for any
  `return`.
- **Inference**: only from the expected type the checker already passes
  down, plus `Some(x)` from x. "The other arm" works by checking the arm
  that gives a type first: `match` already ordered literal arms last, and
  `needs_context` (bare `None`, `Ok(...)`, `Err(...)`, `Some` of one, a
  block ending in one) joins them; `if`, `==` and array literals likewise.
- **`Option.Some(x)`** is not supported (an error saying the variants are
  written bare): one spelling.
- **Value-taking methods move the payload**, not the whole `Option`: they
  are a `match`, so after `o.unwrap()` the tag can still be read
  (`o.is_some()`), while the value can't (`o.Some.0` is moved). Rust would
  refuse the first; the payload is what owns memory, so this is safe.
- **`unwrap_or`'s default is lazy** (evaluated only on `None`/`Err`): Kl
  has no destructors, so an eager default owner would leak; it doubles as
  Rust's `unwrap_or_else`.
- **`expect` panics with its message alone**, also on an `Err`: the panic
  takes one str, and building "msg: Err" would need the heap (not allowed
  in handlers). P will print the error.
- **ParseError is C-like** (`{ Empty, Bad, TooBig }`, as the brief wrote
  it), so it prints by name; the index of a bad byte is no longer given.
- **A `None` global**: a variant without values became a constant (its tag
  and a zeroed payload), so `var cache: Option<String> = None;` works. A
  variant holding values still isn't one.
- **A str out of an `Option<str>` is never static**: tracking staticness
  through Options would need per-value analysis; the cost is a false
  positive when storing one that is (copy it into a String, or keep the
  literal).

Invariants for a reviewer to attack:

1. Every value whose type is `view_like` and that the borrow graph sees
   has a variable with the loans of every view it may hold: a `Variant`
   (its view arguments), a `match` binding (the scrutinee's), a call's
   result (the source argument's, through a new loan), a parameter (its
   own loan), a block, `if`, `match` or `loop` value (collected), a local
   (assignments `Copy`). Only a value that views nothing gets no loans
   (`None`, an `Ok` of an integer, a `Some` of a str literal).
2. A view-like value can't be stored, pointed to, cloned, or reached
   through a place other than a local (so `match` on one needs no place
   projections, and no write can replace one behind the checker's back).
3. `view_like` and `owns` are never both true (`Globals::generic`).
4. A `match` that takes an owner out of a place reached through a view, an
   index or a global binds a view of it, and the methods and `?` that
   must move refuse such places when the payload owns memory.
5. `Enums::intern` gives one id per (builtin, arguments); ids of the
   program's enums never change (instantiations come after them), so the
   IR of a program without `Option`/`Result` is unchanged (tests/ir.sums).
6. The hidden locals of the desugaring are declared with `declare_hidden`
   (no scope entry: no program text can name them) or, for let-else's
   inner bindings, in a scope popped before the outer names are declared.
7. `?` returns a `Variant` of the function's own result type, built from
   the matched value's error (the same type, checked), so the early
   return passes the one-input rule exactly as the error would.
8. A let-else that matches a place several times does so only for places
   whose reading runs no code (`pure_place`); anything else is moved into
   a hidden local first, or refused when it can't move.
9. The language server's enum table is refreshed after the bodies are
   checked (ide.rs `enums`), since bodies add instantiations.

**Review (2026-11-23)**: an independent Opus agent attacked O and found
no blocker or major issue. Fixed in O8 (60a809d; docs O9), each with a regression test
(tests/fail/option_review, option_hidden_names, option_fn_value_view,
option_eq_held, option_module_names/; tests/run/option_review;
tests/lsp):
- A let-else binding one name twice (`let E.B(z, z) = ...`) compiled, the
  second `let` hiding the first and leaking an owner: `match`'s error now.
- The owner-and-view check of a `Result` ran before the fields of a
  struct declared later were known (`fn(Result<A, str>)` above `struct A
  { s: String }` passed): `Globals::generic` records the instantiations
  written before the layouts are ready, and `mixed_later` checks them
  once they are.
- `Some(1)` took i64 before the other side could type it (`Some(1) ==
  o`, `if` and `match` branches, array elements, with `o: Option<u8>`):
  check.rs `context_rank` orders what is checked first, 2 for what has no
  type of its own (`None`, `Ok`, `Err`), 1 for what has one only when
  nothing says otherwise (literals, `[1, 2]`, `Some(1)`), 0 for the rest;
  `if`, `match`, `==`, array literals and `if let` use it.
- Test gaps that mutants survived: a function value with an Option-of-
  view parameter, `[Some(s); n]` of an owner, `==` holding its left
  Option's loans.
- Nits: the hidden locals are named for what they are in messages
  (`HIDDEN_O`, as R's `self$`); "an Option<String>"; `[Ok(0); n]` repeats
  (a variant whose values own nothing is empty); `>=` and `>>=` right
  after type arguments are split (`Option<i64>= None`); `Option.Some(x)`
  in a pattern says the variants are written bare; the language server's
  hover shows no tag for a built-in variant and says a name is bound by
  `if let`, `while let` or `let ... else`; `Option`, `Result`, `Some`,
  `None`, `Ok` and `Err` can't name a module (modules.rs
  `reserved_module`).
- Graham's decisions on the open points: examples/reaction.kl's best time
  is an `Option` now (its IR sums re-blessed after checking); payload-only
  moves and the lazy `unwrap_or` stay, documented plainly in chapter 9;
  `Result<(), E>` waits for S's unit type (OPEN_ITEMS §1 S).

Known limitations (the guide's chapters 9 and 18): no user generics; no
`map`, `and_then`, `ok_or` (closures); nested patterns; no error
conversion; not across C; not printable (P; since §16 they are); a global can start only as
a variant without values; an `Option` of a view can't be stored, nor a
str out of one; `Option<*T>` doesn't convert to `Option<*const T>` (only
the outermost `*`/`[]` converts, as for other types); `Result<(), E>`
can't be written (Kl has no `()` type syntax), so a function that only
fails returns `Option<E>` or `Result<bool, E>` (S added `()`: §15); a
method's or `?`'s temporary that owns memory and isn't moved out
(`f().is_some()`) leaks it, as for R's methods.

## 15. Milestone S: the `os` module

The brief (OPEN_ITEMS.md §1 S, Graham 2026-11-23): the unit type `()`
(Graham, after O), the same as a function's "nothing" if that fits;
`lib/os.kl` for the Linux targets only (bare metal: an error naming the
target and `uart`), in Kl over libc through `extern fn`, the runtime
adding only what Kl can't do: `os.args()`, `os.getenv`, `os.exit` (`-> !`
or the checker knowing it diverges; `defer`s don't run; flush first),
`os.read_line` and `os.read_all` on stdin, `os.eprint` (likely a
built-in; sane order with `print`), `os.File` (`open`, `create`,
`append_to`; `read`, `write` (all of it, EINTR), `read_line`, `close`),
the str-to-bytes conversion that was missing, a decision on whether a
File is an owner, open files in `--leak-check`, `read_file`,
`write_file`, `remove`, `exists`, `os.Error` (`code`, a static `message`,
matchable kinds), `now_ms`, `sleep_ms`; `fn main() -> Result<(), E>`
printing `error: ` and the error, status 1 (os.Error, C-like enum, str,
String; anything else refused until P); the suite's arguments, stdin,
environment and scratch files, mirrored in tests/board.sh's check.sh and
tests/board-native.sh; the language server, VS Code's Run terminals, a
guide chapter, the reference, README, this section, OPEN_ITEMS.

What was built:

- **S1, `()` and `-> !`** (a159efa):
  - Syntax: `()` as a type (parser.rs `type_expr`, `TypeExprKind::Unit`)
    and as a value (`ExprKind::Unit`, checked as the empty block `{}`, so
    everything after the checker sees what it always did); `!` as a type
    (`TypeExprKind::Never`); `Ok(())` in a pattern (the variant's value
    kept as the name `()`, which no name can be; check.rs
    `variant_pattern` treats it as `_` after checking the value's type is
    `()`).
  - `()` is `Type::Unit`, the type functions without `-> T` already had:
    `-> ()` and `fn(A) -> ()` are the same types as before (and show as
    before: `fn(A)`). names.rs `valueless`, called from `no_view_in` (so
    from every storage position: fields, variant values, array, slice,
    `[dyn]`, box and pointer targets, top-level variables) and for
    parameters (declared and in `fn` types), refuses `()` and `!` there;
    `&` of a `()` is refused (check.rs). `Option<()>`, `Result<(), E>`
    (names.rs `generic` refuses only `!` now), `let x = f();` of a
    nothing-returning `f`, `Some(())`, `()` locals and `==` on `()`
    (both sides run, then `true`; check.rs) are allowed; `incomparable`
    went (every value type compares now).
  - Lowering (lower.rs): a `()` local has no slot (as a `!` one), a load of
    `()` is no value, a `()` value in a variant is neither stored nor
    bound (no GEP), a payload's `()` is LLVM's `{}`, and the comparison of
    two `()` fields is `true`. Debug information: a payload's `()` is a
    zero-size struct named `()`, which kl_lldb.py shows: `Ok(())`.
  - `-> !`: the body must not complete (check.rs `func`, with its own
    message); `return` in it is an error; a call of it (`H::Call` or a
    function value of type `fn(...) -> !`) is lowered as the call and then
    `unreachable` (lower.rs `never_returns`; before, any `Never`-typed
    call was taken for one whose argument diverged, and not made); borrow.rs
    ends the path after it (`cur = None`), so a value freed before the call
    isn't "maybe freed" after the join (tests/run/unit's `consume`; checked
    by removing the line). An `extern fn` may be `-> !` (C's `noreturn`):
    cabi.rs passes it as `void`.
- **S2, the os module** (afe9d1a):
  - lib/os.kl, Kl over the C library: `read`, `write`, `close`, `unlink`,
    `access`, `clock_gettime`, `nanosleep`, `__errno_location` (glibc and
    musl both export it); `c.string` for paths. The runtime's `kl_os_`
    functions (runtime/klrt.c, hosted only) do what Kl can't: keep argc
    and argv (`kl_os_init`, called by the C `main`, which takes `argc` and
    `argv` only when the program uses `os`, so every other program's IR
    is unchanged), `open` (variadic in C: Kl has no varargs; O_CLOEXEC,
    EINTR), `getenv` (os.kl's `getenv` has its name), exit through
    `kl_exit` (flush, timer stopped, leak report; `_exit` inside an
    `every` body), `strerror` made static, `fflush` of `print`'s buffer
    before reading stdin, and the open-file count. names.rs `c_names` lets
    only klc's own `os` module declare `kl_os_` functions, which klc's IR
    never declares itself; cabi.rs `RUNTIME_LIBC` gained `strerror`.
  - `os.args()` returns `[]const str` with no view parameter, which the
    one-input rule refuses (the zero case allows only a static str). The
    choice: klc's libraries may return a read-only view (`[]const T`,
    `*const T`) from a function without view parameters (names.rs, step
    4); loans.rs still checks the body, so what it returns must carry no
    loan (args: a raw pointer's slice, made in `unsafe`). Callers get a
    view without loans, as a static str; the strs read from it are static
    (own.rs: read from storage). Users' functions keep the rule as it was.
  - `os.getenv(name) -> Option<str>`: the str is the environment's, but the
    signature has one str parameter, so callers take the result to view
    `name` (static when `name` is a literal), and an `Option`'s str is
    never static (O). Documented; copying into a String keeps it.
  - `os.eprint(...)`: a built-in, since `print` is variadic and Kl has no
    varargs. modules.rs `OS_BUILTINS` lets `os.eprint` (and `use
    os.{eprint}`) through the qualified-name check for klc's `os` only;
    check.rs `named_call` checks it as `print` and makes `H::Print(args,
    true)`. It writes with `kl_eprint_*` (klrt.c `out(2, ...)`, which
    flushes stdout first: the order holds when both go to one file), whose
    declarations are emitted only by programs that use it (lower.rs
    `decls`), so no other IR changes.
  - `os.File` is an owner. Its read-ahead buffer (`ahead: box []u8`,
    allocated on the first `read_line`) makes it one by §9's rules: it
    moves; `close(self: Self)` takes it, so use after close or after a
    move is the ownership checker's error; `read`, `read_line` take `var
    self` (they move through the buffer), `write` takes `self`. `clone` of
    anything holding an os.File is refused (check.rs `holds_file`): the
    copy would close the descriptor twice. The moved-value note names it
    ("an os.File, which owns an open file") and drops the `clone` advice.
    Standard input's read-ahead is a module array (`stdin_ahead`, 16 KiB),
    not the heap: a global owner can't be lent across a call (§9), and a
    buffer left at exit would be a leak report.
  - Reading lines (os.kl `line_from`, for stdin and Files): "\n" or
    "\r\n" ends a line; a "\r" ending a block read ahead is held back and
    dropped only if "\n" starts the next; a last line without "\n" is a
    line; `false`/`Ok(false)` leaves the String empty. The String is
    cleared with `free(take(line))` (Kl has no truncation).
  - `os.Error { errno }` with `code()`, `message()` (a static str: no view
    parameter, and the body's str comes from a raw pointer) and `kind()`,
    an `os.ErrorKind` (ENOENT, EPERM/EACCES, EEXIST: the same numbers on
    x86_64 and asm-generic).
  - `fn main() -> Result<(), E>` (names.rs `main_result`): check.rs
    `main_wrapper` makes `main$`, `match main() { Ok(()) => 0, Err(e) => {
    eprint("error: ", TEXT, "\n"); free(e); 1 } }` in the typed tree (TEXT
    `e.message()` for an os.Error), which the C entry calls: checked,
    ownership-checked and lowered as any function (so checked builds and
    `-g` need nothing new). Any target (bare metal prints on the UART).
  - Bytes: a str converts to `[]const u8` (check.rs `coerces`), a String
    lends one (`lendable`, `lend`), and `b as str` views a `[]u8` or
    `[]const u8` as a str (`cast`, an `H::Retype`); own.rs counts such a
    str as not static ("the bytes of a slice").
  - `klc run FILE.kl -- ARGS`.
- **S3, tests** (fe461bd), see "Tests" below.
- **S4** (42d2e18): tests/board.sh and board-native.sh (tests/board-io.py),
  the language server, VS Code 0.2.9, the grammars.
- **S5, docs** (fd14e42): the guide's new chapter 11 "Programs on Linux: arguments,
  files and exit status" (later chapters renumbered 11 to 17 → 12 to 18,
  every reference updated), chapters 1, 4 (`()` and `-> !`), 5 (str as
  bytes), 9 (`Result<(), E>`), 10, 12, 17 (reference), 18; the guide's
  tests gained `args=`, `env=`, ```` ```text input ```` and ```` ```text
  file=NAME ```` (tests/guide/mod.rs); README; this section; OPEN_ITEMS.

Decisions the brief left open, and why:

- **`()` is the existing `Type::Unit`**, so "returns nothing" and `-> ()`
  are one type with no new rules for calls, function types, `return` or
  debug information. It is a value only where it costs nothing: locals
  (no slot), results (`void`), and inside `Option`/`Result` (no bytes).
  Fields, elements, pointer targets, parameters and globals of `()` are
  refused rather than given zero-size storage: Kl has no generics, so
  nothing needs them, and each would touch layout, the C ABI and the
  debug information for no use.
- **`-> !` rather than a special case for `exit`**: Kl already had the
  `Never` type for `return` and `panic`; a written `!` lets user functions
  and C's `noreturn` functions say it too, and the ownership checker
  benefits everywhere.
- **File is an owner**, as the brief hoped: the read-ahead buffer makes
  copies wrong anyway (two copies would each hold bytes the other lost),
  and §9 then gives use-after-close, double close and use-after-move as
  compile errors for free. The price: a File in a global can't be lent
  across a call (§9's coarse rule), so standard input isn't a File, and
  there is no `os.stdin()`.
- **`os.eprint` is a built-in of the module**, not a global built-in: it
  is an operating-system stream (bare metal has none), and `os.` keeps it
  next to the rest. The module has no item for it; the language server
  lists it after `os.` from `OS_BUILTINS`.
- **`append_to`** for the append mode (the brief's suggestion).
- **The runtime's part is small and private**: `kl_os_` functions only
  the os module may declare, so a program can't bypass the module's
  checks, and they never enter the IR of a program without `os`.
- **`main$` in the typed tree** rather than IR written by hand in the C
  entry: the error's message, enum name, String free and checked-build
  checks come from the ordinary lowering.
- **The str-to-bytes conversion is implicit** (only to `[]const u8`, which
  can't write), like `[]T` to `[]const T`; the reverse needs `as str`.

Tests: tests/run/unit, os_args, os_stdin, os_stdin_end, os_stdin_empty,
os_stdin_big (186 KB of input), os_files (partial reads, 128 KiB with a
CR LF split across reads and a lone CR at a read's end, append, create
emptying, errors), os_permission (chmod through C; root reads anyway, so
it prints the same as root), os_exit (nested calls, `defer`s not run,
status 3), os_eprint (`// merged:`), os_time (`sleep_ms` under an `every`
timer), os_leak_file (`--leak-check`: "1 file still open"),
main_result_errno, _enum (also bare metal), _str, _string
(`--leak-check`: freed), _ok, bytes_str, extern_never (C's `exit` as `->
!`); tests/fail/unit_errors, os_baremetal, os_file_moved, os_file_let,
os_misuse, main_result_ok_value, main_result_error_type,
main_result_view, bytes_str, bytes_str_static, and three updated
(equality_errors, operator_errors, option_infer: `()` compares, and
`Some(())` is fine); tests/debug/option (`Ok(())`), tests/lsp
(`os_module`). tests/suite.rs: `// args:` (`{scratch}`, `{dir}`), `//
env:`, `// stdin:`, `// stdin-raw:`, `// stdin-repeat:`, NAME.stdin, `//
merged:`. tests/ir.sums: additions only.

Invariants for a reviewer to attack:

1. No value of type `()` is ever stored or passed: `valueless` covers
   every storage position (through `no_view_in`) and parameters; `&` of
   one is refused; lowering gives `()` locals no slot, so any path that
   reached one (`place` of a `()` local) would produce invalid IR, not a
   silent bug.
2. A call is lowered as a call iff it isn't an operand-diverging
   expression: `never_returns` (the callee's own result is `!`) decides,
   and after the call comes `unreachable`; borrow.rs's `cur = None` after
   the same calls.
3. The IR of a program that doesn't use `os`, `os.eprint`, a `Result`
   main or `()` values is byte-identical: main's parameters, `kl_os_init`,
   the `kl_eprint_*` declarations and `main$` appear only then
   (tests/ir.sums).
4. Only klc's `os` module may declare a `kl_os_` function, and klc's IR
   declares none of them itself (so no second `declare`).
5. The library exception to the one-input rule is for a read-only view
   from a function of klc's own libraries with no view parameter; the
   body's returned view must carry no loan (loans.rs `returned`).
6. A File can't be copied: it is an owner (moves), `clone` of anything
   holding one is refused, and a struct literal `os.File { ... }` makes a
   new owner, as for any owner (a File made from a descriptor number is
   the program's business, like C's `fdopen`). The empty File (zeroed:
   `take`, `alloc`) is closed (`open` false): nothing reaches a
   descriptor through it, and only `open_as` and `close` of an open File
   move the open-file count.
7. `os.eprint` is recognised by its key `os.eprint` only when klc's `os`
   module is in the program (a file os.kl of the program's own is
   another module, and `use os;` finding both is an error).
8. `main$` matches on main's own result type (variant 0 `Ok`, 1 `Err`),
   frees only a String error, and is the C entry's callee; the program's
   `main` stays `kl.main` for the debugger.

9. Every view-to-view conversion keeps its operand's loans: `b as str`
   (borrow.rs `H::Retype`, read-only); the only loan-free ones turn a
   view into a raw pointer or, in `unsafe`, back.

**Review (2026-11-23)**: an independent Opus agent attacked S (fuzzing,
mutants, the board's busybox scripts). Fixed in S7 (2ccbfdc) and S8
(62c64e4), each with a regression test:
- **Blocker**: `bytes as str` dropped the slice's loans (borrow.rs took a
  non-owner `H::Retype` to view nothing): `let s = h[..] as str;
  free(h); print(s)` compiled, and a function without view parameters
  could return its own array's bytes as a str its callers took for
  static, and kept in a global. The str now carries the slice's loans,
  read-only, so reading `h` meanwhile is still fine
  (tests/fail/bytes_str_loans, run/bytes_str_loans). The other
  `H::Retype`s were audited: owners lent (already borrowed), raw
  pointers made from views and views made from raw pointers in `unsafe`
  (loan-free by design).
- **Major**: the empty os.File (`take(&f)`, `alloc`) was descriptor 0,
  stdin: closing it closed stdin, writing wrote to whatever reused fd 0,
  and the open-file count went wrong. Graham's decision: the zero File is
  a closed one. File gained `open: bool`; every method of a closed File
  (`close` too) gives EBADF; the count moves only for real opens and
  closes (run/os_file_empty).
- A path or a variable's name with a NUL byte was cut there (a name
  checked to end in ".log" wrote another file): EINVAL from every
  function taking a path, `exists` false, `getenv` None (run/os_path_nul).
- Graham kept `getenv` as it is (its str tied to the name: static for a
  literal; C code could `setenv`); the guide says to copy it to keep it.
- The guide's log example raced with itself in the parallel suite (39 of
  600 runs): it writes in `{scratch}` now. The suite's `// merged:` run
  gets a new scratch directory, the same input and its exit status
  checked, as the board's check.sh does.
- Nits: `os.exit` outside 0..=255 panics (256 was success); an extern
  `-> !` that returns traps (`llvm.trap`, every build) rather than running
  into what follows; musl's "No error information" is "unknown error" as
  glibc's "Unknown error N" is; `os.remove` reads errno before `free`; an
  error in the middle of a line empties it (`os.read_line`'s doc);
  `kl_rt_main_error` and `kl_os_main_error` (dead) removed; check.sh
  substitutes `{scratch}` without sed (a TMPDIR with `&` or `|`); `*raw
  ()` gets the "can't be ()" message.
- Mutants that survived, now killed: a `fn(...) -> !` value ending the
  path (run/unit), a user function returning a static view
  (fail/static_view_user), user `kl_os_` names (fail/os_runtime_names),
  the flush before reading stdin (run/os_prompt: bytes written around
  `print`'s buffer), `write` going on after a partial write
  (run/os_pipe: a child process reads a pipe slowly while the parent's
  `every` timer interrupts its blocked writes). EINTR can't reach `read`
  or `write` in a Kl program: the runtime installs SIGALRM with
  SA_RESTART, so the kernel restarts them (only `nanosleep` returns
  EINTR, which run/os_time covers).

Known limitations (the guide's chapters 11 and 18): `os` is Linux only;
no directories, file information, seeking, read-and-write Files,
processes, sockets, or a File for standard output; an os.Error is the
errno alone; `getenv`'s str is tied to the name; a File in a global can't
be lent across a call; `()` is never stored or passed; main prints only
the four kinds of error until P (P lifted that: §16).

## 16. Milestone P: printing any value, `assert`, `klc test`

The brief (OPEN_ITEMS.md §1 P, Graham 2026-11-23; his decisions are not to
be changed): `print`, `os.eprint` and `format` take any value: structs,
arrays, slices and `[dyn]`, tagged unions and enums (the C-like format
kept), `()`, views and boxes as what they point to, raw pointers as an
address, function values (or refused); strings quoted inside composites
with escapes, as they are at the top (**Decided**); recursion through box
and `[dyn]`; a printing function per type, generated only when used, so a
program that prints no composite keeps its IR; printing composites never
allocates (handlers); `format` returns an owner String (not in handlers);
no format strings or widths. `assert(c)`, `assert(c, msg)` (the
condition's source text), `assert_eq`/`assert_ne` printing both values;
on every target and in handlers. `expect`/`unwrap` print the error, and
`fn main() -> Result<(), E>` prints any E. `test fn name()` (**Decided**)
in any module, returning `()` or `Result<(), E>`, checked but not lowered
in normal builds; `klc test FILE.kl` builds a test program for the target
and runs each test in its own process (Linux) or emulator run (bare
metal), prints `ok`/`FAIL` per test and `N passed, M failed`, exits 0 only
if all pass; `--filter`, `--checked`, `-O`, `-- ARGS`; fails on a panic, a
non-zero exit, an `Err` or a timeout; no `main` needed; module tests named
`module.name`; the board's own klc. VS Code "Kl: Run tests" with the
Problems view (code lenses if cheap), version bump; the language server
(outline, hover and completion); grammars; library tests and a `cargo
test` step; tests on all three targets; the guide (a testing chapter,
chapters 1 and 5, the old workarounds), the reference, README, this
section, OPEN_ITEMS.

What was built:

- **P1, the language and klc** (0e994cd):
  - `H::Print(args, PrintTo)` (hir.rs) replaced `H::Print(args, bool)`:
    `Out` (`print`), `Err` (`os.eprint`), `Format` (`format`, type String)
    and `Panic(mask)` (type `!`: `panic at LOC: ` and the values on
    stderr, then status 101; bit k set prints value k as inside a value,
    quoted). The checker takes any value (check.rs `named_call`; the old
    `printable` error is gone) and marks `format` as heap use for the
    handler rules (`Facts`).
  - Lowering (src/lower/print.rs): integers, bools, strings and C-like
    enums at the top of `print`/`os.eprint` go to `kl_print_*` and
    `kl_eprint_*` as before; any other value is stored in memory and
    passed with a sink to `@kl.print.N(ptr %v, ptr %k[, ptr %loc])`,
    generated once per type (`PrintKind::Val`, keyed by the type without
    `const`), and sequences to `@kl.print.N(ptr %d, i64 %n, ptr %k[, ptr
    %loc])` (`Seq`). `Top` is a pointer chain ending in a str or String at
    the top of a `print`, which prints it unquoted. The sink is the
    runtime's `struct kl_sink { fd, String *s, loc }`: the constants
    `@kl.sink.1`/`@kl.sink.2` (emitted when used) write through `out`,
    which never allocates; `format` makes a String and a sink on the stack
    that appends to it (`dyn_reserve`, "out of memory" at the call).
    `kl_put_str`, `kl_put_quoted`, `kl_put_i64`, `kl_put_u64`,
    `kl_put_bool`, `kl_put_hex` (runtime/klrt.c) and their declarations
    appear only in programs that use them. A checked build checks every
    read through a pointer, slice, `[dyn]`, str or String in the printing
    functions (`kl.rt.check`, the stack pointer from `llvm.stacksave`).
  - `append` to a String takes any value: one the runtime's parts don't
    format is formatted into a temporary String (after every value was
    evaluated, as before), appended as bytes, and freed.
  - `assert`, `assert_eq`, `assert_ne` (src/check/assert.rs): desugared to
    `if c {} else { panic(...) }` and `{ let left$ = a; let right$ = b; if
    left$ == right$ {} else { PRINT-PANIC } }`, the comparison built as
    `==` builds it (`equality`: its errors are `==`'s). The condition's
    text comes from `Globals::texts` (driver.rs `front_end` copies the
    source files), white space made single spaces.
  - `unwrap`, `expect`, `unwrap_err` on a `Result` (check/option.rs): the
    other arm binds the other value (`failed$`) and is a `PrintTo::Panic`
    of the message, `: ` and the value (quoted), when that binding moves
    nothing it can't (the receiver movable, or the value owning nothing);
    otherwise the message alone, as before.
  - `fn main() -> Result<(), E>`: `MainErr` is `Errno` (an os.Error's
    message) or `Value` (any other E printed as `print` prints it; an
    owner freed after).
  - `test fn` (parser.rs `at_test_fn`: `test` before `fn` at item level,
    so `test` stays a name elsewhere; ast `FnDecl::test`): names.rs
    `test_signature` (no parameters, `()` or `Result<(), E>`, not `main`
    or `unsafe`; the parser refuses `pub test fn`), `FnSig::test`; check.rs
    refuses calling one or taking it as a value (`test_called`); the
    handler and `shared` rules (`contexts`) take `main` and every test as
    the main program's roots; `hir::Program::tests` lists them (a test
    returning a `Result` runs through `test$NAME`, whose `Err` arm panics
    with "the test returned Err(e)" at the test's name), with `library`
    for those in klc's built-in libraries.
  - Lowering: `lowered` keeps the tests out of every normal build; with
    `test` (driver `BuildOptions::test`, `CheckOptions::test`: no `main`
    needed), the C entry calls `kl_test_index()` and switches to the test
    with that index (library tests left out), `kl_test_none` otherwise.
    The runtime's `kl_test_index` reads `KLC_TEST` under Linux and a line
    of digits from the UART on bare metal.
  - `klc test` (src/testrun.rs): builds into a private temporary
    directory, then for each test (in declaration order, `--filter TEXT`,
    `--exact`) runs the program with `KLC_TEST=N` (Linux) or `klausscc -i
    ELF --emulate --uart-in` with `N\r` (bare metal), stdin empty, output
    captured, killed after `--timeout` seconds (10). A panic's location
    and message come from the last `panic at FILE:L:C: ` line (a checked
    build's leak report is moved to the output); otherwise the test's
    declaration and the exit status, signal or timeout.
- **P2, tests** (f3e3094): below.
- **P3** (4dc4736): the language server, `klc test --exact`, the grammars,
  VS Code 0.3.0.
- **P4** (7cb7fa6): tests/board-native.sh runs `klc test` on the board;
  the output pipes read through channels.
- **P5, docs** (3a4de42): the guide's new chapter 12 "Testing your code" (chapters
  12 to 18 renumbered 13 to 19, every reference updated), chapters 1 and 5
  (printing), 7, 9, 10, 11, 16, 18 (reference), 19; the guide's
  ```` ```kl test=NAME.kl ```` blocks (tests/guide/mod.rs; the suite's `//
  klc-test:`); README. **P6**: this section, OPEN_ITEMS.

Decisions the brief left open (decided by Claude, approved by Graham on 2026-11-24),
and why:

- **A type's name without its module** (`Point { ... }`, not `geo.Point
  { ... }`): the same text wherever the value is printed, as Rust's `{:?}`;
  the brief allowed either if consistent.
- **Tagged unions print as written in Kl** (`Shape.Circle(3)`,
  `Shape.Dot`, the brief's `Outcome.Reaction(250)`), `Option` and `Result`
  bare (`Some(3)`), and **C-like enums keep their name alone** (`Red`),
  also inside values (`Err(NotFound)`, the brief's form): today's top-level
  format printed `TooSoon`, not `Outcome.TooSoon`, and it can't change.
- **Pointers are transparent**: a view or box prints its target (`null`
  when null); at the top of a `print`, a pointer to a str or String prints
  the text as it is, as the str would. Raw pointers print `0x1f00`, raw
  slices `0x1f00 (len 3)`: reading through them isn't safe. **Function
  values print their type**, `<fn(i64) -> i64>` (or `null`): the name
  isn't known at run time, and refusing them would make every struct with
  a callback unprintable.
- **An empty struct is `Empty {}`** (its literal); escapes are `\"`, `\\`,
  `\n`, `\t`, `\r` and `\xNN` for other control bytes and DEL, which Kl's
  lexer reads back; bytes from 0x80 pass through (UTF-8 text).
- **`append` to a String takes any value too**, so that what `print`
  prints can always be built into a String; values the runtime's parts
  don't format go through a temporary String, freed at once.
- **`assert(c, msg)`'s message is a str or String**, printed alone (as
  Rust); `format` builds one. **`assert_eq`'s values print as inside a
  value** (strings quoted, `left: "a "`), so trailing white space shows.
- **How `assert_eq` holds its sides**: a place that reads again unchanged
  (or a literal) is used twice; another place whose type owns memory is
  held as `&place` (read through `*`), so nothing moves; anything else (a
  call's result, a view) goes into a hidden local. A temporary owner
  compared so leaks as it would with `==`.
- **`unwrap`/`expect` print the other value only when binding it moves
  nothing it can't**; an owning error reached through a view keeps the
  old message.
- **main's error**: any type now; an owner (box, `[dyn]`, String) is
  freed, a struct holding one isn't (`free` takes owners only), which a
  `--leak-check` build reports.
- **`klc test`'s target is the machine klc runs on** (x86_64-linux on the
  PC, the board's Linux on the board), not `build`'s default
  (klausscpu-linux), since it runs what it builds; `--target
  klausscpu-none` runs on klausscc; klausscpu-linux from the PC is a usage
  error naming the alternatives.
- **How a test is chosen**: one test program, the test's index from
  `KLC_TEST` (so the program's arguments are the test's own, `-- ARGS`)
  or, on bare metal, typed on the UART (klausscc `--uart-in`); the
  alternatives were an ELF per test (a link each) or the switches (which
  tests read).
- **Tests run one after another**, each with a wall-clock limit (default
  10 s, `--timeout`), the emulator's instruction limit set out of the
  way; a test's output is shown only when it fails.
- **The output** follows the suite's: `ok    NAME`, `FAIL  NAME (LOC:
  first line of the message)`, the message's other lines and `--- output`
  indented by six, `N passed, M failed`. A failure without a panic is at
  the test's name. `no tests: FILE has no test fn` exits 0.
- **Tests in klc's own libraries aren't run** by a program's `klc test`
  (they test klc); `klc test lib/NAME.kl` runs them, and they sit at the
  end of each library so no line (and no panic location in any program's
  IR) moves. lib/text, fmt, random and display have them.
- **`--exact`** (not in the brief): the code lens runs one test by name.
- **VS Code's board target runs the tests on the PC**, with a note: `klc
  test` can't run board programs from the PC, and copying a program and
  its modules over ssh is more than the brief asked.
- **The IR**: the seven programs that use `unwrap`, `expect` or
  `unwrap_err` on a `Result` changed (re-blessed after checking the diff:
  only those methods' `Err`/`Ok` arms); a program's test may add the type
  definition of an `Option`/`Result` only it uses (every instantiation's
  type is declared), so suite.rs `tests_not_lowered` compares the IR
  without those lines.

Invariants for a reviewer to attack:

1. The IR of a program that prints only integers, bools, strings and C-like
   enums (at the top of `print`/`os.eprint`), and uses no `format`,
   `assert*`, `test fn`, composite `append` or `unwrap`/`expect`/
   `unwrap_err` of a `Result`, is byte-identical (tests/ir.sums).
2. Printing to stdout or stderr never allocates: the printing functions
   call only `kl_put_*`, which with an fd sink call only `out` (as
   `kl_print_*` do); only `format` and `append` (heap uses for the handler
   rules) make a String sink.
3. The printing functions never read through a raw pointer or slice, check
   every view and box for null, and in a checked build check each read
   through a pointer, slice, `[dyn]`, str or String before it.
4. One printing function per (kind, type without `const`), generated only
   if referenced; recursion through box and `[dyn]` is a call, not
   unrolling.
5. `assert_eq` evaluates left then right exactly once, before comparing
   (a reread left is held when the right runs code), never moves an owner
   out of a place, and compares exactly as `==` does (`equality`'s
   `H::Binary` or `H::Equal`).
6. A `PrintTo::Panic` is `!`: borrow.rs ends the path after it, lowering
   ends it with `kl_panic_end` (noreturn) and `unreachable`; the head
   `panic at LOC: ` comes before any value.
7. A `test fn` is never lowered by a normal build (`lowered`), can't be
   called or named as a value, and its body is checked like any function's,
   including the handler rules (the tests are roots of the main program).
8. The test program's entry runs exactly the test `kl_test_index` names
   among the non-library tests, or exits with 2; `kl_test_passed` is
   called only after that test returned; `klc test` counts a test as
   passed only with that line, exit status 0, no panic and (with
   `--leak-check`/`--checked`) no leak, and exits 0 only if every test it
   ran passed and the filter matched one.
9. A `Result` test's wrapper matches on the test's own result type
   (variant 0 `Ok`, 1 `Err`) and panics at the test's name on `Err`.
10. Printing functions are told apart by `print_key`: two types share one
   only if they differ in `const` alone (never `raw` against a view or
   box, and function types exactly).

Tests: tests/run/print_values (every kind of value, all targets, checked,
leak-checked), print_format, print_eprint, print_handler, assert_pass,
assert_eq_fail, assert_ne_fail, assert_fail, assert_fail_msg,
unwrap_err_value, unwrap_err_ok_value, checked_print_freed,
main_result_struct (was fail/main_result_error_type); tests/fail/
print_errors, format_handler, test_fn_errors (and the old print errors
removed from six); tests/klctest with suite.rs `klc_test_cli` (passing,
failing in every way, a timeout, arguments, `--filter`, `--exact`,
`--checked`, `-O0 -g`, no tests, a compile error, the board's target from
the PC, bare metal), `library_tests` (`klc test` on lib/text, fmt, random,
display, plain and checked), `tests_not_lowered`; tests/lsp `testing`; the
guide's chapter 12 (`kl test=` blocks); editors/vscode-test (Run tests,
the lenses, one test run for real); tests/board-native.sh.

**Review (2026-11-23)**: an independent Opus agent attacked P. Fixed in P7
(a9af68a; and P8, docs), each with a regression test:
- **Blocker B1**: the printing functions were keyed by
  `Type::erase_const`, which makes `Raw` (and `Own`) `Mut`: a `[]raw T`
  and a `[]T`, or a `*raw T` and a `*T`/`box T`, shared one function, and
  whichever was printed first decided. Safe code could print a raw
  pointer's freed target, or read 100M elements through a raw slice's
  length. Now `print_key` maps only `Const` to `Mut`, keeps `Raw` apart,
  and keeps a function type exactly as written (so `fn(*raw i64)` and
  `fn(*const i64)` print their own text) (run/print_raw_keys, both orders,
  addresses from a C helper).
- **Major M1**: `assert_eq(counter, tick())` read `counter` again after
  `tick()` ran, and passed. A reread left side is now held when the right
  side runs code: a value that owns nothing in a hidden local, an owning
  place as `&place` (so a right side that changes it is a borrow error)
  (run/assert_eq_order, fail/assert_eq_held).
- **Major M2**: a test that called `os.exit(0)` before its assertions
  passed, and on bare metal any test that halted passed. **Decided by
  Claude (the coordinator), approved by Graham on 2026-11-24**: a test passes only if
  it reaches its end: after it returns, the entry calls the runtime's
  `kl_test_passed`, which writes `\x01klc test: passed` (stderr; the UART
  on bare metal); `klc test` requires it and hides it, and a test that
  ends without it fails with "the test exited before finishing (status
  N)" or "(the program halted)" (klctest/exits.kl, bmexit/). The runtime's
  panic head starts with `\x01` in the test program, so a test that prints
  "panic at ..." isn't taken for a panic (klctest/select.kl, its NIT n2).
- **Major M3**: `--leak-check` and `--checked` never failed a leaking
  test. **Decided by the coordinator, approved by Graham on 2026-11-24**: with either,
  a test whose leak report says something is outstanding (or a file open)
  fails, with that line as its message (klctest/checked.kl `leaks`).
- m1: `format` with `?` among its values leaked the partly built String:
  `format` (and a panic's values) now evaluates every value first, as
  `append` does (run/format_early_return).
- m2: `assert_eq` with a `!` side was dropped: its sides now run in order
  (run/assert_eq_never).
- m3: an `os.Error` printed as `Error { errno: 2 }`. **Decided by the
  coordinator, approved by Graham on 2026-11-24**: it prints as its message at the top
  of a `print`, in `format`, in `expect`/`unwrap` panics, in main's error
  and in a test's "returned Err(...)"; inside another value as
  `os.Error("No such file or directory")` (the runtime's `kl_put_errno`,
  hosted only) (run/print_os_error, klctest/exits.kl `opens`).
- m4: `klc test lib/random.kl` in klc's checkout failed on `use board;`'s
  ambiguity: a file next to the program's that is byte for byte klc's
  library of that name, when the program's file is itself one of klc's
  libraries, is the built-in library (modules.rs); `library_tests` also
  runs each library in place.
- m5: a test's background child outlived `klc test`, and a timed-out
  test's output was lost: each test runs in a process group of its own,
  killed when the test ends or times out; the pipes are read in chunks, so
  what came before a kill is kept (klctest/background.kl).
- m6, test gaps that mutants survived: checked reads in the sequence
  function (now checked before its `[`), the top-level pointer-to-String
  function and a string inside a value (run/checked_print_seq,
  checked_print_top_string, checked_print_nested_str); `assert_eq` of plain
  strs quoted (run/assert_eq_str); a test as a root of the handler rules
  (fail/test_roots); `unwrap` through a view with an owning error
  (run/unwrap_through_view); bare-metal selection by index
  (klctest/select.kl on both targets).
- NITs: `assert(c)` shows the condition exactly, without comments, a line
  break and its indentation as one space, string literals untouched
  (run/assert_text); a panic's values are evaluated before its head, so
  what an `expect` message's call prints comes first
  (run/expect_message_first); `kl_test_index` takes at most nine digits; a
  `--filter` that matches nothing exits with 1 ("no test matches"); `klc
  test` ends quietly when its output pipe closes (SIGPIPE's default).
- tests/ir.sums: the seven programs using `unwrap`/`expect`/`unwrap_err`
  on a `Result` changed again (a panic's values evaluated before its
  head); P's own programs were added.
- After the fixes: `cargo test` 3740/3740, debug and release;
  editors/vscode-test 81/81; target/kl-native.tar.gz rebuilt.

Known limitations (the guide's chapters 12 and 18): no format strings,
widths or bases in `print` (`fmt` has them); a function value prints its
type, not its name; printing a deep recursive value recurses as deep; no
set-up or tear-down, `should_panic`, parallel tests or test parameters; a
module's tests run only when the program uses it; `klc test` runs tests
on the machine it runs on or the emulator only; a temporary owner given
to `assert_eq` leaks as with `==`; a struct error holding owners isn't
freed by main.

## 17. Milestone Z: `klc fmt`

The brief (OPEN_ITEMS.md §1 Z, Graham 2026-11-23; his decisions are not to
be changed): gofmt's style, not rustfmt's. Fix indentation (4 spaces per
block level, continuation lines inside open brackets indented
consistently), spaces (around operators, after commas and colons, inside
braces as the guide writes them, around `->` and `=>`), blank lines (at
most one in a row, none at a block's start or end) and brace placement
(the opening brace on the same line); keep the author's line breaks (never
rewrap), a short one-line block on one line, and comments where they are;
remove trailing white space; end the file with one newline. Token-based:
the output re-lexed must have the input's tokens and comments, or klc fmt
refuses with an internal error; idempotent. `klc fmt FILE...` and `klc fmt
DIR` rewrite in place atomically; `--check`, `--stdin`, `--diff`. The
language server answers formatting (and range formatting), so VS Code's
Format Document and format on save work; the extension's version bumped.
One mechanical reformat of every .kl file and the guide's Kl fences, after
which `cargo test` checks the repository is formatted. Unit tests on
tricky input, a property test over the repository, a fuzzer. Docs; the
board's klc (`tests/board-native.sh`).

What was built:

- **Z1, the formatter** (850f78a): src/fmt.rs, with its tests in
  src/fmt_tests.rs.
  - `format(src, path)`: lex (lexer.rs, unchanged) and parse; any error
    and the file is refused (`Error::Syntax`, the rendered diagnostics).
    The parser now also returns each token's `Role` (parser.rs
    `parse_with_roles`; `parse` is that without the roles): `Unary` (a
    prefix `-`, `!`, `&`, `*`, also `-1` in a pattern or an enum value),
    `TypeStar` (`*T`), `TypeClose` (the `]` of `[]T`, `[dyn]T`, `[N]T`),
    `AngleOpen`/`AngleClose` (type arguments; a `>>`, `>=` or `>>=` the
    parser splits is marked on the whole token), `Postfix` (a call's `(`,
    an index's `[`), `Word` (`raw` after `*` or `[]`), `RegColon` and
    `Reg` (a register declaration's tokens). Spelling alone can't tell
    these apart; nothing else in the parser changed.
  - `Layout::new`: the pieces (tokens, and the comments found in the gaps
    between them with the lexer's rules), each with the line breaks before
    it and its input columns; lines; bracket partners; tight braces (a `{`
    after `.`: `use m.{a, b}`).
  - `join_braces`: a line starting with `{` joins the line before, unless
    that ends with a comment, `;`, `,`, `{`, `}`, `(` or `[`.
  - `indents`: each open bracket remembers a level (a `(` or `[` its
    line's; a `{` the line's of the nearest `block_word` (`if`, `else`,
    `while`, `for`, `loop`, `match`, `unsafe`, `defer`, `fn`, `struct`,
    `enum`, `impl`, `device`, `critical`, `every`, `interrupt`) going back
    in the same statement, else its own line's); a line inside it is one
    level deeper, a line starting with its partner at that level; directly
    in braces or at the top, a line continuing a statement (the last line
    with tokens didn't end with `;`, `,`, `{` or `}`, and this one doesn't
    start with `{`) one more.
  - `tok_space`: spaces between two tokens on a line (0 or 1, the rules in
    the guide's chapter 19), never 0 where the two would lex as something
    else (`joinable`: `> >`, `& &x`). `spaces`: where the input had two
    or more spaces before a line's last comment or a register declaration's
    token, the column it had, moved by the line's change of indentation,
    if that leaves two or more spaces.
  - `emit`: blank lines (at most one; none at the file's start, after a
    line whose last token opens a bracket, before a line starting with a
    closing one), indentation, pieces; tokens as written, comments as
    written but CR LF as LF.
  - `check`: the output lexed again must give the same `Elem`s (each
    token's kind and text, each comment's text) in order, else
    `Error::Internal`.
  - The command (`fmt::main`): files and directories (sorted; not hidden
    directories, directories with a CACHEDIR.TAG, or symbolic links),
    `--check`, `--diff` (a Myers line diff, `unified_diff`), `--stdin`;
    an unchanged file isn't written; a changed one is written to
    `.NAME.klc-fmt-PID.tmp` next to it, given its permissions and renamed
    over it.
- **Z2, the language server and VS Code** (b00fab5): lsp.rs `formatting`
  (`textDocument/formatting`, `rangeFormatting`; capabilities); the
  extension 0.4.0's formatting providers (language.js `format`).
- **Z3** (778830b): tests/suite.rs `fmt_cli`.
- **Z-reformat** (9ed2e22): every .kl file and the guide's Kl fences.
- **Z4** (a79373b): tests/suite.rs `fmt_repository`.
- **Z5** (9010846): the docs (the guide's chapters 1, 18 and 19, README,
  editors' READMEs, this section, OPEN_ITEMS) and tests/board-native.sh;
  target/kl-native.tar.gz rebuilt. **Z6**: the counts.

Decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**), and why:

- **Trailing comments keep their alignment**: a comment ending a line
  after two or more spaces keeps its column (moved with the line's change
  of indentation), when that leaves two or more spaces; otherwise it gets
  one space. About 350 of the 375 trailing comments in the repository
  were aligned (examples/, lib/board.kl's generated table, the guide), so one
  space only would have rewritten most of them. The rule is idempotent:
  two or more spaces come only from the input's alignment.
- **Register declarations** (in a `device`) are written `reg NAME : MODE
  TYPE @ OFFSET`, a space before the colon as gen-board and the guide
  write them (180 of 183 lines; the other 3 changed), and keep aligned
  columns by the same rule as comments (the guide's register tables).
- **Comments are kept byte for byte**, trailing white space included (only
  CR LF becomes LF): the suite's `// out:` lines end with spaces that are
  expected output. So "removes trailing white space" means outside
  comments and string literals; a string's bytes are its value, CR
  included.
- **Files with syntax errors are refused** (the errors shown, the file
  untouched, exit status 1), not partly formatted: the spacing depends on
  the parser's roles, which a broken parse doesn't give reliably. The
  language server then returns no edits (the diagnostics say why); an
  internal error is a warning message. Files that aren't UTF-8 are refused
  too.
- **Continuation lines are one level in** (gofmt), not aligned under an
  open bracket; a construct whose header runs over lines (`while a &&` /
  `b {`) has its body one level in from its first line, and its `}` there.
- **Blank lines**: none after a line whose last token opens any bracket
  and none before a line starting with any closing one (not only braces);
  blank lines between a call's arguments elsewhere are kept (at most one).
- **Spaces**: `{}` when empty, `{ x }` otherwise, `use m.{a, b}` tight (as
  every file wrote it); ranges tight (`0..n`, `a[1..n - 1]`, 282 of 285
  ranges); no space between a block and its index (`{ v }[0]`); a
  register's colon spaced; `fn(i64) -> i64` types tight at `fn(`.
- **What can't be canonical without changing tokens is kept**: `Option<
  Option<i64> >`'s two `>` stay apart (written together they would lex as
  `>>`), and `Option<i64>= None`'s `>=` stays one token.
- **Directories**: `.kl` files, recursively, sorted; hidden directories,
  directories with a `CACHEDIR.TAG` (Cargo's `target/`) and symbolic
  links are skipped; a file named on the command line is formatted
  whatever its name. **`--diff` writes nothing** (as gofmt's `-d`) and,
  like `--check`, exits with 1 when something would change; `--check` and
  `--diff` together are a usage error.
- **Range formatting**: the runs of changed lines (a Myers diff of the
  whole document's formatting) that touch the range's lines, if applying
  only those keeps the document's tokens (else no edits).
- **Columns** are measured with tabs to multiples of 4.
- **The guide**: `kl fragment` fences are not formatted or checked (they
  aren't whole programs); `kl fail` fences with syntax errors are left as
  they are, as are tests/fail's files with syntax errors (28).
- **The VS Code extension drops edits computed for an older version** of
  the document (it changed while the server worked). Format on save is
  VS Code's own setting (`"[kl]": {"editor.formatOnSave": true}`); the
  extension doesn't turn it on.
- **Vim**: the docs warn against `:%!klc fmt --stdin` (on a syntax error
  it writes nothing to stdout, and Vim would replace the buffer with that).

Invariants for a reviewer to attack:

1. `klc fmt` never writes a file, and the language server never returns
   edits, whose tokens (kind and text) or comments (CR LF as LF) differ
   from the input's, in order (`check`; range formatting `same_tokens`).
2. Only white space between tokens changes: the text of every token, and
   of every string literal in particular (multi-line ones included), is
   unchanged; a comment's only change is CR LF to LF.
3. Idempotence: `format(format(x)) == format(x)` for every x that formats.
4. A file that doesn't lex or parse is never changed (`klc fmt` and
   `--stdin` write nothing for it).
5. Line breaks between tokens are kept, except a `{` starting a line
   joined to the line before (never across a comment) and blank lines
   removed (only at most one kept, none at a block's start or end or the
   file's start or end).
6. `--check` and `--diff` never write; in place, an unchanged file isn't
   written, and a changed one is replaced by a rename (of a temporary file
   created exclusively and synced), keeping its permissions (and, for
   root, its owner), with no temporary file left; a symbolic link's
   target is the file written; a file with other hard links is rewritten
   in place; a read-only file is never written.
7. The parser's roles change nothing in compilation: `parse` builds the
   same tree; every program's IR is unchanged (tests/ir.sums).
8. A program's meaning doesn't change with formatting; what can is a
   panic's position (its column when spaces change before it on its line;
   its line when blank lines are removed or a `{` joins the line before)
   and the text a failed `assert(c)` prints (the condition as written:
   only a line break and the next line's indentation become one space,
   runs of spaces within a line are kept, so spaces the formatter adds
   or removes inside the condition show).

The reformat (Z-reformat): 10 files and one guide fence changed (`reg
ctl: RW` to `reg ctl : RW`, `{ }` to `{}`, continuation lines one level
in instead of under a parenthesis, two spaces between statements on a line
to one, blank lines before a function's closing brace or at a file's end).
Verified by the formatter's own token check; independently by comparing
each changed file with all white space removed and its string literals
and comments in order; by the IR of every program of tests/run, tests/hw
and examples on all three targets (621 builds) before and after, which is
byte-identical, so tests/ir.sums didn't change and no expectation needed
re-blessing (no panic location moved: the blank lines removed were after
the last statement of a function or at a file's end, and no line whose
columns changed holds a panic or an expected error position).

Tests: src/fmt_tests.rs: 24 unit tests (comments everywhere, generics and
shifts, comparisons against type arguments, unary and binary operators,
pointer and slice types, ranges, labels, chars and strings, struct
literals and blocks, match arms, multi-line calls and arrays, continuation
lines, devices, items, no attributes, CR LF, tabs and the ends of files,
blank lines, braces, aligned comments, syntax errors, the check, the diff),
`repository_formats_idempotently` (every .kl file and guide fence: the
tokens kept, formatting twice the same), `fuzz_mutations` (4000 mutants of
repository files by default: insertions, deletions, re-spacing,
re-indentation, joined lines; never a panic or an internal error, every
formatted result formatted again unchanged; run with 300 000 mutants and
five more seeds of 100 000 while building Z) and `fuzz_regressions`;
tests/suite.rs `fmt_cli` and `fmt_repository`; tests/lsp `formatting`;
editors/vscode-test (Format Document, Format Selection, a stale version,
`--check`); tests/board-native.sh (`klc fmt --check` of formatted and
unformatted files, a `--stdin` round trip, in place).

Known limitations (the guide's chapters 18 and 19): no wrapping or joining
of lines; the later lines of a multi-line comment aren't reindented; files
with syntax errors aren't formatted; `kl fragment` fences of the guide
aren't checked.

**Review (2026-11-24)**: an independent Opus agent attacked Z. It found
no blocker, no change of meaning, and no failure of idempotence or token
identity in about 75 000 fuzzed inputs; the IR matched. Fixed in Z7
onwards, each with a regression test (the coordinator's decisions,
**decided by Claude, approved by Graham on 2026-11-24**):
- **Major 1**: `klc fmt LINK` replaced a symbolic link by a regular file
  and left its target unformatted. The path is now made canonical and the
  temporary file written next to the real target, so the link stays a
  link (suite.rs `fmt_cli`, which also has links a directory walk must
  not follow).
- m2: **hard links**: a file with more than one link is rewritten in
  place (truncated, written, synced), so every link sees the result; that
  path isn't atomic (documented).
- m3: **a read-only file** is refused ("can't write FILE: it is
  read-only", exit status 1), as gofmt does; the temporary file gets the
  original's owner and group (`fchown`, before the rename; EPERM ignored,
  so root formatting someone else's file keeps it theirs).
- m4: **an unreadable directory** in a walk is reported and makes the exit
  status 1; m9: **a missing path** is reported and the other files are
  still done (status 1).
- m5: **formatting was quadratic in a line's length** (a 1 MB line took
  309 s): columns are now measured going forward through the input
  (`Columns`), so 870 KB in one line takes 0.2 s in release
  (fmt_tests.rs `long_lines_are_linear`: 200 KB in one line, with
  comments, under 10 s even in a debug build; about 0.2 s).
- m6: **the language server keeps a document's line endings**: for a CR
  LF document (its first line break says) the formatted text has CR LF
  (`format_with`; a comment's line breaks too, a string's bytes never),
  so a formatted CR LF document gets no edits and a range edit stays on
  its lines (tests/lsp). `klc fmt` on disk still writes LF.
- m7: `fmt_repository` checks klc fmt's exit status (0 or 1) and that its
  stderr has no "panicked" or "internal error"; a `kl fail` fence passes
  only when refused for "has syntax errors".
- m8: **a lone CR** (a CR not followed by LF, outside string and
  character literals) made the formatter join lines that some editors
  show apart. Such a file is refused ("a lone CR line ending ...; convert
  the file's line endings to LF or CR LF", at its line and column), by
  `klc fmt` and the language server (no edits).
- NIT 10: the docs (the guide's chapters 18 and 19, invariant 8) now say
  a panic's line can move too (blank lines removed, a `{` joined), and
  that `assert(c)`'s text keeps runs of spaces within a line.
- NIT 11: the temporary file is created exclusively (`create_new`, mode
  0600 until the original's permissions are set), so a symbolic link
  planted at its name isn't followed; synced before the rename; removed
  on an error (fmt_tests.rs
  `the_temporary_file_is_exclusive_and_removed_on_an_error`).
- NIT 12: **nesting too deep crashed klc** (100 000 nested parentheses
  overflowed the stack in `klc build`, `klc fmt` and `klc lsp`). The
  parser now refuses more than `MAX_NESTING` = 512 levels of
  expressions, blocks, types, prefix operators and `else if`s, once per
  file ("this is nested too deeply: more than 512 levels ..."). 512
  because the debug build survives 1000 levels of each through the
  checker and lowering (a 2000-arm `else if` chain overflowed it), and no
  real code comes near; an `else if` chain is a nesting in the tree, so
  chains of more than about 500 arms are now refused (they compiled
  before; `match` is the way). suite.rs `deep_nesting` (parentheses,
  blocks, prefix operators, types, pointers, `else if`, each with `klc
  build` and `klc fmt`; 500 levels still run), tests/lsp. Every program's
  IR is unchanged (tests/ir.sums).
- NIT 13: a path that isn't a regular file or a directory is refused (so
  `klc fmt /dev/zero` doesn't read forever); `--` ends the options; the
  dead `joined` flag is gone (a joined `{` has line breaks before it,
  which already keeps it out of the alignment rule).
- Test gaps the reviewer's mutants survived: the alignment guard's `+ 2`
  (`a  =  1; // c` keeps one space), the range's rule for an end at
  character 0, and range formatting's token check, now `fmt::range_hunks`
  with a unit test where applying only the selected hunks would change
  the tokens (with the hunks of a real formatting that can't happen; the
  check guards against the diff aligning equal lines across a change).
  tests/suite.rs's filter: the language server's job runs under `cargo
  test -- lsp` and unfiltered, like the other jobs that aren't one file
  (debug, ir.sums, klctest, klc fmt); its header now says so.
- After the fixes (Z7 5178b17, Z8 docs): `cargo test` 3743/3743 plus 31
  unit tests, debug and release; editors/vscode-test 85/85; tests/ir.sums
  unchanged; target/kl-native.tar.gz rebuilt.

## 18. Milestone L: rename, signature help and quick fixes

The brief (OPEN_ITEMS.md §1, Graham 2026-11-23: after Z, tooling by the
same route; this milestone first, then `klc doc`): the language server's
`textDocument/rename` and `prepareRename`, `signatureHelp` and
`codeAction` (quickfix), across the whole program; VS Code's F2, signature
help and light bulb; scripted tests, a property test of rename over the
repository's programs, fuzzing at every position; the docs.

What was built:

- **L1, fixes in the diagnostics** (91985bb): diag.rs `Fix` (a title and
  text edits, never rendered) and `Diag::fix`; `did_you_mean` and
  `suggest` (an optimal-string-alignment distance: at most 1 for names of
  3 or 4 characters, 2 up to 8, else 3, and only a difference of case for
  1 or 2; ties to the first of the sorted candidates). The checker
  attaches fixes where the edit is exact: `unsafe { }` around a call of an
  `extern fn` or `unsafe fn` (the call's span), `let` to `var` for a
  written local (the `let` word found before the name), `Option.`/`Result.`
  left out of a value or pattern, `shared` added to a global a handler
  shares (before its `var`) or removed from `shared let`, an unneeded
  `unsafe` block's word, `unsafe` before `extern`/`export`, `export` before
  `fn main`, `m.x` for a module's item written bare; and "did you mean"
  with its fix on unknown names (locals, the module's functions and
  globals, those brought in, built-ins, modules used), types, structs,
  enums (patterns), fields (access and literals), methods, a type's
  functions, variants, registers, and a module's items (`m.x` or `x` as
  the span holds). names.rs `Globals::text_before`, `text_after`,
  `word_before` and `names_seen`; check.rs `value_names`.
- **L2, the server** (f800885):
  - src/lsp_rename.rs. `target_at`: a label (from the syntax tree:
    `labels` walks every expression, a loop's label and each `break` and
    `continue` naming it), else `def_at`'s definition and the identifier
    under the cursor within the use's span; `self`, `Self` and a module's
    name refused there. `renamable`: built-ins, built-in variants,
    devices, registers and their fields, what klc's libraries declare,
    `extern fn`/`export fn`, `main`. `occurrences`: every recorded use and
    declaration of the definition, `def_span`, `impl T` (for a type), the
    `use m.{x}` entries (`ModInfo::imports`) of a module's item; in each
    span the last identifier equal to the old name (`m.x`: the `x`; a span
    holding `Self` has none and is left). `clash`: the explicit checks,
    each naming the other definition and where. `verify`: the program
    analysed again with the edits (module texts through the open
    documents), positions mapped through the edits (`Mapper`); no more
    errors (else the first new one is named), and the sets of (span,
    definition) of uses and declarations equal (else the first name whose
    meaning changes is named, with both meanings). The request: a fresh
    analysis of the document; for a module's item, the programs using the
    module's file (`programs_using`: open documents with `fn main` whose
    analysis loads it, and up to 400 `.kl` files with `fn main` and `use
    NAME` in its directory), each mapped to the same definition by its
    declaration (`same_def`), the edits united; syntax errors in any file
    of any of them refuse; then `verify` for each; the WorkspaceEdit's
    `changes` by URI (an open document's URI, else the canonical path's).
  - src/lsp_sig.rs. `call_at`: the innermost call's `(` open before the
    cursor in the tokens (`is_call`: after a name, not `fn NAME(`, or
    after `)` or `]`; an open `{` or `;` at that level first: none;
    grouping parentheses and arrays open on the way are an argument), the
    commas at its level, and the brackets its statement leaves open.
    The callee ends at the token before the `(` (not after `fn`): the
    smallest recorded use ending there (a function, built-in, variant,
    local or global of function type), else a built-in by name (`alloc`
    records none), else an expression of function type ending there. When
    the analysis has none (the item didn't parse), `probes`: the text up
    to the `(` with `)`, the closers and `;`, then the rest after the
    cursor's line; or then `}` for each open brace and the text from the
    next line starting an item. `func_sig`: `x.f(` on a value (the base
    isn't a type) shows the receiver as written but not as a parameter;
    `T.f(` shows it as `self: *T`. Variadic built-ins keep the last
    parameter active.
  - src/lsp_fix.rs. For each diagnostic (of the document's analysis and
    of its program's) shown on the document and meeting the range: its
    fixes, plus `use m;` (an unknown name before a `.`, or a type of a
    module not used, when `m` is one of klc's libraries or `m.kl` is next
    to the file; after the file's last `use`, else above its first item
    and its doc comment) and `pub` (a private item's declaration, at its
    line's first word when the words before its name are only `fn`,
    `struct`, `enum`, `let`, `var`, `shared`, `unsafe`, `extern`,
    `export`, `test`). A
    deletion of a word takes the blanks after it. A fix that would edit
    klc's library is dropped; duplicates (from two analyses) are one.
  - lsp.rs: capabilities (`renameProvider` with `prepareProvider`,
    `signatureHelpProvider` with `(` and `,`, `codeActionProvider` with
    `quickfix`); the four requests under `catch_unwind`, a refusal or a
    panic an error response (RequestFailed, -32803) with the message.
- **L3, tests/lsp** (6dc283a): `rename` (tests/lsp/rename: a module and
  two programs using it), `signature_help`, `quick_fixes`; the test reads
  answers with src/json.rs.
- **L4, VS Code 0.5.0** (07a4371): language.js registers a
  RenameProvider (prepareRename; the edits; klc's refusal thrown, so VS
  Code shows it; the edits dropped when the document changed meanwhile),
  a SignatureHelpProvider (`(`, `,`; retrigger `)`) and a
  CodeActionsProvider (QuickFix), and declares the client capabilities.
- **L5** (b538109): signature help in grouping parentheses and arrays of
  a call's arguments; the refusal of a device says whether it is the
  library's. **L5b** (9dd1fe4): `pub` before an `extern fn`; the rename
  sample includes tests/lsp/rename.
- **L6**: the docs (the guide's chapter 19, README, editors' READMEs,
  this section, OPEN_ITEMS).

Decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**), and why:

- **`extern fn` and `export fn` are refused**, not renamed with a
  warning: the name is the C symbol, so a rename that compiles would call
  another C function or break C's calls; the message says to rename it in
  C and here by hand.
- **Devices, registers and their fields are refused, the program's own
  `device` declarations too**: the brief asked to refuse lib/board.kl's;
  handlers (`interrupt Dev.source`) and `ack` name devices in places the
  checker doesn't record, and a device is the hardware's name.
- **A program with a syntax error is refused** (any file of it): an item
  that doesn't parse isn't checked, so its uses would be missed. Type
  errors don't refuse: the last check makes sure there is no new error and
  no changed meaning.
- **The clash rule is strict**: a local can't be renamed to a name that is
  already a local, parameter, function, global, type, built-in function,
  device or used module visible where it is declared or used, even when
  nothing would change meaning (`let b = 2; let a = 1; print(a)` with `a`
  to `b`); an item can't take a name a local has where the item is used
  unqualified (types included, though a local can't hide a type in a type
  position); a method can't take a field's or variant's name, nor a field
  or variant a function's of its type.
- **The last check is semantic**: the program is analysed again with the
  edits; a name that was unknown and would now resolve (a capture of an
  error) refuses too.
- **Where a module's item is renamed**: the program of the document, and
  every program that uses the module's file: the open documents with `fn
  main`, and the files with `fn main` in the module's directory that `use`
  it (at most 400 scanned). Programs elsewhere are not searched (a module
  is found next to the file that uses it, so they would be in that
  directory or open). Changed after the review (below, MAJOR 1): every
  program and module there that loads the file, directly or not.
- **Labels** take a new name with or without the quote; a label of a loop
  around or inside one of the same name refuses. Renaming to the same name
  gives an empty edit.
- **prepareRename** returns null off a name (VS Code then says the
  extension's "there is no name here to rename"), and an error with the
  reason on a name that can't be renamed.
- **"Did you mean" was added to the checker** (the brief: "when the checker
  suggests", and it didn't): a help line on the messages above. The
  distance limits keep one- and two-letter names (`z` for `d`) out.
- **The quick fixes chosen** (12 kinds, each tested applied): the table in
  the guide's chapter 19. Not done, as not mechanical or not precise:
  `&`/`.0` (no message says exactly what to write: a `let` would need a
  `var` too, and Kl has no tuples), `var self` for a method changing a
  read-only receiver (it would change its callers), `()` after a method
  named without a call (the arguments are unknown), the type arguments of
  `Option` (unknown), a test fn's `unsafe` (its body would then need
  `unsafe` blocks).
- **An unneeded `unsafe` block loses only its word**: `{ ... }` stays a
  block, so the code's meaning and scopes don't change.
- **Code actions come from the server's diagnostics**, not the client's
  `context.diagnostics` (the server knows the fixes; the client's list is
  only matched for VS Code's display). A problem in a module that isn't
  open is shown at the `use` line; its fix is offered there and edits the
  module's file.
- **Signature help**: a method called on a value shows its receiver as
  written in the label (`fn Point.shift(var self, d: i64)`) but not as a
  parameter; a variant's fields are unnamed, so its parameters are types;
  built-ins are generic (`T`).

Invariants for a reviewer to attack:

1. A rename changes only identifier tokens equal to the old name (and a
   label's name after its quote); never a string, character or comment.
2. A rename returned is never one that makes the program have more errors
   or changes what any name refers to (`verify`), in any program it was
   made for; the renamed program compiles to the same IR with the new
   name read as the old (src/lsp_tests.rs `rename_keeps_the_program`).
3. No edit (rename or quick fix) touches klc's libraries.
4. Every refusal is an error response with a message saying why; no
   request of milestone L ends the server (catch_unwind; the fuzzers).
5. Signature help needs no parse: it never fails on broken text, and is
   null outside a call's parentheses, in a string or comment, and on a
   declaration's parameters.
6. Each quick fix, applied, removes its diagnostic and adds none in the
   tested cases; a fix is offered only for a diagnostic whose range meets
   the request's.
7. Compilation is unchanged: fixes are never rendered; the "did you mean"
   lines are the only change in klc's output; every program's IR is
   unchanged (tests/ir.sums).
8. (After the review.) No identifier equal to the old or the new name is
   left, in any file of any program renamed in, outside the edits and the
   spans the checker recorded or syntax holds (`unchecked_names`); and
   every program or module of the module's directory that loads it is
   renamed in, or the rename is refused.

Tests: src/lsp_tests.rs (in process, with a server writing to memory):
`rename_keeps_the_program` (every renamable name of 20 programs, 644
names, renamed to a fresh name of the same length, so no column moves:
the edit applied, the program built to IR, equal to the old IR with the
fresh name read as the old; `KL_RENAME_ALL=1` takes every program of
tests/run, tests/hw and examples: 5202 names in 241 programs, all equal),
ten `quick_fix_*` tests (each fix found by its title, applied, the
program checked again: no diagnostics left), `fuzz_every_position`
(prepareRename, signatureHelp and codeAction at every character of every
file of tests/run, rename at every 4th identifier; in a debug build every
5th character and 16th identifier; `KL_FUZZ_STEP`: about 890 000
requests in a release build), `fuzz_broken_text` (600 rounds of a file
cut, or with characters deleted or inserted, the requests at the 160
characters around the change). tests/lsp `rename`, `signature_help`,
`quick_fixes`; editors/vscode-test (prepareRename, rename, a refusal,
signature help, a quick fix through the providers).

Known limitations (the guide's chapter 19): modules (files) aren't renamed;
devices and registers aren't; `///` comments that mention a renamed name
keep the old one; a module's item isn't renamed in programs outside the
module's directory that aren't open.

Counts after L6: `cargo test` 3743/3743 and 44 unit tests, debug and
release; editors/vscode-test 93/93; tests/ir.sums unchanged;
`KL_RENAME_ALL=1`: 5202 names in 241 programs renamed, each to the same
IR; the fuzzers: 892 425 requests at every position of the 213 files of
tests/run, and 1 302 930 in 5000 rounds of broken text
(`KL_FUZZ_BROKEN=5000`), with no panic or internal error;
target/kl-native.tar.gz rebuilt (the board's klc has the new server).

**Review (2026-11-24)**: an independent Opus agent attacked L. No
blocker; rename held in programs without errors. Fixed in L7 onwards, each
with a regression test; the coordinator's decisions are marked
(**decided by Claude, approved by Graham on 2026-11-24**):
- **MAJOR 1** (L9 a483282): a module's item wasn't renamed in a program
  that reaches the module through another module (`programs_using`'s
  textual `use NAME` prefilter skipped it, and the module was then checked
  alone). *Decided*: every file with `fn main` in the module's directory
  (and every open document) is analysed, kept when its program loads the
  module's file; a module there that uses it but that no program reaches
  is analysed as a module and renamed too; a file that mentions the module
  but can't be analysed (not UTF-8, klc failed on it) or doesn't parse
  refuses, named (lsp_tests `rename_reaches_every_user_of_a_module`).
- **MAJOR 2** (L9): uses in code the checker skipped because of an error
  (an `impl` of a misspelled type, a function defined twice, a `var` in a
  constant's value) weren't renamed. *Decided*: a textual safety net
  (`unchecked_names`): after the edits, every identifier equal to the old
  or the new name in each program's files must be an edit or inside a
  recorded span (any use or declaration, or syntax: `use` declarations,
  `impl T` headers, devices, handlers' headers, `wait ... within` units),
  else refused: "`gx` at main.kl:4:25 isn't checked because of an error
  at main.kl:3:6 (unknown type `Pointt`): ... fix that first". An
  unknown name (an error at exactly that name) is left to `verify`, which
  refuses capturing it (`rename_refuses_names_in_unchecked_code`,
  `rename_never_captures_an_unknown_name`).
- m3 (L9): the scan read an open document from the disk; it now reads
  every open document from its editor.
- m4 (L8): `unsafe { mk() }.show();` doesn't parse: the fix puts the
  wrapped call in parentheses when a postfix (`.`, `[`, `?`) follows, at
  a statement's start or not (`(unsafe { mk() }).show()`).
- m5 (L8): `shared` is offered only for a type that can be shared.
- m6 (L8): *decided* (of the two options): no `pub` fix for an item that
  shows a type of its module that isn't `pub`, rather than making those
  types `pub` in the same fix.
- m7 (L8): no `use m;` where `m` names a local, parameter, item or device
  of the file; inserted just after the last `use`'s `;`, or at the first
  token when a comment ends on the first item's line, never inside a
  comment.
- m8 (L7): "did you mean" filtered by kind and place: values where a value
  is needed (no built-in function, module, `extern` or `unsafe` fn),
  modules, types and devices also before `.`, only constants in a
  constant's value, functions and built-ins (and local function values)
  for an unknown function, methods visible from the calling module; of
  equally close names a swap of neighbours first (`i46`: `i64`).
- m9 (L7): "did you mean" was quadratic (3000 unknown names: 7.4 s). The
  items' names are made once per module and kind (`Globals::item_names`);
  candidates whose length or letters (a bag distance, a lower bound)
  differ by more than the limit are skipped; the distance is computed in a
  band with an early exit. 0.26 s (`did_you_mean_is_linear`, bound 20 s).
- m10 (L9): `verify` wasn't exercised. Tests: a capture of an unknown name
  refused (kills "verify returns Ok" and "the meaning check disabled"); a
  longer name on lines with several edits; r01 and r02; a two-letter
  typo with no suggestion (kills the short-name limit's mutant); the
  property test's `rename_to_other_names` (names three characters longer:
  the same IR but for numbers, and renaming back gives the original text;
  names other definitions have: refused or compiled and renamed back).
  `same_def`'s check of the definition's kind is an equivalent mutant: no
  two definitions of any program of tests/run, tests/fail, examples or
  lib share a declaration span (`declarations_are_unique`); the check
  stays as a guard. Renaming back may be refused by the strict clash rule
  where the program itself shadows (a parameter `t` and a local `t`), or
  for a kept word (`raw`); the test accepts those refusals only.
- m11 (L9): prepareRename and rename on a `use m.{x}` entry.
- m12 (L9, L10 be80d1b): *decided*: with the client's `documentChanges`,
  rename answers them with each open document's version; VS Code 0.5.1
  applies nothing if any open document the edit touches changed.
- NIT 13: rename in a document that isn't open says so (it panicked,
  caught). NIT 14: more than 400 `.kl` files in the module's directory
  refuses, with a message (it was a silent cap). NIT 15: programs are
  documents that parse with a `fn main` (`has_main`), not text containing
  it. NIT 16: every `impl T` header is recorded in the syntax tree
  (`ast::Module::impls`), an empty block's too, and renamed with `T`.
- Also: `let _` isn't renamable (the property test over every program
  found it).

After the review's fixes (L7–L11): `cargo test` 3743/3743 and 61 unit
tests, debug and release; editors/vscode-test 94/94; tests/ir.sums
unchanged; `KL_RENAME_ALL=1`: 5192 names in 241 programs renamed to the
same IR, 5207 to names three characters longer (the same IR but for
numbers, and back to the original text), and to names the program already
has 684 renamed (compiled, and back) and 4436 refused; the fuzzers as
before (892 425 requests at every position of tests/run; 154 384 on
broken text), no panic or internal error; target/kl-native.tar.gz
rebuilt.

## 19. Milestone G: `klc doc`

The brief (OPEN_ITEMS.md §4 and §1, Graham 2026-11-23: tooling after Z,
by the same route): `klc doc FILE.kl [-o DIR]` writes HTML reference pages
for a program and the modules it uses: the `pub` items (functions,
methods under their types, structs and fields, enums and variants,
constants, associated functions; `--private` for the rest), each with its
signature (coloured, its types linked), its `///` text as Markdown and a
link to its source line; a module's introduction from a comment at the top;
an index and a page per module, each with a sidebar and a search box
(plain JS); self-contained, in the guide's look, with the logo. `klc doc
--lib` documents klc's libraries and the built-ins (from a table in klc),
lib/board.kl as a register map. Doc tests (optional). Better doc comments
in the libraries, comments only (tests/ir.sums unchanged). The guide
publishes the library reference. Docs, tests (golden pages, a link
checker, Markdown's edge cases, robustness over every program), the
board's check.sh.

What was built:

- **G1** (479919a): src/doc.rs, src/doc_html.rs, src/markdown.rs,
  src/doc_builtins.rs, src/doc_tests.rs; `klc doc` and `klc test --doc` in
  src/main.rs; `BuildOptions::text` (driver.rs: a program's text not on the
  disk, for the examples); `testrun::run_limited` shared.
  - doc.rs `collect`: `modules::load` (lexer, parser, modules; no names or
    checker pass), then `build`: a `Page` per module (`--lib`: a program
    `use`-ing every library, its own page left out, the pages sorted), the
    link targets of every documented name (`targets`, keyed as
    modules.rs keys items, `TYPE::member` for fields, variants, methods and
    registers), then the items. Doc comments are read from the source
    text, as the language server's hover does: the `///` lines just above
    the line of an item's name (not `////`); a module's introduction is
    every `//!` line among the comments before its first item.
    Signatures are `Piece`s (text, colour class, link) made from the
    syntax tree, types shown as written (a name's span) and resolved with
    `Modules::key`; a long one (over 80 columns) gets a parameter to a
    line. Each anchor is unique on its page (a second definition, in a
    program with errors, gets `-2`).
  - `Set::resolve`: what a code span names: an item of the module (or one
    it brought in), `Type.member`, `module.item`, `module.Type.member`,
    else a built-in by its names in doc_builtins.rs.
  - markdown.rs: blocks (paragraphs, fenced and indented code, ATX
    headings, lists by indentation, quotes, rules) parsed into a tree, then
    inline (code spans by CommonMark's backtick-run rule, escapes, strong
    and emphasis with conservative flanking, links and autolinks to http,
    https and mailto only). Every byte of text goes through `escape`. Kl's
    colouring (`tokens`) is the guide page's JavaScript rules in Rust,
    total on any input (UTF-8 boundaries respected); `highlight_lines`
    closes and reopens a span at each line's end (source pages).
  - doc_html.rs: `site` (index.html, NAME.html, NAME.kl.html,
    builtins.html; a template filled in one pass, so text that looks like
    a placeholder stays text) and `fragment` (anchors `kldoc-PAGE-ID`,
    the doc style sheet only, no script). The search index (name, kind,
    module, link, summary) is a JS array in each page, its strings escaped
    for a `<script>` (`<`, `>`, `&`, U+2028/9).
  - `klc test --doc`: `doc_tests` collects the Kl examples of the pages
    asked for; `example_program` wraps one without `fn main`; each is built
    at -O0 for this machine with `BuildOptions::text`, as a file next to
    FILE.kl (so its `use` finds FILE's modules) or, for klc's own library
    files and `--lib`, in a temporary directory (so `use text;` is the
    built-in library, not an ambiguous file next to it), and run with
    `run_limited`.
- **G2** (07a0b89): the libraries' comments: each header became the
  module's `//!` introduction with a fenced, tested example (c, fmt, text,
  random; os's as `no_run`), display's eight `SEG_` constants got doc
  comments, os's file functions and random's `below` and `range` their
  errors and panics, text's split example became a real one. gen_board.rs
  writes board.kl's header as `//!` (the sections not generated as a
  list) and each device's line as `///`.
- **G3** (0fe2ba6): tests/doc/mod.rs and tests/doc/sample; the suite's
  `klc doc` jobs.
- **G4** (1e12603): tools/build-guide-html.py's appendix D.
- **G5** (a97862e): the docs (the guide's chapters 10 and 18, its README,
  README, this section, OPEN_ITEMS), tests/board-native.sh's `klc doc`
  checks. **G6**: the counts: `cargo test` 3758/3758 and 43 unit tests,
  debug and release; editors/vscode-test 85/85; target/kl-native.tar.gz
  rebuilt (not run on the board).

Decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**), and why:

- **`//!` for a module's introduction**, not "the first `///` block
  before any item": a `///` block just above the first item would be both,
  and Rust readers know `//!`. Only `//!` lines before the first item
  count; elsewhere they are ordinary comments.
- **Not type-checked**: klc doc needs the program to parse and its
  modules to be found (else the diagnostics and exit status 1), not to
  check, so a module being written can be documented, and type errors
  don't hide its pages. Signatures are shown as written.
- **The libraries a program uses are documented with it**, so every type
  in a signature links somewhere and the directory stands alone.
- **The output**: a flat directory (default `kldoc`, `-o DIR`); klc doc
  replaces only the files it writes and deletes nothing. Module NAME's
  page is NAME.html (NAME-module.html if NAME is `index` or `builtins`),
  its source NAME.kl.html. **Source links go to source pages** of the
  site (self-contained, coloured, a line anchor each), not to `file://`
  paths; the fragment links to `--source-url` (the guide: GitHub).
- **No fonts are fetched**: the pages use the guide's font stacks as local
  fonts (the guide's page loads Google Fonts; klc doc's pages fetch
  nothing). The logo is one data URL in the style sheet.
- **Markdown**: klc's own subset (no dependencies), safe first: no raw
  HTML, links only to http, https and mailto (a relative link is shown as
  text, since it would point outside the site); a code span naming an
  item links to it (rustdoc's intra-doc links, without new syntax).
- **An unlabelled fence is Kl** (rustdoc's rule): coloured and tested.
  `kl no_run` is built only, `kl fragment` (the guide's word) or `kl
  ignore` neither; `text` and other languages are shown as they are.
- **`klc test --doc` is separate from `klc test`**: each example is a
  program of its own, built by clang (about 13 s each on the board), and
  `klc test`'s output is part of existing tests and the board's check.sh.
  Like `klc test`, it runs the examples of FILE.kl and its own modules,
  not of klc's libraries (`--doc --lib` runs those). It builds for this
  machine at -O0 only. An example passes if it exits with 0 (and leaks
  nothing under `--leak-check`/`--checked`); its output isn't compared.
- **Examples without `fn main`** are its body; the `use` lines at their
  top stay outside, and a module's examples get `use MODULE;` if they
  don't say it. No hidden lines (rustdoc's `#`): an example shows all it
  needs.
- **The built-ins' table** is src/doc_builtins.rs (signatures in Kl's
  syntax, descriptions after the reference chapter). After L merged (G10),
  the language server takes its built-ins from it too (G11): a hover shows
  the signature as Kl and the whole description, completion and signature
  help the signature and the first paragraph; `unwrap`, `expect` and
  `unwrap_or` describe both `Option`'s and `Result`'s; `Some`, `None`,
  `Ok` and `Err` got entries of their own. tests/lsp's hover
  expectations for `Some` and the assertions follow the new text.
- **The library comments keep every line of code with a panic site where
  it was** (corrected after the review: display's eight `SEG_` constants
  moved within its first 47 lines, which changes only their debug
  information's lines in `-g` builds; no panic site moved): a
  panic's location (line and column) is in the IR (`.loc` constants) and
  in expected output, so comments were rewritten within their line counts
  (some header lines are now up to 100 columns; display's header lost the
  sentence on `use display.{text, dec}`, which chapter 10 has). Checked
  by listing every library location in the IR of tests/run, tests/hw and
  examples for x86_64 and bare metal before and after (identical), and by
  tests/ir.sums.
- **`--lib`'s pages aren't committed**: they are generated (by the guide's
  build too) and tested (`library_pages`, `library_links_resolve`).
- **"N items that aren't pub left out"** is said on a program's or
  module's page, not a library's.
- **The guide's section is in chapter 10** ("Documenting a module"), not
  19, which milestone L edits at the same time; appendix D is the
  library reference.

Invariants for a reviewer to attack:

1. No text from a doc comment, an item name, a path or a source file
   reaches a page as markup: everything is escaped (element text,
   attributes, the search index's JS strings), and links go only to http,
   https, mailto or the site's own anchors (no `javascript:`).
2. Every link of every page reaches a file of the site and an `id` in it;
   every `#` link of a fragment an `id` in the fragment; no `id` twice on
   a page.
3. The pages fetch nothing (no `<link>`, no external `src` or `url()`).
4. klc doc writes only DIR's own files (or the fragment's), and never
   panics, on input that parses or not (a syntax error or a missing module
   is reported, with exit status 1).
5. Library code is unchanged: only comments changed; the IR of every
   program is unchanged (tests/ir.sums), and every library panic location.
6. An example passes `klc test --doc` only if it built and its program
   exited with 0; a `no_run` one only if it built.
7. `BuildOptions::text` is None for every other command, so they read
   their file as before.

Tests: src/doc_tests.rs (12: HTML in doc comments is text, safe links,
code spans, emphasis and escapes, blocks, code blocks and their languages,
colouring on any input, summaries, examples as programs, every library
item documented, every library example checks, every library link
resolves); tests/doc/mod.rs (the sample's pages, the libraries' pages, klc
test --doc, klc doc on every program of tests/run, tests/hw, examples,
tests/fail, tests/klctest and the guide); tests/board-native.sh.

**Review (2026-11-24)**: an independent Opus agent attacked G. It found no
injection (every page escaped, the search index too), lib/board.kl's page
exact against the map (131 registers, no difference), and the IR
identical across 738 builds. Fixed in G7 onwards, each with a regression
test (the coordinator's decisions, **decided by Claude, approved by Graham
on 2026-11-24**):
- **Major M1**: a code span in a module's or library's docs could link to
  the program's items (a program's `pub let width` took fmt's fourteen
  `width`s). `Set::resolve` now gives a module other than the program its
  own items, those it brought in, and qualified names of itself and the
  modules it uses only; the `TYPE.member` fallback needs a qualified type;
  the program's docs and the built-ins page see everything, as before.
  Test: tests/doc `names` (fmt.html and two modules have no link to the
  program's page), doc_tests `library_names`.
- m1: **an example's items** (column 0: `use`, `fn`, `struct`, `enum`,
  `impl`, `device`, `extern fn`, and `let`/`var` after `pub` or `shared`)
  are hoisted out of the `fn main` made for it. The coordinator's rule
  named `let` and `var` too; a plain `let`/`var` at column 0 stays a
  statement, since nearly every example starts with one (the libraries'
  `var s: String = [];`). doc_tests `examples_with_items`.
- m2: `fn main` is found as tokens (the lexer), not in a comment or a
  string.
- m3: rustdoc's info strings: `no_run`, `ignore` or `fragment` as the
  first word means Kl with that flag, and words may be separated by commas
  (`kl,no_run`); `klc test --doc` warns about a fence it won't test that
  looks meant as Kl (`norun`, `should_panic`, `kl-…`, an unknown word
  after `kl`). doc_tests `info_strings`; tests/doc (the warning).
- m4: **nesting**: quotes, lists and inline spans deeper than
  `MAX_NESTING` = 64 are text (20 000 nested quotes overflowed the stack);
  the searches for closers (emphasis, code spans, `]`, `)`, `>`) remember
  what they found, so a line of openers without closers is linear (a 1 MB
  line of `*a` took over 60 s; now 0.02 s in release). doc_tests
  `deep_and_long_input`.
- m5: tests for the surviving mutants: `</script>` in a doc comment (one
  script per page), the source page's escaping (`COUNT < 4 && ...`),
  modules named `index` and `builtins` (their pages are
  `index-module.html` and `builtins-module.html`; the site's index and
  built-ins keep their names), a doc test's time limit and a leak under
  `--leak-check` are failures, an `ignore` fence isn't compiled. The
  non-pub method mutant (M20) was equivalent, the method's type's targets
  already holding only shown methods: the redundant check is gone and the
  test stays.
- m6: tools/build-guide-html.py stops with klc's stderr when klc doc
  fails, and stops if `cargo build --release` fails (no stale klc; no
  falling back to target/debug).
- NITs: a link's text holds no link (code spans and autolinks in it are
  text); a register's note is from its line's first `//` (a URL in it
  kept); a constant's value stops before a comment in it (`1 ...`), and a
  long string cut keeps its quote (`"hello, ..."`); `.trigger()`
  resolves; the built-ins without a name are in the search index under
  their syntax (`xs[i]`); the fragment's source links for a program are
  relative to its directory (never an absolute path or `..`); code spans
  in prose have less padding, so "(`use board;`)" reads without gaps.

- After the fixes (G7 9545708, G8 docs, G9 the counts): `cargo test`
  3759/3759 and 49 unit tests, debug and release; editors/vscode-test
  85/85; tests/ir.sums unchanged; target/kl-native.tar.gz rebuilt. The
  review's mutants M1, M5, M6b, M13, M15, M18 and M19, and two of the
  nits', are killed (each tried on a copy).
- After merging L (G10 b0c4d23) and sharing the built-ins' table (G11):
  `cargo test` 3759/3759 and 80 unit tests, debug and release;
  editors/vscode-test 94/94; tests/ir.sums unchanged;
  target/kl-native.tar.gz rebuilt (not run on the board). **G12**: these
  counts.

## 20. Milestone Q: quick wins

The brief (OPEN_ITEMS.md §1b, Graham 2026-11-24; his decisions are not to
be changed): tuples (`(A, B)`, `(a, b)`, `t.0`, `let (x, y) = f();`, tuple
patterns, functions returning them; a tuple holding an owner is an owner,
one holding a view a view, both refused; `==`, printing `(1, "a")`, not
across C, DWARF and lldb, the language server, the formatter); nested
patterns at any depth everywhere patterns go, with exhaustiveness and
unreachable arms by a proper algorithm, and bindings deep inside an owner
moving or borrowing as the explicit accesses would; `n as E` checked in
every build and `E.from_int(n) -> Option<E>`; `n as bool`; ranges with
`.step_by(k)` and `.rev()` in `for`, correct near the limits; labels on
blocks with `break` values and defers; `<` and friends on strings (and
integer slices and arrays); several `every` handlers under Linux (and on
bare metal); the VS Code extension using the newer of the release and
debug klc (Graham's decision); the debugging chapter's note on reading
device registers. Rust's spelling wherever there is one.

What was built:

- **Q1** (cc50550): the VS Code extension 0.5.3 (an agent's work, checked
  and committed here). util.js `klcChoice(setting)` gives `{path, watch}`:
  with the default `kl.klcPath`, no klc on PATH and kl-install.json naming
  `<checkout>/target/{release,debug}/klc`, the executable one of the two
  with the newer mtime (a tie: release), both watched; otherwise today's
  one file. `klcPath` is its path, so tasks and debugging agree with the
  language server. language.js `watchKlc` polls the list with the old
  debounce; `restart` chooses again, so a switch between the builds
  swaps the binary. Tests: harness unit tests (the choice, fake file
  system) and end to end (a debug-only build restarts onto debug, a newer
  release back).
- **Q2** (f7e6223), the language:
  - Tuples (types.rs `Structs`, `is_tuple`; names.rs `tuple`;
    check/tuples.rs): `TypeExprKind::Tuple`, `ExprKind::Tuple`, `t.0`
    (the parser takes a number after `.`). A tuple type is an anonymous
    struct interned in the struct table, `StructDef::tuple`, its fields
    named `0`, `1`... and its name as messages show it, `(i64, str)` or
    `(i64,)`. The struct table became `Structs`, a segmented table like
    `Enums` (the segmented vector is now `Seg<T>`, shared), since bodies
    intern tuples through `&Globals`. `view_targets` and `view_writes`
    see through tuples; `Globals::tuple` refuses an owner with a view
    (`mixed`, deferred until the layouts are known as for `Result`).
    Lowering: `%"tuple.(i64, str)"`; printing `(1, "a")`, `(1,)`
    (lower/print.rs); DWARF members `_0`, `_1`; kl_lldb.py's
    `tuple_summary`; cabi.rs refuses them.
  - Nested patterns (ast `PatKind` with sub-patterns, `Tuple`, `Struct`,
    `Str`, `Unit`; hir `Pat::Variant(vi, Vec<Pat>)`, `Struct`, `Str`;
    check.rs `sub_pattern`, `struct_pattern`, `variant_pattern`): any
    depth; `match` on structs, tuples and strings too. Exhaustiveness and
    unreachable arms: check/coverage.rs (below). `let PATTERN = e;` and
    let-else share check/option.rs `let_else` (`els` is optional; without
    it the pattern must match every value, `irrefutable_let`); `for
    PATTERN in` (check/ranges.rs `for_pattern_body`: the element in a
    hidden `for$` and a `let` of the pattern before the body). The
    borrow graph's `bind` and `binds_at` walk the pattern with the place's
    projections (`Field(k)`, `Payload(vi, k)`); own.rs `str_binds` keeps a
    str bound through a tuple or `Option`/`Result` non-static. Lowering:
    a match whose patterns are all flat (names and `_` under a variant)
    keeps the old chain of compares; otherwise `match_nested`, an arm at a
    time, each alternative a chain of tests and branches (`pat_branch`),
    the bindings by `bind_parts`.
  - check/convert.rs: `n as bool` is `n != 0`; `n as E` and
    `E.from_int(n)` are a `match` on the integer with an arm per variant
    value its type can hold, the other arm a panic (`PrintTo::Panic` of
    the value and ` is no variant of E (`as E`)`) or `None`.
  - check/ranges.rs: `ForIter::Range` carries `RangeOp`s (the parser
    takes `(lo..hi)` with `.rev()` / `.step_by(k)` apart, `range_chain`);
    with any, the loop is a `loop` over (first value, stride, count) in
    u64 (the module's comment has the shape).
  - Labelled blocks (`ExprKind::LabeledBlock`; check/tuples.rs
    `labeled_block`): a `loop` (`LoopCtx::kind` "block") whose body ends
    in `break` with the block's value.
  - Orderings (`H::Order`; check.rs `order_seqs`; lower.rs `order`,
    `ord_helper` `@kl.ord.N`).
- **Q3** (1e10741): several `every` handlers (below).
- **Q4** (edf0bcd): nested `|` alternatives (`PatKind::Or`, `Pat::Or`), the
  tests and the fixes they found.
- **Q5** (b3916bd): the docs (the guide's chapters 2, 3, 5, 6, 7, 9, 13,
  16, 18 and 19, README, this section, OPEN_ITEMS), `klc doc`'s tuple
  signature test and a private type inside a tuple in a pub signature,
  with the counts. **Q6**: the commit hashes.

Decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**), and why:

- **`(a,)` is allowed**, as in Rust: a one-element tuple, type `(T,)`,
  pattern `(p,)`, printed `(7,)`; `(a)` is only parentheses. Refusing it
  would leave the comma-less form ambiguous with grouping anyway.
- **Tuples are anonymous structs in the struct table**, not a new `Type`
  variant: layout, field access, moves and partial moves (`Proj::Field`),
  `==`, `clone`, debug information and the language server's member
  completion work unchanged, as O's instantiations do in the enum table.
  The program's structs keep their ids (tuples come after), so the IR of
  every earlier program is unchanged.
- **A tuple can't hold `()`** (as a field can't); `((), 1)` is an error.
- **A tuple holding a view is a view** (the brief), and like an `Option` of
  one: never stored, a str out of it never static (even a literal's), and
  a function with no view parameter can't return one holding a str. `&` of
  such a tuple, or of a view inside one, is refused (a pointer could
  store another view behind the checker's back); `&t.1` of an integer
  inside one is fine. Assigning a view to an element (`t.0 = s`) adds the
  new value's loans to the tuple's and keeps the old ones until the whole
  tuple is assigned (conservative).
- **Only the outermost `*`/`[]` converts to `const`**: `(*T, i64)` isn't a
  `(*const T, i64)`, as `Option<*T>` isn't an `Option<*const T>`.
- **The DWARF members are `_0`, `_1`**, as a variant's values already
  were, so `frame variable t._1` works (`t.0` doesn't parse in lldb).
- **Patterns added**: struct patterns (`P { a, b: p, .. }`), tuple
  patterns, string literal patterns (a str or String by content, as `==`
  compares), `()` and `|` alternatives inside (binding no names, as at the
  top). Not added: range patterns (Kl has none; the brief asked for them
  only if it had), `x @ p`, and `..` in tuple or variant patterns (only in
  struct patterns, where it is common).
- **Exhaustiveness by usefulness** (Maranget 2007, check/coverage.rs):
  bools, enums, structs, tuples and `()` have a finite list of
  constructors; **integers and strings are infinite domains**: their
  literals never cover the type, so only `_` or a name does, even for a
  `u8` with all 256 values listed (as before Q, and simpler than
  splitting integer ranges, which Kl's patterns can't write). Pointers
  and other types are matched only by `_` or a name. The missing message
  keeps the old texts for flat cases (`missing variants ...`, `` `false`
  not covered ``, `add a `_` arm`) and otherwise shows one witness per
  constructor at the top (`` `(false, Some(_))` not covered ``, at most
  three listed); the unreachable-arm reasons likewise.
- **`let PATTERN = e;` without `else`** must be irrefutable (checked by
  usefulness, with a value it misses in the message); `let _ = e;` stays a
  plain `let` of a local named `_`, as before, so no IR changes.
- **Bindings deep inside** follow `match`'s existing rule at every depth:
  out of a place the function owns, an owner binding moves its part (a
  partial move); through a view, an index or a global, it is a view of it
  (`str` for a String, `*T` for a box, a pointer to an aggregate holding
  owners). Only binding a *whole* owning value through a view stays an
  error (at the top). "As the explicit field accesses would" holds for
  moves; through a view an explicit `(*p).0` of an owner would be an
  error, where the pattern binds a view — the rule chapter 6 already had
  for variant values.
- **A nested `match` on zeroed memory** whose inner tag is no variant's
  panics ("no arm of the match matches the value"), never reaches
  `unreachable` (the flat lowering's tag panic covers only the top).
- **`as E` panics in every build** (the brief), with `N is no variant of E
  (`as E`)` at the cast. **The non-panicking form is `E.from_int(n)`** —
  Rust has no standard name (`TryFrom`), and `from_int` says what it takes;
  it is built in for every C-like enum, takes any integer type, and a
  method of that name on a C-like enum is an error (one meaning), as is
  `from_int` on a tagged enum and `n as Tagged`.
- **Ranges**: adapters only in `for` (Kl has no range values: `let r =
  (0..10);` is an error naming the form that works); any chain of `rev`
  and `step_by`, with Rust's meaning (`(0..10).step_by(3).rev()` is 9 6 3
  0); the step may be any integer type, and a step `<= 0` panics when the
  loop starts (Rust's `usize` can't be negative; Kl's types can). The
  loop never computes a value past the range's ends (count-based), so
  `(250..=255).step_by(2)` on a u8 stops at 254 and `(m..=127)` near i8's
  limits works. A plain `(a..b)` with no adapter is the old `ForRange`.
- **Labelled blocks**: an unlabelled `break` or `continue` inside goes to
  the enclosing loop (Rust's rule); `continue 'block` is an error; the
  block's value is its tail's or a `break`'s, typed as `loop`'s are (a
  literal retyped from a later value).
- **Orderings**: lexicographic, the first differing element deciding, then
  the length; bytes unsigned (memcmp, as Rust and C); other element types
  by their signedness; slices, arrays and `[dyn]` of one integer type with
  each other (arrays of one length), str with String. No order on structs,
  tuples, enums or bools (Rust derives them; Kl has no `derive`).
- **Several `every`**: one timer at the gcd of the periods, a generated
  dispatcher (`every_dispatcher`) counting each handler's ticks and
  running the due ones in declaration order, from the one signal handler
  or interrupt, so none interrupts another and the runtime is unchanged
  (the alternative, a POSIX timer per handler, would need nesting rules
  between signals and changes to the runtime and bare metal). Each period
  is counted in ticks, so a late or lost tick delays all alike. Messages
  name each of several by its period; each body's symbol is
  `kl_every_body.K` (`kl_irq_body_0.K`). Bare metal had the same
  one-per-program rule; it gets the same dispatcher. (Milestone Q2
  replaced the gcd tick under Linux by a one-shot timer for the next due
  handler, dispatched by the runtime: §24, Q2-10.)
- **The extension**: a tie of mtimes goes to release; a newer binary that
  is deleted causes no restart (its old stamp is kept) until something
  else changes.

Invariants for a reviewer to attack:

1. The IR of every program not using Q's features is byte-identical
   (tests/ir.sums: only new programs were added): flat patterns on an
   integer, bool or enum keep the old lowering, one `every` keeps its
   code, the program's structs keep their ids and names. (Since the
   review, programs using `os` changed: `sleep_ms`, below.)
2. `owns(tuple)` iff an element owns; `view_like(tuple)` iff an element is
   view-like; never both (`Globals::tuple`, also for tuples written before
   the layouts are known).
3. Every view-like tuple value the borrow graph sees has a variable with
   the loans of the views it holds: a literal (`StructLit` with `is_view`:
   a `Copy` of its elements' variables), an element read from one
   (`tuple_root`: a copy of the root's variable, also for a temporary
   root), a `match` binding (`sv`), a call's result (the one-input rule,
   `view_sources` sees through tuples), an element assignment (the union).
4. A view-like tuple is never stored (`no_view_in`), never pointed to, nor
   a view inside one (`in_view_tuple`); so no write can replace one
   behind the checker's back.
5. own.rs: a str reached through a tuple or a generic enum, by `t.0` or a
   pattern, is never static; a tuple literal or element assignment isn't
   a store.
6. A binding's projections in the borrow graph (`binds_at`) are exactly
   the lowering's path to it (`bind_parts`): `Field(k)` of a struct or
   tuple, `Payload(vi, k)` of a variant; a by-address binding is a
   pointer local for a non-pointer part.
7. A nested pattern reads a part only after what holds it matched (one
   branch per test), so no inactive variant's payload is read; a string
   pattern reads a String's bytes, and the graph's read of the place is
   then deep.
8. Coverage: arms with a guard never cover; a pattern that failed to check
   became `_`, and coverage isn't reported on top of its error;
   alternatives expand into rows only where they head one, a sub-problem
   already tried isn't tried again, and a check past `COVERAGE_LIMIT`
   steps is an error, never a guess.
9. A stepped range computes the next value only when another remains; `m
   * s` (in `rev`) is at most the range's width, and a stride that wraps
   leaves the count at 0.
10. A labelled block is a `loop` whose body ends in `break 0`; no
    unlabelled `break`/`continue` targets it (`loop_target`), so the
    lowering's break depths count it as the loop it is.
11. `@kl.ord.N` reads min(na, nb) elements of each (checked builds check
    both ranges first), memcmp only for u8 and a non-zero length.
12. The dispatcher exists only with two or more `every`; source 0's
    trampoline, vector and `@llvm.used` entry are emitted once.

Tests: tests/run/tuples, tuple_owners, nested_patterns, nested_owners,
as_enum, as_enum_panic, ranges_step, step_by_zero, labeled_blocks,
string_order, every_several (every target, checked, leak-checked where
they allocate); tests/fail/tuple_errors, tuple_ownership, tuple_views,
tuple_static, tuple_loans, pattern_errors, exhaustiveness, quick_errors,
from_int_clash, nested_guard, every_errors (several now fine),
modules_private_type (a private type inside a tuple); tests/debug
`lldb_tuple`; tests/lsp `quick`; tests/doc (a tuple in a signature);
src/fmt_tests.rs `quick_syntax`; the guide's new examples; the extension's
harness. Old fail tests whose errors became programs were changed to
errors that remain.

Known limitations (the guide's chapter 18): no range patterns, `@`
bindings or `..` outside struct patterns; integers and strings need a
catch-all; tuples not across C, no `()` in one, a view-holding tuple not
stored and its str never static; ranges only in `for`, only `rev` and
`step_by`; no order on structs, tuples or enums.

**The review's fixes** (2026-11-24; two independent reviews, the
language's and the dispatcher's, ~/.cache/kl-quick-review; each finding
checked before fixing):

- **MAJOR, e947ffd**: klc panicked ("aggregate used as a scalar") on a
  `match` on a struct, tuple, str or String whose arms were all `_` or a
  name (guarded or not): `match_expr` took the flat chain, which reads a
  scalar tag. The flat chain is now only for integer, bool and enum
  scrutinees. tests/run/match_catchall (seven scrutinee kinds × statement,
  expression, `match *p`, a temporary); the review's 200-program sweep
  (shapes.py) has no crash.
- **ff7e91f**: coverage of `(E.A | E.B | E.C | E.D, ...)` over 16 columns
  ran for minutes (4^16 constructors tried). `useful` and `missing` try
  each different sub-problem once (constructors or alternatives that leave
  the same rows), so that is linear; an empty matrix answers at once. As
  coverage is NP-complete in general (a match can encode satisfiability),
  a check past `COVERAGE_LIMIT` (10^6 steps, about a second) is the error
  "this match is too complex to check" (rustc has a pattern complexity
  limit too); a let-else pattern too complex is taken as refutable.
  tests/run/match_wide_alternatives, tests/fail/match_too_complex. The
  review's oracle (tools/patgen.py there) reports panics and klc giving
  up now (it dropped them): 4000 programs, no disagreement.
- **bc187b9** (nit): a redundant alternative inside a pattern
  (`Some(true | true)`) is reported as a top-level one is, in rustc's
  order (a later alternative never makes an earlier one unreachable;
  `(a | b) | c` in parentheses too). tests/fail/nested_alternatives.
- **5f2a93c**: tests for three mutants that survived: `from_int`/`as E`
  with a variant value outside the integer's type (as_enum_range), the
  nested zeroed-tag panic (match_zeroed_inner), a guarded nested arm as
  the only cover (tests/fail/guard_cover); each fails with its mutant.
- **8d6da81** (dispatcher): `os.sleep_ms` ran 5% long under a 1 ms tick
  (each EINTR restarted a relative sleep): it now loops on
  `clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME)` to a deadline (3003
  ms for 3003, was 3165). Every program using `os` compiles all of it, so
  the IR of the 20 such programs in tests/run changed (their 40 lines of
  tests/ir.sums; nothing else). Bare metal has no `sleep_ms`.
- **6f5bab5** (dispatcher): with -g, the dispatcher of several `every`
  has an artificial subprogram and each call its handler's location, so
  a breakpoint in a handler is hit at -O1 and up (the bodies are inlined
  there). The IR without -g, and one `every`'s with it, are unchanged.
  tests/debug `lldb_every`.
- **c04392b** (dispatcher): the guide says what a short tick costs under
  Linux (a signal per tick, an estimated 15–30 µs on the board, 1.5–3% of
  the CPU at 1 ms) and that ticks beyond a late one are lost on bare metal
  too; klc warns under Linux when the tick is a quarter or less of the
  shortest period. tests/run/every_fast_tick.
- **50b2438**: the language server renames a field or a binding written
  as a shorthand struct pattern `P { a }` by writing it out, `P { aa: a }`
  or `P { a: q }`, as rust-analyzer does (it refused). tests/lsp
  `shorthand_rename`.
- Nits: 4505c32 (the stale note on `every` in a module; chapter 18's
  orderings), 7b8433f (`t.0x1`, `t.01`, `t.1_0` refused as tuple indices:
  tests/fail/tuple_index_syntax), 91c853a (the let-else note for a
  pattern that can't fail). `E.A as E` stays refused.

Status: built on branch `quick` (Q1–Q6), reviewed, and the review's
findings fixed (above). `cargo test` 4017/4017 and 81 unit tests, debug
and release (3960 before the fixes, 3759 and 80 before Q);
editors/vscode-test 108/108 (94 before Q: 47 + 13 unit, 48 end to end);
tests/ir.sums: every recorded hash unchanged but the 40 lines of the 20
programs using `os` (sleep_ms), the new programs added;
target/kl-native.tar.gz rebuilt from the clean tree (with Q's programs
and match_catchall, as_enum_range and every_fast_tick in its check.sh).
Merged 081a9fa (2026-11-24). Board: Linux 448/448 normal and checked,
the board's klc 65/65, /usr/bin/klc updated.

## 21. Milestone H: hardware

The brief (OPEN_ITEMS.md §1b, Graham 2026-11-24): memory layout (`size_of`
and `align_of` of any type as compile-time constants; packed and aligned
structs, Rust-style, with views of misaligned packed fields refused unless
the CPU makes them safe; placing a global in a linker section, aligned, and
at a fixed address only if it fits cleanly; C's layout for structs that
cross to C, and DWARF right for packed ones); atomics on `shared` integers
and through raw pointers (load, store, swap, compare-exchange,
fetch_add/sub/and/or/xor), LR/SC or whatever klausscpu-llvm lowers to,
tested with handlers on bare metal and under Linux; intrinsics (system
registers by name, cache operations, LR/SC if atomics don't cover them,
`wait`/barriers, the cycle counter) in a module named after the ISA,
privilege checked at compile time; **intrinsics only, no inline assembly in
the language** (Graham, 2026-11-24); and a mock with device behaviour.
Rust's spelling wherever there is one.

What was built:

- **H1, memory layout** (add8d28):
  - `size_of(T)`, `align_of(T)`, `offset_of(T, field)` (ast::LayoutOp,
    parsed like `alloc(T)`: the first argument is a type; check.rs
    `layout`): the integer klc's layout gives, typed as a literal is (the
    context's integer type, else i64), so usable in constants and array
    lengths, but not in a struct's or enum's own field types (`length_ok`:
    those lengths are worked out before the layouts).
  - Attributes in Rust's syntax: a `#` token, ast::Attr (`#[name]`,
    `#[name(args)]`, `#[name = "text"]`), checked in src/attrs.rs:
    `#[repr(C)]` (a no-op: every Kl struct has C's layout), `#[repr(packed)]`,
    `#[repr(align(N))]` (N a power of two to 65536) on a struct;
    `#[align(N)]` and `#[link_section = ".x"]` on a top-level variable
    (`#[unsafe(link_section = ".x")]` since the review);
    `#[intrinsic]` on a function of klc's own libraries (FnAbi::Intrinsic).
    Attributes elsewhere, unknown ones (with "did you mean"), repeats,
    `packed` with `align`, and `packed(N)` are errors.
  - Layout (types.rs `struct_layout`, `field_offsets`, `record_offsets`):
    packed = fields back to back, alignment 1; `align(N)` raises the
    alignment and rounds the size. How the IR writes it (types.rs
    `LlLayouts`): a natural struct as before; a packed one as an LLVM packed
    struct; one LLVM can't express (an aligned struct, or one holding a
    type whose LLVM alignment isn't klc's) "explicit": a packed LLVM struct
    with every padding byte written as `[k x i8]`, its fields at klc's
    offsets, and a map from field to LLVM element; a tagged union holding
    one is `<{ tag, [pad x i8], [payload x i8], [tail x i8] }>` (payload
    element 2), its variants' payloads explicit likewise. Every struct and
    payload GEP in lower.rs and lower/print.rs takes the mapped index
    (`field_ptr`, `field_idx_of`, `payload_idx`, `payload_field_idx`);
    constants are written with their padding; an alloca or global of a
    type LLVM would under-align gets `align N` (`align_suffix`), a global
    also its `#[align(N)]` and `, section "..."`.
  - Misaligned fields (a field of a packed struct whose type is more than
    1-aligned, and its parts): FnLower remembers such addresses (`under`)
    and their loads and stores say `align 1`, so klausscpu-llvm splits them
    into byte accesses (it already honours `align`, and its one tolerant
    access, the unsigned mode-00 32-bit load); an aggregate read from one is
    copied to an aligned temporary first, except as the base of a further
    field or element access (`keep_addr`); the generated `==` and printing
    functions copy a packed struct's fields to aligned temporaries.
    Pointers and slices to such a place, and method calls through one,
    are refused (check.rs `misaligned`), as Rust's E0793: KlaussCPU's
    16/32-bit stores and LR/SC trap on a misaligned address (§8.3), so it
    isn't safe on every target.
  - A packed struct holds plain data only (`packed_fields`); `alloc`, `box
    []` and `[dyn]` refuse types aligned beyond 8 (`heap_align`); packed
    and aligned structs cross to C only through pointers (cabi.rs).
  - Addresses: `p as u64` from a view or raw pointer, `a as *raw T` from a
    u64 (also in a constant: `inttoptr`).
  - DWARF: a packed struct's members at their packed offsets (lldb shows
    them right; checked).
- **H2, atomics** (5b32898): `x.load()`, `store(v)`, `swap(v)`,
  `compare_exchange(current, new) -> Result<T, T>`,
  `fetch_add/sub/and/or/xor/max/min(v)` on a `shared` integer (or an
  element of a shared array) or through a pointer to an integer (`*T`;
  `*raw T` in `unsafe`; only `load` through `*const T`). hir::Atomic holds
  the pointer (`&G` for a shared variable) and the values; the borrow
  graph reads or writes through it as `take` does; `wait until x.load() >
  3` still sleeps (`interrupt_only`). Lowered to LLVM's `load atomic` /
  `store atomic` / `atomicrmw` / `cmpxchg`, seq_cst and volatile, on every
  target; pointer receivers are null-checked and checked in checked
  builds.
- **H3, the mock** (e84d440): device behaviour, below.
- **H4, intrinsics and the tools** (af94b84): lib/cpu.kl (`use cpu;`): `enum
  Sr: u8` (every system register of §13.2–13.5, by its ISA name),
  `mfsr(sr)`, `unsafe mtsr(sr, v)`, `cycle()`, `wait()`, `delay(units)`,
  `fence()`, `dcache_flush()`, `dcache_invalidate()`,
  `icache_invalidate()`, `dcache_clean_range(addr, len)`,
  `dcache_invalidate_range(addr, len)`, `icache_invalidate_range(addr,
  len)`, `unsafe dcbz(addr)`, each `#[intrinsic]` without a body. Checked
  (`intrinsic_ok`): the register a constant `Sr.X`, no MTSR of CYCLE, and
  under klausscpu-linux (CheckOptions::user_mode) only MFSR of
  STATUS/TP/CYCLE, `cycle`, `fence` and `dcbz`. Lowered in place (lower.rs
  `intrinsic`): on KlaussCPU inline assembly in the IR klc emits (`mfsr
  $0, $1` with the register an `i` operand, `mtsr`, `wait`, `delayr`,
  `dcbz`; side-effecting, memory clobbered); `fence seq_cst`; the cache
  operations a call of klrt.c's `kl_cpu_cache`, which drives the cache
  controller as the kernel's cacheflush.c does; on the PC the mock's
  `kl_cpu_*`. Declared only when used. The tools: doc comments above
  attributes (klc doc, hover), klc doc's struct signatures with their
  attributes and the "intrinsic" badge, hover with a struct's repr, size
  and alignment, the built-ins table (layout and atomics groups), the VS
  Code and Vim grammars.
- **H5** (fc0f385): examples/atomic_ticks.kl (bare metal, for
  tests/board-baremetal.sh), tests/board-native.sh's new programs and an
  atomics build with the kit, tests/ir.sums.
- **H6**: the docs (the guide's chapters 13, 14, 16 and 18, the README,
  this section, OPEN_ITEMS), run/layout_explicit (an aligned struct in
  structs, arrays, tuples, tagged unions and `Result`; a packed struct
  through a pointer).

Status: built on branch `hw` (H1–H6), reviewed, and the review's findings
fixed (below). `cargo test` 4283/4283 and 82 unit tests, debug and release
(4175 before the fixes, 4017 and 81 before H); editors/vscode-test
108/108; tests/ir.sums: every recorded hash unchanged but
tests/hw/cpu_mock's two (its program changed in the review), 52 lines
added (H's and the review's new programs); target/kl-native.tar.gz rebuilt
from the clean tree (with the review's programs in its check.sh). Merged
b7b47b3 (2026-11-24). Board: Linux 470/470 normal and checked (run/atomic_every
and run/cpu_user, the first user-mode runs of LR/SC through Kl and of MFSR
TP/CYCLE/STATUS and DCBZ in user mode, pass), the board's klc 76/76,
/usr/bin/klc updated; bare metal 9/10 normal and checked, atomic_ticks
included (reaction waited for switch 0, which was up: it needs a person).

The mock's device behaviour (klrt.c, the mock's comment; klausscc's
src/emu/mmio.rs is the reference):

| | |
|---|---|
| time | each register access 100 cycles of mock time; CLOCK_MS the mock time's milliseconds once the program has used the UART's registers, before that (as before H) each read gives its value, adds 1 and is a millisecond (review: M2) |
| timer | TIMER_PERIOD 0xfffff at reset, 32 bits (review: M1); TIMER_COUNT counts mock time from the last TIMER_PERIOD write, wraps past the period and sets INT_PENDING bit 0, which stays set (no handlers run on the PC); both ignore writes |
| UART | a TX_DATA byte to stdout, TX_BUSY for 334 cycles, a byte written while busy dropped (logged `drop`), TX_DATA reads 0; the runtime's stdout bytes wait for the transmitter and make it busy (review: M2); what `KL_MMIO_MOCK`'s `uart=HEX` typed moves into the 16-byte FIFO a byte every 2000 cycles (review: M3), RX_DATA pops one, STATUS rx_empty and rx_full (16) |
| cache | CACHE_STATUS 0; CACHE_INFO, ICACHE_INFO, L2_INFO the board's |
| `use cpu;` | a system-register file, CYCLE the mock time; `wait` runs mock time to the timer's next expiry (and stops the program if the timer can't interrupt: review M4), `delay` by its cycles (32 bits of units), `dcbz` zeroes the PC's 32 bytes |

A register `KL_MMIO_MOCK` names (a value or a script) stays a plain
register, so every earlier test's log is unchanged; naming RX_DATA keeps
STATUS plain too (review: M7). tests/suite.rs types
`// uart-in:` into the FIFO, and compares x86's stdout with `// uart:` when
there is no `// out:`.

Decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**), and why:

- **`size_of(T)`, not `size_of::<T>()` or `T.size_of()`**: Rust's names,
  in the form Kl's built-ins that take a type already have (`alloc(T)`);
  Kl has no turbofish. The value is typed as a literal is, so `let n: u8 =
  size_of(T);` needs no cast. `offset_of(T, field)` added (Rust's
  `offset_of!`): checking layouts against C needs it.
- **Rust's attribute syntax `#[...]`**, the smallest clean addition: one
  token, attributes only before structs, top-level variables and
  functions. `#[repr(C)]` is accepted and changes nothing (every Kl struct
  is C's already), so Rust's `#[repr(C, packed)]` reads as written.
  `packed(N)` for N > 1 isn't supported. `#[align(N)]` on a variable is
  Kl's (Rust aligns a static through an aligned wrapper type).
- **Views of misaligned fields refused, always**: §8.3 — 16-bit and 32-bit
  stores, signed and indexed 32-bit loads, and LR/SC trap when misaligned
  (since 3508f87; klausscc too, checked), so no target makes them safe.
  Reading and writing the field itself work (`align 1`).
- **Packed structs hold plain data only** (no owners, views, tagged unions
  or `Option`s): those are reached through generated code (`append`, a
  slice's header, a match's tag) that assumes alignment; C's packed
  structs are plain data anyway.
- **No fixed-address placement**: it doesn't fit cleanly. On bare metal
  klausscpu-runtime's linker script gives all of DDR to the program, its
  heap and its stack, so klc can't reserve an address without changing the
  runtime (another repo); `ADDR as *raw T` reaches memory at a known
  address instead, and needs nothing to refuse under Linux.
- **The heap's alignment is 8** (picolibc's malloc; glibc and musl give
  16): over-aligned types are for variables, not `alloc`/`[dyn]`.
- **Packed and aligned structs cross to C through pointers only**: C's
  calling conventions classify packed and over-aligned structs specially
  (x86-64: MEMORY for unaligned fields), which cabi.rs doesn't model; the
  layout behind a pointer is checked against clang (run/ffi_repr).
- **Atomics are methods, not a type**: `shared` already marks memory a
  handler shares, and a type (`Atomic<u32>`) would need generics or a new
  built-in type through every phase. Through pointers too (`p.fetch_add`),
  for C's and devices' memory. **SeqCst only**: KlaussCPU is one in-order
  core, where weaker orderings would gain nothing. Integers only (`bool`
  is refused with a note), Rust's names and `compare_exchange`'s
  `Result`. Volatile, as every `shared` access is.
- **Atomics on KlaussCPU use what klausscpu-llvm lowers them to**: atomic
  loads and stores are plain (in order, one core); every RMW and CAS is a
  `__sync_*` call. Under Linux these are musl's (src/misc/klausscpu/
  sync_atomic.c): LR/SC loops that retry while SC reports failure, so an
  interrupt or signal between LR and SC (which clears the reservation,
  §8.4) costs a retry, never a lost update; user mode may run LR/SC (only
  privileged instructions and MMIO are refused in user mode, §13.2), and
  musl uses them for all its own locking on the board already. On bare
  metal klausscpu-runtime's src/atomic.c, which in supervisor mode turns
  interrupts off around the plain operation (cheaper than LR/SC, and on
  every bitstream); klc links it only when the IR has an RMW or CAS (so
  other programs link as before), and the bare-metal kit gains atomic.c
  and exc.h. A stepped SC fails (§13.5: every exception entry clears the
  reservation), and the loops do retry, so the result is right; a debugger
  stepping instruction by instruction inside musl's loop never leaves it,
  which the guide says (step over the call).
- **No raw LR/SC intrinsics**: the atomic operations cover the need, and a
  raw LR without its SC would leave Kl code holding a reservation across
  arbitrary code.
- **Intrinsics are `#[intrinsic]` declarations in lib/cpu.kl**, not names
  built into the checker: klc doc, hover and completion show them with
  their doc comments like any library function, and one table (lib/cpu.kl)
  says what exists. Named after the ISA (`mfsr`, `mtsr`, `wait`, `dcbz`;
  `Sr.CYCLE` as §13.2 writes it), plus `cycle()` and Rust's `fence()`.
- **What needs `unsafe`**: `mtsr` (a wrong EVEC, USP, MPU region or TLB
  entry breaks the program beyond Kl's checks) and `dcbz` (it zeroes 32
  bytes whatever they hold). Reads, the cycle counter, WAIT, DELAY and the
  cache operations (which write dirty lines back before dropping them, so
  no CPU write is lost) are safe: none breaks memory safety. Safe is not
  "always returns": `mfsr` of a register the bitstream lacks (an MPU or
  TLB register) is an illegal instruction that stops the CPU, and WAIT
  with no interrupt able to wake it sleeps for good (lib/cpu.kl and the
  guide say so).
- **Under Linux** `mtsr` is refused even for TP (user-writable, but musl's
  thread pointer: a write breaks errno and every thread-local), as are
  WAIT, DELAY (privileged) and the cache controller (MMIO the kernel owns;
  it keeps user buffers coherent). `dcbz` is allowed (a user-mode store).
- **The cache operations are a runtime function**, the kernel's algorithm
  (one walk at a time, registers written with interrupts off, the partial
  first line covered, ranges split at 2048 lines, the whole cache without
  `CPU_FEATURES[27]` or above 2048/8192 lines): one copy serves bare metal
  and the mock, whose log shows the same register accesses.
- **The mock's devices**: time advances per access, so a polling loop sees
  the timer count and the UART's busy bit clear; UART output goes to
  stdout, as everything goes to the UART on bare metal; CPU_FEATURES stays
  0 unless set (an older bitstream: lib/random.kl and the guide rely on
  setting it). A register `KL_MMIO_MOCK` names stays plain, so every
  scripted test behaves as before.

Invariants for a reviewer to attack:

1. The IR of every program not using H's features is byte-identical
   (tests/ir.sums: every recorded hash unchanged, 20 lines added).
2. For every struct, tuple and tagged union, LLVM's layout of the type klc
   writes is klc's (`size_align`, `field_offsets`, `record_offsets`): the
   same size, and each field at klc's offset through the mapped GEP index.
   Checked against clang's sizeof/offsetof on all three targets
   (run/ffi_repr), and by printing every field after writes (run/layout).
3. Every struct GEP goes through `field_ptr` (FnLower) or `field_idx_of`
   (the generated functions), every payload GEP through `payload_idx` and
   `payload_field_idx`; for natural layouts they are the old indices.
4. No load or store of more than one byte reaches a possibly misaligned
   address without `align 1`: such addresses come only from a packed
   struct's fields (and their parts) and are in `under`; aggregates read
   from them are copied first (or are a further access's base); the
   generated `==` and printing functions copy packed fields first; and no
   pointer, slice or method receiver can be made of one.
5. An alloca or global whose klc alignment exceeds LLVM's alignment of its
   type carries `align N`; the heap is never asked for more than 8.
6. An atomic operation's pointer is `&G` of a shared place (never a user's
   `&`) or a pointer the program had: a view (null-checked, checked in a
   checked build) or a raw pointer in `unsafe`.
7. An intrinsic is never defined or used as a value; each call is lowered
   in place; the register argument is a constant variant; a user-mode
   target gets only the user-mode ones.
8. A bare-metal link includes atomic.c exactly when the IR has `atomicrmw`
   or `cmpxchg`, or the program has C files (since the review: F1).
9. A mock register named in KL_MMIO_MOCK behaves as before H (and so does
   STATUS when RX_DATA is named: the review's M7).

Tests: tests/run/layout, layout_explicit, ffi_repr (with repr.c), atomic_every, cpu_user;
tests/hw/atomic_irq, cpu_mock, cpu_baremetal; tests/fail/layout_errors,
packed_views, atomic_errors, cpu_linux, cpu_errors; examples/atomic_ticks;
src/fmt_tests.rs `hardware_syntax`, `attributes_are_kept`; tests/lsp
`hardware`; tests/doc (the cpu page, a struct's attributes); the guide's
new examples. Each runs on x86 (-O0, -O2, -g, checked), is built for
klausscpu-linux (normal and checked), and runs bare metal on klausscc
where its targets say.

Known limitations (the guide's chapter 18): SeqCst only, integers only,
atomic against this core only (not DMA); no `packed(N)`; packed and aligned
structs only through pointers across C; no fixed-address variables; the
heap's alignment 8; no raw LR/SC. A source break: `size_of`, `align_of`
and `offset_of` are built-in functions, so a program's own function of one
of those names (which built before H) must be renamed (locals and methods
may keep them).

**The review's fixes** (2026-11-24; four reviews, ~/.cache/kl-hw-review:
layout, packed fields, atomics and intrinsics, the mock and tools; each
finding checked before fixing, none found wrong; the packed-fields review
found nothing):

- **MAJOR 1, ef62d78**: `#[link_section = ".init_array"]` in safe code
  made the C runtime call an arbitrary word before `main` (`.text`,
  `.tdata`, `.fini_array`, `.eh_frame` crashed; `.bss` with a non-zero
  start was a raw clang error). The attribute is now Rust 2024's unsafe
  one, `#[unsafe(link_section = "...")]` (ast::Attr::unsafe_; plain
  `link_section` is an error, `unsafe(...)` around another attribute one
  too); even so the toolchain's sections are refused (attrs.rs
  RESERVED_SECTIONS: `.init_array*`, `.fini_array*`, `.preinit_array*`,
  `.ctors*`, `.dtors*`, `.init`, `.fini`, `.text*`, `.tdata*`, `.tbss*`,
  `.data.rel.ro*`, `.got*`, `.plt*`, `.eh_frame*`, `.gcc_except_table*`,
  `.dynamic*`, `.dynsym*`, `.dynstr*`, `.hash`, `.gnu.hash*`,
  `.gnu.version*`, `.rel`, `.rela`, `.interp*`, `.note*`, `.debug*`,
  `.zdebug*`, `.stab*`, `.comment`, `.symtab`, `.strtab`, `.shstrtab`; the
  ones beyond the review's list each crashed or failed to link on x86);
  a variable in `.bss`/`.sbss`/`.lbss` (and `.bss.x`) must start as zero.
  klc fmt, the VS Code and Vim grammars, klc doc and hover know the
  spelling. tests/fail/link_section, tests/run/link_section, fmt_tests
  `hardware_syntax`.
- **MAJOR 2, 0ed821f**: a `[dyn]` of an over-aligned type escaped the
  heap-alignment check through an enum variant's values, a tuple field and
  Option/Result (elements at 16 mod 32). names.rs `dyn_overaligned`
  recurses through arrays, pointers, slices, boxes, `[dyn]`s, function
  types, tuples, Option and Result, and runs over enum variants as over
  struct fields; `append` and `clone`, the only places a `[dyn]`'s elements
  are allocated, refuse one as a backstop (silent once a type reported it:
  Globals::dyn_align_reported). tests/fail/dyn_overaligned (every path),
  tests/run/dyn_align8 (align(8) still accepted everywhere).
- **Minor**: M7 c8ea85e (a script naming RX_DATA keeps STATUS plain, so
  pre-H scripts don't hang: tests/hw/mock_old_rx); M1 f3c6e92 (TIMER_PERIOD
  0xfffff at reset, reads modelled, 32 bits; tests/hw/cpu_mock's pending
  check now meaningful); M2 and M3 c4423d2 (stdout makes the mock's TX busy
  and takes its time; CLOCK_MS from mock time once the UART's registers
  are used, kept as before H until then so that no old log changes; typed
  bytes arrive one per 2000 cycles into a 16-byte FIFO:
  tests/hw/mock_uart_timing); M4 567d3f1 (`cpu.wait()` with nothing able to
  wake the CPU stops the mock, as klausscc's WaitForever:
  tests/hw/mock_wait_forever); M6 e9a2f4f (a second `uart=` appends:
  tests/hw/mock_uart_two); F1 2b6a171 (bare-metal C files link atomic.c:
  tests/run/ffi_atomic); F2 85066a6 (a cache range that wraps is the whole
  cache: tests/hw/cache_range_wrap); X1 d0cf539 (tests/run/atomic_minmax);
  X2 88ee3b0 (tests/hw/mock_devices kills the surviving mock mutants but
  "INT_PENDING/TIMER_COUNT writable", which is equivalent: a modelled
  register's read never looks at the file); X3 ddbef27
  (tests/run/packed_agg, failing on bare metal without the aggregate copy).
- **Nits**: cf4e611 (T1: klc doc and hover show a variable's attributes:
  tests/doc `names`, tests/lsp `hardware`); 2fff82b (M5: UART byte 334
  cycles, `delay` 32 bits, TX_DATA reads 0; the other mock/emulator
  differences documented in klrt.c and the guide); fac4394 (F3:
  tests/fail/cpu_linux refuses all three missing cache intrinsics and
  allows `dcbz`); 567d3f1 (F4: lib/cpu.kl and the guide say which safe
  calls stop the CPU; above, "safe" no longer reads as "returns"); bc86477
  (T2: `align(2^64)` one error, `#[repr(C, C)]` an error:
  tests/fail/repr_args); 3f13d75 (D1: chapter 18 on the mock and `uart=`);
  b940db2 (C1: the reserved names documented); 5e39ee7 (L2: `(0x1000 + 4)
  as *raw T` takes u64 as a bare literal does, safe as it is:
  tests/run/address_expr); invariant 1's count (20 lines, not 17).
- tests/ir.sums (6916aa0): every recorded hash unchanged but
  tests/hw/cpu_mock's two, whose program changed (M1, M4); 32 lines added
  for the 16 new programs.

## 22. Milestone N: floating point

The brief (OPEN_ITEMS.md §1b and §2, "Floating point ... Wanted for sensor
maths"; Graham, 2026-11-24): **one float type, `f64` only, no `f32`**,
software floating point on KlaussCPU, which has no FPU. Rust's spelling
wherever there is one: literals, operators with IEEE semantics, `as` with
Rust's semantics on every target, Rust's methods and constants, printing
as Rust prints, `{:.N}`, `parse::<f64>()`; f64 across C, in layouts, DWARF
and lldb; safe in handlers; the cost measured.

What was built:

- **N1, the language** (f75a1ed):
  - `Type::F64` (types.rs: 8 bytes, 8-aligned; `has_f64`), the type name
    `f64` (names.rs; `f32`, `float` and `double` get "Kl's one
    floating-point type is `f64`" with a quick fix).
  - Literals (lexer.rs `float_end`, `float`): decimal digits and `_`,
    then `.` and a digit, and/or `e`/`E`, a sign, digits; parsed by Rust's
    own correctly rounded parser into `Tok::Float(bits)`. Not after a lone
    `.` (`t.0.1` stays two tuple fields), not `1.` (a method call or `..`
    may follow); a suffix (`2.0f64`) and an infinite literal (`1e400`) are
    errors. `ast::ExprKind::Float`, `hir::ExprKind::Float` (bits); `-1.5`
    is folded as `-1` is.
  - The checker: an integer literal where an f64 is expected is an error
    ("expected f64, found an integer literal", help and fix `2.0`), as in
    Rust; `+ - * / %`, unary `-`, the compound assignments and the six
    comparisons on f64; `==` a scalar comparison (so on structs, tuples,
    arrays and enums' payloads too, field by field: lower.rs `gen_cmp`
    never memcmps an f64); `as` between every integer type and f64;
    `f64 as bool`, `bool`/enum `as f64`, `&`, `|`, `^`, shifts, `!` and
    `<` on f64 arrays refused; `match` on an f64 refused (not matchable),
    and a float literal pattern is a parse error (the arm fails to parse,
    so nothing cascades); f64 is `shareable` (a `shared var`), plain data
    for packed structs, and has no atomics (a note says so). Constants
    (check.rs `fold_const`, `fold_f64`, `f64_to_int`): f64 arithmetic,
    comparisons and both conversions folded with Rust's own operations; a
    NaN result folds to `f64.NAN` (the host's NaN sign would leak in).
  - Lowering: `double`; `fadd` ... `frem`, `fneg`, `fcmp` (`oeq`, `une`,
    `olt`, ...), `sitofp`/`uitofp`, `llvm.fpto[su]i.sat.iN.f64`
    (declared when used, `Module::need_decl_owned`); constants in LLVM's
    exact hex form. No fast-math flags anywhere.
  - Methods and associated items (check/float.rs, lower/float.rs,
    `hir::FloatOp`): `x.m(args)` on an f64 or through a pointer to one is
    `H::FloatOp(op, [receiver, args])`, a pure function of its values, so
    the ownership and borrow checks see values only (every walker that
    lists `H::Call`'s arguments lists these). `abs sqrt floor ceil round
    trunc copysign` are LLVM's intrinsics; `fract` is `x - trunc(x)`;
    `min`, `max`, `clamp`, `signum`, `is_*`, `to_bits`, `from_bits`,
    `to_degrees`, `to_radians` are written out in IR; `powi` calls
    `@kl.f64.powi`, generated once, compiler-rt's `__powidf2` algorithm;
    the rest call libm by name. `f64.NAME` (13 constants: Rust's and
    `std::f64::consts`' most used) and `f64.from_bits(b)`, and `MIN`/`MAX`
    of the integer types, when the name isn't a local, global or function.
  - Printing (lower/print.rs, runtime/klrt.c): an f64 at the top of
    `print`/`os.eprint` goes to stdout's or stderr's constant sink with
    `kl_put_f64(sink, bits, 0)`; inside other values (and quoted panic
    values) with `1`. The runtime's text code is integers only: a decimal
    of up to 800 digits multiplied and divided by powers of two (Go's
    strconv `decimal`), exact for every f64; shortest digits by Go's
    `roundShortest` with Rust's tie rule (up); `{:?}` by the digits'
    exponent (decimal for -3 <= dp <= 16, as Rust's 1e-4 and 1e16);
    `kl_f64_fixed` (Rust's `{:.N}`: round half to even on the exact
    value, the sign kept) and `kl_f64_parse` (Rust's grammar; Go's
    `floatBits` with the decimal's truncation flag deciding ties). No
    allocation, so handlers may print; about 3.5 KiB of stack (kl_put_f64;
    2.5 before the review's measurement).
  - C (cabi.rs): f64 is `double`; on x86-64 an eightbyte that is one
    double is class SSE (`double` in the IR, an `xmm` register), eight of
    them for arguments, and a struct that doesn't fit the registers left
    goes on the stack; on KlaussCPU the softened double is a general
    register, structs as before.
  - DWARF: `f64` a typedef of the base type `double` (DW_ATE_float, 64).
  - The build: bare metal links compiler-rt's builtins archive (the kit's
    `lib/libclang_rt.builtins.a`, else `clang
    --target=klausscpu-unknown-elf -print-libgcc-file-name`; an error
    naming build-builtins.sh when the IR has `double` and neither is
    there); hosted builds add `-lm` when the IR has `double` (glibc's libm
    is its own library; musl's is in libc). klausscpu-linux gets the
    builtins from its clang already.
- **N2, the libraries** (d018120): `text.parse_float(s) ->
  Result<f64, text.ParseError>`, `fmt.fixed(&s, x, places, width)` and
  `fmt.print_fixed`, `display.float(x, places)`, through
  `extern fn kl_f64_parse`/`kl_f64_fixed` (klc's libraries, and a
  library's own file under `klc test`, may declare `kl_f64_` runtime
  functions: names.rs, modules.rs `own_library`).
- **N3** (388b972): tests/run/ffi_float, examples/sensor_maths,
  tools/float_cost.kl, board-native.sh's new programs, compiler-rt's
  builtins in the bare-metal kit, tests/ir.sums.
- **N4, the tools** (e182fb6): the language server (completion of f64's
  methods after `x.`, of `f64.` and `u8.`'s items; hover from klc doc's
  table, which gains an f64 group), klc fmt's unit test, the VS Code
  (0.5.4) and Vim grammars, kl_lldb.py's f64 summary, tests/debug/float.
- **N5**: the docs (the guide's chapter 2 "Floating point: f64" with its
  cost table, chapters 10, 13–16, 18 and 19; the README; this section;
  OPEN_ITEMS), tests/run/float_every, tools/float_expect.rs.

Decisions the brief left open (**decided by Claude, approved by Graham
on 2026-11-24**), and why:

- **Constants are `f64.PI`, `f64.INFINITY`, ...** (Rust's `f64::PI` with
  Kl's `.` for paths; Kl had no `u8.MAX`-like constants, so the integer
  types gained `MIN` and `MAX` the same way). `std::f64::consts` is
  flattened into `f64.` (`f64.PI`, not `f64.consts.PI`): Kl has no nested
  namespaces. Only the most used constants (PI, TAU, E, SQRT_2, LN_2,
  LN_10 and the seven limits); more are a line each in check/float.rs.
- **An integer literal never becomes an f64**, as in Rust: Kl types an
  integer literal by its context, but only among the integer types, and
  `2` for an f64 is more often a mistake than not (`x / 2` with x an
  integer meant to be f64). The error has a quick fix.
- **No literal suffixes** (`2.0f64`, `1f64`): Kl's integers have none,
  and with one float type there is nothing to choose. **No `1.`**: it
  would make `1.max(2)` and `0..n` ambiguous to the lexer.
- **`match` on f64 is refused** (not only float literal patterns): Rust
  allows a match with only bindings, but such a match says nothing a
  `let` doesn't; patterns inside structs and tuples may bind f64 fields.
- **`min` and `max` are deterministic on ±0**: of two equal values `min`
  gives the one with the sign bit if either has it, `max` the other (IEEE
  754-2019's minimum/maximumNumber), a NaN gives the other value (Rust's
  documented behaviour; Rust leaves ±0 open, and LLVM's `minnum` differs
  between targets). `clamp` panics with a constant message (Rust's names
  the values).
- **`powi` is compiler-rt's algorithm on every target**, generated in the
  module (`@kl.f64.powi`), not `llvm.powi`, which LLVM expands differently
  for constant exponents on each target's LLVM version.
- **A few methods beyond the brief**: `asin`, `acos`, `atan` (tilt from an
  accelerometer needs them), `is_infinite`, `is_sign_negative`,
  `is_sign_positive`, `copysign`, `to_degrees`, `to_radians`: Rust's,
  each a line.
- **Printing**: `print` at the top is Rust's `{}` (`1`, `1e21` in full),
  inside values its `{:?}` (`1.0`, `1e-7`), matching P's rule that the top
  prints as Display and the inside as Debug (strings quoted). The fixed
  form is `fmt.fixed` (fmt's existing shape: append to a String or
  `print_`, with a width), not a new format syntax. Its rounding is
  Rust's: half to even on the exact binary value.
- **Parsing is `text.parse_float`** beside `text.parse_int`, with the same
  `text.ParseError` (`Empty` for "", `Bad` otherwise; an f64 too large is
  infinity, as Rust's, never `TooBig`).
- **The text code is klc's own, in klrt.c** (integers only), not the C
  library's printf/strtod, which differ (glibc, musl, picolibc's
  configuration) and would pull in large parts of the C library on bare
  metal. Go's decimal method rather than Ryu: a fraction of the code and
  tables, exact by construction; slower (thousands of instructions a
  number) but fine for printing sensor values. Checked against Rust on
  790 000 values of every kind, 12 000 strings at and around halfway
  points and 600 000 values prone to ties (and Rust's tie rule found by
  float_text_many: Go rounds a shortest tie to even, Rust up).
- **Libraries' f64 functions are lowered only when reached**
  (`Program::lazy`: a function of klc's libraries whose signature names
  f64), and an f64 `Option`/`Result`/tuple type only when the IR uses it,
  so that every earlier program's IR is byte-identical. The new library
  code is after each library's earlier code, so the line numbers in their
  panic locations stay as they were.
- **compiler-rt's builtins on bare metal**: klc links the archive the
  toolchain installs (klausscpu-runtime's build-builtins.sh, a build
  artifact of klausscpu-llvm) rather than compiling compiler-rt's sources
  per build as the runtime's Makefile does; the kit carries a copy for
  the board. A missing archive is an error only for a program using f64.
- **The cost is measured on the emulator** (instructions; the emulator
  counts two cycles each and isn't cycle-accurate): tools/float_cost.kl
  prints cycles per operation with `cpu.cycle()`, for the board.

What the toolchain gives, checked (klausscpu-llvm and klausscpu-runtime
unchanged):

- klausscpu-llvm softens `double` to an i64 in a general register (its
  ABI.md "Scalars"; clang's IR for `double` parameters is `double` on
  every target), every operation a libcall: `__adddf3`, `__muldf3`,
  `__divdf3`, `__ltdf2`..., `__fixdfdi`, `__floatdidf`, `fmod` for
  `frem`, `sqrt`/`floor`/`round`... for the intrinsics. The saturating
  conversions expand to compares and selects around `__fix*`.
- compiler-rt's builtins exist for both triples in klausscpu-llvm's
  build/lib/clang/23/lib (`klausscpu-unknown-linux-musl`, linked by its
  clang driver; `klausscpu-unknown-unknown-elf`, which klc links). They
  are pure: the only data is atomic.o's `locks` (never pulled in) and
  `fp_mode`'s constant rounding mode.
- libm: glibc's (x86_64, `-lm`), musl's (in libc.a), picolibc's (in its
  libc.a, built `__IEEE_LIBM`: no errno; its objects have no writable data
  but lgamma's `signgam`). So the soft-float routines and libm are
  reentrant: an `every` or `interrupt` handler may use f64 while the main
  program does (tests/run/float_every.kl, on the emulator with the timer
  interrupt and on the PC with SIGALRM). KlaussCPU's interrupt entry saves
  the general registers, which is all soft float uses.
- The board's own clang (/opt/llvm) and its builtins aren't checked here
  (the board isn't touched): board-native.sh builds the f64 programs with
  it, and the bare-metal kit now carries compiler-rt's archive.

The cost (klausscc's emulator, -O2, instructions per operation):

| operation | instructions |
|---|---|
| `a + b` | 62 |
| `a * b` | 67 |
| `a / b` | 115 |
| `a < b` | 16 |
| `n as f64` (an i64) | 15 |
| `x as u64` | about 60 |
| `x.sqrt()` (picolibc's, bit by bit) | 865 |
| `x.sin()` | 1600 |
| `format(x)` (shortest) | about 3500 |
| `fmt.fixed(&s, x, 2, 0)` | about 740 |
| `text.parse_float("3.14159")` | about 1070 |

Invariants for a reviewer to attack:

1. The IR of every program not using f64 is byte-identical (tests/ir.sums:
   every recorded hash unchanged; the new programs added).
2. Every target gives the same bits for the operations IEEE 754 defines
   exactly, Rust's: arithmetic, comparisons, `sqrt`, `floor`, `ceil`,
   `round`, `trunc`, `fract`, `abs`, `min`, `max`, `clamp`, `signum`,
   `copysign`, `powi`, `to_degrees`, `to_radians`, both `as` directions
   (tests/run/float_exact: hashes from tools/float_expect.rs, on the PC at
   -O0 and -O2 and bare metal; the board's Linux runs it too). NaN's bits
   are the exception, as in Rust.
3. `print`, `format`, `append`, `fmt.fixed` and `text.parse_float` give
   Rust's text and values on every target, and `parse_float(format(x))`
   is x for every x (float_text, float_text_many).
4. No f64 operation is UB in LLVM: no `fptosi`/`fptoui` (only the
   saturating intrinsics), no fast-math flags.
5. An f64 crosses to C exactly as clang passes a `double` (ffi_float on
   every target).
6. The runtime's f64 text code allocates nothing, reads no global state,
   and uses no floating point.
7. A library function that names f64 is lowered only when reached; f64
   generic types only when the IR names them.

Tests: tests/run/float_basics, float_exact, float_methods, float_text,
float_text_many (x86 only), float_every, ffi_float (with float.c);
tests/fail/float_errors, float_syntax; examples/sensor_maths; the
libraries' tests (`klc test lib/text.kl`, fmt, display); src/fmt_tests.rs
`float_literals`; tests/lsp `floats`; tests/debug/float (lldb); the
guide's new examples. Each runs on x86 (-O0, -O2, -g, checked), is built
for klausscpu-linux (normal and checked), and runs bare metal on klausscc
where its targets say.

Known limitations (the guide's chapter 18): no f32; the transcendental
functions may differ in the last bit between the C libraries (and between
-O0 and -O2 on one target: LLVM folds a call on constants with the host's
libm); NaN's bits
from arithmetic differ between the PC and KlaussCPU; no `{:e}`; no
`match` on floats, no f64 atomics or registers; every operation is a
software routine on KlaussCPU.

**The review's fixes** (2026-11-24; a main review and two sub-reviews,
~/.cache/kl-float-review: findings-main.md, A/findings.md, B/findings.md;
each finding reproduced before fixing):

- **MAJOR, M1 c5dfbae**: `==` on an array, slice or `[dyn]` holding an
  f64 at any depth (directly, in a struct's field or an enum's payload,
  in nested arrays) was true for the very same memory even with a NaN
  inside: the sequence helper's "same pointer" shortcut. The shortcut is
  gone for such element types (`types::compares_f64`, a deep test; a
  pointer's target doesn't count) and kept for the rest, whose IR is
  unchanged. tests/run/float_eq_self (arrays, slices, `[dyn]`, structs
  with array fields, nested, Option, an enum's payload; every target).
  tests/ir.sums: float_basics changes (its `[2]f64` comparison).
- **N1 1ad5ba0**: `extern fn sin(x: f64) -> f64;` with `x.sin()` gave
  invalid IR (two `declare`s). The method's declaration is dropped when the
  program declares the libm function itself; a method whose function the
  program declares with another type (`extern fn log(msg: *const u8)`
  with `x.ln()`) is an error at the call, with a note at the declaration
  and C's type as help. tests/run/float_extern_libm,
  tests/fail/float_extern_libm.
- **N2 ec47707**: `export fn fmod` / `floor` / `sqrt` / `__adddf3` ...
  replaced klc's own f64 operations. cabi.rs `F64_LIBM` (the methods'
  libm functions, `fmod`, the intrinsics' libcalls, and what LLVM's
  optimiser calls instead: `exp2`, `ldexp`, `exp10`, `sincos`) and
  `f64_runtime` (also compiler-rt's double routines: every `__` name with
  `df`) are refused as `export fn`s. tests/fail/float_export_libm;
  tests/suite.rs `runtime_symbols_reserved` also requires the undefined
  symbols of f64 programs' objects (x86 and klausscpu-none, -O0 and -O2)
  to be refused.
- **N3 c607273**: `display.float` rounded x * 10^places, a second
  rounding (0.15 to one place showed 0.2, fmt.fixed 0.1), and lost the
  sign of a negative value rounding to zero. Its digits now come from
  klrt.c's `kl_f64_scaled`, kl_f64_fixed's exact rounding (to nearest, a
  tie to even) as an integer; "-0.0" is shown. tests/run/float_display
  (4912 comparisons with fmt.fixed's text, places 0..7, every target);
  display's unit test (2.5 to 0 places is now 2, as fmt.fixed).
- **N4 694f44b**: an `extern fn` named like a well-known variadic C
  function (cabi.rs `C_VARIADIC`: the printf and scanf families, syslog,
  open, openat, fcntl, ioctl, the execl family, ...) is an error: Kl has
  no varargs, and on x86-64 a call through a fixed parameter list passes
  f64s wrong. tests/fail/ffi_variadic.
- **N5 c864a96**: tests for the eleven mutants that survived the
  review's mutation run, each checked to fail with its mutant and pass
  without: tests/run/float_fold (constants folded through named
  constants, written by `tools/float_expect.rs fold`: NaN
  canonicalisation, `as i8`/`as u32` saturation, u64 -> f64 above 2^63,
  `<=`, `-x`), float_edges (clamp(-0.0, 0.0, 1.0), 1e23's shortest
  digits, a halfway parse decided past 800 digits), float_clamp_nan. The
  hashes are byte-wise FNV-1a now (word-wise, two sign-bit differences
  cancelled, which hid two mutants at first); float_exact's too.
  89b7844 made float_fold smaller (binary operators on 13 values, 28 KB:
  at 159 KB it slowed the language server's every-position unit test
  from one minute to seventeen).
- Nits: 232d65e (`fmt.fixed`/`print_fixed` panic above 65535 places, as
  Rust; tests/run/float_fixed_places), b0d2c30 (docs: -O0 vs -O2 for
  libm results; kl_put_f64's ~3.5 KiB of stack), b44139e (the `shared`
  note lists f64; no `164.0` fix for `1i64`: tests/fail/
  float_bad_literal_fix), 56c58e9 (completion after `2.0.`). The parse
  exponent cap stays (Kl's answer is the right one).
- **0e50715** (the board run of ea28d65: every f64 program passed on the
  board's Linux, 472/472 normal and checked, and with the board's klc,
  but one stale check): board-native.sh's check.sh expected `klc test
  text.kl` to print "5 passed", and N added a test. The counts of
  text.kl's tests and doc examples are now taken from the file when the
  tarball is built.
- hw's review fixes are merged (16b2b04, 0cce27a, cdb569f); 26a002d
  recorded tests/hw/cpu_mock's new IR between two of hw's commits (hw's
  6916aa0 records the same).

Status: built on branch `float` (N1–N5), from `hw`, reviewed, and the
review's findings fixed (above). `cargo test` 4483/4483 and 83 unit tests, debug and release (4294 before
the review's fixes and the merge of hw's);
editors/vscode-test 108/108; tests/ir.sums: every hash recorded before N
unchanged (hw's own cpu_mock re-recorded, as on hw); of N's, float_basics
(M1), float_exact (its hash), and the programs calling `fmt.fixed` or
`display.float` (float_methods, float_text, float_text_many,
examples/sensor_maths) change, the new programs are added;
target/kl-native.tar.gz rebuilt from the clean tree. Merged 65d4712
(2026-11-24). Board, with the fixes: Linux 498/498 normal and checked, the
board's klc 81/81, /usr/bin/klc updated; bare metal 10/11 normal and
checked, examples/sensor_maths included (reaction waited for switch 0,
which was up: it needs a person).

## 23. Milestone U: user generics

The brief (OPEN_ITEMS.md §1c, Graham 2026-11-24): user generics, reversing
§2's "Built-in containers only", with **Rust-style bounds**: a generic
body is checked once, at its definition, against its type parameters'
bounds, so that no caller can break it; compiled by monomorphization.
Generic functions, structs, enums and `impl<T>` blocks, with a fixed set
of **built-in bounds** under Rust's names. Milestone W follows: user
`trait`s and `impl Trait for T`, U's bounds becoming ordinary traits of a
prelude with no change to programs written for U, and ordering on structs
and enums (Rust's `derive`).

This section is the design, written before the build (U0) and revised
after an independent review (§23.16 lists each finding and its answer).
It answers the brief's seven questions (marked **Q1**–**Q7** where they
are answered); every open choice is in "Decisions" (§23.15) as "decided
by Claude, approved by Graham on 2026-11-25", with its reason. Nothing here is built
yet.

### 23.1 What U adds, in one program

```kl
/// The larger of two values. `Copy`: a `T` that owns memory would leak
/// the smaller one, which a generic body can't free (§23.4).
fn max<T: PartialOrd + Copy>(a: T, b: T) -> T {
    if b > a { b } else { a }
}

/// The index of the first element equal to `x`.
fn find<T: PartialEq>(xs: []const T, x: *const T) -> Option<i64> {
    for i in 0..xs.len {
        if xs[i] == *x {
            return Some(i);
        }
    }
    None
}

struct Stack<T> {
    items: [dyn]T,
}

impl<T> Stack<T> {
    fn new() -> Self {
        Stack { items: [] }
    }

    fn push(var self, x: T) {
        append(&self.items, x);
    }

    fn len(self) -> i64 {
        self.items.len
    }

    fn top(self) -> *const T {
        &self.items[self.items.len - 1]
    }

    /// The top value, moved out; the elements below move into a new array.
    fn pop(var self) -> Option<T> {
        let n = self.items.len;
        if n == 0 {
            return None;
        }
        let top = take(&self.items[n - 1]);
        var rest: [dyn]T = [];
        for i in 0..n - 1 {
            append(&rest, take(&self.items[i]));
        }
        free(take(&self.items));
        self.items = rest;
        Some(top)
    }
}

impl<T: PartialOrd + Copy> Stack<T> {
    fn largest(self) -> Option<T> {
        if self.items.len == 0 {
            return None;
        }
        var best = self.items[0];
        for x in self.items {
            best = max(best, x);
        }
        Some(best)
    }
}

enum Tree<T> {
    Leaf,
    Node(box Tree<T>, T, box Tree<T>),
}

fn main() {
    print(max(3, 4), " ", max.<u8>(200, 100), "\n");      // 4 200
    let words = ["b", "a"];
    var s: Stack<String> = Stack.new();
    s.push(format(words[0]));
    s.push(format(words[1]));
    print(s.len(), " ", s.top(), "\n");                    // 2 a
    while let Some(w) = s.pop() {
        free(w);                                          // the caller frees what a String owns
    }
    free(s.items);
    var n = Stack.<i64>.new();
    n.push(2);
    n.push(7);
    let seven = 7;
    print(n.largest(), " ", find(n.items[..], &seven), "\n"); // Some(7) Some(1)
    free(n.items);
}
```

`max(3, 4)` makes the instance `max<i64>`, `max.<u8>(...)` names the type
argument (Kl's spelling of Rust's `max::<u8>`), `var s: Stack<String> =
Stack.new()` takes `T` from the expected type. The body of `max` was
checked once, against `T: PartialOrd + Copy`; `max<i64>` and `max<u8>`
are copies of it with the types filled in, lowered as if written by hand.
`max` of two Strings is refused (String isn't `Copy`): a `max` over
owners would have to drop the smaller one, which Kl leaves to the code
that knows the type (§23.4).

### 23.2 Syntax (Q1)

**Parameters and bounds.** After the name of a `fn`, `struct` or `enum`,
and after `impl`: `<P, ...>`, each `P` a name, a function's (and an
`impl`'s) optionally followed by `: B + B + ...`, `B` one of the eight
bounds (§23.3). No `where` clauses; no bounds on a struct's or enum's own
parameters (§23.15 D3, D4).

```kl
fn sort<T: Ord + Copy>(xs: []T) { ... }
fn pair<A, B>(a: A, b: B) -> (A, B) { (a, b) }
struct Pair<A, B> { a: A, b: B }
struct Idx<T> { i: i64 }                  // T unused: a typed index (§23.15 D27)
enum Either<L, R> { Left(L), Right(R) }
enum Slot<T>: u8 { Empty, Full(T) }       // a tag type after the parameters
impl<T> Stack<T> { ... }
impl<T: Ord> Stack<T> { ... }             // methods only for T: Ord
impl<A, B> Pair<A, B> {
    fn map_a<C>(self: Self, f: fn(A) -> C) -> Pair<C, B> { Pair { a: f(self.a), b: self.b } }
}
```

- An `impl` of a generic type is `impl<P...> Name<P...>` with its own
  parameters, each used exactly once, in order, as the type's arguments
  (`impl<T> Stack<i64>`, `impl<A> Pair<A, A>` and an unused `impl`
  parameter are errors). Several `impl` blocks per type, as R allows,
  each with its own parameters and bounds; a method's name is unique
  across them (R's rule).
- A struct's or enum's parameter may be unused by its fields (`Idx<T>`);
  it is then known only from the type written or expected, never from a
  value.
- A method may have parameters of its own after the `impl`'s
  (`map_a<C>`); they can't reuse the `impl`'s names.
- A method call `s.push(x)` on a `Stack<i64>` finds `push` through the
  template (`Globals::methods` is keyed by templates; a new names.rs
  `template_of` maps an instance to its template, and `owner_of` keeps
  returning the instance for its callers, field completion among them),
  takes the `impl`'s parameters from the instance's arguments, infers the
  method's own, and checks the `impl`'s bounds against them at the call.
  A method of an `impl` whose bounds the arguments don't meet is an
  error there, not invisible (§23.8).
- In a generic `impl`, `Self` is the type with the `impl`'s parameters
  (`Stack<T>`): `Self` in a type, `Self.new()` (meaning `Stack.<T>.new()`),
  `Self { items: [] }`, `Self.Leaf` in an enum's `impl`. R substitutes
  `Self`'s tokens in a non-generic `impl` before parsing; a generic one
  keeps the name `Self` and the resolver gives it the `impl`'s type
  (§23.15 D7).
- A parameter's name can't be a built-in type's (`i64`, `str`, `String`,
  `Option`, `Result`, Q2's `Range`, `RangeInclusive`, ...), `Self`, one of
  the eight bounds' names, or the name of a type, device, function or
  top-level variable the item's module sees; two parameters of one list
  (or of a method and its `impl`) can't share a name.
- **The eight bounds' names are reserved now** (§23.15 D24): no struct,
  enum, function, top-level variable, device, module or type parameter
  may be named `Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`,
  `Debug` or `Display`, so W's prelude traits can't clash with a U
  program. (No program of the corpus uses them.)

**Types.** `Name<A, B>` as `Option<T>` is written today (parser.rs
`type_expr_in`, `TypeExprKind::Generic`), also `m.Name<A>` for a module's
type. A generic type without its arguments, or with too many or too few,
is an error, as for `Option`.

**Explicit type arguments: `.<...>`** (Rust's turbofish, with Kl's `.`
for Rust's `::`, §23.15 D2): `max.<i64>(a, b)`, `max.<i64>` (a function
value), `util.max.<i64>(a, b)`, `Stack.<i64>.new()`, `Tree.<i64>.Leaf`,
`s.map_a.<String>(f)`. All the parameters are given or none (no `_`).
`.<` was always a syntax error (`1.<2`: "expected a field name"), so no
program changes meaning; Rust's `max::<i64>(...)` gets an error with a
fix to `max.<i64>(...)`. A struct literal takes no type arguments
(`Stack.<i64> { ... }` is not Kl): its type comes from its fields or the
expected type.

**After `as`**: a name followed by `<` takes type arguments unless it is
a built-in type without parameters (`i8` ... `u64`, `bool`, `f64`, `str`,
`String`). So `n as i8 < 0` and `unsafe { s as []raw u8 < r }` (milestone
Q orders integer slices, raw ones in `unsafe`) still compare, and `p as
*raw Stack<i64>` names an instance. Only a sequence of integers is ever
compared with `<`, and its element is one of those built-in names, so no
program that compiled reads differently; `x as E < y` with a user type
`E` was never a valid comparison (`<` doesn't compare enums or structs).

**Grammar**, added to chapter 18's:

```
generics   = "<" gparam { "," gparam } [ "," ] ">"
gparam     = NAME [ ":" BOUND { "+" BOUND } ]
fn_decl    = ... "fn" NAME [ generics ] "(" ...
struct     = "struct" NAME [ generics ] "{" ...
enum       = "enum" NAME [ generics ] [ ":" TYPE ] "{" ...
impl       = "impl" [ generics ] NAME [ "<" NAME { "," NAME } ">" ] "{" ... "}"
postfix   += "." "<" TYPE { "," TYPE } ">"
```

`klc fmt`: no space around `<` and `>` of a parameter or argument list
(`fn max<T: Ord>(`, `impl<T> Stack<T> {`, `max.<i64>(`), `T: Ord` as a
parameter's `x: T`, `Ord + Copy` with spaces, as Rust's rustfmt.

**Inference.** A call of a generic function, method or associated
function, a generic enum's variant and a generic struct's literal (whose
fields are its "parameters") find the type arguments not written, in this
order (check/generic.rs `infer`):

1. Each argument whose type doesn't come from its context, left to right:
   checked with the parameter's type as its expected type when that type
   is already known, else without one; its type is then unified with the
   parameter's. "Comes from its context" is check.rs `context_rank` > 0
   (integer literals and expressions of them, `null`, `[]`, `None`,
   `Ok(..)`/`Err(..)`), extended with rank 2 for: a bare generic function
   or generic enum variant, and a call of a generic item whose result
   type still has a parameter its own arguments don't determine
   (`Stack.new()`, `None`-like constructors of generic enums). So
   `pair(Stack.new(), s)` and `pair(s, Stack.new())` agree.
2. If the result's type still has an unknown parameter and the call has
   an expected type (`let x: Stack<i64> = Stack.new()`, a `return`, an
   argument of a known type): the result's type is unified with it.
3. The deferred arguments, in order, each with the parameter's type,
   substituted so far, as its expected type: `max(x, 1)` with `x: u8`
   makes the `1` a u8 whichever side it is on, and `max(max(1, 2), x)`
   gives the inner call `u8` too (the inner call has rank 1 when all its
   arguments do, so it waits for `x`). An integer literal with nothing to
   go by is an i64, as in `let n = 1`.
4. A parameter still unknown is an error ("can't infer `T` ...; write
   `f.<TYPE>(...)`").

Unification follows the conversions an argument gets (check.rs
`lendable`, `coerces`): a `[dyn]X`, `box []X` or `[]X` for a `[]T` or
`[]const T`; a String for a `[]const T` (giving `T = u8`) or a `str`; a
`box X` or `*X` for a `*T` or `*const T`; anything else must have the
parameter's shape exactly (`Option<T>` against `Option<i64>`, `Stack<T>`
against `Stack<i64>`, `fn(T) -> T` against a function value's type). An
argument of type `!` or of an erroneous type gives no information (`max(
panic("x"), 5)` makes `T` an i64; `!` never becomes a type argument). The
argument, already checked, is then fitted to the substituted parameter
type as `expr_into` fits one today (`fit`, §23.10). A generic function
used as a value (`max`, not called) is inferred the same way from the
expected function type (`let f: fn(i64, i64) -> i64 = max;`). The bounds
are checked after every parameter is known. Inference is local to a call,
as all of Kl's checking is: expressions such as `n + 1` keep the type
they have on their own (as in a non-generic call), and integer literals
inside them aren't held open (Rust's integer inference variables aren't
in U).

### 23.3 The bounds (the set, and why)

Eight bounds, Rust's names (§23.15 D1). **Which types have a bound is not
a table of this design but check.rs's own decision** (§23.15 D20): for
each operation there is one predicate (src/check/ops.rs, new), which the
operation calls for its concrete operands, exactly as check.rs decides
today, and which `satisfies` calls for a concrete type argument. A
predicate walks the type; at a type parameter it asks the parameter's
bounds. So a concrete type, a type built from parameters (`Pair<T,
i64>`) and a bare parameter are all answered by the same code, and when
Q2 or W teaches an operation a new type, the bound follows.

| Bound | Lets a generic body, on a `T` | The predicate (check/ops.rs) | Implies |
|---|---|---|---|
| `Copy` | use a value and keep it: assignment, passing and returning copy; `xs[i]` and `*p` read by value; `for x in xs` binds by value; `[x; n]` | `copies`: `owns` is false | `Clone` |
| `Clone` | `clone(x)` | `clonable`: what `memory_builtin("clone")` accepts: no view, no `os.File` in it (`holds_file`), no over-aligned `[dyn]` in it | |
| `PartialEq` | `==`, `!=` | `comparable`: what `equality` accepts for two operands of one type outside `unsafe`, so no raw slice compared by value at any depth (§23.4, M1 below) | |
| `Eq` | nothing more: `==` is an equivalence | `comparable` and no f64 compared by value (types.rs `compares_f64`) | `PartialEq` |
| `PartialOrd` | `<`, `<=`, `>`, `>=` | `orderable`: what `binary`/`order_seqs` accept outside `unsafe` | `PartialEq` |
| `Ord` | nothing more: the order is total | `orderable` and no f64 | `Eq`, `PartialOrd` |
| `Debug` | print it inside a value (`print(Some(x))`, a struct of it), `assert_eq`'s values, `unwrap`/`expect` printing an `Err(e)` | `printable_inside` | |
| `Display` | print it at the top: `print(x)`, `os.eprint(x)`, `format(x)`, `append(&s, x)` to a String | `printable_top` | |

What the predicates give today, for orientation (the code decides, not
this list):

- `copies`: integers, bool, f64, C-like enums, function values, raw
  pointers, and arrays, tuples, structs and enums of those; a parameter
  with `Copy`. `Pair<T, i64>` copies exactly when `T` does.
- `clonable`: every storable type but those holding an `os.File` or an
  over-aligned `[dyn]` element; a parameter with `Clone` (or `Copy`).
  Through a view, nothing (a view isn't cloned); a raw pointer copies.
- `comparable`: every storable type but those comparing a raw slice by
  value; parameters compared by value (in fields, elements, payloads, the
  contents of `[dyn]`, `box []` and slices) need `PartialEq`; behind a
  pointer or `box`, which compare by address, nothing.
- `orderable`: integers, f64, String, and `[N]I`, `[dyn]I`, `box []I` of
  an integer type `I`; a parameter with `PartialOrd`. No struct, enum or
  sequence holding a parameter (W's `derive` orders structs and enums).
- `printable_inside`, `printable_top`: every storable type (P prints any
  value); a parameter needs `Debug`, at the top (itself, or a chain of
  views and boxes ending in it) `Display`; behind a raw pointer or in a
  function type, nothing.

A parameter has the bounds its declaration lists and what they imply
(`T: Ord` has `Eq`, `PartialOrd` and `PartialEq`); a generic body calling
another generic function passes its own parameters on only where its
bounds cover the callee's.

**Where Kl's meanings differ from Rust's** (said in the guide too): every
Kl type is `Display` (Rust's `Option` and structs aren't: Kl prints any
value, P); `==` on a `box T` compares addresses (Rust's `Box` compares
contents), as Kl's `==` on pointers always has; Kl's `Copy` is structural
(a type copies when it owns nothing), not declared.

Why these eight: they are the operations Kl's built-ins already perform
on values, each under the trait Rust gives it, so that a body uses an
operation on `T` only if `T`'s bounds say so, exactly as in Rust. Some
(`Clone`, `PartialEq`, `Debug`, `Display`) almost every type has; they
are required anyway because a requirement can be dropped later without
breaking a program, but not added (§23.15 D1), and because W makes each a
trait whose method the operation is: a body that names its bounds is
already a W program. Not in U: `Default` (Kl has no default-value
expression to give it; `take` and `alloc` give zeroes), `Hash` (no hash
maps), numeric or integer bounds (Rust has none; operators on `T` need
W's traits; so a `Range<T>` with a parameter `T` can't be iterated,
§23.5), `Send`/`Sync`/`Sized` (nothing in Kl needs them).

### 23.4 Type parameters and ownership (Q2)

**What a type argument may be: a storable type** (§23.15 D5, D21),
decided by one predicate, check/ops.rs `storable_arg`: every type but
- the views (`*T`, `*const T`, `[]T`, `[]const T`, `str`; a `str` may be
  a field only when static, which a generic body storing a `T` can't
  know), and an `Option`, `Result` or tuple holding a view;
- `()` and `!` (names.rs `valueless`: Kl refuses `()` as a parameter, a
  field, an element, a box's target and a variant's value, all of which a
  generic body may make of a `T`; `Option<()>` and `Result<(), E>` are
  the built-ins' own exceptions, and stay theirs);
- an over-aligned type (more than 8 bytes) while the heap gives 8
  (§23.15 D15).
Plain types and owners, raw pointers, function values (whose parameters
may be views), C-like and tagged enums, tuples, instances, Q2's unions
and ranges where they are storable: allowed. Every instantiation checks
it (check/generic.rs `type_arg_ok`), written or inferred, and a type
argument that is the caller's own parameter is storable by induction:
`max("a", "b")` is an error saying that `str` is a view and a type
parameter stands for a type that can be stored, with a help naming
`String`; `id(())` and `Stack<()>` say that `()` holds nothing, with a
help naming `Option<()>`/`Result<(), E>`.

Why: a view is second-class (§9.2): it can't be stored, and a returned
view must come from the function's one view parameter (§9.5). A body
checked once can store a `T` (a field, an element, `append`, a `box`), so
`T` would have to be second-class everywhere, or every body checked twice.
Kl's own rules make most generic code over views impossible anyway: a
`max` of two strs returns a view of one of two inputs, which §9.5 refuses
for a hand-written `max(a: str, b: str) -> str` too. Views *of* a
parameter are fine: `[]const T`, `*T`, `Option<*const T>`. A `str` type
argument meaning a *static* str (as a str field does, §9.2) would let
`find(words[..], &w)` work on a table of literals; it is a planned
relaxation, not in U (§23.13).

**What the body knows about `x: T`.** Only its bounds (§23.3) and that it
is storable. Without `Copy`, a `T` is treated as an owner: each use by
value moves it, a moved `x` can't be used, and a `T` can't be moved out
of an element, a view or a global (`take(&xs[i])`, `swap` and `&xs[i]`
are the ways, as for a String today). With `Copy` it is plain data. It
has no fields, no methods (W adds trait methods), can't be matched on
(only bound by a name), cast with `as`, or freed: `free` takes a `box T`,
`box []T`, `[dyn]T` or String, and a `T` may own nothing, while what it
owns is its owner's to free (Kl's `free` is shallow, §9.3). Allowed on any
`T`: `&x`, `take`, `swap`, `alloc(T)`, `alloc([]T, n)`, `[dyn]T`, `box
T`, `append(&xs, x)` (a move), `Some(x)`, `size_of(T)`, `align_of(T)`,
and pointers and slices of it, raw ones included. Passing a `T` (or a
type holding a parameter) to a variadic C function (Q2's varargs) is
refused: C's default promotions depend on the type.

**How the checks run once and hold for every instance.** own.rs, borrow.rs
and loans.rs run on the generic typed tree, where a parameter's type is
`Type::Param`, with these answers from types.rs (the only place they
ask):

| Question (types.rs) | For `Type::Param(p)` | So |
|---|---|---|
| `owns` | true unless `p` has `Copy` | uses move; the move, partial-move, loop and join rules of §9.3 apply as to a String (Q2's `x @ p` "bound by move twice" rule too, which asks `owns`) |
| `is_owner`, `is_box`, `is_growable` | false | no `free`, no implicit borrow, no `Proj::Deref` into a `T`: its insides are never a path (the rules laxer for owners are keyed on `is_owner`, not `owns`) |
| `is_view`, `view_like`, `view_targets`, `view_writes` | false / empty | a `T` holds no loans; never second-class |
| `reaches(from, to)` (the one-input rule's "can a place of type `from` hold a `to`") | a parameter is a leaf: it reaches only itself, and is reached from the types holding it | a returned `*const T` can come only from a view parameter whose target holds a `T`: safe code can't turn a `*const i64` into a `*const T` or back |
| `mixed` (an `Option`, `Result` or tuple holding an owner and a view) | a `T` without `Copy` counts as an owner | `Result<T, *i64>` is refused unless `T: Copy` |
| `size_align`, layouts | never asked (callers skip a type holding a parameter, `has_param`); returns (0, 1) | layout checks run per instance (§23.6) |

The argument that every instance is sound: an instance is the generic
tree with types substituted and a few nodes re-chosen (§23.6), so it has
the same places, moves, loans and views. Substituting a concrete type for
`T` can only make a type copy where the generic one moved (`owns` true to
false), and hold no loans where the generic held none: each makes the
generic check the stricter one, so every error the instance could have,
the generic body had. Three places where the checker picks a node by the
type are made to pick the stricter one at the definition: `==` on a `T`
is an `H::Equal` (its left side held while the right is evaluated), `<`
an `H::Order`, and `match` through a view binds a `T` payload by address,
as a `*const T` or `*T`, unless `T: Copy` (chapter 6's rule for owners);
the first two become a scalar `H::Binary` in a scalar instance, which
needs less. The binding's mode is written in the typed tree
(`hir::Pat::Bind(local, BindMode::Value | BindMode::Address)`, §23.15
D22), so lower.rs follows it instead of guessing it from the local's and
the payload's types: an instance with `T := box X` binds a `*const box
X` (the address of the box's slot), which the old guess (`by_address`,
lower.rs `bind_parts`, true only when the local is a pointer and the
payload isn't) would have loaded as the box itself. The rule for
lowering, from U on: **lowering may branch on one type, never on how two
types relate**; U2 audits lower.rs for any other place that does, and
makes each such decision explicit in the typed tree.

The one-input rule is the exception, where substitution can make an
instance's types reach more (in `fn get<T>(s: *const Stack<T>, k: *const
i64) -> *const T`, only `s` can hold a `T`; in `get<i64>`, `k` could too):
so a call's view sources (§9.5) are always the template's, computed from
the generic signature (types.rs `view_sources` through a new
`sources_of(prog, func)` that maps an instance to its template) by
borrow.rs at every call, by loans.rs `returned` in the body, and by the
instance recheck alike. The body was checked to return only a view of
`s`, and its instances are the same tree, so callers holding the result
as a loan of `s` alone is right for every instance.

**The instance recheck, differential** (§23.15 D19): a debug build of
klc (so the whole of `cargo test` in debug) checks every instance again
as if written by hand: check.rs's `FnChecker` in a *concrete mode*
checks the template's syntax tree with each parameter bound to its
concrete type (a parameter's name resolving to its argument, `Self` to
the instance), then own.rs and borrow.rs run on that tree. Any
diagnostic there is reported as an internal error, "klc bug: the instance
`f<i64>` fails a check its generic body passed: ...". Then the hand-like
tree is compared with the substituted generic one: node kinds, the types
of locals and expressions, and binding modes must agree, except for the
choices only a generic body makes, which are listed and checked for
validity instead: a binding the generic body made by address (its local
`*const P`/`*P`, `P` the payload's type) where the concrete check bound
otherwise; `H::Equal`/`H::Order`/`H::LayoutOf` before `normalize`; type
arguments on calls. A concrete error is exactly what a drift between
§23.3's predicates and check.rs, or an unsafe binding, would cause: an
`os.File` cloned, a raw slice compared, a `()` field, a binding mode the
lowering can't honour.

**Containers of owners, and values a body drops** (§23.15 D23).
`Stack<String>` moves Strings in (`push`) and out (`pop`, `take`);
`free(s.items)` frees the array and not the Strings in it, as `free` of a
`[dyn]String` does today: the code that knows the element type frees the
elements first (`while let Some(w) = s.pop() { free(w); }`), and
`--leak-check` reports what isn't. A generic body can't free a `T`, so it
gives its owners back rather than freeing them. Milestone D's decision
stands: a leak is a run-time matter (`--leak-check`), so a generic body
that drops a non-`Copy` `T` is not an error; it leaks for an owner
instance exactly as the same code written by hand for a String would (a
hand-written `pick(a: String, b: String) -> String { if b > a { b } else
{ a } }` leaks today too). Because the generic author can't add the
`free` the hand-written one could, klc warns (borrow.rs `Moves`, the
existing warnings' `Diag::warning`): a local, parameter or binding whose
type owns memory only through a parameter without `Copy` (`T`,
`Pair<T, i64>`, `Option<T>`) that may hold an unmoved value where it is
dropped (a `return` or the function's end, a reassignment of it, a `let`
run again in a loop), and such a value discarded by an expression
statement or overwritten in a place (`*p = v`, `xs[i] = v`):

```text warning
warning: `a` (a `T`) is dropped here without being moved
note: `T` isn't `Copy`, so for a `T` that owns memory (a String, a `[dyn]` array) this leaks
= help: return or store it, give it back to the caller, or require `T: Copy`
```

The warning needs one more dataflow beside `Moves`' "maybe moved": "maybe
not moved" (a path not moved on some path to the drop). A deep free,
generated per type as `clone`'s deep copy is, belongs to W (a `Drop`-like
trait, §23.13).

**Handlers** (`every`, `interrupt`): a handler may call generic functions.
check.rs `contexts`, which proves handlers don't allocate or wait, follows
a generic call into its generic body and counts what depends on the type
as the worst case: a `clone` of a `T` allocates, even with `T: Copy`, as
a `clone` of a scalar counts today (consistent, if stricter than needed).

### 23.5 The built-in generics (Q3)

- `Option<T>`, `Result<T, E>`, `[dyn]T`, `box T`, `box []T`, `[]T`,
  `[N]T`, `*T`, `*raw T`, tuples and `fn(T) -> U` may hold parameters,
  in signatures, fields and bodies. `Option<T>` in a body is interned
  like `Option<i64>` (`Enums::intern`), an abstract instance (§23.6),
  and becomes `Option<i64>` in an instance.
- `?`, `if let`, `while let`, let-else and the `Option`/`Result` methods
  work on them unchanged (check/option.rs builds `match`es, which don't
  depend on the payload's type); `unwrap` and `expect` of a `Result<_,
  E>` print the error, so they need `E: Debug`, as Rust's.
- `[N]T` needs a constant `N`: no const generics (§23.7).
- **`Option`, `Result` and Q2's `Range<T>`/`RangeInclusive<T>` stay
  built-in** (§23.15 D10): built-in generics with their own interning, not
  user templates. Their names, variants, tags and IR stay exactly as they
  are, so every recorded IR hash stays. `subst` (§23.6) re-interns them
  with substituted arguments. A `Range<T>` with a parameter `T` may be
  stored, passed and returned, but `for` over it is refused (U has no
  integer bound: "`for` over a `Range<T>` needs `T` to be an integer
  type, and a type parameter can't promise that"); its methods likewise.
  They could become a prelude's generic types after W, with the same
  layout and names; their methods would then be library functions instead
  of inline code, which changes the IR of every program using them, a
  decision to take then.
- Q2's C unions, bitfield structs and `packed(N)`: their operations
  (`==`, printing, `clone`, copying, storable or not) are whatever Q2
  makes check.rs decide, and the bounds follow through the shared
  predicates (§23.3). A generic union, a generic struct with bitfields or
  `packed(N)` are refused, as `#[repr]` on a generic struct is (§23.15
  D14).
- No methods on built-in types, generic or not (R's rule): `impl<T>
  [dyn]T` is R's error.

### 23.6 Monomorphization (Q4)

**Where.** In check.rs `check`, after own.rs, borrow.rs and loans.rs have
passed: `mono::instantiate` (src/mono.rs, new) turns the generic program
into one with only concrete functions and types, which lower.rs lowers as
today. Every consumer of `check` (`klc build`, `klc test`, `klc doc`'s
examples, the language server) gets the same diagnostics, the few that
monomorphization can give included.

**The typed tree at the definition.** `Type::Param(ParamId)` stands for a
parameter (types.rs; `ParamId` indexes the program's parameter table,
`Params`, which `Defs` carries for names and bounds). A generic struct or
enum is a *template* in the struct or enum table with its own parameters
(`StructDef::params`, `EnumDef::params`); `Name<args>` is an *instance*,
interned once per argument list by `Structs::instance(template, args)` /
`Enums::instance` (as `Enums::intern` interns `Option<i64>`) with the
fields substituted and `StructDef::inst = Some((template, args))`. An
instance whose arguments are the template's own parameters is the
template itself, so a template's fields refer to themselves as they do
today; one whose arguments hold a parameter is *abstract* and is never
laid out or lowered. A recursive instance (`Tree<i64>` holds `box
Tree<i64>`) reserves its id before its fields are substituted
(`Seg::reserve`). `Option`/`Result` (and Q2's ranges) keep their own
built-in interning; user instances use `inst`. Calls carry their type
arguments: `H::Call(FuncId, Vec<Type>, Vec<Expr>)`, `H::FuncRef(FuncId,
Vec<Type>)` (empty for a non-generic function), and
`size_of`/`align_of`/`offset_of` of a type holding a parameter is
`H::LayoutOf(op, Type, field)`, a constant only an instance knows.
Pattern bindings carry their mode (`Pat::Bind(local, BindMode)`, §23.4).
The name of an abstract instance (`Option<T>`, `Stack<T>`) is for
display only: two functions' `Option<T>` share a name and nothing may key
on it (`holds_file`'s "os.File" is a non-generic struct's name).

**One reachability walk** (§23.15 D26). lower.rs `lowered` (which
functions to lower: every non-method, non-test function, the tests in a
test build, the handlers, the top-level variables' values, and what they
reach, `Program::lazy`'s f64 library functions only when reached) moves
into mono.rs and is the walk that makes the instances; lower.rs reads its
result (`Program::reached`). The walk runs twice with the same code: from
the build's roots (what is lowered), and from the roots with the tests
added (what is instantiated, so that every consumer sees the same
diagnostics whether or not it builds the tests; an instance made only for
a test isn't lowered in a normal build, so no program's IR changes).

**The algorithm** (`mono::instantiate`):

1. A worklist (first in, first out; never a hash map's order, so the IR
   of a generic program is deterministic) of reached functions, from the
   roots.
2. Walking a function's tree, each `H::Call(g, targs, ..)` or
   `H::FuncRef(g, targs)` with non-empty `targs` becomes a call of the
   instance `(g, targs)`, interned in a table `(FuncId, Vec<Type>) ->
   FuncId` and appended to `funcs` when new (ids after every existing
   function, in the order first reached, so earlier functions keep
   theirs).
3. An instance is the generic `Func` cloned with every type substituted
   and its type-dependent nodes redone (`subst`):
   - `Type::Param(p)` by its argument; an abstract struct or enum by the
     instance of its substituted arguments (`Structs::instance`,
     `Enums::instance`), a tuple by `Structs::tuple` of its substituted
     elements, an `Option`/`Result`/range by `Enums::intern` (or Q2's
     equivalent) of its substituted arguments, recursively;
   - the ids inside nodes, not only in `ty`: `H::Variant(EnumId, ..)`,
     `H::StructLit`'s type, `H::Null`/`H::EmptyGrowable`'s types, the
     locals' types; patterns refer to variants by index on the
     scrutinee's enum, which substitution keeps;
   - its calls' type arguments, before step 2 applies to them;
   - these nodes re-chosen for the concrete type (`normalize`, sharing
     check.rs's own choosers): `H::Equal` of a scalar (integer, bool,
     f64, C-like enum, pointer, function value) becomes
     `H::Binary(Eq|Ne)`; `H::Order` of an integer or f64 becomes
     `H::Binary(Lt|Le|Gt|Ge)` (the sequences stay `H::Order`);
     `H::LayoutOf` becomes the integer, from types.rs `size_align` /
     `field_offsets` of the instance's type.
   Everything else (`Print`, `Clone`, `Take`, `Swap`, `Alloc`, `Index`,
   `ForEach`, `Variant`, `StructLit`, `Field`) is lowered by its one
   type, and pattern bindings by their written mode.
4. Templates (generic functions, generic structs and enums) and every
   instance stay in their tables, marked (`Func::inst`, `StructDef::inst`,
   `EnumDef::inst`); lower.rs skips templates and abstract instances and
   asserts that no `Type::Param` reaches it.

**Only what is used is emitted**: an instance exists only if a lowered
function, handler or top-level value reaches it (or a test, §above); a
generic function no one calls is checked but not lowered (like an unused
method, R4).

**Names, never parsed again** (§23.15 D16). An instance keeps its
template and arguments as fields (`Func::inst`, `StructDef::inst`,
`EnumDef::inst`); every name made of them comes from one function,
types.rs `type_name(t, defs, Form)`, with two forms:
- `Form::Shown`, for messages, hover, klc doc and DWARF *type* names:
  `Pair<i64, str>`, `Stack<geo.Point>`, `max<i64>`,
  `Stack<i64>.push`;
- `Form::Symbol`, for symbols and DWARF *function* names: no spaces, a
  space after `const`/`raw`/`box` written `:` (those words can't be names,
  so the form stays one-to-one), `, ` as `,`, ` -> ` as `->`:
  `Pair<i64,str>`, `*const:i64`, `fn(i64)->i64`.
Symbols, always quoted, are the template's symbol pieces (its key, which
has no `<`, parsed as `func_symbol` parses keys today) with the
arguments after the name: `"kl::max<i64>"`, `"kl.util::max<geo.Point>"`,
`"kl::Stack<i64>.push"`, `"kl.coll::Stack<i64>.push"`,
`"kl::Pair<i64,str>.map_a<String>"`. No other symbol has a `<`, so none
can collide. An instance struct's LLVM type is `%"struct.Stack<i64>"`
(lower.rs `struct_ty_name` quotes as `enum_ty_name` does). No code splits
an instance's name: the ~42 places that split names on `.` (lower/print.rs
`short`, names.rs `bare`, debuginfo's linkage rule, lsp*.rs, doc*.rs,
modules.rs, check.rs) take an instance's parts from its `inst`, and U4
audits them all with a test whose type argument is another module's type
(`coll.Stack<geo.Point>` through print, messages, hover, klc doc and
lldb). `print` of an instance shows the template's name without
arguments, as P shows any struct (`Stack { items: [1, 2] }`,
`Node(Leaf, 3, Leaf)`), which is also Rust's derived `Debug`.

**The limit on polymorphic recursion and expanding types** (§23.15 D11):
decided at the definition, so monomorphization always ends, by the
standard expansive-cycle test (ECMA-335 II.9.2, "finite instantiation
closure"; check/generic.rs `expansion`, run after every body is checked).
Its graph has a node per type parameter (of functions, `impl`s and
templates) and, for every place that gives a parameter `q` an argument
`a` (a generic call or function value; a method call, which gives an
`impl`'s parameters the receiver's arguments; a template written with
arguments in a template's fields or in a generic item's signature or
body), an edge `p -> q` for each parameter `p` occurring in `a`, marked
*growing* when `a` isn't `p` itself (`[1]T`, `Option<T>`, `Stack<T>`).
A program is refused only when a cycle of the graph has a growing edge;
the error is at a growing edge's site: "`f` gives `T` the type `[1]T` on
a path that comes back to `f`: each instance would need a bigger one,
without end", with a note at each place of the cycle and a help (keep the
type arguments the same around the cycle, or make the changing part a
value). This accepts every finite program the cruder "bare parameters
only in a cycle" rule refused (`f<T>` calling `g<Stack<T>>` calling
`f<i64>` resets through a closed type, so the cycle has no edge back into
`f.T`), and refuses `fn f<T>(x: T, n: i64) { if n > 0 { f.<[1]T>(...) } }`
and `struct N<T> { next: box N<[2]T> }`. A backstop at monomorphization,
for what the test can't bound (a chain of distinct functions nesting a
type deeper each time): a type argument nested more than 32 levels deep
or shown in more than 1024 bytes stops it with an error at the call, as
Rust's `type_length_limit`.

**Errors only an instance can show** (§23.15 D25). Two, both about a
number only the instance's types give:
- a type larger than 1 TiB (`check_size`'s limit): `struct Big<T> { a:
  [1000000]T }` is fine for `u8` and too large for `[1000000]i64`;
- `size_of(T)`, `align_of(T)`, `offset_of(...)` out of range for the
  integer type the context gives it (`let n: u8 = size_of(T)` is fine for
  `i64` and an error for a 300-byte `T`), since these are literal-like
  constants that take their expected integer type (check.rs
  `literal_like`, `int_literal`), as in non-generic code.
Each is reported at the generic location (the field's type, the
`size_of`), with notes naming the instance and the chain of calls that
made it ("in `fill<[300]u8>`, called from `main` at ..."), as Rust's
post-monomorphization errors. The language server shows them too: it
runs `check`, so `instantiate`, from the same roots. No other check waits
for an instance: over-alignment, storability and bounds are checked at
the call (§23.4, §23.7).

**DWARF and lldb.** An instance is a function like any other: its
`DISubprogram` is named in the symbol form, `max<i64>` or
`Pair<i64,str>.map_a<String>` (no spaces, so `b NAME` needs no quotes),
without a linkage name (as a module's functions), and its line table is
the generic body's lines, so a breakpoint on a line of `max` stops in
every instance (lldb makes one location per instance). An instance
struct is a `DW_TAG_structure_type` named in the shown form, `Stack<i64>`;
a generic enum's instance is a tagged union, which kl_lldb.py recognises
by its shape (`is_tagged`), so `Tree.Node(...)` shows as `Option` does.
lldb may strip what looks like template arguments in a function-name
lookup (the compile unit says C99): tests/debug/generics checks `b
max<i64>`, and if lldb doesn't find it, U4 finds the form it does
take (`breakpoint set -r '^max<i64>$'`, or `-n "max<i64>"`), the test
checks that form, and chapter 19 says it (U7). It also checks a line breakpoint in a generic
body hit by two instances, `bt`, and `frame variable` of a `Stack<i64>`
and a `Tree<i64>`.

**IR hashes.** A program without generic items has no templates, no
`Type::Param`, no call with type arguments: `instantiate` changes
nothing, the reachability walk is `lowered`'s, lower.rs skips nothing,
and its IR is byte-identical (tests/ir.sums, every recorded hash). U adds
no generic code to klc's libraries (§23.15 D12), so programs using them
keep their IR too. The explicit binding modes (§23.4) reproduce today's
`by_address` on every binding check.rs makes in non-generic code, so the
IR of every `match` stays.

### 23.7 What a generic item may not do in U, and the errors (Q5)

| Item | In U | The error says |
|---|---|---|
| `extern fn f<T>` | refused | "an `extern fn` can't be generic: C has no type parameters" |
| `export fn f<T>` | refused | "an `export fn` can't be generic: C calls one function by one name"; help: export a wrapper per type, `export fn sum_i64(...) { sum.<i64>(...) }` |
| `fn main<T>`, `test fn t<T>`, `#[intrinsic]` | refused | nothing could say which type: "`main` can't be generic", "a `test fn` can't be generic: write a test per type" |
| `interrupt`, `every` | no syntax for parameters | (they may call generic functions) |
| a generic method of a built-in type | refused (R's rule) | R's message |
| `impl<T> Stack<i64>`, `impl<A> Pair<A, A>`, an unused `impl` parameter | refused | "an `impl` of a generic type is written for all of it: `impl<T> Stack<T>`" |
| bounds on a struct's or enum's parameters | refused | "a struct's type parameters take no bounds: put them on the `impl` or function that needs them" (fix: remove) |
| `where` clauses | refused (parse) | "Kl writes bounds in the parameter list: `fn f<T: Ord>`" |
| an item or type parameter named like a bound (`struct Display`) | refused (§23.15 D24) | "`Display` is the name of a bound (a trait from milestone W on)" |
| top-level variables of a generic type | allowed for a concrete instance (`var S: Stack<i64> = Stack { items: [] };`), as any struct; no `let X<T>` | |
| `shared` | as today: only scalars and arrays of them, so no instance struct | |
| `#[repr(packed)]`, `#[repr(align(N))]`, Q2's `packed(N)` and bitfields on a generic struct; a generic union | refused (§23.15 D14) | "a generic struct can't take `#[repr(...)]`: its layout depends on its type arguments"; a non-generic `#[repr]` struct may be a type argument |
| `size_of(T)`, `align_of(T)`, `offset_of(Pair<T, i64>, b)` in a body | allowed, a constant per instance (its range checked per instance, §23.6) | |
| a parameter in an array length or a constant (`[size_of(T)]u8`) | refused | "an array's length can't depend on a type parameter: Kl has no const generics" |
| generic constants, default type arguments (`<T = i64>`), const generics (`[N]T` with a parameter `N`) | not in U | parse errors with a note |
| `for` over a `Range<T>` with a parameter `T` | refused (§23.5) | "... a type parameter can't promise an integer type" |
| an argument holding a parameter to a variadic C function | refused (§23.4) | "a `T` can't be passed to C's `...`: C's promotions depend on the type" |
| an over-aligned type argument (`#[repr(align(16))]`) | refused while the heap gives 8-byte alignment | "`V` is 16-aligned, and a type argument may be at most 8-aligned (a `[dyn]T` or `box T` of it would be misaligned on the heap)"; dropped when Q2's aligned heap allocation is on main (§23.15 D15) |
| a view as a type argument | refused (§23.4) | "`str` is a view, and a type parameter stands for a type that can be stored ..."; help: `String`, or write the function for `str` |
| `()` or `!` as a type argument | refused (§23.4) | "`()` holds nothing, so it can't be a type argument"; help: `Option<()>` and `Result<(), E>` accept it |

### 23.8 Modules, `klc doc`, the language server, `klc fmt` (Q6)

**Modules.** A generic item is `pub` or not like any other;
`util.max(a, b)`, `util.max.<i64>`, `coll.Stack<i64>`,
`coll.Stack.new()`, `use coll.{Stack}`. Its instances are made in the
one program klc compiles (every module is compiled every time, §11), once
per argument list whichever modules use it, named after the defining
module (`"kl.util::max<i64>"`). A type argument may be any module's
type, private ones included (the instance needs no access to its
insides). A `pub` generic function's signature can't show a private type
(the existing `private_in_public`); bounds are built-in names.
modules.rs's walker rewrites qualified names inside `.<...>` and in
generic headers; a parameter's name is never a key.

**Templates, never instances** (§23.15 D28): the language server and
`klc doc` show and enumerate generic items as written, never their
instances. Every enumeration of `funcs`, `structs` and `enums` in ide.rs,
lsp*.rs and doc*.rs skips instances (`inst.is_some()`): completion
(lsp.rs's list of every function), document and workspace symbols, the
outline, klc doc's type pages and search index; definition and
references of a use of an instance go to the template. A value's type is
shown as the instance (`Stack<i64>`), which is a type, not an item.

**`klc doc`.** Signatures as written, with their parameters and bounds:
`fn max<T: PartialOrd + Copy>(a: T, b: T) -> T`, `struct Stack<T>`, `enum
Tree<T>`; a type's methods grouped under each `impl` block's header when
it has bounds ("`impl<T: PartialOrd + Copy> Stack<T>`"); each bound
linked to the built-ins page, whose new group "Bounds" (doc_builtins.rs)
describes the eight: what each lets a body do, and what has it in words
taken from §23.3 (its tests check that each example type in the text
does or doesn't satisfy the bound, through `satisfies`, so the text
can't drift from the code). The language server's hover uses the same
entries.

**The language server.**
- Hover: on a generic item's name, its signature with parameters and
  bounds; on a type parameter, "`T: PartialOrd`, a type parameter of
  `max`" (or "of `impl<T> Stack<T>`"); on a call, the signature and the
  type arguments the call gives, "`T = i64`" (the checker records them,
  `ide::inst`); on a value of an instance, `Stack<i64>`.
- Completion: type parameters among the type names inside their item;
  the eight bounds after `T:` or `+` in a parameter list; after `s.` on a
  `Stack<T>`, its fields with substituted types and the methods whose
  `impl` bounds the arguments satisfy; nothing after `x.` on an `x: T` (a
  `T` has no fields or methods in U; W's trait methods will show there).
- Definition and references: a type parameter's uses in its item; an
  instance's uses go to the generic item (calls carry the generic
  function's id).
- Rename (lsp_rename.rs): a type parameter, within its item (its function,
  or its `impl` block and every method in it); refused on a clash with a
  name the item sees, as for locals, or with a bound's name. Generic
  items rename as before.
- Signature help: `max<T: PartialOrd + Copy>(a: T, b: T) -> T`, the
  parameter under the cursor marked as today.
- Quick fixes (lsp_fix.rs, from the checker's `Diag::fix`): a missing
  bound is added where the parameter is declared (`T` to `T: PartialEq`,
  `T: Copy` to `T: Copy + PartialEq`), in the function's list or the
  `impl`'s; Rust's `f::<T>(...)` becomes `f.<T>(...)`; bounds on a
  struct's parameter are removed.

**A missing bound reads** (check/generic.rs `require`):

```text error
error: `==` on two values of type `T` needs `T: PartialEq`
note: `T` is declared here, with no bounds
= note: a generic function may do with a `T` only what its bounds allow, so that every type its callers give works
= help: add the bound: `fn find<T: PartialEq>`
```

with the quick fix; the operation names itself (`print`, `clone`, `<`,
`assert_eq`, "using `x` again after it moved": for the last, the note
says that a `T` without `Copy` may own memory, and the help offers `T:
Copy` or `clone(x)` with `T: Clone`). A bound a caller's type lacks
gives the shared predicate's own reason, as the operation would for that
type:

```text error
error: `f64` isn't `Ord`, which `sort` needs of `T`
note: the bound is here
= note: an f64 may be NaN, which isn't ordered against anything: f64 is `PartialOrd` only
```

and "`String` isn't `Copy`: it owns memory, so it moves", "`os.File`
isn't `Clone`: a copy would have the same file descriptor, closed
twice", "`R` isn't `PartialEq`: comparing it reads through a raw slice,
which needs `unsafe`"; a caller's own parameter lacking it, "`T` isn't
`Ord`, which `sort` needs: `T` has the bounds `PartialOrd`" with the fix
adding `Ord` to the caller's `T`. An `impl`'s bounds at a method call:
"`Stack<String>.largest` needs `String: Copy` (its `impl` is for `T:
PartialOrd + Copy`)", with a note at the `impl`'s bounds.

**`klc fmt`** works on tokens (§17): the parser marks the new `<`/`>`
roles (`Role::AngleOpen`, as for `Option<T>` today) in parameter lists,
`impl<...>` and `.<...>`, and fmt_tests.rs round-trips every form of
§23.2.

**Editors.** VS Code and Vim colour the bounds' names as types, `impl<`
as `impl`; the extension goes to 0.6.0, its README's changelog says so.
The guide's HTML highlighter likewise.

### 23.9 The cost (Q7)

- **The checker** checks each generic body once, whatever the number of
  instances (unlike C++ templates); inference is per call, linear in the
  size of the parameter types; the expansion test is a graph walk over
  type parameters. (Debug builds of klc also recheck every instance,
  §23.4; release builds don't.)
- **Monomorphization** copies a function's typed tree per instance: time
  and memory linear in instances × body size, small beside LLVM, but
  memory is tight for klc on the board, so it is measured.
- **LLVM and the code** grow with the instances, as if each were written
  by hand: `max<i64>` and `max<u8>` are two functions. That is the price
  of monomorphization (Rust's and C++'s), paid only for what is used. On
  the board, where klc's own run is about 13 s for `hello`, most of it in
  LLVM, a program's build time grows with its instances' total size. U
  doesn't merge instances whose code is the same (LLVM's MergeFunctions
  could; turning it on would change the IR of every program, so not in
  U).
- **Measured in U5** (§23.12): tests/run/generics_many.kl (one generic
  function and struct used at 30 types) against the same program written
  out by hand: the IR's size, `klc build` time and peak memory (RSS) on
  the PC at -O0 and -O2, and the `.text` size on x86-64 and
  klausscpu-linux, recorded in this section's status; board-native.sh
  builds it so the board's time and memory can be read off its run.

### 23.10 What changes, file by file

| File | Change |
|---|---|
| src/ast.rs | `GenericParam { name, bounds: Vec<Ident>, span }`; `generics` on `FnDecl`, `StructDecl`, `EnumDecl`; `MethodDecl::generics` (the `impl`'s) and `MethodDecl::args` (the type's arguments as written); `ExprKind::TypeArgs(Box<Expr>, Vec<TypeExpr>)`; `Module::impls` entries keep their parameter lists (lsp_rename.rs reads them) |
| src/lexer.rs | nothing (`.`, `<`, `>`, `>>` splitting, `+`, `:` exist) |
| src/parser.rs | `generic_params` after `fn`/`struct`/`enum` names and `impl`; `at_contextual_item` accepts `impl <`; `impl_decl`: the generic form (no `Self` substitution, the type's arguments); `fn_decl_in`: the receiver's type with the `impl`'s parameters (`*const Stack<T>`); `postfix`: `.<...>`; `type_expr_in`: the cast rule (§23.2); the `::<` and `where` messages; roles for fmt; `sync_item` for `fn NAME<` |
| src/fmt.rs, src/fmt_tests.rs | spacing for the new roles; round trips |
| src/modules.rs | the walker visits `TypeArgs` types and generic headers; method keys unchanged (`Stack::push`, `coll.Stack::push`); no splitting of instance names |
| src/types.rs | `Type::Param(ParamId)`; `ParamDef { name, bounds, span, of }`, `Params`; `Bound`, `Bounds` (a bit set with the implications); `StructDef::params`/`inst`, `EnumDef::params`/`inst`; `Structs::instance`, `Enums::instance`, `Seg::reserve`; `subst`, `has_param`; `Defs::params`; `type_name(t, defs, Form)`; the answers of §23.4 in `owns`, `view_targets`, `view_like`, `view_writes`, `reaches`, `size_align`, `compares_f64`, `has_f64`, `has_repr`; a new `compares_raw` (a raw slice compared by value at any depth) |
| src/names.rs | `Globals::params`; `resolve_type` with a parameter scope (and `Self` of a generic `impl`); `TypeExprKind::Generic` for user templates (arity, "takes no type arguments" without the old "Kl has no generics" note); `collect`: parameters in step 1, template fields in step 2 with their scope, instances made before the fields were known filled after step 2b (`pending_insts`), step 3 over templates and instances, signatures in step 4 with the function's scope (the `impl`'s parameters, then its own); `FnSig::generics`; `method_name` for generic `impl`s (the argument check, unused parameters); `template_of` (an instance's template; `owner_of` unchanged); parameter-name clashes and the eight reserved bound names (`reserved_names`); the refusals of §23.7 in `c_signature`, `test_signature`, `main_result`, `packed_fields` and the attributes (and Q2's unions, bitfields, `packed(N)`) |
| src/check.rs | `FnChecker::tparams` (the scope) and the concrete mode of the recheck (a parameter resolving to its argument); `call`, `named_call`, `assoc_call`, `method_call`, `method_value`, `variant`, `struct_lit`, `field_access`, `match_expr`/`pattern` through instances and templates; `pattern` writes each binding's `BindMode` where `view_of` decides it; `expr_into` split into `expr` + `fit`; `equality`, `binary`, `order_seqs`, `memory_builtin` (`clone`; `free` of a `T` refused), `named_call`'s `print`/`format`/`os.eprint` and `append`, `assert_call`: each asks its check/ops.rs predicate (for concrete operands, giving today's messages unchanged; for a parameter, the bound); `equality` refuses a raw slice compared by value at any depth outside `unsafe` (M1); a parameter's operands give `H::Equal`/`H::Order`; `cast` (none to or from `T`), `layout` (`H::LayoutOf`; none in a length), `for_loop` (by value needs `Copy`, through the existing owner rule; no `for` over a `Range<T>` of a parameter), no field, method or `match` on a `T`; variadic C calls; `contexts` follows generic calls; `private_in_public` with generic signatures; the generic-call edges recorded for `expansion`; the drop warning's discarded values |
| src/check/ops.rs (new) | the shared predicates: `copies`, `clonable`, `comparable`, `orderable`, `printable_inside`, `printable_top`, `storable_arg`, each returning the reason a type fails (the message check.rs gives today) and asking a parameter's bounds |
| src/check/generic.rs (new) | `infer` and `unify`, `fit`, `satisfies` (the predicates per bound), `require` (missing-bound diagnostics and fixes), `type_arg_ok`, `expansion`, instance-aware lookups of methods and variants with `impl` bounds |
| src/check/option.rs | `unwrap`/`expect` of a `Result<_, E>` with a parameter in `E` need `E: Debug` |
| src/check/coverage.rs | exhaustiveness on instances of generic enums (the template's variants, the instance's payload types); a column of a parameter's type admits only `_` and names (built on Q2's version of the file) |
| src/check/tuples.rs, src/check/convert.rs | tuples holding parameters (interned abstract, re-interned by `subst`); no `as` to or from a `T` |
| src/hir.rs | `Call(FuncId, Vec<Type>, Vec<Expr>)`, `FuncRef(FuncId, Vec<Type>)`, `LayoutOf(LayoutOp, Type, Option<usize>)`; `Pat::Bind(LocalId, BindMode)`; `Func::tparams`, `Func::inst`; `Program::params`, `Program::reached` |
| src/own.rs, src/borrow.rs, src/loans.rs | the new shapes in the walkers (`LayoutOf` a constant, no event); a call's view sources (borrow.rs at `H::Call`, loans.rs `returned`) through `sources_of`, the template's signature for an instance (§23.4); borrow.rs `Moves`: the "maybe not moved" dataflow and the drop warning (§23.4); nothing else: the parameter answers come from types.rs |
| src/mono.rs (new) | the reachability walk (moved from lower.rs `lowered`), `instantiate`, `subst` of a function (types, ids in nodes, re-interning), `normalize`, the limits, the instance errors, the debug-build differential `recheck` |
| src/lower.rs | reads `Program::reached` instead of computing `lowered`; `bind_parts` follows `BindMode`; the audit of decisions taken from two types (§23.4); `func_symbol` and `struct_ty_name` for instances (from `inst`, through `type_name`); templates and abstract instances skipped in the type definitions and `LlLayouts`; `Call`/`FuncRef` shapes; an assertion that no `Type::Param` is lowered |
| src/lower/print.rs | an instance's name from its template (`short` never splits an instance's name); nothing else (printing sees concrete types) |
| src/cabi.rs | nothing beyond the shapes (an instance struct crosses to C as any struct of C types) |
| src/debuginfo.rs | instance subprograms named in the symbol form, without linkage names; instance types in the shown form |
| editors/vscode/lldb/kl_lldb.py | nothing expected (structs by default, tagged unions by shape); tests/debug/generics proves it |
| src/ide.rs | `Def::Param(ParamId)`, `Sig::generics`, `ide::inst` (a call's type arguments), the parameter table in `Index`; instances skipped in every enumeration |
| src/lsp.rs, src/lsp_sig.rs, src/lsp_rename.rs, src/lsp_fix.rs | §23.8; instances skipped in completion and symbols |
| src/doc.rs, src/doc_html.rs, src/doc_builtins.rs | generic headers in `fn_sig` and the type pages, `impl` headers with bounds, the "Bounds" group; instances never listed |
| src/driver.rs | nothing (`instantiate` runs inside `check`) |
| editors/vim, editors/vscode/syntaxes, package.json, README | grammars; 0.6.0 |
| docs | the guide's new chapter 10 "Generics" (later chapters renumbered, as R, O and P did: in U7, the last commit, after main with Q2 is merged, with doc_builtins.rs's `18-reference.md` path, the README's and the chapters' cross-links updated); in today's numbering, chapters 6 (ownership of a `T`, the drop warning), 8 (generic `impl`s), 9 (Option and Result in generic code), 13 (generic functions can't be `export fn`: a wrapper per type), 18 (syntax, items, a "Generics" section with §23.3's meanings and how they differ from Rust's, the errors, Known limitations) and 19 (the editor, lldb's names); README "Generics (U)"; this section's status; OPEN_ITEMS |

### 23.11 Tests

Each run test on x86-64 (-O0, -O2, `-g`, checked), built for
klausscpu-linux (normal and checked), and on bare metal on klausscc where
its targets allow; each fail test with the full messages (`// error:`,
`// no-error:`, `// warning:`).

- tests/run: generics_basic (`max`, `swap`, `find`; explicit and inferred
  arguments, from arguments, from the expected type, from deferred
  arguments in either order; integer literals, nested generic calls;
  generic function values and higher-order calls; a generic function
  calling another; recursion with the same arguments; a recursion that
  resets through a fixed type, which the expansion test accepts),
  generics_structs (`Pair`, `Stack` with two `impl` blocks and their
  bounds, `Self`, associated functions, a method with its own parameter,
  `Idx<T>` with an unused parameter, printing and `==` of instances),
  generics_enums (`Tree<T>` through boxes, `Either`, `match` on instances,
  a generic enum's `impl`), generics_bind (a `match` through a view, and
  `if let` through a `*const Option<T>`, at `T` of every kind: `i64`, a
  `box i64` (`Tree<box i64>` walked through a view: the review's B1),
  `[dyn]i64`, String, `box []i64`, a struct, an enum; run under
  `--checked`), generics_owners (`Stack<String>`, `box T`, `take`/`swap`
  of a `T`, `clone` with `T: Clone`, freeing elements by hand; clean
  under `--leak-check`), generics_bounds (every bound's operations at
  every kind of type that has it: f64's `PartialOrd`, String's `Ord`,
  arrays' `Eq`, structs' `PartialEq`, `Copy` structs; NaN under
  `PartialEq`, normalised to the scalar and the aggregate `==`),
  generics_option (`?`, `if let`, let-else, `unwrap` with `E: Debug` in
  generic code), generics_layout (`size_of(T)`, `align_of`,
  `offset_of(Pair<T, u8>, b)` per instance), generics_every (an `every`
  handler and an interrupt handler on bare metal calling generic code),
  generics_many (30 instances; the cost measurement), generics_names (a
  module's type as a type argument, `coll.Stack<geo.Point>`, printed and
  in a panic's message), generics_modules/ (a generic module used from
  the program and from another module, the same instance from both, a
  private type as an argument).
- tests/fail: generics_syntax (`where`, `::<`, missing `>`, `.<` with
  nothing after, type arguments in patterns and struct literals, default
  arguments; and tests/run's castlt-style `as []raw u8 <` still
  comparing), generics_decl (bounds on a struct's parameter, unknown
  bounds with "did you mean", duplicate and clashing parameter names,
  items and parameters named like a bound, `impl<T> Stack<i64>`, unused
  `impl` parameters, `#[repr]` on a generic struct, generic
  `extern`/`export`/`main`/`test fn`/intrinsic, an expanding type, a
  template containing itself by value), generics_bounds (each operation
  without its bound, with the fix's text; unmet bounds at calls: f64
  `Ord`, String `Copy`, `os.File` `Clone`, a struct holding a raw slice
  `PartialEq`, a caller's parameter; an `impl`'s bounds at a method
  call), generics_ownership (a `T` used after a move, moved out of
  `xs[i]`, out of a view, bound by value in `for`; `free` of a `T`;
  `Result<T, *i64>`; each passing with `T: Copy` in a `// no-error`
  twin), generics_drop (the drop warning: a parameter, a local, a binding,
  a discarded result, `*p = v`; none with `T: Copy`, none for a value
  returned or stored), generics_infer (can't infer, from a deferred
  argument too; `!` giving nothing; the wrong number of type arguments;
  `str`, `*i64`, `Option<str>`, `()`, `!` and an over-aligned struct as
  arguments; `id(())`, `Stack<()>`), generics_recursion (direct, mutual,
  through a function value, through a method; each growing), generics_size
  (the instance that is too large, and `let n: u8 = size_of(T)` at a
  300-byte `T`, each with its chain of notes), generics_private/ (a
  module's private generic function and method), raw_eq_nested (the
  review's raw_eq.kl: `==` on a struct and an `Option` holding a raw slice
  needs `unsafe`, M1).
- tests/lsp/generics: hover (a generic function, a call with `T = i64`,
  a type parameter, an instance's value), completion (bounds, parameters
  as types, `s.` on a `Stack<T>` with and without the `impl`'s bounds,
  nothing on a `T`, no instance in the list of functions), document
  symbols without instances, definition and references of a parameter
  and of an instance's use, rename of a parameter and its refusal,
  signature help, the add-bound and `::<` quick fixes.
- tests/debug/generics (lldb): `b max<i64>` (or the documented form), a
  line breakpoint in a generic body hit by two instances, `bt`, `frame
  variable` of a `Stack<i64>` and a `Tree<i64>`, and a
  `Stack<geo.Point>`'s name.
- src/fmt_tests.rs: every form of §23.2; `cargo test`'s check that every
  .kl file and guide fence is formatted covers the new tests.
- klc doc: a generic module's page (tests/doc), with no instance on it,
  and a doc comment's example using generics under `klc test --doc`; the
  "Bounds" group's examples checked through `satisfies`.
- Unit tests: `unify` (deferral, `!`), each check/ops.rs predicate against
  the operation's acceptance on a list of types (`satisfies(t, B)` exactly
  when the operation compiles on a `t`), the expansion test's graph
  (accepting the resetting cycle, refusing the growing one), `type_name`
  in both forms (one-to-one on a list of types), `func_symbol` of
  instances, `Structs::instance` (identity, recursion, interning), the
  determinism of instance order.
- The debug-build differential recheck (§23.4) runs on every program of
  the suite.
- tests/ir.sums: every recorded hash unchanged (the binding modes and the
  one reachability walk included); the new programs added.
- tests/board-native.sh: generics_basic, generics_structs and
  generics_many in the board's kit (its counts stay derived).

### 23.12 The steps

Each builds and passes `cargo test` (debug and release) and
editors/vscode-test.

- **U1, declarations**: ast, parser (every form of §23.2), fmt and its
  tests; types.rs (`Type::Param`, `Params`, bounds, templates and
  instances, `type_name`); names.rs (scopes, templates, instances, the
  refusals of §23.7, the reserved names, signatures); the HIR shapes
  (`Call`/`FuncRef` with empty type arguments everywhere). A body using a
  generic item gets "generic code is checked from U3 on" until U3.
  Tests: generics_syntax, generics_decl, fmt.
- **The merge point.** U2 onward touch check.rs's patterns, coverage.rs,
  lower.rs's match lowering and (U7) the guide, which Q2 is changing.
  Before U2, main is merged into `generics` once Q2 is merged into main
  (Q2's ranges, `x @ p`, `..`, unions, bitfields and varargs come with
  it). If Q2 isn't merged when U1 is done, the builder stops and reports
  to the supervisor rather than building U2 on the old files.
- **U2, explicit decisions and shared predicates** (refactors; the IR of
  every program unchanged): `BindMode` in `Pat::Bind`, written by
  check.rs and followed by lower.rs; the audit of lower.rs for decisions
  taken from two types; the reachability walk moved into mono.rs (doing
  no instantiation yet); check/ops.rs with every operation of check.rs
  calling its predicate (messages unchanged), and `equality`'s nested
  raw-slice rule (M1; raw_eq_nested). Any corpus program the raw-slice
  rule refuses is listed in the status (none expected).
- **U3, the checker**: check.rs and check/generic.rs (bodies against
  their bounds, calls, inference, bound satisfaction through the
  predicates, methods and variants of instances, `Self`, missing-bound
  errors with fixes, `expansion`), check/option.rs, coverage.rs,
  tuples.rs, convert.rs, own.rs/borrow.rs/loans.rs on generic trees with
  the drop warning, `contexts`. Generic programs check but aren't lowered
  yet ("... from U4 on"). Tests: the other fail tests.
- **U4, monomorphization and code**: mono.rs, lower.rs, lower/print.rs,
  debuginfo.rs, the differential recheck, the audit of name splitting;
  the run tests on every target, tests/debug/generics, tests/ir.sums.
- **U5, tools and the cost**: ide.rs, the language server (§23.8), klc
  doc and doc_builtins.rs; tests/lsp/generics, the doc tests; the cost
  measurement (§23.9).
- **U6, editors**: the grammars, VS Code 0.6.0.
- **U7, docs and kits**: the guide's chapters, then the new chapter 10
  and the renumbering as the last commit (after merging main again if it
  moved); README, this section's status, OPEN_ITEMS; board-native.sh;
  the five board kits built from a clean tree.

Then the independent review of the built milestone, and its fixes (U8
on).

### 23.13 W, sketched: the bounds become traits

W adds `trait Name { fn m(self, ...) -> R; }`, `impl Name for Type {
... }`, bounds naming user traits, and `#[derive(...)]`. Its prelude
declares U's eight bounds as traits, in Rust's shape (the names U
reserved):

```kl
trait Clone { fn clone(self) -> Self; }
trait Copy: Clone {}
trait PartialEq { fn eq(self, other: *const Self) -> bool; }
trait Eq: PartialEq {}
trait PartialOrd: PartialEq { fn lt(self, other: *const Self) -> bool; ... }
trait Ord: Eq + PartialOrd {}
trait Debug { ... }
trait Display { ... }
```

with built-in implementations for exactly the types U's shared
predicates accept (check/ops.rs, the same functions), whose methods are
the operations U lowers (`==` as `H::Binary`/`H::Equal`, `<`, `clone`,
the printing functions). So for every program written for U:

- each bound it names is a trait of the same name, with the same
  supertraits as U's implications;
- each type it gives a bound has the trait (the built-in implementations
  are U's predicates' answers), so every call still satisfies its bounds;
- each operation its generic bodies use on a `T` is the trait method its
  bound brings, resolved at monomorphization to the built-in
  implementation, which is the code U generates: the IR stays the same.

What W adds on top changes no U program: user traits and their bounds;
user implementations of the prelude's traits for user types (`impl
Display for Point` replacing P's printing of `Point`; `#[derive(PartialOrd,
Ord)]` ordering a struct or enum by its fields, which then satisfies
`Ord`); methods on bounded parameters (a user trait's, and the prelude
traits' methods called by name, `x.eq(&y)`). A type that has a bound in
U keeps it in W, because W's built-in implementations are U's predicates;
types that never had one (an `os.File` isn't `Clone`, a struct holding a
raw slice isn't `PartialEq`) stay without it, as Rust's resource types
aren't `Clone`. `Copy` stays structural (an auto trait: a type is `Copy`
when it owns nothing, as Kl has always copied), since Kl never needed
`derive(Copy)`. **Equality on structs and enums stays automatic** in W
(U's `PartialEq`: Kl's `==` has compared structs and enums by content
since 2026-11-21), so W's `derive` is about ordering; a
`#[derive(PartialEq)]` may be accepted as a no-op for Rust habits. A
deep drop (Rust's `Drop`, a trait whose method a `T` without `Copy` can
be given back to, generated per type as `clone` is) belongs to W, and
with it a generic body could dispose of a `T` (§23.4). W may also allow a
*static* `str` as a type argument (a `str` stored only when static, §9.2,
checked at the call as a field store is), which U doesn't (§23.4).
Monomorphization stays W's strategy (no `dyn Trait` in W).

(W's design, §25, builds on this sketch and corrects it where it was
wrong: §25.3 lists each correction.)

### 23.14 Invariants for a reviewer to attack

1. A generic body that passes check.rs, own.rs and borrow.rs gives, for
   every type arguments satisfying its bounds and §23.4's storable rule,
   an instance that check.rs, own.rs and borrow.rs accept as if written
   by hand, and whose code does what the generic body says (the
   debug-build differential recheck).
2. Which types have a bound is decided only by check/ops.rs's
   predicates, the same functions check.rs's operations call: no second
   table exists.
3. No view, `()`, `!`, or over-aligned type ever becomes a type
   argument, whether written, inferred, or passed down through another
   generic call.
4. Monomorphization ends for every program the expansion test accepts,
   and makes each `(function, arguments)` once, in a deterministic order.
5. No `Type::Param` and no abstract instance reaches lower.rs; every
   instance a lowered function calls is lowered; one walk decides both.
6. Lowering branches on one type at a time, never on how two types
   relate; every such decision is written in the typed tree (binding
   modes).
7. The IR of every program without generic items is unchanged
   (tests/ir.sums).
8. Symbols and debug names of instances are unique, have no spaces, are
   made by `type_name` from structured parts and never parsed back, and
   can't meet a non-generic function's.
9. A call's view sources (§9.5) are the same set (the template's) when
   the borrow checker looks at the call, when loans.rs checks the
   callee's return, and in the instance recheck; a body can't make a view
   of a `T` from a view of a type not holding `T` without `unsafe`.
10. A missing bound is reported at the operation needing it with a fix
    that compiles, an unmet bound at the call, and only the two numeric
    errors of §23.6 at an instance.
11. The language server and klc doc never list an instance as an item.

### 23.15 Decisions (decided by Claude, approved by Graham on 2026-11-25)

- **D1. The eight bounds, each required for its operation**, even those
  almost every type has (`Clone`, `PartialEq`, `Debug`, `Display`).
  Rust's model: a body does with `T` only what its bounds say. A
  requirement can be dropped later without breaking a program, never
  added; and in W each bound is the trait whose method the operation is,
  so a U body with its bounds is a W body. The cost is writing `T:
  PartialEq` where most types have it; the missing-bound error has a
  quick fix. `Eq` and `Ord` add no operation in U but exclude f64, which
  matters for sorting and searching (Rust's reason). Not `Default`,
  `Hash`, numeric or integer bounds (§23.3). Which types have each bound:
  D20.
- **D2. `.<...>` for explicit type arguments**: Kl writes Rust's `::` as
  `.` (`E.from_int`, `module.f`), so Rust's `::<` is `.<`, and it is
  unambiguous (`.` was never followed by `<`). The alternatives: Rust's
  `::<` would be the only `::` in Kl's source; `f<i64>(x)` reads as two
  comparisons.
- **D3. No `where` clauses in U**: every U bound is on a parameter, where
  the list says it; `where` earns its place with bounds on other types
  (`Option<T>: Debug`), which need W's traits. W may add it.
- **D4. No bounds on a struct's or enum's parameters**: Rust allows them
  but its guidelines advise against them, since every mention of the type
  must then repeat them; Kl's bounds belong to the code that needs the
  operations (`impl<T: Ord> Stack<T>`).
- **D5. Type arguments are storable types, never views** (§23.4): a body
  checked once may store its `T`; Kl's views are second-class and its
  one-input rule already refuses most generic code over views. Views of
  `T` are fine. `str` as a static str is a planned relaxation (W or
  later, §23.13); general view parameters a harder one.
- **D6. A `T` without `Copy` is treated as an owner** (moves), with no
  fields, methods, `free`, `match` or `as`: Rust's rule for an unbounded
  `T`, and the one under which a single check covers Strings and integers
  alike. What it drops leaks, as hand-written code would: D23.
- **D7. `Self` in a generic `impl` is resolved, not substituted**: R's
  token substitution can't turn one `Self` into `Stack<T>` in a type and
  `Stack.<T>` in an expression. Non-generic `impl`s keep R's substitution,
  so R's behaviour and tests stay.
- **D8. Inference from the arguments, then the expected type, then the
  arguments that need context** (§23.2): the arguments decide, the
  context fills in what they leave open (`Stack.new()`), and arguments
  that need a type (literals, `None`, `Stack.new()`, a bare generic
  function) follow both, so their order doesn't matter; `!` gives no
  information. Local to the call, no global inference, as Kl's checker
  is; no integer inference variables.
- **D9. Monomorphization on the typed tree after the ownership checks**:
  the checks run once on the generic tree (the brief's "checked once"),
  instances are copies with types filled in and three node kinds
  re-chosen; lower.rs stays almost untouched, but follows decisions
  written in the tree rather than inferring them (D22). The alternative,
  checking each instance from the syntax tree again in release builds,
  would check per instance and could report errors inside generic bodies
  for one caller's types (the debug recheck does it as a test, D19).
- **D10. `Option`, `Result` and Q2's `Range`/`RangeInclusive` stay
  built-in generics** with their own interning, not user templates:
  every recorded IR hash stays. `for` over a `Range<T>` with a parameter
  `T` is refused (no integer bound in U). Making them library types is a
  separate, IR-changing decision (after W).
- **D11. Polymorphic recursion and expanding types refused at the
  definition by the expansive-cycle test** (ECMA-335's finite
  instantiation closure, over type parameters): exact, as cheap as a
  cruder rule, and the error is the generic code's, found once, never a
  caller's surprise. A size and nesting backstop remains for chains the
  test can't bound.
- **D12. No generic code in klc's libraries in U**: every existing
  program keeps its IR, and U's tests carry the examples. Library generics
  (a `sort`, a growable `Vec`-like type, `[dyn]` helpers such as a pop)
  are a follow-up for OPEN_ITEMS.
- **D13. An `impl` of a generic type covers all of it**
  (`impl<T> Stack<T>`), possibly with bounds, never one instance
  (`impl Stack<i64>`): methods are found by (template, name) and need no
  overlap rules.
- **D14. No layout attributes on generic types**: no `#[repr(packed)]`,
  `#[repr(align(N))]`, Q2's `packed(N)` or bitfields on a generic struct,
  and no generic union: packed fields must be plain data, a union's
  members and a bitfield's widths known, and C layouts fixed, when the
  type is declared. Such non-generic types may be type arguments, as the
  shared predicates allow.
- **D15. Over-aligned type arguments are refused while the heap gives 8
  bytes** (one rule at the call, instead of an error inside an instance);
  the rule goes when Q2's aligned allocation is on main.
- **D16. Instances' names show their arguments, from one function,
  never parsed back**: `max<i64>`, `Stack<i64>.push` in messages and
  hover; in symbols and DWARF function names without spaces
  (`Pair<i64,str>.map_a<String>`, `*const:i64`), so lldb's `b` and tools
  that split on white space take them whole; `print` of an instance shows
  its template's name (Rust's derived `Debug`). An instance's template
  and arguments are fields, so no code splits its name.
- **D17. The guide gets a chapter of its own** (10, "Generics", after
  Option and Result, the built-in generics), later chapters renumbered as
  R, O and P did: in U7, as the last commit, after main (with Q2) is
  merged in, so the renumbering never meets Q2's edits.
- **D18. A parameter is a leaf for the one-input rule**: a view of a
  `T` comes only from a parameter holding a `T`, so `fn get<T>(s:
  *const Stack<T>, k: *const i64) -> *const T` has one source and is
  allowed, as its instances for `String` would be by hand; the sources are
  the template's everywhere (§23.4), not each instance's, which could
  differ (`get<i64>`). The alternative, a parameter reaching every type,
  would refuse such lookups for all `T` because of one instance.
- **D19. The instance recheck is differential and runs in debug builds
  only**: each instance is type-checked by check.rs with its concrete
  types (a concrete mode of `FnChecker`), then own.rs and borrow.rs; any
  diagnostic, or a typed tree differing from the substituted generic one
  beyond the listed generic-only choices, is a klc bug. It catches what
  own and borrow alone couldn't (a binding mode the lowering can't
  honour, a predicate drifting from check.rs), and costs release builds
  nothing.
- **D20. Which types have a bound comes from check.rs's own predicates**
  (check/ops.rs: one shared predicate per operation, used by the
  operation for concrete operands and by `satisfies` for type
  arguments), never from a hand-written table: the tables can't drift,
  and Q2's and W's new types get their bounds where their operations are
  decided. §23.3 describes what the predicates give today, for
  orientation only.
- **D21. `()` is refused as a type argument**: Kl refuses `()` as a
  parameter, field, element, box target and variant value, all of which
  a generic body may make of a `T`; making `()` a zero-sized storable type
  everywhere is a feature of its own. `Option<()>` and `Result<(), E>`
  keep their exception.
- **D22. Binding modes are explicit in the typed tree**
  (`BindMode::Value | Address`), and lowering branches on one type at a
  time, never on how two types relate: an instance can relate types
  (`*const box X` to `box X`) that non-generic code never does, and
  today's `by_address` guess would load a box where its slot was meant.
  The mode reproduces the guess on every binding check.rs makes today, so
  no IR changes.
- **D23. A generic body dropping a non-`Copy` `T` leaks, with a warning,
  not an error**: milestone D made leaks a run-time check
  (`--leak-check`), and a generic body leaks exactly what the same code
  written by hand for a String does. Since a generic author can't add the
  `free` a hand-written one could, klc warns where such a value is
  dropped unmoved, discarded or overwritten. Deep drop is W's (a
  `Drop`-like trait).
- **D24. The eight bound names are reserved in U** as item, module and
  type-parameter names: W's prelude traits would clash with them, and a
  restriction can be added only before programs depend on its absence.
  No corpus program uses them.
- **D25. `size_of(T)`, `align_of(T)` and `offset_of` keep their
  literal-like typing** (they take the expected integer type, as in
  non-generic code), so their range is checked per instance and reported
  at the instance with the generic location; with the 1 TiB size, the
  only errors that wait for an instance. Typing them as i64 in generic
  code instead would make `size_of` behave differently in generic and
  non-generic code.
- **D26. One reachability walk** (lower.rs `lowered`, moved into
  mono.rs) decides what is instantiated and what is lowered, so an
  instance can't be lowered without being made, or made for nothing; run
  with and without the tests as roots so that every consumer of `check`
  gets the same diagnostics.
- **D27. A struct's or enum's parameter may be unused** (`struct Idx<T> {
  i: i64 }`, a typed arena index, which the guide's arenas want and Rust
  needs `PhantomData` for): Kl has no variance, so it is safe; the
  parameter is known only from the type written or expected.
- **D28. The language server and klc doc show templates, never
  instances**: an instance is an implementation detail with its
  template's spans; listing it would duplicate definitions and
  references.
- **D29. `==` on a type holding a raw slice compared by value needs
  `unsafe` at any depth**, not only at the top as today: lower.rs compares
  a nested raw slice by content, which reads memory the program can't
  vouch for (the review's raw_eq.kl read freed memory in safe code). The
  pre-existing hole is closed in U2, and so `PartialEq` excludes such
  types. A program that compiles today and compares one is refused (none
  in the corpus is expected; any is listed).
- **D30. After `as`, a name takes `<...>` unless it is a built-in type
  without parameters**: `n as i8 < 0` and `s as []raw u8 < r` keep
  comparing, `p as *raw Stack<i64>` names an instance, and no program
  that compiles today changes.

### 23.16 The design review

An independent Opus review of the first version (c9dfa02;
~/.cache/kl-generics-review/design-review.md, test programs in its t/)
found 2 BLOCKER, 6 MAJOR, 12 MINOR and 8 NIT. Each, and how this version
answers it (rulings by the supervisor where noted, recorded as decisions
above):

- **B1** (BLOCKER: a `match` through a view on an instance with `T :=
  box X` loaded the box where its slot's address was meant: lower.rs
  guessed the binding mode from two types): binding modes explicit in the
  typed tree, lowering follows them; the rule that lowering never
  branches on how two types relate, with an audit of lower.rs in U2;
  tests/run/generics_bind (§23.4, §23.6, D22).
- **B2** (BLOCKER: `()` as a type argument made instances with `()`
  parameters, fields and elements Kl refuses): `()` refused as a type
  argument, with `id(())` and `Stack<()>` in generics_infer (§23.4, D21).
- **M1** (MAJOR: `PartialEq` on a raw slice type compared through raw
  memory in safe code, on top of an existing hole for nested raw slices):
  the hole closed (`equality` needs `unsafe` for a raw slice compared by
  value at any depth, types.rs `compares_raw`), and `PartialEq` is what
  `equality` accepts outside `unsafe`; raw_eq_nested (§23.3, D29).
- **M2** (MAJOR: `Clone` isn't universal: `clone` of an `os.File` is
  refused): `Clone` is what `clone` accepts (no `os.File`, no view, no
  over-aligned `[dyn]`); W keeps exactly U's answers, resource types
  without `Clone` (§23.3, §23.13).
- **M3** (MAJOR: the bound tables were a second, hand-written copy of
  check.rs, and the recheck couldn't see drift): one shared predicate per
  operation in check/ops.rs, used by check.rs and by `satisfies`; the
  debug recheck made differential (a concrete-mode check.rs pass plus own
  and borrow, and a comparison of the typed trees) (§23.3, §23.4, D19,
  D20).
- **M4** (MAJOR: a generic body can't dispose of a `T`, so `max` and the
  like leak silently for owners): milestone D's run-time leak check
  stays (supervisor's ruling); a klc warning where a non-`Copy` `T` value
  is dropped unmoved, discarded or overwritten; §23.1's `max` needs
  `Copy`, and says why; deep drop noted for W (§23.1, §23.4, §23.13,
  D23).
- **M5** (MAJOR: conflicts with Q2): `Range<T>`/`RangeInclusive<T>` are
  built-in generics like `Option` (D10), re-interned by `subst`, and
  `for` over one of a parameter type is refused (no integer bound); C
  unions, bitfields and `packed(N)` follow the shared predicates and
  D14's refusal on generic types; a `T` can't be passed to C varargs;
  `x @ p` uses `owns`, so a non-`Copy` `T` counts as an owner; `Range`
  and `RangeInclusive` can't name a parameter; U merges main after Q2
  before the steps touching patterns, coverage and the guide (§23.5,
  §23.7, §23.12).
- **M6** (MAJOR: `size_of(T)` out of range for its expected type is an
  error only an instance shows): said so, as the second instance error,
  reported at the instance with the generic location; the language server
  shows them (§23.6, D25).
- **m1** (the cast rule broke `s as []raw u8 < r`): a name after `as`
  takes `<` unless it is a built-in type without parameters (§23.2, D30).
- **m2** (names with `.` inside `<...>` would break the places that split
  names): an instance keeps its template and arguments as fields, every
  name comes from `type_name`, nothing parses an instance's name, U4
  audits the ~42 splitting sites with a `coll.Stack<geo.Point>` test;
  `print` shows the template's name (§23.6, D16).
- **m3** (the language server and klc doc would list instances): they
  show templates only, every enumeration skips instances (§23.8, D28).
- **m4** (inference only symmetric for bare literals; `!` bound `T`; String
  to `[]const u8` missing): arguments that need context, generic calls
  with undetermined results included, are deferred; `!` gives no
  information; String lending added (§23.2, D8).
- **m5** (the recursion and expansion rules refused finite programs):
  the expansive-cycle test over type parameters (§23.6, D11).
- **m6** (bound names not reserved, but W's prelude uses them): reserved
  now (§23.2, D24).
- **m7** (W's row and §23.13 disagreed on struct equality): equality
  stays automatic in W, `derive` is about ordering; OPEN_ITEMS's W row
  says so (§23.13).
- **m8** (`subst` must reach ids in nodes and re-intern tuples,
  `Option`/`Result`): listed in §23.6 step 3; abstract instances' names
  are display only (§23.6).
- **m9** (two reachability walkers could drift): one walk, `lowered`
  moved into mono.rs (§23.6, D26).
- **m10** (coverage.rs, tuples.rs, convert.rs missing): added to §23.10
  and the steps.
- **m11** (`str` type arguments, Kl's tables of literals): out of U;
  static `str` as a type argument noted as a relaxation for W or later
  (§23.4, §23.13, D5).
- **m12** (unused struct and enum parameters unspecified): allowed,
  inferred only from types (§23.2, D27).
- **NIT 1** (spaces in symbols; lldb and `<` in names): no spaces in
  symbols and DWARF function names; the lldb test, with a documented
  fallback (§23.6, D16).
- **NIT 2** (renumbering the guide while Q2 edits it): in U7, the last
  commit, after merging main; the chapter list in today's numbering, with
  why each changes (chapter 13: `export fn` wrappers), doc_builtins.rs's
  path and the cross-links (§23.10, D17).
- **NIT 3** (Rust's names with Kl's meanings): §23.3 and the guide say
  where they differ (`Display` everywhere, `==` on a box by address,
  structural `Copy`).
- **NIT 4** (`owner_of`'s callers want the instance): a separate
  `template_of` (§23.2, §23.10).
- **NIT 5** (`contexts` counts `clone` of a `Copy` `T` as heap use): kept,
  consistent with the non-generic rule, and said (§23.4).
- **NIT 6** (memory on the board): the cost measurement records peak RSS
  (§23.9).
- **NIT 7** (§23.1: `words[1]` unused, `max` shown only on integers): both
  words used; `max` needs `Copy`, and the text says why a `max` of
  Strings is refused (§23.1).
- **NIT 8** (determinism of instance order): a first-in-first-out
  worklist, instances in the order first reached, tested (§23.6, §23.11).

The review also confirmed, by trying to break them: `.<` is unambiguous;
D18 (the template's view sources) holds; ownership monotonicity holds for
own.rs, borrow.rs and loans.rs (the rules laxer for owners are keyed on
`is_owner`, not `owns`); the IR of programs without generics stays
byte-identical with m1's cast rule; `Option`'s layout never depends on
`T` in a way check/option.rs relies on.

### 23.17 The build

What was built:

- **U1, declarations** (the U1 commit):
  - ast.rs: `GenericParam`, `generics` on `FnDecl`, `StructDecl`,
    `EnumDecl`, `MethodDecl::generics`/`args` (the `impl`'s), `ImplHeader`
    (`Module::impls`, read by lsp_rename.rs), `ExprKind::TypeArgs`.
  - parser.rs: every form of §23.2: parameter lists after `fn`, `struct`,
    `enum` and `impl` (`at_impl` takes `impl<`), the generic `impl`
    header (no `Self` substitution; the receiver's type `*const
    Stack<T>`), `.<...>` (`type_args`), `m.Name<A>` in types, the cast rule
    (D30, `plain_builtin_type`), and the errors: `where`
    (`no_where`, skipped to the body), Rust's `::<` (with the fix to
    `.<`, read as `.<`), `<>`, default type arguments, const generics,
    `let X<T>`, type arguments on a struct literal or in a pattern,
    `impl<T> Wrap<[]T>`. fmt.rs needed nothing: the new `<`/`>` are
    `Role::AngleOpen`/`AngleClose`; fmt_tests.rs `user_generics`
    round-trips every form.
  - types.rs: `Type::Param`, `ParamDef`/`ParamOf`, `Bound`/`Bounds` (with
    the implications), `Defs::params`; templates and instances
    (`StructDef`/`EnumDef::params`/`inst`; `struct_instance`,
    `enum_instance`, interned per argument list, the template itself for
    its own parameters, a recursive one through `Seg::reserve` and a
    `reserved` map for its name); `subst` (re-interning instances, tuples,
    `Option`s and `Result`s), `has_param`, `generic_parts`; `type_name`
    in both forms (`TypeDisplay` is its `Form::Shown`, byte-identical for
    every non-generic type); `owns` of a parameter (§23.4's answer; the
    other answers are the default arms already).
  - names.rs: `Globals::params`, `Scope` and `resolve_in` (a parameter's
    name, `Self` of a generic `impl`), `user_generic` (arity, "takes no
    type arguments", the storable rule `type_arg_ok` for written
    arguments, alignment checked once the layouts are known), a template
    without its arguments refused as `Option` is; `collect`: parameters in
    step 1 (`declare_params`; bounds on a struct's or enum's refused with
    a fix that removes them, unknown bounds with "did you mean"), the
    templates' fields in their scope, instances made before the fields
    were known filled after step 2b (`Structs::deferred`,
    `fill_instances`), step 3 over templates and instances (an instance
    is cut silently, its template reported), signatures in their scope
    with `FnSig::generics`/`impl_generics`; `impl_generics` (the header
    written for all of the type, D13, registered once per block);
    `template_of`; `param_names` (built-in types, `Self`, bounds, items
    the module sees, duplicates, a method's against its `impl`'s);
    the eight bound names reserved for items and modules (D24); the
    refusals of §23.7 (`generic_fn_refusals`, `main`, `#[repr]`).
  - hir.rs: `Call(FuncId, Vec<Type>, Vec<Expr>)`, `FuncRef(FuncId,
    Vec<Type>)` (empty type arguments everywhere; lower.rs asserts so),
    `Program::params`.
  - Until U3, each generic item reports "`max` is generic: generic code is
    checked from U3 on" at its name, and every use of one from other code
    (a call, a function value, a struct literal, a variant, an instance
    type) "generic code is checked from U3 on": nothing generic reaches
    lowering before U4.
  - Tests: tests/fail/generics_syntax, generics_decl; fmt_tests.rs
    `user_generics`; tests/fail/option_types no longer expects "Kl has no
    generics of its own".
- **The merge point**: quick2 (Q2, reviewed, 630a865) merged into
  `generics` before U2, on the coordinator's word, before its board run
  and its merge into main (main is merged again before U7). With it:
  `Range` and `RangeInclusive` can't name a type parameter; a
  `Range<T>` of a type parameter is a type (stored and passed; `subst`,
  `type_name`, `has_param` and the expansion test see through it); D14's
  refusals cover Q2's layouts: a generic union, bitfields on a generic
  struct and `#[repr(packed(N))]` on one are refused.
- **U2, explicit decisions and shared predicates** (no program's IR
  changes; tests/ir.sums untouched):
  - `hir::BindMode` in `Pat::Bind(local, mode)` and `Pat::At(local, mode,
    p)`, written by check.rs `bind_name` (`Value`; `Address` for a part
    owning memory through a view, bound as `*const T`; `View` for an
    owner lent, a str of a String, a slice of a `[dyn]`, the pointer of a
    box) and by the patterns check/option.rs and the main and test
    wrappers make (`Value`); lower.rs `bind_parts` and `bind_whole` follow
    it (D33).
  - The audit of lower.rs for decisions taken from two types: the binding
    modes were the only ones. Casts relate their two types, but both are
    scalars and no `as` involves a type parameter (refused in U3); the
    lending conversions (`H::Retype`, `H::Slice` of a growable) and the
    choice of `H::Binary`/`H::Equal`/`H::Order` are the checker's,
    written in the tree; everything else is lowered from one type.
  - The reachability walk moved from lower.rs (`lowered`) into mono.rs
    (`reached`), run at the end of `check` (`Program::reached`), which
    lower.rs reads.
  - check/ops.rs: the shared predicates `copies`, `clonable` (with
    `holds_file`), `comparable` (with `holds_union`, types.rs
    `compares_raw`), `comparable_total`, `orderable`, `orderable_total`,
    `printable_top`, `printable_inside`, `storable_arg`, each giving why a
    type fails and asking a parameter's bounds, and `satisfies` (a bound's
    predicate). The operations call them for their operands: `==`/`!=`,
    `<` and the sequence orders, `clone`, `print`/`format`/`os.eprint`,
    `append` to a String, `assert_eq`/`assert_ne`, and names.rs
    `type_arg_ok`; every message for a concrete type is unchanged.
  - `==` on a value holding a raw slice by value, at any depth, needs
    `unsafe` (M1, D29): "can't compare a value holding a raw slice (it
    compares what the slice points to) outside an `unsafe` block". No
    program of the corpus is refused. tests/fail/raw_eq_nested.
  - D15 dropped: Q2's heap aligns types beyond 8 bytes, so an
    over-aligned type argument is accepted.
- **U3, the checker**:
  - Generic bodies checked once in their scope (`FnChecker::tparams`,
    `self_ty`: `Self` of a generic `impl` is the type with the `impl`'s
    parameters, names.rs `impl_self`); every operation on a parameter asks
    its check/ops.rs predicate, and a missing bound is reported at the
    operation with the quick fix adding it (check/generic.rs `require`,
    `bound_fix`): "`==` on two values of type `T` needs `T: PartialEq`",
    with "add the bound: `fn eq<T: PartialEq>`". `<` on a type holding a
    parameter is an `H::Order`, `==` an `H::Equal` (plan §23.4).
  - Calls: check/generic.rs `infer` (the order of §23.2: the arguments
    that don't need their context, the expected type, then those that do,
    `needs_context_generic` extending `context_rank` to generic items whose
    own arguments don't settle their type; `unify` through the
    conversions; `!` gives nothing), `settle` ("can't infer `T` ...; give
    them: `.<TYPE>` ..."), the storable rule, `check_bounds`/`arg_bounds`
    with the predicates' reasons; `fit` split from `expr_into`. Generic
    functions called, as values (from the expected function type) and with
    `.<...>`, by name or a module's; generic types' functions
    (`Stack.new()`, `Stack.<i64>.new()`, `Self.new()`), methods (the
    `impl`'s arguments from the receiver's instance, found through
    `template_of`, the `impl`'s bounds checked at the call, a method's own
    `.<...>`), variants (`Tree.Leaf` from the expected type, `Tree.<i64>.Leaf`,
    `Self.Leaf`), struct literals (`Stack { items: [] }`, `Self { ... }`,
    each field checked once), patterns of a template matching its
    instances (`instance_of`), `size_of(T)` as `H::LayoutOf`.
  - Refusals: `for` over a `Range<T>`, a `T` through C's `...`, `free`,
    `match`, `as` and fields of a `T` (their messages, `free`'s with a
    note), `for` by value over `[]T` without `Copy` (with the fix), an
    array length naming a parameter, `unwrap`/`expect` of a `Result<_, E>`
    needing `E: Debug` (and of an `Option<T>`'s value likewise).
  - The expansive-cycle test over calls, method calls and types written in
    generic signatures and bodies (`Globals::expansion_edges`,
    check/generic.rs `expansion`): "`f` gives `T` the type `[1]T` on a
    path that comes back to it ..."; a cycle that keeps or resets its
    arguments is fine.
  - own.rs/borrow.rs/loans.rs on generic trees, unchanged but for the
    use-after-move note on a `T` ("`T` isn't `Copy`, so a `T` may own
    memory ...", with the fix adding `Copy`) and the drop warning (D23;
    borrow.rs `drops`, a "may hold an unmoved value" dataflow beside
    `Moves`; a discarded value and a value overwritten through a view are
    the builder's). `private_in_public` sees through instances (their
    template and arguments).
  - Generic programs check, and are refused with "generic code is
    compiled from U4 on" until U4.
  - Tests: tests/fail/generics_bounds, generics_ownership,
    generics_t_rules, generics_drop, generics_infer, generics_recursion,
    generics_private/.
- **U4, monomorphization and code**:
  - mono.rs `instantiate`, at the end of `check` (after own.rs and
    borrow.rs): a first-in-first-out worklist from every non-generic
    function (tests included, so every consumer gets the same
    diagnostics); each `H::Call`/`H::FuncRef` with type arguments becomes
    a call of the instance `(function, arguments)`, made once (a table),
    appended in the order first reached: the template's `Func` cloned
    (`hir::Func` now `Clone`), its locals', expressions' and blocks' types
    substituted, `H::Variant`'s enum and `H::LayoutOf`'s type too, its
    calls' type arguments substituted, and `normalize` (`H::Equal` and
    `H::Order` of scalars become `H::Binary`; `H::LayoutOf` the integer,
    range-checked). `hir::Func::tparams`/`impl_tparams`/`inst`/`sym`.
  - The instance errors (D25): a type over 1 TiB and `size_of(T)` out of
    its integer type's range, at the generic code, with a note per call
    that made the instance ("`fill<[300]u8>` is made here, in
    `outer<[300]u8>`"); the nesting/length backstop (32 levels, 1024
    bytes) at the call.
  - `reached` (mono.rs) roots no template and no instance; lower.rs
    asserts that no template reaches it, skips templates and abstract
    instances among the type definitions, quotes an instance struct's
    type (`%"struct.Stack<i64>"`), names instance functions by their
    symbol (`func_sym`: `"kl::max<i64>"`, `"kl.coll::Stack<geo.Point>.push"`,
    `"kl::P<i64>.get<f64>"`, made from the template's key and the
    arguments by `type_name`, never parsed back); lower/print.rs prints
    an instance as its template (`Stack { items: [5, 9, 2] }`,
    `Tree.Node(Tree.Leaf, 1, Tree.Leaf)`: P's form of any enum, the
    variant qualified, rather than §23.6's `Node(Leaf, 3, Leaf)`).
  - debuginfo.rs: an instance's subprogram is named in the symbol form
    (`max<i64>`, `Stack<i64>.push`) without a linkage name; lldb takes
    `b max<i64>` as written (no fallback needed), a line of a generic body
    gets a location per instance, and `frame variable` shows
    `(Stack<i64>) *s = { items = len=1 ... }` and `(Tree<i64>) t = Node(...)`
    through kl_lldb.py unchanged.
  - The debug-build recheck (D35, D19 as built): each instance through
    own.rs and borrow.rs again (`check_funcs`), and its tree validated (no
    type parameter in a local's, an expression's or a block's type, nor in
    the fields and payloads of the types it holds; binding modes fitting
    their locals' types; no `H::Equal`/`H::Order` of scalars, `H::LayoutOf`
    or type arguments left); any failure is "klc bug: the instance `f<i64>`
    fails a check its generic body passed: ...".
  - The audit of the places that split names on `.`: they split keys
    (function and item keys, which have no `<`), except lower/print.rs
    `short`, which now takes an instance's template's name; the language
    server's and klc doc's in U5.
  - Tests: tests/run/generics_basic, generics_structs, generics_enums,
    generics_bind (a `T` of every kind through a view, B1's `box i64`),
    generics_owners, generics_bounds, generics_option, generics_layout,
    generics_every, generics_many, generics_drop (moved from tests/fail:
    its warnings, and it runs), generics_modules/ (a module's generic code
    from the program and another module, one `largest<i64>`, a private type
    and another module's type as arguments, in printing and a panic: what
    §23.11's generics_names was for); tests/hw/generics_irq (bare metal);
    tests/fail/generics_size; tests/debug/generics (lldb); unit tests
    (src/generics_tests.rs: every bound's predicate against its operation
    on 26 types, `Eq`/`Ord` without f64, `type_name` in both forms,
    instances interned, instance order, symbols and deterministic IR).
    tests/ir.sums: only added to (the new programs).
- **U5, tools and the cost**:
  - ide.rs: `Def::Param` (names.rs records each use of a type parameter;
    lsp.rs `declarations` each declaration, an `impl`'s from its methods),
    `Sig::generics`/`impl_generics`, `Index::params`, `Index::insts` (each
    use of a generic item and the type arguments it gives, `ide::inst`).
  - The language server: hover on a generic item shows its parameters and
    bounds (`fn max<T: PartialOrd + Copy>(a: T, b: T) -> T`, `struct
    Stack<T> { ... }` without a size), on a use the type arguments
    (`T = i64`), on a type parameter "`T: PartialOrd + Copy`, a type
    parameter of `max`" (or "of `impl<T> Stack<T>`"); definition and
    references of a type parameter; completion of the eight bounds after
    `T:` or `+` in a declaration's parameters, of the type parameters in
    scope as types, of an instance's fields and of the methods whose
    `impl`'s bounds its arguments meet (`type_functions_where`), no
    instance among the types; signature help with the parameters and
    bounds; rename of a type parameter (refused onto another of its
    list's or its `impl`'s, a bound's name, a built-in type, or an item
    the module sees); the quick fixes are the checker's (`require`'s added
    bound, `::<`'s `.<`, a struct's bounds removed). Document symbols are
    the declarations, so no instance. tests/lsp/generics.
  - klc doc: signatures with their parameters and bounds (`fn
    max<T: PartialOrd + Copy>`, `struct Stack<T>`, `enum Tree<T>`), each
    bound linked to the built-ins page; a method of an `impl` with bounds
    under that block's header (`impl<T: Copy> Stack<T>`, above its
    signature); a generic type written with arguments linked to its page;
    no instance listed (the pages are made from the declarations). The
    built-ins page has a group "Bounds" (doc_builtins.rs), whose examples
    are checked against the predicates by a unit test
    (`bound_docs_examples`). tests/doc: a generic module's page and its
    example under `klc test --doc`.
  - tests/board-native.sh builds generics_basic, generics_structs and
    generics_many into the board's kit (its expectations derived as for the
    others).
  - The cost (§23.9), tests/run/generics_many.kl (a generic struct, its
    method and a generic function, each at 30 types) against the same
    program written out by hand (30 structs, methods and functions), with
    the release klc on the PC (best of three):

    | | generic | by hand |
    |---|---|---|
    | IR (unoptimized, x86-64) | 81 853 bytes | 80 575 bytes |
    | `klc build`, x86-64 -O0 | 0.09 s, 95 MB | 0.09 s, 95 MB |
    | `klc build`, x86-64 -O2 | 0.49 s, 103 MB | 0.48 s, 104 MB |
    | `klc build`, klausscpu-linux -O0 | 0.09 s, 87 MB | 0.09 s, 88 MB |
    | `klc build`, klausscpu-linux -O2 | 0.34 s, 98 MB | 0.33 s, 98 MB |
    | `.text`, x86-64 -O0 / -O2 | 36 194 / 44 898 | 36 194 / 44 898 |
    | `.text`, klausscpu-linux -O0 / -O2 | 69 004 / 64 252 | 69 004 / 64 252 |

    The instances cost what the hand-written code does: the same machine
    code (the IR differs only in the instances' longer names), the same
    time and memory (peak RSS of klc). The board's time and memory are
    read off board-native's run.
- **U6, editors**: Vim (editors/vim/syntax/kl.vim) and VS Code
  (kl.tmLanguage.json) colour the eight bounds as types and `impl<...>` as
  `impl`, the type after it as a type's name; the guide's HTML highlighter
  (tools/build-guide-html.py) and klc doc's (markdown.rs) colour the
  bounds as types. The extension is 0.6.0, its README's list of what each
  version added says what generics bring.
- **U7, docs and kits**: main (with Q2 merged, 6add01a, and its board
  notes) merged again (only docs differed). The guide: chapter 6 (owners
  in generic code: a `T` without `Copy` moves, the drop warning), 8
  (methods of generic types, an `impl` with bounds), 9 (`Option` and
  `Result` in generic code, `E: Debug`), 13 (no generic `extern`/`export
  fn`: a wrapper per type), 18 (the items, a section "Generics" with the
  grammar, the rules and where Kl differs from Rust, the Known
  limitations), 19 (the editor on generic code; lldb's names of
  instances); then, as the last commit (D17), the new chapter 10
  "Generics" and the chapters after it renumbered (10–19 to 11–20), with
  every cross-reference in the guide, README.md, the extension's README,
  klc's messages and doc_builtins.rs (and its `18-reference.md` path)
  updated; the plan's and OPEN_ITEMS's dated records keep the numbers they
  had. README.md: a section "Generics (U)" (and the compiler's layout).
  The board kits built from the clean tree (the final report has their
  counts).

Decisions taken while building (decided by Claude, approved by Graham on 2026-11-25):

- **D31. The expansive-cycle test runs on the generic types' fields in
  names.rs, before any instance gets its fields** (`type_expansion`),
  rather than only after the bodies (§23.6 placed `expansion` in
  check/generic.rs, run after every body is checked). An instance's
  fields are made by substituting its template's when it is first named,
  so `struct N<T> { next: box N<[2]T> }` with any instance would make
  instances without end before a later test could run. The growing field
  is reported (at its type) and cut. The calls' edges join the same kind
  of graph in U3.
- **D32. The storable rule for a written type argument is checked in
  names.rs** (`Globals::type_arg_ok`), where the type is resolved; U3's
  check/generic.rs calls the same function for inferred arguments, so one
  function decides it (§23.10 named it check/generic.rs `type_arg_ok`).
  The predicate itself is check/ops.rs `storable_arg` (U2).
- **D33. Three binding modes, not two**: `Value`, `Address` and `View`
  (an owner matched through a view, bound as the view it lends: a str of
  a String, a slice of a `[dyn]`, a `box`'s pointer). §23.4 named
  `Value | Address`; but Q2's `x @ p` binds the whole value either as a
  copy of the value already loaded or as the lent view read at its
  address, and telling the two apart without a third mode means comparing
  the local's type with the value's again, or changing the IR of `@`
  patterns (an extra load).
- **D35. The debug-build recheck checks the instances' trees, not the
  templates' syntax again**: §23.4 had check.rs re-check each template's
  syntax tree with the parameters bound to their arguments, then compare
  the trees. Building it showed the flaw: where the generic body binds a
  `T` by address (`Some(v)` through a view gives `v: *const T`) and the
  body uses it so (`print(*v)`), the concrete check binds an `i64` by
  value and refuses `*v`, a false "klc bug" on a correct program; telling
  it the generic choices to avoid that re-derives what substitution
  already gives. So each instance is checked by own.rs and borrow.rs as
  written by hand, and its tree is validated for what lowering needs (no
  type parameter anywhere, binding modes that fit their locals,
  normalized nodes): the errors D19 aimed at (a binding mode the lowering
  can't honour, a parameter reaching lowering) are caught; drift between
  check/ops.rs and check.rs is caught by the unit test that runs every
  operation against its predicate instead.
- **D34. The drop warning takes a local matched by value as given up in
  every arm**: `match o { Some(v) => ..., None => ... }` would otherwise
  warn that `o` may hold an unmoved value in the `None` arm, where it
  holds none; the cost is no warning when an arm ignores a payload with
  `_`. A local's value is dropped at the function's end in the warning's
  place (Kl's locals are the function's), with a note at its declaration.

**The review's fixes** (2026-11-25; two independent reviews of the built
milestone, ~/.cache/kl-generics-review/built: core.md, the language and
its compilation, 1 BLOCKER, 3 MAJOR, 5 MINOR and 6 NIT; tools.md, the
language server, `klc fmt`, `klc doc`, the editors and the guide, 10
MINOR and 9 NIT; each finding reproduced before fixing, each fix with a
regression test from its repro):

- **BLOCKER (core B1), U8 6d2dd53**: a view returned by a generic
  function or method was no loan at the call, so safe code read freed
  memory (`let r = get(&s, 0);`, then the `[dyn]` grows, then `*r`; the
  plan's own `Stack<T>.top()`) and returned views of a generic body's own
  locals. borrow.rs took a call's view sources (§9.5) from the callee's
  generic parameter types and the call's substituted result type, which
  never reach each other (`Stack<T>` holds no `i64`). hir.rs
  `Program::sources_of` computes them from one signature, the template's
  for an instance (invariant 9 as written), and borrow.rs (the call),
  loans.rs (the callee's return) and own.rs (`why`, where a non-static
  str comes from) all use it. The audit of the other places that mix a
  template's and an instance's types: these three were all (check.rs
  substitutes a signature as a whole, `subst_all`; lower.rs and
  debuginfo.rs see only instances). tests/fail/generics_views (the
  review's v2–v5: from non-generic code, a method, inside a generic body,
  through a generic pass-through, a view of a local).
  - **The debug recheck**: it couldn't see v2/v4, because it rechecked
    only the instances and the faulty callers were non-generic. It now
    also rechecks every non-generic function that calls an instance,
    against the instances (mono.rs `recheck`): with B1's line put back,
    the debug klc reports all four repros as "klc bug: an instance, or a
    function calling one, fails a check its generic code passed". That
    is the test the recheck would have caught (tests/fail/generics_views
    has `no-error: klc bug`, and run under the debug klc by `cargo
    test`). The recheck can't see a mixing of types that is consistent
    between the template and the instance (both lose the same loan); the
    fail test covers that.
- **core m2, U8**: the debug recheck took an instance's view sources
  from its concrete signature, where more parameters may reach the result
  (`get<i64>(s: *const Stack<i64>, k: *const i64) -> *const i64`: `k`
  too), and called a valid program a klc bug. Decided by Claude, approved
  by Graham on 2026-11-25: the recheck follows invariant 9, the template's
  sources (`sources_of`), as the call in the template does; the instance's
  own signature is never asked. tests/run/generics_views.
- **MAJOR (core M1), U9 0ddf6c3**: a generic function as a top-level
  variable's value (`let F: fn(i64, i64) -> i64 = max;`, `max.<u8>`, in a
  struct constant) made klc panic ("the generic function `max` reached
  lowering"): mono.rs walked only function bodies. The variables' values
  are walked first; an instance made there has the note "`fill<[300]u8>`
  is made here, in the value of `F`". tests/run/generics_globals (also
  instances of generic types as variables), tests/fail/generics_size_values.
- **MAJOR (core M3), U9**: D25's 1 TiB limit was checked on an instance's
  locals only, so a temporary, a block's value or what `alloc` allocates
  reached lowering: `alloc([8192]T)` with `T = [16777216][16777216]u64`
  is 2^64 bytes, 0 in LLVM, and a bounds-checked store went 800 kB past
  the allocation. mono.rs `subst_expr` checks every expression and block
  type that held a parameter, and `alloc`'s target, each type once per
  instance. tests/fail/generics_size_values (`alloc` of a box and of a
  `box []T`'s element, `[x; n]` as a temporary and a block's value).
- **MAJOR (core M2), U10 d391eba**: an instance in an `export fn`'s
  signature put `struct Wrap<i64>` into `klc build --lib`'s header, which
  isn't C; `extern fn`s, C globals and structs C sees took instances too.
  Decided by Claude, approved by Graham on 2026-11-25: an instance can't cross to C
  (cabi.rs `problem`: "Wrap<i64> is an instance of the generic struct
  `Wrap`, which has no C name", help: a non-generic struct with the same
  fields), as D14 refuses a generic `export fn`; a raw pointer to one
  stays opaque (`void *`). Mangling (`Wrap_i64`) was the alternative: a
  name C programmers would have to guess, which could clash with theirs,
  for a case a one-line struct declaration covers. Chapter 14 says so.
  tests/fail/generics_c_names.
- **core m5, U11 0aee0a1**: a struct with two fields of one type, nested
  (`P<P<P<...>>>` through generic calls, or 22 structs by hand), compiled
  in time doubling per level (22 levels: 2.5 s; 30, within the 32-level
  backstop, about 20 minutes). Decided by Claude, approved by Graham on 2026-11-25:
  fixed rather than documented or the backstop lowered (a lower backstop
  wouldn't have bounded the hand-written twin, which was as slow).
  `size_align`, `owns` and the LLVM alignment walked a type once per path
  to it, as did lower.rs `memcmp_size` and names.rs's containment check:
  the first three are memoised per struct and enum during the outermost
  computation (types.rs `memo_layout`, while `Defs` is borrowed and so
  can't change), `memcmp_size` per struct, and the containment search
  visits each node once (klc alone, to IR: 22 levels 2.5 s to 0.01 s, the
  hand-written twin 5.6 s to 0.01 s, 31 levels 0.06 s in a debug klc).
  The backstop stays at 32.
  tests/run/generics_nested (31 levels and the hand-written `H24`, run on
  every target; `cargo test` would time out on the old code).
- **core m1, U12 8663335**: `let old = take(&p.a); p.a = v;` (chapter 6's
  and §23.4's idiom) warned that the `A` was overwritten without being
  moved, though `take` leaves the zero value. A "must be empty" dataflow
  (borrow.rs `overwrites`): a place `take` emptied on every path to the
  assignment, with no write through a view and no call since, drops
  nothing. tests/fail/generics_drop_take (also the cases that still warn:
  another field, one branch, a call in between).
- **core m3, U12**: `free` of a `box T` in a generic body frees the box,
  not the `T` (free is shallow, milestone D), with no warning. Decided by
  Claude, approved by Graham on 2026-11-25: a drop warning ("`free` frees the box, not
  the `T` in it"), unless the box's value was moved out (`let v = *b;`)
  or taken; not for `[dyn]T`/`box []T`, because emptying an array with
  `take` element by element and then freeing it is how a generic
  container gives its elements back (the guide's `pop`, which would
  warn), and the dataflow can't tell an emptied array from a full one.
  Chapter 10 says both. tests/fail/generics_drop_take.
- **core m4, U12**: a method of a `Range<T>` (`r.len()`, `r.contains(x)`)
  said "struct `Range<{error}>` has no method"; it gets `for`'s refusal
  ("`len` of a `Range<T>` needs its ends to be of an integer type, and a
  type parameter can't promise that"). tests/fail/generics_messages.
- **core n1–n6, tools N1, N2, U12**: no "can't infer `T`" after an
  argument's own error, and an argument of another generic type than its
  parameter's (`RangeInclusive<u8>` for a `Range<T>`) is a mismatch (n1,
  N2); the drop warning is placed at the `return` or `?` that drops the
  value (n2, a new `Ev::Exit`); articles ("an `E`", "an `Option<T>`",
  names.rs `a_code`, n3); `free`'s type-parameter note only for a type
  parameter (n4); `[x; size_of(T)]` gets the const-generics error (n5);
  no `take(&xs[i])` suggested through a `[]const T`, and a move after a
  use outside any loop "runs before this use" rather than "on an earlier
  pass through the loop" (n6, also hand code); the drop warning has the
  `T: Copy` quick fix (N1); the bounds note names the parameter, "each
  is a `T`, which may own memory", no "(with `T: Clone`)" when `T` has
  it (N2). tests/fail/generics_messages, generics_drop_take; lsp_tests.rs
  `quick_fix_drop_warning_copy`.
- **V1-V3, U20** (the verification of the fixes: a MINOR, two NITs):
  - V1: the take-then-assign idiom on an element,
    `let old = take(&xs[i]); xs[i] = v;`, still warned. borrow.rs
    `place_key` now names `xs[0]` and `xs[i]` (a constant or a local
    index, nothing else), so `overwrites` treats them as it does fields;
    a write of the index local drops the key (any token of it), and any
    other write or a call clears all, as before. Sound because the key
    is the same place only while neither the index nor the array can have
    changed; `xs[j] = v` after `take(&xs[i])`, or `k = k + 1` between,
    still warns. Chapter 10 says so. tests/fail/generics_drop_take.
  - V2: cabi.rs `problem` says "union `U` has no C layout" for a union.
    tests/fail/generics_c_names.
  - V3: `memo_layout`'s depth is decremented by a drop guard, so a panic
    (the language server catches them and keeps its thread) can't leave
    it above 0 with the memo of a program that is gone; the guard clears
    the memo when the outermost computation ends or unwinds.
- **tools M1, U15 4e05541**: `klc fmt` put the second and later lines of a
  multi-line `<...>` list (a declaration's parameters, `impl<...>`,
  `.<...>`) at the enclosing level. fmt.rs `indents` takes a `<` whose
  role is `AngleOpen` as an opener and its `>` (two for a `>>` closing
  two lists) as the closer, as `(`/`)`. fmt_tests.rs
  `user_generics_multiline`.
- **tools M2–M6, M9, M10, N3, N4, U16 e58c7a7** (the language server):
  a template prints with its own parameters in hover, signature help and
  messages (`box Tree<T>`, `Option<box L<T>>`, `-> Tree<T>`; types.rs
  `write_type`, `Form::Shown`; every non-generic type's text, and the
  symbol form, unchanged) (M2); signature help after `max.<u8>(` (M3);
  completion after `Stack.<i64>.` (M4); completion after `+` in
  non-generic code (`a < b + `) offers the locals again, a regression of
  U5: `in_bounds` reads the tokens, the cursor after `:` or `+` inside a
  `fn NAME<`, `struct NAME<`, `enum NAME<` or `impl<` list (M5); the
  type parameters in scope taken from the tokens (offered while a
  signature is being typed; each once) (M6); hover and definition of
  `Self` in a generic `impl`'s types, hover of a bound's name, a bounded
  `impl`'s header in its methods' hover, `T = u8` on `max.<u8>` as a
  value, `offset_of(Pair<T, u8>, b)`'s field (the template's field: an
  instance's has no declaration) (M9); a module's instance error shown at
  the call in the open document, the outermost "is made here" note there
  (M10); no `T = T` on `Self { .. }` (N3); document symbols' details with
  the parameters and bounds (`fn<T: Copy, E: Debug>(...)`, `struct<A, B>`)
  (N4). tests/lsp/generics_review, generics_instance.
- **tools M7, M8, N5–N7, U17 bc4943d**: Vim colours a generic function's
  name (the `klFnDecl` rule never matched: `fn` is a keyword; now a
  lookbehind) and `f.<T>(` as a call, as VS Code's grammar does
  (editors/vscode-test checks the grammar's regexes); the extension stays
  0.6.0 (U's own, unreleased), its README entry updated. The reference's
  "their names can't name anything else" says what the code does (no
  item, module or type parameter) (M8); chapter 20 gives the instances'
  symbol-form names lldb takes (`Pair<i64,bool>.swap_ab`, `box:i64`) and
  a line breakpoint stops "in every instance that has code on that line"
  (N5, N6); examples/reaction.kl's stale chapter reference (N7; the sweep
  found no other).
- **tools N9, U18 744434c**: decided by Claude, approved by Graham on 2026-11-25:
  `workspace/symbol` implemented, as §23.8 promised, rather than the
  plan corrected: the functions, methods, structs, enums and globals of
  every open document's analysis, matched by a case-insensitive substring,
  each generic item once and no instance; klc's built-in libraries left
  out (they aren't the user's workspace). The extension registers it.
  tests/lsp/mod.rs `generics_review`, the extension's end-to-end test.
- **Declined, tools N8** (decided by Claude, approved by Graham on 2026-11-25):
  `klc fmt` keeps `Stack<u8>=Stack.new()` as `Stack<u8>= Stack.new()`.
  The lexer makes `>=` one token there, as it does for
  `Option<i64>=None` on main before U; splitting it in the formatter
  breaks the formatter's token-for-token safety net and a regression test
  (`fuzz_regressions`) that relies on it. Written with spaces, as `klc
  fmt` writes every other `=`, it doesn't arise.

Status: built on branch `generics` (U1–U7), main merged in (with Q2),
reviewed, and the review's findings fixed (U8–U20, above; every BLOCKER,
MAJOR and MINOR, the NITs but tools N8; U20 the verification's V1 to V3): `cargo test` 5183/5183 and 99 unit
tests, debug and release (5157 and 97 before the fixes); editors/
vscode-test 116/116 (54 + 13 unit, 49 end to end); tests/ir.sums: every hash recorded before U unchanged
(main's 843 lines all present and equal), none of U's own changed by the
fixes (U20 too), 9 lines added (generics_globals, generics_nested, generics_views
on the three targets). The board kits rebuilt from the clean tree after
U19 (tests/board.sh normal and `KL_CHECKED=1`, tests/board-baremetal.sh
normal and checked, target/kl-native.tar.gz). Board, before the review's
fixes (c2b9958): Linux 576/576 normal and checked, the board's klc 86/86;
with them (62f231f): Linux 582/582 normal and checked, the board's klc
86/86, /usr/bin/klc updated; bare metal 10/11 normal and checked
(reaction waited for switch 0: it needs a person). U20 (diagnostics and
the language server only, no IR change) came after the board run. Merged
e6d20f3 (2026-11-25).

## 24. Milestone Q2: quick wins 2

(§23 is milestone U's, user generics, designed and built in parallel on
branch `generics`.)

The brief (~/.cache/kl-brief-q2.md, Graham's contents of 2026-11-24;
OPEN_ITEMS.md §1c's Q2 row and §2/§3's "Left:" lists are their source),
built in parts on branch `quick2`, one after another, in roughly this
order; Rust's spelling wherever there is one:

Patterns and ranges:
1. Range patterns: `1..=5 =>`, `'a'..='z'`, and Rust's exclusive `a..b`
   patterns; exhaustiveness (§20's usefulness algorithm treated integers
   as infinite domains: decide whether ranges covering a whole `u8`
   count; say why).
2. `x @ pattern` bindings (with Rust's rules for what can be bound by
   move).
3. `..` in tuple and tuple-variant patterns (`(a, ..)`, `Some(..)`,
   `V(x, .., z)`).
4. Range values: `let r = 0..10;` stored, passed, returned, `for i in r`,
   `r.contains(x)`, `r.len()`, `.step_by()`/`.rev()`, `is_empty`; a
   built-in generic type named as Rust names it (`Range<T>`,
   `RangeInclusive<T>`), like Option is built in, so it can become a
   library type after U; further iterator adapters only where they fit
   without capturing closures.

Hardware (milestone H left these; §21):
5. The TLB instructions (TLBWI, TLBR, TLBP, TLBINV) and SYSCALL as
   `#[intrinsic]` functions of lib/cpu.kl, with H's privilege rules.
6. `#[repr(packed(N))]`.
7. Heap allocation of types aligned beyond 8 (runtime/klrt.c, every
   target).
8. Weaker atomic orderings (Rust's `Ordering` names; today's SeqCst forms
   keep working) and atomics on `bool`.

`every` under Linux:
9. A one-shot timer for the next due handler instead of ticking at the
   gcd of the periods (Q's review).

Floating point (milestone N left these; §22):
10. Exponent formatting, Rust's `{:e}` (spelled as N spelled `{:.N}`:
    `fmt.fixed`), and more of `std::f64::consts` as `f64.NAME`.

C interop extras (milestone F left these; §12):
11. Calling C variadic functions (`printf`), with C's default argument
    promotions, f64 included.
12. C unions and bitfields (a bitfield spelling close to Kl's device
    `bit`/`bits` fields).
13. C globals: `extern let` / `extern var`.
14. A Kl library without `main` for a C program to link.

What was built:

- **Q2-1, the patterns** (b497e14; items 1–3: the language, its tests
  and the guide's chapters 3, 7 and 18):
  - Syntax (parser.rs `pattern`, `pattern_atom`, `at_range_bound`):
    `ast::PatKind::Range { lo, hi, inclusive }` with each bound an
    integer or character literal, maybe negative, or `T.MIN`/`T.MAX`
    (parsed as a `Variant` with no values), either left out (`a..`,
    `..=b`, `..b`); `a..=` with no end is Rust's "inclusive range with
    no end" (a quick fix to `..`), checked as `a..`.
    `PatKind::At(name, p)` (`x @ p`, p without a top-level `|`, as in
    Rust). `PatKind::Rest`: a `..` not followed by a bound, legal only
    among a tuple's or variant's patterns; `(..)` is a tuple pattern.
    `let x @ p = e`, `let (a, ..) = t` and `let ..=5 = n else` start a
    pattern (`at_let_pattern`). klc fmt: roles `RangeTo`, `RangeFrom`
    (the open side of a one-bound range is spaced as a pattern, the
    bound side tight: `0 | ..=9`, `5.. =>`) and `Rest` (`(a, ..)`,
    `Some(..)`).
  - Checking (check.rs `sub_pattern`, `bind_name`, `range_pattern`,
    `int_const`, `rest_slots`): `hir::Pat::Range(lo, hi)` (both ends
    included, bit patterns; exclusive ends and left-out bounds resolved
    to the type's limits), `hir::Pat::At(local, p)`; `..` expands to `_`
    for the values it stands for, so the HIR of a tuple or variant
    pattern is unchanged. `T.MIN`/`T.MAX` is also a pattern on its own
    (`i64.MIN =>`), of its own type only.
  - Coverage (check/coverage.rs): `Ctor::Int(u64)` became
    `Ctor::Range(i128, i128)` (a literal is the range of one value), and
    patterns are converted with their types (`p_of`). In a column of
    integers headed by ranges, the type's values are split at every
    range's ends (`split`, `int_heads`, `int_pieces`: rustc's
    `IntRange` splitting) into pieces each range holds whole or not at
    all; the pieces are the column's constructors, as an enum's variants
    are: when a row has each (`Ctor::covers`), `useful` and `missing`
    try each piece; when one has none, the default rows decide (Maranget's
    incomplete signature: a missing piece leaves just them, any other
    piece more), and the first such piece is the witness's head. A range
    in the row tested (or in an alternative of it) is useful when one of
    its pieces is. Columns with no range or literal keep the default rows
    (the old answer, `_`). So a match of literals only costs what it did:
    a 200-arm match on six integers is checked in 15 ms, as before.
    Witnesses show ranges with the type's limits by name (`int_text`,
    `range_text`: `i64.MIN..=-1`, `6..=u8.MAX`; an unsigned 0 as 0).
    The overlapping-endpoints warning compares each reachable range at
    the top of a match on an integer with the ranges above.
  - Lowering (lower.rs): a match with a range or an `@` isn't flat
    (`Pat::flat`), so it takes `match_nested`; `pat_branch` tests a
    range with a signed or unsigned compare at each end that isn't the
    type's limit, `x @ p` with p's tests; `bind`/`bind_parts` bind x by
    `bind_whole` (a copy, or through a view the address of an
    aggregate, the str of a String, the pointer of a box, as
    `bind_parts` binds a part) before p's names. Programs without the
    new patterns keep their IR.
  - Ownership: the borrow graph's `binds_at` gives x the projections of
    its place, then p's names theirs; a whole value bound as a view (x
    at the top through a view) takes the part path (a borrow), not the
    move or read of the whole (borrow.rs `bind`). own.rs `str_binds`:
    x is the whole value at its depth.

Decisions the brief left open (**decided by Claude, approved by Graham on 2026-11-25**), and why:

- **Range patterns are Rust's**: `a..=b`, `a..b` (Rust 1.80), `a..`,
  `..=b` and `..b` (1.80), on every integer type and on characters (u8 in
  Kl). Bounds: literals, negative literals, and `T.MIN`/`T.MAX` (Kl has
  no named constants in patterns; the witnesses use `u8.MAX`, so a
  pattern can be written as the message shows it); a bound of another
  integer type is an error, as in Rust. Empty ranges (`5..=1`, `5..5`,
  `..i8.MIN`) are errors with rustc's words ("lower range bound must be
  less than (or equal to) upper"). No ranges of f64 (N refused float
  patterns) or of strings. (Coordinator's decision.)
- **Exhaustiveness: integers are finite, as in rustc** (coordinator's
  decision): with ranges a full cover is writable, so a match whose
  literals and ranges cover every value of its type (`i64.MIN..=-1 | 0 |
  1..`, a `u8`'s 0..=255) needs no `_`; strings stay infinite. What is
  missing is shown as ranges, as rustc does, in Kl's spelling: `` `i64.MIN..=0`,
  `2..=i64.MAX` not covered `` (rustc's `i64::MIN..=0_i64`); a match with
  no literal or range on an integer keeps the old "add a `_` arm for the
  other values". This changes the message of every non-exhaustive match
  on integers with literals (tests/fail/match_errors and exhaustiveness,
  the guide's chapters 3, 7 and 18 were updated: diagnostics only).
- **A `_` after arms covering every integer is never reached**, an error
  like every unreachable pattern in Kl. No existing test, example or
  guide program covered a whole integer type with literals (it would
  have needed 256 arms of a u8), so none broke, and no warning-only
  special case was needed (the coordinator's fallback).
- **Overlapping range endpoints warn** (rustc's lint
  `overlapping_range_endpoints`: "multiple patterns overlap on their
  endpoints"), cheaply: only ranges at the top of a match on an integer
  (alternatives of an arm included), not inside tuples or variants as
  rustc does.
- **Lowering**: a match with a range takes the nested lowering (one or
  two compares and branches per range) rather than a range test in the
  flat chain: simplest, and the flat chain's IR, so every earlier
  program's, is untouched.
- **`x @ p` follows Rust 1.56**: x binds the whole value p matched. A
  plain value: anything goes (`x @ y` too). An owner out of a place the
  function owns moves into x, so p may not bind a part that owns memory
  (Rust's E0007/E0382: "`x` can't be bound here: `s @` moves the whole
  value ... into `s`, so a part of it that owns memory can't move into
  `x` too"), but may bind parts that own nothing, which are copies — as
  Rust's own example `let matrix @ Matrix { row_len, .. } =
  get_matrix();` does. (The coordinator's text also said "or any part
  at all"; Rust allows the copy parts, and they can't conflict with the
  move, so Rust's rule was kept.) p binding nothing (`s @ Some(_)`, `n @
  1..=5`) is always fine.
- **Through a view, x is a view of the whole value**, even at the top,
  where a plain name binding a whole owner through a view stays an
  error (§20's rule, unchanged: "match its variants instead"); p's names
  are views of the parts (Rust's `ref x @ Some(ref y)`). **Through a
  writable view with names in p, all of them are read-only views**: Kl
  derives the binding mode from the place and has no `ref`/`ref mut`, so
  a writable x and a writable y would be Rust's `ref mut x @ Some(ref mut
  y)`, refused there and unusable here (the borrow checker refuses using
  both); x alone (p binding nothing) keeps the place's kind.
- **Names in `|` alternatives** stay refused (§20's rule); `x @ (1 | 2)`
  binds x outside the alternatives, the same on each.
- **`..` in tuple and variant patterns**: at most one per pattern (Rust's
  "`..` can only be used once per tuple pattern"), matching zero or more
  values; `(..)` is a tuple pattern; `V(..)` of a variant with no values
  is an error, as Rust's E0532 (`None(..)`); `..` anywhere else (at the
  top, in `|` alternatives) is "`..` can't be a pattern here".
- **"an u8"** in messages became "a u8" (names.rs `a_type`).

Range values (item 4; the coordinator's decisions are marked so):

- **Built-in generic types `Range<T>` and `RangeInclusive<T>`**, T an
  integer type (coordinator's decision), each instantiation a struct in
  the struct table as `Option<T>` is an enum in the enum table, so that
  after milestone U they could become library types with no change to
  their layout or names (in types, messages, hover and DWARF).
- **Plain data, copied, not moved** (coordinator's decision): a Rust
  `Range` is an iterator, deliberately not `Copy`, because a loop uses it
  up (`for i in r` moves r, and `r.next()` changes it). Kl has no
  iterator values: a range is only its two ends, and `for` makes its own
  counter from them, so there is nothing to use up, and copying it is as
  cheap and as safe as copying two integers. `for i in r` leaves r usable
  and unchanged, and a change to r in the loop's body doesn't change the
  loop (the range is read once, when the loop starts, as `a..b` is).
- **No half-open values** (`a..`, `..b`, `..`: Rust's RangeFrom, RangeTo,
  RangeFull): each would be a further type, `for` over `a..` an unbounded
  loop with its own overflow rule, and their main use, slicing, already
  has its own syntax (`a[i..]`). Each is a clear error naming Rust's type.
- **Literal typing as elsewhere** (coordinator's decision): the ends'
  types are a `for` loop's (`0..n` takes n's type, `0..10` is i64), and a
  literal also takes an expected range's T (`let r: Range<u8> = 0..10;`).
- **Rust's fields and methods** (coordinator's decision): a `Range`'s
  public fields `start` and `end` (readable, assignable on a `var`); a
  `RangeInclusive`'s methods `start()` and `end()` and no fields (the
  field form is an error with a quick fix adding `()`; `r.start()` on a
  `Range`, one removing it). `contains(x)` takes x by value, of type T
  (Rust takes `&U`; Kl has no generic bounds), a literal typed as T.
- **`len()` on every T, as a u64** (coordinator's decision), worked out
  in u64 two's complement so `i64.MIN..i64.MAX` (2^64 - 1 values) is
  right; a `RangeInclusive` of all 2^64 values of a 64-bit type panics in
  every build with "the length of 0..=18446744073709551615 doesn't fit in
  a u64 (`len()`)" (Rust's count would overflow). No other range has more
  than u64.MAX values.
- **`.rev()` and `.step_by(k)` stay `for`'s** (coordinator's decision):
  `let s = r.rev();` is an error naming `for i in r.rev()`. In a `for`
  loop they apply to any range value (a variable, a field, an element, a
  call's result), with Q's semantics; the calls are recognised by their
  shape and the receiver's type, so a struct's own method `rev` called
  in a loop's head still is that method.
- **No further adapters** (the brief allowed those that fit without
  closures or iterator values; decided: none). `count()` is `len()`;
  `min()`/`max()` would be `Some(start)`/`Some(end - 1)`, which the fields
  give directly; `nth(n)` is `start + n`; `sum()` needs a decision about
  overflow (Rust panics in debug builds only, Kl's arithmetic wraps) that
  a loop makes explicit; `last()` is the end. Each is cheap but adds a
  name with no new power, and after milestone W (traits) they belong to an
  iterator library, not to built-ins. Those that need closures (`map`,
  `filter`, `fold`, `any`, `all`, `for_each`, `find`) or iterator values
  (`zip`, `enumerate`, `chain`, `take`, `skip`, `cycle`, `peekable`) are
  left out; `enumerate`/`zip` in `for` are a loop's business, not a range
  value's. Each gets a message saying which kind it is, and `sum`, `count`,
  `min`, `max`, `nth` a help with the form that works.
- **A program's own `Range` or `RangeInclusive`** (a struct or enum of
  that name) takes the name, as Rust's ranges aren't in its prelude
  (tests/run/recursion.kl declares `struct Range`); `a..b` is the built-in
  type all the same, shown as `Range<i64>`. Not reserved as `Option` is.
- **`..` is Rust's loosest operator** but assignment, and not
  associative: `r == 0..10` is `(r == 0)..10` (an error), so a comparison
  needs `r == (0..10)`, as in Rust.
- **Through a pointer** a range's methods and `Range`'s fields work (as an
  `Option`'s methods do); `for i in p` over a pointer doesn't (write
  `*p`), as Rust's `for` over `&Range` doesn't.
- **Not across C** (coordinator's decision), refused as a tuple is: a
  range has no C type. Not in struct patterns (`Range { start, end }`):
  `match` binds a whole range or compares it with `==`.
- **Printing as Rust's `Debug`** (coordinator's decision): `0..10`,
  `0..=10`, inside values too (`Some(1..2)`); `==`/`!=` compare both ends.

Invariants for a reviewer to attack:

1. The IR of every program not using Q2's patterns is byte-identical
   (tests/ir.sums: only new programs added): `Pat::flat` is false only
   for the new `Range` and `At`, and `..` expands to `_` in the HIR.
2. Coverage: a piece of an integer column is inside or apart from every
   range heading the rows (cuts at each `a` and `b + 1`, in i128, so
   `u64.MAX + 1` and `i64.MIN` are no overflow); `Ctor::covers` is
   containment, so `specialize` by a piece keeps exactly the rows whose
   range holds it. A column with no range heading it is the old default
   rows, so earlier verdicts on strings, enums and bools are unchanged,
   and so are integers' (only the witness text changed).
3. `hir::Pat::Range(lo, hi)` has `lo <= hi` in the type's signedness;
   the lowering compares with `sge/sle` for signed types and `uge/ule`
   for unsigned, and leaves out a compare at the type's limit.
4. `x @ p` by move never moves an owner part as well as the whole: the
   checker refuses any owning name in p when x owns and binds by move;
   the borrow graph reads p's copy parts before the whole moves (moves
   happen after the guard).
5. A view x of the whole is a borrow of the scrutinee's place (through
   the match's hold when it has one), never a move; lowering binds the
   same address `bind_parts` would for a part.
6. `rest_slots` gives exactly n slots or an error; coverage's
   `nested_ors` maps a tuple's or variant's patterns with `..` to their
   values the same way.

Range values (Q2-3):

7. The IR of every program without range values is byte-identical: the
   range types are interned only when a range value or type is met, after
   the program's structs; `for i in a..b` and `(a..b).rev()` still become
   Q's `ForIter::Range` (the parser's `range_chain` takes the new
   `ExprKind::Range` apart into the same AST); `a[i..j]` parses its bounds
   without ranges.
8. A range value is evaluated once wherever both ends are read: `for`
   (`range$`), `contains`, `is_empty` and `len` (the receiver in a hidden
   local before the argument).
9. `len()` never overflows silently: the width `end - start` in u64 is
   exact for every T (two's complement, |width| < 2^64), the `+ 1` of
   `..=` is reached only when the width isn't u64.MAX, and only a 64-bit
   T can have that width.
10. A `RangeInclusive`'s fields are unreachable by name (field access,
    assignment and `&r.start` all go through `field_access`, which refuses
    them), so `start()`/`end()` are its only readers; they give values,
    not places (the review's M1), so nothing writes or points into them.
11. `.rev()` and `.step_by(k)` never make a value: `range_method` refuses
    them unless the call is one of the current `for` loop's
    `adapter_calls` (the outermost chain of its sequence; saved and
    restored around nested loops), and then the loop takes them.

Checked against brute force (~/.cache/kl-quick2-tmp/oracle, gen.py and
wit.py): 4800 random matches on i8, u8 and (u8, bool) with literals,
ranges of every form, alternatives and `_`: every arm's and alternative's
reachability and every match's exhaustiveness as klc says, and 1200
non-exhaustive ones whose listed ranges are exactly the values missed.

Tests: tests/run/range_patterns (every integer type, near their limits,
characters, exclusive and half-open ranges, `T.MIN`/`T.MAX`, full covers
without `_`, nested, in if let, while let, let-else, let and match
values), at_patterns (copies, owners by move with copy parts, views,
through an index, in a tuple with a guard, let, let-else, while let;
leak-checked), rest_patterns, range_overlap (the warning); tests/fail/
range_pattern_errors, range_exhaustiveness, at_pattern_errors,
rest_pattern_errors, and match_errors/exhaustiveness updated (the new
witnesses); tests/lsp `patterns_q2` (hover on `@` bindings, a view one,
`u8.MAX` as a bound; rename of an `@` binding from a use and from its
declaration; completion after); tests/debug `lldb_patterns` (x and the
names inside as locals); src/fmt_tests.rs `pattern_syntax_q2`; the
guide's new examples (chapters 3 and 7).

Range values' tests: tests/run/range_values (values of several types near
the limits, fields, methods, copies, globals, structs, arrays, `Option`,
tuples, pointers, `for` with adapters over variables, fields, elements and
calls evaluated once, a struct's own `rev`, `format`/`assert_eq`; every
target, checked), range_len_panic; tests/fail/range_value_errors,
range_value_syntax, range_value_open, range_value_chain,
range_value_shadow (a program's own `Range`), quick_errors (its
range error is now `(0..10).rev()` as a value) and option_types (the
note); tests/lsp `range_values` (hover, completion, signature help, no
rename); tests/debug `lldb_range`; tests/doc (a range in a signature);
src/fmt_tests.rs `range_values_q2`; doc_builtins.rs's doc tests; the
guide's chapter 3 example.

Known limitations (the guide's chapter 18): range bounds are literals and
`T.MIN`/`T.MAX` only (Kl's `const`s can't be patterns); no ranges of f64
or strings; strings infinite for exhaustiveness; the overlap warning only
at the top of a match; no names in `|` alternatives; through a writable
view, `x @ p` with views among p's names binds read-only views (since the
review's N2: copies leave x writable), and x of the whole is read-only in
the arm's guard (M2); a plain name still
can't bind a whole owner through a view at the top (`x @ _` can). Range
values: `.rev()`/`.step_by(k)` only in `for`, no other adapters, no
half-open values, integers only, not across C, no struct patterns of a
range, no `len()` of a `RangeInclusive` of 2^64 values (a panic).

- **Q2-2** (README's Q2 section, this section, OPEN_ITEMS: §1c's Q2 row,
  §2's patterns).
- **Q2-3, range values** (item 4: the language, its tools, tests and the
  guide's chapters 3 and 18):
  - Types (types.rs `BuiltinStruct`, `StructDef::generic`,
    `Structs::range`, `range_of`): `Range<T>` and `RangeInclusive<T>`, T
    an integer type, built in as `Option` is: each instantiation an
    ordinary struct in the struct table, interned when first met (also
    while bodies are checked), named as written (`Range<i64>`), with the
    fields `start` and `end`. So layout, copies (it owns nothing and holds
    no view: plain data), `==`, `clone`, DWARF (a structure type of that
    name) and the language server's tables are a struct's. names.rs
    resolves `Range<T>`/`RangeInclusive<T>` when the program has no type of
    that name (one argument, an integer type), and records the name's use
    for hover (`Def::Builtin("Range")`). LLVM names them
    `%"struct.Range<i64>"` (lower.rs `struct_ty_name`).
  - Syntax (parser.rs `range_expr`, `expr_no_range`): `a..b` and `a..=b`
    are expressions anywhere, Rust's loosest operator but assignment
    (`ExprKind::Range`, which Q had only in parentheses); not chainable;
    `..b`, `..`, `a..` are errors naming Rust's RangeTo, RangeFull and
    RangeFrom. An index's or slice's bounds (`a[i..j]`) are parsed without
    ranges, so slices are unchanged. A `for` loop's head is parsed as an
    expression and `range_chain` takes a range (with adapters, in
    parentheses) apart as before, so `for i in a..b` and `(a..b).rev()`
    give Q's `ForIter::Range`, unchanged.
  - Checking (check/range_values.rs): `range_lit` is a `StructLit` of the
    ends, typed by `range_bounds` (Q's typing of a `for` loop's bounds,
    now shared: a literal takes the other end's type, else the expected
    range's T, else i64). `range_field`: a `Range`'s `start`/`end` are
    ordinary fields; a `RangeInclusive`'s are refused with a fix to
    `.start()`. `range_method` (from check.rs `call`, as `Option`'s
    methods are): `start()`/`end()` of a `RangeInclusive` are its fields;
    `contains(x)`, `is_empty()` and `len()` are HIR over the receiver in a
    hidden local (evaluated once, then x): `start <= x && x < end`
    (`<=`), `start >= end` (`>`), and `if start < end { end as u64 -
    start as u64 } else { 0 }` (`+ 1` for `..=`, after a panic when the
    width is u64.MAX, only for 64-bit T). `.rev()`/`.step_by(k)` on a
    range anywhere but a `for` loop's head, and any other method, are
    errors with notes for the adapters that need closures or iterator
    values and help for `sum`, `count`, `min`, `max`, `nth`.
  - `for` (check.rs `for_loop`, `ForIter::Each`): `adapter_calls` lists
    the `.rev()` and `.step_by(k)` calls at the top of the sequence
    (`FnChecker::range_adapters`), and the sequence is checked as any
    expression; `range_method` takes each of those calls on a range as an
    adapter (noted in order, giving the range itself), while on anything
    else they are its own methods (a struct's `rev`, an enum's or a
    module's function). If the sequence is a range value,
    `range_value_loop` stores it in a hidden local and makes the loop
    `for` makes of a literal range on its ends (`ForRange` for a name
    without adapters, else Q's `stepped_range`).
  - Printing (lower/print.rs): `start..end` / `start..=end`, Rust's
    `Debug`, at the top and inside values. kl_lldb.py `range_summary`
    (`0..10`); cabi.rs refuses a range across C as a tuple is.
  - Tools: completion after `r.` (a `Range`'s fields and methods, a
    `RangeInclusive`'s methods), hover on the type, a field, a method;
    signature help (lsp_sig.rs); no rename of a built-in field;
    doc_builtins.rs's "Ranges" group (the two types, the fields, each
    method, with doc tests); the grammars highlight `Range` and
    `RangeInclusive` as built-in types (VS Code extension 0.5.5).
  - A klc fmt bug the new files exposed (fmt_tests.rs `fuzz_mutations`
    draws its mutants from the repository's files, so new files change
    them): `0 .0`, a tuple field of an integer literal, was joined into
    the float `0.0` (an internal error, nothing written). fmt.rs `space`
    keeps the space when an integer not after a `.` is followed by `.`
    and an integer (`t.0.1` stays tight).

- **Q2-5, the TLB instructions and SYSCALL** (2853a1f; item 5):
  - lib/cpu.kl: `unsafe fn tlbwi()`, `tlbr()`, `tlbp()`, `tlbinv()` and
    `unsafe fn syscall(n, a0, a1, a2, a3, a4, a5) -> i64`, `#[intrinsic]`
    as H's, with doc comments (tested examples) and the table.
  - Checking (check.rs `intrinsic_ok`): the TLB ones are refused under
    klausscpu-linux as H's privileged intrinsics ("the TLB instructions are
    privileged: under Linux the TLB is the kernel's"); `syscall` is allowed
    in user mode and refused on bare metal ("asks the kernel for a system
    call, and a bare-metal program has no kernel").
  - Lowering (lower.rs `intrinsic`): on KlaussCPU the TLB instructions are
    inline asm (`tlbwi`, side-effecting, memory clobbered); on the PC a
    call of the mock's `kl_cpu_tlb(op)`. `syscall` is a call of klrt.c's
    `kl_cpu_syscall` on both targets that have it: under Linux it writes
    Kl's buffered stdout out, then runs SYSCALL with musl's register
    binding (n in r12, arguments r0–r5, result r12; checked in the
    disassembly); on the PC (the mock) `read` 63, `write` 64, `getpid` 172
    and `gettid` 178 become the PC's own calls, every other number gives
    -38 (ENOSYS), each logged (`syscall write @0x40 -> 0x6`).
  - The mock's TLB (klrt.c): 32 entries of {TLB_HI, TLB_LO} with the bits
    klausscc keeps; TLBWI/TLBR at TLB_INDEX[4:0]; TLBP a valid entry of
    TLB_HI's VPN, global or of TLB_HI's ASID (hit: the index; miss: P set,
    the index kept); TLBINV clears every V; each logged.
  - `syscall` joins cabi.rs's RUNTIME_LIBC (an `export fn syscall` would
    take the C library's place).
- **Q2-6, `#[repr(packed(N))]`** (2a38e1b; item 6):
  - attrs.rs: `packed(N)` with N a power of two from 1 to 65536
    (`align_arg`, with a note for packed); `attrs::Repr::packed` and
    `StructDef::packed` are `Option<u128>` (Some(1) for `packed`); with
    `align(N)` the same error as `packed` (Rust's E0587).
  - Layout (types.rs `struct_layout`, `field_offsets`): each field at a
    multiple of min(its alignment, N), the struct's alignment min(its
    largest field's, N), its size a multiple of that (Rust's, C's `#pragma
    pack(N)`). A `packed(N)` struct with N > 1 is an explicit LLVM layout
    (`struct_explicit`: a packed LLVM struct with its padding written);
    `packed(1)` keeps H's `<{ ... }>`.
  - Misaligned fields: only a field aligned beyond N (check.rs
    `misaligned`, lower.rs `field_ptr`, `aligned_copies`): its loads and
    stores say `align 1`, a pointer or slice to it is refused (E0793);
    a pointer to any other field is fine.
  - DWARF members at most N-aligned (debuginfo.rs); hover shows
    `#[repr(packed(N))]`; klc fmt keeps it.
- **Q2-7, the heap for types aligned beyond 8** (29c2fcd; item 7):
  - klrt.c: `heap_get(bytes, align)` is malloc for 8 or less, else the C
    library's `posix_memalign` (glibc's, musl's, picolibc's); its blocks
    go back with `free` as any other, so `free`, the leak count and the
    checked allocator's table are unchanged. `kl_alloc_aligned(n, size,
    align, loc)` (zeroed) and `kl_dyn_reserve_aligned(d, extra, size,
    align, loc)`, whose growth takes a new aligned block, copies and frees
    the old (realloc keeps only malloc's alignment); a checked build never
    reallocs anyway (the old block stays, poisoned).
  - Lowering: `alloc(T)`, `alloc([]T, n)` (lower.rs `alloc`), `append` to
    a `[dyn]T` and `clone`'s copies of boxes, slices and `[dyn]`s
    (`heap_alloc`) call the aligned functions only for a type aligned
    beyond 8 (declared then), so every other program's IR is unchanged.
  - H's refusals are gone: check.rs `heap_align`, names.rs
    `dyn_overaligned`/`heap_overaligned`/`dyn_align_error` and
    `Globals::dyn_align_reported`; tests/fail/dyn_overaligned became
    tests/run/heap_aligned.
  - `posix_memalign` joins cabi.rs's RUNTIME_LIBC.
- **Q2-8, orderings and atomics on bool** (9e0784f; item 8):
  - lib/atomic.kl (`use atomic;`, `use atomic.{Ordering};`): `pub enum
    Ordering { Relaxed, Release, Acquire, AcqRel, SeqCst }` (Rust's order),
    `#[intrinsic] fn fence(order)` and `compiler_fence(order)`, with doc
    comments and a tested example.
  - hir.rs: `AtomicOrder` (LLVM's names: monotonic, release, acquire,
    acq_rel, seq_cst), `AtomicOrders` (the ordering, and a
    `compare_exchange`'s on failure), `H::Atomic` gains them (`SEQ_CST`
    when the program gives none); `AtomicOp::FetchNand`, `on_bool`.
  - Checking (check.rs `atomic`, `atomic_orders`, `ordering_const`): an
    operation takes its values, then optionally its ordering (one; a
    `compare_exchange` both or neither); each a constant variant of
    `atomic.Ordering` (checked with that type expected); Rust's
    `invalid_atomic_ordering` rules in its words (a load not `Release` or
    `AcqRel`, a store not `Acquire` or `AcqRel`, a failure ordering not
    `Release` or `AcqRel`); `atomic.fence`/`compiler_fence` in
    `intrinsic_ok` (a constant, not `Relaxed`). On a bool (a `shared var`,
    an element of a shared array, `*bool`): `load`, `store`, `swap`,
    `compare_exchange`, `fetch_and`, `fetch_or`, `fetch_xor`,
    `fetch_nand`; the arithmetic is an error naming those.
  - Lowering (lower.rs `atomic`): the ordering in each instruction
    (`seq_cst` as before when none was given, so the IR of every earlier
    program is byte-identical); a bool as an `i8` 0 or 1 (`zext` before,
    `icmp ne 0` after); a bool's `fetch_nand` as Rust's AtomicBool does it,
    `xor 1` when the value is true and `xchg 1` when false (LLVM's byte
    `nand` would store 0xFE or 0xFF); `fetch_nand` on an integer is LLVM's
    `nand`. The fences: `fence ORDER`, and `fence syncscope("singlethread")
    ORDER` for `compiler_fence`.
  - Tools: doc_builtins.rs's atomics entry and group (bool, `fetch_nand`,
    the orderings), signature help for the atomic operations with and
    without an ordering (lsp_sig.rs), the guide's chapters 10, 16 and 18.
- **Q2-9** (README's Q2 section, this section, OPEN_ITEMS: §1c's Q2 row,
  §3's intrinsics, atomics and layout).

Decisions for items 5–8 (**decided by Claude, approved by Graham on 2026-11-25**;
the coordinator's are marked so), and why:

- **Intrinsics named after the ISA, the TLB ones `unsafe` and bare metal
  only** (coordinator's decision). All four are `unsafe`, TLBR and TLBP
  too, though they only change TLB_HI/LO/INDEX: one rule for the TLB's
  instructions, and they overwrite registers a TLB-miss handler relies
  on. On the PC the mock models the TLB (32 entries, klausscc's
  semantics), so `tlbp` and `tlbr` give real answers there and
  tests/hw/cpu_tlb prints the same on the mock and klausscc.
- **`syscall(n, a0, a1, a2, a3, a4, a5) -> i64`, all six arguments
  always**: Kl has no variadic or optional arguments (Rust's
  `libc::syscall` is variadic; the `syscalls` crate has `syscall0` to
  `syscall6`); one function, as the instruction takes all six registers,
  pass 0 for the rest. The **raw result** (a negative errno), as the
  instruction (and the kernel ABI) gives it, not libc's -1 and `errno`.
  `unsafe`: the kernel follows the pointers.
- **`syscall` writes Kl's buffered stdout out first**, so a `write(1, ...)`
  lands after what `print` wrote before it: output in order costs one
  `fflush`, and the mock and the board then print alike.
- **No `syscall` on bare metal**: SYSCALL raises an exception, Kl's
  runtime installs no vector (the CPU parks), and Kl can't write an
  exception handler; a program that installs its own vector from C can
  raise it from C. A compile error is the safest; it can be lifted later
  without breaking anything.
- **On the PC the mock translates four calls**: `read`, `write`, `getpid`
  and `gettid`, whose generic numbers (the board's table) differ from
  x86-64's; every other number gives -38 (ENOSYS), what Linux gives for
  an unknown one, so nothing unlisted reaches the PC's kernel; each call
  is logged as a register access is. Passing numbers straight through
  would run a different call on the PC; refusing would make such a program
  untestable there.
- **`packed(N)` as Rust and C** (coordinator's decision); N up to 65536,
  H's largest alignment (Rust allows 2^29). A `packed(N)` struct holds
  plain data only, as `packed` (one rule; generated code that assumes
  alignment, `append`, slices' headers, tags, isn't reached through one),
  and no `align(N)` type, as Rust's E0588. A possibly misaligned field is
  accessed `align 1` (byte-wise), as H's, not `align N`: one mechanism,
  always correct, at some cost for N > 1.
- **The heap's alignment by `posix_memalign`** rather than over-allocating
  inside klrt.c: all three C libraries have it, `free` takes its blocks,
  so the free path, the leak count and the checked table needed no
  change; the aligned functions are new symbols called only for
  over-aligned types, so every other program's IR is byte-identical.
  `String` needs nothing (its bytes are 1-aligned).
- **Orderings in lib/atomic.kl** (coordinator's spelling and rules):
  optional last arguments, constants, Rust's invalid combinations refused
  in the words of rustc's `invalid_atomic_ordering` lint (Kl refuses at
  compile time what Rust panics on at run time). A `compare_exchange`
  takes both orderings or neither; a failure ordering stronger than the
  success one is allowed (Rust 1.64). `use atomic.{Ordering};` works (the
  checker expects the type, so `Ordering.X` resolves). `fence` and
  `compiler_fence` are cheap and added; a `Relaxed` fence is an error
  ("memory fences cannot have `Relaxed` ordering"); `cpu.fence()` stays.
- **Atomic bools as Rust's AtomicBool**: `load`, `store`, `swap`,
  `compare_exchange`, `fetch_and`, `fetch_or`, `fetch_xor`, `fetch_nand`;
  an `i8` holding 0 or 1, read back as `!= 0`; `fetch_nand` by a branch on
  the value (as Rust does). `fetch_nand` was added to the integers too
  (Rust has it; LLVM's `nand`). Not added: `fetch_not` (Rust 1.81;
  `fetch_xor(true)` is the same), `fetch_update` (needs closures).
- **The orderings change little on KlaussCPU, and the guide says so**:
  one in-order core, `shared` accesses volatile, every read-modify-write
  the same `__sync_*` call whatever its ordering (klausscpu-llvm, checked
  with llc), fences only a compiler barrier (MEMBARRIER); an ordering
  only lets the compiler move other memory accesses across a load or
  store.

Invariants for a reviewer to attack (items 5–8):

12. Every recorded IR hash is unchanged: without an ordering an atomic
    operation is `seq_cst` (and `seq_cst seq_cst` for `cmpxchg`) in the
    same text; `kl_alloc`/`kl_dyn_reserve` are still what a type aligned
    to 8 or less gets; `packed` (1) keeps `<{ ... }>`; the new intrinsics'
    declarations appear only when used.
13. A bool's atomic operation never stores anything but 0 or 1: stores,
    swaps and `compare_exchange`'s new value are `zext i1`; `and`, `or`,
    `xor` of 0/1 stay 0/1; `fetch_nand` is `xor 1` or `xchg 1`.
14. A load never carries `release`/`acq_rel`, a store never
    `acquire`/`acq_rel`, a `cmpxchg` failure never `release`/`acq_rel`; a
    fence is never `monotonic` (LLVM rejects each).
15. A field of a `packed(N)` struct is at a multiple of min(its alignment,
    N); the struct's alignment is min(its largest field's, N); a field
    aligned beyond N is the only one that may be misaligned, and is in
    `under` (accessed `align 1`), refused as a view, copied in `==`.
16. Every block from `posix_memalign` is given back by `free` (or kept,
    poisoned, in a checked build); a `[dyn]` of an over-aligned type never
    goes through `realloc`.
17. SYSCALL is never emitted for bare metal, and the mock never passes a
    number it didn't translate to the PC's kernel.

Tests (items 5–8): tests/run/cpu_syscall (x86 and the board's Linux),
packed_n, ffi_packed_n (with pack.c: `#pragma pack(2/4/8/16)`, nested,
read and filled by C at odd addresses), heap_aligned (32- and
4096-aligned: alloc, slices, `[dyn]` growth, clones in tuples, `Option`,
variants; leak-checked), atomic_orderings (each operation with each valid
ordering, both `compare_exchange` orderings, the fences), atomic_bool (the
truth tables, the bytes in memory); tests/hw/cpu_tlb (the mock and
klausscc), atomic_bool_irq (bare metal: a bool flipped and a `Relaxed`
counter against a timer interrupt every 2003 cycles, an `Acquire` swap of
a flag the handler sets with `Release`); tests/fail/cpu_tlb_linux,
cpu_syscall_baremetal, packed_n_errors, atomic_order_errors, and
layout_errors/atomic_errors updated (what is now allowed); tests/lsp
`hardware_q2` and `atomics_q2`; tests/debug `lldb_packed`; tests/doc (the
`cpu` page's new functions, the `atomic` page); fmt_tests
`hardware_syntax`; lib/cpu.kl's and lib/atomic.kl's doc tests; the guide's
new examples (chapters 14 and 16). Each on x86 (-O0, -O2, -g, checked),
built for klausscpu-linux (normal and checked), and run bare metal on
klausscc where its targets say.

Known limitations (items 5–8): the TLB instructions are illegal on a
bitstream without the TLB (the CPU stops), and no test turns translation
on; `syscall` has no shorter forms, isn't on bare metal, and the mock
knows four calls; a misaligned `packed(N)` field is accessed byte-wise even
where N-wide accesses would do; an ordering must be a constant; no
`fetch_not`; no atomics on f64 or C-like enums; the bare-metal board kit
(tests/board-baremetal.sh) takes only examples, so the bare-metal TLB and
atomic-bool tests run on klausscc, not the board.

- **Q2-10, `every` under Linux: a one-shot timer for the next due
  handler** (c5c6db5; item 9):
  - Runtime (klrt.c `kl_every_start_several(n, ms, bodies, next)`,
    `every_dispatch`, `every_arm`, `mono_ns`): a POSIX timer
    (`timer_create(CLOCK_MONOTONIC)`, `SIGEV_SIGNAL` with SIGALRM, so
    `critical`, `wait until`, the handler rules and `os.sleep_ms`'s
    deadline loop are unchanged), armed one-shot with `TIMER_ABSTIME` for
    the earliest deadline. The SIGALRM handler reads CLOCK_MONOTONIC once,
    runs each due handler once (in deadline order, those due together in
    declaration order), sets its next deadline to the last plus its period
    (the first multiple after now when a whole period was missed), and
    re-arms; a deadline already past fires again at once. `every_stop`
    disarms it at exit. Deadlines are i64 nanoseconds.
  - Lowering (lower.rs `every_dispatcher`, `start_handlers`): hosted,
    several `every` give three tables, `@kl.every.ms` (the periods),
    `@kl.every.bodies` (the bodies `kl_every_body.K`, in declaration order)
    and `@kl.every.next` (room for the deadlines), and main calls
    `kl_every_start_several`; no dispatcher in the IR, so no tick counters
    and no artificial subprogram (the bodies, called through pointers, are
    never inlined, so a breakpoint in one is hit at -O2 in its own frame,
    under the runtime's `every_dispatch`). One `every` keeps
    `kl_every_start` (setitimer), bare metal Q's gcd tick and dispatcher:
    their IR is byte-identical.
  - check.rs: the gcd warning (`every_tick_cost`) is gone. cabi.rs:
    `timer_create` and `timer_settime` join RUNTIME_LIBC.
  - Measured on x86 (tests/run/every_fast_tick's handlers, 7 ms and 11
    ms, for 3003 ms): 663 SIGALRMs (strace), exactly 3003/7 = 429 and
    3003/11 = 273 runs (429 + 273 less the 39 coincidences); 3003 signals
    before. The same counts with 48 busy processes on the 24 CPUs.
- **Q2-11, scientific notation** (4a1efb1; item 10's `{:e}`):
  - klrt.c `kl_f64_sci(s, x, places, width)`, integer-only on N's exact
    decimal: `places < 0` takes N's shortest digits (`dec_shortest`, as
    `print`), otherwise the exact decimal rounded once at `places + 1`
    significant digits (`dec_round`: to nearest, a tie to even, as
    `kl_f64_fixed`; a carry to 10 moves the exponent); one digit, the
    point and the rest, `e` and the exponent (`fmt_i64`: no `+`, no
    leading zeros); zero is `0e0` (`-0e0`, `0.000e0`); NaN and the
    infinities as `print`; right-aligned in `width` with spaces, into a
    String or to stdout, as `kl_f64_fixed`. About 3.5 KiB of stack, no
    allocation (handlers may use it); about 3500 instructions on
    KlaussCPU (tools/float_cost.kl, on klausscc).
  - lib/fmt.kl: `fmt.sci(&s, x, width)`, `fmt.print_sci(x, width)` (Rust's
    `{:e}`), `fmt.sci_fixed(&s, x, places, width)`,
    `fmt.print_sci_fixed(x, places, width)` (`{:.Ne}`; a panic above 65535
    places, as `fixed`), with doc tests and a `klc test` test. As f64
    functions of a library they are lowered only when used, so programs
    using `fmt` keep their IR.
  - Checked against rustc 1.99: every case of the brief, and 4000 random
    f64s (random bits, short decimals, ties at the last place) with random
    places 0..25, `{:e}`, `{:.Ne}` and `{:15e}`: identical
    (~/.cache/kl-quick2-tmp/q2d/rs, gen.py).
- **Q2-12, f64's constants** (c48c9e9; item 10's constants):
  - check/float.rs: `F64_CONSTS` has all 19 of Rust's
    `std::f64::consts` and f64's 7 float associated constants (26),
    their values Rust's own (klc is Rust), so bit for bit Rust's;
    `F64_INT_CONSTS` the 7 integer ones with Rust's types (`MANTISSA_DIGITS`,
    `DIGITS`, `RADIX` u32; `MAX_EXP`, `MIN_EXP`, `MAX_10_EXP`, `MIN_10_EXP`
    i32), each an `H::Int` of that type. `f64.TAU()` is "a constant, not a
    function", with a quick fix removing the `()`.
  - Tools: doc_builtins.rs has one entry per constant (`f64.PI: f64 =
    3.141592653589793`, `f64.DIGITS: u32 = 15`, Rust's description), so
    hover shows the one constant; completion after `f64.` lists them all
    (the integer ones with their type as detail); klc doc's built-ins page
    lists them in the f64 group, with doc tests.
- **Q2-13** (README's Q2 section, this section, OPEN_ITEMS: §1c's Q2 row,
  §2's floating point, §3's interrupt handlers under Linux).

Decisions for items 9 and 10 (**decided by Claude, approved by Graham on 2026-11-25**; the coordinator's are marked so), and why:

- **A POSIX timer with absolute deadlines** (`timer_settime(...,
  TIMER_ABSTIME, ...)` on CLOCK_MONOTONIC) rather than `setitimer`
  re-armed with "deadline - now": no window between reading the clock and
  arming, and the deadlines live on the clock the timer counts. It
  signals the same SIGALRM, so nothing else in the runtime changed. Both
  C libraries have it (glibc 2.34+ in libc; the board's musl: checked in
  its libc.a), and the board's kernels are built with
  CONFIG_POSIX_TIMERS=y (which `setitimer` needs too). If `timer_create`
  fails the program says so and exits with 1.
- **The dispatcher in the runtime**, not in klc's IR: the clock, the
  deadline arithmetic and the timer are the runtime's business, and the
  IR is only tables. A side effect: the bodies, called through pointers,
  are never inlined, so Q's artificial debug subprogram isn't needed
  under Linux (bare metal keeps it).
- **Missed runs are lost, not made up** (the brief's first option): a
  handler whose deadline passed a period or more ago runs once and moves
  to the first multiple of its period after now. Catching up would run a
  burst of back-to-back handlers after a stall (a debugger stop, a loaded
  machine), repeating hardware actions and starving `main`, without
  bound if a handler is slower than its period. It is also what one
  `every` (an overrun SIGALRM is pending only once) and bare metal (a
  latched interrupt) do, so all three behave alike.
- **No drift**: each next deadline is the last plus the period, never
  "now plus the period", so a late run doesn't move the later ones and the
  handlers stay in step (the coordinator's requirement).
- **Order: by deadline, ties in declaration order**. Handlers due at the
  same time run in declaration order (the coordinator's, as before); a
  late wake-up that finds handlers due at different times runs them in
  the order of their deadlines, as a timely one would have, and as bare
  metal's tick counting does after a late tick. (Declaration order there
  would let a delay reorder them: tests/run/every_several's `ABAAB...`
  would become `AAB...`.)
- **One `every` stays periodic** (`setitimer`): Linux's interval timer
  re-arms from its own expiry, not from when the signal was handled, so
  it is already drift-free, one signal per period; its IR stays
  byte-identical.
- **The warning removed**: under Linux a signal comes only when a handler
  is due, so the gcd no longer matters there; on bare metal a tick is an
  interrupt and a few instructions, and it never warned there.
- **Bare metal unchanged**: the timer has only TIMER_PERIOD, a period whose
  write resets the counter (MMIO_MAP.md), no compare register and no
  one-shot mode, so arming it for each next deadline would drift by the
  cycles between the interrupt and the write, every time. The gcd tick
  stays (an interrupt and a few instructions per tick).
- **Names `fmt.sci` and `fmt.sci_fixed`** (with `print_` forms, as `fixed`):
  `exp` would read as eˣ (`x.exp()` is f64's method), and "sci", for
  scientific notation, is the form's usual name; `sci_fixed` is `sci` with a
  fixed number of places, as `fixed` is. Two functions rather than one with
  a sentinel `places` (a u64 in `fixed`): no hidden special value.
- **No `{:E}`** (upper case): rare (C's `%E`), and it would add four more
  functions; nor a `+` flag or another alignment (as `fixed` has none).
- **The constants are Rust's stable ones**: all of `std::f64::consts` and
  of f64's associated constants in Rust 1.99; the unstable ones
  (`more_float_constants`: PHI, EGAMMA, SQRT_3, FRAC_1_SQRT_3,
  FRAC_1_SQRT_PI, FRAC_1_SQRT_2PI) wait for Rust. The integer ones have
  Rust's types, u32 and i32, so `let n: i64 = f64.DIGITS;` is an error as
  in Rust (`as i64`). One reference entry per constant, so hover shows its
  type and value.

Invariants for a reviewer to attack (items 9 and 10):

18. Every handler's deadline is always start + k × period for some k ≥ 1
    (each change adds a positive multiple of the period); a handler never
    runs before its deadline (the clock, monotonic, is read before the
    comparison); in one wake-up each runs at most once (its new deadline is
    after `now`).
19. After `kl_every_start_several` and after every dispatch the timer is
    armed for the minimum of the deadlines; at exit SIGALRM is blocked,
    then the timer disarmed (the review's N1 reversed the two); nothing
    else arms it.
20. Only programs with several `every` change their IR, and only for the
    two Linux targets; no program changes for the constants or for `fmt`
    unless it uses the new names.
21. `kl_f64_sci` pads by exactly the length it then writes (sign, one
    digit, the point and `frac` digits when `frac > 0`, `e`, the
    exponent's digits), for every value, special or not.
22. `{:.Ne}` rounds the exact decimal of the f64 (at most 767 significant
    digits, below DEC_MAX, so `trunc` is 0) once, at N + 1 digits, a tie to
    even; `{:e}` prints exactly `print`'s digits.

Tests (items 9 and 10): tests/run/every_fast_tick (no warning; a sleep
with the signals coming), every_several (its comment), tests/debug
`lldb_every` (the body's own frame under `every_dispatch`); tests/run/
float_sci (the brief's cases and more, every target; each line rustc's
output), float_sci_places (the 65535-places panic), float_consts (each
constant printed, in scientific notation and as its bits, against Rust's;
the integer ones' types; constants in a top-level `let`); tests/fail/
float_const_errors; lib/fmt.kl's doc tests and `scientific` test; the
language server's `floats` test (hover on a constant and an integer one,
completion with types), the unit test `quick_fix_f64_constant_called`;
the guide's chapter 2 example.

Known limitations (items 9 and 10): under Linux several `every` need POSIX
timers in the kernel (the board's have them); on bare metal they still
tick at the gcd of their periods; a run missed by a period or more is
lost on every target. No `{:E}`, no `+` flag or left alignment in `fmt`;
f64's constants aren't patterns (Kl's `const`s aren't either); Rust's
unstable constants are left out.

- **Q2-14, calling C variadic functions** (91947be; item 11):
  - Syntax: the token `...` (lexer.rs `DotDotDot`), last in an `extern fn`'s
    parameters after at least one named one (parser.rs `variadic_dots`;
    `ast::FnDecl::variadic`, `names::FnSig::variadic`, `hir::Func::variadic`);
    on an `export fn` or a Kl function, first, or not last: errors.
  - Checking (check/varargs.rs, from check.rs `named_call`): the named
    parameters as before ("takes at least N arguments" when fewer), then
    each further value checked without an expected type and promoted with
    an `H::Cast` (bool, i8, i16, u8, u16 to i32); an untyped integer literal
    checked as an i32 (an error naming `as i64`/`as u64` when it doesn't
    fit), `null` as a `*raw u8`; every other type refused, with cabi.rs's
    reason where it has one. borrow.rs `call` takes an argument beyond the
    parameters as a parameter of its own type, so a view passed through
    `...` is borrowed (and a `*T` may be written) for the call.
  - names.rs `c_names`: C_VARIADIC's refusal only without `...` (a quick fix
    adds `, ...`); two declarations of one C function agree on `...` too
    (`show_sig` writes `fn(i32, ...) -> i64`).
  - Lowering (lower.rs `c_call`): `declare RET @f(PARAMS, ...)`; the call
    names the function type (`call signext i32 (ptr, ...) @printf(...)`,
    the declaration's types without attributes), the named arguments as
    before, then each value a scalar of its type with `cabi::vararg_ext`
    (KlaussCPU: `signext` on every i32/u32; x86_64: none), as clang (checked
    with x86_64 clang, klausscpu-clang and the bare-metal clang on
    `printf("%d %f", i, d)` and a mixed `vf(n, ...)`); LLVM sets x86-64's
    %al for the xmm arguments itself.
  - Tools: hover and klc doc show `...`; signature help keeps `...` the
    active parameter after the named ones; klc fmt spaces it as a
    parameter.
- **Q2-15, C globals** (996c2de; item 13):
  - Syntax (parser.rs `extern_global_decl`, `at_extern_global`): `[pub]
    extern let|var NAME: T;` (`extern` a word only before `fn`, `let`,
    `var`); no type, or a value, is an error (the value's with a fix
    removing it). `ast::GlobalDecl::extern_`, `names::GlobalSig::extern_`
    (and `constant()`: a `let` that isn't extern), `hir::Global::extern_`.
  - names.rs `c_globals`: the type plain C data (`cabi::problem` at
    `Pos::Memory`, and no `*T`/`*const T`: "declare it `*raw u8`"); not
    `errno` (thread-local; the hint names `__errno_location`), not a
    runtime name, not a C function's symbol; two declarations of one C
    global in different modules must have one C type. Attributes refused.
  - check/c_globals.rs: the HIR declaration (an unused `()` value), and
    `c_global` for every use of the name (check.rs's name lookup, also
    `m.NAME`): `unsafe` needed (counted as a use of it), an error in a
    top-level variable's value; `length_ok` refuses it as an array length,
    the constant evaluator never sees one. An `extern let` is read-only by
    the existing `let` rules (`&` gives `*const T`). The handler analysis
    skips C globals (they can't be `shared`; `unsafe` is the promise).
  - Lowering: `@NAME = external global T, align A`, once per C symbol;
    `global_addr` gives `@NAME` for loads, stores and `&`. No debug
    information (clang emits none for an `extern` declaration; lldb finds
    the variable in C's DWARF: tests/debug `lldb_ffi`).
  - Tools: hover `extern var counter: i32` and "C global `counter`: every
    use needs `unsafe`"; rename refused (the name is C's symbol); klc doc
    (`extern var`, a "C global" badge, no value); the grammars highlight
    `extern` before `let`/`var` (VS Code extension 0.5.6).
- **Q2-16, a Kl library for C** (3573c0e; item 14):
  - `klc build --lib FILE.kl [FILE.c...] [-o OUT]` (main.rs; default
    `libFILE.a` beside FILE.kl; `--emit-ll` gives its IR): driver.rs
    `build_library` compiles the IR and runtime/klrt.c (the same `-D`
    options as a program's, `runtime_defines`) and the C files, and
    archives them (`archiver`: `KLC_AR`, else LLVM's `llvm-ar`, else `ar`);
    the header goes beside it (`header_path`: `NAME.h` for `libNAME.a`).
  - Checking (`CheckOptions::c_library`, `hir::Program::c_library`): no
    `main` needed, and one is an error; `every` and `interrupt` are errors;
    the handler and `wait until` analysis (`contexts`) takes the `export
    fn`s as the entry points.
  - Lowering: no C `main`; `@kl.lib.init`, which calls `kl_rt_init`, in
    `@llvm.global_ctors` (an `.init_array` entry glibc and musl run before
    `main`).
  - src/cheader.rs: the header (include guard, `<stdbool.h>`,
    `<stdint.h>`, `extern "C"` for C++), each export's prototype in C's
    declarator syntax (`const int16_t (*row)[3]`), the structs used, before
    their first use (a module's `shapes.Square` is `struct shapes_Square`;
    `__attribute__((packed))`, `#pragma pack(N)`, `aligned(N)`), a pointer
    to `u8` as `char *`, a raw pointer to what can't cross as `void *`, a
    C-like enum as its tag's integer (commented), C keywords as names get a
    `_`.
  - Bare metal refused (`LIB_BAREMETAL`); `klc run --lib` and `klc test
    --lib` (without `--doc`) are usage errors.
  - tests/suite.rs `// c-main: FILE.c` (`link_c_main`): the library built
    with `--lib` into its own directory (`libkl.a`, `kl.h`), the C program
    compiled with `-Wall -Werror` and linked by the target's clang (with
    `-lm`, `-static` for the board), then run (x86) or only built
    (klausscpu-linux); `ir_unchanged` records the library's IR. The guide's
    `c-main=NAME.c` blocks (tests/guide/mod.rs). tests/board.sh links them
    with klausscpu-clang; board-native.sh builds tests/run/c_library with
    the board's klc and clang.
- **Q2-17** (README's Q2 section, this section, OPEN_ITEMS: §1c's Q2 row,
  §2's C interop).

Decisions for items 11, 13 and 14 (**decided by Claude, approved by Graham on 2026-11-25**; the coordinator's are marked so), and why:

- **`...` in Rust's place and C's promotions** (coordinator's decision):
  Rust refuses narrow types through `...`; the brief asked for C's
  promotions, which make `printf("%d", byte)` work as in C.
- **An untyped integer literal is an `i32`** (the coordinator's
  recommendation): C's `int`, what `%d` reads and Rust's literal fallback;
  one that doesn't fit is an error asking for a type, never a silent `i64`
  where C reads an `int` (the test's own `-3` read as a `long` showed what
  that does: right at -O2, garbage at -O0).
- **`null` is a `*raw u8`** (C's `NULL`, a `void *`): otherwise its type
  would be unknown. A character literal is a `u8`, so an `int`, as C's
  `'a'` is.
- **C-like enums refused** through `...`, with a help `v as i64`: Kl's tags
  are any integer type (`i64` by default), so a promotion rule would pass
  an `int` or a `long` depending on the tag; an explicit cast says which.
- **Structs refused through `...`** (C allows them): `va_arg` of a struct
  follows ABI rules klc doesn't model; a pointer works everywhere.
- **A view through `...` is borrowed for the call** as a parameter of its
  type (a `*T` writable: C may write through it, as `%n` does).
- **`print` and `printf` need no flush**: Kl's runtime writes `print`
  through C's `stdout` (one buffer), so their order holds on every target
  (bare metal: both unbuffered to the UART). Only while `every` handlers
  run under Linux does Kl write straight to the file; the guide says to
  `fflush(null)` after a `printf` then, rather than changing the runtime.
- **`pub extern let/var` allowed**, as `pub extern fn`: a module's C
  global used qualified (`m.counter`), its C name still bare; several
  modules may declare one C global with one C type (one `declare`), as
  with C functions.
- **Plain data only, `*raw T` for pointers** (coordinator's list): a view
  can't be stored in a global, and a C pointer may change under Kl; the
  error suggests `*raw u8` for C's `const char *`.
- **Every use `unsafe`, `extern let` read-only, LLVM `external global`
  for both** (coordinator's decision for the first two): an `extern let`
  may name a C variable C changes, so it isn't `constant` to LLVM, and
  loads aren't volatile (Rust's extern statics aren't either).
- **No `shared` C globals, and the handler analysis skips them**: a C
  global can't be declared `shared` (C defines it; its accesses aren't
  volatile), and since every use is `unsafe`, keeping it consistent
  between a handler and `main` is the program's promise.
- **`errno` refused** with a hint (`__errno_location`), other thread-local
  C variables left to the documentation (klc can't see C's declaration).
- **No DWARF for a C global from Kl**, as clang emits none for an `extern`
  declaration: C's own debug information describes it, and lldb prints it
  in a Kl frame (tests/debug `lldb_ffi`).
- **`klc build --lib` makes a static archive** (coordinator's
  recommendation; Rust's `staticlib`) with the runtime inside, so a C
  program links one file (and `-lm` when Kl uses f64; the board's
  `-static`).
- **The runtime starts in a constructor** (the coordinator's "safest"
  option): the C program needs no call; glibc and musl run `.init_array`
  before `main`, and `kl_rt_init` (the checked stack bounds, the leak
  report's `atexit`, the mock) is all Kl's `main` does before the
  program, since Kl's top-level variables are constants in the data and
  the board's MMIO file is opened on first use. `os.args()` is empty
  (glibc passes argc/argv to constructors but musl doesn't).
- **No handlers in a library** (`every`, `interrupt`: errors): the C
  program owns the timer and signals; and **`fn main` is an error**
  (rather than an ordinary function): `--lib` on a program is a mistake
  worth catching, and renaming it is easy.
- **A header is generated** (`NAME.h` beside `libNAME.a`): cheap, since
  cabi.rs already decides each type's C shape; a pointer to `u8` is
  `char *` (C's strings), a raw pointer to what can't cross `void *`.
- **Bare metal refused**: klausscpu-runtime's crt0 runs no constructors
  and halts when `main` returns (no leak report), and Kl's bare-metal
  start-up (interrupt vectors) belongs to Kl's `main`.
- **Panics exit the C program** with 101 after the message, as in a Kl
  program; one Kl library per C program (each archive holds the runtime).

Invariants for a reviewer to attack (items 11, 13 and 14):

23. The IR of every program without `...`, `extern let/var` or `--lib` is
    byte-identical (tests/ir.sums: only additions): a non-variadic extern's
    `declare` and calls are unchanged (`call RET @f(...)`), the globals
    loop and `@kl.g.` addresses are unchanged for Kl's globals, and `@main`
    is emitted as before unless `c_library`.
24. Every value past a variadic call's named parameters has a type
    check/varargs.rs passed: an integer of 32 or 64 bits, an f64 or a
    pointer, so `scalar_ll` and `vararg_ext` describe it as clang would
    (an `i32`/`u32` `signext` on KlaussCPU, nothing on x86_64).
25. A variadic call's named arguments are lowered by the same
    `c_decl_parts` entries as a non-variadic call's, and its function type
    is those entries' types without attributes, then `...`.
26. A C global reaches the HIR only through `c_global`, which needs
    `unsafe` and refuses a top-level variable's value; `constant()` is
    false for it, so `const_global`, `const_deps_first` and `fold_const`
    never evaluate one, and `length_ok` refuses it.
27. Each C symbol has at most one `external global` in the IR, and none
    equals a symbol the IR defines or declares otherwise (`reserved`, and
    the extern/export fn check in `c_globals`).
28. A library's IR has no `@main` and no handler tables, and exactly one
    constructor, which calls `kl_rt_init` before any `export fn` can run
    (C calls them after `.init_array`).
29. The runtime in an archive is compiled with the `-D` options a program
    with the same flags gets (`runtime_defines`, used by both), so a
    `--checked` library's generated checks and its runtime agree.

Tests (items 11, 13 and 14): tests/run/ffi_varargs (printf with each
promoted type, snprintf, truncation, va.c's own `va_arg` readers of int,
unsigned, long, double, pointers and strings, past the registers, a
double named parameter, writable pointers; all three targets, checked),
ffi_globals (integers, a `const char *`, f64, an array, structs, bool, a
`const` C global as `extern let`, `&`, C's writes and Kl's, a module's
`pub extern var` of the same C global; all three targets), c_library (a C
program calling a library's exports and its module's: structs by value
and pointer, a C string, f64 through a pointer, top-level state, the heap
leak-checked, `os.args()` empty, the header's layouts checked by
`_Static_assert` for a packed struct, nested arrays, an enum and a
pointer to an array), c_library_panic; tests/fail/ffi_varargs_errors,
ffi_varargs_syntax, ffi_variadic (now: declared without `...`),
ffi_dup_names (`...` on one declaration only), ffi_globals_errors,
lib_main, lib_every, lib_baremetal; tests/lsp `c_interop_q2`; tests/debug
`lldb_ffi` (`target variable calls`); tests/doc (a `...` signature and a
`pub extern var`); src/fmt_tests.rs `c_interop_q2`; src/lsp_tests.rs
`quick_fix_variadic_dots`; the guide's chapter 13 examples (printf and a
C variadic function, C globals, a library for C).

Known limitations (items 11, 13 and 14): no structs, enums or strs
through `...`, and Kl can't define a variadic function; `print` and
`printf` interleave out of order while `every` handlers run under Linux
(`fflush`); no thread-local C variables (`errno`), no `shared` C globals,
their accesses aren't volatile (but in a `wait until`'s condition, since
the review's m4); a library has no handlers or `os.args()`,
isn't for bare metal, and a C program links one Kl library at most; the
header gives a C-like enum as its tag's integer (no C `enum` of its
variants).

- **Q2-18, C unions and bitfields** (item 12: the language, its tools,
  tests and the guide's chapters 13 and 18):
  - Syntax (parser.rs `struct_decl`): `[pub] union Name { f: T, ... }`,
    `union` a contextual word (an item only before a name, as Rust's; no
    program, library or test used it as a name, and `let union = 3;` still
    works); `ast::StructDecl::union` (the word's span). A field of a struct
    or union may end in `bits N` (`ast::FieldDecl::bits`: C's `T name :
    N;`), `bits` a word only there; `_: T bits N` is an unnamed bitfield.
    Attributes before `union`; klc fmt needed nothing (its tokens).
  - Declarations (src/cdata.rs, from names.rs's field step):
    `StructDef::union`, `StructDef::bits` (each field's width, empty without
    bitfields) and `StructDef::pads` (the unnamed ones: the number of fields
    before each, T, N). `bit_width`: T an integer type or bool, N at most
    T's bits (1 for bool), not 0 when named. `union_fields`: plain data (as
    a packed struct's `plain`, aligned types allowed, no function values,
    tuples or ranges), at least one field. `packed_bits`: no bitfields in a
    packed struct or union.
  - Layout (types.rs `c_layout`, used by `struct_layout` and
    `field_offsets` for a union or a struct with bitfields, `c_laid`):
    clang's Itanium/System V rules (RecordLayoutBuilder.cpp
    `LayoutBitField`, the same on x86_64 and KlaussCPU, which sets no
    bitfield options): a bitfield at the next free bit unless its bits
    would leave the T-aligned unit of T's size holding that bit, then at
    the next unit; zero-width aligns the next field to T; a named bitfield
    aligns the struct as T, an unnamed one doesn't; an ordinary field at
    the next byte, aligned; a union's fields all at 0 (a bitfield its whole
    bytes). `bit_place`: a bitfield's first byte, shift, width and the 1 to
    8 bytes holding it. Both kinds are explicit LLVM layouts (`LlLayouts`,
    `struct_elems`): a union `%union.U = type <{ [N x i8] }>` with every
    field at element 0 (so `field_ptr` gives the union's own address and
    a field is loaded as its type), a bitfield struct its ordinary fields
    as elements and the bitfields' bytes in the padding (their element
    index `usize::MAX`, never used).
  - Checking (check/cdata.rs): `union_access` (reading a union's field
    needs `unsafe`, except as the place of `u.f = v`: check.rs sets
    `union_store` for the outermost access of an assignment's place, taken
    by the `A::Field` arm before its base is checked; `&u.f`, `u.f += 1`,
    `u.f.x = 1` need `unsafe`); a union literal names exactly one field
    (struct_lit); `union_compare` (no `==`/`!=` of a value holding a union;
    orderings were already refused); struct patterns of a union refused,
    and a pattern naming a bitfield; `bit_fits` (a literal written to a
    bitfield, in a literal or an assignment, must fit its width and
    signedness); `bitfield_no_view` (`&s.f`, and an atomic operation on
    one); `offset_of` of a bitfield refused.
  - Ownership: borrow.rs `Proj::Union`: a union's field is the union (a
    path ends there, `Place::push` ignores further steps), so a view of
    one field and a write of another conflict. Union fields own nothing
    and hold no view, so own.rs needed nothing.
  - Lowering (lower/cdata.rs): `bit_access`, `bit_read` (load `iK` of the
    K/8 bytes at the first byte, align the largest power of two the
    struct's alignment and the offset allow, 1 under `under`; `shl`/`ashr`
    for a signed field, `lshr`/`and` for an unsigned one or bool; `trunc`,
    `sext` or `zext` to the field's type), `bit_write` (the value cut to its
    bits, shifted, merged into those bytes: `and` keep-mask, `or`), both
    volatile in a `shared` place; lower.rs uses them for `H::Field` reads,
    `Assign` and `CompoundAssign` to a bitfield and struct literals. A union
    or bitfield struct literal is zeroed first (`llvm.memset`). Constants:
    `c_laid_const` writes a union's bytes (`const_bytes` of its plain
    data) and a bitfield struct's ordinary fields with the bitfields'
    bytes in the padding. `memcmp_size` is None for both. The generated
    `==` compares bitfields by value; printing reads them into a temporary
    (print.rs) and prints a union `U { .. }`.
  - C (cabi.rs needed nothing: `leaves` follows `field_offsets`, so a
    union's eightbyte is SSE only when every scalar in it is an f64 and a
    bitfield is an INTEGER leaf; KlaussCPU classifies by size alone):
    unions and bitfield structs cross by value and pointer; cheader.rs
    writes `union U { ... };`, `uint8_t mode : 3;`, `uint32_t : 0;`.
  - DWARF (debuginfo.rs): a union is `DW_TAG_union_type` with members at
    offset 0; a bitfield a member of its width at its bit offset,
    `DIFlagBitField`, `extraData` its unit's offset (clang's form): lldb
    shows `(u8:3) f.mode = 5`; kl_lldb.py needed nothing.
  - Tools: hover (`union U { ... }`, `mode: u8 bits 3`, "bitfield of struct
    `Flags`", unnamed ones in the struct's), completion (a bitfield's
    detail `u8 bits 3`; `union` among the keywords), document symbols (a
    union's detail `union`; no `_`), rename (`union` and `bits N` are
    syntax, lsp_rename.rs `syntax_spans`), klc doc (`Kind::Union`, its own
    "Unions" group, `bits N` in signatures and fields), the grammars (`union
    Name`, `pub union`, `T bits N`; VS Code extension 0.5.7).
- **Q2-19** (README's Q2 section, this section, OPEN_ITEMS: §1c's Q2 row,
  §2's C interop).

Decisions for item 12 (**decided by Claude, approved by Graham on 2026-11-25**; the
coordinator's are marked so), and why:

- **Rust's `union`, contextual** (coordinator's spelling and
  recommendation): `union` is a keyword only before a name at item level,
  as in Rust, so `union` stays usable as a name; nothing in the repository
  used it as one.
- **Union fields are plain data, without function values**: the packed
  struct's rule (one rule for "C data"), but function values are refused
  too: Kl's have no C type, and a union constant is written as its bytes,
  which a function's address isn't. Tuples and ranges are refused (no C
  layout). Aligned types are allowed (C allows them). **`bool` and C-like
  enums are allowed, as Rust allows any `Copy` field**: reading one is
  `unsafe` anyway, and the guide says a `bool` field must hold 0 or 1.
- **Reading is `unsafe`, writing safe, `&u.f` `unsafe`** (coordinator's
  rules; `&u.f` decided): Kl's `&` makes a view (Rust's reference), and a
  reference to a union field is `unsafe` in Rust; Kl has no `&raw`. Only
  the outermost `u.f = v` is a write: `u.f.x = v` and `u.f += 1` read the
  field, `unsafe` (rustc's rule: only a store to exactly the union field is
  safe).
- **A union literal zeroes the bytes its field doesn't cover** (C leaves
  them unspecified): reading a wider field after writing a narrow one then
  gives defined bits, never LLVM's undef, and copies to C carry no
  garbage. A bitfield struct's literal is zeroed too (its unnamed bits and
  padding).
- **No `match` on a union's fields** (coordinator's "simplest"): a union
  can be bound by a name or `_`; `U { a }` is an error. No `==` and
  ordering (coordinator's, as Rust), nor of a struct, tuple, array or
  variant holding one.
- **A union prints `U { .. }`**: Kl prints any value, but a union doesn't
  know which field it holds, and its bytes may be another field's padding
  (undefined in LLVM's terms); `{ .. }` is what Rust's hand-written
  `Debug`s of unions print. lldb shows every field.
- **The borrow checker takes a union as one place** (`Proj::Union`): its
  fields alias, so a view of one conflicts with a write of another; nothing
  inside a field is tracked separately (conservative, and plain data has
  no owner inside to move).
- **`#[repr(packed)]`, `packed(N)` and `align(N)` on a union**, as Rust
  allows them: the layout is a few lines in `c_layout`, the misaligned
  field rule (`under`) applies unchanged; such unions cross to C through
  pointers only, as such structs do.
- **Unions and bitfield structs cross to C by value** (coordinator's "if
  cabi.rs can classify them correctly"): KlaussCPU's ABI classifies an
  aggregate by its size alone, and x86_64's merge of a union's fields'
  classes per eightbyte is what `sse_eightbytes` computes from `leaves`
  (all fields at offset 0; a bitfield an integer leaf). Tested against
  clang by tests/run/ffi_unions on all three targets (an SSE union, a
  mixed one, a 3-byte one, a 40-byte one, bitfield structs, more arguments
  than registers, C calling Kl's exports).
- **C's anonymous unions are named fields** (coordinator's): Kl has no
  anonymous members; the guide shows `p.body.n` for C's `p->n`.
- **Bitfields are `name: T bits N`** (the coordinator's recommendation),
  close to the device fields' `bit N`/`bits HI..LO` but with a width, not
  positions: a C struct's bitfields get their places from the ABI, so the
  spelling says only what C's declaration says (the type: C's storage
  unit and signedness; the width). Zig spells a bit width with the type
  (`u3`) in a `packed struct` laid out bit by bit, which isn't C's
  layout; the `bitfield`/`modular-bitfield` crates use attributes or
  `B3` types with explicit positions. `bits` after the type reads as C's
  `: N` and is unambiguous (a field's type is followed by `,` or `}`).
  **Unnamed ones are `_: T bits N`** (C's `T : N;`) and **zero-width `_:
  T bits 0`** (C's `T : 0;`), Rust's `_` for "no name". A named zero-width
  bitfield is an error (as in C), and so is one wider than its type.
- **A value too wide for a bitfield is cut to its bits, as in C, in every
  build** (the coordinator offered a checked-build panic): Kl's integer
  arithmetic wraps and `as` cuts, so a narrowing assignment that cuts is
  Kl's rule already; a panic only in checked builds would make one program
  behave differently by build, and C writing the same struct cuts. **A
  literal that doesn't fit is a compile error** (the coordinator's
  recommendation): surely a mistake.
- **Bitfields of `bool` and every integer type**, not of C-like enums (C
  allows `enum E x : 3`; rare, and its signedness is the compiler's
  choice): left out.
- **A bitfield is read and written through only the bytes holding it**
  (1 to 8, as one integer), never its whole declared unit: a neighbouring
  ordinary field in the same unit is never rewritten (C11's memory model:
  only adjacent bitfields share a memory location), which matters for a
  `shared` struct an interrupt handler writes.
- **No bitfields in packed structs** (refused): GCC and clang lay packed
  bitfields out bit after bit with rules of their own, and a field could
  then span 9 bytes; rare in C headers. **Bitfields in unions are
  allowed** (each at bit 0; C allows them).
- **No patterns naming a bitfield** (refused, `..` passes over one): a
  pattern binds a part by its address when matched through a view, which
  a bitfield hasn't; reading `s.f` is the way.

Invariants for a reviewer to attack (item 12):

30. The IR of every program without a union or bitfield is byte-identical
    (tests/ir.sums only added to, but for the deliberate change of
    tests/run/c_library, whose program gained a union and bitfields):
    `c_laid()` is false for every other struct, so `struct_layout`,
    `field_offsets`, `LlLayouts`, `struct_body`, constants, `==`, printing
    and DWARF take their old paths.
31. `c_layout` is clang's layout: every named bitfield's bits lie inside
    one T-aligned unit of T's size, so `bit_place.bytes` is 1 to 8 and the
    bytes are inside the struct; checked by a fuzzer (~/.cache/
    kl-quick2-tmp/f/fuzz.py: random structs and unions of bitfields,
    unnamed and zero-width ones, ordinary fields, arrays and nested
    aggregates) against clang on the PC (sizes, alignments, each field's
    bytes after a write of its extreme values, and its value read back)
    at -O0, -O2 and checked, and clang's record layouts on x86_64 and
    KlaussCPU (identical for all of them): 510 programs, no difference.
32. A bitfield write changes only the field's bits (the keep-mask is the
    complement of the field's bits within the K bits loaded), and a read
    of a signed field sign-extends from its top bit.
33. No `field_ptr` reaches a bitfield (its element index is `usize::MAX`):
    reads, writes, literals, `==` and printing go through `bit_access`;
    `&`, atomics, patterns and `offset_of` are refused in the checker.
34. Reading a union's field outside `unsafe` is always an error: every
    `H::Field` of a union made from source passes the `A::Field` arm's
    `union_access` (assignment's outermost place excepted); patterns of a
    union are refused.
35. A union constant's bytes come from plain data only (`union_fields`
    refuses everything `const_bytes` can't write).

Tests (item 12): tests/run/ffi_unions (cdata.c: C's sizeof, _Alignof and
offsetof against Kl's; C fills a bitfield struct, a struct with a field
moved to the next unit, signed fields and a zero-width one, a struct with
an anonymous union; C checks Kl's values; unions and bitfield structs by
value both ways, an SSE union, past the registers, C calling Kl's
exports; all three targets, checked), unions_bitfields (literals zeroed,
reinterpretation, unions in structs, arrays, tuples, `Option`s, variants,
constants, through pointers, packed and aligned, methods; bitfields of
every width and signedness, cutting, compound assignment, `==`, in a
packed struct (misaligned, byte-wise), in a union, constants; all three
targets), c_library (a union by value and a bitfield struct through a
pointer, the header's layouts checked by `_Static_assert`); tests/fail/
union_decl_errors, union_errors; tests/lsp `unions_q2`; tests/debug
`lldb_unions`; tests/doc (a `pub union` and a bitfield struct);
src/fmt_tests.rs `unions_bitfields_q2`; the guide's chapter 13 examples
(an anonymous C union, a union by value, bitfields, the `unsafe` error).

Known limitations (item 12): no anonymous unions or structs (name the
field); no bitfields in packed structs or of C-like enum types; no
patterns of a union's fields or naming a bitfield; a union prints `U { ..
}`; the borrow checker tracks a union as one place.

**The review's fixes** (2026-11-25; two independent reviews,
~/.cache/kl-quick2-review: lang.md, the patterns, ranges, `every` and
floating point, 2 MINOR and 5 NIT; sys.md, the hardware and C interop
items, 1 MAJOR, 5 MINOR and 6 NIT; each finding reproduced before fixing,
each fix with a regression test from its repro):

- **MAJOR (sys M1), Q2-21 1bc74c1**: `use cpu;` with `use atomic;` (even
  `use atomic.{Ordering};` alone) didn't compile on any target: names.rs
  `c_names` took `#[intrinsic]` functions as C symbols, so lib/cpu.kl's
  `fence()` and lib/atomic.kl's `fence(order)` were "the C function
  `fence` declared twice with different types", and Q2's `syscall`,
  `tlbwi`, `tlbr`, `tlbp`, `tlbinv` clashed with a program's own `extern
  fn` of the name. README's hardware example was such a program.
  Intrinsics are skipped there now (they have no C symbol; `c_globals`
  already skipped them). tests/run/cpu_atomic_names (both libraries, C
  functions named `fence` and `tlbp`; x86 and bare metal),
  cpu_syscall_extern (the C library's `syscall` beside `cpu.syscall`);
  tests/suite.rs `readme_programs` compiles README.md's programs (its
  blocks with `fn main`, but the side-by-side illustrations), so README
  can't drift again.
- **sys m1, m2, Q2-22 fca1928** (the `--lib` header): a `*const`'s
  `const` went in front of the whole declarator, so `*const *raw u8` was
  `const char **` (C needs `char *const *`) and `*const [4]*raw u8`
  `const char *(*)[4]`: C callers failed under `-Wall -Werror`.
  cheader.rs `decl_q` puts it on the level it qualifies. `packed(N)` with
  N > 16 wrote `#pragma pack(push, N)`, which C compilers ignore (and
  then `pack(pop)` fails): a packed struct holds no `align(N)` type, so
  its fields are at most 8-aligned and `pack(16)` (written, with a
  comment) is its layout. tests/run/c_library_header (app.c passes
  `char **`, `char *(*)[4]`, `char *(*)[2]`, `int ***` without casts;
  packed(32) and packed(2) checked by `_Static_assert`).
- **sys m3, Q2-22**: `klc build --lib X.kl X.c` overwrote the C helper's
  own `X.h`. Decided by Claude, approved by Graham on 2026-11-25: klc writes the
  header only over a file whose first line is its own ("made by klc
  build --lib"); otherwise it stops before building anything, naming the
  file and `-o DIR/libNAME.a`. Refusing is the safe side (cargo and
  rustc never write over a source file either); a flag to force it
  wasn't added (rename or `-o`). tests/suite.rs `lib_header_cli`.
- **sys n1, Q2-22**: the header from C++. Decided by Claude, approved by Graham on 2026-11-25: it is C++-ready (it already had `extern "C"`): `_Noreturn`
  became `KL_NORETURN`, defined as `[[noreturn]]` in C++ and `_Noreturn`
  in C, and C++'s keywords (C++20's, with the alternative tokens) join
  C's as names given a `_`, as cbindgen does; so a C program sees a field
  `new` as `new_` too (one header for both languages). tests/run/
  c_library_cpp (app.cpp, compiled as C++ by the target's clang).
- **sys m4, Q2-23 5d98a08**: `wait until flag == 1` on an `extern var`
  that a C signal handler sets never ended at -O2: a C global's loads are
  plain (as a Rust extern static's) and LLVM hoisted it. Decided by
  Claude, approved by Graham on 2026-11-25: in a `wait until`'s condition the reads of
  C globals are volatile (`H::WaitPoll`, a polling `wait until` whose
  condition reads one; lower.rs `c_volatile`, also in `H::WaitShared`'s
  condition), since waiting for something asynchronous is what the
  construct means; everywhere else they stay ordinary loads (Rust's
  rule, and what `extern let` promised), which the guide's chapter 13 now
  says, with the ways to read one afresh (a raw pointer, an atomic
  `load`). The alternative, an error for a C global in `wait until`,
  would refuse the one place where the meaning is unambiguous.
  tests/run/ffi_wait_c_global (a SIGPROF handler in C sets an int and a
  struct's fields; -O0 and -O2; x86 and the board's Linux).
- **sys m5, Q2-24 5402f72**: the mock kept `mtsr` values whole, so
  `mfsr` after `mtsr` of a TLB register (and TLBP's log) differed from
  klausscc and the board. `kl_cpu_mtsr` keeps klausscc's bits: TLB_HI
  0xFFFF01FF, TLB_LO 0x07FF000F, TLB_INDEX 0x8000001F, ASID 8 bits, TLBVEC
  4-aligned (the walker registers aren't modelled). tests/hw/cpu_tlb
  reads each back after writing all ones (its hashes change).
- **lang M1, Q2-25 11ed95a**: a `RangeInclusive`'s `start()` and `end()`
  were the fields themselves, places, so `r.end() = 5`, `r.start() += 7`,
  `p.start() = 100` and `&r.end()` compiled, against invariant 10. They
  give values now (a block whose tail is the field: the IR is unchanged),
  so assignment is Rust's E0070 "invalid left-hand side of assignment"
  and `&` a temporary's error, as for any call. tests/fail/
  range_inclusive_ends.
- **lang M2, Q2-26 2cda088**: through a writable view, `x @ Some(_) if
  set(x)` could replace or empty the value in the guard and change the
  variant the match was testing (a `Some` took the `None` arm), against
  chapter 6's "no guard can change it". As Rust (E0594: "variables bound
  in patterns are immutable until the end of the pattern guard"), an `@`
  binding of the whole value is read-only while the guard is checked (its
  local is `*const T` there, `*T` again for the body), with a note saying
  why. Bindings of payloads keep their rule (a guard may change a payload
  it bound). tests/fail/at_guard_read_only, tests/run/at_guard_views.
- **lang N2, Q2-26**: through a writable view, x was read-only whenever p
  bound any name, even a copy (`x @ Msg.Say(_, n)`, n: i64), which Rust
  accepts (`ref mut x @ Msg::Say(_, n)`). x stays writable when none of
  p's names is a view; the borrow graph's `bind` reads the copies before
  it borrows the views, as the code does; ide.rs `retype` keeps hover
  right. tests/run/at_guard_views.
- **lang N1, Q2-27 8767714**: `every_stop` disarmed the timer before
  blocking SIGALRM, so a signal pending at exit could run a body and
  re-arm the timer; it blocks first now (invariant 19 corrected). A
  narrow race the review didn't reproduce: no test.
- **lang N3, Q2-27**: `n..=9` (a name as the lower bound) gets the
  bounds' error, not "expected `=>`"; a bound in parentheses (`0..=(9)`,
  `(10)..20`) is Rust's error with a fix removing them (was "inclusive
  range with no end"); `a...b` is Rust's E0783 with a fix to `..=`.
  tests/fail/range_pattern_bounds, lsp_tests.rs
  `quick_fix_range_pattern_bounds`.
- **lang N4, Q2-27**: `Range { .. }`/`RangeInclusive { .. }` as a struct
  pattern or literal say what to write instead (was "unknown struct").
  tests/fail/range_value_struct.
- **lang N5, Q2-27**: `xs[r]` with a range value has a help
  (`xs[r.start..r.end]`); the `if let` note names ranges (a full range
  tests nothing); the panic block after arms covering every integer no
  longer speaks of "a variant's tag" (kept as a panic, not LLVM's
  `unreachable`: a safety net against a coverage bug costs a string).
  tests/run/range_patterns and range_overlap change their IR (the text).
- **sys n2, n3, Q2-28 ae40340**: an expression of integer literals only
  through `...` (`1 + 2`, `1 << 40`) went as an i64, so `printf("%d", 1
  << 40)` printed 0. Its value is computed exactly (varargs.rs
  `const_int`): it is an i32 when it fits, as a literal is (Rust's
  fallback types it i32), else the literal's error with `(1 << 40) as
  i64`. A hex, octal or binary literal that fits in 32 unsigned bits gets
  `as u32` in the help (C's `unsigned int`, `%u`/`%x`), a decimal one `as
  i64` (C's `long`), the literal shown as written. tests/fail/
  ffi_varargs_untyped, tests/run/ffi_varargs_exprs.
- **sys n4, Q2-28**: "union `U` contains itself" (was "struct"), with a
  raw pointer as the way out; "1 bit of i8"; a bitfield width too large
  for 64 bits is the lexer's error only. tests/fail/union_decl_wording.
- **sys n5, Q2-28**: lib/cpu.kl's TLB example failed `klc test --doc
  --lib` on the board's Linux (the TLB instructions are compile errors
  there). A doc example may now say ```` ```kl targets=x86,baremetal ````
  (the guide's words); `klc test --doc` skips it on other machines
  (`skip`, and `, K skipped` in the summary). tests/doc's `targets=` case.
- **sys n6, recorded (decided by Claude, approved by Graham on 2026-11-25)**: a
  program with its own module file `atomic.kl` (`use atomic;`) built
  before Q2 and now gets "`use atomic;` is ambiguous: there is a file
  `atomic.kl`, and klc has a built-in library `atomic`" (help: rename the
  file). That is klc's rule for every built-in library since modules came
  in (modules.rs: a program's file never silently shadows a library, nor
  the reverse), so it stays: Q2's one compatibility break of this kind, listed here and in
  README's Q2 section. A program named `atomic.kl` itself (`klc run
  atomic.kl`) isn't affected.
  **Reversed by Graham (2026-11-25, OPEN_ITEMS §1d)**: `atomic` yields to
  a program's own `atomic.kl` as WD24's libraries do; built in milestone X (§26,
  X6 9a85f67).

Status: built on branch `quick2` (Q2-1 to Q2-20), reviewed, and the
review's findings fixed (Q2-21 to Q2-29, above): `cargo test` 4937/4937
and 90 unit tests, debug and release (4866 and 89 before the fixes);
editors/vscode-test 108/108 (47 + 13 unit, 48 end to end; the extension
unchanged); tests/ir.sums: every hash recorded before Q2 unchanged but
those listed below (Final); of the review's fixes, only Q2's own
tests/hw/cpu_tlb (m5: its program grew), tests/run/range_patterns and
range_overlap (N5: the panic's text after a full integer cover) changed,
17 lines of the new programs added. The board kits rebuilt from the clean
tree after Q2-29 (tests/board.sh normal and `KL_CHECKED=1`,
tests/board-baremetal.sh normal and checked, target/kl-native.tar.gz).
Merged 6add01a (2026-11-25). Board: before the review, Linux 540/540
normal and checked and the board's klc 83/83; with the review's fixes,
Linux 552/552 normal and checked, the board's klc 83/83 (`klc build --lib`
included), /usr/bin/klc updated; bare metal 10/11 normal and checked
(reaction waited for switch 0, which was up: it needs a person).

The history before the review: Q2-1 and Q2-2 (items 1–3) built:
`cargo test` 4548/4548 and 84 unit tests, debug and release (4483 and 83
before Q2); editors unchanged (`@`, `..` and `..=` were already
operators in both grammars), so no vscode-test run or extension bump;
tests/ir.sums: every recorded hash unchanged, the 12 lines of the four
new run programs added. Q2-3 and Q2-4 (item 4, range values) built:
`cargo test` 4584/4584 and 85 unit tests, debug and release;
editors/vscode-test 108/108 (extension 0.5.5: the grammars and
kl_lldb.py); tests/ir.sums: every recorded hash unchanged, the 6 lines of
the two new run programs (range_values, range_len_panic) added. Q2-5 to
Q2-9 (items 5–8, the hardware items) built: `cargo test` 4702/4702 and 85
unit tests, debug and release; editors unchanged (no new keywords; the
extension not bumped), so no vscode-test run; tests/ir.sums: every
recorded hash unchanged, 20 lines of the new run and hw programs
added. Q2-10 to Q2-13 (items 9 and 10: `every` under Linux, `{:e}` and
the f64 constants) built: `cargo test` 4744/4744 and 86 unit tests, debug
and release; editors unchanged (no new keywords or types; the extension
not bumped), so no vscode-test run; tests/ir.sums: deliberately changed,
the two Linux lines of each program with several `every`
(tests/run/every_several, and every_fast_tick, whose program also
changed; its klausscpu-none line went, the program now using `os`); 9
lines of the new run programs added; every other recorded hash
unchanged. Q2-14 to Q2-17 (items 11, 13 and 14: C variadic
functions, C globals, a Kl library for C) built: `cargo test` 4818/4818
and 88 unit tests, debug and release; editors/vscode-test 108/108
(extension 0.5.6: `extern` before `let`/`var` in both grammars);
tests/ir.sums: every recorded hash unchanged, 10 lines of the new run
programs added (ffi_varargs and ffi_globals on three targets, the two
libraries on the two Linux targets). tests/board.sh (x86 variant, its
check.sh run on the PC: c_library, c_library_panic, ffi_globals and
ffi_varargs pass) builds the libraries' C programs; the board kits were
not built by this part. Q2-18 and Q2-19 (item 12, C unions and
bitfields) built: `cargo test` 4866/4866 and 89 unit tests, debug and
release; editors/vscode-test 108/108 (extension 0.5.7: `union` and `bits`
in both grammars); tests/ir.sums: every recorded hash unchanged but
tests/run/c_library's two (deliberately: its program gained a union and a
bitfield struct), 6 lines of the new run programs added (ffi_unions and
unions_bitfields on three targets). With item 12 every item of the brief
is built.

Final (Q2-20, on the clean tree after Q2-19): `cargo test` 4866/4866 and
89 unit tests, debug and release (4483 and 83 before Q2);
editors/vscode-test 108/108 (47 + 13 unit, 48 end to end; extension
0.5.7); tests/ir.sums: every hash recorded before Q2 unchanged but the
Linux lines of tests/run/every_several and every_fast_tick (item 9's
one-shot timer; every_fast_tick's program also changed and its bare-metal
line went) and tests/run/c_library's two (a program of Q2's own, changed
in Q2-18); the new programs added. The board kits built from the clean
tree, not run: tests/board.sh 540 programs, normal and `KL_CHECKED=1`;
tests/board-baremetal.sh 11 demos, normal and checked;
tests/board-native.sh's target/kl-native.tar.gz (with the board's rustc;
check.sh's counts are derived, and it builds and links tests/run/c_library
with `--lib` on the board). Still to do: an independent review, the board
run, the merge.

## 25. Milestone W: traits

The brief (OPEN_ITEMS.md §1c, Graham 2026-11-24; ~/.cache/kl-brief-w-design.md):
after U, traits. Rust-style bounds were Graham's choice for U; W adds user
`trait`s and `impl Trait for T` (for user types and built-in types); user
bounds, replacing U's eight built-in ones, which become ordinary traits of
a prelude whose built-in implementations are exactly U's predicates
(src/check/ops.rs), **with no change to any program written for U and no
IR hash changed**; ordering on structs and enums (Rust's `derive`;
equality on them stays automatic); and a decision on deep drop.

The governing rule, Graham's, as the coordinator put it after the design
review: **no program written for U, or earlier, changes in behaviour, in
the diagnostics that decide whether it is accepted, or in its IR.**
Invariant 1 (§25.17) lists every observable difference that remains (help
lines, suggestions, tool output), each chosen.

This section is the design, written before the build (W0, 4a317eb) and
revised after an independent review (§25.19 lists each finding and its
answer, with the coordinator's rulings). It builds on §23.13's sketch and
corrects it where it is wrong (§25.3). The brief's eight questions are
marked **Q1**–**Q8** where they are answered; every open choice is in
"Decisions" (§25.18) as "decided by Claude, approved by Graham on 2026-11-25", with its
reason. Nothing here is built yet.

### 25.1 What W adds, in one program

```kl
use cmp;

/// Something with an area.
trait Shape {
    fn area(self) -> i64;
    fn name(self) -> str;
    /// Provided: every shape has it unless its `impl` gives its own.
    fn describe(self) -> String {
        format(self.name(), " of area ", self.area())
    }
}

struct Square { side: i64 }
struct Rect { w: i64, h: i64 }

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
    fn name(self) -> str { "square" }
}

impl Shape for Rect {
    fn area(self) -> i64 { self.w * self.h }
    fn name(self) -> str { "rect" }
    fn describe(self) -> String { format(self.w, "x", self.h, " rect") }
}

/// The total area of shapes of one kind.
fn total<T: Shape>(xs: []const T) -> i64 {
    var sum = 0;
    for i in 0..xs.len {
        sum += xs[i].area();
    }
    sum
}

#[derive(PartialOrd, Ord)]
struct Version { major: u32, minor: u32, patch: u32 }

impl Display for Version {
    fn fmt(self, f: *Formatter) {
        f.write(self.major, ".", self.minor, ".", self.patch);
    }
}

struct Named { name: String, tags: [dyn]String }

impl Drop for Named {
    fn drop(var self) {
        print("dropping ", self.name, "\n");
    }
}

fn main() {
    let squares = [Square { side: 2 }, Square { side: 3 }];
    print(total(squares[..]), "\n");                     // 13
    let r = Rect { w: 2, h: 3 };
    let d = r.describe();
    let e = squares[0].describe();
    print(d, " / ", e, "\n");                           // 2x3 rect / square of area 4
    free(d);
    free(e);
    let a = Version { major: 1, minor: 2, patch: 3 };
    let b = Version { major: 1, minor: 10, patch: 0 };
    print(a, " < ", b, ": ", a < b, "\n");              // 1.2.3 < 1.10.0: true
    print(cmp.max(a, b), " ", a.cmp(&b), "\n");          // 1.10.0 Less
    print(Some(a), "\n");                                // Some(Version { major: 1, minor: 2, patch: 3 })
    var n = Named { name: format("n"), tags: [] };
    append(&n.tags, format("x"));
    drop(n);                                             // dropping n (then the name, each tag, the array: all freed)
}
```

`total` is checked once against `T: Shape` and monomorphized as in U
(`total<Square>`); `xs[i].area()` is a call of `Square`'s `area`, resolved
when the instance is made: no vtable, no indirect call. `#[derive(PartialOrd,
Ord)]` orders `Version` by its fields in order; equality was already
automatic. `impl Display for Version` changes how `print` shows a
`Version` at the top; inside a value (`Some(a)`) it is still the automatic
`Debug`. `drop(n)` runs `Named`'s `Drop` and then frees everything `n`
owns; nothing is ever dropped without a call (`free` stays shallow, leaks
stay a run-time matter, milestone D).

And for every program written for U: `fn max<T: PartialOrd + Copy>` is
the same program, its `PartialOrd` now the prelude's trait, `i64`'s
`PartialOrd` its built-in implementation, its `<` the same `H::Binary`,
its IR the same bytes.

### 25.2 Syntax (Q1)

**Traits.** A trait is an item (`pub` or not), in the type namespace (one
namespace with structs, enums, devices, functions and top-level
variables); `trait` is a contextual word like `impl`: a keyword only when
followed by a name and then `{`, `:` or `<` (the last so that `trait
From<T> {` reaches the "generic traits aren't in W" error). No program
loses a name; none in the corpus uses it.

```kl
pub trait Shape: Display {          // supertraits after `:`, joined by `+`
    fn area(self) -> i64;           // required: `;` instead of a body
    fn scale(var self, k: i64);     // any of R's receivers: self, var self, self: Self
    fn into_parts(self: Self) -> [dyn]i64;
    fn unit() -> Self;              // an associated function: no receiver
    fn fold<A: Copy>(self, a: A, f: fn(A, i64) -> A) -> A;   // a generic method
    fn describe(self) -> String {   // provided: a default body
        format(self, " of area ", self.area())
    }
}

trait Marker {}                     // no methods: a promise a bound can ask for
```

- Inside a trait, `Self` is the implementing type: a type parameter
  bounded by the trait itself (resolved, not substituted: U's D7).
- A trait method takes no `pub` (it is as visible as its trait), no
  `unsafe` (§25.18 WD18), and isn't `extern`/`export`.
- A provided body is checked once, as a generic function over `Self`
  (§25.11).

**Implementations.**

```kl
impl Shape for Square { ... }                       // a user type
impl Shape for i64 { ... }                          // a built-in type (in Shape's module, §25.7)
impl<T: Shape> Shape for Stack<T> { ... }           // a generic type, all of it
impl<T> Shape for [dyn]T { ... }                    // a built-in generic type, all of it
impl shapes.Shape for Point { ... }                 // another module's trait
impl Eq for Money {}                                // a trait without required methods
#[derive(PartialOrd, Ord)] struct Version { ... }   // derive (§25.4)
#[derive(PartialOrd, Ord)] enum Level: u8 { Low, Mid, High }
```

- `impl [<P, ...>] TRAIT for TYPE { fn ... }`: `for` (a keyword) after the
  trait tells it from R's `impl Name {`. The methods are written as in the
  trait; each required method once, any provided one optionally, nothing
  else.
- `Self` in an `impl` means `TYPE`: by R's token substitution only when
  `TYPE` is a non-generic struct or enum (R's case); for a generic type
  and for every built-in head (`i64`, `String`, `[dyn]T`, ...) it is
  resolved, as U resolves `Self` in a generic `impl` (D7), because the
  substituted text would be wrong (`[dyn]T.unit()` doesn't parse, and
  `i64.unit()` would reach f64's associated-items path, not the trait's).
  `i64.unit()`, `String.unit()` written by hand reach the seen traits'
  associated functions after the type's own built-in items (§25.8).
- Each method's signature must be the trait's with `Self` replaced: the
  same receiver, parameter and result types, the same type parameters
  with the same bounds (§25.18 WD13).
- The `impl`'s parameters follow U's D13 rule: `TYPE` is a head (a struct
  or enum, or a built-in type constructor: §25.7) applied to the `impl`'s
  parameters, each once, in order; bounds as in U, with one restriction
  for printing (§25.5).

**Bounds.** Wherever U takes a bound, W takes any trait the file sees:
`fn f<T: Shape + Display>`, `impl<T: shapes.Shape> ...`, `T: Ord`. The
prelude's traits (§25.3) are seen everywhere, bare, unless the file hides
the name (U's eight can't be hidden, D24); a module's trait as `m.Shape`
(or `Shape` after `use m.{Shape}`). A bound on `Drop` is refused ("every
type can be given to `drop`; `Drop` only adds cleanup, so a bound on it
says nothing"), and "did you mean" never offers `Drop` for a bound.

**Calls** (Kl's `.` for Rust's `::`):

| Written | Means | Rust |
|---|---|---|
| `x.area()`, `p.area()` (`p: *const Square`) | a method, the receiver built as R builds it (§13), looked up as §25.8 says | the same |
| `t.area()` with `t: T`, `T: Shape` | the bound's method | the same |
| `T.unit()`, `Self.unit()` | a bound's associated function on a type parameter | `T::unit()` |
| `Square.area(&s)`, `Square.unit()`, `i64.unit()` | R's form: the type's function, found through its `impl` | `Square::area(&s)` |
| `Shape.area(&s)` | the trait's method, `Self` taken from the receiver's type | `Shape::area(&s)` |
| `Shape.unit()` | `Self` from the expected type (`let s: Square = Shape.unit();`), as U infers | `Shape::unit()` |
| `Shape.area`, `Square.area` without a call | a function value, `Self` from the expected function type (or the type written) | the same |

Rust's `<T as Trait>::f` has no spelling in W: the ambiguity it settles
(two traits of one type with an associated function of one name, no
receiver to tell them apart) is reported, with the trait-qualified form
where there is a receiver (§25.8). `drop` is not a function value
("`drop` takes a value of any type: call it"), nor is `Drop.drop`
(§25.6).

**Attributes.** `#[derive(NAME, ...)]` on a struct or an enum (enums gain
`attrs`, as structs have since milestone H): `PartialOrd`, `Ord`, and,
as checked assertions, `Copy`, `Clone`, `PartialEq`, `Eq`, `Debug`
(§25.4). `#[derive(Display)]`, `#[derive(Drop)]`, a user trait or an
unknown name are errors (Rust can't derive them either; Kl has no
procedural macros).

**Not in W, with errors that say so** (parse errors with a note, as U's):
generic traits (`trait From<T>`), associated types (`type Item;`) and
constants (`const N: i64;`), `dyn Trait` (in a type: "Kl has no trait
objects: a function is compiled per type; for values of several types use
an enum", §25.9), `impl Trait` in a parameter or result ("write a type
parameter: `fn f<T: Shape>(x: T)`"), `where` (U's D3 stays: §25.18 WD10),
`unsafe trait` and `unsafe fn` in a trait, `?Sized` and lifetime bounds,
`pub` on a method of a trait `impl` (with a fix removing it), blanket
impls `impl<T: A> B for T` (names.rs, §25.7).

**Grammar**, added to the reference's:

```
trait      = [ "pub" ] "trait" NAME [ ":" TRAITREF { "+" TRAITREF } ] "{" { tmethod } "}"
tmethod    = "fn" NAME [ generics ] "(" [ receiver [ "," params ] | params ] ")" [ "->" TYPE ] ( ";" | block )
impl_trait = "impl" [ generics ] TRAITREF "for" TYPE "{" { fn_decl } "}"
TRAITREF   = NAME | NAME "." NAME
gparam     = NAME [ ":" TRAITREF { "+" TRAITREF } ]           (U's, with traits for bounds)
attr      += "#[" "derive" "(" NAME { "," NAME } [ "," ] ")" "]"   (on struct, enum)
```

`klc fmt`: `trait Name: A + B {` as `impl` is; a required method's `;`
after its `)` or result type; `impl<T: Shape> Shape for Stack<T> {`;
`#[derive(PartialOrd, Ord)]` on the line before the item, one space after
each comma (as rustfmt).

### 25.3 The prelude: U's bounds become traits (Q4)

**The prelude is Kl source**, lib/prelude.kl, compiled into klc like the
libraries and loaded with every program, after every other module. It
holds nine traits, Rust's, with Rust's methods where Kl can say them:

```kl
//! The prelude: the traits every Kl file sees (milestone W).
use cmp;

pub trait Clone {
    fn clone(self) -> Self;
}

/// Kl's `Copy` is structural: a type is `Copy` when it owns no memory and
/// has no `Drop`.
pub trait Copy: Clone {}

pub trait PartialEq {
    fn eq(self, other: *const Self) -> bool;
    fn ne(self, other: *const Self) -> bool { !self.eq(other) }
}

pub trait Eq: PartialEq {}

pub trait PartialOrd: PartialEq {
    fn partial_cmp(self, other: *const Self) -> Option<cmp.Ordering>;
    fn lt(self, other: *const Self) -> bool {
        match self.partial_cmp(other) { Some(cmp.Ordering.Less) => true, _ => false }
    }
    fn le(self, other: *const Self) -> bool { ... }   // Less or Equal
    fn gt(self, other: *const Self) -> bool { ... }
    fn ge(self, other: *const Self) -> bool { ... }
}

pub trait Ord: Eq + PartialOrd {
    fn cmp(self, other: *const Self) -> cmp.Ordering;
    fn max(self: Self, other: Self) -> Self { if other < self { drop(other); self } else { drop(self); other } }
    fn min(self: Self, other: Self) -> Self { ... }
    fn clamp(self: Self, lo: Self, hi: Self) -> Self { ... }   // panics unless lo <= hi
}

pub trait Debug {
    fn fmt(self, f: *Formatter);
}

pub trait Display {
    fn fmt(self, f: *Formatter);
}

pub trait Drop {
    fn drop(var self);
}
```

and lib/cmp.kl (Rust's `std::cmp`), loaded by the prelude:

```kl
#[derive(PartialOrd, Ord)]
pub enum Ordering: i8 { Less = -1, Equal = 0, Greater = 1 }

impl Ordering {
    pub fn reverse(self: Self) -> Ordering { ... }
    pub fn then(self: Self, other: Ordering) -> Ordering { ... }
    pub fn is_eq(self: Self) -> bool { ... }   // also is_ne, is_lt, is_gt, is_le, is_ge
}

/// The larger of two values (the second when they are equal, as Rust's);
/// the other is dropped.
pub fn max<T: Ord>(a: T, b: T) -> T { if b < a { drop(b); a } else { drop(a); b } }
pub fn min<T: Ord>(a: T, b: T) -> T { if b < a { drop(a); b } else { drop(b); a } }
```

Plus two names that aren't Kl source: `Formatter`, a built-in type (§25.5),
and `drop`, a built-in function (§25.6).

**Internal identities: the prelude can't clash with a program.** Both files
are loaded as modules with internal names no file can write
(`Identity::Lib("$prelude")`, `Identity::Lib("$cmp")`; keys `$prelude.X`,
`$cmp.X`), never through `Files.library`'s lookup, and with no clash checks
on the prelude's own `use cmp;` (modules.rs `module_clashes`,
`reserved_module`, `find`). So:

- a program's own `prelude.kl` is its own module, as before (`use
  prelude;` finds it, or nothing, as in U; it never names klc's prelude);
- a program's own `cmp.kl` (and a device named `cmp`) is its own: `use
  cmp;` with a `cmp.kl` beside the file means that file, **with no
  ambiguity error** (libraries added from W on yield to a program's own
  module; the older libraries keep their rule); with none, `use cmp;` binds
  the name `cmp` to the prelude's `$cmp`, one module, not a second copy.
  A program whose own `cmp` hides klc's can't *name* `cmp.Ordering`, but
  `a.cmp(&b)` still works: the compiler reaches `$cmp` by its identity;
- `klc test lib/cmp.kl` loads one copy: module 0 has the identity `$cmp`,
  and the prelude's `use cmp;` finds it (modules.rs `own_library`, extended
  to the prelude's own uses);
- messages, hover and klc doc show `$cmp`'s items as `cmp.Ordering`;
  `$prelude`'s are bare (`PartialEq`), as the file sees them.

**Prelude names are the lowest priority, as in Rust.** A file's own items,
its imports (`use m.{X}`), its locals and parameters, its modules and
devices all hide a prelude name of theirs: `Drop`, `Formatter`, `drop`,
`cmp` (W's new names), so no program that named something so changes.
U's eight trait names stay reserved, as D24 decided when they could still
be reserved. A file whose own `Formatter` hides the prelude's can't write
`*Formatter` in a `Debug`/`Display` impl in that file (its other modules
can); the error says so, with the help to rename.

**The traits have their own table.** `TraitId`s index `Program::traits`,
not the struct, enum or function tables, and the prelude's nine are made
first (ids 0–8, `TraitId::COPY` ... `TraitId::DROP`), whatever the module
order; user traits follow.

**Why loading it changes no program's IR.** Neither file has a plain
function (lowered whether used or not); everything in them is a trait (no
code), a method (lowered only when reached, R4), a generic function or a
provided body (a template, lowered only per instance), or a C-like enum
(no type definition; printed only if printed). The one concrete tagged
type they name, `Option<cmp.Ordering>`, is interned while the prelude's
signatures are resolved, and is marked like milestone N's lazy types: its
`%enum` definition is emitted only when lowered code uses it (lower.rs
names type definitions by name and numbers helpers by first use, so its id
in the middle of the table changes nothing). The prelude is loaded last,
so the program's structs, enums and functions keep their ids. The prelude's
type parameters make `mono::instantiate` run for every program (it returned
early when there were none); it rewrites only calls with type arguments, so
nothing changes. A new runtime function (for `Formatter` or `drop`) is
declared where it is first used, never added to lower.rs's `RUNTIME_DECLS`
(which every program's IR holds). tests/ir.sums is the proof; if the build
finds any hash changed by the prelude alone, the builder stops and
reports.

**U's bounds, one to one.** Each of U's eight bounds is the prelude trait
of its name, with U's implications as supertraits (`Copy: Clone`, `Eq:
PartialEq`, `PartialOrd: PartialEq`, `Ord: Eq + PartialOrd`). types.rs's
`Bound` becomes `TraitId` and `Bounds` (a bit set) a small set of
`TraitId`s closed under supertraits; every place U asks
`bounds.has(Bound::Ord)` asks the same of `TraitId::ORD`. The places that
list `Bound::ALL` (lsp.rs's completion after `T:`, lsp_rename.rs,
modules.rs `reserved_module`, generics_tests.rs) list the traits a file
sees instead (W1).

**Which types have a prelude trait: still U's predicates** (D20, the brief:
"built-in impls exactly U's predicates"). `satisfies(t, trait)` for a
prelude trait is check/ops.rs's predicate, with one new rule: **every walk
stops at a struct or enum (template or instance) that has a user
implementation of the trait** (a written `impl`, or a derive of
`PartialOrd`/`Ord`), and answers from it: yes when the instance's
arguments meet the `impl`'s bounds (the derived ones: when its fields'
types have the trait, §25.4), otherwise `Why::ImplBound` with the `impl`.
"Every walk" means each sub-walk a predicate is built from, not only the
top of `satisfies`: `holds_union`, types.rs `compares_raw`,
`compared_params` and `compares_f64` (for `PartialEq`/`Eq`),
`params_in` and `holds_file` (for `Clone`), the `Debug` walk. So a
`struct Raw { b: []raw u8 }` with its own `PartialEq` makes `struct Outer
{ r: Raw }` comparable outside `unsafe`, and a user `PartialEq` plus
`impl Eq` on a type holding an f64 makes the types holding it `Eq`. `Defs`
carries the impl table so that ops.rs (which sees only `&Defs`) can ask.
For a user trait, `satisfies` asks the impl table (user traits have no
built-in implementations). So:

- a program without `impl ... for` and `derive` (every program written for
  U) gets every answer U gave, from the same code;
- a type that had a bound in U keeps it; one that hadn't (an `os.File`
  isn't `Clone`, a struct holding a raw slice isn't `PartialEq`) still
  hasn't, unless its own module implements it;
- an operation keeps its node (`==` an `H::Equal` or `H::Binary`, `<` an
  `H::Order` or `H::Binary`, `print` an `H::Print`, `clone` an
  `H::Clone`): the built-in implementation of a trait's method *is* the
  operation, lowered as U lowers it. A user implementation is called by
  the lowering of the same node (§25.11), so a program without one lowers
  every node exactly as before. Every operation that reports a predicate's
  reason handles `Why::ImplBound` ("`Stack<f64>` isn't `PartialEq`: its
  `impl<T: Eq> PartialEq for Stack<T>` needs `f64: Eq`"); the call sites
  that assumed printing is total stay right, because printing `impl`s take
  only printing bounds (§25.5).

**Automatic, opt-in and structural.** For a user struct or enum:

| Trait | Without an `impl` | A user `impl` | `#[derive]` |
|---|---|---|---|
| `Copy` | when it owns no memory and has no `Drop` at any part (U's `copies`, with M3's arm) | refused: "Kl's `Copy` is structural" (fix: `#[derive(Copy)]`) | checked assertion |
| `Clone` | when `clone` accepts it (U's `clonable`) | allowed on a type that isn't `Copy`; `clone` of a `Copy` instance of a generic type is always a copy, never the `impl` | checked assertion |
| `PartialEq` | U's `comparable` | allowed: replaces `==` for the type, everywhere (§25.4) | checked assertion |
| `Eq` | U's `comparable_total`, unless the type has a user `PartialEq` | `impl Eq for T {}`, only after a user `PartialEq` | checked assertion |
| `PartialOrd`, `Ord` | never (U: no struct or enum is ordered) | allowed | **generates** the order (§25.4) |
| `Debug` | always (P prints any value) | allowed, bounded only by `Debug`/`Display`: replaces the automatic form, inside values and (if no `Display`) at the top | checked assertion |
| `Display` | always: the type's `Debug` | allowed, bounded only by `Debug`/`Display`: replaces it at the top | refused |
| `Drop` | no cleanup | allowed on any struct or enum but a union; makes the type move-only (§25.6) | refused |

**Where §23.13's sketch was wrong, and what W does instead:**

1. `PartialOrd`'s method is `partial_cmp` returning `Option<cmp.Ordering>`
   (Rust's), with `lt`/`le`/`gt`/`ge` provided; `Ord` has `cmp` (and
   Rust's provided `max`, `min`, `clamp`). The sketch had `lt` required.
2. `Debug` and `Display` needed a method: `fn fmt(self, f: *Formatter)`
   with a built-in `Formatter` (§25.5).
3. "Each operation ... is the trait method its bound brings, resolved at
   monomorphization to the built-in implementation": operators stay their
   own nodes, never desugared into method calls; only a user
   implementation is a call, made by the lowering of the node. Desugaring
   every `==` into `PartialEq.eq` would have had to be undone for every
   program to keep its IR.
4. "The built-in implementations are U's predicates' answers": plus the
   new rule, in every walk, which answers from the user implementation at
   a struct or enum that has one.
5. "`#[derive(PartialEq)]` may be accepted as a no-op": a derive of an
   automatic trait is a *checked* assertion: `#[derive(Copy)]` on a type
   holding a String is an error, as Rust's is.
6. "A deep drop (Rust's `Drop`) ... with it a generic body could dispose
   of a `T`": the disposal is a built-in `drop(x)` for every type, which
   runs a user `Drop` where there is one; `Drop` alone couldn't dispose of
   a String (§25.6). And a `Drop` type is never `Copy` (Rust's rule).
7. "W may also allow a static `str` as a type argument": not in W
   (§25.18 WD19).
8. "The names U reserved": W reserves no further name; its new prelude
   names are hidden by a program's own (M1).
9. The sketch didn't see three consequences of user code running inside
   operators: the one-input rule's leaf rule for type parameters (§25.10),
   the global-owner rule (§25.10) and the handler rules (§25.11).

### 25.4 Equality, ordering and `derive`

**Equality stays automatic** (§23.13, OPEN_ITEMS' W row): every user
struct and enum compares by content, as since 2026-11-21. A user
`impl PartialEq for T` replaces it for `T`: `a == b` calls `T`'s `eq`,
`a != b` its `ne` (Rust's: `!=` calls `ne`, whose default is `!eq`), and
so do `assert_eq`/`assert_ne`, generic code with `T: PartialEq`, and the
automatic `==` of every type holding a `T` by value (a struct's field, an
enum's payload, an array's element, a tuple's element, a `[dyn]T`'s
contents): each compares its `T` parts with `T`'s `eq`, as Rust's derived
`PartialEq` calls its fields'. Why allow it: Kl's `==` on a `box` compares
addresses (§23.3), so a tree of boxes can't be compared by content without
it, and a type holding a raw slice gets `==` only this way.

- Lowering shortcuts that skip comparing are off where a user `eq` would
  run: `memcmp_size`'s fast path, and the sequence comparison's "same
  memory, so equal" shortcut (lower.rs, today kept only for elements
  without f64), both through one predicate, `has_user_eq(type)`.
- **C-like enums** are honoured too: `==` on a C-like enum with a user
  `PartialEq` is an `H::Equal` (check.rs), not today's scalar `H::Binary`,
  and mono.rs's normalization of scalars asks `user_impl` before turning an
  `H::Equal` or `H::Order` into an `H::Binary` (a question about one type).
- **Patterns never call `eq`.** Kl has no constant patterns (a name in a
  pattern binds; literals exist for integers, bools and strings, whose
  `==` no user can replace, §25.7), so `match x { Level.Low => ... }`
  tests the variant while `x == Level.Low` calls a user `eq`; the guide
  says so.

`Eq` after a user `PartialEq` is the user's promise, `impl Eq for T {}`
(Rust's); without a user `PartialEq` it is automatic (U's: no f64 compared
by value), and an `impl Eq` would be either redundant or a lie (a struct
with an f64), so it is refused with the reason.

**Ordering is opt-in**, as in Rust: no struct or enum is ordered until it
says so.

- `#[derive(PartialOrd)]` on a struct: lexicographic, field by field in
  declaration order, as Rust's: the first field pair that isn't `Equal`
  decides, and if that pair is unordered (an f64 NaN) the whole comparison
  is unordered (`partial_cmp` gives `None`, every `<` false); so `{1, NaN}
  < {2, 0}` is true. On an enum: by discriminant (the tag value, signed for
  a signed tag type, as Rust's derive uses the discriminant), then the
  payloads lexicographically; a C-like enum by its value (an `H::Binary`
  on the tag, the built-in order of its integer).
- `bool` is ordered from W on (`false < true`, Rust's), so that a struct
  with a `bool` field can derive: `orderable` gains `bool`. A program U
  refused (`<` on two bools) is now accepted; no accepted program changes.
- `#[derive(Ord)]` needs `PartialOrd` derived or implemented
  (`#[derive(Ord)]` alone: "`Ord` needs `PartialOrd`: write
  `#[derive(PartialOrd, Ord)]`", with the fix) and `Eq` (automatic or
  implemented).
- **The derived bounds are structural**: a derived `Pair<A, B>` is
  `PartialOrd` exactly when its fields' types are, so `Pair<i64, f64>` is
  `PartialOrd` and not `Ord`, and `Idx<T>` (unused `T`, D27) is `Ord` for
  any `T`. Rust's derive bounds every parameter instead; Kl's automatic
  traits are already structural (U's predicates), and the derive follows
  them (§25.18 WD6).
- **What the derive checks at the declaration**: each field whose type
  holds no parameter must have the trait (an f64 field and `Ord`: the
  error says why, as U's `Ord` errors do; a field of an unordered struct:
  "`Version` can't derive `PartialOrd`: its field `tag` is a `Tag`, which
  isn't `PartialOrd`", with the fix adding the derive to `Tag` when its
  file is the program's); a field holding a parameter is decided per
  instance, structurally, so `#[derive(Ord)] struct Wrap<T> { x: T }` is
  accepted and `Wrap<f64>` isn't `Ord`. Fields that are sequences or
  tuples of non-integers, `Option`s, boxes or views aren't ordered in W
  (§25.12), so a type holding one can't derive.
- What a derive generates: no Kl function. The type is marked, so that
  `satisfies` answers from the fields, `<` on it is an `H::Order` (the
  sequences' node, now also for derived types), and the lowering makes one
  comparison helper per type (`kl.cmp.N`, made only when used), returning
  -1, 0, 1 or "unordered". `x.partial_cmp(&y)` and `x.cmp(&y)` on a derived
  type call that helper too.
- A user `impl PartialOrd`/`impl Ord` instead: `<`, `<=`, `>`, `>=` call
  its `lt`, `le`, `gt`, `ge` (its own or the provided ones), and a derived
  type holding it calls its `partial_cmp` for that field.
- Derives of the automatic traits (`Copy`, `Clone`, `PartialEq`, `Eq`,
  `Debug`) are checked, not generated: an error when the type doesn't
  have the trait automatically for every instance whose parameters have
  it (U's `owns_without_params` for `Copy`, the same structural walk for
  the others), with the reason (`#[derive(Copy)] struct S { name: String
  }`: "`S` can't be `Copy`: its field `name` owns memory"); a derive beside
  a user `impl` of the same trait is "`T` implements `Debug` twice". On a
  union: refused (Q2's unions have no `==` and no order).

### 25.5 Printing: `Display`, `Debug` and the `Formatter`

`print`, `os.eprint`, `format` and `append` to a String show each value
at the top with `Display`, and every value inside another (a field, an
element, a payload, `assert_eq`'s values, `unwrap`'s error, a panic's
values) with `Debug` (U's `printable_top`/`printable_inside`). For every
type without a user implementation nothing changes. A user `impl Debug
for T` replaces P's form of `T` wherever P printed it; a user `impl
Display for T` replaces it at the top. A type's automatic `Display` is its
`Debug` (its own or the automatic one), as P has always printed a struct
at the top in its `Debug` form.

```kl
impl Debug for Celsius {
    fn fmt(self, f: *Formatter) {
        f.write(self.deg, "°C");
    }
}
```

**Printing stays total.** An `impl` of `Debug` or `Display` for a generic
type may bound its parameters only by `Debug` and `Display`
(`impl<T: Display> Display for Stack<T>`), so every type is still `Debug`
and `Display` whenever its parameters are, as U's predicates say, and the
call sites that assume printing is total (check/option.rs's `E: Debug`,
P's printing of any value) stay right. Another bound is refused ("printing
must work for every `Stack<T>` whose `T` prints").

**`Formatter`** is a built-in type (the runtime's `struct kl_sink`: where
the output goes, standard output or error, a String being built, a
panic's message), a prelude name seen bare in every file unless hidden
(Rust's `std::fmt::Formatter`; §25.18 WD4 says why not `fmt.Formatter`).
It is opaque and never a value: it exists only behind a `*Formatter`
(Rust's `&mut Formatter`), as a parameter. It has no fields, can't be made
(no literal, `alloc`, `take`, `[x; n]`), stored, compared, printed or used
as a type argument; it holds no loans. Its two methods take any number of
values of any type, as `print` does:

- `f.write(a, b, ...)`: each value as `print` shows it at the top
  (`Display`: a str unquoted);
- `f.write_debug(a, b, ...)`: each value as inside another (`Debug`: a
  str quoted), Rust's `{:?}`.

To delegate to a field, a `fmt` writes it (`f.write(self.inner)`); the
guide shows that, not `Display.fmt(&self.inner, f)`, since `x.fmt(f)` is
ambiguous on every type (every type is both `Debug` and `Display`).

`fmt` returns nothing: a sink can't fail (`format` panics when memory runs
out, as today), so Rust's `fmt::Result` has nothing to carry (§25.18
WD4). There are no widths or flags (Kl has no format strings; `fmt.hex`
and the like still format numbers into a String, which `f.write` takes).

What it costs and what it may do: printing a value with a user
implementation calls the `fmt` function with the sink in hand, from the
per-type printing helper (lower/print.rs), so printing still never
allocates unless the user's `fmt` does, which the handler rules check
(§25.11). Every value of the print, and `append`'s target, is held across
that call (§25.10). A `fmt` that prints `self` with its own trait
(`f.write(*self)` in `Display.fmt`) recurses without end, as in Rust; klc
warns where it sees that directly. A panic inside a `fmt` called to print
a panic's message: the runtime's `kl_panic_begin` notes that a panic is
being printed, prints the inner panic's message on a new line and exits
with 101 (runtime/klrt.c).

### 25.6 Deep drop: `drop` and `Drop`

**The decision** (§25.18 WD7): W adds `drop(x)`, a built-in function that
takes any value by move and frees everything it owns, and the prelude
trait `Drop`, whose `drop(var self)` a type may implement to run first.
Nothing is dropped unless a program calls `drop`: no drop at the end of a
scope, no change to `free`, which stays shallow, and leaks stay a run-time
check (`--leak-check`, milestone D). Rust's scope-end drop is not in W:
every Kl program frees by hand today (`free`, `defer free(x)`), so
dropping at scope end as well would free twice, and changing that would
change every program and milestone D's decision (Graham, 2026-11-22: "no
automatic free").

**What `drop(x)` does**, generated per type as `clone`'s deep copy is
(`kl.drop.N`, only when used):

1. `x` is moved (as any argument by value: a moved or partly moved `x`
   can't be given; `drop(p.name)` moves the field out, as `free(p.name)`
   does). `defer drop(x)` is fine, as `defer free(x)` is (moving `x`
   after it is the existing error).
2. If the type has a user `Drop` and the value isn't the **zero value**
   (below), its `drop` runs with `*Self` pointing at the value. It may
   change the value (`take` a field, `swap`), not move out of it (the
   ordinary rule for a view).
3. Then each part, depth first, in declaration order (Rust's order): a
   struct's fields, a tuple's elements, an array's elements, the live
   variant's payload of an enum (`Option` and `Result` included), each
   dropped the same way (its own `Drop` first, unless zero); a String
   freed; a `[dyn]X` or `box []X`: each element dropped, then the array; a
   `box X`: its `X` dropped, then the box (a null box is nothing).
4. Nothing is followed through a view or a raw pointer: neither owns.

So `drop(x)` frees exactly what Kl's ownership rules say `x` owns, which
nothing else can reach (it was moved in); it is sound for every type, with
no bound (Rust's `drop<T>` has none).

**The zero value, and what a `Drop` sees.** Kl makes zero values where
Rust can't: `take` leaves one, `alloc` and `alloc([]T, n)` give them, and
`[]`/`null` are zero. A container emptied with `take` element by element
(chapter 10's `pop`) then dropped would run each element's `Drop` on a
zero value: harmless for memory (dropping null or `[]` does nothing),
wrong for a `Drop` that closes a descriptor (fd 0 is standard input) or
counts. So: **a user `Drop` never runs on a value whose bytes are all
zero**; the drop helper tests that first (one comparison with zero, of
the value's size). The zero value is the "already given up" state; a type
whose live values may be all zero (an `Fd { fd: 0 }`) gives itself a field
that is true while live, as lib/os.kl's `File` has `open`. The failure
this leaves is a leak (a live all-zero value's cleanup skipped), which is
the failure Kl already accepts and `--leak-check` reports, never a cleanup
run twice. The guide says it with the `open` example; traits_drop tests it.

**A `Drop` type is move-only** (Rust's rule: a `Drop` type is never
`Copy`). types.rs `owns` gains an arm: a struct or enum with a user
`Drop`, or holding one by value (a field, an element, a payload, an
`Option`), owns, so it moves, `copies` refuses it, `[x; n]` can't repeat
it, and a generic `Guard<T>` with `impl<T> Drop for Guard<T>` moves for
every `T` (`Guard<i64>` included). No U program has a `Drop`, so no answer
of U's changes. This is the opt-out of `Copy` for handles: `struct CBuf {
p: *raw u8, n: i64 }` with a `Drop` that frees `p` in `unsafe` is
move-only, so it can't be dropped twice through a copy. `impl Drop` is
allowed on any struct or enum (not a union, whose fields are plain data).

- `drop` of a view or a raw pointer is an error ("`drop` frees what an
  owner holds, and a view owns nothing" / "... a raw pointer: `free` it in
  `unsafe`"). Of a type that owns nothing and has no `Drop` (an `i64`, a
  `Copy` struct) in non-generic code: a warning, "does nothing" (Clippy's
  `drop_copy`); in generic code, nothing for such an instance (no helper,
  no call).
- `x.drop()` and `Drop.drop(&x)` are errors (Rust's E0040): calling the
  cleanup without the freeing would leave `x` usable, and the next `drop`
  would run it twice. "use `drop(x)`", with the fix.
- `free` stays shallow, also of a box whose target has a `Drop`. U's
  warning for `free` of a `box T` in generic code, and the drop warning
  (D23), gain a help line: "`drop(x)` frees it and everything it owns",
  with a quick fix inserting `drop(x);` where the value is dropped unmoved.
  Their wording ("is dropped here without being moved") is kept, so U's
  expected warnings change by the help line only (invariant 1).
- `drop` is heap use, refused in handlers as `free` is, when it frees:
  `drop` of a type parameter counts only for instances whose type owns
  memory or has a `Drop` (§25.11), so `a.max(b)` on integers, whose
  provided body drops a `Self`, works in an `every` handler.
- A long chain of boxes is dropped by recursion, one frame per box, as in
  Rust; a list long enough to exhaust the stack must be dropped in a loop
  (`take` each `next`), which the guide shows.

**`drop` resolves like any name** (the coordinator's ruling on M2): a
local, a parameter, the file's module's items, its imports (`use
store.{drop}`), its devices and modules, in that order, and only when none
is found the prelude's built-in. `free`, `take`, `clone` and the older
built-ins can't be redefined; `drop` can, because programs already did:
tests/run/modules_checked/cells.kl and tests/fail/modules_borrow/store.kl
define `pub fn drop(c: box Cell)`, and a module importing one (the
review's t/dropimp) calls it under U and keeps calling it under W. The
language server's hover says which `drop` a call is; renaming a function to
`drop` where the built-in is called is refused (§25.13).

Why the trait at all, when `drop(x)` alone frees every owner: a type that
holds what Kl's ownership doesn't see (memory behind a raw pointer, C's
memory, a count kept elsewhere) needs code to release it, and generic
containers can then release such types correctly (`cmp.max` drops the
smaller of two owners, `Stack<T>.clear` its elements).

### 25.7 Coherence (Q2)

**The orphan rule, with modules for crates.** An `impl Trait for TYPE` must
be in the module that declares `Trait` or the module that declares
`TYPE`'s head. The prelude's traits belong to no module of the program,
nor do built-in types; so:

| Trait | Type | Where the `impl` may be |
|---|---|---|
| prelude | the program's or a module's struct or enum | the type's module |
| prelude | built-in | nowhere: klc's built-in implementations only |
| user | built-in (`i64`, `String`, `[dyn]T`, ...) | the trait's module |
| user | user | the trait's module or the type's |

Why: every program combines modules it didn't write, and with this rule
no two modules can give the same type the same trait, so combining them
never makes a conflict; a reader finds an `impl` beside the trait or the
type. Kl compiles every module every time and could check the whole
program instead, but then adding a module could break a program that
didn't change.

**Heads.** `TYPE` is a head applied to the `impl`'s parameters, each once,
in order (D13's rule for inherent `impl`s): a struct or enum (template or
not; a union too, but not for `Drop`), an integer type, `bool`, `f64`,
`String`, `[N]_` (per `N`), `[dyn]_`, `box _`, `box []_`, `Option<_>`,
`Result<_, _>`, a tuple of `n` elements, `*raw _`, `[]raw _`, Q2's
`Range<_>`/`RangeInclusive<_>`. Not: a view (`*T`, `*const T`, `[]T`,
`[]const T`, `str`: a method's `self` would be a pointer to a view, which
§9.2 forbids; "implement it for `String`, or for the type the view points
to"), `()`, `!`, a function type, `Formatter`, a type parameter (a blanket
impl), an instance written with concrete arguments (`impl Shape for
Stack<i64>`).

**Built-in methods can't be shadowed.** Several built-in types have
methods of their own (`Option`'s and `Result`'s, check/option.rs; Q2's
ranges', check/range_values.rs; f64's, check/float.rs; the atomic
operations on integers and bools, `load`, `store`, `swap`, `fetch_add`
...). A user trait implemented for such a head whose methods (required or
provided) include one of those names is refused at the `impl`: "`f64` has
a built-in method `max`, which `x.max(...)` would call instead of
`Bounded.max`". klc's built-in implementations of the prelude's traits are
checked against the same lists by a unit test (no prelude method is a
built-in method's name on a type that has the prelude trait built in).

**Overlap.** With one head per `impl` and every argument a parameter, two
`impl`s of a trait overlap exactly when they have the same head: at most
one `impl` per (trait, head), found through a table, `Globals::impls:
(TraitId, Head) -> ImplId`. For the prelude's traits a user `impl` and the
automatic implementation never both apply: the user's replaces it (§25.3);
a user `impl` of `PartialOrd`/`Ord` and a derive of it are "implemented
twice".

**No blanket impls** (`impl<T: Display> Show for T`) and **no per-instance
impls** in W (§25.18 WD8): each would need overlap rules with negative
reasoning or specialization (is there a `T` that is `Display` and also has
another `impl`?). A blanket's use is served by a bound (`T: Display`) or a
supertrait; a per-instance `impl` by a method of an `impl` with bounds.

### 25.8 Method calls and name resolution

**`x.m(...)`** looks for `m` in this order, first on the receiver's own
type, then (if nothing is found there) through each view or box to the
type it reaches, as R follows them (Rust's autoderef order: the outer type
first). At each type:

1. an inherent method: R's `impl Name { ... }`, and the built-in methods
   of built-in types (`Option`'s, `Result`'s, ranges', f64's, the atomic
   operations), which act as inherent; each of these paths falls through
   to step 3 instead of ending with "has no method" (check/option.rs
   `builtin_method`, range_values.rs, float.rs, the atomic path);
2. a field of a function type, called (as before W);
3. a method of a trait the type implements (a user `impl`, or a built-in,
   automatic or derived one), among the traits **the file sees**: the
   prelude's, the file's module's, and those of the modules it uses
   (Rust's "the trait must be in scope", so that adding a module elsewhere
   never changes what a call means). A trait `impl`'d by the type but not
   seen gives "no method `area` on `Point`" with "the trait `shapes.Shape`
   has it: add `use shapes;`" and the fix.

So with `impl<T: Shape> Shape for box T` and `impl Shape for Node`,
`b.area()` on a `b: box Node` is the box's; `(*b).area()` is the node's.
(The first version wrote `impl Shape for box Node`, which §25.7's rule
refuses as one instance of `box _`: corrected in the build, B1 below.) An `impl` on
`*raw _` takes the raw pointer itself as its receiver's target (`self` is
a `*const *raw T`), so calling it needs no `unsafe`; only following the
pointer inside the method does. A receiver that is an integer literal
(`5.area()`) has the type a literal has with nothing to go by, `i64`, as
`let n = 5`.

Two traits giving `m` at the same type is an error at the call, "`m` is a
method of both `A` and `B`: write `A.m(&x)` or `B.m(&x)`", with both as
fixes (Rust's E0034); `x.fmt(f)` is the common case.

**No call written before W changes meaning.** Inherent methods (built-in
ones included) and fields come before trait methods, so the prelude's new
methods on every type (`eq`, `ne`, `clone`, `fmt`, and `partial_cmp`,
`cmp`, `max`, ... on the ordered ones) never change an existing call; a
struct with a field `max: fn(...)` or an inherent `eq` keeps calling what
it called. R's rule that a method can't share a name with a field or (for
an enum) a variant applies to the methods a user `impl` **writes**
("`area` is a field of `Rect`: the trait's method would be hidden by it in
`r.area(...)`; rename the field"); a provided, derived or built-in method
of that name is simply hidden by the field, and stays reachable
qualified: `struct Bounds { min: i64, max: i64 }` may derive `Ord`, and
its `Ord.max(a, b)` is written so.

**Messages for types without a user `impl` stay U's.** "has no method"'s
"did you mean" and "its methods are:" lists leave out the prelude's methods
of a type that has no user implementation of a prelude trait (so `p.clne()`
on a plain struct gets U's message, the review's t/eqm.kl); the note on a
built-in type ("built-in types have none") is reworded only for a type
that implements a trait the file sees.

On a type parameter `t: T`, `t.m()` looks only at `T`'s bounds and their
supertraits; a method none of them has is U's missing-bound error, with
the fix adding the one trait the file sees that has `m` ("`area` needs
`T: Shape`").

**`x.y` in Kl's order** (§13 "What `x.y` means"), two new cases:

- `x` a trait (not a local): its method or associated function `y`
  (`Shape.area(&s)`, `Shape.unit()`, `Shape.area` as a value);
- `x` a type parameter (not a local): an associated function or method
  of its bounds (`T.unit()`, `T.area(&t)`).

And on a built-in type's name (`i64.y`, `String.y`, `f64.y`): its built-in
associated items first (`u8.MAX`, `f64.from_bits`), then the seen traits'
associated functions. A trait shares the namespace of types, so at most one
of the rules applies to a name.

**What a call checks.** A method of an `impl` with bounds (`impl<T:
Shape> Shape for Stack<T>`) on `Stack<X>` checks `X: Shape` at the call
(U's "`impl`'s bounds at a method call"). A trait method's own type
parameters are inferred as U infers (§23.2). Trait methods of other
modules are visible as their trait is (a private trait's methods only in
its module); an `impl`'s methods have no visibility of their own.

### 25.9 Dispatch: static only (Q3)

Every trait method call is resolved to one function when the instance is
made (monomorphization, as U); there is no `dyn Trait` in W (§25.18 WD1).
Trait objects would need, in Kl:

- fat pointers (data and vtable) that are *views* (`*dyn Shape`), so
  second-class (§9.2): they couldn't be stored, which is what they are
  for; or owners (`box dyn Shape`), whose `free` must know the size and
  alignment, and whose drop the vtable must carry;
- object safety (no `Self` by value, no generic methods, no associated
  functions in a `dyn` trait), and a rule for the one-input rule through
  a vtable call (whose view sources are the trait's, §25.10, so this part
  would carry over);
- a vtable layout and `--checked` checks on indirect calls.

That is a milestone of its own, if ever. What a program does instead:

- **values of several types in one place**: an enum with a variant per
  type, and a `match` (or a method on the enum that matches once and calls
  the variant's trait method): closed, but checked for exhaustiveness and
  without indirection;
- **code over several types**: a generic function with a bound, one
  instance per type;
- **open sets of callbacks**: a struct of function values (Kl's function
  values have no captures; the context is a value passed alongside, or an
  index into a table).

The guide's traits chapter shows the enum form beside the generic one.

### 25.10 Ownership and views in trait methods (Q6)

**A trait method is a function, its receiver a parameter** (R's rule): a
call of a trait method is checked by own.rs, borrow.rs and loans.rs as the
call `Trait.m(R, args)`, the receiver built by R's table (§13 "The
receiver"), so every rule of §9 applies as written: `var self` needs a
writable place, `self: Self` moves an owner, a temporary receiver is a
hidden local. In generic code the call is an `H::TraitCall` (§25.11),
which the checkers see as an `H::Call` with the trait's signature.

**A trait method's view sources come from one signature, the trait's**
(the lesson of U's B1). `hir::Program::sources_of(func)` (U8) gains two
cases: the method of an `impl` and an instance of a provided body both
answer from the trait's declaration of the method, with `Self` the trait's
type parameter. borrow.rs at every call (concrete, generic, qualified,
through a function value), loans.rs `returned` in every `impl`'s body and
every provided body, own.rs's staticness, and the debug recheck all ask
`sources_of`, so an `impl` can't return a view of a parameter the trait's
callers don't hold as a loan, whatever its own `Self` could reach.

**What `Self` and a bounded `T` can give a view of.** U made a type
parameter a leaf for `reaches` (D18): "a `*const T` can't become a `*const
i64` in safe code", true while a `T` had no methods. With traits it isn't:
`fn name(self) -> str` makes a `str` out of a `*const Self`. So a type
parameter (and a trait's `Self`) reaches, besides itself, the **targets of
its view-returning methods**: for each method of its bounds (with
supertraits) whose receiver is a view and whose result holds a view
(`view_like`), the types that result views (`view_targets`: `u8` for a
`str`, `i64` for a `*const i64`) and what they hold. Only when such a
target is a type parameter other than the parameter itself (a method's own
`fn get<U>(self) -> *const U`) does it reach every type. `reaches(X, T)`
for a concrete `X` stays false.

- No prelude trait has a view-returning method (`eq`, `partial_cmp`,
  `cmp`, `clone`, `fmt`, `drop` return none), so every type parameter of
  every U program stays a leaf and every U program's sources stay as they
  were.
- With `trait Named { fn name(self) -> str; }`, a `T: Named` reaches `u8`:
  `fn find<T: Named>(s: *const Stack<T>, k: *const i64) -> *const i64` has
  one source (`k`; a `Stack<T>` can give a `u8`, not an `i64`), as D18
  wants, while `fn label<T: Named>(x: *const T, s: str) -> str` has two and
  is refused as the same function written for one type would be ("either
  `x` or `s` could give the result"). In the trait itself `fn tag(self, s:
  str) -> str` is refused the same way, at the trait.
- This is sound because every `impl`'s body is checked against the
  trait's sources: an `impl` can only return views of what the trait's
  signature allows.

**Operations that run user code are calls.** In U, `==`, `<`, printing
and `clone` ran only klc's code, which touches nothing but its operands. A
user implementation may touch more: a top-level variable in particular.
So an operation that may run user code is a call for borrow.rs, and
§9.4's refined rule ("a view of a global owner can't be live across a
call") applies to it. Precisely (the coordinator's rulings on M4 and M5):

- **Which operations**: `print`, `os.eprint`, `format`, `append` to a
  String, `panic` with values, `assert_eq`/`assert_ne`, `unwrap`/`expect`
  printing an `Err`, main's and a test's `Err` printed, `==`/`!=`,
  `<`/`<=`/`>`/`>=`, `clone`, `drop`, and `Formatter.write`/`write_debug`.
- **When**: in non-generic code, when a value's type has a user
  implementation of the operation's trait (`PartialEq`, `PartialOrd`,
  `Debug`/`Display`, `Clone`, `Drop`) at a part the operation visits; in
  generic code, when a value's type holds a parameter **and the program
  has at least one user implementation of that trait** (the program is
  compiled whole, so this is known). A U program has none, so nothing of
  U's changes (§25.18 WD15).
- **What is held across the call**: every value the operation evaluates,
  as a read-only view argument, and `append`'s target as a writable one.
  This also covers the operations that evaluate every value first and
  print after (lower/print.rs `eval_all` for `format`, `panic` and
  `assert_eq`: a shallow copy of each value is taken before any `fmt`
  runs): all of them are held across every user `fmt` of the operation.
  So `let s = format(p, G);` with a global `G: String` and a `p` whose
  `Display` appends to `G`, `append(&G, p)`, and `let v = &G.xs[0];
  print(p); *v` are refused whenever any part of any value may run user
  code (the review's t/globappend.kl shapes; U accepts them today, and
  still does without a user `Display`).
- **Non-locality**: an `impl` added in one module can refuse code in
  another that holds a view of a global owner across such an operation
  (and, §25.11, handler code). The error names the `impl` ("`print` of a
  `Point` may run `impl Display for Point` (geo.kl:12), which could change
  `G`"); the guide's traits chapter explains it.

**`self: Self`, moves and the drop warning.** A provided body taking
`self: Self` of a `Self` without `Copy` follows U's rules for a `T`: it
moves, and dropping it unmoved is D23's warning, now with `drop(self)` as
its fix. `Ord.max` (§25.3) drops the other value instead of leaking it.

### 25.11 Checking and monomorphization

**Declarations** (names.rs): traits (`TraitDef`: name, key, module, `pub`,
supertraits, methods with their signatures over `Self`, provided bodies,
the view targets of §25.10), then `impl`s (`ImplDef`: trait, head,
parameters and bounds, the methods by the trait's method index, `None` for
a provided one, derived or written, module), each checked for the orphan
rule, the head, overlap, built-in method names (§25.7), missing and extra
methods (with the "implement missing methods" fix), the signatures against
the trait's, supertraits (an `impl Ord for X` needs `X: Eq + PartialOrd`,
with the derive as a fix), and the rules of §25.3–§25.6.

**Keys, never parsed** (the review's m8, U's m2 again). A trait's method
declarations are keyed as R keys methods, `Shape::area`,
`shapes.Shape::area` (a trait key has no `<`, so U's `func_symbol` reads
them as it reads `geo.Point::len`). An `impl`'s methods are keyed by an
opaque id, `impl#N::area`, with the trait, head and module kept as fields
(`Func::of_impl: Some((ImplId, method index))`); nothing splits such a key:
their symbol and debug name are made from those fields by `type_name`
(`Func::sym`, as U's instances), and lower.rs `func_symbol`, mono.rs
`instance_symbol`, gen_board.rs and the language server's and klc doc's
module-from-key code take an `impl#` key's module from its `ImplDef`.

**Bodies.** A provided body is a generic function whose first type
parameter is `Self`, bounded by the trait (and so its supertraits), checked
once (U's way). An `impl`'s methods are checked as methods of their type
(generic when the `impl` is). A call resolves:

- on a concrete type, or a type whose head is known (`Stack<T>`): through
  the table to the `impl`, then to its method (an `H::Call` of a function,
  with the `impl`'s parameters as type arguments when it is generic), to
  the provided body (an `H::Call` of the template with `Self` and the rest
  as type arguments), or, for a built-in, automatic or derived
  implementation, to the operation:

  | Method, built in | Becomes |
  |---|---|
  | `eq`, `ne` | `*x == *y`, `*x != *y` (`H::Binary` of scalars, else `H::Equal`) |
  | `lt`, `le`, `gt`, `ge` | `<` ... on the values (`H::Binary` of integers, f64, bool and C-like enums; `H::Order` of sequences and derived types) |
  | `partial_cmp`, `cmp` | the type's comparison helper (`kl.cmp.N`, as derived types have, made for any orderable type: integers, f64, bool, String, integer sequences), turned into `Option<cmp.Ordering>` or `cmp.Ordering` |
  | `clone` | `H::Clone` |
  | `fmt` | `H::Print` of the value to `f` (top for `Display`, inside for `Debug`) |
  | `max`, `min`, `clamp`, `ne`, `lt` ... of a user `impl` that doesn't write them | the provided body's instance |

- on a bare type parameter: `H::TraitCall(TraitId, method, Self, type
  arguments, arguments)` and, as a value, `H::TraitRef(...)`; borrow.rs and
  loans.rs see a call with the trait's signature and sources.

**Monomorphization** (mono.rs, U's worklist): in an instance, `subst`
makes `Self` concrete and `normalize` resolves each `H::TraitCall` and
`H::TraitRef` exactly as a concrete call resolves above (the same function,
check/generic.rs `resolve_method`), so no `TraitCall` reaches lower.rs. Its
normalization of `H::Equal`/`H::Order` of scalars asks `user_impl` first
(a C-like enum with a user `impl` keeps its node, §25.4). A built-in
implementation's method used as a function value gets a small generated
function (`PartialEq<i64>.eq`), made only when used. An instance of an
`impl`'s method or of a provided body is made, named and lowered as any of
U's.

**Operations on types with user implementations.** `H::Equal`, `H::Order`,
`H::Print`, `H::Clone` and the new `H::Drop` keep their nodes; their
per-type lowering (lower.rs's equality and clone, lower/print.rs's
printing, the new comparison and drop helpers) asks, for each type it
handles, `Program::user_impl(trait, type)`: a question about one type, so
U's rule "lowering branches on one type, never on how two relate" holds.
Where the answer is an `impl`, it calls the function (`eq`/`ne`,
`lt`/`le`/`gt`/`ge` or `partial_cmp` inside a derived order, `clone`,
`fmt`, `drop`), spilling a value operand to a stack slot for its address;
the shortcuts of §25.4 are off for such types. `clone` of a `Copy`
instance is a copy, whatever `impl` its template has (§25.3). The
reachability walk (mono.rs `reached`, U's one walk) adds, for each such
node, the `impl` functions its helpers will call (walking the operand's
type as the helper does) and makes the instances they need (a generic
`impl`'s method at `Stack<i64>`, a provided `lt` at `Version`), so every
function a helper calls is lowered.

**The expansive-cycle test** (U's D11) gets edges from trait calls:

- a call whose `Self` has a known head gives the `impl`'s parameters the
  head's arguments, as a method call of an instance does (growing edges
  where an argument isn't a bare parameter);
- a call on a bare parameter `U` (whose `impl` is found by taking `U`'s
  type apart) adds non-growing edges from `U` to the provided body's `Self`
  (when the method has a provided body) and to the parameters of every
  `impl` of the trait. The first version said such a call adds no edge;
  the review showed a cycle it missed (a provided body passing `Wrap<Self>`
  to a generic function that calls the same method on its parameter, which
  only the 32-level backstop stopped). These edges don't grow types, so
  they refuse nothing finite, and the cycle is reported at its growing
  edge as D11's error.

The backstop (32 levels) stays.

**The handler rules** (check.rs `contexts`): a function reached from a
handler may not use the heap or wait where nothing can run (chapter 18's
rules), including what it calls. A call that resolves to an `impl` is followed to it; an operation
on a concrete type with user implementations is followed to them; and in
generic code, as U counts a `clone` of a `T` as heap use, an operation or
trait call on a parameter counts as calling every user implementation of
its trait in the program (the worst case, so that no error waits for an
instance; §25.18 WD16). One exception, `drop` of a type holding a
parameter: it is heap use only for instances whose type owns memory or
has a `Drop`, which `contexts` decides by substituting the type arguments
along the calls it follows from the handler (the same arguments mono.rs
uses), so `a.max(b)` and `cmp.max(a, b)` on integers are fine in a handler
and on Strings refused, at the handler's call, with a note at the `drop`.
`print` of a `Point` whose `Display` uses `format` in an `every` handler is
refused at the `print`, with a note at the `format`.

**The debug-build recheck** (U's D35) also checks that no `H::TraitCall`,
`H::TraitRef` or `Self` is left in an instance, and that every
`user_impl` a lowering helper will ask for has its function reached.

**DWARF and symbols.** An `impl`'s method, and an instance of a provided
body, is named `Trait<Type>.m` in the symbol form (U's `Form::Symbol`),
with the `impl`'s module in front (for a provided body's instance, the
module of the type's `impl`): `"kl::Shape<Square>.area"`,
`"kl.geo::Shape<geo.Point>.describe"`, `"kl::Display<Stack<i64>>.fmt"`.
No other symbol can have it: there is one `impl` per (trait, head), and a
trait shares its name space with types, so `Shape<...>` is never a struct
instance. lldb takes `b Shape<Square>.area` (U showed it takes `<` in
names); messages and hover say "`Square.area` (of `impl Shape for
Square`)". `Formatter` is a pointer to an opaque `DW_TAG_structure_type
Formatter` with no members.

**IR hashes.** A program without `trait`, `impl ... for`, `derive` and
`drop` (every program before W) has no user implementation: every
predicate answers as U, no helper calls user code, no `TraitCall` exists,
and the prelude adds nothing to the IR (§25.3). Every recorded hash stays
(tests/ir.sums), which W1 (the prelude loaded) and each later step check
before anything new is lowered.

### 25.12 What the library gains, and what is left (Q5)

W keeps the library small:

- **The prelude** (§25.3): the nine traits, their provided methods, and the
  built-in implementations, which are the operations Kl already has; `drop`
  and `Formatter`.
- **lib/cmp.kl**: `cmp.Ordering` (derived `PartialOrd`, `Ord`) and its
  methods, `cmp.max` and `cmp.min` (generic, so lowered only per instance).
- **`print`'s formatting is `Display`/`Debug`** (§25.5), `==` is
  `PartialEq`, `<` is `PartialOrd`, `clone` is `Clone`: each operation is
  its trait's built-in method, and a user type implementing the trait takes
  part in it everywhere the operation is used.
- **`bool` is ordered** (§25.4).

Left for later (OPEN_ITEMS §2 gets the list):

- **Iteration** (`for x in v` over a user type): Rust's `Iterator` needs an
  associated type (`Item`), and adapters need closures or iterator values.
- **Operators** (`Add`, `Neg`, `Index`, ...) and conversions (`From`,
  `Into`, `TryFrom`): generic traits and associated types (`Output`).
- **`len`** stays the built-in `.len` of sequences (Rust has no `Len`
  trait either).
- **`Default`** (Kl's zero values come from `take` and `alloc`), **`Hash`**
  (no maps), **`ToString`** (`format(x)` is it).
- **Ordering of** sequences, tuples and `Option`s of ordered non-integer
  elements: Rust orders them; W orders only what U did, `bool`, and derived
  and implemented types.
- **Library generics** beyond cmp: a `sort<T: Ord>`, a growable `Vec`-like
  type (D12's follow-up).
- **A `Drop` for `os.File`** that closes it: `os.File` already owns memory
  (its `ahead: box []u8`) and has `open`, so W makes it possible; adding it
  is a library change for later, with the guide's chapter 12.
- **`dyn Trait`** (§25.9), blanket and per-instance `impl`s (§25.7),
  generic traits, associated types and constants, `where`, Rust's
  `<T as Trait>::f`, `unsafe trait`; following each handler's instances
  exactly instead of WD16's worst case.

### 25.13 Modules, the language server, `klc doc`, `klc fmt`, DWARF, the editors (Q7)

**Modules.** `pub trait` is seen by other modules as `m.Shape` (or bare
after `use m.{Shape}`); a private trait can't be a bound of a `pub`
function or a supertrait of a `pub` trait (the existing
`private_in_public`). modules.rs's walker rewrites qualified trait names in
bounds, supertraits, `impl` headers and `Trait.m` calls. An `impl` is
public as its trait and type are; it has no `pub`. Instances are made once
per program whatever module asks (U). The "klc's built-in libraries are:"
note (driver.rs `LIBRARY_NAMES`) gains `cmp`, never `prelude`.

**The language server** (src/lsp*.rs, src/ide.rs):

- Hover: on a trait, its declaration (with supertraits, required and
  provided methods) and doc comment; on a trait method's call, the
  method's signature, "method of trait `Shape`", and, where the type is
  known, "implemented by `impl Shape for Square`" (or "built in", "derived",
  "provided"); on `==`, `<` and `print` of a type with a user `impl`, that
  `impl`'s method; on a type parameter, its bounds (U's); on `drop`, which
  one (§25.6); on `#[derive(...)]`'s names, what each generates or asserts.
- Go to definition: from a call on a known type to the `impl`'s method (or
  the provided body), on a bounded `T` to the trait's declaration; from
  `==`/`<`/`print` of a type with a user `impl` to it; from a bound or
  `impl` header to the trait. **Go to implementation** (LSP's
  `textDocument/implementation`, new): from a trait or one of its methods
  to every `impl` (and the derived types for `PartialOrd`/`Ord`).
- References: of a trait (bounds, `impl` headers, supertraits, qualified
  calls); of a trait method (the trait's declaration, every `impl`'s
  method, every concrete call that resolves to it, and every call in
  generic code, which is a reference of the *trait's* method, since
  instances aren't shown, D28); of a user `eq`, also the `==` sites on its
  type (and likewise `<` for `partial_cmp`/`lt`, `print` for `fmt`) in
  non-generic code.
- Completion: after `x.` on a concrete type, inherent methods, fields, and
  the methods of the traits it implements that the file sees (after the
  others); on a bounded `T`, its bounds' methods (U offered nothing); after
  `T.`/`Shape.`, the associated functions and methods; trait names after
  `T:`, `+`, `impl ` and in `#[derive(` (the derivable ones); inside an
  `impl Trait for X {`, the missing methods' signatures. After `use `,
  `prelude` is never offered (it can't be used); `cmp` is.
- Rename: a trait (everywhere it is named); a trait method, across the
  trait, every `impl` and every call, refused when the new name would clash
  in any implementing type (an inherent or built-in method, a field, a
  variant, another seen trait's method) or is one of the prelude's (the
  prelude's methods can't be renamed). Renaming anything to a prelude name
  (`drop`, `Formatter`) where the file uses the prelude's is refused: the
  new item would hide it and capture those uses.
- Signature help on trait method calls, with the receiver as R shows it.
- Quick fixes (all from the checker's `Diag::fix`): implement the missing
  methods (signatures from the trait, bodies `panic("not implemented")`);
  add a bound (U's, now any seen trait with the method); add
  `#[derive(PartialOrd)]` (or `PartialOrd, Ord`) to a type compared with
  `<`; add `use m;` for an unseen trait; `x.drop()` to `drop(x)`; insert
  `drop(x);` for D23's warning; remove `pub` in a trait `impl`; the
  qualified forms for an ambiguous method.
- Document symbols: traits with their methods; each `impl Trait for X`
  with its methods (named `impl Shape for Square`). Workspace symbols
  (U18): the program's traits too; klc's libraries and the prelude stay
  out, as U18 decided for libraries. No instance anywhere (U's D28).

**`klc doc`**: a page per trait (signature with supertraits, required and
provided methods with their docs, "Implementations": the `impl`s and
derives in the program and its modules, each linked); on each type's page,
"Trait implementations" (its `impl`s and derives, linked) and "Automatic"
(the prelude traits it has without one, from `satisfies`, so it can't
drift). The built-ins page's group "Bounds" (U) becomes "The prelude": the
nine traits (their source, from lib/prelude.kl), `Formatter` and `drop`,
with U's words on what has each and its unit test (`bound_docs_examples`)
checking every example type against `satisfies`. cmp gets a library page
only when the program uses it by name, like the other libraries.

**`klc fmt`**: the forms of §25.2; fmt_tests.rs round-trips each.

**DWARF and lldb**: §25.11's names; kl_lldb.py needs nothing (no new
layouts; `Formatter` is opaque). tests/debug/traits checks `b
Shape<Square>.area`, `b Shape<geo.Point>.area` (a module's type), a
breakpoint in a provided body hit by two instances, `bt` through a trait
call, and `frame variable` in a `fmt`.

**Editors**: Vim and VS Code colour `trait` (before a name) as a keyword,
`for` in an `impl` header, `derive` in an attribute, the prelude's trait
names and `Formatter` as types, a trait's name after `trait` as a type's;
the guide's HTML highlighter and klc doc's (markdown.rs) likewise. The
extension goes to 0.7.0, its README's changelog says what traits bring; it
registers the implementation provider.

### 25.14 What changes, file by file

| File | Change |
|---|---|
| lib/prelude.kl, lib/cmp.kl (new) | §25.3; driver.rs's library table (`cmp` user-visible, the prelude not); both loaded with every program, last, under `$prelude`/`$cmp` |
| src/ast.rs | `Item::Trait(TraitDecl { name, public, supers, methods: Vec<FnDecl>, doc })`; `MethodDecl::trait_` (the trait written in `impl TRAIT for`); `EnumDecl::attrs`; `FnDecl::provided` (a trait method's body or `;`) |
| src/lexer.rs | nothing (`for`, `#[`, `+`, `:` exist) |
| src/parser.rs | `trait` (contextual before a name and `{`, `:` or `<`), its methods with or without bodies; `impl [<...>] TRAIT for TYPE` (no `Self` substitution for built-in or generic heads); `#[derive(...)]` on structs and enums; trait names in bounds (`m.Shape`); the refusals of §25.2 with their notes |
| src/attrs.rs | `derive` (known names, duplicates, on what) |
| src/fmt.rs, src/fmt_tests.rs | the new forms; round trips |
| src/modules.rs | the prelude and cmp loaded with every program under internal identities; `use cmp;` with a program's own `cmp.kl` taking the program's (no ambiguity for libraries added from W on); `own_library` for `klc test lib/cmp.kl`; no `module_clashes`/`reserved_module` checks on the prelude's own `use`; `reserved_module`'s list of bound names from the trait table; the walker over trait headers, bounds, `impl` headers, `Trait.m`; `impl#N::m` keys |
| src/driver.rs | the two files in the library table; `LIBRARY_NAMES` gains `cmp` |
| src/types.rs | `TraitId` (a table of its own, the prelude's first), `Bounds` over `TraitId`s; `TraitDef`, `ImplDef`, `Head` (`head_of`); `Type::Formatter`; `owns` with the `Drop` arm (§25.6); `reaches` with view targets (§25.10); `compares_raw`, `compares_f64` stopping at user `impl`s; `type_name` of `Trait<Type>.m`; `Defs` carrying the impl table; lazy types interned for the prelude |
| src/names.rs | traits and `impl`s collected (§25.11), the orphan rule, heads, overlap, built-in method names, signatures against the trait's, supertraits; `Globals::traits`, `Globals::impls`; trait names in bounds (unknown trait with "did you mean", never `Drop`); prelude names at the lowest priority (§25.3): `Drop`, `Formatter`, `drop`, `cmp` hidden by a module's own items, imports, locals, devices and modules; `Self` of a trait and of built-in heads resolved; derives recorded |
| src/check.rs | method lookup (§25.8) with the ambiguity and unseen-trait errors and fixes; `Trait.m`, `T.f`, `i64.f`, trait function values; `H::TraitCall`/`TraitRef` in generic code; built-in methods to operations (§25.11's table); `drop` (`H::Drop`, its errors and warning) and its resolution as a name; `x.drop()` refused; `<` on derived types and bools; `==`/`<` of a C-like enum with a user `impl` as `H::Equal`/`H::Order`; `Formatter`'s `write`/`write_debug` (`H::Print` to a formatter); `contexts` following implementations, with `drop` per instance (§25.11); provided bodies as templates over `Self`; the "has no method" lists (§25.8) |
| src/check/ops.rs | the stop at user `impl`s in every walk (§25.3), `Why::ImplBound`, `orderable` for derived and implemented types and `bool`, a predicate per user trait (`implements`), `runs_user(op, type, program)` (§25.10), `has_user_eq` |
| src/check/generic.rs | `satisfies` over `TraitId`s; `require` naming any trait (and its fix); `resolve_method` (shared by the checker and mono.rs); inference of `Self` in `Shape.unit()`; the expansion edges of trait calls (§25.11) |
| src/check/option.rs, range_values.rs, float.rs (and check.rs's atomic path) | their built-in methods fall through to trait lookup instead of ending with "has no method"; their lists checked against prelude methods (§25.7); `Why::ImplBound` where they report a predicate's reason |
| src/check/tuples.rs | tuples' `==`, `clone` and printing reach their elements' user `impl`s (through the shared helpers) |
| src/check/assert.rs | nothing but through the predicates (`assert_eq`'s `Debug`) |
| src/check/coverage.rs | nothing: patterns never call `eq` (§25.4) |
| src/hir.rs | `H::TraitCall`, `H::TraitRef`, `H::Drop`; `PrintTo::Formatter`; `Program::traits`, `Program::impls`, `Program::user_impl`; `Func::of_impl`; `sources_of`'s two cases |
| src/own.rs, src/borrow.rs, src/loans.rs | `H::Drop` a move; `H::TraitCall` a call; operations with `runs_user` as calls for the global-owner rule, every value held and `append`'s target writable (§25.10); sources through `sources_of`; D23's warning with `drop`'s help and fix |
| src/mono.rs | `normalize` resolving trait calls and references, and asking `user_impl` before making scalars of `H::Equal`/`H::Order`; the reachability walk adding the `impl` functions operations call (§25.11); `instance_symbol` from fields for `impl#` keys; the recheck's checks |
| src/lower.rs, src/lower/print.rs | equality, clone, printing asking `user_impl` per type; `has_user_eq` turning off `memcmp_size` and the same-memory shortcut; the comparison helper (`kl.cmp.N`) for derived orders and built-in `partial_cmp`/`cmp`; the drop helper (`kl.drop.N`, with the zero test before a user `Drop`); `*Formatter` as the sink pointer; generated functions for built-in methods used as values; `func_symbol` from `Func::sym` for `impl#` keys; new runtime declarations on first use only |
| src/gen_board.rs | its key-splitting sites never meet an `impl#` key (board code has no `impl`s; asserted) |
| runtime/klrt.c | a panic inside a `fmt` printing a panic (`kl_panic_begin` re-entered, §25.5) |
| src/debuginfo.rs | the names of §25.11; `Formatter`'s type |
| src/cabi.rs | a `Formatter` and a trait method never cross to C (as U10's instances) |
| src/ide.rs, src/lsp.rs, src/lsp_sig.rs, src/lsp_rename.rs, src/lsp_fix.rs | §25.13; `textDocument/implementation`; `probe_context` and `use ` completion without `prelude`; completion after `T:` from the seen traits, not `Bound::ALL` |
| src/doc.rs, src/doc_html.rs, src/doc_builtins.rs | trait pages, "Trait implementations", "Automatic", "The prelude" |
| src/markdown.rs, tools/build-guide-html.py | highlighting |
| editors/vim, editors/vscode (syntaxes, package.json 0.7.0, README, the implementation provider) | §25.13 |
| tests/fail (expected outputs) | each change invariant 1 lists (D23's help line), diffed in each step |
| docs | the guide's new chapter 11 "Traits" (chapters 11–20 renumbered 12–21 as the last commit, as U did); in today's numbering, chapters 5 (printing a struct with `Display`; ordering with `derive`; `bool` ordered), 6 (`drop`, the zero value), 8 (trait methods, the call order of §25.8), 10 (bounds are traits; the drop warning's `drop` help), 11 (traits across modules, the orphan rule; lib/cmp; a program's own `cmp.kl`), 14 (no trait method crosses to C), 17 (`Display` in handlers; an `impl` elsewhere refusing handler code), 19 (the reference: grammar, the prelude, the errors, Known limitations) and 20 (go to implementation, lldb's names); README "Traits (W)"; this section's status; OPEN_ITEMS |

### 25.15 Tests

Each run test on x86-64 (-O0, -O2, `-g`, checked), built for
klausscpu-linux (normal and checked) and on bare metal on klausscc where
its targets allow; each fail test with its full messages.

- tests/run: traits_basic (§25.1's program; a trait with required and
  provided methods, associated functions, `T.f()`, `Self.f()`, `i64.f()`,
  `Trait.m(&x)`, `Shape.unit()` from the expected type, function values of
  trait methods, supertraits, a user trait on built-in types (`i64`,
  `String`, `[dyn]T`, `Option<T>`, `*raw T`) with `Self` resolved, generic
  `impl`s with bounds, trait methods on bounded `T` through views and
  boxes, the three receivers, `impl`s on `box Node` and `Node` both, a
  literal receiver), traits_prelude (user `PartialEq`, `Clone`, `Debug`,
  `Display` on user types, used directly and inside automatic ones: `==`
  of a struct, a tuple and an array holding a user-`eq` field, `xs[..] ==
  xs[..]` calling a counting `eq`, a raw-slice struct with its own `eq`
  inside another struct outside `unsafe`, `print` of `Some(x)`,
  `assert_eq`, `unwrap`'s error, `format`, `append`, a panic's values;
  `Formatter.write`/`write_debug`; `impl Eq` after a user `eq`, and a type
  holding it `Eq`; `!=` through `ne`; a box tree compared by content; a
  C-like enum with a user `PartialEq` and `PartialOrd`; `clone` of a
  `Copy` instance of a type with a generic user `Clone`), traits_derive
  (`PartialOrd`/`Ord` on structs, tagged and C-like enums with explicit
  and negative discriminants, generic structs (`Wrap<T>` with an `f64`
  instance not `Ord`), `Idx<T>`, f64 fields with NaN (`{1, NaN} < {2, 0}`),
  `bool` fields, `partial_cmp`, `cmp`, `max`/`min`/`clamp`, a struct with
  `min`/`max` fields deriving `Ord` and calling `Ord.max`,
  `cmp.max`/`cmp.min` on owners, `Ordering`'s methods and order, a derived
  type holding a user-ordered field, built-in `partial_cmp`/`cmp` on
  integers, f64, String and byte arrays), traits_drop (every kind of owner
  dropped deep, a user `Drop` and its order, `take` inside a `Drop`, a
  `Drop` on a type holding only a raw pointer (move-only; `unsafe` free),
  a generic `Guard<T>` with a `Drop` at `i64`, a `Drop` not run on zero
  values (`take` and `pop`, a counting `Drop`), `defer drop(x)`, `drop` in
  generic code (a `Stack<T>.clear`, the drop warning gone), `cmp.max` of
  Strings; all clean under `--leak-check`), traits_views (trait methods
  returning views of `self`, held as loans; `find<T: Named>` accepted with
  one source), traits_modules/ (a trait in one module, `impl`s in the
  trait's and the types' modules, used from a third; `use m.{Shape}`;
  `drop` hidden by a module's own), traits_shadow/ (U programs keep
  working: the review's t/dropimp (`use store.{drop}` calls the module's),
  t/modcmp (a program's own `cmp.kl`), a `device cmp`, items named `Drop`,
  `Formatter`, `Ordering` and `drop` (a local, a parameter, a global of
  function type), each with U's output), traits_every (an `every` handler
  calling generic code over a trait whose implementation doesn't allocate;
  `a.max(b)` and `cmp.max` on integers in a handler), traits_names (symbols
  and printed names across modules, `Shape<geo.Point>`), traits_many (the
  cost, below), and the review's t/wd15.kl (U's output, unchanged). tests/hw/traits_irq
  (bare metal).
- tests/fail: traits_syntax (every refusal of §25.2 with its note,
  `trait From<T> {`), traits_decl (unknown trait and "did you mean" without
  `Drop`, a missing method with the fix's text, an extra method, each kind
  of signature mismatch, the orphan rule in each row of §25.7's table,
  overlap, each refused head, a blanket `impl`, a user trait with `max`
  for `f64` and with `load` for `i64` (built-in method names), `impl
  Copy`, `Clone` on a `Copy` type, `impl Eq` without a user `PartialEq`,
  `Drop` on a union, a bound on `Drop`, a `Display` `impl` with a non-printing
  bound, derives of `Display`/`Drop`/a user trait, `Ord` without
  `PartialOrd`, `Ord` with an f64 field, `#[derive(Copy)]` with a String
  field, a derive on a union, a derive beside an `impl`, a written method
  named like a field or variant, `pub` in a trait `impl`, an `impl Display`
  in a file whose own `Formatter` hides the prelude's), traits_calls (a
  method outside the bounds with the fix, an ambiguous method with both
  fixes, an unseen trait with `use`'s fix, `x.drop()`, `Drop.drop(&x)`,
  `drop` as a value, `<` on an underived struct with the derive fix,
  `Shape.unit()` with nothing to infer `Self` from, a bound unmet by an
  `impl`'s bounds at a call with `Why::ImplBound`), traits_views (the
  one-input rule through view targets and in a trait; an `impl` returning a
  view the trait's sources don't allow; B1's repros through a trait call: a
  view a trait method returns is a loan), traits_globals (with a user
  `Display`, `PartialEq` or `Clone` in the program: a view of a global
  owner across `==`, `print`, `clone` of a user-implementing type and of a
  `T`; the review's `format(p, G)`, `append(&G, p)` and `let v =
  &G.xs[0]; print(p); *v`; each with a `// no-error` twin without the user
  `impl`), traits_handlers (a `Display` that formats, printed from
  `every`; a trait call on a `T` in a handler with an allocating `impl` in
  the program; `cmp.max` of Strings in a handler), traits_drop (`drop` of a
  view, of a raw pointer, of a moved and a partly moved value, use after
  `drop`, a copy of a `Drop` type; the warning on an `i64`),
  traits_formatter (a `Formatter` stored, made, compared, printed, as a
  type argument), traits_recursion (an `impl` whose method grows its type
  through a trait call with a known head; the review's provided-body cycle
  through a bare parameter, reported by D11's error rather than the
  backstop), traits_messages (U's messages kept: the review's t/eqm.kl,
  the "built-in types have none" note, an option method's list).
- tests/lsp/traits: hover (trait, method call with its `impl`, `==` with a
  user `eq`, `drop`, a derive), definition (call to `impl`, bounded call to
  trait, `==` to `eq`), implementation, references of a trait method across
  `impl`s and generic calls, completion (methods on a bounded `T` and on a
  concrete type, trait names after `:`, `impl `, `derive(`, missing methods
  in an `impl`, no `prelude` after `use `), rename of a trait method and
  its refusals (a clash, a prelude name, renaming a function to `drop`),
  signature help, the quick fixes of §25.13, document symbols.
- tests/debug/traits (lldb): §25.13.
- src/fmt_tests.rs: every form of §25.2 (and `cargo test`'s check that every
  .kl file, lib/prelude.kl and lib/cmp.kl included, and every guide fence
  is formatted).
- klc doc: a trait's page with its implementations, a type's "Trait
  implementations" and "Automatic", the prelude group; a doc example using
  a trait under `klc test --doc`; `klc test lib/cmp.kl` (one copy).
- Unit tests: each predicate against its operation on types with and
  without user implementations, nested (U's 26 types, plus one with an
  `impl` of each prelude trait, the same inside a struct, an array and a
  tuple, and one derived); the impl table (heads, overlap, the orphan
  rule); the built-in method lists against the prelude's methods; `reaches`
  with view targets, leaves and the every-type case; `owns` with `Drop`;
  `type_name` of `Trait<Type>.m` in both forms; `resolve_method` against
  the checker's resolution of the same calls; the expansion edges of trait
  calls.
- The prelude: a unit test that lib/prelude.kl and lib/cmp.kl check with no
  diagnostic, and that a program using neither loads both and lowers
  nothing of them (its IR equal to the IR built with the prelude's loading
  turned off).
- tests/ir.sums: every recorded hash unchanged; the new programs added.
- tests/board-native.sh: traits_basic, traits_derive, traits_many in the
  board's kit (counts derived).

### 25.16 The steps, and the cost on the board (Q8)

Each step builds and passes `cargo test` (debug and release, with the debug
recheck) and editors/vscode-test, and checks tests/ir.sums unchanged for
every recorded program and the tests/fail outputs changed only as
invariant 1 allows.

- **W1, declarations and the prelude**: ast, parser, attrs, fmt (every form
  of §25.2, the refusals); types.rs (`TraitId` and its table, `Bounds` over
  them, `TraitDef`, `ImplDef`, `Head`, `Type::Formatter`); names.rs
  (traits, `impl`s, coherence, signatures, derives, the prelude names'
  priority, `drop`'s resolution); modules.rs (internal identities,
  `own_library`, a program's own `cmp.kl`); lib/prelude.kl and lib/cmp.kl
  loaded with every program, U's eight bounds now its traits, and every
  consumer of `Bound::ALL` (lsp.rs, lsp_rename.rs, modules.rs,
  generics_tests.rs) moved to the trait table. Uses of a trait's method or
  a user implementation in a body give "trait code is checked from W2 on".
  Tests: traits_syntax, traits_decl, traits_shadow (it must pass here: no
  U program changed), fmt.
- **W2a, traits and calls**: method lookup (§25.8, the built-in paths'
  fall-through), trait calls in concrete and generic code, `Trait.m`,
  `T.f`, `i64.f`, provided bodies, `sources_of` and view targets, the
  expansion edges. Tests: traits_calls, traits_views, traits_recursion,
  traits_messages.
- **W2b, the prelude's implementations**: the predicates' stop in every
  walk, `Why::ImplBound`, derives and `bool`, C-like enums, operations that
  run user code as calls (§25.10), the handler rules. Tests:
  traits_globals, traits_handlers.
- **W2c, `drop`, `Drop`, `Formatter`**: `H::Drop`, `owns`'s `Drop` arm,
  the zero value, `drop` per instance in handlers, `Formatter` and its
  methods. Tests: traits_drop, traits_formatter. Programs using traits
  check, and are refused with "trait code is compiled from W3 on".
- **W3a, monomorphization of trait calls**: `normalize`, `resolve_method`
  shared, `impl#` keys and `Trait<Type>.m` symbols, DWARF, the recheck's
  checks; traits_basic, traits_views, traits_modules, traits_names on every
  target; tests/debug/traits.
- **W3b, helpers calling `impl`s**: equality, clone, printing, the
  comparison helper (derived orders, built-in `partial_cmp`/`cmp`), the
  shortcuts off, the reachability of `impl` functions; traits_prelude,
  traits_derive, traits_every, tests/hw/traits_irq.
- **W3c, the drop helper and the formatter sink**: `kl.drop.N` with the
  zero test, `PrintTo::Formatter`, klrt.c's nested panic; traits_drop's run
  test. tests/ir.sums: only additions from here on.
- **W4, tools and the cost**: ide.rs, the language server (with
  `textDocument/implementation`), klc doc; tests/lsp/traits, the doc tests;
  the cost measurement.
- **W5, editors**: the grammars, the highlighters, VS Code 0.7.0.
- **W6, docs and kits**: the guide's chapters, then the new chapter 11
  "Traits" and the renumbering as the last commit (after merging `generics`
  or main if they moved); README, this section's status, OPEN_ITEMS (W's
  row, §2's list of what is left); board-native.sh; the five board kits
  from a clean tree.

Then the independent review of the built milestone and its fixes (W7 on).

**The cost.** Static dispatch costs what U's instances cost: a trait
method call is a direct call of one function, as an inherent method's is;
a provided body is one instance per type that uses it; a derived order is
one helper per type compared. Nothing is paid by a program that doesn't
use traits: no vtables, no tables at run time, no code from the prelude
(§25.3). klc pays to parse and check lib/prelude.kl and lib/cmp.kl (about
120 lines) on every build, a fixed cost measured on the PC (`klc build
hello.kl`, best of three, before and after W1; on the board, where klc's
run of `hello` is about 13 s, mostly LLVM, it is read off board-native's
run); the impl table is a hash map, so a call's resolution is constant
time. Measured in W4 as U5 did: tests/run/traits_many.kl (one trait, 30
types implementing it, a generic function over it at each, a derived order
on each) against the same program written out by hand (30 functions,
comparisons by hand): the IR's size, `klc build` time and peak memory on
the PC at -O0 and -O2, and `.text` on x86-64 and klausscpu-linux, recorded
in the status.

### 25.17 Invariants for a reviewer to attack

1. **U unchanged.** A program written for U or earlier (one that compiles
   under U) is accepted by W with the same behaviour and byte-identical IR
   (tests/ir.sums), with the prelude loaded, and gets the same errors and
   warnings, except exactly these observable differences, each chosen:
   - D23's drop warning and U's `free` of a `box T` warning gain the help
     line "`drop(x)` frees it and everything it owns" (and its quick fix);
   - tool output: klc doc's built-ins page shows "The prelude" where it
     showed "Bounds" (and `Formatter`, `drop`); the language server offers
     the prelude's methods in completion after a value's own (they can be
     called), hovers on the new names, and `cmp` after `use `; a debug klc
     runs the (empty) instance recheck for every program.

   For programs U refused, more changes, as any new feature does: some are
   now accepted (one calling an undefined `drop`, naming `Formatter`, using
   `use cmp;` without a `cmp.kl`, `<` on bools), and their errors may gain
   suggestions (a "did you mean" naming `drop`, `Formatter` or `cmp`; "klc's
   built-in libraries are:" listing `cmp`). The prelude's methods are left out of "has no method"
   suggestions and lists for types without a user implementation (§25.8),
   so those errors keep U's text. W1 and each later step diff every
   tests/fail output against this list.
2. **One answer per (type, trait).** Which types have a prelude trait is
   decided by check/ops.rs's predicates, every walk of which stops at a
   struct or enum with a user implementation and asks it; a user trait by
   the impl table; there is no second table, and the operation and
   `satisfies` ask the same function.
3. **Coherence.** At most one implementation (written, derived, built-in or
   automatic) applies to each (trait, type); every written one is in the
   trait's module or the head's; the lookup is (trait, head); no user trait
   method on a built-in head has a built-in method's name.
4. **One signature for view sources.** For every call of a trait method
   (concrete, generic, qualified, through a value), for every `impl`'s body
   and provided body, and in the recheck, the view sources are the trait's
   declaration's (`sources_of`); a view a trait call returns is a loan of
   exactly those arguments.
5. **View targets.** A type parameter or `Self` reaches itself and the
   view targets of its bounds' view-returning methods (and what they hold),
   and every type only when such a target is another type parameter; no
   safe body makes a view of a `T`'s insides except through such a method.
   U's parameters (prelude bounds only) are leaves.
6. **User code inside operators.** Every operation of §25.10's list that
   may run a user implementation (at a part it visits; in generic code, on
   a type holding a parameter when the program has a user implementation
   of the trait) is a call for the global-owner rule, with every value it
   evaluates held and `append`'s target writable, and for the handler
   rules; an operation that can't is checked as in U.
7. **Resolved before lowering.** No `H::TraitCall`, `H::TraitRef` or `Self`
   reaches lower.rs; each trait call of an instance resolves to exactly one
   implementation; every `impl` function a lowering helper calls is reached
   and lowered (one walk, U's D26).
8. **Lowering decides on one type.** Whether a helper calls a user
   implementation, or skips a shortcut, depends only on the type it is
   handling (`Program::user_impl`, `has_user_eq`), never on how two types
   relate (U's D22 rule).
9. **Deep drop is exact.** `drop(x)` moves `x` and frees exactly what it
   owns, each owner once, never through a view or a raw pointer, after the
   user `Drop` (if any) of each non-zero value that has one; a type with a
   `Drop` at any part is never `Copy`, so a `Drop` never runs twice for one
   value; nothing is dropped without a call of `drop`.
10. **Names.** `Trait<Type>.m` symbols and debug names are unique, made by
    `type_name` from an `impl`'s fields, never from parsing a key, and
    can't meet another function's.
11. **Calls mean what they meant.** Inherent methods (built-in ones
    included) and fields come before trait methods, and every prelude name
    is hidden by a program's own, so no name or call written before W
    resolves differently; a trait's methods are found only where the trait
    is seen.
12. **Monomorphization ends** for every program the expansive-cycle test
    accepts, trait calls (on known heads and on bare parameters) included.
13. **Templates only.** The language server and klc doc show traits,
    `impl`s and provided bodies as written, never instances (U's D28).
14. **The prelude can't clash.** No program's module, device, item, import
    or local conflicts with lib/prelude.kl or lib/cmp.kl; the prelude's
    modules are reached by identity, and `klc test lib/cmp.kl` has one copy.

### 25.18 Decisions (decided by Claude, approved by Graham on 2026-11-25)

Those changed after the review follow the coordinator's rulings, also
recorded as decided by Claude, approved by Graham on 2026-11-25; §25.19 has each
finding.

- **WD1. Static dispatch only; no `dyn Trait` in W.** Trait objects in Kl
  are views (so not storable, which defeats them) or owners needing size,
  alignment and drop in a vtable, plus object safety and indirect calls
  under `--checked`: a milestone of their own. Generic code covers code
  over several types; an enum covers values of several types, checked for
  exhaustiveness (§25.9). §23.13 said the same.
- **WD2. The prelude is Kl source (lib/prelude.kl), loaded with every
  program, last, under internal identities (`$prelude`, `$cmp`) no file can
  name, with no clash checks on its own `use`.** The brief's "ordinary
  traits of a prelude": they are declared, documented and checked as any
  trait, provided bodies included, and hover and go to definition reach
  real source. Its built-in implementations are U's predicates (D20). It
  costs no IR because nothing in it is lowered unless used, and its one
  concrete tagged type is lazy (§25.3). Internal identities (revised, M1)
  because a program's own `prelude.kl`, `cmp.kl` or `device cmp` was legal
  in U.
- **WD3. `Ordering` is `cmp.Ordering`, in lib/cmp.kl, named after `use
  cmp;`** (Rust's `std::cmp::Ordering`, which Rust's prelude doesn't have
  either). The first version's reason (a clash with `use
  atomic.{Ordering}`) is gone now that prelude names are shadowable, so a
  bare `Ordering` is possible; kept in cmp because it is Rust's place for
  it, a program using atomics keeps the bare name for `atomic.Ordering`
  without hiding anything, and `a.cmp(&b)` needs no `use` either way. A
  program's own `cmp.kl` takes the name `cmp` (no ambiguity error); it then
  can't name `cmp.Ordering`, only use it.
- **WD4. `Formatter` is a built-in opaque type, a prelude name (hidden by a
  program's own); `fmt(self, f: *Formatter)` returns nothing;
  `f.write(...)` and `f.write_debug(...)`.** Rust's `fmt::Formatter` would
  be `fmt.Formatter`, but lib/fmt.kl has plain functions, which loading it
  for every program would lower (every IR changed); the sink is the
  runtime's, which no Kl source can declare safely (a struct users could
  build with a bad pointer). A sink can't fail, so there is no
  `fmt::Result`. Shadowable (revised, M1): U allowed an item named
  `Formatter`.
- **WD5. Automatic traits stay automatic; users may replace `Clone`,
  `PartialEq`, `Debug` and `Display`, and the replacement is used inside
  other types' automatic operations.** Kl has compared and printed every
  struct since 2026-11-21; a replacement is what Rust's manual `impl` is,
  and without it a tree of boxes (compared by address) or a type holding a
  raw slice couldn't have `==`. `Copy` stays structural and can't be
  implemented; `Eq` is the user's promise only after a user `PartialEq`;
  derives of automatic traits are checked assertions. Revised: the stop at
  a user `impl` is in every predicate walk (m1); `clone` of a `Copy`
  instance is a copy (m11); `Debug`/`Display` `impl`s take only printing
  bounds, so printing stays total (m12).
- **WD6. Ordering is opt-in, by `#[derive(PartialOrd, Ord)]` (Rust's
  spelling) or an `impl`; derived orders are lexicographic by fields (the
  first non-`Equal` pair decides), by discriminant for enums; derived
  bounds are structural**, checked at the declaration for concrete fields
  and per instance for fields holding parameters (m13). Rust's order and
  spelling; structural because Kl's automatic traits already are, so
  `Idx<T>` is ordered for every `T`.
- **WD7. Deep drop: a built-in `drop(x)` for every type, and a `Drop` trait
  that `drop` runs; never automatic; `free` stays shallow.** The
  alternatives: Rust's scope-end drop would free what every existing
  program already frees, reversing milestone D's "no automatic free";
  `Drop` without `drop(x)` couldn't dispose of a String in generic code.
  Revised (M2, M3, m17): `drop` resolves like any name, so locals, items
  and imports hide it; a `Drop` makes its type move-only (Rust's rule, and
  the opt-out of `Copy` for handles), allowed on any struct or enum but a
  union; a `Drop` never runs on an all-zero value, the state `take` and
  `alloc` leave, so it can't run twice for one resource, at the cost of a
  leak for a live value whose bytes are all zero (Kl's accepted failure).
  Approved for W; Graham (2026-11-25, OPEN_ITEMS §1d, §2) wants automatic
  drop at scope end (RAII) planned as a later milestone, which will revisit
  "never automatic".
- **WD8. Coherence: Rust's orphan rule with modules for crates; one `impl`
  per (trait, head), covering all of the head; no blanket and no
  per-instance `impl`s; no views, `()`, `!` or function types as heads.**
  Combining modules can never conflict, overlap is a table lookup, and the
  rule is U's D13 for inherent `impl`s. Revised: method lookup goes from
  the outer type in (a `box _` `impl` before its target's), a `*raw _`
  `impl` needs no `unsafe` (m15); `Self` of a built-in head is resolved
  (m16); a user trait for a built-in head can't have a built-in method's
  name (m4, the coordinator's ruling: refuse rather than shadow).
- **WD9. No generic traits, associated types or associated constants in
  W; trait methods may be generic.** Their users (operators, `From`/`Into`,
  `Iterator`, numeric constants) aren't in W, and each adds a trait solver.
  Kl has no associated constants on types either.
- **WD10. `where` stays refused** (U's D3): every W bound is on a
  parameter.
- **WD11. A call looks for inherent methods (built-in ones included), then
  fields, then the methods of traits the file sees; two traits giving one
  name is an error with qualified fixes; a method a user `impl` writes
  can't share a field's or variant's name, while fields hide provided,
  derived and built-in trait methods.** Rust's order and ambiguity error;
  fields before trait methods so that the prelude's new methods never
  change an existing call. Revised: built-in methods are inherent (m4); R's
  field rule only for written methods (m14).
- **WD12. A trait's methods are found only where the trait is seen**:
  Rust's rule, so that a module added elsewhere never changes a call.
- **WD13. An `impl`'s method has exactly the trait's signature.** Simpler
  to check and explain; can be relaxed later without breaking a program.
- **WD14. View sources come from the trait's signature; a parameter or
  `Self` reaches the view targets of its traits' view-returning methods.**
  U's B1 showed what two signatures cause. Revised (m7): the first version
  made such a parameter reach every type, which refused lookups D18 was
  written to allow; reaching the targets is what soundness needs, since
  every `impl` is checked against the trait's sources.
- **WD15. An operation that may run user code is a call for the
  global-owner rule, every value it evaluates held across it and
  `append`'s target writable; in generic code only when the program has a
  user implementation of the operation's trait.** Without it a user `eq`
  or `fmt` could free memory a caller views. Revised (M4, M5, the
  coordinator's rulings): all the operation's values, not only the one
  with the `impl` (`format` evaluates every value before printing), and the
  generic case conditional on the program, so no U program is refused; the
  cost is non-locality (an `impl` added in one module can refuse generic
  code elsewhere), documented and named in the error.
- **WD16. The handler rules count an operation or trait call on a type
  parameter as calling every user implementation of its trait in the
  program** (U's worst case for `clone`, NIT 5, extended), except `drop`,
  decided per instance along the handler's calls (m10), so integers' `max`
  stays usable in handlers. Following every instance exactly is left until
  a program needs it.
- **WD17. `impl` methods and provided bodies' instances are named
  `Trait<Type>.m`** (`"kl::Shape<Square>.area"`): unique by coherence,
  readable, in U's symbol form, and lldb takes them. Revised (m8): keyed by
  an opaque `impl#N`, the name made from fields, never parsed; the symbol's
  module is the `impl`'s.
- **WD18. No `unsafe fn` in traits and no `unsafe trait` in W**.
- **WD19. No static `str` as a type argument in W** (§23.13 offered it): it
  is about U's storable rule, not traits.
- **WD20. W orders only what U ordered, plus `bool` (NIT 11), derived and
  implemented types**: sequences, tuples and `Option`s of other ordered
  types are left (§25.12).
- **WD21. The guide gets a chapter of its own** (11, "Traits", after
  Generics), the later chapters renumbered in the last docs commit, as U
  did (D17).
- **WD22. `trait` is a contextual word** (before a name and `{`, `:` or
  `<`), as `impl` is. Revised (M1): W reserves no new name; `Drop`,
  `Formatter`, `drop` and `cmp` are prelude names a program's own hide.
  U's eight stay reserved (D24).
- **WD23. Derive's assertions and generated traits share one attribute**,
  Rust's `#[derive(...)]`; `Display`, `Drop` and user traits can't be
  derived.
- **WD24. Libraries added from W on yield to a program's own module of
  the same name** (`use cmp;` with a `cmp.kl` beside the file means the
  file, without the ambiguity error older libraries give): no program
  written before W can be broken by a library it never used. The older
  libraries keep their rule (Q2 recorded `atomic`'s; milestone X made
  `atomic` yield too, Graham's reversal of Q2's n6, §26).
- **WD25. Prelude methods stay out of "has no method" suggestions and
  lists for types without a user implementation**, and the built-in-type
  note is reworded only for types that implement a seen trait (m9): U's
  error texts stay, the methods are still callable and offered by
  completion.

Status: designed (W0, 4a317eb), reviewed (0 BLOCKER, 5 MAJOR, 21 MINOR, 13
NIT) and revised (this version; §25.19), on branch `traits`; **built**
(W1 to W6, §25.20), reviewed (2 BLOCKER, 8 MAJOR, 28 MINOR, 25 NIT) and
the review's findings fixed (W7 to W34, §25.20's "The review's fixes").

### 25.19 The design review

An independent Opus review of the first version (4a317eb;
~/.cache/kl-traits-review/design-review.md, test programs in its t/), run
against the source and U's built klc, found 0 BLOCKER, 5 MAJOR, 21 MINOR and
13 NIT. It confirmed, by trying to break them: the prelude's IR neutrality
as described (type definitions named, helpers numbered by first use, the
lazy filter), that constants and patterns never reach a user `eq`, that view
sources through trait methods are sound, that the global-owner rule is the
right shape, and that deep drop is memory-safe given Kl's ownership. Each
finding, and how this version answers it (the coordinator's rulings where
noted, recorded as decisions in §25.18):

- **M1** (the prelude took names U programs may own: a program's `cmp.kl`
  became ambiguous with the library, a `prelude.kl` likewise, a `device
  cmp` clashed with the prelude's `use cmp;`, `Drop` and `Formatter` were
  reserved, `klc test lib/cmp.kl` loaded two copies): ruling: internal
  identities and shadowable prelude names. `$prelude`/`$cmp`, no clash
  checks on the prelude's `use`, a program's own `cmp.kl` wins without
  ambiguity (WD24), every new prelude name hidden by a program's own, U's
  eight still reserved, one copy under `klc test lib/cmp.kl`
  (§25.3, WD2, WD22, invariant 14; tests/run/traits_shadow with t/modcmp).
- **M2** (`drop` hidden only by a module's own function, so `use
  store.{drop}` silently became the built-in): ruling: `drop` resolves like
  any name (locals, items, imports, devices, then the prelude) (§25.6, WD7;
  traits_shadow with t/dropimp).
- **M3** (`Drop` only on types owning memory excluded its own purpose, and
  a generic `Guard<i64>` was `Copy` with a `Drop`): ruling: a `Drop` makes
  its type move-only, through a new arm of `owns`, on any struct or enum
  but a union; §25.12's `os.File` premise corrected (it already owns
  memory). The zero value settled: a `Drop` never runs on an all-zero
  value (§25.6, WD7, invariant 9).
- **M4** (operations as calls covered only the operand with the `impl`;
  `format` evaluates every value first, and `append`'s target is the sink,
  so a user `fmt` could free what was being printed into): ruling: every
  value the operation evaluates is held across the call, `append`'s target
  as writable, over the full list of printing and comparing operations,
  the implicit prints included (§25.10, WD15; traits_globals with the
  review's three shapes).
- **M5** (WD15 refused U programs on purpose, t/wd15.kl): ruling: in
  generic code only when the program has a user implementation of the
  operation's trait; the non-locality documented (§25.10, WD15; t/wd15.kl
  in tests/run with U's output).
- **m1** (the new arm only at the top of `satisfies`; the sub-walks
  `compares_raw`, `compares_f64`, `holds_file`... went on into the type):
  every walk stops at a user `impl`, `Defs` carries the table; nested unit
  tests (§25.3).
- **m2** (the same-memory shortcut skipped a user `eq`): off, with
  `memcmp_size`, through `has_user_eq` (§25.4, §25.11).
- **m3** (C-like enums' `==`/`<` are `H::Binary`, so a user `impl` was
  ignored): honoured: `H::Equal`/`H::Order` for such an enum, mono asks
  `user_impl` before normalizing (§25.4, §25.11; traits_prelude).
- **m4** (built-in method paths ended before trait lookup and shadowed
  user trait methods): ruling: they act as inherent methods and fall
  through to trait lookup; a user trait for such a head with a built-in
  method's name is refused at the `impl` (§25.7, §25.8, WD8, WD11).
- **m5** (built-in `partial_cmp`, `cmp`, `lt`... unspecified): the table
  of §25.11; the comparison helper for every orderable built-in type.
- **m6** (the expansive-cycle claim was wrong for provided bodies reached
  through a bare parameter): ruling: corrected; non-growing edges to the
  provided body's `Self` and every `impl`'s parameters (§25.11;
  traits_recursion).
- **m7** ("open" refused lookups D18 allows): a parameter reaches its
  view-returning methods' targets, every type only through a parameter
  target (§25.10, WD14).
- **m8** (`Trait<Type>::m` keys made of text that `func_symbol` parsed):
  ruling: opaque `impl#N` keys, names from fields through `type_name`;
  gen_board.rs and the module-from-key code audited (§25.11, WD17,
  invariant 10).
- **m9** (invariant 1's list was incomplete): ruling: completed (invariant
  1); prelude methods kept out of U's "has no method" texts (WD25); each
  step diffs tests/fail.
- **m10** (`Ord.max` on integers refused in handlers because its body
  drops a `Self`): ruling: `drop` of a parameter decided per instance along
  the handler's calls (§25.6, §25.11, WD16; traits_every).
- **m11** (a user `Clone` on a generic type with `Copy` instances): `clone`
  of a `Copy` instance is a copy, never the `impl` (§25.3, §25.11).
- **m12** (`Debug`/`Display` not total once `impl`s have bounds):
  printing `impl`s take only printing bounds; `Why::ImplBound` reported
  wherever the other predicates' reasons are (§25.3, §25.5).
- **m13** (derives on generic structs with parameter fields): concrete
  fields checked at the declaration, parameter fields per instance;
  assertion derives through `owns_without_params` (§25.4, WD6).
- **m14** (R's field rule against provided methods made `Bounds { min, max
  }` unorderable): the rule covers written methods only; fields hide the
  others, reachable qualified (§25.8, WD11).
- **m15** (lookup order with `box _` and its target, `*raw _` receivers,
  literal receivers): outer type first; a `*raw _` `impl` needs no
  `unsafe`; a literal receiver is an `i64` (§25.8).
- **m16** (`Self` by token substitution broke for built-in heads):
  resolved for every built-in and generic head; `i64.f()` reaches the seen
  traits (§25.2, §25.8).
- **m17** (a `Drop` ran on zero values): it never does (§25.6).
- **m18** (language server: references through generic code needed
  instances; renaming to `drop` captured calls; `prelude` offered after
  `use`): generic call sites are references of the trait's method; renames
  to a used prelude name refused; `prelude` never offered (§25.13).
- **m19** (the global and handler rules are non-local): documented in the
  guide's chapter and named in the error; M5's fix keeps U programs out of
  it (§25.10, §25.11).
- **m20** (W2 held most of the risk; `Bound::ALL` consumers would fail W1):
  ruling: W2 split into W2a (traits and calls), W2b (the prelude's
  implementations and the operations' rules), W2c (`drop`, `Drop`,
  `Formatter`), W3 likewise; W1 moves every `Bound::ALL` consumer and does
  M1's `own_library` case (§25.16).
- **m21** (§25.14 missed files): added: check/option.rs, range_values.rs,
  float.rs, the atomic path, tuples.rs, coverage.rs (nothing), modules.rs's
  checks, driver.rs `LIBRARY_NAMES`, gen_board.rs, `probe_context`,
  runtime/klrt.c, the tests/fail outputs.
- **NIT 1** (derived `partial_cmp`'s rule with NaN): Rust's, the first
  non-`Equal` pair decides (§25.4).
- **NIT 2** (`cmp.Ordering` unordered): `#[derive(PartialOrd, Ord)]` on it
  (§25.3).
- **NIT 3** (reword D23's "is dropped here" now that `drop` frees):
  declined: rewording would change the text of U's expected warnings for
  no change in meaning (the warning is about the value going unused); the
  help line names `drop(x)` (§25.6).
- **NIT 4** (`defer drop(x)`, `drop` as a value): `defer drop(x)` is fine;
  neither `drop` nor `Drop.drop` is a value (§25.2, §25.6).
- **NIT 5** (fixed prelude ids beside "loaded last"): traits have a table
  of their own, the prelude's made first (§25.3).
- **NIT 6** (`os.File` isn't `Copy`): corrected; a closing `Drop` for it is
  now possible and left for later (§25.12).
- **NIT 7** (`trait From<T> {` wouldn't reach its error): `<` added to
  `trait`'s contextual rule (§25.2).
- **NIT 8** (`x.fmt(f)` is ambiguous on every type): the guide delegates
  with `f.write(self.inner)` (§25.5).
- **NIT 9** (new runtime functions in `RUNTIME_DECLS` would change every
  IR): declared on first use only (§25.3, §25.14).
- **NIT 10** (the libraries note mustn't list `prelude`): it lists `cmp`
  only (§25.13).
- **NIT 11** (`bool` isn't ordered, so `bool` fields can't derive): `bool`
  ordered, Rust's order; only programs U refused change (§25.4, WD20).
- **NIT 12** (hover and definition on `==`, `<`, `print` of a type with a
  user `impl`; references of `eq` at `==` sites): added (§25.13).
- **NIT 13** ("did you mean" offering `Drop` for a bound; `match` versus
  `==` on a user `eq`): `Drop` never offered; the guide states that a
  pattern tests the variant and `==` calls `eq` (§25.2, §25.4).

Decisions the review would have changed, and where this version stands:
WD2 (internal identities: followed), WD3 (kept in cmp, with the new reason
in WD3), WD4 (shadowable: followed), WD5 (followed: m1, m11, m12), WD6
(followed: m13, NIT 11), WD7 (followed: M2, M3, m17), WD8 (followed: m15,
m16, m4), WD11 (followed: m4, m14), WD14 (followed: m7), WD15 (followed:
M4, M5), WD16 (kept, with `drop` per instance: m10), WD17 (names kept, keys
opaque: m8), WD22 (followed: nothing new reserved, `<` added).

### 25.20 What was built

On branch `traits` (from `generics`; `generics` merged, d3b6032, and main
with U merged, d55e389), in the design's steps:

- **W1** 3559d44: declarations and the prelude: `trait` (contextual),
  trait `impl`s and `#[derive(...)]` parsed with every refusal of §25.2;
  the trait table (the prelude's nine first), `Bounds` over `TraitId`s,
  supertraits (no cycles); the `impl`s' heads, the orphan rule, overlap,
  built-in methods' names, signatures against the trait's (the missing
  methods with their fix); `Type::Formatter`; lib/prelude.kl and
  lib/cmp.kl loaded with every program under `$prelude`/`$cmp`, a
  program's own `cmp.kl` taken without ambiguity, prelude names hidden by
  a program's own. tests: fail/traits_syntax, traits_decl, traits_orphan;
  run/traits_shadow, traits_shadow_device; fmt round trips.
- **W2a** 02ea039: method lookup (§25.8), `Trait.m`, `T.m`, `Self.m`,
  `Type.m`, `i64.m`, function values; provided bodies and `impl`s checked;
  view targets and the one-input rule in traits; `Func::trait_decl` for
  the view sources; the expansive-cycle test's trait edges; `drop(x)`
  (`H::Drop`) resolved like any name; `owns`'s `Drop` arm. tests:
  fail/traits_calls, traits_views, traits_loans, traits_recursion,
  traits_messages, traits_unseen.
- **W2b, W2c** bb517bc (one commit): the predicates' stop at user
  `impl`s in every walk (`Why::ImplBound`, `Why::UserEq`), `bool` ordered,
  derived and implemented orders, a C-like enum's own `==`, the `impl` and
  derive rules (§25.3, §25.4), operations running user code as calls for
  the global-owner rule and the handler rules; `Formatter` only behind a
  view, `f.write`/`f.write_debug`. tests: fail/traits_globals,
  traits_handlers, traits_impls, traits_drop, traits_drop_moves,
  traits_formatter; run/traits_wd15 (the review's t/wd15.kl, U's output).
- **W3a** ed8ca3f: monomorphization of trait calls (mono_traits.rs
  `resolve_method`, `builtin_op`), `Trait<Type>.m` names and symbols, DWARF;
  D23's warning's `drop(x)` help. tests: run/traits_basic, traits_views,
  traits_modules; tests/debug/traits.
- **W3b** e1490fe: the helpers calling the program's implementations
  (`Program::impl_fns`), the comparison helper `@kl.cmp.N`, the shortcuts
  off. tests: run/traits_prelude, traits_panic, traits_derive,
  traits_every; hw/traits_irq.
- **W3c** 4c963ff: the drop helper `@kl.drop.N` with the zero test, the
  formatter sink, the nested panic (klrt.c), `drop` in handlers per
  instance. tests: run/traits_drop (clean under `--leak-check`),
  traits_panic_fmt, traits_tour (§25.1's program); fail/traits_handler_drop.
- **W4** 4d44d4e: the language server (go to implementation, completion
  of trait methods and of traits as bounds, the outline, names of `impl`
  methods), klc doc's "Traits" section and "The prelude" group;
  tests/lsp/traits; run/traits_many and the cost (below).
- **W5** 81643a2: Vim, VS Code (0.7.0), the guide's and klc doc's
  highlighters.
- **W6**: this section, OPEN_ITEMS, README, the guide (chapter 11
  "Traits", the later chapters renumbered 12 to 21: c62bb80, c17cd7f),
  board-native.sh (traits_basic, traits_derive, traits_many); a private
  trait in a `pub` interface refused (9b0b853); a trait method's
  references across its `impl`s (529e0f0); the zero test reading values,
  not padding (c8c4a74, found by the guide's example).

Counts on the final tree: `cargo test` 5498/5498 and 101 unit tests,
debug and release; editors/vscode-test 59 + 13 + 49, all passing; the
guide 264 tested programs.

**Invariant 1 as built.** tests/ir.sums: every hash recorded before W is
unchanged; the new programs' were added (traits_derive's moved once
inside W, when lib/cmp.kl's doc comment moved the line numbers its IR
holds; traits_drop's and traits_tour's with W6's fix of the zero test,
which had read padding bytes `take` needn't write). tests/fail outputs (every program's diagnostics diffed against
U's klc at each step): D23's warning and `free`'s box warning gained the
help line "`drop(x)` frees a value and everything it owns"; "klc's
built-in libraries are:" lists `cmp`; `<` on bools is accepted
(operator_errors' expectation changed to `// no-error:`); and, for
programs U refused, two texts changed: the "unknown bound" error's note
(now "a bound is a trait: one of the prelude's (...) or one this file
declares or brings in", U's said "user traits come with milestone W"),
`<` on an unordered struct or enum of the program's gains the help and
fix `#[derive(PartialOrd)]`, and a method of a seen trait called on a
type parameter without its bound is U's missing-bound error ("the method
`clone` needs `T: Clone`") where U said "has no method". klc doc's
built-ins page: "The prelude" for "Bounds", with `Drop`, `drop` and
`Formatter`; `bool`'s entries in `PartialOrd`/`Ord`.

**The cost** (§25.16, measured on the PC): tests/run/traits_many.kl (one
trait, 30 types implementing it, a generic function at each, a derived
order on each) against the same program written by hand (30 area
functions, 30 comparisons by hand): IR 105,646 bytes against 165,082;
`klc build` 0.09 s at -O0 and 0.50 s at -O2 both, peak memory 95 MB and
103 MB both; `.text` on x86-64 52,472 bytes against 63,512 at -O0 (one
comparison helper per type against the hand-written ones) and 55,626 both
at -O2, on klausscpu-linux 68,724 both at -O2. The prelude's fixed cost:
`klc build hello.kl --emit-ll`, best of 20, 1.2 ms before W and 4.4 ms
with the prelude (a debug klc), 1.4 MB more peak memory; the IR is the
same bytes.

**Decided in the build** (decided by Claude, approved by Graham on 2026-11-25):

- **B1.** §25.8's `impl Shape for box Node` contradicted §25.7's head rule
  (it is one instance of `box _`): built as §25.7 says, written `impl<T:
  Shape> Shape for box T`; §25.8 corrected.
- **B2.** Every call of a trait's method is, in the typed tree, a call of
  the trait's declaration with `Self` its first type argument, on a
  concrete type as on a parameter; only mono.rs resolves it (one function,
  `resolve_method`), the checker resolving only for the editor (hover and
  go to definition reach the `impl`'s method). So no `H::TraitCall`: the
  checkers see an ordinary call with the trait's signature.
- **B3.** The symbol of an `impl`'s method or a provided body's instance
  has the trait's module in front, not the `impl`'s (`"kl.shapes::Shape
  <geo.Point>.area"`): one implementation per (trait, type) makes it
  unique either way, and it needs no module table in the program.
- **B4.** A built-in or derived `partial_cmp`/`cmp` and every derived
  order are one comparison helper per type returning -1, 0, 1 or 2
  (unordered); `lt` ... on a derived type are the provided bodies calling
  it; `!=` at the top calls a user `ne`, inside other values a field's
  `eq` (Rust's derived `PartialEq`).
- **B5.** `drop` in a handler is decided per instance by a check after
  monomorphization (`handler_drops`) rather than by `contexts`
  substituting type arguments along the calls: the same answer, and
  simpler; the error is at the handler, with a note at the `drop`.
- **B6.** An inherent method reached through a view or a box comes before
  a trait's method of the box itself (R's lookup kept); they differ only
  with an `impl` for `box T`.
- **B7.** A trait's method can't be called on a `str` or another view
  (its `self` would be a view of a view): `"b".cmp(&s)` is refused; a
  String's is fine.
- **B8.** An operation's values held across a user implementation are
  read-only views (`xs[..] == xs[..]` with a user `eq` is accepted).
- **B9.** klc's own lib/cmp.kl, in klc's checkout, is the internal `$cmp`
  when a file beside it uses `cmp` (its doc examples).
- **B10.** The missing-methods error is reported by the checker (it needs
  the source text for its fix), after the declarations' errors.
- **B11.** W2b and W2c share a commit (their changes interleaved in
  check.rs); W1 and W2 refused trait code with "checked from W2 on" /
  "compiled from W3 on" errors until the step that builds it.

**Not done, or done in part** (for the review): the language server's
rename of a trait's method across `impl`s and of traits, references
from `==`/`<`/`print` to the user's `impl` (a trait method's references
are its declaration, each `impl`'s method and every call),
signature help's receiver form on trait calls, completion of the missing
methods inside an `impl`, hover on a derive's names and on `drop`; klc
doc's per-type "Trait implementations" and "Automatic" sections and the
`impl`s of other modules on a trait's page; the quick fix inserting
`drop(x);` for D23's warning; the `traits_names` run test (the names are checked by tests/debug/traits and
tests/ir.sums).

**The review's fixes** (2026-11-25; two independent reviews of the built
milestone, ~/.cache/kl-traits-review/built: core.md, the language and its
compilation, 2 BLOCKER, 4 MAJOR, 6 MINOR and 6 NIT; tools.md, the
language server, the extension, `klc doc`, `klc fmt`, DWARF, the guide
and regressions for programs without traits, 4 MAJOR, 22 MINOR and 19
NIT; each finding reproduced before fixing, each fix with a regression
test from its repro, in tests/{run,fail}/traits_review_*, tests/lsp/
traits_review_c*, tests/debug/traits_review_d, doc_tests.rs and
fmt_tests.rs). Graham's rulings are marked as such; the rest is decided
by Claude, approved by Graham on 2026-11-25.

- **BLOCKER (core B-1), W7 95fa9fa**: a `Drop` impl's bounds were never
  checked, so an instance not meeting them ran a `drop` written for them
  (`impl<T: Copy> Drop for G<T>` copying a String out and dropping it: a
  double free from safe code; a klc panic for `T: Shape`; an invalid
  `Ordering` for `T: Ord`). Graham's ruling, Rust's E0367: a struct's or
  enum's parameters take no bounds, so an `impl Drop`'s can't either
  ("`impl Drop for G<T>` can't bound `T`: a `Drop` is for every `G<T>`",
  with a fix removing them). The refused `impl` is kept for the rest of
  the check, so its body and the type's drops aren't reported again (the
  error stops the build before any instance). A `Drop` for one instance
  (E0366) was already refused, as every per-instance `impl` is; its note
  says a `Drop` is for every instance. Defence in depth: mono.rs never
  makes an instance of an `impl` whose bounds the type's arguments fail
  (mono_traits.rs `need`, `resolve_trait_call`: a "klc bug" diagnostic
  instead). tests/fail/traits_review_a_drop_bounds.
- **MAJOR (core M-2), W7**: a field's `Drop` was skipped when the outer
  type had a `Drop` too (and ran when unrelated code dropped that field's
  type elsewhere): `need` didn't descend into a type with its own `impl`.
  It does for `Drop` (the drop helper drops the parts after the user's
  `drop`); a type with a `Drop` and no recorded `drop` is an internal
  error in the drop helper, and the debug build's recheck
  (`recheck_drops`) reports it as a klc bug. tests/run/
  traits_review_a_nested_drop (F16, F16b, `[dyn]`, box, payload, Option,
  generic).
- **BLOCKER (core B-2, tools D2), W13 7380497**: a `Formatter` could be
  used as a value (`*f`, `take(f)`, `==`, `Some(f)`, `swap`, `keep(*f)`,
  `print(*f)`): `take` zeroed the runtime's sink (a segfault), others
  made klc panic. Graham's ruling: it is usable only through `*Formatter`
  and its methods. The checker refuses an expression of type `Formatter`,
  a value holding a `*Formatter` other than a view itself (`Some(f)`,
  `(f, 1)`), a type argument that is or holds one, and `==`, `<`, `swap`,
  `clone`, `append`, `free`, `panic` on one; `f.write`, `f.write_debug`,
  `let g = f;` and passing `f` on to a `*Formatter` parameter stay. The
  lowering's copy, load, store and take of a `Formatter` are internal
  errors. Decided: a local copy of the view (`let g = f;`) is allowed, as
  harmless as `f` itself. tests/fail/traits_review_b_formatter,
  tests/run/traits_review_b_formatter.
- **MAJOR (core M-1, tools D1), W8 2c949b1**: a type with a user `Drop`
  was automatically `Clone`, by copying its bytes, so `clone` and two
  `drop`s ran a `Drop` twice (the plan's own `CBuf`: a double free).
  Graham's ruling, as in Rust: a type with a user `Drop` is never `Clone`
  automatically; `clone` of it needs a user `impl Clone`, and a type
  holding one (a field, an element, a variant's value, a box's target) is
  `Clone` only through that part's `impl Clone` (check/ops.rs
  `drop_uncloned`, `Why::Drop`, after `os.File`'s pattern): `clone(x)`,
  `x.clone()`, `Clone.clone(&x)`, `T: Clone`, `[dyn]`/arrays/Option/boxes
  of one are refused with "implement `Clone` for `CBuf`". Decided:
  `#[derive(Clone)]` on such a type is refused too ("write `impl Clone for
  D`"): Kl's derive of `Clone` only states what the type has. The move
  error no longer offers `clone(x)` for it. tests/fail/
  traits_review_a_clone_drop, tests/run/traits_review_a_clone_drop.
- **MAJOR (core M-3), W14 529d493**: a derived `cmp` returned an invalid
  `cmp.Ordering` (2) when a field's `partial_cmp` gave `None` (B4's one
  helper per type compared fields with `partial_cmp` even for `cmp`).
  Graham's ruling: a derived `cmp` calls each field's `cmp`, as Rust's
  derive does, and never yields an invalid `Ordering`. A second, total
  comparison helper per type (`gen_order(.., total)`) calls a part's own
  `Ord.cmp` where it has one and klc's total order otherwise;
  `partial_cmp`, `<` and `lt` keep the partial one. Decided: a second
  helper rather than a flag (each stays a straight-line comparison).
  tests/run/traits_review_b_cmp (F04 against Rust's output).
- **MAJOR (core M-4), W15 fd1e24c**: `append` to a String wrote a C-like
  enum's variant name, ignoring its user `Display`/`Debug` (print and
  format honoured them). Such a value goes through `format_temp`, as the
  values the runtime can't print do. tests/run/traits_review_b_append.
- **MAJOR (tools T1), W21 be0428f**: the extension (a hand-written client)
  never registered an implementation provider, so Go to Implementation
  found nothing. Graham's ruling: registered (`textDocument/
  implementation`), with an end-to-end check; the extension stays 0.7.0
  (W's own, unreleased), its changelog entry corrected.
- **MAJOR (tools T2), W20 8ab6e42, W22 adc1cbd, W24 3bc31f9**: the guide's
  chapter 21 and the extension's README promised language-server features
  that weren't built. Graham's ruling: build the most valuable ones, and
  make the docs say exactly what exists. Built: renaming a trait's method
  across the trait, every `impl` and every call (from any of them;
  refused when another method of the trait, an implementing type's
  function, field or variant, or another trait's method the type has
  takes the name, and for the prelude's methods); `==`, `!=`, `<`...,
  `print`, `format`, `append`, `f.write`, `clone` and `drop` lead to the
  type's own `impl` in hover, go to definition, go to implementation and
  references (for a value whose own type has the `impl`, outside generic
  code; the checker records them, `ide::op`, only for the server); hover
  on a call says what answers it (the `impl`, the provided body, a
  derive, Kl, or each instance's), on a trait its declaration with its
  methods; completion after `T.`, `Shape.`, `Self.` and a type's traits'
  functions after `Square.`, traits after `impl `, `trait X: ` and in
  `#[derive(`, an `impl`'s missing methods inside it; go to
  implementation at a call on a known type and from an `impl`'s method to
  the trait's declaration. `klc doc` (W24): each type's "Trait
  implementations" (derives and `impl`s from any module), a trait's
  `impl`s from every module, and the prelude's traits with their
  declarations and which methods an `impl` writes. Not built (decided):
  `klc doc`'s "Automatic" list of the prelude traits a type has without an
  `impl` (klc doc parses but doesn't check, and the list would add a
  section to every U program's pages). Chapter 21 and the README describe
  exactly this.
- **core m-1, W16 e5ada0d**: Graham's ruling: `print` (and `format`,
  `append`, `f.write`) at the top of a view or a box uses the target's
  `Display`, as Rust does and as U printed views; inside other values,
  `Debug`. A view of a String or str prints as before (the path needs a
  user `Display`), so U's output and IR are unchanged. The recursion
  warning also catches `f.write(self)`. tests/run/traits_review_b_print_view.
- **tools R2, W16**: a nested panic in a `--checked` build printed a line
  break U didn't (`panic_head`'s W3c flag applied to every nested panic).
  The lowering wraps a call of a user `fmt` in `kl_fmt_enter`/
  `kl_fmt_leave` (klrt.c, declared on first use, so only W's IR has
  them), and only a panic inside a user `fmt` starts a new line.
  Decided: runtime calls rather than a trampoline, so LLVM still sees
  direct calls. tests/run/traits_review_b_checked_panic, _checked_unwrap.
- **core m-2, W9 ab4b4c4**: the zero test still read padding inside
  arrays and C-laid or packed structs, so a `Drop` could run on a zero
  value depending on stack garbage. `gen_zero` tests an array of structs
  or enums element by element (a loop), a packed struct field by field
  (`align 1` loads), a bitfield struct by its fields' values.
  tests/run/traits_review_a_zero_padding.
- **core m-3, W17 3b28f31**: Graham's ruling: `clone(x)`, `x.clone()` and
  `Clone.clone(&x)` agree; on a `Copy` instance all copy (`resolve_method`
  gives `Builtin` for `Clone.clone` on a type that owns nothing). The
  ruling's warning was not needed: a non-generic `Copy` type with its own
  `impl Clone` was already an error; a generic `impl Clone` runs for the
  instances that own memory (the guide says so).
  tests/run/traits_review_b_clone_copy.
- **core m-4, W10 d0fb9bd**: `drop` in a handler: the hand-written twin
  was refused, the generic one accepted. Decided, one rule for both: a
  `drop` is heap use only when the type owns heap memory (`owns_heap`); a
  type with only a `Drop` is fine, its `drop` body followed and checked
  as handler code. tests/run/traits_review_a_handler_drop, tests/fail/
  traits_review_a_handler_drop, _handler_gdrop.
- **core m-5, W11 794875b**: an operation running the program's `impl`s
  (`==`, `<`, `cmp`, `clone`, `drop`, printing, `append`) on a type holding
  a parameter wasn't a D11 edge, so only the 32-level backstop stopped
  an expanding cycle through one. check/traits.rs `operation_edges` gives
  them the edges trait calls get, at each part the helpers visit, only
  for traits the program implements (no U program gains an edge): D11's
  "`==` gives `T` the type `Wrap<T>` on a path that comes back to it".
  tests/fail/traits_review_a_operator_cycle.
- **core m-6, tools D10, W18 ca5d578**: internal names reached users:
  `impl#176.name` in the one-input rule's errors, `impl#29::eq` in the
  handler notes, `impl#32.clone` at the backstop, `gdrop<Option<Option<
  box:i64>>>`, `$cmp.Ordering` in run-time printing and a match's panic.
  A trait `impl`'s method is named as written, `P.name` (`Wrap<i64>.eq`
  for an instance; `Program::fn_shown`), instances with types as written,
  `$cmp` as `cmp`; U's functions keep their texts. "type str has no
  method `size`" no longer notes "built-in types have none" when a trait
  the file sees has that method: "a trait's method can't be called on a
  `str`, a view", or "`size` is a method of the trait `Size`, which a
  `bool` doesn't implement" (a refused program's note, changed for U
  programs too: see "Invariant 1" below). tests/fail/
  traits_review_b_names_*, _no_method.
- **tools R3, W18**: D23's help "`drop(x)` frees a value ..." was given
  where the module's own `drop` hides the prelude's: only where `drop` is
  the prelude's (`Program::drop_hidden`), in klc and the language server.
  tests/fail/traits_review_b_own_drop.
- **tools R1, W23 18e9b84**: names a failed `use m.{x}` brought in weren't
  reported at their uses (main 5 errors, W 3): `Modules::key`'s
  one-module shortcut counted the prelude's modules. Graham's ruling:
  restore main's behaviour: `Modules::lone` counts only the program's
  modules (and lib/cmp.kl when the program uses it). The audit (main's
  683 programs, the guide's, the review's edge programs, stderr against
  main's klc) found no other "one module" assumption. tests/fail/
  traits_review_d_missing_module (U's diagnostics exactly).
- **tools T3-T11, T14, T16-T18, R4, R5, R10, W20**: in the language
  server: a program's trait in a bound by name, not `?` (T3); the outline
  lists trait and `impl` methods once, under them (T4); workspace symbols
  list traits (T5); "implement the missing methods" writes types as the
  `impl`'s file names them, adds `use cmp;` when needed, and puts the
  methods on lines of their own (T6); signature help on a trait method
  called with `.` leaves the receiver out (T7); `$cmp` shown as `cmp`
  (T8); completion after `x.` offers the prelude's methods a type has
  (`eq`, `ne`, `clone`, `max`, `cmp`; not `drop`; `fmt` where written),
  `write`/`write_debug` after `f.`, the program's traits and `drop` at a
  statement (T9); go to definition from `Shape.area(&r)` with `Self` known
  goes to the `impl` (T10); a trait brought in by `use m.{Trait}` renames
  and its references include the entry (T11); no `Self = Self`, `Self:
  Shape` on `Self` in a trait (T14); go to definition on a prelude trait
  opens klc's prelude.kl (T16); `trait` as a trait's completion detail
  (T17); renaming to `trait`, `impl` or `derive` isn't refused for their
  keyword uses (T18); klc's `cmp.max` kept apart from a program's own
  cmp.kl (R4); references leave out klc's internal modules' uses of what
  isn't declared there (R5); klc's library copies go to
  ~/.cache/klc/lib/<hash of the text>/, so klcs of other versions don't
  rewrite each other's (R10). tests/lsp/traits_review_c.
- **tools T12, T13, T15, D3, W24**: klc doc (above, T2) and its chapter
  numbers ("chapters 10 and 11", "reference chapter (20)"); an enum's
  `#[derive(...)]` and a bounded `impl`'s bounds shown. doc_tests.rs
  `traits_review_d_*`.
- **tools T19, W25 7a4da3b**: `trait Display {}` says "`Display` can't
  name a trait: the prelude has a trait `Display`, which every file sees".
  Decided: a struct, enum, function, variable or module so named keeps
  U's text ("the name of a bound (a trait from milestone W on)"), which U
  programs reach; the language server's rename refusal likewise.
  tests/fail/traits_review_d_trait_name.
- **tools R6, W26 14369bb**: a program U refused for a reserved bound name
  used as a bound (`struct Clone` and `T: Clone`) got cascading errors; a
  bound with one of U's eight names is always the prelude's trait (the
  item is refused by U's rule), so U's diagnostics come back byte for
  byte. tests/fail/traits_review_d_reserved_bound.
- **tools R7, R8, W27 ca7011d** (decided, no code change): klc doc's
  source pages colour `Drop` and `Formatter` as the prelude's types, as U
  coloured its bound names whatever a program declares (the highlighter
  is lexical); in doc comments `drop`, `Drop`, `Formatter` link to the
  built-ins page only when the program has no item of that name (then
  the word does name the prelude's item). doc_tests.rs
  `traits_review_d_own_names_win`.
- **tools T22, W28 b20b79a; T23, W29 ab372ae**: Vim, the tmLanguage and
  klc doc's highlighter don't take `trait` before `in` or `as` for the
  keyword (`for trait in 0..3`); `klc fmt` puts `#[derive(...)]` on the
  line before its item (§25.2). Declined, T23's trailing comma
  (`Ord,)`): the formatter never changes tokens (its safety net checks
  it), as with `f(1, 2,)` and `#[repr(C, packed,)]`. editors/vscode-test
  test-pure.js, fmt_tests.rs `traits_review_d_derive_line`.
- **tools T20, W30 84b9f1b**: with `-g`, the drop and comparison helpers
  have an artificial subprogram, `drop<Holder>`, `cmp<Version>` (line 0,
  no linkage name), so `bt` names them and `b drop<Holder>` stops there.
  Non-`-g` IR is unchanged for every program; `-g` IR changes for six of
  W's run tests only. tests/debug/traits_review_d.
- **Declined, tools T21** (pre-existing on main): a breakpoint set by a
  function's name stops before the parameters are stored (the parameter
  stores carry the function's line, so LLVM puts `prologue_end` on the
  first), and `frame variable *self` there reads garbage. clang's fix (no
  location on those stores) would change the `-g` IR of every program
  with parameters, U's included; left for a change of its own if Graham
  accepts that. Chapter 21 says to use a line breakpoint.
  **Graham (2026-11-25, OPEN_ITEMS §1d): fix it**, accepting the new `-g`
  IR; built in milestone X (§26, X7 4571857).
- **core NIT 1-3, W19 1a14fb6**: `Wrap.area(&w)` on a bare generic type
  name infers `Self` from the arguments (not as a function value, a
  limitation); a view of a box whose box has the `impl` is the receiver
  itself (F10 prints Rust's 101); an unmet `impl` bound at a method call is
  U's bound error ("`i64` isn't `Shape`, which `Stack<i64>.nm` needs of
  `T`"), not "has no method". tests/run/traits_review_b_calls,
  tests/fail/traits_review_b_impl_bound.
- **Declined, core NIT 4** (decided): `assert_ne` keeps calling the type's
  `ne`; testing `!(l == r)` as Rust's `assert_ne!` does would change the IR
  of U's generic `assert_ne`. They differ only when a type's `eq` and `ne`
  disagree; Known limitations says so.
- **core NIT 5, tools D10 (third point), W8**: a type that moves only for
  its `Drop` "has a `Drop`" (or "holds a `Tok`, which has a `Drop`") in the
  messages of `for`, `[x; n]`, a `Copy` bound, the move error and
  `#[derive(Copy)]`, not "owns memory". tests/fail/
  traits_review_a_drop_words, _drop_moves.
- **core NIT 6, W31 1fd8f1d**: §25.11's handler rules claimed code reached
  from a handler may not "write unshared variables" (no such rule exists,
  in U or W): corrected to chapter 18's rules. The guide's "Which method a
  call means" says how B6 differs from Rust.
- **tools D5-D9 and the docs NITs, W31; the documentation of the fixes,
  W32**: chapter 20's device reference points at chapter 16 (D5);
  chapter 11's handler paragraph says where the error is (D6); no claim of
  tests in lib/cmp.kl (D7); the advice on two traits' associated
  functions of one name (D8); `Copy` is owning no memory and having no
  `Drop` (D9, chapters 10 and 20, klc doc); `Drop` can't be a bound; a
  long list overflows the stack, take it apart yourself; a section per
  trait in klc doc. W32: chapters 5, 6, 10, 11, 18, 20, 21, README.md and
  klc doc's bound texts for the fixes above.
- **Unchanged, noted** (decided): `Ord`'s `max`/`min`/`clamp`
  (lib/prelude.kl) compare with `<`, where Rust's use `cmp`; they differ
  only when a type's own `PartialOrd` and `Ord` disagree (Known
  limitations).

**Invariant 1 after the fixes.** tests/ir.sums: every line of main's
file present and equal; W's own hashes changed only as the fixes
intended (listed in the status below). Diagnostics of programs U
refused, changed by the fixes: "type `str` has no method `x`" where a
trait the file sees has a method `x` (the note, W18); otherwise R1 and R6
restored U's texts where W had changed them. Also changed for every
program (tools R9, which §25.20 didn't list): klc doc's built-ins page and
`--lib`'s pages (atomic, cpu) give the guide's new chapter numbers; the
language server copies klc's library to ~/.cache/klc/lib/<hash>/ (R10).
Main's 683 programs give the same IR without `-g` and with it, and the
same `klc fmt` output.

Of the "not done" list above, the fixes built the rename of a trait's
method across its `impl`s (and of a trait imported with `use m.{T}`),
`==`/`<`/`print` to the user's `impl` (references, hover, definition,
implementation), signature help's receiver form, completion of an `impl`'s
missing methods, and klc doc's per-type "Trait implementations" with the
`impl`s of other modules on a trait's entry. Still not done: klc doc's
"Automatic" list, the quick fix inserting `drop(x);` for D23's warning
(its help line says it), and the `traits_names` run test. **All three
built in milestone X** (§26: X3, X4, X5), with the verification's two
NITs below (X1, X2) and T21 (X7).

Status: built on branch `traits` (W1–W6), main with U merged in,
reviewed, and the review's findings fixed (W7–W34, above, W35 this text; every
BLOCKER, MAJOR and MINOR; the NITs but T21, T23's trailing comma and core
NIT 4, declined above): `cargo test` 5659/5659 and 106 unit
tests, debug and release (5498 and 101 before the fixes); editors/
vscode-test 62 + 13 unit, 53 end to end, all passing; tests/ir.sums: every hash recorded before W
unchanged (main's lines all present and equal); W's own traits_derive,
traits_panic, traits_panic_fmt, traits_prelude and traits_tour changed by
the fixes (W14's total comparison helper, W16's `kl_fmt_enter`/`leave`
around a user `fmt` and Top printing, W17's copy for `x.clone()` of a
`Copy` instance, W18's `cmp.Ordering` text), the review's 11 new run
tests added, on the three targets. W33: the language server's fuzz test
runs on klc's 64 MB stack (the new tests/run files changed its random
choice, and a broken const_chain.kl overflowed a test thread's 2 MB).
Board, before the review's fixes (09ca6d2): Linux 610/610 normal and
checked, the board's klc 89/89, bare metal 10/11 normal and checked
(reaction waits for a switch: it needs a person). The board kits rebuilt
from the clean tree after the fixes (tests/board.sh normal and `KL_CHECKED=1`, tests/board-baremetal.sh normal and checked, target/kl-native.tar.gz) and run on the board (4320d59): Linux 636/636 normal and checked, the board's klc 89/89, bare metal 10/11 normal and checked (reaction needs a person), board-check --boot 17 PASS; /usr/bin/klc on the board updated.
The core reviewer's verification of the fixes (W7–W35): no new BLOCKER, MAJOR or MINOR; two NITs left open: a trait method on a bare generic type can't be taken as a function value (`let h: fn(*const S<i64>) -> i64 = S.m;` says "`S` has no function `m`": the trait's form `Trait.m` and a call `S.m(&s)` work; fix: infer `Self` from the expected function type as the trait form does), and `Option<*Formatter>` is accepted as a parameter type (only `None` can be passed, so it is harmless). Merged 7b0c32a (2026-11-25). Both NITs fixed in milestone X (§26: X1, X2).

## 26. Milestone X: the open items after W

The brief (OPEN_ITEMS.md §1d, Graham's answers of 2026-11-25: "fix the
open items"): what W left (§25.20's "Still not done" and the
verification's two NITs), Q2's n6 reversed (§24) and W's T21 accepted
for a fix (§25.20). Branch `fixes`, from main 62e6b4b (U, Q2 and W
merged). The governing rule, as W's: no program written before X
changes in behaviour, accepted diagnostics or IR without `-g`, except
that programs with their own `atomic.kl` now build (X6) and programs
with a `*Formatter` inside another type are now refused (X2); T21 (X7)
changes the `-g` IR of every program with parameters, accepted. After
the review (X11–X15, "The review's fixes" below): a function returning a
`*Formatter` builds again, as before X (XD2 reversed), and type arguments
written on a type without parameters before a trait's function
(`P.<i64>.size(&p)`, accepted since W with the arguments ignored) are
refused (XD10).

### 26.1 What was built

- **X1** f08d4fb: a trait's method as a function value on a generic type
  named bare. `let h: fn(*const S<i64>) -> i64 = S.m;` (`m` of `impl<T>
  Tr for S<T>`) said "`S` has no function `m`"; it takes `Self` from the
  function type expected, as `Tr.m` does (check/traits.rs
  `bare_generic_trait_value`, sharing `bare_generic_trait` and
  `bare_generic_self_ok` with W19's call form). Without an expected type
  it is "can't infer `T` for `S.m`", the inherent `S.inh`'s words, with
  the help `S.<TYPE>.m`; an expected type of another type is "`S.m` is
  `Tr`'s method for a `S`, and this takes it for an `i64`"; two traits
  with an `m`, "say which". A trait's function of an enum works as a
  struct's: as a value (`Level.size`, `Tree.size`, `Tree.<i64>.size`) and
  called on a generic enum (`Tree.size(&t)`, `Tree.<i64>.size(&t)`), all
  "enum `E` has no variant" before. tests/run and tests/fail
  traits_bare_fn_value; tests/lsp/fixes_x (X8 ac0fb1f: hover and go to
  definition on `S.m` and `Tree.m` as values).
- **X2** 0d7ef64: a `*Formatter` inside another type. `fn k(b:
  Option<*Formatter>)` was accepted though every expression of the type
  was refused. names.rs `formatter_held`: a type holding a `*Formatter`
  (an `Option`, a `Result`, a tuple, a raw pointer, a function type's
  result) is refused where it is written, "a `*Formatter` can't be held
  in another value, and this is an `Option<*Formatter>`", with the note
  the expression's error has; a function returning one is "a
  `*Formatter` can't be returned: it is only ever a parameter (or a local
  copy of one)". A function type may take one. (The review: a function's
  and a function type's `*Formatter` result accepted again, raw slices
  refused, X13.) Arrays, slices, boxes,
  views, fields, globals and type arguments already refused it as a view.
  tests/fail/traits_formatter_held.
- **X3** a550888: klc doc's "Automatic" section. Each struct's, union's
  and enum's entry lists, after its trait implementations, the prelude's
  traits it has without an `impl` or a derive, linked to the built-ins
  page: from U's eight, those `ops::satisfies` gives the type (klc doc
  now runs names::collect on the loaded program, its errors ignored) and
  that no `impl` or derive of the program gives: equality, `Clone`,
  `Debug`, `Display`, and `Copy` where structural (`Eq` without f64s, no
  `Clone` or `Copy` with a `Drop`, an order only by a derive). A generic
  type's are its instance's at `i64`, "(for type arguments that have
  them)". doc_tests.rs `automatic_traits`.
- **X4** ba38f0f: the quick fix inserting `drop(x);` for D23's warning,
  where `drop` is the prelude's: at the end of a body without a value
  (on a line of its own, or inside `{}`), before a `return` without one,
  for a parameter or a local of the body's own; `drop(z);` before `z = v`
  when `v` doesn't name `z`; `drop(...)` around a discarded value;
  `drop` for `free` of a box of a `T`. The fixes ride on the diagnostic
  (borrow.rs `drop_before`, `drop_at_end`), so the language server offers
  them as quick fixes, and the extension shows them as it shows every
  code action (no extension change). hir::Program keeps the sources'
  texts. lsp_tests.rs `quick_fix_drop_warning_drop` (each form applied:
  no diagnostic left), `_no_drop` (none for a body with a value, a
  `return 1`, an inner block's local, a value naming the old one, a
  module's own `drop`).
- **X5** 114dc00: tests/run/traits_names, planned in W (§25.15): three
  types named `Point` (the program's, geo's, shapes'), each with
  shapes.Shape, a provided body and a generic `impl` made at each, a
  second trait with a method `area`, trait methods as values, `cmp.max`
  and printing of the modules' types (by their bare names, as Rust's
  `{:?}`), on the three targets. generics_tests.rs `traits_names_symbols`
  checks each instance's own symbol in the IR (`kl.shapes::Shape<geo.
  Point>.area`, `kl::Named<geo.Point>.area`, `kl.shapes::Shape<geo.
  Wrap<shapes.Point>>.area`, ...).
- **X6** 9a85f67: `atomic` yields to a program's own `atomic.kl` (n6
  reversed): modules.rs `YIELDING` is `cmp` and `atomic`, so `use atomic;`
  with a file `atomic.kl` beside the program takes the file, with no
  error, and klc's library is hidden for that program. The atomic
  operations are built in and stay; their optional ordering must be klc's
  `atomic.Ordering` (check.rs `ordering_const`, now only when the module
  `atomic` is klc's: `Globals::atomic_library`), so with the library
  hidden an ordering is refused, saying why. Every older library's rule
  is kept. tests/run/atomic_own_module, tests/fail/atomic_own_ordering,
  modules_ambiguous_old (`text.kl`, `os.kl`: still ambiguous).
- **X7** 4571857: T21. lower.rs `function`: the code storing the
  parameters (their slots' stores, a checked build's stack save and
  copies, the debugger's slots for aggregate parameters) is emitted with
  no location, as clang's is, so LLVM's `prologue_end`, where `b name`
  stops and where a step into a call stops, is the body's first statement,
  with the parameters stored. tests/debug/entry (`lldb_entry`): `b
  Counter.bump`, `b add`, `b big` (a struct by value), `b pick<i64>`, `b
  Counter.eat` (`self: Self`), `b Shape<Square>.area`, each `frame
  variable` right, `*self` included, on the PC (normal and checked) and on
  the emulator's gdbserver (bare metal). tests/debug's locals, modules,
  methods and generics expectations follow the new stop (a name's
  breakpoint now shares its first line's; a step into `sum` stops at its
  first statement). Chapter 21: no line breakpoint is needed to see
  `self`.
- **X8** ac0fb1f (above), **X9**: the guide (chapters 10, 11, 12, 20 and
  its Known limitations, 21), README, this section, OPEN_ITEMS.

**The review's fixes** (2026-11-25; an independent, adversarial review of
the built milestone, ~/.cache/kl-fixes-review/review.md: 0 BLOCKER, 0
MAJOR, 6 MINOR, 4 NIT; each finding reproduced from its repro program
before fixing, each fix with a regression test). The supervisor's rulings
are marked as such; the rest is decided by Claude, approved by Graham on 2026-11-26.

- **MINOR 1-3 (X4), X11 78cca19**: the `drop(x);` quick fix broke a
  `match` arm without braces (`None => drop(x); return`), was offered
  before `z = v` where `z` was only maybe holding a value or `v` named
  `z` beyond the text scanned (a later line, a `;` in a string), and
  after a shadowing `let` named the wrong variable (dropping an `i64`,
  "does nothing"). The supervisor's ruling: XD4's "only where it
  compiles as written" made true, from the checker's facts, not the
  text. borrow.rs `DropSites` walks the typed tree: each `return`
  without a value and each `local = value`, with its position and the
  locals in scope there. In a `match` arm's body the fix is written in
  braces with it (`None => { drop(x); return }`, `Some(v) => { drop(z); z
  = x }`); elsewhere only as a statement of a block (or before its last
  expression). A second dataflow beside "may hold an unmoved value",
  "surely holds one" (joined by intersection), allows the fix only where
  the local surely holds a value on every way there (an exit reached
  after a move on some path gets none). `drop(z);` before `z = v` only
  where `v` doesn't read `z` (the tree: any layout, any literal); at an
  exit only where the name is the local's (no `let` shadows it in scope
  there; a local of an inner block gets it inside that block), no local
  named `drop` hides the prelude's, and no `defer` reads it. lsp_tests.rs
  `quick_fix_drop_warning_applied` applies every offered fix, one at a
  time, over the review's programs (tests/lsp/drop_fixes: match_arm,
  moved, shadow) and the drop warning's tests (tests/run/generics_drop,
  tests/fail/generics_drop_take, review5_g4, review5_g5,
  traits_review_b_own_drop): the program then has one warning fewer and
  no diagnostic it didn't have; the number offered in each is pinned (3,
  1, 3, 2, 1, 0, 0, 0).
- **MINOR 4 (X1, XD1), X12 ae94227**: a generic enum with the type
  arguments written went to the variant's error (`Tree.<i64>.clone`,
  `Tree.<i64>.eq(&t, &t)`: "enum `Tree` has no variant") where a
  struct's worked, and a generic type named bare missed the prelude's
  traits it has automatically or by a checked derive (`D.eq`, `Tree.eq`,
  `S.clone(&s)`: "has no function"). The supervisor's ruling: generic
  enums and structs alike for X1's forms, derived and automatic traits
  included; where something stays refused, say what to write, never
  that the function doesn't exist. An enum's name followed by a name
  that is no variant goes the struct's way (`method_value`,
  `assoc_call`) whenever a trait the file sees gives the type that
  function (check/traits.rs `has_trait_fn`), and to the variant's error
  only when none does (`Tree.<i64>.nothing` keeps it). A generic type's
  candidates (`generic_trait_cands`) are its `impl`s' traits (and derived
  orders); failing those (XD9), the prelude's it has automatically or by
  a checked derive, those its instance at `i64` has (klc doc's
  "Automatic" rule). An instance without the trait says why
  (`trait_fn_unmet`: "`Tree<f64>` isn't `Sz`, which `Tree<f64>.size`
  needs", the `impl`'s bound). tests/run/fixes_review_trait_fns (an enum
  as a struct with the arguments written, bare names with `Self` from the
  expected type or the arguments, a derived order's methods), tests/fail/
  fixes_review_trait_fns, tests/lsp/fixes_x (hover on `Tree.<i64>.clone`
  and `D.eq(...)`).
- **MINOR 5 (X2), X13 5ed1cf6**: `[]raw *Formatter` and `[]raw *const
  Formatter` were accepted where written. The supervisor's ruling:
  refused like `*raw *Formatter` ("... and this is a `[]raw
  *Formatter`"). tests/fail/traits_formatter_held.
- **MINOR 6 (X2, XD2), X13**: a function returning `*Formatter` was
  refused, breaking a program main ran (`fn pass(f: *Formatter) ->
  *Formatter { f }`). The supervisor's ruling: XD2 reversed. A function
  returning a `*Formatter` (inherent methods, generic functions and
  function values of one too) and a function type whose result is one
  are accepted again, as on main, with main's words where main refused
  (an `extern fn`: no C type; a trait method with two view parameters:
  the one-input rule); only a type holding a `*Formatter` inside another
  type is newly refused (a function type returning an
  `Option<*Formatter>` is, by its `Option`). Checked form by form against
  main's klc (eleven programs: identical diagnostics but that last one).
  README's line for it taken out. tests/fail/traits_formatter_held
  (rewritten for the rule), tests/run/fixes_review_formatter_pass.
- **NIT 7 (X1), X12**: type arguments on a type without parameters
  before a trait's function were ignored (`Level.<i64>.size`, new in X;
  `P.<i64>.size`, `Level.<i64>.size(&l)` since W), and a wrong count was
  "has no function". The supervisor's ruling: refused, the count as a
  count error: the inherent path's words ("`Level` isn't generic, so it
  takes no type arguments", "`Tree` takes 1 type argument (`T`), but 2
  were given"; check/traits.rs `assoc_self`'s `Assoc::BadArgs`,
  `assoc_args_error`), only where a trait gives the type that function
  (else the old "no function"/"no variant"). tests/fail/
  fixes_review_trait_fns.
- **NIT 8 (X6), X14 1f932c0**: a program whose own file is `atomic.kl`
  got "this program's own module `atomic` hides klc's library". The
  supervisor's ruling: main's diagnostics exactly. That error is for a
  module `atomic` other than the program's file (module 0).
  generics_tests.rs `root_atomic_ordering`.
- **NIT 9, X13**: `atomic_library`, `FORMATTER_USE`, `formatter_view` and
  `elem_of` had been inserted between `os_module`'s and `a_code`'s doc
  comments and their items; the comments are back on their items.
- **NIT 10 (X1), X12**: "for a `S`" is "for an `S`" (`a_code`, the
  call form's words too); a function type expected that `S.m`'s doesn't
  fit is a mismatch with `Self` shown as the generic type ("mismatched
  types: expected fn(S<i64>) -> i64, found fn(*const S<T>) -> i64", the
  note "`S.m` is `Tr`'s method for an `S`"), and a function whose type
  doesn't mention `Self` (`S.count`) says only the type arguments can
  tell ("`count`'s function type doesn't say which `S` it is for", the
  help `S.<TYPE>.count`); `E.drop` (and `S.drop`, older) of a generic
  type with a `Drop` gets `Drop`'s words, as `F.drop`: "`drop` takes a
  value of any type" as a value, "`Drop`'s `drop` isn't called directly"
  called. tests/fail/fixes_review_trait_fns, traits_bare_fn_value's
  expectations (three lines: the article twice, `let e: i64 = E.m;` now
  the mismatch).

**The verification's findings** (2026-11-25, ~/.cache/kl-fixes-review/
verify.md: all ten findings above verified fixed, main against X still
identical; four new ones, 2 MINOR and 2 NIT, each fixed with a regression
test):

- **MINOR N1 (X11), X16 7a3e19c**: the `drop(x);` fix ignored views of
  the local: `let p = &z; z = look(p);` got `drop(z);` before the
  assignment, and `let p = &x; defer peek(p);` got one before a `return`
  and at the body's end, each "cannot move ... while a view of ... is in
  use". The supervisor's ruling: ask the borrow checker's own facts. The
  borrow graph marks where a fix would go (`Ev::Mark`: before an
  assignment to a local, a `return`, the body's end, only where code is
  reachable; no other analysis looks at it), and loans.rs
  `allowed_moves` answers from the loans' own dataflow and liveness (the
  same `fixpoint` `run` uses, now shared) where moving each tracked
  local conflicts with no live view of it (XD12). tests/lsp/drop_fixes/
  views.kl in `quick_fix_drop_warning_applied` (the three repros and a
  view no longer used, which keeps its fix).
- **MINOR N2 (X11), X16**: the fix before `z = v` didn't check for a
  local or parameter named `drop` (the exit fixes did). Each assignment
  now records its scope, and the fix needs `names_local` there too.
  views.kl (`let drop = 1;`, a parameter `drop: i64`).
- **NIT N3 (X12), X17 c809e9f**: `Self.clone` inside `impl<T> S<T>` said
  "`S<T>` isn't `Clone`" with no reason. `bare_generic_self_ok` (the
  bare, explicit and `Self` forms) now says why as the call forms do: a
  type parameter without the bound gets "`T` isn't `Clone`" with U's
  help and quick fix (`impl<T: Clone> S<T>`); an instance holding a part
  without the trait, `why_text`'s words (a `Q` with a `Drop`).
  tests/fail/fixes_review_self_bound, lsp_tests.rs
  `quick_fix_self_trait_fn_bound`.
- **NIT N4 (X3), X18**: klc doc's "Automatic" listed `Copy` and `Eq` for
  a type that grows without end (`enum Ex<T> { Nil, More(T, box
  Ex<Option<T>>) }`), which klc refuses at its declaration. klc doc keeps
  names::collect's errors, and a struct or enum with one inside its
  declaration gets no "Automatic" (XD13). doc_tests.rs
  `automatic_traits_refused_type`; X3's own `automatic_traits` program
  had such an error (an enum `T` beside a parameter `T`, refusing its
  `W<T>`): its enum renamed `Tg`, the expectations unchanged.

### 26.2 Decisions (decided by Claude, approved by Graham on 2026-11-26)

- **XD1.** X1 also covers enums (a trait's function of an enum as a value,
  and calls on a generic enum), which the same NIT's code refused with
  "has no variant": a struct and an enum should not differ. A bare `S.m`
  given to a generic function (`apply(S.m, &s)`) is still refused, as
  every generic function value is there (the arguments needing context
  aren't inferred from a later argument; pre-existing, Known
  limitations).
- **XD2.** X2 refuses a function's result `*Formatter` too, not only a
  type holding one: the brief allows only a parameter and a `let`, and a
  function type returning one is refused, so a function returning one
  would make a value of a type no one can write. A function type's
  parameter `*Formatter` stays (`Display.fmt` as a value has one).
  **XD2 reversed by the review (decided by Claude, approved by Graham
  on 2026-11-26): the governing rule allows only types holding a `*Formatter`
  to be newly refused** (X13): a function, and a function type, may
  return one again, as on main.
- **XD3.** X3 resolves the declarations in klc doc (names::collect, errors
  ignored) rather than giving klc doc its own table, so "Automatic" is
  the checker's own answer, as §25.13 asked; a generic type's list is its
  instance's at `i64` (which has every automatic trait), labelled "for
  type arguments that have them", rather than a per-parameter condition
  (Kl has no `where` to say it with). The section is on every type's
  entry, the libraries' too.
- **XD4.** X4 offers `drop(x);` only where it compiles as written: not in
  a body with a value (the value may use `x`), not before `return v`, not
  for a local of an inner block (out of scope at the end), not before `z
  = v` when `v` names `z`, not for an overwritten place (`s.f = v` would
  need `drop(take(&s.f))`) or a `?`. The bound's fix stays first. (Made
  true by the review, X11: from the typed tree and the moves; see XD8.)
- **XD5.** X5's symbols are checked by a unit test on the IR, not by a
  new kind of expectation in tests/suite.rs; tests/ir.sums holds the
  hashes, tests/debug/traits the debugger's names.
- **XD6.** X6: with the library hidden, the atomic operations keep
  working (`SeqCst`), and an ordering argument is an error saying the
  program's `atomic.kl` hides klc's orderings (rather than taking the
  program's own `Ordering` enum, which would be a different type with
  klc's meaning).
- **XD7.** X7 strips the location from everything before the body
  (including a checked build's `llvm.stacksave` and copies, so a checked
  `-g` build stops after them too), and keeps the function's line for
  code between them and the first statement (a handler's acknowledge).

- **XD8.** (The review, X11.) In a `match` arm's body without braces the
  `drop(x);` fix wraps the body, `{ drop(x); return }`, rather than
  offering nothing (the brief allowed either): the arm is where the value
  leaks. "May be moved already" is a second dataflow in the drop
  warning's own pass ("surely holds", by intersection) rather than a
  query of the borrow checker's moves: the same events, so the two can't
  disagree. A local of an inner block now gets the fix before a `return`
  inside that block (it is in scope there); XD4's "not for a local of an
  inner block" stays true at the body's end. No fix where a `defer` reads
  the local (it would read a moved value at the block's end).
- **XD9.** (The review, X12.) On a generic type named bare, an `impl`'s
  traits (and derived orders) are looked at first, the prelude's
  automatic or checked-derive ones only when none of those has the name:
  a program of W's with its own trait's `eq` on `S<T>` keeps calling it
  with `S.eq(&s, ...)` (the governing rule), where the explicit
  `S.<i64>.eq` says "a method of both ...: say which", as before. Whether
  the generic type has an automatic trait is its instance at `i64`'s
  answer (as klc doc's "Automatic"); the inferred instance is then
  checked, so `W.clone(&w)` of a `W<Q>` whose `Q` has a `Drop` says
  "`W<Q>` isn't `Clone`" with the reason.
- **XD10.** (The review, X12; NIT 7, the supervisor's ruling "refuse type
  arguments on a non-generic type's function".) Refused in every form,
  including `P.<i64>.size`, `P.<i64>.size(&p)` and `Level.<i64>.size(&l)`,
  which main accepted with the arguments ignored (since W): the one
  change for programs written before X beyond the governing rule's
  exceptions, since an argument silently ignored is a mistake the
  program has (the inherent path, `P.<i64>.inh()`, and Rust refuse it).
  None of main's programs or tests writes one (the comparison below).
  Only where a trait gives the type the function; otherwise the error is
  the old "no function"/"no variant".
- **XD11.** (The review, X12.) A function type expected that `S.m`'s
  doesn't fit is reported as the mismatch, `Self` shown as `S<T>`, also
  where the expected type is no function type (`let e: i64 = E.m;`, which
  said "can't infer `T`"); an expected type holding type parameters (a
  generic function's argument) keeps "can't infer" (XD1).
- **XD12.** (The verification's N1, X16.) "May a move of the local go
  here" is asked of the loans through a marker event at each place a fix
  could go, rather than by extending `reads_local` and the `defer` set
  through view sources: the loans' answer is the one the move's own
  check gives, views of views and copies included. A marker made more
  than once (a deferred statement, once per way out) allows the fix only
  if every copy does; one in code no way reaches allows nothing. The
  marker changes no other analysis (each ignores it) and no IR.
- **XD13.** (The verification's N4, X18.) A type whose declaration klc
  refuses gets no "Automatic" section at all, rather than an empty one
  or a note: klc doc documents programs that don't compile, and says
  nothing of traits for a type that doesn't exist.

### 26.3 Status

Built on branch `fixes` (X1–X9). The governing rule, checked after each
step with main's klc (62e6b4b) against X's over main's programs
(tests/run, tests/hw, tests/debug, examples, tests/doc, tests/checked
and the guide's 264 extracted programs, on x86_64-linux, klausscpu-linux
and klausscpu-none: 1947 builds, 1623 of them compiling): IR without `-g`
0 differences; with `-g` after X7, 1044 builds differ, each only by the
`!dbg` attachments the parameter stores lost (60 sampled: identical with
the attachments removed), 579 are the same (no parameters with debug
information). tests/fail, main's 277 programs: the same diagnostics but
traits_review_b_formatter's (its `Option<*Formatter>` local is now
refused at the type, 25:16, not at `None`, 25:37; its expectation
updated). tests/ir.sums: non-`-g` hashes only, every recorded hash
unchanged, the new programs' added (traits_bare_fn_value,
traits_names, atomic_own_module).

Counts on the final tree (X9 d4c749a): `cargo test` 5698/5698 and 110
unit tests, debug and release (5659 and 106 after W); editors/vscode-test
62 + 13 unit, 53 end to end, all passing (the extension unchanged: still
0.7.0). The board kits built from the clean tree, not run: tests/board.sh
642 programs normal and `KL_CHECKED=1`, tests/board-baremetal.sh 11 demos
normal and checked, target/kl-native.tar.gz (KLC_BOARD_RUSTC; check.sh's
counts derived, 67 programs). Not reviewed yet; the board is the
supervisor's.

**After the review's fixes** (X11–X15: X11 78cca19, X12 ae94227, X13
5ed1cf6, X14 1f932c0, X15 this text and the docs; every MINOR and NIT
fixed, "The review's fixes" above). The comparison rerun on the final
tree, main's klc (62e6b4b) against X's over the same programs: IR
without `-g` 0 differences in 1947 builds (1623 compiling; their
diagnostics identical too); main's 277 tests/fail programs the same
diagnostics but traits_review_b_formatter's, as above. The forms
checked against main one by one: the eleven `*Formatter` programs of
MINOR 6 (identical but the `Option<*Formatter>` function type, refused
by the governing rule's exception) and the root `atomic.kl` (identical).
tests/ir.sums: every recorded hash unchanged; added
fixes_review_trait_fns, fixes_review_formatter_pass. tests/fail
expectations changed: traits_bare_fn_value (the article, twice, and
`let e: i64 = E.m;` now the mismatch), traits_formatter_held (rewritten:
a function's and a function type's `*Formatter` result accepted again,
raw slices refused). Counts: `cargo test` 5721/5721 and 112 unit tests,
debug and release (5698 and 110 before the fixes); editors/vscode-test
62 + 13 unit, 53 end to end, all passing (the extension unchanged:
0.7.0; the language server's quick fixes changed). The board kits: not
rebuilt yet after the fixes (the supervisor's board run was using this
worktree's kits of X10).

**After the verification's fixes** (X16 7a3e19c, X17 c809e9f, X18
9fe8abc, X19 this text): the comparison rerun, main's klc against X's:
IR without `-g` 0 differences in 1947 builds (their diagnostics
identical), main's 277 tests/fail programs the same diagnostics but
traits_review_b_formatter's, as before (the marker event changes no IR
and no diagnostic). tests/ir.sums unchanged (no new run test). New:
tests/lsp/drop_fixes/views.kl, tests/fail/fixes_review_self_bound,
three unit tests (`quick_fix_self_trait_fn_bound`,
`automatic_traits_refused_type`, the applied-fix test's new program).
Counts: `cargo test` 5722/5722 and 114 unit tests, debug and release;
editors/vscode-test 62 + 13 unit, 53 end to end, all passing. The board kits rebuilt from 891741f and run on the board: Linux 646/646
normal and checked, the board's klc 89/89, bare metal 10/11 normal and
checked (reaction needs a person), board-check --boot 17 PASS; /usr/bin/klc
on the board updated. (An earlier run on X10's kits: Linux 642/642 normal
and checked, the board's klc 89/89, bare metal 10/11.) The verification of
X16-X18: N1-N3 fixed, N4 mostly; two NITs: R1 (a doc comment in borrow.rs)
fixed in X20; **R2 open**: klc doc's "Automatic" list is still wrong for a
type that holds a type klc refuses at its declaration (`struct A { e:
Ex<i64> }`, `Ex` growing without end), only in programs `klc build`
refuses. Merged 47933bd (2026-11-25).

## 27. Milestone A: automatic drop

The brief (OPEN_ITEMS.md §1e, Graham 2026-11-25; ~/.cache/kl-brief-a-design.md):
owners are dropped automatically at the end of their scope, as in Rust
(RAII), reversing milestone D's "no automatic free" and W's "never
automatic" (§25.18 WD7). Graham's decisions, fixed:

- **Always on**, for every program; no attribute to opt in.
- **`free` stays shallow**; `drop(x)` stays the deep early release.
- **Temporaries are dropped at the end of their statement** (Rust's rule).
- **`unsafe` code or C keeping a raw pointer into a local owner past its
  scope**: a **warning** where a drop follows such an escape, with a
  `forget(x)` quick fix; every program of the repository checked and
  fixed.
- **The governing rule**: every program whose owners are all moved
  (freed, dropped, returned, stored) on every path keeps its IR hash
  (tests/ir.sums); any other IR change must be an inserted drop fixing a
  leak, listed per program. The output and exit status of every program
  whose leak check is clean today stay the same. (Reworded after the core verification, decided by Claude, approved by Graham
  on 2026-11-26: the output and exit status stay the same for every program
  whose leak check is clean today *and* whose values with a user `Drop`
  are all moved or dropped explicitly. A `Drop` value never dropped on
  main now runs its `drop`, which is RAII's point; such a program's leak
  check can be clean, since the value may own no memory. None in the
  repository.)
- **The guide teaches RAII**: chapter 6 presents automatic drop first,
  with `free`/`drop`/`defer` as early release; other examples lose
  needless `free`s where that is clearer; the test programs keep theirs.
- Open choices are decided by Claude (the safest option, Rust's where it
  has one), marked "decided by Claude, for Graham to review" (§27.16).

This section is the design, written before the build (A0) for an
independent review. It answers the brief's nine questions, marked
**Q1**–**Q9** where they are answered, checks the supervisor's sketch
against the code (§27.2), and rests its numbers on a scan of every
program of the repository made for it (§27.7): a throwaway instrumented
klc (not committed; ~/.cache/kl-autodrop-tmp/scan, ~300 lines added to
borrow.rs and loans.rs of a copy of main) that put this design's drop
points into the borrow graph, ran the loan analysis with them and printed
the move state at each, and a checked run of every program of main's
suite recording its leak report. Nothing here is built yet.

**Revised after the independent design review** (A0b; ~/.cache/kl-autodrop-review/design-review.md:
2 BLOCKER, 2 MAJOR, 8 MINOR, 6 NIT). §27.17 lists each finding, its
answer and where the design changed, with the supervisor's rulings; the
scan was rerun with the review's rules modelled (§27.7). **One decision
departs from the letter of Graham's fixed list** and is marked for his
review rather than settled: AD3, the governing rule's second half read as
"inserted drops only" (about 48 leak-free programs change IR by drops
that fix nothing at run time, each listed, none changing behaviour). Graham approved
it, with every other decision of §27, on 2026-11-26.

### 27.1 What A adds, in one program

```kl
struct Entry { key: String, tags: [dyn]String }

fn entry(k: str) -> Entry {
    var e = Entry { key: format(k), tags: [] };
    append(&e.tags, format(k, "!"));
    e                                      // moved out: not dropped
}

fn longest(es: []const Entry) -> i64 {
    var best = 0;
    for i in 0..es.len {
        let t = format(es[i].key, "/", es[i].tags.len);  // a String
        if t.len > best { best = t.len; }
    }                                      // t dropped here, each pass
    best
}

fn main() {
    var es: [dyn]Entry = [];
    append(&es, entry("a"), entry("bb"));
    print(longest(es), "\n");              // 4
    print(format("n=", es.len), "\n");     // the String is dropped after the `;`
    var s = format("x");
    s = format("y");                       // the old "x" is dropped
    let k = take(&es[0].key);              // es[0].key is empty now
    print(k, " ", s, "\n");                // a y
}                                          // k, s, es dropped (reverse order),
                                           // es deep: each Entry, its key, tags
```

Run with `--leak-check`: `0 allocations outstanding`, with no `free` in
the program. `e` in `entry` is moved out on its only path, so nothing is
dropped there; `t` is dropped at the end of each pass of the loop; the
temporary `format(...)` lent to `print` is dropped at the end of its
statement; the assignment `s = ...` drops the old value; at the end of
`main` the three owners are dropped in reverse order of declaration, `es`
deeply (W's `drop`: each `Entry`, then its `key` and its `tags`, then the
array). Everything W's `drop(x)` does, a scope's end now does by itself:
`free`, `drop` and `defer` become ways to release *earlier*.

And for every program written before A whose owners are all moved on
every path (freed, dropped, returned, stored): the same program, the same
IR bytes; the scan finds 487 of the 558 programs of the repository that
compile are such programs (§27.7).

### 27.2 The sketch, checked against the code

The supervisor's sketch is right in its frame (drop at every exit,
reverse order, interleaved with `defer`s; a move cancels the drop; a move
on some paths only writes the empty value back and the exit's drop skips
an all-zero value; assignment drops the old value; temporaries at the
statement's end; partial moves drop the rest; views can't outlive the
drop; generic code per instance; D23's warning and X's fix obsolete).
What the code and the scan correct or add:

1. **"A move on every path emits nothing" is not enough for the
   governing rule.** With only that, 94 of the 558 programs would change
   IR, 70 of them leak-free at run time. Most of the rest are kept by
   three refinements whose only job is to see that a value is *empty*
   where the program never moved it (§27.4): what a `match` arm knows of
   the variant (a local matched, then left in another variant), values
   known empty (`[]`, `null`, `alloc`'s zeroed target, a place `take`
   emptied), and null tests (`while p != null` leaves `p` null). An
   error in them costs a leak, never a double free. Even so about 48
   leak-free programs change IR (drops on error paths their tests don't
   take, and drops of values that are empty at run time in ways no
   analysis sees): the governing rule's second half needs a category for
   them, each listed (§27.7, AD3).
2. **Assignment** drops the old value unless the place is moved *or known
   empty*: `n.next = head` right after `var n = alloc(Node)` is the
   corpus's commonest assignment of an owner, and drops nothing.
3. **A raw pointer made from an owner temporary** (`alloc(u8) as *raw u8`,
   tests/run/traits_drop.kl) must take the temporary's ownership (Rust's
   `Box::into_raw`): dropping the temporary at the statement's end would
   break a W test with a double free (§27.6, AD9).
4. **Partial moves out of a value whose type has a `Drop`** are accepted
   today (`let s = g.name;` with `impl Drop for G`); the `Drop` can't run
   on what is left, so A refuses them, Rust's E0509 (§27.3.9, AD8). The
   scan finds no program doing it.
5. **W's all-zero rule** holds for every owner type, so the empty value
   is a sound drop flag (§27.4); its one weak point, a live value whose
   bytes are all zero, is W's rule skipping that value's cleanup (not just
   a leak, as A0 said: the review's M1), which A warns about and checked
   builds report (§27.4.1).
6. **The drop as a use** refuses no program that compiles today (the
   scan: 0 of 558), and adds an error to 8 tests/fail programs; 6 of them
   duplicate an existing error (D4's for a returned view of a local,
   GuardEnd's for a guard's binding), which A doesn't repeat (§27.5).
7. **Top-level variables** aren't dropped, but assigning one drops the
   old value (§27.3.7).
8. **A program that makes an owner alias in `unsafe` code** gets a double
   free from A: tests/run/methods_receiver_forms.kl moves `b.items` out
   through a raw pointer (`r.into_items()`), then `b` is dropped at the
   end of `main`. The escape warning finds it; the fix is `forget(b)`
   (§27.6).
9. **The debug build's instance recheck** (§23.4) must leave drop plans
   out of its comparison: they are decided on the template, and an
   instance whose type owns nothing emits none (§27.8).

### 27.3 What is dropped, and when (Q1)

#### 27.3.1 What is dropped

An **owner** is what chapter 6 says: `box T`, `box []T`, `[dyn]T`,
`String`, a type with a user `Drop` (W), and any struct, tuple, enum or
array holding one (types.rs `owns`); in generic code a type parameter
without `Copy`, decided per instance (§27.8). Dropping one is W's deep
drop (§25.6): its `Drop` first unless its bytes are all zero, then its
parts in declaration order, each `String`, `[dyn]` and `box` freed,
nothing followed through a view or a raw pointer.

**Not dropped**: views (`*T`, `*const T`, `[]T`, `[]const T`, `str`),
raw pointers (`*raw T`, `[]raw T`), values of types that own nothing,
top-level variables (`let`, `var`, `shared`: Rust's statics), a value
given to `forget`, and anything alive when the program ends by a panic
(exit 101: Kl doesn't unwind), `os.exit` (Rust's `process::exit`) or a
`-> !` call that never returns. The leak checker still reports those.

#### 27.3.2 Drop points: scopes and every exit

Every local that holds an owner (`let`, `var`, a parameter, a `match`
or `if let`/`while let` binding by value, a hidden local of a
desugaring) is dropped where its scope ends, **on every way out of it**,
except the hidden locals that only give a temporary an address (the
receiver `self$T.f$` of a method called on a temporary, check.rs
`receiver_place`): those are temporaries (§27.3.5):

| Exit | What is dropped there |
|---|---|
| a block's end (falling through) | the block's locals |
| `return e`, the body's value | after `e` is evaluated (and moved out, if it is a local): every scope's locals, innermost first, then the parameters |
| `break` (with or without a value, labelled or not) | the scopes between it and the loop or labelled block it leaves |
| `continue` | the scopes between it and its loop (the body's locals: each pass) |
| `?` | as the `return` it is (check/option.rs desugars it to a `match` whose `None`/`Err` arm returns) |
| `let PAT = e else { ... }` | the `else` block must diverge: as its `return`/`break`/`continue`/panic |
| a `match` arm's end | the arm's by-value bindings (then a matched temporary's remainder, §27.3.5) |
| any of these from inside a statement | also the statement's temporaries made so far (§27.3.5) |
| a loop body's end | its locals, every pass |
| panic, `os.exit`, a `-> !` call | nothing |

Each `let` of an owner acts as if it were followed by `defer drop(x);`,
except that the drop is skipped where `x` was moved and a move of `x`
after it is allowed. So **the order** at an exit is the reverse of the
order of declaration, **interleaved with the block's `defer`s** by
position: a `defer` written after `let x` runs before `x` is dropped,
one written before it runs after. **Parameters** are dropped after the
body's locals, the last parameter first (Rust's order: they are in an
outer scope). `defer free(x)` stays exactly what it was: it frees `x`
when the block ends, and the automatic drop then finds `x` moved.

- **Shadowing** (`let s = ...; let s = ...;`): two locals; both are
  dropped at the end of the scope, the second first (Rust), not when the
  second is declared.
- **Loops**: a body's locals are dropped at the end of each pass, on
  `continue` and on `break`. A `let` run again in a loop therefore never
  overwrites a value that wasn't dropped or moved.
- **Labelled blocks** (`'a: { ... break 'a v; ... }`): `break 'a` leaves
  the scopes inside `'a`, dropping their locals.
- **Early `return` in nested blocks**: every enclosing scope's locals
  (each with its `defer`s), innermost first, then the parameters.
- **Returning an owner** moves it: `return s`, the body's value `s`, a
  field `return p.name` (a partial move: the rest of `p` is dropped).
- **`if let`, `while let`, `let ... else`, `?`** are `match`es (their
  desugarings in check.rs): their bindings are the arm's (dropped at its
  end, each pass for `while let`), and a matched local's or temporary's
  remainder follows §27.3.5.
- **A `let` with a pattern** (`let (a, b) = pair;`, `let Entry { key, ..
  } = e;`): its bindings are locals of the block, dropped at its end; `_`
  and `..` move nothing, so what they cover stays in the place (dropped
  with it) or, from a temporary, is dropped at the end of the `let`.

#### 27.3.3 Moves cancel the drop; partial moves drop the rest

What a scope's end drops is what is still there: a local moved on every
path to an exit is not dropped there, at no cost; one moved on some
paths only is dropped through the empty value (§27.4). After a **partial
move** the rest is dropped, part by part, as in Rust:

- a struct or tuple (`let k = e.key;`): each field that is still held, in
  declaration order;
- a box (`let next = p.next;`): the box's target's held fields, then the
  box's block (shallow, as `free(p)`); a null box is nothing;
- an enum: the live variant's held payload, after a test of the tag;
- `[N]T`, `[dyn]T`, `box []T`, `String`, a type parameter, a type with a
  `Drop`: never partly moved (Kl moves nothing out of an element, and
  E0509 below), so dropped whole or not at all.

`free(p)` of a partly moved `p` means what it meant: the one block `p`
owns is freed and `p` is moved; what `p`'s target still holds is *not*
dropped (`free` stays shallow, Graham), so it leaks, as today. `drop(p)`
of a partly moved `p` stays an error (W); letting `p` go out of scope
drops the rest.

#### 27.3.4 Assignment drops the old value

`place = v` evaluates `v`, works out the place, **stores `v` and then
drops the old value** (taken out first into a temporary), for every
place form: a local `x = v`, a field `s.f = v`, an element `xs[i] = v`,
through a pointer `*p = v`, `p.f = v` (a `*T` or a box), a top-level
variable `G = v`. Rust drops the old value in place and then writes;
writing first means the place never holds a dropped value while a
`Drop` runs (AD4). The old value isn't dropped when the place is:

- moved on every path (`x = v` after `free(x)`): nothing;
- moved on some paths: dropped through the empty value (§27.4);
- known empty (§27.4): `take`n since, an `alloc`'s zeroed target never
  written (`n.next = head` after `var n = alloc(Node)`), or given an empty
  value (`[]`, `null`, a variant or struct literal whose owners are
  empty) and not written since.

A place reached through a view, an element or a top-level variable can't
be moved out of (milestone D: `take`, `swap`), so its old value is
dropped unless known empty. `swap(&a, &b)` exchanges two values and
drops nothing; `take(&p)` leaves the empty value (nothing to drop) and
its result is an ordinary value (a temporary, or moved into a `let`).
`append(&xs, v)` moves `v` in. Compound assignment (`+=`) is for
numbers. A union's fields own nothing.

#### 27.3.5 Temporaries

A **temporary** is the value of an expression that isn't a place (a
call's result, a literal, `format(...)`, `take(...)`, `clone(...)`,
`alloc(...)`, a block, `if` or `match` giving a value). One that owns
something and isn't moved into a place (a `let`, an assignment, an
argument by value, `return`, a literal's field, `append`, `free`, `drop`,
`forget`) is dropped at the end of its **temporary scope**, in the
reverse order of creation, Rust 2024's scopes (AD5):

- the enclosing **statement** (an expression statement, a `let`, an
  assignment, a deferred statement when it runs);
- an **`if` or `while` condition**, and the right operand of `&&`/`||`:
  dropped right after it is evaluated (each pass for `while`);
- a **block's tail expression**: after the block's value is taken,
  before the block's locals (Rust 2024);
- a **`match` arm's body**;
- a **`match` guard**: dropped right after the guard, whether it passed
  or not (the review's B2: Rust's rule; the guard runs only when its arm
  is tried, so its temporaries can't be the statement's).

**Every temporary's creation dominates every drop point of its scope**
(each scope is evaluated straight through, apart from exits out of it):
the only conditionally evaluated sub-expressions are `if`/`else`
branches (blocks), arm bodies, guards, the right operands of `&&`/`||`,
`while` conditions (each pass) and `wait ... else` blocks, and each is a
scope of its own; an `assert`'s message is built only on its failing
path, which panics. drops.rs asserts it ("klc bug: a temporary dropped
where it may not have been made"), so no plan ever drops a slot that
holds no value or last pass's.

**A method's temporary receiver** (`make().label()`, `format(x).len()`):
check.rs gives it a hidden local (`{ let self$Rec.label$ = make();
Rec.label(&self$Rec.label$) }`) so that the method gets an address; that
local is a temporary of the enclosing temporary scope, not of the hidden
block (the review's M2): `print(make("one").label(), "\n")` is accepted,
its String dropped at the `;`, and in `show(make("two").label(),
make("x").count())` the two are dropped at the `;` in reverse order, as
in Rust; `let w = make("three").label();` followed by a use of `w` is the
E0716 error (not extended: a call).

**Owners in flight** (the review's m2): a value evaluated as a by-value
operand (a call's argument, a literal's field, `append`'s values, an
assignment's value, a `return` or `break` value) is a temporary of its
statement from its evaluation until the operation consumes it. The
consumption moves it (plan: nothing on the normal path); an exit taken in
between (`make_entry(format(a), read_tags(b)?)`, `Entry { key: format(a),
tags: read_tags(b)? }`) drops it (`Whole`, no write-back).

Temporary scopes are on the same stack as blocks: a `return`, `?`,
`break` or `continue` from the middle of a statement (`let n =
f(format(x))?;`) drops the statement's temporaries made so far, innermost
scope first; one not made yet on that path isn't held, so it isn't
dropped (the analysis of §27.4 follows temporaries as it follows
locals).

Which expressions make one, concretely: a call's ignored result
(`make();`, the idiom `take(&slot);` for "empty this slot"), an owner
lent where a view is expected (`print(format(...))`, `shout(format(x))`,
`s == format(...)`, `format(...).len`, `make().len()`), a field or
element read from one (`make().count`, `make()[0]`; a field *moved* out,
`let n = make().name`, is a partial move: the rest is dropped), a slice
of one, `for x in make_list()` (the loop is the statement), a struct,
tuple, array or variant literal lent or unused (`show(&Pair { a:
format(x), n: 1 })` is refused as `&` of a temporary, but `print(Pair {
a: format(x), n: 1 })` lends one), and a `match` on one (below). `[]`, `null` and other empty values own nothing:
no drop, no code.

A **matched temporary** (`match make() { ... }`, `if let Some(x) = f()`,
`f()?`): each arm moves the parts its pattern binds by value; the
**remainder** (the live variant's owning parts no binding took) is
dropped at the end of the arm, after the arm's bindings. Which variant is
live is known from the arm's pattern, or for `_` from the earlier arms
without a guard (after `Some(x) =>`, a `_` arm has a `None`, which owns
nothing). So `match f() { Ok(v) => ..., Err(e) => ... }` and `f()?` drop
nothing, and `if let Some(x) = f() { ... } else { ... }` drops nothing in
the `else` either.

**Lifetime extension** (Rust's, narrow, AD6): when a `let` with a view
type is initialized by lending a temporary that owns something (the
implicit borrow `let w: str = format(...)`, `&`, a slice, a field or an
element of one, directly, inside a tuple literal or as a block's tail),
the temporary lives to the end of the `let`'s block, as a hidden local
declared just before it (check.rs makes it, so the rest of klc sees an
ordinary local). Through a call it isn't extended (`let w =
first_word(format(...))`: the String is dropped at the `;`, and using `w`
later is an error, Rust's E0716, with the help "keep it in a variable").
No program of the repository needs either (the scan: no conflict).

**`let _ = e`** binds nothing, as in Rust (AD7): `e` is evaluated as
before (`let _ = Timer.count;` still reads the register); a place of an
owning type isn't moved (today `let _ = x` moves `x` into a hidden local;
no program of the repository writes that); any other value is a
temporary, dropped at the end of the statement. **A value that owns
nothing keeps today's lowering** (the store into the hidden `_` slot), so
run/print_os_error.kl (`let _ = f.close();`, a `Result<(), os.Error>`,
which owns nothing), hw/mock_uart_timing.kl and hw/mock_devices.kl
(register reads) keep their IR.

**A raw pointer made from an owner temporary** (`alloc(u8) as *raw u8`)
takes its ownership: the temporary isn't dropped (Rust's
`Box::into_raw`); see §27.6.

#### 27.3.6 `match` bindings by value

`match` on a place the function owns moves the owners its patterns bind
by value into the arm's bindings (milestone D): a partial move of the
place on that arm. The bindings are the arm's locals, dropped at its end
unless moved. What the place still holds is dropped with it at its own
scope's end, and the arm tells which variant is live: in an arm whose
pattern is a variant (or whose earlier unguarded arms cover the others),
the other variants' payloads aren't there, so nothing of theirs is
dropped. `match opt { Some(s) => free(s), None => {} }` leaves `opt`
with nothing to drop on either path: no code. Through a view (`match
*e`), bindings are views: nothing moves and nothing is dropped.

A `match` with a guard binds owners on loan to the guard (milestone D):
a guard that fails drops nothing (the value is still the place's, and
the next arm binds it again); the bindings move when the arm is taken,
and are dropped at its end.

#### 27.3.7 Globals, handlers, C, boxes, arrays

- **Top-level variables** are never dropped (Rust's statics); `--leak-check`
  reports what they hold at exit, as today. Assigning one drops the old
  value (§27.3.4: `next = alloc(Point)` in run/globals.kl frees the
  previous point).
- **`every` and interrupt handlers** can't use the heap (chapter 18). An
  automatic drop that may free memory (a type that owns heap memory, as
  for `drop`, §25.11) in a handler or a function it reaches is refused
  like a `drop` there ("`every` handler drops `s` (a String) here, at the
  end of its block, and that frees memory", noting the drop's place and
  helping with `forget` or moving it out). Drops the analysis removed
  (moved or known empty) don't count, so a handler matching an empty
  `Option<String>` is fine. Checked after the drops are worked out,
  beside `handler_drops` (check.rs), per instance. An automatic drop of a
  type with a user `Drop` (W's `Tok`, which frees nothing) is a call of
  that `impl`'s `drop` for the handler rules, as `drop(x)` is: the
  reachability walk of §25.11 gets an edge to it from every plan that may
  reach the type (the review's m1).
- **C** (`extern fn`, `export fn`): no owner crosses (milestone F's table:
  owners can't be a C function's parameter or result), so ownership at
  the boundary doesn't change. A raw pointer made from a Kl owner and
  given to C is the escape of §27.6. Memory C allocated must never become
  a Kl owner (`c.malloc(n) as box T` in `unsafe`): its automatic drop
  would give it to Kl's `free` (a checked build panics, "free of memory
  that was not allocated"); keep it raw and give it back with `c.free`
  (chapter 15 says so).
- **A box of a value with a `Drop`**: the target's `Drop` (unless zero),
  its parts, then the block (W's helper, unchanged).
- **Arrays `[N]T` of owners**: element 0 first (W's helper); never partly
  moved (elements move only by `take`/`swap`, which leave values).

#### 27.3.8 Generic code

A local, parameter or binding whose type holds a type parameter `T`
without `Copy` is an owner in the checks (as today, §23.4) and gets drop
points like any owner. Each instance then drops what its type needs:
`pick<String>` drops the String it doesn't return; `pick<i64>` has no
code at all (§27.8). U's D23 warning ("`a` (a `T`) is dropped here
without being moved", "this value ... is discarded", "... is overwritten
without being moved") and X's `drop(x);` quick fix are gone: the value
is dropped (§27.9).

#### 27.3.9 Types with a `Drop`: no moving out (E0509)

Moving a part out of a value whose type has a user `Drop` (a field, a
payload, by a `let`, a `match` binding by value, an argument) is refused,
as in Rust, because the `Drop` runs on the whole value when it is
dropped and can't run on what is left:

```text error
error: cannot move `g.name` out of `g`: `G` has a `Drop`, which runs on the whole `G` when `g` is dropped
= help: take it out with `take(&g.name)`, which leaves the empty value for the `Drop` to see, or `swap` it
```

`take` and `swap` of its fields stay fine (a `var`), as does binding
views (`match *(&g)`). Kl accepts such moves today (checked with a small
program, and the review's p/e1.kl); the rerun scan models the rule (a
move of a field whose base has a `Drop`, a by-value binding below a
`Drop` type, from a place or a temporary) and finds no program of the
repository doing it; the build confirms it (a new error on an accepted
program would break the governing rule's "same behaviour").

### 27.4 How a move cancels a drop: elaboration, and the empty value as the flag (Q2)

**The analysis.** A forward dataflow over borrow.rs's control flow graph
(the one `Moves` uses), with the drop points of §27.3 added as events
(§27.5), tracks for each path (a local or a temporary, its fields, a
box's target, a variant's payload, as `Moves` does) two flags: **held**
(on some path to here it holds a value that may own memory) and
**moved** (on some path to here it was moved out). `Moves` stays as it is,
so no error of today's changes; this is a second analysis beside it
(drops.rs, §27.8).

| Event | Effect |
|---|---|
| `let`, assignment, binding, parameter (`Init`) | held, not moved; an **empty value** (`[]`, `null`, a variant, struct, tuple or array literal whose owning parts are empty, `[null; n]`) is neither |
| a move (`let y = x`, an argument, `free`, `drop`, `forget`, a binding by value, `return`) | moved, not held (the path and its parts) |
| `take(&p)` (`Ev::Emptied`) | neither: the place holds the empty value |
| `alloc(T)` into `x` | `x` held, `*x`'s parts neither (zeroed memory) |
| a write that may fill a place (`append`, `swap`, a writable view of it given to a call, an atomic) | held |
| a drop event (§27.5), once its plan has run | neither (dropped): a `let` in a loop starts each pass from here, so a `continue` before it drops nothing of the last pass |
| a `match` arm on a local, for each variant the arm rules out | that variant's payloads: neither |
| the true edge of `p == null` (false edge of `p != null`), as an `if` or `while` condition, `p` a box | `p`: neither |
| a join | each flag is the union |

At a drop point, the **plan** for a path `p` of type `T`:

- not held on any path: **nothing** (moved on every path, or empty);
- held and never moved, its parts alike: **whole** (W's helper: `drop`);
- held on some paths and moved on others, with its parts alike: **whole,
  dynamic**: every move of `p` (or of a path containing it) that can reach
  this drop with `p` still moved writes the empty value back into `p`;
- parts in different states: **parts**, recursively: a struct's or
  tuple's fields; a box's target's parts and then the block (after a
  null test); an enum's variants (a switch on the tag, each live
  variant's payloads); unsplittable types (above) are whole or nothing.
  The recursion applies the same three cases at each part, so a part held
  on some paths and moved on others is **whole, dynamic** at that part,
  with the write-back into that part (the review's n4).
- a temporary not made on every path to its drop point can't happen
  (§27.3.5's dominance); drops.rs asserts it rather than giving such a
  path a plan (the review's B2).

Each drop point gets its own plans (Rust's drop elaboration): a
parameter freed on one path and returned early on another is dropped
only at that `return`, with no write-back anywhere.

**The empty value as the drop flag.** Rust keeps a hidden boolean per
maybe-moved path, set at initialization, cleared at a move, tested at the
drop. Kl doesn't need one: every type has a zero value, the zero value of
every owner drops to nothing (a null box, a `[]` or empty String whose
data pointer is null: `kl_free(null)` does nothing), and W's rule skips a
`Drop` on a value whose bytes are all zero. So a move whose path is
dropped dynamically writes the empty value back, as `take` does, and the
drop needs no test of its own: W's helper already makes the zero value a
no-op. Why it is sound:

1. **Nothing safe sees the empty value.** A moved path can't be read
   (`Moves`), and a move conflicts with any live view of the place
   (loans.rs), so no view of it is in use when it is overwritten; a
   deferred statement can't use a moved value (existing error). Only a
   raw pointer in `unsafe` code can look, and it then sees the empty value
   instead of a stale copy of an owner it no longer owns, which is
   strictly safer.
2. **Every place moved out of is writable memory the function owns**: a
   local's or a temporary's slot (also a `let`'s: the compiler writes it),
   or a box's target reached from one. Kl moves nothing out of a view, an
   element or a global (milestone D), so a write-back never goes through
   a view.
3. **A new value is written over it** by the next `let` or assignment, so
   the empty value never meets a live value.
4. **A user `Drop` is never run twice**: the moved-out place is all zero,
   which W's helper skips. The one way a `Drop` is skipped wrongly is
   W's: a *live* value whose bytes are all zero (`Fd { fd: 0 }` without a
   liveness field, an enum's payload-free first variant `Lock.Held`, a
   guard that saved a 0). That is **a skipped cleanup** (a lock not
   released, a counter not restored, an interrupt mask not put back, a
   descriptor not closed), not merely a leak, as the first version of
   this section said (the review's M1, n6); write-backs add no new case
   (a moved-out place is never live). Under automatic drop such values
   are dropped at every `}`, so A adds a compile-time warning and a
   checked-build report for them (§27.4.1); W's rule itself stays
   (WD7, approved by Graham), and Rust's semantics (a live flag per
   value) is left for a later milestone (§27.15).

Cost: one store of the type's zero value at each such move (8 to 24
bytes for the usual owners; for a large type, such as a `[64]String`, a
`memset` of its whole size, where Rust's flag is one byte); no extra
slot, and no test at the drop beyond what W's helper already does (its
null tests, and for a type with a `Drop` a comparison of the whole value
with zero), where Rust's flags cost a slot, a store at each
initialization and each move, and a branch at the drop. It works for
parts as well as for whole locals (Rust needs a flag per path). For the
usual owners it is cheaper than a flag; for large ones dearer (the
review's n1).

**IR consequence.** The write-backs are emitted only at moves that reach
a dynamic drop; a program whose owners are all moved on every path has no
dynamic drop, so no write-back, no drop, and its IR is unchanged. A
program with a dynamic drop leaked on some path before (or holds an
empty value there at run time), so its IR changes anyway, listed.

**The refinements are only for IR.** The empty-value, variant and
null-test rows make the analysis see that a value needs no drop where the
program already released it by hand. They decide only whether a drop is
*left out*; a wrong answer leaves out a drop of a value that wasn't
empty, which is a leak (what Kl had before A), never a double free or a
use after free. So they can be as simple as the corpus needs, and the
build measures what each one keeps unchanged (§27.7).

What the analysis can't see is reported, not guessed: `x.len == 0` is
*not* treated as empty (a `[dyn]` with no elements may have capacity, and
`alloc([]T, 0)` allocates a block), and an `unsafe` write through a raw
pointer is not followed (a leak at worst).

#### 27.4.1 Live values that are all zero (the review's M1)

W's rule (a `Drop` never runs on an all-zero value) stays, so A makes
the skipped cleanup visible where the compiler can see it:

**A warning at each literal that can make a live all-zero value of a
type with a user `Drop`.** The test, precise: a literal (a struct or
tuple-struct literal `T { ... }`, a variant `E.V` or `E.V(...)`) of a
type `T` whose `impl Drop` exists, in each instance the program makes,
warns unless one of its fields (payload values) is **non-zero while
live**:

- a constant that isn't zero (`true`, a non-zero integer or `f64`
  literal, a variant of a C-like enum whose discriminant isn't 0, a
  non-empty string literal in a `str` field);
- or a value of a type that is never all zero while live: a C-like enum
  without a variant of discriminant 0; a struct, tuple or array holding
  such a field; a type with a user `Drop` none of whose literals in the
  program warn (so `Outer { t: Tok { id: 1 }, ... }` is fine because
  every `Tok` literal sets `id` to a non-zero constant), the test applied
  recursively (a cycle counts as "may be zero").

A variant of an enum whose tag isn't 0 is never all zero (its tag), so
for enums only the variant whose tag is 0 can warn (`Lock.Held` when
`Held` is first). Values made by `alloc`, `take`, a write-back or `[]`
are the empty value, not live, and aren't literals: no warning.

```text warning
warning: this `Indent` can be all zero while it is live, and a `drop` never runs on an all-zero value
note: `Indent` has a `Drop` (here), which then wouldn't run (when `DEPTH` is 0)
= help: give `Indent` a field that is non-zero in every value you make (`live: bool`, `true` in each literal), or, for an enum, put a variant that is never live first; if an all-zero `Indent` is meant to be "not live", say so with `#[allow(all_zero_drop)]` on the type
```

It is given after monomorphization (per instance: `Guard<Tok>` is fine
when `Tok`'s literals are; `Guard<i64> { v: n }` warns), once per
literal. `#[allow(all_zero_drop)]` on the struct or enum (Rust's spelling
of lint control; attrs.rs's first `allow`) silences it for the type.

**What it fires on in the repository** (a script over every `impl Drop`
and its literals, ~/.cache/kl-autodrop-tmp/zero2.py; the build lists them
exactly): tests/run/traits_drop.kl (`Token { id: n }` in `token`),
traits_review_a_clone_drop.kl (`Token { n: ... }`),
traits_review_a_nested_drop.kl (`Slot.Empty`, the test of exactly this
rule), traits_review_a_zero_padding.kl (`T { ... }`, the padding test),
traits_tour.kl (`Named { name: ..., tags: [] }`),
tests/debug/traits_review_d (`Holder`) and tests/lsp/traits_review_c
(`Holder`): 7 programs, which gain the warning in their expectations
(`// warning:` lines; the lsp and debug sessions ignore warnings), or
`#[allow(all_zero_drop)]` where the zero value is meant not to be live
(`Token`, `Slot`). The guide's `Conn` examples (chapters 6 and 11) don't
warn (`id: 1`, `open: true`). Programs with errors stop before
monomorphization, so no tests/fail output changes.

**A checked-build report at the drop.** In a `--checked` build, each
automatically dropped local, parameter, binding or temporary whose own
type has a user `Drop` gets a hidden live flag (an `i1` slot): set at
every initialization (a `let`, an assignment, a binding, a parameter's
entry), cleared at a move (with or without a write-back), a
`take(&x)` of it and `forget(x)`. At its automatic drop, if the flag is
set and the value is all zero (W's `gen_zero` test), the runtime reports,
once per site, on standard error and goes on:

```text stderr
klc checked: a live `Lock` is all zero at prog.kl:12:1 (dropping `l` at the end of its block), so its `drop` doesn't run
```

(klrt.c `kl_zero_drop(loc, name)`, checked builds only, so no IR that
tests/ir.sums records changes; the run tests' checked runs allow it only
where a `// stderr:` line expects it). Parts of a larger value (a
`Drop` field of a struct) aren't flagged: the flag follows what the
program names. This catches the run-time cases the warning can't see
(`Indent { prev: DEPTH }` when `DEPTH` is 0).

### 27.5 Views and drops: the loan analysis (Q3)

A drop is an access: it frees what the place owns. borrow.rs's graph gets
a **drop event** at each drop point of §27.3 (a local's scope end on each
exit, a parameter at the function's exits, a binding at its arm's end, a
temporary at its scope's end, the old value at an assignment), emitted
for every owner local whatever its move state, and loans.rs treats it as
a **deep write** of the place: a conflict with every live loan of the
place, a prefix or an extension of it (§9.4's rules, as a `free`'s).
Moves don't care (a drop event is no use of a moved path), and a drop of
a moved place conflicts with nothing because no view of a moved place can
be live.

**A drop that may run a user `Drop` is also a call** (the review's B1).
A `Drop` is arbitrary code: it can grow or free what a top-level variable
owns. So, right after the deep write, a drop event whose type may run a
user `Drop` (types.rs `runs_user(&[Drop], t)`: the type or a part has
one; a type parameter whenever the program has an `impl Drop`, as for
`drop(x)`, borrow.rs `H::Drop`) is followed by an `Ev::Call` naming it,
so §9.4's rule "a view of a top-level variable's heap memory can't be in
use across a call" applies at block ends, exits, assignments, a
temporary's `;` and an arm's end exactly as at `drop(x)`:

```text error
error: a view of `LOG`, a top-level variable that owns memory, is in use across the `impl Drop for Guard` that dropping `g` runs here, at the end of its block
note: the view is taken here
note: and used here, after the call
```

(The review's p/g2.kl: `let first = &LOG[0]; { let g = Guard { id: 7
}; } ... print(*first)`, with a `Drop` that appends to `LOG`.) The same
call is what the handler rules see (§27.3.7).

```text error
error: `s` is dropped here, at the end of its block, while a view of it is in use
note: the view is taken here
note: and used here, later
= help: a view can't outlive what it views: declare `s` in the block where the view is used, or copy out what you need
```

For a temporary: "this temporary (a `String`) is dropped at the end of
the statement while a view of it is in use", help "keep it in a variable
(`let s = ...;`) and use a view of that" (Rust's E0716). For a binding:
"... at the end of its `match` arm". At a `return` or the body's value, a
conflict between a local's drop and the returned view is left to D4's
error ("returns a view of `s`, a local variable"), which already refuses
it, and one with a guard's binding to GuardEnd's: one error, not two.

**What it refuses that is accepted today.** §9.8's known limitation "a
view of a block's local may be used after the block (memory-safe: the
slot lives until the function returns)" ends for owners: the slot still
lives, but what it owned is freed at the block's end. The cases: a view
of an inner block's owner used after the block; a view of a temporary
used after its statement (not extended); a view of an arm's binding used
after the arm (`let w: str = match o { Some(s) => s, None => "" }`). A
view of an owned parameter can't be returned (D4 refuses it already), and
no struct can keep a view (§9.2). A view of a non-owner local after its
block stays a known limitation (nothing is freed).

**The scan** (rerun for A0b with the review's rules: the drop as a deep
write and, for a type that may run a user `Drop`, a call; temporary
scopes for conditions, lazy operands, guards and arm bodies; receivers
as temporaries; discarded and read-only owner temporaries as drops;
lifetime extension not modelled, so the count is an upper bound; E0509;
the handler rule): **no program of the repository that compiles today is
refused** (0 of 558: tests/run, tests/hw, tests/debug, tests/checked,
examples, the guide's programs), no program moves out of a `Drop` type,
and no function a handler reaches drops a heap owner it may hold. Its
klc refuses the review's p/g2.kl (B1) and the third line of p/h1.kl
(M2), and accepts p/h1.kl's first two. The fail tests: 8 of the 283 tests/fail
programs gain an error. 4 are D4's duplicates above (bytes_str_loans,
main_result_view, tuple_ownership, traits_review_b_names_views: a
function returning a view of its own String), 2 duplicate the guard's
existing error (review2_gd1, review2_gd2: a view of a guard's binding
kept past the guard, which GuardEnd reports), and A reports neither
again (a loan already reported by D4 or GuardEnd isn't reported at a
drop); 1 is a temporary viewed by a `var` that lifetime extension makes
valid (methods_hidden_names: `var keep: *const i64 = &Bag.mk(0).items[0];`,
its expected errors unchanged then); and 1 is a new error on a program
refused for something else already (review2_dr3: a box of an inner block
viewed after the block): its expected output gains it. The guide's `kl
fail` examples: no change.

### 27.6 Raw pointers, C and `forget` (Q4)

**`forget(x)`** (Rust's `std::mem::forget`): a built-in function that
takes any value by move and does nothing with it, so it is never dropped:

```kl fragment
fn forget<T>(x: T)
```

- `x` moves as any argument by value (a moved or partly moved `x` can't
  be given); `defer forget(x)` works as `defer drop(x)` does.
- Of a view: an error, "`forget` gives up an owner without dropping it,
  and a view owns nothing"; of a raw pointer: an error, "a raw pointer is
  never dropped: there is nothing to forget" (W's rules for `drop`). Of a
  type that owns nothing and has no `Drop`, outside generic code: W's
  warning, "`forget` of an `i64` does nothing"; in generic code, nothing
  for such an instance.
- It resolves like `drop` (§25.6): a local, parameter, item, import,
  device or module named `forget` hides it (no program of the repository
  has one). `forget` as a value is an error, as `drop` as a value is.
- No heap use: fine in handlers. No code: the move alone (and a
  write-back if a drop of the place is dynamic).

**What an escape is.** A raw pointer made from a local owner `x` (a
`let`, `var` or parameter that owns), from a part of it, from what it
owns, or from a view of any of these: `x as *raw T`, `x as []raw T`,
`&x.f as *raw T`, `x[a..b] as []raw T`, `&x[i] as *raw T`, `s[..] as
[]raw u8`, and `v as *raw T` where the view `v` borrows `x` (the loans
say which locals a view's loans are rooted at, at that point). Views
given to C don't count: a C function may keep a view only during the call
(chapter 15's contract). **The warning** is given at each automatic drop
of `x` (a scope's end, a `return`, `break` or `continue` leaving it, an
assignment dropping its old value) that has a plan (not moved, not known
empty) and that an escape of `x` may reach (a dataflow beside the drops',
reset by a new value of `x`):

```text warning
warning: `buf` is dropped here, freeing the memory a raw pointer was made from
note: the raw pointer is made here
= help: if anything still uses that pointer after this (C code, a structure of raw pointers), keep the memory alive with `forget(buf)`; if nothing does, say so with `drop(buf)` before this point
```

Quick fixes: "insert `forget(buf);`" and "insert `drop(buf);`", before
the closing brace, the `return`/`break`/`continue`, or the assignment,
only where it compiles as written (X's rules for the `drop(x);` fix,
§26.1, reused: `buf` surely holds a value on every way there, no
`defer` reads it, the name is the local's, a body without a value, and
loans.rs `allowed_moves` agrees). An explicit `drop`, `free` or `forget`
moves `buf`, so the warning is gone. The warning follows the local the
pointer was made from, not where its value moves afterwards (a lint:
`unsafe` code is still the programmer's to get right, and a checked
build catches the use after free at run time).

**Through a function** (the review's m4): a function that returns a raw
pointer (or a value holding one) made from a view parameter (`fn
ptr_of(b: []const u8) -> *raw u8 { &b[0] as *raw u8 }`, C wrappers) has
a summary beside `sources_of`, `raw_sources_of(func)`: the view
parameters its raw result may be derived from, worked out from its body
(a raw value made from a view whose loans are rooted at that parameter,
or returned by such a call, transitively; for an `extern fn`, every view
parameter). A call of it is an escape of what those arguments view, in
the caller. A copy of an owner read through a raw pointer
(`unsafe { *r }` or `(*r).f` of an owning type, Rust's `ptr::read`) is
an alias the warning can't follow when `r` didn't come from a local the
function owns; the guide names it beside `as box T` (below).

**A raw pointer made from an owner temporary** takes its ownership: the
temporary isn't dropped (`Box::into_raw`), and `unsafe { free(raw) }` or a
`Drop` of a holder frees it, as tests/run/traits_drop.kl does
(`alloc(u8) as *raw u8` into a `CBuf` whose `Drop` frees it). A raw
pointer made from a *view* of a temporary (`format(x)[..] as []raw u8`)
is fine within the statement (given to a C call there); kept beyond it
(a `let`, an assignment, a field), it is a warning: "this temporary is
dropped at the end of the statement, and the raw pointer made from it
would point at freed memory", help "keep the value in a variable".

**Owners made from raw pointers** (`r as box T`, `unsafe { *r }` or
`(*r).f` of an owning type) are owners like any other and are dropped at their scope's
end: the conversion means "this now owns the memory". No warning (it is
the purpose of the conversion, e.g. taking a node back from a list of
raw pointers); the guide says that a value made so that doesn't own its
memory must be `forget`ed, and that C's memory never becomes a Kl owner.

**The repository's programs it fires on** (the scan, which saw the
direct forms; the build lists the rest): tests/run/methods_receiver_forms.kl
(`b` after `r.into_items()` moved `b.items` out through a raw pointer: a
double free under A without `forget(b)`), tests/checked/paths.kl (three
`box Holder`s turned raw, in cases 24-26), run/checked_free_middle.kl,
checked_each_shrink.kl and checked_print_top_string.kl (each panics in
its checked build before the drop). And the programs that make an owner alias in `unsafe` code
(`keep as box T` after `free`, to test a checked build): checked_print_freed,
checked_print_seq, checked_print_top_string, traits_review_b_checked_panic,
traits_review_b_checked_unwrap, ffi_checked_free_c. Each gets `forget`
where its alias (or the original) would otherwise be dropped, so it means
the same in a normal build as in the checked build it is written for;
those that panic first keep their output either way.

### 27.7 Compatibility: which programs change (Q5)

**The method** (the scan for this design; the build repeats it exactly).
Every program of the repository: tests/run (files and directories),
tests/hw, tests/debug, tests/checked, examples, the guide's programs
(tests/guide extracts them), and lib/ as the programs use it.

1. *Today's leaks*: each program run as main's checked build at -O0 on
   x86 (what `cargo test` runs), its leak report recorded
   (~/.cache/kl-autodrop-tmp/leaks-main.txt): of 543 runs, 507 report 0
   outstanding (65 of them end in a deliberate panic); 17 leak because
   they panic (no unwinding: their values are never dropped, before A or
   after); 7 report nothing (a program ending in C's `exit`, and lines
   lost to the parallel runs); 12 leak without panicking
   (block_value_ap1, fb2, fb3, fb4, extern_never,
   fixes_review_formatter_pass, leak_report, os_exit, ranges_step,
   range_values, traits_prelude, and the guide's leak-checker example).
2. *Drop points*: for each function, the move state at each drop point
   (§27.3) from the instrumented klc; a program "gets drops" if any drop
   point, write-back or temporary drop has a plan.
3. *The build's check* (step A8): main's klc and A's on every program and
   target, as X did: IR without `-g` identical, or different and listed
   with the drops `KLC_DUMP_DROPS=1` prints (§27.8); every program's
   output and exit status identical where its leak report was 0 on main;
   leak reports never higher anywhere; tests/fail outputs as §27.5 and
   §27.9 list.

**What the counts include** (the review's m5): the rerun scan for A0b
models the drop points of §27.3 (scope ends on every exit, parameters,
arm bindings, temporaries of every temporary scope including guards,
receivers as temporaries, read-only and discarded owner temporaries,
assignments' old values), the drop as a deep write and as a call, E0509
and the handler rule; not lifetime extension (it can only accept more)
and not owners in flight at an early exit (m2: they add drops, never
refusals; a few programs may move from "identical" to "gets drops", the
build counts them). The classification below uses the refinements of
§27.4 as heuristics over the scan's output; the numbers didn't change
from A0's scan.

**The estimate.** 634 programs; 76 don't compile by design (72 guide
`kl fail` examples, 4 C libraries built with `--lib`). Of the 558 that
do:

| Kind | Programs | IR |
|---|---|---|
| every owner moved on every path, no candidate drop at all | 464 | identical |
| the refinements of §27.4 find each candidate empty or dead (a `match` arm's variant 9, `alloc`'s zeroed target 5, a `match` temporary's remainder 8, an empty initializer 2, a null test 2; some programs need two) | 23 | identical |
| gets drops | 71 | changes, listed |

The 71 (heuristic grouping; the build lists each drop):

- **19 leak today** (10 without panicking, 9 that panic later): their
  drops fix leaks, and their leak reports go down. Two have the report in
  their expectations: tests/run/leak_report.kl (2 outstanding) and the
  guide's leak-checker example; both are rewritten to leak through
  `forget` (they test the report, which needs a leak; AD28).
- **About 12 drop on paths their tests don't take**: an `os.File`, a
  String or a box held at a `?` or an early `return` (os_files with 38
  such drop points, os_file_empty, os_leak_file, os_permission, os_pipe,
  option_owners, the guide's chapter 13 log example, command_dispatch,
  let_patterns, print_values, tree, unwrap_through_view): real leaks on
  the error paths, fixed.
- **About 4 drop temporaries** the run never fills (`f().is_none()` on a
  `None`, `os.create(name).is_err()` on an `Err`, a `let ... else`
  remainder): leaks on other inputs, fixed.
- **About 25 drop values that are empty at run time** in ways the
  analysis doesn't see: a write through a view or an element into a place
  the program emptied elsewhere (`*e = Expr.Num(n)`, `self.items = rest`
  after the method took them, `l.tail.next = n` through a raw pointer),
  a top-level variable assigned (`next = alloc(Point)`, whose old value is
  null), a box walked to null in a way other than `while p != null`, an
  array whose elements were all `take`n, a generic template whose
  instances may all be scalars (those then stay identical: the scan saw
  templates). Each such drop is a call that does nothing at run time.
- **6 drop values only after a panic** that always comes first
  (alloc_len_panic, oom_panic, generics_option, and the checked programs
  with an owner alias: checked_print_freed, checked_print_seq,
  traits_review_b_checked_unwrap): the call is never reached.
- **1 has a real double free under A**, which the escape warning reports
  and `forget` fixes: methods_receiver_forms (§27.6).
- 4 aren't run by the suite (tests/checked/paths.kl, two tests/debug
  programs, generics_modules): the same kinds.

The governing rule's second half ("any other IR change must be an
inserted drop fixing a leak") holds for the first three kinds and the
`forget` fixes; the fourth and fifth kinds are inserted drops that fix
nothing *at run time* (the value is empty there, or the point is never
reached), which no static analysis can tell from a leak without running
the program. They are listed per program with their reason, and the
behaviour (output, exit status) is unchanged for all of them (AD3, approved by Graham
on 2026-11-26). Library code: os.File's `read_line` and `read_rest`
assign `self.ahead = alloc(...)` when the buffer has no length, which is
null there at run time but not provably (`.len == 0` isn't emptiness), so
the programs that read a File by lines (os_files, os_file_empty, the
guide's chapter 13 example, all already in the list) change through them;
`os.read_line` (standard input) doesn't.

**`--leak-check` and the checked build's report afterwards**: the same
counts, of what is still leaked: values given to `forget`, `free` of
something whose target still owns, what top-level variables hold at
exit, values alive at a panic or `os.exit`, cycles through raw pointers,
memory behind raw pointers never freed, and open files (`os.File` isn't
closed by its drop in A: AD13). It remains the tool for those; the guide's
"What is left to run time" says so.

**What changes in each kind**: identical programs, nothing (IR, output,
diagnostics, `-g` IR). Programs with drops: IR (listed), leak reports
(lower or the same), `-g` line tables (a stop at a closing brace with a
drop, §27.8), and nothing else; tests/fail outputs only as listed in
§27.5 and §27.9. Expected outputs that change: leak_report.kl's and the
guide's leak demonstration (rewritten), and the drop-warning tests
(§27.9).

### 27.8 Code generation (Q6)

**Where.** The decision is made once, on the typed tree, before
monomorphization; the lowering only follows it, per instance type:

1. **borrow.rs** builds the graph with the drop events (§27.5) and the
   escape events, as today per function (templates included), and runs
   `Moves`, the loans and the new drop analysis.
2. **src/drops.rs** (new): the analysis of §27.4 over the graph, the
   plans per drop point, the write-back sites, the escape warning. Each
   decision is recorded against the address of its typed-tree node (the
   tree isn't changed between the check and step 3, so addresses are
   stable; its `Vec`s are not touched), then `drops::apply(&mut prog)`
   writes them into the tree **before mono.rs clones it** for instances,
   in one traversal that looks each node up *before* changing it or its
   parent (wrapping a node in `H::Temp` or `H::MoveOut` moves it, so no
   lookup follows a wrap; the review's n5). The scope drops go in **side
   fields, not statements** (the review's m3: an arm's body is an `Expr`,
   and code matches exact statement shapes, borrow.rs's arm of one
   `Stmt::Assign`, check.rs's `critical`):
   - `hir::Block::drops: Vec<(usize, ScopeDrop)>`: for the `let` at that
     statement index; `hir::Arm::drops` for its by-value owner bindings
     and `hir::Arm::exit` for its fallthrough; `hir::Func::param_drops`
     for owning parameters. A `ScopeDrop { local, plans: Vec<(ExitId,
     Plan)> }` holds the plan for each exit that leaves its scope (an
     exit without an entry drops nothing); statement lists are untouched;
   - an `ExitId` on each `H::Return`, `H::Break`, `H::Continue`, each
     `hir::Block` (its fallthrough) and each `hir::Arm`, numbered by
     check.rs;
   - `Stmt::Assign` gets the plan for the old value (`Plan::None` by
     default);
   - a temporary that needs a drop is wrapped, `H::Temp(Box<Expr>, Plan)`,
     and dropped at its temporary scope's end; a matched temporary's
     remainder is `hir::Arm::rest: Plan`;
   - a move with a write-back: `H::MoveOut(place)` (the value, then the
     zero value stored into the place), the operand of `free`/`drop`/
     `forget` wrapped the same way, and a binding `BindMode::Take` (bind by
     value, then zero the part).
   - `hir::Block` gains `end: Span` (its closing brace), for the drops'
     locations.
   A `Plan` is `None | Whole | Parts(Vec<(Proj, Plan)>) | Box(Box<Plan>)
   | Variants(Vec<(usize, Vec<(usize, Plan)>)>)`, paths as borrow.rs's
   `Proj`s (field and variant indexes, the same in every instance).
3. **lower.rs** pushes each `ScopeDrop` on the current scope's list of
   deferred statements when it reaches its statement index (the
   parameters' first, an arm's after its bindings), where it interleaves
   with the `defer`s by position; at each exit, `run_defers` (and a block's end) looks up the
   entry's plan for that exit's id. A plan is lowered **only if the
   instance's type needs it** (types.rs `owns`, on the concrete type: an
   instance at `i64` emits nothing, write-backs included), which keeps
   lower.rs's rule of deciding on one type at a time (§23.4).

**mono.rs** (the review's m1): `Mono::helper_impls`/`need` record the
`impl Drop` functions (and make the instances of a generic `impl<T>
Drop`) that the drop helpers call, today only from `H::Drop` nodes
(mono_traits.rs); with A they also take every type a function's plans,
assignment plans, `H::Temp`s and `Arm::rest`s may drop, per instance,
with their parts, so lower/traits.rs `drop_helper` never meets a `Drop`
type nobody recorded (its `unreachable!`). `recheck_drops` walks the same
list; the handlers' reachability walk gets the same edges (§27.3.7).

**Reusing W.** `Whole` is a call of W's drop function for the type,
`kl.drop.N(ptr place, ptr loc)` (lower/traits.rs `drop_fn`), generated
once per type as for `drop(x)`; the helper's zero test before a `Drop`,
its null tests and `kl_free(null)` make the empty value a no-op. `Parts`
and `Variants` are inline code calling `drop_fn` for each part's type
(`Variants` a `switch` on the tag); `Box` is a null test, the target's
parts, then `kl_free` of the block (lower/traits.rs `gen_free`; checked:
`kl_free_at` with the drop's location). The write-back stores
`zeroinitializer` of the type (as `take` does).

**What the lowering keeps identical.** A function with no plan emits the
same IR as before A, byte for byte. Three places to watch: a block's
value is copied into a temporary before its deferred statements run only
when the exit has code (a `defer` or an emitted drop), never for a
`ScopeDrop` with no plan at that exit; side fields and exit ids emit
nothing by themselves; `H::Temp` with `Plan::None` is never
made. The lifetime extension's hidden local (§27.3.5) exists only for a
temporary that needs a drop, and such a program leaked before.

**A list drops in a loop** (the review's m6). W's helper recurses one
frame per box; before A that ran only on an explicit `drop`, after A at
every `}` of a program that used to leak a long list, which on bare
metal's small stack is a crash where there was a leak. So the helper of
a type with **exactly one** self-referential owning part (a field `next:
box Node` or `Option<box Node>`, a payload `Cons(i64, box List)`) drops
that part in a loop instead of by recursion: its `Drop` (if any), the
other parts, the saved `next`, the block freed, then on with `next`. A
type with two or more (a tree) keeps the recursion (its depth is the
tree's height). No program of the repository drops a type with one
self-referential part today (the seven whose IR has a drop helper:
traits_drop's `Tree` has two), so no recorded IR changes; a 100,000-node
list is in autodrop_cost on every target.

**Assignment.** `place = v`: `v` evaluated (copied first unless the place
is a local, as today); the place worked out; with a plan, the old value
copied into a temporary; the new value stored; the old one dropped.

**The cost.** A call per drop point that has a plan, at each exit
(`return`s each drop what is live there): the same as the `free` calls a
program writes by hand today, plus a helper per type (shared with
`drop`). At -O2 LLVM inlines the small helpers. Programs whose owners are
all moved pay nothing. Measured in A8: tests/run/autodrop_cost.kl (30
functions, each with String, `[dyn]` and box locals and early returns)
against the same program freeing by hand: IR size, `.text` on x86-64 and
klausscpu-linux, and its run on klausscc at -O2 (instructions executed,
from klausscc's count), recorded in the status. **Compile time**: the
drop analysis is one more dataflow of the size of `Moves` (the scan's
klc, with the drop events and a move-state report at each, built every
program of the repository in 8.7 s of wall time, main's in 8.5 s);
measured on the PC on the largest program and read off board-native's
run.

**Debug information.** A drop's call carries the location of its exit:
the block's closing brace (`hir::Block::end`), the `return`, `break`,
`continue` or `?`, the assignment's place, the statement of a temporary,
the arm's end. lldb's `next` therefore stops on a closing brace that
drops something (as in Rust), and `step` there enters W's helper, as
`step` into `drop(x)` does (tests/debug/traits_review_d). Write-backs
carry the move's location. Programs without drops: the same `-g` IR.

**Stepping** (the review's n3): `step` at a dropping `}` would enter
`kl.drop.N`; klc's lldb script (editors/vscode/lldb/kl_lldb.py, which
the guide's lldb setup loads) adds `^drop<` to
`target.process.thread.step-avoid-regexp`, so `step` steps over the
helpers; a user `Drop` is reached with a breakpoint on it (`b
Drop<Lock>.drop`), as chapter 21 shows. The helpers keep their names and
frames (W's tests/debug/traits_review_d backtraces through them), so no
`-g` IR changes for it.

**Bare metal**: the same code (kl_free is in the bare-metal runtime;
`drop` already runs there). **Checked builds**: a double free or use
after free that A's drop finds in `unsafe` code is reported at the drop's
location, and names what was being dropped (the review's m7): before
each automatic drop a checked build stores a pointer to a constant
string ("dropping `b` at the end of its block") in the runtime's
`kl_dropping` and clears it after; klrt.c's checked panics append it
("double free (dropping `b` at the end of its block, prog.kl:31:1)").
Only checked IR changes (tests/ir.sums records none). **`KLC_DUMP_DROPS=1`** prints each
emitted drop and write-back (function, line, kind, the local or
temporary, its plan) on stderr: what A8's list per program is made from.

**The instance recheck** (§23.4, a debug klc): the concrete tree's own
plans are not compared with the substituted template's (a choice only a
generic body makes, added to its list). The argument that the template's
plans are right for every instance: substituting a type for `T` can only
make a type copy where the template moved it (`owns` true to false); an
instance whose type owns makes exactly the template's moves, so the
template's plans are its plans; one whose type owns nothing emits no
drop or write-back for it.

### 27.9 What goes and what changes (Q7)

- **U's D23 warnings go**, all three ("dropped here without being moved",
  "discarded without being moved", "overwritten without being moved"),
  with their quick fixes (X's `drop(x);`, "wrap it in `drop(...)`"; the
  "add the bound `T: Copy`" fix stays on the use-after-move error), and
  borrow.rs's `drops` analysis and `Ev::Consumed` with them (`DropSites`,
  `drop_at`, `drop_at_end`, `Ev::Mark` and loans.rs `allowed_moves` stay,
  for the escape warning's fixes; `overwrites` and `Ev::Overwrite` stay
  for the `free` warning below). Expected outputs that change:
  tests/run/generics_drop.kl (its six `// warning:` lines),
  tests/fail/generics_drop_take.kl and traits_review_b_own_drop.kl
  (warnings only), src/lsp_tests.rs's drop-warning fix tests (replaced by
  the escape warning's), tests/lsp/drop_fixes and fixes_x where they use
  it, and the guide's chapters 6 and 10.
- **U's warning for `free` of a `box T` in generic code stays** ("`free`
  frees the box, not the `T` in it": still a leak, since `free` is
  shallow), with its help naming `drop`.
- **W's "does nothing" warning** for `drop` of a value that owns nothing
  stays, and covers `forget`.
- **`defer free(x)` and `defer drop(x)`** are still fine: they release at
  the block's end, and the automatic drop then finds `x` moved.
- **`free` of a partly moved value**: unchanged (§27.3.3).
- **`drop(x)`** is the early, deep release it was; nothing to change.
- **New errors**: the drop as a use, and as a call across which a view
  of a global's heap memory is in use (§27.5), E0509 (§27.3.9),
  `forget`'s (§27.6), a handler's freeing drop (§27.3.7). **New
  warnings**: the escape (§27.6), a raw pointer kept from a temporary, a
  literal that can make a live all-zero `Drop` value (§27.4.1). **New in
  checked builds**: the live all-zero report and the name of what a drop
  was dropping (§27.4.1, §27.8).

### 27.10 Tooling (Q8)

- **Language server**: hover on a local adds one line when it owns: where
  it is dropped ("dropped at the end of its block (line 14) and at the
  `return` on line 9") or "moved on every path: never dropped
  automatically", from the plans (the language server runs the same
  front end); `forget` gets hover, signature help and completion as
  `drop` has (src/doc_builtins.rs); the escape warning's two quick fixes
  (src/lsp_fix.rs). No inlay hints (AD17: they would be a new provider in
  the extension, for little).
- **klc doc**: the built-ins page gains `forget` and the new text of
  `drop` and `free` (doc_builtins.rs). Nothing else: no new item kind.
- **klc fmt**: nothing (no new syntax; `forget(x)` is a call).
- **DWARF and lldb**: the drops' locations (§27.8); kl_lldb.py's
  step-avoid setting for the drop helpers (§27.8).
- **`#[allow(all_zero_drop)]`** (§27.4.1): attrs.rs knows it on structs
  and enums; `klc fmt` formats it as any attribute; the language server's
  completion after `#[` offers it; the grammars need nothing (attributes
  are highlighted as a whole).
- **Grammars**: `forget` highlighted where `drop` is (editors/vim,
  editors/vscode/syntaxes, src/markdown.rs, tools/build-guide-html.py);
  the extension's version 0.7.0 → 0.8.0 with a changelog line
  (package.json, editors/vscode/README.md).

### 27.11 What changes, file by file

| File | Change |
|---|---|
| src/borrow.rs | drop events at every drop point (scope ends per exit, parameters, arm bindings, temporaries at their scope's end including guards and receivers, owners in flight at an exit, assignment's old value), each followed by an `Ev::Call` when the type may run a user `Drop`; escape events at raw-pointer casts and at calls with a `raw_sources_of`; `Cfg` exposes them; the D23 analysis removed; tables at the top updated (evaluation order: the drop after the value and the `defer`s) |
| src/loans.rs | the drop event a deep write (`Doing::Drop`) and its messages; the D4 deduplication at a `return`; an escape's roots (the locals a view's loans are rooted at) |
| src/drops.rs (new) | the analysis of §27.4 (held/moved with the three refinements), plans per drop point, write-back sites, the dominance assertion, the escape warning and its fixes, `raw_sources_of`, the handler check's list, the all-zero warning (§27.4.1, after mono), `apply`, `KLC_DUMP_DROPS` |
| src/hir.rs | `ScopeDrop`, `Plan`, `Block::drops`, `Arm::drops`, `Arm::exit`, `Func::param_drops`, `ExitId` on `Return`/`Break`/`Continue`/`Block`/`Arm`, `Block::end`, `Stmt::Assign`'s plan, `H::Temp`, `H::MoveOut`, `Arm::rest`, `BindMode::Take`, `H::Forget` |
| src/check.rs, src/check/option.rs | exit ids; `Block::end`; `forget` (`H::Forget`, its errors and warning, its resolution as a name); E0509; lifetime extension (the hidden local); `let _ = e`; receivers' hidden locals marked as temporaries; the handler rule for automatic drops (beside `handler_drops`, with the `impl Drop` edges) |
| src/attrs.rs | `#[allow(all_zero_drop)]` on structs and enums |
| src/names.rs | `forget` a prelude-priority built-in as `drop` |
| src/mono.rs, src/mono_traits.rs | `helper_impls`/`need` and `recheck_drops` take every type the plans may drop (§27.8); the recheck's list of choices only a generic body makes gains the plans |
| runtime/klrt.c | checked builds: `kl_dropping` named in checked panics, `kl_zero_drop` (§27.4.1) |
| editors/vscode/lldb/kl_lldb.py | step-avoid for `drop<...>` helpers |
| src/lower.rs, src/lower/traits.rs | the scope lists with drop entries, plans per exit, `H::Temp`, the assignment's drop, `H::MoveOut`, `BindMode::Take`, `Arm::rest`, `Parts`/`Box`/`Variants` inline, the raw pointer from an owner temporary (no drop), the block value's copy only with code; the list-shaped drop helper's loop; checked builds' live flags and `kl_dropping` |
| src/own.rs | `H::Forget` a move |
| src/debuginfo.rs | the drops' locations |
| src/ide.rs, src/lsp.rs, src/lsp_fix.rs, src/lsp_sig.rs, src/doc_builtins.rs | §27.10 |
| editors/vim, editors/vscode (syntaxes, package.json 0.8.0, README), src/markdown.rs, tools/build-guide-html.py | `forget` |
| lib/*.kl | nothing (the libraries keep their `free`s; their IR changes only where §27.7 says) |
| tests (programs) | the `forget` fixes of §27.6; leak_report.kl rewritten; generics_drop.kl's warnings; new tests (§27.12) |
| docs | chapter 6 rewritten around RAII (automatic drop first; `free`/`drop`/`defer` as early release; views and scopes; `forget` and raw pointers; the leak checker's new list; generic code without D23); chapters 5, 7, 9, 10, 11, 13, 15, 18, 19 (examples lose needless `free`s where clearer; drop order with `Drop`; chapter 11's "Four rules" corrected: an all-zero live value's `drop` is skipped, a missed cleanup, with the warning and `#[allow(all_zero_drop)]`; a list dropped in a loop, a tree by recursion (17, bare metal); `os.File` still `close`d; C memory never an owner; handlers), 20 (the reference: drop points and order, temporaries, `forget`, the errors and warning, Known limitations), 21 (stepping onto a closing brace); README; this section's status; OPEN_ITEMS |

### 27.12 Tests

Each run test on x86-64 (-O0, -O2, `-g`, checked), built for
klausscpu-linux (normal and checked) and run on bare metal on klausscc
where its targets allow, **every one with `--leak-check` expecting 0
outstanding**; each fail test with its full messages.

- tests/run: autodrop_basic (§27.1's program; every exit form of
  §27.3.2 with a `Drop` that prints, so the order shows: block end,
  `return` from nested blocks, `break` and `continue` (labelled too), a
  labelled block, `?`, `let ... else`, a `while let`; shadowing;
  parameters last, last first; `defer`s interleaved), autodrop_moves
  (moved on all paths, on some (a printing `Drop` runs exactly once),
  partial moves out of structs, boxes, enums and tuples, `free` of a
  partly moved box, a `match` leaving the variant known), autodrop_assign
  (every place form of §27.3.4, the store-then-drop order seen from a
  `Drop` reading a global, known-empty places), autodrop_temps (each
  temporary scope of §27.3.5, a matched temporary's remainder, lifetime
  extension, `let _ =`, `alloc(u8) as *raw u8`), autodrop_generic (a
  `Stack<String>` without hand-written `free`s, `pick<String>` and
  `pick<i64>`, the old D23 programs now leak-free), autodrop_forget
  (`forget`, the raw-pointer list with `forget`, a `Drop` not run),
  autodrop_handlers (an `every` handler with an empty `Option<String>`),
  autodrop_cost (§27.8, with a 100,000-node list dropped in a loop on
  every target), autodrop_review (the review's probes that must run:
  p/gd.kl's guard temporary, made on some passes only (zero, other, two,
  other, 0 outstanding), p/h1.kl's first two lines (one, two 3; the
  receivers dropped at the `;` in reverse order, seen through a printing
  `Drop`), m2's owners in flight dropped at a `?`, a generic `impl<T>
  Drop` instance dropped only automatically (m1), an `impl Drop`'s
  function reached from a handler only through an automatic drop),
  autodrop_zero (the all-zero warning's cases, `#[allow(all_zero_drop)]`,
  and in its checked run the `kl_zero_drop` report for `Indent { prev:
  DEPTH }` at 0). tests/hw/autodrop_irq (bare metal, handlers).
- tests/fail: autodrop_views (an inner block's owner viewed after it, a
  temporary viewed after its statement, a binding's view after its arm,
  through a call (not extended), p/h1.kl's third line, each with its
  message and help; p/g2.kl, a global's view across a `Drop` run by a
  block's end and by a temporary's `;`),
  autodrop_drop_type (E0509 by `let`, by `match`, by argument; `take` and
  view bindings fine), autodrop_forget (of a view, of a raw pointer, as
  a value; the warning on an `i64`), autodrop_handlers (a freeing drop in
  a handler, directly and through a function), autodrop_escape (the
  warning at a scope's end, a `return`, an assignment; through a function
  returning a raw pointer made from its view parameter; a raw pointer kept
  from a temporary; none after `drop`/`forget`/a move; each `// no-error`
  twin).
- tests/lsp/autodrop: hover on locals (dropped where, never dropped), the
  escape warning's two fixes applied (and none where they wouldn't
  compile), `forget`'s hover, signature help and completion.
- tests/debug/autodrop (lldb): `next` stops on a dropping closing brace;
  `step` there enters the helper; a write-back's line.
- Unit tests (drops.rs): the plans of small graphs (every row of §27.4's
  table, joins, loops, the refinements, a box partly moved and freed on
  another path, a part dynamic inside a static whole), the write-back
  sites, the dominance assertion on a guard's temporary, the extension's
  hidden local, `raw_sources_of`, the all-zero test's cases.
- `klc fmt` round trips: nothing new but `forget` calls in the new tests.
- tests/ir.sums: every hash recorded before A unchanged, except the
  programs of §27.7's list (each named in this section's status, with its
  drops); the new programs added.
- **The governing-rule check** (A8), as X's: main's klc and A's built
  every program of main (tests/run, hw, examples, debug, checked, the
  guide's) on the three targets, IR without and with `-g` compared, every
  program run (x86, checked) with its leak report compared, and main's
  tests/fail outputs compared; each difference in §27.7's or §27.9's
  lists, or a bug.
- tests/board-native.sh: autodrop_basic and autodrop_temps in the board's
  kit (counts derived).

### 27.13 The steps, and the cost on the board (Q9)

Each step builds and passes `cargo test` (debug and release) and
editors/vscode-test, with tests/ir.sums unchanged except as listed.

- **A1, `forget` and the refusals**: `forget` (names, check, own, lower:
  the move), its errors and warning; E0509; `let _ = e`; `hir::Block::end`
  and exit ids; `#[allow(all_zero_drop)]` (no IR change). Tests: autodrop_forget, autodrop_drop_type
  (fail).
- **A2, drop events and the loans**: borrow.rs's drop events (with the
  guard and receiver scopes and owners in flight), each a deep write and,
  for a `Drop`, a call; loans.rs's drop access and messages (the D4 and
  GuardEnd deduplication), lifetime extension in check.rs, the handler
  rule's list. The scan's refusal count rerun on the real implementation. No code yet: programs compile as
  before. Tests: autodrop_views; the 8 tests/fail outputs of §27.5.
- **A3, the analysis**: drops.rs (states, refinements, plans, write-back
  sites, the dominance assertion), `apply` into side fields,
  `KLC_DUMP_DROPS`; the D23 warnings removed (their
  tests updated). Unit tests. Still no code: `apply` writes plans the
  lowering ignores.
- **A4, the code**: lower.rs's scope lists, plans per exit, temporaries,
  assignment, write-backs, `BindMode::Take`, the remainder, the owner
  temporary made raw; the list-shaped helper's loop; mono's helper types;
  the recheck's list; the handler check; checked builds' `kl_dropping`,
  live flags and `kl_zero_drop`; the all-zero warning. Tests:
  every run test of §27.12 on the three targets, with leak checks;
  tests/ir.sums: the changed programs listed.
- **A5, the escape warning**: the escape events, `raw_sources_of`, the
  dataflow, the warning and its fixes; the repository's programs fixed with `forget`
  (§27.6). Tests: autodrop_escape, the LSP fixes.
- **A6, tools**: hover, klc doc, the grammars, kl_lldb.py's step-avoid,
  VS Code 0.8.0.
- **A7, docs**: the guide (chapter 6 first), README, this section's
  status, OPEN_ITEMS (A's row, §2's list).
- **A8, the check and the kits**: the governing-rule comparison of
  §27.12 (the list per program in the status), the cost measurement, the
  counts, the five board kits from a clean tree.

Then the two independent reviews of the build and their fixes (A9 on),
the verification, the board, the merge.

**The cost on the board**: the run kits grow by the new run tests (about
ten, each a few hundred instructions to a few thousand); the board's klc
pays the drop analysis per function, about what `Moves` costs, small
beside LLVM (klc's `hello` on the board takes about 13 s, mostly LLVM),
read off board-native's run. Programs with drops run a call per drop
point, as the `free` they replace did.

### 27.14 Invariants for a reviewer to attack

1. **Exactly once.** On every path, each owner value is released at
   most once: by an explicit move (`free`, `drop`, `forget`, a move into
   another owner, `return`) or by exactly one automatic drop; never after
   a move on every path (static), never twice through a write-back place
   (dynamic: the place is all zero, which W's helper skips). **At least
   once** holds for every live value whose bytes aren't all zero; a live
   all-zero value of a `Drop` type has its cleanup skipped (W's rule,
   kept), which §27.4.1 warns about and a checked build reports.
2. **Write-backs are invisible.** Every write-back is to a place the
   function owns, moved out of, with no live view of it (a move conflicts
   with live loans) and no later safe read of it before a new value; W's
   helper treats the zero value as nothing for every owner type.
3. **No view outlives a drop, and no view of a global's heap memory
   crosses a `Drop`.** Every drop point is a deep write in the loan
   analysis, and a call when its type may run a user `Drop`; a view of a
   dropped owner (a block's local, a temporary, a binding, the old value
   of an assignment) in use after it is an error, and so is a view of a
   top-level owner's memory in use across a drop that runs a `Drop`.
3a. **A temporary is made wherever it is dropped.** Every temporary's
   creation dominates every drop point of its temporary scope (guards,
   conditions, lazy operands and arm bodies are scopes of their own);
   drops.rs asserts it.
4. **Programs whose owners are all moved keep their IR.** For such a
   program every plan is `None`, no write-back is marked, no temporary is
   wrapped, and the lowering of the tree with empty plans is byte-identical
   to before A (the three watch points of §27.8).
5. **The refinements only remove drops of empty values.** Variant
   knowledge, known-empty values and null tests remove a drop only where
   the value owns nothing at run time; an error in them is a leak, never
   a double free or a use after free.
6. **Order.** Reverse declaration order, interleaved with `defer`s by
   position; parameters after the body's locals, last first;
   temporaries at their scope's end in reverse creation; a struct's
   parts in declaration order (W); a matched temporary's remainder after
   the arm's bindings; an assignment's old value after the new one is
   stored.
7. **Not dropped**: globals (assignment drops the old value), views, raw
   pointers, `forget`ed values, after a panic or `os.exit`; handlers never
   free (refused).
8. **Lowering decides on one type.** Whether a plan or a write-back emits
   code depends only on the instance's type at that path; the plans
   themselves are the template's, valid for every instance (§27.8).
9. **Raw pointers**: one made from an owner temporary owns it (no drop);
   one made from a local owner or a view of it makes every later automatic
   drop of that local a warning until it gets a new value.
10. **No accepted program is refused**, and tests/fail outputs change
    only as §27.5 and §27.9 list (the rerun scan's numbers, with the
    review's rules, rechecked in A2 and A8).
12. **Every `Drop` an automatic drop may run is instantiated and
    reached**: mono's helper types and the handlers' walk include every
    type a plan may drop.
11. **E0509**: no part of a value whose type has a `Drop` is ever moved
    out, so a `Drop` always sees its whole value.

### 27.15 What the design leaves for later

- `os.File` closing itself in a `Drop` (AD13): every program using
  `os` would change IR through the library; a milestone of its own with
  its own list.
- A warning for `free` of a value whose target still owns something
  (AD12): `free` is shallow by Graham's decision, so such a `free` leaks;
  a lint would help, but changes the diagnostics of existing programs.
- A tree's drop recurses, one frame per level of its height (a list's
  is a loop, §27.8): a very deep, unbalanced tree can still exhaust a
  small stack; the guide's bare-metal chapter says so.
- **Rust's semantics for live all-zero values**: a hidden live flag in
  each value of a type with a `Drop`, set at construction and cleared by
  `take`, the write-back and `alloc`, so that "all zero" and "not live"
  are the same; it changes the layout of `Drop` types, `take` and empty
  container slots, and W's programs' IR: a milestone of its own, for
  Graham to choose (§27.4.1 is A's interim).
- Inlay hints for drop points (AD17).

### 27.16 Decisions (decided by Claude, approved by Graham on 2026-11-26)

Revised after the design review (§27.17): AD1, AD3, AD5, AD7 and AD21
changed; AD30–AD39 are new.

- **AD1. The empty value is the drop flag**, written back only at moves
  that reach a dynamic drop, instead of Rust's hidden boolean per path.
  Every Kl type has a zero value that drops to nothing (W's rule), so the
  value can carry the flag: no slot, no test, parts as well as wholes,
  and no write-back at all in programs whose owners are always moved
  (the governing rule). Its soundness argument is §27.4. What it inherits
  from W's rule is a *skipped cleanup* (not a leak) for a live value whose
  bytes are all zero; A keeps W's rule (WD7, approved by Graham) and adds
  AD30/AD31 rather than Rust's live flags (§27.15).
- **AD2. Elaboration per drop point** (Rust's): each exit has its own
  plan, so a value moved on one path and returned on another is dropped
  only where it is still held, statically, with no write-back.
- **AD3. The governing rule's second half, read as "inserted drops
  only"** (a departure from the letter of Graham's fixed list, flagged at
  the top of §27; kept, as the supervisor ruled, since Graham asked for
  decisions overnight to be made and marked): about 48 leak-free programs
  change IR by drops that fix leaks on paths their tests don't take, by
  drops of values empty at run time, or by drops after a panic; all are
  listed per program with their reason, none changes output or exit
  status. The rule can't hold literally without running the programs (no
  analysis tells "empty here at run time" from a leak), and making every
  drop provable would refuse correct code.
- **AD4. Assignment stores the new value, then drops the old one** (Rust
  drops first, in place): the place never holds a dropped value while a
  `Drop` runs (a `Drop` that reads a global holding the place sees the
  new value), at the cost of a copy of the old value.
- **AD5. Temporary scopes are Rust 2024's**: the statement, an `if` or
  `while` condition, a lazy operator's right operand, a block's tail
  (before its locals), an arm's body, a `match` guard (added after the
  review's B2). A matched temporary's remainder is
  dropped at the end of the arm taken, after its bindings (for a `match`
  statement Rust's order; an `if let`'s `else` drops its remainder after
  the `else` body rather than before it, as Rust 2024 does: observable
  only through a `Drop`'s order, and nothing is left there for `Option`
  and `Result`).
- **AD6. Lifetime extension, Rust's, narrow**: a `let` of a view type
  initialized by lending a temporary (directly, by `&`, a slice, a field
  or element of it, inside a tuple literal, or as a block's tail) keeps
  it to the end of the block as a hidden local; not through calls or
  variant constructors. Without it `let w: str = format(x);` would be an
  error people write naturally; no program of the repository needs it.
- **AD7. `let _ = e` binds nothing** (Rust's): `e` is evaluated as
  before; a place of an owning type isn't moved (today it is moved into a
  hidden local; no program writes that); any other value is a temporary,
  dropped at the end of the statement; a value that owns nothing keeps
  today's lowering (the `_` slot), so no IR changes for it (the review's
  n2).
- **AD8. E0509: no moving out of a value whose type has a `Drop`**
  (Rust's). Kl accepts it today; with automatic drop the `Drop` would
  run on a value missing a part. No program of the repository does it
  (the build confirms).
- **AD9. A raw pointer made from an owner temporary takes its
  ownership** (Rust's `Box::into_raw`): the temporary isn't dropped. A
  temporary can't be named, so there is nothing else it could mean, and
  tests/run/traits_drop.kl (W) relies on it; from a place, the place keeps
  ownership (the escape warning covers it).
- **AD10. The escape warning**: raw pointers made from a local owner, a
  part, what it owns or a view of it; at every automatic drop the escape
  may reach; fixes `forget(x);` and `drop(x);`. Views given to C don't
  count (chapter 15's contract: valid only during the call). Owners made
  *from* raw pointers (`as box`) aren't warned about: owning is what the
  conversion means; the guide says to `forget` an alias and never to make
  C's memory a Kl owner.
- **AD11. `forget(x)`** is Rust's `mem::forget`: any value by move, no
  code; `drop`'s errors for views and raw pointers, its "does nothing"
  warning, its name resolution (a program's own `forget` hides it).
- **AD12. No warning for `free` of a value that still owns parts**:
  `free` stays shallow (Graham), and a new warning would change the
  diagnostics of existing programs; left for later (§27.15).
- **AD13. `os.File` gets no `Drop` in A**: closing on drop is the RAII
  one would want, but lib/os.kl's `close` and every program using `os`
  would change IR through the library; files still need `close`, and the
  leak checker still reports open files. Later (§27.15).
- **AD14. Top-level variables are never dropped** (Rust's statics), and
  assigning one drops the old value.
- **AD15. One error for one mistake**: a returned view of a local is
  D4's error, a guard's binding viewed past the guard GuardEnd's; the
  drop's conflict with the same loan isn't reported again.
- **AD16. Handlers**: an automatic drop that may free memory is heap use,
  refused in handlers as `drop` and `free` are, checked after the drops
  are worked out (only drops that are emitted count).
- **AD17. The language server shows drop points in a local's hover only**
  (no inlay hints, no hover on `}`): small, and no new provider in the
  extension.
- **AD18. A drop's location is its exit's** (the closing brace, the
  `return`/`break`/`continue`/`?`, the assignment, the statement, the
  arm's end), so lldb stops on a closing brace that drops (Rust's
  behaviour); write-backs carry the move's location.
- **AD19. D23's three warnings and their fixes go**; U's warning on
  `free` of a `box T` in generic code stays (still a leak).
- **AD20. A partly moved box** drops its target's remaining parts, then
  frees its block (Rust's `Box`); a partly moved struct drops its held
  fields; an enum its live variant's held payloads.
- **AD21. The decision is made in borrow.rs/drops.rs on the typed tree
  and written into it before monomorphization**; the lowering follows the
  plans and decides only, per instance type, whether one emits code
  (U's rule that lowering branches on one type). Decisions are keyed by
  node address between the check and `apply` (the tree isn't changed
  between them; `apply` is one traversal that looks a node up before it
  wraps it), rather than numbering every move site in check.rs. Scope
  drops live in side fields (`Block::drops`, `Arm::drops`, `Arm::exit`,
  `Func::param_drops`), not in statements, so no statement list changes
  shape (the review's m3, n5).
- **AD22. `KLC_DUMP_DROPS=1`** lists the emitted drops, for the
  governing-rule list and for debugging; not a documented option.
- **AD23. Parameters are dropped after the body's locals, the last
  first**, as in Rust.
- **AD24. Temporaries are dropped in the reverse order of their
  creation**, as in Rust.
- **AD25. No drops after a panic, `os.exit` or a `-> !` call**: Kl
  doesn't unwind (panics exit with 101), as Rust's `process::exit`.
- **AD26. The extension becomes 0.8.0** for the `forget` highlighting
  (grammars, the guide's highlighter).
- **AD27. The repository's programs that make an owner alias in `unsafe`
  code, or let an owner a raw pointer was made from be dropped, get
  `forget`** (§27.6): the change that keeps them meaning what they meant
  in normal builds; those that panic before the drop keep their output
  either way.
- **AD28. tests/run/leak_report.kl and the guide's leak-checker example
  leak through `forget`**: they show the leak report, which needs a leak,
  and the automatic drop would remove theirs.
- **AD29. Matching a local refines its state per arm** (the variants an
  arm rules out hold nothing), and a matched temporary's remainder is
  worked out from the arms' patterns: without it, `match opt { Some(s) =>
  free(s), None => {} }`, the commonest way of giving up an `Option`'s
  owner, would drop `opt` again (a no-op) and change the IR of 9 more
  leak-free programs.
- **AD30. A warning at a literal that can make a live all-zero value of a
  `Drop` type** (§27.4.1), with `#[allow(all_zero_drop)]` on the type to
  silence it (Rust's lint-control spelling). The test is per literal and
  per instance: a field that is a non-zero constant, or of a type never
  all zero while live, keeps it quiet. It fires on 7 programs of the
  repository (all tests of `Drop` and zero values), which gain the
  expectation or the attribute. Alternatives: a warning on every `impl
  Drop` whose type merely *can* be zero (would fire on almost every
  `Drop` type, since an `i64` can be 0), or nothing (the review's M1:
  guard types failing silently under RAII).
- **AD31. A checked build reports a live all-zero value at its automatic
  drop** (§27.4.1): a hidden live flag per automatically dropped local,
  parameter, binding or temporary whose own type has a `Drop`, set at
  initialization and cleared at moves, `take` and `forget`; a report on
  standard error, once per site, and the run goes on (it isn't a memory
  error, so it doesn't panic). Checked builds only. The alternative for a
  later milestone is Rust's semantics, a live flag in every value
  (§27.15).
- **AD32. A drop that may run a user `Drop` is a call** for the loan
  analysis and the handler rules (the review's B1), as `drop(x)` is.
- **AD33. A method's temporary receiver is a temporary** of the
  enclosing temporary scope, not a local of check.rs's hidden block (the
  review's M2), so the receiver lives to the `;` as in Rust.
- **AD34. Owners in flight are temporaries** of their statement until
  consumed, dropped if an exit comes first (the review's m2), as in
  Rust.
- **AD35. Temporaries are made wherever they are dropped**, by the
  scopes of AD5, asserted in drops.rs, instead of a "never made" state
  with write-backs at a scope's start (the review's B2 offered both: the
  assertion keeps the plan table simple and costs nothing at run time).
- **AD36. `raw_sources_of`**: a function's raw result derived from a view
  parameter makes a call an escape of the argument (the review's m4); a
  copy read through a raw pointer is named in the guide, not followed.
- **AD37. A list-shaped type drops in a loop** (exactly one
  self-referential owning part; the review's m6); trees keep W's
  recursion, so no recorded IR changes. **Revised** (§27.19, M2, AD52):
  only when the loop keeps the recursion's order.
- **AD38. Checked builds name what an automatic drop was dropping** in
  their panics (`kl_dropping`, the review's m7); checked IR only.
- **AD39. lldb steps over the drop helpers** (kl_lldb.py's
  step-avoid-regexp, the review's n3) rather than marking them artificial,
  which would change the `-g` IR of W's programs and the backtraces W's
  debug test expects. Built: `step` at a dropping `}` goes over klc's
  `drop<T>` helper into the program's `Drop` when the type has one (its
  code has lines, as a call's callee), and to the next line otherwise.

Decided while building (A1–A8), by Claude, approved by Graham on 2026-11-26 (each
where the design was incomplete or the build showed a better choice):

- **AD40. A `let` pattern with several names** keeps the value in the
  hidden local check.rs already made (`let$`), so the parts its `_` and
  `..` leave are dropped at the end of the block, not of the `let` (Rust
  drops them at the `let`'s end): the desugaring matches the place once
  per name, and moving the remainder's drop would change it; observable
  only through a `Drop`'s order.
- **AD41. One error per loan** (AD15, broadened): a drop's conflict is
  told only when its loan has no other error (D4's, GuardEnd's, a
  `free`'s, another drop's). So none of the eight tests/fail programs of
  §27.5 changes: six are D4's or GuardEnd's duplicates, methods_hidden_names
  is valid by lifetime extension, and review2_dr3's loan is already
  reported by its `free`.
- **AD42. Drops at a `return` come after the returned view's use** in
  borrow.rs's graph (the deferred statements before it, as the code
  runs): a returned view of a local or temporary is D4's error alone.
  Only the order of the graph's events, not of the code, which runs each
  scope's deferred statements and drops interleaved. **Revised** after
  the core review (§27.19, B1): that order let a `defer` read a dropped
  local; the graph now runs them interleaved, as the code does, and then
  the returned view's use, whose duplicate is AD41's.
- **AD43. The escape warning follows views by their form**: a raw pointer
  made from a place rooted at a local (through `&`, fields, elements,
  boxes, slices), from a view local whose `let` borrowed one so, or from
  an argument of a function in `raw_sources_of`; not through the loans
  (a view passed around in other ways isn't followed). Its fixes are
  offered at a block's end (when the block gives no value) and before a
  `return`, `break` or `continue`, where the local surely holds its value,
  its name is the function's only local of that name (none named `drop`
  or `forget`) and no `defer` reads it; not before an assignment.
- **AD44. The all-zero warning (AD30) takes `alloc(...)`** (and a raw
  pointer cast from it) as non-zero: `alloc` never gives null.
- **AD45. The checked report (AD31)** respects `#[allow(all_zero_drop)]`
  (an all-zero value is then meant not live) and is told once per place
  and value; a type whose zero test needs a loop (an array of structs)
  isn't tested. Live flags are set at a `let`, a parameter's entry, a
  binding, an assignment of the whole local; cleared at a write-back
  move, `take(&x)` and `forget(x)`.
- **AD46. A list's loop (AD37) also takes `Option<box T>`** (the
  `Option`'s `Some` holding the next node) and an enum's payload
  (`Cons(i64, box List)`).
- **AD47. `drop` and `forget` are highlighted as built-ins** (the
  grammars, the guide's highlighter): `drop` wasn't before; both are the
  prelude's (a program's own hides them, which the grammars can't see).
- **AD48. `#[allow(all_zero_drop)]` on an enum**: the parser took only
  `#[derive(...)]` on enums; it takes `#[allow(...)]` too.
- **AD49. A binding by value of a part that holds nothing** (a `match` on
  a place known empty, `None` assigned) holds nothing (drops.rs's
  `Ev::Bound`): a handler matching an empty `Option<String>` drops
  nothing (§27.3.7's example), as the design wanted.
- **AD50. A literal of a type with a `Drop` is never an empty value**
  (`Slot.Full(1)` of a `Drop` enum whose payload owns nothing): its
  `Drop` must run.

### 27.17 The design review

An independent adversarial review of A0 (58939f1), 2026-11-26:
~/.cache/kl-autodrop-review/design-review.md, its probes in
~/.cache/kl-autodrop-review/design/p/. 2 BLOCKER, 2 MAJOR, 8 MINOR, 6 NIT.
The supervisor's rulings: B1, B2, M2, m1–m4, m6, m7 and the NITs fixed
as the review suggests (or better, with the reason); M1 answered by
keeping W's rule with a warning and a checked-build report; m8 kept as
AD3, marked for Graham; m5 the scan rerun now. Each finding, its answer,
and where the design changed:

- **B1** (an automatic drop running a user `Drop` wasn't a call, so a
  view of a global's heap memory could survive a `Drop` that grows it):
  **fixed**. Every drop event whose type may run a user `Drop` is
  followed by an `Ev::Call` (§27.5, AD32), for the global-owner rule and
  the handler rules; p/g2.kl in autodrop_views; the rerun scan (with the
  call) refuses p/g2.kl and still no program of the repository.
- **B2** (a guard's temporaries are made on some paths only, and a
  `Whole` plan would free an unwritten or stale slot): **fixed**. A
  `match` guard is a temporary scope (§27.3.5, AD5); every temporary's
  creation dominates its scope's drop points, the conditionally evaluated
  sub-expressions being scopes of their own (audited: branches, arm
  bodies, guards, lazy operands, `while` conditions, `wait ... else`,
  `assert`'s message, which panics), asserted in drops.rs (§27.4,
  invariant 3a, AD35); p/gd.kl in autodrop_review and the unit tests.
- **M1** (the all-zero rule skips a live `Drop`: a skipped cleanup, not a
  leak): **claim corrected** in §27.4 point 4, AD1 and invariant 1, and
  the guide's "Four rules" (chapter 11) is corrected in A7. **W's rule
  kept** (WD7, approved by Graham; Rust's live flags would rework `take`
  and empty container slots, too big for A, and are left for a later
  milestone, §27.15). **Added**: a warning at each literal that can make
  a live all-zero value of a `Drop` type, with its precise test and
  `#[allow(all_zero_drop)]`, firing on 7 programs of the repository
  (§27.4.1, AD30); and a checked-build report at the automatic drop of a
  live all-zero value (§27.4.1, AD31). Both decided by Claude, approved by Graham
  on 2026-11-26.
- **M2** (a method's temporary receiver is a hidden *block* local, so
  natural code was refused and the order wasn't Rust's): **fixed**. Such
  hidden locals are temporaries of the enclosing temporary scope
  (§27.3.2, §27.3.5, AD33); the rerun scan accepts p/h1.kl's first two
  lines and refuses the third, as Rust does; all three in the tests.
- **m1** (mono and the handler walk find `Drop` impls only from
  `H::Drop`): **fixed**. `helper_impls`/`need`/`recheck_drops` take every
  type a plan may drop, and the handler walk gets the edges (§27.3.7,
  §27.8, invariant 12); a generic `impl<T> Drop` dropped only
  automatically is tested.
- **m2** (owners in flight at an early exit leak): **fixed**. They are
  temporaries of their statement until consumed (§27.3.5, AD34).
- **m3** (an arm's body is an `Expr`; placeholder statements break
  shape-matching code): **fixed**. Side fields instead of statements
  (§27.8, AD21).
- **m4** (escapes through helper functions and raw reads): **fixed** as
  far as the compiler can see. `raw_sources_of` makes a call returning a
  raw pointer from a view parameter an escape of its argument;
  `unsafe { *r }` copies are named in the guide (§27.6, AD36).
- **m5** (the numbers came from a scan without several rules): **rerun
  now**, with the drop as a call, guard scopes, receivers as temporaries,
  read-only and discarded temporaries, E0509 and the handler rule
  modelled (§27.5, §27.7): 0 of 558 programs refused, none moving out of
  a `Drop` type, none dropping a heap owner in handler code; the
  classification unchanged (487 identical, 71 with drops); tests/fail as
  before (the same 8 programs). Rechecked on the real implementation in
  A2 and A8.
- **m6** (deep drops of long lists now run by themselves and can
  overflow a small stack): **fixed** for lists. A type with exactly one
  self-referential owning part drops it in a loop; trees keep the
  recursion (§27.8, AD37); a 100,000-node list in autodrop_cost.
- **m7** (checked reports at a `}` don't say which owner): **fixed**.
  `kl_dropping` names it (§27.8, AD38).
- **m8** (AD3 changes a fixed decision): **kept** as AD3 per the
  supervisor's ruling, now flagged at the top of §27 as a departure approved by Graham
  on 2026-11-26.
- **n1** (the cost against Rust's flags was overstated): **reworded**
  (§27.4 "Cost").
- **n2** (`let _ = e` of a non-owning value must keep today's lowering):
  **stated** (§27.3.5, AD7).
- **n3** (`step` at a dropping `}` enters the helper): **fixed** with
  kl_lldb.py's step-avoid (§27.8, AD39).
- **n4** (the dynamic plan's "`p` itself, not a part" contradicted
  "parts too"): **reworded** (§27.4).
- **n5** (keys by address while `apply` wraps nodes): **stated** (one
  traversal, lookup before wrap; §27.8, AD21).
- **n6** (the guide's "a leak" wording): with M1, in §27.4 and in A7's
  guide changes.

### 27.18 Status

Design written (A0, 58939f1) and revised after its review (A0b, e237454).
**Built** on branch `autodrop`, in the design's steps:

- **A1** d178414: `forget`, E0509, `let _ = e` (AD7), exit ids,
  `#[allow(all_zero_drop)]`; tests/fail/autodrop_drop_type.kl,
  autodrop_forget.kl.
- **A2** c9eb874: the drop events, the frames of what runs at each exit,
  owning temporaries and their consumption, the refinements' events, the
  analysis (drops.rs, run before the loans so that only a drop that drops
  something is a call), the loans' drop access and messages, lifetime
  extension (AD6); tests/fail/autodrop_views.kl.
- **A3** 281421f: `apply` into the tree, `KLC_DUMP_DROPS`, D23's warnings
  and fixes gone (their tests updated, tests/lsp/drop_fixes removed), the
  plans' unit tests (src/drops_tests.rs).
- **A4–A6** 3f01a61: the lowering (scope lists, plans per exit, temporaries,
  write-backs, the assignment's old value, an arm's remainder, the list
  loop, checked builds' `kl_dropping` and live flags), mono's `Drop`s for
  the plans, the handler rule, the all-zero warning, the escape warning and
  its fixes, the repository's programs fixed with `forget`, the tools
  (hover, `forget` in the language server and klc doc, the grammars,
  extension 0.8.0, kl_lldb.py), the tests of §27.12.
- **A7**: the guide (chapter 6 rewritten around RAII), README, this
  section, OPEN_ITEMS. **A8**: the check below, the kits.

What the build showed that the design didn't say is in §27.16 (AD40–AD50,
approved by Graham on 2026-11-26) and below.

**Tests.** `cargo test` 5841/5841 and 129 unit tests, debug and release (A4);
editors/vscode-test 53/53. New: tests/run/autodrop_basic (every exit form;
its output is rustc's for the Rust twin of the program, compared when
written), autodrop_moves (likewise rustc's), autodrop_assign,
autodrop_temps, autodrop_generic, autodrop_forget, autodrop_review (the
review's probes: gd, h1's first two lines, m2, m1), autodrop_handlers,
autodrop_cost (100,000-node lists of three shapes dropped in a loop on
every target), autodrop_zero (AD30, AD31), tests/hw/autodrop_irq,
tests/fail/autodrop_{drop_type,forget,views,escape,handlers},
tests/debug/autodrop, the language server's escape-fix and hover tests.
Every run test on x86 (-O0, -O2, `-g`, checked), klausscpu-linux (built,
normal and checked) and bare metal on klausscc, with `--leak-check` and 0
outstanding.

**tests/fail outputs.** None of the eight programs §27.5 listed changes
(AD41: six duplicates of D4's or GuardEnd's error, methods_hidden_names
valid by lifetime extension, review2_dr3's loan already reported by its
`free`). Changed deliberately: D23's warnings gone from
generics_drop_take.kl and traits_review_b_own_drop.kl (their expectations
now say `no-error: without being moved`), layout_errors.kl's list of a
struct's attributes gains `#[allow(all_zero_drop)]` (a substring test),
and traits_handler_drop.kl gains a second error, "the `every` handler drops
the old value here, which this assignment replaces (a `String`)" at `A =
s;` (still refused; added by the tools review, MINOR 5).

**The governing-rule check** (A8; main's klc, e237454's source, against
A's, every program of main: tests/run, tests/hw, examples, tests/debug,
tests/checked and the guide's 264 programs, 654 in all, each built for
its first target with `--emit-ll`; the tools review reran it on all three
targets and in checked builds, 3,270 builds, with the same result but for
unsafe_list, and its counts are these, corrected by MINOR 5): 565
identical IR and diagnostics (490 that build, 71 that both refuse, the
guide's `fail` examples among them, and 4 of the 5 `--lib` programs); 0
refused by A only (of the repository's programs: a program of a user's
may be, chapter 6's "Programs from before automatic drop"); 7 with new
warnings only (D23's gone from generics_drop and the guide's chapter 10
example; the all-zero warning on traits_review_a_clone_drop,
traits_review_a_nested_drop, traits_review_a_zero_padding, traits_tour,
tests/debug/traits_review_d: with traits_drop's, which comes with IR
changes, below, six of the seven §27.4.1 predicted, tests/lsp/traits_review_c
got the attribute instead); and 82 whose IR changes, each by inserted
drops (`KLC_DUMP_DROPS=1`): the 74 listed below (unsafe_list among them)
and main's versions of the 8 programs A gives `forget` (leak_report,
methods_receiver_forms, checked_free_middle, checked_print_freed,
checked_print_seq, checked_print_top_string,
traits_review_b_checked_panic, tests/checked/paths: drops and escape
warnings under A, as §27.6 said). (A's own versions of those 8, and 8 new
tests, are 16 programs main can't build: not among main's 654.)

- *Through the library only* (26 programs): os.File's `read_line` and
  `read_rest` drop the old value of `self.ahead` when they `alloc` the
  buffer (null there at run time; §27.7 said only the programs reading
  files by lines, but every program whose build reaches either function
  includes them): c_library, every_fast_tick, extern_never_returns,
  main_result_errno, os_args, os_eprint, os_exit, os_exit_range,
  os_prompt, os_stdin, os_stdin_big, os_stdin_empty, os_stdin_end,
  os_time, print_eprint, print_os_error, ten of the guide's chapter 13
  programs; and the programs below that use `os` change through it too.
- *Leaks fixed* (the program's own owners never freed): block_value_ap1,
  block_value_fb2, fb3, fb4 (these with a write-back: a block's value
  moved on some passes), fixes_review_formatter_pass, ranges_step,
  range_values, traits_prelude (11 drops), generics_bounds, dyn_sort,
  dyn_align8, at_patterns, at_guard_views, nested_owners, option_review,
  tagged_unions, traits_basic, assert_fail_msg (a value alive at a panic
  in a checked run), panic_builtin, checked_print_nested_str, format_early_return
  (a matched temporary's remainder), os_path_nul (four remainders),
  tests/debug/generics, generics_modules, the guide's chapter 6 (L869,
  L957), 7 (L340: AD7's `let _`), 10 (L306) and 13 (L392) examples.
- *On error paths the tests don't take* (each `return`/`?` exit drops what
  it leaves): os_files (8 locals over 32 exits), os_file_empty,
  os_leak_file, os_permission, os_pipe, option_owners.
- *Empty at run time* (a place emptied where the analysis doesn't see, or
  a top-level variable's first value): the assignments in generics_enums
  (`Tree.insert`), generics_owners and methods_owners (`Stack.pop`, a field
  set after its items were taken through `self`), methods_owners
  (`Node.push`), linked_list (`remove_odd`, through a raw pointer),
  let_patterns, globals (`next = alloc(Point)`: null the first time),
  traits_drop (`Stack.clear`: `self.items = shrink(take(&self.items))`),
  unsafe_list (`push_back`'s `l.head = n`: null at run time; on every
  target; missing from A8's list, added by the tools review's MINOR 5; A
  dropped at `l.tail.next = n` too, a store through a raw pointer, which
  drops nothing since §27.19's M1, AD51).
- *Only after a panic that comes first*: alloc_len_panic, oom_panic,
  null_deref_panic, dyn_index_panic, review5_nested_null.

**Behaviour** (A8; each tests/run and examples program for x86 that needs
no input, built `--leak-check` by both and run): 272 same output and exit
status; 10 with a lower leak report; none higher; the 5 that differ are
checked-only programs (checked_print_freed, checked_print_seq,
checked_stale_slice, checked_stale_str, checked_use_after_free) whose non-checked
builds read freed memory, by design, in both. The checked runs, bare metal
and the board's builds are the suite's (all pass). This holds for the
sources as A changed them: main's own tests/run/methods_receiver_forms.kl
(leak-free on main) aborts under A with "free(): double free detected"
(x86 -O2; checked: "double free (dropping `b`)"), the case §27.6 names,
which A's version fixes with `forget(b)` and which the escape warning
flags (the tools review's MINOR 5).

**The cost** (A8; autodrop_cost.kl against the same program freeing by
hand, ~/.cache/kl-autodrop-tmp/twins/cost_by_hand.kl): IR 5509 lines
against 5743 (-O2); `.text` 56306 bytes against 56386 on x86-64 and 74156
against 74316 on klausscpu-linux; 16,704,122 instructions against
16,905,739 on klausscc (bare metal, -O2: the list's drop loop is
shorter than the hand-written `take`/`free` loop). Compile time: 400
programs' front ends and lowering in 2.51 s against main's 2.41 s.

**Not done, or done differently**: the escape warning follows views by
their form, not the loans (AD43); its fixes aren't offered before an
assignment; the checked report doesn't test a type whose zero test needs
a loop (AD45); a `let` pattern of several names drops its `_` parts at
the block's end (AD40). Every other item of §27.12 is built.

### 27.19 The review's fixes: core

Two independent reviews of A as built (10edfa8), 2026-11-26: the core
review (soundness and code generation,
~/.cache/kl-autodrop-review/built/core.md, repros in .../core/repro/: 1
BLOCKER, 4 MAJOR, 1 MINOR, 1 NIT) and the tools review (tooling and
docs, .../tools.md). This part is the core review's fixes, with the
tools review's D2 and MINOR 8 (code in the core's area); the tools
review's other findings are fixed separately (their part follows). Each
fix has regression tests: the review's repros, with the output of a
Rust twin compiled by rustc (edition 2024) where Rust applies; the twins
are in ~/.cache/kl-autodrop-tmp/fix/ (*.rs).

- **B1 (BLOCKER), a `defer` reading a dropped local**: at a `return` (so
  at `?`) and the body's end, borrow.rs ran every frame's deferred
  statements, then the returned view's use, then every drop (AD42), while
  the code interleaves them by position: `defer print(v); let s =
  format(..); v = s;` was accepted and read freed memory; a view of a
  global's heap could live across a user `Drop` the same way. **Fixed**
  (A8): every exit runs the frames in code order (`Phase` is gone), and
  the returned view's use comes after them all; its duplicate of D4's
  error is dropped by AD41's rule (one error per loan), so no tests/fail
  output changed. The review's four repros are in
  tests/fail/autodrop_views.kl.
- **M1 (MAJOR), `*r = v` dropping garbage**: an assignment through a raw
  pointer dropped the old value (`Plan::Whole` for a place the analysis
  doesn't follow), freeing garbage when the memory came from `c.malloc`
  or was recycled; main's leak-clean programs aborted. **Fixed** (A9,
  AD51): a store through a raw pointer (`*r = v`, `(*r).f = v`, `(*r)[i]
  = v`, `xs[i] = v` of a `[]raw T`: every `Place::Untracked`) drops
  nothing, as Rust's `ptr::write`. Through a view (`*p = v`, `p: *T`) the
  old value is still dropped. The old value is dropped by hand with
  `take(&*r);` (chapters 6, 15, 20). tests/run/autodrop_raw_store.kl.
- **M2 (MAJOR), the list loop's order**, and the tools review's **MINOR
  8**, a list whose box is in a field struct recursing: **fixed** (A10,
  AD52). The loop is used only when every step from the node to its box
  takes the last part of its struct (or variant) that owns anything, so
  that the loop's order is the recursion's (Rust's, and main's
  `drop(x)`); otherwise W's recursion. The way may go through fields and
  values of other structs and enums (`link: Link` holding the box, an
  `Option<box T>` in a field struct, an enum's value holding a struct),
  whose `Drop`s run on the way, before their parts, as in the
  recursion. The shapes A looped emit the same code (no recorded IR
  changes). tests/run/autodrop_list_order.kl (each shape's order, as
  rustc's twin prints it, every target), autodrop_list_long.kl (three
  1,000,000-node lists through field structs, x86: A's klc overflowed
  the stack).
- **M3 (MAJOR), owners lent out of a branch refused**: **fixed** (A14,
  AD53). A pass before the borrow checker (src/hoist.rs) finds each `if`,
  `match` or block whose value lends an owner made on the way to it
  (through block tails, `if` branches and `match` arms, at any depth) and
  keeps the owner in a hidden local made empty before the construct:
  `{ let lent$ = []; if c { lent$ = format(a); lent$[..] } else { "-" } }`.
  The local is a temporary of the enclosing temporary scope (as a
  method's receiver, `self$`); for a `let`'s value it is the block's
  (`let$tmp`), so AD6's lifetime extension reaches through branches as
  Rust 2024's does. A local the branch declares and lends as its value
  (`{ let s = ...; s }`, an arm's binding) is moved into the hidden local,
  as Rust's block moves it out. A function's returned value is left
  alone (D4's error). This answers the tools review's D7 too (the
  extension now reaches the branches the docs implied).
  tests/run/autodrop_lent_branches.kl (rustc's output for its twin, every
  target), and a statement's lent value kept past it in
  tests/fail/autodrop_views.kl.
- **M4 (MAJOR), a local in flight leaking**: `f(x, g()?)`, `P { a: x, b:
  g()? }` leaked `x` (borrow.rs's `consume` ignored places). **Fixed**
  (A11, AD54): a local's value moved as an operand is a temporary of the
  statement from its move until what it is given to consumes it, so an
  exit a later operand takes drops it, as in Rust. The lowering copies
  the moved value into a slot of its own (the local may get a new value
  before the exit); a value written back is in flight as well
  (`H::Temp(H::MoveOut(x))`). Only programs with such an exit change.
  tests/run/autodrop_in_flight.kl (every operand form and exit kind,
  partial moves, a local renewed before the exit, a write-back; rustc's
  output for its twin).
- **N1 (MINOR), spurious live-zero reports**: **fixed** (A12, AD56). A
  `match` binding taking the whole matched local by value clears its live
  flag; `swap` exchanges two locals' flags, and clears a local's swapped
  with another place (it may now hold an empty value).
  tests/run/autodrop_live_flags.kl compares the merged output of checked
  builds. (Kept when T1's rescope was reverted.)
- **T1 (NIT), the `if let` scrutinee's temporaries**: **declined**
  (AD55, decided by Claude, approved by Graham on 2026-11-26; the supervisor's ruling
  under the governing rule). Rust 2024 drops them before the `else` block,
  and at the end of the then block; that refuses programs main accepts (a
  then value viewing one: `print(if let Some(w) = first(format(..)) { w }
  else { "" })`). Kl keeps the statement's end (Rust 2021's order), as A
  did. A12 built the rescope; it is reverted on the merge (A16).
  tests/run/autodrop_iflet.kl: the review's program and that `print`,
  with the statement-end order.
- **Tools D2, an owner temporary cast to a raw slice dropped**:
  **fixed** (A13, AD57): `format(..) as []raw u8`, `mk() as []raw T` of
  a `[dyn]` take the temporary, as `alloc(T) as *raw T` does (AD9).
  tests/run/autodrop_raw_temp.kl (every owner kind, kept in a local and a
  global, given back as an owner again).

**Decided by Claude, approved by Graham on 2026-11-26:**

- **AD51. A store through a raw pointer drops no old value** (Rust's
  `*r = v` drops; its `ptr::write` doesn't): Kl's unsafe idiom writes into
  C's or recycled memory, which holds no value, and main's leak-clean
  programs must keep working; Kl has no `ptr::write` to offer instead.
  `take(&*r);` drops an old value by hand.
- **AD52. The list loop only where it keeps the order** (the last owning
  part at every step), through structs, enums and `Option`s on the way;
  recursion otherwise, so a long list whose box isn't last still recurses
  (a limit in chapters 6 and 20). The alternative, a loop that reverses
  the links to drop the later parts on the way back, keeps the order with
  no stack but costs a second pass; left for later.
- **AD53. Owners lent out of a branch live as the construct's value**, by
  a rewrite into hidden locals rather than by coercing the construct's
  value outside it: lending into the branches is what makes `if c { s }
  else { t }` borrow the locals in place (main's meaning), and a branch
  giving a view (`"lit"`) can't be coerced from outside. The hidden
  local's empty value makes the drop a no-op on the paths that don't fill
  it.
- **AD54. A local's value in flight is a temporary** (AD34 for places),
  copied into a slot of its own where an exit may drop it; `x;` as a
  statement now drops `x` there, as Rust does.
- **AD55. T1 declined: an `if let`'s scrutinee's temporaries live to the
  end of its statement** (Rust 2021's order; Rust 2024 drops them before
  the `else`, which refuses programs main accepts). A known limitation
  (chapter 20); observable only through a `Drop`'s order, and through
  what a then value may view.
- **AD56. `swap` exchanges the live flags** of two locals and clears a
  local's swapped with any other place (it may hold an empty value; the
  report is only given when sure).
- **AD57. A raw slice made from an owner temporary takes it**, as a raw
  pointer does (AD9), for every owner.

**IR.** tests/ir.sums: unsafe_list (three targets) changed in A9: its
`unsafe { l.tail.next = n; }` no longer drops the old value (M1); every
other recorded program's IR is unchanged; new entries for the new tests.

**The comparison** (the tools review's 3,270 builds: every program of
main, 654, with each file's flags, for x86_64-linux, klausscpu-linux and
klausscpu-none, and checked for x86 and bare metal; main's klc, A's at
10edfa8 and this one; ~/.cache/kl-autodrop-tmp/cmp/), rerun on the merged
head (A17, with the tools review's fixes and T1 declined): **none
refused**; the 530 builds main refuses are refused with main's message.
IR: 2,399 builds have main's, 331 A's (the drops §27.18 lists), and 10
neither: tests/run/unsafe_list and the guide's chapter 6 L869 (five
builds each), whose raw store no longer drops (M1), and whose other
drops are A's. Diagnostics: A's in every build; main's except 55
builds of 11 programs with A's warnings (§27.18): the all-zero warning
(traits_drop, traits_review_a_clone_drop, _nested_drop, _zero_padding,
traits_tour, tests/debug/traits_review_d), D23's warning gone
(generics_drop, the guide's chapter 10 L355), and the escape warning on
main's versions of checked_free_middle, methods_receiver_forms and
tests/checked/paths. (Before
the merge, with T1's rescope, the guide's chapter 7 L340 differed from
A's by the location of one drop; it is A's again.)

**Tests.** `cargo test` 6012/6012 and 131 unit tests, debug and release
(A17, merged); editors/vscode-test 62 + 13 + 53;
the new run tests run on x86 (-O0, -O2, `-g`, checked), klausscpu-linux
(built) and bare metal on klausscc (autodrop_list_long on x86 only).
**The verification's findings** (2026-11-26, at 8d9ce5c:
~/.cache/kl-autodrop-review/built/core-verify.md, repros in
core-verify/repro2/, and tools-verify.md). B1, M1, M2, M4 and N1 fixed,
M3 partly, T1 declined as recorded; new: one blocker, one major, two
minor; tools: one minor, one nit, MINOR 5's leftovers. Fixed in A18:

- **NB1 (BLOCKER), a block's local read after its drop**: the value of a
  block, `if` or `match` that is a local declared on the way (`print({
  let a = format("aaaa"); a })`), or a part of one or of a temporary, was
  read in place (`print`, `format`, `os.eprint`, `==`, `!=`, `<`,
  `clone`, a program's `Display`/`PartialEq`, `append` to a String: the
  operands borrow.rs evaluates as reads, `aliases`) after the block had
  dropped it: garbage, `"aaaa" == "bbbb"` true, a checked panic. hoist.rs
  now also rewrites a construct read in place whose values are not all
  made fresh: each value that isn't an outer place's is moved into a
  hidden local (`lent$`, a temporary of the enclosing statement), so the
  construct's value is read from it, as Rust's block moves the local out
  and the statement drops it. Audited consumers: every operand borrow.rs
  reads in place (the list above, a fixed array a `for` copies); every
  other consumer (an argument by value or by view, a literal's field,
  `let`, an assignment, `return`, `break`, `match` and `if let`, `.len`,
  an index, a by-view or by-value receiver, `drop`, `forget`, `free`, a
  raw cast) takes the value (moved, or lent and hoisted by M3), as the
  probe shows. tests/run/autodrop_block_values.kl (every consumer, main's
  output, 0 outstanding, every target), autodrop_block_values_os.kl
  (`os.eprint`, x86 and linux).
- **M3-r (MAJOR), a field of an owner temporary in a branch refused**:
  `show(if c { mkw(1).s } else { "lit" })`, `{ mkw(2).s }`, `let v: str =
  if c { mkw(3).s } else { "lit" }` compiled on main. hoist.rs now takes a
  value under fields, elements and boxes of a temporary too. It moves the
  value itself out when it can (fields and boxes of types without a
  `Drop`: Rust's order, the rest of the temporary dropped where it was);
  else, and for a `let`'s temporary (Rust's extension keeps the whole
  temporary), the temporary itself. tests/run/autodrop_lent_branches.kl
  gains the cases (rustc's output for its twin).
- **NM1 (MINOR), a leak in `print(if c { mk().f } else { format(..) })`**:
  the branch made fresh was never dropped when another branch's value is
  read in place; NB1's rewrite keeps it in a hidden local too.
- **M1-b (MINOR), a store through a view made from a raw pointer drops
  garbage**: Rust's rule kept (a store through a view drops the old
  value), with a warning where a writable view of a type that owns is made
  from a raw pointer: `r as *T`, `r as []T`, `&*r`, `&(*r).f`, an element
  of a `[]raw T`, a `var self` method called on `*r`; not for `take(&*r)`,
  `swap` or a read-only view (AD58). It fires in the repository on
  tests/run/autodrop_raw_store.kl (`let p: *Node = &*r;` over a valid
  `Node`, recorded) and tests/checked/paths.kl's case 12 (`append(&r.items,
  1)` over freed memory, the case's point, recorded), and on nothing else
  (tests, examples, the guide's programs). A store through a raw pointer
  at any depth (`(*r).b.name = v`, through a box the memory holds) stays
  `ptr::write` (AD51): the old value leaks unless taken out first,
  documented. tests/run/autodrop_raw_view.kl (the forms, their warnings).
  Chapters 6, 15, 20.
- **Tools N1**: tests/checked/paths.kl's two escape warnings recorded in
  its `// warning:` lines (the suite's checked_paths now checks such
  lines) and in §27.20's list.
- **Tools N2**: the escape warning's "dropped here" is at the exit again
  (the brace, the `return`, ...), with "after this deferred statement,
  which runs first" as a note: running a deferred statement no longer
  moves the span of the drops after it (`Ev::Drop`'s `after`).
  tests/run/autodrop_escape_defer.kl.
- **Tools MINOR 5's leftovers**: OPEN_ITEMS' A row takes §27.18's counts
  and its qualified behaviour claim (main's methods_receiver_forms);
  §27.18's unsafe_list line says only `l.head = n` drops now (AD51).
- **The governing rule's wording** (AD59): the output and exit status stay
  the same for programs whose leak check is clean on main *and* whose
  values with a user `Drop` are all moved or dropped explicitly: a `Drop`
  value never dropped on main now runs its `drop` (the verification's
  note: `a;` of a heapless `Drop` value prints its drop, and so does every
  automatic drop of one since 10edfa8), which is RAII's point; none in the
  repository. Stated in §27's goals and OPEN_ITEMS.
- **Notes, not changed**: AD52's recursing list shape still overflows on a
  1,000,000-node list (documented); main leaked that list.

The 3,270-build comparison rerun at A18: none refused; IR as at A17
(changed from A's only in unsafe_list and the guide's chapter 6 L869, M1:
NB1's, M3-r's and NM1's rewrite changes no program of main); diagnostics
A's everywhere but main's tests/checked/paths.kl (five builds), which
gains M1-b's warning at its case 12. Tests at A19: `cargo test`
6053/6053 and 131 unit tests, debug and release; editors/vscode-test 62
+ 13 + 53.

**The second verification** (13a4254, core-verify2.md, repros in
core-verify2/repro3/): NB1, M3-r and NM1 fixed, M1-b as designed; two new
findings, fixed in A21:

- **NG1 (MAJOR), invalid IR at a scalar instance**: NB1's hidden local in
  generic code (`print({ let a = x; a })`, `{ let u = a; u } == { let v =
  b; v }` with `x, a, b: T`) was given `H::Null`, which an instance at
  `i64`, `bool`, `f64` or a C-like enum lowered to `store i64 null`:
  clang refused the program, which main builds. The lowering now gives
  `H::Null` of such a type its zero (main's programs have `null` only of
  pointers: their IR is unchanged). Audited: the other empty values A
  writes are per instance already (a write-back's `store_zero` by the
  instance's type, `take`'s zero bytes; live flags are i1).
  tests/run/autodrop_generic_block_values.kl: every kind of instance
  (scalars, a struct, a tagged enum, a tuple, an array, an `Option`, a
  box, a String), main's output, 0 outstanding, every target.
- **NN1 (NIT)**: `&(*r).name as *raw String` makes a view only to cast
  it back to a raw pointer; AD58's warning no longer fires there
  (tests/run/autodrop_raw_view.kl).

The comparison rerun at A21: the same as at A18 in every one of the
3,270 builds (none refused; IR changed from A's only in unsafe_list and
the guide's chapter 6 L869, M1; main's tests/checked/paths.kl gains
AD58's warning). Tests at A21: `cargo test` 6064/6064 and 131 unit
tests, debug and release; editors/vscode-test 62 + 13 + 53.

**The third verification** (de9bb7c, core-verify3.md): NG1 and NN1
fixed; generic read-in-place and write-backs checked at every kind of
instance; one new finding, fixed in A23:

- **N3 (MINOR), a false checked report**: hoist.rs's hidden temporaries
  were live from their `let` (of the empty value) in checked builds, so a
  branch not taken left one all zero and live, and AD31 reported "a live
  `P` is all zero (dropping a method's temporary receiver)" at the
  statement's end. A `let` of the empty value (`null`, `[]`) now leaves
  the live flag clear; the assignment that fills it sets it, as any
  assignment of a whole local does. The report names it "a temporary".
  Checked builds only (no recorded IR changes).
  tests/run/autodrop_hoist_live.kl checks the merged output (no report)
  on every target; 13a4254's klc gave three false reports there. An
  all-zero value a branch does give is still reported.

Tests at A23: `cargo test` 6075/6075 and 131 unit tests, debug and
release. The board kits rebuilt from d922b91 and run on the board: Linux
692/692 normal and checked, the board's klc 91/91, bare metal 10/11 normal
and checked (reaction needs a person), board-check --boot 17 PASS after
the reload from flash; /usr/bin/klc on the board updated. (An earlier run
on 8d9ce5c's kits failed one Linux program, every_print, 679/680: its IR is
main's, and it passed 30 of 30 when rerun on the board; a timing race in
the test, its 5 ms timer firing before the first print. Flaky, not A's.)
Merged 1f670af (2026-11-26).

**Decided by Claude, approved by Graham on 2026-11-26:**

- **AD58. A warning at a writable view of owning memory made from a raw
  pointer** (Rust's rule for the view's stores kept): the alternatives
  were dropping nothing through such views too (a view that sometimes
  doesn't drop is a hole Rust doesn't have) or saying nothing (main's
  programs initialising C memory through a `var self` method then abort
  with no hint).
- **AD59. The governing rule's behaviour half** covers programs whose
  `Drop` values are all moved or dropped explicitly on main.
- NB1's and M3-r's rewrite moves a value out of what holds it when Rust
  would (the rest dropped where it was), and keeps the whole holder when a
  `Drop` or an element is in the way (E0509 would refuse the move, and the
  program compiled on main).

### 27.20 The review's fixes: tools and docs

The review of A as built (2026-11-26, ~/.cache/kl-autodrop-review/built/:
tools.md, its probes under tools/) has a tools-and-docs part (tag
`tools`: 3 MAJOR, 12 MINOR, 4 NIT). Its D2 and MINOR 8 are the core
fixes' (branch `autodrop`); the rest are fixed on branch `autodrop-tools`
(At1, At2), each with tests. No program's IR changes (tests/ir.sums as
it was; the escape warning and the docs only).

- **D1** (MAJOR; `d as []raw T` of a local `[dyn]T` or String gave no
  escape warning, and the program read freed memory): the cast is lowered
  as a `Slice` of the owner (check.rs), not a `Retype`, and borrow.rs's
  `Slice` branch didn't call `escape_of`. It does now, for a place;
  tests/fail/autodrop_escape.kl has the review's `[dyn]i64` and String.
  (The same cast of an owning temporary is D2.)
- **MINOR 1** (the escape fixes broke programs): `escape_warnings` offers
  them at a block's end only when the block gives no value (its typed
  tail is absent, or `()` and a braced `if`/`match`), and at a
  `return`/`break`/`continue` only when it is a statement (after `;`, `{`
  or `}`) whose value reads neither the local nor any view (a view may be
  of the local; conservative). lsp_tests.rs `quick_fix_escape_applied`
  applies every fix offered in tests/lsp/escape_fixes.kl (the review's
  `return buf.len;`, `if`/`match` tails, an arm's `return`, `break` with
  a value, a view in the value; 12 fixes offered, none where they would
  break the program) and tests/fail/autodrop_escape.kl (26), and checks
  each leaves one warning fewer and no new diagnostic.
- **MINOR 2** (the escape warning's false positive and negatives):
  - A view local's owners (`view_roots`) are updated at an assignment:
    replaced when the assignment is at the depth of blocks of its `let`
    (it happens on every path from there), added to when it is in a block
    within (on some paths: both may be viewed). *Decided by Claude, approved by Graham
    on 2026-11-26*: a flow-insensitive approximation, as AD43's "by
    their form" is; the loans would be exact.
  - `roots_of` (borrow.rs) follows, beside the forms it had, a view local's
    owners, a block's, `if`'s or `match`'s value, and a call returning a
    view (its `sources_of` arguments; a function value's, every view
    argument). `raw_sources_of` uses it in the callee too (a view local
    made from a parameter, `let v = b[1..]; &v[0] as *raw u8`) and is
    transitive: a call in the body of a function whose own summary takes
    an argument rooted at a parameter (`ptr_of2(b) { ptr_of(b) }`), to a
    fixed point by recursion (a recursive cycle adds nothing more). A call
    of a function value returning a raw pointer is an escape of every view
    argument, as a C function's is (AD36).
  - *Decided by Claude, approved by Graham on 2026-11-26*: what a C function or a
    function value is given counts by its form only, not through a call
    that returned the view: `strdup(c.ptr(name))` (chapter 15's example)
    copies, and following `c.ptr` made it a false positive (the full suite
    found it). AD36's "every view parameter" of a C function is a guess;
    keeping it to the forms it had keeps the guess where it was.
  - What it fires on in the repository, besides the programs §27.18 lists
    (added after the tools verification's N1): tests/checked/paths.kl,
    A's version, gets two warnings at `main`'s end ("`d` is dropped here,
    ..." and the same for `st`): `moved_slice(&d)` and `moved_str(&st)`
    return a raw slice made from their view parameter, which the summary
    now sees, so each call is an escape. The pointers are dead long before
    the drop (they are used only inside their cases), which the warning
    can't see (it follows the form, not what flows); `forget` would only
    leak them. Recorded as the program's `// warning:` lines (checked by
    the suite's checked_paths since A18).
  - The review's NIT within it: a local whose type owns no memory, only a
    `Drop`, is told "`t` is dropped here, running its `Drop`, and a raw
    pointer was made from it", with a help to match.
  - What remains (chapter 20's Known limitations): a view stored (in a
    struct, a global, an `Option`) and read back, a raw pointer copied, an
    owner made from one; a view reassigned in a loop after the raw pointer
    is made (program order); and a function's summary is by form, not by
    what flows to its result (any raw pointer its body makes from a view
    parameter counts).
- **MINOR 3** (hover said "moved on every path" for names a `let` pattern
  or a `let ... else` binds): such a name is two locals with one span, the
  pattern's (moved into the other) and the program's; drops.rs
  `hover_texts` now gives each span the text of whichever of them is
  dropped. `if let` and `while let` bindings say "at the end of its `if
  let` block" / "`while let` body" (the review's NIT). lsp_tests.rs
  `hover_drops_and_forget` covers `let (a, _)`, `let (b, c)`, `let Some(t)
  = ... else`, `let P { a: pa, b: pb }`, a use, `if let`, `while let`.
- **MINOR 4, D3, D5–D9** (stale docs): src/doc_builtins.rs (the memory
  group, `format`, `append`, `alloc`, String, `[dyn]T`, box, the traits
  group, `Drop`: it runs at every drop, never at `free` or `forget`);
  lib/os.kl (`read_all`, `read_file`, `os.exit`: owners aren't dropped)
  and lib/c.kl (`c.string`, the module example), each comment rewritten
  on its own lines so no line moves (debug information and panic
  locations, hence the IR, unchanged); the guide's chapter 6 (`free(b)` of
  a box, lifetime extension), 10 (assignment drops the old value; don't
  `free` a `[dyn]T` in generic code), 11 (`alloc` and the all-zero rule),
  15 (the two casts), 18 (a `None` the compiler can see), 20 (D3's
  sentence, generics, lifetime extension, the temporary message's
  variants, the escape warning's variant, the at-a-glance example without
  `defer free`), 21. D7: lifetime extension is described as the core fix
  builds it, through the tails of blocks, `if` branches and `match` arms,
  as Rust 2024 (1.79) does; the guide shows no tested example of the
  branch form, which this branch alone doesn't compile.
- **MINOR 5** (§27.18's lists and counts): unsafe_list and
  traits_handler_drop are added; the counts are corrected (from the
  review's all-target data: 565 + 7 + 82 = 654); the behaviour claim says
  it holds for A's sources, not main's methods_receiver_forms.
  OPEN_ITEMS §1e's "outputs and exit statuses unchanged" wants the same
  qualifier: left to the supervisor (OPEN_ITEMS is the core branch's).
- **MINOR 6** (no list of what A refuses): the guide's chapter 6 has
  "Programs from before automatic drop" (chapter 20's Drops points to it,
  README's A section names them): a view outliving its block or arm, a
  view of a temporary kept past its statement (through a call, assigned
  to a `var`, of a method's temporary receiver), E0509, a view of a
  top-level owner across a drop that runs a `Drop`, a handler's drop that
  frees memory; and two changes without an error (a raw pointer to an
  owner then dropped: the escape warning; a second owner made through a
  raw pointer: a double free). Each with its fix, checked against main's
  klc (edd4826, which accepts each) and this one. Lending an
  `if`/`match`/block value, accepted again by the core fix (M3), isn't
  listed. *Decided by Claude, approved by Graham on 2026-11-26*: these refusals are
  what RAII's soundness needs; Rust refuses each.
- **MINOR 7** (lldb `step` at a dropping brace): documented, the same in
  chapter 21, README and kl_lldb.py's comment: `step` stops in the `Drop`
  of a local whose own type has one; a `Drop` run for a part (a field, a
  payload, an element, a box's value) may be stepped over, differently on
  the PC and bare metal; a breakpoint on `Drop<T>.drop` always stops.
  *Decided by Claude, approved by Graham on 2026-11-26*: not changed in the code. The
  helpers' debug information (no step-avoid, `artificial`, line 0) is IR
  of every `-g` build, which this branch was not to change, and lldb's
  stepping through line-0 code is its own heuristic, no surer.
- **MINOR 9** (`#[allow(` completion claimed, not built): built,
  lsp_traits.rs: `allow(all_zero_drop)` after `#[`, `all_zero_drop` in
  `#[allow(` (none once written); lsp_tests.rs
  `completion_allow_all_zero_drop`; chapter 21.
- **NIT 10** (`alloc(T)` of a `Drop` type is all zero, silently):
  documented (`alloc`'s built-in text, chapters 6, 11, 20's Known
  limitations, README). *Decided by Claude, approved by Graham on 2026-11-26*: no
  warning, since `alloc` then a field's value is the ordinary way to fill
  a box, and a warning at each `alloc` of such a type would fire on most
  of them; Rust has no zeroed `Box::new`.
- **NIT 11**: the `unused mut` in drops.rs is gone (and one the fixes had
  added in borrow.rs).

**Status.** At1 c994d53 (the code and its tests), At2 (the docs, this
section). `cargo test` 5918/5918 and 131 unit tests (129 before: `quick_fix_escape_applied`, `completion_allow_all_zero_drop`), debug and release. editors/vscode-test 62 + 13 + 53
passed. No IR hash changed. The board kits were not built (the
supervisor's, after the merge).

## 28. Milestone I: generic traits

The brief (OPEN_ITEMS.md §1f, Graham 2026-11-30; ~/.cache/kl-brief-i-design.md):
generic traits (`trait From<T>`, several `impl`s of one generic trait for one
type), default type parameters (`Add<Rhs = Self>`), associated types (`type
Item;`, projections on `Self` and on a bounded `T`, equality bounds
`Iterator<Item = u8>`), associated constants, `where` clauses and a qualified
form for ambiguity; and the library they make possible: the operator traits,
so that `+`, `-x`, `+=` and `[]` work on user types; `From`/`Into` and
`TryFrom`/`TryInto`; `Iterator`, with `for` over a user type and adapters and
consumers that need no closures; `lib/fixed.kl`, a Q16.16 `Fixed`, with an
example measured against `f64` on the emulator. Not in I: `dyn Trait`,
closures (and the adapters needing them), a growable `Vec`, `sort`, `Default`,
`Hash`.

**The governing rule** (Graham's, as for W and A): no program that compiles on
main today is refused, changes behaviour or changes diagnostics, and every
tests/ir.sums hash stays: operators, conversions, `as`, `?` and `for` on
built-in types lower exactly as now. Invariant 1 (§28.14) lists every
observable difference the design leaves (all in tool output and in the
diagnostics of programs main refuses); there is no exception for a program
main accepts.

This section is the design, written before the build (I0) for an independent
review and revised after it (I0b: §28.17 answers each finding, and the body
says what the answers changed); nothing here is built. It builds on W (§25), whose reservations it
fills: §25.2's refusals of generic traits, associated types and constants and
`where`; §25.7's coherence, extended to trait arguments; §25.12's "left for
later" (iteration, operators, conversions). It keeps W's structure: traits are
Kl source in klc's libraries, built-in implementations are klc's existing
operations, and every trait call is resolved by monomorphization (U's §23.6,
W's B2). The brief's ten questions are marked **Q1**–**Q10** where they are
answered; every open choice is in "Decisions" (§28.16) as "decided by Claude,
for Graham to review", with its reason.

### 28.1 What I adds, in one program

```kl
use num;
use ops;

/// A 2-D vector of any number type.
struct V2<T> { x: T, y: T }

impl<T: ops.Add<Output = T>> ops.Add for V2<T> {
    type Output = V2<T>;
    fn add(self: Self, o: V2<T>) -> V2<T> {
        V2 { x: self.x + o.x, y: self.y + o.y }
    }
}

impl<T: ops.Mul<Output = T> + Copy> ops.Mul<T> for V2<T> {
    type Output = V2<T>;
    fn mul(self: Self, k: T) -> V2<T> {
        V2 { x: self.x * k, y: self.y * k }
    }
}

impl<T: ops.Add<Output = T> + Copy> ops.AddAssign for V2<T> {
    fn add_assign(var self, o: V2<T>) {
        *self = *self + o;
    }
}

impl<T> From<(T, T)> for V2<T> {
    fn from(p: (T, T)) -> V2<T> {
        V2 { x: p.0, y: p.1 }
    }
}

/// A type with a zero.
trait Zero {
    let ZERO: Self;
}

impl Zero for i64 { let ZERO: i64 = 0; }
impl Zero for f64 { let ZERO: f64 = 0.0; }

/// The dot product of two slices of one length.
fn dot<T>(a: []const T, b: []const T) -> T
where
    T: Zero + ops.Add<Output = T> + ops.Mul<Output = T> + Copy,
{
    var s = T.ZERO;
    for i in 0..a.len {
        s = s + a[i] * b[i];
    }
    s
}

/// Cells, indexed by (column, row).
struct Grid { w: i64, cells: box []u8 }

impl ops.Index<(i64, i64)> for Grid {
    type Output = u8;
    fn index(self, at: (i64, i64)) -> *const u8 {
        &self.cells[at.1 * self.w + at.0]
    }
}

impl ops.IndexMut<(i64, i64)> for Grid {
    fn index_mut(var self, at: (i64, i64)) -> *u8 {
        &self.cells[at.1 * self.w + at.0]
    }
}

/// The Fibonacci numbers below `limit`.
struct Fib { a: u64, b: u64, limit: u64 }

impl Iterator for Fib {
    type Item = u64;
    fn next(var self) -> Option<u64> {
        if self.a >= self.limit {
            return None;
        }
        let v = self.a;
        self.a = self.b;
        self.b += v;
        Some(v)
    }
}

fn fib(limit: u64) -> Fib {
    Fib { a: 0, b: 1, limit: limit }
}

enum Bad { Range(num.TryFromIntError) }

impl From<num.TryFromIntError> for Bad {
    fn from(e: num.TryFromIntError) -> Bad { Bad.Range(e) }
}

fn byte(n: i64) -> Result<u8, Bad> {
    let b: u8 = n.try_into()?;           // the TryFromIntError becomes a Bad, by `From`
    Ok(b)
}

fn main() {
    var v = V2.from((1, 2));             // V2<i64>, by `From<(T, T)>`
    v += V2 { x: 10, y: 20 } * 3;        // `Mul<T>`, then `AddAssign`
    print(v, "\n");                      // V2 { x: 31, y: 62 }
    let xs = [1, 2, 3];
    let ys = [4, 5, 6];
    let fs = [0.5, 1.5];
    let gs = [3.0, 2.0];
    print(dot(xs[..], ys[..]), " ", dot(fs[..], gs[..]), "\n");   // 32 4.5
    var g = Grid { w: 4, cells: alloc([]u8, 12) };
    g[(1, 2)] = 7;                       // `index_mut`
    g[(1, 2)] += 1;                      // `index_mut`, then u8's own `+=`
    print(g[(1, 2)], "\n");              // 8, through `index`
    let total: u64 = fib(100).sum();
    print(fib(100).count(), " ", total, " ", fib(100).last(), "\n");   // 12 232 Some(89)
    for (i, f) in fib(100).enumerate().skip(9) {
        print(i, ":", f, " ");           // 9:34 10:55 11:89
    }
    print("\n", byte(200), " ", byte(300).is_err(), "\n");       // Ok(200) true
}
```

`v + w` on a `V2<i64>` is a call of `ops.Add`'s `add` for `V2<i64>`, resolved
when the instance is made, as W resolves `x.area()`; `s + a[i] * b[i]` in
`dot<i64>` is the same `H::Binary` a hand-written `i64` body has, because
`i64`'s `Add` is klc's built-in implementation, the operation itself. `T.ZERO`
is the constant of `T`'s `impl Zero`. `g[(1, 2)] = 7` calls `index_mut` and
writes through the view it returns. `for (i, f) in ...` calls `next` on an
`iter.Skip<iter.Enumerate<Fib>>`, lib/iter.kl's adapter structs, made by
`enumerate()` and then `skip(9)`. `?` in `byte` converts the error with
`From`, as Rust's does.

And for every program written before I: the same program. `a + b` on two
`i64`s is still checked by check.rs's `binary` before any trait is looked at,
`for x in xs` over an array still takes its own loop, `?` with one error type
still builds the same `match`, and the new library traits change no call an
existing program makes (§28.3.9).

### 28.2 Syntax (Q1)

Kl's spelling of Rust's, with `.` for `::` (chapter 11's table), wherever
Rust has one; every form below is a syntax error on main today (checked
with main's klc: `trait From<T>`, a bound `Iterator<Item = u8>`, `where`,
`type`/`let` in a trait or `impl` body, and `<` at the start of a type or an
expression each give an error), so no program that parses changes meaning.

**Generic traits and their defaults.**

```kl
pub trait From<T> {
    fn from(value: T) -> Self;
}

pub trait Add<Rhs = Self> {          // in lib/ops.kl: `ops.Add`
    type Output;
    fn add(self: Self, rhs: Rhs) -> Self.Output;
}

trait Convert<A, B = A>: Copy {      // several parameters; supertraits as in W
    fn conv(self, a: A) -> B;
}
```

- A trait takes type parameters after its name, as a struct does. A
  parameter may have a **default** (`Rhs = Self`), which may name `Self` and
  the parameters before it; defaulted parameters come last. Defaults are on
  traits only: a struct's, enum's or function's `<T = i64>` stays U's error
  (§23.7).
- A trait's parameters take **no bounds** (`trait Foo<T: Copy>` is an error
  with a fix removing the bound): as a struct's (U's D4), the bound goes on
  the function or `impl` that needs it (§28.16 ID7).
- A trait's own parameter names follow U's rules (no built-in type's name,
  not `Self`, unique), and can't be the name of one of its associated types.

**Associated types.**

```kl
pub trait Iterator {
    type Item;                                  // required in every `impl`
    fn next(var self) -> Option<Self.Item>;
}

trait Shape {
    type Unit: Copy + Display;                  // bounds every `impl`'s value must meet
    fn area(self) -> Self.Unit;
}

impl Iterator for Fib {
    type Item = u64;                            // its value for `Fib`
    fn next(var self) -> Option<u64> { ... }    // or `Option<Self.Item>`: the same type
}
```

- `type NAME;` or `type NAME: BOUND + ...;` in a trait; `type NAME = TYPE;` in
  an `impl`, once for each of the trait's associated types, before or after
  its functions. A trait gives no default (`type Item = u8;` in a trait is
  an error: Rust's defaults are unstable), so every `impl` names every
  associated type (§28.16 ID4).
- The value must be a type that can be stored, as a type argument must be
  (U's `storable_arg`, §23.4): no views, no `()`, no `!`. So an iterator
  yields values, never views (§28.7), and `Output = ()` is refused.
- `type` is a contextual word: a keyword only at the start of an item inside
  a trait's or an `impl`'s braces (where main accepts only `fn`); a local or
  field may still be called `type`.

**Projections: `X.Name` in a type.**

| Written | Means | Rust |
|---|---|---|
| `Self.Item` | the associated type of `Self` (in a trait, a provided body, an `impl`) | `Self::Item` |
| `T.Item`, `I.Item.Output` | of a type parameter, through its bounds; a chain through a projection's own bounds | `T::Item`, `<I::Item as ...>::Output` |
| `Fib.Item`, `geo.Path.Item` | of a concrete type, through its `impl` (in a module: three names) | `<Fib as Iterator>::Item` |
| `<T as ops.Add<i64>>.Output` | the qualified form: names the trait (and its arguments) | the same, `::` for `.` |

- In a type, a dotted path's first name is a module the file uses (as on
  main: `m.Type`), else a type parameter, `Self` or a type (a module and a
  type can't share a name, milestone M); every later name is an associated
  type. Main's parser takes two names; I takes any number. An unknown name
  keeps main's message where main gave one ("unknown type `T.Item`: this
  file doesn't use a module `T`") unless `T` is a type parameter or a type,
  when the message names its bounds or `impl`s.
- `Self.Item` in an `impl` of a non-generic struct or enum: R's token
  substitution turns it into `Fib.Item` (it replaces `Self` not after a dot),
  which resolves through the `impl` being declared; in a generic `impl` and
  for built-in heads `Self` is resolved, as in W.
- `Stack<T>.Item` is not a form: after a type with arguments, `.` ends the
  type; the qualified form names such a projection
  (`<Stack<T> as Iterator>.Item`). Main never parses a type followed by `.`.
- After `as`, U's rule stands: a name followed by `<` takes type arguments,
  so `x as T.Item < y` must be written `(x as T.Item) < y` (U's precedent
  for `x as E < y`).
- `<<` is one token, so the type parser splits it where it expects a `<`,
  as it already splits `>>` where it expects a `>`: `Option<<T as
  Iterator>.Item>`, `f.<<T as X>.Y>()` and `[]const <T as X>.Y` parse
  (§28.17 m3). Main never accepts `<<` in a type (`Option<<i64>>` is an
  error there), so no program changes.
- Where a projection may be written: a function's or method's signature,
  body and `where`; an `impl`'s associated values, bounds and `where`; a
  trait's method signatures and associated items. Not in a struct's or
  enum's fields or a top-level variable's type (write the type itself):
  those are resolved before any `impl` is known, and a struct's parameters
  take no bounds a projection could go through (§28.16 ID9).

**Equality bounds** (bindings), after the positional arguments, Rust's form:

```kl
fn total<I: Iterator<Item = u64>>(it: I) -> u64 { ... }
fn sum2<T: ops.Add<T, Output = T> + Copy>(a: T, b: T) -> T { a + b }
trait Num: Copy + ops.Add<Output = Self> + ops.Mul<Output = Self> {}
```

A binding names an associated type of the trait or of one of its supertraits,
once. In an `impl` header a binding is an error ("an `impl` gives `Item` its
value inside its braces: `type Item = u8;`", with the fix moving it).

**Associated constants**, in Kl's spelling of a constant (a top-level `let`,
chapter 2), not Rust's `const` (§28.16 ID2):

```kl
trait Bounded {
    let MIN: Self;                    // required
    let MAX: Self;
    let BITS: u32 = 32;               // a default an `impl` may replace
}

impl Bounded for Fixed {
    let MIN: Fixed = Fixed { bits: -2147483648 };
    let MAX: Fixed = Fixed { bits: 2147483647 };
}

impl Fixed {
    pub let ONE: Fixed = Fixed { bits: 65536 };   // an inherent one (§28.16 ID3)
}
```

- The value is a constant expression, as a top-level `let` takes (literals,
  `let` constants, arithmetic on klc's number types, struct, tuple and
  array literals of them), and may name other associated constants
  (`Self.MIN`, `T.ZERO` inside a generic `impl`); it is checked once, in its
  trait or `impl`, and worked out per instance (§28.8). It can't call code:
  `let TWO: Fixed = Fixed.ONE + Fixed.ONE;` and `T.ZERO + T.ONE` are
  refused ("a constant can't call `Fixed`'s `ops.Add`: write its value"),
  as a top-level `let` can't call a function; arithmetic on built-in
  numbers is folded, per instance where it names a parameter's constant
  (§28.17 m6).
- **Cycles**: a constant defined through itself (`impl K for A { let C: i64
  = A.C; }`, or through other constants) is an error at the `impl` when its
  type is known there, and at the use, with the chain, when only an
  instance shows it (`<W<W<T>> as K>.C` growing); per-instance evaluation
  stops at U's backstop's depth of 32.
- Used as `T.ZERO`, `Self.MAX`, `Fixed.ONE`, `fixed.Fixed.ONE`,
  `<T as Bounded>.MAX`, and through associated types, `I.Item.ZERO` and
  `<I as Iterator>.Item.ZERO` (in an expression, the names of a path before
  its last are associated types, the last a constant or function): `x.y`
  with `x` a type parameter (W's rule 4 of "What `x.y` means") or a type
  gains constants beside functions. A trait can't give a constant and a
  function one name; an inherent constant can't share a name with the
  type's functions (R's rule) or, on an enum, its variants (`E.Red` keeps
  meaning the variant). A trait constant named like a variant of the
  implementing enum follows W's rule for methods and fields (WD11): an
  `impl` can't write it ("`MAX` is a variant of `E`: `E.MAX` would mean
  the variant"), a default one is hidden by the variant and reached as
  `<E as Bounded>.MAX`.
- On a built-in type's name the built-in items come first, as for W's
  associated functions: `i64.MAX` is always the built-in constant. Unlike a
  method (W refuses a user trait method with a built-in method's name,
  §25.7), a trait constant may have a built-in item's name (`impl Bounded
  for i64 { let MAX: i64 = i64.MAX; }`): `T.MAX` with `T: Bounded` and
  `<i64 as Bounded>.MAX` are the trait's, and `Bounded` over the integers,
  the commonest generic-numeric trait, can be written (§28.17 m6, ID43).
- Never an array length or other compile-time constant (`[T.N]u8`,
  `[Fixed.N]u8`): Kl has no const generics, and the `impl` that gives the
  value is chosen after names.rs has worked out the lengths. The error says
  so.
- `const NAME: T` (Rust's spelling) in a trait or `impl` is an error with the
  fix "write `let NAME: T`".

**`where`**, on a function (a trait's methods included) and on an `impl`,
rustfmt's layout:

```kl
fn largest<I>(it: I) -> Option<I.Item>
where
    I: Iterator,
    I.Item: Ord,
{
    ...
}

impl<I> Iterator for Take<I>
where
    I: Iterator,
{
    ...
}
```

- Each predicate is `TYPE: BOUND + ...`, `TYPE` a type parameter of the item
  (`T: Ord` means `<T: Ord>`), a projection (`I.Item: Ord`, which only
  `where` can say), or any other type that holds one of the item's
  parameters (`where i32: ops.Mul<T>`, `where Fixed: From<T>`, Rust's
  routine forms for a parameter on the right of an operator): it is an
  assumption inside the item and checked at each use. A predicate holding
  no parameter of the item (`where i32: Copy`) is an error ("a `where`
  bound must mention the item's type parameters": it would be true or
  false for every use; §28.17 m10).
- Not on a trait or a struct: a trait's requirements are its supertraits
  and its associated types' bounds, a struct's parameters take no bounds
  (U's D4).
- An `impl`'s method has its trait's `where`, exactly, as it has its
  trait's signature (W's WD13), compared after normalization (§28.3).
- `where` was a contextual word on main already (U's error for it after a
  signature); it stays contextual.

**Generic trait `impl`s.**

```kl
impl From<i16> for Fixed { ... }            // several impls of one trait for one type,
impl From<u8> for Fixed { ... }             //   told apart by the trait's arguments
impl<T> From<(T, T)> for V2<T> { ... }
impl ops.Mul<Fixed> for i32 { ... }          // a built-in Self: allowed beside `Fixed` (§28.3.7)
impl ops.Add for Fixed { ... }               // `Add<Fixed>`: the default `Rhs = Self`
```

The `impl`'s parameters keep W's rule (U's D13): `Self` is a head applied to
the `impl`'s parameters, each once, in order; the trait's arguments are types
over those parameters (no `impl` parameter appears only in the trait's
arguments, §28.16 ID8).

**Calls.**

| Written | Means | Rust |
|---|---|---|
| `Fixed.from(x)`, `V2.from(p)` | the type's function, the `impl` chosen by `x`'s type | `Fixed::from(x)` |
| `x.into()` | `Into`'s method, its argument from the expected type | the same |
| `T.from(x)`, `T.ZERO` | a bound's function or constant on a type parameter | `T::from(x)`, `T::ZERO` |
| `From.from(x)` | the trait's function, `Self` from the expected type, `T` from `x` | `From::from(x)` |
| `From.<u16>.from(x)` | the trait's arguments written (all of them) | `From::<u16>::from(x)` |
| `<T as From<u16>>.from(x)`, `<Fixed as Bounded>.MAX` | the qualified form: `Self` and the trait (with its arguments) | `<T as From<u16>>::from(x)` |

W's `Trait.f(&x)` stays, and is enough where a receiver or the expected
type gives `Self`. The qualified form is for what it can't say: an
associated function or constant of a `Self` with no receiver and no
expected type (`<Fixed as Bounded>.MAX` when two traits give `Fixed` a
`MAX`), and a projection through one of two bounds with the name
(`<T as ops.Mul>.Output` when `T` has `Add` and `Mul`). An expression
starting with `<` is an error on main ("expected an expression, found
`<`"), and a statement can't continue across a block-like statement into
it (main's parser ends the statement there), so `if c { } <T as X>.f();` is
two statements, as in Rust.

**Refused, with errors that say what to write:** default type arguments
on structs, enums and functions (U's); bounds on a trait's parameters;
associated-type defaults; generic associated types (`type Item<T>;`, "an
associated type takes no parameters"); bindings in an `impl` header; `where`
on traits and structs; `const` for an associated constant; Rust's associated
type bounds in a bound (`Iterator<Item: Ord>`, "write `where I.Item: Ord`");
blanket `impl`s (`impl<T: A> B for T`, W's error, now naming `Into`'s rule,
§28.4); an `impl` of `Into` or `TryInto` ("implement `From<Fixed> for i64`;
`Into` follows from it"); `dyn` and `impl Trait` as in W.

**Grammar**, added to the reference's (chapter 20):

```
trait      = [ "pub" ] "trait" NAME [ tparams ] [ ":" BOUND { "+" BOUND } ] "{" { titem } "}"
tparams    = "<" tparam { "," tparam } [ "," ] ">"
tparam     = NAME [ "=" TYPE ]                                 (defaulted ones last)
titem      = tmethod
           | "type" NAME [ ":" BOUND { "+" BOUND } ] ";"
           | "let" NAME ":" TYPE [ "=" EXPR ] ";"
tmethod    = "fn" NAME [ generics ] "(" ... ")" [ "->" TYPE ] [ where ] ( ";" | block )
impl_trait = "impl" [ generics ] TRAIT "for" TYPE [ where ] "{" { iitem } "}"
iitem      = fn_decl | "type" NAME "=" TYPE ";" | "let" NAME ":" TYPE "=" EXPR ";"
impl       = "impl" [ generics ] NAME [ "<" NAME { "," NAME } ">" ] [ where ]
             "{" { fn_decl | [ "pub" ] "let" NAME ":" TYPE "=" EXPR ";" } "}"
fn_decl    = ... [ "->" TYPE ] [ where ] block
where      = "where" PRED { "," PRED } [ "," ]
PRED       = TYPE ":" BOUND { "+" BOUND }                     (a type holding a parameter of the item)
BOUND      = TRAIT [ "<" BARG { "," BARG } [ "," ] ">" ]      (gparam's bounds too)
BARG       = TYPE | NAME "=" TYPE                              (bindings after the positional ones)
TRAIT      = NAME | NAME "." NAME
TYPE      += NAME { "." NAME }                                 (m.Type, T.Item, Self.Item, m.Type.Item)
           | "<" TYPE "as" BOUND ">" "." NAME { "." NAME }
primary   += "<" TYPE "as" BOUND ">" "." NAME { "." NAME }     (then calls as any path)
(a `<` where a type or type-argument list expects one may be half of a `<<` token)
```

**`klc fmt`** (rustfmt's choices; never changing tokens, U's N8): `trait
Add<Rhs = Self> {`, `Iterator<Item = u8>` and `T: Add<Output = T>` with
spaces around a binding's `=`; `type Item = u64;` and `let ZERO: i64 = 0;`
on their own lines, in the order written; a `where` clause always on its
own lines, `where` at the item's indentation, one predicate per line
indented once, the body's `{` on a line of its own (a trailing comma kept
or left out as written); `<T as ops.Add>.Output` without inner spaces but
the `as`.

### 28.3 Generic traits, associated items and bounds in the checker (Q2)

#### 28.3.1 What a bound is now

W's bound is a `TraitId`, and `Bounds` a set of them closed under
supertraits. I's is a **trait instance**: a `TraitId`, its arguments (types,
defaults filled in, with `Self` the bounded type) and its bindings
(associated type index, type): `T: Iterator<Item = u64>` is `(Iterator, [],
[(Item, u64)])`, `T: ops.Add` is `(Add, [T], [])`. `Bounds` becomes a set of
trait instances, closed under supertraits with their arguments substituted
(`T: Num` with `trait Num: ops.Add<Output = Self>` gives `T` the instance
`(Add, [T], [(Output, T)])`). The prelude's nine have no parameters, so
every bound of every program before I is an instance with no arguments and
no bindings, and every question `bounds.has(TraitId::Ord)` asks keeps its
answer (an `Ord` instance is the trait alone).

**Repeated instances merge** (§28.17 m8): bounds with the same trait and
arguments, written or reached through supertraits (`T: Num + ops.Add` with
`trait Num: ops.Add<Output = Self>`), are one instance whose bindings are
the union, so `T.Output` there is `T`, not both a binding and a projection
parameter. Two different bindings of one associated type (`Iterator<Item =
u8> + Iterator<Item = u16>`) are an error at the item. A `where` predicate
whose subject a binding makes concrete (`I: Iterator<Item = u64>` and
`where I.Item: Ord`) is checked there (`u64: Ord`), not refused.

**Parameters are rigid** (§28.17 n3): in a generic body, a type parameter
(or projection parameter) in a trait argument matches only itself, never an
`impl`'s concrete argument: `k * x` with `k: i32` and `x: T` uses only `T`'s
bounds and the item's `where` (`where i32: ops.Mul<T>`), never `impl
ops.Mul<Fixed> for i32`. §28.3.4's rule 2 is about the unknowns of
inference only.

`satisfies(type, instance)`, U's and W's one function:

1. a type parameter (or a projection parameter, below): its bounds contain
   the instance, or one whose arguments and bindings normalize to it; any
   other type holding a parameter of the item: the item's `where`
   assumptions about that type (§28.2) first, then rule 2;
2. a type with a head: the `impl`s of the trait for that head (§28.3.6),
   the one whose trait arguments match the instance's (after substituting
   the type's arguments for the `impl`'s parameters), then its bounds and
   `where`, then each binding against the `impl`'s associated value; or a
   built-in implementation (W's predicates, and I's: §28.5, §28.6, §28.7),
   which answers by rule;
3. a binding unmet is its own reason (`Why::Binding`): "`Fib.Item` is
   `u64`, but `total` needs `Item = u8`".

#### 28.3.2 Projections are parameters: what a generic body knows of `T.Item`

Inside a generic item, `T.Item` with `T: Iterator` and no binding stands for
"whatever type `T`'s `impl` gives", which the body can't know. I represents
it as a **projection parameter**: a type parameter of the same item, made by
names.rs for each (parameter, trait instance, associated type) the item's
bounds reach, named `T.Item` in messages, bounded by the associated type's
declared bounds (`type Unit: Copy + Display`) and by every `where`
predicate on it (`I.Item: Ord`), and never written as a type argument.
Everything U and W built for parameters then applies as written: `owns`
(a `T.Item` without `Copy` moves, and A drops it per instance), `copies`,
the predicates (`print` of an `I.Item` needs `Display`, with U's fix, here
adding `where I.Item: Display`), `reaches` (a leaf, §28.9), storability
(an associated type's value is storable, so a projection is). A binding
replaces the parameter: with `I: Iterator<Item = u64>`, `I.Item` is `u64`
in the body and no projection parameter is made.

- One per (parameter, trait instance, name): `I.Item` written twice, or
  reached through a supertrait (`I: DoubleIt` with `trait DoubleIt:
  Iterator`), is one parameter.
- A chain: `I.Item.Output` is the projection parameter of `I.Item`'s bound
  `ops.Add` (from a `where`), made the same way.
- In a trait, `Self.Item` is the projection parameter of the trait's `Self`
  (W's `self_param`), which every provided body has.
- A `where` assumption on a type that isn't a parameter (`where i32:
  ops.Mul<T>`) makes projection parameters the same way, keyed by that type
  (`<i32 as ops.Mul<T>>.Output`), substituted at monomorphization as the
  others are.
- At a call, a callee's projection parameters are never inference variables
  (§28.3.4): once the callee's parameters are known, each of its projections
  is worked out from them (`project`, below), in the caller's terms: a
  generic `f<J: Iterator>` called with `J := I` from a body where `I:
  Iterator` gets `J.Item := I.Item`, the caller's projection parameter.
- Monomorphization substitutes them the same way: an instance's type
  arguments are its written parameters' only (its key and symbol are U's,
  `sum<Fib>`), and each projection parameter maps to the projection of its
  substituted owner, normalized (§28.8).

#### 28.3.3 Normalization

`project(type, instance, name)`, one function in check/generic.rs shared by
the checker and mono.rs:

- a type parameter or projection parameter: its bound matching the
  instance (W's supertrait closure, arguments substituted), then that
  bound's binding for `name` if it has one, else its projection parameter;
- a type with a head: the matching `impl` (§28.3.6), its associated value
  with the type's arguments for the `impl`'s parameters, normalized again;
  or the built-in implementation's value by rule (`i64`'s `Add.Output` is
  `i64`, `Range<u8>`'s `Iterator.Item` is `u8`, `u8`'s `TryFrom<i64>.Error`
  is `num.TryFromIntError`).

A projection written on a concrete type (`Fib.Item`) or on a type whose head
is known (`Self.Item` in `impl<T> Iterator for Stack<T>`) is normalized where
it is resolved; one on a parameter stays its projection parameter. Two types
are equal when their normal forms are (projection parameters by identity).
An `impl`'s method signature is compared with its trait's after
normalization, so `-> Option<Self.Item>` and `-> Option<u64>` are both right
in `impl Iterator for Fib`.

**Termination.** An `impl`'s associated values are normalized when the `impl`
is checked, with a stack of the (head, trait, name) being normalized: a
repeat is an error at the `impl`, "`A.Out` is defined through itself: `A.Out
= B.Out = A.Out`" (Rust's "overflow evaluating"). A generic `impl` whose value
grows its own type (`impl<T: Tr> Tr for W<T> { type Out = W<W<T>>.Out; }`)
is stopped by a normalization depth of 32, U's backstop's number, with the
same kind of error at the `impl`. (Written in Kl, that value is `type Out =
<W<W<T>> as Tr>.Out;`: after a type with arguments `.` ends the type,
§28.2.)

#### 28.3.4 Selecting an `impl`, and what inference can decide

A call of a generic trait's function treats the trait's arguments as U treats
a generic function's type parameters (U's `infer`, §23.2): unknowns filled
from the arguments, then from the expected type, then the deferred
(literal) arguments. Then the `impl` is chosen among those of `Self`'s head:

1. the trait's arguments are all known: the one `impl` they match (coherence
   makes it at most one, §28.3.6), or the built-in rule;
2. some are still unknown and exactly one `impl` (or, on a type parameter,
   one bound) of the trait fits what is known: it is chosen, and its
   arguments fill the unknowns (Rust's behaviour, which also means that
   adding a second `impl` can make such a call ambiguous, as in Rust);
3. otherwise an error, at the call: "can't tell which `impl From<_> for
   Fixed` this is: `Fixed` has `From<i16>` and `From<u8>`, and `x`'s type
   doesn't decide" with the help "give `x` a type, or write
   `From.<i16>.from(x)`".

**Bindings feed inference** (§28.3.5; §28.17 m9): after the arguments,
each binding of a callee's bound whose owner is known is unified with that
owner's normalized projection, filling the parameters it names, and the
step repeats while it fills any: `fn sum_all<I: Iterator<Item = T>, T:
ops.Add<Output = T>>(it: I) -> T` called as `sum_all(fib(9))` gets `I =
Fib`, then `T = u64` from `Fib.Item`, as in Rust. The expected type comes
after this step, as in U's order.

Kl's inference stays local to a call (U), with no integer inference
variables, so an integer literal is decided where it is checked. As an
argument or operand whose parameter type is still open, it takes Rust's
choice among the candidates' types for it (§28.17 m2): the one integer type
among them (`Fixed.from(3)` with only `From<i16>`: an `i16`; `f * 2` with
`Mul<Fixed>` and `Mul<i32>`: an `i32`); else `i32` when that is one of them
(Rust's fallback for an `{integer}`: `f64.from(3)`, whose candidates are
six integer types, takes `i32`); else rule 3. Outside these candidate
lists a literal is decided as on main (`i64` with nothing to go by). So:

- `let f: Fixed = x.into();`, `let b: u8 = n.try_into()?;`: `Into`'s `T` from
  the expected type (for `?`, from the `Ok` side of the hint `try_expr`
  already makes; the `Err` side is a projection and isn't unified, §28.6);
- `x.into()` with no expected type (an operand, `print(x.into())`): "can't
  infer what `x.into()` converts to: give it a type (`let y: T =
  x.into();`) or call `T.from(x)`";
- `let s = it.sum();`: "can't infer `S` for `sum`: write `let s: u64 =
  it.sum();` or `it.sum.<u64>()`" (Rust's "type annotations needed");
- a receiver literal is an `i64` (W's rule, kept: a method is looked up on
  the receiver's type, which must be known first), so `3.into()` converts
  an `i64`: `let f: Fixed = 3.into();` is refused with "`Fixed` doesn't
  convert from `i64`" and the help "`Fixed.from(3)`", where the literal is
  an argument and so takes `i16`. Rust accepts `3.into()` (it infers
  `i16`); chapter 12's "differences from Rust" lists it.

#### 28.3.5 Equality bounds and supertraits with arguments

A binding is checked wherever its bound is: at a call (`total(fib(9))`
normalizes `Fib.Item` and compares it with `u64`), at an `impl` whose
trait has a supertrait with a binding (`impl Num for Fixed` needs `Fixed:
ops.Add<Output = Fixed>`), at a bound passed on (`J := I` with `J:
Iterator<Item = u8>` needs `I`'s bound to say `Item = u8`; a projection
parameter `I.Item` isn't known to be `u8`: "`I.Item` isn't known to be
`u8`: add `Iterator<Item = u8>` to `I`'s bound", with the fix).

Supertraits may carry arguments and bindings (`trait Num: Copy +
ops.Add<Output = Self> + ops.Mul<Output = Self> {}`), naming `Self` and the
trait's parameters; W's supertrait-cycle check runs on the trait ids. The
prelude's `Ord: Eq + PartialOrd` is unchanged: `PartialEq` and `PartialOrd`
stay without parameters (§28.5.6).

#### 28.3.6 Coherence: overlap with trait arguments

W allowed one `impl` per (trait, head). For a trait without parameters that
stays. For a generic trait, a head may have several, and two `impl`s
**overlap** when some instance of the head would match both: both write
`Self` as the head applied to its parameters in order (D13), so their
parameters can be identified position by position, and they overlap exactly
when their trait arguments **unify** (with an occurs check) over those
parameters. `impl<T> ops.Mul<T> for V2<T>` and `impl<T> ops.Mul<i64> for
V2<T>` overlap at `V2<i64>` and the second is refused ("conflicts with
`impl<T> ops.Mul<T> for V2<T>` (at line 12) for `V2<i64>`"); `impl<T>
From<T> for Wrap<T>` doesn't overlap the built-in `From<Wrap<T>> for
Wrap<T>` (that needs `T = Wrap<T>`, which the occurs check refuses), as Rust
accepts it. Bounds are not consulted (Rust's rule: no negative reasoning), so
`impl<T: Copy> X<T> for S<T>` and `impl<T: Drop> X<T> for S<T>` still
overlap.

The table becomes `(TraitId, Head) -> Vec<ImplId>` (one element for every
trait without parameters, so W's lookups are unchanged), checked pairwise per
key. A built-in implementation by rule counts as an `impl` for overlap: the
reflexive `From<T> for T` refuses a user `impl From<Fixed> for Fixed`; I's
built-in conversions and operators are all on built-in heads with built-in
arguments, which a user `impl` can't write (§28.3.7), so they never meet a
user's.

#### 28.3.7 Where an `impl` may be: W's orphan rule, with trait arguments

An `impl Tr<A1, ..., An> for S` may be in module `M` when:

- (a) `M` declares `Tr`; or
- (b) `M` declares `S`'s head (a struct or enum); or
- (c) **new**: some argument `Ai` has as its head a struct or enum declared
  in `M`, and no argument before it is a bare type parameter (`S` never is,
  by U's D13).

(c) is Rust's rule for `impl ForeignTrait<Local> for ForeignType`
(RFC 2451; §28.16 ID31): it allows `impl ops.Mul<Fixed> for i32` (so `2 *
f` works) and `impl From<Fixed> for f64` (so `let x: f64 = f.into()`
works) in lib/fixed.kl, and `impl From<Mine> for other.Theirs` wherever
Rust users would write `impl Into<other.Theirs> for Mine` (§28.4). It
never allows one `impl` in two modules, for the reason Rust's crates give:
Kl's modules can't use each other in a cycle (§11, modules.rs: "`use m;`
makes a cycle of modules" is an error), and an `impl` names the trait,
`S`'s head and every argument's head, so a module allowed by one rule uses
the module of every other type or trait it names, which therefore can't
name it back. That holds for W's (a) and (b) too. (The first version took
only the first struct-or-enum argument, on the false premise that Kl's
modules may form cycles: §28.17 m7.) Overlap is still checked over the
whole program (§28.3.6). A klc library's traits (the prelude's, `ops`',
`iter`'s) belong to no module of the program, so for them (a) never
applies, and an `impl` of one for a built-in head needs (c): `impl ops.Add
for String` is refused as W refuses `impl Display for i64`.

The heads are W's (§25.7) unchanged, and so are its other rules (a user trait
for a built-in head can't have a built-in method's name; a constant may,
§28.2).

#### 28.3.8 Recursion

U's expansive-cycle test (§23.6) gains the trait arguments: a trait call
gives the trait's parameters (in its provided body and in each `impl`) edges
from the arguments' parameters, growing where an argument isn't a bare
parameter, as a generic call's do. A projection parameter is a node with a
non-growing edge from its owner.

**W's trait edges, made exact enough for composition** (§28.17 B1; I2). W
added, for a call whose `Self` has a known head, a growing edge to the
trait's one `Self` node whatever the method, and for a call on a bare
parameter, edges to every `impl`'s parameters. Composed generic `impl`s
then make false cycles: `impl<I: Next> Next for Outer<I>` calling
`self.inner.next()` on a `Wrap<I>` gives `Outer.I` a growing edge into
`Next.Self`, and any provided body calling `next` on `Self` leads back
through the "every `impl`" edges to `Outer.I`. Main refuses such a finite
program ("`Next.next` gives `Self` the type `Wrap<I>` on a path that comes
back to it", the review's p6b.kl), and in I every user iterator adapter
over an adapter would be refused the same way, since `Iterator`'s provided
bodies call `next` on `Self`. So:

- each provided body has its own `Self` node, and a call gets an edge to
  it only when the method it calls has a provided body that the call may
  reach (a bare parameter's call, or a known head whose `impl` doesn't
  write the method or is built in); a call of a method without one adds
  no such edge;
- the edges from a call on a bare parameter to every `impl`'s parameters
  are kept for the messages but marked *undecided*: a cycle is refused only
  if it is a cycle without them. One that needs an undecided edge is left
  to U's backstop at monomorphization (with its error and chain), as ID27
  already leaves growth through projections. *(As built, after the core
  review's BLOCKER 1, §28.19: undecided edges are no longer ignored but
  weighed. Such an edge is taken only where `U` is that `impl`'s type,
  and the `impl`'s parameter is then a part of `U`, a level smaller: the
  test weighs it -1 and a growing edge by its depth, follows the head a
  parameter is known to have, and refuses a cycle of positive weight. The
  false cycles above weigh 0 or less, or need another head's `impl`; real
  polymorphic recursion through a call on a bare parameter is refused as
  main refuses it.)*

W's own refused cases keep their errors: tests/fail/traits_recursion's
cycles go through an `impl`'s parameter (`Grow`) and through a provided
body's own edge (`Deep`), neither needing an undecided edge (the build
checks it, and lists any change). Main's p6b.kl is accepted: a program
main refuses that I accepts, which the governing rule allows, listed in
the status (§28.16 ID37). Growth through a projection (an `impl` whose
`type Out = W<Self>` fed back into the same call) isn't visible to the test,
which reasons about written types; it is caught by U's backstop at
monomorphization (a type argument nested more than 32 deep or shown in more
than 1024 bytes), with its error at the call and the chain of instances, as
Rust's recursion limit. Monomorphization ends: instances are memoized by
(function, type arguments), and the backstop bounds their size.

#### 28.3.9 Method resolution: no existing call changes

W's order stands: inherent methods (built-in ones included), then fields of
function type, then methods of the traits the file sees. Two refinements, so
that the new library traits can't change an existing program:

- **A built-in implementation of one of I's traits comes last** (§28.16
  ID13). A program on main may implement its own trait for a built-in head
  with a method named `next`, `into`, `from`, `count`, `sum`, ... and call it
  (`r.next()` on a `Range<i64>`, `x.into()` on a `u8`); I gives those heads
  built-in implementations of `Iterator`, `Into`, `From` with those names.
  Rust would report the call ambiguous (E0034); Kl, under the governing rule,
  takes the program's trait, and looks at a method or associated function
  of I's traits through a built-in implementation only when no other trait
  of the type gives the name. W's prelude traits keep W's rule (an
  ambiguity is an error), so no message W gives changes. "Built-in" here
  includes the rule-made implementations on any type (the reflexive
  `From`, `Into`, `TryInto`; §28.4), and `into_iter` on `[dyn]T` and `box
  []T` (§28.7.4). The rule switches silently when a program adds such a
  trait later (Rust would report E0034), so hover always says which
  method a call resolves to, and chapter 12 states the rule (§28.17 n4).
- **Prelude and library methods stay out of "has no method" messages** for
  types without a user implementation (W's WD25), now also for I's traits:
  `r.cont()` on a range keeps main's message and its list of the range's
  methods.

Operators, conversions, `?` and `for` reach the traits by identity (as `==`
reaches `PartialEq`), never by name, so a program's own item called `From`,
`Iterator` or `ops` changes nothing (§28.13's shadowing tests).

**Hiding the new names** (§28.17 m4). W reserves its U-era bound names
(`struct Display` is refused, names.rs `reserved_names`), but main accepts
items named `Iterator`, `From`, `Into`, `TryFrom`, `TryInto` (the review's
p7.kl runs). So the five new prelude traits are names of W's second kind,
`Formatter`'s and `drop`'s: modules.rs `hides_prelude`, hidden per module
by the module's own items, imports, locals, devices and modules, never in
`Bound::from_name` or `reserved_names`. In a module that hides one, a bound
or `impl` naming it means the program's item (as on main), the operations
still reach klc's trait by identity, and klc's messages and fixes say "the
prelude's `Iterator`" there, so that they can't be read as the program's.
A program's own `ops.kl`, `iter.kl` or `num.kl` follows X6 (`atomic`, XD6):
it is the module `use ops;` names in that program, the operators and `for`
still work by identity on every type that has klc's implementations, and
naming klc's traits there (`impl ops.Add for V2` meaning klc's) is an
error that says why: "this program's `ops.kl` hides klc's library `ops`, so
its operator traits can't be named here; rename the module to implement
them". W's "add `use ops;`" fix is offered only where `use ops;` would
reach klc's library. (A way to name a shadowed klc library, the review's
`use klc.ops;`, is left for later, §28.15.)

#### 28.3.10 The errors that are new

At declarations: a missing associated type or constant in an `impl` (with
the "implement missing items" fix, §28.10), one not in the trait, a binding
naming no associated type, a default that names a later parameter, a
projection that names no associated type of the bounds ("`T` has no
associated type `Itme`: its bounds give it `Item`", with "did you mean"),
an ambiguous projection ("`T.Output` could be `ops.Add`'s or `ops.Mul`'s:
write `<T as ops.Add>.Output`", with both fixes), a value that isn't
storable, a value not meeting the associated type's bounds, overlap,
the orphan rule's three cases, cycles. At uses: an unmet binding, an unmet
`where`, an `impl` that can't be told apart (§28.3.4), and the operator,
conversion and iteration errors of §28.5–§28.7. Each says what to write, with
a fix where it is mechanical; U's and W's errors keep their texts.

### 28.4 Blanket `impl`s: none; `Into` and `TryInto` by rule (Q3)

Rust gets `Into` from `impl<T, U: From<T>> Into<U> for T`, `From<T> for T`
from `impl<T> From<T> for T`, and `TryFrom` for every `From` from a third
blanket. I adds **no blanket `impl`s** (W's WD8 stands): Kl's coherence stays a
table lookup per head with argument unification, and no `impl` anywhere can
change what another type implements. Instead three of the prelude's
implementations are **built-in rules**:

| Rule | Means | Lowered as |
|---|---|---|
| `From<T> for T` | every type converts from itself | the value itself |
| `S: Into<T>` exactly when `T: From<S>` | `x.into()` is `T.from(x)` | the `From` (the user's function, or the built-in conversion) |
| `S: TryInto<T>` exactly when `T: TryFrom<S>`; its `Error` is `T`'s `TryFrom<S>.Error` | `x.try_into()` is `T.try_from(x)` | the `TryFrom` |
| `TryFrom<T> for T`, for klc's integer types | every integer converts from itself, always `Ok` (§28.6) | `Ok(x)` |

So `fn total<T: Into<i64>>(xs: []const T)` accepts every type that `i64`
converts from, user types with an `impl From<T> for i64` (rule (c)) among
them. Consequences:

- An `impl Into<...>` or `impl TryInto<...>` is refused, with the fix
  rewriting it as the `From`/`TryFrom` it means (Rust's advice; with rule
  (c) the `From` can always be written where the `Into` could).
- `impl From<X> for X` is refused (it overlaps the rule).
- Unlike Rust, a `From` gives no `TryFrom`: a type may have both `From<i16>`
  and `TryFrom<i16>` (Rust refuses the second as overlapping its blanket).
  Nothing is lost (`try_from` of a lossless conversion is never needed), and
  it keeps the table free of blankets.
- Rust's `TryFrom` for lossless integer pairs has `Error = Infallible`; Kl's
  built-in integer `TryFrom` uses `num.TryFromIntError` for every pair
  (§28.6, ID21).

These rules are cases in `satisfies`, `project` and `resolve_method`, beside
W's predicates, and they are why the user can't write blanket `impl`s and
klc can: each is closed (it says what it implements in terms of other
implementations, not of arbitrary bounds), so overlap with it is decidable
(only `From<X> for X` and `impl Into`/`impl TryInto` can meet it).

### 28.5 Operators (Q4)

#### 28.5.1 The traits: lib/ops.kl

A new klc library, loaded with every program under the internal identity
`$ops` (W's `$cmp` mechanism, §25.3), named `ops` in a file after `use ops;`
(Rust's `std::ops`), yielding to a program's own `ops.kl` (WD24). It holds
traits only:

```kl
//! Operators as traits (Rust's `std::ops`): `a + b` on a type of yours calls
//! its `ops.Add`'s `add`; on klc's number types it is klc's own `+`.
pub trait Add<Rhs = Self> {
    type Output;
    fn add(self: Self, rhs: Rhs) -> Self.Output;
}
// Sub (sub), Mul (mul), Div (div), Rem (rem): the same shape.
// BitAnd (bitand), BitOr (bitor), BitXor (bitxor): the same shape.
// Shl (shl), Shr (shr): the same shape.

pub trait Neg {
    type Output;
    fn neg(self: Self) -> Self.Output;
}
// Not (not): the same shape.

pub trait AddAssign<Rhs = Self> {
    fn add_assign(var self, rhs: Rhs);
}
// SubAssign ... ShrAssign: one per binary operator, the same shape.

pub trait Index<Idx> {
    type Output;
    fn index(self, i: Idx) -> *const Self.Output;
}

pub trait IndexMut<Idx>: Index<Idx> {
    fn index_mut(var self, i: Idx) -> *Self.Output;
}
```

Rust's `self` by value is Kl's `self: Self`; Rust's `&self`/`&mut self` are
`self`/`var self`; Rust's `&Self::Output` is a view, `*const Self.Output`.
Operators work in every file without `use ops;` (as in Rust); naming a
trait (`impl ops.Add for V2`, a bound `T: ops.Add`) and calling its methods
by name (`a.add(b)`, W's WD12) need it.

#### 28.5.2 How `a + b` finds `Add`, and why built-in operands can't

check.rs's `binary`, `unary` and `compound_operand` keep their code for
operands of klc's types, unchanged and first. The trait path is taken only
where main reports an error today:

1. **Operands checked as on main**, with one change in the hint the second
   operand gets, and only when the first operand's type is a struct, enum,
   union or type (or projection) parameter with some implementation of the
   operator's trait (a written `impl` or a bound): the second's expected
   type then comes from the candidates' `Rhs` (§28.3.4: one candidate, its
   `Rhs`; an integer literal, Rust's choice among the integer `Rhs`s)
   instead of from the first operand's type. **When the first operand is of
   a number or `bool` type, the second gets main's hint, the first
   operand's type, always** (§28.17 M1), whatever rule-(c) `impl`s that type
   has: so `k * 2`, `k * if c { 2 } else { 3 }` and `k * { 4 }` with `k: i32`
   type their literals `i32` with or without `use fixed;` (whose `impl
   ops.Mul<Fixed> for i32` adds a candidate), as Rust types them. A literal
   first operand with a second whose type has implementations on integer
   heads (`2 * f`, rule (c)'s `impl ops.Mul<Fixed> for i32`) looks the
   other way: Rust's choice among those heads gives the literal its type
   (here `i32`). Built-in implementations count among the candidates
   everywhere candidates are counted.
2. **Both operands of number or `bool` types** (or erroneous, as main
   treats them): main's path, byte for byte, including every error text.
   Built-in operator implementations exist only for what main's path
   accepts, so the trait path can't take anything main accepts. With step
   1's rule for a number first operand, the trait path starts only once the
   second operand, checked with main's hint, turns out to be a struct,
   enum, union or parameter (`k * f`), so **adding a module with rule-(c)
   `impl`s never changes how an expression of number operands is typed**
   (invariant 16).
3. **Otherwise, if `satisfies(L, Op<R>)`**: the expression is the call of
   the trait's method, `H::Call(ops.Add.add, [L, R], [a, b])` (W's B2: a
   call of the trait's declaration, `Self` first, the trait's arguments
   next), of type `Op<R>`'s `Output` normalized.
4. **Otherwise**: main's path and its error text ("operator `+` can't be
   applied to `V2<i64>`", "mismatched types for `+`: ..."), with, for a
   struct or enum of the program, a help naming the trait ("to add two
   `V2<i64>`s, implement `ops.Add` for `V2`"); for a type parameter, U's
   missing-bound error with its fix (`T: ops.Add<Output = T>`).

Comparison operators are not part of this (§28.5.6); `&&`, `||` neither.

**The built-in implementations** (check/ops.rs predicates, shared with
`binary` so they can't drift: one answer per (type, trait, arguments), W's
invariant 2; a unit test checks each predicate against `binary`'s
acceptance for every built-in type):

| Trait | Built in for `Self` | `Rhs` | `Output` |
|---|---|---|---|
| `Add`, `Sub`, `Mul`, `Div`, `Rem` | every integer type, `f64` | `Self` | `Self` |
| `BitAnd`, `BitOr`, `BitXor` | every integer type, `bool` | `Self` | `Self` |
| `Shl`, `Shr` | every integer type | every integer type (main's shifts take any) | `Self` |
| `Neg` | the signed integer types, `f64` | | `Self` |
| `Not` | every integer type, `bool` | | `Self` |
| each `...Assign` | as its operator | as its operator | |
| `Index`, `IndexMut` | none (§28.5.5) | | |

No `Add` for `String` or anything else main's `+` refuses (and a user can
add one only with a type of its own as `Rhs`, rule (c), §28.3.7). In an
instance, a call of one of these on a built-in `Self` is replaced by the
operation (mono_traits.rs `builtin_op`, W's): `Add.add(a, b)` by
`H::Binary(Add, a, b)`, `Neg.neg(a)` by `H::Unary(Neg, a)`, so `dot<i64>`
lowers as the same body written for `i64` would, which the debug build's
instance recheck (U's D19) verifies node by node. One exception keeps the
template's evaluation order: `AddAssign.add_assign(&p, v)` (an `op=` on a
type parameter) becomes `{ let a$ = &p; let v$ = v; *a$ += v$; }`, the
place's address first and then the value, as the method call the template
was checked as (Rust's order too: a generic `+=` is a call at every
instance), where main's hand-written `p += v` evaluates `v` first. The
recheck lists it, with §28.7.5's loop, as a choice only a generic body
makes.

#### 28.5.3 `Output`, mixed operands, chains

The result type is the `impl`'s `Output` (any storable type: `Mul<i32> for
Fixed` gives `Fixed`, a user's `Sub for Instant` may give a `Duration`).
`a + b + c` is `(a + b) + c`, each step choosing its own `impl` from the
types it sees. Mixed operands need their own `impl`s, as in Rust: `Fixed *
i32` is `impl ops.Mul<i32> for Fixed`, `i32 * Fixed` is `impl ops.Mul<Fixed>
for i32` (rule (c)). Shifts by any integer type are built in; a user type's
are whatever it implements.

#### 28.5.4 `+=` and the other assignments

`p op= v` follows §28.5.2's condition exactly (§28.17 m5): `v` is checked
with main's hint (the place's type) when the place is of a number or `bool`
type, with the candidates' `Rhs` when it is a trait operand; when both are
of number or `bool` types it is main's code, byte for byte; otherwise, if
the place's type has `ops.AddAssign<V>`, it is `AddAssign.add_assign(&p,
v)` (so a rule-(c) `impl ops.AddAssign<Mine> for i64` is reachable: `k +=
m`), and else main's error text with §28.5.2's help. In the trait form the
place must be writable (W's `var self`
receiver rules, with their messages), and the order is a method call's, the
place first and then `v` (Rust's order for overloaded compound assignment;
main's built-in `+=` evaluates `v` first and keeps doing so). There is **no
fallback** to `p = p + v` (Rust's rule, §28.16 ID17): a type with `Add` and
without `AddAssign` gets "`+=` needs `Fixed: ops.AddAssign`" with, when the
type is `Copy` and its `Add` has `Output = Self`, a fix inserting

```kl
impl ops.AddAssign for Fixed {
    fn add_assign(var self, rhs: Fixed) {
        *self = *self + rhs;
    }
}
```

after its `impl ops.Add` (and, without those, the help "or write `p = p +
v`"). A place of a built-in type reached through a user index (`g[i] += 1`
with `Output = u8`) is main's `+=` on the place `*index_mut(&g, i)`.

#### 28.5.5 `Index` and `IndexMut`: views, the one-input rule, drops, places

`a[i]` where `a`'s type (or what a view or box of it points to, R's receiver
table) is a struct, enum or type parameter, and main's indexing doesn't
apply, is `*Index.index(&a, i)`: a call returning a `*const Output`, then a
`H::Deref`. That is a place, so everything §9 says about a view applies as
written:

- **Reading** `g[i]` copies the `Output` (it must be `Copy`; moving an owner
  out is main's "can't move out of ... reached through a view", with the
  help `take(&g[i])`, which needs `IndexMut`).
- **Writing** uses `IndexMut`, chosen where the program writes through the
  place (rustc's "mutable place context"): where a write reaches any place
  *rooted* at the index expression, through fields, elements and further
  indexes, so `g[i] = v`, `g[i].x = v`, `g[i].x += 1`, `g[i][j] = v` (an
  array `Output`), `h[i][j] = v` (an `Output` with its own `IndexMut`), a
  `var self` receiver (`g[i].scale(2)`), `take`, `swap` and `append`'s
  target on such a place, `&g[i]` or `&g[i].f` where a `*T` is expected,
  and `for x in &g[i]` (a writable view of an iterator in the grid). The
  checker builds the `index` call first and upgrades it to `index_mut` in
  those contexts, walking from the written place down to the index (as
  rustc's `convert_place_derefs_to_mutable` does); without an `IndexMut`:
  "`Grid` can't be written through `[]`: it implements `ops.Index`, not
  `ops.IndexMut`". A bare `let p = &g[i];` is a `*const` view (where
  `&xs[i]` of a `var` array is a `*T`): the writable loan would conflict
  with every other use of `g` while `p` lives, so I asks for it only where
  written (§28.16 ID19). `match g[i] { ... }` binds by read-only view (no
  upgrade), as rustc does for patterns without `ref mut`. (§28.17 m5.)
- **Loans.** The view `index` returns is a loan of `a` only: the trait's
  signature has one view input (`self`; `Idx` is a type parameter, so not a
  view), and W's rule takes a trait method's sources from its declaration.
  `g[i] = g[j]` works (main's order: the value first, then the place, so the
  read of `g` has ended when `index_mut` lends it), and `g[i] += g[j]` on a
  trait operand doesn't (the place first), as in Rust.
- **Drops.** Assigning through the view drops the old `Output` (A's rule for
  `*p = v`); the view itself drops nothing; a temporary base (`make()[i]`)
  is A's hidden local, dropped at its statement's end, except that, as for
  main's `&make().cells[1]` and Rust's `&vec![1, 2][0]`, the base of an
  index in an extending `&` (`let p = &make()[i];`) gets A's lifetime
  extension (AD6) and lives to the end of the block (§28.17 n1).
- **The index type** is a storable type (U's rule for type arguments), so
  `Index<str>` (a map keyed by a view) is refused with U's message, and a
  key is passed by value (`Index<String>` moves its key). User slicing
  (`a[x..y]` on a user type) is not in I (Rust's `SliceIndex`): it would
  return a view of a slice, which an `Output` can't be.
- **No built-in `Index` implementations**: generic code over Kl's sequences
  already takes a slice, `[]const T`, which isn't a type argument anyway
  (§28.16 ID16).

#### 28.5.6 `==`, `<` and the unary operators

`==`, `!=`, `<`, `<=`, `>`, `>=` stay W's `PartialEq`/`PartialOrd`, which
stay without parameters: a user type compares with its own type (`f ==
Fixed.from(3)`), never with another (`f == 3`). Rust's `PartialEq<Rhs =
Self>` would let a type have several equalities, which W's one answer per
(type, trait) and its lowering helpers (deciding on one type, invariant 8)
don't allow; adding the parameter later with its default breaks no program
(§28.16 ID15).

`-x` and `!x` follow §28.5.2: main's `unary` for klc's types (main refuses
`-` on unsigned, which stays refused, with main's text), `Neg`/`Not` for a
trait operand.

### 28.6 Conversions (Q5)

**The traits**, in the prelude (Rust's prelude has them):

```kl
pub trait From<T> {
    fn from(value: T) -> Self;
}

pub trait Into<T> {
    fn into(self: Self) -> T;
}

pub trait TryFrom<T> {
    type Error;
    fn try_from(value: T) -> Result<Self, Self.Error>;
}

pub trait TryInto<T> {
    type Error;
    fn try_into(self: Self) -> Result<T, Self.Error>;
}
```

`as` stays exactly as it is (wrapping, truncating, Kl's checked enum
conversions): the traits are a second, lossless-or-checked way, used where
generic code needs one (`T: From<i16>`) and where a type's author defines its
conversions.

**Built-in implementations** (besides §28.4's rules), Rust's lossless list:

| `From<S> for T` | Lowered as |
|---|---|
| `u8` → `u16`, `u32`, `u64`, `i16`, `i32`, `i64`; `u16` → `u32`, `u64`, `i32`, `i64`; `u32` → `u64`, `i64` | `x as T` (zero extension) |
| `i8` → `i16`, `i32`, `i64`; `i16` → `i32`, `i64`; `i32` → `i64` | `x as T` (sign extension) |
| `i8`, `u8`, `i16`, `u16`, `i32`, `u32` → `f64` | `x as f64` (exact) |
| `bool` → every integer type, `f64` | `x as T` (0 or 1) |

`TryFrom<S> for T` for every two integer types, the same type included
(§28.17 m1: Rust's blanket gives `TryFrom<i64> for i64`, which generic code
such as `fn checked<T: TryFrom<i64>>` needs at `T = i64`, and which makes
`i64` a candidate of `i64.try_from(5)`), with `type Error =
num.TryFromIntError`: `Ok(x as T)` when `x` is in `T`'s range, else
`Err(num.TryFromIntError {})`, generated as HIR by `builtin_op` (one or two
comparisons, then the cast); for a pair where every value fits, the same
type included, it is always `Ok` (Rust's `Infallible` isn't in I, §28.16
ID21). It overlaps nothing: a user can't write an `impl` on two built-in
types. No `TryFrom<f64>` for
integers (Rust has none either). lib/num.kl (Rust's `std::num`), loaded with
every program as `$num`, named `num` after `use num;`:

```kl
//! Numbers' library items (Rust's `std::num`).

/// The error of a checked integer conversion (`u8.try_from(300)`).
pub struct TryFromIntError {}

impl Display for TryFromIntError {
    fn fmt(self, f: *Formatter) {
        f.write("out of range integral type conversion attempted");
    }
}
```

(its `Debug` is the automatic `TryFromIntError {}`). A program that never
uses it has none of it in its IR: the struct is a lazy type (W's mechanism
for `Option<cmp.Ordering>`, §25.3), and the `impl`'s method is lowered only
when reached.

**`?` converts the error with `From`** (Rust's `?`): in a function returning
`Result<_, F>`, `x?` on a `Result<_, E>`:

- with `E` and `F` the same type: main's `match`, unchanged (no call is
  inserted, so every program that compiles on main keeps its IR);
- with `F: From<E>` (a user `impl`, the built-in widening, e.g. a `u8` error
  into an `i64`): the early return is `return Err(F.from(e))`, the call
  resolved as any `From`;
- otherwise main's error, its help gaining "or implement `From<E> for F`".

On main the second case is an error ("`?` returns the error as it is: Kl
doesn't convert one error type to another"), so only refused programs
change. `?` on an `Option` converts nothing (Rust's).

**User conversions** follow §28.3: `impl From<i16> for Fixed`, then
`Fixed.from(n)`, `let f: Fixed = n.into()`, `T.from(n)` with `T:
From<i16>`, `i16: Into<Fixed>` by the rule. `impl From<Fixed> for f64`
(rule (c)) gives `let x: f64 = f.into()` and `f64.from(f)`.

### 28.7 Iteration (Q6)

#### 28.7.1 `Iterator`

In the prelude (Rust's prelude has it):

```kl
/// A source of values, one at a time: `next` gives `Some` until it gives
/// `None`. `for x in it` calls it.
pub trait Iterator {
    type Item;
    fn next(var self) -> Option<Self.Item>;

    // Consumers: take the iterator, run it.
    fn count(self: Self) -> i64 { ... }
    fn last(self: Self) -> Option<Self.Item> { ... }
    fn nth(var self, n: i64) -> Option<Self.Item> { ... }
    fn sum<S: iter.Sum<Self.Item>>(self: Self) -> S { S.sum(self) }
    fn product<P: iter.Product<Self.Item>>(self: Self) -> P { P.product(self) }
    fn max(self: Self) -> Option<Self.Item> where Self.Item: Ord { ... }
    fn min(self: Self) -> Option<Self.Item> where Self.Item: Ord { ... }

    // Adapters: take the iterator, give a new one (lib/iter.kl's structs).
    fn enumerate(self: Self) -> iter.Enumerate<Self> { ... }
    fn zip<U: Iterator>(self: Self, other: U) -> iter.Zip<Self, U> { ... }
    fn chain<U: Iterator<Item = Self.Item>>(self: Self, other: U) -> iter.Chain<Self, U> { ... }
    fn take(self: Self, n: i64) -> iter.Take<Self> { ... }
    fn skip(self: Self, n: i64) -> iter.Skip<Self> { ... }
    fn step_by(self: Self, step: i64) -> iter.StepBy<Self> { ... }
    fn peekable(self: Self) -> iter.Peekable<Self, Self.Item> { ... }   // I-b, §28.17 m13
}
```

Rust's meanings, Kl's types: counts and indexes are `i64` (Kl's index type,
where Rust has `usize`); `take(n)`/`skip(n)` with `n <= 0` take or skip
nothing, `nth(n)` with `n < 0` is `None`, `step_by(k)` with `k <= 0` panics
(Rust's `step_by(0)` panics); `max` gives the last of equal maxima and `min`
the first (Rust's, through `Ord.max`/`Ord.min`, which drop the other value);
`zip` ends with the shorter; `chain` runs the first to its end, then the
second. A run test checks each against the same program in Rust (§28.12).

These are the closure-free ones of Rust's list. Not in I: `map`, `filter`,
`fold`, `any`, `all`, `find`, `position`, ... (closures; main's message for
them stays, range_values.rs `CLOSURE_METHODS`); `rev` (needs
`DoubleEndedIterator`, §28.7.4); `collect` (needs `FromIterator` and a
collection type); `cycle`, `fuse`, `by_ref` (`for x in &it` covers the
last, §28.7.2).

**`peekable`** (§28.17 m13) is in I-b, written the way any user adapter
that buffers an item must be in Kl (a struct's fields can't hold a
projection, ID9): the item type is a parameter of its own, tied by a
`where` binding, and `peekable`'s signature passes the projection,

```kl
pub struct Peekable<I, T> { iter: I, peeked: Option<Option<T>> }

impl<I, T> Iterator for Peekable<I, T>
where
    I: Iterator<Item = T>,
{
    type Item = T;
    fn next(var self) -> Option<T> { ... }
}

impl<I, T> Peekable<I, T>
where
    I: Iterator<Item = T>,
{
    /// The next item, without taking it: a view of it, kept in `self`.
    pub fn peek(var self) -> Option<*const T> { ... }
}
```

(the parameters are `Self`'s, ID8; `I.Item` is inferred through the
binding, §28.3.4). The guide's chapter 12 teaches the idiom with it.

lib/iter.kl (Rust's `std::iter`), loaded with every program as `$iter`
(the prelude's `Iterator` names its structs), named `iter` after `use
iter;`:

```kl
pub struct Enumerate<I> { iter: I, count: i64 }

impl<I: Iterator> Iterator for Enumerate<I> {
    type Item = (i64, I.Item);
    fn next(var self) -> Option<(i64, I.Item)> {
        let x = self.iter.next()?;
        let i = self.count;
        self.count += 1;
        Some((i, x))
    }
}

// Zip<A, B> { a: A, b: B }: Item = (A.Item, B.Item).
// Chain<A, B> { a: A, b: B, first: bool }: Item = A.Item (B: Iterator<Item = A.Item>).
// Take<I> { iter: I, n: i64 }, Skip<I> { iter: I, n: i64 },
// StepBy<I> { iter: I, step: i64, first: bool } (the first item, then every step-th).

/// Adding up an iterator's items: `it.sum()` calls it.
pub trait Sum<A = Self> {
    fn sum<I: Iterator<Item = A>>(it: I) -> Self;
}

/// Multiplying them: `it.product()`.
pub trait Product<A = Self> {
    fn product<I: Iterator<Item = A>>(it: I) -> Self;
}
```

Rust's `Sum`/`Product` traits, so that a user type adds itself up with an
`impl iter.Sum for Fixed`. **For klc's number types they are built-in
rules** (§28.17 m14), not 18 written `impl`s: `S: Sum<S>` and `S:
Product<S>` for every integer type and `f64`, whose `sum`/`product` is
generated by `builtin_op` as the loop `{ var s: S = 0; while let Some(x) =
it.next() { s += x; } s }` (1 for `product`; wrapping, as Kl's `+` and
`*`), with the `next` call made an instance as any trait call is. That
keeps about 160 lines out of every build's parse and 18 entries out of the
impl table. The adapter structs' parameters have no bounds
(U's D4); only their `impl`s do. Nothing of lib/iter.kl is lowered unless
used: the structs are templates, every function generic.

**An `Iterator` is never `Copy`** (§28.17 M3; ID38). Kl's `Copy` is
structural, so without a rule every counter, `Fib` and adapter over a
`Copy` iterator would be `Copy`, and each `self: Self` method or `for`
would quietly work on a copy: `fn take3(it: *Fib) -> u64 {
it.take(3).sum() }` would leave the caller's `Fib` where it was, where Rust
(`&mut I: Iterator`) advances it, and a `break` out of `for x in it` would
let `it.next()` start again from before the loop, where Rust reports a use
of a moved value. Rust made its ranges non-`Copy` for this reason. So a
struct or enum with an `impl Iterator` (written, or lib/iter.kl's) moves,
as W makes a `Drop` type move: types.rs `owns` gains the arm (with
`moves_for_iterator` for the messages, as `moves_for_drop`), `Copy`
answers no, `#[derive(Copy)]` on it is refused ("an `Iterator` isn't
`Copy`: a copy would run on its own"), and a generic `Take<I>` moves for
every `I`. It owns no memory for that: A's drop of a `Fib` does nothing,
`drop` of one in a handler isn't heap use (W's m10 rule), and its automatic
`Clone` stays (a deep copy is a deliberate, written `clone(it)`). `take3`
above is then refused, "can't move `*it` out of a view: `take` takes the
iterator", with the help to loop on the view (`for x in it`, §28.7.2) or
call `next`/`nth`, which take `var self`. Ranges keep their `Copy`: their
implementation is built in, and making them move would refuse main's
programs that use a range twice. No program on main has an `impl` of the
prelude's `Iterator` (it doesn't exist there; a program's own trait named
`Iterator` is another trait), so no program on main changes.

#### 28.7.2 `for x in it`

`for PAT in EXPR` keeps every form main has, tried first and unchanged:
`lo..hi` (with `.rev()`/`.step_by(k)`), a range value (with the adapters
main takes at the top of the loop, range_values.rs `adapter_calls`), and an
array, slice, `[dyn]`, `box []`, String or str. Where main reports "cannot
iterate over X", I tries, in order:

1. `EXPR`'s type implements `Iterator` (a user `impl`, an adapter, a
   bounded type parameter; a range value never gets here, main's loop
   takes it first): the loop is

   ```text
   {
       var it$ = EXPR;                      // moved in
       'label: loop {
           match Iterator.next(&it$) {
               Some(PAT) => BODY,
               None => break 'label,
           }
       }
   }                                        // it$ dropped here, on every exit
   ```

   built in HIR from main's nodes (a block, a hidden local, `loop`, `match`,
   a trait call), so own.rs, borrow.rs, loans.rs, drops.rs and lower.rs see
   nothing new. `break` and `continue` (and their labels) mean what they
   mean in any `for`; `continue` calls `next` again.
2. `EXPR` is a writable view of such a type (`for x in &it`, a `*Fib`
   parameter): the same loop on the view (`next(it$)` with `it$` the view),
   so the iterator is advanced in place and usable after the loop (after a
   `break`, the rest is still there): Kl's `by_ref`. A read-only view
   (`&it` of a `let`) is an error naming why (the receiver's message).
   `EXPR` a `box` of such a type (`b: box Fib`, §28.17 n5): the box is moved
   into `it$`, `next` is called on what it holds (the box lends, R's
   receiver table), and A drops the box at the loop's end, as Rust's `for x
   in b` consumes a `Box<I>`.
3. otherwise main's message, with a note for a struct or enum of the
   program: "implement `Iterator` for `Bag` to loop over it".

**Ownership.** The iterator is moved into the loop (Rust's `for` consumes
it): a `let it = fib(9); for x in it {}` can't use `it` after the loop (U's
move error): an iterator is never `Copy` (§28.7.1), and a range value, the
`Copy` one, takes main's loop instead. Items are moved out of
`next` into the pattern: unlike `for` over an array, which can't bind
owning elements (chapter 20's limitation), `for s in words` over an
iterator of Strings binds each String, owned by the body; A drops it at the
end of each pass unless the body moves it, and on `break`, `return` and
`?` out of the body. The iterator, a local of the loop's block, is dropped
once at the block's end on every exit (A's elaboration), with whatever it
still owns (an adapter holding a consuming iterator over Strings frees the
ones not yet yielded). A panic drops nothing (A's rule).

**Patterns**: any irrefutable one, as main's `for` takes (`for (i, x) in
it.enumerate()`), checked by main's `for_pattern_body` rules.

#### 28.7.3 Views and items: why an iterator yields values

An associated type's value is storable (§28.2), so `Item` can't be a view: an
iterator over a slice yielding `*const T`, Rust's `slice::Iter<'a, T>`, would
be a struct holding a view of the slice, and Kl's views are second-class
(§9.2): no struct holds one (a `str` field only when static). Allowing it
needs either lifetimes, which Kl chose not to have, or "view structs"
(second-class structs, as tuples holding views already are), a change to D's
rules of its own. So in I:

- an iterator owns what it yields from (a consuming iterator over a user
  collection, moving items out) or computes it (a counter, `Fib`, a range,
  an index sequence);
- built-in sequences are not iterators, and have no `.iter()`: `for x in
  xs` over them stays main's loop (by value, `Copy` elements), and generic
  code over them takes a slice, `[]const T`, indexed; but the **owning**
  ones can be consumed, `v.into_iter()` on a `[dyn]T` or `box []T` (§28.7.4,
  §28.17 m12), which reaches every adapter and consumer
  (`v.into_iter().enumerate()`, `v.into_iter().sum()`);
- a user collection is looped over by index (`for i in 0..c.len()`), or
  consumed by an iterator it gives (`for x in stack.drain()`, an inherent
  method returning a user iterator struct that owns the stack).

This is §28.15's first item, with what it would take.

#### 28.7.4 The built-in implementations: ranges, and not sequences

`Range<T>` and `RangeInclusive<T>` (Q2's, `T` an integer type) implement
`Iterator<Item = T>` by built-in rule, so `fn total<I: Iterator<Item =
i64>>(it: I)` takes `0..10`, and `(0..10).zip(fib(100))` works. Their `next`
is generated HIR (`builtin_op`): `if r.start < r.end { let v = r.start;
r.start += 1; Some(v) } else { None }`; for a `RangeInclusive`, after
yielding `end` it leaves the range as `1..=0` (empty for every integer type,
and representable in every one, `MAX` ends included), since its layout
(main's, Q2: two fields) has no "exhausted" flag and changing the layout
would change every program using one. Rust's documentation leaves `start()`
and `end()` unspecified after exhaustion, which this meets.

- Ranges are `Copy`, so a range given to an iterator function is copied;
  `var r = 0..3; r.next(); for i in r {}` loops over 1 and 2 (main's loop
  over the value's current ends).
- **Main's adapters stay where they are**: `.rev()` and `.step_by(k)` at the
  top of a `for`'s sequence are still main's loop adapters on a range
  (no IR change, `adapter_calls` unchanged). Elsewhere, where main says
  "`.step_by(k)` makes no value", a range's `step_by` falls through to
  `Iterator`'s (an `iter.StepBy<Range<i64>>`), and `rev()` keeps main's
  error (no `DoubleEndedIterator` in I, §28.16 ID24). Ranges' other
  methods (`contains`, `is_empty`, `len`, `start`, `end`) are main's
  built-in ones, before any trait's (W's order); `len()` stays `u64`.
  range_values.rs's `ITERATOR_METHODS` message stays for the names I
  doesn't add (`peekable`, `collect`, `iter`, ...), and W's unit test of
  built-in method names against prelude methods gains `step_by` on ranges as
  its one listed exception.
- `Range<T>` with a parameter `T` isn't an iterator (no integer bound: U's
  D10 message, "a type parameter can't promise an integer type").
- **`into_iter()` for owning sequences** (I-b; §28.17 m12, ID39):
  `v.into_iter()` on a `[dyn]T` gives an `iter.IntoIter<T>`, and on a `box
  []T` an `iter.BoxIter<T>`, lib/iter.kl structs that own the sequence and
  yield its elements by value in order, each taken out (`take`, so what is
  left stays droppable), the rest and the storage dropped with the
  iterator (A). Owners are fine: `for s in words.into_iter()` binds each
  String, which `for s in words` (main's loop) can't. They are built-in
  methods found **last**, after every trait of the type (§28.3.9's rule),
  and W's built-in-name refusal doesn't list them, so a program on main
  with its own trait method `into_iter` on `[dyn]T` keeps it. Both are
  about 25 lines of Kl in lib/iter.kl. `String` gets none (Rust's has no
  `into_iter` either); arrays `[N]T` none (a value, copied by `for`
  already).
- Arrays, slices, `[dyn]`, `box []`, String and str implement no iterator
  trait (§28.7.3), and there is no `IntoIterator` in I: `for` over a value
  takes an iterator itself (Rust's `IntoIterator` would let `for x in coll`
  take a collection through `into_iter`; with only consuming iterators
  possible, an inherent `drain()` written by the collection's author says
  the same, and adding `IntoIterator` later, with `Iterator`s implementing
  it by rule, breaks no program; §28.16 ID23).

#### 28.7.5 Generic code over iterators

```kl
fn largest<I>(it: I) -> Option<I.Item>
where
    I: Iterator,
    I.Item: Ord,
{
    it.max()
}

fn total<I: Iterator<Item = u64>>(it: I) -> u64 {
    var s: u64 = 0;
    for x in it {
        s += x;
    }
    s
}
```

`largest(fib(100))` and `largest(0..10)` are instances `largest<Fib>` and
`largest<Range<i64>>`; in the second, `next` is the range's generated HIR.
In such an instance `for x in it` over the range is the desugared loop of
§28.7.2 (calls of `next`, inlined at `-O2`), not main's range loop: the
recheck of U's D19 lists this as a choice only a generic body makes, the
behaviour being the same.

### 28.8 Code generation, `lib/fixed.kl` and its measurement (Q7)

**Monomorphization per (trait, arguments, `Self`).** Every trait call is, in
the typed tree, a call of the trait's declaration with `Self` and then the
trait's arguments as its first type arguments (W's B2), followed by the
method's own; mono_traits.rs `resolve_method` gains the arguments: it finds
the `impl` of `Self`'s head whose trait arguments match (or the built-in rule,
§28.4, or the built-in operation, §28.5–§28.7) and gives the `impl`'s
function with its type arguments, the provided body's instance, or the
operation. U's worklist makes instances as before; an instance's projection
parameters are substituted with their normalized projections (§28.3.2) and
its associated constants with their values: `H::AssocConst(trait, type
arguments, index)` becomes the value's expression, substituted, as U's
`H::LayoutOf` becomes an integer (§23.6), with U's per-instance range check
of an integer constant (D25). No trait call, projection parameter or
`AssocConst` reaches lower.rs (the debug build's recheck asserts it, W's
check extended).

**Names.** W's `Trait<Type>.m` stays for a trait without parameters, so no
symbol of a W program changes. A generic trait's `impl` method or provided
body instance is named with `Self` first and the trait's arguments after it,
all of them (defaults written out): `From<fixed.Fixed,i16>.from`,
`ops.Add<V2<i64>,V2<i64>>.add` (IB6: a library trait's module in front), `Iterator<iter.Take<Fib>>.next` (`Iterator` has
no parameters: W's form). The symbol form is U's (`Form::Symbol`: no spaces,
`,` between arguments), quoted, with the trait's module in front (W's B3; a
klc library's as W names `$cmp`'s); unique because there is one `impl` per
(trait, `Self`, arguments), and a trait shares its name space with types, so
the name is never a struct instance's. Messages and hover show Rust's form:
"`Fixed.from` (of `impl From<i16> for Fixed`)". DWARF function names are the
same strings (lldb takes `b From<fixed.Fixed,i16>.from`, as U showed it takes
`<` and `,`); projections never appear in a name, since instances have none.

**Code size and cost.** As U's and W's: each instance is one function, a
trait call a direct call, a built-in operator in an instance the operation
itself. At `-O0` a user operator is a call (an `add` on a one-field struct
passes it in a register), an iterator adapter a call per `next` per layer; at
`-O2` LLVM inlines them, so `Fixed`'s `+` is an `add` and an adapter chain a
plain loop. Nothing is paid by a program that doesn't use I: no new runtime
function, no tables; the new libraries are traits, templates and methods
lowered only when reached. klc pays to parse and check the new library
source on every build (§28.17 m14 corrected the first estimate):

| Source | Lines (estimated, with doc comments) |
|---|---|
| lib/prelude.kl: the four conversion traits | 35 |
| lib/prelude.kl: `Iterator`, `next` and 14 provided bodies | 170 |
| lib/ops.kl: 24 traits (10 operators, 10 `...Assign`, `Neg`, `Not`, `Index`, `IndexMut`) | 130 |
| lib/iter.kl: 6 adapters, `Peekable`, `IntoIter`, `BoxIter`, `Sum`, `Product` (the number types' `impl`s built in) | 220 |
| lib/num.kl | 15 |
| total | about 570, 2.6 times W's prelude and cmp (223 lines) |

W measured its 223 lines at 3.2 ms of a debug klc's build of hello on the
PC (1.2 ms to 4.4 ms, `--emit-ll`, best of 20), about 14 µs a line; I's
would then cost about 8 ms on a debug klc and, release being several times
faster, 2–3 ms on the PC. On the board klc's front end runs roughly 100 to
200 times slower than the PC's (a 100 MHz in-order core), so the estimate
is 0.2–0.5 s a build, 2–4% of the 13 s a hello takes there (mostly LLVM).
**Measured, not assumed**: I1 records the line counts and the PC's cost
(W's method) with lib/ops.kl, lib/num.kl and the prelude's conversions
loaded, and I7 again with lib/iter.kl and `Iterator`; the board's cost is
measured natively by the supervisor's board-native run (a script in the
kit timing `klc build --emit-ll hello.kl` ten times with the libraries
and, through a hidden `KLC_NO_I_LIBS=1` that skips loading them, without:
the hello doesn't need them), recorded in the status. If the board's cost
is over 2% of the hello's build, I-b loads lib/iter.kl only for programs
whose files mention one of the names that can reach it (`Iterator`,
`iter`, `into_iter`, `for` over something not a built-in sequence or range,
a range's iterator methods), found by a token scan before parsing, and
the build reports it as a decision for Graham. The built-in `Sum` and
`Product` for the number types (§28.7.1) already keep about 160 lines out. Measured in I's tools step as U5 and W4 did:
tests/run/gtraits_many.kl (30 types each with `ops.Add`, `ops.Mul`, a `From`
and an iterator, a generic function over them at each) against the same
written by hand: IR size, `klc build` time and peak memory at `-O0` and
`-O2`, `.text` on x86-64 and klausscpu-linux; recorded in the status.

**lib/fixed.kl** (a library, loaded only by `use fixed;`, yielding to a
program's own `fixed.kl`, WD24): `Fixed`, a signed Q16.16 number (Rust's
`fixed` crate's `I16F16`): 16 integer bits, 16 fractional, range −32768 to
32767.99998, step 1/65536.

```kl
//! Fixed-point numbers: `Fixed`, a signed Q16.16 ...

#[derive(PartialOrd, Ord)]
pub struct Fixed { bits: i32 }

impl Fixed {
    pub let ZERO: Fixed = Fixed { bits: 0 };
    pub let ONE: Fixed = Fixed { bits: 65536 };
    pub let MIN: Fixed = Fixed { bits: -2147483648 };
    pub let MAX: Fixed = Fixed { bits: 2147483647 };
    pub let DELTA: Fixed = Fixed { bits: 1 };         // the smallest step
    pub fn from_bits(b: i32) -> Fixed { ... }
    pub fn to_bits(self) -> i32 { ... }
    pub fn from_f64(x: f64) -> Fixed { ... }          // nearest; panics on NaN or out of range
    pub fn to_f64(self) -> f64 { ... }                // exact
    pub fn abs(self) -> Fixed { ... }
    pub fn floor(self) -> Fixed { ... }
    pub fn to_i32(self) -> i32 { ... }                // the floor, as an integer
}
```

- Operators: `ops.Add`, `Sub`, `Mul`, `Div`, `Rem`, `Neg` with a `Fixed`,
  `Mul<i32>` and `Div<i32>`, `impl ops.Mul<Fixed> for i32`, and every
  `...Assign` of these. Wrapping on overflow, as Kl's integers (chapter 2);
  `*` is a 64-bit product shifted right by 16 (rounding toward minus
  infinity, an arithmetic shift), `/` the dividend shifted left by 16 and
  divided (rounding toward zero, as Kl's integer division; by zero it
  panics as an integer division does).
- Conversions: `From<i16>` (exact; `i8` and `u8` go through `as i16`, so
  an integer literal argument has one candidate type, §28.3.4),
  `TryFrom<i32>` and `TryFrom<i64>` (`num.TryFromIntError` outside the
  range), `impl From<Fixed> for f64` (exact; rule (c)).
- Order: derived (the bits' order is the numbers'); equality automatic.
- `Display` and `Debug`: the shortest decimal that reads back as the same
  value (at most five fractional digits), as the `fixed` crate prints: `1.5`,
  `0.1` (for the nearest Q16.16 to 0.1), `-32768`.
- From I-b: `iter.Sum` and `iter.Product` for `Fixed`.
- Its tests: `test fn`s in the file (`klc test lib/fixed.kl`: edge values,
  wrapping, rounding, printing every power of two and random values against
  `to_f64`), doc examples (`klc test --doc`), and tests/run/fixed_basic.

**The example and its measurement.** examples/fixed_vs_f64.kl (every
target): one generic Mandelbrot renderer, `fn render<T: Real>(...) ->
String`, over a trait the example declares,

```kl
trait Real: Copy + PartialOrd + ops.Add<Output = Self> + ops.Sub<Output = Self>
    + ops.Mul<Output = Self> + ops.Div<Output = Self> + From<i16> {}

impl Real for f64 {}
impl Real for Fixed {}
```

prints the 48×16 picture for `f64` and for `Fixed`, and the number of cells
where they differ (0 expected at that size; the run test fixes the output).
tests/hw/fixed_cycles.kl (bare metal, as examples/atomic_ticks.kl measures
with `cpu.cycle()`) renders both, times each with `cpu.cycle()` and prints
booleans only ("Fixed is faster than f64: true"), so its output is fixed; the
counts themselves (cycles per picture for each type, at `-O0` and `-O2`,
on klausscc, and on the board through the bare-metal kit) are taken in the
build with a copy of the program that prints them, and recorded in the
status beside `.text` of `render<f64>` and `render<fixed.Fixed>`. What the
measurement is expected to show: KlaussCPU has 64-bit registers and MUL/DIV
(CPU_ARCHITECTURE.md), and its `f64` is compiler-rt's software arithmetic
(milestone N), so `Fixed`'s `*` (a sign extension, a MUL, a shift) should
beat `f64`'s (a call of `__muldf3`) by a wide factor; the status records the
factor, whatever it is.

### 28.9 Interactions (Q8)

- **A's automatic drop.** An operator's operands are arguments by value
  (`self: Self`, `rhs: Rhs`): `a + b` on an owning type moves both into
  `add`, which drops what it doesn't return (A, inside the `impl`); a chain
  `a + b + c` moves the first result into the second call, so nothing is
  dropped between; a result not stored (`print(a + b)`) is a temporary,
  dropped at the statement's end. `String + str` isn't Kl (no built-in
  `Add` for `String`, none allowed for a user, §28.5.2). **Operators on
  owning types always consume both operands** (§28.17 m11): a trait's
  arguments can't be views (U's storable rule) and W refuses `impl`s for
  view heads, so there is no Rust `impl Add for &BigInt`; code that keeps
  its operands writes `clone(a) + clone(b)`, paying the copies, which
  chapter 12 shows with its cost; §28.15 lists view operands. Through an index,
  assignment drops the old value (§28.5.5). `?`'s conversion moves `e` into
  `from`. A `for` over an iterator drops the iterator once and each item
  unless moved (§28.7.2). The drop plans are the template's, emitted per
  instance where the type owns (A's §27.8): a projection parameter without
  `Copy` is an owner in the plan, nothing at an instance where it is `i64`.
  E0509 (no move out of a `Drop` type's part) is unaffected: the adapters
  have no `Drop`.
- **D's borrows.** User operators and index calls are ordinary `H::Call`s:
  own.rs, borrow.rs and loans.rs see them as such (no new node). View
  sources come from the trait's declaration (W's §25.10): `index`'s result
  is a loan of the base only. A parameter reaches the view targets of its
  bounds' view-returning methods (W's rule); `Index.index` returns a
  `*const Self.Output`, so a `T: ops.Index<K>` reaches `T.Output` (its own
  projection parameter) and what it holds. A projection of the parameter
  itself doesn't count as "another type parameter", which in W makes a
  parameter reach every type: it is determined by the parameter, as a
  type the parameter holds would be. A projection parameter is otherwise a
  leaf, as U's parameters are (D18). The view targets of a bound's methods
  are worked out after substituting the bound's arguments and bindings
  (`T: ops.Index<K, Output = u8>` reaches `u8`), and through projection
  parameters' own bounds transitively; a wrong answer there can only refuse
  too much, never accept too much, since every body is still checked
  against its trait's sources (the review's note): `fn f<I: Iterator>(it: *const I, k:
  *const I.Item) -> *const I.Item` has one source, `k`.
- **Operations that run user code** (W's WD15). A user operator, conversion,
  index or `next` is a call in the typed tree, so §9.4's global-owner rule
  applies to it as to any call; W's list of operations that *may* run user
  code (`==`, `print`, `clone`, ...) is unchanged. In generic code a trait
  call on a parameter is a call in the template; an instance at a built-in
  type replaces it with the operation, which needs less (the generic check
  was the stricter, U's argument).
- **Handlers** (`every`, `interrupt`; §28.17 M2, ID40). W's WD16 counts a
  trait call on a parameter as calling every implementation of the trait
  in the program. For I's traits that would make the core of what I offers
  in handlers depend on the whole program: every adapter's `next`, every
  provided body of `Iterator`, `Sum`, and generic numeric code over `ops`
  call their traits on parameters, so one allocating `impl Iterator` (a
  line splitter yielding Strings, in another module) would refuse `for
  (i, f) in fib(100).enumerate()` in an `every`, and one allocating `impl
  ops.Add` (a `BigInt`) would refuse `lerp<Fixed>`. So **calls of I's
  traits are followed per instance**, the way W's B5 already decides
  `drop` (`handler_drops`): check.rs `contexts` skips a call of one of I's
  traits (the `ops` traits, the conversion traits, `Iterator`, `Sum`,
  `Product`) on a parameter, and after monomorphization a walk from each
  handler over the instances it reaches (the same instances mono.rs made,
  so the same type arguments) reports any heap use or wait in a function
  one of those calls resolves to, at the handler, with a note at the heap
  use and the chain of instances between. Calls of W's traits and of the
  program's own traits keep WD16's worst case, so no message W gives
  changes. The walk is built in I3 for the `ops` and conversion traits and
  extended in I7 to `Iterator`, `Sum` and `Product`; it generalizes B5's,
  which already walks instances from handlers. `Fixed`, the adapters and
  the built-in `Sum`/`Product` use no heap, so they work in handlers
  wherever the program's other implementations do.
- **Checked builds.** Nothing new is checked at run time: `TryFrom`'s range
  test is ordinary code, `Fixed` wraps as Kl's integers, an index call's
  view is a view like any. Every run test also runs checked (the suite's
  rule).
- **`--leak-check`.** Nothing new: iterators and their items are owners A
  drops; gtraits_iter runs clean under it with owning items, `break` and
  `return` out of loops.
- **Bare metal.** Everything in I is target-independent (no runtime, no
  OS): each run test runs on the three targets, lib/fixed.kl included.
- **C interop.** `export fn` stays non-generic (U); a projection in an
  `export fn`'s or `extern fn`'s signature is normalized where written (so
  `<Fixed as ops.Add>.Output` is `Fixed`, which C sees as its struct), and
  one on a parameter can't occur (no parameters there). Trait methods never
  cross to C (W). A `#[repr(C)]` struct may implement operators.
- **Debugging.** No new layouts: kl_lldb.py needs nothing, but gains a
  summary for `fixed.Fixed` (its decimal value beside the bits, `1.5 (bits
  98304)`), as it has for Kl's strings.

### 28.10 Tooling (Q9)

**The language server** (src/lsp*.rs, src/ide.rs), extending W's:

- **Hover**: on an operator of a trait operand (`+`, `-x`, `+=`, `[]`), the
  method it calls, "`V2.add` (of `impl<T: ops.Add<Output = T>> ops.Add for
  V2<T>`)", and for a built-in one nothing new (main's hover); on a `for`'s
  `in` over an iterator, the `next` it calls; on a projection (`T.Item`,
  `Self.Item`), its normal form where known ("`Fib.Item` = `u64`") and its
  trait otherwise; on `?` converting, the `from` it calls; on `x.into()`,
  the `From` it is; on an associated type or constant, its declaration and
  doc comment; on a trait's parameter, its default; on any method call,
  which trait's method it is (so that §28.3.9's ordering, which can switch
  silently when a program adds a trait, is visible: "`u8.into` of the
  program's `Conv`, before the prelude's `Into`"; §28.17 n4).
- **Go to definition**: from an operator, a `for`'s `in`, a converting `?`,
  `into()`, to the `impl`'s method (or the trait's declaration for a
  parameter); from a projection or `T.ZERO` to the `impl`'s `type`/`let`
  where the type is known, else to the trait's; from a binding (`Item =`) to
  the associated type. Go to implementation (W's) lists every `impl` of a
  generic trait, each with its arguments.
- **References and rename**: an associated type or constant across its
  trait, every `impl`'s item, every projection, binding and `T.NAME`; refused
  when the new name clashes in the trait or an `impl`, or is a library
  trait's (W's rule for the prelude's methods). A trait's parameter renames
  within the trait.
- **Completion**: after `T.` and `Self.` in a type, the associated types of
  the bounds; in an expression, their constants beside W's functions; after
  `Fixed.`, inherent constants; inside `Iterator<` in a bound, `Item = `;
  after `<T as `, the traits `T`'s bounds have (or the file sees); after
  `where`, the item's parameters; inside an `impl` of a trait, the missing
  items (W's methods, and `type`/`let` lines); `ops`, `iter`, `num` after
  `use `, and `fixed`.
- **Signature help** on a generic trait's method shows the signature with
  `Self` and the trait's arguments substituted where known (`fn
  add(self: V2<i64>, rhs: V2<i64>) -> V2<i64>`).
- **Quick fixes** (from the checker's `Diag::fix`): implement missing items
  (W's, with associated types and constants: below); add a bound on a
  projection as a `where` predicate (creating the clause if there is none);
  the qualified form for an ambiguous projection or function (one fix per
  trait), and for W's ambiguity between two prelude traits on one type (a
  type both `Ord` and an `Iterator`: `x.max()` offers `Iterator.max(x)` and
  `Ord.max(x, y)`; §28.17 n6); the `AddAssign` `impl` from `Add` (§28.5.4); `const` to `let`;
  a binding moved out of an `impl` header into its body; `impl Into` to
  `impl From` (§28.4); `use ops;` where an operator trait is named unseen
  (W's unseen-trait fix), only where it would reach klc's library (§28.3.9);
  in a module whose own item hides a new prelude name, messages and fixes
  say "the prelude's `Iterator`" (§28.17 m4).
  The missing-items fix writes a method as W does (`panic("not
  implemented")` body) and an associated type or constant without a value
  (`type Item;`, `let ZERO: Fixed;`), which klc then reports as "give
  `Item` its type": the reminder rust-analyzer gives (§28.16 ID33).
- **Document symbols** list associated types and constants under their
  trait and `impl`; an `impl` of a generic trait is named with its arguments
  (`impl From<i16> for Fixed`).

**`klc doc`**: a trait's page shows its parameters with defaults, its
associated types (with bounds) and constants (with defaults) before its
methods, and "Implementations" with each `impl`'s arguments; a type's "Trait
implementations" lists each `impl` (`ops.Add<i32>`, `ops.Mul<Fixed>` of
`i32` under `Fixed`'s page too, rule (c)'s `impl`s being about it), with its
associated values; signatures show `where` clauses; inherent constants are
listed with the type's functions. The built-ins page's "The prelude" gains
`From`, `Into`, `TryFrom`, `TryInto` (with the built-in conversions as a
table, from the same rules `satisfies` uses, checked by a unit test as W's
`bound_docs_examples`) and `Iterator` (ranges built in); libraries `ops`,
`iter`, `num`, `fixed` get pages when the program uses them (W's rule).
Never an instance (U's D28).

**`klc fmt`**: §28.2's layouts; fmt_tests.rs round-trips each form, and the
suite's check that every .kl file and guide fence is formatted covers the new
libraries.

**DWARF and lldb**: §28.8's names; tests/debug/gtraits: `b
ops.Add<V2<i64>,V2<i64>>.add` (IB6: a library trait's module in front), `b Iterator<Fib>.next`, a breakpoint in a
provided body (`Iterator.count`) hit by two instances, `bt` through an
operator call and through a `for` over an iterator, `frame variable` of a
`Fixed` (the summary) and of an `iter.Enumerate<Fib>`.

**Editors**: Vim and VS Code colour `where` (after a signature or `impl`
header), `type` and `let` inside trait and `impl` bodies, the new prelude
traits (`From`, `Into`, `TryFrom`, `TryInto`, `Iterator`) as types, and
`as` inside `<...>` (already a keyword); the guide's and klc doc's
highlighters likewise. The extension goes to 0.9.0, its README's changelog
saying what I brings.

### 28.11 What changes, file by file

| File | Change |
|---|---|
| lib/prelude.kl | `From`, `Into`, `TryFrom`, `TryInto`; `Iterator` (I-b) |
| lib/ops.kl, lib/num.kl, lib/iter.kl (new; iter in I-b), lib/fixed.kl (new) | §28.5, §28.6, §28.7, §28.8; driver.rs's library table (`ops`, `iter`, `num` loaded with every program under `$ops`, `$iter`, `$num`; `fixed` on `use`) |
| src/ast.rs | `TraitDecl::params` (with defaults), associated types and constants; `ImplDecl`'s trait arguments, associated values and inherent constants; `GenericParam`'s bounds with arguments and bindings (`BoundRef`); `where` on `FnDecl` and `ImplDecl`; `TypeExprKind::Path` (dotted, any length) and `Qualified`; `ExprKind::Qualified` |
| src/lexer.rs | nothing (`as`, `<`, `=` exist; `type`, `where` stay identifiers) |
| src/parser.rs | §28.2: generic trait declarations (W's `<` refusal goes), bindings in bounds, `type`/`let` items, `where` (U's refusal goes), projections and the qualified form in types and expressions, `<<` split where a `<` is expected; the refusals with their notes |
| src/fmt.rs, src/fmt_tests.rs | the forms of §28.2, `where` layout; round trips |
| src/modules.rs | the three libraries' internal identities and yielding (W's mechanism, X6's for a program's own `ops.kl`/`iter.kl`/`num.kl`); the five new prelude names in `hides_prelude`, never reserved (§28.3.9); the walker rewriting qualified names in bounds' arguments, bindings, projections, `where` and qualified forms |
| src/types.rs | `TraitInst` (trait, arguments, bindings); `Bounds` over trait instances, merged per (trait, arguments); `owns`'s arm for a type with an `impl Iterator` (§28.7.1); `TraitDef` params, defaults, associated types (bounds), constants; `ImplDef` trait arguments, associated values and constants; the impl table to `Vec`; projection parameters in `ParamDef` (`ParamOf::Projection`); `type_name` of generic trait instances' functions; `has_param` seeing projection parameters |
| src/names.rs, src/names/traits.rs | declarations: trait parameters and defaults, associated items, `impl` headers with arguments, projections resolved (concrete ones normalized, parameters' made), `where` folded into bounds, overlap by unification, the orphan rule's (c), the rules' refusals (`Into`, `From<X> for X`), cycle and depth checks, signatures compared after normalization, inherent constants, the built-in-name rule for constants |
| src/check.rs | `binary`/`unary`/`compound_operand`/indexing: the trait path after main's (§28.5.2; main's hint kept for a number first operand), IndexMut upgrades on places rooted at an index; `for_loop`'s iterator, view and box cases (§28.7.2); `x.y` with constants, through associated types; the qualified form; method lookup's last place for I's built-in implementations and `into_iter` (§28.3.9); `contexts` skipping I's traits' calls on parameters (§28.9) |
| src/check/generic.rs | `satisfies` over trait instances, `project`, impl selection and inference over trait arguments (§28.3.4), bindings checked, expansion edges of trait arguments |
| src/check/ops.rs | the operator and conversion predicates (built-in implementations), shared with `binary`; `Why::Binding` |
| src/check/traits.rs | trait calls with trait arguments, `Trait.<A>.f`, the qualified call, associated constants, the ambiguity and "can't tell which `impl`" errors with their fixes; `trait_edges_of` with per-method provided-body edges and undecided "every `impl`" edges (§28.3.8, B1) |
| src/check/option.rs | `?` with `From` (§28.6) |
| src/check/range_values.rs | `step_by` outside a `for` falling through to `Iterator`; `ITERATOR_METHODS` trimmed to what I lacks |
| src/check/convert.rs | nothing (`as` unchanged) |
| src/hir.rs | `H::AssocConst`; `Program::traits` with instances; `sources_of` for projections (§28.9) |
| src/own.rs, src/borrow.rs, src/loans.rs, src/drops.rs | nothing new by design (everything is `H::Call`, `H::Deref`, blocks and `match`); the evaluation-order table's new rows (user operators, index calls, `+=` on a trait operand, the `for` desugaring) |
| src/mono.rs, src/mono_traits.rs | `resolve_method` with trait arguments and rules; projection parameters and `AssocConst` substituted (with the constants' cycle check); `builtin_op` for operators, conversions, ranges' `next`, the number types' `Sum`/`Product`; the recheck's two allowed divergences and assertions; the handlers' per-instance walk for I's traits (B5's `handler_drops` generalized, §28.9) |
| src/lower.rs, src/lower/print.rs | nothing new (lazy types for the libraries' concrete types: W's mechanism, extended) |
| src/debuginfo.rs | the names of §28.8 |
| src/cabi.rs | projections normalized in C signatures |
| src/ide.rs, src/lsp*.rs | §28.10 |
| src/doc.rs, src/doc_html.rs, src/doc_builtins.rs | §28.10 |
| src/markdown.rs, tools/build-guide-html.py | highlighting |
| editors/vim, editors/vscode (0.9.0), editors/vscode/lldb/kl_lldb.py | §28.10 |
| docs | the guide: chapter 10 (`where`), 11 (generic traits, associated types and constants, the qualified form, the orphan rule's (c), "Not there" shortened), a new chapter 12 "Operators, conversions and iterators" (later chapters renumbered 13–22 in the last docs commit, as W did; §28.16 ID28), 6 (drops of iterators and items), 16/18 (Fixed in handlers), 20 (grammar, errors, Known limitations), 21 (lldb's names, the Fixed summary); README "Generic traits (I)"; this section's status; OPEN_ITEMS |

### 28.12 Tests

Each run test on x86-64 (-O0, -O2, `-g`, checked), built for
klausscpu-linux (normal and checked), and on bare metal on klausscc, as the
suite does; each fail test with its full messages; new programs' IR hashes
added to tests/ir.sums.

- **tests/run**: gtraits_basic (§28.1's program; generic traits with several
  `impl`s chosen by argument, by expected type and by the only candidate;
  defaults; `Trait.<A>.f` and the qualified forms; associated types
  through `Self`, parameters, chains and supertraits; bindings; associated
  constants in traits, defaults, inherent ones, in generic code;
  `where` on functions, methods and `impl`s; supertraits with arguments),
  gtraits_ops (every operator on user types, each `...Assign`, mixed
  operands both ways, `Neg`/`Not`, shifts by several types, `Index`/
  `IndexMut` in each writing context, a generic numeric function at `i64`,
  `f64`, `u8` and a user type, `Output` of another type, an owning operand
  type moved and dropped, checked under `--leak-check`), gtraits_convert
  (every built-in `From` and `TryFrom` pair at its edges (`MIN`, `MAX`, 0,
  −1), `Into`/`TryInto` through the rules, user `From`/`TryFrom` with rule
  (c), `?` converting with a user `From` and with a built-in widening),
  gtraits_iter (I-b: user iterators, every adapter and consumer, ranges as
  iterators including a `u8` range `0..=255` and `i8.MIN..=i8.MAX`, `for x in &it`
  then the rest, owning items with `break`, `return` and `?` out of the
  body under `--leak-check`, items with a `Drop` and its order, generic code
  over iterators), gtraits_modules/ (a generic trait in one module, `impl`s
  in the trait's, the type's and an argument's module (c), used from a
  third), gtraits_shadow/ (main's programs keep their meaning: a program's
  own `ops.kl`, `iter.kl`, `num.kl`, `fixed.kl`; items named `From`,
  `Iterator`, `Sum`; a user trait with `next` on `Range<i64>` and with
  `into`/`from` on `u8`, each still called, §28.3.9), gtraits_names
  (symbols and printed names across modules), gtraits_every (handlers using
  `Fixed` and iterators), gtraits_many (the cost), fixed_basic (lib/fixed.kl
  through a program), and the run tests' twins: gtraits_iter's and
  gtraits_convert's expected output checked once against the same programs
  in Rust (rustc on the PC; the twins kept in ~/.cache/kl-gtraits-tmp, as
  Q2's float tests were checked).
- **Added after the design review** (§28.17), each a regression test for its
  finding: gtraits_compose (run; B1: a user trait with a provided body
  composed generically, main's p6b.kl; a user adapter over `iter.StepBy<I>`
  and a user adapter over a user adapter, against Rust's output; in I-a the
  user-trait half, in I-b the iterator half); gtraits_ops gains `k * 2`, `2 *
  k`, `k * if c { 2 } else { 3 }`, `k * match ...`, `k * { 4 }` and
  `f64.from(3)` in a program with `use fixed;` and the same without, the
  outputs equal (M1), `k += m` through a rule-(c) `AddAssign` (m5), and
  `g[i].x = v`, `g[i].x += 1`, `g[i][j] = v`, `&g[i].f` as a `*T`, `match
  g[i]` (m5); gtraits_handlers gains a run case (M2: an allocating `impl
  Iterator` and an allocating `impl ops.Add` in one module, `enumerate()`
  over a counter and `Fixed` arithmetic in an `every` in another) and keeps
  its fail case for an allocating instance actually reached;
  gtraits_iter_copy (fail; M3: `take3` through a `*Fib`, a `Fib` used after
  a `for`, `#[derive(Copy)]` on an iterator; a run part: a range used twice,
  as on main); gtraits_convert gains `TryFrom<T> for T` and `i64.try_from(5)`
  (m1), `f64.from(3)` and `T.from(3)` with `i32` among several candidates
  (m2); gtraits_syntax gains `Option<<T as Iterator>.Item>`, `f.<<T as
  X>.Y>()` (m3; and fmt_tests); gtraits_shadow gains a program with its own
  `ops.kl` (operators on klc's types and on `Fixed` still work; naming
  `ops.Add` gets XD6-style error; no `use ops;` fix) and items named
  `Iterator` and `From` with the prelude's still reached by `for` and `?`
  (m4); gtraits_basic gains constants through associated types (`I.Item.ZERO`),
  an enum variant beside a trait constant, a constant cycle (fail),
  `impl Bounded for i64 { let MAX ... }` with `i64.MAX` and `T.MAX` (m6),
  bounds merged and conflicting bindings (m8), inference through a binding
  (`sum_all(fib(9))`, m9), `where i32: ops.Mul<T>` (m10); gtraits_iter gains
  `into_iter()` on `[dyn]String` and `box []i64` under `--leak-check` (m12),
  `peekable`/`peek` (m13), `for x in b` with `b: box Fib` (n5);
  gtraits_ops gains `let p = &make()[i];` (n1); tests/lsp/gtraits gains the
  hover naming the trait of `u8.into` (n4) and the two fixes for `x.max()` on
  an `Ord` iterator (n6).
- **tests/hw**: gtraits_irq (bare metal: `Fixed` arithmetic and an iterator
  in an interrupt handler), fixed_cycles (§28.8).
- **examples**: fixed_vs_f64 (§28.8).
- **tests/fail**: gtraits_syntax (every refusal of §28.2 with its note and
  fix), gtraits_decl (missing and extra associated items, bindings in an
  `impl` header, a default naming a later parameter, bounds on a trait's
  parameter, an unstorable associated value, a value missing its bounds,
  overlap including the unification cases, each case of the orphan rule,
  `impl Into`, `impl From<X> for X`, a projection cycle and the depth
  limit, an associated constant as an array length, a constant named like
  a built-in item, signatures differing after normalization),
  gtraits_calls (can't tell which `impl`, can't infer `into`/`sum`, an
  ambiguous projection and function with the qualified fixes, an unmet
  binding, an unmet `where` with the fix, a projection naming no associated
  type with "did you mean"), gtraits_ops (each operator on a type without
  the trait: main's text plus the help; a parameter's missing bound with
  its fix; `+=` without `AddAssign` with the generated `impl`; a write
  through an `Index`-only type; moving out of `g[i]`; `Index<str>`;
  slicing a user type), gtraits_convert (`?` with no `From`, `3.into()`),
  gtraits_iter (a read-only view in `for`, a view `Item`, `Range<T>`,
  `rev()` outside `for`, a closure adapter's message unchanged),
  gtraits_views (the one-input rule with `Index` and projections, the
  `k`-only source of §28.9), gtraits_handlers (an allocating `impl` of a
  trait called on a parameter in a handler), gtraits_recursion (growth
  through a projection stopped by the backstop, with the chain).
- **tests/lsp/gtraits**: §28.10's hover, definition, implementation,
  references, rename and its refusals, completion, signature help, quick
  fixes (each applied and the result checked), document symbols.
- **tests/debug/gtraits**: §28.10.
- **klc doc** (tests/doc): a generic trait's page with parameters,
  defaults, associated items and `impl`s with arguments; a type's "Trait
  implementations" with rule (c)'s; the prelude's conversions table;
  `ops`/`iter`/`num`/`fixed` pages; `klc test lib/fixed.kl` and `klc test
  --doc lib/fixed.kl`.
- **src/fmt_tests.rs**: every form of §28.2.
- **Unit tests**: the unifier and overlap (including the occurs check); the
  orphan rule's table; each operator and conversion predicate against
  `binary`/`unary`/`as` for every built-in type pair (the predicate says yes
  exactly where main's code accepts); `project` on parameters, chains,
  supertraits, concrete and generic heads; the built-in method-name test
  with its one exception (`step_by` on ranges); `type_name` of generic
  trait instances in both forms; the new libraries check with no
  diagnostic, and a program using none of them has IR equal to the IR built
  without loading them.

### 28.13 The steps, the governing-rule check, the board, and the split (Q10)

**The split** (recommended, §28.16 ID32): **I-a**, the language, operators,
conversions and `Fixed` (I1–I6), then **I-b**, iteration (I7–I8), each built,
reviewed, verified, run on the board and merged on its own, on one design
(this section). Why: I is larger than W (a type-level feature, projections,
running through the checker and monomorphization, plus three libraries and
`for`); iteration needs I-a's associated types but nothing in I-a needs
iteration; their governing-rule surfaces are separate (I-a: operators, `?`,
method lookup on built-in heads; I-b: `for`, ranges' methods), so each
review can attack one; and a problem in iteration's design (§28.7.3's
limits are the likeliest to be questioned) then doesn't hold up operators.
If Graham prefers one build, the steps are the same, in one branch.

Each step builds and passes `cargo test` (debug and release, with the debug
recheck) and editors/vscode-test, checks tests/ir.sums unchanged for every
recorded program, and diffs every tests/fail output against main's (only
invariant 1's kinds may differ).

- **I1, declarations**: ast, parser, fmt (every form of §28.2 and its
  refusals); types.rs (trait instances, `Bounds`, `TraitDef`/`ImplDef`
  extended, projection parameters); names.rs (trait parameters and
  defaults, associated items, `impl` headers, overlap by unification, the
  orphan rule's (c), cycles); modules.rs and driver.rs (lib/ops.kl and
  lib/num.kl loaded, traits only so far; the prelude's conversion traits).
  Uses in bodies refused with "checked from I2 on". Tests: gtraits_syntax,
  gtraits_decl, gtraits_shadow (it must pass here), fmt. The IR check with
  the libraries loaded.
- **I2, checking and monomorphization**: `satisfies` over instances,
  `project`, impl selection and inference, bindings, `where`, associated
  constants (trait and inherent), the qualified form, `Trait.<A>.f`, trait
  calls with arguments; `resolve_method` with arguments, projection
  parameters and `AssocConst` in instances, names and symbols, DWARF, the
  recheck; method lookup's last place for I's built-in implementations;
  bounds merged, inference through bindings, `where` on concrete subjects,
  constants' cycles; **the expansive-cycle test's fix (B1, §28.3.8)**, with
  W's tests/fail/traits_recursion checked unchanged and main's p6b.kl now
  accepted (listed). Tests: gtraits_basic, gtraits_calls, gtraits_views,
  gtraits_recursion, gtraits_compose (its user-trait half), gtraits_modules,
  gtraits_names; tests/debug/gtraits (its I-a part).
- **I3, operators**: lib/ops.kl's traits used, the built-in predicates
  shared with `binary`, the trait path in `binary`/`unary`/compound/index,
  IndexMut contexts, `builtin_op` for operators, the messages; the
  handlers' per-instance walk for the `ops` traits (M2). Tests:
  gtraits_ops (run and fail), gtraits_handlers, gtraits_irq.
- **I4, conversions**: the prelude's conversion traits, the rules of §28.4,
  the built-in `From`/`TryFrom` (with `TryFrom<T> for T`), lib/num.kl, `?`
  with `From`; the per-instance walk covering the conversion traits.
  Tests: gtraits_convert (run, fail, twins).
- **I5, `Fixed`**: lib/fixed.kl, its tests, examples/fixed_vs_f64.kl,
  tests/hw/fixed_cycles.kl, the measurement; gtraits_many and the cost.
- **I6, tools and docs of I-a**: the language server, klc doc, kl_lldb.py,
  Vim/VS Code (0.9.0), the guide (chapters 10, 11, the new chapter 12's
  operators and conversions, 20, 21), README, this section's status,
  OPEN_ITEMS; tests/lsp/gtraits, the doc tests; board-native.sh; the five
  board kits from a clean tree.
- **I7, iteration** (I-b): the prelude's `Iterator`, lib/iter.kl (adapters,
  `Peekable`, `IntoIter`/`BoxIter` and the `into_iter()` methods, `Sum`,
  `Product`, `Fixed`'s `impl`s), the number types' built-in `Sum`/`Product`,
  ranges' built-in `next`, the `for` cases (views, boxes), `step_by`'s
  fall-through, iterators not `Copy` (M3), the per-instance handler walk
  extended to `Iterator`/`Sum`/`Product` (M2); the front-end cost measured
  again (m14). Tests: gtraits_iter (run, fail, twins), gtraits_iter_copy,
  gtraits_compose (its iterator half), the lsp and debug parts for
  iteration.
- **I8, tools, docs and kits of I-b**: chapter 12's iteration part, chapter
  6, 20, README, the status, OPEN_ITEMS, the kits.

Then, for each part, the independent reviews of the build, their fixes,
the verification, the board, the merge (Graham, 2026-11-30: merge after the
board tests without waiting for him).

**The governing-rule check** (as A's, §27.18): main's klc and I's (at
I6 and again at I8) over every program of the repository: tests/run,
tests/hw, examples, tests/fail, tests/debug, tests/klctest, the guide's
extracted programs, each on the targets its `// targets:` line names
(x86_64-linux, klausscpu-linux, klausscpu-none), at -O0 without and with
`-g`, and `--checked`: the IR byte for byte, the diagnostics (stderr) text
for text, and for every program that runs, its output and exit status.
Expected: 0 IR differences with and without `-g`, 0 output differences, and
diagnostics differing only for programs main refuses, in invariant 1's
kinds, each listed by program in the status. Any other difference stops the
build and is reported.

**The board** (the supervisor's): tests/board.sh (Linux, normal and
checked), tests/board-baremetal.sh (normal and checked), board-native.sh
with the new run tests (gtraits_basic, gtraits_ops, gtraits_iter,
fixed_basic; counts derived, never hard-coded), built from a clean tree. The
cost: the new programs add to the kits' run time about what W's traits_*
added; klc on the board parses ~350 more lines of library per build, a
fixed cost measured in I5 (W's prelude added 3 ms to a PC build; on the
board the hello build is ~13 s, mostly LLVM).

### 28.14 Invariants for a reviewer to attack

1. **Main unchanged.** A program that compiles on main is accepted by I with
   the same behaviour, byte-identical IR (with and without `-g`;
   tests/ir.sums) and the same errors and warnings. The observable
   differences, each chosen, are only: (a) tool output (klc doc's prelude
   page and library list, completion offering the new names and
   libraries, hover on the new names, the "klc's built-in libraries are:"
   note listing `ops`, `iter`, `num`, `fixed`); (b) for programs main
   refuses: programs now accepted (generic traits, operators on user types,
   `?` converting, `for` over iterators, `step_by` on a range outside a
   `for`, `where`), errors whose text changes where main's said a feature
   "isn't in Kl" (the refusals of generic traits, associated items and
   `where` go), help lines added to main's operator and `for` errors for the
   program's own types, U's missing-bound error replacing "can't be
   applied" for an operator on a type parameter, "did you mean" lists that
   may name the new prelude traits or libraries, and the unknown-type
   message for `T.Item` with a type parameter `T`; and programs main
   refuses only through W's over-wide trait edges in the expansive-cycle
   test (the review's p6b.kl, §28.3.8), now accepted, or, if one is
   infinite after all, stopped by U's backstop with its message instead of
   D11's; and (§28.19, the core review's NIT 1) the help for a method two
   traits give writing a `self: Self` method's receiver by value, as it
   compiles (main's wrote `&a`). Each tests/fail difference is listed by
   program in the status.
2. **Built-in operands never reach a trait.** An operator, `as`, `?` with
   one error type, and `for` over a built-in sequence or range form take
   main's code, first and unchanged; the trait paths start only where main
   reports an error.
3. **One answer per (type, trait, arguments).** A built-in implementation
   holds exactly where the operation it stands for is accepted (the
   predicates are shared with `binary`, `unary` and `as`); a user one by the
   impl table; there is no second table.
4. **Coherence.** At most one implementation (written, built-in or by rule)
   applies to each (trait, type, arguments); overlap is decided by
   unification with an occurs check over the whole program; every written
   `impl` is in a module rule (a), (b) or (c) allows, and, modules being
   acyclic, at most one module is allowed any one `impl`.
5. **Projections.** At a concrete type every projection normalizes to one
   type, by one function (`project`) in the checker and in mono.rs; in a
   generic body a projection of a parameter is one projection parameter
   per (parameter, trait instance, name), replaced by a binding where there
   is one; normalization ends or is an error at the declaration.
6. **Resolved before lowering.** No trait call, projection parameter or
   associated constant reaches lower.rs; each trait call of an instance
   resolves to exactly one function or operation.
7. **Built-in implementations lower as written by hand.** An instance's
   operator, conversion or range `next` at a built-in type is the node
   main makes for the same code written for that type (the recheck
   compares them), except the two listed divergences, each keeping the
   template's meaning: an `op=` on a type parameter evaluates its place
   first (§28.5.2), and a `for` over a parameter that is a range at the
   instance calls `next` (§28.7.5).
8. **Views.** Every trait call's view sources are its declaration's (W);
   `index`'s result is a loan of the base alone; `index_mut` is called
   exactly where the place is written, and no write goes through an
   `index` result; a parameter reaches its own projections only through
   its bounds' view-returning methods.
9. **Iteration.** In `for x in it`, the iterator is in one hidden local,
   dropped once on every exit; each item is moved out of `next` once and
   dropped or moved once; a range yields as main's `for` over it does,
   `MAX` ends included, and after its last item stays empty.
10. **Calls keep their meaning.** No call a main program makes resolves
    differently or becomes ambiguous: inherent methods and fields first,
    the program's traits before a built-in implementation of I's traits,
    and the new names (traits, libraries) hidden by a program's own.
11. **`?`**: unchanged where the error types are equal; one `From` call
    otherwise.
12. **Monomorphization ends** for every program the expansive-cycle test
    accepts, through instance memoization, U's backstop and (§28.19) a
    budget of instances: 1000 per generic function, 20,000 in all.
13. **Names.** Generic trait instances' symbols and debug names are unique,
    made from fields; W's names are unchanged.
14. **Templates only** in the language server and klc doc.
15. **The libraries can't clash**: `$ops`, `$iter`, `$num` are reached by
    identity; a program's own module, item, local or device of those names
    is its own, and so is an item named like one of the five new prelude
    traits; operators, conversions, `?` and `for` work the same either way.
16. **No action at a distance through operators** (§28.17 M1). Adding a
    module (`use fixed;`) never changes the type of an expression whose
    operands are of number or `bool` types: such an expression gets main's
    hint and main's path whatever rule-(c) `impl`s exist.
17. **Handlers decide I's traits per instance** (§28.17 M2): a handler is
    refused for a call of one of I's traits only if an instance it reaches
    uses the heap or waits; W's and the program's traits keep WD16.
18. **Iterators move** (§28.17 M3): no type with an `impl Iterator` is
    `Copy`; ranges are, and keep main's loop.
19. **The expansive-cycle test refuses only cycles that grow** (§28.17
    B1, as built §28.19): a provided body's `Self` gets an edge only from
    calls of its own method that may reach it; an "every `impl`" edge is
    taken only into the `impl` of the head its parameter is known to have
    and weighs -1, a growing edge its depth, and a cycle is refused when
    its weight is positive. Without "every `impl`" edges this is main's
    test.

### 28.15 What the design leaves for later

- **Iterators over borrowed data** (`xs.iter()` yielding views, an iterator
  over a user collection by view): needs structs that hold views, either
  lifetimes or second-class "view structs" (as tuples holding views are
  today), a change to milestone D's rules; then `IntoIterator` for views of
  collections.
- `IntoIterator` (with `Iterator`s implementing it by rule), `FromIterator`
  and `collect` (with a growable `Vec`), `DoubleEndedIterator` and `rev()`
  as an adapter, `ExactSizeIterator`; a projection in a struct's field
  (`Peekable` is written with an item parameter instead, §28.7.1).
- **Operators with view operands** (Rust's `impl Add for &BigInt`): needs
  views as heads or trait arguments; operators on owning types consume
  both operands (§28.9).
- **Naming a klc library a program's module hides** (the review's `use
  klc.ops;`): a program with its own `ops.kl` can't implement operators
  (§28.3.9, as X6 left `atomic`'s orderings).
- Per-instance handler checks for W's and the program's own traits (I
  does it for I's traits only, §28.9).
- Closures, and with them `map`, `filter`, `fold` (Graham's §2 decision: no
  captures).
- `PartialEq<Rhs>`/`PartialOrd<Rhs>` with a default (mixed comparisons).
- User slicing through `Index` (`SliceIndex`), `Index` with view keys.
- `Infallible` for lossless `TryFrom`s; `From<str> for String` (a view as a
  type argument).
- User blanket `impl`s, specialization, negative reasoning.
- Associated type defaults, generic associated types, associated type
  bounds in bounds (`Iterator<Item: Ord>`), `where` on traits and structs,
  bounds on struct parameters (U's D4).
- `dyn Trait` (W's §25.9), `Default`, `Hash`, `sort`.
- A trait's associated constant at a concrete type as a constant: an array
  length, a top-level variable's value (Rust allows `[T; <P as K>::A]`);
  the error says so and points to an inherent constant (§28.19, the core
  review's NIT 5).
- lib/fixed.kl's other formats (Q8.8, Q32.32), saturating and checked
  arithmetic, parsing a `Fixed` from text.

### 28.16 Decisions (decided by Claude, for Graham to review)

- **ID1. Rust's spelling, with Kl's `.` for `::`**: `trait From<T>`, `impl
  From<i16> for Fixed`, `Add<Rhs = Self>`, `Iterator<Item = u8>`, `Self.Item`,
  `T.Item`, `<T as Trait>.Item` and `<T as Trait>.f(...)`, `From.<u16>.from(x)`.
  The brief's rule. The qualified form is Rust's because W's `Trait.f(&x)`
  can't name `Self` without a receiver or an expected type, nor a
  projection through one of two bounds; an expression or type starting
  with `<` is a syntax error on main, so it takes nothing from any program.
- **ID2. Associated constants are written `let NAME: T [= v];`**, Kl's
  constant (a top-level `let`), not Rust's `const`, which gets a fix. The
  brief: Kl's conventions win where they already differ from Rust; in Kl
  `const` only qualifies views (`*const T`).
- **ID3. Inherent associated constants too** (`impl Fixed { pub let ONE:
  Fixed = ...; }`, used as `Fixed.ONE`). Not asked for, but the lookup is
  the trait constants' own, Kl's built-in types already have them
  (`i32.MAX`, `f64.PI`), and lib/fixed.kl reads as the `fixed` crate does
  (`I16F16::ONE`). Without them `Fixed`'s constants would be module
  constants (`fixed.ONE`), unlike the built-in numbers'.
- **ID4. Associated types: no defaults, no parameters (GATs); bounds
  allowed; values storable.** Rust's stable rules (defaults are unstable);
  storable because an associated type is used as a type argument is
  (`Option<Self.Item>`), and U's reasons for type arguments (§23.4) apply.
- **ID5. A projection on a parameter is a projection parameter**, a type
  parameter of the item, one per (parameter, trait instance, name),
  substituted at monomorphization. Every rule U and W wrote for
  parameters (ownership, predicates, `reaches`, drops, the recheck) then
  covers projections without a second set of rules; the alternative, a
  `Type::Projection` node normalized lazily everywhere, would have to be
  taught to each of those places.
- **ID6. `where` on functions (trait methods included) and `impl`s, on any
  type holding a parameter of the item (revised in I0b, m10); an `impl`
  method's `where` is its trait's.** Projections need it (`I.Item: Ord`
  can't be written in `<...>`), and so does a parameter on the right of an
  operator (`where i32: ops.Mul<T>`, Rust's routine form, for which Kl has
  no other spelling); traits and structs don't (supertraits, associated
  type bounds, U's D4); W's exact-signature rule (WD13) extended, relaxable
  later. A predicate without the item's parameters is refused: it would be
  true or false everywhere.
- **ID7. A trait's type parameters take no bounds**, as a struct's (U's
  D4): the bound goes where it is used. Rust allows them; implied bounds
  would have to be checked at every naming of the trait, and none of I's
  library traits needs one.
- **ID8. An `impl`'s parameters are still exactly `Self`'s (U's D13)**: no
  parameter appearing only in the trait's arguments (`impl<T, U> From<U>
  for W<T>` is refused). It keeps overlap a unification over one set of
  variables and every `impl` reachable from its head; nothing in I's
  libraries needs more.
- **ID9. No projection in a struct's or enum's fields or a top-level
  variable's type.** Those are resolved before any `impl` exists (names.rs
  orders declarations so), and struct parameters have no bounds to project
  through. An adapter that buffers an item takes the item type as a
  parameter of its own, tied by a `where` binding (`Peekable<I, T>`,
  §28.7.1; revised in I0b, m13).
- **ID10. Overlap by unification (with an occurs check), bounds ignored**:
  Rust's rule without negative reasoning, whole-program as W's table is.
- **ID11. Selecting an `impl`: by the arguments, then the bindings of the
  callee's bounds (m9), then the expected type, then the one candidate that
  fits (Rust's); an integer literal among candidates takes the one integer
  candidate type, else `i32` when it is a candidate (Rust's fallback, m2),
  else an error with the qualified fixes; a receiver literal stays `i64`
  (W).** Rust's behaviour, including that a second `impl` can make a call
  that relied on the only candidate ambiguous; Kl has no integer inference
  variables, so the literal rule is decided where the literal is checked.
  (I0 had `i64` as the fallback; the supervisor ruled for Rust's.)
- **ID12. No user blanket `impl`s; `Into`, `TryInto` and `From<T> for T`
  are built-in rules; `impl Into`/`impl TryInto` and `impl From<X> for X`
  refused.** Blankets would need overlap with negative reasoning or
  specialization (W's WD8); the three rules are closed, so their overlap is
  decidable, and with the orphan rule's (c) a `From` can always be written
  where Rust users write an `Into`.
- **ID13. A built-in implementation of one of I's traits is found last in
  method lookup**, after every other trait giving the name. Under the
  governing rule a program's own trait with `next`, `into`, `from`, `sum`,
  ... on a built-in head must keep its call; Rust would report ambiguity.
  W's traits keep W's ambiguity error, so no W message changes. The
  rule-made implementations (reflexive `From`, `Into`, `TryInto`) on any
  type count as built-in, and so do the `into_iter` methods (n4, m12);
  hover names the trait a call resolves to, since adding a trait can switch
  it silently.
- **ID14. Where the traits live**: `From`, `Into`, `TryFrom`, `TryInto`,
  `Iterator` in the prelude (Rust's prelude has them); the operators in
  `ops`, `Sum`/`Product` and the adapters in `iter`, `TryFromIntError` in
  `num` (Rust's `std::ops`, `std::iter`, `std::num`); all three libraries
  loaded with every program under internal identities (they must be, for
  `+` and `for` to find their traits without a `use`), yielding to a
  program's own module of the name (WD24); `fixed` loaded only on `use`.
  None of them is lowered unless used.
- **ID15. `PartialEq` and `PartialOrd` stay without parameters.** W's
  predicates and lowering helpers answer per (type, trait) and decide on
  one type (W's invariants 2 and 8); `PartialEq<Rhs = Self>` can be added
  later without breaking a program.
- **ID16. Built-in operator implementations are exactly what main's
  operators accept, as shared predicates; no built-in `Index`, no `Add`
  for `String`.** The governing rule (nothing main accepts may move to the
  trait path) and W's D20 (built-in implementations are the operations).
  Generic code over sequences takes slices, which can't be type arguments,
  so a built-in `Index` would serve nothing.
- **ID17. `+=` needs `AddAssign`; no fallback to `a = a + b`** (Rust's
  rule), with a fix generating the `impl` for a `Copy` type. A fallback
  would make `+=` on a non-`Copy` type move and replace the value silently,
  and Rust programmers expect the error.
- **ID18. User operators evaluate as method calls**: left operand (or the
  place) first. Rust's order for overloaded operators; main's built-in
  `+=` keeps evaluating its value first.
- **ID19. `IndexMut` only where the place is written; `let p = &g[i]` is a
  `*const` view.** rustc's mutable-place rule; asking for a writable loan
  at every `&g[i]` of a `var` would make two views of one grid conflict.
  It differs from `&xs[i]` of a `var` array, which is a `*T`; the guide
  says so.
- **ID20. `?` converts the error with `From` where the types differ**
  (Rust's), and builds main's `match` unchanged where they are the same.
  Only programs main refuses change.
- **ID21. Built-in `From`: Rust's lossless list, lowered as `as`;
  `TryFrom` between every two integer types with `num.TryFromIntError`,
  lossless pairs and the same type included (the same type added in I0b,
  m1).** Rust's list; Rust's `Infallible` for the
  lossless pairs would need an empty enum type and a blanket; a
  conversion that never fails with a real error type serves generic code
  (`T: TryFrom<u8>`) the same.
- **ID22. `Iterator`'s closure-free adapters (`enumerate`, `zip`, `chain`,
  `take`, `skip`, `step_by`, and from I0b `peekable`) and consumers
  (`count`, `last`, `nth`, `sum`, `product`, `max`, `min`), with Rust's
  `Sum`/`Product` traits, built in for klc's number types (ID47); counts and
  indexes `i64`; negative counts take or skip nothing, `step_by(k <= 0)`
  panics.** What can be written without closures or view structs; `i64`
  is Kl's index type; Rust's `usize` can't be negative, so Kl picks the
  answer that needs no check (`take(-1)` is empty).
- **ID23. `for` over any `Iterator` (moved in, as Rust's), over a writable
  view of one (advanced in place) and over a `box` of one (moved, n5); no
  `IntoIterator`; built-in sequences aren't iterators, the owning ones give
  one with `into_iter()` (ID39).** `IntoIterator` would serve collections by
  view, which I can't have (§28.7.3); for consuming ones an inherent
  method says the same; it can be added later without breaking programs.
  The view form is Kl's `by_ref`, which Rust spells `for x in &mut it`.
- **ID24. Ranges are built-in iterators; main's `for` adapters stay;
  `step_by` outside a `for`'s top is `Iterator`'s, `rev()` stays a
  `for`-only adapter; an exhausted `RangeInclusive` is `1..=0`.** Rust's
  ranges are iterators; `DoubleEndedIterator` would be a further trait
  for one method; the `1..=0` state keeps main's two-field layout (and so
  every range program's IR), within Rust's documented "unspecified after
  exhaustion".
- **ID25. Symbols: `Trait<Self,Arg...>.m` for generic traits; W's
  `Trait<Self>.m` unchanged.** `Self` first is the typed tree's order (W's
  B2) and W's form extended, so W programs' symbols don't change; messages
  use Rust's `impl Trait<Arg> for Self`.
- **ID26. Associated constants are worked out per instance and inlined; never
  an array length.** As `size_of(T)` (U's `H::LayoutOf`); a constant's
  `impl` is chosen after array lengths are computed, and Kl has no const
  generics.
- **ID27. Projection cycles and runaway normalization are errors at the
  declaration (a repeat; a depth of 32); growth through projections across
  calls is left to U's backstop.** Rust's approach (its recursion limit);
  the expansive-cycle test reasons about written types and can't see an
  `impl`'s value.
- **ID28. The guide gets a chapter 12, "Operators, conversions and
  iterators"**, the later chapters renumbered 13–22 in the last docs
  commit, as W did (WD21): chapter 11 is already long, and these are what a
  user reaches for, not trait machinery.
- **ID29. `Fixed` is Q16.16 in an `i32`, wrapping like Kl's integers, `*`
  rounding toward minus infinity and `/` toward zero, printed as the
  shortest decimal that reads back; `From<i16>` only (plus `TryFrom<i32>`,
  `TryFrom<i64>`, `From<Fixed> for f64`).** The `fixed` crate's `I16F16`
  and its printing; wrapping because Kl's integers wrap (chapter 2); the
  cheapest roundings on KlaussCPU (a shift, a division); one `From` so
  that `Fixed.from(3)` has one candidate for its literal.
- **ID30. The measurement prints only booleans in the committed test**
  (tests/hw/fixed_cycles.kl, as atomic_ticks does); the counts go in the
  status from a printing copy. A test's output must be fixed, and counts
  vary with the optimizer and the emulator.
- **ID31. The orphan rule's (c), Rust's (RFC 2451): some trait argument's
  head is a struct or enum of the module, with no bare type parameter
  before it** (revised in I0b, m7). Needed for `i32 * Fixed` and
  `From<Fixed> for f64`, and so that a `From` can be written wherever Rust
  users write an `Into` (ID12). Kl's modules are acyclic, as Rust's crates
  are, so at most one module is ever allowed an `impl`. I0's "first
  argument only" rested on the false premise that Kl's modules may use each
  other in a cycle.
- **ID32. Build I in two parts, I-a (language, operators, conversions,
  `Fixed`) and I-b (iteration)**, each reviewed, run on the board and
  merged on its own (§28.13).
- **ID33. The missing-items quick fix writes associated types and
  constants without a value**, which klc then reports: no value would be
  right for every trait (a placeholder type could compile and be wrong).
- **ID34. Supertraits may carry arguments and bindings** (`trait Num:
  ops.Add<Output = Self>`): what generic numeric code needs (the example's
  `Real`), and Rust's.
- **ID35. A trait's defaults apply where the trait is named as a bound, in
  an `impl` header or in a qualified form; in a call (`Add.add(a, b)`) its
  arguments are inferred, and `Trait.<A, B>.f` writes all of them** (U's
  all-or-none for `.<...>`). Rust's behaviour.
- **ID36. Operators need no `use ops;`; naming the traits and calling
  their methods by name do** (Rust's, and W's WD12 for methods).
- **ID37. The expansive-cycle test's trait edges made per method, and
  cycles needing an "every `impl`" edge left to U's backstop** (new in I0b,
  B1; the supervisor's ruling; built in I-a's I2). W's edges refuse finite
  composed generic `impl`s (adapters over adapters), which I makes
  everyday. It changes what main refuses: main's p6b.kl, a finite program
  main refuses, is accepted, which the governing rule allows; any
  tests/fail output it changes is listed (W's traits_recursion is
  expected not to change, §28.3.8).
- **ID38. A type with an `impl Iterator` is never `Copy`; ranges stay
  `Copy`** (new in I0b, M3; the supervisor's ruling). Rust's reason for its
  non-`Copy` ranges: a copied iterator silently runs on its own. Kl's ranges
  must stay `Copy` (main's programs use them twice), and their loop is
  main's. No program on main has an `impl` of the prelude's `Iterator`, so
  none changes.
- **ID39. `into_iter()` on `[dyn]T` and `box []T`, consuming, found last
  in method lookup** (new in I0b, m12; the supervisor's ruling, in I-b).
  Without it no built-in sequence reaches an adapter or consumer; an owning
  iterator over an owner is within §28.7.3's rule (it yields values), and
  costs about 25 lines of lib/iter.kl. Last, so that a main program's own
  trait method `into_iter` on `[dyn]T` keeps its meaning (§28.3.9).
- **ID40. Calls of I's traits are followed per instance in handlers; W's
  and the program's own traits keep WD16's worst case** (new in I0b, M2;
  the supervisor's ruling). WD16 would make `enumerate()` or `Fixed`
  arithmetic in a handler fail because of an allocating `impl` anywhere in
  the program; W's B5 already walks instances from handlers for `drop`, so
  the walk is generalized rather than written anew, in I-a for the `ops`
  and conversion traits and in I-b for `Iterator`, `Sum`, `Product`. W's
  traits keep WD16 so that no W message changes; extending the walk to
  them is §28.15's.
- **ID41. A number or `bool` first operand gives the second main's hint,
  always** (new in I0b, M1; the supervisor's ruling). Otherwise `use
  fixed;` (rule (c)'s `impl ops.Mul<Fixed> for i32`) would change how `k *
  if c { 2 } else { 3 }` is typed: no program valid without `use fixed;`
  may need a change once it adds it (invariant 16).
- **ID42. The five new prelude traits are hideable names (W's
  `Formatter`/`drop` kind), not reserved; a program's own `ops.kl`,
  `iter.kl`, `num.kl` hides the library as X6 made `atomic` yield** (new in
  I0b, m4; the supervisor's ruling). Main accepts items so named, so they
  can't be reserved; operations reach the traits by identity, so hiding the
  names changes nothing but naming; with the library hidden, naming its
  traits is an error that says why (XD6's pattern), and messages say "the
  prelude's `Iterator`" where the name is hidden. A way to name a hidden
  library (`use klc.ops;`) is left for later.
- **ID43. A trait constant may have a built-in item's name for a built-in
  head; `i64.MAX` stays the built-in, `T.MAX` and `<i64 as Bounded>.MAX`
  are the trait's; an enum's variant wins over a constant of its name**
  (new in I0b, m6). Refusing as W refuses methods would forbid `Bounded`
  over the integers, the commonest generic-numeric trait; a constant can't
  be "called instead" as a method could, and the qualified form reaches
  the trait's. Variants keep `E.Red`'s meaning on main; an `impl` can't
  write a constant named like a variant (W's WD11 for fields), a default
  one is reached qualified.
- **ID44. An associated constant's value can't call code (no user
  operators); constant cycles are errors (at the `impl`, or at the use for
  an instance); a path may go through associated types to a constant
  (`I.Item.ZERO`)** (new in I0b, m6). A top-level `let` can't call a
  function either; per-instance evaluation of calls would be a constant
  evaluator for user code, which Kl doesn't have.
- **ID45. Bounds with the same trait and arguments merge, their bindings
  joined; two bindings of one associated type are an error** (new in I0b,
  m8). Otherwise `T: Num + ops.Add` would make `T.Output` both bound and
  open.
- **ID46. The base of a user index in an extending `&` is extended, as
  main extends `&make().cells[1]`** (new in I0b, n1): Rust's rule (the
  indexed operand of an extended borrow), and the same answer for user and
  built-in indexing.
- **ID47. `Sum` and `Product` are built-in rules for klc's number types**
  (new in I0b, m14; the supervisor's ruling): 18 written `impl`s would add
  about 160 lines to every build's parse and 18 entries to the impl
  table; the generated loop is what they would contain.
- **ID48. The front-end cost is measured on the board, natively, before
  and after the libraries (a hidden `KLC_NO_I_LIBS=1` for the comparison);
  over 2% of a hello's build, lib/iter.kl is loaded only for programs whose
  tokens can reach it** (new in I0b, m14). The PC's 3 ms (W's measure) says
  little about a 100 MHz in-order core; 2% is about what W's prelude costs
  there. Lazy loading, if needed, is reported as a decision for Graham.
- **ID49. `index_mut` is called for a write to any place rooted at the
  index expression (fields, elements, further indexes, receivers, `&`
  where a `*T` is expected, `for x in &g[i]`); a `match` on `g[i]` binds
  read-only** (new in I0b, m5): rustc's mutable-place rule, walked from the
  written place down to the index.

### 28.17 The design review's answers

An independent Opus review of I0 (a916f0b; ~/.cache/kl-gtraits-review/design-review.md,
probes in its design/ directory, run against main's klc 222e2db and rustc)
found 1 BLOCKER, 3 MAJOR, 14 MINOR and 6 NIT. Each is answered below by
its ID, with where the body changed (I0b); the supervisor's rulings are
marked. Nothing is declined outright; three findings are answered partly,
with what is left in §28.15. New decisions are ID37–ID49 (§28.16), and
ID6, ID9, ID11, ID13, ID21, ID22, ID23 and ID31 are revised.

- **B1 (BLOCKER), the expansive-cycle test refuses composed generic
  iterators: fixed** (the supervisor's ruling: per-method edges for
  provided bodies, cycles that exist only through an "every `impl`" edge
  left to U's backstop, in I-a). §28.3.8: a call adds an edge to a provided
  body's own `Self` node only when the method it calls has a provided body
  the call may reach; the bare-parameter edges to every `impl`'s parameters
  are undecided and can't close a refused cycle. Main's p6b.kl (refused by
  main, finite) is accepted: a deliberate change to a program main refuses,
  which the governing rule allows, listed (ID37, invariants 1 and 19). W's
  tests/fail/traits_recursion keeps both errors (its cycles need no
  undecided edge). Built in I2; tests: gtraits_compose (user trait with a
  provided body composed generically; in I-b, a user adapter over
  `iter.StepBy<I>` and over a user adapter, against Rust's output).
- **M1 (MAJOR), the operand hint breaks integer arithmetic after `use
  fixed;`: fixed** (the supervisor's ruling). §28.5.2 steps 1 and 2: a
  number or `bool` first operand always gives the second main's hint; the
  candidates' `Rhs` is used only when the first operand is a struct, enum,
  union or parameter; built-in implementations count among candidates.
  The trait path starts only when the second operand, so checked, isn't a
  number. Invariant 16 states it; ID41; gtraits_ops compares the same
  expressions with and without `use fixed;`.
- **M2 (MAJOR), WD16's worst case in handlers: fixed for I's traits**
  (the supervisor's ruling: per instance, at least for I's traits, as m10
  does for `drop`). §28.9: `contexts` skips calls of I's traits on
  parameters, and a walk after monomorphization from each handler over the
  instances it reaches (W's B5 `handler_drops`, generalized) reports heap
  use where a reached instance has it. Built in I-a's I3 for the `ops`
  traits (and I4 for the conversions), extended in I-b's I7 to `Iterator`,
  `Sum`, `Product`, so user operators are per instance from I-a on, not
  WD16. W's and the program's own traits keep WD16 (no W message changes;
  §28.15). ID40, invariant 17; gtraits_handlers' new run case.
- **M3 (MAJOR), structural `Copy` makes iterators `Copy`: fixed** (the
  supervisor's ruling). §28.7.1: a struct or enum with an `impl Iterator`
  moves (types.rs `owns`' arm, as W's for `Drop`), owning no memory for it;
  `#[derive(Copy)]` on one is refused; ranges stay `Copy` and keep main's
  loop. The review's `take3` is refused with the by-view help. Checked: no
  program on main can have an `impl` of the prelude's `Iterator`, which
  main doesn't have, so none changes. ID38, invariant 18;
  gtraits_iter_copy.
- **m1, no `TryFrom<T> for T`: fixed.** §28.6 and §28.4's table: built in
  for every integer type, always `Ok`, `num.TryFromIntError` (ID21
  revised); `i64.try_from(5)` then has `i64` among its candidates.
- **m2, the literal rule diverges from rustc: fixed** (the supervisor's
  ruling: Rust's `i32` fallback). §28.3.4: the one integer candidate, else
  `i32` if a candidate, else an error; `f64.from(3)` takes `i32`. Checked
  against the governing rule: the rule applies only among trait candidates,
  which main's code never consults, and M1's fix keeps number operands on
  main's path. Partly: a receiver literal stays `i64` (W's rule, needed to
  look the method up), so `let f: Fixed = 3.into();` stays refused with
  the help `Fixed.from(3)`, and chapter 12 lists it among the differences
  from Rust. ID11 revised.
- **m3, `<<` in a type: fixed.** §28.2: the type parser splits `<<` where it
  expects `<`, as it splits `>>`; the grammar notes it; gtraits_syntax and
  fmt_tests.
- **m4, hiding the new prelude names and the shadowed libraries: fixed**
  (the supervisor's ruling: hideable without changing main's programs; a
  program's own `ops.kl`, `iter.kl`, `num.kl` follows X6). §28.3.9 "Hiding
  the new names": the five traits are `hides_prelude` names, never reserved
  or in `Bound::from_name`; messages say "the prelude's `Iterator`" where
  hidden; with a program's own `ops.kl` the operators keep working (by
  identity) and naming klc's traits is an XD6-style error; the `use ops;`
  fix is offered only where it reaches klc's library. Partly: a way to name
  a hidden library (`use klc.ops;`) is left for later (§28.15), as X6 left
  it for `atomic`. ID42.
- **m5, compound assignment and `IndexMut` contexts: fixed.** (a) §28.5.4:
  `op=` uses §28.5.2's condition, so `impl ops.AddAssign<Mine> for i64` is
  reachable. (b) §28.5.5: the upgrade applies to a write to any place
  rooted at the index, with the review's list; `match g[i]` binds read-only.
  ID49.
- **m6, associated constants: fixed.** §28.2: (a) variants win; an `impl`
  can't write a constant named like a variant, a default one is reached
  qualified, and an inherent constant can't share a variant's name; (b) a
  constant's value can't call code (user operators refused with the
  reason), built-in arithmetic is folded per instance; (c) constant cycles
  are errors, at the `impl` or at an instance's use, bounded by depth 32;
  (d) a path may go through associated types to a constant (`I.Item.ZERO`,
  `<I as Iterator>.Item.ZERO`), and the grammar takes several names; (e) a
  trait constant may have a built-in item's name, `i64.MAX` staying the
  built-in. ID43, ID44.
- **m7, (c)'s rationale is false (Kl's modules are acyclic): fixed.**
  Checked: modules.rs refuses a cycle of `use`s. §28.3.7 now takes Rust's
  rule (any local struct-or-enum argument, no bare type parameter before
  it) with the right reason; ID31 and invariant 4 corrected (at most one
  module is ever allowed an `impl`; W's "both (a) and (b)" case can't occur
  either).
- **m8, repeated bound instances: fixed.** §28.3.1: instances with one trait
  and one argument list merge, bindings joined; conflicting bindings are an
  error; a `where` on a projection a binding made concrete is checked.
  ID45.
- **m9, inference through bindings: fixed.** §28.3.4: after the arguments,
  each binding of a callee's bound with a known owner is unified with the
  owner's normalized projection, repeatedly, before the expected type
  (`sum_all(fib(9))` infers `T = u64`). ID11 revised.
- **m10, `where` on a concrete type over a parameter: fixed** (Rust's
  behaviour). §28.2, §28.3.1, §28.3.2: a predicate on any type holding a
  parameter of the item is an assumption in the body (with its projection
  parameters, `<i32 as ops.Mul<T>>.Output`) and checked at each use; one
  holding none is refused. ID6 revised.
- **m11, operators always consume owning operands: fixed in the text.**
  §28.9 states it with the `clone` idiom and its cost; chapter 12 shows it;
  view operands are in §28.15.
- **m12, no consuming iterator for owning sequences: fixed** (the
  supervisor's ruling: if cheap, in I-b). §28.7.3, §28.7.4: `into_iter()`
  on `[dyn]T` and `box []T` gives lib/iter.kl's `IntoIter<T>`/`BoxIter<T>`
  (about 25 lines), owners included; found last in method lookup so that a
  main program's own `into_iter` keeps working. Not for `String` (Rust has
  none) or arrays. ID39.
- **m13, `Peekable` is possible with an item parameter: fixed.** §28.7.1:
  `peekable()` and `iter.Peekable<I, T>` with `peek`, in I-b, written with
  the extra-parameter idiom the guide teaches; ID9 and ID22 revised; it
  leaves §28.15's list.
- **m14, the cost estimate and built-in `Sum`/`Product`: fixed** (the
  supervisor's ruling: a proper estimate, a board measurement, built-in
  rules if they keep the cost down). §28.8: a line-by-line estimate (about
  570 lines, 2.6 times W's prelude, an estimated 0.2–0.5 s a build on the
  board), measured in I1 and I7 on the PC and natively on the board with
  `KLC_NO_I_LIBS=1` for the comparison, a 2% threshold with lazy loading of
  lib/iter.kl as the fallback; §28.7.1: `Sum`/`Product` built in for the
  number types (about 160 lines and 18 `impl`s fewer). ID47, ID48.
- **n1, lifetime extension through `Index`: fixed.** §28.5.5: the base is
  extended as main extends `&make().cells[1]` and Rust `&vec![1, 2][0]`;
  tested. ID46.
- **n2, a typo in §28.3.3: fixed** (written `<W<W<T>> as Tr>.Out`).
- **n3, rigid parameters in `impl` selection: fixed in the text.** §28.3.1:
  a parameter in a trait argument matches only itself; §28.3.4's rule 2 is
  about inference unknowns.
- **n4, ID13 switches silently: fixed in the tools and the text.** §28.3.9
  and §28.10: hover names the trait a method call resolves to; chapter 12
  states the rule; the rule-made implementations and `into_iter` count as
  built-in for the ordering. ID13 revised.
- **n5, `for x in b` with `b: box Fib`: fixed.** §28.7.2: the box is moved
  into the loop and `next` called on what it holds (Rust's `Box<I>`). ID23
  revised.
- **n6, `x.max()` on a type both `Ord` and `Iterator`: fixed in the
  tools.** §28.10: W's ambiguity error offers both qualified fixes.

The review's checked claims (every new form an error on main, statements
ending after block-like expressions, main programs with their own `next`,
`into` and so on for built-in heads, `for` over a view of a range refused on
main, `?`'s hint, §28.1's outputs, the view soundness of `Index`) need no
change; its note on view targets is now in §28.9.

### 28.18 Status

Designed (I0, a916f0b), reviewed (1 BLOCKER, 3 MAJOR, 14 MINOR, 6 NIT) and
revised (I0b; §28.17), on branch `gtraits` (from main 222e2db). **I-a
built** (steps I1–I6, 2026-11-30): I1 be1b3e5 (declarations, syntax, fmt,
lib/ops.kl, lib/num.kl, the prelude's conversions), I2+I3 7bab7e8
(checking, monomorphization, the expansive-cycle fix B1, operators, the
handlers' per-instance walk M2), I4 c775e4c (conversions, `?` with
`From`), I5 7170ab4 (lib/fixed.kl, examples/fixed_vs_f64.kl, the
measurement), I6 (the tools and docs below). I-b (iteration, I7–I8) is
not built: `Iterator` isn't in the prelude, and lib/iter.kl doesn't exist.

**Tests.** `cargo test` (release) 6318 passed, 0 failed, and 134 unit
tests; editors/vscode-test 62 + 13 + 53 (extension 0.9.0). New: run/
gtraits_basic, gtraits_compose, gtraits_modules, gtraits_ops,
gtraits_every, gtraits_convert, gtraits_convert_pairs (its Rust twin's
output), gtraits_shadow, gtraits_many, fixed_basic; hw/fixed_cycles,
gtraits_irq; examples/fixed_vs_f64; fail/gtraits_syntax, gtraits_decl,
gtraits_calls, gtraits_views, gtraits_recursion, gtraits_ops_fail,
gtraits_ops_loans, gtraits_handlers, gtraits_convert_fail; lsp gtraits;
debug gtraits; doc gtraits_pages; fmt generic_traits; generics_tests
gtraits_names_symbols (the design's run test gtraits_names, as a unit
test of the symbols). tests/ir.sums: every hash recorded before I
unchanged, the new programs added.

**The governing-rule check** (main 0060a90's klc against I-a's, over
main's programs: tests/run, tests/hw, examples, tests/fail, tests/debug,
tests/klctest and the guide's 237 extracted programs, on each program's
targets, at -O0 without and with `-g` and `--checked`): 949 programs,
5,763 builds, 5,688 identical; 0 refused by I that main accepts; 0 IR
differences (with and without `-g`); diagnostics differ for 16 programs
main refuses (75 builds), each of invariant 1's kinds:
fail/generics_syntax (`where` on a function accepted; on a struct, "a
struct has no `where` clause"), fail/traits_syntax (generic traits,
`type Item;` and `where` accepted; `const` gets the `let` fix; `impl From`
missing `from`), fail/methods_syntax (`let` in an inherent `impl`: an
inherent constant's syntax), fail/option_try (`?` from a `u8` error into
an `i64` one accepted), fail/hw_syntax_errors, fail/modules_unknown,
fail/traits_review_d_missing_module and 8 of the guide's chapter-12
programs (the library list gains `fixed`, `ops`, `num`), and the guide's
09-option-and-result program 152 (`?`'s help gains "or implement
`From<E> for F`"). Main's p6b.kl (refused there by the expansive-cycle
test) is accepted (ID37). The outputs: the IR being the same, so are they.

**Measurements** (the PC). The libraries' parse cost (I1, W's method,
`klc build hello.kl --emit-ll`, best of 20): debug klc 9.82 ms with
lib/ops.kl and lib/num.kl (151 lines) against 8.63 ms without
(`KLC_NO_I_LIBS=1`), release 6.06 against 5.43 ms. The board's native
measure is in board-native.sh's check.sh (a `note` line), for the
supervisor to run. gtraits_many (30 types with `ops.Add`, `ops.Mul`, a
`From<i16>`, a generic function at each) against the same by hand: IR
144,651 against 140,105 bytes; `.text` the same at -O0 and -O2 on x86-64
(44,242 / 45,586) and klausscpu-linux (79,132 / 64,412); `klc build`
0.09 s / 0.49 s and 95 / 103 MB both. `Fixed` against `f64` (klausscc,
tests/hw/fixed_cycles.kl's printing copy): the 48×16 picture takes
10,586,380 cycles in f64 and 5,175,142 in Fixed at -O0 (2.0×), 9,751,356
and 513,918 at -O2 (19×); `.text` at -O0 of `render<f64>` 852 bytes and
`render<fixed.Fixed>` 1,092 (both inlined at -O2). The two pictures differ
in 2 of 768 cells (the design expected 0; the example's output records
2).

**The core review's fixes** (2026-11-30, §28.19; Ia-f1 a9845b0 to Ia-f8):
the core review of I-a as built (1 BLOCKER, 0 MAJOR, 4 MINOR, 5 NIT) is
fixed, all but NIT 2 (the tools review's agent's): the expansive-cycle test
weighs B1's undecided edges and an instance budget backs it (BLOCKER 1),
nested user indexes are written through `index_mut` (MINOR 1), `index_mut`'s
view is in use from its call in `c[i] op= v` (MINOR 2), `x.into()` under
`where U: From<T>` (MINOR 3), associated constants that would divide by
zero are refused at compile time (MINOR 4), and the NITs' messages and
`Fixed`'s tie rule. `cargo test` release 6371 passed, 0 failed, and 134
unit tests; debug 6371 and 134 likewise; editors/vscode-test 62 + 13 + 53. The
governing-rule check rerun (the same 949 programs, 5,763 builds, at -O0
without and with `-g` and `--checked`): 5,694 identical; 0 refused by I
that main accepts; 0 IR differences; diagnostics differ for 15 programs
main refuses (69 builds), the list above but for the guide's
09-option-and-result program 152, which now matches main (IB11's help
isn't given for a `str` error). tests/ir.sums: 10 hashes of the programs
using lib/fixed.kl change (NIT 4, listed in §28.19), the rest unchanged.
Decided by Claude, for Graham to review: IF1–IF8 (§28.19).

**Decided in the build** (decided by Claude, for Graham to review):

- **IB1.** An associated constant's value is checked once (a constant
  expression: no call, so no user operator) and inlined per instance as
  its substituted expression, not folded by klc (LLVM folds it); its type
  may not own memory (it is copied wherever used). (§28.19, MINOR 4: a
  division by zero or an index out of bounds in it is refused at the
  declaration, or for each type it is used at.)
- **IB2.** An inherent constant is a top-level constant keyed `Type::NAME`
  (lowered as `@"kl.g.Type::NAME"`), reached as `Type.NAME`; refused on a
  generic type ("one value for every instance").
- **IB3.** `klc fmt` keeps the author's line breaks (gofmt's rule): it lays
  a `where` clause written on lines of its own out as rustfmt does (`where`
  at the item's level, predicates one in, the body's `{` on its own line)
  but doesn't break a one-line `where` (§28.2 says "always on its own
  lines").
- **IB4.** An operator on a type parameter without the bound keeps main's
  text ("operator `+` can't be applied to T") with a help and fix adding
  `ops.Add<Output = T>`, rather than U's missing-bound text; on a program's
  struct or enum main's text gains "implement `ops.Add` for `P`".
- **IB5.** klc's libraries' `impl`s (num's `impl Display for
  TryFromIntError`) aren't "the program's `impl`s" for W's WD15 rule and
  edges: otherwise every program would have an `impl Display`, and
  traits_wd15 (a main program) would be refused.
- **IB6.** Debug names show the trait's module: `ops.Add<V2<i64>,V2<i64>>.add`
  (symbol `"kl::Add<V2<i64>,V2<i64>>.add"`); `b` takes the debug name.
- **IB7.** B1 is built with W's one `Self` node per trait: a call adds the
  edge to it only when the method has a provided body the call may reach;
  the edges from a bare parameter to every `impl`'s parameters are
  undecided (§28.3.8). traits_recursion keeps both errors, p6b.kl passes.
- **IB8.** The handlers' walk (M2) runs after monomorphization over the
  functions a handler reaches and reports heap use (but `drop`, W's
  `handler_drops`) or a wait; `contexts` passed everything else first, so
  what it finds comes through I's trait calls on parameters.
- **IB9.** `Fixed.abs(MIN)` wraps to MIN; `from_f64` rounds half away from
  zero (f64's `round`); the decimal is the shortest that reads back, at
  most 5 digits (a tie of two five-digit decimals to the even digit, as
  Rust rounds: §28.19, NIT 4).
- **IB10.** Two bounds with associated types of one name (`T: ops.Add +
  ops.Mul`) give the projection parameters their qualified names
  (`<T as ops.Mul>.Output`); `T.Output` is then an error with both fixes.
- **IB11.** `?`'s added help names `From<E> for F` only where `F` isn't a
  view.
- **IB12.** In `op=` at a built-in type in an instance, the place's address
  and the value go into hidden locals only when either may have effects;
  else the compound assignment is written directly (same behaviour).

**Not done, or done in part** (for the review):

- The language server: hover and go to definition on user operators and
  on calls of generic traits' functions (the `impl` of the arguments), and
  the outline's `impl Conv<i16> for V`, are built and tested; hover on
  projections and associated items, completion of associated types and
  constants, rename of associated items, signature help with the trait's
  arguments substituted, and §28.10's new quick fixes (missing associated
  items in the "implement missing items" fix, a projection's bound as a
  `where` predicate, `impl Into` to `impl From` (an edit is offered),
  `const` to `let` (offered)) are not.
- klc doc shows a trait's parameters with defaults and its associated
  types and constants (tested); the prelude's conversions table on the
  built-ins page is prose, and a type's "Trait implementations" don't yet
  list rule (c)'s `impl`s written for other types (`i32 * Fixed` under
  `Fixed`).
- §28.3.9's error for naming klc's `ops` traits in a program with its own
  ops.kl (XD6's pattern) isn't built: there `ops.Add` names the program's
  module's item (an unknown one is reported as such); operators still work
  by identity (gtraits_shadow).
- The literal rule applies to calls of a generic trait's functions and to
  operands, not through a generic function's bounds (`make.<i16, Fx>(4)`
  needs its arguments: `make(4)` takes `i64`).
- The unit tests §28.12 lists for the unifier/overlap and for the operator
  predicates against `binary` for every built-in pair are covered by the
  run/fail tests (gtraits_decl's overlap cases, gtraits_convert_pairs'
  every pair against Rust) rather than written as unit tests.

### 28.19 The review's fixes: core

The core review of I-a as built (soundness, checker, codegen;
~/.cache/kl-gtraits-review/built/core.md, at c744878: 1 BLOCKER, 0 MAJOR,
4 MINOR, 5 NIT), fixed in Ia-f1 to Ia-f8 on branch `gtraits`. NIT 2 (`?`'s
messages, check/option.rs) is the tools review's agent's, on
`gtraits-tools`. Each finding has a regression test made from its
reproducer.

**BLOCKER 1** (Ia-f1 a9845b0): the review's rec7.kl, polymorphic recursion
through a call on a bare type parameter (`f<X: T>` calls `x.go(n)`, and
`W`'s and `V`'s `go` call `f` with `W<Self>` and `V<Self>`), went past the
expansive-cycle test, which ignored B1's undecided edges, to U's depth
backstop, which would stop it only after about 2^32 instances: klc grew to
25 GB. Main refuses it at once. Two fixes:

- *The test weighs undecided edges instead of ignoring them.* An edge from
  a call on `U` to an `impl`'s parameter `q` is taken only when `U` is
  that `impl`'s type, and then `q` is an argument of `U`'s head (D13: an
  `impl`'s parameters are its type's arguments, in order), one level
  smaller. So the test runs on (parameter, head it is known to have)
  states: a growing edge gives its target the argument's head, a
  pass-through edge keeps it, an "every `impl`" edge forgets it; an
  undecided edge is taken only into the `impl` of the known head (or any
  when unknown). Edges are weighed by depth (a level per type made of
  others: an instance's arguments, an array's element, a view's target, a
  function type's parts): a growing edge by how deep its parameter sits in
  the argument, an undecided one -1, the rest 0. A strongly connected
  component holding a cycle of positive weight (Bellman-Ford) has every
  growing edge in it reported, with main's error. This is sound: with no
  positive cycle every parameter's depth is bounded, so there are finitely
  many instances (growth through associated types aside, which the
  backstop catches). Without undecided edges a cycle with a growing edge
  has a positive weight, so main's programs get main's test; an "every
  `impl`" edge from an operation (`==`, `clone`, ...) keeps W's weight 0.
  rec7 gets main's four errors at once; the design review's p6b.kl stays
  accepted, and so do adapters that call a provided method on the adapter
  they hold, one and two levels deep (`self.inner.twice()` on a `Wrap<I>`
  or a `Wrap<Wrap<I>>`: the false cycle goes in with weight +1 or +2 and
  out through as many undecided edges, or needs `Outer`'s `impl` for a
  `Wrap`), which main refused.
- *A budget of instances* (mono.rs): 1000 instances of one generic
  function and 20,000 in all, reported once, at the call, with the chain,
  for growth the test can't see (an associated type fed back into a call,
  as gtraits_recursion; branching, gtraits_budget stops in 0.09 s). The
  largest real programs make 30 instances of one function and 60 in all
  (generics_many, traits_many, gtraits_many, the guide's programs).
- tests/suite.rs runs each tests/fail program within 30 s.

**MINOR 1** (Ia-f2 5d093ab): `g[i][j] = v` turned only the outer `Index`
call into `index_mut`. `writable_place` now makes a receiver that is itself
reached through a user index writable first, recursively (rustc's mutable
place context), and a refusal there isn't reported a second time. The
read-only message reads "cannot write through `[]` into what `p`, a
read-only pointer (*const Grid), points to".

**MINOR 2** (Ia-f3 82b315b): in `vn[0] += peek(&vn)` the receiver
`&*vn.index_mut(0)` was a two-phase (reserved) argument, and the reservation
covered the loan `index_mut` returned. A borrow of what an `index_mut` call
returns is no longer reserved, so the value can't read `vn` (Rust refuses
`v[0] += v[1]` on a `Vec` of a type with `AddAssign`); a plain place and a
built-in element keep the reservation. *Found while fixing it:* main itself
accepts `add_to(&*get_mut(&vn, 0), peek(&vn))`, a reserved reborrow of a
call's writable result (the same hole, written by hand); left as it is, as
invariant 1 requires (§2 of OPEN_ITEMS, for Graham).

**MINOR 3** (Ia-f4 ae54596): a type parameter's method candidates gain
`Into` (`TryInto`) where some type has the bound `From<T>` (`TryFrom<T>`),
after its own bounds' traits, so `x.into()` works under `where U:
From<T>`; `<T as TryInto<U>>.Error` of a parameter projects by the rule to
`U`'s `TryFrom<T>.Error`. A missing conversion bound is reported as `T:
Into<U>` (the type wanted), and the missing-bound help and "declared here,
with the bounds" show generic bounds with their arguments (`U: From<T>`).

**MINOR 4** (Ia-f5 1028062): `fold_const` works over a `ConstEnv` (the
checker's globals or mono's program), and `const_panic` finds a division by
zero or an index out of bounds with constant operands. An associated
constant's value is checked at its declaration and, when it depends on the
type, for each type it is used at (the error at the use, with the value's
place and the constants it went through). The value is still inlined
unfolded (IB1): the IR doesn't change. With it, NIT 3's constant cycle:
the chain stops at its first repeat.

**NITs** (Ia-f6 169e237, Ia-f7 7e8a985): NIT 1, the ambiguity's help writes
a `self: Self` method's receiver by value; NIT 3, "an `i32` has no
`ops.Mul<W>`", "`<S as ops.Add>.Output` is `i64`", an inherent constant
shown as `D.B`, no second error at a write after a refused `impl
ops.IndexMut`; NIT 4, `Fixed`'s tie to the even digit; NIT 5, the "must be
a constant" error says a trait's associated constant isn't one there.

**Decided by Claude, for Graham to review:**

- **IF1. The expansive-cycle test weighs edges by depth and follows known
  heads** (above; as revised, skeletons rather than heads, IF9), rather than the review's alternatives (keeping W's
  edges for a method every `impl` writes, or refusing a cycle with a
  growing edge reachable from a concrete `impl`): it is sound, it is
  main's test where there are no undecided edges, and it accepts the
  adapter cycles B1 was for.
- **IF2. The budget: 1000 instances per generic function, 20,000 in all**,
  33 and 333 times the largest real programs; reported once (later calls
  just stop). The depth backstop (32 levels, 1024 characters) stays.
  *(Replaced by IF10: it refused acyclic programs main compiles.)*
- **IF3. MINOR 2 refused, as Rust does**, rather than evaluating the value
  before `index_mut` (that would change §28.5.2's order, the place first,
  which Rust has for an overloaded `op=`). Main's hand-written hole is
  left (invariant 1).
- **IF4. `Into` by rule for a bare parameter only where a `From<T>` bound
  exists** (Rust finds `into` on every type through its blanket `impl`):
  an unbounded parameter's `x.into()` keeps U's missing-bound error, now
  `T: Into<U>`.
- **IF5. A constant that would panic is refused at compile time, not
  folded**: IB1's inlining stays, so no IR changes; the check runs where the
  value can be worked out (the declaration, else each type it is used at).
- **IF6. `Fixed` prints a tie to the even digit**, as Rust rounds a tie
  (`format!("{:.5}", 0.015625)` is `0.01562`; `fmt.fixed` already does);
  the `fixed` crate couldn't be checked offline. All 131,072 values from 0
  to 1 and -3 to -4 print as the first of Rust's `{:.1}`..`{:.5}` of the
  exact value that reads back.
- **IF7. A trait's associated constant isn't a constant for an array
  length or a top-level variable's value, even at a concrete type**
  (documented, §28.15 and the guide, not built): lengths are worked out as
  types are resolved, before the `impl`s' values are checked. The error
  says so and points to an inherent constant.
- **IF8. NIT 1's corrected help is a new kind in invariant 1's list** (a
  main program with two traits giving one `self: Self` method gets the
  help that compiles); no tests/fail program of main's has one.

**Tests.** New: fail/gtraits_recursion_branch, gtraits_budget,
gtraits_index_nested, gtraits_index_assign_loans, gtraits_into_help,
gtraits_const_panic, gtraits_const_panic_inst, gtraits_nits,
gtraits_inherent_const_move; run/gtraits_compose_provided,
gtraits_index_nested, gtraits_into_rule, fixed_print_ties (each with its
Rust twin's output). fail/gtraits_calls' expected binding message
changed (NIT 3).

**tests/ir.sums:** every hash recorded before unchanged but the programs
using lib/fixed.kl (Ia-f7, NIT 4: Display's code, and elsewhere only the
numbering of constants): fixed_basic, hw/fixed_cycles and
examples/fixed_vs_f64 on all three targets, hw/gtraits_irq on bare metal
(10 hashes). `render`'s code in fixed_cycles is the same, so §28.18's cycle
counts stand. The new run programs are added.

**tests/fail against main** (main 3441d65's klc against this branch's,
every tests/fail program): the same 7 of main's programs differ as before,
each of invariant 1's kinds (generics_syntax, hw_syntax_errors,
methods_syntax, modules_unknown, option_try,
traits_review_d_missing_module, traits_syntax); traits_recursion is
identical to main; against I-a as reviewed, only the new tests differ.

**The verification's findings** (2026-11-30, ~/.cache/kl-gtraits-review/
built/core-verify.md, at 8d7c58e: 0 BLOCKER, 2 MAJOR, 4 MINOR, 2 NIT; all
fixed in Ia-f9 to Ia-f14). This part supersedes what the parts above, and
§28.3.8's note, invariants 12 and 19 and the guide said of the budget's
numbers and of heads: where they differ, this is as built.

- **MAJOR 1** (Ia-f9 c48cf07): IF1 kept only a parameter's head, and lost
  it after the first "every `impl`" step; an adapter holding a
  composition three or more deep and forwarding a provided method
  (`Pipe<I>` with `Add1<Add1<Add1<I>>>`, I-b's shape) looked like it grew
  and was refused. The states are now (parameter, *skeleton*): the heads
  known of the parameter's type, as a tree cut at depth D (the deepest
  argument the edges write, plus one), `Any` below and where unknown. A
  growing edge gives its target the argument's skeleton with the source's
  in the source parameter's places (other parameters `Any`), cut at D; a
  pass-through keeps the skeleton; an "every `impl`" edge from `U` with
  skeleton `H<S1..Sn>` gives the `impl` of `H` its i-th parameter `Si`
  and isn't taken (if undecided) into another head's `impl`; from `Any`
  it goes anywhere, with `Any`. Weights and the rule (a strongly connected
  component of states with a positive cycle has its growing edges
  reported) are IF1's. If the states would pass 200,000, the test runs
  with D = 1 (the head alone): coarser, still sound.
  *Soundness.* Invariant: a state (p, S) is reached only where p's type in
  some instance matches S (S's nodes are its heads; `Any` matches
  anything). Each kind of edge keeps it: a growing edge's target is the
  argument with p's type in it; an "every `impl`" edge is a real step only
  when `U`'s type is the `impl`'s, `H<q1..qn>` (D13), so q_i's type is its
  i-th argument; cutting replaces nodes by `Any`. So every real chain of
  instances is a walk in the state graph, and each step changes the
  depth of the parameter's type by at most the edge's weight (a growing
  edge by at most its parameter's depth in the argument, an undecided one
  by exactly -1, since `q_i` is an argument of `U`'s head). With no
  positive cycle the longest path in the finite graph is bounded, so are
  the depths, so there are finitely many instances. Growth that no edge
  shows (an associated type fed back into a call) is the budget's.
  *Main.* Without undecided edges a skeleton never prunes an edge and
  every cycle with a growing edge weighs more than 0: main's test on a
  subset of main's edges, so no program main accepts is refused.
  rec7 and the other true recursions (rec1–rec8, the verification's mt1,
  mt3, from_g2) keep main's errors at once; adapters 3, 4, 6 and 10 deep
  (iter3, adapt3, adapt4 and generated chains alternating two adapters)
  give Rust's output; 800 adapter `impl`s take 0.25 s.
- **MAJOR 2** (Ia-f9): IF2's budget refused acyc10.kl (1024 instances of
  `g10` from acyclic fan-out), which main compiles: the governing rule was
  broken. The test now also returns, per parameter, the cycle of the plain
  parameter graph it is in (every edge, plus an edge from each
  projection parameter's owner's parameters to it) if that cycle holds a
  growing or a projection edge: recursion that *may grow*. The budget
  counts only instances made through such a cycle: an instance of a
  function with a parameter in it, made by an instance of a function in
  the same cycle, belongs to the recursion its first instance entered;
  what those make belongs to it too. A program main accepts has no such
  cycle (its edges are a subset of main's, main's test found no cycle
  with a growing edge, and main has no projections), so none of its
  instances is ever counted, however many it has. Checked against main:
  acyc10, acyc11 (2048) and a three-way fan-out eight deep (6561
  instances) compile to main's IR; run/gtraits_many_instances (1024
  instances of one function and 2048 of another, recursing with its type
  arguments swapped) too.
- **MINOR 2** (Ia-f9): the budget measures cost as well as count: per
  recursion, 256 instances through its cycle and 200,000 expressions (the
  templates' sizes) in all it makes. The verification's bud_25_300 stops
  in 0.15 s and 124 MB (was 26 s, 14.5 GB), bud_20_20 in 0.04 s,
  bud_1_300 in 0.04 s and 48 MB.
- **MINOR 3** (Ia-f10 2038514): `x.into()` by the rule is `U.from(x)`, but
  the test saw only a call into `Into`'s `impl`s (none). `call_edges` of
  `Into.into` (`TryInto.try_into`) now adds those of `From.from`
  (`TryFrom.try_from`) with `Self` the target, and its trait edges:
  into_g2/into_g3 get `U.from(x)`'s errors at once (were 7 GB).
- **MINOR 1** (Ia-f11 b96dcc0): a place *rooted* at `index_mut`'s result,
  through fields and built-in elements (`vn[0].f += peek(&vn)`,
  `vn[0].f.bump(peek(&vn))`), isn't reserved either, as rustc refuses
  both; a built-in `op=` (value first) and assignments stay accepted.
  Only `ops.IndexMut` places are affected.
- **MINOR 4** (Ia-f12 b5b0ebe): `where W<X>: T` for a trait without
  parameters was accepted and never used. `ops::satisfies` consults the
  item's assumptions first (the trait, or one with it as a supertrait),
  as for a generic trait and as Rust does; method lookup follows.
- **NIT 1** (Ia-f13 3febd5b): "the constant `W<P>.A` divides by zero",
  with "for `W<P>`, this is `W<P>.D`, which is 0" at the divisor; a
  constant defined through only itself "is defined as itself".
- **NIT 2** (Ia-f13): the help for `x.into()` with no target names the
  type a bound `U: From<T>` gives (`let y: U = x.into();`), else `TYPE`.

**Decided by Claude, for Graham to review:**

- **IF9. Skeletons cut at the deepest written type plus one**, falling
  back to heads alone past 200,000 states: precise for every composition
  the program writes, sound always (argued above).
- **IF10. The budget counts only recursion through a cycle that may grow
  (a growing or a projection edge), per recursion: 256 instances through
  the cycle, 200,000 expressions in all.** "Recursion" is the cycle of
  templates, not a repeat in one chain of instances: a cycle through 20
  functions branching at each made a million instances before any chain
  repeated a function. Main's programs are never counted (above);
  invariant 1 needs no exception.
- **IF11. `into` by rule is modelled as the `From` call it is** (MINOR 3),
  for the test only; nothing else changes.
- **IF12. `where` assumptions hold for every trait** (MINOR 4).

**Tests.** New: run/gtraits_adapter_chain (10 adapters, Rust's output),
gtraits_compose_deep (3 and 4 levels, Rust's output),
gtraits_many_instances (main's IR), gtraits_where_assume (Rust's output);
fail/gtraits_budget_cost, gtraits_into_recursion,
gtraits_index_assign_fields; fail/gtraits_budget,
gtraits_const_panic_inst and gtraits_into_help updated. tests/ir.sums:
every recorded hash unchanged; the new run programs added. tests/fail
against main: the same 7 programs of main's differ, invariant 1's kinds.
The governing-rule check rerun: 949 programs, 5,763 builds, 5,694
identical, 0 refused by I that main accepts, 0 IR differences,
diagnostics differing for the same 15 programs main refuses (69 builds).
`cargo test` release 6418 passed, 0 failed, and 134 unit tests; debug the same; editors/vscode-test
62 + 13 + 53.

### 28.20 The review's fixes: tools and docs

The tools-and-docs review of I-a as built (~/.cache/kl-gtraits-review/built/tools.md:
0 BLOCKER, 1 MAJOR, 12 MINOR, 9 NIT; its repros under
~/.cache/kl-gtraits-review/built/tools/progs/) and the core review's NIT 2
(`?`'s messages, given to this branch), fixed on branch `gtraits-tools`
(from `gtraits` at c744878; steps It1–It4) while the core findings were
fixed on `gtraits`. No program's IR changes: tests/ir.sums is untouched and
its check passes; every change is to the tools, the docs, or a diagnostic of
a program klc refuses (invariant 1 (b)).

**What was fixed.**

- **T1 (MAJOR), T8: `klc doc`.** lib/ops.kl and lib/num.kl (`$ops`, `$num`)
  get pages by W's rule for `$cmp`: when a module of the program (or one of
  klc's, `fixed`) writes `use ops;`; `klc doc --lib` writes all 14. A
  type's "Trait implementations" lists every `impl` for it, whatever its
  trait (the `ops` traits, the prelude's conversions), linked to the
  trait's page where there is one, and each `impl` of the orphan rule's case
  (c) also under each documented type among the trait's arguments (`impl
  ops.Mul<Fixed> for i32` under `Fixed`, `impl From<E> for F` under `E`);
  an `impl`'s associated values follow its header (`impl TryFrom<i32> for
  Fixed { type Error = num.TryFromIntError; }`), and its `where` clause.
  A trait's page lists the `impl`s of every module. Inherent constants
  (IB2's `Type::NAME`) are listed with their type's functions, first, under
  "Constants, methods and associated functions" (`pub let ONE: Fixed =
  Fixed { bits: 65536 };`, anchor `const.Fixed.ONE`), never as top-level
  constants. Signatures show their `where` clause as rustfmt lays it out.
  The built-ins page's `From` gains the table of the built-in conversions
  (from, into), checked against the checker's rule (`gtraits::lossless`) by
  the unit test `gtraits_conversions_table`, W's `bound_docs_examples`'s
  way. Tests: doc `gtraits_pages` (extended).
- **T2 and the core review's NIT 2: `?` with `From`.** check/option.rs:
  the note is "`?` converts an error only with `From`, and there is no
  `From<E> for F`" (main's note stays only in a `KLC_NO_I_LIBS=1` build,
  which has no `From`), and the help adds "or implement `From<E> for F`"
  only where the program could write that `impl`: `E` or `F` a struct or
  enum of one of its modules (the orphan rule), `F` no view (IB11). Guide
  chapter 9 (the text, the `text error` block, "Not yet"), chapter 21 (the
  `Option`/`Result` rules and Known limitations), README's `e?` and the
  built-ins page's `Result` say `?` converts with `From`. Tests:
  fail/gtraits_convert_fail (the note, the help, and none for `i64` into
  `u8`).
- **T3**: the lldb names of a library trait's methods have the module in
  front (`b ops.Add<V2<i64>,V2<i64>>.add`; a program's own module's trait
  `geo.Scale<geo.Pt,i64>.scale`, checked; the main file's and the
  prelude's bare): guide chapter 22, README, §28.10.
- **T4, T5: hover and definition on the calls an operation makes.**
  `g[i] = v` records `index_mut` where the checker upgrades the place
  (`ide::reuse` replaces the `index` recorded first); `b += c` records
  `add_assign` on the `+=` (it was on the place); a converting `?` records
  the `from` it calls on the `?`; `x.into()` keeps `Into.into`'s hover and
  adds "converts with `from` of `impl From<i16> for V`", and go to
  definition opens that `from` (lsp_traits.rs `conversion_at`, from the
  recorded type arguments: no checker change).
- **Associated items in the language server** (§28.10, §28.18's "not
  done"): `ide::Def::AssocType` and `Def::AssocConst`, recorded at the
  trait's `type`/`let`, an `impl`'s, every projection (`T.Item`,
  `Self.Item`, `<T as Tr>.Item`, `Fib.Item`), every binding (`Output = T`)
  and every use of a constant (`T.MIN`, `<u8 as Bounded>.MIN`), each with
  the `impl` that gives it there and its type there (`Index::assoc`).
  Hover shows the trait's declaration, its doc comment, what it is there
  (`MIN: u8`, `Output = T`) and the `impl` giving it; go to definition
  opens the `impl`'s line where the type is known, else the trait's;
  references and rename cover all of them.
- **T6**: the "implement the missing method" fix (names/traits.rs) and the
  `impl`'s missing-items completion write the method with the trait's
  arguments, the defaults filled in, for its parameters and `Self.Output`
  normalized where the `impl` gives it (`fn mul(self: Self, rhs: i64) ->
  V`), left `Self.Output` where it doesn't yet (`names::impl_method_types`).
  The completion also offers the missing `type Output = ` and `let MIN: u8
  = ` lines; a missing constant's error gains the fix `let MIN: u8;`.
  (decl_in also stopped writing a generic trait's parameters as the
  method's own: `fn mul<Rhs>(...)`.)
- **T7, T21**: hover, signature help and the outline print bounds with their
  arguments and bindings (`fn dot<T: ops.Add<Output = T> + ops.Mul<Output =
  T> + Copy>`, `fn mk<U: Conv<i16>>`), the outline as written (`ops.Add`,
  not `$ops.Add`), with a trait's and an `impl`'s associated types and
  constants as children; hover on a trait's parameter shows its default
  (`Rhs = Self`); "answered here by `impl From<i16> for V`" and the other
  `impl` words give the trait's arguments (defaults left out).
- **T8 (hover), T9**: hover on `Fixed.ONE` says "inherent constant of
  `fixed.Fixed`" with `let ONE: fixed.Fixed`; the outline and workspace
  symbols name it `V.ZERO`; completion after `Type.` offers its inherent
  constants and the functions and constants of every trait the file can
  name that the type implements (`from`, `try_from`; the operators' methods
  with `use ops;`), and no longer lists `V::ZERO` among the names in scope.
- **T10**: `V` in `V.ZERO` is a use of `V` (rename of a type with inherent
  constants works); a trait named in a bound resolved through
  `resolve_bound` (a `where` predicate, a qualified type `<T as Bounded>`)
  is recorded as a use of it.
- **T11**: the fixes §28.18 listed and the review found missing: `impl
  Into<W> for i16` → `impl From<i16> for W` (the fix was built but never
  offered: the declarations are resolved before klc has the source texts,
  so it now falls back to the types as shown); `ops.AddAssign` from `ops.Add`
  (built, now tested); the qualified form for an ambiguous associated
  function, one fix per trait (`Sq.zero()` → `<Sq as Zero>.zero()`, guide
  chapter 11's promise). Tests: fail/gtraits_calls, lsp_tests
  `gtraits_review_quick_fixes`.
- **T12**: guide chapter 13's table and hiding rule, chapter 21's list and
  the guide README name `ops`, `num` and `fixed`.
- **T13, and §28.3.9's error** (XD6's way): with a program's own `ops.kl`
  (or `num.kl`), naming an item klc's library has and the program's module
  doesn't (`impl ops.Sub for V`) keeps main's "module `ops` has no item
  `Sub`" with a note that the program's own module hides klc's library and
  a help to rename it; the operator errors' help says the trait it would
  need is hidden instead of suggesting to implement it; the "add `use
  ops;`" fix isn't offered where a local `ops.kl` would take it; the
  unseen-trait note names `use ops;`, never `use $ops;`. Test:
  fail/gtraits_own_ops.
- **T15**: `KLC_NO_I_LIBS=1` also leaves the prelude's four conversion traits
  out (cut at their first doc line; lib/prelude.kl unchanged), so "without"
  is main's front end, and `u8.try_from(300)` is an ordinary error, no ICE.
  tests/board-native.sh's note times a whole `klc build hello.kl` and its
  `--emit-ll`, with and without, best of `N` (10).
- **T16**: chapter 12 is "Operators and conversions" (and so in the guide's
  README); chapter 10's "Not yet" and chapter 21's Generics and Known
  limitations name generic constants again.
- **T17**: the ambiguous-literal error names only the candidates a literal
  can be (number types: not the identity `From<Fx> for Fx`), "either" of
  two, "any of them" of more.
- **T18**: fmt.rs (chapter 22), fail/autodrop_escape.kl (chapter 16).
- **T19**: `where` is coloured (Vim, VS Code, klc doc's markdown.rs, the
  guide's build-guide-html.py) before a predicate (`where T:`, `where
  Self.Item:`, `where V<T>:`) or at a line's end, after anything; never
  before `as`/`in` or an operator (`where += 1`, `where[0]`); `type` in klc
  doc's colouring as in the guide's. Tests: test-pure.js, doc_tests
  `gtraits_where_and_type_words`. Extension 0.9.1.
- **T20**: a `where` clause broken anywhere takes rustfmt's whole layout
  (`where` alone, a predicate to a line, the `{` alone); one written on one
  line stays (IB3); a block comment before a type list's `>` has no space
  after it. fmt_tests `generic_traits`.
- **T22**: the dead code is gone (`number_or_bool`, `is_view_kind`); the
  parser reads `ConstDecl::public`, klc doc `AssocTypeDecl::span`: no
  warnings in debug or release builds.
- **Signature help** (§28.10) substitutes `Self` and the trait's arguments
  the checker recorded at the call, and a generic `impl`'s parameters from
  the receiver's type (`fn V2<T>.add(self: Self, o: V2<i64>) -> V2<i64>`).
- **Completion** (§28.10): after `T.` in a type, the bounds' associated
  types; in an expression, their constants beside the functions; `Self.`
  in a trait likewise; after `<T as ` and in bounds, the traits the file
  sees (the prelude's conversions, `ops.Add` with `use ops;`); after
  `where`, the item's type parameters.

**T14, the governing rule's figures.** §28.18's figures (949 programs, the
guide's "237 extracted programs", 16 programs with changed diagnostics)
aren't reproducible: the review's run of the same check (main's klc
against I-a's over main's tests/run, tests/hw, examples, tests/fail,
tests/debug, tests/klctest, tests/checked and the guide as the suite
extracts it, 279 programs; each program's `// targets:`; -O0 with none,
`-g`, `--checked`, `-g --checked`) gave 992 programs, 10,376 builds, 0 IR
differences, 0 newly refused or accepted, diagnostics differing for 7
programs (84 builds), all of invariant 1's kinds; at -O2 (none, `-g`) 5,188
builds, 0 IR differences. Those are the figures to keep. This branch's
changes add diagnostics' notes, helps and fixes for refused programs only
(fail/option_try's kind: `?` into a differing error) and change no IR.

**The libraries' cost (T15), here.** On the PC (24 cores, shared with other
builds while measured, so noisy), release klc, `hello.kl`: `--emit-ll` best
of 60 9.07 ms with and 7.29 ms without (`KLC_NO_I_LIBS=1`, now main's front
end); a whole `klc build` best of 20, 600 ms with and 641 ms without (the
difference is noise: the front end's ~2 ms is under 0.5% of the build).
The review's quieter numbers (1.4–1.8 ms main, 2.1–2.2 ms I) put the
libraries' cost at about 0.5 ms, some 0.15% of a ~320 ms build. The board's
figures are the supervisor's (board-native.sh's `note`).

**Decided here** (decided by Claude, for Graham to review):

- **IT1.** `?`'s `From` help only where the program can write the `impl`:
  `E` or `F` a struct or enum of one of the program's modules (the orphan
  rule's local types), never for two built-in or library types; the note
  says `?` converts only with `From` (a `KLC_NO_I_LIBS=1` build keeps
  main's).
- **IT2.** klc doc gives `ops` and `num` pages by W's `cmp` rule (a module
  that writes `use ops;`, klc's `fixed` included), not to every program
  (whose operators reach them without a `use`); a type's page lists every
  `impl` for it and each rule-(c) `impl` naming it among the trait's
  arguments, its associated values in braces after the header (rustdoc's
  way); inherent constants first among the type's functions.
- **IT3.** The conversions' table is part of `From`'s built-ins entry,
  checked by a unit test against `gtraits::lossless`.
- **IT4.** `?`, `+=` and a written index record the function they call as
  a use of it (so a user `from`'s or `add_assign`'s references include
  them, as W's operations do); `x.into()` stays `Into.into` in the hover,
  with the `From` it runs named, and go to definition opens that `from`.
- **IT5.** Renaming an associated item is refused for a library trait's
  (W's rule), on a clash with another associated item, parameter or
  method of its trait, and for a constant where an implementing type has
  a variant or inherent constant of the new name (`T.NAME` must mean one
  thing).
- **IT6.** Completion after `Type.` offers what compiles there: the
  functions and constants of the traits the file can name (`from` always,
  `add` with `use ops;`), as `neg` already was with `use ops;` (T9's
  question).
- **IT7.** The missing-items fixes: methods with the trait's arguments
  substituted, `Self.Output` normalized where the `impl` gives it; a
  missing constant as `let MIN: u8;` (ID33: klc then asks its value); the
  missing type's fix keeps I's `type Output = TYPE;`.
- **IT8.** The qualified-form fix for an ambiguous associated function
  writes the type as written (`<Sq as Zero>.zero()`), for a method on a
  value W's `Zero.zero(&x)` stays.
- **IT9.** §28.3.9's error is the module's "has no item" error with a note
  and help (XD6's way), given when klc's library of that name has the item;
  where the program's own `ops.Add` exists it is the program's trait (no
  error), and the operator's help says klc's is hidden.
- **IT10.** `KLC_NO_I_LIBS=1` cuts the prelude's conversion traits out by
  their first doc line rather than splitting lib/prelude.kl (whose text, and
  so `-g` line numbers, stay the same).
- **IT11.** fmt's `where` layout: broken anywhere → the whole rustfmt
  layout, but no trailing comma added (the formatter never adds a token:
  its safety net compares tokens).
- **IT12.** `where`'s colour: before `NAME` followed by `:`, `<` or `.` (a
  predicate), or at a line's end; one rule for Vim, VS Code, klc doc and
  the guide.

**Not done, or done in part.**

- I-b's parts of §28.10: hover on a `for`'s `in`, `Item = ` completion in
  `Iterator<`.
- The quick fixes adding a projection's bound as a `where` predicate and
  moving a binding out of an `impl` header, and messages saying "the
  prelude's `Iterator`" in a module whose item hides it: not built.
- The fixes for an ambiguous projection (`<T as ops.Add>.Output`) are
  attached only where the source text is known when the declaration is
  resolved (a body's types; not a signature's), as T11's `impl Into` fix
  was: not changed.
- The outline's detail of a function shows its written generics, not its
  `where` clause.
- `klc fmt` keeps `let z: Option<u8>=None;` as `Option<u8>= None` (main
  too: `>=` is one token, and the formatter never splits a token).
- Signature help names a generic `impl`'s method `V2<T>.add` (its types
  substituted, its name as declared).

**Status.** It1 4481253 (T2 + core NIT 2, T3, T12, T16–T20, T22), It2
34f2b3d (T1, T8's klc doc part), It3 04eb04c (the language server: T4–T11,
T21, §28.10's hover, definition, completion, rename, signature help and
fixes; T13; T15; the guide's chapter 22), It4 (this section, README).
Tests: `cargo test` 6319 passed, 0 failed, and 142 unit tests (release and
debug); editors/vscode-test 74 + 13 + 53. New: fail/gtraits_own_ops; in
fail/gtraits_convert_fail, gtraits_calls, cases; lsp_tests
`gtraits_review_hover_and_definition`, `_completion`, `_rename`,
`_signature_help`, `_outline`, `_quick_fixes`; doc_tests
`gtraits_conversions_table`, `gtraits_where_and_type_words`,
`gtraits_pages` extended; fmt_tests `generic_traits` extended;
test-pure.js's `where` cases. tests/ir.sums unchanged.

**The verification's findings** (~/.cache/kl-gtraits-review/built/tools-verify.md,
of It1–It4 as merged with the core's fixes at 6d939b8: 0 BLOCKER, 1 MAJOR,
7 MINOR, 10 NIT), fixed in It5, the supervisor's rulings followed:

- **MAJOR 1**: `Self.Item` in a non-generic `impl` (the parser writes `Self`
  as the type's name there): names.rs's projection arm takes the names'
  spans from the end of what is written, so `Item` is recorded at its own
  span and the base at `Self`'s. Rename of the associated type and of the
  type, hover and references work on `Self.Item` in such an `impl` (guide
  chapter 11's `Self.Unit`, gtraits_basic's, the missing-method fix's
  `Self.Output`). lsp_tests `gtraits_verify_self_projection`.
- **MINOR 2**: `?`'s help names an `impl` only where Kl accepts it: `F` a
  struct or enum of the program's that isn't generic, or `E` one of the
  program's and `F` a number type, `bool` or String; never an instance of
  a generic type as `Self`; with a type parameter in `E` or `F`, "or require
  it: `where F: From<E>`" (which compiles). fail/gtraits_convert_fail.
- **MINOR 3, NIT 16** (klc doc): a method of an inherent `impl` with a
  `where` clause gets the block's header with the clause above its
  signature; a trait's method's `where` is laid out as rustfmt does.
- **MINOR 4**: an associated item's declaration text starts at its own
  `type`/`let` (a trait written on one line).
- **MINOR 5**: hover on a trait shows its parameters with their defaults,
  its supertraits with their arguments, and its associated types and
  constants before its methods.
- **MINOR 6**: the `impl Into`/`impl TryInto` fix turns the whole `impl`
  round: the header, `into` written `from(value: S)`, `self` in the body
  `value`, `Self` (which meant `S`) `S`; built after the source texts are
  known (`names::into_fixes`, called beside `missing_methods`), and offered
  only when every function of the `impl` is the one it rewrites.
- **MINOR 7**: `+=` without `AddAssign` names the trait with the operand's
  type (`ops.AddAssign<i64>` for `m += 5`, the value checked with `Add`'s
  candidates as its hint), and the fix writes that `impl`; for an instance
  of a generic type (`V2<i64>`) the help names the template's `impl` and no
  fix is offered (a per-instance `impl` isn't Kl, and the generic one needs
  bounds the fix can't know).
- **MINOR 8**: beside a program's own `ops.kl` (or `num.kl`), a file that
  doesn't `use ops;` gets IT9's help too: `modules::local_shadow` sees the
  file `use ops;` would load; "unknown trait `ops.Add`: this file doesn't
  use a module `ops`" says that module hides klc's library and offers no
  `use ops;`. fail/gtraits_own_ops_unused.
- **NIT 9**: the core fix's unneeded `mut` (check/generic.rs): no warnings.
- **NIT 10**: `KLC_NO_I_LIBS=1` also refuses `use ops;`, `use num;` and `use
  fixed;` and leaves them out of the libraries' list: main's front end.
- **NIT 11**: board-native.sh's timing: whole build best of 2, `--emit-ll`
  best of 5 (about a minute on the board), a failing run reported as
  "failed", not timed.
- **NIT 12**: the ambiguous literal's candidates by the literal's kind
  (integer types for an integer literal, `f64` for a float one).
- **NIT 13**: completion after `u8.`, `i64.`, `f64.` offers `from` (and
  `try_from` for an integer type) and the program's traits' functions for
  it; after `<u8 as Bounded>.` the trait's functions and constants.
- **NIT 14**: a rename's message calls an inherent constant "the inherent
  constant `P.ORIGIN`"; references of one used as `Self.UNIT` no longer list
  `Self` (the whole `Type.NAME`'s use is forgotten, `ide::unuse`).
- **NIT 15**: tests/debug/gtraits's comment and §28.8 say
  `ops.Add<V2<i64>,V2<i64>>.add`; guide chapter 22 names the generic
  `impl` the breakpoint stops in.
- **NIT 17**: `where` is coloured before a predicate on `<T as Tr>.Item`,
  `[4]T` or `*const T` (not before `< x` or `* y`), in all four
  highlighters; test-pure.js and doc_tests cases.
- **NIT 18**: the hidden-`ops` help says "(`ops.Neg` names the program's)"
  only where the program's module has that item; the bound's fix adds `use
  ops;` in the same edit where the file lacks it; hover on `x.into()` in
  generic code names klc's rule (`U: From<T>`) and shows a trait's
  parameter that a shown type's name clashes with as `Into.T`.

Every offered fix is applied and built in lsp_tests
(`gtraits_verify_fixes_compile`, `gtraits_review_quick_fixes`). No IR
changes: tests/ir.sums is as merged.

Decided by Claude, for Graham to review:

- **IT13.** `?`'s help for a type parameter is the `where` clause (`where T:
  From<Mine>`, `where Mine: From<T>`), written as a `where` whether the
  parameter is the function's or a projection.
- **IT14.** The `impl Into` fix rewrites only an `impl` whose every function
  is its `into` (`try_into`) taking `self: Self`; otherwise none is offered
  (the help stays).
- **IT15.** `+=` on an instance of a generic type gets a help naming the
  template's `impl` and no fix.
- **IT16.** A local `ops.kl`/`num.kl` beside a file hides klc's library for
  that file's messages even before it is used (the file is what `use ops;`
  would load).
- **IT17.** `KLC_NO_I_LIBS=1` refuses `use ops;`/`num`/`fixed` as main
  does, rather than loading them.
- **IT18.** `where`'s colour before `*` needs the pointer written without a
  space (`*const T`, `*T`): `where * y` is a product.
