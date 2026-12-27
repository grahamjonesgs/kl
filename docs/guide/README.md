# The Kl user guide

A guide to Kl, the small Rust-like language for programming the KlaussCPU
board, for readers who already program in C, Python or Rust. Every complete
code block in it is compiled (and run, where that means something) by `cargo
test`.

In a hurry, new to Rust, or without a board? Read
[Kl in an afternoon](short.md) first: hardware programs on a PC in one page.

0. [Introduction](00-introduction.md): what Kl is for, a taste of hardware code, how the guide works.
1. [Getting started](01-getting-started.md): building klc, hello world, `klc build` and `klc run`, targets, the board, klc on the board, editors (chapter 22).
2. [Values and types](02-values-and-types.md): integers, literals, `bool`, `as`, wrapping arithmetic, `let` and `var`, globals, constants built from constants.
3. [Control flow](03-control-flow.md): `if` as an expression, `while`, `loop`, `for` with `..` and `..=` (and `rev()`, a loop's adapter or a value), `break` and `continue`, `loop` with a value, labels, `match` on integers.
4. [Functions](04-functions.md): parameters, results, recursion, passing by value (and moving owners), what the compiler catches.
5. [Structs, arrays, slices and strings](05-structs-arrays-slices-strings.md): value semantics, constant array lengths, read-only views (`[]const T`), `str`, bounds checks and panics, printing any value and `format` (and your own `Display`), comparing with `==`, ordering with `derive`, sorting (`sort`, `sort_by`, `sort_by_key`, `retain`), the growable array's methods (`push`, `pop`, `insert`, `remove`, `extend`, `reserve`, ...).
6. [Ownership and borrowing](06-ownership-and-borrowing.md): pointers, `null`, `alloc` and `box`, `[dyn]T`, `String`; owners and moves; the automatic drop at the end of a scope (RAII), temporaries and where they end; `take`, `swap` and `clone`; releasing early with `free`, `drop` and `defer`; views and where they may live, the one-input rule, what a view keeps from changing; arenas, `unsafe` and raw pointers; `forget` and the warning for raw pointers made from an owner; the leak checker and checked builds (`--checked`); iterators and `for`: what a loop over one moves and drops (`into_iter()`'s values not given yet); the array's methods and borrowing, `[dyn]str`, what `collect` leaves free.
7. [Function values, enums and match](07-function-values-enums-match.md): function values, C-like enums, tagged unions, exhaustiveness, guards.
8. [Methods](08-methods.md): `impl` blocks, associated functions (`Point.new`), the receivers `self`, `var self` and `self: Self`, what a call lends or moves, methods of enums, chains, methods as function values, methods in modules, methods from traits, what `x.y` means.
9. [Option and Result](09-option-and-result.md): `Option<T>` (`Some(x)`, `None`) and `Result<T, E>` (`Ok(x)`, `Err(e)`), their types from the context, `match`, `if let`, `while let` and `let ... else`, the methods (`unwrap`, `unwrap_or`, ...) and those that take a function (`map`, `and_then`, `ok_or`, ...), `?`, what they own and what they view, and their limits.
10. [Generics](10-generics.md): generic functions, structs, enums and `impl` blocks; the bounds (`Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Debug`, `Display`) and what they allow; type arguments inferred or written (`max.<i64>`); `where` clauses; what a `T` owns and the drop warning; how instances are compiled and named; what isn't there yet.
11. [Traits](11-traits.md): `trait` and `impl Trait for Type` (also for built-in types), provided methods, `Self`, bounds with your traits, supertraits, calls (`x.m()`, `Shape.area(&x)`, `T.unit()`), the prelude's traits and replacing them (`impl Display`, `impl PartialEq`, `#[derive(PartialOrd, Ord)]`), generic traits (`trait From<T>`, `Add<Rhs = Self>`), associated types (`type Item;`, `T.Item`) and constants (`let MAX: Self;`), `where` and the qualified form `<T as Trait>.f`, `Formatter`, deep `drop` and `Drop`, `cmp`, why there are no trait objects and what to write instead, and what an `impl` elsewhere can do to handlers and global owners.
12. [Operators, conversions and iterators](12-operators-and-conversions.md): `ops`: `+`, `-x`, `+=` and `a[i]` on your own types (`impl ops.Add for V2`), operands that are consumed, `Index` and `IndexMut`; `From`, `Into`, `TryFrom`, `TryInto` and `?` converting errors; `Fixed`, a Q16.16 number (`use fixed;`); `Iterator`: `for` over your own types, `for x in &it`, the adapters and consumers (`enumerate`, `zip`, `sum`, ...), ranges as iterators, `into_iter()`, `iter.Sum`, your own adapters; `collect` and `FromIterator` (`[dyn]T`, `String`, `Option` and `Result` with Rust's short-circuit, your own collections), `partition` and `unzip`, `rev()` and `DoubleEndedIterator`, `chain`'s fusing; the methods that take a function (`map`, `filter`, `fold`, `any`, `find`, ...) and adapters holding closures that hold views (views themselves); where Kl differs from Rust (`3.into()`, no `+=` from `+`, no blanket `impl`s).
13. [Modules and libraries](13-modules.md): one file is one module, `use`, `pub`, `module.name` and `use module.{a, b}`, devices and handlers, how modules are found; traits across modules (the orphan rule); klc's libraries (`board`, `display`, `uart`, `fmt`, `text`, `random`, `c`, `cpu`, `atomic`, `cmp`, `ops`, `num`, `fixed`, `iter`) and a program's own module hiding one; doc comments (`///`, `//!`), `klc doc` and `klc test --doc`.
14. [Programs on Linux: arguments, files and exit status](14-programs-on-linux.md): `use os;`: the command line and the environment, exit status (`os.exit`, `-> !`), standard input and error (`os.read_line`, `os.eprint`), `os.Error`, `main` returning `Result<(), E>`, files (`os.File`, an owner that `close` takes), whole-file helpers, time.
15. [Testing your code](15-testing.md): `assert`, `assert_eq` and `assert_ne`, `test fn`, `klc test` and its output, tests that return a `Result`, tests in modules, on bare metal and on the board, in VS Code.
16. [Calling C](16-calling-c.md): `extern fn` and `unsafe` calls, C files and `-l` in the build, `export fn` for C to call, the types that cross (and no trait method) and C's struct layout, packed and aligned structs, raw pointers and C's memory, C strings (`use c;`), what is still checked, checked builds, the targets' C libraries.
17. [Talking to the hardware](17-talking-to-the-hardware.md): `use board;`, registers and fields, access modes, the compiler's checks, how accesses run under Linux and bare metal and what the PC's mock does, your own devices, memory layout (`size_of`, packed and aligned structs, sections), the CPU's own instructions (`use cpu;`).
18. [Bare metal](18-bare-metal.md): the `klausscpu-none` target, the emulator, loading on the board, the UART, panics.
19. [Interrupts and time](19-interrupts-and-time.md): `every`, `shared`, `critical`, atomic operations (on integers and bools, with Rust's orderings, `fetch_update`), `interrupt` handlers (and what an `impl` elsewhere does to their rules), `wait change` with timeouts, which of the vector's methods and `collect` a handler may use, memory on bare metal (`reserve` first), and why Linux and bare metal differ.
20. [A worked project](20-a-worked-project.md): a reaction-time game built in four steps, for Linux and bare metal.
21. [Reference](21-reference.md): syntax, keywords, operators, built-ins, klc options, environment variables, panics, common errors, known limitations.
22. [Editing, building and debugging in VS Code](22-editing-and-debugging.md): the extension and how to install it, `klc lsp` (errors as you type, hovers that show registers, definitions, completion), formatting with `klc fmt` (and on save), traits (go to implementation), build and run commands, debug information (`klc build -g`) and debugging on the PC, the emulator and the board; Vim.

Appendix:

- [A. Lifetimes, rarely needed](appendix-lifetimes.md): named lifetimes, two lifetimes per struct, setters, pointers to views, closures held in generic structs.

## How the examples are tested

The test suite (`cargo test --release --manifest-path tests/Cargo.toml`) extracts every fenced code block from these files (see
`tests/guide/mod.rs`) and runs it through the same machinery as the rest of
the test suite. The info string of a block says what to check:

- ```` ```kl ```` is a complete program, built for x86_64 at `-O0` and `-O2` and run
  (hardware against the mock), and built for the board's Linux. It must print
  nothing, unless a following ```` ```text output ```` block gives its stdout.
- ```` ```kl fail ```` must not compile; a following ```` ```text error ```` block lists
  substrings of the diagnostics, one per line.
- ```` ```kl fragment ```` is not a whole program and is not tested.
- ```` ```c file=NAME.c ```` is a C file of the next program, built with it
  (chapter 16).
- ```` ```text file=NAME ```` is a data file of the next program, which
  finds it in `{dir}` (chapter 14).
- ```` ```kl test=NAME.kl ```` is a file of tests, run with `klc test
  NAME.kl` (chapter 15); its ```` ```text output ```` block is what `klc
  test` prints.
- More words and `key=value` pairs (`targets=`, `mock=`, `switches=`, `flags=`,
  `exit=`, `max-instructions=`, `args=`, `env=`) and the other blocks
  (`text input`, the program's standard input; `text stderr`, `warning`,
  `uart`, `io`, `mmio`) are described at the top of `tests/guide/mod.rs`.

Other examples to read: the programs in [`examples/`](../../examples) and
the tests in [`tests/run`](../../tests/run) and [`tests/hw`](../../tests/hw).
The design decisions are in [KL_LANGUAGE_PLAN.md](../../KL_LANGUAGE_PLAN.md) and
the language as built, milestone by milestone, in [README.md](../../README.md).

## Reading it as a web page

`tools/build-guide-html.py [OUT.html]` builds the whole guide as one page,
with a chapter sidebar, Kl syntax colouring and each example's test labels
(default `target/guide.html`; needs Python-Markdown). Open it in a browser.
