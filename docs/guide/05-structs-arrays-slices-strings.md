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
all copy the struct (one that holds an *owner*, a `[dyn]` array or a String
say, moves instead: chapter 6):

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
    let i = 5;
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

A slice doesn't own its storage: it is a *view* of it, valid only while
the storage is. A slice of a local array is valid only while that array's
function runs, and the compiler makes sure no slice outlives what it views
(chapter 6). Returning one from its function is an error:

```kl fail
fn bad() -> []i64 {
    var a = [1, 2, 3];
    a[..]                     // would point into a dead stack frame
}

fn main() {}
```
```text error
error: `bad` returns a view ([]i64), but has no view parameter for it to view
```

A slice of a `var` array is a `[]T`, which can write the elements, as `fill`
does. A slice of a `let` array is a `[]const T`, which can only read them:
`nums[..]` above is a `[]const i64`, and `sum` takes one because it only
reads. The next section has the rules. You can't write an element of a
`str` either.

### Sorting

`xs.sort()` sorts what a writable slice views, in place, smallest first:
a `var` array, a slice `[]T`, and the growable arrays and boxes of
chapter 6 (`[dyn]T`, `box []T`). The elements must be ordered (`Ord`:
integers, bools, strings, and structs that derive it, chapter 11).
`sort_by(f)` sorts by a comparison and `sort_by_key(f)` by a key, each a
function, usually a closure (chapter 7); `v.retain(f)` keeps the elements
of a `[dyn]T` that `f` says `true` of:

```kl
fn main() {
    var nums = [5, 3, 9, 1, 3, 7];
    nums.sort();
    var names = ["pump", "door", "fan"];
    names.sort();
    print(nums, " ", names, "\n");
    nums.sort_by(|a, b| b.cmp(a));                // largest first
    var words = ["valve", "fan", "door"];
    words.sort_by_key(|w| w.len);                  // shortest first
    let weight = [30, 10, 20];
    var order = [0, 1, 2];
    order.sort_by_key(|i| weight[*i]);             // a key from a table
    var v: [dyn]i64 = [];
    append(&v, 1, 2, 3, 4, 5, 6);
    v.retain(|x| *x % 2 == 0);
    print(nums, " ", words, " ", order, " ", v, "\n");
}
```
```text output
[1, 3, 3, 5, 7, 9] ["door", "fan", "pump"]
[9, 7, 5, 3, 3, 1] ["fan", "door", "valve"] [1, 2, 0] [2, 4, 6]
```

