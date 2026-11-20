# Kl

Kl (a working name) is a small compiled language with Rust-like syntax for
programming KlaussCPU, first under Linux on the board, later bare metal. Its
compiler, `klc`, is written in Rust and emits LLVM IR text; clang (the
KlaussCPU fork of LLVM for the board, the host clang for x86_64) turns that
into an executable linked with a small C runtime.

The design and the milestones are in [KL_LANGUAGE_PLAN.md](KL_LANGUAGE_PLAN.md).
This README describes what is implemented: milestones **K1**, the core
language, and **K2**, memory: pointers, the heap, `defer`, and growable
arrays and strings.

```
struct Point { x: i32, y: i32 }

fn add(a: Point, b: Point) -> Point { Point { x: a.x + b.x, y: a.y + b.y } }

fn sum(xs: []i64) -> i64 {
    var total: i64 = 0;
    for x in xs { total += x; }
    return total;
}

fn main() {
    let p = add(Point { x: 1, y: 2 }, Point { x: 3, y: 4 });
    print("p = ", p.x, ",", p.y, "\n");
    let nums = [1, 2, 3, 4];                // [4]i64
    print("sum = ", sum(nums[..]), "\n");

    var names: [dyn]str = [];               // growable, on the heap
    defer free(names);
    append(&names, "ada", "bob");
    var s: String = [];
    defer free(s);
    append(&s, names.len, " names, first ", names[0]);
    print(s, "\n");
}
```

## Building and running

```
cargo build                          # klc, no dependencies beyond std
cargo test                           # the test suite (below)

target/debug/klc run prog.kl         # build for x86_64 and run
target/debug/klc build prog.kl -o prog --target x86_64-linux
target/debug/klc build prog.kl -o prog            # for the board (the default target)
target/debug/klc build prog.kl --emit-ll -o -     # print the LLVM IR
```

