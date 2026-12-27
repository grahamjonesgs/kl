# 21. Reference

A compact summary. The chapters have the explanations.

## Syntax at a glance

This program uses most of the syntax once. It is compiled and run like every
other example.

```kl
use board;                                   // lib/board.kl's devices
use display.{bcd};                           // a module's item, brought in

struct Point { x: i32, y: i32 }              // a struct
impl Point {                                 // methods (chapter 8)
    fn new(x: i32, y: i32) -> Self { Self { x: x, y: y } }   // Point.new(1, 2)
    fn sum(self) -> i32 { self.x + self.y }  // p.sum(): self is a *const Point
    fn shift(var self, d: i32) { self.x += d; }   // var self: a *Point
}
trait Twice { fn twice(self) -> i32; }       // a trait (chapter 11)
impl Twice for Point {                       // its implementation for a type
    fn twice(self) -> i32 { 2 * self.sum() }
}
#[repr(C, packed)]                           // an attribute (chapter 17)
struct Wire { tag: u8, len: u32 }            // a packed struct: 5 bytes
enum Dir { North, East }                     // a C-like enum
enum Shape { Circle(i64), Empty }            // a tagged union

let LIMIT: u8 = 200;                         // a global constant
let SIZE = LIMIT as i64 / 50;                // a constant from a constant: 4
var calls = 0;                               // a global variable
shared var ticks: u32 = 0;                   // shared with a handler
device Gadget at 0xF009_0000 {               // your own device (`linux`: see ch. 17)
    reg ctl : RW u8 @ 0x00 linux { on: bit 0 }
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
extern fn labs(x: i64) -> i64;               // a C function (chapter 16)
export fn kl_half(x: i64) -> i64 { x / 2 }   // C can call it by name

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
    defer calls += 1;                        // run at the end of the block
    h.x = p.x + p.y;
    var names: [dyn]str = [];                // a growable array
    append(&names, "a", "b");
    var s: String = [];                      // a string builder
    append(&s, "n=", names.len);             // h, names, s: dropped at the end
    Gadget.ctl.on = true;                    // a register field
    Board.leds ^= 1;                         // a register
    Seg7.all = bcd(42) | display.SEG_A as u32; // display's items
    let fresh = wait change Board.switches within 10 ms else { 0 };
    let safe = critical { ticks };           // interrupts off
    calls += 1;
    print(big, " ", d, " ", total, " ", area(Shape.Circle(2)), " ", apply(twice, 4), "\n");
    print(s, " ", h.x, " ", zeros[3], " ", fresh, " ", safe <= ticks.load(), " ", LIMIT, "\n");
    print(first, " ", s == "n=2", " ", zeros == [0, 0, 0, 0], "\n");   // == by content
    print(unsafe { labs(-7) }, " ", kl_half(9), "\n");   // calling C needs unsafe
    var q = Point.new(3, 4);                 // an associated function
    q.shift(1);                              // a method: Point.shift(&q, 1)
    print(q.sum(), " ", Point.new(1, 1).sum(), " ", q.twice(), "\n");
    let before = ticks.fetch_add(1);         // an atomic add (chapter 19)
    print(size_of(Wire), " ", ticks.load() > before, "\n");   // a layout query
}
```
```text output
big East 201 12 8
n=2 3 0 0 true 200
4 true true
7 4
8 2 16
5 true
```

## Lexical

- **Comments**: `// ...`, `/* ... */` (nests); `/// ...` documents the item
  below it and `//! ...` at a file's top its module (Markdown; `klc doc`,
  chapter 13), and to the compiler they are ordinary comments.
- **Names**: letters, digits and `_`, not starting with a digit.
- **Integer literals**: `42`, `1_000`, `0xFF`, `0b1010`, `0o17`. Type from context
  (an integer type: never `f64`), else `i64`.
- **Float literals**: `1.5`, `2.0`, `1e-3`, `2.5E10`, `1_000.25`: a `.` with
  a digit after it, or an exponent, or both; always `f64`. No suffixes, no
  `1.` (a method or range may follow); `t.0.1` is two tuple fields.
- **Characters**: `'A'` is a `u8`. **Strings**: `"text"`, which may span lines.
  Escapes `\n \t \r \0 \\ \' \" \xNN`.
- **Labels and lifetimes**: `'outer`, a quote and a name with no closing
  quote (`'a'` is a character, `'a` a label or a lifetime, by where it is
  written: the two never meet, so a loop of a function with `'a` may be
  labelled `'a`).
- **Keywords**: `fn let var if else while loop for in break continue return
  struct enum match as true false defer null const box unsafe` (`unsafe
  fn` too).
- **Contextual words**, ordinary names elsewhere: `use pub device reg interrupt
  shared queue every critical wait until change from within ms s task run ack at when keeps consuming trigger shadowed
  linux waitable R W RW bit bits`, `raw` after `*` or `[]` in a type,
  `dyn` in `[dyn]T` and before a trait's name in a type (a trait object;
  `dyn` followed by `where` is a type named `dyn`),
  `extern`, `export` and `test` before `fn`, `extern` before `let` and `var`, and `impl` before a type's
  name.
