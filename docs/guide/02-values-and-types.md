# 2. Values and types

## Integers and literals

```kl
fn main() {
    let a: u8 = 200;
    let b = 1_000_000;       // no type given, and nothing to infer from: i64
    let c = 0xFF;            // hex
    let d = 0b1010;          // binary
    let e = 0o17;            // octal
    let f: u16 = 0xBEEF;
    print(a, " ", b, " ", c, " ", d, " ", e, " ", f, "\n");
}
```
```text output
200 1000000 255 10 15 48879
```

The integer types are `i8 i16 i32 i64 u8 u16 u32 u64`. There is no `usize`
and no floating point. A literal may contain `_` anywhere after the first
digit, and takes the type its context expects (here `u8`, `u16`); where
nothing says, it is an `i64`. A literal that doesn't fit its type is an
error:

```kl fail
fn main() {
    let x: u8 = 256;
}
```
```text error
error: literal 256 is out of range for u8 (0..=255)
```

A character literal such as `'A'` is a `u8`. These escapes work in character
and string literals: `\n \t \r \0 \\ \' \" \xNN`. Printing a `u8` gives a
number, not a character:

```kl
fn main() {
    print('A', " ", '\n' as i32, " ", '\x41' == 'A', "\n");
}
```
```text output
65 10 true
```

## bool

`bool` is `true` or `false`. `print` writes it as a word. `&&` and `||` short
circuit. `&`, `|` and `^` also work on bools, and do not short-circuit. `!`
is logical on a bool and bitwise on an integer:

```kl
fn main() {
    print(!true, " ", !5, " ", true ^ true, " ", 6 & 3, " ", 6 | 3, "\n");
}
```
```text output
false -6 false 2 7
```

## No implicit conversions

Both operands of an operator must have the same type, and there is no
automatic widening, even to a bigger type:

```kl fail
fn main() {
    let a: i32 = 1;
    let b: i64 = 2;
    let c = a + b;
}
```
```text error
error: mismatched types for `+`: i32 and i64 (convert one with `as`)
```

Convert with `as`. It truncates, or sign- or zero-extends, as C would, and
it converts a `bool` to an integer, an integer to a `bool` (`n as bool` is
`n != 0`) and an integer to a C-like enum (below).

```kl
fn main() {
    let a: i32 = -1;
    let b: i64 = 2;
    let c = a as i64 + b;
    print(c, " ", -1 as u32, " ", 300 as u8, " ", 255 as i8, " ", true as u8, "\n");
}
```
```text output
1 4294967295 44 -1 1
```

The one exception to "same type" is the shift amount, which may be any
integer type. Unary `-` works on signed integers only, and comparisons
can't be chained (`a < b < c` is an error; use `&&`).

### Integers to bools and enums

`n as bool` is `true` for any integer but 0. `n as E` makes a C-like enum
(chapter 7) from an integer of any type: the variant whose value is `n`.
When no variant has that value, the program panics, in every build, so an
enum never holds a value that is no variant's. `E.from_int(n)` is the form
that doesn't panic: it gives an `Option<E>` (chapter 9), `None` when no
variant fits. Every C-like enum has `from_int`.

```kl exit=101
enum Color: u8 { Red, Green = 5, Blue }

fn main() {
    let n: i64 = 6;
    print(n as Color, " ", 5 as bool, " ", 0 as bool, "\n");
    print(Color.from_int(5), " ", Color.from_int(7), "\n");
    let raw: u8 = 99;
    match Color.from_int(raw) {
        Some(c) => print("a color: ", c, "\n"),
        None => print(raw, " is no color\n"),
    }
    let bad: i64 = 256;
    print(bad as Color, "\n");
}
```
```text output
Blue true false
Some(Green) None
99 is no color
```
```text stderr
panic at
256 is no variant of Color (`as Color`)
```

The checks are cheap: `as` becomes a `match` on the integer's value. A
variant's value the integer's type can't hold (say 300 from a `u8`) is never
the answer.

## Arithmetic wraps

There is no overflow trap. Arithmetic wraps around, as in two's complement:

```kl
fn main() {
    let a: u8 = 250;
    let b = a + 10;                  // wraps
    let c: i8 = 127;
    let d = c + 1;
    print(b, " ", d, "\n");
    let min: i8 = -128;
    print(min / -1, " ", min % -1, "\n");   // MIN / -1 wraps to MIN
    let one: u32 = 1;
    print(one << 31, " ", one << 33, "\n");   // shift amounts are taken modulo the width
    print(-8 >> 1, " ", 0xF0 as u8 >> 4, "\n");   // arithmetic for signed, logical for unsigned
}
```
```text output
4 -128
-128 0
2147483648 2
-4 15
```

Division and remainder by zero are not wrapped; they panic. A panic prints a
message with the source position on stderr and exits with status 101:

```kl exit=101
fn main() {
    var d = 0;
    print("before\n");
    print(10 / d, "\n");
}
```
```text output
before
```
```text stderr
panic at
attempt to divide by zero
```

## let and var

`let` declares an immutable variable and `var` a mutable one. An initial
value is required; the type is optional for both. Shadowing is allowed, and a
shadowing `let` may have a different type.

```kl
fn main() {
    let x = 5;
    var total: u16 = 0;
    total += 300;
    total *= 300;                // wraps in 16 bits
    let x = x * 2;               // a new x
    { let x = "inner"; print(x, "\n"); }
    print(x, " ", total, "\n");
}
```
```text output
inner
10 24464
```

