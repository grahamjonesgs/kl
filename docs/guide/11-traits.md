# 11. Traits

A *trait* names what a type can do: a list of methods. `impl Shape for
Square` says that a `Square` can, and a generic function with the bound
`T: Shape` (chapter 10) can then call those methods on any `T` it is given.
This is Rust's model, with Rust's names; the differences (no trait objects,
no blanket `impl`s) are listed at the end. Traits with parameters, associated
types and constants, and `where` have sections of their own below, and
chapter 12 builds the operators and conversions on them.

The bounds of chapter 10, `Copy`, `PartialEq`, `Ord`, `Display` and the
rest, were traits all along: they are the *prelude's* traits, which every
file sees, and this chapter shows how to write your own, and how your own
`impl`s of the prelude's change what `print`, `==` and `<` do.

## A trait and its implementations

```kl
/// Something with an area.
trait Shape {
    fn area(self) -> i64;
    fn name(self) -> str;
    /// Provided: every shape has it unless its `impl` gives its own.
    fn describe(self) -> String {
        format(self.name(), " of area ", self.area())
    }
}

struct Square { side: i64 }
struct Rect { w: i64, h: i64 }

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
    fn name(self) -> str { "square" }
}

impl Shape for Rect {
    fn area(self) -> i64 { self.w * self.h }
    fn name(self) -> str { "rect" }
    fn describe(self) -> String { format(self.w, "x", self.h, " rect") }
}

fn main() {
    let sq = Square { side: 3 };
    let r = Rect { w: 2, h: 3 };
    print(sq.area(), " ", r.name(), "\n");
    let d = sq.describe();
    let e = r.describe();
    print(d, " / ", e, "\n");
}
```
```text output
9 rect
square of area 9 / 2x3 rect
```

A trait lists *required* methods (a signature ending in `;`) and may give
*provided* ones a body, which every `impl` has unless it writes its own
(`Rect`'s `describe`). An `impl Trait for Type { ... }` writes each
required method once, with the trait's signature (the same receiver,
parameters and result, `Self` meaning the type) and nothing the trait
doesn't list:

```kl fail
trait Shape {
    fn area(self) -> i64;
    fn name(self) -> str;
}

struct Square { side: i64 }

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
    fn perimeter(self) -> i64 { 4 * self.side }
}

fn main() {}
```
```text error
`impl Shape` is missing the method `name`
`perimeter` isn't a method of trait `Shape`
```

A method's receiver is written as in chapter 8: `self` (a read-only view
of the value), `var self` (a writable one) or `self: Self` (the value
itself, moved or copied). A trait may also list *associated functions*,
with no receiver (`fn unit() -> Self;`), and generic methods
(`fn fold<A: Copy>(self, a: A, ...)`). Inside a trait, and in an `impl` of
a generic type, `Self` is the implementing type.

A trait is an item like a struct: it is private unless `pub`, it shares
its namespace with the types, and its methods are as visible as it is.
`trait` is a word only before a name and a `{` (or `:`), so a variable
called `trait` still works.

## Bounds with your traits

A bound is any trait the file sees. A generic body may call its bounds'
methods on a `T`, through a view or a box as for any method, and
`T.unit()` calls a bound's associated function:

```kl
trait Shape {
    fn area(self) -> i64;
    fn unit() -> Self;
}

struct Square { side: i64 }
struct Rect { w: i64, h: i64 }

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
    fn unit() -> Square { Square { side: 1 } }
}

impl Shape for Rect {
    fn area(self) -> i64 { self.w * self.h }
    fn unit() -> Rect { Rect { w: 1, h: 1 } }
}

/// The total area of shapes of one kind.
fn total<T: Shape>(xs: []const T) -> i64 {
    var sum = 0;
    for i in 0..xs.len {
        sum += xs[i].area();
    }
    sum
}

fn unit_area<T: Shape>() -> i64 {
    let u = T.unit();
    u.area()
}

fn main() {
    let squares = [Square { side: 2 }, Square { side: 3 }];
    print(total(squares[..]), " ", unit_area.<Rect>(), "\n");
    let r = Rect { w: 2, h: 3 };
    let s: Square = Shape.unit();
    print(Shape.area(&r), " ", Rect.area(&r), " ", s.side, " ", Square.unit().side, "\n");
    let f: fn(*const Rect) -> i64 = Rect.area;
    print(f(&r), "\n");
}
```
```text output
13 1
6 6 1 1
6
```

`total` is checked once, against `T: Shape`, and compiled once for each
type it is called with, as chapter 10 describes: `xs[i].area()` in
`total<Square>` is a plain call of `Square`'s `area`, with no table to look
it up in. The calls above are, in Rust's spelling:

| Written | Means | Rust |
|---|---|---|
| `x.area()` | the method, the receiver lent as chapter 8 says | the same |
| `T.unit()`, `Self.unit()` | a bound's associated function | `T::unit()` |
| `Square.area(&s)`, `Square.unit()` | the type's function, found through its `impl` | `Square::area(&s)` |
| `Shape.area(&s)` | the trait's method, `Self` from the receiver | `Shape::area(&s)` |
| `Wrap.area(&w)` | the same for a generic type named bare (`Wrap<T>`), its arguments inferred from the arguments | `Wrap::area(&w)` |
| `Shape.unit()` | `Self` from the type expected (`let s: Square = ...`) | `Shape::unit()` |
| `Rect.area`, `Shape.area` | a function value, as for any method | the same |
| `Wrap.area` | a generic type's function as a value, `Self` from the function type expected (`let f: fn(*const Wrap<i64>) -> i64 = Wrap.area;`) | `Wrap::area` |
| `Wrap.<i64>.area`, `Tree.<i64>.eq(&a, &b)` | an instance named with its type arguments, a struct's or an enum's | `Wrap::<i64>::area` |

These forms reach the prelude's traits as well, those a type has without
an `impl` (equality, `Clone`, `Debug`, `Display`, by themselves or by a
derive): `Level.clone`, `Tree.<i64>.eq(&a, &b)`, and on a generic type
named bare `D.eq(&a, &b)` or `S.clone(&s)`, where the traits of the
type's `impl`s come first (a trait of yours with an `eq` wins over
`PartialEq`'s there; with the type arguments written, both are found and
you say which). Type arguments go only on a generic type, in its number:
`P.<i64>.size` of a `P` without parameters is an error, as it is before
an inherent function.

A body knows of a `T` only what its bounds say, and a call of a type that
lacks the bound is refused where it is made, with the reason:

```kl fail
trait Shape {
    fn area(self) -> i64;
}

struct Blob { r: i64 }

fn twice<T>(x: *const T) -> i64 {
    x.area() * 2
}

fn total<T: Shape>(x: *const T) -> i64 {
    x.area()
}

fn main() {
    let b = Blob { r: 1 };
    print(total(&b), "\n");
}
```
```text error
the method `area` needs `T: Shape`
add the bound: `fn twice<T: Shape>`
`Blob` isn't `Shape`, which `total` needs of `T`
a `Blob` has no `impl Shape`
```

A method of a trait whose `impl` has bounds that the type's arguments
lack is reported as that bound's error, at the call: `` `i64` isn't
`Shape`, which `Stack<i64>.nm` needs of `T` ``, not "has no method".

Bounds join with `+` (`T: Shape + Display`). A bound on `Drop` is refused
(every type can be given to `drop`, below). Bounds go in the angle brackets
or in a `where` clause (chapter 10, and below).

### Supertraits

A trait may require another: `trait Grow: Shape` (or `: Shape + Display`)
means a type with `Grow` must have `Shape`, and a `T: Grow` may call
`Shape`'s methods too. This is how the prelude's `Ord` has `Eq` and
`PartialOrd`.

```kl
trait Shape {
    fn area(self) -> i64;
}

/// A shape that can grow; a `Shape` first.
trait Grow: Shape {
    fn scale(var self, k: i64);
    fn doubled(self: Self) -> Self {
        var me = self;
        me.scale(2);
        me
    }
}

struct Square { side: i64 }

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
}

impl Grow for Square {
    fn scale(var self, k: i64) {
        self.side *= k;
    }
}

fn grown_area<T: Grow>(x: T) -> i64 {
    let big = x.doubled();
    big.area()
}

fn main() {
    var s = Square { side: 3 };
    s.scale(2);
    print(s.area(), " ", grown_area(s), "\n");
}
```
```text output
36 144
```

### Which method a call means

`x.m(...)` looks for `m` in this order, first on the type of `x`, and then,
if there is none, on what a view or box of it points to:

1. a method of the type's own `impl` (chapter 8), and the built-in
   methods of built-in types (`Option`'s, `f64`'s);
2. a field of a function type, called;
3. a method of a trait the type implements, among the traits **the file
   sees**: the prelude's, those declared in the file, and those of the
   modules it uses (`use shapes;`, chapter 13).

So a trait never changes what an existing call means: your own methods and
fields come first. A trait's method written in an `impl` can't share a name
with a field of the type (the field would hide it: rename one). Two traits
that give the type a method of one name make the call ambiguous, and klc
asks you to say which: `Run.go(&x)` or `Go.go(&x)`. (`x.fmt(f)` is the
usual case: every type has `Display` and `Debug`.)

One difference from Rust: with an `impl` for `box T` (below), a method of
the pointee's own `impl` reached through the box comes before the trait's
method of the box itself, since the type's own methods come first. Rust
takes the box's trait method first. Write `Shape.area(&b)` for the box's.

## Implementations for built-in types

