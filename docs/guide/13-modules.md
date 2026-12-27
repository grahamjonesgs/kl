# 13. Modules and libraries

A program can be split into files. Each file is a **module**, named after
the file: `shapes.kl` is module `shapes`. The program's own file (the one
given to `klc build`) uses the others with `use`, and they can use each
other. klc's built-in libraries, `board` and the rest, are modules too.

## A program of two files

Here is a module (in the guide, a block marked as module `shapes` is the
file `shapes.kl` next to the program that follows it):

```kl module=shapes
// shapes.kl

/// A rectangle, `w` by `h`.
pub struct Rect { pub w: i64, pub h: i64 }

pub enum Kind { Tall, Wide, Square }

pub let MAX_SIDE: i64 = 1000;

/// The area of `r`.
pub fn area(r: *const Rect) -> i64 {
    mul(r.w, r.h)
}

pub fn kind(r: *const Rect) -> Kind {
    if r.w > r.h { Kind.Wide } else if r.w < r.h { Kind.Tall } else { Kind.Square }
}

// Not `pub`: only this module can call it.
fn mul(a: i64, b: i64) -> i64 {
    a * b
}
```

And the program that uses it:

```kl
// main.kl
use shapes;

fn main() {
    let r = shapes.Rect { w: 3, h: 4 };
    print(shapes.area(&r), "\n");
    match shapes.kind(&r) {
        shapes.Kind.Tall => print("tall\n"),
        shapes.Kind.Wide => print("wide\n"),
        shapes.Kind.Square => print("square\n"),
    }
    print(r.w <= shapes.MAX_SIDE, "\n");
}
```
```text output
12
tall
true
```

`klc build main.kl` (or `klc run main.kl`) reads `shapes.kl` because
`main.kl` uses it, and every module that one uses, and builds them all into
one program. Nothing else changes: the same commands, the same targets.

## `pub`, and writing another module's names

A module's items are **private** unless marked `pub`: functions, structs,
enums, and top-level `let`, `var` and `shared var`. Everything in a module
sees all of that module's items, `pub` or not, by their plain names. Other
modules see only the `pub` ones, and write them with the module's name in
front:

| What | Written outside the module |
|---|---|
| a function | `shapes.area(&r)`, or `shapes.area` as a function value |
| a constant or variable | `shapes.MAX_SIDE` (a `pub var` can be assigned: `stats.total = 0;`) |
| a type, wherever a type goes | `shapes.Rect` in a parameter, a field, `let r: shapes.Rect`, `alloc(shapes.Rect)`, `[]shapes.Rect` |
| a struct literal (when all its fields are `pub`) | `shapes.Rect { w: 3, h: 4 }` |
| an enum's variant, in values and patterns | `shapes.Kind.Wide`, `shapes.Shape.Circle(r)` |
| a type's `pub` function or method (chapter 8) | `shapes.Rect.new(2, 3)`, `r.area()` |

A struct's fields are private too, each unless it is marked `pub` (the next
section); a `pub` enum's variants and their values are all visible. A `pub`
item can't show a private type of its module: a pub function's parameters
and result, a pub struct's `pub` fields, a pub enum's values and a pub
global's type must be types other modules can name (make the type `pub`
too). Using a private item from
another module is an error that says where the item is and how to make it
visible:

```kl module=vault
fn code() -> i64 { 42 }
```

```kl fail
use vault;

fn main() {
    print(vault.code(), "\n");
}
```
```text error
error: the function `code` is private to module `vault`
note: `code` is declared here, without `pub`
= help: if other modules should use it, add `pub` in
```

## Private fields

A field without `pub` can be named only in the struct's own module (its file
and its parts). So a module can keep a promise about its type, whatever the
rest of the program does:

```kl module=tank
/// A tank never holds more than it can.
pub struct Tank {
    pub id: i64,
    size: i64,
    level: i64,
}

impl Tank {
    pub fn new(id: i64, size: i64) -> Tank {
        Tank { id: id, size: size, level: 0 }
    }

    pub fn level(self) -> i64 { self.level }

    pub fn fill(var self, n: i64) {
        self.level = if self.level + n > self.size { self.size } else { self.level + n };
    }
}
```

```kl
use tank;

fn main() {
    var t = tank.Tank.new(7, 100);
    t.fill(70);
    t.fill(70);
    print("tank ", t.id, ": ", t.level(), "\n");
}
```
```text output
tank 7: 100
```

