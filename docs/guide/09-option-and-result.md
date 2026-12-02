# 9. Option and Result

A value that may be missing, and an operation that may fail, are so common
that Kl has two enums for them built in:

- `Option<T>` is `Some(x)`, a `T`, or `None`;
- `Result<T, E>` is `Ok(x)`, a `T`, or `Err(e)`, an `E` saying what went
  wrong.

They are tagged unions like chapter 7's, with `match`, exhaustiveness and
`==`, but generic: `Option<i64>`, `Option<String>` and `Option<*const
Point>` are three types. Their variants are written bare, as in Rust:
`Some(3)`, not `Option.Some(3)`. They work in generic code too (the chapter
on generics), where `Option<T>` is an `Option` of a type parameter;
`unwrap` and `expect` of a `Result<T, E>` print the error, so they need
`E: Debug` there.

## `Option`: a value or none

```kl
/// The index of the first `want` in `xs`, if it is there.
fn find(xs: []const i64, want: i64) -> Option<i64> {
    for i in 0..xs.len {
        if xs[i] == want {
            return Some(i);
        }
    }
    None
}

fn main() {
    let xs = [3, 5, 7];
    match find(xs[..], 5) {
        Some(i) => print("5 is at ", i, "\n"),
        None => print("no 5\n"),
    }
    let missing = find(xs[..], 4);
    print(missing.is_none(), " ", missing == None, " ", find(xs[..], 7) == Some(2), "\n");
    print(find(xs[..], 7), " ", missing, "\n");
}
```
```text output
5 is at 1
true true true
Some(2) None
```

`print` shows an `Option` or a `Result` as it is written: `Some(2)`,
`None`, `Ok(())`, `Err(High)`.

Where C would return -1 (and hope the caller checks), `find` says in its
type that there may be no answer, and the caller can't use the index
without deciding what `None` means: `match` must cover both.

### Where the type comes from

`Some(5)` is an `Option<i64>`: the value gives the type (a literal's
type comes from the context first, as for any literal: next to an
`o: Option<u8>`, `Some(5) == o` compares `Option<u8>`s). `None` gives
nothing, so it takes its type from where it is used: a variable's declared
type, a parameter, the function's result (`return None`, or the body's
value), a struct's field, the other branch of an `if` or `match`, the other
side of `==`. `Ok(x)` and `Err(e)` need the context too, since each gives
only one of a `Result`'s two types.

```kl
fn half(n: i64) -> Option<i64> {
    if n % 2 == 0 { Some(n / 2) } else { None }
}

fn main() {
    let a: Option<i64> = None;                  // the declared type
    let b = if a.is_some() { None } else { Some(9) };   // the other branch
    print(half(10) == Some(5), " ", b == Some(9), "\n");
}
```
```text output
true true
```

Without a context it is an error:

```kl fail
fn main() {
    let nothing = None;
}
```
```text error
error: can't tell which `Option` type `None` is here
help: give the variable a type: `let x: Option<i64> = None;`
```

### The methods

| Method | Gives |
|---|---|
| `o.is_some()`, `o.is_none()` | bool |
| `o.unwrap()` | the value in `Some`; panics on `None` |
| `o.expect("message")` | the value in `Some`; panics with the message on `None` |
| `o.unwrap_or(default)` | the value in `Some`, else `default` (evaluated only then) |

`is_some` and `is_none` take the receiver as `self` (they only look); the
other three as `self: Self` (chapter 8): they take the value, which for an
owner is a move of the value out of it (below: after `o.unwrap()`, `o`'s
value is gone but `o.is_some()` still reads its tag). A panic says where:

```kl exit=101
fn main() {
    let names = ["ada", "alan"];
    let o: Option<str> = if names.len > 2 { Some(names[2]) } else { None };
    print(o.unwrap_or("nobody"), "\n");
    print(o.unwrap(), "\n");
}
```
```text output
nobody
```
```text stderr
called `unwrap` on `None`
```

**Unlike Rust, `unwrap_or`'s default is evaluated only when it is
needed**, on `None` (or an `Err`): `o.unwrap_or(f())` doesn't call `f`
when `o` is `Some`. A default String would otherwise be made and dropped
for nothing. It works as Rust's `unwrap_or_else` does, without the
closure.

### Methods that take a function

The rest of Rust's methods take a function, usually a closure (chapter 7):
each calls it only on the side that needs it, so it runs lazily, as
Rust's. They take the receiver by value (`self: Self`), as `unwrap` does:

| `Option<T>` | Gives |
|---|---|
| `o.map(f)` | `Some(f(x))`, or `None` |
| `o.and_then(f)` | `f(x)` (itself an `Option`), or `None` |
| `o.filter(p)` | `Some(x)` if `p(&x)`, else `None` |
| `o.map_or(d, f)`, `o.map_or_else(df, f)` | `f(x)`, or `d` (`df()`) on `None` |
| `o.or_else(f)` | `Some(x)`, or `f()` on `None` |
| `o.unwrap_or_else(f)` | `x`, or `f()` on `None` |
| `o.ok_or(e)`, `o.ok_or_else(f)` | `Ok(x)`, or `Err(e)` (`Err(f())`) |
| `o.is_some_and(f)`, `o.is_none_or(f)` | `f(x)`, or `false` (`true`) on `None` |

| `Result<T, E>` | Gives |
|---|---|
| `r.map(f)`, `r.map_err(f)` | `Ok(f(x))` or `Err(e)`; `Ok(x)` or `Err(f(e))` |
| `r.and_then(f)`, `r.or_else(f)` | `f(x)` or `Err(e)`; `Ok(x)` or `f(e)` |
| `r.map_or(d, f)`, `r.map_or_else(df, f)` | `f(x)`, or `d` (`df(e)`) on an `Err` |
| `r.unwrap_or_else(f)` | `x`, or `f(e)` |
| `r.is_ok_and(f)`, `r.is_err_and(f)` | `f(x)` or `false`; `f(e)` or `false` |
| `r.ok()`, `r.err()` | `Some(x)` or `None`; `Some(e)` or `None` (the other dropped) |

```kl
fn half(x: i64) -> Option<i64> {
    if x % 2 == 0 { Some(x / 2) } else { None }
}

fn main() {
    let names = ["ada", "alan", "grace"];
    let at: Option<i64> = Some(1);
    let len = at.map(|i| names[i].len);
    let none: Option<i64> = None;
    print(len, " ", Some(8).and_then(half).and_then(half), " ", none.map_or(0, |i| i + 1), "\n");
    var calls = 0;
    let v = Some(5).unwrap_or_else(|| {
        calls += 1;
        0
    });
    let r: Result<i64, str> = Some(3).ok_or("missing");
    print(v, " ", calls, " ", r.map(|x| x * 10), " ", r.is_ok_and(|x| x > 2), "\n");
}
```
```text output
Some(4) Some(2) 0
5 0 Ok(30) true
```

On an `Option<()>` or a `Result<(), E>` the function gets no value (Kl's
functions have no parameter of type `()`): `step(1).and_then(|| step(2))`,
or Rust's `|_|`.