A trait can be implemented for an integer, a `String`, a `[dyn]T`, an
`Option<T>`, a tuple, a `box` and the other built-in types, in the module
that declares the trait (so a program can give its own traits to them, and
no module can take `i64`'s `Display` away from another), or, for a generic
trait, in the module of a type of yours among the trait's arguments
(below). A built-in type's
`self` is a `*const` view of it, so a method of `i64` reads `*self`:

```kl
trait Size {
    fn size(self) -> i64;
    fn zero() -> Self;
}

impl Size for i64 {
    fn size(self) -> i64 { *self }
    fn zero() -> i64 { 0 }
}

impl Size for String {
    fn size(self) -> i64 { self.len }
    fn zero() -> String { [] }
}

impl<T: Size> Size for [dyn]T {
    fn size(self) -> i64 {
        var n = 0;
        for i in 0..self.len {
            n += self[i].size();
        }
        n
    }
    fn zero() -> Self { [] }
}

impl<T: Size> Size for Option<T> {
    fn size(self) -> i64 {
        match *self {
            Some(x) => x.size(),
            None => 0,
        }
    }
    fn zero() -> Option<T> { None }
}

fn main() {
    let text = format("hello");
    print(5.size(), " ", i64.zero(), " ", text.size(), "\n");
    var xs: [dyn]i64 = [];
    append(&xs, 1, 2, 3);
    let o: Option<i64> = Some(9);
    print(xs.size(), " ", o.size(), "\n");
}
```
```text output
5 0 5
6 9
```

An `impl` is *for all of* a type: `impl<T: Size> Size for [dyn]T` has each
parameter once, in the type's order, as chapter 10's `impl<T> Stack<T>`;
bounds make the methods exist only for the arguments that have them. Not
allowed, with errors that say why:

- an `impl` for one instance (`impl Size for Stack<i64>`), or for a type
  parameter (`impl<T: Display> Size for T`, a *blanket* `impl`): use a
  bound, or an `impl` with a bound, instead;
- an `impl` for a view (`*const T`, `[]T`, `str`: a method of a view
  would have a view of a view as its `self`): implement it for `String`
  or for the type the view points to. So a method can't be called on a
  `str`; keep the text in a `String`;
- an `impl` for `()`, a function type, or `Formatter`;
- a method with the name of a built-in method of the type (`max` for an
  `f64`, `load` for an integer): `x.max(...)` would call the built-in one;
- an `impl` for a union that gives it a `Drop`.

An `impl` for a `box` is written with its parameter, `impl<T: Shape> Shape
for box T`; `impl Shape for box Node` is one instance of `box _`, which the
rule above refuses. For `b: box Node`, `b.area()` calls the box's `impl`
when there is one, and `(*b).area()` the node's. A view of a box (`p: *box
Node`) calls the box's `impl` too.

## Generic traits

A trait takes type parameters after its name, as a struct does, and a type
may implement it several times, once for each argument. The `impl`s are
told apart by what they are asked for: the argument's type, the expected
type or a bound.

```kl
trait Conv<T> {
    fn conv(x: T) -> Self;
}

struct Fx { bits: i32 }

impl Conv<i16> for Fx {
    fn conv(x: i16) -> Fx {
        Fx { bits: x as i32 * 10 }
    }
}

impl Conv<bool> for Fx {
    fn conv(x: bool) -> Fx {
        Fx { bits: if x { 1 } else { 0 } }
    }
}

/// A parameter with a default: `Combine` alone is `Combine<Self>`.
trait Combine<Rhs = Self> {
    fn combine(self: Self, r: Rhs) -> i32;
}

impl Combine for Fx {
    fn combine(self: Self, r: Fx) -> i32 {
        self.bits + r.bits
    }
}

impl Combine<i32> for Fx {
    fn combine(self: Self, r: i32) -> i32 {
        self.bits * r
    }
}

fn make<T, U: Conv<T>>(x: T) -> U {
    U.conv(x)
}

fn main() {
    let a = Fx.conv(3);
    let b = Fx.conv(true);
    let c: Fx = Conv.conv(5);
    let d: Fx = Conv.<i16>.conv(7);
    let e = <Fx as Conv<i16>>.conv(9);
    let f: Fx = make.<i16, Fx>(4);
    print(a.bits, " ", b.bits, " ", c.bits, " ", d.bits, " ", e.bits, " ", f.bits, "\n");
    print(a.combine(b), " ", Fx { bits: 2 }.combine(21), "\n");
}
```
```text output
30 1 50 70 90 40
31 42
```

- A trait's parameters take no bounds (`trait Foo<T: Copy>` is an error: the
  function or `impl` that needs `T: Copy` says so, as for a struct), and a
  default may name `Self` and the parameters before it. Defaults are on traits
  only; a struct's `<T = i64>` stays an error.
- `Conv.conv(5)` names the trait and lets the expected type give `Self` and
  the argument `T`; `Conv.<i16>.conv(7)` writes the trait's arguments (all of
  them); `<Fx as Conv<i16>>.conv(9)` is the *qualified form*, naming the
  type and the trait: Rust's `<Fx as Conv<i16>>::conv`.
- Two `impl`s that could both apply to one type are refused where the
  second is written (`impl Conv<i64> for W<T>` and `impl Conv<T> for W<T>`
  overlap at `W<i64>`).
- No blanket `impl`s: `impl<T: A> B for T` is an error (it would apply to
  types the module has never heard of). `Into` and `TryInto` are klc's rules
  from `From` and `TryFrom` (chapter 12) and can't be written.

## Associated types

A trait may declare a type that each `impl` fills in, `type Name;`, with
bounds of its own if the `impl`'s value must meet them. Other types name it
as a *projection*: `Self.Unit` in the trait or its `impl`, `S.Unit` of a
type parameter `S: Shape`, `Sq.Unit` of a concrete type through its `impl`
(Rust's `<Sq as Shape>::Unit`). A bound may fix it, `S: Shape<Unit =
i64>`.

```kl
use ops;

trait Shape {
    type Unit: Copy;
    fn area(self) -> Self.Unit;
}

struct Sq { s: i64 }

impl Shape for Sq {
    type Unit = i64;
    fn area(self) -> Self.Unit {
        self.s * self.s
    }
}

struct Tri { b: f64, h: f64 }

impl Shape for Tri {
    type Unit = f64;
    fn area(self) -> f64 {
        self.b * self.h / 2.0
    }
}

fn area_of<S: Shape>(s: S) -> S.Unit {
    s.area()
}

fn int_area<S: Shape<Unit = i64>>(s: S) -> i64 {
    s.area() + 1
}

fn square_plus<T: ops.Add + ops.Mul<Output = T> + Copy>(x: T) -> <T as ops.Add>.Output {
    x * x + x
}

fn main() {
    print(area_of(Sq { s: 3 }), " ", area_of(Tri { b: 3.0, h: 4.0 }), " ", int_area(Sq { s: 2 }), "\n");
    print(square_plus(3), " ", square_plus(1.5), "\n");
}
```
```text output
9 6 5
12 3.75
```

- A projection is written `X.Name`, and a chain through each type's own
  bounds works: `I.Item.Output` is the `Output` of what `I`'s `Item` is. The
  qualified form `<T as ops.Add>.Output` is for when two bounds of `T` have
  an `Output`, and klc asks you to say which ("`T.Output` could be `ops.Add`'s
  or `ops.Mul`'s: say which"). After `as`, a name followed by `<` takes type
  arguments, so write `(x as T.Item) < y`.
- Every `impl` gives every associated type its value, inside its braces
  (`type Unit = i64;`; in the header, `impl Shape<Unit = i64> for Sq`, is an
  error). A trait gives no default (`type Item = u8;` in a trait is an
  error), takes no parameters (no generic associated types), and the value
  is a type that can be stored: no view, no `()`.
- A projection may be written in a signature, a body, an `impl` or a `where`,
  not in a struct's or enum's field (write the type there).

## Associated constants

A trait may declare a constant, in Kl's spelling of a constant, `let`
(`const` is an error that says so). An `impl` gives its value, or the
trait's default stands:

```kl
trait Bounded {
    let MIN: Self;
    let MAX: Self;
    let BITS: u32 = 32;
}

impl Bounded for i64 {
    let MIN: i64 = i64.MIN;
    let MAX: i64 = i64.MAX;
    let BITS: u32 = 64;
}

struct Level { n: i64 }

impl Bounded for Level {
    let MIN: Level = Level { n: 0 };
    let MAX: Level = Level { n: Self.MIN.n + 9 };
}

impl Level {
    pub let TOP: i64 = 9;
}

fn biggest<T: Bounded>() -> T {
    T.MAX
}

fn bits<T: Bounded>() -> u32 {
    T.BITS
}

fn main() {
    print(biggest.<i64>(), " ", bits.<i64>(), " ", bits.<Level>(), " ", biggest.<Level>().n, "\n");
    print(<Level as Bounded>.MIN.n, " ", Level.MAX.n, " ", Level.TOP, " ", <i64 as Bounded>.BITS, "\n");
}
```
```text output
9223372036854775807 64 32 9
0 9 9 64
```

A constant is used as `T.MAX` on a type parameter, `Level.MAX` on a type
(a constant of two traits is `<Level as Bounded>.MAX`), and on a built-in
type's name the built-in items come first (`i64.MAX` is the number, whatever
`Bounded` says: `<i64 as Bounded>.MAX` is the trait's). The value is a
constant expression, as a top-level `let`'s: literals, other constants and
arithmetic on numbers, but no call, so `let TWO: Fixed = Fixed.ONE +
Fixed.ONE;` is refused (write its value). It is worked out when the
program is compiled, so one that divides by zero is an error, at the
`impl` or, when the value depends on the type (`10 / Self.N`), where it is
used for a type that makes it divide by zero. A constant is never an array
length (`[T.N]u8`): Kl has no const generics. Nor is a trait's constant
at a type of yours (`<Level as Bounded>.BITS`) an array length or a
top-level variable's value, as Rust's may be; an inherent constant
(`Level.TOP`) is.

An `impl Type { pub let NAME: T = ...; }` gives the type an *inherent*
constant (as `Level.TOP`), which may not share a name with one of the type's
functions or an enum's variants, and isn't allowed in a generic `impl`
(`impl<T> Stack<T> { let N: ... }`).

## `where`

`where` follows a signature or an `impl`'s header, in Rust's layout, and
can say what the angle brackets can't: a bound on a projection, or on a
type that only holds a parameter.

```kl
use ops;

trait Zero {
    let ZERO: Self;
}

impl Zero for u64 {
    let ZERO: u64 = 0;
}

trait Count {
    type Item;
    fn next(var self) -> Option<Self.Item>;
}

struct Down { n: u64 }

impl Count for Down {
    type Item = u64;
    fn next(var self) -> Option<u64> {
        if self.n == 0 {
            return None;
        }
        self.n -= 1;
        Some(self.n)
    }
}

fn sum_all<I>(it: I) -> I.Item
where
    I: Count,
    I.Item: Zero + ops.Add<Output = I.Item> + Copy,
{
    var i = it;
    var s = I.Item.ZERO;
    while let Some(x) = i.next() {
        s = s + x;
    }
    s
}

struct W { v: i32 }

impl ops.Mul<W> for i32 {
    type Output = i32;
    fn mul(self: Self, w: W) -> i32 {
        self * w.v
    }
}

fn twice_by<T>(k: i32, x: T) -> <i32 as ops.Mul<T>>.Output
where
    i32: ops.Mul<T>,
{
    k * x
}

fn main() {
    print(sum_all(Down { n: 5 }), " ", twice_by(3, W { v: 7 }), "\n");
}
```
```text output
10 21
```

A predicate that mentions none of the item's parameters (`where i32: Copy`)
is an error: it would be true or false for every use. There is no `where`
on a trait or a struct (a trait's requirements are its supertraits and its
associated types' bounds), and an `impl`'s method carries its trait's
`where` exactly. Supertraits may take arguments and bindings (`trait Num:
Copy + ops.Add<Output = Self>`).

## Where an `impl` of a generic trait can be

The orphan rule of the section below is extended to the trait's arguments:
an `impl` may also be in the module of a local struct or enum that is one of
the trait's *arguments*. So `impl ops.Mul<Money> for i64` is allowed in the
module that declares `Money` (the trait is `ops`'s, the `Self` a built-in
type), and `impl ops.Add<u8> for i64` is refused anywhere: no module of
yours owns any part of it ("`impl ops.Add<u8> for i64` must be in the module
of the trait, of the type, or of a type among the trait's arguments").
Overlap is decided by unifying the `impl` headers, so two `impl`s that
could apply to one type are an error where the later is written, and
`impl From<Sq> for Sq` conflicts with klc's `impl<T> From<T> for T`.

## The prelude's traits

Nine traits are always in scope (and the `Fn` traits of chapter 7, and
milestone I's `From`, `Into`, `TryFrom`, `TryInto` and `Iterator`),
defined in klc's `lib/prelude.kl` in
Kl's own syntax. They are Rust's, with the methods Kl can say:

| Trait | Methods | Which types have it |
|---|---|---|
| `Clone` | `clone` | chapter 10's table |
| `Copy` | none (it needs `Clone`) | types that own no memory and have no `Drop`; it can't be implemented |
| `PartialEq` | `eq`, `ne` | every type, by content (chapter 5) |
| `Eq` | none (it needs `PartialEq`) | `PartialEq` without an `f64` |
| `PartialOrd` | `partial_cmp`, `lt`, `le`, `gt`, `ge` | integers, `bool`, `f64`, strings, sequences of integers, and your types that say so |
| `Ord` | `cmp`, `max`, `min`, `clamp` | `PartialOrd` without an `f64` |
| `Debug` | `fmt` | every type: how it prints inside another value |
| `Display` | `fmt` | every type: how it prints at the top of `print` |
| `Drop` | `drop` | none until you write one |

`FnOnce`, `FnMut` and `Fn` (chapter 7) are what can be called: closures
have them by what their bodies do, function values all three, and a view
`*G` or `*const G` of a type that has `FnMut` or `Fn`. They are bounds
only, written `F: FnMut(i64) -> bool` (the arguments in parentheses, the
result after `->`); no `impl` of them can be written, and their methods
`call`, `call_mut` and `call_once` aren't called by name: `f(x)` calls.

A type has these automatically, as chapter 10's table says, and you may
replace or add to them with an `impl`. A program written before traits
existed meant exactly what it did: its own names (a struct called `Drop`,
a function called `drop`) hide the prelude's, as in Rust.

### `Display` and `Debug`: how a type prints

`print`, `format` and `append` show a value at the top with `Display`, and
every value inside another one (a field, an element, `Some(...)`, the
values of `assert_eq`) with `Debug`. A view or a box at the top of `print`
(or a chain of them) shows its target, so it prints with the target's own
`Display`, as Rust prints `&x`; inside another value it is `Debug` again.
A type's own `Display` is its `Debug`, which is the automatic Kl form of chapter 5. An `impl` changes one
or the other, and the method is handed a `*Formatter`, which is where the
output goes: a built-in type with two methods, `write` and `write_debug`,
that take any number of values of any type, as `print` does.

```kl
struct Celsius { deg: i64 }

impl Display for Celsius {
    fn fmt(self, f: *Formatter) {
        f.write(self.deg, " C");
    }
}

impl Debug for Celsius {
    fn fmt(self, f: *Formatter) {
        f.write("Celsius(");
        f.write_debug(self.deg);
        f.write(")");
    }
}

struct Reading { at: str, temp: Celsius }

fn main() {
    let t = Celsius { deg: 21 };
    print(t, "\n");
    print(Some(t), "\n");
    let r = Reading { at: "noon", temp: t };
    print(r, "\n");
    let s = format("it is ", t, " now");
    print(s, "\n");
}
```
```text output
21 C
Some(Celsius(21))
Reading { at: "noon", temp: Celsius(21) }
it is 21 C now
```

- `f.write(a, b, ...)` writes each value as `print` shows it at the top (a
  `str` unquoted); `f.write_debug(...)` as inside another (a `str`
  quoted), Rust's `{:?}`.
- To print a field a type already prints, write it: `f.write(self.inner)`.
  (Rust's `self.inner.fmt(f)` is ambiguous here, since every type is both
  `Debug` and `Display`.)
- `fmt` returns nothing: printing can't fail. There are no widths or
  flags; `fmt.hex` and the like (chapter 13) give a String to write.
- A `Formatter` is not a value. It can't be made, stored, compared or
  printed, only used behind the `*Formatter` that `fmt` is given: with
  `f.write` and `f.write_debug`, in a local copy of the view (`let g =
  f;`), and passed on to a `*Formatter` parameter (a helper, or another
  value's `fmt`: `Display.fmt(&self.x, f)`). Refused, each with an error
  that says so: `*f`, `take(f)`, `swap`, `Some(f)` or a tuple holding
  it, `==`, `<`, `clone` and `append` on it, and a `Formatter` as or in a
  type argument. A `*Formatter` is never held in another value: a type
  holding one (`Option<*Formatter>`, a tuple, a raw pointer or a raw
  slice of them) is refused where it is written. A function, or a
  function type, may take one and return the one it was given (`fn
  pass(f: *Formatter) -> *Formatter { f }`).
- A generic type's `Debug` and `Display` may bound its parameters only by
  `Debug` and `Display` (`impl<T: Display> Display for Stack<T>`), so that
  every value still prints. Printing allocates nothing unless your `fmt`
  does, and a `fmt` that prints `self` with its own trait recurses without
  end (klc warns where it sees that, also for `f.write(self)` and
  `f.write(*self)`). Only a panic inside your own `fmt` starts a new
  line; a checked build's nested panic in klc's own printing (a `use after
  free` found while a panic prints its values) continues the line.

A program that has its own `Formatter` type can't write `*Formatter` in
such an `impl` in that file, and klc says so.

### `PartialEq` and `Eq`: your own equality

`==` on a struct or enum compares by content automatically (chapter 5). An
`impl PartialEq for T` replaces that for `T`: `a == b` calls its `eq`,
`a != b` its `ne` (by default `!eq`), and so do `assert_eq`, generic code
with `T: PartialEq`, and the automatic `==` of anything holding a `T`:

```kl
struct Money { cents: i64, note: String }

/// Equal when the amounts are, whatever the notes say.
impl PartialEq for Money {
    fn eq(self, other: *const Money) -> bool {
        self.cents == other.cents
    }
}

impl Eq for Money {}

struct Purse { owner: str, cash: Money }

fn same<T: Eq>(a: *const T, b: *const T) -> bool {
    *a == *b
}

fn main() {
    let a = Money { cents: 150, note: format("lunch") };
    let b = Money { cents: 150, note: format("rent") };
    print(a == b, " ", a != b, " ", same(&a, &b), "\n");
    let p = Purse { owner: "ann", cash: Money { cents: 5, note: format("x") } };
    let q = Purse { owner: "ann", cash: Money { cents: 5, note: format("y") } };
    print(p == q, "\n");
}
```
```text output
true false true
true
```

This is the way to compare a tree of boxes by content (a `box`'s `==`
compares addresses). `Eq` after your own `PartialEq` is your promise that
it is an equivalence (`impl Eq for Money {}`); without your own
`PartialEq`, `Eq` is automatic and an `impl` of it is an error. A `match`
never calls `eq`: a pattern tests the variant, so `match x { Level.Low =>
... }` and `x == Level.Low` can differ for a type whose `eq` isn't the
variants'.

An `impl Clone` makes `clone(x)` call yours; `x.clone()` and
`Clone.clone(&x)` agree with it. A type that is `Copy` is cloned by
copying, so a non-generic one can't have its own. A generic type's `impl`
(`impl<T: Clone> Clone for Wrap<T>`) is not run for an instance that is
`Copy` (`Wrap<i64>`): that is copied, in every form of the call.

A type with a `Drop`, or holding one (a field, an element, a variant's
value, a box's target), is `Clone` only by an `impl Clone` of its own, as
in Rust, since a copy of its bytes would run its `drop` twice. `clone`,
`x.clone()`, `T: Clone`, `#[derive(Clone)]` and an array, `Option` or box
of such a type are refused otherwise, with the fix: `` `clone` can't copy a
`CBuf`: it has a `Drop` `` and "implement `Clone` for `CBuf`".

### `PartialOrd` and `Ord`: ordering your types

`<` and the other orderings work on integers, `bool` (`false < true`),
strings and sequences of integers. Structs and enums have no order until
they ask for one, with `derive`, Rust's attribute:

```kl
use cmp;

#[derive(PartialOrd, Ord)]
struct Version { major: u32, minor: u32, patch: u32 }

impl Display for Version {
    fn fmt(self, f: *Formatter) {
        f.write(self.major, ".", self.minor, ".", self.patch);
    }
}

#[derive(PartialOrd, Ord)]
enum Level: u8 { Low, Mid, High }

#[derive(PartialOrd)]
struct Reading { at: Version, temp: f64 }

fn main() {
    let a = Version { major: 1, minor: 2, patch: 3 };
    let b = Version { major: 1, minor: 10, patch: 0 };
    print(a, " < ", b, ": ", a < b, "\n");
    print(cmp.max(a, b), " ", a.cmp(&b), " ", b.cmp(&b), "\n");
    let mid = Level.Mid;
    print(Level.Low < Level.High, " ", Level.High.cmp(&mid), "\n");
    let x = Reading { at: a, temp: 0.5 };
    let y = Reading { at: a, temp: 1.5 };
    print(x < y, " ", x.partial_cmp(&y), "\n");
}
```
```text output
1.2.3 < 1.10.0: true
1.10.0 Less Equal
true Greater
true Some(Less)
```

`#[derive(PartialOrd)]` orders a struct by its fields in order, the first
that differs deciding, and an enum by its variants' order and then by what
they hold. As in Rust, a derived `cmp` calls each field's `cmp` (the
field type's own `Ord`, else klc's total order), and `partial_cmp`, `<` and
`lt` use the fields' `partial_cmp`; `cmp` never gives an invalid `Ordering`.
`#[derive(Ord)]` also needs `PartialOrd` (derive both: `Ord`
alone is an error with that fix) and a total order, so a struct with an
`f64` field derives `PartialOrd` only, as `Reading` does: `x.partial_cmp(&y)`
is an `Option<cmp.Ordering>`, `None` when a NaN is in the way.
The fields must be ordered themselves; klc says which one isn't.
A derived type's `<`, `<=`, `>` and `>=`, `partial_cmp`, `cmp`, `max`,
`min` and `clamp` all work (the last three on `Ord` types).

