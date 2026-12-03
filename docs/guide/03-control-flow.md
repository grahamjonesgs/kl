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
innermost loop (labels, below, reach outer ones). A `loop` with no `break`,
like `return`, never completes, so it can stand where any value is expected.

## loop with a value

`break` may carry a value out of a `loop`, which makes the `loop` an
expression, as in Rust. Every `break` of that loop gives a value of one type:

```kl
fn first_power_over(base: i64, limit: i64) -> i64 {
    var p = 1;
    loop {
        p *= base;
        if p > limit { break p; }
    }
}

fn main() {
    let nums = [3, 8, 12, 5];
    var i = 0;
    let at = loop {
        if i == nums.len { break -1; }
        if nums[i] % 4 == 0 { break i; }
        i += 1;
    };
    print(first_power_over(3, 100), " ", at, "\n");
    let small: u8 = loop { break 200; };      // the context types the literal
    print(small, "\n");
}
```
```text output
243 1
200
```

Only `loop` gives a value: a `while` or `for` may end without any `break`, so
`break 5` there is an error. In a loop that gives a value, a plain `break;`
is an error too, since it gives none:

```kl fail
fn main() {
    var n = 0;
    let x = loop {
        n += 1;
        if n > 10 { break; }
        if n * n > 50 { break n; }
    };
    while n > 0 { break n; }
}
```
```text error
error: mismatched types: this `break` gives i64, but an earlier `break` of this loop gives no value
error: `break` with a value only works in `loop`; this one leaves a `while` loop
```

The value is computed before the `defer`red statements of the scopes the
`break` leaves run (chapter 6), as for `return`. A literal value takes its
type from the other `break`s, or from the context, as `if` and `match` arms
do: in `loop { if done { break 0; } break count; }` with `count: u8`, the `0`
is a `u8` too.

## Labels

A label names a loop, so that `break` and `continue` can reach past the
innermost one. It is written as in Rust: a quote and a name before the loop,
`'outer: for ...`, and after `break` or `continue`:

```kl
fn main() {
    let grid = [[1, 3, 2], [5, -5, 6], [7, 9, 8]];
    var sum = 0;
    'rows: for r in 0..3 {
        for c in 0..3 {
            if grid[r][c] < 0 {
                print("negative at ", r, ",", c, "\n");
                break 'rows;                 // leaves both loops
            }
            if grid[r][c] % 2 == 0 { continue 'rows; }   // next row
            sum += grid[r][c];
        }
    }
    print("sum ", sum, "\n");

    // `break 'label value` gives a labelled `loop` its value.
    let target = 15;
    let found = 'search: loop {
        for a in 0..grid.len {
            for b in 0..grid.len {
                if grid[a][b] + grid[b][a] == target { break 'search a * 10 + b; }
            }
        }
        break -1;
    };
    print("found ", found, "\n");
}
```
```text output
negative at 1,1
sum 9
found 12
```

When a labelled `break` or `continue` leaves several scopes, the deferred
statements of each run, innermost first, and every `critical` block it leaves
turns interrupts back on (chapter 19):

```kl
fn say(s: str) { print(s, " "); }

fn main() {
    'outer: for i in 0..3 {
        defer say("outer-end");
        for j in 0..3 {
            defer say("inner-end");
            if j == 1 { continue 'outer; }
            print(i, j, " ");
        }
    }
    print("\n");
}
```
```text output
00 inner-end inner-end outer-end 10 inner-end inner-end outer-end 20 inner-end inner-end outer-end 
```

A block can have a label too: `'name: { ... }`. Then `break 'name value`
leaves the block with that value, and the block's last expression gives it
otherwise, as in Rust. Deferred statements inside run when it is left, as
for loops. Without a label, `break` and `continue` go to the loop around
the block, never to the block:

```kl
fn first_negative(xs: []const i64) -> i64 {
    'found: {
        for i in 0..xs.len {
            if xs[i] < 0 {
                break 'found i;
            }
        }
        -1
    }
}

