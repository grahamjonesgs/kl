# Kl

Kl (a working name) is a small compiled language with Rust-like syntax for
programming KlaussCPU, first under Linux on the board, later bare metal. Its
compiler, `klc`, is written in Rust and emits LLVM IR text; clang (the
KlaussCPU fork of LLVM for the board, the host clang for x86_64) turns that
into an executable linked with a small C runtime.

The design and the milestones are in [KL_LANGUAGE_PLAN.md](KL_LANGUAGE_PLAN.md).
This README describes what is implemented: milestones **K1**, the core
language; **K2**, memory: pointers, the heap, `defer`, and growable
arrays and strings; and **K3**, function values, enums and `match`.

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
strs and Strings, printed with no separators (bools as `true`/`false`),
and C-like enums (K3), printed as the variant's name.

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

### Functions and enums (K3)

**Function values.** Functions are values, but they don't capture
anything: there are no closures and no nested functions, so context is
passed explicitly (a `*Ctx` parameter, say).
- `fn(A, B) -> R` is a function type; `fn(A)` returns nothing. A `->`
  binds to the innermost `fn`: `fn() -> fn() -> i64` returns a function.
- A top-level function's name, not called, is a value of its function
  type: `let f = double;`. Built-ins (`print`, `free`, ...) aren't values.
- Function values can be stored in variables, struct fields, arrays,
  `[dyn]` arrays and behind pointers, passed, returned, and called:
  `f(x)`, `s.handler(x)`, `table[i](x)`, `choose(n)(x)`, `(*pf)(x)`.
  The callee is evaluated first, then the arguments.
- Types match exactly: same parameter types in order, same result.
- `==` and `!=` compare two function values of the same type (are they
  the same function?).
- **Null.** A function value can be `null` (`var f: fn(i64) = null;`,
  `f == null`). I allowed it because `alloc` zeroes memory and every type
  has a zero value, so a heap struct with a function field starts out
  null anyway; this way programs can test for it. Calling a null function
  value panics: `call of a null function value` at the call's position.

```
fn apply(f: fn(i64) -> i64, v: i64) -> i64 { f(v) }

struct Button { name: str, on_press: fn(*Counter, i64) -> bool }

let table = [double, square, negate];   // [3]fn(i64) -> i64
print(table[i](7), apply(square, 3));
```

**Enums.** One declaration covers both kinds:

```
enum Dir { North, East, South, West }            // C-like
enum Code: i8 { Ok = 0, Warn = 5, Err, Fatal = -128 }
enum Shape { Circle(i64), Rect(i64, i64), Empty } // a tagged union
```
- Variants are written `Dir.North`, `Shape.Circle(5)`, `Shape.Empty`.
  (A local variable named like an enum hides it in expressions, not in
  patterns.) A variant isn't a function value: `Shape.Circle` alone is an
  error.
- A variant may hold values, given by position: `Rect(i64, i64)`. Any
  types work (str, String, pointers, structs, arrays, function values,
  other enums by value). To name the values, hold a struct.
- An enum has a tag of an integer type, i64 unless given after `:`. Each
  variant's tag value is the one after `=`, or the previous one plus one
  (the first is 0). Values must fit the type and be distinct.
- **C-like enums** (no variant holds values) are just the tag. They
  compare with `==` and `!=`, convert to integers with `as`
  (`Dir.East as i64` is 1), and `print` and `append` to a String write
  the variant's name (`East`); `as i64` gives the number. There is no
  conversion from integers to enums.
- **Tagged unions** (some variant holds values) are a tag plus a payload
  area as big and as aligned as the largest variant's values. They are
  values like structs: copied by `let`, assignment and calls. They can't
  be compared with `==` (use `match`) or printed.
- An enum may refer to itself through a pointer, slice or `[dyn]`
  (`Bin(Op, *Expr, *Expr)`), not by value.
- The zero value (from `alloc`) has tag 0: the variant with value 0 and
  zeroed values. If no variant has value 0, the zero value is no
  variant: it prints as `<invalid Level>`, and a `match` without a `_`
  arm panics on it (`enum `Level` has no variant with the value 0`).

**`match`** is a statement or an expression:

```
let area = match s {
    Shape.Circle(r) => 3 * r * r,
    Shape.Rect(w, h) if w == h => w * w,
    Shape.Rect(w, h) => w * h,
    Shape.Empty => 0,
};
match n {
    0 => print("zero"),
    1 | 2 | 3 => print("small"),
    x if x < 0 => print("negative ", x),
    _ => {}
}
```
- It works on integers, bools and enums (a pointer needs `*p`).
- Patterns:
  - `Enum.Variant`, or `Enum.Variant(a, _, c)` binding each value to a
    new immutable variable or ignoring it with `_`; every value must be
    listed. Nested patterns (`Wrap.In(Shape.Empty)`) aren't supported:
    bind the value and `match` it in the arm.
  - integer and character literals (`-1`, `'a'`), `true` and `false`;
  - `_`, or a name, which matches anything (a name binds the value). A
    bare variant name (`South =>` for `Dir.South`) is an error, since it
    would silently match everything;
  - `p | q`: alternatives, which can't bind names.
- `pattern if cond =>` adds a guard, checked after the bindings.
- The arms are tried in order. The scrutinee is evaluated once, and its
  tag read once. Bindings are copies, taken when their arm is chosen, so
  assigning to the matched variable in an arm doesn't change them. (When
  a guard could change the scrutinee before a later arm binds from it,
  the match works on a copy of the whole value.)
- Arms are separated by `,`, optional after a block. An arm's body is an
  expression, or an assignment (`Dir.North => n += 1,`). As an
  expression, the arms have one type, like `if`/`else` branches; arms
  that never complete (`return`, `break`, `continue`) fit any type.
- **Exhaustiveness.** Without a `_` or name arm, a match on an enum must
  name every variant and a match on a bool both values; a match on an
  integer always needs one. Arms with a guard don't count. The error
  lists what is missing: `non-exhaustive match: missing variants
  `Shape.Rect`, `Shape.Empty``. A pattern after a catch-all, or one
  matched again (also within one arm's `|` alternatives), is an error
  too.

### Not yet

See the plan for: floats, modules, user-defined generics (not planned),
capturing closures (§8), and hardware registers (K4).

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
src/names.rs    top-level name resolution: structs, enums, function signatures
src/check.rs    type checking and local name resolution: ast -> hir
src/types.rs    Kl's types
src/hir.rs      the typed tree
src/lower.rs    hir -> LLVM IR text
src/target.rs   triples and data layouts
runtime/klrt.c  print, panics, the heap, [dyn]/String growth, the leak checker
```

The generated IR keeps every local in an `alloca` (LLVM promotes them to
registers), handles structs, arrays, slices and tagged unions by address
and copies them with `llvm.memcpy`, and has no target-specific
attributes: only the `target datalayout` and `target triple` lines differ
between targets. Kl functions are `internal`; only the `main` wrapper uses
the C ABI. A function value is a pointer to the `@kl.NAME` function, and
an indirect call passes arguments exactly as a direct call does. A tagged
union is `%enum.NAME = type { tag, [k x iA] }`; a variant's values are
laid out in the payload area as the struct `{ T1, T2, ... }`. A `match`
is a chain of compares (LLVM makes a switch of it).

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