Outside `tank`, `t.level = 500` is an error, and so is reading `t.size`,
naming either in a pattern, or taking its address. A struct literal gives
every field, so only the module can write one of a struct with a private
field; others call a function that makes one:

```kl module=tank
pub struct Tank { pub id: i64, size: i64, level: i64 }

impl Tank {
    pub fn new(id: i64, size: i64) -> Tank { Tank { id: id, size: size, level: 0 } }
}
```

```kl fail
use tank;

fn main() {
    var t = tank.Tank.new(7, 100);
    t.level = 500;
    let u = tank.Tank { id: 8, size: 9, level: 10 };
}
```
```text error
error: the field `level` of `tank.Tank` is private to module `tank`
note: `level` is declared here, without `pub`
= help: if other modules should use it, add `pub` in
error: `tank.Tank` can't be built here: its fields `size`, `level` are private to module `tank`
= help: call a function of `tank` that makes one: `tank.Tank.new`
```

- A pattern in another module names the `pub` fields it wants and ends in
  `..`: `tank.Tank { id, .. }`.
- A method can have a private field's name, as `level` here: `self.level` is the field, in its own
  module, and `t.level()`, or `(t.level)()`, the method. It can't have a `pub` field's name, nor that
  of a field that can be called (a function, a closure): `t.f(1)` would mean two things.
- If the field's type is a type parameter, a call `t.f(1)` is an error where the field can be seen and
  called: `T` is a function's or a closure's type there, or has an `Fn` bound. To call the field, write
  `let g = &t.f;` (or `t.f`, for a function) and `g(1)`; to call the method, `Tank.f(&t)`.
- A method that an `impl` of a trait writes can't have the name of such a field at all. One it leaves to
  the trait can have any field's; `t.f()` is then the field, where it can be seen and might be called.
- `==`, `print(t)`, `clone`, moving and dropping work on the whole value, private fields included, in
  every module. So does the borrow checker, whose messages may name one.
- `pub` on a field of a private struct changes nothing. Unions are as structs; an enum's values take none.
- A private field stops others from *choosing* its value, not from having a zero one: `alloc(tank.Tank)`
  and `take(&t)` give one whose fields are all zero. A type's methods must be right for that value too.
- klc's libraries keep most of their types' fields private: `os.File` or an iterator is used by its methods.

**A program written before fields were private** (Kl before 2026-12-24) gets these errors where one
module uses another's fields. Add `pub` in front of the field where the error's note points, `pub level:
i64,`: in an editor, the quick fix "make `level` `pub`" does it, in the other file too. A private field
of a klc library has no such fix: use its methods (`text.next` for a `text.Split`).

## Bringing names in: `use m.{a, b}`

`use shapes.{area, Rect};` brings those `pub` items in under their own
names, beside `use shapes;`. The qualified names still work:

```kl module=shapes
pub struct Rect { pub w: i64, pub h: i64 }

pub fn area(r: *const Rect) -> i64 {
    r.w * r.h
}

pub fn square(n: i64) -> Rect {
    Rect { w: n, h: n }
}
```

```kl
use shapes;
use shapes.{area, Rect};

fn main() {
    let r = Rect { w: 2, h: 5 };
    let s = shapes.square(3);
    print(area(&r), " ", shapes.area(&s), "\n");
}
```
```text output
10 9
```

There are no glob imports (`use shapes.*`): every name a file uses
unqualified is either its own or listed in a `use`. A name brought in can't
also be one the module defines, or come from two modules. A module's name
can't be the name of anything else the file sees either, a function, a
type, a global, a device or a local variable, so `shapes.x` always means
module `shapes`'s item `x`.

## Inside a module

A module is a file like the program's, with two differences:

- **`fn main`, `interrupt` handlers and `every` belong to the program's
  file.** They belong to the whole program (there is one start, and one
  handler for each interrupt source), so a module that declares one is an
  error. The program's handler can call the module's functions, and use its
  `pub shared var`s.
- **A module can't see the program's items.** It sees its own items, the
  modules it uses, and the devices. What two files need goes in a module
  both use.

A module may `use` other modules, but not in a cycle: if `a` uses `b`, `b`
can't use `a` (the error names the cycle; move what both need into a third
module). Each module is compiled once, however many modules use it, so a
module's variables exist once, and every module that uses it sees the same
ones:

```kl module=counter
var calls: i64 = 0;

pub fn tick() -> i64 {
    calls += 1;
    calls
}
```

```kl module=worker
use counter;

pub fn work() {
    counter.tick();
}
```

```kl
use counter;
use worker;

fn main() {
    worker.work();
    worker.work();
    print(counter.tick(), "\n");
}
```
```text output
3
```

The ownership and borrowing rules (chapter 6) don't stop at a module's
edge: a function of another module that takes a `box`, a `[dyn]T` or a
String takes it, one that takes a view borrows, and a view it returns (by
the one-input rule) keeps what it views borrowed, exactly as for the
program's own functions.

## Devices are global

A device names one piece of hardware, so a device, and its interrupt
sources, declared in any module is visible in every module by its plain
name. `use board;` brings in the board's devices as it always has, and
`Board.leds` is written the same in every file. Nothing else may take a
device's name, and `board.Board` is an error: write `Board`.

A module that uses the board's devices should say `use board;` itself,
though the program's `use board;` would do: then the module stands alone,
for another program, and for the editor when the module is open without
its program.

## Folders

The files of a bigger program can be sorted into folders. `use geo.shapes;`
is the file `geo/shapes.kl`, in the folder `geo` beside the file that says
it, and the file writes that module's items `shapes.x`: the last word is
the name.

```kl module=util
pub fn twice(n: i64) -> i64 {
    2 * n
}
```

```kl module=geo/shapes
// geo/shapes.kl
use super.util;

pub struct Rect { pub w: i64, pub h: i64 }

impl Rect {
    pub fn round(self) -> i64 {
        util.twice(self.w + self.h)
    }
}
```

```kl module=net/shapes
// net/shapes.kl
pub fn hello() -> str {
    "a net"
}
```

```kl
// main.kl
use geo.shapes;
use net.shapes as net_shapes;
use geo.shapes.{Rect};

fn main() {
    let r = Rect { w: 3, h: 4 };
    print(r.round(), " ", shapes.Rect { w: 1, h: 1 }.round(), "\n");
    print(net_shapes.hello(), "\n");
}
```
```text output
14 4
a net
```

- **`super.` goes up one folder.** `use super.util;` in `geo/shapes.kl` is
  the `util.kl` beside the folder `geo`; `use super.super.util;` goes up two.
  It can only start the path.
- **A path always starts from the file that says it**, not from the program.
  Inside `geo`, a module beside `shapes.kl` is plain `use inner;`, as in a
  program without folders, so a folder can be moved, or used by another
  program, as it is.
- **`as` gives a module another name in this file**: `use net.shapes as
  net_shapes;`. Two modules whose last words are the same need it, and it
  works for any module, a library too (`use fmt as f;`). It can't follow a
  list: `use net.shapes.{hello};` names the module `shapes` as well.
- **A folder isn't a module**: `use geo;` is `geo.kl`, never the folder. A
  program may have both `geo.kl` and `geo/`, and neither sees into the other.
- **A path with a folder never means one of klc's libraries**: `use
  geo.fmt;` is `geo/fmt.kl`. But a file beside the program that has a
  library's name, such as `os.kl` used by `use super.os;`, is module `os` as
  the library is, so a program that uses both, even through another of klc's
  libraries, is refused: rename the file.
- **`use geo.shapes;` names a file, not an item**: for `area` of module
  `geo`, write `use geo.{area};`.

klc's messages, the debugger, `klc test` and `klc doc` name such a module
by its path from the program's file, whatever a file calls it: `geo.shapes`,
the type `geo.shapes.Rect`, the test `geo.shapes.fits`. A misspelt path is
an error that names the file klc looked for:

```kl module=geo/shapes
pub struct Rect { pub w: i64 }
```

```kl fail
use geo.shapse;
use geo.shapes.Rect;

