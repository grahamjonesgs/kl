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
    free(s.items);
    free(w.items);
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
    var t: Tree<i64> = Tree.Node(alloc(Tree<i64>), 7, alloc(Tree<i64>));
    print(size(&t), " ", t, "\n");
    match take(&t) {
        Tree.Node(l, _, r) => {
            free(l);
            free(r);
        }
        Tree.Leaf => {}
    }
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

A type parameter stands for a type that can be stored: a body may put its
`T` in a field, an array, a `box`. So a view (`str`, `*T`, `[]T`) can't be
a type argument (chapter 6: views live only in parameters, locals and
temporaries), nor `()`:

```kl fail
fn first<T: Copy>(a: T, b: T) -> T {
    a
}

fn main() {
    let w = first("a", "b");
}
```
```text error
`str` is a view, and a type parameter stands for a type that can be stored
use `String`, or write the function for `str`
```

Views *of* a parameter are fine, as `find`'s `[]const T` and `*const T`
above.

Without `Copy`, a `T` is treated as an owner (chapter 6): using it by
value moves it, a moved `T` can't be used again, and it can't be moved
out of an element or a view (`take(&xs[i])`, `swap` and views are the
ways, as for a String). A body knows nothing else of a `T`: no fields, no
methods, no `match` on it, no `as`, no `free` (`free` is shallow, and a
`T` may own nothing; the code that knows the type frees what it owns).

So a generic container of owners moves them in and out, and the caller,
who knows the type, frees them:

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
        free(take(&self.items));
        self.items = rest;
        Some(top)
    }
}

fn main() {
    var s: Stack<String> = Stack { items: [] };
    s.push(format("one"));
    s.push(format("two"));
    while let Some(w) = s.pop() {
        print(w, "\n");
        free(w);
    }
    free(s.items);
}
```
```text output
two
one
```
```text stderr
leak check: 0 allocations outstanding
```

A generic body that drops a `T` it hasn't moved would leak it for an
owner, and it can't `free` it; klc warns:

```kl
fn pick<T>(a: T, b: T, first: bool) -> T {
    if first { a } else { b }
}

fn main() {
    print(pick(1, 2, true), "\n");
}
```
```text output
1
```
```text warning
`b` (a `T`) is dropped here without being moved
`T` isn't `Copy`, so for a `T` that owns memory (a String, a `[dyn]` array) this leaks
`drop(x)` frees a value and everything it owns
```

Give it back to the caller instead, `drop` it (the warning's help line:
`drop(x)` frees a value and everything it owns, chapter 6; it is given
only where `drop` is the prelude's, not in a module with its own), or require
`T: Copy` (the warning's quick fixes add it, or `drop(b);` there). `take` leaves the empty value, so
`let old = take(&p.a); p.a = v;` replaces a value without a warning, for an element too, at a constant
index or at a local index not written in between
(`let old = take(&xs[i]); xs[i] = v;`). A
`free` of a `box T` warns too, unless its value was moved out or taken
first: `free` is shallow, so it frees the box, not the `T` in it. (An
array of `T`s isn't warned of: empty it with `take`, element by element,
as `pop` above does, and give the elements back.)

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
code on that line, chapter 21).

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
back to it ``.

## Not yet

- Traits of your own and bounds naming them are chapter 11's. The eight
  bounds' names stay the prelude's: no type or trait of yours may be called
  `Copy` or `Ord` ("is the name of a bound").
- `where` clauses, default type arguments, const generics (`[N]T` with a
  parameter `N`), generic constants.
- `extern fn` and `export fn` can't be generic (C knows nothing of type
  parameters; export a wrapper for each type), nor `main` or a `test fn`.
- A `str` type argument (a table of string literals): planned.
- A generic union, or a generic struct with bitfields or `#[repr(...)]`.
- `for` over a `Range<T>` of a type parameter (no bound promises an
  integer type).