The sort is stable (equal elements keep their order, as Rust's `sort`)
and needs no heap: it works in interrupt handlers and on bare metal, on
elements that own memory too, which it only swaps. `sort_unstable`,
`sort_unstable_by` and `sort_unstable_by_key` are the same sort (a stable
sort is also an unstable one), so Rust's programs keep their names. The
comparison gets two read-only pointers (`*const T`, chapter 6) and gives
a `cmp.Ordering` (chapter 11); the key is computed at each comparison.
The closures may read anything around them (`weight` above). A method
such as `b.cmp(a)` needs no `use`: only naming `cmp`'s own items, as
`cmp.Ordering`, does.

### Methods of a growable array

A `[dyn]T` (chapter 6) has the methods of Rust's `Vec`, besides `append`
and `retain`. They change the array, so each needs one that is writable: a
`var`, a field or element of one, or a `*[dyn]T` (chapter 6 has the
errors for the others).

| Method | Does |
|---|---|
| `v.push(x)` | adds `x` at the end: exactly `append(&v, x)`, with one value |
| `v.pop()` | takes the last element out: `Some(x)`, or `None` if there is none |
| `v.insert(i, x)` | puts `x` at index `i`, moving the elements from `i` up one place (`i <= v.len`) |
| `v.remove(i)` | takes element `i` out and gives it, moving the later ones down (`i < v.len`) |
| `v.swap_remove(i)` | takes element `i` out and puts the last one in its place: no moving, but the order changes |
| `v.truncate(n)` | drops the elements from index `n` on, in index order; all of them if `n <= 0`, none if `n >= v.len`; the room is kept |
| `v.clear()` | drops all the elements; the room is kept |
| `v.extend(it)` | pushes each value of an iterator (chapter 12); a `[dyn]` is given as `w.into_iter()` |
| `v.extend_from_slice(xs)` | pushes a clone of each element of a slice (`T` is `Clone`) |
| `v.reserve(n)` | makes room for `n` more elements, so that pushing them doesn't grow the array; `n <= 0` does nothing |

```kl flags="--leak-check"
struct Queue {
    items: [dyn]String,
}

fn fill(v: *[dyn]i64, n: i64) {
    for i in 0..n {
        v.push(i * i);
    }
}

fn main() {
    var v: [dyn]i64 = [];
    fill(&v, 6);
    print(v, "\n");
    v.insert(1, -1);
    let last = v.pop();
    let third = v.remove(2);
    let swapped = v.swap_remove(0);
    print(v, " ", last, " ", third, " ", swapped, "\n");
    v.truncate(2);
    print(v, " ");
    v.extend((7..9).map(|x| x * 2));
    let tail = [1, 2];
    v.extend_from_slice(tail[..]);
    print(v, " ");
    v.clear();
    print(v.len, " ", v.cap, "\n");
    // `reserve(n)` makes room for `n` more: pushing them doesn't grow `w`.
    var w: [dyn]i64 = [];
    w.reserve(100);
    let room = w.cap;
    fill(&w, 100);
    print(w.len, " ", w.cap == room, " ", room >= 100, "\n");
    // A field of a `var` is as writable as the `var`.
    var q = Queue { items: [] };
    q.items.push(format("a"));
    q.items.push(format("b"));
    q.items.insert(0, format("z"));
    print(q.items.pop(), " ", q.items, "\n");
}
```
```text output
[0, 1, 4, 9, 16, 25]
[16, -1, 4, 9] Some(25) 1 0
[16, -1] [16, -1, 14, 16, 1, 2] 0 8
100 true true
Some("b") ["z", "a"]
```
```text stderr
0 allocations outstanding
```

Like an index, `insert`, `remove` and `swap_remove` check their index
against the length, and panic before anything changes. The message is
Rust's, and the location is the method's name; the indexes are `i64`, so
`-1` is out of range too:

```kl exit=101
fn main() {
    var v: [dyn]i64 = [];
    v.push(1);
    v.insert(5, 2);
}
```
```text stderr
insertion index (is 5) should be <= len (is 1)
```

(`remove` says `removal index (is 2) should be < len (is 2)` and
`swap_remove` `swap_remove index (is 2) should be < len (is 2)`.) `v.reserve(n)`
on a new `var v: [dyn]T = [];` is Rust's `Vec::with_capacity(n)`, which Kl
doesn't have; `reserve_exact`, `shrink_to_fit`, `drain`, `split_off`,
`dedup`, `first`, `last`, `is_empty` and `contains` aren't there either
(`v.len == 0` is the length test). A `String` has all of these methods, as
a `[dyn]u8`: "Strings", below, shows them.

On a `[dyn]str`, `push`, `insert`, `truncate`, `clear` and `reserve` work;
`pop`, `remove`, `swap_remove`, `extend` and `extend_from_slice` are refused
(chapter 6).

## Read-only views

`let` data can't be changed through its variable, or through anything made
from it directly: a field or element, `&`, a slice. A slice of a `let`
array is a **read-only view**, `[]const T`, and so is a pointer to `let`
data, `*const T` (chapter 6). A read-only view can be read, indexed,
sliced, compared, iterated and passed on, but nothing can be written
through it.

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
  a returned value, an assignment, and either side of `==`. The other way
  round never happens, and no cast removes the `const`.
- **Function types match exactly.** A `fn([]i64)` isn't a `fn([]const
  i64)`: the `const`s inside a function type must be the same.
- **What counts is the view, not the variable holding it.** `let s: []u8 =
  buf[..];` still writes through `s`: the `let` fixes which elements `s`
  views, not the elements themselves. Arrays and structs are inline, so
  they follow their variable: every element and field of a `let` array or
  struct is read-only.
- **`const` reaches everything the view leads to.** A view's elements
  can't be views themselves (chapter 6), and what an owner holds (the
  value of a `box`, the elements of a `[dyn]` array) is as read-only as
  the place holding the owner: through a `[]const box T`, what the boxes
  hold can't be written either.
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

### Read-only and moves

Read-only holds for every path to the data. A `[dyn]` array or String is
an *owner* (chapter 6): its elements are on the heap, and copying it
*moves* it, so there is never a second name for the same elements to
write through. Moving one out of a `let` into a `var` makes it writable,
and leaves nothing in the `let`:

```kl fail
fn main() {
    var grow: [dyn]i64 = [];
    append(&grow, 1, 2);
    let frozen = grow;               // grow moves into frozen
    var thawed = frozen;             // and frozen into thawed
    thawed[0] = 10;
    print(frozen[0], "\n");          // frozen has nothing left
}
```
```text error
error: `frozen[..]` is used here, but `frozen` was moved
```

Through a `*const` pointer it can't be moved at all: `var w = *p;` with
`p: *const String` is an error (`clone(*p)` copies it). A `[dyn]` array or
String held in a `let` may still be dropped at its scope's end, freed, or
moved out of a `let` struct (`free(s.xs)`): that is a move, not a write. A
pointer or slice is different: what counts is its own type, so a `*T` or
`[]T` in a `let` still writes.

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
build a string, use a `String` (chapter 6). `append(&s, ...)` adds the text
of any values to it, and it has every method of a `[dyn]u8` (above), all in
bytes:

```kl
fn main() {
    var s: String = [];
    s.push('a');               // one byte: "a"
    append(&s, 'a');           // the value, as `print` writes it: "a97"
    s.insert(0, '<');
    s.push('>');
    print(s, " ", s.len, " ", s.pop(), "\n");
    s.truncate(1);             // the first byte; the room is kept
    s.extend_from_slice("= text");
    print(s, "\n");
    s.clear();
    append(&s, "é");           // two bytes
    s.push(0xff);              // any byte may go in
    print(s.len, " ", s[0], " ", s[2], "\n");
}
```
```text output
<a97> 5 Some(62)
<= text
3 195 255
```

A character literal is a number, a `u8`, so `print('A')` writes `65`;
`print("A")` writes the letter. And a `String` or `str` is bytes: **Kl
doesn't promise that they are UTF-8.** Nothing checks it, `push`, `s[i] =
b`, `truncate` and `as str` can all make text that isn't (half of an `é`,
say), and `print` writes the bytes as they are. A character outside ASCII
is several bytes, so it isn't a character literal: add it as text,
`append(&s, "é")`.

Since a str is bytes, it goes wherever a `[]const u8` is expected (a
String's text too), and `as str` makes bytes a str, for printing or
comparing them. The str views the same bytes, as the slice did: while
it is in use they can't be written, freed or grown (chapter 6), and it is
no static string, so, like a slice, it can't be kept in a field (but in a
struct marked as holding views, `struct Lexer<'a> { src: str }`: a view
struct, chapter 6; appendix A writes its lifetime `'a` in signatures too:
`Lexer<'a>`).