fn main() {}
```
```text error
error: no module `geo.shapse`: there is no file
= help: did you mean `geo.shapes`?
error: no module `geo.shapes.Rect`: there is no file
= help: `Rect` is an item of module `geo.shapes`: write `use geo.shapes.{Rect};`
```

A file is one module with one name, so a link that would give it a second
one is an error, and so is a cycle, through folders or not. Renaming an
item in the editor (F2) changes the files that use it in every folder;
renaming a module there renames its file too
([chapter 22](22-editing-and-debugging.md#renaming-signature-help-and-quick-fixes)).
`klc doc` lists a program's modules by folder.

## Where modules come from

`use NAME;` looks for `NAME.kl` in the directory of the file that says it,
then for klc's built-in library `NAME`. If both exist, that is an error
naming both (rename your file), except for `cmp`, `atomic`, `ops`, `num`,
`fixed` and `iter`: a program's own `cmp.kl`, `atomic.kl`, `ops.kl`,
`num.kl`, `fixed.kl` or `iter.kl` is what `use cmp;` (and so on) means,
with no error (a program
written before the library existed keeps working), and klc's library of
that name is hidden from the program. With its own `atomic.kl`, the atomic
operations stay, but can't be given one of klc's orderings: they are all
`SeqCst`. With its own `ops.kl` (or `num.kl`), the operators and
conversions still work on every type klc's `impl`s cover (`Fixed`, the
number types), but klc's traits can't be named, so a type of yours can't
implement them there: `ops.Add` means the program's module's item, and an
error says so where it isn't one. With its own `iter.kl`, `for`, the
prelude's `Iterator` and its adapters still work, but `iter.Take` and the
like name the program's items, so klc's adapters can't be named there. A
built-in library can use only other built-in libraries.

klc's libraries:

| Library | What it has | |
|---|---|---|
| `board` | the board's devices: `Board`, `Seg7`, `Rgb`, `Timer`, `Uart`, ... | chapter 17 |
| `display` | 7-segment patterns: `display.text("HELLO")`, `display.dec(n)`, `display.float(x, places)`; `display.bcd(n)` for the hex registers | chapter 17 |
| `uart` | the UART byte by byte, and a line editor: `uart.getc()`, `uart.read_line(&line)` (bare metal only) | chapter 18 |
| `fmt` | numbers padded to a width: hex, binary, decimal; an f64 to N places (`fmt.fixed`) or in scientific notation (`fmt.sci`) | below |
| `text` | str helpers: `text.parse_int`, `text.parse_float`, `trim`, `starts_with`, `find`, splitting | below |
| `random` | a seeded generator (`random.seed`, `next`, `below`, `range`) and the board's TRNG (`random.hardware`, bare metal) | below |
| `os` | a Linux program's surroundings: `os.args()`, `os.getenv`, `os.exit`, `os.read_line`, `os.eprint`, files (`os.open`, `os.File`), `os.read_file`, time (Linux only) | chapter 14 |
| `c` | C strings and C's heap, for calling C: `c.string(s)`, `c.ptr`, `c.str(p)` (unsafe), `c.str_in`, `c.malloc`, `c.free` | chapter 16 |
| `cpu` | KlaussCPU's own instructions as intrinsics: system registers, the cycle counter, the caches, the TLB, `cpu.syscall` | chapter 17 |
| `atomic` | the orderings of atomic operations (`Ordering.Acquire`, ...), `atomic.fence` | chapter 19 |
| `cmp` | `cmp.Ordering` (what `a.cmp(&b)` gives) and `cmp.max`, `cmp.min` of any `Ord` type | chapter 11 |
| `ops` | the operator traits: `ops.Add` ... `ops.Shr`, their `...Assign` forms, `ops.Neg`, `ops.Not`, `ops.Index`, `ops.IndexMut` (operators reach them without `use ops;`, naming them needs it) | chapter 12 |
| `num` | `num.TryFromIntError`, the error of a failed `TryFrom` between integers | chapter 12 |
| `fixed` | `fixed.Fixed`, a Q16.16 fixed-point number with operators, conversions and `Display` | chapter 12 |
| `mock` | in tests: set registers, let time pass, see what the program wrote (PC and Mac) | chapter 15 |
| `iter` | the adapters (`iter.Enumerate`, `iter.Take`, ...), `iter.IntoIter`/`iter.BoxIter`, `iter.Sum`, `iter.Product` (the prelude's `Iterator` reaches them without `use iter;`, naming them needs it) | chapter 12 |

`text`, `fmt`, `random` and `display` end with tests of their own (`test
fn`, chapter 15): a program's `klc test` doesn't run them, and `klc test
lib/text.kl` in klc's checkout does.

### `fmt`: numbers padded to a width

`print` and `append` write numbers in decimal, as wide as they are. `fmt`
writes hex (lower case) and binary padded with zeros, and decimal padded
with spaces, to at least a width (a number that needs more takes more).
Each function appends to a String; each has a `print_` form that writes
straight out instead, which allocates nothing, for bare metal; and each
`_fill` form takes the padding character:

```kl
use fmt;