- **`Some`, `None`, `Ok`, `Err`**: the variants of `Option` and `Result`,
  written bare; they can name no function, type, global, local, parameter
  or module (a variant, field or method may take them: those are written
  qualified). `Option` and `Result` are built-in types, and name no type,
  global or module of yours either. `Range` and `RangeInclusive` name the
  range types, unless the program declares a type of that name (as Rust's
  aren't in its prelude); `a..b` is a `Range` all the same.
- **`self` and `Self`**: `self` is a method's receiver, `Self` the type of
  the `impl` block it is in; neither can name anything else (a variable,
  parameter, function, type, field, variant or method).
  (`as` also follows a field's bits.)
- **Built-in functions**: `print format alloc free append panic take swap
  clone assert assert_eq assert_ne size_of align_of offset_of`. They can't
  be redefined or used as values (the last three since milestone H: a
  program's function of one of those names must be renamed).

## Types

| Type | Meaning |
|---|---|
| `i8 i16 i32 i64 u8 u16 u32 u64` | integers; arithmetic wraps; `u8.MAX`, `i64.MIN` their limits |
| `f64` | IEEE 754 double precision (C's `double`); software floating point on KlaussCPU; Rust's methods and constants (`x.sqrt()`, `f64.PI`, all of `std::f64::consts`, `f64.EPSILON`, `f64.DIGITS`: a u32), chapter 2 |
| `bool` | `true`, `false` |
| `str` | read-only byte slice; literals |
| `[N]T` | fixed array, a value (N is a constant expression: literals, `let` constants, arithmetic) |
| `[]T` | slice: pointer and length, a view |
| `[]const T` | read-only slice: reads only; a `[]T` converts to it |
| `[dyn]T` | growable array on the heap; an owner: moves |
| `String` | growable string builder (`[dyn]u8` that formats, with a `[dyn]u8`'s methods); bytes: Kl doesn't promise UTF-8; an owner: moves |
| `*T` | pointer; `null`; a view |
| `*const T` | read-only pointer; a `*T` converts to it |
| `box T` | the owner of a `T` on the heap (`alloc(T)`); `null`; moves |
| `box []T` | the owner of a slice on the heap (`alloc([]T, n)`); moves |
| `*raw T`, `[]raw T` | raw pointer and slice: not tracked, may be stored anywhere; followed only in `unsafe`. `p as *raw U` changes a raw pointer's type; `p[a..b]` (in `unsafe`) is the raw slice of p's elements a to b (chapter 16) |
| `fn(A, B) -> R` | function value; `null` allowed |
| `box dyn Tr` | a trait object: the owner of a value of some type that implements `Tr`, and its table of `Tr`'s methods; `box e` of a `box S` converts to it; moves; `null`; `==` by address; 16 bytes (chapter 11) |
| `*dyn Tr`, `*const dyn Tr` | a view of such a value (writable, read-only); a `*S` and a box lend one; never stored (chapter 11) |
| a closure's | `{closure@main.kl:12:15}`: each closure expression has its own, never written; `Copy` when its captures are; never compared or printed; a view (a *view closure*) when it captures a view (chapter 7) |
| `Option<T>` | `Some(x)` or `None` (chapter 9); an owner if T is one, a view if T is one |
| `Result<T, E>` | `Ok(x)` or `Err(e)`; an owner if T or E is one, a view if T or E is one (not both) |
| `(A, B)`, `(A,)` | a tuple: `(1, "a")`, its elements `t.0`, `t.1`; an owner if it holds one, a view if it holds one (not both); not across C (chapter 2) |
| `Range<T>`, `RangeInclusive<T>` | a range of integers (T an integer type): `a..b`, `a..=b`; plain data, copied; a `Range`'s fields `start` and `end`, a `RangeInclusive`'s methods `start()` and `end()`; printed `0..10`; not across C (chapter 3) |
| `struct`, `enum` | your own; enums are C-like or tagged unions |
| `union` | a C union, `union U { a: i32, f: f64 }`: every field at offset 0, plain data; a literal names one field, reading one is `unsafe`, writing one isn't; no `==`; printed `U { .. }` (chapter 16) |
| `()` | the unit type, of a function without `-> R`; its one value is `()`. A result, a local's type, or in `Option`/`Result` (`Result<(), E>`, `Ok(())`); never a field, element, pointer target, parameter or global (chapter 4) |
| `!` | only as a function's result: the function never returns (`-> !`, `os.exit`); a call of one fits any type |
| `uN` (registers only) | an N-bit register or field value |

A `[]T` or `*T` converts to `[]const T` or `*const T` (an argument, a
result, an assignment, `==`), and never back. A `str` converts to `[]const
u8` (and a String lends one); `b as str` views a `[]u8` or `[]const u8` as
a str, borrowing them (read-only) as the slice did. A slice of, or `&` of,
read-only data (a `let`, a parameter, or anything reached through a `const`
view) is `const`. What an owner holds (a box's value, a `[dyn]` array's
elements) is as writable as the place holding the owner. Chapter 5,
"Read-only views".

`dyn Tr` is written only directly behind `box`, `*` or `*const`; its
trait is written as a bound is (`dyn Sink<i64>`, `dyn Iterator<Item =
u8>`, `dyn Fn(i64) -> bool`), every associated type bound; `dyn A + B` is
refused. The conversion to a trait object happens where one is expected
and by `as`, never inferring a type parameter; a closure under `box` takes
its signature from an expected `box dyn Fn(..)`. `box e` evaluates `e`,
then allocates: a prefix operator, as `-` and `&` (`box x.f()` boxes the
call, `box |x| x + 1` the whole closure).

**Owners** (`box T`, `box []T`, `[dyn]T`, String, and structs, enums and
arrays holding one) move on `let`, assignment, passing and returning; an
owner lends a view where one is expected (`box T` as `*T`, `[dyn]T` as
`[]T`, String as `str`). **Views** (`*T`, `[]T`, their `const` forms, `str`)
live only in parameters, locals and temporaries (a str stored elsewhere must
be static); while one is in use, what it views can't be grown, freed, moved
or written by anything else. A view argument of a place is only reserved
(read-only) until its call, so later arguments may read the place
(two-phase); one made through another view (a call's result, a view
variable) keeps what it views in use, writable, until the call (through a
call's result, all of what the call was given), so later arguments may
read that only through the same view. A function
returns a view only when exactly one parameter is a view. Chapter 6. An `Option`, `Result` or tuple holding
an owner is an owner, and one holding a view is a view (chapters 2 and 9).
A tuple's views are apart, as a call's view arguments are: two of one
place, one of them writable, are refused where the tuple is made (or an
element is given a view). A block's local keeps its storage for the
whole function (klc gives each local its own slot and emits no lifetime
markers): a view of a local that owns nothing (an `i64`, a `[4]u8`) may be
used after the block ends, as Rust's doesn't allow; one whose local is
dropped at the block's end (a String, a `[dyn]`, a type with a `Drop`) is
refused there.

`as` converts between integer types (truncating, or sign- or
zero-extending), a `bool` or a C-like enum to an integer, an integer to a
`bool` (`n != 0`), and an integer to a C-like enum: `n as E` panics when no
variant has the value n, and `E.from_int(n)` gives an `Option<E>` instead.
Between integers and `f64`: to f64 rounding to the nearest, from f64
toward zero, saturating at the integer type's limits, NaN to 0 (Rust's).
Not `f64` to `bool`, nor `bool` or an enum to `f64` (go through an
integer).

## Operators

From the tightest to the loosest. Binary operators associate to the left.

| Operators | |
|---|---|
| `-` `!` `&` `*` (unary) | negate (signed integers and f64), not, address of, dereference |
| `as` | conversion between integer types, between integers and f64, bool and C-like enum to integer, integer to bool and to C-like enum (checked) |
| `*` `/` `%` | |
| `+` `-` | |
| `<<` `>>` | arithmetic shift for signed, logical for unsigned |
| `&` | bitwise and (also on bools, no short circuit) |
| `^` | bitwise xor |
| `\|` | bitwise or |
| `==` `!=` `<` `<=` `>` `>=` | not chainable; `==` and `!=` on any values but unions (strings, arrays, slices, structs, tuples and tagged unions by content, pointers and function values by address, f64 by IEEE: NaN equals nothing, `0.0 == -0.0`); the others on integers, `bool` (`false < true`) and f64 (false with a NaN), on strings and slices and arrays of integers in lexicographic order (the first differing element decides, by its type: bytes unsigned, other integers by their own signedness; then the length), and on structs and enums that `derive` or implement `PartialOrd` (chapter 11); a user `impl PartialEq` or `PartialOrd` is what `==` and `<` call |
| `&&` | short circuit |
| `\|\|` | short circuit |
| `..` `..=` | a range value, `a..b` (`Range<T>`) or `a..=b` (`RangeInclusive<T>`), both ends needed; not chainable (chapter 3) |

On klc's number types the operators are the machine's; on a type of yours
`+ - * / % & | ^ << >>`, unary `-` and `!`, the assignments and `a[i]` call
the traits of `ops` (chapter 12), and a `Fixed` (`use fixed;`) is a Q16.16
number built on them. `==` and the orderings never take them.

Assignment is a statement: `=` and `+= -= *= /= %= &= |= ^= <<= >>=`. The right
side is evaluated first. Postfix: `.field`, `.0` (a tuple's element), `[i]`, `[a..b]`, `[a..=b]`,
`f(x)`, `x.method(...)`, `.len`, `.cap`, `.trigger()`, `x?` (an `Option`'s
or `Result`'s value; on `None` or `Err` the function returns it). `as` also makes raw pointers: `p as
*raw T` from a view or owner, `p as *raw U` from another raw pointer, and
back to a view or owner in `unsafe`.

## Statements and expressions

```text
let x [: T] = e;            var x [: T] = e;           place = e;   place op= e;
if c { } [else if c { }] [else { }]       ['l:] while c { }      ['l:] loop { }
['l:] for i in a..b { }     ['l:] for i in a..=b { }   ['l:] for x in xs { }
['l:] for i in (a..b).rev().step_by(k) { }             ['l:] for (a, b) in pairs { }   (any pattern matching every element)
['l:] for i in r { }        ['l:] for i in r.rev().step_by(k) { }                  (r a range value)
['l:] for x in it { }       ['l:] for x in &it { }     ['l:] for x in b { }     (an iterator, moved in; a writable view of one; a box of one)
'l: { ... break 'l e; ... }                            (a labelled block: `break 'l e` leaves it with e)
break ['l] [e];             continue ['l];             return [e];
match e { pattern [if guard] => body, ... }
if let pattern = e { } [else ...]          ['l:] while let pattern = e { }
let|var pattern [: T] = e else { diverging };          (binds the pattern's names after it)
let|var pattern [: T] = e;  (a pattern that matches every value: `let (a, b) = pair;`)
defer stmt;                 { block }                  critical { block }       unsafe { block }
wait until cond;            wait change REG [from OLD] [within T ms|s [else { ... }]]   (no `else`: an Option)
wait QUEUE [within T ms|s [else { ... }]]               (no `else`: an Option)
wait N ms;                  wait N s;                  (N: any integer expression)
task NAME { ... }           (at the top level)          run a, m.b;   run;   (every task)
```

Patterns, nesting to any depth: `_`, a name, an integer or character
literal (`-1`, `'a'`, `u8.MAX`), a range of them (`1..=9`, `'a'..='z'`,
`0..10`, `10..`, `..=-1`, `..0`), `true`/`false`, a string literal (`"on"`,
for a str or String), `()`, `Enum.Variant`, `Enum.Variant(p, q)`,
`m.Enum.Variant`, `Some(p)`, `None`, `Ok(p)`, `Err(p)`, a struct `Name { a,
b: p, .. }` (`..` ignores the fields not named), a tuple `(p, q)`; `..`
among a tuple's or variant's patterns for the values not matched (`(a,
..)`, `V(x, .., z)`, `Some(..)`, once each); `name @ p` (the value bound
when p matches; out of an owned place, an owner's p binds no owner part);
alternatives with `|`, at the top or inside (binding no names). `match`
works on integers, bools, enums, structs, tuples and strings;
exhaustiveness and unreachable patterns and alternatives are checked at
every depth, integers by their ranges (literals and ranges covering a
type need no `_`; what is missing is shown as `6..=u8.MAX`), strings
needing a catch-all (a match too complex to check, past a million steps,
is an error). Ranges sharing an end (`0..=10`, `10..=20`) get a warning.

**Closures** (chapter 7):

```text
primary  += [ "move" ] ( "|" [ cparam { "," cparam } [ "," ] ] "|" | "||" ) cbody
cparam    = PATTERN [ ":" TYPE ]                      (a pattern matching every value)
cbody     = EXPR | "->" TYPE BLOCK
```

A closure starts where an operand does (`a || b` is still `or`), but not
right after `break` or `continue`: there `|` and `||` are operators, and a
closure as `break`'s value is parenthesized, `break (|x| x)`. `move` is a
word only before `|` or `||`, and not in a file where something else named
`move` is a value. A closure's body takes everything to the next `,`,
`)`, `]`, `}` or `;`; `return` and `?` in it leave the closure, and
`break` and `continue` can't leave a loop outside it.

`if`, `match`, blocks, `critical`, `unsafe` and `loop` (with `break VALUE`) are
expressions. A block's value is its last expression without `;`. `'l` is a
label; `break 'l` and `continue 'l` reach the loop it names, `break 'l v`
also a labelled block (an unlabelled `break` never leaves a block).

## Items

```text
fn name(a: T, ...) [-> R] { }            struct Name { f: T, pub g: T, ... }     (R may be `()`, or `!`: never returns)
enum Name [: int] { A, B = 3, C(T, U) }   let|var NAME [: T] = const;   (may use `let` constants)
shared var NAME: T = const;               use NAME;   use NAME.{a, b};
shared queue NAME: [N]T;
pub fn ...   pub struct ...   pub enum ...   pub let|var ...   pub shared var ...   (visible to other modules)
extern fn name(a: T, ...) [-> R];         export fn name(a: T, ...) [-> R] { }   (C interop; also pub)
extern let|var NAME: T;                   (a C global: every use is `unsafe`; also pub)
union Name { f: T, ... }                  (a C union: chapter 16; `union` is a word only before a name; also pub)
struct Name { f: T bits N, _: T bits N }  (C bitfields in a struct or union: chapter 16)
unsafe fn name(a: T, ...) [-> R] { }      (called only from `unsafe` code; its body is `unsafe`; also pub)
impl Type { [pub] [unsafe] fn ...  ... }  (functions of a struct or enum of this module: below)
fn name<T: B + B, U>(...) { }             struct Name<T, U> { }   enum Name<T>[: int] { }   (generics: below)
struct Name<'a> { f: str, v: []const T }  enum Name<'a> { W(str) }   (a view struct or enum: chapter 6; below)
fn name<'a, 'b: 'a>(x: str<'a>, p: *'b const T) -> str<'a> { }   (named lifetimes: appendix A; below)
impl<T: B, U> Name<T, U> { ... }          (an `impl` of a generic type, for all of it)
trait Name [: B + B] { fn ...; fn ... { } }   impl Trait for Type { fn ... }   #[derive(PartialOrd, Ord)]   (traits: below)
test fn name() [-> Result<(), E>] { }     (a test: checked always, built and run only by `klc test`; chapter 15)
device Name at ADDR { reg r : MODE [T] @ OFF [attrs] [{ fields }] interrupt s = N [ack Dev.reg = V]; }
[pub] device type T { reg ...; }          device Name: T at ADDR;   device Name: T at ADDR { interrupt ...; }
interrupt Dev.source { }   (bare metal)   every N ms|s { }   (any number; due at once: declaration order)
```

## Methods

Chapter 8.

```text
impl Point {                               a struct's or enum's functions, in its own module; several blocks are fine
    fn new(x: i32) -> Self { }             an associated function: Point.new(1); Self is Point
    fn len(self) -> i32 { }                self: a *const Point;  p.len() passes &p (or p, if p is a view)
    fn bump(var self) { }                  var self: a *Point;    p.bump() passes &p, which must be writable
    fn into(self: Self) -> i32 { }         self: Self: a Point;   p.into() passes p (a copy, or a move)
    pub fn ...   unsafe fn ...             pub: other modules may call it;  unsafe: only in `unsafe` code
}
Point.len                                  the method as a function value, fn(*const Point) -> i32
Point.len(&p)                              a call with every argument written
m.Point.new(1)   p.len()                   another module's type: its pub functions and methods
```

- A receiver is lent or moved as the explicit argument would be: the borrow
  and ownership rules, the one-input rule and two-phase borrows apply to it
  unchanged. On a view the method gets the view (or `*view` for `self:
  Self`), a box (or a view of one) lends its value, a raw pointer works
  only in `unsafe` (`*r` for `self: Self`). A temporary (a call's result, a
  literal, a register field) is kept for a `self` call; `var self` needs a
  place, as `&` does, and an `if`, `match` or block value that owns memory
  can't be viewed (it would move the owner into the temporary).
- No two functions of one type may have one name, nor a function one of its enum's variants'. A method can have
  a private field's that can't be called: `x.f` is the field, `x.f(...)` the method (chapter 13, for a `T` too).
- No inherent methods of your own on built-in types (`str`, slices,
  `[dyn]T`, String, integers, `Option`, `Result`; the last two have
  built-in ones; a trait's methods can be implemented for them, below),
  no `impl Type { }` of another module's type; an `impl` of a generic
  type is written for all of it (`impl<T> Stack<T>`).
- What `x.y` means, in order: a used module's item (`m.y`); a field or
  method of local `x`'s value; a variant or function of enum `x`; a function
  of struct `x`; a register of device `x`; a field or method of global `x`'s
  value; a method or associated function of trait or type parameter `x`;
  else a field or method of the value of the expression `x`. In a call, a
  method if `y` is one, else the function value in field `y`; a method of
  a trait comes after both (the order of `x.m()`: the type's own `impl`,
  a function-typed field, the traits the file sees).
- A method nothing calls (or refers to) isn't compiled into the program; it
  is still checked.

## Generics

```text
generics   = "<" { lparam "," } gparam { "," gparam } [ "," ] ">"  |  "<" lparam { "," lparam } [ "," ] ">"
lparam     = LIFETIME [ ":" LIFETIME { "+" LIFETIME } ]          (lifetimes first)
gparam     = NAME [ ":" ( BOUND | LIFETIME ) { "+" ( BOUND | LIFETIME ) } ]   (`T: 'a` is ignored)
fn_decl    = ... "fn" NAME [ generics ] "(" ...
struct     = "struct" NAME [ marked ] "{" ...
enum       = "enum" NAME [ marked ] [ ":" TYPE ] "{" ...
marked     = generics | "<" LIFETIME [ "," LIFETIME ] { "," gparam } [ "," ] ">"     (the view mark: one lifetime, or two, first; milestones V-b, LT1b-2)
impl       = "impl" [ generics ] NAME [ "<" ( LIFETIME | NAME ) { "," NAME } ">" ] "{" ... "}"
type      += "*" LIFETIME [ "const" ] TYPE  |  "[]" LIFETIME [ "const" ] TYPE  |  "str" "<" LIFETIME ">"
           | NAME "<" LIFETIME { "," TYPE } ">"  |  "dyn" BOUND "+" LIFETIME      (outside a cast; `+ 'a` only at the top of a parameter or result)
LIFETIME   = "'" NAME  |  "'static"  |  "'_"
postfix   += "." "<" TYPE { "," TYPE } ">"       (explicit type arguments)
```

- A generic body is checked once, against its type parameters' bounds;
  each list of type arguments the program uses compiles an instance (the
  body with the types filled in). A bound is a trait (with arguments and bindings if it has them, chapter 11): the prelude's
  `Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Debug`,
  `Display` (their operations and which types have each are in chapter 10
  and on `klc doc`'s built-ins page), or any trait the file sees, a
  module's as `m.Shape`. A bound can't be `Drop`, a struct, a module or a
  type parameter (a local, a parameter, a field or an enum variant may be
  called `Copy` or `Ord`; a type, trait or function may not).
- Type arguments are found from a call's arguments, then the type its
  result must have, then the arguments that need a type to be told; or
  written: `max.<i64>(a, b)`, `Stack.<i64>.new()`, `Tree.<i64>.Leaf`,
  `x.map.<String>(f)` (all of them, or none). Rust's `::<` is `.<`.
- A type argument is a type that can be stored: no view (`str`, `*T`,
  `[]T`), `()` or `!`; but a *closure-held view* (a view closure, or an
  instance, tuple, `Option` or `Result` every view of which is inside a
  closure) may be given to a parameter that *admits views* (milestone V-a,
  chapter 10): every mention of it is in a carrier position (`T`, `*T`,
  `*const T`, a tuple, `Option` or `Result` of one, an instance at a
  position that admits views, a closure capturing it by value whose
  signature doesn't name it) or in a projection (`T.Item`), and its values
  are only bound, assigned, written through a view into a place of their
  type, swapped, given to callees' admitting parameters, put in literals,
  captured, called (`Fn`), returned, read, viewed, matched or dropped. A
  struct's or enum's parameter admits views if its fields' mentions do, it
  has no `Drop` and every `impl` for it admits; a trait's `Self` and own
  parameters by its methods' signatures and provided bodies (and its
  `impl`s for `Option`, `Result` and tuples). The verdict is inferred
  (hover, `klc doc`'s "View parameters"). A generic instance holding such
  a view is a view (*view instance*): one view with the loans of all it
  holds, its view fields apart where it is made, viewable (`&m`, a `var
  self` call) with its loans, never stored; one that owns (an adapter
  over `into_iter()`) is moved and dropped as an owner, its drop no use of
  its views. A call's result that is a view only through its type
  arguments carries the held loans of the arguments sharing a type
  parameter with it. In a function with a view instance, a value carries
  the loans of every closure type its type holds, whatever it holds.
- A `T` without `Copy` moves, as an owner; a body knows nothing else of a
  `T` (no fields, methods, `match`, `as`, `free`). A `T` a body hasn't moved
  is dropped at its scope's end, as each instance needs (nothing for an
  integer), and assigning to a place drops its old value. A body that frees
  a `box T` without moving its value out gets a warning (`free` is shallow:
  it leaks the `T` for an owner); `free` of a `[dyn]T` frees the array
  only, without a warning: let it drop, or `drop` it.
- A struct's or enum's parameters take no bounds (an `impl` or function
  says what it needs); one may be unused. An `impl` of a generic type is
  `impl<T, U> Name<T, U>` with each parameter once, in order; its bounds
  make its methods exist only for the arguments that have them.
- No generic `extern fn`, `export fn`, `main`, `test fn`, union, bitfield
  struct or `#[repr]` struct, and no instance (`Wrap<i64>`) across C (it
  has no C name); no default type arguments (traits have them), const
  generics, generic constants, or `where` on a struct or enum; no `for` over a `Range<T>` of a type
  parameter. A call cycle that gives a type parameter ever bigger types
  (`f<T>` calling `f<[1]T>`) is refused, also when it runs through an
  `impl` of yours that `==`, `<`, `clone`, `drop` or printing calls.
- Where Kl differs from Rust: every type is `Display`; `==` on a `box T`
  compares addresses; `Copy` is structural (a type that owns no memory and has no `Drop`).

## View structs

A struct or enum marked with one lifetime first in its declaration's
generics (`struct Lexer<'a> { src: str, pos: i64 }`, `struct Window<'a, T>
{ data: []const T }`, `enum Tok<'a> { Word(str), Num(i64) }`; any name but
`'static`) is a **view struct** (chapter 6). Its uses never repeat the
mark (`Lexer`, `impl Lexer`, `*const Lexer`), or name its lifetime
(`Lexer<'a>`, `impl<'a> Lexer<'a>`, named lifetimes below); two
lifetimes may be declared (appendix A), and a marked struct holding no view is
an error (Rust's E0392).

- Its `str` fields may hold any str, and its fields may be any view
  (`[]const T`, `[]T`, `*T`, `*const T`, `*dyn Tr`, an `Option` or tuple
  of them, another view struct); `[N]str`, `[dyn]str`, String and `box`
  fields keep their static strs. An unmarked struct is as before: its `str`
  fields are static, and a view field is refused, with a help and a fix
  that mark it.
- It is a view: it lives in locals, parameters, temporaries and other view
  values (an array, a `[dyn]`, a `box`, an `Option` or tuple holding it are
  views too, below), never in a global, an unmarked struct or a `box dyn`;
  a `*dyn`/`*const dyn` may view it. It may own (a String field), and is
  then moved and dropped as an owner (also in an `Option` or tuple), but
  not moved into a closure (every `Iterator` owns).
- A view of one (`&lx`, `self`, `var self`, `p: *const Lexer`) carries the
  loans of the struct's place and of what it holds. Reading a view field
  through it gives what the struct holds; a function's view result views
  what its argument's struct holds when its body returns a copy of a held
  view or a view made through one, else the struct itself (the editor's
  hover says which).
- Through a view, a view field takes only a static value or a copy of the
  same field resliced (`self.src = self.src[n..]`), field by field for a
  whole write (`*self = Lexer { .. }`); or, through a plain function's
  own view parameter of a struct holding no writable view, what another
  of its parts holds (`self.peeked = self.next_word()`, `self.a = self.b`,
  `swap(&self.a, &self.b)`): its callers, and the callers of every
  function calling it, forget what they knew of the parts of what they
  lend it, and each of these is called only directly from plain
  functions (not a closure, a trait's method or an `export fn`, and not
  as a function value, a global's or a constant's); a local's field takes any value
  (its loans are added), and a whole local any (its loans replaced).
  `swap` of two locals exchanges their values and loans; of a part of a
  local, the part takes the other side's value, as an assignment to it
  would (apart from the local's other parts); of two parts of one local,
  each may then view what either viewed; through views, it is a held
  write. `take` empties only
  an `Option` field through a view of a view struct
  (`take(&self.peeked)`). `&lx.src` (a `*str` to a held str) is refused:
  take `&lx`. No raw pointer points to a view struct.
- Read-only is deep through a view struct: through a read-only view of
  one, every place reached is read-only (a `*[dyn]i64` field reads as a
  `*const [dyn]i64`), and no value holding a view struct that holds a
  writable view is copied out (Rust's E0596, E0507). A `match`, `if let`
  or `while let` there binds the parts read-only (`match b.o { Some(W { w
  }) => .. }`, `b.o.is_some()`); a view struct bound whole by name is such
  a copy, refused.
- Its drop is a use of its views, and writes through its writable ones,
  when its drop glue reaches a `Drop` of the program's at any depth.
- An `impl` of a trait for a view struct may make an associated type a
  view (`type Item = str`) when each of its methods returning a view
  returns one of what the struct holds; such an iterator is used by
  `next` and `for` (`for w in &words`).
- `for x in e` with `e` a view of an array, a `[dyn]T` or a `box []T` (`&v`,
  a `*const [dyn]T` parameter) gives a view of each element; the loop's
  view of `e` is writable only if the body writes through `x` (chapter 12),
  as it does when it writes through a view an element holds (`for x in
  &ws { x.w.push(1); }`).

## Owners holding views

Milestone LT-S (chapter 6): an owner whose elements are views is a view
itself, with the loans of all it holds.

- The owners: `[dyn]T`, `[N]T`, `box T`, `box []T` (a type that can be
  written but not yet made: `alloc` makes no views) with `T` a view struct
  or enum, a `*T`, a slice, a `*dyn`, a tuple or `Option` of views, or
  another such owner; never a view closure or iterator adapter holding
  one. `[dyn]str`, `[N]str` and `box dyn Tr` are static storage in a
  global, a field, an element or a signature; a local may hold views in
  them (milestone LT2x, below). `alloc` of a view is refused (a view has
  no zero value).
- **Holders** (milestone LT2x, chapters 6 and 11): a `box dyn Tr` coerced
  from a view struct or view closure in a body (its bound inferred) or at
  a signature's `+ 'a`, and a `[dyn]str` or `[N]str` local given a str
  that isn't static (or a `collect`), hold views their type doesn't show.
  Each stays in its function: moved to a local, read (`h[i]`, `h.len`,
  `for x in h`), pushed to or shortened, called through, lent as a
  `*dyn`, dropped, and passed or returned only at a written `+ 'a` (a
  top-level parameter or result of a function or inherent method that
  isn't generic). Any other use is refused while it may hold a view.
  `+ '_` in a signature is `'static`.
- They live in locals, parameters, results and marked structs' fields;
  not in a global, a `shared` variable, an unmarked struct's field, a raw
  pointer or a `box dyn`; they aren't type arguments (so no generic
  function or `Iterator` method takes one), and a function returning one
  follows the one-input rule.
- Stores: into a local's owner (`push`, `insert`, `append`, `v[i] = x`,
  `v[i].f = x`, `b.f = x`), each value's loans are added, and it must not
  overlap what the owner holds (or the local's other parts), one of the two
  writable; through a view, only static values. `swap` of two local
  owners exchanges values and loans; `take`, and `swap` through a view of
  an owner, are refused. Of the `[dyn]` methods, `push`, `insert`,
  `truncate`, `clear` and `reserve` work; `pop`, `remove`, `swap_remove`,
  `extend` and `extend_from_slice` are refused, as are `into_iter()` and
  `for x in v` by value (`for x in &v` gives a view of each element).
- A view of one (`&v`, `v[..]`, `&v[i]`, `&*b`, `p: *const [dyn]S`, `for x
  in &v`) carries the loans of its place and of what it holds. A view of an
  element (`for x in &v`, `v[..]`, `&v[i]`) is made only where the element
  is a view struct or enum or an owner; a tuple, `Option` or plain view
  element is copied out by index (one that owns is matched in place). Read-
  only is deep through a read-only view of one (`*const [dyn]W`, `[]const
  W`): a writable view an element holds reads as a read-only one, and a
  `match` on an element binds its parts read-only (`match b[0] { Some(W {
  w }) => .. }`, `b[0].is_some()`).
- A function may return a view it reads out of one (`fn get(xs: *const
  [dyn](str, i64)) -> str { xs[0].0 }`), by the one-input rule.
- Its drop is a use of its views when its elements' drops run a `Drop` of
  the program's.
- A `*dyn Tr` or `*const dyn Tr` of a view struct or enum holds its place
  and what it holds; a call through it returns a view of all of that.

## Named lifetimes

Appendix A, Lifetimes. In a function's or an inherent method's signature:

```text
fn f<'a, 'b: 'a>(x: str<'a>, y: str<'b>) -> str<'a>   'a declared first; 'b outlives 'a
*'a T   *'a const T   []'a T   []'a const T   str<'a>   Lexer<'a>
'static                                              lives as long as the program
'_                                                   elided here (in a body: nothing)
impl<'a> Lexer<'a> { .. }   impl Lexer { .. }        both name the struct's 'a inside
```

- A result's lifetime names what it views: the caller keeps borrowed the
  arguments at the positions whose lifetime outlives it (`'a`, a `'b:
  'a`, `'static`, and the implied `'a: 'p` of `*'p const L<'a>`), and the
  body may return only views of those (a view made through one too), or
  static ones. Where one position of a parameter carries several
  lifetimes (a tuple `(str<'a>, str<'b>)`), all of them must outlive it.
- Unwritten lifetimes keep the meaning the rules above give: each
  parameter has one lifetime for its own value and one for what the
  struct it views holds; the result takes the one candidate parameter's
  (the one-input rule), a view struct's held lifetime when the body
  returns what it holds (held elision), the receiver's when the receiver
  and another parameter are candidates, or `'static` with none. A `str`
  behind a view or in an array's, slice's or `[dyn]`'s element is
  `'static`.
- A `'static` position takes only static values: a `str` own.rs proves
  static, any other view holding no loan; for `*const L<'static>`, what
  the argument's struct holds (the body may return it as a `str<'static>`,
  but keeps it only as a parameter's). A function with a `'static`
  parameter can't become a function value (in a body, a global or a
  constant).
- Two lifetimes per struct or enum (`struct Two<'a, 'b>`): each view a
  field holds written with one of them, each part of one lifetime or split
  by value; a part read, a constructor's result and a getter's are read
  at their own lifetime. A trait's method on one routes whole.
- Not yet: three lifetimes in one struct or enum, two in one place
  (`*'p Lexer<'a>`, an owner or `Option` of a two-lifetime struct), a
  bound between a declaration's lifetimes, lifetimes in a trait's
  methods, an `impl`'s trait or associated values (but the self type's),
  a global's type, a field (`'static`), a trait object's bound (`+ 'a`)
  but at the top of a parameter's or result's type,
  a `str` kept in storage (`[dyn]str<'a>`, or `*str<'a>` below the top of a
  parameter's or the result's type), a `fn` type, a
  `where` clause's type or a bound's arguments (but `T: 'a` and `where T:
  'a`, read and ignored). `where 'a: 'b` is a parse error: a bound between
  lifetimes goes in the generics. A lifetime in a body's
  type is refused (`'_` means nothing there). A lifetime on `box` or
  `*raw` is an error.
- Pointers to views (milestone LT1+, F8): `&x` of a `str` variable, of a
  view struct's `str` or `Option` field, of a tuple, `Option` or `Result`
  holding read-only views, or of a read-only view (`&p`, `p: *const
  [dyn]i64`); taken by a parameter or result that names the lifetime of
  what it points to (`p: *str<'a>`), at the top of its type. Read through,
  reborrowed, kept in a local whose type isn't written, passed to such a
  parameter, returned, or swapped as `swap(&a, &b)`. Not yet: `swap(q, r)`
  and `take(q)` through one, a written type in a body, a `break` value, a
  result that is its parameter, a function value of a function with such
  a parameter or result.
- Setters (milestone LT1+): a store through a view of another value's
  views whose lifetime outlives the place's is accepted, and each direct
  caller follows it, routed by the signature; it isn't written, it is
  found (hover shows it). Where Kl differs from Rust: a function that
  names `'a` but stores nothing makes no store at its callers; `Self` in
  `impl<'a> Lexer<'a>` is `Lexer` with its lifetime elided.

## Traits

Chapter 11.

```text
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
           | FNTRAIT "(" [ TYPE { "," TYPE } [ "," ] ] ")" [ "->" TYPE ]
FNTRAIT    = "Fn" | "FnMut" | "FnOnce"                        (the prelude's, chapter 7; only this form)
BARG       = TYPE | NAME "=" TYPE                              (bindings after the positional ones)
TRAIT      = NAME | NAME "." NAME
TYPE      += NAME { "." NAME }                                 (m.Type, T.Item, Self.Item, m.Type.Item)
           | "<" TYPE "as" BOUND ">" "." NAME { "." NAME }
primary   += "<" TYPE "as" BOUND ">" "." NAME { "." NAME }     (then calls as any path)
attr      += "#[" "derive" "(" NAME { "," NAME } [ "," ] ")" "]"        (on a struct or an enum)
```

(A `<` where a type or a type-argument list expects one may be half of a
`<<` token. `type` and `where` are contextual words, keywords only where
the grammar has them. In a type, the first name of a dotted path is a module
the file uses, else a type parameter, `Self` or a type; every later name is
an associated type.)

- A trait lists required methods (`;` for a body) and provided ones (a
  body, which an `impl` may replace), and associated functions (no
  receiver). Its receivers are `self`, `var self` and `self: Self`; `Self`
  is the implementing type. A method takes no `pub`, `unsafe`, `extern` or
  `export`. A type with `trait B: A` needs an `impl A` too.
- An `impl Trait for TYPE` writes each required method once, with the
  trait's signature (`Self` replaced), and nothing the trait doesn't list.
  `TYPE` is a struct, enum or built-in type applied to the `impl`'s
  parameters, each once and in order (`impl<T: Shape> Shape for Stack<T>`,
  `impl<T> Shape for [dyn]T`, `impl<T: Shape> Shape for box T`). Not a
  view (`*T`, `[]T`, `str`), `()`, a function type, a type parameter (a
  blanket `impl`) or one instance (`Stack<i64>`). One `impl` of a trait
  for a type (a generic trait: one for each list of arguments; two that
  could apply to one type are an error, found by unifying the headers);
  a method can't be named like a built-in method of the type (`max` of an
  f64, `load` of an integer). A blanket `impl` (`impl<T: A> B for T`) is
  refused.
- **Where**: an `impl` is in the module that declares the trait or the
  module that declares the type (a built-in type: the trait's), or, for a
  generic trait, the module of a struct or enum among the trait's arguments
  (the orphan rule's case (c): `impl ops.Mul<Money> for i64` beside
  `Money`). The prelude's traits are implemented for built-in types by klc
  only.
- **Generic traits**: `trait From<T>`, parameters without bounds, defaults
  (`Rhs = Self`) on traits only, after the others. An `impl Conv<i16> for
  Fx` and an `impl Conv<bool> for Fx` coexist. The calls: `Fx.conv(x)` (the
  `impl` chosen by the argument), `Conv.conv(x)` (`Self` from the expected
  type), `Conv.<i16>.conv(x)` (all the trait's arguments), `T.conv(x)` on a
  bounded parameter, and the qualified form `<Fx as Conv<i16>>.conv(x)`.
  An integer literal argument takes the one integer candidate's type, else
  `i32` if that is a candidate, else the call is ambiguous.
- **Associated items**: `type Item;` (bounds allowed, no default, no
  parameters, a value that can be stored) in the trait and `type Item = T;`
  in each `impl`; `let NAME: T [= value];` in the trait and `let NAME: T =
  value;` in an `impl` (`const` is an error), and `pub let NAME: T = value;`
  in a non-generic inherent `impl`. Projections: `Self.Item`, `T.Item`,
  `I.Item.Output`, `Fib.Item`, `<T as Trait<A>>.Item`; constants `T.NAME`,
  `Self.NAME`, `Type.NAME`, `<T as Trait>.NAME`, `I.Item.NAME`. A constant
  is a constant expression: no calls, never an array length; on a built-in
  type's name the built-in items come first (`i64.MAX`).
- **Bounds with bindings**: `I: Iterator<Item = u8>`, `T: ops.Add<Output =
  T>`, positional arguments first; a binding in an `impl`'s header is an
  error. Supertraits may have arguments and bindings.
- **`where`** on a function, a method or an `impl`, never a trait or a
  struct; each predicate is `TYPE: BOUNDS` with the type a parameter, a
  projection (`I.Item: Ord`) or another type holding a parameter (`i32:
  ops.Mul<T>`); one without a parameter is an error (but in an `impl`'s
  method, where one that holds asks nothing: `where Self.Item: Ord` at a
  concrete `Self`). An `impl`'s method requires no more than its trait's
  method (Rust's E0276). A method's `where` on an associated type of its
  trait's `Self` or its `impl`'s parameters is its own; on such a
  parameter itself (`where T: Ord`, `where Self: Ord`) it is the whole
  trait's or `impl`'s.
- **Operators**: `a + b` and the rest call `ops`'s traits (lib/ops.kl: `Add
  Sub Mul Div Rem BitAnd BitOr BitXor Shl Shr`, `Neg`, `Not`, an `...Assign`
  of each, `Index`, `IndexMut`) where an operand is of a type of yours, and
  are klc's operations on klc's own types; operands are consumed; `a[i]`
  uses `index_mut` where the place is written; `+=` needs `AddAssign`
  (never `a = a + b`); `==` and `<` stay `PartialEq`/`PartialOrd`, without
  an `Rhs`. An operator, `[]` and `?`'s `From` are checked as the method
  calls they stand for (`a.add(b)`, `F.from(e)`): their type arguments too.
- **Conversions**: `From`, `Into`, `TryFrom`, `TryInto` (the prelude).
  `x.into()` is `T.from(x)`, from the expected type; `Into` and
  `TryInto` can't be implemented; klc has `From<T> for T`, Rust's lossless
  number conversions and `bool` to numbers, and `TryFrom` between all
  integer types (`num.TryFromIntError`). `?` converts a differing error
  with `From`. A literal receiver (`3.into()`) is an `i64`.
- **Iteration** (chapter 12): the prelude's `Iterator` (`type Item; fn
  next(var self) -> Option<Self.Item>;`, provided: `count`, `last`, `nth`,
  `sum`, `product`, `max`, `min` (`where Self.Item: Ord`), `enumerate`,
  `zip`, `chain`, `take`, `skip`, `step_by`, `peekable`; milestone E's
  `collect` (`B: FromIterator<Self.Item>`, `B` from the type expected or
  `.collect.<B>()`) and `partition` (taking a function: `([dyn]Self.Item,
  [dyn]Self.Item)`); and `unzip`, a built-in method of iterators, not
  `Iterator`'s (`Self.Item` a pair: `([dyn]A, [dyn]B)`; no qualified form
  `Iterator.unzip(it)`, as Rust's has); milestone J-b's,
  taking a function: the adapters `map`, `filter`, `filter_map`,
  `take_while`, `skip_while`, `map_while`, `inspect`, `flat_map`, `scan`
  and the consumers `for_each`, `fold`, `reduce`, `any`, `all`, `find`,
  `find_map`, `position`, `max_by_key`, `min_by_key`, `max_by`, `min_by`,
  found after every trait's method of their name; `any`, `all`, `find`,
  `find_map` and `position` take `var self`, a temporary too);
  lib/iter.kl's adapters (`iter.Enumerate<I>`, `Zip<A, B>`, `Chain<A, B>`,
  `Take<I>`, `Skip<I>`, `StepBy<I>`, `Peekable<I, T>` with `peek(var self)
  -> Option<*const T>`, `IntoIter<T>`, `BoxIter<T>`, `Rev<I>`; `Map<I, F, B>`,
  `Filter<I, P>`, `FilterMap<I, F, B>`, `TakeWhile<I, P>`, `SkipWhile<I,
  P>`, `MapWhile<I, F, B>`, `Inspect<I, F>`, `FlatMap<I, F, U>`, `Scan<I,
  St, F, B>`, each keeping its function; one keeping a closure that holds
  a view is a view itself, milestone V-a) and
  traits `iter.Sum<A =
  Self>` and `iter.Product<A = Self>` (`fn sum<I: Iterator<Item = A>>(it:
  I) -> Self`), klc's for every number type (from 0 or 1; an `f64` sum
  from -0.0). Ranges of integers are iterators (`Item` the ends' type; an
  exhausted `RangeInclusive` is `1..=0`); `v.into_iter()` on a `[dyn]T` or
  `box []T` consumes it, found after every trait's method. `for x in it`
  moves an iterator in, `for x in &it` advances one in place, `for x in b`
  takes a `box` of one; each item is the body's. A type with an `impl
  Iterator` is never `Copy`. Counts and indexes are `i64`; `take`/`skip`
  of `n <= 0` take or skip nothing; `step_by(k <= 0)` panics.
  **Collecting and going backwards** (milestone E, chapter 12): the
  prelude's `FromIterator<A>` (`fn from_iter<I: Iterator<Item = A>>(it: I)
  -> Self`), which klc implements for `[dyn]T` (of `T`s) and `String` (of
  `String`s), by rule for `Option<C>` and `Result<C, E>` (from `Option<A>`s
  and `Result<A, E>`s, `C: FromIterator<A>`, stopping at the first `None`
  or `Err` as Rust's do, and nested), and a program for its own types;
  and `DoubleEndedIterator: Iterator` (`fn next_back(var self) ->
  Option<Self.Item>`, provided `rev(self: Self) -> iter.Rev<Self>`,
  `nth_back(var self, n)`, `rfind(var self, p)` and `rfold(self, init, f)`),
  which ranges, `into_iter()` of a `[dyn]T` or `box []T`, and the adapters
  `map`, `filter`, `filter_map`, `inspect`, `chain`, `peekable` and `rev`
  have (when what they hold has it), and a program's iterator gets with an
  `impl`. `enumerate`, `zip`, `take`, `skip`, `step_by`, `take_while`,
  `skip_while`, `map_while`, `scan` and `flat_map` don't. `chain` fuses
  each side as Rust's does.
- **Option, Result, sorting, atomics** (milestone J-b): `Option`'s `map`,
  `map_or`, `map_or_else`, `and_then`, `or_else`, `unwrap_or_else`,
  `ok_or`, `ok_or_else`, `filter`, `is_some_and`, `is_none_or`;
  `Result`'s `map`, `map_err`, `map_or`, `map_or_else`, `and_then`,
  `or_else`, `unwrap_or_else`, `is_ok_and`, `is_err_and`, `ok`, `err`:
  built in, each taking its receiver by value and calling its function
  only on the side that needs it (chapter 9). `sort`, `sort_by`,
  `sort_by_key` and the `sort_unstable` names on a writable slice, a `var`
  array, a `[dyn]T` or a `box []T` (stable, in place, no heap, elements
  swapped; `str` elements too); `retain` on a `[dyn]T` (chapter 5).
  `fetch_update(f)` on an atomic integer or bool (chapter 19). All found
  after every trait's method of their name.
- **Collecting, the vector and `rev`** (milestone E): `collect`,
  `partition`, `unzip` (chapter 12), `rev`, `next_back`, `nth_back`, `rfind`
  and `rfold` (chapter 12), and a `[dyn]T`'s or String's `push`, `pop`, `insert`,
  `remove`, `swap_remove`, `truncate`, `clear`, `extend`,
  `extend_from_slice` and `reserve` (chapters 5 and 6; the table of built-in
  calls above). They are found after every method of the program's, so a
  program's own `collect`, `rev`, `push` or `pop` keeps its meaning, and a
  program's own item named `FromIterator` or `DoubleEndedIterator` hides
  the prelude's in its module. klc loads their library code only for a
  program whose own files name one of them (`collect`, `rev`, `pop`,
  `FromIterator`, ...: `push`, `reserve` and `for i in (0..n).rev()` load
  nothing). `collect` and `push` grow a `[dyn]` by doubling from 4.
- **Calls**: `x.m()` (the type's own methods, then a function-typed field,
  then the methods of the traits the file sees; two traits with `m`: write
  `A.m(&x)`), `Trait.m(&x)`, `Trait.f()` (`Self` from the expected type),
  `T.f()` and `Self.f()` on a type parameter, `Type.m(&x)` (`Type` may be a
  generic type named bare, `Wrap.area(&w)`: `Self` is inferred from the
  arguments), and `Trait.m` or `Type.m` as a function value; `Type` may be
  an enum as a struct (`Tree.<i64>.size`), and these forms reach the
  prelude's traits the type has without an `impl` (`Tree.<i64>.clone`,
  `D.eq(&a, &b)`; on a generic type named bare only when none of its
  `impl`s' traits has the name). Type arguments on a type without
  parameters, or of the wrong number, are an error there too. A view of a
  box (`*box Node`) calls the box's `impl`. A trait method whose `impl`
  has bounds the type's arguments lack is that bound's error (`` `i64`
  isn't `Shape`, which `Stack<i64>.nm` needs of `T` ``), not "has no
  method". On a built-in type, "has no method" says why when a trait the
  file sees has a method of that name: a trait's method can't be called on
  a `str`, a view; or `` `size` is a method of the trait `Size`, which a
  `bool` doesn't implement ``. A trait's methods are found only in
  files that see it: its module, or one that `use`s it.
- Dispatch is static, but through a **trait object** (`box dyn Tr`, `*dyn
  Tr`, `*const dyn Tr`, chapter 11): a fat pointer, the value's address
  and its type's vtable (drop, size, align, then a slot per method a trait
  object can call: supertraits first, each trait instance once,
  declaration order; a slot is filled only when the program calls it).
  A method has a slot when it has a receiver, no type parameters or
  `where` of its own and no other `Self`; a `self: Self` one only through
  a `box dyn`, consuming it. A trait with an associated constant, a
  supertrait naming `Self`, an unbound associated type, an unwritten
  default naming `Self`, or one of the prelude's `Clone`, `Copy`,
  `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Drop`, `From`, `Into`,
  `TryFrom`, `TryInto` among its traits can't be `dyn`. A call through a
  null trait object panics (`null pointer dereference`). A `box dyn Tr`
  is an `Iterator` when `Tr` has it, and is called as a closure when `Tr`
  is an `Fn` trait; it has no other trait of `Tr`'s.
- **The prelude** (always in scope, `lib/prelude.kl`): `Clone` (`clone`),
  `Copy`, `PartialEq` (`eq`, `ne`), `Eq`, `PartialOrd` (`partial_cmp`,
  `lt`, `le`, `gt`, `ge`), `Ord` (`cmp`, `max`, `min`, `clamp`), `Debug`
  and `Display` (`fmt(self, f: *Formatter)`), `Drop` (`drop(var self)`),
  the conversions `From` (`from`), `Into` (`into`), `TryFrom`
  (`try_from`, `type Error`) and `TryInto` (`try_into`), `Iterator`
  (`type Item`, `next` and its provided methods), and milestone E's
  `FromIterator` (`from_iter`) and `DoubleEndedIterator` (`next_back`, and
  its provided methods).
  The built-in types have the ones that suit them, as chapter 10's table
  says; `Copy` is structural and can't be implemented. A file's own item
  of the same name (`Drop`, `Formatter`, `drop`, `cmp`) hides the
  prelude's; the eight bounds' names can't be used for items.
- **`Formatter`**: a built-in type, only behind a `*Formatter` (the
  parameter of `fmt`); `f.write(a, b, ...)` writes values as `print` shows
  them at the top, `f.write_debug(a, b, ...)` as inside another value. A
  `Formatter` is used only through `*Formatter`: `f.write`,
  `f.write_debug`, a local copy of the view and passing it on to a
  `*Formatter` parameter; `*f`, `take(f)`, `swap`, `Some(f)`, a tuple
  holding it, `==`, `<`, `clone`, `append` and a `Formatter` as or in a
  type argument are errors, and so is a type holding a `*Formatter`
  (`Option<*Formatter>`, a tuple, `*raw *Formatter`, `[]raw *Formatter`):
  it is never held in another value (a function may take one and return
  it). `print`, `format`, `append`, `os.eprint` and
  `f.write` show a value with `Display`, a value inside another with
  `Debug`; at the top, a view or box (or a chain of them) of a value with
  its own `Display` shows that `Display`; a type's own `Display` is its
  `Debug`. A generic
  type's `Debug`/`Display` `impl` may bound its parameters only by `Debug`
  and `Display`.
- **Equality and order**: structs and enums are `PartialEq` by content
  until an `impl PartialEq` (then `==`, `!=`, `assert_eq`, bounds and the
  automatic `==` of types holding the type call it; `match` patterns
  never do); `impl Eq for T {}` after a user `PartialEq` only. They are
  not ordered until `#[derive(PartialOrd)]` (fields in order; an enum by
  variant, then fields) and `#[derive(Ord)]` (which needs `PartialOrd`), or
  an `impl PartialOrd`/`impl Ord`. `#[derive(Copy, Clone, PartialEq, Eq,
  Debug)]` only checks; `Display`, `Drop`, your traits and unions can't be
  derived. `bool` is ordered. A derived `cmp` calls each field's `cmp`;
  `partial_cmp`, `<`, `lt`... use the fields' `partial_cmp`.
- **`Clone`**: `clone(x)`, `x.clone()` and `Clone.clone(&x)` agree. A `Copy`
  instance (also of a generic type with its own `impl Clone`) is copied,
  and the `impl` never runs for it. A type with a `Drop`, or holding one
  (a field, element, variant's value or box's target), is `Clone` only by
  its own `impl Clone`: `clone`, `T: Clone` and `#[derive(Clone)]` refuse
  it otherwise.
- **`drop(x)`**: takes any value by move, runs its `Drop` (not on the zero
  value) and frees what it owns, depth first in declaration order; a view
  or a raw pointer is an error, a value that owns nothing a warning. A
  type with a `Drop`, or holding one, is move-only (it owns). An `impl
  Drop` is for every instance and takes no bounds (`impl<T: Copy> Drop for
  G<T>` and `impl Drop for G<i64>` are errors); a field's `Drop` runs after
  the outer type's. In a handler `drop` is heap use only for a type that
  owns memory. `x.drop()`
  and `Drop.drop(&x)` are errors, `drop` is not a function value, a user
  `fn drop` of the file or an import hides it. `free` stays shallow; an
  owner is also dropped at the end of its scope (see Drops).
- **`cmp`** (`use cmp;`, a library): `Ordering` (`Less`, `Equal`,
  `Greater`: `reverse`, `then`, `is_eq`, `is_ne`, `is_lt`, `is_gt`,
  `is_le`, `is_ge`), `cmp.max(a, b)`, `cmp.min(a, b)` for an `Ord` type,
  which drop the one not returned.
- Not there: `dyn A + B`, `impl` for `dyn Tr` or `box dyn Tr`,
  upcasting, downcasting, `impl Trait` in a type, `unsafe trait`,
  `?Sized`, blanket and per-instance `impl`s (and see Known limitations).

## Option and Result

Chapter 9.

```text
Option<T>: Some(x) | None              Result<T, E>: Ok(x) | Err(e)
Some(5)                                an Option<i64> (the value gives the type)
None   Ok(x)   Err(e)                  typed by the context: a declared type, a parameter, the result,
                                       a field, the other branch of an `if`/`match`, the other side of `==`
o.is_some()  o.is_none()               r.is_ok()  r.is_err()              (self: read the tag)
o.unwrap()   o.expect("msg")   o.unwrap_or(d)   r.unwrap_err()      (self: Self: take the value; d evaluated only for None/Err)
e?                                     the value; returns None, or Err(e) unchanged, from the function
```

- `unwrap` panics with "called `unwrap` on `None`" (or "... on an `Err`
  value: " and the error), `expect` with its message (and, for an `Err`,
  ": " and the error), at the call.
- `?` needs a function returning an `Option` (for an `Option`) or a
  `Result` (for a `Result`) whose error type is the operand's, or converts
  from it with `From` (`impl From<E1> for E2`, chapter 12): the error is
  then `E2.from(e)`.
- Each instantiation is its own type; `==` compares them when their values
  compare. `print` shows them as written (`Some(3)`, `Err(Bad)`). They
  can't cross to C, and a top-level variable may start as `None` but not
  `Some(x)`.

## Modules

One file is one module, named after the file, with the parts it lists; the
program's file is the root. Chapter 13.

```text
use NAME;            NAME.kl next to this file, else klc's library lib/NAME.kl (both: an error, but a `cmp.kl` or `atomic.kl` wins)
use NAME.{a, b};     also: NAME's pub items a and b, written unqualified here
use DIR.NAME;        DIR/NAME.kl, from this file's directory; its items are NAME.x (`use DIR.NAME.{a};` too)
use super.NAME;      NAME.kl one folder up (`super.super.`: two); only in front of the path
use PATH as OTHER;   the module goes by OTHER in this file (not after a list)
NAME.f(x)   NAME.CONST   NAME.Type   NAME.Type { f: v }   alloc(NAME.Type)   NAME.Enum.Variant
part NAME;           in a module's file: NAME.kl next to it is a part of this module (in this order)
part of MODULE;      first in a part's file: the module whose file lists it
```

- Items are private unless `pub` (`fn`, `struct`, `enum`, top-level `let`,
  `var`, `shared var`, and each field of a struct or union); a pub enum's
  variants and values are all visible. A struct literal names every field, so
  one with a private field is written only in its module; a pattern elsewhere
  ends in `..`. A pub item's interface can't show a private type of its module.
- A module sees its own items unqualified, the modules it uses, and the
  devices; not the program's items. Devices (and their interrupt sources)
  are global, in every module, unqualified.
- `fn main`, `interrupt` and `every` only in the program's file (or one of
  its parts).
- Modules may use modules, never in a cycle; each is compiled once.
- A folder isn't a module: `use DIR;` is DIR.kl. A path with a folder never
  names one of klc's libraries. Messages, debug information, tests and
  documentation name a module by its path from the program's file:
  `geo.shapes`, or `super.util` above it.
- Two modules used in one file can't go by one name: give one another with
  `as`.
- A part's items are its module's: the same names, private ones too, the
  module's `use`s and its types' methods. A part has no `use` and no parts
  of its own, and can't be `use`d; given to klc (or open in the editor), a
  part stands for its module. `part` and `of` are words only there.
- A module's name can't be a local's, a function's, a global's, a type's or
  a device's that the file sees; a name brought in can't be the file's own
  item's, a device's, or come from two modules. No `use NAME.*`.
- The built-in libraries: `board`, `display`, `cpu` (chapter 17), `uart`
  (chapter 18), `fmt`, `text` and `random` (chapter 13), `os` (chapter 14,
  Linux only), `c` (chapter 16), `atomic` (chapter 19), `cmp` (chapter 11),
  `ops`, `num`, `fixed` and `iter` (chapter 12), `mock` (tests, chapter 15).
  A program's own `cmp.kl`, `atomic.kl`, `ops.kl`, `num.kl`, `fixed.kl`,
  `iter.kl` or `mock.kl` hides klc's
  library of that name (chapter 13).
  A trait is `NAME.Trait` from another module; its `impl`s are in its module
  or its type's.

## Drops

Chapter 6 teaches this; here are the rules.

**What is dropped.** An owner (`box T`, `box []T`, `[dyn]T`, `String`, a
type with a `Drop`, and a struct, tuple, enum or array holding one) is
dropped where its scope ends, the way `drop(x)` drops it: its `Drop` first
(unless its bytes are all zero), then its parts in declaration order, each
String, `[dyn]` array and box freed. Views and raw pointers own nothing and
aren't followed. **Not dropped**: top-level variables (assigning one drops
its old value), views, raw pointers, a value given to `forget`, and anything
alive when the program ends by a panic, `os.exit` or a `-> !` call (Kl
doesn't unwind). `os.File` has no `Drop` yet: `close` it.

**Drop points.** A local holding an owner (a `let`, a `var`, a parameter, a
by-value binding of a `match`, `if let` or `while let`) is dropped on every
way out of its scope: the end of its block, `return`, `break`, `continue`,
`?`, the diverging `else` of a `let ... else`, the end of a `match` arm,
the end of a loop body each pass. Order: the reverse of declaration,
interleaved with the block's `defer`s by position (a `defer` written after
a `let` runs before that variable's drop); parameters after the body's
locals, the last first; with shadowing, both locals live to the scope's end.
A value that was moved is not dropped; one moved on some paths is dropped
on the others; after a partial move the rest is dropped. Assignment (`place
= v`, for any place) stores `v` and then drops the old value, unless it was
moved or is known to be empty; a store through a raw pointer (`*r = v`,
`(*r).f = v`, `xs[i] = v` of a `[]raw T`, at any depth: `(*r).b.name = v`
too, through a box the memory holds) drops nothing (Rust's `ptr::write`:
`take(&*r);` first drops the old value; else it leaks). A view made from
a raw pointer follows Rust's rule, its assignments drop the old value, so
klc warns where a writable one of a type that owns is made. A value moved as an
operand (a variable's or a temporary's) is its statement's until what it
is given to takes it: an exit taken by a later operand (`f(x, g()?)`)
drops it.

**Temporaries.** A value that isn't a place (a call's result, `format(...)`,
a literal) and isn't moved anywhere is dropped at the end of its
**temporary scope**, in reverse order of creation: the enclosing statement,
or, as in Rust 2024, an `if` or `while` condition (right after it is
worked out), the right operand of `&&` or `||`, a block's last expression,
a `match` arm's body, a `match` guard (an `if let`'s scrutinee's
temporaries live to the end of its statement, as a `match`'s, not Rust
2024's). A matched temporary's parts that no binding took are dropped at
the end of the arm. A temporary
owner made into a raw pointer or raw slice (`alloc(u8) as *raw u8`,
`format(...) as []raw u8`) belongs to the pointer from then on: it isn't
dropped. An owner an `if`, `match` or block makes and lends as its value
(`show(if c { format(...) } else { "-" })`) lives to the end of the
enclosing temporary scope, as the construct's value; a variable the block
declares, lent as its value, is moved out to live as long.

**Lifetime extension.** A `let` of a view type that borrows a temporary
directly (`let w: str = format(...);`, a slice or a field of one, inside
a tuple, or as the value of a block, an `if`/`else` or a `match` arm, at
any depth) keeps the temporary to the end of the block. Through a call
(`let w = first_word(format(...));`) it doesn't: the String is dropped at
the `;`, and using `w` later is an error.

**`let _ = e`** binds nothing: `e` is worked out, a temporary is dropped at
once, and a place (`let _ = x;`) is not moved and stays where it is.

**`forget(x)`** gives an owner up without dropping it: the memory stays (it
is a leak, which `--leak-check` reports, unless something else gives it
back). It resolves as `drop` does: a local, parameter, item or import
named `forget` hides it; it can't be a function value.

**`#[allow(NAME)]`** silences klc's warning `NAME` (chapter 22's lints) in its item,
`impl`, trait or method; `#[allow(all_zero_drop)]` on a struct or enum, for the type.

**Programs from before automatic drop.** Some programs that compiled
before owners were dropped automatically are refused now: a view that
outlives what it views, a part moved out of a type with a `Drop`, a
handler's drop that frees memory, and others like them. Each error says
what to change.

**Programs from before generic traits.** A view a call returns borrows all
of what the call was given, and `swap` with such a view borrows the whole
owner, as in Rust; programs that touched another field of the value while
it was in use (accepted before by a field-index accident, most of them
harmless) are refused: do the other access first, or copy the other part
into a local before the view is made.

**Programs from before the tuple rule.** A tuple's views are apart, as a
call's view arguments are: a tuple holding two views of one place, one of
them writable (`(s, n)` with `s` a `str` of `*n`; `t.0 = s` into a tuple
holding `n`), is refused where it is made, as in Rust (it was a use after
free when the write replaced a String the other viewed): put one view in
the tuple and make the other from it where it is used.

**Errors.**

| Message | What to do |
|---|---|
| `` `s` is dropped here, at the end of its block, while a view of it is in use `` (or "at the end of its `match` arm") | declare `s` in the block where the view is used, or copy out what you need |
| `this temporary (a `String`) is dropped at the end of the statement while a view of it is in use` (or "at the end of the block", "at the end of its `match` arm", "after the condition", "after the guard": where its temporary scope ends) | keep it in a variable (`let s = ...;`) and use a view of that |
| `a view of `LOG`, a top-level variable that owns memory, is in use across the `impl Drop for Guard` that dropping `g` runs here` | take the view after the drop, or use an index |
| `` cannot move `g.name` out of `g`: `G` has a `Drop` `` (E0509) | `take(&g.name)` or `swap` |
| `` the `every` handler drops `s` when the function returns (a `String`), and that frees memory `` | `forget(s)`, move it out, or keep it out of the handler |

**Warnings** (with their lint names, chapter 22: `#[allow(NAME)]` silences one).

| Message | What to do |
|---|---|
| `` `buf` is dropped here, freeing the memory a raw pointer was made from `` (for a value that owns no memory, only a `Drop`: "`` `t` is dropped here, running its `Drop`, and a raw pointer was made from it ``") (`raw_outlives_owner`) | `forget(buf);` if something still uses the pointer, `drop(buf);` before it if not (both are quick fixes where they compile as written) |
| `this temporary is dropped at the end of the statement, and the raw pointer made from it would point at freed memory` (`raw_outlives_owner`) | keep the value in a variable |
| `` this `T` can be all zero while it is live, and a `drop` never runs on an all-zero value `` (`all_zero_drop`) | a field that is non-zero in every value you make, or `#[allow(all_zero_drop)]` |
| `` a writable view made from a raw pointer: assigning through it drops the old value, so this memory must already hold a valid `T` `` (at `r as *T`, `&*r`, `&(*r).f`, `r as []T`, a `var self` method called on `*r`, when `T` owns something) (`writable_view_from_raw`) | write uninitialised memory through the raw pointer (`*r = v` drops nothing), and make the view after that; `take(&*r)` and `swap` get no warning |

A checked build also reports a live all-zero value at its drop (``klc
checked: a live `T` is all zero (dropping `_a`) at f.kl:12:1, so its `drop`
doesn't run``), and names what a drop was dropping in its panics (`double
free (dropping `b`)`).

## Built-in functions

| Call | Does |
|---|---|
| `print(a, b, ...)` | writes any values, no separators or newline (stdout, or the UART): strings as they are, other values as written in Kl (chapter 5's table), strings inside them quoted; allocates nothing |
| `format(a, b, ...)` | a new String of the values, as `print` writes them (allocates: not in handlers) |
| `assert(c)`, `assert(c, msg)` | panics with `assertion failed: C` (C as written) or `msg` if `c` is false |
| `assert_eq(a, b)`, `assert_ne(a, b)` | panics if `a != b` (`a == b`), printing both: `assertion failed: left == right`, `  left: ...`, ` right: ...`; each side evaluated once, nothing moved |
| `alloc(T)` | a `box T`, the owner of a zeroed T |
| `alloc([]T, n)` | a `box []T`, the owner of `n` zeroed elements |
| `free(x)` | frees an owner early: a `box T`, a `box []T`, a `[dyn]T` or a String (shallow: what it holds is not freed) |
| `drop(x)` | moves any value and drops it now: frees everything it owns, deeply, running each `Drop` first (chapters 6 and 11) |
| `forget(x)` | moves any owner and does nothing with it: it is never dropped (Rust's `mem::forget`); an error for a view or a raw pointer, a warning for a value that owns nothing |
| `append(&xs, a, ...)` | adds to a `[dyn]T`, or the text of any values (as `print` writes them) to a String |
| `take(&x)` | moves the value out of `x`, leaving the empty value (null, `[]`, 0) |
| `swap(&a, &b)` | exchanges two values of one type |
| `clone(x)` | a deep copy of an owner: every owner in it copied too |
| `panic(msg)` | prints `panic at FILE:LINE:COL: msg` and exits with 101 |
| `os.eprint(a, b, ...)` | as `print`, to stderr (`use os;`, Linux only; stdout's buffer is written first) |
| `xs.len`, `xs.cap` | length and capacity (`i64`) |
| `v.push(x)` | adds one value to a writable `[dyn]T`: `append(&v, x)`. A String has this method and the next five rows' as a `[dyn]u8`, in bytes: `s.push('a')` adds `a`, where `append(&s, 'a')` adds `97` |
| `v.pop()` | the last element out of a `[dyn]T`, as `Option<T>` |
| `v.insert(i, x)`, `v.remove(i)`, `v.swap_remove(i)` | puts `x` at index `i` (`i <= len`); takes element `i` out, moving the later ones down (`i < len`); takes element `i` out and puts the last in its place. A bad index panics before anything changes, with Rust's message |
| `v.truncate(n)`, `v.clear()` | drops the elements from index `n` on (all if `n <= 0`), in index order; drops them all. The room is kept |
| `v.extend(it)`, `v.extend_from_slice(xs)` | pushes the values of an iterator; pushes clones of a slice's elements (`T: Clone`) |
| `v.reserve(n)` | room for `n` more, so pushing them doesn't grow the array (`n <= 0`: nothing) |
| `it.collect()`, `it.unzip()` | an iterator's values built into the collection the type expected says (`.collect.<B>()`); an iterator of pairs into `([dyn]A, [dyn]B)` |
| `E.from_int(n)` | of a C-like enum E: the variant whose value is the integer n, as `Some(v)`, or `None` (`n as E` panics instead) |
| `(a..b).rev()`, `(a..b).step_by(k)`, `r.rev()` | at a `for` loop's top: the range backwards, or every k-th value (k above 0, else a panic); they chain. Anywhere else `rev()` is `DoubleEndedIterator.rev` (a value) and `step_by` is `Iterator`'s |
| `r.contains(x)`, `r.is_empty()`, `r.len()` | of a range value: is x in it, has it no values, how many it has (a `u64`; a `RangeInclusive` of all 2^64 values of a 64-bit type panics); `r.start()`, `r.end()` of a `RangeInclusive` (a `Range`'s are fields) |
| `Dev.reg.trigger()` | writes a trigger register |
| `size_of(T)`, `align_of(T)`, `offset_of(T, field)` | T's size, alignment, or a field's offset, in bytes: compile-time integers that take the context's integer type (chapter 17) |
| `x.load()`, `x.store(v)`, `x.swap(v)`, `x.compare_exchange(c, n)`, `x.fetch_add(v)` (`_sub`, `_and`, `_or`, `_xor`, `_max`, `_min`, `_nand`) | atomic operations on a `shared` integer or bool (a bool: no arithmetic) or through a pointer to one; `compare_exchange` gives `Ok(old)` or `Err(actual)`; sequentially consistent, or with an `atomic.Ordering` last (`x.load(Ordering.Acquire)`, `x.compare_exchange(c, n, success, failure)`) (chapter 19) |
| `x.sqrt()`, `x.sin()`, ... `f64.from_bits(b)` | f64's methods, Rust's: `abs sqrt floor ceil round trunc fract min max clamp powi powf exp ln log10 log2 sin cos tan asin acos atan atan2 hypot signum copysign to_degrees to_radians is_nan is_finite is_infinite is_sign_negative is_sign_positive to_bits` (chapter 2) |

## C interop

Chapter 16.

```text
extern fn name(a: T, ...) [-> R];      a C function: called as `name` with C's calling convention; calls need `unsafe`
extern fn name(a: T, ...) [-> R];      with `...` written last: a C variadic function (`printf`), called with more values
extern var NAME: T;                    a C global variable (`extern let`: Kl only reads it); every use needs `unsafe`
export fn name(a: T, ...) [-> R] { }   a Kl function C can call as `name` (Kl calls it as usual)
union U { a: T, b: U2 }                a C union: fields at offset 0; `U { a: x }` names one field
name: T bits N                         a bitfield (C's `T name : N;`); `_: T bits N` unnamed, `_: T bits 0` zero-width
klc build main.kl a.c b.c -l NAME      compile and link C files, and libNAME (also `klc run`)
klc build --lib lib.kl [a.c ...]       a static library for a C program: liblib.a and lib.h (no `main`)
```

- **What crosses**: integers (`int8_t` .. `uint64_t`), `f64` (C's
  `double`), `bool` (C's `bool`), C-like enums (their tag type), `*T`, `*const T` (T must cross), `*raw T`
  (any T: opaque to C), and structs and unions of those (arrays and
  bitfields inside). Not: `str`,
  slices, `[dyn]T`, String, `box`, tagged unions, function values, arrays
  by value, structs of size 0.
- **Layout**: a struct's fields are in order, naturally aligned, padded as
  C pads them: the C struct with the same fields matches it on every
  target. By value, structs follow the target's C ABI (registers up to 16
  bytes, else memory).
- **Names**: the C name is the function's own, never qualified by a
  module; one function per C name in the program (several declarations
  of one C function must agree as C does: a raw pointer is any pointer, a
  64-bit integer either signedness); not `main`, nor a name klc's runtime
  uses (its own `kl_` functions, `memcmp`); an `export fn` not the name of
  a C library function the runtime or klc's own code calls (`malloc`, `memcpy`,
  `bcmp`, ...). A module's `extern fn` may take a built-in's name and be called
  qualified from other modules (`c.free` is C's free); in its own module
  a plain call of that name is an error.
- **Checking**: an extern call's view arguments and result follow the
  rules of a Kl call (borrowed for the call, the one-input rule), and no
  view of a global owner is held across one (C may call back into Kl);
  for the handler rules, a call of C calls every `export fn`. A writable
  view result needs a writable view argument. An `extern fn` is no
  function value.
- **Variadic functions** (`extern fn printf(fmt: *const u8, ...) -> i32;`):
  `...` last, after at least one named parameter; only on an `extern fn`.
  The values after the named ones get C's default argument promotions:
  `bool`, `i8`, `i16` to `int` sign-extended, `u8`, `u16` to `int`
  zero-extended; `i32`, `u32`, `i64`, `u64`, `f64`, pointers and `null`
  as they are; an untyped integer literal is an `i32` (an error if it
  doesn't fit: `n as i64` for `%ld`). Other types are errors. A well-known
  variadic function (`printf`, `scanf`, `open`, `ioctl`, ...) declared
  without `...` is an error. Kl's `print` and C's `printf` share `stdout`.
- **C globals** (`extern var counter: i32;`, `extern let name: *raw u8;`):
  at the top level, with a type and no value; the C symbol is the name.
  Every read, write and `&` is `unsafe` (C may change it at any time); an
  `extern let` can't be written. Its type is plain C data: integers,
  `bool`, `f64`, C-like enums, raw pointers, structs and arrays of those
  (no views, owners, `Option`s, tuples, strs). Never a constant (no
  top-level value or array length from it); no attributes; not `errno` (C's
  is thread-local) nor a C function's or the runtime's name; one C global
  may be declared in several modules with the same type. Reads and writes
  are ordinary (not volatile), except a `wait until` condition's reads.
- **A library for C** (`klc build --lib FILE.kl [FILE.c...] [-o libNAME.a]`):
  a static archive of the program's code, its C files and Kl's runtime,
  and a C header (`NAME.h`: the `export fn`s' prototypes and the structs
  they use; for C and C++; never written over a file klc didn't write,
  an error). No `fn main`, `every` or `interrupt` (errors); a constructor
  sets the runtime up before C's `main`; `os.args()` is empty; a panic
  exits the C program (101); one Kl library per C program; not for bare
  metal, `klc run` or `klc test`.
- **Library `c`**: `c.string(s) -> box []u8` (a NUL-terminated copy),
  `c.ptr(b) -> *const u8`, `unsafe fn c.str(p) -> str` (through `strlen`),
  `c.str_in(b) -> str` (bounded by `b`), `c.malloc(n)`, `c.free(p)` (C's
  heap).
- **Checked builds**: memory klc didn't allocate isn't checked (except dead
  stack frames); a pointer into Kl's heap is, wherever it came from; Kl's
  `free` of C's memory panics.
- **Packed and aligned structs** (`#[repr(packed)]`, `#[repr(packed(N))]`,
  `#[repr(align(N))]`) have the layout of C's `__attribute__((packed))`,
  `#pragma pack(N)` and `_Alignas(N)`, and cross only through pointers.
- **Unions** (`union Num { i: i64, f: f64 }`): every field at offset 0, the
  size the largest field's rounded up to the alignment (the largest
  field's); fields of plain data (integers, `f64`, `bool`, C-like enums, raw
  pointers, arrays, structs and unions of those: no owners, views, strings,
  `Option`s, tuples or function values); at least one. A literal names
  exactly one field (the other bytes zero). Writing a field (`u.f = v`) is
  safe; reading one, `u.f += v`, `u.f.x = v` and `&u.f` are `unsafe`. No
  `==` (nor of a struct holding one), no struct patterns; printed `U { ..
  }`. `#[repr(C)]`, `packed` and `align(N)` as for structs. By value or
  pointer to C, as clang passes it; the borrow checker takes all of a
  union's fields as one place. C's anonymous unions are named fields in Kl.
- **Bitfields** (`mode: u8 bits 3`, C's `uint8_t mode : 3;`), in a struct
  or union: T an integer type or `bool`, N from 1 to T's bits; `_: T bits
  N` is an unnamed one (padding), `_: T bits 0` C's zero-width one. Laid
  out by the System V rules clang uses on every target (a bitfield in the
  current unit of T if it fits, else the next; a named one aligns the
  struct as T). Read as T (sign-extended when signed); a write keeps the
  other fields' bits and cuts a value too wide to the field's bits, as C
  does (a literal that doesn't fit is an error). No `&`, `offset_of`, or
  pattern naming one; not in a packed struct.

## Attributes and layout

Chapter 17.

```text
#[repr(C)]                     on a struct: C's layout (every struct has it already)
#[repr(packed)]                on a struct: no padding, alignment 1 (also #[repr(C, packed)])
#[repr(packed(N))]             on a struct: each field, and the struct, at most N-aligned
                               (N a power of two, 1 to 65536; C's #pragma pack(N))
#[repr(align(N))]              on a struct: at least N-aligned (N a power of two, 1 to 65536)
#[align(N)]                    on a top-level variable: at least N-aligned
#[unsafe(link_section = ".name")]
                               on a top-level variable: the ELF section it goes in
                               (not the toolchain's: .init_array, .text, .tdata...;
                               in .bss and .sbss only a variable starting as zero)
size_of(T)  align_of(T)  offset_of(T, field)       compile-time integers
p as u64                       a pointer's address (a view or raw pointer)
a as *raw T                    a raw pointer from a u64 address
```

- `#[repr(...)]` goes on a union too (chapter 16); `offset_of` of a union's
  field is 0, of a bitfield an error.
- A packed struct holds plain data (integers, bools, C-like enums, raw
  pointers, function values, arrays and structs of those), nothing
  `align(N)`; a pointer or slice to a field of it that may be misaligned
  (with `packed(N)`, one aligned beyond N) is an error (copy it into a
  local); its fields are read and written byte-wise where they may be
  misaligned.
- `packed` and `align(N)` don't go together; the heap (`alloc`, `[dyn]`,
  `clone`) gives an aligned type its alignment (`posix_memalign` beyond 8).
- `size_of` can't be used in a struct's or enum's own field types (their
  layouts are worked out first).

## The `cpu` library

Chapter 17; `use cpu;` (lib/cpu.kl). Intrinsics: klc emits the instruction.

| Function | Bare metal | Linux (user mode) | `unsafe` |
|---|---|---|---|
| `cpu.mfsr(cpu.Sr.X)` | every system register | `STATUS`, `TP`, `CYCLE` | |
| `cpu.mtsr(cpu.Sr.X, v)` | every one but `CYCLE` | no | yes |
| `cpu.cycle()` | yes | yes | |
| `cpu.wait()`, `cpu.delay(units)` | yes | no | |
| `cpu.fence()` | yes | yes | |
| `cpu.dcache_flush()`, `cpu.dcache_invalidate()`, `cpu.icache_invalidate()` | yes | no | |
| `cpu.dcache_clean_range(a, n)`, `cpu.dcache_invalidate_range(a, n)`, `cpu.icache_invalidate_range(a, n)` | yes | no | |
| `cpu.dcbz(a)` | yes | yes | yes |
| `cpu.tlbwi()`, `cpu.tlbr()`, `cpu.tlbp()`, `cpu.tlbinv()` | yes | no | yes |
| `cpu.syscall(n, a0, a1, a2, a3, a4, a5) -> i64` | no (no kernel) | yes | yes |

The register argument is a constant. On the PC each is the mock's (logged;
its TLB has 32 entries; `syscall` does `read`, `write`, `getpid` and
`gettid` as the PC's own and gives -38, ENOSYS, for the rest).

## The `atomic` library

Chapter 19; `use atomic;` or `use atomic.{Ordering};` (lib/atomic.kl), on
every target.

```text
enum Ordering { Relaxed, Release, Acquire, AcqRel, SeqCst }   the last value of an atomic operation
atomic.fence(o)                a fence (not Relaxed); cpu.fence() is fence(Ordering.SeqCst)
atomic.compiler_fence(o)       a fence for the compiler only (not Relaxed)
```

A load can't be `Release` or `AcqRel`, a store can't be `Acquire` or
`AcqRel`, a `compare_exchange`'s failure ordering can't be `Release` or
`AcqRel`; the ordering is a constant.

## The `collections`, `hash`, `process` and `ascii` libraries

`use collections;` (`HashMap<K, V>`, `HashSet<K>`, `StrMap<V>`, `StrSet`), `use hash;` (the `Hash`
trait and `Hasher`), `use process;` (Linux only: `Command`, temporary files) and `use ascii;`
(a lexer's character classes), each with the other modules a program uses: README's "Hash tables,
processes and ASCII" lists every item, and `klc doc --lib` has the pages. A table is an insertion-ordered
array of entries with a hash index beside it, so iterating it (`keys()` and `values()` are slices; there
is no `iter()` or `entry()`) gives the same order on every run and every target. `get(&k)` takes a
pointer, and a literal's address can't be taken: `let k = 3; m.get(&k)`. A `str` is not a key type:
use `StrMap` (the keys are copied when first inserted, lookups take a `str`) or `StrSet.intern`.

```kl
use collections;
use hash;

struct Point { x: i64, y: i64 }

impl hash.Hash for Point {
    fn hash(self, h: *hash.Hasher) {
        self.x.hash(h);
        self.y.hash(h);
    }
}
impl PartialEq for Point {
    fn eq(self, o: *const Point) -> bool { self.x == o.x && self.y == o.y }
}
impl Eq for Point {}

fn main() {
    var seen: collections.HashSet<Point> = collections.HashSet.new();
    seen.insert(Point { x: 1, y: 2 });
    let p = Point { x: 1, y: 2 };
    print(seen.contains(&p), "\n");
}
```
```text output
true
```

## The `fs` and `child` libraries

`use fs;` (Linux only: `lstat`, `read_dir`, `rename`, `chmod`, `fchown`, `readlink`, `exe_path`, and
`io_text`, which prints an `os.Error` as Rust's `io::Error` does) and `use child;` (Linux only: a
`Command` with any of the three standard streams, and other descriptors, piped, an environment and a
process group; `poll`, `try_wait`, `kill`, `set_nonblocking`, `read_exact`). README's "Files,
directories and child processes" lists every item. Like `process`, each is a module of its own, and
`use fs;` or `use child;` on bare metal is an error.

## Hardware syntax

```text
Dev.reg            Dev.reg.field          read as a value, assign to write
wait until cond;   wait change Dev.reg[.field] [from V] [within T ms|s else { ... }]
wait N ms|s;
wait Dev.reg = v;  wait Dev.reg[.field] [within T ms|s [else { ... }]]      a register with a `when` rule
task NAME { ... }        run a, b;   run;             (chapter 19)
shared queue Q: [N]T;   Q.push(e)   Q.pop()   wait Q [within T ms|s [else { ... }]]   Q.len   Q.lost
```

Register modes `R W RW`; attributes `consuming trigger shadowed linux waitable`;
then a rule, `when COND [keeps]`; fields `name: bit N` or
`name: bits HI..LO [as Enum]`. The board's devices are
`Rgb Seg7 Board Uart Timer Cache Perf Trng Blit Aes Gcm Vga`. See chapter 17
and `lib/board.kl`.

A device declared with a `device type` is a value of 8 bytes, its address: it can be
copied, passed, stored and compared with `==`, and the type can have methods. It has no
zero value (`take`, `alloc`) and no `Drop`. Any other
device isn't a value.

## klc

```text
klc build FILE.kl [FILE.c...] [-l NAME...] [-o OUT] [--target T] [--mmio linux|mock] [--emit-ll] [-g] [-O0..-O3] [--leak-check] [--checked]
klc run   FILE.kl [FILE.c...] [-l NAME...] [--mmio linux|mock] [-g] [-O0..-O3] [--leak-check] [--checked] [-- ARGS...]
klc test  FILE.kl [FILE.c...] [-l NAME...] [--target T] [--mmio linux|mock] [-g] [-O0..-O3] [--leak-check] [--checked]
          [--filter TEXT [--exact]] [--timeout SECONDS] [-- ARGS...]
klc fmt   [--check | --diff] PATH...          (format in place; chapter 22)
klc fmt   --stdin                              (standard input to standard output)
klc doc   FILE.kl [-o DIR] [--private]         (reference pages from doc comments; chapter 13)
klc doc   --lib [-o DIR] [--private]           (klc's libraries and the built-ins)
klc test  --doc (FILE.kl | --lib) [--filter TEXT [--exact]] [--timeout SECONDS] [--leak-check] [--checked]
klc gen-board MMIO_MAP.md OVERRIDES            (writes lib/board.kl to stdout)
klc lsp                                        (a language server on stdin/stdout; chapter 22)
klc lint  [-A|-W|-D NAME]... [--fix] [--config FILE] [--target T] [--mmio linux|mock] (FILE.kl... | --lib)   (lints; chapter 22)
klc lint  --list | --explain NAME | --names
```

| Option | |
|---|---|
| `FILE.c` | a C file to compile with the target's clang and C library and link (chapter 16) |
| `-l NAME`, `-lNAME` | link the library NAME (on bare metal, picolibc's) |
| `-o OUT` | the output (default: the input without `.kl`, or `.ll` with `--emit-ll`; `-` writes IR to stdout) |
| `--target` | `x86_64-linux`, `arm64-macos`, `klausscpu-linux` (default), `klausscpu-none` |
| `--mmio` | `linux` (the kernel driver; the default for `klausscpu-linux`) or `mock` (the default for `x86_64-linux` and `arm64-macos`, which has only it). Not for bare metal |
| `--emit-ll` | write LLVM IR instead of an executable (C files and `-l` aren't used) |
| `-g` | debug information (DWARF) for lldb and gdb; makes `-O0` the default level (chapter 22) |
| `-O0`..`-O3` | clang's level (default `-O2`, or `-O0` with `-g`) |
| `--leak-check` | count heap blocks and report what is left at exit, and the `os.File`s still open |
| `--checked` | a checked build: panic on use after free, double free, a bad `free`, stale views of a `[dyn]` or String that grew, and pointers into returned frames (chapter 6), which only `unsafe` code can do; slower, never reuses freed memory, implies `--leak-check` |
| `--lib` | `klc build` only: a static library for a C program (`libFILE.a`, with the C header `FILE.h` of its `export fn`s beside it) from a file without `fn main`; not for bare metal (chapter 16) |

`klc run` builds for the machine klc runs on (x86_64 on the PC, macOS on a
Mac, the board's Linux on the board) into a private temporary directory, runs the program
with the arguments after `--` (and klc's standard input), and exits with
its status. It takes no `-o`, `--target` or `--emit-ll`.

`klc test` (chapter 15) builds the `test fn`s of FILE.kl and the modules it
uses (not those of klc's libraries) into a test program, and runs each in
a process of its own (`--target klausscpu-none`: a klausscc emulator run of
its own), for this machine or bare metal only. It prints `ok    NAME` or
`FAIL  NAME (FILE:LINE:COL: MESSAGE)` per test (a module's tests are
`module.NAME`), then `N passed, M failed`, and exits with 0 only if every
test it ran passed (a `--filter` matching none is a failure). A test
passes only if it reaches its end: one that exits first (`os.exit`, any
status) fails, and with `--leak-check` or `--checked` so does one that
leaks. `--filter TEXT` runs the tests whose name contains
TEXT (`--exact`: is TEXT), `--timeout` sets each test's limit in seconds
(default 10), and the arguments after `--` are each test's. FILE.kl needs
no `main`; one it has isn't run.

`klc fmt` (chapter 22) formats Kl files in Kl's one layout: 4-space
indentation, canonical spaces, at most one blank line in a row, a `{` on
the line of what it opens; it keeps the line breaks, the comments and the
text of strings. Each PATH is a file (any name), or a directory: its `.kl`
files, recursively, but not in hidden directories or cache directories
(those with a `CACHEDIR.TAG`, as Cargo's `target/`). Without an option it
rewrites each file that changes (through a temporary file next to it,
renamed over it, with its permissions); `--check` lists the files that
would change and `--diff` shows how (a unified diff), both changing
nothing; `--stdin` formats standard input to standard output; `--` ends
the options. A file with syntax errors, a lone CR line ending (convert to
LF or CR LF), or that isn't UTF-8 is left alone with the errors shown; so
is a read-only file, and a missing path or anything that isn't a regular
file or directory is reported; klc fmt does the rest and exits with 1. A
symbolic link named on the command line is formatted through (its target
is rewritten, the link stays); a directory walk doesn't follow links. A
file with other hard links is left alone and reported (a new file would
part the links). The result always has the input's tokens and comments, in order
(klc fmt checks, and writes nothing if not: an internal error), and
formatting it again changes nothing. Formatting can move a panic's
position (its column, and its line when blank lines go or a `{` joins the
line before) and change the text a failed `assert(c)` prints (the
condition as written).

| Option | |
|---|---|
| (none) | rewrite the files that change, in place |
| `--check` | list the files that would change; exit status 1 if any would |
| `--diff` | show what would change as a unified diff; exit status 1 if anything would |
| `--stdin` | read standard input, write the formatted text to standard output (nothing on an error) |

`klc doc` (chapter 13) writes HTML reference pages from doc comments into
DIR (default `kldoc`): `index.html`, a page per module (FILE.kl's, the
modules it uses and klc's libraries it uses), `builtins.html` and a page of
each module's source. It documents `pub` items (all with `--private`, never
`test fn`s or handlers): functions, structs and fields, enums and
variants, constants and variables, a type's methods and trait
implementations under it (and "Automatic": the prelude's traits it has
without an `impl`, as klc's checker decides them from the declarations;
none for a type whose declaration klc refuses),
a trait's `impl`s of every module, and every device as a table of
registers. A struct's private fields are left out without `--private`, and its
declaration says so. The program must parse and its modules be found, but it isn't
type-checked: signatures are shown as written. The
pages are self-contained (styles, script and logo inside; no network) and
have a search box. Only the files it writes are replaced in DIR.
`--fragment F` writes one HTML fragment instead (the guide's appendix E);
`--source-url URL` then links each item to URL, the file's path and
`#LLINE`.

`klc test --doc` builds each Kl example of the doc comments of FILE.kl and
its own modules (`--lib`: of klc's libraries and the built-ins) as a
program for this machine and runs it, unless it is `no_run`; it passes if
it exits with 0 (and, with `--leak-check` or `--checked`, leaks nothing),
within `--timeout` seconds. An example without `fn main` (as tokens, not in
a comment or string) is the body of one; its items at column 0 (`use`,
`fn`, `struct`, `enum`, `impl`, `device`, `extern fn`, `pub`/`shared`
`let` or `var`) go before it, and a module's gets `use MODULE;`.
` ```kl fragment `, ` ```kl ignore ` and ` ```text ` blocks aren't
compiled; `no_run` and `kl,no_run` work as in rustdoc; `targets=x86,baremetal`
(`x86`, `linux`, `baremetal`) skips the example on other machines. It
prints `ok`, `FAIL` or `skip` per example and `N passed, M failed` (and
`, K skipped`), and exits with 0 only if none failed.

`klc lint` (chapter 22) checks each FILE.kl (with `--lib`, klc's libraries)
as `klc check` does, then reports the lints at `warn` as warnings and those
at `deny` as errors, each naming its lint and group. The level is the lint's
default, then the nearest `.kllint` (or `--config FILE`), then `-A`, `-W`
and `-D` (a lint or group; `-D warnings` denies what is left at `warn`),
then the attributes `#[allow(NAME)]`, `#[warn(NAME)]` and `#[deny(NAME)]`
around it. `--fix` applies the fixes that keep what the program does;
`--list`, `--explain NAME` and `--names` describe the lints.

Exit statuses of klc itself: 0 success, 1 a compile error or build failure
(or, for `klc test`, a failed test; for `klc fmt`, a file that would
change with `--check` or `--diff`, or one it couldn't format; for `klc
lint`, a lint at `deny`), 2 a usage error, 128 for `klc run` when the
program was killed by a signal.

### Toolchains

| Target | Compiler | Overridden by |
|---|---|---|
| `x86_64-linux` | `clang` from PATH | `KLC_CLANG` |
| `arm64-macos` (on a Mac only) | `clang` from PATH, else `/usr/bin/clang` | `KLC_CLANG` |
| `klausscpu-linux` (from the PC) | `../klausscpu-runtime/linux/rustc/klausscpu-clang` | `KLC_KLAUSSCPU_CLANG` |
| `klausscpu-none` | `../klausscpu-llvm/build/bin` clang and ld.lld; `../klausscpu-runtime` with `picolibc-install` | `KLAUSSCPU_LLVM_BIN`, `KLC_KLAUSSCPU_RUNTIME` |
| on the board | `clang` from PATH (`/opt/llvm/bin`) | `KLC_CLANG` |

A program's C files are compiled by the same compiler with the target's C library:
glibc on the PC, macOS's on a Mac, the board's musl sysroot, picolibc's headers on bare metal.

### Environment variables

| Variable | Used by | Meaning |
|---|---|---|
| `KLC_CLANG` | klc | the clang for the machine klc runs on |
| `KLC_KLAUSSCPU_CLANG` | klc | the cross clang for the board's Linux |
| `KLAUSSCPU_LLVM_BIN` | klc | bare metal: the directory with clang and ld.lld |
| `KLC_KLAUSSCPU_RUNTIME` | klc | bare metal: the klausscpu-runtime checkout, or the kit |
| `KLC_HOST` | klc | `x86_64-linux`, `klausscpu-linux` or `arm64-macos`: behave as on that machine (tests) |
| `KLC_KLAUSSCC` | `klc test` | bare metal: the klausscc emulator (default: the checkout next to klc's, else `klausscc` on PATH) |
| `KLC_TEST` | a test program | the number of the test to run (`klc test` sets it) |
| `KL_MMIO_LOG` | the mock | a file for the access log (default: stderr, each line prefixed `mmio: `) |
| `KL_MMIO_MOCK` | the mock | initial registers `A=V`, scripted changes `A@N=V`, bytes typed into the UART `uart=HEX`, `wait=enotty`, `wait=eperm`, comma-separated |

## Panics and exit codes

A panic prints `panic at FILE:LINE:COL: MESSAGE` on stderr (on the UART bare
metal) and exits with status 101 (bare metal: halts with 101 in `r12`). A
program that returns from `main` exits with `main`'s `i32`, or 0; a `main`
returning `Result<(), E>` prints `error: ` and the error on stderr for an
`Err` and exits with 1 (chapter 14); `os.exit(code)` exits with `code` (0
to 255; another panics). A call of an `extern fn ... -> !` that returns
all the same stops the program (a trap: SIGILL on x86_64).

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
| ``called `unwrap` on `None` `` | `o.unwrap()` on `None` (chapter 9) |
| ``called `unwrap` on an `Err` value`` | `r.unwrap()` on an `Err` |
| ``called `unwrap_err` on an `Ok` value`` | `r.unwrap_err()` on an `Ok` |
| the message given | `o.expect(message)` on `None` (on an `Err`: then `: ` and the error) |
| `assertion failed: COND` | `assert(COND)` was false (`assert(c, msg)`: the message) |
| `assertion failed: left == right` and the two values | `assert_eq` (or `left != right`, `assert_ne`) |
| `the test returned Err(E)` | a `test fn` returning a `Result` returned an `Err` (`klc test`) |
| `alloc with a negative length` | `alloc([]T, n)` with `n < 0` |
| `N is no variant of E (`as E`)` | `n as E` with no variant of value n (`E.from_int(n)` gives `None` instead) |
| `step_by needs a step above 0, not K` | `for i in (a..b).step_by(k)` with `k <= 0` |
| `no arm of the match matches the value (...)` | a `match` with nested patterns and no `_`, on a zeroed value whose tag, inside, is no variant's |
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

This program makes fifteen of them. Each line below is checked against the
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
    let q = P { x: 1 };
    let v = if n > 0 { 1 };
    nope();
    let bad = 3 < 4 < 5;
    let t = Dir.North;
    let u = "1" as bool;
    let w: [3]i64 = [1, 2];
}
```
```text error
error: mismatched types for `+`: i32 and i64 (convert one with `as`)
error: cannot assign to `n`, which is not declared with `var`
error: literal 256 is out of range for u8 (0..=255)
error: non-exhaustive match: `i64.MIN..=0`, `2..=i64.MAX` not covered
error: `add` takes 2 arguments but 1 was given
error: unknown name `undefined_name`
error: cannot take the address of a temporary value; store it in a `var` first
error: mismatched types: expected i32, found str
error: missing field `y` in `P` literal
error: `if` without `else` can't produce a value (found i64)
error: unknown function `nope`
error: comparison operators cannot be chained (`<` after `<`); use parentheses
error: unknown name `Dir`
error: cannot cast str to bool (`as` converts between integers and f64, bools and C-like enums to integers, and integers to bools and C-like enums)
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
| `` `s` is dropped here, at the end of its block, while a view of it is in use `` | the view outlives its owner: declare `s` where the view is used, or copy out what you need (see "Drops") |
| `cannot move this T out of an element of an array` (or of a view's target, or a global) | `take(&xs[i])`, `swap`, or `clone` |
| `` cannot move `x` here: a deferred statement uses it `` | drop the `defer`, or `take(&x)` |
| `cannot append to `xs` while a view of `xs[..]` is in use` | finish with the view first, or keep an index |
| `cannot use `x` while a writable view of `x` is in use` | finish with the writable view first |
| `` this tuple holds two views of `*n`, and one of them is writable `` (also "this gives the tuple `t` two views ...") | a tuple's views are apart: keep one view of the place in the tuple and make the other from it where it is used, or put a copy of the value in its place (chapter 6) |
| `` cannot use `v` while a writable view of `v` is in use ``, "from the view `at` returns" (at `add(&*at(&v, 0), peek(&v))`) | an argument made through a view (a call's, a variable's) keeps what it views in use until the call: work the later argument out first, into a local, or read through the same view (chapter 6) |
| `the field `S.f` can't be a view` | store an index or an owner instead |
| `can't store this str in the field ...` | the str must be static (a literal, a constant): use a String |
| `` `f` returns a view (*T), but has 2 view parameters it could view `` | the one-input rule: return an index, an owner, or a value |
| `` `f` returns a view of `x`, a local variable `` | return the value (a copy or an owner) instead |
| `can't dereference a raw pointer outside an `unsafe` block` | `unsafe { ... }`, after checking it yourself |
| `calling the C function `f` needs an `unsafe` block` | `unsafe { f(...) }`: the compiler can't check what C does |
| `calling the unsafe fn `f` needs an `unsafe` block` | make sure of what `f`'s doc comment asks, then `unsafe { f(...) }` |
| `the extern fn `f` returns a writable view (*u8) of what its read-only parameter `s` views` | return `*const u8`, or `*raw u8` for C's memory |
| `` `malloc` is a C library function klc's runtime calls `` | an `export fn` can't take that name: rename it |
| `the extern fn `f` can't pass str (parameter `s`) to or from C` | a type C doesn't have: the message's help says what to use (`*const u8` and `c.string`, a pointer and a length, a raw pointer) |
| `` `f` is a C function (`extern fn`): it can only be called `` | wrap it in a Kl function to use as a value |
| `the C function `f` is declared twice with different types` | C names are global: declare it the same way everywhere |
| `` `printf` is a variadic C function (`...` in C's declaration), so its `extern fn` must say so `` | add `, ...` after its named parameters |
| `a str can't be passed through `...` to the C function `printf`` | integers, f64 and pointers go through `...`: the help says what to pass (`c.ptr` of a `c.string` for `%s`) |
| `the integer literal N doesn't fit in C's `int`` | an untyped literal (or expression of literals) through `...` is an `i32`: `N as i64` for `%ld`, `0xN as u32` for `%x` |
| `a library for C (`klc build --lib`) has no `main`` | the C program has its own: rename it, and `export fn` what C calls |
| `using the C global `x` needs an `unsafe` block` | `unsafe { ... x ... }`: C may change it at any time |
| `the C global `x` can't hold a view (*const u8)` | declare it a raw pointer, `*raw u8` |
| `slicing a raw pointer needs an end` | `p[..n]`: a pointer doesn't know its length |
| `only the outermost `*` or `[]` converts to `const`` | `[]*T` isn't `[]*const T`: make the inner types match |
| `literal N is out of range for T` | the constant doesn't fit the type |
| `expected f64, found an integer literal` | write it as a float: `2.0`, not `2` |
| `cannot cast f64 to bool` | compare instead: `x != 0.0` |
| `a float literal can't be a pattern` | compare in a match guard (`x if x == 1.5 =>`) or with `if` |
| `non-exhaustive match ...` | add the missing arms, or `_` |
| `this pattern is never reached` | a pattern after a catch-all, or a repeated one |
| `` `North` here is a new name that matches every value `` | write `Dir.North` |
| `lower range bound must be less than or equal to upper` | the range matches nothing (`5..=1`, or `3..3`, which leaves out 3): swap or widen it |
| `` `x` can't be bound here: `s @` moves the whole value ... `` | the part would move twice: `_` there, and take it from `s` in the arm |
| `` `..` can only be used once per tuple pattern `` | one `..` stands for all the values not matched |
| `multiple patterns overlap on their endpoints` (warning) | `0..=10` then `10..=20`: write `0..10` if the ranges are meant to be apart |
| `functions can only be declared at the top level` | move it out; pass context as parameters |
| `X is write-only / read-only` | wrong direction for the register's mode |
| `N is too wide for the B-bit field` | the constant doesn't fit the field |
| `can't be used in a klausscpu-linux program` | the register isn't on the Linux whitelist |
| `` `count` is used by the `every` handler and used by the main program, so it must be `shared` `` | declare it `shared var` |
| `` `count += 1` can lose an update: the `every` handler writes `count` too `` (and `` `count = ...` can lose an update: the value reads `count` ``) | an atomic operation (`count.fetch_add(1)`), or the statement in `critical` (chapter 19) |
| `` copying all of `ring` can see the handler's update half done `` (and `` writing all of `ring` can be seen half done ``) | `critical { ring }`, or one element at a time (chapter 19) |
| `` the shared struct `last` can be used only in `critical` or in a handler `` (a tuple, an enum with values, an array of structs too) | copy it: `critical { last }`; or do the work in `critical` (chapter 19) |
| `` can't point to the shared variable `ring` here `` (and `` can't slice ``) | do the work in `critical`, or copy the value into a local |
| `` this view of `ring` is still in use after `critical` ends `` | use it inside the block, or copy the value out |
| `` a `shared` variable can't have type String `` | no owners, views or functions in one: numbers, `bool`s, enums, and structs, tuples and arrays of those |
| `` `append` can't be used in an interrupt or `every` handler `` | no heap in handlers |
| `` `interrupt` handlers are for bare metal only `` | use `every N ms` under Linux |
| `a top-level variable's initial value must be a constant` | no calls; only `let` constants, not `var`s |
| `` the constant `A` depends on itself: `A` uses `B`, which uses `A` `` | break the cycle |
| `an array length must be a constant ...` | use a literal or a `let` constant; for a run-time size, `alloc([]T, n)` or `[dyn]T` |
| `` `break` with a value only works in `loop` `` | `while` and `for` give no value: store it in a variable, or use `loop` |
| `` unknown label `'x`: no enclosing loop has it `` | a label names a loop around the `break` or `continue` |
| `mismatched types for `==`: [3]i64 and [2]i64` | `==` needs one type (or arrays, slices and `[dyn]` of one element type, or str and String) |
| `` the queue `events` isn't a value `` | use `events.push(e)`, `events.pop()`, `events.len`, `events.lost` or `wait events` (chapter 19) |
| `` this `wait` can never end ``, `` can only time out `` | nothing can arrive in the queue there: no handler pushes to it, or interrupts are off; `q.pop()` doesn't wait |
| `` `wait` for a time can't be used here `` | in a handler, in `critical` or in a function they call: everything would stand still for that time |
| `` `wait` takes `ms` or `s` `` | there is no `wait N us`; watch `cpu.cycle()` on bare metal (chapter 17) |
| `` `run` can't be used here `` | it is in a task, a handler or `critical`: only `main` starts tasks (chapter 19) |
| `` is a task: only `run` starts it `` | a task isn't called: `run blink;`; what a function needs too goes in a function |
| `` overflowed its stack of `` (at run time) | a task calls itself too deeply, or has a very large local array: use the heap or a top-level variable |
| `` deadlock: every task is waiting `` (at run time) | each waits for what only another could do; the lines below it say where |
| `` this `wait until` can never end `` | it waits for a shared variable where nothing can change it |
| `the method `T.f` takes `var self`, a writable view, but ...` | call it on a `var` (or a `*T`), or declare the method `self` if it only reads |
| `` `len` is a method of `T`, so it must be called `` | `p.len()`; `T.len` is the function value |
| `` `new` is an associated function of `T` (it has no `self`) `` | call it on the type: `T.new(...)` |
| `struct `T` has no method `f`` / `` `T` has no function `f` `` | the note lists its methods and fields, or its functions |
| `type i64 has no method `f`` | methods are only on structs and enums |
| `` `T` has a field `x`, so it can't have a method of that name `` | rename the method (or a variant, for an enum), or make the field private, if it can't be called |
| `` `T` has two functions named `f` `` | one name per function of a type, across its `impl` blocks |
| `methods of `m.T` can only be defined in module `m`` | add the method there, or write a function here |
| `` the method `f` of `m.T` is private to module `m` `` | add `pub` to it in `m` |
| `` the field `f` of `m.T` is private to module `m` `` | add `pub` before it where the note says (`pub f: i64`), or use a method; a library's field: a method |
| `` `m.T` can't be built here: its field `f` is private to module `m` `` | call a function of `m` that makes one (the help names some), or make its fields `pub` |
| `this pattern doesn't name every field of `m.T`, and some are private to module `m`` | end the pattern with `..` |
| `a receiver is `self`, `var self` or `self: Self`` | write one of those as the first parameter |
| `the method `T.f` takes `var self`, which needs a place to change, and this T is a temporary value` | store it in a `var`, then call |
| `a device register has no address to point to ..., so the method `T.f` (`var self`) can't change it` | read the register into a `var`, call, write it back |
| `` `self` is a method's receiver, and this function has none `` | an associated function has no `self`: give it a receiver or a parameter |
| `` `self` can't name a variable `` / `` `Self` can't name a field `` | the two names are reserved: pick another |
| ``can't tell which `Option` type `None` is here`` | give the variable a type (`let x: Option<i64> = None;`), or use it where the type is known |
| ``mismatched types: expected T, found `None`, a variant of `Option` `` | `None` (or `Ok`, `Err`) where an `Option` (or `Result`) isn't expected |
| `` `?` returns early from `f`, which doesn't return an `Option` or a `Result` `` | handle it here (`match`, `if let`, let-else), or make `f` return one |
| ``` `?` can't return this error: it is E1, but `f` returns Result<T, E2> ``` | `?` converts with `From`: `impl From<E1> for E2`, or `match` the error and return an `Err` of `f`'s type |
| `` `?` takes the value out of T, which owns memory and is reached through a view `` | `take(&...)?`, or `match` it to look at the value |
| `the `else` block of a let-else must not finish` | end it with `return`, `break`, `continue` or `panic(...)` |
| `this pattern matches every value, so `if let` has nothing to test` | use `let`, or a variant's pattern |
| ``` `map` keeps its closure (in an `iter.Map`), so the closure can't hold a view ``` | the receiver's `impl` overrides `map` and keeps its closure (the note says how): a consumer (`fold`, `for_each`, `any`, ...), a `let` copy or `move`, as the help says |
| ``` `keep` keeps its `T`, so the iterator given for it can't hold a view ``` | `keep`'s `T` doesn't admit views (the note says the first use that keeps it): use the adapter where it is made, or `move` what its closure needs |
| ``` an `Option` can't hold this iterator, which is both an owner and a view: `iter.Map<..>` ``` (or, through a generic function, ``` an `Option` can't both be an owner and hold a view ```) | an iterator is an owner (it moves); one holding a closure that holds a view can't be put in an `Option`, a tuple or a closure: use it where it is made (`.sum()`, a `for` loop) |
| ``` this `Pair` holds two views of `n`, and one of them is writable ``` | a view instance's fields are apart, as a tuple's elements: give each its own view |
| ``` can't tell what `collect` builds here ``` | `collect` builds the type expected: `let v: [dyn]i64 = ...` or `.collect.<[dyn]i64>()` |
| ``` `String` isn't `FromIterator<i64>`, so `collect` can't build it from these values ``` (and `[dyn]u8`, `box []i64`, `Result<..>` with another error type) | the note says what the iterator gives and the help the fix: `.map(|x| format(x))`; `(0 as u8)..5` or `.map(|x| x as u8)`; collect into a `[dyn]`; collect into the iterator's error type |
| ``` `Option<Bag>` can't be collected here: a `from_iter` it uses keeps its iterator ``` | the note names the `from_iter` that keeps its iterator (in a struct with a `Drop`, a `box`, an array): don't keep it, or collect without an adapter holding a view closure and not inside an `Option` or `Result` |
| ``` `unzip` needs an iterator of pairs ``` / ``` `I.Item` isn't known to be a pair ``` | give it `(a, b)` items, or bind `I: Iterator<Item = (A, B)>` |
| ``` `iter.Enumerate<..>` has no method `rev`: it isn't `DoubleEndedIterator` ``` | `enumerate`, `zip`, `take`, `skip` and `step_by` don't go backwards (no `ExactSizeIterator`): collect it first, then `v.into_iter().rev()`; a type of yours: `impl DoubleEndedIterator` with `next_back` |
| ``` `pop` changes the `[dyn]`, and `ro` is read-only ``` / ``` ... this [dyn]i64 is a temporary value ``` | declare it with `var`; put the temporary in a `var` first |
| ``` `pop` can't give out an element of a `[dyn]str` ``` | read the element first, then `truncate` |
| ``` `push` adds one value ``` | `append(&w, a, b)` adds several |
| ``` `sort` orders the elements by `Ord`, and `P` isn't `Ord` ``` | `sort_by` with a comparison, or `sort_by_key` with a key that is `Ord` |
| ``` mismatched types: expected Option<u8>, found Option<i64> ``` (after `Some(1).map(..)`) | give the receiver its type first: `let o: Option<u8> = Some(1);` |
| `can't infer the type of `x`: write `\|x: i64\|`` | a closure's parameters come from an `Fn` bound or a `fn` type expected; write the type |
| ``calling `f` changes it (it is `FnMut`), so it must be a `var` `` | `var f = f;` (a parameter), or declare it `var` |
| ``... is `FnMut`, but `apply` needs `Fn(i64) -> i64` of `F` `` | the closure changes what it captures: give it to an `FnMut` parameter, or don't write in it |
| ``this closure captures `k`, so it isn't a `fn(i64) -> i64` `` | pass `k` as a parameter, or take `F: Fn(i64) -> i64` |
| ``mismatched types: expected {closure@...}, found {closure@...}`` | each closure has its own type: use a `fn` type when neither captures |
| ``... keeps its `F`, so the closure given for it can't hold a view`` | `move` (or `let x = x;` first) so the closure copies what it reads; a closure that writes a `var` goes to a function that only calls it, or a loop |
| ``this closure would hold a view of `n` and own `s` ...`` | `move`, or take what it needs from `s` first: a closure, like a tuple, holds views or owners, not both |
| ``the closure would need a view of `cur`, which is itself a view`` | make it a `let`, or write `move` (not for an owner holding views, which can't be moved in: make it a `let`) |
| ``can't work out the closure's return type`` | write it: `\|x\| -> Option<i64> { ... }` |
| ``cannot use `n` while a writable view of `n` is in use`` (a closure) | a closure that views `n` borrows it until its last call: call it first, or read `n` into a local first |
| `the field `S.o` can't be an Option<*const T>: it holds a view` | an `Option` of a view is a view: store an index or an owner |
| `a `Result` can't hold both an owner (...) and a view (...)` | make the error an owner too, or return an index |
| `` `None` can't name a variable `` | `Some`, `None`, `Ok` and `Err` are the built-in variants: pick another name |
| `the field `S.x` can't be (): it holds nothing` | a `()` is never stored or passed (chapter 4): leave it out |
| `` function `f` is declared `-> !`, but its body can reach its end `` | end it in `panic`, a `-> !` call or a `loop` without `break` |
| `` module `os` is for programs under Linux, and this one is built for bare metal `` | `use uart;` for the UART, or build for `klausscpu-linux` |
| `` `f` is a `test fn`: only `klc test` runs it `` | move what the test and the program share into an ordinary function |
| `a `test fn` returns nothing or a `Result<(), E>`` | check the value with `assert_eq` in the test instead |
| `` `format` can't be used in an interrupt or `every` handler `` | `format` allocates: `print` the values instead (also in a `fmt` or a trait method the handler reaches) |
| `` `impl Shape` is missing the method `name` `` / `` `perimeter` isn't a method of trait `Shape` `` | write each required method once, and no others |
| `` `area` doesn't have the signature of `Shape.area`: the trait's takes `self`, this one `var self` `` | the receiver, parameters and result must be the trait's, with `Self` replaced |
| `` `Blob` isn't `Shape`, which `total` needs of `T` `` | write `impl Shape for Blob`, or call it with a type that has one |
| `` the method `area` needs `T: Shape` `` | add the bound to the generic function, as the help says |
| `` `go` is a method of both `Go` and `Run` for a `Square`: say which `` | `Go.go(&x)` or `Run.go(&x)` (`Go.go(x)` for a `self: Self` method) |
| `` a `Blob` has no method `area` here `` (and the trait has it) | `use` the module that declares the trait |
| `` `impl shapes.Shape for geo.Point` must be in the module of the trait or of the type `` | move the `impl` to `shapes` or to `geo` (the orphan rule) |
| `` `impl Shape for box Node` is for one instance of a generic type `` | `impl<T: Shape> Shape for box T`: an `impl` is for all of a type |
| `` `Bounded` can't be implemented for a `*const Square`: it is a view `` | implement it for the type the view points to, or for `String` |
| `` `dyn Shape` has no size: put it behind `box`, `*` or `*const` `` | write `box dyn Shape` (an owner) or `*const dyn Shape` (a view) |
| `` `Sq` isn't `Shape`, which `box dyn Shape` needs `` | write the `impl Shape for Sq`, or convert another type |
| `` `fold` can't be called through a `dyn Shape`: it is generic `` | call it on the concrete type, or give the trait a method taking `self` that does it |
| `` a `box` keeps this closure, and it views `n` `` | make the closure `move`, keep the state in it, or pass it as a `*dyn FnMut(..)` |
| `` `Ord` can't be a `dyn` type `` | a trait object of a trait without `Self` in its methods' arguments: write one for the job |
| `` `free` of a `box dyn Shape` could leak what it owns `` | `drop(b)` |
| `` a trait has no `where` clause ``, `` a struct has no `where` clause `` | not in Kl: a trait's requirements are its supertraits and associated types' bounds, a struct's parameters take no bounds |
| `` a trait's type parameter takes no bounds ``, `` an associated type has no default ``, `` an associated type takes no parameters `` | the bound goes on the function or `impl` that needs it; every `impl` gives the type; no generic associated types |
| `` an associated constant is written `let NAME: T`, Kl's constant, not `const` `` | write `let` |
| `` an `impl` gives an associated type its value inside its braces, not in its header `` | `type Item = u8;` in the braces |
| `` a bound can't bound an associated type inside its arguments (`Item: ...`) `` | write `where I.Item: Ord` |
| `` Kl has no default type arguments `` | on a struct, enum or function: give `T` at each use (traits have them) |
| `` `impl Shape` is missing the associated type `Unit` `` / `` ... the constant `SIDES` `` | an `impl` gives every associated type and every constant without a default |
| `` `S` has no associated type `Unti` ``, `` `Colour` isn't an associated type of trait `Shape` `` | the name the bounds or the trait declare |
| `` `T.Output` could be `ops.Add`'s or `ops.Mul`'s: say which `` | the qualified form `<T as ops.Add>.Output` |
| `` `I.Item` isn't known to be `u8`, which `bytes` needs (`Item = u8`) `` | bound it: `I: Iterator<Item = u8>` |
| `` `S.Unit` is bound to two types: `i64` and `u8` `` / `` `A.Out` is defined through itself `` | one value for a binding; no cycle of associated types |
| `` `MAX` is a variant of `E`: `E.MAX` would mean the variant `` | rename the trait's constant, or reach it as `<E as Bounded>.MAX` |
| `` `impl Conv<i64> for W<T>` conflicts with `impl Conv<T> for W<T>` for a `W<i64>` `` | two `impl`s of one trait that could apply to one type: narrow one |
| `` `impl From<Sq> for Sq` conflicts with klc's `impl<T> From<T> for T` `` | every type converts from itself already: remove it |
| `` `Into` isn't implemented: implement `From<Tri> for i64`, and `Tri: Into<i64>` follows from it `` | write the `From` (the target's, in the module of the type or the target) |
| `` `impl ops.Add<u8> for i64` must be in the module of the trait, of the type, or of a type among the trait's arguments `` | no module owns it: give the trait a type of your own as an argument |
| `` can't tell which `impl Conv<_> for Fx` this is: `Fx` has it for `i16` and `u8`, and the literal `300` could be either `` | give the argument a type: `let n: i16 = 300;` |
| `` `Fx` isn't `Conv<i64>`, which `Conv.conv` needs of `Self` `` | write the `impl`, or pass what the `impl` takes |
| `` can't infer what `x.into()` converts to ``, `` `u8` isn't `From<i64>`, which `From.from` needs of `Self` `` | give the result a type (`let y: TYPE = x.into();`) or write `TYPE.from(x)`; a literal receiver is an `i64` |
| `` `i32` doesn't convert from an `i64`: `into()` is `i32.from(x)` `` | write `i32.from(...)`, whose literal takes the type `i32` converts from; or `try_from`, or `as` |
| `` operator `+` can't be applied to P ``, `` cannot negate a value of type P `` | `impl ops.Add for P` (`ops.Neg`); in generic code the bound `T: ops.Add<Output = T>` |
| `` `+=` needs `M: ops.AddAssign` `` | `impl ops.AddAssign for M`: `+=` never falls back to `a = a + b` |
| `` a `Ro` can't be written through `[]`: it implements `ops.Index`, not `ops.IndexMut` `` | implement `ops.IndexMut` too (for each type a nested `g[i][j] = v` goes through) |
| `` cannot write through `[]` into `g`, which is not declared with `var` `` / `` ... into what `p`, a read-only pointer (*const Grid), points to `` | a `var`, or a writable `*Grid` |
| `` cannot use `g` while a writable view of `g` is in use `` (at `g[i] += f(&g)`) | `index_mut`'s view is in use from its call: work the value out first |
| `` a constant can't call `Fixed`'s `ops.Add`: write its value `` | an associated constant is a constant expression: no operators of yours, no calls |
| `` `A` must be a constant (it divides by zero) `` / `` the constant `Q.D` must be a constant (it divides by zero) `` | an associated constant is worked out when the program is compiled (the second: for that type) |
| `` an array length must be a constant (a trait's associated constant isn't one here ...) `` | use an inherent constant (`impl P { let A: i64 = 3; }`) or the value |
| `` the method `into` needs `T: Into<U>` `` | add `where U: From<T>` (or the bound `T: Into<U>`) |
| `` `Ord` needs `PartialOrd`: write `#[derive(PartialOrd, Ord)]` `` | derive both, or implement `PartialOrd` |
| `` `Version` can't derive `PartialOrd`: its field `tag` is a `Tag`, which isn't `PartialOrd` `` | derive it on `Tag` too, or implement the order by hand |
| `` `Real` can't derive `Ord`: its field `r` is an `f64`, which isn't `Ord` `` | derive `PartialOrd` only |
| `` operator `<` can't be applied to Pt `` | `#[derive(PartialOrd)]` on `Pt`, or write `impl PartialOrd` |
| `` `Named` can't be `Copy`: its field `name` owns memory `` | `Copy` is checked, not made: drop the derive |
| `` `Dbg` implements `Debug` twice `` | a derive and an `impl` (or two of either) of one trait |
| `` `impl Drop for G<T>` can't bound `T`: a `Drop` is for every `G<T>` `` | remove the bounds; cleanup that needs one goes in a method called before `drop` |
| `` `clone` can't copy a `CBuf`: it has a `Drop`, and a copy of its bytes would run its `drop` twice `` | `impl Clone for CBuf`, or lend the value |
| `` `D` can't be `Clone`: it has a `Drop` `` (`#[derive(Clone)]`) | remove the derive and write `impl Clone for D` |
| `` `==` gives `T` the type `Wrap<T>` on a path that comes back to it `` | keep the type arguments the same around the cycle (also `<`, `clone`, `drop`, printing) |
| `` this call would make an instance of `deep` 128 calls of it deep in a recursion whose types change `` / `` ... too many instances of recursion whose types change: more than 400000 cost units `` | each instance makes other, bigger ones (through a call on a type parameter, or an associated type): keep the types the same |
| `` `swap` gets two writable views of `vn` `` | one of them was made by a call (`vn[i]` through `index_mut`), which may move what the other views: swap through one view, or with `take` and a local |
| `` `Drop`'s `drop` isn't called directly: `drop(x)` runs it and then frees what `x` owns `` | write `drop(x)` |
| `` `drop` frees what an owner holds, and a `str` is a view, which owns nothing `` | drop an owner; `free` a raw pointer in `unsafe` |
| `` the `every` handler drops a `String` here, through generic code, and that frees memory `` | no `drop` of a type that owns memory in a handler |
| `` a view of `L`, a top-level variable that owns memory, is in use across this call to the `impl Display for P` that `print` may run `` | finish with the view before printing a type with its own `impl` |
| `` a `Formatter` is no value: it exists only behind a `*Formatter`, the parameter of `fmt` `` | write with `f.write(...)` in a `fmt` |
| `` a `*Formatter` can't be held in another value ``, `` a `Formatter` can't be a type argument ``, `` `==` can't be applied to a `*Formatter` `` | use `f` only as above: write to it, or pass it to another `fmt` |
| `` `f` is an os.File, which owns an open file `` | a File moves, and `close` takes it: open the file again, or lend it (`*os.File`) |
| `` `clone` can't copy an os.File `` | a copy would close the file twice: lend the File instead |
| `can't point to this u32: it is in the field `len` of the packed struct `H`, which may be misaligned` | copy the field into a local, and assign it back |
| `the packed struct `H` can't hold the field `f` ...` | a packed struct holds plain data, nothing `align(N)` |
| `a struct can't be both `packed` and `align(N)`` | put the packed struct in an aligned one, or align the variable (`#[align(N)]`) |
| `` `fetch_add` is an atomic operation: it works on a `shared` variable, or through a pointer `` | declare it `shared var`, or use `+=` on a variable only this code uses |
| `` `cpu.mfsr(Sr.EVEC)` needs supervisor mode, and a klausscpu-linux program runs in user mode `` | build for bare metal; under Linux only STATUS, TP and CYCLE are readable |
| `` `cpu.mfsr` needs the system register as a constant `` | write `cpu.Sr.NAME`: the register is part of the instruction |

## Known limitations

- **f64** (chapter 2) is the one floating-point type: no `f32`. The C
  library's functions (`sin`, `exp`, `ln`, `powf`, ...) may differ in the
  last bit between the PC, the board's Linux and bare metal (and between
  `-O0` and `-O2` on one target: LLVM computes a call on constants with
  the PC's C library), and so may a NaN's bits from arithmetic. No `match` on floats, no atomics on them, no
  float register types. Printing is Rust's `{}` (top), `{:?}` (inside
  values), `{:.N}` (`fmt.fixed`), `{:e}` (`fmt.sci`) and `{:.Ne}`
  (`fmt.sci_fixed`); no `{:E}` (upper case) and no `+` flag. On KlaussCPU every operation is a software routine (tens to
  thousands of instructions).
- **Hardware** (milestone H): atomic operations are atomic only against
  this core (not DMA); an ordering is a constant (Rust also takes one chosen
  at run time); no atomics on f64 or C-like enums, and no `fetch_not` on a
  bool (`fetch_xor(true)` is the same); no packed or aligned struct by value across
  C; no variable at a fixed address (use `ADDR as *raw T`); LR/SC aren't
  intrinsics of their own (the atomic operations use them under Linux).
- **Modules are simple**: a program is compiled whole (every module, every
  time); no glob imports, no re-exports (`pub use`).
- **Lifetimes** (appendix A): one or two lifetimes per struct or enum
  (not two in one place), none in a
  trait's methods, a global's type, a `fn` type or a `where` clause's type
  (`where T: 'a` is read and ignored; `'a: 'b` goes in the generics), no
  `+ 'a` on a trait object but at the top of a parameter's or result's type, no written lifetime on a
  `str` kept in storage (`*str<'a>` inside a tuple or a field); a view of a
  variable's text (`&x`) captured, put in a tuple or struct, or given to a
  parameter whose `str` is `'static`; no bound `'x: 'static`; a setter in
  a trait's method, a closure or an `export fn`, or as a function value; a
  store of a view made through what `self` holds (`self.p = &self.v[0]`)
  or of a writable view moved across parts.
- **Generics and traits** (chapters 10, 11 and 12): no default type
  arguments on structs, enums or functions, const generics, generic
  constants or `str` type arguments; a generic body can't `free` a `T` (it can `drop` one); klc's
  libraries have little generic code. **Trait objects** (chapter 11):
  a `box dyn` that holds views (Rust's `Box<dyn FnMut() + '_>`) stays in
  its function (holders, above), no field holds a `*dyn`
  (lifetimes), no upcasting (`box dyn Grow` to `box dyn Shape`), no
  `impl` for `dyn Tr` or `box dyn Tr` (so a `box dyn Shape` isn't a
  `Shape`), no `dyn A + B`, no downcasting, no operators, `[]` or `?`
  through one, no `*raw dyn`, none across C; a callback table of boxes
  can't be shared with an interrupt handler or called through a global
  across a call; erasing a generic body's `F` to a `*dyn` keeps `F`, so a
  closure that views a variable can't be given for it; a `*dyn` is no type
  argument of a parameter that stores (one the function only calls takes
  a `*dyn FnMut`/`*const dyn Fn`); the
  conversion infers no type parameter (`run.<i16>(&c, 5)`). **No blanket
  `impl`s** (`impl<T: A> B for T`; `Into` and `TryInto` are klc's rules
  from `From` and `TryFrom`), or `impl`s for one instance (`Stack<i64>`), no
  `impl` for a view (`str`, `*T`, `[]T`: so no trait method on a `str`;
  use a String) and none of a prelude trait for a built-in type. No
  generic associated types, defaults for associated types, or bounds in
  an associated type's position (`Iterator<Item: Ord>`); associated
  constants are never array lengths (no const generics), a trait's not
  even at a concrete type (nor a top-level variable's value) and an inherent
  constant isn't allowed in a generic `impl`; `where` is not on traits or
  structs; no `unsafe trait`, no `impl Trait` in a type. Operators:
  `PartialEq` and `PartialOrd` have no `Rhs` (a type compares only with
  itself); no operators on views (`&a + &b`), nor on a tuple, `Option` or
  `Result` holding one outside a closure (an operator is its method's call,
  whose type arguments hold no such view: `t + x` is refused where
  `t.add(x)` is); user slicing through
  `Index` (`g[a..b]`) isn't there; `3.into()` is an `i64`. **Views in
  generic code** (milestones V-a, LT2, LT2w, LT2u; chapters 6, 10, 12):
  views held inside closures pass through type arguments; read-only plain
  views pass into klc's own iterators and adapters (`xs.iter()`,
  `bytes()`, `copied()`) and into a program's generic functions, structs,
  enums and `impl`s, each instance checked as if written for its types
  (an error there names the instance), a type parameter's views one
  lifetime (`T: 'a` read), a call storing through a writable parameter by
  its signature; writable ones only from `iter_mut()` through klc's
  adapters (milestone LT2w: `v.iter_mut().map(..)`, never kept in an
  owner, read-only in `filter`'s closure), not into a program's generic
  code (a later step); not a `str` kept in a template's `[dyn]T` (static
  storage), not a view captured by a closure in a template, not a view
  bound by reference to a part of a `T` (`match o { Some(v) => &v }`),
  not into klc's templates outside its iterators (`pop`, `sort_by_key`),
  not
  into a `[dyn]str` but a local's (`collect` of strs, LT2x), not through a trait object
  ("not yet: a trait object of klc's borrowing iterator `iter.Iter<i64>`",
  or for an adapter "not yet: a trait object of `S`: it holds klc's
  borrowing iterator `B`"), and `peek` and `max` of views stay refused; an adapter or struct holding a view
  closure can't be stored (a `[dyn]`, a `box`, an array, a global, a struct with a `Drop`),
  and one that owns can't be put in a tuple, `Option` or `Result` or moved
  into a closure (the mixed rule; Rust accepts both); an iterator's items
  can't be views (`type Item = T` makes `T` refuse views); a template's own
  view closure beside its non-`Copy` parameter in one container is refused
  at the instance that makes it own; in a template, every `impl` of a struct
  counts and a trait method's overrides all count when reached through a
  type parameter; a copy out of a view instance holds all its loans; in a
  function with a view instance, a value holding a closure only on some
  paths keeps its loans on all (as Rust's lifetimes); a closure type that
  can be named (`impl Trait`, later) would need V-a's write rule back.
  **Iteration** (chapter 12): `map`'s, `filter_map`'s, `map_while`'s and
  `scan`'s types read with the closure's result as an extra argument
  (`iter.Map<I, F, B>`); a program's own trait's `map` on
  its iterator is called where Rust reports the call ambiguous (J's
  methods come last); no `try_fold`, `try_for_each`, `flatten`,
  `cycle`, `fuse` or `by_ref` (`for x in &it`), no `IntoIterator`, and no
  iterator over borrowed elements (`xs.iter()`: a struct can't hold a
  view); an iterator gives values, `into_iter()` consumes a `[dyn]T` or
  `box []T`; an iterator is never `Copy`; a field named like one of
  `Iterator`'s methods (`count`) hides the method on that type (fields of a
  struct come first, chapter 11; the error says so: call
  `Iterator.count(x)`). **Collecting, the vector and `rev`** (milestone E,
  chapters 5, 6 and 12): Kl refuses these, which Rust accepts, each with a
  help in its message. There is no `ExactSizeIterator`, `size_hint` or
  `len()` of an iterator, so `rev()` after `enumerate`, `zip`, `take`,
  `skip` or `step_by` is refused (collect it first, then
  `v.into_iter().rev()`), there is no `rposition` and `collect` has no
  capacity hint; `flat_map` has no `next_back`. `collect` doesn't build a
  `box []T`, a `()` (`Result<(), E>`: a `for` with `?`) or a tuple, nor a
  `String` from anything but `String`s. An integer-literal range doesn't
  take the target's item type: `let v: [dyn]u8 = (0..5).collect();` is
  refused (write `(0 as u8)..5`, or `.map(|x| x as u8)`). Kl has no `_` in a
  type (no `Vec<_>`) and no inference of the target from a later use
  (`let v = it.collect(); takes(v);`). `rev`'s full name is
  `DoubleEndedIterator.rev(it)`. A used-up side of a `chain` is dropped
  with the chain, where Rust drops it at its first `None`. A program's
  `impl FromIterator` whose `from_iter` keeps its iterator (in a struct
  with a `Drop`, a `box`, an array) can't be given an adapter holding a view
  closure, nor be used in an `Option` or `Result` target (the rule's own
  adapter views a local): refused at those `collect`s, naming the
  `from_iter`; and a generic function collecting into `Option<C>` or
  `Result<C, E>` with a type parameter `C`, or passing such an adapter to
  `collect` into a type parameter `B`, is refused if *any* `from_iter` of
  the program keeps its iterator (the error is in the generic function and
  names that `impl`; Rust has no such limit). An `impl FromIterator<Mine>
  for [dyn]T` overlaps klc's `impl<T> FromIterator<T> for [dyn]T` and is
  refused. The vector's methods need a writable `[dyn]` (a `var`, a field
  or element of one, or a `*[dyn]T`): a temporary receiver is refused too
  (`mk().pop()`: put it in a `var`; Rust accepts it); `pop`, `remove`,
  `swap_remove`, `extend` and `extend_from_slice` aren't there for a
  `[dyn]str` (`push` each, or `collect` into a new one); on a
  global `[dyn]T` only `push` and `reserve` are (the others call a library
  function across a view of a global: `swap` it with a local `var`); `String`
  has none (`append(&s, ...)`). There is no `with_capacity` (`var v:
  [dyn]T = []; v.reserve(n);` is it), `reserve_exact`, `shrink_to_fit`,
  `drain`, `split_off`, `dedup`, `first`, `last`, `is_empty` or `contains`
  on a `[dyn]`, and no `Extend` trait. **Option and Result** (chapter 9):
  `Some(1).map(|x| x + 1)` into an `Option<u8>` is an error (the
  receiver's literal is an `i64`; Rust infers it); a closure returning
  `Ok(..)` and `Err(..)` needs its return type written, and none can
  return a `str` or an `Option`/`Result` holding one (a `fn` value can:
  `r.and_then(check)`; or `unwrap_or`, `ok_or`); no `as_ref`,
  `as_mut`. **Sorting** (chapter 5): `x.cmp(y)` on `*const str` is
  refused (`str` can't be a trait method's `Self`): compare with `<`;
  no `sort_by_cached_key`, `binary_search_by`, `dedup_by`. **Closures**
  (chapter 7, milestone J-a): a closure's parameter types come from an
  `Fn` bound or a `fn` type expected, not from a later use; a closure
  holding a view (a view closure) is given only to functions that only call
  it or whose parameter admits views (milestone V-a), never stored; a closure can't return a
  view, hold both a view and an owner, or be returned from a function but
  as a `fn` (no `impl Trait`); captures are whole variables (Rust 2018's),
  and a `let` over 16 bytes is viewed, not copied; a view closure can't
  capture two views of one place when either is writable, even if its body
  only reads through them: `self` (or a writable `p`) beside a view taken
  from it before the closure (`let a = &self.a;` then `|| append(&self.b,
  a[0])`; `let first = &p[0];` then `|| print(*first, p.len)`; a copied
  closure `size = || p.len` beside `p`) is refused where Rust accepts it
  (it captures fields apart, or reborrows); take the view inside the
  closure (`self.a[0]`), read-only if the closure must be `Fn`, or make the
  copied closure inside it, as the error's help says (later, with V);
  `move` closures can't be
  written in a file that names a value `move`; `()` is a closure's result
  through a result parameter only where an `Fn` bound's result names it.
- **Drops** (chapters 6 and 11): `free` is shallow; a `Drop` is skipped on
  an all-zero value (Rust runs it: a live value that is all zero has its
  cleanup skipped, which klc warns of at the literal that can make one;
  give the type a flag field, like `os.File`'s `open`, or
  `#[allow(all_zero_drop)]`; Rust's semantics are left for later); `os.File`
  has no `Drop`, so a dropped file isn't closed; a list is dropped in a
  loop when its box is the last owning part of each node (and of each
  struct or enum on the way to it), otherwise by recursion, as a tree is,
  one frame for each level (bare metal's stack is small); an `if let`'s
  scrutinee's temporaries are dropped at the end of its statement (Rust
  2024 drops them before the `else` block, which would refuse programs
  that compiled before automatic drop: a then value viewing one;
  observable otherwise only through a `Drop`'s order); a `let` pattern of
  several names (`let (a, _) = pair;`) drops its `_` parts at the block's
  end, not the `let`'s (Rust drops them at once; observable only through a
  `Drop`'s order); the escape
  warning (a raw pointer made from an owner that is then dropped) follows
  views only by their form (a raw pointer made from a place rooted at a
  local, from a view local given such a view or one a call returned, or an
  argument of a function that returns one made so, transitively; a C
  function's or a function value's view arguments by their form only),
  not through a view stored and read back, a raw pointer copied, or an
  owner made from one, and its quick fixes are offered only where they
  compile as written (not before an assignment, nor a `return` whose value
  reads the owner); `alloc(T)` of a type with a `Drop` gives an all-zero
  value, which neither the all-zero warning nor a checked build reports; `x.drop()`
  and `drop` as a function value are errors, `Drop` can't be a bound, an `impl Drop` takes no bounds (it
  is for every instance), a type with a `Drop` isn't `Clone` unless it has
  an `impl Clone`, and no trait method crosses to C.
  `fmt` returns nothing and has no widths or flags; no view of a
  top-level owner may be in use across a `print`, `==` or `clone` of a type
  with its own `impl` of `Display`, `PartialEq` or `Clone` (the `impl` may
  free or grow it), and such an `impl` is code in any handler that prints,
  compares or clones its type.
- **Traits** (chapter 11): `Wrap.area`, a generic type's bare name as a
  function value, takes its type arguments from the function type
  expected only (`let f = Wrap.area;` needs `Wrap.<i64>.area`), and a
  generic function given one as an argument (`apply(Wrap.area, &w)`) is
  refused, as for any generic function value. `assert_ne` calls the type's `ne`, where Rust's `assert_ne!`
  uses `==`: they differ only when a type's `eq` and `ne` disagree. `Ord`'s
  `max`, `min` and `clamp` (`lib/prelude.kl`) compare with `<`, where
  Rust's use `cmp`: they differ only when a type's own `PartialOrd` and
  `Ord` disagree.
- **`Option` and `Result`** (chapter 9): `?` converts an error only with
  `From`; they can't cross to C; a global may start as
  `None`, not `Some(x)`; an `Option` of a view can't be stored (it is a
  view); `unwrap_or` evaluates its default only when needed; a str taken out
  of an `Option<str>` counts as not static, even when it is.
- **Methods** (chapter 8): no inherent methods on built-in types (`str`,
  slices, `[dyn]T`, String, integers; f64 has Rust's own; traits give them
  methods), no `impl` of another module's type, no `var self: Self` (copy
  the value into a `var`). A method nothing calls isn't in the compiled
  program, so a debugger can't stop in it.
- **Printing has no format strings**, widths or bases (`fmt` has widths
  and bases); `<` and the other orderings compare integers, `bool`,
  strings, slices and arrays of integers, and the structs and enums that
  derive or implement an order (`==` and `!=` compare any values; a
  struct holding a tuple, an `Option`, a box or an array of non-integers
  can't derive one: write `impl PartialOrd`). Strings compare byte by
  byte, with no locale or Unicode collation.
- **Nesting**: more than 512 levels of nested expressions, blocks, types,
  patterns, prefix operators or `else if`s is an error ("nested too
  deeply").
- **Type size**: a type is at most 1 TiB (2^40 bytes), wherever it is
  named: a value's type, and also a type only behind a pointer, a slice
  or a `[dyn]`. `*raw [4398046511104]u8` (4 TiB), say to view memory C
  gives you, is an error ("type ... is too large"): point at a smaller
  array, or use a `[]raw u8` slice (an address and a length). Earlier
  versions of klc checked only values, and accepted such a type named
  only behind a pointer.
- **`klc fmt`** (chapter 22) keeps your line breaks: it doesn't wrap long
  lines or join short ones, and it doesn't reindent the later lines of a
  multi-line comment. It doesn't format a file with syntax errors.
- **Tests** (chapter 15): no set-up or tear-down, no tests that must panic,
  none in parallel; a module's tests run only when a program uses it; `klc
  test` runs tests on this machine and the emulator, not from the PC on
  the board's Linux.
- **Ranges** (chapter 3) are values and iterators (chapter 12: `zip`,
  `enumerate`, `sum`, `step_by(k)`, `rev()`, `collect()`, ...), and
  `DoubleEndedIterator`s; but `step_by(k)` as a value isn't (as above), so
  `(0..10).step_by(3).rev()` works only at a `for` loop's top. A range is
  plain data, copied where Rust's is used up. Ranges are of integers only, both ends written:
  no `a..`, `..b` or `..` values, no struct patterns of a range (`Range {
  start, end }`); a `RangeInclusive` of all 2^64 values has no `len()` (it
  panics).
- **Array lengths in structs and enums are computed from integers**:
  literals, `let` constants, C-like enum variants, `.len` of constant arrays
  and strings. A struct constant's field (`[CONF.size]u8`) can't be one
  there, since those lengths are worked out before struct layouts; elsewhere
  it can.
- **Patterns** (chapter 7): no names inside `|` alternatives (`n @ (1 |
  2)` binds outside them); range bounds are literals and `T.MIN`/`T.MAX`
  only (Kl's `const`s can't be patterns); no ranges of f64 or strings.
  Strings count as infinite for exhaustiveness. Through a writable view,
  `x @ p` with views among p's names binds them and x read-only (Kl has
  no `ref mut`); x is read-only in the arm's guard.
- **Tuples** (chapter 2) can't cross to C, can't hold `()`, and one holding
  a view is a view: it can't be stored, and a `str` taken out of one counts
  as not static, even a literal's. A tuple holding views is one view to the
  borrow checker: a copy out of one element keeps what every element views
  in use (`let u = t.0;` then `q.x = 5` while `u` is in use, `t` being
  `(&p.x, &q.x)`, is refused), and a call or a closure given two of one
  tuple's elements (`two(t.0, t.1)`) takes them for two views of one place;
  Rust accepts both. Take the views from the places themselves, or copy
  the value out (later, with V). An element of a call's tuple result is
  taken to view anything its argument views, so it can't sit in a tuple
  beside an element of the argument (`(swap(t).1, t.1)`, refused as Rust
  refuses it), nor can an element taken before the tuple got a new value
  sit beside one of the new value (take it again after), nor can names
  picked by two separate `if`s on one condition (pick them in one `if`),
  nor two names given views in a loop that view one place for a moment
  inside it (`while .. { y = &p.c; x = &p.d; }`, then `(x, y)` after it;
  a call refuses `f(x, y)` the same way).
  Past 8 levels of nesting or 64 views in one tuple, klc follows the
  views below as one (an element assignment there may be refused where
  Rust accepts it).
  Between element assignments a tuple may hold two views of one place (a
  swap: `let x = t.0; t.0 = t.1; t.1 = x;`), but not be used then, but for
  the element just given the view and those apart from both. Like `Option`, a function with no view
  parameter can't return one holding a str. `(*T, i64)` doesn't convert to
  `(*const T, i64)`: only the outermost `*` or `[]` converts.
- **Views can't be stored** (outside view structs and owners of them): a
  pointer, slice or non-static str can't be a field, an element or a
  global, and a function returns a view only of what its one view
  parameter views, or of the parameters its result's lifetime names. Store an index or
  an owner, or use a raw pointer in `unsafe` code (chapter 6). A struct
  marked `struct Lexer<'a>` holds views, and is a view itself.
- **View structs** (milestone V-b1, chapter 6; Rust accepts each): none
  is stored in a global or a `box dyn` (a `[dyn]`, an array and a `box`
  of them are views, milestone LT-S); none is a type argument (so no `Option`'s or `Iterator`'s provided
  methods but `next` on one, and no generic function takes one); a
  setter through a view whose value's lifetime isn't named (`t: str`) is
  refused (name it, `t: str<'a>`), and so is a store across fields in a
  struct holding a writable view: rebuild the struct where it is kept, or keep an index (the
  copy-peek, `var c = *self; c.next_token()`, peeks a lexer of `str`s);
  an owner's `swap` through a view; a setter through a `for` loop's view of
  an owner's element (index the owner: `for i in 0..xs.len {
  xs[i].set(t); }`), and a setter given a value a call computes; two view parameters for one result; `take` of a
  local's `Option` field (`take(&lx.peeked)`: take it in a `var self`
  method); `&lx.src`; a parser holding a view of its lexer keeps the lexer
  borrowed by every token (hold the lexer by value); a struct holding a
  writable view (`out: *[dyn]Entry`) can't be given one of its own tokens
  in a `var self` call (own the output instead); a drop that runs a
  `Drop` keeps all the struct's views to its scope's end; a copy of `x` in
  `for x in &v` makes the loop's view writable; a view struct can't be advanced in place inside a tuple or `Option`.
- **Owners holding views** (milestone LT-S, chapter 6; Rust accepts
  each): a store through a view of the owner (`v.push(s)` with `v:
  *[dyn]S`) takes only static values; `take` of one, `swap` through a view
  of one; `pop`, `remove`, `swap_remove`, `extend`, `into_iter()` and `for
  x in v` by value, and any `for` loop over a slice of view structs (go
  through the indexes); a view of an element that is a tuple, `Option` or
  plain view (`for x in &v` over a `[dyn](str, i64)`: copy each by index);
  one as a type argument (a template, `Iterator`'s methods, sorting); a
  `box dyn` holding views; a closure moving one in, or capturing a `var`
  one;
  two view parameters for one result; a `[dyn]str` of non-static text. A
  local's owner is one holder: a value stored in it is checked against all
  it holds (not element by element), and after a `swap` of two places of
  one local, its parts may each view what either viewed.
- **The ownership rules are coarse in places**: the elements of one array are
  one place (`swap(&xs[i], &xs[j])` is an error: use a temporary), a view of
  a global owner can't be held across any call, `for` can't bind owning
  elements, and a view a function returns borrows all of its argument.
- **Leaks aren't compile errors**: what is forgotten (`forget`), freed
  shallowly, held by a top-level variable at exit, alive at a panic or
  `os.exit`, behind a raw pointer or in a cycle is reported by `--leak-check`
  at exit. **`unsafe` code isn't checked** by the compiler;
  a checked build (`--checked`) checks it when it runs, except a pointer into
  a returned frame whose memory a later call's frame has taken over.
- **Interrupt handlers** exist only on bare metal. Under Linux, only
  `every` (any number, woken by a one-shot timer for the next one due:
  chapter 19). On bare metal several `every` share the timer at the gcd of
  their periods, ticking even when none is due; a run missed by more than
  a period is lost, not made up, on every target.
- **The Linux register whitelist** is the kernel driver's; `wait change` there
  works only for `waitable` registers (the switches).
- **The mock is a model of the devices programs wait on** (chapter 17):
  the timer, the UART and the cache controller, with 100 cycles of mock
  time an access; it runs no interrupt handlers, types a byte every 2000
  cycles where klausscc counts instructions, and keeps a register
  `KL_MMIO_MOCK` names plain.
- **Bare metal on the board** replaces Linux until the next boot.
- **`os`** (chapter 14) is for Linux only: no directories, file
  information, seeking, read-and-write files, processes or sockets; no
  File for standard output; an `os.Error` is the errno alone.
- **`()`** is never stored or passed: no field, element, pointer target,
  parameter or global has that type.
- **C interop** has no Kl variadic functions (C's are called: `...` on an
  `extern fn`; structs, strs and the like can't go through `...`), no
  anonymous unions or structs (name the field), no bitfields in a packed
  struct or of an enum type, no thread-local C variables, `()` doesn't
  cross (a `-> !` extern is C's `noreturn`), and C calls Kl only by an
  `export fn`'s name, not through
  Kl function values. A Kl library for C (`--lib`) isn't for bare metal,
  has no handlers and sees no `os.args()`, and a C program links one at
  most. C code is never checked, not even in a checked build.

## Exercises

1. In the syntax example, work out why `total` is 201, and why `big` is the
   word it is. *(Hint: the `for i in 0..4` loop adds 6, and the `for c in "ab"`
   loop adds the bytes of the string, 97 and 98.)*
2. Take the fifteen-error program and fix the errors one at a time. Which
   fix removes more than one message? *(Hint: `n`.)*
3. Look up a register in `lib/board.kl` that you haven't used (say
   `Cache.info`), and read its fields on bare metal and print them.
