# 12. Operators, conversions and iterators

Chapter 11's traits had no parameters. Generic traits do, and klc's own
libraries use them for what Rust's `std::ops`, `From` and `Iterator` do:
`a + b`, `-a`, `a += b` and `a[i]` on types of yours, conversions between
types, and `for` over a type of yours with adapters such as `enumerate()`
and consumers such as `sum()`. This chapter is those, and `Fixed`, a
fixed-point number built from them.

An operator on klc's own types is what it always was: `a + b` on two
`i64`s is the machine's addition, however generic code reaches it. The
traits are consulted only where the operands are of a type of yours.

## Operators on your own types

`use ops;` names the operator traits (Rust's `std::ops`): `Add`, `Sub`,
`Mul`, `Div`, `Rem`, `BitAnd`, `BitOr`, `BitXor`, `Shl` and `Shr` for `a + b`
and its kin, `Neg` and `Not` for `-a` and `!a`, an `...Assign` for each of
the ten (`AddAssign` is `a += b`), and `Index` and `IndexMut` for `a[i]`.
The operators work without `use ops;`; the `use` is for writing the
trait's name (`impl ops.Add for V2`, a bound `T: ops.Add`) or calling its
method by name (`a.add(b)`).

An `impl` has the trait's arguments after its name, and an associated
type, `Output`, the type of the result:

```kl
use ops;

#[derive(Debug)]
struct V2<T> { x: T, y: T }

impl<T: ops.Add<Output = T>> ops.Add for V2<T> {
    type Output = V2<T>;
    fn add(self: Self, o: V2<T>) -> V2<T> {
        V2 { x: self.x + o.x, y: self.y + o.y }
    }
}

impl<T: ops.Mul<Output = T> + Copy> ops.Mul<T> for V2<T> {
    type Output = V2<T>;
    fn mul(self: Self, k: T) -> V2<T> {
        V2 { x: self.x * k, y: self.y * k }
    }
}

impl<T: ops.Neg<Output = T>> ops.Neg for V2<T> {
    type Output = V2<T>;
    fn neg(self: Self) -> V2<T> {
        V2 { x: -self.x, y: -self.y }
    }
}

impl<T: ops.Add<Output = T> + Copy> ops.AddAssign for V2<T> {
    fn add_assign(var self, o: V2<T>) {
        self.x = self.x + o.x;
        self.y = self.y + o.y;
    }
}

fn main() {
    var v = V2 { x: 1, y: 2 } + V2 { x: 10, y: 20 };
    v += V2 { x: 100, y: 100 } * 2;
    print(v, " ", -v, "\n");
    let f = V2 { x: 0.5, y: 1.5 } * 2.0;
    print(f, "\n");
}
```
```text output
V2 { x: 211, y: 222 } V2 { x: -211, y: -222 }
V2 { x: 1.0, y: 3.0 }
```

`ops.Add` is `Add<Rhs = Self>`: with no argument the right operand has the
type of the left, so `impl ops.Add for V2<T>` is `Add<V2<T>>`, and `impl
ops.Mul<T> for V2<T>` is a second `impl` of another trait instance for the
same type, told apart by its argument. `v * 2` is the one with `Rhs = i64`;
the literal `2` takes the type that `Rhs` gives it. One type can have as many
`impl`s of an operator as it has right operands, and `a + b + c` is `(a + b)
+ c`, each step choosing its own.

The receiver of `add` is `self: Self`, Rust's `self` by value: an operator
takes its operands, as `a + b` consumes `a` and `b` (below). The assignment
operators take a `var self`, `a += b` being `a.add_assign(b)`. The traits
are these (every `Rhs` defaults to `Self`):

| Operator | Trait, method | Built in for |
|---|---|---|
| `+ - * / %` | `Add`, `Sub`, `Mul`, `Div`, `Rem` (`add`, `sub`, ...) | the integer types and `f64` |
| `& \| ^` | `BitAnd`, `BitOr`, `BitXor` | the integer types and `bool` |
| `<< >>` | `Shl`, `Shr` (the right operand any integer type) | the integer types |
| `-a` | `Neg` (`neg`) | the signed integer types and `f64` |
| `!a` | `Not` (`not`) | the integer types and `bool` |
| `+= -= *= /= %=`, `&= \|= ^= <<= >>=` | `AddAssign` ... `ShrAssign` (`add_assign`, ...), no `Output` | as the operator |
| `a[i]` | `Index<Idx>`, `IndexMut<Idx>` (`index`, `index_mut`) | nothing |

"Built in" means klc's own operation: a bound `T: ops.Add<Output = T>` is
met by `i64` and `f64`, and `a + b` in a generic function at those types
is the same instruction as in hand-written code. `==` and `<` are not in
the table: they stay `PartialEq` and `PartialOrd` (chapter 11), which
compare a type only with itself.

### The other operand's type, and the left one

A type of yours may be the *right* operand of a built-in type's operator,
when the `impl` is in the module of that type (chapter 13's rule, which
for a generic trait also admits the module of a type among the trait's
arguments): `3 * m` for an `i64` and a `Money` is an `impl ops.Mul<Money>
for i64`. The result needn't be the operand's type: `Output` is whatever
the `impl` says.

```kl
use ops;

struct Money { cents: i64 }

impl ops.Mul<Money> for i64 {
    type Output = Money;
    fn mul(self: Self, m: Money) -> Money {
        Money { cents: self * m.cents }
    }
}

impl ops.Sub for Money {
    type Output = i64;
    fn sub(self: Self, o: Money) -> i64 {
        self.cents - o.cents
    }
}

fn main() {
    let a = 3 * Money { cents: 250 };
    print(a.cents, " ", a - Money { cents: 50 }, "\n");
}
```
```text output
750 700
```

Number expressions are typed as they always were: if the left operand is a
number, the right one is checked first as a number of that type, so `k * 2`
for an `i32` named `k` is an `i32` product whatever `impl`s exist.

### Operators consume their operands

In Rust, `a + b` on two `String`s moves both. Kl's operators do the same for
a type that owns memory: `add` receives `a` and `b` by value, and after `a +
b` neither is usable (chapter 6). An operator never takes a view: Kl has no
`impl Add<&V2> for &V2`. Nor a value holding one: `a + b` is the call
`a.add(b)` and is checked as that call is, so its `Self` and `Rhs` are type
arguments, and a tuple, `Option` or `Result` holding a view (`(|| n, 1)`,
`Some(&x)`) is no type argument (chapter 10); the same for `a += b`, `a[i]`
and `?`'s `From`. To keep an operand, `clone` it, and that costs what a
`clone` costs:

```kl
use ops;

struct Text { s: String }

impl ops.Add for Text {
    type Output = Text;
    fn add(self: Self, o: Text) -> Text {
        var s = self.s;
        append(&s, o.s);
        Text { s: s }
    }
}

impl Clone for Text {
    fn clone(self) -> Text {
        Text { s: clone(self.s) }
    }
}

fn main() {
    let x = Text { s: format("ab") };
    let y = Text { s: format("cd") };
    let z = clone(x) + clone(y);
    print(z.s, " ", x.s, "+", y.s, "\n");
}
```
```text output
abcd ab+cd
```

For a `Copy` type, which is every type of plain numbers, there is nothing to
write. For a big owning type the answer is a method taking views
(`a.concat(b)`), not an operator.

### `+=` is its own trait

Rust's rule, and not C++'s: `a += b` calls `AddAssign`, and a type with `Add`
and without `AddAssign` has no `+=`. klc doesn't rewrite it as `a = a + b`
(that would need `a` to be consumed and written back, which not every type
can do):

```kl fail
use ops;

struct M { v: i64 }

impl ops.Add for M {
    type Output = M;
    fn add(self: Self, o: M) -> M {
        M { v: self.v + o.v }
    }
}

fn main() {
    var m = M { v: 1 };
    m += M { v: 2 };
}
```
```text error
`+=` needs `M: ops.AddAssign`
implement it: `impl ops.AddAssign for M`
```

For a `Copy` type with `Output = Self`, write `*self = *self + rhs;` in
`add_assign`. A `+=` on a number that is in a user type (`g[i] += 1`, where
the grid's `Output` is a `u8`) is the number's own `+=`.

## Generic code over operators

A bound with a binding, `ops.Add<Output = T>`, says the sum is a `T` again, and
generic code can then add. `where` (chapter 10) keeps a long list of bounds
readable:

```kl
use ops;

fn dot<T>(a: []const T, b: []const T, zero: T) -> T
where
    T: ops.Add<Output = T> + ops.Mul<Output = T> + Copy,
{
    var s = zero;
    for i in 0..a.len {
        s = s + a[i] * b[i];
    }
    s
}

fn main() {
    let xs = [1, 2, 3];
    let ys = [4, 5, 6];
    let fs = [0.5, 1.5];
    let gs = [3.0, 2.0];
    print(dot(xs[..], ys[..], 0), " ", dot(fs[..], gs[..], 0.0), "\n");
}
```
```text output
32 4.5
```

The same `dot` serves a `V2`, a `Fixed` (below) or any type with those
traits; `dot<i64>` is the code a hand-written `i64` version would be.

## Indexing

`a[i]` on a type of yours is `Index`'s `index`, which returns a read-only
view of the element (`*const Output`); where the program writes through the
place, `a[i] = v`, `a[i].x += 1`, `a[i].bump()` with a `var self` method,
or `&a[i]` where a `*T` is wanted, klc uses `IndexMut`'s `index_mut`, which
returns a writable one:

```kl
use ops;

struct Cell { x: i64, y: i64 }

struct Grid { w: i64, cells: [6]Cell }

impl ops.Index<(i64, i64)> for Grid {
    type Output = Cell;
    fn index(self, at: (i64, i64)) -> *const Cell {
        &self.cells[at.1 * self.w + at.0]
    }
}

impl ops.IndexMut<(i64, i64)> for Grid {
    fn index_mut(var self, at: (i64, i64)) -> *Cell {
        &self.cells[at.1 * self.w + at.0]
    }
}

fn main() {
    var g = Grid { w: 3, cells: [Cell { x: 0, y: 0 }; 6] };
    g[(1, 1)] = Cell { x: 1, y: 2 };
    g[(1, 1)].y += 10;
    let c = g[(1, 1)];
    print(c.x, " ", c.y, " ", g[(2, 0)].x, "\n");
}
```
```text output
1 12 0
```

Reading copies the element (it must be `Copy`: an owner is moved out with
`take(&g[i])`, which writes, so needs `IndexMut`). A type with `Index`
and no `IndexMut` can't be written through `[]` ("a `Grid` can't be written
through `[]`: it implements `ops.Index`, not `ops.IndexMut`"). Nested
indexes are written the same way, `m[i][j] = v` calling `index_mut` at each
level (as Rust does), so each type on the way needs `IndexMut`. The key is a
type that can be stored, so no `str` (a map keyed by `String`, taking it by
value, is fine). Slicing, `g[a..b]` on your type, isn't there.

In `g[i] += v` with your own `IndexMut` and an element type with
`AddAssign`, `v` may not read `g`: the writable view `index_mut` gives is in
use from its call, as Rust refuses `v[0] += v[1]` on a `Vec` of such a type.
Read it first (`let x = g[j]; g[i] += x;`).

A bare `let p = &g[i];` is a read-only view, as it is with `Index` alone,
and keeps `g` from being written while `p` is alive (chapter 6's rule for any
view). Writable views are asked for where they are written: `&g[i]` where a
`*Cell` is expected.

## Conversions: `From`, `Into`, `TryFrom`, `TryInto`

The prelude has four traits, Rust's names and meanings:

```kl fragment
trait From<T> { fn from(value: T) -> Self; }
trait Into<T> { fn into(self: Self) -> T; }
trait TryFrom<T> { type Error; fn try_from(value: T) -> Result<Self, Self.Error>; }
trait TryInto<T> { type Error; fn try_into(self: Self) -> Result<T, Self.Error>; }
```

You write `From` and `TryFrom`; `Into` and `TryInto` follow by a rule of klc's
(`x.into()` is `T.from(x)`, whatever `T` the context asks for), so writing
`impl Into` is an error that says which `From` to write instead. The rule
holds for type parameters too: under `where U: From<T>`, `x.into()` on a
`T` gives a `U`, as `U.from(x)` does (and `TryFrom` gives `try_into`). klc gives
every type `From<T> for T` (writing it is an error), and Rust's lossless
conversions between its number types (`i64.from(b)` for a `u8`; `f64.from(x)`
for an integer of up to 32 bits; `i64.from(true)`). `TryFrom` is built in between
every two integer types, with `num.TryFromIntError` (lib/num.kl) as its
error. Anything else is an `impl` of yours, in the module of the target type
or the source, as chapter 11's rule says:

```kl
use num;

struct Celsius { deg: i64 }

impl From<i64> for Celsius {
    fn from(d: i64) -> Celsius {
        Celsius { deg: d }
    }
}

impl From<Celsius> for f64 {
    fn from(c: Celsius) -> f64 {
        c.deg as f64
    }
}

enum Bad { Range(num.TryFromIntError), Negative(i64) }

impl From<num.TryFromIntError> for Bad {
    fn from(e: num.TryFromIntError) -> Bad {
        Bad.Range(e)
    }
}

fn byte(n: i64) -> Result<u8, Bad> {
    if n < 0 {
        return Err(Bad.Negative(n));
    }
    let b: u8 = n.try_into()?;
    Ok(b)
}

fn main() {
    let c = Celsius.from(21);
    let d: Celsius = 30.into();
    let f: f64 = c.into();
    let small: u8 = 200;
    print(f, " ", f64.from(d), " ", i64.from(small), "\n");
    print(byte(200), " ", byte(300).is_err(), " ", u8.try_from(7), "\n");
    match byte(300) {
        Err(Bad.Range(e)) => print(e, "\n"),
        _ => {}
    }
}
```
```text output
21 30 200
Ok(200) true Ok(7)
out of range integral type conversion attempted
```

`?` (chapter 9) uses `From` too: where the function's error type differs
from the operand's, the error is converted with `From<E1> for E2`, as in
Rust; `byte` above turns the `TryFromIntError` into a `Bad`. With the same
error type `?` is what it was.

Which `impl` a call means follows from the argument. `Celsius.from(21)` has
one candidate, and a literal takes the type that candidate asks for. Where
several integer types are candidates a literal is an `i32` if that is one of
them (`f64.from(3)`), and otherwise the call is ambiguous, with an error
asking for a typed literal (`Fx.from(300)` where `Fx` converts from an `i16`
and from a `u8`).

In a generic function, a bound `T: From<i16>` means `T.from(x)` with an
`i16` `x`. Several bounds of one trait with different arguments are fine
(`T: From<i16> + From<i32>`), and `T.from(3)` then picks by the literal's type.

### The qualified form

When a name would be ambiguous, write the trait: `Trait.<A>.f(x)` gives the
trait's arguments, and `<T as Trait<A>>.name` names the trait and the
type in a type or an expression:

```kl
use ops;

trait Bounded {
    let MIN: Self;
    let MAX: Self;
}

impl Bounded for u8 {
    let MIN: u8 = 0;
    let MAX: u8 = 255;
}

fn widen<T: From<u16>>(x: u16) -> T {
    <T as From<u16>>.from(x)
}

fn sum_type<T: ops.Add>(a: T, b: T) -> <T as ops.Add>.Output {
    a + b
}

fn main() {
    let w: u64 = widen(7);
    print(w, " ", sum_type(2, 3), " ", <u8 as Bounded>.MAX, "\n");
}
```
```text output
7 5 255
```

Chapter 11 has the rest of the syntax.

## `Fixed`

KlaussCPU has no floating-point unit; `f64` is software. `lib/fixed.kl`'s
`Fixed` is a Q16.16 number, 16 integer and 16 fractional bits in an `i32`,
which uses only integer instructions, and its operators come from the traits
above:

```kl
use fixed;
use ops;

fn lerp<T>(a: T, b: T, t: T) -> T
where
    T: ops.Add<Output = T> + ops.Sub<Output = T> + ops.Mul<Output = T> + Copy,
{
    a + (b - a) * t
}

fn main() {
    let one = fixed.Fixed.ONE;
    let x = fixed.Fixed.from(3) * one / 2;
    print(x, " ", x.to_bits(), " ", -x, " ", x.floor(), "\n");
    print(2 * x, " ", x * 2, " ", x > one, "\n");
    let quarter = fixed.Fixed.from_f64(0.25);
    print(lerp(fixed.Fixed.ZERO, fixed.Fixed.from(10), quarter), " ", lerp(0.0, 10.0, 0.25), "\n");
    print(fixed.Fixed.try_from(40000).is_err(), " ", fixed.Fixed.MAX + fixed.Fixed.DELTA == fixed.Fixed.MIN, "\n");
}
```
```text output
1.5 98304 -1.5 1
3 3 true
2.5 2.5
true true
```

`Fixed` has the constants `ZERO`, `ONE`, `MIN`, `MAX` and `DELTA` (an
inherent constant, `impl Fixed { pub let ONE: Fixed = ...; }`), the
operators (`Fixed` with `Fixed`, and `Fixed` with an `i32` on either side
for `*`, and on the right for `/`), `From<i16>`, `TryFrom<i32>` and
`TryFrom<i64>`, `From<Fixed> for f64`, `from_f64`, `abs`, `floor`, `to_i32`
and `to_bits`. It prints as the shortest decimal (at most five fractional
digits) that reads back as the same number, `0.1` for the nearest `Fixed` to
0.1, a tie between two five-digit decimals going to the even digit as Rust
rounds one. Multiplication keeps a 64-bit product and shifts it down 16
bits (rounding toward minus infinity), division is the dividend shifted up and
divided (and a zero divisor panics, as for an integer), and every operation
wraps on overflow as Kl's integers do. `examples/fixed_vs_f64.kl` renders the
same Mandelbrot picture through one generic function with `f64` and with
`Fixed`.

## Iterators

A type with an `impl Iterator` gives values one at a time: its `next`
gives `Some(x)` until it gives `None`. The prelude has the trait (no `use`
needed); its associated type `Item` is what it gives:

```kl
/// The Fibonacci numbers below `limit`.
struct Fib { a: u64, b: u64, limit: u64 }

impl Iterator for Fib {
    type Item = u64;
    fn next(var self) -> Option<u64> {
        if self.a >= self.limit {
            return None;
        }
        let v = self.a;
        self.a = self.b;
        self.b += v;
        Some(v)
    }
}

fn fib(limit: u64) -> Fib {
    Fib { a: 0, b: 1, limit: limit }
}

fn main() {
    for f in fib(30) {
        print(f, " ");
    }
    print("\n");
    let total: u64 = fib(100).sum();
    print(fib(100).count(), " ", total, " ", fib(100).last(), " ", fib(100).max(), "\n");
    for (i, f) in fib(100).enumerate().skip(9) {
        print(i, ":", f, " ");
    }
    print("\n");
    for (a, b) in (1..4).zip(fib(100).skip(4)) {
        print(a, "*", b, "=", a as u64 * b, " ");
    }
    print("\n");
    let evens: u64 = fib(1000).step_by(3).take(4).sum();
    print(evens, "\n");
}
```
```text output
0 1 1 2 3 5 8 13 21 
12 232 Some(89) Some(89)
9:34 10:55 11:89 
1*3=3 2*5=10 3*8=24 
44
```

`for x in it` calls `next` until it gives `None`, with the value in `x` (or
taken apart by a pattern, `for (i, f) in ...`). Everything else is the
trait's provided methods, which `Fib` gets for writing `next` (Rust's;
those that take a function are in the next section):

| Method | Gives |
|---|---|
| `count()`, `last()`, `nth(n)` | how many there are, the last, number `n` from here (`var self`: it is advanced) |
| `sum()`, `product()` | the values added up or multiplied: a number type's from 0 or 1, or a type with an `impl iter.Sum` (`iter.Product`); the result's type says which (`let t: u64 = it.sum();`) |
| `max()`, `min()` | the largest (the last of equal ones) or the smallest (the first), where the values are `Ord` |
| `enumerate()` | `(i, x)` pairs, `i` an `i64` from 0 |
| `zip(other)` | pairs of this one's values and `other`'s, until either ends |
| `chain(other)` | this one's values, then `other`'s (of the same type) |
| `take(n)`, `skip(n)` | the first `n`, or the rest after them (none or all if `n <= 0`) |
| `step_by(k)` | the first value, then every `k`-th (panics unless `k > 0`) |
| `peekable()` | the same values, with `peek()` to look at the next one first |

The adapters are lib/iter.kl's structs (`iter.Enumerate<Fib>`,
`iter.Take<iter.Skip<Fib>>`), named with `use iter;` when a function
returns one; their `next` calls the one inside, and at `-O2` a chain of them
compiles to a plain loop.

