# 6. Memory

Kl manages memory by hand: `alloc` and `free`, with `defer` to make sure the
`free` happens. There is no garbage collector and no borrow checker. That is
a deliberate choice for a language that runs on a small board. The price is
that some mistakes are yours to avoid. The hazards section lists them, and a
checked build (`--checked`) finds them when they happen.

## Pointers

`*T` is a pointer to a `T`. `&place` takes an address, and `*p` reads or
writes through it.

```kl
struct Counter { n: i64, hits: [3]i64 }

fn bump(c: *Counter) {
    c.n += 1;                 // p.field looks through the pointer
    c.hits[1] += 2;
}

fn main() {
    var c = Counter { n: 0, hits: [0; 3] };
    bump(&c);
    bump(&c);
    let ph = &c.hits[2];      // the address of an element
    *ph = 9;
    let copy = *(&c);         // *p copies the whole struct
    print(c.n, " ", c.hits[1], " ", c.hits[2], " ", copy.n, "\n");
}
```
```text output
2 4 9 2
```

- `&` of a writable place (rooted in a `var`, or reached through a `*T`, a
  `[]T` or the elements of a writable `[dyn]` array) is a `*T`. `&` of
  read-only data (a `let`, or reached through a `*const T` or `[]const T`)
  is a `*const T`: below.
- `&5` and `&f()` (temporaries) are errors.
- `p.field`, `p[i]` and `p[a..b]` look through a pointer (one level).
- There is no pointer arithmetic. Pointers of the same type compare with `==`
  and `!=`.
- A register has no address: `&Board.leds` is an error.

### Read-only pointers

`*const T` is a pointer that can only read, the pointer form of chapter 5's
`[]const T`. `&` of a `let` gives one; a `*T` becomes a `*const T` wherever
one is expected (an argument, a result, an assignment, a field, `==`), but
never the other way round.

```kl
struct Config { limit: i64, name: str }

fn describe(c: *const Config) {           // reads only
    print(c.name, " up to ", c.limit, "\n");
}

fn raise(c: *Config, by: i64) {           // writes
    c.limit += by;
}

fn main() {
    let fixed = Config { limit: 10, name: "fixed" };
    var live = Config { limit: 5, name: "live" };
    describe(&fixed);                     // &fixed is a *const Config
    raise(&live, 2);
    describe(&live);                      // a *Config converts
    let p = &fixed.limit;                 // *const i64
    print(*p, "\n");
}
```
```text output
fixed up to 10
live up to 7
10
```

Writing through a `*const` pointer is an error, and so is `free` of a
`*const T` or `[]const T`: a read-only view doesn't own its memory.

```kl fail
struct Config { limit: i64 }

fn reset(c: *const Config) {
    c.limit = 0;
}

fn main() {
    let c = Config { limit: 3 };
    let p = &c;
    *p = Config { limit: 4 };
    free(p);
}
```
```text error
error: cannot assign through `c`, a read-only pointer (*const Config)
if this function writes through `c`, declare the parameter `c: *Config`
error: cannot assign through `p`, a read-only pointer (*const Config)
error: cannot free `p`, a read-only pointer (*const Config)
```

### null

`null` is the null pointer. Its type comes from the context. Every
dereference is checked, so dereferencing null panics instead of crashing:

```kl exit=101
fn main() {
    var p: *i64 = null;
    print(p == null, "\n");
    print(*p, "\n");
}
```
```text output
true
```
```text stderr
null pointer dereference
```

## The heap

`alloc(T)` returns a `box T`, the **owner** of a zeroed `T` on the heap.
`alloc([]T, n)` returns a `box []T`, the owner of `n` zeroed elements.
`free(x)` gives the memory back. A box is a pointer: `b.field`, `*b` and
`b[i]` look through it, and it can be `null`. What a box holds is as
writable as the variable holding the box (as for a `[dyn]` array's
elements), so a box you fill in is a `var`.

Zero means `0`, `false`, `null`, empty slices and strings, so every type has
a valid zero value, and nothing starts uninitialised.

```kl flags="--leak-check"
struct Node { value: i64, next: box Node }

fn push(head: box Node, v: i64) -> box Node {
    var n = alloc(Node);
    n.value = v;
    n.next = head;
    n
}

fn main() {
    var head: box Node = null;
    for i in 0..4 {
        head = push(head, i * 10);
    }
    var total = 0;
    var p = head;
    while p != null {
        total += p.value;
        let next = p.next;
        free(p);
        p = next;
    }
    print("total ", total, "\n");
}
```
```text output
total 60
```
```text stderr
leak check: 0 allocations outstanding (4 allocated, 4 freed)
```

A struct may refer to itself through a box, as `Node` does: each node owns
the next. `free(null)` does nothing. Running out of memory panics with `out of memory`.

## defer

`defer stmt;` runs `stmt` when the enclosing block is left, last deferred
first. That includes `return`, `break` and `continue`:

```kl
fn main() {
    defer print("last\n");
    for i in 0..2 {
        defer print("end of iteration ", i, "\n");
        print("iteration ", i, "\n");
    }
    let v = { defer print("block done\n"); 5 };
    print("v = ", v, "\n");
}
```
```text output
iteration 0
end of iteration 0
iteration 1
end of iteration 1
block done
v = 5
last
```

