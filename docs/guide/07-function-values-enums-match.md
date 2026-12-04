# 7. Function values, enums and match

## Function values

Functions are values. A function's name, written without a call, has a
function type, and you can store it, pass it and call it:

```kl
fn double(x: i64) -> i64 { x * 2 }
fn square(x: i64) -> i64 { x * x }
fn negate(x: i64) -> i64 { -x }

fn apply(f: fn(i64) -> i64, v: i64) -> i64 {
    f(v)
}

fn main() {
    print(apply(double, 4), " ", apply(square, 4), "\n");

    let table = [double, square, negate];       // [3]fn(i64) -> i64
    print("table:");
    for i in 0..3 {
        print(" ", table[i](7));
    }
    print("\n");
}
```
```text output
8 16
table: 14 49 -7
```

`fn(A, B) -> R` is a function type, and `fn(A)` returns nothing. A `->` binds
to the innermost `fn`, so `fn() -> fn() -> i64` is a function returning a
function. Types match exactly: the same parameter types, in order, and the
same result.

Function values go anywhere a value does: variables, struct fields, arrays,
`[dyn]` arrays, behind pointers. The call forms are `f(x)`, `s.handler(x)`,
`table[i](x)`, `choose(n)(x)` and `(*pf)(x)`. `==` and `!=` ask whether two
function values are the same function.

A function value is just a function; it captures nothing. Context goes in
explicitly, usually as a pointer parameter (or in a closure, below):

```kl
struct Counter { n: i64 }

struct Button { name: str, on_press: fn(*Counter, i64) }

fn add(c: *Counter, by: i64) { c.n += by; }
fn reset(c: *Counter, by: i64) { c.n = by; }

fn main() {
    let buttons = [
        Button { name: "plus", on_press: add },
        Button { name: "reset", on_press: reset },
    ];
    var c = Counter { n: 0 };
    buttons[0].on_press(&c, 5);
    buttons[0].on_press(&c, 5);
    print(buttons[0].name, " -> ", c.n, "\n");
    buttons[1].on_press(&c, 1);
    print(buttons[1].name, " -> ", c.n, "\n");
}
```
```text output
plus -> 10
reset -> 1
```

Built-ins (`print`, `free`, ...) aren't values. A function value can be
`null`, which is the zero value, so a struct from `alloc` has null function
fields. Calling a null function value panics with `call of a null function
value`.

## Closures

A closure is a function written where it is used, which may use the
variables around it. It is written as Rust writes it: the parameters
between bars, then the body.

```kl
fn apply<F: Fn(i64) -> i64>(f: F, v: i64) -> i64 {
    f(v)
}

fn main() {
    let k = 10;
    let add_k = |x: i64| x + k;             // uses `k`, from around it
    print(add_k(1), " ", apply(add_k, 2), " ", apply(|x| x * 3, 4), "\n");

    let mul = |x: i64, y: i64| x * y;       // parameter types written
    let pick = |x: i64| -> i64 {            // a return type needs a block
        if x > 0 { x } else { 0 }
    };
    let hi = || print("hi\n");              // no parameters
    hi();
    print(mul(3, 4), " ", pick(-5), "\n");
}
```
```text output
11 12 12
hi
12 0
```

A closure's parameter types come from where it is used: the bound of the
function it is given to (`F: Fn(i64) -> i64` says `x` is an `i64`), or a
function type expected. Otherwise they are written (`|x: i64|`). Its result
comes from the bound, or from its body (with `return` and `?`, which
leave the closure, not the function around it).

### What a closure captures

A closure uses the variables around it as Rust's does, and the rule is
chosen so that you never see a copy where Rust would see the variable
itself:

- a `let` (or a parameter) of a small `Copy` type, a number say, is
  **copied** into the closure: it can't change, so a copy is the same;
- a `var` is **viewed**: the closure reads its current value, and a write
  in the closure (`n += x`) changes the variable itself;
- an owner (a `String`, a `[dyn]` array) the body only reads is viewed;
  one the body uses by value (`let t = s;`) is **moved** into it.

```kl
fn main() {
    var total = 0;
    let add = |x: i64| total += x;          // views `total`, writably
    add(3);
    add(4);
    print(total, "\n");

    let name = format("door");
    let size = || name.len;                 // views `name`
    print(size(), " ", name, "\n");

    let give = move || name;                // `move`: moves `name` in
    print(give(), "\n");
}
```
```text output
7
4 door
door
```