You may instead write `impl PartialOrd for T` (its `partial_cmp`; the
comparison methods `lt`, `le`, `gt`, `ge` are provided) and `impl Ord for T`
(`cmp`); `<` then calls yours, and so does a derived type holding a `T`.
Deriving and writing the same trait is an error, and so is `#[derive(Display)]`,
`#[derive(Drop)]` or a trait of your own: Kl has no macros, and Rust
can't derive those either. `#[derive(Copy, Clone, PartialEq, Eq, Debug)]`
are accepted as checked assertions: they generate nothing, and are an error
if the type doesn't have the trait already (`#[derive(Copy)]` on a struct
holding a String).

## `cmp`: `Ordering`, `max` and `min`

`a.cmp(&b)` gives a `cmp.Ordering`, `Less`, `Equal` or `Greater`; `cmp`
is a library (Rust's `std::cmp`), brought in with `use cmp;`. It has the
`Ordering` enum with `reverse`, `then` (to compare by a second key),
`is_eq`, `is_lt` and the like, and the functions `cmp.max(a, b)` and
`cmp.min(a, b)` of two values of any `Ord` type. They *drop* the one they
don't give back (next section), which matters for a `String`, and does
nothing for integers. (A program that has its own file `cmp.kl` gets that file for
`use cmp;`, with no ambiguity: klc's library gives way, and `a.cmp(&b)`
still works.)

## `Drop`: cleanup of your own

An owner is dropped where its scope ends (chapter 6): its memory is given
back, with everything it owns, depth first, in declaration order (a
struct's fields, a tuple's or an array's elements, the live variant of an
enum, each `String` and `[dyn]` array and the target of each `box`).
Nothing is followed through a view or a raw pointer, which own nothing.
`drop(x)` does the same drop earlier, by hand: it takes any value by move.
`free` is shallow, and stays so (chapter 6).

`drop(x)` is sound for every type, and a generic body may call it on a
`T` (the helper that drops a `T` is made for each instance, and for an
instance that owns nothing, an `i64`, there is nothing to do). A generic
body needn't, since a `T` it hasn't moved is dropped at its scope's end
(chapter 10). Dropping a value that owns nothing in code that knows its
type is a warning ("does nothing"); dropping a view or a raw pointer is
an error. `defer drop(x);` works as `defer free(x);` does.

What a drop does beyond freeing is up to the type. For one that holds what
the language can't see, a handle, a count, memory behind a raw pointer,
C's memory, `impl Drop for T`, with `fn drop(var self)`, is that type's
cleanup. It runs first, whenever a value of `T` is dropped: at the end of
its scope, on every way out of it, where it is assigned over, or by
`drop(x)`; then the parts are freed:

```kl
/// A handle that closes itself. `fd` 0 is a live handle, so `open` says so.
struct Conn { fd: u8, open: bool }

impl Drop for Conn {
    fn drop(var self) {
        print("closing ", self.fd, "\n");
    }
}

fn main() {
    var conns: [dyn]Conn = [];
    append(&conns, Conn { fd: 0, open: true }, Conn { fd: 7, open: true });
    let _first = take(&conns[0]);
    print("first taken\n");
}
```
```text output
first taken
closing 0
closing 7
```

At the end of `main`, `_first` is dropped, then `conns`, whose first
element `take` emptied (nothing runs for it) and whose second is `7`. The
order is that of chapter 6: locals in reverse order of declaration, and the
fields of a struct in declaration order, each after the outer type's own
`drop`.

Four rules to know:

- **A `Drop` never runs on the zero value** (a value whose bytes are all
  zero). `take` leaves one, `alloc` gives one and `[]` and `null` are zero,
  so a container emptied with `take` and then dropped doesn't run the
  cleanup on what is already given up. The price is a value that is *live*
  and all zero: its cleanup is skipped, a lock not released, a counter not
  restored. A type whose live values can be all zero gives itself a field
  that is true while it is live, so that a live value is never all zero:
  `Conn`'s `open`, as `os.File` has. klc warns at a literal that can make
  one, and says how to fix it (below). It doesn't warn at `alloc(T)`, whose
  value is all zero until a field is given one: set the field that marks
  it live before the box can be dropped.
- **A type with a `Drop` is move-only**, as a type that owns memory is:
  `let b = a;` moves, and using `a` is an error. A struct holding one by
  value is move-only too. It isn't `Clone` unless you implement it (above).
  So a handle can't be copied and dropped twice. A part can't be moved out
  of it either (chapter 6): use `take` or `swap`.
- **You can't call `drop` as a method**: `x.drop()` and `Drop.drop(&x)`
  are errors that say to write `drop(x)`, since the cleanup without the
  freeing would leave `x` usable, and the next `drop` would run it twice.
  `drop` isn't a function value either.
- **An `impl Drop` is for every instance and takes no bounds.** `impl<T:
  Copy> Drop for G<T>` is an error (`` `impl Drop for G<T>` can't bound
  `T`: a `Drop` is for every `G<T>` ``), as is one for a single instance
  (`impl Drop for G<i64>`): its `drop` could otherwise run on a `T` that
  lacks what it assumes. Cleanup that needs a bound goes in a method of
  an `impl` with the bound, called before `drop`. A field's `Drop` runs
  after the outer type's `drop`, when both have one.

### The all-zero warning

The first rule is what a program must be careful of. This `Indent` saves the
depth it found and puts it back when it is dropped; at depth 0 its `prev`
is 0, so the value is all zero while live, and its `drop` doesn't run:

```kl flags="--leak-check"
var DEPTH: i64 = 0;

struct Indent { prev: i64 }

impl Drop for Indent {
    fn drop(var self) {
        DEPTH = self.prev;
        print("back to ", DEPTH, "\n");
    }
}

fn nest() {
    let _a = Indent { prev: DEPTH };
    DEPTH += 2;
    print("inside ", DEPTH, "\n");
}

fn main() {
    nest();
    nest();
}
```
```text output
inside 2
inside 4
back to 2
```
```text warning
warning: this `Indent` can be all zero while it is live, and a `drop` never runs on an all-zero value
note: `Indent` has a `Drop`, which then wouldn't run
help: give `Indent` a field that is non-zero in every value you make
```

The first `nest` leaves `DEPTH` at 2, which is not restored. klc warns at the
literal. The fixes are a field that is non-zero in every value you make
(`live: bool`, `true` in each literal; for an enum, a first variant that is
never live), or, if an all-zero value *is* meant as "not live", `#[allow(all_zero_drop)]`
on the struct or enum, which silences the warning for the type. A checked
build (chapter 6) also reports the skipped drop when it happens: ``klc
checked: a live `Indent` is all zero (dropping `_a`) at f.kl:16:1, so its
`drop` doesn't run``. Neither looks at a value `alloc` made (above).

`drop` is an ordinary name that a program may define itself (`pub fn
drop(c: box Cell)`): a local, a parameter, the file's own items and
`use m.{drop}` come first, and the prelude's `drop` only when none is
found. A list (a type with one `box` of its own type) is dropped in a loop,
however long. A tree is dropped by recursion, one frame for each level, so a
very deep one (an unbalanced tree, nearly a chain) can overflow a small
stack (chapter 18).

## Trait objects: `dyn`

Most calls of a trait's method are settled when the program is compiled,
to one function: a generic function with a bound is compiled once per type
(chapter 10). When one place holds values of *several* types that the
program doesn't know in advance (a table of handlers, a list of devices),
a **trait object** keeps each value behind one type and calls its methods
through a table at run time:

| Written | What it is | Rust |
|---|---|---|
| `box dyn Shape` | an owner of a value of some type that implements `Shape` | `Box<dyn Shape>` |
| `*dyn Shape` | a writable view of one | `&mut dyn Shape` |
| `*const dyn Shape` | a read-only view of one | `&dyn Shape` |

`dyn Shape` alone has no size, so it is written only directly behind `box`,
`*` or `*const`. A `box dyn` is an ordinary owner: it moves, is dropped
where its scope ends (through its table: the concrete type's drop, then the
block freed), and may be a field, an element of a `[dyn]` or an array, a
global or a result. A `*dyn` is a view: it lives only in parameters, locals
and temporaries, as every view. A `box dyn Shape` holds no view, which Rust
spells `Box<dyn Shape + 'static>`: `box dyn Shape + 'static` may be written
and means the same, in a signature, a field, a global or an element. In a
function's body the bound is inferred, and a signature may write `+ 'a`, so
a `box dyn` may also hold views ("A `box dyn` that holds views", below). A
lifetime in a trait's methods isn't there yet (appendix A, "Not yet").

```kl
trait Shape {
    fn area(self) -> i64;
    fn grow(var self);
}

struct Square { side: i64 }
struct Rect { w: i64, h: i64 }

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
    fn grow(var self) { self.side += 1; }
}