A `return` value or a block's value is worked out *before* the deferred
statements run. A panic doesn't run them: the process exits. The usual use is
right after an allocation:

```kl fragment
let buf = alloc([]u8, 4096);
defer free(buf);
```

## Growable arrays

`[dyn]T` is a growable array: a handle `{ data, len, cap }` to elements on the
heap. `[]` is the empty one, with no allocation. `append(&xs, a, b, ...)`
adds elements. It takes a pointer so that a function can append to its
caller's array.

```kl flags="--leak-check"
fn fill(xs: *[dyn]i64, n: i64) {
    for i in 0..n {
        append(xs, i * i);
    }
}

fn main() {
    var squares: [dyn]i64 = [];
    defer free(squares);
    fill(&squares, 10);
    append(&squares, 100, 121);
    print(squares.len, " elements, first ", squares[0], ", last ", squares[squares.len - 1], "\n");
    squares[0] = 7;                      // elements can be assigned
    var total = 0;
    for x in squares { total += x; }     // the elements present at the start
    print("total ", total, ", capacity ", squares.cap, "\n");
    let tail = squares[10..];            // a []i64 slice
    print(tail.len, "\n");
}
```
```text output
12 elements, first 0, last 121
total 513, capacity 16
2
```
```text stderr
0 allocations outstanding
```

The capacity starts at 4 and doubles. `xs.len` and `xs.cap` are `i64`, and `xs[i]`
is bounds-checked against the length.

A `[dyn]` array's elements are as writable as the variable holding it: those
of a `var` can be assigned, appended to and sliced into a `[]T`; those of a
`let` (or a parameter) are read-only, and its slices are `[]const T`. So a
function that changes its caller's elements takes a `*[dyn]T` or a `[]T`
slice, as `fill` does. The elements of a temporary handle (a call's
result) are read-only too. This follows the variable only: copying the
handle into a `var` (`var w = xs;`) gives a writable handle to the same
elements (chapter 5, "Where read-only stops"). The element type can be anything:
structs, pointers, other `[dyn]` arrays. `==` compares the elements (with an
array or slice too), not the handles: two `[dyn]` arrays with equal elements
are equal wherever their elements live.

## String

`String` is the growable string builder. It is a `[dyn]u8` that also formats.
`append` takes the same values `print` does (integers in decimal, bools,
strings, enums) and adds their text:

```kl flags="--leak-check"
fn main() {
    var s: String = [];
    defer free(s);
    append(&s, "temperature ", 21, " C, ok = ", true);
    print(s, "\n");
    print(s.len, " bytes; ", s[..11], "|\n");   // s[..] is a str view
    s[0] = 'T';                                  // a byte you can write
    print(s[..11], "\n");
}
```
```text output
temperature 21 C, ok = true
27 bytes; temperature|
Temperature
```
```text stderr
0 allocations outstanding
```

`==` compares a `String`'s text with another `String` or a `str`:
`s == "ok"`.

Why a separate type, not `[dyn]u8`? `append` on a `[dyn]u8` adds one byte per
`u8`, while a builder should write `42` as the characters `4` and `2`. One
type can't do both without a second function name.

## The leak checker

`klc run --leak-check` (also `klc build --leak-check`) counts every heap block
allocated and freed, and reports at exit on stderr:

```kl flags="--leak-check"
fn main() {
    var p = alloc(i64);
    *p = 5;
    print(*p, "\n");
    // no free(p)
}
```
```text output
5
```
```text stderr
leak check: 1 allocations outstanding (1 allocated, 0 freed)
```

It reports on every target, including bare metal. Use it while developing.

## Checked builds

`klc run --checked` (also `klc build --checked`) makes a **checked build**:
the same program, compiled so that the memory mistakes of the next section
panic where they happen instead of quietly reading or writing the wrong
memory. It works on every target, bare metal included, and needs no change
to the program. It also turns on the leak checker.

