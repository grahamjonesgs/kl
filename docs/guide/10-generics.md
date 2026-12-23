# 10. Generics

A function, struct or enum can take *type parameters*: `fn max<T>`,
`struct Stack<T>`, `enum Tree<T>`. Each use gives them types, `max(3, 4)`
makes `T` an `i64`, and klc compiles a copy of the code for each list of
types it is used with (an *instance*), as if you had written each by hand.
`Option<T>` and `Result<T, E>` (chapter 9) are generic in this way; this
chapter is about your own.

A generic body is checked once, where it is written, against what its
type parameters' *bounds* allow (`T: PartialOrd + Copy`), so that every
type a caller gives works: an error is never a caller's surprise. This is
Rust's model, with Rust's names for the bounds, which are *traits*: the
eight below are the prelude's, and chapter 11 writes your own.

## Generic functions

```kl
/// The larger of two values.
fn max<T: PartialOrd + Copy>(a: T, b: T) -> T {
    if b > a { b } else { a }
}

/// The index of the first element equal to `x`.
fn find<T: PartialEq>(xs: []const T, x: *const T) -> Option<i64> {
    for i in 0..xs.len {
        if xs[i] == *x {
            return Some(i);
        }
    }
    None
}

fn main() {
    print(max(3, 4), " ", max(2.5, 1.5), " ", max.<u8>(200, 100), "\n");
    let xs = [4, 5, 6];
    let six = 6;
    print(find(xs[..], &six), "\n");
}
```
```text output
4 2.5 200
Some(2)
```