impl Shape for Rect {
    fn area(self) -> i64 { self.w * self.h }
    fn grow(var self) { self.w += 1; }
}

/// One function for every type behind the trait object.
fn total(xs: *const [dyn]box dyn Shape) -> i64 {
    var sum = 0;
    for i in 0..xs.len {
        sum += xs[i].area();
    }
    sum
}

fn main() {
    var shapes: [dyn]box dyn Shape = [];
    append(&shapes, box Square { side: 2 }, box Rect { w: 2, h: 3 });
    shapes[1].grow();
    print(total(&shapes), "\n");
    var s = Square { side: 1 };
    let v: *dyn Shape = &s;
    v.grow();
    print(v.area(), "\n");
}
```
```text output
13
4
```

`box e` puts a value on the heap (`box Square { side: 2 }` is a `box
Square`, chapter 6), and where a `box dyn Shape` is expected a `box Square`
becomes one: the pointer to the `Square` and the pointer to `Square`'s
table of `Shape` methods (its *vtable*). The conversion happens where a
trait object is expected (a `let` with its type written, an assignment, an
argument, a return, a field, an element, an `if`'s or `match`'s branches,
`Some(..)`, `append`) or by `as` (`box Square { side: 2 } as box dyn
Shape`, for where nothing is expected). A `*S` becomes a `*dyn Tr`, a box
lends a `*dyn Tr` (`total(b)` with `b: box dyn Shape` or `box Square`).
`box` is never implicit: a `Square` where a `box dyn Shape` is expected is
a mismatch, with the fix inserting `box `.

**What a trait object can call.** A method with a receiver (`self`, `var
self`, `self: Self`), no type parameters or `where` of its own, and no
other `Self` in its signature has a slot in the table. The others stay in
the trait (`Iterator`'s `map`, a constructor `fn new() -> Self`) and are
refused only when called through a trait object, saying why. A `self:
Self` method takes the value through a `box dyn` (the box is consumed, its
block freed: Rust's `self: Box<Self>`), which makes state machines easy:

```kl
trait State {
    fn name(self) -> str;
    fn step(self: Self, input: i64) -> box dyn State;
}