### Methods that take a function

The rest of `Iterator`'s methods take a function, usually a closure
(chapter 7), as Rust's do. The **adapters** keep it and call it as values
are asked for; the **consumers** run the iterator and call it there:

```kl
struct Fib { a: i64, b: i64 }

impl Iterator for Fib {
    type Item = i64;
    fn next(var self) -> Option<i64> {
        let r = self.a;
        self.a = self.b;
        self.b += r;
        Some(r)
    }
}

fn fib() -> Fib { Fib { a: 0, b: 1 } }

fn main() {
    let evens: i64 = fib().take(12).filter(|x| *x % 2 == 0).map(|x| x / 2).sum();
    let squares: i64 = (1..=5).map(|x| x * x).sum();
    let firsts = fib().skip_while(|x| *x < 10).take_while(|x| *x < 100).count();
    print(evens, " ", squares, " ", firsts, "\n");
    var total = 0;
    (1..=4).for_each(|x| total += x);
    let product = (1..=5).fold(1, |p, x| p * x);
    let big = fib().find(|x| *x > 50);
    print(total, " ", product, " ", big, " ", (0..10).any(|x| x == 7), " ", (5..15).position(|x| x == 9), "\n");
}
```
```text output
22 55 5
10 120 Some(55) true Some(4)
```