Options: `--target x86_64-linux|klausscpu-linux` (default `klausscpu-linux`),
`-o OUT` (default: the input's name without `.kl`, or `.ll` with
`--emit-ll`), `--emit-ll` (write IR instead of an executable), `-O0`..`-O3`
(clang's level, default `-O2`), `--leak-check` (see Memory below). `klc run` builds for x86_64 only and exits
with the program's status.

Toolchains:
- **x86_64-linux**: `clang` from `PATH` (`KLC_CLANG` overrides).
- **klausscpu-linux**: klausscpu-runtime's `linux/rustc/klausscpu-clang`
  wrapper, found next to this repository
  (`../klausscpu-runtime/linux/rustc/klausscpu-clang`; `KLC_KLAUSSCPU_CLANG`
  overrides). It adds `--target=klausscpu-unknown-linux-musl` and the board's
  sysroot; klc links statically (`-static`).

The runtime (`runtime/klrt.c`) is compiled into klc and built with every
program, so klc works from any directory.

## The language

### Core (K1)

**Types.**
- Integers `i8 i16 i32 i64 u8 u16 u32 u64`, and `bool`.
- `str`: a read-only byte slice (pointer + length). Literals live in rodata.
- `[N]T`: a fixed array, a value.
- `[]T`: a slice (pointer + length), a view of elements stored elsewhere.
- Structs with named fields: `struct P { x: i32, y: i32 }`. Value semantics:
  `let`, assignment, arguments and results copy them.
- Arrays and structs nest freely; a struct can't contain itself.

**Literals.**
- Integers: `1_000`, `0xFF`, `0b1010`, `0o17`. A literal takes the type the
  context expects (`let x: u8 = 200;`, `x + 1`, an argument, a field), and
  is i64 otherwise. Out-of-range literals are errors.
- `'A'` is a u8. Escapes in characters and strings: `\n \t \r \0 \\ \' \"
  \xNN`.
- `"text"` is a str (strings may span lines).
- Arrays: `[1, 2, 3]` and `[0; 64]` (64 zeros).
- Structs: `Point { x: 1, y: 2 }` (every field once, in any order).

**Expressions and operators** (precedence as in Rust):
- arithmetic `+ - * / %`, comparisons `== != < <= > >=` (not chainable),
  `&& || !`, bitwise `& | ^ !`, shifts `<< >>`, and `as`;
- unary `-` (signed integers only); `!` is logical on bool and bitwise on
  integers; `& | ^` also work on bools, without short-circuiting.

**Integer semantics.**
- No implicit conversions: both operands of an operator have the same type.
  A shift's amount may be any integer type.
- `as` converts between integer types (truncating, sign- or
  zero-extending), and from bool to an integer.
- Arithmetic wraps. Division and remainder by zero panic. `MIN / -1` wraps
  to `MIN`, and `MIN % -1` is 0.
- A shift amount is taken modulo the bit width (`x << 65` is `x << 1` for
  an i64). `>>` is arithmetic for signed types and logical for unsigned.

**Indexing and slicing.**
- `a[i]` on arrays, slices and str, with any integer index type. It is
  bounds-checked; a negative index is out of bounds.
- `a[i..j]`, `a[i..]`, `a[..j]` and `a[..]` make a slice (a str from a
  str), checked so that `0 <= i <= j <= len`.
- `x.len` is the length (i64) of an array, slice or str.
- A failed check calls the runtime's panic: `panic at FILE:LINE:COL: index
  out of bounds: the len is 3 but the index is 7` on stderr, exit status
  101.

**Statements.**
- `let x = e;` declares an immutable variable, `var x: T = e;` a mutable
  one (a type is optional for both; an initial value is required).
  Shadowing is allowed.
- Assignment `=` and `+= -= *= /= %= &= |= ^= <<= >>=` to variables,
  fields and elements. The place must be rooted in a `var`, except that
  slice elements can always be written: a slice is a view, and `let` only
  fixes the slice itself. Elements of a str can't be written.
- `if c { } else if d { } else { }` is also an expression:
  `let m = if a > b { a } else { b };`.
- Blocks are expressions: their value is their last expression without
  `;`.
- `while c { }`, `loop { }`, `for i in a..b { }` (the variable has the
  bounds' type; the bounds are evaluated once), and `for x in xs { }` over
  an array, slice or str. `x` is a copy of each element; a loop over an
  array runs over a copy of it, so the body may change the array.
- `break`, `continue`, `return [e]`. These, and `loop` without `break`,
  never complete, so they fit where any value is expected
  (`let x = if ok { 1 } else { return; };`); code after them is never
  run, but it is still checked.
- A block-like expression (`if`, `while`, `{ }`, ...) followed by more
  statements needs no `;`, but then it must not produce a value.
- Assignment evaluates the value first, then the place, as in Rust.

**Functions.**
- `fn name(a: T, b: U) -> R { ... }`, recursion, and items in any order.
- A function's value is its body's last expression, or `return`.
- Parameters are immutable.
- `main` takes no parameters and returns nothing or `i32` (the exit
  status).

**`print(a, b, ...)`.** A built-in taking any number of integers, bools,
strs and Strings, printed with no separators (bools as `true`/`false`).

**Slices are unchecked views (no borrow checker).** A slice doesn't keep
its storage alive. A slice of a local array returned from its function
points into a dead stack frame. A slice of a temporary (`[a, b][..]`) is
valid until the function returns, but the temporary is reused each time
that expression runs, for example in a loop. Writing through a slice
also changes an array declared with `let`.

### Memory (K2)

Memory is managed by hand, with `defer` to keep it tidy. There is no
garbage collector and no borrow checker.

**Pointers.**
- `*T` is a pointer to a T. `&place` takes the address of a variable, a
  field or an element (`&x`, `&p.pos`, `&arr[i]`).
  - The place must be mutable: rooted in a `var`, or reached through a
    pointer, slice, `[dyn]T` or String.
  - The address of a temporary (`&f()`, `&5`) is an error.
- `*p` reads or writes the target. `p.field`, `p[i]` and `p[a..b]` look
  through a pointer to a struct, array, slice, `[dyn]T` or String (one
  level).
- `null` is the null pointer; its type comes from the context
  (`var head: *Node = null;`, `p == null`). Pointers of the same type
  compare with `==` and `!=`; there is no pointer arithmetic.
- Every dereference is checked: dereferencing null panics with
  `null pointer dereference` and the position.
- Pointers can be struct fields and parameters, so a struct may refer to
  itself through `*Self`, `[]Self` or `[dyn]Self`.

**The heap.**
- `alloc(T)` returns a `*T` to a zeroed T on the heap. `alloc([]T, n)`
  returns a slice of n zeroed elements (n of any integer type).
- Zero means 0, false, null, empty slices and strs, and empty `[dyn]T` and
  String, so every type has a valid zero value.
- `free(x)` frees a pointer from `alloc`, a slice from `alloc`, a `[dyn]T`
  or a String; `free` of null (or of an empty `[dyn]`) does nothing.
- Freeing anything else (a slice of a stack array, say), freeing twice, and
  using freed memory are not detected.
- Running out of memory panics (`out of memory`), as does a negative
  length.

**`defer stmt;`** runs `stmt` when the enclosing block is left, last
deferred first:
- at the end of the block;
- on `return`, after the return value has been computed;
- on `break` and `continue` out of the block.

A block's value is also taken before its deferred statements run. Panics
don't run deferred statements (the process exits). The statement is an
expression, an assignment or a block; it runs with the variables' values
at exit time, and it can't `return` or `break`/`continue` out of itself.

```
let buf = alloc([]u8, 4096);
defer free(buf);
```

**Growable arrays `[dyn]T`.**
- A `[dyn]T` is a handle `{ data, len, cap }` to elements on the heap.
  - `[]` is the empty one, with no allocation:
    `var xs: [dyn]i64 = [];`.
  - The element type can be anything, including structs, pointers and
    other `[dyn]` arrays.
- `append(&xs, a, b, ...)` adds elements; it takes a pointer, so a function
  can append to a caller's array (`fn fill(xs: *[dyn]i64)`). The capacity
  starts at 4 and doubles.
- `xs.len` and `xs.cap` are i64. `xs[i]` is bounds-checked against `len`
  and can be assigned. `xs[a..b]` is a `[]T` slice. `for x in xs` visits
  the elements present when the loop starts; appending in the body is
  allowed.
- `free(xs)` frees the elements.
- `append` evaluates all its values, in order, before it appends any.
  They may come from the array itself (`append(&a, a[0])`), and a String
  may be appended to itself.
- **Growing moves the elements.** An `append` that grows the array
  invalidates everything that still points at the old elements:
  - other copies of the handle (copying a `[dyn]T` copies the handle, not
    the elements);
  - slices of it (`a[..]`, and strs sliced from a String);
  - pointers to its elements (`&a[i]`).

  Using any of them afterwards reads freed memory, which isn't detected.

**String** is the growable string builder: a `[dyn]u8` with string
formatting.
- `var s: String = [];` makes an empty one.
- `append(&s, ...)` takes the same values as `print`: integers (in
  decimal), bools and strs or Strings. A String may be appended to itself.
- `s[..]` or `s[a..b]` is a `str` view. `s[i]` is a byte you can read and
  write. `s.len` and `s.cap` work as for `[dyn]T`.
- `print(s)` prints it; `free(s)` frees it.

I chose a separate String type over a bare `[dyn]u8` because `append` on a
`[dyn]u8` must add one byte per u8, while a builder should format integers
in decimal. One type can't do both without a second function name.

**`panic(msg)`** (msg a str or String) prints `panic at FILE:LINE:COL:
msg` on stderr and exits with status 101.

**The leak checker.** `klc build --leak-check` (or `klc run
--leak-check`) builds the runtime counting every heap block allocated and
freed. At exit it reports on stderr:
`leak check: 0 allocations outstanding (12 allocated, 12 freed)`.

### Not yet

See the plan for: function values, enums and `match` (K3), floats,
modules, and hardware registers (K4).

## Diagnostics

Errors show `file:line:col`, the source line and a caret, and compilation
continues past an error where it can: the parser resynchronises at the next
statement or item, and the checker marks bad expressions so that one
mistake isn't reported many times.

```
prog.kl:4:13: error: mismatched types for `+`: i32 and i64 (convert one with `as`)
4 |     let c = a + b;
  |             ^^^^^
```

## Compiler layout

```
src/main.rs     command line
src/driver.rs   runs the phases, then clang with the runtime
src/diag.rs     source positions and diagnostics
src/lexer.rs    source text -> tokens
src/parser.rs   tokens -> syntax tree (recursive descent)
src/ast.rs      the syntax tree
src/names.rs    top-level name resolution: structs and function signatures
src/check.rs    type checking and local name resolution: ast -> hir
src/types.rs    Kl's types
src/hir.rs      the typed tree
src/lower.rs    hir -> LLVM IR text
src/target.rs   triples and data layouts
runtime/klrt.c  print, panics, the heap, [dyn]/String growth, the leak checker
```

The generated IR keeps every local in an `alloca` (LLVM promotes them to
registers), handles structs, arrays and slices by address and copies them
with `llvm.memcpy`, and has no target-specific attributes: only the
`target datalayout` and `target triple` lines differ between targets. Kl
functions are `internal`; only the `main` wrapper uses the C ABI.

## Tests

- `tests/run/*.kl`: programs with their expected stdout (`// out:` lines),
  exit status (`// exit:`) and stderr substrings (`// stderr:`) in comments
  at the end. `// flags:` passes extra klc options (the heap tests use
  `--leak-check` and expect 0 allocations outstanding).
- `tests/fail/*.kl`: programs that must be rejected; each `// error:` line
  is a substring of the expected diagnostics.

`cargo test` builds and runs every run test for x86_64 at -O0 and -O2,
checks every fail test, and builds every run test for klausscpu-linux when
the KlaussCPU clang is present (`KL_SKIP_KLAUSSCPU=1` skips that).
`cargo test -- NAME` selects tests by file name.

`tests/board.sh [DIR]` builds the run tests for the board (at -O2 and -O0)
into `DIR` (default `target/kl-board`) with a manifest of the expected
results and a `check.sh` to run there:

```
tests/board.sh
scp -r target/kl-board root@board:/data/
ssh root@board 'sh /data/kl-board/check.sh'
```
