# 4. Functions

```kl
fn square(x: i64) -> i64 {
    x * x
}

fn greet(name: str) {
    print("hello, ", name, "\n");
}

fn main() {
    greet("board");
    print(square(12), "\n");
}
```
```text output
hello, board
144
```

A function is `fn name(a: T, b: U) -> R { ... }`. The `-> R` is left out for
a function that returns nothing. The value of the body is its last expression
(no `;`), or you can `return` early. Both forms work in any function:

```kl
fn clamp(x: i32, lo: i32, hi: i32) -> i32 {
    if x < lo { return lo; }
    if x > hi { return hi; }
    x
}

fn main() {
    print(clamp(-5, 0, 10), " ", clamp(5, 0, 10), " ", clamp(50, 0, 10), "\n");
}
```
```text output
0 5 10
```

## Rules

- Every parameter and the result need a declared type. Nothing is inferred
  across a function boundary.
- Parameters are immutable. Copy one into a `var` to change it.
- Items can come in any order: a function may call one declared later in the
  file, and functions may call each other.
- Recursion works.
- There are no nested functions. A closure (chapter 7) is a function
  written where it is used, which may use the variables around it; or
  context is passed explicitly, as a parameter. Chapter 7 shows how to hand
  a function around.
- Arguments are evaluated left to right. All arguments are passed **by value**:
  a struct or an array is copied, and an *owner* (a `box`, a `[dyn]` array, a
  String, or a struct holding one) *moves* into the function, which then drops
  it at its end or gives it back (chapter 6). A function that only uses an owner takes a
  view of it instead: a `*T`, `[]T` or `str` parameter borrows it.
- A function may return a view (a pointer, a slice, a `str`) only when exactly
  one parameter is a view; the result views what that argument views (chapter
  6, "the one-input rule").
- Names can't be reused: two functions can't share a name, and a function
  can't be named `print`, `alloc`, `free`, `append`, `panic`, `take`, `swap`
  or `clone` (the built-ins).
- `main` takes no parameters and returns nothing, an `i32` (the exit
  status), or a `Result<(), E>` (chapter 14).

```kl
fn is_even(n: u32) -> bool {
    if n == 0 { true } else { is_odd(n - 1) }
}

fn is_odd(n: u32) -> bool {
    if n == 0 { false } else { is_even(n - 1) }
}

fn main() {
    print(is_even(10), " ", is_odd(10), "\n");
}
```
```text output
true false
```

## Getting values out

Because everything is passed by value, a function can't change its caller's
variable unless it is given a pointer to it. Chapter 6 covers pointers; here
is the idea, so you can recognise it:

```kl
fn double_in_place(p: *i64) {
    *p = *p * 2;
}

fn main() {
    var n = 21;
    double_in_place(&n);
    print(n, "\n");
}
```
```text output
42
```

`&n` takes the address of a `var`, and `*p` reads or writes through the
pointer. (`&` of a `let` gives a `*const i64`, a pointer that can only read;
`double_in_place` wouldn't take it. Chapter 5's "Read-only views" explains.)

To return several values, return a struct (chapter 5):

```kl
struct DivMod { quot: i64, rem: i64 }

fn divmod(a: i64, b: i64) -> DivMod {
    DivMod { quot: a / b, rem: a % b }
}

fn main() {
    let r = divmod(17, 5);
    print(r.quot, " remainder ", r.rem, "\n");
}
```
```text output
3 remainder 2
```

## Nothing, `()`, and never returning

A function without `-> R` returns `()`, the *unit type*, whose one value
is also written `()`. Writing `-> ()` says the same, and `fn(str)` and
`fn(str) -> ()` are one function type. A `()` holds nothing, so it costs
nothing: it is never stored or passed. It matters where a type has to be
written, above all in `Result<(), E>`, the result of something that can
only fail (chapter 9):

```kl
fn check(n: i64) -> Result<(), str> {
    if n < 0 {
        return Err("negative");
    }
    Ok(())
}

fn main() {
    print(check(3) == Ok(()), " ", check(-1).is_err(), "\n");
    let u = check(5).unwrap();
    print(u == (), "\n");
}
```
```text output
true true
true
```

A local may hold a `()` (as `u` does), and `()` equals itself; but no
field, element, pointer, global or parameter is a `()`, which would hold
nothing.

A function that never returns says so with `-> !`: `os.exit` is one
(chapter 14). Its body must never finish (it ends in a `panic`, a call of
another `-> !` function, or a `loop` without `break`), and a call of it
fits wherever any value is expected, since none is ever needed:

```kl exit=101
fn fail(why: str) -> ! {
    panic(why);
}

fn digit(c: u8) -> i64 {
    if c >= '0' && c <= '9' { (c - '0') as i64 } else { fail("not a digit") }
}

fn main() {
    print(digit('7'), "\n");
    print(digit('x'), "\n");
}
```
```text output
7
```
```text stderr
not a digit
```

The compiler also knows that nothing runs after the call, so a value
moved or freed just before it doesn't count as gone on the paths that
continue.

## Mistakes the compiler catches

A function whose body can end without producing the promised value:

```kl fail
fn sign(x: i32) -> i32 {
    if x > 0 { return 1; }
}
```
```text error
error: mismatched types: expected i32, found ()
```

A wrong number of arguments, or a wrong type:

```kl fail
fn add(a: i32, b: i32) -> i32 { a + b }

fn main() {
    add(1);
    add(1, "x");
}
```
```text error
error: `add` takes 2 arguments but 1 was given
error: mismatched types: expected i32, found str
```

A function inside a function:

```kl fail
fn main() {
    fn helper() {}
}
```
```text error
error: functions can only be declared at the top level, not inside a block
note: functions don't capture local variables; declare it outside and pass what it needs as parameters
```

## Exercises

1. Write `gcd(a: u64, b: u64) -> u64` recursively, then iteratively with a
   `while` loop. Print `gcd(48, 18)`.
2. Write `exchange(a: *i64, b: *i64)`, which swaps two integers, and test it
   on two `var`s. *(Hint: you need a temporary, and chapter 6 if `*` is
   unfamiliar. Kl's built-in `swap(&a, &b)` does this for any type.)*
3. A function can call one declared after it. Test it by putting `main` first
   in the file. What changes if you declare `fn f()` twice?