`<T: PartialOrd + Copy>` declares the type parameter `T` and its bounds:
`max` may compare two `T`s with `>` (`PartialOrd`) and use a `T` twice
(`Copy`). `max(3, 4)` is `max<i64>`, `max(2.5, 1.5)` `max<f64>`: two
instances. `max.<u8>(200, 100)` names the type argument (Rust writes
`max::<u8>`; Kl writes Rust's `::` as `.`).

### Where the type arguments come from

A call finds the type arguments it isn't given from its arguments, then
from the type the result must have, then from the arguments that need a
type to be told (a literal, `None`, `Stack.new()`), so their order
doesn't matter:

```kl
fn max<T: PartialOrd + Copy>(a: T, b: T) -> T {
    if b > a { b } else { a }
}

fn none<T>() -> Option<T> {
    None
}

fn main() {
    let x: u8 = 250;
    print(max(x, 1), " ", max(1, x), "\n"); // the literal is a u8 either way
    let o: Option<bool> = none();          // T from the type expected
    let f: fn(i64, i64) -> i64 = max;      // and for a function value
    print(o, " ", f(1, 9), "\n");
}
```
```text output
250 250
None 9
```

When nothing says which type a parameter is, klc asks for it:

```kl fail
fn none<T>() -> Option<T> {
    None
}

fn main() {
    let o = none();
}
```
```text error
can't infer `T` for `none`
give them: `.<TYPE>` after the name
```

## Bounds

A body may do with a `T` only what its bounds allow:

| Bound | Lets the body, on a `T` | Which types have it |
|---|---|---|
| `Copy` | use a value and keep it (assignment, passing and returning copy; `xs[i]` and `*p` read by value; `for x in xs`; `[x; n]`) | those that own no memory and have no `Drop` (chapter 11) |
| `Clone` | `clone(x)` | all but views, types holding an `os.File`, and types with a `Drop` but no `impl Clone` of their own, or holding one (chapter 11) |
| `PartialEq` | `==`, `!=` | all but types holding a union, and raw slices outside `unsafe` |
| `Eq` | (nothing more: `==` is an equivalence) | `PartialEq` without f64 |
| `PartialOrd` | `<`, `<=`, `>`, `>=` | integers, `bool`, f64, strings and sequences of integers, and structs and enums that `derive` it or implement it (chapter 11) |
| `Ord` | (nothing more: the order is total) | `PartialOrd` without f64 |
| `Debug` | print it inside a value, `assert_eq` | every type |
| `Display` | `print(x)`, `format(x)`, `append(&s, x)` | every type |

These are the *prelude's traits*, which every file sees: a bound is a
trait, and your own types can have them (chapter 11: `impl PartialEq`,
`#[derive(PartialOrd, Ord)]`, `impl Display`). `Copy` implies `Clone`,
`Eq` and `PartialOrd` imply `PartialEq`, and `Ord` implies both `Eq` and
`PartialOrd`. Which types have a bound isn't
a list kept apart: it is the operation's own check, the one that checks
`a == b` on two values of a type written out. The built-ins page of `klc
doc` describes each bound.

An operation the bounds don't allow is an error at the operation, and the
editor's quick fix adds the bound:

```kl fail
fn count<T>(xs: []const T, x: *const T) -> i64 {
    var n = 0;
    for i in 0..xs.len {
        if xs[i] == *x {
            n += 1;
        }
    }
    n
}

fn main() {}
```
```text error
`==` on two values of type `T` needs `T: PartialEq`
add the bound: `fn count<T: PartialEq>`
```

A call whose types lack a bound is an error at the call, with the
reason:

```kl fail
fn sorted<T: Ord + Copy>(xs: []const T) -> bool {
    for i in 1..xs.len {
        if xs[i] < xs[i - 1] {
            return false;
        }
    }
    true
}

fn main() {
    print(sorted([1.5, 0.5][..]), "\n");
}
```
```text error
`f64` isn't `Ord`, which `sorted` needs of `T`
an f64 may be NaN, which isn't ordered against anything: f64 is `PartialOrd` only
```

Where Kl's meanings differ from Rust's: every type is `Display` (Kl
prints any value, chapter 5); `==` on a `box T` compares addresses, as on
any pointer (Rust's `Box` compares contents); and `Copy` is structural: a
type copies when it owns no memory and has no `Drop` (chapter 11), with
nothing to declare.

### `where` clauses

Bounds may also follow the signature, in Rust's layout: `where`, then each
bound on its own line, then the body's `{` on a line of its own. It means
what the same bounds in the angle brackets mean, and reads better when
there are several:

```kl
fn largest<T>(xs: []const T) -> T
where
    T: PartialOrd + Copy,
{
    var best = xs[0];
    for i in 1..xs.len {
        if xs[i] > best {
            best = xs[i];
        }
    }
    best
}

struct Pair<T> { a: T, b: T }

impl<T> Pair<T>
where
    T: PartialOrd + Copy,
{
    fn bigger(self) -> T {
        if self.a > self.b { self.a } else { self.b }
    }
}

fn main() {
    print(largest([3, 9, 4][..]), " ", Pair { a: 2.5, b: 1.5 }.bigger(), "\n");
}
```
```text output
9 2.5
```

A `where` goes on a function, a method or an `impl`, and each bound is
`TYPE: BOUNDS` with the type either a parameter or another type that holds
one (`where i32: ops.Mul<T>`, chapter 12); chapter 11 adds the bounds on an
associated type of a parameter (`where I.Item: Ord`), and chapter 12 the
iterators that generic code takes most often (`fn total<I: Iterator<Item =
i64>>(it: I)`, `largest<I>(it: I) -> Option<I.Item>`). A method's `where` on
such an associated type of its `impl`'s parameter is the method's alone;
on the `impl`'s parameter itself (`where T: Ord` in `impl<T> W<T>`) it is
the whole `impl`'s, so every method of a `W<f64>` would need `f64: Ord`
(Rust's is the method's alone): put such methods in an `impl` of their own,
`impl<T: Ord> W<T> { ... }`, beside `impl<T> W<T> { ... }`. There is none on a
struct or an enum: their parameters take no bounds, the function or `impl`
that needs one says so.

```kl fail
struct Pair<T>
where
    T: Copy,
{
    a: T,
}

fn main() {}
```
```text error
a struct has no `where` clause
```

## Generic structs and their methods

```kl
struct Stack<T> {
    items: [dyn]T,
}

impl<T> Stack<T> {
    fn new() -> Self {
        Stack { items: [] }
    }

    fn push(var self, x: T) {
        append(&self.items, x);
    }

    fn len(self) -> i64 {
        self.items.len
    }
}

impl<T: PartialOrd + Copy> Stack<T> {
    /// The largest value: only for a `T` that orders and copies.
    fn largest(self) -> Option<T> {
        if self.items.len == 0 {
            return None;
        }
        var best = self.items[0];
        for x in self.items {
            if x > best {
                best = x;
            }
        }
        Some(best)
    }
}

fn main() {
    var s = Stack.<i64>.new();
    s.push(5);
    s.push(9);
    var w: Stack<u8> = Stack.new();
    w.push(1);
    print(s.len(), " ", s.largest(), " ", s, " ", w, "\n");
}
```
```text output
2 Some(9) Stack { items: [5, 9] } Stack { items: [1] }
```

`Stack<i64>` and `Stack<u8>` are two types, instances of the generic
struct `Stack`. An `impl` of a generic type is written for all of it,
`impl<T> Stack<T>` (never `impl Stack<i64>`), and may have bounds of its
own: `largest` exists only on a `Stack` whose `T` has `PartialOrd` and
`Copy` (calling it on a `Stack<String>` is an error at the call). Inside,
`Self` is `Stack<T>`: `Self.new()`, `Self { items: [] }`. A struct's type
parameters take no bounds; the `impl` or function that needs an operation
says so. A method may have type parameters of its own, after the
`impl`'s: `fn map<U>(self: Self, f: fn(T) -> U) -> Stack<U>`.

A struct's type parameter may be unused by its fields, as a label: `struct
Idx<T> { i: i64 }` is an index into a table of `T`s that can't be
mistaken for an index into a table of something else.

## Generic enums

```kl
enum Tree<T> {
    Leaf,
    Node(box Tree<T>, T, box Tree<T>),
}

fn size<T>(t: *const Tree<T>) -> i64 {
    match *t {
        Tree.Leaf => 0,
        Tree.Node(l, _, r) => size(l) + 1 + size(r),
    }
}

fn main() {
    let t: Tree<i64> = Tree.Node(alloc(Tree<i64>), 7, alloc(Tree<i64>));
    print(size(&t), " ", t, "\n");
}
```
```text output
1 Tree.Node(Tree.Leaf, 7, Tree.Leaf)
```

A variant takes its type arguments from its values or from the type
expected (`let l: Tree<i64> = Tree.Leaf`), or written: `Tree.<i64>.Leaf`.
Patterns name the variants as usual (`Tree.Node(l, _, r)`), whatever the
instance.

## What a `T` is, and what it owns

A type argument may be a read-only view (`str`, `*const T`, `[]const T`,
a view struct): klc checks each instance made for one as if you had
written the function for that type, and the result views what the
arguments at `T`'s positions view:

```kl
fn first<T: Copy>(a: T, b: T) -> T {
    a
}

fn main() {
    let s = format("hello");
    let w = first(s[0..2], "b");
    print(w, " ", first("a", "b"), "\n");
}
```
```text output
he a
```

Your generic structs and enums take them too: `Pair<str>` is then a view
struct (chapter 6), as if declared `struct Pair<'a>`, and a generic
function that stores a `T` through a writable parameter keeps its caller's
views alive as Rust does:

```kl
struct L<'a> { s: str }
fn put<T>(v: *[dyn]T, x: T) { v.push(x); }

fn main() {
    let s = format("ab");
    var all: [dyn]L = [];
    put(&all, L { s: s[..] });
    print(all[0].s, "\n");
}
```
```text output
ab
```

An error in such an instance points into the generic body, with notes
saying where the instance was made. Still refused: a `str` given to a
`T` that the body keeps in a `[dyn]T` (its `str`s are static storage), a
closure in the body capturing the view, a recursive type of yours given
one (`List<str>` with `next: Option<box List<T>>`, a tree with `kids:
[dyn]Tree<T>`: "holds itself ... and holds views"), and a writable view
(`*T`, `[]T`) as a type argument (a later step); nor can `()` be one:

```kl fail
fn first<T: Copy>(a: T, b: T) -> T {
    a
}

fn main() {
    var n = 1;
    var m = 2;
    let w = first(&n, &m);
}
```
```text error
`*i64` holds a writable view: it can't be a type argument yet
```

And a `T` that a method returns through a writable view of your generic
type (`fn next(var self) -> Option<T>`, `fn bump(w: *Wrap<T>) -> T`)
stays tied to that receiver for now: calling it again while you hold the
first result, or keeping a `for` loop's items over your own generic
iterator past the loop, is refused where Rust accepts it. Copy the items
out (`to_string`, an index), or write the iterator for the concrete type.

A few more shapes are refused for now where Rust accepts them, each with
a "not yet" or the concrete rule's text:
- `iter_mut()` over elements that hold views (`xs.iter_mut()` with `xs:
  []T` at `T = str`) inside a generic function of yours given a plain
  view: writable views through your generic code are a later step;
- an adapter of klc's whose function gets a view of each item (`filter`,
  `find`, `position`) over a plain view, inside a generic function of
  yours given one;
- such a function as a function value when it may store through a
  parameter (`fn set<T>(p: *T, v: T)`);
- a store through a view nested in a parameter by value (`p: (*T, i64)`,
  `Option<*T>`), as in code written for the type;
- a call's result stored back into the place its argument views
  (`self.s = id(self.s)`);
- a generic struct of yours with a lifetime of its own beside `T`
  (`struct H<'a, T> { d: str, x: T }`) given a view;
- a `[dyn]` of your generic type holding a `str` (`[dyn]Wrap<str>`);
- a `where` clause whose left side isn't a type parameter (`where
  Wrap<A>: Conv<B>`): it doesn't tie `A` and `B` together.

Views *of* a parameter are fine too, as `find`'s `[]const T` and
`*const T` above.

Without `Copy`, a `T` is treated as an owner (chapter 6): using it by
value moves it, a moved `T` can't be used again, and it can't be moved
out of an element or a view (`take(&xs[i])`, `swap` and views are the
ways, as for a String). A body knows nothing else of a `T`: no fields, no
methods, no `match` on it, no `as`, no `free` (`free` is shallow, and a
`T` may own nothing; a `T` is dropped instead, as below).

So a generic container of owners moves them in and out, and the caller,
who knows the type, gets them back; the ones left in the container are
dropped with it:

```kl flags="--leak-check"
struct Stack<T> {
    items: [dyn]T,
}

impl<T> Stack<T> {
    fn push(var self, x: T) {
        append(&self.items, x);
    }

    /// The top value, moved out, if there is one.
    fn pop(var self) -> Option<T> {
        let n = self.items.len;
        if n == 0 {
            return None;
        }
        let top = take(&self.items[n - 1]);
        var rest: [dyn]T = [];
        for i in 0..n - 1 {
            append(&rest, take(&self.items[i]));
        }
        self.items = rest;            // the old array holds only empty values
        Some(top)
    }
}

fn main() {
    var s: Stack<String> = Stack { items: [] };
    s.push(format("one"));
    s.push(format("two"));
    while let Some(w) = s.pop() {
        print(w, "\n");
    }
}
```
```text output
two
one
```
```text stderr
leak check: 0 allocations outstanding
```

A generic body drops a `T` it hasn't moved where its scope ends, as any
owner is dropped (chapter 6): each instance drops what its type needs, so
`pick<String>` drops the String it doesn't return, and `pick<i64>` has
no code for it at all:

```kl
fn pick<T>(a: T, b: T, first: bool) -> T {
    if first { a } else { b }
}

fn main() {
    print(pick(1, 2, true), "\n");
    print(pick(format("a"), format("b"), false), "\n");
}
```
```text output
1
b
```

Assigning to a place drops its old value, in generic code as anywhere:
`p.a = v;` (or `xs[i] = v;`) drops the `T` it replaces; `let old =
take(&p.a); p.a = v;` keeps it in `old` instead. A `free` of a `box T`
warns, unless its value was moved out or taken first: `free` is shallow,
so it frees the box, not the `T` in it (`drop` frees both). A `free` of a
`[dyn]T` isn't warned of, and frees the array without its elements (a
leak for an instance whose `T` owns memory): don't `free` one, let it be
dropped, or `drop(xs)`.

## Functions that take closures

A bound of the `Fn` family (chapter 7) says what a function may do with a
closure, and gives the closure its parameter types:

```kl
/// Calls `f` with each index below `n`: it only calls it.
fn each<F: FnMut(i64)>(n: i64, f: F) {
    var f = f;
    for i in 0..n {
        f(i);
    }
}

/// `R` is only a result: it may be `()`.
fn with_log<R, F: FnOnce() -> R>(what: str, f: F) -> R {
    print("start ", what, "\n");
    let r = f();
    print("end ", what, "\n");
    r
}

fn main() {
    var total = 0;
    each(4, |i| total += i);
    with_log("sum", || print(total, "\n"));
    let twice = with_log("twice", || total * 2);
    print(twice, "\n");
}
```
```text output
start sum
6
end sum
start twice
end twice
12
```

A `T` may be stored, so no view is a type argument. But `|i| total += i`
holds a view of `total`, and `each` takes it: klc works out, for each
`Fn`-bounded parameter, whether the function only calls it, binds it to
locals, passes it on (by value, by `&f` to a `*G` parameter, or in a
closure) to functions that do the same, or leaves it to be dropped. Such a
parameter is *call-only*, and it may be given a view closure; one the
function keeps (in a struct, a `[dyn]` array, `Some(f)`, its result, with
`alloc(F)` or `size_of(F)`) may not, and the error names what keeps it.
Likewise a result parameter (`R`) that the function only passes on as a
result may be `()`, for a closure that returns nothing. Both are inferred,
not written (as Rust's signatures say nothing of them); hover and `klc
doc` show them. A trait's method decides for its `impl`s, which must keep
its promise.

A recursive function passes its closure on by view: take `f: *F` and pass
`f` itself to each recursive call (`*F` has `FnMut` when `F` does), from a
helper that takes `F` and calls it once with `&f`; passing `&f` of an `F`
parameter to itself would make an ever bigger type.

### Type parameters that admit views

A function that keeps its `F` may still take a view closure, or a value
holding one (an iterator adapter, a `Button<F>` of appendix A), when it
does nothing with its values but move them, call them, view them and
return them: bind them to locals, give them to functions and struct
literals that do the same, put them in a tuple or `Option`, capture them,
write them through a view into a place of the same type. Such a parameter
*admits views*; the verdict is inferred, as call-only is, for every type
parameter: a function's, an `impl`'s, a struct's or enum's (from its
fields and every `impl` for it), a trait's `Self`. The adapters and
`Iterator`'s methods admit views, so do user consumers like this one:

```kl
fn count_big<I: Iterator<Item = i64>>(it: I, lim: i64) -> i64 {
    var n = 0;
    for x in it {
        if x > lim {
            n += 1;
        }
    }
    n
}

fn first_of<A, B>(a: A, b: B) -> A {
    a
}

fn main() {
    let off = format("a");
    var q = 2;
    let m = first_of((0..5).map(|x| x + off.len), (0..3).map(|x| x + q));
    q = 5;                      // the result holds `a`'s loans only
    print(count_big(m, 2), " ", q, "\n");
}
```
```text output
3 5
```

A parameter doesn't admit views when its values may outlive the call
other than in the result, or be made from nothing: `alloc(T)`, `box T`,
`[dyn]T`, `[N]T`, `take`, `clone`, `==`, `print`, `size_of(T)`, a function
value naming `T`, giving it to a parameter that doesn't admit views, an
associated type's value (`type Item = T`: an iterator's items can't be
views yet), a struct with a `Drop`. The error names the first such use:

```kl fail
fn keep<T>(x: T) -> [dyn]T {
    var v: [dyn]T = [];
    append(&v, x);
    v
}

fn main() {
    var scale = 2;
    let a = keep((0..4).map(|x| x * scale));
}
```
```text error
error: `keep` keeps its `T`, so the iterator given for it can't hold a view
```

A call's result that is a view only through its type arguments (`map`'s
`iter.Map<Self, F, B>`) carries the loans that the arguments sharing a
type parameter with it hold, read through an `impl`'s header for a trait's
method. Hover on a type parameter says whether it admits views, and `klc
doc` lists a function's "View parameters". Only views held inside
closures pass through type arguments; a `str`, `*T` or slice keeps the
rule above.

## Option, Result, and the size of a `T`

`Option<T>` and `Result<T, E>` work in generic code as anywhere: `?`, `if
let`, `let ... else` and the methods. `unwrap` and `expect` of a
`Result<T, E>` print the error, so they need `E: Debug`.

`size_of(T)`, `align_of(T)` and `offset_of(Pair<T, u8>, b)` are constants
of each instance. An array's length can't depend on a type parameter (Kl
has no const generics).

## How it is compiled

klc compiles an instance for each list of type arguments the program
uses, the generic body with the types filled in: `max<i64>` and `max<u8>`
are two functions, with the code each would have written by hand, and a
generic function no one calls costs nothing. The instances' names show
their arguments: `max<i64>`, `Stack<i64>.push`, `coll.Stack<geo.Point>`,
in messages and in the debugger (`b max<i64>` sets a breakpoint there; a
breakpoint on a line of a generic body stops in every instance that has
code on that line, chapter 22).

A function that calls itself with ever bigger type arguments would need
infinitely many instances, and is refused where it is written:

```kl fail
fn deeper<T>(x: T, n: i64) {
    if n > 0 {
        deeper.<[1]T>([x], n - 1);
    }
}

fn main() {}
```
```text error
`deeper` gives `T` the type `[1]T` on a path that comes back to it
```

The same holds when the cycle runs through an `impl` of yours: a call of
its method, or an operation that runs it (`==`, `<`, `clone`, `drop`,
printing) on a type holding a parameter, when that `impl` calls back with
a bigger type (an `eq` that compares a `Wrap<Wrap<T>>`). The error is at
the operation: `` `==` gives `T` the type `Wrap<T>` on a path that comes
back to it ``. A method call on a value of a parameter's type may reach any
`impl` of the trait, so the check doesn't follow it (an adapter holding
other adapters would look endless). What the check doesn't see, growth
through such a call or through an associated type (chapter 12), is stopped
as klc makes the instances: an error when a type argument nests 32 deep,
when a chain of calls holds 128 instances of one function in recursion
whose types change (Rust's recursion limit, which counts per function as
well), or when such recursion would cost more than 400,000 cost units (its
expressions, plus 8 per instance: a size limit on what klc compiles), with
the chain of calls; klc then stops. (Any number of instances made without
recursion is never counted, nor is one pass round a cycle, however wide;
only a chain that comes back to a function with other type arguments is.)
An automatic drop is not checked here: a `Drop` that drops ever bigger
values is stopped by these limits if it is ever run (an explicit `drop(x)`
is checked as an operation is), and one never run costs nothing.

## Trait objects in generic code

A `box dyn Tr` and a `*dyn Tr` (chapter 11) are ordinary types for a type
parameter (`Option<box dyn Shape>`, `Holder<box dyn Shape>`), and a
generic body may make one of its `T` (`box x` as a `box dyn Shape` with
`x: T` and `T: Shape`: one table per instance). But `dyn Shape` itself is
never a type argument (it has no size), and a `box dyn Shape` isn't a
`Shape`: a function that takes any shape at run time takes `*const dyn
Shape`, and is compiled once. A `*dyn` is a plain view, so it is no type
argument of a parameter the function keeps; a closure that copies it is
(`(0..3).map(|x| d(x))`). A `*dyn FnMut(..)` or `*const dyn Fn(..)` is
given for a parameter the function only calls, as a view closure is
(`run(d)` with `fn run<F: FnMut(i64)>(f: F)`). A trait object's arguments are unified as any
type's (`fn feed<T>(s: *dyn Sink<T>, x: T)` learns `T` from `s`), but the
conversion to a trait object never infers a type parameter.

## Not yet

- Traits of your own and bounds naming them are chapter 11's (generic
  traits, chapter 12's operators, conversions and iterators too). The eight
  bounds' names stay the prelude's: no type or trait of yours may be called
  `Copy` or `Ord` ("is the name of a bound").
- Default type arguments (on a trait they are there, chapter 11), const
  generics (`[N]T` with a parameter `N`), generic constants (a top-level
  `let` with type parameters; a trait's associated constant is the way,
  chapter 11), `where` on a struct or enum.
- `extern fn` and `export fn` can't be generic (C knows nothing of type
  parameters; export a wrapper for each type), nor `main` or a `test fn`.
- A `str` type argument (a table of string literals): planned.
- A generic union, or a generic struct with bitfields or `#[repr(...)]`.
- `for` over a `Range<T>` of a type parameter (no bound promises an
  integer type).
