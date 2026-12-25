# 8. Methods

A struct or an enum can have functions of its own, written in an `impl`
block: `p.len()` rather than `point_len(&p)`, `Point.new(1, 2)` rather
than `point_new(1, 2)`. They are ordinary functions under a type's name.
A method's first parameter, its *receiver*, is the value it is called on,
and a call lends or moves it exactly as the plain call would, so the
rules of chapter 6 apply unchanged.

## `impl` blocks and associated functions

```kl
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    /// A point from its coordinates.
    fn new(x: i32, y: i32) -> Point {
        Point { x: x, y: y }
    }

    fn origin() -> Self {
        Self { x: 0, y: 0 }
    }
}

fn main() {
    let p = Point.new(3, -4);
    let o = Point.origin();
    print(p.x, " ", p.y, " ", o.x, "\n");
}
```
```text output
3 -4 0
```

`impl Point { ... }` holds functions of `Point`. One without a receiver,
like `new` and `origin`, is an *associated function*: it is called as
`Point.new(...)`, the type's name, a dot and the function's, the way an
enum's variant is written. Inside the block, `Self` names the type, in
parameter, result and local types and in struct literals (`Self { x: 0,
y: 0 }`), and `Self.new(...)` calls another of its functions. `self` and
`Self` name nothing else: no variable, function, type, field, variant or
method may take either name.

A type may have several `impl` blocks, anywhere in its module; their
functions share one namespace. Kl has no constructors: `new` is a
convention, and a struct literal still works anywhere the fields can be
seen.

## Methods and their receivers

A method's first parameter is its receiver, written one of three ways:

| Receiver | It is | `p.f(...)` passes | Like the function |
|---|---|---|---|
| `self` | a read-only view, `*const Self` | `&p` | `fn f(self: *const Point)` |
| `var self` | a writable view, `*Self` | `&p`, which must be writable | `fn f(self: *Point)` |
| `self: Self` | the value | `p`: a copy, or a move if it owns memory | `fn f(self: Point)` |

```kl
fn abs(v: i32) -> i32 {
    if v < 0 { -v } else { v }
}

struct Point {
    x: i32,
    y: i32,
}

impl Point {
    fn new(x: i32, y: i32) -> Point {
        Point { x: x, y: y }
    }

    /// The taxicab distance from the origin.
    fn len(self) -> i32 {
        abs(self.x) + abs(self.y)
    }

    fn move_by(var self, dx: i32, dy: i32) {
        self.x += dx;
        self.y += dy;
    }

    fn into_x(self: Self) -> i32 {
        self.x
    }
}

fn main() {
    var p = Point.new(1, -2);
    print(p.len(), "\n");
    p.move_by(3, 1);
    print(p.x, " ", p.y, " ", p.len(), " ", p.into_x(), "\n");
}
```
```text output
3
4 -1 5 4
```

`self` is a pointer, so `self.x` reads through it (as `q.x` does for any
`*Point`), and `*self` is the whole value. A `self` method may only read:
writing through `self` is an error that says to declare it `var self`.

## What a call passes

`p.move_by(3, 1)` is `Point.move_by(&p, 3, 1)`, and needs what that call
needs: `&p` of a `let` is a read-only pointer, so `var self` needs a `var`.

```kl fail
struct Counter { n: i64 }

impl Counter {
    fn bump(var self) { self.n += 1; }
}

fn main() {
    let c = Counter { n: 0 };
    c.bump();
}
```
```text error
error: the method `Counter.bump` takes `var self`, a writable view, but a pointer to a `let` variable is read-only
note: `c` is declared with `let` here
= help: declare `c` with `var`; or, if `bump` doesn't change `self`, declare it `self`
```

The receiver can be any value of the type:

- **A place** (a variable, a field, an element: `p`, `s.corner`,
  `pts[i]`): `&` of it, as above.
- **A view** (`q: *Point` or `*const Point`): `q` itself, so methods work
  through pointers, and on `self` inside another method. A `var self`
  method needs a writable view.
- **A box** (`b: box Point`, or a view of one, `*box Point`): it lends a
  view of what it holds, as for any argument, writable when `b` is a `var`.
