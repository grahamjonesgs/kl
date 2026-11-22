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

Assigning to a field needs the variable to be a `var`. `==` compares two
structs field by field (see "Comparing with ==" below). A missing, repeated
or unknown field is an error:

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

The length in the type, and the count in `[v; n]`, are **constant
expressions**: integer literals, top-level `let` constants (chapter 2), C-like
enum variants with `as`, `.len` of constant arrays and strings, and integer
arithmetic on them. (In a struct's fields and an enum's variants, which are
laid out before anything else, that is all; elsewhere a length may also use
a field of a struct constant.)

```kl
let SIZE = 16;
let HALF = SIZE / 2;

struct Frame { header: [4]u8, data: [SIZE]u8 }

fn checksum(d: [SIZE]u8) -> u32 {
    var s: u32 = 0;
    for b in d { s += b as u32; }
    s
}

var scratch: [HALF * 3]i64 = [0; HALF * 3];

fn main() {
    var f = Frame { header: [0; 4], data: [1; SIZE] };
    f.data[SIZE - 1] = 9;
    print(checksum(f.data), " ", scratch.len, "\n");
}
```
```text output
24 24
```

A length can't come from a variable, even a `let` inside a function, since
an array's size is fixed when the program is compiled (for a size known only
at run time, use `alloc([]T, n)` or a `[dyn]T`, chapter 6). A negative
length, or one that doesn't fit, is an error too:

```kl fail
fn main() {
    let n = 4;
    let a = [0; n];
    let b: [0 - 2]u8 = [];
}
```
```text error
error: an array length must be a constant, and `n` is a local variable
error: an array length can't be negative (this one is -2)
```

`x.len` is the length, an `i64`. Indexing takes any integer type and is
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
arrays are copied by assignment and when passed, and `==` compares them
element by element.

The type of `[1, 2, 3]` comes from context: `i64` elements unless something
says otherwise, so write `let b: [3]u8 = [1, 2, 3];` when you need bytes. An
empty array `[]` has no element type to infer, so it needs a type.

## Slices

`[]T` is a slice: a pointer and a length, a *view* of elements that live
somewhere else. Take one with `a[i..j]`, `a[i..]`, `a[..j]` or `a[..]`, or
with an inclusive end, `a[i..=j]` and `a[..=j]` (up to and including `j`).

```kl
fn sum(xs: []const i64) -> i64 {          // reads only
    var t = 0;
    for x in xs { t += x; }
    t
}

fn fill(xs: []u8, v: u8) {                // writes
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
for slice of length 5`). For `a[i..=j]` that means `j < len` and `i <= j + 1`
(`a[3..=2]` is empty; the messages say `inclusive range`). Array indexes
inside a slice are checked against the slice's length.

A slice doesn't own its storage and doesn't keep it alive. Slices of a local
array are valid only while that array's function runs. The compiler does not
catch this:

```kl fragment
fn bad() -> []i64 {
    let a = [1, 2, 3];
    a[..]                     // points into a dead stack frame
}
```

A slice of a `var` array is a `[]T`, which can write the elements, as `fill`
does. A slice of a `let` array is a `[]const T`, which can only read them:
`nums[..]` above is a `[]const i64`, and `sum` takes one because it only
reads. The next section has the rules. You can't write an element of a
`str` either.

## Read-only views

`let` data can't be changed through its variable, or through anything made
from it directly: a field or element, `&`, a slice. A slice of a `let`
array is a **read-only view**, `[]const T`, and so is a pointer to `let`
data, `*const T` (chapter 6). A read-only view can be read, indexed,
sliced, compared, iterated and passed on, but nothing can be written
through it. (There is one way around it for growable arrays, `[dyn]T` and
`String`, at the end of this section.)

```kl
fn count(xs: []const i64, want: i64) -> i64 {
    var n = 0;
    for x in xs {
        if x == want { n += 1; }
    }
    n
}

fn zero(xs: []i64) {
    for i in 0..xs.len { xs[i] = 0; }
}

fn main() {
    let fixed = [1, 2, 1, 3];         // let: its slices are []const i64
    var work = [1, 1, 1, 0];          // var: its slices are []i64
    print(count(fixed[..], 1), " ", count(work[..], 1), "\n");
    zero(work[1..3]);
    let view = fixed[1..];            // []const i64, and so is a slice of it
    print(view[0], " ", count(view[1..], 3), " ", work[1], work[2], "\n");
    print(work[..] == fixed[..], "\n");
}
```
```text output
2 3
2 1 00
false
```

The rules:

- **A `[]T` becomes a `[]const T`** wherever one is expected: an argument,
  a returned value, an assignment, a struct field, and either side of `==`.
  The other way round never happens, and no cast removes the `const`.
- **Only the outermost view converts.** A `[]*T` doesn't become a
  `[]*const T`, and a `fn([]i64)` isn't a `fn([]const i64)`: those `const`s
  must match exactly. (If a `[]*T` could be used as a `[]*const T`, a
  function could store a read-only pointer into it, and the caller would
  read it back as a writable one.)
- **What counts is the view, not the variable holding it.** `let s: []u8 =
  buf[..];` still writes through `s`: the `let` fixes which elements `s`
  views, not the elements themselves. Arrays and structs are inline, so
  they follow their variable: every element and field of a `let` array or
  struct is read-only.