`move` copies or moves everything the closure uses, as Rust's does:
`var count = 0; var tick = move || { count += 1; count };` counts in the
closure's own copy, and `count` stays 0.

While a closure that views a variable may still be called, the variable is
borrowed, as by `&n` (chapter 6): `var f = |x: i64| n += x; print(n);
f(1);` is refused, and `f(1); print(n);` is fine.

### `Fn`, `FnMut` and `FnOnce`

Every closure has a type of its own, which can't be written. A function
names what it needs of one with a bound: `Fn` (called through a read-only
view: it changes nothing it captures), `FnMut` (it changes what it
captures; calling it needs a `var`) or `FnOnce` (it may give away what it
owns, so it is called once). The arguments are written in parentheses and
the result after `->`: `F: FnMut(i64)`, `G: Fn(str, i64) -> bool`. Function
values have all three.

```kl
fn twice<F: FnMut()>(f: F) {
    var f = f;                              // calling it changes it
    f();
    f();
}

fn main() {
    var n = 0;
    twice(|| n += 5);
    print(n, "\n");
}
```
```text output
10
```

A closure that captures nothing is a plain function: it fits a `fn` type,
so `let ops: [2]fn(i64) -> i64 = [|x| x + 1, |x| x * 2];` is a table of
functions.

A closure is returned from a function only as a `fn` (capturing nothing:
`fn adder() -> fn(i64) -> i64 { |x| x + 1 }`), since its own type can't be
written; a closure may return a closure (`let adder = |k: i64| move |x:
i64| x + k;`). `break` and `continue` can't leave a loop outside a closure,
and a closure can't return a view, compare or print, or be named in a
type.

### View closures

A closure that views something (a `var`, an owner it reads, a `str` or
slice parameter, `self`) holds a view, so it is a **view closure**:
second-class, like a tuple holding a view (chapter 6). It lives in locals,
parameters and temporaries, and can be given to a function that only calls
it: klc works out, for each `Fn`-bounded parameter, whether the function
only calls it (hover shows it), and refuses a view closure where the
function keeps it (in a struct, a `[dyn]` array, its result). A closure
that only copies and moves is an ordinary value and goes anywhere.

The library's methods that take a function are written that way: the
iterator consumers (`for_each`, `fold`, `any`, `find`, ..., chapter 12),
`Option`'s and `Result`'s methods (`map`, `and_then`, ..., chapter 9), the
sorts and `retain` (chapter 5) only call their closure, so it may hold
views; the lazy iterator adapters (`map`, `filter`, ...) keep it, so it
can't (chapter 12 has the rewrites).

### Storing closures: `box dyn Fn`

A closure's type can't be written, so a struct field, a table or a
function's result can't hold one directly. A **trait object** of an `Fn`
trait can (chapter 11): `box dyn Fn(i64) -> bool`, `box dyn FnMut(u8)`,
`box dyn FnOnce() -> String`. A closure under `box` where one is expected
takes its parameter types from it; it must hold no view (a `move` closure
keeps its own copies). A field of such a type is called as `self.f(x)`.

```kl
struct Button {
    label: str,
    presses: i64,
    on_press: box dyn FnMut(i64) -> bool,
}

impl Button {
    fn press(var self) -> bool {
        self.presses += 1;
        self.on_press(self.presses)
    }
}

fn main() {
    let limit = 2;
    var buttons = [
        Button { label: "count", presses: 0, on_press: box move |n| n <= limit },
        Button { label: "loud", presses: 0, on_press: box |n| { print("loud ", n, "\n"); true } },
    ];
    for _ in 0..3 {
        for i in 0..2 {
            if !buttons[i].press() {
                print(buttons[i].label, " refused\n");
            }
        }
    }
    let double: box dyn Fn(i64) -> i64 = box |x| x * 2;
    print(double(21), "\n");
}
```
```text output
loud 1
loud 2
count refused
loud 3
42
```