struct Idle {}
struct Running { total: i64 }

impl State for Idle {
    fn name(self) -> str { "idle" }
    fn step(self: Self, input: i64) -> box dyn State {
        if input > 0 { box Running { total: input } } else { box self }
    }
}

impl State for Running {
    fn name(self) -> str { "running" }
    fn step(self: Self, input: i64) -> box dyn State {
        if input == 0 { box Idle {} } else { box Running { total: self.total + input } }
    }
}

fn main() {
    var state: box dyn State = box Idle {};
    for input in [0, 3, 4, 0] {
        state = state.step(input);
        print(state.name(), " ");
    }
    print("\n");
}
```
```text output
idle running running idle 
```

**Which traits can be `dyn`.** Not one with an associated constant
(`let MAX: i64;`: no value to find the type by), one whose supertraits'
arguments name `Self` (`trait Num: ops.Add<Output = Self>`), the prelude's
`Clone`, `Copy`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Drop` and the
conversions (or a trait having one as a supertrait), and a generic trait
whose parameter's default is `Self` unless the argument is written. Every
associated type is bound in the dyn type: `dyn Iterator<Item = i64>`.
Supertraits' methods are callable through the trait object (`dyn Grow`
with `trait Grow: Shape` calls `area`), but a `box dyn Grow` doesn't
convert to a `box dyn Shape` (no upcasting yet). A trait object's methods
are found without the file seeing its trait.