- **A temporary** (a call's result, a literal, a register field): for a
  `self` method it is kept for the call, so `Point.new(5, 5).len()` works,
  and so do chains. A `var self` method needs a place, as `&` does: what
  it changed in a temporary would be lost (in a register field, the
  register would never be written). Store the value in a `var`, call, and
  write it back if it came from a register. An `if`, `match` or block
  value that owns memory can't be a view receiver either: viewing it would
  move the owner it gives (a variable's) into the temporary.
- **A raw pointer**: in `unsafe` only, like `r.x`; for `self: Self`, the
  value `*r`.

A `self: Self` method gets the value. For a type that owns memory that is
a move, and the receiver can't be used afterwards; a receiver reached
through a view can't be moved out, as with `*q` anywhere:

```kl
struct Stack {
    items: [dyn]i64,
}

impl Stack {
    fn push(var self, v: i64) {
        append(&self.items, v);
    }

    /// A view of the top: it views what `self` views.
    fn top(self) -> *const i64 {
        &self.items[self.items.len - 1]
    }

    /// Takes the stack apart: the caller owns the items now.
    fn into_items(self: Self) -> [dyn]i64 {
        self.items
    }
}

fn main() {
    var s = Stack { items: [] };
    s.push(1);
    s.push(2);
    print(*s.top(), "\n");
    let items = s.into_items();
    print(items.len, "\n");
}
```
```text output
2
2
```

The borrow rules see the call as the plain call with `&s`. `top` returns a
view (the one-input rule: its only view parameter is `self`), so the view
keeps `s` borrowed while it is used, and `push` can't change `s` meanwhile:

```kl fail
struct Stack { items: [dyn]i64 }

impl Stack {
    fn push(var self, v: i64) { append(&self.items, v); }
    fn top(self) -> *const i64 { &self.items[self.items.len - 1] }
    fn into_items(self: Self) -> [dyn]i64 { self.items }
}

fn main() {
    var s = Stack { items: [] };
    s.push(1);
    let t = s.top();
    s.push(2);
    print(*t, "\n");
    let xs = s.into_items();
    s.push(3);
}
```
```text error
error: cannot lend a writable view of `s` to this call while a read-only view of `s` is in use
note: the view is taken here
error: `s` is borrowed here after it was moved
note: `s` is moved here
```

The receiver's view is lent the way any argument's is: read-only until
the call happens, so `s.push(s.items.len)` reads `s` for the argument and
then lends it writably (two-phase, chapter 6). A view of a top-level
variable that owns memory can't be held across a call, and a method call
on one (`G.count()`) lends that view to the call: an error, as
`Bag.count(&G)` is.

## Enums

Methods work the same on enums, C-like and tagged; `match *self` looks at
the value through the receiver:

```kl
enum Shape {
    Circle(i32),
    Rect(i32, i32),
}

impl Shape {
    fn square(side: i32) -> Shape {
        Shape.Rect(side, side)
    }

    fn area(self) -> i32 {
        match *self {
            Shape.Circle(r) => 3 * r * r,
            Shape.Rect(w, h) => w * h,
        }
    }

    fn grow(var self, k: i32) {
        match *self {
            Shape.Circle(r) => *self = Shape.Circle(r * k),
            Shape.Rect(w, h) => *self = Shape.Rect(w * k, h * k),
        }
    }
}

enum Light { Red, Amber, Green }

impl Light {
    fn next(self: Self) -> Light {
        match self {
            Light.Red => Light.Green,
            Light.Green => Light.Amber,
            Light.Amber => Light.Red,
        }
    }
}

fn main() {
    var s = Shape.square(3);
    s.grow(2);
    print(s.area(), " ", Shape.Circle(2).area(), "\n");
    let l = Light.Red.next().next();
    print(l == Light.Amber, "\n");
}
```
```text output
36 12
true
```

`Shape.square` and `Shape.Circle` are both written after the enum's name,
so a function can't have a variant's name. A struct's method can have a field's, if the
field isn't `pub` and can't be called: `p.x` is the field, `p.x()` the method (chapter 13).

## Chains, and methods as values

A method that returns a value, or a view, can be called on again:

```kl
struct Point { x: i32, y: i32 }

impl Point {
    fn new(x: i32, y: i32) -> Point { Point { x: x, y: y } }
    fn swapped(self) -> Self { Self.new(self.y, self.x) }
    fn me(var self) -> *Self { self }
    fn move_by(var self, d: i32) { self.x += d; }
    fn sum(self) -> i32 { self.x + self.y }
}

fn main() {
    var p = Point.new(1, 2);
    p.me().me().move_by(10);
    print(p.x, " ", Point.new(1, 5).swapped().sum(), "\n");

    // A method as a function value: its receiver is the first argument.
    let f: fn(*const Point) -> i32 = Point.sum;
    print(f(&p), " ", Point.sum(&p), "\n");
}
```
```text output
11 6
13 13
```

`Point.sum` without a call is the function as a value, of type
`fn(*const Point) -> i32` (a `var self` method's takes a `*Point`, a
`self: Self` one's a `Point`), and `Point.sum(&p)` calls it with every
argument written. `p.sum` without `()` is an error with a hint: a method
isn't a field, and a value can't carry its receiver along. An `unsafe fn`
method is called only in `unsafe` code, and can't be a function value.

## Methods in modules

A method is private to its module unless it is `pub`, like any function.
Another module calls `pub` ones on values of the type, and its associated
functions as `geo.Point.new(...)` (or `Point.new(...)` after `use
geo.{Point};`):

```kl module=geo
pub struct Point {
    x: i64,
    y: i64,
}

impl Point {
    pub fn new(x: i64, y: i64) -> Point {
        Point { x: x, y: y }
    }

    pub fn norm1(self) -> i64 {
        self.ax() + abs(self.y)
    }

    // Private: only `geo` calls it.
    fn ax(self) -> i64 {
        abs(self.x)
    }
}

fn abs(v: i64) -> i64 {
    if v < 0 { -v } else { v }
}
```

```kl
use geo;

fn main() {
    let p = geo.Point.new(3, -4);
    print(p.norm1(), "\n");
}
```
```text output
7
```

`p.ax()` here would be an error naming `ax` as private to `geo`. The
`impl` block must be in the type's own module, so all of a type's methods
are in one place: methods can't be added to another module's types, nor
to the built-in ones (`str`, slices, `[dyn]T`, String, the integers,
`Option` and `Result`, which have methods of their own: chapter 9).

Two of klc's libraries have methods: `random`'s generator
(`rng.next()`, `rng.below(n)`, `rng.range(lo, hi)`) and `text`'s split
(`parts.next(s)`, `parts.next_word(s)`); each is the module's function
called on the value (`rng.range(1, 7)` is `random.range(&rng, 1, 7)`).
`random.Rng.seed(n)` and `text.Split.new(c)` are `random.seed(n)` and
`text.split(c)` as associated functions.

## Methods of generic types

A generic struct or enum (chapter 10) has its methods in an
`impl` written for all of it, with the type's parameters: `impl<T>
Stack<T> { ... }`, never `impl Stack<i64>`. Inside, `Self` is `Stack<T>`.
An `impl` may put bounds on them, and its methods are then there only for
the types that have the bounds:

```kl
struct Pair<T> {
    a: T,
    b: T,
}

impl<T> Pair<T> {
    fn swap(self: Self) -> Self {
        Self { a: self.b, b: self.a }
    }
}

impl<T: PartialOrd + Copy> Pair<T> {
    fn larger(self) -> T {
        if self.b > self.a { self.b } else { self.a }
    }
}

fn main() {
    let p = Pair { a: 3, b: 8 };
    print(p.swap(), " ", p.larger(), "\n");
}
```
```text output
Pair { a: 8, b: 3 } 8
```

`p.larger()` on a `Pair<String>` would be an error at the call: String
isn't `Copy`. A method's name is unique across all of a type's `impl`
blocks, generic or not.

## Methods of view structs

A struct marked as holding views (`struct Lexer<'a> { src: str, pos: i64
}`, chapter 6) has its methods in `impl Lexer`, without the mark. A
method that advances it takes `var self`, and may give out views of the
text it holds that outlive the call and the struct's next advance; one that
only reads takes `self`, through which nothing the struct holds can be
written:

```kl
struct Cursor<'a> { v: []const i64, at: i64 }

impl Cursor {
    fn cur(self) -> *const i64 {
        &self.v[self.at]
    }

    fn rest(self) -> []const i64 {
        self.v[self.at..]
    }

    fn step(var self) {
        self.at += 1;
    }
}

fn main() {
    let xs: [4]i64 = [1, 2, 3, 4];
    var c = Cursor { v: xs[..], at: 0 };
    let first = c.cur();
    c.step();
    c.step();
    print(*first, " ", *c.cur(), " ", c.rest().len, "\n");
}
```
```text output
1 3 2
```

`first` views `xs`'s element, not `c`: what a method returns views what
the struct holds when its body says so (chapter 6, "Methods on a view
struct"). That is held elision: no lifetime is written, and the result
lives as long as the text, not as long as the borrow of `c`. A method may
also name the struct's lifetime, in `impl Cursor` or in `impl<'a>
Cursor<'a>` (Rust's header): `fn rest(self) -> []'a const i64` says what the
elided form already means. To return a view of another parameter than the
receiver, name a lifetime for it (appendix A). A trait's
methods take no lifetime yet.

## Methods from traits

An `impl` block isn't the only place a type's methods come from: `impl
Shape for Square { ... }` (chapter 11) gives `Square` the methods of the
trait `Shape`, and the prelude's traits give every type some (`clone`,
`eq`, `cmp` on the ordered ones). `x.m()` looks for `m` in this order: the
methods of the type's own `impl` blocks (and the built-in methods of
built-in types), then a field of a function type, then the methods of the
traits the type implements, among those the file sees. Methods and fields
you wrote therefore always win, and a trait you add never changes what a
call you already wrote means:

```kl
struct Square { side: i64 }

trait Shape {
    fn area(self) -> i64;
    fn name(self) -> str;
}

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
    fn name(self) -> str { "square" }
}

impl Square {
    /// Hides `Shape.name` for `x.name()`: the own `impl` comes first.
    fn name(self) -> str { "a plain square" }
}

fn main() {
    let s = Square { side: 3 };
    print(s.name(), " ", Shape.name(&s), " ", s.area(), "\n");
}
```
```text output
a plain square square 9
```

Chapter 11 has the rest.

## What `x.y` means

A dot has several meanings, and klc tries them in this order:

1. `m.y` where `m` is a module the file uses: module `m`'s item `y`
   (`geo.Point`; then `geo.Point.new`). No local, function, type, global
   or device may have a used module's name, so this never competes.
2. `x` is a local variable: `y` is a field of its value, or a method
   (methods are on structs and enums, and on views and boxes of them, and
   the traits' methods on every type; `.len` and `.cap` are built in for
   arrays, slices, strings and `[dyn]`). A local hides the types,
   devices and globals of its name.
3. `x` names an enum: its variant `y`, or its function `y`.
4. `x` names a struct: its function `y`.
5. `x` names a device: its register `y` (`Dev.reg.field` and
   `Dev.reg.trigger()` as in chapter 17).