fn main() {
    var s: String = [];
    fmt.hex(&s, 0xBEEF, 8);              // 0000beef
    append(&s, " ");
    fmt.dec(&s, -42, 6);                 //    -42
    append(&s, " ");
    fmt.dec_fill(&s, -42, 6, '0');       // -00042
    print(s, "\n");
    fmt.print_bin(0xA5, 16);             // 0000000010100101
    print(" ");
    fmt.print_hex_fill(0xFF, 4, ' ');    //   ff
    print("\n");
}
```
```text output
0000beef    -42 -00042
0000000010100101   ff
```

| Appends to `s` | Prints | |
|---|---|---|
| `fmt.hex(&s, n, width)`, `fmt.hex_fill(&s, n, width, fill)` | `fmt.print_hex(n, width)`, `fmt.print_hex_fill(...)` | `n: u64`, zeros by default |
| `fmt.bin(&s, n, width)`, `fmt.bin_fill(...)` | `fmt.print_bin(n, width)`, `fmt.print_bin_fill(...)` | `n: u64`, zeros by default |
| `fmt.dec(&s, n, width)`, `fmt.dec_fill(...)` | `fmt.print_dec(n, width)`, `fmt.print_dec_fill(...)` | `n: i64`, spaces by default; zeros go after the sign |
| `fmt.udec(&s, n, width)` | `fmt.print_udec(n, width)` | `n: u64`, spaces |
| `fmt.fixed(&s, x, places, width)` | `fmt.print_fixed(x, places, width)` | `x: f64` with `places` digits after the point, as Rust's `{:.N}` (exactly rounded, a tie to even: `0.125` is `0.12`), spaces |
| `fmt.sci(&s, x, width)` | `fmt.print_sci(x, width)` | `x: f64` in scientific notation with the shortest digits that read back, as Rust's `{:e}` (`1e3`, `1.5e-7`), spaces |
| `fmt.sci_fixed(&s, x, places, width)` | `fmt.print_sci_fixed(x, places, width)` | `x: f64` in scientific notation with `places` digits after the point, as Rust's `{:.Ne}` (exactly rounded, a tie to even: `1234.5` to 2 is `1.23e3`), spaces |

`fill` is a printable ASCII character (`' '`, `'0'`, `'.'`...).

```kl
use fmt;

fn main() {
    var s: String = [];
    fmt.fixed(&s, 3.14159, 2, 0);
    fmt.fixed(&s, -0.5, 3, 8);
    print(s, "\n");
    fmt.print_fixed(2.0 / 3.0, 4, 0);
    print("\n");
}
```
```text output
3.14  -0.500
0.6667
```

### `text`: working with str

`text.parse_int(s)` reads a decimal or `0x` hex integer, or says what
went wrong: its result is a `Result<i64, text.ParseError>`. The other
functions trim, compare ends, find, and split; what they return is a view
of the str given (chapter 6's one-input rule), so it is used where it is
made, or copied into a String to keep. A split remembers only where it
is, in a `text.Split`, and takes the str again at each step
(`words.next_word(s)`, a method of the split, is `text.next_word(&words,
s)`; chapter 8), giving `None` when nothing is left:

```kl
use text;