**What a trait object isn't.** A `box dyn Shape` isn't a `Shape` (no
`impl` is for `dyn Shape`), so it goes to a function taking `*const dyn
Shape`, not to a `T: Shape`; `dyn Shape` is never a type argument. Its `==`
compares addresses, `print` uses its trait's `Display` (`Debug` inside
another value) through the table when the trait has it as a supertrait,
else prints `<dyn Shape>`; `clone`, `*b` and `free` are refused (`drop(b)`
frees what it owns). The prelude's `Iterator` and the `Fn` traits are the
exceptions: a `box dyn Iterator<Item = T>` is an iterator (chapter 12) and
a `box dyn Fn(..)` is called as a closure (chapter 7).

**Enum or `dyn`?** When the set of types is closed and known, an enum with
a variant for each, and a method that `match`es once, is checked for
exhaustiveness and needs no heap; use a trait object when the set is open
(the program's or a library's user adds types) or the values are closures.

```kl
trait Shape {
    fn area(self) -> i64;
}

struct Square { side: i64 }
struct Rect { w: i64, h: i64 }

impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
}

impl Shape for Rect {
    fn area(self) -> i64 { self.w * self.h }
}

enum Any { Sq(Square), Re(Rect) }

impl Shape for Any {
    fn area(self) -> i64 {
        match *self {
            Any.Sq(s) => s.area(),
            Any.Re(r) => r.area(),
        }
    }
}

fn total<T: Shape>(xs: []const T) -> i64 {
    var sum = 0;
    for i in 0..xs.len {
        sum += xs[i].area();
    }
    sum
}

fn main() {
    let shapes = [Any.Sq(Square { side: 2 }), Any.Re(Rect { w: 2, h: 3 }), Any.Sq(Square { side: 1 })];
    print(total(shapes[..]), "\n");
}
```
```text output
11
```