6. `x` is a top-level variable: a field or method of its value.
7. `x` names a trait (and no local): its method or associated function
   `y` (`Shape.area(&s)`, `Shape.unit()`; chapter 11). `x` names a type
   parameter: a function or method of its bounds (`T.unit()`). `x` names a
   built-in type (`i64`, `String`): its built-in items (`u8.MAX`), then the
   associated functions of the traits the file sees.
8. Anything else (`f().y`, `xs[i].y`, `(*p).y`): a field or method of the
   value.

Types, traits, devices, globals and functions share one namespace, so at
most one of 3 to 7 applies. In a call, `x.y(...)` is a method call when `y`
is a method, else a call of the function value held in the field `y`; a
method of a trait is found last (see above).

## Exercises

1. Give the expression tree of chapter 7 a method `eval(self) -> i64`,
   and a `size(self) -> i64` that counts its nodes. Run with `--leak-check`
   and check that dropping the tree gives everything back.
2. Write a `Ring` of 8 `i64`s (a fixed array, a start and a count) with
   `push(var self, v)`, `pop(var self) -> i64` and `len(self) -> i64`.
   What does the compiler say if `len` is declared `var self` and called
   on a `let` ring? And if `push` is declared `self`?
3. Make `move_by` of this chapter a function value and call it from a
   `[2]fn(*Point, i32, i32)` table.