fn main() {
    print(first_negative([3, -1, 4][..]), " ", first_negative([2, 7][..]), "\n");
    for i in 0..3 {
        'check: {
            defer print("; ");
            if i == 1 {
                break 'check;
            }
            print("i is ", i);
        }
    }
    print("\n");
}
```
```text output
1 -1
i is 0; ; i is 2; 
```

A label is `'` and a name with no closing quote: `'a'` is a character, `'a`
a label. A label must belong to a loop or block around the `break` or
`continue` (`continue` only to a loop); anything else is an error, and so is
a label that an enclosing loop already uses:

```kl fail
fn main() {
    'outer: for i in 0..3 {
        if i == 1 { break 'outr; }
    }
    continue 'outer;
}
```
```text error
error: unknown label `'outr`: no enclosing loop has it
note: the enclosing loops' labels are: `'outer`
error: unknown label `'outer`: no enclosing loop has it
```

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

- `a..b` runs from `a` up to, but not including, `b`; `a..=b` includes `b`.
  Either is empty when `a` is past `b`. The bounds are evaluated once. In
  parentheses a range takes a step and goes backwards (below), and a range
  is also a value of its own (below that).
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
    for i in small..=255 {          // i is a u8, up to and including 255
        print(" ", i);
    }
    print("\n");
    var n = 0;
    for i in 3..=1 { n += 1; }      // empty
    print(n, "\n");
}
```
```text output
squares: 0 1 4 9
u8: 250 251 252 253 254 255
0
```

`a..=b` stops after `b` without computing `b + 1`, so `b` may be the type's
largest value (here 255 for a `u8`): the loop doesn't overflow and start
again.

### Steps and reverse

In parentheses, a range takes `.rev()`, which runs it backwards, and
`.step_by(k)`, which takes every k-th value from its first, as in Rust. They
chain, in any order and number: `(0..n).rev().step_by(3)` starts at `n - 1`
and steps down by 3, while `(0..n).step_by(3).rev()` gives the values of
`(0..n).step_by(3)` backwards.

```kl
fn main() {
    for i in (0..10).step_by(3) { print(i, " "); }
    print("| ");
    for i in (0..5).rev() { print(i, " "); }
    print("| ");
    for i in (0..=10).rev().step_by(4) { print(i, " "); }
    print("| ");
    for i in (0..10).step_by(4).rev() { print(i, " "); }
    print("\n");
    let top: u8 = 250;
    for i in (top..=255).step_by(2) { print(i, " "); }
    print("\n");
}
```
```text output
0 3 6 9 | 4 3 2 1 0 | 10 6 2 | 8 4 0 
250 252 254 
```

- The step is any integer type; a step of 0 (or below) panics when the loop
  starts, in every build.
- No value passes the range's ends, so stepping near a type's limits is
  safe: `(250..=255).step_by(2)` on a `u8` stops after 254, where
  `254 + 2` would wrap to 0.
- The loop works out its first value, stride and count once, when it
  starts; `continue` goes to the next value, and labels work as for any
  loop.
- At a `for` loop's top, `.rev()` and `.step_by(k)` are the loop's own
  adapters: they make no value (below). Anywhere else `.rev()` is a value
  (below), and `.step_by(k)` is `Iterator`'s (chapter 12).

### Ranges as values

A range is also a value: `2..6` has the type `Range<i64>` and `0..=n` (n a
`u8`) `RangeInclusive<u8>`, the ends' type chosen as for a loop's variable.
It can be kept in a variable, a field or an array, passed and returned, and
`for` runs over it as over a range written in place, `.rev()` and
`.step_by(k)` included:

```kl
fn upto(n: u8) -> RangeInclusive<u8> {
    0..=n
}

fn main() {
    let r = 2..6;
    print(r, " ", r.start, " ", r.end, " ", r.len(), "\n");
    print(r.contains(5), " ", r.contains(6), " ", (5..5).is_empty(), "\n");
    for i in r { print(i, " "); }
    print("| ");
    for i in upto(8).step_by(2).rev() { print(i, " "); }
    print("\n");
    let q = upto(9);
    print(q, " ", q.start(), " ", q.end(), " ", q.len(), " ", r == (2..6), "\n");
}
```
```text output
2..6 2 6 4
true false true
2 3 4 5 | 8 6 4 2 0 
0..=9 0 9 10 true
```

