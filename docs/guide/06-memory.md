# 6. Memory

Kl manages memory by hand: `alloc` and `free`, with `defer` to make sure the
`free` happens. There is no garbage collector and no borrow checker. That is
a deliberate choice for a language that runs on a small board. The price is
that some mistakes are yours to avoid. The hazards section lists them.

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

`alloc(T)` returns a `*T` to a zeroed `T` on the heap. `alloc([]T, n)` returns
a slice of `n` zeroed elements. `free(x)` gives it back.

Zero means `0`, `false`, `null`, empty slices and strings, so every type has
a valid zero value, and nothing starts uninitialised.

```kl flags="--leak-check"
struct Node { value: i64, next: *Node }

fn push(head: *Node, v: i64) -> *Node {
    let n = alloc(Node);
    n.value = v;
    n.next = head;
    n
}

fn main() {
    var head: *Node = null;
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

A struct may refer to itself through a pointer, as `Node` does. `free(null)`
does nothing. Running out of memory panics with `out of memory`.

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
slice, as `fill` does. This follows the variable only: copying the handle
into a `var` (`var w = xs;`) gives a writable handle to the same elements. The element type can be anything:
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
    let p = alloc(i64);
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

## The hazards

Nothing here is checked at run time. This is the price of manual memory.

- **Double free, and freeing something that isn't heap memory.** `free` of a
  slice of a stack array, or `free` twice, is not detected.
- **Use after free** reads freed memory.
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

- **Slices don't keep their storage alive** (chapter 5).
- **Interrupt handlers can't use the heap at all**, for a reason chapter 10
  explains.

The null and bounds checks do catch the most common mistakes. For the rest,
`defer free(x)` right after the allocation is the habit that works.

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