- **`const` is shallow.** The elements of a `[]const *T` are `*T`s: the
  slice can't replace them, but each one can still write what it points
  to.
- **A function that only reads should take `[]const T`**, so callers can
  pass a slice of anything, `let` arrays included. Take `[]T` only to write.

Passing a read-only slice where a writable one is needed is an error that
says why the data is read-only and what to change:

```kl fail
fn total(xs: []i64) -> i64 {
    var t = 0;
    for x in xs { t += x; }
    t
}

fn main() {
    let prices = [3, 4, 5];
    print(total(prices[..]), "\n");
    let view = prices[..];
    view[0] = 9;
}
```
```text error
error: a slice of a `let` array is read-only, but `total` takes a writable slice: expected []i64, found []const i64
note: `prices` is declared with `let` here
note: if `total` doesn't write to `xs`, declare its parameter `xs: []const i64`; otherwise declare `prices` with `var`
error: cannot assign to an element of `view`, a read-only slice ([]const i64)
```

### Where read-only stops

Read-only holds for every direct path to the data. It doesn't follow a
copy of a `[dyn]` array's or String's *handle*: the handle `{ data, len,
cap }` is a value, and the elements are elsewhere, on the heap. Copying the
handle out of read-only data into a `var` gives write access to the same
elements:

```kl
fn main() {
    var grow: [dyn]i64 = [];
    defer free(grow);
    append(&grow, 1, 2);
    let frozen = grow;               // frozen's elements are read-only...
    var thawed = frozen;             // ...but a copy of the handle in a var
    thawed[0] = 10;                  // writes the same elements
    print(frozen[0], "\n");
}
```
```text output
10
```

The same goes for `var w = *p;` with `p: *const String`, or `var w = s.xs;`
through a `*const S`. Until Kl has ownership rules that make such a copy a
move, treat a copied handle as a second name for the same elements. What
is closed: `xs[i] = ...` on a `let` handle, on a field of `let` or `*const`
data, and on a temporary handle (a call's result, an `if` or `match`
value, which may be a copy of a read-only one), with `&`, slices and
`append` on all of them; and `free` of a `[dyn]` array or String held in
read-only data (`free(s.xs)` through a `*const S`, or of a `let` struct's
field). A plain `let` variable may be freed itself: `let xs = make();
free(xs);`. (A pointer or slice is different: what counts is its own type,
so a `*T` or `[]T` in a `let` struct still writes, and may be freed.)

Chapter 6 has the pointer form, `*const T`, and what `let` means for a
`[dyn]` array.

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
`==` compares strings byte by byte. There is no concatenation operator: to
build a string, use a `String` (chapter 6).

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

## Comparing with ==

`==` and `!=` compare any two values of one type by what they hold, not by
where they are:

- **strings**: the same bytes. A `str` and a `String` (chapter 6) compare
  with each other, either way round;
- **arrays, slices and `[dyn]` arrays** of one element type, with each other:
  the same length and equal elements. Two arrays of different lengths are
  different types, and comparing them is an error (compare slices of them);
- **structs**: every field equal, in order;
- **tagged unions** (chapter 7): the same variant, with equal values;
- integers, bools and C-like enums by value, and **pointers and function
  values by address** (are they the same thing?), on their own or inside any
  of the above.

```kl
struct Item { name: str, qty: u8, tags: [2]str }

fn main() {
    let word = "kl";
    let a = [1, 2, 3, 4];
    let s = a[1..=2];                        // a slice
    print(word == "kl", " ", s == [2, 3], " ", a[..2] != s, " ", a == [1, 2, 3, 4], "\n");
    let x = Item { name: "bolt", qty: 4, tags: ["m3", "steel"] };
    var y = x;
    print(x == y, " ");
    y.tags[1] = "brass";
    print(x == y, "\n");
}
```
```text output
true true true true
true false
```

An array literal takes its elements' type from the other side, so `bytes ==
[1, 2, 3]` works for `bytes: []u8`. Values that can never be equal are a type
error:

```kl fail
fn main() {
    let a = [1, 2, 3];
    let b = [1, 2];
    let c = a == b;
    let d = "abc" == a[..];
}
```
```text error
error: mismatched types for `==`: [3]i64 and [2]i64
error: mismatched types for `==`: str and []const i64
```

`<` and the other orderings work on integers only. Comparing is as fast as
the layout allows: arrays of integers, and structs of integers with no gaps
between their fields, are compared as one block of bytes; anything else
field by field and element by element.

## Exercises

1. Write `reverse(xs: []i64)` that reverses a slice in place. Test it on a
   whole array and on `a[1..4]`. *(Hint: swap `xs[i]` and `xs[xs.len - 1 - i]`
   for `i` in `0..xs.len / 2`.)*
2. Define `struct Rect { w: i32, h: i32 }` and a function `grow(r: Rect) ->
   Rect` that adds 1 to each side. Show that the original is unchanged.
3. Write `starts_with(s: str, prefix: str) -> bool` using a slice and `==`.
   What happens when the prefix is longer than `s`? Make it safe without a
   panic.
4. Declare `let N = 5;` and a struct with a `[N]i64` field, then change `N`
   to 6 and see what else must change (and what the compiler tells you).
5. Write `max(xs: []i64) -> i64`, call it on a slice of a `let` array, and
   read the error. Fix it by changing one word, the one that tells callers
   `max` only reads.
