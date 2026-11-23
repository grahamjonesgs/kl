# 13. Reference

A compact summary. The chapters have the explanations.

## Syntax at a glance

This program uses most of the syntax once. It is compiled and run like every
other example.

```kl
use board;                                   // lib/board.kl's devices
use display.{bcd};                           // a module's item, brought in

struct Point { x: i32, y: i32 }              // a struct
enum Dir { North, East }                     // a C-like enum
enum Shape { Circle(i64), Empty }            // a tagged union

let LIMIT: u8 = 200;                         // a global constant
let SIZE = LIMIT as i64 / 50;                // a constant from a constant: 4
var calls = 0;                               // a global variable
shared var ticks: u32 = 0;                   // shared with a handler
device Gadget at 0xF009_0000 {               // your own device (`linux`: see ch. 9)
    reg ctl: RW u8 @ 0x00 linux { on: bit 0 }
}

every 50 ms { ticks += 1; }                  // periodic work

fn area(s: Shape) -> i64 {                   // a function
    match s {                                // a match, with a guard
        Shape.Circle(r) if r > 10 => 314,
        Shape.Circle(r) => 3 * r * r,
        Shape.Empty => 0,
    }
}

fn apply(f: fn(i64) -> i64, v: i64) -> i64 { f(v) }   // a function value
fn twice(x: i64) -> i64 { x * 2 }

fn main() {
    let p = Point { x: 1, y: 2 };            // an immutable variable
    var total: i64 = 0;                      // a mutable one
    for i in 0..4 { total += i; }            // a range loop
    for c in "ab" { total += c as i64; }     // over a string
    let zeros = [0; SIZE];                   // [4]i64: a constant length
    while total > 300 { total -= 100; }
    let first = 'find: loop {                // a labelled loop with a value
        for i in 0..=9 { if i * i > 10 { break 'find i; } }
    };
    let big = if total > 100 { "big" } else { "small" };
    let d = Dir.East;
    var h = alloc(Point);                    // the heap: a box Point
    defer free(h);                           // run at the end of the block
    h.x = p.x + p.y;
    var names: [dyn]str = [];                // a growable array
    defer free(names);
    append(&names, "a", "b");
    var s: String = [];                      // a string builder
    defer free(s);
    append(&s, "n=", names.len);
    Gadget.ctl.on = true;                    // a register field
    Board.leds ^= 1;                         // a register
    Seg7.all = bcd(42) | display.SEG_A as u32; // display's items
    let fresh = wait change Board.switches within 10 ms else { 0 };
    let safe = critical { ticks };           // interrupts off
    calls += 1;
    print(big, " ", d, " ", total, " ", area(Shape.Circle(2)), " ", apply(twice, 4), "\n");
    print(s, " ", h.x, " ", zeros[3], " ", fresh, " ", safe >= 0, " ", LIMIT, "\n");
    print(first, " ", s == "n=2", " ", zeros == [0, 0, 0, 0], "\n");   // == by content
}
```
```text output
big East 201 12 8
n=2 3 0 0 true 200
4 true true
```

## Lexical

- **Comments**: `// ...`, `/// ...` (an ordinary comment), `/* ... */` (nests).
- **Names**: letters, digits and `_`, not starting with a digit.
- **Integer literals**: `42`, `1_000`, `0xFF`, `0b1010`, `0o17`. Type from context,
  else `i64`.
- **Characters**: `'A'` is a `u8`. **Strings**: `"text"`, which may span lines.
  Escapes `\n \t \r \0 \\ \' \" \xNN`.
- **Labels**: `'outer`, a quote and a name with no closing quote (`'a'` is a
  character, `'a` a label).
- **Keywords**: `fn let var if else while loop for in break continue return
  struct enum match as true false defer null const box unsafe`.