A view closure (one that views a `var`) can't be boxed, but it can be
given as a view: `fn run(f: *dyn FnMut(i64))` takes `&c` of any closure
or function value with that signature, and its one compiled body serves
them all (Rust's `&mut dyn FnMut`).

## C-like enums

```kl
enum Dir { North, East, South, West }

enum Code: i8 { Ok = 0, Warn = 5, Err, Fatal = -128 }

fn turn(d: Dir) -> Dir {
    match d {
        Dir.North => Dir.East,
        Dir.East => Dir.South,
        Dir.South => Dir.West,
        Dir.West => Dir.North,
    }
}

fn main() {
    let d = turn(Dir.West);
    print(d, " ", d == Dir.North, " ", Dir.South as i64, "\n");
    print(Code.Err as i8, " ", Code.Fatal as i8, "\n");
}
```
```text output
North true 2
6 -128
```

An enum with no data is just its tag. `print` (and `append`) writes the
variant's name. Variants are written `Dir.North`. `==` and `!=` work, and `as`
converts to an integer. The tag is an `i64` unless a type follows `:`. A
variant's value is the one after `=`, or the previous plus one, starting at
0. `n as Dir` converts an integer back, and panics when no variant has that
value; `Dir.from_int(n)` gives an `Option<Dir>` instead (chapter 2), so an
enum never holds a value that is no variant's.

The zero value of an enum (what `alloc` gives) is the variant whose value is
0. If there is none, it prints as `<invalid Level>`, and a `match` without a
`_` arm panics on it.

## Tagged unions

Give a variant values and the enum becomes a tagged union: a tag plus data.
The values are positional.

```kl
enum Shape {
    Circle(i64),
    Rect(i64, i64),
    Empty,
}

fn area(s: Shape) -> i64 {
    match s {
        Shape.Circle(r) => 3 * r * r,
        Shape.Rect(w, h) if w == h => w * w,
        Shape.Rect(w, h) => w * h,
        Shape.Empty => 0,
    }
}

fn main() {
    print(area(Shape.Circle(2)), " ", area(Shape.Rect(3, 3)), " ", area(Shape.Rect(2, 5)), " ", area(Shape.Empty), "\n");
}
```
```text output
12 9 10 0
```

A tagged union is a value like a struct: copied by `let`, assignment and
calls (or moved, when a variant holds an owner: chapter 6). It is as big as its largest variant. `==` is true for the same
variant with equal values (compared as chapter 5 describes), so
`s == Shape.Empty` tests for one variant; use `match` to get at the values.
`print` writes it as it is written: `Shape.Circle(5)`, `Shape.Empty` (a
C-like enum's variant prints by its name alone, `North`). A variant's
values have no names; to name them, make a variant hold a struct. A
variant isn't a function (`Shape.Circle` alone is an error).

```kl
enum Shape {
    Circle(i64),
    Rect(i64, i64),
    Label(str),
    Empty,
}

fn main() {
    var s = Shape.Rect(2, 3);
    print(s == Shape.Rect(2, 3), " ", s != Shape.Rect(3, 2), " ", s == Shape.Empty, "\n");
    s = Shape.Label("door");
    let shapes = [Shape.Circle(1), s, Shape.Empty];
    print(shapes[1] == Shape.Label("door"), " ", shapes == [Shape.Circle(1), Shape.Label("door"), Shape.Empty], "\n");
}
```
```text output
true true false
true true
```

An enum may refer to itself through a box or a `[dyn]` array. Here is a
small expression tree, with the heap from chapter 6: each node owns its
operands (`box Expr`), and `eval` only looks, through a read-only pointer.
Dropping the tree at the end of `main` drops every node, so there is nothing
to release by hand:

```kl flags="--leak-check"
enum Expr {
    Num(i64),
    Add(box Expr, box Expr),
    Mul(box Expr, box Expr),
}

fn num(n: i64) -> box Expr {
    var e = alloc(Expr);
    *e = Expr.Num(n);
    e
}

fn bin(add: bool, a: box Expr, b: box Expr) -> box Expr {
    var e = alloc(Expr);
    *e = if add { Expr.Add(a, b) } else { Expr.Mul(a, b) };
    e
}

fn eval(e: *const Expr) -> i64 {
    match *e {
        Expr.Num(n) => n,
        Expr.Add(a, b) => eval(a) + eval(b),
        Expr.Mul(a, b) => eval(a) * eval(b),
    }
}

fn main() {
    let e = bin(true, num(2), bin(false, num(3), num(4)));    // 2 + 3 * 4
    print(eval(e), "\n");
}
```
```text output
14
```
```text stderr
0 allocations outstanding (5 allocated, 5 freed)
```

## match

`match` is a statement or an expression, on integers, bools, enums,
structs, tuples and strings. (A pointer needs `*p` first.)

```kl
fn main() {
    let ready = true;
    print(match ready { true => "go", false => "wait" }, "\n");

    let n = -3;
    match n {
        0 => print("zero"),
        1 | 2 | 3 => print("small"),
        x if x < 0 => print("negative ", x),
        _ => {}
    }
    print("\n");
}
```
```text output
go
negative -3
```

The patterns are:

- `Enum.Variant`, or `Enum.Variant(p1, p2)`, with a pattern for each of the
  variant's values; `..` among them stands for the values not matched
  (`Shape.Rect(a, ..)`, `Some(..)`, `V(x, .., z)`), at most once;
- `Name { a, b: p, .. }`, a struct: each field named is bound to a variable
  of its name (`a`) or matched by a pattern (`b: p`); `..` ignores the
  fields not named, which must otherwise all be there;
- `(p1, p2)`, a tuple (chapter 2), with a pattern for each element, or
  `..` for those not matched: `(a, ..)`, `(.., z)`, `(a, .., z)`;
- integer and character literals (`-1`, `'a'`, `u8.MAX`), `true` and
  `false`, and string literals (`"on"`, which match a `str` or `String`
  with those bytes);
- ranges of integers or characters, as in Rust: `1..=9`, `'a'..='z'`,
  `0..10` (10 left out), `100..`, `..=-1` (chapter 3);
- `_`, or a name, which matches anything (a name binds the value);
- `name @ p`, which binds the value to `name` when `p` matches it:
  `n @ 1..=9`, `s @ Some(_)`;
- `p | q`: alternatives, which can't bind names (`n @ (1 | 2)` binds
  outside them).

Patterns nest to any depth: `Some(Point { x, y: 0 })`, `Ok(Some(3))`,
`Err(ParseError.Empty)`, `(a, Some(b))`, `Shape.Rect(Point { x: 0, .. }, _)`,
`Err(E.A | E.B)`. The same patterns work in `if let`, `while let` and
`let ... else` (chapter 9), in a plain `let` (`let (a, b) = pair;`, where
the pattern must match every value) and in `for` (`for (k, v) in pairs`):

```kl
struct Point { x: i64, y: i64 }

enum Shape { Circle(Point, i64), Rect(Point, Point), Dot }

fn describe(s: Shape) -> str {
    match s {
        Shape.Circle(Point { x: 0, y: 0 }, _) => "a circle at the origin",
        Shape.Circle(_, r) if r > 10 => "a big circle",
        Shape.Circle(_, _) => "a circle",
        Shape.Rect(Point { x: 0, .. }, _) | Shape.Rect(_, Point { x: 0, .. }) => "a rectangle touching the y axis",
        Shape.Rect(_, _) => "a rectangle",
        Shape.Dot => "a dot",
    }
}

fn main() {
    let o = Point { x: 0, y: 0 };
    print(describe(Shape.Circle(o, 1)), "\n");
    print(describe(Shape.Circle(Point { x: 2, y: 3 }, 20)), "\n");
    print(describe(Shape.Rect(Point { x: 5, y: 1 }, Point { x: 0, y: 9 })), "\n");
    let reply = match ("set", 7) {
        ("get", _) => "reading",
        ("set", n) if n > 0 => "writing",
        _ => "unknown",
    };
    print(reply, "\n");
}
```
```text output
a circle at the origin
a big circle
a rectangle touching the y axis
writing
```

`pattern if cond =>` adds a guard, which is tested after the bindings. The
arms are tried in order. The value matched is evaluated once, and bindings
are copies. A value that owns memory, at any depth, (a `box`, a String...) moves out into
its binding when the function owns what is matched (a local, or a
temporary); when what is matched is reached through a view, an index or a
global, the binding is a view of it instead (`*const T`, `[]const T` or
`str`, writable if the place is). The expression tree above does both: `eval`
reads through a view, `release` takes the tree apart. A guard can't move a
binding: if it fails, the next arm binds the value again.

`name @ p` follows the same rules, as in Rust. A plain value is copied
into `name` and into `p`'s names alike. An owner matched out of a place
the function owns moves into `name`, so `p` may only bind the parts that
own nothing (copies): `whole @ Entry { n, .. }` is fine, `s @ Some(text)`
on an `Option<String>` is an error (the String would move twice), and
`s @ Some(_)` binds nothing inside. Matched through a view, `name` is a
view of the whole value and `p`'s names views of its parts (read-only
views, when `p` binds a view of a part: two writable views of one value
could never both be used; parts that own nothing are copies, and leave
`name` writable). In the arm's guard, a `name` viewing the whole value is
read-only: the guard may test the value but not replace or empty it,
which would change the variant the match is testing (the body may):