fn main() {
    let line = "  set led 0x2A  ";
    var words = text.split(' ');
    while let Some(w) = words.next_word(text.trim(line)) {
        match text.parse_int(w) {
            Ok(n) => print("number ", n, "\n"),
            Err(e) => print("word ", w, " (", e, ")\n"),
        }
    }
    print(text.starts_with(line, "  set"), " ", text.find(line, "led").unwrap_or(-1), "\n");
}
```
```text output
word set (Bad)
word led (Bad)
number 42
true 6
```

| Function | Gives |
|---|---|
| `text.parse_int(s) -> Result<i64, text.ParseError>` | `Ok(n)` for `42`, `-7`, `+7`, `0x1F`, `-0x10`; else `Err` of `ParseError.Empty` (no digits), `Bad` (a byte that isn't a digit; spaces too: trim first) or `TooBig` (outside i64) |
| `text.parse_float(s) -> Result<f64, text.ParseError>` | as Rust's `parse::<f64>()`: `2.5`, `-1e-3`, `.5`, `2.`, `inf`, `NaN`; the nearest f64 (what `print` writes reads back exactly); `Empty` for `""`, else `Bad` (spaces too) |
| `text.trim(s)`, `trim_start(s)`, `trim_end(s)` | `s` without spaces, tabs, CRs and LFs at the ends |
| `text.starts_with(s, p)`, `ends_with(s, p)`, `contains(s, p)` | bool |
| `text.find_char(s, c)`, `text.find(s, p) -> Option<i64>` | the index of the first, or `None` |
| `text.split(c) -> text.Split`; `sp.next(s)`, `sp.next_word(s) -> Option<str>` (or `text.next(&sp, s)`, `text.next_word(&sp, s)`) | the next field between the `c`s (empty ones too; `sp.done` once the last is given), or the next non-empty one; `None` when there are no more |
| `text.is_space(c)` | a space, tab, CR or LF |

`==` compares strs (and Strings) already.

### `random`: random numbers

`random.seed(n)` makes a generator, a `random.Rng` (xorshift64\*): the same
seed gives the same numbers on every target, which is what a test wants.
`rng.below(n)` gives 0 to n - 1 and `rng.range(lo, hi)` lo to hi - 1, each
value equally likely (no modulo bias), and `rng.next()` 64 bits. These
methods are the functions `random.below(&rng, n)`, `random.range(&rng, lo,
hi)` and `random.next(&rng)`:

```kl
use random;

fn main() {
    var rng = random.seed(2026);
    var counts = [0; 6];
    for _ in 0..600 {
        let die = rng.range(1, 7);
        counts[die - 1] += 1;
    }
    var all = true;
    for c in counts {
        all = all && c > 50;
    }
    print("every face came up: ", all, "\n");
    print(rng.next() != random.next(&rng), "\n");
}
```
```text output
every face came up: true
true
```

`random.hardware()` reads 64 bits from the board's true random number
generator (turning it on, and reseeding it after a failed health test),
and `random.from_hardware()` seeds a generator so, for different numbers
each run. The TRNG's registers aren't ones Linux lets a program use, so
those two are for bare metal: under `--target klausscpu-linux` a call of
either is an error, while the generator works everywhere. On a CPU
without a TRNG (CPU_FEATURES bit 20; klausscc's emulator has none),
`hardware` panics.

`klc lsp` (chapter 22) completes a module's items after `shapes.` with their
signatures and doc comments, and module names after `use `; go to
definition opens the module's file.

## Traits across modules

A trait is an item like any other: `pub trait Shape` in module `shapes`
is `shapes.Shape` elsewhere, or `Shape` after `use shapes.{Shape};`. An
`impl Trait for Type` must be written in the module that declares the
trait or the module that declares the type (for a built-in type, which has
no module, the trait's): the *orphan rule*. For a generic trait it has a
third case: the module of a struct or enum among the trait's arguments
(`impl ops.Mul<Money> for i64` beside `Money`, chapter 12). Two modules written apart can
then never give one type the same trait, so combining them can't make a
conflict, and the `impl` is always beside the trait or the type. And a
trait's methods are found only where the trait is seen: in the file that
declares it, and in files that `use` it. Adding a module to a program
therefore never changes what a call in another file means.

```kl module=shapes
pub trait Shape {
    fn area(self) -> i64;
    fn describe(self) -> String {
        format("area ", self.area())
    }
}

/// A built-in type's `impl` is in the trait's module.
impl Shape for i64 {
    fn area(self) -> i64 {
        *self * *self
    }
}

pub fn twice<T: Shape>(x: *const T) -> i64 {
    x.area() * 2
}
```

```kl module=geo
use shapes;

pub struct Point { pub x: i64, pub y: i64 }

/// A type's `impl` of another module's trait is in the type's module.
impl shapes.Shape for Point {
    fn area(self) -> i64 {
        self.x * self.y
    }
}
```

```kl
use shapes.{Shape};
use geo;