```kl
fn checksum(b: []const u8) -> u8 {
    var sum: u8 = 0;
    for x in b {
        sum += x;
    }
    sum
}

fn main() {
    print(checksum("abc"), "\n");
    var buf: [5]u8 = ['h', 'e', 'l', 'l', 'o'];
    buf[0] = 'j';
    let word = buf[..] as str;
    print(word, " ", word == "jello", "\n");
}
```
```text output
38
jello true
```

## Printing values

`print` takes any value. At the top of a `print`, a string prints as it
is; a struct, an array or any other value prints as you would write it in
Kl, with the strings inside it quoted:

```kl
struct Person { name: str, age: u8, scores: [3]i32 }

fn main() {
    let ada = Person { name: "Ada", age: 36, scores: [9, -2, 7] };
    print(ada, "\n");
    print(ada.name, " ", ada.scores[1..], "\n");
    let words: [2]str = ["a \"quote\"", "tab\there"];
    print(words, "\n");
}
```
```text output
Person { name: "Ada", age: 36, scores: [9, -2, 7] }
Ada [-2, 7]
["a \"quote\"", "tab\there"]
```

| Value | Prints as |
|---|---|
| integers, bools | `42`, `-7`, `true` |
| `f64` (chapter 2) | at the top the shortest text that reads back, without exponent: `1`, `0.1`, `-0`, `1000000000000000000000`; inside a value with a `.0` and an exponent below 1e-4 and from 1e16: `1.0`, `1e-7`; `NaN`, `inf`, `-inf` |
| `str`, `String` | as they are at the top of a `print`; inside a value quoted, with `\"`, `\\`, `\n`, `\t`, `\r` and `\xNN` for other control bytes |
| a struct | `Point { x: 1, y: 2 }`, `Empty {}`: its name without its module (or as its own `Display` or `Debug` says, below) |
| arrays, slices, `[dyn]` arrays (chapter 6) | `[1, 2, 3]`, `[]` |
| a C-like enum (chapter 7) | its variant's name: `Red` |
| a tagged union (chapter 7) | `Shape.Circle(5)`, `Shape.Dot` |
| `Option` and `Result` (chapter 9) | `Some(3)`, `None`, `Ok(())`, `Err(NotFound)` |
| `()` | `()` |
| a pointer, view or box (chapter 6) | what it points to, or `null` |
| a raw pointer (chapter 6) | its address, `0x7ffc5d10`; a raw slice `0x7ffc5d10 (len 3)` |
| a function value (chapter 7) | its type, `<fn(i64) -> i64>`, or `null` |
| an `os.Error` (chapter 14) | its message, `No such file or directory`; inside a value `os.Error("No such file or directory")` |

