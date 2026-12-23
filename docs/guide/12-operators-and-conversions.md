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
    if let Err(Bad.Range(e)) = byte(300) {
        print(e, "\n");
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
Rust; `byte` above turns the `TryFromIntError` into a `Bad`, and `main`
finds the conversion's own error inside it. With the same error type `?`
is what it was.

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
| `collect()`, `unzip()` | the values gathered into the collection the type expected says, or the two parts of each pair in two `[dyn]`s ("Collecting", below) |

The adapters are lib/iter.kl's structs (`iter.Enumerate<Fib>`,
`iter.Take<iter.Skip<Fib>>`), named with `use iter;` when a function
returns one; their `next` calls the one inside, and at `-O2` a chain of them
compiles to a plain loop.

### Views of the elements: `for x in &v`

`for x in xs` gives the elements of an array, a slice or a `[dyn]` by
value, and refuses elements that own (a String can't be copied). `for x
in &v` gives a view of each element instead, of an array (`&a`), a
`[dyn]T` or a `box []T`, or through a view of one (a parameter `items:
*const [dyn]Item`): `x` is a `*T`, or a `*const T` through a read-only
view. The elements stay where they are, owners included:

```kl
struct Item { name: String, n: i64 }

fn total(items: *const [dyn]Item) -> i64 {
    var t = 0;
    for it in items {
        t += it.n;
    }
    t
}

fn main() {
    var v: [dyn]Item = [];
    append(&v, Item { name: format("bolt"), n: 2 }, Item { name: format("nut"), n: 3 });
    for it in &v {
        append(&it.name, "s");
        it.n += 1;
    }
    for it in &v {
        if it.n > v[0].n {
            print(">");
        }
        print(it.name, " ");
    }
    print(total(&v), "\n");
}
```
```text output
bolts >nuts 7
```

The loop's view of `v` lasts through the loop, so the body can't grow
or change `v` itself. It is writable only when the body writes through `x`
(or a view made from it, or a copy of it); otherwise it is a read-only
view, and the body may read `v` (the second loop's `v[0]`), as Rust's `for
x in &v` may.

An iterator of your own may give views of what it holds: its struct is a
view struct (chapter 6) and its `next` returns a view of the text or slice
it holds, never of its own fields (Rust has no lending iterators either):

```kl
struct Words<'a> { src: str, pos: i64 }

impl Iterator for Words {
    type Item = str;
    fn next(var self) -> Option<str> {
        while self.pos < self.src.len && self.src[self.pos] == ' ' {
            self.pos += 1;
        }
        if self.pos >= self.src.len {
            return None;
        }
        let start = self.pos;
        while self.pos < self.src.len && self.src[self.pos] != ' ' {
            self.pos += 1;
        }
        Some(self.src[start..self.pos])
    }
}

fn main() {
    let t = format("a bb ccc");
    var ws = Words { src: t[..], pos: 0 };
    let a = ws.next();
    let b = ws.next();
    print(a.unwrap(), " ", b.unwrap(), "\n");
    var all = Words { src: t[..], pos: 0 };
    for w in &all {
        print(w.len, " ");
    }
    print("\n");
}
```
```text output
a bb
1 2 3 
```

Its provided methods (`count`, `filter`, `map`, ...) work too: they are
klc's library code, which takes views (the next sections). A function of
your own that is generic over an iterator doesn't take one yet (chapter
21's known limitations).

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
| `partition(p)` | two `[dyn]`s: the values `p(&x)` says `true` of, then the others (below) |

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
(appendix A, "Views that hold closures"): it lives in locals, parameters and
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
| a writable view (`*T`, `[]T`) given to a type parameter | a generic body could keep it beside another view of the same place | a view parameter (`*T`, `[]T`) of your own function |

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
generic code over them takes a slice. `xs.iter()` gives views of their
elements (the section below), and `into_iter()` takes a `[dyn]` and gives
its elements by value. A collection of yours is looped over by index, or
by an iterator it gives: one that owns it (a `drain()` returning a
struct of yours), or a view struct that views it.

In handlers, the iterator methods are checked at each instance, as the
operators are: `(0..4).enumerate()` or a counter of yours in an `every`
handler is fine, though some other `impl Iterator` of the program
allocates.
`collect`, `partition` and `unzip` build a `[dyn]`, which allocates, so
they are refused in a handler (chapter 19); `rev()`, `next_back` and the
other `DoubleEndedIterator` methods on a range are fine.

### Collecting

`collect()` runs an iterator and builds a collection of the values, as in
Rust. Which collection is a type that must be visible: the type a `let`, a
parameter, a field or a function's result expects, or `.collect.<B>()`
(type arguments follow a dot, chapter 10). Kl never guesses it. The
collection's type is `FromIterator<A>` for the iterator's items `A`, a
prelude trait with one function, `from_iter`; `collect` is `B.from_iter(it)`.

| Target | Built from | Notes |
|---|---|---|
| `[dyn]T` | `T`s | klc's `impl<T> FromIterator<T> for [dyn]T` |
| `String` | `String`s | their texts joined; numbers aren't `String`s: `.map(|x| format(x))` first |
| `Option<C>` | `Option<A>`s | `C` is collected from the `A`s; the first `None` gives `None` |
| `Result<C, E>` | `Result<A, E>`s | the first `Err` is the result, with its error as it is |
| a type of yours | what its `impl FromIterator<A>` says | below |

The adapters and consumers of this chapter are all collected the same way,
the ones holding a closure that views something included. The result
owns nothing the iterator viewed, so the viewed places are free again after
the `collect`:

```kl flags="--leak-check"
fn main() {
    // The type expected says what `collect` builds.
    let squares: [dyn]i64 = (1..=5).map(|x| x * x).collect();
    // The adapter's closure views `names`; the result owns nothing of it.
    let names = ["pump", "door", "fan", "valve"];
    let long: [dyn]i64 = (0..names.len).filter(|i| names[*i].len > 3).collect();
    print(squares, " ", long, "\n");
    // Or the type is written after the call.
    print((0..4).map(|x| x * 3).collect.<[dyn]i64>(), "\n");
    let csv: String = squares.into_iter().map(|x| format(x, ";")).collect();
    print(csv, "\n");
}
```
```text output
[1, 4, 9, 16, 25] [0, 1, 3]
[0, 3, 6, 9]
1;4;9;16;25;
```
```text stderr
0 allocations outstanding
```

With no type to say what to build, `collect` is an error, and the message
gives the two fixes:

```kl fail
fn main() {
    let v = (0..5).collect();
    print(v.len, "\n");
}
```
```text error
error: can't tell what `collect` builds here: nothing says which collection
help: give the result a type (`let v: [dyn]i64 = ...`) or write `.collect.<[dyn]i64>()`
```

Some targets are refused, each with a help. A `box []T` isn't collected
into (Rust's `Box<[T]>` is): collect into a `[dyn]T`. Nor is `()` (a
`Result<(), E>`: run a `for` loop with `?` instead) or a tuple (`unzip` is
the pair). A `String` comes from `String`s only: an iterator gives values,
never `str` views (chapter 6), and Kl has no `char`. An
integer-literal range gives `i64`s (chapter 3), so `let u: [dyn]u8 =
(0..5).collect();` is refused, where Rust infers `u8` for the range: write
`((0 as u8)..5)`, or `.map(|x| x as u8)`.

```kl fail
fn main() {
    let s: String = (0..3).collect();
    let u: [dyn]u8 = (0..5).collect();
}
```
```text error
error: `String` isn't `FromIterator<i64>`, so `collect` can't build it from these values
help: make them `String`s first: `.map(|x| format(x))`
error: `[dyn]u8` isn't `FromIterator<i64>`, so `collect` can't build it from these values
help: the range's values are `i64`: give its start the type, `(0 as u8)..`, or convert them, `.map(|x| x as u8)`
```

**`Option` and `Result`** targets have Rust's short-circuit: `collect` pulls
values until the first `None` or `Err`, builds the result from the ones
before it, and asks for no more. The collection built so far is dropped
after the `Err` is made. They nest (`Option<Option<[dyn]i64>>`), and the
inner collection may be a type of yours. With `?`, the type is written
after the call:

```kl
fn parse(n: i64) -> Result<i64, String> {
    if n < 3 { Ok(n * 10) } else { Err(format("bad ", n)) }
}

fn all_parsed(upto: i64) -> Result<i64, String> {
    let v = (0..upto).map(parse).collect.<Result<[dyn]i64, String>>()?;
    Ok(v.len)
}

fn main() {
    let all: Option<[dyn]i64> = (1..4).map(|x| Some(x)).collect();
    var calls = 0;
    let some: Option<[dyn]i64> = (1..9).map(|x| {
        calls += 1;
        if x < 3 { Some(x) } else { None }
    }).collect();
    print(all, " ", some, " after ", calls, " calls\n");
    let ok: Result<[dyn]i64, String> = (0..3).map(parse).collect();
    let bad: Result<[dyn]i64, String> = (0..6).map(parse).collect();
    print(ok, " ", bad, "\n");
    print(all_parsed(3), " ", all_parsed(5), "\n");
}
```
```text output
Some([1, 2, 3]) None after 3 calls
Ok([0, 10, 20]) Err("bad 3")
Ok(3) Err("bad 3")
```

`let v: [dyn]i64 = it.collect()?;` works too when the items' error type is
the function's: `?` says what the function's error is, so `collect` builds
a `Result<[dyn]i64, E>` of that. (Rust refuses it as ambiguous.) With
another error type, the message says to collect into a `Result` of the
items' error type, `.collect.<Result<[dyn]i64, bool>>()`, and convert its
error.

```kl
fn parse(n: i64) -> Result<i64, String> {
    if n < 3 { Ok(n) } else { Err(format("bad ", n)) }
}

fn count(upto: i64) -> Result<i64, String> {
    let v: [dyn]i64 = (0..upto).map(parse).collect()?;
    Ok(v.len)
}

fn main() {
    print(count(2), " ", count(5), "\n");
}
```
```text output
Ok(2) Err("bad 3")
```

**A collection of yours** implements `FromIterator<A>` for the items it is
built from. `from_iter` is generic over the iterator, and `collect` calls
it, inside an `Option` or a `Result` too:

```kl
/// How many values there were, and their total.
struct Tally { n: i64, total: i64 }

impl FromIterator<i64> for Tally {
    fn from_iter<I: Iterator<Item = i64>>(it: I) -> Tally {
        var t = Tally { n: 0, total: 0 };
        for x in it {
            t.n += 1;
            t.total += x;
        }
        t
    }
}

fn main() {
    let t: Tally = (1..5).collect();
    print(t.n, " ", t.total, "\n");
    let o: Option<Tally> = (1..5).map(|x| Some(x)).collect();
    print(o.unwrap().total, "\n");
}
```
```text output
4 10
10
```

A `from_iter` of yours that *keeps* its iterator (in a struct with a `Drop`,
a `box` or an array) can't be given an adapter holding a view closure, and
can't be used inside an `Option` or `Result` target, whose rule gives it
such an adapter: those `collect`s are errors that name the `from_iter`
(chapter 21). An `impl FromIterator<Mine> for [dyn]T` of yours overlaps
klc's `impl<T> FromIterator<T> for [dyn]T` and is refused where you write
it.

### Splitting: `partition` and `unzip`

`partition(p)` gives two `[dyn]`s: the values `p(&x)` says `true` of, then
the others. `unzip()` of an iterator of pairs gives the first parts and
the second parts, each in a `[dyn]`. Both always give `[dyn]`s, so no type
is needed, where Rust's `partition` and `unzip` take any collection:

```kl flags="--leak-check"
fn main() {
    let (even, odd): ([dyn]i64, [dyn]i64) = (1..=6).partition(|x| *x % 2 == 0);
    print(even, odd, "\n");
    let (short, long) = (0..6).map(|x| format("n", x * 5)).partition(|s| s.len < 3);
    print(short, long, "\n");
    let (ns, squares) = (1..5).map(|x| (x, x * x)).unzip();
    print(ns, squares, "\n");
    var pairs: [dyn](i64, String) = [];
    append(&pairs, (1, format("one")), (2, format("two")));
    let (nums, words): ([dyn]i64, [dyn]String) = pairs.into_iter().unzip();
    print(nums, words, "\n");
}
```
```text output
[2, 4, 6][1, 3, 5]
["n0", "n5"]["n10", "n15", "n20", "n25"]
[1, 2, 3, 4][1, 4, 9, 16]
[1, 2]["one", "two"]
```
```text stderr
0 allocations outstanding
```

`unzip` of values that aren't pairs is an error, and so is one over
`I.Item` when `I`'s items aren't known to be a pair (bind them, `I:
Iterator<Item = (A, B)>`):

```kl fail
fn main() {
    let (a, b) = (0..3).unzip();
}
```
```text error
error: `unzip` needs an iterator of pairs, and this one gives an `i64`
note: it splits each `(a, b)` into two `[dyn]`s
```

### From the back: `rev` and `DoubleEndedIterator`

`DoubleEndedIterator` (the prelude's) is an `Iterator` that can also give
its last value: `next_back(var self)` gives the last one not yet given,
`None` when `next` and `next_back` have met. Its provided methods are
`rev()` (Rust's is `Iterator::rev`, `where Self: DoubleEndedIterator`,
which a Kl trait can't say of one method), `nth_back(n)`, `rfind(p)` and
`rfold(init, f)`, as Rust's. `rev()` is
a value of the type `iter.Rev<I>`, which an iterator may be mapped,
collected or kept as:

```kl
fn main() {
    // `rev()` is a value: it can be kept, mapped and collected.
    let back: [dyn]i64 = (0..5).rev().map(|x| x * 2).collect();
    let r = (1..4).rev();
    for x in r {
        print(x, " ");
    }
    print(back, "\n");
    var words: [dyn]String = [];
    append(&words, format("a"), format("b"), format("c"));
    for s in words.into_iter().rev() {
        print(s, " ");
    }
    print("\n");
    // `next_back` takes from the end, `next` from the front.
    var it = 1..=6;
    print(it.next_back(), it.next(), it.nth_back(1), it, "\n");
    print((0..10).rfind(|x| *x % 4 == 1), " ", (1..=3).rfold(0, |a, x| a * 10 + x), "\n");
}
```
```text output
3 2 1 [8, 6, 4, 2, 0]
c b a 
Some(6)Some(1)Some(4)2..=3
Some(9) 321
```

At the top of a `for` over a range, `(0..5).rev()` is still chapter 3's loop
(and makes no iterator); anywhere else it is `DoubleEndedIterator.rev`.
Written in full, `DoubleEndedIterator.rev(it)` is the trait's.

**Which iterators go backwards.** Those that know where their other end is:

| Has it | Because |
|---|---|
| ranges (also `RangeInclusive`) | the ends are fields |
| `into_iter()` of a `[dyn]T` or a `box []T` | the elements are in hand (`next_back` shortens what the iterator holds; those neither end gave are dropped with it) |
| `map`, `filter`, `filter_map`, `inspect`, `peekable`, `rev` | they go backwards when the iterator inside does |
| `chain` | when both sides do; `b` is asked first |
| an iterator of yours with an `impl DoubleEndedIterator` | it writes `next_back` |

These don't:

| Hasn't | Why |
|---|---|
| `enumerate`, `zip`, `take`, `skip`, `step_by` | Rust's go backwards only when they know their length (`ExactSizeIterator`, which Kl doesn't have), so `.enumerate().rev()` is refused; collect first, then `v.into_iter().rev()` |
| `take_while`, `skip_while`, `map_while`, `scan` | in Rust too: they depend on the values from the front |
| `flat_map` | not yet |

The error says which of these an iterator is. There is no `rposition` (it
needs the length: `rev()` then `position`, counting from the back), no
`size_hint` and no `len()` of an iterator. A `for` over a range still takes
`.rev()` and `.step_by(k)` in any order (chapter 3); as a value,
`(0..10).step_by(3).rev()` is an `iter.StepBy`, which has no `rev`:

```kl fail
struct Down { n: i64 }

impl Iterator for Down {
    type Item = i64;
    fn next(var self) -> Option<i64> {
        if self.n == 0 {
            return None;
        }
        self.n -= 1;
        Some(self.n)
    }
}

fn main() {
    let a = (0..3).enumerate().rev();
    let b = (0..10).step_by(3).rev();
    let d = (Down { n: 3 }).rev();
}
```
```text error
error: `iter.Enumerate<Range<i64>>` has no method `rev`: it isn't `DoubleEndedIterator`
note: `enumerate`, `zip`, `take`, `skip` and `step_by` go backwards in Rust only when they know their length (`ExactSizeIterator`), which Kl doesn't have yet
help: collect it first (`let v: [dyn]T = ...collect();`), then `v.into_iter().rev()`
error: `iter.StepBy<Range<i64>>` has no method `rev`: it isn't `DoubleEndedIterator`
error: `Down` has no method `rev`: it isn't `DoubleEndedIterator`
help: give it one: `impl DoubleEndedIterator for Down { fn next_back(var self) -> Option<..> { ... } }`
```

An iterator of yours is given the trait with an `impl`; the provided
methods and generic code work on it:

```kl
struct Up { lo: i64, hi: i64 }

impl Iterator for Up {
    type Item = i64;
    fn next(var self) -> Option<i64> {
        if self.lo < self.hi {
            self.lo += 1;
            Some(self.lo - 1)
        } else {
            None
        }
    }
}

impl DoubleEndedIterator for Up {
    fn next_back(var self) -> Option<i64> {
        if self.lo < self.hi {
            self.hi -= 1;
            Some(self.hi)
        } else {
            None
        }
    }
}

fn last_two<I: DoubleEndedIterator>(it: I) -> (Option<I.Item>, Option<I.Item>) {
    var it = it;
    let a = it.next_back();
    let b = it.next_back();
    (b, a)
}

fn main() {
    let v: [dyn]i64 = (Up { lo: 0, hi: 4 }).rev().collect();
    print(v, " ", last_two(Up { lo: 0, hi: 4 }), " ", last_two((0..9).map(|x| x * x)), "\n");
    print((Up { lo: 0, hi: 10 }).rfind(|x| *x % 3 == 0), "\n");
}
```
```text output
[3, 2, 1, 0] (Some(2), Some(3)) (Some(49), Some(64))
Some(9)
```

`rfind` and `nth_back` work on a temporary iterator, as `find` does; `next_back`
on one doesn't, as `next` doesn't.

### `chain` fuses its sides

Rust's `chain` stops asking a side once it has given `None`, and Kl's
does the same: after `a` gives `None` to `next` it is never asked again,
and `b` likewise to `next_back`. An iterator that gives values again after a
`None` shows it. `b` is not fused by `next`'s `None`, so it is asked again
on the next call, as in Rust:

```kl
/// Gives `None` at every third call, and values between.
struct Hiccup { n: i64 }

impl Iterator for Hiccup {
    type Item = i64;
    fn next(var self) -> Option<i64> {
        self.n += 1;
        print("(", self.n, ")");
        if self.n % 3 == 0 { None } else { Some(self.n) }
    }
}

fn main() {
    var c = (Hiccup { n: 0 }).chain(Hiccup { n: 99 });
    for _ in 0..8 {
        print(c.next(), "\n");
    }
}
```
```text output
(1)Some(1)
(2)Some(2)
(3)(100)Some(100)
(101)Some(101)
(102)None
(103)Some(103)
(104)Some(104)
(105)None
```

The one difference left is when a side that is used up is dropped: Rust
drops it at its first `None`, Kl with the chain. Only an iterator with a
`Drop` shows it.

### Borrowing iterators: `iter()`, `iter_mut()`, `bytes()`, `copied()`

`xs.iter()` gives a view of each element of an array, a slice, a `[dyn]`
or a `box []`, front to back, as Rust's does: each item is a `*const T`,
and the sequence is lent read-only while the iterator and its items live.
It reaches every adapter and consumer of klc's library: `map`, `filter`
(whose closure gets a view of the item, `**x`, and reads a field through
both views, `(*w).len`), `zip`, `rev`, `skip`,
`enumerate`, `fold`, `sum` (of `*const i64`, as Rust's `Sum<&i64>`),
`max_by_key`, `collect` into a `[dyn]*const T`, ... `copied()` and
`cloned()` turn the views into values. `s.bytes()` gives the bytes of a
`str` or a String. `iter_mut()` gives writable views, in a `for` loop, by
`next` or through the same adapters and consumers (a closure may write
through the item it is given), and over a view struct's elements too:

```kl
fn main() {
    var v: [dyn]i64 = [];
    append(&v, 3, 1, 4, 1, 5);
    let doubled: i64 = v.iter().map(|x| *x * 2).sum();
    let big = v.iter().filter(|x| **x > 2).count();
    let top = v.iter().copied().max().unwrap();
    let w = [10, 20, 30];
    let dot: i64 = v.iter().zip(w.iter()).map(|p| *p.0 * *p.1).sum();
    let views: [dyn]*const i64 = v.iter().filter(|x| **x % 2 == 1).collect();
    print(doubled, " ", big, " ", top, " ", dot, " ", views.len, "\n");
    for x in v.iter_mut() {
        *x += 1;
    }
    let s = format("a bb ccc");
    print(v[0], " ", s.bytes().filter(|b| *b == ' ').count(), "\n");
    for p in v.iter_mut().enumerate() {
        *p.1 += p.0;
    }
    let n = v.iter_mut().filter(|x| **x > 5).map(|x| { *x = 0; 1 }).count();
    let b = v.iter_mut().max_by(|x, y| { let a = **x; let b = **y; a.cmp(&b) }).unwrap();
    *b = 9;
    print(n, " ", v[0], " ", v[3], " ", v[4], "\n");
}
```
```text output
28 3 5 170 4
4 2
2 4 9 0
```

The items are views of `v`, so `v` can't be changed or freed while the
iterator or an item (or `views`) is in use: `v.push(9)` there is refused,
as Rust refuses it.

What isn't taken yet, with Rust's form beside it:

| Not yet | Why | Instead |
|---|---|---|
| a function of yours generic over the iterator (`fn count_all<I: Iterator>(it: I)` given `v.iter()` or `v.iter().copied()`), an `impl` of yours for `iter.Iter<T>`, or any of your own generic code given a view | klc checks its own library's templates for views by reading them; yours can store, box or keep a view, which the check of its body can't see yet | write the function for the sequence (`fn f(xs: []const Tok)`, with `xs.iter()` inside), or for the concrete iterator when its element can be a type argument (`fn f(it: *iter.Iter<i64>)`), or collect the values and pass an owning iterator (`count_all(xs.into_iter())`) |
| `for x in make().iter()` over a temporary, an iterator in an `Option` or a `[dyn]` | a borrowing iterator lives where views live (chapter 6), and a temporary is dropped at the end of its statement | put the sequence in a variable first |
| `peek` over views, `max`/`min` of views (`v.iter().max()`) | a view of a view isn't followed yet; views aren't `Ord` | `copied()` first: `v.iter().copied().max()` |
| `filter` given a closure variable or a function, where the item is itself a view | only a closure written at the call is checked to read `**x` in place | write the closure at the call |
| `collect` of strs into a `[dyn]str` | a `[dyn]str` holds static strs only (chapter 6) | collect Strings (`.map(\|s\| format(s))`: the editor's quick fix writes it, chapter 22), or indexes |
| `iter_mut()` over `str`s or elements that hold writable views; `collect`/`partition`/`unzip` of `iter_mut()`'s items (`[dyn]*i64`); `rev()`; `iter_mut()` over trait objects (`[dyn]box dyn Tr`) through an adapter, in your own generic code too, at the type it is given | only `iter_mut()`'s own items pass through klc's adapters, one at a time (an owner of them isn't followed yet), and never beside a trait object, whose content klc can't judge | a `for` loop over `v.iter_mut()`, or indexes; collect values (`.map(\|x\| *x)`) |
| two items of one `iter_mut()` (or of an adapter of it) written after both were taken; `find()`'s item written after a later `next()`; a function returning either side of `xs.iter_mut().zip(ys.iter())`'s item, at one parameter's lifetime | each item is followed as a view of everything the call was given (writable only where that is), and a later call through the iterator ends it | use each item before taking the next |
| writing through the item in `filter`, `find`, `max_by`'s closures (`**x = 0`), slicing it writably (`(**x)[..]`, `(**x).iter_mut()`), or copying it out (`let p = *x`); `(**x).cmp(*y)` | they get a view of the item, to read in place, as Rust's `&&mut T` | read what you need in place: a `Copy` value (`let a = **x; let b = **y; a.cmp(&b)`), a field (`(**x).len`); write in the `for` loop or a `map` |
| an iterator of yours that gives writable views (`impl Iterator for Evens { type Item = *i64; .. }`) through an adapter | its `next` could invalidate an item it gave earlier, which klc's generic code can't see | loop over it in concrete code (`while let Some(x) = it.next()`) |
| `extend` with `v.iter().copied()` | `extend` isn't one of the library's templates that take views | `for x in v.iter() { w.push(*x); }` |
| an iterator of views coerced to `*dyn Iterator` | a trait object's type can't say what it views | use it where it is made, or write the function for the sequence (`fn f(xs: []const i64)`) |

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
  beside an owner (Rust's adapters may be, with their lifetimes); `map`'s,
  `filter_map`'s, `map_while`'s and `scan`'s types read with one argument
  more than Rust's (`iter.Map<I, F, B>`, `B` the closure's result).
  No `try_fold`, `try_for_each` (no `Try` trait), `flatten`, `cmp_by`,
  `eq_by`, `is_sorted_by`. A program's own trait's `map` on its iterator is
  called where Rust would report the call ambiguous: `Iterator`'s methods
  that take a function are found after every trait's (E's `collect`,
  `rev` and the vector's methods too). No `cycle`, `fuse`, `by_ref` (`for x
  in &it` is it); `iter()` reaches klc's adapters only (above); no `IntoIterator` (`for
  x in coll` takes an iterator, a range or a built-in sequence). Counts and
  indexes are `i64`, and `take(n)`, `skip(n)` with `n <= 0` take or skip
  nothing where Rust's `usize` can't be negative. An iterator is never
  `Copy` (Rust's ranges aren't either; Kl's are, and stay plain data).
  `peek()` gives an `Option<*const T>`. An integer literal doesn't take its
  type from a `sum()` after it: `let t: u8 = (1..=5).sum();` is a range of
  `i64`s, so write the range's ends as `u8`s. An `f64` sum starts from
  -0.0, as Rust's: the sum of nothing is `-0`.
- **`collect` and `rev`** (milestone E) refuse these, which Rust accepts, each
  with a help in its message:
  - `ExactSizeIterator`, `size_hint` and `len()` of iterators are missing, so
    `rev()` after `enumerate`, `zip`, `take`, `skip` or `step_by` is
    refused (Rust accepts it over `into_iter()`; an `i64` range isn't
    `ExactSizeIterator` in Rust either), there is no `rposition`, and
    `collect` has no capacity hint. `flat_map` has no `next_back`.
  - `collect` into a `box []T`, a `()` (a `Result<(), E>`) or a tuple; into a
    `String` from `str`s or `char`s (Kl has neither as items).
  - An integer-literal range doesn't take the target's item type:
    `let v: [dyn]u8 = (0..5).collect();` is refused (the range is of
    `i64`s), where Rust infers `u8`.
  - There is no `Vec<_>`: Kl has no `_` in types, so the target is written
    out. There is no inference from a later use (`let v = it.collect();
    takes(v);`).
  - A `from_iter` of yours that keeps its iterator (in a struct with a
    `Drop`, a `box` or an array) can't be given an adapter holding a view
    closure, nor be used in an `Option` or `Result` target. A generic
    function that collects into `Option<C>` or `Result<C, E>` with a
    type parameter `C` (or hands an adapter holding a view closure to
    `collect` into a type parameter `B`) is refused if *any* `from_iter`
    of the program keeps its iterator, where Rust has no such limit; the
    error is in the generic function and names that `impl`.
  - An `impl FromIterator<Mine> for [dyn]T` overlaps klc's, and is refused.
  - `DoubleEndedIterator.rev(it)` is the full name of `rev` (a program's own
    `rev` keeps its meaning).
  - `chain` drops a used-up side with the chain, where Rust drops it at its
    first `None`.

  Kl accepts these, which Rust refuses: `partition` and `unzip` with no type
  written for the result (they always give two `[dyn]`s), and `let v:
  [dyn]i64 = it.collect()?;` when the items' error type is the
  function's.
