# 5. Structs, arrays, slices and strings

## Structs

```kl
struct Point { x: i32, y: i32 }

struct Segment { a: Point, b: Point, label: str }

fn length_squared(s: Segment) -> i32 {
    let dx = s.b.x - s.a.x;
    let dy = s.b.y - s.a.y;
    dx * dx + dy * dy
}

fn main() {
    let s = Segment { label: "diag", a: Point { x: 0, y: 0 }, b: Point { x: 3, y: 4 } };
    print(s.label, ": ", length_squared(s), "\n");
}
```
```text output
diag: 25
```

A struct literal names every field exactly once, in any order. A struct
can't contain itself by value (it can through a pointer, slice or `[dyn]`
array; chapter 6).

**Structs have value semantics.** `let`, assignment, arguments and results
all copy the struct:

```kl
struct Point { x: i32, y: i32 }

fn main() {
    let a = Point { x: 1, y: 2 };
    var b = a;              // a copy
    b.x = 10;
    print(a.x, " ", b.x, "\n");
}
```
```text output
1 10
```

Assigning to a field needs the variable to be a `var`. There is no `==` on
structs: compare the fields. A missing, repeated or unknown field is an
error:

```kl fail
struct Point { x: i32, y: i32 }

fn main() {
    let p = Point { x: 1 };
}
```
```text error
error: missing field `y` in `Point` literal
```

## Arrays

`[N]T` is a fixed-size array, and a value, like a struct. Write one with
`[a, b, c]`, or `[v; n]` for `n` copies of `v`:

```kl
fn main() {
    let primes = [2, 3, 5, 7, 11];          // [5]i64
    var grid: [2][3]u8 = [[0; 3]; 2];        // two rows of three
    grid[1][2] = 7;
    var sum = 0;
    for p in primes { sum += p; }
    print(primes.len, " primes, sum ", sum, ", grid ", grid[1][2], "\n");
}
```
```text output
5 primes, sum 28, grid 7
```

The length in the type, and the count in `[v; n]`, must be integer literals
(`[16]u8`, not a constant's name). `x.len` is the length, an `i64`. Indexing takes any integer type and is
**bounds-checked**: an index outside `0..len` (a negative one too) panics.

```kl exit=101
fn main() {
    let a = [1, 2, 3];
    var i = 5;
    print("indexing...\n");
    print(a[i], "\n");
}
```
```text output
indexing...
```
```text stderr
index out of bounds: the len is 3 but the index is 5
```

(The panic message starts with `panic at FILE:LINE:COL:`.) Like structs,
arrays are copied by assignment and when passed. Arrays can't be compared with
`==`.

The type of `[1, 2, 3]` comes from context: `i64` elements unless something
says otherwise, so write `let b: [3]u8 = [1, 2, 3];` when you need bytes. An
empty array `[]` has no element type to infer, so it needs a type.

## Slices

`[]T` is a slice: a pointer and a length, a *view* of elements that live
somewhere else. Take one with `a[i..j]`, `a[i..]`, `a[..j]` or `a[..]`.

```kl
fn sum(xs: []i64) -> i64 {
    var t = 0;
    for x in xs { t += x; }
    t
}

fn fill(xs: []u8, v: u8) {
    for i in 0..xs.len {
        xs[i] = v;                // writing through a slice changes the array
    }
}

fn main() {
    let nums = [1, 2, 3, 4, 5, 6];
    print(sum(nums[..]), " ", sum(nums[2..4]), " ", sum(nums[4..]), "\n");

    var bytes: [6]u8 = [0; 6];
    fill(bytes[2..4], 9);
    print("bytes:");
    for b in bytes { print(" ", b); }
    print("\n");
}
```
```text output
21 7 11
bytes: 0 0 9 9 0 0
```

A slice is checked when it is made: `0 <= i <= j <= len`, or the program panics
(`slice index starts at 4 but ends at 2`, or `range end index 9 out of range
for slice of length 5`). Array indexes inside a slice are checked against the
slice's length.

A slice doesn't own its storage and doesn't keep it alive. Slices of a local
array are valid only while that array's function runs. The compiler does not
catch this:

```kl fragment
fn bad() -> []i64 {
    let a = [1, 2, 3];
    a[..]                     // points into a dead stack frame
}
```

Writing through a slice also changes an array declared with `let`: `let`
fixes the slice (which array it views), not the elements. You can't write an
element of a `str`.

## Strings

`str` is a read-only slice of bytes. Literals live in the program's read-only
data. By convention the bytes are UTF-8, but the language doesn't check, and
`.len` counts bytes.

```kl
fn count(s: str, c: u8) -> i64 {
    var n = 0;
    for b in s {
        if b == c { n += 1; }
    }
    n
}

fn main() {
    let s = "hello, world";
    print(s.len, " bytes, ", count(s, 'o'), " o's\n");
    print(s[7..], "|", s[..5], "|", s[1..3], "\n");
    print("a\tb\\n \"quoted\" \x41\n");
    print("a string
may span lines\n");
}
```
```text output
12 bytes, 2 o's
world|hello|el
a	b\n "quoted" A
a string
may span lines
```

`for b in s` visits each byte as a `u8`. `s[i]` is a `u8`; `s[a..b]` is a `str`.
There is no `==` on strings (compare lengths and bytes in a loop), and no
concatenation operator. To build a string, use a `String` (chapter 6).

`print` takes integers, bools, `str`s and `String`s, and C-like enums.
Anything else, such as a struct, is an error:

```kl fail
struct P { x: i32 }

fn main() {
    let p = P { x: 1 };
    print(p);
}
```
```text error
error: `print` takes integers, bools, strings and C-like enums, not P
```

## Exercises

1. Write `reverse(xs: []i64)` that reverses a slice in place. Test it on a
   whole array and on `a[1..4]`. *(Hint: swap `xs[i]` and `xs[xs.len - 1 - i]`
   for `i` in `0..xs.len / 2`.)*
2. Define `struct Rect { w: i32, h: i32 }` and a function `grow(r: Rect) ->
   Rect` that adds 1 to each side. Show that the original is unchanged.
3. Write `starts_with(s: str, prefix: str) -> bool`. What happens when the
   prefix is longer than `s`? Make it safe without a panic.