fn main() {
    let p = geo.Point { x: 2, y: 3 };
    let n = 4;
    print(p.area(), " ", n.area(), " ", shapes.twice(&p), " ", Shape.area(&p), "\n");
    let d = p.describe();
    print(d, "\n");
}
```
```text output
6 16 12 6
area 6
```

An `impl` in a third module is an error, which says where it may be:

```kl module=shapes
pub trait Shape {
    fn area(self) -> i64;
}
```

```kl module=geo
pub struct Point { pub x: i64, pub y: i64 }
```

```kl fail
use shapes;
use geo;

impl shapes.Shape for geo.Point {
    fn area(self) -> i64 {
        0
    }
}

fn main() {}
```
```text error
`impl shapes.Shape for geo.Point` must be in the module of the trait or of the type
```

The prelude's traits belong to no module: an `impl PartialEq`, `Display`
or `Clone` for a type is in the type's module, and a built-in type's are
klc's. A file that calls `p.area()` without seeing `shapes.Shape` is told
which trait has the method and to add `use shapes;`. A private trait is
visible only in its module (and can't be a bound of a `pub` function).

A file's own `drop`, `Formatter`, `Drop` or `cmp` (a function, a type, an
import, a local) hides the prelude's of that name, in that file only: a
module with `pub fn drop(c: box Cell)` keeps calling its own.

## Names in the compiled program

The program's own items keep their names. A module's are its name, a dot
and the item's name: an error message says `shapes.Rect`, a panic in a
module gives the module's file and line, and a debugger (chapter 22) shows a
module's function as `shapes.area` in a backtrace and its types as
`shapes.Rect`, and a method as `shapes.Rect.area`. Two modules can each
have an `area`, and so can the program.

## Documenting a module: doc comments and `klc doc`

A comment that starts with `///` documents the item just below it: a
function, a struct or one of its fields, an enum or one of its variants, a
constant, a method, a device or a register. `//!` lines at the top of a
file, before its first item, introduce the whole module. Both are written
in Markdown: paragraphs, `` `code` ``, `*emphasis*`, lists, and code
blocks between ```` ``` ```` fences. A code span that names an item
(`` `area` ``, `` `shapes.Rect` ``, `` `Option` ``) becomes a link to it.

```kl module=geometry
//! Plane geometry on a grid of integers.
//!
//! Points, and how far apart they are.

/// A point on the grid.
pub struct Point {
    /// Across, from the left.
    pub x: i64,
    /// Down, from the top.
    pub y: i64,
}

/// The Manhattan distance between `a` and `b`: the steps along the grid
/// lines from one to the other. It is never negative.
///
/// ```kl
/// let a = geometry.Point { x: 0, y: 0 };
/// let b = geometry.Point { x: 3, y: -4 };
/// assert_eq(geometry.manhattan(a, b), 7);
/// ```
pub fn manhattan(a: Point, b: Point) -> i64 {
    abs(a.x - b.x) + abs(a.y - b.y)
}

fn abs(n: i64) -> i64 {
    if n < 0 { -n } else { n }
}
```

```kl
use geometry;

fn main() {
    let home = geometry.Point { x: 1, y: 1 };
    let shop = geometry.Point { x: 4, y: 5 };
    print(geometry.manhattan(home, shop), "\n");
}
```
```text output
7
```

`klc doc main.kl` writes reference pages for the program and every module
it uses, klc's libraries included, into the directory `kldoc` (`-o DIR`
for another). Open `kldoc/index.html` in a browser: there is a page per
module with each `pub` item's signature (its types link to theirs), its
doc comment and a link to its line in a page of the source, a page of the
built-ins (`print`, `alloc`, `Option` and the rest), a sidebar of the
page's items, and a search box over all of them (press `/`). The pages
are self-contained HTML, with nothing fetched from the network, so they
can be copied anywhere. Items that aren't `pub` are left out (the page
says how many), and so are a struct's private fields (its declaration says
`// some fields are private`); `--private` shows them too. A module's devices become
tables of their registers: offsets, addresses, access modes, fields and
attributes. A type's entry lists its trait implementations (its derives
and `impl`s, from any module) and the prelude's traits it has without
one ("Automatic": equality, `Clone`, `Debug`, `Display`, `Copy` where
structural), a trait's entry the `impl`s of every module,
and the built-ins page shows each prelude trait's declaration, with the
methods an `impl` must write and those that are provided.

```sh
klc doc main.kl                  # kldoc/index.html, main.html, geometry.html, ...
klc doc --lib -o libdocs         # klc's libraries and the built-ins
klc test --doc geometry.kl       # run the doc comments' examples
```