```kl
enum Msg { Say(String), Move(i64, i64), Quit }

fn describe(m: *const Msg) {
    match *m {
        all @ Msg.Say(text) => print("say ", text, " in ", *all, "\n"),
        mv @ Msg.Move(0.., _) => print("forward ", *mv, "\n"),
        Msg.Move(x, y) => print("back ", x, ",", y, "\n"),
        Msg.Quit => print("quit\n"),
    }
}

fn keep(m: Msg) -> Option<Msg> {
    match m {
        s @ Msg.Say(_) => Some(s),
        Msg.Quit => None,
        moved @ Msg.Move(x, ..) if x < 0 => {
            print("dropped ", moved, "\n");
            None
        }
        other => Some(other),
    }
}

fn main() {
    var text: String = [];
    append(&text, "hi");
    let m = Msg.Say(text);
    describe(&m);
    let forward = Msg.Move(3, 4);
    describe(&forward);
    if let Some(Msg.Say(t)) = keep(m) {
        print("kept ", t, "\n");
    }
    let _ = keep(Msg.Move(-1, 0));
}
```
```text output
say hi in Msg.Say("hi")
forward Msg.Move(3, 4)
kept hi
dropped Msg.Move(-1, 0)
```

### Exhaustiveness

Without a `_` or a name arm, a match on an enum must name every variant, a
match on a bool both values, and a match on an integer every value of its
type, by literals and ranges (`i64.MIN..=-1`, `0`, `1..` cover an i64; as
in Rust). A match on a string always needs a catch-all: its values are too
many to list. Arms with a guard don't count. With nested patterns the same
holds at every depth, the way Rust checks it (by the "usefulness" of each
arm): a struct or tuple pattern covers its type when its parts do, and the
error shows a value no arm matches, integers as ranges (`6..=u8.MAX`).
The error names what is missing:

```kl fail
enum Shape { Circle(i64), Rect(i64, i64), Empty }

fn main() {
    let s = Shape.Empty;
    match s {
        Shape.Circle(r) => print(r),
    }
}
```
```text error
error: non-exhaustive match: missing variants `Shape.Rect`, `Shape.Empty`
```

Nested, it shows one value per variant at the top that no arm covers:

```kl fail
fn main() {
    let pair: (bool, Option<u8>) = (true, None);
    match pair {
        (true, _) => {}
        (false, Some(0)) => {}
        (false, None) => {}
    }
}
```
```text error
error: non-exhaustive match: `(false, Some(1..=u8.MAX))` not covered
```

A pattern after a catch-all, or one that repeats an earlier one (or that
the arms above cover between them), is also an error:

```kl fail
enum Dir { North, East }

fn main() {
    let d = Dir.North;
    match d {
        Dir.North => print(1),
        Dir.North => print(2),
        Dir.East => print(3),
    }
}
```
```text error
error: this pattern is never reached: `Dir.North` is already matched above
```

So is an alternative inside a pattern that the arms above, or the
alternatives before it, already match: the second `true` of
`Some(true | true)`. (Checking this is hard in general: a `match` whose
check would take more than a million steps is refused as too complex,
which no match written by hand comes near.)

A bare variant name (`North =>`) would be a new variable that matches
everything, so the compiler rejects it:

```kl fail
enum Dir { North, East }

fn main() {
    let d = Dir.North;
    match d {
        North => print("n"),
        _ => {}
    }
}
```
```text error
error: `North` here is a new name that matches every value, not the variant; write `Dir.North`
```

Two tagged unions are built in: `Option<T>` (`Some(x)` or `None`) and
`Result<T, E>` (`Ok(x)` or `Err(e)`), for a value that may be missing and an
operation that may fail. Chapter 9 is about them.

## Exercises

1. Make a `[4]fn(i64) -> i64` table indexed by a `Dir`'s value. Use
   `Dir.South as i64` to index it.
2. Add a `Neg(box Expr)` variant to the expression tree and evaluate it.
   Check with `--leak-check` that the tree is still given back.
3. Write `enum Cmd { Led(u16), Wait(i64), Stop }` and a `run(c: Cmd) -> bool`
   that prints what each does and returns false for `Stop`. What error do you
   get if you leave out the `Stop` arm?