The compiler already rejects a use after `free` (a freed box has moved,
chapter 6's ownership rules), so this program doesn't compile; a checked
build catches such a mistake when the compiler can't see it.

```kl fail
struct Sensor { id: i64, reading: i64 }

fn main() {
    var s = alloc(Sensor);
    s.reading = 42;
    print(s.reading, "\n");
    free(s);
    print(s.reading, "\n");          // s was freed
}
```
```text error
error: `s.reading` is used here, but `s` was freed
```

The message starts, like any panic, with `panic at FILE:LINE:COL:`, and the
program exits with 101. A checked build catches:

| Panic | Cause |
|---|---|
| `use after free` | a read or write through a pointer, slice or `[dyn]` handle into freed memory |
| `use after free: the [dyn] array grew and moved its elements` | a slice of a `[dyn]` array, a pointer to one of its elements, or another copy of its handle, taken before an `append` moved the elements |
| `use after free: the String grew and moved its bytes` | the same for a `str` view of a `String` |
| `double free` (or `double free: the [dyn] array grew ...`) | freeing a block twice, or freeing the old elements of an array that grew |
| `free of memory that was not allocated` | `free` of a slice of a stack array, a global, a string literal |
| `free of a pointer into the middle of an allocation` | `free(xs[1..])` |
| `use of a dead stack frame (a pointer or slice outlived the function it pointed into)` | a pointer or slice to a local of a function that has returned |

Growing a `[dyn]` array is the subtle one. A slice taken before the
`append` would still have its old length and look fine, but its elements
would have moved. The compiler rejects it: a view keeps what it views
from changing while it is in use.

```kl fail
fn main() {
    var xs: [dyn]i64 = [];
    defer free(xs);
    append(&xs, 1, 2, 3);
    let first_three = xs[..];         // views the elements as they are now
    append(&xs, 4, 5);                // past the capacity of 4: they move
    print(xs.len, "\n");
    print(first_three[0], "\n");
}
```
```text error
error: cannot append to `xs` while a view of `xs[..]` is in use
```

And a slice that would outlive its function's frame. A function may
return a view only of what its one view parameter views, so this is a
compile error too:

```kl fail
fn digits() -> []u8 {
    var buf: [4]u8 = [1, 2, 3, 4];
    buf[..]                           // a view of a local array
}

fn main() {
    let d = digits();
    print(d[0], "\n");
}
```
```text error
error: `digits` returns a view ([]u8), but has no view parameter for it to view
```

How it works, and what it costs:

- The runtime keeps a table of every heap block. Freed blocks are never
  handed out again: they stay in the table, marked, and filled with a
  pattern, so the memory of a checked program only grows. Growing a
  `[dyn]` array marks its old block "moved".
- Every access through a pointer, slice, `[dyn]` array, String or str
  (reading or writing an element or a field, `for`, `==`, `print`,
  `append`) is checked first. Accesses to globals, string literals and
  live stack frames take a quick path; a heap address is looked up in the
  table (with a small cache in front).
- A frame is dead if it is below the stack pointer of the function doing
  the access. In a checked build functions aren't inlined into each
  other, and each keeps its own copy of a struct or array parameter, so a
  function's frame, parameters included, really ends when it returns.
- Handlers (`every`, `interrupt`) may use pointers and views in a checked
  build too; the runtime updates its table with interrupts off.
- Programs run about 2 to 7 times slower on the PC, more for code that
  follows many pointers.

Use it for tests and while developing, as with `--leak-check`.

## The hazards

Without `--checked`, nothing here is checked at run time. This is the price
of manual memory.

- **Double free, and freeing something that isn't heap memory.** `free` of
  a slice of a stack array, or `free` twice, corrupts the heap.
- **Use after free** reads or writes freed memory, which may already belong
  to something else.
- **Growing moves the elements.** An `append` that has to grow the array
  invalidates everything pointing at the old elements: other copies of the
  handle (copying a `[dyn]T` copies the handle, not the elements), slices of
  it (`xs[..]`, and `str` views of a `String`), and pointers to its elements
  (`&xs[i]`). They read freed memory afterwards.

```kl fragment
var xs: [dyn]i64 = [];
append(&xs, 1);
let first = &xs[0];
append(&xs, 2, 3, 4, 5, 6);      // may move the elements
print(*first);                    // reads freed memory
```

- **Slices don't keep their storage alive** (chapter 5): a slice of a local
  array returned from its function points into a dead stack frame.
- **Interrupt handlers can't use the heap at all**, for a reason chapter 10
  explains.

A checked build catches each of the first four when it happens. What it
still doesn't catch:

- **A dead frame that is live again.** A pointer into a returned frame is
  caught only while that memory is below the stack pointer. Once another
  call's frame has taken its place (pass the dangling slice to a function,
  and that function's frame may be where the old one was), the access looks
  like one to a live frame.
- **Temporaries reused within a function.** A slice of a temporary array
  (`[a, b][..]`) in a loop views the same stack slot each time round, and
  the function's frame is still live.
- **Leaks**, at the moment they happen: the leak report at exit counts them.
- **Out-of-range indexes and null pointers** aren't new: every build checks
  those.
- **A [dyn] handle copied before a `free`** of the original is caught only
  when it is used; copying it is fine.

Because freed memory is never reused in a checked build, there is no
"stale pointer into a block that now belongs to someone else" to miss: the
old block is still marked freed. In an ordinary build that is exactly what
happens, which is why such bugs are hard to see without `--checked`.

The null and bounds checks catch the most common mistakes in every build,
and `defer free(x)` right after the allocation is the habit that avoids the
rest; `--checked` finds what slips through.

## Exercises

1. Write a function `range(n: i64) -> [dyn]i64` that returns `0..n` in a
   `[dyn]` array. Who frees it? Run with `--leak-check` and check that you get
   0 outstanding.
2. Build a `String` of the first ten squares separated by commas, and print
   it. *(Hint: separate by appending `", "` before every element except the
   first.)*
3. Remove the `free(p)` from the linked-list example and read the leak
   report. Then restore it and put the list-building loop in a function that
   returns the head. What must the caller do?
4. In the linked-list example, move `let next = p.next;` after `free(p)`.
   Run it normally, then with `--checked`. What does each do?