- A `Range`'s ends are its fields `start` and `end`, which a `var` can
  change; a `RangeInclusive`'s are read by its methods `start()` and
  `end()`. Both have `contains(x)`, `is_empty()` and `len()`, the number of
  values as a `u64` whatever the ends' type (`(i8.MIN..=i8.MAX).len()` is
  256). Those are Rust's names. `0..=u64.MAX` has 2^64 values, one more
  than a `u64` holds: its `len()` panics.
- A range is plain data, copied as an integer is: `for i in r` leaves `r`
  as it was. (A Rust range is an iterator that the loop uses up; a Kl range
  is an iterator too, chapter 12, but the loop runs over a copy of it.)
- `.rev()` at a `for` loop's top, `for i in r.rev()`, is the loop's own, as
  above: it makes no iterator, and chains with `.step_by(k)` in the loop.
  Anywhere else it is a value (chapter 12's `DoubleEndedIterator`):
  `let s = r.rev();` is an `iter.Rev<Range<i64>>`, which can be kept,
  mapped, collected or looped over. As a value, `.step_by(k)` is an
  iterator that goes forwards only, so `(0..10).step_by(3).rev()` is an
  error outside a `for`, where in one it gives 9 6 3 0. A range has
  `Iterator`'s methods (chapter 12): `let t: i64 = (1..=10).sum();`,
  `r.zip(...)`, `(0..100).step_by(7).take(3)`, `r.map(|x| x * x)`,
  `r.collect()`.
- `..` binds more loosely than every other operator, as in Rust: `r == 2..6`
  is `(r == 2)..6`, so the comparison above needs parentheses.
- Both ends are needed: there is no `a..`, `..b` or `..` value.

A `.rev()` that isn't a loop's top is a value, and the range it came from
is as it was:

```kl
fn main() {
    let r = 2..6;
    let s = r.rev();
    let back: [dyn]i64 = s.map(|x| x * 10).collect();
    print(back, " ", r, "\n");
    for i in (0..10).step_by(3).rev() {
        print(i, " ");
    }
    print("\n");
}
```
```text output
[50, 40, 30, 20] 2..6
9 6 3 0 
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
expression whose arms all have one type, like `if` and `else`. A match must
cover every value of the integer's type, usually with a `_` or a name that
matches anything; the compiler insists, and names the values left out:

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
error: non-exhaustive match: `i64.MIN..=0`, `3..=i64.MAX` not covered
```

Patterns for integers are literals (including `-1` and `'a'`), ranges, `|`
alternatives, `_`, and names (which bind the value). A range is written as
in Rust: `1..=5` (both ends included), `1..5` (5 left out), `10..` (up to
the type's largest value) and `..=-1` or `..0` (from its smallest); the
ends are literals, or `i64.MIN`, `u8.MAX` and the like. `name @ pattern`
binds the value when the pattern matches it. Ranges and literals that
cover every value of the type need no `_`:

```kl
fn kind(c: u8) -> str {
    match c {
        'a'..='z' | 'A'..='Z' => "letter",
        d @ '0'..='9' if d != '0' => "digit",
        '0' => "zero",
        ..=31 | 127 => "control",
        128.. => "not ASCII",
        32..=126 => "other",
    }
}

fn main() {
    for c in "k7 0\n" {
        print(kind(c), " ");
    }
    print("\n");
}
```
```text output
letter digit other zero control 
```

(A range that shares its first value with the last of a range above,
`0..=10` then `10..=20`, gets a warning: the value goes to the first, and
`0..10` was probably meant.)

## Code after a diverging statement

`break`, `continue`, `return` and `panic` never complete, so they fit where a
value is expected:

```kl
fn first_even(xs: []const i64) -> i64 {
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
   `for i in 0..20`. Then use a `loop` with `break VALUE` to find the first
   Fibonacci number over 1000.
2. Write a `describe(c: u8)` that uses `match` with `'a'`, `'e'`, `'i'`,
   `'o'`, `'u'` as alternatives to say whether a byte is a vowel, a digit
   (`'0'..'9'` need a guard) or something else.
3. Find the loop variable's type: write `for i in 0..3` and try passing `i`
   to a function that takes an `i32`. Read the error, and fix it two ways.
4. Search a `[4][4]i64` grid for a value with two nested `for` loops, using a
   label to stop both as soon as it is found. Add a `defer` to each loop body
   and predict the order of their output before running it.