- **Contextual words**, ordinary names elsewhere: `use pub device reg interrupt
  shared every critical wait until change from within ms s ack at consuming trigger shadowed
  linux waitable R W RW bit bits`, and `raw` after `*` or `[]` in a type.
  (`as` also follows a field's bits.)
- **Built-in functions**: `print alloc free append panic take swap clone`. They can't be
  redefined or used as values.

## Types

| Type | Meaning |
|---|---|
| `i8 i16 i32 i64 u8 u16 u32 u64` | integers; arithmetic wraps |
| `bool` | `true`, `false` |
| `str` | read-only byte slice; literals |
| `[N]T` | fixed array, a value (N is a constant expression: literals, `let` constants, arithmetic) |
| `[]T` | slice: pointer and length, a view |
| `[]const T` | read-only slice: reads only; a `[]T` converts to it |
| `[dyn]T` | growable array on the heap; an owner: moves |
| `String` | growable string builder (`[dyn]u8` that formats); an owner: moves |
| `*T` | pointer; `null`; a view |
| `*const T` | read-only pointer; a `*T` converts to it |
| `box T` | the owner of a `T` on the heap (`alloc(T)`); `null`; moves |
| `box []T` | the owner of a slice on the heap (`alloc([]T, n)`); moves |
| `*raw T`, `[]raw T` | raw pointer and slice: not tracked, may be stored anywhere; followed only in `unsafe` |
| `fn(A, B) -> R` | function value; `null` allowed |
| `struct`, `enum` | your own; enums are C-like or tagged unions |
| `uN` (registers only) | an N-bit register or field value |

A `[]T` or `*T` converts to `[]const T` or `*const T` (an argument, a
result, an assignment, `==`), and never back. A slice of, or `&` of,
read-only data (a `let`, a parameter, or anything reached through a `const`
view) is `const`. What an owner holds (a box's value, a `[dyn]` array's
elements) is as writable as the place holding the owner. Chapter 5,
"Read-only views".

**Owners** (`box T`, `box []T`, `[dyn]T`, String, and structs, enums and
arrays holding one) move on `let`, assignment, passing and returning; an
owner lends a view where one is expected (`box T` as `*T`, `[dyn]T` as
`[]T`, String as `str`). **Views** (`*T`, `[]T`, their `const` forms, `str`)
live only in parameters, locals and temporaries (a str stored elsewhere must
be static); while one is in use, what it views can't be grown, freed, moved
or written by anything else. A function returns a view only when exactly
one parameter is a view. Chapter 6.

## Operators

From the tightest to the loosest. Binary operators associate to the left.

| Operators | |
|---|---|
| `-` `!` `&` `*` (unary) | negate (signed only), not, address of, dereference |
| `as` | conversion between integer types, bool and C-like enum to integer |
| `*` `/` `%` | |
| `+` `-` | |
| `<<` `>>` | arithmetic shift for signed, logical for unsigned |
| `&` | bitwise and (also on bools, no short circuit) |
| `^` | bitwise xor |
| `\|` | bitwise or |
| `==` `!=` `<` `<=` `>` `>=` | not chainable; `==` and `!=` on any values (strings, arrays, slices, structs and tagged unions by content, pointers and function values by address); the others on integers |
| `&&` | short circuit |
| `\|\|` | short circuit |

Assignment is a statement: `=` and `+= -= *= /= %= &= |= ^= <<= >>=`. The right
side is evaluated first. Postfix: `.field`, `[i]`, `[a..b]`, `[a..=b]`,
`f(x)`, `.len`, `.cap`, `.trigger()`.

## Statements and expressions

```text
let x [: T] = e;            var x [: T] = e;           place = e;   place op= e;
if c { } [else if c { }] [else { }]       ['l:] while c { }      ['l:] loop { }
['l:] for i in a..b { }     ['l:] for i in a..=b { }   ['l:] for x in xs { }
break ['l] [e];             continue ['l];             return [e];
match e { pattern [if guard] => body, ... }
defer stmt;                 { block }                  critical { block }       unsafe { block }
wait until cond;            wait change REG [from OLD] [within T ms|s else { ... }]
```

`if`, `match`, blocks, `critical`, `unsafe` and `loop` (with `break VALUE`) are
expressions. A block's value is its last expression without `;`. `'l` is a
label; `break 'l` and `continue 'l` reach the loop it names.

## Items

```text
fn name(a: T, ...) [-> R] { }            struct Name { f: T, ... }
enum Name [: int] { A, B = 3, C(T, U) }   let|var NAME [: T] = const;   (may use `let` constants)
shared var NAME: T = const;               use NAME;   use NAME.{a, b};
pub fn ...   pub struct ...   pub enum ...   pub let|var ...   pub shared var ...   (visible to other modules)
device Name at ADDR { reg r : MODE [T] @ OFF [attrs] [{ fields }] interrupt s = N [ack Dev.reg = V]; }
interrupt Dev.source { }   (bare metal)   every N ms|s { }
```

## Modules

One file is one module, named after the file; the program's file is the
root. Chapter 8.

```text
use NAME;            NAME.kl next to this file, else klc's library lib/NAME.kl (both: an error)
use NAME.{a, b};     also: NAME's pub items a and b, written unqualified here
NAME.f(x)   NAME.CONST   NAME.Type   NAME.Type { f: v }   alloc(NAME.Type)   NAME.Enum.Variant
```

- Items are private unless `pub` (`fn`, `struct`, `enum`, top-level `let`,
  `var`, `shared var`); a pub type's fields and variants are all visible;
  a pub item's interface can't show a private type of its module.
- A module sees its own items unqualified, the modules it uses, and the
  devices; not the program's items. Devices (and their interrupt sources)
  are global, in every module, unqualified.
- `fn main`, `interrupt` and `every` only in the program's file.
- Modules may use modules, never in a cycle; each is compiled once.
- A module's name can't be a local's, a function's, a global's, a type's or
  a device's that the file sees; a name brought in can't be the file's own
  item's, a device's, or come from two modules. No `use NAME.*`.
- The built-in libraries: `board`, `display` (chapter 9), `uart` (chapter
  10), `fmt`, `text` and `random` (chapter 8).

## Built-in functions

| Call | Does |
|---|---|
| `print(a, b, ...)` | writes integers, bools, strs, Strings and C-like enums, no separators or newline (stdout, or the UART) |
| `alloc(T)` | a `box T`, the owner of a zeroed T |
| `alloc([]T, n)` | a `box []T`, the owner of `n` zeroed elements |
| `free(x)` | frees an owner: a `box T`, a `box []T`, a `[dyn]T` or a String |
| `append(&xs, a, ...)` | adds to a `[dyn]T`, or the text of the values to a String |
| `take(&x)` | moves the value out of `x`, leaving the empty value (null, `[]`, 0) |
| `swap(&a, &b)` | exchanges two values of one type |
| `clone(x)` | a deep copy of an owner: every owner in it copied too |
| `panic(msg)` | prints `panic at FILE:LINE:COL: msg` and exits with 101 |
| `xs.len`, `xs.cap` | length and capacity (`i64`) |
| `Dev.reg.trigger()` | writes a trigger register |

## Hardware syntax

```text
Dev.reg            Dev.reg.field          read as a value, assign to write
wait until cond;   wait change Dev.reg[.field] [from V] [within T ms|s else { ... }]
```

Register modes `R W RW`; attributes `consuming trigger shadowed linux waitable`;
fields `name: bit N` or `name: bits HI..LO [as Enum]`. The board's devices are
`Rgb Seg7 Board Uart Timer Cache Perf Trng Blit Aes Gcm Vga`. See chapter 9
and `lib/board.kl`.

## klc

```text
klc build FILE.kl [-o OUT] [--target T] [--mmio linux|mock] [--emit-ll] [-g] [-O0..-O3] [--leak-check] [--checked]
klc run   FILE.kl [--mmio linux|mock] [-g] [-O0..-O3] [--leak-check] [--checked]
klc gen-board MMIO_MAP.md OVERRIDES            (writes lib/board.kl to stdout)
klc lsp                                        (a language server on stdin/stdout; chapter 14)
```

| Option | |
|---|---|
| `-o OUT` | the output (default: the input without `.kl`, or `.ll` with `--emit-ll`; `-` writes IR to stdout) |
| `--target` | `x86_64-linux`, `klausscpu-linux` (default), `klausscpu-none` |
| `--mmio` | `linux` (the kernel driver; the default for `klausscpu-linux`) or `mock` (the default for `x86_64-linux`). Not for bare metal |
| `--emit-ll` | write LLVM IR instead of an executable |
| `-g` | debug information (DWARF) for lldb and gdb; makes `-O0` the default level (chapter 14) |
| `-O0`..`-O3` | clang's level (default `-O2`, or `-O0` with `-g`) |
| `--leak-check` | count heap blocks and report what is left at exit |
| `--checked` | a checked build: panic on use after free, double free, a bad `free`, stale views of a `[dyn]` or String that grew, and pointers into returned frames (chapter 6), which only `unsafe` code can do; slower, never reuses freed memory, implies `--leak-check` |

`klc run` builds for the machine klc runs on (x86_64 on the PC, the board's
Linux on the board) into a private temporary directory, runs the program, and
exits with its status. It takes no `-o`, `--target` or `--emit-ll`.

Exit statuses of klc itself: 0 success, 1 a compile error or build failure, 2 a
usage error, 128 for `klc run` when the program was killed by a signal.

### Toolchains

| Target | Compiler | Overridden by |
|---|---|---|
| `x86_64-linux` | `clang` from PATH | `KLC_CLANG` |
| `klausscpu-linux` (from the PC) | `../klausscpu-runtime/linux/rustc/klausscpu-clang` | `KLC_KLAUSSCPU_CLANG` |
| `klausscpu-none` | `../klausscpu-llvm/build/bin` clang and ld.lld; `../klausscpu-runtime` with `picolibc-install` | `KLAUSSCPU_LLVM_BIN`, `KLC_KLAUSSCPU_RUNTIME` |
| on the board | `clang` from PATH (`/opt/llvm/bin`) | `KLC_CLANG` |

### Environment variables

| Variable | Used by | Meaning |
|---|---|---|
| `KLC_CLANG` | klc | the clang for the machine klc runs on |
| `KLC_KLAUSSCPU_CLANG` | klc | the cross clang for the board's Linux |
| `KLAUSSCPU_LLVM_BIN` | klc | bare metal: the directory with clang and ld.lld |
| `KLC_KLAUSSCPU_RUNTIME` | klc | bare metal: the klausscpu-runtime checkout, or the kit |
| `KLC_HOST` | klc | `x86_64-linux` or `klausscpu-linux`: behave as on that machine (tests) |
| `KL_MMIO_LOG` | the mock | a file for the access log (default: stderr, each line prefixed `mmio: `) |
| `KL_MMIO_MOCK` | the mock | initial registers `A=V`, scripted changes `A@N=V`, `wait=enotty`, `wait=eperm`, comma-separated |

## Panics and exit codes

A panic prints `panic at FILE:LINE:COL: MESSAGE` on stderr (on the UART bare
metal) and exits with status 101 (bare metal: halts with 101 in `r12`). A
program that returns from `main` exits with `main`'s `i32`, or 0.

| Message | Cause |
|---|---|
| `index out of bounds: the len is N but the index is I` | `a[i]` outside the array, slice, str or `[dyn]` |
| `slice index starts at I but ends at J` | `a[i..j]` with `i > j` |
| `range end index J out of range for slice of length N` | `a[..j]` past the end |
| `slice index starts at I but the inclusive range ends at J` | `a[i..=j]` with `i > j + 1` |
| `inclusive range end index J out of range for slice of length N` | `a[..=j]` with `j >= len` |
| `attempt to divide by zero` | `/` or `%` by zero |
| `null pointer dereference` | `*p` or `p.field` with `p == null` |
| `call of a null function value` | calling a `null` function value |
| `out of memory` | `alloc` or `[dyn]`/String growth failed |
| `alloc with a negative length` | `alloc([]T, n)` with `n < 0` |
| `use after free` | (`--checked`) an access to freed memory |
| `use after free: the [dyn] array grew and moved its elements` | (`--checked`) a slice, element pointer or handle copy from before an `append` that grew the array |
| `use after free: the String grew and moved its bytes` | (`--checked`) the same for a `str` view of a String |
| `double free` | (`--checked`) `free` of a block already freed (or moved by growth) |
| `free of memory that was not allocated` | (`--checked`) `free` of a stack slice, a global, a literal |
| `free of a pointer into the middle of an allocation` | (`--checked`) `free(xs[1..])` |
| `use of a dead stack frame (...)` | (`--checked`) a pointer or slice into a function that has returned |
| `enum `E` has no variant with the value V` | a `match` without `_` on a zeroed enum with no variant 0 |
| `can't read/write REG (ADDR): ...` | a register access failed under Linux (no driver, not root, refused) |
| your message | `panic("...")` |

## The common compiler errors

This program makes sixteen of them. Each line below is checked against the
compiler, and the table after it says what they mean.

```kl fail
struct P { x: i32, y: i32 }

fn add(a: i32, b: i32) -> i32 { a + b }

fn main() {
    let a: i32 = 1;
    let b: i64 = 2;
    let c = a + b;
    let n = 1;
    n = 2;
    let small: u8 = 256;
    match n {
        1 => print("one"),
    }
    add(1);
    print(undefined_name);
    let r = &5;
    let s: i32 = "text";
    print(P { x: 1, y: 2 });
    let q = P { x: 1 };
    let v = if n > 0 { 1 };
    nope();
    let bad = 3 < 4 < 5;
    let t = Dir.North;
    let u = 1 as bool;
    let w: [3]i64 = [1, 2];
}
```
```text error
error: mismatched types for `+`: i32 and i64 (convert one with `as`)
error: cannot assign to `n`, which is not declared with `var`
error: literal 256 is out of range for u8 (0..=255)
error: non-exhaustive match on i64: add a `_` arm for the other values
error: `add` takes 2 arguments but 1 was given
error: unknown name `undefined_name`
error: cannot take the address of a temporary value; store it in a `var` first
error: mismatched types: expected i32, found str
error: `print` takes integers, bools, strings and C-like enums, not P
error: missing field `y` in `P` literal
error: `if` without `else` can't produce a value (found i64)
error: unknown function `nope`
error: comparison operators cannot be chained (`<` after `<`); use parentheses
error: unknown name `Dir`
error: cannot cast i64 to bool (`as` converts integers, bools and C-like enums to integers)
error: mismatched types: expected [3]i64, found [2]i64
```

| Message | What to do |
|---|---|
| `mismatched types for `+`: i32 and i64` | operands must have the same type: use `as` |
| `mismatched types: expected T, found U` | a value of the wrong type: convert it, or change the declaration |
| `cannot assign to `n`, which is not declared with `var`` | make it `var` (an element of a `[]T` slice is writable too) |
| `a slice of a `let` array is read-only, but `f` takes a writable slice` | if `f` only reads, declare its parameter `[]const T`; else make the array a `var` |
| `cannot assign through `p`, a read-only pointer (*const T)` | `p` must be a `*T`: `&` of a `var`, or `alloc`'s (and `[]T` for `[]const T`) |
| `cannot free `s`, a read-only slice` | free what `alloc` gave, not a read-only view of it |
| `` `xs` is used here after it was moved `` | an owner moved (`let`, assignment, an argument, `free`): lend a view, `clone` it, or give it a new value |
| `` `buf` is freed twice `` / `` may have been freed `` | free it on one path only |
| `cannot move this T out of an element of an array` (or of a view's target, or a global) | `take(&xs[i])`, `swap`, or `clone` |
| `` cannot move `x` here: a deferred statement uses it `` | drop the `defer`, or `take(&x)` |
| `cannot append to `xs` while a view of `xs[..]` is in use` | finish with the view first, or keep an index |
| `cannot use `x` while a writable view of `x` is in use` | finish with the writable view first |
| `the field `S.f` can't be a view` | store an index or an owner instead |
| `can't store this str in the field ...` | the str must be static (a literal, a constant): use a String |
| `` `f` returns a view (*T), but has 2 view parameters it could view `` | the one-input rule: return an index, an owner, or a value |
| `` `f` returns a view of `x`, a local variable `` | return the value (a copy or an owner) instead |
| `can't dereference a raw pointer outside an `unsafe` block` | `unsafe { ... }`, after checking it yourself |
| `only the outermost `*` or `[]` converts to `const`` | `[]*T` isn't `[]*const T`: make the inner types match |
| `literal N is out of range for T` | the constant doesn't fit the type |
| `non-exhaustive match ...` | add the missing arms, or `_` |
| `this pattern is never reached` | a pattern after a catch-all, or a repeated one |
| `` `North` here is a new name that matches every value `` | write `Dir.North` |
| `functions can only be declared at the top level` | move it out; pass context as parameters |
| `X is write-only / read-only` | wrong direction for the register's mode |
| `N is too wide for the B-bit field` | the constant doesn't fit the field |
| `can't be used in a klausscpu-linux program` | the register isn't on the Linux whitelist |
| `` `count` is used by the `every` handler and used by the main program, so it must be `shared` `` | declare it `shared var` |
| `` `append` can't be used in an interrupt or `every` handler `` | no heap in handlers |
| `` `interrupt` handlers are for bare metal only `` | use `every N ms` under Linux |
| `a top-level variable's initial value must be a constant` | no calls; only `let` constants, not `var`s |
| `` the constant `A` depends on itself: `A` uses `B`, which uses `A` `` | break the cycle |
| `an array length must be a constant ...` | use a literal or a `let` constant; for a run-time size, `alloc([]T, n)` or `[dyn]T` |
| `` `break` with a value only works in `loop` `` | `while` and `for` give no value: store it in a variable, or use `loop` |
| `` unknown label `'x`: no enclosing loop has it `` | a label names a loop around the `break` or `continue` |
| `mismatched types for `==`: [3]i64 and [2]i64` | `==` needs one type (or arrays, slices and `[dyn]` of one element type, or str and String) |
| `` this `wait until` can never end `` | it waits for a shared variable where nothing can change it |

## Known limitations

- **No floating point.**
- **Modules are simple**: a program is compiled whole (every module, every
  time); a module's files sit next to each other (no directories of
  modules, no `use a.b`); no glob imports, no re-exports (`pub use`), no
  private fields.
- **No generics** (growable arrays and `String` are built in) and **no
  closures**: functions are plain values with no captured state.
- **No printing** of structs, arrays or tagged unions; `<` and the other
  orderings compare integers only (`==` and `!=` compare any values).
- **Ranges have no step**: `for` counts up by one; use `while` for anything
  else. Labels go on loops only, not on blocks.
- **Array lengths in structs and enums are computed from integers**:
  literals, `let` constants, C-like enum variants, `.len` of constant arrays
  and strings. A struct constant's field (`[CONF.size]u8`) can't be one
  there, since those lengths are worked out before struct layouts; elsewhere
  it can.
- **Nested patterns** in `match` aren't supported; bind the value and match it
  in the arm.
- **No integer-to-enum conversion**, and no integer-to-`bool` conversion with `as`.
- **Views can't be stored** (no lifetime annotations): a pointer, slice or
  non-static str can't be a field, an element or a global, and a function
  returns a view only of what its one view parameter views. Store an index or
  an owner, or use a raw pointer in `unsafe` code (chapter 6).
- **The ownership rules are coarse in places**: the elements of one array are
  one place (`swap(&xs[i], &xs[j])` is an error: use a temporary), a view of
  a global owner can't be held across any call, `for` can't bind owning
  elements, and a view a function returns borrows all of its argument.
- **Leaks aren't compile errors**: an owner dropped without `free` is reported
  by `--leak-check` at exit. **`unsafe` code isn't checked** by the compiler;
  a checked build (`--checked`) checks it when it runs, except a pointer into
  a returned frame whose memory a later call's frame has taken over.
- **Interrupt handlers** exist only on bare metal. Under Linux, only `every`,
  and one per program.
- **The Linux register whitelist** is the kernel driver's; `wait change` there
  works only for `waitable` registers (the switches).
- **The mock is a register file**: no FIFOs, no device behaviour.
- **Bare metal on the board** replaces Linux until the next boot.

## Exercises

1. In the syntax example, work out why `total` is 201, and why `big` is the
   word it is. *(Hint: the `for i in 0..4` loop adds 6, and the `for c in "ab"`
   loop adds the bytes of the string, 97 and 98.)*
2. Take the sixteen-error program and fix the errors one at a time. Which
   fix removes more than one message? *(Hint: `n`.)*
3. Look up a register in `lib/board.kl` that you haven't used (say
   `Cache.info`), and read its fields on bare metal and print them.