`klc doc --lib` documents klc's own libraries: their pages are the
guide's appendix E, and `board`'s page is the board's register map.

### Examples are tests

A fenced block with no language, or `kl`, is a Kl example, and `klc test
--doc FILE.kl` compiles each example of FILE.kl and its own modules into a
program and runs it: it passes if it exits with status 0, so an example
that checks its results with `assert_eq` (as `manhattan`'s does) is a
test. An example without `fn main` is the body of one, except its items:
a line at column 0 that starts a `use`, `fn`, `struct`, `enum`, `impl`,
`device` or `extern fn`, or a `let` or `var` after `pub` or `shared`,
starts an item, which goes before the `fn main` with its other lines. (A
plain `let` or `var` at column 0 is a statement, as in most examples.) A
module's example gets `use MODULE;` when it doesn't write it. The info
string can say more:

| Fence | Means |
|---|---|
| ```` ```kl ```` or ```` ``` ```` | Kl: compiled and run |
| ```` ```kl no_run ```` | compiled but not run (it needs the board, input or arguments) |
| ```` ```kl fragment ```` or ```` ```kl ignore ```` | Kl, coloured, but not compiled |
| ```` ```kl targets=x86,baremetal ```` | compiled and run only on the machines named (`x86`, `linux`: the board's Linux, `baremetal`); skipped on the others (an example of bare-metal-only code) |
| ```` ```text ```` or another language | not Kl: shown as it is |

The words can also be written rustdoc's way: ```` ```no_run ````,
```` ```kl,no_run ````. `klc test --doc` warns about a fence it won't test
that looks meant as Kl (```` ```norun ````, ```` ```kl norun ````).

`klc test FILE.kl` runs the `test fn`s only (chapter 15); `--doc` is a
separate run because every example is a program of its own, built with
clang, which takes a while on the board. `klc test --doc` prints `ok` or
`FAIL` per example, named after the item and the fence's line, and a
summary; `--filter` and `--timeout` work as for `klc test`, and `klc test
--doc --lib` runs the examples of klc's libraries.

`klc lsp` shows the same doc comments when you hover over an item, and in
completion (chapter 22).

## A module in several files: parts

A module that has grown too large for one file can be split into **parts**:
files that hold some of its items. The module's own file lists its parts, in
order, with `part NAME;`, and each part, the file `NAME.kl` beside it,
starts with `part of MODULE;`:

```kl module=shapes
// shapes.kl
part shapes_area;

pub struct Rect { pub w: i64, pub h: i64 }

pub fn describe(r: *const Rect) -> i64 {
    r.area() + margin()
}
```

```kl module=shapes_area
// shapes_area.kl
part of shapes;

impl Rect {
    pub fn area(self) -> i64 {
        self.w * self.h
    }
}

fn margin() -> i64 { 1 }
```

```kl
use shapes;

fn main() {
    let r = shapes.Rect { w: 3, h: 4 };
    print(r.area(), " ", shapes.describe(&r), "\n");
}
```
```text output
12 13
```

A module and its parts are one module: the parts see the module's items
and each other's, private ones too, by their plain names; they use the
modules the module's file `use`s; and a part may write methods of the
module's types (`impl Rect` above), which no other module can. Other
modules see one module, `shapes`, whatever file an item is in.

- A part has no `use` of its own (write it in the module's file) and no
  parts of its own.
- A part isn't a module: `use shapes_area;` is an error that names its
  module.
- klc reads a module's parts because its file lists them, from the
  module's directory, right after the module's file and in the listing's
  order. It never looks for parts in a directory.
- `part` and `of` are words only in these two declarations: elsewhere they
  are ordinary names.

A part given to klc (`klc check shapes_area.kl`), or open in the editor,
stands for its module: klc reads the module's file beside it and checks the
whole module. In the editor, hover, going to a definition, references and
renaming see the whole module from whichever of its files you are in, and a
problem in a part that isn't open is shown at its `part` line.

```kl module=tools
part tools_more;

pub fn one() -> i64 { two() - 1 }
```

```kl module=tools_more
part of tools;

fn two() -> i64 { 2 }
```

```kl fail
use tools_more;

fn main() {}
```
```text error
error: `tools_more` is a part of module `tools`, not a module: it can't be used on its own
= help: write `use tools;`: a part's items are its module's
```