The closure may hold views (it is called there and then): `names[i]`
above reads an array the closure views. `let v: u8 = None.unwrap_or_else(||
7);` and `let o: Option<u8> = Some(200).filter(|x| *x > 100);` give the
receiver the type the result needs, as Rust does; `map`'s result is the
closure's, so `let o: Option<u8> = Some(1).map(|x| x + 1);` is an error
(the receiver's `1` is an `i64`): give the receiver its type first (`let
s: Option<u8> = Some(1);`). A closure returning `Ok(..)` in one branch and
`Err(..)` in another needs its return type written (`|x| -> Result<i64,
i64> { ... }`), where Rust infers it.

**A closure can't give back a `str`** (chapter 7: no closure returns a
view), nor an `Option` or `Result` holding one, not even a literal: so
`o.unwrap_or_else(|| "none")` and an `and_then` whose closure returns a
`Result<i64, str>` are refused. Give a function instead, whose result may
be a view, or the method that takes a value:

```kl
fn check(x: i64) -> Result<i64, str> {
    if x > 2 { Ok(x) } else { Err("small") }
}

fn main() {
    let r: Result<i64, str> = Ok(3);
    let name: Option<str> = None;
    print(r.and_then(check), " ", name.unwrap_or("nobody"), " ", name.ok_or("missing"), "\n");
}
```
```text output
Ok(3) nobody Err("missing")
```

## `if let`, `while let` and `let ... else`

A `match` with one interesting arm is shorter as `if let`:

```kl
fn half(n: i64) -> Option<i64> {
    if n % 2 == 0 { Some(n / 2) } else { None }
}

fn main() {
    if let Some(h) = half(12) {
        print("half is ", h, "\n");
    }
    // An `else`, and `else if let`.
    for n in [7, 6] {
        if let Some(h) = half(n) {
            print(n, " -> ", h, "\n");
        } else if let Some(h) = half(n + 1) {
            print(n, " + 1 -> ", h, "\n");
        } else {
            print("odd\n");
        }
    }
    // Loop while the pattern matches.
    var n = 40;
    print("halves:");
    while let Some(h) = half(n) {
        print(" ", h);
        n = h;
    }
    print("\n");
}
```
```text output
half is 6
7 + 1 -> 4
6 -> 3
halves: 20 10 5
```

`let PATTERN = value else { ... };` binds the pattern's names for the rest
of the block, and runs the `else` block when the value doesn't match. The
`else` block must not finish (it ends with `return`, `break`, `continue` or
`panic`), since the names would have no value after it. It keeps the
normal path unindented:

```kl
use text;

fn sum(line: str) -> i64 {
    var words = text.split(' ');
    var total = 0;
    while let Some(w) = words.next_word(line) {
        let Ok(n) = text.parse_int(w) else {
            print("skipping ", w, "\n");
            continue;
        };
        total += n;
    }
    total
}

fn main() {
    print(sum("1 2 x 0x10"), "\n");
}
```
```text output
skipping x
19
```

With `var` (`var Some(n) = ... else { ... };`) the names are variables.

The patterns are `match`'s: `Some(x)`, `None`, `Ok(v)`, `Err(e)`, and any
enum's variants, so `if let Shape.Circle(r) = s` and `let Shape.Rect(w, h) =
s else { return 0; };` work too. A pattern that matches every value (`_`, a
name) is an error there: use `let`. Patterns don't nest yet: `Some(Some(x))`
or `Err(Fault.Low)` is an error; bind the value and `match` it inside.

## `Result` and `?`

`Result<T, E>` is for an operation that either gives a `T` or fails with an
`E`. The error type is anything: a C-like enum (which `print` shows by
name), a tagged union with details, a str, a String. `text.parse_int`
(chapter 13) returns a `Result<i64, text.ParseError>`.

`e?` takes the value out of an `Ok`, or returns the `Err` from the function
at once. It needs a function returning a `Result` with the same error type,
or one that converts from it with `From` (chapter 12), and on an `Option`, a function
returning an `Option` (`None` returns `None`). The function's deferred
statements run on the way out, as for any `return`:

```kl
enum Fault { Low, High }

fn check(n: i64) -> Result<i64, Fault> {
    if n < 0 { return Err(Fault.Low); }
    if n > 100 { return Err(Fault.High); }
    Ok(n)
}

fn sum3(a: i64, b: i64, c: i64) -> Result<i64, Fault> {
    defer print("(sum3 done) ");
    let x = check(a)?;
    let y = check(b)?;
    Ok(x + y + check(c)?)
}

fn main() {
    for t in [[1, 2, 3], [1, -2, 3], [1, 2, 300]] {
        match sum3(t[0], t[1], t[2]) {
            Ok(v) => print("ok ", v, "\n"),
            Err(e) => print("failed: ", e, "\n"),
        }
    }
    print(check(5).is_ok(), " ", check(-1).unwrap_or(0), " ", check(500) == Err(Fault.High), "\n");
}
```
```text output
(sum3 done) ok 6
(sum3 done) failed: Low
(sum3 done) failed: High
true 0 true
```

`Result`'s methods are `is_ok`, `is_err`, `unwrap` (panics on an `Err`,
saying so and printing the error: `called \`unwrap\` on an \`Err\` value:
High`), `unwrap_err` (the error; panics on an `Ok`, printing its value),
`expect` (its message, then `: ` and the error) and `unwrap_or`. When the error types differ and
nothing converts one into the other, `?` is an error that says so; `match`
the error and return one of the function's type (or, where one of the two
types is yours, write the `From` that converts it, chapter 12):

```kl fail
use text;

fn read(s: str) -> Result<i64, str> {
    let n = text.parse_int(s)?;
    Ok(n)
}

fn main() {}
```
```text error
error: `?` can't return this error: it is text.ParseError, but `read` returns Result<i64, str>, whose error is str
note: `?` converts an error only with `From`, and there is no `From<text.ParseError> for str`
```

```kl
use text;

fn read(s: str) -> Result<i64, str> {
    let n = match text.parse_int(s) {
        Ok(n) => n,
        Err(_) => return Err("not a number"),
    };
    Ok(n * 2)
}

fn main() {
    print(read("21").unwrap(), " ", read("x").unwrap_err(), "\n");
}
```
```text output
42 not a number
```

### Only failing: `Result<(), E>`

