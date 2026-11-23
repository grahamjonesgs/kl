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

**No closures.** A function value is just a function; it captures nothing.
Context goes in explicitly, usually as a pointer parameter:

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
0. There is **no** conversion from an integer to an enum (`3 as Dir` is an
error): that would make a value with no variant.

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
small expression tree, with the heap and `defer` from chapter 6: each node
owns its operands (`box Expr`), and `eval` only looks, through a read-only
pointer:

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

fn release(e: box Expr) {
    match *e {
        Expr.Add(a, b) => { release(a); release(b); }
        Expr.Mul(a, b) => { release(a); release(b); }
        Expr.Num(_) => {}
    }
    free(e);
}

fn main() {
    let e = bin(true, num(2), bin(false, num(3), num(4)));    // 2 + 3 * 4
    defer release(e);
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

`match` is a statement or an expression, on integers, bools and enums.
(A pointer needs `*p` first.)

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

- `Enum.Variant`, or `Enum.Variant(a, _, c)`, which binds each value to a new
  immutable variable or ignores it with `_`. You must list every value.
  Nested patterns aren't supported: bind the value, then `match` it in the
  arm.
- integer and character literals (`-1`, `'a'`), `true` and `false`;
- `_`, or a name, which matches anything (a name binds the value);
- `p | q`: alternatives, which can't bind names.

`pattern if cond =>` adds a guard, which is tested after the bindings. The
arms are tried in order. The value matched is evaluated once, and bindings
are copies. A value that owns memory (a `box`, a String...) moves out into
its binding when the function owns what is matched (a local, or a
temporary); when what is matched is reached through a view, an index or a
global, the binding is a view of it instead (`*const T`, `[]const T` or
`str`, writable if the place is). The expression tree above does both: `eval`
reads through a view, `release` takes the tree apart. A guard can't move a
binding: if it fails, the next arm binds the value again.

### Exhaustiveness

Without a `_` or a name arm, a match on an enum must name every variant, a
match on a bool both values, and a match on an integer always needs a catch-all.
Arms with a guard don't count. The error names what is missing:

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

A pattern after a catch-all, or one that repeats an earlier one, is also an
error:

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
2. Add a `Neg(box Expr)` variant to the expression tree, evaluate it, and keep
   `release` free of leaks. Run with `--leak-check`.
3. Write `enum Cmd { Led(u16), Wait(i64), Stop }` and a `run(c: Cmd) -> bool`
   that prints what each does and returns false for `Stop`. What error do you
   get if you leave out the `Stop` arm?
