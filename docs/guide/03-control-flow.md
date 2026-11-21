# 3. Control flow

## if is an expression

```kl
fn main() {
    let a = 7;
    let b = 4;
    let bigger = if a > b { a } else { b };
    let size = if bigger > 100 { "huge" } else if bigger > 5 { "medium" } else { "small" };
    print(bigger, " ", size, "\n");
    if a % 2 == 1 {
        print("odd\n");
    }
}
```
```text output
7 medium
odd
```

The condition needs no parentheses and must be a `bool`: `if 1 { }` is an
error. A block's value is its last expression, if it has no `;`. When `if` is
used for its value, it needs an `else`, and both branches must have the same
type:

```kl fail
fn main() {
    let x = 3;
    let y = if x > 1 { 1 };
}
```
```text error
error: `if` without `else` can't produce a value
```

## while and loop

```kl
fn main() {
    var n = 27;
    var steps = 0;
    while n != 1 {
        n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 };
        steps += 1;
    }
    print("collatz(27): ", steps, " steps\n");

    var i = 0;
    print("loop:");
    loop {
        i += 1;
        if i == 3 { continue; }
        if i > 5 { break; }
        print(" ", i);
    }
    print("\n");
}
```
```text output
collatz(27): 111 steps
loop: 1 2 4 5
```

`loop { }` runs until a `break`. `break` and `continue` work as in C, on the
innermost loop. There are no labels, and `break` carries no value. A `loop`
with no `break`, like `return`, never completes, so it can stand where any
value is expected.

## for

`for` goes over a range, an array, a slice or a string:

```kl
fn main() {
    print("range:");
    for i in 0..4 {
        print(" ", i);
    }
    print("\n");

    let nums = [10, 20, 30];
    var sum = 0;
    for x in nums {
        sum += x;
    }
    print(sum, "\n");

    print("bytes:");
    for c in "hi!" {
        print(" ", c);        // each byte, as a u8
    }
    print("\n");
}
```
```text output
range: 0 1 2 3
60
bytes: 104 105 33
```

- `a..b` runs from `a` up to, but not including, `b`. There is no `..=` and
  no step; use `while` for those. The bounds are evaluated once.
- The loop variable has the bounds' type. With literals that is `i64`, but if
  one bound is a `u8`, the variable is a `u8`.
- `for x in xs` gives `x` a **copy** of each element. A loop over an array runs
  over a copy of the whole array, so the body may change the array without
  disturbing the loop. To change elements, loop over indices.

```kl
fn main() {
    var counts = [0; 4];            // [4]i64, four zeros
    for i in 0..4 {
        counts[i] = i * i;
    }
    print("squares:");
    for c in counts {
        print(" ", c);
    }
    print("\n");
    let small: u8 = 250;
    print("u8:");
    for i in small..255 {           // i is a u8
        print(" ", i);
    }
    print("\n");
}
```
```text output
squares: 0 1 4 9
u8: 250 251 252 253 254
```

Arrays and indexing are in chapter 5.

## match on integers

`match` also works on integers (and, as chapter 7 shows, on bools and
enums). The arms are tried in order, and each one is a pattern, optionally
followed by `if` and a guard:

```kl
fn describe(n: i64) {
    match n {
        0 => print("zero"),
        1 | 2 | 3 => print("small"),
        10 => { print("ten"); }
        x if x < 0 => print("negative ", x),
        _ => print("many"),
    }
    print("\n");
}

fn main() {
    describe(0);
    describe(2);
    describe(10);
    describe(-4);
    describe(99);
    let grade = match 85 / 10 {
        10 | 9 => 'A',
        8 => 'B',
        _ => 'C',
    };
    print(grade as i32, "\n");
}
```
```text output
zero
small
ten
negative -4
many
66
```

Arms are separated by commas (optional after a block). `match` is an
expression whose arms all have one type, like `if` and `else`. A match on an
integer must end with a `_` or a name that matches anything; the compiler
insists:

```kl fail
fn main() {
    let n = 3;
    match n {
        1 => print("one"),
        2 => print("two"),
    }
}
```
```text error
error: non-exhaustive match on i64: add a `_` arm for the other values
```

Patterns for integers are literals (including `-1` and `'a'`), `|`
alternatives, `_`, and names (which bind the value).

## Code after a diverging statement

`break`, `continue`, `return` and `panic` never complete, so they fit where a
value is expected:

```kl
fn first_even(xs: []i64) -> i64 {
    for x in xs {
        if x % 2 == 0 { return x; }
    }
    -1
}

fn main() {
    let v = [3, 5, 8, 9];
    let e = first_even(v[..]);
    let ok = if e >= 0 { e } else { return; };
    print(ok, "\n");
}
```
```text output
8
```

## Exercises

1. Print the first 20 Fibonacci numbers with a `while` loop, then again with
   `for i in 0..20`.
2. Write a `describe(c: u8)` that uses `match` with `'a'`, `'e'`, `'i'`,
   `'o'`, `'u'` as alternatives to say whether a byte is a vowel, a digit
   (`'0'..'9'` need a guard) or something else.
3. Find the loop variable's type: write `for i in 0..3` and try passing `i`
   to a function that takes an `i32`. Read the error, and fix it two ways.