Values inside values follow the same rules, to any depth; a list of boxes
(chapter 6) prints each box's target. Printing allocates nothing, so a
handler may print any value (chapter 19).

`format(...)` takes what `print` takes and gives a new String of it (an
owner, chapter 6, dropped at the end of its scope); `append` to a String
takes any value too:

```kl
struct P { x: i32 }

fn main() {
    let s = format("p=", P { x: 1 }, ", list=", [1, 2]);
    print(s, " (", s.len, " bytes)\n");
}
```
```text output
p=P { x: 1 }, list=[1, 2] (25 bytes)
```

`format` needs the heap, so a handler can't use it. For numbers in hex or
binary, or padded to a width, there is the `fmt` library (chapter 13).

### Printing a struct your way

A struct that should print differently says how, with an `impl Display`
(a trait, chapter 11): its `fmt` is given a `*Formatter`, and `f.write`
takes anything `print` does. `print`, `format` and `append` then use it
for the struct at the top, also through a view or a box of it (`print(&p)`,
as Rust prints `&x`); inside another value (`Some(p)`, a field, an
array) it prints as above, unless it also has an `impl Debug`:

```kl
struct Point { x: i32, y: i32 }

impl Display for Point {
    fn fmt(self, f: *Formatter) {
        f.write("(", self.x, ", ", self.y, ")");
    }
}

fn main() {
    let p = Point { x: 3, y: -1 };
    print(p, "\n");
    print(Some(p), "\n");
    let s = format("at ", p);
    print(s, "\n");
}
```
```text output
(3, -1)
Some(Point { x: 3, y: -1 })
at (3, -1)
```

Chapter 11 has the rest (`write_debug`, and `Display` on generic types).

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

Comparing is as fast as the layout allows: arrays of integers, and
structs of integers with no gaps between their fields, are compared as one
block of bytes; anything else field by field and element by element.

### Ordering: `<`, `<=`, `>`, `>=`

Besides integers, the orderings compare **strings** (a `str` or `String`
with a `str` or `String`) and **slices and arrays of integers** of one
element type, in lexicographic order: the first element that differs
decides, and when one is a prefix of the other, the shorter comes first.
Strings compare byte by byte, unsigned (`"B" < "a"`, and `"\xff"` is above
every ASCII byte), as C's `memcmp` and Rust do; other elements by their
type (an `i8`'s -1 is below 1, a `u8`'s 255 above 1). There is no
locale or Unicode collation.

```kl
fn main() {
    print("apple" < "banana", " ", "app" < "apple", " ", "B" < "a", "\n");
    let words = ["ant", "bee", "beetle"];
    var sorted = true;
    for i in 1..words.len {
        if words[i - 1] > words[i] {
            sorted = false;
        }
    }
    let a = [1, 2, 3];
    print(sorted, " ", a < [1, 3, 0], " ", a[..2] <= a[..], "\n");
}
```
```text output
true true true
true true true
```

`bool` is ordered too, `false < true`. Other values (structs, enums,
arrays of other types) have no order until you ask for one: Rust's
`#[derive(PartialOrd, Ord)]` on a struct orders it by its fields in
order, the first that differs deciding, and on an enum by its variants'
order, then by what they hold. Without it, `<` on them is an error.

```kl
#[derive(PartialOrd, Ord)]
struct Version { major: u32, minor: u32 }

#[derive(PartialOrd)]
enum Level: u8 { Low, Mid, High }

fn main() {
    let a = Version { major: 1, minor: 2 };
    let b = Version { major: 1, minor: 10 };
    print(a < b, " ", a.cmp(&b), " ", Level.Low < Level.High, " ", false < true, "\n");
}
```
```text output
true Less true true
```

Chapter 11 says what `PartialOrd` and `Ord` are, and how to write your
own order.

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