| Adapter | Gives |
|---|---|
| `map(f)` | `f(x)` of each value |
| `filter(p)` | the values `p(&x)` says `true` of |
| `filter_map(f)` | `y` for each `f(x)` that is `Some(y)` |
| `take_while(p)`, `skip_while(p)` | the values while `p(&x)`, or from the first one it says `false` of |
| `map_while(f)` | `y` while `f(x)` is `Some(y)` |
| `inspect(f)` | the same values, calling `f(&x)` on each as it passes |
| `flat_map(f)` | the values of each iterator `f(x)` gives, in turn |
| `scan(st, f)` | `f(&state, x)`'s `Some(y)`s, until it gives `None`; `f` may change the state |

| Consumer | Gives |
|---|---|
| `for_each(f)` | calls `f(x)` on each value |
| `fold(init, f)` | `f(f(init, a), b)`...: the values folded into one |
| `reduce(f)` | `fold` from the first value; `None` if there is none |
| `any(f)`, `all(f)` | whether `f(x)` is `true` of some value, or of every one (stopping at the answer) |
| `find(p)`, `find_map(f)` | the first value `p(&x)` says `true` of, or the first `Some` of `f(x)` |
| `position(p)` | the first value's index (an `i64`) that `p(x)` says `true` of |
| `max_by_key(f)`, `min_by_key(f)` | the value whose key `f(&x)` is largest (the last of equals) or smallest (the first) |
| `max_by(f)`, `min_by(f)` | the same, by a comparison `f(&a, &b)` giving a `cmp.Ordering` |