An operation that gives nothing back, but may fail, returns
`Result<(), E>`: `()` is the unit type, what a function without `-> R`
returns (chapter 4), and `Ok(())` says "done". `?` on one gives the `()`,
so it stands alone as a statement. A pattern matches the `()` as `Ok(())`
(or `Ok(_)`):

```kl
enum Fault { Full, Closed }

struct Tank { level: i64, open: bool }

fn fill(t: *Tank, n: i64) -> Result<(), Fault> {
    if !t.open { return Err(Fault.Closed); }
    if t.level + n > 100 { return Err(Fault.Full); }
    t.level += n;
    Ok(())
}

fn fill_twice(t: *Tank, n: i64) -> Result<(), Fault> {
    fill(t, n)?;
    fill(t, n)?;
    Ok(())
}

fn main() {
    var t = Tank { level: 0, open: true };
    match fill_twice(&t, 40) {
        Ok(()) => print("filled to ", t.level, "\n"),
        Err(e) => print("failed: ", e, "\n"),
    }
    print(fill_twice(&t, 40) == Err(Fault.Full), " ", t.level, "\n");
}
```
```text output
filled to 80
true 80
```

`main` itself may return `Result<(), E>`: an `Err` is printed and the
program exits with status 1 (chapter 14).

## What they own, and what they view

Chapter 6's rules carry over, decided by what the `Option` or `Result`
holds:

- **An `Option` of an owner is an owner.** `Option<String>` moves as a
  String does. `match`, `if let`, let-else, `?` and `unwrap` move the owner
  out of it (out of a local the function owns: through a view, an index or
  a global they bind a view of it instead, or are an error). `take(&o)`
  moves it out and leaves `None` behind, and `None` repeats (`[None; 8]`).
- **An `Option` of a view is a view.** `Option<*const T>` or `Option<str>`
  lives only in parameters, locals and temporaries: no field, element or
  global may be one, and nothing may point to one. A function returns one
  under the one-input rule, and what comes out of it views what the view
  in it did, so the borrow checker follows it through `match`, `?` and
  `unwrap`.
- A `Result` can't hold an owner and a view at once (it would be both).

```kl
/// A view of the largest element (it views what `xs` views).
fn largest(xs: []i64) -> Option<*i64> {
    if xs.len == 0 { return None; }
    var k = 0;
    for i in 1..xs.len {
        if xs[i] > xs[k] { k = i; }
    }
    Some(&xs[k])
}

fn label(n: i64) -> Option<String> {
    if n < 0 { return None; }
    var s: String = [];
    append(&s, "item ", n);
    Some(s)
}

fn main() {
    var xs: [dyn]i64 = [];
    append(&xs, 4, 9, 2);
    if let Some(p) = largest(xs[..]) {
        *p = 0;                         // writes through the view
    }
    print(xs[1], "\n");

    var o = label(3);
    if let Some(s) = take(&o) {         // `o` is `None` now
        print(s, " ", o.is_none(), "\n");
    }                                   // s is dropped here
}
```
```text output
0
item 3 true
```

The view in an `Option` keeps what it views from changing, as a view
does:

```kl fail
fn first(xs: []const i64) -> Option<*const i64> {
    if xs.len == 0 { return None; }
    Some(&xs[0])
}

fn main() {
    var xs: [dyn]i64 = [];
    append(&xs, 1);
    let f = first(xs[..]);
    append(&xs, 2);
    print(*f.unwrap(), "\n");
}
```
```text error
error: cannot append to `xs` while a read-only view of `xs[..]` is in use
```

`?` is a `return`, so it drops what the function holds in locals at that
point, like any early return (chapter 6): an owner is given back on the
failing path without a line to write for it, and one already moved isn't
dropped.

## Waiting with a timeout

`wait change REG within T ms` without an `else` block gives an `Option`:
`Some(new value)`, or `None` when the time passes without a change
(chapter 19). In a let-else, put the wait in parentheses, since an `else`
right after it is the wait's own:

```kl fragment
let Some(v) = (wait change Board.switches within 500 ms) else {
    print("no change\n");
    return;
};
```

## Not yet

- They stay built in: an enum of your own like them is a generic enum
  (chapter 10), but its variants are written with its name.
- No `as_ref`, `as_mut`, `get_or_insert_with`, `take_if` or
  `inspect_err` yet.
- A closure given to their methods can't return a `str` (or an `Option` or
  `Result` holding one): give a `fn`, or `unwrap_or`, `ok_or`.
- They can't cross to C (chapter 16): pass a value and a flag, or an error
  code.
- A top-level variable may start as `None` (or another variant without a
  value), not as `Some(x)`; it may not hold an `Option` of a view.