The compound assignments are `+= -= *= /= %= &= |= ^= <<= >>=`. Assigning to a
`let` is an error that points to the declaration:

```kl fail
fn main() {
    let n = 1;
    n = 2;
}
```
```text error
error: cannot assign to `n`, which is not declared with `var`
note: `n` is declared here; use `var` to make it mutable
```

Parameters are immutable too.

## Tuples

A tuple holds a few values of any types side by side, without declaring a
struct: `(1, "one")` is a `(i64, str)`. Its elements are `t.0`, `t.1`, and
so on. `let (a, b) = t;` takes one apart (any pattern works there, chapter
7), and a function returns several values in one:

```kl
fn divmod(a: i64, b: i64) -> (i64, i64) {
    (a / b, a % b)
}

fn main() {
    let (q, r) = divmod(17, 5);
    print(q, " ", r, "\n");
    var t = (1, (true, 'x'));
    t.1.0 = false;
    t.0 += 1;
    print(t, " ", t.1.1, " ", t == (2, (false, 'x')), "\n");
    let one = (7,);
    let pair: (u8, str) = (200, "max");
    print(one, " ", pair, "\n");
}
```
```text output
3 2
(2, (false, 120)) 120 true
(7,) (200, "max")
```

- `(x,)` is a tuple of one (the comma makes it one; `(x)` is just `x`), and
  `()` the unit value of chapter 4; a tuple can't hold `()`.
- `==` and `!=` compare tuples element by element; `print` writes them as
  above, strings inside quoted (chapter 5).
- A tuple holding something that owns memory (a String, a `box`) owns it
  too, and moves; one holding a view (a `str`, a `*T`) is a view, which lives
  only in locals, parameters and temporaries. Chapter 6 says what that
  means; one tuple can't hold both.
- Tuples can't cross to C (chapter 13): declare a struct instead.

## Top-level let and var

A `let` or `var` outside any function is a global. Its initial value must be
a constant the compiler can work out: literals, `null`, `[]`, enum variants,
function names, other top-level `let` constants, integer arithmetic,
comparisons and casts of them, and arrays and structs of them.

```kl
let LIMIT: u8 = 200;
let SIZE = 4 * 16;
var counter = 0;

fn bump() {
    counter += 1;
}

fn main() {
    bump();
    bump();
    print(LIMIT, " ", SIZE, " ", counter, "\n");
}
```
```text output
200 64 2
```

A global `let` can't be changed or have its address taken. A local variable
of the same name hides a global. When a handler and the main program share a
global, it must be `shared` (chapter 16).

### Constants built from constants

A top-level `let` is a **constant**: the compiler works out its value, so
other initial values may use it. The order of the declarations doesn't
matter. Struct and array constants work too, and so do `.len`, indexing and
fields of them:

```kl
struct Point { x: i64, y: i64 }

let ROWS = COLS / 2;                 // COLS comes later: that's fine
let COLS = 8;
let CELLS = ROWS * COLS;
let ORIGIN = Point { x: COLS, y: -ROWS };
let STEPS = [1, ROWS, CELLS];
let NAME = "grid";
let LAST = STEPS[STEPS.len - 1] + NAME.len;

var cursor = ORIGIN;                 // a var may start from constants

fn main() {
    cursor.x += 1;
    print(ROWS, " ", CELLS, " ", ORIGIN.y, " ", cursor.x, " ", LAST, "\n");
}
```
```text output
4 32 -4 9 36
```

Constants also give array lengths their size: `var buf: [CELLS]u8 = [0;
CELLS];` (chapter 5).

A constant can't depend on itself, directly or through others. The error
names the whole cycle:

```kl fail
let A = B + 1;
let B = C * 2;
let C = A;

fn main() {}
```
```text error
error: the constant `A` depends on itself: `A` uses `B`, which uses `C`, which uses `A`
```

Only `let` constants are compile-time values. A `var` can change while the
program runs, so an initial value can't use one; set it in `main` instead:

```kl fail
var start = 10;
var limit = start * 2;

fn main() {}
```
```text error
error: `start` is a `var`, so its value isn't known when the program is compiled
note: only `let` constants are compile-time values; make `start` a `let`, or set this in `main`
```

A function call isn't a constant either, even of a function that always
returns the same value.

## Comments

`//` to the end of the line, `///` for a documentation comment (treated like
any other comment), and `/* ... */`, which nests.

```kl
/// The answer.
fn answer() -> i32 { 42 }

fn main() {
    /* a /* nested */ comment */
    print(answer(), "\n");   // prints 42
}
```
```text output
42
```

## Exercises

1. Write a function that takes a `u8` and returns the number of its set bits,
   using only `&`, `>>` and a loop. Test it with 0, 1, 255 and 170.
   *(Hint: chapter 3 introduces `while`; `x & 1` is the lowest bit.)*
2. What does `200u8 + 100` give, and what does `(200 as u16) + 100` give?
   Predict it, then check with a program. *(Hint: Kl has no `200u8` suffix.
   Use a typed `let`.)*
3. Make a global `var ticks: u32 = 0;`, increment it in a function, and print
   it from `main`. Then try initialising a second global from the first and
   read the error. Change `ticks` to a `let` (and drop the increment): what
   happens now?
