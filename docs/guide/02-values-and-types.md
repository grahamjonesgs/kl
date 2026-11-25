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

The integer types are `i8 i16 i32 i64 u8 u16 u32 u64`. There is no `usize`;
the one floating-point type, `f64`, is below. A literal may contain `_` anywhere after the first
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

## Floating point: f64

`f64` is Kl's one floating-point type: IEEE 754 double precision, C's
`double`. A float literal has a `.` with a digit after it, or an exponent:
`1.5`, `2.0`, `1e-3`, `2.5E10`, `1_000.25`. An integer literal never
becomes an f64, so write `2.0`, not `2`:

```kl
fn main() {
    let volts = 1023.0 * 3.3 / 4095.0;
    let half: f64 = 1.0 / 2.0;
    print(volts, " ", half, " ", 0.1 + 0.2, " ", 1e21, " ", 2.5e-7, "\n");
    print([1.0, 0.5], " ", Some(-0.0), "\n");
}
```
```text output
0.8243956043956043 0.5 0.30000000000000004 1000000000000000000000 0.00000025
[1.0, 0.5] Some(-0.0)
```

`print` writes the shortest text that reads back as the same f64 (Rust's
`{}`): never an exponent, and no `.0` on a whole number. Inside another
value it is written as Rust's `{:?}` writes it: with a `.0`, and with an
exponent below 1e-4 and from 1e16 (`1e-7`, `1.5e16`). NaN prints as `NaN`,
the infinities as `inf` and `-inf`. For a fixed number of places, `use fmt;`:
`fmt.fixed(&s, x, 2, 0)` appends `3.14` (Rust's `{:.2}`), and
`fmt.print_fixed(x, 2, 8)` prints it right-aligned in 8 characters. In
scientific notation, `fmt.sci(&s, x, 0)` appends the shortest digits with an
exponent, `1.2345e3` (Rust's `{:e}`), and `fmt.sci_fixed(&s, x, 2, 0)`
appends `1.23e3` (Rust's `{:.2e}`), each with its `print_` form too:

```kl
use fmt;

fn main() {
    let c = 299792458.0;
    fmt.print_sci(c, 0);
    print(" ");
    fmt.print_sci_fixed(c, 2, 0);
    print(" ");
    fmt.print_sci(1.5e-7, 10);
    print(" ");
    fmt.print_sci(0.0, 0);
    print("\n");
}
```
```text output
2.99792458e8 3.00e8     1.5e-7 0e0
```

Both round as `fmt.fixed` does, to nearest from the exact value, a tie to
the even digit (`fmt.sci_fixed(&s, 2.5, 0, 0)` is `2e0`, 3.5 is `4e0`).
To read one, `text.parse_float(s)` gives a `Result<f64, text.ParseError>`,
as Rust's `s.parse::<f64>()`.

```kl fail
fn main() {
    let x = 2.5;
    let y = x * 2;
}
```
```text error
error: expected f64, found an integer literal
```

`+ - * /` and `%` work as IEEE 754 says (`%` is C's `fmod`), and so do the
comparisons: NaN equals nothing, not even itself, every ordered comparison
with it is false, and `0.0 == -0.0`. `==` on structs, tuples and arrays
compares f64 fields that way too. Division by zero isn't a panic: it is an
infinity, or NaN for `0.0 / 0.0`. f64 has no `&`, `|`, `^`, shifts or `!`,
and `match` doesn't take float literals (compare in a guard instead).

`as` converts between integers and f64. To an f64, it rounds to the
nearest (`9007199254740993 as f64` is 9007199254740992: f64 has 53 bits of
mantissa). From an f64 it is Rust's: toward zero, saturating at the
integer type's limits, and NaN gives 0. `x as bool` isn't allowed: compare,
`x != 0.0`.

```kl
fn main() {
    let nan = 0.0 / 0.0;
    print(nan == nan, " ", nan != nan, " ", 1.0 / 0.0, " ", -7.5 % 2.0, "\n");
    print(2.9 as i64, " ", -2.9 as i64, " ", 300.0 as u8, " ", -1.0 as u8, " ", nan as i32, "\n");
    print(7 as f64 / 2.0, " ", u64.MAX as f64, "\n");
}
```
```text output
false true inf -1.5
2 -2 255 0 0
3.5 18446744073709552000
```

### Methods and constants

f64's methods are Rust's: `abs`, `sqrt`, `floor`, `ceil`, `round` (a half
away from zero), `trunc`, `fract`, `min`, `max`, `clamp`, `powi` (an integer
power), `powf`, `exp`, `ln`, `log10`, `log2`, `sin`, `cos`, `tan`, `asin`,
`acos`, `atan`, `atan2`, `hypot`, `signum`, `copysign`, `to_degrees`,
`to_radians`, `is_nan`, `is_finite`, `is_infinite`, `is_sign_negative`,
`is_sign_positive` and `to_bits` (its IEEE bits, a `u64`). The constants are
written after the type as Rust writes them after `::`, bit for bit Rust's:
all of `std::f64::consts` (`f64.PI`, `f64.TAU`, `f64.E`, `f64.SQRT_2`,
`f64.FRAC_1_SQRT_2`, `f64.FRAC_PI_2` to `f64.FRAC_PI_8`, `f64.FRAC_1_PI`,
`f64.FRAC_2_PI`, `f64.FRAC_2_SQRT_PI`, `f64.LN_2`, `f64.LN_10`,
`f64.LOG2_E`, `f64.LOG2_10`, `f64.LOG10_E`, `f64.LOG10_2`), and f64's own:
`f64.INFINITY`, `f64.NEG_INFINITY`, `f64.NAN`, `f64.MAX`, `f64.MIN`,
`f64.MIN_POSITIVE`, `f64.EPSILON`, and with Rust's integer types
`f64.MANTISSA_DIGITS` (53), `f64.DIGITS` (15) and `f64.RADIX` (2), u32s,
and `f64.MAX_EXP` (1024), `f64.MIN_EXP` (-1021), `f64.MAX_10_EXP` (308)
and `f64.MIN_10_EXP` (-307), i32s. `f64.from_bits(bits)` makes an f64 from
its bits. Each integer type has its limits the same way, `u8.MAX` and
`i64.MIN`.

```kl
fn main() {
    let x = 2.0;
    print(x.sqrt(), " ", (-2.5).round(), " ", 2.7.floor(), " ", 1.0.min(f64.NAN), "\n");
    print(3.0.hypot(4.0), " ", 1.0.atan2(1.0).to_degrees(), " ", 1.5.powi(2), "\n");
    print(f64.PI, " ", 1.0.to_bits(), " ", u8.MAX, " ", f64.NAN.is_nan(), "\n");
}
```
```text output
1.4142135623730951 -3 2 1
5 45 2.25
3.141592653589793 4607182418800017408 255 true
```

Those IEEE 754 defines exactly (the arithmetic, `sqrt`, `floor`, `ceil`,
`round`, `trunc`, `fract`, `abs`, `min`, `max`, `clamp`, `powi`, `signum`,
`copysign` and the conversions) give the same bits on the PC, under the
board's Linux and on bare metal. `sin`, `exp`, `ln`, `powf` and the other
transcendental ones call the C library (glibc on the PC, musl under the
board's Linux, picolibc on bare metal), which may differ in the last bit.
On one target they may also differ between optimisation levels: at `-O2`
LLVM computes a call on constants while compiling, with the PC's C
library, and at `-O0` the program calls its own. Print them to a few places (`fmt.print_fixed`) or compare with a tolerance
when that matters. A NaN that arithmetic made may also have different bits
(`to_bits`) on the PC and on KlaussCPU, as in Rust.

### What it costs on KlaussCPU

KlaussCPU has no FPU, so every f64 operation is a call of a software
routine: compiler-rt's for the arithmetic, comparisons and conversions, the
C library's for the methods. They are pure (no global state, no `errno`),
so `every` and `interrupt` handlers may use f64 freely. Measured on the
klausscc emulator (instructions, at -O2; the board takes several cycles
per instruction, so time them there with `cpu.cycle()`):

| operation | instructions |
|---|---|
| `a + b`, `a - b` | about 60 |
| `a * b` | about 70 |
| `a / b` | about 115 |
| `a < b` | about 15 |
| `n as f64` | about 15 |
| `x as u64` | about 60 |
| `x.sqrt()` | about 870 |
| `x.sin()` | about 1600 |
| `format(x)` (shortest digits) | about 3500 |
| `fmt.fixed(&s, x, 2, 0)` | about 750 |
| `fmt.sci(&s, x, 0)` (shortest digits) | about 3500 |
| `text.parse_float("3.14159")` | about 1100 |

(An integer add is one instruction; appending an integer to a String
about 700.)

So a sensor reading turned into volts and degrees with a few multiplies, a
`ln` and an `atan2` takes a few thousand instructions, tens of
microseconds: fine at hundreds of readings a second, but not in a loop that
must react within a microsecond. Integers (fixed point, millivolts) stay
the cheaper choice where they are enough. tools/float_cost.kl measures
these on the board itself.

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
- Tuples can't cross to C (chapter 15): declare a struct instead.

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
global, it must be `shared` (chapter 18).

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