### A `box dyn` that holds views

A view struct (or a closure that views a variable) may go behind a `box
dyn` where the bound isn't `'static`: a `let` or `var` in a body (its bound
is inferred, as Rust's is in expressions; `+ '_` says the same), a cast in
a body, or a function's parameter or result written `+ 'a`. Such a box
holds views its type doesn't show, so klc keeps it in its function: it may
be moved to another local, called through, lent as a `*dyn` or `*const
dyn`, dropped (which is a use: its value's `Drop` may read what it views),
and passed or returned only where a signature writes `+ 'a`. While it
lives, what it views can't change or go away.

```kl
struct Rest<'a> { s: str, n: i64 }
trait Show { fn show(self) -> i64; }
impl Show for Rest { fn show(self) -> i64 { self.s.len + self.n } }

fn shower<'a>(r: Rest<'a>) -> box dyn Show + 'a { box r }

fn see(s: *const dyn Show) -> i64 { s.show() }

fn main() {
    let t = format("hello");
    let b = shower(Rest { s: t[..], n: 1 });
    var total = 0;
    {
        var f: box dyn FnMut(i64) = box |x| total += x;
        f(see(b));
    }
    print(total, "\n");
}
```
```text output
6
```

Anything else such a box does is refused while it may hold a view: going
into a global, a field, an `Option`, a `[dyn]`, a closure, a generic
function, or a parameter whose `box dyn` isn't written `+ 'a`, and any
view of the box itself (`&b`). A box that holds no view (made from a
static value) goes anywhere, as before. Kl differs from Rust in one
place: `+ '_` in a signature is `'static`, as it always was in Kl; write
a named lifetime (`fn run<'a>(b: box dyn Show + 'a)`).

```kl fail
struct Rest<'a> { s: str, n: i64 }
trait Show { fn show(self) -> i64; }
impl Show for Rest { fn show(self) -> i64 { self.s.len + self.n } }

var KEPT: [dyn]box dyn Show = [];

fn keep(b: box dyn Show) { KEPT.push(b); }

fn main() {
    let t = format("abc");
    let b: box dyn Show = box Rest { s: t[..], n: 1 };
    keep(b);
}
```
```text error
error: `b` may hold views, and it is given to `keep`'s parameter `b`, which is `box dyn Show` (`'static`): a parameter takes a value holding views only where its type is written `+ 'a`: it holds a view of `t[..]`
```

## Where an `impl` can be, and what a program must still watch

**Modules.** An `impl Trait for Type` must be in the module that declares
the trait or the one that declares the type (a built-in type has no
module, so for it, the trait's). Modules written apart can then be
combined without two of them giving one type one trait. For a generic trait, a local struct or
enum among its arguments counts too (above). A trait's methods
are found only in files that see the trait: the file's own, and those of
the modules it `use`s. Chapter 13 shows it.

**Global owners.** An `impl` is code that may run wherever the program
prints, compares or clones a value of its type: `print(p)` runs `p`'s
`Display`, `a == b` its `eq`, `clone(c)` its `Clone`. Such a call can free
or grow what a top-level `var` owns, so, as for any function (chapter 6),
no view of such a variable may be in use across it. The rule applies to
the types that have a user `impl`; the same code on a type without one is
accepted.

**Handlers.** A handler can't use the heap (chapter 19), and that follows
the code a call may run: `print` of a type whose `Display` allocates is
refused in an `every` handler, as is a trait method called through a
`T: Shape` when the program has an `impl Shape` that frees, and `drop` of
a `T` when the instance owns memory. An `impl` elsewhere in the program
can thus make code that was fine before stop compiling. The error is
where the heap is used, at the `format` or `free` inside the `impl`, with
a note at the handler that reaches it (chapter 19); a generic `drop` is
the exception, reported at the handler, with a note at the `drop`. `drop`
counts as heap use only when the type owns memory: a type with only a
`Drop` may be dropped in a handler, automatically, by hand or in generic code,
and its `drop` body is checked as code the handler calls.

## Not there

- **No `dyn Trait`, `impl Trait` in a type, `unsafe trait`, `?Sized`, or
  blanket `impl`s.** Each has an error that says what to write instead.
  Also not there: associated types with defaults or parameters, and
  bounds on a trait's parameters; an associated constant used as an array
  length; inherent constants in a generic `impl`; `where` on a trait or
  struct.
- **No unwinding**: a panic exits without dropping what is alive, so no
  `drop` runs then (nor at `os.exit`). `--leak-check` reports it.
- A trait method can't be `extern` or `export` (chapter 16); an `impl` for
  a view, `()` or a function type isn't allowed.
- An `impl` of a prelude trait for a built-in type isn't yours to write:
  the built-in ones are klc's. `impl Display for i64` is an error.
- When two traits give one type an associated function of one name,
  `T.f()` is ambiguous; klc says so and suggests the qualified form,
  `<T as Trait>.f()`, or `Trait.f()` where the expected type says which
  `Self` is meant (`let x: Square = Zero.zero();`).

The reference (chapter 21) has the grammar. `klc doc` has a section for
each trait in your program, listing the `impl`s of every module, and
the entry of each struct, union and enum lists its trait implementations
(its derives and `impl`s, from any module) and, under "Automatic", the
prelude's traits it has without one (equality, `Clone`, `Debug`,
`Display`, and `Copy` where structural, as klc decides them; a generic
type's for type arguments that have them; none for a type klc refuses);
the built-ins page shows each
prelude trait's declaration and which methods an `impl` must write and
which are provided. Write `#[derive(...)]` on the line before its item:
`klc fmt` moves it there.