A function value works where a closure does (`map(double)`, `max_by(by_len)`).
`any`, `all`, `find`, `find_map` and `position` take `var self`, as Rust's
take `&mut self`: on a `var`, or through a writable view, they leave the
rest of the iterator there (`it.any(|x| x == 3)` then `it.next()`); on a
temporary, `(0..10).any(...)`, the rest is dropped.

**Adapters that hold a closure holding a view.** The adapters are structs
that keep their function (`iter.Map<I, F, B>`), and a closure holds a view
as soon as it reads a `var`, a `str` or slice, an owner it only reads,
`self`, or a `let` over 16 bytes (chapter 7's capture rules). An adapter
holding such a closure is a view itself, as a tuple holding a view is
(chapter 6, "Views that hold closures"): it lives in locals, parameters and
temporaries, and while it may still be used, what its closures view can't
change but as they change it. After its last use (a consumer, the end of a
`for`), it can:

```kl
fn count_long(words: []const str, min: i64) -> i64 {
    // The adapter holds a view of `words`, and the consumer takes it.
    (0..words.len).filter(|i| words[*i].len >= min).count()
}

fn main() {
    let ws = ["pump", "door", "fan", "valve"];
    var limit = 3;
    limit += 1;
    // `big` views `limit` and `ws`: neither can change in the loop.
    let big = (0..ws.len).map(|i| ws[i].len).filter(|n| *n >= limit);
    var n = 0;
    for _ in big {
        n += 1;
    }
    limit = 0; // fine: `big` is used up
    print(count_long(ws[..], 4), " ", n, " ", limit, "\n");
}
```
```text output
3 3 0
```

Writing what a live adapter's closure views is refused, as for any view:

```kl fail
fn main() {
    var lim = 2;
    let m = (0..6).filter(|x| *x > lim);
    for v in m {
        lim = v;
    }
}
```
```text error
error: cannot assign to `lim` while a read-only view of `lim` is in use
```

A generic function given such an adapter (or a struct or closure holding
one) works when its type parameter *admits views*: it only moves its values,
calls them, views them and returns them (chapter 10, "Type parameters that
admit views"). What is still refused, and why:

| Refused | Why | Write instead |
|---|---|---|
| keeping it: in a `[dyn]`, a `box`, an array, a global, a struct with a `Drop` | a view can't be stored (chapter 6) | use it where it is made, or collect what it gives (`for`, `fold`) |
| an adapter put in an `Option` or a tuple, or moved into a closure | an iterator is an owner (it moves; `v.into_iter().map(...)` owns `v` too), and an `Option`, a tuple or a closure can't hold an owner and a view (chapter 6) | use it where it is made: `.sum()`, a `for` loop; or `move` the views' values into the closure |
| an item that is a view (`type Item = T` given a closure) | items are stored by the adapters (`peekable`) | an index or an owner as the item |
| a plain view (`str`, `*T`, a slice) given to a type parameter | a generic body may keep its `T` | a view parameter (`*const T`, `[]const T`), or an owner |

**Ranges are iterators too**, with the same methods: `let t: i64 =
(1..=10).sum();`, `(0..5).zip(fib(100))`. A `for` over a range, `rev()` and `step_by(k)` at
its top are still chapter 3's loop. A range stays plain data (copied, as an
integer is), so a range given to `zip` is a copy and the variable keeps its
value; `var r = 0..10; r.next();` advances `r` itself.

**An iterator moves.** A type with an `impl Iterator` is never `Copy`, even
when it owns nothing (`#[derive(Copy)]` on it is refused): a copy would run
on its own and the original would start again. `for x in it` and the
adapters and consumers take it (`self: Self`); afterwards `it` is gone. To
use one in a loop and keep it, loop over a writable view of it: `for x in
&it` advances it in place, and after a `break` the rest is still there
(Rust's `by_ref`). Through a view, `next` and `nth` still work, as they take
`var self`:

```kl
struct Count { n: i64 }

impl Iterator for Count {
    type Item = i64;
    fn next(var self) -> Option<i64> {
        self.n += 1;
        if self.n > 9 { None } else { Some(self.n) }
    }
}

fn skip_small(it: *Count) {
    for x in it {
        if x >= 3 {
            break;
        }
    }
}

fn main() {
    var c = Count { n: 0 };
    skip_small(&c);
    print(c.next(), " ", c.nth(1), "\n");
    for x in &c {
        print(x, " ");
    }
    print("\n");
}
```
```text output
Some(4) Some(6)
7 8 9 
```

A `box` of an iterator is looped over too (`for x in b` with `b: box
Count`), and the box goes with the loop.

**Values that own memory** come out of `next` by value, one at a time: each
is the body's, dropped at the end of its pass unless the body keeps it, and
the iterator, with whatever it still holds, is dropped when the loop ends,
by `break`, `return` or `?` too (chapter 6). `into_iter()` makes an
iterator of a `[dyn]T` or `box []T` that takes it and gives its elements by
value, so `for s in words.into_iter()` gets each String, where `for s in
words` (an array's loop, by value) can't:

```kl
fn main() {
    var words: [dyn]String = [];
    append(&words, format("one"), format("two"), format("three"));
    for (i, w) in words.into_iter().enumerate() {
        if w == "three" {
            break;
        }
        print(i, " ", w, "\n");
    }
    var nums: [dyn]i64 = [];
    append(&nums, 4, 5, 6);
    let t: i64 = nums.into_iter().sum();
    print(t, "\n");
}
```
```text output
0 one
1 two
15
```

**Generic code** takes `I: Iterator`, and `I.Item` is what it gives; a
binding fixes it (`I: Iterator<Item = u64>`), and `where I.Item: Ord`
bounds it:

```kl
fn largest<I>(it: I) -> Option<I.Item>
where
    I: Iterator,
    I.Item: Ord,
{
    it.max()
}

fn total<I: Iterator<Item = i64>>(it: I) -> i64 {
    var s = 0;
    for x in it {
        s += x;
    }
    s
}

fn main() {
    print(largest(3..9), " ", largest(0..0), " ", total((1..5).chain(10..12)), "\n");
}
```
```text output
Some(8) None 31
```

**An adapter of your own** holds the iterator it wraps as a type
parameter, with the bound on its `impl` (a struct's parameters take none).
A struct's field can't name `I.Item`, so one that keeps an item has a
parameter for it, tied with a binding, as `iter.Peekable<I, T>` does:

```kl
/// Each value of `inner` twice.
struct Twice<I, T> { inner: I, again: Option<T> }

impl<I, T> Iterator for Twice<I, T>
where
    I: Iterator<Item = T>,
    T: Copy,
{
    type Item = T;
    fn next(var self) -> Option<T> {
        match take(&self.again) {
            Some(x) => Some(x),
            None => {
                let x = self.inner.next()?;
                self.again = Some(x);
                Some(x)
            }
        }
    }
}

fn twice<I: Iterator>(it: I) -> Twice<I, I.Item> {
    Twice { inner: it, again: None }
}

fn main() {
    for x in twice(1..4).skip(1) {
        print(x, " ");
    }
    var p = (5..8).peekable();
    while let Some(x) = p.next() {
        if let Some(n) = p.peek() {
            print(x, "<", *n, " ");
        }
    }
    print("\n");
}
```
```text output
1 2 2 3 3 5<6 6<7 
```

**A type of yours adds itself up** with `impl iter.Sum` (and multiplies
with `iter.Product`), Rust's traits; `Fixed` has both. The `impl` says how
to add up an iterator of its values:

```kl
use iter;

struct Cents { c: i64 }

impl iter.Sum for Cents {
    fn sum<I: Iterator<Item = Cents>>(it: I) -> Cents {
        var t = 0;
        for x in it {
            t += x.c;
        }
        Cents { c: t }
    }
}

fn main() {
    var prices: [dyn]Cents = [];
    append(&prices, Cents { c: 150 }, Cents { c: 275 });
    let total: Cents = prices.into_iter().sum();
    print(total.c, "\n");
}
```
```text output
425
```

Built-in sequences (arrays, slices, `[dyn]`, `box []`, strings) aren't
iterators: `for x in xs` is chapter 3's loop over them, by value, and
generic code over them takes a slice. An iterator gives values, never
views, since a struct can't hold a view (chapter 6): there is no `xs.iter()`
over borrowed elements. A collection of yours is looped over by index, or
consumed by an iterator it gives that owns it (a `drain()` returning a
struct of yours).

In handlers, the iterator methods are checked at each instance, as the
operators are: `(0..4).enumerate()` or a counter of yours in an `every`
handler is fine, though some other `impl Iterator` of the program
allocates.

### Returning an adapter chain: `box dyn Iterator`

An adapter chain holding a closure has a type no program can write (the
closure's is anonymous), so a function can't return it as itself. It can
return it as a **trait object** (chapter 11): `box dyn Iterator<Item = T>`,
which is an `Iterator` itself, so every adapter and consumer works on it,
its `next` called through the table, and `for` loops over it (or over a
`*dyn Iterator<Item = T>`, a view: `next` and `nth` through it, `count`
and `last` need the box). The closure must hold no view (a `move` one
keeps its own copies).

```kl
fn evens(n: i64) -> box dyn Iterator<Item = i64> {
    box (0..n).filter(|x| *x % 2 == 0)
}

fn total(it: *dyn Iterator<Item = i64>) -> i64 {
    var s = 0;
    for x in it {
        s += x;
    }
    s
}

fn main() {
    let squares: i64 = evens(10).map(|x| x * x).sum();
    print(squares, "\n");
    for x in evens(5) {
        print(x, " ");
    }
    print("\n");
    var r = 0..4;
    print(total(&r), "\n");
}
```
```text output
120
0 2 4 
6
```

## Where Kl differs from Rust

- **`3.into()`** is a conversion of an `i64`: an integer literal as the
  receiver has no other type to take, so `let n: i32 = 3.into();` is an
  error ("an integer literal before `.into()` is an `i64`: write
  `i32.from(...)`"), where Rust's `3.into()` is inferred from the target.
  Write `Fixed.from(3)`, whose argument takes the type its candidate
  `impl`s ask for. `x.into()` with no type to go to (`let y = x.into();`)
  is an error.
- **Operators consume their operands**, for a type that owns memory,
  with no `&a + &b`. `clone(a) + clone(b)` is how to keep them, and it has
  a `clone`'s cost.
- **`==` and `<`** take no right-hand type: `PartialEq` and `PartialOrd` have
  no `Rhs` (so a `Fixed` compares with a `Fixed`, `f == Fixed.from(3)`, never
  with `3`).
- **No `+=` from `+`**: each assignment operator is its own trait.
- **No blanket `impl`s of yours**: `impl<T: A> B for T` is refused (with, for
  `Into` and `TryInto`, the rule that makes them from `From` and
  `TryFrom`; there is nothing else Kl does for them). Write the `impl`s.
- **Method order**: a program's own method of a trait on a built-in type
  wins over a method klc has built in (a user `into` on a `u8` is called, not
  the conversion's); after the type's own methods, the rules of chapter 11.
- **Handlers**: an operator or conversion of klc's traits is checked at each
  instance: an `every` handler adding `Fixed`s is fine though some other
  `impl ops.Add` of the program allocates.
- **Iterators**: a lazy adapter (`map`, `filter`, ...) holding a closure
  that holds a view is a view itself (above), so it can't be stored or put
  beside an owner (Rust's adapters may be, with their lifetimes); `map`'s, `filter_map`'s, `map_while`'s and `scan`'s types read
  with one argument more than Rust's (`iter.Map<I, F, B>`, `B` the
  closure's result).
  No `try_fold`, `try_for_each` (no `Try` trait), `partition`, `unzip` (no
  `collect`), `rposition`, `flatten`, `cmp_by`, `eq_by`, `is_sorted_by`. A
  program's own trait's `map` on its iterator is called where Rust would
  report the call ambiguous: `Iterator`'s methods that take a function are
  found after every trait's. No `rev()` but at the top of a `for` over a
  range (no `DoubleEndedIterator`), no `collect`, `cycle`, `fuse`, `by_ref`
  (`for x in &it` is it) or `iter()` over borrowed elements; no
  `IntoIterator` (`for x in coll` takes an iterator, a range or a built-in
  sequence). Counts and indexes are `i64`, and `take(n)`, `skip(n)` with
  `n <= 0` take or skip nothing where Rust's `usize` can't be negative. An
  iterator is never `Copy` (Rust's ranges aren't either; Kl's are, and stay
  plain data). `peek()` gives an `Option<*const T>`. An integer literal
  doesn't take its type from a `sum()` after it: `let t: u8 =
  (1..=5).sum();` is a range of `i64`s, so write the range's ends as `u8`s.
  An `f64` sum starts from -0.0, as Rust's: the sum of nothing is `-0`.
